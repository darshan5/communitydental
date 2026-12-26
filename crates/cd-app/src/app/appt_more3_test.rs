//! Blockout Cut-Copy-Paste, FormTasksForAppt and the appointment type prompt on cdtest, with fixtures of our own (a
//! blockout noted "zzap3kt" in 2032, an appointment on patient 17 with two tasks, both inserted at the table's counter).
//! Everything the test adds is removed afterwards, also when it fails part way; the preferences it flips go back.
use super::blockouts::BlockAct;
use super::printing;
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use cd_model::{Appointment, ApptStatus, Schedule, ScheduleOp, ScheduleType, Task, TaskObjectType};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-more3");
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

struct Guard {
    log: i64,
    sig: i64,
    apt: i64,
    tasks: Vec<i64>,
    prefs: Vec<(String, String)>,
    _turn: std::sync::MutexGuard<'static, ()>,
    _prefs: std::sync::MutexGuard<'static, ()>,
}
impl Guard {
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        let nums: Vec<String> = d.rows("SELECT ScheduleNum FROM schedule WHERE SchedDate >= '2032-01-01' AND Note = 'zzap3kt'", ()).unwrap().iter().map(|r| r[0].as_i64().to_string()).collect();
        if !nums.is_empty() {
            let ids = nums.join(",");
            d.execute(&format!("DELETE FROM scheduleop WHERE ScheduleNum IN ({ids})"), ()).unwrap();
            d.execute(&format!("DELETE FROM schedule WHERE ScheduleNum IN ({ids})"), ()).unwrap();
        }
        let sigs: Vec<String> = d.rows("SELECT SignalNum FROM signalod WHERE SignalNum > ? AND DateViewing >= '2032-01-01'", (self.sig,)).unwrap().iter().map(|r| r[0].as_i64().to_string()).collect();
        if !sigs.is_empty() {
            d.execute(&format!("DELETE FROM signalod WHERE SignalNum IN ({})", sigs.join(",")), ()).unwrap();
        }
        for t in &self.tasks {
            d.execute("DELETE FROM task WHERE TaskNum = ?", (*t,)).unwrap();
            d.execute("DELETE FROM taskancestor WHERE TaskNum = ?", (*t,)).unwrap();
        }
        if self.apt != 0 {
            d.execute("DELETE FROM appointment WHERE AptNum = ?", (self.apt,)).unwrap();
        }
        let logs: Vec<String> = d
            .rows("SELECT SecurityLogNum FROM securitylog WHERE SecurityLogNum > ? AND UserNum = 1 AND (LogText LIKE 'Blockout%' OR LogText LIKE 'User: Admin has logged on%')", (self.log,))
            .unwrap()
            .iter()
            .map(|r| r[0].as_i64().to_string())
            .collect();
        if !logs.is_empty() {
            d.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum IN ({})", logs.join(",")), ()).unwrap();
        }
        for (n, v) in &self.prefs {
            d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v.clone(), n.clone())).unwrap();
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn blockout_ccp_tasks_for_appt_and_type_prompt() {
    let prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = Db::connect(&settings()).unwrap();
    assert_eq!(d.rows("SELECT COUNT(*) FROM schedule WHERE SchedDate >= '2032-01-01'", ()).unwrap()[0][0].as_i64(), 0, "foreign 2032 blockouts");
    let log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
    let mut prefs = vec![];
    for n in ["TasksForApptAllowMultiple", "AppointmentTypeShowPrompt"] {
        prefs.push((n.to_string(), d.pref(n).unwrap().unwrap_or_default()));
    }
    let mut g = Guard { log, sig, apt: 0, tasks: vec![], prefs, _turn: turn, _prefs: prefs_turn };
    // The blockout to copy: Monday 3/1/2032, Dr. Brian Albert's operatory, 9-10.
    let mut s = Schedule { sched_date: chrono::NaiveDate::from_ymd_opt(2032, 3, 1).unwrap(), start_time: chrono::Duration::hours(9), stop_time: chrono::Duration::hours(10), sched_type: ScheduleType::Blockout, blockout_type: 248, note: "zzap3kt".into(), ..Default::default() };
    d.insert(&mut s).unwrap();
    let mut so = ScheduleOp { schedule_num: s.schedule_num, operatory_num: 1, ..Default::default() };
    d.insert(&mut so).unwrap();

    let mut h = started();
    let at = |day: u32| chrono::NaiveDate::from_ymd_opt(2032, 3, day).unwrap().and_hms_opt(9, 0, 0).unwrap();
    main(&mut h).schedule.view = None;
    main(&mut h).blockout_action(1, at(1), BlockAct::CutCopyPaste).unwrap();
    h.run_steps(4);
    assert!(h.query_all_by_label("Clipboard Contents").next().is_some());
    press(&mut h, "Copy Day");
    assert!(main(&mut h).schedule.blockout.is_none(), "Copy Day closes the window");
    main(&mut h).blockout_action(1, at(2), BlockAct::CutCopyPaste).unwrap();
    h.run_steps(4);
    let clip = h.query_all_by_role(Role::TextInput).map(|n| n.value().unwrap_or_default()).collect::<Vec<_>>();
    assert!(clip.iter().any(|v| v == "3/1/2032"), "clipboard shows the copied day: {clip:?}");
    press(&mut h, "Paste");
    let rows = d.rows("SELECT SchedDate, StartTime, (SELECT GROUP_CONCAT(OperatoryNum) FROM scheduleop o WHERE o.ScheduleNum = s.ScheduleNum) FROM schedule s WHERE SchedDate >= '2032-01-01' AND Note = 'zzap3kt' ORDER BY SchedDate", ()).unwrap();
    assert_eq!(rows.len(), 2, "pasted onto 3/2/2032");
    assert_eq!(rows[1][0].as_date().to_string(), "2032-03-02");
    assert_eq!(rows[1][2].as_str(), "1");
    let text = d.rows("SELECT LogText FROM securitylog WHERE SecurityLogNum > ? AND LogText LIKE 'Blockouts for operatories%'", (log,)).unwrap();
    assert!(text[0][0].as_str().ends_with("copied from 3/1/2032 and pasted to 3/2/2032"), "{}", text[0][0].as_str());
    // Pasting back onto the copied day is refused.
    main(&mut h).blockout_action(1, at(1), BlockAct::CutCopyPaste).unwrap();
    h.run_steps(4);
    press(&mut h, "Paste");
    assert!(h.query_all_by_label("Not allowed to paste back onto the same date as is on the clipboard.").next().is_some());
    press(&mut h, "OK");
    press(&mut h, "Close");

    // FormTasksForAppt: an appointment with two tasks, multiple tasks per appointment off.
    d.execute("UPDATE preference SET ValueString = '0' WHERE PrefName = 'TasksForApptAllowMultiple'", ()).unwrap();
    let mut a = Appointment { pat_num: 17, apt_status: ApptStatus::Scheduled, pattern: "//XX//".into(), apt_date_time: at(3), op: 1, prov_num: 1, ..Default::default() };
    d.insert(&mut a).unwrap();
    g.apt = a.apt_num;
    for (i, text) in ["Zzap3 first", "Zzap3 second"].iter().enumerate() {
        let mut t = Task { task_list_num: 0, key_num: a.apt_num, object_type: TaskObjectType::Appointment, descript: (*text).into(), user_num: 1, date_time_entry: at(3) + chrono::Duration::minutes(i as i64), ..Default::default() };
        d.insert(&mut t).unwrap();
        g.tasks.push(t.task_num);
    }
    main(&mut h).appt_task_start(a.apt_num).unwrap();
    h.run_steps(4);
    let list = main(&mut h).appt_task_test_list().expect("FormTasksForAppt open");
    assert_eq!(list.len(), 2);
    assert!(list.iter().any(|r| r.contains("Zzap3 first")) && list.iter().any(|r| r.contains("Zzap3 second")), "{list:?}");

    // The type prompt: only with AppointmentTypeShowPrompt on, never for a patient note.
    assert!(main(&mut h).session.appt_type_prompt(&a).unwrap().is_none());
    d.execute("UPDATE preference SET ValueString = '1' WHERE PrefName = 'AppointmentTypeShowPrompt'", ()).unwrap();
    assert!(main(&mut h).session.appt_type_prompt(&a).unwrap().is_some());
    let note = Appointment { apt_status: ApptStatus::PtNote, ..a.clone() };
    assert!(main(&mut h).session.appt_type_prompt(&note).unwrap().is_none());
    drop(h);
    g.clean();
}
