//! Kittest for Setup > Sheets. Declared as a child module of crates/cd-app/src/app/setup_sheets.rs so it can see the
//! windows' state. Runs on cdtest and puts back what it changes, also when it fails part way: the sheets and fields it
//! added, its Setup log entries (with their hashes) and its Sheets signals.
use super::*;
use super::super::{App, Screen};
use cd_core::setup_sheets::edit::FieldWin;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-sheets");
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
    let b = h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}"));
    b.scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap().click();
    h.run_steps(4);
}
fn pick(h: &mut Ui, label: &str) {
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no item {label}")).scroll_to_me();
    h.run_steps(3);
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no item {label}")).click();
    h.run_steps(3);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn notice(h: &mut Ui) -> Option<String> {
    main(h).setup_sheets.notice.clone()
}
fn ok_notice(h: &mut Ui) {
    main(h).setup_sheets.notice = None;
    h.run_steps(2);
}

fn db() -> Option<cd_db::Db> {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).ok()
}

/// Puts back what the test changes when it ends.
struct Restore {
    max_def: i64,
    max_field: i64,
    max_log: i64,
    max_sig: i64,
}

impl Restore {
    fn new() -> Self {
        let mut db = db().unwrap();
        let n = |db: &mut cd_db::Db, sql: &str| db.rows(sql, ()).unwrap()[0][0].as_i64();
        Restore {
            max_def: n(&mut db, "SELECT IFNULL(MAX(SheetDefNum),0) FROM sheetdef"),
            max_field: n(&mut db, "SELECT IFNULL(MAX(SheetFieldDefNum),0) FROM sheetfielddef"),
            max_log: n(&mut db, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            max_sig: n(&mut db, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
        }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let Some(mut db) = db() else { return };
        let _ = db.execute(&format!("DELETE FROM sheetfielddef WHERE SheetFieldDefNum>{} AND SheetDefNum>{}", self.max_field, self.max_def), ());
        let _ = db.execute(&format!("DELETE FROM sheetdef WHERE SheetDefNum>{} AND Description LIKE 'ZZ%'", self.max_def), ());
        let _ = db.execute(&format!("DELETE FROM sheetdef WHERE SheetDefNum>{} AND Description IN ('Rx','Rx2')", self.max_def), ());
        let _ = db.execute(
            &format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.PermType=8 AND l.LogText LIKE 'SheetDef % was deleted.'", self.max_log),
            (),
        );
        let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType=31 AND FKeyType='Undefined'", self.max_sig), ());
    }
}

#[test]
fn sheets_window_copy_new_edit_delete() {
    let guard = Restore::new();
    let max_def = guard.max_def;
    let mut h = started();
    {
        let m = main(&mut h);
        let w = m.session.sheets_window().unwrap();
        m.setup_sheets.list = Some(ListWin { w, filter: vec![], sel_internal: None, sel_custom: None });
    }
    h.run_steps(3);
    assert!(main(&mut h).setup_sheets.list.is_some(), "the Sheets window opens");
    assert!(h.query_by_label("Extraction Consent    (Consent)").is_some(), "the internal list shows");

    // Copy the internal Rx sheet.
    pick(&mut h, "Rx    (Rx)");
    press(&mut h, "Copy");
    let rx = one(&mut h, &format!("SELECT SheetDefNum FROM sheetdef WHERE SheetDefNum>{max_def} AND Description='Rx'"));
    assert!(!rx.is_empty(), "the copy is saved");
    let fields = one(&mut h, &format!("SELECT COUNT(*) FROM sheetfielddef WHERE SheetDefNum={rx}"));
    let internal = main(&mut h).setup_sheets.list.as_ref().unwrap().w.internal.iter().find(|s| s.def.description == "Rx").unwrap().fields.len();
    assert_eq!(fields, internal.to_string(), "every field is copied");
    assert_eq!(one(&mut h, &format!("SELECT RevID FROM sheetdef WHERE SheetDefNum={rx}")), "1");

    // Duplicate it.
    press(&mut h, "Duplicate");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sheetdef WHERE SheetDefNum>{max_def} AND Description='Rx2'")), "1", "the duplicate is named Rx2");

    // New: the properties window, then the editor.
    press(&mut h, "New");
    assert!(main(&mut h).setup_sheets.props.is_some(), "New opens the properties window");
    h.run_steps(4);
    press(&mut h, "Save");
    assert_eq!(notice(&mut h).as_deref(), Some("Please select a sheet type first."));
    ok_notice(&mut h);
    pick(&mut h, "PatientLetter");
    main(&mut h).setup_sheets.props.as_mut().unwrap().p.description = "ZZ Sheet Test".into();
    press(&mut h, "Save");
    assert!(main(&mut h).setup_sheets.editor.is_some(), "the editor opens on the new sheet");

    // A static text field: the empty value is refused, then saved.
    press(&mut h, "Static Text");
    assert!(matches!(main(&mut h).setup_sheets.editor.as_ref().unwrap().field_win, Some((None, FieldWin::Static(_)))));
    press(&mut h, "Save");
    assert_eq!(notice(&mut h).as_deref(), Some("Please set a field value first."));
    ok_notice(&mut h);
    if let Some((_, FieldWin::Static(w))) = &mut main(&mut h).setup_sheets.editor.as_mut().unwrap().field_win {
        w.value = "Hello sheet".into();
        w.pos.x = "50".into();
        w.pos.y = "60".into();
    }
    press(&mut h, "Save");
    // A rectangle.
    press(&mut h, "Rectangle");
    press(&mut h, "Save");
    assert_eq!(notice(&mut h).as_deref(), Some("Please fix data entry errors first."), "a rectangle needs a size");
    ok_notice(&mut h);
    if let Some((_, FieldWin::Rect(w))) = &mut main(&mut h).setup_sheets.editor.as_mut().unwrap().field_win {
        w.pos.w = "100".into();
        w.pos.h = "40".into();
    }
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_sheets.editor.as_ref().unwrap().e.sheet.fields.len(), 2);
    assert!(h.query_by_label("Hello sheet").is_some(), "the field list shows the text");
    press(&mut h, "Save");
    assert!(main(&mut h).setup_sheets.editor.is_none(), "Save closes the editor");
    let new = one(&mut h, &format!("SELECT SheetDefNum FROM sheetdef WHERE SheetDefNum>{max_def} AND Description='ZZ Sheet Test'"));
    assert!(!new.is_empty());
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(XPos,',',YPos,',',IsLocked,',',FieldValue) FROM sheetfielddef WHERE SheetDefNum={new} AND FieldType=2")), "50,60,1,Hello sheet");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(Width,',',Height,',',ItemColor) FROM sheetfielddef WHERE SheetDefNum={new} AND FieldType=7")), "100,40,-16777216");
    assert_eq!(one(&mut h, &format!("SELECT RevID FROM sheetdef WHERE SheetDefNum={new}")), "0", "a new sheet keeps revision 0");

    // Open it again, change the text: the revision goes up.
    pick(&mut h, "ZZ Sheet Test    (PatientLetter)");
    let i = main(&mut h).setup_sheets.list.as_ref().unwrap().sel_custom.unwrap();
    {
        let m = main(&mut h);
        let num = m.setup_sheets.list.as_ref().unwrap().w.custom[i].sheet_def_num;
        let sheet = m.session.sheet_load(num).unwrap().unwrap();
        m.setup_sheets.list.as_mut().unwrap().w.changed = true;
        m.setup_sheets.editor = Some(EditorWin::new(&mut m.session, Editor::new(sheet, false, false)).unwrap());
    }
    h.run_steps(3);
    let field = {
        let e = &main(&mut h).setup_sheets.editor.as_ref().unwrap().e;
        e.sheet.fields.iter().position(|f| f.field_value == "Hello sheet").unwrap()
    };
    {
        let m = main(&mut h);
        let ew = m.setup_sheets.editor.as_mut().unwrap();
        ew.edit_field(field, &mut m.session);
        if let Some((_, FieldWin::Static(w))) = &mut ew.field_win {
            w.value = "Changed".into();
        }
    }
    h.run_steps(2);
    press(&mut h, "Save");
    press(&mut h, "Save");
    assert_eq!(one(&mut h, &format!("SELECT RevID FROM sheetdef WHERE SheetDefNum={new}")), "1", "changed static text raises the revision");

    // Export and import it.
    let file = std::env::temp_dir().join("cd-test-sheets-export.xml");
    main(&mut h).setup_sheets.export_path = Some(file.clone());
    press(&mut h, "Tools");
    press(&mut h, "Export");
    pick(&mut h, "ZZ Sheet Test    (PatientLetter)");
    press(&mut h, "Export");
    assert_eq!(notice(&mut h).as_deref(), Some("Exported"));
    ok_notice(&mut h);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<SheetDef "), "24.3's XML");
    let text = text.replace("ZZ Sheet Test", "ZZ Sheet Imported");
    std::fs::write(&file, text).unwrap();
    main(&mut h).setup_sheets.tools = None;
    h.run_steps(2);
    main(&mut h).setup_sheets.import_path = Some(file.clone());
    press(&mut h, "Tools");
    press(&mut h, "Import");
    assert_eq!(notice(&mut h).as_deref(), Some("Imported."));
    ok_notice(&mut h);
    main(&mut h).setup_sheets.tools = None;
    h.run_steps(2);
    let imported = one(&mut h, &format!("SELECT SheetDefNum FROM sheetdef WHERE SheetDefNum>{max_def} AND Description='ZZ Sheet Imported'"));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sheetfielddef WHERE SheetDefNum={imported}")), "2");
    let _ = std::fs::remove_file(&file);

    // Delete the first one from its editor.
    pick(&mut h, "ZZ Sheet Test    (PatientLetter)");
    {
        let m = main(&mut h);
        let sheet = m.session.sheet_load(new.parse().unwrap()).unwrap().unwrap();
        m.setup_sheets.editor = Some(EditorWin::new(&mut m.session, Editor::new(sheet, false, false)).unwrap());
    }
    h.run_steps(3);
    press(&mut h, "Delete");
    press(&mut h, "OK");
    assert!(main(&mut h).setup_sheets.editor.is_none(), "the editor closes");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sheetdef WHERE SheetDefNum={new}")), "0");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM sheetfielddef WHERE SheetDefNum={new}")), "0");
    assert_eq!(
        one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='SheetDef ZZ Sheet Test was deleted.'", guard.max_log)),
        "1"
    );

    // Closing the window sends the Sheets signal.
    press(&mut h, "Close");
    assert!(main(&mut h).setup_sheets.list.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=31", guard.max_sig)), "1");
    drop(h);
    drop(guard);
}

