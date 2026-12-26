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
    // Signs treatment plans, which the Preferences tests fingerprint: take turns with them (lock order: Preferences first).
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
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

/// The ortho chart's signatures on a test patient of our own (9967) with two display fields of our own (66 "Osg Wire"
/// and 67, the Signature field "Osg Sig") on the first tab: rows signed with today's key, with the old key that has the
/// patient's name, and with a signature that doesn't match show Signed, Signed and Invalid; today's row signed through
/// the box and saved; Clear Signature on a signed row; Change User clears the row for the new user.
mod ortho {
    use super::*;
    use cd_core::ortho_chart::sig::key_data;
    use cd_model::OrthoChart;
    use chrono::NaiveDate;

    const PAT: i64 = 9967;

    struct OGuard;
    impl OGuard {
        fn new() -> OGuard {
            let g = OGuard;
            g.clean();
            let mut d = Db::connect(&settings()).unwrap();
            let pts = "10,10;20,20;0,0";
            let at = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap().and_hms_opt(0, 0, 0).unwrap();
            let cell = |v: &str, dt: chrono::NaiveDateTime| OrthoChart { field_name: "Osg Wire".into(), field_value: v.into(), date_service: dt.date(), ..Default::default() };
            let a = cell("a", at(2026, 12, 10));
            let b = cell("b", at(2026, 12, 11));
            let sig_a = signatures::sign_key_string(&key_data(None, &[&a], at(2026, 12, 10)), pts);
            let sig_b = signatures::sign_key_string(&key_data(Some(("Kit", "Zzosgkit")), &[&b], at(2026, 12, 11)), pts);
            for sql in [
                format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES ({PAT},'Zzosgkit','Kit',{PAT},0,1,39,'2012-01-01')"),
                "INSERT INTO displayfield (DisplayFieldNum,InternalName,ItemOrder,Description,ColumnWidth,Category,ChartViewNum,PickList,DescriptionOverride) VALUES (66,'',30,'Osg Wire',80,8,0,'',''),(67,'Signature',31,'Osg Sig',90,8,0,'','')".into(),
                "INSERT INTO orthocharttablink (ItemOrder,OrthoChartTabNum,DisplayFieldNum,ColumnWidthOverride) VALUES (30,1,66,0),(31,1,67,0)".into(),
                format!("INSERT INTO orthochartrow (OrthoChartRowNum,PatNum,DateTimeService,UserNum,ProvNum,Signature) VALUES (98670,{PAT},'2026-12-10 00:00:00',1,1,'0:{sig_a}'),(98671,{PAT},'2026-12-11 00:00:00',1,1,'0:{sig_b}'),(98672,{PAT},'2026-12-12 00:00:00',1,1,'0:{sig_a}')"),
                format!("INSERT INTO orthochart (OrthoChartNum,PatNum,DateService,FieldName,FieldValue,UserNum,ProvNum,OrthoChartRowNum) VALUES (98670,{PAT},'2026-12-10','Osg Wire','a',0,0,98670),(98671,{PAT},'2026-12-11','Osg Wire','b',0,0,98671),(98672,{PAT},'2026-12-12','Osg Wire','c',0,0,98672)"),
            ] {
                d.execute(&sql, ()).unwrap();
            }
            g
        }
        fn clean(&self) {
            let Ok(mut d) = Db::connect(&settings()) else { return };
            for sql in [
                format!("DELETE FROM orthochart WHERE PatNum = {PAT}"),
                format!("DELETE FROM orthochartrow WHERE PatNum = {PAT}"),
                format!("DELETE FROM orthochartlog WHERE PatNum = {PAT}"),
                "DELETE FROM orthocharttablink WHERE DisplayFieldNum IN (66,67)".into(),
                "DELETE FROM displayfield WHERE Category = 8 AND DisplayFieldNum IN (66,67)".into(),
                format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = {PAT}"),
                format!("DELETE FROM patientnote WHERE PatNum = {PAT}"),
                format!("DELETE FROM patient WHERE PatNum = {PAT}"),
            ] {
                let _ = d.execute(&sql, ());
            }
        }
    }
    impl Drop for OGuard {
        fn drop(&mut self) {
            self.clean();
        }
    }

    fn sigs(h: &mut Ui) -> Vec<(String, Option<u32>)> {
        let wn = main(h).ortho_chart.win.as_ref().unwrap();
        let k = wn.v.cols.iter().position(|c| c.internal == "Signature").unwrap() + 1;
        wn.v.grid.rows.iter().map(|r| (r.cells[k].text.clone(), r.back_color)).collect()
    }
    fn row_sig(num: &str) -> String {
        let mut d = Db::connect(&settings()).unwrap();
        d.rows(&format!("SELECT Signature FROM orthochartrow WHERE PatNum = {PAT} AND {num}"), ()).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
    }

