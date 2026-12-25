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

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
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
        Guard(turn)
    }

    fn clean(d: &mut cd_db::Db) {
        let pats = format!("{GUAR},{KID}");
        d.execute(&format!("DELETE FROM statementprod WHERE StatementNum IN (SELECT StatementNum FROM statement WHERE PatNum IN ({pats}))"), ()).unwrap();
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
        Guard::clean(&mut db());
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
