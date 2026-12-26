//! 24.3's PrefC.HasClinicsEnabled needs the clinics setting on *and* a clinic that isn't hidden: with the setting on and
//! only a hidden clinic, everything behaves as clinics off (no clinic list in report options, no "All Clinics" subtitle,
//! no Clinic column), while the main window's Clinics menu items, which 24.3 shows by the setting alone, still show.
//! The setting is changed only for this test (with the Preferences lock) and put back on drop, with its own hidden
//! clinic 9888 and adjustment 9888 on patient 17.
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
    app.folder = std::env::temp_dir().join("cd-test-clinics-zero");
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
            "INSERT INTO clinic (ClinicNum,Description,Abbr,IsHidden,ItemOrder) VALUES (9888,'Zzcz Hidden','Zzcz',1,99)",
            "INSERT INTO adjustment (AdjNum,AdjDate,AdjAmt,PatNum,AdjType,ProvNum,AdjNote,ClinicNum,ProcDate,DateEntry) VALUES \
             (9888,'2026-12-21',44,17,2,1,'Zzcz a',9888,'2026-12-21','2026-12-21')",
            "UPDATE preference SET ValueString='0' WHERE PrefName='EasyNoClinics'",
        ] {
            db.execute(sql, ()).unwrap();
        }
        g
    }

    fn clean(&self, db: &mut cd_db::Db) {
        for sql in ["DELETE FROM adjustment WHERE AdjNum=9888", "DELETE FROM clinic WHERE ClinicNum=9888"] {
            let _ = db.execute(sql, ());
        }
        let _ = db.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 AND l.LogText='Adjustments report run.'",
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
fn clinics_setting_on_without_a_visible_clinic_is_clinics_off() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    {
        let db = &mut main(&mut h).session.db;
        let visible = db.rows("SELECT COUNT(*) FROM clinic WHERE IsHidden=0", ()).unwrap()[0][0].as_i64();
        assert_eq!(visible, 0, "this test needs no visible clinics in cdtest");
        assert!(cd_core::clinics::setting_on(db).unwrap(), "the setting is on");
        assert!(!cd_core::clinics::enabled(db).unwrap(), "but clinics count as off without a visible clinic");
        assert!(!cd_core::clinics_more::on(db).unwrap());
    }
    // Report options: no clinic list.
    main(&mut h).open_reports().unwrap();
    {
        let m = main(&mut h);
        let d = super::reports_daily::open("ODAdjustments", &mut m.session).unwrap().unwrap();
        m.reports.as_mut().unwrap().dialog = Some(d);
    }
    h.run_steps(4);
    assert!(h.query_by_label("All (Includes hidden)").is_none(), "no clinic list");
    main(&mut h).reports.as_mut().unwrap().dialog = None;
    h.run_steps(2);
    // The report: no clinic subtitle or column, and no Unassigned split.
    let s = &mut main(&mut h).session;
    let mut o = s.adj_sheet_open().unwrap();
    assert!(!o.daily.clinics.enabled);
    o.daily.from = "12/21/2026".into();
    o.daily.to = "12/21/2026".into();
    let out = s.adj_sheet_run(&o).unwrap();
    assert!(!out.subtitles.iter().any(|x| x.contains("Clinic") || x == "Unassigned"), "{:?}", out.subtitles);
    assert!(!out.tables.iter().any(|t| t.columns.iter().any(|c| c.heading == "Clinic")), "no Clinic column");
    assert!(out.tables.iter().any(|t| t.rows.iter().any(|r| r.iter().any(|c| c.contains("44.00")))), "the adjustment is in the report");
}
