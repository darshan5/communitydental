//! Manage > Tasks > Search (FormTaskSearch): Tasks.GetTasksNumsForSearch's query as 24.3 builds it, and GetDataSet's
//! rows (Created, Completed, Description with the author, task text and notes, the colour).
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate, Timelike};

/// The search boxes, as FormTaskSearch hands them to Tasks.GetDataSet.
#[derive(Clone, Debug, Default)]
pub struct TaskSearch {
    /// 0 all users; otherwise the user (Me is this user).
    pub user_num: i64,
    pub task_list: String,
    pub task_nums: String,
    pub created_from: Option<NaiveDate>,
    pub created_to: Option<NaiveDate>,
    pub completed_from: Option<NaiveDate>,
    pub completed_to: Option<NaiveDate>,
    pub including: String,
    pub excluding: String,
    pub priority: i64,
    pub pat_num: String,
    pub include_notes: bool,
    pub include_completed: bool,
    pub include_attachments: bool,
    pub limit: bool,
}

/// A row of the grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskSearchRow {
    pub task_num: i64,
    pub created: String,
    pub completed: String,
    pub description: String,
    pub note: String,
    pub pat_num: i64,
    pub color: u32,
}

/// POut.String for MySQL.
fn pout(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars().filter(|c| *c != '\0') {
        match c {
            '\'' => o += "\\'",
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\r' => o += "\\r",
            '\n' => o += "\\n",
            '\t' => o += "\\t",
            _ => o.push(c),
        }
    }
    o
}

/// Tasks.TaskQuoteHelper: the words and "quoted phrases" of a search box, LIKE characters escaped.
pub fn quote_helper(text: &str) -> Vec<String> {
    let t = text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    let ch: Vec<char> = t.chars().collect();
    // The regex (?<=")[^"]*(?=")|[^" ]+, scanned as .NET does (an empty match moves on one character).
    let mut found: Vec<String> = vec![];
    let mut pos = 0usize;
    while pos <= ch.len() {
        if pos > 0 && ch[pos - 1] == '"' {
            if let Some(off) = ch[pos..].iter().position(|c| *c == '"') {
                found.push(ch[pos..pos + off].iter().collect());
                pos = if off == 0 { pos + 1 } else { pos + off };
                continue;
            }
        }
        if pos < ch.len() && ch[pos] != '"' && ch[pos] != ' ' {
            let end = ch[pos..].iter().position(|c| *c == '"' || *c == ' ').map_or(ch.len(), |o| pos + o);
            found.push(ch[pos..end].iter().collect());
            pos = end;
            continue;
        }
        pos += 1;
    }
    let mut list: Vec<String> = found.into_iter().filter(|x| !x.trim().is_empty()).collect();
    let mut i = 0;
    while i < list.len() {
        if list[i].chars().next().is_some_and(char::is_whitespace) {
            let parts: Vec<String> = list[i].trim().split(' ').filter(|x| !x.is_empty()).map(String::from).collect();
            list.remove(i);
            list.extend(parts);
            continue;
        }
        list[i] = list[i].trim().to_string();
        i += 1;
    }
    list
}

impl Session {
    /// The user list for the search's user box: All, Me, then every user not hidden (24.3 shows hidden ones only
    /// to HQ).
    pub fn task_search_users(&mut self) -> Result<Vec<(i64, String)>> {
        Ok(self.db.select::<Userod>("WHERE IsHidden = 0 ORDER BY UserName", ())?.into_iter().map(|u| (u.user_num, u.user_name)).collect())
    }

