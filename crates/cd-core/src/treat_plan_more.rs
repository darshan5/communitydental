//! The Treatment Plan module's Plan Appt (butPlannedAppt_Click with AppointmentL.CreatePlannedAppt), Discount
//! (ToolBarMainDiscount_Click with FormTreatmentPlanDiscount), Update Fees (ToolBarMainUpdate_Click) and the saved plan
//! edit window (FormTreatPlanEdit).
use crate::{fail, security_log, Error, Result, Session};
use cd_model::*;
use std::collections::HashMap;

/// Plan Appt's check, then the planned appointment, inserted at once; the Edit Appointment window opens on it as new
/// with the procedures selected (Cancel there deletes it).
impl Session {
    pub fn tp_plan_appt_start(&mut self, pat_num: i64, plan_status: Option<TreatPlanStatus>, proc_nums: &[i64]) -> Result<i64> {
        if plan_status != Some(TreatPlanStatus::Active) || proc_nums.is_empty() {
            return fail("Please select at least one procedure on an Active treatment plan.");
        }
        // ChartModules.GetPlannedApt: repairs the planned appointments' order, and the new one comes after them.
        let planned = self.db.rows(
            "SELECT appointment.AptNum,ItemOrderPlanned FROM appointment WHERE appointment.AptStatus = ? AND appointment.PatNum = ? ORDER BY ItemOrderPlanned",
            (ApptStatus::Planned.0, pat_num),
        )?;
        let mut item_order = 1i64;
        for r in &planned {
            let apt = r[0].as_i64();
            if r[1].as_i64() != item_order {
                self.db.execute("UPDATE appointment SET ItemOrderPlanned = ? WHERE AptNum = ?", (item_order, apt))?;
            }
            item_order += 1;
        }
        let list = proc_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let procs = self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({list})"), ())?;
        if procs.iter().any(|p| p.planned_apt_num > 0) {
            return fail("The selected procedure(s) are already attached to Planned Appointment(s). Procedure(s) must be detached from Planned Appointment(s) before a new Planned Appointment can be created");
        }
        self.create_planned_appt(pat_num, item_order, &procs)
    }

    /// AppointmentL.CreatePlannedAppt up to the Edit Appointment window: the checks, then the planned appointment
    /// inserted with its pattern and order (also the Chart's Planned Appts tab's New, with no procedures).
    pub fn create_planned_appt(&mut self, pat_num: i64, item_order: i64, procs: &[Procedure]) -> Result<i64> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("Error creating planned appointment.  No patient is currently selected.") };
        self.require(EnumPermType::AppointmentCreate)?;
        if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
            return fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        if matches!(pat.pat_status, PatientStatus::Archived | PatientStatus::Deceased) {
            let name = if pat.pat_status == PatientStatus::Archived { "archived" } else { "deceased" };
            return fail(format!("Appointments cannot be scheduled for {name} patients."));
        }
        let today = self.today();
        let mut a = Appointment {
            pat_num,
            prov_num: pat.pri_prov,
            clinic_num: pat.clinic_num,
            apt_status: ApptStatus::Planned,
            apt_date_time: today.and_hms_opt(0, 0, 0).unwrap(),
            ..Default::default()
        };
        a.pattern = self.pattern_for(a.prov_num, a.prov_hyg, procs)?;
        a.time_locked = self.db.pref("AppointmentTimeIsLocked")?.as_deref() == Some("1");
        a.item_order_planned = item_order as i32;
        // Appointments.Insert (InsertIncludeAptNum): every appointment gets a confirmation state and a provider.
        a.sec_user_num_entry = self.user.user_num;
        if a.confirmed == 0 {
            a.confirmed = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder LIMIT 1", (DefCat::ApptConfirmed.0,))?.first().map_or(0, |d| d.def_num);
        }
        if a.prov_num == 0 {
            a.prov_num = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |p| p.prov_num);
        }
        self.db.insert(&mut a)?;
        let saved = self.db.select_one::<Appointment>(a.apt_num)?.unwrap_or_else(|| a.clone());
        self.history_entry(&saved, HistAppointmentAction::Created)?;
        // Signalods.SetInvalidAppt, in InsertIncludeAptNum and again in Insert.
        self.set_invalid_appt(&saved, &saved)?;
        self.set_invalid_appt(&saved, &saved)?;
        Ok(a.apt_num)
    }

    /// CreatePlannedAppt after OK in Edit Appointment: a planned appointment of only hygiene procedures goes to the
    /// patient's secondary provider (comparing with the appointment as it was inserted, as 24.3 does), and the
    /// patient's planned appointment is no longer done.
    pub fn tp_plan_appt_after_ok(&mut self, apt_num: i64, pat_num: i64) -> Result<()> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(()) };
        // The appointment as inserted: ProvHyg is 0 and ProvNum is what the insert gave it.
        let Some(now) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        let first_prov = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |p| p.prov_num);
        let inserted_prov = if pat.pri_prov != 0 { pat.pri_prov } else { first_prov };
        let procs = self.db.select::<Procedure>("WHERE PlannedAptNum = ?", (apt_num,))?;
        let mut all_hyg = !procs.is_empty();
        for p in &procs {
            if !self.db.select_one::<ProcedureCode>(p.code_num)?.is_some_and(|c| c.is_hygiene) {
                all_hyg = false;
            }
        }
        if all_hyg && pat.sec_prov != 0 {
            // Appointments.Update(appointment, appointmentOld) with the copy CreatePlannedAppt inserted: only ProvNum can
            // differ from it, and it is written even when the window changed the provider.
            let stale = Appointment { prov_num: inserted_prov, prov_hyg: 0, op: 0, apt_date_time: self.today().and_hms_opt(0, 0, 0).unwrap(), ..now.clone() };
            let n = Appointment { prov_num: pat.sec_prov, ..stale.clone() };
            if n.prov_num != stale.prov_num {
                self.db.execute("UPDATE appointment SET ProvNum = ? WHERE AptNum = ?", (n.prov_num, apt_num))?;
                self.set_invalid_appt(&n, &stale)?;
                self.history_entry_for(apt_num, HistAppointmentAction::Changed)?;
                self.delete_callback_alerts(apt_num)?;
            }
        }
        if pat.planned_is_done {
            let mut n = pat.clone();
            n.planned_is_done = false;
            self.db.update(&n, &pat)?;
        }
        Ok(())
    }
}

