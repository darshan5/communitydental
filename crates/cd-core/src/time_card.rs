//! The time card window (FormTimeCard): an employee's clock events and time adjustments for one pay period, with
//! daily and weekly totals, the period's totals, the pay period note, and the breaks view.
use crate::{fail, security_log, Result, Session};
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

/// FormClockEventEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct ClockEventFields {
    pub displayed1: String,
    pub displayed2: String,
    pub entered2: String,
    pub status: usize,
    pub adjust: String,
    pub overtime: String,
    pub rate2: String,
    pub rate3: String,
    pub note: String,
}

/// The clock event window: the event as typed so far (the auto boxes follow it), the statuses offered, and what
/// the user may do.
#[derive(Clone, Debug, Default)]
pub struct ClockEventView {
    pub event: ClockEvent,
    pub statuses: Vec<(TimeClockStatus, String)>,
    pub can_delete: bool,
    pub can_change_status: bool,
    /// The read-only boxes: entered 1, clocked, adjust auto, overtime auto, regular, total, rate 1, 2 and 3 auto.
    pub autos: ClockEventAutos,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClockEventAutos {
    pub entered1: String,
    pub clocked: String,
    pub adjust_auto: String,
    pub overtime_auto: String,
    pub regular: String,
    pub total: String,
    pub rate1: String,
    pub rate2_auto: String,
    pub rate3_auto: String,
}

/// FormTimeAdjustEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct TimeAdjustFields {
    pub time_entry: String,
    pub hours: String,
    pub overtime: bool,
    pub auto: bool,
    pub unpaid_leave: bool,
    /// 0 for None.
    pub pto_def: i64,
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct TimeAdjustView {
    pub adjust: TimeAdjust,
    pub old: TimeAdjust,
    pub is_new: bool,
    pub user: String,
    /// PTO types: (def, name shown).
    pub pto_types: Vec<(i64, String)>,
}

/// ClockEvents.ParseHours: h, h:mm or h:mm:ss, with a leading minus.
pub fn parse_hours(text: &str) -> Option<Duration> {
    let neg = text.starts_with('-');
    let parts: Vec<&str> = text.trim_start_matches('-').split(':').collect();
    if parts.len() > 3 || parts.iter().any(|x| x.is_empty()) {
        return None;
    }
    let mut t = Duration::milliseconds((parts[0].parse::<f64>().ok()? * 3_600_000.0).round() as i64);
    if parts.len() >= 2 {
        t += Duration::minutes(parts[1].parse::<i64>().ok()?);
    }
    if parts.len() == 3 {
        t += Duration::milliseconds((parts[2].parse::<f64>().ok()? * 1000.0).round() as i64);
    }
    Some(if neg { -t } else { t })
}

/// TimeSpan.FromHours(Double.Parse(text)), or TimeSpan.Parse when it has a colon (the overtime and adjust boxes).
fn hours_or_span(text: &str) -> Option<Duration> {
    if text.contains(':') {
        // TimeSpan.Parse: [-]h:mm[:ss].
        let neg = text.trim().starts_with('-');
        let parts: Vec<&str> = text.trim().trim_start_matches('-').split(':').collect();
        if parts.len() < 2 || parts.len() > 3 {
            return None;
        }
        let h: i64 = parts[0].parse().ok()?;
        let m: i64 = parts[1].parse().ok()?;
        let s: i64 = parts.get(2).map_or(Some(0), |x| x.parse().ok())?;
        if m > 59 || s > 59 {
            return None;
        }
        let t = Duration::hours(h) + Duration::minutes(m) + Duration::seconds(s);
        return Some(if neg { -t } else { t });
    }
    let h: f64 = text.trim().parse().ok()?;
    Some(Duration::milliseconds((h * 3_600_000.0).round() as i64))
}

impl Session {
    fn time_format(&mut self) -> Result<impl Fn(Duration) -> String> {
        let decimal = self.db.pref("TimeCardsUseDecimalInsteadOfColon")?.as_deref() == Some("1");
        let seconds = self.db.pref("TimeCardShowSeconds")?.as_deref() == Some("1");
        Ok(move |t: Duration| -> String {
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
        })
    }

