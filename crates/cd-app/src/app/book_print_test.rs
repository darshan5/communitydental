//! Kittest for the Appointments toolbar's Print (FormApptPrintSetup and the day's printout, through the printing
//! module's test hook, so nothing reaches a printer; tests that print take turns) and Edit Procedure's Add Estimate
//! (the plan picked for a one-plan patient, the estimate window, Save and Cancel). Runs on cdtest with its own patient
//! 9955 (a plan subscription and a treatment-planned procedure with no estimate), removed also when it fails.
use super::shell::{Main, Module};
use super::{printing, App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9955;
const PROC: i64 = 997855;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>, i64);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        Guard::clean(&mut d);
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        for sql in [
            "CREATE TEMPORARY TABLE kp SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9955,Guarantor=9955,LName='Zzbpkit',FName='Book',SuperFamily=0",
            "INSERT INTO patient SELECT * FROM kp",
            "CREATE TEMPORARY TABLE ks SELECT * FROM inssub WHERE InsSubNum=7",
            "UPDATE ks SET InsSubNum=8955,Subscriber=9955,SubscriberID='ZZ8955',PlanNum=6",
            "INSERT INTO inssub SELECT * FROM ks",
            "CREATE TEMPORARY TABLE kpp SELECT * FROM patplan WHERE PatPlanNum=20",
            "UPDATE kpp SET PatPlanNum=8955,PatNum=9955,InsSubNum=8955,Ordinal=1",
            "INSERT INTO patplan SELECT * FROM kpp",
            "INSERT INTO procedurelog (ProcNum,PatNum,CodeNum,ProcFee,ProcStatus,ProvNum,ProcDate,DateTP,UnitQty,ClinicNum,DateEntryC) VALUES (997855,9955,30,150,1,1,'2026-12-20','2026-12-20',1,0,'2026-12-20')",
        ] {
            d.execute(sql, ()).unwrap();
        }
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        printing::OPENED.lock().unwrap().clear();
        Guard(turn, max_log)
    }

    fn clean(d: &mut cd_db::Db) {
        for sql in [
            format!("DELETE FROM claimproc WHERE ProcNum={PROC}"),
            format!("DELETE FROM procedurelog WHERE ProcNum={PROC}"),
            "DELETE FROM patplan WHERE PatPlanNum=8955".to_string(),
            "DELETE FROM inssub WHERE InsSubNum=8955".to_string(),
            format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"),
            format!("DELETE FROM patientnote WHERE PatNum={PAT}"),
            format!("DELETE FROM patient WHERE PatNum={PAT}"),
        ] {
            d.execute(&sql, ()).unwrap();
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        for f in printing::OPENED.lock().unwrap().drain(..) {
            let _ = std::fs::remove_file(f);
        }
        let mut d = db();
        // The day's printout log entry (no patient).
        let _ = d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.LogText LIKE 'Daily appointment view for %'", self.1), ());
        Guard::clean(&mut d);
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-book-print");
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
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click_accesskit();
    h.run_steps(4);
}

#[test]
fn appointment_book_print_and_add_estimate() {
    let g = Guard::new();
    let mut h = started();
    assert_eq!(main(&mut h).module, Module::Appointments);
    main(&mut h).schedule.date = chrono::NaiveDate::from_ymd_opt(2026, 1, 13).unwrap();
    main(&mut h).schedule.view = Some(2);
    h.run_steps(4);
    press(&mut h, "Print");
    assert!(main(&mut h).schedule.print.is_some(), "the Print Setup window: {:?}", main(&mut h).info);
    // A bad entry: the message, nothing printed.
    main(&mut h).schedule.print.as_mut().unwrap().setup.cols = "0".into();
    h.run_steps(2);
    press(&mut h, "OK");
    assert_eq!(main(&mut h).schedule.print.as_ref().unwrap().notice.as_deref(), Some("Columns per page cannot be 0 or less."));
    // The saved settings, unchanged: OK prints without asking.
    let saved = main(&mut h).session.appt_print_setup_open().unwrap();
    main(&mut h).schedule.print.as_mut().unwrap().setup = saved.clone();
    h.run_steps(2);
    press(&mut h, "OK");
    assert!(main(&mut h).schedule.print.is_none(), "closed after printing");
    {
        let jobs = printing::HOOK.lock().unwrap().clone().unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].title, "Daily appointment view for 1/13/2026 printed");
        assert_eq!(jobs[0].landscape, saved.landscape);
        let day = main(&mut h).schedule.day.clone().unwrap();
        let (_, parts) = cd_core::appt_print::pages(&day, &saved.opts());
        assert_eq!(jobs[0].pages, parts.len());
    }
    let logged = main(&mut h).session.db.rows(&format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND LogText='Daily appointment view for 1/13/2026 printed'", g.1), ()).unwrap()[0][0].as_i64();
    assert_eq!(logged, 1);
    // A changed setting asks to save first; No keeps the saved one, then Preview opens a PDF.
    press(&mut h, "Print");
    main(&mut h).schedule.print.as_mut().unwrap().setup.landscape = !saved.landscape;
    h.run_steps(2);
    press(&mut h, "Preview");
    assert_eq!(main(&mut h).schedule.print.as_ref().unwrap().ask_save, Some(true));
    press(&mut h, "No");
    assert!(main(&mut h).schedule.print.is_none());
    assert_eq!(main(&mut h).session.appt_print_setup_open().unwrap(), saved, "nothing saved");
    assert!(printing::OPENED.lock().unwrap().iter().any(|f| f.ends_with("appointments_20260113.pdf")));

    // Add Estimate: the one plan is picked for the patient, the window opens on a new estimate.
    main(&mut h).select_patient_num(PAT).unwrap();
    press(&mut h, "Chart");
    let w = super::proc_edit::ProcEditWindow::open(&mut main(&mut h).session, PROC).unwrap();
    main(&mut h).proc_edit = Some(Box::new(w));
    h.run_steps(4);
    press(&mut h, "Add Estimate");
    {
        let w = main(&mut h).proc_edit.as_mut().expect("Edit Procedure");
        let (msg, err, pick) = (w.message.clone(), w.error.clone(), w.est_pick.is_some());
        let e = w.est.as_mut().unwrap_or_else(|| panic!("the estimate window: {msg:?} {err:?} pick {pick}"));
        assert!(e.is_new);
        e.ins_est_total = "25".into();
    }
    h.run_steps(2);
    press(&mut h, "Save");
    {
        let w = main(&mut h).proc_edit.as_ref().unwrap();
        assert!(w.est.is_none(), "{:?}", w.error);
        assert_eq!(w.view.claim_procs.len(), 1, "the estimate is listed");
    }
    let r = main(&mut h).session.db.rows(&format!("SELECT InsEstTotalOverride,Status,PlanNum FROM claimproc WHERE ProcNum={PROC}"), ()).unwrap();
    assert_eq!((r[0][0].as_f64(), r[0][1].as_i64(), r[0][2].as_i64()), (25.0, 6, 6));
    // Again: the estimate there is opens (not a new one); Cancel leaves it.
    press(&mut h, "Add Estimate");
    assert!(!main(&mut h).proc_edit.as_ref().unwrap().est.as_ref().unwrap().is_new);
    press(&mut h, "Cancel");
    let n = main(&mut h).session.db.rows(&format!("SELECT COUNT(*) FROM claimproc WHERE ProcNum={PROC}"), ()).unwrap()[0][0].as_i64();
    assert_eq!(n, 1);
    // A new one cancelled is deleted again.
    main(&mut h).session.db.execute(&format!("DELETE FROM claimproc WHERE ProcNum={PROC}"), ()).unwrap();
    press(&mut h, "Add Estimate");
    assert!(main(&mut h).proc_edit.as_ref().unwrap().est.as_ref().unwrap().is_new);
    press(&mut h, "Cancel");
    let n = main(&mut h).session.db.rows(&format!("SELECT COUNT(*) FROM claimproc WHERE ProcNum={PROC}"), ()).unwrap()[0][0].as_i64();
    assert_eq!(n, 0);
    drop(g);
}
