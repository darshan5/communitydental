//! The appointment toolbar's Lists, the Confirmation List, the ASAP List and Appointment Field Defs on cdtest, with
//! fixtures of our own (patients 9714 and 9715, appointments 99716 and 99717, field defs named Zzaltest...). Everything
//! the test adds is removed afterwards, also when it fails part way.
use super::super::printing;
use super::super::shell::{Main, Module};
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9714;
const PAT2: i64 = 9715;
const APT: i64 = 99716;
const APT2: i64 = 99717;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-lists");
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
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}
fn has(h: &Ui, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

struct Guard {
    start: String,
    _turn: std::sync::MutexGuard<'static, ()>,
}
impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = Db::connect(&settings()).unwrap();
        let start = d.rows("SELECT NOW()", ()).unwrap()[0][0].as_str().to_string();
        let g = Guard { start, _turn: turn };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17".to_string(),
            format!("UPDATE kp SET PatNum={PAT},Guarantor={PAT},LName='Zzaltest',FName='Dee',Preferred='',MiddleI='',SuperFamily=0,PreferConfirmMethod=7,Address='5 Pine Rd',Address2='',City='Salem',State='OR',Zip='97301',PatStatus=0,ClinicNum=0"),
            "INSERT INTO patient SELECT * FROM kp".into(),
            format!("UPDATE kp SET PatNum={PAT2},Guarantor={PAT2},FName='Eve'"),
            "INSERT INTO patient SELECT * FROM kp".into(),
            "CREATE TEMPORARY TABLE ka AS SELECT * FROM appointment WHERE AptNum=11".into(),
            format!("UPDATE ka SET AptNum={APT},PatNum={PAT},AptStatus=1,AptDateTime='2027-03-04 10:00:00',Confirmed=19,Priority=1,ClinicNum=0,NextAptNum=0,Note='zzal note'"),
            "INSERT INTO appointment SELECT * FROM ka".into(),
            format!("UPDATE ka SET AptNum={APT2},PatNum={PAT2},AptDateTime='2027-03-05 11:00:00',Priority=0,Note=''"),
            "INSERT INTO appointment SELECT * FROM ka".into(),
            format!("INSERT INTO procedurelog (ProcNum,PatNum,AptNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateTP,UnitQty) VALUES (997714,{PAT},{APT},'2027-03-04',70,1,1,28,'2026-12-26',1),(997715,{PAT2},{APT2},'2027-03-05',70,1,1,28,'2026-12-26',1)"),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE FROM apptfield WHERE AptNum IN ({APT},{APT2})"),
            "DELETE FROM apptfielddef WHERE FieldName LIKE 'Zzaltest%'".into(),
            format!("DELETE FROM appointment WHERE AptNum IN ({APT},{APT2})"),
            format!("DELETE FROM claimproc WHERE PatNum IN ({PAT},{PAT2})"),
            format!("DELETE FROM procedurelog WHERE PatNum IN ({PAT},{PAT2})"),
            format!("DELETE FROM histappointment WHERE AptNum IN ({APT},{APT2})"),
            format!("DELETE FROM commlog WHERE PatNum IN ({PAT},{PAT2})"),
            format!("DELETE FROM patientnote WHERE PatNum IN ({PAT},{PAT2})"),
            format!("DELETE FROM patient WHERE PatNum IN ({PAT},{PAT2})"),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({PAT},{PAT2})"),
        ] {
            let _ = d.execute(&sql, ());
        }
        // This run's printing and Setup log entries (no patient) and the field defs' signals.
        let _ = d.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=0 AND l.LogDateTime >= ? AND l.LogText IN ('Confirmation list labels printed','Confirmation list postcards printed','Confirmation list printed','Appointment Field Defs')",
            (self.start.as_str(),),
        );
        let _ = d.execute("DELETE FROM signalod WHERE SigDateTime >= ? AND IType IN (?, ?) AND FKey=0", (self.start.as_str(), cd_model::InvalidType::PatFields.0, cd_model::InvalidType::Views.0));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        self.clean();
    }
}

