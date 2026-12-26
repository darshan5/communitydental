//! Dragging an appointment to another time or operatory in the book (ControlApptPanel.OnMouseUp, then
//! ControlAppt.contrApptPanel_ApptMoved, MoveAppointment and Appointments.MoveValidatedAppointment in 24.3), and
//! resizing one by its bottom edge. The questions 24.3 asks along the way are asked in its order; nothing is written
//! until every one has been answered.
use crate::appt_toolbar::dt;
use crate::estimates::InsData;
use crate::ins_hist::History;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDateTime, TimeDelta};

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program to move this appointment."))
}

/// A question the move asks, with its text.
#[derive(Clone, Debug, PartialEq)]
pub enum MoveQuestion {
    /// "Move Appointment?" Yes/No.
    Confirm,
    /// "Ask patient to arrive N minutes early at ..." OK only.
    ArriveInfo(String),
    /// "Ask patient to arrive N minutes early at ...?" Yes/No.
    ArriveEarly(String),
    /// FrmApptProvPrompt: "Change provider?" Yes/No.
    ChangeProvider,
    /// "Change length for new provider?" Yes/No.
    ChangeLength,
    /// The frequency conflicts, Yes/No.
    Frequency(String),
    /// "Reset Confirmation Status?" Yes/No.
    ResetConfirmation,
    /// The patient status change for a prospective operatory, OK/Cancel (Cancel moves on without changing it).
    Prospective(String),
}

impl MoveQuestion {
    pub fn text(&self) -> String {
        match self {
            MoveQuestion::Confirm => "Move Appointment?".into(),
            MoveQuestion::ArriveInfo(t) | MoveQuestion::ArriveEarly(t) | MoveQuestion::Frequency(t) | MoveQuestion::Prospective(t) => t.clone(),
            MoveQuestion::ChangeProvider => "Change provider?".into(),
            MoveQuestion::ChangeLength => "Change length for new provider?".into(),
            MoveQuestion::ResetConfirmation => "Reset Confirmation Status?".into(),
        }
    }
    /// An OK-only message rather than a question.
    pub fn is_info(&self) -> bool {
        matches!(self, MoveQuestion::ArriveInfo(_))
    }
    /// OK and Cancel rather than Yes and No.
    pub fn is_ok_cancel(&self) -> bool {
        matches!(self, MoveQuestion::Prospective(_))
    }
    fn key(&self) -> u8 {
        match self {
            MoveQuestion::Confirm => 0,
            MoveQuestion::ArriveInfo(_) => 1,
            MoveQuestion::ArriveEarly(_) => 2,
            MoveQuestion::ChangeProvider => 3,
            MoveQuestion::ChangeLength => 4,
            MoveQuestion::Frequency(_) => 5,
            MoveQuestion::ResetConfirmation => 6,
            MoveQuestion::Prospective(_) => 7,
        }
    }
}

/// The answers given so far (true for Yes or OK).
#[derive(Clone, Debug, Default)]
pub struct MoveAnswers(Vec<(u8, bool)>, Option<NaiveDateTime>);

impl MoveAnswers {
    pub fn answer(&mut self, q: &MoveQuestion, yes: bool) {
        self.0.push((q.key(), yes));
    }
    fn get(&self, q: &MoveQuestion) -> Option<bool> {
        self.0.iter().find(|(k, _)| *k == q.key()).map(|(_, v)| *v)
    }
    /// After the required break (BreakFirst): the appointment's DateTStamp from before the break. 24.3 moves its
    /// in-memory copy read before the break, so the move's log entries keep that time as DateTPrevious.
    pub fn set_stamp_before_break(&mut self, stamp: NaiveDateTime) {
        self.1 = Some(stamp);
    }
}

pub enum MoveStep {
    /// Moved (or nothing to do).
    Done,
    /// Ask this, then call again with the answer added.
    Ask(MoveQuestion),
    /// Stopped by a No, with nothing written.
    Stopped,
    /// A planned appointment scheduled while some of its procedures were on another appointment: 24.3 shows its
    /// message (PLANNED_ALREADY_ATTACHED) and opens Edit Appointment on the new one as new; Cancel deletes it, OK
    /// goes on with `planned_after_edit`.
    OpenNew(i64),
    /// BrokenApptRequiredOnMove, moving a scheduled appointment to another day: break it first (FrmApptBreakRequired
    /// and the break), then call again. Closing the break window ends the move.
    BreakFirst,
}

/// The message 24.3 shows before opening the new appointment.
pub const PLANNED_ALREADY_ATTACHED: &str = "One or more procedures could not be scheduled because they were already attached to another appointment. Someone probably forgot to update the planned appointment in the Chart Module.";

/// What the prospective operatory question would change: (question, the new status, "to" or "from").
fn prospective_change(old_op: Option<&Operatory>, op: &Operatory, pat: &Patient) -> Option<(MoveQuestion, PatientStatus, &'static str)> {
    if old_op.is_some_and(|o| o.set_prospective == op.set_prospective) {
        return None;
    }
    if op.set_prospective && pat.pat_status != PatientStatus::Prospective {
        Some((MoveQuestion::Prospective("Patient's status will be set to Prospective.".into()), PatientStatus::Prospective, "to"))
    } else if !op.set_prospective && pat.pat_status == PatientStatus::Prospective {
        Some((MoveQuestion::Prospective("Patient's status will change from Prospective to Patient.".into()), PatientStatus::Patient, "from"))
    } else {
        None
    }
}

