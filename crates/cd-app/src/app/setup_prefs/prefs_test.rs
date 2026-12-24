//! Kittest for Setup > Preferences. Declared as a child module of crates/cd-app/src/app/setup_prefs.rs
//! (`#[cfg(test)] #[path = "setup_prefs/prefs_test.rs"] mod prefs_test;`) so it can see the window's state. Runs on cdtest
//! and puts back what it changes: the one preference, its log entries (with their hashes) and its signals.
use super::*;
use super::super::{App, Screen};
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-prefs");
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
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
    h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

#[test]
fn preferences_window() {
    let mut h = started();
    let font = one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='ApptFontSize'");
    let max_log = one(&mut h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let max_sig = one(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    let w = main(&mut h).session.prefs_open().unwrap();
    main(&mut h).setup_prefs.win = Some(w);
    main(&mut h).setup_prefs.page = 2;
    h.run_steps(4);
    assert!(h.query_by_label("Appointments allow overlap").is_some());
    for (page, label) in [
        ("Family - General", "Mask patient date of birth"),
        ("Insurance", "Coordination of Benefits (COB) rule"),
        ("Account - General", "Commlogs auto save"),
    ] {
        press(&mut h, page);
        assert!(h.query_by_label(label).is_some(), "{page}");
    }
    // The Appearance page, a bad font size: 24.3's message, the window stays open.
    press(&mut h, "Appearance");
    assert!(h.query_by_label("Appointment font size").is_some());
    main(&mut h).setup_prefs.win.as_mut().unwrap().appear.font_size = "abc".into();
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_prefs.notice.as_deref(), Some("Appt Font Size invalid."));
    assert!(main(&mut h).setup_prefs.win.is_some());
    press(&mut h, "OK");
    // A good one: saved, the window closes with the Prefs signal and the Setup entry.
    let new_font = if font == "9.5" { "10" } else { "9.5" };
    main(&mut h).setup_prefs.win.as_mut().unwrap().appear.font_size = new_font.into();
    press(&mut h, "Save");
    let after = one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='ApptFontSize'");
    let logs = one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{max_log} AND LogText='Preferences' AND PermType=8"));
    let sigs = one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{max_sig} AND IType=5"));
    let closed = main(&mut h).setup_prefs.win.is_none();
    // Put everything back before checking.
    let db = &mut main(&mut h).session.db;
    db.execute("UPDATE preference SET ValueString=? WHERE PrefName='ApptFontSize'", (font.clone(),)).unwrap();
    let mine = format!("SecurityLogNum>{max_log} AND LogText='Preferences' AND PermType=8");
    db.execute(&format!("DELETE FROM securityloghash WHERE SecurityLogNum IN (SELECT SecurityLogNum FROM securitylog WHERE {mine})"), ()).unwrap();
    db.execute(&format!("DELETE FROM securitylog WHERE {mine}"), ()).unwrap();
    db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{max_sig} AND IType=5"), ()).unwrap();
    assert_eq!(after, new_font);
    assert_eq!(logs, "1");
    assert_eq!(sigs, "1");
    assert!(closed);
}
