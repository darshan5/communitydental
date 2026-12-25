//! The schedule window (FormSchedule: Manage > View Schedule, and Setup > Schedules): the calendar of provider and
//! employee schedules, practice notes and holidays by week.
use crate::{Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveTime};

/// The window's choices.
#[derive(Clone, Debug, Default)]
pub struct ScheduleFilter {
    pub from: String,
    pub to: String,
    pub providers: Vec<i64>,
    pub employees: Vec<i64>,
    pub practice_notes: bool,
    /// Clinics on: Show Clinic Notes, the clinic box's pick (0 Headquarters) and Show Clinic Schedules.
    pub clinic_notes: bool,
    pub clinic_num: i64,
    pub show_clinic_schedules: bool,
}

/// What the window may do: edit (Schedules permission, Setup mode) or only view.
#[derive(Clone, Debug, Default)]
pub struct ScheduleWindow {
    pub setup: bool,
    /// Providers and employees offered (the first of each is "none").
    pub providers: Vec<(i64, String)>,
    pub employees: Vec<(i64, String)>,
    pub filter: ScheduleFilter,
    /// Clinics on: the clinic box (Headquarters and the user's clinics).
    pub clinics_on: bool,
    pub clinics: Vec<(i64, String)>,
}

/// Schedules.GetRowCal: the calendar row of a date (rows start on Sunday).
pub fn row_cal(start: NaiveDate, d: NaiveDate) -> usize {
    let interval = (d - start).num_days();
    let first_week = 7 - start.weekday().num_days_from_sunday() as i64;
    let rest = interval - first_week;
    if rest < 0 {
        return 0;
    }
    ((rest as f64 + 1.0) / 7.0).ceil() as usize
}

/// Schedules.GetDateCal.
pub fn date_cal(start: NaiveDate, row: usize, col: usize) -> NaiveDate {
    let first = start - Duration::days(start.weekday().num_days_from_sunday() as i64);
    first + Duration::days((row * 7 + col) as i64)
}

/// DateTime.ToString("h:mm").
fn hmm(t: NaiveTime) -> String {
    t.format("%-I:%M").to_string()
}

impl Session {
    /// FormSchedule's load: Setup mode with the Schedules permission (from the first of this month for a year),
    /// otherwise view only (from this week's Sunday for a month). The employees picked in the time clock come in
    /// selected, with their users' providers.
    pub fn schedule_window(&mut self, employees_picked: &[i64]) -> Result<ScheduleWindow> {
        let today = self.today();
        let setup = self.require_dated(EnumPermType::Schedules, cd_model::table::MIN_DATE, 0, -1.0).is_ok();
        let (from, to) = if setup {
            let f = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
            (f, crate::pay_plans::add_months_pub(f, 12) - Duration::days(1))
        } else {
            let f = today - Duration::days(today.weekday().num_days_from_sunday() as i64);
            (f, crate::pay_plans::add_months_pub(f, 1) - Duration::days(1))
        };
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let (clinics, clinic_num) = if clinics_on {
            let user = self.user.clone();
            crate::clinics_setup::picker(&mut self.db, &user, false, true, "Headquarters")?
        } else {
            (vec![], 0)
        };
        let clinic_num = clinic_num.max(0);
        let (providers, employees) = self.schedule_people(clinic_num)?;
        // Clinic notes start checked only with clinics on (RefreshClinicData).
        let mut f = ScheduleFilter { from: crate::format::short_date_raw(from), to: crate::format::short_date_raw(to), practice_notes: true, clinic_notes: clinics_on, clinic_num, ..Default::default() };
        if !employees_picked.is_empty() {
            f.employees = employees_picked.to_vec();
            let users = self.db.select::<Userod>("", ())?;
            f.providers = users.iter().filter(|u| employees_picked.contains(&u.employee_num) && u.prov_num != 0).map(|u| u.prov_num).collect();
        } else if self.db.pref("ScheduleProvEmpSelectAll")?.as_deref() == Some("1") {
            f.employees = employees.iter().skip(1).map(|x| x.0).collect();
            f.providers = providers.iter().skip(1).map(|x| x.0).collect();
        }
        Ok(ScheduleWindow { setup, providers, employees, filter: f, clinics_on, clinics })
    }

    /// FillEmployeesAndProviders: "none" first, then the clinic's employees and providers (all of them without
    /// clinics).
    pub fn schedule_people(&mut self, clinic_num: i64) -> Result<(Vec<(i64, String)>, Vec<(i64, String)>)> {
        let mut employees = vec![(0, "none".to_string())];
        employees.extend(crate::clinics_setup::emps_for_clinic(&mut self.db, clinic_num, false, false)?.into_iter().map(|e| (e.employee_num, e.f_name)));
        let mut providers = vec![(0, "none".to_string())];
        providers.extend(crate::clinics_setup::provs_for_clinic(&mut self.db, clinic_num)?.into_iter().map(|p| (p.prov_num, p.abbr)));
        Ok((providers, employees))
    }

    /// The clinic box changed: the people lists refilled for that clinic (the picks cleared, as 24.3 refills them).
    pub fn schedule_clinic_changed(&mut self, w: &mut ScheduleWindow, clinic_num: i64) -> Result<()> {
        w.filter.clinic_num = clinic_num;
        let (p, e) = self.schedule_people(clinic_num)?;
        w.providers = p;
        w.employees = e;
        w.filter.providers.retain(|x| w.providers.iter().any(|p| p.0 == *x));
        w.filter.employees.retain(|x| w.employees.iter().any(|e| e.0 == *x));
        Ok(())
    }

