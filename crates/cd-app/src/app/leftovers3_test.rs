//! Kittest for the third round of leftovers: Manage Blocks, task attachments, sorting appointment tasks by date, a
//! task's Go To, reminder popups when due (and the pressure-relief limit), Send Claims' Delete Claim and Next Unsent.
//! Runs on cdtest with its own patient (9841), task lists 9841-9842 and tasks 9841-9844 (named Zzlf3), and removes
//! exactly what it made (rows above the keys it recorded first), also when it fails part way.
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
    sig: i64,
    log: i64,
    pref: i64,
    att: i64,
    apt: i64,
    claim: i64,
    cp: i64,
    att_cat: String,
}

const TASKS: &str = "9841,9842,9843,9844";

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        let g = Guard {
            sig: max(&mut d, "signalod", "SignalNum"),
            log: max(&mut d, "securitylog", "SecurityLogNum"),
            pref: max(&mut d, "userodpref", "UserOdPrefNum"),
            att: max(&mut d, "taskattachment", "TaskAttachmentNum"),
            apt: max(&mut d, "appointment", "AptNum"),
            claim: max(&mut d, "claim", "ClaimNum"),
            cp: max(&mut d, "claimproc", "ClaimProcNum"),
            att_cat: d.pref("TaskAttachmentCategory").unwrap().unwrap_or_default(),
        };
        assert_eq!(d.rows("SELECT COUNT(*) FROM patient WHERE PatNum=9841", ()).unwrap()[0][0].as_i64(), 0, "patient 9841 is free");
        assert_eq!(d.rows(&format!("SELECT COUNT(*) FROM task WHERE TaskNum IN ({TASKS})"), ()).unwrap()[0][0].as_i64(), 0, "tasks free");
        assert_eq!(d.rows("SELECT COUNT(*) FROM tasklist WHERE TaskListNum IN (9841,9842)", ()).unwrap()[0][0].as_i64(), 0, "lists free");
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,PatStatus,Guarantor,Birthdate) VALUES (9841,'Zzlf3','Pat',0,9841,'1980-01-01')",
            "INSERT INTO tasklist (TaskListNum,Descript,Parent,DateTL,IsRepeating,DateType,FromNum,ObjectType,DateTimeEntry,GlobalTaskFilterType,TaskListStatus) VALUES \
             (9841,'Zzlf3 Blocks',0,'0001-01-01',0,0,0,2,'2026-01-01 08:00:00',0,0),(9842,'Zzlf3 Child',9841,'0001-01-01',0,0,0,0,'2026-01-01 08:00:00',0,0)",
            "INSERT INTO tasksubscription (UserNum,TaskListNum) VALUES (1,9841),(2,9842)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = db();
        let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='TaskAttachmentCategory'", (self.att_cat.clone(),));
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND ((FKeyType='Task' AND FKey IN ({TASKS})) OR (IType=100 AND FKey=1) OR (FKeyType='PatNum' AND FKey=9841))", self.sig), ());
        let _ = d.execute(
            &format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND (l.FKey IN ({TASKS}) OR l.PatNum=9841)", self.log),
            (),
        );
        let _ = d.execute(&format!("DELETE FROM userodpref WHERE UserOdPrefNum>{} AND UserNum=1 AND FkeyType=10", self.pref), ());
        let _ = d.execute(&format!("DELETE FROM taskattachment WHERE TaskAttachmentNum>{} AND TaskNum IN ({TASKS})", self.att), ());
        let _ = d.execute(&format!("DELETE FROM appointment WHERE AptNum>{} AND PatNum=9841", self.apt), ());
        let _ = d.execute(&format!("DELETE FROM claimproc WHERE ClaimProcNum>{} AND PatNum=9841", self.cp), ());
        let _ = d.execute(&format!("DELETE FROM claim WHERE ClaimNum>{} AND PatNum=9841", self.claim), ());
        for t in ["tasknote", "taskancestor", "taskunread", "taskhist"] {
            let _ = d.execute(&format!("DELETE FROM {t} WHERE TaskNum IN ({TASKS})"), ());
        }
        let _ = d.execute(&format!("DELETE FROM task WHERE TaskNum IN ({TASKS})"), ());
        let _ = d.execute("DELETE FROM tasksubscription WHERE (UserNum=1 AND TaskListNum=9841) OR (UserNum=2 AND TaskListNum=9842)", ());
        let _ = d.execute("DELETE FROM tasklist WHERE TaskListNum IN (9841,9842)", ());
        let _ = d.execute("DELETE FROM patient WHERE PatNum=9841", ());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-leftovers3");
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
fn blocks_attachments_sort_goto_reminders_and_delete_claim() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();

    // Manage Blocks: the subscribed list with its child; checking the only child checks the parent; Save writes both.
    {
        let s = &mut main(&mut h).session;
        let mut b = s.task_blocks_open().unwrap();
        let i = b.roots.iter().position(|r| r.task_list_num == 9841).expect("the subscribed list");
        assert_eq!(b.roots[i].children.iter().map(|c| c.task_list_num).collect::<Vec<_>>(), vec![9842]);
        assert!(!b.roots[i].checked);
        cd_core::task_blocks::toggle(&mut b.roots, &[i, 0]);
        assert!(b.roots[i].checked && b.roots[i].children[0].checked, "all children checked: the parent too");
        s.task_blocks_save(&b).unwrap();
        let b2 = s.task_blocks_open().unwrap();
        let r = b2.roots.iter().find(|r| r.task_list_num == 9841).unwrap();
        assert!(r.checked && r.children[0].checked, "read back");
        // Unchecking the parent unchecks the child; saving again updates the same rows.
        let mut b3 = b2.clone();
        let i = b3.roots.iter().position(|r| r.task_list_num == 9841).unwrap();
        cd_core::task_blocks::toggle(&mut b3.roots, &[i]);
        assert!(!b3.roots[i].children[0].checked);
        s.task_blocks_save(&b3).unwrap();
    }
    let p = g.pref;
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM userodpref WHERE UserOdPrefNum>{p} AND UserNum=1 AND FkeyType=10 AND Fkey IN (9841,9842) AND ValueString='0'")), 2);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=100 AND FKey=1 AND FKeyType='UserOd'", g.sig)), 2);

    // Tasks: two appointment tasks and a plain one in the appointment list; one for the patient for attachments.
    {
        let d = &mut main(&mut h).session.db;
        d.execute("INSERT INTO appointment (PatNum,AptStatus,AptDateTime,Op,ProvNum) VALUES (9841,1,'2027-05-02 09:00:00',1,1),(9841,1,'2027-04-01 09:00:00',1,1)", ()).unwrap();
        let apts: Vec<i64> = d.rows(&format!("SELECT AptNum FROM appointment WHERE AptNum>{} AND PatNum=9841 ORDER BY AptDateTime DESC", g.apt), ()).unwrap().iter().map(|r| r[0].as_i64()).collect();
        d.execute(
            &format!(
                "INSERT INTO task (TaskNum,TaskListNum,DateTask,KeyNum,Descript,TaskStatus,ObjectType,DateTimeEntry,UserNum,DateTimeFinished,DateTimeOriginal) VALUES \
                 (9841,9841,'0001-01-01',0,'Zzlf3 plain',0,0,'2026-01-01 09:00:00',1,'0001-01-01','2026-01-01 09:00:00'),\
                 (9842,9841,'0001-01-01',{},'Zzlf3 May',0,2,'2026-01-01 09:01:00',1,'0001-01-01','2026-01-01 09:01:00'),\
                 (9843,9841,'0001-01-01',{},'Zzlf3 April',0,2,'2026-01-01 09:02:00',1,'0001-01-01','2026-01-01 09:02:00'),\
                 (9844,9842,'0001-01-01',9841,'Zzlf3 pat',0,1,'2026-01-01 09:03:00',1,'0001-01-01','2026-01-01 09:03:00')",
                apts[0], apts[1]
            ),
            (),
        )
        .unwrap();
        d.execute("INSERT INTO taskancestor (TaskNum,TaskListNum) VALUES (9841,9841),(9842,9841),(9843,9841),(9844,9842),(9844,9841)", ()).unwrap();
    }
    // Sort by appointment date: in the appointment list, appointment tasks first, by date; off: entry order.
    {
        let s = &mut main(&mut h).session;
        let mut v = s.tasks_open().unwrap();
        let list = s.db.select_one::<cd_model::TaskList>(9841).unwrap().unwrap();
        v.tab = cd_core::tasks::TaskTab::Main;
        v.tree = vec![list];
        v.sort_appt = false;
        s.tasks_refresh(&mut v, true).unwrap();
        let order: Vec<i64> = v.tasks.iter().map(|t| t.task.task_num).collect();
        assert_eq!(order, vec![9841, 9842, 9843], "entry order");
        v.sort_appt = true;
        s.tasks_refresh(&mut v, true).unwrap();
        let order: Vec<i64> = v.tasks.iter().map(|t| t.task.task_num).collect();
        assert_eq!(order, vec![9843, 9842, 9841], "appointment tasks first, April before May");
    }
    // Go To: the patient task selects the patient; the appointment task opens its day in the book.
    main(&mut h).task_go_to(9844).unwrap();
    assert_eq!(main(&mut h).patient.as_ref().map(|p| p.pat_num), Some(9841));
    main(&mut h).task_go_to(9843).unwrap();
    assert_eq!(main(&mut h).schedule.date, chrono::NaiveDate::from_ymd_opt(2027, 4, 1).unwrap());

    // Attachments: Add refused while no image category is set up, and for a task not on a patient; a text attachment
    // saved on the patient task, then changed. (TaskAttachmentCategory is put back as it was.)
    {
        let s = &mut main(&mut h).session;
        let t = s.db.select_one::<cd_model::Task>(9844).unwrap().unwrap();
        if s.db.pref("TaskAttachmentCategory").unwrap().as_deref() == Some("0") {
            assert!(s.task_attach_can_add(&t).unwrap().unwrap().starts_with("Task attachments have not been set up."));
        }
        s.db.execute("UPDATE preference SET ValueString='1' WHERE PrefName='TaskAttachmentCategory'", ()).unwrap();
    }
    {
        let s = &mut main(&mut h).session;
        let plain = s.db.select_one::<cd_model::Task>(9841).unwrap().unwrap();
        let msg = s.task_attach_can_add(&plain).unwrap().expect("refused");
        assert!(msg.contains("Task Object Type must be set to 'Patient'.") && msg.contains("Any existing attachments are viewable only."), "{msg}");
        let t = s.db.select_one::<cd_model::Task>(9844).unwrap().unwrap();
        assert_eq!(s.task_attach_can_add(&t).unwrap(), None);
        let (mut e, m) = s.task_attach_edit_open(&t, false, None, false).unwrap();
        assert!(e.can_edit && m.is_none());
        assert_eq!(s.task_attach_save(&t, &mut e).unwrap_err().0, "Description field cannot be empty.");
        e.description = "Zzlf3 att".into();
        assert_eq!(s.task_attach_save(&t, &mut e).unwrap_err().0, "Text field cannot be empty if no document is linked.");
        e.text_value = "hello".into();
        s.task_attach_save(&t, &mut e).unwrap();
        let list = s.task_attachments(9844).unwrap();
        assert_eq!(cd_core::task_attach::attachments_text(&list), ("Zzlf3 att".to_string(), "Attachments (1)".to_string()));
        let (mut e2, _) = s.task_attach_edit_open(&t, false, list.first().cloned(), false).unwrap();
        assert!(s.task_attach_delete_question(&t, &e2).unwrap().unwrap().starts_with("Are you sure"));
        e2.text_value = "changed".into();
        s.task_attach_save(&t, &mut e2).unwrap();
        assert_eq!(s.task_attachments(9844).unwrap()[0].text_value, "changed");
    }

    // Reminders when due, for User (subscribed to the child list): the first interval pops the due new reminder up
    // and logs it; with 20 task windows open it waits instead.
    main(&mut h).session.db.execute("UPDATE task SET ReminderGroupId='zzlf3',ReminderType=1,DateTimeEntry='2026-01-01 09:03:00' WHERE TaskNum=9844", ()).unwrap();
    {
        let s = &mut main(&mut h).session;
        let admin = s.user.clone();
        s.user = s.db.select_one::<cd_model::Userod>(2).unwrap().unwrap();
        let mut tr = cd_core::task_reminders::ReminderTracker::default();
        let full: Vec<i64> = (1..=20).collect();
        let pops = s.task_reminders_tick(&mut tr, &full).unwrap();
        assert!(pops.is_empty() && tr.waiting() == vec![9844], "over the limit: waits");
        let pops = s.task_reminders_tick(&mut tr, &[]).unwrap();
        assert!(pops.len() == 1 && pops[0].is_popup && pops[0].task.task_num == 9844, "tried again at the next interval");
        assert!(tr.waiting().is_empty());
        assert!(s.task_reminders_tick(&mut tr, &[]).unwrap().is_empty(), "not again while nothing fell due");
        s.user = admin;
    }
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND FKey=9844 AND LogText='Reminder task 9844 shown to user'", g.log)), 1);

    // Delete Claim: a waiting claim without procedures goes, with its log entry.
    {
        let s = &mut main(&mut h).session;
        s.db.execute("INSERT INTO claim (PatNum,ClaimStatus,ClaimType,PlanNum,DateService,SecDateEntry,ClaimFee) VALUES (9841,'W','P',6,'2026-02-03','2026-02-04',0)", ()).unwrap();
        let num = s.db.rows(&format!("SELECT ClaimNum FROM claim WHERE ClaimNum>{} AND PatNum=9841", g.claim), ()).unwrap()[0][0].as_i64();
        let mut v = s.claims_send_open().unwrap();
        assert!(v.all.iter().any(|q| q.claim_num == num), "queued");
        s.claims_send_delete_claim(&mut v, num).unwrap();
        assert!(!v.all.iter().any(|q| q.claim_num == num));
        assert_eq!(s.db.rows("SELECT COUNT(*) FROM claim WHERE ClaimNum=?", (num,)).unwrap()[0][0].as_i64(), 0);
        let text = s.db.rows(&format!("SELECT LogText FROM securitylog WHERE SecurityLogNum>{} AND PatNum=9841 AND FKey={num}", g.log), ()).unwrap()[0][0].as_str().to_string();
        assert_eq!(text, "Zzlf3, Pat, Date Entry: 2/4/2026, Date of Service: 2/3/2026");
    }

    // The Manage Blocks window opens from the Tasks window and saves.
    main(&mut h).open_tasks().unwrap();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Manage Blocks").click();
    h.run_steps(4);
    assert!(h.query_by_label("Set All").is_some(), "the blocks window");
    h.get_by_role_and_label(Role::Button, "Set All").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(4);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM userodpref WHERE UserOdPrefNum>{p} AND UserNum=1 AND FkeyType=10 AND Fkey IN (9841,9842) AND ValueString='1'")), 2);
    drop(h);
    drop(g);
}
