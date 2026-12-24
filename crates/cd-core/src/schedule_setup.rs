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
}

/// What the window may do: edit (Schedules permission, Setup mode) or only view.
#[derive(Clone, Debug, Default)]
pub struct ScheduleWindow {
    pub setup: bool,
    /// Providers and employees offered (the first of each is "none").
    pub providers: Vec<(i64, String)>,
    pub employees: Vec<(i64, String)>,
    pub filter: ScheduleFilter,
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
        if self.db.pref("EasyNoClinics")?.as_deref() == Some("0") {
            return crate::fail("Schedules with clinics are not built yet in this program.");
        }
        let mut employees = vec![(0, "none".to_string())];
        employees.extend(self.db.select::<Employee>("WHERE IsHidden = 0 ORDER BY FName,LName", ())?.into_iter().map(|e| (e.employee_num, e.f_name)));
        let mut providers = vec![(0, "none".to_string())];
        providers.extend(self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|p| (p.prov_num, p.abbr)));
        let mut f = ScheduleFilter { from: crate::format::short_date_raw(from), to: crate::format::short_date_raw(to), practice_notes: true, ..Default::default() };
        if !employees_picked.is_empty() {
            f.employees = employees_picked.to_vec();
            let users = self.db.select::<Userod>("", ())?;
            f.providers = users.iter().filter(|u| employees_picked.contains(&u.employee_num) && u.prov_num != 0).map(|u| u.prov_num).collect();
        } else if self.db.pref("ScheduleProvEmpSelectAll")?.as_deref() == Some("1") {
            f.employees = employees.iter().skip(1).map(|x| x.0).collect();
            f.providers = providers.iter().skip(1).map(|x| x.0).collect();
        }
        Ok(ScheduleWindow { setup, providers, employees, filter: f })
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
        if f.providers.is_empty() && f.employees.is_empty() && !f.practice_notes {
            return Ok((start, table));
        }
        let (s, e) = (start.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string());
        let core = format!(
            "SELECT Abbr,employee.FName,Note,SchedDate,SchedType,Status,StartTime,StopTime,schedule.ClinicNum,provider.ItemOrder FROM schedule \
             LEFT JOIN provider ON schedule.ProvNum=provider.ProvNum LEFT JOIN employee ON schedule.EmployeeNum=employee.EmployeeNum \
             WHERE SchedDate BETWEEN '{s}' AND '{e}' "
        );
        let dynamic = format!(
            "SELECT Abbr,employee.FName,Note,SchedDate,SchedType,Status,StartTime,StopTime,schedule.ClinicNum,provider.ItemOrder FROM schedule \
             LEFT JOIN provider ON schedule.ProvNum=provider.ProvNum \
             LEFT JOIN operatory ON operatory.ProvDentist=provider.ProvNum OR operatory.ProvHygienist=provider.ProvNum \
             LEFT JOIN employee ON schedule.EmployeeNum=employee.EmployeeNum LEFT JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum \
             WHERE SchedDate BETWEEN '{s}' AND '{e}' AND scheduleop.ScheduleNum IS NULL "
        );
        let mut filters = vec![];
        if f.practice_notes {
            filters.push(format!("AND (SchedType={} AND schedule.ClinicNum=0)", ScheduleType::Practice.0));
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
            if same {
                if note_or_holiday {
                    if raw[i - 1][5].as_i64() != status {
                        *cell += "\r\n";
                        *cell += if status == 2 { "Holiday" } else { "Note" };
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
