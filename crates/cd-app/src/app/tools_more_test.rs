//! Tools > Database Maintenance and the merge windows on cdtest, with fixtures of our own (patients 9687-9689 and two
//! referrals named Zzmergekit): the DBM grid filled from 24.3's method list with a Check run (CHECK TABLE first) and a
//! Break Down, Merge Referrals and Merge Patients through their questions. Everything the test adds is removed
//! afterwards, also when it fails part way.
use super::super::shell::Main;
use super::super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PATS: &str = "9687,9688,9689";

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-tools-more");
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
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

struct Guard {
    max: Vec<(&'static str, &'static str, i64)>,
    refs: Vec<i64>,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let mut max = vec![];
        for (t, k) in [("databasemaintenance", "DatabaseMaintenanceNum"), ("securitylog", "SecurityLogNum"), ("signalod", "SignalNum"), ("patientlink", "PatientLinkNum")] {
            let m = d.rows(&format!("SELECT IFNULL(MAX({k}),0) FROM {t}"), ()).unwrap()[0][0].as_i64();
            max.push((t, k, m));
        }
        let mut g = Guard { max, refs: vec![] };
        g.clean_fixtures(&mut d);
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,Birthdate,Guarantor,PatStatus,PriProv) VALUES (9687,'Zzmergekit','Ann','1980-01-01',9687,0,1),(9688,'Zzmergekit','Bea','1981-02-02',9688,0,1),(9689,'Zzmergekit','Bea','1981-02-02',9689,0,1)"), ()).unwrap();
        for (l, f) in [("Zzmergekit", "Into"), ("Zzmergekit", "From")] {
            d.execute(
                "INSERT INTO referral (LName,FName,PatNum,Note,Telephone,Phone2,Address,Address2,City,ST,Zip,EMail,Title,Specialty,IsHidden,NotPerson,SSN,UsingTIN,IsDoctor,NationalProvID,Slip,IsTrustedDirect,DisplayNote,IsPreferred,BusinessName,MName) VALUES (?,?,0,'','','','','','','','','','',0,0,0,'',0,0,'',0,0,'',0,'','')",
                (l.to_string(), f.to_string()),
            )
            .unwrap();
            g.refs.push(d.rows("SELECT MAX(ReferralNum) FROM referral", ()).unwrap()[0][0].as_i64());
        }
        d.execute(&format!("INSERT INTO refattach (ReferralNum,PatNum,ItemOrder,RefDate,RefType,DateProcComplete,Note) VALUES ({},9687,1,'2026-01-01',1,'0001-01-01','zzmergekit')", g.refs[1]), ()).unwrap();
        g
    }
    fn clean_fixtures(&self, d: &mut Db) {
        for sql in [
            format!("DELETE FROM refattach WHERE PatNum IN ({PATS})"),
            "DELETE FROM referral WHERE LName='Zzmergekit'".to_string(),
            format!("DELETE FROM patientnote WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM recall WHERE PatNum IN ({PATS})"),
            format!("DELETE FROM patient WHERE PatNum IN ({PATS})"),
        ] {
            d.execute(&sql, ()).unwrap();
        }
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        self.clean_fixtures(&mut d);
        let m = |t: &str| self.max.iter().find(|x| x.0 == t).unwrap().2;
        for sql in [
            format!("DELETE FROM databasemaintenance WHERE DatabaseMaintenanceNum>{}", m("databasemaintenance")),
            format!("DELETE FROM patientlink WHERE PatientLinkNum>{} AND (PatNumFrom IN ({PATS}) OR PatNumTo IN ({PATS}))", m("patientlink")),
            format!("DELETE FROM signalod WHERE SignalNum>{} AND IType=92 AND FKey IN ({PATS})", m("signalod")),
            format!(
                "DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND ((l.PermType=8 AND l.LogText='Database Maintenance') OR (l.PermType=99 AND l.LogText LIKE 'Referral Merge from Zzmergekit%') OR (l.PermType=94 AND l.PatNum IN ({PATS})))",
                m("securitylog")
            ),
        ] {
            d.execute(&sql, ()).unwrap();
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn database_maintenance_and_merges() {
    let g = Guard::new();
    let mut h = started();

    // ---- Database Maintenance: 24.3's list, a Check run, a Break Down.
    main(&mut h).tools_more_open("Database Maintenance");
    h.run_steps(4);
    let n = main(&mut h).tools_more.dbm.as_ref().unwrap().lists.checks.len();
    assert!(n > 150, "checks listed: {n}");
    assert!(h.query_by_label("AppointmentCompleteWithTpAttached").is_some());
    let idx = |h: &mut Ui, name: &str| main(h).tools_more.dbm.as_ref().unwrap().lists.checks.iter().position(|m| m.name == name).unwrap();
    let a = idx(&mut h, "RefAttachDeleteWithInvalidReferral");
    let b = idx(&mut h, "ClaimDeleteWithNoClaimProcs");
    {
        let w = main(&mut h).tools_more.dbm.as_mut().unwrap();
        w.sel_checks = [a, b].into_iter().collect();
    }
    press(&mut h, "Check");
    for _ in 0..20 {
        h.run_steps(2);
        if main(&mut h).tools_more.dbm.as_ref().unwrap().run.is_none() {
            break;
        }
    }
    {
        let w = main(&mut h).tools_more.dbm.as_ref().unwrap();
        assert!(w.run.is_none());
        assert_eq!(w.res_checks[a], "Done.  No maintenance needed.");
        // Every check is ported now; this one reports cdtest's orphaned claim (if any) in its own words.
        assert!(
            w.res_checks[b].is_empty() || w.res_checks[b] == "Done.  No maintenance needed." || w.res_checks[b].starts_with("Claims found with no claimprocs: "),
            "{}",
            w.res_checks[b]
        );
    }
    // Explain with one method selected.
    let e = idx(&mut h, "UserodDuplicateUser");
    main(&mut h).tools_more.dbm.as_mut().unwrap().sel_checks = [e].into_iter().collect();
    press(&mut h, "Explain");
    assert!(main(&mut h).tools_more.text.as_deref().unwrap_or_default().starts_with("Explanation:\r\nMultiple user accounts"));
    main(&mut h).tools_more.text = None;
    // Closing writes the Setup log entry.
    main(&mut h).tools_more.dbm = None;
    h.run_steps(2);

    // ---- Merge Referrals: the From referral's attachment moves and the referral is deleted.
    main(&mut h).tools_more_open("Merge Referrals");
    h.run_steps(3);
    {
        let w = main(&mut h).tools_more.pick.as_mut().unwrap();
        w.into = Some(g.refs[0]);
        w.from = Some(g.refs[1]);
    }
    press(&mut h, "Merge");
    press(&mut h, "Yes"); // Are you sure?
    let q = main(&mut h).tools_more.pending.as_ref().unwrap().qs.front().cloned();
    assert!(matches!(q, Some(super::Q::YesNo(t)) if t.contains("The following referral fields do not match: \r\nReferral Name\r\n") && t.contains("attached to 1 patients")));
    press(&mut h, "Yes");
    assert_eq!(main(&mut h).tools_more.msgs.front().map(String::as_str), Some("Referrals merged successfully."));
    main(&mut h).tools_more.msgs.clear();
    assert_eq!(one(&mut h, &format!("SELECT ReferralNum FROM refattach WHERE PatNum=9687")), g.refs[0].to_string());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM referral WHERE ReferralNum={}", g.refs[1])), "0");
    assert_eq!(one(&mut h, "SELECT LogText FROM securitylog WHERE PermType=99 ORDER BY SecurityLogNum DESC LIMIT 1"), "Referral Merge from Zzmergekit, From to Zzmergekit, Into\r\nPatients attached to this referral: 1");
    main(&mut h).tools_more.pick = None;

    // ---- Merge Patients: same name and birthdate, so the plain question; the from patient is archived and linked.
    main(&mut h).tools_more_open("Merge Patients");
    main(&mut h).tools_more_pat_picked(9688, true).unwrap();
    main(&mut h).tools_more_pat_picked(9689, false).unwrap();
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("Bea Zzmergekit").count(), 2);
    press(&mut h, "Merge");
    assert_eq!(main(&mut h).tools_more.pending.as_ref().unwrap().qs.front().cloned(), Some(super::Q::YesNo("Merge the patient at the bottom into the patient shown at the top?".into())));
    press(&mut h, "Yes");
    assert_eq!(main(&mut h).tools_more.msgs.front().map(String::as_str), Some("Patients merged successfully."));
    main(&mut h).tools_more.msgs.clear();
    assert_eq!(one(&mut h, "SELECT PatStatus FROM patient WHERE PatNum=9689"), "3");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM patientlink WHERE PatNumFrom=9689 AND PatNumTo=9688 AND LinkType=1"), "1");
    assert_eq!(one(&mut h, "SELECT LogText FROM securitylog WHERE PermType=94 AND PatNum=9688 ORDER BY SecurityLogNum DESC LIMIT 1"), "Patient: Bea Zzmergekit\r\nPatNum From: 9689\r\nPatNum To: 9688");
    // A patient can't be merged into itself.
    main(&mut h).tools_more_pat_picked(9688, false).unwrap();
    press(&mut h, "Merge");
    assert_eq!(main(&mut h).tools_more.msgs.front().map(String::as_str), Some("Cannot merge a patient account into itself. Please select a different patient to merge from."));
    drop(h);
    drop(g);
}
