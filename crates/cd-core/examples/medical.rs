//! The medical window's rules, printed as MedicalRef.exe (D:\Code\test\opendental\scripts\oracle) prints 24.3's, for
//! comparison on cdtest. Modes:
//!   open <pat> [disc=1] [inprob=1] [inalg=1] [tab=name]   the window: fields and the four grids
//!   save <pat> [premed=0|1] [urg=..] [med=..] [comp=..] [svc=..] [yes=1] [no=1]   the window, changes, Save
//!   medwin <medPatNum>|new:<pat>:<medNum>                 the medication window's fields
//!   medsave <medPatNum>|new:<pat>:<medNum> [prov=i] [note=..] [start=..] [stop=..]   its Save, then the grid
//!   medrm <medPatNum>                                     Remove, then the grid
//!   pick <pat>                                            the problem picker (after FixItemOrders)
//!   probadd <pat> <defNum,...>                            OK in the picker, then the grid
//!   probwin <diseaseNum>                                  the problem window's fields
//!   probsave <diseaseNum> [status=i] [note=..] [start=..] [stop=..] [type=i] [func=i]   Save, then the grid
//!   probdel <diseaseNum>                                  Delete, then the grid
//!   algwin <allergyNum>|new:<pat>                         the allergy window's fields
//!   algsave <allergyNum>|new:<pat> [def=i] [reaction=..] [date=..] [active=0|1]   Save, then the grid
//!   algdel <allergyNum>                                   Delete, then the grid
use cd_core::grid::Grid;
use cd_core::medical::Medical;
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;
use std::collections::HashMap;

fn esc(s: &str) -> String {
    s.replace('\r', "\\r").replace('\n', "\\n")
}

fn grid(name: &str, g: &Grid) {
    println!("G|{name}|{}", g.columns.iter().map(|c| format!("{}:{}", c.heading, c.width)).collect::<Vec<_>>().join("\t"));
    for r in &g.rows {
        let back = r.back_color.map(|c| format!("#{c:06x}")).unwrap_or("-".into());
        println!("R|{back}|{}", r.cells.iter().map(|c| esc(&c.text)).collect::<Vec<_>>().join("\t"));
    }
}

fn keys(args: &[String]) -> HashMap<String, String> {
    args.iter().map(|a| match a.split_once('=') { Some((k, v)) => (k.to_string(), v.to_string()), None => (a.clone(), String::new()) }).collect()
}

