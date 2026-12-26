//! The appointment book's week view on cdtest: the Week toggle, the week's days, dragging an appointment of our own
//! (patient 17, in March 2033, inserted at the table's counter) to the next day, and back to the Day view. Everything
//! the test adds is removed afterwards, also when it fails part way.
use super::printing;
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_db::{Db, Settings};
use cd_model::{Appointment, ApptStatus};
use chrono::{NaiveDate, TimeDelta};
use eframe::egui;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-week");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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
    h.run_steps(4);
}

struct Guard {
    log: i64,
    sig: i64,
    apt: i64,
    _turn: std::sync::MutexGuard<'static, ()>,
}
impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        let mut d = Db::connect(&settings()).unwrap();
        if self.apt != 0 {
            d.execute("DELETE FROM appointment WHERE AptNum = ?", (self.apt,)).unwrap();
            d.execute("DELETE FROM histappointment WHERE AptNum = ?", (self.apt,)).unwrap();
        }
        let logs: Vec<String> = d
            .rows("SELECT SecurityLogNum FROM securitylog WHERE SecurityLogNum > ? AND ((FKey = ? AND ?) OR (UserNum = 1 AND (LogText LIKE 'User: Admin has logged on%' OR LogText LIKE 'Daily appointment view for %')))", (self.log, self.apt, self.apt != 0))
            .unwrap()
            .iter()
            .map(|r| r[0].as_i64().to_string())
            .collect();
        if !logs.is_empty() {
            d.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum IN ({})", logs.join(",")), ()).unwrap();
        }
        // The move's signals: dated in 2033, or about our appointment.
        let sigs: Vec<String> = d
            .rows("SELECT SignalNum FROM signalod WHERE SignalNum > ? AND (DateViewing >= '2033-01-01' OR (FKey = ? AND ?))", (self.sig, self.apt, self.apt != 0))
            .unwrap()
            .iter()
            .map(|r| r[0].as_i64().to_string())
            .collect();
        if !sigs.is_empty() {
            d.execute(&format!("DELETE FROM signalod WHERE SignalNum IN ({})", sigs.join(",")), ()).unwrap();
        }
    }
}

#[test]
fn week_view_shows_the_week_and_drags_between_days() {
    let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = Db::connect(&settings()).unwrap();
    let max = |d: &mut Db, sql: &str| d.rows(sql, ()).unwrap()[0][0].as_i64();
    let log = max(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let sig = max(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    let mut g = Guard { log, sig, apt: 0, _turn: turn };
    // The none view's first operatory.
    let op = max(&mut d, "SELECT OperatoryNum FROM operatory WHERE IsHidden = 0 ORDER BY ItemOrder, OperatoryNum LIMIT 1");
    // Tuesday 3/8/2033 at 10:00.
    let tuesday = NaiveDate::from_ymd_opt(2033, 3, 8).unwrap();
    let mut a = Appointment { pat_num: 17, apt_status: ApptStatus::Scheduled, pattern: "//XX//".into(), apt_date_time: tuesday.and_hms_opt(10, 0, 0).unwrap(), op, prov_num: 1, proc_descript: "Zzweek test".into(), ..Default::default() };
    d.insert(&mut a).unwrap();
    g.apt = a.apt_num;

    let mut h = started();
    main(&mut h).module = Module::Appointments;
    main(&mut h).schedule.view = Some(0);
    main(&mut h).schedule.date = tuesday;
    h.run_steps(4);
    click(&mut h, "Week");
    h.run_steps(4);
    assert_eq!(h.state().message, None);
    let monday = main(&mut h).session.week_starts_monday().unwrap();
    {
        let m = main(&mut h);
        assert!(m.schedule.week);
        let w = m.schedule.week_data.as_ref().expect("the week is loaded");
        assert_eq!(w.start, if monday { NaiveDate::from_ymd_opt(2033, 3, 7).unwrap() } else { NaiveDate::from_ymd_opt(2033, 3, 6).unwrap() });
        assert_eq!(w.end, w.start + TimeDelta::days(6));
        assert!(w.days.iter().any(|x| x.blocks.iter().any(|b| b.apt_num == a.apt_num)), "our appointment is on the week");
    }
    let heading = if monday { "Monday, March 7, 2033 - Sunday, March 13, 2033" } else { "Sunday, March 6, 2033 - Saturday, March 12, 2033" };
    assert!(h.query_by_label(heading).is_some(), "the week's range is the heading");
    // Where it is drawn, and how wide a day is.
    let (rect, day_w) = {
        let m = main(&mut h);
        let w = m.schedule.week_data.as_ref().unwrap();
        let i = w.days.iter().flat_map(|x| x.blocks.iter()).position(|b| b.apt_num == a.apt_num).unwrap();
        let cols = w.days[0].columns.len() as f32;
        (m.schedule.drawn[i].0, m.schedule.drawn[i].0.width() * cols)
    };
    assert!(rect.width() > 2.0, "drawn in its narrow operatory column");
    // Drag it one day to the right: Wednesday, same operatory and time.
    let from = rect.center();
    let to = from + egui::vec2(day_w, 0.0);
    h.hover_at(from);
    h.run_steps(2);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.run_steps(2);
    for k in 1..=6 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(4);
    assert!(h.query_by_label("Move Appointment?").is_some(), "24.3 asks first");
    click(&mut h, "Yes");
    for _ in 0..6 {
        if h.query_by_label("Change provider?").is_some() || h.query_by_label("Reset Confirmation Status?").is_some() {
            click(&mut h, "Yes");
        }
    }
    let after = d.select_one::<Appointment>(a.apt_num).unwrap().unwrap();
    assert_eq!(after.apt_date_time, a.apt_date_time + TimeDelta::days(1), "Wednesday, same time");
    assert_eq!(after.op, op, "same operatory");
    h.run_steps(4);
    {
        let m = main(&mut h);
        let w = m.schedule.week_data.as_ref().expect("still the week");
        let wed = w.days.iter().find(|x| x.date == tuesday + TimeDelta::days(1)).unwrap();
        assert!(wed.blocks.iter().any(|b| b.apt_num == a.apt_num), "drawn on Wednesday after the move");
    }
    // Print: the week's printout, one page across (through the test hook, not a printer).
    *printing::HOOK.lock().unwrap() = Some(vec![]);
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Print").last().expect("Print").click_accesskit();
    h.run_steps(4);
    assert!(main(&mut h).schedule.print.is_some(), "the Print Setup window: {:?}", h.state().message);
    let saved = main(&mut h).session.appt_print_setup_open().unwrap();
    main(&mut h).schedule.print.as_mut().unwrap().setup = saved.clone();
    h.run_steps(2);
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, "OK").last().expect("OK").click_accesskit();
    h.run_steps(4);
    assert!(main(&mut h).schedule.print.is_none(), "closed after printing: {:?}", h.state().message);
    {
        let jobs = printing::HOOK.lock().unwrap().clone().unwrap();
        assert_eq!(jobs.len(), 1);
        let week = main(&mut h).schedule.week_data.clone().unwrap();
        let doc = cd_core::appt_print::layout_week(&week, &saved.opts());
        assert_eq!(jobs[0].pages, doc.pages.len());
        assert_eq!(jobs[0].landscape, saved.landscape);
    }
    // Back to one day.
    click(&mut h, "Day");
    h.run_steps(4);
    assert!(!main(&mut h).schedule.week);
    assert!(main(&mut h).schedule.week_data.is_none());
    assert_eq!(h.state().message, None);
}
