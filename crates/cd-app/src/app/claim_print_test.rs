//! Kittest for printing claims on claim forms: the Edit Claim window's Print and Preview, and Send Claims' Preview,
//! Blank and Print. Nothing reaches a printer: the printing module's test hook records the jobs, and the tests that
//! set it take turns. Runs on cdtest with its own patient 9702 (Zzcpk), plan and claim, and removes them and what
//! printing wrote (etrans, claim tracking, log entries with their hashes), also when it fails part way.
use super::printing;
use super::shell::Main;
use super::{App, Screen};
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9702;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>, i64);

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        Guard::clean(&mut d);
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,Gender,Birthdate,Address,City,State,Zip,PatStatus,PriProv) VALUES ({PAT},'Zzcpk','Pat',{PAT},1,'1990-01-02','1 Main','Salem','OR','97301',0,1)"), ()).unwrap();
        // Explicit keys below the counters and outside 9001-9099, which the estimate fixtures clear by range.
        let (plan, sub) = (8702i64, 8702i64);
        d.execute(&format!("INSERT INTO insplan (PlanNum,GroupName,GroupNum,CarrierNum,ClaimFormNum,PlanType) VALUES ({plan},'ZZCPK','ZK1',9,4,'')"), ()).unwrap();
        d.execute(&format!("INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,SubscriberID,ReleaseInfo,AssignBen) VALUES ({sub},{plan},{PAT},'ZK100',1,1)"), ()).unwrap();
        d.execute(&format!("INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,Relationship,InsSubNum) VALUES (8702,{PAT},1,0,{sub})"), ()).unwrap();
        d.execute(&format!("INSERT INTO procedurelog (PatNum,ProcDate,ProcFee,CodeNum,ToothNum,Surf,ProcStatus,ProvNum,DateEntryC) VALUES ({PAT},'2026-02-10',120,1,'14','MO',2,1,'2026-02-10'),({PAT},'2026-02-10',60,25,'','',2,1,'2026-02-10')"), ()).unwrap();
        d.execute(&format!("INSERT INTO claim (PatNum,DateService,DateSent,ClaimStatus,PlanNum,ProvTreat,ProvBill,ClaimFee,ClaimType,PatRelat,InsSubNum,ClaimForm,SecDateEntry) VALUES ({PAT},'2026-02-10','0001-01-01','W',{plan},1,1,180,'P',0,{sub},0,CURDATE())"), ()).unwrap();
        let claim = d.rows(&format!("SELECT MAX(ClaimNum) FROM claim WHERE PatNum={PAT}"), ()).unwrap()[0][0].as_i64();
        d.execute(
            &format!("INSERT INTO claimproc (ProcNum,ClaimNum,PatNum,ProvNum,FeeBilled,PlanNum,InsSubNum,Status,CodeSent,ProcDate,LineNumber,DateEntry) SELECT p.ProcNum,{claim},{PAT},1,p.ProcFee,{plan},{sub},0,c.ProcCode,p.ProcDate,1,CURDATE() FROM procedurelog p JOIN procedurecode c ON c.CodeNum=p.CodeNum WHERE p.PatNum={PAT}"),
            (),
        )
        .unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        printing::OPENED.lock().unwrap().clear();
        Guard(turn, claim)
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE FROM etrans WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM claimtracking WHERE ClaimNum IN (SELECT ClaimNum FROM claim WHERE PatNum={PAT})"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT}"), ()).unwrap();
        d.execute("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=0 AND l.PermType=69 AND l.LogText IN ('Blank claim printed','Multiple claims printed')", ()).unwrap();
        d.execute(&format!("DELETE FROM claimproc WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM claim WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM procedurelog WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patplan WHERE PatNum={PAT} AND PatPlanNum=8702"), ()).unwrap();
        d.execute(&format!("DELETE FROM inssub WHERE InsSubNum=8702 AND Subscriber={PAT}"), ()).unwrap();
        d.execute("DELETE FROM insplan WHERE PlanNum=8702 AND GroupName='ZZCPK'", ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        printing::OPENED.lock().unwrap().clear();
        let _ = std::fs::remove_file(std::env::temp_dir().join(format!("claim_{}.pdf", self.1)));
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-claim-print");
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
fn jobs() -> Vec<printing::Recorded> {
    printing::HOOK.lock().unwrap().clone().unwrap_or_default()
}
fn one(sql: &str) -> String {
    db().rows(sql, ()).unwrap().first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
}

#[test]
fn claim_print_edit_preview_and_send_claims() {
    let g = Guard::new();
    let claim = g.1;
    let mut h = started();
    // The Edit Claim window's Print: the claim printed, marked sent today, the ClaimPrinted etrans and log entries.
    main(&mut h).edit_claim(claim).unwrap();
    h.run_steps(4);
    press(&mut h, "Print");
    assert!(main(&mut h).claim.is_none(), "the window closes after printing: {:?}", main(&mut h).claim.as_ref().and_then(|w| w.error.clone()));
    let j = jobs();
    assert_eq!(j.len(), 1);
    assert_eq!(j[0].title, "Claim from 2/10/2026 printed");
    assert_eq!(j[0].pages, 1);
    assert_eq!(one(&format!("SELECT ClaimStatus FROM claim WHERE ClaimNum={claim}")), "S");
    assert_eq!(one(&format!("SELECT DateSent=CURDATE() FROM claim WHERE ClaimNum={claim}")), "1");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM etrans WHERE ClaimNum={claim} AND Etype=1")), "1");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND LogText='Claim printed from Claim Edit window.'")), "1");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=69 AND LogText='Claim from 2/10/2026 printed'")), "1");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND LogText='Claim saved for Zzcpk,Pat'")), "1");

    // The Edit Claim window's Preview: logged, the PDF opened; Print in the preview marks the claim printed again.
    main(&mut h).edit_claim(claim).unwrap();
    h.run_steps(4);
    press(&mut h, "Preview");
    assert!(main(&mut h).claim.as_ref().unwrap().preview.is_some(), "{:?}", main(&mut h).claim.as_ref().unwrap().error);
    assert!(printing::OPENED.lock().unwrap().iter().any(|p| p.ends_with(&format!("claim_{claim}.pdf"))));
    assert_eq!(one(&format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND LogText='Claim Previewed for Zzcpk,Pat'")), "1");
    press(&mut h, "Print");
    assert!(main(&mut h).claim.as_ref().unwrap().preview.is_none());
    assert_eq!(jobs().len(), 2);
    assert_eq!(one(&format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND LogText='Claim printed from Claim Preview window.'")), "1");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM etrans WHERE ClaimNum={claim} AND Etype=1")), "2");
    // Cancel asks first, as 24.3's FormClosing does for every claim.
    press(&mut h, "Cancel");
    press(&mut h, "OK");
    assert!(main(&mut h).claim.is_none());

    // Send Claims: back to waiting. Print with nothing chosen asks to print the paper claims (answered Cancel here,
    // so no other claim is touched); Print with the claim chosen prints it and marks it sent; then Blank.
    db().execute(&format!("UPDATE claim SET ClaimStatus='W' WHERE ClaimNum={claim}"), ()).unwrap();
    main(&mut h).open_claims_send().unwrap();
    h.run_steps(4);
    main(&mut h).claims_send.as_mut().unwrap().selected.clear();
    press(&mut h, "Print");
    assert!(h.query_by_label_contains("Print all selected paper claims?").is_some());
    press(&mut h, "Cancel");
    assert_eq!(jobs().len(), 2);
    main(&mut h).claims_send.as_mut().unwrap().selected = vec![claim];
    press(&mut h, "Print");
    let j = jobs();
    assert_eq!(j.last().map(|x| x.title.as_str()), Some("Multiple claims printed"), "{j:?}");
    assert_eq!(one(&format!("SELECT ClaimStatus FROM claim WHERE ClaimNum={claim}")), "S");
    assert_eq!(one(&format!("SELECT COUNT(*) FROM etrans WHERE ClaimNum={claim} AND Etype=1")), "3");
    let before = jobs().len();
    press(&mut h, "Blank");
    let j = jobs();
    assert_eq!(j.len(), before + 1);
    assert_eq!(j.last().unwrap().title, "Blank claim printed");
    assert_eq!(j.last().unwrap().pages, 1);
}
