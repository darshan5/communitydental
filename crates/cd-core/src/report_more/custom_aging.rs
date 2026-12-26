//! Custom Aging (FormRpCustomAging with RpCustomAging.GetAgingList): aging of accounts from the transaction types
//! chosen, as of a date, by family or patient, with 24.3's query built the same way.
use crate::format::{parse_short_date, short_date_raw};
use crate::report_daily::{cell_f64, cell_text, text_rows};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// The window.
#[derive(Clone, Debug)]
pub struct CustomAgingOpts {
    pub date: String,
    pub procs: bool,
    pub adjustments: bool,
    pub pp_charges: bool,
    pub pp_production: bool,
    pub pat_payments: bool,
    pub ins_payments: bool,
    pub ins_ests: bool,
    pub writeoffs: bool,
    pub writeoff_ests: bool,
    /// 0 insurance payment date, 1 procedure date, 2 claim payment date.
    pub writeoff: u8,
    pub by_family: bool,
    /// 0 any, 30, 60, 90.
    pub age: u8,
    /// 0 exclude, 1 include, 2 only negative balances.
    pub negative: u8,
    pub exclude_inactive: bool,
    pub exclude_archive: bool,
    pub exclude_bad_address: bool,
    pub age_credits: bool,
    pub provs: Vec<Provider>,
    pub all_provs: bool,
    pub prov_sel: Vec<usize>,
    pub bill_types: Vec<Def>,
    pub all_bill: bool,
    pub bill_sel: Vec<usize>,
    /// Clinics are on: the clinic list shows.
    pub clin_enabled: bool,
    /// Clinics.GetForUserod with headquarters, every row selected at load.
    pub clinics: Vec<Clinic>,
    /// checkAllClin (checked at load): no clinic filter.
    pub all_clin: bool,
    pub clin_sel: Vec<usize>,
}

/// One row: patient name, the four buckets and the total.
#[derive(Clone, Debug, Default)]
pub struct AgingPat {
    pub pat_num: i64,
    pub l_name: String,
    pub f_name: String,
    pub b0: f64,
    pub b30: f64,
    pub b60: f64,
    pub b90: f64,
    pub total: f64,
}

impl AgingPat {
    /// The grid's cells (ToString("f")).
    pub fn cells(&self) -> Vec<String> {
        vec![format!("{}, {}", self.l_name, self.f_name), f(self.b0), f(self.b30), f(self.b60), f(self.b90), f(self.total)]
    }
}

fn f(x: f64) -> String {
    let s = format!("{:.2}", (x * 100.0).round() / 100.0);
    if s == "-0.00" {
        "0.00".into()
    } else {
        s
    }
}

impl Session {
    /// FormRpCustomAging_Load.
    pub fn custom_aging_open(&mut self) -> Result<CustomAgingOpts> {
        let writeoff = match self.db.pref("ReportsPPOwriteoffDefaultToProcDate")?.as_deref() {
            Some("0") => 0,
            Some("1") => 1,
            _ => 2,
        };
        let pp_charges = self.db.pref("PayPlansVersion")?.as_deref() == Some("2");
        let provs = self.daily_providers()?;
        let bill_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?;
        let clin_enabled = crate::clinics::enabled(&mut self.db)?;
        let user = self.user.clone();
        let clinics = if clin_enabled { crate::clinics::for_user(&mut self.db, &user, true)? } else { vec![] };
        Ok(CustomAgingOpts {
            date: short_date_raw(self.today()),
            procs: true,
            adjustments: true,
            pp_charges,
            pp_production: true,
            pat_payments: true,
            ins_payments: true,
            ins_ests: false,
            writeoffs: true,
            writeoff_ests: false,
            writeoff,
            by_family: true,
            age: 0,
            negative: 0,
            exclude_inactive: false,
            exclude_archive: false,
            exclude_bad_address: false,
            age_credits: false,
            prov_sel: (0..provs.len()).collect(),
            provs,
            all_provs: true,
            bill_sel: (0..bill_types.len()).collect(),
            bill_types,
            all_bill: true,
            clin_enabled,
            clin_sel: (0..clinics.len()).collect(),
            clinics,
            all_clin: true,
        })
    }

