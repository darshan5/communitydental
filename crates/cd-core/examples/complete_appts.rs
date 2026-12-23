//! Sets the given appointments complete on cdtest as the Edit Appointment window does (to compare with the original's).
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::ApptStatus;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(1) {
        let num: i64 = a.parse().unwrap();
        let edit = s.appt_edit(num).unwrap();
        let mut c = edit.changes();
        c.status = ApptStatus::Complete;
        match s.save_appt(&edit, &c) {
            Ok(_) => println!("completed {num}"),
            Err(e) => println!("refused {num}: {}", e.0),
        }
        s.after_appt_window(edit.appt.pat_num).unwrap();
    }
}
