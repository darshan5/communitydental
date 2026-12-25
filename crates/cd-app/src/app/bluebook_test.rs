//! Setup > Family / Insurance > Insurance Blue Book: the grid, the message for a rule that can't be edited, a rule
//! edit, Up, choosing Blue Book (the share question answered No) and Save with its settings, rules, Prefs signal and
//! Setup entry; then the Blue Book estimate and sync on a test patient of our own (9855) with received claims. The
//! settings, rules and rows are put back afterwards, also on failure.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use cd_model::{ClaimProc, InsBlueBookRule, InsBlueBookRuleType, Procedure};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-bluebook");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 1000.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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

const PREFS: [&str; 5] = ["InsBlueBookAnonShareEnable", "InsBlueBookUsePlanNumOverride", "InsBlueBookAllowedFeeMethod", "AllowedFeeSchedsAutomate", "InsBlueBookUcrFeePercent"];
const PAT: i64 = 9855;

struct Guard {
    prefs: Vec<String>,
    rules: Vec<InsBlueBookRule>,
    max_log: i64,
    max_sig: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| d.pref(p).unwrap().unwrap_or_default()).collect();
        let rules = d.select::<InsBlueBookRule>("", ()).unwrap();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let max_sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let g = Guard { prefs, rules, max_log, max_sig };
        g.clean();
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE FROM insbluebooklog WHERE ClaimProcNum IN (SELECT ClaimProcNum FROM claimproc WHERE PatNum={PAT})"),
            format!("DELETE FROM insbluebook WHERE ClaimNum IN (8855,8856) OR PlanNum=8855"),
            format!("DELETE FROM claimproc WHERE PatNum={PAT}"),
            "DELETE FROM claim WHERE ClaimNum IN (8855,8856)".into(),
            format!("DELETE FROM procedurelog WHERE PatNum={PAT}"),
            "DELETE FROM benefit WHERE BenefitNum=100705".into(),
            "DELETE FROM patplan WHERE PatPlanNum=8855".into(),
            "DELETE FROM inssub WHERE InsSubNum=8855".into(),
            "DELETE FROM insplan WHERE PlanNum=8855".into(),
            "DELETE FROM carrier WHERE CarrierNum=8855".into(),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum={PAT}"),
            format!("DELETE FROM patientnote WHERE PatNum={PAT}"),
            format!("DELETE FROM patient WHERE PatNum={PAT}"),
        ] {
            let _ = d.execute(&sql, ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
        let mut d = Db::connect(&settings()).unwrap();
        for (p, v) in PREFS.iter().zip(&self.prefs) {
            let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v.as_str(), *p));
        }
        for r in &self.rules {
            let _ = d.execute("UPDATE insbluebookrule SET ItemOrder=?,LimitType=?,LimitValue=? WHERE InsBlueBookRuleNum=?", (r.item_order, r.limit_type.0, r.limit_value, r.ins_blue_book_rule_num));
        }
        let _ = d.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > {} AND l.PermType = 8 AND l.LogText = 'Insurance Blue Book'", self.max_log), ());
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum > {} AND IType = 5 AND FKey = 0", self.max_sig), ());
    }
}

