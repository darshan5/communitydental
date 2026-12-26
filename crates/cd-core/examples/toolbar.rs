//! Runs the Appointments toolbar on cdtest as the module does after its questions (to compare with the original's).
//! toolbar complete <aptNum[:Y|N]>... (the provider question's answer); toolbar unsched <aptNum>... ; toolbar break <aptNum:code:to>... (code D9986, D9987 or none; to unsched or
//! book; FormProcBroken saved as it opens) ; toolbar delete <aptNum:keep>... (keep 1 keeps the note as a commlog).
use cd_core::appt_break::BreakTo;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("mode");
    for a in args {
        let f: Vec<&str> = a.split(':').collect();
        let num: i64 = f[0].parse().unwrap();
        let r = match mode.as_str() {
            "complete" => (|| {
                // aptNum[:Y|N]: the answer to DoRemoveCompletedProcs' question, when it asks.
                match s.book_complete_provs(num)? {
                    cd_core::appt_toolbar::CompleteProvs::Ask(_) => match f.get(1) {
                        Some(&"Y") => s.book_complete_answered(num, true),
                        Some(&"N") => s.book_complete_answered(num, false),
                        _ => Err(cd_core::Error("ASK provs".into())),
                    },
                    cd_core::appt_toolbar::CompleteProvs::Info(m) => {
                        println!("INFO {}", m.replace("\r\n", "|"));
                        s.book_complete_answered(num, false)
                    }
                    cd_core::appt_toolbar::CompleteProvs::Keep => s.book_complete_answered(num, false),
                }
            })(),
            "unsched" => s.book_unsched_check(num).and_then(|recall| if recall { Err(cd_core::Error("recall appointment".into())) } else { s.book_unsched(num) }),
            "delete" => s.book_delete(num, f[1] == "1"),
            "break" => (|| {
                let code = if f[1] == "none" { None } else { Some(s.break_code(f[1] == "D9986")?) };
                let to = if f[2] == "unsched" { BreakTo::Unsched } else { BreakTo::ApptBook };
                s.book_break_start(num)?;
                let (appt, proc) = s.book_break(num, code.as_ref(), to)?;
                if let Some(p) = proc {
                    let v = s.proc_broken_view(p)?;
                    s.save_proc_broken(&v, &v.proc_date.clone(), &v.amount.clone(), &v.note.clone(), &v.proc.billing_note.clone(), v.proc.prov_num, true)?;
                    s.book_break_prepay_transfer(&appt, p)?;
                }
                if let Some(msg) = s.book_break_finish(&appt, to)? {
                    println!("message {num}: {msg}");
                }
                Ok(())
            })(),
            _ => panic!("unknown mode"),
        };
        match r {
            Ok(()) => println!("done {num}"),
            Err(e) => println!("refused {num}: {}", e.0),
        }
    }
}
