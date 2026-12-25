//! The payment window on test families of our own: the Pay Split window's "Attached to Payment Plan" with two plans
//! (FormPayPlanSelect), "Is from another family" (Select Patient picks the patient, the plan box then stays off,
//! and the saved split belongs to that patient), and Save without splits under Don't Enforce asking which plan to
//! attach (None). Everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-pay-more");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    h
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}
fn press(h: &mut Ui, label: &str) {
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}

struct Guard {
    rigorous: String,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let rigorous = d.pref("RigorousAccounting").unwrap().unwrap_or_default();
        let g = Guard { rigorous };
        g.clean();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate,EstBalance) VALUES \
             (9926,'Zzpaykit','Gus',9926,0,1,39,'1980-01-01',100),(9927,'Zzpaykit','Hal',9926,0,1,39,'2010-01-01',0),(9928,'Zzpaykitother','Ivy',9928,0,1,39,'1975-01-01',0)",
            "INSERT INTO payplan (PayPlanNum,PatNum,Guarantor,PayPlanDate,APR,Note,PlanNum,CompletedAmt,IsClosed,Signature,PlanCategory,DatePayPlanStart,DateInterestStart,SecurityHash) VALUES \
             (8926,9926,9926,'2026-03-01',0,'',0,200,0,'',0,'2026-03-01','0001-01-01',''),(8927,9927,9926,'2026-06-01',0,'',0,100,0,'',0,'2026-06-01','0001-01-01','')",
            "INSERT INTO payplancharge (PayPlanChargeNum,PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,Interest,Note,ProvNum,ChargeType,ProcNum,SecDateTEntry) VALUES \
             (8930,8926,9926,9926,'2026-04-01',100,0,'',1,0,0,NOW()),(8931,8926,9926,9926,'2026-03-01',200,0,'',1,1,0,NOW()),\
             (8932,8927,9926,9927,'2026-07-01',100,0,'',1,0,0,NOW()),(8933,8927,9926,9927,'2026-06-01',100,0,'',1,1,0,NOW())",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        let pays: Vec<String> = d.rows("SELECT PayNum FROM payment WHERE PatNum IN (9926,9927,9928)", ()).unwrap().iter().map(|r| r[0].as_i64().to_string()).collect();
        let pays = if pays.is_empty() { "0".to_string() } else { pays.join(",") };
        for sql in [
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN (9926,9927,9928)".to_string(),
            format!("DELETE FROM paysplit WHERE PayNum IN ({pays}) OR PatNum IN (9926,9927,9928)"),
            format!("DELETE FROM payment WHERE PayNum IN ({pays})"),
            "DELETE FROM payplancharge WHERE PayPlanChargeNum IN (8930,8931,8932,8933)".into(),
            "DELETE FROM payplan WHERE PayPlanNum IN (8926,8927)".into(),
            "DELETE FROM patientnote WHERE PatNum IN (9926,9927,9928)".into(),
            "DELETE FROM patient WHERE PatNum IN (9926,9927,9928)".into(),
        ] {
            let _ = d.execute(&sql, ());
        }
        let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'RigorousAccounting'", (self.rigorous.clone(),));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn split_plan_choice_other_family_and_plan_question() {
    // Changes RigorousAccounting: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(9926).unwrap();
    press(&mut h, "Account");
    main(&mut h).account.as_mut().unwrap().selected.clear();
    press(&mut h, "Payment");
    main(&mut h).pay_amount.as_mut().unwrap().amount = "10".into();
    press(&mut h, "OK");
    press(&mut h, "Delete All");
    press(&mut h, "Add Manual");
    assert!(h.query_by_label("Edit Payment Split").is_some(), "the Pay Split window opens");
    // Two plans for the guarantor: FormPayPlanSelect lists them, OK attaches the first (its oldest due charge).
    h.get_by_role_and_label(Role::CheckBox, "Attached to Payment Plan").click();
    h.run_steps(4);
    {
        let w = &main(&mut h).payment.as_ref().unwrap().split.as_ref().unwrap().0;
        let pick = w.plan_pick.as_ref().expect("FormPayPlanSelect");
        // PayPlans.GetForPatNum has no ORDER BY: the rows come in the table's order.
        let mut nums: Vec<i64> = pick.rows.iter().map(|r| r.pay_plan_num).collect();
        nums.sort();
        assert_eq!(nums, vec![8926, 8927]);
        let r = pick.rows.iter().find(|r| r.pay_plan_num == 8926).unwrap();
        assert_eq!(r.cells[1..].to_vec(), vec!["Zzpaykit, Gus", "None", "100.00", "100.00", "100.00", "X"]);
    }
    // Pick plan 8926 (whichever row it is) and OK.
    {
        let w = &mut main(&mut h).payment.as_mut().unwrap().split.as_mut().unwrap().0;
        let pick = w.plan_pick.as_mut().unwrap();
        pick.sel = pick.rows.iter().position(|r| r.pay_plan_num == 8926);
    }
    press(&mut h, "OK");
    {
        let e = &main(&mut h).payment.as_ref().unwrap().split.as_ref().unwrap().0.edit;
        // GetDueForPayPlan returns credits too: the plan's credit dated before the first debit is the oldest "due".
        assert_eq!((e.split.pay_plan_num, e.split.pay_plan_charge_num), (8926, 8931));
    }
    h.get_by_role_and_label(Role::CheckBox, "Attached to Payment Plan").click();
    h.run_steps(4);
    // Is from another family: Select Patient opens; the patient picked there becomes the split's.
    h.get_by_role_and_label(Role::CheckBox, "Is from another family").click();
    h.run_steps(4);
    assert!(main(&mut h).find.is_some(), "Select Patient opens");
    main(&mut h).find = None;
    main(&mut h).pick_for = None;
    main(&mut h).split_other_fam_picked(9928).unwrap();
    h.run_steps(4);
    {
        let e = &main(&mut h).payment.as_ref().unwrap().split.as_ref().unwrap().0.edit;
        assert!(e.other_fam);
        assert_eq!((e.split.pat_num, e.other_fam_name.as_str(), e.split.pay_plan_num), (9928, "Zzpaykitother, Ivy", 0));
    }
    // The plan box goes back off without a message while the split is for another family.
    h.get_by_role_and_label(Role::CheckBox, "Attached to Payment Plan").click();
    h.run_steps(4);
    {
        let w = &main(&mut h).payment.as_ref().unwrap().split.as_ref().unwrap().0;
        assert!(w.plan_pick.is_none() && w.error.is_none() && w.edit.split.pay_plan_num == 0);
    }
    main(&mut h).payment.as_mut().unwrap().split.as_mut().unwrap().0.amount = "10".into();
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    let pay_num = {
        let w = main(&mut h).payment.as_ref().unwrap();
        assert!(w.split.is_none(), "split saved: {:?}", w.split.as_ref().and_then(|x| x.0.error.clone()));
        w.form.payment.pay_num
    };
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).payment.is_none(), "payment saved: {:?}", main(&mut h).payment.as_ref().and_then(|w| w.error.clone()));
    let splits = main(&mut h).session.db.select::<cd_model::PaySplit>("WHERE PayNum = ?", (pay_num,)).unwrap();
    assert_eq!(splits.iter().map(|s| (s.pat_num, s.split_amt, s.pay_plan_num)).collect::<Vec<_>>(), vec![(9928, 10.0, 0)]);

    // Don't Enforce: Save without splits asks which plan (with None); None makes one unattached split.
    main(&mut h).session.db.execute("UPDATE preference SET ValueString = '2' WHERE PrefName = 'RigorousAccounting'", ()).unwrap();
    main(&mut h).select_patient_num(9926).unwrap();
    press(&mut h, "Account");
    main(&mut h).account.as_mut().unwrap().selected.clear();
    press(&mut h, "Payment");
    main(&mut h).pay_amount.as_mut().unwrap().amount = "25".into();
    press(&mut h, "OK");
    if !main(&mut h).payment.as_ref().unwrap().form.splits.is_empty() {
        press(&mut h, "Delete All");
    }
    let pay_num = main(&mut h).payment.as_ref().unwrap().form.payment.pay_num;
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    // "Apply part of payment to other family members?" comes first when the payment is more than the patient owes.
    if main(&mut h).payment.as_ref().unwrap().question.is_some() {
        press(&mut h, "No");
    }
    {
        let w = main(&mut h).payment.as_ref().expect("the payment window stays open");
        let pick = w.plan_pick.as_ref().unwrap_or_else(|| panic!("Attach to payment plan? question={:?} error={:?} splits={}", w.question, w.error, w.form.splits.len()));
        assert!(pick.include_none);
        // GetValidPlansNoIns orders the guarantor's open plans by date.
        assert_eq!(pick.rows.iter().map(|r| r.pay_plan_num).collect::<Vec<_>>(), vec![8926, 8927]);
    }
    press(&mut h, "None");
    assert!(main(&mut h).payment.is_none(), "payment saved: {:?}", main(&mut h).payment.as_ref().and_then(|w| w.error.clone()));
    let splits = main(&mut h).session.db.select::<cd_model::PaySplit>("WHERE PayNum = ?", (pay_num,)).unwrap();
    assert_eq!(splits.iter().map(|s| (s.pat_num, s.split_amt, s.pay_plan_num)).collect::<Vec<_>>(), vec![(9926, 25.0, 0)]);
}

