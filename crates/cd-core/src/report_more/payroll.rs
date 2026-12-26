//! Provider Payroll Summary and Detailed (FormRpProviderPayroll, RpProdInc.GetProviderPayrollDataForClinics): eight
//! queries of production, write-offs, adjustments and income, summed per day (and per patient for Detailed).
use crate::format::{name_lf, parse_short_date, short_date_raw};
use crate::report::ReportOutput;
use crate::report_daily::{cell_date, cell_f64, n2, qc, text_rows, Kind, Layout, Query};
use crate::{fail, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate};

/// The options window.
#[derive(Clone, Debug)]
pub struct PayrollOpts {
    pub detailed: bool,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// The list box: "No Provider" first, then Providers.GetListReports.
    pub provs: Vec<Provider>,
    pub all_provs: bool,
    pub all_provs_enabled: bool,
    pub prov_sel: Vec<usize>,
    /// ProviderPayrollAllowToday: Detailed may include today.
    pub allow_today: bool,
    pub periods: Vec<PayPeriod>,
    /// _selectedPayPeriodIdx (-1 without pay periods).
    pub period: i64,
    /// listClin with its All box, shown with clinics on.
    pub clinics: crate::clinics_reports::ClinicPick,
}

/// One row of a source table (ProviderPayrollRow).
struct PRow {
    date: Option<NaiveDate>,
    pat: i64,
    amount: f64,
    wo: f64,
    wo_est: f64,
}

impl Session {
    /// FormProduction_Load: the providers (limited to the user's own without ReportProdIncAllProviders), this pay
    /// period (else the last week), and SetDates.
    pub fn payroll_open(&mut self, detailed: bool) -> Result<PayrollOpts> {
        let mut provs = self.daily_providers()?;
        provs.insert(0, Provider { prov_num: 0, abbr: "No Provider".into(), ..Default::default() });
        let mut all_provs_enabled = true;
        if !self.has_permission(EnumPermType::ReportProdIncAllProviders)? {
            if let Some(me) = self.db.select_one::<Provider>(self.user.prov_num)? {
                provs.retain(|x| x.f_name == me.f_name && x.l_name == me.l_name);
            }
            all_provs_enabled = false;
        }
        let periods = self.db.select::<PayPeriod>("ORDER BY DateStart", ())?;
        let allow_today = self.db.pref("ProviderPayrollAllowToday")?.as_deref() == Some("1");
        let today = self.today();
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicPick::load(&mut self.db, &user)?;
        let mut o = PayrollOpts { detailed, from: today, to: today, provs, all_provs: false, all_provs_enabled, prov_sel: vec![], allow_today, periods, period: -1, clinics };
        self.payroll_this_period(&mut o);
        Ok(o)
    }

    /// SetDateRange then SetDates (the This Period button, and on load).
    pub fn payroll_this_period(&self, o: &mut PayrollOpts) {
        let today = self.today();
        o.period = if o.periods.is_empty() { -1 } else { Session::pay_period_for(&o.periods, today) as i64 };
        match o.periods.get(o.period.max(0) as usize).filter(|_| o.period >= 0) {
            Some(p) => {
                o.from = p.date_start;
                o.to = p.date_stop;
            }
            None => {
                o.from = today - Duration::days(7);
                o.to = today;
            }
        }
        self.payroll_set_dates(o);
    }

    /// SetDates and the date pickers' ValueChanged: Detailed stops at yesterday unless ProviderPayrollAllowToday.
    pub fn payroll_set_dates(&self, o: &mut PayrollOpts) {
        let today = self.today();
        if o.detailed && !o.allow_today {
            if o.to >= today {
                o.to = today - Duration::days(1);
            }
            if o.from >= today {
                o.from = today - Duration::days(1);
            }
        }
    }

    /// butLeft / butRight: the previous or next pay period.
    pub fn payroll_step(&self, o: &mut PayrollOpts, forward: bool) {
        let n = o.periods.len() as i64;
        if forward && o.period < n - 1 {
            o.period += 1;
        } else if !forward && o.period > 0 {
            o.period -= 1;
        } else {
            return;
        }
        let p = &o.periods[o.period as usize];
        o.from = p.date_start;
        o.to = p.date_stop;
        self.payroll_set_dates(o);
    }

