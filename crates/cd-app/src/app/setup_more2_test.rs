//! Setup > Alert Categories, Code Groups, Scheduled Processes, Add User, Badges, Data Paths and File > Printers,
//! Choose Database on cdtest. Rows the test makes are named Zzsm2 and removed afterwards, also when it fails part way;
//! Doctor's badge and the preferences are put back.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-setup-more2");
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
fn menu(h: &mut Ui, top: &str, item: &str) {
    h.get_all_by_role_and_label(Role::Button, top).next().unwrap_or_else(|| panic!("no menu {top}")).click();
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, item).last().unwrap_or_else(|| panic!("no menu item {item}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

/// Puts back what the test changed: only rows it made (by name or key above the starting maximum and its own log texts).
struct Guard {
    log0: i64,
    sig0: i64,
    cat0: i64,
    link0: i64,
    badge: String,
    /// Code Groups' Save renumbers every group's ItemOrder (as 24.3 does); the numbers are put back.
    orders: Vec<(i64, i64)>,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let num = |d: &mut Db, q: &str| d.rows(q, ()).unwrap()[0][0].as_i64();
        Guard {
            log0: num(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            sig0: num(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
            cat0: num(&mut d, "SELECT IFNULL(MAX(AlertCategoryNum),0) FROM alertcategory"),
            link0: num(&mut d, "SELECT IFNULL(MAX(AlertCategoryLinkNum),0) FROM alertcategorylink"),
            badge: d.rows("SELECT BadgeId FROM userod WHERE UserNum=3", ()).unwrap()[0][0].as_str().to_string(),
            orders: d.rows("SELECT CodeGroupNum,ItemOrder FROM codegroup", ()).unwrap().iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect(),
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE FROM alertcategorylink WHERE AlertCategoryLinkNum>{} AND AlertCategoryNum>{}", self.link0, self.cat0),
            format!("DELETE FROM alertcategory WHERE AlertCategoryNum>{} AND IsHQCategory=0", self.cat0),
            "DELETE FROM codegroup WHERE GroupName='Zzsm2'".into(),
            "DELETE FROM scheduledprocess WHERE ScheduledAction='Statements' AND TIME(TimeToRun)='04:44:00'".into(),
            format!(
                "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.UserNum=1 AND (l.LogText IN ('Alert Categories','Code Groups','Printers','The BadgeId for Doctor was edited.') OR (l.PermType=11 AND l.LogText=''))",
                self.log0
            ),
            format!("DELETE FROM signalod WHERE SignalNum>{} AND FKey=0 AND IType IN (10,19,79,80,110)", self.sig0),
        ] {
            let _ = d.execute(&sql, ());
        }
        let _ = d.execute("UPDATE userod SET BadgeId=? WHERE UserNum=3", (self.badge.clone(),));
        for (num, order) in &self.orders {
            let _ = d.execute("UPDATE codegroup SET ItemOrder=? WHERE CodeGroupNum=? AND ItemOrder<>?", (*order, *num, *order));
        }
    }
}

#[test]
fn setup_more_windows() {
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();

    // Alert Categories: copy the first internal one, rename it with two types, then delete it.
    menu(&mut h, "Setup", "Alert Categories");
    assert!(main(&mut h).setup_more2.alerts.is_some());
    main(&mut h).setup_more2.alerts.as_mut().unwrap().sel_internal = Some(1);
    press(&mut h, "Copy");
    let new = one(&mut h, &format!("SELECT AlertCategoryNum,Description FROM alertcategory WHERE AlertCategoryNum>{}", g.cat0));
    assert!(new.ends_with("eServices(Copy)"), "{new}");
    let num: i64 = new.split('|').next().unwrap().parse().unwrap();
    let cat = main(&mut h).setup_more2.alerts.as_ref().unwrap().v.custom.iter().find(|c| c.alert_category_num == num).cloned().unwrap();
    let mut e = main(&mut h).session.alert_category_edit_open(&cat).unwrap();
    e.description = "Zzsm2 cat".into();
    e.picked = e.types.iter().map(|(t, _)| *t == 3 || *t == 23).collect();
    main(&mut h).setup_more2.alert_edit = Some(e);
    h.run_steps(4);
    press(&mut h, "Save");
    assert_eq!(one(&mut h, &format!("SELECT Description,(SELECT GROUP_CONCAT(AlertType ORDER BY AlertType) FROM alertcategorylink WHERE AlertCategoryNum={num}) FROM alertcategory WHERE AlertCategoryNum={num}")), "Zzsm2 cat|3,23");
    let e = main(&mut h).session.alert_category_edit_open(&cat).unwrap();
    main(&mut h).setup_more2.alert_edit = Some(e);
    h.run_steps(4);
    press(&mut h, "Delete");
    assert!(main(&mut h).setup_more2.ask.is_some());
    press(&mut h, "Yes");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM alertcategory WHERE AlertCategoryNum={num}")), "0");
    press(&mut h, "Close");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=24 AND LogText='Alert Categories'", g.log0)), "1");

    // Code Groups: Add with a blank name is refused, then a group saved.
    menu(&mut h, "Setup", "Code Groups");
    press(&mut h, "Add");
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_more2.notice.take().as_deref(), Some("Group Name is required."));
    h.run_steps(4);
    {
        let e = main(&mut h).setup_more2.code_edit.as_mut().unwrap();
        e.name = "Zzsm2".into();
        e.codes = "T1, T2,,T1".into();
    }
    press(&mut h, "Save");
    assert!(main(&mut h).setup_more2.code_edit.is_none());
    press(&mut h, "Save");
    assert_eq!(one(&mut h, "SELECT ProcCodes,IsHidden FROM codegroup WHERE GroupName='Zzsm2'"), "T1,T2|0");

    // Scheduled Processes: a new one at 4:44 AM, then the identical one refused.
    menu(&mut h, "Setup", "Scheduled Processes");
    for round in 0..2 {
        press(&mut h, "Add");
        {
            let e = main(&mut h).setup_more2.sched_edit.as_mut().unwrap();
            e.action = Some(2);
            e.freq = Some(0);
            e.time = "4:44 AM".into();
        }
        press(&mut h, "Save");
        if round == 1 {
            assert_eq!(main(&mut h).setup_more2.notice.take().as_deref(), Some("There is an identical Action already scheduled for that time and frequency."));
            h.run_steps(4);
            press(&mut h, "Cancel");
        }
    }
    assert_eq!(one(&mut h, "SELECT COUNT(*),MAX(FrequencyToRun) FROM scheduledprocess WHERE ScheduledAction='Statements' AND TIME(TimeToRun)='04:44:00'"), "1|Daily");
    press(&mut h, "Close");

    // Printers: the grid has the twelve situations; Save writes the Computers signal and the log entry.
    menu(&mut h, "File", "Printers");
    assert_eq!(main(&mut h).setup_more2.printers.as_ref().unwrap().0.rows.len(), 12);
    press(&mut h, "Save");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=10", g.sig0)), "1");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=231 AND LogText='Printers'", g.log0)), "1");

    // Badges: Doctor's badge.
    menu(&mut h, "Setup", "Badges");
    let i = main(&mut h).setup_more2.badge_pick.as_ref().unwrap().users.iter().position(|u| u.user_name == "Doctor").unwrap();
    main(&mut h).setup_more2.badge_pick.as_mut().unwrap().sel = Some(i);
    press(&mut h, "OK");
    main(&mut h).setup_more2.badge_edit.as_mut().unwrap().2 = "ZZSM2".into();
    press(&mut h, "Save");
    assert_eq!(one(&mut h, "SELECT BadgeId FROM userod WHERE UserNum=3"), "ZZSM2");

    // Add User: the user window opens on its own with the default user group picked; Cancel adds nothing.
    menu(&mut h, "Setup", "Add User");
    let def = one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='DefaultUserGroup'");
    let u = main(&mut h).setup_security.user.as_ref().expect("user window");
    assert!(u.from_add_user && u.add_user_admin);
    assert_eq!(u.selected_groups, vec![def.parse::<i64>().unwrap()]);
    press(&mut h, "Cancel");
    assert!(main(&mut h).setup_security.user.is_none());

    // Data Paths: the saved paths; an A to Z folder that does not exist is refused.
    menu(&mut h, "Setup", "Data Paths");
    let p = main(&mut h).setup_more2.paths.clone().unwrap();
    assert_eq!(p.doc_path, one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='DocPath'"));
    {
        let p = main(&mut h).setup_more2.paths.as_mut().unwrap();
        p.storage = 1;
        p.doc_path = r"C:\Zzsm2Nowhere\".into();
    }
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_more2.notice.take().as_deref(), Some("The path is invalid.  The folder must exist and must contain all 26 A through Z folders."));
    h.run_steps(4);
    press(&mut h, "Cancel");
    assert!(main(&mut h).setup_more2.paths.is_none());

    // Choose Database: the log entry made as it opens.
    menu(&mut h, "File", "Choose Database");
    assert!(main(&mut h).setup_more2.choose_db.is_some());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=11", g.log0)), "1");
    press(&mut h, "Cancel");
    drop(g);
}
