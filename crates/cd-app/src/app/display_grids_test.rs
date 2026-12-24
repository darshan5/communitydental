//! Grids that follow Setup > Display Fields: the Treatment Plan module and the group note window show the saved
//! columns, in the saved order, with the saved headings. Runs on cdtest and removes what it adds (also when it fails
//! part way): its display field rows, its test patient with procedures and group note, and their log entries.
use super::shell::Main;
use super::{App, Screen};
use cd_db::Settings;
use cd_model::{DisplayField, DisplayFieldCategory, Patient, PatientStatus, ProcStat, Procedure};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-display-grids");
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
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

/// Removes everything the test added, by key: display fields above the starting maximum, the test patient's rows.
struct Restore {
    max_field: i64,
    max_log: i64,
    pat: i64,
}
impl Drop for Restore {
    fn drop(&mut self) {
        let Ok(mut db) = cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() })
        else {
            return;
        };
        let _ = db.execute("DELETE FROM displayfield WHERE DisplayFieldNum > ? AND Description LIKE 'Zz%'", (self.max_field,));
        let _ = db.execute("DELETE FROM displayfield WHERE DisplayFieldNum > ? AND Category IN (6, 7)", (self.max_field,));
        if self.pat != 0 {
            let p = self.pat;
            let _ = db.execute("DELETE FROM procgroupitem WHERE ProcNum IN (SELECT ProcNum FROM procedurelog WHERE PatNum = ?)", (p,));
            let _ = db.execute("DELETE FROM procnote WHERE PatNum = ?", (p,));
            let _ = db.execute("DELETE FROM procedurelog WHERE PatNum = ?", (p,));
            let _ = db.execute("DELETE FROM patient WHERE PatNum = ?", (p,));
        }
        let _ = db.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > ? AND l.PatNum = ? AND l.PatNum <> 0",
            (self.max_log, self.pat),
        );
    }
}

fn field(cat: DisplayFieldCategory, name: &str, description: &str, width: i32, order: i32) -> DisplayField {
    DisplayField { category: cat, internal_name: name.into(), description: description.into(), column_width: width, item_order: order, ..Default::default() }
}

fn headings(h: &mut Ui, wanted: &[&str]) -> Vec<String> {
    wanted.iter().filter(|w| h.query_by_label(w).is_some()).map(|w| w.to_string()).collect()
}

