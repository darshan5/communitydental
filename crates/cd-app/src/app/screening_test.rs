//! Kittest for Tools > Public Health Screening: the group list's Add, the group window's Add Anonymous loop and Start
//! Screens with the screening window (ScreeningsUseSheets off), the patient list's Add Pat and permission, Save; then
//! with ScreeningsUseSheets on, the screening sheets in the fill window (a combo box and a screen chart box picked
//! from their menus), the sealant the chart treatment plans, viewing the sheet again, and Delete. Declared as a child
//! module of crates/cd-app/src/app/screening.rs. Runs on cdtest with its own patient 9789 (a copy of patient 21 under
//! another name) and sealant code D1351 (code 9789, fee 9789) when the database has none; removes them, the groups it
//! made (described "ZZ kit screening"), their screenings, patients and sheets, the procedures, recalls and log entries
//! for its patient, and puts ScreeningsUseSheets back, also when it fails part way.
use super::super::{App, Screen as AppScreen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9789;
const DESC: &str = "ZZ kit screening";

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard {
    pref: String,
    /// The groups there before the test (a group it adds is saved blank until its description is set).
    groups_before: Vec<i64>,
    max_sheet: i64,
    max_log: i64,
    own_code: bool,
}

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        let pref = d.pref("ScreeningsUseSheets").unwrap().unwrap_or_default();
        let max_sheet = d.rows("SELECT IFNULL(MAX(SheetNum),0) FROM sheet", ()).unwrap()[0][0].as_i64();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let own_code = d.rows("SELECT COUNT(*) FROM procedurecode WHERE ProcCode='D1351'", ()).unwrap()[0][0].as_i64() == 0;
        let groups_before = d.rows("SELECT ScreenGroupNum FROM screengroup", ()).unwrap().iter().map(|r| r[0].as_i64()).collect();
        let g = Guard { pref, groups_before, max_sheet, max_log, own_code };
        g.clean(&mut d);
        d.execute("CREATE TEMPORARY TABLE t9789 AS SELECT * FROM patient WHERE PatNum=21", ()).unwrap();
        d.execute(&format!("UPDATE t9789 SET PatNum={PAT}, Guarantor={PAT}, LName='Zzscreenkit', FName='Kit', Preferred='', MiddleI='', Birthdate='2016-05-01', Gender=1, GradeLevel=2, Urgency=1, Language=''"), ()).unwrap();
        d.execute("INSERT INTO patient SELECT * FROM t9789", ()).unwrap();
        if own_code {
            d.execute("INSERT INTO procedurecode (CodeNum,ProcCode,Descript,AbbrDesc,TreatArea,BaseUnits) VALUES (9789,'D1351','sealant - per tooth','Seal',2,0)", ()).unwrap();
            d.execute("INSERT INTO fee (FeeNum,Amount,FeeSched,CodeNum,ClinicNum,ProvNum) VALUES (9789,45,53,9789,0,0)", ()).unwrap();
        }
        d.execute("UPDATE preference SET ValueString='0' WHERE PrefName='ScreeningsUseSheets'", ()).unwrap();
        g
    }

    fn clean(&self, d: &mut cd_db::Db) {
        let groups: Vec<String> = d
            .rows(&format!("SELECT ScreenGroupNum FROM screengroup WHERE Description IN ('{DESC}','')"), ())
            .unwrap()
            .iter()
            .map(|r| r[0].as_i64())
            .filter(|n| !self.groups_before.contains(n))
            .map(|n| n.to_string())
            .collect();
        if !groups.is_empty() {
            let g = groups.join(",");
            d.execute(&format!("DELETE FROM screen WHERE ScreenGroupNum IN ({g})"), ()).unwrap();
            d.execute(&format!("DELETE FROM screenpat WHERE ScreenGroupNum IN ({g})"), ()).unwrap();
            d.execute(&format!("DELETE FROM screengroup WHERE ScreenGroupNum IN ({g})"), ()).unwrap();
        }
        d.execute(&format!("DELETE FROM screenpat WHERE PatNum={PAT}"), ()).unwrap();
        let m = self.max_sheet;
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.SheetNum>{m} AND s.SheetType=18"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE SheetNum>{m} AND SheetType=18"), ()).unwrap();
        // The sheets' log entries (anonymous ones have no patient) and the patient's.
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.PatNum=0 AND l.LogText LIKE 'Screening from %'", self.max_log), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        for t in ["claimproc", "adjustment", "procedurelog", "recall", "patientnote"] {
            d.execute(&format!("DELETE FROM {t} WHERE PatNum={PAT}"), ()).unwrap();
        }
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
        if self.own_code {
            d.execute("DELETE FROM fee WHERE FeeNum=9789", ()).unwrap();
            d.execute("DELETE FROM procedurecode WHERE CodeNum=9789", ()).unwrap();
        }
        d.execute("UPDATE preference SET ValueString=? WHERE PrefName='ScreeningsUseSheets'", (self.pref.clone(),)).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-screening");
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
    let mut h = Harness::builder().with_size([1360.0, 1000.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    h
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        AppScreen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}
fn st(h: &mut Ui) -> &mut State {
    &mut main(h).screening
}
fn press(h: &mut Ui, label: &str) {
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
/// A button of the fill window, which draws before the (disabled) screening windows under it.
fn press_fill(h: &mut Ui, label: &str) {
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).next().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn msg(h: &mut Ui) -> Option<String> {
    st(h).message.clone()
}

#[test]
fn screening_groups_screens_and_sheets() {
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _sheets = crate::app::setup_sheets::sheets_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();

    // Tools > Public Health Screening, then Add: the group is inserted as the window opens.
    // cdtest hides public health (EasyHidePublicHealth), so Tools has no Public Health Screening item; the window
    // opens as the item would open it.
    let hidden = one(&mut h, "SELECT ValueString FROM preference WHERE PrefName='EasyHidePublicHealth'") == "1";
    press(&mut h, "Tools");
    assert_eq!(h.query_all_by_role_and_label(Role::Button, "Public Health Screening").count() == 0, hidden);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    main(&mut h).screening_open();
    h.run_steps(3);
    assert!(st(&mut h).list.is_some(), "the group list opens");
    press(&mut h, "Add");
    let num = st(&mut h).edit.as_ref().expect("the group window").e.group.screen_group_num;
    assert!(num > 0);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM screengroup WHERE ScreenGroupNum={num}")), "1");
    st(&mut h).edit.as_mut().unwrap().e.description = DESC.into();

    // Add Anonymous: a screening window after another until Cancel.
    press(&mut h, "Add Anonymous");
    {
        let w = st(&mut h).screen.as_mut().expect("the screening window");
        assert_eq!(w.name, "Anonymous");
        assert_eq!(w.order, "1");
        w.comments = "kit anon".into();
        w.age = "7".into();
        w.checks[0] = YN::Yes;
    }
    press(&mut h, "Save");
    assert!(msg(&mut h).is_none(), "{:?}", msg(&mut h));
    assert_eq!(st(&mut h).screen.as_ref().expect("the next screening").order, "2");
    press(&mut h, "Cancel");
    assert!(st(&mut h).screen.is_none());
    {
        let g = st(&mut h).edit.as_ref().unwrap();
        assert_eq!(g.e.grid.rows.len(), 1);
        assert_eq!(g.e.grid.rows[0][1], "Anonymous");
        assert_eq!(g.e.grid.rows[0][3], "7");
        assert_eq!(g.e.grid.rows[0][7], "X");
        assert_eq!(g.e.grid.rows[0].last().unwrap(), "kit anon");
    }

    // Add Pat (the patient picked in Select Patient), its permission set to Allowed, then Start Screens.
    main(&mut h).screening_pat_picked(PAT).unwrap();
    main(&mut h).screening_pat_picked(PAT).unwrap();
    assert_eq!(msg(&mut h).as_deref(), Some("Cannot add patient already in screen group."));
    press(&mut h, "OK");
    assert_eq!(st(&mut h).edit.as_ref().unwrap().e.pat_rows, vec![vec!["Zzscreenkit, Kit".to_string(), "Unknown".into(), String::new()]]);
    press(&mut h, "Start Screens");
    assert!(st(&mut h).screen.is_none(), "nobody is allowed yet");
    st(&mut h).edit.as_mut().unwrap().pat_sel = Some(0);
    press(&mut h, "Permission");
    press(&mut h, "Allowed");
    press(&mut h, "Start Screens");
    {
        let w = st(&mut h).screen.as_mut().expect("the patient's screening");
        assert_eq!(w.name, "Zzscreenkit, Kit");
        assert_eq!(w.order, "2");
        assert_eq!(w.gender, PatientGender::Female);
        assert_eq!(w.birthdate, "5/1/2016");
        assert_eq!(w.urgency, TreatmentUrgency(1));
        // The grade is the last screening's unless the patient's is unknown.
        assert_eq!(w.grade, 0);
    }
    press(&mut h, "Save");
    assert!(st(&mut h).screen.is_none(), "the loop ends with the only patient: {:?}", msg(&mut h));
    assert_eq!(st(&mut h).edit.as_ref().unwrap().e.pat_rows[0], vec!["Zzscreenkit, Kit".to_string(), "Allowed".into(), "X".into()]);
    press(&mut h, "Save");
    assert!(st(&mut h).edit.is_none(), "{:?}", msg(&mut h));
    assert_eq!(one(&mut h, &format!("SELECT Description FROM screengroup WHERE ScreenGroupNum={num}")), DESC);
    assert_eq!(one(&mut h, &format!("SELECT PatScreenPerm FROM screenpat WHERE ScreenGroupNum={num}")), "1");
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(CONCAT(ScreenGroupOrder,':',Age,':',Gender) ORDER BY ScreenGroupOrder) FROM screen WHERE ScreenGroupNum={num}")), "1:7:2,2:10:1");

    // With ScreeningsUseSheets on: Add remembers the last group; Start Screens opens the screening sheet.
    main(&mut h).session.db.execute("UPDATE preference SET ValueString='1' WHERE PrefName='ScreeningsUseSheets'", ()).unwrap();
    press(&mut h, "Add");
    let num2 = st(&mut h).edit.as_ref().unwrap().e.group.screen_group_num;
    assert_eq!(st(&mut h).edit.as_ref().unwrap().e.description, DESC);
    assert!(st(&mut h).edit.as_ref().unwrap().e.lists.use_sheets);
    main(&mut h).screening_pat_picked(PAT).unwrap();
    st(&mut h).edit.as_mut().unwrap().pat_sel = Some(0);
    press(&mut h, "Permission");
    press(&mut h, "Allowed");
    press(&mut h, "Start Screens");
    {
        let f = &main(&mut h).sheets_fill.fill.as_ref().expect("the screening sheet").f;
        assert_eq!(f.sheet.sheet_type, SheetTypeEnum::Screening);
        assert_eq!(f.sheet.pat_num, PAT);
        assert!(f.fields.iter().any(|x| x.field_name == "LName" && x.field_value == "Zzscreenkit"));
        assert!(f.fields.iter().any(|x| x.field_name == "Description" && x.field_value == DESC));
    }
    // A screen chart box's menu: tooth 2's first surface needs a sealant; the urgency combo box: Urgent.
    let (chart, urgency) = {
        let f = &main(&mut h).sheets_fill.fill.as_ref().unwrap().f;
        (f.fields.iter().position(|x| x.field_name == "ChartSealantTreatment").unwrap(), f.fields.iter().position(|x| x.field_name == "Urgency").unwrap())
    };
    let ctx = h.ctx.clone();
    super::super::sheets_fill::combo_chart::set_menu(&ctx, Some(super::super::sheets_fill::combo_chart::Menu { field: chart, tooth: Some((0, 0)), at: (100, 100) }));
    h.run_steps(3);
    press(&mut h, "S");
    super::super::sheets_fill::combo_chart::set_menu(&ctx, Some(super::super::sheets_fill::combo_chart::Menu { field: urgency, tooth: None, at: (100, 100) }));
    h.run_steps(3);
    press(&mut h, "Urgent");
    {
        let f = &main(&mut h).sheets_fill.fill.as_ref().unwrap().f;
        assert!(f.fields[chart].field_value.starts_with("0;S,m,ling;"), "{}", f.fields[chart].field_value);
        assert!(f.fields[urgency].field_value.starts_with("Urgent;"));
    }
    press_fill(&mut h, "OK");
    assert!(main(&mut h).sheets_fill.fill.is_none(), "{:?}", main(&mut h).sheets_fill.notice);
    h.run_steps(4);
    assert!(msg(&mut h).is_none(), "{:?}", msg(&mut h));
    let sheet = one(&mut h, &format!("SELECT SheetNum FROM screen WHERE ScreenGroupNum={num2}"));
    assert!(sheet.parse::<i64>().unwrap() > 0, "the screening points at its sheet");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(Urgency,':',NeedsSealants,':',HasCaries) FROM screen WHERE ScreenGroupNum={num2}")), "3:1:2");
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(ToothNum,':',Surf,':',ProcStatus) FROM procedurelog WHERE PatNum={PAT}")), "2:D:1");
    assert_eq!(one(&mut h, &format!("SELECT PatNum FROM sheet WHERE SheetNum={sheet}")), PAT.to_string());

    // The screening's row opens its sheet again; Cancel reads the screening from the sheet as it was.
    main(&mut h).screening_view(0).unwrap();
    h.run_steps(3);
    assert!(main(&mut h).sheets_fill.fill.as_ref().is_some_and(|w| !w.f.is_new));
    press_fill(&mut h, "Cancel");
    h.run_steps(4);
    assert!(matches!(st(&mut h).flow, Flow::None));

    // Add Anonymous with sheets: an anonymous sheet, then the next one with the same values until Cancel.
    press(&mut h, "Add Anonymous");
    assert_eq!(main(&mut h).sheets_fill.fill.as_ref().expect("the anonymous sheet").f.sheet.pat_num, 0);
    press_fill(&mut h, "OK");
    h.run_steps(4);
    assert!(main(&mut h).sheets_fill.fill.as_ref().is_some_and(|w| w.f.is_new), "the next anonymous sheet");
    press_fill(&mut h, "Cancel");
    h.run_steps(4);
    assert_eq!(st(&mut h).edit.as_ref().unwrap().e.grid.rows.len(), 2);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(DISTINCT SheetNum) FROM screen WHERE ScreenGroupNum={num2} AND SheetNum<>0")), "2");

    // Delete: the group, its screenings and (marked deleted) their sheets.
    press(&mut h, "Delete");
    assert_eq!(st(&mut h).ask, Some(Ask::DeleteGroup));
    press(&mut h, "OK");
    assert!(st(&mut h).edit.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM screengroup WHERE ScreenGroupNum={num2}")), "0");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM screen WHERE ScreenGroupNum={num2}")), "0");
    assert_eq!(one(&mut h, &format!("SELECT IsDeleted FROM sheet WHERE SheetNum={sheet}")), "1");
}
