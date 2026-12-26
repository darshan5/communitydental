//! The Family toolbar on cdtest with a family of our own (patients 9744, 9745 and 9746 named Zzfamkt, and the member
//! Add makes): Set Guarantor, Delete's refusal for a guarantor with members and Delete of a member, Move to a new
//! family, and Add with the edit window's Save. Everything the test adds is removed afterwards, also when it fails.
use super::super::shell::{Main, Module};
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PATS: &str = "9744,9745,9746";

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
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

/// Removes the family, the member Add made (by name, above the patient counter at the start) and their rows.
struct Guard {
    max_pat: i64,
    /// Whether a patient note for PatNum 0 was there before (Add opens the edit window before the member has a
    /// guarantor, so the notes row for guarantor 0 is made, as in 24.3).
    note0: bool,
}
impl Guard {
    fn clean(&self) {
        let mut db = Db::connect(&settings()).unwrap();
        let added: Vec<i64> = db.rows("SELECT PatNum FROM patient WHERE LName='Zzfamkt' AND PatNum > ?", (self.max_pat,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
        let mut nums = PATS.to_string();
        for n in added {
            nums += &format!(",{n}");
        }
        for sql in [
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN ({nums})"),
            format!("DELETE FROM patientnote WHERE PatNum IN ({nums})"),
            format!("DELETE FROM ehrpatient WHERE PatNum IN ({nums})"),
            format!("DELETE FROM custreference WHERE PatNum IN ({nums})"),
            format!("DELETE FROM phonenumber WHERE PatNum IN ({nums})"),
            format!("DELETE FROM patrestriction WHERE PatNum IN ({nums})"),
            format!("DELETE FROM commoptout WHERE PatNum IN ({nums})"),
            format!("DELETE FROM patient WHERE PatNum IN ({nums}) AND LName = 'Zzfamkt'"),
        ] {
            let _ = db.execute(&sql, ());
        }
        if !self.note0 {
            let _ = db.execute("DELETE FROM patientnote WHERE PatNum = 0", ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn family_toolbar() {
    // The edit window's Save asks about required fields; the Required Fields test changes them, so these take turns.
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = Db::connect(&settings()).unwrap();
    let max_pat = db.rows("SELECT MAX(PatNum) FROM patient", ()).unwrap()[0][0].as_i64();
    let note0 = db.rows("SELECT COUNT(*) FROM patientnote WHERE PatNum = 0", ()).unwrap()[0][0].as_i64() > 0;
    let g = Guard { max_pat, note0 };
    g.clean();
    for sql in [
        "CREATE TEMPORARY TABLE tfk AS SELECT * FROM patient WHERE PatNum = 21",
        "UPDATE tfk SET PatNum=9744,Guarantor=9744,LName='Zzfamkt',FName='Gail',Preferred='',MiddleI='',Birthdate='1970-01-02',SSN='',PatStatus=0,SuperFamily=0,ChartNumber='',FamFinUrgNote='',SecurityHash=''",
        "INSERT INTO patient SELECT * FROM tfk",
        "UPDATE tfk SET PatNum=9745,FName='Hank',Birthdate='1990-03-04'",
        "INSERT INTO patient SELECT * FROM tfk",
        "UPDATE tfk SET PatNum=9746,FName='Ivy',Birthdate='2010-05-06'",
        "INSERT INTO patient SELECT * FROM tfk",
        "DROP TEMPORARY TABLE tfk",
    ] {
        db.execute(sql, ()).unwrap();
    }
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-family-tools");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    main(&mut h).select_patient_num(9745).unwrap();
    main(&mut h).switch_module(Module::Family).unwrap();
    h.run_steps(4);
    for b in ["Add", "Delete", "Set Guarantor", "Move", "Discount Plan", "Add Insurance"] {
        assert!(h.query_all_by_role_and_label(Role::Button, b).next().is_some(), "the toolbar's {b}");
    }

    // Set Guarantor: Hank heads the family.
    press(&mut h, "Set Guarantor");
    assert!(h.query_all_by_label("Make the selected patient the guarantor?").next().is_some());
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(DISTINCT Guarantor) FROM patient WHERE PatNum IN ({PATS})")), "9745");

    // Delete: the guarantor with members is refused; a member goes.
    let r = main(&mut h).session.family_delete_start(9745).unwrap();
    assert!(matches!(r, cd_core::family_tools::DeleteStart::Refuse(ref m) if m.starts_with("You cannot delete the guarantor")), "{r:?}");
    main(&mut h).select_patient_num(9746).unwrap();
    h.run_steps(4);
    press(&mut h, "Delete");
    assert!(h.query_all_by_label("Delete Patient?").next().is_some());
    press(&mut h, "OK");
    assert_eq!(one(&mut h, "SELECT PatStatus, Guarantor FROM patient WHERE PatNum=9746"), "4|9746");
    assert_eq!(main(&mut h).patient.as_ref().map(|p| p.pat_num), Some(9745), "the guarantor picked after the delete");
    assert_eq!(one(&mut h, "SELECT LogText FROM securitylog WHERE PatNum=9746 ORDER BY SecurityLogNum DESC LIMIT 1"), "Patient deleted");

    // Move Gail to a family of her own.
    main(&mut h).select_patient_num(9744).unwrap();
    h.run_steps(4);
    press(&mut h, "Move");
    assert!(h.query_all_by_label_contains("Preparing to move family member.").next().is_some());
    press(&mut h, "Yes");
    assert!(h.query_all_by_label("Create new family instead of moving to an existing family?").next().is_some());
    press(&mut h, "Yes");
    assert_eq!(one(&mut h, "SELECT Guarantor FROM patient WHERE PatNum=9744"), "9744");
    assert_eq!(one(&mut h, "SELECT LogText FROM securitylog WHERE PatNum=9744 ORDER BY SecurityLogNum DESC LIMIT 1"), "Patient moved to new family.");

    // Add a member to Hank's family: the new row waits as Deleted until Save, then joins the family.
    main(&mut h).select_patient_num(9745).unwrap();
    h.run_steps(4);
    press(&mut h, "Add");
    let new_pat = main(&mut h).patient_add.edit.as_ref().expect("the edit window for the new member").pat.pat_num;
    assert_eq!(one(&mut h, &format!("SELECT PatStatus, Guarantor, LName FROM patient WHERE PatNum={new_pat}")), "4|0|Zzfamkt");
    main(&mut h).patient_add.edit.as_mut().unwrap().pat.f_name = "Jo".into();
    press(&mut h, "Save");
    for _ in 0..3 {
        // Questions Save may ask (required fields, duplicates): go on with them.
        if main(&mut h).patient_add.ask.is_some() {
            press(&mut h, "OK");
        }
    }
    assert!(main(&mut h).patient_add.edit.is_none(), "the edit window closed");
    assert_eq!(one(&mut h, &format!("SELECT PatStatus, Guarantor, FName FROM patient WHERE PatNum={new_pat}")), "0|9745|Jo");
    assert_eq!(main(&mut h).patient.as_ref().map(|p| p.pat_num), Some(new_pat), "the new member picked");
    drop(h);
}
