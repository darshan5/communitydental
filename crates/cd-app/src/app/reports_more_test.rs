//! Reports > Standard, the reports added in reports_more and report_more: This Month runs the monthly Production and
//! Income report, the provider report runs from More Options, Outstanding Insurance Claims fills its grid, Custom Aging
//! refreshes and prints, Treatment Finder fills. Reports only read; their "report run" audit rows are removed after.
use super::shell::Main;
use super::{App, Screen};
use cd_core::report_daily::prod_inc::ProdIncMode;
use cd_db::Settings;
use chrono::Datelike;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-reports-more");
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
fn click(h: &mut Ui, label: &str) {
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no {label}")).click();
    h.run_steps(3);
}
fn open(h: &mut Ui, name: &str) {
    let m = main(h);
    let d = super::reports_daily::open(name, &mut m.session)
        .or_else(|| super::reports_more::open(name, &mut m.session))
        .unwrap_or_else(|| panic!("{name} has a window"))
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    m.reports.as_mut().unwrap().dialog = Some(d);
    h.run_steps(4);
}

/// Removes this test's audit rows (with their hashes) above the number taken at the start.
struct Guard(i64);
impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut db) = cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }) {
            let _ = db.execute(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 \
                AND l.LogText IN ('Production and Income report run for this month.','Outstanding Insurance Claims report run.','Custom Aging report run','Treatment Finder report run.')",
                (self.0,),
            );
        }
    }
}

#[test]
fn reports_more_windows() {
    let mut h = started();
    let max = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let _g = Guard(max);
    main(&mut h).open_reports().unwrap();
    // This Month: the monthly report at once, one row per day.
    open(&mut h, "ODThisMonth");
    {
        let st = main(&mut h).reports.as_mut().unwrap();
        let out = st.output.take().expect("the monthly report");
        assert_eq!(out.title, "Monthly Production and Income");
        let today = chrono::Local::now().date_naive();
        let days = today.with_day(1).unwrap();
        let next = days.checked_add_months(chrono::Months::new(1)).unwrap();
        assert_eq!(out.tables[0].rows.len() as i64, (next - days).num_days());
        assert!(out.footer[0].starts_with("Total Production (Production + Scheduled + Adjustments"), "{:?}", out.footer);
    }
    // The provider report from the options.
    {
        let s = &mut main(&mut h).session;
        let mut o = s.prod_inc_open(ProdIncMode::Daily).unwrap();
        s.prod_inc_set_mode(&mut o, ProdIncMode::Annual);
        assert!(o.from.starts_with("1/1/"), "Annual sets the year: {}", o.from);
        s.prod_inc_set_mode(&mut o, ProdIncMode::Provider);
        o.from = "1/1/2026".into();
        let out = s.prod_inc_run(&o).unwrap();
        assert_eq!(out.title, "Provider Production and Income");
        assert_eq!(out.tables[0].columns[0].heading, "Provider");
    }
    // Outstanding Insurance Claims: the sent claims 30 days old and older, in the display field columns.
    open(&mut h, "ODOutstandingInsClaims");
    assert!(h.query_all_by_label("Carrier").count() >= 2, "the filter and the column");
    let sent30: i64 = {
        let today = main(&mut h).session.today() - chrono::Duration::days(30);
        main(&mut h).session.db.rows("SELECT COUNT(*) FROM claim WHERE ClaimStatus='S' AND DateSent<=?", (today.format("%Y-%m-%d").to_string(),)).unwrap()[0][0].as_i64()
    };
    let label = format!("{} {}", sent30, if sent30 == 1 { "claim" } else { "claims" });
    h.get_by_label(label.as_str());
    click(&mut h, "Close");
    // Custom Aging: Refresh fills the grid, Print shows the report.
    open(&mut h, "ODCustomAging");
    click(&mut h, "Refresh");
    h.get_by_label("Totals:");
    click(&mut h, "Print");
    {
        let st = main(&mut h).reports.as_mut().unwrap();
        let out = st.output.take().expect("the custom aging report");
        assert_eq!(out.title, "Custom Aging of Accounts Receivable");
        assert_eq!(out.tables[0].columns[0].heading, "GUARANTOR");
    }
    h.run_steps(2);
    click(&mut h, "Close");
    // Treatment Finder: filled on open.
    open(&mut h, "ODTreatmentFinder");
    h.get_by_label("Insurance Carrier");
    click(&mut h, "Close");
    let logs = main(&mut h)
        .session
        .db
        .rows(
            "SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>? AND PermType=22 AND LogText IN ('Outstanding Insurance Claims report run.','Custom Aging report run','Treatment Finder report run.')",
            (max,),
        )
        .unwrap()[0][0]
        .as_i64();
    assert_eq!(logs, 3, "one audit entry per window");
}

