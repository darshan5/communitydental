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

/// The sheet tests take turns: each one's clean-up removes the "ZZ" sheets it finds.
/// Shared with the patient forms tests: a custom sheet made here replaces the internal ones in their picker.
pub(crate) static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn turn() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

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
    max_eclip: i64,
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
            max_eclip: n(&mut db, "SELECT IFNULL(MAX(EClipboardSheetDefNum),0) FROM eclipboardsheetdef"),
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
        let _ = db.execute(&format!("DELETE FROM eclipboardsheetdef WHERE EClipboardSheetDefNum>{}", self.max_eclip), ());
    }
}

#[test]
fn sheets_window_copy_new_edit_delete() {
    let _turn = turn();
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
    let _turn = turn();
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

/// A medical history (a sheet with a mobile layout) used by eClipboard: an input without a mobile caption stops Save,
/// turning the mobile layout off is refused, and Save asks whether patients fill the sheet out again.
#[test]
fn sheet_editor_mobile_layout_and_eclipboard() {
    let _turn = turn();
    let guard = Restore::new();
    let mut h = started();
    let new = {
        let m = main(&mut h);
        let w = m.session.sheets_window().unwrap();
        let i = w.internal.iter().position(|x| x.def.description == "Medical History").unwrap();
        let a = m.session.sheets_copy_internal(&w, i).unwrap();
        a.sheet_def_num
    };
    {
        let db = &mut main(&mut h).session.db;
        db.execute("UPDATE sheetdef SET Description='ZZ Mobile' WHERE SheetDefNum=?", (new,)).unwrap();
        // Through the model, which leaves out SheetDefNumsConsidered on a database with 24.3's schema.
        db.insert(&mut cd_model::EClipboardSheetDef { sheet_def_num: new, ..Default::default() }).unwrap();
        let m = main(&mut h);
        let w = m.session.sheets_window().unwrap();
        m.setup_sheets.list = Some(ListWin { w, filter: vec![], sel_internal: None, sel_custom: None });
        let sheet = m.session.sheet_load(new).unwrap().unwrap();
        m.setup_sheets.editor = Some(EditorWin::new(&mut m.session, Editor::new(sheet, false, false)).unwrap());
    }
    h.run_steps(3);
    {
        let e = &main(&mut h).setup_sheets.editor.as_ref().unwrap().e;
        assert!(e.eclipboard_uses && e.mobile.visible, "eClipboard uses it; the mobile designer opens with it");
    }
    // A new input field: after the list is refilled it is in the designer, without a mobile caption.
    {
        let ew = main(&mut h).setup_sheets.editor.as_mut().unwrap();
        let d = ew.e.sheet.def.clone();
        let mut f = cd_core::setup_sheets::edit::new_for_button(&d, cd_model::SheetFieldType::InputField);
        f.field_name = "misc".into();
        f.x_pos = 300;
        f.y_pos = 1050;
        f.width = 100;
        f.height = 20;
        ew.e.add_from_window(f);
        ew.e.show_changed();
    }
    press(&mut h, "Save");
    assert_eq!(
        notice(&mut h).as_deref(),
        Some("All mobile fields must have a valid Mobile Caption. Turn off 'Use Mobile Layout' for this Sheet or set all Mobile Captions.")
    );
    ok_notice(&mut h);
    // Turning the mobile layout off is refused while eClipboard uses the sheet.
    {
        let ew = main(&mut h).setup_sheets.editor.as_mut().unwrap();
        let mut d = ew.e.sheet.def.clone();
        d.has_mobile_layout = false;
        ew.e.apply_properties(d, None);
    }
    h.run_steps(2);
    assert!(notice(&mut h).unwrap_or_default().starts_with("This sheet is currently being used by eClipboard"));
    assert!(main(&mut h).setup_sheets.editor.as_ref().unwrap().e.sheet.def.has_mobile_layout, "the mobile layout stays on");
    ok_notice(&mut h);
    // Give the input its caption (the field window's OK refills the list).
    {
        let ew = main(&mut h).setup_sheets.editor.as_mut().unwrap();
        let i = ew.e.sheet.fields.iter().position(|f| f.field_type == cd_model::SheetFieldType::InputField && f.y_pos == 1050).unwrap();
        let mut f = ew.e.sheet.fields[i].clone();
        f.ui_label_mobile = "Note:".into();
        ew.e.apply_edit(i, Some(f));
    }
    press(&mut h, "Save");
    assert!(h.query_by_label(cd_core::setup_sheets::edit::ECLIPBOARD_QUESTION).is_some(), "the eClipboard question");
    h.get_by_label(cd_core::setup_sheets::edit::ECLIPBOARD_CHECK).click();
    h.run_steps(2);
    press(&mut h, "OK");
    assert!(h.query_by_label(cd_core::setup_sheets::edit::ECLIPBOARD_SURE).is_some(), "are you sure");
    press(&mut h, "Yes");
    assert!(main(&mut h).setup_sheets.editor.is_none(), "saved and closed");
    assert_eq!(one(&mut h, &format!("SELECT RevID FROM sheetdef WHERE SheetDefNum={new}")), "2");
    assert_eq!(one(&mut h, &format!("SELECT PrefillStatusOverride FROM eclipboardsheetdef WHERE SheetDefNum={new}")), "2", "patients fill it out again");
    let tom: i64 = one(&mut h, &format!("SELECT TabOrderMobile FROM sheetfielddef WHERE SheetDefNum={new} AND FieldType=1 AND YPos=1050")).parse().unwrap();
    assert!(tom > 0, "the new input has a mobile place");
    drop(h);
    let mut db = db().unwrap();
    db.execute(&format!("DELETE FROM sheetfielddef WHERE SheetDefNum={new}"), ()).unwrap();
    db.execute(&format!("DELETE FROM sheetdef WHERE SheetDefNum={new}"), ()).unwrap();
    drop(guard);
}

/// The signature box and combo box windows, Tab Order mode and Auto Snap on a copied patient form.
#[test]
fn sheet_editor_sig_combo_tab_snap() {
    let _turn = turn();
    let guard = Restore::new();
    let mut h = started();
    let new = {
        let m = main(&mut h);
        let w = m.session.sheets_window().unwrap();
        let i = w.internal.iter().position(|x| x.def.description == "Registration Form").unwrap();
        m.session.sheets_copy_internal(&w, i).unwrap().sheet_def_num
    };
    {
        let m = main(&mut h);
        m.session.db.execute("UPDATE sheetdef SET Description='ZZ Tab' WHERE SheetDefNum=?", (new,)).unwrap();
        let w = m.session.sheets_window().unwrap();
        m.setup_sheets.list = Some(ListWin { w, filter: vec![], sel_internal: None, sel_custom: None });
        let sheet = m.session.sheet_load(new).unwrap().unwrap();
        m.setup_sheets.editor = Some(EditorWin::new(&mut m.session, Editor::new(sheet, false, false)).unwrap());
    }
    h.run_steps(3);
    let count = |h: &mut Ui| main(h).setup_sheets.editor.as_ref().unwrap().e.sheet.fields.len();
    let before = count(&mut h);

    // Signature box: required and restricted to providers is refused.
    press(&mut h, "Signature");
    assert!(h.query_by_label("Edit Signature Box Field").is_some());
    if let Some((_, FieldWin::Sig(w))) = &mut main(&mut h).setup_sheets.editor.as_mut().unwrap().field_win {
        w.required = true;
        w.restrict_to_providers = true;
        w.ui_label = "Sign here".into();
    }
    press(&mut h, "Save");
    assert_eq!(notice(&mut h).as_deref(), Some("You may not require signature boxes that are restricted to providers."));
    ok_notice(&mut h);
    if let Some((_, FieldWin::Sig(w))) = &mut main(&mut h).setup_sheets.editor.as_mut().unwrap().field_win {
        w.restrict_to_providers = false;
    }
    press(&mut h, "Save");
    assert_eq!(count(&mut h), before + 1, "the signature box is added");

    // Combo box: an option typed, then a pre-set list replaces the options.
    press(&mut h, "Combo Box");
    assert!(h.query_by_label("Edit ComboBox").is_some());
    if let Some((_, FieldWin::Combo(w))) = &mut main(&mut h).setup_sheets.editor.as_mut().unwrap().field_win {
        w.option = "Typed".into();
    }
    h.run_steps(1);
    press(&mut h, "Add");
    pick(&mut h, "Urgency");
    {
        let ew = main(&mut h).setup_sheets.editor.as_ref().unwrap();
        let Some((_, FieldWin::Combo(w))) = &ew.field_win else { panic!("combo window") };
        assert_eq!(w.options, vec!["Unknown", "NoProblems", "NeedsCare", "Urgent"]);
    }
    press(&mut h, "Save");
    {
        let e = &main(&mut h).setup_sheets.editor.as_ref().unwrap().e;
        let f = e.sheet.fields.iter().find(|f| f.field_type == cd_model::SheetFieldType::ComboBox).unwrap();
        assert_eq!((f.field_name.as_str(), f.field_value.as_str(), f.width, f.height), ("", ";Unknown|NoProblems|NeedsCare|Urgent", 155, 19));
    }

    // A mobile header: added from its box, renamed, then deleted (no undo step either time).
    let undo_before = main(&mut h).setup_sheets.editor.as_ref().unwrap().e.undo_text().map(|x| x.to_string());
    press(&mut h, "Add Mobile Header");
    main(&mut h).setup_sheets.editor.as_mut().unwrap().ask = Some(super::editor::Ask::MobileHeader(None, "About you".into()));
    h.run_steps(2);
    press(&mut h, "OK");
    let mh = {
        let e = &main(&mut h).setup_sheets.editor.as_ref().unwrap().e;
        e.sheet.fields.iter().position(|f| f.field_type == cd_model::SheetFieldType::MobileHeader && f.ui_label_mobile == "About you").expect("header added")
    };
    {
        let m = main(&mut h);
        let ew = m.setup_sheets.editor.as_mut().unwrap();
        ew.edit_field(mh, &mut m.session);
    }
    main(&mut h).setup_sheets.editor.as_mut().unwrap().ask = Some(super::editor::Ask::MobileHeader(Some(mh), "About".into()));
    h.run_steps(2);
    press(&mut h, "OK");
    assert!(main(&mut h).setup_sheets.editor.as_ref().unwrap().e.sheet.fields.iter().any(|f| f.ui_label_mobile == "About" && f.field_type == cd_model::SheetFieldType::MobileHeader));
    let mh = main(&mut h).setup_sheets.editor.as_ref().unwrap().e.sheet.fields.iter().position(|f| f.ui_label_mobile == "About").unwrap();
    main(&mut h).setup_sheets.editor.as_mut().unwrap().ask = Some(super::editor::Ask::MobileHeader(Some(mh), "About".into()));
    h.run_steps(2);
    press(&mut h, "Delete");
    assert!(!main(&mut h).setup_sheets.editor.as_ref().unwrap().e.sheet.fields.iter().any(|f| f.ui_label_mobile == "About"));
    assert_eq!(main(&mut h).setup_sheets.editor.as_ref().unwrap().e.undo_text().map(|x| x.to_string()), undo_before);

    // Patient image: a category must be picked (when the images are kept in a folder).
    if !main(&mut h).setup_sheets.editor.as_ref().unwrap().images_in_db {
        press(&mut h, "Pat Image");
        assert!(h.query_by_label("Edit Patient Image").is_some());
        press(&mut h, "Save");
        assert_eq!(notice(&mut h).as_deref(), Some("Please select an image category first."));
        ok_notice(&mut h);
        press(&mut h, "Cancel");
    }

    // Tab Order mode: a click numbers an input field 1; clicking it again takes it out (0).
    press(&mut h, "Tab Order");
    let fi = {
        let e = &mut main(&mut h).setup_sheets.editor.as_mut().unwrap().e;
        assert!(e.tab_mode);
        let fi = e.sheet.fields.iter().position(|f| f.field_type == cd_model::SheetFieldType::InputField && f.field_name == "LName").unwrap();
        e.tab_click(fi);
        let fi = e.sheet.fields.iter().position(|f| f.field_name == "LName").unwrap();
        assert_eq!((e.sheet.fields[fi].tab_order, e.tab_badge(fi)), (1, Some((1, true))));
        e.tab_click(fi);
        e.sheet.fields.iter().position(|f| f.field_name == "LName").unwrap()
    };
    assert_eq!(main(&mut h).setup_sheets.editor.as_ref().unwrap().e.sheet.fields[fi].tab_order, 0);
    press(&mut h, "Tab Order");

    // Auto Snap: 5 is refused; 20 snaps a moved field to the grid corner above and left of it.
    press(&mut h, "Auto Snap");
    main(&mut h).setup_sheets.editor.as_mut().unwrap().ask = Some(super::editor::Ask::Snap("5".into()));
    h.run_steps(2);
    press(&mut h, "OK");
    assert_eq!(notice(&mut h).as_deref(), Some("Please enter a value between 10 and 100, or 0 to disable."));
    ok_notice(&mut h);
    main(&mut h).setup_sheets.editor.as_mut().unwrap().ask = Some(super::editor::Ask::Snap("20".into()));
    h.run_steps(2);
    press(&mut h, "OK");
    {
        let e = &mut main(&mut h).setup_sheets.editor.as_mut().unwrap().e;
        assert_eq!(e.snap, 20);
        let fi = e.sheet.fields.iter().position(|f| f.field_name == "FName").unwrap();
        let (x, y) = (e.sheet.fields[fi].x_pos + 2, e.sheet.fields[fi].y_pos + 2);
        let d = e.mouse_down(x, y, false);
        let mut d = d;
        e.mouse_drag(&mut d, x + 13, y + 27);
        e.mouse_up(d, x + 13, y + 27);
        let fi = e.sheet.fields.iter().position(|f| f.field_name == "FName").unwrap();
        let f = &e.sheet.fields[fi];
        assert_eq!((f.x_pos % 20, f.y_pos % 20), (0, 0), "snapped to the grid");
    }
    drop(h);
    let mut db = db().unwrap();
    db.execute(&format!("DELETE FROM sheetfielddef WHERE SheetDefNum={new}"), ()).unwrap();
    db.execute(&format!("DELETE FROM sheetdef WHERE SheetDefNum={new}"), ()).unwrap();
    drop(guard);
}
