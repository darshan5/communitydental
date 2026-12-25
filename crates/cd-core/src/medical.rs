//! The patient's medical window (FormMedical): Medical Info (premedicate, med urgent, medical summary, complete history,
//! service notes, current meds documented), Problems, Medications, Allergies and Vital Signs, with the medication window
//! (FormMedPat), the problem picker (FormDiseaseDefs in selection mode), the problem window (FrmDiseaseEdit) and the
//! allergy window (FormAllergyEdit), writing what 24.3 writes, with its logs.
//!
//! The Family Health History and Tobacco Use tabs only show when the EHR feature is on (24.3 removes them otherwise);
//! they are not built.
use crate::format::short_date;
use crate::grid::{cells, Grid};
use crate::{fail, security_log, Result, Session};
use cd_model::table::MIN_DATE;
use cd_model::*;
use chrono::{Datelike, NaiveDate, Timelike};

/// The tabs, in 24.3's order (the EHR-only Family Health History and Tobacco Use tabs left out, as 24.3 removes them
/// when the EHR feature is off).
pub const TABS: [(&str, &str); 5] =
    [("tabMedical", "Medical Info"), ("tabProblems", "Problems"), ("tabMedications", "Medications"), ("tabAllergies", "Allergies"), ("tabVitalSigns", "Vital Signs")];

/// SNOMED codes 24.3 stores for SnomedProblemTypes, in its order.
pub const SNOMED_PROBLEM_TYPES: [(&str, &str); 7] = [
    ("Problem", "55607006"),
    ("Finding", "404684003"),
    ("Complaint", "409586006"),
    ("Diagnosis", "282291009"),
    ("Condition", "64572001"),
    ("FunctionalLimitation", "248536006"),
    ("Symptom", "418799008"),
];
pub const PROBLEM_STATUS: [&str; 3] = ["Active", "Resolved", "Inactive"];
pub const FUNCTIONAL_STATUS: [&str; 5] = ["Problem", "CognitiveResult", "CognitiveProblem", "FunctionalResult", "FunctionalProblem"];

/// The SNOMED code for "Document current medications".
const MEDS_DOCUMENTED_CODE: &str = "428191000124101";

#[derive(Clone, Debug, Default)]
pub struct Medical {
    pub patient: Patient,
    patient_old: Patient,
    pub note: PatientNote,
    note_old: PatientNote,
    /// Selected tab, an index into TABS.
    pub tab: usize,
    pub premed: bool,
    pub med_urg_note: String,
    pub medical: String,
    pub medical_comp: String,
    pub service: String,
    pub docs_yes: bool,
    pub docs_no: bool,
    meas_event_num: i64,
    not_perf_num: i64,
    pub show_discontinued: bool,
    pub show_inactive_problems: bool,
    pub show_inactive_allergies: bool,
    pub meds: Vec<MedicationPat>,
    pub problems: Vec<Disease>,
    pub allergies: Vec<Allergy>,
    pub vitals: Vec<Vitalsign>,
    pub meds_grid: Grid,
    pub problems_grid: Grid,
    pub allergies_grid: Grid,
    pub vitals_grid: Grid,
    ehr: bool,
}

/// The medication window (FormMedPat).
#[derive(Clone, Debug, Default)]
pub struct MedPatEdit {
    pub med_pat: MedicationPat,
    pub is_new: bool,
    pub med_name: String,
    pub generic_name: String,
    pub generic_notes: String,
    /// False for a medication order from eRx (MedicationNum 0): the generic boxes are hidden.
    pub has_medication: bool,
    pub rx_norm: String,
    pub pat_note_label: String,
    /// "none", then the providers (GetLongDesc); the index chosen.
    pub providers: Vec<(i64, String)>,
    pub prov_index: usize,
    pub prov_enabled: bool,
    pub pat_note: String,
    pub date_start: String,
    pub date_stop: String,
    pub can_edit: bool,
}

/// The problem window (FrmDiseaseEdit).
#[derive(Clone, Debug, Default)]
pub struct DiseaseEdit {
    pub disease: Disease,
    pub problem: String,
    pub snomed: String,
    pub icd9: String,
    pub icd10: String,
    pub status: usize,
    pub note: String,
    pub date_start: String,
    pub date_stop: String,
    pub snomed_type: usize,
    pub functional: usize,
    pub can_edit: bool,
}

/// The allergy window (FormAllergyEdit).
#[derive(Clone, Debug, Default)]
pub struct AllergyEdit {
    pub allergy: Allergy,
    pub is_new: bool,
    pub defs: Vec<AllergyDef>,
    pub def_index: usize,
    pub reaction: String,
    pub snomed_reaction: Option<(String, String)>,
    pub date: String,
    pub active: bool,
    pub can_edit: bool,
}