/// Patient 9929 and an Automatic Payment Entry (Check into Checking Account or Cash Box, income to account 9), put
/// back afterwards with every payment, transaction and entry the test made.
struct AcctGuard {
    income: String,
}
impl AcctGuard {
    fn new() -> AcctGuard {
        let mut d = Db::connect(&settings()).unwrap();
        let income = d.pref("AccountingCashIncomeAccount").unwrap().unwrap_or_default();
        let g = AcctGuard { income };
        g.clean();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9929,'Zzpayacct','Joe',9929,0,1,39,'1980-01-01')",
            "INSERT INTO accountingautopay (AccountingAutoPayNum,PayType,PickList) VALUES (9929,69,'1,2')",
            "UPDATE preference SET ValueString='9' WHERE PrefName='AccountingCashIncomeAccount'",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE j FROM journalentry j JOIN transaction t ON t.TransactionNum = j.TransactionNum JOIN payment p ON p.PayNum = t.PayNum WHERE p.PatNum = 9929",
            "DELETE t FROM transaction t JOIN payment p ON p.PayNum = t.PayNum WHERE p.PatNum = 9929",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = 9929",
            "DELETE FROM paysplit WHERE PatNum = 9929",
            "DELETE FROM payment WHERE PatNum = 9929",
            "DELETE FROM accountingautopay WHERE AccountingAutoPayNum = 9929",
            "DELETE FROM patientnote WHERE PatNum = 9929",
            "DELETE FROM patient WHERE PatNum = 9929",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'AccountingCashIncomeAccount'", (self.income.clone(),));
    }
}
impl Drop for AcctGuard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn payment_with_accounting_link_saved_edited_and_deleted() {
    // Changes AccountingCashIncomeAccount: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = AcctGuard::new();
    let mut h = started();
    main(&mut h).select_patient_num(9929).unwrap();
    press(&mut h, "Account");
    main(&mut h).account.as_mut().unwrap().selected.clear();
    press(&mut h, "Payment");
    main(&mut h).pay_amount.as_mut().unwrap().amount = "25".into();
    press(&mut h, "OK");
    // A new Check payment: the deposit accounts of its Automatic Payment Entry, the first chosen.
    {
        let f = &main(&mut h).payment.as_ref().unwrap().form;
        assert_eq!(f.deposit_accounts.as_ref().unwrap().iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), vec!["Checking Account", "Cash Box"]);
        assert_eq!(f.deposit_sel, Some(0));
    }
    assert!(h.query_by_label("Pay into Account").is_some());
    main(&mut h).payment.as_mut().unwrap().form.deposit_sel = Some(1);
    let pay_num = main(&mut h).payment.as_ref().unwrap().form.payment.pay_num;
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).payment.is_none(), "payment saved: {:?}", main(&mut h).payment.as_ref().and_then(|w| w.error.clone()));
    let db = &mut main(&mut h).session.db;
    let trans = db.select::<cd_model::Transaction>("WHERE PayNum = ?", (pay_num,)).unwrap();
    assert_eq!(trans.len(), 1);
    let je = db.select::<cd_model::JournalEntry>("WHERE TransactionNum = ? ORDER BY JournalEntryNum", (trans[0].transaction_num,)).unwrap();
    assert_eq!(
        je.iter().map(|j| (j.account_num, j.debit_amt, j.credit_amt, j.memo.as_str(), j.splits.as_str(), j.check_number.as_str())).collect::<Vec<_>>(),
        vec![(2, 25.0, 0.0, "Payment - Joe Zzpayacct", "Patient Fee Income", "DEP"), (9, 0.0, 25.0, "Payment - Joe Zzpayacct", "Cash Box", "DEP")]
    );
    // Reopened: the linked entry shows as text; a new amount changes both entries.
    let mut f = main(&mut h).session.open_payment(pay_num, 9929).unwrap();
    assert!(f.deposit_text.as_deref().unwrap().ends_with("$25.00"), "{:?}", f.deposit_text);
    let all: Vec<usize> = (0..f.splits.len()).collect();
    main(&mut h).session.payment_delete_splits(&mut f, &all).unwrap();
    let inp = cd_core::payment::PayInput { date: cd_core::format::short_date(f.payment.pay_date), amount: "40".into(), check_num: String::new(), bank_branch: String::new(), note: String::new(), pay_type: f.pay_type };
    let mut answered = vec![];
    while let cd_core::payment::PaySave::Ask(q) = main(&mut h).session.payment_save(&mut f, &inp, &answered).unwrap() {
        answered.push(q);
    }
    let amounts: Vec<(f64, f64)> = main(&mut h).session.db.select::<cd_model::JournalEntry>("WHERE TransactionNum = ? ORDER BY JournalEntryNum", (trans[0].transaction_num,)).unwrap().iter().map(|j| (j.debit_amt, j.credit_amt)).collect();
    assert_eq!(amounts, vec![(40.0, 0.0), (0.0, 40.0)]);
    // Delete: the transaction (less than two days old, not reconciled) goes with the payment.
    let f = main(&mut h).session.open_payment(pay_num, 9929).unwrap();
    main(&mut h).session.payment_delete(&f).unwrap();
    let left = main(&mut h).session.db.rows("SELECT COUNT(*) FROM transaction WHERE TransactionNum = ?", (trans[0].transaction_num,)).unwrap()[0][0].as_i64();
    assert_eq!(left, 0);
}