/// What Discount's Save did.
#[derive(Debug, PartialEq)]
pub enum TpDiscountDone {
    /// A procedure already has a discount: ask, then call again with `overwrite`.
    AskOverwrite,
    /// Saved; the number of procedures skipped because they're linked to ortho cases.
    Saved { ortho_skipped: usize },
}

impl Session {
    /// ToolBarMainDiscount_Click before the window: the adjustment type and permission, the plan, the procedures.
    pub fn tp_discount_start(&mut self, plan_status: Option<TreatPlanStatus>, proc_nums: &[i64]) -> Result<Vec<Procedure>> {
        let def_num: i64 = self.db.pref("TreatPlanDiscountAdjustmentType")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        if !self.adj_type_allowed(def_num)? {
            let name = self.db.select_one::<Def>(def_num)?.map(|d| d.item_name).unwrap_or_default();
            return fail(format!("Not authorized.\r\nA user with the SecurityAdmin permission must grant you access for adjustment type:\r\n{name}"));
        }
        let today = self.today();
        self.require_dated(EnumPermType::AdjustmentCreate, today, 0, -1.0)?;
        if !matches!(plan_status, Some(TreatPlanStatus::Active | TreatPlanStatus::Inactive)) {
            return fail("You can only create discounts from a current TP, not a saved TP.");
        }
        let procs = if proc_nums.is_empty() {
            vec![]
        } else {
            let list = proc_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({list})"), ())?
        };
        if procs.is_empty() {
            return fail("There are no procedures selected in the treatment plan. Please add to, or select from, procedures attached to the treatment plan before applying a discount");
        }
        Ok(procs)
    }

    /// The default percent (TreatPlanDiscountPercent).
    pub fn tp_discount_default(&mut self) -> Result<String> {
        Ok(self.db.pref("TreatPlanDiscountPercent")?.unwrap_or_default())
    }

