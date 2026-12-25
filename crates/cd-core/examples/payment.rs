//! The payment window's charges and splits on cdtest, printed as the reference program's payinit mode prints them:
//! payment payinit pat:amount[:payNum]...
use cd_core::payment::PayKind;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("mode");
    if mode == "planselect" {
        // Read-only: FormPaySplitEdit's FormPayPlanSelect grid for a patient (PayPlans.GetForPatNum, no insurance plans).
        for a in args {
            let plans = s.split_plan_choices(a.parse().unwrap()).unwrap();
            for r in s.pay_plan_select_rows(&plans).unwrap() {
                println!("P|{}|{}", r.pay_plan_num, r.cells.join("\t"));
            }
        }
        return;
    }
    if mode != "payinit" {
        for a in args {
            let f: Vec<&str> = a.split(':').collect();
            if let Err(e) = write_mode(&mut s, &mode, &f) {
                println!("refused {a}: {}", e.0);
            }
        }
        return;
    }
    for a in args {
        let f: Vec<&str> = a.split(':').collect();
        let pat: i64 = f[0].parse().unwrap();
        let amount: f64 = f[1].parse().unwrap();
        let pay_num: i64 = f.get(2).map_or(0, |x| x.parse().unwrap());
        let payment = if pay_num == 0 {
            cd_model::Payment { pay_date: s.today(), pat_num: pat, pay_amt: amount, ..Default::default() }
        } else {
            s.db.select_one::<cd_model::Payment>(pay_num).unwrap().unwrap()
        };
        let first: Vec<cd_core::payment::PayFirst> = f.get(3).filter(|x| !x.is_empty()).map_or(vec![], |x| x.split('+').map(|n| cd_core::payment::PayFirst::Proc(n.parse().unwrap())).collect());
        let init = match s.payment_init(pat, &payment, pay_num == 0, &first) {
            Ok(i) => i,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        let key = format!("{pat}:{}:{pay_num}{}", f[1], f.get(3).filter(|x| !x.is_empty()).map_or(String::new(), |x| format!(":{x}")));
        for e in &init.entries {
            let t = match e.kind {
                PayKind::Proc(_) => "Procedure",
                PayKind::Adj(_) => "Adjustment",
                PayKind::Faux(_) => "FauxAccountEntry",
            };
            println!("{key}|E|{t}|{}|{}|{}|{}|{}|{:.4}|{:.4}|{:.4}", e.pri_key, e.pat_num, e.prov_num, e.clinic_num, e.date.format("%Y-%m-%d"), e.amount_original, e.amount_available, e.amount_end);
        }
        for sp in &init.splits {
            println!("{key}|S|{}|{}|{}|{}|{}|{}|{}|{:.4}", sp.split_num, sp.pat_num, sp.prov_num, sp.clinic_num, sp.proc_num, sp.adj_num, sp.unearned_type, sp.split_amt);
        }
    }
}

/// The deposit account box: ACCTCLICK=Y clicks the payment type (the combo replaces the text box), ACCTIDX picks
/// the combo's row, ACCTNONE=Y leaves no account (neither box).
fn acct_env(s: &mut cd_core::Session, form: &mut cd_core::payment::PaymentForm) -> cd_core::Result<()> {
    if std::env::var("ACCTCLICK").as_deref() == Ok("Y") {
        let t = form.pay_type;
        s.payment_deposit_accounts(form, t)?;
    }
    if let Ok(i) = std::env::var("ACCTIDX") {
        form.deposit_sel = Some(i.parse().unwrap());
    }
    if std::env::var("ACCTNONE").as_deref() == Ok("Y") {
        form.deposit_text = None;
        form.deposit_accounts = None;
        form.deposit_sel = None;
    }
    println!("A|{}|{}", form.deposit_text.clone().unwrap_or_else(|| "-".into()), form.deposit_accounts.as_ref().map_or("-".into(), |l| l.iter().map(|x| format!("{}={}", x.0, x.1)).collect::<Vec<_>>().join(",")));
    Ok(())
}

