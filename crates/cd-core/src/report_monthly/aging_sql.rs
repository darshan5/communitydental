//! Ledgers.GetAgingQueryString with all of its options, as the aging reports ask for it.
use crate::{Result, Session};
use chrono::{Duration, NaiveDate};

/// The options of GetAgingQueryString.
#[derive(Clone, Debug)]
pub struct AgingSql {
    pub as_of: NaiveDate,
    /// Comma separated patient numbers of the families wanted; empty for all patients.
    pub family_pat_nums: String,
    pub is_historic: bool,
    pub is_ins_pay_wo_combined: bool,
    pub has_date_last_pay: bool,
    pub is_group_by_guar: bool,
    pub is_wo_aged: bool,
    pub do_age_pat_pay_plan_payments: bool,
    pub do_exclude_income_transfers: bool,
}

struct Prefs {
    version: i64,
    bill_in_advance_days: i64,
    aged_by_proc: bool,
    item_date_show_proc: bool,
    hidden_unearned: Vec<i64>,
}

fn d(x: NaiveDate) -> String {
    format!("'{}'", x.format("%Y-%m-%d"))
}

impl Session {
    fn aging_sql_prefs(&mut self) -> Result<Prefs> {
        let num = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        let hidden = self
            .db
            .select::<cd_model::Def>("WHERE Category = ? ORDER BY ItemOrder", (cd_model::DefCat::PaySplitUnearnedType.0,))?
            .into_iter()
            .filter(|x| !x.item_value.is_empty())
            .map(|x| x.def_num)
            .collect();
        Ok(Prefs {
            version: num(self, "PayPlansVersion")?,
            bill_in_advance_days: num(self, "PayPlansBillInAdvanceDays")?,
            aged_by_proc: self.db.pref("AgingProcLifo")?.as_deref().map(str::trim) != Some("2"),
            item_date_show_proc: self.db.pref("PayPlanItemDateShowProc")?.as_deref() == Some("1"),
            hidden_unearned: hidden,
        })
    }

    /// Ledgers.GetAgingQueryString.
    pub fn aging_sql(&mut self, o: &AgingSql) -> Result<String> {
        let p = self.aging_sql_prefs()?;
        let today = self.today();
        let mut c = "SELECT tSums.PatNum,".to_string()
            + "ROUND(CASE WHEN tSums.TotalCredits >= tSums.ChargesOver90 THEN 0 "
            + "ELSE tSums.ChargesOver90 - tSums.TotalCredits END,3) BalOver90,"
            + "ROUND(CASE WHEN tSums.TotalCredits <= tSums.ChargesOver90 THEN tSums.Charges_61_90 "
            + "WHEN tSums.ChargesOver90 + tSums.Charges_61_90 <= tSums.TotalCredits THEN 0 "
            + "ELSE tSums.ChargesOver90 + tSums.Charges_61_90 - tSums.TotalCredits END,3) Bal_61_90,"
            + "ROUND(CASE WHEN tSums.TotalCredits < tSums.ChargesOver90 + tSums.Charges_61_90 THEN tSums.Charges_31_60 "
            + "WHEN tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 <= tSums.TotalCredits THEN 0 "
            + "ELSE tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 - tSums.TotalCredits END,3) Bal_31_60,"
            + "ROUND(CASE WHEN tSums.TotalCredits < tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 THEN tSums.Charges_0_30 "
            + "WHEN tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 + tSums.Charges_0_30 <= tSums.TotalCredits THEN 0 "
            + "ELSE tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 + tSums.Charges_0_30 - tSums.TotalCredits END,3) Bal_0_30,"
            + "ROUND(tSums.BalTotal,3) BalTotal,";
        if o.is_ins_pay_wo_combined {
            c += "ROUND(tSums.InsPayEst+tSums.InsWoEst,3) InsEst,";
        } else {
            c += "ROUND(tSums.InsWoEst,3) InsWoEst,ROUND(tSums.InsPayEst,3) InsPayEst,";
        }
        c += "ROUND(tSums.PayPlanDue,3) PayPlanDue";
        c += if o.has_date_last_pay { ",tSums.DateLastPay " } else { " " };
        c += &format!("FROM ({}) tSums", guar_trans(o, &p, today));
        Ok(c)
    }
}

