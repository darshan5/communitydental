//! Editing a day's schedules on cdtest (to compare with the reference program); same steps as its schedday mode.
use cd_core::schedule_setup::SchedFields;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().collect();
    let date = chrono::NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap();
    let mut d = s.schedule_day_open(date).unwrap();
    let ids = |x: &str| -> Vec<i64> { if x == "-" { vec![] } else { x.split(',').map(|n| n.parse().unwrap()).collect() } };
    for step in &a[3..] {
        let f: Vec<&str> = step.split('|').collect();
        let rows = s.schedule_day_rows(&mut d, "");
        let r = match f[0] {
            "add" => s.schedule_day_add_time(&mut d, &ids(f[1]), &ids(f[2]), &SchedFields { start: f[3].into(), stop: f[4].into(), ops: ids(f[5]), note: f[6].into() }, true).map(|_| ()),
            "note" => s.schedule_day_add_note(&mut d, f[1].parse().unwrap(), &ids(f[2]), &ids(f[3]), f[4]),
            "edit" => {
                let idx = rows[f[1].parse::<usize>().unwrap()].0;
                let fl = SchedFields { start: f[2].into(), stop: f[3].into(), ops: ids(f[4]), note: f[5].into() };
                s.schedule_day_edit(&mut d, idx, &fl, true).map(|_| ())
            }
            _ => {
                let idxs: Vec<usize> = if f[1] == "all" { vec![] } else { ids(f[1]).iter().map(|k| rows[*k as usize].0).collect() };
                s.schedule_day_delete(&mut d, &idxs, true).map(|_| ())
            }
        };
        if let Err(e) = r {
            println!("err {step}: {}", e.0);
        }
    }
    s.schedule_day_save(&mut d).unwrap();
    println!("saved");
}
