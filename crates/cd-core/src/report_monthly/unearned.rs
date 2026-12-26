//! Unearned Income (FormRpUnearnedIncome): its four tabs, Unearned Allocation, Net Unearned Income, Line Item Unearned
//! Income and Unearned Accounts (RpUnearnedIncome).
use super::*;
use crate::{fail, Result, Session};
use std::collections::HashMap;

/// The tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnearnedKind {
    Allocation,
    Net,
    LineItem,
    Accounts,
}

#[derive(Clone, Debug)]
pub struct UnearnedOpts {
    pub kind: UnearnedKind,
    /// None: "All" checked.
    pub provs: Option<Vec<i64>>,
    pub types: Option<Vec<i64>>,
    pub exclude_zero: bool,
    pub show_prov: bool,
    pub date_from: NaiveDate,
    pub date_to: NaiveDate,
    /// The tab's clinic list with its All box (clinics on).
    pub clinics: crate::clinics_reports::ClinicList,
}

fn fmt_f(x: f64) -> String {
    fmt_n(x).replace(',', "")
}

impl Session {
    /// Load: Show Provider from AllowPrepayProvider; Allocation excludes zero; line items last month.
    pub fn rpt_unearned_defaults(&mut self, kind: UnearnedKind) -> Result<UnearnedOpts> {
        let t = self.today();
        let first = t.with_day(1).unwrap();
        Ok(UnearnedOpts {
            kind,
            provs: None,
            types: None,
            exclude_zero: kind == UnearnedKind::Allocation,
            show_prov: self.rm_pref_bool("AllowPrepayProvider")?,
            date_from: first.checked_sub_months(chrono::Months::new(1)).unwrap(),
            date_to: first - chrono::Duration::days(1),
            clinics: {
                let user = self.user.clone();
                let mut c = crate::clinics_reports::ClinicList::load(&mut self.db, &user)?;
                // Checking All clears the list (the tabs' CheckedChanged), which Load does at headquarters.
                if c.all {
                    c.sel.clear();
                }
                c
            },
        })
    }

