//! The Account module's Communications Log and Ins Rem label, and the Family module's Add Insurance with the insurance
//! plan window's patient plan part, on cdtest with patients of our own (9604 and 9605 named Zzaikt). Everything the
//! test adds (the plan, subscription, patient plan, carrier, benefits and their entries) is removed afterwards, also
//! when it fails.
use super::super::shell::{Main, Module};
use super::super::{App, Screen};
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
fn press(h: &mut Ui, label: &str) {
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

/// The rows the test made, by key: everything above the counters read at the start that belongs to our patients.
struct Guard {
    max: Vec<(&'static str, &'static str, i64)>,
}
impl Guard {
    fn m(&self, t: &str) -> i64 {
        self.max.iter().find(|x| x.0 == t).map_or(0, |x| x.2)
    }
    fn clean(&self) {
        let mut db = Db::connect(&settings()).unwrap();
        let plans: Vec<String> = db.rows("SELECT DISTINCT s.PlanNum FROM inssub s WHERE s.Subscriber IN (9604,9605)", ()).unwrap().iter().map(|r| r[0].as_i64().to_string()).collect();
        let pl = if plans.is_empty() { "0".to_string() } else { plans.join(",") };
        let (mp, ms, mpp, mc) = (self.m("insplan"), self.m("inssub"), self.m("patplan"), self.m("carrier"));
        for sql in [
            format!("DELETE FROM benefit WHERE PlanNum IN ({pl}) AND PlanNum > {mp}"),
            format!("DELETE FROM insverify WHERE (VerifyType=1 AND FKey IN ({pl}) AND FKey > {mp}) OR (VerifyType=2 AND FKey IN (SELECT PatPlanNum FROM patplan WHERE PatNum IN (9604,9605)))"),
            format!("DELETE FROM inseditlog WHERE InsEditLogNum > {} AND ((LogType IN (0,2) AND (FKey IN ({pl}) OR ParentKey IN ({pl}))) OR (LogType=1 AND FKey > {mc} AND Description LIKE '%Zzaikt%'))", self.m("inseditlog")),
            format!("DELETE FROM inseditpatlog WHERE InsEditPatLogNum > {} AND ((LogType=1 AND FKey > {ms}) OR (LogType=0 AND FKey > {mpp}))", self.m("inseditpatlog")),
            "DELETE FROM claimproc WHERE PatNum IN (9604,9605)".to_string(),
            "DELETE FROM patplan WHERE PatNum IN (9604,9605)".to_string(),
            format!("DELETE FROM inssub WHERE Subscriber IN (9604,9605) AND InsSubNum > {ms}"),
            format!("DELETE FROM insplan WHERE PlanNum IN ({pl}) AND PlanNum > {mp}"),
            format!("DELETE FROM carrier WHERE CarrierNum > {mc} AND CarrierName LIKE 'Zzaikt%'"),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > {} AND (l.PatNum IN (9604,9605) OR l.LogText LIKE '%Zzaikt%')", self.m("securitylog")),
            "DELETE FROM commlog WHERE PatNum IN (9604,9605)".to_string(),
            "DELETE FROM treatplan WHERE PatNum IN (9604,9605)".to_string(),
            "DELETE FROM patient WHERE PatNum IN (9604,9605) AND LName='Zzaikt'".to_string(),
        ] {
            let _ = db.execute(&sql, ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn account_comm_and_add_insurance() {
    let mut db = Db::connect(&settings()).unwrap();
    let mut max = vec![];
    for (t, k) in [("insplan", "PlanNum"), ("inssub", "InsSubNum"), ("patplan", "PatPlanNum"), ("carrier", "CarrierNum"), ("inseditlog", "InsEditLogNum"), ("inseditpatlog", "InsEditPatLogNum"), ("securitylog", "SecurityLogNum")] {
        let m = db.rows(&format!("SELECT IFNULL(MAX({k}),0) FROM {t}"), ()).unwrap()[0][0].as_i64();
        max.push((t, k, m));
    }
    let g = Guard { max };
    g.clean();
    for sql in [
        "INSERT INTO patient (PatNum,LName,FName,Guarantor,PriProv,PatStatus,Birthdate,HasIns,MedicaidID) VALUES (9604,'Zzaikt','Ann',9604,1,0,'1980-01-02','','MK9604'),(9605,'Zzaikt','Bob',9604,1,0,'2012-01-02','','')",
        "INSERT INTO commlog (PatNum,CommDateTime,CommType,Note,Mode_,SentOrReceived,UserNum,CommSource,ProgramNum,DateTimeEnd) VALUES (9604,'2026-02-01 10:00:00',239,'Zzaikt own note',3,1,1,0,0,'0001-01-01'),(9605,'2026-02-02 00:00:00',239,'Zzaikt member note',0,0,1,0,0,'0001-01-01')",
    ] {
        db.execute(sql, ()).unwrap();
    }
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-acct-ins");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 900.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);

    // The Account module: the Communications Log with the family's entries shown, the Ins Rem label.
    main(&mut h).select_patient_num(9604).unwrap();
    main(&mut h).switch_module(Module::Account).unwrap();
    h.run_steps(6);
    assert!(h.query_all_by_label("Communications Log").next().is_some(), "the commlog grid");
    assert!(h.query_all_by_label("Zzaikt own note").next().is_some(), "the patient's commlog");
    let fam_on = main(&mut h).account.as_ref().unwrap().show_fam_comm;
    assert_eq!(h.query_all_by_label("Zzaikt member note").next().is_some(), fam_on, "the member's commlog follows Show Family Comm Entries");
    assert!(h.query_all_by_label_contains("Rem").next().is_some(), "the Ins Rem label");

    // Add Insurance from the Family module: the patient is the subscriber and has no plans, so a new plan opens.
    main(&mut h).switch_module(Module::Family).unwrap();
    h.run_steps(4);
    press(&mut h, "Add Insurance");
    assert!(h.query_all_by_label("Is this patient the subscriber?").next().is_some());
    press(&mut h, "Yes");
    h.run_steps(6);
    let pp = main(&mut h).fam_tools.ins.win.as_ref().and_then(|w| w.pp.as_ref()).map(|p| (p.pat_plan.pat_plan_num, p.subscriber_id.clone(), p.relationship)).expect("the plan window with the patient part");
    assert_eq!(pp.1, "MK9604", "the subscriber ID starts as the Medicaid ID");
    assert_eq!(pp.2, Some(0), "Self");
    assert_eq!(one(&mut h, &format!("SELECT Ordinal, Relationship, PatNum FROM patplan WHERE PatPlanNum={}", pp.0)), "1|0|9604");
    {
        let w = main(&mut h).fam_tools.ins.win.as_mut().unwrap();
        w.e.car.name = "Zzaikt Carrier".into();
        w.pp.as_mut().unwrap().pat_id = "KT1".into();
    }
    press(&mut h, "Save");
    h.run_steps(6);
    assert!(main(&mut h).fam_tools.ins.win.is_none(), "Save closed the window");
    assert_eq!(one(&mut h, &format!("SELECT PatID FROM patplan WHERE PatPlanNum={}", pp.0)), "KT1");
    assert_eq!(one(&mut h, "SELECT HasIns FROM patient WHERE PatNum=9604"), "I");
    assert_eq!(one(&mut h, "SELECT c.CarrierName FROM patplan p JOIN inssub s ON s.InsSubNum=p.InsSubNum JOIN insplan i ON i.PlanNum=s.PlanNum JOIN carrier c ON c.CarrierNum=i.CarrierNum WHERE p.PatNum=9604"), "Zzaikt Carrier");
    assert!(one(&mut h, "SELECT LogText FROM securitylog WHERE PatNum=9604 AND PermType=128 ORDER BY SecurityLogNum DESC LIMIT 1").starts_with("Inserted new PatPlan for patient. InsPlanNum: "));

    // Bob: not the subscriber; Ann picked; her plan picked; Cancel removes only Bob's patient plan.
    main(&mut h).select_patient_num(9605).unwrap();
    h.run_steps(4);
    press(&mut h, "Add Insurance");
    press(&mut h, "No");
    h.run_steps(2);
    h.get_all_by_label_contains("Zzaikt, Ann").last().expect("Ann in the subscriber list").click();
    h.run_steps(1);
    h.get_all_by_label_contains("Zzaikt, Ann").last().expect("Ann in the subscriber list").click();
    h.run_steps(4);
    if main(&mut h).fam_tools.ins.win.is_none() {
        // A double click is two clicks within the double-click time; pick through the state when the harness doesn't.
        main(&mut h).fam_tools.ins.step = super::super::acct_ins::Step::None;
        let subs = main(&mut h).session.fam_sub_choices(9604).unwrap();
        main(&mut h).fam_tools.ins.step = super::super::acct_ins::Step::Sub(9604, subs, Some(0));
        h.run_steps(2);
    }
    if main(&mut h).fam_tools.ins.win.is_none() {
        press(&mut h, "OK");
    }
    h.run_steps(4);
    let bob = main(&mut h).fam_tools.ins.win.as_ref().and_then(|w| w.pp.as_ref()).map(|p| (p.pat_plan.pat_plan_num, p.relationship, p.is_new_plan)).expect("Bob's plan window");
    assert_eq!(bob.1, None, "the relationship is blank for another subscriber");
    assert!(!bob.2, "Ann's plan, not a new one");
    press(&mut h, "Cancel");
    h.run_steps(4);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM patplan WHERE PatPlanNum={}", bob.0)), "0", "Cancel removed the new patient plan");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM patplan WHERE PatNum=9604"), "1", "Ann's plan stays");
    drop(h);
    drop(g);
}
