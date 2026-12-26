//! The Edit Appointment window's data and saving (FormApptEdit, ApptEdit.GetLoadData and Appointments.ApptSaveHelper in 24.3).
use crate::format::*;
use crate::grid::{cells, Grid, GridColumn, GridRow};
use crate::schedule::rgb;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, Local, NaiveDateTime, NaiveTime, Timelike};
use std::cmp::Ordering;
use std::collections::HashMap;

pub struct ApptEdit {
    pub appt: Appointment,
    /// A new appointment, not in the database until Save.
    pub is_new: bool,
    /// Told to the user when the window opens (the time to ask the patient to arrive).
    pub notice: Option<String>,
    pub patient: Patient,
    pub title: String,
    pub note_label: String,
    /// What the user may do here (AppointmentEdit or AppointmentCompleteEdit, AppointmentDelete, ApptConfirmStatusEdit).
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_confirm: bool,
    pub statuses: Vec<(ApptStatus, &'static str)>,
    pub status_enabled: bool,
    pub unsched: Vec<Def>,
    pub confirmed: Vec<Def>,
    pub providers: Vec<Provider>,
    pub employees: Vec<Employee>,
    pub appt_types: Vec<AppointmentType>,
    pub quick_add: Vec<Def>,
    pub lab: String,
    pub ins_plan1: String,
    pub ins_plan2: String,
    pub patient_grid: Grid,
    pub fields_grid: Grid,
    pub comm_grid: Grid,
    pub procs: Vec<Procedure>,
    pub proc_grid: Grid,
    /// Procedures attached when the window opened.
    pub attached_start: Vec<i64>,
    pub increment: i64,
    pub hide_dental_schools: bool,
    pub show_ehr: bool,
}

/// What the window holds when Save is clicked.
#[derive(Clone, Debug)]
pub struct ApptChanges {
    pub status: ApptStatus,
    pub asap: bool,
    pub unsched_status: i64,
    pub confirmed: i64,
    pub is_new_patient: bool,
    pub prov_num: i64,
    pub prov_hyg: i64,
    pub is_hygiene: bool,
    pub assistant: i64,
    pub time_locked: bool,
    /// The Color button's colour (butColor.BackColor): 0 is none (butColorClear); choosing an appointment type takes its
    /// colour.
    pub color_override: i32,
    pub appt_type: i64,
    pub time_asked_to_arrive: String,
    pub time_arrived: String,
    pub time_seated: String,
    pub time_dismissed: String,
    pub note: String,
    pub pattern: String,
    /// The procedures selected (attached) in the grid.
    pub attached: Vec<i64>,
    /// Breaking with a charted procedure: the Missed or Cancelled code chosen in FormApptBreak (0 for none), and where
    /// the appointment goes after.
    pub broken_code: i64,
    pub break_to: crate::appt_break::BreakTo,
    /// The answer to "The current insurance plans ... Continue?" (OK), for un-completing or un-breaking.
    pub plans_ok: bool,
    /// The answer to the fee question after a provider change (ProcFeeUpdatePrompt 2 and 3), when asked.
    pub update_fees: Option<bool>,
    /// The frequency question was answered Yes (or is not to be asked).
    pub frequency_ok: bool,
    /// BrokenApptRequiredOnMove: a scheduled appointment sent to the unscheduled list was broken first
    /// (FrmApptBreakRequired); its code goes in `broken_code` (0 when the code is missing).
    pub break_required: bool,
    /// The answer to DoRemoveCompletedProcs (completed procedures whose provider the appointment would change): Some(true)
    /// Yes, they take the appointment's provider; Some(false) No, or OK on one of its messages.
    pub complete_provs: Option<bool>,
}

/// A question Save asks before it writes anything; Save again with the answer in ApptChanges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveAsk {
    /// Yes/No: change the provider on completed procedures to the appointment's (ProcedureL.DoRemoveCompletedProcs).
    CompleteProvs,
    /// OK only (DoRemoveCompletedProcs' messages): the providers stay; `complete_provs` Some(false).
    ProvsOnClaim,
    ProvsPaySplit,
    /// Not authorized for this permission (ProcCompleteEdit or ProcExistingEdit).
    ProvsNotAuthorized(i64),
    /// OK/Cancel: the patient's insurance plans changed since the appointment was completed or broken.
    PlansChanged,
    /// Yes/No: the new provider changes the patient portion (ProcFeeUpdatePrompt 2).
    FeesPatPortion,
    /// Yes/No: the new provider's fees differ (ProcFeeUpdatePrompt 3).
    FeesAmount,
}

impl SaveAsk {
    /// Only OK is offered (a message, not a question).
    pub fn is_message(self) -> bool {
        matches!(self, SaveAsk::ProvsOnClaim | SaveAsk::ProvsPaySplit | SaveAsk::ProvsNotAuthorized(_))
    }

    pub fn text(self) -> String {
        match self {
            SaveAsk::CompleteProvs => "The appointment provider does not match the provider on at least one completed procedure.\r\nChange the provider on the completed procedure(s) to match the provider on the appointment?".into(),
            SaveAsk::ProvsOnClaim => "The appointment provider does not match the provider on at least one procedure that is attached to a claim.\r\nThe provider on the procedure(s) cannot be changed.".into(),
            SaveAsk::ProvsPaySplit => "The appointment provider does not match the provider on at least one completed procedure.\r\nThe procedure provider cannot be changed to match the appointment provider because the paysplit provider would no longer match.  Any change to the provider on the completed procedure(s) or paysplit(s) will have to be made manually.".into(),
            SaveAsk::ProvsNotAuthorized(perm) => format!(
                "The appointment provider does not match the provider on at least one completed procedure.\r\nNot authorized for: {}\r\nAny change to the provider on the completed procedure(s) will have to be made manually.",
                crate::setup_security::tree::perm_desc(perm)
            ),
            _ => self.text_static().into(),
        }
    }

    fn text_static(self) -> &'static str {
        match self {
            SaveAsk::PlansChanged => "The current insurance plans for this patient are different than the plans associated to this appointment.  They will be updated to the patient's current insurance plans.  Continue?",
            SaveAsk::FeesPatPortion => "The procedure's newly selected provider will change the fee.  Would you like to update the procedure's fee to the newly selected provider's fee?",
            SaveAsk::FeesAmount => "Would you like to update procedure fee amounts to the newly selected provider's fees?",
            _ => "",
        }
    }
}

/// What Save did, for what the window does next.
#[derive(Clone, Debug, Default)]
pub struct SaveOutcome {
    pub apt_num: i64,
    /// The broken procedure just charted, for FormProcBroken.
    pub broken_proc: Option<i64>,
    /// A question to answer first; nothing was written.
    pub ask: Option<SaveAsk>,
    /// Saved, but the frequency conflicts are asked as the window closes (FormClosing's CheckFrequencies): Yes goes on
    /// with save_appt_close, No keeps the window open. The closing automations have not run yet.
    pub freq: Option<String>,
}

impl ApptEdit {
    pub fn changes(&self) -> ApptChanges {
        let a = &self.appt;
        let time = |d: NaiveDateTime| if d.time() > NaiveTime::MIN { short_time(d) } else { String::new() };
        ApptChanges {
            status: a.apt_status,
            asap: a.priority == ApptPriority::ASAP,
            unsched_status: a.unsched_status,
            confirmed: a.confirmed,
            is_new_patient: a.is_new_patient,
            prov_num: a.prov_num,
            prov_hyg: a.prov_hyg,
            is_hygiene: a.is_hygiene,
            assistant: a.assistant,
            time_locked: a.time_locked,
            color_override: a.color_override,
            appt_type: a.appointment_type_num,
            time_asked_to_arrive: time(a.date_time_asked_to_arrive),
            time_arrived: time(a.date_time_arrived),
            time_seated: time(a.date_time_seated),
            time_dismissed: time(a.date_time_dismissed),
            note: a.note.clone(),
            pattern: a.pattern.clone(),
            attached: self.attached_start.clone(),
            broken_code: 0,
            break_to: Default::default(),
            plans_ok: false,
            update_fees: None,
            frequency_ok: false,
            break_required: false,
            complete_provs: None,
        }
    }
}

const STAT_ORDER: [ProcStat; 8] = [ProcStat::TPi, ProcStat::Cn, ProcStat::TP, ProcStat::R, ProcStat::EO, ProcStat::C, ProcStat::EC, ProcStat::D];

/// Tooth.ToInt: primary teeth count as the permanent tooth under them; supernumeraries as the tooth they stand for.
pub fn tooth_int(tooth: &str) -> i64 {
    if tooth.is_empty() {
        return -1;
    }
    let perm = if tooth.len() == 1 && ('A'..='T').contains(&tooth.chars().next().unwrap()) {
        let i = tooth.as_bytes()[0] - b'A';
        (if i < 10 { 4 + i as i64 } else { 10 + i as i64 }).to_string()
    } else if let Ok(n) = tooth.parse::<i64>() {
        if (51..=82).contains(&n) { (n - 50).to_string() } else { n.to_string() }
    } else {
        String::new()
    };
    perm.parse().unwrap_or(-1)
}

/// ProcedureLogic.CompareProcedures.
fn compare_procs(x: &Procedure, y: &Procedure, priority_order: &HashMap<i64, i32>, codes: &HashMap<i64, ProcedureCode>) -> Ordering {
    if x.proc_status != y.proc_status {
        let idx = |s: ProcStat| STAT_ORDER.iter().position(|o| *o == s).map_or(-1, |i| i as i64);
        return idx(x.proc_status).cmp(&idx(y.proc_status));
    }
    if x.priority != y.priority {
        if x.priority == 0 {
            return Ordering::Greater;
        }
        if y.priority == 0 {
            return Ordering::Less;
        }
        return priority_order.get(&x.priority).cmp(&priority_order.get(&y.priority));
    }
    if x.tooth_range != y.tooth_range {
        return x.tooth_range.cmp(&y.tooth_range);
    }
    if x.tooth_num != y.tooth_num {
        return tooth_int(&x.tooth_num).cmp(&tooth_int(&y.tooth_num));
    }
    if x.code_num != y.code_num {
        let code = |n: i64| codes.get(&n).map_or(String::new(), |c| c.proc_code.clone());
        return code(x.code_num).cmp(&code(y.code_num));
    }
    x.proc_num.cmp(&y.proc_num)
}

/// The commlog types the original program makes itself (CommItemTypeAuto).
const AUTO_TYPES: [&str; 8] = ["APPT", "FIN", "RECALL", "MISC", "TEXT", "ODHQ", "REACT", "FHIR"];

impl Session {
    pub fn appt_edit(&mut self, apt_num: i64) -> Result<ApptEdit> {
        let Some(appt) = self.db.select_one::<Appointment>(apt_num)? else {
            return fail("Appointment no longer exists.");
        };
        self.appt_edit_for(appt)
    }

