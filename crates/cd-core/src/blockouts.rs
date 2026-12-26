//! Blockouts on the appointment book: the right-click Blockout menu (Add, Edit, Cut, Copy, Paste, Delete, Clear for the
//! day or the operatory) and FormScheduleBlockEdit, with Schedules.Insert / Update / Delete / Overlaps, the schedule
//! signals (Signalods.SetInvalidSched) and Schedules.BlockoutLogHelper's log entries, as 24.3 does them.
use crate::schedule_setup::{parse_clock, short_tod};
use crate::security_log;
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Duration, NaiveDate, NaiveDateTime};

mod ccp;
pub use ccp::{is_weekend, BlockoutClip};

/// A blockout and its operatories (Schedule.Ops).
#[derive(Clone, Debug, Default)]
pub struct Blockout {
    pub sched: Schedule,
    pub ops: Vec<i64>,
}

/// FormScheduleBlockEdit's state.
#[derive(Clone, Debug, Default)]
pub struct BlockoutEdit {
    pub b: Blockout,
    pub is_new: bool,
    /// The blockout types offered (all, or only the "do not copy" / "no schedule" ones without the Blockouts permission).
    pub types: Vec<Def>,
    pub type_index: usize,
    /// The operatories offered and which are chosen.
    pub op_list: Vec<Operatory>,
    pub op_selected: Vec<bool>,
    pub start: String,
    pub stop: String,
    pub note: String,
    /// The time choices of both combos (7:00 AM every half hour).
    pub times: Vec<String>,
}

/// The Blockout menu's items for a right-click (ContrApptPanel_ApptMainAreaRightClicked).
#[derive(Clone, Debug, Default)]
pub struct BlockoutMenu {
    /// The blockout under the click (the first, when several overlap).
    pub clicked: Option<Blockout>,
    /// More than one blockout covers the slot (24.3's fading notice).
    pub multiple: bool,
    pub edit: bool,
    pub cut: bool,
    pub copy: bool,
    pub paste: bool,
    pub delete: bool,
    /// Clear for the day / the operatory and Cut-Copy-Paste need the Blockouts permission.
    pub clear: bool,
    /// Clinics on: Clear for the day becomes Clear for the clinic (24.3's menu).
    pub clinics: bool,
}

/// What Save did.
#[derive(Debug, PartialEq, Eq)]
pub enum BlockoutSave {
    Done,
    /// The replace-existing question (OK deletes the overlapping blockouts).
    Ask(String),
}

/// The blockout actions BlockoutLogHelper words.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockoutAction {
    Create,
    Edit,
    Cut,
    Delete,
    Paste,
    Clear,
}

/// ControlApptPanel.RoundTimeDown: the time down to the book's increment.
pub fn round_time_down(t: Duration, min_per_incr: i64) -> Duration {
    let m = t.num_minutes();
    let incr = min_per_incr.max(1);
    Duration::minutes(m - m % incr)
}

