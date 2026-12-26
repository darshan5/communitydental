//! The Appointments module's right-hand panel on cdtest: the lab summary, the Prov / Emp / Waiting / Reminders tabs,
//! a confirmation status set from the list, the calendar picking a day (and a week in week view) and its Today link.
//! Fixtures of our own (a patient, two appointments, a lab case, an employee, two schedules in June 2031) are inserted
//! at the tables' counters and removed afterwards, also when the test fails part way.
use super::printing;
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_db::{Db, Settings};
use chrono::{Local, NaiveDate};
use eframe::egui;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-panel");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 1000.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Log on").click();
    h.run_steps(4);
    h
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}
fn click(h: &mut Ui, label: &str) {
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no {label}")).click();
    h.run_steps(5);
}
fn shows(h: &Ui, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

#[derive(Default)]
struct Guard {
    log: i64,
    sig: i64,
    hist: i64,
    pat: i64,
    apts: Vec<i64>,
    lab: i64,
    emp: i64,
    scheds: Vec<i64>,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        let list = |v: &[i64]| if v.is_empty() { "0".to_string() } else { v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",") };
        let _ = d.execute(&format!("DELETE FROM labcase WHERE LabCaseNum = {}", self.lab), ());
        let _ = d.execute(&format!("DELETE FROM schedule WHERE ScheduleNum IN ({})", list(&self.scheds)), ());
        let _ = d.execute(&format!("DELETE FROM employee WHERE EmployeeNum = {}", self.emp), ());
        let _ = d.execute(&format!("DELETE FROM histappointment WHERE HistApptNum > {} AND AptNum IN ({})", self.hist, list(&self.apts)), ());
        let _ = d.execute(&format!("DELETE FROM appointment WHERE AptNum IN ({})", list(&self.apts)), ());
        let logs: Vec<String> = d
            .rows(
                "SELECT SecurityLogNum FROM securitylog WHERE SecurityLogNum > ? AND ((PatNum = ? AND PatNum != 0) OR (UserNum = 1 AND (LogText LIKE 'User: Admin has logged on%' OR LogText LIKE 'Daily appointment view for %')))",
                (self.log, self.pat),
            )
            .unwrap()
            .iter()
            .map(|r| r[0].as_i64().to_string())
            .collect();
        if !logs.is_empty() {
            let _ = d.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum IN ({})", logs.join(",")), ());
        }
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum > {} AND IType = 68 AND ((FKeyType = 'PatNum' AND FKey = {} AND FKey != 0) OR (FKeyType IN ('Provider','Operatory') AND DateViewing = '2031-06-11'))", self.sig, self.pat), ());
        if self.pat != 0 {
            let _ = d.execute(&format!("DELETE FROM patient WHERE PatNum = {}", self.pat), ());
        }
    }
}

