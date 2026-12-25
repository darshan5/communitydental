//! Kittest for the Letter button (with the appointment chooser) and the Exam Sheets window. Declared as a child module
//! of crates/cd-app/src/app/sheets_fill.rs. Runs on cdtest with its own patient 9882 (a copy of patient 21 under
//! another name), two appointments (9803, 9804), a custom letter (sheet definition 9890) and exam sheet (9891), and
//! removes all of it, also when it fails part way: the sheets it saved and their fields, their log entries with hashes,
//! the patient note rows filling makes, the definitions, appointments and the patient.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9882;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard;

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d);
        d.execute("CREATE TEMPORARY TABLE t9882 AS SELECT * FROM patient WHERE PatNum=21", ()).unwrap();
        d.execute(&format!("UPDATE t9882 SET PatNum={PAT}, Guarantor={PAT}, LName='Zztestletter', FName='Lee', Preferred=''"), ()).unwrap();
        d.execute("INSERT INTO patient SELECT * FROM t9882", ()).unwrap();
        d.execute(&format!("INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,AptDateTime,ProcDescript,ProvNum,Op) VALUES (9803,{PAT},2,'//XX//','2026-03-05 09:00:00','Exam',1,1),(9804,{PAT},1,'//XX','2027-04-06 10:30:00','Fillings',1,1)"), ()).unwrap();
        d.execute("INSERT INTO sheetdef (SheetDefNum,Description,SheetType,FontSize,FontName,Width,Height,IsLandscape,PageCount,IsMultiPage,BypassGlobalLock,HasMobileLayout,DateTCreated,RevID,AutoCheckSaveImage,AutoCheckSaveImageDocCategory) VALUES (9890,'Zz Kit Letter',7,11,'Microsoft Sans Serif',850,1100,0,1,0,0,0,'2026-01-01 00:00:00',1,1,0),(9891,'Zz Kit Exam',13,11,'Microsoft Sans Serif',850,1100,0,1,0,0,0,'2026-01-01 00:00:00',1,1,0)", ()).unwrap();
        d.execute("INSERT INTO sheetfielddef (SheetFieldDefNum,SheetDefNum,FieldType,FieldName,FieldValue,FontSize,FontName,XPos,YPos,Width,Height,ItemColor) VALUES (9890,9890,2,'','Visit on [apptDateMonthSpelled] for [nameF]',11,'Microsoft Sans Serif',50,100,600,20,-16777216),(9891,9891,2,'','Exam for [nameFL]',11,'Microsoft Sans Serif',50,30,500,20,-16777216),(9892,9891,1,'misc','',11,'Microsoft Sans Serif',50,80,400,20,-16777216)", ()).unwrap();
        Guard
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute("DELETE FROM sheetfielddef WHERE SheetFieldDefNum BETWEEN 9890 AND 9892", ()).unwrap();
        d.execute("DELETE FROM sheetdef WHERE SheetDefNum IN (9890,9891)", ()).unwrap();
        d.execute(&format!("DELETE FROM appointment WHERE AptNum IN (9803,9804) AND PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-sheets-letters");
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

#[test]
fn letter_with_appointment_and_exam_sheets() {
    // Take turns with the sheet setup tests, whose custom sheets would change the picker.
    let _turn = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);

    // Letter: the custom letters; the letter shows an appointment's date, so with two appointments the chooser opens.
    press(&mut h, "Letter");
    let names: Vec<String> = st(&mut h).picker.as_ref().unwrap().list.iter().map(|p| p.sheet.def.description.clone()).collect();
    assert!(names.contains(&"Zz Kit Letter".to_string()), "{names:?}");
    press(&mut h, "OK");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Please select one item first."));
    press(&mut h, "OK");
    h.get_by_role_and_label(Role::Button, "Zz Kit Letter").click();
    h.run_steps(2);
    press(&mut h, "OK");
    assert_eq!(st(&mut h).appt_choice.as_ref().map(|c| c.appts.len()), Some(2));
    st(&mut h).appt_choice.as_mut().unwrap().sel = Some(0);
    press(&mut h, "OK");
    let f = &st(&mut h).fill.as_ref().expect("the letter is open").f;
    assert!(f.fields.iter().any(|x| x.field_value == "Visit on March 05, 2026 for Lee"), "{:?}", f.fields.iter().map(|x| &x.field_value).collect::<Vec<_>>());
    assert_eq!(f.params, vec![("AptNum".to_string(), "9803".to_string())]);
    press(&mut h, "OK");
    assert!(st(&mut h).fill.is_none(), "OK saves and closes: {:?}", st(&mut h).notice);
    assert_eq!(one(&mut h, &format!("SELECT f.FieldValue FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT} AND s.SheetType=7 AND f.FieldType=3 AND f.FieldName='AptNum'")), "9803");

    // Cancelling the chooser makes the letter without an appointment.
    press(&mut h, "Letter");
    h.get_by_role_and_label(Role::Button, "Zz Kit Letter").click();
    h.run_steps(2);
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    let f = &st(&mut h).fill.as_ref().expect("the letter is open").f;
    assert!(f.fields.iter().any(|x| x.field_value == "Visit on  for Lee"));
    assert!(f.params.is_empty());
    press(&mut h, "Cancel");
    assert!(st(&mut h).fill.is_none());

    // Exam Sheets (Chart module): types All and the custom exam, no sheets yet; Add makes one.
    main(&mut h).sheets_fill_exams(PAT);
    h.run_steps(3);
    {
        let w = st(&mut h).exams.as_ref().unwrap();
        assert_eq!(w.title, "Exam Sheets for Lee Zztestletter");
        assert!(w.types.iter().any(|t| t.1 == "Zz Kit Exam"));
        assert!(w.rows.is_empty());
    }
    press(&mut h, "Add");
    let list: Vec<String> = st(&mut h).picker.as_ref().unwrap().list.iter().map(|p| p.sheet.def.description.clone()).collect();
    assert!(list.iter().all(|d| !d.is_empty()) && list.contains(&"Zz Kit Exam".to_string()));
    h.get_by_role_and_label(Role::Button, "Zz Kit Exam").click();
    h.run_steps(2);
    press(&mut h, "OK");
    assert!(st(&mut h).fill.as_ref().unwrap().f.fields.iter().any(|x| x.field_value == "Exam for Lee Zztestletter"));
    press(&mut h, "Save & Close");
    assert!(st(&mut h).fill.is_none(), "{:?}", st(&mut h).notice);
    let w = st(&mut h).exams.as_ref().unwrap();
    assert_eq!(w.rows.len(), 1);
    assert_eq!((w.rows[0].description.as_str(), w.rows[0].kind.as_str()), ("Zz Kit Exam", "Zz Kit Exam"));
}
