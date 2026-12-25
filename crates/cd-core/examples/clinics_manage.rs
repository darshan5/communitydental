//! Clinics in the Manage windows, run as ClinicsMgrRef runs 24.3's (scripts/oracle/ClinicsMgrRef.cs):
//!   clinics_manage deposits <clinics csv> | depfill <yyyy-mm-dd> <clinic> | checks <from> <to> <clinic> | outstanding
//! Read only, except depfill's Refresh, which remembers the start date (DateDepositsStarted) as 24.3 does.
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    Session { db, user, groups, today_override: None }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut s = session();
    match a[0].as_str() {
        "deposits" => {
            let nums: Vec<i64> = a[1].split(',').map(|x| x.parse().unwrap()).collect();
            for (d, cells) in s.deposit_list_for(Some(&nums)).unwrap() {
                println!("{}|{}|{}|{}", d.deposit_num, cells[0], cells[1], cells[2]);
            }
        }
        "depfill" => {
            let (mut v, mut f) = s.deposit_new().unwrap();
            let d = chrono::NaiveDate::parse_from_str(&a[1], "%Y-%m-%d").unwrap();
            f.date_start = cd_core::format::short_date_raw(d);
            v.clinic = a[2].parse().unwrap();
            s.deposit_refresh(&mut v, &mut f).unwrap();
            println!("PATS {}", v.pats.iter().map(|p| p.pay_num.to_string()).collect::<Vec<_>>().join(","));
            println!("INS {}", v.ins.iter().map(|p| p.claim_payment_num.to_string()).collect::<Vec<_>>().join(","));
            println!("BANK {}", f.bank);
        }
        "checks" => {
            for r in s.check_list_clinic(&a[1], &a[2], 0, a[3].parse().unwrap()).unwrap() {
                let clinic = if r.cells.len() > 8 { r.cells[6].clone() } else { String::new() };
                println!("{}|{}", r.payment.claim_payment_num, clinic);
            }
        }
        "outstanding" => {
            for c in s.batch_outstanding("").unwrap() {
                println!("{}|{}", c.claim_num, c.clinic_desc);
            }
        }
        m => eprintln!("unknown mode {m}"),
    }
}
