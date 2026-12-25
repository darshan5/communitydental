//! The daily reports with clinics on: the options window shows the clinic list with "All (Includes hidden)"; the
//! reports start with every clinic picked at headquarters, filter on the clinics picked, add the Clinic column and the
//! clinic subtitle. Clinics are turned on only for this test (with the Preferences lock) and put back on drop, with its
//! own clinics 9885/9886 (9886 hidden), patient 9895 and adjustments 9885-9887.
use super::shell::Main;
use super::{App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-reports-clinics");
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

struct Guard {
    clinics_pref: String,
    max_log: i64,
}

impl Guard {
    fn new() -> Guard {
        let mut db = cd_db::Db::connect(&settings()).unwrap();
        let clinics_pref = db.pref("EasyNoClinics").unwrap().unwrap_or_default();
        let max_log = db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let g = Guard { clinics_pref, max_log };
        g.clean(&mut db);
        for sql in [
            "INSERT INTO clinic (ClinicNum,Description,Abbr,IsHidden,ItemOrder) VALUES (9885,'Zzrct One','Zzrct1',0,98),(9886,'Zzrct Two','Zzrct2',1,99)",
            "CREATE TEMPORARY TABLE kp SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9895,Guarantor=9895,LName='Zzrctkit',FName='Ann',ClinicNum=9885",
            "INSERT INTO patient SELECT * FROM kp",
            "DROP TEMPORARY TABLE kp",
            "INSERT INTO adjustment (AdjNum,AdjDate,AdjAmt,PatNum,AdjType,ProvNum,AdjNote,ClinicNum,ProcDate,DateEntry) VALUES \
             (9885,'2026-12-21',11,9895,2,1,'Zzrct a',9885,'2026-12-21','2026-12-21'),(9886,'2026-12-21',22,9895,2,1,'Zzrct b',9886,'2026-12-21','2026-12-21'),\
             (9887,'2026-12-21',33,9895,2,1,'Zzrct c',0,'2026-12-21','2026-12-21')",
            "UPDATE preference SET ValueString='0' WHERE PrefName='EasyNoClinics'",
        ] {
            db.execute(sql, ()).unwrap();
        }
        g
    }

    fn clean(&self, db: &mut cd_db::Db) {
        for sql in [
            "DELETE FROM adjustment WHERE AdjNum IN (9885,9886,9887)",
            "DELETE FROM patientnote WHERE PatNum=9895",
            "DELETE FROM patient WHERE PatNum=9895",
            "DELETE FROM clinic WHERE ClinicNum IN (9885,9886)",
        ] {
            let _ = db.execute(sql, ());
        }
        let _ = db.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 AND (l.LogText='Adjustments report run.' OR l.LogText LIKE 'Production and Income report%' OR l.LogText LIKE 'Aging%')",
            (self.max_log,),
        );
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut db) = cd_db::Db::connect(&settings()) {
            self.clean(&mut db);
            let _ = db.execute("UPDATE preference SET ValueString=? WHERE PrefName='EasyNoClinics'", (self.clinics_pref.clone(),));
        }
    }
}

#[test]
fn daily_adjustments_with_clinics() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    cd_core::clinics::set_current_raw(0);
    // The window: the clinic list under the providers.
    main(&mut h).open_reports().unwrap();
    {
        let m = main(&mut h);
        let d = super::reports_daily::open("ODAdjustments", &mut m.session).unwrap().unwrap();
        m.reports.as_mut().unwrap().dialog = Some(d);
    }
    h.run_steps(4);
    assert!(h.query_by_label("All (Includes hidden)").is_some(), "the clinics' All box");
    assert!(h.query_by_label("Zzrct1").is_some(), "the visible clinic is listed");
    assert!(h.query_by_label("Zzrct2").is_none(), "the hidden clinic is not listed");
    main(&mut h).reports.as_mut().unwrap().dialog = None;
    h.run_steps(2);

    let s = &mut main(&mut h).session;
    let mut o = s.adj_sheet_open().unwrap();
    assert!(o.daily.clinics.enabled);
    assert!(o.daily.clinics.all, "headquarters starts with every clinic");
    assert_eq!(o.daily.clinics.items[0], "Unassigned");
    o.daily.from = "12/21/2026".into();
    o.daily.to = "12/21/2026".into();
    // All clinics, the hidden one included.
    let out = s.adj_sheet_run(&o).unwrap();
    assert!(out.subtitles.iter().any(|x| x == "All Clinics (includes hidden)"), "{:?}", out.subtitles);
    let t = &out.tables[0];
    assert_eq!(t.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>()[3], "Clinic");
    let mine: Vec<String> = t.rows.iter().filter(|r| r[1].starts_with("Zzrctkit")).map(|r| r[3].clone()).collect();
    assert_eq!(mine.len(), 3, "{:?}", t.rows);
    assert!(mine.contains(&"Zzrct2(hidden)".to_string()));
    // One clinic only.
    let row = o.daily.clinics.items.iter().position(|x| x == "Zzrct1").unwrap();
    o.daily.clinics.set_all(false);
    o.daily.clinics.toggle(row);
    let out = s.adj_sheet_run(&o).unwrap();
    assert!(out.subtitles.iter().any(|x| x == "Zzrct1"), "{:?}", out.subtitles);
    let mine: Vec<String> = out.tables[0].rows.iter().filter(|r| r[1].starts_with("Zzrctkit")).map(|r| r[3].clone()).collect();
    assert_eq!(mine, vec!["Zzrct1".to_string()]);
    // Nothing picked: 24.3's message.
    o.daily.clinics.set_all(false);
    assert_eq!(s.adj_sheet_run(&o).unwrap_err().0, "At least one clinic must be selected.");
}

