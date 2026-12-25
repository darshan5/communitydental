//! Needs `cdtest`, a throwaway copy of the demo database, on 127.0.0.1:3306.
use cd_core::{auth, open, security_log, Session};
use cd_db::Settings;
use cd_model::*;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn session() -> Session {
    auth::log_on(open(&settings()).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

#[test]
fn hashes_match_the_original() {
    // Rows 1 to 12 were written by the original program (24.3) itself.
    let mut db = open(&settings()).unwrap();
    for num in 1..=12 {
        let log = db.select_one::<SecurityLog>(num).unwrap().unwrap();
        let hash = db.select::<SecurityLogHash>("WHERE SecurityLogNum = ?", (num,)).unwrap().pop().unwrap();
        assert_eq!(security_log::hash(&log), hash.log_hash, "entry {num}: {}", log.log_text);
    }
}

#[test]
fn wrong_password_is_refused() {
    // Each run counts a failed attempt; five in a row lock the account, so the count is put back before and after.
    let reset = || open(&settings()).unwrap().execute("UPDATE userod SET FailedAttempts=0, DateTFail='0001-01-01 00:00:00' WHERE UserName='Doctor'", ()).unwrap();
    reset();
    let (_, e) = auth::log_on(open(&settings()).unwrap(), "Doctor", "wrong").err().unwrap();
    reset();
    assert_eq!(e.0, "Invalid username or password.");
}

#[test]
fn commlog() {
    let mut s = session();
    let num = s.save_commlog(21, 0, "Community Dental test\n#30 ok").unwrap();
    let c = s.db.select_one::<Commlog>(num).unwrap().unwrap();
    assert_eq!((c.note.as_str(), c.user_num, c.pat_num), ("Community Dental test\r\n#30 ok", s.user.user_num, 21));
    assert_ne!(c.comm_type, 0);
    let log = s.db.select::<SecurityLog>("WHERE PermType = 193 ORDER BY SecurityLogNum DESC LIMIT 1", ()).unwrap().pop().unwrap();
    assert_eq!((log.pat_num, log.log_text.as_str()), (21, "Created by Community Dental."));
    assert!(s.progress_notes(21).unwrap().iter().any(|l| l.note.starts_with("Community Dental test")));
    assert!(s.save_commlog(21, 0, "  ").is_err());
}

#[test]
fn procedure_note_appends() {
    let mut s = session();
    let before = s.db.select::<ProcNote>("WHERE ProcNum = 1 ORDER BY EntryDateTime, ProcNoteNum", ()).unwrap();
    let old = before.last().unwrap().note.clone();
    s.append_proc_note(1, "Appended line").unwrap();
    let after = s.db.select::<ProcNote>("WHERE ProcNum = 1 ORDER BY EntryDateTime, ProcNoteNum", ()).unwrap();
    assert_eq!(after.len(), before.len() + 1, "history is kept");
    assert_eq!(after[..before.len()], before[..]);
    let new = &after.last().unwrap().note;
    assert!(new.starts_with(&old) && new.ends_with(&format!("{}:  Appended line", s.user.user_name)), "{new}");
}

#[test]
fn no_permission_no_note() {
    let mut s = session();
    s.groups.clear();
    assert!(s.save_commlog(21, 0, "x").unwrap_err().0.starts_with("Not authorized."));
    assert!(s.append_proc_note(1, "x").is_err());
    assert!(s.open_chart(21).is_err());
}

#[test]
fn finds_patients() {
    let mut s = session();
    assert!(s.find_patients("zar, b").unwrap().iter().any(|p| p.pat_num == 21));
    assert!(s.find_patients("22").unwrap().iter().any(|p| p.l_name == "Pagi"));
    assert!(s.find_patients("%").unwrap().is_empty());
}

#[test]
fn schedule_of_a_day() {
    let mut s = session();
    let day = s.schedule(chrono::NaiveDate::from_ymd_opt(2026, 1, 13).unwrap(), None).unwrap();
    // Admin's own view is "All": five operatories and four providers; 11 booked appointments, not the 18 planned ones.
    assert_eq!(day.views.iter().find(|v| v.0 == day.view).map(|v| v.1.as_str()), Some("All"));
    assert_eq!(day.columns.iter().map(|c| c.abbrev.as_str()).collect::<Vec<_>>(), ["OP-1", "OP-2", "OP-3", "Hyg1", "Hyg2"]);
    assert_eq!(day.prov_bars.len(), 4);
    // The demo's own appointments; other tests running at the same time may add theirs.
    let own = day.blocks.iter().filter(|b| b.apt_num <= 69).count();
    assert_eq!((own, day.hidden, day.increment, day.rows_per_incr), (11, 0, 10, 1));
    // Every provider works 8:00 to 17:00 that day; Doctor Overflow has no provider, so it stays closed.
    assert!(day.prov_bars.iter().all(|b| b.open == [cd_core::schedule::Span { start: 480, end: 1020 }]));
    assert!(day.columns[2].open.is_empty() && !day.columns[0].open.is_empty());
    let crown = day.blocks.iter().find(|b| b.apt_num == 22).unwrap();
    assert_eq!((crown.minutes, crown.column, crown.provider.as_str()), (120, 0, "DOC1"));
    assert!(crown.procedures.starts_with("RetPFM") && !crown.patient.is_empty());
    assert_eq!(crown.confirmed, "Unconfirmed");
    // The view's elements, in its order: the name first, then the medical note.
    assert_eq!(crown.elements[0].desc, "PatientName");
    assert!(crown.elements.iter().any(|e| e.desc == "ConfirmedColor"));
    // Dr. Albert's bar is booked during his appointments' provider time.
    let doc1 = day.prov_bars.iter().find(|b| b.abbr == "DOC1").unwrap();
    assert!(doc1.booked[(8 * 60 / 10) as usize + 1] > 0, "8:10 is provider time of the 8:00 extraction");
    let mut nobody = session();
    nobody.groups.clear();
    assert!(nobody.schedule(day.date, None).is_err(), "needs the Appointments module permission");
}

#[test]
fn family_module() {
    let mut s = session();
    let f = s.family_module(21).unwrap();
    let p = &f.patient_grid;
    assert_eq!((p.value("Last"), p.value("First"), p.value("Gender")), (Some("Zarren"), Some("Bob"), Some("Male")));
    assert_eq!(p.value("Birthdate"), Some("6/9/1951"));
    assert_eq!(p.value("Primary Provider"), Some("DOC2- Lexington, Sarah"));
    assert_eq!((p.value("Billing Type"), p.value("Age"), p.value("Referrals")), (Some("Standard"), Some("75"), Some("None")));
    // Family: guarantor first, both shown, recall due for the patient.
    let names: Vec<&str> = f.family_grid.rows.iter().map(|r| r.cells[0].text.as_str()).collect();
    assert_eq!(names.len(), 2);
    assert!(f.family_grid.rows[0].bold && f.family_grid.rows[0].key == 21, "{names:?}");
    // The demo's own recall display fields: Type, Interval, Previous, Due Date, Sched Date, Notes.
    let headings: Vec<&str> = f.recall_grid.columns.iter().map(|c| c.heading.as_str()).collect();
    assert_eq!(headings, ["Type", "Interval", "Previous", "Due Date", "Sched Date", "Notes"]);
    assert_eq!(f.recall_grid.rows[0].cells[1].text, "6m");
    assert!(f.ins_grid.rows.is_empty(), "Bob has no insurance");
    // A patient with two plans.
    let two = s.family_module(17).unwrap();
    let headings: Vec<&str> = two.ins_grid.columns.iter().map(|c| c.heading.as_str()).collect();
    assert_eq!(headings, ["", "Primary", "Secondary"]);
    assert!(two.ins_grid.value("Carrier").is_some_and(|c| !c.is_empty()));
    assert_eq!(two.ins_grid.value("Diagnostic % "), Some("100% "), "benefit rows");
    assert_eq!(two.ins_grid.value("Carrier"), Some("Blue Cross Blue Shield of California"));
    assert_eq!(two.ins_grid.value("Exam Ins Hist Codes"), Some("No History"));
    for r in &two.ins_grid.rows {
        assert_eq!(r.cells.len(), 3, "{:?}", r.cells);
    }
}

#[test]
fn schedule_matches_the_original_on_dec_22() {
    // What 24.3 showed for 12/22/2026: the four providers open 8:00 to 17:00 in their operatories, with their color strips,
    // and Doctor Overflow closed all day.
    let mut s = session();
    let day = s.schedule(chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap(), None).unwrap();
    let open = cd_core::schedule::Span { start: 480, end: 1020 };
    for i in [0, 1, 3, 4] {
        assert_eq!(day.columns[i].open, [open], "{}", day.columns[i].name);
    }
    assert!(day.columns[2].open.is_empty(), "Doctor Overflow");
}

#[test]
fn appointment_edit_window() {
    let mut s = session();
    let e = s.appt_edit(22).unwrap();
    assert!(e.title.starts_with("Edit Appointment - Allen Allowed on Tuesday, 1/13/2026 9:40:00 AM | OP-1"), "{}", e.title);
    assert_eq!(e.patient_grid.rows[0].cells[0].text, "First Name");
    assert_eq!(e.patient_grid.value("Last Name"), Some("Allowed"));
    assert_eq!(e.statuses.len(), 4);
    // The crown's three procedures are attached and listed first among the patient's open procedures.
    assert_eq!(e.attached_start.len(), 3, "{:?}", e.proc_grid.rows.iter().map(|r| r.cells.iter().map(|c| c.text.clone()).collect::<Vec<_>>()).collect::<Vec<_>>());
    let headings: Vec<&str> = e.proc_grid.columns.iter().map(|c| c.heading.as_str()).collect();
    assert_eq!(headings, ["Stat", "Priority", "Tth", "Surf", "Code", "Description", "Fee"]);
}

#[test]
fn appointment_save_writes_history_and_audit() {
    let mut s = session();
    // Unconfirmed (19), as the demo has it, in case an earlier run stopped partway.
    s.db.execute("UPDATE appointment SET Confirmed = 19, Note = '' WHERE AptNum = 27", ()).unwrap();
    let e = s.appt_edit(27).unwrap();
    let before_hist = s.db.select::<HistAppointment>("WHERE AptNum = 27", ()).unwrap().len();
    let confirmed_other = e.confirmed.iter().find(|d| d.def_num != e.appt.confirmed).unwrap().def_num;
    let mut c = e.changes();
    c.note = "Saved by the test".into();
    c.confirmed = confirmed_other;
    s.save_appt(&e, &c).unwrap();
    let saved = s.db.select_one::<Appointment>(27).unwrap().unwrap();
    assert_eq!((saved.note.as_str(), saved.confirmed), ("Saved by the test", confirmed_other));
    assert_eq!(s.db.select::<HistAppointment>("WHERE AptNum = 27", ()).unwrap().len(), before_hist + 1, "history row");
    let logs = s.db.select::<SecurityLog>("WHERE FKey = 27 ORDER BY SecurityLogNum DESC LIMIT 2", ()).unwrap();
    assert_eq!(logs[0].perm_type, EnumPermType::AppointmentEdit);
    assert!(logs[0].log_text.starts_with("1/13/2026, "), "{}", logs[0].log_text);
    assert_eq!(logs[1].perm_type, EnumPermType::ApptConfirmStatusEdit);
    assert!(logs[1].log_text.starts_with("Appointment confirmation status changed from Unconfirmed to "), "{}", logs[1].log_text);
    // Broken needs the broken procedure type first (FormApptBreak); without it nothing is written.
    let e = s.appt_edit(27).unwrap();
    let mut c = e.changes();
    c.status = ApptStatus::Broken;
    assert_eq!(s.save_appt(&e, &c).unwrap_err().0, "Please select a broken procedure type.");
    assert_eq!(s.db.select_one::<Appointment>(27).unwrap().unwrap().apt_status, ApptStatus::Scheduled);
    // Put it back.
    let e = s.appt_edit(27).unwrap();
    let mut c = e.changes();
    c.note = String::new();
    c.confirmed = 19;
    s.save_appt(&e, &c).unwrap();
}

#[test]
fn new_appointment_from_the_book() {
    let mut s = session();
    // A run that stopped partway leaves its appointment and the overlap setting behind: put both back first.
    s.db.execute("DELETE FROM appointment WHERE PatNum = 21 AND AptDateTime = '2026-01-13 12:00:00' AND Pattern = '//////'", ()).unwrap();
    s.db.execute("UPDATE preference SET ValueString = '1' WHERE PrefName = 'ApptsAllowOverlap'", ()).unwrap();
    let at = |h, m| chrono::NaiveDate::from_ymd_opt(2026, 1, 13).unwrap().and_hms_opt(h, m, 0).unwrap();
    // Dr. Albert's operatory at 12:00, which is free; Bob Zarren.
    let e = s.appt_edit_new(21, 1, at(12, 0)).unwrap();
    assert!(e.is_new && e.title.starts_with("Edit Appointment - Bob Zarren on Tuesday, 1/13/2026 12:00:00 PM | OP-1"), "{}", e.title);
    assert_eq!((e.appt.prov_num, e.appt.op, e.appt.apt_status), (1, 1, ApptStatus::Scheduled), "the provider scheduled there");
    assert_eq!(e.appt.pattern, "//////", "default length without procedures");
    let c = e.changes();
    let num = s.save_appt(&e, &c).unwrap();
    let saved = s.db.select_one::<Appointment>(num).unwrap().unwrap();
    assert_eq!((saved.pat_num, saved.op, saved.confirmed), (21, 1, 19));
    let hist = s.db.select::<HistAppointment>("WHERE AptNum = ?", (num,)).unwrap();
    assert_eq!(hist.len(), 1);
    assert_eq!(hist[0].hist_appt_action, HistAppointmentAction::Created);
    let log = s.db.select::<SecurityLog>("WHERE FKey = ? AND PermType = ?", (num, EnumPermType::AppointmentCreate.0)).unwrap();
    assert!(log[0].log_text.starts_with("1/13/2026 12:00:00 PM, "), "{}", log[0].log_text);
    // The demo allows overlapping appointments, as 24.3 then does: any start is free.
    let mut free = saved.clone();
    free.apt_num = 0;
    free.apt_date_time = at(12, 10);
    assert!(s.appt_start_is_free(&free).unwrap());
    // Without that setting, a start inside another appointment is not free, and a long one is shortened to end where the
    // next begins (13:00).
    s.db.execute("UPDATE preference SET ValueString = '0' WHERE PrefName = 'ApptsAllowOverlap'", ()).unwrap();
    let mut overlap = saved.clone();
    overlap.apt_num = 0;
    overlap.apt_date_time = at(12, 10);
    assert!(!s.appt_start_is_free(&overlap).unwrap());
    let mut long = saved.clone();
    long.pattern = "/".repeat(24); // two hours, into the 13:00 extraction
    assert!(s.shorten_to_fit(&mut long).unwrap());
    assert_eq!(long.pattern.len(), 12, "shortened to an hour");
    s.db.execute("UPDATE preference SET ValueString = '1' WHERE PrefName = 'ApptsAllowOverlap'", ()).unwrap();
    s.db.execute("DELETE FROM appointment WHERE AptNum = ?", (num,)).unwrap();
}

fn count(s: &mut Session, perm: EnumPermType, sql: &str, apt: i64) -> usize {
    s.db.query::<SecurityLog>(&format!("SELECT * FROM securitylog WHERE FKey = ? AND PermType = ? AND {sql}"), (apt, perm.0)).unwrap().len()
}

#[test]
fn appointment_status_unscheduled_and_broken() {
    let mut s = session();
    let at = chrono::NaiveDate::from_ymd_opt(2026, 1, 13).unwrap().and_hms_opt(16, 0, 0).unwrap();
    // Left by an earlier run that stopped partway.
    s.db.execute("DELETE FROM appointment WHERE PatNum = 21 AND AptDateTime = '2026-01-13 16:00:00'", ()).unwrap();
    let e = s.appt_edit_new(21, 2, at).unwrap();
    let num = s.save_appt(&e, &e.changes()).unwrap();
    // To the unscheduled list: saved, with Save's extra entry.
    let e = s.appt_edit(num).unwrap();
    let mut c = e.changes();
    c.status = ApptStatus::UnschedList;
    s.save_appt(&e, &c).unwrap();
    assert_eq!(s.db.select_one::<Appointment>(num).unwrap().unwrap().apt_status, ApptStatus::UnschedList);
    assert_eq!(count(&mut s, EnumPermType::AppointmentMove, "LogText = ', 1/13/2026 4:00:00 PM, Sent to Unscheduled List'", num), 1);
    // Broken: the demo charts a Missed or Cancelled procedure, so the type must be chosen first; nothing changes without it.
    let e = s.appt_edit(num).unwrap();
    let mut c = e.changes();
    c.status = ApptStatus::Broken;
    let err = s.save_appt(&e, &c).unwrap_err().to_string();
    assert_eq!(err, "Please select a broken procedure type.");
    assert_eq!(s.db.select_one::<Appointment>(num).unwrap().unwrap().apt_status, ApptStatus::UnschedList);
    // The delete keeps the note as a commlog when asked, as 24.3 does.
    // A run that failed after this point leaves its saved note behind; this check counts only the new one.
    let before: i64 = s.db.rows("SELECT IFNULL(MAX(CommlogNum),0) FROM commlog", ()).unwrap()[0][0].as_i64();
    s.db.execute("UPDATE appointment SET Note = 'Bring the x-rays.' WHERE AptNum = ?", (num,)).unwrap();
    s.delete_appt(num, true).unwrap();
    assert!(s.db.select_one::<Appointment>(num).unwrap().is_none());
    let hist = s.db.select::<HistAppointment>("WHERE AptNum = ? ORDER BY HistApptNum", (num,)).unwrap();
    assert_eq!(hist.last().unwrap().hist_appt_action, HistAppointmentAction::Deleted);
    assert_eq!(count(&mut s, EnumPermType::AppointmentDelete, "LogText = 'Delete for date/time: 1/13/2026 4:00:00 PM'", num), 1);
    assert_eq!(count(&mut s, EnumPermType::AppointmentMove, "1", num), 0, "earlier entries no longer point at the deleted row");
    let kept = s.db.select::<Commlog>("WHERE PatNum = 21 AND Note = 'Deleted Appt. & saved note: Bring the x-rays.' AND CommlogNum > ?", (before,)).unwrap();
    assert_eq!(kept.len(), 1);
    s.db.execute("DELETE FROM commlog WHERE CommlogNum = ?", (kept[0].commlog_num,)).unwrap();
}

#[test]
fn appointment_cancel_and_required_procedure() {
    let mut s = session();
    let at = chrono::NaiveDate::from_ymd_opt(2026, 1, 13).unwrap().and_hms_opt(16, 30, 0).unwrap();
    let e = s.appt_edit_new(21, 1, at).unwrap();
    // The demo requires a procedure on scheduled appointments.
    assert!(s.needs_a_procedure(ApptStatus::Scheduled, 0).unwrap());
    assert!(!s.needs_a_procedure(ApptStatus::Scheduled, 1).unwrap());
    assert!(!s.needs_a_procedure(ApptStatus::UnschedList, 0).unwrap());
    // Saved, then cancelled: taken away again, with 24.3's entry.
    let num = s.save_appt(&e, &e.changes()).unwrap();
    s.cancel_new_appt(&e, Some(num)).unwrap();
    assert!(s.db.select_one::<Appointment>(num).unwrap().is_none());
    // Its entry no longer points at the row, as with every entry of a deleted appointment.
    let log = s.db.select::<SecurityLog>("WHERE PatNum = 21 AND PermType = ? AND LogText = 'Create cancel for date/time: 1/13/2026 4:30:00 PM' ORDER BY SecurityLogNum DESC", (EnumPermType::AppointmentEdit.0,)).unwrap();
    assert_eq!(log[0].f_key, 0);
}
