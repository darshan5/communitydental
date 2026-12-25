//! Kittest for Setup > Auto Codes, Procedure Buttons and Auto Notes. Declared as a child module of
//! crates/cd-app/src/app/setup_clinical/clinical2.rs so it can see the windows' state. Runs on cdtest and removes what
//! it adds (the chart tests rely on cdtest's auto codes and buttons, which this leaves as they were).
use super::*;
use super::super::super::{App, Screen};
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-clinical2");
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
fn num(h: &mut Ui, sql: &str) -> i64 {
    main(h).session.db.rows(sql, ()).unwrap()[0][0].as_i64()
}
fn notice(h: &mut Ui) -> String {
    main(h).setup_clinical.clinical2.notice.clone().unwrap_or_default()
}

const SUM: &str = "SELECT (SELECT SUM(CRC32(CONCAT_WS('|',AutoCodeNum,Description,IsHidden,LessIntrusive))) FROM autocode)
    +(SELECT SUM(CRC32(CONCAT_WS('|',AutoCodeItemNum,AutoCodeNum,CodeNum))) FROM autocodeitem)
    +(SELECT SUM(CRC32(CONCAT_WS('|',ProcButtonNum,Description,ItemOrder,Category,IsMultiVisit))) FROM procbutton)
    +(SELECT SUM(CRC32(CONCAT_WS('|',ProcButtonItemNum,ProcButtonNum,AutoCodeNum,CodeNum,ItemOrder))) FROM procbuttonitem)
    +(SELECT IFNULL(SUM(CRC32(CONCAT_WS('|',AutoNoteNum,AutoNoteName,Category))),0) FROM autonote)";

#[test]
fn setup_clinical2_windows() {
    let mut h = started();
    // A failed earlier run leaves its note behind; clear it first so it doesn't throw this run's checks off.
    main(&mut h).session.db.execute("DELETE FROM autonote WHERE AutoNoteName = 'ZZ kittest'", ()).unwrap();
    let before = num(&mut h, SUM);
    let msg = num(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    let man = num(&mut h, "SELECT IFNULL(MAX(AutoNoteNum),0) FROM autonote");
    let mac = num(&mut h, "SELECT IFNULL(MAX(AutoCodeNum),0) FROM autocode");
    let mup = num(&mut h, "SELECT IFNULL(MAX(UserOdPrefNum),0) FROM userodpref");

    // Auto Codes: the list, Delete with nothing picked, Add (saved at once) then Save blank and Cancel (removed again).
    {
        let m = main(&mut h);
        let v = m.session.autocodes_open().unwrap();
        m.setup_clinical.clinical2.ac_list = Some(AcList { v, sel: None });
    }
    h.run_steps(3);
    assert!(h.query_by_label("Amalgam").is_some(), "auto codes list");
    press(&mut h, "Delete");
    assert_eq!(notice(&mut h), "You must first select a row");
    press(&mut h, "OK");
    press(&mut h, "Add");
    assert!(main(&mut h).setup_clinical.clinical2.ac_edit.as_ref().is_some_and(|a| a.e.is_new));
    assert!(num(&mut h, "SELECT IFNULL(MAX(AutoCodeNum),0) FROM autocode") > mac, "a new auto code is saved at once");
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "The Description cannot be blank");
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    assert!(main(&mut h).setup_clinical.clinical2.ac_edit.is_none());
    assert_eq!(num(&mut h, "SELECT IFNULL(MAX(AutoCodeNum),0) FROM autocode"), mac, "Cancel removes the new auto code");
    // An existing code: the items grid with its conditions.
    {
        let m = main(&mut h);
        let n = m.session.autocodes_open().unwrap().codes.iter().find(|c| c.description == "Composite").unwrap().auto_code_num;
        let e = m.session.autocode_open(Some(n)).unwrap();
        let mut a = AcEdit { e, rows: vec![], sel: None };
        ac_refresh(&mut m.session, &mut a).unwrap();
        assert!(a.rows.iter().any(|r| r[2] == "Anterior, One_Surf"), "{:?}", a.rows);
        m.setup_clinical.clinical2.ac_edit = Some(a);
    }
    h.run_steps(3);
    assert!(h.query_by_label("Edit Auto Code").is_some());
    press(&mut h, "Add");
    assert!(h.query_by_label("Add Auto Code Item").is_some());
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "Code cannot be left blank.");
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    press(&mut h, "Cancel");
    assert!(main(&mut h).setup_clinical.clinical2.ac_edit.is_none(), "{}", notice(&mut h));
    press(&mut h, "Close");
    assert!(main(&mut h).setup_clinical.clinical2.ac_list.is_none());

    // Procedure Buttons: a category's buttons, Add with a blank description, Cancel, Close.
    {
        let m = main(&mut h);
        let mut w = m.session.procbuttons_open().unwrap();
        assert_eq!(w.categories[0], "Quick Buttons");
        m.session.procbuttons_select_cat(&mut w, 1).unwrap();
        m.setup_clinical.clinical2.pb = Some(PbWin { w, sel: None });
    }
    h.run_steps(3);
    assert!(h.query_by_label("Buttons for the selected category").is_some());
    assert!(h.query_by_label("Watch Surface").is_some());
    press(&mut h, "Add");
    assert!(h.query_by_label("Add Procedure Button").is_some());
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "You must type in a description.");
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    assert!(main(&mut h).setup_clinical.clinical2.pb_edit.is_none());
    press(&mut h, "Close");
    assert!(main(&mut h).setup_clinical.clinical2.pb.is_none());

    // Auto Notes: the tree, Add a note and Save it, then a prompt with a bad description.
    {
        let m = main(&mut h);
        let w = m.session.autonotes_open().unwrap();
        m.setup_clinical.clinical2.an = Some(AnWin { w, sel: None, collapse: false });
    }
    h.run_steps(3);
    assert!(h.query_by_label("SOAP").is_some(), "auto notes tree");
    press(&mut h, "Add");
    assert!(h.query_by_label("Auto Note Edit").is_some());
    main(&mut h).setup_clinical.clinical2.an_edit.as_mut().unwrap().e.name = "ZZ kittest".into();
    h.run_steps(2);
    press(&mut h, "Add");
    assert!(h.query_by_label("Auto Note Prompt Edit").is_some());
    main(&mut h).setup_clinical.clinical2.ctrl.as_mut().unwrap().c.descript = "bad-name".into();
    h.run_steps(2);
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "The description can only contain letters, numbers, underscore, and space.");
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    press(&mut h, "Save");
    assert!(main(&mut h).setup_clinical.clinical2.an_edit.is_none());
    h.run_steps(3);
    assert!(h.query_by_label("ZZ kittest").is_some(), "the new note is in the tree");
    press(&mut h, "Close");
    assert!(main(&mut h).setup_clinical.clinical2.an.is_none());

    // Clean up: the note, a first expanded-categories pref, and the signals these windows sent.
    let db = &mut main(&mut h).session.db;
    db.execute(&format!("DELETE FROM autonote WHERE AutoNoteNum > {man} AND AutoNoteName = 'ZZ kittest'"), ()).unwrap();
    db.execute(&format!("DELETE FROM userodpref WHERE UserOdPrefNum > {mup}"), ()).unwrap();
    db.execute(&format!("DELETE FROM signalod WHERE SignalNum > {msg} AND IType IN (7,39,42,100)"), ()).unwrap();
    assert_eq!(num(&mut h, SUM), before, "cdtest's rows are as they were");
}
