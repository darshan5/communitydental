//! The note boxes' tools (Insert Date, inline quick paste, the right-click menu), the patient field windows and the
//! Misc Tools windows built in note_tools, on cdtest with fixtures of our own (patient 9696, Zzntk definitions).
//! Everything the test adds is removed afterwards, also when it fails part way.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9696;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-note-tools");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    h
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}
fn press(h: &mut Ui, label: &str) {
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

#[test]
fn note_box_tools() {
    // A Commlog-type note box: "?zzk" typed alone becomes its quick paste note; "x?zzk" is left; the right-click
    // menu's Insert Date puts today's short date at the cursor.
    super::super::spell::speller_for_test(cd_core::spell::Speller::new(false, vec![]));
    let cat = cd_model::QuickPasteCat { quick_paste_cat_num: 1, description: "C".into(), default_for_types: "3".into(), ..Default::default() };
    let note = cd_model::QuickPasteNote { quick_paste_note_num: 1, quick_paste_cat_num: 1, note: "Hello there".into(), abbreviation: "zzk".into(), ..Default::default() };
    super::super::note_box::set_quick_paste_cache(vec![cat], vec![note]);
    let mut h = Harness::new_ui_state(
        |ui, text: &mut String| {
            let l = ui.label("Note");
            super::super::spell::note_qp(ui, text, super::super::note_box::NoteOpts::qp(3), |t| t.desired_rows(2).desired_width(300.0)).labelled_by(l.id);
        },
        String::new(),
    );
    h.run_steps(2);
    h.get_by_role(Role::MultilineTextInput).click();
    h.run_steps(2);
    h.get_by_role(Role::MultilineTextInput).type_text("x?zzk ?zzk");
    h.run_steps(3);
    assert_eq!(h.state(), "x?zzk Hello there");
    h.get_by_role(Role::MultilineTextInput).click_secondary();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Insert Quick Paste Note").is_some());
    assert!(h.query_by_label_contains("Insert Auto Note").is_none(), "only boxes with auto notes offer it");
    h.query_all_by_label_contains("Insert Date").next().expect("Insert Date").click();
    h.run_steps(3);
    let today = cd_core::format::short_date_raw(chrono::Local::now().date_naive());
    assert_eq!(h.state().as_str(), format!("x?zzk Hello there{today}"));
    assert!(super::super::note_box::has_prompt("a [Prompt:\"Zz 1\"] b"));
    assert!(!super::super::note_box::has_prompt("a [Prompt:\"\"] b"));
}

/// The fixtures: patient 9696, a text and a pick list definition with items; removed by key on drop.
struct Guard {
    defs: Vec<i64>,
    log0: i64,
    docpath: Option<String>,
    atoz: Option<String>,
    dir: std::path::PathBuf,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        let _ = d.execute("DELETE FROM patfield WHERE PatNum = ?", (PAT,));
        for def in &self.defs {
            let _ = d.execute("DELETE FROM patfieldpickitem WHERE PatFieldDefNum = ?", (*def,));
            let _ = d.execute("DELETE FROM patfielddef WHERE PatFieldDefNum = ?", (*def,));
        }
        let _ = d.execute("DELETE FROM patient WHERE PatNum = ?", (PAT,));
        let _ = d.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > ? AND (l.PatNum = ? OR l.LogText = 'Created AtoZ Folder')",
            (self.log0, PAT),
        );
        if let Some(p) = &self.docpath {
            let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'DocPath'", (p.clone(),));
        }
        if let Some(p) = &self.atoz {
            let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'AtoZfolderUsed'", (p.clone(),));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn patient_fields_and_misc_tools() {
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = Db::connect(&settings()).unwrap();
    let log0 = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let pref = |d: &mut Db, n: &str| d.rows(&format!("SELECT ValueString FROM preference WHERE PrefName = '{n}'"), ()).unwrap().first().map(|r| r[0].as_str());
    let docpath = pref(&mut d, "DocPath");
    let atoz = pref(&mut d, "AtoZfolderUsed");
    let dir = std::env::temp_dir().join("cd-test-note-tools-atoz");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut g = Guard { defs: vec![], log0, docpath, atoz, dir: dir.clone() };
    d.execute("DELETE FROM patfield WHERE PatNum = ?", (PAT,)).unwrap();
    d.execute("DELETE FROM patient WHERE PatNum = ?", (PAT,)).unwrap();
    d.execute("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv) VALUES (?,'Zzntk','Bo',?,0,1)", (PAT, PAT)).unwrap();
    let mut def = |d: &mut Db, name: &str, kind: i64| {
        d.execute("INSERT INTO patfielddef (FieldName,FieldType,PickList,ItemOrder,IsHidden) VALUES (?,?,'',95,0)", (name.to_string(), kind)).unwrap();
        let n = d.rows("SELECT MAX(PatFieldDefNum) FROM patfielddef", ()).unwrap()[0][0].as_i64();
        g.defs.push(n);
        n
    };
    let text_def = def(&mut d, "Zzntk Text", 0);
    let pick_def = def(&mut d, "Zzntk Pick", 1);
    for (n, h, o) in [("Red", 0, 1), ("Blue", 0, 0), ("Old", 1, 2)] {
        d.execute("INSERT INTO patfieldpickitem (PatFieldDefNum,Name,Abbreviation,IsHidden,ItemOrder) VALUES (?,?,'',?,?)", (pick_def, n.to_string(), h, o)).unwrap();
    }
    let mut h = started();
    // A text field: new, typed, saved; the row and no log entry (inserts are not logged).
    main(&mut h).note_tools_open_pat_field("PatFieldDef", text_def, PAT, false);
    h.run_steps(3);
    assert!(h.query_by_label("Edit Patient Field").is_some());
    main(&mut h).note_tools.pat_field.as_mut().unwrap().text = "first".into();
    press(&mut h, "Save");
    assert!(main(&mut h).note_tools.pat_field.is_none());
    assert_eq!(one(&mut h, &format!("SELECT FieldValue,SecUserNumEntry FROM patfield WHERE PatNum={PAT} AND FieldName='Zzntk Text'")), "first|1");
    // Edited: the log entry.
    main(&mut h).note_tools_open_pat_field("PatFieldDef", text_def, PAT, false);
    h.run_steps(3);
    main(&mut h).note_tools.pat_field.as_mut().unwrap().text = "second".into();
    press(&mut h, "Save");
    assert_eq!(
        one(&mut h, &format!("SELECT LogText FROM securitylog WHERE SecurityLogNum>{log0} AND PatNum={PAT} AND PermType=80")),
        "Edited patient field Zzntk Text\r\nOld value: \"first\"  New value: \"second\""
    );
    // The pick list: hidden items left out, ordered; a hidden current value is listed last and asks before changing.
    main(&mut h).session.db.execute("INSERT INTO patfield (PatNum,FieldName,FieldValue,SecUserNumEntry) VALUES (?,'Zzntk Pick','Old',1)", (PAT,)).unwrap();
    main(&mut h).note_tools_open_pat_field("PatFieldDef", pick_def, PAT, false);
    h.run_steps(3);
    let names: Vec<String> = main(&mut h).note_tools.pat_field.as_ref().unwrap().picks.iter().map(|p| p.0.clone()).collect();
    assert_eq!(names, ["Blue", "Red", "Old"]);
    assert_eq!(main(&mut h).note_tools.pat_field.as_ref().unwrap().pick_sel, Some(2));
    h.get_by_label("Blue").click();
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(h.query_by_label("You will not be able to revert this change because the previous value is hidden.  Continue?").is_some());
    press(&mut h, "OK");
    assert!(main(&mut h).note_tools.pat_field.is_none());
    assert_eq!(one(&mut h, &format!("SELECT FieldValue FROM patfield WHERE PatNum={PAT} AND FieldName='Zzntk Pick'")), "Blue");
    // Misc Tools > Clear Duplicate Blockouts opens with its count and closes.
    main(&mut h).note_tools_misc_open("Clear Duplicate Blockouts");
    h.run_steps(3);
    assert!(h.query_by_label("Duplicate blockouts:").is_some());
    press(&mut h, "Close");
    assert!(main(&mut h).note_tools.misc.is_none());
    // Create A to Z Folders (not shared, into a folder of our own): refused for a missing location or an existing
    // folder; made otherwise with the image path saved.
    let loc = dir.to_string_lossy().to_string();
    assert_eq!(main(&mut h).session.atoz_folders_create(&format!("{loc}\\nope"), "Zz", false).unwrap_err().0, "Location does not exist.");
    main(&mut h).session.atoz_folders_create(&loc, "Zzimages", false).unwrap();
    assert!(dir.join("Zzimages").join("M").is_dir() && dir.join("Zzimages").join("Sounds").is_dir());
    assert_eq!(one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='AtoZfolderUsed'"), "1");
    assert_eq!(main(&mut h).session.atoz_folders_create(&loc, "Zzimages", false).unwrap_err().0, "Folder already exists.");
    drop(h);
    drop(g);
}
