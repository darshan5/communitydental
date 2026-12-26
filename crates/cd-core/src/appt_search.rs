//! The appointment openings search, as 24.3's ApptSearch (GetSearchResults, GetSearchResultsForBlockoutAndProvider)
//! with the data it reads (Schedules.GetSchedulesForAppointmentSearch / GetSchedulesHelper, Appointments.GetForPeriodList,
//! ScheduleOps.GetForSchedList) and the provider bars (Appointments.GetProviderScheduleForProvidersAndDate). Used by the
//! appointment panel's Search and the Advanced search window.
use crate::{Result, Session};
use cd_db::Db;
use cd_model::*;
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use std::collections::HashMap;

const BLOCKS: usize = 288;

/// ScheduleOpening: one 5-minute opening.
#[derive(Debug, Clone, PartialEq)]
pub struct Opening {
    pub date_time: NaiveDateTime,
    pub prov_num: i64,
    pub clinic_num: i64,
    pub op_num: i64,
}

/// What a search needs besides the appointment (ApptSearch.GetSearchResults' arguments).
#[derive(Debug, Clone, Default)]
pub struct SearchArgs {
    pub apt_num: i64,
    pub date_start: NaiveDate,
    pub date_end: NaiveDate,
    pub prov_nums: Vec<i64>,
    pub op_nums: Vec<i64>,
    pub clinic_nums: Vec<i64>,
    /// "Before" as milliseconds of the day; 0 means none.
    pub before_ms: i64,
    /// "After" as milliseconds of the day.
    pub after_ms: i64,
    /// None is 24.3's null: provider schedules only ({0}).
    pub blockout_types: Option<Vec<i64>>,
    pub has_prov_and_blockout: bool,
    pub result_count: usize,
    pub for_make_recall: bool,
}

/// A schedule with its operatories (RefreshAndFill fills Ops).
#[derive(Debug, Clone)]
struct Sched {
    s: Schedule,
    ops: Vec<i64>,
}

/// ApptSearchData.
struct Data {
    date_evaluating: NaiveDate,
    apt: Option<Appointment>,
    schedules: Vec<Sched>,
    appointments: Vec<Appointment>,
    sched_ops: Vec<ScheduleOp>,
}

/// ApptSearchProviderSchedule.
struct ProvSched {
    prov_num: i64,
    scheduled: [bool; BLOCKS],
    available: [bool; BLOCKS],
}

/// ApptSearchOperatorySchedule.
struct OpSched {
    op_num: i64,
    available: [bool; BLOCKS],
    prov_nums: Vec<i64>,
}

/// The parsed "Before"/"After" box: hours[:minutes] as TimeSpan.FromHours + FromMinutes (PIn.Double, 0 when not a
/// number), plus 12 hours for pm under 12; milliseconds.
pub fn before_after_ms(text: &str, pm: bool) -> i64 {
    if text.is_empty() {
        return 0;
    }
    let parts: Vec<&str> = text.split(':').filter(|s| !s.is_empty()).collect();
    let num = |s: &str| -> f64 { crate::report_lists::pin_double(s) };
    let hr = parts.first().map_or(0.0, |s| num(s));
    let min = parts.get(1).map_or(0.0, |s| num(s));
    // TimeSpan.FromHours / FromMinutes round to the millisecond.
    let ms = |v: f64, scale: f64| -> i64 { (v * scale + if v >= 0.0 { 0.5 } else { -0.5 }) as i64 };
    let mut total = ms(hr, 3_600_000.0) + ms(min, 60_000.0);
    // TimeSpan.Hours: the hours component (days left out).
    let hours = (total / 3_600_000) % 24;
    if pm && hours < 12 {
        total += 12 * 3_600_000;
    }
    total
}

fn tod_ms(dt: NaiveDateTime) -> i64 {
    dt.time().num_seconds_from_midnight() as i64 * 1000
}

fn minutes(t: chrono::TimeDelta) -> i64 {
    t.num_minutes()
}