    /// A new appointment at a time and operatory (AppointmentL.MakeNewAppointment with the book's settings), shown in the
    /// window but not saved.
    /// Operatory 0 makes one for the pinboard: unscheduled, with no time (MakeNewAppointment without drawing settings).
    pub fn appt_edit_new(&mut self, pat_num: i64, op_num: i64, start: NaiveDateTime) -> Result<ApptEdit> {
        self.require(EnumPermType::AppointmentCreate)?;
        let Some(p) = self.db.select_one::<Patient>(pat_num)? else { return fail("Invalid patient passed in.  Please call support or try again.") };
        if !self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (pat_num, PatRestrict::ApptSchedule.0))?.is_empty() {
            return fail("Not allowed due to patient restriction\nAppointment Scheduling");
        }
        if matches!(p.pat_status, PatientStatus::Archived | PatientStatus::Deceased) {
            return fail(format!("Appointments cannot be scheduled for {} patients.", p.pat_status.name().to_lowercase()));
        }
        let any_complete = !self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus = ? LIMIT 1", (pat_num, ProcStat::C.0))?.is_empty();
        let default_prov: i64 = self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut a = Appointment {
            pat_num,
            is_new_patient: p.date_first_visit.year() < 1880 && !any_complete,
            prov_num: if p.pri_prov == 0 { default_prov } else { p.pri_prov },
            prov_hyg: p.sec_prov,
            clinic_num: p.clinic_num,
            apt_date_time: start,
            op: op_num,
            apt_status: ApptStatus::Scheduled,
            time_locked: self.db.pref("AppointmentTimeIsLocked")?.as_deref() == Some("1"),
            pattern: "/X/".into(),
            ..Default::default()
        };
        let mut notice = None;
        if op_num == 0 {
            a.apt_status = ApptStatus::UnschedList;
            a.apt_date_time = cd_model::table::MIN_DATETIME;
        } else {
            if p.ask_to_arrive_early > 0 {
                a.date_time_asked_to_arrive = start - chrono::TimeDelta::minutes(p.ask_to_arrive_early as i64);
                notice = Some(format!("Ask patient to arrive {} minutes early at {}.", p.ask_to_arrive_early, short_time(a.date_time_asked_to_arrive)));
            }
            self.assign_fields_for_operatory(&mut a)?;
        }
        // With no procedures attached, a new appointment gets the default length.
        let minutes: i64 = self.db.pref("AppointmentWithoutProcsDefaultLength")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        a.pattern = if minutes > 0 { "/".repeat((minutes / 5) as usize) } else { "//////".into() };
        let mut e = self.appt_edit_for(a)?;
        e.is_new = true;
        e.notice = notice;
        e.can_edit = true;
        e.attached_start.clear();
        Ok(e)
    }

    /// Appointments.AssignFieldsForOperatory: the providers scheduled in the operatory at that time, hygiene from the operatory.
    pub fn assign_fields_for_operatory(&mut self, a: &mut Appointment) -> Result<()> {
        let Some(op) = self.db.select_one::<Operatory>(a.op)? else { return Ok(()) };
        let dent = self.assigned_prov_for_spot(&op, false, a.apt_date_time)?;
        let hyg = self.assigned_prov_for_spot(&op, true, a.apt_date_time)?;
        if dent != 0 {
            a.prov_num = dent;
        }
        if hyg != 0 || self.db.pref("ApptSecondaryProviderConsiderOpOnly")?.as_deref() == Some("1") {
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
        if op.clinic_num != 0 {
            a.clinic_num = op.clinic_num;
        }
        Ok(())
    }

    /// Schedules.GetAssignedProvNumForSpot: a provider scheduled in this operatory at that time, else the operatory's own.
    pub(crate) fn assigned_prov_for_spot(&mut self, op: &Operatory, secondary: bool, at: NaiveDateTime) -> Result<i64> {
        let date = at.date().format("%Y-%m-%d").to_string();
        let scheds = self.db.query::<Schedule>(
            "SELECT schedule.* FROM schedule INNER JOIN scheduleop ON scheduleop.ScheduleNum = schedule.ScheduleNum \
             WHERE schedule.SchedDate = ? AND schedule.SchedType = ? AND scheduleop.OperatoryNum = ? ORDER BY schedule.StartTime, schedule.ScheduleNum",
            (date, ScheduleType::Provider.0, op.operatory_num),
        )?;
        let time = at.time() - NaiveTime::MIN;
        for s in scheds {
            let is_sec = self.db.select_one::<Provider>(s.prov_num)?.is_some_and(|p| p.is_secondary);
            if is_sec != secondary || s.start_time > time || s.stop_time <= time {
                continue;
            }
            return Ok(s.prov_num);
        }
        Ok(if secondary { op.prov_hygienist } else { op.prov_dentist })
    }

    /// Appointments.CheckTimeForBlockoutOverlap: a blockout marked "NS" (no scheduling) at this time in the operatory.
    pub fn no_schedule_blockout(&mut self, at: NaiveDateTime, op_num: i64, minutes: i64, appt_type: i64) -> Result<bool> {
        let date = at.date().format("%Y-%m-%d").to_string();
        let blockouts = self.db.query::<Schedule>(
            "SELECT schedule.* FROM schedule INNER JOIN scheduleop ON scheduleop.ScheduleNum = schedule.ScheduleNum \
             WHERE schedule.SchedDate = ? AND schedule.SchedType = ? AND scheduleop.OperatoryNum = ?",
            (date, ScheduleType::Blockout.0, op_num),
        )?;
        let start = at.time() - NaiveTime::MIN;
        let end = start + chrono::TimeDelta::minutes(minutes);
        let allowed: Vec<i64> = match self.db.select_one::<AppointmentType>(appt_type)? {
            Some(t) if !t.blockout_types.is_empty() => t.blockout_types.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
            _ => vec![],
        };
        for b in blockouts {
            if !(b.stop_time > start && b.start_time < end) {
                continue;
            }
            let def = self.db.select_one::<Def>(b.blockout_type)?.unwrap_or_default();
            if def.item_value.contains("NS") || (!allowed.is_empty() && !allowed.contains(&b.blockout_type)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Appointments.TryAdjustAppointment_HasOverlap.
    pub(crate) fn appt_overlaps(&mut self, a: &Appointment, end_check: bool, blockout_check: bool) -> Result<bool> {
        let minutes = a.pattern.chars().count() as i64 * 5;
        if blockout_check && self.no_schedule_blockout(a.apt_date_time, a.op, minutes, a.appointment_type_num)? {
            return Ok(true);
        }
        if self.db.pref("ApptsAllowOverlap")?.as_deref() == Some("1") {
            return Ok(false);
        }
        let day = a.apt_date_time.date();
        let others = self.db.select::<Appointment>(
            "WHERE Op > 0 AND Op = ? AND AptStatus <> ? AND AptDateTime >= ? AND AptDateTime <= ? AND AptNum <> ?",
            (a.op, ApptStatus::UnschedList.0, day.format("%Y-%m-%d 00:00:00").to_string(), (day + chrono::TimeDelta::days(1)).format("%Y-%m-%d 00:00:00").to_string(), a.apt_num),
        )?;
        let (start, end) = (a.apt_date_time, a.apt_date_time + chrono::TimeDelta::minutes(minutes));
        for o in others {
            let (os, oe) = (o.apt_date_time, o.apt_date_time + chrono::TimeDelta::minutes(o.pattern.chars().count() as i64 * 5));
            if start >= os && start < oe {
                return Ok(true);
            }
            if end_check && !(end <= os || start >= oe) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// ControlAppt.HasValidStartTime: no other appointment already running at the start.
    pub fn appt_start_is_free(&mut self, a: &Appointment) -> Result<bool> {
        if self.db.pref("ApptsAllowOverlap")?.as_deref() == Some("1") {
            return Ok(true);
        }
        Ok(!self.appt_overlaps(a, false, false)?)
    }

    /// ControlAppt.TryAdjustAppointmentPattern: shortens the appointment until it fits before the next one and any NS blockout.
    /// True when the pattern was shortened.
    pub fn shorten_to_fit(&mut self, a: &mut Appointment) -> Result<bool> {
        if !self.appt_overlaps(a, true, true)? {
            return Ok(false);
        }
        while a.pattern.chars().count() > 1 {
            a.pattern.pop();
            if !self.appt_overlaps(a, true, true)? {
                break;
            }
        }
        Ok(true)
    }

    fn appt_edit_for(&mut self, appt: Appointment) -> Result<ApptEdit> {
        let apt_num = appt.apt_num;
        let _ = apt_num;
        let complete = appt.apt_status == ApptStatus::Complete;
        let can_edit = self.has_permission(if complete { EnumPermType::AppointmentCompleteEdit } else { EnumPermType::AppointmentEdit })?;
        let can_delete = self.has_permission(if complete { EnumPermType::AppointmentCompleteDelete } else { EnumPermType::AppointmentDelete })?;
        let can_confirm = self.has_permission(EnumPermType::ApptConfirmStatusEdit)?;
        let patient = self.db.select_one::<Patient>(appt.pat_num)?.unwrap_or_default();
        let prefs: HashMap<String, String> = self.db.select::<Pref>("", ())?.into_iter().map(|p| (p.pref_name, p.value_string)).collect();
        let pref = |n: &str| prefs.get(n).map_or("", |s| s.as_str()).to_string();
        let day_name = appt.apt_date_time.format("%A");
        let when = appt.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p");
        let (mut title, note_label, statuses): (String, String, Vec<(ApptStatus, &str)>) = match appt.apt_status {
            ApptStatus::Planned => (format!("Edit Planned Appointment - {}", patient_fl(&patient)), "Appointment Note".into(), vec![]),
            ApptStatus::PtNote => (
                format!("Edit Patient Note - {} on {day_name}, {when}", patient_fl(&patient)),
                "Patient NOTE:".into(),
                vec![(ApptStatus::PtNote, "Patient Note"), (ApptStatus::PtNoteCompleted, "Completed Pt. Note")],
            ),
            ApptStatus::PtNoteCompleted => (
                format!("Edit Completed Patient Note - {} on {day_name}, {when}", patient_fl(&patient)),
                "Completed Patient NOTE:".into(),
                vec![(ApptStatus::PtNote, "Patient Note"), (ApptStatus::PtNoteCompleted, "Completed Pt. Note")],
            ),
            _ => (
                format!("Edit Appointment - {} on {day_name}, {when}", patient_fl(&patient)),
                "Appointment Note".into(),
                vec![(ApptStatus::Scheduled, "Scheduled"), (ApptStatus::Complete, "Complete"), (ApptStatus::UnschedList, "UnschedList"), (ApptStatus::Broken, "Broken")],
            ),
        };
        if appt.op != 0 {
            if let Some(op) = self.db.select_one::<Operatory>(appt.op)? {
                title += &format!(" | {}", op.abbrev);
            }
        }
        let short = |s: &mut Session, cat: DefCat| s.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,));
        let unsched = short(self, DefCat::RecallUnschedStatus)?;
        let confirmed = short(self, DefCat::ApptConfirmed)?;
        let quick_add = short(self, DefCat::ApptProcsQuickAdd)?;
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let employees = self.db.select::<Employee>("WHERE IsHidden = 0 ORDER BY FName, LName", ())?;
        let appt_types = self.db.select::<AppointmentType>("WHERE IsHidden = 0 OR AppointmentTypeNum = ? ORDER BY ItemOrder", (appt.appointment_type_num,))?;
        // Insurance: as booked for finished visits, the patient's current plans for the others.
        let plans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (appt.pat_num,))?;
        let carrier = |s: &mut Session, plan_num: i64| -> Result<String> {
            let Some(plan) = s.db.select_one::<InsPlan>(plan_num)? else { return Ok(String::new()) };
            Ok(s.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default())
        };
        let mut appt = appt;
        let (ins1, ins2) = if matches!(appt.apt_status, ApptStatus::Complete | ApptStatus::Broken | ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            (carrier(self, appt.ins_plan1)?, carrier(self, appt.ins_plan2)?)
        } else {
            let mut nums = vec![];
            for p in plans.iter().take(2) {
                nums.push(self.db.select_one::<InsSub>(p.ins_sub_num)?.map_or(0, |s| s.plan_num));
            }
            appt.ins_plan1 = nums.first().copied().unwrap_or(0);
            appt.ins_plan2 = nums.get(1).copied().unwrap_or(0);
            (carrier(self, appt.ins_plan1)?, carrier(self, appt.ins_plan2)?)
        };
        let (procs, proc_grid, attached_start) = self.appt_procs(&appt)?;
        Ok(ApptEdit {
            is_new: false,
            notice: None,
            patient_grid: self.appt_patient_grid(&appt, &patient, &pref("EasyHidePublicHealth"))?,
            // Appointments.GetApptFields: every def not hidden here, with this appointment's value.
            fields_grid: self.appt_fields_grid(appt.apt_num)?,
            comm_grid: self.appt_comm_grid(&appt, true)?,
            lab: self.lab_descript(&appt)?,
            status_enabled: appt.apt_status != ApptStatus::UnschedList,
            title,
            note_label,
            can_edit,
            can_delete,
            can_confirm,
            statuses,
            unsched,
            confirmed,
            providers,
            employees,
            appt_types,
            quick_add,
            ins_plan1: ins1,
            ins_plan2: ins2,
            procs,
            proc_grid,
            attached_start,
            increment: pref("AppointmentTimeIncrement").parse().unwrap_or(10),
            hide_dental_schools: pref("EasyHideDentalSchools") == "1",
            show_ehr: pref("ShowFeatureEhr") == "1",
            patient,
            appt,
        })
    }

    /// Appointments.GetPatTable, without its first row (the name), and the fee of this visit.
    fn appt_patient_grid(&mut self, appt: &Appointment, p: &Patient, hide_public_health: &str) -> Result<Grid> {
        let mut g = Grid::new("", &[("", 120.0), ("", 120.0)]);
        let billing = self.db.select_one::<Def>(p.billing_type)?.map(|d| d.item_name).unwrap_or_default();
        let guarantor = self.db.select_one::<Patient>(p.guarantor)?.unwrap_or_default();
        for (field, value) in [
            ("First Name", p.f_name.clone()),
            ("Last Name", p.l_name.clone()),
            ("Middle Initial", p.middle_i.clone()),
            ("Birthdate", if p.birthdate.year() < 1880 { "1/1/0001".into() } else { short_date(p.birthdate) }),
            ("Home Phone", p.hm_phone.clone()),
            ("Work Phone", p.wk_phone.clone()),
            ("Wireless Phone", p.wireless_phone.clone()),
            ("Credit Type", p.credit_type.clone()),
            ("Billing Type", billing),
            ("Total Balance", format!("{:.2}", p.est_balance)),
            ("Address and Phone Notes", p.addr_note.clone()),
            ("Family Balance", format!("{:.2}", guarantor.bal_total - guarantor.ins_est)),
        ] {
            g.add(cells([field.to_string(), value]));
        }
        if hide_public_health != "1" {
            let site = self.db.select_one::<Site>(p.site_num)?.map(|s| s.description).unwrap_or_default();
            g.add(cells(["Site".to_string(), site]));
        }
        // Est. Patient Portion needs the insurance estimates, which are not ported yet; it is left out rather than shown wrong.
        let fee: f64 = self
            .db
            .select::<Procedure>("WHERE AptNum = ? AND ProcStatus <> ?", (appt.apt_num, ProcStat::D.0))?
            .iter()
            .map(|x| x.proc_fee * quantity(x))
            .sum();
        let _ = fee;
        g.add(cells(["Fee This Appt".to_string(), String::new()]));
        Ok(g)
    }

    /// Procedures.GetProcsForApptEdit and FormApptEdit.FillProcedures.
    fn appt_procs(&mut self, appt: &Appointment) -> Result<(Vec<Procedure>, Grid, Vec<i64>)> {
        let mut sql = format!("WHERE PatNum = {} AND (ProcStatus = {}", appt.pat_num, ProcStat::TP.0);
        if appt.apt_num != 0 {
            if appt.apt_status == ApptStatus::Planned {
                sql += &format!(" OR PlannedAptNum = {}", appt.apt_num);
            } else {
                sql += &format!(" OR AptNum = {}", appt.apt_num);
            }
        }
        if matches!(appt.apt_status, ApptStatus::Scheduled | ApptStatus::Complete | ApptStatus::Broken) {
            sql += &format!(" OR (AptNum = 0 AND ProcStatus = {} AND DATE(ProcDate) = '{}')", ProcStat::C.0, appt.apt_date_time.format("%Y-%m-%d"));
        }
        sql += &format!(") AND ProcStatus <> {}", ProcStat::D.0);
        let mut procs = self.db.select::<Procedure>(&sql, ())?;
        let codes: HashMap<i64, ProcedureCode> = if procs.is_empty() {
            HashMap::new()
        } else {
            let nums: Vec<String> = procs.iter().map(|p| p.code_num.to_string()).collect();
            self.db.select::<ProcedureCode>(&format!("WHERE CodeNum IN ({})", nums.join(",")), ())?.into_iter().map(|c| (c.code_num, c)).collect()
        };
        let priorities: Vec<Def> = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::TxPriorities.0,))?;
        let priority_order: HashMap<i64, i32> = priorities.iter().map(|d| (d.def_num, d.item_order)).collect();
        // Canadian lab fees sit under their procedure.
        let labs: Vec<Procedure> = procs.iter().filter(|p| p.proc_num_lab != 0).cloned().collect();
        procs.retain(|p| p.proc_num_lab == 0);
        procs.sort_by(|x, y| compare_procs(x, y, &priority_order, &codes));
        let mut sorted = vec![];
        for p in procs {
            let children: Vec<Procedure> = labs.iter().filter(|l| l.proc_num_lab == p.proc_num).cloned().collect();
            sorted.push(p);
            sorted.extend(children);
        }
        let fields = {
            let rows = self.db.select::<DisplayField>(
                "WHERE Category = ? ORDER BY ItemOrder",
                (if appt.apt_status == ApptStatus::Planned { DisplayFieldCategory::PlannedAppointmentEdit } else { DisplayFieldCategory::AppointmentEdit }.0,),
            )?;
            if rows.is_empty() {
                [("Stat", 35), ("Priority", 45), ("Tth", 25), ("Surf", 50), ("Code", 50), ("Description", 275), ("Fee", 60)]
                    .into_iter()
                    .map(|(n, w)| (n.to_string(), String::new(), w))
                    .collect::<Vec<_>>()
            } else {
                rows.into_iter().map(|f| (f.internal_name, f.description, f.column_width)).collect()
            }
        };
        let planned = appt.apt_status == ApptStatus::Planned;
        let mut grid = Grid {
            title: "Procedures on this Appointment".into(),
            columns: fields.iter().map(|(n, d, w)| GridColumn { heading: if d.is_empty() { n.clone() } else { d.clone() }, width: *w as f32 }).collect(),
            rows: vec![],
        };
        for p in &sorted {
            let code = codes.get(&p.code_num).cloned().unwrap_or_default();
            let mut row = GridRow { key: p.proc_num, tag: "Procedure".into(), ..Default::default() };
            for (name, _, _) in &fields {
                let text = match name.as_str() {
                    "Stat" => p.proc_status.name().to_string(),
                    "Priority" => priorities.iter().find(|d| d.def_num == p.priority).map(|d| d.item_name.clone()).unwrap_or_default(),
                    "Code" => code.proc_code.clone(),
                    "Tth" => p.tooth_num.clone(),
                    "Surf" => p.surf.clone(),
                    "Description" => {
                        let mut d = String::new();
                        if p.proc_num_lab != 0 {
                            d += "^ ^ ";
                        }
                        if planned && p.planned_apt_num != 0 && p.planned_apt_num != appt.apt_num {
                            d += "(other appt) ";
                        } else if planned && p.apt_num != 0 && p.apt_num != appt.apt_num {
                            d += "(scheduled appt) ";
                        } else if !planned && p.planned_apt_num != 0 && p.planned_apt_num != appt.apt_num {
                            d += "(planned appt) ";
                        } else if !planned && p.apt_num != 0 && p.apt_num != appt.apt_num {
                            d += "(other appt) ";
                        }
                        d += if code.layman_term.is_empty() { &code.descript } else { &code.layman_term };
                        if !p.tooth_range.is_empty() {
                            d += &format!(" #{}", p.tooth_range);
                        }
                        d
                    }
                    "Fee" => format!("{:.2}", p.proc_fee * quantity(p)),
                    "Abbreviation" => code.abbr_desc.clone(),
                    "Layman's Term" => code.layman_term.clone(),
                    _ => String::new(),
                };
                row.cells.push(text.into());
            }
            grid.rows.push(row);
        }
        let attached: Vec<i64> = sorted.iter().filter(|p| if planned { p.planned_apt_num == appt.apt_num } else { p.apt_num == appt.apt_num }).map(|p| p.proc_num).collect();
        Ok((sorted, grid, attached))
    }

    /// FormApptEdit.FillComm: the patient's commlogs, and e-mails of this appointment.
    pub fn appt_comm_grid(&mut self, appt: &Appointment, show_automated: bool) -> Result<Grid> {
        let mut g = Grid::new("Communications Log - Appointment Scheduling", &[("DateTime", 80.0), ("Description", 80.0)]);
        let types: HashMap<i64, Def> = self.db.select::<Def>("WHERE Category = ?", (DefCat::CommLogTypes.0,))?.into_iter().map(|d| (d.def_num, d)).collect();
        let appt_type = types.values().filter(|d| !d.is_hidden).find(|d| d.item_value == "APPT").map(|d| d.def_num);
        let related = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::MiscColors.0,))?.get(7).and_then(|d| rgb(d.item_color));
        for c in self.db.select::<Commlog>("WHERE PatNum = ? ORDER BY CommDateTime", (appt.pat_num,))? {
            let kind = types.get(&c.comm_type).map_or("", |d| d.item_value.as_str());
            let automated = AUTO_TYPES.iter().any(|t| t.eq_ignore_ascii_case(kind)) && (c.comm_source != CommItemSource::User || kind.eq_ignore_ascii_case("FHIR"));
            if !show_automated && automated {
                continue;
            }
            let note = if automated { note_first_line(&c.note) } else { c.note.clone() };
            let row = g.add(cells([short_date(c.comm_date_time.date()), note]));
            row.key = c.commlog_num;
            row.tag = "Commlog".into();
            if Some(c.comm_type) == appt_type {
                row.back_color = related;
            }
        }
        if appt.apt_num != 0 {
            for e in self.db.select::<EmailMessage>("WHERE PatNum = ? AND AptNum = ? ORDER BY MsgDateTime", (appt.pat_num, appt.apt_num))? {
                if e.hide_in.0 & 8 != 0 {
                    continue; // HideInFlags.ApptEdit
                }
                let row = g.add(cells([short_date(e.msg_date_time.date()), e.subject.clone()]));
                row.key = e.email_message_num;
                row.tag = "Email".into();
            }
        }
        Ok(g)
    }

    /// FormApptEdit.GetLabCaseDescript, for the appointment's lab cases (LabCases.GetForApt): each lab and its state;
    /// a checked or received case ends the text there.
    fn lab_descript(&mut self, appt: &Appointment) -> Result<String> {
        if appt.apt_num == 0 {
            return Ok(String::new());
        }
        let column = if appt.apt_status == ApptStatus::Planned { "PlannedAptNum" } else { "AptNum" };
        let cases = self.db.select::<LabCase>(&format!("WHERE {column} = ?"), (appt.apt_num,))?;
        let mut s = String::new();
        for lab in cases {
            if !s.is_empty() {
                s += "\r\n";
            }
            match self.db.select_one::<Laboratory>(lab.laboratory_num)? {
                Some(l) => s += &l.description,
                None => s += "ERROR retrieving laboratory.",
            }
            if lab.date_time_checked.year() > 1880 {
                s += ", Quality Checked";
                return Ok(s);
            }
            if lab.date_time_recd.year() > 1880 {
                s += ", Received";
                return Ok(s);
            }
            s += if lab.date_time_sent.year() > 1880 { ", Sent" } else { ", Not Sent" };
            if lab.date_time_due.year() > 1880 {
                s += &format!(", Due: {} {} {}", lab.date_time_due.format("%a"), short_date_raw(lab.date_time_due.date()), short_time(lab.date_time_due));
            }
        }
        Ok(s)
    }

    /// Saves the window (UpdateListAndDB and Appointments.ApptSaveHelper). Changes whose 24.3 rules are not ported yet are refused,
    /// never saved half right.
    /// Returns the appointment's number (new for a new one).
    pub fn save_appt(&mut self, edit: &ApptEdit, c: &ApptChanges) -> Result<i64> {
        Ok(self.save_appt_full(edit, c)?.apt_num)
    }

    /// Save, with what follows it (a broken procedure to edit).
    pub fn save_appt_full(&mut self, edit: &ApptEdit, c: &ApptChanges) -> Result<SaveOutcome> {
        let mut run_proc_complete = false;
        let out = self.save_appt_inner(edit, c, &mut run_proc_complete)?;
        if out.ask.is_some() {
            return Ok(out);
        }
        // The automations of Save (ProcedureComplete when it set procedures complete, ApptComplete when it just became
        // complete), then those as the window closes with OK (ProcSchedule for newly attached procedures of a scheduled
        // appointment) and after a new appointment (ApptNewPatCreate, ApptCreate).
        let none = crate::automation::TriggerObj::None;
        let Some(appt) = self.db.select_one::<Appointment>(out.apt_num)? else { return Ok(out) };
        let attached = self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (appt.apt_num,))?;
        if run_proc_complete {
            let nums: Vec<i64> = attached.iter().map(|p| p.code_num).collect();
            let codes = self.automation_codes_of(&nums)?;
            self.automation_trigger(EnumAutomationTrigger::ProcedureComplete, Some(&codes), appt.pat_num, 0, &none)?;
        }
        let old_status = if edit.is_new { ApptStatus::None } else { edit.appt.apt_status };
        if appt.apt_status == ApptStatus::Complete {
            // Procedures.AfterProcsSetComplete with the window's chosen procedures as they were before Save (sales tax).
            let chosen: Vec<Procedure> = edit.procs.iter().filter(|p| c.attached.contains(&p.proc_num)).cloned().collect();
            self.after_procs_set_complete(&chosen)?;
        }
        if appt.apt_status == ApptStatus::Complete && old_status != ApptStatus::Complete {
            self.automation_trigger(EnumAutomationTrigger::ApptComplete, None, appt.pat_num, 0, &none)?;
        }
        // FormClosing: with InsChecksFrequency, the frequency conflicts of the attached treatment-planned procedures of a
        // scheduled appointment (discount plan limits for a patient with one), asked after Save.
        if appt.apt_status == ApptStatus::Scheduled && !c.frequency_ok {
            if let Some(text) = self.appt_frequency_question(&appt, &c.attached)? {
                return Ok(SaveOutcome { freq: Some(text), ..out });
            }
        }
        self.save_appt_close(edit, out.apt_num)?;
        Ok(out)
    }

    /// FormApptEdit.CheckFrequencies: the question for the window's chosen procedures (the treatment-planned ones), or
    /// none. Also asked on Cancel for an existing scheduled appointment.
    pub fn appt_frequency_question(&mut self, appt: &Appointment, chosen: &[i64]) -> Result<Option<String>> {
        if !self.pref_is("InsChecksFrequency", "1")? || chosen.is_empty() {
            return Ok(None);
        }
        let nums = chosen.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let procs = self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({nums}) AND ProcStatus = ? ORDER BY ProcNum"), (ProcStat::TP.0,))?;
        // In the window's (grid) order.
        let procs: Vec<Procedure> = chosen.iter().filter_map(|n| procs.iter().find(|p| p.proc_num == *n).cloned()).collect();
        if procs.is_empty() {
            return Ok(None);
        }
        let conflicts = match self.dp_sub_for_pat(appt.pat_num)? {
            None => self.frequency_conflicts(appt, &procs)?,
            Some(sub) => {
                self.dp_check_frequency_sub(&procs, appt.pat_num, appt.apt_date_time, Some(&sub), &[])?
            }
        };
        if conflicts.is_empty() {
            return Ok(None);
        }
        Ok(Some(format!("This appointment will cause frequency conflicts for the following procedures:\r\n{conflicts}\r\nDo you want to continue?")))
    }

    /// The rest of closing with OK, after the frequency question (or without one): ProcSchedule for newly attached
    /// procedures of a scheduled appointment, then ApptNewPatCreate and ApptCreate for a new one.
    pub fn save_appt_close(&mut self, edit: &ApptEdit, apt_num: i64) -> Result<()> {
        let none = crate::automation::TriggerObj::None;
        let Some(appt) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        let attached = self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (appt.apt_num,))?;
        if appt.apt_status == ApptStatus::Scheduled {
            let nums: Vec<i64> = attached.iter().filter(|p| !edit.attached_start.contains(&p.proc_num)).map(|p| p.code_num).collect();
            let mut codes = self.automation_codes_of(&nums)?;
            let mut seen = std::collections::HashSet::new();
            codes.retain(|c| seen.insert(c.clone()));
            self.automation_trigger(EnumAutomationTrigger::ProcSchedule, Some(&codes), appt.pat_num, 0, &none)?;
        }
        if edit.is_new {
            if appt.is_new_patient {
                self.automation_trigger(EnumAutomationTrigger::ApptNewPatCreate, None, appt.pat_num, appt.apt_num, &none)?;
            }
            self.automation_trigger(EnumAutomationTrigger::ApptCreate, None, appt.pat_num, appt.apt_num, &none)?;
        }
        Ok(())
    }

    fn save_appt_inner(&mut self, edit: &ApptEdit, c: &ApptChanges, run_proc_complete: &mut bool) -> Result<SaveOutcome> {
        let old = if edit.is_new {
            self.require(EnumPermType::AppointmentCreate)?;
            edit.appt.clone()
        } else {
            self.db.select_one::<Appointment>(edit.appt.apt_num)?.ok_or_else(|| crate::Error("Appointment no longer exists.".into()))?
        };
        if !edit.can_edit {
            return fail(format!("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\n{}", if old.apt_status == ApptStatus::Complete { "AppointmentCompleteEdit" } else { "AppointmentEdit" }));
        }
        if c.prov_num == 0 {
            return fail("Please select a provider.");
        }
        let minutes = c.pattern.chars().count() as i64 * 5;
        if (old.apt_date_time + chrono::TimeDelta::minutes(minutes)).date() != old.apt_date_time.date() {
            return fail("You cannot have an appointment that starts and ends on different days.");
        }
        let status_changed = !edit.is_new && c.status != old.apt_status;
        let mut new_plans = None;
        if status_changed {
            let (ask, plans) = self.check_status_change(&old, c)?;
            if ask.is_some() {
                return Ok(SaveOutcome { apt_num: old.apt_num, broken_proc: None, ask, freq: None });
            }
            new_plans = plans;
        }
        let attached_procs: Vec<Procedure> = edit.procs.iter().filter(|p| c.attached.contains(&p.proc_num)).cloned().collect();
        if c.status == ApptStatus::Complete {
            self.check_complete(&old, &attached_procs)?;
        }
        if !edit.is_new && c.pattern.chars().count() != old.pattern.chars().count() && !self.has_permission(EnumPermType::AppointmentResize)? {
            return fail(format!("Not authorized for AppointmentResize\nThe appointment length needs to be {}:{:02}", old.pattern.len() * 5 / 60, old.pattern.len() * 5 % 60));
        }
        if !edit.is_new && c.confirmed != old.confirmed && !edit.can_confirm {
            return fail("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\nApptConfirmStatusEdit");
        }
        if !matches!(c.status, ApptStatus::UnschedList | ApptStatus::Planned) {
            let check = Appointment { prov_num: c.prov_num, prov_hyg: c.prov_hyg, ..old.clone() };
            self.check_term_dates(&check, false)?;
        }
        if c.status == ApptStatus::Complete {
            let check = Appointment { prov_num: c.prov_num, prov_hyg: c.prov_hyg, clinic_num: old.clinic_num, apt_status: ApptStatus::Complete, ..old.clone() };
            // DoRemoveCompletedProcs' question is asked below, before anything is written.
            self.check_complete_late_with(&check, &attached_procs, true)?;
        }
        let date = old.apt_date_time.date();
        let parse_time = |text: &str, label: &str| -> Result<NaiveDateTime> {
            if text.trim().is_empty() {
                return Ok(date.and_time(NaiveTime::MIN));
            }
            parse_short_time(text).map(|t| date.and_time(t)).ok_or_else(|| crate::Error(format!("{label} invalid.")))
        };
        let asked = if c.time_asked_to_arrive.trim().is_empty() { cd_model::table::MIN_DATETIME } else { parse_time(&c.time_asked_to_arrive, "Time Asked To Arrive")? };
        let arrived = parse_time(&c.time_arrived, "Time Arrived")?;
        let seated = parse_time(&c.time_seated, "Time Seated")?;
        let dismissed = parse_time(&c.time_dismissed, "Time Dismissed")?;
        // Provider change and fee change check (Procedures.ShouldFeesChange with ProcFeeUpdatePrompt).
        let prov_changed = c.prov_num != old.prov_num || c.prov_hyg != old.prov_hyg;
        let new_status = if status_changed { c.status } else { old.apt_status };
        let mut update_fees = false;
        if !edit.is_new && new_status != ApptStatus::Complete && prov_changed && !matches!(new_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            let probe = Appointment { prov_num: c.prov_num, prov_hyg: c.prov_hyg, apt_status: new_status, ..old.clone() };
            let (change, ask) = self.should_fees_change(&probe, &attached_procs)?;
            update_fees = change;
            if let Some(ask) = ask {
                match c.update_fees {
                    None => return Ok(SaveOutcome { apt_num: old.apt_num, broken_proc: None, ask: Some(ask), freq: None }),
                    Some(yes) => update_fees = yes,
                }
            }
        }
        // ProcedureL.DoRemoveCompletedProcs (checkForAllProcCompl): when the appointment is set complete with some of its
        // procedures not complete yet, completed ones whose provider the appointment would change ask first.
        let mut remove_completed = true;
        if c.status == ApptStatus::Complete && !attached_procs.is_empty() && !attached_procs.iter().all(|p| p.proc_status == ProcStat::C) {
            let probe = Appointment { prov_num: c.prov_num, prov_hyg: c.prov_hyg, apt_status: ApptStatus::Complete, ..old.clone() };
            let completed: Vec<Procedure> = attached_procs.iter().filter(|p| p.proc_status == ProcStat::C && p.apt_num == old.apt_num).cloned().collect();
            use crate::appt_toolbar::ProvsKind;
            let ask = match self.complete_provs_kind(&probe, &completed)? {
                ProvsKind::Keep => None,
                ProvsKind::Ask => Some(SaveAsk::CompleteProvs),
                ProvsKind::OnClaim => Some(SaveAsk::ProvsOnClaim),
                ProvsKind::PaySplit => Some(SaveAsk::ProvsPaySplit),
                ProvsKind::NotAuthorized(perm) => Some(SaveAsk::ProvsNotAuthorized(perm.0)),
            };
            if let Some(ask) = ask {
                match c.complete_provs {
                    None => return Ok(SaveOutcome { apt_num: old.apt_num, broken_proc: None, ask: Some(ask), freq: None }),
                    Some(yes) => remove_completed = !(yes && ask == SaveAsk::CompleteProvs),
                }
            }
        }
        let mut appt = old.clone();
        appt.pattern = c.pattern.clone();
        // The slider keeps the secondary pattern as long as the pattern (ControlApptProvSlider), cut or padded with '/'.
        let len = appt.pattern.chars().count();
        let mut sec: String = appt.pattern_secondary.chars().take(len).collect();
        while sec.chars().count() < len {
            sec.push('/');
        }
        appt.pattern_secondary = sec;
        appt.priority = if c.asap { ApptPriority::ASAP } else { ApptPriority::Normal };
        appt.unsched_status = c.unsched_status;
        appt.confirmed = c.confirmed;
        appt.time_locked = c.time_locked;
        appt.color_override = c.color_override;
        appt.note = c.note.clone();
        appt.prov_num = c.prov_num;
        appt.prov_hyg = c.prov_hyg;
        appt.is_hygiene = c.is_hygiene;
        appt.assistant = c.assistant;
        appt.is_new_patient = c.is_new_patient;
        appt.date_time_asked_to_arrive = asked;
        appt.date_time_arrived = arrived;
        appt.date_time_seated = seated;
        appt.date_time_dismissed = dismissed;
        appt.appointment_type_num = c.appt_type;
        if status_changed {
            appt.apt_status = c.status;
        }
        appt.ins_plan1 = edit.appt.ins_plan1;
        appt.ins_plan2 = edit.appt.ins_plan2;
        if let Some((p1, p2)) = new_plans {
            appt.ins_plan1 = p1;
            appt.ins_plan2 = p2;
        }
        // ProcDescript and ProcsColored from the procedures that will be attached.
        self.set_proc_descript(&mut appt, &attached_procs)?;
        // NextAptNum: the newest planned appointment the attached procedures come from.
        // (A planned appointment keeps its own; the scheduled appointments sharing its procedures are redone below.)
        let planned_nums: Vec<i64> = attached_procs.iter().filter(|p| p.planned_apt_num != 0).map(|p| p.planned_apt_num).collect();
        if appt.apt_status != ApptStatus::Planned {
            appt.next_apt_num = 0;
        }
        if appt.apt_status != ApptStatus::Planned && !planned_nums.is_empty() {
            let list: Vec<String> = planned_nums.iter().map(|n| n.to_string()).collect();
            let planned = self.db.select::<Appointment>(&format!("WHERE AptNum IN ({}) ORDER BY AptDateTime DESC, SecDateTEntry DESC LIMIT 1", list.join(",")), ())?;
            appt.next_apt_num = planned.first().map_or(0, |a| a.apt_num);
        }
        let previous = old.date_t_stamp;
        if edit.is_new {
            // Appointments.InsertIncludeAptNum: every appointment gets a confirmation state and a provider.
            if appt.confirmed == 0 {
                appt.confirmed = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder LIMIT 1", (DefCat::ApptConfirmed.0,))?.first().map_or(0, |d| d.def_num);
            }
            if appt.prov_num == 0 {
                appt.prov_num = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |p| p.prov_num);
            }
            appt.sec_user_num_entry = self.user.user_num;
        }
        // 24.3 writes the appointment before it works out NextAptNum, and the history entry shows it so; the new value
        // is written when the window closes (Appointments.Sync), without a history entry.
        let next_apt_num = appt.next_apt_num;
        appt.next_apt_num = if edit.is_new { edit.appt.next_apt_num } else { old.next_apt_num };
        if edit.is_new {
            self.db.insert(&mut appt)?;
            self.history_entry(&appt, HistAppointmentAction::Created)?;
        } else if self.db.update(&appt, &old)? {
            // Appointments.Update: sent to the unscheduled list, the operatory is cleared (SetAptStatus, with a history
            // entry of its own before Update's).
            if appt.apt_status == ApptStatus::UnschedList && old.apt_status != ApptStatus::UnschedList {
                appt.op = 0;
                self.db.execute("UPDATE appointment SET AptStatus = ?, Op = 0 WHERE AptNum = ?", (appt.apt_status.0, appt.apt_num))?;
                self.history_entry(&appt, HistAppointmentAction::Changed)?;
            }
            self.history_entry(&appt, HistAppointmentAction::Changed)?;
        }
        if appt.next_apt_num != next_apt_num {
            self.db.execute("UPDATE appointment SET NextAptNum = ? WHERE AptNum = ?", (next_apt_num, appt.apt_num))?;
            appt.next_apt_num = next_apt_num;
        }
        // Saving a planned appointment: each scheduled appointment of the patient whose procedures are chosen here (or
        // no longer are) points to its newest planned appointment (Appointments.UpdateAppointment's planned branch).
        if appt.apt_status == ApptStatus::Planned {
            let pat_procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus <> ?", (appt.pat_num, ProcStat::D.0))?;
            let pat_appts = self.db.select::<Appointment>("WHERE PatNum = ?", (appt.pat_num,))?;
            for o in pat_appts.iter().filter(|o| o.apt_num != appt.apt_num && o.apt_status != ApptStatus::Planned) {
                let sched: Vec<&Procedure> = pat_procs.iter().filter(|p| p.apt_num == o.apt_num).collect();
                let mut nums: Vec<i64> = vec![];
                for p in sched.iter().filter(|p| p.planned_apt_num != 0) {
                    if !nums.contains(&p.planned_apt_num) {
                        nums.push(p.planned_apt_num);
                    }
                }
                let existing = nums.contains(&appt.apt_num);
                let overlapped = sched.iter().any(|p| c.attached.contains(&p.proc_num));
                if !existing && overlapped {
                    nums.push(appt.apt_num);
                } else if existing && !overlapped {
                    nums.retain(|n| *n != appt.apt_num);
                }
                let mut newest: Vec<&Appointment> = pat_appts.iter().filter(|x| nums.contains(&x.apt_num)).collect();
                newest.sort_by(|a, b| b.apt_date_time.cmp(&a.apt_date_time).then(b.sec_date_t_entry.cmp(&a.sec_date_t_entry)));
                let mut n = o.clone();
                n.next_apt_num = newest.first().map_or(0, |x| x.apt_num);
                if n.next_apt_num != o.next_apt_num {
                    self.automation_appt_update(&n, o)?;
                }
            }
        }
        // Procedures.ProcsAptNumHelper: attach and detach. A procedure taken from another appointment gets an entry on both
        // appointments, and the other appointment's description is redone without it (UpdateOtherApptDesc; written as the
        // window closes, Appointments.Sync).
        let mut window_procs = edit.procs.clone();
        let mover = self.user.clone();
        let mut others: Vec<(Appointment, Appointment)> = vec![];
        for i in 0..window_procs.len() {
            let p = window_procs[i].clone();
            let mut new = p.clone();
            let attaching = c.attached.contains(&p.proc_num);
            let planned = appt.apt_status == ApptStatus::Planned;
            if !attaching && planned && p.planned_apt_num == appt.apt_num {
                new.planned_apt_num = 0;
            } else if !attaching && !planned && p.apt_num == appt.apt_num {
                new.apt_num = 0;
            } else if attaching && !edit.attached_start.contains(&p.proc_num) && planned {
                // Attaching to this planned appointment, perhaps from another planned appointment.
                if p.planned_apt_num != 0 && p.planned_apt_num != appt.apt_num {
                    let other = match others.iter().find(|(o, _)| o.apt_num == p.planned_apt_num) {
                        Some((o, _)) => Some(o.clone()),
                        None => self.db.select_one::<Appointment>(p.planned_apt_num)?,
                    }
                    .filter(|o| o.apt_status == ApptStatus::Planned);
                    let other_date = other.as_ref().map_or(format!("[INVALID #{}]", p.planned_apt_num), |o| short_date(o.apt_date_time.date()));
                    let abbr = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|x| x.abbr_desc).unwrap_or_default();
                    let to = short_date(appt.apt_date_time.date());
                    let text = format!("Procedure {abbr} moved from planned appointment created on {other_date} to planned appointment created on {to}");
                    security_log::write_full(&mut self.db, &mover, EnumPermType::AppointmentEdit, appt.pat_num, &text, appt.apt_num, old.date_t_stamp)?;
                    let text = format!("Procedure {abbr} moved from planned appointment created on {other_date} to planned appointment created on {other_date}");
                    let (o_pat, o_num, o_stamp) = other.as_ref().map_or((appt.pat_num, 0, cd_model::table::MIN_DATETIME), |o| (o.pat_num, o.apt_num, o.date_t_stamp));
                    security_log::write_full(&mut self.db, &mover, EnumPermType::AppointmentEdit, o_pat, &text, o_num, o_stamp)?;
                    window_procs[i].planned_apt_num = appt.apt_num;
                    if let Some(mut o) = other {
                        let kept: Vec<Procedure> = window_procs.iter().filter(|x| x.planned_apt_num == o.apt_num).cloned().collect();
                        self.set_proc_descript(&mut o, &kept)?;
                        match others.iter_mut().find(|(x, _)| x.apt_num == o.apt_num) {
                            Some(e) => e.0 = o,
                            None => {
                                let start = self.db.select_one::<Appointment>(o.apt_num)?.unwrap_or_else(|| o.clone());
                                others.push((o, start));
                            }
                        }
                    }
                }
                new.planned_apt_num = appt.apt_num;
            } else if attaching && !edit.attached_start.contains(&p.proc_num) {
                if p.apt_num != 0 && p.apt_num != appt.apt_num {
                    let other = match others.iter().find(|(o, _)| o.apt_num == p.apt_num) {
                        Some((o, _)) => Some(o.clone()),
                        None => self.db.select_one::<Appointment>(p.apt_num)?,
                    };
                    let other_date = other.as_ref().map_or(format!("[INVALID #{}]", p.apt_num), |o| short_date(o.apt_date_time.date()));
                    let abbr = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|x| x.abbr_desc).unwrap_or_default();
                    let to = appt.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p").to_string();
                    let text = format!("Procedure {abbr} moved from appointment on {other_date} to appointment on {to}");
                    security_log::write_full(&mut self.db, &mover, EnumPermType::AppointmentEdit, appt.pat_num, &text, appt.apt_num, old.date_t_stamp)?;
                    let text = format!("Procedure {abbr} moved from appointment on {other_date} to appointment on {other_date}");
                    let (o_pat, o_num, o_stamp) = other.as_ref().map_or((appt.pat_num, 0, cd_model::table::MIN_DATETIME), |o| (o.pat_num, o.apt_num, o.date_t_stamp));
                    security_log::write_full(&mut self.db, &mover, EnumPermType::AppointmentEdit, o_pat, &text, o_num, o_stamp)?;
                    window_procs[i].apt_num = appt.apt_num;
                    if let Some(mut o) = other {
                        // SetProcDescript keeps only the procedures still on that appointment.
                        let kept: Vec<Procedure> = window_procs
                            .iter()
                            .filter(|x| if o.apt_status == ApptStatus::Planned { x.planned_apt_num == o.apt_num } else { x.apt_num == o.apt_num })
                            .cloned()
                            .collect();
                        self.set_proc_descript(&mut o, &kept)?;
                        match others.iter_mut().find(|(x, _)| x.apt_num == o.apt_num) {
                            Some(e) => e.0 = o,
                            None => {
                                let start = self.db.select_one::<Appointment>(o.apt_num)?.unwrap_or_else(|| o.clone());
                                others.push((o, start));
                            }
                        }
                    }
                }
                new.apt_num = appt.apt_num;
            } else {
                continue;
            }
            window_procs[i].apt_num = new.apt_num;
            window_procs[i].planned_apt_num = new.planned_apt_num;
            self.db.update(&new, &p)?;
        }
        for (new, start) in &others {
            self.db.update(new, start)?;
        }
        // Appointments.Update: a callback request is over once the appointment is no longer scheduled.
        if !edit.is_new && appt.apt_status != ApptStatus::Scheduled {
            self.delete_callback_alerts(appt.apt_num)?;
        }
        // Procedures.UpdateProcsInApptHelper: for a completed appointment the procedures are completed; otherwise the
        // provider, clinic and date of the attached procedures follow it (ChangeProcInAppointment).
        let complete = appt.apt_status == ApptStatus::Complete;
        if complete && attached_procs.iter().any(|p| p.proc_status != ProcStat::C) {
            self.complete_procs_in_appt(&appt, &old, remove_completed)?;
            *run_proc_complete = true;
        }
        let fee_data = if update_fees && !complete {
            Some((self.ins_data(appt.pat_num)?, self.db.select_one::<Patient>(appt.pat_num)?.unwrap_or_default()))
        } else {
            None
        };
        for p in self.db.select::<Procedure>("WHERE AptNum = ? AND ProcStatus <> ?", (appt.apt_num, ProcStat::D.0))? {
            if complete {
                break;
            }
            // Completed (and existing) procedures change only with ProcCompleteEdit (ProcExistingEdit) for their date.
            if !self.proc_compl_edit_authorized(&p)? {
                continue;
            }
            let mut new = self.change_proc_in_appt(&appt, p.clone())?;
            let ortho = !self.db.rows("SELECT ProcNum FROM orthoproclink WHERE ProcNum = ?", (p.proc_num,))?.is_empty();
            if let (Some((data, pat)), false) = (&fee_data, ortho) {
                new.proc_fee = self.proc_fee(data, pat, &new)?;
            }
            self.db.update(&new, &p)?;
        }
        // Appointments.TryAddPerVisitProcCodesToAppt (ApptSaveHelper, after the procedures).
        let status_before = if edit.is_new { ApptStatus::None } else { old.apt_status };
        if !self.try_add_per_visit(&appt, status_before)?.is_empty() {
            if let Some(a) = self.db.select_one::<Appointment>(appt.apt_num)? {
                appt.proc_descript = a.proc_descript;
                appt.procs_colored = a.procs_colored;
            }
        }
        let user = self.user.clone();
        if edit.is_new {
            let text = format!("{}, {}", appt.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"), appt.proc_descript);
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentCreate, appt.pat_num, &text, appt.apt_num, previous)?;
            return Ok(SaveOutcome { apt_num: appt.apt_num, broken_proc: None, ask: None, freq: None });
        }
        if c.confirmed != old.confirmed {
            let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Def>(n)?.map(|d| d.item_name).unwrap_or_default()) };
            let text = format!("Appointment confirmation status changed from {} to {} from the appointment edit window.", name(self, old.confirmed)?, name(self, c.confirmed)?);
            security_log::write_full(&mut self.db, &user, EnumPermType::ApptConfirmStatusEdit, appt.pat_num, &text, appt.apt_num, previous)?;
        }
        let perm = if old.apt_status == ApptStatus::Complete { EnumPermType::AppointmentCompleteEdit } else { EnumPermType::AppointmentEdit };
        let mut text = format!("{}, {}", short_date(appt.apt_date_time.date()), appt.proc_descript);
        if complete && old.apt_status != ApptStatus::Complete {
            text += ", Set Complete";
        }
        if complete {
            text += &self.ins_plan_changes(&old, &appt)?;
        }
        security_log::write_full(&mut self.db, &user, perm, appt.pat_num, &text, appt.apt_num, previous)?;
        // AppointmentL.BreakApptHelper: the status (with its own history entry for a Missed or Cancelled code), the entry,
        // and the broken procedure charted.
        let mut broken_proc = None;
        // With BrokenApptRequiredOnMove, a scheduled appointment sent to the unscheduled list is broken here first (it
        // goes on to the unscheduled list when FrmApptBreakRequired was answered: finish_break).
        let required = self.db.pref("BrokenApptRequiredOnMove")?.as_deref() == Some("1") && old.apt_status == ApptStatus::Scheduled && appt.apt_status == ApptStatus::UnschedList;
        if (appt.apt_status == ApptStatus::Broken && old.apt_status != ApptStatus::Broken) || required {
            let code = if c.broken_code != 0 { self.db.select_one::<ProcedureCode>(c.broken_code)? } else { None };
            let suppress = code.as_ref().is_some_and(|x| x.proc_code == "D9986" || x.proc_code == "D9987");
            if required {
                // Appointments.SetAptStatus(Broken).
                self.db.execute("UPDATE appointment SET AptStatus = ? WHERE AptNum = ?", (ApptStatus::Broken.0, appt.apt_num))?;
                appt = self.db.select_one::<Appointment>(appt.apt_num)?.unwrap_or(appt);
            }
            if !suppress {
                self.history_entry(&appt, HistAppointmentAction::Changed)?;
            }
            // The status is Broken by now, so the entry is never the completed one.
            let text = format!("{}, {}, Broken from the Appts module.", appt.proc_descript, appt.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentEdit, appt.pat_num, &text, appt.apt_num, previous)?;
            if let Some(code) = code {
                broken_proc = Some(self.chart_broken_proc(&appt, &code)?);
            }
        }
        // Save's extra entry for an appointment sent to the unscheduled list.
        if appt.apt_status == ApptStatus::UnschedList && old.apt_status != ApptStatus::UnschedList {
            let perm = if old.apt_status == ApptStatus::Complete { EnumPermType::AppointmentCompleteEdit } else { EnumPermType::AppointmentMove };
            let text = format!("{}, {}, Sent to Unscheduled List", appt.proc_descript, appt.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
            security_log::write_full(&mut self.db, &user, perm, appt.pat_num, &text, appt.apt_num, previous)?;
        }
        Ok(SaveOutcome { apt_num: appt.apt_num, broken_proc, ask: None, freq: None })
    }

    /// Appointments.SetProcDescript: "#12-MOD-Comp, Pro" and the same with each procedure's color.
    pub(crate) fn set_proc_descript(&mut self, appt: &mut Appointment, procs: &[Procedure]) -> Result<()> {
        appt.proc_descript.clear();
        appt.procs_colored.clear();
        // Newer databases keep an order for these; older ones list them as entered.
        let order = if self.db.has_column("procapptcolor", "ItemOrder") { "ORDER BY ItemOrder" } else { "ORDER BY ProcApptColorNum" };
        let colors = self.db.select::<ProcApptColor>(order, ())?;
        for p in procs {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            if !appt.proc_descript.is_empty() {
                appt.proc_descript += ", ";
            }
            let mut one = match code.treat_area {
                TreatmentArea::Surf => format!("#{}-{}-", p.tooth_num, p.surf),
                TreatmentArea::Tooth => format!("#{}-", p.tooth_num),
                TreatmentArea::Quad | TreatmentArea::Arch => format!("{}-", p.surf),
                TreatmentArea::Sextant => format!("S{}-", p.surf),
                _ => String::new(),
            };
            one += &code.abbr_desc;
            appt.proc_descript += &one;
            let mut color: i32 = 0xFF00_0000u32 as i32;
            let mut previous = String::new();
            if let Some(m) = colors.iter().find(|pc| {
                let (a, b) = pc.code_range.split_once('-').map_or((pc.code_range.trim(), pc.code_range.trim()), |(a, b)| (a.trim(), b.trim()));
                code.proc_code.as_str() >= a && code.proc_code.as_str() <= b
            }) {
                color = m.color_text;
                if m.show_previous_date {
                    let d = self.recent_proc_date(appt, &m.code_range)?;
                    if !d.is_empty() {
                        previous = format!(" ({d})");
                    }
                }
            }
            appt.procs_colored += &format!("<span color=\"{color}\">{one}{previous}</span>");
        }
        Ok(())
    }

    /// Procedures.GetRecentProcDateString: the last time a procedure in the range was done before this visit, as M/yy.
    fn recent_proc_date(&mut self, appt: &Appointment, range: &str) -> Result<String> {
        let (a, b) = range.split_once('-').map_or((range.trim(), range.trim()), |(a, b)| (a.trim(), b.trim()));
        let date = if appt.apt_date_time.year() < 1880 { Local::now().date_naive() } else { appt.apt_date_time.date() };
        let rows = self.db.query::<Procedure>(
            "SELECT procedurelog.* FROM procedurelog LEFT JOIN procedurecode ON procedurecode.CodeNum = procedurelog.CodeNum \
             WHERE PatNum = ? AND ProcDate < ? AND ProcStatus IN (?, ?, ?) AND procedurecode.ProcCode >= ? AND procedurecode.ProcCode <= ? \
             ORDER BY ProcDate DESC LIMIT 1",
            (appt.pat_num, date.format("%Y-%m-%d").to_string(), ProcStat::C.0, ProcStat::EC.0, ProcStat::EO.0, a.to_string(), b.to_string()),
        )?;
        Ok(rows.first().filter(|p| p.proc_date.year() >= 1880).map_or(String::new(), |p| p.proc_date.format("%-m/%y").to_string()))
    }

    /// HistAppointments.CreateHistoryEntry: a copy of the appointment as it now is, with who changed it.
    pub(crate) fn history_entry(&mut self, appt: &Appointment, action: HistAppointmentAction) -> Result<()> {
        self.history_entry_num(appt, action).map(|_| ())
    }

    /// HistAppointments.CreateHistoryEntry, returning the new row's key.
    pub(crate) fn history_entry_num(&mut self, appt: &Appointment, action: HistAppointmentAction) -> Result<i64> {
        let mut h = HistAppointment::default();
        // HistAppointment.SetAppt copies every field the two tables share.
        for (i, col) in <HistAppointment as cd_model::table::Table>::COLS.iter().enumerate() {
            if let Some(j) = <Appointment as cd_model::table::Table>::COLS.iter().position(|a| a.name == col.name) {
                cd_model::table::Table::set(&mut h, i, &cd_model::table::Table::get(appt, j));
            }
        }
        h.hist_user_num = self.user.user_num;
        h.hist_appt_action = action;
        // ApptSource is the user's eService type, which ordinary users do not have.
        Ok(self.db.insert(&mut h)?)
    }
}

