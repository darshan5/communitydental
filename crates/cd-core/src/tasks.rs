//! Manage > Tasks (UserControlTasks): the tabs (for the user, new for the user, main, reminders, repeating, by date,
//! week and month, open tickets, patient tickets), the tree of lists opened, and the grid of task lists and tasks as
//! 24.3 fills it (TaskLists.Refresh* and Tasks.Refresh*, FillGrid).
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate};

/// The tabs, as 24.3 names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskTab {
    ForUser,
    UserNew,
    OpenTickets,
    PatientTickets,
    Main,
    Reminders,
    Repeating,
    ByDate,
    ByWeek,
    ByMonth,
}

/// A task list with what the queries add: its count of new tasks and (For User) its parents' names.
#[derive(Clone, Debug, Default)]
pub struct ListItem {
    pub list: TaskList,
    pub new_count: i64,
    pub parent_desc: String,
}

/// A task with what the queries add: unread for this user, its list's name and its patient's.
#[derive(Clone, Debug, Default)]
pub struct TaskItem {
    pub task: Task,
    pub is_unread: bool,
    pub parent_desc: String,
    pub patient_name: String,
}

/// A row of the grid: a task list or a task.
#[derive(Clone, Debug)]
pub struct TaskRow {
    pub list: Option<TaskList>,
    pub task: Option<Task>,
    /// The status icon: 0 list, 3 list with new tasks, 1 done, 2 read, 4 new/unread.
    pub icon: u8,
    /// The Task List column (New, Open Tickets and Patient Tickets tabs).
    pub parent: String,
    /// "+" (collapsed, more to show), "-" (expanded) or "".
    pub expand: String,
    pub attachment: bool,
    pub text: String,
    pub color: Option<u32>,
}

/// The control's state: the tab, the lists opened (the tree), the date for the dated tabs, and the options.
#[derive(Clone, Debug)]
pub struct TaskView {
    pub tab: TaskTab,
    pub tree: Vec<TaskList>,
    pub date: NaiveDate,
    pub show_done: bool,
    pub done_since: NaiveDate,
    pub expanded: Vec<i64>,
    pub collapsed_default: bool,
    pub list_filter: String,
    pub show_archived: bool,
    pub pat_num: i64,
    pub lists: Vec<ListItem>,
    pub tasks: Vec<TaskItem>,
    pub notes: Vec<TaskNote>,
    pub rows: Vec<TaskRow>,
    /// The clinic or region filter (and FrmTaskFilter's dates and patient), and the filter type in use.
    pub filter: crate::clinics_billing::TaskFilter,
    pub filter_type: EnumTaskFilterType,
    /// Task Options' "Sort appointment tasks by AptDateTime" (TaskSortApptDateTime by default): in an appointment task
    /// list, appointment tasks come first, by their appointment's date (unscheduled and dateless ones last).
    pub sort_appt: bool,
}

impl TaskTab {
    /// The tabs offered, in 24.3's order (open tickets only when turned on; repeating tabs replace reminders when
    /// repeating tasks are on).
    pub fn offered(open_tickets: bool, repeating: bool) -> Vec<TaskTab> {
        let mut t = vec![TaskTab::ForUser, TaskTab::UserNew];
        if open_tickets {
            t.push(TaskTab::OpenTickets);
        }
        t.push(TaskTab::PatientTickets);
        t.push(TaskTab::Main);
        if repeating {
            t.extend([TaskTab::Repeating, TaskTab::ByDate, TaskTab::ByWeek, TaskTab::ByMonth]);
        } else {
            t.push(TaskTab::Reminders);
        }
        t
    }

    pub fn title(self, user: &str) -> String {
        match self {
            TaskTab::ForUser => format!("For {user}"),
            TaskTab::UserNew => format!("New for {user}"),
            TaskTab::OpenTickets => "Open Tickets".into(),
            TaskTab::PatientTickets => "Patient Tickets".into(),
            TaskTab::Main => "Main".into(),
            TaskTab::Reminders => "Reminders".into(),
            TaskTab::Repeating => "Repeating (setup)".into(),
            TaskTab::ByDate => "By Date".into(),
            TaskTab::ByWeek => "By Week".into(),
            TaskTab::ByMonth => "By Month".into(),
        }
    }

    fn dated(self) -> Option<TaskDateType> {
        match self {
            TaskTab::ByDate => Some(TaskDateType::Day),
            TaskTab::ByWeek => Some(TaskDateType::Week),
            TaskTab::ByMonth => Some(TaskDateType::Month),
            _ => None,
        }
    }
}

const NOT_FUTURE_REMINDER: &str = "NOT(COALESCE(task.ReminderGroupId,'') != '' AND task.DateTimeEntry > NOW())";

impl Session {
    fn task_checks(&mut self) -> Result<()> {
        if self.db.pref("DockPhonePanelShow")?.as_deref() == Some("1") {
            return fail("Tasks with the phone panel are not built yet in this program.");
        }
        Ok(())
    }

