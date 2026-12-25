//! Kittest for Setup > Preferences. Declared as a child module of crates/cd-app/src/app/setup_prefs.rs
//! (`#[cfg(test)] #[path = "setup_prefs/prefs_test.rs"] mod prefs_test;`) so it can see the window's state. Runs on cdtest
//! and puts back what it changes: every preference it changed (Save also re-dates the run times, as 24.3 does), its log
//! entries (with their hashes) and its signals.
use super::*;
use super::super::{App, Screen};
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

/// The tests change the same preferences, so they take turns (with any other test that saves a preference).
pub(crate) static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn turn() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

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
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
/// Every preference, by name.
fn prefs(h: &mut Ui) -> Vec<(String, String)> {
    main(h).session.db.rows("SELECT PrefName, ValueString FROM preference ORDER BY PrefName", ()).unwrap().iter().map(|r| (r[0].as_str(), r[1].as_str())).collect()
}
/// Puts back every preference that differs from the snapshot; returns the names it put back.
fn put_back(h: &mut Ui, before: &[(String, String)]) -> Vec<String> {
    let now = prefs(h);
    let mut fixed = vec![];
    for ((n, v), (_, cur)) in before.iter().zip(&now) {
        if v != cur {
            main(h).session.db.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.clone(), n.clone())).unwrap();
            fixed.push(n.clone());
        }
    }
    fixed
}
/// Puts cdtest back when a test ends, also when it fails part way: the preferences as they were, and the window's log
/// entries and signals.
struct Restore {
    before: Vec<(String, String)>,
    max_log: String,
    max_sig: String,
}

impl Restore {
    fn new(h: &mut Ui) -> Self {
        let before = prefs(h);
        assert!(before.len() > 100);
        let max_log = one(h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
        let max_sig = one(h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
        Restore { before, max_log, max_sig }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let Ok(mut db) = cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }) else {
            return;
        };
        let now: Vec<(String, String)> = db.rows("SELECT PrefName, ValueString FROM preference ORDER BY PrefName", ()).unwrap().iter().map(|r| (r[0].as_str(), r[1].as_str())).collect();
        for ((n, v), (_, cur)) in self.before.iter().zip(&now) {
            if v != cur {
                let _ = db.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.clone(), n.clone()));
            }
        }
        let mine = format!("l.SecurityLogNum>{} AND l.LogText='Preferences' AND l.PermType=8", self.max_log);
        let _ = db.execute(&format!("DELETE FROM securityloghash WHERE SecurityLogNum IN (SELECT l.SecurityLogNum FROM securitylog l WHERE {mine})"), ());
        let _ = db.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE {mine}"), ());
        let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (5,10)", self.max_sig), ());
    }
}

/// Removes the window's Setup log entries (with their hashes) and Prefs signals made after the given numbers.
fn drop_logs(h: &mut Ui, max_log: &str, max_sig: &str) {
    let db = &mut main(h).session.db;
    let mine = format!("l.SecurityLogNum>{max_log} AND l.LogText='Preferences' AND l.PermType=8");
    db.execute(&format!("DELETE FROM securityloghash WHERE SecurityLogNum IN (SELECT l.SecurityLogNum FROM securitylog l WHERE {mine})"), ()).unwrap();
    db.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE {mine}"), ()).unwrap();
    db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{max_sig} AND IType=5"), ()).unwrap();
}

#[test]
fn preferences_window() {
    let _turn = turn();
    let mut h = started();
    let font = one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='ApptFontSize'");
    let before = prefs(&mut h);
    assert!(before.len() > 100);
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
    put_back(&mut h, &before);
    drop_logs(&mut h, &max_log, &max_sig);
    assert_eq!(prefs(&mut h), before);
    assert_eq!(after, new_font);
    assert_eq!(logs, "1");
    // Other tests write Prefs signals at the same time and signals carry nothing to tell them apart; the exact
    // count (one) was checked against 24.3 in the comparison runs.
    assert!(sigs.parse::<i64>().unwrap_or(0) >= 1, "the Prefs signal: {sigs}");
    assert!(closed);
}