/// Procedure.Quantity: base units plus unit quantity, at least one.
/// ClaimProcs.GetPatPortion: the fee less insurance (estimates and payments with their write-offs), plus the
/// procedure's adjustments, rounded to the cent.
fn pat_portion(p: &Procedure, cps: &[ClaimProc], adjs: &[Adjustment]) -> f64 {
    let mut port = p.proc_fee * quantity(p);
    for c in cps.iter().filter(|c| c.proc_num == p.proc_num && c.status != ClaimProcStatus::Preauth) {
        if matches!(c.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist) {
            let wo = if c.write_off_est_override != -1.0 { c.write_off_est_override } else if c.write_off_est != -1.0 { c.write_off_est } else { 0.0 };
            port -= c.ins_pay_est + wo;
        }
        if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim) {
            port -= c.ins_pay_amt + c.write_off;
        }
    }
    port += adjs.iter().filter(|a| a.proc_num == p.proc_num).map(|a| a.adj_amt).sum::<f64>();
    crate::dyn_plans::math_round2(port)
}

pub fn quantity(p: &Procedure) -> f64 {
    ((p.base_units + p.unit_qty) as f64).max(1.0)
}

/// Commlogs.GetNoteFirstLine: automated notes show their first line, at most 38 characters.
fn note_first_line(note: &str) -> String {
    if let Some(i) = note.find("\r\n") {
        if i <= 38 {
            return format!("{}(...)", &note[..i]);
        }
    }
    if note.chars().count() > 38 {
        return format!("{}(...)", note.chars().take(38).collect::<String>());
    }
    note.to_string()
}

