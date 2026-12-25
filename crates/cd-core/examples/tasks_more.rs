//! Manage > Tasks, the pieces after the first build, step for step as the reference program TasksRef:
//!   dated <Day|Week|Month> <yyyy-mm-dd>   open the tab on the date (the dated trunk automation), print the grid's lists and tasks
//!   search "<k=v;...>"                     the Search window's rows (keys as TasksRef)
use cd_core::tasks::TaskTab;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    match a[0].as_str() {
        "dated" => {
            let tab = match a[1].as_str() {
                "Day" => TaskTab::ByDate,
                "Week" => TaskTab::ByWeek,
                _ => TaskTab::ByMonth,
            };
            let date = chrono::NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap();
            let mut v = s.tasks_open().unwrap();
            v.date = date;
            s.tasks_tab(&mut v, tab).unwrap();
            for l in &v.lists {
                println!("L|{}|{}|{}|{}|{}", l.list.descript, l.list.from_num, l.list.date_tl, l.list.date_type.0, l.new_count);
            }
            for t in &v.tasks {
                println!("T|{}|{}|{}|{}|{}", t.task.descript, t.task.from_num, t.task.date_task, t.task.date_type.0, t.task.task_status.0);
            }
        }
        "search" => {
            let mut q = cd_core::task_search::TaskSearch::default();
            for p in a[1].split(';').filter(|p| !p.is_empty()) {
                let (k, v) = p.split_once('=').unwrap();
                let date = || cd_core::format::parse_short_date(v);
                match k {
                    "user" => q.user_num = v.parse().unwrap(),
                    "list" => q.task_list = v.into(),
                    "nums" => q.task_nums = v.into(),
                    "cf" => q.created_from = date(),
                    "ct" => q.created_to = date(),
                    "df" => q.completed_from = date(),
                    "dt" => q.completed_to = date(),
                    "inc" => q.including = v.into(),
                    "exc" => q.excluding = v.into(),
                    "pri" => q.priority = v.parse().unwrap(),
                    "pat" => q.pat_num = v.into(),
                    "notes" => q.include_notes = v == "Y",
                    "completed" => q.include_completed = v == "Y",
                    "att" => q.include_attachments = v == "Y",
                    "limit" => q.limit = v == "Y",
                    _ => {}
                }
            }
            match s.task_search(&q) {
                Ok(rows) => {
                    for r in rows {
                        println!("R|{}|{}|{}|{}|{}|{}|{}", r.created, r.completed, r.description, r.note.replace("\r\n", "~"), if r.pat_num == 0 { String::new() } else { r.pat_num.to_string() }, r.task_num, r.color);
                    }
                }
                Err(e) => println!("MSG {}", e.0),
            }
        }
        "hist" => {
            for r in s.task_history(a[1].parse().unwrap()).unwrap() {
                println!("H|{}|{}|{}|{}", r[0], r[1], r[2], r[3].replace("\r\n", "~"));
            }
        }
        _ => panic!("mode"),
    }
}
