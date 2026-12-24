//! Treat' Plan - General, Frequency Limitations, Chart - General and Procedures (UserControlTreatPlanGeneral,
//! TreatPlanFreqLimit, ChartGeneral, ChartProcedures).
use super::{conv_int, g15, parse_double, sel, stop, Ask3, KeyPick, PrefsWindow, SaveQuestion, Saver};
use crate::{fail, Result, Session};
use cd_model::*;

/// The Insurance History code boxes in SaveTreatPlanGeneral's order: preference, label.
pub const INS_HIST: [(&str, &str); 10] = [
    ("InsHistBWCodes", "Bitewing Code"),
    ("InsHistPanoCodes", "Pano/FMX Code"),
    ("InsHistExamCodes", "Exam Code"),
    ("InsHistProphyCodes", "Prophylaxis Code"),
    ("InsHistDebridementCodes", "Full Debridement Code"),
    ("InsHistPerioMaintCodes", "Perio Maintenance Code"),
    ("InsHistPerioLLCodes", "Perio Scaling LL Code"),
    ("InsHistPerioLRCodes", "Perio Scaling LR Code"),
    ("InsHistPerioULCodes", "Perio Scaling UL Code"),
    ("InsHistPerioURCodes", "Perio Scaling UR Code"),
];

/// The discount plan code boxes in SaveTreatPlanFreqLimit's order: preference, label.
pub const FREQ_CODES: [(&str, &str); 7] = [
    ("DiscountPlanExamCodes", "Exam Codes"),
    ("DiscountPlanProphyCodes", "Prophylaxis Codes"),
    ("DiscountPlanFluorideCodes", "Fluoride Codes"),
    ("DiscountPlanPerioCodes", "Perio Maintenance Codes"),
    ("DiscountPlanLimitedCodes", "Limited Exam Codes"),
    ("DiscountPlanXrayCodes", "X-Ray Codes"),
    ("DiscountPlanPACodes", "Periapical X-Ray Codes"),
];

pub const TOOTH_NOMENCLATURE: [&str; 4] =
    ["Universal (Common in the US, 1-32)", "FDI Notation (International, 11-48)", "Haderup (Danish)", "Palmer (Ortho)"];
/// ProcCodeListSort.
pub const PROC_CODE_SORT: [&str; 2] = ["Category", "ProcCode"];
pub const FEE_UPDATE_PROMPT: [&str; 4] =
    ["No prompt, don't change fee", "No prompt, always change fee", "Prompt, when patient portion changes", "Prompt, always"];

/// The Treat' Plan - General page.
#[derive(Clone, Debug, Default)]
pub struct TreatPlanGeneral {
    pub discount_percent: String,
    pub discount_type: KeyPick,
    pub note: String,
    pub show_completed: bool,
    /// Hidden for a medical practice or clinic (still saved).
    pub show_completed_visible: bool,
    pub itemized: bool,
    pub save_signed: bool,
    /// Sort by tooth (else order entered).
    pub sort_tooth: bool,
    /// Random primary keys: the sort group is hidden and tooth order is forced.
    pub random_keys: bool,
    pub prompt_save: bool,
    /// The Insurance History codes, in INS_HIST order.
    pub ins_hist: Vec<String>,
}

/// The Frequency Limitations page.
#[derive(Clone, Debug, Default)]
pub struct TreatPlanFreqLimit {
    pub check_frequency: bool,
    /// The discount plan codes, in FREQ_CODES order.
    pub codes: Vec<String>,
}

/// The Chart - General page.
#[derive(Clone, Debug, Default)]
pub struct ChartGeneral {
    pub tooth_nomenclature: i64,
    pub medical: bool,
    pub auto_clear_entry: bool,
    pub problems_none: i64,
    pub problems_text: String,
    pub meds_none: i64,
    pub meds_text: String,
    pub allergies_none: i64,
    pub allergies_text: String,
    pub non_patient_warn: bool,
    pub medical_fee: bool,
    pub prov_color: bool,
    pub perio_skip_missing: bool,
    pub perio_implants: bool,
    pub icd10: bool,
    pub icd_default: String,
    pub med_stop_days: String,
    pub screenings_sheets: bool,
    pub proc_code_sort: i64,
    pub rx_clinic_selected: bool,
    pub clinics: bool,
    pub alert_radiology: bool,
    pub planned_prompt: bool,
    pub ortho_checkboxes: bool,
}