fn is_no_sched(defs_ns: &[i64], blockout: i64) -> bool {
    defs_ns.contains(&blockout)
}

impl Session {
    /// The blockout types (short list) set to Do Not Schedule ("NS" in ItemValue).
    fn search_ns_blockouts(&mut self) -> Result<Vec<i64>> {
        Ok(self.db.select::<Def>("WHERE Category = 25 AND IsHidden = 0 ORDER BY ItemOrder", ())?.iter().filter(|d| d.item_value.contains("NS")).map(|d| d.def_num).collect())
    }

    /// ApptSearch.GetSearchResults.
    pub fn appt_search_results(&mut self, a: &SearchArgs) -> Result<Vec<Opening>> {
        let mut prov_nums = a.prov_nums.clone();
        let mut clinic_nums = a.clinic_nums.clone();
        let blockout_types = a.blockout_types.clone().unwrap_or_else(|| vec![0]);
        let before = if a.before_ms == 0 { 25 * 3_600_000 } else { a.before_ms };
        let data = self.search_data(a.apt_num, a.date_start, a.date_end, &mut prov_nums, &a.op_nums, &mut clinic_nums, &blockout_types, a.for_make_recall)?;
        let mut out = vec![];
        let Some(apt) = data.apt.clone() else { return Ok(out) };
        let behavior = self.db.pref("AppointmentSearchBehavior")?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        let ns = self.search_ns_blockouts()?;
        let all_blockouts: Vec<Def> = self.db.select::<Def>("WHERE Category = 25 AND IsHidden = 0 ORDER BY ItemOrder", ())?;
        let ops_all: Vec<Operatory> = self.db.select::<Operatory>("ORDER BY ItemOrder", ())?;
        let mut data = data;
        let mut day = data.date_evaluating;
        if a.has_prov_and_blockout {
            while day < a.date_end {
                let list = avail_for_day(&prov_nums, day, &mut data, behavior, &a.op_nums, &blockout_types, &apt, &ns, &all_blockouts, &ops_all);
                out.extend(list.into_iter().filter(|o| !(tod_ms(o.date_time) > before || tod_ms(o.date_time) < a.after_ms)));
                day = day.succ_opt().unwrap_or(day);
            }
        } else {
            while out.len() < a.result_count && day < a.date_end {
                let mut list = avail_for_day(&prov_nums, day, &mut data, behavior, &a.op_nums, &blockout_types, &apt, &ns, &all_blockouts, &ops_all);
                list.sort_by_key(|o| o.date_time);
                if let Some(first) = list.into_iter().find(|o| !(tod_ms(o.date_time) > before || tod_ms(o.date_time) < a.after_ms)) {
                    out.push(first);
                }
                day = day.succ_opt().unwrap_or(day);
            }
        }
        Ok(out)
    }

    /// ApptSearch.GetSearchResultsForBlockoutAndProvider: openings where a provider and one of the blockout types meet,
    /// the first per day, up to `result_count`.
    pub fn appt_search_blockout_and_provider(&mut self, a: &SearchArgs) -> Result<Vec<Opening>> {
        let provs: Vec<i64> = a.prov_nums.iter().copied().filter(|p| *p != 0).collect();
        let mut for_provs = self.appt_search_results(&SearchArgs { prov_nums: provs, blockout_types: None, has_prov_and_blockout: true, ..a.clone() })?;
        for_provs.sort_by_key(|o| o.date_time);
        for_provs.retain(|o| o.prov_num != 0);
        let mut for_blockout = self.appt_search_results(&SearchArgs { prov_nums: vec![0], has_prov_and_blockout: true, ..a.clone() })?;
        for_blockout.sort_by_key(|o| o.date_time);
        let keys: std::collections::HashSet<(NaiveDateTime, i64, i64)> = for_blockout.iter().map(|o| (o.date_time, o.op_num, o.clinic_num)).collect();
        // GroupBy date (first-seen order of an ordered list), the first of each day.
        let mut out: Vec<Opening> = vec![];
        let mut last_date: Option<NaiveDate> = None;
        for o in for_provs.into_iter().filter(|o| keys.contains(&(o.date_time, o.op_num, o.clinic_num))) {
            if last_date == Some(o.date_time.date()) {
                continue;
            }
            last_date = Some(o.date_time.date());
            out.push(o);
            if out.len() >= a.result_count {
                break;
            }
        }
        Ok(out)
    }