    /// The time card's double-click on a row: its own window, if the user may change this time card.
    pub fn time_card_may_edit(&mut self, v: &TimeCardView) -> Result<()> {
        let secure = self.db.pref("TimecardSecurityEnabled")?.as_deref() == Some("1") && self.user.employee_num == v.employee.employee_num;
        if secure && self.db.pref("TimecardUsersDontEditOwnCard")?.as_deref() == Some("1") {
            return fail("You do not have permission to modify your time card.");
        }
        if secure && self.db.pref("TimecardUsersCantEditPastPayPeriods")?.as_deref() == Some("1") && v.period != Self::pay_period_for(&v.periods, self.today()) {
            return fail("You do not have permission to modify your past pay periods.");
        }
        if self.user.employee_num != v.employee.employee_num {
            self.require(EnumPermType::TimecardsEditAll)?;
        }
        Ok(())
    }

    /// FormClockEventEdit's load.
    pub fn clock_event_open(&mut self, clock_event_num: i64) -> Result<(ClockEventView, ClockEventFields)> {
        let Some(e) = self.db.select_one::<ClockEvent>(clock_event_num)? else { return fail("Clock event not found.") };
        let fmt = self.time_format()?;
        let can_delete = self.require_dated(EnumPermType::TimecardDeleteEntry, e.time_entered1.date(), 0, -1.0).is_ok();
        let can_change_status = self.has_permission(EnumPermType::TimecardsEditAll)?;
        let statuses = self.clock_statuses()?;
        let neg1 = Duration::hours(-1);
        let over = |t: Duration| if t == neg1 { String::new() } else if t.is_zero() { "0".into() } else { fmt(t) };
        let f = ClockEventFields {
            displayed1: crate::format::date_time(e.time_displayed1),
            displayed2: if e.time_displayed2.year() > 1880 { crate::format::date_time(e.time_displayed2) } else { String::new() },
            entered2: if e.time_entered2.year() > 1880 { crate::format::date_time(e.time_entered2) } else { String::new() },
            status: statuses.iter().position(|x| x.0 == e.clock_status).unwrap_or(0),
            adjust: if e.adjust_is_overridden { if e.adjust.is_zero() { "0".into() } else { fmt(e.adjust) } } else { String::new() },
            overtime: over(e.o_time_hours),
            rate2: over(e.rate2_hours),
            rate3: over(e.rate3_hours),
            note: e.note.clone(),
        };
        let mut v = ClockEventView { event: e, statuses, can_delete, can_change_status, ..Default::default() };
        v.autos = self.clock_event_autos(&v.event, true)?;
        Ok((v, f))
    }

    /// FillInitialControlsHelper (initial: rate 1 leaves rate 3 out, as 24.3's first fill does) and
    /// FillAutoControlsHelper.
    fn clock_event_autos(&mut self, e: &ClockEvent, initial: bool) -> Result<ClockEventAutos> {
        let fmt = self.time_format()?;
        let neg1 = Duration::hours(-1);
        let mut a = ClockEventAutos { entered1: crate::format::date_time(e.time_entered1), adjust_auto: fmt(e.adjust_auto), overtime_auto: fmt(e.o_time_auto), rate2_auto: fmt(e.rate2_auto), rate3_auto: fmt(e.rate3_auto), ..Default::default() };
        let mut clocked = Duration::zero();
        if e.time_displayed2.year() > 1880 {
            clocked = e.time_displayed2 - e.time_displayed1;
            a.clocked = fmt(clocked);
        }
        if clocked > Duration::zero() {
            let adj = if e.adjust_is_overridden { e.adjust } else { e.adjust_auto };
            let ot = if e.o_time_hours == neg1 { e.o_time_auto } else { e.o_time_hours };
            a.regular = fmt(clocked + adj - ot);
            let total = clocked + adj;
            let r2 = if e.rate2_hours == neg1 { e.rate2_auto } else { e.rate2_hours };
            let r3 = if e.rate3_hours == neg1 { e.rate3_auto } else { e.rate3_hours };
            a.total = fmt(total);
            a.rate1 = fmt(if initial { total - r2 } else { total - r2 - r3 });
        }
        Ok(a)
    }

