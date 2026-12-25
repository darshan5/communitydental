//! Old (non-dynamic) patient payment plans on cdtest, to compare with the reference program PatPlanRef:
//! pat_plan grid|save|close|delete <payPlanNum> [guarantor]
use cd_core::pay_plans::{PayPlanQuestion, RowTag};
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
        "delete" => match s.pay_plan_delete(&v, &f) {
            Ok(()) => println!("DELETED"),
            Err(e) => println!("MSG|{}", e.0),
        },
        _ => {}
    }
}
