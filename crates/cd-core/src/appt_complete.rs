//! Setting an appointment complete from the Edit Appointment window: the checks of FormApptEdit.UpdateListAndDB, then
//! Procedures.SetCompleteInAppt (each attached procedure completed, with its note, estimates and recall) and the
//! audit entries. Parts whose 24.3 rules are not ported yet are refused before anything is written.
use crate::estimates::InsData;
use crate::format::short_date;
use crate::ins_hist::{hist_for_proc, ClaimProcHist, History};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::Datelike;

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program to set this appointment complete."))
}

impl Session {
    fn pref_on(&mut self, name: &str) -> Result<bool> {
        Ok(self.db.pref(name)?.as_deref() == Some("1"))
    }

    /// The checks Save makes when the status is Complete (FormApptEdit.UpdateListAndDB). `attached` are the procedures
    /// selected in the grid.
    pub(crate) fn check_complete(&mut self, old: &Appointment, attached: &[Procedure]) -> Result<()> {
        let date = old.apt_date_time.date();
        for p in attached.iter().filter(|p| p.proc_status != ProcStat::C) {
            self.require_dated(EnumPermType::ProcComplCreate, date, p.code_num, p.proc_fee)?;
        }
        let was_open = !matches!(old.apt_status, ApptStatus::Complete | ApptStatus::PtNote | ApptStatus::PtNoteCompleted);
        let today = self.today();
        if !self.pref_on("ApptAllowFutureComplete")? && was_open && date > today {
            return fail("Not allowed to set future appointments complete.");
        }
        let mut hidden = vec![];
        for p in attached {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            if self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
                hidden.push(code.proc_code);
            }
        }
        if !hidden.is_empty() {
            return fail(format!("Cannot complete appointment because the following procedures are in a hidden category:\r\n {}", hidden.join("\r\n")));
        }
        if !self.pref_on("ApptAllowEmptyComplete")? && was_open && attached.is_empty() {
            return fail("Appointments without procedures attached can not be set complete.");
        }
        if old.apt_status != ApptStatus::Complete && !attached.is_empty() {
            self.require_dated(EnumPermType::ProcComplCreate, date, 0, -1.0)?;
        }
        Ok(())
    }

    /// After the other checks: future-dated procedures, then everything completing them would touch that is not ported.
    /// `provs_asked` when the caller has asked DoRemoveCompletedProcs' question itself (the toolbar, the window).
    pub(crate) fn check_complete_late_with(&mut self, appt: &Appointment, attached: &[Procedure], provs_asked: bool) -> Result<()> {
        if !attached.is_empty() && appt.apt_date_time.date() > self.today() && !self.pref_on("FutureTransDatesAllowed")? {
            return fail("Not allowed to set procedures complete with future dates.");
        }
        let to_complete: Vec<&Procedure> = attached.iter().filter(|p| p.proc_status != ProcStat::C).collect();
        if to_complete.is_empty() {
            return Ok(());
        }
        // ProcedureL.DoRemoveCompletedProcs: completed procedures whose provider would change ask questions first.
        for p in attached.iter().filter(|p| p.proc_status == ProcStat::C && !provs_asked) {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            if prov_from_appt(appt, &code) != p.prov_num {
                return not_built("Changing the provider of procedures already complete on the appointment");
            }
        }
        // Ortho placement and debond procedures (SetOrthoProcComplete), multiple-visit groups, payment plan charges and
        // prepayments (Procedures.Update) and sales tax (AfterProcsSetComplete) are handled as they complete.
        let transworld = self.db.select::<Program>("WHERE ProgName = 'Transworld' AND Enabled = 1", ())?.first().is_some();
        for p in &to_complete {
            if transworld && p.discount != 0.0 {
                return not_built("Completing discounted procedures with Transworld collections turned on");
            }
        }
        Ok(())
    }

    /// Procedures.UpdateProcsInApptHelper for a completed appointment: when any attached procedure is not complete,
    /// SetCompleteInAppt and the audit entry. `old` is the appointment as it was.
    pub(crate) fn complete_procs_in_appt(&mut self, appt: &Appointment, old: &Appointment, remove_completed: bool) -> Result<()> {
        if !self.set_complete_in_appt_opt(appt, remove_completed)? {
            return Ok(());
        }
        let user = self.user.clone();
        let perm = if old.apt_status == ApptStatus::Complete { EnumPermType::AppointmentCompleteEdit } else { EnumPermType::AppointmentEdit };
        let text = format!("{}, {}, Procedures automatically set complete due to appt being set complete", short_date(appt.apt_date_time.date()), appt.proc_descript);
        security_log::write_full(&mut self.db, &user, perm, appt.pat_num, &text, appt.apt_num, old.date_t_stamp)
    }

    /// Procedures.SetCompleteInAppt: with `remove_completed` false the completed procedures go through it too, each
    /// with LogProcComplEdit's entry.
    pub(crate) fn set_complete_in_appt_opt(&mut self, appt: &Appointment, remove_completed: bool) -> Result<bool> {
        Ok(!self.set_complete_in_appt_procs(appt, remove_completed)?.is_empty())
    }

    /// Procedures.SetCompleteInAppt, returning the procedures it went through (as completed).
    pub(crate) fn set_complete_in_appt_procs(&mut self, appt: &Appointment, remove_completed: bool) -> Result<Vec<Procedure>> {
        // GetProcsForSingle: no ORDER BY, read as 24.3 reads it (a row in a freed slot comes where it lies).
        let mut procs = self.db.query_text::<Procedure>(&format!("SELECT * from procedurelog WHERE AptNum = '{}'", appt.apt_num))?;
        if remove_completed {
            procs.retain(|p| p.proc_status != ProcStat::C);
        }
        if procs.is_empty() {
            return Ok(procs);
        }
        let olds = procs.clone();
        self.set_complete_in_list(appt, &mut procs)?;
        let user = self.user.clone();
        for (p, o) in procs.iter().zip(&olds) {
            if o.proc_status == ProcStat::C {
                continue;
            }
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            let mut text = format!("{}, ", code.proc_code);
            if !p.tooth_num.trim().is_empty() {
                text += &format!("Teeth: {}, ", p.tooth_num);
            }
            text += &format!("Fee: {:.2}, {}", p.proc_fee, code.descript);
            security_log::write(&mut self.db, &user, EnumPermType::ProcComplCreate, appt.pat_num, &text, 0)?;
        }
        // LogProcComplEdit for those that were complete already.
        for (p, o) in procs.iter().zip(&olds) {
            if o.proc_status != ProcStat::C {
                continue;
            }
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            let mut text = format!("Completed procedure {} edited by setting appointment complete.", code.proc_code);
            if p.prov_num != o.prov_num {
                let abbr = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Provider>(n)?.map(|x| x.abbr).unwrap_or_default()) };
                text += &format!(" Provider was changed from {} to {}.", abbr(self, o.prov_num)?, abbr(self, p.prov_num)?);
            }
            security_log::write_full(&mut self.db, &user, EnumPermType::ProcCompleteEdit, p.pat_num, &text, p.proc_num, o.date_t_stamp)?;
        }
        Ok(procs)
    }

    /// Procedures.SetCompleteInApptInList: each procedure complete, dated to the appointment, with the code's default
    /// note, the appointment's provider, clinic and place of service, then its estimates with the claim history.
    fn set_complete_in_list(&mut self, appt: &Appointment, procs: &mut [Procedure]) -> Result<()> {
        let pat_num = appt.pat_num;
        let data: InsData = self.ins_data(pat_num)?;
        let mut claim_procs = self.db.select::<ClaimProc>("WHERE PatNum = ? ORDER BY LineNumber", (pat_num,))?;
        let mut hist: Vec<ClaimProcHist> = self.hist_list(&data, pat_num, appt.apt_date_time.date(), -1)?;
        let mut looped: Vec<ClaimProcHist> = vec![];
        let patient = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let place = match self.db.select_one::<Clinic>(appt.clinic_num)? {
            Some(c) if appt.clinic_num != 0 => c.default_place_service,
            _ => PlaceOfService(self.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.parse().ok()).unwrap_or(0)),
        };
        let icd: u8 = self.db.pref("DxIcdVersion")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let icd9_default = self.db.pref("ICD9DefaultForNewProcs")?.unwrap_or_default();
        let cpoe = self.is_user_cpoe()?;
        let code_notes = self.db.select::<ProcCodeNote>("", ())?;
        let today = self.today();
        let now_date = self.today();
        let mut encounter_provs: Vec<i64> = vec![];
        let mut ortho = self.ortho_linker(pat_num)?;
        for p in procs.iter_mut() {
            // The newest note, with who wrote and signed it.
            let mut note = ProcNote::default();
            if let Some(n) = self.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC LIMIT 1", (p.proc_num,))?.pop() {
                note = n;
            }
            let note_old = (note.note.clone(), note.user_num, note.sig_is_topaz, note.signature.clone());
            let old = p.clone();
            let code = data.codes.get(&p.code_num).cloned().unwrap_or_default();
            if code.paint_type == ToothPaintingType::Extraction {
                self.db.execute("DELETE FROM toothinitial WHERE PatNum = ? AND ToothNum = ? AND InitialType = ?", (pat_num, p.tooth_num.clone(), ToothInitialType::Missing.0))?;
                self.db.insert(&mut ToothInitial { pat_num, tooth_num: p.tooth_num.clone(), initial_type: ToothInitialType::Missing, ..Default::default() })?;
            }
            p.proc_status = ProcStat::C;
            if old.proc_status != ProcStat::C {
                p.proc_date = appt.apt_date_time.date();
                if p.proc_date.year() < 1880 {
                    p.proc_date = self.db.now()?.date();
                }
                p.date_entry_c = now_date;
                if p.diagnostic_code.is_empty() {
                    if code.diagnostic_codes.is_empty() {
                        p.diagnostic_code = icd9_default.clone();
                    } else {
                        let list: Vec<&str> = code.diagnostic_codes.split(',').collect();
                        p.diagnostic_code = list[0].to_string();
                        if let Some(c) = list.get(1) {
                            p.diagnostic_code2 = c.to_string();
                        }
                        if let Some(c) = list.get(2) {
                            p.diagnostic_code3 = c.to_string();
                        }
                        if let Some(c) = list.get(3) {
                            p.diagnostic_code4 = c.to_string();
                        }
                    }
                    p.icd_version = icd;
                }
            }
            p.clinic_num = appt.clinic_num;
            p.site_num = patient.site_num;
            p.place_service = place;
            p.prov_num = prov_from_appt(appt, &code);
            if old.proc_status != ProcStat::C {
                let default = code_notes
                    .iter()
                    .find(|n| n.prov_num == p.prov_num && n.code_num == p.code_num && n.proc_status == ProcStat::C)
                    .map_or(code.default_note.clone(), |n| n.note.clone());
                if !note.note.is_empty() && !default.is_empty() {
                    note.note += "\r\n";
                }
                note.note += &default;
            }
            if cpoe {
                p.is_cpoe = true;
            }
            let linked = self.ortho_link_if_needed(&mut ortho, p, false)?.is_some();
            self.set_ortho_proc_complete(p, &code)?;
            if p.proc_num_lab == 0 {
                self.update_proc_completing(p, &old, &note, &note_old, linked)?;
            }
            self.compute_estimates(p, &mut claim_procs, false, &data, Some(History { hist: &hist, looped: &looped }), true)?;
            let added = hist_for_proc(&claim_procs, p, p.code_num, &data, today);
            hist.retain(|x| !(x.proc_num == p.proc_num && added.iter().any(|y| y.pat_num == x.pat_num && y.plan_num == x.plan_num && y.ins_sub_num == x.ins_sub_num)));
            looped.extend(added);
            // ClaimProcs.SetProvForProc.
            for c in claim_procs.iter_mut().filter(|c| c.proc_num == p.proc_num && c.prov_num != p.prov_num) {
                let before = c.clone();
                c.prov_num = p.prov_num;
                self.db.update(&*c, &before)?;
            }
            if old.proc_status != ProcStat::C {
                encounter_provs.push(p.prov_num);
            }
        }
        // Encounters.InsertDefaultEncounter, for offices with a default encounter code (Setup, EHR).
        let system = self.db.pref("CQMDefaultEncounterCodeSystem")?.unwrap_or_default();
        let value = self.db.pref("CQMDefaultEncounterCodeValue")?.unwrap_or_default();
        if !system.is_empty() && value != "none" {
            let mut done: Vec<i64> = vec![];
            for prov in encounter_provs {
                if done.contains(&prov) {
                    continue;
                }
                done.push(prov);
                let date = appt.apt_date_time.date();
                let exists = !self.db.select::<Encounter>("WHERE PatNum = ? AND DateEncounter = ? AND ProvNum = ?", (pat_num, date.format("%Y-%m-%d").to_string(), prov))?.is_empty();
                if !exists {
                    self.db.insert(&mut Encounter { pat_num, prov_num: prov, date_encounter: date, code_system: system.clone(), code_value: value.clone(), ..Default::default() })?;
                }
            }
        }
        self.recall_synch(pat_num)
    }

    /// Procedures.Update for a procedure being completed: the discount adjustment, the date completed, the row, and a
    /// new note row when the note changed.
    pub(crate) fn update_proc_completing_pub(&mut self, p: &mut Procedure, old: &Procedure, note: &ProcNote, note_old: &(String, i64, bool, String), ortho_linked: bool) -> Result<()> {
        self.update_proc_completing(p, old, note, note_old, ortho_linked)
    }

    fn update_proc_completing(&mut self, p: &mut Procedure, old: &Procedure, note: &ProcNote, note_old: &(String, i64, bool, String), ortho_linked: bool) -> Result<()> {
        if old.proc_status != ProcStat::C && p.proc_status == ProcStat::C && !ortho_linked {
            p.discount_plan_amt = self.dp_create_adjustment(p)?;
            let adj_type: i64 = self.db.pref("TreatPlanDiscountAdjustmentType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            let has = self.db.select::<Adjustment>("WHERE ProcNum = ?", (p.proc_num,))?.iter().any(|a| a.adj_type == adj_type && (a.adj_amt + p.discount).abs() < 0.0000001);
            if p.discount.abs() >= 0.0000001 && !has {
                let today = self.today();
                let mut adj = Adjustment {
                    date_entry: today,
                    adj_date: today,
                    proc_date: p.proc_date,
                    prov_num: p.prov_num,
                    pat_num: p.pat_num,
                    adj_type,
                    clinic_num: p.clinic_num,
                    adj_amt: -p.discount,
                    proc_num: p.proc_num,
                    sec_user_num_entry: self.user.user_num,
                    ..Default::default()
                };
                self.db.insert(&mut adj)?;
            }
        }
        let today = self.today();
        if p.proc_status == ProcStat::C && p.date_complete.year() < 1880 && old.proc_status != ProcStat::C {
            p.date_complete = today;
        } else if p.proc_status != ProcStat::C && p.date_complete == today {
            p.date_complete = cd_model::table::MIN_DATE;
        }
        let changed = self.db.update(&*p, old)?;
        // After the row: payment plan charges, the prepayment transfer and the multi-visit group follow the status.
        self.proc_status_followups(p, old, changed)?;
        if note.note != note_old.0 || note.user_num != note_old.1 || note.sig_is_topaz != note_old.2 || note.signature != note_old.3 {
            let mut n = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: note.user_num, note: note.note.clone(), sig_is_topaz: note.sig_is_topaz, signature: note.signature.clone(), ..Default::default() };
            self.db.insert(&mut n)?;
        }
        Ok(())
    }

    /// AlertItems.DeleteFor(CallbackRequested): the appointment's callback alerts and who has read them.
    pub(crate) fn delete_callback_alerts(&mut self, apt_num: i64) -> Result<()> {
        let alerts = self.db.select::<AlertItem>("WHERE Type = ? AND FKey = ?", (AlertType::CallbackRequested.0, apt_num))?;
        for a in alerts {
            self.db.execute("DELETE FROM alertread WHERE AlertItemNum = ?", (a.alert_item_num,))?;
            self.db.execute("DELETE FROM alertitem WHERE AlertItemNum = ?", (a.alert_item_num,))?;
        }
        Ok(())
    }

    /// Appointments.ApptSaveHelper's note of changed plans on a completed appointment.
    pub(crate) fn ins_plan_changes(&mut self, old: &Appointment, new: &Appointment) -> Result<String> {
        let mut carrier = |n: i64| -> Result<String> {
            let Some(plan) = self.db.select_one::<InsPlan>(n)? else { return Ok(String::new()) };
            Ok(self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default())
        };
        let mut text = String::new();
        for (o, n, label) in [(old.ins_plan1, new.ins_plan1, "InsPlan1"), (old.ins_plan2, new.ins_plan2, "InsPlan2")] {
            if o == n {
                continue;
            }
            if n == 0 {
                text += &format!("\r\nRemoved {} for {label}", carrier(o)?);
            } else if o == 0 {
                text += &format!("\r\nAdded {} for {label}", carrier(n)?);
            } else {
                text += &format!("\r\nChanged {} to {} for {label}", carrier(o)?, carrier(n)?);
            }
        }
        Ok(text)
    }

    /// Userods.IsUserCpoe: the user is a provider who has had an EHR key.
    fn is_user_cpoe(&mut self) -> Result<bool> {
        if self.user.prov_num == 0 {
            return Ok(false);
        }
        let Some(prov) = self.db.select_one::<Provider>(self.user.prov_num)? else { return Ok(false) };
        Ok(!self.db.select::<EhrProvKey>("WHERE LName = ? AND FName = ?", (prov.l_name, prov.f_name))?.is_empty())
    }

    /// Providers.CheckApptProvidersTermDates: a provider or hygienist whose term date is before the appointment.
    pub(crate) fn check_term_dates(&mut self, appt: &Appointment, is_set_complete: bool) -> Result<()> {
        let date = appt.apt_date_time.date();
        let mut bad = |n: i64| -> Result<bool> { Ok(self.db.select_one::<Provider>(n)?.is_some_and(|p| p.date_term.year() > 1880 && p.date_term < date)) };
        let (prov, hyg) = (bad(appt.prov_num)?, bad(appt.prov_hyg)?);
        if !prov && !hyg {
            return Ok(());
        }
        let who = match (prov, hyg) {
            (true, true) => "provider and hygienist",
            (true, false) => "provider",
            _ => "hygienist",
        };
        let end = if is_set_complete { " to set the appointment complete." } else { "." };
        if prov && hyg {
            fail(format!("The {who} selected for this appointment have Term Dates prior to the selected day and time. Please select another {who}{end}"))
        } else {
            fail(format!("The {who} selected for this appointment has a Term Date prior to the selected day and time. Please select another {who}{end}"))
        }
    }

    /// Procedures.SetOrthoProcComplete: a debond code (when OrthoDebondProcCompletedSetsMonthsTreat) sets the months of
    /// treatment; an ortho placement code (OrthoPlacementProcsList, or the D8 codes; D8080/D8090 when there are none)
    /// sets the next ortho claim date on initial-plus-periodic plans and, the first time, the patient's months override.
    pub(crate) fn set_ortho_proc_complete(&mut self, p: &Procedure, code: &ProcedureCode) -> Result<()> {
        let debond = self.db.pref("OrthoDebondCodes")?.unwrap_or_default();
        if debond.contains(&code.proc_code) && self.pref_on("OrthoDebondProcCompletedSetsMonthsTreat")? {
            return self.set_auto_ortho_months_treat(p);
        }
        let banding = self.ortho_banding_code_nums()?;
        if !banding.is_empty() {
            if !banding.contains(&code.code_num) {
                return Ok(());
            }
        } else if !code.proc_code.starts_with("D8080") && !code.proc_code.starts_with("D8090") {
            return Ok(());
        }
        for pp in self.db.select::<PatPlan>("WHERE PatNum = ?", (p.pat_num,))? {
            if pp.ortho_auto_next_claim_date.year() > 1 {
                continue;
            }
            let plan_num = self.db.select_one::<InsSub>(pp.ins_sub_num)?.map_or(0, |s| s.plan_num);
            let Some(plan) = self.db.select_one::<InsPlan>(plan_num)? else { continue };
            if plan.ortho_type != OrthoClaimType::InitialPlusPeriodic {
                continue;
            }
            let wait = p.proc_date + chrono::TimeDelta::days(plan.ortho_auto_claim_days_wait as i64);
            let wait = wait.checked_add_months(chrono::Months::new(1)).unwrap_or(wait);
            let mut n = pp.clone();
            n.ortho_auto_next_claim_date = chrono::NaiveDate::from_ymd_opt(wait.year(), wait.month(), 1).unwrap_or(wait);
            self.db.update(&n, &pp)?;
        }
        if p.proc_status == ProcStat::C {
            let note = self.patient_note_refresh(p.pat_num)?;
            if note.ortho_months_treat_override == -1 {
                let months: i32 = self.db.pref("OrthoDefaultMonthsTreat")?.and_then(|v| v.parse().ok()).unwrap_or(0);
                let mut n = note.clone();
                n.ortho_months_treat_override = months;
                self.patient_note_update(&n)?;
            }
        }
        Ok(())
    }

    /// ProcedureCodes.GetOrthoBandingCodeNums, for the other windows.
    pub(crate) fn ortho_banding_code_nums_pub(&mut self) -> Result<Vec<i64>> {
        self.ortho_banding_code_nums()
    }

    /// ProcedureCodes.GetOrthoBandingCodeNums: OrthoPlacementProcsList, or every code starting with D8.
    fn ortho_banding_code_nums(&mut self) -> Result<Vec<i64>> {
        let list = self.db.pref("OrthoPlacementProcsList")?.unwrap_or_default();
        if !list.is_empty() {
            return Ok(list.split(',').map(|x| x.trim().parse().unwrap_or(0)).collect());
        }
        Ok(self.db.select::<ProcedureCode>("", ())?.into_iter().filter(|c| c.proc_code.to_uppercase().starts_with("D8")).map(|c| c.code_num).collect())
    }

    /// Procedures.SetAutoOrthoMonthsTreat: months from the first ortho placement (or the override date) to this procedure.
    fn set_auto_ortho_months_treat(&mut self, p: &Procedure) -> Result<()> {
        let note = self.patient_note_refresh(p.pat_num)?;
        let mut first = if note.date_ortho_placement_override.year() > 1 {
            note.date_ortho_placement_override
        } else {
            // GetFirstOrthoProcDate: the earliest completed banding procedure.
            let banding = self.ortho_banding_code_nums()?;
            let done = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus = ?", (p.pat_num, ProcStat::C.0))?;
            done.iter().filter(|x| banding.contains(&x.code_num)).map(|x| x.proc_date).min().unwrap_or(cd_model::table::MIN_DATE)
        };
        if first.year() <= 1 {
            first = p.proc_date;
        }
        let (years, months, days) = date_span(first, p.proc_date);
        let mut n = note.clone();
        n.ortho_months_treat_override = years * 12 + months + if days < 15 { 0 } else { 1 };
        self.patient_note_update(&n)
    }

    /// PatientNotes.Refresh for the patient: the patient's and the guarantor's rows made when missing, then the patient's.
    pub(crate) fn patient_note_refresh(&mut self, pat_num: i64) -> Result<PatientNote> {
        let guarantor = self.db.select_one::<Patient>(pat_num)?.map_or(pat_num, |p| p.guarantor);
        self.patient_note_rows(pat_num, guarantor)?;
        Ok(self.db.select::<PatientNote>("WHERE PatNum = ?", (pat_num,))?.pop().unwrap_or(PatientNote { pat_num, ortho_months_treat_override: -1, ..Default::default() }))
    }

    /// PatientNotes.Update: the crud's whole-row update (FamFinancial, SecDateTEntry and SecDateTEdit left out); the
    /// guarantor's FamFinancial written back as read changes nothing.
    pub(crate) fn patient_note_update(&mut self, n: &PatientNote) -> Result<()> {
        self.db.execute(
            "UPDATE patientnote SET ApptPhone=?,Medical=?,Service=?,MedicalComp=?,Treatment=?,ICEName=?,ICEPhone=? WHERE PatNum=?",
            (cd_db::scrub(&n.appt_phone), cd_db::clean_note(&n.medical), cd_db::clean_note(&n.service), cd_db::clean_note(&n.medical_comp), cd_db::clean_note(&n.treatment), n.ice_name.clone(), n.ice_phone.clone(), n.pat_num),
        )?;
        self.db.execute(
            "UPDATE patientnote SET OrthoMonthsTreatOverride=?,DateOrthoPlacementOverride=?,Consent=?,UserNumOrthoLocked=?,Pronoun=? WHERE PatNum=?",
            (n.ortho_months_treat_override, n.date_ortho_placement_override.format("%Y-%m-%d").to_string(), n.consent.0, n.user_num_ortho_locked, n.pronoun.0, n.pat_num),
        )?;
        Ok(())
    }

    /// Appointments.ConstructPerVisitProcForAppt: the treatment-planned per-visit procedure, and its note (ProcCodeNotes).
    fn construct_per_visit_proc(&mut self, code_num: i64, appt: &Appointment, patient: &Patient, fee: f64) -> Result<(Procedure, String)> {
        let code = self.db.select_one::<ProcedureCode>(code_num)?.unwrap_or_default();
        let today = self.today();
        let mut p = Procedure { pat_num: appt.pat_num, apt_num: appt.apt_num, code_num, unit_qty: 1, ..Default::default() };
        p.icd_version = self.db.pref("DxIcdVersion")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        p.proc_date = today;
        p.date_tp = today;
        p.proc_fee = fee;
        p.proc_status = ProcStat::TP;
        p.prov_num = appt.prov_num;
        if code.prov_num_default != 0 {
            p.prov_num = code.prov_num_default;
        } else if code.is_hygiene && appt.prov_hyg != 0 {
            p.prov_num = appt.prov_hyg;
        }
        p.clinic_num = appt.clinic_num;
        p.place_service = match self.db.select_one::<Clinic>(p.clinic_num)? {
            Some(c) if p.clinic_num != 0 => c.default_place_service,
            _ => PlaceOfService(self.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.parse().ok()).unwrap_or(0)),
        };
        p.medical_code = code.medical_code.clone();
        if code.diagnostic_codes.is_empty() {
            p.diagnostic_code = self.db.pref("ICD9DefaultForNewProcs")?.unwrap_or_default();
        } else {
            let list: Vec<&str> = code.diagnostic_codes.split(',').collect();
            p.diagnostic_code = list[0].to_string();
            p.diagnostic_code2 = list.get(1).map_or(String::new(), |x| x.to_string());
            p.diagnostic_code3 = list.get(2).map_or(String::new(), |x| x.to_string());
            p.diagnostic_code4 = list.get(3).map_or(String::new(), |x| x.to_string());
        }
        p.rev_code = code.revenue_code_default.clone();
        p.base_units = code.base_units;
        p.site_num = patient.site_num;
        // ProcCodeNotes.GetNote for treatment planned.
        let notes = self.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ?", (p.prov_num, p.code_num))?;
        let note = notes.iter().find(|n| n.proc_status == ProcStat::TP).map(|n| n.note.clone()).unwrap_or_else(|| code.default_tp_note.clone());
        if self.is_user_cpoe()? {
            p.is_cpoe = true;
        }
        Ok((p, note))
    }

    /// Appointments.TryAddPerVisitProcCodesToAppt: when an appointment becomes scheduled or complete and the primary
    /// plan has per-visit amounts, the per-visit codes are added to it (treatment planned, completed with the rest when
    /// the appointment is complete). Returns the procedures added.
    pub(crate) fn try_add_per_visit(&mut self, appt: &Appointment, old_status: ApptStatus) -> Result<Vec<Procedure>> {
        let mut added: Vec<Procedure> = vec![];
        if appt.apt_num == 0 || appt.pat_num == 0 {
            return Ok(added);
        }
        if !matches!(appt.apt_status, ApptStatus::Scheduled | ApptStatus::Complete) {
            return Ok(added);
        }
        if (old_status == ApptStatus::Complete && appt.apt_status == ApptStatus::Complete) || (old_status == ApptStatus::Scheduled && appt.apt_status == ApptStatus::Scheduled) {
            return Ok(added);
        }
        let pat_code = self.db.pref("PerVisitPatAmountProcCode")?.unwrap_or_default();
        let ins_code = self.db.pref("PerVisitInsAmountProcCode")?.unwrap_or_default();
        if pat_code.is_empty() && ins_code.is_empty() {
            return Ok(added);
        }
        let data = self.ins_data(appt.pat_num)?;
        // PatPlans.GetOrdinal(Primary): the first dental plan by ordinal.
        let mut pps = data.pat_plans.clone();
        pps.sort_by_key(|pp| pp.ordinal);
        let mut plan: Option<InsPlan> = None;
        for pp in &pps {
            let sub = data.sub(pp.ins_sub_num);
            match data.plan(sub.plan_num) {
                Some(pl) if !pl.is_medical => {
                    plan = Some(pl.clone());
                    break;
                }
                None => break,
                _ => {}
            }
        }
        let Some(plan) = plan else { return Ok(added) };
        if plan.per_visit_ins_amount == 0.0 && plan.per_visit_pat_amount == 0.0 {
            return Ok(added);
        }
        let patient = self.db.select_one::<Patient>(appt.pat_num)?.unwrap_or_default();
        let on_appt = self.db.select::<Procedure>("WHERE AptNum = ?", (appt.apt_num,))?;
        let user = self.user.clone();
        let mut code_nums: Vec<i64> = vec![];
        for (text, amount) in [(pat_code.clone(), plan.per_visit_pat_amount), (ins_code.clone(), plan.per_visit_ins_amount)] {
            if amount <= 0.0 || text.is_empty() {
                continue;
            }
            let code = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (text.clone(),))?.into_iter().next().unwrap_or_default();
            code_nums.push(code.code_num);
            if on_appt.iter().any(|p| p.code_num == code.code_num && p.apt_num == appt.apt_num) {
                continue;
            }
            let (mut p, note) = self.construct_per_visit_proc(code.code_num, appt, &patient, amount)?;
            // Procedures.Insert.
            p.sec_user_num_entry = self.user.user_num;
            p.date_complete = cd_model::table::MIN_DATE;
            self.dp_before_insert(&mut p)?;
            self.db.insert(&mut p)?;
            self.dp_after_insert(&p)?;
            if !note.is_empty() {
                let mut n = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: 0, note, ..Default::default() };
                self.db.insert(&mut n)?;
            }
            let saved = self.db.select_one::<Procedure>(p.proc_num)?.unwrap_or(p);
            let mut cps = vec![];
            self.compute_estimates(&saved, &mut cps, true, &data, None, true)?;
            security_log::write(&mut self.db, &user, EnumPermType::ProcEdit, saved.pat_num, &format!("{text} treatment planned via per visit automation."), 0)?;
            added.push(saved);
        }
        if added.is_empty() {
            return Ok(added);
        }
        if appt.apt_status == ApptStatus::Complete {
            let done = self.set_complete_in_appt_procs(appt, true)?;
            self.after_procs_set_complete(&done)?;
            added = done.into_iter().filter(|x| code_nums.contains(&x.code_num) && added.iter().any(|y| y.code_num == x.code_num)).collect();
        }
        // UpdateProcDescriptForAppts.
        let old = self.db.select_one::<Appointment>(appt.apt_num)?.unwrap_or_else(|| appt.clone());
        let attached = self.db.select::<Procedure>("WHERE AptNum = ?", (appt.apt_num,))?;
        let mut new = old.clone();
        self.set_proc_descript(&mut new, &attached)?;
        let changed = new.proc_descript != old.proc_descript || new.procs_colored != old.procs_colored;
        // Appointments.Update (its own signals, the history entry), then SetInvalidAppt again when it changed the row.
        self.automation_appt_update(&new, &old)?;
        if changed {
            self.set_invalid_appt(&new, &old)?;
        }
        Ok(added)
    }
}

