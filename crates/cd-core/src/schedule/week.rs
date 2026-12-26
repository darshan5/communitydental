//! The appointment book's week view (ControlApptPanel with IsWeeklyView): the week around the selected date, starting
//! on Sunday or Monday (ApptWeekViewStartDay), each day drawn with the view's operatories side by side.
use super::Day;
use crate::{Result, Session};
use chrono::{Datelike, NaiveDate, TimeDelta, Weekday};

/// The days the week view shows, in order, and the week they belong to.
#[derive(Clone, Debug, Default)]
pub struct Week {
    /// DateStart and DateEnd: the whole week, even when some days are not shown.
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// The days shown (ListDayOfWeeks): all seven, or only the ones with providers scheduled or appointments booked when
    /// the view has OnlyScheduledProvDays.
    pub days: Vec<Day>,
}

impl Week {
    /// DayOfWeekIdxToInt: the shown day's offset from the week's start.
    pub fn offset(&self, idx: usize) -> i64 {
        self.days.get(idx).map_or(0, |d| (d.date - self.start).num_days())
    }

    /// The first shown day, for what every day shares (increment, rows, colors, operatories).
    pub fn first(&self) -> Option<&Day> {
        self.days.first()
    }
}

/// IsWeeklyView.set / DateSelected.set: back to Sunday, or to Monday when the week starts on Monday.
pub fn week_start(date: NaiveDate, monday: bool) -> NaiveDate {
    let back = date.weekday().num_days_from_sunday() as i64;
    let sunday = date - TimeDelta::days(back);
    if !monday {
        return sunday;
    }
    if date.weekday() == Weekday::Sun { sunday - TimeDelta::days(6) } else { sunday + TimeDelta::days(1) }
}

impl Session {
    /// Whether ApptWeekViewStartDay is Monday (1).
    pub fn week_starts_monday(&mut self) -> Result<bool> {
        Ok(self.db.pref("ApptWeekViewStartDay")?.and_then(|v| v.trim().parse::<i64>().ok()) == Some(1))
    }

    /// The week view's data: each day of the week as the book draws it. In week view an appointment view's
    /// OnlyScheduledProvs is ignored (ApptViewItemL.FillForApptView), so every day has the view's operatories.
    pub fn schedule_week(&mut self, date: NaiveDate, view: Option<i64>) -> Result<Week> {
        let monday = self.week_starts_monday()?;
        let start = week_start(date, monday);
        let end = start + TimeDelta::days(6);
        let mut days = Vec::with_capacity(7);
        for i in 0..7 {
            days.push(self.schedule(start + TimeDelta::days(i), view)?);
        }
        let only_days = match days.first().map(|d| d.view).filter(|v| *v != 0) {
            Some(v) => self.db.select::<cd_model::ApptView>("WHERE ApptViewNum = ?", (v,))?.first().is_some_and(|v| v.only_scheduled_prov_days),
            None => false,
        };
        if only_days {
            // RedrawAsNeeded: the days of the week with a provider schedule, plus the days with an appointment in an
            // operatory shown.
            let fmt = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
            let scheduled: Vec<NaiveDate> = self
                .db
                .rows("SELECT DISTINCT SchedDate FROM schedule WHERE SchedType = 1 AND SchedDate BETWEEN ? AND ?", (fmt(start), fmt(end)))?
                .iter()
                .map(|r| r[0].as_date())
                .collect();
            days.retain(|d| scheduled.contains(&d.date) || !d.blocks.is_empty());
        }
        Ok(Week { start, end, days })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_start_on_sunday_or_monday() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        // Wednesday 2026-12-23.
        assert_eq!(week_start(d(2026, 12, 23), false), d(2026, 12, 20));
        assert_eq!(week_start(d(2026, 12, 23), true), d(2026, 12, 21));
        // A Sunday goes back to the Monday before it when the week starts on Monday.
        assert_eq!(week_start(d(2026, 12, 27), false), d(2026, 12, 27));
        assert_eq!(week_start(d(2026, 12, 27), true), d(2026, 12, 21));
        assert_eq!(week_start(d(2026, 12, 21), true), d(2026, 12, 21));
    }
}
