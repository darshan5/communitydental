//! Kittest for the smaller Setup windows (Patient Field Defs, Questionnaire, Computers, Claim Forms, Pay Plan
//! Templates). Declared as a child module of crates/cd-app/src/app/setup_misc.rs so it can see the windows' state.
//! Runs on cdtest and puts back what it changes, also when it fails part way: the rows it added, the renamed-fields
//! preference, its log entries (with their hashes) and its signals.
use super::*;
use super::super::{App, Screen};
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-misc");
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
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn notice(h: &mut Ui) -> Option<String> {
    main(h).setup_misc.notice.clone()
}

fn db() -> Option<cd_db::Db> {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).ok()
}

struct Restore {
    max: Vec<(&'static str, &'static str, i64)>,
    max_log: i64,
    max_sig: i64,
    renamed: String,
}

impl Restore {
    fn new() -> Self {
        let mut db = db().unwrap();
        let n = |db: &mut cd_db::Db, sql: &str| db.rows(sql, ()).unwrap()[0][0].as_i64();
        let mut max = vec![];
        for (t, k) in [("patfielddef", "PatFieldDefNum"), ("patfieldpickitem", "PatFieldPickItemNum"), ("questiondef", "QuestionDefNum"), ("payplantemplate", "PayPlanTemplateNum")] {
            max.push((t, k, n(&mut db, &format!("SELECT IFNULL(MAX({k}),0) FROM {t}"))));
        }
        Restore {
            max,
            max_log: n(&mut db, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            max_sig: n(&mut db, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
            renamed: db.pref("DisplayRenamedPatFields").unwrap().unwrap_or_default(),
        }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let Some(mut db) = db() else { return };
        for (t, k, m) in &self.max {
            let _ = db.execute(&format!("DELETE FROM {t} WHERE {k}>{m}"), ());
        }
        let _ = db.execute("UPDATE preference SET ValueString=? WHERE PrefName='DisplayRenamedPatFields'", (self.renamed.clone(),));
        let _ = db.execute(
            &format!(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.PermType=8 AND l.LogText IN ('Patient Field Defs','Questionnaire','Computers','Pay Plan Templates')",
                self.max_log
            ),
            (),
        );
        let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (5,37)", self.max_sig), ());
    }
}

#[test]
fn setup_misc_windows() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let r = Restore::new();
    let mut h = started();
    // Patient Field Defs: add a pick list field; a blank list is refused, then an item makes it saveable.
    let w = main(&mut h).session.pat_field_defs_open().unwrap();
    let start = w.defs.len();
    main(&mut h).setup_misc.defs = Some(DefsWin { w, sel: None });
    h.run_steps(3);
    assert!(h.query_all_by_label("Patient Field Defs").count() >= 1);
    press(&mut h, "Add");
    assert!(main(&mut h).setup_misc.def_edit.is_some(), "the edit window");
    {
        let e = &mut main(&mut h).setup_misc.def_edit.as_mut().unwrap().e;
        e.name = "Zz Kit Field".into();
        e.field_type = cd_model::PatFieldType::PickList;
    }
    h.run_steps(3);
    press(&mut h, "Save");
    assert_eq!(notice(&mut h).as_deref(), Some("List cannot be blank."));
    press(&mut h, "OK");
    // The pick list's Add (the first Add on screen is the list window's, the last the edit window's).
    let adds = h.query_all_by_role_and_label(Role::Button, "Add").count();
    assert!(adds >= 2);
    press(&mut h, "Add");
    assert!(main(&mut h).setup_misc.pick.is_some(), "the pick item window");
    main(&mut h).setup_misc.pick.as_mut().unwrap().name = "Zz One".into();
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(main(&mut h).setup_misc.pick.is_none());
    assert_eq!(main(&mut h).setup_misc.def_edit.as_ref().unwrap().e.picks.len(), 1);
    press(&mut h, "Save");
    assert!(main(&mut h).setup_misc.def_edit.is_none(), "saved");
    assert_eq!(main(&mut h).setup_misc.defs.as_ref().unwrap().w.defs.len(), start + 1);
    // Renaming to an existing name is refused.
    let d = main(&mut h).setup_misc.defs.as_ref().unwrap().w.defs.last().unwrap().clone();
    let mut e = main(&mut h).session.pat_field_def_edit_open(d.clone(), false);
    e.name = "CareCredit Available Credit".into();
    assert_eq!(main(&mut h).session.pat_field_def_save(&mut e).unwrap_err().0, "Field name currently being used.");
    // Delete through the window and its question.
    let e = main(&mut h).session.pat_field_def_edit_open(d, false);
    main(&mut h).setup_misc.def_edit = Some(DefEditWin { e, sel: vec![] });
    h.run_steps(3);
    press(&mut h, "Delete");
    assert_eq!(main(&mut h).setup_misc.ask, Some(Ask::DeleteDef));
    press(&mut h, "OK");
    assert!(main(&mut h).setup_misc.def_edit.is_none());
    assert_eq!(main(&mut h).setup_misc.defs.as_ref().unwrap().w.defs.len(), start);
    press(&mut h, "Close");
    assert!(main(&mut h).setup_misc.defs.is_none());
    let logs = one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='Patient Field Defs'", r.max_log));
    let sigs = one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=37", r.max_sig));
    assert_eq!((logs.as_str(), sigs.as_str()), ("1", "1"));

    // Questionnaire: Up with nothing selected, then add a question.
    let list = main(&mut h).session.question_defs_open().unwrap();
    main(&mut h).setup_misc.questions = Some(QuestWin { list, sel: None });
    h.run_steps(3);
    press(&mut h, "Up");
    assert_eq!(notice(&mut h).as_deref(), Some("Please select an item first."));
    press(&mut h, "OK");
    press(&mut h, "Add");
    main(&mut h).setup_misc.quest_edit.as_mut().unwrap().text = "Zz Kit question".into();
    h.run_steps(2);
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_misc.questions.as_ref().unwrap().list.last().unwrap().description, "Zz Kit question");
    press(&mut h, "Close");