impl Session {
    /// The blockout types the menu passes to the edit window: all of them, or only those marked "do not copy" or "no
    /// schedule" for a user without the Blockouts permission.
    fn blockout_types_for_user(&mut self) -> Result<Vec<Def>> {
        let mut list = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BlockoutTypes.0,))?;
        if !self.has_permission(EnumPermType::Blockouts)? {
            list.retain(|d| d.item_value.contains("DC") || d.item_value.contains("NS"));
        }
        Ok(list)
    }

    fn blockout_ops(&mut self, num: i64) -> Result<Vec<i64>> {
        Ok(self.db.rows("SELECT OperatoryNum FROM scheduleop WHERE ScheduleNum = ?", (num,))?.iter().map(|r| r[0].as_i64()).collect())
    }

    /// Schedules.GetDayList with the operatories (RefreshAndFill).
    fn day_schedules(&mut self, date: NaiveDate) -> Result<Vec<Blockout>> {
        let list = self.db.select::<Schedule>("WHERE SchedDate = ?", (date.format("%Y-%m-%d").to_string(),))?;
        let mut out = vec![];
        for s in list {
            let ops = self.blockout_ops(s.schedule_num)?;
            out.push(Blockout { sched: s, ops });
        }
        Ok(out)
    }

    /// The day's blockouts (for the book's right-click).
    pub fn blockouts_for_day(&mut self, date: NaiveDate) -> Result<Vec<Blockout>> {
        Ok(self.day_schedules(date)?.into_iter().filter(|b| b.sched.sched_type == ScheduleType::Blockout && b.sched.prov_num == 0).collect())
    }

    /// GetClickedBlockout: the blockout in the clicked operatory covering the clicked time.
    pub fn blockout_at(&mut self, at: NaiveDateTime, op: i64) -> Result<Option<Blockout>> {
        let t = at.time() - chrono::NaiveTime::MIN;
        Ok(self.blockouts_for_day(at.date())?.into_iter().find(|b| b.ops.contains(&op) && b.sched.start_time <= t && t < b.sched.stop_time))
    }

    /// The Blockout menu's enabled items for a right-click at a time in an operatory.
    pub fn blockout_menu(&mut self, at: NaiveDateTime, op: i64, has_clip: bool) -> Result<BlockoutMenu> {
        let perm = self.has_permission(EnumPermType::Blockouts)?;
        let t = at.time() - chrono::NaiveTime::MIN;
        let hits: Vec<Blockout> = self.blockouts_for_day(at.date())?.into_iter().filter(|b| b.sched.start_time <= t && t < b.sched.stop_time && b.ops.contains(&op)).collect();
        let mut m = BlockoutMenu { clear: perm, clinics: crate::clinics::enabled(&mut self.db)?, ..Default::default() };
        match hits.last() {
            Some(last) => {
                let flags = self.db.select_one::<Def>(last.sched.blockout_type)?.map(|d| d.item_value).unwrap_or_default();
                m.edit = true;
                m.copy = true;
                m.cut = true;
                m.delete = true;
                if flags.contains("DC") {
                    m.cut = false;
                    m.copy = false;
                } else if flags.contains("NS") {
                    if !perm {
                        m.cut = false;
                        m.copy = false;
                    }
                } else if !perm {
                    m.edit = false;
                    m.copy = false;
                    m.cut = false;
                    m.delete = false;
                }
                m.multiple = hits.len() > 1;
                // GetClickedBlockout picks the first that covers the slot.
                m.clicked = hits.first().cloned();
            }
            None => m.paste = has_clip,
        }
        Ok(m)
    }

    /// Schedules.Overlaps: the same type's schedules that day which share an operatory and overlap in time.
    fn blockout_overlaps(&mut self, b: &Blockout) -> Result<Vec<i64>> {
        Ok(self
            .day_schedules(b.sched.sched_date)?
            .into_iter()
            .filter(|x| x.sched.sched_type == b.sched.sched_type && x.sched.prov_num == b.sched.prov_num)
            .filter(|x| x.sched.schedule_num != b.sched.schedule_num)
            .filter(|x| x.sched.sched_type != ScheduleType::Blockout || b.ops.iter().any(|o| x.ops.contains(o)))
            .filter(|x| b.sched.stop_time > x.sched.start_time && b.sched.start_time < x.sched.stop_time)
            .map(|x| x.sched.schedule_num)
            .collect())
    }

    /// Schedules.IsAppointmentBlocking: the type is marked "no schedule".
    fn blockout_type_blocking(&mut self, def_num: i64) -> Result<bool> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0", (DefCat::BlockoutTypes.0,))?.iter().any(|d| d.def_num == def_num && d.item_value.contains("NS")))
    }

    /// Signalods.SetInvalidSched for schedules: today's only, one signal per operatory, then one per provider.
    pub(crate) fn set_invalid_sched(&mut self, list: &[Blockout]) -> Result<()> {
        let today = chrono::Local::now().date_naive();
        let server = self.db.now()?.date();
        let is_today = |d: NaiveDate| d == today || d == server;
        let mut sigs = vec![];
        for b in list.iter().filter(|b| is_today(b.sched.sched_date)) {
            for o in &b.ops {
                sigs.push(Signalod { i_type: InvalidType::Schedules, date_viewing: b.sched.sched_date, f_key: *o, f_key_type: "Operatory".into(), ..Default::default() });
            }
        }
        for b in list.iter().filter(|b| b.sched.prov_num > 0 && is_today(b.sched.sched_date)) {
            sigs.push(Signalod { i_type: InvalidType::Schedules, date_viewing: b.sched.sched_date, f_key: b.sched.prov_num, f_key_type: "Provider".into(), ..Default::default() });
        }
        if sigs.len() > 1000 {
            sigs = vec![Signalod { i_type: InvalidType::Schedules, f_key_type: "Undefined".into(), ..Default::default() }];
        }
        for mut s in sigs {
            self.db.insert(&mut s)?;
        }
        Ok(())
    }

    /// Signalods.SetInvalidSched(date): one signal for the date.
    fn set_invalid_sched_date(&mut self, date: NaiveDate) -> Result<()> {
        let mut s = Signalod { i_type: InvalidType::Schedules, date_viewing: date, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut s)?;
        Ok(())
    }

    /// Schedules.Validate.
    fn sched_validate(s: &Schedule) -> Result<()> {
        if s.stop_time > Duration::days(1) || s.start_time > s.stop_time {
            return fail("Stop time must be later than start time.");
        }
        if s.start_time + Duration::minutes(5) > s.stop_time && s.status == SchedStatus::Open {
            return fail("Stop time cannot be the same as the start time.");
        }
        Ok(())
    }

    /// Schedules.Insert(schedule, validate): the row, its signals, then its operatories.
    fn sched_insert(&mut self, b: &mut Blockout) -> Result<()> {
        Self::sched_validate(&b.sched)?;
        b.sched.schedule_num = 0;
        self.db.insert(&mut b.sched)?;
        self.set_invalid_sched(std::slice::from_ref(b))?;
        for o in &b.ops {
            let mut so = ScheduleOp { schedule_num: b.sched.schedule_num, operatory_num: *o, ..Default::default() };
            self.db.insert(&mut so)?;
        }
        Ok(())
    }

    /// Schedules.Update(schedule): the row, its operatories replaced, the signals.
    fn sched_update(&mut self, b: &Blockout) -> Result<()> {
        Self::sched_validate(&b.sched)?;
        let old = self.db.select_one::<Schedule>(b.sched.schedule_num)?.unwrap_or_default();
        self.db.update(&b.sched, &old)?;
        self.db.execute("DELETE FROM scheduleop WHERE ScheduleNum = ?", (b.sched.schedule_num,))?;
        self.set_invalid_sched(std::slice::from_ref(b))?;
        for o in &b.ops {
            let mut so = ScheduleOp { schedule_num: b.sched.schedule_num, operatory_num: *o, ..Default::default() };
            self.db.insert(&mut so)?;
        }
        Ok(())
    }

    /// Schedules.Delete(schedule, true).
    fn sched_delete(&mut self, b: &Blockout) -> Result<()> {
        self.db.execute("DELETE FROM schedule WHERE ScheduleNum = ?", (b.sched.schedule_num,))?;
        self.db.execute("DELETE FROM scheduleop WHERE ScheduleNum = ?", (b.sched.schedule_num,))?;
        self.set_invalid_sched(std::slice::from_ref(b))
    }

    /// Schedules.DeleteMany: the schedules and their operatories, with their signals.
    fn sched_delete_nums(&mut self, nums: &[i64]) -> Result<()> {
        if nums.is_empty() {
            return Ok(());
        }
        let mut list = vec![];
        for n in nums {
            if let Some(s) = self.db.select_one::<Schedule>(*n)? {
                let ops = self.blockout_ops(*n)?;
                list.push(Blockout { sched: s, ops });
            }
        }
        let ids = nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("DELETE FROM schedule WHERE ScheduleNum IN({ids})"), ())?;
        self.db.execute(&format!("DELETE FROM scheduleop WHERE ScheduleNum IN({ids})"), ())?;
        self.set_invalid_sched(&list)
    }

    fn op_name(&mut self, op: i64) -> Result<String> {
        Ok(self.db.select_one::<Operatory>(op)?.map(|o| o.op_name).unwrap_or_default())
    }

    /// Schedules.BlockoutLogHelper: a Blockouts log entry for a blockout, or for a cleared day (and operatory).
    fn blockout_log(&mut self, action: BlockoutAction, b: Option<&Blockout>, date: NaiveDate, op: i64) -> Result<()> {
        self.blockout_log_clinic(action, b, date, op, -1)
    }

    /// BlockoutLogHelper with its clinicNum (-1 for none).
    fn blockout_log_clinic(&mut self, action: BlockoutAction, b: Option<&Blockout>, date: NaiveDate, op: i64, clinic_num: i64) -> Result<()> {
        let mut text = String::new();
        match b {
            None => text += "Blockouts ",
            Some(b) if b.sched.sched_type == ScheduleType::WebSchedASAP => text += "Blockout of type Web Schedule ASAP Blockout ",
            Some(b) => {
                let name = self.db.select_one::<Def>(b.sched.blockout_type)?.map(|d| d.item_name).unwrap_or_default();
                text += &format!("Blockout of type {name} ");
            }
        }
        text += match action {
            BlockoutAction::Create => "created for ",
            BlockoutAction::Edit => "edited to ",
            BlockoutAction::Cut => "cut from ",
            BlockoutAction::Delete => "deleted from ",
            BlockoutAction::Paste => "pasted to ",
            BlockoutAction::Clear => "cleared on ",
        };
        match b {
            None => {
                text += &format!("{} ", crate::format::short_date_raw(date));
                if op != 0 {
                    text += &format!("for operatory {}", self.op_name(op)?);
                }
                if clinic_num != -1 {
                    text += if op != 0 { "and clinic " } else { "for clinic " };
                    text += &if clinic_num == 0 { "Headquarters".to_string() } else { crate::clinics::desc(&mut self.db, clinic_num)? };
                }
            }
            Some(b) => {
                text += if b.ops.len() > 1 { "operatories " } else { "operatory " };
                let mut names = vec![];
                for o in &b.ops {
                    names.push(self.op_name(*o)?);
                }
                text += &names.join(", ");
                text += &format!(" on {} for {} - {}", crate::format::short_date_raw(b.sched.sched_date), short_tod(b.sched.start_time), short_tod(b.sched.stop_time));
            }
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Blockouts, 0, &text, 0)
    }

    fn blockout_edit_fill(&mut self, b: Blockout, is_new: bool, clinic_num: i64) -> Result<BlockoutEdit> {
        let types = self.blockout_types_for_user()?;
        if types.is_empty() {
            return fail("You must setup blockout types first in Setup-Definitions.");
        }
        let type_index = types.iter().position(|d| d.def_num == b.sched.blockout_type).unwrap_or(0);
        let clinics = crate::clinics::enabled(&mut self.db)?;
        let saved_ops = self.blockout_ops(b.sched.schedule_num)?;
        let mut op_list = vec![];
        let mut op_selected = vec![];
        for o in self.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())? {
            if clinics && clinic_num != 0 && o.clinic_num != clinic_num {
                continue;
            }
            op_selected.push(b.ops.contains(&o.operatory_num) || saved_ops.contains(&o.operatory_num));
            op_list.push(o);
        }
        let times = (0..24).map(|i| short_tod(Duration::hours(7) + Duration::minutes(30 * i))).collect();
        Ok(BlockoutEdit { start: short_tod(b.sched.start_time), stop: short_tod(b.sched.stop_time), note: b.sched.note.clone(), b, is_new, types, type_index, op_list, op_selected, times })
    }

    /// menuBlockAdd_Click: a new blockout an hour long at the clicked time (rounded down to the increment; the last hour
    /// of the day when clicked after 11 PM) in the clicked operatory.
    pub fn blockout_new(&mut self, at: NaiveDateTime, op: i64, min_per_incr: i64) -> Result<BlockoutEdit> {
        let mut s = Schedule { sched_date: at.date(), sched_type: ScheduleType::Blockout, ..Default::default() };
        s.start_time = round_time_down(at.time() - chrono::NaiveTime::MIN, min_per_incr);
        s.stop_time = s.start_time + Duration::hours(1);
        if s.start_time > Duration::hours(23) {
            s.start_time = Duration::hours(23);
            s.stop_time = Duration::hours(23) + Duration::minutes(59);
        }
        self.blockout_edit_fill(Blockout { sched: s, ops: vec![op] }, true, 0)
    }

    /// menuBlockEdit_Click: the clicked blockout in the edit window.
    pub fn blockout_open(&mut self, b: &Blockout) -> Result<BlockoutEdit> {
        self.blockout_edit_fill(b.clone(), false, 0)
    }

    /// FormScheduleBlockEdit's Save: operatories, times, overlaps (the replace question when the setting allows and the
    /// type blocks scheduling), then the insert or update and its log entry. `replace` answers the question.
    pub fn blockout_save(&mut self, e: &mut BlockoutEdit, replace: Option<bool>) -> Result<BlockoutSave> {
        if !e.op_selected.iter().any(|x| *x) {
            return fail("Please select at least one operatory first.");
        }
        let (Some(start), Some(stop)) = (parse_clock(&e.start), parse_clock(&e.stop)) else { return fail("Incorrect time format") };
        e.b.sched.start_time = start;
        e.b.sched.stop_time = stop;
        e.b.sched.note = e.note.clone();
        e.b.sched.blockout_type = e.types[e.type_index].def_num;
        e.b.ops = e.op_list.iter().zip(&e.op_selected).filter(|(_, s)| **s).map(|(o, _)| o.operatory_num).collect();
        let overlap = self.blockout_overlaps(&e.b)?;
        if !overlap.is_empty() {
            if self.db.pref("ReplaceExistingBlockout")?.as_deref() != Some("1") || !self.blockout_type_blocking(e.b.sched.blockout_type)? {
                return fail("Blockouts not allowed to overlap.");
            }
            match replace {
                None => return Ok(BlockoutSave::Ask("Creating this blockout will cause blockouts to overlap. Continuing will delete the existing blockout(s). Continue?".into())),
                Some(false) => return Ok(BlockoutSave::Done),
                Some(true) => self.sched_delete_nums(&overlap)?,
            }
        }
        if e.is_new {
            self.sched_insert(&mut e.b)?;
            let b = e.b.clone();
            self.blockout_log(BlockoutAction::Create, Some(&b), b.sched.sched_date, 0)?;
        } else {
            self.sched_update(&e.b)?;
            let b = e.b.clone();
            self.blockout_log(BlockoutAction::Edit, Some(&b), b.sched.sched_date, 0)?;
        }
        Ok(BlockoutSave::Done)
    }

    /// FormScheduleBlockEdit's Delete (after "Delete Blockout?"): an existing blockout deleted with its log entry.
    pub fn blockout_delete_edit(&mut self, e: &BlockoutEdit) -> Result<()> {
        if !e.is_new {
            let b = e.b.clone();
            self.sched_delete(&b)?;
            self.blockout_log(BlockoutAction::Delete, Some(&b), b.sched.sched_date, 0)?;
        }
        Ok(())
    }

    /// The menu's Delete: the clicked blockout and its log entry.
    pub fn blockout_delete(&mut self, b: &Blockout) -> Result<()> {
        self.sched_delete(b)?;
        self.blockout_log(BlockoutAction::Delete, Some(b), b.sched.sched_date, 0)
    }

    /// The menu's Cut (Blockouts permission): copied to the clipboard, deleted, logged.
    pub fn blockout_cut(&mut self, b: &Blockout) -> Result<Blockout> {
        self.require(EnumPermType::Blockouts)?;
        self.sched_delete(b)?;
        self.blockout_log(BlockoutAction::Cut, Some(b), b.sched.sched_date, 0)?;
        Ok(b.clone())
    }

    /// The menu's Copy (Blockouts permission): the clipboard's copy.
    pub fn blockout_copy(&mut self, b: &Blockout) -> Result<Blockout> {
        self.require(EnumPermType::Blockouts)?;
        Ok(b.clone())
    }

    /// The menu's Paste: the clipboard's blockout in the clicked operatory at the clicked time (rounded down), same
    /// length; refused past midnight; overlaps as in Save. `replace` answers the replace question.
    pub fn blockout_paste(&mut self, clip: &Blockout, at: NaiveDateTime, op: i64, min_per_incr: i64, replace: Option<bool>) -> Result<BlockoutSave> {
        self.require(EnumPermType::Blockouts)?;
        let mut b = clip.clone();
        b.ops = vec![op];
        b.sched.sched_date = at.date();
        let len = b.sched.stop_time - b.sched.start_time;
        b.sched.start_time = round_time_down(at.time() - chrono::NaiveTime::MIN, min_per_incr);
        b.sched.stop_time = b.sched.start_time + len;
        if b.sched.stop_time >= Duration::days(1) {
            return fail("This Blockout would go past midnight.");
        }
        b.sched.schedule_num = 0;
        let overlap = self.blockout_overlaps(&b)?;
        if !overlap.is_empty() {
            if self.db.pref("ReplaceExistingBlockout")?.as_deref() != Some("1") || !self.blockout_type_blocking(b.sched.blockout_type)? {
                return fail("Blockouts not allowed to overlap.");
            }
            match replace {
                None => return Ok(BlockoutSave::Ask("Creating this blockout will cause blockouts to overlap. Continuing will delete the existing blockout(s). Continue?".into())),
                Some(false) => return Ok(BlockoutSave::Done),
                Some(true) => self.sched_delete_nums(&overlap)?,
            }
        }
        self.sched_insert(&mut b)?;
        self.blockout_log(BlockoutAction::Paste, Some(&b), b.sched.sched_date, 0)?;
        Ok(BlockoutSave::Done)
    }

    /// Clear All Blockouts for Day (clinics off; after its question): every blockout that day, one date signal, logged.
    pub fn blockout_clear_day(&mut self, date: NaiveDate) -> Result<()> {
        self.require(EnumPermType::Blockouts)?;
        let nums: Vec<i64> = self
            .db
            .rows("SELECT ScheduleNum FROM schedule WHERE SchedDate = ? AND SchedType = ?", (date.format("%Y-%m-%d").to_string(), ScheduleType::Blockout.0))?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        if !nums.is_empty() {
            let ids = nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM schedule WHERE ScheduleNum IN({ids})"), ())?;
            self.db.execute(&format!("DELETE FROM scheduleop WHERE ScheduleNum IN({ids})"), ())?;
            self.set_invalid_sched_date(date)?;
        }
        self.blockout_log(BlockoutAction::Clear, None, date, 0)
    }

    /// Clear All Blockouts for Day, Op only (after its question): the operatory taken off that day's blockouts, the
    /// blockouts left without operatories deleted, the operatory's signal (for today), logged.
    pub fn blockout_clear_op(&mut self, op: i64, date: NaiveDate) -> Result<()> {
        self.require(EnumPermType::Blockouts)?;
        let day: Vec<i64> = self.db.select::<Schedule>("WHERE SchedDate = ? AND SchedType = ?", (date.format("%Y-%m-%d").to_string(), ScheduleType::Blockout.0))?.iter().map(|s| s.schedule_num).collect();
        let mut touched = vec![];
        for n in &day {
            for r in self.db.rows("SELECT ScheduleOpNum FROM scheduleop WHERE ScheduleNum = ? AND OperatoryNum = ?", (*n, op))? {
                self.db.execute("DELETE FROM scheduleop WHERE ScheduleOpNum = ?", (r[0].as_i64(),))?;
                touched.push(*n);
            }
        }
        // DeleteOrphanedBlockouts.
        for n in touched {
            let left = self.db.rows("SELECT COUNT(*) FROM scheduleop WHERE ScheduleNum = ?", (n,))?[0][0].as_i64();
            if left == 0 {
                self.db.execute("DELETE FROM schedule WHERE ScheduleNum = ?", (n,))?;
            }
        }
        // SetInvalidSchedForOps: a signal for the operatory (any day).
        let mut s = Signalod { i_type: InvalidType::Schedules, date_viewing: date, f_key: op, f_key_type: "Operatory".into(), ..Default::default() };
        self.db.insert(&mut s)?;
        self.blockout_log(BlockoutAction::Clear, None, date, op)
    }
}
