//! The Chart and Account modules' patient information grids, from their display field categories, on cdtest: the
//! office's saved Chart layout for a test patient of our own (9942), the Account grid hidden with no fields and shown
//! with fields of our own, and double-clicks opening the patient edit window or saying what isn't built. The test's
//! patient, its patient field and display rows are removed afterwards, also when it fails part way.
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9942;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-pt-info");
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
fn double_click(h: &mut Ui, label: &str) {
    h.run_steps(20);
    let at = h.get_by_label(label).rect().center();
    h.hover_at(at);
    h.run_steps(2);
    for _ in 0..2 {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.run_steps(1);
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(1);
    }
    h.run_steps(4);
}

/// Removes everything the test adds (by the test's own names and numbers).
struct Guard;
impl Guard {
    fn new() -> Guard {
        let g = Guard;
        g.clean();
        let mut d = Db::connect(&settings()).unwrap();
        d.execute(
            "INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType,Premed,MedUrgNote,DateFirstVisit) VALUES (?,'Zzptinfokit','Kit','1985-04-05',0,?,1,40,1,'Kit urgent','2021-02-03')",
            (PAT, PAT),
        )
        .unwrap();
        // A field the patient has whose definition doesn't exist (shown when DisplayRenamedPatFields is on, as in cdtest).
        d.execute("INSERT INTO patfield (PatNum,FieldName,FieldValue) VALUES (?,'Zzpikit Field','kit value')", (PAT,)).unwrap();
        g
    }
    fn clean(&self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        let _ = d.execute("DELETE FROM displayfield WHERE Category = 10 AND ColumnWidth = 9 AND Description LIKE 'Zzpikit%'", ());
        let _ = d.execute("DELETE FROM patfield WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = ?", (PAT,));
        // Opening the patient makes a patient note row; it goes with the patient.
        let _ = d.execute("DELETE FROM patientnote WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM patient WHERE PatNum = ?", (PAT,));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn chart_and_account_patient_information() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).switch_module(Module::Chart).unwrap();
    h.run_steps(6);
    // The office's saved Chart layout: medical rows first, then the patient's details.
    let g = main(&mut h).chart.as_ref().expect("chart open").pt_info.clone();
    let labels: Vec<&str> = g.rows.iter().map(|r| r.cells[0].text.as_str()).collect();
    assert_eq!(&labels[..6], &["Allergies", "Med Urgent", "Medical Summary", "Medications", "", "Problems"], "{labels:?}");
    assert_eq!(g.rows[1].cells[1].text, "Kit urgent");
    assert!(g.rows[1].cells[1].bold && g.rows[1].cells[1].color == Some(0xFF0000));
    assert_eq!(g.rows[4].cells[1].text, "Premedicate");
    assert_eq!(g.value("Billing Type"), Some("Standard"));
    assert_eq!(g.value("Date First Visit"), Some("2/3/2021"));
    assert_eq!(g.value("Referred From"), Some("??"));
    // A medical row: the medical window on its tab (closed again here; medical_test covers it).
    double_click(&mut h, "Allergies");
    assert_eq!(main(&mut h).medical.win.as_ref().map(|w| cd_core::medical::TABS[w.m.tab].0), Some("tabAllergies"), "{:?}", main(&mut h).info);
    main(&mut h).medical.win = None;
    h.run_steps(4);
    // A plain row: the patient edit window, and the grid filled again when it closes.
    double_click(&mut h, "Billing Type");
    assert!(main(&mut h).patient_add.edit.is_some(), "the patient edit window opened: {:?}", main(&mut h).info);
    Db::connect(&settings()).unwrap().execute("UPDATE patient SET MedUrgNote = 'Kit changed' WHERE PatNum = ?", (PAT,)).unwrap();
    main(&mut h).patient_add.edit = None;
    h.run_steps(4);
    let g = main(&mut h).chart.as_ref().unwrap().pt_info.clone();
    assert_eq!(g.rows[1].cells[1].text, "Kit changed");

    // Account: no fields saved for its category, so no grid.
    main(&mut h).switch_module(Module::Account).unwrap();
    h.run_steps(6);
    assert!(main(&mut h).account.as_ref().expect("account open").pat_info.is_none());
    Db::connect(&settings())
        .unwrap()
        .execute(
            "INSERT INTO displayfield (InternalName,ItemOrder,Description,ColumnWidth,Category) VALUES ('Billing Type',0,'Zzpikit Bill',9,10),('PatFields',1,'Zzpikit',9,10)",
            (),
        )
        .unwrap();
    main(&mut h).account = None;
    h.run_steps(6);
    let g = main(&mut h).account.as_ref().unwrap().pat_info.clone().expect("the grid shows");
    assert_eq!(g.value("Zzpikit Bill"), Some("Standard"));
    assert_eq!(g.value("CareCredit Pre-Approval Status"), Some(""));
    assert_eq!(g.value("Zzpikit Field"), Some("kit value"));
    assert_eq!(g.rows.iter().find(|r| r.cells[0].text == "Zzpikit Field").map(|r| r.tag.as_str()), Some(cd_core::pt_info::tag::PAT_FIELD));
    assert!(g.rows.iter().all(|r| r.cells[0].text != "Zzpikit"), "PatFields adds no row of its own");
    double_click(&mut h, "Zzpikit Field");
    // A field whose definition is gone opens FormPatFieldEdit on it.
    assert_eq!(main(&mut h).note_tools.pat_field.as_ref().map(|e| e.field.field_value.clone()).as_deref(), Some("kit value"), "{:?}", main(&mut h).info);
    main(&mut h).note_tools.pat_field = None;
    main(&mut h).info = None;
    h.state_mut().message = None;
    double_click(&mut h, "Zzpikit Bill");
    assert!(main(&mut h).patient_add.edit.is_some(), "the patient edit window opened from the Account grid");
    main(&mut h).patient_add.edit = None;
    h.run_steps(4);
}
