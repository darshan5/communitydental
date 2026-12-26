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
        let tx = EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth, surf: if f[4] == "-" { String::new() } else { f[4].into() } };
        let (button, quick) = if let Some(q) = f[1].strip_prefix('q') { (None, Some(q.parse().unwrap())) } else { (Some(f[1].parse().unwrap()), None) };
        // The auto code answers, one Y or N per question in order (N when they run out), as the reference reads them.
        let auto: Vec<bool> = std::env::var("AUTO").unwrap_or_default().chars().map(|c| c == 'Y').collect();
        let questions = match s.proc_button_questions(pat, button, quick, &tx) {
            Ok(q) => q,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        let answers: Vec<bool> = (0..questions.len()).map(|i| auto.get(i).copied().unwrap_or(false)).collect();
        for (q, a) in questions.iter().zip(&answers) {
            let code = s.db.select_one::<cd_model::ProcedureCode>(q.code_num).unwrap().unwrap();
            println!("autocode {} {}", code.proc_code, if *a { "Y" } else { "N" });
        }
        let mut used = answers.len();
        let tx = tx.answered(answers);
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
                // Edit Procedure opened after a No: OK keeps it as charted (EDITNO=cancel deletes it).
                Ok(RunStep::EditNo(n)) => {
                    if edit_no(&mut s, n, status, &auto, &mut used) {
                        s.chart_auto_no_saved(n, &run.tx).unwrap();
                    } else {
                        s.chart_auto_no_cancel(n).unwrap();
                        println!("editno deleted {n}");
                    }
                }
                Ok(RunStep::Window(p)) => {
                    let ptx = match s.chart_pending_question(pat, &p, status).unwrap() {
                        Some(q) => {
                            let a = auto.get(used).copied().unwrap_or(false);
                            used += 1;
                            let code = s.db.select_one::<cd_model::ProcedureCode>(q.code_num).unwrap().unwrap();
                            println!("autocode {} {}", code.proc_code, if a { "Y" } else { "N" });
                            run.tx.answered(vec![a])
                        }
                        None => run.tx.answered(vec![]),
                    };
                    let n = match s.chart_pending(pat, p, &ptx) {
                        Ok(n) => {
                            run.charted_procs.push(n);
                            n
                        }
                        Err(e) => {
                            println!("refused pending: {}", e.0);
                            continue;
                        }
                    };
                    if !ptx.auto_no.borrow().is_empty() && !edit_no(&mut s, n, status, &auto, &mut used) {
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
