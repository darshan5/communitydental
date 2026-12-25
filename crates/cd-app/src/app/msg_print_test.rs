//! Kittest for the message buttons under the module bar, Setup > Messaging and Messaging Buttons, and Edit
//! Appointment's To Task List. Runs on cdtest, restores the element and button rows it moved and removes everything it
//! made (messages, signals, log entries, its task list, appointment and tasks), also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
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
    maxes: [i64; 6],
    elems: Vec<(i64, i64)>,
    buts: Vec<(i64, i64)>,
}

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        let maxes = [
            max(&mut d, "sigmessage", "SigMessageNum"),
            max(&mut d, "sigelementdef", "SigElementDefNum"),
            max(&mut d, "sigbutdef", "SigButDefNum"),
            max(&mut d, "signalod", "SignalNum"),
            max(&mut d, "securitylog", "SecurityLogNum"),
            max(&mut d, "task", "TaskNum"),
        ];
        let elems = d.rows("SELECT SigElementDefNum,ItemOrder FROM sigelementdef", ()).unwrap().iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect();
        let buts = d.rows("SELECT SigButDefNum,ButtonIndex FROM sigbutdef", ()).unwrap().iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect();
        d.execute("DELETE FROM tasklist WHERE TaskListNum=9805", ()).unwrap();
        d.execute(
            "INSERT INTO tasklist (TaskListNum,Descript,Parent,DateTL,IsRepeating,DateType,FromNum,ObjectType,DateTimeEntry,GlobalTaskFilterType,TaskListStatus) VALUES (9805,'Zzmsgkit Appts',0,'0001-01-01',0,0,0,2,'2026-01-01',0,0)",
            (),
        )
        .unwrap();
        d.execute("DELETE FROM appointment WHERE AptNum=99957", ()).unwrap();
        d.execute("INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,AptDateTime,Op,ProvNum) VALUES (99957,21,1,'//XX//','2027-03-03 09:00:00',1,1)", ()).unwrap();
        Guard { maxes, elems, buts }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = db();
        let [m, e, b, s, l, t] = self.maxes;
        for (n, o) in &self.elems {
            let _ = d.execute("UPDATE sigelementdef SET ItemOrder=? WHERE SigElementDefNum=?", (*o, *n));
        }
        for (n, o) in &self.buts {
            let _ = d.execute("UPDATE sigbutdef SET ButtonIndex=? WHERE SigButDefNum=?", (*o, *n));
        }
        let _ = d.execute(&format!("DELETE FROM sigmessage WHERE SigMessageNum>{m}"), ());
        let _ = d.execute(&format!("DELETE FROM sigelementdef WHERE SigElementDefNum>{e}"), ());
        let _ = d.execute(&format!("DELETE FROM sigbutdef WHERE SigButDefNum>{b}"), ());
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{s} AND IType IN (70,26,27)"), ());
        let _ = d.execute(&format!("DELETE FROM tasknote WHERE TaskNum IN (SELECT TaskNum FROM task WHERE TaskNum>{t} AND ((ObjectType=2 AND KeyNum=99957) OR TaskListNum IN (-1,9805)))"), ());
        let _ = d.execute(&format!("DELETE FROM taskunread WHERE TaskNum IN (SELECT TaskNum FROM task WHERE TaskNum>{t} AND ((ObjectType=2 AND KeyNum=99957) OR TaskListNum IN (-1,9805)))"), ());
        let _ = d.execute(&format!("DELETE FROM taskhist WHERE TaskNum IN (SELECT TaskNum FROM task WHERE TaskNum>{t} AND ((ObjectType=2 AND KeyNum=99957) OR TaskListNum IN (-1,9805)))"), ());
        let _ = d.execute(&format!("DELETE FROM task WHERE TaskNum>{t} AND ((ObjectType=2 AND KeyNum=99957) OR TaskListNum IN (-1,9805))"), ());
        let _ = d.execute("DELETE FROM tasklist WHERE TaskListNum=9805", ());
        let _ = d.execute("DELETE FROM histappointment WHERE AptNum=99957", ());
        let _ = d.execute("DELETE FROM appointment WHERE AptNum=99957", ());
        let _ = d.execute(
            &format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{l} AND ((l.PermType=8 AND l.LogText='Messaging') OR l.FKey=99957)"),
            (),
        );
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-msgbuttons");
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
fn one(h: &mut Ui, sql: &str) -> i64 {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_i64()).unwrap_or_default()
}

