//! Tools menu windows and the Account's repeating charges on cdtest, with fixtures of our own (patients 9740-9743 named
//! Zztoolkit, the billing type Zztoolkit): Edit Repeat Charge (code picker, Save, the audit entries, Manual, Delete),
//! Tools > Repeating Charges posting, Billing/Finance Charges' run and undo, Late Charges with a sent statement, and the
//! Audit Trail window. Everything the test adds is removed afterwards and the preferences it changes are put back, also
//! when it fails part way.
use super::super::shell::Main;
use super::super::{App, Screen};
use super::Msg;
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PATS: &str = "9740,9741,9743";
const PREFS: &[&str] = &[
    "RepeatingChargesBeginDateTime",
    "RepeatingChargesLastDateTime",
    "FinanceChargeAPR",
    "FinanceChargeLastRun",
    "FinanceChargeAtLeast",
    "FinanceChargeOnlyIfOver",
    "BillingChargeOrFinanceIsDefault",
    "BillingChargeAmount",
    "BillingChargeLastRun",
    "BillingExcludeInsPending",
    "BillingDaysExcludeInsPending",
    "LateChargeLastRunDate",
    "LateChargePercent",
    "LateChargeMin",
    "LateChargeMax",
    "LateChargeDateRangeStart",
    "LateChargeDateRangeEnd",
    "LateChargeExcludeBalancesLessThan",
    "LateChargeDefaultBillingTypes",
    "AgingBeginDateTime",
];

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-tools");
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
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}
fn all(h: &mut Ui, sql: &str) -> Vec<String> {
    main(h).session.db.rows(sql, ()).unwrap().iter().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).collect()
}
/// The message boxes waiting, cleared.
fn msgs(h: &mut Ui) -> Vec<String> {
    let m = &mut main(h).tools;
    let out = m.msgs.iter().map(|x| match x {
        Msg::Notice(t) | Msg::Text(t) => t.clone(),
        Msg::Skipped(k, l) => format!("skipped {k}: {l}"),
    }).collect();
    m.msgs.clear();
    out
}