/// A problem definition in the picker, with its LightCyan color when the patient has it as an active problem.
#[derive(Clone, Debug, Default)]
pub struct DiseasePick {
    pub defs: Vec<DiseaseDef>,
    pub grid: Grid,
}

fn ehr_on(s: &mut Session) -> Result<bool> {
    Ok(s.db.pref("ShowFeatureEhr")?.is_some_and(|v| v.trim() == "1"))
}

/// .NET's float.ToString("n1"): one decimal, thousands separators.
fn n1(x: f32) -> String {
    let v = format!("{:.1}", x as f64);
    let (int, frac) = v.split_once('.').unwrap_or((&v, "0"));
    let neg = int.starts_with('-');
    let digits: Vec<char> = int.trim_start_matches('-').chars().collect();
    let mut out = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*c);
    }
    format!("{}{}.{}", if neg { "-" } else { "" }, out, frac)
}

/// float.ToString() for the heights and weights 24.3 shows ("68", "150.5").
fn float_text(x: f32) -> String {
    format!("{}", x)
}

/// The text an ODtextBox (a RichTextBox) gives back: its line breaks are bare line feeds, so a note saved from it
/// loses the carriage returns.
fn rich_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// ValidDate.IsValid: blank, or a date between 1880 and 2100 (all-digit entries of 4, 6 or 8 digits read as MMdd,
/// MMddyy, MMddyyyy).
fn valid_date(text: &str) -> std::result::Result<Option<NaiveDate>, ()> {
    let t = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let mut t = t.to_string();
    if t.chars().all(|c| c.is_ascii_digit()) {
        t = match t.len() {
            4 => format!("{}/{}", &t[..2], &t[2..]),
            6 => format!("{}/{}/{}", &t[..2], &t[2..4], &t[4..]),
            8 => format!("{}/{}/{}", &t[..2], &t[2..4], &t[4..]),
            _ => t,
        };
    }
    match crate::patient_select::pin_date(&t) {
        Some(d) if (1880..=2100).contains(&d.year()) => Ok(Some(d)),
        _ => Err(()),
    }
}

fn date_ok(text: &str) -> bool {
    valid_date(text).is_ok()
}

/// PIn.Date of the box's text (ValidDate has already rewritten it as a short date).
fn date_in(text: &str) -> NaiveDate {
    valid_date(text).ok().flatten().unwrap_or(MIN_DATE)
}

impl Session {
    fn medication(&mut self, num: i64) -> Result<Option<Medication>> {
        Ok(self.db.select_one::<Medication>(num)?)
    }

    /// Medications.GetGeneric: the medication's generic.
    fn medication_generic(&mut self, num: i64) -> Result<Option<Medication>> {
        let Some(m) = self.medication(num)? else { return Ok(None) };
        self.medication(m.generic_num)
    }

    fn rx_norm_desc(&mut self, rx_cui: i64) -> Result<String> {
        let rows = self.db.rows("SELECT Description FROM rxnorm WHERE MmslCode='' AND RxCui=?", (rx_cui.to_string(),))?;
        Ok(rows.first().map(|r| r[0].as_str().to_string()).unwrap_or_default())
    }

    fn disease_def(&mut self, num: i64) -> Result<Option<DiseaseDef>> {
        Ok(self.db.select_one::<DiseaseDef>(num)?)
    }

    fn disease_name(&mut self, num: i64) -> Result<String> {
        Ok(self.disease_def(num)?.map(|d| d.disease_name).unwrap_or_default())
    }

    fn allergy_def_description(&mut self, num: i64) -> Result<String> {
        if num == 0 {
            return Ok(String::new());
        }
        Ok(self.db.select_one::<AllergyDef>(num)?.map(|d| d.description).unwrap_or_default())
    }

    /// FormMedical_Load: the "viewed" log entry, the patient's note row (made if missing), the boxes and the grids.
    /// `tab` is the tab name the Chart's row gave ("tabMedical", "tabProblems" and so on).
    pub fn medical_open(&mut self, pat_num: i64, tab: &str) -> Result<Medical> {
        if self.db.select_one::<Patient>(pat_num)?.is_none() {
            return fail("The patient no longer exists.");
        }
        security_log::write(&mut self.db, &self.user, EnumPermType::MedicalInfoViewed, pat_num, "Patient medical information viewed", 0)?;
        self.medical_load(pat_num, tab)
    }

