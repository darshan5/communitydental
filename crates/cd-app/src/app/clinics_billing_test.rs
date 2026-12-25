//! Clinics on in Billing and Tasks: the billing options start on the current clinic, several clinics make lists
//! through Create List with its results message, Save As Default saves one clinic's filters, the billing list filters
//! by clinic, and the tasks of a clinic-filtered list show only that clinic's patients. Own clinics 9891-9892,
//! patients 9891-9892, task list 9891 and tasks 9891-9893; everything is put back afterwards, also when the test fails.
//! Takes turns with the Preferences tests.
use crate::app::shell::Main;
use crate::app::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-clinics-billing");
    app.connect(settings());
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

const PREFS: [&str; 2] = ["EasyNoClinics", "TasksGlobalFilterType"];

struct Guard {
    prefs: Vec<(String, String)>,
    max_stmt: i64,
    max_sig: i64,
    max_log: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| (p.to_string(), d.pref(p).unwrap().unwrap_or_default())).collect();
        let m = |d: &mut Db, t: &str, k: &str| d.rows(&format!("SELECT IFNULL(MAX({k}),0) FROM {t}"), ()).unwrap()[0][0].as_i64();
        let g = Guard { prefs, max_stmt: m(&mut d, "statement", "StatementNum"), max_sig: m(&mut d, "signalod", "SignalNum"), max_log: m(&mut d, "securitylog", "SecurityLogNum") };
        for sql in [
            "INSERT INTO clinic (ClinicNum,Description,Abbr,ItemOrder,BankNumber) VALUES (9891,'Zzcb One','ZzK1',94,''),(9892,'Zzcb Two','ZzK2',95,'')",
            "CREATE TEMPORARY TABLE kp SELECT * FROM patient WHERE PatNum=21",
            "UPDATE kp SET PatNum=9891,Guarantor=9891,LName='Zzcbkit',FName='Ann',ClinicNum=9891,BalTotal=120,Bal_0_30=120,Bal_31_60=0,Bal_61_90=0,BalOver90=0,InsEst=0,PayPlanDue=0,SuperFamily=0",
            "INSERT INTO patient SELECT * FROM kp",
            "UPDATE kp SET PatNum=9892,Guarantor=9892,FName='Ben',ClinicNum=9892,BalTotal=80,Bal_0_30=80",
            "INSERT INTO patient SELECT * FROM kp",
            "DROP TEMPORARY TABLE kp",
            "INSERT INTO dunning (DunningNum,DunMessage,BillingType,AgeAccount,InsIsPending,MessageBold,EmailSubject,EmailBody,DaysInAdvance,ClinicNum,IsSuperFamily) VALUES (9891,'ZzcbDun1',0,0,0,'','','',0,9891,0)",
            "INSERT INTO tasklist (TaskListNum,Descript,Parent,DateTL,IsRepeating,DateType,FromNum,ObjectType,DateTimeEntry,GlobalTaskFilterType,TaskListStatus) VALUES (9891,'Zzcb list',0,'0001-01-01',0,0,0,0,'2026-01-01',3,0)",
            "INSERT INTO task (TaskNum,TaskListNum,DateTask,KeyNum,Descript,TaskStatus,IsRepeating,DateType,FromNum,ObjectType,DateTimeEntry,UserNum,DateTimeFinished,PriorityDefNum,ReminderGroupId,ReminderType,ReminderFrequency,DateTimeOriginal,SecDateTEdit,DescriptOverride,IsReadOnly) VALUES \
             (9891,9891,'0001-01-01',9891,'Zzcb one',0,0,0,0,1,'2026-01-02 09:00:00',1,'0001-01-01',0,'',0,0,'2026-01-02','2026-01-02','',0),\
             (9892,9891,'0001-01-01',9892,'Zzcb two',0,0,0,0,1,'2026-01-02 09:01:00',1,'0001-01-01',0,'',0,0,'2026-01-02','2026-01-02','',0),\
             (9893,9891,'0001-01-01',0,'Zzcb none',0,0,0,0,0,'2026-01-02 09:02:00',1,'0001-01-01',0,'',0,0,'2026-01-02','2026-01-02','',0)",
            "INSERT INTO taskancestor (TaskAncestorNum,TaskNum,TaskListNum) VALUES (9891,9891,9891),(9892,9892,9891),(9893,9893,9891)",
            "UPDATE preference SET ValueString='0' WHERE PrefName='EasyNoClinics'",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        cd_core::clinics::set_current_both(0);
        let mut d = Db::connect(&settings()).unwrap();
        for (p, v) in &self.prefs {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.clone(), p.clone()));
        }
        let (ms, mg) = (self.max_stmt, self.max_sig);
        for sql in [
            format!("DELETE FROM statement WHERE StatementNum>{ms} AND PatNum IN (9891,9892)"),
            format!("DELETE FROM signalod WHERE SignalNum>{mg} AND IType IN (75,111)"),
            "DELETE FROM clinicpref WHERE ClinicNum IN (9891,9892)".to_string(),
            "DELETE FROM taskancestor WHERE TaskAncestorNum IN (9891,9892,9893)".to_string(),
            "DELETE FROM taskunread WHERE TaskNum IN (9891,9892,9893)".to_string(),
            "DELETE FROM task WHERE TaskNum IN (9891,9892,9893)".to_string(),
            "DELETE FROM tasklist WHERE TaskListNum=9891".to_string(),
            "DELETE FROM dunning WHERE DunningNum=9891".to_string(),
            "DELETE FROM patientnote WHERE PatNum IN (9891,9892)".to_string(),
            "DELETE FROM patient WHERE PatNum IN (9891,9892)".to_string(),
            "DELETE FROM clinic WHERE ClinicNum IN (9891,9892)".to_string(),
            format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.PermType={} AND l.LogText='' AND l.UserNum=1", self.max_log, cd_model::EnumPermType::Billing.0),
        ] {
            let _ = d.execute(&sql, ());
        }
    }
}

