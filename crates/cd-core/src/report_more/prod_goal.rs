//! Monthly Production Goal (FormRpProdGoal, RpProdGoal.GetData): each day's production, scheduled production,
//! adjustments and write-offs beside the providers' hourly production goal times their scheduled hours.
use crate::format::{parse_short_date, short_date_raw};
use crate::report::ReportOutput;
use crate::report_daily::{cell_date, cell_f64, n2, qc, text_rows, Kind, Layout, Query};
use crate::{fail, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveTime};

#[derive(Clone, Debug)]
pub struct ProdGoalOpts {
    pub from: String,
    pub to: String,
    /// The list box: Providers.GetListReports not hidden on reports (limited to the user's own without
    /// ReportProdIncAllProviders).
    pub provs: Vec<Provider>,
    /// _listProviders: what "All" sends (including providers hidden on reports).
    pub provs_all: Vec<Provider>,
    pub all_provs: bool,
    pub all_provs_enabled: bool,
    pub prov_sel: Vec<usize>,
    /// 0 insurance pay date, 1 procedure date, 2 claim pay date (PPOWriteoffDateCalc).
    pub writeoff: u8,
}

impl Session {
    /// FormRpProdGoal_Load.
    pub fn prod_goal_open(&mut self) -> Result<ProdGoalOpts> {
        let mut provs_all = self.daily_providers()?;
        let all_ok = self.has_permission(EnumPermType::ReportProdIncAllProviders)?;
        if !all_ok {
            let me = self.user.prov_num;
            provs_all.retain(|p| p.prov_num == me);
            if let Some(p) = provs_all.first().cloned() {
                let more = self.db.select::<Provider>("WHERE FName = ? AND LName = ? AND ProvNum != ? ORDER BY ItemOrder", (p.f_name.clone(), p.l_name.clone(), p.prov_num))?;
                provs_all.extend(more);
            }
        }
        let provs: Vec<Provider> = provs_all.iter().filter(|p| !p.is_hidden_report).cloned().collect();
        let today = self.today();
        let first = today.with_day(1).unwrap();
        let last = first.checked_add_months(chrono::Months::new(1)).unwrap() - Duration::days(1);
        let writeoff = match self.db.pref("ReportsPPOwriteoffDefaultToProcDate")?.as_deref() {
            Some("0") => 0,
            Some("1") => 1,
            _ => 2,
        };
        let mut o = ProdGoalOpts { from: short_date_raw(first), to: short_date_raw(last), provs, provs_all, all_provs: true, all_provs_enabled: all_ok, prov_sel: vec![], writeoff };
        if !all_ok {
            o.all_provs = false;
            o.prov_sel = (0..o.provs.len()).collect();
        }
        Ok(o)
    }

    /// butThis / butLeft / butRight: this month, or the dates a month back or ahead (a last day stays the last day).
    pub fn prod_goal_shift(&self, o: &mut ProdGoalOpts, months: i32) -> Result<()> {
        if months == 0 {
            let today = self.today();
            let first = today.with_day(1).unwrap();
            o.from = short_date_raw(first);
            o.to = short_date_raw(first.checked_add_months(chrono::Months::new(1)).unwrap() - Duration::days(1));
            return Ok(());
        }
        let (Some(f), Some(t)) = (parse_short_date(&o.from), parse_short_date(&o.to)) else {
            return fail("Please fix data entry errors first.");
        };
        let add = |d: NaiveDate| if months > 0 { d.checked_add_months(chrono::Months::new(months as u32)).unwrap() } else { d.checked_sub_months(chrono::Months::new((-months) as u32)).unwrap() };
        let last_day = |d: NaiveDate| d.with_day(1).unwrap().checked_add_months(chrono::Months::new(1)).unwrap() - Duration::days(1);
        let to_last = last_day(t) == t;
        let mut nt = add(t);
        if to_last {
            nt = last_day(nt);
        }
        o.from = short_date_raw(add(f));
        o.to = short_date_raw(nt);
        Ok(())
    }

