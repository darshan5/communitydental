//! Setup > Fee Schedule Groups and Procedure Codes with groups on cdtest: a group made from two clinics takes the
//! schedule's default fees, a fee typed for the group reaches both clinics, a grouped clinic's fee is refused outside
//! its group, and Reports > Standard Favorites / Unfinalized Payments open. Own rows (Zzfgk names) are removed and the
//! preferences put back, also when the test fails part way.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-fee-groups");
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
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

/// Own rows: the schedule and clinics (by key), their fees and groups, the audit entries naming them; the two
/// preferences as they were.
struct Guard {
    log0: i64,
    prefs: Vec<(String, String)>,
    sched: i64,
    clinics: Vec<i64>,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        // The grid edit's "Fee changed" entries point at the schedule's fees: removed before the fees.
        let _ = d.execute(
            "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=154 AND l.LogText='Fee changed' AND l.FKey IN (SELECT FeeNum FROM fee WHERE FeeSched=?)",
            (self.log0, self.sched),
        );
        if self.sched > 0 {
            let _ = d.execute("DELETE FROM fee WHERE FeeSched=?", (self.sched,));
            let _ = d.execute("DELETE FROM feeschedgroup WHERE FeeSchedNum=?", (self.sched,));
            let _ = d.execute("DELETE FROM feesched WHERE FeeSchedNum=? AND Description='Zzfgk Sched'", (self.sched,));
        }
        for c in &self.clinics {
            let _ = d.execute("DELETE FROM clinic WHERE ClinicNum=? AND Abbr LIKE 'Zzfgk%'", (*c,));
        }
        let _ = d.execute(
            "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.UserNum=1 AND (l.LogText LIKE '%Zzfgk%' OR l.LogText='Fee Schedule Groups' OR l.LogText LIKE 'Procedure: T4528, Fee: %, Fee Schedule: Zzfgk Sched.%')",
            (self.log0,),
        );
        for (n, v) in &self.prefs {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v.as_str(), n.as_str()));
        }
    }
}

