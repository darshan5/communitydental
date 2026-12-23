//! Clicks procedure buttons in the Chart module on cdtest (to compare with the reference program):
//! proc_button procbutton pat:button(or qNUM):status:teeth:surf[:window]... When a procedure needs the Edit Procedure
//! window, `window` gives what is typed there (key=val,... as chart_code's), or cancel.
use cd_core::chart_entry::EnterTx;
use cd_core::proc_buttons::RunStep;
use cd_core::proc_edit::ProcSave;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::ProcStat;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split(':').collect();
        let status = match f[2] {
            "TP" => ProcStat::TP,
            "C" => ProcStat::C,
            "EC" => ProcStat::EC,
            "EO" => ProcStat::EO,
            "R" => ProcStat::R,
            _ => ProcStat::Cn,
        };
        let pat: i64 = f[0].parse().unwrap();
        let teeth = if f[3] == "-" { vec![] } else { f[3].split(',').map(String::from).collect() };
        let tx = EnterTx { status, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth, surf: if f[4] == "-" { String::new() } else { f[4].into() } };
        let (button, quick) = if let Some(q) = f[1].strip_prefix('q') { (None, Some(q.parse().unwrap())) } else { (Some(f[1].parse().unwrap()), None) };
        let mut run = match s.proc_button_start(pat, button, quick, &tx) {
            Ok(r) => r,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        loop {
            match s.button_run_next(&mut run) {
                Ok(RunStep::Done) => break,
                Ok(RunStep::Window(p)) => {
                    let n = match s.chart_pending(pat, p, &run.tx) {
                        Ok(n) => n,
                        Err(e) => {
                            println!("refused pending: {}", e.0);
                            continue;
                        }
                    };
                    let mut v = s.proc_edit_open_as(n, true, Some(status)).unwrap();
                    let window = f.get(5).copied().unwrap_or("cancel");
                    if window == "cancel" {
                        s.proc_edit_cancel(&v).unwrap();
                        println!("cancelled {n}");
                        continue;
                    }
                    let mut fl = s.proc_edit_fields(&v);
                    for kv in window.split(',') {
                        let (k, val) = kv.split_once('=').unwrap();
                        match k {
                            "tooth" => fl.tooth = val.into(),
                            "surf" => fl.surf = val.into(),
                            "area" => fl.area = val.into(),
                            "fee" => fl.fee = val.into(),
                            _ => panic!("key {k}"),
                        }
                    }
                    match s.proc_edit_save(&mut v, &mut fl, &[], false) {
                        Ok(ProcSave::Done) => {
                            s.chart_pending_saved(n, &run.tx).unwrap();
                            println!("saved {n}");
                        }
                        Ok(ProcSave::Ask(q)) => println!("asked {q:?}"),
                        Err(e) => println!("refused window: {}", e.0),
                    }
                }
                Err(e) => {
                    println!("refused {a}: {}", e.0);
                    break;
                }
            }
        }
        for m in &run.messages {
            println!("message: {m}");
        }
    }
}