/// The Procedures page.
#[derive(Clone, Debug, Default)]
pub struct ChartProcedures {
    pub group_note_aggregate: bool,
    pub prompt_auto_note: bool,
    pub signature_digital: bool,
    pub note_concurrency_merge: bool,
    pub provider_sig_only: bool,
    pub allow_complete: bool,
    pub locking_allowed: bool,
    pub require_auto_codes: bool,
    pub backdate_estimates: bool,
    pub fee_update_prompt: i64,
    pub prov_changes_cp: bool,
    pub sigs_blocked: bool,
}

impl ChartGeneral {
    /// SetIcdLabels.
    pub fn icd_label(&self) -> String {
        format!("Default ICD-{} code for new procedures and when set complete", if self.icd10 { 10 } else { 9 })
    }
}

/// What the indicator and code pickers list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PickKind {
    Problems,
    Medications,
    Allergies,
    Icd9,
    Icd10,
}

impl Session {
    pub(super) fn prefs_fill_tp_chart(&mut self, w: &mut PrefsWindow) -> Result<()> {
        let pw = w.clone();
        let b = |n: &str| pw.bool(n);
        let medical = self.prefs_is_medical(&pw)?;
        let random = pw.raw("RandomPrimaryKeys") == "1";
        let neg: Vec<_> = self.prefs_def_rows(DefCat::AdjTypes, true)?.into_iter().filter(|d| d.2 == "-").map(|d| (d.0, d.1)).collect();
        let mut t = TreatPlanGeneral {
            discount_percent: g15(parse_double(pw.raw("TreatPlanDiscountPercent")).unwrap_or(0.0)),
            discount_type: KeyPick::new(neg),
            note: pw.raw("TreatmentPlanNote").into(),
            show_completed: b("TreatPlanShowCompleted"),
            show_completed_visible: !medical,
            itemized: b("TreatPlanItemized"),
            save_signed: b("TreatPlanSaveSignedToPdf"),
            sort_tooth: b("TreatPlanSortByTooth") || random,
            random_keys: random,
            prompt_save: b("TreatPlanPromptSave"),
            ins_hist: INS_HIST.iter().map(|(n, _)| pw.raw(n).to_string()).collect(),
        };
        self.prefs_set_def(&mut t.discount_type, pw.long("TreatPlanDiscountAdjustmentType"))?;
        w.tp = t;
        w.freq = TreatPlanFreqLimit {
            check_frequency: b("InsChecksFrequency"),
            codes: FREQ_CODES.iter().map(|(n, _)| pw.raw(n).to_string()).collect(),
        };
        let (prob, med, allergy) = (pw.long("ProblemsIndicateNone"), pw.long("MedicationsIndicateNone"), pw.long("AllergiesIndicateNone"));
        w.chart = ChartGeneral {
            tooth_nomenclature: sel(pw.long("UseInternationalToothNumbers"), TOOTH_NOMENCLATURE.len()),
            medical,
            auto_clear_entry: b("AutoResetTPEntryStatus"),
            problems_none: prob,
            problems_text: self.prefs_disease_name(prob)?,
            meds_none: med,
            meds_text: self.prefs_medication_description(med)?,
            allergies_none: allergy,
            allergies_text: self.prefs_allergy_description(allergy)?,
            non_patient_warn: b("ChartNonPatientWarn"),
            medical_fee: b("MedicalFeeUsedForNewProcs"),
            prov_color: b("UseProviderColorsInChart"),
            perio_skip_missing: b("PerioSkipMissingTeeth"),
            perio_implants: b("PerioTreatImplantsAsNotMissing"),
            icd10: pw.long("DxIcdVersion") != 9,
            icd_default: pw.raw("ICD9DefaultForNewProcs").into(),
            med_stop_days: pw.raw("MedDefaultStopDays").into(),
            screenings_sheets: b("ScreeningsUseSheets"),
            proc_code_sort: sel(pw.long("ProcCodeListSortOrder"), PROC_CODE_SORT.len()),
            rx_clinic_selected: b("ElectronicRxClinicUseSelected"),
            clinics: pw.clinics,
            alert_radiology: b("IsAlertRadiologyProcsEnabled"),
            planned_prompt: b("ShowPlannedAppointmentPrompt"),
            ortho_checkboxes: b("ChartOrthoTabAutomaticCheckboxes"),
        };
        w.procs = ChartProcedures {
            group_note_aggregate: b("ProcGroupNoteDoesAggregate"),
            prompt_auto_note: b("ProcPromptForAutoNote"),
            signature_digital: b("SignatureAllowDigital"),
            note_concurrency_merge: b("ProcNoteConcurrencyMerge"),
            provider_sig_only: b("NotesProviderSignatureOnly"),
            allow_complete: b("AllowSettingProcsComplete"),
            locking_allowed: b("ProcLockingIsAllowed"),
            require_auto_codes: b("ProcEditRequireAutoCodes"),
            backdate_estimates: b("ClaimProcsAllowedToBackdate"),
            fee_update_prompt: sel(pw.long("ProcFeeUpdatePrompt"), FEE_UPDATE_PROMPT.len()),
            prov_changes_cp: b("ProcProvChangesClaimProcWithClaim"),
            sigs_blocked: b("ProcNoteSigsBlockedAutoNoteIncomplete"),
        };
        Ok(())
    }

