//! The patient edit window for a patient already saved, opened from the Family module: what a double-click on the
//! patient information does, the masked SS# and its View button, Save with the address for the whole family, then the family list's
//! double-click, a guardian added in its window and Cancel putting the family's relationships back. Runs on cdtest on a
//! test family (patients 9870 and 9871, named Zztestpe2); everything it makes is removed afterwards, also when it fails.
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}

/// The test family's own rows only: new patients made by other tests may get numbers next to these.
const RANGE: &str = "IN (9870, 9871)";

fn clean(db: &mut Db) {
    for sql in [
        format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum {RANGE}"),
        format!("DELETE FROM guardian WHERE PatNumChild {RANGE} OR PatNumGuardian {RANGE}"),
        format!("DELETE FROM patientnote WHERE PatNum {RANGE}"),
        format!("DELETE FROM ehrpatient WHERE PatNum {RANGE}"),
        format!("DELETE FROM commoptout WHERE PatNum {RANGE}"),
        format!("DELETE FROM patrestriction WHERE PatNum {RANGE}"),
        format!("DELETE FROM deflink WHERE LinkType = 1 AND FKey {RANGE}"),
        format!("DELETE FROM phonenumber WHERE PatNum {RANGE}"),
        format!("DELETE FROM patient WHERE PatNum {RANGE} AND LName = 'Zztestpe2'"),
    ] {
        let _ = db.execute(&sql, ());
    }
}

/// Removes the test family and its rows on drop.
struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        clean(&mut Db::connect(&settings()).unwrap());
    }
}

