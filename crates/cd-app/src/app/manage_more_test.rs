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

/// The second batch: Accounting's General Ledger Detail and Export .txt, the transaction's deposit attach, the
/// appointment book's Blockout menu (Add through the window, Cut, Paste, Clear for the operatory) and the time card
/// Manage exports' text. Its own deposit 9881, transaction 98820, blockouts on 1/7/2031 and their Blockouts log
/// entries are removed afterwards, also when it fails.
struct Guard2(i64);

impl Guard2 {
    fn new() -> Guard2 {
        let mut d = db();
        Guard2::clean(&mut d, i64::MAX);
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        d.execute("INSERT INTO deposit (DepositNum,DateDeposit,BankAccountInfo,Amount,Memo,Batch) VALUES (9881,'2026-12-21','Zztest Bank',42.5,'Zztest2','')", ()).unwrap();
        d.execute("INSERT INTO transaction (TransactionNum,DateTimeEntry,UserNum,DepositNum,PayNum) VALUES (98820,'2026-12-21 10:00:00',1,0,0)", ()).unwrap();
        Guard2(max_log)
    }

    fn clean(d: &mut cd_db::Db, max_log: i64) {
        if max_log != i64::MAX {
            d.execute("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=13 AND l.LogText LIKE '%1/7/2031%'", (max_log,)).unwrap();
        }
        let nums: Vec<i64> = d.rows("SELECT ScheduleNum FROM schedule WHERE SchedDate='2031-01-07' AND SchedType=2", ()).unwrap().iter().map(|r| r[0].as_i64()).collect();
        for n in nums {
            d.execute("DELETE FROM scheduleop WHERE ScheduleNum=?", (n,)).unwrap();
            d.execute("DELETE FROM schedule WHERE ScheduleNum=?", (n,)).unwrap();
        }
        d.execute("DELETE FROM signalod WHERE IType=85 AND DateViewing='2031-01-07'", ()).unwrap();
        d.execute("DELETE FROM transaction WHERE TransactionNum=98820", ()).unwrap();
        d.execute("DELETE FROM deposit WHERE DepositNum=9881 AND Memo='Zztest2'", ()).unwrap();
    }
}

impl Drop for Guard2 {
    fn drop(&mut self) {
        Guard2::clean(&mut db(), self.0);
    }
}

