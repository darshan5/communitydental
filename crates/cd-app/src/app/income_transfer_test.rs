//! The Income Transfer Manager on a test family of our own (9938): a procedure overpaid by $50 and another for a
//! different provider owing $80. The window lists the two groups that don't balance; Transfer makes one transfer
//! payment (the excess to unearned, then from unearned to the procedure owing) with its log entry and signal, after
//! which nothing is left to transfer. Everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9938;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-income-transfer");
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
    h.run_steps(6);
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
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9938,'Zzitmkit','Kit',9938,0,1,39,'1980-01-01')",
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty) VALUES \
             (996944,9938,'2026-11-01',100,2,1,1,'','','2026-11-01',0,1),(996945,9938,'2026-11-05',80,2,2,2,'','','2026-11-05',0,1)",
            "INSERT INTO payment (PayNum,PayType,PayAmt,PayDate,PatNum,CheckNum,PayNote,DateEntry) VALUES (89944,71,150,'2026-11-02',9938,'','','2026-11-02')",
            "INSERT INTO paysplit (SplitNum,SplitAmt,PatNum,PayNum,DatePay,ProvNum,DateEntry,ProcNum) VALUES (89944,150,9938,89944,'2026-11-02',1,'2026-11-02',996944)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = {PAT}"),
            format!("DELETE FROM paysplit WHERE PayNum IN (SELECT PayNum FROM payment WHERE PatNum = {PAT})"),
            format!("DELETE FROM payment WHERE PatNum = {PAT}"),
            "DELETE FROM procedurelog WHERE ProcNum IN (996944,996945)".into(),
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
fn income_transfer_manager_transfers_and_balances() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).start_income_transfer(PAT).unwrap();
    h.run_steps(6);
    {
        let m = main(&mut h);
        let w = m.income_transfer.as_ref().expect("the window");
        assert!(w.m.can_transfer, "something to transfer");
        let rows = m.session.transfer_manager_rows(&m.income_transfer.as_ref().unwrap().m).unwrap();
        let balances: Vec<f64> = rows.iter().map(|r| r.balance).collect();
        assert_eq!(balances, vec![-50.0, 80.0], "the overpaid procedure's provider, and the one owing");
    }
    // Show Breakdown lists the entries under each group.
    main(&mut h).income_transfer.as_mut().unwrap().m.show_breakdown = true;
    h.run_steps(3);
    {
        let m = main(&mut h);
        let rows = m.session.transfer_manager_rows(&m.income_transfer.as_ref().unwrap().m).unwrap();
        assert!(rows.iter().any(|r| !r.is_group && r.kind.starts_with("Proc:")), "{rows:?}");
    }
    press(&mut h, "Transfer");
    {
        let m = main(&mut h);
        let w = m.income_transfer.as_ref().unwrap();
        assert!(w.messages.is_empty(), "{:?}", w.messages);
        assert!(!w.m.can_transfer, "balanced after the transfer");
        assert_eq!(w.m.transfers.len(), 1, "the transfer payment is listed");
        let d = &mut m.session.db;
        let pays = d.rows(&format!("SELECT PayNum,PayType,PayAmt FROM payment WHERE PatNum = {PAT} AND PayNum <> 89944"), ()).unwrap();
        assert_eq!(pays.len(), 1);
        assert_eq!((pays[0][1].as_i64(), pays[0][2].as_f64()), (0, 0.0));
        let splits = d.rows(&format!("SELECT ProcNum,UnearnedType,SplitAmt FROM paysplit WHERE PayNum = {} ORDER BY SplitNum", pays[0][0].as_i64()), ()).unwrap();
        let got: Vec<(i64, f64)> = splits.iter().map(|r| (r[0].as_i64(), r[2].as_f64())).collect();
        assert_eq!(got, vec![(996944, -50.0), (0, 50.0), (996945, 50.0), (0, -50.0)]);
        let log = d.rows(&format!("SELECT LogText FROM securitylog WHERE PatNum = {PAT} AND PermType = 15"), ()).unwrap();
        assert_eq!(log.len(), 1);
        assert!(log[0][0].as_str().ends_with("from Income Transfer Manager using Rigorous logic."), "{}", log[0][0].as_str());
    }
    press(&mut h, "Close");
    assert!(main(&mut h).income_transfer.is_none());
}

