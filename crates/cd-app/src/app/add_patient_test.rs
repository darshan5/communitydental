//! Select Patient's Add Pt and Add Many: the search-first message, a new patient saved from its edit window and picked,
//! the duplicate question, Cancel marking the new row Deleted, and a family with insurance added. Runs on cdtest; every
//! row made (patients named Zzkit..., their notes, logs with hashes, plans and links) is removed afterwards, also when
//! the test fails part way.
use super::shell::Main;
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

const TABLES: [(&str, &str); 11] = [
    ("insplan", "PlanNum"),
    ("inssub", "InsSubNum"),
    ("patplan", "PatPlanNum"),
    ("benefit", "BenefitNum"),
    ("insverify", "InsVerifyNum"),
    ("inseditlog", "InsEditLogNum"),
    ("inseditpatlog", "InsEditPatLogNum"),
    ("carrier", "CarrierNum"),
    ("employer", "EmployerNum"),
    ("custreference", "CustReferenceNum"),
    ("commoptout", "CommOptOutNum"),
];

/// The maxima before the test; everything above them that the test made goes on drop.
struct Restore {
    pat: i64,
    sig: i64,
    max: Vec<i64>,
}
impl Drop for Restore {
    fn drop(&mut self) {
        let mut db = Db::connect(&settings()).unwrap();
        let p = self.pat;
        let mine = format!("SELECT PatNum FROM patient WHERE PatNum > {p} AND LName LIKE 'Zzkit%'");
        let nums: Vec<i64> = db.rows(&mine, ()).unwrap().iter().map(|r| r[0].as_i64()).collect();
        if !nums.is_empty() {
            let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            for sql in [
                format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN ({list})"),
                format!("DELETE FROM patientnote WHERE PatNum IN ({list})"),
                format!("DELETE FROM ehrpatient WHERE PatNum IN ({list})"),
                format!("DELETE FROM patrestriction WHERE PatNum IN ({list})"),
                format!("DELETE FROM deflink WHERE LinkType = 1 AND FKey IN ({list})"),
                format!("DELETE FROM patient WHERE PatNum IN ({list})"),
            ] {
                let _ = db.execute(&sql, ());
            }
        }
        // Only the rows tied to this test's patients and its Zzkit carrier: other tests make insurance rows at the
        // same time, so nothing is deleted just for being newer.
        let max = |t: &str| TABLES.iter().position(|(n, _)| *n == t).map(|i| self.max[i]).unwrap_or(i64::MAX);
        let ids = |db: &mut Db, sql: String| -> String {
            let v: Vec<String> = db.rows(&sql, ()).map(|r| r.iter().map(|x| x[0].as_i64().to_string()).collect()).unwrap_or_default();
            if v.is_empty() { "0".into() } else { v.join(",") }
        };
        let pats = if nums.is_empty() { "0".into() } else { nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",") };
        let carriers = ids(&mut db, format!("SELECT CarrierNum FROM carrier WHERE CarrierNum > {} AND CarrierName LIKE 'Zzkit%'", max("carrier")));
        let employers = ids(&mut db, format!("SELECT EmployerNum FROM employer WHERE EmployerNum > {} AND EmpName LIKE 'Zzkit%'", max("employer")));
        let subs = ids(&mut db, format!("SELECT InsSubNum FROM inssub WHERE InsSubNum > {} AND Subscriber IN ({pats})", max("inssub")));
        let patplans = ids(&mut db, format!("SELECT PatPlanNum FROM patplan WHERE PatPlanNum > {} AND PatNum IN ({pats})", max("patplan")));
        let plans = ids(&mut db, format!("SELECT PlanNum FROM insplan WHERE PlanNum > {} AND (CarrierNum IN ({carriers}) OR PlanNum IN (SELECT PlanNum FROM inssub WHERE InsSubNum IN ({subs})))", max("insplan")));
        let benefits = ids(&mut db, format!("SELECT BenefitNum FROM benefit WHERE BenefitNum > {} AND (PlanNum IN ({plans}) OR PatPlanNum IN ({patplans}))", max("benefit")));
        for sql in [
            format!("DELETE FROM insverify WHERE InsVerifyNum > {} AND ((VerifyType = 1 AND FKey IN ({patplans})) OR (VerifyType = 2 AND FKey IN ({plans})))", max("insverify")),
            format!("DELETE FROM inseditlog WHERE InsEditLogNum > {} AND (FKey IN ({plans}) OR FKey IN ({carriers}) OR FKey IN ({employers}) OR FKey IN ({benefits}) OR ParentKey IN ({plans}))", max("inseditlog")),
            format!("DELETE FROM inseditpatlog WHERE InsEditPatLogNum > {} AND (FKey IN ({patplans}) OR FKey IN ({subs}) OR ParentKey IN ({plans}))", max("inseditpatlog")),
            format!("DELETE FROM benefit WHERE BenefitNum IN ({benefits})"),
            format!("DELETE FROM patplan WHERE PatPlanNum IN ({patplans})"),
            format!("DELETE FROM inssub WHERE InsSubNum IN ({subs})"),
            format!("DELETE FROM insplan WHERE PlanNum IN ({plans})"),
            format!("DELETE FROM carrier WHERE CarrierNum IN ({carriers})"),
            format!("DELETE FROM employer WHERE EmployerNum IN ({employers})"),
            format!("DELETE FROM custreference WHERE CustReferenceNum > {} AND PatNum IN ({pats})", max("custreference")),
            format!("DELETE FROM commoptout WHERE CommOptOutNum > {} AND PatNum IN ({pats})", max("commoptout")),
        ] {
            let _ = db.execute(&sql, ());
        }
        let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum > {} AND IType = 44 AND FKey = 0", self.sig), ());
    }
}

