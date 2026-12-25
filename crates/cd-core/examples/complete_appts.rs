//! Sets the given appointments complete on cdtest as the Edit Appointment window does (to compare with the original's:
//! Oracle complete). Each argument is aptNum[:Y|N], the answer to DoRemoveCompletedProcs' provider question.
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::ApptStatus;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(1) {
        let f: Vec<&str> = a.split(':').collect();
        let num: i64 = f[0].parse().unwrap();
        let edit = s.appt_edit(num).unwrap();
        let mut c = edit.changes();
        c.status = ApptStatus::Complete;
        c.complete_provs = match f.get(1) {
            Some(&"Y") => Some(true),
            Some(&"N") => Some(false),
            _ => None,
        };
        match s.save_appt_full(&edit, &c) {
            Ok(o) if o.ask.is_some() => {
                println!("refused {num}: ASK provs");
                continue;
            }
            Ok(_) => println!("completed {num}"),
            Err(e) => println!("refused {num}: {}", e.0),
        }
        s.after_appt_window(edit.appt.pat_num).unwrap();
    }
}
