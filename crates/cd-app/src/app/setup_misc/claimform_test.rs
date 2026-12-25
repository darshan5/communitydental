//! Kittest for Setup > Claim Forms' internal grid, Copy, Export, Import, Add and the claim form editor. Runs on cdtest
//! and puts back what it changes, also when it fails part way: its claim forms and items, its ClaimForms signals, its
//! "Claim Forms" log entries (with their hashes) and its exported file.
use super::*;
use super::super::{App, Screen};
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-claimforms");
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
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> i64 {
    main(h).session.db.rows(sql, ()).unwrap()[0][0].as_i64()
}
fn notice(h: &mut Ui) -> Option<String> {
    main(h).setup_misc.notice.clone()
}
fn cf(h: &mut Ui) -> &mut CfWin {
    main(h).setup_misc.claim_forms.as_mut().expect("the Claim Forms window")
}
fn editor(h: &mut Ui) -> &mut claimform_edit::EditWin {
    cf(h).edit.as_mut().expect("the claim form editor")
}

fn db() -> Option<cd_db::Db> {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).ok()
}

fn export_path() -> std::path::PathBuf {
    std::env::temp_dir().join("cd-test-claimform-export.xml")
}

struct Restore {
    max_form: i64,
    max_item: i64,
    max_log: i64,
    max_sig: i64,
}