    /// ApptSearch.GetDataForSearch. `prov_nums` and `clinic_nums` change as 24.3's lists do (0 added).
    #[allow(clippy::too_many_arguments)]
    fn search_data(&mut self, apt_num: i64, date_after: NaiveDate, date_before: NaiveDate, prov_nums: &mut Vec<i64>, op_nums: &[i64], clinic_nums: &mut Vec<i64>, blockout_types: &[i64], for_recall: bool) -> Result<Data> {
        let date_evaluating = date_after.succ_opt().unwrap_or(date_after);
        let apt = self.db.select_one::<Appointment>(apt_num)?;
        let schedules = self.schedules_for_search(date_evaluating, date_before, clinic_nums, op_nums, prov_nums, blockout_types, for_recall)?;
        let appointments = appointments_for_period(&mut self.db, date_evaluating, date_before, op_nums, clinic_nums)?;
        let sched_ops = if schedules.is_empty() || op_nums.is_empty() {
            vec![]
        } else {
            let s: Vec<String> = schedules.iter().map(|x| x.s.schedule_num.to_string()).collect();
            let o: Vec<String> = op_nums.iter().map(|x| x.to_string()).collect();
            self.db.query_text::<ScheduleOp>(&format!("SELECT * FROM scheduleop WHERE ScheduleNum IN ({}) AND OperatoryNum IN ({})", s.join(","), o.join(",")))?
        };
        Ok(Data { date_evaluating, apt, schedules, appointments, sched_ops })
    }

    /// Schedules.GetSchedulesForAppointmentSearch.
    #[allow(clippy::too_many_arguments)]
    fn schedules_for_search(&mut self, start: NaiveDate, end: NaiveDate, clinic_nums: &mut Vec<i64>, op_nums: &[i64], prov_nums: &mut Vec<i64>, blockout_types: &[i64], for_recall: bool) -> Result<Vec<Sched>> {
        if !prov_nums.contains(&0) {
            prov_nums.push(0);
        }
        let mut defs: Vec<i64> = blockout_types.to_vec();
        if blockout_types.contains(&0) {
            defs.extend(self.search_ns_blockouts()?);
        }
        self.schedules_helper(start, end, clinic_nums, op_nums, prov_nums, &defs, &[1, 2, 0, 3], for_recall)
    }

