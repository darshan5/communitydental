//! Kittest for the Treatment Plan module's Update Fees, Discount, Plan Appt and the saved plan edit window, on cdtest
//! with its own patient 9727, its two treatment-planned procedures and a signed saved plan. Everything the module and
//! the windows made is removed afterwards (the plans it audits in, estimates, the planned appointment and its history,
//! log entries with their hashes, its appointment signals), also when it fails.
use super::super::shell::{Main, Module};
use super::super::{App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9727;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(i64);

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d, 0);
        let sig: i64 = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,Birthdate,PatStatus,PriProv,SecProv,ClinicNum,PlannedIsDone) VALUES ({PAT},'Zztest','Tpmore',{PAT},'1980-01-02',0,1,2,0,1)"), ()).unwrap();
        d.execute(
            &format!("INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateTP,BaseUnits,UnitQty) VALUES (997736,{PAT},CURDATE(),1,1,1,25,'','',CURDATE(),0,1),(997737,{PAT},CURDATE(),2,1,1,26,'','',CURDATE(),0,1)"),
            (),
        )
        .unwrap();
        d.execute(&format!("INSERT INTO treatplan (TreatPlanNum,PatNum,DateTP,Heading,Note,Signature,TPStatus,TPType,SignatureText,SignaturePractice,SignaturePracticeText,SecUserNumEntry) VALUES (9737,{PAT},'2026-03-04','Zztest Saved','A note.','sig',0,0,'Ann','','',1)"), ()).unwrap();
        Guard(sig)
    }

    fn clean(d: &mut cd_db::Db, sig: i64) {
        d.execute(&format!("DELETE FROM treatplanattach WHERE TreatPlanNum IN (SELECT TreatPlanNum FROM treatplan WHERE PatNum={PAT})"), ()).unwrap();
        d.execute(&format!("DELETE FROM proctp WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM treatplan WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM claimproc WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM procedurelog WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM histappointment WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM appointment WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
        // The planned appointment's signals: for this patient, and its providers sent with them.
        d.execute(
            &format!(
                "DELETE FROM signalod WHERE SignalNum IN (SELECT SignalNum FROM (SELECT s.SignalNum FROM signalod s WHERE s.SignalNum>{sig} AND s.IType=68 AND ((s.FKeyType='PatNum' AND s.FKey={PAT}) OR \
                 (s.FKeyType='Provider' AND EXISTS (SELECT 1 FROM signalod p WHERE p.SignalNum>{sig} AND p.IType=68 AND p.FKeyType='PatNum' AND p.FKey={PAT} AND p.SigDateTime=s.SigDateTime)))) t)"
            ),
            (),
        )
        .unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        Guard::clean(&mut db(), self.0);
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-tp-more");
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
fn select_plan(h: &mut Ui, num: Option<i64>) {
    let m = main(h);
    let v = m.treat_plan.as_mut().expect("the module opened");
    v.selected_plan = v.module.plans.iter().position(|p| num.map_or(p.tp_status == cd_model::TreatPlanStatus::Active, |n| p.treat_plan_num == n)).expect("the plan is listed");
    v.fill(&mut m.session).unwrap();
}

#[test]
fn treat_plan_tools() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    press(&mut h, "Tx Plan");
    assert_eq!(main(&mut h).module, Module::TreatPlan);
    select_plan(&mut h, None);
    h.run_steps(2);

    // Update Fees asks, then puts the current fees on the procedures.
    press(&mut h, "Update Fees");
    assert!(main(&mut h).treat_plan.as_ref().unwrap().ask_update, "the question is open");
    press(&mut h, "OK");
    assert!(!main(&mut h).treat_plan.as_ref().unwrap().ask_update);
    let fees = one(&mut h, &format!("SELECT GROUP_CONCAT(ProcFee ORDER BY ProcNum) FROM procedurelog WHERE PatNum={PAT}"));
    let fee = |h: &mut Ui, code: i64| one(h, &format!("SELECT IFNULL((SELECT Amount FROM fee WHERE CodeNum={code} AND FeeSched=(SELECT FeeSched FROM provider WHERE ProvNum=1) AND ClinicNum=0 AND ProvNum=0 LIMIT 1),0)"));
    let want = format!("{},{}", fee(&mut h, 25), fee(&mut h, 26));
    assert_eq!(fees, want, "{:?}", main(&mut h).info);

    // Discount on every procedure (none selected): 10 percent, with a log entry each.
    press(&mut h, "Discount");
    {
        let v = main(&mut h).treat_plan.as_mut().unwrap();
        let w = v.discount.as_mut().expect("the Discount window opened");
        assert_eq!(w.procs.len(), 2);
        w.percent = "10".into();
    }
    press(&mut h, "Save");
    assert!(main(&mut h).treat_plan.as_ref().unwrap().discount.is_none(), "{:?}", main(&mut h).info);
    assert_eq!(one(&mut h, &format!("SELECT SUM(ABS(Discount-ProcFee*0.1)<0.0001) FROM procedurelog WHERE PatNum={PAT}")), "2");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=82 AND LogText LIKE 'Discount created or changed from Treat Plan module for procedure: %Attributed a 10 percent discount%'")), "2");
    // Again, with discounts already set: asked first.
    press(&mut h, "Discount");
    press(&mut h, "Save");
    assert!(main(&mut h).treat_plan.as_ref().unwrap().discount.as_ref().unwrap().ask_overwrite);
    press(&mut h, "No");
    press(&mut h, "Cancel");

    // Plan Appt with the first procedure: a planned appointment opens in Edit Appointment with it selected; Save attaches it.
    {
        let m = main(&mut h);
        let v = m.treat_plan.as_mut().unwrap();
        let i = v.rows.iter().position(|r| r.proc_num == 997736).expect("the procedure's row");
        v.selected_rows = [i].into_iter().collect();
    }
    press(&mut h, "Plan Appt");
    let apt = main(&mut h).tp_planned.expect("Plan Appt opened the planned appointment").0;
    assert!(main(&mut h).appt_edit.as_ref().unwrap().changes.attached.contains(&997736));
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(AptStatus,'|',ItemOrderPlanned) FROM appointment WHERE AptNum={apt}")), "6|1");
    press(&mut h, "Save");
    assert!(main(&mut h).appt_edit.is_none(), "{:?}", main(&mut h).info);
    assert!(main(&mut h).tp_planned.is_none());
    assert_eq!(one(&mut h, &format!("SELECT PlannedAptNum FROM procedurelog WHERE ProcNum=997736")), apt.to_string());
    assert_eq!(one(&mut h, &format!("SELECT PlannedIsDone FROM patient WHERE PatNum={PAT}")), "0");
    // Plan Appt again with the same procedure is refused.
    {
        let m = main(&mut h);
        let v = m.treat_plan.as_mut().unwrap();
        let i = v.rows.iter().position(|r| r.proc_num == 997736).expect("the procedure's row");
        v.selected_rows = [i].into_iter().collect();
    }
    press(&mut h, "Plan Appt");
    assert!(main(&mut h).info.as_deref().unwrap_or_default().starts_with("The selected procedure(s) are already attached"), "{:?}", main(&mut h).info);
    main(&mut h).info = None;

    // The signed saved plan: Save is off until the signature is cleared; then the heading and presenter are saved.
    select_plan(&mut h, Some(9737));
    {
        let m = main(&mut h);
        let plan = m.session.db.select_one::<cd_model::TreatPlan>(9737).unwrap().unwrap();
        let w = super::more::SavedEditWin::open(&mut m.session, plan).unwrap();
        assert!(!w.data.save_enabled());
        m.treat_plan.as_mut().unwrap().saved_edit = Some(Box::new(w));
    }
    h.run_steps(2);
    press(&mut h, "Clear Signature");
    {
        let m = main(&mut h);
        let admin = m.session.user.clone();
        let w = m.treat_plan.as_mut().unwrap().saved_edit.as_mut().unwrap();
        assert!(w.data.save_enabled());
        w.heading = "Zztest Renamed".into();
        w.data.presenter = Some(admin);
    }
    press(&mut h, "Save");
    assert!(main(&mut h).treat_plan.as_ref().unwrap().saved_edit.is_none(), "{:?}", main(&mut h).info);
    assert_eq!(one(&mut h, "SELECT CONCAT(Heading,'|',Signature,'|',SignatureText,'|',UserNumPresenter>0) FROM treatplan WHERE TreatPlanNum=9737"), "Zztest Renamed|||1");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=38 AND LogText='Edit TP: 3/4/2026'")), "1");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=123 AND LogText LIKE 'TP Presenter Changed from \"null\" to %'")), "1");
}
