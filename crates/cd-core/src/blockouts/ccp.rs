//! FormBlockoutCutCopyPaste: Copy Day / Copy Week to the window's clipboard, Paste and Repeat (Schedules.CopyBlockouts)
//! and Clear Day, for the clinic with clinics on (Schedules.ClearBlockoutsForClinic) or the whole day without.
use super::{Blockout, BlockoutAction};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate, Weekday};

/// The window's static clipboard: the copied dates and the view they were copied in (a different view clears it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockoutClip {
    pub start: Option<NaiveDate>,
    pub end: Option<NaiveDate>,
    pub view_num: i64,
}

impl BlockoutClip {
    /// FormBlockoutCutCopyPaste_Load: a different view than last time empties the clipboard.
    pub fn open_for_view(&mut self, view_num: i64) {
        if view_num != self.view_num {
            self.start = None;
            self.end = None;
        }
        self.view_num = view_num;
    }

    /// FillClipboard's text.
    pub fn text(&self) -> String {
        match (self.start, self.end) {
            (Some(s), Some(e)) if s == e => crate::format::short_date_raw(s),
            (Some(s), Some(e)) => format!("{}-{}", crate::format::short_date_raw(s), crate::format::short_date_raw(e)),
            _ => String::new(),
        }
    }

    /// Copy Day.
    pub fn copy_day(&mut self, date: NaiveDate) {
        self.start = Some(date);
        self.end = Some(date);
    }

    /// Copy Week: from Monday (Sunday goes back to the Monday before), five days or seven with weekends.
    pub fn copy_week(&mut self, date: NaiveDate, weekend: bool) {
        let start = week_monday(date);
        self.start = Some(start);
        self.end = Some(start + Duration::days(if weekend { 6 } else { 4 }));
    }
}

