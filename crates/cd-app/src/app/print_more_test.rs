//! Kittest for the print pieces: the recall list's Print List, Run Report (its SQL and the result window) and Single
//! Labels (one Label Text sheet per patient, then No to the after-print question), the supplies needed list and the
//! staff schedule, all through the printing module's test hook. Runs on cdtest with its own patients 9812-9813 and
//! removes everything it made, also when it fails part way.
use super::printing;
use super::shell::Main;
use super::{App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PATS: &str = "9812,9813";
const TITLES: &str = "'Recall list printed','Supplies needed list printed','Staff schedule printed'";

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>, i64);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        Guard::clean(&mut d, max_log);
        d.execute(
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,Birthdate,PriProv,PatStatus,Address,City,State,Zip) VALUES \
             (9812,'Zzpmkit','Ann',9812,'1975-04-04',1,0,'5 Pine St','Salem','OR','97301'),(9813,'Zzpmkit','Ben',9813,'1978-08-08',1,0,'7 Oak Ave','Bend','OR','97701')",
            (),
        )
        .unwrap();
        d.execute(
            "INSERT INTO recall (RecallNum,PatNum,DateDue,DateDueCalc,RecallTypeNum,RecallInterval,DateScheduled,DatePrevious,DisableUntilDate,Note) VALUES \
             (9812,9812,'2027-03-01','2027-03-01',1,393217,'0001-01-01','0001-01-01','0001-01-01',''),(9813,9813,'2027-03-03','2027-03-03',1,393217,'0001-01-01','0001-01-01','0001-01-01','')",
            (),
        )
        .unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        Guard(turn, max_log)
    }

    fn clean(d: &mut cd_db::Db, max_log: i64) {
        for t in ["commlog", "ehrmeasureevent", "patientnote"] {
            d.execute(&format!("DELETE FROM {t} WHERE PatNum IN ({PATS})"), ()).unwrap();
        }
        d.execute(&format!("DELETE FROM recall WHERE RecallNum IN (9812,9813) AND PatNum IN ({PATS})"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum IN ({PATS})"), ()).unwrap();
        let uq = cd_model::EnumPermType::UserQuery.0;
        d.execute(
            &format!(
                "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({PATS}) OR (l.SecurityLogNum>{max_log} AND (l.LogText IN ({TITLES}) OR l.LogText LIKE 'Label Text sheet from % printed' OR (l.PermType={uq} AND l.LogText='')))"
            ),
            (),
        )
        .unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        Guard::clean(&mut db(), self.1);
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-print-more");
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
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn last_job(h: &mut Ui) -> Option<(String, usize, bool)> {
    let _ = h;
    printing::HOOK.lock().unwrap().clone().unwrap().last().map(|j| (j.title.clone(), j.pages, j.landscape))
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
fn choose(h: &mut Ui, recalls: &[i64]) {
    let m = main(h);
    let st = m.recall_list.as_mut().expect("the recall list");
    st.v.filter.date_from = String::new();
    st.v.filter.date_to = String::new();
    st.v.filter.include_reminded = true;
    m.session.recall_list_fill(&mut st.v).unwrap();
    st.selected = st.v.rows.iter().enumerate().filter(|(_, r)| recalls.contains(&r.recall_num)).map(|(i, _)| i).collect();
    assert_eq!(st.selected.len(), recalls.len(), "the recalls are listed");
}

#[test]
fn recall_print_list_report_single_labels_supplies_and_schedule() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).open_recall_list().unwrap();
    h.run_steps(3);
    // Print List: the grid, landscape, "Recall list printed".
    choose(&mut h, &[9812, 9813]);
    press(&mut h, "Print List");
    let job = last_job(&mut h).expect("printed");
    assert_eq!((job.0.as_str(), job.2), ("Recall list printed", true));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND LogText='Recall list printed'", _g.1)), "1");
    // Run Report on the two chosen recalls: the first list chosen, OK, the result in the older query window.
    press(&mut h, "Run Report");
    let sql = {
        let r = main(&mut h).recall_list.as_ref().unwrap().report.as_ref().expect("the report window");
        cd_core::recall_print::rp_recall_sql(&r.sel1, &r.sel2, &[9812, 9813]).unwrap()
    };
    assert!(sql.ends_with("WHERE patient.PatNum=recall.PatNum AND recall.RecallNum IN(9812,9813)"), "{sql}");
    press(&mut h, "OK");
    assert!(h.query_by_label("Human-readable").is_some(), "the result window");
    press(&mut h, "Close");
    assert!(main(&mut h).recall_list.as_ref().unwrap().report.is_none());
    // Single Labels: one Label Text sheet per patient on the single-label printer, then No writes nothing.
    choose(&mut h, &[9812, 9813]);
    let before = printing::HOOK.lock().unwrap().as_ref().unwrap().len();
    press(&mut h, "Single Labels");
    let jobs = printing::HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len() - before, 2, "a label each");
    assert!(jobs.last().unwrap().title.starts_with("Label Text sheet from "), "{}", jobs.last().unwrap().title);
    assert!(h.query_by_label_contains("Did all the labels finish printing correctly?").is_some(), "the after-print question");
    press(&mut h, "No");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM commlog WHERE PatNum IN ({PATS})")), "0");
    main(&mut h).recall_list = None;
    h.run_steps(2);
    // The supplies needed list.
    main(&mut h).open_supplies().unwrap();
    h.run_steps(3);
    press(&mut h, "Print");
    assert_eq!(last_job(&mut h).map(|j| j.0), Some("Supplies needed list printed".to_string()));
    main(&mut h).supplies = None;
    h.run_steps(2);
    // The staff schedule.
    main(&mut h).open_schedule(vec![]).unwrap();
    h.run_steps(3);
    press(&mut h, "Print");
    assert_eq!(last_job(&mut h).map(|j| j.0), Some("Staff schedule printed".to_string()));
}
