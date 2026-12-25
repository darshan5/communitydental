//! Kittest for Setup > Clearinghouses, Letters and Program Links. Declared as a child module of
//! crates/cd-app/src/app/setup_misc.rs. Runs on cdtest and puts back what it changes, also when it fails part way:
//! the rows it added, the clearinghouse preferences, its log entries (with their hashes) and its signals.
use super::misc2::{Ask, ChWin, LetWin, LinkEditWin, LinksWin};
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-misc2");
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
fn st(h: &mut Ui) -> &mut misc2::State {
    &mut main(h).setup_misc.more
}
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn notice(h: &mut Ui) -> Option<String> {
    st(h).notice.clone()
}

fn db() -> Option<cd_db::Db> {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).ok()
}

const PREFS: &str = "'ClaimReportComputerName','ClaimReportReceiveInterval','ClaimReportReceiveTime','ClaimReportReceivedByService','ClearinghouseDefaultDent','ClearinghouseDefaultMed','ClearinghouseDefaultEligibility','SaveDXCSOAPAsXML','SaveDXCAttachments','SaveEDSAttachments'";

struct Restore {
    max: Vec<(&'static str, &'static str, i64)>,
    max_log: i64,
    max_sig: i64,
    prefs: Vec<(String, String)>,
}

impl Restore {
    fn new() -> Self {
        let mut db = db().unwrap();
        let n = |db: &mut cd_db::Db, sql: &str| db.rows(sql, ()).unwrap()[0][0].as_i64();
        let mut max = vec![];
        for (t, k) in [
            ("clearinghouse", "ClearinghouseNum"),
            ("letter", "LetterNum"),
            ("program", "ProgramNum"),
            ("programproperty", "ProgramPropertyNum"),
            ("toolbutitem", "ToolButItemNum"),
        ] {
            max.push((t, k, n(&mut db, &format!("SELECT IFNULL(MAX({k}),0) FROM {t}"))));
        }
        let prefs: Vec<(String, String)> =
            db.rows(&format!("SELECT PrefName, HEX(ValueString) FROM preference WHERE PrefName IN ({PREFS})"), ()).unwrap().iter().map(|r| (r[0].as_str(), r[1].as_str())).collect();
        assert_eq!(prefs.len(), 10, "the preferences are saved");
        Restore {
            max,
            max_log: n(&mut db, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            max_sig: n(&mut db, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
            prefs,
        }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let Some(mut db) = db() else { return };
        for (t, k, m) in &self.max {
            let _ = db.execute(&format!("DELETE FROM {t} WHERE {k}>{m}"), ());
        }
        for (name, hex) in &self.prefs {
            let _ = db.execute(&format!("UPDATE preference SET ValueString=UNHEX('{hex}') WHERE PrefName=?"), (name.clone(),));
        }
        let _ = db.execute(
            &format!(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND (l.PermType=212 OR (l.PermType=8 AND l.LogText IN ('Clearinghouses','Program Links')))",
                self.max_log
            ),
            (),
        );
        let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (5,9,20,21)", self.max_sig), ());
    }
}

#[test]
fn setup_misc2_windows() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let r = Restore::new();
    let mut h = started();

    // Clearinghouses: a default needs a row; a new clearinghouse needs a description; Save closes with the log.
    let w = main(&mut h).session.clearinghouses_open().unwrap();
    st(&mut h).ch = Some(ChWin { w, sel: None });
    h.run_steps(3);
    assert!(h.query_by_label("Automatic Report Settings").is_some());
    press(&mut h, "Dental");
    assert_eq!(notice(&mut h).as_deref(), Some("Please select a row first."));
    press(&mut h, "OK");
    press(&mut h, "Add");
    assert!(st(&mut h).ch_edit.is_some(), "the clearinghouse window");
    press(&mut h, "Save");
    assert_eq!(notice(&mut h).as_deref(), Some("Description cannot be blank."));
    press(&mut h, "OK");
    {
        let e = &mut st(&mut h).ch_edit.as_mut().unwrap().e;
        e.description = "Zz Kit House".into();
        e.format = 2;
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(st(&mut h).ch_edit.is_none(), "saved");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM clearinghouse WHERE Description='Zz Kit House' AND HqClearinghouseNum=ClearinghouseNum"), "1");
    assert!(st(&mut h).ch.as_ref().unwrap().w.hq.iter().any(|c| c.description == "Zz Kit House"));
    press(&mut h, "Save");
    assert!(st(&mut h).ch.is_none(), "closed");
    let logs = one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='Clearinghouses'", r.max_log));
    let sigs = one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=9", r.max_sig));
    assert_eq!((logs.as_str(), sigs.as_str()), ("1", "1"));

    // Letters: Edit needs a letter; add one, preview it, delete it through its question.
    let list = main(&mut h).session.letters().unwrap();
    let start = list.len();
    st(&mut h).letters = Some(LetWin { list, sel: None, preview: String::new() });
    h.run_steps(3);
    press(&mut h, "Edit");
    assert_eq!(notice(&mut h).as_deref(), Some("Please select an item first."));
    press(&mut h, "OK");
    press(&mut h, "Add");
    {
        let e = st(&mut h).let_edit.as_mut().unwrap();
        e.description = "Zz Kit Letter".into();
        e.body = "Line one\nLine two".into();
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert_eq!(one(&mut h, "SELECT HEX(BodyText) FROM letter WHERE Description='Zz Kit Letter'"), "4C696E65206F6E650D0A4C696E652074776F");
    let i = st(&mut h).letters.as_ref().unwrap().list.iter().position(|l| l.description == "Zz Kit Letter").unwrap();
    h.get_by_label("Zz Kit Letter").click();
    h.run_steps(3);
    assert_eq!(st(&mut h).letters.as_ref().unwrap().sel, Some(i));
    assert!(st(&mut h).letters.as_ref().unwrap().preview.contains("Dear ,\r\n\r\nLine one\r\nLine two"));
    press(&mut h, "Delete");
    assert_eq!(st(&mut h).ask, Some(Ask::LetDelete));
    press(&mut h, "OK");
    assert_eq!(st(&mut h).letters.as_ref().unwrap().list.len(), start);
    press(&mut h, "Close");
    assert!(st(&mut h).letters.is_none());

    // Program Links: a bridge with its own window is refused; add a link with a toolbar button, then delete it.
    let w = main(&mut h).session.links_open().unwrap();
    if let Some(i) = w.programs.iter().position(|p| p.prog_name == "PayConnect") {
        assert!(main(&mut h).session.link_edit(&w, Some(i)).unwrap_err().0.contains("not built yet"));
    }
    st(&mut h).links = Some(LinksWin { w, sel: None });
    h.run_steps(3);
    press(&mut h, "Add");
    assert!(st(&mut h).link_edit.is_some());
    assert!(!st(&mut h).link_edit.as_ref().unwrap().e.delete_enabled, "a new link's Delete is off, as in 24.3");
    {
        let e = &mut st(&mut h).link_edit.as_mut().unwrap().e;
        e.prog_desc = "Zz Kit Link".into();
        e.toolbars[1] = true;
        e.button_text = "Zk".into();
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(st(&mut h).link_edit.is_none(), "saved");
    let num = one(&mut h, "SELECT ProgramNum FROM program WHERE ProgDesc='Zz Kit Link'");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(ToolBar,'/',ButtonText) FROM toolbutitem WHERE ProgramNum={num}")), "1/Zk");
    let (e, has_advertising) = {
        let m = main(&mut h);
        let w = &m.setup_misc.more.links.as_ref().unwrap().w;
        let row = w.programs.iter().position(|p| p.prog_desc == "Zz Kit Link");
        let e = m.session.link_edit(w, row).unwrap();
        let a = m.session.link_has_advertising(&e).unwrap();
        (e, a)
    };
    st(&mut h).link_edit = Some(LinkEditWin { e, has_advertising, prop_sel: None });
    h.run_steps(3);
    press(&mut h, "Delete");
    assert_eq!(st(&mut h).ask, Some(Ask::LinkDelete));
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM program WHERE ProgramNum={num}")), "0");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM toolbutitem WHERE ProgramNum={num}")), "0");
    press(&mut h, "Close");
    assert!(st(&mut h).links.is_none());
    let logs = one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='Program Links'", r.max_log));
    let sigs = one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType IN (20,21)", r.max_sig));
    assert_eq!((logs.as_str(), sigs.as_str()), ("1", "2"));
    drop(h);
    drop(r);
}
