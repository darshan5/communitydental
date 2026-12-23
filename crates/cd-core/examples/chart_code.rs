//! Types procedure codes into the Chart module's Enter Treatment panel on cdtest (to compare with the reference
//! program): chart_code chartcode pat:code:status:teeth:surf[:window]... (teeth comma-separated, - for none). When
//! 24.3 opens the Edit Procedure window, `window` gives what is typed there (key=val,key=val as proc_edit's keys, or
//! cancel).
use cd_core::chart_entry::EnterTx;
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
            "Cn" => ProcStat::Cn,
            x => panic!("status {x}"),
        };
        let teeth = if f[3] == "-" { vec![] } else { f[3].split(',').map(String::from).collect() };
        let tx = EnterTx { status, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth, surf: if f[4] == "-" { String::new() } else { f[4].into() } };
        let pat: i64 = f[0].parse().unwrap();
        match s.enter_typed_code(pat, f[1], &tx) {
            Ok(r) => {
                println!("added {:?}", r.added);
                for p in r.pending {
                    let n = match s.chart_pending(pat, p, &tx) {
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
                            "range" => fl.range = val.split('/').map(String::from).collect(),
                            "fee" => fl.fee = val.into(),
                            _ => panic!("key {k}"),
                        }
                    }
                    match s.proc_edit_save(&mut v, &mut fl, &[], false) {
                        Ok(ProcSave::Done) => {
                            s.chart_pending_saved(n, &tx).unwrap();
                            println!("saved {n}");
                        }
                        Ok(ProcSave::Ask(q)) => println!("asked {q:?}"),
                        Err(e) => println!("refused window: {}", e.0),
                    }
                }
            }
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
