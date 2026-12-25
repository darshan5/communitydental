//! The signature boxes on a test patient of our own (9961): Edit Procedure showing a stored signature (valid, then
//! invalid when what it signed differs), Clear Signature and signing a changed note; a signed group note; and Sign TP
//! on a saved plan. Each saved signature is checked to show valid when opened again. Everything the test adds is
//! removed afterwards, also when it fails part way.
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_core::signatures;
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9961;
const STROKES: [[(f32, f32); 3]; 2] = [[(12.0, 40.0), (13.5, 42.0), (20.0, 44.5)], [(30.0, 10.0), (31.5, 12.0), (40.0, 20.0)]];

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-signatures");
    app.connect(settings());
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
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn strokes() -> Vec<Vec<(f32, f32)>> {
    STROKES.iter().map(|s| s.to_vec()).collect()
}
fn newest(d: &mut Db, proc_num: i64) -> (String, i64, String) {
    let r = d.rows("SELECT Note, UserNum, Signature FROM procnote WHERE ProcNum = ? ORDER BY EntryDateTime DESC, ProcNoteNum DESC LIMIT 1", (proc_num,)).unwrap();
    (r[0][0].as_str().to_string(), r[0][1].as_i64(), r[0][2].as_str().to_string())
}

struct Guard;
impl Guard {
    fn new() -> Guard {
        let g = Guard;
        g.clean();
        let mut d = Db::connect(&settings()).unwrap();
        let points = "10,10;20,20;0,0";
        let good = signatures::sign_default(&signatures::proc_note_key("Signed note.", 1), points);
        let other = signatures::sign_default(&signatures::proc_note_key("Something else.", 1), points);
        for sql in [
            format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES ({PAT},'Zzsigkit','Kit',{PAT},0,1,39,'1980-01-01')"),
            format!(
                "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty) VALUES \
                 (999970,{PAT},'2026-12-01',100,2,1,1,'3','O','2026-12-01',0,1),(999971,{PAT},'2026-12-01',200,2,1,2,'14','MO','2026-12-01',0,1),\
                 (999972,{PAT},'2026-12-01',300,2,1,3,'19','MOD','2026-12-01',0,1),(999973,{PAT},'2026-12-01',300,2,1,3,'30','MOD','2026-12-01',0,1)"
            ),
            format!("INSERT INTO procnote (PatNum,ProcNum,EntryDateTime,UserNum,Note,SigIsTopaz,Signature) VALUES ({PAT},999970,'2026-12-01 09:00:00',1,'Signed note.',0,'{good}')"),
            format!("INSERT INTO procnote (PatNum,ProcNum,EntryDateTime,UserNum,Note,SigIsTopaz,Signature) VALUES ({PAT},999973,'2026-12-01 09:00:00',1,'Signed note.',0,'{other}')"),
            format!("INSERT INTO treatplan (PatNum,DateTP,Heading,Note,TPStatus,Signature,SignaturePractice,SignatureText,SignaturePracticeText) VALUES ({PAT},'2026-11-30','Kit plan','Plan note',0,'','','','')"),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        let tp = d.rows(&format!("SELECT TreatPlanNum FROM treatplan WHERE PatNum = {PAT}"), ()).unwrap()[0][0].as_i64();
        d.execute(&format!("INSERT INTO proctp (TreatPlanNum,PatNum,ItemOrder,Descript,PatAmt,ToothNumTP,Surf,ProcCode,Prognosis,Dx,ProcAbbr) VALUES ({tp},{PAT},0,'Amalgam-1 Surf',45.5,'','','','','',''),({tp},{PAT},1,'Amalgam-2 Surf',120,'','','','','','')"), ()).unwrap();
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        let groups: Vec<i64> = d.rows("SELECT DISTINCT GroupNum FROM procgroupitem WHERE ProcNum IN (999970,999971,999972,999973)", ()).unwrap().iter().map(|r| r[0].as_i64()).collect();
        for g in groups {
            let _ = d.execute("DELETE FROM procgroupitem WHERE GroupNum = ?", (g,));
        }
        for sql in [
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = {PAT}"),
            format!("DELETE FROM procnote WHERE PatNum = {PAT}"),
            format!("DELETE FROM proctp WHERE PatNum = {PAT}"),
            format!("DELETE FROM treatplan WHERE PatNum = {PAT}"),
            format!("DELETE FROM procedurelog WHERE PatNum = {PAT}"),
            format!("DELETE FROM patientnote WHERE PatNum = {PAT}"),
            format!("DELETE FROM patient WHERE PatNum = {PAT}"),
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
fn signature_boxes() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);
    let mut d = Db::connect(&settings()).unwrap();

    // A signature made for another note shows "Invalid Signature".
    main(&mut h).edit_procedure(999973).unwrap();
    h.run_steps(6);
    assert!(main(&mut h).proc_edit.as_ref().unwrap().sig.invalid);
    assert!(h.query_by_label("Invalid Signature").is_some(), "the invalid label");
    press(&mut h, "Cancel");
    main(&mut h).proc_edit = None;
    h.run_steps(3);

    // A valid stored signature shows read only; Clear Signature, sign and change the note, Save.
    main(&mut h).edit_procedure(999970).unwrap();
    h.run_steps(6);
    {
        let w = main(&mut h).proc_edit.as_ref().unwrap();
        assert!(!w.sig.invalid && !w.sig.is_blank() && !w.sig.changed, "the stored signature shows");
    }
    assert!(h.query_by_label("Invalid Signature").is_none());
    press(&mut h, "Clear Signature");
    {
        let w = main(&mut h).proc_edit.as_mut().unwrap();
        assert!(w.sig.changed && w.sig.is_blank(), "cleared");
        w.sig.sign_with(strokes());
        w.fields.note = "Signed note.\r\nChanged and signed again.".into();
    }
    press(&mut h, "Save");
    assert!(main(&mut h).proc_edit.is_none(), "saved and closed: {:?}", main(&mut h).proc_edit.as_ref().map(|w| &w.error));
    let (note, user, sig) = newest(&mut d, 999970);
    assert_eq!(note, "Signed note.\r\nChanged and signed again.");
    let pts = cd_core::sheets_fill::sig::points_text(&strokes());
    assert_eq!(sig, signatures::sign_default(&signatures::proc_note_key(&note, user), &pts), "24.3's stored string");
    let v = main(&mut h).session.proc_edit_open(999970, false).unwrap();
    assert!(!v.sig_shown.invalid && v.sig_shown.points == pts, "valid when opened again");

    // A group note, signed.
    let g = main(&mut h).session.group_note_create(PAT, &[999971, 999972]).unwrap();
    let group_num = g.group.proc_num;
    main(&mut h).open_group_note(g);
    h.run_steps(6);
    main(&mut h).group_note.as_mut().unwrap().note = "Group note text.".into();
    main(&mut h).group_note.as_mut().unwrap().sig.sign_with(strokes());
    press(&mut h, "Save");
    assert!(main(&mut h).group_note.is_none(), "group note saved: {:?}", main(&mut h).group_note.as_ref().map(|w| &w.error));
    let (gnote, _, gsig) = newest(&mut d, group_num);
    assert_eq!(gnote, "Group note text.");
    assert!(!gsig.is_empty());
    let g2 = main(&mut h).session.group_note_open(group_num).unwrap();
    assert!(!g2.sig_shown.invalid && g2.sig_shown.points == pts, "group signature valid when opened again");

    // Sign TP on the saved plan.
    main(&mut h).module = Module::TreatPlan;
    h.run_steps(8);
    let tp = d.rows(&format!("SELECT TreatPlanNum FROM treatplan WHERE PatNum = {PAT}"), ()).unwrap()[0][0].as_i64();
    {
        let v = main(&mut h).treat_plan.as_mut().expect("Treatment Plan module");
        v.selected_plan = v.module.plans.iter().position(|p| p.treat_plan_num == tp).expect("the saved plan is listed");
    }
    h.run_steps(4);
    press(&mut h, "Sign TP");
    {
        let w = main(&mut h).treat_plan.as_mut().unwrap().sign.as_mut().expect("Sign TP window");
        assert!(w.sig.is_blank() && w.view.can_sign);
        w.sig.sign_with(strokes());
    }
    press(&mut h, "Save");
    assert!(main(&mut h).treat_plan.as_ref().unwrap().sign.is_none(), "signed and closed");
    let r = d.rows(&format!("SELECT Signature, DateTSigned FROM treatplan WHERE TreatPlanNum = {tp}"), ()).unwrap();
    let key = signatures::tp_key("Plan note", chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(), "", "", &[("Amalgam-1 Surf".into(), 45.5), ("Amalgam-2 Surf".into(), 120.0)]);
    assert_eq!(r[0][0].as_str(), signatures::sign_key_string(&key, &pts), "24.3's stored string");
    assert!(r[0][1].as_date_time().date().year() > 2000, "DateTSigned set");
    let logs = d.rows(&format!("SELECT COUNT(*) FROM securitylog WHERE PatNum = {PAT} AND LogText = 'Sign TP'"), ()).unwrap()[0][0].as_i64();
    assert_eq!(logs, 1, "the Sign TP entry");
}

use chrono::Datelike;
