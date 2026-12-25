//! Kittest for the fill window's PDF and Print buttons. Declared as a child module of crates/cd-app/src/app/sheets_fill.rs.
//! Nothing is printed and no file is opened: the printing module's test hook records the jobs and files. Runs on
//! cdtest with its own patient (9921, a copy of patient 21 under another name) and removes everything it made, also
//! when it fails part way: its sheets and their fields, its log entries (with their hashes), the patient note rows
//! filling makes, and the patient.
use super::super::{printing, App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9921;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        Guard::clean(&mut d);
        d.execute("CREATE TEMPORARY TABLE t9921 AS SELECT * FROM patient WHERE PatNum=21", ()).unwrap();
        d.execute(&format!("UPDATE t9921 SET PatNum={PAT}, Guarantor={PAT}, LName='Zztestprint', FName='Pat', Preferred='', State='CA'"), ()).unwrap();
        d.execute("INSERT INTO patient SELECT * FROM t9921", ()).unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        printing::OPENED.lock().unwrap().clear();
        Guard(turn)
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        for f in printing::OPENED.lock().unwrap().drain(..) {
            let _ = std::fs::remove_file(f);
        }
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-sheets-print");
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
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn add(h: &mut Ui, description: &str) {
    press(h, "Add Sheet");
    h.get_by_role_and_label(Role::Button, description).click();
    h.run_steps(3);
    press(h, "OK");
    assert!(st(h).fill.is_some(), "the fill window opens");
}

#[test]
fn fill_window_pdf_and_print() {
    // Take turns with the sheet setup tests, whose custom sheets would change the picker.
    let _turn = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);
    press(&mut h, "Forms");

    // PDF: the new sheet is saved first (without OK's log entry), the file made and opened, logged, the window closed.
    add(&mut h, "HIPAA");
    press(&mut h, "PDF");
    assert!(st(&mut h).fill.is_none(), "closed: {:?}", st(&mut h).notice);
    let opened = printing::OPENED.lock().unwrap().clone();
    assert_eq!(opened.len(), 1);
    let bytes = std::fs::read(&opened[0]).unwrap();
    assert!(bytes.starts_with(b"%PDF-") && bytes.windows(9).any(|w| w == b"/FontFile"), "a PDF with its fonts");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sheet WHERE PatNum={PAT}")), "1");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=42 AND LogText LIKE 'HIPAA from % pdf was created'")), "1");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=42 AND LogText NOT LIKE '%pdf was created'")), "0", "no OK log entry");
    assert_eq!(st(&mut h).forms.as_ref().unwrap().rows.len(), 1);

    // Print: saved, one job of one page to the default printer, the Printing log entry with 24.3's text.
    add(&mut h, "Financial Agreement");
    press(&mut h, "Print");
    assert!(st(&mut h).fill.is_none(), "closed: {:?}", st(&mut h).notice);
    let jobs = printing::HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1);
    let date = cd_core::format::short_date_raw(chrono::Local::now().date_naive());
    assert_eq!(jobs[0].title, format!("Financial Agreement sheet from {date} printed"));
    assert_eq!((jobs[0].pages, jobs[0].copies, jobs[0].printer.clone(), jobs[0].landscape), (1, 1, None, false));
    let printing_perm = cd_model::EnumPermType::Printing.0;
    assert_eq!(one(&mut h, &format!("SELECT LogText FROM securitylog WHERE PatNum={PAT} AND PermType={printing_perm}")), format!("Financial Agreement sheet from {date} printed"));
    assert_eq!(st(&mut h).forms.as_ref().unwrap().rows.len(), 2);

    // A registration form with a bad State is refused before anything is saved.
    add(&mut h, "Registration Form");
    let w = st(&mut h).fill.as_mut().unwrap();
    let state = w.f.fields.iter().position(|f| f.field_name == "State").unwrap();
    w.f.set_text(state, "Calif");
    press(&mut h, "Print");
    assert_eq!(st(&mut h).notice.as_deref(), Some("The State field must be exactly two characters in length."));
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sheet WHERE PatNum={PAT}")), "2");
    assert_eq!(printing::HOOK.lock().unwrap().as_ref().unwrap().len(), 1, "nothing more printed");
}

/// Prints a saved sheet through GDI to the "Microsoft Print to PDF" virtual printer, into the file named by
/// CD_PRINT_FILE, to look at the printer path's output (no paper). Run by hand:
/// CD_PRINT_SHEET=<sheetNum> CD_PRINT_FILE=<out.pdf> cargo test -p cd-app print_to_virtual_pdf -- --ignored
#[test]
#[ignore]
fn print_to_virtual_pdf() {
    let (Ok(num), Ok(file)) = (std::env::var("CD_PRINT_SHEET"), std::env::var("CD_PRINT_FILE")) else { return };
    let printer = "Microsoft Print to PDF".to_string();
    assert!(printing::installed().contains(&printer), "{:?}", printing::installed());
    let mut s = cd_core::auth::log_on(cd_core::open(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let f = s.sheet_open(num.parse().unwrap()).unwrap().unwrap();
    let doc = s.sheet_layout(&f, cd_core::sheets_print::Mode::Print);
    let target = cd_core::sheets_print::PrintTarget { printer: Some(printer), prompt: false, file: Some(file) };
    let paper = printing::Paper { size: None, landscape: f.sheet.is_landscape };
    let r = printing::print(&doc, "test", 1, &target, paper, &mut || Ok(())).unwrap();
    assert_eq!(r, printing::Outcome::Printed);
}