fn open_find(h: &mut Ui) {
    h.get_by_role_and_label(Role::Button, "Select Patient").click();
    h.run_steps(4);
}
fn type_last(h: &mut Ui, text: &str) {
    h.get_by_role_and_label(Role::TextInput, "Last Name").focus();
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, "Last Name").type_text(text);
    h.run_steps(4);
}
/// The top window's button when the one under it has the same button.
fn click_last(h: &mut Ui, label: &str) {
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap().click();
}
fn message(h: &mut Ui) -> Option<String> {
    h.state().message.as_ref().map(|m| m.0.clone())
}

#[test]
fn add_pt_and_add_many() {
    // Save asks about required fields first; the Required Fields test adds some while it runs, so these take turns.
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = Db::connect(&settings()).unwrap();
    let max1 = |db: &mut Db, t: &str, k: &str| db.rows(&format!("SELECT IFNULL(MAX({k}),0) FROM {t}"), ()).unwrap()[0][0].as_i64();
    let restore = Restore {
        pat: max1(&mut db, "patient", "PatNum"),
        sig: max1(&mut db, "signalod", "SignalNum"),
        max: TABLES.iter().map(|(t, k)| max1(&mut db, t, k)).collect(),
    };
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-add-patient");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    main(&mut h).patient = None;

    // Nothing searched yet: Add Pt says to search first.
    open_find(&mut h);
    h.get_by_role_and_label(Role::Button, "Add Pt").click();
    h.run_steps(3);
    assert!(message(&mut h).unwrap_or_default().starts_with("Not allowed to add a new patient until you have done a search"));
    h.state_mut().message = None;

    // Add Pt: the new row, the edit window, Save picks the patient.
    type_last(&mut h, "zzkitap");
    h.get_by_role_and_label(Role::Button, "Add Pt").click();
    h.run_steps(4);
    assert!(h.query_by_label("Edit Patient Information").is_some());
    let num = main(&mut h).patient_add.edit.as_ref().unwrap().pat.pat_num;
    let status = db.rows("SELECT PatStatus FROM patient WHERE PatNum = ?", (num,)).unwrap()[0][0].as_i64();
    assert_eq!(status, 4, "Deleted until saved");
    {
        let e = main(&mut h).patient_add.edit.as_mut().unwrap();
        e.pat.f_name = "Ann".into();
        e.pat.city = "Testville".into();
        e.birthdate = "3/4/1990".into();
    }
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(5);
    assert!(main(&mut h).patient_add.edit.is_none(), "{:?}", message(&mut h));
    assert!(main(&mut h).find.is_none(), "Select Patient closed");
    assert_eq!(main(&mut h).patient.as_ref().map(|p| p.pat_num), Some(num));
    let r = db.rows("SELECT LName,FName,PatStatus,City,Guarantor FROM patient WHERE PatNum = ?", (num,)).unwrap();
    assert_eq!((r[0][0].as_str(), r[0][1].as_str(), r[0][2].as_i64(), r[0][3].as_str(), r[0][4].as_i64()), ("Zzkitap".to_string(), "Ann".to_string(), 0, "Testville".to_string(), num));
    let logs = db.rows("SELECT LogText FROM securitylog WHERE PatNum = ? AND PermType = 106", (num,)).unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0][0].as_str(), "Created from Select Patient window.");

    // The same name again: the duplicate question; Cancel the question, then the window marks the row Deleted.
    open_find(&mut h);
    type_last(&mut h, "zzkitap");
    h.get_by_role_and_label(Role::Button, "Add Pt").click();
    h.run_steps(4);
    let num2 = main(&mut h).patient_add.edit.as_ref().unwrap().pat.pat_num;
    main(&mut h).patient_add.edit.as_mut().unwrap().pat.f_name = "Ann".into();
    main(&mut h).patient_add.edit.as_mut().unwrap().birthdate = "3/4/1990".into();
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(4);
    assert!(h.query_by_label("This patient might already exist.  Continue anyway?").is_some());
    click_last(&mut h, "Cancel");
    h.run_steps(3);
    assert!(main(&mut h).patient_add.edit.is_some(), "still editing");
    click_last(&mut h, "Cancel");
    h.run_steps(3);
    assert!(main(&mut h).patient_add.edit.is_none());
    assert!(main(&mut h).find.is_some(), "back to Select Patient");
    assert_eq!(db.rows("SELECT PatStatus FROM patient WHERE PatNum = ?", (num2,)).unwrap()[0][0].as_i64(), 4);
    let canceled = db.rows("SELECT COUNT(*) FROM securitylog WHERE PatNum = ? AND LogText = 'Canceled creating new patient. Deleting patient record.'", (num2,)).unwrap();
    assert_eq!(canceled[0][0].as_i64(), 1);

    // Add Many: the guarantor from the search, a spouse whose last name follows, insurance for both.
    let find = main(&mut h).find.as_mut().unwrap();
    find.l_name = "zzkitam".into();
    h.get_by_role_and_label(Role::Button, "Add Many").click();
    h.run_steps(4);
    assert!(h.query_by_label("Add Family").is_some());
    {
        let f = main(&mut h).patient_add.family.as_mut().unwrap();
        assert_eq!(f.m[0].l_name, "Zzkitam", "first letter in capitals");
        f.m[0].f_name = "Gus".into();
        f.f_name_changed(0);
        f.m[1].f_name = "Hal".into();
        f.f_name_changed(1);
        assert_eq!(f.m[1].l_name, "Zzkitam", "the spouse takes the guarantor's last name");
        f.ins[0].carrier = "Zzkit Carrier".into();
    }
    // Insurance half filled in: refused.
    // The window settles its size with the boxes changed above before Save is pressed.
    h.run_steps(10);
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(3);
    assert_eq!(message(&mut h).as_deref(), Some("Subscriber, Subscriber ID, and Carrier are all required fields if adding insurance."));
    h.state_mut().message = None;
    {
        let f = main(&mut h).patient_add.family.as_mut().unwrap();
        f.ins[0].subscriber = 1;
        f.ins[0].subscriber_id = "ZZKIT1".into();
        f.m[0].ins1 = true;
        f.ins_check1(0);
        assert!(f.m[1].ins1, "the spouse follows the guarantor's box");
    }
    h.run_steps(10);
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(5);
    assert!(main(&mut h).patient_add.family.is_none(), "{:?}", message(&mut h));
    assert_eq!(main(&mut h).info.as_deref(), Some("Done"));
    let guar = main(&mut h).patient.as_ref().map(|p| p.pat_num).unwrap();
    let fam = db.rows("SELECT FName,Guarantor,HasIns FROM patient WHERE Guarantor = ? ORDER BY PatNum", (guar,)).unwrap();
    assert_eq!(fam.iter().map(|r| (r[0].as_str().to_string(), r[2].as_str().to_string())).collect::<Vec<_>>(), vec![("Gus".into(), "I".into()), ("Hal".into(), "I".into())]);
    let plans = db.rows("SELECT pp.Ordinal,pp.Relationship FROM patplan pp JOIN patient p USING(PatNum) WHERE p.Guarantor = ? ORDER BY pp.PatNum", (guar,)).unwrap();
    assert_eq!(plans.iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect::<Vec<_>>(), vec![(1, 0), (1, 1)], "self, then spouse");
    drop(h);
    drop(restore);
    let left = db.rows("SELECT COUNT(*) FROM patient WHERE LName LIKE 'Zzkit%'", ()).unwrap()[0][0].as_i64();
    assert_eq!(left, 0);
}
