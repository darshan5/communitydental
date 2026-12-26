//! Task writes: the task window (FormTaskEdit with its notes and Send To), the list window (FormTaskListEdit), and the
//! task control's actions (done, delete, mark read, cut, copy and paste, subscribe, send to me, priority, archive), with
//! 24.3's history rows, unread rows, audit entries and signals.
use crate::format::{date_time, name_fl, parse_date_time, parse_short_date, short_date_raw};
use crate::tasks::{TaskTab, TaskView};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};

/// The reminder choices, in the window's order.
pub const REMINDER_TYPES: [(TaskReminderType, &str); 6] = [
    (TaskReminderType::NoReminder, "NoReminder"),
    (TaskReminderType::Once, "Once"),
    (TaskReminderType::Daily, "Daily"),
    (TaskReminderType::Weekly, "Weekly"),
    (TaskReminderType::Monthly, "Monthly"),
    (TaskReminderType::Yearly, "Yearly"),
];

const WEEKDAYS: [TaskReminderType; 7] = [
    TaskReminderType::Monday,
    TaskReminderType::Tuesday,
    TaskReminderType::Wednesday,
    TaskReminderType::Thursday,
    TaskReminderType::Friday,
    TaskReminderType::Saturday,
    TaskReminderType::Sunday,
];

fn has(t: TaskReminderType, f: TaskReminderType) -> bool {
    t.0 & f.0 == f.0
}

/// DateTime.Now as the program writes it (to the second).
pub fn client_now() -> NaiveDateTime {
    let n = chrono::Local::now().naive_local();
    n.with_nanosecond(0).unwrap_or(n)
}

fn min_dt() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(1, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()
}

fn dated_type(t: TaskTab) -> TaskDateType {
    match t {
        TaskTab::ByDate => TaskDateType::Day,
        TaskTab::ByWeek => TaskDateType::Week,
        _ => TaskDateType::Month,
    }
}

fn min_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(1, 1, 1).unwrap()
}

/// Task.Equals: every column but the timestamps and the original entry time.
pub fn task_equals(a: &Task, b: &Task) -> bool {
    a.task_num == b.task_num
        && a.task_list_num == b.task_list_num
        && a.date_task == b.date_task
        && a.key_num == b.key_num
        && a.descript == b.descript
        && a.task_status == b.task_status
        && a.is_repeating == b.is_repeating
        && a.date_type == b.date_type
        && a.from_num == b.from_num
        && a.object_type == b.object_type
        && a.date_time_entry == b.date_time_entry
        && a.user_num == b.user_num
        && a.date_time_finished == b.date_time_finished
        && a.priority_def_num == b.priority_def_num
        && a.reminder_group_id == b.reminder_group_id
        && a.reminder_type == b.reminder_type
        && a.reminder_frequency == b.reminder_frequency
        && a.descript_override == b.descript_override
        && a.is_read_only == b.is_read_only
        && a.category == b.category
}

/// The task window's state: the task as edited, the task as loaded, and the boxes.
#[derive(Clone, Debug)]
pub struct TaskEdit {
    pub task: Task,
    pub old: Task,
    pub is_new: bool,
    pub is_popup: bool,
    pub list_desc: String,
    pub user_name: String,
    pub notes: Vec<TaskNote>,
    pub did_notes_change: bool,
    pub has_status_changed: bool,
    pub started_in_others_inbox: bool,
    pub is_unread: bool,
    pub user_num_from: i64,
    pub pat_num: i64,
    pub object_desc: String,
    pub can_edit_text: bool,
    pub can_delete: bool,
    pub priorities: Vec<Def>,
    pub priority: i64,
    pub descript: String,
    pub descript_override: String,
    pub date_task: String,
    pub date_type: TaskDateType,
    pub date_time_entry: String,
    pub date_time_finished: String,
    pub date_time_created: String,
    pub check_new: bool,
    pub check_new_enabled: bool,
    pub check_done: bool,
    pub check_from_num: bool,
    pub is_read_only: bool,
    /// The answer to "Original task was read only. Set updated task to read only?", asked before saving.
    pub read_only_answer: Option<bool>,
    pub reminder: usize,
    pub reminder_freq: String,
    pub reminder_at: NaiveDateTime,
    pub weekdays: [bool; 7],
    pub uses_repeating: bool,
    pub deleted: bool,
}

/// The list window's state.
#[derive(Clone, Debug)]
pub struct TaskListEdit {
    pub list: TaskList,
    pub is_new: bool,
    pub descript: String,
    pub date_tl: String,
    pub date_type: TaskDateType,
    pub check_from_num: bool,
    pub object_type: TaskObjectType,
}

/// The clipboard of the task control.
#[derive(Clone, Debug, Default)]
pub struct TaskClip {
    pub list: Option<TaskList>,
    pub task: Option<Task>,
    pub was_cut: bool,
}

fn hist_of(t: &Task) -> TaskHist {
    TaskHist {
        task_num: t.task_num,
        task_list_num: t.task_list_num,
        date_task: t.date_task,
        key_num: t.key_num,
        descript: t.descript.clone(),
        task_status: t.task_status,
        is_repeating: t.is_repeating,
        date_type: t.date_type,
        from_num: t.from_num,
        object_type: t.object_type,
        date_time_entry: t.date_time_entry,
        user_num: t.user_num,
        date_time_finished: t.date_time_finished,
        priority_def_num: t.priority_def_num,
        reminder_group_id: t.reminder_group_id.clone(),
        reminder_type: t.reminder_type,
        reminder_frequency: t.reminder_frequency,
        date_time_original: t.date_time_original,
        descript_override: t.descript_override.clone(),
        is_read_only: t.is_read_only,
        category: t.category,
        ..Default::default()
    }
}

fn random_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut s = String::new();
    while s.len() < 20 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_usize(s.len());
        // Next(0,Length-1) never picks the last character.
        s.push(CHARS[(h.finish() % (CHARS.len() as u64 - 1)) as usize] as char);
    }
    s
}

impl Session {
    fn tracked(&mut self) -> Result<bool> {
        Ok(self.db.pref("TasksNewTrackedByUser")?.as_deref() == Some("1"))
    }

    fn uses_repeating(&mut self) -> Result<bool> {
        Ok(self.db.pref("TasksUseRepeating")?.as_deref() == Some("1"))
    }

    fn task_signal(&mut self, it: InvalidType, task_key: bool, key: i64) -> Result<()> {
        let mut sig = Signalod { i_type: it, f_key: key, f_key_type: if task_key { "Task".into() } else { "Undefined".into() }, ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    fn task_hist(&mut self, mut h: TaskHist) -> Result<()> {
        self.db.insert(&mut h)?;
        Ok(())
    }

    /// Tasks.TaskEditCreateLog: the patient comes from the task (or its appointment).
    pub(crate) fn task_log(&mut self, perm: EnumPermType, text: &str, task: Option<&Task>) -> Result<()> {
        let Some(t) = task else { return Ok(()) };
        let mut pat = 0;
        if t.key_num != 0 {
            if t.object_type == TaskObjectType::Patient {
                pat = t.key_num;
            } else if t.object_type == TaskObjectType::Appointment {
                pat = self.db.rows("SELECT PatNum FROM appointment WHERE AptNum = ?", (t.key_num,))?.first().map_or(0, |r| r[0].as_i64());
            }
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, perm, pat, text, t.task_num)
    }

    fn set_reminder_group(&mut self, t: &mut Task) -> Result<()> {
        loop {
            t.reminder_group_id = random_id();
            let n = self.db.rows("SELECT COUNT(*) FROM task WHERE ReminderGroupId = ? AND DateTimeEntry > '0001-01-01 00:00:00'", (t.reminder_group_id.clone(),))?[0][0].as_i64();
            if n == 0 {
                return Ok(());
            }
        }
    }

    // ---- unread rows (TaskUnreads) ----

    fn is_unread(&mut self, user: i64, task_num: i64) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM taskunread WHERE UserNum = ? AND TaskNum = ?", (user, task_num))?[0][0].as_i64() != 0)
    }

    fn set_read(&mut self, user: i64, task_nums: &[i64]) -> Result<()> {
        if task_nums.is_empty() {
            return Ok(());
        }
        let list = task_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("DELETE FROM taskunread WHERE UserNum = {user} AND TaskNum IN ({list})"), ())?;
        Ok(())
    }

    fn set_unread(&mut self, user: i64, task_num: i64) -> Result<()> {
        if self.is_unread(user, task_num)? {
            return Ok(());
        }
        let mut u = TaskUnread { task_num, user_num: user, ..Default::default() };
        self.db.insert(&mut u)?;
        Ok(())
    }

    fn delete_unreads(&mut self, task_num: i64) -> Result<()> {
        self.db.execute("DELETE FROM taskunread WHERE TaskNum = ?", (task_num,))?;
        Ok(())
    }

    /// TaskUnreads.AddUnreads: the author (when someone else), the current user for a future reminder, and every
    /// subscriber of a list above the task who has no unread row yet.
    fn add_unreads(&mut self, task_num: i64, user_orig: i64) -> Result<()> {
        let rows = self.db.rows("SELECT TaskStatus,UserNum,ReminderGroupId,DateTimeEntry,NOW() FROM task WHERE TaskNum = ?", (task_num,))?;
        let Some(r) = rows.first() else { return Ok(()) };
        if r[0].as_i64() == TaskStatusEnum::Done.0 {
            return Ok(());
        }
        let owner = r[1].as_i64();
        if owner != user_orig {
            self.set_unread(owner, task_num)?;
        }
        if !r[2].as_str().is_empty() && r[3].as_date_time() > r[4].as_date_time() {
            self.set_unread(user_orig, task_num)?;
        }
        let subs = self.db.rows(
            "SELECT tasksubscription.UserNum,(CASE WHEN taskunread.UserNum IS NULL THEN 0 ELSE 1 END) IsUnread FROM tasksubscription \
             INNER JOIN tasklist ON tasksubscription.TaskListNum = tasklist.TaskListNum INNER JOIN taskancestor ON taskancestor.TaskListNum = tasklist.TaskListNum AND taskancestor.TaskNum = ? \
             LEFT JOIN taskunread ON taskunread.UserNum = tasksubscription.UserNum AND taskunread.TaskNum=taskancestor.TaskNum",
            (task_num,),
        )?;
        let mut users: Vec<i64> = vec![];
        for s in subs {
            let u = s[0].as_i64();
            if u == owner || u == user_orig || users.contains(&u) || s[1].as_i64() != 0 {
                continue;
            }
            users.push(u);
        }
        for u in users {
            let mut x = TaskUnread { task_num, user_num: u, ..Default::default() };
            self.db.insert(&mut x)?;
        }
        Ok(())
    }

    // ---- ancestors ----

    fn sync_ancestors(&mut self, task_num: i64, list_num: i64) -> Result<()> {
        self.db.execute("DELETE FROM taskancestor WHERE TaskNum = ?", (task_num,))?;
        let mut parent = list_num;
        let mut guard = 0;
        while parent != 0 && guard < 100 {
            guard += 1;
            let r = self.db.rows("SELECT TaskListNum,Parent FROM tasklist WHERE TaskListNum = ?", (parent,))?;
            let Some(r) = r.first() else { break };
            let mut a = TaskAncestor { task_num, task_list_num: r[0].as_i64(), ..Default::default() };
            self.db.insert(&mut a)?;
            parent = r[1].as_i64();
        }
        Ok(())
    }

