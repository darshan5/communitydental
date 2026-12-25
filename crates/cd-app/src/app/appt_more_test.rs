//! The Edit Appointment window's Save questions and the required break, on test patients of our own (9952 with plan
//! 12, 9953 without insurance) and provider 9952 on another fee schedule: un-completing with changed plans (Cancel, then
//! OK), the fee question after a provider change (ProcFeeUpdatePrompt 3, Yes), and BrokenApptRequiredOnMove (Missed,
//! then FormProcBroken); then a procedure moved from another appointment and the toolbar Complete's question about a
//! completed procedure whose provider differs. Everything is removed afterwards, also when the test fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use cd_model::ApptStatus;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-more");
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
    h.run_steps(10);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn open(h: &mut Ui, apt: i64) {
    let form = super::appt_edit::ApptEditForm::open(&mut main(h).session, apt).unwrap();
    main(h).appt_edit = Some(Box::new(form));
    h.run_steps(3);
}

const PREFS: [&str; 4] = ["ProcFeeUpdatePrompt", "BrokenApptRequiredOnMove", "ApptAllowFutureComplete", "FutureTransDatesAllowed"];

struct Guard {
    prefs: Vec<String>,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| d.pref(p).unwrap().unwrap_or_default()).collect();
        let g = Guard { prefs };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9952,Guarantor=9952,LName='Zzapptkit',FName='Ann',SuperFamily=0,PriProv=1,FeeSched=0",
            "INSERT INTO patient SELECT * FROM kp",
            "UPDATE kp SET PatNum=9953,Guarantor=9953,FName='Ben'",
            "INSERT INTO patient SELECT * FROM kp",
            "CREATE TEMPORARY TABLE ks AS SELECT * FROM inssub WHERE InsSubNum=7",
            "UPDATE ks SET InsSubNum=8952,PlanNum=12,Subscriber=9952,SubscriberID='ZZ8952'",
            "INSERT INTO inssub SELECT * FROM ks",
            "CREATE TEMPORARY TABLE kpp AS SELECT * FROM patplan WHERE PatPlanNum=20",
            "UPDATE kpp SET PatPlanNum=8952,PatNum=9952,Ordinal=1,Relationship=0,InsSubNum=8952",
            "INSERT INTO patplan SELECT * FROM kpp",
            "CREATE TEMPORARY TABLE kpr AS SELECT * FROM provider WHERE ProvNum=3",
            "UPDATE kpr SET ProvNum=9952,Abbr='ZZK',LName='Zzkitprov',FeeSched=54,ItemOrder=98",
            "INSERT INTO provider SELECT * FROM kpr",
            "INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,ProvHyg,AptDateTime,InsPlan1,InsPlan2,ProcDescript,DateTStamp,SecDateTEntry,ClinicNum) VALUES \
             (99952,9952,2,'//XX//',0,1,1,0,'2026-12-01 10:00:00',13,0,'T4528','2026-12-01 09:00:00','2026-12-01 09:00:00',0), \
             (99953,9953,1,'//XX//',0,1,1,0,'2027-02-02 10:00:00',0,0,'T4528','2026-12-01 09:00:00','2026-12-01 09:00:00',0), \
             (99954,9952,1,'//XX//',0,1,1,0,'2027-02-03 10:00:00',12,0,'T4548','2026-12-01 09:00:00','2026-12-01 09:00:00',0)",
            "INSERT INTO procedurelog (ProcNum,PatNum,AptNum,CodeNum,ProcFee,ProcStatus,ProvNum,ProcDate,DateTP,DateEntryC,UnitQty,ClinicNum) VALUES \
             (997952,9952,99952,1,70,2,1,'2026-12-01','2026-11-20','2026-12-01',1,0), \
             (997953,9953,99953,1,70,1,1,'2027-02-02','2026-11-20','0001-01-01',1,0), \
             (997954,9952,99954,3,90,1,1,'2027-02-03','2026-11-20','0001-01-01',1,0)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN (9952,9953)",
            "DELETE FROM claimproc WHERE PatNum IN (9952,9953)",
            "DELETE FROM procnote WHERE PatNum IN (9952,9953)",
            "DELETE FROM procedurelog WHERE PatNum IN (9952,9953)",
            "DELETE FROM histappointment WHERE PatNum IN (9952,9953)",
            "DELETE FROM signalod WHERE FKey IN (99952,99953,99954) OR (FKeyType = 'PatNum' AND FKey IN (9952,9953))",
            "DELETE FROM appointment WHERE PatNum IN (9952,9953)",
            "DELETE FROM recall WHERE PatNum IN (9952,9953)",
            "DELETE FROM commlog WHERE PatNum IN (9952,9953)",
            "DELETE FROM patplan WHERE PatPlanNum=8952",
            "DELETE FROM inssub WHERE InsSubNum=8952",
            "DELETE FROM patientnote WHERE PatNum IN (9952,9953)",
            "DELETE FROM patient WHERE PatNum IN (9952,9953)",
            "DELETE FROM provider WHERE ProvNum=9952",
        ] {
            let _ = d.execute(sql, ());
        }
        for (p, v) in PREFS.iter().zip(&self.prefs) {
            let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v.as_str(), *p));
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn appointment_save_questions_and_required_break() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    let q = |h: &mut Ui, sql: &str| main(h).session.db.rows(sql, ()).unwrap()[0].iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|");

    // Un-completing with changed plans: Cancel saves nothing, OK moves it to the current plan.
    open(&mut h, 99952);
    main(&mut h).appt_edit.as_mut().unwrap().changes.status = ApptStatus::Scheduled;
    h.run_steps(3);
    h.get_by_label("Save").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("They will be updated to the patient's current insurance plans.").is_some(), "the plans question");
    press(&mut h, "Cancel");
    assert_eq!(q(&mut h, "SELECT AptStatus,InsPlan1 FROM appointment WHERE AptNum=99952"), "2|13");
    h.get_by_label("Save").click();
    h.run_steps(4);
    press(&mut h, "OK");
    assert!(main(&mut h).appt_edit.is_none(), "saved and closed");
    assert_eq!(q(&mut h, "SELECT AptStatus,InsPlan1 FROM appointment WHERE AptNum=99952"), "1|12");
    assert_eq!(q(&mut h, "SELECT ProcStatus FROM procedurelog WHERE ProcNum=997952"), "2", "the completed procedure stays complete");

    // A new provider with other fees: ProcFeeUpdatePrompt 3 asks, Yes takes the new fee.
    main(&mut h).session.db.execute("UPDATE preference SET ValueString='3' WHERE PrefName='ProcFeeUpdatePrompt'", ()).unwrap();
    open(&mut h, 99953);
    main(&mut h).appt_edit.as_mut().unwrap().changes.prov_num = 9952;
    h.run_steps(3);
    h.get_by_label("Save").click();
    h.run_steps(4);
    assert!(h.query_by_label("Would you like to update procedure fee amounts to the newly selected provider's fees?").is_some(), "the fee question");
    press(&mut h, "Yes");
    assert!(main(&mut h).appt_edit.is_none(), "saved and closed");
    assert_eq!(q(&mut h, "SELECT ProcFee,ProvNum FROM procedurelog WHERE ProcNum=997953"), "60|9952");

    // BrokenApptRequiredOnMove: to the unscheduled list only after a break (Missed), with FormProcBroken.
    main(&mut h).session.db.execute("UPDATE preference SET ValueString='1' WHERE PrefName='BrokenApptRequiredOnMove'", ()).unwrap();
    open(&mut h, 99954);
    main(&mut h).appt_edit.as_mut().unwrap().changes.status = ApptStatus::UnschedList;
    h.run_steps(3);
    assert!(h.query_by_label("Broken Appointment Required").is_some(), "FrmApptBreakRequired opens");
    press(&mut h, "Missed");
    assert!(h.query_by_label("Broken Appointment Required").is_none());
    h.get_by_label("Save").click();
    h.run_steps(10);
    let msg = h.state().message.clone();
    assert!(h.query_by_label("Broken Appointment Procedure").is_some(), "FormProcBroken opens: {msg:?} {:?}", main(&mut h).info);
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).break_flow.is_none(), "finished");
    assert_eq!(q(&mut h, "SELECT AptStatus,Op FROM appointment WHERE AptNum=99954"), "3|0");
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM procedurelog p JOIN procedurecode c USING(CodeNum) WHERE p.PatNum=9952 AND c.ProcCode='D9986'"), "1");
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM histappointment WHERE AptNum=99954 AND HistApptAction=2"), "1", "the Missed history entry");
}