/// DateTime.Parse of a time as users type it: "2:30 PM", "14:30", "2:30pm", "2pm".
pub fn parse_short_time(text: &str) -> Option<NaiveTime> {
    let t = text.trim().to_uppercase().replace('.', "");
    let (body, pm, am) = if let Some(b) = t.strip_suffix("PM") {
        (b.trim().to_string(), true, false)
    } else if let Some(b) = t.strip_suffix("AM") {
        (b.trim().to_string(), false, true)
    } else {
        (t.clone(), false, false)
    };
    let mut parts = body.split(':');
    let h: u32 = parts.next()?.trim().parse().ok()?;
    let m: u32 = parts.next().map_or(Some(0), |m| m.trim().parse().ok())?;
    let s: u32 = parts.next().map_or(Some(0), |s| s.trim().parse().ok())?;
    let h = match (pm, am) {
        (true, _) if h < 12 => h + 12,
        (_, true) if h == 12 => 0,
        _ => h,
    };
    NaiveTime::from_hms_opt(h, m, s)
}

#[allow(dead_code)]
fn _unused(t: NaiveDateTime) -> u32 {
    t.hour()
}

mod more;
pub use more::{DeleteProcsAsk, LabCaseEdit, PlanPickRow};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times() {
        assert_eq!(parse_short_time("2:30 PM"), NaiveTime::from_hms_opt(14, 30, 0));
        assert_eq!(parse_short_time("12:05 am"), NaiveTime::from_hms_opt(0, 5, 0));
        assert_eq!(parse_short_time("9"), NaiveTime::from_hms_opt(9, 0, 0));
        assert_eq!(parse_short_time("x"), None);
    }
    #[test]
    fn teeth() {
        assert_eq!((tooth_int("3"), tooth_int("A"), tooth_int("K"), tooth_int("53"), tooth_int("")), (3, 4, 20, 3, -1));
    }
    #[test]
    fn first_line() {
        assert_eq!(note_first_line("short"), "short");
        assert_eq!(note_first_line("line one\r\nline two"), "line one(...)");
    }
}

