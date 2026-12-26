//! The appointment openings search on cdtest: the panel's Search with a pinboard appointment, the box's own Search
//! from a date, Hygienists and More, the empty-pinboard refusal, and the Advanced window's search and row click.
//! Fixtures of our own (a patient, the pinboard appointment, one booked appointment and two provider schedules in
//! April 2030) are inserted at the tables' counters and removed afterwards, also when the test fails part way.
use super::printing;
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_db::{Db, Settings};
use chrono::NaiveDate;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-search");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 1000.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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
/// The top window's button (the panel and the book have buttons with the same names underneath).
fn press(h: &mut Ui, label: &str) {
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(6);
}
fn message(h: &mut Ui) -> Option<String> {
    h.state().message.as_ref().map(|m| m.0.clone())
}

#[derive(Default)]
struct Guard {
    log: i64,
    pat: i64,
    apts: Vec<i64>,
    scheds: Vec<i64>,
    sops: Vec<i64>,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        let list = |v: &[i64]| if v.is_empty() { "0".to_string() } else { v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",") };
        let _ = d.execute(&format!("DELETE FROM scheduleop WHERE ScheduleOpNum IN ({})", list(&self.sops)), ());
        let _ = d.execute(&format!("DELETE FROM schedule WHERE ScheduleNum IN ({})", list(&self.scheds)), ());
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
        if self.pat != 0 {
            let _ = d.execute(&format!("DELETE FROM patient WHERE PatNum = {}", self.pat), ());
        }
    }
}