    /// The unearned types listed: PaySplitUnearnedType defs, not hidden.
    pub fn rpt_unearned_types(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::PaySplitUnearnedType.0,))?)
    }

    fn rm_hidden_unearned(&mut self) -> Result<Vec<i64>> {
        Ok(self
            .db
            .select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?
            .into_iter()
            .filter(|d| !d.item_value.is_empty())
            .map(|d| d.def_num)
            .collect())
    }

    /// Procedures.GetRemainingProcsForFamilies: (guarantor, remaining, PatNum, CodeNum, ProcDate, fee total).
    fn remaining_procs(&mut self, guars: &[i64]) -> Result<Vec<(i64, f64, i64, i64, NaiveDate, f64)>> {
        if guars.is_empty() {
            return Ok(vec![]);
        }
        let fam = self.rm_family_pat_nums(guars)?;
        if fam.is_empty() {
            return Ok(vec![]);
        }
        let f = super::aging::join(&fam);
        let rows = self.rm_rows(&format!(
            "SELECT patient.Guarantor, (procedurelog.ProcFee *(procedurelog.BaseUnits + procedurelog.UnitQty)) + COALESCE(adj.AdjAmt,0) - (COALESCE(cp.WriteOff,0) + COALESCE(cp.InsPay,0) + COALESCE(cp.InsEst,0) + COALESCE(patpay.Amt,0)) RemAmt, \
procedurelog.PatNum,procedurelog.CodeNum,procedurelog.ProcDate,procedurelog.ProcFee,procedurelog.BaseUnits,procedurelog.UnitQty FROM procedurelog LEFT JOIN ( SELECT claimproc.ProcNum, \
SUM(CASE WHEN claimproc.Status IN (0,1,4,7) THEN claimproc.WriteOff END) AS WriteOff, SUM(CASE WHEN claimproc.Status IN (1,4) THEN claimproc.InsPayAmt END) AS InsPay, \
SUM(CASE WHEN claimproc.Status = 0 THEN claimproc.InsPayEst END) AS InsEst FROM claimproc WHERE claimproc.Status IN (0,1,4,7) AND claimproc.PatNum IN ({f}) AND claimproc.ProcNum != 0 \
GROUP BY claimproc.ProcNum )cp ON cp.ProcNum = procedurelog.ProcNum LEFT JOIN ( SELECT adjustment.ProcNum, SUM(adjustment.AdjAmt) AdjAmt FROM adjustment WHERE adjustment.PatNum IN ({f}) \
AND adjustment.ProcNum != 0 GROUP BY adjustment.ProcNum )adj ON adj.ProcNum = procedurelog.ProcNum LEFT JOIN ( SELECT paysplit.ProcNum, SUM(paysplit.SplitAmt) Amt FROM paysplit \
WHERE paysplit.PatNum IN ({f}) AND paysplit.ProcNum != 0 GROUP BY paysplit.ProcNum )patpay ON patpay.ProcNum = procedurelog.ProcNum INNER JOIN patient ON patient.PatNum = procedurelog.PatNum \
WHERE procedurelog.ProcStatus = 2 AND procedurelog.PatNum IN ({f}) AND (procedurelog.ProcFee *(procedurelog.BaseUnits + procedurelog.UnitQty)) + COALESCE(adj.AdjAmt,0) \
- (COALESCE(cp.WriteOff,0) + COALESCE(cp.InsPay,0) + COALESCE(cp.InsEst,0) + COALESCE(patpay.Amt,0)) > 0.005"
        ))?;
        Ok(rows
            .iter()
            .map(|r| {
                let qty = (r[6].f() as i64 + r[7].f() as i64).max(1) as f64;
                (
                    r[0].f() as i64,
                    r[1].f(),
                    r[2].f() as i64,
                    r[3].f() as i64,
                    crate::format::parse_db_date(&r[4].text()).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap()),
                    r[5].f() * qty,
                )
            })
            .collect())
    }

    /// Patients.GetAllFamilyPatNums: everyone in those families but the deleted.
    fn rm_family_pat_nums(&mut self, pats: &[i64]) -> Result<Vec<i64>> {
        Ok(self
            .rm_rows(&format!(
                "SELECT patient.PatNum FROM patient INNER JOIN (SELECT DISTINCT Guarantor FROM patient WHERE PatNum IN ({})) guarnums ON guarnums.Guarantor=patient.Guarantor WHERE patient.PatStatus!=4",
                super::aging::join(pats)
            ))?
            .iter()
            .map(|r| r[0].f() as i64)
            .collect())
    }

    /// Ledgers.GetBalancesForFamilies: BalTotal of the aging query as of today.
    fn family_balances(&mut self, guars: &[i64]) -> Result<HashMap<i64, f64>> {
        let g: Vec<i64> = guars.iter().copied().filter(|x| *x > 0).collect();
        let fam = if g.is_empty() {
            String::new()
        } else {
            self.rm_rows(&format!("SELECT PatNum FROM patient WHERE Guarantor IN ({})", super::aging::join(&g)))?.iter().map(|r| r[0].text()).collect::<Vec<_>>().join(",")
        };
        let sql = self.aging_sql(&AgingSql {
            as_of: self.today(),
            family_pat_nums: fam,
            is_historic: false,
            is_ins_pay_wo_combined: true,
            has_date_last_pay: false,
            is_group_by_guar: true,
            is_wo_aged: false,
            do_age_pat_pay_plan_payments: false,
            do_exclude_income_transfers: false,
        })?;
        let rows = self.db.rows_text(&sql)?;
        // PatNum, BalOver90, Bal_61_90, Bal_31_60, Bal_0_30, BalTotal, ...
        Ok(rows.iter().map(|r| (Raw::from_val(&r[0]).f() as i64, Raw::from_val(&r[5]).f())).collect())
    }

    pub fn rpt_unearned(&mut self, o: &UnearnedOpts) -> Result<ReportOutput> {
        match o.kind {
            UnearnedKind::Allocation => self.rpt_unearned_allocation(o),
            UnearnedKind::Net => self.rpt_unearned_net(o),
            UnearnedKind::LineItem => self.rpt_unearned_line_items(o),
            UnearnedKind::Accounts => self.rpt_unearned_accounts(o),
        }
    }

    fn unearned_subtitles(&mut self, rep: &mut Report, o: &UnearnedOpts) -> Result<()> {
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(match &o.types {
            None => "All Unearned Types".to_string(),
            Some(t) => self.rpt_unearned_types()?.into_iter().filter(|d| t.contains(&d.def_num)).map(|d| d.item_name).collect::<Vec<_>>().join(", "),
        });
        rep.sub(match &o.provs {
            None => "All Providers".to_string(),
            Some(p) => self.report_providers()?.into_iter().filter(|x| p.contains(&x.prov_num)).map(|x| x.abbr).collect::<Vec<_>>().join(", "),
        });
        rep.print.sub_names = ["Practice Title", "UnearnedTypes", if o.provs.is_none() { "Provs" } else { "ProvNames" }, "Clinics"].iter().map(|x| x.to_string()).collect();
        Ok(())
    }

    /// listClinicNums: the selected clinics; with All, Union every clinic the user may see (hidden too) and 0
    /// (AddHiddenClinicNums). Empty when clinics are off.
    fn unearned_clinics(&mut self, o: &UnearnedOpts) -> Result<Vec<i64>> {
        let c = &o.clinics;
        if !c.enabled {
            return Ok(vec![]);
        }
        let mut v: Vec<i64> = c.sel.iter().filter_map(|i| c.clinics.get(*i)).map(|x| x.clinic_num).collect();
        if c.all {
            let user = self.user.clone();
            for n in crate::clinics::all_for_user(&mut self.db, &user)?.into_iter().map(|x| x.clinic_num).chain(std::iter::once(0)) {
                if !v.contains(&n) {
                    v.push(n);
                }
            }
        }
        Ok(v)
    }

    /// The Clinics subtitle (clinics on): "All Clinics", else the selected Abbrs joined by `sep`.
    fn unearned_clinic_sub(rep: &mut Report, o: &UnearnedOpts, sep: &str) {
        let c = &o.clinics;
        if !c.enabled {
            return;
        }
        rep.sub(if c.all { "All Clinics".to_string() } else { c.sel.iter().filter_map(|i| c.clinics.get(*i)).map(|x| x.abbr.clone()).collect::<Vec<_>>().join(sep) });
    }

    fn check_clinics(o: &UnearnedOpts) -> Result<()> {
        if o.clinics.enabled && !o.clinics.all && o.clinics.sel.is_empty() {
            return fail("At least one clinic must be selected.");
        }
        Ok(())
    }

    fn check_unearned(o: &UnearnedOpts) -> Result<()> {
        Self::check_clinics(o)?;
        if o.provs.as_ref().is_some_and(|p| p.is_empty()) {
            return fail("At least one provider must be selected.");
        }
        if o.types.as_ref().is_some_and(|p| p.is_empty()) {
            return fail("At least one unearned type must be selected.");
        }
        Ok(())
    }

    fn rpt_unearned_allocation(&mut self, o: &UnearnedOpts) -> Result<ReportOutput> {
        Self::check_unearned(o)?;
        let hidden = self.rm_hidden_unearned()?;
        let provs = o.provs.clone().unwrap_or_default();
        let types = o.types.clone().unwrap_or_default();
        let sp = o.show_prov;
        let mut q = format!(
            "SELECT patient.Guarantor, MIN(paysplit.DatePay) DatePay, SUM(paysplit.SplitAmt) UnallocAmt{} FROM paysplit INNER JOIN patient ON patient.PatNum = paysplit.PatNum ",
            if sp { ", provider.Abbr" } else { "" }
        );
        let clin = self.unearned_clinics(o)?;
        if !clin.is_empty() || !provs.is_empty() {
            q += "INNER JOIN patient guar ON guar.PatNum = patient.Guarantor ";
            if !clin.is_empty() {
                q += &format!("AND guar.ClinicNum IN ({}) ", super::aging::join(&clin));
            }
            if !provs.is_empty() {
                q += &format!("AND guar.PriProv IN ({}) ", super::aging::join(&provs));
            }
        }
        if sp {
            q += "LEFT JOIN provider ON provider.ProvNum = paysplit.ProvNum ";
        }
        q += "WHERE paysplit.UnearnedType != 0 ";
        if !types.is_empty() {
            q += &format!("AND paysplit.UnearnedType IN ({}) ", super::aging::join(&types));
        }
        if !hidden.is_empty() {
            q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", super::aging::join(&hidden));
        }
        q += &format!("GROUP BY patient.Guarantor{} ", if sp { ", provider.Abbr" } else { "" });
        if o.exclude_zero {
            q += "HAVING ABS(UnallocAmt) > 0.005 ";
        }
        let unalloc = self.rm_rows(&q)?;
        let guars: Vec<i64> = unalloc.iter().map(|r| r[0].f() as i64).collect();
        let rem = self.remaining_procs(&guars)?;
        let bals = if guars.is_empty() { HashMap::new() } else { self.family_balances(&guars)? };
        let fam = if guars.is_empty() { vec![] } else { self.rm_family_pat_nums(&guars)? };
        let names: HashMap<i64, String> = if fam.is_empty() {
            HashMap::new()
        } else {
            self.rm_rows(&format!("SELECT PatNum,LName,FName,Preferred,MiddleI FROM patient WHERE PatNum IN ({})", super::aging::join(&fam)))?
                .iter()
                .map(|r| (r[0].f() as i64, crate::format::name_lf(&r[1].text(), &r[2].text(), &r[3].text(), &r[4].text())))
                .collect()
        };
        let codes: HashMap<i64, String> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c.proc_code)).collect();
        let width = if sp { 10 } else { 9 };
        let mut rows = vec![];
        for (i, g) in unalloc.iter().enumerate() {
            let guar = g[0].f() as i64;
            let first = crate::format::parse_db_date(&g[1].text()).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
            let amt = g[2].f();
            let mut mine: Vec<_> = rem.iter().filter(|p| p.0 == guar && p.4 >= first).collect();
            if mine.is_empty() {
                continue;
            }
            mine.sort_by_key(|p| p.4);
            let fam_rem: f64 = mine.iter().map(|p| (p.1 * 100.0).round()).sum::<f64>() / 100.0;
            let mut row = vec![
                s(names.get(&guar).cloned().unwrap_or_default()),
                s(fmt_f(bals.get(&guar).copied().unwrap_or(0.0))),
                s(fmt_f(amt)),
                s(fmt_f(fam_rem)),
            ];
            if sp {
                row.push(g[3].clone());
            }
            row.resize(width, s(""));
            rows.push(row);
            if i + 1 < unalloc.len() && unalloc[i + 1][0].f() as i64 == guar {
                continue;
            }
            for p in mine {
                let mut row = vec![s(""), s(""), s(""), s("")];
                if sp {
                    row.push(s(""));
                }
                row.extend([s(names.get(&p.2).cloned().unwrap_or_default()), s(codes.get(&p.3).cloned().unwrap_or_default()), s(fmt_d(p.4)), s(fmt_f(p.5)), s(fmt_f(p.1))]);
                rows.push(row);
            }
        }
        let mut rep = Report::new("Unearned Allocation Report");
        self.unearned_subtitles(&mut rep, o)?;
        Self::unearned_clinic_sub(&mut rep, o, ", ");
        rep.print.name = "Unearned Allocation Report".into();
        rep.print.landscape = true;
        let mut qo = Query::new("Unearned Allocation Report");
        let mut st = crate::report_daily::QStyle::default();
        st.bold = ["Guarantor", "FamBal", "FamUnearned", "FamRemAmt", "Prov"].iter().filter(|c| sp || **c != "Prov").map(|x| x.to_string()).collect();
        qo.style = Some(st);
        qo.col("Guarantor", 150.0, Kind::Str).col("FamBal", 100.0, Kind::Str).col("FamUnearned", 100.0, Kind::Str).col("FamRemAmt", 100.0, Kind::Str);
        if sp {
            qo.col("Prov", 50.0, Kind::Str);
        }
        qo.col("Patient", 150.0, Kind::Str).col("Code", 50.0, Kind::Str).col("Date", 80.0, Kind::Str).col("Fee", 100.0, Kind::Str).col("RemAmt", 100.0, Kind::Str);
        qo.rows = rows;
        rep.queries.push(qo);
        Ok(rep.output())
    }

    fn rpt_unearned_net(&mut self, o: &UnearnedOpts) -> Result<ReportOutput> {
        Self::check_unearned(o)?;
        let hidden = self.rm_hidden_unearned()?;
        let provs = o.provs.clone().unwrap_or_default();
        let types = o.types.clone().unwrap_or_default();
        let mut q = "SELECT patient.Guarantor, paysplit.PatNum, patient.FName, patient.LName, guar.FName GuarF, guar.LName GuarL,SUM(paysplit.SplitAmt) UnallocatedAmt FROM paysplit \
INNER JOIN patient ON patient.PatNum = paysplit.PatNum "
            .to_string();
        let clin = self.unearned_clinics(o)?;
        if !clin.is_empty() {
            q += &format!("AND patient.ClinicNum IN ({}) ", super::aging::join(&clin));
        }
        if !provs.is_empty() {
            q += &format!("AND patient.PriProv IN ({}) ", super::aging::join(&provs));
        }
        q += "INNER JOIN patient guar ON guar.PatNum = patient.Guarantor WHERE paysplit.UnearnedType != 0 ";
        if !types.is_empty() {
            q += &format!("AND paysplit.UnearnedType IN ({}) ", super::aging::join(&types));
        }
        if !hidden.is_empty() {
            q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", super::aging::join(&hidden));
        }
        q += "GROUP BY paysplit.PatNum ";
        if o.exclude_zero {
            q += "HAVING ABS(UnallocatedAmt) > 0.005 ";
        }
        let unalloc = self.rm_rows(&q)?;
        let guars: Vec<i64> = unalloc.iter().map(|r| r[0].f() as i64).collect();
        let mut rows = vec![];
        if !guars.is_empty() {
            let rem = self.remaining_procs(&guars)?;
            let bals = self.family_balances(&guars)?;
            for r in &unalloc {
                let g = r[0].f() as i64;
                if rem.iter().any(|p| p.0 == g) {
                    continue;
                }
                rows.push(vec![
                    s(format!("{}, {}", r[3].text(), r[2].text())),
                    s(format!("{}, {}", r[5].text(), r[4].text())),
                    Raw::F(r[6].f()),
                    s(fmt_f(bals.get(&g).copied().unwrap_or(0.0))),
                ]);
            }
        }
        let mut rep = Report::new("Net Unearned Income");
        self.unearned_subtitles(&mut rep, o)?;
        Self::unearned_clinic_sub(&mut rep, o, ", ");
        rep.print.name = "Net Unearned Income Report".into();
        let mut qo = Query::new("");
        qo.col("Patient", 170.0, Kind::Str).col("Guarantor", 170.0, Kind::Str).col("Unearned Amt", 100.0, Kind::Num).col("Fam Bal", 100.0, Kind::Str);
        qo.rows = rows;
        rep.queries.push(qo);
        Ok(rep.output())
    }

    fn rpt_unearned_line_items(&mut self, o: &UnearnedOpts) -> Result<ReportOutput> {
        if o.date_to < o.date_from {
            return fail("End date cannot be before start date.");
        }
        Self::check_clinics(o)?;
        let on = o.clinics.enabled;
        let clin = self.unearned_clinics(o)?;
        let hidden = self.rm_hidden_unearned()?;
        let mut q = format!(
            "SELECT results.DatePay,CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI) Patient,definition.ItemName,{}{}results.SplitAmt FROM (SELECT SplitNum,DatePay,PatNum,UnearnedType,ClinicNum,SplitAmt,ProvNum FROM paysplit \
WHERE paysplit.DatePay >= {} AND paysplit.DatePay <= {} ",
            if on { "clinic.Abbr Clinic," } else { "" },
            if o.show_prov { "provider.Abbr," } else { "" },
            qd(o.date_from),
            qd(o.date_to)
        );
        if !hidden.is_empty() {
            q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", super::aging::join(&hidden));
        }
        if !clin.is_empty() {
            q += &format!("AND paysplit.ClinicNum IN ({}) ", super::aging::join(&clin));
        }
        q += "AND UnearnedType!=0 ) results INNER JOIN patient ON patient.PatNum=results.PatNum LEFT JOIN definition ON definition.DefNum=results.UnearnedType ";
        if o.show_prov {
            q += "LEFT JOIN provider on provider.ProvNum=results.ProvNum ";
        }
        if on {
            q += "LEFT JOIN clinic ON clinic.ClinicNum=results.ClinicNum ";
        }
        q += "ORDER BY results.DatePay,Patient,results.SplitNum";
        let rows = self.rm_rows(&q)?;
        let mut rep = Report::new("Line Item Unearned Income Activity");
        rep.named("Line Item Unearned Income Report", &["Practice Title", "Date", "Clinics"]);
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(format!("{} - {}", fmt_d(o.date_from), fmt_d(o.date_to)));
        Self::unearned_clinic_sub(&mut rep, o, ",");
        let mut qo = Query::new("");
        if on {
            qo.col("Date", 100.0, Kind::Date).col("Patient", 180.0, Kind::Str).col("Type", 120.0, Kind::Str).col("Clinic", 80.0, Kind::Str);
        } else {
            // A String column: the DataRow text of the date.
            qo.col("Date", 100.0, Kind::Str).col("Patient", 260.0, Kind::Str).col("Type", 120.0, Kind::Str);
        }
        if o.show_prov {
            qo.col("Prov", 50.0, Kind::Str);
        }
        qo.col("Amount", 100.0, Kind::Num);
        qo.rows = rows
            .into_iter()
            .map(|mut r| {
                if let Some(d) = crate::format::parse_db_date(&r[0].text()) {
                    r[0] = Raw::D(d.and_hms_opt(0, 0, 0).unwrap());
                }
                r
            })
            .collect();
        rep.queries.push(qo);
        Ok(rep.output())
    }

    fn rpt_unearned_accounts(&mut self, o: &UnearnedOpts) -> Result<ReportOutput> {
        Self::check_clinics(o)?;
        let on = o.clinics.enabled;
        let clin = self.unearned_clinics(o)?;
        let hidden = self.rm_hidden_unearned()?;
        let mut q = format!(
            "SELECT CONCAT(guar.LName,', ',guar.FName,' ',guar.MiddleI),GROUP_CONCAT(DISTINCT definition.ItemName ORDER BY definition.ItemName SEPARATOR ','){},SUM(splits.Amt) Amount FROM (\
SELECT paysplit.PatNum, paysplit.SplitAmt Amt,paysplit.UnearnedType FROM paysplit WHERE paysplit.UnearnedType!=0 ",
            if on { ",clinic.Abbr" } else { "" }
        );
        if !hidden.is_empty() {
            q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", super::aging::join(&hidden));
        }
        q += "GROUP BY paysplit.SplitNum) splits INNER JOIN patient ON patient.PatNum=splits.PatNum INNER JOIN patient guar ON guar.PatNum=patient.Guarantor \
LEFT JOIN definition ON definition.DefNum=splits.UnearnedType ";
        if on {
            q += "LEFT JOIN clinic ON clinic.ClinicNum=guar.ClinicNum ";
        }
        if !clin.is_empty() {
            q += &format!("WHERE guar.ClinicNum IN ({}) ", super::aging::join(&clin));
        }
        q += "GROUP BY guar.PatNum HAVING ABS(Amount) > 0.005 ORDER BY guar.LName, guar.FName, guar.MiddleI, Amount";
        let rows = self.rm_rows(&q)?;
        let mut rep = Report::new("Unearned Accounts");
        rep.named("Unearned Accounts Report", &["Practice Title", "Clinics"]);
        rep.sub(self.rm_pref("PracticeTitle")?);
        Self::unearned_clinic_sub(&mut rep, o, ",");
        let mut qo = Query::new("");
        if on {
            qo.col("Guarantor", 280.0, Kind::Str).col("Type", 120.0, Kind::Str).col("Clinic", 80.0, Kind::Str).col("Amount", 100.0, Kind::Num);
        } else {
            qo.col("Guarantor", 360.0, Kind::Str).col("Type", 120.0, Kind::Str).col("Amount", 100.0, Kind::Num);
        }
        qo.rows = rows;
        rep.queries.push(qo);
        Ok(rep.output())
    }
}