fn guar_trans(o: &AgingSql, p: &Prefs, today: NaiveDate) -> String {
    let as_of = if o.as_of.year_ce().1 < 1880 { today } else { o.as_of };
    let as_of_s = d(as_of);
    let thirty = d(as_of - Duration::days(30));
    let sixty = d(as_of - Duration::days(60));
    let ninety = d(as_of - Duration::days(90));
    let fam = o.family_pat_nums.as_str();
    let is_all = fam.trim().is_empty();
    let mut c = String::new();
    if o.is_wo_aged || p.aged_by_proc {
        c += "SELECT transSums.PatNum,GREATEST(transSums.ChargesOver90,0) ChargesOver90,GREATEST(transSums.Charges_61_90,0) Charges_61_90,\
GREATEST(transSums.Charges_31_60,0) Charges_31_60,GREATEST(transSums.Charges_0_30,0) Charges_0_30,transSums.TotalCredits \
- LEAST(transSums.ChargesOver90,0) - LEAST(transSums.Charges_61_90,0) - LEAST(transSums.Charges_31_60,0) - LEAST(transSums.Charges_0_30,0) TotalCredits,\
transSums.BalTotal,transSums.InsWoEst,transSums.InsPayEst,transSums.PayPlanDue";
        c += if o.has_date_last_pay { ",transSums.DateLastPay " } else { " " };
        c += "FROM (";
    }
    let mut inc = "trans.TranType IN ('WriteoffOrig'".to_string();
    if p.aged_by_proc {
        inc += ",'SumByProcAndDate'";
    }
    inc += ")";
    c += "SELECT ";
    c += if o.is_group_by_guar { "p.Guarantor PatNum," } else { "trans.PatNum," };
    c += &format!("SUM(CASE WHEN ((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {inc}) AND trans.TranDate < {ninety} THEN trans.TranAmount ELSE 0 END) ChargesOver90,");
    c += &format!("SUM(CASE WHEN ((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {inc}) AND trans.TranDate < {sixty} AND trans.TranDate >= {ninety} THEN trans.TranAmount ELSE 0 END) Charges_61_90,");
    c += &format!("SUM(CASE WHEN ((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {inc}) AND trans.TranDate < {thirty} AND trans.TranDate >= {sixty} THEN trans.TranAmount ELSE 0 END) Charges_31_60,");
    c += &format!("SUM(CASE WHEN ((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {inc}) AND trans.TranDate <= {as_of_s} AND trans.TranDate >= {thirty} THEN trans.TranAmount ELSE 0 END) Charges_0_30,");
    c += &format!("-SUM(CASE WHEN ((trans.TranAmount < 0 AND NOT({inc})) OR trans.TranType='PatPay') AND trans.TranDate <= {as_of_s} THEN trans.TranAmount ELSE 0 END) TotalCredits,");
    c += &format!(
        "SUM(CASE WHEN trans.TranAmount != 0{} THEN trans.TranAmount ELSE 0 END) BalTotal,",
        if o.is_historic { format!(" AND trans.TranDate <= {as_of_s}") } else { String::new() }
    );
    c += "SUM(trans.InsWoEst) InsWoEst,SUM(trans.InsPayEst) InsPayEst,SUM(trans.PayPlanAmount) PayPlanDue";
    c += if o.has_date_last_pay { ",MAX(CASE WHEN trans.TranType='PatPay' THEN trans.TranDate ELSE '0001-01-01' END) DateLastPay " } else { " " };
    c += &format!("FROM ({}) trans ", trans_by_proc(o, p, as_of, today));
    if o.is_group_by_guar {
        c += "INNER JOIN patient p ON p.PatNum=trans.PatNum GROUP BY p.Guarantor";
        if !is_all {
            c += " ORDER BY NULL";
        }
    } else {
        c += "GROUP BY trans.PatNum";
    }
    if o.is_wo_aged || p.aged_by_proc {
        c += ") transSums";
    }
    c
}

