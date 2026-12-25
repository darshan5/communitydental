//! Kittest for procedure grids on patient sheets: a patient form with a ProcsWithFee grid added from the Forms window
//! (FormSheetProcSelect picks the procedures), the grid's rows on screen and in the PDF, the saved ListProcNums
//! parameter, and the grid window's sizing in the sheet editor. Declared as a child module of
//! crates/cd-app/src/app/sheets_fill.rs. Runs on cdtest with its own patient 9883 (a copy of patient 21), its own
//! procedures 998883-998885 and its own sheet definition 9881, and removes them all, also when it fails.
use super::super::{App, Screen};
use super::*;
use cd_core::setup_sheets::edit;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9883;
const DEF: i64 = 9881;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard;

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d);
        for sql in [
            format!("CREATE TEMPORARY TABLE t{PAT} AS SELECT * FROM patient WHERE PatNum=21"),
            format!("UPDATE t{PAT} SET PatNum={PAT}, Guarantor={PAT}, LName='Zzgridkit', FName='Gil', Preferred='', SuperFamily=0"),
            format!("INSERT INTO patient SELECT * FROM t{PAT}"),
            format!("CREATE TEMPORARY TABLE q{PAT} AS SELECT * FROM procedurelog WHERE ProcNum=(SELECT MIN(ProcNum) FROM procedurelog)"),
            format!("UPDATE q{PAT} SET ProcNum=998883,PatNum={PAT},CodeNum=1,ToothNum='3',Surf='O',ProcFee=105.5,ProcStatus=1,ProcDate='2026-11-01',AptNum=0,PlannedAptNum=0,ClinicNum=0"),
            format!("INSERT INTO procedurelog SELECT * FROM q{PAT}"),
            format!("UPDATE q{PAT} SET ProcNum=998884,CodeNum=28,ToothNum='',Surf='',ProcFee=64,ProcStatus=2,ProcDate='2026-10-01'"),
            format!("INSERT INTO procedurelog SELECT * FROM q{PAT}"),
            format!("UPDATE q{PAT} SET ProcNum=998885,CodeNum=2,ToothNum='14',Surf='MO',ProcFee=1234.5,ProcStatus=1,ProcDate='2026-11-15'"),
            format!("INSERT INTO procedurelog SELECT * FROM q{PAT}"),
            format!("INSERT INTO sheetdef (SheetDefNum,Description,SheetType,FontSize,FontName,Width,Height,IsLandscape,PageCount,IsMultiPage,BypassGlobalLock,HasMobileLayout,RevID,AutoCheckSaveImage,AutoCheckSaveImageDocCategory) VALUES ({DEF},'Grid Consent Kit',9,10,'Arial',850,1100,0,1,0,0,0,0,1,0)"),
            format!(
                "INSERT INTO sheetfielddef (SheetDefNum,FieldType,FieldName,FieldValue,FontSize,FontName,FontIsBold,XPos,YPos,Width,Height,GrowthBehavior,RadioButtonValue,RadioButtonGroup,IsRequired,TabOrder,ReportableName,TextAlign,IsPaymentOption,ItemColor,IsLocked,TabOrderMobile,UiLabelMobile,UiLabelMobileRadioButton,LayoutMode,Language,CanElectronicallySign,IsSigProvRestricted) VALUES \
                 ({DEF},12,'ProcsWithFee','',8.5,'',0,50,100,640,30,2,'','',0,0,'',0,0,-16777216,0,0,'','',0,'',0,0),\
                 ({DEF},2,'','Below the grid',10,'Arial',0,50,140,400,18,0,'','',0,0,'',0,0,-16777216,0,0,'','',0,'',0,0)"
            ),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        Guard
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM procedurelog WHERE PatNum={PAT} AND ProcNum IN (998883,998884,998885)"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheetfielddef WHERE SheetDefNum={DEF}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheetdef WHERE SheetDefNum={DEF}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-sheets-grid");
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
fn st(h: &mut Ui) -> &mut State {
    &mut main(h).sheets_fill
}
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

