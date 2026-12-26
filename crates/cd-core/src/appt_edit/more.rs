//! The Edit Appointment window's procedure tools (FormApptEdit in 24.3): the time pattern from the chosen procedures
//! (CalculatePatternFromProcs), the quick-add list (ApptEdit.QuickAddProcs), Add (butAdd_Click up to FormProcEdit),
//! Delete (butDeleteProc_Click), the appointment type's procedures (AptTypeHelper, ApptTypeMissingProcHelper), the
//! insurance plan picker (FormInsPlanSelectFam), the provider picker (FrmProviderPick) and the lab cases
//! (FormLabCaseSelect, FormLabCaseEdit).
use super::{ApptChanges, ApptEdit};
use crate::format::*;
use crate::ins_hist::hist_for_proc;
use crate::ins_hist::History;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDateTime, Timelike};

/// One row of FormInsPlanSelectFam (Subscriber, Ins Carrier, Date Effect., Date Term., Used By).
#[derive(Clone, Debug, Default)]
pub struct PlanPickRow {
    pub plan_num: i64,
    pub carrier: String,
    pub cells: Vec<String>,
}

/// What Delete asks first (butDeleteProc_Click): the question, and whether emptied planned appointments go too.
#[derive(Clone, Debug, PartialEq)]
pub struct DeleteProcsAsk {
    pub question: String,
    /// The planned-appointment question was asked (then AppointmentDelete is checked after it).
    pub planned_prompt: bool,
    pub can_delete_planned: bool,
}

/// FormLabCaseEdit: the boxes as text, as the window holds them.
#[derive(Clone, Debug, Default)]
pub struct LabCaseEdit {
    pub case: LabCase,
    pub is_new: bool,
    pub patient: String,
    pub labs: Vec<Laboratory>,
    /// The lab chosen (index into labs).
    pub lab: Option<usize>,
    pub turnarounds: Vec<LabTurnaround>,
    pub provs: Vec<Provider>,
    pub prov: Option<usize>,
    pub appointment: String,
    pub planned: String,
    pub created: String,
    pub sent: String,
    pub recd: String,
    pub checked: String,
    pub due: String,
    pub instructions: String,
    pub fee: String,
    pub invoice: String,
    /// A lab slip sheet exists (New Slip / Edit Slip).
    pub has_slip: bool,
}

/// Patients.GetProvNum: the primary provider, else the practice default.
fn pat_prov(s: &mut Session, p: &Patient) -> Result<i64> {
    if p.pri_prov != 0 {
        return Ok(p.pri_prov);
    }
    Ok(s.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0))
}

/// DateTime.ToString() in en-US, blank for no date.
fn dt_text(d: NaiveDateTime) -> String {
    if d.year() > 1880 {
        date_time(d)
    } else {
        String::new()
    }
}

impl Session {
    /// The procedures chosen in the grid, in the grid's order (gridProc.SelectedTags).
    fn appt_chosen(edit: &ApptEdit, c: &ApptChanges) -> Vec<Procedure> {
        edit.procs.iter().filter(|p| c.attached.contains(&p.proc_num)).cloned().collect()
    }

    /// CalculatePatternFromProcs: Appointments.CalculatePattern for the chosen procedures with the window's providers.
    /// None when the pattern stays as it is (time locked, or not allowed to resize an existing appointment).
    pub fn appt_edit_pattern(&mut self, edit: &ApptEdit, c: &ApptChanges, ignore_time_locked: bool) -> Result<Option<String>> {
        let procs = Self::appt_chosen(edit, c);
        let mut locked = c.time_locked;
        let mut ignore = ignore_time_locked;
        if !edit.is_new && !self.has_permission(EnumPermType::AppointmentResize)? {
            locked = true;
            ignore = false;
        }
        if !ignore && locked {
            return Ok(None);
        }
        let mut prov = pat_prov(self, &edit.patient)?;
        let mut hyg = prov;
        if c.prov_num != 0 {
            prov = c.prov_num;
            hyg = c.prov_num;
        }
        if c.prov_hyg != 0 {
            hyg = c.prov_hyg;
        }
        Ok(Some(self.pattern_for(prov, hyg, &procs)?))
    }

    /// FillProcedures after the procedures changed: the list read again (Procedures.GetProcsForApptEdit); the ones
    /// attached when the window opened stay as they were.
    pub fn appt_edit_refresh_procs(&mut self, edit: &mut ApptEdit) -> Result<()> {
        let (procs, grid, _) = self.appt_procs(&edit.appt)?;
        edit.procs = procs;
        edit.proc_grid = grid;
        Ok(())
    }

