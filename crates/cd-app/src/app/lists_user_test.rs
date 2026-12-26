//! Lists > Sites, Pharmacies and Lab Cases, and File > User Password and User Settings, on cdtest with fixtures of our
//! own (patient 9710, user Zzluuser, rows named Zzlu...). Everything the test adds is removed afterwards, also when
//! it fails part way.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9710;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-lists-user");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn menu(h: &mut Ui, top: &str, item: &str) {
    h.get_all_by_role_and_label(Role::Button, top).next().unwrap_or_else(|| panic!("no menu {top}")).click();
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, item).last().unwrap_or_else(|| panic!("no menu item {item}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}
fn has(h: &Ui, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}
fn notice(h: &mut Ui) -> String {
    main(h).lists_more2.notice.take().unwrap_or_default()
}

/// The fixtures, and the keys and log rows to remove.
struct Guard {
    log0: i64,
    sig0: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let num = |d: &mut Db, q: &str| d.rows(q, ()).unwrap()[0][0].as_i64();
        let g = Guard { log0: num(&mut d, "SELECT MAX(SecurityLogNum) FROM securitylog"), sig0: num(&mut d, "SELECT MAX(SignalNum) FROM signalod") };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17".to_string(),
            format!("UPDATE kp SET PatNum={PAT},Guarantor={PAT},LName='Zzlukit',FName='Ann',Preferred='',MiddleI='',SuperFamily=0,SiteNum=0"),
            "INSERT INTO patient SELECT * FROM kp".into(),
            format!("INSERT INTO labcase (PatNum,LaboratoryNum,AptNum,PlannedAptNum,DateTimeDue,DateTimeCreated,DateTimeSent,DateTimeRecd,DateTimeChecked,ProvNum,Instructions,LabFee,InvoiceNum) VALUES ({PAT},1,0,0,'0001-01-01','2026-12-01 08:00:00','0001-01-01','0001-01-01','0001-01-01',1,'Zzlu instructions',0,'')"),
            "CREATE TEMPORARY TABLE ku AS SELECT * FROM userod WHERE UserName='Admin'".into(),
            "UPDATE ku SET UserNum=NULL,UserName='Zzluuser',Password='',PasswordIsStrong=0,IsHidden=0,UserNumCEMT=0,FailedAttempts=0,DateTFail='0001-01-01',IsPasswordResetRequired=0".into(),
            "INSERT INTO userod SELECT * FROM ku".into(),
            "INSERT INTO usergroupattach (UserNum,UserGroupNum) SELECT UserNum,2 FROM userod WHERE UserName='Zzluuser'".into(),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            // Sites 29, Pharmacies 30, Security 19, UserOdPrefs 100: the signals this test sent.
            format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (19,29,30,100) AND FKey IN (0,(SELECT IFNULL(MAX(UserNum),0) FROM userod WHERE UserName='Zzluuser'))", self.sig0),
            format!("DELETE FROM labcase WHERE PatNum={PAT}"),
            format!("DELETE FROM patient WHERE PatNum={PAT}"),
            format!("DELETE FROM statement WHERE PatNum={PAT}"),
            "DELETE FROM site WHERE Description LIKE 'Zzlu%'".to_string(),
            "DELETE FROM pharmclinic WHERE PharmacyNum IN (SELECT PharmacyNum FROM pharmacy WHERE StoreName LIKE 'Zzlu%')".into(),
            "DELETE FROM pharmacy WHERE StoreName LIKE 'Zzlu%'".into(),
            "DELETE FROM userodpref WHERE UserNum IN (SELECT UserNum FROM userod WHERE UserName='Zzluuser')".into(),
            "DELETE FROM usergroupattach WHERE UserNum IN (SELECT UserNum FROM userod WHERE UserName='Zzluuser')".into(),
            "DELETE FROM userod WHERE UserName='Zzluuser'".into(),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.LogText IN ('Sites','Lab case list printed')", self.log0),
        ] {
            let _ = d.execute(&sql, ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn lists_and_user_windows() {
    let _g = Guard::new();
    let mut h = started();

    // ---- Lists > Sites: Add, the blank description refused, Save, then a site in use can't be deleted.
    menu(&mut h, "Lists", "Sites");
    assert!(main(&mut h).lists_more2.sites.is_some(), "Sites opens for Admin (Setup permission)");
    press(&mut h, "Add");
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "Description cannot be blank.");
    h.run_steps(3);
    main(&mut h).lists_more2.site_edit.as_mut().unwrap().site.description = "Zzlusite".into();
    press(&mut h, "Save");
    let site = one(&mut h, "SELECT SiteNum FROM site WHERE Description='Zzlusite'");
    assert!(!site.is_empty(), "the site was inserted");
    main(&mut h).session.db.execute(&format!("UPDATE patient SET SiteNum={site} WHERE PatNum={PAT}"), ()).unwrap();
    let err = main(&mut h).session.site_delete(site.parse().unwrap()).unwrap_err().0;
    assert_eq!(err, "Site is already in use by patient(s). Not allowed to delete. Ann Zzlukit");
    press(&mut h, "Close");
    assert!(main(&mut h).lists_more2.sites.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND LogText='Sites'", _g.log0)), "1", "the Sites log entry on close");

    // ---- Lists > Pharmacies: the phone check, then Save.
    menu(&mut h, "Lists", "Pharmacies");
    press(&mut h, "Add");
    {
        let e = main(&mut h).lists_more2.pharm_edit.as_mut().unwrap();
        e.p.store_name = "Zzlupharm".into();
        e.p.phone = "555-1212".into();
    }
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "Phone number must be in a 10-digit format.");
    h.run_steps(3);
    main(&mut h).lists_more2.pharm_edit.as_mut().unwrap().p.phone = "(503)555-1212".into();
    press(&mut h, "Save");
    assert_eq!(one(&mut h, "SELECT Phone,PharmID FROM pharmacy WHERE StoreName='Zzlupharm'"), "(503)555-1212|");
    assert!(has(&h, "Zzlupharm"), "the grid shows the new pharmacy");
    press(&mut h, "Close");

    // ---- Lists > Lab Cases: unattached cases shown on Refresh, the edit window on double-click, Go To refused.
    menu(&mut h, "Lists", "Lab Cases");
    assert!(!has(&h, "Zzlukit, Ann "), "unattached cases are hidden at first");
    main(&mut h).lists_more2.labs.as_mut().unwrap().f.show_unattached = true;
    press(&mut h, "Refresh");
    assert!(has(&h, "Zzlukit, Ann "), "the unattached case is listed (24.3's name form, trailing space)");
    let i = main(&mut h).lists_more2.labs.as_ref().unwrap().rows.iter().position(|r| r.cells[7] == "Zzlu instructions").unwrap();
    main(&mut h).lists_more2.labs.as_mut().unwrap().sel = Some(i);
    press(&mut h, "Go To Appointment");
    assert_eq!(notice(&mut h), "There are no appointments for unattached lab cases.");
    h.run_steps(3);
    let num = main(&mut h).lists_more2.labs.as_ref().unwrap().rows[i].lab_case_num;
    let e = main(&mut h).session.lab_case_edit(num).unwrap();
    main(&mut h).lists_more2.labs.as_mut().unwrap().edit = Some((Box::new(e), false));
    h.run_steps(4);
    assert!(has(&h, "Edit Lab Case"), "the lab case window opens over the list");
    press(&mut h, "Cancel");
    assert!(main(&mut h).lists_more2.labs.as_ref().unwrap().edit.is_none());
    press(&mut h, "Close");

    // ---- File > User Password, as the test user: a wrong current password, then a new one stored as 24.3 does.
    let admin = main(&mut h).session.user.clone();
    let me = main(&mut h).session.db.select::<cd_model::Userod>("WHERE UserName='Zzluuser'", ()).unwrap().remove(0);
    main(&mut h).session.user = me.clone();
    menu(&mut h, "File", "User Password");
    {
        let w = main(&mut h).lists_more2.password.as_mut().unwrap();
        assert_eq!(w.user_name, "Zzluuser");
        w.current = "wrong".into();
        w.new = "Abcdefg1".into();
    }
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "Current password incorrect.");
    assert_eq!(one(&mut h, &format!("SELECT FailedAttempts FROM userod WHERE UserNum={}", me.user_num)), "0", "the check counts no failed log-on");
    h.run_steps(3);
    main(&mut h).lists_more2.password.as_mut().unwrap().current.clear();
    press(&mut h, "Save");
    assert!(main(&mut h).lists_more2.password.is_none(), "saved");
    assert_eq!(one(&mut h, &format!("SELECT LEFT(Password,9),PasswordIsStrong FROM userod WHERE UserNum={}", me.user_num)), "SHA3_512$|1");
    let mut d = Db::connect(&settings()).unwrap();
    assert!(cd_core::auth::check_user_password(&mut d, "Zzluuser", "Abcdefg1").is_ok(), "the new password logs on");

    // ---- File > User Settings: suppress the log off message; the UserOdPrefs signal carries the user.
    menu(&mut h, "File", "User Settings");
    main(&mut h).lists_more2.settings.as_mut().unwrap().suppress_message = true;
    press(&mut h, "Save");
    assert_eq!(one(&mut h, &format!("SELECT FkeyType,Fkey FROM userodpref WHERE UserNum={}", me.user_num)), "12|0");
    assert_eq!(one(&mut h, &format!("SELECT FKeyType,FKey FROM signalod WHERE SignalNum>{} AND IType=100 ORDER BY SignalNum DESC", _g.sig0)), format!("UserOd|{}", me.user_num));
    main(&mut h).session.user = admin;

    // ---- Billing's Edit: one invoice opens the one-statement window; with several, Limited (Custom) ones are
    // skipped with 24.3's warning.
    let ins = |h: &mut Ui, extra: &str| -> i64 {
        main(h)
            .session
            .db
            .execute(&format!("INSERT INTO statement (PatNum,DateSent,DateRangeFrom,DateRangeTo,Note,NoteBold,Mode_,HidePayment,SinglePatient,Intermingled,IsSent,DocNum,IsReceipt,IsInvoice,IsInvoiceCopy,EmailSubject,EmailBody,SuperFamily,IsBalValid,InsEst,BalTotal,StatementType,ShortGUID,StatementShortURL,StatementURL,SmsSendStatus,LimitedCustomFamily) VALUES ({PAT},CURDATE(),'0001-01-01','2200-01-01','','',0,0,0,0,0,0,0,{extra},0,'','',0,1,0,0,'NotSet','','','',0,0)"), ())
            .unwrap();
        one(h, &format!("SELECT MAX(StatementNum) FROM statement WHERE PatNum={PAT}")).parse().unwrap()
    };
    let invoice = ins(&mut h, "1");
    let plain = ins(&mut h, "0");
    let custom = ins(&mut h, "0");
    main(&mut h).session.db.execute(&format!("UPDATE statement SET LimitedCustomFamily=1 WHERE StatementNum={custom}"), ()).unwrap();
    match main(&mut h).session.billing_edit_pick(&[invoice]).unwrap() {
        cd_core::billing::BillingEditPick::One(st) => assert!(cd_core::Session::billing_uses_one_window(&st)),
        x => panic!("one statement: {x:?}"),
    }
    match main(&mut h).session.billing_edit_pick(&[invoice, plain, custom]).unwrap() {
        cd_core::billing::BillingEditPick::Many(nums, w) => {
            assert_eq!(nums, vec![invoice, plain]);
            assert_eq!(w.as_deref(), Some("Limited (Custom) Statements must be edited individually.\r\n1 item(s) skipped."));
        }
        x => panic!("several: {x:?}"),
    }
    let st = main(&mut h).session.db.select_one::<cd_model::Statement>(invoice).unwrap().unwrap();
    let o = main(&mut h).session.statement_options_open(st, false).unwrap();
    assert!(o.is_invoice, "the invoice opens in the one-statement window");
    let e = main(&mut h).session.statement_open(&[invoice, plain], false).unwrap();
    assert_eq!(e.statements.len(), 2, "several statements with an invoice open in the list window");
}
