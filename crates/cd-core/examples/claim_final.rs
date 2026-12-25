//! Finalize Payment, This Claim Only, on cdtest (to compare with the reference program):
//! claim_final claimfinal "claimNum|checkNum|amount|Y or N|B for Batch"...
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let mut v = s.claim_open(f[0].parse().unwrap(), false).unwrap();
        let stamp = v.claim.sec_date_t_edit;
        let fl = s.claim_fields(&v);
        let mut c = match s.claim_finalize_start(&mut v, &fl, f.get(4) != Some(&"B")) {
            Ok(c) => c,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        let mut cf = s.check_fields(&c);
        cf.check_num = f[1].into();
        if f[2] != "-" {
            cf.amount = f[2].into();
        }
        match s.check_save(&mut c, &cf, false) {
            Ok(Some(_)) if f.get(3) == Some(&"Y") => {
                s.check_save(&mut c, &cf, true).unwrap();
            }
            Ok(Some(_)) => {
                s.check_cancel(&c, false).unwrap();
                println!("cancelled {a}");
                continue;
            }
            Ok(None) => {}
            Err(e) => {
                println!("refused check {a}: {}", e.0);
                continue;
            }
        }
        let only = c.only_claim;
        match s.check_batch_save(&mut c, only) {
            Ok(sec) => {
                if let Some(m) = sec {
                    println!("secondary list: {}", m.replace("\r\n", " / "));
                }
                s.claim_finalize_done(&mut v, stamp).unwrap();
                println!("finalized {a}");
            }
            Err(e) => {
                s.check_cancel(&c, true).unwrap();
                println!("batch refused, cancelled {a}: {}", e.0);
            }
        }
    }
}
