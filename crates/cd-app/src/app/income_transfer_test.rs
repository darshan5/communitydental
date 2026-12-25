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
