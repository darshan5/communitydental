//! An old (non-dynamic) patient payment plan and a locked procedure on test rows of our own: the plan opens as
//! "Old Payment Plan" with its charges, Close Plan asks 24.3's question and Yes closes it with the close-out
//! charge; the locked procedure's Append adds a dated line to its note, and Invalidate deletes it with its graphics
//! hidden. Everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9749;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-plan-more");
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
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(d: &mut Db, sql: &str) -> String {
    d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

struct Guard;
impl Guard {
    fn new() -> Guard {
        let g = Guard;
        g.clean();
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9749,'Zzplankit','Eve',9749,0,1,0,'1980-01-01')",
            "INSERT INTO payplan (PayPlanNum,PatNum,Guarantor,PayPlanDate,APR,Note,PlanNum,CompletedAmt,IsClosed,Signature,PlanCategory,DatePayPlanStart,DateInterestStart,SecurityHash,NumberOfPayments) VALUES \
             (8749,9749,9749,'2026-10-01',0,'',0,300,0,'',0,'2026-10-01','0001-01-01','',3)",
            "INSERT INTO payplancharge (PayPlanChargeNum,PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,Interest,Note,ProvNum,ChargeType,ProcNum,SecDateTEntry) VALUES \
             (8749,8749,9749,9749,'2026-10-01',300,0,'credit',1,1,0,NOW()),(8750,8749,9749,9749,'2026-11-01',100,0,'',1,0,0,NOW()),\
             (8751,8749,9749,9749,'2027-01-01',100,0,'',1,0,0,NOW()),(8752,8749,9749,9749,'2027-02-01',100,0,'',1,0,0,NOW())",
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,CodeNum,ProvNum,DateTP,DateEntryC,UnitQty,IsLocked) VALUES (997470,9749,'2026-12-01',100,2,25,1,'2026-12-01','2026-12-01',1,1)",
            "INSERT INTO procnote (PatNum,ProcNum,EntryDateTime,UserNum,Note,SigIsTopaz,Signature) VALUES (9749,997470,'2026-12-01 09:00:00',1,'locked note',0,'')",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9749",
            "DELETE FROM payplancharge WHERE PayPlanNum=8749",
            "DELETE FROM payplan WHERE PayPlanNum=8749",
            "DELETE FROM procnote WHERE ProcNum=997470",
            "DELETE FROM claimproc WHERE ProcNum=997470",
            "DELETE FROM procedurelog WHERE ProcNum=997470",
            "DELETE FROM recall WHERE PatNum=9749",
            "DELETE FROM patientnote WHERE PatNum=9749",
            "DELETE FROM patient WHERE PatNum=9749",
        ] {
            let _ = d.execute(sql, ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn old_patient_plan_close_and_locked_procedure_append_invalidate() {
    let _g = Guard::new();
    let mut h = started();
    let mut d = Db::connect(&settings()).unwrap();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);

    // The old patient plan opens (it used to be refused) with its three charges and the treatment credit total.
    main(&mut h).edit_pay_plan(8749).unwrap();
    h.run_steps(6);
    {
        let w = main(&mut h).pay_plan.as_ref().expect("the plan window");
        assert!(!w.view.is_ins);
        assert_eq!(w.totals.rows.len(), 3);
        assert_eq!(w.totals.total_tx, "300.00");
        assert_eq!(w.guar_name, "Zzplankit, Eve");
    }
    assert!(h.query_by_label("Old Payment Plan").is_some(), "the title");
    press(&mut h, "Close Plan");
    let q = main(&mut h).pay_plan.as_ref().unwrap().close_pat.clone().expect("24.3's close question");
    assert!(q.starts_with("Interest will be removed from future charges"), "{q}");
    press(&mut h, "Yes");
    assert!(main(&mut h).pay_plan.is_none(), "the window closes");
    assert_eq!(one(&mut d, "SELECT IsClosed FROM payplan WHERE PayPlanNum=8749"), "1");
    assert_eq!(one(&mut d, "SELECT COUNT(*) FROM payplancharge WHERE PayPlanNum=8749 AND Note='Close Out Charge'"), "1");

    // The locked procedure: Save is off; Append adds a dated line to the note.
    main(&mut h).edit_procedure(997470).unwrap();
    h.run_steps(6);
    assert!(h.query_by_label("Locked").is_some(), "the Locked label");
    press(&mut h, "Append");
    main(&mut h).proc_edit.as_mut().unwrap().append = Some("added later".into());
    press(&mut h, "Save");
    assert!(main(&mut h).proc_edit.is_none(), "Append closes the window");
    let note = one(&mut d, "SELECT Note FROM procnote WHERE ProcNum=997470 ORDER BY ProcNoteNum DESC LIMIT 1");
    assert!(note.starts_with("locked note\r\n") && note.ends_with("Admin:  added later"), "{note:?}");

    // Invalidate: the procedure is deleted with its graphics hidden.
    main(&mut h).edit_procedure(997470).unwrap();
    h.run_steps(6);
    press(&mut h, "Invalidate");
    assert!(main(&mut h).proc_edit.is_none());
    assert_eq!(one(&mut d, "SELECT CONCAT(ProcStatus,'|',HideGraphics) FROM procedurelog WHERE ProcNum=997470"), "6|1");
    assert_eq!(one(&mut d, "SELECT COUNT(*) FROM securitylog WHERE PatNum=9749 AND LogText LIKE 'Invalidated: T1356 (C), 12/1/2026, $100.00, Deleted'"), "1");
}

const PAT2: i64 = 9747;

struct Guard2;
impl Guard2 {
    fn new() -> Guard2 {
        let g = Guard2;
        g.clean();
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9747,'Zzplankit','Fay',9747,0,1,0,'1980-01-01')",
            "INSERT INTO payplan (PayPlanNum,PatNum,Guarantor,PayPlanDate,APR,Note,PlanNum,CompletedAmt,IsClosed,Signature,PlanCategory,DatePayPlanStart,DateInterestStart,SecurityHash,NumberOfPayments) VALUES \
             (8747,9747,9747,'2026-10-01',0,'',0,300,0,'',0,'2026-10-01','0001-01-01','',3)",
            "INSERT INTO payplancharge (PayPlanChargeNum,PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,Interest,Note,ProvNum,ChargeType,ProcNum,SecDateTEntry) VALUES \
             (8747,8747,9747,9747,'2026-10-01',300,0,'credit',1,1,0,NOW()),(8753,8747,9747,9747,'2026-11-01',100,0,'',1,0,0,NOW()),\
             (8754,8747,9747,9747,'2027-01-01',100,0,'',1,0,0,NOW()),(8755,8747,9747,9747,'2027-02-01',100,0,'',1,0,0,NOW())",
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,CodeNum,ProvNum,DateTP,DateEntryC,UnitQty) VALUES (997471,9747,'2026-12-01',80,2,25,1,'2026-12-01','2026-12-01',1)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9747",
            "DELETE FROM payplancharge WHERE PayPlanNum=8747",
            "DELETE FROM payplan WHERE PayPlanNum=8747",
            "DELETE FROM claimproc WHERE ProcNum=997471",
            "DELETE FROM procedurelog WHERE ProcNum=997471",
            "DELETE FROM recall WHERE PatNum=9747",
            "DELETE FROM patientnote WHERE PatNum=9747",
            "DELETE FROM patient WHERE PatNum=9747",
        ] {
            let _ = d.execute(sql, ());
        }
    }
}
impl Drop for Guard2 {
    fn drop(&mut self) {
        self.clean();
    }
}

