//! For comparing with 24.3 (scripts/oracle/ClaimMoreRef.cs): making claims with the NoBillIns notice, the $0 procedure
//! question and the missing data check; Delete on a claim attached to an ERA; saving allowed amounts to the allowed
//! fee schedule. Modes as the reference: create "pat|procs|answers", delete "claimNum", allowed "claimNum|proc=amt,..".
use cd_core::claims::ClaimsCreated;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap();
    for a in args {
        let f: Vec<&str> = a.split('|').collect();
        match mode.as_str() {
            "create" => {
                let pat: i64 = f[0].parse().unwrap();
                let procs: Vec<i64> = if f[1] == "-" { vec![] } else { f[1].split(',').map(|n| n.parse().unwrap()).collect() };
                let given: Vec<bool> = f.get(2).map_or(vec![], |x| x.chars().map(|c| c == 'Y').collect());
                // Asked one at a time, as the window asks: each question printed, then answered from the list.
                let mut answers: Vec<bool> = vec![];
                loop {
                    match s.claims_create_answered(pat, &procs, false, &answers) {
                        Ok(ClaimsCreated::Ask { question, notices }) => {
                            if answers.is_empty() {
                                for n in &notices {
                                    println!("MSG {}", n.replace("\r\n", " / "));
                                }
                            }
                            println!("ASK {question}");
                            answers.push(given.get(answers.len()).copied().unwrap_or(false));
                        }
                        Ok(ClaimsCreated::Made { made, notices, .. }) => {
                            if answers.is_empty() {
                                for n in &notices {
                                    println!("MSG {}", n.replace("\r\n", " / "));
                                }
                            }
                            println!("CREATED {}", made.len());
                            break;
                        }
                        Ok(ClaimsCreated::Failed { error, notices }) => {
                            if answers.is_empty() {
                                for n in &notices {
                                    println!("MSG {}", n.replace("\r\n", " / "));
                                }
                            }
                            println!("MSG {error}");
                            println!("CREATED 0");
                            break;
                        }
                        Err(e) => {
                            println!("MSG {}", e.0);
                            println!("CREATED 0");
                            break;
                        }
                    }
                }
            }
            "delete" => {
                let n: i64 = f[0].parse().unwrap();
                let mut v = s.claim_open(n, false).unwrap();
                let fields = s.claim_fields(&v);
                println!("ATTACHES {}", if s.claim_era_attached(n).unwrap() { 1 } else { 0 });
                match s.claim_delete(&mut v, &fields) {
                    Ok(()) => println!("DELETED"),
                    Err(e) => println!("MSG {}", e.0),
                }
            }
            "allowed" => {
                let n: i64 = f[0].parse().unwrap();
                let amounts: Vec<(i64, f64)> = f[1]
                    .split(',')
                    .map(|kv| {
                        let (p, a) = kv.split_once('=').unwrap();
                        (p.parse().unwrap(), a.parse().unwrap())
                    })
                    .collect();
                match s.claim_allowed_fees_save(n, &amounts) {
                    Ok(()) => println!("SAVED"),
                    Err(e) => println!("MSG {}", e.0),
                }
            }
            _ => panic!("mode"),
        }
    }
}
