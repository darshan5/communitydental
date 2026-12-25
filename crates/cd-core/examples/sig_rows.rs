//! Signature rows on cdtest, for comparing with the reference program (SigRef.exe rows FILE): a test patient of our
//! own (9960) with three procedures; a procedure note changed and signed in Edit Procedure, a signed append, a signed
//! group note and its signed append, and a treatment plan signed by the patient and the practice. Prints one line per
//! stored signature with what it signed, then checks each shows valid when opened again. Everything it adds is
//! removed afterwards (`sig_rows clean` removes leftovers).
use cd_core::proc_edit::ProcSave;
use cd_core::tp_sign::TpSignFields;
use cd_core::treat_plan_print::TpSheetPlan;
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;

const PAT: i64 = 9960;
const PROCS: [i64; 3] = [999960, 999961, 999962];
const POINTS: &str = "12.3,40.1;13.1,42;20,44.5;0,0;30.3,10.8;31.5,12;0,0";

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}

fn clean(s: &mut Session) {
    let groups: Vec<i64> = s.db.rows("SELECT DISTINCT GroupNum FROM procgroupitem WHERE ProcNum IN (999960,999961,999962)", ()).unwrap().iter().map(|r| r[0].as_i64()).collect();
    for g in groups {
        s.db.execute("DELETE FROM procgroupitem WHERE GroupNum = ?", (g,)).unwrap();
    }
    for sql in [
        format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = {PAT}"),
        format!("DELETE FROM procnote WHERE PatNum = {PAT}"),
        format!("DELETE FROM proctp WHERE PatNum = {PAT}"),
        format!("DELETE FROM treatplan WHERE PatNum = {PAT}"),
        format!("DELETE FROM procedurelog WHERE PatNum = {PAT}"),
        format!("DELETE FROM patientnote WHERE PatNum = {PAT}"),
        format!("DELETE FROM patient WHERE PatNum = {PAT}"),
    ] {
        s.db.execute(&sql, ()).unwrap();
    }
}

fn newest(s: &mut Session, proc_num: i64) -> ProcNote {
    s.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC, ProcNoteNum DESC LIMIT 1", (proc_num,)).unwrap().pop().unwrap()
}

fn esc(t: &str) -> String {
    t.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t")
}

fn main() {
    let mut s = auth::log_on(open(&settings()).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    clean(&mut s);
    if std::env::args().nth(1).as_deref() == Some("clean") {
        return;
    }
    let incs = |s: &mut Session| -> Vec<(String, i64)> {
        s.db.rows("SELECT TABLE_NAME, IFNULL(AUTO_INCREMENT,0) FROM information_schema.tables WHERE table_schema='cdtest' ORDER BY TABLE_NAME", ())
            .unwrap()
            .iter()
            .map(|r| (r[0].as_str().to_string(), r[1].as_i64()))
            .collect()
    };
    let before = incs(&mut s);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut s)));
    let after = incs(&mut s);
    for ((t, a), (_, b)) in before.iter().zip(after.iter()) {
        if a != b {
            eprintln!("written: {t} {a} -> {b}");
        }
    }
    clean(&mut s);
    if r.is_err() {
        std::process::exit(1);
    }
}

