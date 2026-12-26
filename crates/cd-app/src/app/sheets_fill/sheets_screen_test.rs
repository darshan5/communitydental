//! Kittest for referral letters from the Letter button's menu (menuLetter_Popup / menuLetter_Click): the patient's
//! referrals listed, the referral letter picker, the letter filled with the referral, its completed-procedures grid,
//! tooth chart picture and legend, then saved without the CompletedProcs list. Declared as a child module of
//! crates/cd-app/src/app/sheets_fill.rs. Runs on cdtest with its own patient 9884 (a copy of patient 21 under another
//! name), referral 9884 with its attachment, two procedures completed today (998841, 998842) and a referral letter
//! (sheet definition 9884, fields 998841-998844), and removes all of it, also when it fails part way: the sheets it
//! saved and their fields, their log entries with hashes, the patient note rows filling makes, and its own rows.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9884;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard;

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d);
        let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
        d.execute("CREATE TEMPORARY TABLE t9884 AS SELECT * FROM patient WHERE PatNum=21", ()).unwrap();
        d.execute(&format!("UPDATE t9884 SET PatNum={PAT}, Guarantor={PAT}, LName='Zztestrefletter', FName='Ray', Preferred='', MiddleI=''"), ()).unwrap();
        d.execute("INSERT INTO patient SELECT * FROM t9884", ()).unwrap();
        d.execute("INSERT INTO referral (ReferralNum,LName,FName,MName,Title,Telephone,Phone2,Address,Address2,City,ST,Zip,Specialty,PatNum,Slip,IsDoctor,BusinessName,DisplayNote,Note) VALUES (9884,'Zzortho','Olive','','DMD','5035550000','','1 Oak St','','Salem','OR','97301',0,0,0,1,'','','')", ()).unwrap();
        d.execute(&format!("INSERT INTO refattach (RefAttachNum,ReferralNum,PatNum,ItemOrder,RefDate,RefType,RefToStatus,Note,IsTransitionOfCare,ProcNum,DateProcComplete,ProvNum) VALUES (9884,9884,{PAT},0,'2026-01-02',0,0,'',0,0,'0001-01-01',0)"), ()).unwrap();
        d.execute(&format!("INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty) VALUES (998841,{PAT},'{today}',100,2,1,1,'3','MO','{today}',0,1),(998842,{PAT},'{today}',200,3,1,2,'14','','{today}',0,1)"), ()).unwrap();
        d.execute("INSERT INTO sheetdef (SheetDefNum,Description,SheetType,FontSize,FontName,Width,Height,IsLandscape,PageCount,IsMultiPage,BypassGlobalLock,HasMobileLayout,DateTCreated,RevID,AutoCheckSaveImage,AutoCheckSaveImageDocCategory) VALUES (9884,'Zz Kit Referral Letter',8,10,'Arial',850,1100,0,1,0,0,0,'2026-01-01 00:00:00',1,0,0)", ()).unwrap();
        d.execute("INSERT INTO sheetfielddef (SheetFieldDefNum,SheetDefNum,FieldType,FieldName,FieldValue,FontSize,FontName,XPos,YPos,Width,Height,ItemColor) VALUES (998841,9884,0,'referral.salutation','',10,'Arial',50,30,300,18,-16777216),(998842,9884,11,'toothChart','',10,'Arial',100,60,500,370,-16777216),(998843,9884,11,'toothChartLegend','',10,'Arial',0,440,640,14,-16777216),(998844,9884,12,'ReferralLetterProceduresCompleted','',8.5,'Arial',20,470,685,30,-16777216)", ()).unwrap();
        Guard
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute("DELETE FROM sheetfielddef WHERE SheetFieldDefNum IN (998841,998842,998843,998844)", ()).unwrap();
        d.execute("DELETE FROM sheetdef WHERE SheetDefNum=9884", ()).unwrap();
        d.execute(&format!("DELETE FROM procedurelog WHERE ProcNum IN (998841,998842) AND PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM refattach WHERE RefAttachNum=9884 AND PatNum={PAT}"), ()).unwrap();
        d.execute("DELETE FROM referral WHERE ReferralNum=9884", ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-sheets-refletter");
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
fn referral_letter_with_chart_grid_and_legend() {
    // Take turns with the sheet setup tests, whose custom sheets would change the picker.
    let _turn = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(3);

    // The Letter button's menu lists the referral ("To" and its name); picking it opens the referral letter picker.
    let refs = main(&mut h).sheets_fill_letter_referrals(PAT);
    assert_eq!(refs.iter().map(|r| (r.text.as_str(), r.referral_num)).collect::<Vec<_>>(), vec![("To Olive Zzortho, DMD", 9884)]);
    // The "v" just right of Letter (Select Patient, E-mail, Tasks and Label have menus too).
    let letter = h.get_all_by_role_and_label(Role::Button, "Letter").next().expect("the Letter button").rect();
    h.get_all_by_role_and_label(Role::Button, "v")
        .filter(|n| n.rect().min.x >= letter.max.x - 1.0)
        .min_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x))
        .expect("the Letter menu")
        .click();
    h.run_steps(4);
    press(&mut h, "To Olive Zzortho, DMD");
    let names: Vec<String> = st(&mut h).picker.as_ref().expect("the referral letter picker").list.iter().map(|p| p.sheet.def.description.clone()).collect();
    assert!(names.contains(&"Zz Kit Referral Letter".to_string()), "{names:?}");
    h.get_by_role_and_label(Role::Button, "Zz Kit Referral Letter").click();
    h.run_steps(2);
    press(&mut h, "OK");

    // The letter: the salutation, the day's completed procedures (existing-current before complete, as the chart
    // sorts them), the chart picture and the legend colors.
    {
        let notice = st(&mut h).notice.clone();
        let f = &st(&mut h).fill.as_ref().unwrap_or_else(|| panic!("the letter is open: {notice:?}")).f;
        assert!(f.fields.iter().any(|x| x.field_name == "referral.salutation" && x.field_value == "Dear Olive:"));
        assert_eq!(f.params.iter().find(|(n, _)| n == "CompletedProcs").map(|(_, v)| v.as_str()), Some("998842,998841"));
        let g = &f.grids.iter().find(|(n, _)| n == "ReferralLetterProceduresCompleted").expect("the grid").1;
        assert_eq!(g.rows.iter().map(|r| r.cells[2].clone()).collect::<Vec<_>>(), vec!["T4538", "T4528"]);
        let chart = f.chart.as_ref().expect("the chart picture");
        assert_eq!((chart.width(), chart.height()), (500, 370));
        assert!(f.legend.is_some());
    }
    // The page draws the picture in its field.
    let f = st(&mut h).fill.as_ref().unwrap().f.clone();
    let doc = main(&mut h).session.sheet_layout(&f, cd_core::sheets_print::Mode::Pdf);
    let images = doc.pages.iter().flat_map(|p| p.ops.iter()).filter(|o| matches!(o, cd_core::sheets_print::Op::Image { .. })).count();
    assert_eq!(images, 1);

    // OK saves it: the referral is kept, the procedure list and patient aren't.
    press(&mut h, "OK");
    assert!(st(&mut h).fill.is_none(), "OK saves and closes: {:?}", st(&mut h).notice);
    let params = one(&mut h, &format!("SELECT GROUP_CONCAT(CONCAT(f.FieldName,'=',f.FieldValue) ORDER BY f.SheetFieldNum) FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT} AND s.SheetType=8 AND f.FieldType=3"));
    assert_eq!(params, "ReferralNum=9884");
}