    /// Clinics.IsMedicalPracticeOrClinic for the selected clinic (headquarters here): the practice is medical only.
    fn prefs_is_medical(&mut self, w: &PrefsWindow) -> Result<bool> {
        Ok(w.bool("PracticeIsMedicalOnly"))
    }

    /// DiseaseDefs.GetName.
    fn prefs_disease_name(&mut self, num: i64) -> Result<String> {
        Ok(self.db.select_one::<DiseaseDef>(num)?.map(|d| d.disease_name).unwrap_or_default())
    }

    /// Medications.GetDescription: the name, with the generic's name in parentheses for a brand.
    pub(crate) fn prefs_medication_description(&mut self, num: i64) -> Result<String> {
        let Some(m) = self.db.select_one::<Medication>(num)? else { return Ok(String::new()) };
        if m.generic_num == m.medication_num {
            return Ok(m.med_name);
        }
        Ok(match self.db.select_one::<Medication>(m.generic_num)? {
            Some(g) => format!("{}({})", m.med_name, g.med_name),
            None => m.med_name,
        })
    }

    /// AllergyDefs.GetDescription (blank for none; 24.3 fails on a missing one, here it is blank too).
    fn prefs_allergy_description(&mut self, num: i64) -> Result<String> {
        if num == 0 {
            return Ok(String::new());
        }
        Ok(self.db.select_one::<AllergyDef>(num)?.map(|a| a.description).unwrap_or_default())
    }

    /// The rows the "..." pickers offer: (key, code or name, description). Problems, medications and allergies list
    /// what the selection windows list (problems and allergies without hidden ones, medications by name); ICD codes
    /// are searched by code or description (at most 500 rows).
    pub fn prefs_pick_rows(&mut self, kind: PickKind, search: &str) -> Result<Vec<(i64, String, String)>> {
        let like = format!("%{}%", search.trim());
        Ok(match kind {
            PickKind::Problems => self
                .db
                .select::<DiseaseDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?
                .into_iter()
                .map(|d| (d.disease_def_num, d.disease_name, d.icd10_code))
                .collect(),
            PickKind::Medications => {
                let meds = self.db.select::<Medication>("ORDER BY MedName", ())?;
                let mut rows = vec![];
                for m in &meds {
                    let generic = meds.iter().find(|g| g.medication_num == m.generic_num).map(|g| g.med_name.clone()).unwrap_or_default();
                    rows.push((m.medication_num, m.med_name.clone(), generic));
                }
                rows
            }
            PickKind::Allergies => self
                .db
                .select::<AllergyDef>("WHERE IsHidden = 0 ORDER BY Description", ())?
                .into_iter()
                .map(|a| (a.allergy_def_num, a.description, String::new()))
                .collect(),
            PickKind::Icd9 => self
                .db
                .select::<ICD9>("WHERE ICD9Code LIKE ? OR Description LIKE ? ORDER BY ICD9Code LIMIT 500", (like.clone(), like))?
                .into_iter()
                .map(|c| (c.icd9_num, c.icd9_code, c.description))
                .collect(),
            PickKind::Icd10 => self
                .db
                .select::<Icd10>("WHERE Icd10Code LIKE ? OR Description LIKE ? ORDER BY Icd10Code LIMIT 500", (like.clone(), like))?
                .into_iter()
                .map(|c| (c.icd10_num, c.icd10_code, c.description))
                .collect(),
        })
    }

