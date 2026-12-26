//! Kittest for the Account module's Statement button: the statement saved for the family with its PDF in the
//! guarantor's images and its production rows, then printed (the printing module's test hook records the job, so
//! nothing reaches a printer; tests that print take turns). Runs on cdtest with its own family 9990/9991 (copies of
//! patient 21 under other names), procedures 998060-998061 and adjustment 99860, and removes them with everything
//! the statement made (statement, document, production rows, log entries with their hashes), also when it fails.
use super::shell::{Main, Module};
use super::{printing, App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const GUAR: i64 = 9990;
const KID: i64 = 9991;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>, i64, #[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Guard {
    fn new() -> Guard {
        // Locks in one order everywhere (Preferences, sheets, printing), or two tests can wait on each other forever.
        // The Preferences tests change IntermingleFamilyDefault and other preferences statements read.
        let prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        let max_signal = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        Guard::clean(&mut d);
        for (num, first, guar) in [(GUAR, "Stmtguar", GUAR), (KID, "Stmtkid", GUAR)] {
            d.execute("DROP TEMPORARY TABLE IF EXISTS t9990", ()).unwrap();
            d.execute("CREATE TEMPORARY TABLE t9990 AS SELECT * FROM patient WHERE PatNum=21", ()).unwrap();
            d.execute(&format!("UPDATE t9990 SET PatNum={num}, Guarantor={guar}, LName='Zztest', FName='{first}', Preferred='', MiddleI='', PriProv=1, SuperFamily=0, EstBalance=0, BalTotal=0, InsEst=0"), ()).unwrap();
            d.execute("INSERT INTO patient SELECT * FROM t9990", ()).unwrap();
        }
        let today = chrono::Local::now().date_naive();
        let day = |n: i64| (today - chrono::Duration::days(n)).format("%Y-%m-%d").to_string();
        d.execute(
            &format!(
                "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty,ClinicNum) VALUES \
                 (998060,{GUAR},'{}',120,2,1,1,'3','O','{}',0,1,0),(998061,{KID},'{}',80,2,1,5,'8','M','{}',0,1,0)",
                day(10),
                day(10),
                day(5),
                day(5)
            ),
            (),
        )
        .unwrap();
        d.execute(&format!("INSERT INTO adjustment (AdjNum,AdjDate,AdjAmt,PatNum,AdjType,ProvNum,ProcDate,AdjNote,DateEntry) VALUES (99860,'{}',-20,{GUAR},8,1,'{}','','{}')", day(3), day(3), day(3)), ()).unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        Guard(turn, max_signal, prefs)
    }

    fn clean(d: &mut cd_db::Db) {
        let pats = format!("{GUAR},{KID}");
        d.execute(&format!("DELETE FROM statementprod WHERE StatementNum IN (SELECT StatementNum FROM statement WHERE PatNum IN ({pats}))"), ()).unwrap();
        d.execute(&format!("DELETE FROM stmtlink WHERE StatementNum IN (SELECT StatementNum FROM statement WHERE PatNum IN ({pats}))"), ()).unwrap();
        d.execute(&format!("DELETE FROM document WHERE PatNum IN ({pats})"), ()).unwrap();
        d.execute(&format!("DELETE FROM statement WHERE PatNum IN ({pats})"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({pats})"), ()).unwrap();
        d.execute("DELETE FROM adjustment WHERE AdjNum=99860", ()).unwrap();
        d.execute("DELETE FROM procedurelog WHERE ProcNum IN (998060,998061)", ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum IN ({pats})"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum IN ({pats})"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        let mut d = db();
        // The statement window's BillingList signals.
        d.execute("DELETE FROM signalod WHERE SignalNum > ? AND IType = 111", (self.1,)).unwrap();
        Guard::clean(&mut d);
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-statement");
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
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

#[test]
fn account_statement_button() {
    let _g = Guard::new();
    let mut h = started();
    let today = cd_core::format::short_date_raw(chrono::Local::now().date_naive());
    main(&mut h).select_patient_num(KID).unwrap();
    press(&mut h, "Account");
    assert_eq!(main(&mut h).module, Module::Account);
    press(&mut h, "Statement");
    let err = main(&mut h).account.as_ref().and_then(|a| a.error.clone());
    // The statement is the guarantor's, sent today in person, with its PDF in the images.
    let st = one(&mut h, &format!("SELECT StatementNum FROM statement WHERE PatNum={GUAR}"));
    assert!(!st.is_empty(), "a statement was saved: {err:?}");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(Mode_,'|',IsSent,'|',SinglePatient,'|',StatementType) FROM statement WHERE StatementNum={st}")), "1|1|0|NotSet");
    let doc = one(&mut h, &format!("SELECT DocNum FROM statement WHERE StatementNum={st}"));
    assert_ne!(doc, "0", "the statement is attached to its document");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(Description,'|',ImgType,'|',RIGHT(FileName,4)) FROM document WHERE DocNum={doc}")), "Statement|0|.pdf");
    // A production row for each procedure and the adjustment, pointing at the document.
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM statementprod WHERE StatementNum={st} AND DocNum={doc}")), "3");
    // Printed once, and logged as 24.3 logs it.
    let jobs = printing::HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1, "{err:?}");
    assert_eq!(jobs[0].title, format!("Statement sheet from {today} printed"));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={GUAR} AND PermType=69 AND LogText='Statement sheet from {today} printed'")), "1");
    // The module is filled again: the family's ledger shows the statement.
    main(&mut h).select_patient_num(GUAR).unwrap();
    press(&mut h, "Account");
    let rows = main(&mut h).account.as_ref().unwrap().data.rows.clone();
    assert!(rows.iter().any(|r| r.statement_num.to_string() == st && r.description == "Statement-InPerson"), "{rows:?}");
}

/// The Statement drop-down: Walkout and Receipt print at once; More Options opens the statement window, whose Save
/// keeps an unsent statement with its PDF; a sent statement's Print opens its archived PDF; Delete removes a statement
/// with its document.
#[test]
fn statement_drop_down_and_window() {
    let _g = Guard::new();
    let mut h = started();
    printing::OPENED.lock().unwrap().clear();
    main(&mut h).select_patient_num(GUAR).unwrap();
    press(&mut h, "Account");
    let err = |h: &mut Ui| main(h).account.as_ref().and_then(|a| a.error.clone());
    // Walkout: today only, payments hidden, the patient alone unless the office intermingles.
    press(&mut h, "More");
    press(&mut h, "Walkout");
    let walk = one(&mut h, &format!("SELECT StatementNum FROM statement WHERE PatNum={GUAR} ORDER BY StatementNum DESC LIMIT 1"));
    assert!(!walk.is_empty(), "{:?}", err(&mut h));
    let single = if one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='IntermingleFamilyDefault'") == "1" { "0" } else { "1" };
    let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(IsSent,'|',HidePayment,'|',SinglePatient,'|',IsReceipt,'|',DateRangeFrom,'|',DateRangeTo) FROM statement WHERE StatementNum={walk}")), format!("1|1|{single}|0|{today}|{today}"));
    // Receipt: the same, marked a receipt, its document described so.
    press(&mut h, "More");
    press(&mut h, "Receipt");
    let rec = one(&mut h, &format!("SELECT StatementNum FROM statement WHERE PatNum={GUAR} ORDER BY StatementNum DESC LIMIT 1"));
    assert_ne!(rec, walk, "{:?}", err(&mut h));
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(s.IsReceipt,'|',d.Description) FROM statement s JOIN document d ON d.DocNum=s.DocNum WHERE s.StatementNum={rec}")), "1|Receipt");
    assert_eq!(printing::HOOK.lock().unwrap().as_ref().unwrap().len(), 2, "both printed");
    // More Options: the window, then Save keeps it unsent, with its note and its PDF.
    press(&mut h, "More");
    press(&mut h, "More Options");
    assert!(main(&mut h).account.as_ref().unwrap().stmt.is_some(), "the statement window");
    // Not "Zztest...": the billing test deletes statements with such notes.
    main(&mut h).account.as_mut().unwrap().stmt.as_mut().unwrap().o.note = "Stmttest note".into();
    press(&mut h, "Save");
    assert!(main(&mut h).account.as_ref().unwrap().stmt.is_none(), "{:?}", err(&mut h));
    let saved = one(&mut h, &format!("SELECT StatementNum FROM statement WHERE PatNum={GUAR} ORDER BY StatementNum DESC LIMIT 1"));
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(IsSent,'|',Note,'|',DocNum>0,'|',DateRangeTo) FROM statement WHERE StatementNum={saved}")), format!("0|Stmttest note|1|{today}"));
    assert_eq!(printing::HOOK.lock().unwrap().as_ref().unwrap().len(), 2, "Save doesn't print");
    // The ledger lists the statements; double-clicking one opens the window (the grid's double-click target).
    let rows = main(&mut h).account.as_ref().unwrap().data.rows.clone();
    assert!(rows.iter().any(|r| r.statement_num.to_string() == saved && r.description == "Statement-InPerson (unsent)"), "{rows:?}");
    let o = main(&mut h).session.statement_options_for(walk.parse().unwrap()).unwrap();
    main(&mut h).account.as_mut().unwrap().stmt = Some(super::statement_options::StmtWindow::new(o));
    h.run_steps(3);
    // Print on a sent statement with its archive opens the archived PDF; nothing is printed.
    press(&mut h, "Print");
    assert_eq!(printing::OPENED.lock().unwrap().len(), 1, "{:?}", err(&mut h));
    assert_eq!(printing::HOOK.lock().unwrap().as_ref().unwrap().len(), 2);
    // Delete after "Delete?": the statement and its document go.
    let doc = one(&mut h, &format!("SELECT DocNum FROM statement WHERE StatementNum={saved}"));
    let o = main(&mut h).session.statement_options_for(saved.parse().unwrap()).unwrap();
    main(&mut h).account.as_mut().unwrap().stmt = Some(super::statement_options::StmtWindow::new(o));
    h.run_steps(3);
    press(&mut h, "Delete");
    press(&mut h, "OK");
    assert!(main(&mut h).account.as_ref().unwrap().stmt.is_none(), "{:?}", err(&mut h));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM statement WHERE StatementNum={saved}")), "0");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM document WHERE DocNum={doc}")), "0");
    for p in printing::OPENED.lock().unwrap().drain(..) {
        let _ = std::fs::remove_file(p);
    }
}

/// Invoice and Limited from the drop-down: with nothing selected and nothing from today, 24.3's message; with a row
/// selected, the statement window on the new statement, which Cancel deletes (detaching its rows) and Save or Print keep.
#[test]
fn statement_invoice_and_limited() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(GUAR).unwrap();
    press(&mut h, "Account");
    let msg = |h: &mut Ui| {
        let m = h.state_mut().message.take().map(|m| m.0);
        h.run_steps(3);
        m
    };
    let pick = |h: &mut Ui, f: &dyn Fn(&cd_core::account::AccountRow) -> bool| {
        let a = main(h).account.as_mut().unwrap();
        let i = a.data.rows.iter().position(|r| f(r)).expect("the row");
        a.selected = vec![i];
    };
    let window = |h: &mut Ui| main(h).account.as_ref().unwrap().stmt.is_some();
    // Nothing selected, nothing today.
    press(&mut h, "More");
    press(&mut h, "Invoice");
    assert_eq!(msg(&mut h).as_deref(), Some("Please select procedures, adjustments or payment plan charges first."));
    // The adjustment: the invoice made and the adjustment attached; Cancel deletes it again.
    pick(&mut h, &|r| r.adj_num == 99860);
    press(&mut h, "More");
    press(&mut h, "Invoice");
    assert!(window(&mut h), "{:?}", msg(&mut h));
    let inv = one(&mut h, "SELECT StatementNum FROM adjustment WHERE AdjNum=99860");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(IsInvoice,'|',HidePayment,'|',SinglePatient) FROM statement WHERE StatementNum={inv}")), "1|1|1");
    press(&mut h, "Cancel");
    assert!(!window(&mut h));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM statement WHERE StatementNum={inv}")), "0");
    assert_eq!(one(&mut h, "SELECT StatementNum FROM adjustment WHERE AdjNum=99860"), "0");
    // Again, saved: kept as an intermingled family invoice with its PDF; the adjustment can't go on another.
    pick(&mut h, &|r| r.adj_num == 99860);
    press(&mut h, "More");
    press(&mut h, "Invoice");
    press(&mut h, "Save");
    assert!(!window(&mut h), "{:?}", msg(&mut h));
    let inv = one(&mut h, "SELECT StatementNum FROM adjustment WHERE AdjNum=99860");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(IsInvoice,'|',SinglePatient,'|',Intermingled,'|',DocNum>0) FROM statement WHERE StatementNum={inv}")), "1|0|1|1");
    pick(&mut h, &|r| r.adj_num == 99860);
    press(&mut h, "More");
    press(&mut h, "Invoice");
    assert_eq!(msg(&mut h).as_deref(), Some("Selected adjustment(s) are already attached to an invoice."));
    // Limited: a procedure, printed (through the test hook), its link kept.
    let printed = printing::HOOK.lock().unwrap().as_ref().unwrap().len();
    pick(&mut h, &|r| r.proc_num == 998060);
    press(&mut h, "More");
    press(&mut h, "Limited");
    assert!(window(&mut h), "{:?}", msg(&mut h));
    press(&mut h, "Print");
    assert!(!window(&mut h), "{:?}", msg(&mut h));
    let lim = one(&mut h, &format!("SELECT StatementNum FROM statement WHERE PatNum={GUAR} AND StatementType='LimitedStatement' ORDER BY StatementNum DESC LIMIT 1"));
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(StmtLinkType,'|',FKey) FROM stmtlink WHERE StatementNum={lim}")), "0|998060");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(IsSent,'|',SinglePatient,'|',DocNum>0) FROM statement WHERE StatementNum={lim}")), "1|1|1");
    assert_eq!(printing::HOOK.lock().unwrap().as_ref().unwrap().len(), printed + 1, "printed once");
}

