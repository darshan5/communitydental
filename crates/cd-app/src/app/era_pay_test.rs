//! Entering a payment from an ERA, on a test patient of our own (9857) with a sent claim (9857) of two procedures: an
//! 835 paying it is imported; in the ERA window double-clicking the claim opens the payment window with the ERA's
//! amounts, Save receives the claim; Batch then makes the insurance check from the ERA and opens the check window. A
//! second 835 holding two EOBs asks which to open. Everything the test adds is removed afterwards, also on failure.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9857;
const CLAIM: i64 = 9857;
const PAYER: &str = "ZZERAPAY PAYER";

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-era-pay");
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
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(6);
}

fn era_text(control: &str, eobs: usize) -> String {
    let isa = ["ISA", "00", "          ", "00", "          ", "ZZ", "PAYERSENDER    ", "ZZ", "OFFICERECV     ", "261224", "1000", "^", "00501", control, "0", "P", ":"].join("*") + "~";
    let mut s = isa + "GS*HP*PAYER*OFFICE*20261224*1000*1*X*005010X221A1~";
    for k in 0..eobs {
        s += &format!(
            "ST*835*{:04}~BPR*I*150*C*CHK************20261220~TRN*1*ZZEPCHK{k}*1999999999~DTM*405*20261220~N1*PR*{PAYER}~N3*PO BOX 1~N4*CHICAGO*IL*60677~N1*PE*COMMUNITY DENTAL TEST*XX*1234567893~LX*1~\
CLP*{PAT}/{CLAIM}*1*220*150*30*12*ZZEPPCN*11*1~NM1*QC*1*ZZERAKIT*ERIN****MI*ZZ9807~DTM*232*20261201~DTM*233*20261201~AMT*AU*220~\
SVC*AD:T4528*100*70**1~DTM*472*20261201~CAS*PR*1*10~CAS*CO*45*20~REF*6R*x995957/1/12~AMT*B6*80~\
SVC*AD:T4538*120*80**1~DTM*472*20261201~CAS*PR*2*20~CAS*CO*45*20~REF*6R*x995958/1/12~AMT*B6*100~SE*20*{:04}~",
            k + 1,
            k + 1
        );
    }
    s + "GE*1*1~IEA*1*" + control + "~"
}

