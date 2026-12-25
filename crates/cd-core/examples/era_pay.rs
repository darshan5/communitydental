//! Entering payments from ERAs on cdtest, with the same modes and output as X835Ref.exe's:
//! pay <etransNum> <row> <payPlan|-> <edits|->, auto <etransNum>, batch <etransNum>.
use cd_core::era_pay::{EraBatch, EraClaimOpen, EraPayAnswers, EraPaySave, PayLine};
use cd_core::{auth, open};
use cd_db::Settings;

fn f(x: f64) -> String {
    format!("{x:.2}")
}

fn tf(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

fn print_lines(lines: &[PayLine]) {
    for (i, l) in lines.iter().enumerate() {
        let c = &l.cp;
        let num = if c.claim_proc_num == 0 {
            "0".to_string()
        } else if c.claim_proc_num > 999000 {
            "N".into()
        } else {
            c.claim_proc_num.to_string()
        };
        println!(
            "LINE {i} num={num} proc={} status={} fee={} ded={} allowed={} ins={} est={} wo={} plan={} new={} codes={} rem={}",
            c.proc_num,
            c.status.0,
            f(c.fee_billed),
            f(c.ded_applied),
            f(c.allowed_override),
            f(c.ins_pay_amt),
            f(c.ins_pay_est),
            f(c.write_off),
            c.pay_plan_num,
            tf(l.is_new),
            c.claim_adj_reason_codes,
            c.remarks.replace("\r\n", "~")
        );
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "pay" => {
            let mut v = s.era_view_open(a[1].parse().unwrap()).unwrap();
            let row: usize = a[2].parse().unwrap();
            let (o, notice) = s.era_claim_open(&mut v, row).unwrap();
            if let Some(n) = notice {
                println!("MSG {n}");
            }
            let (claim_num, supp, plans, single) = match o {
                EraClaimOpen::NoClaim => {
                    println!("NOCLAIM");
                    return;
                }
                EraClaimOpen::Claim(n) => {
                    println!("PROCESSED {n}");
                    return;
                }
                EraClaimOpen::Eob => {
                    println!("EOB");
                    return;
                }
                EraClaimOpen::Pay { claim_num, supplemental, pay_plans, single_pay_plan } => (claim_num, supplemental, pay_plans, single_pay_plan),
            };
            let count = if single != 0 { 1 } else { plans.len() };
            println!("OPEN claim={claim_num} supp={} plans={count}", tf(supp));
            let pay_plan = if single != 0 { single } else if plans.len() > 1 && a[3] != "-" { a[3].parse().unwrap() } else { 0 };
            let mut p = s.era_pay_start(&v, row, claim_num, pay_plan).unwrap();
            print_lines(&p.lines);
            if a[4] != "-" {
                for e in a[4].split(';') {
                    let (k, val) = e.split_once('=').unwrap();
                    let (i, col) = k.split_once(':').unwrap();
                    let i: usize = i.parse().unwrap();
                    let c = ["ded", "allowed", "ins", "wo", "rem"].iter().position(|x| *x == col).unwrap();
                    p.cells[i][c] = val.to_string();
                }
            }
            let mut ans = EraPayAnswers { credits_ok: true, totals_ok: false, allowed: Some(false) };
            loop {
                match s.era_pay_save(&v, &mut p, ans) {
                    Err(e) => {
                        println!("MSG {}", e.0);
                        return;
                    }
                    Ok(EraPaySave::AskTotals) => {
                        println!("ASK totals");
                        ans.totals_ok = true;
                    }
                    Ok(EraPaySave::AskCredits(_)) => ans.credits_ok = true,
                    Ok(EraPaySave::AskAllowed(_)) => ans.allowed = Some(false),
                    Ok(EraPaySave::Done { secondaries }) => {
                        if s.has_permission(cd_model::EnumPermType::ClaimSend).unwrap() && s.db.pref("PromptForSecondaryClaim").unwrap().as_deref() == Some("1") {
                            println!("SECONDARIES {}", secondaries.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
                        }
                        println!("SAVED");
                        return;
                    }
                }
            }
        }
        "auto" => {
            let mut v = s.era_view_open(a[1].parse().unwrap()).unwrap();
            match s.era_auto_process_button(&mut v) {
                Err(e) => println!("MSG {}", e.0),
                Ok((msg, status)) => {
                    println!("STATUS {}", status.name());
                    println!("MSG {}", msg.replace("\r\n", "~"));
                    println!("NOTE {}", v.note.replace("\r\n", "~"));
                }
            }
        }
        "batch" => {
            let mut v = s.era_view_open(a[1].parse().unwrap()).unwrap();
            match s.era_batch(&mut v, Some(true)).unwrap() {
                EraBatch::AskPreauths => println!("ASK preauths"),
                EraBatch::Message(m) if m.is_empty() => {}
                EraBatch::Message(m) => {
                    if m.starts_with("One or more claims are not received") {
                        println!("MSG not received");
                    } else if m.starts_with("One or more claim procedures are set to the wrong status") {
                        println!("MSG wrong status");
                    } else {
                        println!("MSG {m}");
                    }
                }
                EraBatch::Check(c) => {
                    let cp = c.payment;
                    println!("CHECK True amt={} num={} carrier={} type={} partial={}", f(cp.check_amt), cp.check_num, cp.carrier_name, cp.pay_type, tf(cp.is_partial));
                }
            }
        }
        _ => eprintln!("usage"),
    }
}