#[test]
fn appointment_openings_search_and_advanced() {
    let _turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = Db::connect(&settings()).unwrap();
    let one = |d: &mut Db, sql: &str| d.rows(sql, ()).unwrap()[0][0].as_i64();
    assert_eq!(one(&mut d, "SELECT COUNT(*) FROM schedule WHERE SchedDate BETWEEN '2030-04-01' AND '2030-04-30'"), 0, "April 2030 is free of schedules");
    let mut g = Guard::default();
    g.log = one(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let ins = |d: &mut Db, sql: &str| -> i64 {
        d.execute(sql, ()).unwrap();
        d.rows("SELECT LAST_INSERT_ID()", ()).unwrap()[0][0].as_i64()
    };
    g.pat = ins(&mut d, "INSERT INTO patient (LName,FName,PatStatus,PriProv,BillingType,Birthdate) VALUES ('Zzsearchkt','Ann',0,1,40,'1980-01-01')");
    d.execute(&format!("UPDATE patient SET Guarantor = {0} WHERE PatNum = {0}", g.pat), ()).unwrap();
    // The pinboard appointment: on the unscheduled list, an hour for provider 1 (not a hygiene appointment).
    let pin = ins(&mut d, &format!("INSERT INTO appointment (PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,AptDateTime,ProcDescript) VALUES ({},3,'//XXXXXXXX//',0,0,1,'0001-01-01 00:00:00','zzsearchkt')", g.pat));
    g.apts.push(pin);
    // Tuesday 4/2: provider 1 in operatory 1 from 8 to noon, booked 8-9. Wednesday 4/3: 1 pm to 5 pm.
    g.apts.push(ins(&mut d, &format!("INSERT INTO appointment (PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,AptDateTime,ProcDescript) VALUES ({},1,'XXXXXXXXXXXX',0,1,1,'2030-04-02 08:00:00','zzsearchkt')", g.pat)));
    for (date, start, stop) in [("2030-04-02", "08:00:00", "12:00:00"), ("2030-04-03", "13:00:00", "17:00:00")] {
        let s = ins(&mut d, &format!("INSERT INTO schedule (SchedDate,StartTime,StopTime,SchedType,ProvNum,Note,Status) VALUES ('{date}','{start}','{stop}',1,1,'zzsearchkt',0)"));
        g.scheds.push(s);
        g.sops.push(ins(&mut d, &format!("INSERT INTO scheduleop (ScheduleNum,OperatoryNum) VALUES ({s},1)")));
    }

    let mut h = started();
    main(&mut h).module = Module::Appointments;
    main(&mut h).schedule.view = Some(0);
    main(&mut h).schedule.date = NaiveDate::from_ymd_opt(2030, 4, 1).unwrap();
    h.run_steps(6);
    // No pinboard appointment: butSearch_Click refuses.
    press(&mut h, "Search");
    assert_eq!(message(&mut h).as_deref(), Some("An appointment must be placed on the pinboard before a search can be done."));
    h.state_mut().message = None;
    // One pinboard appointment: it is chosen, and the box opens with its provider.
    let item = main(&mut h).session.pin_item(pin).unwrap().expect("the pinboard item");
    main(&mut h).schedule.pinboard.push(item);
    press(&mut h, "Search");
    assert_eq!(message(&mut h), None);
    {
        let m = main(&mut h);
        assert_eq!(m.schedule.pin_selected, Some(0));
        let b = m.schedule.panel.search.as_ref().expect("the Openings in View box");
        assert_eq!(b.provs.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), vec!["DOC1"], "the appointment's provider");
    }
    assert!(h.query_all_by_label_contains("Openings in View").next().is_some());
    // From 4/1/2030: Tuesday at 9 (after the booked hour), then Wednesday at 1 pm; the book shows the first.
    main(&mut h).schedule.panel.search.as_mut().unwrap().date = "4/1/2030".into();
    h.run_steps(4);
    press(&mut h, "Search");
    assert_eq!(message(&mut h), None);
    {
        let m = main(&mut h);
        let r = &m.schedule.panel.search.as_ref().unwrap().results;
        assert!(r.len() >= 2, "openings found: {r:?}");
        assert_eq!(r[0].date_time.to_string(), "2030-04-02 09:00:00");
        assert_eq!(r[1].date_time.to_string(), "2030-04-03 13:00:00");
        assert_eq!(m.schedule.date, NaiveDate::from_ymd_opt(2030, 4, 2).unwrap(), "the book jumps to the first opening");
    }
    assert!(h.query_all_by_label_contains("9:00 AM").next().is_some(), "the opening's time is listed");
    // A click on the second opening shows that day.
    h.get_all_by_label("1:00 PM").last().expect("the second opening").click();
    h.run_steps(6);
    assert_eq!(main(&mut h).schedule.date, NaiveDate::from_ymd_opt(2030, 4, 3).unwrap());
    // More: on from the last opening's day.
    let last = main(&mut h).schedule.panel.search.as_ref().unwrap().results.last().unwrap().date_time.date();
    press(&mut h, "More");
    assert_eq!(main(&mut h).schedule.panel.search.as_ref().unwrap().date, cd_core::format::short_date(last));
    // Hygienists: the view's hygienists.
    press(&mut h, "Hygienists");
    {
        let b = main(&mut h).schedule.panel.search.as_ref().unwrap();
        assert!(!b.provs.is_empty() && b.provs.iter().all(|p| p.1.starts_with("HYG")), "the hygienists: {:?}", b.provs);
    }
    h.state_mut().message = None;
    // Advanced: provider 1 from 4/1/2030.
    press(&mut h, "Advanced");
    assert_eq!(message(&mut h), None);
    {
        let w = main(&mut h).schedule.panel.adv.as_mut().expect("the Advanced window");
        assert!(w.selected.iter().all(|p| *p != 1), "the box's hygienists carried over, not provider 1");
        w.from = "4/1/2030".into();
        w.to = "4/30/2030".into();
        w.selected = vec![1];
    }
    press(&mut h, "Search");
    {
        let w = main(&mut h).schedule.panel.adv.as_ref().unwrap();
        assert_eq!(w.error, None);
        assert_eq!(w.results.iter().map(|o| o.date_time.to_string()).collect::<Vec<_>>(), vec!["2030-04-02 09:00:00", "2030-04-03 13:00:00"]);
    }
    assert!(h.query_all_by_label_contains("Tuesday").next().is_some(), "the Day column");
    // None and no blockout type: refused.
    main(&mut h).schedule.panel.adv.as_mut().unwrap().selected = vec![0];
    press(&mut h, "Search");
    let err = main(&mut h).schedule.panel.adv.as_ref().unwrap().error.clone();
    let behavior = one(&mut d, "SELECT CAST(ValueString AS SIGNED) FROM preference WHERE PrefName = 'AppointmentSearchBehavior'");
    assert_eq!(err.as_deref(), Some(if behavior == 0 { "Please pick a provider." } else { "Please pick a provider and/or a blockout type." }));
    press(&mut h, "Close");
    assert!(main(&mut h).schedule.panel.adv.is_none());
    // The box closes.
    press(&mut h, "Close");
    assert!(main(&mut h).schedule.panel.search.is_none());
    main(&mut h).schedule.pinboard.clear();
    main(&mut h).schedule.pin_selected = None;
    drop(h);
    drop(g);
}
