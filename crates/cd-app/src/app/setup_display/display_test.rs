//! Kittest for Setup > Display Fields and Setup > Required Fields. Declared as a child module of
//! crates/cd-app/src/app/setup_display.rs so it can see the windows' state. Runs on cdtest and puts back what it changes
//! (also when it fails part way): the Account Module display fields, the required fields it added with their
//! conditions, the Medicaid preference, its log entries (with their hashes) and its signals.
use super::*;
use super::super::{App, Screen};
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

// Required Fields saves a preference, so these take turns with the Preferences tests, which compare the whole table.
use crate::app::setup_prefs::prefs_test::TURN;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-display");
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
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn pick(h: &mut Ui, label: &str) {
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no item {label}")).scroll_to_me();
    h.run_steps(3);
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no item {label}")).click();
    h.run_steps(3);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

fn db() -> Option<cd_db::Db> {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).ok()
}

/// Puts back what the tests change when they end.
struct Restore {
    max_log: i64,
    max_sig: i64,
    max_df: i64,
    max_rf: i64,
    max_rc: i64,
    medicaid: String,
}

impl Restore {
    fn new() -> Self {
        let mut db = db().unwrap();
        let n = |db: &mut cd_db::Db, sql: &str| db.rows(sql, ()).unwrap()[0][0].as_i64();
        let account_rows = n(&mut db, "SELECT COUNT(*) FROM displayfield WHERE Category=3");
        assert_eq!(account_rows, 0, "the test expects the Account Module on its default list");
        Restore {
            max_log: n(&mut db, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            max_sig: n(&mut db, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
            max_df: n(&mut db, "SELECT IFNULL(MAX(DisplayFieldNum),0) FROM displayfield"),
            max_rf: n(&mut db, "SELECT IFNULL(MAX(RequiredFieldNum),0) FROM requiredfield"),
            max_rc: n(&mut db, "SELECT IFNULL(MAX(RequiredFieldConditionNum),0) FROM requiredfieldcondition"),
            medicaid: db.pref("EnforceMedicaidIDLength").unwrap().unwrap_or_default(),
        }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let Some(mut db) = db() else { return };
        let _ = db.execute(&format!("DELETE FROM displayfield WHERE DisplayFieldNum>{} AND Category=3", self.max_df), ());
        let _ = db.execute(&format!("DELETE FROM requiredfieldcondition WHERE RequiredFieldConditionNum>{}", self.max_rc), ());
        let _ = db.execute(&format!("DELETE FROM requiredfield WHERE RequiredFieldNum>{}", self.max_rf), ());
        let _ = db.execute("UPDATE preference SET ValueString=? WHERE PrefName='EnforceMedicaidIDLength'", (self.medicaid.clone(),));
        let _ = db.execute(
            &format!(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.PermType=8 AND l.LogText IN ('Display Fields','Required Fields')",
                self.max_log
            ),
            (),
        );
        let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (36,65)", self.max_sig), ());
    }
}

#[test]
fn display_fields_window() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let r = Restore::new();
    let mut h = started();
    let cats = main(&mut h).session.display_field_categories().unwrap();
    main(&mut h).setup_display.cats = Some(CatsWin { cats, sel: 0 });
    h.run_steps(3);
    pick(&mut h, "Account Module");
    press(&mut h, "OK");
    assert!(main(&mut h).setup_display.fields.is_some(), "the fields window");
    // Nothing selected: 24.3's message.
    press(&mut h, "<");
    assert_eq!(main(&mut h).setup_display.notice.as_deref(), Some("Please select an item in the list on the right first."));
    press(&mut h, "OK");
    pick(&mut h, "Signed, 60");
    press(&mut h, "<");
    assert_eq!(main(&mut h).setup_display.fields.as_ref().unwrap().w.showing.last().unwrap().internal_name, "Signed");
    // A width out of range in the field window.
    let row = main(&mut h).setup_display.fields.as_ref().unwrap().w.showing.len() - 1;
    main(&mut h).setup_display.field_edit = Some(FieldEdit { row, internal: "Signed".into(), description: "Sig".into(), over: String::new(), width: "0".into(), pat_field: false });
    h.run_steps(3);
    assert!(h.query_by_label("Edit Display Field").is_some());
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_display.notice.as_deref(), Some("Please fix data entry errors first."));
    press(&mut h, "OK");
    main(&mut h).setup_display.field_edit.as_mut().unwrap().width = "70".into();
    press(&mut h, "Save");
    assert!(main(&mut h).setup_display.field_edit.is_none());
    press(&mut h, "Save");
    assert!(main(&mut h).setup_display.fields.is_none(), "saved and closed");
    h.run_steps(4);
    let saved = main(&mut h).session.db.rows("SELECT InternalName, Description, ColumnWidth, ItemOrder FROM displayfield WHERE Category=3 ORDER BY ItemOrder", ()).unwrap();
    assert_eq!(saved.len(), 10);
    assert_eq!((saved[9][0].as_str(), saved[9][1].as_str(), saved[9][2].as_i64(), saved[9][3].as_i64()), ("Signed".into(), "Sig".into(), 70, 9));
    let logs = one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='Display Fields'", r.max_log));
    let sigs = one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=36", r.max_sig));
    assert_eq!((logs.as_str(), sigs.as_str()), ("1", "1"));
    // Set to Default saves no rows at all.
    let mut w = main(&mut h).session.display_fields_open(DisplayFieldCategory::AccountModule).unwrap();
    w.set_default();
    main(&mut h).session.display_fields_save(&mut w).unwrap();
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM displayfield WHERE Category=3"), "0");
    drop(h);
    drop(r);
}

