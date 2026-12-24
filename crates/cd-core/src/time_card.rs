//! The time card window (FormTimeCard): an employee's clock events and time adjustments for one pay period, with
//! daily and weekly totals, the period's totals, the pay period note, and the breaks view.
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Weekday};

/// What a time card row stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeCardItem {
    Clock(i64),
    Adjust(i64),
}

#[derive(Clone, Debug)]
pub struct TimeCardRow {
    pub item: TimeCardItem,
    pub cells: Vec<String>,
    /// Cells drawn red (times changed by hand, overrides, adjustment labels).
    pub red: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct TimeCardView {
    pub employee: Employee,
    pub periods: Vec<PayPeriod>,
    pub period: usize,
    pub breaks: bool,
    pub allow_break: bool,
    pub title: String,
    /// The pay period note (a time adjustment with no hours at midnight of the first day).
    pub note: TimeAdjust,
    pub note_text: String,
    pub columns: Vec<(&'static str, f32)>,
    pub rows: Vec<TimeCardRow>,
    /// Regular, overtime, rate 2, rate 3, PTO and unpaid protected leave: hours:minutes and decimal hours.
    pub totals: Vec<(String, String)>,
    /// The week total before the first row (ClockEvents.GetWeekTotal), kept for the break timer's refills.
    week_before: Duration,
    events: Vec<ClockEvent>,
    adjusts: Vec<TimeAdjust>,
    delta: Duration,
}

/// TimeSpan.ToStringHmm: blank for zero, hours past 24 kept.
pub fn hmm(t: Duration) -> String {
    if t.is_zero() {
        return String::new();
    }
    let (sign, t) = if t < Duration::zero() { ("-", -t) } else { ("", t) };
    format!("{sign}{}:{:02}", t.num_hours(), t.num_minutes() % 60)
}

/// TimeSpan.ToStringHmmss.
pub fn hmmss(t: Duration) -> String {
    if t.is_zero() {
        return String::new();
    }
    let (sign, t) = if t < Duration::zero() { ("-", -t) } else { ("", t) };
    format!("{sign}{}:{:02}:{:02}", t.num_hours(), t.num_minutes() % 60, t.num_seconds() % 60)
}

/// TotalHours.ToString("n"): two decimals with thousands separators.
fn hours_n(t: Duration) -> String {
    let h = t.num_milliseconds() as f64 / 3_600_000.0;
    let s = format!("{:.2}", cd_db::dotnet_round(h, 2));
    let (int, frac) = s.split_once('.').unwrap_or((&s, "00"));
    let (neg, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{neg}{grouped}.{frac}")
}

/// Calendar.GetWeekOfYear with CalendarWeekRule.FirstFullWeek and the office's first day of the week.
fn week_of_year(d: NaiveDate, first: Weekday) -> u32 {
    let jan1 = NaiveDate::from_ymd_opt(d.year(), 1, 1).unwrap();
    let mut start = jan1;
    while start.weekday() != first {
        start += Duration::days(1);
    }
    if d < start {
        if d.year() <= 1 {
            return 1;
        }
        return week_of_year(NaiveDate::from_ymd_opt(d.year() - 1, 12, 31).unwrap(), first);
    }
    ((d - start).num_days() / 7 + 1) as u32
}

fn weekday_of(n: i64) -> Weekday {
    match n.rem_euclid(7) {
        0 => Weekday::Sun,
        1 => Weekday::Mon,
        2 => Weekday::Tue,
        3 => Weekday::Wed,
        4 => Weekday::Thu,
        5 => Weekday::Fri,
        _ => Weekday::Sat,
    }
}

impl Session {
    /// PayPeriods.GetForDate: the period holding the date, else the latest before it, else the earliest after.
    fn pay_period_for(periods: &[PayPeriod], d: NaiveDate) -> usize {
        if let Some(i) = periods.iter().position(|p| d >= p.date_start && d <= p.date_stop) {
            return i;
        }
        if let Some((i, _)) = periods.iter().enumerate().filter(|(_, p)| d >= p.date_start && d > p.date_stop).max_by(|a, b| a.1.date_stop.cmp(&b.1.date_stop).then(b.0.cmp(&a.0))) {
            return i;
        }
        if let Some((i, _)) = periods.iter().enumerate().filter(|(_, p)| d < p.date_start && d <= p.date_stop).min_by(|a, b| a.1.date_start.cmp(&b.1.date_start).then(a.0.cmp(&b.0))) {
            return i;
        }
        periods.len().saturating_sub(1)
    }

    /// View Time Card (or View Breaks) for an employee, on today's pay period.
    pub fn time_card_open(&mut self, employee_num: i64, breaks: bool) -> Result<TimeCardView> {
        let periods = self.db.select::<PayPeriod>("ORDER BY DateStart", ())?;
        if periods.is_empty() {
            return fail("The adminstrator needs to setup pay periods first.");
        }
        let Some(employee) = self.db.select_one::<Employee>(employee_num)? else { return fail("Employee not found.") };
        let allow_break = self.db.pref("ClockEventAllowBreak")?.as_deref() == Some("1");
        let period = Self::pay_period_for(&periods, self.today());
        let delta = self.db.now()? - chrono::Local::now().naive_local();
        let mut v = TimeCardView { employee, periods, period, breaks: breaks && allow_break, allow_break, delta, ..Default::default() };
        self.time_card_fill(&mut v)?;
        Ok(v)
    }

    /// The left and right arrows: the note is saved, then the previous or next pay period.
    pub fn time_card_move(&mut self, v: &mut TimeCardView, forward: bool) -> Result<()> {
        if (!forward && v.period == 0) || (forward && v.period + 1 >= v.periods.len()) {
            return Ok(());
        }
        self.time_card_save_note(v)?;
        if forward {
            v.period += 1;
        } else {
            v.period -= 1;
        }
        self.time_card_fill(v)
    }

    /// The Time Card and Breaks radio buttons.
    pub fn time_card_show_breaks(&mut self, v: &mut TimeCardView, breaks: bool) -> Result<()> {
        v.breaks = breaks && v.allow_break;
        self.time_card_fill_main(v, true)
    }

    /// FillUi: the title, the pay period and its note, then the grid.
    pub fn time_card_fill(&mut self, v: &mut TimeCardView) -> Result<()> {
        let secure = self.db.pref("TimecardSecurityEnabled")?.as_deref() == Some("1") && self.user.employee_num == v.employee.employee_num;
        let mut title = format!("Time Card for {} {}", v.employee.f_name, v.employee.l_name);
        if secure && self.db.pref("TimecardUsersDontEditOwnCard")?.as_deref() == Some("1") {
            title += " - You cannot modify your time card";
        } else if secure && self.db.pref("TimecardUsersCantEditPastPayPeriods")?.as_deref() == Some("1") && v.period != Self::pay_period_for(&v.periods, self.today()) {
            let cur = Self::pay_period_for(&v.periods, self.today());
            let start = v.periods.get(cur).map_or(self.today(), |p| p.date_start);
            title += &format!(" - You can only modify your time card for the pay period starting on {}.", crate::format::short_date_raw(start));
        }
        v.title = title;
        let start = v.periods[v.period].date_start;
        let midnight = start.and_hms_opt(0, 0, 0).unwrap();
        let note = self
            .db
            .select::<TimeAdjust>(
                "WHERE EmployeeNum = ? AND TimeEntry = ? AND IsAuto=0 AND RegHours='00:00:00' AND OTimeHours='00:00:00' AND PtoHours='00:00:00' LIMIT 1",
                (v.employee.employee_num, midnight.format("%Y-%m-%d %H:%M:%S").to_string()),
            )?
            .into_iter()
            .next();
        v.note = note.unwrap_or(TimeAdjust { employee_num: v.employee.employee_num, time_entry: midnight, ..Default::default() });
        v.note_text = v.note.note.clone();
        self.time_card_fill_main(v, true)
    }

    /// SaveNoteToDb: the pay period note (a row is made only when there is text).
    pub fn time_card_save_note(&mut self, v: &mut TimeCardView) -> Result<()> {
        let old = v.note.clone();
        v.note.note = v.note_text.clone();
        if v.note.time_adjust_num == 0 {
            if !v.note_text.is_empty() {
                self.db.insert(&mut v.note)?;
            }
        } else {
            self.db.update(&v.note, &old)?;
        }
        Ok(())
    }

    /// FillMain. `from_db` false refills from the rows already read (the break timer).
    pub fn time_card_fill_main(&mut self, v: &mut TimeCardView, from_db: bool) -> Result<()> {
        let emp = v.employee.employee_num;
        let p = v.periods[v.period].clone();
        let first_day = weekday_of(self.db.pref("TimeCardOvertimeFirstDayOfWeek")?.and_then(|x| x.parse().ok()).unwrap_or(0));
        let decimal = self.db.pref("TimeCardsUseDecimalInsteadOfColon")?.as_deref() == Some("1");
        let seconds = self.db.pref("TimeCardShowSeconds")?.as_deref() == Some("1");
        // ClockEvents.Format.
        let fmt = |t: Duration| -> String {
            if decimal {
                if t.is_zero() {
                    String::new()
                } else {
                    hours_n(t)
                }
            } else if seconds {
                hmmss(t)
            } else {
                hmm(t)
            }
        };
        let time = |t: NaiveDateTime| if seconds { t.format("%-I:%M:%S %p").to_string() } else { t.format("%-I:%M %p").to_string() };
        if from_db {
            v.events = self.clock_events_between(emp, p.date_start, p.date_stop, v.breaks)?;
            v.adjusts = if v.breaks {
                vec![]
            } else {
                self.db.select::<TimeAdjust>(
                    "WHERE EmployeeNum = ? AND DATE(TimeEntry) >= ? AND DATE(TimeEntry) <= ? ORDER BY TimeEntry",
                    (emp, p.date_start.format("%Y-%m-%d").to_string(), p.date_stop.format("%Y-%m-%d").to_string()),
                )?
            };
        }
        let note_num = v.note.time_adjust_num;
        v.adjusts.retain(|a| a.time_adjust_num != note_num || note_num == 0);
        // The merged list, sorted by date (ArrayList.Sort with ObjectDateComparer).
        enum It<'a> {
            C(&'a ClockEvent),
            A(&'a TimeAdjust),
        }
        let mut merged: Vec<It> = v.events.iter().map(It::C).chain(v.adjusts.iter().map(It::A)).collect();
        let when = |x: &It| match x {
            It::C(c) => c.time_displayed1,
            It::A(a) => a.time_entry,
        };
        crate::dotnet_sort::sort_by(&mut merged, |a, b| when(a).cmp(&when(b)));
        let day_of = |x: &It| when(x).date();
        let neg1 = Duration::hours(-1);
        let mut week = Duration::zero();
        if !merged.is_empty() {
            if from_db {
                week = self.clock_week_total(emp, day_of(&merged[0]), first_day)?;
                v.week_before = week;
            } else {
                week = v.week_before;
            }
        }
        let (mut day, mut period, mut ot, mut r2, mut r3, mut pto, mut upl) = (Duration::zero(), Duration::zero(), Duration::zero(), Duration::zero(), Duration::zero(), Duration::zero(), Duration::zero());
        let mut rows = vec![];
        let mut date = NaiveDate::MIN;
        let defs: std::collections::HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::TimeCardAdjTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let now = chrono::Local::now().naive_local();
        for i in 0..merged.len() {
            let prev = date;
            let mut cells: Vec<String> = vec![];
            let mut red = vec![];
            let last_of_day = i == merged.len() - 1 || day_of(&merged[i + 1]) != day_of(&merged[i]);
            let last_of_week = i == merged.len() - 1 || week_of_year(day_of(&merged[i + 1]), first_day) != week_of_year(day_of(&merged[i]), first_day);
            let item;
            match merged[i] {
                It::C(c) => {
                    item = TimeCardItem::Clock(c.clock_event_num);
                    date = c.time_displayed1.date();
                    if date == prev {
                        cells.extend([String::new(), String::new()]);
                    } else {
                        cells.push(crate::format::short_date_raw(date));
                        cells.push(date.format("%a").to_string());
                    }
                    cells.push(time(c.time_displayed1));
                    if c.time_entered1 != c.time_displayed1 {
                        red.push(cells.len() - 1);
                    }
                    let open = c.time_displayed2.year() < 1880;
                    if open {
                        cells.push(String::new());
                    } else {
                        cells.push(time(c.time_displayed2));
                        if c.time_entered2 != c.time_displayed2 {
                            red.push(cells.len() - 1);
                        }
                    }
                    if open {
                        cells.push(String::new());
                    } else {
                        let one = c.time_displayed2 - c.time_displayed1;
                        cells.push(fmt(one));
                        day += one;
                        if !v.breaks {
                            week += one;
                        }
                        period += one;
                    }
                    let adj = if c.adjust_is_overridden { c.adjust } else { c.adjust_auto };
                    day += adj;
                    week += adj;
                    period += adj;
                    cells.push(fmt(adj));
                    if c.adjust_is_overridden {
                        red.push(cells.len() - 1);
                    }
                    if c.rate2_hours != neg1 {
                        r2 += c.rate2_hours;
                        cells.push(fmt(c.rate2_hours));
                        red.push(cells.len() - 1);
                    } else {
                        r2 += c.rate2_auto;
                        cells.push(fmt(c.rate2_auto));
                    }
                    if c.rate3_hours != neg1 {
                        r3 += c.rate3_hours;
                        cells.push(fmt(c.rate3_hours));
                        red.push(cells.len() - 1);
                    } else {
                        r3 += c.rate3_auto;
                        cells.push(fmt(c.rate3_auto));
                    }
                    cells.push(String::new()); // PTO
                    let one_ot = if c.o_time_hours != neg1 { c.o_time_hours } else { c.o_time_auto };
                    ot += one_ot;
                    day -= one_ot;
                    week -= one_ot;
                    period -= one_ot;
                    cells.push(fmt(one_ot));
                    if c.o_time_hours != neg1 {
                        red.push(cells.len() - 1);
                    }
                    cells.push(String::new()); // PL
                    if last_of_day {
                        if v.breaks && open {
                            // Still on break: the time so far, counting.
                            let one = now - c.time_displayed1 + v.delta;
                            cells.push(hmmss(Duration::seconds(one.num_seconds())));
                        } else {
                            cells.push(fmt(day));
                        }
                        day = Duration::zero();
                    } else {
                        cells.push(String::new());
                    }
                    if v.breaks {
                        cells.push(String::new());
                    } else if last_of_week {
                        cells.push(fmt(week));
                        week = Duration::zero();
                    } else {
                        cells.push(String::new());
                    }
                    cells.push(c.note.clone());
                }
                It::A(a) => {
                    item = TimeCardItem::Adjust(a.time_adjust_num);
                    date = a.time_entry.date();
                    if date == prev {
                        cells.extend([String::new(), String::new()]);
                    } else {
                        cells.push(crate::format::short_date_raw(date));
                        cells.push(date.format("%a").to_string());
                    }
                    cells.push(String::new());
                    cells.push(if a.pto_def_num == 0 { "(Adjust)".into() } else { defs.get(&a.pto_def_num).cloned().unwrap_or_default() });
                    red.push(cells.len() - 1);
                    cells.push(String::new());
                    if a.is_unpaid_protected_leave {
                        cells.push(String::new());
                    } else if a.pto_def_num == 0 {
                        day += a.reg_hours;
                        week += a.reg_hours;
                        period += a.reg_hours;
                        cells.push(fmt(a.reg_hours));
                    } else {
                        pto += a.pto_hours;
                        cells.push(String::new());
                    }
                    cells.push(String::new());
                    cells.push(String::new());
                    cells.push(fmt(a.pto_hours));
                    ot += a.o_time_hours;
                    cells.push(fmt(a.o_time_hours));
                    if a.is_unpaid_protected_leave {
                        cells.push(fmt(a.reg_hours));
                        upl += a.reg_hours;
                    } else {
                        cells.push(String::new());
                    }
                    if last_of_day {
                        cells.push(fmt(day));
                        day = Duration::zero();
                    } else {
                        cells.push(String::new());
                    }
                    if v.breaks {
                        cells.push(String::new());
                    } else if last_of_week {
                        cells.push(fmt(week));
                        week = Duration::zero();
                    } else {
                        cells.push(String::new());
                    }
                    cells.push(a.note.clone());
                }
            }
            rows.push(TimeCardRow { item, cells, red });
        }
        v.rows = rows;
        let (a, b) = if v.breaks { ("Out", "In") } else { ("In", "Out") };
        v.columns = vec![("Date", 70.0), ("Day", 45.0), (a, 64.0), (b, 64.0), ("Total", 50.0), ("Adjust", 45.0), ("Rate2", 45.0), ("Rate3", 45.0), ("PTO", 45.0), ("OT", 45.0), ("PL", 45.0), ("Day", 50.0), ("Week", 50.0), ("Note", 200.0)];
        v.totals = if v.breaks { vec![] } else { [period, ot, r2, r3, pto, upl].iter().map(|t| (hmm(*t), hours_n(*t))).collect() };
        Ok(())
    }

    /// ClockEvents.Refresh: the employee's events displayed in the date range, work or breaks.
    fn clock_events_between(&mut self, emp: i64, from: NaiveDate, to: NaiveDate, breaks: bool) -> Result<Vec<ClockEvent>> {
        let status = if breaks { "ClockStatus = '2'" } else { "(ClockStatus = '0' OR ClockStatus = '1')" };
        Ok(self.db.select::<ClockEvent>(
            &format!("WHERE EmployeeNum = ? AND TimeDisplayed1 >= ? AND TimeDisplayed1 < ? AND {status} ORDER BY TimeDisplayed1"),
            (emp, from.format("%Y-%m-%d").to_string(), (to + Duration::days(1)).format("%Y-%m-%d").to_string()),
        )?)
    }

    /// ClockEvents.GetWeekTotal: the week's hours before the date (from the office's first day of the week).
    fn clock_week_total(&mut self, emp: i64, date: NaiveDate, first: Weekday) -> Result<Duration> {
        let mut t = Duration::zero();
        if date.weekday() == first {
            return Ok(t);
        }
        let mut start = date;
        for i in 1..7 {
            if (date - Duration::days(i)).weekday() == first {
                start = date - Duration::days(i);
                break;
            }
        }
        let neg1 = Duration::hours(-1);
        for c in self.clock_events_between(emp, start, date - Duration::days(1), false)? {
            if c.time_displayed2 < c.time_displayed1 {
                continue;
            }
            t += c.time_displayed2 - c.time_displayed1;
            t += if c.adjust_is_overridden { c.adjust } else { c.adjust_auto };
            t -= if c.o_time_hours != neg1 { c.o_time_hours } else { c.o_time_auto };
        }
        for a in self.db.select::<TimeAdjust>(
            "WHERE EmployeeNum = ? AND DATE(TimeEntry) >= ? AND DATE(TimeEntry) <= ? ORDER BY TimeEntry",
            (emp, start.format("%Y-%m-%d").to_string(), (date - Duration::days(1)).format("%Y-%m-%d").to_string()),
        )? {
            if a.is_unpaid_protected_leave {
                continue;
            }
            t += a.reg_hours;
        }
        Ok(t)
    }
}