impl Session {
    /// FormApptsOther.MakeAppointment, for an unscheduled appointment: puts it at the time and operatory clicked.
    pub fn move_appt_to_slot(&mut self, apt_num: i64, op_num: i64, at: NaiveDateTime) -> Result<Appointment> {
        let old = self.db.select_one::<Appointment>(apt_num)?.ok_or_else(|| crate::Error("Appointment no longer exists.".into()))?;
        let mut a = old.clone();
        a.apt_date_time = at;
        a.op = op_num;
        let patient = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
        if patient.ask_to_arrive_early > 0 {
            a.date_time_asked_to_arrive = at - chrono::TimeDelta::minutes(patient.ask_to_arrive_early as i64);
        }
        self.assign_fields_for_operatory(&mut a)?;
        a.apt_status = ApptStatus::Scheduled;
        let user = self.user.clone();
        let text = format!("{}, from {}, to {}", a.proc_descript, old.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"), a.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
        security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentMove, a.pat_num, &text, a.apt_num, old.date_t_stamp)?;
        if self.db.update(&a, &old)? {
            self.history_entry(&a, HistAppointmentAction::Changed)?;
        }
        Ok(a)
    }

    /// Appointments.SetAptStatus(UnschedList): off the book, out of its operatory.
    pub fn send_to_unscheduled(&mut self, apt_num: i64) -> Result<()> {
        let Some(old) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        let mut a = old.clone();
        a.apt_status = ApptStatus::UnschedList;
        a.op = 0;
        if self.db.update(&a, &old)? {
            self.history_entry(&a, HistAppointmentAction::Changed)?;
        }
        Ok(())
    }

