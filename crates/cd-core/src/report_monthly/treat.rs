//! Presented Treatment Production (FormRpPresentedTreatmentProduction) and Presented Procedure Totals
//! (FormRpTreatPlanPresentationStatistics).
use super::*;
use crate::{fail, Result, Session};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct PresentedOpts {
    pub date1: NaiveDate,
    pub date2: NaiveDate,
    /// None: "All" users.
    pub users: Option<Vec<i64>>,
    pub first_presented: bool,
    /// Presenter (true) or the user who entered the plan.
    pub presenter: bool,
    /// Production: detailed or totals. Statistics: gross or net.
    pub detailed_or_gross: bool,
    /// listClin with checkAllClinics (clinics on): All checked and nothing selected at Load.
    pub clinics: crate::clinics_reports::ClinicPick,
}

struct Entry {
    presenter: String,
    user: i64,
    date_presented: NaiveDate,
    date_completed: NaiveDate,
    descript: String,
    gross: f64,
    writeoffs: f64,
    adj: f64,
    net: f64,
    status: i64,
    tp_num: i64,
    apt_num: i64,
    apt_status: i64,
}

fn date_of(r: &Raw) -> NaiveDate {
    crate::format::parse_db_date(&r.text()).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap())
}

impl Session {
    /// Load: last month; all users.
    pub fn rpt_presented_defaults(&mut self, statistics: bool) -> PresentedOpts {
        let t = self.today();
        let first = t.with_day(1).unwrap();
        let _ = statistics;
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicPick::load_all_checked(&mut self.db, &user).unwrap_or_default();
        PresentedOpts {
            clinics,
            date1: first.checked_sub_months(chrono::Months::new(1)).unwrap(),
            date2: first - chrono::Duration::days(1),
            users: None,
            first_presented: true,
            presenter: true,
            detailed_or_gross: true,
        }
    }

    /// The users list of both forms: Userods.GetDeepCopy(true), not hidden, by UserName.
    pub fn rpt_presented_users(&mut self) -> Result<Vec<(i64, String)>> {
        Ok(self.rm_rows("SELECT UserNum,UserName FROM userod WHERE IsHidden=0 ORDER BY UserName")?.iter().map(|r| (r[0].f() as i64, r[1].text())).collect())
    }

    fn rpt_user_names(&mut self) -> Result<HashMap<i64, String>> {
        Ok(self.rm_rows("SELECT UserNum,UserName FROM userod")?.iter().map(|r| (r[0].f() as i64, r[1].text())).collect())
    }

    fn rpt_users_subtitle(&mut self, o: &PresentedOpts, sep: &str) -> Result<String> {
        Ok(match &o.users {
            None => "All Users".into(),
            Some(u) => self.rpt_presented_users()?.into_iter().filter(|x| u.contains(&x.0)).map(|x| x.1).collect::<Vec<_>>().join(sep),
        })
    }

    fn rpt_proc_extras(&mut self, procs: &[i64], statuses: &str) -> Result<(Vec<Vec<Raw>>, Vec<Vec<Raw>>)> {
        if procs.is_empty() {
            return Ok((vec![], vec![]));
        }
        let list = super::aging::join(procs);
        let cps = self.rm_rows(&format!("SELECT ProcNum,Status,WriteOff,WriteOffEst,WriteOffEstOverride FROM claimproc WHERE ProcNum IN ({list}) AND Status IN ({statuses})"))?;
        let adjs = self.rm_rows(&format!("SELECT ProcNum,AdjAmt FROM adjustment WHERE ProcNum IN ({list})"))?;
        Ok((cps, adjs))
    }