#[test]
fn production_income_and_aging_with_clinics() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    cd_core::clinics::set_current_raw(0);
    use cd_core::report_daily::prod_inc::ProdIncMode;
    let s = &mut main(&mut h).session;
    // Daily with clinic info and the breakdown: one table per clinic, then the clinic totals.
    let mut o = s.prod_inc_open(ProdIncMode::Daily).unwrap();
    assert!(o.clinics.enabled && o.clinics.all);
    o.from = "12/21/2026".into();
    o.to = "12/21/2026".into();
    o.all_provs = true;
    o.clinic_info = true;
    o.clinic_breakdown = true;
    let out = s.prod_inc_run(&o).unwrap();
    assert!(out.subtitles.iter().any(|x| x == "All Clinics (includes hidden)"), "{:?}", out.subtitles);
    let titles: Vec<String> = out.tables.iter().map(|t| t.title.clone()).collect();
    assert!(titles.iter().any(|t| t.ends_with("Zzrct One")), "{titles:?}");
    assert!(titles.iter().any(|t| t.ends_with("Zzrct Two (hidden)")), "{titles:?}");
    assert!(titles.iter().any(|t| t == "Clinic Totals"), "{titles:?}");
    // One clinic: only its rows, with its name in the Clinic column.
    let row = o.clinics.items.iter().position(|x| x == "Zzrct1").unwrap();
    o.clinics.set_all(false);
    o.clinics.toggle(row);
    let out = s.prod_inc_run(&o).unwrap();
    let mine: Vec<String> = out.tables.iter().flat_map(|t| t.rows.iter()).filter(|r| r.len() > 4 && r[1].starts_with("Zzrctkit")).map(|r| r[4].clone()).collect();
    assert_eq!(mine, vec!["Zzrct One".to_string()]);
    // Nothing picked: the message.
    o.clinics.set_all(false);
    assert_eq!(s.prod_inc_run(&o).unwrap_err().0, "At least one clinic must be selected.");
    // Monthly with the breakdown: a table per clinic and the totals.
    let mut m = s.prod_inc_open(ProdIncMode::Monthly).unwrap();
    m.from = "12/01/2026".into();
    m.to = "12/31/2026".into();
    m.all_provs = true;
    m.clinic_breakdown = true;
    let out = s.prod_inc_run(&m).unwrap();
    let titles: Vec<String> = out.tables.iter().map(|t| t.title.clone()).collect();
    assert!(titles.iter().any(|t| t.ends_with("Zzrct One")) && titles.iter().any(|t| t == "Totals"), "{titles:?}");
    // Aging of A/R: "Unassigned" first, All at headquarters; one clinic gives its subtitle.
    let mut a = s.rpt_aging_defaults().unwrap();
    assert!(a.clinics.enabled && a.clinics.all);
    assert_eq!(a.clinics.items[0], "Unassigned");
    let row = a.clinics.items.iter().position(|x| x == "Zzrct1").unwrap();
    a.clinics.all = false;
    a.clinics.sel = vec![row];
    let out = s.rpt_aging(&a).unwrap();
    assert!(out.subtitles.iter().any(|x| x == "Zzrct1"), "{:?}", out.subtitles);
    a.clinics.sel.clear();
    assert_eq!(s.rpt_aging(&a).unwrap_err().0, "At least one clinic must be selected.");
}

/// The payment plan, charge and unearned split of the part-3 test, removed even when it fails.
struct Part3Rows;

impl Part3Rows {
    fn clean(db: &mut cd_db::Db) {
        for sql in [
            "DELETE FROM paysplit WHERE SplitNum=8895",
            "DELETE FROM payment WHERE PayNum=8895",
            "DELETE FROM payplancharge WHERE PayPlanChargeNum=8895",
            "DELETE FROM payplan WHERE PayPlanNum=8895",
        ] {
            let _ = db.execute(sql, ());
        }
    }
}

impl Drop for Part3Rows {
    fn drop(&mut self) {
        let mut db = cd_db::Db::connect(&settings()).unwrap();
        Part3Rows::clean(&mut db);
    }
}

