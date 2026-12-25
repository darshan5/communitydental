//! Kittest for the patient referral windows. Runs on cdtest with its own patient (9910) and referrals (9910, 9911,
//! and the one it adds, named Zzsiapp) and removes everything it made, also when it fails part way: attachments,
//! referrals, the referral slip sheet, log entries with their hashes and its Referral signals.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9910;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard {
    max_sig: i64,
}

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d, i64::MAX);
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,PatStatus,Guarantor,PriProv,Address,City,State,Zip,HmPhone,BillingType) VALUES ({PAT},'Zztestsiapp','Gail',0,{PAT},1,'5 Elm','Salem','OR','97301','5035551000',0)"), ()).unwrap();
        d.execute("INSERT INTO referral (ReferralNum,LName,FName,MName,SSN,Specialty,ST,Telephone,Address,Address2,City,Zip,Note,Phone2,Title,EMail,NationalProvID,IsDoctor,BusinessName,DisplayNote) VALUES (9910,'Zzsiappdoc','Hal','','',266,'OR','5035552000','1 Clinic','','Salem','97301','','','DMD','hal@example.com','',1,'',''),(9911,'Zzsiappother','Ivy','','',0,'','','','','','','','','','','',0,'Mailer','')", ()).unwrap();
        let n = d.rows("SELECT MAX(SignalNum) FROM signalod", ()).unwrap()[0][0].as_i64();
        Guard { max_sig: n }
    }

    fn clean(d: &mut cd_db::Db, max_sig: i64) {
        d.execute(&format!("DELETE f FROM sheetfield f JOIN sheet s ON s.SheetNum=f.SheetNum WHERE s.PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM sheet WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM refattach WHERE PatNum={PAT}"), ()).unwrap();
        d.execute("DELETE FROM referralcliniclink WHERE ReferralNum IN (SELECT ReferralNum FROM referral WHERE ReferralNum IN (9910,9911) OR LName LIKE 'Zzsiapp%')", ()).unwrap();
        d.execute("DELETE FROM commlog WHERE ReferralNum IN (SELECT ReferralNum FROM referral WHERE ReferralNum IN (9910,9911) OR LName LIKE 'Zzsiapp%')", ()).unwrap();
        d.execute("DELETE FROM referral WHERE ReferralNum IN (9910,9911) OR LName LIKE 'Zzsiapp%'", ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT} OR (l.PermType IN (54,130) AND l.LogText LIKE 'Referral ''Zzsiapp%')"), ()).unwrap();
        if max_sig != i64::MAX {
            d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{max_sig} AND IType=93"), ()).unwrap();
        }
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        Guard::clean(&mut db(), self.max_sig);
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-referrals");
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
fn st(h: &mut Ui) -> &mut State {
    &mut main(h).referrals
}
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows_text(sql).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}
/// Picks the referral in the open picker and presses OK.
fn pick(h: &mut Ui, referral: i64) {
    let w = st(h).select.as_mut().expect("the picker is open");
    w.sel = w.s.grid.rows.iter().position(|r| r.key == referral);
    assert!(w.sel.is_some(), "referral {referral} is listed");
    press(h, "OK");
}

