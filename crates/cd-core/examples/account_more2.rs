//! The Account module's Payment Plans grid and unearned allocation, printed as AcctMore2Ref prints 24.3's
//! (scripts/oracle/AcctMore2Ref.cs).
//!   pp <patNum> <familySelected 0|1> <showComplete 0|1>
//!   alloc <patNum> <amount> <targets P#,A#,C#>
//!   rcalloc <repeatChargeNum> <procNum> <M/d/yyyy>
//! The session is made directly (no log-on entry is written); nothing is written by these modes except aging.
use cd_core::income_transfer::AllocTarget;
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn split(s: &PaySplit) -> String {
    format!(
        "S|{}|{}|{}|{}|{}|{}|{}|{}|{:.2}|{}",
        s.pat_num,
        s.prov_num,
        s.clinic_num,
        s.proc_num,
        s.adj_num,
        s.pay_plan_num,
        s.pay_plan_charge_num,
        s.unearned_type,
        s.split_amt,
        s.date_pay.format("%Y-%m-%d")
    )
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "pp" => {
            let pat: i64 = a[1].parse().unwrap();
            // GetAll runs aging first, as the module does.
            let _ = s.account(pat, a[2] == "1", true, None, None).unwrap();
            match s.pay_plan_grid(pat, a[2] == "1", a[3] == "1").unwrap() {
                None => println!("HIDDEN"),
                Some(g) => {
                    println!("C|{}", g.columns[10].0);
                    for r in &g.rows {
                        let mut flags = String::new();
                        if r.invalid_guarantor {
                            flags.push('I');
                        }
                        if r.closed {
                            flags.push('G');
                        }
                        if r.due_red {
                            flags.push('R');
                        }
                        if r.overcharged {
                            flags.push('Y');
                        }
                        println!("R|{}|{}|{}|{}", r.pay_plan_num, r.installment_plan_num, flags, r.cells.join("\t"));
                    }
                }
            }
        }
        "alloc" => {
            let pat: i64 = a[1].parse().unwrap();
            let amt: f64 = a[2].parse().unwrap();
            let targets: Vec<AllocTarget> = a[3]
                .split(',')
                .map(|t| {
                    let n: i64 = t[1..].parse().unwrap();
                    match &t[..1] {
                        "P" => AllocTarget::Proc(n),
                        "A" => AllocTarget::Adj(n),
                        _ => AllocTarget::PayPlanCharge(n),
                    }
                })
                .collect();
            let today = s.today();
            for x in s.allocate_unearned_splits(0, amt, &targets, pat, false, today).unwrap() {
                println!("{}", split(&x));
            }
        }
        "rcalloc" => {
            let c = s.db.select_one::<RepeatCharge>(a[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let p = s.db.select_one::<Procedure>(a[2].parse::<i64>().unwrap()).unwrap().unwrap();
            let billing = chrono::NaiveDate::parse_from_str(&a[3], "%m/%d/%Y").unwrap();
            match s.repeat_charge_alloc_plan(&c, &p, billing).unwrap() {
                None => println!("NONE"),
                Some((note, out)) => {
                    println!("P|{}|{}", p.clinic_num, note);
                    for x in out {
                        println!("{}", split(&x));
                    }
                }
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
