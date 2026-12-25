//! Old (non-dynamic) patient payment plans on cdtest, to compare with the reference program PatPlanRef:
//! pat_plan grid|save|close|delete <payPlanNum> [guarantor]; credits <payPlanNum> <steps>; recalc <payPlanNum> <prepay> <interest>
//! [box=value...]; adj <payPlanNum> <amount> <lineitem> (as PatPlanRef's modes)
use cd_core::pay_plans::more::{CreditOutcome, CreditsWindow, RecalcChoice};
use cd_core::pay_plans::{PayPlanFields, PayPlanQuestion, PayPlanView, RowTag};
use cd_core::{auth, open};
use cd_db::Settings;

fn dump(s: &mut cd_core::Session, v: &cd_core::pay_plans::PayPlanView, f: &mut cd_core::pay_plans::PayPlanFields) {
    let t = s.pay_plan_fill(v, f).unwrap();
    for r in &t.rows {
        let tag = match r.tag {
            RowTag::Charge(_) => "C",
            RowTag::Split(_) => "S",
            RowTag::Claim(_) => "D",
        };
        println!("R|{tag}|{}", r.cells.join("\t"));
    }
    let guar = s.pay_plan_guar_name(v).unwrap();
    for (k, x) in [
        ("textGuarantor", guar),
        ("textAmount", f.amount.clone()),
        ("textCompletedAmt", f.completed_amt.clone()),
        ("textTotalTxAmt", t.total_tx.clone()),
        ("textTotalCost", t.total_cost.clone()),
        ("textAmtPaid", format!("{:.2}", v.amt_paid)),
        ("textPrincPaid", t.princ_paid.clone()),
        ("textAccumulatedDue", t.accumulated_due.clone()),
        ("textPrincipal", t.principal.clone()),
        ("textInterest", t.interest.clone()),
        ("textDue", t.due.clone()),
        ("textPayment", t.payment.clone()),
        ("textAdjustment", t.adjustment.clone()),
        ("textBalance", t.balance.clone()),
        ("textDateFirstPay", f.date_first_pay.clone()),
    ] {
        println!("F|{k}|{x}");
    }
    println!("F|title|{}", if v.is_ins { "Insurance Payment Plan" } else { "Old Payment Plan" });
}


fn dump_credits(s: &mut cd_core::Session, w: &CreditsWindow) {
    let (shown, total) = s.pay_plan_credits_rows(w);
    for i in shown {
        println!("G|{}", cd_core::Session::pay_plan_credit_cells(&w.entries[i]).join("\t"));
    }
    println!("T|{total}");
}

fn rows_of(s: &cd_core::Session, w: &CreditsWindow, rows: &str) -> Vec<usize> {
    let (shown, _) = s.pay_plan_credits_rows(w);
    rows.split(',').filter(|r| !r.is_empty()).map(|r| shown[r.parse::<usize>().unwrap()]).collect()
}

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