#[test]
fn general_ledger_export_deposit_attach_blockouts_and_time_exports() {
    let _g = Guard2::new();
    let mut h = started();
    // General Ledger Detail: one table per account description, 24.3's columns.
    let d = |y, m, day| chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap();
    let gl = main(&mut h).session.report_general_ledger(d(2026, 1, 1), d(2026, 12, 31)).unwrap();
    assert_eq!(gl.title, "Detail of General Ledger");
    assert!(!gl.tables.is_empty());
    assert_eq!(gl.tables[0].columns.iter().map(|c| c.heading.as_str()).collect::<Vec<_>>(), ["Date", "Memo", "Splits", "Check", "Debit", "Credit", "Balance"]);
    // Export .txt from the chart of accounts window, to a file the test names.
    main(&mut h).open_accounting().unwrap();
    let file = std::env::temp_dir().join("cd-test-chart-of-accounts.txt");
    let _ = std::fs::remove_file(&file);
    main(&mut h).accounting.as_mut().unwrap().export_to = Some(file.clone());
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Export .txt").click();
    h.run_steps(3);
    let text = std::fs::read_to_string(&file).unwrap();
    let _ = std::fs::remove_file(&file);
    assert!(text.starts_with("Type\tDescription\tBalance\tBank Number\tInactive\r\n"), "{text}");
    assert_eq!(text.lines().count(), 1 + main(&mut h).accounting.as_ref().unwrap().rows.len());
    main(&mut h).accounting = None;
    // The transaction's deposit: the unattached list offers it; attached, the source line shows date and amount.
    let s = &mut main(&mut h).session;
    assert!(s.deposits_unattached().unwrap().iter().any(|x| x.deposit_num == 9881));
    let checking = s.db.select::<cd_model::Account>("WHERE AcctType=0 ORDER BY AccountNum LIMIT 1", ()).unwrap().remove(0);
    let mut v = s.transaction_open(98820, &checking).unwrap();
    cd_core::Session::transaction_attach_deposit(&mut v, 9881);
    assert_eq!(s.transaction_sources(&v).unwrap().0, "12/21/2026  $42.50");
    // Blockouts: Add through the menu opens the window; Save writes it with its operatory and log entry.
    let at = d(2031, 1, 7).and_hms_opt(9, 13, 0).unwrap();
    main(&mut h).blockout_action(1, at, super::blockouts::BlockAct::Add).unwrap();
    let e = match &mut main(&mut h).schedule.blockout {
        Some(super::blockouts::BlockoutUi::Edit { e, .. }) => e,
        _ => panic!("the blockout window"),
    };
    assert_eq!((e.start.as_str(), e.stop.as_str()), ("9:10 AM", "10:10 AM"), "rounded down to the increment");
    e.note = "Zztest block".into();
    let mut e = e.clone();
    let s = &mut main(&mut h).session;
    assert_eq!(s.blockout_save(&mut e, None).unwrap(), cd_core::blockouts::BlockoutSave::Done);
    let b = s.blockout_at(at, 1).unwrap().expect("saved");
    assert_eq!(b.sched.note, "Zztest block");
    // A second blockout over it is refused; Cut then Paste moves it to another operatory; Clear for that operatory.
    let mut e2 = s.blockout_new(at, 1, 10).unwrap();
    assert_eq!(s.blockout_save(&mut e2, None).unwrap_err().0, "Blockouts not allowed to overlap.");
    let clip = s.blockout_cut(&b).unwrap();
    assert!(s.blockout_at(at, 1).unwrap().is_none());
    assert_eq!(s.blockout_paste(&clip, d(2031, 1, 7).and_hms_opt(14, 5, 0).unwrap(), 2, 10, None).unwrap(), cd_core::blockouts::BlockoutSave::Done);
    let pasted = s.blockout_at(d(2031, 1, 7).and_hms_opt(14, 30, 0).unwrap(), 2).unwrap().expect("pasted");
    assert_eq!((pasted.sched.start_time, pasted.ops.clone()), (chrono::Duration::hours(14), vec![2]));
    s.blockout_clear_op(2, d(2031, 1, 7)).unwrap();
    assert!(s.blockouts_for_day(d(2031, 1, 7)).unwrap().is_empty());
    let logs: Vec<String> = s.db.rows("SELECT LogText FROM securitylog WHERE PermType=13 AND LogText LIKE '%1/7/2031%' ORDER BY SecurityLogNum", ()).unwrap().iter().map(|r| r[0].as_str().to_string()).collect();
    assert_eq!(logs.len(), 4, "{logs:?}");
    assert!(logs[0].starts_with("Blockout of type ") && logs[0].contains("created for operatory "), "{logs:?}");
    assert_eq!(logs[3], "Blockouts cleared on 1/7/2031 for operatory Dr. Sarah Lexington");
    // The time card Manage exports' text for the current pay period.
    let (periods, i) = s.time_manage_periods().unwrap();
    let rows = s.time_manage_rows(&periods[i]).unwrap();
    let grid = cd_core::time_card::time_manage_export_grid(&rows, false, false);
    assert!(grid.starts_with("PayrollID\tEmployeeNum\tfirstName\tlastName\ttotalHours"));
    assert_eq!(grid.matches("\r\n").count(), rows.len() + 1);
    let (adp, errors, _) = cd_core::time_card::time_manage_export_adp(&rows, "", periods[i].date_stop, false, false, &|_| "X".into());
    assert!(adp.starts_with("Co Code,Batch ID,File #,Rate Code,Reg Hours,O/T Hours\r\n"));
    assert!(errors.starts_with("  Company code must be two to three alpha numeric characters long."));
}