    /// After a new appointment is placed: shortened if it runs into the next one or an NS blockout (and saved). True when
    /// shortened, which the user is told.
    pub fn fit_appt(&mut self, apt_num: i64) -> Result<bool> {
        let Some(old) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(false) };
        let mut a = old.clone();
        if !self.shorten_to_fit(&mut a)? {
            return Ok(false);
        }
        if self.db.update(&a, &old)? {
            self.history_entry(&a, HistAppointmentAction::Changed)?;
        }
        Ok(true)
    }
}

impl Session {
    /// The status checks of Save (UpdateListAndDB), in 24.3's order. Returns a question to ask first, or the patient's
    /// current plans when un-completing or un-breaking moves the appointment to them.
    fn check_status_change(&mut self, old: &Appointment, c: &ApptChanges) -> Result<(Option<SaveAsk>, Option<(i64, i64)>)> {
        let not_built = |what: &str| fail(format!("{what} is not built yet in this program. Use the original program for that, or keep the status."));
        if c.status == ApptStatus::Broken && !matches!(old.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            if self.break_choices(old)?.is_some() && c.broken_code == 0 {
                return fail("Please select a broken procedure type.");
            }
            if c.break_to == crate::appt_break::BreakTo::Pinboard {
                return not_built("Sending a broken appointment to the pinboard from this window");
            }
            self.check_break(old, c.break_to, (c.broken_code != 0).then_some(c.broken_code))?;
        }
        let required = self.db.pref("BrokenApptRequiredOnMove")?.as_deref() == Some("1") && old.apt_status == ApptStatus::Scheduled && c.status == ApptStatus::UnschedList;
        if required {
            self.check_break(old, crate::appt_break::BreakTo::Unsched, (c.broken_code != 0).then_some(c.broken_code))?;
        }
        if old.apt_status != ApptStatus::UnschedList && c.status == ApptStatus::UnschedList {
            self.require(EnumPermType::AppointmentMove)?;
            if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (old.pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
                return fail("Not allowed to send this appointment to the unscheduled list due to patient restriction Appointment Scheduling.");
            }
        }
        // Un-completing or un-breaking: the appointment moves to the patient's current plans, after a question.
        let mut plans = None;
        if (old.apt_status == ApptStatus::Complete && c.status != ApptStatus::Complete) || (old.apt_status == ApptStatus::Broken && c.status != ApptStatus::Broken) {
            let (p1, p2) = self.current_plans(old.pat_num)?;
            if p1 != old.ins_plan1 || p2 != old.ins_plan2 {
                if !c.plans_ok {
                    return Ok((Some(SaveAsk::PlansChanged), None));
                }
                plans = Some((p1, p2));
            }
        }
        // ApptPreventChangesToCompleted: a completed appointment with completed procedures keeps its status.
        if old.apt_status == ApptStatus::Complete && c.status != ApptStatus::Complete {
            if let Some(msg) = self.completed_appt_guard(old, &c.attached, "change the appointment status")? {
                return fail(msg);
            }
        }
        Ok((None, plans))
    }