fn run(s: &mut Session) {
    for sql in [
        format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES ({PAT},'Zzsig','Kit',{PAT},0,1,39,'1980-01-01')"),
        format!(
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateEntryC,BaseUnits,UnitQty) VALUES \
             (999960,{PAT},'2026-12-01',100,2,1,1,'3','O','2026-12-01',0,1),(999961,{PAT},'2026-12-01',200,2,1,2,'14','MO','2026-12-01',0,1),(999962,{PAT},'2026-12-01',300,2,1,3,'19','MOD','2026-12-01',0,1)"
        ),
        format!("INSERT INTO procnote (PatNum,ProcNum,EntryDateTime,UserNum,Note,SigIsTopaz,Signature) VALUES ({PAT},999960,'2026-12-01 09:00:00',1,'Exam done.',0,'')"),
    ] {
        s.db.execute(&sql, ()).unwrap();
    }
    let me = s.user.user_num;
    // Edit Procedure: a changed note, signed.
    let mut v = s.proc_edit_open(PROCS[0], false).unwrap();
    let mut f = s.proc_edit_fields(&v);
    f.note = "Exam done.\r\nSigned in Edit Procedure.".into();
    f.sig = Some(POINTS.into());
    let mut answered = vec![];
    loop {
        match s.proc_edit_save(&mut v, &mut f, &answered, false).unwrap() {
            ProcSave::Done => break,
            ProcSave::Ask(q) => answered.push(q),
        }
    }
    let n = newest(s, PROCS[0]);
    println!("proc\t{}\t{}\t{}\t{}", esc(&n.note), n.user_num, POINTS, n.signature);
    let v = s.proc_edit_open(PROCS[0], false).unwrap();
    println!("check proc valid={} same={}", !v.sig_shown.invalid, v.sig_shown.points == POINTS);
    // A signed append.
    s.proc_edit_append_signed(&v, "Appended text.", POINTS).unwrap();
    let n = newest(s, PROCS[0]);
    println!("proc\t{}\t{}\t{}\t{}", esc(&n.note), n.user_num, POINTS, n.signature);
    let v = s.proc_edit_open(PROCS[0], false).unwrap();
    println!("check append valid={} same={}", !v.sig_shown.invalid, v.sig_shown.points == POINTS);
    // A blank append box saves the note unsigned.
    s.proc_edit_append_signed(&v, "Unsigned.", "").unwrap();
    println!("check blank_append signature={:?}", newest(s, PROCS[0]).signature);
    // Group note.
    let g = s.group_note_create(PAT, &PROCS[1..]).unwrap();
    let ok = s.group_note_save_signed(&g, "Group\r\nnote", Some(POINTS), false, false).unwrap();
    let gp = s.db.select_one::<Procedure>(g.group.proc_num).unwrap().unwrap();
    let items: Vec<String> = s.db.select::<ProcGroupItem>("WHERE GroupNum = ? ORDER BY ProcNum", (gp.proc_num,)).unwrap().iter().map(|i| i.proc_group_item_num.to_string()).collect();
    let n = newest(s, gp.proc_num);
    println!("group\t{}\t{}\t{}\t{}\t{}\t{}\t{}", gp.proc_date, gp.date_entry_c, n.user_num, esc(&n.note), items.join(","), POINTS, n.signature);
    let g2 = s.group_note_open(gp.proc_num).unwrap();
    println!("check group saved={ok} valid={} same={}", !g2.sig_shown.invalid, g2.sig_shown.points == POINTS);
    s.group_note_append_signed(&g2, "More.", POINTS).unwrap();
    let n = newest(s, gp.proc_num);
    println!("group\t{}\t{}\t{}\t{}\t{}\t{}\t{}", gp.proc_date, gp.date_entry_c, n.user_num, esc(&n.note), items.join(","), POINTS, n.signature);
    let g3 = s.group_note_open(gp.proc_num).unwrap();
    println!("check group_append valid={} same={}", !g3.sig_shown.invalid, g3.sig_shown.points == POINTS);
    let _ = me;
    // Treatment plan, signed by the patient and (when its sheet has the box) the practice.
    let mut plan = TreatPlan {
        pat_num: PAT,
        date_tp: chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
        heading: "Signed plan".into(),
        note: "Plan note é".into(),
        tp_status: TreatPlanStatus::Saved,
        ..Default::default()
    };
    s.db.insert(&mut plan).unwrap();
    for (i, (d, amt)) in [("Amalgam-1 Surf", 45.5), ("Amalgam-2 Surf", 120.0), ("Résine", 0.125)].iter().enumerate() {
        let mut l = ProcTP { pat_num: PAT, treat_plan_num: plan.treat_plan_num, item_order: i as i32, descript: d.to_string(), pat_amt: *amt, ..Default::default() };
        s.db.insert(&mut l).unwrap();
    }
    let lines = s.db.select::<ProcTP>("WHERE TreatPlanNum = ? ORDER BY ItemOrder", (plan.treat_plan_num,)).unwrap();
    let v = s.tp_sign_open(&TpSheetPlan { plan: plan.clone(), lines: lines.clone() }).unwrap();
    let f = TpSignFields {
        patient: Some(POINTS.into()),
        practice: v.has_practice.then(|| "5,5;6,6;7,8".to_string()),
        typed: "Ann Smith".into(),
        typed_practice: "Dr Jones".into(),
        typed_changed: true,
        typed_practice_changed: true,
    };
    let p = s.tp_sign_save(&v, &f, &mut |_, _| Ok(vec![])).unwrap();
    let ls: Vec<String> = lines.iter().map(|l| format!("{}|{}", l.descript, l.pat_amt)).collect();
    println!(
        "tp\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        esc(&p.note),
        p.date_tp,
        esc(&p.signature_text),
        esc(&p.signature_practice_text),
        ls.join("~"),
        POINTS,
        p.signature
    );
    if v.has_practice {
        println!(
            "tp\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            esc(&p.note),
            p.date_tp,
            esc(&p.signature_text),
            esc(&p.signature_practice_text),
            ls.join("~"),
            "5,5;6,6;7,8",
            p.signature_practice
        );
    }
    let v2 = s.tp_sign_open(&TpSheetPlan { plan: p.clone(), lines: lines.clone() }).unwrap();
    println!("check tp valid={} same={} practice_box={} practice_valid={}", !v2.patient.invalid, v2.patient.points == POINTS, v.has_practice, !v2.practice.invalid);
    // The plan's sheet draws the strokes in its boxes.
    let filled = s.tp_sheet(&TpSheetPlan { plan: p.clone(), lines: lines.clone() }).unwrap();
    for x in filled.fields.iter().filter(|x| matches!(x.field_type, SheetFieldType::SigBox | SheetFieldType::SigBoxPractice)) {
        let st = cd_core::tp_sign::tp_sheet_strokes(&p, &lines, x);
        println!("check tp_sheet {:?} strokes={}", x.field_type, st.len());
    }
}