#[test]
fn appointment_panel_tabs_confirm_and_calendar() {
    let _turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = Db::connect(&settings()).unwrap();
    let one = |d: &mut Db, sql: &str| d.rows(sql, ()).unwrap()[0][0].as_i64();
    let mut g = Guard::default();
    g.log = one(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    g.sig = one(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    g.hist = one(&mut d, "SELECT IFNULL(MAX(HistApptNum),0) FROM histappointment");
    let ins = |d: &mut Db, sql: &str| -> i64 {
        d.execute(sql, ()).unwrap();
        d.rows("SELECT LAST_INSERT_ID()", ()).unwrap()[0][0].as_i64()
    };
    g.pat = ins(&mut d, "INSERT INTO patient (LName,FName,PatStatus,PriProv,BillingType,Birthdate) VALUES ('Zzpanelkt','Ann',0,1,40,'1980-01-01')");
    d.execute(&format!("UPDATE patient SET Guarantor = {0} WHERE PatNum = {0}", g.pat), ()).unwrap();
    let op = one(&mut d, "SELECT OperatoryNum FROM operatory WHERE IsHidden = 0 ORDER BY ItemOrder, OperatoryNum LIMIT 1");
    let now = Local::now().naive_local();
    let today = now.date();
    let arrived = (now - chrono::TimeDelta::minutes(12)).format("%Y-%m-%d %H:%M:%S");
    let apt_at = (now - chrono::TimeDelta::minutes(15)).format("%Y-%m-%d %H:%M:%S");
    g.apts.push(ins(
        &mut d,
        &format!("INSERT INTO appointment (PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,AptDateTime,DateTimeArrived,DateTimeSeated,DateTimeDismissed,ProcDescript) VALUES ({},1,'XX',19,{op},1,'{apt_at}','{arrived}','{today} 00:00:00','{today} 00:00:00','zzpanelkt')", g.pat),
    ));
    g.apts.push(ins(&mut d, &format!("INSERT INTO appointment (PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,AptDateTime,ProcDescript) VALUES ({},1,'XXXX',19,{op},1,'2031-06-11 10:00:00','zzpanelkt')", g.pat)));
    g.lab = ins(&mut d, &format!("INSERT INTO labcase (PatNum,LaboratoryNum,AptNum,ProvNum,DateTimeCreated,Instructions) VALUES ({},1,{},1,'{today} 08:00:00','zzpanelkt')", g.pat, g.apts[1]));
    g.emp = ins(&mut d, "INSERT INTO employee (LName,FName,IsHidden) VALUES ('Zzpanelkt','Zoe',0)");
    g.scheds.push(ins(&mut d, "INSERT INTO schedule (SchedDate,StartTime,StopTime,SchedType,ProvNum,Note,Status) VALUES ('2031-06-11','08:00:00','12:00:00',1,1,'zzpanelkt prov',0)"));
    g.scheds.push(ins(&mut d, &format!("INSERT INTO schedule (SchedDate,StartTime,StopTime,SchedType,EmployeeNum,Note,Status) VALUES ('2031-06-11','13:00:00','17:00:00',3,{},'zzpanelkt emp',0)", g.emp)));

    let mut h = started();
    main(&mut h).module = Module::Appointments;
    main(&mut h).schedule.view = Some(0);
    main(&mut h).schedule.date = NaiveDate::from_ymd_opt(2031, 6, 11).unwrap();
    h.run_steps(6);
    assert_eq!(h.state().message, None);
    assert!(shows(&h, "1 NOT RECEIVED"), "FillLab: our case is not received");
    assert!(shows(&h, "Daily Prod") && shows(&h, "Daily Goal"));
    assert!(shows(&h, "Wed") && shows(&h, "-  Jun 11"), "labelDate and labelDate2");
    click(&mut h, "Prov");
    assert!(shows(&h, "zzpanelkt prov") && shows(&h, "8:00-12:00"), "the provider schedule");
    click(&mut h, "Emp");
    assert!(shows(&h, "Zoe") && shows(&h, "1:00-5:00"), "the employee schedule");
    click(&mut h, "Waiting");
    assert!(shows(&h, "Zzpanelkt, Ann"), "the waiting room, Last, First for the none view");
    assert!(shows(&h, "0:12:"), "waited twelve minutes");
    // A confirmation status on the selected appointment.
    main(&mut h).schedule.selected_apt = g.apts[1];
    h.run_steps(2);
    let confirmed = d.rows("SELECT ItemValue, DefNum FROM definition WHERE Category = 2 AND IsHidden = 0 AND DefNum != 19 ORDER BY ItemOrder LIMIT 1", ()).unwrap();
    let (value, def) = (confirmed[0][0].as_str(), confirmed[0][1].as_i64());
    click(&mut h, &value);
    assert_eq!(h.state().message, None);
    assert_eq!(one(&mut d, &format!("SELECT Confirmed FROM appointment WHERE AptNum = {}", g.apts[1])), def);
    assert_eq!(
        one(&mut d, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {} AND PatNum = {} AND PermType = 120 AND LogText LIKE '%from the appointment module.'", g.log, g.pat)),
        1,
        "the status change is logged"
    );
    // The calendar: a day, then a week in week view, then Today.
    click(&mut h, "Thursday, June 12, 2031");
    assert_eq!(main(&mut h).schedule.date, NaiveDate::from_ymd_opt(2031, 6, 12).unwrap());
    click(&mut h, "Week");
    click(&mut h, "Wednesday, June 18, 2031");
    {
        let m = main(&mut h);
        assert_eq!(m.schedule.date, NaiveDate::from_ymd_opt(2031, 6, 18).unwrap());
        let w = m.schedule.week_data.as_ref().expect("the week");
        assert!(w.start <= m.schedule.date && m.schedule.date <= w.end, "the calendar picks that week");
    }
    click(&mut h, "Day");
    // Forward three months.
    click(&mut h, "3");
    assert_eq!(main(&mut h).schedule.date, NaiveDate::from_ymd_opt(2031, 9, 18).unwrap());
    click(&mut h, &format!("Today: {}", today.format("%-m/%-d/%Y")));
    assert_eq!(main(&mut h).schedule.date, today);
    assert!(h.query_all_by_label_contains("Reminders").next().is_some(), "the Reminders tab");
}
