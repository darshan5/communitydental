//! The Select Patient window follows Setup > Display Fields (category PatientSelect): the saved columns in the saved
//! order with their headings and widths, 24.3's defaults when none are saved, and cells filled as 24.3 fills them.
//! Runs on cdtest. The office's own PatientSelect rows are kept in memory and put back by number afterwards (also
//! when the test fails part way); those rows are compared with the saved copy at the end (other tests change other
//! categories at the same time, so the whole table's checksum is not compared).
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use cd_model::{DisplayField, DisplayFieldCategory};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-patsel-display");
    app.connect(settings());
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
/// The office's PatientSelect rows, every column, by number.
fn snapshot(db: &mut Db) -> Vec<String> {
    db.rows(
        "SELECT CONCAT_WS('|', DisplayFieldNum, InternalName, ItemOrder, Description, ColumnWidth, Category, ChartViewNum, MD5(PickList), DescriptionOverride) FROM displayfield WHERE Category = 1 ORDER BY DisplayFieldNum",
        (),
    )
    .unwrap()
    .into_iter()
    .map(|r| r[0].as_str().to_string())
    .collect()
}

/// Puts the office's PatientSelect rows back as they were, by number, and removes the test's rows.
struct Restore {
    saved: Vec<DisplayField>,
    max_field: i64,
}
impl Drop for Restore {
    fn drop(&mut self) {
        let Ok(mut db) = Db::connect(&settings()) else { return };
        let _ = db.execute("DELETE FROM displayfield WHERE Category = 1 AND DisplayFieldNum > ?", (self.max_field,));
        for f in &self.saved {
            let _ = db.execute(
                "INSERT IGNORE INTO displayfield (DisplayFieldNum, InternalName, ItemOrder, Description, ColumnWidth, Category, ChartViewNum, PickList, DescriptionOverride) VALUES (?,?,?,?,?,?,?,?,?)",
                (f.display_field_num, f.internal_name.clone(), f.item_order, f.description.clone(), f.column_width, f.category.0, f.chart_view_num, f.pick_list.clone(), f.description_override.clone()),
            );
        }
    }
}

fn open_and_search(h: &mut Ui, text: &str) {
    main(h).find = None;
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Select Patient").click();
    h.run_steps(3);
    let (last, first) = text.split_once(", ").unwrap_or((text, ""));
    h.get_by_role_and_label(Role::TextInput, "Last Name").focus();
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, "Last Name").type_text(last);
    h.run_steps(2);
    if !first.is_empty() {
        h.get_by_role_and_label(Role::TextInput, "First Name").focus();
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, "First Name").type_text(first);
    }
    h.run_steps(4);
}
fn headings(h: &mut Ui) -> Vec<(String, i32)> {
    main(h).find.as_ref().unwrap().grid.as_ref().unwrap().columns.iter().map(|c| (c.heading.clone(), c.width)).collect()
}
fn first_row(h: &mut Ui) -> Vec<String> {
    main(h).find.as_ref().unwrap().grid.as_ref().unwrap().rows[0].clone()
}

#[test]
fn patient_select_follows_display_fields() {
    let mut db = Db::connect(&settings()).unwrap();
    let before = snapshot(&mut db);
    let saved = db.select::<DisplayField>("WHERE Category = 1 ORDER BY ItemOrder", ()).unwrap();
    let max_field = db.rows("SELECT COALESCE(MAX(DisplayFieldNum), 0) FROM displayfield", ()).unwrap()[0][0].as_i64();
    let restore = Restore { saved: saved.clone(), max_field };
    let mut h = started();

    // The office's own layout, as saved.
    open_and_search(&mut h, "Zarren, Bob");
    let expect: Vec<(String, i32)> =
        saved.iter().map(|f| (if f.description.is_empty() { f.internal_name.clone() } else { f.description.clone() }, f.column_width)).collect();
    assert_eq!(headings(&mut h), expect, "the saved columns");
    if !saved.is_empty() {
        let i = saved.iter().position(|f| f.internal_name == "LastName");
        if let Some(i) = i {
            assert_eq!(first_row(&mut h)[i], "Zarren");
        }
    }

    // Nothing saved: 24.3's default list.
    db.execute("DELETE FROM displayfield WHERE Category = 1", ()).unwrap();
    open_and_search(&mut h, "Zarren, Bob");
    let defaults: Vec<(String, i32)> =
        [("LastName", 75), ("First Name", 75), ("Pref Name", 60), ("Age", 30), ("SSN", 70), ("Hm Phone", 90), ("Wk Phone", 90), ("PatNum", 80), ("Address", 100), ("Status", 65)]
            .iter()
            .map(|(n, w)| (n.to_string(), *w))
            .collect();
    assert_eq!(headings(&mut h), defaults, "24.3's defaults");
    let row = first_row(&mut h);
    assert_eq!((row[0].as_str(), row[1].as_str(), row[7].as_str(), row[9].as_str()), ("Zarren", "Bob", "21", "Patient"));

    // A layout of the test's own: order, descriptions and the columns that need lookups.
    let layout = [("PatNum", "", 55), ("LastName", "Surname", 110), ("Birthdate", "", 80), ("Bill Type", "Billing", 90), ("Pri Prov", "", 70), ("Age", "", 35)];
    for (i, (name, descr, w)) in layout.iter().enumerate() {
        let mut f = DisplayField { category: DisplayFieldCategory::PatientSelect, internal_name: name.to_string(), description: descr.to_string(), column_width: *w, item_order: i as i32, ..Default::default() };
        db.insert(&mut f).unwrap();
    }
    open_and_search(&mut h, "Zarren, Bob");
    assert_eq!(
        headings(&mut h),
        vec![("PatNum".into(), 55), ("Surname".into(), 110), ("Birthdate".into(), 80), ("Billing".into(), 90), ("Pri Prov".into(), 70), ("Age".into(), 35)]
    );
    let p = db.rows("SELECT Birthdate, BillingType, PriProv FROM patient WHERE PatNum = 21", ()).unwrap();
    let birth = p[0][0].as_date_time().date();
    let bill = db.rows("SELECT ItemName FROM definition WHERE DefNum = ?", (p[0][1].as_i64(),)).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default();
    let prov = db.rows("SELECT Abbr FROM provider WHERE ProvNum = ?", (p[0][2].as_i64(),)).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default();
    let today = chrono::Local::now().date_naive();
    let row = first_row(&mut h);
    assert_eq!(row[0], "21");
    assert_eq!(row[1], "Zarren");
    assert_eq!(row[2], cd_core::format::short_date(birth));
    assert_eq!(row[3], bill);
    assert_eq!(row[4], prov);
    assert_eq!(row[5], cd_core::report_lists::date_to_age(birth, today).to_string());
    // The headings are drawn.
    assert!(h.query_by_label("Surname").is_some(), "the saved heading shows");
    assert!(h.query_by_label("Billing").is_some());

    drop(h);
    drop(restore);
    assert_eq!(snapshot(&mut db), before, "the PatientSelect rows are as they were");
}