#[test]
fn preferences_account_pages() {
    let _turn = turn();
    let mut h = started();
    let guard = Restore::new(&mut h);
    let before = guard.before.clone();
    let max_log = one(&mut h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let max_sig = one(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    let w = main(&mut h).session.prefs_open().unwrap();
    main(&mut h).setup_prefs.win = Some(w);
    main(&mut h).setup_prefs.page = 2;
    h.run_steps(4);
    for (page, label) in [
        ("Claim - Receive", "Prompt for secondary claims"),
        ("Payments", "Pay Plan charge logic"),
        ("Recurring and Repeating Charges", "Recurring charges run automatically"),
        ("Claim - Send", "Require claims to have no missing data"),
        ("Adjustments", "Automate Sales Tax"),
    ] {
        press(&mut h, page);
        assert!(h.query_by_label(label).is_some(), "{page}");
    }
    // Bad debt types: the picker opens with the current list; two types picked come back in the list's order.
    press(&mut h, "Edit");
    assert!(main(&mut h).setup_prefs.bad_debt.is_some());
    // The rows are in view without scrolling (a scroll animates over several frames, which would move them).
    for name in ["NSF fee", "Returned Check Fee"] {
        h.get_by_label(name).click();
        h.run_steps(3);
    }
    press(&mut h, "OK");
    let bad: Vec<i64> = main(&mut h).setup_prefs.win.as_ref().unwrap().adj.bad_debt.iter().map(|c| c.0).collect();
    assert_eq!(bad, vec![16, 17]);
    // A bad tax percent stops the save with 24.3's message.
    main(&mut h).setup_prefs.win.as_mut().unwrap().adj.tax_percent = "abc".into();
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_prefs.notice.as_deref(), Some("Sales Tax percent is invalid.  Please enter a valid number to continue."));
    press(&mut h, "OK");
    main(&mut h).setup_prefs.win.as_mut().unwrap().adj.tax_percent = "8.875".into();
    // The claim prefix: a replacement field inserted at the cursor; an Office field isn't allowed here.
    press(&mut h, "Claim - Send");
    {
        let st = &mut main(&mut h).setup_prefs;
        st.win.as_mut().unwrap().claim_send.claim_id_prefix = "X".into();
        st.prefix_cursor = 0;
    }
    press(&mut h, "Replacements");
    let office = replacements::FIELDS.iter().position(|f| f.0 == "Office").unwrap();
    main(&mut h).setup_prefs.repl.as_mut().unwrap().1 = Some(office);
    h.run_steps(2);
    press(&mut h, "OK");
    assert_eq!(main(&mut h).setup_prefs.notice.as_deref(), Some("The selected field is not supported for this method of communication."));
    press(&mut h, "OK");
    let lname = replacements::FIELDS.iter().position(|f| f.1 == "[LName]").unwrap();
    main(&mut h).setup_prefs.repl.as_mut().unwrap().1 = Some(lname);
    h.run_steps(2);
    press(&mut h, "OK");
    assert!(main(&mut h).setup_prefs.repl.is_none());
    assert_eq!(main(&mut h).setup_prefs.win.as_ref().unwrap().claim_send.claim_id_prefix, "[LName]X");
    // The terms editor: Save keeps the text for the page's save.
    press(&mut h, "Payments");
    press(&mut h, "Edit");
    main(&mut h).setup_prefs.terms = Some("New terms".into());
    h.run_steps(2);
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_prefs.win.as_ref().unwrap().pay.terms, "New terms");
    // Saved: the pages' values are in the preferences.
    press(&mut h, "Save");
    let got: Vec<String> = ["BadDebtAdjustmentTypes", "SalesTaxPercentage", "ClaimIdPrefix", "PayPlanTermsAndConditions"]
        .iter()
        .map(|n| one(&mut h, &format!("SELECT ValueString FROM preference WHERE PrefName='{n}'")))
        .collect();
    let closed = main(&mut h).setup_prefs.win.is_none();
    put_back(&mut h, &before);
    drop_logs(&mut h, &max_log, &max_sig);
    assert_eq!(prefs(&mut h), before);
    assert_eq!(got, vec!["16,17", "8.875", "[LName]X", "New terms"]);
    assert!(closed);
}

