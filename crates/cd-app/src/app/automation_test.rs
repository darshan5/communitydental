//! Kittest for Setup > Automation and the automations' windows. Declared as a child module of
//! crates/cd-app/src/app/setup_automation.rs. Runs on cdtest with its own patient (9820), and every automation it makes
//! carries a condition only that patient meets (a plan ID nobody else has), so tests running at the same time never
//! see them. Everything is put back when it ends, also when it fails part way.
use super::*;
use super::super::{App, Screen};
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

const PAT: i64 = 9820;
const PLAN: &str = "9898989";

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-automation");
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
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}
fn one(db: &mut cd_db::Db, sql: &str) -> String {
    db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

/// The test patient with a subscription to a plan ID nobody else has; everything removed on drop. The subscription and
/// patient plan use free numbers below the tables' highest, because other tests' clean-ups remove rows above the
/// highest they saw when they started.
struct Guard {
    max_auto: i64,
    max_log: i64,
    max_sig: i64,
    max_comm: i64,
}

impl Guard {
    fn new() -> Self {
        let mut d = db();
        Guard::clean(&mut d, 0, i64::MAX, i64::MAX, i64::MAX);
        let n = |d: &mut cd_db::Db, sql: &str| d.rows(sql, ()).unwrap()[0][0].as_i64();
        let g = Guard {
            max_auto: n(&mut d, "SELECT IFNULL(MAX(AutomationNum),0) FROM automation"),
            max_log: n(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            max_sig: n(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
            max_comm: n(&mut d, "SELECT IFNULL(MAX(CommlogNum),0) FROM commlog"),
        };
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,Gender,BillingType,PriProv,Birthdate) VALUES ({PAT},'Zzauto','Ann',{PAT},0,1,0,1,'1980-05-05')"), ()).unwrap();
        d.execute(&format!("INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,SubscriberID,BenefitNotes,SubscNote) VALUES (8820,{PLAN},{PAT},'ZZ','','')"), ()).unwrap();
        d.execute(&format!("INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,InsSubNum,PatID) VALUES (8820,{PAT},1,8820,'')"), ()).unwrap();
        g
    }

    fn clean(d: &mut cd_db::Db, max_auto: i64, max_log: i64, max_sig: i64, max_comm: i64) {
        let autos: Vec<i64> = d
            .rows(&format!("SELECT DISTINCT a.AutomationNum FROM automation a LEFT JOIN automationcondition c ON c.AutomationNum=a.AutomationNum WHERE a.AutomationNum>{max_auto} AND (a.Description LIKE 'Zzauto%' OR a.Description='' OR c.CompareString='{PLAN}')"), ())
            .unwrap()
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        for a in autos {
            d.execute("DELETE FROM automationcondition WHERE AutomationNum=?", (a,)).unwrap();
            d.execute("DELETE FROM automation WHERE AutomationNum=?", (a,)).unwrap();
        }
        let _ = d.execute(&format!("DELETE FROM commlog WHERE PatNum={PAT} AND CommlogNum>{max_comm}"), ());
        let _ = d.execute(&format!("DELETE FROM patrestriction WHERE PatNum={PAT}"), ());
        let _ = d.execute("DELETE FROM patplan WHERE PatPlanNum=8820", ());
        let _ = d.execute("DELETE FROM inssub WHERE InsSubNum=8820", ());
        let _ = d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ());
        let _ = d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ());
        let _ = d.execute(
            &format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{max_log} AND (l.PatNum={PAT} OR (l.PermType=8 AND l.LogText='Automation'))"),
            (),
        );
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{max_sig} AND IType=49"), ());
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = db();
        Guard::clean(&mut d, self.max_auto, self.max_log, self.max_sig, self.max_comm);
    }
}

