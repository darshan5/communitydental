//! Edit Appointment's procedure tools on cdtest with fixtures of our own (patient 9762 with subscription and patient
//! plan 9762, appointment 99762, procedures 997766-997767, appointment type 9763, lab case 9762, quick-add definition
//! 99762): the quick-add list, Delete with its question, the appointment type's procedures after its question, Lab
//! (attaching the patient's lab case), the provider picker, and Save. Everything the test adds is removed afterwards,
//! also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9762;
const APT: i64 = 99762;
const TYPE: i64 = 9763;
const LAB: i64 = 9762;
const DEF: i64 = 99762;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-appt-edit-more");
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
fn form(h: &mut Ui) -> &mut super::appt_edit::ApptEditForm {
    main(h).appt_edit.as_mut().unwrap()
}
fn has(h: &Ui, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}
/// Clicks the control labelled `target` in the same row as, and to the right of, the label `row`.
fn click_in_row(h: &mut Ui, row: &str, target: &str) {
    h.run_steps(3);
    let r = h.get_all_by_label(row).map(|n| n.rect()).min_by(|a, b| a.min.x.total_cmp(&b.min.x)).unwrap_or_else(|| panic!("no {row}"));
    let node = h
        .query_all_by(|n| n.label().as_deref() == Some(target) || n.value().as_deref() == Some(target))
        .filter(|n| (n.rect().center().y - r.center().y).abs() < 9.0 && n.rect().min.x > r.min.x)
        .min_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x))
        .unwrap_or_else(|| panic!("no {target} beside {row}"));
    node.click();
    h.run_steps(4);
}