#[test]
fn grids_follow_display_fields() {
    let mut h = started();
    let (max_field, max_log) = {
        let db = &mut main(&mut h).session.db;
        let mf = db.rows("SELECT IFNULL(MAX(DisplayFieldNum), 0) FROM displayfield", ()).unwrap()[0][0].as_i64();
        let ml = db.rows("SELECT IFNULL(MAX(SecurityLogNum), 0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let existing = db.rows("SELECT COUNT(*) FROM displayfield WHERE Category IN (6, 7)", ()).unwrap()[0][0].as_i64();
        assert_eq!(existing, 0, "cdtest has no saved treatment plan or group note columns to start with");
        (mf, ml)
    };
    let mut restore = Restore { max_field, max_log, pat: 0 };

    // A treatment plan layout: fewer columns, a renamed one, the provider added, in a new order.
    let tp = DisplayFieldCategory::TreatmentPlanModule;
    let gn = DisplayFieldCategory::ProcedureGroupNote;
    {
        let db = &mut main(&mut h).session.db;
        for mut f in [
            field(tp, "Code", "ZzTpCode", 61, 0),
            field(tp, "Description", "", 202, 1),
            field(tp, "Fee", "", 50, 2),
            field(tp, "Prov", "ZzTpProv", 44, 3),
            field(gn, "Proc Code", "ZzGnCode", 62, 0),
            field(gn, "Amount", "ZzGnAmt", 48, 1),
            field(gn, "Date", "", 67, 2),
        ] {
            db.insert(&mut f).unwrap();
        }
    }

    // Treatment Plan module for Zarren, Bob.
    main(&mut h).select_patient_num(21).unwrap();
    h.query_all_by_role_and_label(Role::Button, "Tx Plan").last().unwrap().click();
    h.run_steps(6);
    {
        let v = main(&mut h).treat_plan.as_ref().expect("the module opened");
        let names: Vec<&str> = v.module.fields.iter().map(|f| f.internal_name.as_str()).collect();
        assert_eq!(names, ["Code", "Description", "Fee", "Prov"], "the saved columns, in their order");
        let g = cd_core::treat_plan::rows_grid(&v.module, &v.rows, false, true, true, true);
        let cols: Vec<(&str, f32)> = g.columns.iter().map(|c| (c.heading.as_str(), c.width)).collect();
        assert_eq!(cols, [("ZzTpCode", 61.0), ("Description", 202.0), ("Fee", 50.0), ("ZzTpProv", 44.0)]);
        let proc_row = g.rows.iter().position(|r| r.key != 0).expect("a procedure row");
        let r = &v.rows[proc_row];
        assert_eq!(g.rows[proc_row].cells[0].text, r.code, "the code is in the first column");
        let abbr = v.module.prov_abbrs.get(&r.prov_num).cloned().unwrap_or_default();
        assert_eq!(g.rows[proc_row].cells[3].text, abbr, "the provider's abbreviation");
        // Fees off: the Fee column goes, as 24.3's check box does.
        let g = cd_core::treat_plan::rows_grid(&v.module, &v.rows, false, false, false, false);
        assert_eq!(g.columns.iter().map(|c| c.heading.as_str()).collect::<Vec<_>>(), ["ZzTpCode", "Description", "ZzTpProv"]);
    }
    assert_eq!(headings(&mut h, &["ZzTpCode", "ZzTpProv"]), ["ZzTpCode", "ZzTpProv"], "the grid shows the saved headings");
    assert!(h.query_by_label("Tth").is_none(), "a column left out is not shown");

    // The group note window, for two completed procedures of a test patient.
    let (p1, p2) = {
        let s = &mut main(&mut h).session;
        let mut pat = Patient { l_name: "Zztest".into(), f_name: "Dispgrid".into(), pat_status: PatientStatus::Patient, pri_prov: 1, ..Default::default() };
        s.db.insert(&mut pat).unwrap();
        s.db.execute("UPDATE patient SET Guarantor = PatNum WHERE PatNum = ?", (pat.pat_num,)).unwrap();
        restore.pat = pat.pat_num;
        let today = s.today();
        let mut nums = vec![];
        for fee in [81.5, 42.0] {
            let mut p = Procedure { pat_num: pat.pat_num, code_num: 33, proc_status: ProcStat::C, proc_date: today, date_entry_c: today, prov_num: 1, proc_fee: fee, unit_qty: 1, ..Default::default() };
            s.db.insert(&mut p).unwrap();
            nums.push(p.proc_num);
        }
        (nums[0], nums[1])
    };
    let pat = restore.pat;
    let view = main(&mut h).session.group_note_create(pat, &[p1, p2]).unwrap();
    {
        let cols: Vec<(&str, f32)> = view.grid.columns.iter().map(|c| (c.heading.as_str(), c.width)).collect();
        assert_eq!(cols, [("ZzGnCode", 62.0), ("ZzGnAmt", 48.0), ("Date", 67.0)]);
        let cells: Vec<Vec<String>> = view.grid.rows.iter().map(|r| r.cells.iter().map(|c| c.text.clone()).collect()).collect();
        let date = cd_core::format::short_date(main(&mut h).session.today());
        assert_eq!(cells, [vec!["T6357".to_string(), "81.50".into(), date.clone()], vec!["T6357".into(), "42.00".into(), date]]);
    }
    main(&mut h).open_group_note(view);
    h.run_steps(6);
    assert_eq!(headings(&mut h, &["ZzGnCode", "ZzGnAmt"]), ["ZzGnCode", "ZzGnAmt"], "the window's grid shows the saved headings");
    assert!(h.query_by_label("81.50").is_some(), "the fee is in the grid");
    main(&mut h).group_note = None;
    h.run_steps(2);
    drop(h);
    drop(restore);

    // Everything is back: no test display fields, no test patient.
    let mut db = cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    assert_eq!(db.rows("SELECT COUNT(*) FROM displayfield WHERE DisplayFieldNum > ?", (max_field,)).unwrap()[0][0].as_i64(), 0);
    assert_eq!(db.rows("SELECT COUNT(*) FROM procedurelog WHERE PatNum = ?", (pat,)).unwrap()[0][0].as_i64(), 0);
}