    /// Schedules.GetSchedulesHelper.
    #[allow(clippy::too_many_arguments)]
    fn schedules_helper(&mut self, start: NaiveDate, end: NaiveDate, clinic_nums: &mut Vec<i64>, op_nums: &[i64], prov_nums: &[i64], defs: &[i64], types: &[i64], for_recall: bool) -> Result<Vec<Sched>> {
        if op_nums.is_empty() {
            return Ok(vec![]);
        }
        if clinic_nums.is_empty() {
            clinic_nums.push(0);
        }
        let defs: Vec<i64> = if defs.is_empty() { vec![] } else { defs.to_vec() };
        let ops_all: Vec<Operatory> = self.db.select::<Operatory>("ORDER BY ItemOrder", ())?;
        let mut ops_filtered: Vec<i64> = op_nums.to_vec();
        if crate::clinics::enabled(&mut self.db)? {
            ops_filtered = ops_all.iter().filter(|o| clinic_nums.contains(&o.clinic_num)).map(|o| o.operatory_num).filter(|n| op_nums.contains(n)).collect();
            if ops_filtered.is_empty() {
                return crate::fail("No operatories for these clinics.");
            }
        }
        let mut provs_filtered: Vec<i64> = prov_nums.to_vec();
        let mut allowed: Vec<i64> = crate::clinics_setup::provs_for_clinics(&mut self.db, clinic_nums)?.iter().map(|p| p.prov_num).collect();
        allowed.dedup();
        provs_filtered.retain(|p| allowed.contains(p));
        if prov_nums.contains(&0) {
            provs_filtered.push(0);
        }
        let ops_f: Vec<&Operatory> = ops_all.iter().filter(|o| ops_filtered.contains(&o.operatory_num)).collect();
        let distinct = |v: Vec<i64>| -> Vec<i64> {
            let mut out = vec![];
            for x in v {
                if !out.contains(&x) {
                    out.push(x);
                }
            }
            out
        };
        let mut dent = distinct(ops_f.iter().filter(|o| provs_filtered.contains(&o.prov_dentist)).map(|o| o.prov_dentist).collect());
        if dent.is_empty() && prov_nums.contains(&0) {
            dent.push(0);
        }
        let mut hyg = distinct(ops_f.iter().filter(|o| provs_filtered.contains(&o.prov_hygienist)).map(|o| o.prov_hygienist).collect());
        if hyg.is_empty() && prov_nums.contains(&0) {
            hyg.push(0);
        }
        let join = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let d = |x: NaiveDate| format!("'{}'", x.format("%Y-%m-%d"));
        let ops_s = join(&ops_filtered);
        let types_s = join(types);
        let defs_s = join(&defs);
        let mut cmd = if for_recall {
            let mut c = format!(
                "(SELECT schedule.* FROM schedule LEFT JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum LEFT JOIN operatory ON operatory.OperatoryNum=scheduleop.OperatoryNum AND operatory.OperatoryNum IN ({ops_s}) WHERE "
            );
            if !provs_filtered.is_empty() {
                c += &format!(" schedule.ProvNum IN({}) AND", join(&provs_filtered));
            }
            c += &format!(" schedule.BlockoutType IN ({defs_s}) AND schedule.SchedDate>={} AND schedule.SchedDate<={} AND schedule.SchedType IN({types_s}))", d(start), d(end));
            c
        } else {
            let mut c = format!(
                "(SELECT schedule.* FROM schedule INNER JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum INNER JOIN operatory ON operatory.OperatoryNum=scheduleop.OperatoryNum WHERE operatory.OperatoryNum IN ({ops_s}) "
            );
            if !provs_filtered.is_empty() {
                c += &format!(" AND schedule.ProvNum IN({})", join(&provs_filtered));
            }
            c += &format!(" AND schedule.BlockoutType IN ({defs_s}) AND schedule.SchedDate>={} AND schedule.SchedDate<={} AND schedule.SchedType IN({types_s}))", d(start), d(end));
            c
        };
        for (col, list) in [("ProvDentist", &dent), ("ProvHygienist", &hyg)] {
            cmd += &format!(
                " UNION (SELECT schedule.* FROM schedule INNER JOIN provider ON schedule.ProvNum=provider.ProvNum INNER JOIN operatory ON schedule.ProvNum=operatory.{col} LEFT JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum WHERE provider.IsHidden!=1 "
            );
            if !list.is_empty() {
                cmd += &format!("AND provider.ProvNum IN ({}) ", join(list));
            }
            cmd += &format!(
                " AND operatory.OperatoryNum IN ({ops_s}) AND schedule.BlockoutType = 0 AND scheduleop.OperatoryNum IS NULL AND schedule.SchedDate>={} AND schedule.SchedDate<={} AND schedule.SchedType IN({types_s}))",
                d(start),
                d(end)
            );
        }
        cmd += " ORDER BY SchedDate";
        let list = self.db.query_text::<Schedule>(&cmd)?;
        if list.is_empty() {
            return Ok(vec![]);
        }
        let nums: Vec<String> = list.iter().map(|s| s.schedule_num.to_string()).collect();
        let rows = self.db.rows_text(&format!("SELECT ScheduleNum,OperatoryNum FROM scheduleop WHERE ScheduleNum IN({})", nums.join(",")))?;
        let mut by_sched: HashMap<i64, Vec<i64>> = HashMap::new();
        for r in rows {
            by_sched.entry(r[0].as_i64()).or_default().push(r[1].as_i64());
        }
        Ok(list.into_iter().map(|s| Sched { ops: by_sched.get(&s.schedule_num).cloned().unwrap_or_default(), s }).collect())
    }
}