    /// Search: the boxes checked (24.3's messages), then the rows.
    pub fn task_search(&mut self, q: &TaskSearch) -> Result<Vec<TaskSearchRow>> {
        let mut lists: Vec<i64> = vec![];
        if !q.task_list.is_empty() {
            lists = self.db.rows(&format!("SELECT TaskListNum FROM tasklist WHERE Descript LIKE '%{}%'", pout(&q.task_list)), ())?.iter().map(|r| r[0].as_i64()).collect();
            if lists.is_empty() {
                return fail("Task List not found.");
            }
        }
        let mut nums: Vec<i64> = vec![];
        if !q.task_nums.is_empty() {
            for x in q.task_nums.split(',').filter(|x| !x.is_empty()) {
                match x.trim().parse::<i64>() {
                    Ok(n) => nums.push(n),
                    Err(_) => return fail("Invalid Task Num format."),
                }
            }
        }
        let pat_num = if q.pat_num.is_empty() {
            0
        } else {
            match q.pat_num.trim().parse::<i64>() {
                Ok(n) => n,
                Err(_) => return fail("Invalid PatNum format."),
            }
        };
        let found = self.task_search_nums(q, &lists, &nums, pat_num)?;
        self.task_search_rows(q, &lists, pat_num, &found)
    }

