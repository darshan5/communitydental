//! Lists > Sites, Pharmacies, Lab Cases and File > User Password / User Settings, step for step as the reference
//! program ListsRef2 (same arguments, same output):
//!   labcases <from|-> <to|-> <Y/N> <Y/N> | sitedel <num> | pharmsave <num|0> <name> <phone> <fax> <picked|-> <shown|->
//!   | password <user> <current> <new> | checkpw <user> <typed> | usersettings <user> <Y/N> <Y/N>
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::Pharmacy;

fn dash(s: &str) -> String {
    if s == "-" { String::new() } else { s.to_string() }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let user = match a[0].as_str() {
        "password" | "usersettings" | "checkpw" => a[1].clone(),
        _ => "admin".into(),
    };
    // The test user starts each run with no password (the driver puts it back).
    let pw = String::new();
    if a[0] == "checkpw" {
        let mut db = open(&settings).unwrap();
        let u = db.select::<cd_model::Userod>("WHERE UserName = ?", (user.clone(),)).unwrap().remove(0);
        // A fresh session only to reach the check; the stored text is what both sides read.
        let ok = auth::check_user_password(&mut db, &u.user_name, &dash(&a[2])).is_ok();
        println!("{}", if ok { "MATCH" } else { "NO" });
        return;
    }
    let mut s = match auth::log_on(open(&settings).unwrap(), &user, &pw) {
        Ok(s) => s,
        Err((_, e)) => panic!("{e}"),
    };
    match a[0].as_str() {
        "labcases" => {
            let f = cd_core::lists_more2::LabCaseFilter { date_from: dash(&a[1]), date_to: dash(&a[2]), show_completed: a[3] == "Y", show_unattached: a[4] == "Y", clinic_all: true, clinic_num: 0 };
            let from = cd_core::format::parse_short_date(&f.date_from).unwrap_or(cd_model::table::MIN_DATE);
            let to = if f.date_to.is_empty() { chrono::NaiveDate::from_ymd_opt(2100, 1, 1).unwrap() } else { cd_core::format::parse_short_date(&f.date_to).unwrap() };
            for r in s.lab_cases_table(from, to, f.show_completed, f.show_unattached).unwrap() {
                let c = &r.cells;
                let clinic = if r.apt_num == 0 && r.apt_status.is_empty() { String::new() } else { r.clinic_num.to_string() };
                let op = if r.apt_num == 0 && r.apt_status.is_empty() { String::new() } else { r.op_num.to_string() };
                println!("{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}", r.lab_case_num, r.apt_num, r.apt_status, clinic, op, c[0], c[2], c[3], c[4], c[5], c[6], c[7].replace("\r\n", "~"));
            }
        }
        "sitedel" => match s.site_delete(a[1].parse().unwrap()) {
            Ok(()) => println!("OK"),
            Err(e) => println!("MSG {}", e.0),
        },
        "pharmsave" => {
            let num: i64 = a[1].parse().unwrap();
            let mut p = if num == 0 { Pharmacy::default() } else { s.pharmacies().unwrap().into_iter().find(|x| x.pharmacy_num == num).unwrap_or_default() };
            p.store_name = dash(&a[2]);
            p.phone = dash(&a[3]);
            p.fax = dash(&a[4]);
            p.address = "1 Zz St".into();
            p.address2 = String::new();
            p.city = "Zzcity".into();
            p.state = "OR".into();
            p.zip = "97000".into();
            p.note = "zz note".into();
            let csv = |t: &str| -> Vec<i64> { if dash(t).is_empty() { vec![] } else { t.split(',').map(|x| x.parse().unwrap()).collect() } };
            match s.pharmacy_save(&mut p, &csv(&a[5]), &csv(&a[6])) {
                Ok(()) => println!("SAVED {}", p.pharmacy_num),
                Err(e) => println!("MSG {}", e.0),
            }
        }
        "password" => match s.user_password_change(&dash(&a[2]), &dash(&a[3])) {
            Ok(()) => println!("SAVED strong={}", if s.user.password_is_strong { 1 } else { 0 }),
            Err(e) => println!("MSG {}", e.0),
        },
        "usersettings" => {
            let mut w = s.user_settings_open().unwrap();
            let before = (w.suppress_message, w.diff_chart_color);
            w.suppress_message = a[2] == "Y";
            w.diff_chart_color = a[3] == "Y";
            s.user_settings_save(&w).unwrap();
            println!("SAVED {}", if before != (w.suppress_message, w.diff_chart_color) { 1 } else { 0 });
        }
        x => panic!("unknown mode {x}"),
    }
}
