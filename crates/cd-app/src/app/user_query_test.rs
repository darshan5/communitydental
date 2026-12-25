//! Reports > User Query and Query Favorites: a query run (human-readable and raw, row numbers), its UserQuery log
//! entries, Export .csv, Print through the test hook, Add To Favorites, a favorite with a SET prompt run through the
//! query variables window, and Delete. Runs on cdtest; puts back what it wrote (log entries with their hashes, the
//! QueryMonitorHasStackTraces preference and signals it added, its Zztest favorites, the export file), also when
//! the test fails part way.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}
fn one(db: &mut Db, sql: &str) -> i64 {
    db.rows(sql, ()).unwrap()[0][0].as_i64()
}
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no {label} button")).scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap().click();
    h.run_steps(4);
}

struct Restore {
    log: i64,
    pref: i64,
    sig: i64,
    export: Option<std::path::PathBuf>,
}
impl Drop for Restore {
    fn drop(&mut self) {
        let mut db = Db::connect(&settings()).unwrap();
        let _ = db.execute(
            &format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > {} AND l.PermType IN (19, 151, 69) AND (l.LogText LIKE '%Zzuqkit%' OR l.LogText = 'User query form accessed.')", self.log),
            (),
        );
        let _ = db.execute(&format!("DELETE FROM userodpref WHERE UserOdPrefNum > {} AND FkeyType = 24", self.pref), ());
        let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum > {} AND IType IN (84, 100) AND FKey = 0", self.sig), ());
        let _ = db.execute("DELETE FROM userquery WHERE Description LIKE 'Zzuqkit%'", ());
        if let Some(p) = &self.export {
            let _ = std::fs::remove_file(p);
        }
        if let Ok(mut hk) = super::printing::HOOK.lock() {
            *hk = None;
        }
    }
}