#[test]
fn preferences_treat_plan_and_chart_pages() {
    let _turn = turn();
    let mut h = started();
    let guard = Restore::new(&mut h);
    let before = guard.before.clone();
    let notes_before = one(&mut h, "SELECT GROUP_CONCAT(MD5(Note) ORDER BY TreatPlanNum) FROM treatplan");
    let max_log = one(&mut h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let max_sig = one(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    let w = main(&mut h).session.prefs_open().unwrap();
    main(&mut h).setup_prefs.win = Some(w);
    main(&mut h).setup_prefs.page = 2;
    h.run_steps(4);
    for (page, label) in [
        ("Frequency Limitations", "Enable Insurance Frequency Checking"),
        ("Procedures", "Procedure locking is allowed"),
        ("Chart - General", "Use ICD-10 Diagnosis Codes"),
        ("Treat' Plan - General", "Show itemized fees"),
    ] {
        press(&mut h, page);
        assert!(h.query_by_label(label).is_some(), "{page}");
    }
    // The problems indicator picked from the problem list.
    press(&mut h, "Chart - General");
    main(&mut h).setup_prefs.win.as_mut().unwrap().chart.icd10 = false;
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, "...").next().expect("the problems button").click();
    h.run_steps(4);
    assert_eq!(main(&mut h).setup_prefs.picker.as_ref().map(|p| p.0), Some(PickKind::Problems));
    h.get_by_label("HIV").click();
    h.run_steps(3);
    press(&mut h, "OK");
    let c = &main(&mut h).setup_prefs.win.as_ref().unwrap().chart;
    assert_eq!((c.problems_none, c.problems_text.as_str()), (3, "HIV"));
    // A new default note while plans carry the old one, and a code that doesn't exist: two questions in turn.
    {
        let w = main(&mut h).setup_prefs.win.as_mut().unwrap();
        w.tp.note = "A new default note".into();
        w.tp.ins_hist[0] = "ZZZ1".into();
    }
    press(&mut h, "Save");
    let q = main(&mut h).setup_prefs.win.as_ref().unwrap().question.clone();
    assert!(matches!(q, Some(cd_core::setup_prefs::SaveQuestion::TreatNotes(n)) if n > 0), "{q:?}");
    press(&mut h, "No");
    let q = main(&mut h).setup_prefs.win.as_ref().unwrap().question.clone();
    assert!(matches!(&q, Some(cd_core::setup_prefs::SaveQuestion::TreatCodes(e)) if e.contains("Bitewing Code: 'ZZZ1'")), "{q:?}");
    // No: the window stays open (the note is already saved, as in 24.3, so Save again asks only about the codes); Yes
    // saves anyway.
    press(&mut h, "No");
    assert!(main(&mut h).setup_prefs.win.is_some());
    assert!(main(&mut h).setup_prefs.win.as_ref().unwrap().question.is_none());
    press(&mut h, "Save");
    let q = main(&mut h).setup_prefs.win.as_ref().unwrap().question.clone();
    assert!(matches!(&q, Some(cd_core::setup_prefs::SaveQuestion::TreatCodes(_))), "{q:?}");
    press(&mut h, "Yes");
    let closed = main(&mut h).setup_prefs.win.is_none();
    let got: Vec<String> = ["TreatmentPlanNote", "InsHistBWCodes", "ProblemsIndicateNone", "DxIcdVersion"]
        .iter()
        .map(|n| one(&mut h, &format!("SELECT ValueString FROM preference WHERE PrefName='{n}'")))
        .collect();
    let notes_after = one(&mut h, "SELECT GROUP_CONCAT(MD5(Note) ORDER BY TreatPlanNum) FROM treatplan");
    let bw_before = before.iter().find(|p| p.0 == "InsHistBWCodes").unwrap().1.clone();
    put_back(&mut h, &before);
    drop_logs(&mut h, &max_log, &max_sig);
    assert_eq!(prefs(&mut h), before);
    assert_eq!(notes_after, notes_before, "No leaves the plans' notes alone");
    assert_eq!(got, vec!["A new default note".to_string(), bw_before, "3".into(), "9".into()]);
    assert!(closed);
}

#[test]
fn preferences_main_window_and_misc() {
    let _turn = turn();
    let mut h = started();
    let guard = Restore::new(&mut h);
    let before = guard.before.clone();
    // The menu opens on the first page.
    let w = main(&mut h).session.prefs_open().unwrap();
    main(&mut h).setup_prefs.win = Some(w);
    main(&mut h).setup_prefs.page = 0;
    h.run_steps(4);
    assert!(h.query_by_label("Show ID in title bar").is_some());
    press(&mut h, "Miscellaneous");
    assert!(h.query_by_label("Number of Audit Trail entries displayed").is_some());
    // A bad timespan stops the save.
    main(&mut h).setup_prefs.win.as_mut().unwrap().main_win.popup_time = "1:30".into();
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_prefs.notice.as_deref(), Some("Popups Disable Timespan is invalid."));
    press(&mut h, "OK");
    // A blank signal interval asks first; No puts the saved interval back and keeps the window open.
    {
        let w = main(&mut h).setup_prefs.win.as_mut().unwrap();
        w.main_win.popup_time = "01:30:00".into();
        w.main_win.popup_days = "1".into();
        w.misc.process_sigs.text = String::new();
        w.misc.process_sigs.dirty = true;
    }
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_prefs.win.as_ref().unwrap().question, Some(cd_core::setup_prefs::SaveQuestion::MiscNoSignals));
    press(&mut h, "No");
    let w = main(&mut h).setup_prefs.win.as_ref().unwrap();
    let sigs_before = before.iter().find(|p| p.0 == "ProcessSigsIntervalInSecs").unwrap().1.clone();
    assert_eq!(w.misc.process_sigs.text, sigs_before);
    assert!(w.question.is_none());
    // Saved: the timespan as 24.3 stores it. The interval saved is 0 although the box shows the old value again: leaving
    // the box blank already copied 0 to the shared preference, and putting the text back doesn't copy it (as in 24.3).
    main(&mut h).setup_prefs.win.as_mut().unwrap().misc.audit_entries.text = "750".into();
    press(&mut h, "Save");
    let got: Vec<String> = ["PopupsDisableTimeSpan", "AuditTrailEntriesDisplayed", "ProcessSigsIntervalInSecs"]
        .iter()
        .map(|n| one(&mut h, &format!("SELECT ValueString FROM preference WHERE PrefName='{n}'")))
        .collect();
    let closed = main(&mut h).setup_prefs.win.is_none();
    put_back(&mut h, &before);
    drop_logs(&mut h, &guard.max_log, &guard.max_sig);
    let db = &mut main(&mut h).session.db;
    db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (5,10)", guard.max_sig), ()).unwrap();
    assert_eq!(prefs(&mut h), before);
    assert_eq!(got, vec!["1.01:30:00".to_string(), "750".into(), "0".into()]);
    assert!(closed);
}