    // Pay Plan Templates: 24.3's checks, then a saved template.
    let list = main(&mut h).session.pay_plan_templates_open().unwrap();
    main(&mut h).setup_misc.templates = Some(TplWin { list, show_hidden: false, sel: None });
    h.run_steps(3);
    press(&mut h, "Add");
    {
        let e = main(&mut h).setup_misc.tpl_edit.as_mut().unwrap();
        e.set_payment_count("6".into());
        e.period_payment = "20".into();
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert_eq!(notice(&mut h).as_deref(), Some("Please enter a name first.\r\nYou can not have values for both Payment Amount and Number of Payments."));
    press(&mut h, "OK");
    {
        let e = main(&mut h).setup_misc.tpl_edit.as_mut().unwrap();
        e.name = "Zz Kit Plan".into();
        e.period_payment.clear();
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(main(&mut h).setup_misc.tpl_edit.is_none());
    assert_eq!(one(&mut h, "SELECT CONCAT(NumberOfPayments,'/',ChargeFrequency) FROM payplantemplate WHERE PayPlanTemplateName='Zz Kit Plan'"), "6/3");
    press(&mut h, "Close");

    // Computers opens with this database's computers; Claim Forms is refused when files are kept in the database.
    let w = main(&mut h).session.computers_open().unwrap();
    assert!(!w.computers.is_empty());
    main(&mut h).setup_misc.computers = Some(CompWin { w, sel: None });
    h.run_steps(3);
    assert!(h.query_by_label("Reset Zoom").is_some());
    press(&mut h, "Reset Zoom");
    assert_eq!(notice(&mut h).as_deref(), Some("You must select a computer name first."));
    press(&mut h, "OK");
    press(&mut h, "Close");
    assert!(main(&mut h).setup_misc.computers.is_none());
    if one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='AtoZfolderUsed'") == "0" {
        assert_eq!(main(&mut h).session.claim_forms_open().unwrap_err().0, "Claim Forms feature is unavailable when data path A to Z folder is disabled.");
    }
    drop(h);
    drop(r);
}