/// Appointments.GetForPeriodList(start, end, ops, clinics).
fn appointments_for_period(db: &mut Db, start: NaiveDate, end: NaiveDate, op_nums: &[i64], clinic_nums: &[i64]) -> Result<Vec<Appointment>> {
    if op_nums.is_empty() {
        return Ok(vec![]);
    }
    let join = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
    let mut cmd = format!(
        "SELECT * FROM appointment WHERE appointment.AptDateTime BETWEEN '{}' AND '{}' AND appointment.AptStatus != '3' AND appointment.AptStatus != '5' AND appointment.AptStatus != '6' AND appointment.Op IN ({}) ",
        start.format("%Y-%m-%d"),
        (end + Duration::days(1)).format("%Y-%m-%d"),
        join(op_nums)
    );
    if !clinic_nums.is_empty() {
        cmd += &format!("AND appointment.ClinicNum IN ({})", join(clinic_nums));
    }
    Ok(db.query_text::<Appointment>(&cmd)?)
}

/// GetProvAndOpAvailabilityHelper.
#[allow(clippy::too_many_arguments)]
fn avail_for_day(prov_nums: &[i64], day: NaiveDate, data: &mut Data, behavior: i64, op_nums: &[i64], blockout_types: &[i64], apt: &Appointment, ns: &[i64], all_blockouts: &[Def], ops_all: &[Operatory]) -> Vec<Opening> {
    let provs = provider_schedules(prov_nums, day, &data.schedules, &data.appointments, ns);
    let mut out = vec![];
    if behavior == 0 {
        out = fill_provider_time(&provs, apt, day, blockout_types);
    }
    if behavior == 1 {
        let op_scheds = op_schedules(day, data, op_nums, prov_nums, blockout_types, behavior, all_blockouts, ops_all);
        out = fill_operatory_time(&op_scheds, &provs, apt, day, prov_nums, blockout_types, &data.sched_ops, &data.schedules);
    }
    out
}

/// Appointments.GetProviderScheduleForProvidersAndDate.
fn provider_schedules(prov_nums: &[i64], day: NaiveDate, schedules: &[Sched], appointments: &[Appointment], ns: &[i64]) -> Vec<ProvSched> {
    let mut out: Vec<ProvSched> = prov_nums.iter().map(|p| ProvSched { prov_num: *p, scheduled: [false; BLOCKS], available: [false; BLOCKS] }).collect();
    // OrderByDescending(NS blockout).ThenBy(BlockoutType > 0), stable.
    let mut ordered: Vec<&Sched> = schedules.iter().collect();
    ordered.sort_by_key(|s| (!is_no_sched(ns, s.s.blockout_type), s.s.blockout_type > 0));
    for s in ordered {
        if s.s.sched_date != day {
            continue;
        }
        let Some(idx) = prov_nums.iter().position(|p| *p == s.s.prov_num) else { continue };
        let start = (minutes(s.s.start_time) / 5) as usize;
        let len = minutes(s.s.stop_time - s.s.start_time) / 5;
        for i in 0..len.max(0) as usize {
            let b = start + i;
            if b >= BLOCKS {
                break;
            }
            let v = !(s.s.blockout_type > 0 && is_no_sched(ns, s.s.blockout_type));
            out[idx].available[b] = v;
            out[idx].scheduled[b] = v;
        }
    }
    for a in appointments {
        if a.apt_date_time.date() != day {
            continue;
        }
        let who = if !a.is_hygiene && prov_nums.contains(&a.prov_num) {
            a.prov_num
        } else if a.is_hygiene && prov_nums.contains(&a.prov_hyg) {
            a.prov_hyg
        } else {
            continue;
        };
        let idx = prov_nums.iter().position(|p| *p == who).unwrap();
        let start = (a.apt_date_time.time().num_seconds_from_midnight() / 60 / 5) as usize;
        for (i, c) in a.pattern.chars().enumerate() {
            if c == 'X' {
                if start + i >= BLOCKS {
                    break;
                }
                out[idx].available[start + i] = false;
            }
        }
    }
    out
}

