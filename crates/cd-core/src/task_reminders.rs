//! Reminder popups when due (FormOpenDental.PreprocessForTasks and TaskPopupHelper for reminders): at each signal
//! interval the user's reminders are checked; one that fell due since the last interval pops up in its own task
//! window, unless 20 task windows are open already (the pressure-relief limit), in which case it waits and is tried
//! again at later intervals.

use crate::tasks_edit::{client_now, TaskEdit};
use crate::{Result, Session};
use chrono::{Duration, NaiveDateTime};
use cd_model::*;

/// FormOpenDental._popupPressureReliefLimit.
pub const POPUP_PRESSURE_RELIEF_LIMIT: usize = 20;

/// The reminders being tracked for the logged-on user (_listTasksReminders, _listTasksRemindersOverLimit).
#[derive(Clone, Debug, Default)]
pub struct ReminderTracker {
    user: i64,
    /// None until the first interval (or after the user changes).
    reminders: Option<Vec<(Task, bool)>>,
    over_limit: Vec<Task>,
}

impl ReminderTracker {
    /// _listTasksReminders=null: the next interval loads them again (a reminder edited, the user changed).
    pub fn reset(&mut self) {
        self.reminders = None;
    }
    /// The reminder tasks tracked (the Appointments module's Reminders tab), with IsUnread.
    pub fn list(&self) -> Vec<(Task, bool)> {
        self.reminders.clone().unwrap_or_default()
    }
    /// The due reminders waiting for windows to close.
    pub fn waiting(&self) -> Vec<i64> {
        self.over_limit.iter().map(|t| t.task_num).collect()
    }
    /// GetNewReminderTaskCount: due reminders still new (unread when tracked by user).
    pub fn new_count(&self, tracked: bool) -> usize {
        let now = client_now();
        self.reminders.as_ref().map_or(0, |v| v.iter().filter(|(t, unread)| t.date_time_entry <= now && if tracked { *unread } else { t.task_status == TaskStatusEnum::New }).count())
    }
}

impl Session {
    /// Tasks.GetNewTasksThisUser (no global clinic filter): the user's subscribed tasks not done, with IsUnread.
    fn new_tasks_this_user(&mut self, user: i64) -> Result<Vec<(Task, bool)>> {
        let rows = self.db.rows(
            "SELECT task.TaskNum,CASE WHEN(taskunread.TaskNum IS NOT NULL) THEN 1 ELSE 0 END IsUnread FROM taskancestor \
             INNER JOIN task ON task.TaskNum=taskancestor.TaskNum AND TaskStatus != 2 \
             INNER JOIN tasklist ON tasklist.TaskListNum=taskancestor.TaskListNum \
             INNER JOIN tasksubscription ON tasksubscription.TaskListNum=tasklist.TaskListNum AND tasksubscription.UserNum=? \
             LEFT JOIN taskunread ON taskunread.TaskNum=task.TaskNum AND taskunread.UserNum=?",
            (user, user),
        )?;
        let mut out: Vec<(Task, bool)> = vec![];
        for r in rows {
            if let Some(t) = self.db.select_one::<Task>(r[0].as_i64())? {
                out.push((t, r[1].as_i64() != 0));
            }
        }
        Ok(out)
    }

    /// The list or one of its ancestors archived (TaskLists.IsAncestorTaskListArchived).
    fn list_archived(&mut self, list_num: i64) -> Result<bool> {
        let mut p = list_num;
        let mut guard = 0;
        while p != 0 && guard < 100 {
            guard += 1;
            let Some(l) = self.db.select_one::<TaskList>(p)? else { return Ok(false) };
            if l.task_list_status == TaskListStatusEnum::Archived {
                return Ok(true);
            }
            p = l.parent;
        }
        Ok(false)
    }