    /// The provider list's texts: abbreviation, "(hidden)" for hidden ones.
    pub fn custom_aging_prov_texts(o: &CustomAgingOpts) -> Vec<String> {
        o.provs.iter().map(|p| if p.is_hidden || p.is_hidden_report { format!("{} (hidden)", p.abbr) } else { p.abbr.clone() }).collect()
    }

    /// butRefresh_Click with GetAgingList.
    pub fn custom_aging_run(&mut self, o: &CustomAgingOpts) -> Result<Vec<AgingPat>> {
        let none = !(o.procs || o.adjustments || o.pp_charges || o.pp_production || o.pat_payments || o.ins_payments || o.ins_ests || o.writeoffs || o.writeoff_ests);
        let date = parse_short_date(&o.date).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        if none {
            return fail("You must select at least one transaction type to include.");
        }
        let by_proc = self.db.pref("AgingProcLifo")?.as_deref() == Some("1");
        let d = date.format("'%Y-%m-%d'").to_string();
        let aged = |x: &str| if by_proc { x.to_string() } else { String::new() };
        let zero_aged = aged(",0 AgedProcNum,'0001-01-01' AgedProcDate");
        let mut c = "SELECT patient.fname,patient.lname,patient.patnum,guarAging.Bal_0_30,guarAging.Bal_31_60,\n\t\t\t guarAging.Bal_61_90,guarAging.BalOver90,guarAging.BalTotal \n\t\t\t FROM (SELECT tSums.PatNum, ".to_string();
        if o.age_credits {
            c += "ROUND(tSums.ChargesOver90-tSums.CreditsOver90,3) BalOver90, ROUND(tSums.Charges_61_90-tSums.Credits_61_90,3) Bal_61_90, \
                ROUND(tSums.Charges_31_60-tSums.Credits_31_60,3) Bal_31_60, ROUND(tSums.Charges_0_30-tSums.Credits_0_30,3) Bal_0_30, \
                ROUND(tSums.TotalCharges-tSums.TotalCredits,3) BalTotal FROM (";
        } else {
            c += "ROUND(CASE WHEN tSums.TotalCredits >= tSums.ChargesOver90 THEN 0 ELSE tSums.ChargesOver90-tSums.TotalCredits END,3) BalOver90, \
                ROUND(CASE WHEN tSums.TotalCredits <= tSums.ChargesOver90 THEN tSums.Charges_61_90 WHEN tSums.ChargesOver90 + tSums.Charges_61_90 <= tSums.TotalCredits THEN 0 \
                ELSE tSums.ChargesOver90 + tSums.Charges_61_90-tSums.TotalCredits END,3) Bal_61_90, \
                ROUND(CASE WHEN tSums.TotalCredits < tSums.ChargesOver90 + tSums.Charges_61_90 THEN tSums.Charges_31_60 \
                WHEN tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 <= tSums.TotalCredits THEN 0 \
                ELSE tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60-tSums.TotalCredits END,3) Bal_31_60, \
                ROUND(CASE WHEN tSums.TotalCredits < tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 THEN tSums.Charges_0_30 \
                WHEN tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 + tSums.Charges_0_30 <= tSums.TotalCredits THEN 0 \
                ELSE tSums.ChargesOver90 + tSums.Charges_61_90 + tSums.Charges_31_60 + tSums.Charges_0_30-tSums.TotalCredits END,3) Bal_0_30, \
                ROUND(tSums.TotalCharges-tSums.TotalCredits,3) BalTotal FROM (";
        }
        if by_proc && !o.age_credits {
            c += "SELECT transSums.patnum,GREATEST(transSums.Charges_0_30,0) Charges_0_30,GREATEST(transSums.Charges_31_60,0) Charges_31_60,\
                GREATEST(transSums.Charges_61_90,0) Charges_61_90,GREATEST(transSums.ChargesOver90,0) ChargesOver90,\
                GREATEST(transSums.Charges_0_30,0)+GREATEST(transSums.Charges_31_60,0)+GREATEST(transSums.Charges_61_90,0)+GREATEST(transSums.ChargesOver90,0) TotalCharges,\
                transSums.TotalCredits - LEAST(transSums.ChargesOver90,0) - LEAST(transSums.Charges_61_90,0) - LEAST(transSums.Charges_31_60,0) - LEAST(transSums.Charges_0_30,0) TotalCredits FROM (";
        }
        c += if o.by_family { "SELECT p.Guarantor PatNum, " } else { "SELECT p.PatNum, " };
        let inc = if by_proc { "trans.TranType IN ('WriteoffOrig','SumByProcAndDate')" } else { "trans.TranType IN ('WriteoffOrig')" };
        let ch = format!("((trans.TranAmount > 0 AND trans.TranType!='PatPay') OR {inc})");
        let cr = format!("((trans.TranAmount < 0 AND NOT({inc})) OR trans.TranType='PatPay')");
        c += &format!(
            "SUM(CASE WHEN {ch} AND trans.TranDate >= {d}-INTERVAL 30 DAY THEN trans.TranAmount ELSE 0 END) Charges_0_30, \
            SUM(CASE WHEN {ch} AND trans.TranDate BETWEEN {d}-INTERVAL 60 DAY AND {d}-INTERVAL 31 DAY THEN trans.TranAmount ELSE 0 END) Charges_31_60, \
            SUM(CASE WHEN {ch} AND trans.TranDate BETWEEN {d}-INTERVAL 90 DAY AND {d}-INTERVAL 61 DAY THEN trans.TranAmount ELSE 0 END) Charges_61_90, \
            SUM(CASE WHEN {ch} AND trans.TranDate < {d}-INTERVAL 90 DAY THEN trans.TranAmount ELSE 0 END) ChargesOver90, \
            SUM(CASE WHEN {ch} THEN trans.TranAmount ELSE 0 END) TotalCharges, \
            -SUM(CASE WHEN {cr} AND trans.TranDate >= {d}-INTERVAL 30 DAY THEN trans.TranAmount ELSE 0 END) Credits_0_30, \
            -SUM(CASE WHEN {cr} AND trans.TranDate BETWEEN {d}-INTERVAL 60 DAY AND {d}-INTERVAL 31 DAY THEN trans.TranAmount ELSE 0 END) Credits_31_60, \
            -SUM(CASE WHEN {cr} AND trans.TranDate BETWEEN {d}-INTERVAL 90 DAY AND {d}-INTERVAL 61 DAY THEN trans.TranAmount ELSE 0 END) Credits_61_90, \
            -SUM(CASE WHEN {cr} AND trans.TranDate < {d}-INTERVAL 90 DAY THEN trans.TranAmount ELSE 0 END) CreditsOver90, \
            -SUM(CASE WHEN {cr} THEN trans.TranAmount ELSE 0 END) TotalCredits, \
            SUM(CASE WHEN trans.TranAmount != 0 THEN trans.TranAmount ELSE 0 END) BalTotal FROM ("
        );
        let tran_type = "(CASE WHEN tranbyproc.AgedProcNum=0 THEN tranbyproc.TranType ELSE 'SumByProcAndDate' END)";
        if by_proc {
            c += &format!(
                "SELECT {tran_type} TranType,tranbyproc.PatNum,(CASE WHEN tranbyproc.AgedProcNum!=0 AND SUM(tranbyproc.TranAmount) < 0 THEN tranbyproc.AgedProcDate \
                ELSE tranbyproc.TranDate END) TranDate,SUM(tranbyproc.TranAmount) TranAmount FROM ("
            );
        }
        let mut parts: Vec<String> = vec![];
        if o.procs {
            parts.push(format!(
                "SELECT 'Proc' TranType,pl.PatNum,pl.ProcDate TranDate,pl.ProcFee*(pl.UnitQty+pl.BaseUnits) TranAmount{zero_aged} FROM procedurelog pl \
                WHERE pl.ProcStatus=2 AND pl.ProcFee != 0 AND pl.ProcDate <= {d} "
            ));
        }
        let statuses = "1,4,5,7";
        if o.ins_payments {
            parts.push(format!(
                "SELECT 'InsPay' TranType,cp.PatNum,cp.DateCP TranDate,-cp.InsPayAmt TranAmount{zero_aged} FROM claimproc cp WHERE cp.Status IN ({statuses}) \
                AND cp.InsPayAmt != 0 AND cp.PayPlanNum = 0 AND cp.DateCP <= {d}"
            ));
        }
        if o.writeoffs {
            parts.push(match o.writeoff {
                0 => format!(
                    "SELECT 'Writeoff' TranType,cp.PatNum,cp.DateCP TranDate,-cp.Writeoff TranAmount{zero_aged} FROM claimproc cp WHERE cp.Status IN ({statuses}) \
                    AND cp.WriteOff != 0 AND cp.DateCP <= {d}"
                ),
                1 => format!(
                    "SELECT 'Writeoff' TranType,cp.PatNum,cp.ProcDate TranDate,-cp.Writeoff TranAmount{zero_aged} FROM claimproc cp WHERE cp.Status IN ({statuses}) \
                    AND cp.WriteOff != 0 AND cp.ProcDate <= {d}"
                ),
                _ => format!(
                    "SELECT 'Writeoff' TranType, cp.PatNum,cp.ProcDate TranDate,COALESCE(IF(claimsnapshot.Writeoff = -1,0,-claimsnapshot.Writeoff),-cp.WriteOff) TranAmount{zero_aged} \
                    FROM claimproc cp LEFT JOIN claimsnapshot ON cp.ClaimProcNum=claimsnapshot.ClaimProcNum WHERE cp.Status IN ({statuses}) AND cp.ProcDate <= {d} \
                    GROUP BY cp.ClaimProcNum HAVING TranAmount != 0 UNION ALL SELECT 'Writeoff' TranType,cp.PatNum,cp.DateCP TranDate,\
                    IF(claimsnapshot.Writeoff = -1,0,claimsnapshot.Writeoff) - cp.Writeoff TranAmount{zero_aged} FROM claimproc cp \
                    INNER JOIN claimsnapshot ON cp.ClaimProcNum=claimsnapshot.ClaimProcNum WHERE cp.Status IN ({statuses}) AND cp.DateCP <= {d} \
                    GROUP BY cp.ClaimProcNum HAVING TranAmount != 0 "
                ),
            });
        }
        if o.writeoff_ests {
            parts.push(if o.writeoff == 0 {
                format!(
                    "SELECT 'WriteoffEst' TranType,cp.PatNum,cp.DateCP TranDate,COALESCE(IF(claimsnapshot.Writeoff = -1,0,-claimsnapshot.Writeoff),0) TranAmount{zero_aged} \
                    FROM claimproc cp LEFT JOIN claimsnapshot ON cp.ClaimProcNum=claimsnapshot.ClaimProcNum WHERE cp.Status=0 AND cp.DateCP <= {d} \
                    GROUP BY cp.ClaimProcNum HAVING TranAmount != 0"
                )
            } else {
                format!(
                    "SELECT 'WriteoffEst' TranType,cp.PatNum,cp.ProcDate TranDate,-cp.WriteOff TranAmount{zero_aged} FROM claimproc cp \
                    WHERE (cp.Status=0 OR (cp.Status=1 AND cp.DateCP>{d})) AND cp.ProcDate <= {d}"
                )
            });
        }
        if o.adjustments {
            parts.push(format!(
                "SELECT 'Adj' TranType,adj.PatNum,adj.AdjDate TranDate,adj.AdjAmt TranAmount{} FROM adjustment adj WHERE adj.AdjAmt != 0 AND adj.AdjDate <= {d} ",
                aged(",adj.ProcNum AgedProcNum,adj.ProcDate AgedProcDate")
            ));
        }
        if o.pp_charges || o.pp_production {
            let mut types = vec![];
            if o.pp_charges {
                types.push("0");
            }
            if o.pp_production {
                types.push("1");
            }
            parts.push(format!(
                "SELECT 'PPComplete' TranType,(CASE WHEN pp.PlanNum > 0 THEN ppc.PatNum ELSE ppc.Guarantor END) PatNum,ppc.ChargeDate TranDate,\
                (CASE WHEN ppc.ChargeType != 0 THEN -ppc.Principal WHEN pp.PlanNum=0 THEN ppc.Principal+ppc.Interest ELSE 0 END) TranAmount{zero_aged} \
                FROM payplancharge ppc LEFT JOIN payplan pp ON pp.PayPlanNum=ppc.PayPlanNum WHERE ppc.ChargeDate <= {d} AND ppc.ChargeType IN ({}) ",
                types.join(",")
            ));
        }
        if o.pp_production {
            let date_col = if self.db.pref("PayPlanItemDateShowProc")?.as_deref() == Some("1") { "AgeDate" } else { "payplanlink.SecDateTEntry" };
            parts.push(format!(
                "SELECT 'PayPlanLink' TranType,prodlink.PatNum PatNum,DATE({date_col}) TranDate,(CASE WHEN payplanlink.AmountOverride=0 THEN -prodlink.Fee ELSE -payplanlink.AmountOverride END) TranAmount{} \
                FROM payplanlink LEFT JOIN ( SELECT procedurelog.PatNum,(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)+COALESCE(procAdj.AdjAmt,0)+COALESCE(procClaimProc.InsPay,0)\
                +COALESCE(procClaimProc.WriteOff,0)+COALESCE(procSplit.SplitAmt,0)) Fee,payplanlink.PayPlanLinkNum LinkNum,procedurelog.ProcNum,procedurelog.ProcDate AgeDate \
                FROM payplanlink INNER JOIN payplan ON payplanlink.PayPlanNum=payplan.PayPlanNum INNER JOIN procedurelog ON procedurelog.ProcNum=payplanlink.FKey \
                AND payplanlink.LinkType=2 AND procedurelog.ProcStatus=2 LEFT JOIN ( SELECT SUM(adjustment.AdjAmt) AdjAmt,adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum \
                FROM adjustment GROUP BY adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum )procAdj ON procAdj.ProcNum=procedurelog.ProcNum \
                AND procAdj.PatNum=procedurelog.PatNum AND procAdj.ProvNum=procedurelog.ProvNum AND procAdj.ClinicNum=procedurelog.ClinicNum \
                LEFT JOIN ( SELECT SUM(COALESCE((CASE WHEN claimproc.Status IN (1,4,7) THEN claimproc.InsPayAmt WHEN claimproc.InsEstTotalOverride!=-1 THEN claimproc.InsEstTotalOverride \
                ELSE claimproc.InsPayEst END),0)*-1) InsPay,SUM(COALESCE((CASE WHEN claimproc.Status IN (1,4,7) THEN claimproc.WriteOff WHEN claimproc.WriteOffEstOverride!=-1 \
                THEN claimproc.WriteOffEstOverride WHEN claimproc.WriteOffEst!=-1 THEN claimproc.WriteOffEst ELSE 0 END),0)*-1) WriteOff,claimproc.ProcNum FROM claimproc \
                WHERE claimproc.Status!=2 GROUP BY claimproc.ProcNum )procClaimProc ON procClaimProc.ProcNum=procedurelog.ProcNum LEFT JOIN ( SELECT SUM(paysplit.SplitAmt)*-1 SplitAmt,paysplit.ProcNum \
                FROM paysplit WHERE paysplit.PayPlanNum=0 GROUP BY paysplit.ProcNum )procSplit ON procSplit.ProcNum=procedurelog.ProcNum UNION ALL \
                SELECT adjustment.PatNum,adjustment.AdjAmt + COALESCE(adjSplit.SplitAmt,0) Fee,payplanlink.PayPlanLinkNum LinkNum,0 ProcNum,adjustment.AdjDate AgeDate FROM payplanlink \
                INNER JOIN adjustment ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType=1 LEFT JOIN ( SELECT SUM(COALESCE(paysplit.SplitAmt,0))*-1 SplitAmt,paysplit.AdjNum \
                FROM paysplit WHERE paysplit.PayPlanNum=0 GROUP BY paysplit.AdjNum )adjSplit ON adjSplit.AdjNum=adjustment.AdjNum ) prodlink ON prodlink.LinkNum=payplanlink.PayPlanLinkNum \
                WHERE prodlink.AgeDate <= {d} ",
                aged(",prodlink.ProcNum AgedProcNum,prodlink.AgeDate AgedProcDate")
            ));
        }
        if o.pat_payments {
            let mut q = format!("SELECT 'PatPay' TranType,ps.PatNum,ps.DatePay TranDate,-ps.SplitAmt TranAmount{zero_aged} FROM paysplit ps WHERE ps.SplitAmt != 0 AND ps.DatePay <= {d} ");
            if !(o.pp_charges && o.pp_production) {
                q += "AND ps.PayPlanNum = 0 ";
            }
            let hidden: Vec<String> = self.db.select::<Def>("WHERE Category = ? AND ItemValue != ''", (DefCat::PaySplitUnearnedType.0,))?.iter().map(|x| x.def_num.to_string()).collect();
            if !hidden.is_empty() {
                q += &format!("AND ps.UnearnedType NOT IN ({}) ", hidden.join(","));
            }
            parts.push(q);
        }
        if o.ins_ests {
            parts.push(format!(
                "SELECT 'InsEst' TranType,cp.PatNum,cp.DateCP TranDate,-cp.InsPayEst TranAmount{zero_aged} FROM claimproc cp WHERE cp.Status = 0 AND cp.InsPayEst != 0 AND cp.DateCP <= {d}"
            ));
        }
        c += &parts.join(" UNION ALL ");
        if by_proc {
            c += &format!(
                ") tranbyproc GROUP BY tranbyproc.PatNum,tranbyproc.AgedProcNum,tranbyproc.TranDate,{tran_type},(CASE WHEN tranbyproc.AgedProcNum=0 AND tranbyproc.TranAmount >= 0 THEN 'credit' \
                WHEN tranbyproc.AgedProcNum=0 AND tranbyproc.TranAmount < 0 THEN 'charge' ELSE 'SumByProcAndDate' END)"
            );
        }
        c += ")trans INNER JOIN patient p ON p.PatNum=trans.PatNum GROUP BY ";
        c += if o.by_family { "p.Guarantor " } else { "p.PatNum " };
        if by_proc && !o.age_credits {
            c += ") transSums";
        }
        c += ") tSums) guarAging INNER JOIN patient ON patient.PatNum=guarAging.PatNum WHERE TRUE ";
        if !o.all_bill && !o.bill_sel.is_empty() {
            c += &format!(" AND patient.BillingType IN ({}) ", o.bill_sel.iter().map(|i| o.bill_types[*i].def_num.to_string()).collect::<Vec<_>>().join(","));
        }
        if !o.all_provs && !o.prov_sel.is_empty() {
            c += &format!(" AND patient.PriProv IN ({}) ", o.prov_sel.iter().map(|i| o.provs[*i].prov_num.to_string()).collect::<Vec<_>>().join(","));
        }
        if !o.all_clin && !o.clin_sel.is_empty() {
            c += &format!(" AND patient.ClinicNum IN ({}) ", o.clin_sel.iter().map(|i| o.clinics[*i].clinic_num.to_string()).collect::<Vec<_>>().join(","));
        }
        if o.exclude_inactive {
            c += " AND patient.PatStatus != 2 ";
        }
        if o.exclude_archive {
            c += " AND patient.PatStatus != 3 ";
        }
        if o.exclude_bad_address {
            c += " AND patient.Zip != '' ";
        }
        c += match o.age {
            30 => " AND (guarAging.Bal_31_60 != 0 OR guarAging.Bal_61_90 != 0 OR guarAging.BalOver90 != 0) ",
            60 => " AND (guarAging.Bal_61_90 != 0 OR guarAging.BalOver90 != 0) ",
            90 => " AND (guarAging.BalOver90 != 0) ",
            _ => " AND (guarAging.BalOver90 != 0 OR guarAging.Bal_61_90 != 0 OR guarAging.Bal_31_60 != 0 OR guarAging.Bal_0_30 != 0) ",
        };
        c += match o.negative {
            0 => " AND guarAging.BalTotal > 0 ",
            1 => " AND guarAging.BalTotal != 0 ",
            _ => " AND guarAging.BalTotal < 0 ",
        };
        c += " ORDER BY patient.LName, patient.FName ";
        let rows = text_rows(&mut self.db, &c)?;
        Ok(rows
            .iter()
            .map(|r| AgingPat {
                f_name: cell_text(&r[0]),
                l_name: cell_text(&r[1]),
                pat_num: cell_f64(&r[2]) as i64,
                b0: cell_f64(&r[3]),
                b30: cell_f64(&r[4]),
                b60: cell_f64(&r[5]),
                b90: cell_f64(&r[6]),
                total: cell_f64(&r[7]),
            })
            .collect())
    }

