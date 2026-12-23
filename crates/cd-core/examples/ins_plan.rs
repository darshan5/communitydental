//! A new insurance payment plan on cdtest (to compare with the reference program):
//! ins_plan insplan "pat|insSub|amount|count|period|apr|down|firstDate|freq|completed"...
use cd_core::pay_plans::PayPlanQuestion;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let (mut v, mut fl) = s.pay_plan_new_ins(f[0].parse().unwrap()).unwrap();
        s.pay_plan_set_ins(&mut v, f[1].parse().unwrap()).unwrap();
        fl.amount = f[2].into();
        fl.pay_count = if f[3] == "-" { String::new() } else { f[3].into() };
        fl.period_payment = if f[4] == "-" { String::new() } else { f[4].into() };
        fl.apr = f[5].into();
        fl.down_payment = f[6].into();
        fl.date_first_pay = f[7].into();
        fl.frequency = f[8].parse().unwrap();
        fl.completed_amt = f[9].into();
        if let Err(e) = s.pay_plan_create_schedule(&mut v, &mut fl, true) {
            println!("schedule {a}: {}", e.0);
        }
        let r = match s.pay_plan_save(&mut v, &mut fl, &[]) {
            Ok(Some(q)) => s.pay_plan_save(&mut v, &mut fl, &[q]),
            r => r,
        };
        match r {
            Ok(_) => println!("saved {a}: {} {}", v.plan.pay_plan_num, v.charges.len()),
            Err(e) => println!("refused {a}: {}", e.0),
        }
        let _ = PayPlanQuestion::CompletedMismatch;
    }
}
