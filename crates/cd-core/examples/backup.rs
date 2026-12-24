//! Exports cdtest to a folder (to check the export loads back identically): backup <folder>
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let folder = std::env::args().nth(1).unwrap();
    let t = std::time::Instant::now();
    let r = s.backup_run(&folder, false, &mut |_| {}).unwrap();
    println!("{} tables, {} rows in {:.1}s -> {}", r.tables, r.rows, t.elapsed().as_secs_f64(), r.file.display());
}
