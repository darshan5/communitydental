//! The Recall list's Reactivations tab and the full Communication Item window on cdtest, with fixtures of our own (a
//! REACT commlog type "Zzreactkt" and a patient "Zzreactkt Rita" last seen in 2020, both inserted at the table's
//! counter). ShowFeatureReactivations is turned on for the test and put back; everything the test adds is removed
//! afterwards, also when it fails part way.
use crate::app::shell::Main;
use crate::app::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-recall-more");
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
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(6);
}

struct Guard {
    pat: i64,
    proc: i64,
    def: i64,
    comm: i64,
    log: i64,
    pref: String,
    _prefs: std::sync::MutexGuard<'static, ()>,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut d = Db::connect(&settings()).unwrap();
        let p = self.pat;
        if p != 0 {
            d.execute("DELETE FROM commlog WHERE CommlogNum > ? AND PatNum = ?", (self.comm, p)).unwrap();
            d.execute("DELETE FROM reactivation WHERE PatNum = ?", (p,)).unwrap();
            d.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum > ? AND l.PatNum = ?", (self.log, p)).unwrap();
            d.execute("DELETE FROM procedurelog WHERE ProcNum = ? AND PatNum = ?", (self.proc, p)).unwrap();
            d.execute("DELETE FROM patient WHERE PatNum = ? AND LName = 'Zzreactkt'", (p,)).unwrap();
        }
        if self.def != 0 {
            d.execute("DELETE FROM definition WHERE DefNum = ? AND ItemName = 'Zzreactkt'", (self.def,)).unwrap();
        }
        d.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'ShowFeatureReactivations'", (self.pref.clone(),)).unwrap();
    }
}

fn one(d: &mut Db, sql: &str) -> i64 {
    d.rows(sql, ()).unwrap().first().map_or(0, |r| r[0].as_i64())
}

