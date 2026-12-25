//! Discount plans on cdtest, to compare with the reference program DiscountRef.exe (same modes and output):
//! discount tprows pat | freq aptNum | subsave "pat|planNum|eff|term|subnote|plannote" | subdrop "pat|Y/N"
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::*;

fn m(x: f64) -> String {
    format!("{x:.2}")
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    for a in args {
        let f: Vec<&str> = a.split('|').collect();
        match mode.as_str() {
            "tprows" => {
                let pat: i64 = f[0].parse().unwrap();
                let module = s.tp_module(pat).unwrap();
                let Some(tp) = module.plans.iter().find(|p| p.tp_status == TreatPlanStatus::Active).cloned() else {
                    println!("no active plan");
                    continue;
                };
                println!("plan {}", if tp.tp_type == TreatPlanType::Discount { "Discount" } else { "Insurance" });
                let today = s.today();
                let rows = s.current_plan_rows(&module, &tp, today, Default::default()).unwrap();
                for r in rows {
                    println!("{} | {} | {} | {} | {} | {}", r.code, r.description.replace("\r\n", "/"), m(r.fee), m(r.pri_ins), m(r.discount), m(r.pat));
                }
            }
            "freq" => {
                let a = s.db.select_one::<Appointment>(f[0].parse().unwrap()).unwrap().unwrap();
                let c = s.dp_appt_conflicts(&a, a.apt_status == ApptStatus::Planned).unwrap().unwrap_or_default();
                println!("conflicts [{}]", c.replace("\r\n", "/"));
            }
            "subsave" => {
                let pat: i64 = f[0].parse().unwrap();
                let plan = s.db.select_one::<DiscountPlan>(f[1].parse().unwrap()).unwrap().unwrap();
                let mut e = match s.dp_sub_for_pat(pat).unwrap() {
                    Some(sub) => {
                        let mut e = s.dp_sub_open(sub).unwrap();
                        s.dp_sub_change_plan(&mut e, plan).unwrap();
                        e
                    }
                    None => s.dp_sub_new(plan, pat).unwrap(),
                };
                e.date_effective = f[2].into();
                e.date_term = f[3].into();
                e.sub_note = f[4].into();
                e.plan_note = f[5].into();
                match s.dp_sub_save(&mut e) {
                    Ok(()) => {
                        s.dp_update_tp_type(pat).unwrap();
                        println!("saved");
                    }
                    Err(x) => println!("refused: {}", x.0),
                }
            }
            "subdrop" => {
                let pat: i64 = f[0].parse().unwrap();
                let sub = s.dp_sub_for_pat(pat).unwrap().unwrap();
                let e = s.dp_sub_open(sub).unwrap();
                s.dp_sub_drop(&e, f[1] == "Y").unwrap();
                s.dp_update_tp_type(pat).unwrap();
                println!("dropped");
            }
            _ => println!("unknown mode"),
        }
    }
}