/// A second family (9934): a claim paid as total, a procedure overpaid by $50 and a $0 transfer payment. Opening the
/// manager moves the claim's total onto its procedure (TransferClaimsPayAsTotal); the transfer payment then opens in
/// the payment window in transfer mode, Transfer fills its splits and Save writes them.
struct Guard2;
impl Guard2 {
    fn new() -> Guard2 {
        Guard2.clean();
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9934,'Zzitmkit','Pay',9934,0,1,39,'1981-01-01')",
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty) VALUES \
             (996938,9934,'2026-11-01',100,2,1,1,'','','2026-11-01',0,1),(996939,9934,'2026-11-05',80,2,2,2,'','','2026-11-05',0,1)",
            "INSERT INTO payment (PayNum,PayType,PayAmt,PayDate,PatNum,CheckNum,PayNote,DateEntry) VALUES (89946,71,150,'2026-11-02',9934,'','','2026-11-02'),(89947,0,0,'2026-12-01',9934,'','','2026-12-01')",
            "INSERT INTO paysplit (SplitNum,SplitAmt,PatNum,PayNum,DatePay,ProvNum,DateEntry,ProcNum) VALUES (89946,150,9934,89946,'2026-11-02',1,'2026-11-02',996938)",
            "INSERT INTO claim (ClaimNum,PatNum,DateService,ClaimStatus,PlanNum,InsSubNum,ProvTreat,ClaimType,ClaimFee,InsPayAmt) VALUES (99340,9934,'2026-11-05','R',12,4,2,'P',80,30)",
            "INSERT INTO claimproc (ClaimProcNum,ProcNum,ClaimNum,PatNum,ProvNum,FeeBilled,InsPayEst,InsPayAmt,Status,DateCP,ProcDate,PlanNum,InsSubNum) VALUES \
             (998997,996939,99340,9934,2,80,30,0,1,'2026-11-20','2026-11-05',12,4),(998998,0,99340,9934,2,0,0,30,1,'2026-11-20','2026-11-05',12,4)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        Guard2
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = 9934",
            "DELETE FROM paysplit WHERE PayNum IN (SELECT PayNum FROM payment WHERE PatNum = 9934)",
            "DELETE FROM payment WHERE PatNum = 9934",
            "DELETE FROM claimproc WHERE PatNum = 9934",
            "DELETE FROM claim WHERE PatNum = 9934",
            "DELETE FROM procedurelog WHERE PatNum = 9934",
            "DELETE FROM patientnote WHERE PatNum = 9934",
            "DELETE FROM patient WHERE PatNum = 9934",
        ] {
            let _ = d.execute(sql, ());
        }
    }
}
impl Drop for Guard2 {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn claims_paid_as_total_then_transfer_payment_window() {
    // Payment saves and the manager write BillingList signals and aging; other tests count neither, but the
    // Preferences tests compare whole tables, so take turns with them as the other payment tests do.
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard2::new();
    let mut h = started();
    main(&mut h).start_income_transfer(9934).unwrap();
    h.run_steps(6);
    {
        let d = &mut main(&mut h).session.db;
        let moved = d.rows("SELECT ProcNum,InsPayAmt,IsTransfer FROM claimproc WHERE ClaimNum = 99340 AND ClaimProcNum NOT IN (998997,998998) ORDER BY ClaimProcNum", ()).unwrap();
        let got: Vec<(i64, f64, bool)> = moved.iter().map(|r| (r[0].as_i64(), r[1].as_f64(), r[2].as_i64() == 1)).collect();
        assert_eq!(got, vec![(0, -30.0, true), (996939, 30.0, true)], "the total moved onto its procedure");
        let log = d.rows("SELECT COUNT(*) FROM securitylog WHERE PatNum = 9934 AND LogText = 'Automatic transfer of claims pay as total from income transfer.'", ()).unwrap();
        assert_eq!(log[0][0].as_i64(), 1);
    }
    press(&mut h, "Close");
    main(&mut h).edit_payment(89947, 9934).unwrap();
    h.run_steps(6);
    {
        let w = main(&mut h).payment.as_ref().expect("the payment window");
        assert!(w.form.transfer, "a $0 transfer opens in transfer mode");
        assert!(w.split_rows.is_empty());
    }
    press(&mut h, "Transfer");
    {
        let w = main(&mut h).payment.as_ref().unwrap();
        assert!(w.notices.is_empty(), "{:?}", w.notices);
        let amts: Vec<(i64, f64)> = w.form.splits.iter().map(|s| (s.proc_num, s.split_amt)).collect();
        assert_eq!(amts, vec![(996938, -50.0), (0, 50.0), (996939, 50.0), (0, -50.0)]);
        assert!(w.transfer_rows.is_empty(), "nothing left owing after the transfer: {:?}", w.transfer_rows);
    }
    press(&mut h, "Save");
    assert!(main(&mut h).payment.is_none(), "saved and closed: {:?}", main(&mut h).payment.as_ref().and_then(|w| w.error.clone()));
    let d = &mut main(&mut h).session.db;
    let rows = d.rows("SELECT ProcNum,SplitAmt FROM paysplit WHERE PayNum = 89947 ORDER BY SplitNum", ()).unwrap();
    assert_eq!(rows.len(), 4);
    let pay = d.rows("SELECT PayType,PayAmt,IsSplit FROM payment WHERE PayNum = 89947", ()).unwrap();
    assert_eq!((pay[0][0].as_i64(), pay[0][1].as_f64(), pay[0][2].as_i64()), (0, 0.0, 1));
}
