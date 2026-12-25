//! The daily reports with clinics on: the options window shows the clinic list with "All (Includes hidden)"; the
//! reports start with every clinic picked at headquarters, filter on the clinics picked, add the Clinic column and the
//! clinic subtitle. Clinics are turned on only for this test (with the Preferences lock) and put back on drop, with its
//! own clinics 9885/9886 (9886 hidden), patient 9895 and adjustments 9885-9887.
use super::shell::Main;
use super::{App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-reports-clinics");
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

struct Guard {
    clinics_pref: String,
    max_log: i64,
}

impl Guard {
    fn new() -> Guard {
        let mut db = cd_db::Db::connect(&settings()).unwrap();
        let clinics_pref = db.pref("EasyNoClinics").unwrap().unwrap_or_default();
        let max_log = db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let g = Guard { clinics_pref, max_log };
        g.clean(&mut db);
        for sql in [
            "INSERT INTO clinic (ClinicNum,Description,Abbr,IsHidden,ItemOrder) VALUES (9885,'Zzrct One','Zzrct1',0,98),(9886,'Zzrct Two','Zzrct2',1,99)",
            "CREATE TEMPORARY TABLE kp SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9895,Guarantor=9895,LName='Zzrctkit',FName='Ann',ClinicNum=9885",
            "INSERT INTO patient SELECT * FROM kp",
            "DROP TEMPORARY TABLE kp",
            "INSERT INTO adjustment (AdjNum,AdjDate,AdjAmt,PatNum,AdjType,ProvNum,AdjNote,ClinicNum,ProcDate,DateEntry) VALUES \
             (9885,'2026-12-21',11,9895,2,1,'Zzrct a',9885,'2026-12-21','2026-12-21'),(9886,'2026-12-21',22,9895,2,1,'Zzrct b',9886,'2026-12-21','2026-12-21'),\
             (9887,'2026-12-21',33,9895,2,1,'Zzrct c',0,'2026-12-21','2026-12-21')",
            "UPDATE preference SET ValueString='0' WHERE PrefName='EasyNoClinics'",
        ] {
            db.execute(sql, ()).unwrap();
        }
        g
    }

    fn clean(&self, db: &mut cd_db::Db) {
        for sql in [
            "DELETE FROM adjustment WHERE AdjNum IN (9885,9886,9887)",
            "DELETE FROM patientnote WHERE PatNum=9895",
            "DELETE FROM patient WHERE PatNum=9895",
            "DELETE FROM clinic WHERE ClinicNum IN (9885,9886)",
        ] {
            let _ = db.execute(sql, ());
        }
        let _ = db.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 AND (l.LogText='Adjustments report run.' OR l.LogText LIKE 'Production and Income report%' OR l.LogText LIKE 'Aging%')",
            (self.max_log,),
        );
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut db) = cd_db::Db::connect(&settings()) {
            self.clean(&mut db);
            let _ = db.execute("UPDATE preference SET ValueString=? WHERE PrefName='EasyNoClinics'", (self.clinics_pref.clone(),));
        }
    }
}

#[test]
fn daily_adjustments_with_clinics() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    cd_core::clinics::set_current_raw(0);
    // The window: the clinic list under the providers.
    main(&mut h).open_reports().unwrap();
    {
        let m = main(&mut h);
        let d = super::reports_daily::open("ODAdjustments", &mut m.session).unwrap().unwrap();
        m.reports.as_mut().unwrap().dialog = Some(d);
    }
    h.run_steps(4);
    assert!(h.query_by_label("All (Includes hidden)").is_some(), "the clinics' All box");
    assert!(h.query_by_label("Zzrct1").is_some(), "the visible clinic is listed");
    assert!(h.query_by_label("Zzrct2").is_none(), "the hidden clinic is not listed");
    main(&mut h).reports.as_mut().unwrap().dialog = None;
    h.run_steps(2);

    let s = &mut main(&mut h).session;
    let mut o = s.adj_sheet_open().unwrap();
    assert!(o.daily.clinics.enabled);
    assert!(o.daily.clinics.all, "headquarters starts with every clinic");
    assert_eq!(o.daily.clinics.items[0], "Unassigned");
    o.daily.from = "12/21/2026".into();
    o.daily.to = "12/21/2026".into();
    // All clinics, the hidden one included.
    let out = s.adj_sheet_run(&o).unwrap();
    assert!(out.subtitles.iter().any(|x| x == "All Clinics (includes hidden)"), "{:?}", out.subtitles);
    let t = &out.tables[0];
    assert_eq!(t.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>()[3], "Clinic");
    let mine: Vec<String> = t.rows.iter().filter(|r| r[1].starts_with("Zzrctkit")).map(|r| r[3].clone()).collect();
    assert_eq!(mine.len(), 3, "{:?}", t.rows);
    assert!(mine.contains(&"Zzrct2(hidden)".to_string()));
    // One clinic only.
    let row = o.daily.clinics.items.iter().position(|x| x == "Zzrct1").unwrap();
    o.daily.clinics.set_all(false);
    o.daily.clinics.toggle(row);
    let out = s.adj_sheet_run(&o).unwrap();
    assert!(out.subtitles.iter().any(|x| x == "Zzrct1"), "{:?}", out.subtitles);
    let mine: Vec<String> = out.tables[0].rows.iter().filter(|r| r[1].starts_with("Zzrctkit")).map(|r| r[3].clone()).collect();
    assert_eq!(mine, vec!["Zzrct1".to_string()]);
    // Nothing picked: 24.3's message.
    o.daily.clinics.set_all(false);
    assert_eq!(s.adj_sheet_run(&o).unwrap_err().0, "At least one clinic must be selected.");
}