    /// A picker's OK: fills the page's box as 24.3 does.
    pub fn prefs_picked(&mut self, w: &mut PrefsWindow, kind: PickKind, row: &(i64, String, String)) -> Result<()> {
        let c = &mut w.chart;
        match kind {
            PickKind::Problems => {
                c.problems_none = row.0;
                c.problems_text = row.1.clone();
            }
            PickKind::Medications => {
                c.meds_none = row.0;
                c.meds_text = self.prefs_medication_description(row.0)?;
            }
            PickKind::Allergies => {
                c.allergies_none = row.0;
                c.allergies_text = row.1.clone();
            }
            PickKind::Icd9 | PickKind::Icd10 => c.icd_default = row.1.clone(),
        }
        Ok(())
    }

    /// TreatPlans.GetNumsByNote: active and inactive plans whose note is the default note (line feeds alone).
    fn prefs_tp_nums_by_note(&mut self, note: &str) -> Result<Vec<i64>> {
        let rows = self.db.rows(
            "SELECT TreatPlanNum FROM treatplan WHERE REPLACE(Note,'\\r','')=? AND TPStatus IN (?,?)",
            (note.replace('\r', ""), TreatPlanStatus::Active.0, TreatPlanStatus::Inactive.0),
        )?;
        Ok(rows.iter().map(|r| r[0].as_i64()).collect())
    }

    /// Every procedure code, compared exactly (ProcedureCodes.GetContainsKey).
    fn prefs_proc_codes(&mut self) -> Result<std::collections::HashSet<String>> {
        Ok(self.db.rows("SELECT ProcCode FROM procedurecode", ())?.iter().map(|r| r[0].as_str()).collect())
    }
}

/// The sort radio buttons clicked: the restart notice when the choice differs from the saved one.
pub fn tp_sort_clicked(w: &mut PrefsWindow, tooth: bool) -> Option<&'static str> {
    w.tp.sort_tooth = tooth;
    (w.bool("TreatPlanSortByTooth") != tooth).then_some(super::account::RESTART_NOTICE)
}

/// "Allow estimates to be created for backdated completed procedures" checked: 24.3 asks for a password first.
pub const BACKDATE_PASSWORD: &str = "abracadabra";
/// The password box's answer (None: cancelled): whether the box stays checked, and the message to show.
pub fn backdate_password(w: &mut PrefsWindow, answer: Option<&str>) -> Option<&'static str> {
    match answer {
        None => {
            w.procs.backdate_estimates = false;
            None
        }
        Some(a) if a != BACKDATE_PASSWORD => {
            w.procs.backdate_estimates = false;
            Some("Wrong password")
        }
        Some(_) => None,
    }
}

pub const LOCKING_QUESTION: &str = "This option is not normally used, because all notes are already locked internally, and all changes to notes are viewable in the audit mode of the Chart module.  This option is only for offices that insist on locking each procedure and only allowing notes to be appended.  Using this option, there really is no way to unlock a procedure, regardless of security permission.  So locked procedures can instead be marked as invalid in the case of mistakes.  But it's a hassle to mark procedures invalid, and they also cause clutter.  This option can be turned off later, but locked procedures will remain locked.\r\n\r\nContinue anyway?";
pub const LOCKING_OFF_NOTICE: &str = "Turning off this option will not affect any procedures that are already locked or invalidated.";

