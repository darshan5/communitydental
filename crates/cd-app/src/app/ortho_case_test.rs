//! Ortho cases on a patient of our own (9962) with ortho codes in Setup: the Account module's Ortho Cases grid and Add
//! Ortho Case; the Ortho Case window's boxes (the linked figures), its message for fees that don't add up, Save; the
//! banding completed in Edit Procedure taking the case's fee and date; a visit completed from the Chart's set-complete
//! linking to the case; and a linked procedure's status refused. Everything is removed afterwards, also when it
//! fails part way. The settings are changed, so this takes turns with the Preferences tests.
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_core::ortho_case::OrthoBox;
use cd_db::{Db, Settings};
use cd_model::*;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9962;
const PREFS: [&str; 4] = ["OrthoBandingCodes", "OrthoVisitCodes", "OrthoDebondCodes", "AllowSettingProcsComplete"];

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-ortho-case");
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
    for _ in 0..3 {
        h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").scroll_to_me();
        h.run_steps(3);
    }
    h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").click();
    h.run_steps(4);
}

/// The fixture and its removal on drop; the four settings put back as they were.
struct Guard {
    prefs: Vec<(String, String)>,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let prefs = PREFS.iter().map(|p| (p.to_string(), d.pref(p).unwrap().unwrap_or_default())).collect();
        let g = Guard { prefs };
        g.clean();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9962,'Zzorthokit','Olga',9962,0,1,40,'2012-01-01')",
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateTP,UnitQty,DateEntryC,ToothRange,ToothNum,Surf) VALUES (997980,9962,'2026-12-20',999,1,1,34,'2026-12-20',1,'2026-12-20','','',''),(997981,9962,'2026-12-21',55,1,1,36,'2026-12-21',1,'2026-12-21','','','')",
            "UPDATE preference SET ValueString='T8351' WHERE PrefName='OrthoBandingCodes'",
            "UPDATE preference SET ValueString='T8515' WHERE PrefName='OrthoVisitCodes'",
            "UPDATE preference SET ValueString='N4113' WHERE PrefName='OrthoDebondCodes'",
            "UPDATE preference SET ValueString='1' WHERE PrefName='AllowSettingProcsComplete'",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM orthoproclink WHERE OrthoCaseNum IN (SELECT OrthoCaseNum FROM orthocase WHERE PatNum = 9962)",
            "DELETE FROM orthoschedule WHERE OrthoScheduleNum IN (SELECT FKey FROM orthoplanlink WHERE LinkType = 0 AND OrthoCaseNum IN (SELECT OrthoCaseNum FROM orthocase WHERE PatNum = 9962))",
            "DELETE FROM orthoplanlink WHERE OrthoCaseNum IN (SELECT OrthoCaseNum FROM orthocase WHERE PatNum = 9962)",
            "DELETE FROM orthocase WHERE PatNum = 9962",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = 9962",
            "DELETE FROM claimproc WHERE PatNum = 9962",
            "DELETE FROM adjustment WHERE PatNum = 9962",
            "DELETE FROM procnote WHERE PatNum = 9962",
            "DELETE FROM recall WHERE PatNum = 9962",
            "DELETE FROM procedurelog WHERE PatNum = 9962",
            "DELETE FROM patientnote WHERE PatNum = 9962",
            "DELETE FROM patient WHERE PatNum = 9962",
        ] {
            d.execute(sql, ()).unwrap();
        }
        for (p, v) in &self.prefs {
            d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v.clone(), p.clone())).unwrap();
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn account_ortho_cases_window_and_linking() {
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).switch_module(Module::Account).unwrap();
    h.run_steps(6);
    let (rows, add_on) = main(&mut h).account.as_ref().expect("account open").ortho.clone().expect("the Ortho Cases grid shows with codes in Setup");
    assert!(rows.is_empty() && add_on);

    // Add Ortho Case: the window, the banding picked, the boxes typed as 24.3 links them.
    press(&mut h, "Add Ortho Case");
    {
        let m = main(&mut h);
        let err = m.account.as_ref().unwrap().error.clone();
        let w = m.account.as_mut().unwrap().ortho_win.as_mut().unwrap_or_else(|| panic!("the Ortho Case window: {err:?}"));
        assert!(w.edit.is_new && !w.edit.fields_on, "the boxes wait for a banding or Is Transfer");
        let band = m.session.db.select_one::<Procedure>(997980).unwrap().unwrap();
        assert_eq!(m.session.ortho_banding_choices(PAT).unwrap().len(), 1);
        assert_eq!(m.session.ortho_banding_pick(&mut w.edit, &band).unwrap(), None);
        let e = &mut w.edit;
        assert!(e.fields_on && e.banding_on);
        e.changed(OrthoBox::TotalFee, "1000");
        e.left(OrthoBox::TotalFee);
        e.changed(OrthoBox::Primary, "400");
        assert_eq!(e.patient_fee, "600.00", "one plan: the patient portion follows");
        e.changed(OrthoBox::BandingPercent, "20");
        assert_eq!(e.banding_amount, "200.00");
        e.changed(OrthoBox::DebondAmount, "100");
        assert_eq!(e.debond_percent, "10.00");
        e.changed(OrthoBox::AllVisitsPercent, "60");
        e.changed(OrthoBox::VisitCount, "3");
        assert_eq!(e.visit_amount, "200.00");
        e.banding_date = "12/20/2026".into();
        e.debond_date = "12/20/2028".into();
        e.set_length();
        assert_eq!(e.length, "731");
        assert_eq!(e.errors(), Some("Sum of Banding, Debond, and All Visits amounts must equal the Total Fee."));
        e.changed(OrthoBox::AllVisitsPercent, "70");
        e.changed(OrthoBox::VisitCount, "3");
        assert_eq!(e.visit_amount, "233.33");
        assert_eq!(e.errors(), None);
        assert_eq!(e.schedule_rows().len(), 5);
    }
    h.run_steps(2);
    press(&mut h, "Save");
    h.run_steps(2);
    let v = main(&mut h).account.as_ref().unwrap();
    assert!(v.ortho_win.is_none(), "saved and closed: {:?}", v.error);
    let (rows, add_on) = v.ortho.clone().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cells, ["X".to_string(), String::new(), "Banding Not Scheduled".into(), "Debond Incomplete".into()]);
    assert!(!add_on, "one active case at a time");
    let s = &mut main(&mut h).session;
    let case = s.db.select::<OrthoCase>("WHERE PatNum = ?", (PAT,)).unwrap().remove(0);
    assert_eq!((case.fee, case.fee_ins_primary, case.fee_pat, case.is_active), (1000.0, 400.0, 600.0, true));

    // The banding completed in Edit Procedure: the case's banding fee and date.
    let mut pv = s.proc_edit_open(997980, false).unwrap();
    let mut f = s.proc_edit_fields(&pv);
    pv.proc.proc_status = ProcStat::C;
    f.status = ProcStat::C;
    f.date = "12/22/2026".into();
    assert!(matches!(s.proc_edit_save(&mut pv, &mut f, &[], false).unwrap(), cd_core::proc_edit::ProcSave::Done));
    let band = s.db.select_one::<Procedure>(997980).unwrap().unwrap();
    assert_eq!((band.proc_status, band.proc_fee), (ProcStat::C, 200.0));
    let case = s.db.select_one::<OrthoCase>(case.ortho_case_num).unwrap().unwrap();
    assert_eq!(cd_core::format::short_date(case.banding_date), "12/22/2026");

    // A visit set complete from the Chart: linked, with the visit's fee; the case's figures follow.
    s.chart_set_status(PAT, &[997981], ProcStat::C, "12/23/2026", &[]).unwrap();
    let visit = s.db.select_one::<Procedure>(997981).unwrap().unwrap();
    assert_eq!((visit.proc_status, visit.proc_fee), (ProcStat::C, 233.33));
    let links = s.db.select::<OrthoProcLink>("WHERE OrthoCaseNum = ? ORDER BY OrthoProcLinkNum", (case.ortho_case_num,)).unwrap();
    assert_eq!(links.iter().map(|l| l.proc_link_type).collect::<Vec<_>>(), vec![OrthoProcType::Banding, OrthoProcType::Visit]);
    let e = s.ortho_case_open(PAT, Some(case.ortho_case_num)).unwrap();
    assert_eq!(e.completed[0], "433.33");
    assert_eq!(e.visits_complete, "1");
    assert!(!e.fields_on && e.can_close, "with procedures done the fees are locked and the case can be closed");

    // A linked completed procedure: the fee is locked and its status can't change.
    let mut pv = s.proc_edit_open(997981, false).unwrap();
    assert!(pv.ortho_linked);
    assert_eq!(s.proc_edit_anyway(&mut pv).err().map(|e| e.0).as_deref(), Some(cd_core::ortho_case::ORTHO_EDIT_ANYWAY));
    let mut f = s.proc_edit_fields(&pv);
    pv.proc.proc_status = ProcStat::TP;
    f.status = ProcStat::TP;
    let err = s.proc_edit_save(&mut pv, &mut f, &[], false).err().map(|e| e.0);
    assert_eq!(err.as_deref(), Some("The status of a completed procedure that is attached to an ortho case cannot be changed. Detach the procedure from the ortho case or delete the ortho case first."));
}
