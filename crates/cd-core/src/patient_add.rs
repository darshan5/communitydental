//! Adding patients from Select Patient: Add Pt (a new patient row, then the patient's edit window, FormPatientEdit)
//! and Add Many (a whole family with its insurance, FrmPatientAddAll).
use crate::patient_select::pin_date;
use crate::{fail, security_log, Result, Session};
use cd_model::table::{MIN_DATE, MIN_DATETIME};
use cd_model::*;
use chrono::{Datelike, NaiveDate};

pub mod existing;
pub mod family;
pub mod health;

/// Patients.CreateNewPatientNameHelper: the first letter in capitals.
pub fn cap_first(name: &str) -> String {
    let mut c = name.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

/// Patients.SSNRemoveDashes (en-US).
pub fn ssn_remove_dashes(ssn: &str) -> String {
    if is_ssn_dashed(ssn) {
        ssn.replace('-', "")
    } else {
        ssn.to_string()
    }
}

fn is_ssn_dashed(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 11 && b.iter().enumerate().all(|(i, c)| if i == 3 || i == 6 { *c == b'-' } else { c.is_ascii_digit() })
}

/// Patients.SecurityLogEntryHelper.
fn changed_line(old: &str, new: &str, what: &str) -> String {
    if old != new {
        format!("Patient {what} changed from '{old}' to '{new}'\r\n")
    } else {
        String::new()
    }
}

/// TelephoneNumbers.FormatNumbersExactTen: the first ten digits after a leading 1, else blank.
pub fn exact_ten(phone: &str) -> String {
    let mut out = String::new();
    for c in phone.chars() {
        if c.is_numeric() {
            if out.is_empty() && c == '1' {
                continue;
            }
            out.push(c);
        }
        if out.chars().count() == 10 {
            return out;
        }
    }
    String::new()
}

/// PatientStatus.GetDescription (no Description attributes: the names).
pub fn status_name(s: PatientStatus) -> &'static str {
    match s.0 {
        0 => "Patient",
        1 => "NonPatient",
        2 => "Inactive",
        3 => "Archived",
        4 => "Deleted",
        5 => "Deceased",
        6 => "Prospective",
        _ => "",
    }
}

pub fn yn_name(v: YN) -> &'static str {
    match v.0 {
        1 => "Yes",
        2 => "No",
        _ => "Unknown",
    }
}

/// A question the edit window asks on Save, answered yes to go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditAsk {
    /// "SSN not valid. Continue anyway?"
    Ssn,
    /// "This patient might already exist.  Continue anyway?"
    Duplicate,
    /// "Required fields are missing or incorrect.  Click OK to save anyway or Cancel to return and finish editing patient
    /// information."
    RequiredMissing,
    /// Set to Deceased with future appointments: "Would you like to delete them and set the patient to Deceased?" (Yes/No).
    DeleteFuture,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditSave {
    Ask(EditAsk, String),
    Saved,
}

/// The lists the edit window shows.
#[derive(Clone, Debug, Default)]
pub struct EditLists {
    pub statuses: Vec<PatientStatus>,
    /// Providers (not hidden), with GetLongDesc.
    pub providers: Vec<(i64, String)>,
    pub billing_types: Vec<(i64, String)>,
    /// "None" first (0), then the fee schedules not hidden (or this patient's).
    pub fee_scheds: Vec<(i64, String)>,
    /// LanguagesUsedByPatients: the code and what the box shows.
    pub languages: Vec<(String, String)>,
    pub clinics_enabled: bool,
    pub clinics: Vec<(i64, String)>,
    pub specialties: Vec<(i64, String)>,
    pub hide_public_health: bool,
    pub hide_hospitals: bool,
    pub country_visible: bool,
    pub can_edit_billing: bool,
    pub can_edit_pri_prov: bool,
}

/// The patient edit window (FormPatientEdit) as far as this program has it.
#[derive(Clone, Debug, Default)]
pub struct PatientEdit {
    pub pat: Patient,
    pub old: Patient,
    pub is_new: bool,
    pub note: PatientNote,
    pub ehr: EhrPatient,
    pub comm: CommOptOut,
    pub def_link: Option<DefLink>,
    pub family_nums: Vec<i64>,
    pub lists: EditLists,
    // The boxes as typed.
    pub birthdate: String,
    pub ssn: String,
    pub employer: String,
    pub arrive_early: String,
    pub first_visit: String,
    pub deceased: String,
    pub admit_date: String,
    pub discharge_date: String,
    pub txt_yes: bool,
    pub txt_no: bool,
    /// 0 is None; else LanguagesUsedByPatients' item + 1.
    pub language: usize,
    pub specialty: i64,
    pub restrict_sched: bool,
    pub was_restricted: bool,
    pub same_address: bool,
    pub same_bill_prov: bool,
    pub same_notes: bool,
    pub same_email_phone: bool,
    pub same_arrive_early: bool,
    pub opt_out_text: bool,
    pub opt_out_email: bool,
    // For a patient already saved (and shown for new ones too).
    /// The family as the window opened (Family.ListPats).
    pub family: Vec<Patient>,
    /// A masked SS# that is filled in can't be typed over until View.
    pub ssn_read_only: bool,
    pub ssn_view_visible: bool,
    pub masked_ssn_old: String,
    /// A masked birthdate (shown as xx/xx/xxxx) is neither checked nor saved until View.
    pub birth_masked: bool,
    pub birth_view_visible: bool,
    pub birth_mask_text: String,
    pub same_address_super: bool,
    pub super_visible: bool,
    pub super_billing_visible: bool,
    /// The site box (the public health tab).
    pub site: String,
    pub resp_party_name: String,
    pub guardians: Vec<Guardian>,
    pub guardian_lines: Vec<String>,
    pub guardians_changed: bool,
    pub guardians_fam_old: Vec<Guardian>,
    pub referred_from: String,
    pub required: Vec<(RequiredField, Vec<RequiredFieldCondition>)>,
    /// An archived patient without ArchivedPatientEdit: Save and Referred From are off.
    pub can_save: bool,
    pub pronoun_visible: bool,
    pub can_restrict: bool,
    /// The public health tab: races and ethnicities (PatientRaces.GetForPatient), edited in the race window while the
    /// EHR feature is off.
    pub races: Vec<health::RaceRow>,
    pub race_window_on: bool,
    /// The SOGI combos (index into health::SEX_ORIENTATIONS / GENDER_IDS) and the "specify" boxes.
    pub sex_orientation: Option<usize>,
    pub sex_orientation_note: String,
    pub gender_identity: Option<usize>,
    pub gender_identity_note: String,
}

