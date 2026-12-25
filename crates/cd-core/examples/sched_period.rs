//! The schedule calendar on cdtest (to compare with the reference program): sched_period schedperiod from to provs emps Y/N
use cd_core::schedule_setup::ScheduleFilter;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().collect();
    let ids = |x: &str| if x == "-" { vec![] } else { x.split(',').map(|n| n.parse().unwrap()).collect() };
    let d = |x: &str| chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap().format("%-m/%-d/%Y").to_string();
    let f = ScheduleFilter { from: d(&a[2]), to: d(&a[3]), providers: ids(&a[4]), employees: ids(&a[5]), practice_notes: a[6] == "Y", ..Default::default() };
    let (_, rows) = s.schedule_period(&f).unwrap();
    for r in rows {
        println!("{}", r.iter().map(|c| c.replace("\r\n", "~")).collect::<Vec<_>>().join("|"));
    }
}
