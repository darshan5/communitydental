//! The Edit Appointment window's Save on cdtest for a status and provider change, with its questions answered (to
//! compare with the original's: Oracle apptsave). Each argument is "apt|status|prov|hyg|plans Y/N|fees Y/N/-|req|to[|attach]":
//! req D9986, D9987, none (FrmApptBreakRequired closed) or - (not shown); to unsched or book. FormProcBroken is saved as
//! it opens.
use cd_core::appt_break::BreakTo;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::ApptStatus;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(1) {
        let f: Vec<&str> = a.split('|').collect();
        let num: i64 = f[0].parse().unwrap();
        let edit = s.appt_edit(num).unwrap();
        let mut c = edit.changes();
        c.status = ApptStatus(f[1].parse().unwrap());
        c.prov_num = f[2].parse().unwrap();
        c.prov_hyg = f[3].parse().unwrap();
        c.plans_ok = f[4] == "Y";
        c.update_fees = match f[5] {
            "Y" => Some(true),
            "N" => Some(false),
            _ => None,
        };
        if f.len() > 8 && f[8] != "-" {
            for n in f[8].split(',') {
                let n: i64 = n.parse().unwrap();
                if !c.attached.contains(&n) {
                    c.attached.push(n);
                }
            }
        }
        if f[6] != "-" {
            c.break_required = true;
            c.broken_code = if f[6] == "none" { 0 } else { s.break_required_code(f[6] == "D9986").unwrap() };
            c.break_to = if f[7] == "unsched" { BreakTo::Unsched } else { BreakTo::ApptBook };
        }
        let out = match s.save_appt_full(&edit, &c) {
            Ok(o) => o,
            Err(e) => {
                println!("refused {num}: {}", e.0);
                continue;
            }
        };
        if let Some(ask) = out.ask {
            match ask {
                cd_core::appt_edit::SaveAsk::PlansChanged => println!("ASK plans"),
                _ => println!("ASK fees {}", ask.text()),
            }
            continue;
        }
        if let Some(text) = &out.freq {
            println!("ASK freq {}", text.trim_start_matches("This appointment will cause frequency conflicts for the following procedures:\r\n").trim_end_matches("\r\nDo you want to continue?").replace("\r\n", "|"));
            s.save_appt_close(&edit, out.apt_num).unwrap();
        }
        if c.break_required {
            if let Some(p) = out.broken_proc {
                let v = s.proc_broken_view(p).unwrap();
                s.save_proc_broken(&v, &v.proc_date.clone(), &v.amount.clone(), &v.note.clone(), &v.proc.billing_note.clone(), v.proc.prov_num, true).unwrap();
            }
            s.finish_break(num, c.break_to, edit.appt.date_t_stamp).unwrap();
        } else {
            s.after_appt_window(edit.appt.pat_num).unwrap();
        }
        println!("saved {num}");
    }
}