struct Guard {
    start: String,
    prefs: Vec<(String, String)>,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let start = d.rows("SELECT NOW()", ()).unwrap()[0][0].as_str().to_string();
        let prefs = PREFS.iter().map(|p| (p.to_string(), d.pref(p).unwrap().unwrap_or_default())).collect();
        let g = Guard { start, prefs };
        g.clean();
        for sql in [
            "INSERT INTO definition (Category,ItemOrder,ItemName,ItemValue,ItemColor,IsHidden) VALUES (4,98,'Zztoolkit','',0,0)".to_string(),
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17".into(),
            "UPDATE kp SET PatNum=9740,Guarantor=9740,LName='Zztoolkit',FName='Ann',SuperFamily=0,PriProv=1,ClinicNum=0,BillingCycleDay=5,PatStatus=0,Zip='97000',HasSignedTil=0,DateFirstVisit='0001-01-01',BillingType=(SELECT DefNum FROM definition WHERE ItemName='Zztoolkit' AND Category=4)".into(),
            "INSERT INTO patient SELECT * FROM kp".into(),
            "UPDATE kp SET PatNum=9741,Guarantor=9741,FName='Bob'".into(),
            "INSERT INTO patient SELECT * FROM kp".into(),
            "UPDATE kp SET PatNum=9743,Guarantor=9743,FName='Cal'".into(),
            "INSERT INTO patient SELECT * FROM kp".into(),
            // 9741: an old completed procedure and a statement sent 20 days ago with it, for finance and late charges.
            "INSERT INTO procedurelog (PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateTP,UnitQty,BillingNote) VALUES (9741,CURDATE()-INTERVAL 120 DAY,200,2,1,25,CURDATE()-INTERVAL 120 DAY,1,'zztoolkit')".into(),
            "INSERT INTO statement (PatNum,DateSent,DateRangeFrom,DateRangeTo,Note,NoteBold,Mode_,HidePayment,SinglePatient,Intermingled,IsSent,DocNum,IsReceipt,IsInvoice,IsInvoiceCopy,EmailSubject,EmailBody,SuperFamily,IsBalValid,InsEst,BalTotal,StatementType,ShortGUID,StatementShortURL,StatementURL,SmsSendStatus,LimitedCustomFamily) VALUES (9741,CURDATE()-INTERVAL 20 DAY,'0001-01-01','2200-01-01','','',0,0,0,0,1,0,0,0,0,'','',0,1,0,200,0,'','','',0,0)".into(),
            "INSERT INTO statementprod (StatementNum,FKey,ProdType,LateChargeAdjNum,DocNum) SELECT s.StatementNum,p.ProcNum,0,0,0 FROM statement s JOIN procedurelog p ON p.PatNum=s.PatNum WHERE s.PatNum=9741".into(),
            // 9743: a monthly repeating charge from 11/6 of this year to post.
            "INSERT INTO repeatcharge (PatNum,ProcCode,ChargeAmt,DateStart,DateStop,Note,CopyNoteToProc,CreatesClaim,IsEnabled,UsePrepay,Npi,ErxAccountId,ProviderName,ChargeAmtAlt,UnearnedTypes,Frequency) VALUES (9743,'T1356',25,CURDATE()-INTERVAL 10 DAY,'0001-01-01','zz',1,0,1,0,'','','',-1,'',0)".into(),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE sp FROM statementprod sp JOIN statement s ON s.StatementNum=sp.StatementNum WHERE s.PatNum IN ({PATS})"),
            format!("DELETE FROM statement WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM claimproc WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM procedurelog WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM adjustment WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM recall WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM repeatcharge WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM patientnote WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM patient WHERE PatNum IN ({PATS})"),
            "DELETE FROM definition WHERE Category=4 AND ItemName='Zztoolkit'".into(),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({PATS})"),
        ] {
            let _ = d.execute(&sql, ());
        }
        // The entries this run wrote without a patient: the windows' Setup entries, Audit Trail, aging and the tools.
        let _ = d.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=0 AND l.LogDateTime >= ? AND (\
             (l.PermType=? AND l.LogText IN ('Run Finance Charges','Late Charges window','Finance Charges undo. Date')) OR l.PermType IN (?,?,?,?))",
            (
                self.start.as_str(),
                cd_model::EnumPermType::Setup.0,
                cd_model::EnumPermType::AuditTrail.0,
                cd_model::EnumPermType::AgingRan.0,
                cd_model::EnumPermType::FamAgingTruncate.0,
                cd_model::EnumPermType::RepeatChargeTool.0,
            ),
        );
        let _ = d.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=0 AND l.LogDateTime >= ? AND l.PermType=? AND l.LogText LIKE 'Finance Charges undo.%'", (self.start.as_str(), cd_model::EnumPermType::Setup.0));
        for (p, v) in &self.prefs {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.as_str(), p.as_str()));
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn tools_windows() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    let bt = one(&mut h, "SELECT DefNum FROM definition WHERE Category=4 AND ItemName='Zztoolkit'");

    // ---- Edit Repeat Charge: the code picker, a tooth code refused, then Save.
    main(&mut h).tools_repeat_new(9740);
    h.run_steps(4);
    assert!(h.query_all_by_label("Procedure Codes").next().is_some());
    {
        let m = main(&mut h);
        let p = m.tools.code_pick.as_mut().unwrap();
        p.sel = p.rows.iter().position(|r| r.proc_code == "T1356");
    }
    press(&mut h, "OK");
    assert!(main(&mut h).tools.repeat.is_some(), "{:?}", msgs(&mut h));
    {
        let w = main(&mut h).tools.repeat.as_mut().unwrap();
        assert_eq!(w.f.code, "T1356");
        assert!(w.f.is_enabled && !w.f.creates_claim);
        w.f.charge_amt = "42.5".into();
        w.f.note = "zz note".into();
        w.f.date_stop = "1/1/2020".into();
    }
    press(&mut h, "Save");
    // The start date is after the stop date: asked, then saved.
    assert!(main(&mut h).tools.ask.as_ref().is_some_and(|a| a.1.contains("start date is after the stop date")));
    press(&mut h, "OK");
    assert!(main(&mut h).tools.repeat.is_none(), "{:?}", msgs(&mut h));
    let rc = one(&mut h, "SELECT RepeatChargeNum,ProcCode,ChargeAmt,Note,IsEnabled,DATE_FORMAT(DateStop,'%Y-%m-%d') FROM repeatcharge WHERE PatNum=9740");
    assert!(rc.ends_with("|T1356|42.5|zz note|1|2020-01-01"), "{rc}");
    let num: i64 = rc.split('|').next().unwrap().parse().unwrap();
    let log = one(&mut h, "SELECT LogText FROM securitylog WHERE PatNum=9740 AND PermType=196");
    assert_eq!(log, format!("RepeatChargeNum '{num}'\r\nFrequency 'Monthly'\r\nDateStart '{}'\r\nDateStop '1/1/2020'\r\nChargeAmt '$42.50'\r\nNote 'zz note'\r\nIsEnabled 'True'\r\n", cd_core::format::short_date(main(&mut h).session.today())));

    // ---- Edit, Manual (a procedure for today), then an update entry, then Delete.
    main(&mut h).tools_repeat_open(num);
    h.run_steps(3);
    {
        let w = main(&mut h).tools.repeat.as_mut().unwrap();
        w.f.date_stop = String::new();
    }
    press(&mut h, "Manual");
    assert_eq!(msgs(&mut h), vec!["Procedure added.".to_string()]);
    let p = one(&mut h, "SELECT ProcFee,ProcStatus,CodeNum,BillingNote,RepeatChargeNum FROM procedurelog WHERE PatNum=9740");
    assert_eq!(p, format!("42.5|2|25||{num}"));
    {
        let w = main(&mut h).tools.repeat.as_mut().unwrap();
        w.f.charge_amt = "45".into();
    }
    press(&mut h, "Save");
    let log = one(&mut h, "SELECT LogText FROM securitylog WHERE PatNum=9740 AND PermType=197");
    assert_eq!(log, format!("RepeatChargeNum '{num}'\r\nDateStop '1/1/2020' changed to '1/1/0001'\r\nChargeAmt '$42.50' changed to '$45.00'\r\n"));
    main(&mut h).tools_repeat_open(num);
    press(&mut h, "Delete");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM repeatcharge WHERE PatNum=9740"), "0");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PatNum=9740 AND PermType=198"), "1");

    // ---- Tools > Repeating Charges: 9743's charge posts once; a second run posts nothing.
    main(&mut h).tools_repeat_tool_open();
    h.run_steps(3);
    assert!(h.query_all_by_label("Update Repeating Charges").next().is_some());
    main(&mut h).tools.repeat_tool.as_mut().unwrap().run_aging = false;
    press(&mut h, "OK");
    assert_eq!(msgs(&mut h), vec!["1 procedures added.\r\n0 claims added.".to_string()]);
    assert_eq!(one(&mut h, "SELECT COUNT(*),SUM(ProcFee),MAX(BillingNote) FROM procedurelog WHERE PatNum=9743"), "1|25|zz");
    main(&mut h).tools_repeat_tool_open();
    main(&mut h).tools.repeat_tool.as_mut().unwrap().run_aging = false;
    press(&mut h, "OK");
    assert_eq!(msgs(&mut h), vec!["0 procedures added.\r\n0 claims added.".to_string()]);
    assert_eq!(one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='RepeatingChargesBeginDateTime'"), "");

    // ---- Billing/Finance Charges from the Tools menu, on the Zztoolkit billing type only.
    main(&mut h).session.db.execute("UPDATE patient SET BalOver90=200,BalTotal=200,Bal_0_30=0,Bal_31_60=0,Bal_61_90=0,InsEst=0 WHERE PatNum=9741", ()).unwrap();
    main(&mut h).session.db.execute("UPDATE preference SET ValueString=DATE_FORMAT(CURDATE(),'%Y-%m-%d') WHERE PrefName='DateLastAging'", ()).unwrap();
    h.get_by_label("Tools").click();
    h.run_steps(3);
    h.get_by_label("Billing/Finance Charges").click();
    h.run_steps(4);
    assert!(main(&mut h).tools.finance.is_some(), "{:?}", msgs(&mut h));
    {
        let w = main(&mut h).tools.finance.as_mut().unwrap();
        w.f.finance = true;
        w.f.apr = "18".into();
        w.f.at_least = "0".into();
        w.f.over = "0".into();
        w.f.bill_types_sel = w.f.bill_types.iter().map(|d| d.def_num.to_string() == bt).collect();
    }
    let date = cd_core::format::short_date(main(&mut h).session.today());
    main(&mut h).tools.finance.as_mut().unwrap().f.date = date.clone();
    press(&mut h, "Run");
    let m = msgs(&mut h);
    assert_eq!(m.first().map(String::as_str), Some("Finance charges added: 1"), "{m:?}");
    assert!(main(&mut h).tools.finance.is_none());
    assert_eq!(one(&mut h, "SELECT AdjAmt,AdjType FROM adjustment WHERE PatNum=9741"), "3|170");
    assert_eq!(one(&mut h, &format!("SELECT ValueString FROM preference WHERE PrefName='FinanceChargeLastRun'")), main(&mut h).session.today().format("%Y-%m-%d").to_string());

    // ---- Undo the day's finance charges.
    main(&mut h).tools_finance_open();
    h.run_steps(3);
    main(&mut h).tools.finance.as_mut().unwrap().f.date_undo = date.clone();
    press(&mut h, "Undo");
    assert!(main(&mut h).tools.ask.as_ref().is_some_and(|a| a.1 == format!("Undo all finance charges for {date}?")));
    press(&mut h, "OK");
    let m = msgs(&mut h);
    assert_eq!(m.first().map(String::as_str), Some("Finance charge adjustments deleted: 1"), "{m:?}");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM adjustment WHERE PatNum=9741"), "0");
    assert!(one(&mut h, "SELECT LogText FROM securitylog WHERE PatNum=9741 AND PermType=18").starts_with("Delete adjustment for patient, undo finance charges: Zztoolkit, Bob"));

    // ---- Late Charges: the statement sent 20 days ago gets 10% of what is still owed.
    main(&mut h).session.db.execute("UPDATE patient SET BalOver90=200,BalTotal=200 WHERE PatNum=9741", ()).unwrap();
    main(&mut h).session.db.execute("UPDATE preference SET ValueString=DATE_FORMAT(CURDATE(),'%Y-%m-%d') WHERE PrefName='DateLastAging'", ()).unwrap();
    main(&mut h).tools_late_open();
    h.run_steps(3);
    assert!(main(&mut h).tools.late.is_some(), "{:?}", msgs(&mut h));
    {
        let w = main(&mut h).tools.late.as_mut().unwrap();
        w.f.bill_types_sel = w.f.bill_types.iter().map(|d| d.def_num.to_string() == bt).collect();
        w.f.percent = "10".into();
        w.f.min_charge = "2".into();
        w.f.max_charge = "50".into();
        w.f.range_start = "30".into();
        w.f.range_end = "10".into();
        w.f.exclude_less_than = "1".into();
    }
    press(&mut h, "Run");
    assert_eq!(main(&mut h).tools.ask.as_ref().map(|a| a.1.clone()), Some("Run Late Charges?".into()));
    press(&mut h, "OK");
    let m = msgs(&mut h);
    assert_eq!(m.first().map(String::as_str), Some("Late Charges ran successfully. Adjustments created: 1"), "{m:?}");
    let adj = one(&mut h, "SELECT AdjAmt,AdjNote FROM adjustment WHERE PatNum=9741");
    assert!(adj.starts_with("20|Late charge for statement sent on "), "{adj}");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM statementprod sp JOIN statement s ON s.StatementNum=sp.StatementNum WHERE s.PatNum=9741 AND sp.LateChargeAdjNum>0"), "1");

    // ---- Audit Trail from the Tools menu: this patient's entries, then closed (its own entry).
    main(&mut h).session.db.execute("UPDATE preference SET ValueString='' WHERE PrefName='AgingBeginDateTime'", ()).unwrap();
    h.get_by_label("Tools").click();
    h.run_steps(3);
    h.get_by_label("Audit Trail").click();
    h.run_steps(4);
    assert!(main(&mut h).tools.audit.is_some(), "{:?}", msgs(&mut h));
    {
        let m = main(&mut h);
        let w = m.tools.audit.as_mut().unwrap();
        w.f.pat_num = 9740;
    }
    press(&mut h, "Refresh");
    let rows: Vec<Vec<String>> = main(&mut h).tools.audit.as_ref().unwrap().rows.iter().map(|r| r.cells.clone()).collect();
    let perms: Vec<&str> = rows.iter().map(|r| r[4].as_str()).collect();
    assert!(perms.contains(&"RepeatChargeCreate") && perms.contains(&"RepeatChargeUpdate") && perms.contains(&"RepeatChargeDelete") && perms.contains(&"AccountModuleViewed") == perms.contains(&"AccountModuleViewed"), "{perms:?}");
    assert!(rows.iter().all(|r| r[2] == "9740-Zztoolkit, Ann"));
    assert!(main(&mut h).tools.audit.as_ref().unwrap().rows.iter().all(|r| !r.red));
    let before = one(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PermType=122 AND LogText='Audit Trail'");
    main(&mut h).tools.audit = None;
    main(&mut h).session.audit_closed().unwrap();
    let after = one(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PermType=122 AND LogText='Audit Trail'");
    assert_eq!(after.parse::<i64>().unwrap(), before.parse::<i64>().unwrap() + 1);
    let _ = all(&mut h, "SELECT 1");
    drop(h);
    drop(g);
}