    /// Procedures.ConstructProcedureForAppt: a treatment-planned procedure for the appointment's providers and clinic,
    /// with its fee, and its treatment-planned note (Procedure.Note, kept as a procnote when inserted).
    pub(crate) fn construct_proc_for_appt(&mut self, code_num: i64, appt: &Appointment, pat: &Patient, data: &crate::estimates::InsData) -> Result<(Procedure, String)> {
        let code = self.db.select_one::<ProcedureCode>(code_num)?.unwrap_or_default();
        let today = self.today();
        // The Procedure constructor: one unit and the ICD version.
        let icd = self.db.pref("DxIcdVersion")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut p = Procedure { code_num, pat_num: appt.pat_num, unit_qty: 1, icd_version: icd, proc_date: today, date_tp: today, proc_status: ProcStat::TP, ..Default::default() };
        p.prov_num = appt.prov_num;
        if code.prov_num_default != 0 {
            p.prov_num = code.prov_num_default;
        } else if code.is_hygiene && appt.prov_hyg != 0 {
            p.prov_num = appt.prov_hyg;
        }
        p.clinic_num = appt.clinic_num;
        p.medical_code = code.medical_code.clone();
        p.proc_fee = self.proc_fee(data, pat, &p)?;
        // ProcCodeNotes.GetNote for treatment planned.
        let notes = self.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ?", (p.prov_num, p.code_num))?;
        let note = notes.iter().find(|n| n.proc_status == ProcStat::TP).map(|n| n.note.clone()).unwrap_or_else(|| code.default_tp_note.clone());
        p.date_entry_c = today;
        p.base_units = code.base_units;
        p.site_num = pat.site_num;
        p.rev_code = code.revenue_code_default.clone();
        if code.diagnostic_codes.is_empty() {
            p.diagnostic_code = self.db.pref("ICD9DefaultForNewProcs")?.unwrap_or_default();
        } else {
            let list: Vec<&str> = code.diagnostic_codes.split(',').collect();
            p.diagnostic_code = list[0].to_string();
            p.diagnostic_code2 = list.get(1).map_or(String::new(), |x| x.to_string());
            p.diagnostic_code3 = list.get(2).map_or(String::new(), |x| x.to_string());
            p.diagnostic_code4 = list.get(3).map_or(String::new(), |x| x.to_string());
        }
        // Clinics.GetPlaceService.
        p.place_service = match self.db.select_one::<Clinic>(p.clinic_num)? {
            Some(c) if p.clinic_num != 0 => c.default_place_service,
            _ => PlaceOfService(self.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.parse().ok()).unwrap_or(0)),
        };
        if self.user_is_cpoe()? {
            p.is_cpoe = true;
        }
        Ok((p, note))
    }

    /// Procedures.Insert: who entered it, no completion date unless complete, the discount plan amount, and the note.
    pub(crate) fn proc_insert_plain(&mut self, p: &mut Procedure, note: &str) -> Result<()> {
        p.sec_user_num_entry = self.user.user_num;
        p.date_complete = if p.proc_status == ProcStat::C { self.today() } else { cd_model::table::MIN_DATE };
        self.dp_before_insert(p)?;
        self.db.insert(p)?;
        self.dp_after_insert(p)?;
        if !note.is_empty() {
            let mut n = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: 0, note: note.to_string(), ..Default::default() };
            self.db.insert(&mut n)?;
        }
        Ok(())
    }

    /// Procedures.SetDateFirstVisit, situation 1: the first visit's date when the patient has none and nothing done.
    fn set_date_first_visit_1(&mut self, date: chrono::NaiveDate, pat_num: i64) -> Result<()> {
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        if pat.date_first_visit.year() > 1880 {
            return Ok(());
        }
        let done = self.db.rows(
            "SELECT COUNT(*) from procedurelog INNER JOIN procedurecode on procedurecode.CodeNum = procedurelog.CodeNum AND procedurecode.ProcCode NOT IN ('D9986','D9987') WHERE PatNum = ? AND ProcStatus = '2'",
            (pat_num,),
        )?;
        if done.first().map_or(0, |r| r[0].as_i64()) > 0 {
            return Ok(());
        }
        self.db.execute("UPDATE patient SET DateFirstVisit = ? WHERE PatNum = ?", (date.format("%Y-%m-%d").to_string(), pat_num))?;
        Ok(())
    }

    /// ProcedureCodes.ValidateProcedureCodeEntry with tooth numbers allowed (an ApptProcsQuickAdd definition's value).
    pub fn validate_quick_add_codes(&mut self, codes: &[&str]) -> Result<()> {
        let nomen = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        for item in codes {
            let parts: Vec<&str> = item.split('#').collect();
            if parts.len() > 2 {
                return fail("Definition contains multiple tooth numbers. Only 1 default tooth number per procedure code is allowed.");
            }
            if parts.len() == 2 && !crate::tooth_chart::is_valid_entry(parts[1], nomen) {
                return fail(format!("Definition contains invalid tooth number: {}", parts[1]));
            }
            let text = parts[0];
            let mut code = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (text.to_string(),))?.into_iter().next();
            if code.is_none() {
                code = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (text.trim().to_string(),))?.into_iter().next();
                if code.is_none() {
                    return fail(format!("Definition contains invalid procedure code: {text}"));
                }
            }
            if parts.len() == 2 && code.is_some_and(|c| c.treat_area != TreatmentArea::Tooth) {
                return fail("Definition contains treatment area mismatch. If adding a tooth number, the treatment area for the procedure code must be tooth.");
            }
        }
        Ok(())
    }

    /// listQuickAdd_MouseDown: the definition's codes charted treatment planned with the window's providers
    /// (ApptEdit.QuickAddProcs). Returns the procedures added, to be chosen in the grid.
    pub fn appt_quick_add(&mut self, edit: &ApptEdit, c: &ApptChanges, index: usize) -> Result<Vec<i64>> {
        if c.prov_num == 0 {
            return fail("Please select a provider.");
        }
        let Some(def) = edit.quick_add.get(index).cloned() else { return Ok(vec![]) };
        if edit.appt.apt_status == ApptStatus::Complete {
            // Added procedures would be set complete when the window closes.
            self.require_dated(EnumPermType::ProcComplCreate, edit.appt.apt_date_time.date(), 0, -1.0)?;
        }
        let items: Vec<&str> = def.item_value.split(',').collect();
        self.validate_quick_add_codes(&items)?;
        let appt = &edit.appt;
        let pat = edit.patient.clone();
        self.set_date_first_visit_1(appt.apt_date_time.date(), pat.pat_num)?;
        let data = self.ins_data(appt.pat_num)?;
        let nomen = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut cur = appt.clone();
        cur.prov_num = c.prov_num;
        cur.prov_hyg = c.prov_hyg;
        let mut added = vec![];
        for item in &items {
            let parts: Vec<&str> = item.split('#').collect();
            // ProcedureCodes.GetProcCodes: the codes as written.
            let Some(code) = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (parts[0].to_string(),))?.into_iter().next() else { continue };
            let (mut p, note) = self.construct_proc_for_appt(code.code_num, &cur, &pat, &data)?;
            if parts.len() == 2 {
                if !crate::tooth_chart::is_valid_entry(parts[1], nomen) {
                    continue;
                }
                p.tooth_num = crate::tooth_chart::parse_entry(parts[1], nomen);
            }
            self.proc_insert_plain(&mut p, &note)?;
            let saved = self.db.select_one::<Procedure>(p.proc_num)?.unwrap_or(p);
            let mut cps = vec![];
            self.compute_estimates(&saved, &mut cps, true, &data, None, true)?;
            added.push(saved.proc_num);
        }
        Ok(added)
    }

    /// Add (butAdd_Click) up to FormProcEdit: the code's procedure for the appointment, inserted as deleted (it becomes
    /// treatment planned when Edit Procedure saves it), with its estimates. Returns the procedure's number.
    pub fn appt_add_proc(&mut self, edit: &ApptEdit, c: &ApptChanges, code_num: i64) -> Result<i64> {
        if c.prov_num == 0 {
            return fail("Please select a provider.");
        }
        let data = self.ins_data(edit.appt.pat_num)?;
        let (mut p, note) = self.construct_proc_for_appt(code_num, &edit.appt, &edit.patient, &data)?;
        p.proc_status = ProcStat::D;
        self.proc_insert_plain(&mut p, &note)?;
        p.proc_status = ProcStat::TP;
        let pat_num = edit.patient.pat_num;
        // The loop list: the claim history of the patient's treatment-planned procedures (this one, still deleted in
        // the database, is not among them).
        let today = self.today();
        let tp_cps = self.db.select::<ClaimProc>("WHERE PatNum = ? AND Status IN (?, ?)", (pat_num, ClaimProcStatus::Estimate.0, ClaimProcStatus::CapEstimate.0))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus = ? ORDER BY ProcDate", (pat_num, ProcStat::TP.0))?;
        let mut looped = vec![];
        for x in &procs {
            if x.proc_num == p.proc_num {
                break;
            }
            looped.extend(hist_for_proc(&tp_cps, x, x.code_num, &data, today));
        }
        let hist = self.hist_list(&data, pat_num, today, -1)?;
        let mut cps = vec![];
        self.compute_estimates(&p, &mut cps, true, &data, Some(History { hist: &hist, looped: &looped }), true)?;
        Ok(p.proc_num)
    }

    /// Delete (butDeleteProc_Click) up to its question: the refusals, then the question to ask.
    pub fn appt_delete_procs_ask(&mut self, edit: &ApptEdit, c: &ApptChanges) -> Result<DeleteProcsAsk> {
        let chosen = Self::appt_chosen(edit, c);
        if chosen.is_empty() {
            return fail("Please select one or more procedures first.");
        }
        let require_proc = self.pref_is("ApptsRequireProc", "1")?;
        let apt_num = edit.appt.apt_num;
        if require_proc {
            let mut nums: Vec<i64> = vec![];
            for p in chosen.iter().filter(|p| p.apt_num != 0) {
                if !nums.contains(&p.apt_num) {
                    nums.push(p.apt_num);
                }
            }
            if nums.iter().any(|n| *n != apt_num) && !self.appts_going_to_be_empty(&chosen, &nums, false)?.is_empty() {
                return fail("One or more selected procedures are attached to another appointment.");
            }
        }
        if c.appt_type != 0 {
            let t = self.db.select_one::<AppointmentType>(c.appt_type)?.unwrap_or_default();
            if t.required_proc_codes_needed != EnumRequiredProcCodesNeeded::None {
                let others: Vec<Procedure> = chosen.iter().filter(|p| p.apt_num != apt_num && p.apt_num != 0).cloned().collect();
                let msg = self.check_required_proc_for_appt_type(&others)?;
                if !msg.is_empty() {
                    return fail(msg);
                }
            }
        }
        let empty = self.appts_going_to_be_empty(&chosen, &[], true)?;
        let mut ask = DeleteProcsAsk { question: "Permanently delete all selected procedure(s)?".into(), planned_prompt: false, can_delete_planned: false };
        if require_proc && !empty.is_empty() {
            if empty.iter().any(|a| a.apt_status == ApptStatus::Planned && a.apt_num != apt_num) {
                ask.planned_prompt = true;
                ask.question = "Deleting selected procedures will leave empty planned appointment(s), resulting in deletion.\r\nContinue?".into();
            } else {
                self.require(EnumPermType::AppointmentDelete)?;
            }
            ask.can_delete_planned = true;
        }
        Ok(ask)
    }

    /// Appointments.GetApptsGoingToBeEmpty: the appointments all of whose procedures are among these.
    fn appts_going_to_be_empty(&mut self, procs: &[Procedure], apt_nums: &[i64], for_planned: bool) -> Result<Vec<Appointment>> {
        let mut nums: Vec<i64> = apt_nums.to_vec();
        if nums.is_empty() {
            for n in procs.iter().map(|p| p.planned_apt_num).filter(|n| *n > 0) {
                if !nums.contains(&n) {
                    nums.push(n);
                }
            }
            let mut apt: Vec<i64> = vec![];
            for n in procs.iter().map(|p| p.apt_num).filter(|n| *n > 0) {
                if !apt.contains(&n) {
                    apt.push(n);
                }
            }
            nums.extend(apt);
        }
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let all = self.db.select::<Procedure>(&format!("WHERE AptNum IN ({list}) OR PlannedAptNum IN ({list})"), ())?;
        // Procedures.GetProcsOneApt.
        let one = |n: i64, l: &[Procedure]| l.iter().filter(|p| (for_planned && p.planned_apt_num == n) || p.apt_num == n).count();
        let mut out = vec![];
        for n in nums {
            let mine = one(n, procs);
            if mine >= one(n, &all) && mine != 0 {
                if let Some(a) = self.db.select_one::<Appointment>(n)? {
                    out.push(a);
                }
            }
        }
        Ok(out)
    }

    /// Appointments.DeleteEmptyAppts: each appointment deleted with the entry saying why.
    fn delete_empty_appts(&mut self, nums: &[i64], pat_num: i64) -> Result<()> {
        if nums.is_empty() {
            return Ok(());
        }
        let mut distinct: Vec<i64> = vec![];
        for n in nums {
            if !distinct.contains(n) {
                distinct.push(*n);
            }
        }
        let user = self.user.clone();
        let mut found = vec![];
        for n in &distinct {
            let Some(a) = self.db.select_one::<Appointment>(*n)? else { continue };
            let mut msg = format!("All procedures ({}) were moved off of", a.proc_descript);
            if a.apt_status == ApptStatus::Planned {
                msg += " a planned appointment";
            } else {
                msg += &format!(" the appointment on {}", short_date_raw(a.apt_date_time.date()));
            }
            msg += ", resulting in its deletion.";
            security_log::write(&mut self.db, &user, EnumPermType::AppointmentEdit, pat_num, &msg, *n)?;
            found.push(a);
        }
        for a in found {
            self.remove_appt(&a)?;
        }
        Ok(())
    }

    /// Delete after its question (and, for the planned-appointment question, AppointmentDelete): each chosen
    /// procedure from the bottom of the grid up, skipping those the user may not delete, those in an ortho case and
    /// the last ones of a preauthorization. Returns the messages to show after, in order.
    pub fn appt_delete_procs(&mut self, edit: &ApptEdit, c: &ApptChanges, ask: &DeleteProcsAsk) -> Result<Vec<String>> {
        if ask.planned_prompt {
            self.require(EnumPermType::AppointmentDelete)?;
        }
        let mut chosen = Self::appt_chosen(edit, c);
        let apt_num = edit.appt.apt_num;
        let pat_num = edit.appt.pat_num;
        let require_proc = self.pref_is("ApptsRequireProc", "1")?;
        let (mut skipped, mut skipped_security, mut skipped_ortho, mut skipped_preauth) = (0, 0, 0, 0);
        let grid_nums: Vec<String> = edit.procs.iter().map(|p| p.proc_num.to_string()).collect();
        let ortho: Vec<i64> = if grid_nums.is_empty() {
            vec![]
        } else {
            self.db.select::<OrthoProcLink>(&format!("WHERE ProcNum IN ({})", grid_nums.join(",")), ())?.into_iter().map(|l| l.proc_num).collect()
        };
        let mut selected: Vec<i64> = chosen.iter().map(|p| p.proc_num).collect();
        let sel_list = selected.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let preauths = self.db.select::<ClaimProc>(&format!("WHERE ProcNum IN ({sel_list}) AND Status = ? AND ClaimNum != 0"), (ClaimProcStatus::Preauth.0,))?;
        for cp in &preauths {
            let on_claim: Vec<i64> = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (cp.claim_num,))?.into_iter().map(|x| x.proc_num).collect();
            // Not allowed to delete every procedure of a preauthorization.
            if on_claim.iter().all(|n| selected.contains(n)) {
                selected.retain(|n| !on_claim.contains(n));
            }
        }
        let mut planned_nums: Vec<i64> = vec![];
        for n in chosen.iter().map(|p| p.planned_apt_num).filter(|n| *n != 0) {
            if !planned_nums.contains(&n) {
                planned_nums.push(n);
            }
        }
        let mut deleted = false;
        let order: Vec<Procedure> = chosen.iter().rev().cloned().collect();
        let user = self.user.clone();
        for p in order {
            if !self.proc_compl_delete_authorized(&p)? {
                chosen.retain(|x| x.proc_num != p.proc_num);
                skipped += 1;
                skipped_security += 1;
                continue;
            }
            if !matches!(p.proc_status, ProcStat::C | ProcStat::EO | ProcStat::EC) {
                let date = if matches!(p.proc_status, ProcStat::EO | ProcStat::EC | ProcStat::TP | ProcStat::TPi) { p.date_entry_c } else { p.proc_date };
                if self.require_dated(EnumPermType::ProcDelete, date, 0, -1.0).is_err() {
                    chosen.retain(|x| x.proc_num != p.proc_num);
                    skipped_security += 1;
                    continue;
                }
            }
            if ortho.contains(&p.proc_num) {
                chosen.retain(|x| x.proc_num != p.proc_num);
                skipped_ortho += 1;
                continue;
            }
            if !selected.contains(&p.proc_num) {
                chosen.retain(|x| x.proc_num != p.proc_num);
                skipped_preauth += 1;
                continue;
            }
            // Planned appointments that will be empty.
            if skipped > 0 || skipped_security > 0 || skipped_ortho > 0 || skipped_preauth > 0 {
                planned_nums = vec![];
                for n in chosen.iter().map(|p| p.planned_apt_num).filter(|n| *n != 0) {
                    if !planned_nums.contains(&n) {
                        planned_nums.push(n);
                    }
                }
                let empty = self.appts_going_to_be_empty(&chosen, &planned_nums, false)?;
                planned_nums.retain(|n| *n != apt_num);
                if require_proc && !empty.is_empty() {
                    let nums = planned_nums.clone();
                    self.delete_empty_appts(&nums, pat_num)?;
                }
            } else if ask.can_delete_planned {
                planned_nums.retain(|n| *n != apt_num);
                let nums = planned_nums.clone();
                self.delete_empty_appts(&nums, pat_num)?;
            }
            self.proc_delete(p.proc_num)?;
            deleted = true;
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default();
            if matches!(p.proc_status, ProcStat::C | ProcStat::EO | ProcStat::EC) {
                let perm = if p.proc_status == ProcStat::C { EnumPermType::ProcCompleteStatusEdit } else { EnumPermType::ProcExistingEdit };
                security_log::write(&mut self.db, &user, perm, pat_num, &format!("{code} ({}), {}, Deleted", p.proc_status.name(), currency(p.proc_fee)), 0)?;
            } else {
                security_log::write(&mut self.db, &user, EnumPermType::ProcDelete, pat_num, &format!("{code} ({}), {}", p.proc_status.name(), currency(p.proc_fee)), 0)?;
            }
        }
        let _ = deleted;
        let mut msgs = vec![];
        if skipped > 0 {
            msgs.push(format!("Procedures skipped due to lack of permission to edit completed procedures: {skipped}"));
        }
        if skipped_security > 0 {
            msgs.push(format!("Procedures skipped due to lack of permission to delete procedures: {skipped_security}"));
        }
        if skipped_ortho > 0 {
            msgs.push(format!("Procedures skipped because they are linked to one or more ortho cases: {skipped_ortho}\rDetach the procedure(s) or delete the ortho case(s) first."));
        }
        if skipped_preauth > 0 {
            msgs.push(format!("Procedures skipped because you are not allowed to delete the last procedure attached to a preauthorization: {skipped_preauth}\rDetach the procedure(s) or delete the preauthorization first."));
        }
        Ok(msgs)
    }

    /// Procedures.IsProcComplDeleteAuthorized (silent): ProcCompleteStatusEdit for completed procedures, ProcExistingEdit
    /// for existing ones, on 24.3's date (GetDateForPermCheck).
    fn proc_compl_delete_authorized(&mut self, p: &Procedure) -> Result<bool> {
        Ok(match p.proc_status {
            ProcStat::C => self.require_dated(EnumPermType::ProcCompleteStatusEdit, p.proc_date, 0, -1.0).is_ok(),
            ProcStat::EO | ProcStat::EC => self.require_for_date(EnumPermType::ProcExistingEdit, p.date_entry_c).is_ok(),
            _ => true,
        })
    }

    /// AptTypeHelper's question: with AppointmentTypeShowWarning on, choosing a type with procedures asks first when
    /// chosen procedures would be left off. Some(question) to ask, None to go straight on.
    pub fn appt_type_warning(&mut self, edit: &ApptEdit, c: &ApptChanges, type_num: i64) -> Result<Option<String>> {
        if type_num == 0 || matches!(edit.appt.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            return Ok(None);
        }
        let t = self.db.select_one::<AppointmentType>(type_num)?.unwrap_or_default();
        let codes = self.codes_from_list(&t.code_str)?;
        if codes.is_empty() {
            return Ok(None);
        }
        let detach = Self::appt_chosen(edit, c).iter().any(|p| !codes.iter().any(|x| x.code_num == p.code_num));
        if detach && self.pref_is("AppointmentTypeShowWarning", "1")? {
            return Ok(Some("Selecting this appointment type will dissociate the current procedures from this appointment and attach the procedures defined for this appointment type.  Do you want to continue?".into()));
        }
        Ok(None)
    }

    /// ProcedureCodes.GetFromCommaDelimitedList: each code as written (an unknown code is an empty one).
    fn codes_from_list(&mut self, code_str: &str) -> Result<Vec<ProcedureCode>> {
        let mut out = vec![];
        if code_str.is_empty() {
            return Ok(out);
        }
        for code in code_str.split(',') {
            out.push(self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code.to_string(),))?.into_iter().next().unwrap_or_default());
        }
        Ok(out)
    }

    /// AptTypeHelper after its question: the type's missing procedures charted (Appointments.ApptTypeMissingProcHelper),
    /// the grid read again and its choice set to the type's procedures, the type's colour, and its pattern (locking
    /// the time) or the pattern from its procedures.
    pub fn appt_type_apply(&mut self, edit: &mut ApptEdit, c: &mut ApptChanges, type_num: i64) -> Result<()> {
        if type_num == 0 || matches!(edit.appt.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            return Ok(());
        }
        let t = self.db.select_one::<AppointmentType>(type_num)?.unwrap_or_default();
        let codes = self.codes_from_list(&t.code_str)?;
        let planned = edit.appt.apt_status == ApptStatus::Planned;
        let apt_num = edit.appt.apt_num;
        if !codes.is_empty() {
            let before = Self::appt_chosen(edit, c);
            // ApptTypeMissingProcHelper.
            let data = self.ins_data(edit.appt.pat_num)?;
            let pat = edit.patient.clone();
            let mut taken: Vec<i64> = vec![];
            for code in &codes {
                let found = edit.procs.iter().find(|p| {
                    p.code_num == code.code_num
                        && !taken.contains(&p.proc_num)
                        && !(p.planned_apt_num != 0 && p.planned_apt_num != apt_num)
                        && ((planned && p.apt_num == 0 && (p.planned_apt_num == 0 || p.planned_apt_num == apt_num)) || (!planned && (p.apt_num == 0 || p.apt_num == apt_num)))
                });
                if let Some(p) = found {
                    taken.push(p.proc_num);
                    continue;
                }
                let (mut p, note) = self.construct_proc_for_appt(code.code_num, &edit.appt, &pat, &data)?;
                self.proc_insert_plain(&mut p, &note)?;
                let saved = self.db.select_one::<Procedure>(p.proc_num)?.unwrap_or(p);
                let mut cps = vec![];
                self.compute_estimates(&saved, &mut cps, true, &data, None, true)?;
                taken.push(saved.proc_num);
            }
            if !planned {
                self.set_date_first_visit_1(edit.appt.apt_date_time.date(), pat.pat_num)?;
            }
            if !t.pattern.is_empty() {
                edit.appt.pattern = t.pattern.clone();
            }
            self.appt_edit_refresh_procs(edit)?;
            // The grid's choice: the type's procedures, keeping those already chosen.
            let mut chosen: Vec<i64> = vec![];
            for code in &codes {
                let prev: Vec<i64> = before.iter().filter(|x| x.code_num == code.code_num).map(|x| x.proc_num).collect();
                if !prev.is_empty() {
                    // Already chosen ones with this code stay chosen.
                    for n in prev.into_iter().filter(|n| edit.procs.iter().any(|p| p.proc_num == *n)) {
                        if !chosen.contains(&n) {
                            chosen.push(n);
                        }
                    }
                    continue;
                }
                if let Some(p) = edit.procs.iter().find(|p| {
                    !(p.planned_apt_num != 0 && p.planned_apt_num != apt_num)
                        && p.code_num == code.code_num
                        && ((planned && p.apt_num == 0 && (p.planned_apt_num == 0 || p.planned_apt_num == apt_num)) || (!planned && (p.apt_num == 0 || p.apt_num == apt_num)))
                        && !chosen.contains(&p.proc_num)
                }) {
                    chosen.push(p.proc_num);
                }
            }
            c.attached = edit.procs.iter().filter(|p| chosen.contains(&p.proc_num)).map(|p| p.proc_num).collect();
        }
        c.color_override = t.appointment_type_color;
        if !t.pattern.is_empty() {
            c.pattern = t.pattern.clone();
            c.time_locked = true;
        } else if !codes.is_empty() {
            if let Some(p) = self.appt_edit_pattern(edit, c, true)? {
                c.pattern = p;
            }
        }
        Ok(())
    }

    /// DisableDetachingOfCompletedProcFromCompletedAppt: a completed procedure on a completed appointment can't be
    /// chosen or unchosen while ApptPreventChangesToCompleted keeps the appointment's completed procedures on it. The
    /// message (24.3 shows it as a tooltip), or None when the row may change.
    pub fn appt_proc_locked(&mut self, edit: &ApptEdit, proc_num: i64) -> Result<Option<String>> {
        let Some(p) = edit.procs.iter().find(|p| p.proc_num == proc_num) else { return Ok(None) };
        if p.proc_status != ProcStat::C || edit.appt.apt_status != ApptStatus::Complete {
            return Ok(None);
        }
        let on_appt: Vec<i64> = edit.procs.iter().filter(|x| x.apt_num == edit.appt.apt_num).map(|x| x.proc_num).collect();
        self.completed_appt_guard(&edit.appt, &on_appt, "detach completed procedures")
    }

    /// butAttachAll_Click: every row chosen except the locked ones (which stay as they were).
    pub fn appt_attach_all(&mut self, edit: &ApptEdit, c: &mut ApptChanges) -> Result<()> {
        for p in &edit.procs {
            if c.attached.contains(&p.proc_num) || self.appt_proc_locked(edit, p.proc_num)?.is_some() {
                continue;
            }
            c.attached.push(p.proc_num);
        }
        Ok(())
    }

    /// FormInsPlanSelectFam for the appointment's InsPlan boxes: the family's subscriptions the patient uses (all of
    /// them with Show Plans Not In Use).
    pub fn appt_plan_pick_rows(&mut self, pat_num: i64, show_all: bool) -> Result<Vec<PlanPickRow>> {
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let fam = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY PatNum", (pat.guarantor,))?;
        let pps = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,))?;
        // InsSubs.RefreshForFam.
        let subs = self.ins_data(pat_num)?.subs;
        let mut out = vec![];
        for sub in subs {
            if !show_all && !pps.iter().any(|pp| pp.ins_sub_num == sub.ins_sub_num) {
                continue;
            }
            let who = fam.iter().find(|p| p.pat_num == sub.subscriber).map(|p| name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).unwrap_or_default();
            let plan = self.db.select_one::<InsPlan>(sub.plan_num)?.unwrap_or_default();
            let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
            let used = self.db.rows("SELECT COUNT(*) FROM patplan WHERE InsSubNum = ?", (sub.ins_sub_num,))?.first().map_or(0, |r| r[0].as_i64());
            let d = |x: chrono::NaiveDate| if x.year() < 1880 { String::new() } else { short_date(x) };
            out.push(PlanPickRow { plan_num: sub.plan_num, carrier: carrier.clone(), cells: vec![who, carrier, d(sub.date_effective), d(sub.date_term), used.to_string()] });
        }
        Ok(out)
    }

    /// GetLabCaseDescript for the window, from the appointment's lab cases (LabCases.GetForApt).
    pub fn appt_lab_text(&mut self, appt: &Appointment) -> Result<String> {
        self.lab_descript(appt)
    }

    /// FormLabCaseSelect's list: the patient's lab cases not yet attached (selecting), or the appointment's.
    pub fn lab_case_select_rows(&mut self, appt: &Appointment, unattached: bool) -> Result<Vec<(LabCase, Vec<String>)>> {
        let planned = appt.apt_status == ApptStatus::Planned;
        let cases = if unattached {
            let sql = if planned { "WHERE PatNum = ? AND PlannedAptNum=0 AND AptNum=0" } else { "WHERE PatNum = ? AND AptNum=0" };
            self.db.select::<LabCase>(sql, (appt.pat_num,))?
        } else if planned {
            self.db.select::<LabCase>("WHERE PlannedAptNum = ?", (appt.apt_num,))?
        } else {
            self.db.select::<LabCase>("WHERE AptNum = ?", (appt.apt_num,))?
        };
        let mut out = vec![];
        for lc in cases {
            let d = lc.date_time_created;
            let created = format!("{} {} {}", d.format("%a"), short_date_raw(d.date()), short_time(d));
            let (lab, phone) = match self.db.select_one::<Laboratory>(lc.laboratory_num)? {
                Some(l) => (l.description, l.phone),
                None => ("Lab Not Found".into(), String::new()),
            };
            let instr = lc.instructions.clone();
            out.push((lc, vec![created, lab, phone, instr]));
        }
        Ok(out)
    }

    /// LabCases.AttachToAppt / AttachToPlannedAppt.
    pub fn lab_cases_attach(&mut self, nums: &[i64], appt: &Appointment) -> Result<()> {
        if nums.is_empty() {
            return Ok(());
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let column = if appt.apt_status == ApptStatus::Planned { "PlannedAptNum" } else { "AptNum" };
        self.db.execute(&format!("UPDATE labcase SET {column}={} WHERE LabCaseNum IN ({list})", appt.apt_num), ())?;
        Ok(())
    }

    /// FormLabCaseSelect's Add while selecting: a new lab case for the patient, inserted before its edit window opens.
    pub fn lab_case_new(&mut self, pat_num: i64) -> Result<LabCaseEdit> {
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let now = self.db.now()?;
        let mut lc = LabCase { pat_num, prov_num: pat_prov(self, &pat)?, date_time_created: now.with_nanosecond(0).unwrap_or(now), ..Default::default() };
        self.db.insert(&mut lc)?;
        let mut e = self.lab_case_edit(lc.lab_case_num)?;
        e.is_new = true;
        Ok(e)
    }

    /// FormLabCaseEdit's Load.
    pub fn lab_case_edit(&mut self, num: i64) -> Result<LabCaseEdit> {
        let Some(lc) = self.db.select_one::<LabCase>(num)? else { return fail("Lab case no longer exists.") };
        let patient = self.db.select_one::<Patient>(lc.pat_num)?.map(|p| patient_fl(&p)).unwrap_or_default();
        let labs: Vec<Laboratory> = self.db.select::<Laboratory>("ORDER BY Description", ())?.into_iter().filter(|l| l.laboratory_num == lc.laboratory_num || !l.is_hidden).collect();
        let lab = labs.iter().position(|l| l.laboratory_num == lc.laboratory_num);
        let provs: Vec<Provider> = self.db.select::<Provider>("ORDER BY ItemOrder", ())?.into_iter().filter(|p| p.prov_num == lc.prov_num || !p.is_hidden).collect();
        let prov = provs.iter().position(|p| p.prov_num == lc.prov_num);
        let mut appointment = String::new();
        if let Some(a) = self.db.select_one::<Appointment>(lc.apt_num)? {
            appointment = if a.apt_status == ApptStatus::UnschedList { "Unscheduled".into() } else { format!("{} {}", short_date_raw(a.apt_date_time.date()), short_time(a.apt_date_time)) };
            appointment += &format!(", {}", a.proc_descript);
        }
        let mut planned = String::new();
        if let Some(a) = self.db.select_one::<Appointment>(lc.planned_apt_num)? {
            planned = if a.proc_descript.is_empty() { "Attached".into() } else { a.proc_descript.clone() };
        }
        let turnarounds = match lab {
            Some(i) => self.db.select::<LabTurnaround>("WHERE LaboratoryNum = ? ORDER BY LabTurnaroundNum", (labs[i].laboratory_num,))?,
            None => vec![],
        };
        let has_slip = !self
            .db
            .rows(
                "SELECT sheet.SheetNum FROM sheet INNER JOIN sheetfield ON sheet.SheetNum = sheetfield.SheetNum WHERE sheet.PatNum = ? AND sheet.SheetType = ? AND sheet.IsDeleted = 0 AND sheetfield.FieldType = ? AND sheetfield.FieldName = 'LabCaseNum' AND sheetfield.FieldValue = ?",
                (lc.pat_num, SheetTypeEnum::LabSlip.0, SheetFieldType::Parameter.0, lc.lab_case_num.to_string()),
            )?
            .is_empty();
        let due = if lc.date_time_due.year() > 1880 { format!("{} {}", short_date_raw(lc.date_time_due.date()), short_time(lc.date_time_due)) } else { String::new() };
        Ok(LabCaseEdit {
            is_new: false,
            patient,
            lab,
            turnarounds,
            prov,
            appointment,
            planned,
            created: dt_text(lc.date_time_created),
            sent: dt_text(lc.date_time_sent),
            recd: dt_text(lc.date_time_recd),
            checked: dt_text(lc.date_time_checked),
            due,
            instructions: lc.instructions.clone(),
            fee: crate::setup_fees::fmt_n(lc.lab_fee),
            invoice: lc.invoice_num.clone(),
            has_slip,
            labs,
            provs,
            case: lc,
        })
    }

    /// listLab_SelectedIndexChanged: the chosen lab's turnarounds.
    pub fn lab_case_pick_lab(&mut self, e: &mut LabCaseEdit, i: usize) -> Result<()> {
        e.lab = Some(i);
        e.turnarounds = self.db.select::<LabTurnaround>("WHERE LaboratoryNum = ? ORDER BY LabTurnaroundNum", (e.labs[i].laboratory_num,))?;
        Ok(())
    }

    /// listTurnaround_Click: the due date that many working days from today (LabTurnarounds.ComputeDueDate), at 5 PM.
    pub fn lab_case_turnaround(&mut self, e: &mut LabCaseEdit, i: usize) -> Result<()> {
        let days = e.turnarounds.get(i).map_or(0, |t| t.days_actual);
        let mut date = self.db.now()?.date();
        let mut counter = 0;
        while counter < days {
            date = date.succ_opt().unwrap_or(date);
            if matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun) {
                continue;
            }
            // Schedules.DateIsHoliday.
            let holiday = self.db.rows(
                "SELECT COUNT(*) FROM schedule WHERE (ClinicNum=0 OR ClinicNum=?) AND Status=? AND SchedType=? AND SchedDate=?",
                (crate::clinics::current(), SchedStatus::Holiday.0, ScheduleType::Practice.0, date.format("%Y-%m-%d").to_string()),
            )?;
            if holiday.first().map_or(0, |r| r[0].as_i64()) != 0 {
                continue;
            }
            counter += 1;
        }
        let due = date.and_hms_opt(17, 0, 0).unwrap_or_default();
        e.due = format!("{} {}", short_date_raw(due.date()), short_time(due));
        Ok(())
    }

    /// The "Now" buttons: the server's time as DateTime.ToString().
    pub fn lab_case_now(&mut self) -> Result<String> {
        Ok(date_time(self.db.now()?))
    }

    /// FormLabCaseEdit.SaveToDb: its checks, then LabCases.Update.
    pub fn lab_case_save(&mut self, e: &mut LabCaseEdit) -> Result<()> {
        let Some(lab) = e.lab else { return fail("Please select a lab first.") };
        let Some(prov) = e.prov else { return fail("Please select a provider first.") };
        let parse = |t: &str, what: &str| -> Result<NaiveDateTime> {
            if t.trim().is_empty() {
                return Ok(cd_model::table::MIN_DATETIME);
            }
            parse_date_time(t).ok_or_else(|| crate::Error(format!("{what} is invalid.")))
        };
        let created = parse(&e.created, "Date Time Created")?;
        let sent = parse(&e.sent, "Date Time Sent")?;
        let recd = parse(&e.recd, "Date Time Received")?;
        let checked = parse(&e.checked, "Date Time Checked")?;
        let due = parse(&e.due, "Date Time Due")?;
        let fee = if e.fee.trim().is_empty() { 0.0 } else { e.fee.trim().replace(',', "").parse::<f64>().map_err(|_| crate::Error("Lab fee amount is invalid.".into()))? };
        let old = self.db.select_one::<LabCase>(e.case.lab_case_num)?.unwrap_or_default();
        let mut n = e.case.clone();
        n.laboratory_num = e.labs[lab].laboratory_num;
        n.prov_num = e.provs[prov].prov_num;
        n.date_time_created = created;
        n.date_time_sent = sent;
        n.date_time_recd = recd;
        n.date_time_checked = checked;
        n.date_time_due = due;
        n.instructions = e.instructions.clone();
        n.lab_fee = fee;
        n.invoice_num = e.invoice.clone();
        self.db.update(&n, &old)?;
        e.case = n;
        Ok(())
    }

    /// FormLabCaseEdit's Delete (after "Delete Lab Case?"): LabCases.Delete, refused while a lab slip is attached.
    pub fn lab_case_delete(&mut self, num: i64) -> Result<()> {
        let slips = self.db.rows(
            "SELECT count(*) FROM sheet,sheetfield WHERE sheet.SheetNum=sheetfield.SheetNum AND sheet.PatNum= (SELECT PatNum FROM labcase WHERE labcase.LabCaseNum=?) AND sheet.SheetType=? AND sheet.IsDeleted=0 AND sheetfield.FieldType=? AND sheetfield.FieldName='LabCaseNum' AND sheetfield.FieldValue=?",
            (num, SheetTypeEnum::LabSlip.0, SheetFieldType::Parameter.0, num.to_string()),
        )?;
        if slips.first().map_or(0, |r| r[0].as_i64()) != 0 {
            return fail("Cannot delete LabCase because lab slip is still attached.");
        }
        self.db.execute("DELETE FROM labcase WHERE LabCaseNum = ?", (num,))?;
        Ok(())
    }

    /// FormLabCaseEdit closing other than by Save: a new lab case without a slip is deleted.
    pub fn lab_case_cancel(&mut self, e: &LabCaseEdit) -> Result<()> {
        if e.is_new && !e.has_slip {
            self.lab_case_delete(e.case.lab_case_num)?;
        }
        Ok(())
    }
}