/// Is the date a Saturday or Sunday (the window checks Include Weekends for those).
pub fn is_weekend(d: NaiveDate) -> bool {
    matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

fn week_monday(d: NaiveDate) -> NaiveDate {
    if d.weekday() == Weekday::Sun {
        d - Duration::days(6)
    } else {
        d - Duration::days(d.weekday().num_days_from_sunday() as i64 - 1)
    }
}

/// DateTools.AddWeekDays.
fn add_week_days(d: NaiveDate, n: i64) -> NaiveDate {
    let mut add = 0;
    let mut i = 0;
    while i < n {
        add += 1;
        if is_weekend(d + Duration::days(add)) {
            continue;
        }
        i += 1;
    }
    d + Duration::days(add)
}

fn ds(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

impl Session {
    /// RefreshAndFill: the schedules with their operatories.
    fn ccp_fill(&mut self, list: Vec<Schedule>) -> Result<Vec<Blockout>> {
        let mut out: Vec<Blockout> = list.into_iter().map(|s| Blockout { sched: s, ops: vec![] }).collect();
        if out.is_empty() {
            return Ok(out);
        }
        let ids = out.iter().map(|b| b.sched.schedule_num.to_string()).collect::<Vec<_>>().join(",");
        for r in self.db.rows_text(&format!("SELECT ScheduleNum,OperatoryNum FROM scheduleop WHERE ScheduleNum IN({ids})"))? {
            if let Some(b) = out.iter_mut().find(|b| b.sched.schedule_num == r[0].as_i64()) {
                b.ops.push(r[1].as_i64());
            }
        }
        Ok(out)
    }

    /// A schedule query run as text (24.3's row order), each row then read with its proper types.
    fn ccp_text_schedules(&mut self, sql: &str) -> Result<Vec<Schedule>> {
        let nums: Vec<i64> = self.db.rows_text(sql)?.iter().map(|r| r[0].as_i64()).collect();
        let mut out = vec![];
        for n in nums {
            if let Some(s) = self.db.select_one::<Schedule>(n)? {
                out.push(s);
            }
        }
        Ok(out)
    }

    /// Clear Day: with clinics on, only the current clinic's operatories (Headquarters' with none chosen); without
    /// clinics, every blockout that day. The window asks first.
    pub fn blockout_clear_day_window(&mut self, date: NaiveDate) -> Result<()> {
        if !crate::clinics::enabled(&mut self.db)? {
            return self.blockout_clear_day(date);
        }
        let clinic = crate::clinics::current();
        self.blockout_clear_clinic(clinic, date)
    }

    /// The Clear Day question.
    pub fn blockout_clear_day_question(&mut self) -> Result<String> {
        if crate::clinics::enabled(&mut self.db)? {
            let c = crate::clinics::current();
            let abbr = if c == 0 { "Headquarters".to_string() } else { crate::clinics::abbr(&mut self.db, c)? };
            return Ok(format!("Clear all blockouts for day for clinic: {abbr}?\r\n(This may include blockouts not shown in the current appointment view)"));
        }
        Ok("Clear all blockouts for day? (This may include blockouts not shown in the current appointment view)".into())
    }

    /// Schedules.ClearBlockoutsForClinic plus its log entry: the clinic's visible operatories taken off that day's
    /// blockouts, the blockouts left without operatories deleted, one operatory signal per removed link.
    pub fn blockout_clear_clinic(&mut self, clinic_num: i64, date: NaiveDate) -> Result<()> {
        let day: Vec<i64> = self.db.select::<Schedule>("WHERE SchedDate = ?", (ds(date),))?.into_iter().filter(|s| s.sched_type == ScheduleType::Blockout).map(|s| s.schedule_num).collect();
        let ops: Vec<i64> = self.db.select::<Operatory>("WHERE IsHidden = 0 AND ClinicNum = ? ORDER BY ItemOrder", (clinic_num,))?.iter().map(|o| o.operatory_num).collect();
        let mut links = vec![];
        if !day.is_empty() {
            let ids = day.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            for r in self.db.rows_text(&format!("SELECT * FROM scheduleop WHERE ScheduleNum IN ({ids})"))? {
                if ops.contains(&r[2].as_i64()) {
                    links.push((r[0].as_i64(), r[1].as_i64(), r[2].as_i64()));
                }
            }
        }
        if !links.is_empty() {
            let ids = links.iter().map(|l| l.0.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM scheduleop WHERE ScheduleOpNum IN({ids})"), ())?;
        }
        self.ccp_delete_orphans(&links.iter().map(|l| l.1).collect::<Vec<_>>())?;
        for l in &links {
            let mut s = Signalod { i_type: InvalidType::Schedules, date_viewing: date, f_key: l.2, f_key_type: "Operatory".into(), ..Default::default() };
            self.db.insert(&mut s)?;
        }
        self.blockout_log_clinic(BlockoutAction::Clear, None, date, 0, clinic_num)
    }

    /// Schedules.DeleteOrphanedBlockouts.
    fn ccp_delete_orphans(&mut self, nums: &[i64]) -> Result<()> {
        if nums.is_empty() {
            return Ok(());
        }
        let ids = nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let keep: Vec<i64> = self.db.rows(&format!("SELECT ScheduleNum FROM scheduleop WHERE ScheduleNum IN ({ids})"), ())?.iter().map(|r| r[0].as_i64()).collect();
        let del: Vec<String> = nums.iter().filter(|n| !keep.contains(n)).map(|n| n.to_string()).collect();
        if !del.is_empty() {
            self.db.execute(&format!("DELETE FROM schedule WHERE ScheduleNum IN ({})", del.join(",")), ())?;
        }
        Ok(())
    }

    /// Paste (repeat 1) and Repeat: the window's checks, then Schedules.CopyBlockouts. Ok(Some(message)) is the overlap
    /// message CopyBlockouts returns (the blockouts before it are inserted, the window stays open); Ok(None) closes.
    pub fn blockout_ccp_paste(&mut self, clip: &BlockoutClip, selected: NaiveDate, weekend: bool, replace: bool, repeat_text: Option<&str>) -> Result<Option<String>> {
        let repeat: i64 = match repeat_text {
            None => 1,
            Some(t) => match t.trim().parse::<i32>() {
                Ok(n) => n as i64,
                Err(_) => return fail("Please fix number box first."),
            },
        };
        let (Some(copy_start), Some(copy_end)) = (clip.start, clip.end) else { return fail("Please copy a selection to the clipboard first.") };
        if is_weekend(selected) && !weekend {
            return fail("You must check 'Include Weekends' if you would like to paste into weekends.");
        }
        let is_week = copy_start != copy_end;
        let (sel_start, sel_end) = if is_week {
            let s = week_monday(selected);
            (s, s + (copy_end - copy_start))
        } else {
            (selected, selected)
        };
        if sel_start == copy_start && repeat == 1 {
            return fail("Not allowed to paste back onto the same date as is on the clipboard.");
        }
        self.blockout_copy_blockouts(clip.view_num, is_week, weekend, replace, copy_start, copy_end, sel_start, sel_end, repeat)
    }

    /// Schedules.CopyBlockouts.
    #[allow(clippy::too_many_arguments)]
    pub fn blockout_copy_blockouts(&mut self, view_num: i64, is_week: bool, weekend: bool, replace: bool, copy_start: NaiveDate, copy_end: NaiveDate, sel_start: NaiveDate, sel_end: NaiveDate, repeat: i64) -> Result<Option<String>> {
        let (op_nums, _) = self.view_ops_provs(view_num)?;
        let mut to_copy = vec![];
        if !op_nums.is_empty() {
            let ops = op_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            let list = self.ccp_text_schedules(&format!(
                "SELECT * FROM schedule WHERE SchedType={} AND SchedDate BETWEEN '{}' AND '{}' AND ScheduleNum IN (SELECT ScheduleNum FROM scheduleop WHERE OperatoryNum IN({ops}))",
                ScheduleType::Blockout.0,
                ds(copy_start),
                ds(copy_end)
            ))?;
            to_copy = self.ccp_fill(list)?;
        }
        let dont_copy: Vec<i64> = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0", (DefCat::BlockoutTypes.0,))?.into_iter().filter(|d| d.item_value.contains("DC")).map(|d| d.def_num).collect();
        to_copy.retain(|b| !dont_copy.contains(&b.sched.blockout_type));
        let week_delta = if is_week { (sel_start - copy_start).num_days() / 7 } else { 0 };
        let date_end = if is_week {
            sel_end + Duration::days((repeat - 1) * 7)
        } else if weekend {
            sel_end + Duration::days(repeat - 1)
        } else {
            add_week_days(sel_end, repeat - 1)
        };
        let mut possible: Vec<Blockout> = vec![];
        if replace {
            self.ccp_clear_blockouts(sel_start, date_end, &op_nums, weekend)?;
        } else if !op_nums.is_empty() {
            let ops = op_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            let list = self.ccp_text_schedules(&format!(
                "SELECT schedule.* FROM schedule INNER JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum AND scheduleop.OperatoryNum IN ({ops}) WHERE SchedDate BETWEEN '{}' AND '{}' AND SchedType={} GROUP BY schedule.ScheduleNum",
                ds(sel_start),
                ds(date_end),
                ScheduleType::Blockout.0
            ))?;
            possible = self.ccp_fill(list)?;
        } else {
            let list = self.db.select::<Schedule>(&format!("WHERE SchedDate BETWEEN ? AND ? AND SchedType = {}", ScheduleType::Blockout.0), (ds(sel_start), ds(date_end)))?;
            possible = self.ccp_fill(list)?;
        }
        let mut new_list: Vec<Blockout> = vec![];
        let mut day_delta = 0i64;
        for r in 0..repeat {
            for c in &to_copy {
                let mut b = c.clone();
                b.sched.schedule_num = 0;
                b.sched.sched_date = if is_week { b.sched.sched_date + Duration::days((week_delta + r) * 7) } else { sel_start + Duration::days(day_delta) };
                if !replace && ccp_overlaps(&b, &possible) {
                    self.ccp_insert(&mut new_list)?;
                    return Ok(Some(format!(
                        "A blockout overlaps with an existing blockout. Could not paste the blockout on {} {}",
                        crate::format::short_date_raw(b.sched.sched_date),
                        crate::schedule_setup::short_tod(b.sched.start_time)
                    )));
                }
                new_list.push(b);
            }
            if !weekend && (sel_start + Duration::days(day_delta)).weekday() == Weekday::Fri {
                day_delta += 3;
            } else {
                day_delta += 1;
            }
        }
        self.ccp_insert(&mut new_list)?;
        let mut names = vec![];
        for o in &op_nums {
            names.push(self.op_name(*o)?);
        }
        let mut log = format!("Blockouts for operatories {} copied from {} ", names.join(", "), crate::format::short_date_raw(copy_start));
        if copy_start != copy_end {
            log += &format!("through {} ", crate::format::short_date_raw(copy_end));
        }
        if repeat > 1 {
            log += &format!("and pasted from {} until", crate::format::short_date_raw(sel_start));
        } else {
            log += "and pasted to";
        }
        log += &format!(" {}", crate::format::short_date_raw(date_end));
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::Blockouts, 0, &log, 0)?;
        Ok(None)
    }

    /// Schedules.Insert(validate: false, hasSignal: true, list): the schedules, today's signals, then every operatory link.
    fn ccp_insert(&mut self, list: &mut [Blockout]) -> Result<()> {
        for b in list.iter_mut() {
            b.sched.schedule_num = 0;
            self.db.insert(&mut b.sched)?;
        }
        self.set_invalid_sched(list)?;
        for b in list.iter() {
            for o in &b.ops {
                let mut so = ScheduleOp { schedule_num: b.sched.schedule_num, operatory_num: *o, ..Default::default() };
                self.db.insert(&mut so)?;
            }
        }
        Ok(())
    }

    /// Schedules.ClearBlockouts: the view's operatories taken off the range's blockouts (weekdays only without
    /// weekends), orphans deleted, one operatory signal per removed link.
    fn ccp_clear_blockouts(&mut self, start: NaiveDate, end: NaiveDate, ops: &[i64], weekend: bool) -> Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        let mut sql = format!(
            "SELECT schedule.ScheduleNum,scheduleop.ScheduleOpNum,schedule.SchedDate,scheduleop.OperatoryNum FROM schedule INNER JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum WHERE schedule.SchedType={} AND schedule.SchedDate BETWEEN ? AND ? ",
            ScheduleType::Blockout.0
        );
        if !weekend {
            sql += "AND DAYOFWEEK(schedule.SchedDate) BETWEEN 2 AND 6 ";
        }
        sql += &format!("AND scheduleop.OperatoryNum IN({})", ops.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        let rows = self.db.rows(&sql, (ds(start), ds(end)))?;
        if rows.is_empty() {
            return Ok(());
        }
        let ids = rows.iter().map(|r| r[1].as_i64().to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("DELETE FROM scheduleop WHERE ScheduleOpNum IN ({ids})"), ())?;
        let mut nums: Vec<i64> = vec![];
        for r in &rows {
            if !nums.contains(&r[0].as_i64()) {
                nums.push(r[0].as_i64());
            }
        }
        self.ccp_delete_orphans(&nums)?;
        for r in &rows {
            let date = r[2].as_date();
            let mut s = Signalod { i_type: InvalidType::Schedules, date_viewing: date, f_key: r[3].as_i64(), f_key_type: "Operatory".into(), ..Default::default() };
            self.db.insert(&mut s)?;
        }
        Ok(())
    }
}

/// Schedules.Overlaps against the given list (same type and provider, a shared operatory, the same day, the times).
fn ccp_overlaps(b: &Blockout, list: &[Blockout]) -> bool {
    list.iter().any(|x| {
        x.sched.sched_type == b.sched.sched_type
            && x.sched.prov_num == b.sched.prov_num
            && x.sched.schedule_num != b.sched.schedule_num
            && (x.sched.sched_type != ScheduleType::Blockout || b.ops.iter().any(|o| x.ops.contains(o)))
            && x.sched.sched_date == b.sched.sched_date
            && b.sched.stop_time > x.sched.start_time
            && b.sched.start_time < x.sched.stop_time
    })
}
