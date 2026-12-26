//! The report preview (FormReportComplex) for a standard report: a report of 120 payment rows shows on its pages
//! with "Page n" at the bottom, the page arrows move between them, Zoom In, Zoom Out and "100" change the zoom, Wrap
//! Text lays the rows out again, Export writes 24.3's text, Print sends the pages to the test hook with the Printing
//! log entry "Report printed Daily Payments", and Close closes the preview. Reports only read; this test's own log on
//! and Printing log entries (with their hashes) are removed afterwards.
use super::printing::{HOOK, TEST_TURN};
use super::shell::Main;
use super::{App, Screen};
use cd_core::report::{col, col_r, ReportOutput, ReportTable};
use cd_core::sheets_print::Op;
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-report-print");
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
    h.run_steps(3);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(3);
}
fn preview(h: &mut Ui) -> &mut super::report_preview::ReportPreview {
    &mut main(h).reports.as_mut().expect("the reports").preview.as_mut().expect("the preview").1
}

struct Guard {
    max_log: i64,
    started: String,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        let _ = d.execute(
            &format!(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > {} AND l.PatNum = 0 AND l.LogDateTime >= '{}' AND l.LogText IN ('Report printed Daily Payments', 'Report printed Appointments', 'Report printed Balance Sheet', 'User: Admin has logged on.', 'Daily Payments report run.')",
                self.max_log, self.started
            ),
            (),
        );
        *HOOK.lock().unwrap() = None;
    }
}

fn report() -> ReportOutput {
    ReportOutput {
        title: "Daily Payments".into(),
        subtitles: vec!["Test Practice".into(), "All Providers".into()],
        tables: vec![ReportTable {
            title: "Patient Payments".into(),
            columns: vec![col("Date", 90.0), col("Paying Patient", 150.0), col("Note", 120.0), col_r("Amount", 90.0)],
            rows: (0..120)
                .map(|i| vec!["12/1/2026".into(), format!("Zzrp, Pat {i}"), if i == 0 { "A long note that wraps onto more lines".into() } else { String::new() }, "10.00".into()])
                .collect(),
            totals: Some(vec![String::new(), String::new(), String::new(), "1,200.00".into()]),
        }],
        footer: vec!["Total Patient Payments:\t$1,200.00".into()],
        layout: None,
        grid: None,
    }
}

