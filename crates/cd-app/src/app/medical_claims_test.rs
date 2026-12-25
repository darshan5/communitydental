//! Medical insurance: a medical claim made from the Account's Insurance > Medical, with its UB04 boxes saved from the
//! claim window, and the Edit Procedure window's Medical tab (ShowFeatureMedicalInsurance on, put back after). A test
//! patient of our own (9847) with only a medical plan (carrier and plan 9847) and two completed procedures with medical
//! codes. Everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9847;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-medical-claims");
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
fn one(d: &mut Db, sql: &str) -> String {
    d.rows_text(sql).unwrap().first().map(|r| r.iter().map(|v| v.as_str()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

struct Guard {
    pref: String,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let pref = d.pref("ShowFeatureMedicalInsurance").unwrap().unwrap_or_default();
        let g = Guard { pref };
        g.clean();
        // Copies of an existing carrier, plan, patient, subscriber, patient plan, procedure and estimate, with our own keys.
        for sql in [
            "CREATE TEMPORARY TABLE mca AS SELECT * FROM carrier WHERE CarrierNum=8",
            "UPDATE mca SET CarrierNum=9847,CarrierName='Zztest Medical Kit',ElectID='MED47'",
            "INSERT INTO carrier SELECT * FROM mca",
            "CREATE TEMPORARY TABLE mip AS SELECT * FROM insplan WHERE PlanNum=12",
            "UPDATE mip SET PlanNum=9847,CarrierNum=9847,IsMedical=1,ClaimFormNum=5,GroupNum='GMED47'",
            "INSERT INTO insplan SELECT * FROM mip",
            "CREATE TEMPORARY TABLE mp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE mp SET PatNum=9847,Guarantor=9847,LName='Zzmedkit',FName='Mia',SuperFamily=0",
            "INSERT INTO patient SELECT * FROM mp",
            "CREATE TEMPORARY TABLE ms AS SELECT * FROM inssub WHERE InsSubNum=7",
            "UPDATE ms SET InsSubNum=9847,PlanNum=9847,Subscriber=9847,SubscriberID='ZZM9847'",
            "INSERT INTO inssub SELECT * FROM ms",
            "CREATE TEMPORARY TABLE mpp AS SELECT * FROM patplan WHERE PatPlanNum=20",
            "UPDATE mpp SET PatPlanNum=9847,PatNum=9847,Ordinal=1,Relationship=0,InsSubNum=9847",
            "INSERT INTO patplan SELECT * FROM mpp",
            "CREATE TEMPORARY TABLE mpr AS SELECT * FROM procedurelog WHERE ProcNum=21",
            "UPDATE mpr SET ProcNum=995970,PatNum=9847,CodeNum=25,ProcFee=100,ProcStatus=2,ProcDate='2026-12-01',ToothNum='',Surf='',AptNum=0,PlannedAptNum=0,ProvNum=1,ClinicNum=0,MedicalCode='T4538',DiagnosticCode='J01.90',DiagnosticCode2='',DiagnosticCode3='',DiagnosticCode4='',IcdVersion=10,IsPrincDiag=1,UnitQty=1,RevCode='0450'",
            "INSERT INTO procedurelog SELECT * FROM mpr",
            "UPDATE mpr SET ProcNum=995971,ProcFee=80,DiagnosticCode='R51.9',IsPrincDiag=0,RevCode='0300',UnitQty=2",
            "INSERT INTO procedurelog SELECT * FROM mpr",
            "CREATE TEMPORARY TABLE mc AS SELECT * FROM claimproc WHERE ClaimProcNum=16",
            "UPDATE mc SET ClaimProcNum=998980,ProcNum=995970,PatNum=9847,PlanNum=9847,InsSubNum=9847,Status=6,NoBillIns=0,ClaimNum=0,ProcDate='2026-12-01',DateCP='2026-12-01',ProvNum=1,ClinicNum=0,ClaimPaymentNum=0,InsPayAmt=0,WriteOff=0,AllowedOverride=-1",
            "INSERT INTO claimproc SELECT * FROM mc",
            "UPDATE mc SET ClaimProcNum=998981,ProcNum=995971",
            "INSERT INTO claimproc SELECT * FROM mc",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM claimcondcodelog WHERE ClaimNum IN (SELECT ClaimNum FROM claim WHERE PatNum=9847)",
            "DELETE FROM claimvalcodelog WHERE ClaimNum IN (SELECT ClaimNum FROM claim WHERE PatNum=9847)",
            "DELETE FROM claimtracking WHERE ClaimNum IN (SELECT ClaimNum FROM claim WHERE PatNum=9847)",
            "DELETE FROM claimsnapshot WHERE ProcNum IN (995970,995971)",
            "DELETE FROM insbluebook WHERE ProcNum IN (995970,995971)",
            "DELETE FROM claimproc WHERE PatNum=9847",
            "DELETE FROM claim WHERE PatNum=9847",
            "DELETE FROM procnote WHERE PatNum=9847",
            "DELETE FROM recall WHERE PatNum=9847",
            "DELETE FROM procedurelog WHERE PatNum=9847",
            "DELETE FROM patplan WHERE PatNum=9847",
            "DELETE FROM inssub WHERE InsSubNum=9847",
            "DELETE FROM insplan WHERE PlanNum=9847",
            "DELETE FROM carrier WHERE CarrierNum=9847",
            "DELETE FROM patientnote WHERE PatNum=9847",
            "DELETE FROM patient WHERE PatNum=9847",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9847",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='ShowFeatureMedicalInsurance'", (self.pref.clone(),));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn medical_claim_ub04_boxes_and_medical_tab() {
    // Changes a preference: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut d = Db::connect(&settings()).unwrap();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);

    // Insurance > Medical with nothing selected: both procedures (fees, medical codes, estimates) on a medical claim.
    main(&mut h).new_medical_claim(PAT, vec![]).unwrap();
    h.run_steps(6);
    assert!(main(&mut h).claim.is_some(), "the claim window opens {:?}", main(&mut h).info);
    assert!(h.query_by_label("Medical / UB04").is_some(), "the medical section");
    assert_eq!(one(&mut d, "SELECT ClaimType,MedType,PlanNum,ClaimStatus,ClaimFee FROM claim WHERE PatNum=9847"), "Other|1|9847|W|260");
    assert_eq!(one(&mut d, "SELECT GROUP_CONCAT(CodeSent ORDER BY LineNumber) FROM claimproc WHERE PatNum=9847 AND ClaimNum>0"), "T4538,T4538");
    {
        let m = &mut main(&mut h).claim.as_mut().unwrap().fields.med;
        assert_eq!(m.med_type, 1);
        m.uniform_bill_type = "0831".into();
        m.admission_type = "1".into();
        m.patient_status = "01".into();
        m.cond[0] = "AA".into();
        m.cond[1] = "B3".into();
        m.vals[0] = ("80".into(), "2".into());
        m.vals[1] = ("01".into(), "150.50".into());
    }
    main(&mut h).claim.as_mut().unwrap().fields.status = "W".into();
    press(&mut h, "Save");
    h.run_steps(4);
    if let Some(w) = main(&mut h).claim.as_ref() {
        panic!("not closed: error {:?} question {:?} confirm {:?}", w.error, w.question, w.confirm);
    }
    assert!(main(&mut h).claim_create.is_none(), "no secondary claim after a medical one");
    assert_eq!(one(&mut d, "SELECT COUNT(*) FROM claim WHERE PatNum=9847"), "1");
    assert_eq!(one(&mut d, "SELECT UniformBillType,AdmissionTypeCode,PatientStatusCode FROM claim WHERE PatNum=9847"), "0831|1|01");
    assert_eq!(one(&mut d, "SELECT Code0,Code1,Code2 FROM claimcondcodelog WHERE ClaimNum=(SELECT ClaimNum FROM claim WHERE PatNum=9847)"), "AA|B3|");
    assert_eq!(
        one(&mut d, "SELECT GROUP_CONCAT(CONCAT(ValCode,'=',ValAmount) ORDER BY ClaimValCodeLogNum) FROM claimvalcodelog WHERE ClaimNum=(SELECT ClaimNum FROM claim WHERE PatNum=9847)"),
        "80=2,01=150.5"
    );

    // The Medical tab: only with ShowFeatureMedicalInsurance; the diagnosis boxes are saved closed up, ICD-9 when unchecked.
    main(&mut h).edit_procedure(995971).unwrap();
    h.run_steps(6);
    assert!(main(&mut h).proc_edit.as_ref().expect("Edit Procedure").fields.med.is_none(), "no Medical tab with the preference off");
    main(&mut h).proc_edit = None;
    d.execute("UPDATE preference SET ValueString='1' WHERE PrefName='ShowFeatureMedicalInsurance'", ()).unwrap();
    main(&mut h).edit_procedure(995971).unwrap();
    h.run_steps(6);
    assert!(h.query_by_label("Medical").is_some(), "the Medical tab");
    {
        let m = main(&mut h).proc_edit.as_mut().unwrap().fields.med.as_mut().expect("the Medical tab's boxes");
        assert_eq!((m.medical_code.as_str(), m.icd10, m.diag[0].as_str(), m.unit_qty.as_str(), m.rev_code.as_str()), ("T4538", true, "R51.9", "2", "0300"));
        m.medical_code = "NOPE1".into();
    }
    press(&mut h, "Save");
    assert_eq!(main(&mut h).proc_edit.as_ref().expect("stays open").error.as_deref(), Some("Invalid medical code.  It must refer to an existing procedure code."));
    {
        let m = main(&mut h).proc_edit.as_mut().unwrap().fields.med.as_mut().unwrap();
        m.medical_code = "T4528".into();
        m.icd10 = false;
        m.diag = ["".into(), "521.00".into(), "".into(), "784.0".into()];
        m.code_mod[0] = "GT".into();
        m.unit_qty = "3".into();
    }
    press(&mut h, "Save");
    h.run_steps(4);
    assert!(main(&mut h).proc_edit.is_none(), "saved {:?}", main(&mut h).proc_edit.as_ref().and_then(|w| w.error.clone()));
    assert_eq!(
        one(&mut d, "SELECT MedicalCode,IcdVersion,DiagnosticCode,DiagnosticCode2,DiagnosticCode3,CodeMod1,UnitQty FROM procedurelog WHERE ProcNum=995971"),
        "T4528|9|521.00|784.0||GT|3"
    );
    drop(h);
    drop(g);
}
