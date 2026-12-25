//! Setting appointments complete with what used to be refused, on test patient 9966 of our own (plan 8966, a copy of
//! plan 12 with a per-visit patient amount): the Edit Appointment window's question about a completed procedure whose
//! provider differs (Yes takes the appointment's), then the menu's Complete with automatic sales tax and a per-visit
//! code. Everything is removed afterwards, also when the test fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use cd_model::ApptStatus;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-complete-more");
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

const PREFS: [&str; 4] = ["SalesTaxDoAutomate", "SalesTaxPercentage", "PerVisitPatAmountProcCode", "PerVisitInsAmountProcCode"];

struct Guard {
    prefs: Vec<String>,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| d.pref(p).unwrap().unwrap_or_default()).collect();
        let g = Guard { prefs };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9966,Guarantor=9966,LName='Zzcp2kit',FName='Ann',SuperFamily=0,PriProv=1,FeeSched=0",
            "INSERT INTO patient SELECT * FROM kp",
            "CREATE TEMPORARY TABLE kl AS SELECT * FROM insplan WHERE PlanNum=12",
            "UPDATE kl SET PlanNum=8966,PerVisitPatAmount=15,GroupName='Zzcp2kit'",
            "INSERT INTO insplan SELECT * FROM kl",
            "CREATE TEMPORARY TABLE ks AS SELECT * FROM inssub WHERE InsSubNum=7",
            "UPDATE ks SET InsSubNum=8966,PlanNum=8966,Subscriber=9966,SubscriberID='ZZ8966'",
            "INSERT INTO inssub SELECT * FROM ks",
            "INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,IsPending,Relationship,PatID,InsSubNum,OrthoAutoFeeBilledOverride,OrthoAutoNextClaimDate) VALUES (8966,9966,1,0,0,'',8966,-1,'0001-01-01')",
            "CREATE TEMPORARY TABLE kc AS SELECT * FROM procedurecode WHERE CodeNum=28",
            "UPDATE kc SET CodeNum=9792,ProcCode='Zzcp2kit',Descript='Zzcp2kit taxed',AbbrDesc='Zzkt',IsTaxed=1",
            "INSERT INTO procedurecode SELECT * FROM kc",
            "INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,ProvHyg,AptDateTime,InsPlan1,InsPlan2,ProcDescript,DateTStamp,SecDateTEntry,ClinicNum) VALUES \
             (99966,9966,1,'//XX//',0,1,1,0,'2026-12-20 10:00:00',8966,0,'','2026-12-01 09:00:00','2026-12-01 09:00:00',0), \
             (99967,9966,1,'//XX//',0,1,1,0,'2026-12-21 10:00:00',8966,0,'','2026-12-01 09:00:00','2026-12-01 09:00:00',0)",
            "INSERT INTO procedurelog (ProcNum,PatNum,AptNum,CodeNum,ProcFee,ProcStatus,ProvNum,ProcDate,DateTP,DateEntryC,UnitQty,ClinicNum) VALUES \
             (997660,9966,99966,28,70,2,3,'2026-12-10','2026-12-01','2026-12-10',1,0), \
             (997661,9966,99966,25,60,1,1,'2026-12-01','2026-12-01','0001-01-01',1,0), \
             (997662,9966,99967,9792,200,1,1,'2026-12-01','2026-12-01','0001-01-01',1,0)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9966",
            "DELETE FROM claimproc WHERE PatNum=9966",
            "DELETE FROM procnote WHERE PatNum=9966",
            "DELETE FROM adjustment WHERE PatNum=9966",
            "DELETE FROM procedurelog WHERE PatNum=9966",
            "DELETE FROM histappointment WHERE PatNum=9966",
            "DELETE FROM signalod WHERE FKey IN (99966,99967) OR (FKeyType = 'PatNum' AND FKey=9966)",
            "DELETE FROM appointment WHERE PatNum=9966",
            "DELETE FROM recall WHERE PatNum=9966",
            "DELETE FROM commlog WHERE PatNum=9966",
            "DELETE FROM encounter WHERE PatNum=9966",
            "DELETE FROM patplan WHERE PatPlanNum=8966",
            "DELETE FROM inssub WHERE InsSubNum=8966",
            "DELETE FROM insplan WHERE PlanNum=8966",
            "DELETE FROM procedurecode WHERE CodeNum=9792",
            "DELETE FROM patientnote WHERE PatNum=9966",
            "DELETE FROM patient WHERE PatNum=9966",
        ] {
            let _ = d.execute(sql, ());
        }
        for (p, v) in PREFS.iter().zip(&self.prefs) {
            let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v.as_str(), *p));
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn window_provider_question_then_menu_complete_with_sales_tax_and_per_visit_code() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    let q = |h: &mut Ui, sql: &str| main(h).session.db.rows(sql, ()).unwrap()[0].iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|");

    // The Edit Appointment window set complete: the completed procedure's provider differs, so it asks; Yes changes it.
    let form = super::appt_edit::ApptEditForm::open(&mut main(&mut h).session, 99966).unwrap();
    main(&mut h).appt_edit = Some(Box::new(form));
    h.run_steps(3);
    main(&mut h).appt_edit.as_mut().unwrap().changes.status = ApptStatus::Complete;
    h.run_steps(3);
    h.get_by_label("Save").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("Change the provider on the completed procedure(s) to match the provider on the appointment?").is_some(), "the provider question");
    assert_eq!(q(&mut h, "SELECT AptStatus FROM appointment WHERE AptNum=99966"), "1", "nothing written before the answer");
    press(&mut h, "Yes");
    assert!(main(&mut h).appt_edit.is_none(), "saved and closed: {:?}", h.state().message);
    assert_eq!(q(&mut h, "SELECT AptStatus FROM appointment WHERE AptNum=99966"), "2");
    assert_eq!(q(&mut h, "SELECT ProvNum,ProcStatus FROM procedurelog WHERE ProcNum=997660"), "1|2");
    assert_eq!(q(&mut h, "SELECT ProcStatus FROM procedurelog WHERE ProcNum=997661"), "2");
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PatNum=9966 AND FKey=997660 AND LogText LIKE 'Completed procedure T1698 edited by setting appointment complete. Provider was changed from DOC2 to %'"), "1");

    // The menu's Complete with sales tax automated and a per-visit patient code: the code is added and completed, and
    // the taxed procedure gets its sales tax adjustment.
    for sql in [
        "UPDATE preference SET ValueString='1' WHERE PrefName='SalesTaxDoAutomate'",
        "UPDATE preference SET ValueString='5' WHERE PrefName='SalesTaxPercentage'",
        "UPDATE preference SET ValueString='T4528' WHERE PrefName='PerVisitPatAmountProcCode'",
    ] {
        main(&mut h).session.db.execute(sql, ()).unwrap();
    }
    main(&mut h).menu_action(99967, super::appts::MenuAction::Complete).unwrap();
    h.run_steps(4);
    assert_eq!(q(&mut h, "SELECT AptStatus FROM appointment WHERE AptNum=99967"), "2");
    assert_eq!(q(&mut h, "SELECT p.ProcStatus,p.ProcFee FROM procedurelog p JOIN procedurecode c USING(CodeNum) WHERE p.AptNum=99967 AND c.ProcCode='T4528'"), "2|15");
    assert_eq!(q(&mut h, "SELECT COUNT(*),SUM(AdjAmt) FROM adjustment WHERE ProcNum=997662"), "1|10");
    assert!(q(&mut h, "SELECT ProcDescript FROM appointment WHERE AptNum=99967").contains("Zzkt"));
}