#[test]
fn referrals_add_edit_order_slip_detach() {
    let _g = Guard::new();
    let mut h = started();
    main(&mut h).referrals_open(PAT);
    h.run_steps(3);
    assert!(st(&mut h).list.as_ref().unwrap().w.grid.rows.is_empty());

    // Add From, then Add To: rows, log entries, the To row's provider (the patient's, with no appointments).
    press(&mut h, "Add From");
    pick(&mut h, 9910);
    press(&mut h, "Add To");
    pick(&mut h, 9911);
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(CONCAT(ReferralNum,':',RefType,':',ItemOrder,':',IsTransitionOfCare,':',ProvNum) ORDER BY ItemOrder) FROM refattach WHERE PatNum={PAT}")), "9910:1:0:1:0,9911:0:1:0:1");
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(LogText ORDER BY SecurityLogNum SEPARATOR '|') FROM securitylog WHERE PatNum={PAT} AND PermType=56")), "Referred From Hal Zzsiappdoc, DMD|Referred To Ivy Zzsiappother");
    let rows: Vec<String> = st(&mut h).list.as_ref().unwrap().w.grid.rows.iter().map(|r| r.cells[0].text.clone() + " " + &r.cells[1].text).collect();
    assert_eq!(rows, ["From Hal Zzsiappdoc, DMD", "To Ivy Zzsiappother"]);

    // Up on the second row swaps the orders.
    st(&mut h).list.as_mut().unwrap().sel = Some(1);
    press(&mut h, "Up");
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(ReferralNum ORDER BY ItemOrder) FROM refattach WHERE PatNum={PAT}")), "9911,9910");
    assert_eq!(st(&mut h).list.as_ref().unwrap().sel, Some(0));

    // The attachment window: a bad date is refused; a note and status are saved.
    let num: i64 = one(&mut h, &format!("SELECT RefAttachNum FROM refattach WHERE PatNum={PAT} AND ReferralNum=9910")).parse().unwrap();
    let e = main(&mut h).session.ref_attach_open(num).unwrap().unwrap();
    st(&mut h).attach = Some(e);
    h.run_steps(3);
    st(&mut h).attach.as_mut().unwrap().date = "13/45/2026".into();
    press(&mut h, "Save");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Please fix data entry errors first."));
    press(&mut h, "OK");
    let a = st(&mut h).attach.as_mut().unwrap();
    a.date = "12/1/2026".into();
    a.note = "seen".into();
    a.status = 3;
    press(&mut h, "Save");
    assert!(st(&mut h).attach.is_none());
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(RefDate,'|',Note,'|',RefToStatus,'|',ProvNum) FROM refattach WHERE RefAttachNum={num}")), "2026-12-01|seen|3|-1");

    // Slip: the referral slip opens in the fill window, filled for this referral; saved, it is listed on the
    // attachment window.
    st(&mut h).list.as_mut().unwrap().sel = Some(1);
    press(&mut h, "Slip");
    let mut f = main(&mut h).sheets_fill.fill.take().expect("the slip is open").f;
    assert_eq!(f.sheet.sheet_type, cd_model::SheetTypeEnum::ReferralSlip);
    assert_eq!(f.fields.iter().find(|x| x.field_name == "referral.nameFL").unwrap().field_value, "Hal Zzsiappdoc, DMD");
    main(&mut h).session.sheet_fill_save(&mut f, true).unwrap();
    let e = main(&mut h).session.ref_attach_open(num).unwrap().unwrap();
    assert_eq!(e.slips.len(), 1);

    // Detach (after its question): the later row moves up.
    let first: i64 = one(&mut h, &format!("SELECT RefAttachNum FROM refattach WHERE PatNum={PAT} AND ReferralNum=9911")).parse().unwrap();
    let e = main(&mut h).session.ref_attach_open(first).unwrap().unwrap();
    st(&mut h).attach = Some(e);
    h.run_steps(3);
    press(&mut h, "Detach");
    assert_eq!(st(&mut h).ask.as_ref().map(|a| a.1.as_str()), Some("Detach Referral?"));
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT GROUP_CONCAT(CONCAT(ReferralNum,':',ItemOrder)) FROM refattach WHERE PatNum={PAT}")), "9910:0");
    assert_eq!(one(&mut h, &format!("SELECT LogText FROM securitylog WHERE PatNum={PAT} AND PermType=57")), "Referral attachment deleted for Ivy Zzsiappother");

    // A new referral from the picker: not a patient, no last name refused, then saved and attached (Add).
    press(&mut h, "Add");
    press(&mut h, "Add");
    assert_eq!(st(&mut h).ask.as_ref().map(|a| a.1.as_str()), Some("Is the referral source an existing patient?"));
    press(&mut h, "No");
    assert!(st(&mut h).edit.as_ref().unwrap().e.is_new);
    press(&mut h, "Save");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Please enter a last name."));
    press(&mut h, "OK");
    let e = &mut st(&mut h).edit.as_mut().unwrap().e;
    e.cur.l_name = "Zzsiappnew".into();
    e.cur.f_name = "Jo".into();
    press(&mut h, "Save");
    assert!(st(&mut h).edit.is_none() && st(&mut h).select.is_none());
    assert_eq!(one(&mut h, "SELECT CONCAT(Specialty,'|',IsDoctor) FROM referral WHERE LName='Zzsiappnew'"), "0|0");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM refattach a JOIN referral r USING(ReferralNum) WHERE a.PatNum={PAT} AND r.LName='Zzsiappnew' AND a.RefType=2")), "1");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PermType=54 AND LogText='Referral ''Zzsiappnew, Jo'' created'"), "1");
    let max_sig = _g.max_sig;
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{max_sig} AND IType=93")), "1");
    press(&mut h, "Close");
    assert!(st(&mut h).list.is_none());
}