    /// A box changed (the TextChanged handlers): the event follows what was typed and the auto boxes are figured again
    /// (cleared while a time can't be read).
    pub fn clock_event_typed(&mut self, v: &mut ClockEventView, f: &mut ClockEventFields) -> Result<()> {
        let e = &mut v.event;
        let neg1 = Duration::hours(-1);
        let (Some(d1), d2) = (crate::format::parse_date_time(&f.displayed1), crate::format::parse_date_time(&f.displayed2)) else {
            v.autos = ClockEventAutos { clocked: String::new(), total: String::new(), regular: String::new(), rate1: String::new(), ..v.autos.clone() };
            return Ok(());
        };
        e.time_displayed1 = d1;
        match d2 {
            Some(d) => e.time_displayed2 = d,
            None if f.displayed2.trim().is_empty() => {}
            None => {
                v.autos = ClockEventAutos { clocked: String::new(), total: String::new(), regular: String::new(), rate1: String::new(), ..v.autos.clone() };
                return Ok(());
            }
        }
        if f.adjust.is_empty() {
            e.adjust_is_overridden = false;
            e.adjust = Duration::zero();
        } else {
            e.adjust_is_overridden = true;
            if let Ok(h) = f.adjust.trim().parse::<f64>() {
                e.adjust = Duration::milliseconds((h * 3_600_000.0).round() as i64);
            }
        }
        if f.overtime.is_empty() {
            e.o_time_hours = neg1;
        } else if let Ok(h) = f.overtime.trim().parse::<f64>() {
            e.o_time_hours = Duration::milliseconds((h * 3_600_000.0).round() as i64);
        }
        let parse_rate = |t: &str| if t.contains(':') { parse_hours(t) } else { t.trim().parse::<f64>().ok().map(|h| Duration::milliseconds((h * 3_600_000.0).round() as i64)) };
        if f.rate2.is_empty() {
            e.rate2_hours = neg1;
        } else if let Some(r) = parse_rate(&f.rate2) {
            e.rate2_hours = r;
        }
        if f.rate3.is_empty() {
            e.rate3_hours = neg1;
        } else if let Some(r) = parse_rate(&f.rate3) {
            e.rate3_hours = r;
        }
        let ev = e.clone();
        v.autos = self.clock_event_autos(&ev, false)?;
        if f.displayed2.trim().is_empty() {
            v.autos.clocked.clear();
            v.autos.total.clear();
            v.autos.regular.clear();
            v.autos.rate1.clear();
        }
        Ok(())
    }

    /// Rate 2 typed: a nonzero rate 2 sets rate 3 to 0, and the other way round.
    pub fn clock_event_rate_typed(&mut self, v: &mut ClockEventView, f: &mut ClockEventFields, rate2: bool) -> Result<()> {
        let parse_rate = |t: &str| if t.contains(':') { parse_hours(t) } else { t.trim().parse::<f64>().ok().map(|h| Duration::milliseconds((h * 3_600_000.0).round() as i64)) };
        let (this, other) = if rate2 { (&f.rate2, &mut f.rate3) } else { (&f.rate3, &mut f.rate2) };
        if !this.is_empty() {
            if let Some(r) = parse_rate(this) {
                if !r.is_zero() {
                    *other = "0".into();
                }
            }
        }
        self.clock_event_typed(v, f)
    }

    /// Now (first box): this computer's time.
    pub fn clock_event_now1(&mut self, v: &mut ClockEventView, f: &mut ClockEventFields) -> Result<()> {
        f.displayed1 = crate::format::date_time(chrono::Local::now().naive_local());
        self.clock_event_typed(v, f)
    }

    /// Now (second box): this computer's time, and the entered time from the server if blank.
    pub fn clock_event_now2(&mut self, v: &mut ClockEventView, f: &mut ClockEventFields) -> Result<()> {
        f.displayed2 = crate::format::date_time(chrono::Local::now().naive_local());
        if f.entered2.is_empty() {
            let now = self.db.now()?;
            f.entered2 = crate::format::date_time(now);
            v.event.time_entered2 = now;
        }
        self.clock_event_typed(v, f)
    }

    /// Clear: the second time taken away.
    pub fn clock_event_clear(&mut self, v: &mut ClockEventView, f: &mut ClockEventFields) -> Result<()> {
        f.displayed2.clear();
        f.entered2.clear();
        v.event.time_entered2 = cd_model::table::MIN_DATETIME;
        v.event.time_displayed2 = cd_model::table::MIN_DATETIME;
        self.clock_event_typed(v, f)
    }