#[test]
fn patient_edit_from_the_family_module() {
    // Save asks about required fields first; the Required Fields test adds some while it runs, so these take turns.
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = Db::connect(&settings()).unwrap();
    clean(&mut db);
    let _restore = Restore;
    for sql in [
        "CREATE TEMPORARY TABLE tpe AS SELECT * FROM patient WHERE PatNum = 21",
        "UPDATE tpe SET PatNum=9870,Guarantor=9870,LName='Zztestpe2',FName='Gail',Preferred='',MiddleI='',Gender=1,Position=1,Birthdate='1980-01-02',SSN='123456789',Address='5 Pine',City='Edittown',State='OR',Zip='97302',PatStatus=0,SuperFamily=0,ChartNumber='',SecurityHash=''",
        "INSERT INTO patient SELECT * FROM tpe",
        "UPDATE tpe SET PatNum=9871,FName='Hank',Gender=0,Position=2,Birthdate='2015-03-04',SSN=''",
        "INSERT INTO patient SELECT * FROM tpe",
        "DROP TEMPORARY TABLE tpe",
    ] {
        db.execute(sql, ()).unwrap();
    }
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-patient-edit");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    main(&mut h).select_patient_num(9870).unwrap();
    main(&mut h).switch_module(Module::Family).unwrap();
    h.run_steps(4);

    // A double-click on the patient information opens the edit window.
    assert_eq!(main(&mut h).family.as_ref().unwrap().patient_grid.value("Last"), Some("Zztestpe2"));
    // What a double click on a patient information row does (gridPat_CellDoubleClick, with the terminal check).
    main(&mut h).patient_edit_existing(9870, true).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("Edit Patient Information").is_some(), "{:?}", h.state().message);
    {
        let e = main(&mut h).patient_add.edit.as_ref().unwrap();
        assert!(!e.is_new);
        assert!(e.ssn_read_only, "the masked SS# can't be typed over");
        assert_eq!(e.ssn, "xxx-xx-6789");
        assert!(e.same_address, "the family shares the address");
    }
    // View shows the number and writes its entry (its button's logic; the accessibility click doesn't reach it here).
    let n = h.get_all_by_role_and_label(Role::Button, "View").count();
    assert_eq!(n, 1, "one View button");
    {
        let m = main(&mut h);
        let e = m.patient_add.edit.as_mut().unwrap();
        m.session.patient_edit_view_ssn(e).unwrap();
    }
    h.run_steps(3);
    let msg = h.state().message.clone();
    assert_eq!(main(&mut h).patient_add.edit.as_ref().unwrap().ssn, "123-45-6789", "{msg:?}");
    let n = db.rows("SELECT COUNT(*) FROM securitylog WHERE PatNum = 9870 AND LogText = 'Social Security Number unmasked in Patient Edit'", ()).unwrap()[0][0].as_i64();
    assert_eq!(n, 1);

    // Save with a new city for the whole family.
    main(&mut h).patient_add.edit.as_mut().unwrap().pat.city = "Newtown".into();
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(5);
    assert!(main(&mut h).patient_add.edit.is_none(), "{:?}", h.state().message);
    let cities: Vec<String> = db.rows(&format!("SELECT City FROM patient WHERE PatNum {RANGE} ORDER BY PatNum"), ()).unwrap().iter().map(|r| r[0].as_str().to_string()).collect();
    assert_eq!(cities, ["Newtown", "Newtown"]);
    let ssn = db.rows("SELECT SSN FROM patient WHERE PatNum = 9870", ()).unwrap()[0][0].as_str().to_string();
    assert_eq!(ssn, "123456789", "the number is kept");
    let logs: Vec<String> = db.rows(&format!("SELECT LogText FROM securitylog WHERE PatNum {RANGE} AND PermType = 108 ORDER BY SecurityLogNum"), ()).unwrap().iter().map(|r| r[0].as_str().to_string()).collect();
    assert!(logs.iter().filter(|l| l.contains("Patient city changed from 'Edittown' to 'Newtown'")).count() == 2, "{logs:?}");
    assert_eq!(main(&mut h).patient.as_ref().unwrap().city, "Newtown", "the patient is selected again");

    // The family list's double-click: the child's window; a guardian added, then Cancel takes it away again.
    h.run_steps(4);
    // What a double click on the family list does: the member picked, then the window (no terminal check).
    let hank = main(&mut h).family.as_ref().unwrap().family_grid.rows.iter().find(|r| r.key == 9871).unwrap().cells[0].text.clone();
    h.get_by_label(&hank).click();
    h.run_steps(4);
    main(&mut h).patient_edit_existing(9871, false).unwrap();
    h.run_steps(3);
    assert_eq!(main(&mut h).patient.as_ref().unwrap().pat_num, 9871);
    assert!(main(&mut h).patient_add.edit.is_some(), "{:?}", h.state().message);
    // The edit window's Add (the Family toolbar's Add is behind it).
    h.get_all_by_role_and_label(Role::Button, "Add").last().unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label("Family Relationship").is_some());
    {
        let st = &mut main(&mut h).patient_add;
        let w = st.guardian.as_mut().unwrap();
        assert!(w.is_guardian, "a child's new guardian is checked");
        w.g.pat_num_guardian = 9870;
        w.relationship = cd_core::patient_add::existing::relationship_names().iter().position(|n| *n == "Mother");
    }
    h.get_all_by_role_and_label(Role::Button, "Save").last().unwrap().click();
    h.run_steps(3);
    assert_eq!(main(&mut h).patient_add.edit.as_ref().unwrap().guardian_lines, ["Gail (m)"]);
    let g = db.rows("SELECT PatNumGuardian,Relationship,IsGuardian FROM guardian WHERE PatNumChild = 9871", ()).unwrap();
    assert_eq!((g[0][0].as_i64(), g[0][1].as_i64(), g[0][2].as_i64()), (9870, 1, 1), "24.3's Mother is 1");
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(3);
    assert!(main(&mut h).patient_add.edit.is_none());
    let left = db.rows("SELECT COUNT(*) FROM guardian WHERE PatNumChild = 9871", ()).unwrap()[0][0].as_i64();
    assert_eq!(left, 0, "Cancel puts the family's relationships back");
}