#[test]
fn a_report_previews_pages_exports_and_prints() {
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _sheets = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    *HOOK.lock().unwrap() = Some(vec![]);
    let mut d = Db::connect(&settings()).unwrap();
    let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let started_at = d.rows("SELECT DATE_FORMAT(NOW(),'%Y-%m-%d %H:%i:%s')", ()).unwrap()[0][0].as_str().to_string();
    let _g = Guard { max_log, started: started_at };
    let wrap_pref = d.rows("SELECT ValueString FROM preference WHERE PrefName = 'ReportsWrapColumns'", ()).unwrap().first().map(|r| r[0].as_str() == "1").unwrap_or(false);
    let mut h = started();
    main(&mut h).open_reports().unwrap();
    main(&mut h).reports.as_mut().unwrap().output = Some(report());
    h.run_steps(4);
    let pages = {
        let p = preview(&mut h);
        assert_eq!(p.wrap, wrap_pref, "Wrap Text starts as ReportsWrapColumns says");
        assert!(p.zoom.is_some(), "the zoom that fits a page");
        p.doc.pages.len()
    };
    assert!(pages >= 3, "120 rows run over pages: {pages}");
    let texts = |p: &super::report_preview::ReportPreview, i: usize| -> Vec<String> {
        p.doc.pages[i].ops.iter().filter_map(|o| if let Op::Text(t) = o { Some(t.text.clone()) } else { None }).collect()
    };
    {
        let p = preview(&mut h);
        let first = texts(p, 0);
        for t in ["Daily Payments", "Test Practice", "Patient Payments", "Paying Patient", "Zzrp, Pat 0", "Page 1"] {
            assert!(first.contains(&t.to_string()), "page 1 shows {t}: {first:?}");
        }
        let last = texts(p, pages - 1);
        assert!(last.contains(&"1,200.00".to_string()) && last.contains(&"Total Patient Payments: $1,200.00".to_string()), "{last:?}");
        assert!(last.contains(&format!("Page {pages}")));
        assert!(p.doc.pages[0].ops.iter().any(|o| matches!(o, Op::Rect { color: [211, 211, 211], .. })), "the grid lines");
    }
    // The page arrows.
    press(&mut h, ">");
    assert_eq!(preview(&mut h).page, 1);
    press(&mut h, "<");
    press(&mut h, "<");
    assert_eq!(preview(&mut h).page, 0, "no page before the first");
    // Zoom.
    let z = preview(&mut h).zoom.unwrap();
    press(&mut h, "Zoom In");
    assert_eq!(preview(&mut h).zoom.unwrap(), z * 2.0);
    press(&mut h, "Zoom Out");
    press(&mut h, "Zoom Out");
    assert_eq!(preview(&mut h).zoom.unwrap(), z / 2.0);
    press(&mut h, "100");
    h.run_steps(2);
    assert!((preview(&mut h).zoom.unwrap() - z).abs() < 0.01, "back to the page's height");
    // Wrap Text: the long note takes more lines in the first row.
    let rows_before = preview(&mut h).doc.pages[0].ops.len();
    press(&mut h, "Wrap Text");
    {
        let p = preview(&mut h);
        assert_eq!(p.wrap, !wrap_pref);
        assert_ne!(p.doc.pages[0].ops.len(), rows_before, "laid out again");
    }
    press(&mut h, "Wrap Text");
    assert_eq!(preview(&mut h).wrap, wrap_pref);
    // Export, to a file of the test's own.
    let path = std::env::temp_dir().join("rp_export_test.txt");
    preview(&mut h).export_to = Some(path.clone());
    press(&mut h, "Export");
    assert_eq!(preview(&mut h).notice.as_deref(), Some("File created successfully"));
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let lines: Vec<&str> = text.split("\r\n").collect();
    assert_eq!(lines[0], "Patient Payments");
    assert_eq!(lines[1], "Date\tPaying Patient\tNote\tAmount");
    assert_eq!(lines[2], "12/1/2026\tZzrp, Pat 0\tA long note that wraps onto more lines\t10.00");
    assert_eq!(lines[3], "12/1/2026\tZzrp, Pat 1\t\t10.00", "a blank cell is just its tab");
    assert_eq!(lines[122], " \t \t \t1,200.00\t", "the totals line");
    press(&mut h, "OK");
    // Print: the test hook, with the Printing log entry.
    press(&mut h, "Print");
    let jobs = HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1, "one print job");
    assert_eq!((jobs[0].title.as_str(), jobs[0].pages, jobs[0].landscape), ("Report printed Daily Payments", pages, false));
    let logged = d
        .rows(&format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {max_log} AND LogText = 'Report printed Daily Payments' AND PatNum = 0"), ())
        .unwrap()[0][0]
        .as_i64();
    assert_eq!(logged, 1, "the Printing log entry");
    press(&mut h, "Close");
    let st = main(&mut h).reports.as_ref().unwrap();
    assert!(st.output.is_none() && st.preview.is_none(), "the preview closed");
}