    /// The window's state as its load fills it, without the "viewed" log entry.
    pub fn medical_load(&mut self, pat_num: i64, tab: &str) -> Result<Medical> {
        let Some(patient) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        self.patient_note_rows(patient.pat_num, patient.guarantor)?;
        let note = self.db.select::<PatientNote>("WHERE PatNum = ?", (pat_num,))?.into_iter().next().unwrap_or_default();
        let ehr = ehr_on(self)?;
        let mut m = Medical {
            premed: patient.premed,
            med_urg_note: rich_text(&patient.med_urg_note),
            medical: rich_text(&note.medical),
            medical_comp: rich_text(&note.medical_comp),
            service: rich_text(&note.service),
            // The designer checks Yes, so a Save records "current meds documented" unless No is chosen.
            docs_yes: true,
            patient_old: patient.clone(),
            patient,
            note_old: note.clone(),
            note,
            ehr,
            ..Default::default()
        };
        self.medical_fill_meds(&mut m)?;
        self.medical_fill_problems(&mut m)?;
        self.medical_fill_allergies(&mut m)?;
        self.medical_fill_vitals(&mut m)?;
        let today = self.today();
        let events = self.db.select::<EhrMeasureEvent>("WHERE (EventType = ?) AND PatNum = ? ORDER BY DateTEvent", (EhrMeasureEventType::CurrentMedsDocumented.0, pat_num))?;
        if let Some(e) = events.iter().find(|e| e.date_t_event.date() == today) {
            m.docs_yes = true;
            m.meas_event_num = e.ehr_measure_event_num;
        }
        let not_perf = self.db.select::<EhrNotPerformed>("WHERE PatNum = ? ORDER BY DateEntry", (pat_num,))?;
        if let Some(n) = not_perf.iter().filter(|n| n.code_value == MEDS_DOCUMENTED_CODE).find(|n| n.date_entry == today) {
            m.docs_no = !m.docs_yes;
            m.not_perf_num = n.ehr_not_performed_num;
        }
        m.tab = TABS.iter().position(|t| t.0 == tab).unwrap_or(0);
        Ok(m)
    }

    /// FillMeds: Medication (with the generic in parentheses for a brand), Notes (the generic's), Notes for Patient,
    /// Status, Source.
    pub fn medical_fill_meds(&mut self, m: &mut Medical) -> Result<()> {
        let mut sql = String::from("WHERE PatNum = ?");
        if !m.show_discontinued {
            sql += " AND (DateStop < '1880-01-01' OR DateStop >= CURDATE())";
        }
        m.meds = self.db.select::<MedicationPat>(&sql, (m.patient.pat_num,))?;
        let today = self.today();
        let mut g = Grid::new("", &[("Medication", 200.0), ("Notes", 100.0), ("Notes for Patient", 100.0), ("Status", 45.0), ("Source", 60.0)]);
        for mp in m.meds.clone() {
            let (name, notes) = if mp.medication_num == 0 {
                (mp.med_descript.clone(), String::new())
            } else {
                let generic = self.medication_generic(mp.medication_num)?.unwrap_or_default();
                let mut name = self.medication(mp.medication_num)?.map(|x| x.med_name).unwrap_or_default();
                if generic.medication_num != mp.medication_num {
                    name += &format!(" ({})", generic.med_name);
                }
                (name, generic.notes)
            };
            let active = mp.date_stop.year() < 1880 || mp.date_stop >= today;
            let source = erx_source(&mp.erx_guid);
            g.add(cells([name, notes, mp.pat_note.clone(), if active { "Active".into() } else { "Inactive".into() }, source.to_string()]));
        }
        m.meds_grid = g;
        Ok(())
    }

    /// FillProblems: Name, Patient Note, Status. Active and resolved problems unless the inactive ones are shown too.
    pub fn medical_fill_problems(&mut self, m: &mut Medical) -> Result<()> {
        let mut sql = String::from("WHERE PatNum = ?");
        if !m.show_inactive_problems {
            sql += " AND (ProbStatus=0 OR ProbStatus=1)";
        }
        m.problems = self.db.select::<Disease>(&sql, (m.patient.pat_num,))?;
        let mut g = Grid::new("", &[("Name", 200.0), ("Patient Note", 450.0), ("Status", 40.0)]);
        for d in m.problems.clone() {
            let name = self.disease_name(d.disease_def_num)?;
            g.add(cells([name, d.pat_note.clone(), d.prob_status.name().to_string()]));
        }
        m.problems_grid = g;
        Ok(())
    }