    /// One signal interval of PreprocessForTasks for reminders: the task windows to pop up. `open` is the task
    /// windows open now (their count is the pressure-relief limit's measure).
    pub fn task_reminders_tick(&mut self, tr: &mut ReminderTracker, open: &[i64]) -> Result<Vec<TaskEdit>> {
        let me = self.user.user_num;
        let now = client_now();
        let mut due: Vec<Task> = vec![];
        if tr.user != me || tr.reminders.is_none() {
            tr.user = me;
            tr.over_limit.clear();
            let tracked = self.db.pref("TasksNewTrackedByUser")?.as_deref() == Some("1");
            let repeating = self.db.pref("TasksUseRepeating")?.as_deref() == Some("1");
            let mut reminders = vec![];
            for (t, unread) in self.new_tasks_this_user(me)? {
                if self.db.select_one::<TaskList>(t.task_list_num)?.is_some() && self.list_archived(t.task_list_num)? {
                    continue;
                }
                if t.reminder_group_id.is_empty() || repeating {
                    continue;
                }
                if t.date_time_entry <= now && ((tracked && unread) || (!tracked && t.task_status == TaskStatusEnum::New)) {
                    due.push(t.clone());
                }
                reminders.push((t, unread));
            }
            tr.reminders = Some(reminders);
        } else {
            let secs = self.db.pref("ProcessSigsIntervalInSecs")?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
            let from = now - Duration::seconds(secs);
            let fell_due: Vec<Task> = tr.reminders.as_ref().unwrap().iter().filter(|(t, _)| t.date_time_entry <= now && t.date_time_entry >= from).map(|(t, _)| t.clone()).collect();
            if !fell_due.is_empty() {
                due = fell_due;
            } else if !tr.over_limit.is_empty() {
                due = tr.over_limit.iter().rev().cloned().collect();
            }
        }
        if due.is_empty() {
            return Ok(vec![]);
        }
        let blocked: Vec<i64> = self
            .db
            .select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (me, UserOdFkeyType::TaskListBlock.0))?
            .iter()
            .filter(|p| p.value_string == "1" || p.value_string.eq_ignore_ascii_case("true"))
            .map(|p| p.fkey)
            .collect();
        let mut out: Vec<TaskEdit> = vec![];
        for t in due {
            self.reminder_popup(tr, &t, open.len() + out.len(), &blocked, now, &mut out)?;
        }
        Ok(out)
    }

    /// TaskPopupHelper for a reminder.
    fn reminder_popup(&mut self, tr: &mut ReminderTracker, t: &Task, open_count: usize, blocked: &[i64], now: NaiveDateTime, out: &mut Vec<TaskEdit>) -> Result<()> {
        if t.date_time_entry > now && t.reminder_type != TaskReminderType::NoReminder {
            return Ok(());
        }
        if t.reminder_type != TaskReminderType::NoReminder {
            if open_count >= POPUP_PRESSURE_RELIEF_LIMIT {
                if !tr.over_limit.iter().any(|x| x.task_num == t.task_num) {
                    tr.over_limit.push(t.clone());
                }
                return Ok(());
            }
            tr.over_limit.retain(|x| x.task_num != t.task_num);
        } else {
            let notes = self.db.select::<TaskNote>("WHERE TaskNum = ? ORDER BY DateTimeNote", (t.task_num,))?;
            if notes.last().map_or(t.user_num, |x| x.user_num) == self.user.user_num {
                return Ok(());
            }
        }
        // Subscribed to the list or one of its ancestors.
        let me = self.user.user_num;
        let subs: Vec<i64> = self.db.rows("SELECT TaskListNum FROM tasksubscription WHERE UserNum = ? AND TaskListNum != 0", (me,))?.iter().map(|r| r[0].as_i64()).collect();
        let mut subscribed = subs.contains(&t.task_list_num);
        let mut p = t.task_list_num;
        let mut guard = 0;
        while !subscribed && p != 0 && guard < 100 {
            guard += 1;
            p = self.db.rows("SELECT Parent FROM tasklist WHERE TaskListNum = ?", (p,))?.first().map_or(0, |r| r[0].as_i64());
            subscribed = subs.contains(&p);
        }
        if !subscribed || blocked.contains(&t.task_list_num) {
            return Ok(());
        }
        let mut e = self.task_edit_open(t.task_num)?;
        e.is_popup = true;
        if t.reminder_type != TaskReminderType::NoReminder {
            self.task_log(EnumPermType::TaskReminderPopup, &format!("Reminder task {} shown to user", t.task_num), Some(t))?;
        }
        out.push(e);
        Ok(())
    }

    /// UpdateTaskMetaData for the reminders: tasks named by Task/TaskPopup signals, refreshed for this user, replace
    /// their old copies; a reminder newly relevant (new or viewed) joins.
    pub fn task_reminders_update(&mut self, tr: &mut ReminderTracker, signals: &[Signalod]) -> Result<()> {
        if tr.reminders.is_none() || tr.user != self.user.user_num {
            return Ok(());
        }
        let mut nums: Vec<i64> = vec![];
        for sig in signals {
            if (sig.i_type == InvalidType::Task || sig.i_type == InvalidType::TaskPopup) && sig.f_key_type == "Task" && !nums.contains(&sig.f_key) {
                nums.push(sig.f_key);
            }
        }
        if nums.is_empty() {
            return Ok(());
        }
        let mine: Vec<(Task, bool)> = self.new_tasks_this_user(self.user.user_num)?.into_iter().filter(|(t, _)| nums.contains(&t.task_num)).collect();
        let list = tr.reminders.as_mut().unwrap();
        for n in nums {
            let fresh = mine.iter().find(|(t, _)| t.task_num == n).cloned();
            if list.iter().any(|(t, _)| t.task_num == n) {
                list.retain(|(t, _)| t.task_num != n);
                if let Some(f) = fresh {
                    list.push(f);
                }
            } else if let Some(f) = fresh {
                if !f.0.reminder_group_id.is_empty() {
                    list.push(f);
                }
            }
        }
        Ok(())
    }
}
