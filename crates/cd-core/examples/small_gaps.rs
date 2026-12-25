//! The ERAs Automatically Processed rows, printed as SmallRef prints 24.3's (scripts/oracle/SmallRef.cs).
//!   small_gaps eras <from yyyy-MM-dd|-> <to|-> <carrier|-> <check|-> <auto 4 x 0/1> <showAck Y/N>
//!   small_gaps claims <etransNum>
//! The session is made directly (no log-on entry is written).
use cd_core::report_more::era_auto::EraAutoOpts;
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let date = |x: &str| if x == "-" { String::new() } else { let d = chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap(); cd_core::format::short_date_raw(d) };
    match a[0].as_str() {
        "eras" => {
            let mut auto = [false; 4];
            for (i, c) in a[5].chars().enumerate().take(4) {
                auto[i] = c == '1';
            }
            let o = EraAutoOpts {
                from: date(&a[1]),
                to: date(&a[2]),
                carrier: if a[3] == "-" { String::new() } else { a[3].clone() },
                check_trace: if a[4] == "-" { String::new() } else { a[4].clone() },
                auto,
                show_acknowledged: a[6] == "Y",
                show_status: s.db.pref("EraShowStatusAndClinic").unwrap().as_deref() == Some("1"),
                clinics_on: s.db.pref("EasyNoClinics").unwrap().as_deref() != Some("1"),
            };
            for r in s.era_auto_fill(&o).unwrap() {
                println!("{}|{}", r.etrans.etrans_num, r.cells.join("|"));
            }
        }
        "claims" => {
            let n: i64 = a[1].parse().unwrap();
            let etrans = s.db.select_one::<Etrans>(n).unwrap().unwrap();
            let e835 = s.db.select::<Etrans835>("WHERE EtransNum = ?", (n,)).unwrap().into_iter().next().unwrap_or_default();
            let row = cd_core::report_more::era_auto::EraAutoRow { etrans, e835, cells: vec![] };
            let clinics_on = s.db.pref("EasyNoClinics").unwrap().as_deref() != Some("1");
            let c = s.era_auto_claims(&row, clinics_on).unwrap();
            for (k, cells) in c.rows.iter().enumerate() {
                println!("C|{}", cells.join("|"));
                for adj in Session::era_auto_adjustments(&c.era, c.claim_index[k]) {
                    println!("A|{}", adj.join("|"));
                }
            }
        }
        _ => panic!("unknown mode"),
    }
}