/// Removes the second test's audit rows (with their hashes).
struct Guard2(i64);
impl Drop for Guard2 {
    fn drop(&mut self) {
        if let Ok(mut db) = cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }) {
            let _ = db.execute(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 \
                AND l.LogText IN ('Provider Payroll Summary report run.','Provider Payroll Detailed report run.','Daily Net Prod report run.','Monthly Production Goal report run.','ReferredProcTracking report run.')",
                (self.0,),
            );
        }
    }
}

fn open2(h: &mut Ui, name: &str) {
    let m = main(h);
    let d = super::reports_more2::open(name, &mut m.session).unwrap_or_else(|| panic!("{name} has a window")).unwrap_or_else(|e| panic!("{name}: {e}"));
    m.reports.as_mut().unwrap().dialog = Some(d);
    h.run_steps(4);
}

fn take_output(h: &mut Ui, what: &str) -> cd_core::report::ReportOutput {
    let st = main(h).reports.as_mut().unwrap();
    let out = st.output.take().unwrap_or_else(|| panic!("the {what} report: {:?}", st.notice));
    // The options window shows again once the viewer is gone.
    h.run_steps(3);
    out
}

#[test]
fn reports_more2_windows() {
    let mut h = started();
    let max = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let _g = Guard2(max);
    main(&mut h).open_reports().unwrap();
    // Provider Payroll Summary: All providers, the summary columns.
    open2(&mut h, "ODProviderPayrollSummary");
    h.query_all_by_label("All").next().expect("the All box").click();
    h.run_steps(2);
    click(&mut h, "OK");
    let out = take_output(&mut h, "payroll");
    assert_eq!(out.title, "Provider Payroll Production and Income");
    assert_eq!(out.subtitles[2], "All Providers");
    click(&mut h, "Close");
    // Without a provider, 24.3's message.
    open2(&mut h, "ODProviderPayrollDetailed");
    click(&mut h, "OK");
    let notice = main(&mut h).reports.as_ref().unwrap().notice.clone();
    assert_eq!(notice.as_deref(), Some("At least one provider must be selected."));
    main(&mut h).reports.as_mut().unwrap().notice = None;
    h.run_steps(2);
    click(&mut h, "Close");
    // Net Production Detail Daily: Transactional Today.
    open2(&mut h, "ODNetProdDetailDaily");
    h.query_all_by_label("All").next().expect("the All box").click();
    h.run_steps(2);
    click(&mut h, "OK");
    let st = main(&mut h).reports.as_mut().unwrap();
    match st.output.take() {
        Some(out) => assert_eq!(out.title, "Provider Payroll Transactional Report"),
        // The pay period may end today, which 24.3 refuses without the snapshot preference.
        None => assert!(st.notice.as_deref().is_some_and(|n| n.starts_with("Cannot run this report for a date range with today's date.")), "{:?}", st.notice),
    }
    st.notice = None;
    h.run_steps(3);
    click(&mut h, "Close");
    // Monthly Production Goal: this month, one row per day and the total.
    open2(&mut h, "ODMonthlyProductionGoal");
    click(&mut h, "OK");
    let out = take_output(&mut h, "production goal");
    assert_eq!(out.title, "Monthly Production Goal");
    let today = main(&mut h).session.today();
    let days = (today.with_day(1).unwrap().checked_add_months(chrono::Months::new(1)).unwrap() - today.with_day(1).unwrap()).num_days() as usize;
    assert_eq!(out.tables[0].rows.len(), days);
    click(&mut h, "Close");
    // Referred Proc Tracking fills on open; the newer layout's reports 24.3 doesn't know give its message.
    open2(&mut h, "ODReferredProcTracking");
    h.get_by_label("Referred To");
    click(&mut h, "Close");
    let e = super::reports_more2::open("ODProductionByProcedure", &mut main(&mut h).session).unwrap().err();
    assert_eq!(e.as_deref(), Some("Error finding the report"));
    let logs = main(&mut h)
        .session
        .db
        .rows(
            "SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>? AND PermType=22 AND LogText IN ('Provider Payroll Summary report run.','Provider Payroll Detailed report run.','Daily Net Prod report run.','Monthly Production Goal report run.','ReferredProcTracking report run.')",
            (max,),
        )
        .unwrap()[0][0]
        .as_i64();
    assert_eq!(logs, 5, "one audit entry per window");
}
