//! Setup > Appointment Rules and the moving cases that used to be refused, on test patients of our own (9956-9958),
//! a prospective operatory and a rule of our own: the rules window (Add, the blank-description message, Save, a
//! double-click edit, Delete, Close with its entry and signal), a move blocked by the rule, a move into the prospective
//! operatory (OK changes the patient's status), a planned appointment whose procedure is on another appointment (the
//! message and Edit Appointment as new, Cancel deletes it), and BrokenApptRequiredOnMove when moving to another day
//! (Missed, the broken procedure window, then the move goes on). Everything is removed afterwards, also on failure.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use cd_model::{ApptStatus, PatientStatus};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-rules");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 1200.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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
fn one(h: &mut Ui, sql: &str) -> i64 {
    main(h).session.db.rows(sql, ()).unwrap().first().map_or(0, |r| r[0].as_i64())
}
/// Starts a drag-and-drop move (or a pinboard drop) as the book does, then answers each question with `yes`.
fn drop_on(h: &mut Ui, apt: i64, op: i64, at: &str, from_pin: bool) {
    let at = chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M").unwrap();
    main(h).move_flow = Some(super::appt_toolbar::MoveFlow { apt_num: apt, op_num: op, at, answers: Default::default(), asking: None, from_pin, breaking: false });
    let r = main(h).step_move();
    if let Err(e) = r {
        main(h).info = Some(e);
    }
    h.run_steps(3);
}

const PREFS: [&str; 1] = ["BrokenApptRequiredOnMove"];

