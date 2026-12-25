//! The medical window on cdtest, from the Chart's patient information rows, for a test patient of our own (9965):
//! Add Medication through the picker and the medication window, Add Problem through the picker, a problem edited,
//! Add Allergy, the Medical Info tab saved (with 24.3's smoking status and "current meds documented" event), and a
//! medication removed after its question. Everything the test adds is removed afterwards, also when it fails part way.
use super::super::shell::{Main, Module};
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9965;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-medical");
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
    h.run_steps(2);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn double_click(h: &mut Ui, label: &str) {
    h.run_steps(20);
    // The window's grid draws after the chart's grid behind it, so its cell is the last match.
    let at = h.get_all_by_label(label).last().unwrap_or_else(|| panic!("no {label}")).rect().center();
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
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, (PAT,)).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

/// Removes everything the test adds (by the test's patient number).
struct Guard;
impl Guard {
    fn new() -> Guard {
        let g = Guard;
        g.clean();
        Db::connect(&settings())
            .unwrap()
            .execute(
                "INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType,Premed,MedUrgNote,SmokingSnoMed) VALUES (?,'Zzmedkit','Kit','1985-04-05',0,?,1,40,0,'Kit urgent','')",
                (PAT, PAT),
            )
            .unwrap();
        g
    }
    fn clean(&self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        for t in ["medicationpat", "disease", "allergy", "ehrmeasureevent", "patientnote"] {
            let _ = d.execute(&format!("DELETE FROM {t} WHERE PatNum = ?"), (PAT,));
        }
        let _ = d.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM patient WHERE PatNum = ?", (PAT,));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn medical_window_from_the_chart() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).switch_module(Module::Chart).unwrap();
    h.run_steps(6);
    double_click(&mut h, "Medications");
    {
        let w = main(&mut h).medical.win.as_ref().expect("the medical window opened");
        assert_eq!(cd_core::medical::TABS[w.m.tab].0, "tabMedications");
        assert!(w.m.docs_yes, "Yes is checked as 24.3's designer has it");
    }
    assert_eq!(one("SELECT LogText FROM securitylog WHERE PatNum = ? AND PermType = 70"), "Patient medical information viewed");
    // The patient had no note row: opening made one.
    assert_eq!(one("SELECT COUNT(*) FROM patientnote WHERE PatNum = ?"), "1");

    // Add Medication: the picker (Aspirin), then the medication window.
    press(&mut h, "Add Medication");
    let i = main(&mut h).medical.med_pick.as_ref().expect("the picker").grid.rows.iter().position(|r| r.cells[0].text == "Aspirin").expect("Aspirin listed");
    main(&mut h).medical.med_pick.as_mut().unwrap().sel = Some(i);
    press(&mut h, "OK");
    {
        let e = main(&mut h).medical.medpat.as_mut().expect("the medication window");
        assert_eq!(e.med_name, "Aspirin");
        assert_eq!(e.pat_note_label, "Notes for this Patient");
        e.pat_note = "one a day".into();
        e.date_start = "13/45/2026".into();
    }
    press(&mut h, "Save");
    assert_eq!(main(&mut h).medical.notice.as_deref(), Some("Please fix data entry errors first."));
    main(&mut h).medical.notice = None;
    main(&mut h).medical.medpat.as_mut().unwrap().date_start = "12/1/2026".into();
    press(&mut h, "Save");
    assert!(main(&mut h).medical.medpat.is_none(), "{:?}", main(&mut h).medical.notice);
    assert_eq!(one("SELECT MedicationNum,PatNote,DATE_FORMAT(DateStart,'%Y-%m-%d') FROM medicationpat WHERE PatNum = ?"), "2|one a day|2026-12-01");
    assert_eq!(one("SELECT LogText FROM securitylog WHERE PatNum = ? AND PermType = 72 ORDER BY SecurityLogNum DESC"), "Aspirin added");
    let g = main(&mut h).medical.win.as_ref().unwrap().m.meds_grid.clone();
    assert_eq!(g.rows[0].cells[0].text, "Aspirin");
    assert_eq!(g.rows[0].cells[3].text, "Active");

    // Add Problem: Diabetes from the picker, then edited.
    press(&mut h, "Problems");
    press(&mut h, "Add Problem");
    let i = main(&mut h).medical.dis_pick.as_ref().expect("the problem picker").p.grid.rows.iter().position(|r| r.cells[3].text == "Diabetes").expect("Diabetes listed");
    main(&mut h).medical.dis_pick.as_mut().unwrap().sel = vec![i];
    press(&mut h, "OK");
    assert_eq!(one("SELECT DiseaseDefNum,ProbStatus,SnomedProblemType FROM disease WHERE PatNum = ?"), "5|0|");
    assert_eq!(one("SELECT LogText FROM securitylog WHERE PatNum = ? AND PermType = 71 ORDER BY SecurityLogNum DESC"), "Diabetes added");
    double_click(&mut h, "Diabetes");
    {
        let e = main(&mut h).medical.disease.as_mut().expect("the problem window");
        e.status = 1;
        e.note = "controlled".into();
    }
    press(&mut h, "Save");
    // Saving writes the Problem type's SNOMED code, as 24.3's SetDiseaseFields does.
    assert_eq!(one("SELECT ProbStatus,PatNote,SnomedProblemType FROM disease WHERE PatNum = ?"), "1|controlled|55607006");

    // Add Allergy.
    press(&mut h, "Allergies");
    press(&mut h, "Add Allergy");
    {
        let e = main(&mut h).medical.allergy.as_mut().expect("the allergy window");
        assert!(e.active);
        e.def_index = e.defs.iter().position(|d| d.description == "Penicillin").unwrap();
        e.reaction = "hives".into();
        e.date = "3/4/2025".into();
    }
    press(&mut h, "Save");
    assert_eq!(one("SELECT AllergyDefNum,Reaction,StatusIsActive,DATE_FORMAT(DateAdverseReaction,'%Y-%m-%d') FROM allergy WHERE PatNum = ?"), "1|hives|1|2025-03-04");
    assert_eq!(main(&mut h).medical.win.as_ref().unwrap().m.allergies_grid.rows[0].cells[1].text, "hives 3/4/2025");

    // Vital Signs: Add opens the vital sign window (with 24.3's LOINC notice, cdtest having no LOINC codes); cancelled
    // here, health_test saves one.
    press(&mut h, "Vital Signs");
    press(&mut h, "Add Vital Sign");
    assert!(main(&mut h).medical.notice.as_deref().is_some_and(|m| m.starts_with("The LOINC table")));
    main(&mut h).medical.notice = None;
    assert!(main(&mut h).medical.vital.is_some());
    main(&mut h).medical.vital = None;

    // Medical Info, then Save.
    press(&mut h, "Medical Info");
    {
        let w = main(&mut h).medical.win.as_mut().unwrap();
        w.m.premed = true;
        w.m.med_urg_note = "Kit urgent 2".into();
        w.m.medical = "line one\nline two".into();
    }
    press(&mut h, "Save");
    assert!(main(&mut h).medical.win.is_none());
    assert_eq!(one("SELECT Premed,MedUrgNote,SmokingSnoMed FROM patient WHERE PatNum = ?"), "1|Kit urgent 2|2");
    assert_eq!(one("SELECT Medical,Service,Treatment FROM patientnote WHERE PatNum = ?"), "line one\r\nline two||");
    assert_eq!(one("SELECT EventType,CodeValueEvent FROM ehrmeasureevent WHERE PatNum = ?"), "10|428191000124101");
    h.run_steps(6);
    assert_eq!(main(&mut h).chart.as_ref().unwrap().pt_info.value("Med Urgent"), Some("Kit urgent 2"), "the chart filled again");

    // Remove the medication, after its question.
    double_click(&mut h, "Medications");
    double_click(&mut h, "Aspirin");
    assert!(main(&mut h).medical.medpat.is_some());
    press(&mut h, "Remove");
    assert_eq!(main(&mut h).medical.ask, Some(super::Ask::RemoveMed));
    press(&mut h, "OK");
    assert_eq!(one("SELECT COUNT(*) FROM medicationpat WHERE PatNum = ?"), "0");
    assert_eq!(one("SELECT LogText FROM securitylog WHERE PatNum = ? AND PermType = 72 ORDER BY SecurityLogNum DESC"), "Aspirin deleted");
    press(&mut h, "Cancel");
    assert!(main(&mut h).medical.win.is_none());
}
