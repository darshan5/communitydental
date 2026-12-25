//! Receiving a claim as one total payment line (ClaimPayByTotalSplitsAuto off) with two insurance payment plans to choose
//! from and a Pay Tracking choice (ClaimEditShowPayTracking on), then a new insurance check with a required field missing
//! and an automatic deposit (ShowAutoDeposit on), on a test patient of our own (9846). The preferences are put back and
//! everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9846;
const CLAIM: i64 = 9852;
const PREFS: [&str; 3] = ["ClaimPayByTotalSplitsAuto", "ClaimEditShowPayTracking", "ShowAutoDeposit"];

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-claim-pay-more");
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
    h.run_steps(10);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}

struct Guard {
    prefs: Vec<String>,
    max_log: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| d.pref(p).unwrap().unwrap_or_default()).collect();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let g = Guard { prefs, max_log };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9846,Guarantor=9846,LName='Zzclaimpay',FName='Kit',SuperFamily=0",
            "INSERT INTO patient SELECT * FROM kp",
            "CREATE TEMPORARY TABLE ks AS SELECT * FROM inssub WHERE InsSubNum=7",
            "UPDATE ks SET InsSubNum=9804,PlanNum=12,Subscriber=9846,SubscriberID='ZZ9804'",
            "INSERT INTO inssub SELECT * FROM ks",
            "CREATE TEMPORARY TABLE kpp AS SELECT * FROM patplan WHERE PatPlanNum=20",
            "UPDATE kpp SET PatPlanNum=9804,PatNum=9846,Ordinal=1,Relationship=0,InsSubNum=9804",
            "INSERT INTO patplan SELECT * FROM kpp",
            "CREATE TEMPORARY TABLE kpr AS SELECT * FROM procedurelog WHERE ProcNum=21",
            "UPDATE kpr SET ProcNum=995947,PatNum=9846,CodeNum=1,ProcFee=100,ProcStatus=2,ProcDate='2026-12-01',ToothNum='3',Surf='O',AptNum=0,PlannedAptNum=0,ProvNum=1,ClinicNum=0",
            "INSERT INTO procedurelog SELECT * FROM kpr",
            "CREATE TEMPORARY TABLE kcl AS SELECT * FROM claim WHERE ClaimNum=7",
            "UPDATE kcl SET ClaimNum=9852,PatNum=9846,PlanNum=12,InsSubNum=9804,PlanNum2=0,InsSubNum2=0,ClaimStatus='S',ClaimType='P',ProvTreat=1,ProvBill=1,ClinicNum=0,ClaimFee=100,InsPayEst=60,DedApplied=0,InsPayAmt=0,WriteOff=0,DateService='2026-12-01',MedType=0",
            "INSERT INTO claim SELECT * FROM kcl",
            "CREATE TEMPORARY TABLE kc AS SELECT * FROM claimproc WHERE ClaimProcNum=16",
            "UPDATE kc SET ClaimProcNum=998961,ProcNum=995947,PatNum=9846,PlanNum=12,InsSubNum=9804,Status=0,NoBillIns=0,ClaimNum=9852,ProcDate='2026-12-01',DateCP='2026-12-01',ProvNum=1,ClinicNum=0,ClaimPaymentNum=0,InsPayAmt=0,InsPayEst=60,DedApplied=0,FeeBilled=100,WriteOff=0,AllowedOverride=-1,LineNumber=1,PayPlanNum=0",
            "INSERT INTO claimproc SELECT * FROM kc",
            "CREATE TEMPORARY TABLE kpl AS SELECT * FROM payplan LIMIT 1",
            "UPDATE kpl SET PayPlanNum=9852,PatNum=9846,Guarantor=0,PayPlanDate='2026-11-01',PlanNum=12,InsSubNum=9804,CompletedAmt=200,IsClosed=0,IsDynamic=0",
            "INSERT INTO payplan SELECT * FROM kpl",
            "UPDATE kpl SET PayPlanNum=9853,PayPlanDate='2026-11-15',CompletedAmt=150",
            "INSERT INTO payplan SELECT * FROM kpl",
            "INSERT INTO definition (DefNum,Category,ItemOrder,ItemName,ItemValue,ItemColor,IsHidden) VALUES (9852,36,99,'Zzcm2 track','',0,0)",
            "INSERT INTO requiredfield (RequiredFieldNum,FieldType,FieldName) VALUES (9852,1,'CheckNumber')",
            "UPDATE preference SET ValueString='0' WHERE PrefName='ClaimPayByTotalSplitsAuto'",
            "UPDATE preference SET ValueString='1' WHERE PrefName='ClaimEditShowPayTracking'",
            "UPDATE preference SET ValueString='1' WHERE PrefName='ShowAutoDeposit'",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM claimsnapshot WHERE ProcNum=995947",
            "DELETE FROM claimtracking WHERE ClaimNum=9852",
            "DELETE FROM claimproc WHERE PatNum=9846",
            "DELETE FROM claim WHERE PatNum=9846",
            "DELETE FROM procedurelog WHERE PatNum=9846",
            "DELETE FROM payplan WHERE PayPlanNum IN (9852,9853)",
            "DELETE FROM patplan WHERE PatNum=9846",
            "DELETE FROM inssub WHERE InsSubNum=9804",
            "DELETE FROM patientnote WHERE PatNum=9846",
            "DELETE FROM patient WHERE PatNum=9846",
            "DELETE FROM definition WHERE DefNum=9852",
            "DELETE FROM requiredfield WHERE RequiredFieldNum=9852",
            "DELETE FROM deposit WHERE DepositNum IN (SELECT DepositNum FROM claimpayment WHERE CarrierName='Zzcm2kit')",
            "DELETE FROM claimpayment WHERE CarrierName='Zzcm2kit'",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9846",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute(
            &format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.PatNum=0 AND (l.LogText LIKE '%Zzcm2kit%' OR l.LogText LIKE 'Auto Deposit created via the Edit Insurance Payment window:%' OR l.LogText='Saved claim payment with required fields missing.')", self.max_log),
            (),
        );
        for (p, v) in PREFS.iter().zip(&self.prefs) {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.clone(), p.to_string()));
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn total_line_with_pay_plan_choice_tracking_and_auto_deposit_check() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).open_claim_window(CLAIM, false).unwrap();
    h.run_steps(6);
    assert!(main(&mut h).claim.is_some(), "the claim window");
    // By Total without the amount box: two insurance payment plans fit, so 24.3's plan picker opens first.
    press(&mut h, "By Total");
    {
        let w = main(&mut h).claim.as_ref().unwrap();
        let (rows, _, _) = w.plan_pick.as_ref().expect("the payment plan picker");
        assert_eq!(rows.iter().map(|r| r.pay_plan_num).collect::<Vec<_>>(), vec![9852, 9853], "ordered by date");
    }
    press(&mut h, "OK");
    {
        let w = main(&mut h).claim.as_mut().unwrap();
        assert!(w.plan_pick.is_none(), "{:?}", w.error);
        let (line, e) = w.total_line.as_mut().expect("the total payment line window");
        assert_eq!((line.proc_num, line.ins_pay_amt, line.pay_plan_num), (0, 60.0, 9852));
        e.ins_pay = "45".into();
        e.tracking = 9852;
    }
    press(&mut h, "Save");
    {
        let w = main(&mut h).claim.as_ref().unwrap();
        assert!(w.total_line.is_none(), "{:?}", w.error);
        assert_eq!(w.fields.status, "R");
    }
    let rows = main(&mut h).session.db.rows("SELECT ProcNum,Status,InsPayAmt,PayPlanNum,ClaimPaymentTracking FROM claimproc WHERE ClaimNum=9852 ORDER BY ProcNum", ()).unwrap();
    let got: Vec<(i64, i64, f64, i64, i64)> = rows.iter().map(|r| (r[0].as_i64(), r[1].as_i64(), r[2].as_f64(), r[3].as_i64(), r[4].as_i64())).collect();
    assert_eq!(got, vec![(0, 1, 45.0, 9852, 9852), (995947, 1, 0.0, 0, 0)], "the total line and the line marked received");
    let logs = main(&mut h).session.db.rows("SELECT LogText FROM securitylog WHERE PatNum=9846 AND PermType=36", ()).unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0][0].as_str(), "Insurance payment amount changed from $60.00 to $45.00. ");
    main(&mut h).claim = None;
    // A new insurance check: the check number is required, so Save asks first; OK saves anyway with an auto deposit.
    let s = &mut main(&mut h).session;
    let mut c = s.check_new().unwrap();
    let mut f = s.check_fields(&c);
    f.carrier = "Zzcm2kit".into();
    f.amount = "75.00".into();
    f.deposit_amount = "75.00".into();
    assert!(c.deposit_visible());
    c.new_save_click();
    assert_eq!(s.check_save(&mut c, &f, false).unwrap().as_deref(), Some(cd_core::claims::CHECK_REQUIRED_QUESTION));
    assert!(s.db.rows("SELECT 1 FROM claimpayment WHERE CarrierName='Zzcm2kit'", ()).unwrap().is_empty(), "nothing saved before the answer");
    c.required_ok = true;
    assert_eq!(s.check_save(&mut c, &f, false).unwrap(), None);
    let dep = s.db.rows("SELECT d.Amount FROM claimpayment c JOIN deposit d ON d.DepositNum=c.DepositNum WHERE c.CarrierName='Zzcm2kit'", ()).unwrap();
    assert_eq!(dep.len(), 1, "the check with its auto deposit");
    assert_eq!(dep[0][0].as_f64(), 75.0);
}