#[test]
fn reactivations_tab_and_comm_item_window() {
    let prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut d = Db::connect(&settings()).unwrap();
    let pref = d.pref("ShowFeatureReactivations").unwrap().unwrap_or_default();
    let mut g = Guard {
        pat: 0,
        proc: 0,
        def: 0,
        comm: one(&mut d, "SELECT IFNULL(MAX(CommlogNum),0) FROM commlog"),
        log: one(&mut d, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog"),
        pref,
        _prefs: prefs,
    };
    d.execute("INSERT INTO definition (Category,ItemOrder,ItemName,ItemValue,ItemColor,IsHidden) VALUES (27,60,'Zzreactkt','REACT',0,0)", ()).unwrap();
    g.def = one(&mut d, "SELECT MAX(DefNum) FROM definition WHERE ItemName = 'Zzreactkt' AND Category = 27");
    d.execute(
        "INSERT INTO patient (LName,FName,MiddleI,Preferred,Birthdate,PatStatus,PriProv,BillingType,HmPhone,WkPhone,WirelessPhone,Email,PreferRecallMethod,Address,City,State,Zip,Guarantor) \
         VALUES ('Zzreactkt','Rita','','','1970-02-03',0,1,0,'555-0101','','','',0,'','','','',0)",
        (),
    )
    .unwrap();
    g.pat = one(&mut d, "SELECT MAX(PatNum) FROM patient WHERE LName = 'Zzreactkt'");
    d.execute("UPDATE patient SET Guarantor = PatNum WHERE PatNum = ?", (g.pat,)).unwrap();
    d.execute("INSERT INTO procedurelog (PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateTP,UnitQty) VALUES (?,'2020-05-06',40,2,1,25,'2020-05-06',1)", (g.pat,)).unwrap();
    g.proc = one(&mut d, &format!("SELECT MAX(ProcNum) FROM procedurelog WHERE PatNum = {}", g.pat));
    d.execute("UPDATE preference SET ValueString = '1' WHERE PrefName = 'ShowFeatureReactivations'", ()).unwrap();
    let pat = g.pat;

    let mut h = started();
    main(&mut h).open_recall_list().unwrap();
    h.run_steps(4);
    h.get_by_label("Reactivations").click();
    h.run_steps(6);
    {
        let t = main(&mut h).recall_list.as_mut().unwrap().react.as_mut().expect("the Reactivations tab");
        assert_eq!(t.v.filter.date_to.is_empty(), false, "the default dates from ReactivationDaysPast");
        // Every visit up to today.
        t.v.filter.date_from = String::new();
        t.v.filter.date_to = cd_core::format::short_date_raw(chrono::Local::now().date_naive());
    }
    press(&mut h, "Refresh List");
    let i = {
        let t = main(&mut h).recall_list.as_mut().unwrap().react.as_mut().unwrap();
        let i = t.v.rows.iter().position(|r| r.pat_num == pat).expect("the fixture patient listed");
        assert_eq!(t.v.rows[i].cells[0], "5/6/2020");
        assert_eq!(t.v.rows[i].cells[1], "Zzreactkt, Rita");
        t.selected = vec![i];
        i
    };
    // Comm: the commlog window on a REACT commlog, saved as it opens.
    press(&mut h, "Comm");
    assert!(main(&mut h).recall_list.as_ref().unwrap().comm_win.is_some(), "the Communication Item window");
    // Dated yesterday in the Date / Time box (ReactivationContactInterval 0 hides patients contacted today).
    let yesterday = chrono::Local::now().date_naive() - chrono::Duration::days(1);
    main(&mut h).recall_list.as_mut().unwrap().comm_win.as_mut().unwrap().edit.date_text = format!("{}  9:30 AM", cd_core::format::short_date_raw(yesterday));
    h.run_steps(2);
    press(&mut h, "Save");
    let rows = main(&mut h).session.db.rows("SELECT CommType,Mode_,SentOrReceived,Note FROM commlog WHERE CommlogNum > ? AND PatNum = ?", (g.comm, pat)).unwrap();
    assert_eq!(rows.len(), 1, "one commlog");
    // Commlogs.GetTypeAuto(REACT): the first REACT type (ours, or another REACT type already there).
    let react_type = one(&mut d, "SELECT DefNum FROM definition WHERE Category = 27 AND ItemValue = 'REACT' ORDER BY ItemOrder LIMIT 1");
    assert_eq!((rows[0][0].as_i64(), rows[0][1].as_i64(), rows[0][2].as_i64()), (react_type, 3, 1));
    assert!(main(&mut h).recall_list.as_ref().unwrap().comm_win.is_none());

    // Contacted once: with ReactivationCountContactMax 0, All hides the patient (as 24.3); show those contacted once.
    main(&mut h).recall_list.as_mut().unwrap().react.as_mut().unwrap().v.filter.show = 2;
    press(&mut h, "Refresh List");
    // Edit Reactivation (a double-click): a status makes the reactivation and the commlog with the status's name.
    {
        let m = main(&mut h);
        let st = m.recall_list.as_mut().unwrap();
        let t = st.react.as_mut().unwrap();
        t.selected = vec![i.min(t.v.rows.len().saturating_sub(1))];
        let r = t.v.rows.iter().find(|r| r.pat_num == pat).unwrap().clone();
        let mut e = m.session.react_edit_open(r.pat_num, r.reactivation_num).unwrap();
        e.status = 1;
        e.note = "kittest note".into();
        t.selected = vec![t.v.rows.iter().position(|x| x.pat_num == pat).unwrap()];
        t.edit = Some(e);
    }
    h.run_steps(4);
    press(&mut h, "Save");
    assert!(main(&mut h).recall_list.as_ref().unwrap().comm_win.is_some(), "the status changed: the commlog window");
    press(&mut h, "Save");
    let status_name = main(&mut h).session.db.rows("SELECT ItemName FROM definition WHERE Category = 13 AND IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ()).unwrap()[0][0].as_str();
    let r = main(&mut h).session.db.rows("SELECT ReactivationStatus,ReactivationNote FROM reactivation WHERE PatNum = ?", (pat,)).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0][1].as_str(), "kittest note");
    let notes: Vec<String> = main(&mut h).session.db.rows("SELECT Note FROM commlog WHERE CommlogNum > ? AND PatNum = ? ORDER BY CommlogNum", (g.comm, pat)).unwrap().iter().map(|x| x[0].as_str()).collect();
    assert_eq!(notes.last().unwrap(), &format!("Reactivation  reminder.  {status_name}"));
    main(&mut h).recall_list = None;
    h.run_steps(2);

    // The main Commlog window, signed.
    main(&mut h).select_patient_num(pat).unwrap();
    main(&mut h).open_commlog();
    h.run_steps(4);
    {
        let m = main(&mut h);
        m.commlog.as_mut().unwrap().note = "Signed kittest commlog".into();
        m.commlog.as_mut().unwrap().mode = cd_model::CommItemMode::Phone;
    }
    h.run_steps(3);
    {
        let w = main(&mut h).commlog_win.as_mut().expect("the window");
        w.sig.sign_with(vec![vec![(10.0, 10.0), (30.0, 20.0), (50.0, 12.0)]]);
    }
    press(&mut h, "Save");
    assert!(main(&mut h).commlog.is_none());
    let c = main(&mut h).session.db.select::<cd_model::Commlog>("WHERE PatNum = ? AND Note = 'Signed kittest commlog'", (pat,)).unwrap().pop().expect("saved");
    assert!(!c.signature.is_empty(), "signed");
    let shown = cd_core::signatures::fill_default(&cd_core::commlog_edit::sig_key(&c), &c.signature);
    assert!(!shown.invalid && !shown.points.is_empty(), "the signature reads back under the commlog's key");
    assert_eq!(c.comm_date_time.second(), 0, "the Date / Time box keeps minutes only");

    // Reopened (a double-click in the progress notes): editing the note clears the signature; Save logs CommlogEdit.
    let w = crate::app::commlog_edit::CommWin::open(&mut main(&mut h).session, c.clone(), false).unwrap();
    assert!(!w.sig.invalid);
    main(&mut h).comm_saved_win = Some(Box::new(w));
    h.run_steps(3);
    main(&mut h).comm_saved_win.as_mut().unwrap().edit.note = "Edited kittest commlog".into();
    h.run_steps(3);
    press(&mut h, "Save");
    let c2 = main(&mut h).session.db.select_one::<cd_model::Commlog>(c.commlog_num).unwrap().unwrap();
    assert_eq!((c2.note.as_str(), c2.signature.as_str()), ("Edited kittest commlog", ""));
    let edits = main(&mut h).session.db.rows("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum > ? AND PatNum = ? AND PermType = 43", (g.log, pat)).unwrap()[0][0].as_i64();
    assert_eq!(edits, 1);

    // Delete, after "Delete?".
    let w = crate::app::commlog_edit::CommWin::open(&mut main(&mut h).session, c2, false).unwrap();
    main(&mut h).comm_saved_win = Some(Box::new(w));
    press(&mut h, "Delete");
    press(&mut h, "OK");
    assert!(main(&mut h).session.db.select_one::<cd_model::Commlog>(c.commlog_num).unwrap().is_none(), "deleted");
    assert!(main(&mut h).comm_saved_win.is_none());
    drop(g);
}

use chrono::Timelike;
