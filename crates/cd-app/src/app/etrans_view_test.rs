//! The electronic transaction windows: a sent claim with its acknowledgement opened from Send Claims' history (Save
//! writes both notes), a 277 claim status report (its grid), and the claim window's custom tracking history with Add
//! (the status window, its "must specify" refusal, and the entry saved). On a test patient of our own (9858) with a
//! claim, two transactions, a 277, and a tracking status and error code of our own; all removed afterwards, also on
//! failure.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

const R277: &str = "ISA*00*          *00*          *ZZ*810624427      *ZZ*133052274      *061231*0756*^*00501*000000017*0*T*:~GS*HN*810624427*133052274*20061231*0756*17*X*005010X214~ST*277*0002*005010X214~BHT*0085*08*277X2140002*20060201*0405*TH~HL*1**20*1~NM1*PR*2*ZZ PAYER*****PI*1~TRN*1*X~DTP*050*D8*20261221~DTP*009*D8*20261222~HL*2*1*21*1~NM1*41*2*OFFICE*****46*X~TRN*2*0~STC*A1:19*20261221*WQ*10~QTY*90*1~AMT*YU*150~HL*3*2*19*1~NM1*85*2*PROV*****XX*1~TRN*1*0~HL*4*3*PT~NM1*QC*1*ZZETV*ANN****MI*SUB9858~TRN*2*ZZETV9858~STC*A2:20*20261221*U*150~DTP*472*D8*20261210~SE*20*0002~GE*1*17~IEA*1*000000017~";

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-etrans-view");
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
    h.run_steps(10);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(d: &mut Db, sql: &str) -> String {
    d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

struct Guard;
impl Guard {
    fn new() -> Guard {
        Guard.clean();
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES (9858,'Zzetv','Ann',9858,0,1,0,'1980-01-01')".to_string(),
            "INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,SubscriberID,DateEffective,DateTerm,ReleaseInfo,AssignBen,SubscNote) VALUES (8858,12,9858,'SUB9858','0001-01-01','0001-01-01',1,1,'')".to_string(),
            "INSERT INTO claim (ClaimNum,PatNum,DateService,DateSent,ClaimStatus,PlanNum,InsSubNum,ClaimFee,ClaimIdentifier,ClaimType,ProvTreat,ProvBill,CustomTracking) VALUES (9858,9858,'2026-12-10','2026-12-20','S',12,8858,150,'ZZETV9858','P',1,1,0)".to_string(),
            "INSERT INTO etransmessagetext (EtransMessageTextNum,MessageText) VALUES (9858,'ISA*claim text~'),(9859,'ISA*997 ack~')".to_string(),
            format!("INSERT INTO etransmessagetext (EtransMessageTextNum,MessageText) VALUES (9857,'{R277}')"),
            "INSERT INTO etrans (EtransNum,DateTimeTrans,ClearingHouseNum,Etype,ClaimNum,PatNum,EtransMessageTextNum,BatchNumber,TransSetNum,AckCode,Note,AckEtransNum,UserNum) VALUES \
             (9858,'2026-12-21 08:30:00',1,0,9858,9858,9858,8,2,'A','zz sent',9859,1),\
             (9859,'2026-12-21 09:15:00',1,21,0,0,9859,8,0,'','zz ack',0,1),\
             (9857,'2026-12-22 09:15:00',1,22,0,0,9857,0,0,'','',0,1)"
                .to_string(),
            "INSERT INTO definition (DefNum,Category,ItemOrder,ItemName,ItemValue,ItemColor,IsHidden) VALUES (9858,31,91,'Zzetv Track','',0,0),(9859,43,91,'ZZETV','Zz error desc',0,0)".to_string(),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        Guard
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM claimtracking WHERE ClaimNum=9858",
            "DELETE FROM etrans WHERE EtransNum IN (9857,9858,9859)",
            "DELETE FROM etransmessagetext WHERE EtransMessageTextNum IN (9857,9858,9859)",
            "DELETE FROM claim WHERE ClaimNum=9858",
            "DELETE FROM inssub WHERE InsSubNum=8858",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9858",
            "DELETE FROM patientnote WHERE PatNum=9858",
            "DELETE FROM patient WHERE PatNum=9858",
            "DELETE FROM definition WHERE DefNum IN (9858,9859)",
        ] {
            let _ = d.execute(sql, ());
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn etrans_history_277_and_claim_tracking() {
    let _g = Guard::new();
    let mut h = started();
    let mut d = Db::connect(&settings()).unwrap();
    // Send Claims' history over the fixture's days.
    main(&mut h).open_claims_send().unwrap();
    {
        let m = main(&mut h);
        let st = m.claims_send.as_mut().unwrap();
        st.v.hist_from = "12/20/2026".into();
        st.v.hist_to = "12/22/2026".into();
        m.session.claims_send_history(&mut st.v).unwrap();
    }
    h.run_steps(3);
    let rows: Vec<(i64, i64)> = main(&mut h).claims_send.as_ref().unwrap().v.history.iter().enumerate().map(|(i, r)| (i as i64, r.etrans_num)).collect();
    let sent = rows.iter().find(|r| r.1 == 9858).expect("the sent claim's row").0 as usize;
    let r277 = rows.iter().find(|r| r.1 == 9857).expect("the 277's row").0 as usize;
    // The sent claim: its boxes and the acknowledgement, then Save writes both notes.
    {
        let m = main(&mut h);
        let st = m.claims_send.as_mut().unwrap();
        assert_eq!(super::claims_send::history_open(st, &mut m.session, sent), None);
        let w = st.etrans.as_mut().expect("FormEtransEdit");
        assert_eq!(w.v.date_time_trans, "12/21/2026 8:30:00 AM");
        assert_eq!(w.v.ack_message, "ISA*997 ack~");
        w.v.note = "zz sent edited".into();
        w.v.ack_note = "zz ack edited".into();
    }
    press(&mut h, "Save");
    assert!(main(&mut h).claims_send.as_ref().unwrap().etrans.is_none(), "saved and closed");
    assert_eq!(one(&mut d, "SELECT Note FROM etrans WHERE EtransNum=9858"), "zz sent edited");
    assert_eq!(one(&mut d, "SELECT Note FROM etrans WHERE EtransNum=9859"), "zz ack edited");
    // The 277: its grid.
    {
        let m = main(&mut h);
        let st = m.claims_send.as_mut().unwrap();
        super::claims_send::history_open(st, &mut m.session, r277);
        let w = st.w277.as_ref().expect("FormEtrans277Edit");
        assert_eq!(w.v.title, "Claim Status Response From Payor ZZ PAYER");
        assert_eq!(w.v.rows.len(), 1);
        assert_eq!(w.v.rows[0][3], "Accepted");
        assert_eq!(w.v.rows[0][7], "ZZETV9858");
    }
    h.run_steps(5);
    assert!(h.query_by_label("Raw Message").is_some(), "the 277 window shows");
    press(&mut h, "Close");
    assert!(main(&mut h).claims_send.as_ref().unwrap().w277.is_none());
    main(&mut h).claims_send = None;
    h.run_steps(3);
    // The claim window's tracking history: Add opens the status window.
    main(&mut h).open_claim_window(9858, false).unwrap();
    h.run_steps(10);
    assert!(h.query_by_label("Claim Custom Tracking Status History").is_some());
    h.get_all_by_role_and_label(Role::Button, "Add").last().unwrap().click();
    h.run_steps(5);
    let has_track = main(&mut h).claim.as_ref().unwrap().ext.track.is_some();
    assert!(has_track, "the tracking status window opened");
    {
        let m = main(&mut h);
        let w = m.claim.as_mut().unwrap();
        let t = w.ext.track.as_mut().unwrap();
        // No status chosen: refused.
        assert_eq!(m.session.claim_track_save(&mut t.v, false).unwrap_err().0, "You must specify a Custom Track Status.");
        t.v.status = t.v.statuses.iter().position(|s| s.0 == 9858);
        t.v.error = t.v.errors.iter().position(|e| e.0 == 9859).unwrap();
        assert_eq!(cd_core::Session::claim_track_error_desc(&t.v), "Zz error desc");
        t.v.note = "zz tracked".into();
        let (_, saved) = m.session.claim_track_save(&mut t.v, false).unwrap();
        assert_eq!(saved.len(), 1);
        w.ext.track = None;
        w.ext.rows = None;
    }
    h.run_steps(5);
    assert_eq!(one(&mut d, "SELECT CONCAT(TrackingType,'|',TrackingDefNum,'|',TrackingErrorDefNum,'|',Note) FROM claimtracking WHERE ClaimNum=9858"), "StatusHistory|9858|9859|zz tracked");
    assert_eq!(one(&mut d, "SELECT CustomTracking FROM claim WHERE ClaimNum=9858"), "9858");
    let rows = main(&mut h).claim.as_ref().unwrap().ext.rows.clone().expect("the history refilled");
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].cells[1].as_str(), rows[0].cells[2].as_str(), rows[0].cells[3].as_str()), ("Zzetv Track", "zz tracked", "ZZETV"));
}
