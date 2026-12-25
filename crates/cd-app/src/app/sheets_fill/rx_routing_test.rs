//! Kittest for printing prescriptions (the Rx window's Print and Print Patient Instructions) and routing slips (the
//! appointment menu's Routing Slip and Reports > Routing Slips). Declared as a child module of sheets_fill.rs.
//! Nothing reaches a printer: the printing module's test hook records the jobs, and the tests that set it take turns.
//! Runs on cdtest with its own patient 9980 (a copy of patient 21 under another name), prescription 9980 and
//! appointment 99980, and removes them, their log entries (with their hashes) and the patient note rows it makes,
//! also when it fails part way.
use super::super::{printing, App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9980;
const RX: i64 = 9980;
const APT: i64 = 99980;
const DAY: &str = "2027-03-17";

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        Guard::clean(&mut d);
        d.execute("CREATE TEMPORARY TABLE t9980 AS SELECT * FROM patient WHERE PatNum=21", ()).unwrap();
        d.execute(&format!("UPDATE t9980 SET PatNum={PAT}, Guarantor={PAT}, LName='Zztestrx', FName='Pat', Preferred='', State='CA', PriProv=1"), ()).unwrap();
        d.execute("INSERT INTO patient SELECT * FROM t9980", ()).unwrap();
        d.execute(
            &format!("INSERT INTO rxpat (RxNum,PatNum,RxDate,Drug,Sig,Disp,Refills,ProvNum,Notes,PharmacyNum,IsControlled,SendStatus,RxCui,DosageCode,ErxGuid,IsErxOld,ErxPharmacyInfo,IsProcRequired,ProcNum,DaysOfSupply,PatientInstruction,ClinicNum,UserNum,RxType) VALUES ({RX},{PAT},'{}','Zztest Amoxicillin 500mg','Take one capsule three times a day','21','0',1,'',0,0,0,0,'','',0,'',0,0,0,'Take with food.',0,0,0)", chrono::Local::now().date_naive().format("%Y-%m-%d")),
            (),
        )
        .unwrap();
        d.execute(&format!("INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Op,ProvNum,AptDateTime,ProcDescript,ClinicNum) VALUES ({APT},{PAT},1,'//XX//',1,1,'{DAY} 09:00:00','',0)"), ()).unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        Guard(turn)
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT} OR (l.FKey={RX} AND l.PermType IN (9,76))"), ()).unwrap();
        d.execute("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=0 AND l.PermType=69 AND l.LogText='Batch of Routing Slip printed'", ()).unwrap();
        d.execute(&format!("DELETE FROM rxpat WHERE RxNum={RX}"), ()).unwrap();
        d.execute(&format!("DELETE FROM histappointment WHERE AptNum={APT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM appointment WHERE AptNum={APT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-rx-print");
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
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn jobs() -> Vec<printing::Recorded> {
    printing::HOOK.lock().unwrap().clone().unwrap()
}

#[test]
fn rx_print_and_routing_slips() {
    let _g = Guard::new();
    let mut h = started();
    let today = cd_core::format::short_date_raw(chrono::Local::now().date_naive());
    let max_log = one(&mut h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");

    // Print Patient Instructions: the instructions sheet prints; the window stays open and nothing else is logged.
    main(&mut h).open_rx_edit(RX).unwrap();
    h.run_steps(4);
    press(&mut h, "Print Patient Instructions");
    let j = jobs();
    assert_eq!(j.len(), 1, "{:?}", main(&mut h).info);
    assert_eq!(j[0].pages, 1);
    assert!(j[0].title.ends_with(&format!(" sheet from {today} printed")), "{}", j[0].title);
    assert!(main(&mut h).rx.as_ref().is_some_and(|r| r.edit.is_some()), "the Rx window stays open");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE FKey={RX} AND LogText LIKE 'Printed as:%'")), "0");
    assert_eq!(one(&mut h, &format!("SELECT SendStatus FROM rxpat WHERE RxNum={RX}")), "0", "instructions leave the send status");
    press(&mut h, "Cancel");

    // Print: marked Printed, saved (with its edit entry), printed, "Printed as: ..." logged, the window closes.
    main(&mut h).open_rx_edit(RX).unwrap();
    h.run_steps(4);
    press(&mut h, "Print");
    let j = jobs();
    assert_eq!(j.len(), 2, "{:?}", main(&mut h).info);
    assert_eq!(j[1].title, format!("Rx sheet from {today} printed"));
    assert!(main(&mut h).rx.is_none(), "Print closes the Rx window");
    assert_eq!(one(&mut h, &format!("SELECT SendStatus FROM rxpat WHERE RxNum={RX}")), "3");
    assert_eq!(
        one(&mut h, &format!("SELECT LogText FROM securitylog WHERE FKey={RX} AND PermType=76 AND LogText LIKE 'Printed as:%'")),
        format!("Printed as: {today},Zztest Amoxicillin 500mg,ProvNum:1,Disp:21,Refills:0")
    );
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE FKey={RX} AND PermType=76 AND LogText LIKE 'Send Status of Rx%changed from Unsent to Printed'")), "1");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=69 AND LogText='Rx sheet from {today} printed'")), "1");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sheet WHERE PatNum={PAT}")), "0", "Rx sheets are never saved");

    // The appointment menu's Routing Slip: one slip, printed as a batch with no patient.
    main(&mut h).menu_action(APT, super::super::appts::MenuAction::RoutingSlip).unwrap();
    h.run_steps(2);
    let j = jobs();
    assert_eq!(j.len(), 3);
    assert_eq!(j[2].title, "Batch of Routing Slip printed");
    assert_eq!(j[2].pages, 1);
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PatNum=0 AND PermType=69 AND LogText='Batch of Routing Slip printed'"), "1");
    // A deleted appointment: 24.3's message.
    assert_eq!(main(&mut h).menu_action(99979, super::super::appts::MenuAction::RoutingSlip).unwrap_err(), "Selected appointment no longer exists.");

    // Reports > Routing Slips: the checks, then the day's appointments; a day without any says so.
    main(&mut h).open_reports().unwrap();
    h.run_steps(3);
    h.query_all_by_label("Routing Slips").next().expect("the Routing Slips report").click();
    h.run_steps(4);
    assert!(main(&mut h).reports.as_ref().unwrap().dialog.is_some(), "{:?}", main(&mut h).reports.as_ref().unwrap().notice);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PermType=22 AND LogText='Routing Slips report run.' AND SecurityLogNum > {max_log}")), "1");
    let date_box = h.query_all_by_role(Role::TextInput).last().unwrap();
    date_box.click();
    h.run_steps(1);
    h.query_all_by_role(Role::TextInput).last().unwrap().type_text("x");
    h.run_steps(2);
    press(&mut h, "OK");
    assert_eq!(main(&mut h).reports.as_ref().unwrap().notice.as_deref(), Some("Please fix data entry errors first."));
    main(&mut h).reports.as_mut().unwrap().notice = None;
    h.run_steps(2);
    // Put the fixture's day in the date box and print.
    let fixture_day = cd_core::format::short_date_raw(chrono::NaiveDate::parse_from_str(DAY, "%Y-%m-%d").unwrap());
    let date_box = h.query_all_by_role(Role::TextInput).last().unwrap();
    date_box.click();
    h.run_steps(1);
    h.key_press(egui::Key::End);
    for _ in 0..16 {
        h.key_press(egui::Key::Backspace);
    }
    h.run_steps(1);
    h.query_all_by_role(Role::TextInput).last().unwrap().type_text(&fixture_day);
    h.run_steps(2);
    press(&mut h, "OK");
    let j = jobs();
    assert_eq!(j.len(), 4, "{:?}", main(&mut h).reports.as_ref().map(|r| r.notice.clone()));
    assert_eq!(j[3].title, "Batch of Routing Slip printed");
    assert!(main(&mut h).reports.as_ref().unwrap().dialog.is_none(), "OK closes the window");
    // Clean up the report-run entry this test made.
    main(&mut h).session.db.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PermType=22 AND l.LogText='Routing Slips report run.' AND l.SecurityLogNum > {max_log}"), ()).unwrap();
}
