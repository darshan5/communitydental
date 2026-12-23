//! Prints the Account module's rows for the given patients on cdtest, in the reference program's `account` format.
//! Arguments: pat:fam:detail[:from:to], or `aging date guar...` for the aging query's results.
use cd_core::account::n2;
use cd_core::{auth, open};
use cd_db::Settings;
use chrono::NaiveDate;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|a| a.as_str()) == Some("aging") {
        let date = NaiveDate::parse_from_str(&args[1], "%Y-%m-%d").unwrap();
        for g in &args[2..] {
            let sql = s.aging_query(date, g.parse().unwrap()).unwrap();
            for r in s.db.rows(&sql, ()).unwrap() {
                let v: Vec<String> = (1..8).map(|i| format!("{:.3}", r[i].as_f64())).collect();
                println!("{g}|{}", v.join("|"));
            }
        }
        return;
    }
    for a in args {
        let f: Vec<&str> = a.split(':').collect();
        let date = |i: usize| f.get(i).filter(|x| !x.is_empty()).map(|x| NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap());
        let data = match s.account(f[0].parse().unwrap(), f[1] == "1", f[2] == "1", date(3), date(4)) {
            Ok(d) => d,
            Err(e) => {
                println!("{a}|refused|{}", e.0);
                continue;
            }
        };
        for r in &data.rows {
            let z = |n: i64| n.to_string();
            println!(
                "{a}|{}",
                [
                    r.date.clone(),
                    r.patient.clone(),
                    r.proc_code.clone(),
                    r.tth.clone(),
                    r.prov.clone(),
                    r.description.replace("\r\n", "\\n"),
                    r.charges.clone(),
                    r.credits.clone(),
                    r.balance.clone(),
                    r.color.to_string(),
                    z(r.pat_num),
                    z(r.proc_num),
                    z(r.adj_num),
                    z(r.pay_num),
                    z(r.claim_num),
                    if r.claim_payment { "1".into() } else { "0".into() },
                    z(r.statement_num),
                    z(r.pay_plan_num),
                    z(r.pay_plan_charge_num),
                    r.procs_on_obj.clone(),
                    r.adjusts_on_obj.clone(),
                    r.payments_on_obj.clone(),
                    r.clinic.clone(),
                    r.signed.clone(),
                    r.abbr_desc.clone(),
                    r.invoice_num.clone(),
                ]
                .join("|")
            );
        }
        for p in &data.patients {
            println!("{a}|P|{}|{}|{}", p.name, cd_core::account::f2(p.balance), p.pat_num);
        }
        let _ = n2;
    }
}
