//! Kittest for Lists > Recall: Sched Patient (the recall appointment on the pinboard, the book on the recall's day) and
//! Postcards (printed through the printing module's test hook, then Yes to the after-print question: a recall commlog
//! and the mailed status for each chosen patient). Runs on cdtest with its own patients 9810-9811 and removes everything
//! it made, also when it fails part way.
use super::printing;
use super::shell::Main;
use super::{App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PATS: &str = "9810,9811";

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>, i64);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        Guard::clean(&mut d, i64::MAX);
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        d.execute(
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,Birthdate,PriProv,SecProv,PatStatus,Address,City,State,Zip) VALUES \
             (9810,'Zzrschedkit','Ann',9810,'1975-04-04',1,2,0,'5 Pine St','Salem','OR','97301'),(9811,'Zzrschedkit','Ben',9810,'1978-08-08',1,0,0,'','','','')",
            (),
        )
        .unwrap();
        d.execute(
            "INSERT INTO recall (RecallNum,PatNum,DateDue,DateDueCalc,RecallTypeNum,RecallInterval,DateScheduled,DatePrevious,DisableUntilDate,Note) VALUES \
             (9810,9810,'2027-02-01','2027-02-01',1,393217,'0001-01-01','0001-01-01','0001-01-01',''),(9811,9811,'2027-02-03','2027-02-03',1,393217,'0001-01-01','0001-01-01','0001-01-01','')",
            (),
        )
        .unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        Guard(turn, max_log)
    }

    fn clean(d: &mut cd_db::Db, max_log: i64) {
        for t in ["claimproc", "procnote", "procedurelog", "histappointment", "appointment", "commlog", "ehrmeasureevent", "patientnote"] {
            d.execute(&format!("DELETE FROM {t} WHERE PatNum IN ({PATS})"), ()).unwrap();
        }
        d.execute(&format!("DELETE FROM recall WHERE RecallNum IN (9810,9811) AND PatNum IN ({PATS})"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum IN ({PATS})"), ()).unwrap();
        d.execute(
            &format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({PATS}) OR (l.SecurityLogNum>{max_log} AND l.LogText IN ('Recall list postcards printed','Recall list labels printed'))"),
            (),
        )
        .unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        Guard::clean(&mut db(), self.1);
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-recall-sched");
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
/// The list showing every date, with the given recalls chosen.
fn choose(h: &mut Ui, recalls: &[i64]) {
    let m = main(h);
    let st = m.recall_list.as_mut().expect("the recall list");
    st.v.filter.date_from = String::new();
    st.v.filter.date_to = String::new();
    // Patients reminded today are listed too (the postcards just reminded them).
    st.v.filter.include_reminded = true;
    m.session.recall_list_fill(&mut st.v).unwrap();
    st.selected = st.v.rows.iter().enumerate().filter(|(_, r)| recalls.contains(&r.recall_num)).map(|(i, _)| i).collect();
    assert_eq!(st.selected.len(), recalls.len(), "the recalls are listed");
}

#[test]
fn recall_list_sched_patient_and_postcards() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).open_recall_list().unwrap();
    h.run_steps(3);
    choose(&mut h, &[9810]);
    press(&mut h, "Sched Patient");
    let m = main(&mut h);
    assert!(m.recall_list.as_ref().unwrap().notice.is_none(), "{:?}", m.recall_list.as_ref().unwrap().notice);
    let pin = m.schedule.pinboard.last().cloned().expect("on the pinboard");
    assert_eq!(pin.pat_num, 9810);
    assert_eq!(m.schedule.date, chrono::NaiveDate::from_ymd_opt(2027, 2, 1).unwrap(), "the book shows the recall's day");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(AptStatus,'|',Op,'|',YEAR(AptDateTime)) FROM appointment WHERE AptNum={}", pin.apt_num)), "3|0|1");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM procedurelog WHERE AptNum={} AND ProcStatus=1", pin.apt_num)), "2", "the prophy recall's procedures");
    // Clear takes the appointment that never got a time away again (as the pinboard's Clear does).
    let n = main(&mut h).schedule.pinboard.len();
    main(&mut h).schedule.pin_selected = Some(n - 1);
    main(&mut h).clear_pin().unwrap();
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM appointment WHERE AptNum={}", pin.apt_num)), "0", "cleared");
    main(&mut h).recall_list = None;
    main(&mut h).open_recall_list().unwrap();
    h.run_steps(3);
    // Postcards for both patients: printed through the hook, then Yes.
    choose(&mut h, &[9810, 9811]);
    press(&mut h, "Postcards");
    let jobs = printing::HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.last().map(|j| (j.title.clone(), j.pages, j.landscape)), Some(("Recall list postcards printed".to_string(), 1, true)));
    assert!(h.query_by_label_contains("Did all the postcards finish printing correctly?").is_some(), "the after-print question");
    press(&mut h, "Yes");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM commlog WHERE PatNum IN ({PATS}) AND Mode_=2 AND Note='Recall reminder.  Mailed Postcard'")), "2");
    let mailed = one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='RecallStatusMailed'");
    assert_eq!(one(&mut h, "SELECT GROUP_CONCAT(RecallStatus ORDER BY RecallNum) FROM recall WHERE RecallNum IN (9810,9811)"), format!("{mailed},{mailed}"));
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM securitylog WHERE LogText='Recall list postcards printed' AND SecurityLogNum>(SELECT MAX(SecurityLogNum)-50 FROM securitylog)"), "1");
    // Labels, answered No: nothing more is written.
    choose(&mut h, &[9810, 9811]);
    press(&mut h, "Labels");
    assert!(h.query_by_label_contains("Change statuses and make commlog entries").is_some());
    press(&mut h, "No");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM commlog WHERE PatNum IN ({PATS})")), "2");
}