impl Restore {
    fn new() -> Self {
        let mut db = db().unwrap();
        let mut n = |sql: &str| db.rows(sql, ()).unwrap()[0][0].as_i64();
        Restore {
            max_form: n("SELECT IFNULL(MAX(ClaimFormNum),0) FROM claimform"),
            max_item: n("SELECT IFNULL(MAX(ClaimFormItemNum),0) FROM claimformitem"),
            max_log: n("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            max_sig: n("SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
        }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(export_path());
        let Some(mut db) = db() else { return };
        let _ = db.execute(&format!("DELETE FROM claimformitem WHERE ClaimFormItemNum>{} OR ClaimFormNum>{}", self.max_item, self.max_form), ());
        let _ = db.execute(&format!("DELETE FROM claimform WHERE ClaimFormNum>{}", self.max_form), ());
        let _ = db.execute(
            &format!(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.PermType=8 AND l.LogText='Claim Forms'",
                self.max_log
            ),
            (),
        );
        let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType=23", self.max_sig), ());
    }
}

#[test]
fn claim_forms_internal_copy_import_export_and_editor() {
    let r = Restore::new();
    let mut h = started();
    // The window (the menu refuses on cdtest, which keeps files in the database; the window itself is the same).
    {
        let m = main(&mut h);
        m.session.require(cd_model::EnumPermType::Setup).unwrap();
        let mut w = cd_core::setup_misc::ClaimFormsWindow::default();
        m.session.claim_forms_fill(&mut w).unwrap();
        m.setup_misc.claim_forms = Some(CfWin::new(w));
    }
    h.run_steps(3);
    let internal: Vec<String> = cf(&mut h).internal.iter().map(|d| d.form.description.clone()).collect();
    assert_eq!(internal.len(), 14);
    assert_eq!(internal[0], "HCFA-1500");
    assert!(h.query_all_by_label("Denti-Cal-13").count() >= 1, "the internal grid shows the forms");
    // Copy with nothing picked in the internal grid.
    press(&mut h, "Copy");
    assert_eq!(notice(&mut h).as_deref(), Some("Please select an item from the internal grid to copy over to the custom grid."));
    press(&mut h, "OK");
    // Copy UB04: a new custom form with its 179 items.
    let before = cf(&mut h).w.forms.len();
    cf(&mut h).isel = internal.iter().position(|d| d == "UB04");
    press(&mut h, "Copy");
    assert_eq!(cf(&mut h).w.forms.len(), before + 1);
    let ub = one(&mut h, &format!("SELECT MAX(ClaimFormNum) FROM claimform WHERE Description='UB04' AND ClaimFormNum>{}", r.max_form));
    assert!(ub > r.max_form);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM claimformitem WHERE ClaimFormNum={ub}")), 179);
    assert_eq!(one(&mut h, &format!("SELECT ROUND(FontSize*100) FROM claimform WHERE ClaimFormNum={ub}")), 975, "Tahoma 9.75");
    // Export the copy, then Import the file back.
    let row = cf(&mut h).w.forms.iter().position(|f| f.claim_form_num == ub);
    cf(&mut h).sel = row;
    cf(&mut h).test_path = Some(export_path());
    press(&mut h, "Export");
    assert_eq!(notice(&mut h).as_deref(), Some("Exported"));
    press(&mut h, "OK");
    let xml = std::fs::read_to_string(export_path()).unwrap();
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<ClaimForm xmlns:xsi="), "{}", &xml[..80]);
    assert!(xml.contains("  <Description>UB04</Description>\r\n") && xml.ends_with("</ClaimForm>"));
    press(&mut h, "Import");
    assert_eq!(notice(&mut h).as_deref(), Some("Imported"));
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM claimform WHERE Description='UB04' AND ClaimFormNum>{}", r.max_form)), 2);
    let imported = one(&mut h, &format!("SELECT MAX(ClaimFormNum) FROM claimform WHERE Description='UB04' AND ClaimFormNum>{}", r.max_form));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM claimformitem WHERE ClaimFormNum={imported}")), 179);
    // Add: a new blank form opens in the editor; its item is written as soon as the item window saves.
    press(&mut h, "Add");
    assert!(cf(&mut h).edit.is_some());
    let added = editor(&mut h).e.def.form.claim_form_num;
    assert_eq!(one(&mut h, &format!("SELECT Width*10000+Height FROM claimform WHERE ClaimFormNum={added}")), 850 * 10000 + 1100);
    press(&mut h, "Add");
    assert!(editor(&mut h).item.is_some(), "the item window");
    editor(&mut h).item.as_mut().unwrap().field = cd_core::setup_misc::claimform_fields::FIELD_NAMES.iter().position(|n| *n == "PatientLastFirst");
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(editor(&mut h).item.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM claimformitem WHERE ClaimFormNum={added} AND FieldName='PatientLastFirst' AND YPos=540")), 1);
    assert_eq!(editor(&mut h).e.selected, vec![0]);
    assert_eq!(editor(&mut h).e.y_text, "540");
    // Moving it: the mouse on the canvas picks it, a drag moves it, and the arrow keys nudge it.
    {
        let e = &mut editor(&mut h).e;
        e.select(vec![]);
        let today = chrono::Local::now().date_naive();
        e.mouse_down(5.0, 545.0, false, today, &|t| (t.len() as f32 * 7.0, 14.0));
        assert_eq!(e.selected, vec![0], "the click picks the item under it");
        e.drag(10.0, 20.0);
    }
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!((editor(&mut h).e.def.items[0].x_pos, editor(&mut h).e.def.items[0].y_pos), (11.0, 560.0));
    // Save needs a description.
    press(&mut h, "Save");
    assert_eq!(notice(&mut h).as_deref(), Some("You must enter a description first."));
    press(&mut h, "OK");
    editor(&mut h).e.description = "Zztest Kit".into();
    h.run_steps(2);
    press(&mut h, "Save");
    assert!(cf(&mut h).edit.is_none(), "Save closes the editor");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM claimform WHERE ClaimFormNum={added} AND Description='Zztest Kit' AND FontName='Arial' AND FontSize=8")), 1);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM claimformitem WHERE ClaimFormNum={added} AND XPos=11 AND YPos=560")), 1);
    // Add then Cancel: the new form and its item are deleted again.
    press(&mut h, "Add");
    let cancelled = editor(&mut h).e.def.form.claim_form_num;
    press(&mut h, "Cancel");
    assert!(cf(&mut h).edit.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM claimform WHERE ClaimFormNum={cancelled}")), 0);
    // An internal form opens read-only: no Save, its items listed.
    let ub_i = internal.iter().position(|d| d == "UB04").unwrap();
    {
        let c = cf(&mut h);
        let e = ClaimFormEdit::open(&c.internal[ub_i], false);
        c.edit = Some(claimform_edit::EditWin::new(e));
    }
    h.run_steps(3);
    assert!(h.query_by_label("This is an internal claim form. Copy it to the custom list to make changes.").is_some());
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "Save").count(), 0);
    press(&mut h, "Close");
    assert!(cf(&mut h).edit.is_none());
    // Closing the list: the ClaimForms signal (the window changed) and the Setup log entry.
    press(&mut h, "Close");
    assert!(main(&mut h).setup_misc.claim_forms.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=23", r.max_sig)), 1);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=8 AND LogText='Claim Forms'", r.max_log)), 1);
    drop(r);
}