    /// Save (butSave_Click): 24.3's checks, then the event and the employee's clock status.
    pub fn clock_event_save(&mut self, v: &mut ClockEventView, f: &ClockEventFields) -> Result<()> {
        let brk = v.event.clock_status == TimeClockStatus::Break;
        let (first, second) = if brk { ("clock-out", "clock-in") } else { ("clock-in", "clock-out") };
        let cap = |s: &str| format!("{}{}", s[..1].to_uppercase(), &s[1..]);
        let Some(d1) = crate::format::parse_date_time(&f.displayed1) else { return fail(format!("Please enter a valid {first} date and time.")) };
        let today = self.today();
        if d1.date() > today {
            return fail(format!("{} date cannot be a future date.", cap(first)));
        }
        let mut d2 = cd_model::table::MIN_DATETIME;
        if !f.displayed2.is_empty() {
            match crate::format::parse_date_time(&f.displayed2) {
                Some(d) => d2 = d,
                None => return fail(format!("Please enter a valid {second} date and time.")),
            }
        }
        if d2.date() > today {
            return fail(format!("{} date cannot be a future date.", cap(second)));
        }
        if !f.displayed2.is_empty() && d1 > d2 {
            return fail(if brk { "Break end time cannot be earlier than break start time." } else { "Clock out time cannot be earlier than clock in time." });
        }
        if f.displayed2.is_empty() && !f.entered2.is_empty() {
            return fail("A date and time must be entered in the second box, or use the Clear button.");
        }
        let emp = v.event.employee_num;
        if self.cannot_edit_pay_period_of(d1.date(), emp)? {
            let group = if brk { "Clock Out Date and Time" } else { "Clock In Date and Time" };
            return fail(format!("You only have permission to edit your time card for the current pay period. The {group} you have entered does not fall within the current pay period."));
        }
        let mut ot = Duration::zero();
        let mut adj = Duration::zero();
        if !brk {
            if !f.overtime.is_empty() {
                ot = hours_or_span(&f.overtime).ok_or_else(|| crate::Error("Please enter a valid overtime amount.".into()))?;
                if ot < Duration::zero() {
                    return fail("Overtime must be positive.");
                }
            }
            if !f.adjust.is_empty() {
                adj = hours_or_span(&f.adjust).ok_or_else(|| crate::Error("Please enter a valid adjustment amount.".into()))?;
            }
            if v.autos.regular.is_empty() {
                if f.entered2.is_empty() {
                    if !f.adjust.trim().is_empty() || !f.overtime.trim().is_empty() {
                        return fail("Cannot enter overtime or adjustments while clocked in.");
                    }
                } else {
                    return fail("Overtime and adjustments cannot exceed the total time.");
                }
            }
        }
        let old = self.db.select_one::<ClockEvent>(v.event.clock_event_num)?.unwrap_or_default();
        let e = &mut v.event;
        if !f.displayed2.is_empty() && f.entered2.is_empty() {
            e.time_entered2 = self.db.now()?;
        }
        e.time_displayed1 = d1;
        e.time_displayed2 = d2;
        e.clock_status = v.statuses.get(f.status).map_or(e.clock_status, |x| x.0);
        if f.adjust.is_empty() {
            e.adjust_is_overridden = false;
            e.adjust = Duration::zero();
        } else {
            e.adjust_is_overridden = true;
            e.adjust = adj;
        }
        e.o_time_hours = if f.overtime.is_empty() { Duration::hours(-1) } else { ot };
        if f.rate2.is_empty() {
            e.rate2_hours = Duration::hours(-1);
        }
        if f.rate3.is_empty() {
            e.rate3_hours = Duration::hours(-1);
        }
        e.note = f.note.clone();
        let ev = e.clone();
        self.db.update(&ev, &old)?;
        self.employee_update_clock_status(emp)
    }

    /// Delete after "Delete this clock event?" (OK).
    pub fn clock_event_delete(&mut self, v: &ClockEventView) -> Result<()> {
        self.db.execute("DELETE FROM clockevent WHERE ClockEventNum = ?", (v.event.clock_event_num,))?;
        self.employee_update_clock_status(v.event.employee_num)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::TimecardDeleteEntry, 0, &format!("Original entry: {}", crate::format::date_time(v.event.time_entered1)), 0)
    }