    /// The control opened: the first tab, today, the user's collapse preference.
    pub fn tasks_open(&mut self) -> Result<TaskView> {
        self.task_checks()?;
        let collapsed = self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (self.user.user_num, UserOdFkeyType::TaskCollapse.0))?.first().is_some_and(|p| p.value_string == "1");
        let today = self.today();
        let mut v = TaskView {
            tab: TaskTab::ForUser,
            tree: vec![],
            date: today,
            show_done: false,
            done_since: today - Duration::days(7),
            expanded: vec![],
            collapsed_default: collapsed,
            list_filter: String::new(),
            show_archived: false,
            pat_num: 0,
            lists: vec![],
            tasks: vec![],
            notes: vec![],
            rows: vec![],
            filter: Default::default(),
            filter_type: EnumTaskFilterType::None,
            sort_appt: false,
        };
        v.sort_appt = self.db.pref("TaskSortApptDateTime")?.as_deref() == Some("1");
        self.tasks_filter_default(&mut v)?;
        self.tasks_refresh(&mut v, true)?;
        Ok(v)
    }

    pub fn tasks_offered(&mut self) -> Result<Vec<TaskTab>> {
        let on = |s: &mut Session, p: &str| -> Result<bool> { Ok(s.db.pref(p)?.as_deref() == Some("1")) };
        Ok(TaskTab::offered(on(self, "TasksShowOpenTickets")?, on(self, "TasksUseRepeating")?))
    }

    /// A tab chosen: the tree cleared.
    pub fn tasks_tab(&mut self, v: &mut TaskView, tab: TaskTab) -> Result<()> {
        v.tab = tab;
        v.tree.clear();
        self.tasks_filter_default(v)?;
        self.tasks_refresh(v, true)
    }

    /// SetFiltersToDefault for the list open (the last of the tree), or the trunk.
    /// The calendar's date changed (the dated tabs show the day, week or month around it).
    pub fn tasks_set_date(&mut self, v: &mut TaskView, date: NaiveDate) -> Result<()> {
        v.date = date;
        self.tasks_refresh(v, false)
    }

    /// True for By Date, By Week and By Month, which show the calendar.
    pub fn tasks_tab_dated(v: &TaskView) -> bool {
        v.tab.dated().is_some()
    }

    pub fn tasks_filter_default(&mut self, v: &mut TaskView) -> Result<()> {
        let (t, f) = crate::clinics_billing::task_filter_default(&mut self.db, v.tree.last())?;
        v.filter_type = t;
        v.filter = f;
        Ok(())
    }

    /// FrmTaskFilter closed with OK: the filter chosen (Clear All: back to the list's default).
    pub fn tasks_filter_set(&mut self, v: &mut TaskView, f: Option<crate::clinics_billing::TaskFilter>) -> Result<()> {
        match f {
            Some(f) => v.filter = f,
            None => self.tasks_filter_default(v)?,
        }
        self.tasks_refresh(v, false)
    }

    /// The Task Filter button shows when the global filter type isn't Disabled.
    pub fn tasks_filter_shown(&mut self) -> Result<bool> {
        Ok(self.db.pref("TasksGlobalFilterType")?.unwrap_or_default().trim().parse::<i64>().unwrap_or(0) != EnumTaskFilterType::Disabled.0)
    }

    /// The tree's last node text: the list's name, then the filter in parentheses (FillTree).
    pub fn tasks_filter_text(&mut self, v: &TaskView) -> Result<String> {
        let today = self.today();
        crate::clinics_billing::task_filter_text(&mut self.db, &v.filter, today)
    }

    /// A list opened (double-click) or a level of the tree clicked (`level` keeps that many lists).
    pub fn tasks_open_list(&mut self, v: &mut TaskView, list: TaskList) -> Result<()> {
        v.tree.push(list);
        self.tasks_filter_default(v)?;
        self.tasks_refresh(v, true)
    }

    pub fn tasks_tree_to(&mut self, v: &mut TaskView, level: usize) -> Result<()> {
        v.tree.truncate(level);
        self.tasks_filter_default(v)?;
        self.tasks_refresh(v, true)
    }

    fn new_tracked(&mut self) -> Result<bool> {
        Ok(self.db.pref("TasksNewTrackedByUser")?.as_deref() == Some("1"))
    }

    /// RefreshMainLists and FillGrid.
    pub fn tasks_refresh(&mut self, v: &mut TaskView, switched: bool) -> Result<()> {
        self.tasks_refresh_inner(v, switched, true)
    }

    fn tasks_refresh_inner(&mut self, v: &mut TaskView, switched: bool, automate: bool) -> Result<()> {
        let user = self.user.user_num;
        let tracked = self.new_tracked()?;
        let reminder = v.tab == TaskTab::Reminders;
        let type_clause = if reminder { "COALESCE(task.ReminderGroupId,'') != ''".to_string() } else { NOT_FUTURE_REMINDER.to_string() };
        let d = |x: NaiveDate| x.format("%Y-%m-%d").to_string();
        let done_clause = if v.show_done {
            format!("(TaskStatus != {} OR DateTimeFinished > '{}')", TaskStatusEnum::Done.0, d(v.done_since))
        } else {
            format!("TaskStatus != {}", TaskStatusEnum::Done.0)
        };
        let new_count_simple = format!("task.TaskStatus={}", TaskStatusEnum::New.0);
        // The clinic/region filters: TaskLists' (new-task counts, by the current clinic and its region) and Tasks'.
        let me = self.user.clone();
        let cur_clinic = crate::clinics::current();
        let cur_region = crate::clinics_billing::current_region(&mut self.db)?;
        let lj = crate::clinics_billing::tasklist_filter_joins(&mut self.db, cur_clinic)?;
        let lw = crate::clinics_billing::tasklist_filter_where(&mut self.db, &me, cur_clinic, cur_region)?;
        let cr = crate::clinics_billing::TaskFilter { clinics: v.filter.clinics.clone(), regions: v.filter.regions.clone(), date_start: None, date_end: None, pat_num: 0 };
        let tj = crate::clinics_billing::task_filter_joins(&mut self.db, true, Some(&cr))?;
        let tjp = crate::clinics_billing::task_filter_joins(&mut self.db, false, Some(&cr))?;
        let tw = crate::clinics_billing::task_filter_where(&mut self.db, &me, Some(&cr))?;
        let tw_children = crate::clinics_billing::task_filter_where(&mut self.db, &me, Some(&v.filter))?;
        let (lists_sql, tasks_sql): (Option<String>, Option<String>) = if let Some(last) = v.tree.last() {
            let inbox = self.db.rows("SELECT UserNum FROM userod WHERE TaskListInBox = ? LIMIT 1", (v.tree[0].task_list_num,))?.first().map_or(0, |r| r[0].as_i64());
            let unread_user = if inbox > 0 { inbox } else { user };
            let new_clause = if tracked {
                format!("EXISTS(SELECT * FROM taskunread WHERE taskunread.TaskNum=task.TaskNum AND task.TaskStatus!={} AND taskunread.UserNum={unread_user})", TaskStatusEnum::Done.0)
            } else {
                new_count_simple.clone()
            };
            let parent = last.task_list_num;
            (
                Some(format!(
                    "SELECT tasklist.TaskListNum,(SELECT COUNT(*) FROM taskancestor INNER JOIN task ON task.TaskNum=taskancestor.TaskNum {lj}WHERE taskancestor.TaskListNum=tasklist.TaskListNum AND {type_clause} AND {new_clause}{lw}) NewTaskCount,'' FROM tasklist WHERE Parent={parent} ORDER BY tasklist.Descript,tasklist.DateTimeEntry"
                )),
                Some(format!(
                    "SELECT task.TaskNum,(SELECT COUNT(*) FROM taskunread WHERE task.TaskNum=taskunread.TaskNum AND taskunread.UserNum={unread_user}) IsUnread,'',patient.LName,patient.FName,patient.Preferred \
                     FROM task LEFT JOIN patient ON task.KeyNum=patient.PatNum AND task.ObjectType={}{tj} LEFT JOIN tasknote ON task.TaskNum=tasknote.TaskNum \
                     WHERE TaskListNum={parent} AND {type_clause} AND {}{tw_children} GROUP BY task.TaskNum ORDER BY DateTimeEntry",
                    TaskObjectType::Patient.0,
                    if v.show_done { format!("(({done_clause}) OR DateTimeFinished = '0001-01-01 00:00:00')") } else { done_clause.clone() }
                )),
            )
        } else {
            match v.tab {
                TaskTab::ForUser => {
                    let unread = if tracked {
                        format!("INNER JOIN taskunread ON taskunread.TaskNum=task.TaskNum WHERE taskunread.UserNum = {user} AND task.TaskStatus!={}", TaskStatusEnum::Done.0)
                    } else {
                        format!("WHERE task.TaskStatus={}", TaskStatusEnum::New.0)
                    };
                    (
                        Some(format!(
                            "SELECT tasklist.TaskListNum,COALESCE(unreadtasks.Count,0) NewTaskCount,CONCAT(IF(t3.Descript IS NULL OR t3.Descript='','',CONCAT(t3.Descript,'/')),IF(t2.Descript IS NULL OR t2.Descript='','',CONCAT(t2.Descript,'/'))) FROM tasklist \
                             LEFT JOIN tasksubscription ON tasksubscription.TaskListNum=tasklist.TaskListNum LEFT JOIN tasklist t2 ON t2.TaskListNum=tasklist.Parent \
                             LEFT JOIN tasklist t3 ON t3.TaskListNum=t2.Parent LEFT JOIN (SELECT taskancestor.TaskListNum,COUNT(*) Count FROM taskancestor \
                             INNER JOIN task ON task.TaskNum=taskancestor.TaskNum AND {NOT_FUTURE_REMINDER} {lj}{unread}{lw} GROUP BY taskancestor.TaskListNum) unreadtasks \
                             ON unreadtasks.TaskListNum = tasklist.TaskListNum WHERE tasksubscription.UserNum={user} AND tasksubscription.TaskListNum!=0 ORDER BY tasklist.Descript,tasklist.DateTimeEntry"
                        )),
                        None,
                    )
                }
                TaskTab::UserNew => (
                    None,
                    Some(format!(
                        "SELECT task.TaskNum,1,tasklist.Descript,patient.LName,patient.FName,patient.Preferred FROM task INNER JOIN taskunread ON task.TaskNum=taskunread.TaskNum AND taskunread.UserNum = {user} \
                         LEFT JOIN tasklist ON task.TaskListNum=tasklist.TaskListNum LEFT JOIN tasknote ON task.TaskNum=tasknote.TaskNum \
                         LEFT JOIN patient ON task.KeyNum=patient.PatNum AND task.ObjectType={}{tj} WHERE {NOT_FUTURE_REMINDER} AND task.TaskStatus!={}{tw} GROUP BY task.TaskNum ORDER BY task.DateTimeEntry",
                        TaskObjectType::Patient.0,
                        TaskStatusEnum::Done.0
                    )),
                ),
                TaskTab::OpenTickets => (
                    None,
                    Some(format!(
                        "SELECT task.TaskNum,(SELECT COUNT(*) FROM taskunread WHERE task.TaskNum=taskunread.TaskNum AND taskunread.UserNum={user}),tasklist.Descript,patient.LName,patient.FName,patient.Preferred \
                         FROM task LEFT JOIN tasklist ON task.TaskListNum=tasklist.TaskListNum LEFT JOIN patient ON task.KeyNum=patient.PatNum AND task.ObjectType={p}{tj} \
                         WHERE NOT EXISTS(SELECT * FROM taskancestor LEFT JOIN tasklist ON tasklist.TaskListNum=taskancestor.TaskListNum WHERE taskancestor.TaskNum=task.TaskNum AND tasklist.DateType!=0) \
                         AND task.DateType=0 AND task.ObjectType={p} AND task.IsRepeating=0 AND {NOT_FUTURE_REMINDER} AND task.UserNum={user} AND TaskStatus!={done}{tw} ORDER BY DateTimeEntry",
                        p = TaskObjectType::Patient.0,
                        done = TaskStatusEnum::Done.0
                    )),
                ),
                TaskTab::PatientTickets => (
                    None,
                    if v.pat_num == 0 {
                        None
                    } else {
                        Some(format!(
                            "SELECT task.TaskNum,(SELECT COUNT(*) FROM taskunread WHERE task.TaskNum=taskunread.TaskNum AND taskunread.UserNum={user}),tasklist.Descript,NULL,NULL,NULL \
                             FROM task LEFT JOIN tasklist ON task.TaskListNum=tasklist.TaskListNum{tjp} WHERE task.ObjectType={} AND task.KeyNum={} AND TaskStatus!={}{tw} ORDER BY DateTimeEntry",
                            TaskObjectType::Patient.0,
                            v.pat_num,
                            TaskStatusEnum::Done.0
                        ))
                    },
                ),
                TaskTab::Main | TaskTab::Reminders => {
                    let unread_join = if tracked {
                        format!(
                            "AND task.TaskStatus!={} LEFT JOIN (SELECT TaskListInBox,UserNum FROM userod GROUP BY TaskListInBox) usr ON usr.TaskListInBox = tasklist.TaskListNum \
                             INNER JOIN (SELECT TaskNum,UserNum FROM taskunread) isUnread ON isUnread.TaskNum = task.TaskNum AND (CASE WHEN usr.UserNum IS NOT NULL THEN isUnread.UserNum=usr.UserNum ELSE isUnread.UserNum = {user} END) ",
                            TaskStatusEnum::Done.0
                        )
                    } else {
                        "AND task.TaskStatus=0 ".into()
                    };
                    (
                        Some(format!(
                            "SELECT tasklist.TaskListNum,COALESCE(unreadtasks.Count,0) NewTaskCount,'' FROM tasklist LEFT JOIN (SELECT tasklist.TaskListNum,COUNT(*) Count FROM tasklist \
                             INNER JOIN taskancestor ON taskancestor.TaskListNum = tasklist.TaskListNum INNER JOIN task ON task.TaskNum = taskancestor.TaskNum AND {type_clause} {unread_join}{lj}\
                             WHERE TRUE {lw}GROUP BY tasklist.TaskListNum) unreadtasks ON unreadtasks.TaskListNum=tasklist.TaskListNum WHERE Parent=0 AND DateTL < '1880-01-01' AND IsRepeating=0 ORDER BY tasklist.Descript,tasklist.DateTimeEntry"
                        )),
                        Some(format!(
                            "SELECT task.TaskNum,(SELECT COUNT(*) FROM taskunread WHERE task.TaskNum=taskunread.TaskNum AND taskunread.UserNum={user}),'',patient.LName,patient.FName,patient.Preferred \
                             FROM task LEFT JOIN patient ON task.KeyNum=patient.PatNum AND task.ObjectType={}{tj} WHERE TaskListNum=0 AND DateTask < '1880-01-01' AND IsRepeating=0 AND {type_clause} AND {done_clause}{tw} ORDER BY DateTimeEntry",
                            TaskObjectType::Patient.0
                        )),
                    )
                }
                TaskTab::Repeating => (
                    Some(format!(
                        "SELECT tasklist.TaskListNum,(SELECT COUNT(*) FROM taskancestor,task {lj}WHERE taskancestor.TaskListNum=tasklist.TaskListNum AND task.TaskNum=taskancestor.TaskNum AND {new_count_simple} AND COALESCE(task.ReminderGroupId,'')=''{lw}) NewTaskCount,'' \
                         FROM tasklist WHERE Parent=0 AND DateTL < '1880-01-01' AND IsRepeating=1 ORDER BY tasklist.Descript,tasklist.DateTimeEntry"
                    )),
                    Some(format!(
                        "SELECT task.TaskNum,0,'',patient.LName,patient.FName,patient.Preferred FROM task LEFT JOIN patient ON task.KeyNum=patient.PatNum AND task.ObjectType={}{tj} \
                         WHERE TaskListNum=0 AND DateTask < '1880-01-01' AND IsRepeating=1 AND COALESCE(task.ReminderGroupId,'')=''{tw} ORDER BY DateTimeEntry",
                        TaskObjectType::Patient.0
                    )),
                ),
                TaskTab::ByDate | TaskTab::ByWeek | TaskTab::ByMonth => {
                    let dt = v.tab.dated().unwrap();
                    let (from, to) = match dt {
                        TaskDateType::Day => (v.date, v.date),
                        TaskDateType::Week => {
                            let f = v.date - Duration::days(v.date.weekday().num_days_from_sunday() as i64);
                            (f, f + Duration::days(6))
                        }
                        _ => {
                            let f = NaiveDate::from_ymd_opt(v.date.year(), v.date.month(), 1).unwrap();
                            (f, crate::pay_plans::add_months_pub(f, 1) - Duration::days(1))
                        }
                    };
                    (
                        Some(format!(
                            "SELECT tasklist.TaskListNum,(SELECT COUNT(*) FROM taskancestor,task {lj}WHERE taskancestor.TaskListNum=tasklist.TaskListNum AND task.TaskNum=taskancestor.TaskNum AND COALESCE(task.ReminderGroupId,'')='' AND {new_count_simple}{lw}) NewTaskCount,'' \
                             FROM tasklist WHERE DateTL >= '{}' AND DateTL <= '{}' AND DateType={} ORDER BY tasklist.Descript,tasklist.DateTimeEntry",
                            d(from),
                            d(to),
                            dt.0
                        )),
                        Some(format!(
                            "SELECT task.TaskNum,(SELECT COUNT(*) FROM taskunread WHERE task.TaskNum=taskunread.TaskNum AND taskunread.UserNum={user}),'',patient.LName,patient.FName,patient.Preferred \
                             FROM task LEFT JOIN patient ON task.KeyNum=patient.PatNum AND task.ObjectType={}{tj} WHERE DateTask >= '{}' AND DateTask <= '{}' AND DateType={} AND COALESCE(task.ReminderGroupId,'')=''{tw} AND {done_clause} ORDER BY DateTimeEntry",
                            TaskObjectType::Patient.0,
                            d(from),
                            d(to),
                            dt.0
                        )),
                    )
                }
            }
        };
        v.lists.clear();
        if let Some(sql) = lists_sql {
            for r in self.db.rows(&sql, ())? {
                if let Some(l) = self.db.select_one::<TaskList>(r[0].as_i64())? {
                    v.lists.push(ListItem { list: l, new_count: r[1].as_i64(), parent_desc: r[2].as_str() });
                }
            }
        }
        // Archived lists stay out (and those under an archived list).
        let all_lists = self.db.select::<TaskList>("", ())?;
        let archived = |l: &TaskList| -> bool {
            let mut cur = Some(l.clone());
            let mut guard = 0;
            while let Some(c) = cur {
                if c.task_list_status == TaskListStatusEnum::Archived {
                    return true;
                }
                guard += 1;
                if c.parent == 0 || guard > 50 {
                    break;
                }
                cur = all_lists.iter().find(|x| x.task_list_num == c.parent).cloned();
            }
            false
        };
        if !v.show_archived {
            v.lists.retain(|l| !archived(&l.list));
        }
        v.tasks.clear();
        let mut unread: Vec<(i64, bool, String, String)> = vec![];
        if let Some(sql) = tasks_sql {
            for r in self.db.rows(&sql, ())? {
                let name = if r[3].as_str().is_empty() && r[4].as_str().is_empty() { String::new() } else { crate::format::name_lf(&r[3].as_str(), &r[4].as_str(), &r[5].as_str(), "") };
                unread.push((r[0].as_i64(), r[1].as_i64() > 0, r[2].as_str(), name));
            }
        }
        for (num, is_unread, parent, name) in &unread {
            if let Some(t) = self.db.select_one::<Task>(*num)? {
                v.tasks.push(TaskItem { task: t, is_unread: *is_unread, parent_desc: parent.clone(), patient_name: name.clone() });
            }
        }
        // The dated trunk automation: repeating lists and tasks of the tab's type copied onto the date shown.
        if let (true, true, Some(dt)) = (automate, v.tree.is_empty(), v.tab.dated()) {
            let mut rep_lists = vec![];
            for r in self.db.rows(&format!("SELECT TaskListNum FROM tasklist WHERE IsRepeating=1 AND DateType={} ORDER BY tasklist.Descript,tasklist.DateTimeEntry", dt.0), ())? {
                if let Some(l) = self.db.select_one::<TaskList>(r[0].as_i64())? {
                    rep_lists.push(l);
                }
            }
            let mut rep_tasks = vec![];
            for r in self.db.rows(
                &format!(
                    "SELECT task.TaskNum FROM task LEFT JOIN patient ON task.KeyNum=patient.PatNum AND task.ObjectType={}{tj} WHERE IsRepeating=1 AND COALESCE(task.ReminderGroupId,'')='' AND DateType={}{tw} ORDER BY DateTimeEntry",
                    TaskObjectType::Patient.0,
                    dt.0
                ),
                (),
            )? {
                if let Some(t) = self.db.select_one::<Task>(r[0].as_i64())? {
                    rep_tasks.push(t);
                }
            }
            if self.tasks_dated_trunk(v, rep_lists, rep_tasks)? {
                return self.tasks_refresh_inner(v, switched, false);
            }
        }
        // TaskComparer for children and New: unread first (when tracked by user), priority order, then entry time.
        if !v.tree.is_empty() || v.tab == TaskTab::UserNew {
            let defs = self.db.select::<Def>("WHERE Category = ?", (DefCat::TaskPriorities.0,))?;
            let default_pri = defs.iter().filter(|d| !d.is_hidden).find(|d| d.item_value.to_uppercase() == "D").map_or(0, |d| d.def_num);
            let order = |n: i64| -> i32 {
                let n = if n == 0 { default_pri } else { n };
                defs.iter().find(|d| d.def_num == n).map_or(0, |d| d.item_order)
            };
            // _isSortApptDateTime: the option on and the parent list an appointment list.
            let appt_sort = v.sort_appt && v.tree.last().is_some_and(|l| l.object_type == TaskObjectType::Appointment);
            let mut apts: std::collections::HashMap<i64, (chrono::NaiveDateTime, ApptStatus)> = std::collections::HashMap::new();
            if appt_sort {
                let nums: Vec<String> = v.tasks.iter().filter(|t| t.task.object_type == TaskObjectType::Appointment).map(|t| t.task.key_num.to_string()).collect();
                if !nums.is_empty() {
                    for a in self.db.select::<Appointment>(&format!("WHERE AptNum IN ({})", nums.join(",")), ())? {
                        apts.insert(a.apt_num, (a.apt_date_time, a.apt_status));
                    }
                }
            }
            let apt_key = |t: &Task| -> chrono::NaiveDateTime {
                match apts.get(&t.key_num) {
                    Some((d, st)) if *d != cd_model::table::MIN_DATETIME && *st != ApptStatus::UnschedList => *d,
                    _ => chrono::NaiveDateTime::MAX,
                }
            };
            crate::dotnet_sort::sort_by(&mut v.tasks, |a, b| {
                if appt_sort {
                    let (xa, xb) = (a.task.object_type == TaskObjectType::Appointment, b.task.object_type == TaskObjectType::Appointment);
                    if xa != xb {
                        return xb.cmp(&xa);
                    }
                    if xa && xb {
                        return apt_key(&a.task).cmp(&apt_key(&b.task));
                    }
                }
                if tracked && a.is_unread != b.is_unread {
                    return b.is_unread.cmp(&a.is_unread);
                }
                if a.task.priority_def_num != b.task.priority_def_num {
                    return order(a.task.priority_def_num).cmp(&order(b.task.priority_def_num));
                }
                a.task.date_time_entry.cmp(&b.task.date_time_entry)
            });
        }
        let nums: Vec<String> = v.tasks.iter().map(|t| t.task.task_num.to_string()).collect();
        v.notes = if nums.is_empty() { vec![] } else { self.db.select::<TaskNote>(&format!("WHERE TaskNum IN ({}) ORDER BY DateTimeNote", nums.join(",")), ())? };
        if switched {
            v.expanded = if v.collapsed_default { vec![] } else { v.tasks.iter().map(|t| t.task.task_num).collect() };
        } else {
            let keep: Vec<i64> = v.tasks.iter().map(|t| t.task.task_num).collect();
            v.expanded.retain(|n| keep.contains(n));
        }
        self.tasks_fill_rows(v)
    }

    /// FillGrid: the lists, then the tasks with their date, patient, author, description and notes.
    fn tasks_fill_rows(&mut self, v: &mut TaskView) -> Result<()> {
        let tracked = self.new_tracked()?;
        let users: std::collections::HashMap<i64, String> = self.db.select::<Userod>("", ())?.into_iter().map(|u| (u.user_num, u.user_name)).collect();
        let name = |n: i64| users.get(&n).cloned().unwrap_or_default();
        let pri_colors: std::collections::HashMap<i64, i64> = self.db.select::<Def>("WHERE Category = ?", (DefCat::TaskPriorities.0,))?.into_iter().map(|d| (d.def_num, d.item_color as i64)).collect();
        // Tasks.GetApptObjDescripts: "name date proc note - " for the appointment tasks showing.
        let apt_nums: Vec<String> = v.tasks.iter().filter(|t| t.task.object_type == TaskObjectType::Appointment && t.task.key_num != 0).map(|t| t.task.key_num.to_string()).collect();
        let mut apt_desc: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
        if !apt_nums.is_empty() {
            let rows = self.db.rows_text(&format!("SELECT patient.LName,patient.FName,patient.Preferred,patient.MiddleI,appointment.AptNum,appointment.AptDateTime,appointment.ProcDescript,appointment.Note,appointment.AptStatus FROM appointment INNER JOIN patient ON patient.PatNum=appointment.PatNum WHERE appointment.AptNum IN ({})", apt_nums.join(",")))?;
            for r in rows {
                let pat = crate::format::name_lf(&r[0].as_str(), &r[1].as_str(), &r[2].as_str(), &r[3].as_str());
                let dt = if r[8].as_i64() == ApptStatus::UnschedList.0 { "Unscheduled".to_string() } else { crate::format::date_time(r[5].as_date_time()) };
                apt_desc.insert(r[4].as_i64(), format!("{pat} {dt} {} {} - ", r[6].as_str(), r[7].as_str()));
            }
        }
        let show_dates_lists = matches!(v.tab, TaskTab::ForUser | TaskTab::Main | TaskTab::Reminders);
        let show_dates_tasks = matches!(v.tab, TaskTab::ForUser | TaskTab::UserNew | TaskTab::OpenTickets | TaskTab::Main | TaskTab::Reminders | TaskTab::PatientTickets);
        let date_prefix = |date: NaiveDate, dt: TaskDateType| -> String {
            match dt {
                TaskDateType::Day => format!("{} - ", crate::format::short_date_raw(date)),
                TaskDateType::Week => format!("Week of {} - ", crate::format::short_date_raw(date)),
                TaskDateType::Month => format!("{} - ", date.format("%B")),
                _ => String::new(),
            }
        };
        let filter = v.list_filter.trim().to_uppercase();
        let mut lists = v.lists.clone();
        if !filter.is_empty() {
            lists.retain(|l| l.list.descript.trim().to_uppercase().contains(&filter));
            lists.sort_by(|a, b| b.list.descript.trim().to_uppercase().starts_with(&filter).cmp(&a.list.descript.trim().to_uppercase().starts_with(&filter)).then(a.list.descript.cmp(&b.list.descript)));
        }
        let mut rows = vec![];
        for li in &lists {
            let l = &li.list;
            let mut text = String::new();
            if l.date_tl.year() > 1880 && show_dates_lists {
                text += &date_prefix(l.date_tl, l.date_type);
            }
            if v.tab == TaskTab::ForUser && v.tree.is_empty() {
                text += &li.parent_desc;
            }
            text += &l.descript;
            let mut icon = 0;
            if li.new_count > 0 {
                icon = 3;
                text += &format!("({})", li.new_count);
            }
            rows.push(TaskRow { list: Some(l.clone()), task: None, icon, parent: String::new(), expand: String::new(), attachment: false, text, color: None });
        }
        let atts: Vec<i64> = if v.tasks.is_empty() {
            vec![]
        } else {
            self.db.rows(&format!("SELECT DISTINCT TaskNum FROM taskattachment WHERE TaskNum IN ({})", v.tasks.iter().map(|t| t.task.task_num.to_string()).collect::<Vec<_>>().join(",")), ())?.iter().map(|r| r[0].as_i64()).collect()
        };
        for ti in &v.tasks {
            let t = &ti.task;
            let mut text = String::new();
            if show_dates_tasks {
                if t.date_task.year() > 1880 {
                    text += &date_prefix(t.date_task, t.date_type);
                } else if t.date_time_entry.year() > 1880 {
                    text += &format!("{} {} - ", crate::format::short_date_raw(t.date_time_entry.date()), crate::format::short_time(t.date_time_entry));
                }
            }
            if t.task_status == TaskStatusEnum::Done {
                text += &format!("Done:{} - ", crate::format::short_date_raw(t.date_time_finished.date()));
            }
            if t.object_type == TaskObjectType::Patient && t.key_num != 0 {
                text += &format!("{} - ", ti.patient_name);
            } else if t.object_type == TaskObjectType::Appointment && t.key_num != 0 {
                text += apt_desc.get(&t.key_num).map(|x| x.as_str()).unwrap_or("");
            }
            if !t.descript.starts_with("==") && t.user_num != 0 {
                text += &format!("{} - ", name(t.user_num));
            }
            let notes: Vec<&TaskNote> = v.notes.iter().filter(|n| n.task_num == t.task_num).collect();
            let expanded = v.expanded.contains(&t.task_num);
            let note_text = |n: &TaskNote| format!("=={} - {} {} - {}", name(n.user_num), crate::format::short_date_raw(n.date_time_note.date()), crate::format::short_time(n.date_time_note), n.note);
            let mut notes_s = String::new();
            if !expanded && notes.len() > 1 {
                notes_s = format!("\r\n\u{22EE}\r\n{}", note_text(notes[notes.len() - 1]));
            } else {
                for n in &notes {
                    notes_s += &format!("\r\n{}", note_text(n));
                }
            }
            let long = t.descript.chars().count() > 250 || notes.len() > 1 || (notes.len() == 1 && notes_s.chars().count() > 250);
            let icon = if tracked {
                if t.task_status == TaskStatusEnum::Done {
                    1
                } else if ti.is_unread {
                    4
                } else {
                    2
                }
            } else {
                match t.task_status {
                    TaskStatusEnum::New => 4,
                    TaskStatusEnum::Viewed => 2,
                    _ => 1,
                }
            };
            let cut = |s: &str| if s.chars().count() > 250 { format!("{}(...)", s.chars().take(250).collect::<String>()) } else { s.to_string() };
            let (expand, body) = if !t.descript_override.is_empty() {
                (String::new(), t.descript_override.clone())
            } else if expanded {
                (if long { "-".into() } else { String::new() }, format!("{}{}", t.descript, notes_s))
            } else if long {
                ("+".into(), format!("{}{}", cut(&t.descript), cut(&notes_s)))
            } else {
                (String::new(), format!("{}{}", t.descript, notes_s))
            };
            let color = pri_colors.get(&t.priority_def_num).map(|c| (*c as u32) & 0xFF_FFFF).filter(|c| *c != 0xFF_FFFF && *c != 0);
            rows.push(TaskRow {
                list: None,
                task: Some(t.clone()),
                icon,
                parent: ti.parent_desc.clone(),
                expand,
                attachment: atts.contains(&t.task_num),
                text: format!("{text}{body}"),
                color,
            });
        }
        v.rows = rows;
        Ok(())
    }

    /// The +/- cell clicked: the task expanded or collapsed.
    pub fn tasks_toggle_expand(&mut self, v: &mut TaskView, task_num: i64) -> Result<()> {
        if let Some(i) = v.expanded.iter().position(|n| *n == task_num) {
            v.expanded.remove(i);
        } else {
            v.expanded.push(task_num);
        }
        self.tasks_fill_rows(v)
    }

    /// The Options window opened: collapsed by default and the blocked-task sound, from the user's preferences.
    pub fn tasks_options_load(&mut self) -> Result<(bool, bool)> {
        let u = self.user.user_num;
        let get = |s: &mut Session, k: UserOdFkeyType| -> Result<bool> {
            Ok(s.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (u, k.0))?.first().is_some_and(|p| p.value_string == "1"))
        };
        Ok((get(self, UserOdFkeyType::TaskCollapse)?, get(self, UserOdFkeyType::TaskBlockedMakeSound)?))
    }

    /// Options saved (FormTaskOptions): the two preferences written, the session options set.
    pub fn tasks_options_save(&mut self, v: &mut TaskView, show_done: bool, since: &str, show_archived: bool, collapsed: bool, sound: bool) -> Result<()> {
        let mut since_date = crate::format::parse_short_date(since);
        if since_date.is_none() {
            if show_done {
                return fail("Invalid finished task start date");
            }
            since_date = Some(self.today() - Duration::days(7));
        }
        let u = self.user.user_num;
        for (k, val) in [(UserOdFkeyType::TaskCollapse, collapsed), (UserOdFkeyType::TaskBlockedMakeSound, sound)] {
            let text = if val { "1" } else { "0" };
            match self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (u, k.0))?.into_iter().next() {
                Some(old) => {
                    let mut p = old.clone();
                    p.value_string = text.into();
                    self.db.update(&p, &old)?;
                }
                None => {
                    let mut p = UserOdPref { user_num: u, fkey_type: k, value_string: text.into(), ..Default::default() };
                    self.db.insert(&mut p)?;
                }
            }
        }
        v.show_done = show_done;
        v.show_archived = show_archived;
        v.done_since = since_date.unwrap();
        v.collapsed_default = collapsed;
        self.tasks_refresh(v, true)
    }
}