impl Session {
    /// The OK of the prospective operatory question: recalls, the patient row and the PatientEdit entry, as 24.3 writes
    /// them at that point of the move.
    fn prospective_apply(&mut self, pat: &Patient, status: PatientStatus, dir: &str) -> Result<()> {
        let mut n = pat.clone();
        n.pat_status = status;
        let sender = if dir == "to" { "Appointment Module, Appointment moved to prospective operatory" } else { "Appointment Module, Appointment moved from prospective operatory" };
        self.update_recalls_from(&n, pat, sender)?;
        self.db.update(&n, pat)?;
        let text = format!(
            "Patient's status changed from {} to {} by moving the patient appointment {} a prospective operatory.",
            crate::automation::pat_status_description(pat.pat_status),
            crate::automation::pat_status_description(status),
            dir
        );
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::PatientEdit, pat.pat_num, &text, 0)
    }

    pub(crate) fn pref_is(&mut self, name: &str, v: &str) -> Result<bool> {
        Ok(self.db.pref(name)?.as_deref() == Some(v))
    }

    /// Appointments.GetBlockoutsOverlappingNoSchedule: the first blockout the appointment can't sit on, and whether it is
    /// an "NS" one.
    fn blocking_blockout(&mut self, a: &Appointment) -> Result<Option<bool>> {
        let date = a.apt_date_time.date().format("%Y-%m-%d").to_string();
        let blockouts = self.db.query::<Schedule>(
            "SELECT schedule.* FROM schedule INNER JOIN scheduleop ON scheduleop.ScheduleNum = schedule.ScheduleNum WHERE schedule.SchedDate = ? AND schedule.SchedType = ? AND scheduleop.OperatoryNum = ?",
            (date, ScheduleType::Blockout.0, a.op),
        )?;
        let start = a.apt_date_time;
        let end = start + TimeDelta::minutes(a.pattern.chars().count() as i64 * 5);
        let mut overlapping = vec![];
        for b in blockouts {
            let (bs, be) = (b.sched_date.and_time(chrono::NaiveTime::MIN) + b.start_time, b.sched_date.and_time(chrono::NaiveTime::MIN) + b.stop_time);
            if bs < end && start < be {
                overlapping.push(b);
            }
        }
        let mut ns = vec![];
        for b in &overlapping {
            if self.db.select_one::<Def>(b.blockout_type)?.is_some_and(|d| d.item_value.contains("NS")) {
                ns.push(true);
            }
        }
        if let Some(t) = self.db.select_one::<AppointmentType>(a.appointment_type_num)? {
            if !t.blockout_types.is_empty() {
                let allowed: Vec<i64> = t.blockout_types.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                for b in &overlapping {
                    if !allowed.contains(&b.blockout_type) {
                        let is_ns = self.db.select_one::<Def>(b.blockout_type)?.is_some_and(|d| d.item_value.contains("NS"));
                        ns.push(is_ns);
                    }
                }
            }
        }
        Ok(ns.first().copied())
    }

    /// Appointments.CalculatePattern from the appointment's procedures.
    pub(crate) fn pattern_for(&mut self, prov: i64, hyg: i64, procs: &[Procedure]) -> Result<String> {
        let mut parts = vec![];
        for p in procs {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            let who = if code.is_hygiene { hyg } else { prov };
            let note = self.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ? ORDER BY ProcCodeNoteNum LIMIT 1", (who, p.code_num))?.pop();
            parts.push(note.map_or(code.proc_time.clone(), |n| n.proc_time));
        }
        let pattern = if parts.is_empty() {
            let len: i64 = self.db.pref("AppointmentWithoutProcsDefaultLength")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            if len > 0 { "/".repeat((len / 5) as usize) } else { "//////".into() }
        } else {
            let (mut start, mut prov_time, mut end) = (String::new(), String::new(), String::new());
            for raw in parts.iter().filter(|p| !p.is_empty()) {
                let p = raw.to_uppercase();
                let lead = p.len() - p.trim_start_matches('/').len();
                if lead > start.len() {
                    start = "/".repeat(lead);
                }
                prov_time += p.trim_matches('/');
                if p.contains('X') {
                    let trail = p.len() - p.trim_end_matches('/').len();
                    if trail > end.len() {
                        end = "/".repeat(trail);
                    }
                }
            }
            let mut fin = format!("{start}{prov_time}{end}");
            fin.truncate(39);
            fin
        };
        if procs.is_empty() {
            return Ok(pattern);
        }
        let incr: i64 = self.db.pref("AppointmentTimeIncrement")?.and_then(|v| v.parse().ok()).unwrap_or(10);
        let mut out = String::new();
        for c in pattern.chars() {
            out.push(c);
            if incr == 10 {
                out.push(c);
            }
            if incr == 15 {
                out.push(c);
                out.push(c);
            }
        }
        if out.is_empty() {
            out = "/".into();
        }
        Ok(out)
    }

    /// FeeScheds.GetMedFeeSched: the medical plan with the lowest ordinal (under 10), else the dental schedule; with no
    /// primary plan, the patient's schedule, else the provider's.
    pub(crate) fn med_fee_sched(&mut self, data: &InsData, pat: &Patient, prov_num: i64) -> Result<i64> {
        let pri_sub = data.pat_plans.iter().find(|x| x.ordinal == 1).map_or(0, |x| x.ins_sub_num);
        if pri_sub != 0 {
            let mut ordinal = 10;
            let mut has_med = false;
            for pp in &data.pat_plans {
                let sub = data.sub(pp.ins_sub_num);
                if pp.ordinal < ordinal && data.plan(sub.plan_num).is_some_and(|x| x.is_medical) {
                    ordinal = pp.ordinal;
                    has_med = true;
                }
            }
            if !has_med {
                return Ok(self.fee_sched_for(data, prov_num));
            }
            let sub_num = data.pat_plans.iter().find(|x| x.ordinal == ordinal).map_or(0, |x| x.ins_sub_num);
            if let Some(plan) = data.plan(data.sub(sub_num).plan_num) {
                return Ok(plan.fee_sched);
            }
        }
        if pat.fee_sched != 0 {
            return Ok(pat.fee_sched);
        }
        if pat.pri_prov == 0 {
            // Providers.GetFirst(true): the first not hidden.
            return Ok(self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |x| x.fee_sched));
        }
        let first = self.db.select::<Provider>("ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |x| x.fee_sched);
        Ok(self.db.select_one::<Provider>(pat.pri_prov)?.map_or(first, |x| x.fee_sched))
    }

    /// Procedures.GetProcFee.
    pub fn proc_fee(&mut self, data: &InsData, pat: &Patient, p: &Procedure) -> Result<f64> {
        if p.date_complete.year() > 1880 && p.date_complete < self.today() && p.proc_status == ProcStat::C {
            return Ok(p.proc_fee);
        }
        let primary = data.pat_plans.iter().find(|x| x.ordinal == 1).and_then(|pp| data.plan(data.sub(pp.ins_sub_num).plan_num)).cloned();
        let mut fee = if self.pref_is("MedicalFeeUsedForNewProcs", "1")? && !p.medical_code.is_empty() {
            // The medical code's fee (ProcedureCodes.GetProcCode(MedicalCode): none when it isn't a code) from the medical
            // fee schedule.
            let sched = self.med_fee_sched(data, pat, p.prov_num)?;
            let med = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (p.medical_code.clone(),))?.first().map_or(0, |c| c.code_num);
            self.fee_amount0(data, med, sched, p.clinic_num, p.prov_num)?
        } else {
            let plan_sched = primary.as_ref().map_or(0, |x| x.fee_sched);
            let prov_for = if p.prov_num != 0 { p.prov_num } else { pat.pri_prov };
            let prov_sched = self.db.select_one::<Provider>(prov_for)?.map_or(0, |x| x.fee_sched);
            let sched = [plan_sched, pat.fee_sched, prov_sched].into_iter().find(|f| *f > 0).unwrap_or(0);
            self.fee_amount0(data, p.code_num, sched, p.clinic_num, p.prov_num)?
        };
        let pat_prov = if pat.pri_prov != 0 { pat.pri_prov } else { self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0) };
        let ucr_sched = self.db.select_one::<Provider>(pat_prov)?.map_or(0, |x| x.fee_sched);
        if let Some(plan) = &primary {
            if plan.plan_type == "p" {
                let ucr = self.fee_amount0(data, p.code_num, ucr_sched, p.clinic_num, p.prov_num)?;
                if fee < ucr || self.pref_is("InsPpoAlwaysUseUcrFee", "1")? {
                    fee = ucr;
                }
            }
            let uses_ucr = plan.exclusion_fee_rule == ExclusionRule::UseUcrFee || (plan.exclusion_fee_rule == ExclusionRule::PracticeDefault && self.pref_is("InsPlanUseUcrFeeForExclusions", "1")?);
            if uses_ucr {
                let pp = data.pat_plans.iter().find(|x| x.ordinal == 1).cloned().unwrap_or_default();
                let code = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default();
                if data.is_excluded(&code, plan.plan_num, pp.pat_plan_num) || data.percent(&code, &plan.plan_type, plan.plan_num, pp.pat_plan_num) == 0 {
                    fee = self.fee_amount0(data, p.code_num, ucr_sched, p.clinic_num, p.prov_num)?;
                }
            }
        }
        Ok(fee)
    }

    /// Procedures.ChangeProcInAppointment.
    pub(crate) fn change_proc_in_appt(&mut self, a: &Appointment, mut p: Procedure) -> Result<Procedure> {
        if !self.proc_compl_edit_authorized(&p)? {
            return Ok(p);
        }
        if p.proc_status != ProcStat::C {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            p.prov_num = crate::appt_complete::prov_from_appt(a, &code);
        }
        p.clinic_num = a.clinic_num;
        if p.proc_status == ProcStat::TP && a.apt_date_time.year() > 1 && ((p.planned_apt_num == a.apt_num && p.apt_num == 0) || a.apt_status != ApptStatus::Planned) {
            p.proc_date = a.apt_date_time.date();
        }
        Ok(p)
    }

    /// Procedures.SetProvidersInAppointment (with ShouldFeesChange for ProcFeeUpdatePrompt 0 and 1).
    fn set_providers_in_appt(&mut self, a: &Appointment, orig: &[Procedure]) -> Result<()> {
        let mut new = vec![];
        for p in orig {
            new.push(self.change_proc_in_appt(a, p.clone())?);
        }
        let changed = orig.iter().zip(&new).any(|(o, n)| o.prov_num != n.prov_num);
        let update_fees = changed && self.pref_is("ProcFeeUpdatePrompt", "1")?;
        if update_fees {
            let data = self.ins_data(a.pat_num)?;
            let pat = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
            for n in new.iter_mut() {
                if matches!(n.proc_status, ProcStat::C | ProcStat::EO | ProcStat::EC) {
                    let date = if n.proc_status == ProcStat::C { n.proc_date } else { n.date_entry_c };
                    if self.require_dated(EnumPermType::ProcCompleteEdit, date, 0, -1.0).is_err() {
                        continue;
                    }
                }
                n.proc_fee = self.proc_fee(&data, &pat, n)?;
            }
        }
        for (o, n) in orig.iter().zip(&new) {
            self.db.update(n, o)?;
        }
        Ok(())
    }

    /// The frequency conflicts (Procedures.CheckFrequency): procedure codes whose estimate on this date meets a
    /// frequency limitation.
    pub(crate) fn frequency_conflicts(&mut self, a: &Appointment, procs: &[Procedure]) -> Result<String> {
        let data = self.ins_data(a.pat_num)?;
        if data.pat_plans.is_empty() {
            return Ok(String::new());
        }
        let hist = self.hist_list(&data, a.pat_num, self.today(), -1)?;
        let nums = procs.iter().map(|p| p.proc_num.to_string()).collect::<Vec<_>>().join(",");
        let mut cps = if procs.is_empty() { vec![] } else { self.db.query::<ClaimProc>(&format!("SELECT * FROM claimproc WHERE ProcNum IN({nums})"), ())? };
        for c in cps.iter_mut() {
            c.proc_date = a.apt_date_time.date();
        }
        let mut out = String::new();
        for p in procs {
            let mut p = p.clone();
            p.proc_date = a.apt_date_time.date();
            self.compute_estimates(&p, &mut cps, false, &data, Some(History { hist: &hist, looped: &[] }), false)?;
            let hit = cps.iter().find(|c| c.proc_num == p.proc_num).is_some_and(|c| c.estimate_note.contains("Frequency Limitation"));
            if hit {
                if !out.is_empty() {
                    out += "\r\n";
                }
                out += &self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default();
            }
        }
        Ok(out)
    }

    /// Dropping an appointment at `op_num` and `at` (already rounded to the increment). Call again with each answer.
    pub fn appt_move(&mut self, apt_num: i64, op_num: i64, at: NaiveDateTime, answers: &MoveAnswers) -> Result<MoveStep> {
        let Some(mut old) = self.db.select_one::<Appointment>(apt_num)? else { return fail("Selected appointment no longer exists.") };
        if let Some(stamp) = answers.1 {
            old.date_t_stamp = stamp;
        }
        let mut a = old.clone();
        let is_note = matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted);
        if at == a.apt_date_time && op_num == a.op {
            return Ok(MoveStep::Done);
        }
        // The panel's checks.
        self.require(EnumPermType::AppointmentMove)?;
        if !is_note && a.apt_status == ApptStatus::Complete {
            self.require(EnumPermType::AppointmentCompleteEdit)?;
        }
        if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (a.pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
            return fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        if !is_note {
            match answers.get(&MoveQuestion::Confirm) {
                None => return Ok(MoveStep::Ask(MoveQuestion::Confirm)),
                Some(false) => return Ok(MoveStep::Stopped),
                Some(true) => {}
            }
        }
        a.apt_date_time = at;
        if a.apt_status == ApptStatus::Complete && at.date() != old.apt_date_time.date() {
            return fail("Not allowed to move completed appointments to a different day.");
        }
        if (at + TimeDelta::minutes(a.pattern.chars().count() as i64 * 5)).day() != at.day() {
            return fail("You cannot have an appointment that starts and ends on different days.");
        }
        // IsDoubleBooked (before the operatory changes, with the appointment's providers as they are).
        if let Some(m) = self.appt_double_booked(&a)? {
            return fail(m);
        }
        a.op = op_num;
        // MoveAppointment.
        let time_moved = a.apt_date_time != old.apt_date_time;
        let op_changed = a.op != old.op;
        let Some(op) = self.db.select_one::<Operatory>(a.op)? else { return fail("Invalid operatory") };
        let pat = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
        if at.date() != old.apt_date_time.date() && self.pref_is("BrokenApptRequiredOnMove", "1")? && a.apt_status == ApptStatus::Scheduled {
            // FrmApptBreakRequired, then BreakApptHelper (the screen's break flow); the move goes on afterwards with
            // the answers kept, finding the appointment broken as 24.3's in-memory copy is.
            return Ok(MoveStep::BreakFirst);
        }
        let dent = self.assigned_prov_for_spot(&op, false, a.apt_date_time)?;
        let hyg = self.assigned_prov_for_spot(&op, true, a.apt_date_time)?;
        if !is_note {
            if time_moved {
                if pat.ask_to_arrive_early > 0 {
                    a.date_time_asked_to_arrive = a.apt_date_time - TimeDelta::minutes(pat.ask_to_arrive_early as i64);
                    let q = MoveQuestion::ArriveInfo(format!("Ask patient to arrive {} minutes early at {}.", pat.ask_to_arrive_early, a.date_time_asked_to_arrive.format("%-I:%M %p")));
                    if answers.get(&q).is_none() {
                        return Ok(MoveStep::Ask(q));
                    }
                } else if a.date_time_asked_to_arrive.year() > 1880 && (old.apt_date_time - old.date_time_asked_to_arrive).num_minutes() > 0 {
                    let early = old.apt_date_time - old.date_time_asked_to_arrive;
                    a.date_time_asked_to_arrive = a.apt_date_time - early;
                    let mins = early.num_seconds() as f64 / 60.0;
                    let q = MoveQuestion::ArriveEarly(format!("Ask patient to arrive {} minutes early at {}?", mins, a.date_time_asked_to_arrive.format("%-I:%M %p")));
                    match answers.get(&q) {
                        None => return Ok(MoveStep::Ask(q)),
                        Some(false) => a.date_time_asked_to_arrive = old.date_time_asked_to_arrive,
                        Some(true) => {}
                    }
                } else {
                    a.date_time_asked_to_arrive = cd_model::table::MIN_DATETIME;
                }
            }
            if (dent != 0 && dent != a.prov_num) || (hyg != 0 && hyg != a.prov_hyg) {
                let prompt: i64 = self.db.pref("ApptModuleProviderPrompt")?.and_then(|v| v.parse().ok()).unwrap_or(0);
                let change = match prompt {
                    2 => true,
                    3 => false,
                    _ => match answers.get(&MoveQuestion::ChangeProvider) {
                        None => return Ok(MoveStep::Ask(MoveQuestion::ChangeProvider)),
                        Some(v) => v,
                    },
                };
                if change {
                    if dent != 0 {
                        a.prov_num = dent;
                    }
                    if hyg != 0 || self.pref_is("ApptSecondaryProviderConsiderOpOnly", "1")? {
                        a.prov_hyg = hyg;
                    }
                    a.is_hygiene = is_operatory_hygiene(a.is_hygiene, &op, dent, hyg);
                    let procs = self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (a.apt_num,))?;
                    let calc = self.pattern_for(a.prov_num, a.prov_hyg, &procs)?;
                    if a.pattern != calc && self.has_permission(EnumPermType::AppointmentResize)? && !a.time_locked {
                        match answers.get(&MoveQuestion::ChangeLength) {
                            None => return Ok(MoveStep::Ask(MoveQuestion::ChangeLength)),
                            Some(true) => a.pattern = calc,
                            Some(false) => {}
                        }
                    }
                }
            }
            self.check_term_dates(&a, false)?;
        }
        if self.pref_is("ApptsAllowOverlap", "1")? {
            if let Some(ns) = self.blocking_blockout(&a)? {
                return fail(if ns { "Appointment cannot be scheduled on a blockout marked as 'Block appointment scheduling'." } else { "Appointment type cannot be scheduled on this blockout." });
            }
        } else if self.appt_overlaps(&a, true, true)? {
            return fail("Appointment overlaps existing appointment or blockout.");
        }
        // With a discount plan, its frequency limitations instead of insurance's (ControlAppt).
        let discount_conflicts = self.dp_appt_conflicts(&a, a.apt_status == ApptStatus::Planned)?;
        if let Some(conflicts) = &discount_conflicts {
            if !conflicts.is_empty() {
                let q = MoveQuestion::Frequency(format!("This appointment will cause frequency conflicts for the following procedures:\r\n{conflicts}\r\nDo you want to continue?"));
                match answers.get(&q) {
                    None => return Ok(MoveStep::Ask(q)),
                    Some(false) => return Ok(MoveStep::Stopped),
                    Some(true) => {}
                }
            }
        } else if self.pref_is("InsChecksFrequency", "1")? {
            let col = if a.apt_status == ApptStatus::Planned { "PlannedAptNum" } else { "AptNum" };
            let procs = self.db.select::<Procedure>(&format!("WHERE {col} = ? ORDER BY ProcNum"), (a.apt_num,))?;
            let conflicts = self.frequency_conflicts(&a, &procs)?;
            if !conflicts.is_empty() {
                let q = MoveQuestion::Frequency(format!("Scheduling this appointment for this date will cause frequency conflicts for the following procedures:\r\n{conflicts}\r\nDo you want to continue?"));
                match answers.get(&q) {
                    None => return Ok(MoveStep::Ask(q)),
                    Some(false) => return Ok(MoveStep::Stopped),
                    Some(true) => {}
                }
            }
        }
        // Patient status: the prospective operatory question; OK writes at once, as 24.3 does.
        let old_op = self.db.select_one::<Operatory>(old.op)?;
        let mut prospective = None;
        if let Some((q, status, dir)) = prospective_change(old_op.as_ref(), &op, &pat) {
            match answers.get(&q) {
                None => return Ok(MoveStep::Ask(q)),
                Some(true) => prospective = Some((status, dir)),
                Some(false) => {}
            }
        }
        let mut old_status = old.apt_status;
        if a.apt_status == ApptStatus::Broken && (time_moved || op_changed) {
            if old_status == ApptStatus::Scheduled {
                old_status = ApptStatus::Broken;
            }
            a.apt_status = ApptStatus::Scheduled;
        }
        a.clinic_num = if op.clinic_num == 0 { pat.clinic_num } else { op.clinic_num };
        let first_confirmed = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder LIMIT 1", (DefCat::ApptConfirmed.0,))?.first().map_or(0, |d| d.def_num);
        if a.apt_date_time != old.apt_date_time && a.confirmed != first_confirmed && a.apt_date_time.date() != self.today() {
            if self.pref_is("ApptConfirmAutoEnabled", "1")? || self.pref_is("ApptThankYouAutoEnabled", "1")? {
                return not_built("Moving appointments with automated eConfirmations or eThankYous on");
            }
            match answers.get(&MoveQuestion::ResetConfirmation) {
                None => return Ok(MoveStep::Ask(MoveQuestion::ResetConfirmation)),
                Some(true) => a.confirmed = first_confirmed,
                Some(false) => {}
            }
        }
        if op_changed && !a.is_hygiene {
            a.is_hygiene = op.is_hygiene;
        }
        if self.db.pref("ApptSchedEnforceSpecialty")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) != 0 {
            return not_built("Moving appointments when clinic specialties are enforced");
        }
        // The prospective operatory answer's writes (24.3 makes them right after the question).
        if let Some((status, dir)) = prospective {
            self.prospective_apply(&pat, status, dir)?;
        }
        // The procedures as they were before the move, for the second provider pass ContrAppt makes.
        let procs_before = self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (a.apt_num,))?;
        // Appointments.Update.
        let mut old_for_update = old.clone();
        old_for_update.apt_status = old_status;
        if self.db.update(&a, &old_for_update)? {
            // Signalods.SetInvalidAppt in Appointments.Update, then the caller's history entry.
            self.set_invalid_appt(&a, &old_for_update)?;
            self.history_entry_for(a.apt_num, HistAppointmentAction::Changed)?;
        }
        // Appointments.TryAddPerVisitProcCodesToAppt, right after the update (it changes the appointment's description).
        if !self.try_add_per_visit(&a, old_status)?.is_empty() {
            self.refresh_descript(&mut a)?;
        }
        let declined: i64 = self.db.pref("ApptEConfirmStatusDeclined")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if (old.confirmed == declined && a.confirmed != declined) || a.apt_status != ApptStatus::Scheduled {
            self.delete_callback_alerts(a.apt_num)?;
        }
        let user = self.user.clone();
        if a.confirmed != old.confirmed {
            let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Def>(n)?.map(|d| d.item_name).unwrap_or_default()) };
            let text = format!("Appointment confirmation status changed from {} to {}from the appointment module.", name(self, old.confirmed)?, name(self, a.confirmed)?);
            security_log::write_full(&mut self.db, &user, EnumPermType::ApptConfirmStatusEdit, a.pat_num, &text, a.apt_num, old.date_t_stamp)?;
        }
        if a.apt_status != ApptStatus::Complete {
            let procs = self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (a.apt_num,))?;
            self.set_providers_in_appt(&a, &procs)?;
        }
        if a.apt_status == ApptStatus::Complete {
            let text = format!("moved {} from {}, to {}", a.proc_descript, dt(old.apt_date_time), dt(a.apt_date_time));
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentCompleteEdit, a.pat_num, &text, a.apt_num, old.date_t_stamp)?;
        } else {
            let text = format!("{} from {}, to {}", a.proc_descript, dt(old.apt_date_time), dt(a.apt_date_time));
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentMove, a.pat_num, &text, a.apt_num, old.date_t_stamp)?;
        }
        // contrApptPanel_ApptMoved: the providers once more against the procedures as they were, then the recall dates.
        self.set_providers_in_appt(&a, &procs_before)?;
        self.recall_synch_scheduled(a.pat_num)?;
        Ok(MoveStep::Done)
    }

    /// Dropping an appointment from the pinboard onto the book (ControlAppt.pinBoard_ApptMovedFromPinboard). No
    /// "Move Appointment?"; the confirmation is always reset. Call again with each answer.
    pub fn appt_from_pinboard(&mut self, apt_num: i64, op_num: i64, at: NaiveDateTime, answers: &MoveAnswers) -> Result<MoveStep> {
        let Some(old) = self.db.select_one::<Appointment>(apt_num)? else {
            return fail("This appointment has been deleted since it was moved to the pinboard. It will now be cleared from the pinboard.");
        };
        let mut a = old.clone();
        let planned = a.apt_status == ApptStatus::Planned;
        if planned {
            self.require(EnumPermType::AppointmentCreate)?;
            if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (a.pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
                return fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
            }

        }
        let pat = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
        a.apt_date_time = at;
        if (at + TimeDelta::minutes(a.pattern.chars().count() as i64 * 5)).day() != at.day() {
            return fail("You cannot have an appointment that starts and ends on different days.");
        }
        // IsDoubleBooked (before the operatory changes, with the appointment's providers as they are).
        if let Some(m) = self.appt_double_booked(&a)? {
            return fail(m);
        }
        let Some(op) = self.db.select_one::<Operatory>(op_num)? else { return fail("Invalid operatory") };
        a.op = op_num;
        if !a.is_hygiene {
            a.is_hygiene = op.is_hygiene;
        }
        let dent = self.assigned_prov_for_spot(&op, false, a.apt_date_time)?;
        let hyg = self.assigned_prov_for_spot(&op, true, a.apt_date_time)?;
        if !matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            if pat.ask_to_arrive_early > 0 {
                a.date_time_asked_to_arrive = a.apt_date_time - TimeDelta::minutes(pat.ask_to_arrive_early as i64);
                let q = MoveQuestion::ArriveInfo(format!("Ask patient to arrive {} minutes early at {}.", pat.ask_to_arrive_early, a.date_time_asked_to_arrive.format("%-I:%M %p")));
                if answers.get(&q).is_none() {
                    return Ok(MoveStep::Ask(q));
                }
            } else {
                a.date_time_asked_to_arrive = cd_model::table::MIN_DATETIME;
            }
            if (dent != 0 && dent != a.prov_num) || (hyg != 0 && hyg != a.prov_hyg) {
                let prompt: i64 = self.db.pref("ApptModuleProviderPrompt")?.and_then(|v| v.parse().ok()).unwrap_or(0);
                let change = match prompt {
                    2 => true,
                    3 => false,
                    _ => match answers.get(&MoveQuestion::ChangeProvider) {
                        None => return Ok(MoveStep::Ask(MoveQuestion::ChangeProvider)),
                        Some(v) => v,
                    },
                };
                if change {
                    if dent != 0 {
                        a.prov_num = dent;
                    }
                    if hyg != 0 || self.pref_is("ApptSecondaryProviderConsiderOpOnly", "1")? {
                        a.prov_hyg = hyg;
                    }
                    if op.is_hygiene {
                        a.is_hygiene = true;
                    } else if dent == 0 {
                        if hyg != 0 {
                            a.is_hygiene = true;
                        }
                    } else {
                        if hyg == 0 {
                            a.is_hygiene = false;
                        }
                        if op.prov_dentist != 0 {
                            a.is_hygiene = false;
                        }
                    }
                    let col = if planned { "PlannedAptNum" } else { "AptNum" };
                    let procs = self.db.select::<Procedure>(&format!("WHERE {col} = ? ORDER BY ProcNum"), (a.apt_num,))?;
                    let calc = self.pattern_for(a.prov_num, a.prov_hyg, &procs)?;
                    if a.pattern != calc && self.has_permission(EnumPermType::AppointmentResize)? && !a.time_locked {
                        match answers.get(&MoveQuestion::ChangeLength) {
                            None => return Ok(MoveStep::Ask(MoveQuestion::ChangeLength)),
                            Some(true) => a.pattern = calc,
                            Some(false) => {}
                        }
                    }
                }
            }
            self.check_term_dates(&a, false)?;
        }
        if self.pref_is("ApptsAllowOverlap", "1")? {
            if let Some(ns) = self.blocking_blockout(&a)? {
                return fail(if ns { "Appointment cannot be scheduled on a blockout marked as 'Block appointment scheduling'." } else { "Appointment type cannot be scheduled on this blockout." });
            }
        } else if self.appt_overlaps(&a, true, true)? {
            return fail("Appointment overlaps existing appointment or blockout.");
        }
        // With a discount plan, its frequency limitations instead of insurance's (ControlAppt).
        let discount_conflicts = self.dp_appt_conflicts(&a, planned)?;
        if let Some(conflicts) = &discount_conflicts {
            if !conflicts.is_empty() {
                let q = MoveQuestion::Frequency(format!("This appointment will cause frequency conflicts for the following procedures:\r\n{conflicts}\r\nDo you want to continue?"));
                match answers.get(&q) {
                    None => return Ok(MoveStep::Ask(q)),
                    Some(false) => return Ok(MoveStep::Stopped),
                    Some(true) => {}
                }
            }
        } else if self.pref_is("InsChecksFrequency", "1")? {
            let col = if planned { "PlannedAptNum" } else { "AptNum" };
            let procs = self.db.select::<Procedure>(&format!("WHERE {col} = ? ORDER BY ProcNum"), (a.apt_num,))?;
            let conflicts = self.frequency_conflicts(&a, &procs)?;
            if !conflicts.is_empty() {
                let q = MoveQuestion::Frequency(format!("Scheduling this appointment for this date will cause frequency conflicts for the following procedures:\r\n{conflicts}\r\nDo you want to continue?"));
                match answers.get(&q) {
                    None => return Ok(MoveStep::Ask(q)),
                    Some(false) => return Ok(MoveStep::Stopped),
                    Some(true) => {}
                }
            }
        }
        // Patient status: the prospective operatory question; OK writes at once, as 24.3 does.
        let old_op = self.db.select_one::<Operatory>(old.op)?;
        let mut prospective = None;
        if let Some((q, status, dir)) = prospective_change(old_op.as_ref(), &op, &pat) {
            match answers.get(&q) {
                None => return Ok(MoveStep::Ask(q)),
                Some(true) => prospective = Some((status, dir)),
                Some(false) => {}
            }
        }
        if matches!(a.apt_status, ApptStatus::Broken | ApptStatus::UnschedList) {
            a.apt_status = ApptStatus::Scheduled;
        }
        a.clinic_num = if op.clinic_num == 0 { pat.clinic_num } else { op.clinic_num };
        if self.db.pref("ApptSchedEnforceSpecialty")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) != 0 {
            return not_built("Scheduling appointments when clinic specialties are enforced");
        }
        let is_create = old.apt_status == ApptStatus::UnschedList || planned;
        // Everything asked: now the writes.
        if let Some((status, dir)) = prospective {
            self.prospective_apply(&pat, status, dir)?;
        }
        if old.is_new_patient && at.date() != old.apt_date_time.date() {
            let done = self.db.rows(
                "SELECT COUNT(*) from procedurelog INNER JOIN procedurecode on procedurecode.CodeNum = procedurelog.CodeNum AND procedurecode.ProcCode NOT IN ('D9986','D9987') WHERE PatNum = ? AND ProcStatus = '2'",
                (a.pat_num,),
            )?;
            if done.first().map_or(0, |r| r[0].as_i64()) == 0 {
                self.db.execute("UPDATE patient SET DateFirstVisit = ? WHERE PatNum = ?", (at.date().format("%Y-%m-%d").to_string(), a.pat_num))?;
            }
        }
        let first_confirmed = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder LIMIT 1", (DefCat::ApptConfirmed.0,))?.first().map_or(0, |d| d.def_num);
        if planned {
            // Appointments.IsProcAlreadyAttached, tested before SchedulePlannedApt.
            let already = !self.db.select::<Procedure>("WHERE PatNum = ? AND PlannedAptNum = ? AND ProcStatus != ? AND AptNum > 0", (a.pat_num, a.apt_num, ProcStat::D.0))?.is_empty();
            return self.schedule_planned(a, &old, first_confirmed, already);
        }
        a.confirmed = first_confirmed;
        if self.db.update(&a, &old)? {
            // Signalods.SetInvalidAppt in Appointments.Update, then the caller's history entry.
            self.set_invalid_appt(&a, &old)?;
            self.history_entry_for(a.apt_num, HistAppointmentAction::Changed)?;
        }
        if !self.try_add_per_visit(&a, old.apt_status)?.is_empty() {
            self.refresh_descript(&mut a)?;
        }
        let declined: i64 = self.db.pref("ApptEConfirmStatusDeclined")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if (old.confirmed == declined && a.confirmed != declined) || a.apt_status != ApptStatus::Scheduled {
            self.delete_callback_alerts(a.apt_num)?;
        }
        let user = self.user.clone();
        if old.apt_status == ApptStatus::UnschedList && old.apt_date_time.year() < 2 {
            let text = format!("{}, {}", dt(a.apt_date_time), a.proc_descript);
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentCreate, a.pat_num, &text, a.apt_num, old.date_t_stamp)?;
        } else {
            let text = format!("{}, from {}, to {}", a.proc_descript, dt(old.apt_date_time), dt(a.apt_date_time));
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentMove, a.pat_num, &text, a.apt_num, old.date_t_stamp)?;
        }
        if a.confirmed != old.confirmed {
            let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Def>(n)?.map(|d| d.item_name).unwrap_or_default()) };
            let text = format!("Appointment confirmation status automatically changed from {} to {} from the appointment module.", name(self, old.confirmed)?, name(self, a.confirmed)?);
            security_log::write_full(&mut self.db, &user, EnumPermType::ApptConfirmStatusEdit, a.pat_num, &text, a.apt_num, old.date_t_stamp)?;
        }
        let procs = self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (a.apt_num,))?;
        self.set_providers_in_appt(&a, &procs)?;
        self.recall_synch_scheduled(a.pat_num)?;
        if is_create {
            self.pin_proc_schedule(&a, &procs)?;
        }
        Ok(MoveStep::Done)
    }

    /// Appointments.SchedulePlannedApt and the rest of the pinboard drop for a planned appointment: a scheduled copy
    /// made from it, its procedures and lab cases moved over, then the entry, providers and recall dates.
    fn schedule_planned(&mut self, planned: Appointment, old: &Appointment, first_confirmed: i64, already: bool) -> Result<MoveStep> {
        let mut n = planned.clone();
        n.apt_num = 0;
        n.next_apt_num = planned.apt_num;
        n.apt_status = ApptStatus::Scheduled;
        if self.pref_is("AppointmentTimeIsLocked", "1")? {
            n.time_locked = true;
        }
        if n.confirmed == 0 {
            n.confirmed = first_confirmed;
        }
        if n.prov_num == 0 {
            n.prov_num = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |p| p.prov_num);
        }
        n.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut n)?;
        let n = self.db.select_one::<Appointment>(n.apt_num)?.unwrap_or(n);
        self.history_entry(&n, HistAppointmentAction::Created)?;
        for f in self.db.select::<ApptField>("WHERE AptNum = ? ORDER BY ApptFieldNum", (planned.apt_num,))? {
            let mut c = ApptField { apt_num: n.apt_num, field_name: f.field_name, field_value: f.field_value, ..Default::default() };
            self.db.insert(&mut c)?;
        }
        for p in self.db.select::<Procedure>("WHERE PatNum = ? AND PlannedAptNum = ? AND ProcStatus != ?", (planned.pat_num, planned.apt_num, ProcStat::D.0))? {
            if p.apt_num == 0 {
                self.db.execute("UPDATE procedurelog SET AptNum = ? WHERE ProcNum IN (?)", (n.apt_num, p.proc_num))?;
            }
        }
        let mut n = n;
        if !self.try_add_per_visit(&n, planned.apt_status)?.is_empty() {
            self.refresh_descript(&mut n)?;
        }
        let labs: Vec<String> = self.db.select::<LabCase>("WHERE PlannedAptNum = ?", (planned.apt_num,))?.iter().map(|l| l.lab_case_num.to_string()).collect();
        if !labs.is_empty() {
            self.db.execute(&format!("UPDATE labcase SET AptNum = ? WHERE LabCaseNum IN ({})", labs.join(",")), (n.apt_num,))?;
        }
        if already {
            // No AppointmentCreate entry: 24.3 shows its message and opens the new appointment instead.
            return Ok(MoveStep::OpenNew(n.apt_num));
        }
        let user = self.user.clone();
        let text = format!("{}, {}", dt(n.apt_date_time), n.proc_descript);
        security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentCreate, n.pat_num, &text, n.apt_num, old.date_t_stamp)?;
        self.planned_after_edit(n.apt_num)?;
        Ok(MoveStep::Done)
    }

    /// The appointment's description as the per-visit codes left it (24.3 goes on with the object they changed).
    fn refresh_descript(&mut self, a: &mut Appointment) -> Result<()> {
        if let Some(fresh) = self.db.select_one::<Appointment>(a.apt_num)? {
            a.proc_descript = fresh.proc_descript;
            a.procs_colored = fresh.procs_colored;
        }
        Ok(())
    }

    /// The rest of the pinboard drop of a planned appointment (after Edit Appointment's OK when it had to open): the
    /// providers, the recall dates and the ProcSchedule automation.
    pub fn planned_after_edit(&mut self, apt_num: i64) -> Result<()> {
        let Some(n) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        let procs = self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (n.apt_num,))?;
        self.set_providers_in_appt(&n, &procs)?;
        self.recall_synch_scheduled(n.pat_num)?;
        self.pin_proc_schedule(&n, &procs)
    }

    /// A new appointment put on the schedule from the pinboard: the ProcSchedule automation with its procedures' codes.
    fn pin_proc_schedule(&mut self, a: &Appointment, procs: &[Procedure]) -> Result<()> {
        let nums: Vec<i64> = procs.iter().map(|p| p.code_num).collect();
        let codes = self.automation_codes_of(&nums)?;
        self.automation_trigger(EnumAutomationTrigger::ProcSchedule, Some(&codes), a.pat_num, 0, &crate::automation::TriggerObj::None)?;
        Ok(())
    }

    /// Copy to Pinboard (CopyToPin_Click): the checks before the appointment goes on the pinboard.
    pub fn check_copy_to_pinboard(&mut self, apt_num: i64) -> Result<()> {
        self.require(EnumPermType::AppointmentMove)?;
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return fail("Appointment not found.") };
        if a.apt_status == ApptStatus::Complete {
            return fail("Not allowed to move completed appointments.");
        }
        if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (a.pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
            return fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        // With BrokenApptRequiredOnMove a scheduled appointment is broken first (DoApptBreakRequired): the screen asks
        // FrmApptBreakRequired (break_required_choices) and breaks it on the way to the pinboard.
        Ok(())
    }

    /// Clearing an item off the pinboard (butClearPin_Click): a brand new appointment that never got a time is deleted.
    pub fn clear_from_pinboard(&mut self, apt_num: i64) -> Result<()> {
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        let delete = match a.apt_status {
            ApptStatus::UnschedList => a.apt_date_time.year() < 1880,
            ApptStatus::Planned => false,
            _ => a.apt_date_time.year() <= 1880,
        };
        if delete {
            self.remove_appt(&a)?;
        }
        Ok(())
    }

    /// Resizing by the bottom edge (OnMouseUp while resizing): `minutes` is the new length, already rounded.
    pub fn appt_resize(&mut self, apt_num: i64, minutes: i64) -> Result<()> {
        self.require(EnumPermType::AppointmentResize)?;
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return fail("Selected appointment no longer exists.") };
        let incr: i64 = self.db.pref("AppointmentTimeIncrement")?.and_then(|v| v.parse().ok()).unwrap_or(10);
        let mut len = (minutes / 5).max(1);
        if len < incr / 5 {
            len = incr / 5;
        } else if len > 78 {
            len = 78;
        }
        let mut pattern = a.pattern.clone();
        let cur = pattern.chars().count() as i64;
        if len < cur {
            pattern = pattern.chars().take(len as usize).collect();
        } else if len > cur {
            pattern += &"/".repeat((len - cur) as usize);
        }
        if !self.pref_is("ApptsAllowOverlap", "1")? {
            let day = a.apt_date_time.date();
            let others = self.db.select::<Appointment>(
                "WHERE Op = ? AND AptNum <> ? AND AptDateTime >= ? AND AptDateTime < ? AND AptStatus <> ?",
                (a.op, a.apt_num, day.format("%Y-%m-%d 00:00:00").to_string(), (day + TimeDelta::days(1)).format("%Y-%m-%d 00:00:00").to_string(), ApptStatus::UnschedList.0),
            )?;
            for o in others {
                if o.apt_date_time < a.apt_date_time {
                    continue;
                }
                if o.apt_date_time.time() < a.apt_date_time.time() + TimeDelta::minutes(5 * pattern.chars().count() as i64) {
                    let span = (o.apt_date_time.time() - a.apt_date_time.time()).num_minutes();
                    let l = (span / 5).max(1);
                    pattern = pattern.chars().take(l as usize).collect();
                }
            }
        }
        let mut probe = a.clone();
        probe.pattern = pattern.clone();
        let date = a.apt_date_time.date().format("%Y-%m-%d").to_string();
        let blockouts = self.db.query::<Schedule>(
            "SELECT schedule.* FROM schedule INNER JOIN scheduleop ON scheduleop.ScheduleNum = schedule.ScheduleNum WHERE schedule.SchedDate = ? AND schedule.SchedType = ? AND scheduleop.OperatoryNum = ? ORDER BY schedule.StartTime",
            (date, ScheduleType::Blockout.0, a.op),
        )?;
        let end = a.apt_date_time + TimeDelta::minutes(5 * pattern.chars().count() as i64);
        for b in blockouts {
            let bs = b.sched_date.and_time(chrono::NaiveTime::MIN) + b.start_time;
            let be = b.sched_date.and_time(chrono::NaiveTime::MIN) + b.stop_time;
            if !(bs < end && a.apt_date_time < be) {
                continue;
            }
            if !self.db.select_one::<Def>(b.blockout_type)?.is_some_and(|d| d.item_value.contains("NS")) {
                continue;
            }
            if bs > a.apt_date_time {
                let l = (bs - a.apt_date_time).num_minutes() / 5;
                pattern = pattern.chars().take(l as usize).collect();
            }
            break;
        }
        if pattern.is_empty() {
            pattern = "///".into();
        }
        // Appointments.SetPattern.
        self.db.execute("UPDATE appointment SET Pattern = ? WHERE AptNum = ?", (pattern, a.apt_num))?;
        self.history_entry_for(a.apt_num, HistAppointmentAction::Changed)?;
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentEdit, a.pat_num, "Appointment resized from the appointment module.", a.apt_num, a.date_t_stamp)
    }
}

