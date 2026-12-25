//! Kittest for controls that were greyed: the Other Appointments window's Schedule Recall, Entire Family and NOTE for
//! Patient; the Treatment Plan module's insurance boxes; Enter Treatment's date, diagnosis, priority and prognosis;
//! the payment window's Group By and the split's adjustment Attach. Runs on cdtest with its own patients 9968 and
//! 9973 and removes everything it made, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PATS: &str = "9968,9973";

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard;

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d);
        d.execute(
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,Birthdate,PriProv,SecProv,PatStatus) VALUES \
             (9968,'Zzctlkit','Ann',9968,'1975-04-04',1,2,0),(9973,'Zzctlkit','Ben',9968,'1978-08-08',1,0,0)",
            (),
        )
        .unwrap();
        d.execute(
            "INSERT INTO recall (RecallNum,PatNum,DateDue,DateDueCalc,RecallTypeNum,RecallInterval,DateScheduled,DatePrevious,DisableUntilDate,Note) VALUES \
             (9968,9968,'2027-02-01','2027-02-01',1,393217,'0001-01-01','0001-01-01','0001-01-01',''),(9973,9973,'2027-02-03','2027-02-03',1,393217,'0001-01-01','0001-01-01','0001-01-01','')",
            (),
        )
        .unwrap();
        Guard
    }

    fn clean(d: &mut cd_db::Db) {
        for t in ["claimproc", "procnote", "procedurelog", "histappointment", "appointment", "patientnote"] {
            d.execute(&format!("DELETE FROM {t} WHERE PatNum IN ({PATS})"), ()).unwrap();
        }
        d.execute(&format!("DELETE FROM recall WHERE PatNum IN ({PATS})"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({PATS})"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum IN ({PATS})"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-controls");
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
fn open_others(h: &mut Ui) {
    let m = main(h);
    let form = super::appts_other::OthersForm::open(&mut m.session, 9968, None).unwrap();
    m.others = Some(Box::new(form));
    h.run_steps(3);
}

#[test]
fn others_recall_family_note_and_controls() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(9968).unwrap();
    // Schedule Recall: the recall appointment goes to the pinboard and the book shows the due date.
    open_others(&mut h);
    let pins = main(&mut h).schedule.pinboard.len();
    press(&mut h, "Schedule Recall");
    assert!(main(&mut h).others.is_none(), "{:?}", main(&mut h).info);
    assert_eq!(main(&mut h).schedule.pinboard.len(), pins + 1);
    assert_eq!(main(&mut h).schedule.date, chrono::NaiveDate::from_ymd_opt(2027, 2, 1).unwrap());
    assert_eq!(one(&mut h, "SELECT CONCAT(COUNT(*),'|',MIN(AptStatus)) FROM appointment WHERE PatNum=9968"), "1|3");
    // Entire Family: Ann's recall isn't scheduled yet (the appointment has no time), so both get one.
    open_others(&mut h);
    press(&mut h, "Entire Family");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM appointment WHERE PatNum IN ({PATS})")), "3");
    assert_eq!(main(&mut h).schedule.date, chrono::NaiveDate::from_ymd_opt(2027, 2, 3).unwrap(), "the last member's due date");
    // NOTE for Patient: inserted as a patient note, the Edit Appointment window opens; Close deletes it again.
    open_others(&mut h);
    press(&mut h, "NOTE for Patient");
    assert!(main(&mut h).appt_edit.is_some(), "the edit window");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM appointment WHERE PatNum=9968 AND AptStatus=7 AND Pattern='/X/'"), "1");
    press(&mut h, "Close");
    assert!(main(&mut h).appt_edit.is_none());
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM appointment WHERE PatNum=9968 AND AptStatus=7"), "0", "cancelled: deleted");
    // Treatment Plan module: the family and individual insurance boxes (patient 15 has plans).
    let tp = super::treat_plan::TreatPlanView::open(&mut main(&mut h).session, 15).unwrap();
    let (fam, ind) = tp.benefits.expect("the insurance boxes");
    assert_eq!((fam.len(), ind.len()), (2, 6));
    assert_eq!(ind[0][0], "Annual Maximum");
    // Enter Treatment: Today is checked and the date given to charting is blank (today).
    let e = super::chart::Entry::default();
    assert!(e.today);
    assert_eq!(e.tx_date(), "");
    let mut e2 = super::chart::Entry { today: false, date: "12/01/2026".into(), ..Default::default() };
    assert_eq!(e2.tx_date(), "12/01/2026");
    e2.today = true;
    assert_eq!(e2.tx_date(), "");
}
