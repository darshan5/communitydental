//! The Manage module's time clock: the employee list with each one's clock status, the clock-out statuses, and
//! Clock In and Clock Out For (ClockEvents.ClockIn and ClockOut, and the buttons' state from SelectEmpI).
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDateTime;

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for the time clock."))
}

/// What the buttons allow for the employee selected (SelectEmpI).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClockButtons {
    pub clock_in: bool,
    pub clock_out: bool,
    pub time_card: bool,
    pub breaks: bool,
    /// The status list can be changed (only while clocked in).
    pub status_enabled: bool,
    /// The status shown selected, as an index into `clock_statuses`.
    pub status: Option<usize>,
}

impl Session {
    fn clock_checks(&mut self) -> Result<()> {
        if self.db.pref("DockPhonePanelShow")?.as_deref() == Some("1") {
            return not_built("The time clock with the phone panel");
        }
        if self.db.pref("ChildDaycare")?.as_deref() == Some("1") {
            return not_built("The time clock with child daycare");
        }
        if self.db.pref("EasyNoClinics")?.as_deref() == Some("0") {
            return not_built("The time clock with clinics");
        }
        Ok(())
    }

    /// FillEmps: the employees not hidden (by first then last name), with their names and clock status cells; a first
    /// name typed filters them.
    pub fn clock_employees(&mut self, filter: &str) -> Result<Vec<(Employee, [String; 2])>> {
        let allow_break = self.db.pref("ClockEventAllowBreak")?.as_deref() == Some("1");
        let f = filter.to_lowercase();
        Ok(self
            .db
            .select::<Employee>("WHERE IsHidden = 0 ORDER BY IsHidden,FName,LName", ())?
            .into_iter()
            .filter(|e| f.is_empty() || e.f_name.to_lowercase().starts_with(&f))
            .map(|e| {
                // ConvertClockStatus: with breaks off, Lunch shows as Break.
                let status = if !allow_break && e.clock_status == "Lunch" { "Break".to_string() } else { e.clock_status.clone() };
                let name = format!("{} {} {}", e.f_name, e.middle_i, e.l_name);
                (e, [name, status])
            })
            .collect())
    }

    /// The clock-out statuses listed (with breaks off, Break is left out and Lunch reads "Break").
    pub fn clock_statuses(&mut self) -> Result<Vec<(TimeClockStatus, String)>> {
        let allow_break = self.db.pref("ClockEventAllowBreak")?.as_deref() == Some("1");
        let mut out = vec![];
        for s in [TimeClockStatus::Home, TimeClockStatus::Lunch, TimeClockStatus::Break] {
            let mut d = s.name().to_string();
            if !allow_break {
                if s == TimeClockStatus::Break {
                    continue;
                }
                if s == TimeClockStatus::Lunch {
                    d = "Break".into();
                }
            }
            out.push((s, d));
        }
        Ok(out)
    }

    /// ClockEvents.GetLastEvent: the latest event, or the latest that isn't a finished break.
    pub fn clock_last_event(&mut self, employee_num: i64) -> Result<Option<ClockEvent>> {
        if employee_num == 0 {
            return Ok(None);
        }
        let last = self.db.select::<ClockEvent>("WHERE EmployeeNum = ? ORDER BY TimeDisplayed1 DESC LIMIT 1", (employee_num,))?.into_iter().next();
        match last {
            Some(e) if e.clock_status == TimeClockStatus::Break && chrono::Datelike::year(&e.time_displayed2) > 1880 => {
                Ok(self.db.select::<ClockEvent>("WHERE EmployeeNum = ? AND ClockStatus != 2 ORDER BY TimeDisplayed1 DESC LIMIT 1", (employee_num,))?.into_iter().next())
            }
            other => Ok(other),
        }
    }

    /// May the user pick this employee (TimecardSecurityEnabled limits users to their own employee)?
    pub fn clock_may_select(&mut self, employee_num: i64) -> Result<bool> {
        if self.db.pref("TimecardSecurityEnabled")?.as_deref() != Some("1") {
            return Ok(true);
        }
        Ok(self.user.employee_num == employee_num || self.has_permission(EnumPermType::TimecardsEditAll)?)
    }

