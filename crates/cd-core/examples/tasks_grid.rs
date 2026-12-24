//! The task grid on cdtest (to compare with the reference program): tasks_grid tasksgrid Tab listNum,listNum|-
use cd_core::tasks::TaskTab;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().collect();
    let tab = match a[2].as_str() {
        "ForUser" => TaskTab::ForUser,
        "UserNew" => TaskTab::UserNew,
        "OpenTickets" => TaskTab::OpenTickets,
        "PatientTickets" => TaskTab::PatientTickets,
        "Reminders" => TaskTab::Reminders,
        "RepeatingSetup" => TaskTab::Repeating,
        _ => TaskTab::Main,
    };
    let mut v = s.tasks_open().unwrap();
    s.tasks_tab(&mut v, tab).unwrap();
    if a[3] != "-" {
        for n in a[3].split(',') {
            let l = s.db.select_one::<cd_model::TaskList>(n.parse::<i64>().unwrap()).unwrap().unwrap();
            s.tasks_open_list(&mut v, l).unwrap();
        }
    }
    let tracked = s.db.pref("TasksNewTrackedByUser").unwrap().as_deref() == Some("1");
    for r in &v.rows {
        let mut cells = vec![r.icon.to_string()];
        if tab == TaskTab::UserNew && !tracked {
            cells.push(if r.task.is_some() { "read".into() } else { String::new() });
        }
        if matches!(tab, TaskTab::UserNew | TaskTab::OpenTickets | TaskTab::PatientTickets) {
            cells.push(r.parent.clone());
        }
        cells.push(r.expand.clone());
        cells.push(if r.attachment { "X".into() } else { String::new() });
        cells.push(r.text.replace("\r\n", "~"));
        println!("{}", cells.join("|"));
    }
}