impl Session {
    pub(crate) fn pa_pref(&mut self, name: &str) -> Result<String> {
        Ok(self.db.pref(name)?.unwrap_or_default())
    }

    pub(crate) fn pa_on(&mut self, name: &str) -> Result<bool> {
        Ok(matches!(self.pa_pref(name)?.trim(), "1" | "true" | "True"))
    }

    pub(crate) fn clinics_on(&mut self) -> Result<bool> {
        crate::clinics::enabled(&mut self.db)
    }

    /// ClinicPrefs.GetPrefValue: the clinic's own value, else the practice's.
    pub(crate) fn clinic_pref(&mut self, name: &str, clinic_num: i64) -> Result<String> {
        if let Some(r) = self.db.rows("SELECT ValueString FROM clinicpref WHERE PrefName = ? AND ClinicNum = ?", (name.to_string(), clinic_num))?.first() {
            return Ok(r[0].as_str().to_string());
        }
        self.pa_pref(name)
    }

    /// Providers.GetDefaultProvider: the clinic's default provider, else the practice's (0 when neither exists).
    pub(crate) fn default_provider_for(&mut self, clinic_num: i64) -> Result<i64> {
        if clinic_num != 0 {
            if let Some(c) = self.db.select_one::<Clinic>(clinic_num)? {
                if c.default_prov != 0 && self.db.select_one::<Provider>(c.default_prov)?.is_some() {
                    return Ok(c.default_prov);
                }
            }
        }
        let n: i64 = self.pa_pref("PracticeDefaultProv")?.trim().parse().unwrap_or(0);
        Ok(if self.db.select_one::<Provider>(n)?.is_some() { n } else { 0 })
    }

    fn prov_long_desc(&mut self, num: i64) -> Result<String> {
        Ok(self.db.select_one::<Provider>(num)?.map(|p| crate::recall_list::long_desc(&p)).unwrap_or_default())
    }

    fn def_name(&mut self, num: i64) -> Result<String> {
        Ok(self.db.select_one::<Def>(num)?.map(|d| d.item_name).unwrap_or_default())
    }

    /// Patients.CreateNewPatient: the row with the clinic's default billing type, its PatientCreate entry, its
    /// customer reference, and itself as guarantor.
    pub fn create_new_patient(&mut self, l_name: &str, f_name: &str, birthdate: NaiveDate, pri_prov: i64, clinic_num: i64, log: &str, status: PatientStatus) -> Result<Patient> {
        let mut p = Patient {
            l_name: cap_first(l_name),
            f_name: cap_first(f_name),
            birthdate,
            pat_status: status,
            billing_type: self.clinic_pref("PracticeDefaultBillType", clinic_num)?.trim().parse().unwrap_or(0),
            pri_prov,
            gender: PatientGender::Unknown,
            clinic_num,
            billing_cycle_day: 1,
            sec_user_num_entry: self.user.user_num,
            ..Default::default()
        };
        self.db.insert(&mut p)?;
        security_log::write(&mut self.db, &self.user, EnumPermType::PatientCreate, p.pat_num, log, 0)?;
        self.db.insert(&mut CustReference { pat_num: p.pat_num, ..Default::default() })?;
        let old = p.clone();
        p.guarantor = p.pat_num;
        self.db.update(&p, &old)?;
        Ok(p)
    }

    /// FrmPatientSelect.butAddPatient_Click up to the edit window: the permission, the search first, the default
    /// provider (the clinic picked in the window's list, else the practice's), the new row (status Deleted until Save).
    pub fn add_pt_start(&mut self, l_name: &str, f_name: &str, chart: &str, birthdate: &str, clinic_picked: Option<i64>) -> Result<PatientEdit> {
        self.require(EnumPermType::PatientEdit)?;
        if l_name.is_empty() && f_name.is_empty() && chart.is_empty() {
            return fail("Not allowed to add a new patient until you have done a search to see if that patient already exists. Hint: just type a few letters into the Last Name box above.");
        }
        let clinics = self.clinics_on()?;
        let mut pri_prov = 0;
        if !self.pa_on("PriProvDefaultToSelectProv")? {
            pri_prov = match clinic_picked {
                Some(c) if clinics => self.default_provider_for(c)?,
                _ => self.default_provider_for(0)?,
            };
        }
        // Clinics.ClinicNum: the clinic this workstation works in (none without clinics).
        let clinic_num = if clinics { clinic_picked.unwrap_or(0) } else { 0 };
        let birth = pin_date(birthdate).unwrap_or(MIN_DATE);
        let p = self.create_new_patient(l_name, f_name, birth, pri_prov, clinic_num, "Created from Select Patient window.", PatientStatus::Deleted)?;
        self.patient_edit_open(p.pat_num, true)
    }