fn trans_by_proc(o: &AgingSql, p: &Prefs, as_of: NaiveDate, today: NaiveDate) -> String {
    if !p.aged_by_proc {
        return trans(o, p, as_of, today, false);
    }
    let tt = "(CASE WHEN tranbyproc.AgedProcNum=0 THEN tranbyproc.TranType ELSE 'SumByProcAndDate' END)";
    format!(
        "SELECT {tt} TranType,0 PriKey,tranbyproc.PatNum,(CASE WHEN tranbyproc.AgedProcNum!=0 AND SUM(tranbyproc.TranAmount) < 0 THEN tranbyproc.AgedProcDate ELSE tranbyproc.TranDate END) TranDate,\
SUM(tranbyproc.TranAmount) TranAmount,SUM(tranbyproc.PayPlanAmount) PayPlanAmount,SUM(tranbyproc.InsWoEst) InsWoEst,SUM(tranbyproc.InsPayEst) InsPayEst \
FROM ({}) tranbyproc GROUP BY tranbyproc.PatNum,tranbyproc.AgedProcNum,tranbyproc.TranDate,{tt},\
(CASE WHEN tranbyproc.AgedProcNum=0 AND tranbyproc.TranAmount >= 0 THEN 'credit' WHEN tranbyproc.AgedProcNum=0 AND tranbyproc.TranAmount < 0 THEN 'charge' ELSE 'SumByProcAndDate' END)",
        trans(o, p, as_of, today, true)
    )
}

