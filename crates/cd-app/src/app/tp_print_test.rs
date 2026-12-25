//! Kittest for the Treatment Plan module's Print TP and Preview: a saved plan printed (the printing module's test
//! hook records the job, so nothing reaches a printer; tests that print take turns) with 24.3's log entry and its PDF
//! kept in the Treatment Plans image category, and Preview opening the PDF without keeping anything. Runs on cdtest
//! with its own patient 9742 and saved plan 9742, and removes them with everything the module made (the active plan
//! it audits in, documents, log entries with their hashes), also when it fails.
use super::shell::{Main, Module};
use super::{printing, App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9742;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        Guard::clean(&mut d);
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,Birthdate,PatStatus,PriProv,ClinicNum) VALUES ({PAT},'Zztest','Tpprint',{PAT},'1980-01-02',0,1,0)"), ()).unwrap();
        d.execute(&format!("INSERT INTO treatplan (TreatPlanNum,PatNum,DateTP,Heading,Note,TPStatus,TPType) VALUES (9742,{PAT},'2026-03-04','Zztest Printed Plan','A note.',0,0)"), ()).unwrap();
        d.execute(
            &format!(
                "INSERT INTO proctp (TreatPlanNum,PatNum,ItemOrder,Priority,ToothNumTP,Surf,ProcCode,Descript,FeeAmt,PriInsAmt,SecInsAmt,PatAmt,FeeAllowed,DateTP) VALUES \
                 (9742,{PAT},0,0,'3','O','D2391','Composite',120,0,0,120,-1,'2026-03-04'),(9742,{PAT},1,0,'','','D1110','Prophy',80,0,0,80,-1,'2026-03-04')"
            ),
            (),
        )
        .unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        printing::OPENED.lock().unwrap().clear();
        Guard(turn)
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE FROM treatplanattach WHERE TreatPlanNum IN (SELECT TreatPlanNum FROM treatplan WHERE PatNum={PAT})"), ()).unwrap();
        d.execute(&format!("DELETE FROM proctp WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM treatplan WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM document WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        for f in printing::OPENED.lock().unwrap().drain(..) {
            let _ = std::fs::remove_file(f);
        }
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-tp-print");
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
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

#[test]
fn print_and_preview_treatment_plan() {
    let _g = Guard::new();
    let mut h = started();
    let today = cd_core::format::short_date_raw(chrono::Local::now().date_naive());
    main(&mut h).select_patient_num(PAT).unwrap();
    press(&mut h, "Tx Plan");
    assert_eq!(main(&mut h).module, Module::TreatPlan);
    // Pick the saved plan.
    {
        let m = main(&mut h);
        let v = m.treat_plan.as_mut().expect("the module opened");
        v.selected_plan = v.module.plans.iter().position(|p| p.treat_plan_num == 9742).expect("the saved plan is listed");
        v.fill(&mut m.session).unwrap();
    }
    h.run_steps(2);
    press(&mut h, "Print TP");
    let info = main(&mut h).info.clone();
    let jobs = printing::HOOK.lock().unwrap().clone().unwrap();
    assert_eq!(jobs.len(), 1, "printed once: {info:?}");
    assert_eq!(jobs[0].title, format!("Treatment Plan sheet from {today} printed"));
    assert_eq!(jobs[0].pages, 1);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=69 AND LogText='Treatment Plan sheet from {today} printed'")), "1");
    // The PDF kept in each image category for treatment plans, named as 24.3 names it.
    let docs = one(&mut h, &format!("SELECT GROUP_CONCAT(CONCAT(DocCategory,'|',ImgType,'|',Description=CONCAT('TPArchive',DocNum),'|',FileName=CONCAT('TPArchive',DocNum,'.pdf'))) FROM document WHERE PatNum={PAT}"));
    let cats = one(&mut h, "SELECT GROUP_CONCAT(CONCAT(DefNum,'|0|1|1')) FROM definition WHERE Category=18 AND IsHidden=0 AND ItemValue LIKE '%R%' ORDER BY ItemOrder");
    assert_eq!(docs, cats);
    // Preview opens the PDF and keeps nothing.
    press(&mut h, "Preview");
    let opened = printing::OPENED.lock().unwrap().clone();
    assert_eq!(opened.len(), 1, "{:?}", main(&mut h).info);
    let pdf = std::fs::read(&opened[0]).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    assert_eq!(printing::HOOK.lock().unwrap().as_ref().unwrap().len(), 1, "Preview doesn't print");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM document WHERE PatNum={PAT}")), cats.split(',').count().to_string());
}
