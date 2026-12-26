//! The classic Payment Plan Terms printout (payment plan sheets off) on test patients of our own (9977-9979): an old
//! patient plan of 37 rows prints on two pages from its preview, with the Printing log entry; a dynamic plan awaiting
//! completion shows its planned charges ("TBD") with the provider column. Print jobs go to the test hook. Everything
//! the test adds is removed afterwards, also when it fails part way.
use super::printing::{HOOK, TEST_TURN};
use super::shell::Main;
use super::{App, Screen};
use cd_core::sheets_print::Op;
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9977;
const GUAR: i64 = 9978;
const DYN_PAT: i64 = 9979;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-pp-terms");
    app.connect(settings());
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
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn texts(doc: &cd_core::sheets_print::Doc, page: usize) -> Vec<String> {
    doc.pages[page].ops.iter().filter_map(|o| if let Op::Text(t) = o { Some(t.text.clone()) } else { None }).collect()
}

struct Guard {
    pref: String,
    max_log: i64,
    started: String,
    plan: i64,
    dyn_plan: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let pref = d.rows("SELECT ValueString FROM preference WHERE PrefName = 'PayPlansUseSheets'", ()).unwrap()[0][0].as_str().to_string();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let started = d.rows("SELECT DATE_FORMAT(NOW(),'%Y-%m-%d %H:%i:%s')", ()).unwrap()[0][0].as_str().to_string();
        let mut g = Guard { pref, max_log, started, plan: 0, dyn_plan: 0 };
        g.clean();
        d.execute(
            &format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES ({PAT},'Zzptkit','Pat',{GUAR},0,1,39,'1990-01-01'),({GUAR},'Zzptkit','Gail',{GUAR},0,1,39,'1965-01-01'),({DYN_PAT},'Zzptkit','Dee',{DYN_PAT},0,1,39,'1985-01-01')"),
            (),
        )
        .unwrap();
        d.execute(&format!("INSERT INTO payplan (PatNum,Guarantor,PayPlanDate,APR,Note,PaySchedule,NumberOfPayments,PayAmt,Signature,IsDynamic,ChargeFrequency,DatePayPlanStart,DateInterestStart) VALUES ({PAT},{GUAR},'2026-01-15',12,'First line of the note.\\r\\nSecond line.',0,36,0,'',0,3,'2026-02-01','0001-01-01')"), ()).unwrap();
        g.plan = d.rows("SELECT LAST_INSERT_ID()", ()).unwrap()[0][0].as_i64();
        let charges: Vec<String> = (0..36)
            .map(|i| format!("({},{GUAR},{PAT},DATE_ADD('2026-02-01',INTERVAL {i} MONTH),100,{},'',1,0)", g.plan, (3600 - 100 * i) as f64 * 0.01))
            .chain(std::iter::once(format!("({},{GUAR},{PAT},'2026-06-15',-50,0,'',1,0)", g.plan)))
            .collect();
        d.execute(&format!("INSERT INTO payplancharge (PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,Interest,Note,ProvNum,ChargeType) VALUES {}", charges.join(",")), ()).unwrap();
        let mut procs = vec![];
        for (fee, status, prov, code) in [(300, 2, 1, 2), (450, 1, 2, 4)] {
            d.execute(
                &format!("INSERT INTO procedurelog (PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty) VALUES ({DYN_PAT},'2026-11-20',{fee},{status},{prov},{code},'','','2026-11-20',0,1)"),
                (),
            )
            .unwrap();
            procs.push(d.rows("SELECT LAST_INSERT_ID()", ()).unwrap()[0][0].as_i64());
        }
        d.execute(&format!("INSERT INTO payplan (PatNum,Guarantor,PayPlanDate,APR,Note,PayAmt,Signature,IsDynamic,ChargeFrequency,DatePayPlanStart,DateInterestStart,DynamicPayPlanTPOption) VALUES ({DYN_PAT},{DYN_PAT},'2026-12-01',0,'Dynamic plan note',150,'',1,3,'2027-02-01','0001-01-01',1)"), ()).unwrap();
        g.dyn_plan = d.rows("SELECT LAST_INSERT_ID()", ()).unwrap()[0][0].as_i64();
        d.execute(&format!("INSERT INTO payplanlink (PayPlanNum,LinkType,FKey,AmountOverride,SecDateTEntry) VALUES ({0},2,{1},0,'2026-12-01 09:00:00'),({0},2,{2},0,'2026-12-01 09:00:00')", g.dyn_plan, procs[0], procs[1]), ()).unwrap();
        d.execute("UPDATE preference SET ValueString = '0' WHERE PrefName = 'PayPlansUseSheets'", ()).unwrap();
        g
    }
    fn clean(&self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        let pats = format!("{PAT},{GUAR},{DYN_PAT}");
        for sql in [
            format!("DELETE FROM payplanlink WHERE PayPlanNum IN (SELECT PayPlanNum FROM payplan WHERE PatNum IN ({pats}))"),
            format!("DELETE FROM payplancharge WHERE PayPlanNum IN (SELECT PayPlanNum FROM payplan WHERE PatNum IN ({pats}))"),
            format!("DELETE FROM payplan WHERE PatNum IN ({pats})"),
            format!("DELETE FROM procedurelog WHERE PatNum IN ({pats})"),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN ({pats})"),
            // This test's own log on and Printing entries.
            format!(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > {} AND l.PatNum = 0 AND l.LogDateTime >= '{}' AND l.LogText IN ('Report printed ', 'User: Admin has logged on.')",
                self.max_log, self.started
            ),
            format!("DELETE FROM patient WHERE PatNum IN ({pats})"),
        ] {
            let _ = d.execute(&sql, ());
        }
        if !self.pref.is_empty() {
            let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'PayPlansUseSheets'", (self.pref.clone(),));
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
        *HOOK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[test]
fn payment_plan_terms_printout() {
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    *HOOK.lock().unwrap() = Some(vec![]);
    let g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).edit_pay_plan(g.plan).unwrap();
    h.run_steps(4);
    press(&mut h, "Print");
    {
        let w = main(&mut h).pay_plan.as_ref().unwrap();
        assert!(w.error.is_none(), "{:?}", w.error);
        let doc = &w.terms.as_ref().expect("the report's preview").doc;
        assert_eq!(doc.pages.len(), 2, "37 rows and the totals run onto a second page");
        let first = texts(doc, 0);
        for t in ["Payment Plan Terms", "Zzptkit, Pat", "Zzptkit, Gail", "Total Adjustments", "-50.00", "4,216.00", "12.0", "Date", "Balance", "2/1/2026"] {
            assert!(first.contains(&t.to_string()), "page 1 shows {t}: {first:?}");
        }
        let second = texts(doc, 1);
        for t in ["Date", "1/1/2029", "3,600.00", "666.00", "4,266.00", "First line of the note.", "Second line."] {
            assert!(second.contains(&t.to_string()), "page 2 shows {t}: {second:?}");
        }
        assert!(second.iter().any(|t| t.starts_with("Signature of Guarantor: ____")));
    }
    press(&mut h, "Print");
    h.run_steps(4);
    let jobs = HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1, "one print job");
    assert_eq!((jobs[0].title.as_str(), jobs[0].pages, jobs[0].landscape), ("Report printed ", 2, false));
    let mut d = Db::connect(&settings()).unwrap();
    let logged = d.rows(&format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {} AND LogText = 'Report printed ' AND PatNum = 0", g.max_log), ()).unwrap()[0][0].as_i64();
    assert_eq!(logged, 1, "the Printing log entry");
    press(&mut h, "Close");
    assert!(main(&mut h).pay_plan.as_ref().unwrap().terms.is_none(), "the preview closed");
    main(&mut h).pay_plan = None;

    // The dynamic plan: the planned charges of the procedure awaiting completion, with the provider column.
    main(&mut h).select_patient_num(DYN_PAT).unwrap();
    main(&mut h).edit_pay_plan(g.dyn_plan).unwrap();
    h.run_steps(4);
    press(&mut h, "Print");
    {
        let w = main(&mut h).dyn_plan.as_ref().unwrap();
        assert!(w.error.is_none(), "{:?}", w.error);
        let doc = &w.terms.as_ref().expect("the report's preview").doc;
        assert_eq!(doc.pages.len(), 1);
        let t = texts(doc, 0);
        for x in ["Provider", "TBD", "HYG1", "Planned -  T4558 - A4", "#1", "750.00", "300.00", "Dynamic plan note"] {
            assert!(t.contains(&x.to_string()), "shows {x}: {t:?}");
        }
        assert!(!t.contains(&"Total Adjustments".to_string()));
    }
    press(&mut h, "Close");
    assert!(main(&mut h).dyn_plan.as_ref().unwrap().terms.is_none());
    assert_eq!(HOOK.lock().unwrap().as_ref().unwrap().len(), 1, "nothing more printed");
}
