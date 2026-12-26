//! Ortho Auto Claims, Move Subscribers, Patient Status Setter and Telephone Numbers on cdtest, with a patient of our
//! own (inserted at the table's counter, named Zztm2) that is removed afterwards with every row the test made.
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
    app.folder = std::env::temp_dir().join("cd-test-tools-more2");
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
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}

/// The fixture patient and the log/signal keys at the start; everything of ours removed on drop.
struct Guard {
    pat: i64,
    log0: i64,
    sig: Vec<i64>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let Ok(mut db) = Db::connect(&settings()) else { return };
        let p = self.pat;
        let _ = db.execute(
            &format!(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.UserNum=1 AND (l.PatNum={p} OR (l.PatNum=0 AND l.LogText IN ('Telephone','Subscriber Move Cancel')))",
                self.log0
            ),
            (),
        );
        for s in &self.sig {
            let _ = db.execute(&format!("DELETE FROM signalod WHERE SignalNum={s}"), ());
        }
        let _ = db.execute(&format!("DELETE FROM patientnote WHERE PatNum={p}"), ());
        let _ = db.execute(&format!("DELETE FROM patient WHERE PatNum={p} AND LName='Zztm2'"), ());
    }
}

#[test]
fn tools_more2_windows() {
    let mut h = started();
    let s = &mut main(&mut h).session;
    let log0 = s.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let mut p = cd_model::Patient { l_name: "Zztm2".into(), f_name: "Ann".into(), pat_status: cd_model::PatientStatus::Archived, hm_phone: "5035551212".into(), wk_phone: "503 555-1313".into(), pri_prov: 1, ..Default::default() };
    s.db.insert(&mut p).unwrap();
    s.db.execute("UPDATE patient SET Guarantor=PatNum WHERE PatNum=?", (p.pat_num,)).unwrap();
    s.db.execute("INSERT INTO patientnote (PatNum,ICEPhone) VALUES (?,'5035551414')", (p.pat_num,)).unwrap();
    let mut g = Guard { pat: p.pat_num, log0, sig: vec![] };
    let pat = p.pat_num;

    // ---- Telephone Numbers on our patient only: the three numbers reformatted, the Carriers signal and the entry.
    let sig0 = one(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod").parse::<i64>().unwrap();
    main(&mut h).session.telephone_reformat_in(Some((&[pat], &[]))).unwrap();
    let sig = one(&mut h, &format!("SELECT MAX(SignalNum) FROM signalod WHERE SignalNum>{sig0} AND IType=1 AND FKey=0")).parse::<i64>().unwrap_or(0);
    g.sig.push(sig);
    assert_eq!(one(&mut h, &format!("SELECT HmPhone,WkPhone FROM patient WHERE PatNum={pat}")), "(503)555-1212|(503)555-1313");
    assert_eq!(one(&mut h, &format!("SELECT ICEPhone FROM patientnote WHERE PatNum={pat}")), "(503)555-1414");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{log0} AND LogText='Telephone'")), "1");
    // The window opens from Misc Tools.
    main(&mut h).tools_more2_open("Telephone Numbers");
    h.run_steps(4);
    assert!(h.query_by_label("Reformat").is_some());
    main(&mut h).tools_more2.telephone = false;

    // ---- Patient Status Setter: Archived patients with nothing since the date; ours to Patient.
    main(&mut h).tools_more2_open("Patient Status Setter");
    h.run_steps(4);
    main(&mut h).tools_more2.status.as_mut().unwrap().from = 2; // Archived
    press(&mut h, "Create List");
    {
        let w = main(&mut h).tools_more2.status.as_mut().unwrap();
        let i = w.rows.iter().position(|r| r.pat_num == pat).expect("our archived patient is listed");
        w.sel = vec![i];
        assert_eq!(w.to_list()[0], cd_model::PatientStatus::Patient);
    }
    press(&mut h, "Run");
    assert!(h.query_by_label_contains("from Archived to Patient").is_some());
    press(&mut h, "Yes");
    h.run_steps(4);
    assert_eq!(one(&mut h, &format!("SELECT PatStatus FROM patient WHERE PatNum={pat}")), "0");
    assert_eq!(
        one(&mut h, &format!("SELECT LogText FROM securitylog WHERE SecurityLogNum>{log0} AND PatNum={pat} AND PermType=24")),
        "Patient status changed from Archived to Patient by the Patient Status Setter tool."
    );
    assert!(main(&mut h).tools_more2.status.as_ref().unwrap().done.as_deref().unwrap().contains(&format!("Patient {pat}: Zztm2, Ann patient status changed from Archived to Patient")));
    press(&mut h, "OK");
    main(&mut h).tools_more2.status = None;

    // ---- Move Subscribers: Save without plans is refused; closing writes the Cancel entry.
    main(&mut h).tools_more2_open("Move Subscribers");
    press(&mut h, "Save");
    assert!(h.query_by_label_contains("Please pick a valid plan to move subscribers from.").is_some());
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    assert!(main(&mut h).tools_more2.mv.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{log0} AND LogText='Subscriber Move Cancel'")), "1");

    // ---- Ortho Auto Claims: cdtest has no outstanding ortho claims; Generate without a selection is refused.
    main(&mut h).tools_more2_open("Ortho Auto Claims");
    h.run_steps(4);
    assert!(main(&mut h).tools_more2.ortho.as_ref().unwrap().rows.iter().all(|r| r.pat_num != pat));
    assert!(h.query_by_label("Generate Claims").is_some());
    press(&mut h, "Generate Claims");
    let m = main(&mut h).tools_more2.msgs.front().cloned().unwrap_or_default();
    assert_eq!(m, "Please select the rows for which you would like to create procedures and claims.");
    main(&mut h).tools_more2.msgs.clear();
    main(&mut h).tools_more2.ortho = None;
    h.run_steps(2);
    drop(g);
}
