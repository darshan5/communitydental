//! Fee schedule groups on cdtest, as the reference program FeeGroupRef's modes: copy, groupsave, insert, update,
//! delete, synch (see its header). Prints nothing but GROUP <num> after groupsave.
use cd_core::fee_groups::{self, InitialFees};
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::*;

fn csv(s: &str) -> Vec<i64> {
    if s.is_empty() || s == "-" {
        vec![]
    } else {
        s.split(',').map(|x| x.parse().unwrap()).collect()
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let who = if matches!(a[0].as_str(), "favorites" | "unfinalized") { a[1].clone() } else { "admin".into() };
    let pw = std::env::var("CD_PW").unwrap_or_default();
    let mut s = auth::log_on(open(&settings).unwrap(), &who, &pw).map_err(|e| e.1).unwrap();
    let user = s.user.clone();
    let n = |i: usize| a[i].parse::<i64>().unwrap();
    match a[0].as_str() {
        "copy" => {
            let fs = s.db.select_one::<FeeSched>(n(1)).unwrap().unwrap();
            fee_groups::copy_fee_schedule(&mut s.db, &user, &fs, n(2), 0, &fs, &csv(&a[3]), 0).unwrap();
        }
        "groupsave" => {
            let g = if a[1] == "new" { None } else { s.db.select_one::<FeeSchedGroup>(n(1)).unwrap() };
            let mut e = s.fee_group_edit_open(g).unwrap();
            e.description = a[2].clone();
            s.fee_group_edit_sched(&mut e, n(3)).unwrap();
            e.in_group = csv(&a[4]).into_iter().filter(|c| *c != 0).map(|c| s.db.select_one::<Clinic>(c).unwrap().unwrap()).collect();
            let initial = if let Some(c) = a[5].strip_prefix("clinic") { Some(InitialFees::FromClinic(c.parse().unwrap())) } else { Some(InitialFees::Default) };
            let g = s.fee_group_save(&mut e, initial).unwrap();
            println!("GROUP {}", g.fee_sched_group_num);
        }
        "insert" => {
            let mut f = Fee { fee_sched: n(1), code_num: n(2), clinic_num: n(3), amount: a[4].parse().unwrap(), ..Default::default() };
            fee_groups::insert(&mut s.db, user.user_num, &mut f, true).unwrap();
        }
        "update" | "delete" => {
            let old = s.db.select::<Fee>(&format!("WHERE FeeSched={} AND ClinicNum={} AND ProvNum=0 AND CodeNum={}", n(1), n(3), n(2)), ()).unwrap().remove(0);
            if a[0] == "update" {
                let mut f = old.clone();
                f.amount = a[4].parse().unwrap();
                fee_groups::update(&mut s.db, user.user_num, &f, &old, true).unwrap();
            } else {
                fee_groups::delete(&mut s.db, &old, true).unwrap();
            }
        }
        "synch" => {
            let sched = n(1);
            let clinics = csv(&a[2]).iter().map(|c| c.to_string()).collect::<Vec<_>>().join(",");
            let db = s.db.select::<Fee>(&format!("WHERE FeeSched={sched} AND ClinicNum IN ({clinics}) AND ProvNum=0"), ()).unwrap();
            let mut new = db.clone();
            for op in &a[3..] {
                let f: Vec<&str> = op.split(':').collect();
                let (code, clinic): (i64, i64) = (f[1].parse().unwrap(), f[2].parse().unwrap());
                let idx = new.iter().position(|x| x.code_num == code && x.clinic_num == clinic);
                if f[0] == "del" {
                    if let Some(i) = idx {
                        new.remove(i);
                    }
                    continue;
                }
                let amount: f64 = f[3].parse().unwrap();
                match idx {
                    Some(i) => new[i].amount = amount,
                    None => new.push(Fee { fee_sched: sched, code_num: code, clinic_num: clinic, amount, ..Default::default() }),
                }
            }
            s.fees_synch_list(&new, &db).unwrap();
        }
        "favorites" => {
            for r in s.reports_favorites().unwrap() {
                println!("FAV {}|{}", r.internal_name, r.description);
            }
        }
        "unfinalized" => match s.reports_unfinalized_pay_check() {
            Ok(()) => println!("OPEN"),
            Err(e) => println!("MSG {}", e.0),
        },
        x => panic!("{x}"),
    }
}