    /// PayPeriods.CannotEditPayPeriodOfDate.
    fn cannot_edit_pay_period_of(&mut self, d: NaiveDate, emp: i64) -> Result<bool> {
        if self.user.employee_num != emp || self.db.pref("TimecardSecurityEnabled")?.as_deref() != Some("1") || self.db.pref("TimecardUsersCantEditPastPayPeriods")?.as_deref() != Some("1") {
            return Ok(false);
        }
        let periods = self.db.select::<PayPeriod>("ORDER BY DateStart", ())?;
        let has = periods.iter().any(|p| d >= p.date_start && d <= p.date_stop);
        Ok(!has || Self::pay_period_for(&periods, d) != Self::pay_period_for(&periods, self.today()))
    }

    /// Employees.UpdateClockStatus: the status from the employee's latest event up to today.
    pub fn employee_update_clock_status(&mut self, emp: i64) -> Result<()> {
        let e = self
            .db
            .select::<ClockEvent>(
                "WHERE TimeDisplayed2<=DATE_ADD(DATE_ADD(CURDATE(),INTERVAL 1 DAY),INTERVAL -1 SECOND) AND TimeDisplayed1<=NOW() AND EmployeeNum = ? ORDER BY IF(YEAR(TimeDisplayed2) < 1880,TimeDisplayed1,TimeDisplayed2) DESC LIMIT 1",
                (emp,),
            )?
            .into_iter()
            .next();
        let Some(old) = self.db.select_one::<Employee>(emp)? else { return Ok(()) };
        let now = chrono::Local::now().naive_local();
        let status = match &e {
            Some(c) if c.time_displayed2 > now => "Manual Entry",
            None => "Home",
            Some(c) if c.time_displayed2.year() > 1880 && c.clock_status == TimeClockStatus::Home => "Home",
            Some(c) if c.time_displayed2.year() > 1880 && c.clock_status == TimeClockStatus::Lunch => "Lunch",
            Some(c) if c.time_displayed1.year() > 1880 && c.time_displayed2.year() < 1880 && c.clock_status == TimeClockStatus::Break => "Break",
            _ => "Working",
        };
        let mut n = old.clone();
        n.clock_status = status.into();
        self.db.update(&n, &old)?;
        Ok(())
    }

    /// Add Adjustment (butAdj_Click): now if today is in the pay period, else this time on its last day.
    pub fn time_adjust_new(&mut self, v: &TimeCardView) -> Result<(TimeAdjustView, TimeAdjustFields)> {
        if self.user.employee_num != v.employee.employee_num {
            self.require(EnumPermType::TimecardsEditAll)?;
        }
        let secure = self.db.pref("TimecardSecurityEnabled")?.as_deref() == Some("1") && self.user.employee_num == v.employee.employee_num;
        if secure && self.db.pref("TimecardUsersDontEditOwnCard")?.as_deref() == Some("1") {
            return fail("You do not have permission to modify your time card.");
        }
        let p = &v.periods[v.period];
        let now = chrono::Local::now().naive_local();
        let today = self.today();
        let entry = if today <= p.date_stop && today >= p.date_start { now } else { p.date_stop.and_time(now.time()) };
        let entry = chrono::Timelike::with_nanosecond(&entry, 0).unwrap_or(entry);
        let a = TimeAdjust { employee_num: v.employee.employee_num, time_entry: entry, ..Default::default() };
        self.time_adjust_view(a, true)
    }

    /// Double-click an adjustment row.
    pub fn time_adjust_open(&mut self, v: &TimeCardView, num: i64) -> Result<(TimeAdjustView, TimeAdjustFields)> {
        let Some(a) = self.db.select_one::<TimeAdjust>(num)? else { return fail("Time adjustment not found.") };
        if a.is_unpaid_protected_leave && self.user.employee_num != v.employee.employee_num {
            self.require(EnumPermType::ProtectedLeaveAdjustmentEdit)?;
        }
        self.time_adjust_view(a, false)
    }

