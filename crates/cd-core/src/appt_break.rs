//! Breaking an appointment with a Missed or Cancelled procedure charted (FormApptBreak, AppointmentL.BreakApptHelper,
//! FormProcBroken), the commlog that can follow, and sending the broken appointment on (unscheduled list).
use crate::format::{currency, parse_short_date, short_date};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::Local;

/// Where the broken appointment goes (FormApptBreak's buttons).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BreakTo {
    #[default]
    None,
    Unsched,
    Pinboard,
    ApptBook,
}

/// The broken procedure as FormProcBroken shows it.
#[derive(Clone, Debug)]
pub struct ProcBrokenView {
    pub proc: Procedure,
    pub code: ProcedureCode,
    pub note: String,
    pub user: String,
    pub providers: Vec<Provider>,
    pub date_entry: String,
    pub proc_date: String,
    pub amount: String,
}

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program to break this appointment, or keep the status."))
}

impl Session {
    /// FormApptBreak's choices, or None when no broken procedure is charted (BrokenApptProcedure is None) or the
    /// appointment is a patient note. (missed allowed, cancelled allowed).
    pub fn break_choices(&mut self, appt: &Appointment) -> Result<Option<(bool, bool)>> {
        let pref: i64 = self.db.pref("BrokenApptProcedure")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if pref <= 0 || matches!(appt.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            return Ok(None);
        }
        Ok(Some((pref == 1 || pref == 3, pref == 2 || pref == 3)))
    }

    /// FrmApptBreakRequired (BrokenApptRequiredOnMove, a scheduled appointment leaving the book): whether Missed and
    /// Cancelled are enabled, or None when the setting is off. A missing code breaks without charting.
    pub fn break_required_choices(&mut self, appt: &Appointment) -> Result<Option<(bool, bool)>> {
        if self.db.pref("BrokenApptRequiredOnMove")?.as_deref() != Some("1") || appt.apt_status != ApptStatus::Scheduled {
            return Ok(None);
        }
        let pref = self.db.pref("BrokenApptProcedure")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        Ok(Some((pref != 2, pref != 1)))
    }

