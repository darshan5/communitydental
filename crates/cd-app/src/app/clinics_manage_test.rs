//! Clinics on in the Manage windows: a new payment takes the clinic by PaymentClinicSetting, Deposits list its Clinic
//! column and a new deposit its clinic box, Send Claims, the recall list, the email inbox and Batch Insurance open
//! (they used to refuse), the payment window's clinic question. Own clinics 9871-9872 and patient 9875; everything
//! is put back afterwards, also when the test fails. Takes turns with the Preferences tests.
use crate::app::shell::Main;
use crate::app::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-clinics-manage");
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

const PREFS: [&str; 3] = ["EasyNoClinics", "PaymentClinicSetting", "DateDepositsStarted"];

struct Guard {
    prefs: Vec<(String, String)>,
    max_pay: i64,
    max_log: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| (p.to_string(), d.pref(p).unwrap().unwrap_or_default())).collect();
        let m = |d: &mut Db, t: &str, k: &str| d.rows(&format!("SELECT IFNULL(MAX({k}),0) FROM {t}"), ()).unwrap()[0][0].as_i64();
        let g = Guard { prefs, max_pay: m(&mut d, "payment", "PayNum"), max_log: m(&mut d, "securitylog", "SecurityLogNum") };
        for sql in [
            "INSERT INTO clinic (ClinicNum,Description,Abbr,ItemOrder,BankNumber) VALUES (9871,'Zzcm Main','ZZM1',92,'ZZBANKM1'),(9872,'Zzcm Other','ZZM2',93,'')",
            "INSERT INTO patient (PatNum,LName,FName,PatStatus,Guarantor,ClinicNum,PriProv,BillingType) VALUES (9875,'Zzcmkit','Cal',0,9875,9871,1,39)",
            "UPDATE preference SET ValueString='0' WHERE PrefName='EasyNoClinics'",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        for (p, v) in &self.prefs {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.clone(), p.clone()));
        }
        let mp = self.max_pay;
        let ml = self.max_log;
        for sql in [
            format!("DELETE FROM paysplit WHERE PayNum>{mp} AND PatNum=9875"),
            format!("DELETE FROM payment WHERE PayNum>{mp} AND PatNum=9875"),
            format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{ml} AND l.PatNum=9875"),
            "DELETE FROM patientnote WHERE PatNum=9875".to_string(),
            "DELETE FROM patient WHERE PatNum=9875".to_string(),
            "DELETE FROM clinic WHERE ClinicNum IN (9871,9872)".to_string(),
        ] {
            let _ = d.execute(&sql, ());
        }
    }
}

#[test]
fn clinics_on_in_payments_deposits_send_claims_recalls_email_and_batch() {
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    let s = &mut main(&mut h).session;
    // A new payment: PaymentClinicSetting 1 is the patient's clinic.
    s.db.execute("UPDATE preference SET ValueString='1' WHERE PrefName='PaymentClinicSetting'", ()).unwrap();
    let mut f = s.new_payment(9875, 10.0, vec![]).unwrap();
    assert_eq!(f.payment.clinic_num, 9871, "the patient's clinic");
    let list = f.clinics.clone().expect("the clinic box with clinics on");
    assert_eq!(list[0], (0, "None".to_string()));
    assert!(list.iter().any(|c| c.0 == 9871 && c.1 == "ZZM1"));
    // With splits, changing the clinic asks; OK gives every split the clinic.
    if !f.splits.is_empty() {
        assert_eq!(s.payment_clinic_change(&mut f, 9872, None).unwrap(), Some("Change clinic for all splits?"));
        s.payment_clinic_change(&mut f, 9872, Some(true)).unwrap();
        assert!(f.splits.iter().all(|x| x.clinic_num == 9872));
    }
    assert_eq!(f.payment.clinic_num, 9872);
    // Setting 0: the selected clinic (headquarters here).
    s.db.execute("UPDATE preference SET ValueString='0' WHERE PrefName='PaymentClinicSetting'", ()).unwrap();
    let f0 = s.new_payment(9875, 5.0, vec![]).unwrap();
    assert_eq!(f0.payment.clinic_num, cd_core::clinics::current());
    // Deposits: the Clinic column, a new deposit with its clinic box and the clinic's bank number on Refresh.
    let rows = s.deposit_list().unwrap();
    assert!(rows.iter().all(|r| r.1.len() == 3), "the Clinic column");
    let (mut v, mut df) = s.deposit_new().unwrap();
    assert!(v.clinics.as_ref().is_some_and(|l| l[0] == (0, "All".to_string()) && l.iter().any(|c| c.0 == 9871)));
    v.clinic = 9871;
    let start = df.date_start.clone();
    s.deposit_refresh(&mut v, &mut df).unwrap();
    assert_eq!(df.bank, "ZZBANKM1");
    let pref_start = s.db.pref("DateDepositsStarted").unwrap().unwrap_or_default();
    assert!(!pref_start.is_empty() || start.is_empty());
    // Send Claims, the recall list, Batch Insurance and the email inbox open with clinics on.
    let sv = s.claims_send_open().unwrap();
    assert!(sv.clinics.as_ref().is_some_and(|l| l.iter().any(|c| c.0 == 0 && c.1 == "Unassigned/Default")));
    let rl = s.recall_list_open().unwrap();
    assert!(rl.clinics.is_some());
    assert_eq!(rl.filter.clinic, Some(cd_core::clinics::current()));
    s.batch_outstanding("").unwrap();
    let today = cd_core::format::short_date(s.today());
    let checks = s.check_list_clinic(&today, &today, 0, 9871).unwrap();
    assert!(checks.iter().all(|c| c.payment.clinic_num == 9871));
    if let Err(e) = s.inbox_open() {
        assert!(!e.0.contains("not built"), "{}", e.0);
    }
    // The Deposits window shows the clinic picker.
    main(&mut h).open_deposits().unwrap();
    h.run_steps(4);
    assert!(main(&mut h).deposits.as_ref().is_some_and(|d| d.clinic_list.is_some()));
    // The picker's label beside the main window's Clinics menu.
    assert!(h.query_all_by_label("Clinics").count() >= 2);
    main(&mut h).deposits = None;
    h.run_steps(2);
}
