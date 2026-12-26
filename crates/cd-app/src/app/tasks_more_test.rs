//! Kittest for the Tasks pieces after the first build: the dated trunk automation (repeating lists and tasks copied
//! onto the date), Search, the task's history, Reply, Change User, task popups and the Search window. Runs on cdtest
//! with its own lists and tasks (named Zztkmore), puts back User's inbox and removes everything it made, also when it
//! fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_core::tasks::TaskTab;
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

fn max(d: &mut cd_db::Db, t: &str, k: &str) -> i64 {
    d.rows(&format!("SELECT IFNULL(MAX({k}),0) FROM {t}"), ()).unwrap()[0][0].as_i64()
}

struct Guard {
    sig: i64,
    log: i64,
    inbox: i64,
}

const MINE: &str = "SELECT TaskNum FROM task WHERE Descript LIKE 'Zztkmore%'";

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        let g = Guard {
            sig: max(&mut d, "signalod", "SignalNum"),
            log: max(&mut d, "securitylog", "SecurityLogNum"),
            inbox: d.rows("SELECT TaskListInBox FROM userod WHERE UserNum=2", ()).unwrap()[0][0].as_i64(),
        };
        clean(&mut d);
        for sql in [
            "INSERT INTO tasklist (TaskListNum,Descript,Parent,DateTL,IsRepeating,DateType,FromNum,ObjectType,DateTimeEntry,GlobalTaskFilterType,TaskListStatus) VALUES (9871,'Zztkmore Rep',0,'0001-01-01',1,1,0,0,'2026-01-01 08:00:00',0,0),(9872,'Zztkmore Subs',0,'0001-01-01',0,0,0,0,'2026-01-01 08:00:00',0,0)",
            "INSERT INTO task (TaskNum,TaskListNum,DateTask,Descript,TaskStatus,IsRepeating,DateType,DateTimeEntry,UserNum,DateTimeFinished,DateTimeOriginal) VALUES \
             (9871,0,'0001-01-01','Zztkmore RepTask',0,1,1,'2026-01-01 09:00:00',1,'0001-01-01','2026-01-01 09:00:00'),\
             (9872,2,'0001-01-01','Zztkmore Hist',0,0,0,'2026-01-02 09:00:00',2,'0001-01-01','2026-01-02 09:00:00'),\
             (9873,9872,'0001-01-01','Zztkmore Popup',0,0,0,'2026-01-02 09:00:00',2,'0001-01-01','2026-01-02 09:00:00')",
            "INSERT INTO taskancestor (TaskNum,TaskListNum) VALUES (9872,2),(9873,9872)",
            "INSERT INTO tasknote (TaskNum,UserNum,DateTimeNote,Note) VALUES (9872,2,'2026-01-02 10:00:00','Zztkmore note')",
            "INSERT INTO taskhist (UserNumHist,DateTStamp,TaskNum,TaskListNum,DateTask,Descript,TaskStatus,DateTimeEntry,UserNum,DateTimeFinished,DateTimeOriginal) VALUES (2,'2026-01-02 09:30:00',9872,1,'0001-01-01','Zztkmore Hist',0,'2026-01-02 09:00:00',2,'0001-01-01','2026-01-02 09:00:00')",
            "INSERT INTO tasksubscription (UserNum,TaskListNum) VALUES (1,9872)",
            "UPDATE userod SET TaskListInBox=2 WHERE UserNum=2",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
}

fn clean(d: &mut cd_db::Db) {
    let nums: Vec<String> = d.rows(&format!("{MINE} OR FromNum IN (9871)"), ()).unwrap().iter().map(|r| r[0].as_i64().to_string()).collect();
    let list = if nums.is_empty() { "0".to_string() } else { nums.join(",") };
    for t in ["tasknote", "taskancestor", "taskunread", "taskhist", "taskattachment"] {
        let _ = d.execute(&format!("DELETE FROM {t} WHERE TaskNum IN ({list})"), ());
    }
    let _ = d.execute(&format!("DELETE FROM task WHERE TaskNum IN ({list})"), ());
    let _ = d.execute("DELETE FROM tasksubscription WHERE UserNum=1 AND TaskListNum=9872", ());
    let _ = d.execute("DELETE FROM tasklist WHERE Descript LIKE 'Zztkmore%'", ());
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = db();
        let nums: Vec<String> = d.rows(&format!("{MINE} OR FromNum IN (9871)"), ()).unwrap().iter().map(|r| r[0].as_i64().to_string()).collect();
        let list = if nums.is_empty() { "0".to_string() } else { nums.join(",") };
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND ((FKeyType='Task' AND FKey IN ({list})) OR (IType IN (90,91) AND FKey IN (0,1,2,9872)))", self.sig), ());
        let _ = d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.FKey IN ({list})", self.log), ());
        clean(&mut d);
        let _ = d.execute("UPDATE userod SET TaskListInBox=? WHERE UserNum=2", (self.inbox,));
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-tasksmore");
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
fn one(h: &mut Ui, sql: &str) -> i64 {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_i64()).unwrap_or_default()
}

