//! The Select Patient window searches as FrmPatientSelect does: the boxes searched while typing, the phone formatted,
//! the check boxes searching at once, Search and Get All, Enter searching or picking, the refresh box saved for this
//! computer, and "Please select a patient first." with nothing found. Runs on cdtest with fixture patients 9284-9287
//! (removed afterwards, also when the test fails part way); this computer's search mode is put back.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}

/// Removes the fixtures and puts this computer's search mode back, even if the test fails.
struct Restore {
    mode: Option<i64>,
}
impl Drop for Restore {
    fn drop(&mut self) {
        let mut db = Db::connect(&settings()).unwrap();
        let _ = db.execute("DELETE FROM patient WHERE PatNum BETWEEN 9284 AND 9287 AND LName = 'Zzpskit'", ());
        if let Some(m) = self.mode {
            let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
            let _ = db.execute("UPDATE computerpref SET PatSelectSearchMode = ? WHERE ComputerName = ?", (m, computer));
        }
    }
}

fn typed(h: &mut Ui, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    h.run_steps(4);
}
fn found(h: &mut Ui) -> Vec<i64> {
    main(h).find.as_ref().unwrap().found.iter().map(|p| p.pat_num).collect()
}
fn label(h: &mut Ui) -> String {
    main(h).find.as_ref().unwrap().label.clone()
}
fn clear_boxes(h: &mut Ui) {
    let f = main(h).find.as_mut().unwrap();
    for t in [&mut f.l_name, &mut f.f_name, &mut f.phone, &mut f.pat_num] {
        t.clear();
    }
}

#[test]
fn patient_select_searches() {
    let mut db = Db::connect(&settings()).unwrap();
    let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
    let mode = db.rows("SELECT PatSelectSearchMode FROM computerpref WHERE ComputerName = ?", (computer.clone(),)).unwrap().first().map(|r| r[0].as_i64());
    db.execute("DELETE FROM patient WHERE PatNum BETWEEN 9284 AND 9287 AND LName = 'Zzpskit'", ()).unwrap();
    db.execute(
        "INSERT INTO patient (PatNum,LName,FName,PatStatus,Guarantor,HmPhone,WkPhone,WirelessPhone,Address,City,State,SSN,ChartNumber,Birthdate,Email,PriProv) VALUES \
         (9284,'Zzpskit','Ann',0,9284,'(503)555-0177','','','','','','','','1985-07-04','',1), \
         (9285,'Zzpskit','Ben',0,9284,'','','','','','','','','0001-01-01','',1), \
         (9286,'Zzpskit','Cal',2,9286,'','','','','','','','','0001-01-01','',1), \
         (9287,'Zzpskit','Dee',3,9287,'','','','','','','','','0001-01-01','',1)",
        (),
    )
    .unwrap();
    let _restore = Restore { mode };
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-patsel-search");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    main(&mut h).patient = None;
    h.get_by_role_and_label(Role::Button, "Select Patient").click();
    h.run_steps(4);
    // Make sure the refresh box starts checked, as this database's settings have it by default.
    if !main(&mut h).find.as_ref().unwrap().refresh {
        h.get_by_label("Refresh while typing").click();
        h.run_steps(3);
    }
    // Typing searches once the pause has passed: last name prefix, inactive and archived left out.
    typed(&mut h, "Last Name", "zzpsk");
    assert_eq!(found(&mut h), vec![9284, 9285]);
    assert!(label(&mut h).ends_with("Records Displayed Out of Many"), "{}", label(&mut h));
    assert_eq!(label(&mut h), "2 Records Displayed Out of Many");
    // The check boxes search at once.
    h.get_by_label("Show Inactive Patients").click();
    h.run_steps(3);
    assert_eq!(found(&mut h), vec![9284, 9285, 9286]);
    h.get_by_label("Show Archived/Deceased/Hidden Clinics").click();
    h.run_steps(3);
    assert_eq!(found(&mut h), vec![9284, 9285, 9286, 9287]);
    assert!(h.query_by_label("Show Merged Patients").is_some(), "offered with archived patients shown");
    h.get_by_label("Guarantors Only").click();
    h.run_steps(3);
    assert_eq!(found(&mut h), vec![9284, 9286, 9287]);
    h.get_by_label("Guarantors Only").click();
    h.run_steps(3);
    // The phone box formats as it is typed; first name narrows; an exact match comes first.
    typed(&mut h, "Phone (any)", "5035550177");
    assert_eq!(main(&mut h).find.as_ref().unwrap().phone, "(503)555-0177");
    assert_eq!(found(&mut h), vec![9284]);
    // Get All: no page limit, no "Out of Many".
    main(&mut h).find.as_mut().unwrap().phone.clear();
    h.get_by_role_and_label(Role::Button, "Get All").click();
    h.run_steps(3);
    assert_eq!(found(&mut h), vec![9284, 9285, 9286, 9287]);
    assert_eq!(label(&mut h), "4 Records Displayed");
    // With the refresh box off (saved for this computer), typing does not search; Enter searches, then picks.
    h.get_by_label("Refresh while typing").click();
    h.run_steps(3);
    let saved = db.rows("SELECT PatSelectSearchMode FROM computerpref WHERE ComputerName = ?", (computer.clone(),)).unwrap().first().map(|r| r[0].as_i64());
    if mode.is_some() {
        assert_eq!(saved, Some(1), "UseSearchButton");
    }
    typed(&mut h, "First Name", "Be");
    assert_eq!(found(&mut h), vec![9284, 9285, 9286, 9287], "not searched while typing");
    h.key_press(eframe::egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(found(&mut h), vec![9285], "Enter searched");
    h.key_press(eframe::egui::Key::Enter);
    h.run_steps(4);
    assert!(main(&mut h).find.is_none(), "Enter picked the patient");
    assert_eq!(main(&mut h).patient.as_ref().map(|p| p.pat_num), Some(9285));
    // Nothing found: OK says to select a patient first. A patient number that is not a number finds nothing.
    h.get_by_role_and_label(Role::Button, "Select Patient").click();
    h.run_steps(4);
    clear_boxes(&mut h);
    typed(&mut h, "Patient Number", "abc");
    // The patient select window's Search: the appointment panel has a (greyed) Search button too, drawn under the window.
    h.get_all_by_role_and_label(Role::Button, "Search").last().expect("the Search button").click();
    h.run_steps(3);
    assert_eq!(found(&mut h), Vec::<i64>::new());
    assert_eq!(label(&mut h), "0 Records Displayed Out of Many");
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(3);
    assert_eq!(h.state().message.as_ref().map(|m| m.0.as_str()), Some("Please select a patient first."));
}