    /// SelectEmpI: the buttons for an employee by their last clock event.
    pub fn clock_buttons(&mut self, employee_num: i64) -> Result<ClockButtons> {
        let statuses = self.clock_statuses()?;
        let idx = |s: TimeClockStatus| statuses.iter().position(|x| x.0 == s);
        let allow_break = self.db.pref("ClockEventAllowBreak")?.as_deref() == Some("1");
        let base = ClockButtons { time_card: true, breaks: true, ..Default::default() };
        let Some(e) = self.clock_last_event(employee_num)? else {
            return Ok(ClockButtons { clock_in: true, status: idx(TimeClockStatus::Home), ..base });
        };
        if e.clock_status == TimeClockStatus::Break {
            let s = if allow_break { idx(TimeClockStatus::Break) } else { idx(TimeClockStatus::Lunch) };
            return Ok(ClockButtons { clock_in: true, status: s, ..base });
        }
        if chrono::Datelike::year(&e.time_displayed2) < 1880 {
            return Ok(ClockButtons { clock_out: true, status_enabled: true, status: None, ..base });
        }
        // Clocked out for home or lunch: 24.3 selects the list row by the status number.
        Ok(ClockButtons { clock_in: true, status: Some(e.clock_status.0 as usize).filter(|i| *i < statuses.len()), ..base })
    }

    fn clock_now(&mut self) -> Result<NaiveDateTime> {
        if self.db.pref("LocalTimeOverridesServerTime")?.as_deref() == Some("1") {
            Ok(chrono::Local::now().naive_local().with_nanosecond_zero())
        } else {
            Ok(self.db.now()?)
        }
    }

    /// Clock In (butClockIn_Click and ClockEvents.ClockIn): a new event, or the end of a break; the employee shows
    /// "Working"; the entry. Ok(Some(message)) when no pay period covers today (24.3's notice after clocking in).
    pub fn clock_in(&mut self, employee_num: i64) -> Result<Option<String>> {
        self.clock_checks()?;
        self.clock_in_event(employee_num, false)?;
        std::thread::sleep(std::time::Duration::from_secs(1));
        if let Some(emp) = self.db.select_one::<Employee>(employee_num)? {
            let mut n = emp.clone();
            n.clock_status = "Working".into();
            self.db.update(&n, &emp)?;
        }
        let today = self.today().format("%Y-%m-%d").to_string();
        let covered = self.db.rows("SELECT COUNT(*) FROM payperiod WHERE DateStart <= ? AND DateStop >= ?", (today.clone(), today))?.first().is_some_and(|r| r[0].as_i64() > 0);
        Ok(if covered { None } else { Some("No dates exist for this pay period.  Time clock events will not display until pay periods have been created for this date range".into()) })
    }

