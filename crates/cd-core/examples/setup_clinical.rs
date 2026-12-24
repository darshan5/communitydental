//! Clinical setup on cdtest, as the reference program SetupClinRef: `qp step...` with the steps grid, selcat|i,
//! selnote|i, upcat, downcat, upnote, downnote, delcat, addcat|desc|types, editcat|desc|types, addnote|abbr|note,
//! editnote|abbr|note, delnote, alpha|A/N, save, cancel.
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::{QuickPasteCat, QuickPasteNote};

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "ml" {
        lists(&mut s, &args[1..]);
        return;
    }
    if args[0] != "qp" {
        return;
    }
    let mut v = s.quick_paste_open().unwrap();
    for a in &args[1..] {
        let f: Vec<&str> = a.split('|').collect();
        let types = |t: &str| t.split(',').filter(|x| !x.is_empty()).map(|x| x.parse::<i32>().unwrap()).collect::<Vec<_>>();
        match f[0] {
            "grid" => {
                println!("CATS sel={}", v.cat_index.map_or(-1, |i| i as i64));
                for c in &v.cats {
                    println!("  {} [{}]", c.description, c.default_for_types);
                }
                println!("NOTES sel={}", v.note_sel.map_or(-1, |i| i as i64));
                for r in v.rows() {
                    println!("  {}", r.join(" | "));
                }
            }
            "selcat" => v.select_cat(f[1].parse().unwrap()),
            "selnote" => v.note_sel = Some(f[1].parse().unwrap()),
            "upcat" => v.move_cat(false).unwrap(),
            "downcat" => v.move_cat(true).unwrap(),
            "upnote" => v.move_note(false).unwrap(),
            "downnote" => v.move_note(true).unwrap(),
            "delcat" => v.delete_cat(),
            "addcat" => s.quick_paste_cat_save(&mut v, QuickPasteCat::default(), f[1], &types(f[2])).unwrap(),
            "editcat" => {
                let c = v.cats[v.cat_index.unwrap()].clone();
                s.quick_paste_cat_save(&mut v, c, f[1], &types(f[2])).unwrap();
            }
            "addnote" => {
                let n = QuickPasteNote { quick_paste_cat_num: v.cats[v.cat_index.unwrap()].quick_paste_cat_num, abbreviation: f[1].into(), note: f[2].replace('~', "\r\n"), ..Default::default() };
                v.add_note(n);
            }
            "editnote" | "delnote" => {
                let row = v.note_sel.unwrap();
                let i = v.row_notes()[row];
                if f[0] == "delnote" {
                    v.set_note(row, None);
                } else {
                    let mut n = v.notes[i].clone();
                    n.abbreviation = f[1].into();
                    n.note = f[2].replace('~', "\r\n");
                    v.set_note(row, Some(n));
                }
            }
            "alpha" => v.alphabetize(f[1] == "A"),
            "save" => {
                s.quick_paste_save(&mut v).unwrap();
                s.quick_paste_close(&mut v).unwrap();
            }
            "cancel" => s.quick_paste_close(&mut v).unwrap(),
            x => panic!("{x}"),
        }
    }
}

fn msg(e: impl std::fmt::Display) {
    println!("MSG {}", e.to_string().replace("\r\n", "~").replace('\r', "~"));
}