/// FillProviderTimeHelper.
fn fill_provider_time(provs: &[ProvSched], apt: &Appointment, day: NaiveDate, blockout_types: &[i64]) -> Vec<Opening> {
    let mut out: Vec<Opening> = vec![];
    let pattern: Vec<char> = apt.pattern.chars().collect();
    let midnight = day.and_time(NaiveTime::MIN);
    for p in provs {
        for j in 0..BLOCKS {
            let only_provs = p.prov_num == 0 && blockout_types[0] == 0;
            if j + pattern.len() > BLOCKS {
                break;
            }
            let dt = midnight + Duration::minutes(j as i64 * 5);
            if out.iter().any(|o| o.date_time == dt) {
                continue;
            }
            let mut add = true;
            for (k, c) in pattern.iter().enumerate() {
                if (!p.available[j + k] && *c == 'X') || !p.scheduled[j + k] || only_provs {
                    add = false;
                    break;
                }
            }
            if add {
                out.push(Opening { date_time: dt, prov_num: p.prov_num, clinic_num: 0, op_num: 0 });
            }
        }
    }
    out
}

/// GetAllForDate.
#[allow(clippy::too_many_arguments)]
fn op_schedules(day: NaiveDate, data: &mut Data, op_nums: &[i64], prov_nums: &[i64], blockout_types: &[i64], behavior: i64, all_blockouts: &[Def], ops_all: &[Operatory]) -> Vec<OpSched> {
    let ops: Vec<&Operatory> = ops_all.iter().filter(|o| op_nums.contains(&o.operatory_num)).collect();
    data.sched_ops.retain(|x| op_nums.contains(&x.operatory_num));
    let mut by_sched: HashMap<i64, Vec<i64>> = ops.iter().map(|o| (o.operatory_num, vec![])).collect();
    let by_op: HashMap<i64, [i64; 2]> = ops.iter().map(|o| (o.operatory_num, [o.prov_dentist, o.prov_hygienist])).collect();
    let op_keys: Vec<i64> = ops.iter().map(|o| o.operatory_num).collect();
    let mut scheds: Vec<OpSched> = op_nums.iter().map(|n| OpSched { op_num: *n, available: [true; BLOCKS], prov_nums: vec![] }).collect();
    let add = |by: &mut HashMap<i64, Vec<i64>>, opnums: &[i64], prov: i64| {
        for o in opnums {
            if let Some(l) = by.get_mut(o) {
                if !l.contains(&prov) {
                    l.push(prov);
                }
            }
        }
    };
    for s in data.schedules.iter().filter(|s| s.s.sched_date == day) {
        let mut so: Vec<i64> = vec![];
        for x in data.sched_ops.iter().filter(|x| x.schedule_num == s.s.schedule_num) {
            if !so.contains(&x.operatory_num) {
                so.push(x.operatory_num);
            }
        }
        if !so.is_empty() {
            add(&mut by_sched, &so, s.s.prov_num);
        } else {
            add(&mut by_sched, &op_keys, s.s.prov_num);
        }
    }
    let max_prov = prov_nums.iter().copied().max().unwrap_or(0);
    for op in &ops {
        let Some(os) = scheds.iter_mut().find(|x| x.op_num == op.operatory_num) else { continue };
        let sched_provs = by_sched.get(&op.operatory_num).cloned().unwrap_or_default();
        let op_provs = by_op[&op.operatory_num];
        if blockout_types.iter().any(|x| *x > 0) && max_prov == 0 && sched_provs.contains(&0) {
            os.prov_nums.push(0);
        } else if op_provs[0] == 0 && op_provs[1] == 0 {
            if behavior == 1 && data.sched_ops.is_empty() {
                continue;
            }
            os.prov_nums = sched_provs;
        } else {
            // Intersect: distinct, in the schedules' order.
            for p in sched_provs {
                if op_provs.contains(&p) && !os.prov_nums.contains(&p) {
                    os.prov_nums.push(p);
                }
            }
        }
    }
    for a in data.appointments.iter().filter(|a| a.op != 0 && a.apt_date_time.date() == day) {
        let Some(os) = scheds.iter_mut().find(|x| x.op_num == a.op) else { continue };
        let start = (a.apt_date_time.time().num_seconds_from_midnight() / 60 / 5) as usize;
        for j in 0..a.pattern.chars().count() {
            if start + j < BLOCKS {
                os.available[start + j] = false;
            }
        }
    }
    let mut dont: Vec<i64> = vec![];
    for b in all_blockouts {
        if b.item_value.contains("NS") {
            dont.push(b.def_num);
            continue;
        }
        if blockout_types.iter().any(|x| *x > 0) && !blockout_types.contains(&b.def_num) {
            dont.push(b.def_num);
        }
    }
    if !dont.is_empty() {
        for s in data.schedules.iter().filter(|s| s.s.prov_num == 0 && s.s.sched_type == ScheduleType::Blockout && s.s.sched_date == day && dont.contains(&s.s.blockout_type)) {
            let dur = minutes(s.s.stop_time - s.s.start_time) as f64;
            let incs = (dur / 5.0).ceil() as i64;
            let start = minutes(s.s.start_time) / 5;
            for x in data.sched_ops.iter().filter(|x| x.schedule_num == s.s.schedule_num) {
                let Some(os) = scheds.iter_mut().find(|o| o.op_num == x.operatory_num) else { continue };
                for i in 0..incs.max(0) {
                    let b = (start + i) as usize;
                    if b < BLOCKS {
                        os.available[b] = false;
                    }
                }
            }
        }
    }
    scheds.into_iter().filter(|x| x.prov_nums.iter().any(|p| prov_nums.contains(p))).collect()
}

