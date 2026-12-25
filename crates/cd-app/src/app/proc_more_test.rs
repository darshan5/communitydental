//! Edit Procedure cases that used to be refused, on a test patient of our own (9976): a completed procedure on a sent
//! claim (fields locked, Edit Anyway, the status kept), Set Complete for a procedure whose appointment is gone (24.3's
//! OK/Cancel question), and deleting a procedure from a multi-visit group (the group follows). Everything the test adds is
//! removed afterwards, also when it fails part way; AllowSettingProcsComplete is put back.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use cd_model::ProcStat;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9976;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-proc-more");
    app.connect(settings());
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
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(d: &mut Db, sql: &str) -> String {
    d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
}

struct Guard {
    allow: String,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let allow = d.pref("AllowSettingProcsComplete").unwrap().unwrap_or_default();
        let g = Guard { allow };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9976,Guarantor=9976,LName='Zzprockit',FName='Kit',SuperFamily=0",
            "INSERT INTO patient SELECT * FROM kp",
            "INSERT INTO procedurelog (ProcNum,PatNum,AptNum,ProcDate,ProcFee,Surf,ToothNum,ToothRange,ProcStatus,ProvNum,CodeNum,DateTP,DateEntryC,DateComplete,ClinicNum,UnitQty,Prosthesis) VALUES \
             (997601,9976,0,'2026-11-02',800,'','3','',2,1,32,'2026-10-01','2026-11-02','2026-11-02',0,1,'I'),\
             (997602,9976,99760,'2026-12-01',50,'','','',1,1,29,'2026-12-01','0001-01-01','0001-01-01',0,1,''),\
             (997603,9976,0,'2026-12-01',70,'','','',1,1,28,'2026-12-01','0001-01-01','0001-01-01',0,1,''),\
             (997604,9976,0,'2026-12-01',25,'','','',1,1,31,'2026-12-01','0001-01-01','0001-01-01',0,1,'')",
            "INSERT INTO claim (ClaimNum,PatNum,DateService,DateSent,ClaimStatus,PlanNum,InsSubNum,ClaimType,ClaimFee,ProvTreat,ProvBill) VALUES (99760,9976,'2026-11-02','2026-11-03','S',15,7,'P',800,1,1)",
            "INSERT INTO claimproc (ClaimProcNum,ProcNum,ClaimNum,PatNum,ProvNum,FeeBilled,InsPayEst,Status,PlanNum,InsSubNum,ProcDate,DateCP,LineNumber) VALUES (997601,997601,99760,9976,1,800,400,0,15,7,'2026-11-02','2026-11-02',1)",
            "INSERT INTO procmultivisit (ProcMultiVisitNum,GroupProcMultiVisitNum,ProcNum,ProcStatus,IsInProcess,PatNum) VALUES (20,20,997603,1,0,9976),(21,20,997604,1,0,9976)",
            "UPDATE preference SET ValueString='1' WHERE PrefName='AllowSettingProcsComplete'",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM procmultivisit WHERE PatNum=9976 OR ProcMultiVisitNum IN (20,21)",
            "DELETE FROM procnote WHERE PatNum=9976",
            "DELETE FROM claimproc WHERE PatNum=9976",
            "DELETE FROM claim WHERE PatNum=9976 OR ClaimNum=99760",
            "DELETE FROM adjustment WHERE PatNum=9976",
            "DELETE FROM procedurelog WHERE PatNum=9976",
            "DELETE FROM recall WHERE PatNum=9976",
            "DELETE FROM patientnote WHERE PatNum=9976",
            "DELETE FROM patient WHERE PatNum=9976",
            "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9976",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='AllowSettingProcsComplete'", (self.allow.clone(),));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn claim_lock_deleted_appointment_and_multi_visit_delete() {
    // Changes a preference: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);
    let mut d = Db::connect(&settings()).unwrap();

    // A completed procedure on a sent claim: locked, with the warning; Edit Anyway opens it; the status stays Complete.
    main(&mut h).edit_procedure(997601).unwrap();
    h.run_steps(6);
    {
        let w = main(&mut h).proc_edit.as_ref().expect("Edit Procedure");
        assert!(w.view.started_attached && w.view.attached_claim && !w.view.edit_anyway);
    }
    assert!(h.query_by_label_contains("This procedure is attached to a claim").is_some(), "the claim warning");
    press(&mut h, "Edit Anyway");
    assert!(main(&mut h).proc_edit.as_ref().unwrap().view.edit_anyway, "Edit Anyway opens the fields");
    {
        let m = main(&mut h);
        let w = m.proc_edit.as_mut().unwrap();
        m.session.proc_edit_status(&mut w.view, &mut w.fields, ProcStat::TP).unwrap();
    }
    press(&mut h, "Save");
    {
        let w = main(&mut h).proc_edit.as_ref().expect("the window stays open");
        assert_eq!(w.error.as_deref(), Some(cd_core::proc_edit::COMPLETE_ON_CLAIM));
        assert_eq!(w.fields.status, ProcStat::C, "Complete is put back");
    }
    main(&mut h).proc_edit = None;
    h.run_steps(3);
    assert_eq!(one(&mut d, "SELECT ProcStatus FROM procedurelog WHERE ProcNum=997601"), "2");

    // Set Complete with the appointment gone: 24.3's OK/Cancel question; OK completes it without the appointment.
    main(&mut h).edit_procedure(997602).unwrap();
    h.run_steps(6);
    press(&mut h, "Set Complete");
    assert_eq!(main(&mut h).proc_edit.as_ref().unwrap().message.as_deref(), Some(cd_core::proc_edit::APT_DELETED));
    press(&mut h, "Cancel");
    assert!(main(&mut h).proc_edit.as_ref().unwrap().message.is_none(), "Cancel leaves it as it was");
    assert_eq!(one(&mut d, "SELECT ProcStatus FROM procedurelog WHERE ProcNum=997602"), "1");
    press(&mut h, "Set Complete");
    press(&mut h, "OK");
    h.run_steps(6);
    assert!(main(&mut h).proc_edit.is_none(), "completed and closed: {:?}", main(&mut h).proc_edit.as_ref().map(|w| (&w.error, &w.message)));
    assert_eq!(one(&mut d, "SELECT CONCAT(ProcStatus,'/',AptNum) FROM procedurelog WHERE ProcNum=997602"), "2/0");

    // Deleting a procedure of a multi-visit group: its row goes and the group carries on under the other's number.
    {
        let m = main(&mut h);
        let v = m.session.proc_edit_open(997603, false).unwrap();
        m.session.proc_edit_delete(&v).unwrap();
    }
    assert_eq!(one(&mut d, "SELECT ProcStatus FROM procedurelog WHERE ProcNum=997603"), "6");
    assert_eq!(one(&mut d, "SELECT CONCAT(ProcMultiVisitNum,'/',GroupProcMultiVisitNum,'/',COUNT(*)) FROM procmultivisit WHERE PatNum=9976"), "21/21/1");
}
