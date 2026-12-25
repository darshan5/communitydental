//! Kittest for the patient sheet pieces of part 3: a patient image field filled with the patient's newest document of
//! its category (FillPatientImages), an input field with an auto note prompt answered through the compose window
//! (FrmAutoNoteCompose and its prompt window, then the floating text box with the completed note), pen drawings and
//! the eraser, and the save writing the Drawing row. Declared as a child module of crates/cd-app/src/app/sheets_fill.rs.
//! Runs on cdtest with its own patient 9898 (a copy of patient 21), documents 98975-98976, sheet definition 9888 and
//! auto note prompt 30, and removes them all (and the user's expanded-categories preference if it made one), also
//! when it fails.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9898;
const DEF: i64 = 9888;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

fn one(d: &mut cd_db::Db, sql: &str) -> String {
    d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
}

/// The fixture, and what it found of the admin user's expanded-categories preference (to put back).
struct Guard {
    pref: Option<(i64, String)>,
        /// The UserOdPrefs signal the compose window's close wrote (deleted exactly).
    sig: Option<i64>,
}

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d);
        let pref = d.rows("SELECT UserOdPrefNum, ValueString FROM userodpref WHERE UserNum=1 AND FkeyType=3 ORDER BY UserOdPrefNum", ()).unwrap().first().map(|r| (r[0].as_i64(), r[1].as_str().to_string()));
        for sql in [
            format!("CREATE TEMPORARY TABLE t{PAT} AS SELECT * FROM patient WHERE PatNum=21"),
            format!("UPDATE t{PAT} SET PatNum={PAT}, Guarantor={PAT}, LName='Zzspeckit', FName='Sue', Preferred='', SuperFamily=0, ImageFolder='ZzspeckitSue{PAT}'"),
            format!("INSERT INTO patient SELECT * FROM t{PAT}"),
            format!(
                "INSERT INTO document (DocNum,Description,DateCreated,DocCategory,PatNum,FileName,ImgType,MountItemNum,ToothNumbers,Note,RawBase64) VALUES \
                 (98975,'older','2026-01-01 09:00:00',138,{PAT},'x.jpg',2,0,'','',''),(98976,'newer','2026-02-01 09:00:00',138,{PAT},'y.jpg',2,0,'','','')"
            ),
            "INSERT INTO autonotecontrol (AutoNoteControlNum,Descript,ControlType,ControlLabel,ControlOptions) VALUES (30,'Zzspeckit','Text','Which tooth?','3')".into(),
            format!("INSERT INTO sheetdef (SheetDefNum,Description,SheetType,FontSize,FontName,Width,Height,IsLandscape,PageCount,IsMultiPage,BypassGlobalLock,HasMobileLayout,RevID,AutoCheckSaveImage,AutoCheckSaveImageDocCategory) VALUES ({DEF},'Special Kit',9,10,'Arial',850,1100,0,1,0,0,0,0,0,0)"),
            format!(
                "INSERT INTO sheetfielddef (SheetDefNum,FieldType,FieldName,FieldValue,FontSize,FontName,FontIsBold,XPos,YPos,Width,Height,GrowthBehavior,RadioButtonValue,RadioButtonGroup,IsRequired,TabOrder,ReportableName,TextAlign,IsPaymentOption,ItemColor,IsLocked,TabOrderMobile,UiLabelMobile,UiLabelMobileRadioButton,LayoutMode,Language,CanElectronicallySign,IsSigProvRestricted) VALUES \
                 ({DEF},10,'138','',0,'',0,50,40,200,150,0,'','',0,0,'',0,0,0,0,0,'','',0,'',0,0),\
                 ({DEF},1,'misc','Tooth [Prompt:\"Zzspeckit\"] done',10,'Arial',0,50,220,400,20,0,'','',0,1,'',0,0,-16777216,0,0,'','',0,'',0,0)"
            ),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        Guard { pref, sig: None }
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM document WHERE PatNum={PAT} AND DocNum IN (98975,98976)"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
        d.execute("DELETE FROM autonotecontrol WHERE AutoNoteControlNum=30 AND Descript='Zzspeckit'", ()).unwrap();
        d.execute(&format!("DELETE FROM sheetfielddef WHERE SheetDefNum={DEF}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheetdef WHERE SheetDefNum={DEF}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = db();
        Guard::clean(&mut d);
        // The compose window's close saved the expanded categories: put the preference back as it was.
        match &self.pref {
            Some((n, v)) => {
                let _ = d.execute("UPDATE userodpref SET ValueString=? WHERE UserOdPrefNum=?", (v.clone(), *n));
            }
            None => {
                let _ = d.execute("DELETE FROM userodpref WHERE UserNum=1 AND FkeyType=3", ());
            }
        }
        if let Some(n) = self.sig {
            let _ = d.execute("DELETE FROM signalod WHERE SignalNum=?", (n,));
        }
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-sheets-special");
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

#[test]
fn patient_image_auto_note_prompt_and_drawings() {
    // Take turns with the sheet tests: a custom patient form changes the forms picker they check.
    let _turn = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut g = Guard::new();
    let mut h = started();
    let pick = {
        let m = main(&mut h);
        let list = m.session.sheet_picker().unwrap();
        list.into_iter().find(|p| p.sheet.def.sheet_def_num == DEF).expect("the kit's form in the picker")
    };
    let f = main(&mut h).session.sheet_create(&pick, PAT).unwrap();
    // FillPatientImages: the newest unmounted document of category 138.
    let img = f.fields.iter().find(|x| x.field_type == cd_model::SheetFieldType::PatImage).unwrap();
    assert_eq!(img.field_value, "98976");
    let input = f.fields.iter().position(|x| x.field_type == cd_model::SheetFieldType::InputField).unwrap();
    main(&mut h).sheets_fill.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
    h.run_steps(3);
    // A click on the input field with a prompt opens the compose window (what the canvas does on that click).
    {
        let w = main(&mut h).sheets_fill.fill.as_mut().unwrap();
        let value = w.f.fields[input].field_value.clone();
        assert!(cd_core::auto_note_compose::has_prompt(&value));
        w.compose = Some((input, value, crate::app::auto_note_compose::ComposeWin::new(Default::default())));
    }
    h.run_steps(4);
    assert!(h.query_by_label("Which tooth?").is_some(), "the prompt window asks");
    h.get_by_role_and_label(Role::Button, "Next").click();
    h.run_steps(4);
    assert!(main(&mut h).sheets_fill.fill.as_ref().unwrap().compose.as_ref().unwrap().1 == "Tooth [Prompt:\"Zzspeckit\"] done");
    assert_eq!(main(&mut h).sheets_fill.fill.as_ref().unwrap().compose.as_ref().unwrap().2.c.text(), "Tooth 3 done");
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(4);
    {
        let w = main(&mut h).sheets_fill.fill.as_mut().unwrap();
        assert!(w.compose.is_none(), "the compose window closed");
        assert_eq!(w.editing.as_ref().map(|(i, t)| (*i, t.clone())), Some((input, "Tooth 3 done".into())));
        let (i, t) = w.editing.take().unwrap();
        w.f.set_text(i, &t);
        // Two pen drawings, then the eraser over the first one.
        w.f.add_drawing(&[(100, 500), (110, 505), (120, 520)]);
        w.f.add_drawing(&[(300, 600), (305, 610)]);
        assert!(w.f.erase_at(95, 494), "the eraser reaches the first drawing");
        assert!(!w.f.erase_at(700, 700), "nothing to erase there");
    }
    // The compose window's close saved the user's expanded categories.
    let mut d = db();
    assert_eq!(one(&mut d, "SELECT COUNT(*) FROM userodpref WHERE UserNum=1 AND FkeyType=3"), "1");
    // Its signal, if the preference changed: the exact row, to delete.
    g.sig = main(&mut h).sheets_fill.fill.as_ref().unwrap().compose_signal;
    {
        let m = main(&mut h);
        let mut f = m.sheets_fill.fill.take().unwrap().f;
        m.session.sheet_fill_save(&mut f, true).unwrap();
    }
    let drawings = d.rows(&format!("SELECT f.FieldValue FROM sheetfield f JOIN sheet s USING(SheetNum) WHERE s.PatNum={PAT} AND f.FieldType=5"), ()).unwrap();
    assert_eq!(drawings.iter().map(|r| r[0].as_str().to_string()).collect::<Vec<_>>(), vec!["300,600;305,610".to_string()]);
    assert_eq!(one(&mut d, &format!("SELECT f.FieldValue FROM sheetfield f JOIN sheet s USING(SheetNum) WHERE s.PatNum={PAT} AND f.FieldType=1")), "Tooth 3 done");
    assert_eq!(one(&mut d, &format!("SELECT f.FieldValue FROM sheetfield f JOIN sheet s USING(SheetNum) WHERE s.PatNum={PAT} AND f.FieldType=10")), "98976");
}

/// FormSheetFieldSpecial's rules (no database): the specials each sheet type offers, the tooth chart legend's fixed
/// size outside dashboards, the chart module's tooth chart height from its width, and an existing field's list locked.
#[test]
fn special_field_window() {
    use cd_core::setup_sheets::{edit, Sheet};
    use cd_model::{SheetDef, SheetFieldType as T, SheetTypeEnum as S};
    let sheet = |t: S| Sheet { def: SheetDef { sheet_type: t, width: 850, height: 1100, page_count: 1, ..Default::default() }, fields: vec![] };
    let names = |t: S| edit::specials_available(t).into_iter().map(|f| f.field_name).collect::<Vec<_>>();
    assert_eq!(names(S::TreatmentPlan), ["toothChart", "toothChartLegend"]);
    assert_eq!(names(S::ChartModule), ["ChartModuleTabs", "TreatmentNotes", "toothChart", "TrackToothProcDates"]);
    assert!(names(S::PatientForm).is_empty());
    let tp = sheet(S::TreatmentPlan);
    let new = edit::new_for_button(&tp.def, T::Special);
    let mut w = edit::special_window(&tp, &new, true);
    assert_eq!((w.field.field_name.as_str(), w.pos.w.as_str(), w.pos.h.as_str(), w.size_enabled), ("toothChart", "500", "370", true));
    w.select(1);
    assert_eq!((w.field.field_name.as_str(), w.pos.w.as_str(), w.pos.h.as_str(), w.size_enabled), ("toothChartLegend", "600", "14", false));
    let f = edit::field_save(&edit::FieldWin::Special(w.clone()), &mut tp.clone()).unwrap();
    assert_eq!((f.field_type, f.width, f.height, f.font_name.as_str()), (T::Special, 600, 14, "Calibri"));
    // An existing field keeps its special: the list does not change it.
    let mut ex = edit::special_window(&tp, &f, false);
    ex.select(0);
    assert_eq!(ex.field.field_name, "toothChartLegend");
    // The chart module's tooth chart: height read only, following the width; at least 410 by 307.
    let cm = sheet(S::ChartModule);
    let mut c = edit::special_window(&cm, &edit::new_for_button(&cm.def, T::Special), true);
    c.select(2);
    assert!(c.height_readonly);
    c.pos.w = "820".into();
    c.width_changed();
    assert_eq!(c.pos.h, "614");
    c.pos.w = "400".into();
    c.width_changed();
    assert!(edit::field_save(&edit::FieldWin::Special(c), &mut cm.clone()).is_err());
}