struct Guard {
    max_log: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let g = Guard { max_log };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17",
            "UPDATE kp SET PatNum=9857,Guarantor=9857,LName='Zzerakit',FName='Erin',SuperFamily=0,ClinicNum=0",
            "INSERT INTO patient SELECT * FROM kp",
            "CREATE TEMPORARY TABLE ks AS SELECT * FROM inssub WHERE InsSubNum=7",
            "UPDATE ks SET InsSubNum=9807,PlanNum=12,Subscriber=9857,SubscriberID='ZZ9807'",
            "INSERT INTO inssub SELECT * FROM ks",
            "CREATE TEMPORARY TABLE kpp AS SELECT * FROM patplan WHERE PatPlanNum=20",
            "UPDATE kpp SET PatPlanNum=9807,PatNum=9857,Ordinal=1,Relationship=0,InsSubNum=9807",
            "INSERT INTO patplan SELECT * FROM kpp",
            "CREATE TEMPORARY TABLE kpr AS SELECT * FROM procedurelog WHERE ProcNum=21",
            "UPDATE kpr SET ProcNum=995957,PatNum=9857,CodeNum=1,ProcFee=100,ProcStatus=2,ProcDate='2026-12-01',ToothNum='3',Surf='',AptNum=0,PlannedAptNum=0,ProvNum=1,ClinicNum=0",
            "INSERT INTO procedurelog SELECT * FROM kpr",
            "UPDATE kpr SET ProcNum=995958,CodeNum=2,ProcFee=120,ToothNum='14'",
            "INSERT INTO procedurelog SELECT * FROM kpr",
            "CREATE TEMPORARY TABLE kcl AS SELECT * FROM claim WHERE ClaimNum=4",
            "UPDATE kcl SET ClaimNum=9857,PatNum=9857,PlanNum=12,InsSubNum=9807,PlanNum2=0,InsSubNum2=0,ClaimStatus='S',ClaimType='P',DateService='2026-12-01',DateSent='2026-12-05',DateReceived='0001-01-01',ClaimFee=220,InsPayEst=180,InsPayAmt=0,DedApplied=0,WriteOff=0,ClaimIdentifier='9857/9857',ProvTreat=1,ProvBill=1,ClinicNum=0,PatRelat=0,MedType=0",
            "INSERT INTO claim SELECT * FROM kcl",
            "CREATE TEMPORARY TABLE kc AS SELECT * FROM claimproc WHERE ClaimProcNum=16",
            "UPDATE kc SET ClaimProcNum=998977,ProcNum=995957,ClaimNum=9857,PatNum=9857,PlanNum=12,InsSubNum=9807,Status=0,NoBillIns=0,ProcDate='2026-12-01',DateCP='2026-12-05',ProvNum=1,ClinicNum=0,ClaimPaymentNum=0,FeeBilled=100,InsPayEst=80,InsPayAmt=0,DedApplied=0,WriteOff=0,AllowedOverride=-1,CodeSent='T4528',LineNumber=1,PayPlanNum=0,IsTransfer=0,Remarks='',ClaimAdjReasonCodes=''",
            "INSERT INTO claimproc SELECT * FROM kc",
            "UPDATE kc SET ClaimProcNum=998978,ProcNum=995958,FeeBilled=120,InsPayEst=100,CodeSent='T4538',LineNumber=2",
            "INSERT INTO claimproc SELECT * FROM kc",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE m FROM etransmessagetext m JOIN etrans e ON e.EtransMessageTextNum=m.EtransMessageTextNum WHERE e.CarrierNameRaw='ZZERAPAY PAYER'",
            "DELETE a FROM etrans835attach a JOIN etrans e ON e.EtransNum=a.EtransNum WHERE e.CarrierNameRaw='ZZERAPAY PAYER'",
            "DELETE x FROM etrans835 x JOIN etrans e ON e.EtransNum=x.EtransNum WHERE e.CarrierNameRaw='ZZERAPAY PAYER'",
            "DELETE FROM etrans WHERE CarrierNameRaw='ZZERAPAY PAYER'",
            "DELETE FROM etrans835attach WHERE ClaimNum=9857",
            "DELETE FROM claimsnapshot WHERE ProcNum IN (995957,995958)",
            "DELETE FROM claimtracking WHERE ClaimNum=9857",
            "DELETE FROM insbluebook WHERE ClaimNum=9857",
            "DELETE FROM deposit WHERE DepositNum IN (SELECT DepositNum FROM claimpayment WHERE CheckNum LIKE 'ZZEPCHK%') AND DepositNum>0",
            "DELETE FROM claimpayment WHERE CheckNum LIKE 'ZZEPCHK%'",
            "DELETE FROM paysplit WHERE PatNum=9857",
            "DELETE FROM payment WHERE PatNum=9857",
            "DELETE FROM claimproc WHERE PatNum=9857",
            "DELETE FROM claim WHERE PatNum=9857",
            "DELETE FROM procedurelog WHERE PatNum=9857",
            "DELETE FROM patplan WHERE PatNum=9857",
            "DELETE FROM inssub WHERE InsSubNum=9807",
            "DELETE FROM patientnote WHERE PatNum=9857",
            "DELETE FROM patient WHERE PatNum=9857",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9857",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute(
            &format!(
                "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.PatNum=0 AND (l.LogText LIKE 'ERA %' OR l.LogText LIKE '%ZZERAPAY PAYER%' OR l.LogText LIKE '%ZZEPCHK%')",
                self.max_log
            ),
            (),
        );
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn era_payment_entry() {
    let _g = Guard::new();
    let mut h = started();
    let etrans_num = {
        let s = &mut main(&mut h).session;
        let now = s.db.now().unwrap();
        s.era_process_incoming_report(now, 2, &era_text("000000771", 1)).unwrap();
        s.db.rows("SELECT MAX(EtransNum) FROM etrans WHERE CarrierNameRaw=?", (PAYER,)).unwrap()[0][0].as_i64()
    };
    assert!(etrans_num > 0, "the ERA was imported");
    main(&mut h).open_eras().unwrap();
    h.run_steps(4);
    // The ERA window, and the claim double-clicked (the same steps the grid's double-click takes).
    {
        let m = main(&mut h);
        let mut v = m.session.era_view_open(etrans_num).unwrap();
        assert_eq!(v.era.claims[0].claim_num, CLAIM);
        let (o, notice) = m.session.era_claim_open(&mut v, 0).unwrap();
        assert!(notice.is_none());
        let cd_core::era_pay::EraClaimOpen::Pay { claim_num, supplemental, pay_plans, .. } = o else { panic!("the payment window should open: {o:?}") };
        assert_eq!((claim_num, supplemental, pay_plans.len()), (CLAIM, false, 0));
        let mut vs = super::eras::EraViewState::new(v, vec![0]);
        vs.start_pay(&mut m.session, 0, CLAIM, 0).unwrap();
        let w = vs.pay.as_ref().unwrap();
        assert_eq!(w.p.cells[0][..4], ["10.00".to_string(), "80.00".into(), "70.00".into(), "20.00".into()]);
        assert_eq!(w.p.cells[1][..4], ["0.00".to_string(), "100.00".into(), "80.00".into(), "20.00".into()]);
        m.eras.as_mut().unwrap().view = Some(vs);
    }
    h.run_steps(4);
    h.get_by_label("Deductible");
    // The remarks the ERA sent are editable before Save.
    main(&mut h).eras.as_mut().unwrap().view.as_mut().unwrap().pay.as_mut().unwrap().p.cells[1][4] = "Checked by kit".into();
    press(&mut h, "Save");
    // Plan 12 has an allowed fee schedule: the allowed amounts are not saved to it.
    {
        let w = main(&mut h).eras.as_ref().unwrap().view.as_ref().unwrap().pay.as_ref().map(|w| (w.ask.clone(), w.error.clone()));
        assert!(matches!(w, Some((Some(super::eras::PayAsk::Allowed(_)), None))), "the allowed fee question");
    }
    press(&mut h, "No");
    {
        let m = main(&mut h);
        let st = m.eras.as_ref().unwrap();
        assert!(st.notice.is_none(), "{:?}", st.notice);
        let vs = st.view.as_ref().unwrap();
        assert!(vs.pay.is_none(), "the payment window closed: {:?}", vs.pay.as_ref().and_then(|w| w.error.clone()));
        let c = m.session.db.rows("SELECT ClaimStatus,InsPayAmt,DedApplied,WriteOff FROM claim WHERE ClaimNum=?", (CLAIM,)).unwrap();
        assert_eq!(c[0][0].as_str(), "R".to_string());
        assert_eq!((c[0][1].as_f64(), c[0][2].as_f64(), c[0][3].as_f64()), (150.0, 10.0, 40.0));
        let r = m.session.db.rows("SELECT Status,InsPayAmt,Remarks FROM claimproc WHERE ClaimProcNum=998978", ()).unwrap();
        assert_eq!((r[0][0].as_i64(), r[0][1].as_f64(), r[0][2].as_str()), (1, 80.0, "Checked by kit".to_string()));
        let n = m.session.db.rows("SELECT COUNT(*) FROM securitylog WHERE PatNum=? AND LogText LIKE '%(Payment from ERA)%'", (PAT,)).unwrap()[0][0].as_i64();
        assert_eq!(n, 2, "an audit entry for each procedure");
    }
    // Batch: the check from the ERA (amount and check number), then the check window over a hidden claim window.
    press(&mut h, "Batch");
    {
        let m = main(&mut h);
        let st = m.eras.as_ref().unwrap();
        assert!(st.notice.is_none(), "{:?}", st.notice);
        assert!(st.view.is_none(), "the ERA window closed after Batch");
        let w = m.claim.as_ref().expect("the check window opened");
        assert!(w.close_after_check);
        let (c, _, _) = w.check.as_ref().unwrap();
        assert_eq!((c.payment.check_amt, c.payment.check_num.as_str()), (150.0, "ZZEPCHK0"));
        let n = m.session.db.rows("SELECT COUNT(*) FROM claimproc WHERE ClaimNum=? AND ClaimPaymentNum=?", (CLAIM, c.payment.claim_payment_num)).unwrap()[0][0].as_i64();
        assert_eq!(n, 2, "the claim's procedures are attached to the check");
    }
    main(&mut h).claim = None;
    // An 835 holding two EOBs: imported as one row per EOB; a row without its EOB saved (as older rows are) asks which
    // EOB to open, and the one picked opens.
    let etrans2 = {
        let s = &mut main(&mut h).session;
        let now = s.db.now().unwrap();
        s.era_process_incoming_report(now, 2, &era_text("000000772", 2)).unwrap();
        let n = s.db.rows("SELECT MIN(EtransNum) FROM etrans WHERE CarrierNameRaw=? AND EtransNum>?", (PAYER, etrans_num)).unwrap()[0][0].as_i64();
        s.db.execute("UPDATE etrans SET TranSetId835='' WHERE EtransNum=?", (n,)).unwrap();
        n
    };
    {
        let m = main(&mut h);
        assert!(m.session.era_view_open(etrans2).is_err(), "no EOB chosen");
        let ids = m.session.era_eob_choices(etrans2).unwrap().expect("two EOBs to pick from");
        assert_eq!(ids, vec!["0001".to_string(), "0002".into()]);
        m.eras.as_mut().unwrap().pick_eob = Some((etrans2, ids, Some(1)));
    }
    h.run_steps(4);
    h.get_by_label("Pick EOB");
    press(&mut h, "Close");
    assert!(main(&mut h).eras.as_ref().unwrap().pick_eob.is_none());
    let v = main(&mut h).session.era_view_open_eob(etrans2, Some("0002")).unwrap();
    assert_eq!(v.era.trans_ref_num, "ZZEPCHK1", "the second EOB");
    main(&mut h).eras = None;
}