    /// FormRpPresentedTreatmentProduction.butOK_Click with RpPresentedTreatmentProduction.
    pub fn rpt_presented_production(&mut self, o: &PresentedOpts) -> Result<ReportOutput> {
        if o.date2 < o.date1 {
            return fail("End date cannot be before start date.");
        }
        if o.users.as_ref().is_some_and(|u| u.is_empty()) {
            return fail("Please select at least one user.");
        }
        if o.clinics.enabled && !o.clinics.all && o.clinics.sel.is_empty() {
            return fail("Please select at least one clinic.");
        }
        let user_nums: Vec<i64> = match &o.users {
            Some(u) => u.clone(),
            None => self.rpt_presented_users()?.into_iter().map(|x| x.0).collect(),
        };
        let cu = self.user.clone();
        let clinic_nums = o.clinics.nums(&mut self.db, &cu)?;
        let mut cmd = format!(
            "SELECT ProcNum,ProcFee,UnitQty,BaseUnits,ClinicNum,CodeNum,ProcDate FROM procedurelog WHERE ProcStatus=2 AND ProcDate>={} AND ProcDate<={}",
            qd(o.date1),
            qd(o.date2)
        );
        if !clinic_nums.is_empty() {
            cmd += &format!(" AND ClinicNum IN ({})", super::aging::join(&clinic_nums));
        }
        let procs = self.rm_rows(&cmd)?;
        let nums: Vec<i64> = procs.iter().map(|r| r[0].f() as i64).collect();
        let tps = if nums.is_empty() { vec![] } else { self.rm_rows(&format!("SELECT TreatPlanNum,ProcNumOrig FROM proctp WHERE proctp.ProcNumOrig IN ({})", super::aging::join(&nums)))? };
        let tp_procs: Vec<i64> = tps.iter().map(|r| r[1].f() as i64).collect();
        let procs: Vec<&Vec<Raw>> = procs.iter().filter(|r| tp_procs.contains(&(r[0].f() as i64))).collect();
        let plans = if tps.is_empty() {
            vec![]
        } else {
            let tpn: Vec<i64> = tps.iter().map(|r| r[0].f() as i64).collect();
            self.rm_rows(&format!("SELECT TreatPlanNum,DateTP,UserNumPresenter,SecUserNumEntry FROM treatplan WHERE treatplan.TreatPlanNum IN ({})", super::aging::join(&tpn)))?
        };
        let pnums: Vec<i64> = procs.iter().map(|r| r[0].f() as i64).collect();
        let (cps, adjs) = self.rpt_proc_extras(&pnums, "1,4,7,0")?;
        let users = self.rpt_user_names()?;
        let codes: HashMap<i64, String> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c.descript)).collect();
        let mut entries = vec![];
        for p in procs {
            let pn = p[0].f() as i64;
            let qty = (p[2].f() as i64 + p[3].f() as i64).max(1) as f64;
            let mut gross = p[1].f() * qty;
            let wo_of = |st: &[i64]| cps.iter().filter(|c| c[0].f() as i64 == pn && st.contains(&(c[1].f() as i64))).map(|c| c[2].f()).sum::<f64>();
            gross -= wo_of(&[7]);
            let wo = wo_of(&[0, 1, 4]);
            let adj: f64 = adjs.iter().filter(|a| a[0].f() as i64 == pn).map(|a| a[1].f()).sum();
            let net = gross - wo + adj;
            let mut mine: Vec<&Vec<Raw>> = plans.iter().filter(|t| tps.iter().any(|x| x[0].f() == t[0].f() && x[1].f() as i64 == pn)).collect();
            // OrderBy / OrderByDescending on DateTP, both stable, then First.
            if o.first_presented {
                mine.sort_by_key(|t| date_of(&t[1]));
            } else {
                mine.sort_by_key(|t| std::cmp::Reverse(date_of(&t[1])));
            }
            let tp = mine[0];
            let uid = if o.presenter { tp[2].f() as i64 } else { tp[3].f() as i64 };
            let name = users.get(&uid).cloned();
            entries.push(Entry {
                presenter: name.clone().unwrap_or_default(),
                user: if name.is_some() { uid } else { 0 },
                date_presented: date_of(&tp[1]),
                date_completed: date_of(&p[6]),
                descript: codes.get(&(p[5].f() as i64)).cloned().unwrap_or_default(),
                gross,
                writeoffs: wo,
                adj,
                net,
                status: 2,
                tp_num: 0,
                apt_num: 0,
                apt_status: 0,
            });
        }
        entries.retain(|e| user_nums.contains(&e.user));
        entries.sort_by(|a, b| crate::format::compare_codes(&a.presenter, &b.presenter).then(a.date_presented.cmp(&b.date_presented)));
        let none = |s: &str| if s.is_empty() { "None".to_string() } else { s.to_string() };
        let mut rep = Report::new("Presented Treatment Production");
        rep.sub(if o.detailed_or_gross { "Detailed Report" } else { "Totals Report" });
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(format!("{} - {}", fmt_d(o.date1), fmt_d(o.date2)));
        rep.sub(self.rpt_users_subtitle(o, ", ")?);
        if o.clinics.enabled {
            rep.sub(o.clinics.subtitle("All Clinics"));
        }
        let mut qo = Query::new("");
        if o.detailed_or_gross {
            qo.col("\r\nPresenter", 90.0, Kind::Str)
                .col("Date\r\nPresented", 75.0, Kind::Date)
                .col("Date\r\nCompleted", 75.0, Kind::Date)
                .col("\r\nDescript", 200.0, Kind::Str)
                .col("\r\nGrossProd", 90.0, Kind::Num)
                .col("\r\nWrite-offs", 90.0, Kind::Num)
                .col("\r\nAdjustments", 90.0, Kind::Num)
                .col("\r\nNetProduction", 90.0, Kind::Num);
            qo.rows = entries
                .iter()
                .map(|e| vec![s(none(&e.presenter)), Raw::D(e.date_presented.and_hms_opt(0, 0, 0).unwrap()), Raw::D(e.date_completed.and_hms_opt(0, 0, 0).unwrap()), s(e.descript.clone()), Raw::F(e.gross), Raw::F(e.writeoffs), Raw::F(e.adj), Raw::F(e.net)])
                .collect();
        } else {
            qo.col("Presenter", 100.0, Kind::Str).col("# of Procs", 70.0, Kind::Int).col("GrossProd", 100.0, Kind::Num).col("Write-offs", 100.0, Kind::Num).col("Adjustments", 100.0, Kind::Num).col("NetProduction", 100.0, Kind::Num);
            for g in group(&entries) {
                qo.rows.push(vec![
                    s(none(&g[0].presenter)),
                    s(g.len().to_string()),
                    Raw::F(g.iter().map(|e| e.gross).sum()),
                    Raw::F(g.iter().map(|e| e.writeoffs).sum()),
                    Raw::F(g.iter().map(|e| e.adj).sum()),
                    Raw::F(g.iter().map(|e| e.net).sum()),
                ]);
            }
        }
        // No ReportName and no page number, as 24.3's RunDetailed and RunTotals print it.
        rep.print.no_name = true;
        rep.print.no_page_num = true;
        rep.named("", &["SubTitle", "PracTitle", "Date", "Users", "Clinics"]);
        rep.queries.push(qo);
        Ok(rep.output())
    }

    /// FormRpTreatPlanPresentationStatistics.RunReport with RpTreatPlanPresentationStatistics.
    pub fn rpt_presented_statistics(&mut self, o: &PresentedOpts) -> Result<ReportOutput> {
        if o.date2 < o.date1 {
            return fail("End date cannot be before start date.");
        }
        if o.users.as_ref().is_some_and(|u| u.is_empty()) {
            return fail("Please select at least one user.");
        }
        if o.clinics.enabled && !o.clinics.all && o.clinics.sel.is_empty() {
            return fail("Please select at least one clinic.");
        }
        let plans = self.rm_rows(&format!(
            "SELECT TreatPlanNum, PatNum, DateTP, SecUserNumEntry, UserNumPresenter  FROM treatplan WHERE treatplan.TPStatus=0 AND DateTP>={} AND DateTP<={} ",
            qd(o.date1),
            qd(o.date2)
        ))?;
        let tpn: Vec<i64> = plans.iter().map(|r| r[0].f() as i64).collect();
        let tps = if tpn.is_empty() { vec![] } else { self.rm_rows(&format!("SELECT TreatPlanNum,PatNum,ProcNumOrig FROM proctp WHERE proctp.TreatPlanNum IN ({})", super::aging::join(&tpn)))? };
        // (ProcNumOrig, plan row) pairs, then the first per procedure by date (first or last presented), then plan number.
        let mut pairs: Vec<(i64, &Vec<Raw>)> = tps.iter().map(|t| (t[2].f() as i64, plans.iter().find(|p| p[0].f() == t[0].f()).unwrap())).collect();
        pairs.sort_by(|a, b| {
            let d = date_of(&a.1[2]).cmp(&date_of(&b.1[2]));
            a.0.cmp(&b.0).then(if o.first_presented { d } else { d.reverse() }).then((a.1[0].f() as i64).cmp(&(b.1[0].f() as i64)))
        });
        pairs.dedup_by_key(|x| x.0);
        let mut procs = if pairs.is_empty() {
            vec![]
        } else {
            let pn: Vec<i64> = pairs.iter().map(|x| x.0).collect();
            self.rm_rows(&format!(
                "SELECT ProcNum,CodeNum,AptNum,ProcDate,ClinicNum,ProcStatus,ProcFee,BaseUnits,UnitQty FROM procedurelog WHERE procedurelog.ProcNum IN ({}) AND procedurelog.ProcStatus IN (2,1)",
                super::aging::join(&pn)
            ))?
        };
        // hasClinicsEnabled && !hasAllClinics: only the selected clinics' procedures.
        if o.clinics.enabled && !o.clinics.all {
            let keep: Vec<i64> = o.clinics.selected_clinics().iter().map(|c| c.clinic_num).collect();
            procs.retain(|r| keep.contains(&(r[4].f() as i64)));
        }
        let pnums: Vec<i64> = procs.iter().map(|r| r[0].f() as i64).collect();
        let (cps, adjs) = self.rpt_proc_extras(&pnums, "7,0,1,4,6")?;
        let users = self.rpt_user_names()?;
        let codes: HashMap<i64, String> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c.descript)).collect();
        let apts: HashMap<i64, i64> = {
            let an: Vec<i64> = procs.iter().map(|r| r[2].f() as i64).collect();
            if an.is_empty() { HashMap::new() } else { self.rm_rows(&format!("SELECT AptNum,AptStatus FROM appointment WHERE AptNum IN ({})", super::aging::join(&an)))?.iter().map(|r| (r[0].f() as i64, r[1].f() as i64)).collect() }
        };
        let mut entries = vec![];
        for p in &procs {
            let pn = p[0].f() as i64;
            let status = p[5].f() as i64;
            let qty = (p[7].f() as i64 + p[8].f() as i64).max(1) as f64;
            let mine: Vec<&Vec<Raw>> = cps.iter().filter(|c| c[0].f() as i64 == pn).collect();
            let mut gross = p[6].f() * qty;
            let mut wo: f64 = mine.iter().filter(|c| c[1].f() as i64 == 7).map(|c| c[2].f()).sum();
            gross -= wo;
            if status == 2 {
                wo += mine.iter().filter(|c| [0, 1, 4].contains(&(c[1].f() as i64))).map(|c| c[2].f()).sum::<f64>();
            } else {
                for c in mine.iter().filter(|c| c[1].f() as i64 == 6) {
                    if c[4].f() == -1.0 {
                        if c[3].f() != -1.0 {
                            wo += c[3].f();
                        }
                    } else {
                        wo += c[4].f();
                    }
                }
            }
            let adj: f64 = adjs.iter().filter(|a| a[0].f() as i64 == pn).map(|a| a[1].f()).sum();
            let tp = pairs.iter().find(|x| x.0 == pn).unwrap().1;
            let uid = if o.presenter { tp[4].f() as i64 } else { tp[3].f() as i64 };
            let name = users.get(&uid).cloned();
            let apt = p[2].f() as i64;
            entries.push(Entry {
                presenter: name.clone().unwrap_or_default(),
                user: if name.is_some() { uid } else { 0 },
                date_presented: date_of(&tp[2]),
                date_completed: date_of(&p[3]),
                descript: codes.get(&(p[1].f() as i64)).cloned().unwrap_or_default(),
                gross,
                writeoffs: wo,
                adj,
                net: gross - wo + adj,
                status,
                tp_num: tp[0].f() as i64,
                apt_num: apt,
                apt_status: apts.get(&apt).copied().unwrap_or(0),
            });
        }
        if let Some(u) = &o.users {
            entries.retain(|e| u.contains(&e.user));
        }
        entries.sort_by(|a, b| crate::format::compare_codes(&a.presenter, &b.presenter));
        let mut rep = Report::new("Presented Procedure Totals");
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(format!("{} - {}", fmt_d(o.date1), fmt_d(o.date2)));
        rep.sub(self.rpt_users_subtitle(o, ",")?);
        if o.clinics.enabled {
            rep.sub(if o.clinics.all { "All Clinics".to_string() } else { o.clinics.selected_clinics().iter().map(|c| c.description.clone()).collect::<Vec<_>>().join(",") });
        }
        let mut qo = Query::new("");
        qo.col("Presenter", 100.0, Kind::Str).col("# of Plans", 85.0, Kind::Int).col("# of Procs", 85.0, Kind::Int).col("# of ProcsSched", 100.0, Kind::Int).col("# of ProcsComp", 100.0, Kind::Int);
        let w = if o.detailed_or_gross { "Gross" } else { "Net" };
        qo.col(&format!("{w}TPAmt"), 95.0, Kind::Num).col(&format!("{w}SchedAmt"), 95.0, Kind::Num).col(&format!("{w}CompAmt"), 95.0, Kind::Num);
        let gross = o.detailed_or_gross;
        let amt = |e: &Entry| if gross { e.gross } else { e.net };
        // ApptStatus.Scheduled is 1.
        let sched = |e: &Entry| e.status == 1 && e.apt_num != 0 && e.apt_status == 1;
        for g in group(&entries) {
            let mut plans_seen: Vec<i64> = g.iter().map(|e| e.tp_num).collect();
            plans_seen.sort();
            plans_seen.dedup();
            qo.rows.push(vec![
                s(if g[0].presenter.is_empty() { "None".to_string() } else { g[0].presenter.clone() }),
                s(plans_seen.len().to_string()),
                s(g.len().to_string()),
                s(g.iter().filter(|e| sched(e)).count().to_string()),
                s(g.iter().filter(|e| e.status == 2).count().to_string()),
                Raw::F(g.iter().map(|e| amt(e)).sum()),
                Raw::F(g.iter().filter(|e| sched(e)).map(|e| amt(e)).sum()),
                Raw::F(g.iter().filter(|e| e.status == 2).map(|e| amt(e)).sum()),
            ]);
        }
        // No ReportName and no page number, as 24.3's window prints it.
        rep.print.no_name = true;
        rep.print.no_page_num = true;
        rep.named("", &["PracTitle", "Date", "Users", "Clinics"]);
        rep.queries.push(qo);
        Ok(rep.output())
    }
}

/// LINQ GroupBy on Presenter: groups in order of first appearance.
fn group(entries: &[Entry]) -> Vec<Vec<&Entry>> {
    let mut out: Vec<Vec<&Entry>> = vec![];
    for e in entries {
        match out.iter_mut().find(|g| g[0].presenter == e.presenter) {
            Some(g) => g.push(e),
            None => out.push(vec![e]),
        }
    }
    out
}