    /// FormTreatmentPlanDiscount's Save.
    pub fn tp_discount_save(&mut self, procs: &[Procedure], percent_text: &str, overwrite: bool) -> Result<TpDiscountDone> {
        let Some(percent) = parse_float(percent_text) else { return fail("Percent is invalid. Please enter a valid number to continue.") };
        if !overwrite && procs.iter().any(|p| p.discount != 0.0) {
            return Ok(TpDiscountDone::AskOverwrite);
        }
        let list = procs.iter().map(|p| p.proc_num.to_string()).collect::<Vec<_>>().join(",");
        let ortho: Vec<i64> = if list.is_empty() { vec![] } else { self.db.select::<OrthoProcLink>(&format!("WHERE ProcNum IN ({list})"), ())?.into_iter().map(|l| l.proc_num).collect() };
        let codes: HashMap<i64, String> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c.proc_code)).collect();
        let user = self.user.clone();
        let mut skipped = 0;
        for old in procs {
            let mut p = old.clone();
            if ortho.contains(&p.proc_num) {
                skipped += 1;
            } else if percent == 0.0 {
                p.discount = 0.0;
            } else {
                // ProcFee*(percent/100): the division is in single precision.
                p.discount = p.proc_fee * ((percent / 100f32) as f64);
            }
            if p.discount != old.discount {
                let text = format!(
                    "Discount created or changed from Treat Plan module for procedure: {}  Dated: {}  With a Fee of: {}.  Attributed a {} percent discount, changing the discount value from {} to {}",
                    codes.get(&p.code_num).cloned().unwrap_or_default(),
                    crate::format::short_date_raw(p.proc_date),
                    crate::format::currency(p.proc_fee),
                    float_text(percent),
                    crate::format::currency(old.discount),
                    crate::format::currency(p.discount)
                );
                security_log::write(&mut self.db, &user, EnumPermType::TreatPlanDiscountEdit, p.pat_num, &text, 0)?;
            }
            self.db.update(&p, old)?;
        }
        Ok(TpDiscountDone::Saved { ortho_skipped: skipped })
    }

    /// Update Fees (ToolBarMainUpdate_Click), after its question: every treatment-planned procedure of the patient
    /// (active or inactive plans), in treatment plan order, gets the current fee and estimates; the discount plan
    /// amounts are figured from the fees before the update, as 24.3 does.
    pub fn tp_update_fees(&mut self, pat_num: i64) -> Result<()> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let mut claim_procs = self.db.select::<ClaimProc>("WHERE (Status = ? OR Status = ?) AND PatNum = ?", (ClaimProcStatus::Estimate.0, ClaimProcStatus::CapEstimate.0, pat_num))?;
        let procs = self.tp_procs_sorted(pat_num)?;
        let data = self.ins_data(pat_num)?;
        let sub = self.dp_sub_for_pat(pat_num)?;
        let plan = self.dp_plan_for_pat(pat_num)?;
        let dps = self.dp_procs(&procs, sub.as_ref(), plan.as_ref(), None)?;
        for old in &procs {
            let mut p = old.clone();
            p.proc_fee = self.proc_fee(&data, &pat, &p)?;
            self.compute_estimates(&p, &mut claim_procs, false, &data, None, true)?;
            p.discount_plan_amt = dps.iter().find(|d| d.proc_num == p.proc_num).map_or(0.0, |d| d.amt);
            if old.proc_fee != p.proc_fee || old.tax_amt != p.tax_amt || old.discount_plan_amt != p.discount_plan_amt {
                self.db.update(&p, old)?;
            }
        }
        Ok(())
    }

    /// Procedures.SortListByTreatPlanPriority of the patient's TP and TPi procedures: priority (none last), tooth when
    /// sorting by tooth, date, number.
    pub(crate) fn tp_procs_sorted(&mut self, pat_num: i64) -> Result<Vec<Procedure>> {
        let mut procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus IN (?, ?) ORDER BY ProcNum", (pat_num, ProcStat::TP.0, ProcStat::TPi.0))?;
        let by_tooth = self.db.pref("TreatPlanSortByTooth")?.as_deref() == Some("1");
        let short: Vec<i64> = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::TxPriorities.0,))?.into_iter().map(|d| d.def_num).collect();
        let order = |p: &Procedure| short.iter().position(|d| *d == p.priority).map_or(-1, |i| i as i64);
        procs.sort_by_key(|p| (order(p) < 0, order(p), if by_tooth { crate::appt_edit::tooth_int(&p.tooth_num) } else { 0 }, p.proc_date, p.proc_num));
        Ok(procs)
    }
}

/// float.TryParse as typed (white space and thousands separators allowed).
fn parse_float(text: &str) -> Option<f32> {
    let t = text.trim().replace(',', "");
    if t.is_empty() {
        return None;
    }
    t.parse::<f32>().ok().filter(|x| x.is_finite())
}