struct Guard {
    sig: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let g = Guard { sig };
        g.clean();
        for sql in [
            format!("INSERT INTO patient (PatNum,LName,FName,MiddleI,Preferred,Guarantor,PatStatus,PriProv,SecProv,BillingType,Birthdate,Gender,PlannedIsDone,SiteNum) VALUES ({PAT},'Zzaekit','Bea','','',{PAT},0,1,2,40,'1981-04-02',1,0,0)"),
            format!("INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,DateEffective,DateTerm,ReleaseInfo,AssignBen,SubscriberID,BenefitNotes,SubscNote) VALUES ({PAT},6,{PAT},'2020-01-01','0001-01-01',1,1,'ZZAEK','','')"),
            format!("INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,IsPending,Relationship,PatID,InsSubNum,OrthoAutoFeeBilledOverride,OrthoAutoNextClaimDate) VALUES ({PAT},{PAT},1,0,0,'',{PAT},-1,'0001-01-01')"),
            format!("INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,ProvHyg,AptDateTime,ClinicNum,IsHygiene,Note,ProcDescript,ProcsColored,PatternSecondary) VALUES ({APT},{PAT},1,'//XX//',19,1,1,2,'2027-03-11 09:00:00',0,0,'','','','//////')"),
            format!("INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateTP,BaseUnits,UnitQty,DateEntryC,AptNum) VALUES (997766,{PAT},'2027-01-05',40,1,1,25,'','','2027-01-05',0,1,'2027-01-05',{APT}),(997767,{PAT},'2027-01-05',60,1,2,30,'','','2027-01-05',0,1,'2027-01-05',0)"),
            format!("INSERT INTO appointmenttype (AppointmentTypeNum,AppointmentTypeName,AppointmentTypeColor,ItemOrder,IsHidden,Pattern,CodeStr,CodeStrRequired,RequiredProcCodesNeeded,BlockoutTypes) VALUES ({TYPE},'Zzaekit type',-16744448,92,0,'','T3541','',0,'')"),
            format!("INSERT INTO labcase (LabCaseNum,PatNum,LaboratoryNum,AptNum,PlannedAptNum,DateTimeDue,DateTimeCreated,DateTimeSent,ProvNum,Instructions,LabFee,InvoiceNum) VALUES ({LAB},{PAT},1,0,0,'2027-03-10 17:00:00','2027-02-01 10:15:00','2027-02-02 08:00:00',1,'Zzaekit crown',100,'')"),
            format!("INSERT INTO definition (DefNum,Category,ItemOrder,ItemName,ItemValue,ItemColor,IsHidden) VALUES ({DEF},3,91,'Zzaekit qa','T1546',0,0)"),
        ] {
            d.execute(&sql, ()).unwrap_or_else(|e| panic!("{sql}: {e:?}"));
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"),
            format!("DELETE FROM claimproc WHERE PatNum={PAT}"),
            format!("DELETE FROM procnote WHERE PatNum={PAT}"),
            format!("DELETE FROM procedurelog WHERE PatNum={PAT}"),
            format!("DELETE FROM labcase WHERE PatNum={PAT}"),
            format!("DELETE FROM histappointment WHERE PatNum={PAT}"),
            format!("DELETE FROM appointment WHERE PatNum={PAT}"),
            format!("DELETE FROM patplan WHERE PatPlanNum={PAT}"),
            format!("DELETE FROM inssub WHERE InsSubNum={PAT}"),
            format!("DELETE FROM patientnote WHERE PatNum={PAT}"),
            format!("DELETE FROM patient WHERE PatNum={PAT}"),
            format!("DELETE FROM appointmenttype WHERE AppointmentTypeNum={TYPE}"),
            format!("DELETE FROM definition WHERE DefNum={DEF}"),
            // This test's appointment signals.
            format!("DELETE FROM signalod WHERE SignalNum>{} AND FKey IN ({APT},{PAT})", self.sig),
        ] {
            let _ = d.execute(&sql, ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn appt_edit_procedure_tools() {
    let _g = Guard::new();
    let mut h = started();
    let w = super::appt_edit::ApptEditForm::open(&mut main(&mut h).session, APT).unwrap();
    main(&mut h).appt_edit = Some(Box::new(w));
    h.run_steps(3);

    // ---- Quick add: the definition's code charted treatment planned and chosen; the length from the procedures. ----
    h.get_by_label("Zzaekit qa").click();
    h.run_steps(4);
    let added: i64 = one(&mut h, &format!("SELECT ProcNum FROM procedurelog WHERE PatNum={PAT} AND CodeNum=26 AND ProcStatus=1")).parse().expect("quick add charted T1546");
    assert!(form(&mut h).changes.attached.contains(&added), "the added procedure is chosen");
    assert!(form(&mut h).changes.attached.contains(&997766));
    assert_eq!(form(&mut h).changes.pattern, "//XXXX//", "two procedures of /X/ at 10 minutes");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM claimproc WHERE ProcNum={added} AND Status=6")), "1", "with its estimate");

    // ---- Delete: the question, then the chosen procedure deleted with its log entry. ----
    form(&mut h).changes.attached = vec![added];
    // The procedures' Delete, beside Attach All (the appointment's own Delete is down the right).
    let row = h.get_by_role_and_label(Role::Button, "Attach All").rect();
    h.get_all_by_role_and_label(Role::Button, "Delete").find(|n| (n.rect().center().y - row.center().y).abs() < 4.0).unwrap().click();
    h.run_steps(4);
    assert!(has(&h, "Permanently delete all selected procedure(s)?"), "Delete asks first");
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT ProcStatus FROM procedurelog WHERE ProcNum={added}")), "6", "deleted");
    assert_eq!(one(&mut h, &format!("SELECT LogText FROM securitylog WHERE PatNum={PAT} ORDER BY SecurityLogNum DESC LIMIT 1")), "T1546 (TP), $20.00");
    assert!(form(&mut h).changes.attached.is_empty(), "the deleted procedure leaves the choice");
    form(&mut h).changes.attached = vec![997766];

    // ---- Appointment type: its question (a chosen procedure would be left off), then its procedure chosen. ----
    click_in_row(&mut h, "Appointment Type", "none");
    h.get_by_label("Zzaekit type").click();
    h.run_steps(4);
    assert!(has(&h, "Selecting this appointment type will dissociate the current procedures from this appointment and attach the procedures defined for this appointment type.  Do you want to continue?"));
    press(&mut h, "OK");
    assert_eq!(form(&mut h).changes.appt_type, TYPE);
    assert_eq!(form(&mut h).changes.attached, vec![997767], "the type's T3541 is chosen in place of the others");
    assert_eq!(form(&mut h).changes.color_override, -16744448, "the type's colour");

    // ---- Lab: no lab case yet, so the patient's unattached ones to pick from. ----
    h.get_all_by_role_and_label(Role::Button, "Lab").next().unwrap().click();
    h.run_steps(4);
    assert!(has(&h, "Zzaekit crown"), "the patient's lab case is listed");
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT AptNum FROM labcase WHERE LabCaseNum={LAB}")), APT.to_string(), "attached");
    let lab = form(&mut h).edit.lab.clone();
    assert!(lab.starts_with("Go Smiles Lab, Sent, Due: Wed 3/10/2027 5:00 PM"), "lab text: {lab}");

    // ---- Provider picker: DOC2 picked. ----
    click_in_row(&mut h, "Provider", "...");
    assert!(has(&h, "Providers"), "the provider picker");
    h.get_by_label("DOC2").click();
    h.run_steps(3);
    press(&mut h, "Save");
    assert_eq!(form(&mut h).changes.prov_num, 3);

    // ---- Save: the provider, type and chosen procedure written. ----
    press(&mut h, "Save");
    assert!(main(&mut h).appt_edit.is_none(), "saved and closed: {:?}", h.state().message);
    assert_eq!(one(&mut h, &format!("SELECT ProvNum,AppointmentTypeNum FROM appointment WHERE AptNum={APT}")), format!("3|{TYPE}"));
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(ProcNum ORDER BY ProcNum) FROM procedurelog WHERE AptNum={APT}")), "997767");
}
