//! Overpaid Procedures (FormRpProcOverpaid's report, RpProcOverpaid.GetOverPaidProcs).
use super::*;
use crate::{fail, Result, Session};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct ProcOverpaidOpts {
    pub date_from: NaiveDate,
    pub date_to: NaiveDate,
    /// 0 for all patients.
    pub pat_num: i64,
    /// None: "All".
    pub provs: Option<Vec<i64>>,
    pub only_ins_or_wo: bool,
    /// comboBoxMultiClinics (All with hidden, Unassigned), clinics on (Overpaid Procedures).
    pub clinics: crate::clinics_reports::ClinicCombo,
}

impl Session {
    pub fn rpt_proc_overpaid_defaults(&mut self) -> ProcOverpaidOpts {
        let t = self.today();
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicCombo::load(&mut self.db, &user, true, true, true, "Unassigned").unwrap_or_default();
        ProcOverpaidOpts { date_from: t.checked_sub_months(chrono::Months::new(1)).unwrap_or(t), date_to: t, pat_num: 0, provs: None, only_ins_or_wo: false, clinics }
    }

    pub fn rpt_proc_overpaid(&mut self, o: &ProcOverpaidOpts) -> Result<ReportOutput> {
        if o.date_from > o.date_to {
            return fail("Please fix the dates.");
        }
        let unearned: Vec<i64> = self
            .db
            .select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?
            .into_iter()
            .filter(|d| !d.item_value.is_empty())
            .map(|d| d.def_num)
            .collect();
        let report_provs: Vec<i64> = self.report_providers()?.iter().map(|p| p.prov_num).collect();
        // ComboBoxProv.GetSelectedProvNums: every listed provider when All is selected.
        let provs = o.provs.clone().unwrap_or(report_provs);
        let (a, b) = (qd(o.date_from), qd(o.date_to));
        let mut q = "SELECT ".to_string();
        q += if self.rm_pref_bool("ReportsShowPatNum")? {
            "CONCAT(CAST(patient.PatNum AS CHAR),'-',patient.LName,', ',patient.FName,' ',patient.MiddleI)"
        } else {
            "CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI)"
        };
        q += &format!(
            " AS 'patientName', procedurelog.ProcDate, procedurecode.ProcCode, procedurelog.ToothNum, provider.Abbr, (procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)) AS fee, \
patient.PatNum, procedurelog.ProcNum FROM procedurelog INNER JOIN patient ON patient.PatNum=procedurelog.PatNum INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum \
INNER JOIN provider ON provider.ProvNum=procedurelog.ProvNum WHERE procedurelog.ProcStatus=2 AND procedurelog.ProcDate BETWEEN {a} AND {b} AND procedurelog.ProcFee>=0 "
        );
        if !provs.is_empty() {
            q += &format!("AND procedurelog.ProvNum IN ({}) ", super::aging::join(&provs));
        }
        let user = self.user.clone();
        let clin = o.clinics.nums(&mut self.db, &user)?;
        if !clin.is_empty() {
            q += &format!("AND procedurelog.ClinicNum IN ({}) ", super::aging::join(&clin));
        }
        if o.pat_num > 0 {
            q += &format!("AND procedurelog.PatNum={} ", o.pat_num);
        }
        q += "ORDER BY procedurelog.ProcDate,patientName,procedurecode.ProcCode,provider.Abbr";
        let procs = self.rm_rows(&q)?;
        let mut rows = vec![];
        if !procs.is_empty() {
            let mut pats: Vec<i64> = vec![];
            for p in &procs {
                let n = p[6].f() as i64;
                if !pats.contains(&n) {
                    pats.push(n);
                }
            }
            let pl = super::aging::join(&pats);
            let map = |rows: Vec<Vec<Raw>>| -> HashMap<i64, Vec<Raw>> { rows.into_iter().map(|r| (r[0].f() as i64, r)).collect() };
            let cps = map(self.rm_rows(&format!(
                "SELECT MIN(claimproc.ProcNum) ProcNum,MIN(claimproc.PatNum) PatNum,MIN(claimproc.ProcDate) ProcDate,SUM(claimproc.InsPayAmt) insPayAmt, SUM(claimproc.Writeoff) writeoff FROM claimproc \
WHERE claimproc.Status NOT IN(2,8,7,6,9) AND claimproc.ProcDate BETWEEN {a} AND {b} AND claimproc.PatNum IN({pl}) GROUP BY claimproc.ProcNum HAVING SUM(claimproc.InsPayAmt+claimproc.Writeoff)>0 ORDER BY NULL"
            ))?);
            let mut q = format!("SELECT paysplit.ProcNum,SUM(paysplit.SplitAmt) ptAmt FROM paysplit WHERE paysplit.ProcNum>0 AND paysplit.PatNum IN({pl}) ");
            if !unearned.is_empty() {
                q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", super::aging::join(&unearned));
            }
            q += "GROUP BY paysplit.ProcNum ORDER BY NULL";
            let pays = map(self.rm_rows(&q)?);
            let adjs = map(self.rm_rows(&format!(
                "SELECT adjustment.ProcNum,SUM(adjustment.AdjAmt) AdjAmt FROM adjustment WHERE adjustment.ProcNum>0 AND adjustment.PatNum IN({pl}) GROUP BY adjustment.ProcNum ORDER BY NULL"
            ))?);
            // A dictionary keyed by ProcNum keeps the query's order.
            let mut seen = vec![];
            for p in &procs {
                let pn = p[7].f() as i64;
                if seen.contains(&pn) {
                    continue;
                }
                seen.push(pn);
                let fee = p[5].f();
                let (ins, wo) = cps.get(&pn).map(|c| (c[3].f(), c[4].f())).unwrap_or((0.0, 0.0));
                let pt = pays.get(&pn).map(|c| c[1].f()).unwrap_or(0.0);
                let adj = adjs.get(&pn).map(|c| c[1].f()).unwrap_or(0.0);
                let over = fee - ins - wo - pt + adj;
                if over >= -0.0000001 {
                    continue;
                }
                if o.only_ins_or_wo && ins.abs() < 0.0000001 && wo.abs() < 0.0000001 {
                    continue;
                }
                rows.push(vec![p[0].clone(), p[1].clone(), p[2].clone(), p[3].clone(), p[4].clone(), Raw::F(fee), Raw::F(ins), Raw::F(wo), Raw::F(pt), Raw::F(adj), Raw::F(over)]);
            }
        }
        let mut rep = Report::new("Overpaid Procedures");
        rep.sub(self.rm_pref("PracticeTitle")?);
        // The range picker's To date carries 23:59:59, so it never equals From and both dates always show.
        rep.sub(format!("{} - {}", fmt_d(o.date_from), fmt_d(o.date_to)));
        if o.pat_num > 0 {
            if let Some(p) = self.db.select::<Patient>("WHERE PatNum = ?", (o.pat_num,))?.into_iter().next() {
                rep.sub(crate::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i));
            }
        }
        rep.sub(match &o.provs {
            None => "All Providers".to_string(),
            Some(p) => {
                let all = self.db.select::<Provider>("", ())?;
                let names: Vec<String> = p
                    .iter()
                    .map(|n| {
                        all.iter().rev().find(|x| x.prov_num == *n).map(|x| {
                            let mut s = format!("{} {}", x.f_name, x.l_name);
                            if !x.suffix.is_empty() {
                                s += &format!(", {}", x.suffix);
                            }
                            s
                        }).unwrap_or_default()
                    })
                    .collect();
                format!("For Providers: {}", names.join(","))
            }
        });
        if o.clinics.enabled {
            rep.sub(o.clinics.selected_string());
        }
        let mut qo = Query::new(fmt_d(self.today()));
        // The window's column widths (_colWidth*), the grid's and the printout's.
        qo.col("Patient Name", 125.0, Kind::Str)
            .col("Date", 80.0, Kind::Date)
            .col("Code", 50.0, Kind::Str)
            .col("Tth", 25.0, Kind::Str)
            .col("Prov", 85.0, Kind::Str)
            .col("Fee", 75.0, Kind::Num)
            .col("Ins Paid", 75.0, Kind::Num)
            .col("Write-off", 75.0, Kind::Num)
            .col("Pt Paid", 75.0, Kind::Num)
            .col("Adjust", 70.0, Kind::Num)
            .col("Overpayment", 85.0, Kind::Num);
        qo.rows = rows;
        let mut subs = vec!["Practice Name", "Report Dates"];
        if rep.subtitles.len() == 4 + usize::from(o.clinics.enabled) {
            subs.push("Patient");
        }
        subs.push("Providers");
        subs.push("Clinics");
        rep.named("Overpaid Procedures", &subs);
        rep.queries.push(qo);
        Ok(rep.output())
    }
}
