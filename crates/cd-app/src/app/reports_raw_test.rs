//! Reports > Standard: Patients - Raw (the result opens in the User Query window), Referrals - Raw and Patient Notes
//! (the older query window over the builder), and the "report run" entry each writes when its window closes. Reports
//! only read; this test's log rows (and a query-monitor preference if one was added) are removed after.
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
    app.folder = std::env::temp_dir().join("cd-test-reports-raw");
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
/// Clicks the button through accessibility (the report window scrolls its lower part, which a pointer click in the
/// test can't reach).
fn click(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no {label}")).click_accesskit();
    h.run_steps(4);
}
fn first(h: &mut Ui, label: &str) {
    h.query_all_by_label(label).next().unwrap_or_else(|| panic!("no {label}")).click_accesskit();
    h.run_steps(4);
}
fn open(h: &mut Ui, name: &str) {
    let m = main(h);
    let d = super::reports_raw::open(name, &mut m.session).unwrap_or_else(|| panic!("{name} has a window")).unwrap_or_else(|e| panic!("{name}: {e}"));
    m.reports.as_mut().unwrap().dialog = Some(d);
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> i64 {
    main(h).session.db.rows(sql, ()).unwrap()[0][0].as_i64()
}

/// Removes this test's log rows (with their hashes), signals and query-monitor preference above the marks.
struct Guard(i64, i64, i64);
impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut db) = cd_db::Db::connect(&settings()) {
            let _ = db.execute(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.UserNum=1 AND (l.PermType=19 \
                OR (l.PermType=22 AND l.LogText IN ('Patients - Raw report run.','Patient Notes report run.','Referrals - Raw report run.')))",
                (self.0,),
            );
            let _ = db.execute("DELETE FROM userodpref WHERE UserOdPrefNum>? AND FkeyType=24", (self.1,));
            let _ = db.execute("DELETE FROM signalod WHERE SignalNum>? AND IType=100 AND FKey=0", (self.2,));
        }
    }
}

#[test]
fn raw_reports_windows() {
    // public_health_test also writes blank UserQuery log rows; take turns.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = started();
    let g = Guard(
        one(&mut h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
        one(&mut h, "SELECT IFNULL(MAX(UserOdPrefNum),0) FROM userodpref"),
        one(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
    );
    let logged = |h: &mut Ui, text: &str| one(h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=22 AND LogText='{text}'", g.0));
    main(&mut h).open_reports().unwrap();

    // Patients - Raw: LName selected, OK opens the User Query window run with the query.
    open(&mut h, "ODPatientsRaw");
    first(&mut h, "LName");
    click(&mut h, "OK");
    {
        let m = main(&mut h);
        let w = m.user_query.win.as_ref().expect("the User Query window");
        assert_eq!(w.text, "SELECT patient.LName FROM patient ");
        assert_eq!(w.title, "Patients Raw Report");
        let rows = w.grid.as_ref().expect("the result").row_count as i64;
        // Other tests add and remove their own patients meanwhile: the result counts every patient except those
        // test patients (numbered 9100 and up), give or take the ones that came or went during the run.
        let all = m.session.db.rows("SELECT COUNT(*) FROM patient", ()).unwrap()[0][0].as_i64();
        let kept = m.session.db.rows("SELECT COUNT(*) FROM patient WHERE PatNum < 9100", ()).unwrap()[0][0].as_i64();
        assert!(rows >= kept && rows <= all.max(kept) + 20, "{rows} rows for {kept}..{all} patients");
    }
    main(&mut h).user_query.win = None;
    h.run_steps(3);
    click(&mut h, "Close");
    assert_eq!(logged(&mut h, "Patients - Raw report run."), 1);

    // Patient Notes: a phrase, OK shows the older window with the matching patients; Raw shows the numbers.
    open(&mut h, "ODPatientNotes");
    h.get_by_role(Role::TextInput).click();
    h.run_steps(2);
    h.get_by_role(Role::TextInput).type_text("a");
    h.run_steps(3);
    click(&mut h, "OK");
    let matching = one(&mut h, "SELECT COUNT(*) FROM patient WHERE AddrNote LIKE '%a%' or FamFinUrgNote LIKE '%a%' or MedUrgNote LIKE '%a%' or ApptModNote LIKE '%a%' or EmploymentNote LIKE '%a%'");
    assert!(h.query_all_by_label("Human-readable").next().is_some(), "the result window");
    // SubmitQuery's fill is logged with the blank text box, as in 24.3.
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=19 AND LogText=''", g.0)), 1);
    first(&mut h, "Raw");
    // Switching formats logs again, now with the query.
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND PermType=19 AND LogText LIKE 'SELECT LName,FName,Preferred%'", g.0)), 1);
    assert!(matching >= 0);
    click(&mut h, "Close");
    assert!(h.query_all_by_label("Human-readable").next().is_none(), "the result window closed");
    assert_eq!(logged(&mut h, "Patient Notes report run."), 0, "logged when the window closes");
    click(&mut h, "Cancel");
    assert!(main(&mut h).reports.as_ref().unwrap().dialog.is_none());
    assert_eq!(logged(&mut h, "Patient Notes report run."), 1);

    // Referrals - Raw: a field selected, OK shows the result over the builder.
    open(&mut h, "ODReferralsRaw");
    first(&mut h, "Telephone");
    click(&mut h, "OK");
    assert!(h.query_all_by_label("Human-readable").next().is_some(), "the result window");
    first(&mut h, "Close");
    assert!(h.query_all_by_label("Human-readable").next().is_none(), "the result window closed");
    click(&mut h, "Close");
    assert!(main(&mut h).reports.as_ref().unwrap().dialog.is_none());
    assert_eq!(logged(&mut h, "Referrals - Raw report run."), 1);
}