/// UpdateProcCodesPref: every comma-separated code must exist; otherwise the label and the bad codes join the message
/// and the preference is left alone.
fn update_codes(sv: &mut Saver, codes: &std::collections::HashSet<String>, name: &str, text: &str, label: &str, err: &mut String) -> Result<bool> {
    let bad: Vec<String> = text.split(',').filter(|c| !c.is_empty() && !codes.contains(*c)).map(|c| format!("'{c}'")).collect();
    if !bad.is_empty() {
        err.push_str(&format!("\r\n  - {label}: {}", bad.join(",")));
        return Ok(false);
    }
    sv.string(name, text)
}

/// The question after invalid codes.
pub fn invalid_codes_question(err: &str) -> String {
    format!("Invalid Treat' Plan procedure codes were detected and should be corrected before saving. The following codes need to be fixed:\n{err}\n\nDo you want to save anyway?")
}

/// The question when the default note changes and plans still carry the old one.
pub fn tp_notes_question(count: usize) -> String {
    format!("Unsaved treatment plans found with default notes: {count}\r\nWould you like to change them now?")
}

/// SaveTreatPlanGeneral. Its two questions stop the save until answered (`answers`); with an answer the save runs again
/// from the start, writing nothing twice.
pub(super) fn save_treat_plan(sv: &mut Saver, w: &mut PrefsWindow) -> Result<bool> {
    let t = w.tp.clone();
    // float.TryParse, then the float widened to double (so 8.1 is stored as 8.10 on every save, as 24.3 does).
    let Some(percent) = parse_double(&t.discount_percent).map(|x| x as f32 as f64) else {
        return stop("Procedure discount percent is invalid. Please enter a valid number to continue.");
    };
    let old_note = sv.cur("TreatmentPlanNote");
    if old_note != t.note {
        let nums = sv.s.prefs_tp_nums_by_note(&old_note)?;
        if !nums.is_empty() {
            match w.answers.tp_notes {
                None => {
                    w.question = Some(SaveQuestion::TreatNotes(nums.len()));
                    return fail("");
                }
                Some(Ask3::Cancel) => {
                    w.answers.tp_notes = None;
                    return fail("");
                }
                Some(Ask3::Yes) => {
                    let list: Vec<String> = nums.iter().map(|n| n.to_string()).collect();
                    sv.s.db.execute(&format!("UPDATE treatplan SET Note=? WHERE TreatPlanNum IN ({})", list.join(",")), (t.note.clone(),))?;
                }
                Some(Ask3::No) => {}
            }
        }
    }
    let mut c = false;
    if t.discount_type.sel.is_some() {
        c |= sv.long("TreatPlanDiscountAdjustmentType", t.discount_type.get())?;
    }
    c |= sv.string("TreatmentPlanNote", &t.note)?;
    c |= sv.bool("TreatPlanShowCompleted", t.show_completed)?;
    c |= sv.double("TreatPlanDiscountPercent", percent)?;
    c |= sv.bool("TreatPlanItemized", t.itemized)?;
    c |= sv.bool("TreatPlanSaveSignedToPdf", t.save_signed)?;
    c |= sv.bool("TreatPlanSortByTooth", t.sort_tooth || t.random_keys)?;
    c |= sv.bool("TreatPlanPromptSave", t.prompt_save)?;
    let codes = sv.s.prefs_proc_codes()?;
    let mut err = String::new();
    for ((name, label), text) in INS_HIST.iter().zip(&t.ins_hist) {
        c |= update_codes(sv, &codes, name, text, label, &mut err)?;
    }
    w.changed |= c;
    if !err.is_empty() {
        match w.answers.tp_codes {
            None => {
                w.question = Some(SaveQuestion::TreatCodes(err));
                return fail("");
            }
            Some(false) => {
                w.answers.tp_codes = None;
                return fail("");
            }
            Some(true) => {}
        }
    }
    Ok(c)
}

