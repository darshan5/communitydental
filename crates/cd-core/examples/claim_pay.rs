//! By Procedure on cdtest (to compare with the reference program):
//! claim_pay claimpay "claimNum|inspay,..|writeoff,..|answers|W or N"...
use cd_core::claims::{ClaimSave, PaySave};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let answers: Vec<bool> = f.get(3).unwrap_or(&"").chars().map(|c| c == 'Y').collect();
        let mut k = 0;
        let mut next = || {
            let y = answers.get(k).copied().unwrap_or(false);
            k += 1;
            y
        };
        let mut v = s.claim_open(f[0].parse().unwrap(), false).unwrap();
        let mut lines = match s.claim_pay_by_proc(&v, &[]) {
            Ok(l) => l,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        if f[1] != "-" {
            for (i, x) in f[1].split(',').enumerate() {
                lines[i].ins_pay = x.into();
            }
        }
        if f[2] != "-" {
            for (i, x) in f[2].split(',').enumerate() {
                lines[i].write_off = x.into();
            }
        }
        let mut ok = false;
        let r = loop {
            match s.claim_pay_save(&mut v, &mut lines, ok) {
                Ok(PaySave::AskCredits(_)) => {
                    if !next() {
                        break Err("asked credits, no".to_string());
                    }
                    ok = true;
                }
                Ok(PaySave::AskAllowed(_)) => break Err("asked to save allowed amounts".to_string()),
                Ok(PaySave::Done { not_all_received }) => break Ok(not_all_received),
                Err(e) => break Err(e.0),
            }
        };
        let not_all = match r {
            Ok(n) => n,
            Err(e) => {
                println!("refused {a}: {e}");
                continue;
            }
        };
        if not_all && next() {
            s.claim_mark_all_received(&mut v).unwrap();
        }
        let mut fl = s.claim_fields(&v);
        fl.status = "R".into();
        if fl.date_received.is_empty() {
            fl.date_received = cd_core::format::short_date(chrono::Local::now().date_naive());
        }
        let mut answered = vec![];
        let saved = loop {
            match s.claim_save_as(&mut v, &fl, &answered, true) {
                Ok(ClaimSave::Done) => break true,
                Ok(ClaimSave::Ask(q)) => {
                    if !next() {
                        break false;
                    }
                    answered.push(q);
                }
                Err(e) => {
                    println!("refused save {a}: {}", e.0);
                    break false;
                }
            }
        };
        if saved {
            s.claim_received_followup(&v, f.get(4) == Some(&"W")).unwrap();
            println!("paid {a}");
        }
    }
}