    /// Schedules.GetPeriod: the calendar's cells, a row per week and a column per day (Sunday first).
    pub fn schedule_period(&mut self, f: &ScheduleFilter) -> Result<(NaiveDate, Vec<[String; 7]>)> {
        let bad = || crate::Error("Please fix date errors first.".into());
        let start = crate::format::parse_short_date(&f.from).ok_or_else(bad)?;
        let end = crate::format::parse_short_date(&f.to).ok_or_else(bad)?;
        let rows = row_cal(start, end) + 1;
        let mut table = vec![<[String; 7]>::default(); rows];
        let mut d = start;
        while d <= end {
            table[row_cal(start, d)][d.weekday().num_days_from_sunday() as usize] = d.format("%b %-d, %Y").to_string();
            d += Duration::days(1);
        }
        if f.providers.is_empty() && f.employees.is_empty() && !f.practice_notes && !f.clinic_notes {
            return Ok((start, table));
        }
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let by_clinic = f.show_clinic_schedules && f.clinic_num != 0;
        let (s, e) = (start.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string());
        // Show Clinic Schedules with a clinic: only schedules in that clinic's operatories.
        let (op_join, op_where) = if by_clinic {
            ("INNER JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum INNER JOIN operatory ON scheduleop.OperatoryNum=operatory.OperatoryNum ".to_string(), format!("AND operatory.ClinicNum={} ", f.clinic_num))
        } else {
            (String::new(), String::new())
        };
        let core = format!(
            "SELECT Abbr,employee.FName,Note,SchedDate,SchedType,Status,StartTime,StopTime,schedule.ClinicNum,provider.ItemOrder FROM schedule \
             {op_join}LEFT JOIN provider ON schedule.ProvNum=provider.ProvNum LEFT JOIN employee ON schedule.EmployeeNum=employee.EmployeeNum \
             WHERE SchedDate BETWEEN '{s}' AND '{e}' {op_where}"
        );
        let dynamic = format!(
            "SELECT Abbr,employee.FName,Note,SchedDate,SchedType,Status,StartTime,StopTime,schedule.ClinicNum,provider.ItemOrder FROM schedule \
             LEFT JOIN provider ON schedule.ProvNum=provider.ProvNum \
             LEFT JOIN operatory ON operatory.ProvDentist=provider.ProvNum OR operatory.ProvHygienist=provider.ProvNum \
             LEFT JOIN employee ON schedule.EmployeeNum=employee.EmployeeNum LEFT JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum \
             WHERE SchedDate BETWEEN '{s}' AND '{e}' AND scheduleop.ScheduleNum IS NULL {op_where}"
        );
        let mut filters = vec![];
        if f.practice_notes {
            filters.push(format!("AND (SchedType={} AND schedule.ClinicNum=0)", ScheduleType::Practice.0));
        }
        if f.clinic_notes {
            let c = if f.clinic_num == 0 { ">0".to_string() } else { format!("={}", f.clinic_num) };
            filters.push(format!("AND (SchedType={} AND schedule.ClinicNum{c})", ScheduleType::Practice.0));
        }
        let ids = |l: &[i64]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        if !f.providers.is_empty() {
            filters.push(format!("AND schedule.ProvNum IN({})", ids(&f.providers)));
        }
        if !f.employees.is_empty() {
            filters.push(format!("AND schedule.EmployeeNum IN({})", ids(&f.employees)));
        }
        let mut sql = String::new();
        for x in &filters {
            if !sql.is_empty() {
                sql += " UNION ";
            }
            sql += &format!("{core}{x} UNION {dynamic}{x}");
        }
        sql += " ORDER BY SchedDate,FName,ItemOrder,StartTime,ClinicNum,Status";
        let raw = self.db.rows(&sql, ())?;
        let clinic_abbrs: Vec<(i64, String)> = crate::clinics::all(&mut self.db)?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        let midnight = NaiveTime::MIN;
        for (i, r) in raw.iter().enumerate() {
            let (abbr, fname, note) = (r[0].as_str(), r[1].as_str(), r[2].as_str());
            let date = r[3].as_date();
            let status = r[5].as_i64();
            let st = NaiveTime::MIN + r[6].as_time();
            let sp = NaiveTime::MIN + r[7].as_time();
            let cell = &mut table[row_cal(start, date)][date.weekday().num_days_from_sunday() as usize];
            let same = i > 0 && raw[i - 1][0].as_str() == abbr && raw[i - 1][1].as_str() == fname && raw[i - 1][3].as_date() == date;
            let note_or_holiday = st == midnight && sp == midnight;
            let clinic_label = |c: i64| -> String {
                let a = clinic_abbrs.iter().find(|x| x.0 == c).map(|x| x.1.clone()).unwrap_or_default();
                if a.is_empty() { "Headquarters".to_string() } else { a }
            };
            if same {
                if note_or_holiday {
                    if (clinics_on && raw[i - 1][8].as_i64() != r[8].as_i64()) || raw[i - 1][5].as_i64() != status {
                        *cell += "\r\n";
                        *cell += if status == 2 { "Holiday" } else { "Note" };
                        if clinics_on && r[4].as_i64() == 0 {
                            *cell += &format!(" ({})", clinic_label(r[8].as_i64()));
                        }
                        *cell += ":";
                    } else {
                        *cell += ",";
                    }
                } else {
                    *cell += &format!(", {}-{}", hmm(st), hmm(sp));
                }
            } else {
                *cell += "\r\n";
                if note_or_holiday {
                    if status == 2 {
                        *cell += "Holiday";
                    } else {
                        if !abbr.is_empty() {
                            *cell += &format!("{abbr} ");
                        }
                        if !fname.is_empty() {
                            *cell += &format!("{fname} ");
                        }
                        *cell += "Note";
                    }
                    if clinics_on && r[4].as_i64() == 0 {
                        *cell += &format!(" ({})", clinic_label(r[8].as_i64()));
                    }
                    *cell += ":";
                } else {
                    if !abbr.is_empty() {
                        *cell += &format!("{abbr} ");
                    }
                    if !fname.is_empty() {
                        *cell += &format!("{fname} ");
                    }
                    *cell += &format!("{}-{}", hmm(st), hmm(sp));
                }
            }
            if !note.is_empty() {
                *cell += &format!(" {note}");
            }
        }
        Ok((start, table))
    }
}

/// A schedule of the day being edited, with its operatories.
#[derive(Clone, Debug, PartialEq)]
pub struct DayItem {
    pub sched: Schedule,
    pub ops: Vec<i64>,
}