fn write_mode(s: &mut cd_core::Session, mode: &str, f: &[&str]) -> cd_core::Result<()> {
    use cd_core::payment::{PayInput, PaySave};
    let answer_all = |s: &mut cd_core::Session, form: &mut cd_core::payment::PaymentForm, inp: &PayInput| -> cd_core::Result<()> {
        let mut answered = vec![];
        loop {
            match s.payment_save(form, inp, &answered)? {
                PaySave::Saved => return Ok(()),
                PaySave::Ask(cd_core::payment::PayQuestion::AllocateFamily) if std::env::var("ALLOC").as_deref() == Ok("N") => answered.push(cd_core::payment::PayQuestion::AllocateFamilyDeclined),
                PaySave::Ask(cd_core::payment::PayQuestion::ChoosePlan) => {
                    // FormPayPlanSelect with None: the grid, then PLANPICK (a plan number, 0 for None, or cancel).
                    println!("Q|Attach to payment plan?");
                    for r in s.payment_plan_choices(form)? {
                        println!("P|{}|{}", r.pay_plan_num, r.cells.join("\t"));
                    }
                    match std::env::var("PLANPICK").unwrap_or_default().as_str() {
                        "cancel" | "" => {
                            println!("R|cancel");
                            return Ok(());
                        }
                        n => answered.push(cd_core::payment::PayQuestion::PlanPicked(n.parse().unwrap())),
                    }
                }
                PaySave::Ask(cd_core::payment::PayQuestion::DynamicOverpaid) => {
                    // DYNOVER=Y pays on principal, N makes a prepayment, anything else cancels.
                    println!("Q|Payment Plan Overpayment Detected");
                    match std::env::var("DYNOVER").unwrap_or_default().as_str() {
                        "Y" => answered.push(cd_core::payment::PayQuestion::DynamicOverpaid),
                        "N" => answered.push(cd_core::payment::PayQuestion::DynamicOverpaidPrepay),
                        _ => {
                            println!("R|cancel");
                            return Ok(());
                        }
                    }
                }
                PaySave::Ask(q) => answered.push(q),
            }
        }
    };
    match mode {
        "paynew" | "paycancel" => {
            let pat: i64 = f[0].parse().unwrap();
            let first: Vec<cd_core::payment::PayFirst> = f.get(4).filter(|x| !x.is_empty()).map_or(vec![], |x| x.split('+').map(|n| cd_core::payment::PayFirst::Proc(n.parse().unwrap())).collect());
            let mut form = s.new_payment(pat, f[1].parse().unwrap(), first)?;
            if mode == "paycancel" {
                return s.payment_cancel(&form);
            }
            if let Some(procs) = f.get(3).filter(|x| !x.is_empty()) {
                let all: Vec<usize> = (0..form.splits.len()).collect();
                s.payment_delete_splits(&mut form, &all)?;
                let nums: Vec<i64> = procs.split('+').map(|x| x.parse().unwrap()).collect();
                let sel: Vec<usize> = nums.iter().map(|n| form.entries.iter().position(|e| matches!(e.kind, cd_core::payment::PayKind::Proc(_)) && e.proc_num == *n).unwrap()).collect();
                s.payment_pay(&mut form, &sel, f[1])?;
            }
            let inp = PayInput { date: cd_core::format::short_date(s.today()), amount: f[1].into(), check_num: String::new(), bank_branch: String::new(), note: f[2].into(), pay_type: Some(0) };
            acct_env(s, &mut form)?;
            answer_all(s, &mut form, &inp)
        }
        "paypartial" => {
            // pat:amount:note:spec — the suggested splits deleted, then Add Partial of the whole amount on one charge:
            // C<payPlanChargeNum> (its principal entry) or P<procNum>; then Save.
            let pat: i64 = f[0].parse().unwrap();
            let amount: f64 = f[1].parse().unwrap();
            let mut form = s.new_payment(pat, amount, vec![])?;
            let all: Vec<usize> = (0..form.splits.len()).collect();
            s.payment_delete_splits(&mut form, &all)?;
            s.payment_reinit(&mut form, true)?;
            let key: i64 = f[3][1..].parse().unwrap();
            let i = if f[3].starts_with('C') {
                form.entries.iter().position(|e| e.faux().is_some() && e.pay_plan_charge_num == key && e.pay_plan_debit_type == cd_model::PayPlanDebitTypes::Principal).unwrap()
            } else {
                form.entries.iter().position(|e| matches!(e.kind, cd_core::payment::PayKind::Proc(_)) && e.proc_num == key).unwrap()
            };
            s.payment_partial(&mut form, &[i], amount)?;
            for sp in &form.splits {
                println!("S|{}|{}|{}|{}|{}|{}|{}|{}|{:.2}", sp.pat_num, sp.prov_num, sp.proc_num, sp.adj_num, sp.unearned_type, sp.pay_plan_num, sp.pay_plan_charge_num, sp.pay_plan_debit_type.0, sp.split_amt);
            }
            let inp = PayInput { date: cd_core::format::short_date(s.today()), amount: f[1].into(), check_num: String::new(), bank_branch: String::new(), note: f[2].into(), pay_type: Some(0) };
            acct_env(s, &mut form)?;
            answer_all(s, &mut form, &inp)
        }
        "payedit" => {
            let mut form = s.open_payment(f[0].parse().unwrap(), f[1].parse().unwrap())?;
            let all: Vec<usize> = (0..form.splits.len()).collect();
            s.payment_delete_splits(&mut form, &all)?;
            let inp = PayInput {
                date: cd_core::format::short_date(form.payment.pay_date),
                amount: f[2].into(),
                check_num: form.payment.check_num.clone(),
                bank_branch: form.payment.bank_branch.clone(),
                note: form.payment.pay_note.clone(),
                pay_type: form.pay_type,
            };
            acct_env(s, &mut form)?;
            answer_all(s, &mut form, &inp)
        }
        "paydel" => {
            let p = s.db.select_one::<cd_model::Payment>(f[0].parse().unwrap())?.unwrap();
            let form = s.open_payment(p.pay_num, p.pat_num)?;
            s.payment_delete(&form)
        }
        _ => panic!("unknown mode"),
    }
}