/// SaveTreatPlanFreqLimit.
pub(super) fn save_freq_limit(sv: &mut Saver, w: &mut PrefsWindow) -> Result<bool> {
    let f = w.freq.clone();
    let mut c = sv.bool("InsChecksFrequency", f.check_frequency)?;
    let codes = sv.s.prefs_proc_codes()?;
    let mut err = String::new();
    for ((name, label), text) in FREQ_CODES.iter().zip(&f.codes) {
        c |= update_codes(sv, &codes, name, text, label, &mut err)?;
    }
    w.changed |= c;
    if !err.is_empty() {
        match w.answers.freq_codes {
            None => {
                w.question = Some(SaveQuestion::FreqCodes(err));
                return fail("");
            }
            Some(false) => {
                w.answers.freq_codes = None;
                return fail("");
            }
            Some(true) => {}
        }
    }
    Ok(c)
}

/// SaveChartGeneral.
pub(super) fn save_chart_general(sv: &mut Saver, a: &ChartGeneral) -> Result<bool> {
    let Some(days) = conv_int(&a.med_stop_days) else {
        return stop("Days until medication order stop date entered was is invalid. Please enter a valid number to continue.");
    };
    if days < 0 {
        return stop("Days until medication order stop date cannot be a negative number.");
    }
    let mut c = false;
    c |= sv.bool("AutoResetTPEntryStatus", a.auto_clear_entry)?;
    c |= sv.long("ProblemsIndicateNone", a.problems_none)?;
    c |= sv.long("MedicationsIndicateNone", a.meds_none)?;
    c |= sv.long("AllergiesIndicateNone", a.allergies_none)?;
    c |= sv.long("UseInternationalToothNumbers", a.tooth_nomenclature)?;
    c |= sv.bool("MedicalFeeUsedForNewProcs", a.medical_fee)?;
    c |= sv.long("DxIcdVersion", if a.icd10 { 10 } else { 9 })?;
    c |= sv.string("ICD9DefaultForNewProcs", &a.icd_default)?;
    c |= sv.bool("ChartNonPatientWarn", a.non_patient_warn)?;
    c |= sv.long("MedDefaultStopDays", days as i64)?;
    c |= sv.bool("UseProviderColorsInChart", a.prov_color)?;
    c |= sv.bool("PerioSkipMissingTeeth", a.perio_skip_missing)?;
    c |= sv.bool("PerioTreatImplantsAsNotMissing", a.perio_implants)?;
    c |= sv.bool("ScreeningsUseSheets", a.screenings_sheets)?;
    c |= sv.long("ProcCodeListSortOrder", a.proc_code_sort)?;
    c |= sv.bool("ElectronicRxClinicUseSelected", a.rx_clinic_selected)?;
    c |= sv.bool("IsAlertRadiologyProcsEnabled", a.alert_radiology)?;
    c |= sv.bool("ShowPlannedAppointmentPrompt", a.planned_prompt)?;
    c |= sv.bool("ChartOrthoTabAutomaticCheckboxes", a.ortho_checkboxes)?;
    Ok(c)
}

/// SaveChartProcedures.
pub(super) fn save_chart_procedures(sv: &mut Saver, a: &ChartProcedures) -> Result<bool> {
    let mut c = false;
    c |= sv.bool("ProcGroupNoteDoesAggregate", a.group_note_aggregate)?;
    c |= sv.bool("SignatureAllowDigital", a.signature_digital)?;
    c |= sv.bool("ProcNoteConcurrencyMerge", a.note_concurrency_merge)?;
    c |= sv.bool("NotesProviderSignatureOnly", a.provider_sig_only)?;
    c |= sv.bool("ProcPromptForAutoNote", a.prompt_auto_note)?;
    c |= sv.bool("AllowSettingProcsComplete", a.allow_complete)?;
    c |= sv.bool("ProcLockingIsAllowed", a.locking_allowed)?;
    c |= sv.bool("ProcEditRequireAutoCodes", a.require_auto_codes)?;
    c |= sv.bool("ClaimProcsAllowedToBackdate", a.backdate_estimates)?;
    c |= sv.long("ProcFeeUpdatePrompt", a.fee_update_prompt)?;
    c |= sv.bool("ProcProvChangesClaimProcWithClaim", a.prov_changes_cp)?;
    c |= sv.bool("ProcNoteSigsBlockedAutoNoteIncomplete", a.sigs_blocked)?;
    Ok(c)
}