#[test]
fn fee_schedule_groups() {
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = Db::connect(&settings()).unwrap();
    let pref = |d: &mut Db, n: &str| d.rows("SELECT ValueString FROM preference WHERE PrefName=?", (n,)).unwrap()[0][0].as_str().to_string();
    let mut g = Guard {
        log0: d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64(),
        prefs: ["ShowFeeSchedGroups", "EasyNoClinics"].iter().map(|n| (n.to_string(), pref(&mut d, n))).collect(),
        sched: 0,
        clinics: vec![],
    };
    d.execute("INSERT INTO feesched (Description,FeeSchedType,ItemOrder,IsHidden,IsGlobal,SecUserNumEntry,SecDateEntry) VALUES ('Zzfgk Sched',0,999,0,0,1,CURDATE())", ()).unwrap();
    g.sched = d.rows("SELECT MAX(FeeSchedNum) FROM feesched WHERE Description='Zzfgk Sched'", ()).unwrap()[0][0].as_i64();
    for n in ["A", "B"] {
        d.execute(&format!("INSERT INTO clinic (Abbr,Description,IsHidden) VALUES ('Zzfgk{n}','Zzfgk Clinic {n}',0)"), ()).unwrap();
        g.clinics.push(d.rows(&format!("SELECT MAX(ClinicNum) FROM clinic WHERE Abbr='Zzfgk{n}'"), ()).unwrap()[0][0].as_i64());
    }
    let (sched, a, b) = (g.sched, g.clinics[0], g.clinics[1]);
    d.execute(&format!("INSERT INTO fee (Amount,OldCode,FeeSched,UseDefaultFee,UseDefaultCov,CodeNum,ClinicNum,ProvNum,SecUserNumEntry,SecDateEntry) VALUES (50,'',{sched},0,0,1,0,0,1,CURDATE())"), ()).unwrap();
    d.execute("UPDATE preference SET ValueString='1' WHERE PrefName='ShowFeeSchedGroups'", ()).unwrap();
    d.execute("UPDATE preference SET ValueString='0' WHERE PrefName='EasyNoClinics'", ()).unwrap();

    let mut h = started();
    // Setup > Fee Schedule Groups: drawn, then Add a group of both clinics with the default fees.
    let v = main(&mut h).session.fee_groups_open().unwrap();
    main(&mut h).fee_groups.view = Some(v);
    h.run_steps(4);
    assert!(h.query_all_by_label("Fee Schedule Groups").count() > 0, "the groups window is drawn");
    let mut e = main(&mut h).session.fee_group_edit_open(None).unwrap();
    assert!(e.scheds.iter().any(|s| s.fee_sched_num == sched));
    assert_eq!(main(&mut h).session.fee_group_edit_move(&mut e, &[a], &[]).unwrap_err().0, "Please select a fee schedule before selecting clinics.");
    e.description = "Zzfgk Group".into();
    main(&mut h).session.fee_group_edit_sched(&mut e, sched).unwrap();
    main(&mut h).session.fee_group_edit_move(&mut e, &[a, b], &[]).unwrap();
    assert!(e.validate().is_none() && e.needs_initial_fees());
    main(&mut h).fee_groups.edit = Some(e.clone());
    h.run_steps(4);
    assert!(h.query_all_by_label("Fee Schedule Group Edit").count() > 0, "the group window is drawn");
    main(&mut h).fee_groups.edit = None;
    let grp = main(&mut h).session.fee_group_save(&mut e, Some(cd_core::fee_groups::InitialFees::Default)).unwrap();
    assert_eq!(grp.clinic_nums, format!("{a},{b}"));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM fee WHERE FeeSched={sched} AND CodeNum=1 AND Amount=50 AND ClinicNum IN ({a},{b})")), "2");
    let copied = one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND LogText LIKE 'Fee Schedule \"Zzfgk Sched\" copied to Fee Schedule \"Zzfgk Sched\", To Clinic \"Zzfgk Clinic _\", Proc Code \"T4528\", Fee \"50\", '", g.log0));
    assert_eq!(copied, "2");

    // Procedure Codes with the group: a fee typed for the group reaches both clinics when the window closes.
    let s = &mut main(&mut h).session;
    let mut v = s.proc_codes_open().unwrap();
    assert!(v.groups_on && v.clinics_on);
    s.proc_codes_set_column(&mut v, 0, cd_core::setup_fees::FeeColumn { fee_sched: sched, prov: 0, clinic: a, ..Default::default() }).unwrap();
    v.cols[0].clinic = a;
    s.proc_codes_fees(&mut v, false).unwrap();
    // Outside the group, clinic A's fee is refused.
    let err = s.proc_codes_edit_fee(&mut v, 1, 0, "61").unwrap_err().0;
    assert_eq!(err, "Fee Schedule: Zzfgk Sched for Clinic: ZzfgkA is part of Fee Schedule Group: Zzfgk Group. The fees must be edited at the group level.");
    s.proc_codes_set_groups(&mut v, 0, true).unwrap();
    assert_eq!(v.group_choices[0].len(), 1);
    assert_eq!(v.col_clinic(0), a);
    assert_eq!(s.proc_codes_edit_fee(&mut v, 1, 0, "62").unwrap(), "62.00");
    s.proc_codes_close(&mut v).unwrap();
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(Amount ORDER BY ClinicNum) FROM fee WHERE FeeSched={sched} AND CodeNum=1 AND ClinicNum IN ({a},{b})")), "62|62".replace('|', ","));

    // Delete the group (Yes): the row goes, the fees stay.
    let e = main(&mut h).session.fee_group_edit_open(Some(grp.clone())).unwrap();
    main(&mut h).session.fee_group_delete(&e).unwrap();
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM feeschedgroup WHERE FeeSchedGroupNum={}", grp.fee_sched_group_num)), "0");
    main(&mut h).session.fee_groups_close().unwrap();
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND LogText='Fee Schedule Groups'", g.log0)), "1");

    // Reports > Standard Favorites (no report marked on cdtest) and Unfinalized Payments open.
    main(&mut h).open_report_favorites().unwrap();
    h.run_steps(4);
    assert!(h.query_all_by_label("Standard Favorites").count() > 0, "the favorites list is drawn");
    main(&mut h).reports = None;
    main(&mut h).open_unfinalized_pay().unwrap();
    h.run_steps(4);
    assert!(h.query_all_by_label("Unfinalized Insurance Payments").count() > 0, "the report window is drawn");
    main(&mut h).reports = None;
    h.run_steps(2);
    drop(h);
    drop(g);
}