/// float.ToString(): up to seven significant digits.
fn float_text(x: f32) -> String {
    let s = format!("{:.*e}", 6, x);
    let v: f64 = s.parse().unwrap_or(x as f64);
    let mut out = format!("{v}");
    if out.contains('.') {
        while out.ends_with('0') {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
    out
}

/// The saved plan edit window (FormTreatPlanEdit).
#[derive(Clone, Debug, Default)]
pub struct TpSavedEdit {
    pub plan: TreatPlan,
    pub presenter: Option<Userod>,
    pub presenter_old: Option<Userod>,
    pub user_entry: String,
    pub resp_party_text: String,
    /// TreatPlanEdit for the plan's date.
    pub can_edit: bool,
    /// Without TreatPlanEdit, TreatPlanSign lets the heading be changed.
    pub can_heading: bool,
    pub can_presenter: bool,
    pub show_resp_party: bool,
    /// The saved document's text, or None when the plan has none.
    pub document: Option<String>,
    pub document_viewable: bool,
    pub document_detached: bool,
    pub sig_cleared: bool,
    /// The first permission message shown as the window opens.
    pub open_message: Option<String>,
}

impl TpSavedEdit {
    pub fn signed(&self) -> bool {
        !self.plan.signature.is_empty()
    }
    /// Save is enabled.
    pub fn save_enabled(&self) -> bool {
        if self.signed() {
            return false;
        }
        if self.sig_cleared {
            return self.can_edit;
        }
        self.can_edit || self.can_heading
    }
    pub fn heading_read_only(&self) -> bool {
        self.signed() || !(self.can_edit || self.can_heading)
    }
    /// Date, note, responsible party and detach.
    pub fn fields_read_only(&self) -> bool {
        self.signed() || !self.can_edit
    }
    pub fn delete_enabled(&self) -> bool {
        self.can_edit
    }
    /// Clear Signature: shown for a signed plan.
    pub fn sig_clear_visible(&self) -> bool {
        !self.plan.signature.is_empty() || self.sig_cleared
    }
    pub fn sig_clear_enabled(&self) -> bool {
        self.signed() && self.can_edit
    }
    /// butSigClear_Click.
    pub fn clear_signature(&mut self) {
        self.plan.signature.clear();
        self.plan.signature_text.clear();
        self.plan.date_t_signed = cd_model::table::MIN_DATE.and_hms_opt(0, 0, 0).unwrap();
        self.plan.sig_is_topaz = false;
        self.plan.signature_practice.clear();
        self.plan.signature_practice_text.clear();
        self.plan.date_t_practice_signed = cd_model::table::MIN_DATE.and_hms_opt(0, 0, 0).unwrap();
        self.sig_cleared = true;
    }
    /// butDocumentDetach_Click.
    pub fn detach_document(&mut self) {
        self.plan.doc_num = 0;
        self.document = Some(String::new());
        self.document_viewable = false;
        self.document_detached = true;
    }
}

impl Session {
    /// FormTreatPlanEdit_Load.
    pub fn tp_saved_edit_open(&mut self, plan: TreatPlan) -> Result<TpSavedEdit> {
        let date = plan.date_tp;
        let mut e = TpSavedEdit { plan, ..Default::default() };
        match self.require_dated(EnumPermType::TreatPlanEdit, date, 0, -1.0) {
            Ok(()) => e.can_edit = true,
            Err(m) => {
                e.open_message = Some(m.0);
                match self.require_dated(EnumPermType::TreatPlanSign, date, 0, -1.0) {
                    Ok(()) => e.can_heading = true,
                    Err(m2) => e.open_message = Some(format!("{}\r\n\r\n{}", e.open_message.take().unwrap_or_default(), m2.0)),
                }
            }
        }
        e.can_presenter = self.has_permission(EnumPermType::TreatPlanPresenterEdit)?;
        if e.plan.user_num_presenter > 0 {
            e.presenter = self.db.select_one::<Userod>(e.plan.user_num_presenter)?;
            e.presenter_old = e.presenter.clone();
        }
        e.user_entry = self.db.select_one::<Userod>(e.plan.sec_user_num_entry)?.map(|u| u.user_name).unwrap_or_default();
        e.show_resp_party = self.db.pref("EasyHidePublicHealth")?.as_deref() != Some("1");
        if e.plan.respons_party != 0 {
            e.resp_party_text = self.db.select_one::<Patient>(e.plan.respons_party)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default();
        }
        if e.plan.doc_num > 0 {
            match self.db.select_one::<Document>(e.plan.doc_num)? {
                None => e.document = Some("(Missing Document)".into()),
                Some(d) => {
                    let exists = self.tp_signed_pdf(&e.plan).map(|x| x.is_some()).unwrap_or(false);
                    e.document = Some(if exists { d.description.clone() } else { format!("{} (Unreachable File)", d.description) });
                    e.document_viewable = exists;
                }
            }
        }
        Ok(e)
    }

    /// The presenter choices (FrmUserPick): users not hidden that aren't restricted to another clinic.
    pub fn tp_presenter_choices(&mut self) -> Result<Vec<Userod>> {
        let clinic = crate::clinics::current();
        Ok(self.db.select::<Userod>("WHERE IsHidden = 0 AND (ClinicIsRestricted = 0 OR ClinicNum = ?) ORDER BY UserName", (clinic,))?)
    }

    /// butSave_Click.
    pub fn tp_saved_edit_save(&mut self, e: &mut TpSavedEdit, heading: &str, date_text: &str, note: &str) -> Result<()> {
        if heading.trim().is_empty() {
            return fail("Header name cannot be empty.");
        }
        let date = if date_text.trim().is_empty() {
            None
        } else {
            Some(crate::format::parse_short_date(date_text).ok_or_else(|| Error("Please fix data entry errors first.".into()))?)
        };
        let Some(date) = date else { return fail("Please enter a date first.") };
        let Some(before) = self.db.select_one::<TreatPlan>(e.plan.treat_plan_num)? else { return fail("The treatment plan no longer exists.") };
        e.plan.date_tp = date;
        e.plan.heading = heading.to_string();
        e.plan.note = note.to_string();
        e.plan.user_num_presenter = e.presenter.as_ref().map_or(0, |u| u.user_num);
        // TreatPlans.Update: every column but SecUserNumEntry and SecDateEntry.
        let mut n = e.plan.clone();
        n.sec_user_num_entry = before.sec_user_num_entry;
        n.sec_date_entry = before.sec_date_entry;
        self.db.update(&n, &before)?;
        let user = self.user.clone();
        let pat = e.plan.pat_num;
        security_log::write(&mut self.db, &user, EnumPermType::TreatPlanEdit, pat, &format!("Edit TP: {}", crate::format::short_date_raw(date)), 0)?;
        if let Some(p) = &e.presenter {
            if e.presenter_old.as_ref().is_none_or(|o| o.user_num != p.user_num) {
                let from = e.presenter_old.as_ref().map_or("\"null\"".to_string(), |o| o.user_name.clone());
                security_log::write(&mut self.db, &user, EnumPermType::TreatPlanPresenterEdit, pat, &format!("TP Presenter Changed from {from} to {}.", p.user_name), 0)?;
            }
        }
        Ok(())
    }

    /// butDelete_Click: the saved lines, then the plan (TreatPlans.Delete), and the log entry.
    pub fn tp_saved_edit_delete(&mut self, e: &TpSavedEdit) -> Result<()> {
        let num = e.plan.treat_plan_num;
        self.db.execute("DELETE FROM proctp WHERE TreatPlanNum = ?", (num,))?;
        if !self.db.select::<ProcTP>("WHERE TreatPlanNum = ?", (num,))?.is_empty() {
            return fail("Cannot delete treatment plan because it has ProcTP's attached");
        }
        self.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (num,))?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::TreatPlanEdit, e.plan.pat_num, &format!("Delete TP: {}", crate::format::short_date_raw(e.plan.date_tp)), 0)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_parse_and_text() {
        assert_eq!(parse_float(" 12.5 "), Some(12.5));
        assert_eq!(parse_float("1,000"), Some(1000.0));
        assert_eq!(parse_float("abc"), None);
        assert_eq!(parse_float(""), None);
        assert_eq!(float_text(10.0), "10");
        assert_eq!(float_text(12.5), "12.5");
        assert_eq!(float_text(33.3), "33.3");
        // The single-precision division 24.3 does.
        assert_eq!(100.0 * ((33.3f32 / 100f32) as f64), 100.0 * (0.333f32 as f64));
    }
}