/// View Tx Credits adds a credit for the patient's procedure, Recalculate redoes the future charges, Add Adjustment
/// gives 24.3's message while no default adjustment type is set, and Save writes the new credit.
#[test]
fn old_patient_plan_tx_credits_recalculate_and_adjustment() {
    let _g = Guard2::new();
    let mut h = started();
    let mut d = Db::connect(&settings()).unwrap();
    main(&mut h).select_patient_num(PAT2).unwrap();
    h.run_steps(3);
    main(&mut h).edit_pay_plan(8747).unwrap();
    h.run_steps(6);

    press(&mut h, "View Tx Credits");
    {
        let m = main(&mut h);
        let c = m.pay_plan.as_mut().unwrap().credits.as_mut().expect("the Tx Credits window");
        let row = c.w.entries.iter().position(|e| !e.is_charge && e.proc_num_ord == 997471).expect("the procedure row");
        c.sel = vec![row];
        c.boxes = m.session.pay_plan_credit_boxes(&c.w, &[row]);
        assert_eq!((c.boxes.button.as_str(), c.boxes.amt.as_str(), c.boxes.code.as_str()), ("Add", "80.00", "T1356"));
    }
    assert!(h.query_by_label("Payment Plan Credits").is_some(), "the window's title");
    press(&mut h, "Add");
    assert_eq!(main(&mut h).pay_plan.as_ref().unwrap().credits.as_ref().unwrap().w.credits.len(), 2);
    press(&mut h, "Save");
    {
        let w = main(&mut h).pay_plan.as_ref().unwrap();
        assert!(w.credits.is_none(), "the credits window closes");
        assert_eq!(w.fields.completed_amt, "380.00");
        assert_eq!(w.totals.total_tx, "380.00");
    }

    // Recalculate: its window, Save, and the future charges recalculated.
    press(&mut h, "Recalculate");
    assert!(main(&mut h).pay_plan.as_ref().unwrap().recalc.is_some(), "the recalculate window");
    press(&mut h, "Save");
    {
        let w = main(&mut h).pay_plan.as_ref().unwrap();
        assert!(w.recalc.is_none());
        assert_eq!(w.error, None);
        assert!(w.view.charges.iter().any(|c| c.charge_type == cd_model::PayPlanChargeType::Debit && c.pay_plan_charge_num == 0), "recalculated charges");
    }

    // Add Adjustment: no default adjustment type in cdtest.
    press(&mut h, "Add Adjustment");
    assert_eq!(
        main(&mut h).pay_plan.as_ref().unwrap().error.as_deref(),
        Some("Adjustments cannot be created for payment plans until a default adjustment type has been selected in account preferences.")
    );

    // Save: the Tx mismatch question, OK, and the credit for the procedure is written.
    press(&mut h, "Save");
    if main(&mut h).pay_plan.as_ref().is_some_and(|w| w.question.is_some()) {
        press(&mut h, "OK");
    }
    assert!(main(&mut h).pay_plan.is_none(), "the plan window closes");
    assert_eq!(one(&mut d, "SELECT Principal FROM payplancharge WHERE PayPlanNum=8747 AND ChargeType=1 AND ProcNum=997471"), "80");
    assert_eq!(one(&mut d, "SELECT CompletedAmt FROM payplan WHERE PayPlanNum=8747"), "380");
}
