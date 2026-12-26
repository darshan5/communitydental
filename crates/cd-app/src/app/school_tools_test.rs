//! Certifications, Evaluations, the Setup Wizard and Database Maintenance Pat on cdtest, with a certification category
//! and certification of our own (named Zzsct) that are removed afterwards with every row the test made.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-school-tools");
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
fn press(h: &mut Ui, label: &str) {
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}

/// Our category definition and certification; removed (with any completion of the cert) on drop.
struct Guard {
    def: i64,
    cert: i64,
    /// databasemaintenance rows Database Maintenance Pat adds for missing methods are removed again.
    dbm0: i64,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let Ok(mut db) = Db::connect(&settings()) else { return };
        let _ = db.execute(&format!("DELETE FROM certemployee WHERE CertNum={}", self.cert), ());
        let _ = db.execute(&format!("DELETE FROM cert WHERE CertNum={} AND Description='Zzsct CPR'", self.cert), ());
        let _ = db.execute(&format!("DELETE FROM definition WHERE DefNum={} AND Category=52 AND ItemName='Zzsct Safety'", self.def), ());
        let _ = db.execute(&format!("DELETE FROM databasemaintenance WHERE DatabaseMaintenanceNum>{} AND IsHidden=0 AND IsOld=0 AND DateLastRun='0001-01-01'", self.dbm0), ());
    }
}

#[test]
fn school_tools_windows() {
    let mut h = started();
    let s = &mut main(&mut h).session;
    let mut d = cd_model::Def { category: cd_model::DefCat::CertificationCategories, item_order: 95, item_name: "Zzsct Safety".into(), ..Default::default() };
    s.db.insert(&mut d).unwrap();
    let mut c = cd_model::Cert { description: "Zzsct CPR".into(), wiki_page_link: "CPR".into(), cert_category_num: d.def_num, ..Default::default() };
    s.db.insert(&mut c).unwrap();
    let dbm0 = s.db.rows("SELECT IFNULL(MAX(DatabaseMaintenanceNum),0) FROM databasemaintenance", ()).unwrap()[0][0].as_i64();
    let _g = Guard { def: d.def_num, cert: c.cert_num, dbm0 };

    // ---- Certifications: the grid lists our cert; a completion saved for Amy shows its date after the refill.
    main(&mut h).certs_open();
    h.run_steps(4);
    assert!(h.query_by_label("Certifications").is_some());
    {
        let m = main(&mut h);
        let w = m.school.certs.as_ref().unwrap();
        assert!(w.grid.rows.iter().any(|r| r.cells[1].text == "Zzsct CPR" && r.cells[0].text == "Zzsct Safety"));
    }
    let today = main(&mut h).session.today();
    {
        let m = main(&mut h);
        // A double click with no employee chosen is refused.
        assert_eq!(m.session.cert_emp_open(c.cert_num, None).unwrap_err().0, "Please select an Employee first.");
        let mut ew = m.session.cert_emp_open(c.cert_num, Some(2)).unwrap();
        assert!(ew.is_new);
        assert_eq!(ew.category, "Zzsct Safety");
        ew.date = cd_core::format::short_date_raw(today + chrono::Duration::days(1));
        assert_eq!(m.session.cert_emp_save(&ew).unwrap_err().0, "Date can not be greater than today.");
        ew.date = cd_core::format::short_date_raw(today);
        ew.note = "zz note".into();
        m.session.cert_emp_save(&ew).unwrap();
        let w = m.school.certs.as_mut().unwrap();
        w.emp = Some(2);
        w.fill(&mut m.session).unwrap();
        let row = w.grid.rows.iter().find(|r| r.cells[1].text == "Zzsct CPR").unwrap();
        assert_eq!(row.cells[3].text, cd_core::format::short_date_raw(today));
        assert_eq!(row.cells[4].text, "zz note");
        // Only show incomplete drops it.
        w.incomplete = true;
        w.fill(&mut m.session).unwrap();
        assert!(!w.grid.rows.iter().any(|r| r.cells[1].text == "Zzsct CPR"));
    }
    // Setup: the category's grid; deleting a cert in use is refused.
    press(&mut h, "Setup");
    {
        let m = main(&mut h);
        assert!(m.school.certs.as_ref().unwrap().setup.is_some());
        let (list, g) = m.session.cert_setup_fill(d.def_num).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(g.rows[0].cells[0].text, "Zzsct CPR");
        assert!(m.session.cert_edit_delete_check(c.cert_num).unwrap_err().0.starts_with("Certificiation is still in use"));
        m.school.certs = None;
    }
    h.run_steps(2);

    // ---- Setup Wizard: the items with their statuses and a category row first.
    main(&mut h).wizard_open();
    h.run_steps(4);
    assert!(h.query_by_label("Setup Wizard").is_some());
    {
        let m = main(&mut h);
        let w = m.school.wizard.as_ref().unwrap();
        let g = w.wiz.grid();
        assert_eq!(g.rows[0].cells[0].text, "\r\nPre-Setup\r\n");
        assert_eq!(g.rows[1].cells[0].text, "     Registration Key");
        assert!(w.wiz.items.iter().any(|i| i.name == "Practice Info" && i.status == cd_core::setup_wizard::WizStatus::Complete));
        m.school.wizard = None;
    }

    // ---- Database Maintenance Pat: Check without a patient is refused; with one, every patient check runs.
    main(&mut h).patient = None;
    main(&mut h).pat_dbm_open();
    h.run_steps(4);
    assert!(h.query_by_label("Database Maintenance Pat").is_some());
    press(&mut h, "Check");
    assert_eq!(main(&mut h).school.msgs.front().map(|s| s.as_str()), Some("Select a patient first."));
    press(&mut h, "OK");
    let _ = main(&mut h).pat_dbm_picked(17);
    press(&mut h, "Check");
    for _ in 0..40 {
        h.run_steps(2);
        if main(&mut h).school.pat_dbm.as_ref().is_some_and(|w| w.run.is_none()) {
            break;
        }
    }
    {
        let w = main(&mut h).school.pat_dbm.as_ref().unwrap();
        assert!(!w.res_checks.is_empty());
        assert!(w.res_checks.iter().all(|r| !r.is_empty() && r != "Running..."));
    }
    main(&mut h).school.pat_dbm = None;

    // ---- Evaluations: Admin opens the list (no instructor, so no Add).
    main(&mut h).evals_open();
    h.run_steps(4);
    {
        let m = main(&mut h);
        if let Some(w) = m.school.evals.as_ref() {
            assert!(!w.data.can_add());
        }
        m.school.evals = None;
        m.school.msgs.clear();
    }
    h.run_steps(2);
}
