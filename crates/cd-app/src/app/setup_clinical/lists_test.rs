//! Kittest for Setup > Lists (Medications, Allergies, Laboratories, Employers). Declared as a child module of
//! crates/cd-app/src/app/setup_clinical/lists.rs (`#[cfg(test)] #[path = "..."] mod setup_lists_test;`) so it can see the
//! windows' state. Runs on cdtest and removes what it adds.
use super::*;
use super::super::super::{App, Screen};
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-lists");
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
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
    h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").click();
    h.run_steps(4);
}
fn max(h: &mut Ui, sql: &str) -> i64 {
    main(h).session.db.rows(sql, ()).unwrap()[0][0].as_i64()
}

#[test]
fn setup_lists_windows() {
    let mut h = started();
    let me = max(&mut h, "SELECT IFNULL(MAX(EmployerNum),0) FROM employer");
    let mie = max(&mut h, "SELECT IFNULL(MAX(InsEditLogNum),0) FROM inseditlog");
    let msl = max(&mut h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let msg = max(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    let meds = max(&mut h, "SELECT COUNT(*) FROM medication");
    let labs = max(&mut h, "SELECT COUNT(*) FROM laboratory");

    // Medications, Allergies and Laboratories open with cdtest's rows.
    {
        let m = main(&mut h);
        let rows = m.session.medications_rows("").unwrap();
        assert_eq!(rows.len() as i64, meds);
        m.setup_clinical.lists.meds = Some(MedsWin { search: String::new(), rows, sel: None, select_mode: false });
    }
    h.run_steps(3);
    assert!(h.query_by_label("Add Generic").is_some(), "medications window");
    // Add Brand with nothing selected: 24.3's message.
    press(&mut h, "Add Brand");
    assert!(main(&mut h).setup_clinical.lists.notice.as_deref().unwrap().starts_with("You must first highlight the generic medication"));
    press(&mut h, "OK");
    press(&mut h, "Close");
    {
        let m = main(&mut h);
        assert!(m.setup_clinical.lists.meds.is_none());
        let defs = m.session.allergy_defs(false).unwrap();
        m.setup_clinical.lists.allergies = Some(AllergyWin { show_hidden: false, defs, sel: vec![] });
    }
    h.run_steps(3);
    assert!(h.query_by_label("Show Hidden").is_some(), "allergy window");
    // Merge with nothing selected.
    press(&mut h, "Merge");
    assert_eq!(main(&mut h).setup_clinical.lists.notice.as_deref(), Some("Select two allergies."));
    press(&mut h, "OK");
    press(&mut h, "Close");
    {
        let m = main(&mut h);
        let l = m.session.laboratories().unwrap();
        assert_eq!(l.len() as i64, labs);
        m.setup_clinical.lists.labs = Some(LabsWin { labs: l, sel: None });
    }
    h.run_steps(3);
    // A new laboratory without a description is refused.
    press(&mut h, "Add");
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_clinical.lists.notice.as_deref(), Some("Description cannot be blank."));
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    press(&mut h, "Close");
    assert!(main(&mut h).setup_clinical.lists.labs.is_none());

    // Employers: Add with a blank name is refused; then "Zztest Employer" saved, then deleted.
    {
        let m = main(&mut h);
        let emps = m.session.employers().unwrap();
        m.setup_clinical.lists.emps = Some(EmpWin { emps, sel: vec![] });
    }
    h.run_steps(3);
    press(&mut h, "Add");
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_clinical.lists.notice.as_deref(), Some("Please enter an employer name."));
    press(&mut h, "OK");
    h.get_by_role(Role::TextInput).focus();
    h.run_steps(2);
    h.get_by_role(Role::TextInput).type_text("Zztest Employer");
    h.run_steps(3);
    press(&mut h, "Save");
    assert!(main(&mut h).setup_clinical.lists.emp_edit.is_none(), "employer window closed: {:?}", main(&mut h).setup_clinical.lists.notice);
    let n = max(&mut h, "SELECT COUNT(*) FROM employer WHERE EmpName='Zztest Employer'");
    assert_eq!(n, 1, "employer saved");
    {
        let w = main(&mut h).setup_clinical.lists.emps.as_mut().unwrap();
        let i = w.emps.iter().position(|e| e.emp_name == "Zztest Employer").expect("listed");
        w.sel = vec![i];
    }
    h.run_steps(2);
    press(&mut h, "Delete");
    press(&mut h, "OK");
    let n = max(&mut h, "SELECT COUNT(*) FROM employer WHERE EmpName='Zztest Employer'");
    assert_eq!(n, 0, "employer deleted");
    press(&mut h, "Close");
    assert!(main(&mut h).setup_clinical.lists.emps.is_none());

    // Put cdtest back.
    let db = &mut main(&mut h).session.db;
    db.execute("DELETE FROM employer WHERE EmployerNum>?", (me,)).unwrap();
    db.execute("DELETE FROM inseditlog WHERE InsEditLogNum>? AND LogType=3 AND Description='Zztest Employer'", (mie,)).unwrap();
    db.execute("DELETE h FROM securityloghash h JOIN securitylog l USING(SecurityLogNum) WHERE l.SecurityLogNum>? AND l.PermType=205", (msl,)).unwrap();
    db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=205", (msl,)).unwrap();
    db.execute("DELETE FROM signalod WHERE SignalNum>? AND IType=44", (msg,)).unwrap();
}