fn err(e: cd_core::Error) {
    println!("ERR|{}", esc(&e.0));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s: Session = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let k = keys(&args[2.min(args.len())..]);
    let num = |x: &str| x.parse::<i64>().unwrap_or(0);
    match args[0].as_str() {
        "open" | "save" => {
            let mut m = s.medical_open(num(&args[1]), k.get("tab").map(|x| x.as_str()).unwrap_or("")).unwrap();
            if k.contains_key("disc") {
                m.show_discontinued = true;
                s.medical_fill_meds(&mut m).unwrap();
            }
            if k.contains_key("inprob") {
                m.show_inactive_problems = true;
                s.medical_fill_problems(&mut m).unwrap();
            }
            if k.contains_key("inalg") {
                m.show_inactive_allergies = true;
                s.medical_fill_allergies(&mut m).unwrap();
            }
            if args[0] == "open" {
                fields(&m);
                grid("meds", &m.meds_grid);
                grid("problems", &m.problems_grid);
                grid("allergies", &m.allergies_grid);
                grid("vitals", &m.vitals_grid);
                return;
            }
            if let Some(v) = k.get("premed") {
                m.premed = v == "1";
            }
            if let Some(v) = k.get("urg") {
                m.med_urg_note = v.clone();
            }
            if let Some(v) = k.get("med") {
                m.medical = v.clone();
            }
            if let Some(v) = k.get("comp") {
                m.medical_comp = v.clone();
            }
            if let Some(v) = k.get("svc") {
                m.service = v.clone();
            }
            if k.contains_key("yes") {
                m.docs_yes = true;
                m.docs_no = false;
            }
            if let Err(e) = s.medical_save(&mut m) {
                err(e);
            }
        }
        "medwin" | "medsave" => {
            let e = if let Some(rest) = args[1].strip_prefix("new:") {
                let (p, med) = rest.split_once(':').unwrap();
                s.medpat_new(num(p), num(med))
            } else {
                let mp = s.db.select_one::<MedicationPat>(num(&args[1])).unwrap().unwrap();
                s.medpat_open(&mp)
            };
            let mut e = match e {
                Ok(e) => e,
                Err(x) => return err(x),
            };
            if args[0] == "medwin" {
                println!("F|name={}|generic={}|gnotes={}|hasmed={}|rxnorm={}|label={}|prov={}|provon={}|note={}|start={}|stop={}|edit={}", esc(&e.med_name), esc(&e.generic_name), esc(&e.generic_notes), e.has_medication, esc(&e.rx_norm), e.pat_note_label, e.prov_index as i64, e.prov_enabled, esc(&e.pat_note), e.date_start, e.date_stop, e.can_edit);
                for p in &e.providers {
                    println!("P|{}", p.1);
                }
                return;
            }
            if let Some(v) = k.get("prov") {
                e.prov_index = v.parse().unwrap();
            }
            if let Some(v) = k.get("note") {
                e.pat_note = v.clone();
            }
            if let Some(v) = k.get("start") {
                e.date_start = v.clone();
            }
            if let Some(v) = k.get("stop") {
                e.date_stop = v.clone();
            }
            if let Err(x) = s.medpat_save(&mut e) {
                return err(x);
            }
            meds_after(&mut s, e.med_pat.pat_num);
        }
        "vital" => {
            // The vital sign window, as MedicalRef's vital mode.
            let mut e = if let Some(p) = args[1].strip_prefix("new:") { s.vital_new(num(p)).unwrap() } else { s.vital_open(num(&args[1])).unwrap().unwrap() };
            if let Some(v) = k.get("date") {
                e.date = v.clone();
                s.vital_date_left(&mut e);
            }
            if let Some(v) = k.get("height") {
                e.height = v.clone();
                s.vital_calc(&mut e);
            }
            if let Some(v) = k.get("weight") {
                e.weight = v.clone();
                s.vital_calc(&mut e);
            }
            if let Some(v) = k.get("bps") {
                e.bp_sys = v.clone();
            }
            if let Some(v) = k.get("bpd") {
                e.bp_dia = v.clone();
            }
            if let Some(v) = k.get("pulse") {
                e.pulse = v.clone();
            }
            if let Some(v) = k.get("hsel") {
                e.height_sel = v.parse().unwrap();
            }
            if let Some(v) = k.get("wsel") {
                e.weight_sel = v.parse().unwrap();
            }
            let bps = s.vital_bp_code(&e.bp_sys, "8480-6");
            let bpd = s.vital_bp_code(&e.bp_dia, "8462-4");
            println!(
                "F|bmi={}|label={}|pct={}|bmicode={}|pctcode={}|bpscode={}|bpdcode={}|hsel={}|wsel={}",
                e.bmi_text, e.weight_label, e.percentile_text, e.bmi_exam_code_text, e.percentile_code_text, bps, bpd, e.height_sel, e.weight_sel
            );
            if k.contains_key("delete") {
                if e.is_new {
                    println!("CLOSED");
                } else {
                    s.vital_delete(&e).unwrap();
                    println!("DELETED");
                }
                return;
            }
            if !k.contains_key("save") {
                return;
            }
            if let Err(x) = s.vital_save(&mut e) {
                println!("ERR|{}", x.0);
                return;
            }
            let w = s.db.select_one::<cd_model::Vitalsign>(e.v.vitalsign_num).unwrap().unwrap();
            println!(
                "V|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                w.pat_num,
                w.date_taken.format("%Y-%m-%d"),
                w.height,
                w.weight,
                w.bp_systolic,
                w.bp_diastolic,
                w.pulse,
                w.bmi_percentile,
                w.bmi_exam_code,
                w.height_exam_code,
                w.weight_exam_code,
                w.weight_code,
                w.preg_disease_num,
                w.ehr_not_performed_num
            );
        }
        "medrm" => {
            let mp = s.db.select_one::<MedicationPat>(num(&args[1])).unwrap().unwrap();
            let e = s.medpat_open(&mp).unwrap();
            s.medpat_remove(&e).unwrap();
            meds_after(&mut s, mp.pat_num);
        }
        "pick" => {
            let m = window(&mut s, num(&args[1]));
            match s.disease_pick_open(&m) {
                Ok(p) => grid("pick", &p.grid),
                Err(e) => err(e),
            }
        }
        "probadd" => {
            let mut m = window(&mut s, num(&args[1]));
            if let Err(e) = s.disease_pick_open(&m) {
                return err(e);
            }
            let defs: Vec<i64> = args[2].split(',').map(num).collect();
            match s.problems_add(&mut m, &defs) {
                Ok(()) => grid("problems", &m.problems_grid),
                Err(e) => err(e),
            }
        }
        "probwin" | "probsave" | "probdel" => {
            let d = s.db.select_one::<Disease>(num(&args[1])).unwrap().unwrap();
            let mut e = match s.disease_open(&d) {
                Ok(e) => e,
                Err(x) => return err(x),
            };
            match args[0].as_str() {
                "probwin" => {
                    println!("F|problem={}|snomed={}|icd9={}|icd10={}|status={}|note={}|start={}|stop={}|type={}|func={}|edit={}", esc(&e.problem), esc(&e.snomed), esc(&e.icd9), esc(&e.icd10), e.status, esc(&e.note), e.date_start, e.date_stop, e.snomed_type, e.functional, e.can_edit);
                    return;
                }
                "probdel" => {
                    if let Err(x) = s.disease_delete_check(&e) {
                        return err(x);
                    }
                    s.disease_delete(&e).unwrap();
                }
                _ => {
                    if let Some(v) = k.get("status") {
                        e.status = v.parse().unwrap();
                    }
                    if let Some(v) = k.get("note") {
                        e.note = v.clone();
                    }
                    if let Some(v) = k.get("start") {
                        e.date_start = v.clone();
                    }
                    if let Some(v) = k.get("stop") {
                        e.date_stop = v.clone();
                    }
                    if let Some(v) = k.get("type") {
                        e.snomed_type = v.parse().unwrap();
                    }
                    if let Some(v) = k.get("func") {
                        e.functional = v.parse().unwrap();
                    }
                    if let Err(x) = s.disease_save(&mut e) {
                        return err(x);
                    }
                }
            }
            let mut m = window(&mut s, d.pat_num);
            m.show_inactive_problems = true;
            s.medical_fill_problems(&mut m).unwrap();
            grid("problems", &m.problems_grid);
        }
        "algwin" | "algsave" | "algdel" => {
            let e = if let Some(p) = args[1].strip_prefix("new:") {
                s.allergy_new(num(p))
            } else {
                let a = s.db.select_one::<Allergy>(num(&args[1])).unwrap().unwrap();
                s.allergy_open(&a)
            };
            let mut e = match e {
                Ok(e) => e,
                Err(x) => return err(x),
            };
            match args[0].as_str() {
                "algwin" => {
                    println!("F|def={}|reaction={}|date={}|active={}|snomed={}|edit={}", e.def_index, esc(&e.reaction), e.date, e.active, e.snomed_reaction.as_ref().map(|x| x.1.clone()).unwrap_or_default(), e.can_edit);
                    for d in &e.defs {
                        println!("D|{}", d.description);
                    }
                    return;
                }
                "algdel" => s.allergy_delete(&e).unwrap(),
                _ => {
                    if let Some(v) = k.get("def") {
                        e.def_index = v.parse().unwrap();
                    }
                    if let Some(v) = k.get("reaction") {
                        e.reaction = v.clone();
                    }
                    if let Some(v) = k.get("date") {
                        e.date = v.clone();
                    }
                    if let Some(v) = k.get("active") {
                        e.active = v == "1";
                    }
                    if let Err(x) = s.allergy_save(&mut e) {
                        return err(x);
                    }
                }
            }
            let mut m = window(&mut s, e.allergy.pat_num);
            m.show_inactive_allergies = true;
            s.medical_fill_allergies(&mut m).unwrap();
            grid("allergies", &m.allergies_grid);
        }
        other => panic!("unknown mode {other}"),
    }
}

/// The window's state without its "viewed" log entry, for the sub-window modes.
fn window(s: &mut Session, pat: i64) -> Medical {
    s.medical_load(pat, "").unwrap()
}

fn meds_after(s: &mut Session, pat: i64) {
    let mut m = window(s, pat);
    m.show_discontinued = true;
    s.medical_fill_meds(&mut m).unwrap();
    grid("meds", &m.meds_grid);
}

fn fields(m: &Medical) {
    println!(
        "F|premed={}|urg={}|med={}|comp={}|svc={}|yes={}|no={}|tab={}",
        m.premed,
        esc(&m.med_urg_note),
        esc(&m.medical),
        esc(&m.medical_comp),
        esc(&m.service),
        m.docs_yes,
        m.docs_no,
        cd_core::medical::TABS[m.tab].0
    );
}