fn save_plan(s: &mut cd_core::Session, v: &mut PayPlanView, f: &mut PayPlanFields) {
    match s.pay_plan_save(v, f, &[]) {
        Ok(Some(PayPlanQuestion::TxMismatch)) => {
            println!("ASK|{}", PayPlanQuestion::TxMismatch.text());
            match s.pay_plan_save(v, f, &[PayPlanQuestion::TxMismatch]) {
                Ok(_) => println!("SAVED"),
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        Ok(Some(q)) => println!("ASK|{}", q.text()),
        Ok(None) => println!("SAVED"),
        Err(e) => println!("MSG|{}", e.0),
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().collect();
    let mode = args[1].as_str();
    let num: i64 = args[2].parse().unwrap();
    let (mut v, mut f) = match s.pay_plan_open(num) {
        Ok(x) => x,
        Err(e) => {
            println!("MSG|{}", e.0);
            return;
        }
    };
    s.pay_plan_fill(&v, &mut f).unwrap();
    match mode {
        "grid" => dump(&mut s, &v, &mut f),
        "save" => {
            if let Some(g) = args.get(3) {
                match s.pay_plan_guar_check(&v, &f) {
                    Ok(()) => s.pay_plan_set_guar(&mut v, g.parse().unwrap()),
                    Err(e) => println!("MSG|{}", e.0),
                }
            }
            match s.pay_plan_save(&mut v, &mut f, &[]) {
                Ok(Some(PayPlanQuestion::TxMismatch)) => {
                    println!("ASK|{}", PayPlanQuestion::TxMismatch.text());
                    match s.pay_plan_save(&mut v, &mut f, &[PayPlanQuestion::TxMismatch]) {
                        Ok(_) => println!("SAVED"),
                        Err(e) => println!("MSG|{}", e.0),
                    }
                }
                Ok(Some(q)) => println!("ASK|{}", q.text()),
                Ok(None) => println!("SAVED"),
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        "close" => match s.pay_plan_close_pat_question(&v, &f) {
            Ok(q) => {
                println!("ASK|{q}");
                match s.pay_plan_close_pat(&mut v, &mut f) {
                    Ok(()) => println!("CLOSED"),
                    Err(e) => println!("MSG|{}", e.0),
                }
            }
            Err(e) => println!("MSG|{}", e.0),
        },
        "credits" => {
            let mut w = s.pay_plan_credits_open(&v, &f).unwrap();
            dump_credits(&mut s, &w);
            for step in args[3].split(';') {
                let a: Vec<&str> = step.split(':').collect();
                println!("STEP|{step}");
                match a[0] {
                    "implicit" => {
                        w.show_implicit = !w.show_implicit;
                        s.pay_plan_credits_fill(&mut w).unwrap();
                    }
                    "hide" => w.hide_unattached = !w.hide_unattached,
                    "sel" => {
                        let sel = rows_of(&s, &w, a[1]);
                        let b = s.pay_plan_credit_boxes(&w, &sel);
                        println!("B|{}|{}|{}|{}|{}|{}|{}", b.button, b.amt, b.date, b.code, b.note, tf(b.add_enabled), tf(b.delete_enabled));
                        continue;
                    }
                    "add" => {
                        let sel = rows_of(&s, &w, a[1]);
                        let b = s.pay_plan_credit_boxes(&w, &sel);
                        let pick = |x: &str, d: String| if x == "-" { d } else { x.to_string() };
                        let (amt, date, note) = (pick(a[2], b.amt), pick(a[3], b.date), pick(a[4], b.note));
                        match s.pay_plan_credit_add(&mut w, &sel, &amt, &date, &note, false) {
                            Ok(CreditOutcome::DoneWith(m)) => println!("MSG|{m}"),
                            Ok(_) => {}
                            Err(e) => println!("MSG|{}", e.0),
                        }
                    }
                    "addall" => {
                        let sel = rows_of(&s, &w, a[1]);
                        println!("ASK|Add a payment plan credit for each of the selected procedure's remaining amount?  Selected credits will be ignored.");
                        match s.pay_plan_credit_add(&mut w, &sel, "", "", "", true) {
                            Ok(CreditOutcome::DoneWith(m)) => println!("MSG|{m}"),
                            Ok(_) => {}
                            Err(e) => println!("MSG|{}", e.0),
                        }
                    }
                    "del" => {
                        let sel = rows_of(&s, &w, a[1]);
                        match s.pay_plan_credit_delete(&mut w, &sel, false) {
                            Err(e) => println!("MSG|{}", e.0),
                            Ok(_) => {
                                println!("ASK|Delete selected payment plan charges?");
                                s.pay_plan_credit_delete(&mut w, &sel, true).unwrap();
                            }
                        }
                    }
                    "save" => {
                        let ask = match s.pay_plan_credits_save(&w, &mut v, &mut f, false).unwrap() {
                            Err(q) => {
                                println!("ASK|{}", q.text());
                                s.pay_plan_credits_save(&w, &mut v, &mut f, true).unwrap().unwrap()
                            }
                            Ok(x) => x,
                        };
                        if ask {
                            println!("ASK|Change term Total Amount to match Total Tx Amount?");
                            s.pay_plan_credits_match_amount(&v, &mut f).unwrap();
                        }
                        dump(&mut s, &v, &mut f);
                        save_plan(&mut s, &mut v, &mut f);
                        return;
                    }
                    _ => {}
                }
                dump_credits(&mut s, &w);
            }
        }
        "recalc" => {
            for kv in &args[5..] {
                let (k, x) = kv.split_once('=').unwrap();
                let x = x.to_string();
                match k {
                    "textAPR" => f.apr = x,
                    "textPaymentCount" => f.pay_count = x,
                    "textPeriodPayment" => f.period_payment = x,
                    "textAmount" => f.amount = x,
                    "textDateInterestStart" => f.date_interest_start = x,
                    _ => panic!("box {k}"),
                }
            }
            if let Err(e) = s.pay_plan_recalc_check(&v, &mut f) {
                println!("MSG|{}", e.0);
                return;
            }
            let c = RecalcChoice { is_prepay: args[3] == "1", recalc_interest: args[4] == "1" };
            if let Err(e) = s.pay_plan_recalculate(&mut v, &mut f, c) {
                println!("MSG|{}", e.0);
            }
            dump(&mut s, &v, &mut f);
            println!("F|textNote|{}", f.note.replace("\r\n", "\\n"));
            save_plan(&mut s, &mut v, &mut f);
        }
        "adj" => {
            match s.pay_plan_adj_check(&v) {
                Err(e) => {
                    println!("MSG|{}", e.0);
                    return;
                }
                Ok(_) => {}
            }
            if let Err(e) = s.pay_plan_adj(&mut v, &mut f, &args[3], args[4] == "1") {
                println!("MSG|{}", e.0);
                return;
            }
            dump(&mut s, &v, &mut f);
            println!("F|textNote|{}", f.note.replace("\r\n", "\\n"));
            save_plan(&mut s, &mut v, &mut f);
        }
        "delete" => match s.pay_plan_delete(&v, &f) {
            Ok(()) => println!("DELETED"),
            Err(e) => println!("MSG|{}", e.0),
        },
        _ => {}
    }
}
