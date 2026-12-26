//! The main window's pieces on cdtest with a family of our own (patients 9594 and 9595 named Zzmwkt, two popups and
//! an alert for Admin): the popups shown on selecting a patient and put off by Save, the Select Patient drop-down,
//! the Popups window's Add, the Alerts window's Mark Read, and the Tasks button's list picker. Everything the test
//! adds is removed afterwards, also when it fails.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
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
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

struct Guard {
    alert: i64,
}
impl Guard {
    fn clean(&self) {
        let mut db = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN (9594,9595)".to_string(),
            "DELETE FROM popup WHERE PatNum IN (9594,9595)".to_string(),
            format!("DELETE FROM alertread WHERE AlertItemNum = {}", self.alert),
            format!("DELETE FROM alertitem WHERE AlertItemNum = {} AND Description = 'Zzmwkt alert'", self.alert),
            "DELETE FROM patientnote WHERE PatNum IN (9594,9595)".to_string(),
            "DELETE FROM patient WHERE PatNum IN (9594,9595) AND LName = 'Zzmwkt'".to_string(),
        ] {
            let _ = db.execute(&sql, ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn main_window_popups_dropdown_alerts_tasks() {
    let mut db = Db::connect(&settings()).unwrap();
    // Leftovers of a failed run (by exact keys and names).
    Guard { alert: 0 }.clean();
    let _ = db.execute("DELETE FROM alertitem WHERE Description = 'Zzmwkt alert' AND UserNum = 1", ());
    for sql in [
        "CREATE TEMPORARY TABLE tmw AS SELECT * FROM patient WHERE PatNum = 21",
        "UPDATE tmw SET PatNum=9594,Guarantor=9594,LName='Zzmwkt',FName='Ann',Preferred='',MiddleI='',Birthdate='1970-01-02',SSN='',PatStatus=0,SuperFamily=0,ChartNumber='',SecurityHash=''",
        "INSERT INTO patient SELECT * FROM tmw",
        "UPDATE tmw SET PatNum=9595,FName='Bob',Birthdate='1990-03-04'",
        "INSERT INTO patient SELECT * FROM tmw",
        "DROP TEMPORARY TABLE tmw",
        "INSERT INTO popup (PatNum,Description,IsDisabled,PopupLevel,UserNum,DateTimeEntry,IsArchived,PopupNumArchive,DateTimeDisabled) VALUES (9594,'Zzmwkt hello',0,0,1,NOW(),0,0,'0001-01-01')",
        "INSERT INTO popup (PatNum,Description,IsDisabled,PopupLevel,UserNum,DateTimeEntry,IsArchived,PopupNumArchive,DateTimeDisabled) VALUES (9595,'Zzmwkt family',0,1,1,NOW(),0,0,'0001-01-01')",
    ] {
        db.execute(sql, ()).unwrap();
    }
    db.execute("INSERT INTO alertitem (ClinicNum,Description,Type,Severity,Actions,FormToOpen,FKey,ItemValue,UserNum,SecDateTEntry) VALUES (-1,'Zzmwkt alert',0,0,5,0,0,'',1,NOW())", ()).unwrap();
    let alert = db.rows("SELECT MAX(AlertItemNum) FROM alertitem WHERE Description = 'Zzmwkt alert'", ()).unwrap()[0][0].as_i64();
    let _g = Guard { alert };

    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-main-window");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    for b in ["E-mail", "Tasks", "Label", "Popups"] {
        assert!(h.query_all_by_role_and_label(Role::Button, b).next().is_some(), "the toolbar's {b}");
    }

    // Selecting Ann: her own popup and the family's family-level popup show, one at a time; Save puts each off.
    main(&mut h).select_patient_num(9594).unwrap();
    h.run_steps(6);
    let mut seen = vec![];
    for _ in 0..2 {
        let text = main(&mut h).main_win.display.as_ref().map(|d| d.show.popup.description.clone()).expect("a popup showing");
        seen.push(text);
        press(&mut h, "Save");
    }
    seen.sort();
    assert_eq!(seen, vec!["Zzmwkt family".to_string(), "Zzmwkt hello".to_string()]);
    h.run_steps(4);
    assert!(main(&mut h).main_win.display.is_none() && main(&mut h).main_win.queue.is_empty());
    assert_eq!(main(&mut h).main_win.events.events.len(), 2, "both put off on this workstation");

    // Bob, then Ann again: nothing pops up (put off for 10 minutes).
    main(&mut h).select_patient_num(9595).unwrap();
    h.run_steps(4);
    main(&mut h).select_patient_num(9594).unwrap();
    h.run_steps(4);
    assert!(main(&mut h).main_win.display.is_none(), "put off");

    // The Select Patient drop-down: the last patients, FAMILY and the family; Bob picked from it.
    h.get_all_by_role_and_label(Role::Button, "v").next().expect("the drop-down").click();
    h.run_steps(4);
    assert!(h.query_all_by_label("FAMILY").next().is_some());
    h.get_all_by_role_and_label(Role::Button, "Zzmwkt, Bob").next().expect("Bob in the drop-down").click();
    h.run_steps(4);
    assert_eq!(main(&mut h).patient.as_ref().map(|p| p.pat_num), Some(9595));

    // Popups: the window lists the family's popups; Add makes a patient popup for Bob.
    press(&mut h, "Popups");
    assert!(main(&mut h).main_win.fam.as_ref().is_some_and(|f| f.rows.iter().any(|r| r.message == "Zzmwkt hello")));
    press(&mut h, "Add");
    main(&mut h).main_win.fam.as_mut().unwrap().edit.as_mut().expect("Edit Popup").e.description = "Zzmwkt added".into();
    press(&mut h, "OK");
    assert_eq!(one(&mut h, "SELECT PopupLevel, UserNum, IsArchived FROM popup WHERE PatNum = 9595 AND Description = 'Zzmwkt added'"), "0|1|0");
    assert!(main(&mut h).main_win.fam.as_ref().is_some_and(|f| f.rows.iter().any(|r| r.message == "Zzmwkt added")), "the grid filled again");
    press(&mut h, "Close");
    assert!(main(&mut h).main_win.fam.is_none());

    // Alerts: the alert for Admin shows; Mark Read marks it.
    main(&mut h).main_alerts_check();
    h.run_steps(2);
    let label = main(&mut h).main_win.alerts.menu_text().0;
    press(&mut h, &label);
    let idx = main(&mut h).main_win.alerts.items.iter().position(|a| a.item.alert_item_num == alert).expect("the alert listed");
    main(&mut h).main_win.alerts_win.as_mut().expect("the Alerts window").sel = vec![idx];
    press(&mut h, "Mark Read");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM alertread WHERE AlertItemNum = {alert} AND UserNum = 1")), "1");
    assert!(main(&mut h).main_win.alerts.is_read(alert));

    main(&mut h).main_win.alerts_win = None;
    h.run_steps(2);

    // Tasks: the task list picker for a new task on the patient; Cancel.
    h.get_all_by_role_and_label(Role::Button, "Tasks").next().expect("the Tasks button").click();
    h.run_steps(4);
    assert!(main(&mut h).appt_task.pick.is_some(), "the list picker");
    press(&mut h, "Cancel");
    assert!(main(&mut h).appt_task.pick.is_none());
    drop(h);
}
