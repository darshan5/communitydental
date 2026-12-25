//! Kittest for the sheet import window (FormSheetImport). Declared as a child module of
//! crates/cd-app/src/app/sheets_fill.rs. Runs on cdtest with its own patient (9915) and sheets (9915, 9916), and removes
//! everything it made, also when it fails part way: the sheets, the patient's allergy, problem and note rows, its log
//! entries with their hashes, and the patient.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9915;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard;

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d);
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,PatStatus,Guarantor,PriProv,Address,City,State,Zip,HmPhone,BillingType) VALUES ({PAT},'Zztestimp','Kim',0,{PAT},1,'1 Pine','Bend','OR','97701','',0)"), ()).unwrap();
        d.execute(&format!("INSERT INTO sheet (SheetNum,SheetType,PatNum,DateTimeSheet,FontSize,FontName,Width,Height,Description) VALUES (9915,11,{PAT},'2026-12-20 10:00:00',11,'Microsoft Sans Serif',850,1100,'ZZ Imp Med'),(9916,9,{PAT},'2026-12-20 10:01:00',11,'Microsoft Sans Serif',850,1100,'ZZ Imp Form')"), ()).unwrap();
        d.execute("INSERT INTO sheetfield (SheetFieldNum,SheetNum,FieldType,FieldName,FieldValue,RadioButtonValue,RadioButtonGroup) VALUES (99150,9915,8,'allergy:Latex','X','Y',''),(99151,9915,8,'allergy:Latex','','N',''),(99152,9915,8,'problem:Diabetes','X','Y',''),(99160,9916,1,'City','Redmond','',''),(99161,9916,1,'Email','kim@example.com','','')", ()).unwrap();
        Guard
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute("DELETE FROM sheetfield WHERE SheetNum IN (9915,9916)", ()).unwrap();
        d.execute("DELETE FROM sheet WHERE SheetNum IN (9915,9916)", ()).unwrap();
        for t in ["allergy", "disease", "medicationpat", "patientnote"] {
            d.execute(&format!("DELETE FROM {t} WHERE PatNum={PAT}"), ()).unwrap();
        }
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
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
    app.folder = std::env::temp_dir().join("cd-test-sheet-import");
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
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows_text(sql).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn select_sheet(h: &mut Ui, sheet: i64) {
    let f = st(h).forms.as_mut().unwrap();
    f.sel = f.rows.iter().position(|r| r.sheet_num == sheet);
    assert!(f.sel.is_some(), "sheet {sheet} is listed");
}

#[test]
fn import_medical_history_and_patient_form() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).sheets_fill_open(PAT);
    h.run_steps(3);

    // The medical history: a new allergy and a new problem, both marked for import.
    select_sheet(&mut h, 9915);
    press(&mut h, "Import");
    let rows: Vec<(String, bool)> = st(&mut h).import.as_ref().expect("the import window").w.rows.iter().filter(|r| !r.is_header).map(|r| (r.field_name.clone(), r.do_import)).collect();
    assert_eq!(rows, [("Latex".to_string(), true), ("Diabetes".to_string(), true)]);
    // Switching the problem off with Do Import, then back on, through the window's button.
    let i = st(&mut h).import.as_ref().unwrap().w.rows.iter().position(|r| r.field_name == "Diabetes").unwrap();
    st(&mut h).import.as_mut().unwrap().sel = Some(i);
    press(&mut h, "Do Import");
    assert!(!st(&mut h).import.as_ref().unwrap().w.rows[i].do_import);
    press(&mut h, "Do Import");
    press(&mut h, "Import");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Done."));
    assert!(st(&mut h).import.is_none());
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(CONCAT(AllergyDefNum,':',StatusIsActive)) FROM allergy WHERE PatNum={PAT}")), "2:1");
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(CONCAT(DiseaseDefNum,':',ProbStatus)) FROM disease WHERE PatNum={PAT}")), "5:0");
    assert!(one(&mut h, &format!("SELECT LogText FROM securitylog WHERE PatNum={PAT} AND PermType=42")).contains("Latex changed from '' to 'Y'"));

    // The patient form: the city is edited before import, the email is left out.
    select_sheet(&mut h, 9916);
    press(&mut h, "Import");
    let w = &mut st(&mut h).import.as_mut().unwrap().w;
    let city = w.rows.iter().position(|r| r.field_name == "City").unwrap();
    let email = w.rows.iter().position(|r| r.field_name == "Email").unwrap();
    assert!(w.set_text(city, "Sisters").is_none());
    assert!(w.toggle(email).is_none());
    press(&mut h, "Import");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Done."));
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(City,'|',Email) FROM patient WHERE PatNum={PAT}")), "Sisters|");

    // With nothing marked, Import is refused.
    select_sheet(&mut h, 9916);
    press(&mut h, "OK");
    press(&mut h, "Import");
    let w = &mut st(&mut h).import.as_mut().unwrap().w;
    for r in w.rows.iter_mut() {
        r.do_import = false;
    }
    press(&mut h, "Import");
    assert_eq!(st(&mut h).notice.as_deref(), Some("No rows are set for import."));
}
