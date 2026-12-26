//! Family aging (Ledgers.ComputeAging for one family): the balance buckets, total, insurance estimate and payment plan
//! amount due written to the guarantor's patient row. The SQL is 24.3's, built the same way for the options the Account
//! module uses (not historic, write-offs not aged, income transfers included).
use crate::format::round_money;
use crate::{Result, Session};
use chrono::{NaiveDate, TimeDelta};

/// The settings the aging query reads.
struct AgingPrefs {
    pay_plans_version: i64,
    bill_in_advance_days: i64,
    aged_by_proc: bool,
    pay_plan_item_date_show_proc: bool,
    hidden_unearned: Vec<i64>,
}

fn d(date: NaiveDate) -> String {
    format!("'{}'", date.format("%Y-%m-%d"))
}

/// POut.Double: two decimals.
fn money(x: f64) -> String {
    format!("{:.2}", round_money(x))
}

impl Session {
    fn aging_prefs(&mut self) -> Result<AgingPrefs> {
        let num = |s: &mut Session, name: &str| -> Result<i64> { Ok(s.db.pref(name)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        let hidden = self
            .db
            .select::<cd_model::Def>("WHERE Category = ? ORDER BY ItemOrder", (cd_model::DefCat::PaySplitUnearnedType.0,))?
            .into_iter()
            .filter(|x| !x.item_value.is_empty())
            .map(|x| x.def_num)
            .collect();
        Ok(AgingPrefs {
            pay_plans_version: num(self, "PayPlansVersion")?,
            bill_in_advance_days: num(self, "PayPlansBillInAdvanceDays")?,
            // A yes/no/unknown setting whose unknown (0) means its default, yes.
            aged_by_proc: self.db.pref("AgingProcLifo")?.as_deref().map(str::trim) != Some("2"),
            pay_plan_item_date_show_proc: self.db.pref("PayPlanItemDateShowProc")?.as_deref() == Some("1"),
            hidden_unearned: hidden,
        })
    }

    /// The family's patient numbers, guarantor first (Patients.GetAllFamilyPatNumsForGuars).
    fn family_pat_nums(&mut self, guarantor: i64) -> Result<Vec<i64>> {
        Ok(self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = ?", (guarantor,))?.iter().map(|r| r[0].as_i64()).collect())
    }

    /// Ledgers.GetAgingQueryString for one family, as ComputeAging asks for it.
    pub fn aging_query(&mut self, as_of: NaiveDate, guarantor: i64) -> Result<String> {
        let prefs = self.aging_prefs()?;
        let fam: Vec<String> = self.family_pat_nums(guarantor)?.iter().map(|n| n.to_string()).collect();
        let fam = fam.join(",");
        Ok(aging_query_string(as_of, &fam, &prefs))
    }

    /// Ledgers.ComputeAging(listGuarantorNums, asOfDate): one family as compute_aging does; several through the
    /// famaging table (truncated, with its entry) for those families only.
    pub(crate) fn compute_aging_guars(&mut self, guars: &[i64], as_of: NaiveDate) -> Result<()> {
        if guars.is_empty() {
            return Ok(());
        }
        let prefs = self.aging_prefs()?;
        let mut fam: Vec<String> = vec![];
        for g in guars {
            fam.extend(self.family_pat_nums(*g)?.iter().map(|n| n.to_string()));
        }
        let sql = aging_query_string(as_of, &fam.join(","), &prefs);
        if guars.len() == 1 {
            let row = self.db.rows(&sql, ())?.into_iter().next();
            let v = |i: usize| row.as_ref().map_or(0.0, |r| r[i].as_f64());
            let set = |x: f64| format!("CASE WHEN p.Guarantor!=p.PatNum THEN 0 ELSE {} END", money(x));
            let command = format!(
                "UPDATE patient p SET p.BalOver90 ={},p.Bal_61_90 ={},p.Bal_31_60 ={},p.Bal_0_30  ={},p.BalTotal  ={},p.InsEst    ={},p.PayPlanDue={} WHERE p.Guarantor={}",
                set(v(1)),
                set(v(2)),
                set(v(3)),
                set(v(4)),
                set(v(5)),
                set(v(6)),
                set(v(7)),
                guars[0]
            );
            self.db.execute(&command, ())?;
            return Ok(());
        }
        let rows = self.db.rows(&(sql + " HAVING BalOver90!=0 OR Bal_61_90!=0 OR Bal_31_60!=0 OR Bal_0_30!=0 OR BalTotal!=0 OR PayPlanDue!=0 OR InsEst!=0"), ())?;
        self.db.execute("TRUNCATE TABLE famaging", ())?;
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, cd_model::EnumPermType::FamAgingTruncate, 0, "Family aging table truncated", 0)?;
        let v = |x: f64| format!("{}", cd_db::dotnet_round(x, 2));
        for chunk in rows.chunks(2000) {
            let vals: Vec<String> = chunk.iter().map(|r| format!("({},{},{},{},{},{},{},{})", r[0].as_i64(), v(r[4].as_f64()), v(r[3].as_f64()), v(r[2].as_f64()), v(r[1].as_f64()), v(r[6].as_f64()), v(r[5].as_f64()), v(r[7].as_f64()))).collect();
            self.db.execute(&format!("INSERT INTO famaging (PatNum,Bal_0_30,Bal_31_60,Bal_61_90,BalOver90,InsEst,BalTotal,PayPlanDue) VALUES {}", vals.join(",")), ())?;
        }
        let list = guars.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(
            &format!(
                "UPDATE patient p LEFT JOIN famaging f ON p.PatNum=f.PatNum SET p.BalOver90 = COALESCE(f.BalOver90,0),p.Bal_61_90 = COALESCE(f.Bal_61_90,0),\
                 p.Bal_31_60 = COALESCE(f.Bal_31_60,0),p.Bal_0_30 = COALESCE(f.Bal_0_30,0),p.BalTotal = COALESCE(f.BalTotal,0),p.InsEst = COALESCE(f.InsEst,0),p.PayPlanDue = COALESCE(f.PayPlanDue,0) WHERE p.Guarantor IN ({list})"
            ),
            (),
        )?;
        self.db.execute("TRUNCATE TABLE famaging", ())?;
        Ok(())
    }

    /// Ledgers.GetAgingQueryString for every family (with the HAVING the all-families ComputeAging adds).
    pub(crate) fn aging_query_all(&mut self, as_of: NaiveDate) -> Result<String> {
        let prefs = self.aging_prefs()?;
        Ok(aging_query_string(as_of, "", &prefs) + " HAVING BalOver90!=0 OR Bal_61_90!=0 OR Bal_31_60!=0 OR Bal_0_30!=0 OR BalTotal!=0 OR PayPlanDue!=0 OR InsEst!=0")
    }

    /// Ledgers.GetTransQueryString(asOf, "" or the patients) with its defaults, as GetGuarDateBals asks for it.
    pub(crate) fn trans_query_for(&mut self, as_of: NaiveDate, pat_nums: &str) -> Result<String> {
        let prefs = self.aging_prefs()?;
        Ok(trans_query(as_of, pat_nums, &prefs, false))
    }

    /// Ledgers.ComputeAging(guarantor, today): the family's aging written to its patient rows (the guarantor's; the
    /// others are zeroed).
    pub fn compute_aging(&mut self, guarantor: i64) -> Result<()> {
        let today = self.today();
        let sql = self.aging_query(today, guarantor)?;
        let row = self.db.rows(&sql, ())?.into_iter().next();
        let v = |i: usize| row.as_ref().map_or(0.0, |r| r[i].as_f64());
        let (over90, b61, b31, b0, total, ins, pp) = (v(1), v(2), v(3), v(4), v(5), v(6), v(7));
        let set = |x: f64| format!("CASE WHEN p.Guarantor!=p.PatNum THEN 0 ELSE {} END", money(x));
        let command = format!(
            "UPDATE patient p SET p.BalOver90 ={},p.Bal_61_90 ={},p.Bal_31_60 ={},p.Bal_0_30  ={},p.BalTotal  ={},p.InsEst    ={},p.PayPlanDue={} WHERE p.Guarantor={}",
            set(over90),
            set(b61),
            set(b31),
            set(b0),
            set(total),
            set(ins),
            set(pp),
            guarantor
        );
        self.db.execute(&command, ())?;
        Ok(())
    }
}

fn aging_query_string(as_of: NaiveDate, fam: &str, p: &AgingPrefs) -> String {
    let mut command = "SELECT tSums.PatNum,".to_string()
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
    command += "ROUND(tSums.InsPayEst+tSums.InsWoEst,3) InsEst,";
    command += "ROUND(tSums.PayPlanDue,3) PayPlanDue ";
    command += &format!("FROM ({}) tSums", guar_trans_query(as_of, fam, p));
    command
}

/// Ledgers.GetAgingGuarTransQuery, grouped by guarantor.
fn guar_trans_query(as_of: NaiveDate, fam: &str, p: &AgingPrefs) -> String {
    let as_of_s = d(as_of);
    let thirty = d(as_of - TimeDelta::days(30));
    let sixty = d(as_of - TimeDelta::days(60));
    let ninety = d(as_of - TimeDelta::days(90));
    let is_all = fam.trim().is_empty();
    let mut command = String::new();
    if p.aged_by_proc {
        command += "SELECT transSums.PatNum,";
        command += "GREATEST(transSums.ChargesOver90,0) ChargesOver90,";
        command += "GREATEST(transSums.Charges_61_90,0) Charges_61_90,";
        command += "GREATEST(transSums.Charges_31_60,0) Charges_31_60,";
        command += "GREATEST(transSums.Charges_0_30,0) Charges_0_30,";
        command += "transSums.TotalCredits ";
        command += "- LEAST(transSums.ChargesOver90,0) ";
        command += "- LEAST(transSums.Charges_61_90,0) ";
        command += "- LEAST(transSums.Charges_31_60,0) ";
        command += "- LEAST(transSums.Charges_0_30,0) TotalCredits,";
        command += "transSums.BalTotal,";
        command += "transSums.InsWoEst,";
        command += "transSums.InsPayEst,";
        command += "transSums.PayPlanDue ";
        command += "FROM (";
    }
    let mut include = "trans.TranType IN ('WriteoffOrig'".to_string();
    if p.aged_by_proc {
        include += ",'SumByProcAndDate'";
    }
    include += ")";
    command += "SELECT p.Guarantor PatNum,";
    command += &format!("SUM(CASE WHEN ((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {include}) AND trans.TranDate < {ninety} THEN trans.TranAmount ELSE 0 END) ChargesOver90,");
    command += &format!("SUM(CASE WHEN ((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {include}) AND trans.TranDate < {sixty} AND trans.TranDate >= {ninety} THEN trans.TranAmount ELSE 0 END) Charges_61_90,");
    command += &format!("SUM(CASE WHEN ((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {include}) AND trans.TranDate < {thirty} AND trans.TranDate >= {sixty} THEN trans.TranAmount ELSE 0 END) Charges_31_60,");
    command += &format!("SUM(CASE WHEN ((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {include}) AND trans.TranDate <= {as_of_s} AND trans.TranDate >= {thirty} THEN trans.TranAmount ELSE 0 END) Charges_0_30,");
    command += &format!("-SUM(CASE WHEN ((trans.TranAmount < 0 AND NOT({include})) OR trans.TranType='PatPay') AND trans.TranDate <= {as_of_s} THEN trans.TranAmount ELSE 0 END) TotalCredits,");
    command += "SUM(CASE WHEN trans.TranAmount != 0 THEN trans.TranAmount ELSE 0 END) BalTotal,";
    command += "SUM(trans.InsWoEst) InsWoEst,";
    command += "SUM(trans.InsPayEst) InsPayEst,";
    command += "SUM(trans.PayPlanAmount) PayPlanDue ";
    command += &format!("FROM ({}) trans ", trans_query_by_proc(as_of, fam, p));
    command += "INNER JOIN patient p ON p.PatNum=trans.PatNum GROUP BY p.Guarantor";
    if !is_all {
        command += " ORDER BY NULL";
    }
    if p.aged_by_proc {
        command += ") transSums";
    }
    command
}

/// Ledgers.GetTransQueryStringAgeByProc.
fn trans_query_by_proc(as_of: NaiveDate, fam: &str, p: &AgingPrefs) -> String {
    if !p.aged_by_proc {
        return trans_query(as_of, fam, p, false);
    }
    let tran_type = "(CASE WHEN tranbyproc.AgedProcNum=0 THEN tranbyproc.TranType ELSE 'SumByProcAndDate' END)";
    format!(
        "SELECT {tran_type} TranType,0 PriKey,tranbyproc.PatNum,\
         (CASE WHEN tranbyproc.AgedProcNum!=0 AND SUM(tranbyproc.TranAmount) < 0 THEN tranbyproc.AgedProcDate ELSE tranbyproc.TranDate END) TranDate,\
         SUM(tranbyproc.TranAmount) TranAmount,\
         SUM(tranbyproc.PayPlanAmount) PayPlanAmount,SUM(tranbyproc.InsWoEst) InsWoEst,SUM(tranbyproc.InsPayEst) InsPayEst \
         FROM ({}) tranbyproc \
         GROUP BY tranbyproc.PatNum,tranbyproc.AgedProcNum,tranbyproc.TranDate,{tran_type},\
         (CASE WHEN tranbyproc.AgedProcNum=0 AND tranbyproc.TranAmount >= 0 THEN 'credit' \
         WHEN tranbyproc.AgedProcNum=0 AND tranbyproc.TranAmount < 0 THEN 'charge' \
         ELSE 'SumByProcAndDate' END)",
        trans_query(as_of, fam, p, true)
    )
}

/// Ledgers.GetTransQueryString (not historic, write-offs not aged, no ProcNum column, income transfers included).
fn trans_query(as_of: NaiveDate, fam: &str, p: &AgingPrefs, by_proc: bool) -> String {
    let bill_in_advance = d(as_of + TimeDelta::days(p.bill_in_advance_days));
    let as_of_s = d(as_of);
    let v = p.pay_plans_version;
    let is_all = fam.trim().is_empty();
    let in_fam = |col: &str| if is_all { String::new() } else { format!("AND {col} IN ({fam}) ") };
    let aged = |cols: &str| if by_proc { format!(",{cols}") } else { String::new() };
    let none = aged("0 AgedProcNum,'0001-01-01' AgedProcDate");
    let mut c = String::new();
    // Completed procedures.
    c += &format!(
        "SELECT 'Proc' TranType,pl.ProcNum PriKey,pl.PatNum,pl.ProcDate TranDate,pl.ProcFee*(pl.UnitQty+pl.BaseUnits) TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{none} \
         FROM procedurelog pl WHERE pl.ProcStatus=2 AND pl.ProcFee != 0 {}",
        in_fam("pl.PatNum")
    );
    c += "UNION ALL ";
    // Insurance payments and write-offs, by DateCP.
    c += "SELECT 'Claimproc' TranType,cp.ClaimProcNum PriKey,cp.PatNum,cp.DateCP TranDate,";
    c += "(CASE WHEN cp.Status != 0 THEN (CASE WHEN cp.PayPlanNum = 0 THEN -cp.InsPayAmt ELSE 0 END) - cp.WriteOff ELSE 0 END) TranAmount,0 PayPlanAmount,";
    c += "(CASE WHEN cp.Status = 0 THEN cp.WriteOff ELSE 0 END) InsWoEst,";
    c += "(CASE WHEN cp.Status = 0 THEN cp.InsPayEst ELSE 0 END) InsPayEst";
    c += &format!("{none} ");
    c += "FROM claimproc cp LEFT JOIN procedurelog p ON cp.ProcNum=p.ProcNum ";
    if v == 2 {
        c += "LEFT JOIN payplan pp ON cp.PayPlanNum=pp.PayPlanNum ";
    }
    c += "WHERE cp.Status IN (0,1,4,5,7) AND (cp.ProcNum=0 OR p.ProcStatus=2) ";
    c += &in_fam("cp.PatNum");
    c += "HAVING TranAmount != 0 OR InsWoEst != 0 OR InsPayEst != 0 ";
    c += "UNION ALL ";
    // Adjustments.
    c += &format!(
        "SELECT 'Adj' TranType,a.AdjNum PriKey,a.PatNum,a.AdjDate TranDate,a.AdjAmt TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{} FROM adjustment a WHERE a.AdjAmt != 0 {}",
        aged("a.ProcNum AgedProcNum,a.ProcDate AgedProcDate"),
        in_fam("a.PatNum")
    );
    c += "UNION ALL ";
    // Pay splits.
    c += "SELECT 'PatPay' TranType,ps.SplitNum PriKey,ps.PatNum,ps.DatePay TranDate,";
    if v == 1 || v == 3 {
        c += "(CASE WHEN ps.PayPlanNum=0 THEN -ps.SplitAmt ELSE 0 END) ";
    } else {
        c += "-ps.SplitAmt ";
    }
    c += "TranAmount,(CASE WHEN ps.PayPlanNum != 0 ";
    if v == 2 {
        c += "AND COALESCE(pp.IsClosed,0)=0 ";
    }
    c += &format!("THEN -ps.SplitAmt ELSE 0 END) PayPlanAmount,0 InsWoEst,0 InsPayEst{none} FROM paysplit ps ");
    if v == 2 {
        c += "LEFT JOIN payplan pp ON ps.PayPlanNum=pp.PayPlanNum ";
    }
    c += "WHERE ps.SplitAmt != 0 ";
    if !p.hidden_unearned.is_empty() {
        let list: Vec<String> = p.hidden_unearned.iter().map(|x| x.to_string()).collect();
        c += &format!("AND ps.UnearnedType NOT IN ({}) ", list.join(","));
    }
    c += &in_fam("ps.PatNum");
    c += "UNION ALL ";
    // Payment plan charges due.
    c += &format!(
        "SELECT 'PPCharge' TranType,ppc.PayPlanChargeNum PriKey,ppc.Guarantor PatNum,ppc.ChargeDate TranDate,0 TranAmount,ppc.Principal+ppc.Interest PayPlanAmount,0 InsWoEst,0 InsPayEst{none} \
         FROM payplancharge ppc INNER JOIN payplan pp ON ppc.PayPlanNum=pp.PayPlanNum WHERE ppc.ChargeDate <= {bill_in_advance} AND ppc.ChargeType=0 "
    );
    if v == 2 {
        c += "AND !pp.IsClosed ";
    }
    c += &in_fam("ppc.Guarantor");
    c += "AND ppc.Principal+ppc.Interest != 0 AND pp.PlanNum=0 ";
    if v == 1 || v == 4 {
        c += &format!(
            "UNION ALL SELECT 'PPComplete' TranType,pp.PayPlanNum PriKey,pp.PatNum,pp.PayPlanDate TranDate,-pp.CompletedAmt TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{none} \
             FROM payplan pp WHERE pp.CompletedAmt != 0 {}",
            in_fam("pp.PatNum")
        );
        if v == 4 {
            c += "AND pp.PlanNum!=0 ";
        }
    } else if v == 2 {
        c += "UNION ALL SELECT 'PPCComplete' TranType,ppc.PayPlanChargeNum PriKey,";
        c += "(CASE WHEN ppc.ChargeType = 0 THEN ppc.Guarantor ELSE pp.PatNum END) PatNum,ppc.ChargeDate TranDate,";
        c += "(CASE WHEN ppc.ChargeType != 0 THEN -ppc.Principal WHEN pp.PlanNum=0 THEN ppc.Principal+ppc.Interest ELSE 0 END) TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst";
        c += &aged("(CASE WHEN ppc.ChargeType=1 THEN ppc.ProcNum ELSE 0 END) AgedProcNum");
        c += &aged("pl.ProcDate AgedProcDate");
        c += " FROM payplancharge ppc LEFT JOIN payplan pp ON pp.PayPlanNum=ppc.PayPlanNum ";
        if by_proc {
            c += "LEFT JOIN procedurelog pl ON pl.ProcNum=ppc.ProcNum ";
        }
        c += &format!("WHERE ppc.ChargeDate <= {as_of_s} ");
        if !is_all {
            c += &format!("AND (CASE WHEN ppc.ChargeType = 0 THEN ppc.Guarantor ELSE ppc.PatNum end) IN ({fam}) ");
        }
    } else if v == 3 {
        c += "UNION ALL SELECT 'PPCComplete' TranType,ppc.PayPlanChargeNum PriKey,ppc.PatNum,ppc.ChargeDate TranDate,-ppc.Principal TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst";
        c += &aged("ppc.ProcNum AgedProcNum,pl.ProcDate AgedProcDate");
        c += " FROM payplancharge ppc LEFT JOIN payplan pp ON pp.PayPlanNum=ppc.PayPlanNum ";
        if by_proc {
            c += "LEFT JOIN procedurelog pl ON pl.ProcNum=ppc.ProcNum ";
        }
        c += &format!("WHERE ppc.ChargeDate <= {as_of_s} AND ppc.ChargeType = 1 ");
        c += &in_fam("ppc.PatNum");
    }
    if v == 2 || v == 3 {
        c += &dynamic_links(fam, p, by_proc, &as_of_s);
    }
    if !is_all {
        c += &format!(
            "UNION ALL SELECT 'FamPatNums' TranType,PatNum PriKey,PatNum,'0001-01-01' TranDate,0 TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst{none} FROM patient WHERE PatNum IN ({fam})"
        );
    }
    c
}

/// The dynamic payment plan links (versions 2 and 3).
fn dynamic_links(fam: &str, p: &AgingPrefs, by_proc: bool, as_of_s: &str) -> String {
    let is_all = fam.trim().is_empty();
    let date = if p.pay_plan_item_date_show_proc { "AgeDate" } else { "ppl.SecDateTEntry" };
    let mut c = format!(
        "UNION ALL SELECT 'PayPlanLink' TranType,ppl.PayPlanLinkNum PriKey,prodlink.PatNum PatNum,DATE({date}) TranDate,\
         (CASE WHEN ppl.AmountOverride=0 THEN -prodlink.Fee ELSE -ppl.AmountOverride END) TranAmount,0 PayPlanAmount,0 InsWoEst,0 InsPayEst"
    );
    if by_proc {
        c += ",prodlink.ProcNum AgedProcNum,prodlink.AgeDate AgedProcDate ";
    }
    let w = |prefix: &str, col: &str| if is_all { String::new() } else { format!("{prefix} {col} IN ({fam}) ") };
    c += " FROM payplanlink ppl LEFT JOIN (SELECT procedurelog.PatNum,(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)\
          +COALESCE(procAdj.AdjAmt,0)+COALESCE(procClaimProc.InsPay,0)+COALESCE(procClaimProc.WriteOff,0)+COALESCE(procSplit.SplitAmt,0)) Fee,\
          payplanlink.PayPlanLinkNum LinkNum,procedurelog.ProcNum,procedurelog.ProcDate AgeDate FROM payplanlink \
          INNER JOIN payplan ON payplanlink.PayPlanNum=payplan.PayPlanNum \
          INNER JOIN procedurelog ON procedurelog.ProcNum=payplanlink.FKey AND payplanlink.LinkType=2 AND procedurelog.ProcStatus=2 \
          LEFT JOIN (SELECT SUM(adjustment.AdjAmt) AdjAmt,adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum FROM adjustment ";
    c += &w("WHERE", "adjustment.PatNum");
    c += "GROUP BY adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum)procAdj ON procAdj.ProcNum=procedurelog.ProcNum \
          AND procAdj.PatNum=procedurelog.PatNum AND procAdj.ProvNum=procedurelog.ProvNum AND procAdj.ClinicNum=procedurelog.ClinicNum \
          LEFT JOIN (SELECT SUM(COALESCE((CASE WHEN claimproc.Status IN (1,4,7) THEN claimproc.InsPayAmt \
          WHEN claimproc.InsEstTotalOverride!=-1 THEN claimproc.InsEstTotalOverride ELSE claimproc.InsPayEst END),0)*-1) InsPay,\
          SUM(COALESCE((CASE WHEN claimproc.Status IN (1,4,7) THEN claimproc.WriteOff WHEN claimproc.WriteOffEstOverride!=-1 THEN claimproc.WriteOffEstOverride \
          WHEN claimproc.WriteOffEst!=-1 THEN claimproc.WriteOffEst ELSE 0 END),0)*-1) WriteOff,claimproc.ProcNum FROM claimproc WHERE claimproc.Status!=2 ";
    c += &w("AND", "claimproc.PatNum");
    c += "GROUP BY claimproc.ProcNum)procClaimProc ON procClaimProc.ProcNum=procedurelog.ProcNum \
          LEFT JOIN (SELECT SUM(paysplit.SplitAmt)*-1 SplitAmt,paysplit.ProcNum FROM paysplit WHERE paysplit.PayPlanNum=0 ";
    c += &w("AND", "paysplit.PatNum");
    c += "GROUP BY paysplit.ProcNum)procSplit ON procSplit.ProcNum=procedurelog.ProcNum \
          UNION ALL SELECT adjustment.PatNum,adjustment.AdjAmt + COALESCE(adjSplit.SplitAmt,0) Fee,payplanlink.PayPlanLinkNum LinkNum,0 ProcNum,adjustment.AdjDate AgeDate \
          FROM payplanlink INNER JOIN adjustment ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType=1 \
          LEFT JOIN (SELECT SUM(COALESCE(paysplit.SplitAmt,0))*-1 SplitAmt,paysplit.AdjNum FROM paysplit WHERE paysplit.PayPlanNum=0 ";
    c += &w("AND", "paysplit.PatNum");
    c += "GROUP BY paysplit.AdjNum)adjSplit ON adjSplit.AdjNum=adjustment.AdjNum) prodlink ON prodlink.LinkNum=ppl.PayPlanLinkNum ";
    if !is_all {
        c += &format!("WHERE prodlink.PatNum IN ({fam}) AND prodlink.AgeDate <= {as_of_s} ");
    }
    c
}