#[test]
fn production_income_and_aging_with_clinics() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    cd_core::clinics::set_current_raw(0);
    use cd_core::report_daily::prod_inc::ProdIncMode;
    let s = &mut main(&mut h).session;
    // Daily with clinic info and the breakdown: one table per clinic, then the clinic totals.
    let mut o = s.prod_inc_open(ProdIncMode::Daily).unwrap();
    assert!(o.clinics.enabled && o.clinics.all);
    o.from = "12/21/2026".into();
    o.to = "12/21/2026".into();
    o.all_provs = true;
    o.clinic_info = true;
    o.clinic_breakdown = true;
    let out = s.prod_inc_run(&o).unwrap();
    assert!(out.subtitles.iter().any(|x| x == "All Clinics (includes hidden)"), "{:?}", out.subtitles);
    let titles: Vec<String> = out.tables.iter().map(|t| t.title.clone()).collect();
    assert!(titles.iter().any(|t| t.ends_with("Zzrct One")), "{titles:?}");
    assert!(titles.iter().any(|t| t.ends_with("Zzrct Two (hidden)")), "{titles:?}");
    assert!(titles.iter().any(|t| t == "Clinic Totals"), "{titles:?}");
    // One clinic: only its rows, with its name in the Clinic column.
    let row = o.clinics.items.iter().position(|x| x == "Zzrct1").unwrap();
    o.clinics.set_all(false);
    o.clinics.toggle(row);
    let out = s.prod_inc_run(&o).unwrap();
    let mine: Vec<String> = out.tables.iter().flat_map(|t| t.rows.iter()).filter(|r| r.len() > 4 && r[1].starts_with("Zzrctkit")).map(|r| r[4].clone()).collect();
    assert_eq!(mine, vec!["Zzrct One".to_string()]);
    // Nothing picked: the message.
    o.clinics.set_all(false);
    assert_eq!(s.prod_inc_run(&o).unwrap_err().0, "At least one clinic must be selected.");
    // Monthly with the breakdown: a table per clinic and the totals.
    let mut m = s.prod_inc_open(ProdIncMode::Monthly).unwrap();
    m.from = "12/01/2026".into();
    m.to = "12/31/2026".into();
    m.all_provs = true;
    m.clinic_breakdown = true;
    let out = s.prod_inc_run(&m).unwrap();
    let titles: Vec<String> = out.tables.iter().map(|t| t.title.clone()).collect();
    assert!(titles.iter().any(|t| t.ends_with("Zzrct One")) && titles.iter().any(|t| t == "Totals"), "{titles:?}");
    // Aging of A/R: "Unassigned" first, All at headquarters; one clinic gives its subtitle.
    let mut a = s.rpt_aging_defaults().unwrap();
    assert!(a.clinics.enabled && a.clinics.all);
    assert_eq!(a.clinics.items[0], "Unassigned");
    let row = a.clinics.items.iter().position(|x| x == "Zzrct1").unwrap();
    a.clinics.all = false;
    a.clinics.sel = vec![row];
    let out = s.rpt_aging(&a).unwrap();
    assert!(out.subtitles.iter().any(|x| x == "Zzrct1"), "{:?}", out.subtitles);
    a.clinics.sel.clear();
    assert_eq!(s.rpt_aging(&a).unwrap_err().0, "At least one clinic must be selected.");
}
