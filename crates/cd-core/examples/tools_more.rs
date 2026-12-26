//! Database Maintenance and the merge tools on cdtest, mode for mode with D:\Code\test\opendental\scripts\oracle\DbmRef.cs:
//!   list | explain | check|fix|breakdown v name.. | tables | counts prov med ref
//!   mergepat to from | mergeprov from into | mergeref into from | mergemed from into | mergebill from into
//!   mergeimg from into | mergedp into from
use cd_core::dbm::{self, DbmMode};
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t")
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: std::env::var("CD_TEST_DB").unwrap_or_else(|_| "cdtest".into()), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| -> i64 { a[i].parse().unwrap() };
    match a[0].as_str() {
        "list" => {
            for m in s.dbm_methods(0).unwrap() {
                let b = |x: bool| if x { '1' } else { '0' };
                // The flags 24.3 prints: break down, explain, has pat, pat dependent, one-off, unsafe, canada, warning.
                println!("{}\t{}{}{}0{}{}0{}", m.name, b(m.break_down), b(m.explain), b(m.has_pat_num), b(m.one_off), b(m.replication_unsafe), b(m.warning));
            }
        }
        "explain" => {
            for (m, e, f, w) in dbm::list::EXPLAIN {
                println!("{m}\t{}\t{}\t{}", esc(e), esc(f), esc(w));
            }
        }
        "check" | "fix" | "breakdown" => {
            let mode = match a[0].as_str() {
                "check" => DbmMode::Check,
                "fix" => DbmMode::Fix,
                _ => DbmMode::Breakdown,
            };
            let verbose = a[1] == "1";
            for name in &a[2..] {
                let r = s.dbm_run(name, verbose, mode).unwrap();
                println!("{name}\t{}", esc(&r));
            }
        }
        "tables" => {
            let (ok, msg) = s.dbm_tables(true).unwrap();
            println!("{}\t{}", if ok { "True" } else { "False" }, esc(&msg));
        }
        "mergepat" => {
            let answers = vec![false; s.merge_pat_field_conflicts(n(1), n(2)).unwrap().len()];
            s.merge_patients(n(1), n(2), &answers).unwrap();
            println!("True");
        }
        "mergeprov" => println!("{}", s.merge_providers(n(1), n(2)).unwrap()),
        "mergeref" => {
            s.merge_referrals(n(1), n(2)).unwrap();
            println!("True");
        }
        "mergemed" => println!("{}", s.merge_medications(n(1), n(2)).unwrap()),
        "mergebill" => {
            s.merge_billing_types(n(1), n(2)).unwrap();
            println!("ok");
        }
        "mergeimg" => {
            s.merge_image_cats(n(1), n(2)).unwrap();
            println!("ok");
        }
        "mergedp" => {
            s.merge_discount_plans(n(1), n(2)).unwrap();
            println!("ok");
        }
        "questions" => {
            // The confirm texts: patient merge questions, provider, referral and medication confirms.
            match s.merge_pat_check(n(1), n(2)) {
                Ok(q) => println!("{:?}|{}|{:?}", q.both_discount, esc(&q.confirm), q.guarantor.map(|g| esc(&g))),
                Err(e) => println!("ERR {}", e.0),
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
