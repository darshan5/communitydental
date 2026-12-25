//! The Add Multiple Adjustments window on a test patient of our own (9925) with three completed procedures: the
//! "select a procedure" message, Add with a percentage, Update, Delete, and Save writing the adjustments, the log entry
//! and the BillingList signal. Everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_core::adj_multi::{AmtType, RowTag};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9925;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-acct-more");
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
    sig: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let g = Guard { sig };
        g.clean();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9925,'Zzacctkit','Kit',9925,0,1,39,'1980-01-01')",
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty) VALUES \
             (997925,9925,'2026-02-01',100,2,1,1,'3','O','2026-02-01',0,1),(997926,9925,'2026-03-01',200,2,1,2,'14','MO','2026-03-01',0,1),(997927,9925,'2026-04-01',300,2,1,3,'19','MOD','2026-04-01',0,1)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = {PAT}"),
            format!("DELETE FROM adjustment WHERE PatNum = {PAT}"),
            "DELETE FROM procedurelog WHERE ProcNum IN (997925,997926,997927)".into(),
            format!("DELETE FROM patientnote WHERE PatNum = {PAT}"),
            format!("DELETE FROM patient WHERE PatNum = {PAT}"),
            format!("DELETE FROM signalod WHERE SignalNum > {} AND IType = 111 AND FKey = 0", self.sig),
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
fn add_multiple_adjustments_window() {
    let g = Guard::new();
    let mut h = started();
    main(&mut h).start_adj_multi(PAT, &[997925, 997927]).unwrap();
    h.run_steps(4);
    {
        let w = &main(&mut h).adj_multi.as_ref().expect("the window").w;
        assert_eq!(w.rows.len(), 3, "all three procedures have something left");
        assert_eq!(w.selected, vec![0, 2], "the procedures selected in the Account module");
        assert_eq!(w.rows[0].cells[3], "$100.00");
    }
    // A percentage with no procedure selected: refused.
    {
        let f = main(&mut h).adj_multi.as_mut().unwrap();
        f.w.selected.clear();
        f.w.amt_type = AmtType::PercentFee;
        f.w.amount = "10".into();
        f.w.sel_neg = Some(0);
    }
    press(&mut h, "Add");
    assert_eq!(main(&mut h).adj_multi.as_ref().unwrap().message.as_deref(), Some("You must select a procedure to add the adjustment to."));
    press(&mut h, "OK");
    // 10% of the fee on the first and third procedures.
    main(&mut h).adj_multi.as_mut().unwrap().w.selected = vec![0, 2];
    press(&mut h, "Add");
    {
        let w = &main(&mut h).adj_multi.as_ref().unwrap().w;
        let amts: Vec<f64> = w.new.iter().map(|a| a.adj_amt).collect();
        assert_eq!(amts, vec![-10.0, -30.0]);
        let adj_row = w.rows.iter().position(|r| r.tag == RowTag::Adj(1)).unwrap();
        assert_eq!(w.rows[adj_row].cells[6], "$270.00", "Rem After");
    }
    // Update the first to a fixed $7, then delete the second.
    {
        let f = main(&mut h).adj_multi.as_mut().unwrap();
        let r0 = f.w.rows.iter().position(|r| r.tag == RowTag::Adj(0)).unwrap();
        f.w.selected = vec![r0];
        f.w.amt_type = AmtType::Fixed;
        f.w.amount = "7".into();
    }
    press(&mut h, "Update");
    {
        let f = main(&mut h).adj_multi.as_mut().unwrap();
        assert_eq!(f.w.new[0].adj_amt, -7.0);
        let r1 = f.w.rows.iter().position(|r| r.tag == RowTag::Adj(1)).unwrap();
        f.w.selected = vec![r1];
    }
    press(&mut h, "Delete");
    assert_eq!(main(&mut h).adj_multi.as_ref().unwrap().w.new.len(), 1);
    press(&mut h, "Save");
    assert!(main(&mut h).adj_multi.is_none(), "{:?}", main(&mut h).adj_multi.as_ref().and_then(|f| f.message.clone()));
    let db = &mut main(&mut h).session.db;
    let rows = db.rows("SELECT AdjAmt, ProcNum, AdjType FROM adjustment WHERE PatNum = ?", (PAT,)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0][0].as_f64(), rows[0][1].as_i64()), (-7.0, 997925));
    let log = db.rows("SELECT LogText FROM securitylog WHERE PatNum = ? AND PermType = 17", (PAT,)).unwrap();
    assert_eq!(log[0][0].as_str(), "Adjustment(s) created from Add Multiple Adjustments window: ($7.00)");
    let sigs = db.rows("SELECT COUNT(*) FROM signalod WHERE SignalNum > ? AND IType = 111", (g.sig,)).unwrap()[0][0].as_i64();
    assert!(sigs >= 1, "the BillingList signal");
}

