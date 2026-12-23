//! Breaks the given appointments on cdtest as the Edit Appointment window does (to compare with the original's).
//! Each argument is aptNum:code:to, code D9986, D9987 or none, to unsched or book. FormProcBroken is saved as it opens.
use cd_core::appt_break::BreakTo;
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
        c.status = ApptStatus::Broken;
        c.broken_code = if f[1] == "none" { 0 } else { s.break_code(f[1] == "D9986").unwrap().code_num };
        c.break_to = if f[2] == "unsched" { BreakTo::Unsched } else { BreakTo::ApptBook };
        let out = match s.save_appt_full(&edit, &c) {
            Ok(o) => o,
            Err(e) => {
                println!("refused {num}: {}", e.0);
                continue;
            }
        };
        if let Some(p) = out.broken_proc {
            let v = s.proc_broken_view(p).unwrap();
            s.save_proc_broken(&v, &v.proc_date.clone(), &v.amount.clone(), &v.note.clone(), &v.proc.billing_note.clone(), v.proc.prov_num, true).unwrap();
        }
        s.finish_break(num, c.break_to, edit.appt.date_t_stamp).unwrap();
        println!("broken {num}");
    }
}
