//! The Chart leftovers on cdtest, with a test patient of our own (9640): Edit Procedure's Time Start saved as 24.3's
//! SetMiscDateAndTimeEditFields does, the Chart's Set Complete for a guarantor of another patient's payment plan (no
//! longer refused), and the ortho chart's case information rows and Auto Note check. Everything the test adds is
//! removed afterwards, also when it fails part way.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9640;
const KID: i64 = 9641;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-chart-more2");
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
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

struct Guard {
    max_sl: i64,
    max_sig: i64,
}
impl Guard {
    fn new() -> (Guard, i64) {
        let mut d = Db::connect(&settings()).unwrap();
        let max_sl = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let max_sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let g = Guard { max_sl, max_sig };
        g.clean();
        d.execute("INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType) VALUES (?,'Zzchmore','Gus','1980-02-03',0,?,1,40)", (PAT, PAT)).unwrap();
        d.execute("INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType) VALUES (?,'Zzchmore','Kid','2012-02-03',0,?,1,40)", (KID, PAT)).unwrap();
        d.execute("INSERT INTO payplan (PatNum,Guarantor,PayPlanDate,APR,Note,CompletedAmt,PlanNum) VALUES (?,?,'2026-12-01',0,'zzchmore',0,0)", (KID, PAT)).unwrap();
        d.execute("INSERT INTO procedurelog (PatNum,ProcDate,ProcStatus,ProvNum,CodeNum,UnitQty,DateTP,ProcFee,ProcTime,IcdVersion) VALUES (?,'2026-12-20',1,1,25,1,'2026-12-20',50,'10:15:00',10)", (PAT,)).unwrap();
        let proc = d.rows("SELECT MAX(ProcNum) FROM procedurelog WHERE PatNum=?", (PAT,)).unwrap()[0][0].as_i64();
        d.execute("INSERT INTO patientnote (PatNum,DateOrthoPlacementOverride,OrthoMonthsTreatOverride) VALUES (?,'2025-03-10',-1)", (PAT,)).unwrap();
        (g, proc)
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM procnote WHERE PatNum IN (9640,9641)",
            "DELETE FROM claimproc WHERE PatNum IN (9640,9641)",
            "DELETE FROM procedurelog WHERE PatNum IN (9640,9641)",
            "DELETE FROM recall WHERE PatNum IN (9640,9641)",
            "DELETE FROM payplan WHERE PatNum IN (9640,9641)",
            "DELETE FROM orthochart WHERE OrthoChartRowNum IN (SELECT OrthoChartRowNum FROM orthochartrow WHERE PatNum IN (9640,9641))",
            "DELETE FROM orthochartrow WHERE PatNum IN (9640,9641)",
            "DELETE FROM orthochartlog WHERE PatNum IN (9640,9641)",
            "DELETE FROM patientnote WHERE PatNum IN (9640,9641)",
            "DELETE FROM patient WHERE PatNum IN (9640,9641)",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > ? AND l.PatNum IN (9640,9641)", (self.max_sl,));
        let _ = d.execute("DELETE FROM signalod WHERE SignalNum > ? AND FKey IN (9640,9641)", (self.max_sig,));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn chart_leftovers() {
    // Set Complete reads AllowSettingProcsComplete; the preference tests change it.
    let _prefs_turn = super::super::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (_g, proc) = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(2);
    h.get_all_by_role_and_label(Role::Button, "Chart").last().unwrap().click();
    h.run_steps(4);

    // ---- Edit Procedure: Time Start "2:45 PM" is saved as 14:45 (PIn.DateT), the Medical tab's loaded values kept.
    main(&mut h).edit_procedure(proc).unwrap();
    h.run_steps(6);
    {
        let w = main(&mut h).proc_edit.as_mut().expect("Edit Procedure");
        assert_eq!(w.fields.time_start, "10:15 AM");
        w.fields.time_start = "2:45 PM".into();
    }
    h.run_steps(6);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    if let Some(w) = main(&mut h).proc_edit.as_ref() {
        panic!("the window stays open: {:?} {:?} {:?}", w.error, w.question, w.message);
    }
    assert_eq!(one(&format!("SELECT TIME_FORMAT(ProcTime, '%H:%i'), IcdVersion FROM procedurelog WHERE ProcNum={proc}")), "14:45|10");

    // ---- A typed time that is not a time is refused (AreTimesValid without medical insurance).
    let mut w = super::super::proc_edit::ProcEditWindow::open(&mut main(&mut h).session, proc).unwrap();
    w.fields.time_start = "half past".into();
    let r = main(&mut h).session.proc_edit_save(&mut w.view, &mut w.fields, &[], false);
    assert_eq!(r.err().map(|e| e.0).as_deref(), Some("Start time is invalid."));

    // ---- Set Complete for a guarantor of another patient's payment plan.
    let apc = one("SELECT ValueString FROM preference WHERE PrefName='AllowSettingProcsComplete'");
    let mut d = Db::connect(&settings()).unwrap();
    d.execute("UPDATE preference SET ValueString='1' WHERE PrefName='AllowSettingProcsComplete'", ()).unwrap();
    let res = main(&mut h).session.chart_set_status(PAT, &[proc], cd_model::ProcStat::C, "", &[]);
    d.execute("UPDATE preference SET ValueString=? WHERE PrefName='AllowSettingProcsComplete'", (apc.clone(),)).unwrap();
    assert!(res.is_ok(), "{:?}", res.err());
    assert_eq!(one(&format!("SELECT ProcStatus FROM procedurelog WHERE ProcNum={proc}")), "2");

    // ---- The ortho chart: the case information rows (FillOrtho) and Auto Note with no cell picked.
    let oci = one("SELECT ValueString FROM preference WHERE PrefName='OrthoCaseInfoInOrthoChart'");
    d.execute("UPDATE preference SET ValueString='1' WHERE PrefName='OrthoCaseInfoInOrthoChart'", ()).unwrap();
    main(&mut h).ortho_chart_open(PAT, 0);
    d.execute("UPDATE preference SET ValueString=? WHERE PrefName='OrthoCaseInfoInOrthoChart'", (oci.clone(),)).unwrap();
    h.run_steps(6);
    {
        let wn = main(&mut h).ortho_chart.win.as_ref().expect("the ortho chart opens");
        let s = main_rows(wn);
        assert!(s.contains("Date Start: =3/10/2025"), "{s}");
        assert!(s.contains("Tx Months Total: ="), "{s}");
    }
    h.get_all_by_role_and_label(Role::Button, "Auto Note").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).ortho_chart.notice.as_deref().unwrap_or("").contains("Please select an editable Ortho Chart cell first.") || h.query_by_label_contains("Please select an editable Ortho Chart cell first.").is_some());
    main(&mut h).ortho_chart.notice = None;
    h.run_steps(2);
    h.get_all_by_role_and_label(Role::Button, "Cancel").last().unwrap().click();
    h.run_steps(6);
}

fn main_rows(wn: &super::super::ortho_chart::Win) -> String {
    wn.case_info.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(";")
}