/// Daily Payments as 24.3's window lays it out (FormRpPaySheet): the payments split by payment type under the
/// "Insurance Payments" title, the group summaries under the last part of each query, the bulk check note at the
/// foot of every page, and Print logged with the report's own name.
#[test]
fn daily_payments_prints_in_its_own_layout() {
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _sheets = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    *HOOK.lock().unwrap() = Some(vec![]);
    let mut d = Db::connect(&settings()).unwrap();
    let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let started_at = d.rows("SELECT DATE_FORMAT(NOW(),'%Y-%m-%d %H:%i:%s')", ()).unwrap()[0][0].as_str().to_string();
    let _g = Guard { max_log, started: started_at };
    let out = {
        let mut s = cd_core::auth::log_on(cd_core::open(&settings()).unwrap(), "Admin", "").map_err(|e| e.1).unwrap();
        let mut o = s.pay_sheet_open().unwrap();
        o.daily.from = "1/1/2020".into();
        o.daily.to = "12/31/2027".into();
        s.pay_sheet_run(&o).unwrap()
    };
    let layout = out.layout.clone().expect("Daily Payments builds its own layout");
    assert_eq!(layout.name, "Daily Payments");
    assert!(layout.queries.iter().any(|q| q.initial_title.as_ref().is_some_and(|t| t.text == "Insurance Payments")), "the split's initial title");
    assert!(layout.queries.iter().filter(|q| q.last_split).any(|q| q.summaries.iter().any(|s| s.label.text == "Total All Payments:")));
    let mut h = started();
    main(&mut h).open_reports().unwrap();
    main(&mut h).reports.as_mut().unwrap().output = Some(out);
    h.run_steps(4);
    let texts: Vec<String> = preview(&mut h).doc.pages.iter().flat_map(|p| p.ops.iter()).filter_map(|o| if let Op::Text(t) = o { Some(t.text.clone()) } else { None }).collect();
    for t in ["Daily Payments", "Insurance Payments", "Total Insurance Payments:", "Total All Payments:", "*Part of a bulk check, which can be located by going to the listed patient's account", "Page 1"] {
        assert!(texts.iter().any(|x| x == t), "the preview shows {t}: {texts:?}");
    }
    press(&mut h, "Print");
    let jobs = HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].title, "Report printed Daily Payments");
    press(&mut h, "Close");
}

/// The preview's pages' text.
fn page_texts(h: &mut Ui) -> Vec<String> {
    preview(h).doc.pages.iter().flat_map(|p| p.ops.iter()).filter_map(|o| if let Op::Text(t) = o { Some(t.text.clone()) } else { None }).collect()
}

/// A Lists report in its 24.3 layout (FormRpAppointments): landscape, the practice, dates and providers under the
/// title, the Time column right-aligned with "t" and Length centered, and Print logged and sent landscape.
#[test]
fn appointments_list_prints_in_its_own_layout() {
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _sheets = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    *HOOK.lock().unwrap() = Some(vec![]);
    let mut d = Db::connect(&settings()).unwrap();
    let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let started_at = d.rows("SELECT DATE_FORMAT(NOW(),'%Y-%m-%d %H:%i:%s')", ()).unwrap()[0][0].as_str().to_string();
    let _g = Guard { max_log, started: started_at };
    let out = {
        let mut s = cd_core::auth::log_on(cd_core::open(&settings()).unwrap(), "Admin", "").map_err(|e| e.1).unwrap();
        let user = s.user.clone();
        let pick = cd_core::clinics_reports::ClinicPick::load_no_all(&mut s.db, &user).unwrap();
        s.rpt_appointments("1/1/2020", "12/31/2027", None, false, false, [false; 4], &pick).unwrap()
    };
    let layout = out.layout.clone().expect("Appointments builds its own layout");
    assert_eq!(layout.name, "Appointments");
    assert!(layout.landscape, "Appointments prints landscape");
    assert!(layout.header.iter().any(|o| o.name == "PracName") && layout.header.iter().any(|o| o.name == "Providers" && o.text == "All Providers"));
    let dump = layout.layout_dump(false);
    assert!(dump.contains("|TimeDetail|") && dump.contains("|MiddleRight||Tahoma 9|Date|t"), "Time right-aligned in \"t\": {dump}");
    assert!(dump.contains("|LengthHeader|") && dump.contains("|MiddleCenter|Length|"), "Length centered: {dump}");
    let mut h = started();
    main(&mut h).open_reports().unwrap();
    main(&mut h).reports.as_mut().unwrap().output = Some(out);
    h.run_steps(4);
    let texts = page_texts(&mut h);
    for t in ["Appointments", "All Providers", "PatNum", "Home Ph.", "Page 1"] {
        assert!(texts.iter().any(|x| x == t), "the preview shows {t}: {texts:?}");
    }
    press(&mut h, "Print");
    let jobs = HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!((jobs[0].title.as_str(), jobs[0].landscape), ("Report printed Appointments", true));
    press(&mut h, "Close");
}

