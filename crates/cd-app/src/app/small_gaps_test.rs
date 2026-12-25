//! Small gaps on cdtest, on test patients of our own (9780, 9781): the appointment menu's ortho chart item
//! (ApptModuleShowOrthoChartItem, put back after), the Rx window's View (the saved Rx sheet in the fill window, the Rx
//! window closing when the sheet closes with OK), and ERAs Automatically Processed (its two entries, Acknowledge with
//! nothing selected). Everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT_APPT: i64 = 9780;
const PAT_RX: i64 = 9781;
const APT: i64 = 99780;
const RX: i64 = 9781;
const SHEET: i64 = 99781;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-small-gaps");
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

struct Guard {
    max_log: i64,
    pref: String,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let pref = d.pref("ApptModuleShowOrthoChartItem").unwrap().unwrap_or_default();
        let g = Guard { max_log, pref };
        g.clean();
        for (p, name) in [(PAT_APPT, "Zzgapappt"), (PAT_RX, "Zzgaprx")] {
            d.execute("INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType) VALUES (?,?,'Kit','1990-02-03',0,?,1,40)", (p, name, p)).unwrap();
        }
        d.execute("INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Op,ProvNum,AptDateTime) VALUES (?,?,1,'//XX//',1,1,'2026-12-01 09:00:00')", (APT, PAT_APPT)).unwrap();
        d.execute("INSERT INTO rxpat (RxNum,PatNum,RxDate,Drug,Sig,Disp,Refills,ProvNum,Notes) VALUES (?,?,'2026-12-01','Zzgapdrug','1 daily','10','0',1,'')", (RX, PAT_RX)).unwrap();
        d.execute("INSERT INTO sheet (SheetNum,SheetType,PatNum,DateTimeSheet,FontSize,FontName,Width,Height,Description) VALUES (?,?,?,'2026-12-01 09:00:00',11,'Microsoft Sans Serif',850,1100,'Rx')", (SHEET, cd_model::SheetTypeEnum::Rx.0, PAT_RX)).unwrap();
        d.execute("INSERT INTO sheetfield (SheetNum,FieldType,FieldName,FieldValue) VALUES (?,?,'RxNum',?)", (SHEET, cd_model::SheetFieldType::Parameter.0, RX.to_string())).unwrap();
        d.execute("INSERT INTO sheetfield (SheetNum,FieldType,FieldName,FieldValue,FontSize,FontName,XPos,YPos,Width,Height) VALUES (?,?,'','Zzgap Rx text',11,'Microsoft Sans Serif',50,50,300,20)", (SHEET, cd_model::SheetFieldType::StaticText.0)).unwrap();
        g
    }
    fn clean(&self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        let _ = d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'ApptModuleShowOrthoChartItem'", (self.pref.clone(),));
        let _ = d.execute("DELETE FROM sheetfield WHERE SheetNum IN (SELECT SheetNum FROM sheet WHERE PatNum = ?)", (PAT_RX,));
        let _ = d.execute("DELETE FROM sheet WHERE PatNum = ?", (PAT_RX,));
        let _ = d.execute("DELETE FROM rxpat WHERE PatNum = ?", (PAT_RX,));
        let _ = d.execute("DELETE FROM histappointment WHERE PatNum = ?", (PAT_APPT,));
        let _ = d.execute("DELETE FROM appointment WHERE PatNum = ?", (PAT_APPT,));
        let _ = d.execute("DELETE FROM orthochart WHERE PatNum = ?", (PAT_APPT,));
        let _ = d.execute("DELETE FROM orthochartrow WHERE PatNum = ?", (PAT_APPT,));
        for p in [PAT_APPT, PAT_RX] {
            let _ = d.execute("DELETE FROM patientnote WHERE PatNum = ?", (p,));
            let _ = d.execute("DELETE FROM patient WHERE PatNum = ?", (p,));
        }
        let _ = d.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > ? AND (l.PatNum IN (?, ?) OR l.LogText IN ('ERAs Automatically Processed report run.', 'Window ''ERA''s Automatically Processed'' opened.'))",
            (self.max_log, PAT_APPT, PAT_RX),
        );
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn ortho_menu_item_rx_view_and_era_report() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    // The appointment menu's ortho chart item: only with ApptModuleShowOrthoChartItem, named after the first tab.
    {
        let m = main(&mut h);
        m.session.db.execute("UPDATE preference SET ValueString = '0' WHERE PrefName = 'ApptModuleShowOrthoChartItem'", ()).unwrap();
        assert_eq!(m.session.appt_ortho_item().unwrap(), None);
        m.session.db.execute("UPDATE preference SET ValueString = '1' WHERE PrefName = 'ApptModuleShowOrthoChartItem'", ()).unwrap();
        let first = m.session.db.rows("SELECT TabName FROM orthocharttab WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ()).unwrap()[0][0].as_str();
        assert_eq!(m.session.appt_ortho_item().unwrap(), Some(format!("Go To {first}")));
        m.menu_action(APT, super::appts::MenuAction::OrthoChart).unwrap();
        let shown = m.ortho_chart.win.as_ref().map(|w| w.w.pat.pat_num);
        let notice = m.ortho_chart.notice.clone();
        assert_eq!(shown, Some(PAT_APPT), "{notice:?}");
        m.ortho_chart.win = None;
    }
    h.run_steps(2);
    // Rx View: the saved sheet opens in the fill window; Cancel there keeps the Rx window, OK closes it.
    main(&mut h).open_rx_edit(RX).unwrap();
    h.run_steps(3);
    press(&mut h, "View");
    let opened = main(&mut h).sheets_fill.fill.as_ref().map(|f| f.f.sheet.sheet_num);
    assert_eq!(opened, Some(SHEET));
    assert!(main(&mut h).rx.is_some(), "the Rx window stays open behind the sheet");
    main(&mut h).sheets_fill.fill = None;
    h.run_steps(3);
    assert!(main(&mut h).rx.is_some(), "Cancel on the sheet keeps the Rx window");
    press(&mut h, "View");
    assert!(main(&mut h).sheets_fill.fill.is_some());
    // The fill window closing with OK (Save, Print, PDF or Delete).
    main(&mut h).sheets_fill.fill = None;
    main(&mut h).sheets_fill.closed_ok = true;
    h.run_steps(3);
    assert!(main(&mut h).rx.is_none(), "the Rx window closes after the sheet's OK");
    // ERAs Automatically Processed: its two entries; Acknowledge with nothing selected.
    {
        let m = main(&mut h);
        let max = m.session.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let d = super::reports_more2::open("ODEraAutoProcessed", &mut m.session).expect("in this group").expect("opens");
        assert_eq!(d.title(), "ERAs Automatically Processed");
        let texts: Vec<String> = m
            .session
            .db
            .rows("SELECT LogText FROM securitylog WHERE SecurityLogNum > ? ORDER BY SecurityLogNum", (max,))
            .unwrap()
            .into_iter()
            .map(|r| r[0].as_str())
            .filter(|t| t.contains("ERA"))
            .collect();
        assert_eq!(texts, vec!["ERAs Automatically Processed report run.".to_string(), "Window 'ERA's Automatically Processed' opened.".to_string()]);
        let o = m.session.era_auto_open().unwrap();
        let mut rows = m.session.era_auto_fill(&o).unwrap();
        assert_eq!(m.session.era_auto_acknowledge(&mut rows, &[], false).unwrap_err().0, "No ERAs are selected.");
        // Patient, Carrier, (Status), Date, (Clinic), and the seven amounts.
        assert_eq!(cd_core::Session::era_auto_columns(&o).len(), 10 + usize::from(o.show_status) + usize::from(o.show_status && o.clinics_on));
    }
}
