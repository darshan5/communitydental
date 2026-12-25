//! Kittest for the billing setup windows: Setup Dunning Messages (Add, the blank check, Save, Duplicate), Billing
//! Defaults (its check, Save writing the preference and the Prefs signal) and Setup > Email (Add with an encrypted
//! password, Delete through its question, the "Email" log entry on close). It takes the Preferences lock and puts back
//! every dunning, email address and ebill row above the maxima it found, the preferences it touched, and its log entries
//! and signals, also when it fails.
use super::shell::Main;
use super::{App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

const PREFS: &str = "'BillingDefaultsLastDays','BillingDefaultsIntermingle','BillingDefaultsSinglePatient','BillingElectCreditCardChoices','EmailInboxCheckInterval','EmailDisclaimerIsOn'";

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

fn max(d: &mut cd_db::Db, sql: &str) -> i64 {
    d.rows(sql, ()).unwrap()[0][0].as_i64()
}

struct Guard {
    _turn: std::sync::MutexGuard<'static, ()>,
    dun: i64,
    email: i64,
    ebill: i64,
    log: i64,
    sig: i64,
    prefs: Vec<(String, String)>,
}

impl Guard {
    fn new() -> Guard {
        let turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        let prefs = d.rows(&format!("SELECT PrefName, ValueString FROM preference WHERE PrefName IN ({PREFS})"), ()).unwrap().iter().map(|r| (r[0].as_str(), r[1].as_str())).collect();
        Guard {
            _turn: turn,
            dun: max(&mut d, "SELECT IFNULL(MAX(DunningNum),0) FROM dunning"),
            email: max(&mut d, "SELECT IFNULL(MAX(EmailAddressNum),0) FROM emailaddress"),
            ebill: max(&mut d, "SELECT IFNULL(MAX(EbillNum),0) FROM ebill"),
            log: max(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            sig: max(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
            prefs,
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = db();
        d.execute(&format!("DELETE FROM dunning WHERE DunningNum > {}", self.dun), ()).unwrap();
        d.execute(&format!("DELETE FROM emailaddress WHERE EmailAddressNum > {}", self.email), ()).unwrap();
        d.execute(&format!("DELETE FROM ebill WHERE EbillNum > {}", self.ebill), ()).unwrap();
        for (n, v) in &self.prefs {
            d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v.clone(), n.clone())).unwrap();
        }
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum > {} AND l.PermType=8 AND l.LogText='Email'", self.log), ()).unwrap();
        d.execute(&format!("DELETE FROM signalod WHERE SignalNum > {} AND IType IN (5,15,66) AND FKey=0", self.sig), ()).unwrap();
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-billing-setup");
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
fn take_notice(h: &mut Ui) -> Option<String> {
    let n = main(h).bill_setup.notice.take();
    // The message closes; the window under it takes clicks again after a few frames.
    h.run_steps(6);
    n
}

#[test]
fn dunning_defaults_and_email_setup() {
    let g = Guard::new();
    let mut h = started();

    // Setup Dunning Messages: Add, the blank check, then Save.
    main(&mut h).open_dunning_setup().unwrap();
    h.run_steps(3);
    press(&mut h, "Add");
    assert!(main(&mut h).bill_setup.dun_edit.is_some(), "the edit window");
    press(&mut h, "Save");
    assert_eq!(take_notice(&mut h).as_deref(), Some("All messages cannot be blank."));
    h.run_steps(2);
    {
        let e = main(&mut h).bill_setup.dun_edit.as_mut().unwrap();
        e.message = "Zzbs dunning".into();
        e.age = 1;
        e.days = "4".into();
        e.ins = 2;
    }
    // The days box appears with the age; the layout settles before the click.
    h.run_steps(6);
    press(&mut h, "Save");
    assert!(main(&mut h).bill_setup.dun_edit.is_none(), "saved and closed: {:?}", main(&mut h).bill_setup.notice);
    let row = one(&mut h, &format!("SELECT CONCAT(AgeAccount,'|',DaysInAdvance,'|',InsIsPending,'|',BillingType) FROM dunning WHERE DunningNum > {} AND DunMessage='Zzbs dunning'", g.dun));
    assert_eq!(row, "30|4|2|0");
    // The grid shows it; Duplicate copies the selected row.
    {
        let (v, sel) = main(&mut h).bill_setup.dun.as_mut().unwrap();
        let i = v.rows().iter().position(|(d, _)| d.dun_message == "Zzbs dunning").expect("listed");
        assert_eq!(v.rows()[i].1[..3].to_vec(), vec!["all".to_string(), "Over 30".into(), "N".into()]);
        *sel = Some(i);
    }
    press(&mut h, "Duplicate");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM dunning WHERE DunningNum > {} AND DunMessage='Zzbs dunning'", g.dun)), "2");
    press(&mut h, "Close");
    assert!(main(&mut h).bill_setup.dun.is_none());

    // Billing Defaults: both family boxes refused, then Save writes the days and the Prefs signal.
    main(&mut h).open_billing_defaults(false, false).unwrap();
    h.run_steps(3);
    {
        let (v, _) = main(&mut h).bill_setup.defaults.as_mut().unwrap();
        v.intermingled = true;
        v.single_patient = true;
    }
    h.run_steps(4);
    press(&mut h, "Save");
    assert_eq!(take_notice(&mut h).as_deref(), Some("Cannot select both 'Intermingle family members' and 'Single patient only' as defaults."));
    h.run_steps(2);
    {
        let (v, _) = main(&mut h).bill_setup.defaults.as_mut().unwrap();
        v.single_patient = false;
        v.intermingled = false;
        v.days = "33".into();
    }
    press(&mut h, "Save");
    assert!(main(&mut h).bill_setup.defaults.is_none(), "saved: {:?}", main(&mut h).bill_setup.notice);
    assert_eq!(one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='BillingDefaultsLastDays'"), "33");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum > {} AND IType=5", g.sig)), "1");

    // Setup > Email: Add an address with a password (24.3's open encryption), then Delete it through the question.
    main(&mut h).open_email_addresses(true).unwrap();
    h.run_steps(3);
    press(&mut h, "Add");
    {
        let e = main(&mut h).bill_setup.email_edit.as_mut().expect("the edit window");
        e.username = "zzbs@zz.com".into();
        e.password = "pw 123".into();
        e.port = "587".into();
    }
    h.run_steps(4);
    press(&mut h, "Save");
    assert!(main(&mut h).bill_setup.email_edit.is_none(), "saved: {:?}", main(&mut h).bill_setup.notice);
    let pw = one(&mut h, &format!("SELECT EmailPassword FROM emailaddress WHERE EmailAddressNum > {} AND EmailUsername='zzbs@zz.com'", g.email));
    assert_eq!(cd_core::billing_setup::misc_decrypt(&pw).as_deref(), Some("pw 123"));
    let i = main(&mut h).bill_setup.email.as_ref().unwrap().0.rows.iter().position(|(a, _)| a.email_username == "zzbs@zz.com").expect("listed");
    {
        let m = main(&mut h);
        let a = m.bill_setup.email.as_ref().unwrap().0.rows[i].0.clone();
        let e = m.session.email_address_edit_open(Some(&a)).unwrap();
        assert_eq!(e.password, "pw 123", "the password shown decrypted");
        m.bill_setup.email_edit = Some(e);
    }
    h.run_steps(2);
    press(&mut h, "Delete");
    assert!(main(&mut h).bill_setup.ask_delete_email, "the delete question");
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM emailaddress WHERE EmailAddressNum > {}", g.email)), "0");
    press(&mut h, "Save");
    assert!(main(&mut h).bill_setup.email.is_none(), "closed: {:?}", main(&mut h).bill_setup.notice);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {} AND PermType=8 AND LogText='Email'", g.log)), "1");
    assert!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum > {} AND IType=15", g.sig)).parse::<i64>().unwrap() >= 2);
}