#[test]
fn procedure_moved_from_another_appointment_and_complete_provider_question() {
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    let q = |h: &mut Ui, sql: &str| main(h).session.db.rows(sql, ()).unwrap()[0].iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|");
    main(&mut h)
        .session
        .db
        .execute(
            "INSERT INTO procedurelog (ProcNum,PatNum,AptNum,CodeNum,ProcFee,ProcStatus,ProvNum,ProcDate,DateTP,DateEntryC,UnitQty,ClinicNum) VALUES \
             (997955,9952,99952,25,40,1,1,'2026-12-01','2026-11-20','0001-01-01',1,0)",
            (),
        )
        .unwrap();

    // Attaching a procedure that sits on another appointment moves it, with an entry on each appointment.
    open(&mut h, 99954);
    main(&mut h).appt_edit.as_mut().unwrap().changes.attached.push(997955);
    h.run_steps(3);
    h.get_by_label("Save").click();
    h.run_steps(6);
    assert!(main(&mut h).appt_edit.is_none(), "saved and closed: {:?}", h.state().message);
    assert_eq!(q(&mut h, "SELECT AptNum FROM procedurelog WHERE ProcNum=997955"), "99954");
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PatNum=9952 AND LogText LIKE 'Procedure % moved from appointment on 12/1/2026 to appointment on %'"), "2");

    // Complete from the menu with a completed procedure of another provider: the question, Yes takes the appointment's.
    main(&mut h).session.db.execute("UPDATE preference SET ValueString='1' WHERE PrefName IN ('ApptAllowFutureComplete','FutureTransDatesAllowed')", ()).unwrap();
    main(&mut h)
        .session
        .db
        .execute(
            "INSERT INTO procedurelog (ProcNum,PatNum,AptNum,CodeNum,ProcFee,ProcStatus,ProvNum,ProcDate,DateTP,DateEntryC,UnitQty,ClinicNum) VALUES \
             (997956,9952,99954,25,40,2,9952,'2027-02-03','2026-11-20','2027-02-03',1,0)",
            (),
        )
        .unwrap();
    main(&mut h).menu_action(99954, super::appts::MenuAction::Complete).unwrap();
    h.run_steps(4);
    assert!(h.query_by_label_contains("Change the provider on the completed procedure(s) to match the provider on the appointment?").is_some(), "the provider question");
    press(&mut h, "Yes");
    assert_eq!(q(&mut h, "SELECT AptStatus FROM appointment WHERE AptNum=99954"), "2");
    assert_eq!(q(&mut h, "SELECT ProvNum FROM procedurelog WHERE ProcNum=997956"), "1");
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PatNum=9952 AND FKey=997956 AND LogText LIKE 'Completed procedure T1356 edited by setting appointment complete. Provider was changed from ZZK to %'"), "1");
}