    /// butOK_Click: the checks, then RunProdGoal (without clinics: one table and the total).
    pub fn prod_goal_run(&mut self, o: &ProdGoalOpts) -> Result<ReportOutput> {
        let (Some(from), Some(to)) = (parse_short_date(&o.from), parse_short_date(&o.to)) else {
            return fail("Please fix data entry errors first.");
        };
        if !o.all_provs && o.prov_sel.is_empty() {
            return fail("At least one provider must be selected.");
        }
        if to < from {
            return fail("To date cannot be before From date.");
        }
        let provs: Vec<Provider> = if o.all_provs { o.provs_all.clone() } else { o.prov_sel.iter().map(|i| o.provs[*i].clone()).collect() };
        let nums: Vec<i64> = provs.iter().map(|p| p.prov_num).collect();
        let has_provs = !o.all_provs && !nums.is_empty();
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let wp = |t: &str| if has_provs { format!("AND {t}.ProvNum IN ({list}) ") } else { String::new() };
        let d = |x: NaiveDate| format!("'{}'", x.format("%Y-%m-%d"));
        let dt0 = |x: NaiveDate| format!("'{} 00:00:00'", x.format("%Y-%m-%d"));
        let dt1 = |x: NaiveDate| format!("'{} 23:59:59'", x.format("%Y-%m-%d"));
        let (f, t) = (d(from), d(to));
        let production = text_rows(&mut self.db, &format!(
            "SELECT procedurelog.ProcDate,procedurelog.ClinicNum,SUM(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits))-IFNULL(SUM(cp.WriteOff),0) Production FROM procedurelog LEFT JOIN (SELECT SUM(claimproc.WriteOff) AS WriteOff, claimproc.ProcNum FROM claimproc WHERE claimproc.Status=7 GROUP BY claimproc.ProcNum) cp ON procedurelog.ProcNum=cp.ProcNum WHERE procedurelog.ProcStatus = 2 {}AND procedurelog.ProcDate >= {f} AND procedurelog.ProcDate <= {t} GROUP BY ClinicNum,YEAR(procedurelog.ProcDate),MONTH(procedurelog.ProcDate),DAY(procedurelog.ProcDate) ORDER BY ClinicNum,ProcDate",
            wp("procedurelog")
        ))?;
        let adj = text_rows(&mut self.db, &format!(
            "SELECT U.AdjDate,U.ClinicNum,SUM(U.Adjustment) Adjustment FROM( SELECT adjustment.AdjDate,adjustment.ClinicNum,adjustment.AdjAmt Adjustment FROM adjustment WHERE AdjDate >= {f} AND AdjDate <= {t} {}UNION ALL SELECT DATE(appointment.AptDateTime) AdjDate, procedurelog.ClinicNum, -(procedurelog.Discount + procedurelog.DiscountPlanAmt) Adjustment FROM appointment INNER JOIN procedurelog ON appointment.AptNum = procedurelog.AptNum AND procedurelog.ProcStatus={} WHERE appointment.AptStatus = {} AND appointment.AptDateTime>={} AND appointment.AptDateTime<={} {}) AS U GROUP BY ClinicNum,YEAR(U.AdjDate),MONTH(U.AdjDate),DAY(U.AdjDate) ORDER BY ClinicNum,AdjDate",
            wp("adjustment"),
            ProcStat::TP.0,
            ApptStatus::Scheduled.0,
            dt0(from),
            dt1(to),
            wp("procedurelog")
        ))?;
        let rp = ClaimProcStatus::Received.0;
        let sp = ClaimProcStatus::Supplemental.0;
        let nr = ClaimProcStatus::NotReceived.0;
        let wcp = wp("claimproc");
        let wo_sql = match o.writeoff {
            0 => format!("SELECT claimproc.DateCP Date,claimproc.ClinicNum,SUM(claimproc.WriteOff) WriteOff FROM claimproc WHERE claimproc.DateCP >= {f} AND claimproc.DateCP <= {t} {wcp}AND claimproc.Status IN ({rp},{sp}) GROUP BY ClinicNum,DATE(claimproc.DateCP) ORDER BY ClinicNum,DateCP"),
            1 => format!("SELECT claimproc.ProcDate Date,claimproc.ClinicNum,SUM(claimproc.WriteOff) WriteOff FROM claimproc WHERE claimproc.ProcDate >= {f} AND claimproc.ProcDate <= {t} {wcp}AND claimproc.Status IN ({rp},{sp},{nr}) GROUP BY ClinicNum,DATE(claimproc.ProcDate) ORDER BY ClinicNum,ProcDate"),
            _ => format!(
                "SELECT claimsnapshot.DateTEntry Date,claimproc.ClinicNum,SUM(CASE WHEN claimsnapshot.WriteOff=-1 THEN 0 ELSE claimsnapshot.WriteOff END) WriteOff FROM claimproc INNER JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum WHERE claimsnapshot.DateTEntry>={} AND claimsnapshot.DateTEntry<={} {wcp}AND claimproc.Status IN ({rp},{sp},{nr}) GROUP BY ClinicNum,DATE(claimsnapshot.DateTEntry) ORDER BY ClinicNum,claimsnapshot.DateTEntry",
                dt0(from),
                dt1(to)
            ),
        };
        let wo = text_rows(&mut self.db, &wo_sql)?;
        let subtract_wo = self.db.pref("ReportPandIschedProdSubtractsWO")?.as_deref() == Some("1");
        let wo_est = if subtract_wo {
            "SUM(IFNULL(CASE WHEN WriteOffEstOverride != -1 THEN WriteOffEstOverride ELSE WriteOffEst END,0)) WriteoffEstimate ".to_string()
        } else {
            format!("SUM(IFNULL((CASE WHEN claimproc.Status={} THEN 0 WHEN WriteOffEstOverride != -1 THEN WriteOffEstOverride ELSE WriteOffEst END),0)) WriteoffEstimate ", ClaimProcStatus::Estimate.0)
        };
        let sched = text_rows(&mut self.db, &format!(
            "SELECT DATE(t.AptDateTime) SchedDate,SUM(t.Fee-t.WriteoffEstimate) Amount,ClinicNum FROM (SELECT appointment.AptDateTime,IFNULL(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits),0) Fee,appointment.ClinicNum,{wo_est}FROM appointment LEFT JOIN procedurelog ON appointment.AptNum = procedurelog.AptNum AND procedurelog.ProcStatus={} LEFT JOIN claimproc ON procedurelog.ProcNum = claimproc.ProcNum AND claimproc.Status IN({},{})  AND (WriteOffEst != -1 OR WriteOffEstOverride != -1) WHERE appointment.AptStatus = {} AND DATE(appointment.AptDateTime) >= {f} AND DATE(appointment.AptDateTime) <= {t} {} GROUP BY procedurelog.ProcNum) t GROUP BY SchedDate,ClinicNum ORDER BY SchedDate",
            ProcStat::TP.0,
            ClaimProcStatus::Estimate.0,
            ClaimProcStatus::CapEstimate.0,
            ApptStatus::Scheduled.0,
            wp("procedurelog")
        ))?;
        let wsp = if has_provs { format!("AND S.ProvNum IN ({list}) ") } else { String::new() };
        let goal = text_rows(&mut self.db, &format!(
            "SELECT S.SchedDate, S.StartTime, S.StopTime, COALESCE(COALESCE(S.ClinicNum,operatory.ClinicNum),0) AS ClinicNum, S.ProvProdGoal, S.ProvNum FROM (SELECT DATE(schedule.SchedDate) AS SchedDate, schedule.StartTime AS StartTime, schedule.StopTime AS StopTime, schedule.SchedType AS SchedType, schedule.Status AS STATUS, operatory.ClinicNum AS ClinicNum, provider.HourlyProdGoalAmt AS ProvProdGoal, provider.ProvNum AS ProvNum FROM schedule INNER JOIN provider ON provider.ProvNum=schedule.ProvNum LEFT JOIN scheduleop ON scheduleop.ScheduleNum=schedule.ScheduleNum LEFT JOIN operatory ON scheduleop.OperatoryNum=operatory.OperatoryNum) S LEFT JOIN operatory ON S.ProvNum=operatory.ProvDentist OR S.ProvNum=operatory.ProvHygienist WHERE S.SchedType={} AND S.Status={} AND S.SchedDate>={} AND SchedDate<={} {wsp}",
            ScheduleType::Provider.0,
            SchedStatus::Open.0,
            dt0(from),
            dt1(to)
        ))?;
        let woadj = if o.writeoff == 2 {
            text_rows(&mut self.db, &format!(
                "SELECT claimproc.DateCP Date,claimproc.ClinicNum, -SUM(CASE WHEN COALESCE(claimsnapshot.WriteOff,-1)=-1 THEN 0 ELSE claimsnapshot.WriteOff END) WriteOffEst, SUM(claimproc.WriteOff) WriteOff, claimproc.ClaimNum FROM claimproc LEFT JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum WHERE claimproc.DateCP BETWEEN {f} AND {t} AND claimproc.Status IN ({rp},{sp}) {wcp} GROUP BY ClinicNum,DATE(claimproc.DateCP)"
            ))?
        } else {
            vec![]
        };
        // The schedule hours per day and provider (clinic 0 without clinics), overlapping ranges merged as 24.3 does.
        let mut groups: Vec<((NaiveDate, i64), Vec<&Vec<Val>>)> = vec![];
        for r in &goal {
            let Some(day) = cell_date(&r[0]) else { continue };
            let key = (day, cell_f64(&r[5]) as i64);
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(g) => g.1.push(r),
                None => groups.push((key, vec![r])),
            }
        }
        let time = |v: &Val| -> f64 {
            let s = match v {
                Val::Str(s) => s.clone(),
                Val::Time(t) => t.to_string(),
                other => crate::report_daily::cell_text(other),
            };
            NaiveTime::parse_from_str(s.trim(), "%H:%M:%S").map(|t| t.signed_duration_since(NaiveTime::MIN).num_seconds() as f64).unwrap_or(0.0)
        };
        let mut goals: Vec<(NaiveDate, f64)> = vec![];
        for (key, rows) in &groups {
            // (key, start, end) with 24.3's merge loop, index for index.
            let mut ranges: Vec<(usize, f64, f64)> = rows.iter().enumerate().map(|(k, r)| (k, time(&r[1]), time(&r[2]))).collect();
            let mut moved = true;
            while ranges.len() > 1 && moved {
                let mut i = ranges.len() as i64 - 1;
                while i >= 0 {
                    let iu = i as usize;
                    if iu >= ranges.len() {
                        break;
                    }
                    let mut r1 = ranges[iu];
                    let mut j = ranges.len() as i64 - 1;
                    while j >= 0 {
                        moved = false;
                        let ju = j as usize;
                        let r2 = ranges[ju];
                        if r1.0 != r2.0 {
                            if r1.1 <= r2.1 && r1.2 >= r2.1 {
                                if r2.2 >= r1.2 {
                                    r1.2 = r2.2;
                                }
                                moved = true;
                            }
                            if r1.1 <= r2.2 && r1.2 >= r2.2 {
                                if r2.1 <= r1.1 {
                                    r1.1 = r2.1;
                                }
                                moved = true;
                            }
                            // range1 is the list's own object in 24.3: its changes show at once.
                            if let Some(p) = ranges.iter().position(|x| x.0 == r1.0) {
                                ranges[p] = r1;
                            }
                            if moved {
                                ranges.remove(ju);
                                i -= 1;
                            }
                        }
                        j -= 1;
                    }
                    i -= 1;
                }
            }
            let hours: f64 = ranges.iter().map(|r| (r.2 - r.1) / 3600.0).sum();
            goals.push((key.0, hours * cell_f64(&rows[0][4])));
        }
        let on = |v: &Val, day: NaiveDate| cell_date(v) == Some(day);
        let claim_pay = o.writeoff == 2;
        let mut out_rows: Vec<Vec<Val>> = vec![];
        let mut day = from;
        while day <= to {
            let production_d: f64 = production.iter().filter(|r| on(&r[0], day)).map(|r| cell_f64(&r[2])).sum();
            let adjust: f64 = adj.iter().filter(|r| on(&r[0], day)).map(|r| cell_f64(&r[2])).sum();
            let wo_d: f64 = -wo.iter().filter(|r| on(&r[0], day)).map(|r| cell_f64(&r[2])).sum::<f64>();
            let wo_adj: f64 = -woadj.iter().filter(|r| on(&r[0], day)).map(|r| cell_f64(&r[2]) + cell_f64(&r[3])).sum::<f64>();
            let sched_d: f64 = sched.iter().filter(|r| on(&r[0], day)).map(|r| cell_f64(&r[1])).sum();
            let goal_d: f64 = goals.iter().filter(|g| g.0 == day).map(|g| g.1).sum();
            let total = production_d + adjust + wo_d + wo_adj + sched_d;
            let s = |x: f64| Val::Str(n2(x));
            let mut r = vec![Val::Str(short_date_raw(day)), Val::Str(weekday(day)), s(production_d), s(goal_d), s(sched_d), s(adjust), s(wo_d)];
            if claim_pay {
                r.push(s(wo_adj));
            }
            r.push(s(total));
            out_rows.push(r);
            day += Duration::days(1);
        }
        let mut names: Vec<String> = ["Date", "Weekday", "Production", "Prod Goal", "Scheduled", "Adjusts"].iter().map(|x| x.to_string()).collect();
        let mut cols = vec![qc("Date", 70.0, Kind::Str), qc("Weekday", 65.0, Kind::Str), qc("Production", 90.0, Kind::Num), qc("Prod Goal", 90.0, Kind::Num), qc("Scheduled", 85.0, Kind::Num), qc("Adjusts", 85.0, Kind::Num)];
        if claim_pay {
            names.extend(["Writeoff Est".into(), "Writeoff Adj".into()]);
            cols.push(qc("Write-off Est", 95.0, Kind::Num));
            cols.push(qc("Write-off Adj", 70.0, Kind::Num));
        } else {
            names.push("Writeoff".into());
            cols.push(qc("Write-off", 95.0, Kind::Num));
        }
        names.push("Tot Prod".into());
        cols.push(qc("Tot Prod", 90.0, Kind::Num));
        let label = format!("Total Production (Production + Scheduled + Adjustments - Write-off{}): ", if claim_pay { " Ests - Write-off Adjs" } else { "s" });
        let query = Query { title: String::new(), names, rows: out_rows, cols, group: 1, split: None, summaries: vec![(label, "Tot Prod".into(), vec![1], String::new())], negative_summary: false };
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let provs_sub = if o.all_provs { "All Providers".to_string() } else { provs.iter().map(|p| p.abbr.clone()).collect::<Vec<_>>().join(", ") };
        let mut subtitles = vec![practice, format!("{} - {}", short_date_raw(from), short_date_raw(to)), provs_sub];
        if self.db.pref("EasyNoClinics")?.as_deref() == Some("0") {
            subtitles.push("All Clinics (includes hidden)".into());
        }
        Ok(Layout { title: "Monthly Production Goal".into(), subtitles, queries: vec![query] }.render())
    }
}

/// DayOfWeek.ToString().
fn weekday(d: NaiveDate) -> String {
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][d.weekday().num_days_from_monday() as usize].into()
}