    #[test]
    fn ortho_chart_signatures() {
        // Ortho chart display fields are shared with the ortho chart and Display Fields tests: take turns with them.
        let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
        let _g = OGuard::new();
        let mut h = started();
        main(&mut h).select_patient_num(PAT).unwrap();
        main(&mut h).switch_module(Module::Chart).unwrap();
        h.run_steps(6);
        press(&mut h, "Ortho Chart");
        assert!(main(&mut h).ortho_chart.win.as_ref().expect("the ortho chart opened").w.show_sig_box);
        // Signed, signed with the old key (the patient's name), a signature that doesn't match, and today's blank row.
        let s = sigs(&mut h);
        assert_eq!(s, vec![("Signed".into(), Some(0xDCFFE1)), ("Signed".into(), Some(0xDCFFE1)), ("Invalid".into(), Some(0xFFDCDC)), ("".into(), None)]);
        assert!(h.query_by_label("Change User").is_some() && h.query_by_label("Clear Signature").is_some(), "the box and Change User show");

        // Today's row: a cell typed, the row picked, signed, Save.
        let today = chrono::Local::now().date_naive().and_hms_opt(0, 0, 0).unwrap();
        let pts = {
            let m = main(&mut h);
            let wn = m.ortho_chart.win.as_mut().unwrap();
            let v = wn.v.clone();
            let c = v.cols.iter().position(|c| c.field == "Osg Wire").unwrap() + 1;
            assert!(m.session.ortho_set_cell(&mut wn.w, &v, 3, c, "d").unwrap().is_none());
            wn.v = m.session.ortho_view(&mut wn.w).unwrap();
            super::super::ortho_chart::pick_row(&mut m.session, wn, 3).unwrap();
            assert!(wn.sig_enabled, "Admin may sign and holds the lock");
            wn.sig.sign_with(strokes());
            wn.sig.points()
        };
        press(&mut h, "Save");
        assert!(main(&mut h).ortho_chart.win.is_none(), "{:?}", main(&mut h).ortho_chart.notice);
        let d_cell = OrthoChart { field_name: "Osg Wire".into(), field_value: "d".into(), date_service: today.date(), ..Default::default() };
        let want = format!("0:{}", signatures::sign_key_string(&key_data(None, &[&d_cell], today), &pts));
        assert_eq!(row_sig(&format!("DateTimeService = '{}'", today.format("%Y-%m-%d %H:%M:%S"))), want);

        // Opened again: today's row is Signed. Clear Signature on the first row, Save: its signature goes.
        press(&mut h, "Ortho Chart");
        assert_eq!(sigs(&mut h)[3].0, "Signed");
        {
            let m = main(&mut h);
            let wn = m.ortho_chart.win.as_mut().unwrap();
            super::super::ortho_chart::pick_row(&mut m.session, wn, 0).unwrap();
            assert!(wn.sig_enabled);
        }
        press(&mut h, "Clear Signature");
        assert_eq!(sigs(&mut h)[0].0, "", "the cleared row shows unsigned");
        // Change User (the same user) on the second row: its signature is cleared for the new user to sign.
        {
            let m = main(&mut h);
            let wn = m.ortho_chart.win.as_mut().unwrap();
            let v = wn.v.clone();
            m.session.ortho_change_user(&mut wn.w, &v, Some(1), "Admin", "").unwrap();
            assert!(wn.w.changed_user);
            assert_eq!(m.session.ortho_change_user(&mut wn.w, &v, None, "Admin", "").unwrap_err().0, "Please select a ortho chart first.");
        }
        press(&mut h, "Save");
        assert_eq!(row_sig("OrthoChartRowNum = 98670"), "");
        assert_eq!(row_sig("OrthoChartRowNum = 98671"), "");
        assert!(row_sig("OrthoChartRowNum = 98672").starts_with("0:"), "the invalid row keeps what it had");
    }
}

/// Payment plan Sign & Print on test patients of our own (9970, guarantor 9971) with PayPlansUseSheets turned on for
/// the test: a patient plan signed on its sheet and saved (the plan's signature, the archive PDF, the log entry),
/// opened again and its signature cleared and printed (the print hook), then the window's Save logging "signature
/// invalidated"; and a dynamic plan signed. The preference is put back as it was; everything added is removed.
mod pay_plan {
    use super::*;
    use crate::app::printing::{HOOK, TEST_TURN};

    const PAT: i64 = 9970;
    const GUAR: i64 = 9971;

