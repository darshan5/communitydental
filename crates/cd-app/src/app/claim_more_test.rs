//! Making claims with 24.3's NoBillIns notice and $0 procedure question (ClaimZeroDollarProcBehavior Warn, put back after),
//! and Delete's question for a claim attached to an ERA, on a test patient of our own (9845) with primary and secondary
//! insurance and three completed procedures (one $0, one marked NoBillIns for the primary). Everything the test adds is
//! removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9845;
const PROCS: [i64; 3] = [995944, 995945, 995946];

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-claim-more");
    app.connect(settings());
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
    // A dialog that has just opened takes a few frames before it takes clicks.
    h.run_steps(10);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}

struct Guard {
    pref: String,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let pref = d.pref("ClaimZeroDollarProcBehavior").unwrap().unwrap_or_default();
        let g = Guard { pref };
        g.clean();
        // Copies of an existing patient, subscriber, patient plan, procedure and estimate, with our own keys.
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9845,Guarantor=9845,LName='Zzclaimkit',FName='Kit',SuperFamily=0",
            "INSERT INTO patient SELECT * FROM kp",
            "CREATE TEMPORARY TABLE ks AS SELECT * FROM inssub WHERE InsSubNum=7",
            "UPDATE ks SET InsSubNum=9802,PlanNum=12,Subscriber=9845,SubscriberID='ZZ9802'",
            "INSERT INTO inssub SELECT * FROM ks",
            "UPDATE ks SET InsSubNum=9803,PlanNum=13,SubscriberID='ZZ9803'",
            "INSERT INTO inssub SELECT * FROM ks",
            "CREATE TEMPORARY TABLE kpp AS SELECT * FROM patplan WHERE PatPlanNum=20",
            "UPDATE kpp SET PatPlanNum=9802,PatNum=9845,Ordinal=1,Relationship=0,InsSubNum=9802",
            "INSERT INTO patplan SELECT * FROM kpp",
            "UPDATE kpp SET PatPlanNum=9803,Ordinal=2,InsSubNum=9803",
            "INSERT INTO patplan SELECT * FROM kpp",
            "CREATE TEMPORARY TABLE kpr AS SELECT * FROM procedurelog WHERE ProcNum=21",
            "UPDATE kpr SET ProcNum=995944,PatNum=9845,CodeNum=1,ProcFee=100,ProcStatus=2,ProcDate='2026-12-01',ToothNum='3',Surf='O',AptNum=0,PlannedAptNum=0,ProvNum=1,ClinicNum=0",
            "INSERT INTO procedurelog SELECT * FROM kpr",
            "UPDATE kpr SET ProcNum=995945,CodeNum=5,ProcFee=0,ToothNum='8',Surf='M'",
            "INSERT INTO procedurelog SELECT * FROM kpr",
            "UPDATE kpr SET ProcNum=995946,CodeNum=2,ProcFee=120,ToothNum='14',Surf='MO'",
            "INSERT INTO procedurelog SELECT * FROM kpr",
            "CREATE TEMPORARY TABLE kc AS SELECT * FROM claimproc WHERE ClaimProcNum=16",
            "UPDATE kc SET ClaimProcNum=998955,ProcNum=995944,PatNum=9845,PlanNum=12,InsSubNum=9802,Status=6,NoBillIns=0,ClaimNum=0,ProcDate='2026-12-01',DateCP='2026-12-01',ProvNum=1,ClinicNum=0,ClaimPaymentNum=0,InsPayAmt=0,WriteOff=0,AllowedOverride=-1",
            "INSERT INTO claimproc SELECT * FROM kc",
            "UPDATE kc SET ClaimProcNum=998956,PlanNum=13,InsSubNum=9803",
            "INSERT INTO claimproc SELECT * FROM kc",
            "UPDATE kc SET ClaimProcNum=998957,ProcNum=995945,PlanNum=12,InsSubNum=9802",
            "INSERT INTO claimproc SELECT * FROM kc",
            "UPDATE kc SET ClaimProcNum=998958,PlanNum=13,InsSubNum=9803",
            "INSERT INTO claimproc SELECT * FROM kc",
            "UPDATE kc SET ClaimProcNum=998959,ProcNum=995946,PlanNum=12,InsSubNum=9802,NoBillIns=1",
            "INSERT INTO claimproc SELECT * FROM kc",
            "UPDATE kc SET ClaimProcNum=998960,PlanNum=13,InsSubNum=9803,NoBillIns=0",
            "INSERT INTO claimproc SELECT * FROM kc",
            "UPDATE preference SET ValueString='1' WHERE PrefName='ClaimZeroDollarProcBehavior'",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM etrans835attach WHERE ClaimNum IN (SELECT ClaimNum FROM claim WHERE PatNum=9845)",
            "DELETE FROM claimtracking WHERE ClaimNum IN (SELECT ClaimNum FROM claim WHERE PatNum=9845)",
            "DELETE FROM claimsnapshot WHERE ProcNum BETWEEN 995944 AND 995946",
            "DELETE FROM procmultivisit WHERE PatNum=9845",
            "DELETE FROM claimproc WHERE PatNum=9845",
            "DELETE FROM claim WHERE PatNum=9845",
            "DELETE FROM procedurelog WHERE PatNum=9845",
            "DELETE FROM patplan WHERE PatNum=9845",
            "DELETE FROM inssub WHERE InsSubNum IN (9802,9803)",
            "DELETE FROM patientnote WHERE PatNum=9845",
            "DELETE FROM patient WHERE PatNum=9845",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9845",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='ClaimZeroDollarProcBehavior'", (self.pref.clone(),));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