/// FillOperatoryTime.
#[allow(clippy::too_many_arguments)]
fn fill_operatory_time(op_scheds: &[OpSched], provs: &[ProvSched], apt: &Appointment, day: NaiveDate, prov_nums: &[i64], blockout_types: &[i64], sched_ops: &[ScheduleOp], schedules: &[Sched]) -> Vec<Opening> {
    let mut out = vec![];
    let pattern: Vec<char> = apt.pattern.chars().collect();
    let midnight = day.and_time(NaiveTime::MIN);
    for i in 0..BLOCKS {
        if i + pattern.len() > BLOCKS {
            break;
        }
        let t = Duration::minutes(i as i64 * 5);
        let in_time = |s: &Sched| s.s.sched_date == day && s.s.start_time <= t && s.s.stop_time >= t;
        for os in op_scheds {
            if (0..pattern.len()).any(|k| !os.available[i + k]) {
                continue;
            }
            let mut prov_ok = false;
            let mut prov_avail = 0;
            for k in 0..prov_nums.len() {
                if !os.prov_nums.contains(&prov_nums[k]) {
                    continue;
                }
                prov_ok = true;
                prov_avail = provs[k].prov_num;
                for (m, c) in pattern.iter().enumerate() {
                    if (!provs[k].available[i + m] && *c == 'X') || !provs[k].scheduled[i + m] || (provs[k].prov_num == 0 && blockout_types[0] == 0) {
                        prov_ok = false;
                        break;
                    } else if prov_avail == 0 {
                        let blockouts: Vec<i64> = schedules.iter().filter(|s| s.s.prov_num == 0 && in_time(s)).map(|s| s.s.schedule_num).collect();
                        let ops: Vec<i64> = sched_ops.iter().filter(|x| blockouts.contains(&x.schedule_num)).map(|x| x.operatory_num).collect();
                        if !ops.contains(&os.op_num) {
                            prov_ok = false;
                        }
                    } else {
                        let any = schedules.iter().any(|s| s.s.prov_num == prov_avail && (s.ops.is_empty() || s.ops.contains(&os.op_num)) && in_time(s));
                        if !any {
                            prov_ok = false;
                        }
                    }
                }
                if prov_ok {
                    break;
                }
            }
            if prov_ok {
                out.push(Opening { date_time: midnight + t, prov_num: prov_avail, clinic_num: 0, op_num: os.op_num });
            }
        }
    }
    out
}