#[test]
fn insurance_blue_book_window_estimates_and_sync() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    {
        let mut d = Db::connect(&settings()).unwrap();
        d.execute("UPDATE preference SET ValueString='0' WHERE PrefName IN ('AllowedFeeSchedsAutomate','InsBlueBookAnonShareEnable')", ()).unwrap();
        d.execute("UPDATE preference SET ValueString='2' WHERE PrefName='InsBlueBookAllowedFeeMethod'", ()).unwrap();
        d.execute("UPDATE preference SET ValueString='1' WHERE PrefName='InsBlueBookUsePlanNumOverride'", ()).unwrap();
        d.execute("UPDATE preference SET ValueString='80' WHERE PrefName='InsBlueBookUcrFeePercent'", ()).unwrap();
    }
    main(&mut h).bluebook_open();
    h.run_steps(4);
    let rows = main(&mut h).bluebook.win.as_ref().expect("the window").rows();
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0][0], "Manual blue book fee schedule");
    assert_eq!(rows[5], ["UCR fee".to_string(), "All".into(), "None".into(), "0".into()]);
    // The UCR rule can't be edited.
    {
        let w = main(&mut h).bluebook.win.as_ref().unwrap();
        let i = w.rules.iter().position(|r| r.rule_type == InsBlueBookRuleType::UcrFee).unwrap();
        assert_eq!(w.edit_open(i).err().as_deref(), Some("The rules Manual Blue Book Fee Schedule and UCR Fee cannot be edited."));
    }
    // Edit the carrier rule to 6 months, move it up, choose Blue Book and Average.
    {
        let st = &mut main(&mut h).bluebook;
        let w = st.win.as_mut().unwrap();
        let i = w.rules.iter().position(|r| r.rule_type == InsBlueBookRuleType::InsuranceCarrier).unwrap();
        let mut e = w.edit_open(i).unwrap();
        e.limit_type = 2;
        e.limit_type_changed();
        e.limit_value = "6".into();
        w.edit_save(i, &e).unwrap();
        st.sel = w.move_rule(Some(i), true).unwrap();
        w.feature = 2;
        w.feature_changed();
        w.method = 1;
    }
    press(&mut h, "Save");
    // The share question (the setting was Off): No.
    assert!(main(&mut h).bluebook.ask.is_some(), "the share question");
    press(&mut h, "No");
    assert!(main(&mut h).bluebook.win.is_none(), "saved and closed: {:?}", main(&mut h).bluebook.message);
    {
        let db = &mut main(&mut h).session.db;
        assert_eq!(db.pref("AllowedFeeSchedsAutomate").unwrap().as_deref(), Some("2"));
        assert_eq!(db.pref("InsBlueBookAnonShareEnable").unwrap().as_deref(), Some("1"));
        assert_eq!(db.pref("InsBlueBookAllowedFeeMethod").unwrap().as_deref(), Some("1"));
        let r = db.select::<InsBlueBookRule>("WHERE RuleType = 2", ()).unwrap();
        assert_eq!((r[0].limit_type.0, r[0].limit_value), (2, 6));
        let logs = db.rows(&format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {} AND PermType = 8 AND LogText = 'Insurance Blue Book'", g.max_log), ()).unwrap()[0][0].as_i64();
        assert_eq!(logs, 1);
        let sigs = db.rows(&format!("SELECT COUNT(*) FROM signalod WHERE SignalNum > {} AND IType = 5", g.max_sig), ()).unwrap()[0][0].as_i64();
        assert!(sigs >= 1);
    }
    // A patient on a category percentage plan using the Blue Book: two received claims (allowed 75 and 85), then an
    // estimate for a planned exam takes the carrier's average (80 x 80%) and logs how.
    {
        let s = &mut main(&mut h).session;
        for sql in [
            "INSERT INTO carrier (CarrierNum,CarrierName,CarrierGroupName) VALUES (8855,'Zztest BB Kit',0)".to_string(),
            "INSERT INTO insplan (PlanNum,CarrierNum,PlanType,GroupNum,GroupName,FeeSched,IsBlueBookEnabled,ManualFeeSchedNum,FilingCode) VALUES (8855,8855,'','ZZK1','Zztest BB',0,1,0,0)".into(),
            format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,Birthdate) VALUES ({PAT},'Zztestbbkit','Ann',{PAT},0,1,'1980-01-01')"),
            format!("INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,SubscriberID,DateEffective,ReleaseInfo,AssignBen) VALUES (8855,8855,{PAT},'ZZK','2020-01-01',1,1)"),
            format!("INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,Relationship,InsSubNum) VALUES (8855,{PAT},1,0,8855)"),
            "INSERT INTO benefit (BenefitNum,PlanNum,CovCatNum,BenefitType,Percent,MonetaryAmt,TimePeriod,QuantityQualifier,Quantity,CodeNum,CoverageLevel) VALUES (100705,8855,1,1,80,-1,1,0,0,0,0)".into(),
            format!("INSERT INTO procedurelog (ProcNum,PatNum,CodeNum,ProcFee,ProcStatus,ProcDate,ProvNum,UnitQty) VALUES (995870,{PAT},1,100,2,CURDATE()-INTERVAL 30 DAY,1,1),(995871,{PAT},1,100,2,CURDATE()-INTERVAL 60 DAY,1,1),(995872,{PAT},1,100,1,CURDATE(),1,1)"),
            format!("INSERT INTO claim (ClaimNum,PatNum,PlanNum,InsSubNum,ClaimType,ClaimStatus,DateService,ClaimFee,InsPayAmt) VALUES (8855,{PAT},8855,8855,'P','R',CURDATE()-INTERVAL 30 DAY,100,60),(8856,{PAT},8855,8855,'P','R',CURDATE()-INTERVAL 60 DAY,100,40)"),
            format!("INSERT INTO claimproc (ClaimProcNum,ProcNum,ClaimNum,PatNum,ProvNum,FeeBilled,Status,InsPayAmt,PlanNum,AllowedOverride,ProcDate,InsSubNum,DedEstOverride,InsEstTotalOverride,PaidOtherInsOverride,WriteOffEstOverride,PercentOverride,CopayOverride,Percentage,CopayAmt) VALUES (995870,995870,8855,{PAT},1,100,1,60,8855,75,CURDATE()-INTERVAL 30 DAY,8855,-1,-1,-1,-1,-1,-1,-1,-1),(995871,995871,8856,{PAT},1,100,1,40,8855,85,CURDATE()-INTERVAL 60 DAY,8855,-1,-1,-1,-1,-1,-1,-1,-1)"),
        ] {
            s.db.execute(&sql, ()).unwrap();
        }
        s.blue_book_sync(&[8855, 8856]).unwrap();
        let books = s.db.rows("SELECT ProcNum,AllowedOverride FROM insbluebook WHERE ClaimNum IN (8855,8856) ORDER BY ProcNum", ()).unwrap();
        assert_eq!(books.iter().map(|r| (r[0].as_i64(), r[1].as_f64())).collect::<Vec<_>>(), vec![(995870, 75.0), (995871, 85.0)]);
        let data = s.ins_data(PAT).unwrap();
        let p = s.db.select_one::<Procedure>(995872).unwrap().unwrap();
        let mut cps = s.db.select::<ClaimProc>("WHERE PatNum = ?", (PAT,)).unwrap();
        s.compute_estimates(&p, &mut cps, true, &data, None, true).unwrap();
        let est = s.db.select::<ClaimProc>("WHERE ProcNum = 995872", ()).unwrap();
        assert_eq!(est[0].ins_est_total, 64.0);
        let logs = s.blue_book_logs_for(est[0].claim_proc_num).unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].description, "Rule Type: Allowed fees from received claims with matching Insurance Plan. Method: Average. Allowed amount: 80.00.");
        // Over the fee, a received claim's row goes again on the next sync.
        s.db.execute("UPDATE claimproc SET InsPayAmt=150 WHERE ClaimProcNum=995871", ()).unwrap();
        s.blue_book_sync(&[8856]).unwrap();
        assert_eq!(s.db.rows("SELECT COUNT(*) FROM insbluebook WHERE ClaimNum = 8856", ()).unwrap()[0][0].as_i64(), 0);
    }
    drop(h);
    drop(g);
}