    /// The totals row.
    pub fn custom_aging_totals(rows: &[AgingPat]) -> Vec<String> {
        let s = |g: fn(&AgingPat) -> f64| rows.iter().map(g).sum::<f64>();
        vec!["Totals:".into(), f(s(|r| r.b0)), f(s(|r| r.b30)), f(s(|r| r.b60)), f(s(|r| r.b90)), f(s(|r| r.total))]
    }
}

impl Session {
    /// butPrint_Click: the rows shown as a report ("The report has no results..." when the grid is empty).
    pub fn custom_aging_report(&mut self, o: &CustomAgingOpts, rows: &[AgingPat]) -> Result<crate::report::ReportOutput> {
        use crate::report_daily::{qc, Kind, Layout, Query};
        use cd_model::table::Val;
        if rows.is_empty() {
            return fail("The report has no results to show. Please click 'Refresh' to populate the grid first.");
        }
        let date = parse_short_date(&o.date).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let mut inc: Vec<String> = [
            (o.procs, "Procedure Fees"),
            (o.adjustments, "Adjustments"),
            (o.pp_charges, "Pay Plan Charges"),
            (o.pp_production, "Pay Plan Production"),
            (o.pat_payments, "Patient Payments"),
            (o.ins_payments, "Insurance Payments"),
            (o.ins_ests, "Insurance Estimates"),
            (o.writeoffs, "Writeoffs"),
            (o.writeoff_ests, "Writeoff Estimates"),
        ]
        .iter()
        .filter(|x| x.0)
        .map(|x| x.1.to_string())
        .collect();
        if inc.len() > 5 {
            let i = inc.len().div_ceil(2);
            inc[i] = format!("\r\n{}", inc[i]);
        }
        let balance = match o.age {
            30 => "Over 30 Days",
            60 => "Over 60 Days",
            90 => "Over 90 Days",
            _ => "Any Balance",
        };
        let bills = if o.all_bill { "All Billing Types".to_string() } else { o.bill_sel.iter().map(|i| o.bill_types[*i].item_name.clone()).collect::<Vec<_>>().join(", ") };
        let provs = if o.all_provs { "All Providers".to_string() } else { o.prov_sel.iter().map(|i| o.provs[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let data: Vec<Vec<Val>> = rows.iter().map(|r| r.cells().into_iter().map(Val::Str).collect()).collect();
        let cols = vec![
            qc(if o.by_family { "GUARANTOR" } else { "PATIENT" }, 160.0, Kind::Str),
            qc("0-30 DAYS", 75.0, Kind::Num),
            qc("31-60 DAYS", 75.0, Kind::Num),
            qc("61-90 DAYS", 75.0, Kind::Num),
            qc("> 90 DAYS", 75.0, Kind::Num),
            qc("TOTAL", 80.0, Kind::Num),
        ];
        let names = ["Patient", "0_30", "31_60", "61_90", "Over90", "BatTotal"].iter().map(|x| x.to_string()).collect();
        let q = Query { title: format!("Date {}", short_date_raw(self.today())), names, rows: data, cols, group: 1, ..Default::default() };
        Ok(Layout {
            title: "Custom Aging of Accounts Receivable".into(),
            subtitles: vec![practice, format!("As of {}", short_date_raw(date)), format!("For: {}", inc.join(", ")), balance.into(), bills, provs, if o.all_clin { "All Clinics".into() } else { o.clin_sel.iter().map(|i| o.clinics[*i].abbr.clone()).collect::<Vec<_>>().join(", ") }],
            queries: vec![q],
            print: crate::report_daily::PrintOpts {
                name: "Custom Aging of Accounts Receivable".into(),
                title_name: "Custom Aging Report".into(),
                sub_names: ["PracTitle", "AsOf", "AgeInc", match o.age { 30 => "Over30", 60 => "Over60", 90 => "Over90", _ => "Balance" }, "BillingTypes", "Providers", "Clinics"].iter().map(|x| x.to_string()).collect(),
                ..Default::default()
            },
        }
        .render())
    }
}