    /// The code FrmApptBreakRequired passes on: D9986 or D9987 when it exists (HasMissedCode / HasCancelledCode).
    pub fn break_required_code(&mut self, missed: bool) -> Result<i64> {
        let code = if missed { "D9986" } else { "D9987" };
        Ok(self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code,))?.first().map_or(0, |c| c.code_num))
    }

    /// The code charted for a missed (D9986) or cancelled (D9987) appointment.
    pub fn break_code(&mut self, missed: bool) -> Result<ProcedureCode> {
        let code = if missed { "D9986" } else { "D9987" };
        match self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code,))?.pop() {
            Some(c) => Ok(c),
            None => fail(format!("The procedure code {code} is missing. Add it in Setup, Procedure Codes, then break the appointment again.")),
        }
    }

    /// What breaking with a charted procedure would touch that is not ported; checked before anything is written.
    pub(crate) fn check_break(&mut self, appt: &Appointment, to: BreakTo, code_num: Option<i64>) -> Result<()> {
        let charting = code_num.is_some();
        if matches!(to, BreakTo::Unsched | BreakTo::Pinboard) && self.db.pref("WebSchedAsapEnabled")?.as_deref() == Some("1") {
            return not_built("Offering the opening to the ASAP list (Web Sched ASAP)");
        }
        if !charting {
            return Ok(());
        }
        // Automatic sales tax runs after FormProcBroken closes (proc_broken_after); only Transworld is not ported.
        self.refuse_sales_tax_transworld()?;
        if self.db.pref("PrePayAllowedForTpProcs")?.as_deref() == Some("1") {
            let splits = self.db.query::<PaySplit>(
                "SELECT paysplit.* FROM paysplit INNER JOIN procedurelog ON procedurelog.ProcNum = paysplit.ProcNum WHERE procedurelog.AptNum = ?",
                (appt.apt_num,),
            )?;
            // With prepayments, only non-refundable ones (TpPrePayIsNonRefundable) charted as missed (D9986) on a plan that
            // is not a PPO change anything: the fee becomes their sum and the money is transferred to the broken procedure.
            // Otherwise the splits stay where they are and breaking goes on as usual.
            if !splits.is_empty() && self.db.pref("TpPrePayIsNonRefundable")?.as_deref() == Some("1") && self.db.select_one::<ProcedureCode>(code_num.unwrap_or(0))?.is_some_and(|c| c.proc_code == "D9986") {
                let data = self.ins_data(appt.pat_num)?;
                let ppo = data.pat_plans.first().and_then(|pp| data.plan(data.sub(pp.ins_sub_num).plan_num)).is_some_and(|x| x.plan_type == "p" && !x.is_medical);
                if !ppo {
                    return not_built("Breaking an appointment as missed with non-refundable prepayments (the transfer to the broken procedure)");
                }
            }
        }
        Ok(())
    }

    /// AppointmentL.BreakApptHelper's charting: the Missed or Cancelled history entry and the completed procedure with
    /// its note and insurance estimate. Returns the procedure's number, for FormProcBroken.
    pub(crate) fn chart_broken_proc(&mut self, appt: &Appointment, code: &ProcedureCode) -> Result<i64> {
        let pat = self.db.select_one::<Patient>(appt.pat_num)?.unwrap_or_default();
        let today = self.today();
        let mut p = Procedure {
            pat_num: pat.pat_num,
            prov_num: if code.prov_num_default > 0 { code.prov_num_default } else { appt.prov_num },
            code_num: code.code_num,
            proc_date: today,
            date_entry_c: Local::now().date_naive(),
            date_tp: today,
            proc_status: ProcStat::C,
            clinic_num: appt.clinic_num,
            base_units: 0,
            unit_qty: 1,
            // As every new procedure in 24.3 (the Procedure constructor).
            icd_version: self.db.pref("DxIcdVersion")?.and_then(|v| v.parse().ok()).unwrap_or(0),
            ..Default::default()
        };
        let mut note = "Appt BROKEN for ".to_string();
        if !appt.proc_descript.trim().is_empty() {
            note += &format!("{} ", appt.proc_descript);
        }
        note += &format!("{} {}", appt.apt_date_time.format("%a"), appt.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
        p.place_service = match self.db.select_one::<Clinic>(p.clinic_num)? {
            Some(c) if p.clinic_num != 0 => c.default_place_service,
            _ => PlaceOfService(self.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.parse().ok()).unwrap_or(0)),
        };
        let data = self.ins_data(pat.pat_num)?;
        let primary = data.pat_plans.first().and_then(|pp| data.plan(data.sub(pp.ins_sub_num).plan_num)).cloned();
        let no_bill = data.no_bill_ins(code, primary.as_ref());
        let prov_sched = self.db.select_one::<Provider>(p.prov_num)?.map_or(0, |x| x.fee_sched);
        let plan_sched = if no_bill { 0 } else { primary.as_ref().map_or(0, |x| x.fee_sched) };
        let sched = [plan_sched, pat.fee_sched, prov_sched].into_iter().find(|f| *f > 0).unwrap_or(0);
        let fee = self.fee_amount0(&data, code.code_num, sched, p.clinic_num, p.prov_num)?;
        p.proc_fee = match &primary {
            Some(plan) if plan.plan_type == "p" && !plan.is_medical => fee.max(self.fee_amount0(&data, code.code_num, prov_sched, p.clinic_num, p.prov_num)?),
            _ => fee,
        };
        if self.db.pref("EasyHidePublicHealth")?.as_deref() != Some("1") {
            p.site_num = pat.site_num;
        }
        match code.proc_code.as_str() {
            "D9986" => self.history_entry_for(appt.apt_num, HistAppointmentAction::Missed)?,
            "D9987" => self.history_entry_for(appt.apt_num, HistAppointmentAction::Cancelled)?,
            _ => {}
        }
        // Procedures.Insert.
        p.sec_user_num_entry = self.user.user_num;
        p.date_complete = today;
        self.dp_before_insert(&mut p)?;
        self.db.insert(&mut p)?;
        self.dp_after_insert(&p)?;
        let mut n = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: self.user.user_num, note, ..Default::default() };
        self.db.insert(&mut n)?;
        let mut cps = vec![];
        self.compute_estimates(&p, &mut cps, false, &data, None, true)?;
        Ok(p.proc_num)
    }

    /// FormProcBroken as it opens.
    pub fn proc_broken_view(&mut self, proc_num: i64) -> Result<ProcBrokenView> {
        let Some(proc) = self.db.select_one::<Procedure>(proc_num)? else { return fail("The procedure no longer exists.") };
        let code = self.db.select_one::<ProcedureCode>(proc.code_num)?.unwrap_or_default();
        let latest = self.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC LIMIT 1", (proc_num,))?.pop().unwrap_or_default();
        let user = self.db.select_one::<Userod>(latest.user_num)?.map(|u| u.user_name).unwrap_or_default();
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        Ok(ProcBrokenView {
            date_entry: short_date(proc.date_entry_c),
            proc_date: short_date(proc.proc_date),
            amount: format!("{:.2}", proc.proc_fee),
            note: latest.note,
            user,
            providers,
            code,
            proc,
        })
    }

    /// FormProcBroken's Save: the date, amount, notes and provider, then the audit entry.
    #[allow(clippy::too_many_arguments)]
    pub fn save_proc_broken(&mut self, v: &ProcBrokenView, proc_date: &str, amount: &str, chart_note: &str, account_note: &str, prov_num: i64, is_new: bool) -> Result<()> {
        let date = if proc_date.trim().is_empty() { None } else { Some(parse_short_date(proc_date).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?) };
        let amount_value: Option<f64> = if amount.trim().is_empty() { None } else { Some(amount.trim().replace(['$', ','], "").parse().map_err(|_| crate::Error("Please fix data entry errors first.".into()))?) };
        let Some(date) = date else { return fail("Please enter a date first.") };
        if v.proc.proc_status == ProcStat::C && date > self.today() && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
            return fail("Completed procedures cannot be set for future dates.");
        }
        let Some(fee) = amount_value else { return fail("Please enter an amount.") };
        if prov_num != v.proc.prov_num && self.db.pref("ProcProvChangesClaimProcWithClaim")?.as_deref() == Some("1") {
            let cps = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
            if cps.iter().any(|c| matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapClaim)) {
                return fail("The provider cannot be changed when this procedure is attached to a claim.");
            }
        }
        let Some(old) = self.db.select_one::<Procedure>(v.proc.proc_num)? else { return fail("The procedure no longer exists.") };
        let mut p = old.clone();
        p.proc_date = date;
        p.proc_fee = fee;
        p.billing_note = account_note.replace("\r\n", "\n").replace('\n', "\r\n");
        p.prov_num = prov_num;
        self.db.update(&p, &old)?;
        let chart_note = chart_note.replace("\r\n", "\n").replace('\n', "\r\n");
        if chart_note != v.note {
            let latest = self.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC LIMIT 1", (p.proc_num,))?.pop().unwrap_or_default();
            let mut n = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: latest.user_num, note: chart_note, sig_is_topaz: latest.sig_is_topaz, signature: latest.signature, ..Default::default() };
            self.db.insert(&mut n)?;
        }
        let text = format!("{} ({}), Fee: {}, {}", v.code.proc_code, p.proc_status.name(), currency(p.proc_fee), v.code.descript);
        let perm = if is_new { EnumPermType::ProcComplCreate } else { EnumPermType::ProcCompleteEdit };
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, perm, p.pat_num, &text, 0)?;
        if is_new {
            self.proc_broken_after(p.proc_num)?;
        }
        Ok(())
    }

    /// BreakApptHelper after FormProcBroken closes, saved or cancelled: Procedures.AfterProcsSetComplete on the broken
    /// procedure (the automatic sales tax adjustment). 24.3 runs it even when Cancel deleted the new procedure.
    fn proc_broken_after(&mut self, proc_num: i64) -> Result<()> {
        if let Some(p) = self.db.select_one::<Procedure>(proc_num)? {
            self.after_procs_set_complete(&[p])?;
        }
        Ok(())
    }

    /// FormProcBroken's Cancel for a new one: Procedures.Delete (its estimates go, and it is marked deleted).
    pub fn delete_proc_broken(&mut self, proc_num: i64) -> Result<()> {
        let Some(p) = self.db.select_one::<Procedure>(proc_num)? else { return Ok(()) };
        self.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (proc_num,))?;
        self.db.execute("UPDATE procedurelog SET ProcNumLab = 0 WHERE ProcNumLab = ?", (proc_num,))?;
        let reset = if p.date_complete == self.today() { ", DateComplete = '0001-01-01'" } else { "" };
        self.db.execute(&format!("UPDATE procedurelog SET ProcStatus = ?, AptNum = 0, PlannedAptNum = 0{reset} WHERE ProcNum = ?"), (ProcStat::D.0, proc_num))?;
        self.proc_broken_after(proc_num)
    }

    /// The commlog FrmCommItem opens with when BrokenApptCommLog is on: (commlog type, note).
    pub fn broken_commlog(&mut self, apt_num: i64) -> Result<Option<(i64, String)>> {
        if self.db.pref("BrokenApptCommLog")?.as_deref() != Some("1") {
            return Ok(None);
        }
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(None) };
        let types = self.comm_types(false)?;
        let comm_type = types.iter().find(|d| d.item_value == "APPT").map_or(0, |d| d.def_num);
        let mut note = "Appt BROKEN for ".to_string();
        if !a.proc_descript.trim().is_empty() {
            note += &format!("{} ", a.proc_descript);
        }
        note += &format!("{} {}", a.apt_date_time.format("%a"), a.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
        Ok(Some((comm_type, note)))
    }

    /// The end of breaking (BreakApptHelper's recall date sync, the choice in FormApptBreak, and Save's own entry for
    /// the unscheduled list), then what the window does as it closes.
    /// `previous` is the appointment's time stamp when the window opened, as 24.3's entries give it.
    pub fn finish_break(&mut self, apt_num: i64, to: BreakTo, previous: chrono::NaiveDateTime) -> Result<()> {
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        // BreakApptHelper's end: the ApptBreak automation, then the recall dates.
        self.automation_trigger(EnumAutomationTrigger::ApptBreak, None, a.pat_num, 0, &crate::automation::TriggerObj::None)?;
        self.recall_synch_scheduled(a.pat_num)?;
        if to == BreakTo::Unsched {
            self.db.execute("UPDATE appointment SET AptStatus = ?, Op = 0 WHERE AptNum = ?", (ApptStatus::UnschedList.0, apt_num))?;
            self.delete_callback_alerts(apt_num)?;
            self.history_entry_for(apt_num, HistAppointmentAction::Changed)?;
            let text = format!("{}, {}, Sent to Unscheduled List", a.proc_descript, a.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"));
            let user = self.user.clone();
            // SetApptUnschedHelper's entry, then Save's for an appointment that ended on the unscheduled list.
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentMove, a.pat_num, &text, apt_num, previous)?;
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentMove, a.pat_num, &text, apt_num, previous)?;
        }
        self.after_appt_window(a.pat_num)
    }

    /// HistAppointments.CreateHistoryEntry from the appointment as saved.
    pub(crate) fn history_entry_for(&mut self, apt_num: i64, action: HistAppointmentAction) -> Result<()> {
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(()) };
        self.history_entry(&a, action)
    }
}