    /// Procedures.IsProcComplEditAuthorized (silent): ProcCompleteEdit, or ProcExistingEdit for EO and EC, for the date
    /// 24.3 checks (GetDateForPermCheck).
    pub(crate) fn proc_compl_edit_authorized(&mut self, p: &Procedure) -> Result<bool> {
        Ok(match p.proc_status {
            ProcStat::C => self.require_dated(EnumPermType::ProcCompleteEdit, p.proc_date, 0, -1.0).is_ok(),
            ProcStat::EO | ProcStat::EC => self.require_for_date(EnumPermType::ProcExistingEdit, p.date_entry_c).is_ok(),
            _ => true,
        })
    }

    /// Procedures.ShouldFeesChange for the appointment's attached procedures with its new provider: whether the fees
    /// change, and the question to ask first (ProcFeeUpdatePrompt 2 and 3).
    fn should_fees_change(&mut self, appt: &Appointment, procs: &[Procedure]) -> Result<(bool, Option<SaveAsk>)> {
        let mode = self.db.pref("ProcFeeUpdatePrompt")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        if mode == 1 {
            return Ok((true, None));
        }
        if mode != 2 && mode != 3 {
            return Ok((false, None));
        }
        let mut pairs = vec![];
        for old in procs {
            pairs.push((self.change_proc_in_appt(appt, old.clone())?, old.clone()));
        }
        self.fees_change_pairs(appt.pat_num, &pairs)
    }