    fn clock_in_event(&mut self, employee_num: i64, at_home: bool) -> Result<()> {
        // TimeCardRules: the earliest clock-in time for everyone or this employee.
        let min = self
            .db
            .select::<TimeCardRule>("WHERE EmployeeNum IN (0, ?)", (employee_num,))?
            .into_iter()
            .map(|r| r.min_clock_in_time)
            .filter(|t| !t.is_zero())
            .min();
        if let Some(min) = min {
            let now = chrono::Local::now().naive_local();
            let since_midnight = now - now.date().and_hms_opt(0, 0, 0).unwrap();
            if since_midnight < min {
                // TimeSpan.ToStringHmm: hours and minutes.
                return fail(format!("Error. Cannot clock in until: {}:{:02}", min.num_hours(), min.num_minutes() % 60));
            }
        }
        let local = self.db.pref("LocalTimeOverridesServerTime")?.as_deref() == Some("1");
        let ev = match self.clock_last_event(employee_num)? {
            None => {
                let mut e = ClockEvent { employee_num, clock_status: TimeClockStatus::Home, is_working_home: at_home, ..Default::default() };
                self.clock_insert(&mut e, local)?;
                e
            }
            Some(mut e) if e.clock_status == TimeClockStatus::Break => {
                let old = e.clone();
                e.time_entered2 = self.clock_now()?;
                e.time_displayed2 = e.time_entered2;
                self.db.update(&e, &old)?;
                if e.is_working_home != at_home {
                    return not_built("Coming back from a break at a different location");
                }
                e
            }
            Some(e) => {
                if chrono::Datelike::year(&e.time_displayed2) < 1880 {
                    return fail("Error.  Already clocked in.");
                }
                let mut n = ClockEvent { employee_num, clock_status: e.clock_status, is_working_home: at_home, ..Default::default() };
                self.clock_insert(&mut n, local)?;
                n
            }
        };
        let emp = self.db.select_one::<Employee>(employee_num)?.unwrap_or_default();
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::UserLogOnOff, 0, &format!("{} {} clocked in from {}.", emp.f_name, emp.l_name, ev.clock_status.name()), 0)
    }

    /// ClockEvents.Insert: the entered and displayed times are the server's (NOW() on insert), or this computer's.
    fn clock_insert(&mut self, e: &mut ClockEvent, local: bool) -> Result<()> {
        // A new ClockEvent's overtime and rate hours are -1 hour: not overridden.
        e.o_time_hours = chrono::TimeDelta::hours(-1);
        e.rate2_hours = chrono::TimeDelta::hours(-1);
        e.rate3_hours = chrono::TimeDelta::hours(-1);
        self.db.insert(e)?;
        if local {
            let now = chrono::Local::now().naive_local().format("%Y-%m-%d %H:%M:%S").to_string();
            self.db.execute("UPDATE clockevent SET TimeEntered1 = ?, TimeDisplayed1 = ? WHERE ClockEventNum = ?", (now.clone(), now, e.clock_event_num))?;
        }
        Ok(())
    }

    /// Clock Out For (butClockOut_Click and ClockEvents.ClockOut) with the status picked: a break starts a break
    /// event; home or lunch finishes the open event. The employee shows the status.
    pub fn clock_out(&mut self, employee_num: i64, status: Option<TimeClockStatus>) -> Result<()> {
        self.clock_checks()?;
        let Some(status) = status else { return fail("Please select a status first.") };
        let Some(mut e) = self.clock_last_event(employee_num)? else { return fail("Error.  New employee never clocked in.") };
        if e.clock_status == TimeClockStatus::Break {
            return fail("Error.  Already clocked out for break.");
        }
        if chrono::Datelike::year(&e.time_displayed2) > 1880 {
            return fail("Error.  Already clocked out.");
        }
        let local = self.db.pref("LocalTimeOverridesServerTime")?.as_deref() == Some("1");
        if status == TimeClockStatus::Break {
            let mut n = ClockEvent { employee_num, clock_status: TimeClockStatus::Break, clinic_num: e.clinic_num, is_working_home: e.is_working_home, ..Default::default() };
            self.clock_insert(&mut n, local)?;
            e = n;
        } else {
            let old = e.clone();
            e.time_entered2 = self.clock_now()?;
            e.time_displayed2 = e.time_entered2;
            e.clock_status = status;
            self.db.update(&e, &old)?;
        }
        let emp = self.db.select_one::<Employee>(employee_num)?.unwrap_or_default();
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::UserLogOnOff, 0, &format!("{} {} clocked out for {}.", emp.f_name, emp.l_name, e.clock_status.name()), 0)?;
        std::thread::sleep(std::time::Duration::from_secs(1));
        let mut n = emp.clone();
        n.clock_status = status.name().to_string();
        self.db.update(&n, &emp)?;
        Ok(())
    }

    /// The clock shown ("Server Time" or "Local Time") and its offset from this computer's.
    pub fn clock_label(&mut self) -> Result<(&'static str, chrono::Duration)> {
        if self.db.pref("LocalTimeOverridesServerTime")?.as_deref() == Some("1") {
            return Ok(("Local Time", chrono::Duration::zero()));
        }
        let server = self.db.now()?;
        Ok(("Server Time", server - chrono::Local::now().naive_local()))
    }
}

trait NoNanos {
    fn with_nanosecond_zero(self) -> Self;
}
impl NoNanos for NaiveDateTime {
    fn with_nanosecond_zero(self) -> Self {
        chrono::Timelike::with_nanosecond(&self, 0).unwrap_or(self)
    }
}