    /// Tasks.GetTasksNumsForSearch.
    fn task_search_nums(&mut self, q: &TaskSearch, lists: &[i64], nums: &[i64], pat_num: i64) -> Result<Vec<i64>> {
        let d = |x: NaiveDate| format!("'{}'", x.format("%Y-%m-%d"));
        let done = TaskStatusEnum::Done.0;
        let mut w: Vec<String> = vec![];
        let mut wn: Vec<String> = vec![];
        let mut join_task = false;
        if !q.include_completed {
            w.push(format!("task.TaskStatus!={done}"));
            wn.push(format!("task.TaskStatus!={done}"));
            join_task = true;
        }
        if q.user_num != 0 {
            w.push(format!("task.UserNum={}", q.user_num));
            wn.push(format!("tasknote.UserNum={}", q.user_num));
        }
        let ln = lists.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        if !lists.is_empty() {
            w.push(format!("task.TaskListNum IN({ln})"));
            wn.push(format!("task.TaskListNum IN({ln})"));
            join_task = true;
        }
        if !nums.is_empty() {
            let tn = nums.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
            w.push(format!("task.TaskNum IN ({tn})"));
            wn.push(format!("tasknote.TaskNum IN ({tn})"));
        }
        if let Some(x) = q.created_from {
            w.push(format!("DATE(task.DateTimeOriginal)>={}", d(x)));
            wn.push(format!("DATE(tasknote.DateTimeNote)>={}", d(x)));
        }
        if let Some(x) = q.created_to {
            w.push(format!("DATE(task.DateTimeOriginal)<={}", d(x)));
            wn.push(format!("DATE(tasknote.DateTimeNote)<={}", d(x)));
        }
        if let Some(x) = q.completed_from {
            w.push(format!("DATE(task.DateTimeFinished)>={}", d(x)));
            wn.push(format!("DATE(task.DateTimeFinished)>={}", d(x)));
            join_task = true;
        }
        if let Some(x) = q.completed_to {
            w.push(format!("DATE(task.DateTimeFinished)<={}", d(x)));
            wn.push(format!("DATE(task.DateTimeFinished)<={}", d(x)));
            join_task = true;
        }
        let mut include_kw = false;
        if !q.including.is_empty() {
            include_kw = true;
            for s in quote_helper(&q.including) {
                let s = pout(&s);
                if q.include_attachments {
                    w.push(format!("(task.Descript LIKE '%{s}%' OR taskattachment.Description LIKE '%{s}%' OR taskattachment.TextValue LIKE '%{s}%')"));
                } else {
                    w.push(format!("task.Descript LIKE '%{s}%'"));
                }
                wn.push(format!("tasknote.Note LIKE '%{s}%'"));
            }
        }
        if q.priority != 0 {
            w.push(format!("task.PriorityDefNum={}", q.priority));
            wn.push(format!("task.PriorityDefNum={}", q.priority));
            join_task = true;
        }
        if pat_num != 0 {
            w.push(format!("task.ObjectType={}", TaskObjectType::Patient.0));
            w.push(format!("task.KeyNum={pat_num}"));
            wn.push(format!("task.ObjectType={}", TaskObjectType::Patient.0));
            wn.push(format!("task.KeyNum={pat_num}"));
            join_task = true;
        }
        let where_clause = if w.is_empty() { String::new() } else { format!("WHERE {} ", w.join(" AND ")) };
        let note_join = if join_task { "INNER JOIN task ON tasknote.TaskNum=task.TaskNum " } else { "" };
        let where_note = if !wn.is_empty() && q.include_notes { format!("WHERE {} ", wn.join(" AND ")) } else { String::new() };
        let mut exclude_kw = false;
        let mut c = "SELECT TaskNum FROM (".to_string();
        if !q.excluding.is_empty() {
            let ex: Vec<String> = quote_helper(&q.excluding).iter().map(|x| pout(x)).collect();
            exclude_kw = true;
            c += &format!("SELECT task.TaskNum, task.DateTimeOriginal DateTimeSearch FROM task WHERE task.Descript NOT LIKE '%{}%' ", ex[0]);
            for x in ex.iter().skip(1) {
                c += &format!("AND task.Descript NOT LIKE '%{x}%' ");
            }
            if !q.include_completed {
                c += &format!("AND task.TaskStatus!={done} ");
            }
            if q.include_notes {
                c += &format!("AND task.TaskNum NOT IN (SELECT tasknote.TaskNum FROM tasknote WHERE tasknote.Note LIKE '%{}%' ", ex[0]);
                for x in ex.iter().skip(1) {
                    c += &format!("OR tasknote.Note LIKE '%{x}%' ");
                }
                c += ") ";
            }
            if q.include_attachments {
                c += &format!("AND task.TaskNum NOT IN (SELECT taskattachment.TaskNum FROM taskattachment WHERE taskattachment.Description LIKE '%{0}%' OR taskattachment.TextValue LIKE '%{0}%' ", ex[0]);
                for x in ex.iter().skip(1) {
                    c += &format!("OR taskattachment.Description LIKE '%{x}%' OR taskattachment.TextValue LIKE '%{x}%' ");
                }
                c += ") ";
            }
            if include_kw {
                c += "AND task.TaskNum IN ";
            }
        }
        let attach_join = if q.include_attachments { "LEFT JOIN taskattachment ON task.TaskNum=taskattachment.TaskNum " } else { "" };
        if (include_kw && exclude_kw) || (!w.is_empty() && exclude_kw) {
            if !include_kw {
                c += "AND task.TaskNum IN ";
            }
            c += &format!("(SELECT task.TaskNum FROM task {attach_join}{where_clause}");
            if q.include_notes {
                c += &format!(" UNION (SELECT tasknote.TaskNum FROM tasknote {note_join}{where_note})");
            }
            if !q.include_completed
                || q.user_num != 0
                || pat_num != 0
                || !lists.is_empty()
                || q.created_from.is_some()
                || q.created_to.is_some()
                || q.completed_from.is_some()
                || q.completed_to.is_some()
                || q.include_attachments
                || exclude_kw
            {
                c += ")";
            }
        } else if exclude_kw {
        } else {
            c += &format!("(SELECT task.TaskNum,task.DateTimeOriginal DateTimeSearch FROM task {attach_join}{where_clause})");
            if q.include_notes {
                c += &format!(" UNION (SELECT tasknote.TaskNum,tasknote.DateTimeNote DateTimeSearch FROM tasknote {note_join}{where_note})");
            }
        }
        c += ") tasksearch GROUP BY tasksearch.TaskNum ORDER BY MIN(tasksearch.DateTimeSearch) DESC ";
        if q.limit {
            c += " LIMIT 50";
        }
        Ok(self.db.rows_text(&c)?.iter().map(|r| r[0].as_i64()).collect())
    }

