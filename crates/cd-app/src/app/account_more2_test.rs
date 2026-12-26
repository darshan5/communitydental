//! The Account module's Payment Plans grid, Installment Plan window, Allocate Unearned and Quick Procs on cdtest, with
//! fixtures of our own (patients 9731-9733 named Zzacct, plan 9731, procedures 997731-997732, the unearned split 9733
//! on payment 9731, installment plan 1 on a family member). Everything the test adds, and what the windows write for
//! these patients, is removed afterwards.
use super::super::shell::{Main, Module};
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PATS: &str = "9731,9732,9733";

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: std::env::var("CD_TEST_DB").unwrap_or_else(|_| "cdtest".into()), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-acct-more2");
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
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

struct Guard;
impl Guard {
    fn new() -> Guard {
        let g = Guard;
        g.clean();
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9731,Guarantor=9731,LName='Zzacct',FName='Gary',SuperFamily=0,PriProv=1,ClinicNum=0,PatStatus=0,HasSignedTil=0,DateFirstVisit='0001-01-01'",
            "INSERT INTO patient SELECT * FROM kp",
            "UPDATE kp SET PatNum=9732,FName='Cara'",
            "INSERT INTO patient SELECT * FROM kp",
            "UPDATE kp SET PatNum=9733,Guarantor=9733,FName='Otto'",
            "INSERT INTO patient SELECT * FROM kp",
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,DateTP,DateEntryC,ProcFee,ProcStatus,ProvNum,CodeNum,UnitQty) VALUES (997731,9732,'2026-11-01','2026-11-01','2026-11-01',100,2,1,25,1),(997732,9731,'2026-11-02','2026-11-02','2026-11-02',60,2,2,30,1)",
            "INSERT INTO payplan (PayPlanNum,PatNum,Guarantor,PayPlanDate,APR,PlanNum,IsClosed,PlanCategory,IsDynamic,DatePayPlanStart,PayAmt,ChargeFrequency,DateInterestStart) VALUES (9731,9732,9731,'2026-09-01',0,0,0,0,0,'2026-09-01',100,0,'0001-01-01')",
            "INSERT INTO payplancharge (PayPlanChargeNum,PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,Interest,ChargeType,ProvNum,Note,LinkType,FKey) VALUES (9731,9731,9731,9732,'2026-10-01',100,0,0,1,'',0,0),(9732,9731,9731,9732,'2030-12-01',100,0,0,1,'',0,0)",
            "INSERT INTO payment (PayNum,PayType,PayDate,PayAmt,PatNum,DateEntry) VALUES (9731,0,'2026-11-10',80,9731,'2026-11-10')",
            "INSERT INTO paysplit (SplitNum,SplitAmt,PatNum,DatePay,PayNum,ProvNum,PayPlanNum,UnearnedType,ProcNum,DateEntry) VALUES (9733,80,9732,'2026-11-10',9731,1,0,(SELECT ValueString FROM preference WHERE PrefName='PrepaymentUnearnedType'),0,'2026-11-10')",
            "INSERT INTO installmentplan (InstallmentPlanNum,PatNum,DateAgreement,DateFirstPayment,MonthlyPayment,APR,Note) VALUES (1,9732,'2026-10-15','2026-11-15',25.5,18,'zz')",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE FROM paysplit WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM payment WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM payplancharge WHERE PayPlanNum=9731"),
            "DELETE FROM payplan WHERE PayPlanNum=9731".into(),
            format!("DELETE FROM installmentplan WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM claimproc WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM procnote WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM adjustment WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM procedurelog WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM recall WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM patientnote WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM patient WHERE PatNum IN ({PATS})"),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({PATS})"),
        ] {
            let _ = d.execute(&sql, ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn account_pay_plans_installment_allocate_quick_procs() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();

    // ---- The Payment Plans grid: the patient plan and the installment plan not on the guarantor.
    main(&mut h).select_patient_num(9732).unwrap();
    main(&mut h).switch_module(Module::Account).unwrap();
    h.run_steps(6);
    let pp = main(&mut h).account.as_ref().expect("account open").pay_plans.clone().expect("the grid shows");
    assert_eq!(pp.rows.len(), 2);
    assert_eq!(pp.rows[0].cells[3], "PP");
    assert_eq!(pp.rows[0].cells[1], "Zzacct, Gary");
    assert_eq!(pp.rows[0].cells[5], "200.00");
    assert!(pp.rows[1].invalid_guarantor && pp.rows[1].cells[1] == "Invalid Guarantor" && pp.rows[1].cells[10] == "25.50");
    assert!(h.query_all_by_label("Invalid Guarantor").next().is_some());
    assert!(h.query_all_by_label("Show Completed Pay Plans").next().is_some());

    // ---- Installment Plan: Otto's is saved from the window, then a second one for his family is refused (the plan on
    // Cara is not on her guarantor, so it does not count for Gary's family).
    main(&mut h).installment_new(9733).unwrap();
    h.run_steps(4);
    {
        let e = main(&mut h).acct_more.installment.as_mut().expect("the window");
        assert!(e.is_new && e.monthly_payment == "0.00" && e.apr == "0");
        e.monthly_payment = "x".into();
    }
    press(&mut h, "Save");
    assert_eq!(main(&mut h).acct_more.inst_error.as_deref(), Some("Please enter a valid monthly payment."));
    main(&mut h).acct_more.installment.as_mut().unwrap().monthly_payment = "30".into();
    main(&mut h).acct_more.installment.as_mut().unwrap().apr = "12.5".into();
    press(&mut h, "Save");
    assert!(main(&mut h).acct_more.installment.is_none());
    assert_eq!(one(&mut h, "SELECT MonthlyPayment,APR FROM installmentplan WHERE PatNum=9733"), "30|12.5");
    assert_eq!(main(&mut h).installment_new(9733).unwrap_err(), "Family already has an installment plan.");

    // ---- Allocate Unearned with nothing selected: FormProcSelect, then the payment window as an income transfer.
    main(&mut h).allocate_unearned(9731, vec![]).unwrap();
    h.run_steps(4);
    assert!(h.query_all_by_label("Select Procedure").next().is_some());
    let i = main(&mut h).acct_more.alloc.as_ref().unwrap().rows.iter().position(|r| r.target == cd_core::income_transfer::AllocTarget::Proc(997732)).expect("Gary's procedure listed");
    main(&mut h).acct_more.alloc.as_mut().unwrap().selected = vec![i];
    press(&mut h, "OK");
    {
        let m = main(&mut h);
        let w = m.payment.as_ref().expect("the payment window");
        assert!(w.form.transfer && w.form.is_new);
        let s: Vec<(i64, i64, f64)> = w.form.splits.iter().map(|s| (s.proc_num, s.unearned_type, s.split_amt)).collect();
        let prepay: i64 = m.session.db.pref("PrepaymentUnearnedType").unwrap().unwrap().parse().unwrap();
        assert_eq!(s, vec![(0, prepay, -60.0), (997732, 0, 60.0)]);
        let form = w.form.clone();
        m.session.payment_cancel(&form).unwrap();
        m.payment = None;
    }

    // ---- Quick Procs: a typed code is charged complete for today; an unknown one is refused.
    main(&mut h).quick_procs_run(9733, "T1356", true).unwrap();
    h.run_steps(4);
    assert!(main(&mut h).proc_edit.is_none(), "silent save stopped: {:?}", main(&mut h).proc_edit.as_ref().map(|w| (w.message.clone(), w.error.clone(), w.question)));
    assert_eq!(one(&mut h, "SELECT ProcStatus,CodeNum,ProvNum,UnitQty,DATE(ProcDate)=CURDATE() FROM procedurelog WHERE PatNum=9733"), "2|25|1|1|1");
    assert_eq!(
        one(&mut h, &format!("SELECT LogText FROM securitylog WHERE PatNum=9733 AND PermType={}", cd_model::EnumPermType::AccountProcsQuickAdd.0)),
        "The following procedures were added via the Quick Charge button from the Account module: T1356"
    );
    assert_eq!(main(&mut h).quick_procs_run(9733, "ZZNOPE", true).unwrap_err(), "Invalid Procedure Code: ZZNOPE");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM procedurelog WHERE PatNum=9733"), "1");
}
