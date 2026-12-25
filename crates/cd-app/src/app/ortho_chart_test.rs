//! The ortho chart on cdtest for a test patient of our own (9770) with two display fields of our own (60 and 61, in
//! free keys below the table's highest, named "Okt" so other tests' clean-ups leave them alone) on the first tab: the
//! chart toolbar button, a cell typed and saved, an existing cell changed (with 24.3's log entry), a row deleted after
//! its question, Cancel with unsaved changes, and a new field added in the setup window. Everything the test adds is
//! removed afterwards, also when it fails part way.
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9770;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-ortho");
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
    h.run_steps(2);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, (PAT,)).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

/// Removes everything the test adds (by the patient, the display field keys and names, and the signals it wrote).
struct Guard {
    max_sig: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let max_sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let g = Guard { max_sig };
        g.clean();
        d.execute("INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType) VALUES (?,'Zzorthokit','Kit','2012-02-03',0,?,1,40)", (PAT, PAT)).unwrap();
        d.execute(
            "INSERT INTO displayfield (DisplayFieldNum,InternalName,ItemOrder,Description,ColumnWidth,Category,ChartViewNum,PickList,DescriptionOverride) VALUES (60,'',0,'Okt Wire',80,8,0,'',''),(61,'',1,'Okt Elastics',90,8,0,'A\r\nB','')",
            (),
        )
        .unwrap();
        d.execute("INSERT INTO orthocharttablink (ItemOrder,OrthoChartTabNum,DisplayFieldNum,ColumnWidthOverride) VALUES (0,1,60,0),(1,1,61,0)", ()).unwrap();
        d.execute("INSERT INTO orthochartrow (PatNum,DateTimeService,UserNum,ProvNum,Signature) VALUES (?,'2026-11-02 00:00:00',1,1,'')", (PAT,)).unwrap();
        d.execute("INSERT INTO orthochart (PatNum,DateService,FieldName,FieldValue,UserNum,ProvNum,OrthoChartRowNum) SELECT ?,'0001-01-01','Okt Wire','0.014',0,0,MAX(OrthoChartRowNum) FROM orthochartrow WHERE PatNum = ?", (PAT, PAT)).unwrap();
        g
    }
    fn clean(&self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        let _ = d.execute("DELETE FROM orthochart WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM orthochartrow WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM orthocharttablink WHERE DisplayFieldNum IN (SELECT DisplayFieldNum FROM displayfield WHERE Category = 8 AND (DisplayFieldNum IN (60,61) OR Description LIKE 'Okt%'))", ());
        let _ = d.execute("DELETE FROM displayfield WHERE Category = 8 AND (DisplayFieldNum IN (60,61) OR Description LIKE 'Okt%')", ());
        let _ = d.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM signalod WHERE SignalNum > ? AND IType IN (36, 69)", (self.max_sig,));
        let _ = d.execute("DELETE FROM patientnote WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM patient WHERE PatNum = ?", (PAT,));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn ortho_chart_edit_delete_cancel_and_setup() {
    // The setup part sends DisplayFields signals, which the Display Fields tests count: take turns with them.
    let _turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).switch_module(Module::Chart).unwrap();
    h.run_steps(6);
    // The toolbar button is named after the first tab.
    press(&mut h, "Ortho Chart");
    {
        let wn = main(&mut h).ortho_chart.win.as_ref().expect("the ortho chart opened");
        assert!(wn.w.locked_by_me && !wn.w.read_only);
        let heads: Vec<&str> = wn.v.grid.columns.iter().map(|c| c.heading.as_str()).collect();
        assert_eq!(&heads[..3], &["Date", "Okt Wire", "Okt Elastics"]);
        let wire = wn.v.cols.iter().position(|c| c.field == "Okt Wire").unwrap() + 1;
        assert_eq!(wn.v.grid.rows[0].cells[wire].text, "0.014");
        assert_eq!(wn.v.grid.rows.len(), 2, "the saved row and today's new row");
    }
    // Load locked the chart and added today's row.
    assert_eq!(one("SELECT UserNumOrthoLocked FROM patientnote WHERE PatNum = ?"), "1");
    assert_eq!(one("SELECT COUNT(*) FROM orthochartrow WHERE PatNum = ?"), "2");
    assert!(h.query_by_label("Okt Elastics").is_some() && h.query_by_label("11/2/2026").is_some(), "the grid is drawn");

    // Today's Wire cell typed, the Elastics pick list chosen, Save.
    {
        let m = main(&mut h);
        let wn = m.ortho_chart.win.as_mut().unwrap();
        let v = wn.v.clone();
        assert!(m.session.ortho_set_cell(&mut wn.w, &v, 1, 1, "0.016 NiTi").unwrap().is_none());
        let v = m.session.ortho_view(&mut wn.w).unwrap();
        assert!(m.session.ortho_pick_cell(&mut wn.w, &v, 1, 2, "B").unwrap().is_none());
        wn.v = m.session.ortho_view(&mut wn.w).unwrap();
        assert!(wn.w.has_changed);
    }
    press(&mut h, "Save");
    assert!(main(&mut h).ortho_chart.win.is_none(), "{:?}", main(&mut h).ortho_chart.notice);
    assert_eq!(one("SELECT GROUP_CONCAT(CONCAT(FieldName,'=',FieldValue) ORDER BY OrthoChartNum) FROM orthochart WHERE PatNum = ?"), "Okt Wire=0.014,Okt Wire=0.016 NiTi,Okt Elastics=B");
    assert_eq!(one("SELECT UserNumOrthoLocked FROM patientnote WHERE PatNum = ?"), "0");

    // An existing cell changed: Save logs it as 24.3 does. Then a row deleted after its question.
    press(&mut h, "Ortho Chart");
    {
        let m = main(&mut h);
        let wn = m.ortho_chart.win.as_mut().unwrap();
        let v = wn.v.clone();
        m.session.ortho_set_cell(&mut wn.w, &v, 0, 1, "0.018").unwrap();
        wn.v = m.session.ortho_view(&mut wn.w).unwrap();
        wn.sel = Some(1);
    }
    press(&mut h, "Delete");
    assert_eq!(main(&mut h).ortho_chart.ask, Some(super::ortho_chart::Ask::DeleteRow(1)));
    press(&mut h, "OK");
    assert_eq!(main(&mut h).ortho_chart.win.as_ref().unwrap().v.grid.rows.len(), 1);
    press(&mut h, "Save");
    assert_eq!(one("SELECT GROUP_CONCAT(CONCAT(FieldName,'=',FieldValue) ORDER BY OrthoChartNum) FROM orthochart WHERE PatNum = ?"), "Okt Wire=0.018");
    assert_eq!(one("SELECT COUNT(*) FROM orthochartrow WHERE PatNum = ?"), "1");
    let log = one("SELECT LogText FROM securitylog WHERE PatNum = ? AND PermType = 79");
    assert!(log.starts_with("Ortho chart field edited. Field name: Okt Wire\r\nOld value: \"0.014\"  New value: \"0.018\" OrthoChartRowNum: "), "{log}");
    assert!(log.ends_with(" 20261102"), "{log}");

    // Cancel with a change: 24.3's question, then nothing saved and today's empty row gone.
    press(&mut h, "Ortho Chart");
    assert_eq!(one("SELECT COUNT(*) FROM orthochartrow WHERE PatNum = ?"), "2");
    {
        let m = main(&mut h);
        let wn = m.ortho_chart.win.as_mut().unwrap();
        let v = wn.v.clone();
        m.session.ortho_set_cell(&mut wn.w, &v, 0, 1, "lost").unwrap();
        wn.v = m.session.ortho_view(&mut wn.w).unwrap();
    }
    press(&mut h, "Cancel");
    assert_eq!(main(&mut h).ortho_chart.ask, Some(super::ortho_chart::Ask::Unsaved));
    press(&mut h, "OK");
    assert!(main(&mut h).ortho_chart.win.is_none());
    assert_eq!(one("SELECT GROUP_CONCAT(FieldValue) FROM orthochart WHERE PatNum = ?"), "0.018");
    assert_eq!(one("SELECT COUNT(*) FROM orthochartrow WHERE PatNum = ?"), "1");
    assert_eq!(one("SELECT UserNumOrthoLocked FROM patientnote WHERE PatNum = ?"), "0");

    // The setup window from the chart's Setup menu: a new field, Save (the field, its tab link and two signals).
    press(&mut h, "Ortho Chart");
    press(&mut h, "Setup");
    assert!(main(&mut h).ortho_chart.setup.is_some(), "{:?}", main(&mut h).ortho_chart.notice);
    {
        let sw = main(&mut h).ortho_chart.setup.as_mut().unwrap();
        assert!(sw.grid.rows.iter().any(|r| r.cells[0].text == "Okt Elastics" && r.cells[1].text == "PickList"));
        sw.custom = "Okt New".into();
    }
    press(&mut h, "<");
    assert!(main(&mut h).ortho_chart.setup.as_ref().unwrap().grid.rows.iter().any(|r| r.cells[0].text == "Okt New"));
    press(&mut h, "Save");
    assert!(main(&mut h).ortho_chart.setup.is_none(), "{:?}", main(&mut h).ortho_chart.notice);
    assert_eq!(one("SELECT COUNT(*) FROM displayfield d JOIN orthocharttablink l USING(DisplayFieldNum) WHERE d.Category = 8 AND d.Description = 'Okt New' AND l.OrthoChartTabNum = 1 AND ? > 0"), "1");
    assert!(main(&mut h).ortho_chart.win.as_ref().unwrap().v.grid.columns.iter().any(|c| c.heading == "Okt New"), "the chart shows the new column");
    press(&mut h, "Cancel");
    assert!(main(&mut h).ortho_chart.win.is_none());
}