#[test]
fn dated_trunk_search_history_reply_change_user_and_popups() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    // By Date on 3/3/2027: the repeating list and task are copied onto the date, once.
    {
        let s = &mut main(&mut h).session;
        let mut v = s.tasks_open().unwrap();
        v.date = chrono::NaiveDate::from_ymd_opt(2027, 3, 3).unwrap();
        s.tasks_tab(&mut v, TaskTab::ByDate).unwrap();
        assert!(v.lists.iter().any(|l| l.list.from_num == 9871 && l.list.descript == "Zztkmore Rep" && !l.list.is_repeating), "{:?}", v.lists);
        assert!(v.tasks.iter().any(|t| t.task.from_num == 9871 && t.task.date_task == v.date));
        s.tasks_refresh(&mut v, false).unwrap();
    }
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM tasklist WHERE FromNum=9871"), 1, "the list copy stays");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM task WHERE FromNum=9871"), 1, "the new task copy is made again, once");

    // Search: including words, with notes.
    let q = cd_core::task_search::TaskSearch { including: "Zztkmore".into(), include_notes: true, include_completed: true, limit: true, ..Default::default() };
    let rows = main(&mut h).session.task_search(&q).unwrap();
    assert!(rows.iter().any(|r| r.task_num == 9872 && r.description == "In List: Beth" && r.note.contains("==User - ") && r.note.contains("Zztkmore note")), "{rows:?}");
    let bad = cd_core::task_search::TaskSearch { task_list: "Zztkmore no such".into(), ..Default::default() };
    assert_eq!(main(&mut h).session.task_search(&bad).unwrap_err().0, "Task List not found.");

    // History: the one entry compared with the task as it is.
    let hist = main(&mut h).session.task_history(9872).unwrap();
    assert_eq!(hist.len(), 1);
    assert!(hist[0][3].starts_with("Task list changed from Amy to Beth."), "{hist:?}");

    // Change User, then Reply: User wrote the last note, so the reply goes to User's inbox (Beth) after a note.
    {
        let s = &mut main(&mut h).session;
        let mut e = s.task_edit_open(9872).unwrap();
        // A wrong password counts as a failed log-on attempt, as in 24.3; use the Doctor account (not Admin, which every
        // test logs on as, and five failures lock it) and clear the attempt again.
        assert_eq!(s.task_edit_change_user(&mut e, "Doctor", "nope").unwrap_err().0, "Invalid username or password.");
        s.db.execute("UPDATE userod SET FailedAttempts=0, DateTFail='0001-01-01 00:00:00' WHERE UserName='Doctor'", ()).unwrap();
        s.task_edit_change_user(&mut e, "Admin", "").unwrap();
        assert_eq!(e.task.user_num, 1);
        let to = s.task_reply_to(&e).unwrap();
        assert_eq!(to, 2);
        assert!(s.task_reply_needs_note(&e, to).unwrap(), "nothing changed yet");
        s.task_note_add(&mut e, "Zztkmore reply").unwrap();
        s.task_edit_reply(&mut e, to).unwrap();
    }
    assert_eq!(one(&mut h, "SELECT TaskListNum FROM task WHERE TaskNum=9872"), 2);
    assert_eq!(one(&mut h, "SELECT UserNum FROM task WHERE TaskNum=9872"), 1, "the changed author was saved");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=28 AND FKey=9872", g.sig)), 2, "the note's popup signal and the reply's");

    // A popup signal for a task in a list Admin subscribes to, from User: it pops up; Admin's own task doesn't.
    let sig = cd_model::Signalod { i_type: cd_model::InvalidType::TaskPopup, f_key: 9873, f_key_type: "Task".into(), ..Default::default() };
    let pops = main(&mut h).session.task_popups(std::slice::from_ref(&sig), &[]).unwrap();
    assert!(pops.len() == 1 && pops[0].is_popup && pops[0].task.task_num == 9873);
    assert!(main(&mut h).session.task_popups(std::slice::from_ref(&sig), &[9873]).unwrap().is_empty(), "already open");
    main(&mut h).session.db.execute("UPDATE task SET UserNum=1 WHERE TaskNum=9873", ()).unwrap();
    assert!(main(&mut h).session.task_popups(&[sig], &[]).unwrap().is_empty(), "this user's own task");

    // The Search window opens from the Tasks window.
    main(&mut h).open_tasks().unwrap();
    h.run_steps(4);
    // The Tasks window's Search (the appointment panel's Search is underneath).
    h.query_all_by_role_and_label(Role::Button, "Search").last().expect("Search").click();
    h.run_steps(4);
    assert!(h.query_by_label("Include Task Notes").is_some(), "the Search window");
    drop(h);
    drop(g);
}
