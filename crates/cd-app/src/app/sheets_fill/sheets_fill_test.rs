//! Kittest for the patient Forms window, the sheet picker and the fill window. Declared as a child module of
//! crates/cd-app/src/app/sheets_fill.rs. Runs on cdtest with its own patient (9861, a copy of patient 21 under another
//! name) and removes everything it made, also when it fails part way: its sheets and their fields, its log entries
//! (with their hashes), its Kiosk signals, the patient note rows filling makes, and the patient.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9861;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard {
    max_log: i64,
    max_sig: i64,
}

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d, i64::MAX, i64::MAX);
        d.execute(&format!("CREATE TEMPORARY TABLE t9861 AS SELECT * FROM patient WHERE PatNum=21"), ()).unwrap();
        d.execute(&format!("UPDATE t9861 SET PatNum={PAT}, Guarantor={PAT}, LName='Zztestform', FName='Fran', Preferred='', State='CA'"), ()).unwrap();
        d.execute("INSERT INTO patient SELECT * FROM t9861", ()).unwrap();
        let n = |d: &mut cd_db::Db, sql: &str| d.rows(sql, ()).unwrap()[0][0].as_i64();
        Guard { max_log: n(&mut d, "SELECT MAX(SecurityLogNum) FROM securitylog"), max_sig: n(&mut d, "SELECT MAX(SignalNum) FROM signalod") }
    }

    fn clean(d: &mut cd_db::Db, max_log: i64, max_sig: i64) {
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        if max_sig != i64::MAX {
            d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{max_sig} AND IType=74"), ()).unwrap();
        }
        let _ = max_log;
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        Guard::clean(&mut db(), self.max_log, self.max_sig);
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-sheets-fill");
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
    let mut h = Harness::builder().with_size([1360.0, 900.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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
fn st(h: &mut Ui) -> &mut State {
    &mut main(h).sheets_fill
}
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn field(h: &mut Ui, name: &str) -> usize {
    st(h).fill.as_ref().unwrap().f.fields.iter().position(|f| f.field_name == name).unwrap_or_else(|| panic!("no field {name}"))
}

#[test]
fn patient_forms_add_fill_sign_copy_delete() {
    // Take turns with the sheet setup tests, whose custom sheets would change the picker.
    let _turn = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);
    press(&mut h, "Forms");
    assert_eq!(st(&mut h).forms.as_ref().unwrap().title, "Patient Forms for Fran Zztestform");
    assert!(st(&mut h).forms.as_ref().unwrap().rows.is_empty());

    // Add Sheet: the picker lists the internal patient forms and the medical history, by description.
    press(&mut h, "Add Sheet");
    let names: Vec<String> = st(&mut h).picker.as_ref().unwrap().list.iter().map(|p| p.sheet.def.description.clone()).collect();
    assert!(names.contains(&"HIPAA".to_string()) && names.contains(&"Medical History".to_string()), "{names:?}");
    press(&mut h, "OK");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Please select one item first."));
    press(&mut h, "OK");
    h.get_by_role_and_label(Role::Button, "HIPAA").click();
    h.run_steps(3);
    press(&mut h, "OK");
    let w = st(&mut h).fill.as_ref().expect("the fill window opens");
    assert!(w.f.is_new);
    assert_eq!(w.f.fields.iter().find(|f| f.field_name == "LName").unwrap().field_value, "Zztestform");
    // Type a first name, sign, save.
    let fname = field(&mut h, "FName");
    st(&mut h).fill.as_mut().unwrap().f.set_text(fname, "Frances");
    let sig = st(&mut h).fill.as_ref().unwrap().f.sigs[0].field;
    st(&mut h).fill.as_mut().unwrap().f.sign(sig, vec![vec![(10.0, 10.0), (40.0, 30.0)]]);
    press(&mut h, "OK");
    assert!(st(&mut h).fill.is_none(), "saved and closed: {:?}", st(&mut h).notice);
    let num: i64 = one(&mut h, &format!("SELECT SheetNum FROM sheet WHERE PatNum={PAT}")).parse().unwrap();
    assert_eq!(one(&mut h, &format!("SELECT FieldValue FROM sheetfield WHERE SheetNum={num} AND FieldName='FName'")), "Frances");
    assert!(one(&mut h, &format!("SELECT FieldValue FROM sheetfield WHERE SheetNum={num} AND FieldType=9")).starts_with('0'));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=42 AND LogText LIKE 'HIPAA from %'")), "1");
    assert_eq!(st(&mut h).forms.as_ref().unwrap().rows.len(), 1);

    // Opened again it is signed, so locked; the signature checks out against what it signed.
    st(&mut h).fill = Some(FillWin { f: main(&mut h).session.sheet_open(num).unwrap().unwrap(), editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
    h.run_steps(3);
    let w = st(&mut h).fill.as_ref().unwrap();
    assert!(w.f.locked && !w.f.sigs[0].invalid && w.f.sigs[0].strokes == vec![vec![(10.0, 10.0), (40.0, 30.0)]]);
    press(&mut h, "Cancel");

    // Copy: the same sheet again, signatures cleared, logged as a copy.
    st(&mut h).forms.as_mut().unwrap().sel = Some(0);
    press(&mut h, "Copy");
    assert!(st(&mut h).fill.as_ref().unwrap().f.sigs[0].strokes.is_empty());
    press(&mut h, "OK");
    assert!(st(&mut h).fill.is_none(), "{:?}", st(&mut h).notice);
    assert_eq!(st(&mut h).forms.as_ref().unwrap().rows.len(), 2);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=68 AND LogText LIKE 'Patient form HIPAA from %copied'")), "1");

    // Delete, after its question.
    st(&mut h).fill = Some(FillWin { f: main(&mut h).session.sheet_open(num).unwrap().unwrap(), editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
    h.run_steps(3);
    press(&mut h, "Delete");
    assert_eq!(st(&mut h).ask, Some(Ask::Delete));
    press(&mut h, "Yes");
    assert!(st(&mut h).fill.is_none());
    assert_eq!(one(&mut h, &format!("SELECT IsDeleted FROM sheet WHERE SheetNum={num}")), "1");
    assert_eq!(st(&mut h).forms.as_ref().unwrap().rows.len(), 1);

    // The registration form's State must be two letters.
    press(&mut h, "Add Sheet");
    h.get_by_role_and_label(Role::Button, "Registration Form").click();
    h.run_steps(3);
    press(&mut h, "OK");
    let state = field(&mut h, "State");
    st(&mut h).fill.as_mut().unwrap().f.set_text(state, "Calif");
    press(&mut h, "OK");
    assert_eq!(st(&mut h).notice.as_deref(), Some("The State field must be exactly two characters in length."));
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    assert!(st(&mut h).fill.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sheet WHERE PatNum={PAT}")), "2", "Cancel on a new sheet saves nothing");
}