    pub fn time_adjust_view(&mut self, a: TimeAdjust, is_new: bool) -> Result<(TimeAdjustView, TimeAdjustFields)> {
        let fmt = self.time_format()?;
        let hours = if a.o_time_hours.is_zero() {
            if a.pto_def_num == 0 {
                if a.time_adjust_num != 0 && a.reg_hours.is_zero() {
                    "0".into()
                } else {
                    fmt(a.reg_hours)
                }
            } else {
                fmt(a.pto_hours)
            }
        } else {
            fmt(a.o_time_hours)
        };
        let user = if is_new {
            self.user.user_name.clone()
        } else if a.secu_user_num_entry == 0 {
            String::new()
        } else {
            self.db.select_one::<Userod>(a.secu_user_num_entry)?.map(|u| u.user_name).unwrap_or_default()
        };
        let mut defs = self.db.select::<Def>("WHERE Category = ?", (DefCat::TimeCardAdjTypes.0,))?;
        defs.sort_by(|x, y| x.item_name.cmp(&y.item_name));
        let pto_types = defs
            .into_iter()
            .filter(|d| !d.is_hidden || d.def_num == a.pto_def_num)
            .map(|d| (d.def_num, if d.is_hidden { format!("{} (hidden)", d.item_name) } else { d.item_name }))
            .collect();
        let f = TimeAdjustFields {
            time_entry: crate::format::date_time(a.time_entry),
            hours,
            overtime: !a.o_time_hours.is_zero(),
            auto: a.is_auto,
            unpaid_leave: a.is_unpaid_protected_leave,
            pto_def: a.pto_def_num,
            note: a.note.clone(),
        };
        Ok((TimeAdjustView { old: a.clone(), adjust: a, is_new, user, pto_types }, f))
    }

    /// The Protected Leave box clicked: only the employee or a user with ProtectedLeaveAdjustmentEdit may change it.
    pub fn time_adjust_may_toggle_leave(&mut self, v: &TimeAdjustView) -> Result<bool> {
        Ok(self.user.employee_num == v.adjust.employee_num || self.has_permission(EnumPermType::ProtectedLeaveAdjustmentEdit)?)
    }

    /// Save (FormTimeAdjustEdit.butSave_Click).
    pub fn time_adjust_save(&mut self, v: &mut TimeAdjustView, f: &TimeAdjustFields) -> Result<()> {
        let Some(entry) = crate::format::parse_date_time(&f.time_entry) else { return fail("Please enter a valid Date/Time.") };
        let hours = if f.hours.contains(':') { parse_hours(&f.hours) } else { f.hours.trim().parse::<f64>().ok().map(|h| Duration::milliseconds((h * 3_600_000.0).round() as i64)) };
        let Some(hours) = hours else { return fail("Please enter valid Hours and Minutes.") };
        if self.cannot_edit_pay_period_of(entry.date(), v.adjust.employee_num)? {
            return fail("You only have permission to edit your time card for the current pay period. The date you have entered does not fall within the current pay period.");
        }
        if (f.overtime || f.unpaid_leave) && f.pto_def != 0 {
            return fail("Overtime and Protected Leave Adjustments must have PTO Type set to 'None'.\r\nPlease select 'None' for PTO Type or uncheck Overtime Adjustment or Protected Leave.");
        }
        if f.unpaid_leave && f.auto {
            return fail("Protected Leave Adjustments cannot be marked as automatically entered.");
        }
        if f.unpaid_leave && f.overtime {
            return fail("Protected Leave Adjustments cannot be marked as overtime.");
        }
        let a = &mut v.adjust;
        a.is_auto = f.auto;
        a.time_entry = if entry.time() == chrono::NaiveTime::MIN { entry + Duration::minutes(1) } else { entry };
        if f.overtime {
            a.reg_hours = -hours;
            a.o_time_hours = hours;
            a.pto_hours = Duration::zero();
            a.pto_def_num = 0;
        } else if f.pto_def == 0 {
            a.reg_hours = hours;
            a.o_time_hours = Duration::zero();
            a.pto_hours = Duration::zero();
            a.pto_def_num = 0;
        } else {
            a.reg_hours = Duration::zero();
            a.o_time_hours = Duration::zero();
            a.pto_hours = hours;
            a.pto_def_num = f.pto_def;
        }
        a.note = f.note.clone();
        a.is_unpaid_protected_leave = f.unpaid_leave;
        let emp = self.db.select_one::<Employee>(a.employee_num)?.unwrap_or_default();
        let name = format!("{} {} {}", emp.f_name, emp.middle_i, emp.l_name);
        let user = self.user.clone();
        if v.is_new {
            a.secu_user_num_entry = user.user_num;
            self.db.insert(a)?;
            if a.is_unpaid_protected_leave {
                let text = self.leave_log_created(true, &v.adjust, &name)?;
                security_log::write(&mut self.db, &user, EnumPermType::ProtectedLeaveAdjustmentEdit, 0, &text, 0)?;
            } else {
                security_log::write(&mut self.db, &user, EnumPermType::TimeAdjustEdit, 0, &format!("Time Card Adjustment created for Employee: {name}."), 0)?;
            }
        } else {
            let a = v.adjust.clone();
            self.db.update(&a, &v.old)?;
            if a.is_unpaid_protected_leave || v.old.is_unpaid_protected_leave {
                let text = self.leave_log_edited(&v.old, &a, &name)?;
                security_log::write(&mut self.db, &user, EnumPermType::ProtectedLeaveAdjustmentEdit, 0, &text, 0)?;
            } else {
                security_log::write(&mut self.db, &user, EnumPermType::TimeAdjustEdit, 0, &format!("Time Card Adjustment edited for Employee: {name}."), 0)?;
            }
        }
        Ok(())
    }

