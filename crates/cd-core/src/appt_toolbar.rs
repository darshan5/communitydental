//! The Appointments module's toolbar on the appointment selected in the book: Unsched, Break, Complete and Delete
//! (ControlAppt's butUnsched_Click, butBreak_Click, butComplete_Click and butDelete_Click, with AppointmentL's helpers
//! and Appointments.CompleteClick). The questions are the screen's; each step here is one 24.3 runs between them.
use crate::appt_break::BreakTo;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Local, NaiveDateTime};

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this appointment."))
}

/// DateTime.ToString() as 24.3's entries write it.
pub(crate) fn dt(t: NaiveDateTime) -> String {
    t.format("%-m/%-d/%Y %-I:%M:%S %p").to_string()
}

/// How Break starts: a plain question, or FormApptBreak when a broken procedure is charted (BrokenApptProcedure).
/// ProcedureL.DoRemoveCompletedProcs for Complete: what happens to completed procedures whose provider differs from
/// the appointment's.
/// Which of DoRemoveCompletedProcs' question or messages applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProvsKind {
    /// No completed procedure changes provider (or the global lock date stops it quietly): they keep theirs.
    Keep,
    /// The Yes/No question.
    Ask,
    /// A message, then they keep their providers.
    OnClaim,
    PaySplit,
    NotAuthorized(EnumPermType),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompleteProvs {
    /// None differ (or a global lock date covers them): they are left as they are.
    Keep,
    /// A message, then they are left as they are.
    Info(String),
    /// Yes/No: change their provider to the appointment's.
    Ask(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookBreak {
    /// "Break appointment?" OK or Cancel.
    Confirm,
    /// FormApptBreak, with which of Missed and Cancelled may be chosen.
    Options { missed_ok: bool, cancelled_ok: bool },
}

impl Session {
    /// The selected appointment, as each button reads it first.
    fn book_appt(&mut self, apt_num: i64) -> Result<Appointment> {
        if apt_num <= 0 {
            return fail("Please select an appointment first.");
        }
        match self.db.select_one::<Appointment>(apt_num)? {
            Some(a) => Ok(a),
            None => fail("Selected appointment no longer exists."),
        }
    }

    fn procs_for_single(&mut self, appt: &Appointment) -> Result<Vec<Procedure>> {
        let col = if appt.apt_status == ApptStatus::Planned { "PlannedAptNum" } else { "AptNum" };
        Ok(self.db.select::<Procedure>(&format!("WHERE {col} = ? ORDER BY ProcNum"), (appt.apt_num,))?)
    }

    /// PatRestrictionL.IsRestricted for appointment scheduling.
    fn refuse_if_sched_restricted(&mut self, pat_num: i64) -> Result<()> {
        if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
            return fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        Ok(())
    }

    /// AppointmentL.ValidateApptUnsched.
    fn validate_unsched(&mut self, appt: &Appointment) -> Result<()> {
        if appt.apt_status == ApptStatus::Complete {
            self.require(EnumPermType::AppointmentCompleteEdit)?;
        } else {
            self.require(EnumPermType::AppointmentMove)?;
        }
        self.refuse_if_sched_restricted(appt.pat_num)?;
        if matches!(appt.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            return fail("Patient Notes cannot be sent to the Unscheduled List.");
        }
        Ok(())
    }

    /// DoApptBreakRequired: with BrokenApptRequiredOnMove a scheduled appointment must be broken first (FrmApptBreakRequired).
    fn refuse_break_required(&mut self, appt: &Appointment) -> Result<()> {
        if self.db.pref("BrokenApptRequiredOnMove")?.as_deref() == Some("1") && appt.apt_status == ApptStatus::Scheduled {
            return not_built("Breaking an appointment before it is moved off the book (Setup, Appointments, BrokenApptRequiredOnMove)");
        }
        Ok(())
    }

    /// Appointments.SetAptStatus: the status (and no operatory on the unscheduled list), callback alerts gone unless
    /// scheduled, and the history entry unless the caller writes its own.
    fn set_apt_status(&mut self, apt_num: i64, status: ApptStatus, suppress_history: bool) -> Result<()> {
        let op = if status == ApptStatus::UnschedList { ", Op = 0" } else { "" };
        self.db.execute(&format!("UPDATE appointment SET AptStatus = ?{op} WHERE AptNum = ?"), (status.0, apt_num))?;
        if status != ApptStatus::Scheduled {
            self.delete_callback_alerts(apt_num)?;
        }
        if !suppress_history {
            self.history_entry_for(apt_num, HistAppointmentAction::Changed)?;
        }
        Ok(())
    }

    /// AppointmentL.SetApptUnschedHelper. `previous` is the time stamp the appointment had when it was read.
    fn set_appt_unsched(&mut self, appt: &Appointment, previous: NaiveDateTime) -> Result<()> {
        self.set_apt_status(appt.apt_num, ApptStatus::UnschedList, false)?;
        let text = format!("{}, {}, Sent to Unscheduled List", appt.proc_descript, dt(appt.apt_date_time));
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentMove, appt.pat_num, &text, appt.apt_num, previous)?;
        self.recall_synch_scheduled(appt.pat_num)
    }

    // ---- Unsched -------------------------------------------------------------------------------------------------

    /// Unsched's checks. True when UnscheduledListNoRecalls refuses a recall appointment: the screen then asks
    /// "Delete appointment instead?". Otherwise it asks "Send Appointment to Unscheduled List?" and calls book_unsched.
    pub fn book_unsched_check(&mut self, apt_num: i64) -> Result<bool> {
        let a = self.book_appt(apt_num)?;
        if matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            return fail("Patient Notes cannot be sent to the Unscheduled List.");
        }
        self.validate_unsched(&a)?;
        let procs: Vec<i64> = self.procs_for_single(&a)?.iter().map(|p| p.proc_num).collect();
        self.is_recall_appointment(&a, &procs)
    }

    /// After "Send Appointment to Unscheduled List?".
    pub fn book_unsched(&mut self, apt_num: i64) -> Result<()> {
        let a = self.book_appt(apt_num)?;
        self.refuse_break_required(&a)?;
        self.set_appt_unsched(&a, a.date_t_stamp)
    }

    // ---- Break ---------------------------------------------------------------------------------------------------

    /// Break's checks, and how it goes on.
    pub fn book_break_start(&mut self, apt_num: i64) -> Result<BookBreak> {
        if self.db.pref("BrokenApptAdjustment")?.as_deref() == Some("1") && self.db.pref("BrokenAppointmentAdjustmentType")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) == 0 {
            return fail("Broken appointment adjustment type is not setup yet.  Please go to Setup | Appointment | Appts Preferences to fix this.");
        }
        let a = self.book_appt(apt_num)?;
        if a.apt_status == ApptStatus::Complete {
            self.require(EnumPermType::AppointmentCompleteEdit)?;
        } else {
            self.require(EnumPermType::AppointmentEdit)?;
        }
        if matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            return fail("Patient Notes cannot be broken.");
        }
        Ok(match self.break_choices(&a)? {
            Some((missed_ok, cancelled_ok)) => BookBreak::Options { missed_ok, cancelled_ok },
            None => BookBreak::Confirm,
        })
    }

    /// FormApptBreak's Unsched button with UnscheduledListNoRecalls: true when it asks to delete instead.
    pub fn book_break_recall_refused(&mut self, apt_num: i64) -> Result<bool> {
        let a = self.book_appt(apt_num)?;
        let procs: Vec<i64> = self.procs_for_single(&a)?.iter().map(|p| p.proc_num).collect();
        self.is_recall_appointment(&a, &procs)
    }

    /// AppointmentL.BreakApptHelper up to FormProcBroken: the status, the entry, and the broken procedure charted when
    /// `code` is given. Returns (the appointment as it was read, the procedure for FormProcBroken).
    pub fn book_break(&mut self, apt_num: i64, code: Option<&ProcedureCode>, to: BreakTo) -> Result<(Appointment, Option<i64>)> {
        let a = self.book_appt(apt_num)?;
        self.book_break_with(a, code, to)
    }

    /// BrokenApptRequiredOnMove in the middle of a move (MoveAppointment): BreakApptHelper on the appointment as 24.3
    /// holds it then, with its new time and operatory (they show in the entry and the procedure's note).
    pub fn book_break_moved(&mut self, apt_num: i64, op_num: i64, at: chrono::NaiveDateTime, code: Option<&ProcedureCode>) -> Result<(Appointment, Option<i64>)> {
        let mut a = self.book_appt(apt_num)?;
        a.apt_date_time = at;
        a.op = op_num;
        self.book_break_with(a, code, BreakTo::ApptBook)
    }

    fn book_break_with(&mut self, a: Appointment, code: Option<&ProcedureCode>, to: BreakTo) -> Result<(Appointment, Option<i64>)> {
        self.check_break(&a, to, code.map(|c| c.code_num))?;
        let previous = a.date_t_stamp;
        let suppress = code.is_some_and(|c| c.proc_code == "D9986" || c.proc_code == "D9987");
        self.set_apt_status(a.apt_num, ApptStatus::Broken, suppress)?;
        // The appointment's status is Broken by now, so 24.3 always writes this one as AppointmentEdit.
        let text = format!("{}, {}, Broken from the Appts module.", a.proc_descript, dt(a.apt_date_time));
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentEdit, a.pat_num, &text, a.apt_num, previous)?;
        let proc = match code {
            Some(c) => Some(self.chart_broken_proc(&a, c)?),
            None => None,
        };
        Ok((a, proc))
    }

    /// The end of BreakApptHelper (after FormProcBroken and the commlog) and FormApptBreak's choice. `appt` is the
    /// appointment as book_break read it. A message when the unscheduled list refused it (it stays broken).
    pub fn book_break_finish(&mut self, appt: &Appointment, to: BreakTo) -> Result<Option<String>> {
        // BreakApptHelper's end: the ApptBreak automation, then the recall dates.
        self.automation_trigger(cd_model::EnumAutomationTrigger::ApptBreak, None, appt.pat_num, 0, &crate::automation::TriggerObj::None)?;
        self.recall_synch_scheduled(appt.pat_num)?;
        if to == BreakTo::Unsched {
            let mut now = appt.clone();
            now.apt_status = ApptStatus::Broken;
            if let Err(e) = self.validate_unsched(&now) {
                return Ok(Some(e.0));
            }
            self.set_appt_unsched(appt, appt.date_t_stamp)?;
        }
        if to == BreakTo::Pinboard {
            // AppointmentL.ValidateApptToPinboard; the screen then puts it on the pinboard.
            if let Err(e) = self.require(EnumPermType::AppointmentMove) {
                return Ok(Some(e.0));
            }
            if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (appt.pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
                return Ok(Some("Not allowed due to patient restriction\r\nAppointment Scheduling".into()));
            }
        }
        Ok(None)
    }

    // ---- Complete ------------------------------------------------------------------------------------------------

    /// Complete (butComplete_Click and Appointments.CompleteClick), all at once: it asks nothing.
    pub fn book_complete(&mut self, apt_num: i64) -> Result<()> {
        // Without the screen's question: a provider change on completed procedures is refused, as before.
        if let CompleteProvs::Ask(_) = self.book_complete_provs(apt_num)? {
            return not_built("Changing the provider of procedures already complete on the appointment");
        }
        self.book_complete_answered(apt_num, false)
    }

    /// ProcedureL.DoRemoveCompletedProcs: the completed procedures whose provider the appointment would change, and what
    /// the screen shows about them before Complete.
    pub fn book_complete_provs(&mut self, apt_num: i64) -> Result<CompleteProvs> {
        let a = self.book_appt(apt_num)?;
        let procs = self.db.select::<Procedure>("WHERE AptNum = ? AND ProcStatus = ? ORDER BY ProcNum", (a.apt_num, ProcStat::C.0))?;
        Ok(match self.complete_provs_kind(&a, &procs)? {
            ProvsKind::Keep => CompleteProvs::Keep,
            ProvsKind::Ask => CompleteProvs::Ask("The appointment provider does not match the provider on at least one completed procedure.\r\nChange the provider on the completed procedure(s) to match the provider on the appointment?".into()),
            ProvsKind::OnClaim => CompleteProvs::Info("The appointment provider does not match the provider on at least one procedure that is attached to a claim.\r\nThe provider on the procedure(s) cannot be changed.".into()),
            ProvsKind::PaySplit => CompleteProvs::Info("The appointment provider does not match the provider on at least one completed procedure.\r\nThe procedure provider cannot be changed to match the appointment provider because the paysplit provider would no longer match.  Any change to the provider on the completed procedure(s) or paysplit(s) will have to be made manually.".into()),
            ProvsKind::NotAuthorized(perm) => CompleteProvs::Info(format!(
                "The appointment provider does not match the provider on at least one completed procedure.\r\nNot authorized for: {}\r\nAny change to the provider on the completed procedure(s) will have to be made manually.",
                crate::setup_security::tree::perm_desc(perm.0)
            )),
        })
    }

    /// ProcedureL.DoRemoveCompletedProcs for an appointment (with its new providers) and its completed procedures: which
    /// of its question or messages applies.
    pub(crate) fn complete_provs_kind(&mut self, a: &Appointment, completed: &[Procedure]) -> Result<ProvsKind> {
        let mut differ = vec![];
        for p in completed.iter().filter(|p| p.proc_status == ProcStat::C && p.apt_num == a.apt_num) {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            if crate::appt_complete::prov_from_appt(a, &code) != p.prov_num {
                differ.push(p.clone());
            }
        }
        if differ.is_empty() {
            return Ok(ProvsKind::Keep);
        }
        let nums = differ.iter().map(|p| p.proc_num.to_string()).collect::<Vec<_>>().join(",");
        if self.db.pref("ProcProvChangesClaimProcWithClaim")?.as_deref() == Some("1") {
            let cps = self.db.query::<ClaimProc>(&format!("SELECT * FROM claimproc WHERE ProcNum IN ({nums})"), ())?;
            if cps.iter().any(|c| matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapClaim)) {
                return Ok(ProvsKind::OnClaim);
            }
        }
        if !self.db.query::<PaySplit>(&format!("SELECT * FROM paysplit WHERE ProcNum IN ({nums})"), ())?.is_empty() {
            return Ok(ProvsKind::PaySplit);
        }
        for p in &differ {
            // GroupPermissions.SwitchExistingPermissionIfNeeded and Procedures.GetDateForPermCheck.
            let (perm, date) = if matches!(p.proc_status, ProcStat::EO | ProcStat::EC) { (EnumPermType::ProcExistingEdit, p.date_entry_c) } else { (EnumPermType::ProcCompleteEdit, p.proc_date) };
            if self.global_date_lock_with(perm, date, 0, -1.0).is_err() {
                return Ok(ProvsKind::Keep);
            }
            if !self.proc_compl_edit_authorized(p)? {
                return Ok(ProvsKind::NotAuthorized(perm));
            }
        }
        Ok(ProvsKind::Ask)
    }

    /// Complete with DoRemoveCompletedProcs answered: `change_provs` true when completed procedures go through the
    /// completion again, taking the appointment's provider (Yes to book_complete_provs' question).
    pub fn book_complete_answered(&mut self, apt_num: i64, change_provs: bool) -> Result<()> {
        self.require(EnumPermType::AppointmentEdit)?;
        let a = self.book_appt(apt_num)?;
        let today = self.today();
        let date = a.apt_date_time.date();
        if date > today && self.db.pref("ApptAllowFutureComplete")?.as_deref() != Some("1") {
            return fail("Not allowed to set future appointments complete.");
        }
        let procs = self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (a.apt_num,))?;
        let mut hidden = vec![];
        for p in &procs {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            if self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
                hidden.push(code.proc_code);
            }
        }
        if !hidden.is_empty() {
            return fail(format!("Cannot complete appointment because the following procedures are in a hidden category: {}", hidden.join(", ")));
        }
        let is_note = matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted);
        if !is_note && self.db.pref("ApptAllowEmptyComplete")?.as_deref() != Some("1") && procs.is_empty() {
            return fail("Appointments without procedures attached cannot be set complete.");
        }
        if a.apt_status == ApptStatus::PtNoteCompleted {
            return Ok(());
        }
        let any_bypass = !self.db.select::<ProcedureCode>("WHERE BypassGlobalLock = ? LIMIT 1", (BypassLockStatus::BypassIfZero.0,))?.is_empty();
        if any_bypass {
            for p in &procs {
                self.require_dated(EnumPermType::ProcComplCreate, date, p.code_num, p.proc_fee)?;
            }
        } else {
            self.require_dated(EnumPermType::ProcComplCreate, date, 0, -1.0)?;
        }
        if !procs.is_empty() && date > today && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
            return fail("Not allowed to set procedures complete with future dates.");
        }
        self.check_term_dates(&a, true)?;
        self.check_complete_late_with(&a, &procs, true)?;
        let previous = a.date_t_stamp;
        let user = self.user.clone();
        if a.apt_status == ApptStatus::PtNote {
            self.set_apt_status(a.apt_num, ApptStatus::PtNoteCompleted, false)?;
            let text = format!("{}, Patient NOTE Set Complete", dt(a.apt_date_time));
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentEdit, a.pat_num, &text, a.apt_num, previous)?;
        } else {
            let (plan1, plan2) = self.pri_sec_plans(a.pat_num)?;
            // Appointments.SetAptStatusComplete.
            self.db.execute("UPDATE appointment SET AptStatus = ?, InsPlan1 = ?, InsPlan2 = ? WHERE AptNum = ?", (ApptStatus::Complete.0, plan1, plan2, a.apt_num))?;
            self.delete_callback_alerts(a.apt_num)?;
            self.history_entry_for(a.apt_num, HistAppointmentAction::Changed)?;
            let mut now = a.clone();
            now.apt_status = ApptStatus::Complete;
            now.ins_plan1 = plan1;
            now.ins_plan2 = plan2;
            // TryAddPerVisitProcCodesToAppt (it completes what is on the appointment when it adds codes), then
            // SetCompleteInAppt.
            if !self.try_add_per_visit(&now, a.apt_status)?.is_empty() {
                // UpdateProcDescriptForAppts changed the appointment object 24.3 goes on with.
                if let Some(fresh) = self.db.select_one::<Appointment>(a.apt_num)? {
                    now.proc_descript = fresh.proc_descript;
                    now.procs_colored = fresh.procs_colored;
                }
            }
            self.set_complete_in_appt_opt(&now, !change_provs)?;
            let perm = if a.apt_status == ApptStatus::Complete { EnumPermType::AppointmentCompleteEdit } else { EnumPermType::AppointmentEdit };
            let text = format!("{}, {}, Set Complete", now.proc_descript, dt(a.apt_date_time));
            security_log::write_full(&mut self.db, &user, perm, a.pat_num, &text, a.apt_num, previous)?;
        }
        self.recall_synch_scheduled(a.pat_num)?;
        // The automations after CompleteClick: ApptComplete when it just became complete, then ProcedureComplete with the
        // appointment's procedures (a patient note completes no procedures).
        let none = crate::automation::TriggerObj::None;
        if !is_note && a.apt_status != ApptStatus::Complete {
            self.automation_trigger(EnumAutomationTrigger::ApptComplete, None, a.pat_num, 0, &none)?;
        }
        let code_nums: Vec<i64> = procs.iter().map(|p| p.code_num).collect();
        let codes = self.automation_codes_of(&code_nums)?;
        self.automation_trigger(EnumAutomationTrigger::ProcedureComplete, Some(&codes), a.pat_num, 0, &none)?;
        // Procedures.AfterProcsSetComplete with the appointment's procedures as they were read before (sales tax).
        self.after_procs_set_complete(&procs)?;
        // Ledgers.ComputeAging, so the balances are current.
        let guarantor = self.db.select_one::<Patient>(a.pat_num)?.map_or(a.pat_num, |p| p.guarantor);
        self.compute_aging(guarantor)
    }

    /// The plans of PatPlans.GetOrdinal(Primary) and (Secondary): the first and second dental plans by ordinal.
    fn pri_sec_plans(&mut self, pat_num: i64) -> Result<(i64, i64)> {
        let patplans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,))?;
        let mut dental = vec![];
        for pp in &patplans {
            let plan_num = self.db.select_one::<InsSub>(pp.ins_sub_num)?.map_or(0, |s| s.plan_num);
            let medical = self.db.select_one::<InsPlan>(plan_num)?.is_some_and(|p| p.is_medical);
            if !medical {
                dental.push(plan_num);
            }
        }
        Ok((dental.first().copied().unwrap_or(0), dental.get(1).copied().unwrap_or(0)))
    }

    // ---- Delete --------------------------------------------------------------------------------------------------

    /// Delete's checks. The screen then asks "Delete Patient Note?" or "Delete Appointment?" (not when it came from
    /// another button), and whether to keep the note (Commlogs.GetDeleteApptCommlogMessage) when there is one.
    pub fn book_delete_check(&mut self, apt_num: i64) -> Result<Appointment> {
        let a = self.book_appt(apt_num)?;
        if a.apt_status == ApptStatus::Complete {
            self.require(EnumPermType::AppointmentCompleteDelete)?;
        } else {
            self.require(EnumPermType::AppointmentDelete)?;
        }
        let attached: Vec<i64> = self.db.select::<Procedure>("WHERE AptNum = ?", (a.apt_num,))?.iter().map(|p| p.proc_num).collect();
        if let Some(msg) = self.completed_appt_guard(&a, &attached, "delete the appointment")? {
            return fail(msg);
        }
        Ok(a)
    }

    /// The delete itself, after the questions. With BrokenApptRequiredOnMove a scheduled appointment is broken first:
    /// the screen calls book_delete_notes, FrmApptBreakRequired and the break, then book_delete_remove.
    pub fn book_delete(&mut self, apt_num: i64, keep_note: bool) -> Result<()> {
        let a = self.book_delete_notes(apt_num, keep_note)?;
        self.refuse_break_required(&a)?;
        self.book_delete_remove(apt_num)
    }

    /// The delete's commlog (the note kept) and entry, which 24.3 writes before it asks for the required break.
    pub fn book_delete_notes(&mut self, apt_num: i64, keep_note: bool) -> Result<Appointment> {
        let a = self.book_delete_check(apt_num)?;
        let is_note = matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted);
        if keep_note && !a.note.is_empty() {
            let note = if is_note {
                format!("Deleted Patient NOTE from schedule, saved copy: {}", a.note)
            } else if a.proc_descript.is_empty() {
                format!("Deleted Appointment & saved note: {}", a.note)
            } else {
                format!("Deleted Appointment & saved note: {}: {}", a.proc_descript, a.note)
            };
            let comm_type = self.comm_types(false)?.iter().find(|d| d.item_value == "APPT").map_or(0, |d| d.def_num);
            let mut log = Commlog { pat_num: a.pat_num, comm_date_time: Local::now().naive_local(), comm_type, note, user_num: self.user.user_num, ..Default::default() };
            self.db.insert(&mut log)?;
        }
        let (perm, what) = if is_note {
            (EnumPermType::AppointmentEdit, "NOTE Deleted")
        } else if a.apt_status == ApptStatus::Complete {
            (EnumPermType::AppointmentCompleteDelete, "Deleted")
        } else {
            (EnumPermType::AppointmentDelete, "Deleted")
        };
        let text = format!("{}, {}, {what}", a.proc_descript, dt(a.apt_date_time));
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, perm, a.pat_num, &text, a.apt_num, a.date_t_stamp)?;
        Ok(a)
    }

    /// Appointments.Delete and the recall dates, the end of Delete.
    pub fn book_delete_remove(&mut self, apt_num: i64) -> Result<()> {
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        self.remove_appt(&a)?;
        self.recall_synch_scheduled(a.pat_num)
    }
}