#[test]
fn sheet_editor_canvas_moves_and_resizes() {
    let mut sheet = sh::Sheet { def: sh::new_sheet(), fields: vec![] };
    sheet.def.sheet_type = cd_model::SheetTypeEnum::PatientLetter;
    let mut e = Editor::new(sheet, true, false);
    let d = e.sheet.def.clone();
    let mut f = cd_core::setup_sheets::edit::new_for_button(&d, cd_model::SheetFieldType::Rectangle);
    f.x_pos = 100;
    f.y_pos = 100;
    f.width = 50;
    f.height = 50;
    e.add_field(f);
    // A click on the border selects; a drag moves it.
    let mut drag = e.mouse_down(101, 101, false);
    assert_eq!(e.selected, vec![0]);
    e.mouse_drag(&mut drag, 121, 131);
    e.mouse_up(drag, 121, 131);
    assert_eq!((e.sheet.fields[0].x_pos, e.sheet.fields[0].y_pos), (120, 130));
    // The grab handle resizes.
    let mut drag = e.mouse_down(170, 180, false);
    e.mouse_drag(&mut drag, 190, 200);
    e.mouse_up(drag, 190, 200);
    assert_eq!((e.sheet.fields[0].width, e.sheet.fields[0].height), (70, 70));
    // The middle of a rectangle is not a hit.
    let drag = e.mouse_down(150, 160, false);
    assert!(e.selected.is_empty());
    e.mouse_up(drag, 150, 160);
    e.undo();
    assert_eq!(e.sheet.fields[0].width, 50, "undo takes back the resize");
    e.redo();
    assert_eq!(e.sheet.fields[0].width, 70);
    e.selected = vec![0];
    e.nudge(-7, 0);
    assert_eq!(e.sheet.fields[0].x_pos, 113);
    assert_eq!(e.page_remove().unwrap_err(), "Already at one page minimum.");
    e.page_add().unwrap();
    assert_eq!(e.sheet.def.page_count, 2);
}
