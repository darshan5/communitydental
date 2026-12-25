//! The patient edit window's public health tab (shown while the test turns EasyHidePublicHealth off) and the medical
//! window's vital sign window, on cdtest with test patients of our own (9968 and 9969, one family) and CDC race codes
//! of our own. Races picked in the race window with its checks, the SOGI combos, the responsible party, Save; then a
//! vital sign added (the LOINC notice, the None codes) and deleted after its question. Everything the test adds is
//! removed afterwards, also when it fails part way, and the preference is put back.
use super::shell::Main;
use super::{App, Screen};
use cd_core::patient_add::health;
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9968;
const SPOUSE: i64 = 9969;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-health");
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
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, ()).unwrap().iter().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).collect::<Vec<_>>().join(";")
}

/// Removes everything the test adds and puts the preference back.
struct Guard {
    hide_ph: String,
    log_max: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let hide_ph = d.pref("EasyHidePublicHealth").unwrap().unwrap_or_default();
        let log_max = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_str().parse().unwrap();
        let g = Guard { hide_ph, log_max };
        g.clean();
        for (n, f) in [(PAT, "Ann"), (SPOUSE, "Bob")] {
            d.execute(
                "INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType,Gender,Position) VALUES (?,'Zzhealthkit',?,'1980-02-03',0,?,1,40,1,1)",
                (n, f, PAT),
            )
            .unwrap();
        }
        d.execute(
            "INSERT INTO cdcrec (CdcrecNum,CdcrecCode,HeirarchicalCode,Description) VALUES (9878,'2106-3','R5','WHITE'),(9879,'2028-9','R2','ASIAN'),(9880,'2135-2','E1','HISPANIC OR LATINO'),(9881,'2186-5','E2','NOT HISPANIC OR LATINO')",
            (),
        )
        .unwrap();
        d.execute("UPDATE preference SET ValueString='0' WHERE PrefName='EasyHidePublicHealth'", ()).unwrap();
        g
    }
    fn clean(&self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        for t in ["patientrace", "ehrpatient", "vitalsign", "patientnote", "commoptout"] {
            let _ = d.execute(&format!("DELETE FROM {t} WHERE PatNum IN ({PAT},{SPOUSE})"), ());
        }
        let _ = d.execute("DELETE FROM cdcrec WHERE CdcrecNum BETWEEN 9878 AND 9881", ());
        let _ = d.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN ({PAT},{SPOUSE})"), ());
        // The test's own log-on, from this machine after the test began.
        let _ = d.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > ? AND l.PermType = 83 AND l.LogText = 'User: Admin has logged on.' AND l.CompName = ?",
            (self.log_max, std::env::var("COMPUTERNAME").unwrap_or_default()),
        );
        let _ = d.execute(&format!("DELETE FROM patient WHERE PatNum IN ({PAT},{SPOUSE}) AND LName='Zzhealthkit'"), ());
        let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='EasyHidePublicHealth'", (self.hide_ph.clone(),));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn public_health_tab_and_vital_signs() {
    // Changes a preference: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).patient_edit_existing(PAT, false).unwrap();
    h.run_steps(6);
    assert!(h.query_by_label("Sexual Orientation").is_some(), "the public health tab shows");
    assert!(h.query_by_label("Responsible Party").is_some());

    // The race window: its checks, then White and Not Hispanic picked and saved into the edit window.
    {
        let m = main(&mut h);
        let e = m.patient_add.edit.as_ref().unwrap().clone();
        let mut w = m.session.race_window_open(&e.races).unwrap();
        assert!(!w.need_codes);
        assert_eq!(w.race_all.last().unwrap().cdcrec_code, health::DECLINE_RACE);
        let tree = health::race_tree(&w.race_all);
        assert_eq!(tree.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), vec!["2028-9 ASIAN", "2106-3 WHITE", "DECLINED TO SPECIFY"]);
        let white = w.race_all.iter().position(|c| c.cdcrec_code == "2106-3");
        let declined = w.race_all.iter().position(|c| c.cdcrec_code == health::DECLINE_RACE);
        let not_hisp = w.eth_all.iter().position(|c| c.cdcrec_code == "2186-5");
        let hisp = w.eth_all.iter().position(|c| c.cdcrec_code == "2135-2");
        health::race_window_add(&mut w, white, not_hisp);
        health::race_window_add(&mut w, declined, hisp);
        assert_eq!(health::race_window_save(&w).unwrap_err().0, "Cannot select 'DECLINED TO SPECIFY' and any other race.");
        health::race_window_remove(&mut w, &[1], &[]);
        assert_eq!(health::race_window_save(&w).unwrap_err().0, "Cannot select 'NOT HISPANIC OR LATINO' and a Hispanic or Latino ethnicity.");
        health::race_window_remove(&mut w, &[], &[1]);
        let races = health::race_window_save(&w).unwrap();
        let e = m.patient_add.edit.as_mut().unwrap();
        m.session.patient_edit_set_races(e, races);
        assert_eq!(health::race_description(&e.races), "WHITE");
        assert_eq!(health::ethnicity_description(&e.races), "NOT HISPANIC OR LATINO");
        e.sex_orientation = Some(health::SEX_ORIENTATION_OTHER);
        e.sex_orientation_note = "Kit note".into();
        e.gender_identity = Some(1);
        m.session.patient_edit_pick_resp_party(e, SPOUSE).unwrap();
        assert_eq!(e.resp_party_name, "Zzhealthkit, Bob");
    }
    h.run_steps(4);
    press(&mut h, "Save");
    h.run_steps(6);
    assert!(main(&mut h).patient_add.edit.is_none(), "saved: {:?}", main(&mut h).patient_add.edit_msg);
    assert_eq!(one(&format!("SELECT Race,CdcrecCode FROM patientrace WHERE PatNum={PAT} ORDER BY CdcrecCode")), "-1|2106-3;-1|2186-5");
    assert_eq!(one(&format!("SELECT SexualOrientation,SexualOrientationNote,GenderIdentity FROM ehrpatient WHERE PatNum={PAT}")), "OTH|Kit note|446141000124107");
    assert_eq!(one(&format!("SELECT ResponsParty FROM patient WHERE PatNum={PAT}")), SPOUSE.to_string());

    // The vital sign window from the medical window: cdtest has no LOINC codes, so the notice shows and None is saved.
    main(&mut h).medical_open(PAT, "tabVitalSigns");
    h.run_steps(6);
    press(&mut h, "Add Vital Sign");
    h.run_steps(4);
    assert!(main(&mut h).medical.notice.as_deref().unwrap_or("").starts_with("The LOINC table does not contain"));
    press(&mut h, "OK");
    {
        let e = main(&mut h).medical.vital.as_mut().expect("the vital sign window");
        e.height = "64".into();
        e.weight = "150".into();
        e.bp_sys = "118".into();
        e.bp_dia = "76".into();
        e.pulse = "70".into();
    }
    {
        let m = main(&mut h);
        let e = m.medical.vital.as_mut().unwrap();
        m.session.vital_calc(e);
        assert_eq!(e.bmi_text, "25.7");
        assert_eq!(e.weight_label, "Overweight");
    }
    h.run_steps(2);
    press(&mut h, "Save");
    h.run_steps(4);
    assert!(main(&mut h).medical.vital.is_none(), "{:?}", main(&mut h).medical.notice);
    assert_eq!(one(&format!("SELECT Height,Weight,BpSystolic,BpDiastolic,Pulse,BMIPercentile,HeightExamCode,WeightCode FROM vitalsign WHERE PatNum={PAT}")), "64|150|118|76|70|-1||");
    // Opened again and deleted after "Delete?".
    let num: i64 = one(&format!("SELECT VitalsignNum FROM vitalsign WHERE PatNum={PAT}")).parse().unwrap();
    {
        let m = main(&mut h);
        let e = m.session.vital_open(num).unwrap().unwrap();
        m.medical.vital = Some(e);
        m.medical.notice = None;
    }
    h.run_steps(4);
    press(&mut h, "Delete");
    assert!(h.query_by_label("Delete?").is_some());
    press(&mut h, "OK");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM vitalsign WHERE PatNum={PAT}")), "0");
}