/// A dynamic payment plan's guarantor: changed when nothing is paid or charged (logged as 24.3 logs it), refused once a
/// charge exists. Patients 9928 (the plan's) and 9929 (the new guarantor), plan 8928; all removed afterwards.
struct PlanGuard;
impl PlanGuard {
    fn clean() {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN (9928,9929)",
            "DELETE FROM payplancharge WHERE PayPlanNum = 8928",
            "DELETE FROM payplanlink WHERE PayPlanNum = 8928",
            "DELETE FROM payplan WHERE PayPlanNum = 8928",
            "DELETE FROM patientnote WHERE PatNum IN (9928,9929)",
            "DELETE FROM patient WHERE PatNum IN (9928,9929)",
        ] {
            let _ = d.execute(sql, ());
        }
    }
}
impl Drop for PlanGuard {
    fn drop(&mut self) {
        PlanGuard::clean();
    }
}

#[test]
fn dynamic_plan_guarantor_change() {
    PlanGuard::clean();
    let _g = PlanGuard;
    {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9928,'Zzacctkit','Plan',9928,0,1,39,'1980-01-01'),(9929,'Zzacctkit','Guar',9929,0,1,39,'1970-01-01')",
            "INSERT INTO payplan (PayPlanNum,PatNum,Guarantor,PayPlanDate,IsDynamic,ChargeFrequency,PayAmt,DatePayPlanStart,DateInterestStart) VALUES (8928,9928,9928,'2026-12-01',1,3,50,'2027-01-01','0001-01-01')",
        ] {
            d.execute(sql, ()).unwrap();
        }
    }
    let mut h = started();
    let s = &mut main(&mut h).session;
    let (mut v, mut f) = s.dyn_plan_open(8928).unwrap();
    s.dyn_guarantor_check(&v).unwrap();
    assert_eq!(s.dyn_guarantor_set(&mut v, 9929).unwrap(), "Zzacctkit, Guar");
    s.dyn_save(&mut v, &mut f, true).unwrap();
    assert_eq!(s.db.rows("SELECT Guarantor FROM payplan WHERE PayPlanNum = 8928", ()).unwrap()[0][0].as_i64(), 9929);
    let log = s.db.rows("SELECT LogText, FKey FROM securitylog WHERE PatNum = 9928 AND PermType = ?", (cd_model::EnumPermType::PayPlanEdit.0,)).unwrap();
    assert!(log.iter().any(|r| r[0].as_str() == "Payment Plan guarantor changed from Zzacctkit, Plan to Zzacctkit, Guar." && r[1].as_i64() == 8928), "{log:?}");
    // With a charge made, the guarantor can't change.
    s.db.execute("INSERT INTO payplancharge (PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,ChargeType) VALUES (8928,9929,9928,'2027-01-01',50,0)", ()).unwrap();
    let (v2, _) = s.dyn_plan_open(8928).unwrap();
    assert_eq!(s.dyn_guarantor_check(&v2).unwrap_err().0, "Not allowed to change the guarantor when charges have been created.");
}