#[test]
fn statement_limited_custom() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(GUAR).unwrap();
    press(&mut h, "Account");
    let msg = |h: &mut Ui| {
        let m = h.state_mut().message.take().map(|m| m.0);
        h.run_steps(3);
        m
    };
    // Nothing selected: the picker opens with nothing picked; OK asks for a pick.
    press(&mut h, "More");
    press(&mut h, "Limited (Custom)");
    assert!(main(&mut h).account.as_ref().unwrap().pick.is_some(), "{:?}", msg(&mut h));
    press(&mut h, "None");
    press(&mut h, "OK");
    assert_eq!(msg(&mut h).as_deref(), Some("Please select procedures, adjustments, payments, or claim payments first."));
    // Pick the procedure (through the picker's own rule), OK: the limited statement with its link, then Save.
    {
        let a = main(&mut h).account.as_mut().unwrap();
        let w = a.pick.as_mut().unwrap();
        let j = w.visible.iter().position(|&i| w.pick.rows[i].key == 998060).expect("the procedure listed");
        let vis = w.visible.clone();
        w.selected = w.pick.select_associated(&vis, vec![j]);
    }
    press(&mut h, "OK");
    assert!(main(&mut h).account.as_ref().unwrap().stmt.is_some(), "{:?}", msg(&mut h));
    assert!(main(&mut h).account.as_ref().unwrap().pick.is_none());
    press(&mut h, "Save");
    assert!(main(&mut h).account.as_ref().unwrap().stmt.is_none(), "{:?}", msg(&mut h));
    let lim = one(&mut h, &format!("SELECT StatementNum FROM statement WHERE PatNum={GUAR} AND StatementType='LimitedStatement' ORDER BY StatementNum DESC LIMIT 1"));
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(CONCAT(StmtLinkType,'|',FKey) ORDER BY StmtLinkNum) FROM stmtlink WHERE StatementNum={lim}")), format!("0|998060,5|{GUAR}"));
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(LimitedCustomFamily,'|',SinglePatient,'|',DocNum>0) FROM statement WHERE StatementNum={lim}")), "1|1|1");
}