#[test]
fn appointment_lists_confirmations_asap_and_field_defs() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).switch_module(Module::Appointments).unwrap();
    h.run_steps(4);

    // ---- The toolbar's Lists window, then Confirmations. ----
    press(&mut h, "Lists");
    assert!(has(&h, "Appointment Lists"), "the Lists window");
    press(&mut h, "Confirmations");
    assert!(has(&h, "Confirmation List"), "the Confirmation List window");
    {
        let st = main(&mut h).appt_lists.confirm.as_mut().unwrap();
        st.v.filter.date_from = "3/1/2027".into();
        st.v.filter.date_to = "3/5/2027".into();
    }
    press(&mut h, "Refresh");
    let rows: Vec<(i64, Vec<String>)> = main(&mut h).appt_lists.confirm.as_ref().unwrap().v.rows.iter().map(|r| (r.apt_num, r.cells.clone())).collect();
    let mine = rows.iter().find(|r| r.0 == APT).expect("the fixture appointment in the list");
    assert_eq!(mine.1[0], "3/4/2027 10:00:00 AM");
    assert_eq!(mine.1[2], "Zzaltest, Dee ");
    assert_eq!(mine.1[4], "Mail");
    assert_eq!(mine.1[6], "Unconfirmed");
    assert_eq!(mine.1[9], "zzal note");
    assert!(rows.iter().any(|r| r.0 == APT2));

    // Set Status on the selected row: Confirmed, with the confirmation list's log entry.
    let idx = rows.iter().position(|r| r.0 == APT).unwrap();
    let confirmed = one(&mut h, "SELECT DefNum FROM definition WHERE Category=2 AND ItemName='Confirmed'");
    {
        let s = &mut main(&mut h).session;
        s.confirm_set_status(&[APT], confirmed.parse().unwrap()).unwrap();
    }
    assert_eq!(one(&mut h, &format!("SELECT Confirmed FROM appointment WHERE AptNum={APT}")), confirmed);
    assert_eq!(
        one(&mut h, &format!("SELECT LogText FROM securitylog WHERE PatNum={PAT} AND PermType={}", cd_model::EnumPermType::ApptConfirmStatusEdit.0)),
        "Appointment confirmation status changed from Unconfirmed to Confirmed from the confirmation list."
    );
    press(&mut h, "Refresh");

    // Label Preview for the selected row, Postcard Preview (Mail) with its commlog, Print List.
    main(&mut h).appt_lists.confirm.as_mut().unwrap().selected = vec![idx];
    press(&mut h, "Label Preview");
    main(&mut h).appt_lists.confirm.as_mut().unwrap().selected = vec![idx];
    press(&mut h, "Postcard Preview");
    press(&mut h, "Print List");
    let jobs: Vec<String> = printing::HOOK.lock().unwrap().clone().unwrap().into_iter().map(|j| j.title).collect();
    assert_eq!(jobs, vec!["Confirmation list labels printed", "Confirmation list postcards printed", "Confirmation list printed"]);
    let note = one(&mut h, &format!("SELECT Note FROM commlog WHERE PatNum={PAT}"));
    assert_eq!(note, "Confirmation postcard printed for Zzaltest, Dee\r\n5 Pine Rd\r\nSalem, OR   97301\r\n");

    // E-Mail stops at 24.3's checks (no SMTP server, or the status for e-mailed confirmations).
    press(&mut h, "E-Mail");
    assert!(main(&mut h).appt_lists.confirm.as_ref().unwrap().notice.is_some(), "E-Mail's refusal");
    press(&mut h, "OK");
    main(&mut h).appt_lists.confirm = None;

    // ---- The ASAP List: the ASAP appointment, Remove sets its priority to normal after the question. ----
    press(&mut h, "Lists");
    press(&mut h, "ASAP");
    assert!(has(&h, "ASAP List"), "the ASAP List window");
    let asap: Vec<i64> = main(&mut h).appt_lists.asap.as_ref().unwrap().v.rows.iter().map(|r| r.appt.apt_num).collect();
    assert!(asap.contains(&APT) && !asap.contains(&APT2), "only the ASAP appointment: {asap:?}");
    let i = asap.iter().position(|n| *n == APT).unwrap();
    main(&mut h).appt_lists.asap.as_mut().unwrap().selected = vec![i];
    press(&mut h, "Remove");
    assert!(has(&h, "Change priority to normal for all selected appointments?"));
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT Priority FROM appointment WHERE AptNum={APT}")), "0");
    assert_eq!(
        one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND LogText='Appointment priority set from ASAP to normal from ASAP list.'")),
        "1"
    );
    assert!(main(&mut h).appt_lists.asap.as_ref().unwrap().v.rows.iter().all(|r| r.appt.apt_num != APT));
    main(&mut h).appt_lists.asap = None;

    // ---- Appointment Field Defs: Add a text def, then it shows in Edit Appointment, where a value is saved. ----
    main(&mut h).appt_field_defs_open();
    h.run_steps(3);
    assert!(has(&h, "Appointment Field Defs"));
    press(&mut h, "Add");
    {
        let e = main(&mut h).appt_lists.field_defs.as_mut().unwrap().edit.as_mut().unwrap();
        e.name = "Zzaltest Field".into();
    }
    press(&mut h, "Save");
    assert_eq!(one(&mut h, "SELECT FieldType FROM apptfielddef WHERE FieldName='Zzaltest Field'"), "0");
    // A second with the same name is refused.
    press(&mut h, "Add");
    main(&mut h).appt_lists.field_defs.as_mut().unwrap().edit.as_mut().unwrap().name = "Zzaltest Field".into();
    press(&mut h, "Save");
    assert!(has(&h, "Field name currently being used."));
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    // Closing syncs and writes the Setup entry.
    main(&mut h).appt_lists.field_defs.as_mut().unwrap().edit = None;
    {
        let st = main(&mut h).appt_lists.field_defs.take().unwrap();
        main(&mut h).session.appt_field_defs_close(&st.v).unwrap();
    }
    let rows = main(&mut h).session.appt_fields(APT).unwrap();
    let row = rows.iter().find(|r| r.field_name == "Zzaltest Field").expect("the def in the appointment's fields").clone();
    assert_eq!(row.appt_field_num, 0);
    let field = match main(&mut h).session.appt_field_editor(APT, &row).unwrap() {
        cd_core::appt_fields::ApptFieldEditor::Text(f) => f,
        _ => panic!("a text field"),
    };
    main(&mut h).session.appt_field_save(&field, "zz value").unwrap();
    assert_eq!(one(&mut h, &format!("SELECT FieldValue FROM apptfield WHERE AptNum={APT} AND FieldName='Zzaltest Field'")), "zz value");
    // The def in use cannot be deleted.
    let def = main(&mut h).session.db.select::<cd_model::ApptFieldDef>("WHERE FieldName='Zzaltest Field'", ()).unwrap().remove(0);
    let err = main(&mut h).session.appt_field_def_delete(&def).unwrap_err().0;
    assert!(err.starts_with("Not allowed to delete. Already in use by 1 appointments, including \r\nZzaltest, Dee2027-03-04 10:00:00"), "{err}");
}

