//! Clinics: Show Features turns them on (with its password and question), Setup > Clinics adds a clinic and closes
//! (the window's grid shown), the main window's Clinics menu switches the clinic. Everything is put back afterwards,
//! also when the test fails. Takes turns with the Preferences tests, which compare the whole preference table.
use crate::app::shell::Main;
use crate::app::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-clinics");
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
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(6);
}
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

const PREFS: [&str; 3] = ["EasyNoClinics", "ClinicListIsAlphabetical", "ShowFeatureSuperfamilies"];

struct Guard {
    prefs: Vec<(String, String)>,
    max: [i64; 8],
    track: String,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| (p.to_string(), d.pref(p).unwrap().unwrap_or_default())).collect();
        let m = |d: &mut Db, t: &str, k: &str| d.rows(&format!("SELECT IFNULL(MAX({k}),0) FROM {t}"), ()).unwrap()[0][0].as_i64();
        let max = [
            m(&mut d, "clinic", "ClinicNum"),
            m(&mut d, "clinicpref", "ClinicPrefNum"),
            m(&mut d, "programproperty", "ProgramPropertyNum"),
            m(&mut d, "deflink", "DefLinkNum"),
            m(&mut d, "alertitem", "AlertItemNum"),
            m(&mut d, "securitylog", "SecurityLogNum"),
            m(&mut d, "userodpref", "UserOdPrefNum"),
            m(&mut d, "signalod", "SignalNum"),
        ];
        let track = d.pref("ClinicTrackLast").unwrap().unwrap_or_default();
        Guard { prefs, max, track }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        let [c, cp, pp, dl, ai, sl, up, sg] = self.max;
        for sql in [
            format!("DELETE FROM programproperty WHERE ProgramPropertyNum>{pp} AND ClinicNum>{c}"),
            format!("DELETE FROM clinicpref WHERE ClinicPrefNum>{cp}"),
            format!("DELETE FROM deflink WHERE DefLinkNum>{dl} AND LinkType=0"),
            format!("DELETE FROM clinic WHERE ClinicNum>{c} AND Abbr LIKE 'ZZT%'"),
            format!("DELETE FROM alertitem WHERE AlertItemNum>{ai} AND Type IN (17,18)"),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{sl} AND l.LogText IN ('Clinics','Show Features')"),
            format!("DELETE FROM userodpref WHERE UserOdPrefNum>{up} AND FkeyType=1"),
            format!("DELETE FROM signalod WHERE SignalNum>{sg} AND IType IN (5,8,9) AND FKey=0"),
        ] {
            let _ = d.execute(&sql, ());
        }
        for (p, v) in &self.prefs {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.clone(), p.clone()));
        }
        let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='ClinicTrackLast'", (self.track.clone(),));
        cd_core::clinics::set_current_both(0);
    }
}

#[test]
fn show_features_clinics_setup_and_menu() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    // Show Features: the clinic box asks for the password, then the eConnector question; Save turns clinics on.
    {
        let m = main(&mut h);
        let f = m.session.show_features_open().unwrap();
        m.clinics.features = Some(super::FeaturesWin { f, password: None, ask_econnector: false });
    }
    h.run_steps(4);
    h.get_by_role_and_label(Role::CheckBox, "Clinics (multiple office locations)").click();
    h.run_steps(4);
    assert!(main(&mut h).clinics.features.as_ref().unwrap().password.is_some(), "the password prompt");
    main(&mut h).clinics.features.as_mut().unwrap().password = Some("wrong".into());
    press(&mut h, "OK");
    assert_eq!(main(&mut h).clinics.notice.as_deref(), Some("Incorrect password."));
    assert!(!main(&mut h).clinics.features.as_ref().unwrap().f.clinics, "the box goes back");
    main(&mut h).clinics.notice = None;
    {
        let w = main(&mut h).clinics.features.as_mut().unwrap();
        w.f.clinics = true;
        w.password = Some("abracadabra".into());
    }
    press(&mut h, "OK");
    assert!(main(&mut h).clinics.features.as_ref().unwrap().ask_econnector, "the eConnector question");
    press(&mut h, "Yes");
    press(&mut h, "Save");
    assert_eq!(main(&mut h).clinics.notice.as_deref(), Some("You will need to restart the program for the change to take effect."));
    main(&mut h).clinics.notice = None;
    assert_eq!(one("SELECT ValueString FROM preference WHERE PrefName='EasyNoClinics'"), "0");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM alertitem WHERE AlertItemNum>{} AND Type IN (17,18)", g.max[4])), "2");
    // Setup > Clinics: Add a clinic, Save, then Close; the grid shows it and the closing writes its program properties.
    main(&mut h).clinics_open();
    h.run_steps(4);
    press(&mut h, "Add");
    {
        let w = main(&mut h).clinics.edit.as_mut().expect("the clinic window");
        w.e.clinic.description = "Zztest Clinic".into();
        w.e.clinic.abbr = "ZZT".into();
        w.e.phone = "(503) 555-1212".into();
    }
    press(&mut h, "Save");
    assert!(main(&mut h).clinics.edit.is_none(), "{:?}", main(&mut h).clinics.notice);
    let num: i64 = one(&format!("SELECT ClinicNum FROM clinic WHERE ClinicNum>{} AND Abbr='ZZT'", g.max[0])).parse().unwrap();
    assert_eq!(one(&format!("SELECT Phone FROM clinic WHERE ClinicNum={num}")), "5035551212");
    assert!(h.query_by_label("Zztest Clinic").is_some(), "the grid shows the new clinic");
    press(&mut h, "Close");
    assert!(main(&mut h).clinics.list.is_none());
    assert_eq!(one(&format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND LogText='Clinics' AND PermType=233", g.max[5])), "1");
    // The main window's menu: Headquarters and the new clinic; choosing it makes it the current clinic.
    let menu = main(&mut h).session.clinic_menu().unwrap();
    assert_eq!(menu.items.first().map(|i| i.1.as_str()), Some("Headquarters"));
    assert!(menu.items.iter().any(|i| i.0 == num && i.1 == "ZZT"));
    main(&mut h).clinic_choose(num);
    assert_eq!(cd_core::clinics::current(), num);
    h.run_steps(4);
    drop(h);
    drop(g);
}
