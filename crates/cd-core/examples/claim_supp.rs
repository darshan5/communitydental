//! Supplemental payments on cdtest (to compare with the reference program):
//! claim_supp claimsupp "claimNum|rowIdx,..|inspay,..|writeoff,..|Y or N|save or cancel"...
use cd_core::claims::PaySave;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let mut v = s.claim_open(f[0].parse().unwrap(), false).unwrap();
        let rows: Vec<usize> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
        let mut lines = match s.claim_pay_supp(&v, &rows) {
            Ok(l) => l,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        if f[5] != "save" {
            s.claim_pay_supp_cancel(&mut v, &lines).unwrap();
            println!("cancelled {a}");
            continue;
        }
        for (i, x) in f[2].split(',').enumerate() {
            if x != "-" && i < lines.len() {
                lines[i].ins_pay = x.into();
            }
        }
        for (i, x) in f[3].split(',').enumerate() {
            if x != "-" && i < lines.len() {
                lines[i].write_off = x.into();
            }
        }
        let r = match s.claim_pay_supp_save(&mut v, &mut lines, false) {
            Ok(PaySave::AskCredits(_)) if f[4] == "Y" => s.claim_pay_supp_save(&mut v, &mut lines, true),
            r => r,
        };
        match r {
            Ok(PaySave::Done { .. }) => println!("paid {a}"),
            Ok(PaySave::AskAllowed(_)) => {
                s.claim_pay_supp_cancel(&mut v, &lines).unwrap();
                println!("refused {a}: asked to save allowed amounts");
            }
            Ok(PaySave::AskCredits(_)) => {
                s.claim_pay_supp_cancel(&mut v, &lines).unwrap();
                println!("refused {a}: asked credits, no");
            }
            Err(e) => {
                s.claim_pay_supp_cancel(&mut v, &lines).unwrap();
                println!("refused {a}: {}", e.0);
            }
        }
    }
}