#[test]
fn required_fields_window() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let r = Restore::new();
    let mut h = started();
    let used = one(&mut h, "SELECT COUNT(*) FROM requiredfield WHERE FieldName IN ('Address','MedicaidState')");
    assert_eq!(used, "0", "the test adds Address and MedicaidState");
    let w = main(&mut h).session.required_fields_open().unwrap();
    main(&mut h).setup_display.required = Some(ReqWin { w, sel: vec![], avail_sel: vec![], cond_sel: vec![] });
    h.run_steps(3);
    pick(&mut h, "Address");
    press(&mut h, ">");
    let rows = main(&mut h).setup_display.required.as_ref().unwrap().w.rows();
    let at = rows.iter().position(|x| x[0] == "Address").expect("Address is required");
    // Select it: the explanation; Add opens the condition window.
    {
        let rw = main(&mut h).setup_display.required.as_mut().unwrap();
        rw.sel = vec![at];
        let sel = rw.sel.clone();
        rw.w.select(&sel);
    }
    h.run_steps(3);
    assert!(h.query_by_label("Address cannot be blank.").is_some());
    press(&mut h, "Add");
    assert!(main(&mut h).setup_display.cond.is_some());
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_display.notice.as_deref(), Some("Please select a condition type."));
    press(&mut h, "OK");
    pick(&mut h, "Gender");
    pick(&mut h, "Female");
    pick(&mut h, "Is not");
    press(&mut h, "Save");
    assert!(main(&mut h).setup_display.cond.is_none(), "saved");
    let cond = main(&mut h).session.db.rows("SELECT c.ConditionType, c.Operator, c.ConditionValue FROM requiredfieldcondition c JOIN requiredfield f USING(RequiredFieldNum) WHERE f.FieldName='Address'", ()).unwrap();
    assert_eq!(cond.len(), 1);
    assert_eq!((cond[0][0].as_str(), cond[0][1].as_i64(), cond[0][2].as_str()), ("Gender".into(), 1, "Female".into()));
    let crow = main(&mut h).setup_display.required.as_ref().unwrap().w.condition_rows();
    assert_eq!(crow[0].cells, ["Gender".to_string(), "Is not".into(), "Female".into()]);
    // Removing a field with conditions asks; Yes deletes it and its conditions.
    press(&mut h, "<");
    h.run_steps(2);
    assert!(h.query_by_label("Do you want to delete the selected required fields and any conditions from the list?").is_some());
    press(&mut h, "Yes");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM requiredfield WHERE FieldName='Address'"), "0");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM requiredfieldcondition WHERE RequiredFieldConditionNum>{}", r.max_rc)), "0");
    // MedicaidState shows the length box; closing saves it with the Prefs signal, the RequiredFields signal and the log.
    pick(&mut h, "MedicaidState");
    press(&mut h, ">");
    let rows = main(&mut h).setup_display.required.as_ref().unwrap().w.rows();
    let at = rows.iter().position(|x| x[0] == "MedicaidState").unwrap();
    {
        let rw = main(&mut h).setup_display.required.as_mut().unwrap();
        rw.w.select(&[at]);
        assert!(rw.w.medicaid_visible);
        rw.w.medicaid_length = r.medicaid != "1";
    }
    let w = main(&mut h).setup_display.required.take().unwrap().w;
    main(&mut h).session.required_fields_close(&w).unwrap();
    let want = if r.medicaid != "1" { "1" } else { "0" };
    assert_eq!(one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='EnforceMedicaidIDLength'"), want);
    let sigs = one(&mut h, &format!("SELECT GROUP_CONCAT(IType ORDER BY SignalNum) FROM signalod WHERE SignalNum>{} AND IType IN (5,65)", r.max_sig));
    assert_eq!(sigs, "5,65");
    let logs = one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='Required Fields'", r.max_log));
    assert_eq!(logs, "1");
    // The Prefs signal is this test's own: it goes too.
    main(&mut h).session.db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType=5", r.max_sig), ()).unwrap();
    drop(h);
    drop(r);
}
