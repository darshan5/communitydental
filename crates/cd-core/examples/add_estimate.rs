//! Edit Procedure's Add Estimate, as the 24.3 reference AddEstRef runs it.
//! cargo run -p cd-core --example add_estimate -- PROCNUM INSSUBNUM(0 = picker's own) save|cancel [box=value;...]
use cd_db::Settings;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = cd_core::auth::log_on(cd_core::open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let proc_num: i64 = a[1].parse().unwrap();
    let sub: i64 = a[2].parse().unwrap();
    let pat = s.db.select_one::<cd_model::Procedure>(proc_num).unwrap().unwrap().pat_num;
    let (choices, auto) = s.add_estimate_plans(pat).unwrap();
    let choice = if sub == 0 {
        match auto {
            Some(i) => choices[i].clone(),
            None => {
                println!("PICKER");
                return;
            }
        }
    } else {
        choices.iter().find(|c| c.sub.ins_sub_num == sub).unwrap().clone()
    };
    let mut e = match s.add_estimate_start(proc_num, &choice) {
        Ok(e) => e,
        Err(err) => {
            println!("MSG {}", err.0);
            return;
        }
    };
    if let Some(boxes) = a.get(4) {
        for kv in boxes.split(';').filter(|x| !x.is_empty()) {
            let (k, v) = kv.split_once('=').unwrap();
            match k {
                "textAllowedOverride" => e.allowed = v.into(),
                "textCopayOverride" => e.copay = v.into(),
                "textDedEstOverride" => e.ded = v.into(),
                "textPercentOverride" => e.percent = v.into(),
                "textPaidOtherInsOverride" => e.paid_other = v.into(),
                "textInsEstTotalOverride" => e.ins_est_total = v.into(),
                "textWriteOffEstOverride" => e.write_off_est = v.into(),
                "checkNoBillIns" => e.no_bill = v == "1",
                "textRemarks" => e.remarks = v.into(),
                _ => panic!("box {k}"),
            }
        }
        s.add_estimate_compute(&mut e).unwrap();
    }
    let was_new = e.is_new;
    if a[3] == "save" {
        if let Err(err) = s.add_estimate_save(&mut e) {
            println!("MSG {}", err.0);
        }
    } else {
        s.add_estimate_cancel(&e).unwrap();
    }
    println!("new {}", if was_new { "True" } else { "False" });
}
