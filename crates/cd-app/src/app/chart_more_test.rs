//! The Chart module's auto code question (FrmAutoCodeLessIntrusive) on cdtest: a composite code for an anterior
//! tooth typed for a molar asks whether to use the posterior code; Yes charts that code and its fee, No keeps the
//! typed one. The test's own patient (9864) and everything charted for it are removed afterwards, also on failure.
use super::shell::{Main, Module};
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9864;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-chart-more");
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

struct Guard;
impl Guard {
    fn new() -> Guard {
        let g = Guard;
        g.clean();
        Db::connect(&settings())
            .unwrap()
            .execute("INSERT INTO patient (PatNum,LName,FName,Birthdate,PatStatus,Guarantor,PriProv,BillingType) VALUES (?,'Zzchartmore','Kit','1985-04-05',0,?,1,40)", (PAT, PAT))
            .unwrap();
        g
    }
    fn clean(&self) {
        let Ok(mut d) = Db::connect(&settings()) else { return };
        for sql in [
            "DELETE FROM procnote WHERE PatNum = ?",
            "DELETE FROM treatplanattach WHERE ProcNum IN (SELECT ProcNum FROM procedurelog WHERE PatNum = ?)",
            "DELETE FROM treatplan WHERE PatNum = ?",
            "DELETE FROM claimproc WHERE PatNum = ?",
            "DELETE FROM procedurelog WHERE PatNum = ?",
            "DELETE FROM recall WHERE PatNum = ?",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = ?",
            "DELETE FROM patientnote WHERE PatNum = ?",
            "DELETE FROM patient WHERE PatNum = ?",
        ] {
            let _ = d.execute(sql, (PAT,));
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

fn type_code(h: &mut Ui) {
    {
        let c = main(h).chart.as_mut().expect("chart open");
        c.entry.code = "T3512".into();
        c.entry.teeth = vec!["3".into()];
        c.entry.surf = "O".into();
    }
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, "OK").next().expect("the entry OK").click();
    h.run_steps(4);
}

fn codes(d: &mut Db) -> Vec<String> {
    d.rows("SELECT c.ProcCode FROM procedurelog p JOIN procedurecode c USING(CodeNum) WHERE p.PatNum = ? ORDER BY p.ProcNum", (PAT,)).unwrap().iter().map(|r| r[0].as_str().to_string()).collect()
}

#[test]
fn auto_code_question_yes_and_no() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).switch_module(Module::Chart).unwrap();
    h.run_steps(6);
    let mut d = Db::connect(&settings()).unwrap();
    // Yes: the recommended posterior code, with its fee.
    type_code(&mut h);
    assert!(h.query_by_label_contains("T5823").is_some(), "the auto code question shows");
    assert!(codes(&mut d).is_empty(), "nothing is charted before the answer");
    h.get_by_role_and_label(Role::Button, "Yes").click();
    h.run_steps(6);
    assert_eq!(codes(&mut d), vec!["T5823"]);
    let fee = d.rows("SELECT ProcFee FROM procedurelog WHERE PatNum = ?", (PAT,)).unwrap()[0][0].as_f64();
    let expected = d.rows("SELECT f.Amount FROM fee f JOIN procedurecode c USING(CodeNum) WHERE c.ProcCode='T5823' AND f.FeeSched=(SELECT FeeSched FROM provider WHERE ProvNum=1) AND f.ClinicNum=0 AND f.ProvNum=0", ()).unwrap();
    assert_eq!(fee, expected.first().map_or(0.0, |r| r[0].as_f64()));
    // No: the typed code stays.
    type_code(&mut h);
    h.get_by_role_and_label(Role::Button, "No").click();
    h.run_steps(6);
    assert_eq!(codes(&mut d), vec!["T5823", "T3512"]);
    assert!(main(&mut h).chart.as_ref().unwrap().auto_ask.is_none());
}