    /// Tasks.GetDataSet's rows for the tasks found.
    fn task_search_rows(&mut self, q: &TaskSearch, lists: &[i64], pat_num: i64, found: &[i64]) -> Result<Vec<TaskSearchRow>> {
        if found.is_empty() {
            return Ok(vec![]);
        }
        let ids = found.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let mut tasks = self.db.select::<Task>(&format!("WHERE TaskNum IN({ids}) ORDER BY DateTimeEntry"), ())?;
        tasks.retain(|t| {
            (lists.is_empty() || lists.contains(&t.task_list_num))
                && (q.priority == 0 || q.priority == t.priority_def_num)
                && (pat_num == 0 || (t.object_type == TaskObjectType::Patient && t.key_num == pat_num))
                && q.completed_from.is_none_or(|d| t.date_time_finished.date() >= d)
                && q.completed_to.is_none_or(|d| t.date_time_finished.date() <= d)
        });
        let min = chrono::NaiveDateTime::default();
        let key = |t: &Task| if t.date_time_original == min || t.date_time_original.year() <= 1 { t.date_time_entry } else { t.date_time_original };
        // OrderByDescending is a stable sort.
        tasks.sort_by(|a, b| key(b).cmp(&key(a)));
        let notes = if q.include_notes { self.db.select::<TaskNote>(&format!("WHERE TaskNum IN ({ids})"), ())? } else { vec![] };
        let colors = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ProgNoteColors.0,))?;
        let color = |i: usize| colors.get(i).map_or(0, |d| d.item_color as u32);
        let users: std::collections::HashMap<i64, String> = self.db.select::<Userod>("", ())?.into_iter().map(|u| (u.user_num, u.user_name)).collect();
        let uname = |n: i64| users.get(&n).cloned().unwrap_or_default();
        let all_lists = self.db.select::<TaskList>("", ())?;
        let picked: Vec<TaskList> = all_lists.iter().filter(|l| lists.contains(&l.task_list_num)).cloned().collect();
        // TaskLists.GetFullPath(num, the searched lists): with no list searched the list is read alone and its parents
        // are looked for in the empty list, so only its own name shows.
        let full_path = |n: i64| -> String {
            if picked.is_empty() {
                return all_lists.iter().find(|x| x.task_list_num == n).map_or(String::new(), |l| l.descript.clone());
            }
            let src = &picked;
            let Some(mut l) = src.iter().find(|x| x.task_list_num == n).cloned() else { return String::new() };
            let mut s = l.descript.clone();
            let mut guard = 0;
            while l.parent != 0 && guard < 100 {
                guard += 1;
                match src.iter().find(|x| x.task_list_num == l.parent) {
                    Some(p) => {
                        s = format!("{}/{s}", p.descript);
                        l = p.clone();
                    }
                    None => break,
                }
            }
            s
        };
        let mut rows = vec![];
        for t in &tasks {
            let mut r = TaskSearchRow { task_num: t.task_num, ..Default::default() };
            let mut txt = String::new();
            if t.task_status == TaskStatusEnum::Done {
                r.color = color(20);
                txt += "Completed ";
            } else {
                r.color = color(18);
            }
            r.description = if t.task_list_num != 0 { format!("{txt}In List: {}", full_path(t.task_list_num)) } else { format!("{txt}Not in list") };
            let mut note = String::new();
            if !t.descript.starts_with("==") && t.user_num != 0 {
                note += &format!("{} - ", uname(t.user_num));
            }
            note += &t.descript;
            if q.include_notes {
                let mut mine: Vec<&TaskNote> = notes.iter().filter(|n| n.task_num == t.task_num).collect();
                mine.sort_by_key(|n| n.date_time_note);
                for n in mine {
                    note += &format!("\r\n=={} - {} {} - {}", uname(n.user_num), crate::format::short_date_raw(n.date_time_note.date()), crate::format::short_time(n.date_time_note), n.note);
                }
            }
            r.note = note;
            if t.object_type == TaskObjectType::Patient {
                r.pat_num = t.key_num;
            }
            if t.date_task.year() > 1880 {
                r.created = t.date_task.format("%m/%d/%Y").to_string();
            } else if t.date_time_original.year() > 1880 {
                r.created = crate::format::short_date_raw(t.date_time_original.date());
            }
            if t.date_time_finished.year() > 1880 {
                r.completed = t.date_time_finished.format("%m/%d/%Y").to_string();
            }
            let _ = t.date_time_entry.hour();
            rows.push(r);
        }
        Ok(rows)
    }
}