/// FormScheduleDayEdit: the day's practice notes and holidays and the providers' and employees' schedules, edited in
/// memory and saved together (Schedules.SetForDay).
#[derive(Clone, Debug, Default)]
pub struct DayEdit {
    pub date: NaiveDate,
    pub items: Vec<DayItem>,
    old: Vec<DayItem>,
    pub providers: Vec<Provider>,
    pub employees: Vec<Employee>,
    pub operatories: Vec<Operatory>,
    /// Clinics on: the day's clinic (0 Headquarters) and the clinics for the note labels and the sort (headquarters
    /// first with a blank abbreviation, then the user's clinics).
    pub clinics_on: bool,
    pub clinic_num: i64,
    pub clinic_list: Vec<(i64, String)>,
    pub clinic_abbrs: Vec<(i64, String)>,
}

/// What a new or edited schedule gets (FormScheduleEdit's boxes).
#[derive(Clone, Debug, Default)]
pub struct SchedFields {
    pub start: String,
    pub stop: String,
    /// Operatories chosen; empty for "not specified".
    pub ops: Vec<i64>,
    pub note: String,
}

pub(crate) fn parse_clock(t: &str) -> Option<Duration> {
    let dt = crate::format::parse_date_time(&format!("1/1/2000 {}", t.trim()))?;
    Some(dt - dt.date().and_hms_opt(0, 0, 0).unwrap())
}

