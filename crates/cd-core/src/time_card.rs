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
    pub(crate) fn pay_period_for(periods: &[PayPeriod], d: NaiveDate) -> usize {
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

    /// The time card on a given pay period (from the time card Manage window, sorted by last name there).
    pub fn time_card_open_at(&mut self, employee_num: i64, period: usize) -> Result<TimeCardView> {
        let mut v = self.time_card_open(employee_num, false)?;
        if period < v.periods.len() && period != v.period {
            v.period = period;
            self.time_card_fill(&mut v)?;
        }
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

    /// Whether the previous/next employee buttons show (TimecardsEditAll, asked silently).
    pub fn time_card_can_browse(&mut self) -> bool {
        self.require(EnumPermType::TimecardsEditAll).is_ok()
    }

    /// butBrowseEmp_Click: the note is saved, then the previous or next employee of the list the window was opened
    /// from (sorted by last name from the Manage window's time cards, by first name from the module; wrapping).
    pub fn time_card_browse(&mut self, v: &mut TimeCardView, list: &[Employee], by_last: bool, prev: bool) -> Result<()> {
        if list.is_empty() {
            return Ok(());
        }
        self.time_card_save_note(v)?;
        let mut sorted = list.to_vec();
        if by_last {
            crate::dotnet_sort::sort_by(&mut sorted, |a, b| crate::format::compare_codes(&a.l_name, &b.l_name));
        } else {
            crate::dotnet_sort::sort_by(&mut sorted, |a, b| crate::format::compare_codes(&a.f_name, &b.f_name));
        }
        let n = sorted.len() as i64;
        let mut idx = 0i64;
        if let Some(i) = sorted.iter().position(|e| e.employee_num == v.employee.employee_num) {
            idx = if prev { i as i64 - 1 } else { i as i64 + 1 };
            idx = (idx + n) % n;
        }
        v.employee = sorted[idx as usize].clone();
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

/// The office's (or employee's) time card rule, combined (TimeCardRules.GetTimeCardRule).
#[derive(Clone, Debug, Default)]
struct CombinedRule {
    before: Duration,
    after: Duration,
    over_hours: Duration,
    exempt: bool,
    weekend_rate3: bool,
}

/// TimeSpan.FromHours: rounded to the millisecond, halves away from zero.
fn from_hours(h: f64) -> Duration {
    let ms = h * 3_600_000.0;
    Duration::milliseconds(if ms >= 0.0 { (ms + 0.5) as i64 } else { (ms - 0.5) as i64 })
}

fn total_hours(t: Duration) -> f64 {
    t.num_milliseconds() as f64 / 3_600_000.0
}

fn tod(t: NaiveDateTime) -> Duration {
    t - t.date().and_hms_opt(0, 0, 0).unwrap()
}

fn overlap(a: &ClockEvent, b: &ClockEvent) -> bool {
    b.time_displayed2 > a.time_displayed1 && b.time_displayed1 < a.time_displayed2
}

/// calcRate2Portion: the part of a break before the AM rule or after the PM rule.
fn rate2_portion(am: Duration, pm: Duration, b: &ClockEvent) -> Duration {
    let (s, e) = (tod(b.time_displayed1), tod(b.time_displayed2));
    (e.min(am) - s.min(am)) + (e.max(pm) - s.max(pm))
}

impl Session {
    fn emp_name_fl(e: &Employee) -> String {
        format!("{} {} {}", e.f_name, e.middle_i, e.l_name)
    }

    /// TimeCardRules.ValidateOvertimeRules for one employee.
    fn validate_overtime_rules(&mut self, emp: i64) -> Result<String> {
        let rules = self.db.select::<TimeCardRule>("WHERE EmployeeNum IN (0, ?)", (emp,))?;
        let tod_rule = |r: &&TimeCardRule| r.after_time_of_day > Duration::zero() || r.before_time_of_day > Duration::zero();
        let all: Vec<&TimeCardRule> = rules.iter().filter(|r| r.employee_num == 0).collect();
        if all.iter().any(tod_rule) && all.iter().any(|r| r.over_hours_per_day > Duration::zero()) {
            return Ok("Time card errors found for \"All Employees\":\r\n  Both a time of day rule and an over hours per day rule found. Only one or the other is allowed.\r\n".into());
        }
        let mut out = String::new();
        if rules.iter().any(|r| r.employee_num == emp) {
            let r: Vec<&TimeCardRule> = rules.iter().collect();
            if r.iter().any(tod_rule) && r.iter().any(|r| r.over_hours_per_day > Duration::zero()) {
                let e = self.db.select_one::<Employee>(emp)?.unwrap_or_default();
                out += &format!("Time card errors found for {}:\r\n  Both a time of day rule and an over hours per day rule found. Only one or the other is allowed.\r\n\r\n", Self::emp_name_fl(&e));
            }
        }
        Ok(out)
    }

    fn combined_rule(&mut self, emp: i64) -> Result<CombinedRule> {
        let errors = self.validate_overtime_rules(emp)?;
        if !errors.is_empty() {
            return fail(errors);
        }
        let rules = self.db.select::<TimeCardRule>("WHERE EmployeeNum IN (0, ?)", (emp,))?;
        Ok(CombinedRule {
            before: rules.iter().map(|r| r.before_time_of_day).filter(|t| *t > Duration::zero()).max().unwrap_or_default(),
            after: rules.iter().map(|r| r.after_time_of_day).filter(|t| *t > Duration::zero()).min().unwrap_or_default(),
            over_hours: rules.iter().map(|r| r.over_hours_per_day).filter(|t| *t > Duration::zero()).min().unwrap_or_default(),
            exempt: rules.iter().any(|r| r.is_overtime_exempt),
            weekend_rate3: rules.iter().any(|r| r.has_weekend_rate3),
        })
    }

    /// ClockEvents.GetValidList: completed events within one day each, or the errors.
    fn clock_valid_list(&mut self, emp: i64, from: NaiveDate, to: NaiveDate, breaks: bool) -> Result<std::result::Result<Vec<ClockEvent>, String>> {
        let list = self.clock_events_between(emp, from, to, breaks)?;
        let mut errors = String::new();
        for c in &list {
            if c.time_displayed2.year() < 1880 {
                errors += &format!("  {} : ", crate::format::short_date_raw(c.time_displayed1.date()));
                if breaks {
                    errors += "the employee did not clock in from break.\r\n";
                }
                errors += "the employee did not clock out.\r\n";
            } else if c.time_displayed1.date() != c.time_displayed2.date() {
                errors += &format!("  {} : ", crate::format::short_date_raw(c.time_displayed1.date()));
                if breaks {
                    errors += "break spans multiple days.\r\n";
                }
                errors += "entry spans multiple days.\r\n";
            }
        }
        if errors.is_empty() {
            return Ok(Ok(list));
        }
        Ok(Err(format!("{} event errors :\r\n{errors}", if breaks { "Break" } else { "Clock" })))
    }

    /// The last day to calculate: yesterday when the employee is still working and the period runs past today.
    fn calc_stop(&mut self, emp: i64, stop: NaiveDate) -> Result<NaiveDate> {
        let now = self.db.now()?.date();
        let last = self.clock_last_event(emp)?;
        let working = last.is_some_and(|c| c.clock_status == TimeClockStatus::Break || c.time_displayed2.year() < 1880);
        Ok(if now < stop && working { now - Duration::days(1) } else { stop })
    }

    /// TimeCardRules.ValidatePayPeriod.
    fn validate_pay_period(&mut self, e: &Employee, start: NaiveDate, stop: NaiveDate) -> Result<String> {
        let stop = self.calc_stop(e.employee_num, stop)?;
        let brks = self.clock_events_between(e.employee_num, start, stop, true)?;
        let evs = self.clock_events_between(e.employee_num, start, stop, false)?;
        let mut err = false;
        let mut t = format!("Time card errors for employee : {}\r\n", Self::emp_name_fl(e));
        let sd = |d: NaiveDateTime| crate::format::short_date_raw(d.date());
        for c in &evs {
            if c.time_displayed2.year() < 1880 {
                t += &format!("  {} : Employee not clocked out.\r\n", sd(c.time_displayed1));
                err = true;
            } else if c.time_displayed1.date() != c.time_displayed2.date() {
                t += &format!("  {} : Clock entry spans multiple days.\r\n", sd(c.time_displayed1));
                err = true;
            }
        }
        for b in &brks {
            if b.time_displayed2.year() < 1880 {
                t += &format!("  {} : Employee not clocked in from break.\r\n", sd(b.time_displayed1));
                err = true;
            }
            if b.time_displayed1.date() != b.time_displayed2.date() {
                t += &format!("  {} : One break spans multiple days.\r\n", sd(b.time_displayed1));
                err = true;
            }
            for c in (0..evs.len()).rev() {
                if evs[c].time_displayed1.date() == b.time_displayed1.date() {
                    break;
                }
                if c == 0 {
                    t += &format!("  {} : Break found during non-working day.\r\n", sd(b.time_displayed1));
                    err = true;
                }
            }
        }
        Ok(if err { t } else { String::new() })
    }

    /// Calc Daily (butCalcDaily_Click and TimeCardRules.CalculateDailyOvertime): rate 2 and 3 hours, daily overtime
    /// and overbreak adjustments on each clock event of the pay period.
    pub fn time_card_calc_daily(&mut self, v: &mut TimeCardView) -> Result<()> {
        self.time_card_may_change(v)?;
        if self.db.pref("TimecardSecurityEnabled")?.as_deref() != Some("1") {
            self.require(EnumPermType::TimecardsEditAll)?;
        }
        let e = v.employee.clone();
        let emp = e.employee_num;
        let errors = self.validate_overtime_rules(emp)?;
        if !errors.is_empty() {
            return fail(format!("Please fix the following timecard rule errors first:\r\n{errors}"));
        }
        let p = v.periods[v.period].clone();
        let errors = self.validate_pay_period(&e, p.date_start, p.date_stop)?;
        if !errors.is_empty() {
            return fail(errors);
        }
        let r = self.calculate_daily_overtime(&e, p.date_start, p.date_stop);
        let fill = self.time_card_fill_main(v, true);
        r.and(fill)
    }

    fn calculate_daily_overtime(&mut self, e: &Employee, start: NaiveDate, stop: NaiveDate) -> Result<()> {
        let emp = e.employee_num;
        let stop = self.calc_stop(emp, stop)?;
        let (mut clock_err, mut break_err, mut rule_err) = (String::new(), String::new(), String::new());
        let mut evs = match self.clock_valid_list(emp, start, stop, false)? {
            Ok(l) => l,
            Err(x) => {
                clock_err = x;
                vec![]
            }
        };
        let mut brks = match self.clock_valid_list(emp, start, stop, true)? {
            Ok(l) => l,
            Err(x) => {
                break_err = x;
                vec![]
            }
        };
        let rule = match self.combined_rule(emp) {
            Ok(r) => r,
            Err(x) => {
                rule_err = x.0;
                CombinedRule::default()
            }
        };
        for b in &brks {
            let mut valid = false;
            for c in &evs {
                if overlap(b, c) {
                    valid = b.time_displayed1 > c.time_displayed1 && b.time_displayed2 < c.time_displayed2;
                    break;
                }
            }
            if !valid {
                break_err += &format!("  {} : break found during non-working hours.\r\n", crate::format::date_time(b.time_displayed1));
            }
        }
        let errors = format!("{rule_err}{clock_err}{break_err}");
        if !errors.is_empty() {
            return fail(format!("{} has the following errors:\r\n{errors}", Self::emp_name_fl(e)));
        }
        let ot_rule = if rule.over_hours.is_zero() { Duration::hours(24) } else { rule.over_hours };
        let am = rule.before;
        let pm = if rule.after.is_zero() { Duration::hours(24) } else { rule.after };
        let overbreaks = self.db.pref("TimeCardsMakesAdjustmentsForOverBreaks")?.as_deref() == Some("1");
        let m30 = Duration::minutes(30);
        let mut worked = Duration::zero();
        let mut rate2 = Duration::zero();
        let sat_sun = |d: NaiveDateTime, w: Weekday| d.weekday() == w;
        for i in 0..evs.len() {
            let old = evs[i].clone();
            let (d1, d2) = (evs[i].time_displayed1, evs[i].time_displayed2);
            if rule.weekend_rate3 && ((sat_sun(d1, Weekday::Sat) && sat_sun(d2, Weekday::Sat)) || (sat_sun(d1, Weekday::Sun) && sat_sun(d2, Weekday::Sun))) {
                let mut r3 = d2 - d1;
                let mut brk = Duration::zero();
                for b in &brks {
                    if overlap(&evs[i], b) {
                        brk += b.time_displayed2 - b.time_displayed1;
                    }
                }
                if brk - m30 > Duration::zero() {
                    r3 -= brk - m30;
                }
                if r3 < Duration::zero() {
                    return fail(format!(" - {}, {} {} : calculated Rate3 hours was negative.", crate::format::short_date_raw(d1.date()), e.f_name, e.l_name));
                }
                evs[i].rate3_auto = r3;
                evs[i].rate2_auto = Duration::zero();
            } else {
                if i == 0 || d1.date() != evs[i - 1].time_displayed1.date() {
                    rate2 = Duration::zero();
                }
                if tod(d1) < am {
                    rate2 += am - tod(d1);
                    if tod(d2) < am {
                        rate2 += tod(d2) - am;
                    }
                    let (mut counter, mut during) = (Duration::zero(), Duration::zero());
                    for b in &brks {
                        if counter > m30 {
                            counter = m30;
                        }
                        if b.time_displayed1.date() != d1.date() {
                            continue;
                        }
                        counter += b.time_displayed2 - b.time_displayed1;
                        during += rate2_portion(am, Duration::hours(24), b);
                        if counter < m30 || overlap(&evs[i], b) || tod(b.time_displayed1) > am || tod(b.time_displayed2) - (counter - m30) > am {
                            continue;
                        }
                        let mut adj = m30 - counter;
                        if adj < -during {
                            adj = -during;
                        }
                        rate2 += adj;
                        during += adj;
                    }
                }
                if tod(d2) > pm {
                    rate2 += tod(d2) - pm;
                    if tod(d1) > pm {
                        rate2 += pm - tod(d1);
                    }
                    let (mut counter, mut during) = (Duration::zero(), Duration::zero());
                    for b in &brks {
                        if counter > m30 {
                            counter = m30;
                        }
                        if b.time_displayed1.date() != d1.date() {
                            continue;
                        }
                        counter += b.time_displayed2 - b.time_displayed1;
                        during += rate2_portion(Duration::zero(), pm, b);
                        if counter < m30 || !overlap(&evs[i], b) || tod(b.time_displayed2) < pm {
                            continue;
                        }
                        let mut adj = m30 - counter;
                        if adj < -during {
                            adj = -during;
                        }
                        rate2 += adj;
                        during += adj;
                    }
                }
                if rate2 < Duration::zero() {
                    return fail(format!(" - {}, {} {} : calculated Rate2 hours was negative.", crate::format::short_date_raw(d1.date()), e.f_name, e.l_name));
                }
                evs[i].rate2_auto = rate2;
                evs[i].rate3_auto = Duration::zero();
            }
            evs[i].o_time_auto = Duration::zero();
            evs[i].adjust_auto = Duration::zero();
            if i == 0 || d1.date() != evs[i - 1].time_displayed1.date() {
                worked = Duration::zero();
                rate2 = Duration::zero();
            }
            worked += d2 - d1;
            if worked > ot_rule {
                evs[i].o_time_auto += worked - ot_rule;
                worked = ot_rule;
            }
            if (i == evs.len() - 1 || d1.date() != evs[i + 1].time_displayed1.date()) && overbreaks {
                let (mut adj_total, mut calc) = (Duration::zero(), Duration::zero());
                for b in brks.iter_mut() {
                    if b.time_displayed1.date() != d1.date() {
                        continue;
                    }
                    calc += tod(b.time_displayed2) - tod(b.time_displayed1);
                    let bold = b.clone();
                    if calc > Duration::minutes(31) {
                        b.adjust_auto = m30 - calc;
                        adj_total += b.adjust_auto;
                        calc = m30;
                    } else {
                        b.adjust_auto = Duration::zero();
                    }
                    self.db.update(&*b, &bold)?;
                }
                evs[i].o_time_auto += adj_total;
                evs[i].adjust_auto += adj_total;
                if evs[i].o_time_auto < Duration::zero() {
                    evs[i].o_time_auto = Duration::zero();
                }
                worked = Duration::zero();
            }
            let ev = evs[i].clone();
            self.db.update(&ev, &old)?;
        }
        Ok(())
    }

    /// The checks Calc Daily and Calc Week OT share (own time card and past pay period rules).
    fn time_card_may_change(&mut self, v: &TimeCardView) -> Result<()> {
        let secure = self.db.pref("TimecardSecurityEnabled")?.as_deref() == Some("1") && self.user.employee_num == v.employee.employee_num;
        if secure && self.db.pref("TimecardUsersDontEditOwnCard")?.as_deref() == Some("1") {
            return fail("You do not have permission to modify your time card.");
        }
        if secure && self.db.pref("TimecardUsersCantEditPastPayPeriods")?.as_deref() == Some("1") && v.period != Self::pay_period_for(&v.periods, self.today()) {
            return fail("You do not have permission to modify your past pay periods.");
        }
        Ok(())
    }

    /// Calc Week OT (butCalcWeekOT_Click and TimeCardRules.CalculateWeeklyOvertime): automatic adjustments for hours
    /// past 40 in a week, by clinic.
    pub fn time_card_calc_week_ot(&mut self, v: &mut TimeCardView) -> Result<()> {
        self.time_card_may_change(v)?;
        self.require(EnumPermType::TimecardsEditAll)?;
        let e = v.employee.clone();
        let rule = self.combined_rule(e.employee_num)?;
        if rule.exempt {
            return fail("This employee is marked as exempt from receiving overtime hours.");
        }
        let p = v.periods[v.period].clone();
        let r = self.calculate_weekly_overtime(&e, p.date_start, p.date_stop);
        let fill = self.time_card_fill_main(v, true);
        r.and(fill)
    }

    fn calculate_weekly_overtime(&mut self, e: &Employee, start: NaiveDate, stop: NaiveDate) -> Result<()> {
        let emp = e.employee_num;
        if self.combined_rule(emp)?.exempt {
            return Ok(());
        }
        let evs = match self.clock_valid_list(emp, start, stop, false)? {
            Ok(l) => l,
            Err(x) => return fail(format!("{} has the following errors:\r\n{x}", Self::emp_name_fl(e))),
        };
        let range = (start.format("%Y-%m-%d").to_string(), stop.format("%Y-%m-%d").to_string());
        let adjust_sql = "WHERE EmployeeNum = ? AND DATE(TimeEntry) >= ? AND DATE(TimeEntry) <= ? ORDER BY TimeEntry";
        let user = self.user.clone();
        let name = Self::emp_name_fl(e);
        for a in self.db.select::<TimeAdjust>(adjust_sql, (emp, range.0.clone(), range.1.clone()))? {
            if a.is_auto {
                self.db.execute("DELETE FROM timeadjust WHERE TimeAdjustNum = ?", (a.time_adjust_num,))?;
                security_log::write(&mut self.db, &user, EnumPermType::TimeAdjustEdit, 0, &format!("Weekly overtime was calculated. Time Card Adjustment deleted for Employee: {name}."), 0)?;
            }
        }
        let adjusts = self.db.select::<TimeAdjust>(adjust_sql, (emp, range.0, range.1))?;
        // MergeClockEventAndTimeAdjust (both lists already in time order; ties go to the clock event).
        #[derive(Clone)]
        enum It {
            C(ClockEvent),
            A(TimeAdjust),
        }
        let mut merged: Vec<It> = vec![];
        let (mut ci, mut ai) = (0, 0);
        while ci < evs.len() || ai < adjusts.len() {
            if ci == evs.len() {
                merged.push(It::A(adjusts[ai].clone()));
                ai += 1;
            } else if ai == adjusts.len() || evs[ci].time_displayed1 <= adjusts[ai].time_entry {
                merged.push(It::C(evs[ci].clone()));
                ci += 1;
            } else {
                merged.push(It::A(adjusts[ai].clone()));
                ai += 1;
            }
        }
        let date_of = |x: &It| match x {
            It::C(c) => c.time_displayed1.date(),
            It::A(a) => a.time_entry.date(),
        };
        let first = weekday_of(self.db.pref("TimeCardOvertimeFirstDayOfWeek")?.and_then(|x| x.parse().ok()).unwrap_or(0));
        // FillWeeklyTotalsHelper: each row's running week total, and each week's worked spans by clinic.
        let neg1 = Duration::hours(-1);
        let mut weeks: Vec<Vec<(i64, Duration)>> = vec![];
        let mut cur: Vec<(i64, Duration)> = vec![];
        let mut totals = vec![Duration::zero(); merged.len()];
        let mut week = Duration::zero();
        let mut prev = if merged.is_empty() { Duration::zero() } else { self.clock_week_total(emp, date_of(&merged[0]), first)? };
        for i in 0..merged.len() {
            let clinic = match &merged[i] {
                It::C(c) => c.clinic_num,
                It::A(a) => a.clinic_num,
            };
            if !prev.is_zero() {
                cur.push((clinic, prev));
                week += prev;
                prev = Duration::zero();
            }
            match &merged[i] {
                It::C(c) => {
                    if c.time_displayed2.year() >= 1880 {
                        let one = c.time_displayed2 - c.time_displayed1;
                        week += one;
                        cur.push((clinic, one));
                    }
                    let adj = if c.adjust_is_overridden { c.adjust } else { c.adjust_auto };
                    week += adj;
                    if !adj.is_zero() {
                        cur.push((clinic, adj));
                    }
                    let ot = if c.o_time_hours != neg1 { c.o_time_hours } else { c.o_time_auto };
                    week -= ot;
                    if ot > Duration::zero() {
                        cur.push((clinic, -ot));
                    }
                }
                It::A(a) => {
                    if !a.is_unpaid_protected_leave {
                        week += a.reg_hours;
                        if !a.reg_hours.is_zero() {
                            cur.push((clinic, a.reg_hours));
                        }
                        if !a.o_time_hours.is_zero() {
                            cur.push((clinic, a.o_time_hours));
                        }
                    }
                }
            }
            totals[i] = week;
            if i == merged.len() - 1 || week_of_year(date_of(&merged[i + 1]), first) != week_of_year(date_of(&merged[i]), first) {
                weeks.push(std::mem::take(&mut cur));
                week = Duration::zero();
            }
        }
        let mut week_idx = 0;
        for i in 0..merged.len() {
            if i < merged.len() - 1 && week_of_year(date_of(&merged[i + 1]), first) == week_of_year(date_of(&merged[i]), first) {
                continue;
            }
            if totals[i] <= Duration::hours(40) {
                week_idx += 1;
                continue;
            }
            let spans = weeks.get(week_idx).cloned().unwrap_or_default();
            let mut clinics: Vec<i64> = spans.iter().map(|x| x.0).collect();
            clinics.sort();
            clinics.dedup();
            if clinics.iter().any(|c| spans.iter().filter(|x| x.0 == *c).map(|x| total_hours(x.1)).sum::<f64>() < 0.0) {
                return fail("Clock events for employee total a negative number of hours for a clinic.");
            }
            let mut hours = Duration::zero();
            let mut ot: Vec<(i64, Duration)> = vec![];
            for (clinic, span) in &spans {
                let prev_total = from_hours(total_hours(hours));
                hours += *span;
                if *span < Duration::zero() {
                    let mut neg = -*span;
                    for pass in 0..2 {
                        for j in (0..ot.len()).rev() {
                            if pass == 1 && neg <= Duration::zero() {
                                break;
                            }
                            if pass == 0 && ot[j].0 != *clinic {
                                continue;
                            }
                            if ot[j].1 > neg {
                                ot[j].1 -= neg;
                                neg = Duration::zero();
                                break;
                            }
                            neg -= ot[j].1;
                            ot[j].1 = Duration::zero();
                        }
                        ot.retain(|x| !x.1.is_zero());
                    }
                }
                if total_hours(hours) > 40.0 {
                    let t = from_hours(total_hours(hours) - total_hours(prev_total).max(40.0));
                    if t > Duration::zero() {
                        ot.push((*clinic, t));
                    }
                }
            }
            let mut ot_clinics: Vec<i64> = vec![];
            for (c, _) in &ot {
                if !ot_clinics.contains(c) {
                    ot_clinics.push(*c);
                }
            }
            for c in ot_clinics {
                let t = from_hours(ot.iter().filter(|x| x.0 == c).map(|x| total_hours(x.1)).sum());
                if t <= Duration::zero() {
                    continue;
                }
                let mut a = TimeAdjust {
                    is_auto: true,
                    employee_num: emp,
                    time_entry: date_of(&merged[i]).and_hms_opt(20, 0, 0).unwrap(),
                    o_time_hours: t,
                    reg_hours: -t,
                    clinic_num: c,
                    secu_user_num_entry: user.user_num,
                    ..Default::default()
                };
                self.db.insert(&mut a)?;
                security_log::write(&mut self.db, &user, EnumPermType::TimeAdjustEdit, 0, &format!("Weekly overtime was calculated. Time Card Adjustment created for Employee: {name}."), 0)?;
            }
            week_idx += 1;
        }
        Ok(())
    }
}

/// F2 on a double (.NET Framework: 15 significant digits, then halves away from zero; no thousands separators).
fn f2(x: f64) -> String {
    crate::report_daily::num_fmt(x, 2).replace(',', "")
}

/// FormTimeCardManage.butExportGrid_Click: the table's columns and rows, tab separated, each line ended by CRLF; the
/// hours in the window's format (decimal, or colon with or without seconds), names and notes without tabs and with
/// line breaks as ";  ". Error rows' blank hours read as zero.
pub fn time_manage_export_grid(rows: &[ManageRow], decimal: bool, seconds: bool) -> String {
    let heads = ["PayrollID", "EmployeeNum", "firstName", "lastName", "totalHours", "rate1Hours", "rate1OTHours", "rate2Hours", "rate2OTHours", "rate3Hours", "rate3OTHours", "PTOHours", "protectedLeaveHours", "Note"];
    let mut out = heads.join("\t") + "\r\n";
    let text = |x: &str| x.replace('\t', "").replace("\r\n", ";  ");
    for r in rows {
        let mut cells = vec![text(&r.payroll_id), r.employee_num.to_string(), text(&r.first), text(&r.last)];
        for i in 0..9 {
            let t = from_hours(r.hours.map_or(0.0, |h| h[i]));
            cells.push(if decimal { hours_n(t) } else if seconds { hmmss(t) } else { hmm(t) });
        }
        cells.push(text(&r.note));
        out += &cells.join("\t");
        out += "\r\n";
    }
    out
}

/// FormTimeCardManage.butExportADP_Click: the ADP CSV text, its errors and its warnings. `names` gives each
/// employee's Employees.GetNameFL; `pto_visible` is true when any time card adjustment type is visible.
pub fn time_manage_export_adp(rows: &[ManageRow], co_code: &str, date_stop: NaiveDate, include_name: bool, pto_visible: bool, names: &dyn Fn(i64) -> String) -> (String, String, String) {
    let mut out = format!("Co Code,Batch ID,File #{},Rate Code,Reg Hours,O/T Hours", if include_name { ",Employee Name" } else { "" });
    if pto_visible {
        out += ",Hours 3 Code,Hours 3 Amount";
    }
    out += "\r\n";
    let (mut errors, mut warnings) = (String::new(), String::new());
    let ind = "  ";
    let batch = date_stop.format("%Y%m%d").to_string();
    if co_code.chars().count() < 2 || co_code.chars().count() > 3 {
        errors += &format!("{ind}Company code must be two to three alpha numeric characters long.  Go to Setup>Manage>TimeCards to edit.\r\n");
    }
    let co = format!("{co_code:_<3}");
    for r in rows {
        let (mut errs, mut warns) = (String::new(), String::new());
        let mut file_num = r.payroll_id.clone();
        let n: i64 = file_num.trim().parse::<i32>().map(|v| v as i64).unwrap_or(0);
        if !(51..=999999).contains(&n) {
            errs += &format!("{ind}Payroll ID must be between 51 and 999999.\r\n");
        } else if file_num.chars().count() > 6 {
            errs += &format!("{ind}Payroll ID must be less than 6 digits long.\r\n");
        } else {
            file_num = format!("{file_num:0>6}");
        }
        let emp_name = if r.employee_num != 0 { names(r.employee_num) } else { "Error".into() };
        let h = |i: usize| -> String {
            let v = f2(total_hours(from_hours(r.hours.map_or(0.0, |x| x[i]))));
            if v == "0.00" { String::new() } else { v }
        };
        let (r1, r1o, r2, r2o, r3, r3o, pto) = (h(1), h(2), h(3), h(4), h(5), h(6), h(7));
        let name_part = if include_name { format!(",{emp_name}") } else { String::new() };
        let mut add = String::new();
        if !r1.is_empty() || !r1o.is_empty() || !pto.is_empty() {
            add += &format!("{co},{batch},{file_num}{name_part},,{r1},{r1o}");
            if pto_visible {
                if pto.is_empty() {
                    add += ",,";
                } else {
                    add += &format!(",PTO,{pto}");
                }
            }
            add += "\r\n";
        }
        if !r2.is_empty() || !r2o.is_empty() {
            add += &format!("{co},{batch},{file_num}{name_part},2,{r2},{r2o}\r\n");
        }
        if !r3.is_empty() || !r3o.is_empty() {
            add += &format!("{co},{batch},{file_num}{name_part},3,{r3},{r3o}\r\n");
        }
        if add.is_empty() {
            warns += &format!("{ind}No clocked hours.\r\n");
        } else {
            out += &add;
        }
        // ADP's allowed characters: 32 to 122 except 92, plus CR and LF between rows.
        for ch in add.encode_utf16() {
            let c = ch as u32;
            if (32..=122).contains(&c) && c != 92 || c == 10 || c == 13 {
                continue;
            }
            errs += &format!("Invalid character found (ASCII={c}): {}.\r\n", String::from_utf16_lossy(&[ch]));
        }
        if !errs.is_empty() {
            errors += &format!("{}:\r\n{errs}\r\n", names(r.employee_num));
        }
        if !warns.is_empty() {
            warnings += &format!("{}:\r\n{warns}\r\n", names(r.employee_num));
        }
    }
    (out, errors, warnings)
}

/// GenerateFileSuffix: the first two-character suffix (00, 01 ... ZZ) whose file doesn't exist yet in the folder.
pub fn adp_file_suffix(folder: &std::path::Path, base: &str) -> String {
    let digit = |d: usize| if d < 10 { char::from(b'0' + d as u8) } else { char::from(b'A' + (d - 10) as u8) };
    for i in 0..1297usize {
        let suffix = format!("{}{}", if i / 36 < 10 { (i / 36).to_string() } else { digit(i / 36).to_string() }, digit(i % 36));
        if !folder.join(format!("{base}{suffix}.CSV")).exists() {
            return suffix;
        }
    }
    "NamingError".into()
}

/// A row of the time card Manage window.
#[derive(Clone, Debug)]
pub struct ManageRow {
    pub employee_num: i64,
    pub cells: Vec<String>,
    /// GetTimeCardManage's own values: PayrollID, first and last name, the nine hour totals (total, rate 1, rate 1
    /// overtime, rate 2, rate 2 overtime, rate 3, rate 3 overtime, PTO, protected leave; None for a row of clock
    /// event errors, whose columns are blank) and the note.
    pub payroll_id: String,
    pub first: String,
    pub last: String,
    pub hours: Option<[f64; 9]>,
    pub note: String,
}

impl Session {
    /// The pay periods and today's (FormTimeCardManage's load).
    pub fn time_manage_periods(&mut self) -> Result<(Vec<PayPeriod>, usize)> {
        let periods = self.db.select::<PayPeriod>("ORDER BY DateStart", ())?;
        if periods.is_empty() {
            return fail("At least one pay period needs to exist before you can manage time cards.");
        }
        let i = Self::pay_period_for(&periods, self.today());
        Ok((periods, i))
    }

    /// ClockEvents.GetTimeCardManage and FillMain: each employee's hours for the pay period, split into rates 1-3
    /// and overtime by week, PTO, protected leave and the note (or the clock event errors).
    pub fn time_manage_rows(&mut self, p: &PayPeriod) -> Result<Vec<ManageRow>> {
        let sel = self.time_manage_clinics()?.1;
        self.time_manage_rows_for(p, sel)
    }

    /// FormTimeCardManage's clinic box (clinics on): All (unless the user is restricted), Headquarters and the
    /// user's clinics, starting on the current clinic. Empty without clinics.
    pub fn time_manage_clinics(&mut self) -> Result<(Vec<(i64, String)>, i64)> {
        if !crate::clinics::enabled(&mut self.db)? {
            return Ok((vec![], crate::clinics_setup::ALL));
        }
        let user = self.user.clone();
        let (list, _) = crate::clinics_setup::picker(&mut self.db, &user, !user.clinic_is_restricted, true, "Headquarters")?;
        Ok((list, crate::clinics::current()))
    }

    /// The rows for the clinic box's pick: All reads every clinic's clock events; headquarters or a clinic reads
    /// that clinic's, and shows employees with none only when they belong to it (Employees.GetEmpsForClinic).
    pub fn time_manage_rows_for(&mut self, p: &PayPeriod, clinic_sel: i64) -> Result<Vec<ManageRow>> {
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let (clinic_num, is_all) = if !clinics_on {
            (0, true)
        } else if self.user.clinic_is_restricted {
            (clinic_sel, false)
        } else if clinic_sel == crate::clinics_setup::ALL {
            (0, true)
        } else {
            (clinic_sel.max(0), false)
        };
        let for_clinic: Vec<i64> = if is_all { vec![] } else { crate::clinics_setup::emps_for_clinic(&mut self.db, clinic_num, false, false)?.into_iter().map(|e| e.employee_num).collect() };
        let clinic_sql = if is_all { String::new() } else { format!(" AND ClinicNum = {clinic_num}") };
        // FillMain's own format: decimal hours always show (0.00 too); colon formats blank zero.
        let decimal = self.db.pref("TimeCardsUseDecimalInsteadOfColon")?.as_deref() == Some("1");
        let seconds = self.db.pref("TimeCardShowSeconds")?.as_deref() == Some("1");
        let fmt = move |t: Duration| if decimal { hours_n(t) } else if seconds { hmmss(t) } else { hmm(t) };
        let (start, stop) = (p.date_start, p.date_stop);
        let emps = self.db.select::<Employee>("WHERE IsHidden=0 ORDER BY LName,Fname", ())?;
        let first = weekday_of(self.db.pref("TimeCardOvertimeFirstDayOfWeek")?.and_then(|x| x.parse().ok()).unwrap_or(0));
        // WeekStartHelper.
        let mut weeks: Vec<NaiveDate> = vec![];
        for i in 0..7 {
            if (start - Duration::days(i)).weekday() == first {
                weeks.push(start - Duration::days(i));
                break;
            }
        }
        while weeks.last().is_some_and(|w| *w + Duration::days(7) < stop) {
            let w = *weeks.last().unwrap();
            weeks.push(w + Duration::days(7));
        }
        let range = (start.format("%Y-%m-%d").to_string(), (stop + Duration::days(1)).format("%Y-%m-%d").to_string(), stop.format("%Y-%m-%d").to_string());
        let events = self.db.select::<ClockEvent>(&format!("WHERE TimeDisplayed1 >= ? AND TimeDisplayed1 < ?{clinic_sql} AND (ClockStatus = 0 OR ClockStatus = 1) ORDER BY TimeDisplayed1"), (range.0.clone(), range.1.clone()))?;
        let adjusts = self.db.select::<TimeAdjust>(&format!("WHERE DATE(TimeEntry) >= ? AND DATE(TimeEntry) <= ?{clinic_sql} ORDER BY TimeEntry"), (range.0.clone(), range.2.clone()))?;
        let notes = self.db.select::<TimeAdjust>("WHERE TimeEntry = ? AND isAuto=0 AND RegHours='00:00:00' AND OTimeHours='00:00:00' AND PtoHours='00:00:00'", (start.and_hms_opt(0, 0, 0).unwrap().format("%Y-%m-%d %H:%M:%S").to_string(),))?;
        let neg1 = Duration::hours(-1);
        let mut out = vec![];
        for e in emps {
            let evs: Vec<&ClockEvent> = events.iter().filter(|c| c.employee_num == e.employee_num).collect();
            let adjs: Vec<&TimeAdjust> = adjusts.iter().filter(|a| a.employee_num == e.employee_num).collect();
            if evs.is_empty() && adjs.is_empty() && !is_all && !for_clinic.contains(&e.employee_num) {
                continue;
            }
            let name = format!("{}, {}", e.l_name, e.f_name);
            // ClockEvents.ValidatePayPeriod.
            let mut errs = String::new();
            for c in &evs {
                if c.time_displayed2.year() < 1880 {
                    errs += &format!("  {} : the employee did not clock out.\r\n", crate::format::short_date_raw(c.time_displayed1.date()));
                } else if c.time_displayed1.date() != c.time_displayed2.date() {
                    errs += &format!("  {} : entry spans multiple days.\r\n", crate::format::short_date_raw(c.time_displayed1.date()));
                }
            }
            if !errs.is_empty() {
                let mut cells = vec![name];
                cells.extend(std::iter::repeat_n(fmt(Duration::zero()), 9));
                let note = format!("Clock event errors :\r\n{errs}").trim().to_string();
                cells.push(note.clone());
                out.push(ManageRow { employee_num: e.employee_num, cells, payroll_id: e.payroll_id.clone(), first: e.f_name.clone(), last: e.l_name.clone(), hours: None, note });
                continue;
            }
            let n = weeks.len();
            let (mut reg, mut ot, mut r2, mut r3) = (vec![Duration::zero(); n], vec![Duration::zero(); n], vec![Duration::zero(); n], vec![Duration::zero(); n]);
            let mut note = String::new();
            let mut week = 0;
            for (j, c) in evs.iter().enumerate() {
                for (k, w) in weeks.iter().enumerate() {
                    if c.time_displayed1 < (*w + Duration::days(7)).and_hms_opt(0, 0, 0).unwrap() {
                        week = k;
                        break;
                    }
                }
                if j == 0 {
                    note = c.note.clone();
                }
                reg[week] += c.time_displayed2 - c.time_displayed1;
                reg[week] += if c.adjust_is_overridden { c.adjust } else { c.adjust_auto };
                let o = if c.o_time_hours != neg1 { c.o_time_hours } else { c.o_time_auto };
                ot[week] += o;
                reg[week] -= o;
                r2[week] += if c.rate2_hours != neg1 { c.rate2_hours } else { c.rate2_auto };
                r3[week] += if c.rate3_hours != neg1 { c.rate3_hours } else { c.rate3_auto };
            }
            week = 0;
            for a in &adjs {
                if a.is_unpaid_protected_leave {
                    continue;
                }
                for (k, w) in weeks.iter().enumerate() {
                    if a.time_entry < (*w + Duration::days(7)).and_hms_opt(0, 0, 0).unwrap() {
                        week = k;
                        break;
                    }
                }
                reg[week] += a.reg_hours;
                ot[week] += a.o_time_hours;
            }
            let mut t = [0f64; 7];
            for j in 0..n {
                let rw = total_hours(reg[j]);
                let ow = total_hours(ot[j]);
                let tw = rw + ow;
                let (mut q1, mut q2) = (0.0, 0.0);
                if tw != 0.0 {
                    q2 = total_hours(r2[j]) / tw;
                    let q3 = total_hours(r3[j]) / tw;
                    q1 = 1.0 - q2 - q3;
                }
                let h1 = q1 * rw;
                let h2 = q2 * rw;
                let h3 = rw - h1 - h2;
                let o1 = q1 * ow;
                let o2 = q2 * ow;
                let o3 = tw - h1 - h2 - h3 - o1 - o2;
                for (k, v) in [tw, h1, o1, h2, o2, h3, o3].into_iter().enumerate() {
                    t[k] += v;
                }
            }
            let upl: f64 = adjs.iter().filter(|a| a.is_unpaid_protected_leave).map(|a| total_hours(a.reg_hours)).sum();
            let pto: f64 = adjs.iter().filter(|a| a.pto_def_num != 0).map(|a| total_hours(a.pto_hours)).sum();
            let mut cells = vec![name];
            for v in t.iter().chain([pto, upl].iter()) {
                cells.push(fmt(from_hours(*v)));
            }
            let pp_note = notes.iter().find(|x| x.employee_num == e.employee_num).map(|x| x.note.clone()).unwrap_or_default();
            let note = if pp_note.is_empty() { note } else { pp_note };
            cells.push(note.clone());
            let hours = [t[0], t[1], t[2], t[3], t[4], t[5], t[6], pto, upl];
            out.push(ManageRow { employee_num: e.employee_num, cells, payroll_id: e.payroll_id.clone(), first: e.f_name.clone(), last: e.l_name.clone(), hours: Some(hours), note });
        }
        Ok(out)
    }

    /// Daily Calcs and Weekly Calcs for the employees selected (all when none, after 24.3's question). The text is
    /// "Done." or the errors per employee.
    pub fn time_manage_calc(&mut self, p: &PayPeriod, employees: &[i64], weekly: bool) -> Result<String> {
        self.require(EnumPermType::TimecardsEditAll)?;
        if !weekly {
            // ValidateOvertimeRules for "All Employees" first.
            let rules = self.db.select::<TimeCardRule>("WHERE EmployeeNum = 0", ())?;
            if rules.iter().any(|r| r.after_time_of_day > Duration::zero() || r.before_time_of_day > Duration::zero()) && rules.iter().any(|r| r.over_hours_per_day > Duration::zero()) {
                return fail("Time card errors found for \"All Employees\":\r\n  Both a time of day rule and an over hours per day rule found. Only one or the other is allowed.\r\n");
            }
        }
        let mut errors = String::new();
        for n in employees {
            let Some(e) = self.db.select_one::<Employee>(*n)? else { continue };
            let r = if weekly { self.calculate_weekly_overtime(&e, p.date_start, p.date_stop) } else { self.calculate_daily_overtime(&e, p.date_start, p.date_stop) };
            if let Err(x) = r {
                errors += &format!("{}\r\n", x.0);
            }
        }
        Ok(if errors.is_empty() { "Done.".into() } else { format!("Time cards were not calculated for some Employees for the following reasons:\r\n{errors}") })
    }

    /// Clear Manual (TimeCardRules.ClearManual) for the employees selected.
    pub fn time_manage_clear_manual(&mut self, p: &PayPeriod, employees: &[i64]) -> Result<()> {
        for n in employees {
            for c in self.clock_simple_list(*n, p.date_start, p.date_stop)? {
                let mut x = c.clone();
                x.adjust = Duration::zero();
                x.adjust_is_overridden = false;
                x.o_time_hours = Duration::hours(-1);
                x.rate2_hours = Duration::hours(-1);
                x.rate3_hours = Duration::hours(-1);
                self.db.update(&x, &c)?;
            }
        }
        Ok(())
    }

    /// Clear Auto (TimeCardRules.ClearAuto): the calculated columns cleared and the automatic adjustments deleted.
    pub fn time_manage_clear_auto(&mut self, p: &PayPeriod, employees: &[i64]) -> Result<()> {
        let user = self.user.clone();
        for n in employees {
            for c in self.clock_simple_list(*n, p.date_start, p.date_stop)? {
                let mut x = c.clone();
                x.adjust_auto = Duration::zero();
                x.o_time_auto = Duration::zero();
                x.rate2_auto = Duration::zero();
                x.rate3_auto = Duration::zero();
                self.db.update(&x, &c)?;
            }
            let autos = self.db.select::<TimeAdjust>(
                "WHERE EmployeeNum = ? AND DATE(TimeEntry) >= ? AND DATE(TimeEntry) < ? AND IsAuto=1",
                (*n, p.date_start.format("%Y-%m-%d").to_string(), (p.date_stop + Duration::days(1)).format("%Y-%m-%d").to_string()),
            )?;
            for a in autos {
                self.db.execute("DELETE FROM timeadjust WHERE TimeAdjustNum = ?", (a.time_adjust_num,))?;
                let e = self.db.select_one::<Employee>(a.employee_num)?.unwrap_or_default();
                security_log::write(&mut self.db, &user, EnumPermType::TimeAdjustEdit, 0, &format!("Automatic Time Card Adjustments were cleared. Adjustment deleted for Employee: {}.", Self::emp_name_fl(&e)), 0)?;
            }
        }
        Ok(())
    }

    /// ClockEvents.GetSimpleList: every event (breaks too) in the range.
    fn clock_simple_list(&mut self, emp: i64, from: NaiveDate, to: NaiveDate) -> Result<Vec<ClockEvent>> {
        Ok(self.db.select::<ClockEvent>(
            "WHERE EmployeeNum = ? AND TimeDisplayed1 >= ? AND TimeDisplayed1 < ? ORDER BY TimeDisplayed1",
            (emp, from.format("%Y-%m-%d").to_string(), (to + Duration::days(1)).format("%Y-%m-%d").to_string()),
        )?)
    }
}