/// An accounting report in its 24.3 layout (FormRpAccountingBalanceSheet), on two journal entries of the test's own
/// (removed afterwards): the amounts in "n0" with their "Total ..." labels, the line above the liabilities' headings,
/// and the "Total (Equity+Liabilities):" summary in "c0".
#[test]
fn balance_sheet_prints_in_its_own_layout() {
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _sheets = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    *HOOK.lock().unwrap() = Some(vec![]);
    let mut d = Db::connect(&settings()).unwrap();
    let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let started_at = d.rows("SELECT DATE_FORMAT(NOW(),'%Y-%m-%d %H:%i:%s')", ()).unwrap()[0][0].as_str().to_string();
    let _g = Guard { max_log, started: started_at };
    // An asset and a liability account of cdtest's chart, with one entry each dated 1999 (before anything else).
    let acct = |d: &mut Db, t: i64| d.rows(&format!("SELECT AccountNum FROM account WHERE AcctType = {t} AND IsRetainedEarnings = 0 ORDER BY AccountNum LIMIT 1"), ()).unwrap()[0][0].as_i64();
    let (asset, liab) = (acct(&mut d, 0), acct(&mut d, 1));
    let j0 = d.rows("SELECT IFNULL(MAX(JournalEntryNum),0)+1 FROM journalentry", ()).unwrap()[0][0].as_i64();
    struct Je(i64);
    impl Drop for Je {
        fn drop(&mut self) {
            if let Ok(mut d) = Db::connect(&settings()) {
                let _ = d.execute(&format!("DELETE FROM journalentry WHERE JournalEntryNum IN ({}, {}) AND Memo = 'zz rp test'", self.0, self.0 + 1), ());
            }
        }
    }
    let _je = Je(j0);
    d.execute(
        &format!("INSERT INTO journalentry (JournalEntryNum, TransactionNum, AccountNum, DateDisplayed, DebitAmt, CreditAmt, Memo) VALUES ({j0}, 0, {asset}, '1999-06-01', 1234, 0, 'zz rp test'), ({}, 0, {liab}, '1999-06-01', 0, 1234, 'zz rp test')", j0 + 1),
        (),
    )
    .unwrap();
    let out = {
        let mut s = cd_core::auth::log_on(cd_core::open(&settings()).unwrap(), "Admin", "").map_err(|e| e.1).unwrap();
        s.report_balance_sheet(chrono::NaiveDate::from_ymd_opt(1999, 12, 31).unwrap()).unwrap()
    };
    let layout = out.layout.clone().expect("the Balance Sheet builds its own layout");
    assert_eq!(layout.name, "Balance Sheet");
    let dump = layout.layout_dump(false);
    for t in ["O|GroupHeader|LiabilitiesLine|", "|Total Assets|Tahoma 9 B|", "|Total Liabilities|Tahoma 9 B|", "|AmountFooter|", "|Number|n0"] {
        assert!(dump.contains(t), "the layout has {t}: {dump}");
    }
    let mut h = started();
    main(&mut h).open_reports().unwrap();
    main(&mut h).reports.as_mut().unwrap().output = Some(out);
    h.run_steps(4);
    let texts = page_texts(&mut h);
    for t in ["Balance Sheet", "Assets", "Liabilities", "Total Assets", "1,234", "Page 1"] {
        assert!(texts.iter().any(|x| x == t), "the preview shows {t}: {texts:?}");
    }
    assert!(preview(&mut h).doc.pages[0].ops.iter().any(|o| matches!(o, Op::Line { color: [0, 0, 0], .. })), "the line above the liabilities");
    press(&mut h, "Print");
    let jobs = HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].title, "Report printed Balance Sheet");
    press(&mut h, "Close");
}
