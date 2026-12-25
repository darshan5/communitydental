//! Clinics, run as ClinicsRef runs 24.3's (scripts/oracle/ClinicsRef.cs):
//!   clinics setup | load <user> | setlog <user> <clinicNum> | features <on|off>
//! The session is made directly (no log-on entry is written).
use cd_core::{clinics, open, Session};
use cd_db::Settings;
use cd_model::*;

fn session(name: &str) -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = ?", (name,)).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    Session { db, user, groups, today_override: None }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "setup" => {
            let mut s = session("Admin");
            let mut v = s.clinics_open().unwrap();
            for (desc, abbr, phone) in [("Zzcl Alpha", "ZZA", "(503) 555-1212"), ("Zzcl Beta", "ZZB", "")] {
                let mut e = s.clinic_edit_open(&v, None).unwrap();
                e.clinic.description = desc.into();
                e.clinic.abbr = abbr.into();
                e.phone = phone.into();
                e.fax = String::new();
                e.external_id = String::new();
                e.billing_type = if abbr == "ZZA" { 40 } else { 0 };
                e.auto_receive = if abbr == "ZZA" { 1 } else { 2 };
                e.always_assign_ben = abbr == "ZZA";
                let c = s.clinic_edit_save(&e).unwrap();
                s.clinic_edit_done(&mut v, &e, c).unwrap();
            }
            let n = v.list.iter().find(|c| c.abbr == "ZZA").unwrap().clinic_num;
            let mut e = s.clinic_edit_open(&v, Some(n)).unwrap();
            e.clinic.description = "Zzcl Alpha2".into();
            e.billing_type = 0;
            e.auto_receive = 2;
            let c = s.clinic_edit_save(&e).unwrap();
            s.clinic_edit_done(&mut v, &e, c).unwrap();
            let shown: Vec<i64> = v.rows(&[]).iter().map(|r| r.0).collect();
            let b = v.list.iter().find(|c| c.abbr == "ZZB").unwrap().clinic_num;
            let i = shown.iter().position(|x| *x == b).unwrap();
            v.up(&shown, i);
            s.clinics_close(&v).unwrap();
            println!("done");
        }
        "load" | "setlog" => {
            let mut s = session(&a[1]);
            s.clinic_load_for_user().unwrap();
            println!("loaded {}", clinics::current());
            if a[0] == "setlog" {
                s.clinic_set(a[2].parse().unwrap()).unwrap();
                println!("set {}", clinics::current());
                s.clinic_log_off().unwrap();
                println!("logged off {}", clinics::current());
            }
        }
        "features" => {
            let mut s = session("Admin");
            let mut f = s.show_features_open().unwrap();
            f.clinics = a[1] == "on";
            let i = clinics::SHOW_FEATURES.iter().position(|x| x.1 == "ShowFeatureSuperfamilies").unwrap();
            f.checks[i] = !f.checks[i];
            s.show_features_save(&f).unwrap();
            println!("done");
        }
        _ => eprintln!("unknown mode"),
    }
}