struct Guard {
    prefs: Vec<String>,
    max_log: i64,
    max_sig: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| d.pref(p).unwrap().unwrap_or_default()).collect();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let max_sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let g = Guard { prefs, max_log, max_sig };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE rp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE rp SET PatNum=9956,Guarantor=9956,LName='Zzrulekit',FName='Ann',SuperFamily=0,PatStatus=0,PriProv=1,FeeSched=0,AskToArriveEarly=0",
            "INSERT INTO patient SELECT * FROM rp",
            "UPDATE rp SET PatNum=9957,Guarantor=9957,FName='Ben'",
            "INSERT INTO patient SELECT * FROM rp",
            "UPDATE rp SET PatNum=9958,Guarantor=9958,FName='Cal'",
            "INSERT INTO patient SELECT * FROM rp",
            "CREATE TEMPORARY TABLE ro AS SELECT * FROM operatory WHERE OperatoryNum=2",
            "UPDATE ro SET OperatoryNum=0,OpName='Zzrulekit Prosp',Abbrev='ZRK',SetProspective=1,ItemOrder=98,ProvDentist=0,ProvHygienist=0",
            "INSERT INTO operatory SELECT * FROM ro",
            "INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,ProvHyg,AptDateTime,ProcDescript,DateTStamp,SecDateTEntry,ClinicNum,NextAptNum) VALUES \
             (99956,9956,1,'//XXXX//',0,1,1,0,'2027-04-01 09:00:00','T4538','2026-12-01 09:00:00','2026-12-01 09:00:00',0,0), \
             (99957,9957,1,'//XX//',0,2,1,0,'2027-04-01 11:00:00','T4528','2026-12-01 09:00:00','2026-12-01 09:00:00',0,0), \
             (99958,9958,6,'//XX//',0,0,1,0,'0001-01-01 00:00:00','T4528, T4548','2026-12-01 09:00:00','2026-12-01 09:00:00',0,0), \
             (99959,9958,1,'//XX//',0,1,1,0,'2027-04-05 09:00:00','T4548','2026-12-01 09:00:00','2026-12-01 09:00:00',0,0)",
            "INSERT INTO procedurelog (ProcNum,PatNum,AptNum,PlannedAptNum,CodeNum,ProcFee,ProcStatus,ProvNum,ProcDate,DateTP,DateEntryC,UnitQty,ClinicNum) VALUES \
             (997956,9956,99956,0,2,80,1,1,'2027-04-01','2026-11-20','0001-01-01',1,0), \
             (997957,9957,99957,0,1,70,1,1,'2027-04-01','2026-11-20','0001-01-01',1,0), \
             (997958,9958,0,99958,1,70,1,1,'2026-11-20','2026-11-20','0001-01-01',1,0), \
             (997959,9958,99959,99958,3,90,1,1,'2027-04-05','2026-11-20','0001-01-01',1,0)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        let pats = "(9956,9957,9958)";
        for sql in [
            format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN {pats}"),
            format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum > {} AND l.PermType = 8 AND l.LogText = 'Appointment Rules'", self.max_log),
            format!("DELETE FROM signalod WHERE SignalNum > {} AND IType = 6 AND FKeyType = 'Undefined'", self.max_sig),
            format!("DELETE FROM signalod WHERE SignalNum > {} AND (FKey IN (99956,99957,99958,99959,9956,9957,9958) OR FKey >= 100000 OR DateViewing IN ('2027-04-01','2027-04-02','2027-04-03','2027-04-05'))", self.max_sig),
            format!("DELETE FROM claimproc WHERE PatNum IN {pats}"),
            format!("DELETE FROM procnote WHERE PatNum IN {pats}"),
            format!("DELETE FROM procedurelog WHERE PatNum IN {pats}"),
            format!("DELETE FROM histappointment WHERE PatNum IN {pats}"),
            format!("DELETE FROM apptfield WHERE AptNum IN (SELECT AptNum FROM appointment WHERE PatNum IN {pats})"),
            format!("DELETE FROM appointment WHERE PatNum IN {pats}"),
            format!("DELETE FROM recall WHERE PatNum IN {pats}"),
            format!("DELETE FROM commlog WHERE PatNum IN {pats}"),
            format!("DELETE FROM patientnote WHERE PatNum IN {pats}"),
            format!("DELETE FROM patient WHERE PatNum IN {pats}"),
            "DELETE FROM operatory WHERE OpName = 'Zzrulekit Prosp'".to_string(),
            "DELETE FROM appointmentrule WHERE RuleDesc LIKE 'Zzrulekit%'".to_string(),
        ] {
            let _ = d.execute(&sql, ());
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
fn appointment_rules_prospective_planned_and_required_break() {
    // Changes BrokenApptRequiredOnMove: take turns with the Preferences tests (and the other appointment tests).
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    let opx = one(&mut h, "SELECT OperatoryNum FROM operatory WHERE OpName='Zzrulekit Prosp'");

    // Setup > Appointment Rules: Add with a blank description is refused, then saved; a double-click edit; Delete.
    main(&mut h).appt_rules_open();
    h.run_steps(3);
    assert!(main(&mut h).setup_appts.rules.win.is_some(), "the rules window");
    press(&mut h, "Add");
    assert!(main(&mut h).setup_appts.rules.edit.is_some(), "the edit window");
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_appts.rules.error.as_deref(), Some("Description not allowed to be blank."));
    {
        let (r, _) = main(&mut h).setup_appts.rules.edit.as_mut().unwrap();
        r.rule_desc = "Zzrulekit Rule".into();
        r.code_start = "T4538".into();
        r.code_end = "NOPE".into();
    }
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_appts.rules.error.as_deref(), Some("Start and end codes must be valid procedure codes."));
    main(&mut h).setup_appts.rules.edit.as_mut().unwrap().0.code_end = "T4548".into();
    press(&mut h, "Save");
    assert!(main(&mut h).setup_appts.rules.edit.is_none(), "saved");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM appointmentrule WHERE RuleDesc='Zzrulekit Rule' AND CodeStart='T4538' AND CodeEnd='T4548' AND IsEnabled=1"), 1);
    // A second rule, deleted again from its edit window.
    press(&mut h, "Add");
    main(&mut h).setup_appts.rules.edit.as_mut().unwrap().0 = cd_model::AppointmentRule { rule_desc: "Zzrulekit Gone".into(), code_start: "T4528".into(), code_end: "T4528".into(), is_enabled: true, ..Default::default() };
    press(&mut h, "Save");
    let gone = main(&mut h).setup_appts.rules.win.as_ref().unwrap().rules.iter().find(|r| r.rule_desc == "Zzrulekit Gone").cloned().expect("listed");
    main(&mut h).setup_appts.rules.edit = Some((gone, false));
    h.run_steps(3);
    press(&mut h, "Delete");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM appointmentrule WHERE RuleDesc='Zzrulekit Gone'"), 0);
    press(&mut h, "Close");
    assert!(main(&mut h).setup_appts.rules.win.is_none(), "closed");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {} AND PermType = 8 AND LogText = 'Appointment Rules'", g.max_log)), 1);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum > {} AND IType = 6", g.max_sig)), 1, "the Views signal");

    // A move that would double book the rule's codes with the same provider: refused with the rule's description.
    drop_on(&mut h, 99957, 1, "2027-04-01 09:00", false);
    assert_eq!(main(&mut h).move_flow.as_ref().and_then(|f| f.asking.clone()).map(|q| q.text()), Some("Move Appointment?".into()));
    let q = main(&mut h).move_flow.as_ref().unwrap().asking.clone().unwrap();
    main(&mut h).move_flow.as_mut().unwrap().answers.answer(&q, true);
    main(&mut h).move_flow.as_mut().unwrap().asking = None;
    let r = main(&mut h).step_move();
    assert_eq!(r.err().as_deref(), Some("Not allowed to double book: Zzrulekit Rule"));
    assert_eq!(one(&mut h, "SELECT HOUR(AptDateTime) FROM appointment WHERE AptNum=99957"), 11, "not moved");

    // Into the prospective operatory: Yes to the move, OK to the status change, No to resetting the confirmation.
    drop_on(&mut h, 99957, opx, "2027-04-01 13:00", false);
    for _ in 0..4 {
        let Some(q) = main(&mut h).move_flow.as_ref().and_then(|f| f.asking.clone()) else { break };
        let yes = !matches!(q, cd_core::appt_move::MoveQuestion::ResetConfirmation);
        if matches!(q, cd_core::appt_move::MoveQuestion::Prospective(_)) {
            assert_eq!(q.text(), "Patient's status will be set to Prospective.");
            assert!(q.is_ok_cancel());
        }
        main(&mut h).move_flow.as_mut().unwrap().answers.answer(&q, yes);
        main(&mut h).move_flow.as_mut().unwrap().asking = None;
        main(&mut h).step_move().unwrap();
        h.run_steps(2);
    }
    assert!(main(&mut h).move_flow.is_none(), "moved");
    assert_eq!(one(&mut h, "SELECT PatStatus FROM patient WHERE PatNum=9957"), PatientStatus::Prospective.0);
    assert_eq!(one(&mut h, "SELECT Op FROM appointment WHERE AptNum=99957"), opx);

    // A planned appointment whose other procedure is on another appointment: the message, then Edit Appointment on the
    // new one as new; Cancel deletes it and leaves the planned appointment on the pinboard.
    main(&mut h).add_to_pinboard(99958).unwrap();
    drop_on(&mut h, 99958, 2, "2027-04-02 09:00", true);
    for _ in 0..3 {
        let Some(q) = main(&mut h).move_flow.as_ref().and_then(|f| f.asking.clone()) else { break };
        main(&mut h).move_flow.as_mut().unwrap().answers.answer(&q, false);
        main(&mut h).move_flow.as_mut().unwrap().asking = None;
        main(&mut h).step_move().unwrap();
        h.run_steps(2);
    }
    assert_eq!(main(&mut h).info.as_deref(), Some(cd_core::appt_move::PLANNED_ALREADY_ATTACHED));
    let new_apt = main(&mut h).planned_after.map(|p| p.0).expect("the new appointment opened");
    assert!(main(&mut h).appt_edit.is_some(), "Edit Appointment");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM procedurelog WHERE ProcNum=997958 AND AptNum={new_apt}")), 1, "the free procedure moved");
    assert_eq!(one(&mut h, "SELECT AptNum FROM procedurelog WHERE ProcNum=997959"), 99959, "the attached one stays");
    main(&mut h).info = None;
    h.run_steps(6);
    // Edit Appointment's Close (without saving): Cancel on a new appointment.
    press(&mut h, "Close");
    assert!(main(&mut h).appt_edit.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM appointment WHERE AptNum={new_apt}")), 0, "Cancel deleted it");
    assert!(main(&mut h).schedule.pinboard.iter().any(|p| p.apt_num == 99958), "still on the pinboard");

    // BrokenApptRequiredOnMove, to another day: the break window (Missed), the broken procedure window, then the move.
    main(&mut h).session.db.execute("UPDATE preference SET ValueString='1' WHERE PrefName='BrokenApptRequiredOnMove'", ()).unwrap();
    drop_on(&mut h, 99956, 1, "2027-04-03 10:00", false);
    let q = main(&mut h).move_flow.as_ref().unwrap().asking.clone().unwrap();
    main(&mut h).move_flow.as_mut().unwrap().answers.answer(&q, true);
    main(&mut h).move_flow.as_mut().unwrap().asking = None;
    main(&mut h).step_move().unwrap();
    h.run_steps(3);
    assert!(main(&mut h).move_flow.as_ref().is_some_and(|f| f.breaking), "waiting on the break");
    press(&mut h, "Missed");
    assert_eq!(one(&mut h, "SELECT AptStatus FROM appointment WHERE AptNum=99956"), ApptStatus::Broken.0);
    // The broken procedure window, then any commlog or adjustment the flow offers, with their defaults.
    for _ in 0..6 {
        if main(&mut h).break_flow.is_none() {
            break;
        }
        for label in ["OK", "Save", "No", "Cancel"] {
            if h.query_all_by_role_and_label(Role::Button, label).next().is_some() {
                press(&mut h, label);
                break;
            }
        }
    }
    assert!(main(&mut h).break_flow.is_none(), "the break is done");
    // The move goes on: "Reset Confirmation Status?" may follow.
    for _ in 0..3 {
        let Some(q) = main(&mut h).move_flow.as_ref().and_then(|f| f.asking.clone()) else { break };
        main(&mut h).move_flow.as_mut().unwrap().answers.answer(&q, false);
        main(&mut h).move_flow.as_mut().unwrap().asking = None;
        main(&mut h).step_move().unwrap();
        h.run_steps(2);
    }
    assert!(main(&mut h).move_flow.is_none(), "moved");
    assert_eq!(one(&mut h, "SELECT AptStatus FROM appointment WHERE AptNum=99956"), ApptStatus::Scheduled.0, "scheduled again after the move");
    assert_eq!(one(&mut h, "SELECT DAY(AptDateTime) FROM appointment WHERE AptNum=99956"), 3);
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM procedurelog p JOIN procedurecode c USING(CodeNum) WHERE p.PatNum=9956 AND c.ProcCode='D9986' AND p.ProcStatus=2"), 1, "the missed procedure");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PatNum=9956 AND LogText LIKE 'T4538, 4/3/2027 10:00:00 AM, Broken from the Appts module.'"), 1, "broken at its new time, as 24.3 logs it");
}