    /// FillAllergies: Allergy ("MISSING ALLERGY" without its definition), Reaction (with the date of the reaction),
    /// Status.
    pub fn medical_fill_allergies(&mut self, m: &mut Medical) -> Result<()> {
        let mut sql = String::from("WHERE PatNum = ?");
        if !m.show_inactive_allergies {
            sql += " AND StatusIsActive<>0";
        }
        m.allergies = self.db.select::<Allergy>(&sql, (m.patient.pat_num,))?;
        let mut g = Grid::new("", &[("Allergy", 150.0), ("Reaction", 500.0), ("Status", 40.0)]);
        for a in m.allergies.clone() {
            let desc = self.db.select_one::<AllergyDef>(a.allergy_def_num)?.map(|d| d.description).unwrap_or_else(|| "MISSING ALLERGY".into());
            let reaction = if a.date_adverse_reaction.year() < 1800 { a.reaction.clone() } else { format!("{} {}", a.reaction, a.date_adverse_reaction.format("%-m/%-d/%Y")) };
            g.add(cells([desc, reaction, if a.status_is_active { "Active".into() } else { "Inactive".into() }]));
        }
        m.allergies_grid = g;
        Ok(())
    }

    /// FillVitalSigns: by date taken.
    pub fn medical_fill_vitals(&mut self, m: &mut Medical) -> Result<()> {
        m.vitals = self.db.select::<Vitalsign>("WHERE PatNum = ? ORDER BY DateTaken", (m.patient.pat_num,))?;
        let mut g = Grid::new("", &[("Date", 80.0), ("Pulse", 55.0), ("Height", 55.0), ("Weight", 55.0), ("BP", 55.0), ("BMI", 55.0), ("Documentation for Followup or Ineligible", 150.0)]);
        for v in &m.vitals {
            let bp = if v.bp_systolic != 0 || v.bp_diastolic != 0 { format!("{}/{}", v.bp_systolic, v.bp_diastolic) } else { String::new() };
            let bmi = if v.weight == 0.0 || v.height == 0.0 { 0.0 } else { (v.weight * 703.0) / (v.height * v.height) };
            g.add(cells([
                v.date_taken.format("%-m/%-d/%Y").to_string(),
                format!("{} bpm", v.pulse),
                if v.height == 0.0 { String::new() } else { format!("{} in.", float_text(v.height)) },
                if v.weight == 0.0 { String::new() } else { format!("{} lbs.", float_text(v.weight)) },
                bp,
                if bmi != 0.0 { n1(bmi) } else { String::new() },
                v.documentation.clone(),
            ]));
        }
        m.vitals_grid = g;
        Ok(())
    }

    /// butSave_Click: the patient's smoking status, premedicate and medical urgent note; the note's medical summary,
    /// service notes and complete history; a "current meds documented" event when Yes is chosen and none was made today.
    ///
    /// With the EHR feature off, 24.3's smoking status box is empty, so its SelectedIndex is -1 and Save stores
    /// ((SmokingSnoMed)(-2)).ToString().Substring(1), which is "2". This is kept.
    pub fn medical_save(&mut self, m: &mut Medical) -> Result<()> {
        if m.docs_no && m.not_perf_num == 0 {
            return fail("Choosing No for Current Meds Documented opens the EHR's not performed window, which is not built yet in this program.");
        }
        let mut p = m.patient.clone();
        if !m.ehr {
            p.smoking_sno_med = "2".into();
        }
        p.premed = m.premed;
        p.med_urg_note = m.med_urg_note.clone();
        self.db.update(&p, &m.patient_old)?;
        let mut n = m.note.clone();
        n.medical = m.medical.clone();
        n.service = m.service.clone();
        n.medical_comp = m.medical_comp.clone();
        // PatientNotes.Update: the crud's whole-row update (FamFinancial, SecDateTEntry and SecDateTEdit left out), so a
        // note row made just now loses its NULLs. Then the guarantor's FamFinancial is written back as it was read,
        // which changes nothing.
        self.db.execute(
            "UPDATE patientnote SET ApptPhone=?,Medical=?,Service=?,MedicalComp=?,Treatment=?,ICEName=?,ICEPhone=? WHERE PatNum=?",
            (cd_db::scrub(&n.appt_phone), cd_db::clean_note(&n.medical), cd_db::clean_note(&n.service), cd_db::clean_note(&n.medical_comp), cd_db::clean_note(&n.treatment), n.ice_name.clone(), n.ice_phone.clone(), n.pat_num),
        )?;
        self.db.execute(
            "UPDATE patientnote SET OrthoMonthsTreatOverride=?,DateOrthoPlacementOverride=?,Consent=?,UserNumOrthoLocked=?,Pronoun=? WHERE PatNum=?",
            (n.ortho_months_treat_override, n.date_ortho_placement_override.format("%Y-%m-%d").to_string(), n.consent.0, n.user_num_ortho_locked, n.pronoun.0, n.pat_num),
        )?;
        if m.docs_yes && m.meas_event_num == 0 {
            // DateTime.Now: this computer's clock.
            let now = chrono::Local::now().naive_local().with_nanosecond(0).unwrap_or_default();
            let mut e = EhrMeasureEvent {
                pat_num: p.pat_num,
                date_t_event: now,
                event_type: EhrMeasureEventType::CurrentMedsDocumented,
                code_value_event: MEDS_DOCUMENTED_CODE.into(),
                code_system_event: "SNOMEDCT".into(),
                ..Default::default()
            };
            self.db.insert(&mut e)?;
        }
        if m.docs_no && m.not_perf_num > 0 && m.meas_event_num > 0 {
            self.db.execute("DELETE FROM ehrmeasureevent WHERE EhrMeasureEventNum = ?", (m.meas_event_num,))?;
        }
        m.patient = p.clone();
        m.patient_old = p;
        m.note_old = n.clone();
        m.note = n;
        Ok(())
    }

