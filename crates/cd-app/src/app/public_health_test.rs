//! Reports > Public Health (Raw Population Data in the query window, FQHC Dental Sealant Measure) and Manage's
//! Import Ins Plans (shown only with public health on): the files window, the preview, Save's question and the
//! summary. The import here skips its one unknown member (creating patients unchecked), so it writes no rows; the
//! log rows, the Ins834 settings and EasyHidePublicHealth are put back after.
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-public-health");
    app.connect(settings());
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
fn click(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no {label}")).click_accesskit();
    h.run_steps(4);
}
fn open(h: &mut Ui, name: &str) {
    let m = main(h);
    let d = super::reports_raw::open(name, &mut m.session).unwrap_or_else(|| panic!("{name} has a window")).unwrap_or_else(|e| panic!("{name}: {e}"));
    m.reports.as_mut().unwrap().dialog = Some(d);
    h.run_steps(4);
}
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
}
fn has_label(h: &Ui, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

const PREFS: [&str; 5] = ["EasyHidePublicHealth", "Ins834ImportPath", "Ins834IsPatientCreate", "Ins834IsEmployerCreate", "Ins834DropExistingPatPlans"];

/// Puts the preferences back and removes this test's log rows.
struct Guard {
    prefs: Vec<(String, String)>,
    log_max: i64,
    dir: std::path::PathBuf,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| (p.to_string(), d.pref(p).unwrap().unwrap_or_default())).collect();
        let log_max = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let dir = std::env::temp_dir().join("cd-test-ph-834");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let isa = "ISA*00*          *00*          *ZZ*SENDER         *ZZ*RECEIVER       *261201*1200*^*00501*000000001*0*P*:~";
        let body = "GS*BE*S*R*20261201*1200*1*X*005010X220A1~ST*834*0001~BGN*00*R1~N1*P5*SPONSOR~N1*IN*Zzphkit Payer*FI*77-1~INS*Y*18*021*28*A*E~REF*0F*KIT1~NM1*IL*1*Zzphkit*Test~DMG*D8*20100101*F~HD*021**DEN~DTP*348*D8*20261201~SE*10*0001~GE*1*1~IEA*1*1~";
        std::fs::write(dir.join("kit834.txt"), format!("{isa}{body}")).unwrap();
        std::fs::write(dir.join("readme.txt"), "not an 834").unwrap();
        Guard { prefs, log_max, dir }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        for (k, v) in &self.prefs {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.clone(), k.clone()));
        }
        let _ = d.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.UserNum=1 AND (l.PermType IN (19,83) \
            OR (l.PermType=22 AND l.LogText IN ('PH Raw population','FQHC Dental Sealant Measure report run.')))",
            (self.log_max,),
        );
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn public_health_reports_and_import() {
    // Flips EasyHidePublicHealth and the Ins834 settings: take turns with the Preferences tests.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    let logged = |text: &str| one(&format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=22 AND LogText='{text}'", g.log_max));
    main(&mut h).open_reports().unwrap();

    // Raw Population Data: OK needs an adjustment type; with one, the patients open in the query window.
    open(&mut h, "ODRawPopulationData");
    assert!(has_label(&h, "Adjustment types for broken appointments"));
    click(&mut h, "OK");
    assert!(has_label(&h, "At least one adjustment type must be selected."));
    h.query_all_by_label("BROKEN Appt - No Show").next().expect("the broken appointment type").click_accesskit();
    h.run_steps(4);
    click(&mut h, "OK");
    assert!(has_label(&h, "The result is open in the User Query window."), "the query window opens");
    assert!(h.query_all_by_label("User Query").next().is_some());
    let q = one(&format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=19 AND LogText=''", g.log_max));
    assert_eq!(q, "1", "the query window's fill is logged with its blank text box, as in 24.3");
    click(&mut h, "Close");
    assert!(main(&mut h).reports.as_ref().unwrap().dialog.is_none(), "closing the query window closes Raw Population Data");
    assert_eq!(logged("PH Raw population"), "1");

    // FQHC Dental Sealant Measure: this year, OK makes the report and closes the window (no UserQuery check).
    open(&mut h, "ODDentalSealantMeasure");
    assert!(h.query_all_by_label("UDS Report for FQHC Dental Sealant Measure").next().is_some());
    click(&mut h, "OK");
    {
        let st = main(&mut h).reports.as_mut().unwrap();
        let out = st.output.take().unwrap_or_else(|| panic!("the sealant report: {:?}", st.notice));
        assert_eq!(out.title, "Dental Sealant Measure");
        assert_eq!(out.subtitles, vec![chrono::Datelike::year(&chrono::Local::now().date_naive()).to_string()]);
        assert_eq!(out.tables.last().unwrap().title, "Totals");
    }
    h.run_steps(3);
    assert_eq!(logged("FQHC Dental Sealant Measure report run."), "1");
    main(&mut h).reports = None;
    h.run_steps(3);

    // Manage: Import Ins Plans shows only with public health on.
    main(&mut h).switch_module(Module::Manage).unwrap();
    h.run_steps(4);
    let hidden = one("SELECT ValueString FROM preference WHERE PrefName='EasyHidePublicHealth'") == "1";
    if hidden {
        assert!(h.query_all_by_role_and_label(Role::Button, "Import Ins Plans").next().is_none(), "hidden with public health off");
        main(&mut h).session.db.execute("UPDATE preference SET ValueString='0' WHERE PrefName='EasyHidePublicHealth'", ()).unwrap();
        h.run_steps(3);
    }
    click(&mut h, "Import Ins Plans");
    assert!(main(&mut h).ins834.is_some(), "the import window opens");
    main(&mut h).ins834.as_mut().unwrap().path = g.dir.display().to_string();
    click(&mut h, "Refresh");
    {
        let st = main(&mut h).ins834.as_ref().unwrap();
        let rows: Vec<(String, String, String)> = st.list.rows.iter().map(|r| (r.name.clone(), r.pat_count.clone(), r.error.clone())).collect();
        assert!(rows.contains(&("kit834.txt".into(), "1".into(), String::new())), "{rows:?}");
        assert!(rows.contains(&("readme.txt".into(), String::new(), "Is not in X12 format.".into())), "{rows:?}");
        assert_eq!(st.list.rows[st.list.selected.unwrap()].name, "kit834.txt", "the oldest 834 is the one imported");
    }
    click(&mut h, "Save");
    assert_eq!(one("SELECT ValueString FROM preference WHERE PrefName='Ins834ImportPath'"), g.dir.display().to_string(), "Save keeps the folder");
    {
        let p = main(&mut h).ins834.as_mut().unwrap().preview.as_mut().expect("the preview opens");
        assert_eq!(p.rows.len(), 1);
        assert_eq!(p.rows[0].cells[..4], ["Zzphkit, Test".to_string(), "1/1/2010".into(), String::new(), String::new()]);
        assert_eq!(p.rows[0].cells[6..], ["Self".to_string(), "KIT1".into(), String::new(), "Zzphkit Payer".into()]);
        p.create_patients = false;
        p.drop_existing = false;
    }
    h.run_steps(2);
    click(&mut h, "Save");
    assert!(has_label(&h, "Importing insurance plans is a database intensive operation"), "Save asks first");
    click(&mut h, "OK");
    {
        let st = main(&mut h).ins834.as_ref().unwrap();
        let (_, text) = st.done.as_ref().unwrap_or_else(|| panic!("the summary: {:?}", st.notice));
        assert_eq!(text, "Done.\r\nNumber of patients skipped: 1");
    }
    assert_eq!(one("SELECT ValueString FROM preference WHERE PrefName='Ins834IsPatientCreate'"), "0", "the check boxes are saved");
    assert_eq!(one("SELECT COUNT(*) FROM patient WHERE LName='Zzphkit'"), "0", "a skipped member adds nothing");
    assert!(g.dir.join("kit834.txt").exists(), "nothing imported: the file stays where it is");
    click(&mut h, "OK");
    assert!(main(&mut h).ins834.is_none(), "the summary's OK closes the window");
}
