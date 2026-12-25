//! Dynamic payment plans on cdtest (to compare with the reference program):
//! dyn_plan dynplan "pat|procs|firstDate|apr|freq|periodPay|count|down|tp|lock"... or dyn_plan dynopen|dynclose payPlanNum...
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mode = std::env::args().nth(1).unwrap_or_default();
    for a in std::env::args().skip(2) {
        if mode == "dynclose" {
            // The window opened, then Close Plan answered Yes.
            let (mut v, mut f) = s.dyn_plan_open(a.parse().unwrap()).unwrap();
            match s.dyn_close_out(&mut v, &mut f) {
                Ok(()) => println!("closed {a}"),
                Err(e) => println!("refused {a}: {}", e.0),
            }
            continue;
        }
        if mode == "dynopen" {
            match s.dyn_plan_open(a.parse().unwrap()) {
                Ok(_) => println!("opened {a}"),
                Err(e) => println!("refused {a}: {}", e.0),
            }
            continue;
        }
        let f: Vec<&str> = a.split('|').collect();
        let (mut v, mut fl) = s.dyn_plan_new(f[0].parse().unwrap()).unwrap();
        let procs: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
        let choices = s.dyn_prod_choices(&v).unwrap();
        let picked: Vec<_> = choices.into_iter().filter(|c| c.proc.as_ref().is_some_and(|p| procs.contains(&p.proc_num))).collect();
        println!("choices {}", picked.iter().map(|c| format!("{}={}", c.proc.as_ref().unwrap().proc_num, c.amount_end)).collect::<Vec<_>>().join(","));
        s.dyn_add_production(&mut v, &mut fl, &picked).unwrap();
        fl.date_first_pay = f[2].into();
        fl.apr = f[3].into();
        fl.frequency = f[4].parse().unwrap();
        fl.period_payment = if f[5] == "-" { String::new() } else { f[5].into() };
        fl.pay_count = if f[6] == "-" { String::new() } else { f[6].into() };
        fl.down_payment = f[7].into();
        fl.tp_option = f[8].parse().unwrap();
        v.lock_checked = f[9] == "Y";
        match s.dyn_save(&mut v, &mut fl, true) {
            Ok(_) => println!("saved {a}: {} charges={}", v.plan.pay_plan_num, v.charges_db.len()),
            Err(e) => {
                println!("refused {a}: {}", e.0);
                s.dyn_cancel_new(&v).unwrap();
            }
        }
    }
}
