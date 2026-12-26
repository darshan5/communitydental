//! Kittest for Manage > Billing's Send: the selected statements made into PDFs in the patient's images, the mailed
//! and in-person ones marked sent and opened together for printing (the printing module's test hook records the file,
//! so nothing is opened), an already sent one skipped with 24.3's closing message and its skipped list. Runs on cdtest
//! with its own family 9996/9997 (copies of patient 21), procedure 998096 and statements 99996-99998, and removes them
//! with everything Send made (documents, log entries with their hashes), also when it fails.
use super::shell::{Main, Module};
use super::{printing, App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const GUAR: i64 = 9996;
const KID: i64 = 9997;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>, #[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Guard {
    fn new() -> Guard {
        // Locks in one order everywhere (Preferences, sheets, printing), or two tests can wait on each other forever.
        let prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        Guard::clean(&mut d);
        for (num, first) in [(GUAR, "Bsguar"), (KID, "Bskid")] {
            d.execute("DROP TEMPORARY TABLE IF EXISTS t9996", ()).unwrap();
            d.execute("CREATE TEMPORARY TABLE t9996 AS SELECT * FROM patient WHERE PatNum=21", ()).unwrap();
            d.execute(&format!("UPDATE t9996 SET PatNum={num}, Guarantor={GUAR}, LName='Zztest', FName='{first}', Preferred='', MiddleI='', PriProv=1, SuperFamily=0, EstBalance=0, BalTotal=0, InsEst=0, ClinicNum=0"), ()).unwrap();
            d.execute("INSERT INTO patient SELECT * FROM t9996", ()).unwrap();
        }
        let day = (chrono::Local::now().date_naive() - chrono::Duration::days(7)).format("%Y-%m-%d").to_string();
        d.execute(&format!("INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty,ClinicNum) VALUES (998096,{GUAR},'{day}',140,2,1,1,'3','O','{day}',0,1,0)"), ()).unwrap();
        d.execute(
            &format!(
                "INSERT INTO statement (StatementNum,PatNum,DateSent,DateRangeFrom,DateRangeTo,Note,NoteBold,Mode_,SinglePatient,IsSent,StatementType,SmsSendStatus) VALUES \
                 (99996,{GUAR},'{day}','2026-01-01','2026-12-31','Bstest mail','',0,0,0,'NotSet',0),\
                 (99997,{KID},'{day}','2026-01-01','2026-12-31','Bstest in person','',1,1,0,'NotSet',0),\
                 (99998,{GUAR},'{day}','2026-01-01','2026-12-31','Bstest sent','',0,0,1,'NotSet',0)"
            ),
            (),
        )
        .unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        printing::OPENED.lock().unwrap().clear();
        Guard(turn, prefs)
    }

    fn clean(d: &mut cd_db::Db) {
        let pats = format!("{GUAR},{KID}");
        d.execute(&format!("DELETE FROM statementprod WHERE StatementNum IN (SELECT StatementNum FROM statement WHERE PatNum IN ({pats}))"), ()).unwrap();
        d.execute(&format!("DELETE FROM document WHERE PatNum IN ({pats})"), ()).unwrap();
        d.execute(&format!("DELETE FROM statement WHERE PatNum IN ({pats})"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({pats})"), ()).unwrap();
        d.execute("DELETE FROM procedurelog WHERE ProcNum=998096", ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum IN ({pats})"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum IN ({pats})"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        for p in printing::OPENED.lock().unwrap().drain(..) {
            let _ = std::fs::remove_file(p);
        }
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-billing-send");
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
fn billing_send_prints_marks_sent_and_reports_skipped() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).switch_module(Module::Manage).unwrap();
    h.run_steps(4);
    h.get_by_label("Billing").click();
    h.run_steps(4);
    // Only this test's three statements selected (other tests' unsent statements may be in the list).
    {
        let b = main(&mut h).billing.as_mut().expect("billing opened");
        let l = b.list.as_mut().expect("the list opens when unsent statements exist");
        let mine: Vec<usize> = l.rows.iter().enumerate().filter(|(_, r)| [99996, 99997].contains(&r.statement_num)).map(|(i, _)| i).collect();
        assert_eq!(mine.len(), 2, "the two unsent ones are listed");
        l.selected = mine;
    }
    press(&mut h, "Send");
    // "Please be prepared to wait ..." Yes (the SMS template isn't blank in cdtest).
    assert!(h.query_by_label_contains("Please be prepared to wait").is_some(), "the wait question");
    press(&mut h, "Yes");
    h.run_steps(6);
    let notice = main(&mut h).billing.as_ref().and_then(|b| b.notice.clone()).unwrap_or_default();
    assert_eq!(notice, "Printed: 2\r\nEmailed: 0\r\nSentElect: 0\r\nTexted: 0", "{:?}", main(&mut h).billing.as_ref().and_then(|b| b.error.clone()));
    assert_eq!(main(&mut h).billing.as_ref().unwrap().send_counts, (2, 0, 0, 0));
    assert_eq!(one(&mut h, "SELECT CONCAT(SUM(IsSent),',',SUM(DocNum<>0)) FROM statement WHERE StatementNum IN (99996,99997)"), "2,2");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM document WHERE PatNum IN ({GUAR},{KID}) AND Description='Statement'")), "2");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM statementprod WHERE StatementNum IN (99996,99997)"), "0", "the batch writes no production rows, as in 24.3");
    let opened = printing::OPENED.lock().unwrap().clone();
    assert_eq!(opened.len(), 1, "the master document opened for printing");
    assert!(std::fs::read(&opened[0]).unwrap().starts_with(b"%PDF"));
    press(&mut h, "OK");
    // The already sent statement through the core: skipped, with 24.3's message and list.
    let r = main(&mut h).session.billing_send(&[99998], false).unwrap();
    assert_eq!(r.message, "Skipped due to miscellaneous error: 1\r\nPrinted: 0\r\nEmailed: 0\r\nSentElect: 0\r\nTexted: 0\r\n\r\nWould you like to see skipped patnums?");
    assert_eq!(r.skipped_list, format!("Skipped Patients...\r\nPatNum: {GUAR} (Misc) Statement was adjusted elsewhere."));
    assert!(r.master.is_none());
    // Nothing selected.
    {
        let b = main(&mut h).billing.as_mut().unwrap();
        b.list.as_mut().unwrap().selected.clear();
    }
    press(&mut h, "Send");
    assert_eq!(main(&mut h).billing.as_ref().and_then(|b| b.notice.clone()).as_deref(), Some("Please select items first."));
}
