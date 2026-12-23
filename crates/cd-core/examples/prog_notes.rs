//! Prints the Chart's progress notes rows for patients on cdtest, as the reference program's prognotes mode does.
use cd_core::prog_notes::ProgFilters;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(1) {
        let p: i64 = a.parse().unwrap();
        for r in s.prog_notes(p, &ProgFilters::default()).unwrap() {
            println!("{}", r.oracle_line(p));
        }
    }
}