#[test]
fn automation_setup_and_triggers() {
    let g = Guard::new();
    let mut h = started();
    // Setup > Automation: the list, Add (a blank row at once), a condition first, then Save.
    main(&mut h).setup_automation_menu_open();
    h.run_steps(3);
    press(&mut h, "Add");
    let num = main(&mut h).setup_automation.edit.as_ref().expect("the automation window").saved.automation_num;
    assert!(num > g.max_auto, "inserted at once");
    // Save without a description: 24.3's message.
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_automation.notice.take().as_deref(), Some("Description not allowed to be blank."));
    h.run_steps(2);
    // A condition: Insurance Plan ID equals our plan.
    {
        let st = &mut main(&mut h).setup_automation;
        st.cond = Some(Session::automation_cond_new(num));
        let c = st.cond.as_mut().unwrap();
        c.field = 12;
        c.comparison = 1; // GreaterThan makes no sense for a plan ID
        c.text = PLAN.into();
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_automation.notice.take().as_deref(), Some("Comparison does not make sense with chosen field."));
    h.run_steps(2);
    main(&mut h).setup_automation.cond.as_mut().unwrap().comparison = 0;
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(main(&mut h).setup_automation.cond.is_none(), "{:?}", main(&mut h).setup_automation.notice);
    assert_eq!(main(&mut h).setup_automation.edit.as_ref().unwrap().conds.len(), 1);
    // PatientOpen, PopUp with a message.
    {
        let e = main(&mut h).setup_automation.edit.as_mut().unwrap();
        e.description = "Zzauto popup".into();
        e.set_trigger(3);
        let i = e.actions.iter().position(|a| *a == cd_model::AutomationAction::PopUp).unwrap();
        e.set_action(Some(i));
        e.message = "Zzauto hello".into();
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(main(&mut h).setup_automation.edit.is_none(), "{:?}", main(&mut h).setup_automation.notice);
    let mut d = db();
    assert_eq!(one(&mut d, &format!("SELECT CONCAT(Description,'|',Autotrigger,'|',AutoAction,'|',MessageContent,'|',ProcCodes) FROM automation WHERE AutomationNum={num}")), "Zzauto popup|3|4|Zzauto hello|");
    let row = main(&mut h).setup_automation.list.as_ref().unwrap().iter().find(|r| r.automation_num == num).unwrap().cells.clone();
    assert_eq!(row, ["Zzauto popup".to_string(), "PatientOpen".into(), "PopUp".into(), String::new()]);
    // Closing the list: the Automation signal and the Setup entry.
    press(&mut h, "Close");
    assert!(main(&mut h).setup_automation.list.is_none());
    assert_eq!(one(&mut d, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=49", g.max_sig)), "1");
    assert_eq!(one(&mut d, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='Automation'", g.max_log)), "1");
    // Opening the patient: the popup.
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(4);
    assert!(h.query_all_by_label("Zzauto hello").next().is_some(), "the popup");
    press(&mut h, "OK");
    assert!(main(&mut h).setup_automation.queue.is_empty());
    // A second automation on BillingTypeSet that restricts scheduling and makes a commlog, through the core.
    let s = &mut main(&mut h).session;
    let mut e = s.automation_add().unwrap();
    let num2 = e.saved.automation_num;
    let mut c = Session::automation_cond_new(num2);
    c.field = 12;
    c.text = PLAN.into();
    s.automation_cond_save(&c).unwrap();
    e.description = "Zzauto restrict".into();
    e.set_trigger(6);
    let i = e.actions.iter().position(|a| *a == cd_model::AutomationAction::PatRestrictApptSchedTrue).unwrap();
    e.set_action(Some(i));
    s.automation_save(&e).unwrap();
    let none = cd_core::automation::TriggerObj::None;
    assert!(s.automation_trigger(cd_model::EnumAutomationTrigger::BillingTypeSet, None, PAT, 0, &none).unwrap());
    assert_eq!(one(&mut d, &format!("SELECT COUNT(*) FROM patrestriction WHERE PatNum={PAT} AND PatRestrictType=1")), "1");
    let perm = cd_model::EnumPermType::PatientApptRestrict.0;
    assert_eq!(
        one(&mut d, &format!("SELECT LogText FROM securitylog WHERE SecurityLogNum>{} AND PatNum={PAT} AND PermType={perm}", g.max_log)),
        "Patient restriction type changed from False to True"
    );
    // Another patient doesn't meet the condition.
    assert!(!s.automation_trigger(cd_model::EnumAutomationTrigger::BillingTypeSet, None, 21, 0, &none).unwrap());
    drop(g);
}
