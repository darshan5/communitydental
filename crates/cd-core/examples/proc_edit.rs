//! The Edit Procedure window on cdtest (to compare with the reference program):
//! proc_edit procedit "procNum|key=val;key=val|answers"... Keys: status, complete, delete, date, fee, discount,
//! tooth, surf, area, prov, dx, prio, place, claimnote, note (\n for a new line). Answers Y/N, one per question.
use cd_core::proc_edit::ProcSave;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::ProcStat;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let parts: Vec<&str> = a.split('|').collect();
        let num: i64 = parts[0].parse().unwrap();
        let answers: Vec<bool> = parts.get(2).unwrap_or(&"").chars().map(|c| c == 'Y').collect();
        let mut v = match s.proc_edit_open(num, false) {
            Ok(v) => v,
            Err(e) => {
                println!("refused {num}: {}", e.0);
                continue;
            }
        };
        let mut f = s.proc_edit_fields(&v);
        let mut from_complete = false;
        let mut stop = None;
        let mut delete = false;
        let mut lock = false;
        let mut locked_action: Option<(String, String)> = None;
        // One answer per question, in the order they come (Change's and Set Complete's included).
        let mut i = 0;
        for kv in parts.get(1).unwrap_or(&"").split(';').filter(|x| !x.is_empty()) {
            let (k, val) = kv.split_once('=').unwrap();
            let val = val.replace("\\n", "\r\n");
            match k {
                "code" => {
                    let n = s.db.select::<cd_model::ProcedureCode>("WHERE ProcCode = ?", (val.clone(),)).unwrap()[0].code_num;
                    match s.proc_edit_change_code_with(&mut v, &mut f, n, false) {
                        Ok(Some(q)) => {
                            let y = answers.get(i).copied().unwrap_or(false);
                            i += 1;
                            println!("ask overpaid -> {y}: {q}");
                            if y {
                                if let Err(e) = s.proc_edit_change_code_with(&mut v, &mut f, n, true) {
                                    stop = Some(e.0);
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(e) => stop = Some(e.0),
                    }
                }
                "date" => f.date = val,
                "fee" => f.fee = val,
                "discount" => f.discount = val,
                "tooth" => f.tooth = val,
                "surf" => f.surf = val,
                "area" => f.area = val,
                "prov" => f.prov_num = val.parse().unwrap(),
                "dx" => f.dx = val.parse().unwrap(),
                "prio" => f.priority = val.parse().unwrap(),
                "place" => f.place = val.parse().unwrap(),
                "claimnote" => f.claim_note = val,
                "note" => f.note = val,
                // Another workstation saves a note for this procedure while the window is open.
                "racenote" => {
                    let (text, user) = val.split_once('~').unwrap();
                    s.db.execute(
                        "INSERT INTO procnote (PatNum,ProcNum,EntryDateTime,UserNum,Note,SigIsTopaz,Signature) VALUES (?,?,NOW(),?,?,0,'')",
                        (v.proc.pat_num, v.proc.proc_num, user.parse::<i64>().unwrap(), text.to_string()),
                    )
                    .unwrap();
                }
                "delete" => delete = true,
                "status" => {
                    let st = match val.as_str() {
                        "TP" => ProcStat::TP,
                        "C" => ProcStat::C,
                        "EC" => ProcStat::EC,
                        "EO" => ProcStat::EO,
                        "R" => ProcStat::R,
                        _ => ProcStat::Cn,
                    };
                    stop = s.proc_edit_status(&mut v, &mut f, st).unwrap();
                }
                "complete" => {
                    stop = s.proc_edit_set_complete(&mut v, &mut f).unwrap();
                    if stop.as_deref() == Some(cd_core::proc_edit::APT_DELETED) {
                        let y = answers.get(i).copied().unwrap_or(false);
                        i += 1;
                        println!("ask apt deleted -> {y}");
                        stop = if y {
                            v.apt_deleted_ok = true;
                            s.proc_edit_set_complete(&mut v, &mut f).unwrap()
                        } else {
                            Some("cancelled".into())
                        };
                    }
                    from_complete = true;
                }
                "range" => f.range = val.split('/').map(String::from).collect(),
                // The Medical tab (shown with ShowFeatureMedicalInsurance).
                "medcode" | "icd10" | "dx1" | "dx2" | "dx3" | "dx4" | "princ" | "mod1" | "mod2" | "qty" | "qtytype" | "rev" | "drugunit" | "drugqty" => {
                    let m = f.med.as_mut().expect("the Medical tab is not shown");
                    match k {
                        "medcode" => m.medical_code = val,
                        "icd10" => m.icd10 = val == "1",
                        "dx1" => m.diag[0] = val,
                        "dx2" => m.diag[1] = val,
                        "dx3" => m.diag[2] = val,
                        "dx4" => m.diag[3] = val,
                        "princ" => m.princ_diag = val == "1",
                        "mod1" => m.code_mod[0] = val,
                        "mod2" => m.code_mod[1] = val,
                        "qty" => m.unit_qty = val,
                        "qtytype" => m.unit_type = val.parse().unwrap(),
                        "rev" => m.rev_code = val,
                        "drugunit" => m.drug_unit = val.parse().unwrap(),
                        _ => m.drug_qty = val,
                    }
                }
                "tstart" => f.time_start = val.replace('_', " "),
                "tend" => f.time_end = val.replace('_', " "),
                "ordprov" | "ordref" | "emerg" => {
                    let m = f.med.as_mut().expect("the Medical tab is not shown");
                    match k {
                        "ordprov" => {
                            m.prov_order = val.parse().unwrap();
                            m.referral_order = 0;
                        }
                        "ordref" => {
                            m.referral_order = val.parse().unwrap();
                            m.prov_order = 0;
                        }
                        _ => m.emergency = val == "1",
                    }
                }
                "lock" => lock = true,
                "nobill" => {
                    if let Err(e) = s.proc_edit_no_bill_ins(&mut v, val == "1") {
                        stop = Some(e.0);
                    }
                }
                "invalidate" | "append" => locked_action = Some((k.to_string(), val.clone())),
                "anyway" => {
                    if let Err(e) = s.proc_edit_anyway(&mut v) {
                        stop = Some(e.0);
                    }
                }
                _ => panic!("key {k}"),
            }
        }
        if let Some(m) = stop {
            println!("stopped {num}: {m}");
            continue;
        }
        if let Some((k, val)) = locked_action {
            let r = if k == "invalidate" { s.proc_edit_invalidate(&v) } else { s.proc_edit_append(&v, &val) };
            match r {
                Ok(()) => println!("{} {num}", if k == "invalidate" { "invalidated" } else { "appended" }),
                Err(e) => println!("refused {num}: {}", e.0),
            }
            continue;
        }
        if lock {
            v.proc.is_locked = true;
        }
        if delete {
            match s.proc_edit_delete(&v) {
                Ok(()) => println!("deleted {num}"),
                Err(e) => println!("refused {num}: {}", e.0),
            }
            continue;
        }
        let mut answered = vec![];
        loop {
            match s.proc_edit_save(&mut v, &mut f, &answered, from_complete) {
                Ok(ProcSave::Done) => {
                    println!("saved {num}");
                    break;
                }
                Ok(ProcSave::Ask(q)) => {
                    let y = answers.get(i).copied().unwrap_or(false);
                    i += 1;
                    println!("ask {:?} -> {y}", q);
                    // No to the auto code question goes on saving with the code as it is.
                    if q == cd_core::proc_edit::ProcQuestion::AutoCode {
                        answered.push(if y { q } else { cd_core::proc_edit::ProcQuestion::AutoCodeNo });
                        continue;
                    }
                    // As does No to the fee question (TryValidateProcFee), keeping the fee.
                    if matches!(q, cd_core::proc_edit::ProcQuestion::FeePatPortion | cd_core::proc_edit::ProcQuestion::FeeAmount) {
                        answered.push(if y { q } else { cd_core::proc_edit::ProcQuestion::FeeNo });
                        continue;
                    }
                    if !y {
                        break;
                    }
                    answered.push(q);
                }
                Err(e) => {
                    println!("refused {num}: {}", e.0);
                    break;
                }
            }
        }
    }
}
