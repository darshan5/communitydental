//! The time card Manage grid on cdtest (to compare with the reference program): tc_manage tcmanage yyyy-mm-dd
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().collect();
    s.today_override = Some(chrono::NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap());
    let (periods, i) = s.time_manage_periods().unwrap();
    for r in s.time_manage_rows(&periods[i]).unwrap() {
        println!("{}", r.cells.join("|"));
    }
}