/// Part 3: Payment Plans split by clinic with its Totals table, Unearned Accounts and Insurance Overpaid with the
/// clinic subtitle, Claims Not Sent and Overpaid Procedures with the clinic picker (All Clinics).
#[test]
fn payment_plans_unearned_and_claim_reports_with_clinics() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let _p = Part3Rows;
    let mut h = started();
    cd_core::clinics::set_current_raw(0);
    let s = &mut main(&mut h).session;
    Part3Rows::clean(&mut s.db);
    for sql in [
        "INSERT INTO payplan (PayPlanNum,PatNum,Guarantor,PayPlanDate,APR,Note,PlanNum,CompletedAmt,InsSubNum,PaySchedule,NumberOfPayments,PayAmt,DownPayment,IsClosed,Signature,SigIsTopaz,PlanCategory,IsDynamic,ChargeFrequency,DatePayPlanStart,IsLocked,DateInterestStart,DynamicPayPlanTPOption,MobileAppDeviceNum) \
         VALUES (8895,9895,9895,'2026-12-21',0,'',0,0,0,0,0,0,0,0,'',0,0,0,0,'0001-01-01',0,'0001-01-01',0,0)",
        "INSERT INTO payplancharge (PayPlanChargeNum,PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,Interest,Note,ProvNum,ClinicNum,ChargeType,ProcNum,SecDateTEntry,StatementNum,FKey,LinkType,IsOffset) \
         VALUES (8895,8895,9895,9895,'2026-12-21',150,0,'',1,9885,0,0,'2026-12-21',0,0,0,0)",
        "INSERT INTO payment (PayNum,PayType,PayDate,PayAmt,CheckNum,PatNum,ClinicNum,DateEntry) VALUES (8895,69,'2026-12-21',40,'',9895,9885,'2026-12-21')",
        "INSERT INTO paysplit (SplitNum,SplitAmt,PatNum,DatePay,PayNum,ProvNum,ClinicNum,DateEntry,UnearnedType) VALUES (8895,40,9895,'2026-12-21',8895,1,9885,'2026-12-21',284)",
    ] {
        s.db.execute(sql, ()).unwrap();
    }
    let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
    // Payment Plans: at headquarters every row is picked; the plan shows under its clinic, then the Totals table.
    let mut o = s.rpt_pay_plans_defaults();
    assert!(o.clinics.enabled && o.clinics.all);
    o.date_start = day;
    o.date_end = day;
    let out = s.rpt_pay_plans(&o).unwrap();
    let t = out.tables.iter().find(|t| t.title == "Zzrct1").expect("the clinic's table");
    assert!(t.rows.iter().any(|r| r[1].contains("Zzrctkit")));
    let tot = out.tables.last().unwrap();
    assert_eq!(tot.title, "Totals");
    assert!(tot.rows.iter().any(|r| r[0] == "Zzrct1" && r[1] == "150.00"), "{:?}", tot.rows);
    // Only "Unassigned": the plan is left out.
    o.clinics.set_all(false);
    o.clinics.sel = vec![0];
    let out = s.rpt_pay_plans(&o).unwrap();
    assert!(!out.tables.iter().any(|t| t.title == "Zzrct1"));
    o.clinics.sel.clear();
    assert_eq!(s.rpt_pay_plans(&o).unwrap_err().0, "Please select at least one clinic.");
    // Unearned Accounts: the Clinic column and "All Clinics"; one clinic filters and names it.
    let mut u = s.rpt_unearned_defaults(cd_core::report_monthly::UnearnedKind::Accounts).unwrap();
    assert!(u.clinics.all && u.clinics.sel.is_empty(), "All clears the list");
    let out = s.rpt_unearned(&u).unwrap();
    assert!(out.subtitles.contains(&"All Clinics".to_string()));
    assert_eq!(out.tables[0].columns[2].heading, "Clinic");
    assert!(out.tables[0].rows.iter().any(|r| r[0].starts_with("Zzrctkit") && r[2] == "Zzrct1"));
    u.clinics.all = false;
    u.clinics.sel = vec![u.clinics.clinics.iter().position(|c| c.clinic_num == 9885).unwrap()];
    let out = s.rpt_unearned(&u).unwrap();
    assert!(out.subtitles.contains(&"Zzrct1".to_string()));
    assert!(out.tables[0].rows.iter().all(|r| r[2] == "Zzrct1"));
    u.clinics.sel.clear();
    assert_eq!(s.rpt_unearned(&u).unwrap_err().0, "At least one clinic must be selected.");
    // Insurance Overpaid: the clinic subtitle; groups by procedure by default, as 24.3.
    let io = s.rpt_ins_overpaid_defaults();
    assert!(io.group_by_proc);
    assert!(s.rpt_ins_overpaid(&io).unwrap().subtitles.contains(&"All Clinics".to_string()));
    // Claims Not Sent and Overpaid Procedures: the picker's "All Clinics", the Clinic column first.
    let mut c = s.rpt_claims_not_sent_defaults();
    c.clinics.select_all();
    let out = s.rpt_claims_not_sent(&c).unwrap();
    assert!(out.subtitles.contains(&"All Clinics".to_string()));
    assert_eq!(out.tables[0].columns[0].heading, "Clinic");
    c.clinics.sel.clear();
    assert_eq!(s.rpt_claims_not_sent(&c).unwrap_err().0, "At least one clinic must be selected.");
    let mut p = s.rpt_proc_overpaid_defaults();
    p.clinics.select_all();
    assert!(s.rpt_proc_overpaid(&p).unwrap().subtitles.contains(&"All Clinics".to_string()));
}