    /// Procedures.ShouldFeesChange for (new, old) procedures: whether the fees change and the question to ask first.
    pub(crate) fn fees_change_pairs(&mut self, pat_num: i64, pairs: &[(Procedure, Procedure)]) -> Result<(bool, Option<SaveAsk>)> {
        let mode = self.db.pref("ProcFeeUpdatePrompt")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        if mode == 1 {
            return Ok((true, None));
        }
        if mode != 2 && mode != 3 {
            return Ok((false, None));
        }
        let procs: Vec<Procedure> = pairs.iter().map(|(_, o)| o.clone()).collect();
        let data = self.ins_data(pat_num)?;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let nums = procs.iter().map(|p| p.proc_num.to_string()).collect::<Vec<_>>().join(",");
        let (mut cps, adjs) = if procs.is_empty() {
            (vec![], vec![])
        } else {
            (
                self.db.query::<ClaimProc>(&format!("SELECT * FROM claimproc WHERE ProcNum IN ({nums})"), ())?,
                self.db.query::<Adjustment>(&format!("SELECT * FROM adjustment WHERE ProcNum IN ({nums})"), ())?,
            )
        };
        for (new, old) in pairs {
            let mut new = new.clone();
            new.proc_fee = self.proc_fee(&data, &pat, &new)?;
            if mode == 3 {
                if new.proc_fee != old.proc_fee {
                    return Ok((true, Some(SaveAsk::FeesAmount)));
                }
                continue;
            }
            let before = pat_portion(old, &cps, &adjs);
            self.compute_estimates(&new, &mut cps, false, &data, None, false)?;
            let after = pat_portion(&new, &cps, &adjs);
            if before != after {
                return Ok((true, Some(SaveAsk::FeesPatPortion)));
            }
        }
        Ok((false, None))
    }

    /// The patient's primary and secondary dental plans now (PatPlans.GetOrdinal(PriSecMed.Primary/Secondary): medical
    /// plans are skipped), 0 for none.
    fn current_plans(&mut self, pat_num: i64) -> Result<(i64, i64)> {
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

    /// Save with ApptsRequireProc on: a scheduled or planned appointment needs a procedure. 24.3 saves first, then says
    /// so and keeps the window open.
    pub fn needs_a_procedure(&mut self, status: ApptStatus, attached: usize) -> Result<bool> {
        Ok(self.db.pref("ApptsRequireProc")?.as_deref() == Some("1") && matches!(status, ApptStatus::Scheduled | ApptStatus::Planned) && attached == 0)
    }

    /// UnscheduledListNoRecalls: a recall appointment (on the recall's scheduled day, with one of its trigger procedures)
    /// can't go to the unscheduled list; 24.3 offers to delete it instead.
    pub fn is_recall_appointment(&mut self, appt: &Appointment, attached: &[i64]) -> Result<bool> {
        if self.db.pref("UnscheduledListNoRecalls")?.as_deref() != Some("1") || attached.is_empty() {
            return Ok(false);
        }
        let list: Vec<String> = attached.iter().map(|n| n.to_string()).collect();
        let codes: Vec<i64> = self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({})", list.join(",")), ())?.iter().map(|p| p.code_num).collect();
        let mut recalls = self.db.select::<Recall>("WHERE PatNum = ?", (appt.pat_num,))?;
        let showing: Vec<i64> = self.db.pref("RecallTypesShowingInList")?.unwrap_or_default().split(',').filter_map(|v| v.trim().parse().ok()).collect();
        if !showing.is_empty() {
            recalls.retain(|r| showing.contains(&r.recall_type_num));
        }
        for r in recalls.iter().filter(|r| !r.is_disabled) {
            if r.date_scheduled != appt.apt_date_time.date() {
                continue;
            }
            let triggers = self.db.select::<RecallTrigger>("WHERE RecallTypeNum = ?", (r.recall_type_num,))?;
            if codes.iter().any(|c| triggers.iter().any(|t| t.code_num == *c)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Commlogs.GetDeleteApptCommlogMessage: the question before a deleted appointment's note is kept as a commlog.
    pub fn delete_note_question(note: &str, status: ApptStatus) -> String {
        if note.is_empty() {
            return String::new();
        }
        let mut text = if matches!(status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) { "Save patient note in CommLog?" } else { "Save appointment note in CommLog?" }.to_string();
        text += "\r\n\r\n";
        text += &note.chars().take(30).collect::<String>();
        if note.chars().count() > 30 {
            text += "...";
        }
        text
    }

    /// The Delete button (FormApptEdit.OnDelete_Click after its questions): the note kept as a commlog when asked,
    /// Appointments.Delete, and the audit entry.
    pub fn delete_appt(&mut self, apt_num: i64, keep_note: bool) -> Result<()> {
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        let perm = if a.apt_status == ApptStatus::Complete { EnumPermType::AppointmentCompleteDelete } else { EnumPermType::AppointmentDelete };
        self.require(perm)?;
        if keep_note && !a.note.is_empty() {
            let note = if matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
                format!("Deleted Pt NOTE from schedule, saved copy: {}", a.note)
            } else if a.proc_descript.is_empty() {
                format!("Deleted Appt. & saved note: {}", a.note)
            } else {
                format!("Deleted Appt. & saved note: {}: {}", a.proc_descript, a.note)
            };
            // A plain insert, as 24.3's: no Commlog window and no entry of its own.
            let comm_type = self.comm_types(false)?.iter().find(|d| d.item_value == "APPT").map_or(0, |d| d.def_num);
            let mut log = Commlog { pat_num: a.pat_num, comm_date_time: chrono::Local::now().naive_local(), comm_type, note, user_num: self.user.user_num, ..Default::default() };
            self.db.insert(&mut log)?;
        }
        self.remove_appt(&a)?;
        let user = self.user.clone();
        let text = format!("Delete for date/time: {}", a.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
        security_log::write_full(&mut self.db, &user, perm, a.pat_num, &text, a.apt_num, a.date_t_stamp)?;
        Ok(())
    }

    /// Cancel on a new appointment: 24.3's entry, and the appointment taken away again if Save had already written it.
    pub fn cancel_new_appt(&mut self, edit: &ApptEdit, saved: Option<i64>) -> Result<()> {
        let user = self.user.clone();
        let text = format!("Create cancel for date/time: {}", edit.appt.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
        security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentEdit, edit.appt.pat_num, &text, saved.unwrap_or(0), edit.appt.date_t_stamp)?;
        if let Some(num) = saved {
            if let Some(a) = self.db.select_one::<Appointment>(num)? {
                self.remove_appt(&a)?;
            }
        }
        Ok(())
    }

    /// Appointments.Delete.
    pub(crate) fn remove_appt(&mut self, a: &Appointment) -> Result<()> {
        let n = a.apt_num;
        if a.is_new_patient {
            // Procedures.SetDateFirstVisit, situation 3: cleared unless there are completed procedures.
            let done: Vec<Procedure> = self.db.query(
                "SELECT procedurelog.* FROM procedurelog INNER JOIN procedurecode ON procedurecode.CodeNum = procedurelog.CodeNum \
                 AND procedurecode.ProcCode NOT IN ('D9986','D9987') WHERE PatNum = ? AND ProcStatus = 2 LIMIT 1",
                (a.pat_num,),
            )?;
            if done.is_empty() {
                self.db.execute("UPDATE patient SET DateFirstVisit = '0001-01-01' WHERE PatNum = ?", (a.pat_num,))?;
            }
        }
        for col in ["PlannedAptNum", "AptNum"] {
            self.db.execute(&format!("UPDATE procedurelog SET ProcDate = CURDATE() WHERE ProcDate < '1880-01-01' AND {col} = ? AND ProcStatus = ?"), (n, ProcStat::TP.0))?;
        }
        let planned = a.apt_status == ApptStatus::Planned;
        let col = if planned { "PlannedAptNum" } else { "AptNum" };
        self.db.execute(&format!("UPDATE procedurelog SET {col} = 0 WHERE {col} = ?"), (n,))?;
        self.db.execute(&format!("UPDATE labcase SET {col} = 0 WHERE {col} = ?"), (n,))?;
        if planned {
            self.db.execute("UPDATE appointment SET NextAptNum = 0 WHERE NextAptNum = ?", (n,))?;
        }
        self.db.execute("DELETE FROM apptfield WHERE AptNum = ?", (n,))?;
        self.history_entry(a, HistAppointmentAction::Deleted)?;
        self.delete_callback_alerts(n)?;
        // Appointments.ClearFkey: the audit entries keep their text but no longer point at the row.
        self.db.execute("UPDATE securitylog SET FKey = 0 WHERE FKey = ? AND PermType IN (96,25,27,26,237,238)", (n,))?;
        self.db.execute("DELETE FROM appointment WHERE AptNum = ?", (n,))?;
        Ok(())
    }
}

impl Session {
    /// AppointmentL.DoPreventChangesToCompletedAppt: with ApptPreventChangesToCompleted on, a completed appointment with
    /// completed procedures attached can't be deleted (or have its status changed). The message, when it is refused.
    pub fn completed_appt_guard(&mut self, appt: &Appointment, attached: &[i64], action: &str) -> Result<Option<String>> {
        if self.db.pref("ApptPreventChangesToCompleted")?.as_deref() != Some("1") || appt.apt_status != ApptStatus::Complete || attached.is_empty() {
            return Ok(None);
        }
        let list: Vec<String> = attached.iter().map(|n| n.to_string()).collect();
        let done = self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({}) AND ProcStatus = ?", list.join(",")), (ProcStat::C.0,))?;
        if done.is_empty() {
            return Ok(None);
        }
        Ok(Some(format!(
            "Not allowed to {action} when there are completed procedures attached to this appointment.\r\n\r\nChange the status of the completed procedures to Treatment Planned if they were not completed, or delete the procedures before trying again."
        )))
    }

    /// Delete on a new appointment not yet saved: the note kept if asked, and the entries 24.3 writes for its
    /// pre-inserted appointment (the delete, then the cancelled create).
    pub fn delete_unsaved_appt(&mut self, edit: &ApptEdit, note: &str, proc_descript: &str, keep_note: bool) -> Result<()> {
        let a = &edit.appt;
        if keep_note && !note.is_empty() {
            let text = if proc_descript.is_empty() { format!("Deleted Appt. & saved note: {note}") } else { format!("Deleted Appt. & saved note: {proc_descript}: {note}") };
            let comm_type = self.comm_types(false)?.iter().find(|d| d.item_value == "APPT").map_or(0, |d| d.def_num);
            let mut log = Commlog { pat_num: a.pat_num, comm_date_time: chrono::Local::now().naive_local(), comm_type, note: text, user_num: self.user.user_num, ..Default::default() };
            self.db.insert(&mut log)?;
        }
        let user = self.user.clone();
        let text = format!("Delete for date/time: {}", a.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
        security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentDelete, a.pat_num, &text, 0, a.date_t_stamp)?;
        self.cancel_new_appt(edit, None)
    }
}

#[cfg(test)]
mod money_tests {
    use crate::format::round_money;
    #[test]
    fn rounds_as_decimal() {
        assert_eq!(round_money(2.675), 2.68, "2.675 is 2.675 as a decimal, half to even");
        assert_eq!(round_money(2.665), 2.66);
        assert_eq!(round_money(10.0 / 3.0), 3.33);
        assert_eq!(round_money(-1.005), -1.0);
        assert_eq!(round_money(123456.789), 123456.79);
    }
}
