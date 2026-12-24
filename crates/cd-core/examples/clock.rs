//! The time clock on cdtest (to compare with the reference program): clock clock "in|emp" "out|emp|0, 1 or 2"...
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::TimeClockStatus;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let emp: i64 = f[1].parse().unwrap();
        let r = if f[0] == "in" { s.clock_in(emp).map(|_| ()) } else { s.clock_out(emp, Some(TimeClockStatus(f[2].parse().unwrap()))) };
        match r {
            Ok(()) => println!("ok {a}"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
