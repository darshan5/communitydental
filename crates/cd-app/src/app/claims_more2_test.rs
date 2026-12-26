//! The claims leftovers on cdtest with rows of our own (patient "Zzclkit", a received claim with an unattached paid
//! line on the first plan with a carrier, a partial insurance check): the batch window's EOB Scanned box and its EOB window (import, list,
//! delete), the carrier picker, the attach after an outstanding claim's window closes with OK, the check window's
//! Payment Group box, and the claim window's insurance payments grid. Everything added is removed afterwards, also when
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
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-claims-more2");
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
fn press(h: &mut Ui, label: &str) {
    h.run_steps(8);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(6);
}
fn shows(h: &Ui, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

struct Guard {
    pat: i64,
    claim: i64,
    check: i64,
    max_log: i64,
    file: std::path::PathBuf,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            format!("DELETE FROM eobattach WHERE ClaimPaymentNum = {}", self.check),
            format!("DELETE FROM claimproc WHERE ClaimNum = {}", self.claim),
            format!("DELETE FROM claim WHERE ClaimNum = {}", self.claim),
            format!("DELETE FROM claimpayment WHERE ClaimPaymentNum = {}", self.check),
            format!("DELETE FROM patient WHERE PatNum = {}", self.pat),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > {} AND (l.PatNum = {} OR l.LogText LIKE '%Zzclkit%')", self.max_log, self.pat),
        ] {
            let _ = d.execute(&sql, ());
        }
        let _ = std::fs::remove_file(&self.file);
    }
}

fn setup() -> Guard {
    let mut d = Db::connect(&settings()).unwrap();
    let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    d.execute("INSERT INTO patient (LName,FName,PatStatus,Guarantor,PriProv) VALUES ('Zzclkit','Ann',0,0,1)", ()).unwrap();
    let pat = d.rows("SELECT MAX(PatNum) FROM patient WHERE LName='Zzclkit'", ()).unwrap()[0][0].as_i64();
    d.execute("UPDATE patient SET Guarantor = PatNum WHERE PatNum = ?", (pat,)).unwrap();
    let plan = d.rows("SELECT insplan.PlanNum FROM insplan JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum ORDER BY insplan.PlanNum LIMIT 1", ()).unwrap()[0][0].as_i64();
    d.execute("INSERT INTO claim (PatNum,DateService,PlanNum,ClaimStatus,ClaimFee,InsPayAmt,ProvTreat,ClaimType,ClaimIdentifier) VALUES (?, '2026-12-01', ?, 'R', 100, 20, 1, 'P', 'ZZCLKIT')", (pat, plan)).unwrap();
    let claim = d.rows("SELECT MAX(ClaimNum) FROM claim WHERE PatNum = ?", (pat,)).unwrap()[0][0].as_i64();
    d.execute("INSERT INTO claimproc (ClaimNum,PatNum,PlanNum,Status,InsPayAmt,FeeBilled,ProvNum,ProcDate,DateCP,ClaimPaymentNum) VALUES (?, ?, ?, 1, 20, 100, 1, '2026-12-01', '2026-12-01', 0)", (claim, pat, plan)).unwrap();
    d.execute("INSERT INTO claimpayment (CheckDate,CheckAmt,CheckNum,CarrierName,Note,IsPartial,SecDateEntry) VALUES ('2026-12-20', 20, 'zzclkit', 'Zzclkit Carrier', '', 1, CURDATE())", ()).unwrap();
    let check = d.rows("SELECT MAX(ClaimPaymentNum) FROM claimpayment WHERE CheckNum = 'zzclkit'", ()).unwrap()[0][0].as_i64();
    // A 1x1 PNG to import as the EOB.
    let file = std::env::temp_dir().join("zzclkit_eob.png");
    let png: [u8; 69] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0x90, 0x77, 0x53, 0xDE, 0, 0, 0, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0, 0, 0x03, 0x01, 0x01, 0, 0x18, 0xDD, 0x8D, 0xB0, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    std::fs::write(&file, png).unwrap();
    Guard { pat, claim, check, max_log, file }
}