    // ---------------------------------------------------------------- Medications

    /// Add Medication: the PatMedicationListEdit permission, then (after the medication is picked) a new medication
    /// window for it.
    pub fn medpat_new(&mut self, pat_num: i64, medication_num: i64) -> Result<MedPatEdit> {
        self.require(EnumPermType::PatMedicationListEdit)?;
        let rx_cui = self.medication(medication_num)?.map(|x| x.rx_cui).unwrap_or(0);
        let mp = MedicationPat { pat_num, medication_num, rx_cui, ..Default::default() };
        self.medpat_load(mp, true)
    }

    /// A double-click in the medications grid.
    pub fn medpat_open(&mut self, mp: &MedicationPat) -> Result<MedPatEdit> {
        self.medpat_load(mp.clone(), false)
    }

    fn medpat_load(&mut self, mp: MedicationPat, is_new: bool) -> Result<MedPatEdit> {
        let ehr = ehr_on(self)?;
        let mut e = MedPatEdit {
            is_new,
            pat_note_label: if ehr { "Count, Instructions, and Refills".into() } else { "Notes for this Patient".into() },
            rx_norm: self.rx_norm_desc(mp.rx_cui)?,
            prov_enabled: !mp.is_cpoe,
            pat_note: rich_text(&mp.pat_note),
            date_start: if mp.date_start.year() > 1880 { short_date(mp.date_start) } else { String::new() },
            date_stop: if mp.date_stop.year() > 1880 { short_date(mp.date_stop) } else { String::new() },
            can_edit: self.has_permission(EnumPermType::PatMedicationListEdit)?,
            ..Default::default()
        };
        if mp.medication_num == 0 {
            e.med_name = mp.med_descript.clone();
        } else {
            e.has_medication = true;
            e.med_name = self.medication(mp.medication_num)?.map(|x| x.med_name).unwrap_or_default();
            let g = self.medication_generic(mp.medication_num)?.unwrap_or_default();
            e.generic_name = g.med_name;
            e.generic_notes = g.notes;
        }
        e.providers.push((0, "none".into()));
        // Providers.GetDeepCopy(true): the cache's order (by ItemOrder only when dental schools are hidden), not hidden
        // or deleted.
        let hide_schools = self.db.pref("EasyHideDentalSchools")?.as_deref() == Some("1");
        let provs = self.db.select::<Provider>(if hide_schools { "ORDER BY ItemOrder" } else { "" }, ())?;
        for p in provs.iter().filter(|p| !p.is_hidden && p.prov_status != ProviderStatus::Deleted) {
            e.providers.push((p.prov_num, crate::report_monthly::long_desc(p, hide_schools)));
        }
        e.prov_index = if mp.prov_num == 0 { 0 } else { e.providers.iter().position(|x| x.0 == mp.prov_num).unwrap_or(usize::MAX) };
        e.med_pat = mp;
        Ok(e)
    }

    fn medpat_log_name(&mut self, mp: &MedicationPat) -> Result<String> {
        if mp.medication_num == 0 {
            return Ok(mp.med_descript.clone());
        }
        Ok(self.medication(mp.medication_num)?.map(|x| x.med_name).unwrap_or_default())
    }

