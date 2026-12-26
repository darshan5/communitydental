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
        let tx = EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth, surf: if f[4] == "-" { String::new() } else { f[4].into() } };
        let pat: i64 = f[0].parse().unwrap();
        // The auto code answers, one Y or N per question in order (N when they run out), as the reference reads them.
        let auto: Vec<bool> = std::env::var("AUTO").unwrap_or_default().chars().map(|c| c == 'Y').collect();
        let mut used = 0usize;
        let first = s.enter_typed_code(pat, f[1], &tx);
        let res = match first {
            Ok(r) if !r.questions.is_empty() => {
                let n = r.questions.len();
                let answers: Vec<bool> = (0..n).map(|i| auto.get(i).copied().unwrap_or(false)).collect();
                for (q, a) in r.questions.iter().zip(&answers) {
                    let code = s.db.select_one::<cd_model::ProcedureCode>(q.code_num).unwrap().unwrap();
                    println!("autocode {} {}", code.proc_code, if *a { "Y" } else { "N" });
                }
                used = n;
                s.enter_typed_code(pat, f[1], &tx.answered(answers))
            }
            x => x,
        };
        // ProcEditRequireAutoCodes: a typed code stops at each No for its Edit Procedure window, then goes on.
        let mut res = res;
        while let Ok(r) = &res {
            let Some(rtx) = r.resume.clone() else { break };
            let n = *r.edit_no.last().unwrap();
            if edit_no(&mut s, n, status, &auto, &mut used) {
                s.chart_auto_no_saved(n, &rtx).unwrap();
            } else if let Err(e) = s.chart_auto_no_cancel(n) {
                println!("refused delete: {}", e.0);
            } else {
                println!("editno deleted {n}");
            }
            res = s.enter_typed_code(pat, f[1], &rtx);
        }
        let tx = tx.answered(vec![]);
        match res {
            Ok(r) => {
                println!("added {:?}", r.added);
                for p in r.pending {
                    let q = s.chart_pending_question(pat, &p, status).unwrap();
                    let tx = match q {
                        Some(q) => {
                            let a = auto.get(used).copied().unwrap_or(false);
                            used += 1;
                            let code = s.db.select_one::<cd_model::ProcedureCode>(q.code_num).unwrap().unwrap();
                            println!("autocode {} {}", code.proc_code, if a { "Y" } else { "N" });
                            tx.answered(vec![a])
                        }
                        None => tx.answered(vec![]),
                    };
                    let n = match s.chart_pending(pat, p, &tx) {
                        Ok(n) => n,
                        Err(e) => {
                            println!("refused pending: {}", e.0);
                            continue;
                        }
                    };
                    if !tx.auto_no.borrow().is_empty() && !edit_no(&mut s, n, status, &auto, &mut used) {
                        s.chart_auto_no_cancel(n).unwrap();
                        println!("editno deleted {n}");
                        continue;
                    }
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
                    // The window's own auto code question (TryAutoCodesPrompt), answered from AUTO as well.
                    let mut answered = vec![];
                    let saved = loop {
                        match s.proc_edit_save(&mut v, &mut fl, &answered, false) {
                            Ok(ProcSave::Ask(cd_core::proc_edit::ProcQuestion::AutoCode)) => {
                                let a = auto.get(used).copied().unwrap_or(false);
                                used += 1;
                                println!("autocode {} {}", v.auto_text.split(' ').next().unwrap_or(""), if a { "Y" } else { "N" });
                                answered.push(if a { cd_core::proc_edit::ProcQuestion::AutoCode } else { cd_core::proc_edit::ProcQuestion::AutoCodeNo });
                            }
                            other => break other,
                        }
                    };
                    match saved {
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

/// ShowFormAutoCodeLessIntrusive's Edit Procedure window for a No (ProcEditRequireAutoCodes). EDITNO=ok saves it with
/// nothing typed (its own auto code question answered from AUTO); anything else, or a window that stays open, cancels.
/// True when saved.
fn edit_no(s: &mut cd_core::Session, n: i64, status: ProcStat, auto: &[bool], used: &mut usize) -> bool {
    println!("editno {n}");
    if std::env::var("EDITNO").as_deref() != Ok("ok") {
        return false;
    }
    let mut v = s.proc_edit_open_as(n, false, Some(status)).unwrap();
    let mut fl = s.proc_edit_fields(&v);
    let mut answered = vec![];
    let saved = loop {
        match s.proc_edit_save(&mut v, &mut fl, &answered, false) {
            Ok(ProcSave::Ask(cd_core::proc_edit::ProcQuestion::AutoCode)) => {
                let a = auto.get(*used).copied().unwrap_or(false);
                *used += 1;
                println!("autocode {} {}", v.auto_text.split(' ').next().unwrap_or(""), if a { "Y" } else { "N" });
                answered.push(if a { cd_core::proc_edit::ProcQuestion::AutoCode } else { cd_core::proc_edit::ProcQuestion::AutoCodeNo });
            }
            other => break other,
        }
    };
    match saved {
        Ok(ProcSave::Done) => true,
        Ok(ProcSave::Ask(q)) => {
            println!("window asked {q:?}");
            false
        }
        Err(e) => {
            println!("window stays: {}", e.0);
            false
        }
    }
}
