//! Dynamic payment plans, part 2, on a test family of our own (9933/9934) with a weekly plan whose third charge
//! falls due today and a hidden unearned prepayment: opening the plan issues the charge and applies the prepayment by
//! a $0 income transfer; the Account ledger (payment plans version 2) lists the linked production as credits; Close Plan, answered Yes in the window, closes the plan with a close
//! out charge. Everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PATS: &str = "9933,9934";

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-dyn-more");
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

/// The fixture, and its removal on drop: the family's rows by their keys, and the payments, splits and log entries
/// the plan's processing made for these patients.
struct Guard {
    pay: i64,
    split: i64,
    stmt: i64,
}
impl Guard {
    fn new(today: chrono::NaiveDate) -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let max = |d: &mut Db, sql: &str| d.rows(sql, ()).unwrap()[0][0].as_i64();
        let g = Guard {
            pay: max(&mut d, "SELECT IFNULL(MAX(PayNum),0) FROM payment"),
            split: max(&mut d, "SELECT IFNULL(MAX(SplitNum),0) FROM paysplit"),
            stmt: max(&mut d, "SELECT IFNULL(MAX(StatementNum),0) FROM statement"),
        };
        g.clean();
        let day = |n: i64| (today - chrono::Duration::days(n)).format("%Y-%m-%d").to_string();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9933,'Zzdynkit','Gail',9933,0,1,40,'1980-01-01'),(9934,'Zzdynkit','Hank',9933,0,1,40,'2010-01-01')".to_string(),
            format!("INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateEntryC,BaseUnits,UnitQty) VALUES (993301,9933,'{}',300,2,1,1,'{}',0,1),(993302,9934,'{}',200,1,1,2,'0001-01-01',0,1)", day(30), day(30), day(5)),
            format!("INSERT INTO payplan (PayPlanNum,PatNum,Guarantor,PayPlanDate,APR,Note,IsDynamic,ChargeFrequency,PayAmt,DatePayPlanStart,DateInterestStart,DynamicPayPlanTPOption,IsLocked) VALUES (8933,9933,9933,'{}',10,'Zzdynkit plan',1,0,60,'{}','{}',1,1)", day(20), day(14), day(14)),
            format!("INSERT INTO payplanlink (PayPlanLinkNum,PayPlanNum,LinkType,FKey,AmountOverride,SecDateTEntry) VALUES (8933,8933,2,993301,0,'{} 09:00:00'),(8934,8933,2,993302,0,'{} 09:00:01')", day(20), day(20)),
            format!("INSERT INTO payplancharge (PayPlanChargeNum,PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,Interest,ProvNum,ChargeType,FKey,LinkType) VALUES (8933,8933,9933,9933,'{}',59,1,1,0,993301,2),(8934,8933,9933,9933,'{}',59.5,0.5,1,0,993301,2)", day(14), day(7)),
            format!("INSERT INTO payment (PayNum,PayType,PayAmt,PayDate,PatNum,DateEntry) VALUES (8933,70,80,'{}',9933,'{}')", day(2), day(2)),
            format!("INSERT INTO paysplit (SplitNum,SplitAmt,PatNum,PayNum,DatePay,ProvNum,DateEntry,PayPlanNum,UnearnedType) VALUES (8933,80,9933,8933,'{}',0,'{}',8933,(SELECT ValueString FROM preference WHERE PrefName='DynamicPayPlanPrepaymentUnearnedType'))", day(2), day(2)),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN ({PATS})"),
            format!("DELETE FROM paysplit WHERE SplitNum = 8933 OR (SplitNum > {} AND (PayPlanNum = 8933 OR PatNum IN ({PATS})))", self.split),
            format!("DELETE FROM payment WHERE PayNum = 8933 OR (PayNum > {} AND PatNum IN ({PATS}))", self.pay),
            format!("DELETE FROM statement WHERE StatementNum > {} AND PatNum IN ({PATS})", self.stmt),
            "DELETE FROM payplancharge WHERE PayPlanNum = 8933".to_string(),
            "DELETE FROM payplanlink WHERE PayPlanNum = 8933".to_string(),
            "DELETE FROM payplan WHERE PayPlanNum = 8933".to_string(),
            "DELETE FROM procedurelog WHERE ProcNum IN (993301,993302)".to_string(),
            format!("DELETE FROM patientnote WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM patient WHERE PatNum IN ({PATS})"),
        ] {
            d.execute(&sql, ()).unwrap();
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn dynamic_plan_prepayment_ledger_statement_and_close() {
    let mut h = started();
    let today = main(&mut h).session.today();
    let _g = Guard::new(today);
    let version = main(&mut h).session.db.pref("PayPlansVersion").unwrap().unwrap_or_default();
    // Opening the plan: today's charge is issued, and the prepayment goes onto it by a $0 income transfer.
    main(&mut h).edit_dyn_plan(8933).unwrap();
    h.run_steps(6);
    let s = &mut main(&mut h).session;
    let charges = s.db.rows("SELECT ChargeDate, Principal + Interest FROM payplancharge WHERE PayPlanNum = 8933 ORDER BY ChargeDate, PayPlanChargeNum", ()).unwrap();
    assert_eq!(charges.len(), 3, "{charges:?}");
    assert_eq!(charges[2][0].as_date(), today);
    let moved = s.db.rows("SELECT COALESCE(SUM(SplitAmt),0) FROM paysplit WHERE PayPlanNum = 8933 AND PayPlanChargeNum > 0 AND UnearnedType = 0", ()).unwrap()[0][0].as_f64();
    assert!((moved - charges[2][1].as_f64()).abs() < 0.005, "the prepayment covers today's charge: {moved}");
    let log = s.db.rows("SELECT LogText FROM securitylog WHERE PatNum = 9933 AND PermType = ?", (cd_model::EnumPermType::PaymentCreate.0,)).unwrap();
    assert!(log.iter().any(|r| r[0].as_str().ends_with("from the payment plan prepayment processing service.")), "{log:?}");
    // The Account ledger: with payment plans version 2 or 3 the completed linked procedure is a credit; the planned
    // one is never shown.
    if version == "2" || version == "3" {
        let data = s.account(9933, true, true, None, None).unwrap();
        let credits: Vec<_> = data.rows.iter().filter(|r| r.proc_code == "PayPln: Production" && r.pay_plan_num == 8933 && r.pay_plan_charge_num == 0).collect();
        assert_eq!(credits.len(), 1, "{credits:?}");
        assert_eq!((credits[0].credits_d, credits[0].procs_on_obj.as_str()), (300.0, "993301"));
    }
    // Close Plan in the window, answered Yes.
    h.get_all_by_role_and_label(Role::Button, "Close Plan").last().expect("Close Plan").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("Closing out this payment plan will remove interest").is_some(), "the question");
    h.get_all_by_role_and_label(Role::Button, "Yes").last().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).dyn_plan.is_none(), "the window closed");
    let s = &mut main(&mut h).session;
    assert_eq!(s.db.rows("SELECT IsClosed FROM payplan WHERE PayPlanNum = 8933", ()).unwrap()[0][0].as_i64(), 1);
    let close = s.db.rows("SELECT Principal, ChargeDate FROM payplancharge WHERE PayPlanNum = 8933 AND Note = 'Close Out Charge'", ()).unwrap();
    assert_eq!(close.len(), 1, "{close:?}");
    assert_eq!(close[0][1].as_date(), today);
    let links = s.db.rows("SELECT FKey FROM payplanlink WHERE PayPlanNum = 8933", ()).unwrap();
    assert_eq!(links.iter().map(|r| r[0].as_i64()).collect::<Vec<_>>(), vec![993301], "the production never charged is detached");
    let closed = s.db.rows("SELECT COUNT(*) FROM securitylog WHERE PatNum = 9933 AND LogText = 'Payment Plan closed.'", ()).unwrap()[0][0].as_i64();
    assert_eq!(closed, 1);
}
