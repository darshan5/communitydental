//! Runs the treatment plan upkeep for the given patients on cdtest (to compare with the original's).
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(1) {
        s.audit_plans(a.parse().unwrap()).unwrap();
    }
}
