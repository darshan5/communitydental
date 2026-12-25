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
            "totalline" => {
                // PayAsTotal: the total line, its edit window's Save with these boxes, the lines marked received.
                let n: i64 = f[0].parse().unwrap();
                let pick: i64 = f[6].parse().unwrap();
                let mut v = s.claim_open(n, false).unwrap();
                let line = match s.claim_pay_as_total_start(&v) {
                    Ok(l) => l,
                    Err(e) if e.0 == cd_core::claims::INS_PAY_PLAN_PICK => {
                        println!("ASK payplan {}", s.claim_ins_pay_plans(&v).unwrap().len());
                        v.ins_pay_plan_pick = Some(pick);
                        s.claim_pay_as_total_start(&v).unwrap()
                    }
                    Err(e) => {
                        println!("MSG {}", e.0);
                        continue;
                    }
                };
                let e = cd_core::claims::TotalLineEdit {
                    date_cp: cd_core::format::short_date(line.date_cp),
                    prov: f[5].parse().unwrap(),
                    ded: f[1].into(),
                    ins_pay: f[2].into(),
                    write_off: f[3].into(),
                    remarks: f[4].into(),
                    tracking: line.claim_payment_tracking,
                };
                match s.claim_pay_as_total_save(&mut v, &line, &e) {
                    Ok(()) => println!("DONE"),
                    Err(e) => println!("MSG {}", e.0),
                }
            }
            "checknew" => {
                // Batch Insurance's Add, then the check window's Save with these boxes and the required fields answer.
                let mut c = s.check_new().unwrap();
                let mut fl = s.check_fields(&c);
                fl.carrier = f[0].into();
                fl.amount = f[1].into();
                fl.check_num = f[2].into();
                fl.date_issued = f[3].into();
                fl.deposit_date = f[4].into();
                fl.deposit_amount = f[5].into();
                fl.deposit_batch = f[6].into();
                fl.deposit_account = f[7].parse().unwrap();
                c.new_save_click();
                match s.check_save(&mut c, &fl, false) {
                    Ok(Some(q)) if q == cd_core::claims::CHECK_REQUIRED_QUESTION => {
                        println!("ASK Required fields are missing or incorrect.");
                        if f[8] != "Y" {
                            println!("STOP");
                            continue;
                        }
                        c.required_ok = true;
                        match s.check_save(&mut c, &fl, false) {
                            Ok(None) => println!("DONE"),
                            Ok(Some(q)) => println!("ASK {q}"),
                            Err(e) => println!("MSG {}", e.0),
                        }
                    }
                    Ok(None) => println!("DONE"),
                    Ok(Some(q)) => println!("ASK {q}"),
                    Err(e) => println!("MSG {}", e.0),
                }
            }
            "payplans" => {
                let n: i64 = f[0].parse().unwrap();
                let v = s.claim_open(n, false).unwrap();
                let rows = s.claim_ins_pay_plans(&v).unwrap();
                let count = s.claim_ins_pay_plan_count(&v).unwrap();
                println!("PLANS {count}");
                for r in rows {
                    println!("{}|{}", r.pay_plan_num, r.cells.join("|"));
                }
            }
            _ => panic!("mode"),
        }
    }
}