    struct PGuard {
        pref: String,
        max_log: i64,
        plan: i64,
        dyn_plan: i64,
    }
    impl PGuard {
        fn new() -> PGuard {
            let mut d = Db::connect(&settings()).unwrap();
            let pref = d.rows("SELECT ValueString FROM preference WHERE PrefName = 'PayPlansUseSheets'", ()).unwrap()[0][0].as_str().to_string();
            let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
            let mut g = PGuard { pref, max_log, plan: 0, dyn_plan: 0 };
            g.clean();
            for sql in [
                format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES ({PAT},'Zzppkit','Kit',{GUAR},0,1,39,'1990-01-01'),({GUAR},'Zzppkit','Gail',{GUAR},0,1,39,'1965-01-01')"),
                format!("INSERT INTO payplan (PatNum,Guarantor,PayPlanDate,APR,Note,PaySchedule,NumberOfPayments,PayAmt,Signature,IsDynamic,ChargeFrequency,DatePayPlanStart,DateInterestStart) VALUES ({PAT},{GUAR},'2026-11-01',0,'',0,2,50,'',0,3,'2026-11-01','0001-01-01')"),
            ] {
                d.execute(&sql, ()).unwrap();
            }
            g.plan = d.rows("SELECT LAST_INSERT_ID()", ()).unwrap()[0][0].as_i64();
            d.execute(
                &format!("INSERT INTO payplancharge (PayPlanNum,Guarantor,PatNum,ChargeDate,Principal,Interest,Note,ProvNum,ChargeType) VALUES ({0},{GUAR},{PAT},'2026-11-01',50,0,'',1,0),({0},{GUAR},{PAT},'2026-12-01',50,0,'',1,0)", g.plan),
                (),
            )
            .unwrap();
            d.execute(&format!("INSERT INTO adjustment (AdjDate,AdjAmt,PatNum,ProvNum,ProcDate,DateEntry) VALUES ('2026-11-15',90,{PAT},1,'2026-11-15','2026-11-15')"), ()).unwrap();
            let adj = d.rows("SELECT LAST_INSERT_ID()", ()).unwrap()[0][0].as_i64();
            d.execute(&format!("INSERT INTO payplan (PatNum,Guarantor,PayPlanDate,APR,Note,PayAmt,Signature,IsDynamic,ChargeFrequency,DatePayPlanStart,DateInterestStart,DynamicPayPlanTPOption) VALUES ({PAT},{PAT},'2026-12-20',0,'',30,'',1,3,'2027-01-05','0001-01-01',2)"), ()).unwrap();
            g.dyn_plan = d.rows("SELECT LAST_INSERT_ID()", ()).unwrap()[0][0].as_i64();
            d.execute(&format!("INSERT INTO payplanlink (PayPlanNum,LinkType,FKey,AmountOverride,SecDateTEntry) VALUES ({},1,{adj},0,'2026-12-20 09:00:00')", g.dyn_plan), ()).unwrap();
            d.execute("UPDATE preference SET ValueString = '1' WHERE PrefName = 'PayPlansUseSheets'", ()).unwrap();
            g
        }
        fn clean(&self) {
            let Ok(mut d) = Db::connect(&settings()) else { return };
            let pats = format!("{PAT},{GUAR}");
            for sql in [
                format!("DELETE FROM payplanlink WHERE PayPlanNum IN (SELECT PayPlanNum FROM payplan WHERE PatNum IN ({pats}))"),
                format!("DELETE FROM payplancharge WHERE PayPlanNum IN (SELECT PayPlanNum FROM payplan WHERE PatNum IN ({pats}))"),
                format!("DELETE FROM payplan WHERE PatNum IN ({pats})"),
                format!("DELETE FROM adjustment WHERE PatNum IN ({pats})"),
                format!("DELETE FROM document WHERE PatNum IN ({pats})"),
                format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN ({pats})"),
                format!("DELETE FROM patient WHERE PatNum IN ({pats})"),
            ] {
                let _ = d.execute(&sql, ());
            }
            if !self.pref.is_empty() {
                let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'PayPlansUseSheets'", (self.pref.clone(),));
            }
        }
    }
    impl Drop for PGuard {
        fn drop(&mut self) {
            self.clean();
            *HOOK.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    fn one(sql: &str) -> String {
        let mut d = Db::connect(&settings()).unwrap();
        d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
    }

    /// The sheet's signature box: draws the test's strokes in it (or clears it).
    fn sign_sheet(h: &mut Ui, strokes: Vec<Vec<(f32, f32)>>) -> String {
        let m = main(h);
        let w = m.sheets_fill.fill.as_mut().expect("the plan's sheet is open");
        assert!(w.f.pay_plan.is_some());
        let field = w.f.sigs[0].field;
        let points = cd_core::sheets_fill::sig::points_text(&strokes);
        w.f.sign(field, strokes);
        points
    }

    #[test]
    fn pay_plan_sign_and_print() {
        let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        *HOOK.lock().unwrap() = Some(vec![]);
        let g = PGuard::new();
        let mut h = started();
        main(&mut h).select_patient_num(PAT).unwrap();
        main(&mut h).edit_pay_plan(g.plan).unwrap();
        h.run_steps(4);
        assert!(main(&mut h).pay_plan.as_ref().unwrap().use_sig, "the sheet has a signature box");
        press(&mut h, "Sign & Print");
        let points = sign_sheet(&mut h, strokes());
        press(&mut h, "Save");
        h.run_steps(6);
        let key = {
            let m = main(&mut h);
            assert!(m.sheets_fill.fill.is_none(), "{:?}", m.sheets_fill.notice);
            let w = m.pay_plan.as_ref().unwrap();
            assert!(w.sig_visible && !w.view.sig_box.invalid && !w.view.sig_box.blank(), "the window shows the signature");
            let p = w.view.plan.clone();
            m.session.pay_plan_sig_key(&p).unwrap()
        };
        assert_eq!(one(&format!("SELECT Signature FROM payplan WHERE PayPlanNum = {}", g.plan)), signatures::sign_default(&key, &points));
        assert!(one(&format!("SELECT Description FROM document WHERE PatNum = {PAT} ORDER BY DocNum DESC LIMIT 1")).starts_with("PPArchive"), "the archive PDF");
        assert_eq!(one(&format!("SELECT COUNT(*) FROM securitylog WHERE PatNum = {PAT} AND SecurityLogNum > {} AND LogText LIKE 'Payment Plan from %'", g.max_log)), "1");
        assert!(h.query_by_label("View & Print").is_some());
        // Closed and opened again (signed when it opens): View & Print, Unlock, the signature cleared and printed.
        main(&mut h).pay_plan = None;
        main(&mut h).edit_pay_plan(g.plan).unwrap();
        h.run_steps(4);
        assert!(main(&mut h).pay_plan.as_ref().unwrap().view.sig_old_valid);
        press(&mut h, "View & Print");
        assert!(main(&mut h).sheets_fill.fill.as_ref().unwrap().f.locked, "a signed plan's sheet opens locked");
        assert!(!main(&mut h).sheets_fill.fill.as_ref().unwrap().f.sigs[0].strokes.is_empty(), "with the signature drawn");
        press(&mut h, "Unlock");
        sign_sheet(&mut h, vec![]);
        press(&mut h, "Print");
        h.run_steps(6);
        let jobs = HOOK.lock().unwrap().clone().unwrap();
        assert_eq!(jobs.len(), 1, "one print job");
        assert_eq!(one(&format!("SELECT Signature FROM payplan WHERE PayPlanNum = {}", g.plan)), "");
        {
            let w = main(&mut h).pay_plan.as_ref().unwrap();
            assert!(!w.sig_visible && w.view.sig_box.changed, "the box was cleared");
        }
        press(&mut h, "Save");
        // "Total Tx Amt and Total Amount do not match, continue?"
        if main(&mut h).pay_plan.as_ref().is_some_and(|w| w.question.is_some()) {
            press(&mut h, "OK");
        }
        assert!(main(&mut h).pay_plan.is_none(), "{:?}", main(&mut h).pay_plan.as_ref().and_then(|w| w.error.clone()));
        assert_eq!(
            one(&format!("SELECT COUNT(*) FROM securitylog WHERE PatNum = {PAT} AND SecurityLogNum > {} AND LogText = 'Patient Payment Plan signature invalidated.'", g.max_log)),
            "1"
        );

        // The dynamic plan: Sign & Print saves the plan first, then its sheet is signed.
        main(&mut h).edit_pay_plan(g.dyn_plan).unwrap();
        h.run_steps(4);
        press(&mut h, "Sign & Print");
        if let Some(e) = main(&mut h).dyn_plan.as_ref().and_then(|w| w.error.clone()) {
            panic!("{e}");
        }
        let points = sign_sheet(&mut h, strokes());
        press(&mut h, "Save");
        h.run_steps(6);
        let key = {
            let m = main(&mut h);
            let p = m.dyn_plan.as_ref().unwrap().view.plan.clone();
            assert!(m.dyn_plan.as_ref().unwrap().sig_visible);
            m.session.pay_plan_sig_key(&p).unwrap()
        };
        assert_eq!(one(&format!("SELECT Signature FROM payplan WHERE PayPlanNum = {}", g.dyn_plan)), signatures::sign_default(&key, &points));
    }
}
