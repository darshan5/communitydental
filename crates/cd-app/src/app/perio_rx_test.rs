//! The perio chart's Print, Save to Images, Setup and flag colors (on patient 15's exam), and Rx Manage on a test
//! patient of our own (9958). Printing goes through the print hook. Everything the test adds or changes is put back,
//! also when it fails part way.
use super::printing;
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PERIO_PAT: i64 = 15;
const PAT: i64 = 9958;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-perio-rx");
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
fn press(h: &mut Ui, label: &str) {
    h.run_steps(2);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}

struct Guard {
    max_log: i64,
    max_doc: i64,
    max_sig: i64,
    pref: String,
    colors: Vec<(i64, i64)>,
    _turn: std::sync::MutexGuard<'static, ()>,
    _prefs: std::sync::MutexGuard<'static, ()>,
}
impl Guard {
    fn new() -> Guard {
        let prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = Db::connect(&settings()).unwrap();
        let n = |d: &mut Db, sql: &str| d.rows(sql, ()).unwrap()[0][0].as_i64();
        let g = Guard {
            max_log: n(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            max_doc: n(&mut d, "SELECT IFNULL(MAX(DocNum),0) FROM document"),
            max_sig: n(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
            pref: d.pref("PerioDefaultProbeDepths").unwrap().unwrap_or_default(),
            colors: d.rows("SELECT DefNum, ItemColor FROM definition WHERE DefNum IN (174,175,177,178)", ()).unwrap().iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect(),
            _turn: turn,
            _prefs: prefs,
        };
        g.clean();
        d.execute("INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType) VALUES (?,'Zzprtest','Kit','1990-02-03',0,?,1,40)", (PAT, PAT)).unwrap();
        d.execute(
            "INSERT INTO rxpat (RxNum,PatNum,RxDate,Drug,Sig,Disp,Refills,ProvNum,Notes) VALUES (99581,?,'2026-12-01','Zzprtdrug one','1 daily','10','0',1,''),(99582,?,'2026-12-02','Zzprtdrug two','2 daily','20','1',1,''),(99583,?,'2026-11-01','Zzprtnoprov','x','1','0',0,'')",
            (PAT, PAT, PAT),
        )
        .unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        g
    }
    fn clean(&self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'PerioDefaultProbeDepths'", (self.pref.clone(),));
        for (num, color) in &self.colors {
            let _ = d.execute("UPDATE definition SET ItemColor = ? WHERE DefNum = ?", (*color, *num));
        }
        let _ = d.execute("DELETE FROM document WHERE DocNum > ? AND PatNum = ?", (self.max_doc, PERIO_PAT));
        let _ = d.execute("DELETE FROM rxpat WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM patientnote WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM patient WHERE PatNum = ?", (PAT,));
        let _ = d.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > ? AND (l.PatNum = ? OR (l.PatNum = ? AND (l.LogText LIKE 'Perio chart from%' OR l.PermType IN (44, 89))) OR l.LogText LIKE 'Definition edited: Perio%Misc Colors')",
            (self.max_log, PAT, PERIO_PAT),
        );
        let _ = d.execute("DELETE FROM signalod WHERE SignalNum > ? AND IType IN (5, 6) AND FKey = 0", (self.max_sig,));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        self.clean();
    }
}

#[test]
fn perio_print_save_setup_colors_and_rx_manage() {
    let g = Guard::new();
    let mut h = started();
    // Perio: Print through the hook, with 24.3's title.
    main(&mut h).open_perio(PERIO_PAT).unwrap();
    h.run_steps(4);
    press(&mut h, "Print");
    let job = printing::HOOK.lock().unwrap().clone().unwrap().last().map(|j| (j.title.clone(), j.pages, j.landscape));
    assert_eq!(job, Some(("Perio chart from 3/30/2009 12:00:00 AM printed".to_string(), 1, false)));
    // Save to Images: a photo in the tooth chart category, then "Saved.".
    press(&mut h, "Save to Images");
    assert!(h.query_by_label("Saved.").is_some(), "the Saved. message");
    press(&mut h, "OK");
    let mut d = Db::connect(&settings()).unwrap();
    let doc = d.rows("SELECT DocCategory, ImgType, FileName, LENGTH(RawBase64) > 1000 FROM document WHERE DocNum > ? AND PatNum = ?", (g.max_doc, PERIO_PAT)).unwrap();
    assert_eq!(doc.len(), 1, "one picture saved");
    assert_eq!((doc[0][0].as_i64(), doc[0][1].as_i64(), doc[0][2].as_str().ends_with(".jpg"), doc[0][3].as_i64()), (252, 2, true, 1));
    // Setup: the window opens with the (blank) rows; Save with them blank keeps the preference blank.
    press(&mut h, "Setup");
    assert!(h.query_by_label("Perio Setup").is_some());
    press(&mut h, "Save");
    assert_eq!(d.pref("PerioDefaultProbeDepths").unwrap().unwrap_or_default(), g.pref);
    let short = ["323".to_string(), String::new(), String::new(), String::new()];
    assert_eq!(main(&mut h).session.perio_setup_save(&short).unwrap_err().0, "Invalid entry. Please fill out all 4 rows and enter 3 values for each tooth.");
    let row = "323,323,323,323,323,323,323,323,323,323,323,323,323,323,323,323".to_string();
    main(&mut h).session.perio_setup_save(&[row.clone(), row.clone(), row.clone(), row]).unwrap();
    assert_eq!(d.pref("PerioDefaultProbeDepths").unwrap().unwrap_or_default(), "323".repeat(64));
    // A flag color: the definition saved with DefL.Update's entry.
    let mut v = main(&mut h).session.perio_open(PERIO_PAT).unwrap();
    main(&mut h).session.perio_flag_color_set(&mut v, 3, [1, 2, 3]).unwrap();
    assert_eq!(d.rows("SELECT ItemColor FROM definition WHERE DefNum = 178", ()).unwrap()[0][0].as_i64(), 0xFF010203u32 as i32 as i64);
    assert!(v.red_changed);
    let n = d.rows("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > ? AND LogText = 'Definition edited: Perio Calculus with category: Misc Colors'", (g.max_log,)).unwrap()[0][0].as_i64();
    assert_eq!(n, 1);
    press(&mut h, "Close");
    // Rx Manage: the patient's prescriptions newest first; Print Selected with nothing chosen.
    main(&mut h).open_rx_manage(PAT).unwrap();
    h.run_steps(4);
    assert!(h.query_by_label("Zzprtdrug two").is_some(), "the grid");
    press(&mut h, "Print Selected");
    assert!(h.query_by_label("At least one prescription with a provider must be selected").is_some());
    press(&mut h, "OK");
    // One printed: the status and both entries; two on the RxMulti sheet (the unused slots VOID).
    let s = &mut main(&mut h).session;
    let rm = s.rx_manage_open(PAT).unwrap();
    assert_eq!(rm.rows.iter().map(|r| r[1].clone()).collect::<Vec<_>>(), vec!["Zzprtdrug two", "Zzprtdrug one", "Zzprtnoprov"]);
    let (what, skipped) = s.rx_manage_print_pick(&rm, &[0, 2]).unwrap();
    assert!(skipped.unwrap().contains("Zzprtnoprov"));
    s.rx_manage_printed(&what).unwrap();
    let logs = d.rows("SELECT LogText FROM securitylog WHERE SecurityLogNum > ? AND PatNum = ? ORDER BY SecurityLogNum", (g.max_log, PAT)).unwrap();
    assert_eq!(logs.iter().map(|r| r[0].as_str().to_string()).collect::<Vec<_>>(), vec!["Send Status of Rx Zzprtdrug two changed from Unsent to Printed", "Printed as: 12/2/2026,Zzprtdrug two,ProvNum:1,Disp:20,Refills:1"]);
    assert_eq!(d.rows("SELECT SendStatus FROM rxpat WHERE RxNum = 99582", ()).unwrap()[0][0].as_i64(), 3);
    let sheets = s.rx_multi_sheets(&rm.rxs[0..2]).unwrap();
    assert_eq!(sheets.len(), 1);
    let val = |n: &str| sheets[0].fields.iter().find(|f| f.field_name == n).map(|f| f.field_value.clone()).unwrap_or_default();
    assert_eq!((val("Drug"), val("Drug2"), val("Drug3")), ("Zzprtdrug two".into(), "Zzprtdrug one".into(), "VOID".into()));
    drop(g);
}