#[test]
fn procedure_grid_on_a_patient_form() {
    // Take turns with the sheet setup tests, which delete custom sheets made while they run.
    let _turn = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);
    press(&mut h, "Forms");
    press(&mut h, "Add Sheet");
    h.get_by_role_and_label(Role::Button, "Grid Consent Kit").click();
    h.run_steps(3);
    press(&mut h, "OK");

    // FormSheetProcSelect: the patient's procedures by date; OK needs one picked.
    let rows: Vec<Vec<String>> = st(&mut h).proc_select.as_ref().expect("the procedure picker").rows.iter().map(|r| r.cells.clone()).collect();
    assert_eq!(rows.iter().map(|r| r[6].as_str()).collect::<Vec<_>>(), vec!["T1698", "T4528", "T4538"]);
    assert_eq!(rows[1][5], "$105.50");
    press(&mut h, "OK");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Please select at least 1 procedure."));
    st(&mut h).notice = None;
    st(&mut h).proc_select.as_mut().unwrap().sel = vec![2, 1];
    h.run_steps(3);
    press(&mut h, "OK");

    // The fill window: the grid's rows in the table's order, the text below moved down by the grid's growth.
    let (n, p) = (st(&mut h).notice.clone(), st(&mut h).proc_select.is_some());
    let w = st(&mut h).fill.as_ref().unwrap_or_else(|| panic!("the fill window: {n:?} {p}"));
    let g = &w.f.grids.iter().find(|(n, _)| n == "ProcsWithFee").expect("the grid").1;
    assert_eq!(g.rows.iter().map(|r| r.cells.join("|")).collect::<Vec<_>>(), vec!["T4528|Amalgam-1 Surf|3|O|$105.50", "T4538|Amalgam-2 Surf|14|MO|$1,234.50"]);
    let grid = w.f.fields.iter().find(|f| f.field_name == "ProcsWithFee").unwrap();
    let below = w.f.fields.iter().find(|f| f.field_value == "Below the grid").unwrap();
    assert_eq!((grid.height, below.y_pos), (43, 153));
    // The PDF draws the rows.
    let f = w.f.clone();
    let doc = main(&mut h).session.sheet_layout(&f, cd_core::sheets_print::Mode::Pdf);
    let texts: Vec<String> = doc.pages[0].ops.iter().filter_map(|o| if let cd_core::sheets_print::Op::Text(t) = o { Some(t.text.clone()) } else { None }).collect();
    assert!(texts.contains(&"$1,234.50".to_string()) && texts.contains(&"Code".to_string()), "{texts:?}");

    // Saved with the procedures as the ListProcNums parameter.
    press(&mut h, "OK");
    assert!(st(&mut h).fill.is_none(), "saved: {:?}", st(&mut h).notice);
    let num: i64 = one(&mut h, &format!("SELECT SheetNum FROM sheet WHERE PatNum={PAT}")).parse().unwrap();
    assert_eq!(one(&mut h, &format!("SELECT FieldValue FROM sheetfield WHERE SheetNum={num} AND FieldType=3 AND FieldName='ListProcNums'")), "998883,998885");
    // Opened again, the grid shows the same rows.
    let back = main(&mut h).session.sheet_open(num).unwrap().unwrap();
    assert_eq!(back.grids[0].1.rows.len(), 2);

    // The editor's grid window: the grid types a consent offers, and a new grid sized from its columns.
    assert_eq!(cd_core::sheets_fill::grids::grids_available(cd_model::SheetTypeEnum::PatientForm), vec!["ProcsWithFee", "ProcsNoFee"]);
    let mut sheet = main(&mut h).session.sheet_load(DEF).unwrap().unwrap();
    let mut f = edit::new_grid("ProcsNoFee");
    let width = main(&mut h).session.sheet_grid_width("ProcsNoFee").unwrap();
    let mut gw = edit::grid_window(&sheet, &mut f, width);
    assert_eq!((f.width, f.height, f.growth_behavior), (575, 30, cd_model::GrowthBehaviorEnum::DownGlobal));
    gw.pos.x = "60".into();
    gw.pos.y = "300".into();
    let saved = edit::field_save(&edit::FieldWin::Grid(gw.clone()), &mut sheet).unwrap();
    assert_eq!((saved.x_pos, saved.y_pos, saved.width, saved.height), (60, 300, 575, 30));
    gw.pos.x = "abc".into();
    assert_eq!(edit::field_save(&edit::FieldWin::Grid(gw), &mut sheet).unwrap_err(), "Please fix data entry errors first.");
}