    /// Delete (FormTimeAdjustEdit.butDelete_Click; a new one just closes).
    pub fn time_adjust_delete(&mut self, v: &TimeAdjustView) -> Result<()> {
        if v.is_new {
            return Ok(());
        }
        self.db.execute("DELETE FROM timeadjust WHERE TimeAdjustNum = ?", (v.adjust.time_adjust_num,))?;
        let emp = self.db.select_one::<Employee>(v.adjust.employee_num)?.unwrap_or_default();
        let name = format!("{} {} {}", emp.f_name, emp.middle_i, emp.l_name);
        let user = self.user.clone();
        if v.adjust.is_unpaid_protected_leave {
            let text = self.leave_log_created(false, &v.old, &name)?;
            security_log::write(&mut self.db, &user, EnumPermType::ProtectedLeaveAdjustmentEdit, 0, &text, 0)
        } else {
            security_log::write(&mut self.db, &user, EnumPermType::TimeAdjustEdit, 0, &format!("Time Card Adjustment deleted for Employee: {name}."), 0)
        }
    }

    fn adjust_hours_text(&mut self, a: &TimeAdjust) -> Result<String> {
        let fmt = self.time_format()?;
        Ok(if a.o_time_hours.is_zero() {
            if a.pto_def_num == 0 {
                fmt(a.reg_hours)
            } else {
                fmt(a.pto_hours)
            }
        } else {
            fmt(a.o_time_hours)
        })
    }

    fn leave_log_created(&mut self, created: bool, a: &TimeAdjust, name: &str) -> Result<String> {
        let head = if created { "Protected Leave Time Card Adjustment Created. " } else { "Protected Leave Time Card Adjustment Deleted. " };
        let hours = self.adjust_hours_text(a)?;
        Ok(format!("{head}TimeAdjustNum: {}, Employee: {name}, Date/Time Entry: {}, Hours: {hours}, Note: \"{}\"", a.time_adjust_num, crate::format::date_time(a.time_entry), a.note))
    }

    fn leave_log_edited(&mut self, old: &TimeAdjust, new: &TimeAdjust, name: &str) -> Result<String> {
        let head = if old.is_unpaid_protected_leave && new.is_unpaid_protected_leave {
            "Protected Leave Time Card Adjustment Edited. "
        } else if old.is_unpaid_protected_leave {
            "Protected Leave status removed from Time Card Adjustment. "
        } else {
            "Protected Leave status added to Time Card Adjustment. "
        };
        let mut t = format!("{head}TimeAdjustNum: {}, Employee: {name}, Date/Time Entry: {}", old.time_adjust_num, crate::format::date_time(old.time_entry));
        if old.time_entry != new.time_entry {
            t += &format!(" changed to {}", crate::format::date_time(new.time_entry));
        }
        let (ho, hn) = (self.adjust_hours_text(old)?, self.adjust_hours_text(new)?);
        t += &format!(", Hours: {ho}");
        if ho != hn {
            t += &format!(" changed to {hn}");
        }
        t += &format!(", Note: \"{}\"", old.note);
        if old.note != new.note {
            t += &format!(" changed to \"{}\"", new.note);
        }
        Ok(t)
    }
}
