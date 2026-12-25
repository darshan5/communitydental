//! By Total on cdtest (to compare with the reference program): claim_total claimtotal "claimNum|amount|Y or N"...
use cd_core::claims::PaySave;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let mut v = s.claim_open(f[0].parse().unwrap(), false).unwrap();
        let mut lines = match s.claim_pay_by_total(&v, f[1]) {
            Ok(l) => l,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        let r = match s.claim_pay_total_save(&mut v, &mut lines, false) {
            Ok(PaySave::AskCredits(_)) if f.get(2) == Some(&"Y") => s.claim_pay_total_save(&mut v, &mut lines, true),
            r => r,
        };
        match r {
            Ok(PaySave::Done { .. }) => {
                let pays: Vec<String> = lines.iter().map(|l| format!("{:.2}", l.cp.ins_pay_amt)).collect();
                println!("paid {a}: {}", pays.join(","));
            }
            Ok(PaySave::AskCredits(_)) => println!("refused {a}: asked credits, no"),
            Ok(PaySave::AskAllowed(_)) => println!("refused {a}: asked to save allowed amounts"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