fn claims(h: &mut Ui) -> Vec<(i64, String)> {
    main(h).session.db.rows("SELECT ClaimNum,ClaimType FROM claim WHERE PatNum=9845 ORDER BY ClaimNum", ()).unwrap().iter().map(|r| (r[0].as_i64(), r[1].as_str().to_string())).collect()
}

#[test]
fn claim_notice_zero_question_and_era_delete() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    // New claim: the NoBillIns notice and the $0 question come before anything is written; Cancel makes no claim.
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).new_claim(PAT, PROCS.to_vec()).unwrap();
    h.run_steps(3);
    {
        let p = main(&mut h).claim_create.as_ref().expect("the question");
        assert_eq!(p.question, "You are about to make a primary claim that will include a $0 procedure.  Continue?");
        assert_eq!(p.notices.len(), 1);
        assert!(p.notices[0].starts_with("The following procedures were marked as NoBillIns. They will be excluded from the primary claim.\r\nT4538 Tth 14  - "), "{:?}", p.notices);
    }
    press(&mut h, "Cancel");
    assert!(main(&mut h).claim_create.is_none());
    assert!(main(&mut h).info.is_none(), "the notice shows once, with the question");
    assert!(claims(&mut h).is_empty(), "Cancel made no claim");
    assert!(main(&mut h).claim.is_none());
    // OK: the primary claim is made without the NoBillIns procedure, and its window opens.
    main(&mut h).new_claim(PAT, PROCS.to_vec()).unwrap();
    h.run_steps(3);
    press(&mut h, "OK");
    let made = claims(&mut h);
    assert_eq!(made.len(), 1, "{made:?}");
    assert_eq!(made[0].1, "P");
    let on_claim: Vec<i64> = main(&mut h).session.db.rows("SELECT ProcNum FROM claimproc WHERE ClaimNum=? ORDER BY ProcNum", (made[0].0,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    assert_eq!(on_claim, vec![995944, 995945], "the NoBillIns procedure is left off");
    assert!(main(&mut h).claim.is_some(), "the claim window");
    // Saved, the secondary claim follows with its own question; OK makes it.
    main(&mut h).claim.as_mut().unwrap().fields.status = "W".into();
    press(&mut h, "Save");
    h.run_steps(4);
    if main(&mut h).claim_create.is_some() {
        assert_eq!(main(&mut h).claim_create.as_ref().unwrap().question, "You are about to make a secondary claim that will include a $0 procedure.  Continue?");
        press(&mut h, "OK");
    }
    let made = claims(&mut h);
    assert_eq!(made.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), vec!["P", "S"], "{:?} {:?}", made, main(&mut h).info);
    // Delete on a claim attached to an ERA: 24.3's question, and the attachment goes with the claim.
    let primary = made[0].0;
    main(&mut h).session.db.execute("INSERT INTO etrans835attach (EtransNum,ClaimNum,ClpSegmentIndex,DateTimeEntry) VALUES (0,?,1,NOW())", (primary,)).unwrap();
    main(&mut h).info = None;
    main(&mut h).edit_claim(primary).unwrap();
    h.run_steps(3);
    press(&mut h, "Delete");
    let q = main(&mut h).claim.as_ref().unwrap().confirm.unwrap();
    assert!(q.starts_with("This claim is attached to at least one ERA.\r\nDeleting the claim will unassociate this claim from the ERA\r\n"), "{q}");
    press(&mut h, "OK");
    assert!(claims(&mut h).iter().all(|c| c.0 != primary), "deleted");
    let left = main(&mut h).session.db.rows("SELECT COUNT(*) FROM etrans835attach WHERE ClaimNum=?", (primary,)).unwrap()[0][0].as_i64();
    assert_eq!(left, 0, "the ERA attachment went with it");
}