#[test]
fn billing_and_tasks_with_clinics() {
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    cd_core::clinics::set_current_both(9891);
    // Billing opens on the options window with the current clinic picked (it has no unsent statements).
    main(&mut h).open_billing().unwrap();
    h.run_steps(3);
    {
        let m = main(&mut h);
        let (o, lists) = m.billing.as_ref().unwrap().options.as_ref().expect("the options window");
        assert_eq!(o.clinics, vec![9891]);
        assert!(!o.all_clinics);
        assert!(lists.clinic_choices.iter().any(|c| c.0 == 9892 && c.1 == "ZzK2"));
        assert!(lists.dunnings.iter().all(|d| d.clinic_num == 9891), "the dunning messages of the clinic picked");
    }
    // Several clinics: Create List makes one list per clinic and shows the results.
    {
        let m = main(&mut h);
        let b = m.billing.as_mut().unwrap();
        let (o, lists) = b.options.as_mut().unwrap();
        m.session.billing_clinics_set(o, lists, &[9891, 9892], false).unwrap();
        o.exclude_less_than = "0".into();
        o.last_statement = cd_core::format::short_date_raw(m.session.today());
        o.bill_types.clear();
    }
    h.run_steps(3);
    h.get_by_label("Create List").click();
    h.run_steps(6);
    {
        let m = main(&mut h);
        let b = m.billing.as_ref().unwrap();
        assert!(b.options.is_none(), "the options window closed: {:?}", b.notice);
        assert_eq!(b.notice.as_deref(), Some("ZzK1 - Statements created: 1\r\nZzK2 - Statements created: 1\r\n"));
        let rows = m.session.db.rows(&format!("SELECT PatNum,Note FROM statement WHERE StatementNum>{} AND PatNum IN (9891,9892) ORDER BY PatNum", g.max_stmt), ()).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0][1].as_str().ends_with("ZzcbDun1"), "the clinic's dunning message: {:?}", rows[0][1].as_str());
        assert!(!rows[1][1].as_str().contains("ZzcbDun1"));
        let l = b.list.as_ref().expect("the billing list");
        assert_eq!(l.clinics, vec![9891, 9892]);
        assert_eq!(l.rows.iter().filter(|r| r.pat_num == 9891 || r.pat_num == 9892).count(), 2);
        assert!(l.rows.iter().all(|r| r.pat_num == 9891 || r.pat_num == 9892), "only the clinics picked");
    }
    main(&mut h).billing.as_mut().unwrap().notice = None;
    h.run_steps(2);
    // Save As Default with one clinic: its filters in clinicpref, with the ClinicPrefs signal.
    {
        let m = main(&mut h);
        let (mut o, mut lists) = m.session.billing_options_open().unwrap();
        m.session.billing_clinics_set(&mut o, &mut lists, &[9892], false).unwrap();
        o.exclude_less_than = "12".into();
        o.note = "Zzcb note".into();
        m.session.billing_save_defaults(&o).unwrap();
        let n = m.session.db.rows("SELECT COUNT(*) FROM clinicpref WHERE ClinicNum=9892", ()).unwrap()[0][0].as_i64();
        assert_eq!(n, 14);
        let v = m.session.db.rows("SELECT ValueString FROM clinicpref WHERE ClinicNum=9892 AND PrefName='BillingExcludeLessThan'", ()).unwrap()[0][0].as_str();
        assert_eq!(v, "12");
        let sig = m.session.db.rows(&format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=75", g.max_sig), ()).unwrap()[0][0].as_i64();
        assert_eq!(sig, 1);
        // Picking that clinic again loads its saved filters.
        let (mut o, mut lists) = m.session.billing_options_open().unwrap();
        m.session.billing_clinics_set(&mut o, &mut lists, &[9892], false).unwrap();
        assert_eq!((o.exclude_less_than.as_str(), o.note.as_str()), ("12", "Zzcb note"));
    }
    // Tasks: with the clinic filter on, the clinic list shows the current clinic's patients and tasks without one.
    {
        let m = main(&mut h);
        m.session.db.execute("UPDATE preference SET ValueString='3' WHERE PrefName='TasksGlobalFilterType'", ()).unwrap();
        assert!(m.session.tasks_filter_shown().unwrap());
        let mut v = m.session.tasks_open().unwrap();
        m.session.tasks_tab(&mut v, cd_core::tasks::TaskTab::Main).unwrap();
        let list = v.lists.iter().find(|l| l.list.task_list_num == 9891).expect("the clinic list").clone();
        assert_eq!(list.new_count, 2, "the new tasks of this clinic and with no clinic");
        m.session.tasks_open_list(&mut v, list.list.clone()).unwrap();
        assert_eq!(v.filter.clinics, vec![9891]);
        let mut nums: Vec<i64> = v.tasks.iter().map(|t| t.task.task_num).collect();
        nums.sort();
        assert_eq!(nums, vec![9891, 9893]);
        assert_eq!(m.session.tasks_filter_text(&v).unwrap(), "ZzK1");
        // The filter window's All: every clinic.
        m.session.tasks_filter_set(&mut v, Some(cd_core::clinics_billing::TaskFilter { clinics: vec![], regions: vec![], date_start: None, date_end: None, pat_num: 0 })).unwrap();
        assert_eq!(v.tasks.len(), 3);
        // Clear All: back to the list's default.
        m.session.tasks_filter_set(&mut v, None).unwrap();
        assert_eq!(v.tasks.len(), 2);
    }
    drop(h);
    drop(g);
}