#[test]
fn preferences_later_pages() {
    let _turn = turn();
    let mut h = started();
    let _restore = Restore::new(&mut h);
    let desc = one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='ImagingOrderDescending'");
    let mingle = one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='IntermingleFamilyDefault'");
    let w = main(&mut h).session.prefs_open().unwrap();
    let enterprise = w.enterprise;
    main(&mut h).setup_prefs.win = Some(w);
    main(&mut h).setup_prefs.page = 0;
    h.run_steps(4);
    // The Enterprise pages are in the tree only when the feature is on.
    assert_eq!(h.query_by_label("Enterprise - General").is_some(), enterprise);
    for (page, label) in [
        ("Imaging - General", "Sort images by date descending"),
        ("Manage - General", "ERA allow total payments"),
        ("Billing Statements", "Show procedure breakdown"),
        ("Ortho", "Consolidate Ortho Insurance Payments"),
        ("Server Connections - General", "Use read-only server"),
        ("Experimental", "Aging applies credits to the most recent procedures first (LIFO)"),
    ] {
        press(&mut h, page);
        assert!(h.query_by_label(label).is_some(), "{page}");
    }
    main(&mut h).setup_prefs.win.as_mut().unwrap().enterprise = true;
    h.run_steps(2);
    for _ in 0..3 {
        h.query_all_by_role_and_label(Role::Button, "Enterprise - General").last().unwrap().scroll_to_me();
        h.run_steps(3);
    }
    h.query_all_by_role_and_label(Role::Button, "Enterprise - General").last().unwrap().click();
    h.run_steps(4);
    assert!(h.query_by_label("Passwords must be strong").is_some(), "page {} notice {:?}", PAGES[main(&mut h).setup_prefs.page].0, main(&mut h).setup_prefs.notice);
    // Each page's checks stop the save with 24.3's message; the window stays open.
    let bad: [(fn(&mut PrefsWindow, bool), &str); 3] = [
        (|w, bad| w.manage.claims_received_days.text = if bad { "0".into() } else { String::new() }, "Show claims received after days must be a positive integer (max 50,000) or blank."),
        (|w, bad| w.ortho.months_treat.text = if bad { "abc".into() } else { "24".into() }, "Default months treatment must be between 0 and 255 months."),
        (|w, bad| w.ent.exact_digits.text = if bad { "0".into() } else { "10".into() }, "Please fix the following errors:\r\nThe number of phone digits for exact match searching must be between 1 and 25.\r\n"),
    ];
    for (set, msg) in bad {
        set(main(&mut h).setup_prefs.win.as_mut().unwrap(), true);
        press(&mut h, "Save");
        assert_eq!(main(&mut h).setup_prefs.notice.as_deref(), Some(msg));
        assert!(main(&mut h).setup_prefs.win.is_some());
        press(&mut h, "OK");
        set(main(&mut h).setup_prefs.win.as_mut().unwrap(), false);
    }
    // Two boxes changed: saved, and the window closes.
    press(&mut h, "Imaging - General");
    h.get_by_label("Sort images by date descending").click();
    h.run_steps(2);
    press(&mut h, "Billing Statements");
    h.get_by_label("Account Module statements default to intermingled mode").click();
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(main(&mut h).setup_prefs.win.is_none(), "{:?}", main(&mut h).setup_prefs.notice);
    let flip = |v: &str| if v == "1" { "0" } else { "1" };
    assert_eq!(one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='ImagingOrderDescending'"), flip(&desc));
    assert_eq!(one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='IntermingleFamilyDefault'"), flip(&mingle));
}

/// Ortho > Ortho Chart Display Fields opens the ortho display fields window alone (butOrthoDisplayFields_Click): the
/// Preferences window waits behind it, and its Cancel writes no Display Fields entry.
#[test]
fn preferences_ortho_display_fields_button() {
    let _turn = turn();
    let mut h = started();
    let _restore = Restore::new(&mut h);
    let w = main(&mut h).session.prefs_open().unwrap();
    main(&mut h).setup_prefs.win = Some(w);
    main(&mut h).setup_prefs.page = 0;
    h.run_steps(4);
    press(&mut h, "Ortho");
    assert!(h.query_by_label("Ortho Chart Display Fields").is_some());
    // The main menu has a Setup item too; the page's first Setup button follows it.
    let n = h.get_all_by_role_and_label(Role::Button, "Setup").count();
    assert!(n >= 2, "Setup buttons: {n}");
    h.get_all_by_role_and_label(Role::Button, "Setup").nth(n - 3).unwrap().click();
    h.run_steps(6);
    let from_prefs = main(&mut h).ortho_chart.setup.as_ref().map(|w| (w.from_prefs, w.from_chart));
    let notice = main(&mut h).ortho_chart.notice.clone();
    assert_eq!(from_prefs, Some((true, false)), "{notice:?}");
    // The Preferences window waits: its page list is not drawn while the display fields window is open.
    assert!(h.query_by_label("Ortho Chart Display Fields").is_none());
    press(&mut h, "Cancel");
    assert!(main(&mut h).ortho_chart.setup.is_none(), "the display fields window closed");
    assert!(!main(&mut h).ortho_chart.display_closed && !main(&mut h).setup_display.closed);
    assert!(h.query_by_label("Ortho Chart Display Fields").is_some(), "the Preferences window is back");
    main(&mut h).setup_prefs.win = None;
    h.run_steps(2);
}
