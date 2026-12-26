//! Charting typed codes from the Chart module's Enter Treatment panel. Each case here was compared table by table
//! with the compiled 24.3 program's chartcode mode (procedures, estimates, notes, plans, entries, first visit date).
//! Needs `cdtest` on 127.0.0.1:3306.
use cd_core::chart_entry::EnterTx;
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::{ClaimProc, ProcStat, Procedure, TreatPlan};

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

fn tx(status: ProcStat, teeth: &[&str], surf: &str) -> EnterTx {
    EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: teeth.iter().map(|t| t.to_string()).collect(), surf: surf.into() }
}

#[test]
fn typed_codes_chart_like_the_original() {
    let mut s = session();
    let plans: Vec<i64> = s.db.select::<TreatPlan>("WHERE PatNum = 9001", ()).unwrap().iter().map(|t| t.treat_plan_num).collect();
    let mut made = vec![];
    let mut shape = vec![];
    for (code, teeth, surf) in [("T1356", vec![], ""), ("T6531", vec!["3", "14"], ""), ("T9999", vec!["3", "14", "19"], ""), ("N4115", vec!["3", "20"], ""), ("N4127", vec!["3", "4", "5"], ""), ("N4112", vec!["3", "8"], "mod")] {
        let nums = s.enter_typed_code(9001, code, &tx(ProcStat::TP, &teeth, surf)).unwrap().added;
        for n in nums {
            let p = s.db.select_one::<Procedure>(n).unwrap().unwrap();
            assert_eq!(p.proc_status, ProcStat::TP);
            assert_eq!(s.db.select::<ClaimProc>("WHERE ProcNum = ?", (n,)).unwrap().len(), 2, "both plans estimated");
            shape.push(format!("{code}:{}:{}:{}", p.tooth_num, p.surf, p.tooth_range));
            made.push(n);
        }
    }
    assert_eq!(
        shape,
        ["T1356:::", "T6531:3::", "T6531:14::", "T9999::UR:", "T9999::UL:", "T9999::LL:", "N4115::U:", "N4115::L:", "N4127:::3,4,5", "N4112:3:MOD:", "N4112:8:MD:"]
    );
    // What 24.3 refuses, and what needs windows not built yet.
    let refused = |s: &mut Session, code: &str, t: EnterTx| s.enter_typed_code(9001, code, &t).unwrap_err().0;
    assert_eq!(refused(&mut s, "XX99", tx(ProcStat::TP, &[], "")), "Invalid code.");
    assert_eq!(refused(&mut s, "N1255", tx(ProcStat::TP, &["3"], "m")), "Code is in a hidden category and cannot be added from here: N1255");
    // A tooth code with no tooth waits for the Edit Procedure window; nothing is written yet.
    let r = s.enter_typed_code(9001, "T6531", &tx(ProcStat::TP, &[], "")).unwrap();
    assert!(r.added.is_empty() && r.pending.len() == 1);
    for n in made {
        s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (n,)).unwrap();
        s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
        s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
    }
    for t in s.db.select::<TreatPlan>("WHERE PatNum = 9001", ()).unwrap() {
        if !plans.contains(&t.treat_plan_num) {
            s.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (t.treat_plan_num,)).unwrap();
        }
    }
}