    /// Save in the medication window.
    pub fn medpat_save(&mut self, e: &mut MedPatEdit) -> Result<()> {
        if !date_ok(&e.date_start) || !date_ok(&e.date_stop) {
            return fail("Please fix data entry errors first.");
        }
        let mut mp = e.med_pat.clone();
        if e.prov_index == 0 {
            mp.prov_num = 0;
        } else if let Some(p) = e.providers.get(e.prov_index) {
            mp.prov_num = p.0;
        }
        mp.pat_note = e.pat_note.clone();
        mp.date_start = date_in(&e.date_start);
        mp.date_stop = date_in(&e.date_stop);
        let name = self.medpat_log_name(&mp)?;
        if e.is_new {
            self.db.insert(&mut mp)?;
            security_log::write(&mut self.db, &self.user, EnumPermType::PatMedicationListEdit, mp.pat_num, &format!("{name} added"), 0)?;
        } else {
            self.db.update(&mp, &e.med_pat)?;
            security_log::write(&mut self.db, &self.user, EnumPermType::PatMedicationListEdit, mp.pat_num, &format!("{name} edited"), 0)?;
        }
        e.med_pat = mp;
        Ok(())
    }

    /// Remove (after "Remove this medication from this patient?  Patient notes will be lost."). A new one just closes.
    pub fn medpat_remove(&mut self, e: &MedPatEdit) -> Result<()> {
        if e.is_new {
            return Ok(());
        }
        self.db.execute("DELETE FROM medicationpat WHERE MedicationPatNum = ?", (e.med_pat.medication_pat_num,))?;
        let name = self.medpat_log_name(&e.med_pat)?;
        security_log::write(&mut self.db, &self.user, EnumPermType::PatMedicationListEdit, e.med_pat.pat_num, &format!("{name} deleted"), 0)?;
        Ok(())
    }

    // ---------------------------------------------------------------- Problems

