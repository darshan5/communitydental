//! The Appointments toolbar. Needs `cdtest` on 127.0.0.1:3306. The full comparison with 24.3 (every table each button
//! touches) is done with the reference program's tb* modes; this test keeps the patient-note paths from changing.
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;
use chrono::NaiveDate;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

fn clean_up(s: &mut Session, pat: i64) {
    for t in ["histappointment", "appointment", "commlog", "recall", "securitylog", "patient"] {
        if t == "securitylog" {
            // The audit entries go with their hashes.
            s.db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = ?", (pat,)).unwrap();
            continue;
        }
        s.db.execute(&format!("DELETE FROM {t} WHERE PatNum = ?"), (pat,)).unwrap();
    }
}

#[test]
fn patient_note_complete_unsched_and_delete() {
    let mut s = session();
    for old in s.db.select::<Patient>("WHERE LName = 'Toolbar' AND FName = 'Testcase'", ()).unwrap() {
        clean_up(&mut s, old.pat_num);
    }
    let mut p = Patient { l_name: "Toolbar".into(), f_name: "Testcase".into(), pat_status: PatientStatus::Patient, pri_prov: 1, ..Default::default() };
    s.db.insert(&mut p).unwrap();
    s.db.execute("UPDATE patient SET Guarantor = PatNum WHERE PatNum = ?", (p.pat_num,)).unwrap();
    let at = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(9, 0, 0).unwrap();
    let mut a = Appointment { pat_num: p.pat_num, apt_status: ApptStatus::PtNote, pattern: "//XX//".into(), op: 1, apt_date_time: at, note: "Bring x-rays".into(), prov_num: 1, ..Default::default() };
    s.db.insert(&mut a).unwrap();

    assert_eq!(s.book_unsched_check(a.apt_num).unwrap_err().0, "Patient Notes cannot be sent to the Unscheduled List.");
    assert_eq!(s.book_break_start(a.apt_num).unwrap_err().0, "Patient Notes cannot be broken.");
    s.book_complete(a.apt_num).unwrap();
    let done = s.db.select_one::<Appointment>(a.apt_num).unwrap().unwrap();
    assert_eq!(done.apt_status, ApptStatus::PtNoteCompleted);
    let log = s.db.select::<SecurityLog>("WHERE FKey = ? ORDER BY SecurityLogNum DESC LIMIT 1", (a.apt_num,)).unwrap();
    assert_eq!(log[0].log_text, "12/1/2026 9:00:00 AM, Patient NOTE Set Complete");
    // A completed note: Complete does nothing more.
    s.book_complete(a.apt_num).unwrap();

    s.book_delete(a.apt_num, true).unwrap();
    assert!(s.db.select_one::<Appointment>(a.apt_num).unwrap().is_none());
    let comm = s.db.select::<Commlog>("WHERE PatNum = ?", (p.pat_num,)).unwrap();
    assert_eq!(comm[0].note, "Deleted Patient NOTE from schedule, saved copy: Bring x-rays");
    let log = s.db.select::<SecurityLog>("WHERE PatNum = ? ORDER BY SecurityLogNum DESC LIMIT 1", (p.pat_num,)).unwrap();
    assert_eq!((log[0].log_text.as_str(), log[0].f_key), (", 12/1/2026 9:00:00 AM, NOTE Deleted", 0), "the entry no longer points at the deleted row");
    assert_eq!(s.book_complete(a.apt_num).unwrap_err().0, "Selected appointment no longer exists.");
    assert_eq!(s.book_delete_check(0).unwrap_err().0, "Please select an appointment first.");
    clean_up(&mut s, p.pat_num);
}