    /// TaskAncestors.SynchManyForSameTasklist: every task of a list gets the list and its parents.
    fn sync_ancestors_many(&mut self, tasks: &[i64], list_num: i64, parent: i64) -> Result<()> {
        if tasks.is_empty() || list_num == 0 {
            return Ok(());
        }
        let list = tasks.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("DELETE FROM taskancestor WHERE TaskNum IN ({list})"), ())?;
        let (mut cur, mut parent) = (list_num, parent);
        let mut guard = 0;
        loop {
            for t in tasks {
                let mut a = TaskAncestor { task_num: *t, task_list_num: cur, ..Default::default() };
                self.db.insert(&mut a)?;
            }
            guard += 1;
            if parent == 0 || guard > 100 {
                break;
            }
            let r = self.db.rows("SELECT TaskListNum,Parent FROM tasklist WHERE TaskListNum = ?", (parent,))?;
            let Some(r) = r.first() else { break };
            cur = r[0].as_i64();
            parent = r[1].as_i64();
        }
        Ok(())
    }

    // ---- tasks ----

    fn insert_checks(t: &Task) -> Result<()> {
        if t.is_repeating && t.date_task.year() > 1880 {
            return fail("Task cannot be tagged repeating and also have a date.");
        }
        if t.is_repeating && t.task_status != TaskStatusEnum::New {
            return fail("Tasks that are repeating must have a status of New.");
        }
        if t.is_repeating && t.task_list_num != 0 && t.date_type != TaskDateType::None {
            return fail("In repeating tasks, only the main parents can have a task status.");
        }
        Ok(())
    }

    /// Tasks.Insert.
    pub fn task_insert(&mut self, t: &mut Task) -> Result<i64> {
        Self::insert_checks(t)?;
        t.task_num = 0;
        let n = self.db.insert(t)?;
        self.sync_ancestors(n, t.task_list_num)?;
        Ok(n)
    }

    fn task_altered(&mut self, old: &Task) -> Result<bool> {
        let Some(db) = self.db.select_one::<Task>(old.task_num)? else { return Ok(true) };
        Ok(db.date_task != old.date_task
            || db.date_type != old.date_type
            || db.descript != old.descript
            || db.from_num != old.from_num
            || db.is_repeating != old.is_repeating
            || db.key_num != old.key_num
            || db.object_type != old.object_type
            || db.task_list_num != old.task_list_num
            || db.task_status != old.task_status
            || db.user_num != old.user_num
            || db.date_time_entry != old.date_time_entry
            || db.date_time_finished != old.date_time_finished)
    }

    fn pat_name_fl(&mut self, pat: i64) -> Result<String> {
        let r = self.db.rows("SELECT LName,FName,Preferred,MiddleI FROM patient WHERE PatNum = ?", (pat,))?;
        Ok(r.first().map_or(String::new(), |r| name_fl(&r[0].as_str(), &r[1].as_str(), &r[2].as_str(), &r[3].as_str())))
    }

    /// Tasks.Validate: the refusals, then the audit entries for what changed.
    fn task_validate(&mut self, t: &Task, old: &Task, is_new: bool) -> Result<()> {
        Self::insert_checks(t)?;
        if self.task_altered(old)? {
            return fail("Not allowed to save changes because the task has been altered by someone else.");
        }
        let e = EnumPermType::TaskEdit;
        if is_new {
            return self.task_log(e, "New task added", Some(t));
        }
        if t.task_status != old.task_status {
            if t.task_status == TaskStatusEnum::Done {
                self.task_log(e, "Task marked done", Some(t))?;
            }
            if t.task_status == TaskStatusEnum::New {
                self.task_log(e, "Task marked new", Some(t))?;
            }
        }
        if t.descript != old.descript {
            self.task_log(e, "Task description edited", Some(t))?;
        }
        if t.user_num != old.user_num {
            let name = self.user_name(old.user_num)?;
            self.task_log(e, &format!("Changed user from {name}"), Some(t))?;
        }
        if t.key_num != old.key_num {
            let mut log = String::new();
            if old.key_num > 0 {
                if old.object_type == TaskObjectType::Patient {
                    log += &format!("Task object type changed from patient {} ", self.pat_name_fl(old.key_num)?);
                } else {
                    log += "Task object type changed from appointment for ";
                    match self.appt_obj_parts(old.key_num)? {
                        None => log += "(appointment deleted) ",
                        Some((name, dt, proc, _)) => log += &format!("{name}  {dt}  {proc} "),
                    }
                }
            } else {
                log += "Task object type changed from none ";
            }
            if t.key_num > 0 {
                if t.object_type == TaskObjectType::Patient {
                    log += &format!("to object type patient {}", self.pat_name_fl(t.key_num)?);
                } else {
                    log += "to object type appointment for ";
                    match self.appt_obj_parts(t.key_num)? {
                        None => log += "(appointment deleted)",
                        Some((name, dt, proc, _)) => log += &format!("{name}  {dt}  {proc}"),
                    }
                }
            } else {
                log += "to object type none.";
            }
            self.task_log(e, &log, Some(t))?;
        }
        if t.task_list_num != old.task_list_num && old.task_list_num == 0 {
            return self.task_log(e, "Task moved from Main", Some(t));
        }
        if t.task_list_num != old.task_list_num {
            let desc = self.db.select_one::<TaskList>(old.task_list_num)?.map_or(format!("<TaskListNum:{}>", old.task_list_num), |l| l.descript);
            self.task_log(e, &format!("Task moved from {desc}"), Some(t))?;
        }
        Ok(())
    }

    fn user_name(&mut self, n: i64) -> Result<String> {
        Ok(self.db.select_one::<Userod>(n)?.map_or(String::new(), |u| u.user_name))
    }

    /// Tasks.Update(task, old).
    fn task_update(&mut self, t: &Task, old: &Task, is_new: bool) -> Result<()> {
        self.task_validate(t, old, is_new)?;
        if t.task_status != old.task_status && t.task_status == TaskStatusEnum::Done && !t.reminder_group_id.is_empty() {
            self.copy_reminder_forward(t, is_new)?;
        }
        let db = self.db.select_one::<Task>(t.task_num)?.unwrap_or_default();
        self.db.update(t, &db)?;
        if t.task_list_num != old.task_list_num {
            self.sync_ancestors(t.task_num, t.task_list_num)?;
        }
        Ok(())
    }

    /// Tasks.CalcTaskForwardDate.
    fn forward_date(&self, t: &Task) -> NaiveDateTime {
        let today = self.today();
        let mut e = t.date_time_entry;
        let min = if e.date() > today { e.date() } else { today };
        let f = t.reminder_frequency.max(1) as i64;
        let wd = |d: NaiveDate| -> TaskReminderType { WEEKDAYS[d.weekday().num_days_from_monday() as usize] };
        if has(t.reminder_type, TaskReminderType::Daily) {
            while e.date() <= min {
                e += Duration::days(t.reminder_frequency as i64);
                if t.reminder_frequency <= 0 {
                    break;
                }
            }
        } else if has(t.reminder_type, TaskReminderType::Weekly) {
            let mut guard = 0;
            while !(e.date() > min && has(t.reminder_type, wd(e.date()))) && guard < 100_000 {
                guard += 1;
                if e.weekday() == chrono::Weekday::Sun {
                    e += Duration::days(-6 + 7 * f);
                } else {
                    e += Duration::days(1);
                }
            }
        } else if has(t.reminder_type, TaskReminderType::Monthly) || has(t.reminder_type, TaskReminderType::Yearly) {
            let months = if has(t.reminder_type, TaskReminderType::Monthly) { f as i32 } else { 12 * f as i32 };
            while e.date() <= min {
                let start = NaiveDate::from_ymd_opt(e.year(), e.month(), 1).unwrap();
                let next = crate::pay_plans::add_months_pub(start, months);
                let dim = crate::pay_plans::add_months_pub(next, 1).signed_duration_since(next).num_days() as u32;
                let day = e.day().min(dim);
                e = next.with_day(day).unwrap().and_time(e.time());
            }
        }
        e
    }

    /// Tasks.CopyReminderToNextDueDate: a repeating reminder marked done gets its next copy.
    fn copy_reminder_forward(&mut self, t: &Task, is_new: bool) -> Result<()> {
        if t.reminder_type == TaskReminderType::Once {
            return Ok(());
        }
        let repeating = [TaskReminderType::Daily, TaskReminderType::Weekly, TaskReminderType::Monthly, TaskReminderType::Yearly].iter().any(|f| has(t.reminder_type, *f));
        if repeating && !is_new {
            let n = self.db.rows("SELECT COUNT(*) FROM task WHERE ReminderGroupId = ? AND DateTimeEntry > ?", (t.reminder_group_id.clone(), t.date_time_entry.format("%Y-%m-%d %H:%M:%S").to_string()))?[0][0].as_i64();
            if n > 0 {
                return Ok(());
            }
        }
        let mut next = t.clone();
        next.task_status = TaskStatusEnum::New;
        next.date_time_finished = min_dt();
        next.date_time_entry = self.forward_date(&next);
        let num = self.task_insert(&mut next)?;
        let me = self.user.user_num;
        self.add_unreads(num, me)?;
        self.task_signal(InvalidType::TaskPopup, true, num)
    }

    // ---- the task window ----

    /// AddTask: a placeholder task inserted at once (so notes can be added), then the window.
    pub fn task_new(&mut self, v: &TaskView, reminder: bool) -> Result<TaskEdit> {
        if matches!(v.tab, TaskTab::ByDate | TaskTab::ByWeek | TaskTab::ByMonth) {
            return fail("Not allowed to add a repeating task here. Changes to repeating task lists can only be made in the Repeating(setup) tab.");
        }
        let mut t = Task { task_list_num: -1, date_task: min_date(), date_time_entry: min_dt(), date_time_finished: min_dt(), ..Default::default() };
        self.task_insert(&mut t)?;
        t.date_time_original = self.db.select_one::<Task>(t.task_num)?.map_or(min_dt(), |x| x.date_time_original);
        let old = t.clone();
        if let Some(last) = v.tree.last() {
            t.task_list_num = last.task_list_num;
        } else if v.tab == TaskTab::UserNew || v.tab == TaskTab::ForUser {
            t.task_list_num = -1;
        } else {
            t.task_list_num = 0;
        }
        if v.tab == TaskTab::Repeating {
            t.is_repeating = true;
        }
        t.user_num = self.user.user_num;
        if reminder || v.tab == TaskTab::Reminders {
            t.reminder_type = TaskReminderType::Once;
        }
        self.task_edit_load(t, old, true)
    }

    /// A task opened from the grid.
    pub fn task_edit_open(&mut self, task_num: i64) -> Result<TaskEdit> {
        let Some(t) = self.db.select_one::<Task>(task_num)? else { return fail("Task already deleted.") };
        let old = t.clone();
        self.task_edit_load(t, old, false)
    }

    /// LoadTask.
    fn task_edit_load(&mut self, mut t: Task, old: Task, is_new: bool) -> Result<TaskEdit> {
        let tracked = self.tracked()?;
        let me = self.user.user_num;
        let mut can_edit_text = true;
        let mut notes = self.db.select::<TaskNote>("WHERE TaskNum = ? ORDER BY DateTimeNote", (t.task_num,))?;
        let can_delete = is_new || self.has_permission(EnumPermType::TaskDelete)?;
        if !is_new {
            let mut mine = t.user_num == me && t.task_list_num == self.user.task_list_in_box;
            if mine && notes.iter().any(|n| n.user_num != me) {
                mine = false;
            }
            if !mine && !self.has_permission(EnumPermType::TaskEdit)? {
                can_edit_text = false;
            }
        }
        let priorities = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::TaskPriorities.0,))?;
        if priorities.is_empty() {
            return fail("There are no task priorities in Setup | Definitions.  There must be at least one in order to use the task system.");
        }
        let mut priority = t.priority_def_num;
        let mut has_default = false;
        if priority == 0 && is_new && t.reminder_type != TaskReminderType::NoReminder {
            if let Some(d) = priorities.iter().find(|d| d.item_value == "R") {
                priority = d.def_num;
                has_default = true;
            }
        }
        if priority == 0 {
            for d in &priorities {
                if d.item_value == "D" {
                    priority = d.def_num;
                    has_default = true;
                }
            }
        }
        if priority == 0 && !has_default {
            priority = priorities.last().unwrap().def_num;
        }
        let user_name = self.user_name(t.user_num)?;
        let list_desc = self.db.select_one::<TaskList>(t.task_list_num)?.map_or(String::new(), |l| l.descript);
        let now = client_now();
        let mut check_new = false;
        let mut check_new_enabled = true;
        let mut started_in_others_inbox = false;
        let mut has_status_changed = false;
        let mut is_unread = false;
        let mut mailbox = 0;
        if tracked && t.task_list_num != 0 {
            mailbox = self.db.rows("SELECT UserNum FROM userod WHERE TaskListInBox = ?", (t.task_list_num,))?.first().map_or(0, |r| r[0].as_i64());
            if mailbox != 0 && mailbox != me {
                started_in_others_inbox = true;
                check_new_enabled = false;
            }
        }
        let check_done = t.task_status == TaskStatusEnum::Done;
        if !check_done {
            if tracked {
                if started_in_others_inbox {
                    is_unread = self.is_unread(mailbox, t.task_num)?;
                } else {
                    is_unread = self.is_unread(me, t.task_num)?;
                    if is_unread {
                        has_status_changed = true;
                    }
                }
            } else if t.task_status == TaskStatusEnum::New {
                is_unread = true;
                check_new = true;
            }
        }
        let reminder = REMINDER_TYPES.iter().rposition(|(r, _)| r.0 == 0 && t.reminder_type.0 == 0 || r.0 != 0 && has(t.reminder_type, *r)).unwrap_or(0);
        let reminder_at = if t.reminder_type == TaskReminderType::Once { if is_new { now } else { t.date_time_entry } } else { now };
        let mut weekdays = [false; 7];
        for (i, w) in WEEKDAYS.iter().enumerate() {
            weekdays[i] = has(t.reminder_type, *w);
        }
        let pat_num = if old.object_type == TaskObjectType::Patient { old.key_num } else { 0 };
        let object_desc = self.task_object_desc(&mut t)?;
        notes.retain(|_| true);
        Ok(TaskEdit {
            user_num_from: old.user_num,
            pat_num,
            object_desc,
            is_new,
            is_popup: false,
            list_desc,
            user_name,
            notes,
            did_notes_change: false,
            has_status_changed,
            started_in_others_inbox,
            is_unread,
            can_edit_text,
            can_delete,
            priority,
            priorities,
            descript: t.descript.clone(),
            descript_override: t.descript_override.clone(),
            date_task: if t.date_task.year() > 1880 { short_date_raw(t.date_task) } else { String::new() },
            date_type: t.date_type,
            date_time_entry: if t.date_time_entry.year() < 1880 { date_time(now) } else { date_time(t.date_time_entry) },
            date_time_finished: if t.date_time_finished.year() < 1880 { String::new() } else { date_time(t.date_time_finished) },
            date_time_created: if t.date_time_original.year() < 2 { String::new() } else { date_time(t.date_time_original) },
            check_new,
            check_new_enabled,
            check_done,
            check_from_num: t.from_num != 0,
            is_read_only: t.is_read_only,
            read_only_answer: None,
            reminder,
            reminder_freq: if is_new { "1".into() } else { t.reminder_frequency.to_string() },
            reminder_at,
            weekdays,
            uses_repeating: self.uses_repeating()?,
            deleted: false,
            task: t,
            old,
        })
    }

    fn task_object_desc(&mut self, t: &mut Task) -> Result<String> {
        if t.object_type == TaskObjectType::Patient && t.key_num > 0 {
            let r = self.db.rows("SELECT LName,FName,Preferred,MiddleI FROM patient WHERE PatNum = ?", (t.key_num,))?;
            let name = r.first().map_or(String::new(), |r| crate::format::name_lf(&r[0].as_str(), &r[1].as_str(), &r[2].as_str(), &r[3].as_str()));
            return Ok(format!("{name} - {}", t.key_num));
        }
        if t.object_type == TaskObjectType::Appointment && t.key_num > 0 {
            // FillObjectDesc: "name  date  proc  note", or "(appointment deleted)".
            return Ok(match self.appt_obj_parts(t.key_num)? {
                None => "(appointment deleted)".into(),
                Some((name, dt, proc, note)) => format!("{name}  {dt}  {proc}  {note}"),
            });
        }
        Ok(String::new())
    }

    /// The object type changed in the window: the linked object is let go (asked first when there was one).
    pub fn task_edit_object_type(&mut self, e: &mut TaskEdit, ot: TaskObjectType) -> Result<()> {
        e.task.key_num = 0;
        e.task.object_type = ot;
        e.object_desc = self.task_object_desc(&mut e.task)?;
        Ok(())
    }

    /// Change: the patient picked.
    pub fn task_edit_patient(&mut self, e: &mut TaskEdit, pat_num: i64) -> Result<()> {
        if e.task.object_type == TaskObjectType::Patient {
            e.task.key_num = pat_num;
        }
        e.object_desc = self.task_object_desc(&mut e.task)?;
        Ok(())
    }

    /// Whether saving must first ask "Original task was read only. Set updated task to read only?".
    pub fn task_edit_asks_read_only(e: &TaskEdit) -> bool {
        !e.is_read_only && e.old.is_read_only && e.read_only_answer.is_none()
    }

    /// SaveCur.
    fn task_save_cur(&mut self, e: &mut TaskEdit) -> Result<()> {
        let tracked = self.tracked()?;
        let me = self.user.user_num;
        if !e.date_task.trim().is_empty() && parse_short_date(&e.date_task).is_none() {
            return fail("Please fix data entry errors first.");
        }
        let mut rtype = REMINDER_TYPES[e.reminder].0;
        if !e.date_time_entry.is_empty() || rtype != TaskReminderType::NoReminder {
            if parse_date_time(&e.date_time_entry).is_none() {
                return fail("Please fix Date/Time Entry.");
            }
        }
        if !e.date_time_finished.is_empty() && parse_date_time(&e.date_time_finished).is_none() {
            return fail("Please fix Date/Time Finished.");
        }
        if e.task.task_list_num == -1 {
            return fail("Since no task list is selected, the Send To button must be used.");
        }
        if e.descript.is_empty() {
            return fail("Please enter a description.");
        }
        if rtype != TaskReminderType::NoReminder && !e.uses_repeating {
            if rtype != TaskReminderType::Once && e.reminder_freq.trim().parse::<i32>().map_or(true, |f| f < 1) {
                return fail("Reminder frequency must be a positive number.");
            }
            if rtype == TaskReminderType::Weekly {
                if !e.weekdays.iter().any(|x| *x) {
                    return fail("Since the weekly reminder repeat option is selected, at least one day option must be chosen.");
                }
                for (i, w) in WEEKDAYS.iter().enumerate() {
                    if e.weekdays[i] {
                        rtype = TaskReminderType(rtype.0 | w.0);
                    }
                }
            }
            e.task.reminder_type = rtype;
            e.task.reminder_frequency = 0;
            if rtype != TaskReminderType::Once {
                e.task.reminder_frequency = e.reminder_freq.trim().parse().unwrap_or(0);
            }
            if e.task.reminder_group_id.is_empty() {
                self.set_reminder_group(&mut e.task)?;
            }
        } else {
            e.task.reminder_type = TaskReminderType::NoReminder;
            e.task.reminder_group_id = String::new();
        }
        let now = client_now();
        if rtype == TaskReminderType::Once {
            e.task.date_time_entry = e.reminder_at.with_nanosecond(0).unwrap_or(e.reminder_at);
        } else {
            e.task.date_time_entry = parse_date_time(&e.date_time_entry).unwrap_or_else(min_dt);
            if rtype != TaskReminderType::NoReminder && e.is_new && now > e.task.date_time_entry {
                e.task.date_time_entry = self.forward_date(&e.task);
            }
        }
        if e.task.task_list_num != e.old.task_list_num && e.old.task_status == TaskStatusEnum::Done {
            e.task.task_status = TaskStatusEnum::Viewed;
            e.check_done = false;
        }
        if e.check_done {
            e.task.task_status = TaskStatusEnum::Done;
            self.delete_unreads(e.task.task_num)?;
        } else if tracked {
            if e.task.task_status == TaskStatusEnum::Done {
                e.task.task_status = TaskStatusEnum::Viewed;
            }
            let reminder = !e.uses_repeating && !e.task.reminder_group_id.is_empty() && e.task.reminder_type != TaskReminderType::NoReminder;
            if reminder && e.task.date_time_entry > now {
                if !e.is_unread {
                    self.set_unread(me, e.task.task_num)?;
                    e.is_unread = true;
                }
            } else if !e.started_in_others_inbox {
                if e.check_new {
                    self.set_unread(me, e.task.task_num)?;
                } else {
                    self.set_read(me, &[e.task.task_num])?;
                }
            } else if !e.check_new {
                self.set_read(me, &[e.task.task_num])?;
                e.has_status_changed = true;
            }
        } else {
            e.task.task_status = if e.check_new { TaskStatusEnum::New } else { TaskStatusEnum::Viewed };
        }
        if e.task.task_status == TaskStatusEnum::Done && e.date_time_finished.is_empty() {
            e.task.date_time_finished = now;
        } else {
            e.task.date_time_finished = parse_date_time(&e.date_time_finished).unwrap_or_else(min_dt);
        }
        e.task.descript = e.descript.clone();
        e.task.descript_override = e.descript_override.clone();
        e.task.date_task = parse_short_date(&e.date_task).unwrap_or_else(min_date);
        e.task.date_type = e.date_type;
        e.task.is_read_only = e.is_read_only;
        if !e.task.is_read_only && e.old.is_read_only {
            e.task.is_read_only = e.read_only_answer.unwrap_or(false);
        }
        if !e.check_from_num {
            e.task.from_num = 0;
        }
        e.task.priority_def_num = e.priority;
        if e.is_new {
            let (t, o) = (e.task.clone(), e.old.clone());
            return self.task_update(&t, &o, true);
        }
        if !task_equals(&e.task, &e.old) {
            let (t, o) = (e.task.clone(), e.old.clone());
            self.task_update(&t, &o, false)?;
        }
        if task_equals(&e.task, &e.old) && !e.did_notes_change {
            return Ok(());
        }
        let mut h = hist_of(&e.old);
        h.user_num_hist = me;
        h.is_note_change = e.did_notes_change;
        self.task_hist(h)
    }

    /// SendSignalsRefillLocal.
    fn task_send_signals(&mut self, e: &TaskEdit, list_old: i64) -> Result<()> {
        let t = &e.task;
        self.task_signal(InvalidType::TaskList, false, t.task_list_num)?;
        self.task_signal(InvalidType::Task, true, t.task_num)?;
        if list_old != -1 && t.task_list_num != list_old {
            self.task_signal(InvalidType::TaskList, false, list_old)?;
        }
        if e.user_num_from != t.user_num {
            if e.user_num_from != 0 {
                self.task_signal(InvalidType::TaskAuthor, false, e.user_num_from)?;
            }
            if t.user_num != 0 {
                self.task_signal(InvalidType::TaskAuthor, false, t.user_num)?;
            }
        }
        if e.pat_num == t.key_num {
            return Ok(());
        }
        if e.pat_num != 0 {
            self.task_signal(InvalidType::TaskPatient, false, e.pat_num)?;
        }
        if t.object_type == TaskObjectType::Patient && t.key_num != 0 {
            self.task_signal(InvalidType::TaskPatient, false, t.key_num)?;
        }
        Ok(())
    }

    /// The window closing, whatever the reason: with global new status the task is read by this user.
    fn task_closing_read(&mut self, e: &TaskEdit) -> Result<()> {
        if !self.tracked()? {
            let me = self.user.user_num;
            self.set_read(me, &[e.task.task_num])?;
        }
        Ok(())
    }

    /// Save (TrySaveAndShouldClose, then the window closes).
    pub fn task_edit_save(&mut self, e: &mut TaskEdit) -> Result<()> {
        if e.deleted {
            return fail("The task has been deleted");
        }
        self.task_save_cur(e)?;
        if !(task_equals(&e.task, &e.old) && !e.has_status_changed) {
            if e.is_new || (e.did_notes_change && e.old.task_status == TaskStatusEnum::Done) || (e.old.reminder_type == TaskReminderType::NoReminder && e.task.reminder_type != TaskReminderType::NoReminder) {
                self.task_signal(InvalidType::TaskPopup, true, e.task.task_num)?;
                let me = self.user.user_num;
                self.add_unreads(e.task.task_num, me)?;
            }
            self.task_send_signals(e, -1)?;
        }
        self.task_closing_read(e)
    }

    /// Closed without saving (FormTaskEdit_FormClosing): a new task is removed; a done task whose notes changed
    /// goes back to read so others see the note.
    pub fn task_edit_cancel(&mut self, e: &mut TaskEdit) -> Result<()> {
        if e.deleted {
            return Ok(());
        }
        self.task_closing_read(e)?;
        let me = self.user.user_num;
        if e.is_new {
            self.task_delete_rows(e.task.task_num)?;
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::TaskDelete, 0, &format!("Task {} deleted", e.task.task_num), 0)?;
        } else if e.did_notes_change {
            let mut h = hist_of(&e.old);
            h.user_num_hist = me;
            h.is_note_change = true;
            self.task_hist(h)?;
        }
        if !e.did_notes_change || e.old.task_status != TaskStatusEnum::Done || e.check_done {
            return Ok(());
        }
        e.task.task_status = TaskStatusEnum::Viewed;
        let (t, o) = (e.task.clone(), e.old.clone());
        if self.task_update(&t, &o, false).is_err() {
            return Ok(());
        }
        self.task_signal(InvalidType::TaskPopup, true, e.task.task_num)?;
        self.add_unreads(e.task.task_num, me)?;
        self.task_send_signals(e, -1)
    }

    /// Tasks.Delete: the task and its ancestors, notes, attachments and unread rows.
    fn task_delete_rows(&mut self, n: i64) -> Result<()> {
        // Tasks.ClearFkey: the audit entries keep their text but no longer point at the task.
        self.db.execute("UPDATE securitylog SET FKey=0 WHERE FKey=? AND PermType IN (66)", (n,))?;
        for t in ["task", "taskancestor", "tasknote", "taskattachment", "taskunread"] {
            self.db.execute(&format!("DELETE FROM {t} WHERE TaskNum = ?"), (n,))?;
        }
        Ok(())
    }

    /// Delete in the window (after "Delete?" for an existing task).
    pub fn task_edit_delete(&mut self, e: &mut TaskEdit) -> Result<String> {
        if !e.is_new {
            if self.db.select_one::<Task>(e.task.task_num)?.is_none() {
                e.deleted = true;
                return fail("Task already deleted.");
            }
            if e.task.task_list_num == 0 {
                let t = e.task.clone();
                self.task_log(EnumPermType::TaskEdit, "Deleted task", Some(&t))?;
            } else {
                let mut text = "Deleted task from tasklist".to_string();
                match self.db.select_one::<TaskList>(e.task.task_list_num)? {
                    Some(l) => text += &format!(" {}", l.descript),
                    None => text += ". Task list no longer exists",
                }
                text += ".";
                let t = e.task.clone();
                self.task_log(EnumPermType::TaskEdit, &text, Some(&t))?;
            }
        }
        let docs = self.db.rows("SELECT COUNT(*) FROM taskattachment WHERE TaskNum = ? AND DocNum != 0", (e.task.task_num,))?[0][0].as_i64();
        self.task_delete_rows(e.task.task_num)?;
        let msg = if docs > 0 { "This task has linked document(s). The task attachments have been deleted and the documents can be deleted via the imaging module, if desired.".to_string() } else { String::new() };
        let list = e.task.task_list_num;
        self.task_send_signals(e, list)?;
        let mut h = hist_of(&e.old);
        h.is_note_change = e.did_notes_change;
        h.user_num = self.user.user_num;
        self.task_hist(h)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::TaskDelete, 0, &format!("Task {} deleted", e.task.task_num), 0)?;
        e.deleted = true;
        self.task_closing_read(e)?;
        Ok(msg)
    }

    /// The task window's note closed with OK: notes reloaded, others told.
    fn task_note_changed(&mut self, e: &mut TaskEdit) -> Result<()> {
        e.did_notes_change = true;
        if e.old.task_status == TaskStatusEnum::Done {
            e.check_done = false;
        }
        e.notes = self.db.select::<TaskNote>("WHERE TaskNum = ? ORDER BY DateTimeNote", (e.task.task_num,))?;
        self.task_signal(InvalidType::TaskPopup, true, e.task.task_num)?;
        let me = self.user.user_num;
        self.add_unreads(e.task.task_num, me)?;
        self.task_send_signals(e, -1)
    }

    /// Add Note, then the note window's Save.
    pub fn task_note_add(&mut self, e: &mut TaskEdit, text: &str) -> Result<()> {
        if text.is_empty() {
            return fail("Please enter a note, or delete this entry.");
        }
        if self.db.select_one::<Task>(e.task.task_num)?.is_none() {
            return fail("The task for this note was deleted.");
        }
        let mut n = TaskNote { task_num: e.task.task_num, user_num: self.user.user_num, date_time_note: client_now(), note: text.into(), ..Default::default() };
        self.db.insert(&mut n)?;
        let t = self.db.select_one::<Task>(e.task.task_num)?;
        self.task_log(EnumPermType::TaskNoteEdit, "Added task note", t.as_ref())?;
        self.task_note_changed(e)
    }

    /// A note edited (its date/time text and note); nothing happens when neither changed.
    pub fn task_note_edit(&mut self, e: &mut TaskEdit, note_num: i64, when: &str, text: &str) -> Result<()> {
        if !self.has_permission(EnumPermType::TaskNoteEdit)? {
            return fail("Not authorized for Task Note Edit");
        }
        if text.is_empty() {
            return fail("Please enter a note, or delete this entry.");
        }
        if self.db.select_one::<Task>(e.task.task_num)?.is_none() {
            return fail("The task for this note was deleted.");
        }
        let Some(old) = self.db.select_one::<TaskNote>(note_num)? else { return Ok(()) };
        let Some(dt) = parse_date_time(when) else { return fail("Please fix date.") };
        if old.note == text && old.date_time_note == dt {
            return Ok(());
        }
        let mut n = old.clone();
        n.note = text.into();
        n.date_time_note = dt;
        self.db.update(&n, &old)?;
        let t = self.db.select_one::<Task>(e.task.task_num)?;
        self.task_log(EnumPermType::TaskNoteEdit, "Task note changed", t.as_ref())?;
        self.task_note_changed(e)
    }

    /// A note deleted (after "Delete?").
    pub fn task_note_delete(&mut self, e: &mut TaskEdit, note_num: i64) -> Result<()> {
        self.require(EnumPermType::TaskDelete)?;
        let task_num = self.db.select_one::<TaskNote>(note_num)?.map_or(e.task.task_num, |n| n.task_num);
        self.db.execute("DELETE FROM tasknote WHERE TaskNoteNum = ?", (note_num,))?;
        let t = self.db.select_one::<Task>(task_num)?;
        self.task_log(EnumPermType::TaskDelete, "Deleted note from task", t.as_ref())?;
        self.task_note_changed(e)
    }

    /// The lists Send To offers: with Include All, every undated list with its full path; otherwise the user
    /// inboxes (no object), or the lists for the object type, with "My Inbox" first.
    pub fn task_send_choices(&mut self, ot: TaskObjectType, include_all: bool) -> Result<Vec<(TaskList, String)>> {
        let all = self.db.select::<TaskList>("WHERE DateType = 0 AND IsRepeating = 0 AND TaskListStatus = 0 ORDER BY Descript,DateTimeEntry", ())?;
        let every = self.db.select::<TaskList>("", ())?;
        let path = |n: i64| -> String {
            let mut parts = vec![];
            let mut cur = every.iter().find(|l| l.task_list_num == n);
            let mut guard = 0;
            while let Some(c) = cur {
                parts.insert(0, c.descript.clone());
                guard += 1;
                if c.parent == 0 || guard > 50 {
                    break;
                }
                cur = every.iter().find(|l| l.task_list_num == c.parent);
            }
            parts.join("/")
        };
        let mut out: Vec<(TaskList, String)> = vec![];
        if include_all {
            for l in all {
                let p = path(l.task_list_num);
                out.push((l, p));
            }
            return Ok(out);
        }
        let mut lists: Vec<TaskList> = match ot {
            TaskObjectType::Patient => all.into_iter().filter(|l| l.object_type == TaskObjectType::Patient).collect(),
            TaskObjectType::None => {
                let boxes: Vec<i64> = self.db.select::<Userod>("WHERE IsHidden = 0", ())?.iter().map(|u| u.task_list_in_box).collect();
                let mut v: Vec<TaskList> = every.iter().filter(|l| boxes.contains(&l.task_list_num)).cloned().collect();
                v.sort_by(|a, b| a.descript.cmp(&b.descript).then(a.date_time_entry.cmp(&b.date_time_entry)));
                v
            }
            TaskObjectType::Appointment => {
                // GetForObjectType(Appointment) plus the user inboxes that aren't appointment lists, sorted by Descript.
                let boxes: Vec<i64> = self.db.select::<Userod>("WHERE IsHidden = 0", ())?.iter().map(|u| u.task_list_in_box).collect();
                let mut inboxes: Vec<TaskList> = every.iter().filter(|l| boxes.contains(&l.task_list_num)).cloned().collect();
                inboxes.sort_by(|a, b| a.descript.cmp(&b.descript).then(a.date_time_entry.cmp(&b.date_time_entry)));
                let mut v: Vec<TaskList> = all.into_iter().filter(|l| l.object_type == TaskObjectType::Appointment).collect();
                v.sort_by(|a, b| a.descript.cmp(&b.descript));
                v.extend(inboxes.into_iter().filter(|l| l.object_type != TaskObjectType::Appointment));
                crate::dotnet_sort::sort_by(&mut v, |a, b| a.descript.to_lowercase().cmp(&b.descript.to_lowercase()).then_with(|| b.descript.cmp(&a.descript)));
                v
            }
            _ => return fail("Tasks attached to this kind of object are not built yet in this program."),
        };
        if let Some(mut inbox) = every.iter().find(|l| l.task_list_num == self.user.task_list_in_box).cloned() {
            inbox.descript = format!("My Inbox: {}", inbox.descript);
            lists.insert(0, inbox);
        }
        for l in lists {
            out.push((l, String::new()));
        }
        Ok(out)
    }

    /// The appointment's patient (GetNameLF), AptDateTime.ToString(), ProcDescript and Note; None when deleted.
    fn appt_obj_parts(&mut self, apt_num: i64) -> Result<Option<(String, String, String, String)>> {
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(None) };
        let p = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
        let name = crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
        Ok(Some((name, crate::format::date_time(a.apt_date_time), a.proc_descript, a.note)))
    }

    /// Tasks.GetMany(aptNum): the tasks attached to an appointment.
    pub fn appt_tasks(&mut self, apt_num: i64) -> Result<Vec<Task>> {
        Ok(self.db.select::<Task>("WHERE ObjectType = ? AND KeyNum = ?", (TaskObjectType::Appointment.0, apt_num))?)
    }

    /// Edit Appointment's To Task List after FormTaskListSelect: a placeholder task inserted, then attached to the
    /// appointment on the first list chosen, for the task window (new).
    pub fn appt_task_new(&mut self, apt_num: i64, first_list: i64) -> Result<TaskEdit> {
        self.object_task_new(TaskObjectType::Appointment, apt_num, first_list)
    }

    /// A new task attached to a patient or an appointment, in the list picked (inserted with TaskListNum -1 first).
    pub fn object_task_new(&mut self, ot: TaskObjectType, key: i64, first_list: i64) -> Result<TaskEdit> {
        let mut t = Task { task_list_num: -1, date_task: min_date(), date_time_entry: min_dt(), date_time_finished: min_dt(), ..Default::default() };
        self.task_insert(&mut t)?;
        t.date_time_original = self.db.select_one::<Task>(t.task_num)?.map_or(min_dt(), |x| x.date_time_original);
        let old = t.clone();
        t.key_num = key;
        t.object_type = ot;
        t.task_list_num = first_list;
        t.user_num = self.user.user_num;
        self.task_edit_load(t, old, true)
    }

    /// FormTaskEdit.SaveCopy: the saved task copied to the other lists chosen (notes and attachments too), with the
    /// popup and list signals for lists that aren't this user's inbox.
    pub fn task_save_copies(&mut self, task_num: i64, lists: &[i64]) -> Result<()> {
        let me = self.user.user_num;
        let Some(saved) = self.db.select_one::<Task>(task_num)? else { return Ok(()) };
        let notes = self.db.select::<TaskNote>("WHERE TaskNum = ? ORDER BY DateTimeNote", (saved.task_num,))?;
        let attachments = self.db.select::<TaskAttachment>("WHERE TaskNum = ?", (saved.task_num,))?;
        let repeating = self.db.pref("TasksUseRepeating")?.as_deref() == Some("1");
        for l in lists {
            let mut c = saved.clone();
            c.task_list_num = *l;
            c.reminder_group_id = String::new();
            if c.reminder_type != TaskReminderType::NoReminder && !repeating {
                self.set_reminder_group(&mut c)?;
            }
            self.task_insert(&mut c)?;
            for n in &notes {
                let mut n2 = n.clone();
                n2.task_num = c.task_num;
                self.db.insert(&mut n2)?;
            }
            for a in &attachments {
                let mut a2 = a.clone();
                a2.task_num = c.task_num;
                self.db.insert(&mut a2)?;
            }
            if c.task_list_num == self.user.task_list_in_box {
                continue;
            }
            self.add_unreads(c.task_num, me)?;
            self.task_signal(InvalidType::TaskPopup, true, c.task_num)?;
            self.task_signal(InvalidType::TaskList, false, c.task_list_num)?;
        }
        Ok(())
    }

    /// Send To: the first list chosen takes the task; the others get copies (notes too).
    pub fn task_edit_send(&mut self, e: &mut TaskEdit, lists: &[i64]) -> Result<()> {
        let Some(first) = lists.first() else { return Ok(()) };
        let list_old = e.task.task_list_num;
        e.task.task_list_num = *first;
        e.list_desc = self.db.select_one::<TaskList>(*first)?.map_or(String::new(), |l| l.descript);
        self.task_save_cur(e)?;
        let me = self.user.user_num;
        for l in &lists[1..] {
            let mut c = e.task.clone();
            c.task_list_num = *l;
            c.reminder_group_id = String::new();
            if c.reminder_type != TaskReminderType::NoReminder && !e.uses_repeating {
                self.set_reminder_group(&mut c)?;
            }
            self.task_insert(&mut c)?;
            for n in &e.notes {
                let mut n2 = n.clone();
                n2.task_num = c.task_num;
                self.db.insert(&mut n2)?;
            }
            for a in self.db.select::<TaskAttachment>("WHERE TaskNum = ?", (e.task.task_num,))? {
                let mut a2 = a.clone();
                a2.task_num = c.task_num;
                self.db.insert(&mut a2)?;
            }
            if c.task_list_num == self.user.task_list_in_box && self.user.task_list_in_box != 0 {
                continue;
            }
            self.add_unreads(c.task_num, me)?;
            self.task_signal(InvalidType::TaskPopup, true, c.task_num)?;
            self.task_signal(InvalidType::TaskList, false, c.task_list_num)?;
        }
        if e.did_notes_change || !task_equals(&e.task, &e.old) || e.has_status_changed {
            self.task_signal(InvalidType::TaskPopup, true, e.task.task_num)?;
            self.add_unreads(e.task.task_num, me)?;
        }
        self.task_send_signals(e, list_old)?;
        self.task_closing_read(e)
    }

    /// The user Reply sends to (0: no Reply button): the task's author when it has no notes, else the latest note
    /// author who is not this user; none for a new task, a task in no list, or this user's own task without notes.
    pub fn task_reply_to(&mut self, e: &TaskEdit) -> Result<i64> {
        if e.is_new || self.db.select_one::<TaskList>(e.task.task_list_num)?.is_none() {
            return Ok(0);
        }
        let me = self.user.user_num;
        if e.notes.is_empty() {
            return Ok(if e.task.user_num == me { 0 } else { e.task.user_num });
        }
        Ok(e.notes.iter().rev().find(|n| n.user_num != me).map_or(0, |n| n.user_num))
    }

    /// Reply: true when nothing changed in the window yet, so a note has to be written first (the caller asks for it,
    /// adds it with `task_note_add`, then calls `task_edit_reply`). The inbox check comes first.
    pub fn task_reply_needs_note(&mut self, e: &TaskEdit, reply_to: i64) -> Result<bool> {
        let inbox = self.db.select_one::<Userod>(reply_to)?.map_or(0, |u| u.task_list_in_box);
        if inbox == 0 {
            return fail("No inbox has been set up for this user yet.");
        }
        Ok(!e.did_notes_change && e.descript == e.task.descript)
    }

    /// Reply: the task moved to the reply-to user's inbox and saved, with its popup and unread entries and the lists'
    /// signals; the window then closes.
    pub fn task_edit_reply(&mut self, e: &mut TaskEdit, reply_to: i64) -> Result<()> {
        let inbox = self.db.select_one::<Userod>(reply_to)?.map_or(0, |u| u.task_list_in_box);
        if inbox == 0 {
            return fail("No inbox has been set up for this user yet.");
        }
        let list_old = e.task.task_list_num;
        e.task.task_list_num = inbox;
        e.list_desc = self.db.select_one::<TaskList>(inbox)?.map_or(String::new(), |l| l.descript);
        self.task_save_cur(e)?;
        let me = self.user.user_num;
        self.task_signal(InvalidType::TaskPopup, true, e.task.task_num)?;
        self.add_unreads(e.task.task_num, me)?;
        self.task_send_signals(e, list_old)?;
        self.task_closing_read(e)
    }

    /// Change User (From): the task's author becomes the user who logged on in the simple switch (not for a new task).
    pub fn task_edit_change_user(&mut self, e: &mut TaskEdit, name: &str, password: &str) -> Result<()> {
        if e.is_new {
            return fail("From User cannot be changed on new tasks. Save the task first.");
        }
        let u = crate::auth::check_user_password(&mut self.db, name, password)?;
        e.task.user_num = u.user_num;
        e.user_name = u.user_name;
        Ok(())
    }

    /// FormOpenDental.RefreshOpenTasksOrPopupNewTasks and TaskPopupHelper for signals just read: the tasks named by
    /// TaskPopup signals that pop up for this user (not open already, not a future reminder, not this user's own
    /// task or last note unless a reminder, in a list this user subscribes to or under one, the list not blocked),
    /// each opened as a popup; a reminder shown gets 24.3's TaskReminderPopup entry.
    pub fn task_popups(&mut self, signals: &[Signalod], open: &[i64]) -> Result<Vec<TaskEdit>> {
        let me = self.user.user_num;
        let mut nums: Vec<i64> = vec![];
        for sig in signals {
            if sig.i_type == InvalidType::TaskPopup && sig.f_key_type == "Task" && !open.contains(&sig.f_key) && !nums.contains(&sig.f_key) {
                nums.push(sig.f_key);
            }
        }
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let now = client_now();
        let subs: Vec<i64> = self.db.rows("SELECT TaskListNum FROM tasksubscription WHERE UserNum = ? AND TaskListNum != 0", (me,))?.iter().map(|r| r[0].as_i64()).collect();
        let blocked: Vec<i64> = self
            .db
            .select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (me, UserOdFkeyType::TaskListBlock.0))?
            .iter()
            .filter(|p| p.value_string == "1" || p.value_string.eq_ignore_ascii_case("true"))
            .map(|p| p.fkey)
            .collect();
        let mut out = vec![];
        for n in nums {
            let Some(t) = self.db.select_one::<Task>(n)? else { continue };
            if t.date_time_entry > now && t.reminder_type != TaskReminderType::NoReminder {
                continue;
            }
            if t.reminder_type == TaskReminderType::NoReminder {
                let notes = self.db.select::<TaskNote>("WHERE TaskNum = ? ORDER BY DateTimeNote", (n,))?;
                let sender = notes.last().map_or(t.user_num, |x| x.user_num);
                if sender == me {
                    continue;
                }
            }
            // Subscribed to the list or one of its ancestors (TaskLists.IsAncestor walks up from the task's list).
            let mut subscribed = subs.contains(&t.task_list_num);
            if !subscribed {
                let mut p = t.task_list_num;
                let mut guard = 0;
                while p != 0 && guard < 100 {
                    guard += 1;
                    p = self.db.rows("SELECT Parent FROM tasklist WHERE TaskListNum = ?", (p,))?.first().map_or(0, |r| r[0].as_i64());
                    if subs.contains(&p) {
                        subscribed = true;
                        break;
                    }
                }
            }
            if !subscribed || blocked.contains(&t.task_list_num) {
                continue;
            }
            let mut e = self.task_edit_open(n)?;
            e.is_popup = true;
            if t.reminder_type != TaskReminderType::NoReminder {
                self.task_log(EnumPermType::TaskReminderPopup, &format!("Reminder task {n} shown to user"), Some(&t))?;
            }
            out.push(e);
        }
        Ok(out)
    }

    // ---- the control's actions ----

    fn grid_task(&mut self, task_num: i64) -> Result<Task> {
        match self.db.select_one::<Task>(task_num)? {
            Some(t) => Ok(t),
            None => fail("Please select a valid task."),
        }
    }

    /// Done (toolbar or menu).
    pub fn tasks_done(&mut self, v: &mut TaskView, task_num: i64) -> Result<()> {
        let old = self.grid_task(task_num)?;
        let mut t = old.clone();
        t.task_status = TaskStatusEnum::Done;
        if t.date_time_finished.year() < 1880 {
            t.date_time_finished = client_now();
        }
        self.task_update(&t, &old, false)?;
        self.delete_unreads(t.task_num)?;
        let mut h = hist_of(&old);
        h.user_num_hist = self.user.user_num;
        self.task_hist(h)?;
        self.task_signal(InvalidType::Task, true, t.task_num)?;
        self.tasks_refresh(v, false)
    }

    /// Mark as Read.
    pub fn tasks_mark_read(&mut self, v: &mut TaskView, task_num: i64) -> Result<()> {
        let t = self.grid_task(task_num)?;
        let me = self.user.user_num;
        let unread = self.is_unread(me, t.task_num)?;
        if self.tracked()? {
            if v.tab == TaskTab::UserNew || (v.tab == TaskTab::PatientTickets && unread) {
            } else {
                let inbox = if matches!(v.tab, TaskTab::OpenTickets | TaskTab::PatientTickets) {
                    self.db
                        .rows("SELECT userod.UserNum FROM taskancestor INNER JOIN userod ON userod.TaskListInBox=taskancestor.TaskListNum WHERE taskancestor.TaskNum = ? LIMIT 1", (t.task_num,))?
                        .first()
                        .map_or(0, |r| r[0].as_i64())
                } else if let Some(first) = v.tree.first() {
                    self.db.rows("SELECT UserNum FROM userod WHERE TaskListInBox = ?", (first.task_list_num,))?.first().map_or(0, |r| r[0].as_i64())
                } else {
                    return fail("Please setup task lists before marking tasks as read.");
                };
                if inbox != 0 && inbox != me {
                    return fail("Not allowed to mark off tasks in someone else's inbox.");
                }
            }
            if unread {
                let reminder = !self.uses_repeating()? && !t.reminder_group_id.is_empty() && t.reminder_type != TaskReminderType::NoReminder;
                if reminder && t.date_time_entry > client_now() {
                    self.tasks_refresh(v, false)?;
                    return fail("Not allowed to mark future Reminders as read.");
                }
                self.set_read(me, &[t.task_num])?;
            }
            self.task_signal(InvalidType::Task, true, t.task_num)?;
        } else if t.task_status == TaskStatusEnum::New {
            let mut n = t.clone();
            n.task_status = TaskStatusEnum::Viewed;
            self.task_update(&n, &t, false)?;
            self.task_signal(InvalidType::Task, true, n.task_num)?;
        }
        self.tasks_refresh(v, false)
    }

    /// Delete for a task (after "Delete Task?").
    pub fn tasks_delete_task(&mut self, v: &mut TaskView, task_num: i64) -> Result<String> {
        self.require(EnumPermType::TaskDelete)?;
        let Some(t) = self.db.select_one::<Task>(task_num)? else { return fail("Task already deleted.") };
        if t.task_list_num == 0 {
            self.task_log(EnumPermType::TaskEdit, "Deleted task", Some(&t))?;
        } else {
            // 24.3 looks for the selected row as a list here, which a task row never is.
            self.task_log(EnumPermType::TaskEdit, "Deleted task from tasklist. Task list no longer exists.", Some(&t))?;
        }
        let docs = self.db.rows("SELECT COUNT(*) FROM taskattachment WHERE TaskNum = ? AND DocNum != 0", (t.task_num,))?[0][0].as_i64();
        self.task_delete_rows(t.task_num)?;
        self.task_signal(InvalidType::TaskList, false, t.task_list_num)?;
        self.task_signal(InvalidType::Task, true, t.task_num)?;
        let mut h = hist_of(&t);
        h.user_num = self.user.user_num;
        self.task_hist(h)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::TaskDelete, 0, &format!("Task {} deleted", t.task_num), 0)?;
        self.tasks_refresh(v, false)?;
        Ok(if docs > 0 { "This task has linked document(s). The task attachments have been deleted and the documents can be deleted via the imaging module, if desired.".into() } else { String::new() })
    }

    /// Delete for a list: only an empty list that is no one's inbox (the caller asks "Delete this empty list?"
    /// after `tasks_delete_list_check`).
    pub fn tasks_delete_list_check(&mut self, list_num: i64) -> Result<()> {
        let tasks = self.db.select::<Task>("WHERE TaskListNum = ?", (list_num,))?;
        let lists = self.db.rows("SELECT COUNT(*) FROM tasklist WHERE Parent = ?", (list_num,))?[0][0].as_i64();
        if !tasks.is_empty() || lists > 0 {
            let normal = tasks.iter().filter(|t| t.reminder_group_id.is_empty()).count();
            let reminder = tasks.len() - normal;
            return fail(format!(
                "Not allowed to delete a list unless it's empty.  This task list contains:\r\n{normal} normal tasks\r\n{reminder} reminder tasks\r\n0 filtered tasks\r\n{lists} task lists"
            ));
        }
        if self.db.rows("SELECT COUNT(*) FROM userod WHERE TaskListInBox = ?", (list_num,))?[0][0].as_i64() != 0 {
            return fail("Not allowed to delete task list because it is attached to a user inbox.");
        }
        Ok(())
    }

    pub fn tasks_delete_list(&mut self, v: &mut TaskView, list_num: i64) -> Result<()> {
        self.tasks_delete_list_check(list_num)?;
        let Some(l) = self.db.select_one::<TaskList>(list_num)? else { return Ok(()) };
        self.db.execute("DELETE FROM tasksubscription WHERE TaskListNum = ?", (list_num,))?;
        self.db.execute("DELETE FROM tasklist WHERE TaskListNum = ?", (list_num,))?;
        self.task_signal(InvalidType::TaskList, false, l.parent)?;
        self.tasks_refresh(v, false)
    }

    /// Cut.
    pub fn tasks_cut(&mut self, clip: &mut TaskClip, list: Option<TaskList>, task: Option<Task>) {
        clip.was_cut = true;
        clip.list = list.clone();
        clip.task = if list.is_some() { None } else { task };
    }

    /// Copy (a copied reminder gets a new group at once).
    pub fn tasks_copy(&mut self, clip: &mut TaskClip, list: Option<TaskList>, task: Option<Task>) -> Result<()> {
        if let Some(l) = list {
            clip.list = Some(l);
            clip.task = None;
        } else if let Some(mut t) = task {
            clip.list = None;
            if self.db.pref("TasksForApptAllowMultiple")?.as_deref() != Some("1") && t.object_type == TaskObjectType::Appointment && t.key_num > 0 {
                return fail("Not allowed to copy Tasks with Appointments attached.");
            }
            if !t.reminder_group_id.is_empty() {
                self.set_reminder_group(&mut t)?;
            }
            clip.task = Some(t);
        }
        clip.was_cut = false;
        Ok(())
    }

    fn full_path(&mut self, list_num: i64) -> Result<String> {
        let Some(mut l) = self.db.select_one::<TaskList>(list_num)? else { return Ok(String::new()) };
        let mut s = l.descript.clone();
        let mut guard = 0;
        while l.parent != 0 && guard < 100 {
            guard += 1;
            match self.db.select_one::<TaskList>(l.parent)? {
                Some(p) => {
                    s = format!("{}/{s}", p.descript);
                    l = p;
                }
                None => break,
            }
        }
        Ok(s)
    }

    fn list_update(&mut self, l: &TaskList) -> Result<()> {
        Self::list_checks(l)?;
        let old = self.db.select_one::<TaskList>(l.task_list_num)?.unwrap_or_default();
        self.db.update(l, &old)?;
        Ok(())
    }

    fn list_checks(l: &TaskList) -> Result<()> {
        if l.is_repeating && l.date_tl.year() > 1880 {
            return fail("TaskList cannot be tagged repeating and also have a date.");
        }
        if l.parent == 0 && l.date_tl.year() > 1880 && l.date_type == TaskDateType::None {
            return fail("A TaskList with a date must also have a type selected.");
        }
        if l.is_repeating && l.parent != 0 && l.date_type != TaskDateType::None {
            return fail("In repeating tasklists, only the main parents can have a task status.");
        }
        Ok(())
    }

    fn child_lists(&mut self, n: i64) -> Result<Vec<TaskList>> {
        Ok(self.db.select::<TaskList>("WHERE Parent = ? ORDER BY Descript,DateTimeEntry", (n,))?)
    }

    /// MoveTaskList: the list saved, its children moved under it (recursively), its tasks' ancestors rebuilt.
    fn move_task_list(&mut self, l: &TaskList, in_main_or_user: bool) -> Result<()> {
        let children = self.child_lists(l.task_list_num)?;
        let tasks: Vec<i64> = self.db.select::<Task>("WHERE TaskListNum = ? ORDER BY DateTimeEntry", (l.task_list_num,))?.iter().map(|t| t.task_num).collect();
        self.list_update(l)?;
        for mut c in children {
            c.parent = l.task_list_num;
            if l.is_repeating {
                c.is_repeating = true;
                c.date_tl = min_date();
            } else {
                c.is_repeating = false;
            }
            c.from_num = 0;
            if !in_main_or_user {
                c.date_tl = min_date();
                c.date_type = TaskDateType::None;
            }
            self.move_task_list(&c, in_main_or_user)?;
        }
        self.sync_ancestors_many(&tasks, l.task_list_num, l.parent)
    }

    /// Paste.
    pub fn tasks_paste(&mut self, v: &mut TaskView, clip: &mut TaskClip) -> Result<()> {
        let target = v.tree.last().map(|l| l.task_list_num);
        let me = self.user.user_num;
        if let Some(cl) = clip.list.clone() {
            if !clip.was_cut {
                return Ok(());
            }
            let mut n = cl.clone();
            let parent_old = cl.parent;
            if let Some(p) = target {
                n.parent = p;
                if v.tab == TaskTab::Repeating {
                    n.date_tl = min_date();
                } else if matches!(v.tab, TaskTab::ByDate | TaskTab::ByWeek | TaskTab::ByMonth) {
                    n.date_tl = min_date();
                    n.date_type = TaskDateType::None;
                }
            } else {
                n.parent = 0;
                match v.tab {
                    TaskTab::ForUser => return fail("Not allowed to paste directly to the trunk of this tab.  Try using the subscription feature instead."),
                    TaskTab::Main | TaskTab::Reminders => {
                        n.date_tl = min_date();
                        n.date_type = TaskDateType::None;
                    }
                    TaskTab::Repeating => n.date_tl = min_date(),
                    TaskTab::ByDate | TaskTab::ByWeek | TaskTab::ByMonth => {
                        n.date_tl = v.date;
                        n.date_type = dated_type(v.tab);
                    }
                    _ => return fail("Pasting into this tab is not built yet in this program."),
                }
            }
            n.is_repeating = v.tab == TaskTab::Repeating;
            n.from_num = 0;
            if cl.task_list_num == n.parent {
                return fail("Cannot cut and paste a task list into itself.  Please move it into a different task list.");
            }
            let mut is_ancestor = false;
            let mut p = n.parent;
            let mut guard = 0;
            while p != 0 && guard < 100 {
                guard += 1;
                p = self.db.rows("SELECT Parent FROM tasklist WHERE TaskListNum = ?", (p,))?.first().map_or(0, |r| r[0].as_i64());
                if p == cl.task_list_num {
                    is_ancestor = true;
                    break;
                }
            }
            if is_ancestor {
                for mut c in self.child_lists(n.task_list_num)? {
                    c.parent = parent_old;
                    self.list_update(&c)?;
                }
                self.list_update(&n)?;
            } else {
                let main = matches!(v.tab, TaskTab::ForUser | TaskTab::Main | TaskTab::Reminders);
                self.move_task_list(&n, main)?;
            }
            if parent_old != 0 {
                self.task_signal(InvalidType::TaskList, false, parent_old)?;
            }
            if n.parent != 0 {
                self.task_signal(InvalidType::TaskList, false, n.parent)?;
            }
            clip.was_cut = false;
            return self.tasks_refresh(v, false);
        }
        let Some(ct) = clip.task.clone() else { return Ok(()) };
        let mut n = ct.clone();
        let list_old = ct.task_list_num;
        if let Some(p) = target {
            n.task_list_num = p;
            if v.tab == TaskTab::Repeating {
                n.date_task = min_date();
            } else if matches!(v.tab, TaskTab::ByDate | TaskTab::ByWeek | TaskTab::ByMonth) {
                n.date_task = min_date();
                n.date_type = TaskDateType::None;
            }
        } else {
            n.task_list_num = 0;
            match v.tab {
                TaskTab::ForUser => return fail("Tasks may not be pasted directly to the trunk of this tab.  Try pasting within a list instead."),
                TaskTab::Main | TaskTab::Reminders => {
                    n.date_task = min_date();
                    n.date_type = TaskDateType::None;
                }
                TaskTab::Repeating => n.date_task = min_date(),
                TaskTab::ByDate | TaskTab::ByWeek | TaskTab::ByMonth => {
                    n.date_task = v.date;
                    n.date_type = dated_type(v.tab);
                }
                _ => return fail("Pasting into this tab is not built yet in this program."),
            }
        }
        n.is_repeating = v.tab == TaskTab::Repeating;
        n.from_num = 0;
        if !n.reminder_group_id.is_empty() {
            self.set_reminder_group(&mut n)?;
        }
        if clip.was_cut && self.task_altered(&ct)? {
            self.tasks_refresh(v, false)?;
            return fail("Not allowed to move because the task has been altered by someone else.");
        }
        let descript;
        if clip.was_cut {
            if list_old == n.task_list_num {
                return Ok(());
            }
            descript = format!("This task was cut from task list {} and pasted into {}", self.full_path(ct.task_list_num)?, self.full_path(n.task_list_num)?);
            self.task_update(&n, &ct, false)?;
            self.task_signal(InvalidType::TaskList, false, list_old)?;
            self.task_signal(InvalidType::Task, true, ct.task_num)?;
        } else {
            let notes = self.db.select::<TaskNote>("WHERE TaskNum = ? ORDER BY DateTimeNote", (n.task_num,))?;
            self.task_insert(&mut n)?;
            self.task_signal(InvalidType::Task, true, n.task_num)?;
            descript = format!("This task was copied from task {} in task list {}", ct.task_num, self.full_path(ct.task_list_num)?);
            for note in notes {
                let mut x = note.clone();
                x.task_num = n.task_num;
                self.db.insert(&mut x)?;
                // Insert stamps the time; the update puts the note's own time back.
                let stamped = self.db.select_one::<TaskNote>(x.task_note_num)?.unwrap_or_default();
                let mut back = stamped.clone();
                back.date_time_note = note.date_time_note;
                self.db.update(&back, &stamped)?;
            }
        }
        let mut h = hist_of(&n);
        h.descript = descript;
        h.user_num = me;
        self.task_hist(h)?;
        self.task_signal(InvalidType::TaskPopup, true, n.task_num)?;
        self.add_unreads(n.task_num, me)?;
        self.task_signal(InvalidType::TaskList, false, n.task_list_num)?;
        if ct.object_type == TaskObjectType::Appointment && ct.key_num != 0 && clip.was_cut && self.db.pref("TasksForApptAllowMultiple")?.as_deref() != Some("1") {
            clip.task = None;
            clip.list = None;
        }
        clip.was_cut = false;
        self.tasks_refresh(v, false)
    }

    /// Tasks.RefreshChildren's tasks in TaskComparer order (unread first when tracked by user, priority, entry time);
    /// `normal` leaves out future reminders (TaskType.Normal), else all (TaskType.All).
    fn child_tasks_sorted(&mut self, list_num: i64, normal: bool) -> Result<Vec<Task>> {
        let user = self.user.user_num;
        let clause = if normal { " AND NOT(COALESCE(ReminderGroupId,'') != '' AND DateTimeEntry > NOW())" } else { "" };
        let mut tasks = self.db.select::<Task>(&format!("WHERE TaskListNum = ?{clause} ORDER BY DateTimeEntry"), (list_num,))?;
        let tracked = self.db.pref("TasksNewTrackedByUser")?.as_deref() == Some("1");
        let unread: Vec<i64> = self.db.rows("SELECT TaskNum FROM taskunread WHERE UserNum = ?", (user,))?.iter().map(|r| r[0].as_i64()).collect();
        let defs = self.db.select::<Def>("WHERE Category = ?", (DefCat::TaskPriorities.0,))?;
        let default_pri = defs.iter().filter(|d| !d.is_hidden).find(|d| d.item_value.to_uppercase() == "D").map_or(0, |d| d.def_num);
        let order = |n: i64| -> i32 {
            let n = if n == 0 { default_pri } else { n };
            defs.iter().find(|d| d.def_num == n).map_or(0, |d| d.item_order)
        };
        crate::dotnet_sort::sort_by(&mut tasks, |a, b| {
            let (ua, ub) = (unread.contains(&a.task_num), unread.contains(&b.task_num));
            if tracked && ua != ub {
                return ub.cmp(&ua);
            }
            if a.priority_def_num != b.priority_def_num {
                return order(a.priority_def_num).cmp(&order(b.priority_def_num));
            }
            a.date_time_entry.cmp(&b.date_time_entry)
        });
        Ok(tasks)
    }

    /// FormTaskHist: one row per change (Create Date, Edit Date, Editing User, Changes), each history entry compared
    /// with the next and the last with the task as it is now (TaskHists.GetChangesDescription).
    pub fn task_history(&mut self, task_num: i64) -> Result<Vec<[String; 4]>> {
        let hists = self.db.select::<TaskHist>("WHERE TaskNum = ? ORDER BY DateTStamp", (task_num,))?;
        let users: std::collections::HashMap<i64, String> = self.db.select::<Userod>("", ())?.into_iter().map(|u| (u.user_num, u.user_name)).collect();
        let defs: std::collections::HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::TaskPriorities.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let lists: std::collections::HashMap<i64, String> = self.db.select::<TaskList>("", ())?.into_iter().map(|l| (l.task_list_num, l.descript)).collect();
        let uname = |n: i64| users.get(&n).cloned().unwrap_or_else(|| format!("INVALID ({n})"));
        let dt = crate::format::date_time;
        let tf = |b: bool| if b { "True" } else { "False" };
        let changes = |h: &TaskHist, n: &TaskHist| -> String {
            const CUT: &str = "This task was cut from task list ";
            const COPY: &str = "This task was copied from task ";
            if h.descript.starts_with(CUT) || h.descript.starts_with(COPY) {
                return h.descript.clone();
            }
            if h.date_time_entry == min_dt() {
                return "New task.".into();
            }
            let mut sb = String::new();
            if n.task_list_num != h.task_list_num {
                let one = lists.get(&h.task_list_num).cloned().unwrap_or_else(|| "(DELETED)".into());
                let two = lists.get(&n.task_list_num).cloned().unwrap_or_else(|| "(DELETED)".into());
                sb += &format!("Task list changed from {one} to {two}.\r\n");
            }
            if n.object_type != h.object_type {
                sb += &format!("Task attachment changed from {} to {}.\r\n", h.object_type.name(), n.object_type.name());
            }
            if n.key_num != h.key_num {
                sb += "Task account attachment changed.\r\n";
            }
            if n.descript != h.descript && !n.descript.starts_with(CUT) && !n.descript.starts_with(COPY) {
                sb += "Task description changed.\r\n";
            }
            if n.task_status != h.task_status {
                sb += &format!("Task status changed from {} to {}.\r\n", h.task_status.name(), n.task_status.name());
            }
            if n.date_time_entry != h.date_time_entry {
                sb += &format!("Task date added changed from {} to {}.\r\n", dt(h.date_time_entry), dt(n.date_time_entry));
            }
            if n.user_num != h.user_num {
                sb += &format!("Task author changed from {} to {}.\r\n", uname(h.user_num), uname(n.user_num));
            }
            if n.date_time_finished != h.date_time_finished {
                sb += &format!("Task date finished changed from {} to {}.\r\n", dt(h.date_time_finished), dt(n.date_time_finished));
            }
            if n.priority_def_num != h.priority_def_num {
                let name = |d: i64| defs.get(&d).cloned().unwrap_or_default();
                sb += &format!("Task priority changed from {} to {}.\r\n", name(h.priority_def_num), name(n.priority_def_num));
            }
            if h.is_note_change {
                sb += "Task notes changed.";
            }
            if h.is_read_only != n.is_read_only {
                sb += &format!("Task IsReadOnly changed from {} to {}.\r\n", tf(h.is_read_only), tf(n.is_read_only));
            }
            sb
        };
        let row = |h: &TaskHist, n: &TaskHist, created: NaiveDateTime| -> [String; 4] {
            let who = if h.user_num_hist == 0 { h.user_num } else { h.user_num_hist };
            [dt(created), dt(h.date_t_stamp), uname(who), changes(h, n)]
        };
        let mut rows = vec![];
        for i in 1..hists.len() {
            let (h, n) = (&hists[i - 1], &hists[i]);
            let created = if h.date_time_entry == min_dt() { n.date_time_entry } else { h.date_time_entry };
            rows.push(row(h, n, created));
        }
        if let Some(last) = hists.last() {
            if let Some(t) = self.db.select_one::<Task>(task_num)? {
                let n = hist_of(&t);
                let created = if last.date_time_entry == min_dt() { n.date_time_entry } else { last.date_time_entry };
                rows.push(row(last, &n, created));
            }
        }
        Ok(rows)
    }

    /// UserControlTasks.AnyAreMarkedComplete: a done task anywhere under the list.
    fn any_marked_complete(&mut self, list_num: i64) -> Result<bool> {
        for c in self.child_lists(list_num)? {
            if self.any_marked_complete(c.task_list_num)? {
                return Ok(true);
            }
        }
        Ok(self.child_tasks_sorted(list_num, true)?.iter().any(|t| t.task_status == TaskStatusEnum::Done))
    }

    /// UserControlTasks.DeleteEntireList: children first, then the list (TaskLists.Delete's refusal for an inbox is
    /// shown by 24.3 in a message box and the rest goes on; here it is skipped quietly).
    fn delete_entire_list(&mut self, l: &TaskList) -> Result<()> {
        for c in self.child_lists(l.task_list_num)? {
            self.delete_entire_list(&c)?;
        }
        for t in self.child_tasks_sorted(l.task_list_num, false)? {
            self.task_delete_rows(t.task_num)?;
        }
        let children = self.db.rows("SELECT COUNT(*) FROM tasklist WHERE Parent = ?", (l.task_list_num,))?[0][0].as_i64();
        let tasks = self.db.rows("SELECT COUNT(*) FROM task WHERE TaskListNum = ?", (l.task_list_num,))?[0][0].as_i64();
        let inbox = self.db.rows("SELECT COUNT(*) FROM userod WHERE TaskListInBox = ?", (l.task_list_num,))?[0][0].as_i64();
        if children == 0 && tasks == 0 && inbox == 0 {
            self.db.execute("DELETE FROM tasklist WHERE TaskListNum = ?", (l.task_list_num,))?;
        }
        Ok(())
    }

    /// UserControlTasks.DuplicateExistingList for a copy (not a cut): the list inserted, its child lists duplicated under
    /// it and its tasks copied with their notes.
    fn duplicate_list(&mut self, mut n: TaskList, in_main_or_user: bool) -> Result<()> {
        let orig = n.task_list_num;
        let children = self.child_lists(orig)?;
        let tasks = self.child_tasks_sorted(orig, false)?;
        Self::list_checks(&n)?;
        n.task_list_num = 0;
        self.db.insert(&mut n)?;
        for mut c in children {
            c.parent = n.task_list_num;
            if n.is_repeating {
                c.is_repeating = true;
                c.date_tl = min_date();
            } else {
                c.is_repeating = false;
            }
            c.from_num = 0;
            if !in_main_or_user {
                c.date_tl = min_date();
                c.date_type = TaskDateType::None;
            }
            self.duplicate_list(c, in_main_or_user)?;
        }
        for mut t in tasks {
            t.task_list_num = n.task_list_num;
            if n.is_repeating {
                t.is_repeating = true;
                t.date_task = min_date();
            } else {
                t.is_repeating = false;
            }
            t.from_num = 0;
            if !in_main_or_user {
                t.date_task = min_date();
                t.date_type = TaskDateType::None;
            }
            if !t.reminder_group_id.is_empty() {
                self.set_reminder_group(&mut t)?;
            }
            let notes = self.db.select::<TaskNote>("WHERE TaskNum = ? ORDER BY DateTimeNote", (t.task_num,))?;
            self.task_insert(&mut t)?;
            for note in notes {
                let mut x = note.clone();
                x.task_num = t.task_num;
                self.db.insert(&mut x)?;
                let stamped = self.db.select_one::<TaskNote>(x.task_note_num)?.unwrap_or_default();
                let mut back = stamped.clone();
                back.date_time_note = note.date_time_note;
                self.db.update(&back, &stamped)?;
            }
        }
        Ok(())
    }

    /// The dated trunk automation (UserControlTasks.FillGrid, By Date/Week/Month with no list open): copies made from
    /// repeating lists with nothing checked off, and copies of repeating tasks still new, are cleared; then each
    /// repeating list and task of the tab's type not yet copied is copied onto the date shown. True when anything
    /// changed (the caller fills again).
    pub(crate) fn tasks_dated_trunk(&mut self, v: &TaskView, rep_lists: Vec<TaskList>, rep_tasks: Vec<Task>) -> Result<bool> {
        let mut changed = false;
        let mut lists_left: Vec<TaskList> = vec![];
        for li in &v.lists {
            let l = &li.list;
            if l.from_num == 0 {
                lists_left.push(l.clone());
                continue;
            }
            if !self.any_marked_complete(l.task_list_num)? {
                self.delete_entire_list(l)?;
                changed = true;
            } else {
                lists_left.push(l.clone());
            }
        }
        let mut tasks_left: Vec<Task> = vec![];
        for ti in &v.tasks {
            let t = &ti.task;
            if t.from_num != 0 && t.task_status == TaskStatusEnum::New {
                self.task_delete_rows(t.task_num)?;
                changed = true;
            } else {
                tasks_left.push(t.clone());
            }
        }
        for mut l in rep_lists {
            if lists_left.iter().any(|x| x.from_num == l.task_list_num) {
                continue;
            }
            l.date_tl = v.date;
            l.from_num = l.task_list_num;
            l.is_repeating = false;
            l.parent = 0;
            l.object_type = TaskObjectType::None;
            self.duplicate_list(l, true)?;
            changed = true;
        }
        for mut t in rep_tasks {
            if tasks_left.iter().any(|x| x.from_num == t.task_num) {
                continue;
            }
            t.date_task = v.date;
            t.from_num = t.task_num;
            t.is_repeating = false;
            t.task_list_num = 0;
            self.task_insert(&mut t)?;
            changed = true;
        }
        Ok(changed)
    }

    /// The user's subscribed tasks not done (Tasks.GetNewTasksThisUser) that are reminders.
    fn subscribed_reminders(&mut self, user: i64) -> Result<Vec<(i64, NaiveDateTime, bool)>> {
        if self.uses_repeating()? {
            return Ok(vec![]);
        }
        let rows = self.db.rows(
            "SELECT task.TaskNum,task.DateTimeEntry,CASE WHEN(taskunread.TaskNum IS NOT NULL) THEN 1 ELSE 0 END FROM taskancestor \
             INNER JOIN task ON task.TaskNum=taskancestor.TaskNum AND TaskStatus != 2 INNER JOIN tasklist ON tasklist.TaskListNum=taskancestor.TaskListNum \
             INNER JOIN tasksubscription ON tasksubscription.TaskListNum=tasklist.TaskListNum AND tasksubscription.UserNum=? \
             LEFT JOIN taskunread ON taskunread.TaskNum=task.TaskNum AND taskunread.UserNum=? WHERE task.ReminderGroupId != '' AND task.ReminderType != 0",
            (user, user),
        )?;
        Ok(rows.iter().map(|r| (r[0].as_i64(), r[1].as_date_time(), r[2].as_i64() != 0)).collect())
    }

    /// Subscribe: past reminders newly reached are marked read; future ones unread.
    pub fn tasks_subscribe(&mut self, v: &mut TaskView, list_num: i64) -> Result<()> {
        let me = self.user.user_num;
        let existing: Vec<i64> = self.db.select::<TaskSubscription>("WHERE UserNum = ?", (me,))?.iter().map(|s| s.task_list_num).collect();
        if existing.contains(&list_num) {
            return fail("User already subscribed.");
        }
        let before: Vec<i64> = self.subscribed_reminders(me)?.iter().map(|x| x.0).collect();
        let mut s = TaskSubscription { user_num: me, task_list_num: list_num, ..Default::default() };
        self.db.insert(&mut s)?;
        let now = client_now();
        let newly: Vec<i64> = self.subscribed_reminders(me)?.into_iter().filter(|x| !before.contains(&x.0) && x.1 < now).map(|x| x.0).collect();
        self.set_read(me, &newly)?;
        // Reminders read in the list (and its lists) that fall due later become unread for this user.
        let mut future: Vec<i64> = vec![];
        let mut stack = vec![list_num];
        while let Some(l) = stack.pop() {
            if existing.contains(&l) {
                continue;
            }
            for c in self.child_lists(l)? {
                stack.push(c.task_list_num);
            }
            let inbox = self.db.rows("SELECT UserNum FROM userod WHERE TaskListInBox = ?", (l,))?.first().map_or(0, |r| r[0].as_i64());
            let reader = if inbox > 0 { inbox } else { me };
            for r in self.db.rows(
                "SELECT task.TaskNum,task.DateTimeEntry,(SELECT COUNT(*) FROM taskunread WHERE taskunread.TaskNum=task.TaskNum AND taskunread.UserNum=?) FROM task \
                 WHERE TaskListNum=? AND COALESCE(task.ReminderGroupId,'') != '' AND TaskStatus != 2",
                (reader, l),
            )? {
                if r[2].as_i64() == 0 && r[1].as_date_time() >= now {
                    future.push(r[0].as_i64());
                }
            }
        }
        for t in future {
            let mut u = TaskUnread { task_num: t, user_num: me, ..Default::default() };
            self.db.insert(&mut u)?;
        }
        self.tasks_refresh(v, false)
    }

    /// Unsubscribe: future reminders no longer reached are marked read.
    pub fn tasks_unsubscribe(&mut self, v: &mut TaskView, list_num: i64) -> Result<()> {
        let me = self.user.user_num;
        let now = client_now();
        let before: Vec<i64> = self.subscribed_reminders(me)?.into_iter().filter(|x| x.1 >= now).map(|x| x.0).collect();
        self.db.execute("DELETE FROM tasksubscription WHERE UserNum = ? AND TaskListNum = ?", (me, list_num))?;
        let after: Vec<i64> = self.subscribed_reminders(me)?.into_iter().filter(|x| x.1 >= now).map(|x| x.0).collect();
        let gone: Vec<i64> = before.into_iter().filter(|t| !after.contains(t)).collect();
        self.set_read(me, &gone)?;
        self.tasks_refresh(v, false)
    }

    /// Send to Me: the task moves to the user's inbox and opens as a popup.
    pub fn tasks_send_to_me(&mut self, v: &mut TaskView, task_num: i64) -> Result<TaskEdit> {
        if self.user.task_list_in_box == 0 {
            return fail("You do not have an inbox.");
        }
        let old = self.grid_task(task_num)?;
        let mut t = old.clone();
        t.task_list_num = self.user.task_list_in_box;
        self.task_update(&t, &old, false)?;
        let mut h = hist_of(&old);
        h.user_num_hist = self.user.user_num;
        self.task_hist(h)?;
        self.task_signal(InvalidType::TaskList, false, old.task_list_num)?;
        self.task_signal(InvalidType::TaskList, false, t.task_list_num)?;
        self.task_signal(InvalidType::Task, true, t.task_num)?;
        self.tasks_refresh(v, false)?;
        let t = self.grid_task(task_num)?;
        let mut e = self.task_edit_load(t.clone(), t, false)?;
        e.is_popup = true;
        if !e.check_done {
            e.check_new = false;
            e.has_status_changed = true;
        }
        Ok(e)
    }

    /// Set Priority (right-click).
    pub fn tasks_set_priority(&mut self, v: &mut TaskView, task_num: i64, def_num: i64) -> Result<()> {
        let old = self.grid_task(task_num)?;
        let mut t = old.clone();
        t.priority_def_num = def_num;
        self.task_update(&t, &old, false)?;
        let mut h = hist_of(&old);
        h.user_num_hist = self.user.user_num;
        self.task_hist(h)?;
        self.task_signal(InvalidType::Task, true, t.task_num)?;
        self.tasks_refresh(v, false)
    }

    /// Archive (after "Archiving a task list will remove all Subscribers. Continue?").
    pub fn tasks_archive(&mut self, v: &mut TaskView, list_num: i64) -> Result<()> {
        let Some(mut l) = self.db.select_one::<TaskList>(list_num)? else { return fail("Could not archive task list.") };
        if l.task_list_status == TaskListStatusEnum::Active {
            l.task_list_status = TaskListStatusEnum::Archived;
            self.list_update(&l)?;
            self.db.execute("UPDATE task SET ReminderType=0 WHERE TaskListNum = ?", (list_num,))?;
            self.db.execute("DELETE FROM tasksubscription WHERE TaskListNum = ?", (list_num,))?;
            self.db.execute("UPDATE userod SET TaskListInBox=0 WHERE TaskListInBox = ?", (list_num,))?;
            let mut sig = Signalod { i_type: InvalidType::Security, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        self.task_signal(InvalidType::TaskList, false, l.parent)?;
        self.tasks_refresh(v, false)
    }

    pub fn tasks_unarchive(&mut self, v: &mut TaskView, list_num: i64) -> Result<()> {
        let Some(mut l) = self.db.select_one::<TaskList>(list_num)? else { return Ok(()) };
        if l.task_list_status == TaskListStatusEnum::Archived {
            l.task_list_status = TaskListStatusEnum::Active;
            self.list_update(&l)?;
        }
        self.task_signal(InvalidType::TaskList, false, l.parent)?;
        self.tasks_refresh(v, false)
    }

    // ---- the list window ----

    /// Add List.
    pub fn task_list_new(&mut self, v: &TaskView) -> Result<TaskListEdit> {
        self.require(EnumPermType::TaskListCreate)?;
        if v.tab == TaskTab::ForUser && v.tree.is_empty() {
            return fail("Not allowed to add a task list to the trunk of the user tab.  Either use the subscription feature, or add it to a child list.");
        }
        if v.tab == TaskTab::UserNew {
            return fail("Not allowed to add items to the 'New' tab.");
        }
        if v.tab == TaskTab::PatientTickets {
            return fail("Not allowed to add a task list to the 'Patient Tasks' tab.");
        }
        if matches!(v.tab, TaskTab::ByDate | TaskTab::ByWeek | TaskTab::ByMonth) {
            return fail("Not allowed to add a repeating task list here. Changes to repeating task lists can only be made in the Repeating(setup) tab.");
        }
        let l = TaskList { parent: v.tree.last().map_or(0, |l| l.task_list_num), is_repeating: v.tab == TaskTab::Repeating, date_tl: min_date(), global_task_filter_type: EnumTaskFilterType::Default, ..Default::default() };
        Ok(Self::list_edit_of(l, true))
    }

    pub fn task_list_open(&mut self, list_num: i64) -> Result<TaskListEdit> {
        let Some(l) = self.db.select_one::<TaskList>(list_num)? else { return fail("Please select a valid task or task list.") };
        Ok(Self::list_edit_of(l, false))
    }

    fn list_edit_of(l: TaskList, is_new: bool) -> TaskListEdit {
        TaskListEdit {
            descript: l.descript.clone(),
            date_tl: if l.date_tl.year() > 1880 { short_date_raw(l.date_tl) } else { String::new() },
            date_type: l.date_type,
            check_from_num: l.from_num != 0,
            object_type: l.object_type,
            list: l,
            is_new,
        }
    }

    /// Save in the list window.
    pub fn task_list_save(&mut self, v: &mut TaskView, e: &mut TaskListEdit) -> Result<()> {
        if !e.date_tl.trim().is_empty() && parse_short_date(&e.date_tl).is_none() {
            return fail("Please fix data entry errors first.");
        }
        e.list.descript = e.descript.clone();
        e.list.date_tl = parse_short_date(&e.date_tl).unwrap_or_else(min_date);
        e.list.date_type = e.date_type;
        if !e.check_from_num {
            e.list.from_num = 0;
        }
        e.list.object_type = e.object_type;
        if e.is_new {
            Self::list_checks(&e.list)?;
            self.db.insert(&mut e.list)?;
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::TaskListCreate, 0, &format!("{} added", e.list.descript), 0)?;
        } else {
            self.list_update(&e.list)?;
        }
        self.task_list_closed(v, e)
    }

    /// The list window closed (saved or not): the parent list is signaled, as 24.3 does after editing.
    pub fn task_list_closed(&mut self, v: &mut TaskView, e: &TaskListEdit) -> Result<()> {
        self.task_signal(InvalidType::TaskList, false, e.list.parent)?;
        self.tasks_refresh(v, false)
    }

    /// The Read cell clicked on the New tab (new status tracked globally): read for this user.
    pub fn tasks_read_cell(&mut self, v: &mut TaskView, task_num: i64) -> Result<()> {
        let me = self.user.user_num;
        self.set_read(me, &[task_num])?;
        self.tasks_refresh(v, false)
    }

    /// Copy in the task window: the task as text for the clipboard (and the audit entry).
    pub fn task_copy_text(&mut self, e: &TaskEdit) -> Result<String> {
        let t = &e.task;
        let mut text = format!("Tasknum #{}", t.task_num);
        if t.object_type == TaskObjectType::Patient && t.key_num != 0 {
            text += &format!(" - Patnum #{}", t.key_num);
        }
        text += &format!("\r\n{} {}", short_date_raw(t.date_time_entry.date()), crate::format::short_time(t.date_time_entry));
        if t.object_type != TaskObjectType::None {
            text += &format!(" - {}", e.object_desc);
        }
        text += &format!(" - {} - {}", e.user_name, e.descript);
        for n in &e.notes {
            let name = self.user_name(n.user_num)?;
            text += &format!(
                "\r\n--------------------------------------------------\r\n=={name} - {} {} - {}",
                short_date_raw(n.date_time_note.date()),
                crate::format::short_time(n.date_time_note),
                n.note
            );
        }
        self.task_log(EnumPermType::TaskEdit, "Copied Task Note", Some(t))?;
        Ok(text)
    }
}