    /// Add Problem: the PatProblemListEdit permission, then the problem picker (FormDiseaseDefs in multi-selection mode):
    /// DiseaseDefs.FixItemOrders (with the Diseases signal when it renumbered), then the visible definitions by order,
    /// the patient's active problems in LightCyan.
    pub fn disease_pick_open(&mut self, m: &Medical) -> Result<DiseasePick> {
        self.require(EnumPermType::PatProblemListEdit)?;
        let mut all = self.db.select::<DiseaseDef>("", ())?;
        all.sort_by(|a, b| a.item_order.cmp(&b.item_order).then(a.disease_def_num.cmp(&b.disease_def_num)));
        let mut changed = false;
        for (i, d) in all.iter_mut().enumerate() {
            if d.item_order == i as i32 {
                continue;
            }
            let old = d.clone();
            d.item_order = i as i32;
            self.db.update(d, &old)?;
            changed = true;
        }
        if changed {
            let mut sig = Signalod { i_type: InvalidType::Diseases, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        let colored: Vec<i64> = m.problems.iter().filter(|d| d.prob_status == ProblemStatus::Active).map(|d| d.disease_def_num).collect();
        let defs: Vec<DiseaseDef> = all.into_iter().filter(|d| !d.is_hidden).collect();
        let mut g = Grid::new("", &[("ICD-9", 50.0), ("ICD-10", 50.0), ("SNOMED CT", 100.0), ("Description", 250.0)]);
        for d in &defs {
            let r = g.add(cells([d.icd9_code.clone(), d.icd10_code.clone(), d.snomed_code.clone(), d.disease_name.clone()]));
            r.key = d.disease_def_num;
            if colored.contains(&d.disease_def_num) {
                r.back_color = Some(0xE0FFFF);
            }
        }
        Ok(DiseasePick { defs, grid: g })
    }

    /// OK in the picker with these definitions: a problem for each, with its log entry.
    pub fn problems_add(&mut self, m: &mut Medical, def_nums: &[i64]) -> Result<()> {
        if def_nums.is_empty() {
            return fail("Please select an item first.");
        }
        for &n in def_nums {
            let mut d = Disease { pat_num: m.patient.pat_num, disease_def_num: n, ..Default::default() };
            self.db.insert(&mut d)?;
            let name = self.disease_name(n)?;
            security_log::write(&mut self.db, &self.user, EnumPermType::PatProblemListEdit, m.patient.pat_num, &format!("{name} added"), 0)?;
        }
        self.medical_fill_problems(m)
    }

    /// A double-click in the problems grid: the problem window ("Invalid disease..." without its definition).
    pub fn disease_open(&mut self, d: &Disease) -> Result<DiseaseEdit> {
        let Some(def) = self.disease_def(d.disease_def_num)? else {
            return fail("Invalid disease.  Please run database maintenance method DiseaseWithInvalidDiseaseDef");
        };
        let code = |s: &mut Session, sql: &str, c: &str| -> Result<String> {
            if c.is_empty() {
                return Ok(String::new());
            }
            let r = s.db.rows(sql, (c.to_string(),))?;
            Ok(r.first().map(|x| x[0].as_str().to_string()).unwrap_or_default())
        };
        let snomed = code(self, "SELECT CONCAT(CONCAT(SnomedCode,'-'),Description) FROM snomed WHERE SnomedCode=?", &def.snomed_code)?;
        let icd9 = code(self, "SELECT CONCAT(ICD9Code,'-',Description) FROM icd9 WHERE ICD9Code=? LIMIT 1", &def.icd9_code)?;
        let icd10 = code(self, "SELECT CONCAT(Icd10Code,'-',Description) FROM icd10 WHERE Icd10Code=? LIMIT 1", &def.icd10_code)?;
        let snomed_type = SNOMED_PROBLEM_TYPES.iter().skip(1).position(|t| t.1 == d.snomed_problem_type).map(|i| i + 1).unwrap_or(0);
        Ok(DiseaseEdit {
            problem: def.disease_name.clone(),
            snomed: if snomed.is_empty() { def.snomed_code.clone() } else { snomed },
            icd9: if icd9.is_empty() { def.icd9_code.clone() } else { icd9 },
            icd10: if icd10.is_empty() { def.icd10_code.clone() } else { icd10 },
            status: d.prob_status.0 as usize,
            note: d.pat_note.clone(),
            date_start: if d.date_start.year() > 1880 { short_date(d.date_start) } else { String::new() },
            date_stop: if d.date_stop.year() > 1880 { short_date(d.date_stop) } else { String::new() },
            snomed_type,
            functional: d.function_status.0 as usize,
            can_edit: self.has_permission(EnumPermType::PatProblemListEdit)?,
            disease: d.clone(),
        })
    }

    /// Pregnancy vital sign exams that use this problem (Vitalsigns.GetListFromPregDiseaseNum).
    fn preg_vitals(&mut self, disease_num: i64) -> Result<Vec<Vitalsign>> {
        Ok(self.db.select::<Vitalsign>("WHERE PregDiseaseNum = ?", (disease_num,))?)
    }

    /// Save in the problem window (Diseases.SetDiseaseFields, VerifyCanUpdate, Update, the log entry).
    pub fn disease_save(&mut self, e: &mut DiseaseEdit) -> Result<()> {
        if !date_ok(&e.date_start) || !date_ok(&e.date_stop) {
            return fail("Please fix date.");
        }
        let mut d = e.disease.clone();
        d.date_start = date_in(&e.date_start);
        d.date_stop = date_in(&e.date_stop);
        d.prob_status = ProblemStatus(e.status as i64);
        d.pat_note = e.note.clone();
        d.function_status = FunctionalStatus(e.functional as i64);
        d.snomed_problem_type = SNOMED_PROBLEM_TYPES[e.snomed_type.min(6)].1.into();
        let vitals = self.preg_vitals(d.disease_num)?;
        let dates: String = vitals
            .iter()
            .filter(|v| v.date_taken < d.date_start || (d.date_stop.year() > 1880 && v.date_taken > d.date_stop))
            .map(|v| format!("\r\n{}", v.date_taken.format("%-m/%-d/%Y")))
            .collect();
        if !dates.is_empty() {
            return fail(format!(
                "This problem is attached to 1 or more vital sign exams as a pregnancy diagnosis with dates:{dates}\r\nNot allowed to change the active dates of the diagnosis to be outside the dates of the exam(s).  You must first remove the diagnosis from the vital sign exam(s)."
            ));
        }
        self.db.update(&d, &e.disease)?;
        let name = self.disease_name(d.disease_def_num)?;
        security_log::write(&mut self.db, &self.user, EnumPermType::PatProblemListEdit, d.pat_num, &format!("{name} edited"), 0)?;
        e.disease = d;
        Ok(())
    }

    /// Delete in the problem window, before its question: refused while pregnancy vital sign exams use it.
    pub fn disease_delete_check(&mut self, e: &DiseaseEdit) -> Result<()> {
        let vitals = self.preg_vitals(e.disease.disease_num)?;
        if vitals.is_empty() {
            return Ok(());
        }
        let dates: String = vitals.iter().take(6).map(|v| format!("\r\n{}", v.date_taken.format("%-m/%-d/%Y"))).collect();
        fail(format!("Not allowed to delete this problem. It is attached to {} vital sign exams with dates including: {dates}.", vitals.len()))
    }

    /// Delete (after "Delete?"): the log entry, then the problem.
    pub fn disease_delete(&mut self, e: &DiseaseEdit) -> Result<()> {
        let name = self.disease_name(e.disease.disease_def_num)?;
        security_log::write(&mut self.db, &self.user, EnumPermType::PatProblemListEdit, e.disease.pat_num, &format!("{name} deleted"), 0)?;
        self.db.execute("DELETE FROM disease WHERE DiseaseNum = ?", (e.disease.disease_num,))?;
        Ok(())
    }

    // ---------------------------------------------------------------- Allergies

    /// Add Allergy: the PatAllergyListEdit permission, then a new allergy window.
    pub fn allergy_new(&mut self, pat_num: i64) -> Result<AllergyEdit> {
        self.require(EnumPermType::PatAllergyListEdit)?;
        let a = Allergy { status_is_active: true, pat_num, ..Default::default() };
        self.allergy_load(a, true)
    }

    /// A double-click in the allergies grid.
    pub fn allergy_open(&mut self, a: &Allergy) -> Result<AllergyEdit> {
        self.allergy_load(a.clone(), false)
    }

    fn allergy_load(&mut self, a: Allergy, is_new: bool) -> Result<AllergyEdit> {
        let defs = self.db.select::<AllergyDef>("WHERE IsHidden=0 ORDER BY Description", ())?;
        if defs.is_empty() {
            return fail("Need to set up at least one Allergy from EHR setup window.");
        }
        let snomed_reaction = if a.snomed_reaction.is_empty() {
            None
        } else {
            self.db.rows("SELECT SnomedCode,Description FROM snomed WHERE SnomedCode=?", (a.snomed_reaction.clone(),))?.first().map(|r| (r[0].as_str().to_string(), r[1].as_str().to_string()))
        };
        let mut e = AllergyEdit { is_new, snomed_reaction, active: true, can_edit: self.has_permission(EnumPermType::PatAllergyListEdit)?, ..Default::default() };
        if !is_new {
            e.def_index = defs.iter().position(|d| d.allergy_def_num == a.allergy_def_num).unwrap_or(0);
            e.date = if a.date_adverse_reaction.year() < 1880 { String::new() } else { short_date(a.date_adverse_reaction) };
            e.reaction = a.reaction.clone();
            e.active = a.status_is_active;
        }
        e.defs = defs;
        e.allergy = a;
        Ok(e)
    }

    /// Save in the allergy window.
    pub fn allergy_save(&mut self, e: &mut AllergyEdit) -> Result<()> {
        let date = if e.date.trim().is_empty() {
            MIN_DATE
        } else {
            match crate::patient_select::pin_date(&e.date) {
                Some(d) => d,
                None => return fail("Please input a valid date."),
            }
        };
        let mut a = e.allergy.clone();
        a.date_adverse_reaction = date;
        a.allergy_def_num = e.defs.get(e.def_index).map(|d| d.allergy_def_num).unwrap_or(0);
        a.reaction = e.reaction.clone();
        a.snomed_reaction = e.snomed_reaction.as_ref().map(|s| s.0.clone()).unwrap_or_default();
        a.status_is_active = e.active;
        let desc = self.allergy_def_description(a.allergy_def_num)?;
        if e.is_new {
            self.db.insert(&mut a)?;
            security_log::write(&mut self.db, &self.user, EnumPermType::PatAllergyListEdit, a.pat_num, &format!("{desc} added"), 0)?;
            e.is_new = false;
        } else {
            self.db.update(&a, &e.allergy)?;
            security_log::write(&mut self.db, &self.user, EnumPermType::PatAllergyListEdit, a.pat_num, &format!("{desc} edited"), 0)?;
        }
        e.allergy = a;
        Ok(())
    }

    /// Delete (after "Delete?"). A new one just closes.
    pub fn allergy_delete(&mut self, e: &AllergyEdit) -> Result<()> {
        if e.is_new {
            return Ok(());
        }
        self.db.execute("DELETE FROM allergy WHERE AllergyNum = ?", (e.allergy.allergy_num,))?;
        let desc = self.allergy_def_description(e.allergy.allergy_def_num)?;
        security_log::write(&mut self.db, &self.user, EnumPermType::PatAllergyListEdit, e.allergy.pat_num, &format!("{desc} deleted"), 0)?;
        Ok(())
    }
}

/// The medications grid's Source (Erx.IsFromNewCrop, IsFromDoseSpot, IsDoseSpotPatReported).
fn erx_source(guid: &str) -> &'static str {
    let manual = guid.trim().is_empty();
    let two_way = guid.starts_with("OD_SelfReported");
    let is_guid = {
        let t = guid.trim().trim_start_matches('{').trim_end_matches('}');
        let hex = t.replace('-', "");
        hex.len() == 32 && hex.chars().all(|c| c.is_ascii_hexdigit()) && hex.chars().any(|c| c != '0')
    };
    if !manual && !two_way && is_guid {
        return "NewCrop";
    }
    let dose_spot = !manual && !two_way && guid.parse::<i32>().is_ok_and(|v| v > 0);
    if dose_spot || guid.starts_with("DS_PatientReported") {
        return "DoseSpot";
    }
    ""
}
