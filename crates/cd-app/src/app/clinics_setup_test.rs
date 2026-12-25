//! Setup windows with clinics on: Operatories (Clinic column and filter), Appointment Views, Procedure Codes (clinic
//! fees), Security (user clinic restrictions written as userclinic rows), Schedules (clinic notes) and Manage Time
//! Cards open instead of refusing. Uses its own clinic 9855 and user 9855; clinics are turned on only during the test
//! and everything is put back afterwards, also when it fails. Takes turns with the Preferences tests.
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
    app.folder = std::env::temp_dir().join("cd-test-clinics-setup");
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
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

struct Guard {
    easy: String,
    max_log: i64,
    max_sig: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let easy = d.pref("EasyNoClinics").unwrap().unwrap_or_default();
        let m = |d: &mut Db, t: &str, k: &str| d.rows(&format!("SELECT IFNULL(MAX({k}),0) FROM {t}"), ()).unwrap()[0][0].as_i64();
        let g = Guard { easy, max_log: m(&mut d, "securitylog", "SecurityLogNum"), max_sig: m(&mut d, "signalod", "SignalNum") };
        for sql in [
            "INSERT INTO clinic (ClinicNum,Description,Abbr,ItemOrder,IsHidden) VALUES (9855,'Zzcl3k Clinic','ZZT3K',0,0)",
            "INSERT INTO userod (UserNum,UserName,EmployeeNum,ProvNum,ClinicNum,ClinicIsRestricted) VALUES (9855,'Zzcl3k',0,0,0,0)",
            "INSERT INTO usergroupattach (UserNum,UserGroupNum) SELECT 9855, MIN(UserGroupNum) FROM usergroup",
            "UPDATE preference SET ValueString='0' WHERE PrefName='EasyNoClinics'",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM userclinic WHERE UserNum=9855".to_string(),
            "DELETE FROM alertsub WHERE UserNum=9855".to_string(),
            "DELETE FROM userodpref WHERE UserNum=9855".to_string(),
            "DELETE FROM usergroupattach WHERE UserNum=9855".to_string(),
            "DELETE FROM userod WHERE UserNum=9855".to_string(),
            "DELETE FROM clinic WHERE ClinicNum=9855".to_string(),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.LogText LIKE '%Zzcl3k%'", self.max_log),
            format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (19,67) AND FKey=0", self.max_sig),
        ] {
            let _ = d.execute(&sql, ());
        }
        let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='EasyNoClinics'", (self.easy.clone(),));
    }
}

#[test]
fn setup_windows_with_clinics() {
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    let s = &mut main(&mut h).session;
    // Operatories: the Clinic column, the picker with All and the clinic, and the filter.
    let mut ops = s.ops_setup_open().expect("operatories open with clinics on");
    assert!(ops.clinics_on);
    assert!(ops.clinic_choices.iter().any(|c| c.1 == "ZZT3K"));
    ops.clinic_sel = cd_core::clinics_setup::ALL;
    let all = ops.rows();
    assert_eq!(all[0].len(), 10, "the Clinic column");
    ops.clinic_sel = 9855;
    assert!(ops.rows().is_empty(), "no operatory in the new clinic");
    // Appointment Views, Procedure Codes, Schedules, Manage Time Cards open.
    let views = s.views_setup_open().expect("views open with clinics on");
    assert!(views.clinic_choices.iter().any(|c| c.1 == "ZZT3K"));
    let pc = s.proc_codes_open().expect("procedure codes open with clinics on");
    assert!(pc.clinic_choices.iter().any(|c| c.1 == "Default"));
    let w = s.schedule_window(&[]).expect("schedules open with clinics on");
    assert!(w.filter.clinic_notes);
    let (periods, i) = s.time_manage_periods().unwrap();
    s.time_manage_rows(&periods[i]).expect("time cards open with clinics on");
    // Security: the Clinic columns, then restricting the test user to the clinic and back to All.
    let v = s.security_open().expect("security opens with clinics on");
    assert!(v.user_columns().contains(&"Clinic"));
    let mut e = s.security_user_open(Some(9855)).unwrap();
    assert!(e.clinics_on);
    let k = e.clinics.iter().position(|c| c.clinic_num == 9855).unwrap();
    e.clinic_default = Some(k + 1);
    e.clinic_multi[k] = true;
    s.security_user_save(&mut e).unwrap();
    assert_eq!(one("SELECT CONCAT(ClinicNum,'|',ClinicIsRestricted) FROM userod WHERE UserNum=9855"), "9855|1");
    assert_eq!(one("SELECT COUNT(*) FROM userclinic WHERE UserNum=9855 AND ClinicNum=9855"), "1");
    // A default clinic outside the restricted ones is refused.
    let mut e = s.security_user_open(Some(9855)).unwrap();
    e.clinic_default = Some(0);
    assert!(s.security_user_save(&mut e).is_err());
    e.clinic_multi.iter_mut().for_each(|x| *x = false);
    s.security_user_save(&mut e).unwrap();
    assert_eq!(one("SELECT CONCAT(ClinicNum,'|',ClinicIsRestricted) FROM userod WHERE UserNum=9855"), "0|0");
    assert_eq!(one("SELECT COUNT(*) FROM userclinic WHERE UserNum=9855"), "0");
}
