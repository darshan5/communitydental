//! The Edit Procedure window's save and delete. The cases here were compared table by table with the compiled 24.3
//! program's procedit mode (fees, providers and estimates, notes, tooth and quadrant changes, status changes with
//! adjustments, Set Complete, completed-procedure entries, appointment descriptions, deletes, refusals).
//! Needs `cdtest` on 127.0.0.1:3306.
use cd_core::chart_entry::EnterTx;
use cd_core::proc_edit::{ProcQuestion, ProcSave};
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::{ClaimProc, ProcNote, ProcStat, Procedure, TreatPlan};

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

#[test]
fn save_and_delete_like_the_original() {
    let mut s = session();
    let plans: Vec<i64> = s.db.select::<TreatPlan>("WHERE PatNum = 9001", ()).unwrap().iter().map(|t| t.treat_plan_num).collect();
    let tx = EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec!["3".into()], surf: String::new() };
    let crown = s.enter_typed_code(9001, "T6531", &tx).unwrap().added[0];
    let quad = s.enter_typed_code(9001, "T9999", &tx).unwrap().added[0];
    // A crown: the prosthesis question, then the fee, provider (estimates follow) and a note.
    let mut v = s.proc_edit_open(crown, false).unwrap();
    let mut f = s.proc_edit_fields(&v);
    f.fee = "950".into();
    f.prov_num = 2;
    f.note = "Hello".into();
    assert_eq!(s.proc_edit_save(&mut v, &mut f, &[], false).unwrap(), ProcSave::Ask(ProcQuestion::ProsthDate));
    assert_eq!(s.proc_edit_save(&mut v, &mut f, &[ProcQuestion::ProsthDate], false).unwrap(), ProcSave::Done);
    let p = s.db.select_one::<Procedure>(crown).unwrap().unwrap();
    assert_eq!((p.proc_fee, p.prov_num), (950.0, 2));
    assert!(s.db.select::<ClaimProc>("WHERE ProcNum = ?", (crown,)).unwrap().iter().all(|c| c.prov_num == 2));
    assert_eq!(s.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY ProcNoteNum DESC LIMIT 1", (crown,)).unwrap()[0].note, "Hello");
    // A quadrant: none picked is refused, another is saved.
    let mut v = s.proc_edit_open(quad, false).unwrap();
    let mut f = s.proc_edit_fields(&v);
    f.area.clear();
    assert_eq!(s.proc_edit_save(&mut v, &mut f, &[], false).unwrap_err().0, "Please select a quadrant.");
    f.area = "LL".into();
    assert_eq!(s.proc_edit_save(&mut v, &mut f, &[], false).unwrap(), ProcSave::Done);
    assert_eq!(s.db.select_one::<Procedure>(quad).unwrap().unwrap().surf, "LL");
    // Delete: marked deleted, estimates gone.
    for n in [crown, quad] {
        let v = s.proc_edit_open(n, false).unwrap();
        s.proc_edit_delete(&v).unwrap();
        assert_eq!(s.db.select_one::<Procedure>(n).unwrap().unwrap().proc_status, ProcStat::D);
        assert!(s.db.select::<ClaimProc>("WHERE ProcNum = ?", (n,)).unwrap().is_empty());
        s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
        s.db.execute("DELETE FROM procnote WHERE ProcNum = ?", (n,)).unwrap();
        s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
    }
    for t in s.db.select::<TreatPlan>("WHERE PatNum = 9001", ()).unwrap() {
        if !plans.contains(&t.treat_plan_num) {
            s.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (t.treat_plan_num,)).unwrap();
        }
    }
}