/// Procedures.GetProvNumFromAppointment.
pub(crate) fn prov_from_appt(appt: &Appointment, code: &ProcedureCode) -> i64 {
    if code.prov_num_default != 0 {
        code.prov_num_default
    } else if appt.prov_hyg == 0 || !code.is_hygiene {
        appt.prov_num
    } else {
        appt.prov_hyg
    }
}

/// CodeBase.DateSpan: whole years, then whole months, then days (rounded up) between two dates.
pub(crate) fn date_span(a: chrono::NaiveDate, b: chrono::NaiveDate) -> (i32, i32, i32) {
    let (before, after) = if a <= b { (a, b) } else { (b, a) };
    let add_years = |d: chrono::NaiveDate, y: i32| d.checked_add_months(chrono::Months::new(12 * y as u32)).unwrap_or(d);
    let add_months = |d: chrono::NaiveDate, m: i32| d.checked_add_months(chrono::Months::new(m as u32)).unwrap_or(d);
    let mut years = 0;
    while after >= add_years(before, years) {
        years += 1;
    }
    let years = years - 1;
    let start = add_years(before, years);
    let mut months = 0;
    while after >= add_months(start, months) {
        months += 1;
    }
    let months = months - 1;
    let start = add_months(start, months);
    let days = (after - start).num_days().max(0) as i32;
    (years, months, days)
}