#[test]
fn claim_place_of_service_and_multi_visit_in_process() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    // 995944 is complete and 995945 treatment planned in one multi-visit group, so the group is in process.
    main(&mut h).session.db.execute("UPDATE procedurelog SET ProcStatus=1, PlaceService=3 WHERE ProcNum=995945", ()).unwrap();
    main(&mut h).session.db.execute("UPDATE procedurelog SET PlaceService=3 WHERE ProcNum=995944", ()).unwrap();
    main(&mut h)
        .session
        .db
        .execute("INSERT INTO procmultivisit (GroupProcMultiVisitNum,ProcNum,ProcStatus,IsInProcess,PatNum) VALUES (0,995944,2,1,9845),(0,995945,1,1,9845)", ())
        .unwrap();
    main(&mut h).session.db.execute("UPDATE procmultivisit SET GroupProcMultiVisitNum=(SELECT n FROM (SELECT MIN(ProcMultiVisitNum) n FROM procmultivisit WHERE PatNum=9845) x) WHERE PatNum=9845", ()).unwrap();
    // A claim for the complete one: made (no longer refused), and In Process as 24.3's UpdateGroupForProc leaves it.
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).new_claim(PAT, vec![995944]).unwrap();
    h.run_steps(3);
    if main(&mut h).claim_create.is_some() {
        press(&mut h, "OK");
    }
    let made = claims(&mut h);
    assert_eq!(made.len(), 1, "{made:?} {:?}", main(&mut h).info);
    let status = main(&mut h).session.db.rows("SELECT ClaimStatus FROM claim WHERE ClaimNum=?", (made[0].0,)).unwrap()[0][0].as_str().to_string();
    assert_eq!(status, "I");
    // The window's Place of Service box: Save moves the claim's procedures to it.
    assert!(main(&mut h).claim.is_some(), "the claim window");
    main(&mut h).claim.as_mut().unwrap().fields.place_service = 2;
    press(&mut h, "Save");
    h.run_steps(4);
    let place = main(&mut h).session.db.rows("SELECT PlaceService FROM procedurelog WHERE ProcNum=995944", ()).unwrap()[0][0].as_i64();
    assert_eq!(place, 2, "{:?}", main(&mut h).info);
    let other = main(&mut h).session.db.rows("SELECT PlaceService FROM procedurelog WHERE ProcNum=995945", ()).unwrap()[0][0].as_i64();
    assert_eq!(other, 3, "a procedure not on the claim keeps its place");
}