    /// butOK_Click: the checks, then RunProviderPayroll.
    pub fn payroll_run(&mut self, o: &PayrollOpts) -> Result<ReportOutput> {
        if !o.all_provs && o.prov_sel.is_empty() {
            return fail("At least one provider must be selected.");
        }
        if o.clinics.enabled && !o.clinics.all && o.clinics.sel.is_empty() {
            return fail("At least one clinic must be selected.");
        }
        if o.to < o.from {
            return fail("To date cannot be before From date.");
        }
        let provs: Vec<i64> = if o.all_provs { o.provs.iter().map(|p| p.prov_num).collect() } else { o.prov_sel.iter().map(|i| o.provs[*i].prov_num).collect() };
        let has_provs = !o.all_provs && !provs.is_empty();
        // listClinics: the selected rows (All selects every row); hasAllClinics leaves the clinic out of the queries.
        let clinic_nums: Vec<i64> = if o.clinics.enabled && !o.clinics.all { o.clinics.row_nums() } else { vec![] };
        let tables = self.payroll_tables(o.from, o.to, &provs, has_provs, &clinic_nums)?;
        let mut sources: Vec<Vec<PRow>> = tables
            .iter()
            .enumerate()
            .map(|(k, t)| {
                t.iter()
                    .map(|r| PRow { pat: cell_f64(&r[0]) as i64, date: cell_date(&r[3]), amount: cell_f64(&r[4]), wo: if k == 3 { cell_f64(&r[5]) } else { 0.0 }, wo_est: if k == 3 { cell_f64(&r[6]) } else { 0.0 } })
                    .collect()
            })
            .collect();
        // Detailed: each patient met, in the order the tables give them, then read back as GetMultPats returns them.
        let mut pats: Vec<Patient> = vec![];
        if o.detailed {
            let mut nums: Vec<i64> = vec![];
            for t in &sources {
                for r in t {
                    if !nums.contains(&r.pat) {
                        nums.push(r.pat);
                    }
                }
            }
            if !nums.is_empty() {
                let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                let order = text_rows(&mut self.db, &format!("SELECT PatNum FROM patient WHERE PatNum IN ({list}) "))?;
                for r in order {
                    if let Some(p) = self.db.select_one::<Patient>(cell_f64(&r[0]) as i64)? {
                        pats.push(p);
                    }
                }
            }
        }
        let mut rows: Vec<Vec<Val>> = vec![];
        let mut day = o.from;
        while day <= o.to {
            let take = |pat: Option<i64>, sources: &mut Vec<Vec<PRow>>| -> [f64; 10] {
                let hit = |r: &PRow| r.date == Some(day) && pat.is_none_or(|p| r.pat == p);
                let sum = |k: usize, wo: bool, sources: &mut Vec<Vec<PRow>>| -> f64 {
                    let v: f64 = sources[k].iter().filter(|r| hit(r)).map(|r| if wo { r.wo_est - r.wo } else { r.amount }).sum();
                    sources[k].retain(|r| !hit(r));
                    v
                };
                let production = sum(0, false, sources);
                let wo_est = sum(1, false, sources);
                let adjust = sum(2, false, sources);
                let wo_minus = sum(3, true, sources);
                let alloc = sum(4, false, sources);
                let unalloc = sum(5, false, sources);
                let ins = sum(6, false, sources);
                let ins_nf = sum(7, false, sources);
                let net_prod = production + wo_est + adjust + wo_minus;
                let net_inc = alloc + ins;
                [production, wo_est, adjust, wo_minus, net_prod, alloc, unalloc, ins, ins_nf, net_inc]
            };
            let mut push = |second: String, v: [f64; 10]| {
                if v.iter().any(|x| *x != 0.0) {
                    let mut r = vec![Val::Str(short_date_raw(day)), Val::Str(second)];
                    r.extend(v.iter().map(|x| Val::Str(n2(*x))));
                    if o.detailed {
                        // The table has a Patient column too, which the values above leave empty.
                        r.push(Val::Str(String::new()));
                    }
                    rows.push(r);
                }
            };
            if o.detailed {
                for p in &pats {
                    let v = take(Some(p.pat_num), &mut sources);
                    push(name_lf(&p.l_name, &p.f_name, "", &p.middle_i), v);
                }
            } else {
                let v = take(None, &mut sources);
                push(day.weekday_name(), v);
            }
            day += Duration::days(1);
        }
        let mut names: Vec<String> = vec!["Date".into(), "Day".into()];
        if o.detailed {
            names.push("Patient".into());
        }
        for n in ["UCR Poduction", "Original Est Writeoff", "Prod Adj", "Est Minus Actual Writeoff Adjs", "Net Prod (NPR)", "Allocated Patient Income", "Unallocated Patient Income", "Ins Income", "Ins Not Finalized", "Net Income"] {
            names.push(n.into());
        }
        let mut cols = vec![qc("Date", 70.0, Kind::Str)];
        cols.push(if o.detailed { qc("Patient", 160.0, Kind::Str) } else { qc("Day", 70.0, Kind::Str) });
        for (n, w) in [("UCR Production", 90.0), ("Est Write-off", 80.0), ("Prod Adj", 80.0), ("Change in Write-off", 110.0), ("Net Prod(NPR)", 80.0), ("Pat Inc Alloc", 80.0), ("Pat Inc Unalloc", 80.0), ("Ins Income", 80.0), ("Ins Not Final", 80.0), ("Net Income", 80.0)] {
            cols.push(qc(n, w, Kind::Num));
        }
        // The columns in Tahoma 8 (AddColumn(..., font)).
        let query = Query { title: String::new(), names, rows, cols, group: 1, split: None, summaries: vec![], negative_summary: false, style: Some(crate::report_daily::QStyle::default().cols(8.0, false)) };
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let provs_sub = if o.all_provs { "All Providers".to_string() } else { o.prov_sel.iter().map(|i| o.provs[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
        let mut subtitles = vec![practice, format!("{} - {}", short_date_raw(o.from), short_date_raw(o.to)), provs_sub];
        if o.clinics.enabled {
            subtitles.push(o.clinics.subtitle("All Clinics (includes hidden)"));
        }
        // ReportComplex(true, true): landscape.
        let print = crate::report_daily::PrintOpts { name: "Provider Payroll P&I".to_string(), sub_names: ["PracName", "Date", "Providers", "Clinics"].iter().map(|x| x.to_string()).collect(), landscape: true, ..Default::default() };
        Ok(Layout { title: "Provider Payroll Production and Income".into(), subtitles, queries: vec![query], print }.render())
    }

    /// RpProdInc.GetProviderPayrollDataSet (no clinic filter: clinics are all included): production, write-off
    /// estimates, adjustments, write-offs, allocated and unallocated patient income, insurance income and insurance
    /// income not finalized; each row PatNum, ProvNum, ClinicNum, TranDate, Amount, WriteOff, WriteOffEst.
    fn payroll_tables(&mut self, from: NaiveDate, to: NaiveDate, provs: &[i64], has_provs: bool, clinic_nums: &[i64]) -> Result<Vec<Vec<Vec<Val>>>> {
        let d = |x: NaiveDate| format!("'{}'", x.format("%Y-%m-%d"));
        let (f, t) = (d(from), d(to));
        let list = provs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let clist = clinic_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        // whereProv then whereClin.
        let wp = |table: &str| {
            let mut w = if has_provs { format!("AND {table}.ProvNum IN ({list}) ") } else { String::new() };
            if !clinic_nums.is_empty() {
                w += &format!("AND {table}.ClinicNum IN ({clist}) ");
            }
            w
        };
        let hidden: Vec<String> = self.db.select::<Def>("WHERE Category = ? AND ItemValue != ''", (DefCat::PaySplitUnearnedType.0,))?.iter().map(|d| d.def_num.to_string()).collect();
        let bad_debt = self.db.pref("BadDebtAdjustmentTypes")?.filter(|x| !x.is_empty()).unwrap_or_else(|| "0".into());
        let mut out = vec![];
        out.push(text_rows(&mut self.db, &format!(
            "SELECT procedurelog.PatNum, procedurelog.ProvNum, procedurelog.ClinicNum, procedurelog.DateComplete TranDate, procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits) Amount,0 as WriteOff,0 as WriteOffEst FROM procedurelog LEFT JOIN claimproc ON claimproc.ProcNum=procedurelog.ProcNum AND claimproc.Status={} WHERE procedurelog.ProcStatus={} {}AND procedurelog.DateComplete BETWEEN {f} AND {t} ",
            ClaimProcStatus::CapComplete.0, ProcStat::C.0, wp("procedurelog")
        ))?);
        out.push(text_rows(&mut self.db, &format!(
            "SELECT procedurelog.PatNum, procedurelog.ProvNum, procedurelog.ClinicNum, procedurelog.DateComplete TranDate, -(IFNULL(NULLIF(claimsnapshot.WriteOff, -1),0)) Amount,0 as WriteOff,0 as WriteOffEst FROM procedurelog INNER JOIN claimproc ON claimproc.ProcNum=procedurelog.ProcNum INNER JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum WHERE procedurelog.DateComplete BETWEEN {f} AND {t} {}",
            wp("procedurelog")
        ))?);
        out.push(text_rows(&mut self.db, &format!(
            "SELECT adjustment.PatNum, adjustment.ProvNum, adjustment.ClinicNum, adjustment.DateEntry TranDate,adjustment.AdjAmt Amount,0 as WriteOff,0 as WriteOffEst FROM adjustment WHERE adjustment.AdjType NOT IN({bad_debt}) {}AND adjustment.DateEntry BETWEEN {f} AND {t} ",
            wp("adjustment")
        ))?);
        out.push(text_rows(&mut self.db, &format!(
            "SELECT claimproc.PatNum, claimproc.ProvNum, claimproc.ClinicNum, claimproc.DateSuppReceived TranDate,0 as Amount, claimproc.WriteOff WriteOff, IFNULL(NULLIF(claimsnapshot.WriteOff, -1),0) WriteoffEst FROM claimproc LEFT JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum WHERE claimproc.DateSuppReceived BETWEEN {f} AND {t} {}",
            wp("claimproc")
        ))?);
        let unearned = if hidden.is_empty() { String::new() } else { format!("AND paysplit.UnearnedType NOT IN ({}) ", hidden.join(",")) };
        for alloc in ["!=", "="] {
            out.push(text_rows(&mut self.db, &format!(
                "SELECT paysplit.PatNum, paysplit.ProvNum, paysplit.ClinicNum, paysplit.DateEntry TranDate,paysplit.SplitAmt Amount,0 as WriteOff,0 as WriteOffEst FROM paysplit WHERE paysplit.IsDiscount=0 {}AND paysplit.ProcNum{alloc}0 {unearned}AND paysplit.DateEntry BETWEEN {f} AND {t} ",
                wp("paysplit")
            ))?);
        }
        out.push(text_rows(&mut self.db, &format!(
            "SELECT claimproc.PatNum, claimproc.ProvNum, claimproc.ClinicNum, claimproc.DateSuppReceived TranDate,claimproc.InsPayAmt Amount,0 as WriteOff,0 as WriteOffEst FROM claimproc INNER JOIN claimpayment ON claimpayment.ClaimPaymentNum=claimproc.ClaimPaymentNum WHERE claimproc.Status IN ({},{}) {}AND claimproc.DateSuppReceived BETWEEN {f} AND {t} ",
            ClaimProcStatus::Received.0, ClaimProcStatus::Supplemental.0, wp("claimproc")
        ))?);
        out.push(text_rows(&mut self.db, &format!(
            "SELECT claimproc.PatNum, claimproc.ProvNum, claimproc.ClinicNum, claimproc.DateSuppReceived TranDate,claimproc.InsPayAmt Amount,0 as WriteOff,0 as WriteOffEst FROM claimproc WHERE claimproc.DateSuppReceived BETWEEN {f} AND {t} {}AND claimproc.ClaimPaymentNum=0",
            wp("claimproc")
        ))?);
        Ok(out)
    }
}

/// A typed date for the date boxes.
pub fn payroll_parse(text: &str) -> Option<NaiveDate> {
    parse_short_date(text)
}

trait WeekdayName {
    fn weekday_name(&self) -> String;
}

impl WeekdayName for NaiveDate {
    /// DayOfWeek.ToString().
    fn weekday_name(&self) -> String {
        ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][self.weekday().num_days_from_monday() as usize].into()
    }
}