#[test]
fn batch_eob_carrier_attach_and_claim_checks() {
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = setup();
    let mut h = started();
    let carrier = {
        let m = main(&mut h);
        m.session.db.rows("SELECT carrier.CarrierName FROM insplan JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum WHERE insplan.PlanNum = (SELECT PlanNum FROM claim WHERE ClaimNum = ?)", (g.claim,)).unwrap()[0][0].as_str()
    };
    // The batch window for our check, its outstanding grid narrowed to our patient.
    {
        let m = main(&mut h);
        let cp = m.session.db.select_one::<cd_model::ClaimPayment>(g.check).unwrap().unwrap();
        let mut w = super::manage::BatchWin::for_test(cp);
        w.carrier = carrier.clone();
        w.name = "Zzclkit".into();
        w.reload_for_test(&mut m.session);
        m.batch_ins = Some(Box::new(super::manage::BatchState { batch: Some(w), ..Default::default() }));
    }
    h.run_steps(8);
    assert!(shows(&h, "EOB Scanned: No"));
    press(&mut h, "Scan EOB");
    assert!(main(&mut h).batch_ins.as_ref().unwrap().batch.as_ref().unwrap().eob.is_some(), "the EOB window");
    {
        let m = main(&mut h);
        let file = g.file.to_string_lossy().into_owned();
        let s = &mut m.session;
        let w = m.batch_ins.as_mut().unwrap().batch.as_mut().unwrap().eob.as_mut().unwrap();
        w.import(s, &[file]);
        assert_eq!(w.rows.len(), 1, "one EOB listed");
        assert!(w.rows[0].file_name.ends_with(".png"));
        assert!(!w.rows[0].raw_base64.is_empty() || m.session.db.pref("AtoZfolderUsed").unwrap().as_deref() == Some("1"));
    }
    // The window's Close (as butView_Click goes on: the box and the grids read again).
    {
        let m = main(&mut h);
        let s = &mut m.session;
        let _ = s;
        let _ = m;
    }
    h.run_steps(8);
    press(&mut h, "Close");
    h.run_steps(4);
    {
        let m = main(&mut h);
        let s = &mut m.session;
        let w = m.batch_ins.as_mut().unwrap().batch.as_mut().unwrap();
        assert!(w.eob.is_none(), "Close shut the EOB window");
        w.reload_for_test(s);
        assert!(w.eob_scanned, "EobAttaches.Exists after the window");
    }
    h.run_steps(8);
    assert!(shows(&h, "EOB Scanned: Yes"));
    assert!(h.query_by_label("View EOB").is_some());
    // Delete it again ("Delete EOB?" answered OK).
    press(&mut h, "View EOB");
    {
        let m = main(&mut h);
        let s = &mut m.session;
        let w = m.batch_ins.as_mut().unwrap().batch.as_mut().unwrap();
        let e = w.eob.as_mut().expect("the EOB window opened from View EOB");
        assert_eq!(e.rows.len(), 1);
        e.delete_selected(s);
        assert!(e.rows.is_empty());
        w.eob = None;
        w.reload_for_test(s);
    }
    h.run_steps(8);
    assert!(shows(&h, "EOB Scanned: No"));
    assert_eq!(main(&mut h).session.db.rows("SELECT COUNT(*) FROM eobattach WHERE ClaimPaymentNum = ?", (g.check,)).unwrap()[0][0].as_i64(), 0);
    // The carrier picker opens and Cancel leaves the box.
    press(&mut h, "...");
    assert!(shows(&h, "Carrier Name"));
    press(&mut h, "Cancel");
    // An outstanding claim's window closed with OK: its paid line is attached at the next row.
    {
        let m = main(&mut h);
        let w = m.batch_ins.as_mut().unwrap().batch.as_mut().unwrap();
        assert!(w.outstanding.iter().any(|c| c.claim_num == g.claim), "our claim is outstanding");
        w.pending_claim = Some(g.claim);
        w.edit_ok = true;
        w.edit_done = true;
    }
    h.run_steps(8);
    let row = main(&mut h).session.db.rows("SELECT ClaimPaymentNum, PaymentRow FROM claimproc WHERE ClaimNum = ?", (g.claim,)).unwrap();
    assert_eq!((row[0][0].as_i64(), row[0][1].as_i64()), (g.check, 1));
    // The check window shows its Payment Group box.
    {
        let m = main(&mut h);
        let c = m.session.check_open(g.check, cd_core::claims::CheckMode::Edit).unwrap();
        let f = m.session.check_fields(&c);
        m.batch_ins.as_mut().unwrap().check = Some((c, f));
    }
    h.run_steps(8);
    assert!(shows(&h, "Payment Group"));
    press(&mut h, "Cancel");
    main(&mut h).batch_ins = None;
    h.run_steps(4);
    // The claim window lists the check in its insurance payments grid.
    main(&mut h).edit_claim(g.claim).unwrap();
    h.run_steps(10);
    assert!(shows(&h, "zzclkit"), "the check number in the claim's payments grid");
    main(&mut h).claim = None;
    h.run_steps(2);
}
