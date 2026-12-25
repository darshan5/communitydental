//! Kittest for the Manage module pieces ported together: the deposit slip's Print and PDF, the time card's Print,
//! employee browsing and the time card Manage window's Print Selected, Supply Inventory's Categories (Definitions on
//! supply categories) and Accounting's Balance Sheet and Profit and Loss. Nothing reaches a printer (the printing
//! test hook, taking turns with the other printing tests). Its own deposit 9880 with payments 8980-8982 on patient
//! 9890 and insurance check 8980 are removed afterwards with the log entries it writes, also when it fails.
use super::shell::Main;
use super::{printing, App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>, i64);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        Guard::clean(&mut d, i64::MAX);
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        d.execute("INSERT INTO patient (PatNum,LName,FName,PatStatus,Guarantor,PriProv) VALUES (9890,'Zztestdeposit','Pat',0,9890,1)", ()).unwrap();
        d.execute("INSERT INTO deposit (DepositNum,DateDeposit,BankAccountInfo,Amount,Memo,Batch) VALUES (9880,'2026-12-20','Zztest Bank',1105,'Zztest','')", ()).unwrap();
        d.execute("INSERT INTO payment (PayNum,PayType,PayDate,PayAmt,CheckNum,BankBranch,PayNote,PatNum,DepositNum,DateEntry) VALUES (8980,69,'2026-12-19',100,'77','B1','',9890,9880,'2026-12-19'),(8981,70,'2026-12-18',5,'','','',9890,9880,'2026-12-18')", ()).unwrap();
        d.execute("INSERT INTO claimpayment (ClaimPaymentNum,CheckDate,CheckAmt,CheckNum,BankBranch,CarrierName,DepositNum,PayType,DateIssued) VALUES (8980,'2026-12-17',1000,'INS55','IB','Zztest Carrier',9880,257,'2026-12-17')", ()).unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        printing::OPENED.lock().unwrap().clear();
        Guard(turn, max_log)
    }

    fn clean(d: &mut cd_db::Db, max_log: i64) {
        if max_log != i64::MAX {
            d.execute(
                "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=69 AND (l.LogText LIKE 'Deposit Slip sheet from %' OR l.LogText LIKE 'Time card for %' OR l.LogText='Employee time cards printed')",
                (max_log,),
            )
            .unwrap();
            d.execute("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=220 AND l.LogText='Definitions.'", (max_log,)).unwrap();
        }
        d.execute("DELETE FROM claimpayment WHERE ClaimPaymentNum=8980 AND CarrierName='Zztest Carrier'", ()).unwrap();
        d.execute("DELETE FROM payment WHERE PayNum IN (8980,8981) AND PatNum=9890", ()).unwrap();
        d.execute("DELETE FROM deposit WHERE DepositNum=9880 AND Memo='Zztest'", ()).unwrap();
        d.execute("DELETE FROM patientnote WHERE PatNum=9890", ()).unwrap();
        d.execute("DELETE FROM patient WHERE PatNum=9890 AND LName='Zztestdeposit'", ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        for p in printing::OPENED.lock().unwrap().drain(..) {
            let _ = std::fs::remove_file(p);
        }
        Guard::clean(&mut db(), self.1);
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-manage-more");
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
    let mut h = Harness::builder().with_size([1360.0, 900.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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

fn jobs() -> Vec<printing::Recorded> {
    printing::HOOK.lock().unwrap().clone().unwrap_or_default()
}

#[test]
fn deposit_slip_time_cards_supply_categories_and_accounting_reports() {
    let g = Guard::new();
    let mut h = started();
    let today = cd_core::format::short_date_raw(chrono::Local::now().date_naive());
    // The deposit slip: filled from the deposit, printed (and its log entry), then as a PDF.
    {
        let m = main(&mut h);
        let (v, _f) = m.session.deposit_open(9880).unwrap();
        let slip = m.session.deposit_slip(9880).unwrap();
        let get = |n: &str| slip.fields.iter().find(|x| x.field_name == n).map(|x| x.field_value.clone()).unwrap_or_default();
        assert_eq!(get("depositTotal"), "    1,105.00");
        assert_eq!(get("depositItemCount"), "03");
        assert_eq!(get("deposit.BankAccountInfo"), "Zztest Bank");
        assert!(get("depositList").contains("Zztestdeposit, Pat"), "{}", get("depositList"));
        super::deposit::print_slip(&mut m.session, &v, true).unwrap();
        super::deposit::print_slip(&mut m.session, &v, false).unwrap();
    }
    let j = jobs();
    assert_eq!(j.len(), 1);
    assert_eq!(j[0].title, format!("Deposit Slip sheet from {today} printed"));
    assert_eq!(printing::OPENED.lock().unwrap().len(), 1, "the PDF was opened");
    let logged = |h: &mut Ui, text: &str| main(h).session.db.rows("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>? AND PermType=69 AND PatNum=0 AND LogText=?", (g.1, text)).unwrap()[0][0].as_i64();
    assert_eq!(logged(&mut h, &format!("Deposit Slip sheet from {today} printed")), 1);
    // The time card: Print ("Time card for Last,First printed"), then the next employee by first name.
    {
        let m = main(&mut h);
        let mut v = m.session.time_card_open(1, false).unwrap();
        super::time_card::print_time_card(&mut m.session, &v).unwrap();
        let emps = m.session.db.select::<cd_model::Employee>("WHERE IsHidden=0", ()).unwrap();
        assert!(m.session.time_card_can_browse());
        m.session.time_card_browse(&mut v, &emps, false, false).unwrap();
        // Sally -> (Amy, Beth, Sally by first name, wrapping) Amy.
        assert_eq!(v.employee.f_name, "Amy");
        m.session.time_card_browse(&mut v, &emps, false, true).unwrap();
        assert_eq!(v.employee.f_name, "Sally");
        let period = v.period;
        super::time_card::print_time_cards(&mut m.session, &[1, 2], period).unwrap();
    }
    let j = jobs();
    assert_eq!(j.len(), 3);
    assert_eq!(j[1].title, "Time card for Assistant,Sally printed");
    assert_eq!(j[2].title, "Employee time cards printed");
    assert_eq!(j[2].pages, 2, "one page per employee");
    assert_eq!(logged(&mut h, "Time card for Assistant,Sally printed"), 1);
    // Supply Inventory's Categories: Definitions on Supply Categories, "Definitions." when it closes.
    main(&mut h).open_defs_at(cd_model::DefCat::SupplyCats);
    h.run_steps(2);
    assert!(main(&mut h).setup_core.defs.is_some());
    h.query_all_by_label("Close").last().unwrap().click();
    h.run_steps(3);
    assert!(main(&mut h).setup_core.defs.is_none());
    let defs_log = main(&mut h).session.db.rows("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>? AND PermType=220 AND LogText='Definitions.'", (g.1,)).unwrap()[0][0].as_i64();
    assert_eq!(defs_log, 1);
    // Accounting's reports: no journal entries in cdtest, so the titles and dates only.
    let m = main(&mut h);
    let bs = m.session.report_balance_sheet(chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()).unwrap();
    assert_eq!(bs.subtitles.last().unwrap(), "12/31/2026");
    let pl = m.session.report_profit_loss(chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()).unwrap();
    assert_eq!(pl.title, "Profit & Loss Statement");
    assert_eq!(pl.subtitles.last().unwrap(), "1/1/2026 - 12/31/2026");
}