/// The appointment panel's and Advanced window's line for an opening: "ddd\tM/d/yyyy     h:mm tt".
pub fn opening_line(o: &Opening) -> String {
    format!("{}\t{}     {}", o.date_time.format("%a"), o.date_time.format("%-m/%-d/%Y"), short_time(o.date_time))
}

/// ToShortTimeString (en-US): "h:mm AM".
pub fn short_time(dt: NaiveDateTime) -> String {
    let h = dt.hour();
    let (h12, ap) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{}:{:02} {}", h12, dt.minute(), ap)
}

/// The search box's operatories and clinics (ControlAppt.DoSearch): without clinics every visible operatory; with a
/// clinic its visible operatories; at headquarters the view's operatories and their clinics. Err for the none view.
pub fn search_ops_and_clinics(s: &mut Session, view: i64) -> Result<(Vec<i64>, Vec<i64>)> {
    if !crate::clinics::enabled(&mut s.db)? {
        let ops = s.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.iter().map(|o| o.operatory_num).collect();
        return Ok((ops, vec![]));
    }
    let cur = crate::clinics::current();
    if cur != 0 {
        let ops = s.db.select::<Operatory>("WHERE IsHidden = 0 AND ClinicNum = ? ORDER BY ItemOrder", (cur,))?.iter().map(|o| o.operatory_num).collect();
        return Ok((ops, vec![cur]));
    }
    if view == 0 {
        return crate::fail("Must have a view selected to search for appointment.");
    }
    view_ops_and_clinics(s, view)
}

/// ApptViewItems.GetOpsForView then Operatories.GetOperatories(ops, isShort): the view's visible operatories (by
/// ItemOrder) and their distinct clinics.
pub fn view_ops_and_clinics(s: &mut Session, view: i64) -> Result<(Vec<i64>, Vec<i64>)> {
    let view_ops: Vec<i64> = s.db.select::<ApptViewItem>("WHERE ApptViewNum = ? AND OpNum != 0", (view,))?.iter().map(|i| i.op_num).collect();
    let ops: Vec<Operatory> = s.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().filter(|o| view_ops.contains(&o.operatory_num)).collect();
    let mut clinics = vec![];
    for o in &ops {
        if !clinics.contains(&o.clinic_num) {
            clinics.push(o.clinic_num);
        }
    }
    Ok((ops.iter().map(|o| o.operatory_num).collect(), clinics))
}

/// The pinboard appointment's blockout types from its appointment type (AppointmentType.BlockoutTypes), or None.
pub fn apt_type_blockouts(s: &mut Session, apt_num: i64) -> Result<Option<Vec<i64>>> {
    let Some(apt) = s.db.select_one::<Appointment>(apt_num)? else { return Ok(None) };
    let Some(t) = s.db.select_one::<AppointmentType>(apt.appointment_type_num)? else { return Ok(None) };
    if t.blockout_types.is_empty() {
        return Ok(None);
    }
    Ok(Some(t.blockout_types.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().parse::<i64>().unwrap_or(0)).collect()))
}
