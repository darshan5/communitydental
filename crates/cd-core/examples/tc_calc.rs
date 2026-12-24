//! Calc Daily / Calc Week OT on cdtest (to compare with the reference program): tc_calc tccalc emp yyyy-mm-dd daily|week
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().collect();
    let d = chrono::NaiveDate::parse_from_str(&a[3], "%Y-%m-%d").unwrap();
    let real_today = s.today();
    s.today_override = Some(d);
    let mut v = s.time_card_open(a[2].parse().unwrap(), false).unwrap();
    s.today_override = Some(real_today);
    let r = if a[4] == "daily" { s.time_card_calc_daily(&mut v) } else { s.time_card_calc_week_ot(&mut v) };
    match r {
        Ok(()) => println!("done"),
        Err(e) => println!("err {}", e.0),
    }
}