/// TimeSpan.ToShortTimeString of a time of day.
pub fn short_tod(t: Duration) -> String {
    crate::format::short_time(NaiveDate::from_ymd_opt(2000, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap() + t)
}

impl Session {
    /// The day's schedules (RefreshDayEditForPracticeProvsEmps for every provider and employee).
    pub fn schedule_day_open(&mut self, date: NaiveDate) -> Result<DayEdit> {
        self.schedule_day_open_for(date, 0)
    }

    /// FormScheduleDayEdit for the main window's clinic: that clinic's providers and employees, practice notes plus
    /// the clinic's notes.
    pub fn schedule_day_open_for(&mut self, date: NaiveDate, clinic_num: i64) -> Result<DayEdit> {
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let providers = crate::clinics_setup::provs_for_clinic(&mut self.db, clinic_num)?;
        let employees = crate::clinics_setup::emps_for_clinic(&mut self.db, clinic_num, false, false)?;
        let operatories = self.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let user = self.user.clone();
        let mut clinic_list = vec![(0, String::new())];
        clinic_list.extend(crate::clinics::for_user(&mut self.db, &user, false)?.into_iter().map(|c| (c.clinic_num, c.abbr)));
        let clinic_abbrs = crate::clinics::all(&mut self.db)?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        let mut d = DayEdit { date, providers, employees, operatories, clinics_on, clinic_num: if clinics_on { clinic_num } else { 0 }, clinic_list, clinic_abbrs, ..Default::default() };
        self.schedule_day_load(&mut d)?;
        Ok(d)
    }

    fn schedule_day_load(&mut self, d: &mut DayEdit) -> Result<()> {
        let ids = |l: Vec<i64>| l.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut ors = vec![];
        if !d.providers.is_empty() {
            ors.push(format!("(SchedType={} AND ProvNum IN ({}))", ScheduleType::Provider.0, ids(d.providers.iter().map(|p| p.prov_num).collect())));
        }
        if !d.employees.is_empty() {
            ors.push(format!("(SchedType={} AND EmployeeNum IN ({}))", ScheduleType::Employee.0, ids(d.employees.iter().map(|e| e.employee_num).collect())));
        }
        if d.clinic_num > 0 {
            ors.push(format!("(SchedType={} AND ClinicNum IN (0,{}))", ScheduleType::Practice.0, d.clinic_num));
        } else {
            ors.push(format!("SchedType={}", ScheduleType::Practice.0));
        }
        let list = self.db.select::<Schedule>(&format!("WHERE SchedDate = ? AND ({})", ors.join(" OR ")), (d.date.format("%Y-%m-%d").to_string(),))?;
        let mut items = vec![];
        for s in list {
            let ops: Vec<i64> = self.db.rows("SELECT OperatoryNum FROM scheduleop WHERE ScheduleNum = ?", (s.schedule_num,))?.iter().map(|r| r[0].as_i64()).collect();
            items.push(DayItem { sched: s, ops });
        }
        d.old = items.clone();
        d.items = items;
        Ok(())
    }

    /// FillGrid: the schedules sorted as CompareSchedule sorts them, with the grid's cells (provider, employee, start,
    /// stop, operatories, note), filtered by the search text. Each row carries its index into `items`.
    pub fn schedule_day_rows(&mut self, d: &mut DayEdit, search: &str) -> Vec<(usize, [String; 6])> {
        let provs = d.providers.clone();
        let emps = d.employees.clone();
        let order = |p: i64| provs.iter().find(|x| x.prov_num == p).map_or(0, |x| x.item_order);
        let emp = |n: i64| emps.iter().find(|x| x.employee_num == n).cloned().unwrap_or_default();
        let clinic_list = d.clinic_list.clone();
        crate::dotnet_sort::sort_by(&mut d.items, |x, y| {
            let (a, b) = (&x.sched, &y.sched);
            a.sched_type
                .0
                .cmp(&b.sched_type.0)
                .then_with(|| if a.prov_num != b.prov_num { order(a.prov_num).cmp(&order(b.prov_num)) } else { std::cmp::Ordering::Equal })
                .then_with(|| {
                    if a.employee_num != b.employee_num {
                        let (ea, eb) = (emp(a.employee_num), emp(b.employee_num));
                        ea.f_name.cmp(&eb.f_name).then(ea.l_name.cmp(&eb.l_name)).then(a.employee_num.cmp(&b.employee_num))
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .then(a.start_time.cmp(&b.start_time))
                .then_with(|| {
                    let (ca, cb) = (clinic_list.iter().find(|c| c.0 == a.clinic_num), clinic_list.iter().find(|c| c.0 == b.clinic_num));
                    match (ca, cb) {
                        (Some(x), Some(y)) if a.clinic_num != b.clinic_num => x.1.cmp(&y.1),
                        _ => std::cmp::Ordering::Equal,
                    }
                })
                .then(b.status.0.cmp(&a.status.0))
                .then(a.note.cmp(&b.note))
                .then(a.schedule_num.cmp(&b.schedule_num))
        });
        let mut out = vec![];
        for (i, it) in d.items.iter().enumerate() {
            let s = &it.sched;
            let blank = s.start_time.is_zero() && s.stop_time.is_zero();
            let ops = it.ops.iter().filter_map(|o| d.operatories.iter().find(|x| x.operatory_num == *o)).map(|o| o.abbrev.clone()).collect::<Vec<_>>().join(",");
            let mut note = String::new();
            if s.sched_type == ScheduleType::Practice {
                let mut label = String::new();
                if d.clinics_on {
                    let a = d.clinic_abbrs.iter().find(|c| c.0 == s.clinic_num).map(|c| c.1.clone()).unwrap_or_default();
                    label = format!(" ({})", if a.is_empty() { "Headquarters".to_string() } else { a });
                    if s.status != SchedStatus::Holiday {
                        note = format!("Note{label}: ");
                    }
                }
                if s.status == SchedStatus::Holiday {
                    note = format!("Holiday{label}: ");
                }
            }
            note += &s.note;
            let cells = [
                if s.prov_num == 0 { String::new() } else { provs.iter().find(|p| p.prov_num == s.prov_num).map(|p| p.abbr.clone()).unwrap_or_default() },
                if s.employee_num == 0 { String::new() } else { emp(s.employee_num).f_name },
                if blank { String::new() } else { short_tod(s.start_time) },
                if blank { String::new() } else { short_tod(s.stop_time) },
                ops,
                note,
            ];
            let q = search.trim().to_lowercase();
            if !q.is_empty() && !cells.iter().any(|c| c.to_lowercase().trim().contains(&q)) {
                continue;
            }
            out.push((i, cells));
        }
        out
    }

    /// ValidateLists for the buttons that add for the providers and employees chosen.
    pub fn schedule_day_check_people(&self, provs: &[i64], emps: &[i64]) -> Result<bool> {
        if provs.is_empty() && emps.is_empty() {
            return crate::fail("Please select at least one provider or one employee first.");
        }
        // Ok(true): both are chosen, 24.3 asks "Both providers and employees are selected, would you like to continue?"
        Ok(!provs.is_empty() && !emps.is_empty())
    }

    /// FormScheduleEdit's Save for a time block: Ok(Some(question)) when providers' schedules would overlap.
    fn sched_fields_apply(&mut self, d: &DayEdit, item: &mut DayItem, f: &SchedFields, provs: &[i64], overlap_ok: bool, others: &[DayItem]) -> Result<Option<String>> {
        // _isHolidayOrNote: no times.
        let blank = item.sched.start_time.is_zero() && item.sched.stop_time.is_zero();
        if !blank {
            let (Some(st), Some(sp)) = (parse_clock(&f.start), parse_clock(&f.stop)) else { return crate::fail("Incorrect time format") };
            if st > sp {
                return crate::fail("Stop time must be later than start time.");
            }
            item.ops = f.ops.clone();
            item.sched.start_time = st;
            item.sched.stop_time = sp;
            // Schedules.GetOverlappingSchedProvNums.
            let mut overlapping: Vec<i64> = vec![];
            if provs.len() > 1 && !f.ops.is_empty() {
                overlapping = provs.to_vec();
                overlapping.dedup();
            } else {
                let mut prov_only: Vec<DayItem> = others.iter().filter(|x| x.sched.sched_type == ScheduleType::Provider).cloned().collect();
                for p in provs {
                    let mut t = item.clone();
                    t.sched.prov_num = *p;
                    if item.sched.schedule_num == 0 {
                        prov_only.push(t.clone());
                    }
                    let hits = if t.ops.is_empty() {
                        prov_only.iter().filter(|x| x.sched.prov_num == t.sched.prov_num && x.ops.is_empty() && t.sched.start_time < x.sched.stop_time && t.sched.stop_time >= x.sched.start_time).count()
                    } else {
                        prov_only.iter().filter(|x| !x.ops.is_empty() && t.sched.start_time < x.sched.stop_time && t.sched.stop_time >= x.sched.start_time && x.ops.iter().any(|o| f.ops.contains(o))).count()
                    };
                    if hits > 1 && !overlapping.contains(p) {
                        overlapping.push(*p);
                    }
                }
            }
            if !overlapping.is_empty() && !overlap_ok {
                let names: Vec<String> = overlapping.iter().map(|p| d.providers.iter().find(|x| x.prov_num == *p).map(|x| format!("{}- {}, {}", x.abbr, x.l_name, x.f_name)).unwrap_or_default()).collect();
                return Ok(Some(format!("Overlapping provider schedules detected, would you like to continue anyway?\r\nProviders affected:\r\n  {}", names.join("\r\n  "))));
            }
        } else if item.sched.status != SchedStatus::Holiday && f.note.is_empty() {
            return crate::fail("Please enter a note first.");
        }
        item.sched.note = f.note.clone();
        item.ops = if blank { vec![] } else { f.ops.clone() };
        item.sched.clinic_num = 0;
        Ok(None)
    }

    /// Add (time block): one schedule per provider and employee chosen, 8 to 5 by default, with the entries.
    pub fn schedule_day_add_time(&mut self, d: &mut DayEdit, provs: &[i64], emps: &[i64], f: &SchedFields, overlap_ok: bool) -> Result<Option<String>> {
        let mut base = DayItem { sched: Schedule { sched_date: d.date, status: SchedStatus::Open, start_time: Duration::hours(8), stop_time: Duration::hours(17), ..Default::default() }, ops: vec![] };
        let others = d.items.clone();
        if let Some(q) = self.sched_fields_apply(d, &mut base, f, provs, overlap_ok, &others)? {
            return Ok(Some(q));
        }
        let user = self.user.clone();
        let mut prov_names = vec![];
        for p in provs {
            let mut t = base.clone();
            t.sched.sched_type = ScheduleType::Provider;
            t.sched.prov_num = *p;
            d.items.push(t);
            if let Some(x) = d.providers.iter().find(|x| x.prov_num == *p) {
                let mut n = format!("{} {}", x.f_name, x.l_name);
                if !x.suffix.is_empty() {
                    n += &format!(", {}", x.suffix);
                }
                if !prov_names.contains(&n) {
                    prov_names.push(n);
                }
            }
        }
        prov_names.sort();
        if !prov_names.is_empty() {
            security_log_sched(self, &user, &format!("Schedule Added for {} on {}", prov_names.join(", "), crate::format::short_date_raw(d.date)))?;
        }
        let mut emp_names = vec![];
        for e in emps {
            let mut t = base.clone();
            t.sched.sched_type = ScheduleType::Employee;
            t.sched.employee_num = *e;
            d.items.push(t);
            if let Some(x) = d.employees.iter().find(|x| x.employee_num == *e) {
                if !emp_names.contains(&x.f_name) {
                    emp_names.push(x.f_name.clone());
                }
            }
        }
        emp_names.sort();
        if !emp_names.is_empty() {
            security_log_sched(self, &user, &format!("Schedule Added for {} on {}", emp_names.join(", "), crate::format::short_date_raw(d.date)))?;
        }
        Ok(None)
    }

    /// Provider Note (for the people chosen), Note (practice) or Holiday.
    pub fn schedule_day_add_note(&mut self, d: &mut DayEdit, kind: u8, provs: &[i64], emps: &[i64], note: &str) -> Result<()> {
        let holiday = kind == 2;
        if !holiday && note.is_empty() {
            return crate::fail("Please enter a note first.");
        }
        let base = Schedule { sched_date: d.date, status: if holiday { SchedStatus::Holiday } else { SchedStatus::Open }, note: note.into(), ..Default::default() };
        if kind == 0 {
            for p in provs {
                d.items.push(DayItem { sched: Schedule { sched_type: ScheduleType::Provider, prov_num: *p, ..base.clone() }, ops: vec![] });
            }
            for e in emps {
                d.items.push(DayItem { sched: Schedule { sched_type: ScheduleType::Employee, employee_num: *e, ..base.clone() }, ops: vec![] });
            }
        } else {
            // A practice note or holiday belongs to the day's clinic.
            d.items.push(DayItem { sched: Schedule { sched_type: ScheduleType::Practice, clinic_num: d.clinic_num, ..base }, ops: vec![] });
        }
        Ok(())
    }

    /// Double-click a schedule: its window's Save.
    pub fn schedule_day_edit(&mut self, d: &mut DayEdit, index: usize, f: &SchedFields, overlap_ok: bool) -> Result<Option<String>> {
        let mut item = d.items[index].clone();
        let others: Vec<DayItem> = d.items.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, x)| x.clone()).collect();
        let provs = if item.sched.prov_num > 0 { vec![item.sched.prov_num] } else { vec![] };
        if let Some(q) = self.sched_fields_apply(d, &mut item, f, &provs, overlap_ok, &others)? {
            return Ok(Some(q));
        }
        d.items[index] = item;
        self.schedule_day_save(d)?;
        self.schedule_day_load(d)?;
        Ok(None)
    }

    /// The boxes of a schedule's window.
    pub fn schedule_fields(&self, it: &DayItem) -> SchedFields {
        let blank = it.sched.start_time.is_zero() && it.sched.stop_time.is_zero();
        SchedFields { start: if blank { String::new() } else { short_tod(it.sched.start_time) }, stop: if blank { String::new() } else { short_tod(it.sched.stop_time) }, ops: it.ops.clone(), note: it.sched.note.clone() }
    }

    /// Delete the schedules chosen (all when none). Ok(Some(question)) "Delete schedules on this day for N provider(s)?"
    /// when providers are among them and `yes` isn't given.
    pub fn schedule_day_delete(&mut self, d: &mut DayEdit, indexes: &[usize], yes: bool) -> Result<Option<String>> {
        let picked: Vec<usize> = if indexes.is_empty() { (0..d.items.len()).collect() } else { indexes.to_vec() };
        if picked.is_empty() {
            return Ok(None);
        }
        let removing: Vec<DayItem> = picked.iter().filter_map(|i| d.items.get(*i).cloned()).collect();
        let mut provs: Vec<i64> = removing.iter().filter(|x| x.sched.prov_num != 0).map(|x| x.sched.prov_num).collect();
        provs.sort();
        provs.dedup();
        if !provs.is_empty() && !yes {
            return Ok(Some(format!("Delete schedules on this day for {} provider(s)?", provs.len())));
        }
        let mut keep = vec![];
        for (i, it) in d.items.iter().enumerate() {
            if !picked.contains(&i) {
                keep.push(it.clone());
            }
        }
        d.items = keep;
        let user = self.user.clone();
        let mut names: Vec<String> = removing
            .iter()
            .filter_map(|x| d.providers.iter().find(|p| p.prov_num == x.sched.prov_num && x.sched.prov_num != 0))
            .map(|p| if p.suffix.is_empty() { format!("{} {}", p.f_name, p.l_name) } else { format!("{} {}, {}", p.f_name, p.l_name, p.suffix) })
            .collect();
        names.sort();
        if !names.is_empty() {
            security_log_sched(self, &user, &format!("Schedule Removed for {} on {}", names.join(", "), crate::format::short_date_raw(d.date)))?;
        }
        let mut enames: Vec<String> = removing.iter().filter_map(|x| d.employees.iter().find(|e| e.employee_num == x.sched.employee_num && x.sched.employee_num != 0)).map(|e| e.f_name.clone()).collect();
        enames.sort();
        if !enames.is_empty() {
            security_log_sched(self, &user, &format!("Schedule Removed for {} on {}", enames.join(", "), crate::format::short_date_raw(d.date)))?;
        }
        Ok(None)
    }

    /// Schedules.SetForDay: new schedules inserted, changed ones updated (with their operatories), removed ones deleted,
    /// and a signal for the date.
    pub fn schedule_day_save(&mut self, d: &mut DayEdit) -> Result<()> {
        if d.items.iter().any(|x| x.sched.start_time > x.sched.stop_time) {
            return crate::fail("Stop time must be later than start time.");
        }
        let mut changed = false;
        let mut new_list = d.items.clone();
        new_list.sort_by_key(|x| x.sched.schedule_num);
        for it in new_list.iter_mut() {
            if it.sched.schedule_num == 0 {
                self.db.insert(&mut it.sched)?;
                for o in &it.ops {
                    let mut so = ScheduleOp { schedule_num: it.sched.schedule_num, operatory_num: *o, ..Default::default() };
                    self.db.insert(&mut so)?;
                }
                changed = true;
            } else if let Some(old) = d.old.iter().find(|x| x.sched.schedule_num == it.sched.schedule_num) {
                let mut a = it.ops.clone();
                let mut b = old.ops.clone();
                a.sort();
                b.sort();
                if self.db.update(&it.sched, &old.sched)? {
                    changed = true;
                }
                if a != b {
                    self.db.execute("DELETE FROM scheduleop WHERE ScheduleNum = ?", (it.sched.schedule_num,))?;
                    for o in &a {
                        let mut so = ScheduleOp { schedule_num: it.sched.schedule_num, operatory_num: *o, ..Default::default() };
                        self.db.insert(&mut so)?;
                    }
                    changed = true;
                }
            }
        }
        for old in &d.old {
            if !d.items.iter().any(|x| x.sched.schedule_num == old.sched.schedule_num) {
                self.db.execute("DELETE FROM schedule WHERE ScheduleNum = ?", (old.sched.schedule_num,))?;
                self.db.execute("DELETE FROM scheduleop WHERE ScheduleNum = ?", (old.sched.schedule_num,))?;
                changed = true;
            }
        }
        if changed {
            let mut sig = Signalod { i_type: InvalidType::Schedules, date_viewing: d.date, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        d.items = new_list;
        d.old = d.items.clone();
        Ok(())
    }

    /// The arrows: the day saved, then the day before or after.
    pub fn schedule_day_move(&mut self, d: &mut DayEdit, forward: bool) -> Result<()> {
        self.schedule_day_save(d)?;
        d.date += Duration::days(if forward { 1 } else { -1 });
        self.schedule_day_load(d)
    }
}

fn security_log_sched(s: &mut Session, user: &Userod, text: &str) -> Result<()> {
    crate::security_log::write(&mut s.db, user, EnumPermType::Schedules, 0, text, 0)
}

/// The calendar's view: 0 work week (Mon-Fri), 1 full week, 2 weekend.
pub type WeekMode = u8;

/// What Copy Day or Copy Week put on the clipboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchedClip {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

/// A step of Paste or Repeat that needs an answer, or what happened.
#[derive(Clone, Debug, PartialEq)]
pub enum PasteStep {
    /// A Yes/No question; call again with `answered` set to the step number given.
    Ask(String, u8),
    /// Done; the holiday notice 24.3 shows, if any.
    Done(Option<String>),
}

impl Session {
    /// The calendar cell's date, with the view's column shift (gridMain's column to a day of the week).
    pub fn sched_cell_date(start: NaiveDate, mode: WeekMode, row: usize, col: usize) -> NaiveDate {
        let c = match mode {
            0 => col + 1,
            2 if col == 1 => 6,
            _ => col,
        };
        date_cal(start, row, c)
    }

    /// The week a row stands for in the view: its first day and its last.
    fn sched_week(start: NaiveDate, mode: WeekMode, row: usize) -> (NaiveDate, NaiveDate) {
        let first = date_cal(start, row, if mode == 0 { 1 } else { 0 });
        (first, first + Duration::days(if mode == 0 { 4 } else { 6 }))
    }

    /// GetSchedulesToDelete's OR clauses; `notes` is (practice notes, clinic notes, clinic).
    fn sched_where(provs: &[i64], emps: &[i64], notes: (bool, bool, i64)) -> Option<String> {
        let ids = |l: &[i64]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut ors = vec![];
        if notes.0 {
            ors.push(format!("(SchedType={} AND ClinicNum=0)", ScheduleType::Practice.0));
        }
        if notes.1 {
            let c = if notes.2 == 0 { ">0".to_string() } else { format!("={}", notes.2) };
            ors.push(format!("(SchedType={} AND ClinicNum{c})", ScheduleType::Practice.0));
        }
        if !provs.is_empty() {
            ors.push(format!("schedule.ProvNum IN({})", ids(provs)));
        }
        if !emps.is_empty() {
            ors.push(format!("schedule.EmployeeNum IN({})", ids(emps)));
        }
        if ors.is_empty() {
            None
        } else {
            Some(format!("({})", ors.join(" OR ")))
        }
    }

    fn sched_load(&mut self, from: NaiveDate, to: NaiveDate, provs: &[i64], emps: &[i64], notes: (bool, bool, i64), holidays: bool, with_ops: bool) -> Result<Vec<DayItem>> {
        let Some(w) = Self::sched_where(provs, emps, notes) else { return Ok(vec![]) };
        let mut sql = format!("WHERE SchedDate BETWEEN '{}' AND '{}' AND {w}", from.format("%Y-%m-%d"), to.format("%Y-%m-%d"));
        if !holidays {
            sql += &format!(" AND schedule.Status!={}", SchedStatus::Holiday.0);
        }
        let mut out = vec![];
        for s in self.db.select::<Schedule>(&sql, ())? {
            let ops = if with_ops { self.db.rows("SELECT OperatoryNum FROM scheduleop WHERE ScheduleNum = ?", (s.schedule_num,))?.iter().map(|r| r[0].as_i64()).collect() } else { vec![] };
            out.push(DayItem { sched: s, ops });
        }
        Ok(out)
    }

    /// FilterScheduleList: holidays' days left alone (when asked) and the days the view doesn't show.
    fn sched_filter(list: Vec<DayItem>, mode: WeekMode, drop_holidays: bool) -> Vec<DayItem> {
        let mut list = list;
        if drop_holidays {
            let days: Vec<NaiveDate> = list.iter().filter(|x| x.sched.status == SchedStatus::Holiday).map(|x| x.sched.sched_date).collect();
            list.retain(|x| !days.contains(&x.sched.sched_date));
        }
        let weekend = |d: NaiveDate| matches!(d.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun);
        match mode {
            0 => list.retain(|x| !weekend(x.sched.sched_date)),
            2 => list.retain(|x| weekend(x.sched.sched_date)),
            _ => {}
        }
        list
    }

    /// Schedules.DeleteMany with the signals for them.
    fn sched_delete_many(&mut self, nums: &[i64]) -> Result<()> {
        if nums.is_empty() {
            return Ok(());
        }
        let ids = nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("DELETE FROM schedule WHERE ScheduleNum IN({ids})"), ())?;
        self.db.execute(&format!("DELETE FROM scheduleop WHERE ScheduleNum IN({ids})"), ())?;
        Ok(())
    }

    /// Schedules.Insert(false,true,list): those without operatories first (24.3 bulk inserts them), then the others,
    /// then their operatories in the list's order.
    fn sched_insert_many(&mut self, list: &mut [DayItem]) -> Result<()> {
        for it in list.iter_mut().filter(|x| x.ops.is_empty()) {
            it.sched.schedule_num = 0;
            self.db.insert(&mut it.sched)?;
        }
        for it in list.iter_mut().filter(|x| !x.ops.is_empty()) {
            it.sched.schedule_num = 0;
            self.db.insert(&mut it.sched)?;
        }
        for it in list.iter() {
            for o in &it.ops {
                let mut so = ScheduleOp { schedule_num: it.sched.schedule_num, operatory_num: *o, ..Default::default() };
                self.db.insert(&mut so)?;
            }
        }
        Ok(())
    }

    /// Clear Week (or Weekend): the selected people's schedules (and practice notes) of that week, holidays kept.
    /// Ok(Some(question)) first when providers are chosen.
    pub fn schedule_clear_week(&mut self, f: &ScheduleFilter, start: NaiveDate, mode: WeekMode, row: usize, yes: bool) -> Result<Option<String>> {
        let mut provs = f.providers.clone();
        provs.dedup();
        if !provs.is_empty() && !yes {
            return Ok(Some(format!("Delete schedules for {} provider(s) for the selected week?", provs.len())));
        }
        let (a, b) = Self::sched_week(start, mode, row);
        let ranges = if mode == 2 { vec![(a, a), (b, b)] } else { vec![(a, b)] };
        for (x, y) in ranges {
            let nums: Vec<i64> = self.sched_load(x, y, &f.providers, &f.employees, (f.practice_notes, f.clinic_notes, f.clinic_num), false, false)?.iter().map(|d| d.sched.schedule_num).collect();
            self.sched_delete_many(&nums)?;
        }
        Ok(None)
    }

    /// Copy Day or Copy Week: the clipboard, with the entry.
    pub fn schedule_copy(&mut self, f: &ScheduleFilter, start: NaiveDate, mode: WeekMode, row: usize, col: usize, week: bool) -> Result<(SchedClip, String)> {
        if f.providers.is_empty() && f.employees.is_empty() {
            return crate::fail("No providers or employees have been selected.");
        }
        let (clip, text) = if week {
            let first = date_cal(start, row, if mode == 0 { 1 } else { 0 });
            let end = first + Duration::days(if mode == 0 { 4 } else { 6 });
            let sep = if mode == 2 { " & " } else { " - " };
            (SchedClip { start: first, end }, format!("{}{sep}{}", crate::format::short_date_raw(first), crate::format::short_date_raw(end)))
        } else {
            let d = Self::sched_cell_date(start, mode, row, col);
            (SchedClip { start: d, end: d }, crate::format::short_date_raw(d))
        };
        let user = self.user.clone();
        security_log_sched(self, &user, &format!("{text} was copied."))?;
        Ok((clip, text))
    }

    /// GetHolidaySchedules: the practice's holidays in the range (as the view shows days), when practice notes show.
    fn sched_holidays(&mut self, from: NaiveDate, to: NaiveDate, f: &ScheduleFilter, mode: WeekMode) -> Result<Vec<NaiveDate>> {
        if !f.practice_notes {
            return Ok(vec![]);
        }
        let list = self.db.select::<Schedule>(
            "WHERE SchedDate BETWEEN ? AND ? AND Status = ? AND SchedType = ? AND ClinicNum IN (0)",
            (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string(), SchedStatus::Holiday.0, ScheduleType::Practice.0),
        )?;
        let items: Vec<DayItem> = list.into_iter().map(|s| DayItem { sched: s, ops: vec![] }).collect();
        Ok(Self::sched_filter(items, mode, false).iter().map(|x| x.sched.sched_date).collect())
    }

    /// GetOverlappingSchedProvNumsForRange.
    fn sched_overlaps(&mut self, copies: &[DayItem], from: NaiveDate, to: NaiveDate, ignore: Option<&[i64]>) -> Result<Vec<i64>> {
        if copies.is_empty() {
            return Ok(vec![]);
        }
        let mut db: Vec<DayItem> = vec![];
        for s in self.db.select::<Schedule>("WHERE SchedDate BETWEEN ? AND ? AND SchedType = ?", (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string(), ScheduleType::Provider.0))? {
            if ignore.is_some_and(|l| l.contains(&s.prov_num)) {
                continue;
            }
            let ops = self.db.rows("SELECT OperatoryNum FROM scheduleop WHERE ScheduleNum = ?", (s.schedule_num,))?.iter().map(|r| r[0].as_i64()).collect();
            db.push(DayItem { sched: s, ops });
        }
        let mut out: Vec<i64> = vec![];
        let check = |t: &DayItem, list: &[DayItem]| -> bool {
            let mut list = list.to_vec();
            list.push(t.clone());
            let hits = if t.ops.is_empty() {
                list.iter().filter(|x| x.sched.prov_num == t.sched.prov_num && x.ops.is_empty() && t.sched.start_time < x.sched.stop_time && t.sched.stop_time >= x.sched.start_time).count()
            } else {
                list.iter().filter(|x| !x.ops.is_empty() && t.sched.start_time < x.sched.stop_time && t.sched.stop_time >= x.sched.start_time && x.ops.iter().any(|o| t.ops.contains(o))).count()
            };
            hits > 1
        };
        if from == to {
            for c in copies {
                if check(c, &db) && !out.contains(&c.sched.prov_num) {
                    out.push(c.sched.prov_num);
                }
            }
        } else {
            let mut dates: Vec<NaiveDate> = db.iter().map(|x| x.sched.sched_date).collect();
            dates.dedup();
            for d in dates {
                let day: Vec<DayItem> = db.iter().filter(|x| x.sched.sched_date == d).cloned().collect();
                for c in copies.iter().filter(|c| c.sched.sched_date.weekday() == d.weekday()) {
                    if check(c, &day) && !out.contains(&c.sched.prov_num) {
                        out.push(c.sched.prov_num);
                    }
                }
            }
        }
        Ok(out)
    }

    fn overlap_question(&mut self, provs: &[i64]) -> Result<String> {
        let mut names = vec![];
        for p in provs {
            let x = self.db.select_one::<Provider>(*p)?.unwrap_or_default();
            names.push(format!("{}- {}, {}", x.abbr, x.l_name, x.f_name));
        }
        Ok(format!("Overlapping provider schedules detected, would you like to continue anyway?\r\nProviders affected:\r\n  {}", names.join("\r\n  ")))
    }

    /// Paste (repeat 1) or Repeat (`repeat` times): the clipboard's schedules onto the selected day or week, holidays
    /// skipped, with Replace (asking first) and the overlap warning. Questions come back one at a time; `answered`
    /// is the last step answered Yes (0 for none).
    #[allow(clippy::too_many_arguments)]
    pub fn schedule_paste(&mut self, clip: SchedClip, f: &ScheduleFilter, start: NaiveDate, mode: WeekMode, row: usize, col: usize, repeat: Option<i64>, replace: bool, warn_overlap: bool, answered: u8) -> Result<PasteStep> {
        let week = clip.start != clip.end;
        let count = repeat.unwrap_or(1);
        if let Some(n) = repeat {
            if n > 1250 && !week {
                return crate::fail("Please enter a number of days less than 1250.");
            }
            if n > 250 && week {
                return crate::fail("Please enter a number of weeks less than 250.");
            }
            if n <= 0 {
                return crate::fail("Please enter a repeat number greater than 0.");
            }
        }
        if chrono::Datelike::year(&clip.start) < 1880 {
            return crate::fail("Please copy a selection to the clipboard first.");
        }
        let (sel_start, sel_end) = if week { Self::sched_week(start, mode, row) } else { let d = Self::sched_cell_date(start, mode, row, col); (d, d) };
        if repeat.is_none() && sel_start == clip.start {
            return crate::fail("Not allowed to paste back onto the same date as is on the clipboard.");
        }
        let copies = Self::sched_filter(self.sched_load(clip.start, clip.end, &f.providers, &f.employees, (f.practice_notes, f.clinic_notes, f.clinic_num), true, true)?, mode, true);
        if replace && !f.providers.is_empty() {
            let mut with: Vec<i64> = copies.iter().filter(|x| x.sched.prov_num != 0).map(|x| x.sched.prov_num).collect();
            with.sort();
            with.dedup();
            if answered < 1 {
                return Ok(PasteStep::Ask(format!("Replace schedules for {} provider(s)?", with.len()), 1));
            }
            if f.providers.len() > with.len() && answered < 2 {
                return Ok(PasteStep::Ask("One or more selected providers do not have schedules for the date range copied to the Clipboard Contents. These providers will have their schedules removed wherever pasted.  Continue?".into(), 2));
            }
        }
        // Where each repeat lands (days skip what the view hides).
        let next = |d: NaiveDate| -> i64 {
            match (mode, d.weekday()) {
                (0, chrono::Weekday::Fri) => 3,
                (2, chrono::Weekday::Sun) => 6,
                _ => 1,
            }
        };
        let mut spots = vec![];
        let mut day_count = 0i64;
        for r in 0..count {
            if week {
                spots.push((sel_start + Duration::days(r * 7), sel_end + Duration::days(r * 7)));
            } else {
                spots.push((sel_start + Duration::days(day_count), sel_end + Duration::days(day_count)));
                day_count += next(sel_start + Duration::days(day_count));
            }
        }
        let provs_only: Vec<DayItem> = copies.iter().filter(|x| x.sched.sched_type == ScheduleType::Provider).cloned().collect();
        if warn_overlap && answered < 3 {
            let mut over: Vec<i64> = vec![];
            for (a, b) in &spots {
                for p in self.sched_overlaps(&provs_only, *a, *b, if replace { Some(&f.providers) } else { None })? {
                    if !over.contains(&p) {
                        over.push(p);
                    }
                }
            }
            if !over.is_empty() {
                return Ok(PasteStep::Ask(self.overlap_question(&over)?, 3));
            }
        }
        let last_end = spots.last().map_or(sel_end, |x| x.1);
        let holidays = self.sched_holidays(sel_start, last_end, f, mode)?;
        let week_delta = if week { (sel_start - clip.start).num_days() / 7 } else { 0 };
        let mut to_delete = vec![];
        let mut to_insert: Vec<DayItem> = vec![];
        // The log names the last schedule's date, even one skipped for a holiday.
        let mut last = cd_model::table::MIN_DATE;
        for (r, (a, b)) in spots.iter().enumerate() {
            if replace {
                let del = Self::sched_filter(self.sched_load(*a, *b, &f.providers, &f.employees, (f.practice_notes, f.clinic_notes, f.clinic_num), true, false)?, mode, true);
                to_delete.extend(del.iter().map(|x| x.sched.schedule_num));
            }
            for c in &copies {
                let mut n = c.clone();
                n.sched.sched_date = if week { c.sched.sched_date + Duration::days((week_delta + r as i64) * 7) } else { *a };
                last = n.sched.sched_date;
                if holidays.contains(&n.sched.sched_date) {
                    continue;
                }
                to_insert.push(n);
            }
        }
        self.sched_delete_many(&to_delete)?;
        self.sched_insert_many(&mut to_insert)?;
        let text = if week { format!("{} - {}", crate::format::short_date_raw(clip.start), crate::format::short_date_raw(clip.end)) } else { crate::format::short_date_raw(clip.start) };
        let user = self.user.clone();
        match repeat {
            None => security_log_sched(self, &user, &format!("Pasted schedule from {text} to {}", crate::format::short_date_raw(last)))?,
            Some(n) => security_log_sched(self, &user, &format!("Repeated schedule {n} time(s) from {text} to {}", crate::format::short_date_raw(last)))?,
        }
        Ok(PasteStep::Done(if holidays.is_empty() { None } else { Some(format!("{} holidays exist in the destination date range. Holidays will not be replaced and must be done manually.", holidays.len())) }))
    }
}
