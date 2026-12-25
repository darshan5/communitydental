//! Kittest for the kiosk (the Forms window's Kiosk, the kiosk window in simple mode, the Kiosk Manager) and Pre-Fill's
//! refusals. Declared as a child module of crates/cd-app/src/app/sheets_fill.rs. Runs on cdtest with its own patient
//! 9887, two sheets (9887 set to show in the kiosk, 9888 completed) and a kiosk row on a made-up computer, and removes
//! all of it, also when it fails part way: the sheets and their fields, the patient's log entries with their hashes,
//! the kiosk row, the Kiosk and eClipboard signals written after the start, and the patient.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9887;
const PC: &str = "ZZKIOSKTEST";

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

fn first(d: &mut cd_db::Db, sql: &str) -> String {
    d.rows_text(sql).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
}

struct Guard {
    signal_mark: i64,
}

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        let signal_mark = first(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod").parse().unwrap();
        let g = Guard { signal_mark };
        g.clean(&mut d);
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,PatStatus,Guarantor,PriProv,Address,City,State,Zip,HmPhone,BillingType) VALUES ({PAT},'Zzkiosktest','Lee',0,{PAT},1,'1 Elm','Bend','OR','97701','',0)"), ()).unwrap();
        d.execute(&format!("INSERT INTO sheet (SheetNum,SheetType,PatNum,DateTimeSheet,FontSize,FontName,Width,Height,Description,ShowInTerminal) VALUES (9887,9,{PAT},'2026-12-20 10:00:00',11,'Microsoft Sans Serif',850,1100,'ZZ Kiosk Form',1),(9888,9,{PAT},'2026-12-19 10:00:00',11,'Microsoft Sans Serif',850,1100,'ZZ Done Form',0)"), ()).unwrap();
        d.execute("INSERT INTO sheetfield (SheetFieldNum,SheetNum,FieldType,FieldName,FieldValue,XPos,YPos,Width,Height,FontSize,FontName,RadioButtonValue,RadioButtonGroup,ReportableName,UiLabelMobile,UiLabelMobileRadioButton) VALUES (98870,9887,1,'City','Bend',50,50,200,20,11,'Microsoft Sans Serif','','','','','')", ()).unwrap();
        d.execute(&format!("INSERT INTO terminalactive (ComputerName,SessionId,ProcessId,SessionName,PatNum) VALUES ('{PC}',1,424242,'ZZ Waiting Room',0)"), ()).unwrap();
        g
    }

    fn clean(&self, d: &mut cd_db::Db) {
        d.execute("DELETE FROM sheetfield WHERE SheetNum IN (9887,9888)", ()).unwrap();
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM terminalactive WHERE ComputerName='{PC}'"), ()).unwrap();
        d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (74,96) AND FKey IN (0,424242,{})", self.signal_mark, std::process::id()), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-kiosk");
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
fn st(h: &mut Ui) -> &mut State {
    &mut main(h).sheets_fill
}
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
/// A menu and its items: clicked without scrolling, which would close the menu.
fn press_menu(h: &mut Ui, label: &str) {
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no menu item {label}")).click();
    h.run_steps(4);
}
fn has_button(h: &mut Ui, label: &str) -> bool {
    h.query_all_by_role_and_label(Role::Button, label).next().is_some()
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows_text(sql).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
}

#[test]
fn kiosk_simple_mode_manager_and_prefill_checks() {
    let _g = Guard::new();
    let mut h = started();
    assert_ne!(one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='ProcessSigsIntervalInSecs'"), "0", "the signal interval is set on cdtest");
    main(&mut h).sheets_fill_open(PAT);
    h.run_steps(3);

    // Pre-Fill with nothing selected, then with the kiosk sheet's row selected (it has no definition: asked to pick).
    press(&mut h, "Pre-Fill");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Please select one completed sheet from the list above first."));
    press(&mut h, "OK");
    let f = st(&mut h).forms.as_mut().unwrap();
    f.sel = f.rows.iter().position(|r| r.sheet_num == 9888);
    press(&mut h, "Pre-Fill");
    assert!(matches!(st(&mut h).ask, Some(Ask::PreFillPick(9888))));
    st(&mut h).ask = None;
    h.run_steps(2);

    // Kiosk: the kiosk window opens in simple mode and shows the first kiosk sheet in the fill window, without the
    // boxes and buttons a patient shouldn't use.
    press(&mut h, "Kiosk");
    assert!(st(&mut h).kiosk.terminal.as_ref().is_some_and(|t| t.id.is_none()));
    assert_eq!(st(&mut h).fill.as_ref().map(|w| w.f.sheet.sheet_num), Some(9887));
    assert!(!has_button(&mut h, "To Kiosk"));
    assert!(!has_button(&mut h, "Delete"));
    press(&mut h, "Cancel");
    assert!(st(&mut h).fill.is_none());
    assert!(h.query_by_label("Forms - Double click to edit").is_some());
    assert!(h.query_by_label("ZZ Kiosk Form").is_some());
    // Done takes the patient's forms off the kiosk.
    press(&mut h, "Done");
    assert!(h.query_by_label("Thank You").is_some());
    assert_eq!(one(&mut h, &format!("SELECT SUM(ShowInTerminal) FROM sheet WHERE PatNum={PAT}")), "0");
    st(&mut h).kiosk.terminal = None;
    h.run_steps(2);

    // The fill window's To Kiosk: the next kiosk number goes on the sheet, which is saved and closed.
    let filled = main(&mut h).session.sheet_open(9888).unwrap().unwrap();
    main(&mut h).sheets_fill_show_new(filled);
    h.run_steps(3);
    press(&mut h, "To Kiosk");
    assert!(st(&mut h).fill.is_none());
    assert_eq!(one(&mut h, "SELECT ShowInTerminal FROM sheet WHERE SheetNum=9888"), "1");

    // The Kiosk Manager: Load sends the main window's patient to the kiosk, Clear (after its question) takes it off,
    // Delete (after its question) removes the row.
    let pat = main(&mut h).session.db.select_one::<cd_model::Patient>(PAT).unwrap();
    main(&mut h).patient = pat;
    st(&mut h).forms = None;
    h.run_steps(2);
    press_menu(&mut h, "Tools");
    press_menu(&mut h, "Kiosk Manager");
    let m = st(&mut h).kiosk.manager.as_mut().expect("the Kiosk Manager");
    m.sel = m.rows.iter().position(|r| r.term.computer_name == PC);
    assert!(m.sel.is_some(), "the test kiosk is listed");
    h.run_steps(2);
    press(&mut h, "Load");
    assert_eq!(one(&mut h, &format!("SELECT PatNum FROM terminalactive WHERE ComputerName='{PC}'")), PAT.to_string());
    press(&mut h, "Clear");
    assert!(st(&mut h).kiosk.manager.as_ref().unwrap().ask.is_some());
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT PatNum FROM terminalactive WHERE ComputerName='{PC}'")), "0");
    press(&mut h, "Delete");
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM terminalactive WHERE ComputerName='{PC}'")), "0");
}