#[test]
fn user_query_window_and_favorites() {
    let _turn = super::printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut db = Db::connect(&settings()).unwrap();
    db.execute("DELETE FROM userquery WHERE Description LIKE 'Zzuqkit%'", ()).unwrap();
    let mut restore = Restore {
        log: one(&mut db, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
        pref: one(&mut db, "SELECT IFNULL(MAX(UserOdPrefNum),0) FROM userodpref"),
        sig: one(&mut db, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
        export: None,
    };
    db.execute(
        "INSERT INTO userquery (Description,FileName,QueryText,IsReleased,IsPromptSetup,DefaultFormatRaw) VALUES \
         ('Zzuqkit prompt','zzuqkit.txt','SET @num=11;\nSELECT PatNum,LName FROM patient WHERE PatNum=@num /*Zzuqkit*/',1,1,0)",
        (),
    )
    .unwrap();
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-user-query");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 900.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);

    // Reports > User Query: an admin gets the window (and the "accessed" entry).
    main(&mut h).user_query_open().unwrap();
    h.run_steps(3);
    let sql = "SELECT PatNum,LName,PatStatus,PriProv FROM patient WHERE PatNum IN (11,12) ORDER BY PatNum /*Zzuqkit*/";
    main(&mut h).user_query.win.as_mut().unwrap().text = sql.into();
    press(&mut h, "Submit Query");
    {
        let notice = main(&mut h).user_query.notice.clone(); let g = main(&mut h).user_query.win.as_ref().unwrap().grid.clone().expect(&format!("the grid: {notice:?}"));
        assert_eq!(g.row_count, 2);
        assert_eq!(g.columns.iter().map(|c| c.heading.as_str()).collect::<Vec<_>>(), ["PatNum", "LName", "PatStatus", "PriProv"]);
        assert_eq!(g.rows[0].cells, ["Allowed, Allen", "Allowed", "Patient", "DOC1"]);
        assert_eq!(g.rows[0].pat_num.as_deref(), Some("11"));
    }
    h.get_by_label("Row Count: 2");
    // Raw with row numbers: filled again from the same result, logged again.
    h.get_by_label("Raw").click();
    h.run_steps(3);
    h.get_by_label("Show Row Numbers").click();
    h.run_steps(3);
    {
        let g = main(&mut h).user_query.win.as_ref().unwrap().grid.clone().unwrap();
        assert_eq!(g.rows[1].cells, ["2", "12", "Allowed", "0", "1"]);
    }
    let logs = one(&mut db, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {} AND PermType = 19 AND LogText LIKE '%Zzuqkit%'", restore.log));
    assert_eq!(logs, 3, "one entry per fill");
    assert_eq!(one(&mut db, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {} AND PermType = 19 AND LogText = 'User query form accessed.'", restore.log)), 1);

    // Export .csv.
    main(&mut h).user_query.win.as_mut().unwrap().title = "Zzuqkit export".into();
    press(&mut h, "Export .csv");
    let path = main(&mut h).user_query.last_export.clone().expect("exported");
    restore.export = Some(path.clone());
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("#,PatNum,LName,PatStatus,PriProv\r\n1,11,Allowed,0,1\r\n"), "{text:?}");
    assert!(main(&mut h).user_query.notice.as_deref().unwrap_or("").starts_with("File created successfully"));
    press(&mut h, "OK");

    // Print through the test hook: one job, logged under the window's title.
    *super::printing::HOOK.lock().unwrap() = Some(vec![]);
    press(&mut h, "Print");
    let jobs = super::printing::HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].title, "Zzuqkit export printed");
    assert_eq!(one(&mut db, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > {} AND PermType = 69 AND LogText = 'Zzuqkit export printed'", restore.log)), 1);

    // Add To Favorites.
    press(&mut h, "Add To Favorites");
    assert!(main(&mut h).user_query.edit.is_some());
    press(&mut h, "Save");
    assert_eq!(main(&mut h).user_query.notice.as_deref(), Some("Please enter a title first."));
    press(&mut h, "OK");
    main(&mut h).user_query.edit.as_mut().unwrap().q.description = "Zzuqkit saved".into();
    press(&mut h, "Save");
    assert!(main(&mut h).user_query.edit.is_none());
    assert_eq!(one(&mut db, "SELECT COUNT(*) FROM userquery WHERE Description = 'Zzuqkit saved' AND IsPromptSetup = 1"), 1);
    assert_eq!(main(&mut h).user_query.win.as_ref().unwrap().grid_title, "Zzuqkit saved");

    // Favorites: the prompt favorite asks for its variable; the value typed goes into the query that runs.
    press(&mut h, "Favorites");
    main(&mut h).user_query.favs.as_mut().unwrap().search = "zzuqkit prompt".into();
    h.run_steps(3);
    press(&mut h, "OK");
    {
        let p = main(&mut h).user_query.parser.as_mut().expect("the query variables window");
        assert_eq!(p.vars.len(), 1);
        assert_eq!((p.vars[0].variable.as_str(), p.vars[0].value.as_str()), ("@num", "11"));
        p.values[0] = "12".into();
    }
    press(&mut h, "OK");
    {
        let w = main(&mut h).user_query.win.as_ref().unwrap();
        assert!(w.text.starts_with("SET @num=12;"), "{}", w.text);
        assert_eq!(w.title, "Zzuqkit prompt");
        let g = w.grid.clone().unwrap();
        assert_eq!(g.rows.len(), 1);
        assert_eq!(g.rows[0].cells, ["1", "Allowed, Anna", "Allowed"], "row numbers still on, human-readable as the favorite says");
    }
    // The favorite itself is unchanged.
    assert_eq!(one(&mut db, "SELECT COUNT(*) FROM userquery WHERE Description = 'Zzuqkit prompt' AND QueryText LIKE 'SET @num=11;%'"), 1);

    // Delete a favorite after "Delete Item?".
    press(&mut h, "Favorites");
    main(&mut h).user_query.favs.as_mut().unwrap().search = "zzuqkit saved".into();
    h.run_steps(3);
    press(&mut h, "Delete");
    h.get_by_label("Delete Item?");
    press(&mut h, "OK");
    assert_eq!(one(&mut db, "SELECT COUNT(*) FROM userquery WHERE Description = 'Zzuqkit saved'"), 0);
    press(&mut h, "Cancel");
    assert!(main(&mut h).user_query.favs.is_none());
}