/// Ledgers.GetTransQueryString (doIncludeProcNum false).
fn trans(o: &AgingSql, p: &Prefs, as_of: NaiveDate, today: NaiveDate, by_proc: bool) -> String {
    let fam = o.family_pat_nums.as_str();
    let is_all = fam.trim().is_empty();
    let bill = if o.is_historic { today + Duration::days(p.bill_in_advance_days) } else { as_of + Duration::days(p.bill_in_advance_days) };
    let bill = d(bill);
    let a = d(as_of);
    // PayPlanVersions: 1 DoNotAge, 2 AgeCreditsAndDebits, 3 AgeCreditsOnly, 4 NoCharges.
    let (v1, v2, v3, v4) = (p.version == 1, p.version == 2, p.version == 3, p.version == 4);
    let ap = if by_proc { ",0 AgedProcNum,'0001-01-01' AgedProcDate" } else { "" };
    let fam_in = |col: &str| if is_all { String::new() } else { format!("AND {col} IN ({fam}) ") };
    let hist_cond = if o.is_historic { format!("cp.ProcDate <= {a} AND (cp.Status = 0 OR (cp.Status = 1 AND cp.DateCP > {a}))") } else { "cp.Status = 0".into() };
    let mut c = format!(
        "SELECT 'Proc' TranType,pl.ProcNum PriKey,pl.PatNum,pl.ProcDate TranDate,pl.ProcFee*(pl.UnitQty+pl.BaseUnits) TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{ap} \
FROM procedurelog pl WHERE pl.ProcStatus=2 AND pl.ProcFee != 0 {}UNION ALL ",
        fam_in("pl.PatNum")
    );
    c += &format!(
        "SELECT 'Claimproc' TranType,cp.ClaimProcNum PriKey,cp.PatNum,cp.DateCP TranDate,(CASE WHEN cp.Status != 0 THEN (CASE WHEN cp.PayPlanNum = 0 THEN -cp.InsPayAmt ELSE 0 END){} ELSE 0 END) TranAmount,0 PayPlanAmount,",
        if o.is_wo_aged { "" } else { " - cp.WriteOff" }
    );
    c += &if o.is_wo_aged { "0".to_string() } else { format!("(CASE WHEN {hist_cond} THEN cp.WriteOff ELSE 0 END)") };
    c += &format!(" InsWoEst,(CASE WHEN {hist_cond} THEN cp.InsPayEst ELSE 0 END) InsPayEst{ap} FROM claimproc cp LEFT JOIN procedurelog p ON cp.ProcNum=p.ProcNum ");
    if v2 {
        c += "LEFT JOIN payplan pp ON cp.PayPlanNum=pp.PayPlanNum ";
    }
    c += &format!("WHERE cp.Status IN (0,1,4,5,7) AND (cp.ProcNum=0 OR p.ProcStatus=2) {}HAVING TranAmount != 0 OR InsWoEst != 0 OR InsPayEst != 0 ", fam_in("cp.PatNum"));
    if o.is_wo_aged {
        let hc = if o.is_historic { format!("cp.ProcDate <= {a} AND (cp.Status = 0 OR (cp.Status = 1 AND cp.DateCP > {a})) ") } else { "cp.Status = 0 ".into() };
        c += &format!(
            "UNION ALL SELECT 'WriteoffOrig' TranType,cp.ClaimProcNum PriKey,cp.PatNum,cp.ProcDate TranDate,COALESCE(CASE WHEN css.Writeoff = -1 THEN 0 ELSE -css.Writeoff END,\
CASE WHEN cp.Status!=0 THEN -cp.WriteOff ELSE 0 END) TranAmount,0 PayPlanAmount,(CASE WHEN {hc}THEN cp.Writeoff - COALESCE(CASE WHEN css.Writeoff=-1 THEN 0 ELSE css.Writeoff END,0) ELSE 0 END) InsWoEst,\
0 InsPayEst{ap} FROM claimproc cp LEFT JOIN claimsnapshot css ON cp.ClaimProcNum=css.ClaimProcNum LEFT JOIN procedurelog p ON cp.ProcNum=p.ProcNum \
WHERE cp.Status IN (0,1,4,5,7) AND (cp.ProcNum=0 OR p.ProcStatus=2) {}HAVING TranAmount != 0 OR InsWoEst != 0 \
UNION ALL SELECT 'Writeoff' TranType,cp.ClaimProcNum PriKey,cp.PatNum,cp.DateCP TranDate,-(cp.Writeoff - (CASE WHEN css.Writeoff = -1 THEN 0 ELSE css.Writeoff END)) TranAmount,\
0 PayPlanAmount,0 InsWoEst,0 InsPayEst{ap} FROM claimproc cp INNER JOIN claimsnapshot css ON cp.ClaimProcNum=css.ClaimProcNum LEFT JOIN procedurelog p ON cp.ProcNum=p.ProcNum \
WHERE cp.Status IN (1,4,5,7) AND (cp.ProcNum=0 OR p.ProcStatus=2) {}HAVING TranAmount != 0 ",
            fam_in("cp.PatNum"),
            fam_in("cp.PatNum")
        );
    }
    let adj_ap = if by_proc { ",a.ProcNum AgedProcNum,a.ProcDate AgedProcDate" } else { "" };
    c += &format!(
        "UNION ALL SELECT 'Adj' TranType,a.AdjNum PriKey,a.PatNum,a.AdjDate TranDate,a.AdjAmt TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{adj_ap} FROM adjustment a WHERE a.AdjAmt != 0 {}",
        fam_in("a.PatNum")
    );
    c += "UNION ALL SELECT 'PatPay' TranType,ps.SplitNum PriKey,ps.PatNum,ps.DatePay TranDate,";
    if (v1 || v3) && !o.do_age_pat_pay_plan_payments {
        c += "(CASE WHEN ps.PayPlanNum=0 THEN -ps.SplitAmt ELSE 0 END) ";
    } else {
        c += "-ps.SplitAmt ";
    }
    c += &format!(
        "TranAmount,(CASE WHEN ps.PayPlanNum != 0 {}THEN -ps.SplitAmt ELSE 0 END) PayPlanAmount,0 InsWoEst,0 InsPayEst{ap} FROM paysplit ps ",
        if v2 { "AND COALESCE(pp.IsClosed,0)=0 " } else { "" }
    );
    if o.do_exclude_income_transfers {
        c += "INNER JOIN payment ON payment.PayNum=ps.PayNum ";
    }
    if v2 {
        c += "LEFT JOIN payplan pp ON ps.PayPlanNum=pp.PayPlanNum ";
    }
    c += "WHERE ps.SplitAmt != 0 ";
    if o.do_exclude_income_transfers {
        c += "AND (payment.PayType>0 OR ps.PayNum IN ( SELECT payment.PayNum FROM payment INNER JOIN paysplit ON payment.PayNum=paysplit.PayNum \
INNER JOIN patient ON patient.PatNum=paysplit.PatNum WHERE payment.PayType=0 GROUP BY payment.PayNum HAVING COUNT(DISTINCT patient.Guarantor)>1)) ";
    }
    if !p.hidden_unearned.is_empty() {
        c += &format!("AND ps.UnearnedType NOT IN ({}) ", p.hidden_unearned.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
    }
    if o.is_historic {
        c += &format!("AND ps.DatePay <= {a} ");
    }
    c += &fam_in("ps.PatNum");
    c += &format!(
        "UNION ALL SELECT 'PPCharge' TranType,ppc.PayPlanChargeNum PriKey,ppc.Guarantor PatNum,ppc.ChargeDate TranDate,0 TranAmount,ppc.Principal+ppc.Interest PayPlanAmount,0 InsWoEst,0 InsPayEst{ap} \
FROM payplancharge ppc INNER JOIN payplan pp ON ppc.PayPlanNum=pp.PayPlanNum WHERE ppc.ChargeDate <= {bill} AND ppc.ChargeType=0 {}{}AND ppc.Principal+ppc.Interest != 0 AND pp.PlanNum=0 ",
        if v2 { "AND !pp.IsClosed " } else { "" },
        fam_in("ppc.Guarantor")
    );
    if (v1 && !o.do_age_pat_pay_plan_payments) || v4 {
        c += &format!(
            "UNION ALL SELECT 'PPComplete' TranType,pp.PayPlanNum PriKey,pp.PatNum,pp.PayPlanDate TranDate,-pp.CompletedAmt TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{ap} \
FROM payplan pp WHERE pp.CompletedAmt != 0 {}{}",
            fam_in("pp.PatNum"),
            if v4 { "AND pp.PlanNum!=0 " } else { "" }
        );
    } else if v2 {
        let bp = if by_proc { ",(CASE WHEN ppc.ChargeType=1 THEN ppc.ProcNum ELSE 0 END) AgedProcNum,pl.ProcDate AgedProcDate" } else { "" };
        c += &format!(
            "UNION ALL SELECT 'PPCComplete' TranType,ppc.PayPlanChargeNum PriKey,(CASE WHEN ppc.ChargeType = 0 THEN ppc.Guarantor ELSE pp.PatNum END) PatNum,ppc.ChargeDate TranDate,\
(CASE WHEN ppc.ChargeType != 0 THEN -ppc.Principal WHEN pp.PlanNum=0 THEN ppc.Principal+ppc.Interest ELSE 0 END) TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{bp} \
FROM payplancharge ppc LEFT JOIN payplan pp ON pp.PayPlanNum=ppc.PayPlanNum {}WHERE ppc.ChargeDate <= {a} {}",
            if by_proc { "LEFT JOIN procedurelog pl ON pl.ProcNum=ppc.ProcNum " } else { "" },
            if is_all { String::new() } else { format!("AND (CASE WHEN ppc.ChargeType = 0 THEN ppc.Guarantor ELSE ppc.PatNum end) IN ({fam}) ") }
        );
    } else if v3 {
        let bp = if by_proc { ",ppc.ProcNum AgedProcNum,pl.ProcDate AgedProcDate" } else { "" };
        c += &format!(
            "UNION ALL SELECT 'PPCComplete' TranType,ppc.PayPlanChargeNum PriKey,ppc.PatNum,ppc.ChargeDate TranDate,-ppc.Principal TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{bp} \
FROM payplancharge ppc LEFT JOIN payplan pp ON pp.PayPlanNum=ppc.PayPlanNum {}WHERE ppc.ChargeDate <= {a} AND ppc.ChargeType = 1 {}",
            if by_proc { "LEFT JOIN procedurelog pl ON pl.ProcNum=ppc.ProcNum " } else { "" },
            fam_in("ppc.PatNum")
        );
    }
    if v2 || v3 {
        let date = if p.item_date_show_proc { "AgeDate" } else { "ppl.SecDateTEntry" };
        c += &format!("UNION ALL SELECT 'PayPlanLink' TranType,ppl.PayPlanLinkNum PriKey,prodlink.PatNum PatNum,DATE({date}) TranDate,(CASE WHEN ppl.AmountOverride=0 THEN -prodlink.Fee ELSE -ppl.AmountOverride END) TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst");
        if by_proc {
            c += ",prodlink.ProcNum AgedProcNum,prodlink.AgeDate AgedProcDate ";
        }
        let adj_w = if is_all { String::new() } else { format!("WHERE adjustment.PatNum IN ({fam}) ") };
        let cp_w = if is_all { String::new() } else { format!("AND claimproc.PatNum IN ({fam}) ") };
        let ps_w = if is_all { String::new() } else { format!("AND paysplit.PatNum IN ({fam}) ") };
        c += &format!(
            " FROM payplanlink ppl LEFT JOIN ( SELECT procedurelog.PatNum,(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits) +COALESCE(procAdj.AdjAmt,0)+COALESCE(procClaimProc.InsPay,0) \
+COALESCE(procClaimProc.WriteOff,0) +COALESCE(procSplit.SplitAmt,0) ) Fee, payplanlink.PayPlanLinkNum LinkNum,procedurelog.ProcNum,procedurelog.ProcDate AgeDate FROM payplanlink \
INNER JOIN payplan ON payplanlink.PayPlanNum=payplan.PayPlanNum INNER JOIN procedurelog ON procedurelog.ProcNum=payplanlink.FKey AND payplanlink.LinkType=2 AND procedurelog.ProcStatus=2 \
LEFT JOIN ( SELECT SUM(adjustment.AdjAmt) AdjAmt,adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum FROM adjustment {adj_w}GROUP BY adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum \
)procAdj ON procAdj.ProcNum=procedurelog.ProcNum AND procAdj.PatNum=procedurelog.PatNum AND procAdj.ProvNum=procedurelog.ProvNum AND procAdj.ClinicNum=procedurelog.ClinicNum \
LEFT JOIN ( SELECT SUM(COALESCE((CASE WHEN claimproc.Status IN ( 1,4,7 ) THEN claimproc.InsPayAmt WHEN claimproc.InsEstTotalOverride!=-1 THEN claimproc.InsEstTotalOverride ELSE claimproc.InsPayEst END),0)*-1) InsPay \
,SUM(COALESCE((CASE WHEN claimproc.Status IN ( 1,4,7 ) THEN claimproc.WriteOff WHEN claimproc.WriteOffEstOverride!=-1 THEN claimproc.WriteOffEstOverride WHEN claimproc.WriteOffEst!=-1 THEN claimproc.WriteOffEst ELSE 0 END),0)*-1) WriteOff \
,claimproc.ProcNum FROM claimproc WHERE claimproc.Status!=2 {cp_w}GROUP BY claimproc.ProcNum )procClaimProc ON procClaimProc.ProcNum=procedurelog.ProcNum \
LEFT JOIN ( SELECT SUM(paysplit.SplitAmt)*-1 SplitAmt,paysplit.ProcNum FROM paysplit WHERE paysplit.PayPlanNum=0 {ps_w}GROUP BY paysplit.ProcNum )procSplit ON procSplit.ProcNum=procedurelog.ProcNum \
UNION ALL SELECT adjustment.PatNum,adjustment.AdjAmt + COALESCE(adjSplit.SplitAmt,0) Fee,payplanlink.PayPlanLinkNum LinkNum ,0 ProcNum,adjustment.AdjDate AgeDate FROM payplanlink \
INNER JOIN adjustment ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType=1 LEFT JOIN ( SELECT SUM(COALESCE(paysplit.SplitAmt,0))*-1 SplitAmt,paysplit.AdjNum FROM paysplit \
WHERE paysplit.PayPlanNum=0 {ps_w}GROUP BY paysplit.AdjNum )adjSplit ON adjSplit.AdjNum=adjustment.AdjNum ) prodlink ON prodlink.LinkNum=ppl.PayPlanLinkNum "
        );
        if !is_all {
            c += &format!("WHERE prodlink.PatNum IN ({fam}) AND prodlink.AgeDate <= {a} ");
        }
    }
    if !is_all {
        c += &format!("UNION ALL SELECT 'FamPatNums' TranType,PatNum PriKey,PatNum,'0001-01-01' TranDate,0 TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{ap} FROM patient WHERE PatNum IN ({fam})");
    }
    c
}

use chrono::Datelike;