/// The Planned Tracker, Unscheduled List, Radiology list, Insurance Verification list, Make Recall and the lists'
/// Setup windows, with fixtures of their own (patient 9687, appointments 99686-99688).
struct Guard2 {
    _turn: std::sync::MutexGuard<'static, ()>,
}
const PAT3: i64 = 9687;
impl Guard2 {
    fn new() -> Guard2 {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let g = Guard2 { _turn: turn };
        g.clean();
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17".to_string(),
            format!("UPDATE kp SET PatNum={PAT3},Guarantor={PAT3},LName='Zzaltwo',FName='Fay',Preferred='',MiddleI='',SuperFamily=0,PatStatus=0,ClinicNum=0,SiteNum=0"),
            "INSERT INTO patient SELECT * FROM kp".into(),
            "CREATE TEMPORARY TABLE ka AS SELECT * FROM appointment WHERE AptNum=11".into(),
            format!("UPDATE ka SET AptNum=99686,PatNum={PAT3},AptStatus=6,AptDateTime=CONCAT(CURDATE(),' 00:00:00'),Priority=0,ClinicNum=0,NextAptNum=0,Note='zzal2 planned',UnschedStatus=0,IsHygiene=0,ProvNum=1"),
            "INSERT INTO appointment SELECT * FROM ka".into(),
            format!("UPDATE ka SET AptNum=99687,AptStatus=3,AptDateTime=CONCAT(CURDATE()-INTERVAL 3 DAY,' 09:00:00'),Note='zzal2 note'"),
            "INSERT INTO appointment SELECT * FROM ka".into(),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE FROM histappointment WHERE AptNum IN (99686,99687,99688)"),
            format!("DELETE FROM appointment WHERE AptNum IN (99686,99687,99688)"),
            format!("DELETE FROM commlog WHERE PatNum={PAT3}"),
            format!("DELETE FROM patient WHERE PatNum={PAT3}"),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT3}"),
        ] {
            let _ = d.execute(&sql, ());
        }
    }
}
impl Drop for Guard2 {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        self.clean();
    }
}