/// `ml step...`: the Lists windows (medgrid|search, medadd|generic|name|notes, medsave|num|notes, meddel|num, algrid|Y/N,
/// alsave|num|desc|hidden|snomed|unii|med, aldel|num, alcomb|keep|other, labgrid, labsave|num|desc|phone|hidden|d,p,a;..,
/// labturns|num, labdel|num, empgrid, empsave|num|name, empdel|num, empcomb|a,b,..).
fn lists(s: &mut cd_core::Session, steps: &[String]) {
    use cd_model::*;
    for a in steps {
        let f: Vec<&str> = a.split('|').collect();
        let n = |i: usize| f[i].parse::<i64>().unwrap();
        match f[0] {
            "medgrid" => {
                println!("MEDS");
                for (_, c, bold) in s.medications_rows(f[1]).unwrap() {
                    let mut c = c;
                    if bold {
                        c[3] += "*";
                    }
                    println!("  {}", c.join(" | "));
                }
            }
            "medadd" => {
                let g = n(1);
                match s.medication_add(if g == 0 { None } else { Some(g) }) {
                    Err(e) => msg(e),
                    Ok(mut e) => {
                        e.name = f[2].into();
                        e.notes = f[3].into();
                        if let Err(x) = s.medication_save(&mut e) {
                            msg(x);
                            s.medication_cancel(&e).unwrap();
                        }
                    }
                }
            }
            "medsave" => {
                let mut e = s.medication_open(n(1)).unwrap();
                e.notes = f[2].into();
                if let Err(x) = s.medication_save(&mut e) {
                    msg(x);
                }
            }
            "meddel" => {
                let e = s.medication_open(n(1)).unwrap();
                if let Err(x) = s.medication_delete(&e) {
                    msg(x);
                }
            }
            "algrid" => {
                println!("ALLERGIES");
                for d in s.allergy_defs(f[1] == "Y").unwrap() {
                    println!("  {} | {}", d.description, if d.is_hidden { "X" } else { "" });
                }
            }
            "alsave" => {
                let mut d = if n(1) == 0 { s.allergy_def_new().unwrap() } else { s.allergy_defs(true).unwrap().into_iter().find(|d| d.allergy_def_num == n(1)).unwrap() };
                d.medication_num = n(6);
                d.is_hidden = f[3] == "Y";
                d.snomed_type = SnomedAllergy(f[4].parse().unwrap());
                let has_med = !s.medication_description(d.medication_num).unwrap().is_empty();
                if let Err(x) = s.allergy_def_save(&mut d, f[2], f[5], has_med) {
                    msg(x);
                }
            }
            "aldel" => match s.allergy_def_delete_check(n(1)) {
                Err(x) => msg(x),
                Ok(()) => s.allergy_def_delete(n(1)).unwrap(),
            },
            "alcomb" => {
                let all = s.allergy_defs(true).unwrap();
                let k = all.iter().find(|d| d.allergy_def_num == n(1)).unwrap().clone();
                let c = all.iter().find(|d| d.allergy_def_num == n(2)).unwrap().clone();
                s.allergy_defs_combine(&k, &c).unwrap();
            }
            "labgrid" => {
                println!("LABS");
                for l in s.laboratories().unwrap() {
                    println!("  {} | {} | {} | {}", l.description, l.phone, if l.is_hidden { "X" } else { "" }, l.notes);
                }
            }
            "labsave" => {
                let mut l = if n(1) == 0 { Laboratory::default() } else { s.laboratories().unwrap().into_iter().find(|l| l.laboratory_num == n(1)).unwrap() };
                l.description = f[2].into();
                l.phone = f[3].into();
                l.is_hidden = f[4] == "Y";
                l.slip = 0;
                let mut t: Vec<LabTurnaround> = f[5]
                    .split(';')
                    .filter(|x| !x.is_empty())
                    .map(|x| {
                        let p: Vec<&str> = x.split(',').collect();
                        LabTurnaround { description: p[0].into(), days_published: p[1].parse().unwrap(), days_actual: p[2].parse().unwrap(), ..Default::default() }
                    })
                    .collect();
                if let Err(x) = s.laboratory_save(&mut l, &mut t) {
                    msg(x);
                }
            }
            "labturns" => {
                for t in s.lab_turnarounds(n(1)).unwrap() {
                    println!("  {} | {} | {}", t.description, if t.days_published == 0 { String::new() } else { t.days_published.to_string() }, t.days_actual);
                }
            }
            "labdel" => {
                if let Err(x) = s.laboratory_delete(n(1)) {
                    msg(x);
                }
            }
            "empgrid" => {
                println!("EMPLOYERS");
                for e in s.employers().unwrap() {
                    println!("  {}", e.emp_name);
                }
            }
            "empsave" => {
                let mut e = if n(1) == 0 { Employer::default() } else { s.employers().unwrap().into_iter().find(|e| e.employer_num == n(1)).unwrap() };
                if let Err(x) = s.employer_save(&mut e, f[2]) {
                    msg(x);
                }
            }
            "empdel" => {
                let e = s.employers().unwrap().into_iter().find(|e| e.employer_num == n(1)).unwrap();
                match s.employer_delete_check(&e) {
                    Err(x) => msg(x),
                    Ok(()) => s.employer_delete(&e).unwrap(),
                }
            }
            "empcomb" => {
                let nums: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
                s.employers_combine(&nums).unwrap();
            }
            _ => println!("? {a}"),
        }
    }
}