#[test]
fn message_buttons_setup_and_appointment_task() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    h.run_steps(3);
    // The light grid: the office's buttons under the module bar; Op 1 sends its message and lights.
    assert!(main(&mut h).msg_buttons.grid.as_ref().is_some_and(|g| g.buttons.iter().any(|b| b.text == "Op 1")));
    press(&mut h, "Op 1");
    let m = g.maxes[0];
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sigmessage WHERE SigMessageNum>{m} AND SigElementDefNumExtra=24 AND SigElementDefNumMsg=6")), 1);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=70 AND FKeyType='SigMessage'", g.maxes[3])), 1);
    let lit = main(&mut h).msg_buttons.grid.as_ref().unwrap().buttons[0].clone();
    assert!(lit.active.is_some() && lit.color == -32768, "Op 1 lit in Occupied's color");

    // Setup > Messaging: Add an element; its ItemOrder is the count of its list; closing logs "Messaging".
    let users = one(&mut h, "SELECT COUNT(*) FROM sigelementdef WHERE SigElementType=0");
    main(&mut h).msg_elems_open();
    h.run_steps(3);
    press(&mut h, "Add");
    {
        let e = main(&mut h).msg_buttons.elem_edit.as_mut().expect("the element window");
        e.text = "Zzmsgkit".into();
        e.row = "300".into();
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(main(&mut h).msg_buttons.elem_edit.is_some(), "a light row over 255 is refused");
    main(&mut h).msg_buttons.elem_edit.as_mut().unwrap().row = "2".into();
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(main(&mut h).msg_buttons.elem_edit.is_none());
    assert_eq!(one(&mut h, &format!("SELECT ItemOrder FROM sigelementdef WHERE SigText='Zzmsgkit' AND SigElementDefNum>{}", g.maxes[1])), users);
    press(&mut h, "Close");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='Messaging'", g.maxes[4])), 1);

    // Setup > Messaging Buttons: a new default button in an empty slot.
    main(&mut h).msg_buts_open();
    h.run_steps(3);
    {
        let m = main(&mut h);
        let st = m.msg_buttons.buts.as_ref().unwrap();
        assert_eq!(st_rows(st)[3], "-4-");
    }
    // Opening slot 4 as a double-click does.
    {
        let m = main(&mut h);
        let def = cd_model::SigButDef { button_index: 3, ..Default::default() };
        m.msg_buttons_test_edit(def, true);
    }
    h.run_steps(2);
    main(&mut h).msg_buttons_test_set_text("Zzbtn");
    h.run_steps(2);
    press(&mut h, "Save");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sigbutdef WHERE SigButDefNum>{} AND ButtonText='Zzbtn' AND ButtonIndex=3", g.maxes[2])), 1);
    press(&mut h, "Close");

    // To Task List: the appointment lists, the first picked, a task attached to the appointment in the task window.
    main(&mut h).appt_task_start(99957).unwrap();
    h.run_steps(3);
    {
        let p = main(&mut h).appt_task_test_pick("Zzmsgkit Appts");
        assert!(p, "the appointment task list is offered");
    }
    h.run_steps(2);
    press(&mut h, "OK");
    let info = main(&mut h).info.clone();
    assert!(main(&mut h).appt_task.pick.is_none(), "the picker closed: {info:?}");
    // As in 24.3 the placeholder is inserted at once (list -1); the appointment, list and user wait in the window.
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM task WHERE TaskNum>{} AND TaskListNum=-1", g.maxes[5])), 1);
    let t = main(&mut h).tasks.as_ref().and_then(|t| t.edits.last().map(|w| w.e.task.clone())).unwrap_or_else(|| { let m = main(&mut h); let tk = m.tasks.is_some(); let inf = m.info.clone(); panic!("no task window: tasks={tk} info={inf:?} msg={:?}", h.state().message) });
    assert_eq!((t.key_num, t.object_type, t.task_list_num), (99957, cd_model::TaskObjectType::Appointment, 9805));
}

fn st_rows(st: &super::msg_buttons::ButSetup) -> Vec<String> {
    st.test_rows()
}