#[test]
fn appointment_lists_planned_unsched_radiology_ins_verify_and_setups() {
    let _g = Guard2::new();
    let mut h = started();
    main(&mut h).switch_module(Module::Appointments).unwrap();
    h.run_steps(4);

    // ---- Planned Tracker: today's planned appointment shows. ----
    press(&mut h, "Lists");
    press(&mut h, "Planned Tracker");
    assert!(has(&h, "Planned Appointment Tracker"), "the Planned Tracker window");
    let rows: Vec<(i64, Vec<String>)> = main(&mut h).appt_lists.more.track.as_ref().unwrap().v.rows.iter().map(|r| (r.0.apt_num, r.1.clone())).collect();
    let mine = rows.iter().find(|r| r.0 == 99686).expect("the planned appointment in the tracker");
    assert_eq!(mine.1[0], "Zzaltwo, Fay");
    assert_eq!(mine.1[5], "zzal2 planned");
    main(&mut h).appt_lists.more.track = None;

    // ---- Unscheduled List: the appointment, then Delete with its note question answered No. ----
    press(&mut h, "Lists");
    press(&mut h, "Unscheduled");
    assert!(has(&h, "Unscheduled List"), "the Unscheduled List window");
    let idx = main(&mut h).appt_lists.more.unsched.as_ref().unwrap().v.rows.iter().position(|r| r.0.apt_num == 99687).expect("the unscheduled appointment");
    assert_eq!(main(&mut h).appt_lists.more.unsched.as_ref().unwrap().v.rows[idx].1[2], "Unscheduled");
    main(&mut h).appt_lists.more.unsched.as_mut().unwrap().selected = vec![idx];
    // The toolbar's Delete is greyed out (no appointment chosen), so only the list's answers.
    h.run_steps(4);
    for b in h.get_all_by_role_and_label(Role::Button, "Delete") {
        b.click();
    }
    h.run_steps(4);
    assert!(has(&h, "Save appointment note in CommLog?\n\nzzal2 note"), "the note question");
    press(&mut h, "No");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM appointment WHERE AptNum=99687"), "0");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM commlog WHERE PatNum={PAT3}")), "0");
    assert_eq!(one(&mut h, &format!("SELECT LogText FROM securitylog WHERE PatNum={PAT3} AND FKey=99687")), "Appointment deleted from the Unscheduled list.");
    main(&mut h).appt_lists.more.unsched = None;

    // ---- Radiology and Ins Verify open. ----
    press(&mut h, "Lists");
    press(&mut h, "Radiology");
    assert!(has(&h, "Radiology Orders"));
    main(&mut h).appt_lists.more.rad = None;
    press(&mut h, "Lists");
    press(&mut h, "Ins Verify");
    assert!(has(&h, "Insurance Verification List"));
    assert!(has(&h, "Verify Insurance Benefits"));
    main(&mut h).appt_lists.more.ins = None;

    // ---- Make Recall with the planned appointment still outstanding... none here: only planned, which Make Recall
    // ignores, so it goes on to make the recall appointment or refuse. The patient has outstanding when scheduled. ----
    main(&mut h).select_patient_num(PAT3).unwrap();
    assert!(!main(&mut h).session.has_outstanding_appts_no_planned(PAT3).unwrap());
    main(&mut h).session.db.execute(&format!("UPDATE appointment SET AptStatus=3 WHERE AptNum=99686 AND PatNum={PAT3}"), ()).unwrap();
    assert!(main(&mut h).session.has_outstanding_appts_no_planned(PAT3).unwrap());
    press(&mut h, "Make Recall");
    assert!(main(&mut h).others.is_some(), "the patient's other appointments instead");
    main(&mut h).others = None;

    // ---- The Setup windows open from their data. ----
    let v = main(&mut h).session.confirm_setup_open().unwrap();
    assert_eq!(v.rows.len(), 7);
    let v = main(&mut h).session.ins_verify_setup_open().unwrap();
    assert_eq!(v.days[0], one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='InsVerifyBenefitEligibilityDays'"));
    let v = main(&mut h).session.asap_setup_open().unwrap();
    assert_eq!(v.rows.len(), 4);
    assert_eq!(v.rows[0].0, "Text manual");
}
