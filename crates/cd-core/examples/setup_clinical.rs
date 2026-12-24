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
    if args[0] == "c2" {
        clinical2(&mut s, &args[1..]);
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

fn print_tree(nodes: &[cd_core::setup_clinical::NoteNode], depth: usize) {
    use cd_core::setup_clinical::NoteNode;
    for n in nodes {
        match n {
            NoteNode::Cat(d, kids) => {
                println!("{}[{}]", "  ".repeat(depth + 1), d.item_name);
                print_tree(kids, depth + 1);
            }
            NoteNode::Note(a) => println!("{}{}", "  ".repeat(depth + 1), a.auto_note_name),
        }
    }
}

fn find_key(nodes: &[cd_core::setup_clinical::NoteNode], name: &str) -> Option<cd_core::setup_clinical::NoteKey> {
    use cd_core::setup_clinical::{NoteKey, NoteNode};
    for n in nodes {
        match n {
            NoteNode::Cat(d, kids) => {
                if format!("Cat:{}", d.item_name) == name {
                    return Some(NoteKey::Cat(d.def_num));
                }
                if let Some(k) = find_key(kids, name) {
                    return Some(k);
                }
            }
            NoteNode::Note(a) => {
                if format!("Note:{}", a.auto_note_name) == name {
                    return Some(NoteKey::Note(a.auto_note_num));
                }
            }
        }
    }
    None
}

/// `c2 step...`: Auto Codes (acgrid, acopen|desc ("" new), acitems, itemadd|code|conds, itemedit|row|code|conds,
/// itemdel|row, acsave|desc|Y/N hidden|Y/N less, accancel, acdel|desc), Procedure Buttons (pbopen, pbcat|i, pbmove|row|U/D,
/// pbsave|row (-1 new)|desc|cat|Y/N multi|codes|autos, pbdel|row, pbclose) and Auto Notes (anopen, antree,
/// anmove|Cat:x or Note:x|dest ("" root), ansave|name ("" new)|newname|text|Cat:x, andel|name, ctlsave|descript ("" new)|
/// newdescript|label|type|options, ctldel|descript, anclose|cat names expanded).
fn clinical2(s: &mut cd_core::Session, steps: &[String]) {
    use cd_core::setup_clinical::*;
    let mut ac: Option<AutoCodeEdit> = None;
    let mut pb: Option<ProcButtonsWin> = None;
    let mut an: Option<AutoNotesWin> = None;
    let code_num = |s: &mut cd_core::Session, c: &str| s.db.rows("SELECT CodeNum FROM procedurecode WHERE ProcCode = ?", (c,)).unwrap().first().map_or(0, |r| r[0].as_i64());
    let conds = |t: &str| {
        let mut v = vec![false; AUTO_CONDITIONS.len()];
        for x in t.split(',').filter(|x| !x.is_empty()) {
            v[x.parse::<usize>().unwrap()] = true;
        }
        v
    };
    for a in steps {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "acgrid" => {
                println!("AUTOCODES");
                for r in s.autocodes_open().unwrap().rows() {
                    println!("  {r}");
                }
            }
            "acopen" => {
                let num = if f[1].is_empty() { None } else { s.autocodes_open().unwrap().codes.iter().find(|c| c.description == f[1]).map(|c| c.auto_code_num) };
                ac = Some(s.autocode_open(num).unwrap());
            }
            "acitems" => {
                println!("ITEMS");
                for r in s.autocode_rows(ac.as_ref().unwrap()).unwrap() {
                    println!("  {}", r.join(" | "));
                }
            }
            "itemadd" | "itemedit" => {
                let e = ac.as_mut().unwrap();
                let (row, code, cs) = if f[0] == "itemadd" { (None, f[1], f[2]) } else { (Some(f[1].parse::<usize>().unwrap()), f[2], f[3]) };
                let mut it = s.autoitem_open(e, row).unwrap();
                if !code.is_empty() {
                    let n = code_num(s, code);
                    if let Err(x) = s.autoitem_change(&mut it, Some(n)) {
                        msg(x);
                    }
                }
                it.conds = conds(cs);
                if let Err(x) = s.autoitem_save(e, &mut it) {
                    msg(x);
                }
            }
            "itemdel" => {
                let e = ac.as_mut().unwrap();
                if let Err(x) = s.autocode_item_delete(e, f[1].parse().ok()) {
                    msg(x);
                }
            }
            "acsave" => {
                let e = ac.as_mut().unwrap();
                e.description = f[1].into();
                e.hidden = f[2] == "Y";
                e.less_intrusive = f[3] == "Y";
                match s.autocode_save(e) {
                    Err(x) => msg(x),
                    Ok(()) => match s.autocode_closing(e, true) {
                        Err(x) => msg(x),
                        Ok(()) => ac = None,
                    },
                }
            }
            "accancel" => match s.autocode_closing(ac.as_mut().unwrap(), false) {
                Err(x) => msg(x),
                Ok(()) => ac = None,
            },
            "acdel" => {
                let num = s.autocodes_open().unwrap().codes.iter().find(|c| c.description == f[1]).unwrap().auto_code_num;
                if let Err(x) = s.autocode_delete_num(num) {
                    msg(x);
                }
            }
            "pbopen" => {
                let w = s.procbuttons_open().unwrap();
                println!("CATS {}", w.categories.join(", "));
                pb = Some(w);
            }
            "pbcat" => {
                let w = pb.as_mut().unwrap();
                s.procbuttons_select_cat(w, f[1].parse().unwrap()).unwrap();
                println!("BUTTONS");
                for b in &w.buttons {
                    println!("  {} {}", b.item_order, b.description);
                }
            }
            "pbmove" => {
                let w = pb.as_mut().unwrap();
                let sel = s.procbuttons_move(w, f[1].parse().ok(), f[2] == "U").unwrap();
                println!("SEL {sel:?}");
            }
            "pbsave" => {
                let w = pb.as_mut().unwrap();
                let row: i64 = f[1].parse().unwrap();
                let mut e = s.procbutton_open(w, if row < 0 { None } else { Some(row as usize) }).unwrap();
                println!("EDIT {} | {} | {} | {}", e.description, e.cat_index, e.codes.join(","), e.auto_codes.iter().zip(&e.auto_sel).filter(|x| *x.1).map(|x| x.0.description.clone()).collect::<Vec<_>>().join(","));
                e.description = f[2].into();
                e.cat_index = f[3].parse().unwrap();
                e.multi_visit = f[4] == "Y";
                e.codes = f[5].split(',').filter(|x| !x.is_empty()).map(String::from).collect();
                let autos: Vec<&str> = f[6].split(',').filter(|x| !x.is_empty()).collect();
                e.auto_sel = e.auto_codes.iter().map(|a| autos.contains(&a.description.as_str())).collect();
                if let Err(x) = s.procbutton_save(w, &mut e) {
                    msg(x);
                }
            }
            "pbdel" => {
                let w = pb.as_mut().unwrap();
                if let Err(x) = s.procbuttons_delete(w, f[1].parse().ok()) {
                    msg(x);
                }
            }
            "pbclose" => s.procbuttons_close(pb.as_ref().unwrap()).unwrap(),
            "anopen" => an = Some(s.autonotes_open().unwrap()),
            "antree" => {
                let w = an.as_mut().unwrap();
                s.autonotes_fill(w).unwrap();
                println!("TREE");
                print_tree(&w.tree, 0);
            }
            "anmove" => {
                let w = an.as_mut().unwrap();
                let src = find_key(&w.tree, f[1]).unwrap();
                let dest = if f[2].is_empty() { None } else { find_key(&w.tree, f[2]) };
                match s.autonotes_drop_question(w, src, dest) {
                    Err(x) => msg(x),
                    Ok(None) => println!("NOMOVE"),
                    Ok(Some(q)) => {
                        println!("ASK {q}");
                        s.autonotes_drop(w, src, dest).unwrap();
                    }
                }
            }
            "ansave" => {
                let w = an.as_mut().unwrap();
                let key = if f[1].is_empty() { None } else { find_key(&w.tree, &format!("Note:{}", f[1])) };
                let cat = match find_key(&w.tree, f[4]) {
                    Some(NoteKey::Cat(c)) => c,
                    _ => 0,
                };
                let mut e = s.autonote_open(w, key, cat).unwrap();
                println!("PROMPTS {}", e.prompts.iter().map(|p| p.descript.clone()).collect::<Vec<_>>().join(","));
                e.name = f[2].into();
                e.text = f[3].replace('~', "\r\n");
                s.autonote_save(&mut e).unwrap();
            }
            "andel" => {
                let w = an.as_mut().unwrap();
                let key = find_key(&w.tree, &format!("Note:{}", f[1]));
                let e = s.autonote_open(w, key, 0).unwrap();
                println!("ASK {}", s.autonote_delete_question(&e).unwrap());
                s.autonote_delete(&e).unwrap();
            }
            "ctlsave" | "ctldel" => {
                let w = an.as_ref().unwrap();
                let e = s.autonote_open(w, None, 0).unwrap();
                let row = if f[1].is_empty() { None } else { e.prompts.iter().position(|p| p.descript == f[1]) };
                let mut c = s.autonote_control_open(&e, row);
                if f[0] == "ctldel" {
                    s.autonote_control_delete(&c).unwrap();
                    continue;
                }
                c.descript = f[2].into();
                c.label = f[3].into();
                c.type_index = AUTO_NOTE_CONTROL_TYPES.iter().position(|t| *t == f[4]);
                c.options = f[5].replace('~', "\r\n");
                if let Err(x) = s.autonote_control_save(&mut c) {
                    msg(x);
                }
            }
            "anclose" => {
                let w = an.as_mut().unwrap();
                let names: Vec<&str> = f[1].split(',').filter(|x| !x.is_empty()).collect();
                w.expanded = names.iter().filter_map(|n| match find_key(&w.tree, &format!("Cat:{n}")) {
                    Some(NoteKey::Cat(c)) => Some(c),
                    _ => None,
                }).collect();
                s.autonotes_close(w).unwrap();
            }
            x => panic!("{x}"),
        }
    }
}