/// ControlAppt.IsOperatoryHygiene.
fn is_operatory_hygiene(cur: bool, op: &Operatory, dent: i64, hyg: i64) -> bool {
    if op.is_hygiene {
        return true;
    }
    if dent == 0 {
        if hyg != 0 {
            return true;
        }
        return cur;
    }
    if hyg == 0 {
        return false;
    }
    if op.prov_dentist != 0 {
        return false;
    }
    cur
}

/// An appointment as the pinboard shows it.
#[derive(Clone, Debug)]
pub struct PinItem {
    pub apt_num: i64,
    pub pat_num: i64,
    pub patient: String,
    pub procs: String,
    pub minutes: i64,
    pub status: ApptStatus,
    pub color: u32,
}

impl Session {
    pub fn pin_item(&mut self, apt_num: i64) -> Result<Option<PinItem>> {
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(None) };
        let pat = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
        let color = self.db.select_one::<Provider>(if a.is_hygiene && a.prov_hyg != 0 { a.prov_hyg } else { a.prov_num })?.map_or(0xFFFFFF, |p| p.prov_color as u32);
        Ok(Some(PinItem { apt_num, pat_num: a.pat_num, patient: crate::format::patient_lf(&pat), procs: a.proc_descript.clone(), minutes: a.pattern.chars().count() as i64 * 5, status: a.apt_status, color }))
    }

    /// FormApptsOther's Copy To Pinboard: the checks, and the question to ask first, if any.
    pub fn others_to_pinboard(&mut self, apt_num: i64) -> Result<Option<&'static str>> {
        self.require(EnumPermType::AppointmentMove)?;
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return fail("Please select appointment first.") };
        if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (a.pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
            return fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        match a.apt_status {
            ApptStatus::Planned => {
                let scheduled = !self.db.select::<Appointment>("WHERE PatNum = ? AND NextAptNum = ?", (a.pat_num, a.apt_num))?.is_empty();
                Ok(scheduled.then_some("The Planned appointment is already scheduled.  Do you wish to continue?"))
            }
            ApptStatus::Complete => fail("Not allowed to move a completed appointment from here."),
            ApptStatus::Scheduled => Ok(Some("Do you really want to move a previously scheduled appointment?")),
            _ => Ok(None),
        }
    }
}