    /// FormPatientEdit_Load: the notes rows made when missing (PatientNotes.Refresh, EhrPatients.Refresh), the boxes
    /// filled, a new patient's status Patient.
    pub fn patient_edit_open(&mut self, pat_num: i64, is_new: bool) -> Result<PatientEdit> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("Patient not found.") };
        self.patient_note_rows(pat.pat_num, pat.guarantor)?;
        let mut note = self.db.select::<PatientNote>("WHERE PatNum = ?", (pat.pat_num,))?.pop().unwrap_or_default();
        note.pat_num = pat.pat_num;
        if pat.guarantor != pat.pat_num {
            note.fam_financial = self.db.select::<PatientNote>("WHERE PatNum = ?", (pat.guarantor,))?.pop().map(|n| n.fam_financial).unwrap_or_default();
        }
        if self.db.rows("SELECT COUNT(*) FROM ehrpatient WHERE patnum = ?", (pat.pat_num,))?[0][0].as_i64() == 0 {
            self.db.execute(
                "INSERT INTO ehrpatient (PatNum,MotherMaidenFname,MotherMaidenLname,VacShareOk,MedicaidState,SexualOrientation,GenderIdentity,SexualOrientationNote,GenderIdentityNote) VALUES(?,'','',0,'','','','','') ON DUPLICATE KEY UPDATE PatNum=?",
                (pat.pat_num, pat.pat_num),
            )?;
        }
        let ehr = self.db.select::<EhrPatient>("WHERE patnum = ?", (pat.pat_num,))?.pop().unwrap_or_default();
        let old = pat.clone();
        let family: Vec<Patient> = self.db.select("WHERE Guarantor = ?", (pat.guarantor,))?;
        let archived_ok = self.has_permission(EnumPermType::ArchivedPatientEdit)?;
        let fam: Vec<&Patient> = family.iter().filter(|p| archived_ok || p.pat_status != PatientStatus::Archived).collect();
        // PatientEditSameForFamily.
        let same_address = fam.iter().all(|f| f.hm_phone == pat.hm_phone && f.address == pat.address && f.address2 == pat.address2 && f.city == pat.city && f.state == pat.state && f.zip == pat.zip && f.country == pat.country);
        let same_bill_prov = fam.iter().all(|f| f.credit_type == pat.credit_type && f.billing_type == pat.billing_type && f.pri_prov == pat.pri_prov && f.sec_prov == pat.sec_prov && f.fee_sched == pat.fee_sched);
        let same_notes = fam.iter().all(|f| f.addr_note == pat.addr_note);
        let same_email_phone = fam.iter().all(|f| f.email == pat.email && f.wireless_phone == pat.wireless_phone && f.wk_phone == pat.wk_phone);
        let same_arrive_early = fam.iter().all(|f| f.ask_to_arrive_early == pat.ask_to_arrive_early);
        let unchecked = self.pa_on("SameForFamilyCheckboxesUnchecked")?;
        let (same_address, same_bill_prov, same_notes, same_email_phone) =
            if unchecked { (false, false, false, false) } else { (same_address, same_bill_prov, same_notes, same_email_phone) };
        let super_visible = self.pa_on("ShowFeatureSuperfamilies")? && self.pa_on("PatientAllSuperFamilySync")? && pat.super_family != 0 && pat.pat_num == pat.super_family;
        let same_address_super = super_visible && {
            let mut q = String::from("SELECT COUNT(*) FROM patient WHERE SuperFamily=? AND (HmPhone!=? OR Address!=? OR Address2!=? OR City!=? OR State!=? OR Country!=? OR Zip!=?)");
            if !archived_ok {
                q += &format!(" AND patient.PatStatus!={}", PatientStatus::Archived.0);
            }
            self.db.rows(&q, (pat.super_family, pat.hm_phone.clone(), pat.address.clone(), pat.address2.clone(), pat.city.clone(), pat.state.clone(), pat.country.clone(), pat.zip.clone()))?[0][0].as_i64() == 0
        };
        // Masking (PatientSSNMasked / PatientSSNView, PatientDOBMasked / PatientDOBView).
        let ssn_view = self.has_permission(EnumPermType::PatientSSNView)?;
        let ssn_masked = self.pa_on("PatientSSNMasked")? || !ssn_view;
        let ssn_text = crate::format::ssn(&pat.ssn, ssn_masked);
        let dob_view = self.has_permission(EnumPermType::PatientDOBView)?;
        let dob_masked_pref = self.pa_on("PatientDOBMasked")? || !dob_view;
        let birth_masked = dob_masked_pref && pat.birthdate.year() >= 1880;
        let site = self.site_description(pat.site_num)?;
        let resp_party_name = if pat.respons_party != 0 {
            self.db.select_one::<Patient>(pat.respons_party)?.map(|r| crate::format::name_lf(&r.l_name, &r.f_name, &r.preferred, &r.middle_i)).unwrap_or_default()
        } else {
            String::new()
        };
        let fam_nums: Vec<String> = family.iter().map(|p| p.pat_num.to_string()).collect();
        let guardians_fam_old = if fam_nums.is_empty() { vec![] } else { self.db.select::<Guardian>(&format!("WHERE PatNumChild IN ({}) ORDER BY Relationship", fam_nums.join(",")), ())? };
        let required = self.patient_required_fields()?;
        let can_save = !(pat.pat_status == PatientStatus::Archived && !archived_ok);
        let pronoun_visible = self.pa_on("ShowPreferredPronounsForPats")?;
        let can_restrict = self.has_permission(EnumPermType::PatientApptRestrict)?;
        let super_billing_visible = self.pa_on("ShowFeatureSuperfamilies")? && pat.super_family != 0 && pat.guarantor == pat.pat_num;
        let mut pat = pat;
        if is_new {
            pat.pat_status = PatientStatus::Patient;
        }
        let lists = self.patient_edit_lists(&pat)?;
        let comm = self.db.select::<CommOptOut>("WHERE PatNum = ?", (pat.pat_num,))?.pop().unwrap_or(CommOptOut { pat_num: pat.pat_num, ..Default::default() });
        let def_link = self.db.select::<DefLink>("WHERE LinkType = ? AND FKey = ?", (DefLinkType::Patient.0, pat.pat_num))?.pop();
        let was_restricted = !self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (pat.pat_num, PatRestrict::ApptSchedule.0))?.is_empty();
        let language = lists.languages.iter().position(|l| l.0 == pat.language).map_or(0, |i| i + 1);
        let employer = if pat.employer_num == 0 { String::new() } else { self.db.select_one::<Employer>(pat.employer_num)?.map(|e| e.emp_name).unwrap_or_default() };
        let fmt = |d: NaiveDate| if d.year() < 1880 { String::new() } else { d.format("%-m/%-d/%Y").to_string() };
        let mut e = PatientEdit {
            birthdate: fmt(pat.birthdate),
            ssn: ssn_text.clone(),
            ssn_read_only: ssn_masked && !ssn_text.is_empty(),
            ssn_view_visible: ssn_masked && ssn_view && !ssn_text.is_empty(),
            masked_ssn_old: if ssn_masked { ssn_text.clone() } else { String::new() },
            birth_masked,
            birth_view_visible: dob_masked_pref && dob_view && pat.birthdate.year() >= 1880,
            birth_mask_text: crate::patient_select::dob_format(pat.birthdate, true),
            same_address_super,
            super_visible,
            super_billing_visible,
            site,
            resp_party_name,
            guardians: vec![],
            guardian_lines: vec![],
            guardians_changed: false,
            guardians_fam_old,
            referred_from: String::new(),
            required,
            can_save,
            pronoun_visible,
            can_restrict,
            races: self.patient_races(pat.pat_num)?,
            race_window_on: !self.pa_on("ShowFeatureEhr")?,
            sex_orientation: health::snomed_index(&health::SEX_ORIENTATIONS, &ehr.sexual_orientation),
            sex_orientation_note: ehr.sexual_orientation_note.clone(),
            gender_identity: health::snomed_index(&health::GENDER_IDS, &ehr.gender_identity),
            gender_identity_note: ehr.gender_identity_note.clone(),
            employer,
            arrive_early: if pat.ask_to_arrive_early > 0 { pat.ask_to_arrive_early.to_string() } else { String::new() },
            first_visit: fmt(pat.date_first_visit),
            deceased: if pat.date_time_deceased.year() < 1880 { String::new() } else { pat.date_time_deceased.format("%-m/%-d/%Y %-I:%M %p").to_string() },
            admit_date: fmt(pat.admit_date),
            discharge_date: fmt(ehr.discharge_date.date()),
            txt_yes: pat.txt_msg_ok == YN::Yes,
            txt_no: pat.txt_msg_ok == YN::No,
            language,
            specialty: def_link.as_ref().map_or(0, |d| d.def_num),
            restrict_sched: was_restricted,
            was_restricted,
            same_address,
            same_bill_prov,
            same_notes,
            same_email_phone,
            same_arrive_early,
            opt_out_text: comm.opt_out_sms.0 & CommOptOutType::All.0 != 0,
            opt_out_email: comm.opt_out_email.0 & CommOptOutType::All.0 != 0,
            family_nums: family.iter().map(|p| p.pat_num).collect(),
            family: family.clone(),
            pat,
            old,
            is_new,
            note,
            ehr,
            comm,
            def_link,
            lists,
        };
        self.patient_edit_fill_guardians(&mut e)?;
        self.patient_edit_fill_referrals(&mut e)?;
        Ok(e)
    }

    fn patient_edit_lists(&mut self, pat: &Patient) -> Result<EditLists> {
        let statuses = (0..=6).map(PatientStatus).filter(|s| *s != PatientStatus::Deleted || pat.pat_status == PatientStatus::Deleted).collect();
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.iter().map(|p| (p.prov_num, crate::recall_list::long_desc(p))).collect();
        let billing_types = self.db.select::<Def>("WHERE Category = ? AND (IsHidden = 0 OR DefNum = ?) ORDER BY ItemOrder", (DefCat::BillingTypes.0, pat.billing_type))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let mut fee_scheds = vec![(0, "None".to_string())];
        for f in self.db.select::<FeeSched>("ORDER BY ItemOrder", ())? {
            if f.is_hidden && f.fee_sched_num != pat.fee_sched {
                continue;
            }
            fee_scheds.push((f.fee_sched_num, if f.is_hidden { format!("{} (Hidden)", f.description) } else { f.description }));
        }
        let mut codes: Vec<String> = self.pa_pref("LanguagesUsedByPatients")?.split(',').filter(|l| !l.is_empty()).map(|l| l.to_string()).collect();
        if !pat.language.trim().is_empty() && !codes.contains(&pat.language) {
            codes.push(pat.language.clone());
        }
        let languages = codes.iter().map(|l| (l.clone(), crate::setup_display::required::language_name(l))).collect();
        let clinics_enabled = self.clinics_on()?;
        let clinics = if clinics_enabled { self.db.select::<Clinic>("ORDER BY ItemOrder", ())?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect() } else { vec![] };
        let specialties = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ClinicSpecialty.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        Ok(EditLists {
            statuses,
            providers,
            billing_types,
            fee_scheds,
            languages,
            clinics_enabled,
            clinics,
            specialties,
            hide_public_health: self.pa_on("EasyHidePublicHealth")?,
            hide_hospitals: self.pa_on("EasyHideHospitals")?,
            country_visible: self.pa_on("DockPhonePanelShow")?,
            can_edit_billing: self.has_permission(EnumPermType::PatientBillingEdit)?,
            can_edit_pri_prov: self.has_permission(EnumPermType::PatPriProvEdit)? || pat.pri_prov == 0,
        })
    }

    /// Employers.GetEmployerNum as Patients.GetEmployerNumForPatient uses it.
    fn employer_for_patient(&mut self, pat: &Patient, name: &str) -> Result<i64> {
        if pat.employer_num == 0 && name.is_empty() {
            return Ok(0);
        }
        if name.is_empty() {
            return Ok(0);
        }
        if pat.employer_num != 0 && self.db.select_one::<Employer>(pat.employer_num)?.map(|e| e.emp_name).unwrap_or_default() == name {
            return Ok(pat.employer_num);
        }
        self.employer_num_pub(name)
    }

    /// butSave_Click: the checks, the boxes into the patient, ValidatePatientEdit, SavePatientEdit.
    pub fn patient_edit_save(&mut self, e: &mut PatientEdit, yes: &[EditAsk]) -> Result<EditSave> {
        let birth = if e.birthdate.trim().is_empty() { Some(MIN_DATE) } else { pin_date(&e.birthdate) };
        let birth = match birth {
            Some(b) => b,
            None if e.birth_masked => e.old.birthdate,
            None => return fail("Patient's Birthdate is not a valid or allowed date."),
        };
        let date_ok = |t: &str| t.trim().is_empty() || pin_date(t).is_some();
        if !date_ok(&e.first_visit) || (!e.lists.hide_hospitals && (!date_ok(&e.admit_date) || !date_ok(&e.discharge_date))) {
            return fail("Please fix data entry errors first.");
        }
        let mut deceased = MIN_DATETIME;
        if !e.deceased.trim().is_empty() {
            match crate::format::parse_date_time(&e.deceased).or_else(|| pin_date(&e.deceased).and_then(|d| d.and_hms_opt(0, 0, 0))) {
                Some(t) => deceased = t,
                None => return fail("Date time deceased is invalid."),
            }
        }
        let arrive_early: i32 = if e.arrive_early.trim().is_empty() {
            0
        } else {
            match e.arrive_early.trim().parse() {
                Ok(n) => n,
                Err(_) => return fail("Ask To Arrive Early invalid."),
            }
        };
        if e.pat.pri_prov == 0 || !e.lists.providers.iter().any(|p| p.0 == e.pat.pri_prov) {
            return fail("Primary provider must be set.");
        }
        if !e.ssn.is_empty() && !e.ssn_read_only && ssn_remove_dashes(&e.ssn) != e.old.ssn && !is_ssn_dashed(&e.ssn) && !yes.contains(&EditAsk::Ssn) {
            return Ok(EditSave::Ask(EditAsk::Ssn, "SSN not valid. Continue anyway?".into()));
        }
        if self.patient_required_missing(e)? {
            if !yes.contains(&EditAsk::RequiredMissing) {
                return Ok(EditSave::Ask(
                    EditAsk::RequiredMissing,
                    "Required fields are missing or incorrect.  Click OK to save anyway or Cancel to return and finish editing patient information.".into(),
                ));
            }
            // Written once per click of Save: when this question was the one just answered.
            if yes.last() == Some(&EditAsk::RequiredMissing) {
                security_log::write(&mut self.db, &self.user, EnumPermType::RequiredFields, e.pat.pat_num, "Saved patient with required fields missing.", 0)?;
            }
        }
        self.patient_edit_fill_sogi(e);
        let mut p = e.pat.clone();
        if p.pat_status == PatientStatus::Deceased && e.old.pat_status != PatientStatus::Deceased {
            let future = self.future_sched_appts(p.pat_num)?;
            if !future.is_empty() {
                if !yes.contains(&EditAsk::DeleteFuture) {
                    let dates: Vec<String> = future.iter().take(10).map(|a| a.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p").to_string()).collect();
                    let mut list = dates.join("\r\n");
                    if future.len() > 10 {
                        list += "(...)";
                    }
                    return Ok(EditSave::Ask(
                        EditAsk::DeleteFuture,
                        format!("This patient has scheduled appointments in the future:\r\n{list}\r\nWould you like to delete them and set the patient to Deceased?"),
                    ));
                }
                for a in &future {
                    self.delete_appt_with_signal(a)?;
                }
            }
        }
        if !e.birth_masked && e.old.birthdate != birth {
            p.birthdate = birth;
        }
        p.date_time_deceased = deceased;
        if !e.ssn_read_only && ssn_remove_dashes(&e.ssn) != e.old.ssn {
            p.ssn = if is_ssn_dashed(&e.ssn) { e.ssn.replace('-', "") } else { e.ssn.clone() };
        }
        if e.is_new && !yes.contains(&EditAsk::Duplicate) {
            let same: Vec<Patient> = self.db.select("WHERE PatNum != ? AND PatStatus != ? AND FName = ? AND LName = ?", (p.pat_num, PatientStatus::Deleted.0, p.f_name.clone(), p.l_name.clone()))?;
            if same.iter().any(|x| x.birthdate == p.birthdate || x.birthdate.year() < 1880 || p.birthdate.year() < 1880) {
                return Ok(EditSave::Ask(EditAsk::Duplicate, "This patient might already exist.  Continue anyway?".into()));
            }
        }
        p.txt_msg_ok = if e.txt_yes { YN::Yes } else if e.txt_no { YN::No } else { YN::Unknown };
        p.state = p.state.trim().to_string();
        p.zip = p.zip.trim().to_string();
        p.employer_num = self.employer_for_patient(&e.old.clone(), &e.employer)?;
        p.language = if e.language == 0 { String::new() } else { e.lists.languages.get(e.language - 1).map(|l| l.0.clone()).unwrap_or_default() };
        p.date_first_visit = pin_date(&e.first_visit).unwrap_or(MIN_DATE);
        p.ask_to_arrive_early = arrive_early;
        if !e.lists.hide_hospitals {
            p.admit_date = pin_date(&e.admit_date).unwrap_or(MIN_DATE);
            e.ehr.discharge_date = pin_date(&e.discharge_date).and_then(|d| d.and_hms_opt(0, 0, 0)).unwrap_or(MIN_DATETIME);
        }
        e.comm.opt_out_sms = if e.opt_out_text { CommOptOutType::All } else { CommOptOutType(0) };
        e.comm.opt_out_email = if e.opt_out_email { CommOptOutType::All } else { CommOptOutType(0) };
        if p.guarantor == 0 {
            p.guarantor = p.pat_num;
        }
        if e.site.is_empty() {
            p.site_num = 0;
        } else if e.site != self.site_description(p.site_num)? {
            p.site_num = self.find_match_site(&e.site)?;
        }
        // ValidatePatientEdit.
        if p.l_name.is_empty() {
            return fail("Last Name must be entered.");
        }
        if !p.chart_number.is_empty() && !self.pa_on("OmhNy")? {
            if let Some(r) = self.db.rows("SELECT LName,FName from patient WHERE ChartNumber = ? AND PatNum != ?", (p.chart_number.clone(), p.pat_num))?.first() {
                return fail(format!("This chart number is already in use by: {} {}", r[1].as_str(), r[0].as_str()));
            }
        }
        if !p.county.is_empty() && self.db.rows("SELECT COUNT(*) FROM county WHERE CountyName = ?", (p.county.clone(),))?[0][0].as_i64() == 0 {
            return fail("County name invalid. The County entered is not present in the list of Counties. Please add the new County.");
        }
        if !e.site.is_empty() && e.site != self.site_description(p.site_num)? && self.find_match_site(&e.site)? == -1 {
            return fail("Invalid Site description.");
        }
        if e.old.pat_status != p.pat_status && e.old.pat_status == PatientStatus::Archived && self.was_patient_merged(e.old.pat_num)? {
            return fail("Not allowed to change the status of a merged patient.");
        }
        if e.is_new && e.lists.clinics_enabled && !self.pa_on("ClinicAllowPatientsAtHeadquarters")? && p.clinic_num == 0 {
            return fail("Current settings for clinics do not allow patients to be added to the 'Unassigned' clinic. Please select a clinic.");
        }
        let bill_changed = p.billing_type != e.old.billing_type;
        let pat_num = p.pat_num;
        self.patient_edit_write(e, p)?;
        if bill_changed {
            self.automation_trigger(EnumAutomationTrigger::BillingTypeSet, None, pat_num, 0, &crate::automation::TriggerObj::None)?;
        }
        Ok(EditSave::Saved)
    }

    /// PatientLinks.WasPatientMerged: merged into another patient, and not merged into since.
    pub(crate) fn was_patient_merged(&mut self, pat_num: i64) -> Result<bool> {
        let links = self.db.select::<PatientLink>("WHERE (PatNumFrom = ? OR PatNumTo = ?) AND LinkType = 1", (pat_num, pat_num))?;
        let Some(m) = links.iter().filter(|l| l.pat_num_from == pat_num).max_by_key(|l| l.date_time_link) else { return Ok(false) };
        Ok(!links.iter().any(|l| l.pat_num_to == pat_num && l.date_time_link > m.date_time_link))
    }

    /// Patients.SavePatientEdit.
    fn patient_edit_write(&mut self, e: &mut PatientEdit, p: Patient) -> Result<()> {
        let old = e.old.clone();
        self.db.update(&p, &old)?;
        let phone_table = self.pa_on("PatientPhoneUsePhonenumberTable")?;
        if phone_table && (p.hm_phone != old.hm_phone || p.wk_phone != old.wk_phone || p.wireless_phone != old.wireless_phone) {
            self.phone_sync_pats(std::slice::from_ref(&p))?;
        }
        let n = &e.note;
        self.db.execute(
            &format!(
                "UPDATE patientnote SET ApptPhone=?,Medical=?,Service=?,MedicalComp=?,Treatment=?,ICEName=?,ICEPhone=?,OrthoMonthsTreatOverride={},DateOrthoPlacementOverride='{}',Consent={},UserNumOrthoLocked={},Pronoun={} WHERE PatNum={}",
                n.ortho_months_treat_override,
                n.date_ortho_placement_override.format("%Y-%m-%d"),
                n.consent.0,
                n.user_num_ortho_locked,
                n.pronoun.0,
                p.pat_num
            ),
            (n.appt_phone.clone(), n.medical.clone(), n.service.clone(), n.medical_comp.clone(), n.treatment.clone(), n.ice_name.clone(), n.ice_phone.clone()),
        )?;
        self.db.execute("UPDATE patientnote SET FamFinancial = ? WHERE patnum = ?", (n.fam_financial.clone(), p.guarantor))?;
        let h = &e.ehr;
        self.db.execute(
            &format!(
                "UPDATE ehrpatient SET MotherMaidenFname=?,MotherMaidenLname=?,VacShareOk={},MedicaidState=?,SexualOrientation=?,GenderIdentity=?,SexualOrientationNote=?,GenderIdentityNote=?,DischargeDate='{}' WHERE PatNum={}",
                h.vac_share_ok.0,
                h.discharge_date.format("%Y-%m-%d %H:%M:%S"),
                p.pat_num
            ),
            (h.mother_maiden_fname.clone(), h.mother_maiden_lname.clone(), h.medicaid_state.clone(), h.sexual_orientation.clone(), h.gender_identity.clone(), h.sexual_orientation_note.clone(), h.gender_identity_note.clone()),
        )?;
        let races = e.races.clone();
        self.patient_races_reconcile(p.pat_num, &races)?;
        // CommOptOuts.Upsert.
        match self.db.select::<CommOptOut>("WHERE PatNum = ?", (p.pat_num,))?.pop() {
            None => {
                let mut c = e.comm.clone();
                c.pat_num = p.pat_num;
                self.db.insert(&mut c)?;
            }
            Some(db) => {
                let mut c = e.comm.clone();
                c.comm_opt_out_num = db.comm_opt_out_num;
                self.db.update(&c, &db)?;
            }
        }
        self.pri_prov_change_log(&old, &p)?;
        let restricted_old = !self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (p.pat_num, PatRestrict::ApptSchedule.0))?.is_empty();
        if e.restrict_sched {
            if !restricted_old {
                self.db.insert(&mut PatRestriction { pat_num: p.pat_num, pat_restrict_type: PatRestrict::ApptSchedule, ..Default::default() })?;
            }
        } else {
            self.db.execute("DELETE FROM patrestriction WHERE PatNum = ? AND PatRestrictType = ?", (p.pat_num, PatRestrict::ApptSchedule.0))?;
        }
        if restricted_old != e.restrict_sched {
            let text = format!("Patient restriction type changed from {} to {}", if restricted_old { "True" } else { "False" }, if e.restrict_sched { "True" } else { "False" });
            security_log::write(&mut self.db, &self.user, EnumPermType::PatientApptRestrict, p.pat_num, &text, 0)?;
        }
        let archived_ok = self.has_permission(EnumPermType::ArchivedPatientEdit)?;
        let not_archived = if archived_ok { String::new() } else { format!(" AND patient.PatStatus!={}", PatientStatus::Archived.0) };
        if e.same_arrive_early {
            self.db.execute(&format!("UPDATE patient SET AskToArriveEarly = '{}' WHERE guarantor = '{}'{not_archived}", p.ask_to_arrive_early, p.guarantor), ())?;
        }
        // Only the family checked, or the super family (with or without the family).
        if e.same_address || e.same_address_super {
            let wher = if e.same_address_super { format!("WHERE SuperFamily = {}{not_archived}", p.super_family) } else { format!("WHERE Guarantor = {}{not_archived}", p.guarantor) };
            let olds: Vec<Patient> = self.pats_text_order(&wher)?;
            self.db.execute(
                &format!("UPDATE patient SET Address = ?,Address2 = ?,City = ?,State = ?,Country = ?,Zip = ?,HmPhone = ? {wher}"),
                (p.address.clone(), p.address2.clone(), p.city.clone(), p.state.clone(), p.country.clone(), p.zip.clone(), p.hm_phone.clone()),
            )?;
            let news: Vec<Patient> = self.db.select(&wher, ())?;
            self.family_change_logs(&olds, &wher, false)?;
            if phone_table && olds.iter().any(|o| news.iter().any(|n| n.pat_num == o.pat_num && n.hm_phone != o.hm_phone)) {
                self.phone_sync_pats(&news)?;
            }
        }
        if e.same_bill_prov {
            let others = self.db.select::<Patient>("WHERE Guarantor = ? AND PatNum != ? AND PriProv != ?", (p.guarantor, p.pat_num, p.pri_prov))?;
            let others = others.into_iter().filter(|x| archived_ok || x.pat_status != PatientStatus::Archived).count();
            let change_pri = others > 0 && self.has_permission(EnumPermType::PatPriProvEdit)?;
            let olds: Vec<Patient> = self.pats_text_order(&format!("WHERE Guarantor = {}", p.guarantor))?;
            let pri = if change_pri { format!("priprov = {},", p.pri_prov) } else { String::new() };
            self.db.execute(
                &format!("UPDATE patient SET credittype = ?,{pri}secprov = {},feesched = {},billingtype = {} WHERE Guarantor = {}{not_archived}", p.sec_prov, p.fee_sched, p.billing_type, p.guarantor),
                (p.credit_type.clone(),),
            )?;
            self.family_change_logs(&olds, &format!("WHERE Guarantor = {}", p.guarantor), true)?;
        }
        if e.same_notes {
            self.db.execute(&format!("UPDATE patient SET addrnote = ? WHERE guarantor = '{}'{not_archived}", p.guarantor), (p.addr_note.clone(),))?;
        }
        if e.same_email_phone {
            let olds: Vec<Patient> = self.pats_text_order(&format!("WHERE Guarantor = {}", p.guarantor))?;
            self.db.execute(
                &format!("UPDATE patient SET Email=?,WirelessPhone=?,WkPhone=?,TxtMsgOk='{}' WHERE Guarantor = {}{not_archived}", p.txt_msg_ok.0, p.guarantor),
                (p.email.clone(), p.wireless_phone.clone(), p.wk_phone.clone()),
            )?;
            if phone_table {
                let fam: Vec<Patient> = self.db.select("WHERE Guarantor = ?", (p.guarantor,))?;
                self.phone_sync_pats(&fam)?;
            }
            self.family_change_logs(&olds, &format!("WHERE Guarantor = {}", p.guarantor), false)?;
        }
        if p.billing_type != old.billing_type {
            self.bill_type_change_log(&old, &p)?;
        }
        // A patient who is also a referral source keeps the referral's name and address.
        if let Some(mut r) = self.db.select::<Referral>("WHERE PatNum = ? ORDER BY ReferralNum LIMIT 1", (p.pat_num,))?.pop() {
            let o = r.clone();
            r.l_name = p.l_name.clone();
            r.f_name = p.f_name.clone();
            r.m_name = p.middle_i.clone();
            r.address = p.address.clone();
            r.address2 = p.address2.clone();
            r.city = p.city.clone();
            r.st = p.state.clone();
            r.ssn = p.ssn.clone();
            r.zip = p.zip.clone();
            r.telephone = exact_ten(&p.hm_phone);
            r.e_mail = p.email.clone();
            if r != o {
                self.db.update(&r, &o)?;
            }
        }
        self.update_recalls(&p, &old)?;
        match (&e.def_link, e.specialty) {
            (Some(d), 0) => {
                self.db.execute("DELETE FROM deflink WHERE DefLinkNum = ?", (d.def_link_num,))?;
            }
            (Some(d), s) => {
                let mut n = d.clone();
                n.def_num = s;
                self.db.update(&n, d)?;
            }
            (None, 0) => {}
            (None, s) => {
                self.db.insert(&mut DefLink { def_num: s, f_key: p.pat_num, link_type: DefLinkType::Patient, ..Default::default() })?;
            }
        }
        if !e.is_new {
            self.address_change_log(&old, &p)?;
        }
        e.pat = p;
        Ok(())
    }

    /// Crud.PatientCrud.SelectMany("SELECT * FROM patient "+where): the rows in the order MySQL gives a plain-text query,
    /// which decides the order of the family's change entries.
    pub(crate) fn pats_text_order(&mut self, wher: &str) -> Result<Vec<Patient>> {
        let order: Vec<i64> = self.db.rows_text(&format!("SELECT * FROM patient {wher}"))?.iter().map(|r| r[0].as_i64()).collect();
        let mut rows: Vec<Patient> = self.db.select(wher, ())?;
        rows.sort_by_key(|p| order.iter().position(|n| *n == p.pat_num).unwrap_or(usize::MAX));
        Ok(rows)
    }

    /// The change entries a family update makes, comparing the rows before with the rows after.
    pub(crate) fn family_change_logs(&mut self, olds: &[Patient], wher: &str, bill: bool) -> Result<()> {
        let news: Vec<Patient> = self.db.select(wher, ())?;
        for o in olds {
            let Some(n) = news.iter().find(|x| x.pat_num == o.pat_num) else { continue };
            if bill {
                self.bill_type_change_log(o, n)?;
                self.pri_prov_change_log(o, n)?;
            } else {
                self.address_change_log(o, n)?;
            }
        }
        Ok(())
    }

    /// Patients.InsertPrimaryProviderChangeSecurityLogEntry.
    pub(crate) fn pri_prov_change_log(&mut self, old: &Patient, new: &Patient) -> Result<()> {
        let o = if old.pri_prov == 0 { "'blank'".to_string() } else { self.prov_long_desc(old.pri_prov)? };
        let n = if new.pri_prov == 0 { "'blank'".to_string() } else { self.prov_long_desc(new.pri_prov)? };
        let text = changed_line(&o, &n, "Primary Provider");
        if !text.is_empty() {
            security_log::write(&mut self.db, &self.user, EnumPermType::PatPriProvEdit, new.pat_num, &text, 0)?;
        }
        Ok(())
    }

    /// Patients.InsertBillTypeChangeSecurityLogEntry.
    fn bill_type_change_log(&mut self, old: &Patient, new: &Patient) -> Result<()> {
        let (o, n) = (self.def_name(old.billing_type)?, self.def_name(new.billing_type)?);
        let text = changed_line(&o, &n, "billing type");
        if !text.is_empty() {
            security_log::write(&mut self.db, &self.user, EnumPermType::PatientBillingEdit, new.pat_num, &text, 0)?;
        }
        Ok(())
    }

    /// Patients.InsertAddressChangeSecurityLogEntry.
    fn address_change_log(&mut self, o: &Patient, n: &Patient) -> Result<()> {
        let mut s = changed_line(status_name(o.pat_status), status_name(n.pat_status), "status");
        for (a, b, w) in [
            (&o.l_name, &n.l_name, "last name"),
            (&o.f_name, &n.f_name, "first name"),
            (&o.wk_phone, &n.wk_phone, "work phone"),
            (&o.wireless_phone, &n.wireless_phone, "wireless phone"),
            (&o.hm_phone, &n.hm_phone, "home phone"),
            (&o.address, &n.address, "address"),
            (&o.address2, &n.address2, "address 2"),
            (&o.city, &n.city, "city"),
            (&o.state, &n.state, "state"),
            (&o.country, &n.country, "country"),
            (&o.zip, &n.zip, "zip code"),
        ] {
            s += &changed_line(a, b, w);
        }
        s += &changed_line(yn_name(o.txt_msg_ok), yn_name(n.txt_msg_ok), "Text OK");
        s += &changed_line(&o.email, &n.email, "Email");
        if !s.is_empty() {
            security_log::write(&mut self.db, &self.user, EnumPermType::PatientEdit, n.pat_num, &s, 0)?;
        }
        Ok(())
    }

    /// Patients.UpdateRecalls: recalls turned off for a patient no longer active, back on for one made a patient again.
    fn update_recalls(&mut self, new: &Patient, old: &Patient) -> Result<()> {
        self.update_recalls_from(new, old, "Edit Patient Window")
    }

    /// Patients.UpdateRecalls with its sender (the window or action named in the entries).
    pub(crate) fn update_recalls_from(&mut self, new: &Patient, old: &Patient, sender: &str) -> Result<()> {
        let s = new.pat_status;
        if [PatientStatus::Archived, PatientStatus::Deceased, PatientStatus::Inactive, PatientStatus::NonPatient, PatientStatus::Prospective].contains(&s) {
            for r in self.db.select::<Recall>("WHERE PatNum = ?", (new.pat_num,))? {
                if !r.is_disabled || r.date_due.year() > 1880 {
                    let mut n = r.clone();
                    n.is_disabled = true;
                    n.date_due = MIN_DATE;
                    self.db.update(&n, &r)?;
                    security_log::write(&mut self.db, &self.user, EnumPermType::RecallEdit, r.pat_num, &format!("Recall disabled from the {sender}."), 0)?;
                }
            }
        } else if s != old.pat_status && s == PatientStatus::Patient {
            let recalls = self.db.select::<Recall>("WHERE PatNum = ?", (new.pat_num,))?;
            if recalls.is_empty() {
                return Ok(());
            }
            for r in recalls {
                if r.is_disabled {
                    let mut n = r.clone();
                    n.is_disabled = false;
                    self.db.update(&n, &r)?;
                    security_log::write(&mut self.db, &self.user, EnumPermType::RecallEdit, r.pat_num, &format!("Recall re-enabled from the {sender}."), 0)?;
                }
            }
            self.recall_synch(new.pat_num)?;
        }
        Ok(())
    }

    /// FormPatientEdit_Closing for a new patient left with Cancel: its referrals off, out of a super family, the row
    /// marked Deleted (Patients.Delete), and the entry.
    pub fn patient_edit_cancel(&mut self, e: &PatientEdit) -> Result<()> {
        if !e.is_new {
            if e.guardians_changed {
                self.guardians_revert(e)?;
            }
            return Ok(());
        }
        self.db.execute("DELETE FROM refattach WHERE PatNum = ?", (e.pat.pat_num,))?;
        if e.pat.super_family != 0 {
            let mut p = e.pat.clone();
            p.super_family = 0;
            self.db.update(&p, &e.old)?;
        }
        self.db.execute("UPDATE patient SET PatStatus=?, Guarantor=PatNum WHERE PatNum =?", (PatientStatus::Deleted.0, e.pat.pat_num))?;
        security_log::write(&mut self.db, &self.user, EnumPermType::PatientEdit, e.pat.pat_num, "Canceled creating new patient. Deleting patient record.", 0)?;
        if e.guardians_changed {
            self.guardians_revert(e)?;
        }
        Ok(())
    }

    /// After OK on a new patient: the patient's image folder (ImageStore.GetPatientFolder).
    pub fn patient_added(&mut self, pat_num: i64) -> Result<()> {
        let storage = self.image_storage()?;
        if let Some(mut p) = self.db.select_one::<Patient>(pat_num)? {
            self.image_patient_folder(&mut p, &storage)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_ssn_as_24_3_writes_them() {
        assert_eq!(cap_first("smith"), "Smith");
        assert_eq!(cap_first("s"), "S");
        assert_eq!(cap_first(""), "");
        assert_eq!(ssn_remove_dashes("123-45-6789"), "123456789");
        assert_eq!(ssn_remove_dashes("12-345-6789"), "12-345-6789");
        assert_eq!(changed_line("a", "a", "x"), "");
        assert_eq!(changed_line("a", "b", "city"), "Patient city changed from 'a' to 'b'\r\n");
    }
}
