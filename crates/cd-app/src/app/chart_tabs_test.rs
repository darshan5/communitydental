//! The Chart module's tabs on cdtest with a test patient of our own (9632): Missing Teeth (Missing, Hidden, Unhide),
//! Primary (Mixed Dent), Movements (an arrow), Planned Appts (Up, Delete after its question, Done) and Show (Show
//! None, a chart view picked). Everything the test adds is removed afterwards, also when it fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9632;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-chart-tabs");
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
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, ()).unwrap().iter().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).collect::<Vec<_>>().join(";")
}
fn press(h: &mut Ui, label: &str) {
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(6);
}
fn tab(h: &mut Ui, label: &str) {
    h.run_steps(2);
    h.get_all_by_label(label).last().unwrap_or_else(|| panic!("no tab {label}")).click();
    h.run_steps(4);
}

struct Guard {
    max_sl: i64,
    max_sig: i64,
    max_hist: i64,
    apts: Vec<i64>,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let q = |d: &mut Db, s: &str| d.rows(s, ()).unwrap()[0][0].as_i64();
        let mut g = Guard {
            max_sl: q(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
            max_sig: q(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
            max_hist: q(&mut d, "SELECT IFNULL(MAX(HistApptNum),0) FROM histappointment"),
            apts: vec![],
        };
        g.clean();
        d.execute("INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType) VALUES (?,'Zzchtabs','Tia','1990-04-05',0,?,1,40)", (PAT, PAT)).unwrap();
        for (order, desc) in [(1, "Zzfirst"), (2, "Zzsecond")] {
            d.execute("INSERT INTO appointment (PatNum,AptStatus,ItemOrderPlanned,Pattern,ProcDescript,Note,ProvNum) VALUES (?,6,?,'XX',?,'',1)", (PAT, order, desc)).unwrap();
            g.apts.push(q(&mut d, "SELECT LAST_INSERT_ID()"));
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        let _ = d.execute("DELETE FROM histappointment WHERE HistApptNum > ? AND PatNum = ?", (self.max_hist, PAT));
        let _ = d.execute("DELETE FROM appointment WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM toothinitial WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE FROM patient WHERE PatNum = ?", (PAT,));
        let _ = d.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > ? AND l.PatNum = ?", (self.max_sl, PAT));
        let _ = d.execute("DELETE FROM signalod WHERE SignalNum > ? AND FKey = ? AND IType = 68", (self.max_sig, PAT));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn chart_tabs() {
    let g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(2);
    h.get_all_by_role_and_label(Role::Button, "Chart").last().unwrap().click();
    h.run_steps(4);

    // ---- Missing Teeth: nothing selected, then teeth 3 and 14 missing, 7 hidden and unhidden.
    tab(&mut h, "Missing Teeth");
    press(&mut h, "Missing");
    assert_eq!(main(&mut h).chart.as_ref().unwrap().tabs.error.as_deref(), Some("Please select teeth first."));
    main(&mut h).chart.as_mut().unwrap().entry.teeth = vec!["3".into(), "14".into()];
    press(&mut h, "Missing");
    assert_eq!(one(&format!("SELECT ToothNum,InitialType FROM toothinitial WHERE PatNum={PAT} ORDER BY ToothInitialNum")), "3|0;14|0");
    main(&mut h).chart.as_mut().unwrap().entry.teeth = vec!["7".into()];
    press(&mut h, "Hidden");
    assert_eq!(main(&mut h).chart.as_ref().unwrap().tabs.hidden, vec!["7".to_string()]);
    main(&mut h).chart.as_mut().unwrap().tabs.hidden_sel = Some(0);
    press(&mut h, "Unhide");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM toothinitial WHERE PatNum={PAT} AND InitialType=1")), "0");

    // ---- Primary: Mixed Dent marks 20 teeth primary.
    tab(&mut h, "Primary");
    press(&mut h, "Mixed Dent");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM toothinitial WHERE PatNum={PAT} AND InitialType=2")), "20");

    // ---- Movements: the first "+" (shift mesial by 2) on tooth 7.
    tab(&mut h, "Movements");
    h.get_all_by_role_and_label(Role::Button, "+").next().expect("a + button").click();
    h.run_steps(6);
    assert_eq!(one(&format!("SELECT ToothNum,InitialType,Movement FROM toothinitial WHERE PatNum={PAT} AND InitialType=3")), "7|3|2");

    // ---- Planned Appts: the two rows, the second moved up, the first deleted after its question, then Done.
    tab(&mut h, "Planned Appts");
    {
        let c = main(&mut h).chart.as_ref().unwrap();
        assert_eq!(c.tabs.planned_grid.len(), 2);
        assert_eq!(c.tabs.planned_grid[0].cells[2], "Zzfirst");
    }
    main(&mut h).chart.as_mut().unwrap().tabs.planned_sel = [1].into();
    press(&mut h, "Up");
    assert_eq!(one(&format!("SELECT ItemOrderPlanned FROM appointment WHERE AptNum IN ({},{}) ORDER BY AptNum", g.apts[0], g.apts[1])), "2;1");
    assert_eq!(main(&mut h).chart.as_ref().unwrap().tabs.planned_grid[0].cells[2], "Zzsecond");
    main(&mut h).chart.as_mut().unwrap().tabs.planned_sel = [0].into();
    press(&mut h, "Delete");
    assert!(h.query_by_label("Delete planned appointment(s)?").is_some());
    press(&mut h, "OK");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM appointment WHERE AptNum={}", g.apts[1])), "0");
    h.get_by_label("Done (no appointment needed)").click();
    h.run_steps(6);
    press(&mut h, "OK");
    assert_eq!(one(&format!("SELECT PlannedIsDone FROM patient WHERE PatNum={PAT}")), "1");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM appointment WHERE PatNum={PAT}")), "0");

    // ---- Show: Show None empties the progress notes' checkboxes; picking the first chart view restores its settings.
    tab(&mut h, "Show");
    press(&mut h, "Show None");
    assert!(!main(&mut h).chart.as_ref().unwrap().show.tp);
    let first = main(&mut h).chart.as_ref().unwrap().tabs.views.first().map(|v| v.description.clone()).expect("a chart view");
    h.get_all_by_label_contains(&first).next().unwrap().click();
    h.run_steps(6);
    let c = main(&mut h).chart.as_ref().unwrap();
    assert_eq!(c.tabs.view_sel, Some(0));
    assert!(c.show.tp, "the default view shows treatment planned procedures");
}
