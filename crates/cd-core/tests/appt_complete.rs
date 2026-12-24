//! Setting an appointment complete. Needs `cdtest` on 127.0.0.1:3306. The full comparison with 24.3 (every table a save
//! touches, for a dozen demo appointments) is done with the reference program's `complete` mode; this test keeps the
//! main steps from changing.
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;
use chrono::NaiveDate;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

/// A patient of the test's own, so nothing else in cdtest is touched. Left-overs of an earlier run are removed first.
fn test_patient(s: &mut Session) -> i64 {
    for old in s.db.select::<Patient>("WHERE LName = 'Complete' AND FName = 'Testcase'", ()).unwrap() {
        clean_up(s, old.pat_num);
    }
    let mut p = Patient { l_name: "Complete".into(), f_name: "Testcase".into(), pat_status: PatientStatus::Patient, pri_prov: 1, birthdate: NaiveDate::from_ymd_opt(1980, 5, 1).unwrap(), ..Default::default() };
    s.db.insert(&mut p).unwrap();
    s.db.execute("UPDATE patient SET Guarantor = PatNum WHERE PatNum = ?", (p.pat_num,)).unwrap();
    p.pat_num
}

fn clean_up(s: &mut Session, pat: i64) {
    for t in ["procnote", "claimproc", "procedurelog", "histappointment", "appointment", "toothinitial", "recall", "securitylog", "patient"] {
        if t == "securitylog" {
            // The audit entries go with their hashes.
            s.db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = ?", (pat,)).unwrap();
            continue;
        }
        s.db.execute(&format!("DELETE FROM {t} WHERE PatNum = ?"), (pat,)).unwrap();
    }
}

fn add_proc(s: &mut Session, pat: i64, code_num: i64, tooth: &str, surf: &str, fee: f64) -> i64 {
    let mut p = Procedure {
        pat_num: pat,
        code_num,
        tooth_num: tooth.into(),
        surf: surf.into(),
        proc_fee: fee,
        proc_status: ProcStat::TP,
        prov_num: 1,
        proc_date: NaiveDate::from_ymd_opt(2026, 1, 2).unwrap(),
        date_tp: NaiveDate::from_ymd_opt(2026, 1, 2).unwrap(),
        base_units: 0,
        unit_qty: 1,
        ..Default::default()
    };
    s.db.insert(&mut p).unwrap();
    p.proc_num
}

#[test]
fn appointment_set_complete() {
    let mut s = session();
    let pat = test_patient(&mut s);
    // An extraction (#1) and a filling (#3-O): neither starts a recall.
    let ext = add_proc(&mut s, pat, 33, "1", "", 150.0);
    let fill = add_proc(&mut s, pat, 9, "3", "O", 130.0);
    let at = NaiveDate::from_ymd_opt(2026, 1, 13).unwrap().and_hms_opt(17, 0, 0).unwrap();
    let e = s.appt_edit_new(pat, 5, at).unwrap();
    let mut c = e.changes();
    c.attached = vec![ext, fill];
    let num = s.save_appt(&e, &c).unwrap();

    // Save again with the status Complete.
    let e = s.appt_edit(num).unwrap();
    let mut c = e.changes();
    c.status = ApptStatus::Complete;
    s.save_appt(&e, &c).unwrap();
    s.after_appt_window(pat).unwrap();

    let a = s.db.select_one::<Appointment>(num).unwrap().unwrap();
    assert_eq!(a.apt_status, ApptStatus::Complete);
    assert_eq!(a.proc_descript, "#1-Ext, #3-O-C1(P)");
    for n in [ext, fill] {
        let p = s.db.select_one::<Procedure>(n).unwrap().unwrap();
        assert_eq!(p.proc_status, ProcStat::C, "procedure {n} complete");
        assert_eq!(p.proc_date, at.date(), "dated to the appointment");
        assert_eq!(p.apt_num, num);
        assert!(p.date_complete.format("%Y").to_string() > "1880".to_string());
    }
    // The extracted tooth is marked missing.
    let missing = s.db.select::<ToothInitial>("WHERE PatNum = ? AND ToothNum = '1' AND InitialType = ?", (pat, ToothInitialType::Missing.0)).unwrap();
    assert_eq!(missing.len(), 1);
    // The audit trail, as 24.3 writes it.
    let logs: Vec<String> = s.db.select::<SecurityLog>("WHERE PatNum = ? ORDER BY SecurityLogNum", (pat,)).unwrap().into_iter().map(|l| l.log_text).collect();
    assert!(logs.contains(&"T6357, Teeth: 1, Fee: 150.00, Extraction".to_string()), "{logs:?}");
    assert!(logs.contains(&"T5823, Teeth: 3, Fee: 130.00, Composite-1 Surf, Posterior".to_string()), "{logs:?}");
    assert!(logs.contains(&"1/13/2026, #1-Ext, #3-O-C1(P), Procedures automatically set complete due to appt being set complete".to_string()), "{logs:?}");
    assert!(logs.contains(&"1/13/2026, #1-Ext, #3-O-C1(P), Set Complete".to_string()), "{logs:?}");
    // No trigger procedure, so no recall was made.
    assert!(s.db.select::<Recall>("WHERE PatNum = ?", (pat,)).unwrap().is_empty());

    // A future appointment can't be set complete (ApptAllowFutureComplete is off in cdtest).
    let later = add_proc(&mut s, pat, 9, "4", "O", 130.0);
    let at = NaiveDate::from_ymd_opt(2099, 1, 13).unwrap().and_hms_opt(9, 0, 0).unwrap();
    let e = s.appt_edit_new(pat, 5, at).unwrap();
    let mut c = e.changes();
    c.attached = vec![later];
    let future = s.save_appt(&e, &c).unwrap();
    let e = s.appt_edit(future).unwrap();
    let mut c = e.changes();
    c.status = ApptStatus::Complete;
    assert_eq!(s.save_appt(&e, &c).unwrap_err().0, "Not allowed to set future appointments complete.");
    assert_eq!(s.db.select_one::<Procedure>(later).unwrap().unwrap().proc_status, ProcStat::TP, "nothing written");

    clean_up(&mut s, pat);
}
