//! The patient edit window for a patient already saved (FormPatientEdit with IsNew false): opening it from the Family
//! module, masked SS# and birthdate with their View buttons, guardians (FrmGuardianEdit, the default relationships),
//! Referred From, the site box, required fields (SetRequiredFields with ConditionsAreMet), and deleting future
//! appointments when a patient is set to Deceased.
use super::PatientEdit;
use crate::{fail, security_log, Result, Session};
use cd_model::table::MIN_DATE;
use cd_model::*;
use chrono::{Datelike, NaiveDate};

/// The guardian window (FrmGuardianEdit).
#[derive(Clone, Debug, Default)]
pub struct GuardianEdit {
    pub g: Guardian,
    pub is_new: bool,
    /// The child (the patient being edited) and the family member picked, by full name.
    pub patient: String,
    pub member: String,
    pub is_guardian: bool,
    /// Index into `relationship_names`, if one is picked.
    pub relationship: Option<usize>,
}

/// 24.3's GuardianRelationship, by value (the fork's numbering in the model differs: it adds None and moves Father).
pub const RELATIONSHIPS: [&str; 23] = [
    "Father", "Mother", "Stepfather", "Stepmother", "Grandfather", "Grandmother", "Sitter", "Brother", "CareGiver", "FosterChild", "Guardian", "Grandparent",
    "Other", "Parent", "Stepchild", "Self", "Sibling", "Sister", "Spouse", "Child", "LifePartner", "Friend", "Grandchild",
];
const FATHER: GuardianRelationship = GuardianRelationship(0);
const MOTHER: GuardianRelationship = GuardianRelationship(1);
const CHILD: GuardianRelationship = GuardianRelationship(19);

/// The relationship names, sorted as the window lists them.
pub fn relationship_names() -> Vec<&'static str> {
    let mut v = RELATIONSHIPS.to_vec();
    v.sort();
    v
}

/// 24.3's name for a stored relationship value.
pub fn relationship_name(r: GuardianRelationship) -> &'static str {
    RELATIONSHIPS.get(r.0 as usize).copied().unwrap_or("")
}

/// Guardians.GetGuardianRelationshipStr (by 24.3's values).
pub fn relationship_abbr(r: GuardianRelationship) -> &'static str {
    const ABBR: [&str; 23] = ["(d)", "(m)", "(sf)", "(sm)", "(gf)", "(gm)", "(s)", "(br)", "(cg)", "(fc)", "(g)", "(gp)", "(o)", "(p)", "(sc)", "(se)", "(sb)", "(ss)", "(sp)", "(c)", "(lp)", "(f)", "(gc)"];
    ABBR.get(r.0 as usize).copied().unwrap_or("")
}

/// Patient.GetNameFirst: the preferred name when there is one, else the first name.
fn name_first(p: &Patient) -> String {
    if p.preferred.is_empty() {
        p.f_name.clone()
    } else {
        p.preferred.clone()
    }
}

/// Patient.GetNameFL.
fn name_fl(p: &Patient) -> String {
    crate::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)
}

/// Referrals.GetNameLF.
fn referral_lf(r: &Referral) -> String {
    let mut s = r.l_name.clone();
    if !r.f_name.is_empty() {
        s += &format!(", {}", r.f_name);
    }
    if !r.m_name.is_empty() {
        s += &format!(" {}", r.m_name);
    }
    if !r.title.is_empty() {
        s += &format!(", {}", r.title);
    }
    s
}

/// Patient.Age as Patients.GetFamily fills it (DateToAge: whole years to today; 0 before 1880).
fn age(b: NaiveDate, today: NaiveDate) -> i32 {
    if b.year() < 1880 {
        return 0;
    }
    let mut a = today.year() - b.year();
    if (today.month(), today.day()) < (b.month(), b.day()) {
        a -= 1;
    }
    a
}

impl Session {
    /// A double-click on the Family module's family list or on the patient information rows (gridFamily_CellDoubleClick,
    /// gridPat_CellDoubleClick): refused while the patient fills in forms at a reception terminal, then the permission,
    /// then the window.
    pub fn patient_edit_open_existing(&mut self, pat_num: i64, check_terminal: bool) -> Result<PatientEdit> {
        if check_terminal && self.db.rows("SELECT COUNT(*) FROM terminalactive WHERE PatNum = ?", (pat_num,))?[0][0].as_i64() > 0 {
            return fail("Patient is currently entering info at a reception terminal.  Please try again later.");
        }
        self.require(EnumPermType::PatientEdit)?;
        self.patient_edit_open(pat_num, false)
    }

    /// Family.GetNameInFamFirst / GetNameInFamFL: from the family, else from the patient's row.
    fn fam_name(&mut self, family: &[Patient], pat_num: i64, full: bool) -> Result<String> {
        let p = match family.iter().find(|p| p.pat_num == pat_num) {
            Some(p) => Some(p.clone()),
            None => self.db.select_one::<Patient>(pat_num)?,
        };
        Ok(p.map(|p| if full { name_fl(&p) } else { name_first(&p) }).unwrap_or_default())
    }

    /// FillGuardians: the patient's guardians (Guardians.Refresh, by relationship) and the list's lines
    /// (Patients.GetRelationships).
    pub fn patient_edit_fill_guardians(&mut self, e: &mut PatientEdit) -> Result<()> {
        e.guardians = self.db.select::<Guardian>("WHERE PatNumChild = ? ORDER BY Relationship", (e.pat.pat_num,))?;
        let family = e.family.clone();
        let mut lines = vec![];
        for g in e.guardians.clone() {
            lines.push(format!("{} {}", self.fam_name(&family, g.pat_num_guardian, false)?, relationship_abbr(g.relationship)));
        }
        e.guardian_lines = lines;
        Ok(())
    }

    /// Add Guardian (a new one for this patient) or a double-click on a line of the list.
    pub fn guardian_edit_open(&mut self, e: &PatientEdit, index: Option<usize>) -> Result<GuardianEdit> {
        let (g, is_new) = match index {
            Some(i) => (e.guardians[i].clone(), false),
            None => (Guardian { pat_num_child: e.pat.pat_num, ..Default::default() }, true),
        };
        let family = e.family.clone();
        let patient = self.fam_name(&family, g.pat_num_child, true)?;
        let member = if g.pat_num_guardian != 0 { self.fam_name(&family, g.pat_num_guardian, true)? } else { String::new() };
        let child_pos = self.db.select_one::<Patient>(g.pat_num_child)?.map(|p| p.position).unwrap_or_default();
        let is_guardian = if is_new { child_pos == PatientPosition::Child } else { g.is_guardian };
        let names = relationship_names();
        let relationship = names.iter().position(|n| *n == relationship_name(g.relationship));
        Ok(GuardianEdit { g, is_new, patient, member, is_guardian, relationship })
    }

    /// The guardian window's Pick (FrmFamilyMemberSelect).
    pub fn guardian_pick(&mut self, e: &PatientEdit, w: &mut GuardianEdit, pat_num: i64) -> Result<()> {
        w.g.pat_num_guardian = pat_num;
        let family = e.family.clone();
        w.member = self.fam_name(&family, pat_num, true)?;
        Ok(())
    }

    /// The guardian window's Save: a relationship not picked is saved as -1, as 24.3's IndexOf gives it. Adding one marks
    /// the list changed (put back on Cancel); editing one does not, as in 24.3.
    pub fn guardian_save(&mut self, e: &mut PatientEdit, w: &mut GuardianEdit) -> Result<()> {
        w.g.is_guardian = w.is_guardian;
        let names = relationship_names();
        w.g.relationship = GuardianRelationship(match w.relationship {
            Some(i) => RELATIONSHIPS.iter().position(|n| *n == names[i]).map_or(-1, |v| v as i64),
            None => -1,
        });
        if w.is_new {
            self.db.insert(&mut w.g)?;
            e.guardians_changed = true;
        } else {
            let old = self.db.select_one::<Guardian>(w.g.guardian_num)?.unwrap_or_default();
            // Guardians.Update writes every column.
            self.db.execute(
                "UPDATE guardian SET PatNumChild=?,PatNumGuardian=?,Relationship=?,IsGuardian=? WHERE GuardianNum=?",
                (w.g.pat_num_child, w.g.pat_num_guardian, w.g.relationship.0, w.g.is_guardian as i64, w.g.guardian_num),
            )?;
            let _ = old;
        }
        self.patient_edit_fill_guardians(e)
    }

    /// The guardian window's Delete: a new one is only closed; a saved one is deleted.
    pub fn guardian_delete(&mut self, e: &mut PatientEdit, w: &GuardianEdit) -> Result<bool> {
        if w.is_new {
            return Ok(false);
        }
        self.db.execute("DELETE FROM guardian WHERE GuardianNum = ?", (w.g.guardian_num,))?;
        self.patient_edit_fill_guardians(e)?;
        Ok(true)
    }

    /// Guardians.ExistForFamily: whether Defaults asks first.
    pub fn guardians_exist_for_family(&mut self, guarantor: i64) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM guardian WHERE PatNumChild IN (SELECT p.PatNum FROM patient p WHERE p.Guarantor=?)", (guarantor,))?[0][0].as_i64() != 0)
    }

    /// Defaults (Patients.SetDefaultRelationships with the position picked in the window): the eldest man and woman
    /// among the adults become each child's father and mother. The message when it changes nothing.
    pub fn guardian_defaults(&mut self, e: &mut PatientEdit) -> Result<Option<String>> {
        let today = self.today();
        let (mut adults, mut children) = (vec![], vec![]);
        for p in &e.family {
            let pos = if p.pat_num == e.pat.pat_num { e.pat.position } else { p.position };
            if pos == PatientPosition::Child {
                children.push(p.clone());
            } else {
                adults.push(p.clone());
            }
        }
        let (mut male, mut female): (Option<Patient>, Option<Patient>) = (None, None);
        for a in &adults {
            if a.gender == PatientGender::Male && male.as_ref().is_none_or(|m| age(a.birthdate, today) > age(m.birthdate, today)) {
                male = Some(a.clone());
            }
            if a.gender == PatientGender::Female && female.as_ref().is_none_or(|m| age(a.birthdate, today) > age(m.birthdate, today)) {
                female = Some(a.clone());
            }
        }
        if adults.is_empty() {
            return Ok(Some("No adults found.\r\nFamily relationships will not be changed.".into()));
        }
        if children.is_empty() {
            return Ok(Some("No children found.\r\nFamily relationships will not be changed.".into()));
        }
        if female.is_none() && male.is_none() {
            return Ok(Some("No male or female adults found.\r\nFamily relationships will not be changed.".into()));
        }
        if self.guardians_exist_for_family(e.pat.guarantor)? {
            self.db.execute("DELETE FROM guardian WHERE PatNumChild IN (SELECT p.PatNum FROM patient p WHERE p.Guarantor=?)", (e.pat.guarantor,))?;
        }
        for c in &children {
            for (parent, rel) in [(&female, MOTHER), (&male, FATHER)] {
                if let Some(p) = parent {
                    self.db.insert(&mut Guardian { pat_num_child: p.pat_num, pat_num_guardian: c.pat_num, relationship: CHILD, ..Default::default() })?;
                    self.db.insert(&mut Guardian { pat_num_child: c.pat_num, pat_num_guardian: p.pat_num, relationship: rel, is_guardian: true, ..Default::default() })?;
                }
            }
        }
        e.guardians_changed = true;
        self.patient_edit_fill_guardians(e)?;
        Ok(None)
    }

    /// Guardians.RevertChanges on Cancel after guardians were added or defaulted: the family's rows put back as they were
    /// when the window opened (Crud Sync: inserted again, updated, or deleted).
    pub(crate) fn guardians_revert(&mut self, e: &PatientEdit) -> Result<()> {
        let nums: Vec<String> = e.family.iter().map(|p| p.pat_num.to_string()).collect();
        if nums.is_empty() {
            return Ok(());
        }
        let db_rows = self.db.select::<Guardian>(&format!("WHERE PatNumChild IN ({})", nums.join(",")), ())?;
        for d in &db_rows {
            if !e.guardians_fam_old.iter().any(|o| o.guardian_num == d.guardian_num) {
                self.db.execute("DELETE FROM guardian WHERE GuardianNum = ?", (d.guardian_num,))?;
            }
        }
        for o in &e.guardians_fam_old {
            match db_rows.iter().find(|d| d.guardian_num == o.guardian_num) {
                Some(d) => {
                    self.db.update(o, d)?;
                }
                None => {
                    // Crud Sync inserts a missing row again with a new key.
                    let mut n = o.clone();
                    n.guardian_num = 0;
                    self.db.insert(&mut n)?;
                }
            }
        }
        Ok(())
    }

    /// FillReferrals (Referrals.GetReferralText without the box's width): the oldest referred-from source, its kind, and
    /// how many more there are.
    pub fn patient_edit_fill_referrals(&mut self, e: &mut PatientEdit) -> Result<()> {
        let attaches = self.db.select::<RefAttach>("WHERE PatNum = ? ORDER BY ItemOrder", (e.pat.pat_num,))?;
        let from: Vec<&RefAttach> = attaches.iter().filter(|a| a.ref_type == ReferralType::RefFrom).collect();
        e.referred_from = String::new();
        let Some(first) = from.first() else { return Ok(()) };
        let Some(r) = self.db.select_one::<Referral>(first.referral_num)? else {
            return fail("Could not retrieve referral. Please run Database Maintenance or call support.");
        };
        let kind = if r.pat_num > 0 {
            " (patient)"
        } else if r.is_doctor {
            " (doctor)"
        } else {
            ""
        };
        let more = if from.len() > 1 { format!(" (+{} more)", from.len() - 1) } else { String::new() };
        e.referred_from = format!("{}{kind}{more}", referral_lf(&r));
        Ok(())
    }

    /// The Referred From button after "No" to "Is the referral source an existing patient?" and a referral picked
    /// (FrmReferralSelect): the attachment, its entry, the box filled again.
    pub fn patient_edit_attach_referral(&mut self, e: &mut PatientEdit, referral_num: i64) -> Result<()> {
        self.require(EnumPermType::RefAttachAdd)?;
        let Some(r) = self.db.select_one::<Referral>(referral_num)? else { return Ok(()) };
        let max = self.db.rows("SELECT IFNULL(MAX(ItemOrder),0) FROM refattach WHERE PatNum = ?", (e.pat.pat_num,))?[0][0].as_i64();
        let mut a = RefAttach {
            referral_num,
            pat_num: e.pat.pat_num,
            ref_type: ReferralType::RefFrom,
            ref_date: self.today(),
            is_transition_of_care: r.is_doctor,
            item_order: max as i32 + 1,
            ..Default::default()
        };
        self.db.insert(&mut a)?;
        let text = format!("Referred From {}", crate::x837::referral_name_fl(&r));
        security_log::write(&mut self.db, &self.user, EnumPermType::RefAttachAdd, e.pat.pat_num, &text, 0)?;
        self.patient_edit_fill_referrals(e)
    }

    /// View beside a masked SS#: the number shown and editable, and its entry. Nothing when the box was changed.
    pub fn patient_edit_view_ssn(&mut self, e: &mut PatientEdit) -> Result<()> {
        if e.ssn != e.masked_ssn_old && e.ssn != e.old.ssn {
            return Ok(());
        }
        e.ssn = crate::format::ssn(&e.old.ssn, false);
        e.ssn_read_only = false;
        security_log::write(&mut self.db, &self.user, EnumPermType::PatientSSNView, e.pat.pat_num, "Social Security Number unmasked in Patient Edit", 0)?;
        Ok(())
    }

    /// View beside a masked birthdate.
    pub fn patient_edit_view_birthdate(&mut self, e: &mut PatientEdit) -> Result<()> {
        security_log::write(&mut self.db, &self.user, EnumPermType::PatientDOBView, e.pat.pat_num, "Date of birth unmasked in Patient Edit", 0)?;
        e.birth_masked = false;
        Ok(())
    }

    /// The sites the site box offers (Sites, by description).
    pub fn patient_edit_sites(&mut self) -> Result<Vec<Site>> {
        Ok(self.db.select::<Site>("ORDER BY Description", ())?)
    }

    /// Sites.FindMatchSiteNum: 0 for blank, -1 when no site has the description (case ignored).
    pub(crate) fn find_match_site(&mut self, text: &str) -> Result<i64> {
        if text.is_empty() {
            return Ok(0);
        }
        let lower = text.to_lowercase();
        Ok(self.patient_edit_sites()?.into_iter().find(|s| s.description.to_lowercase() == lower).map_or(-1, |s| s.site_num))
    }

    pub(crate) fn site_description(&mut self, site_num: i64) -> Result<String> {
        Ok(if site_num == 0 { String::new() } else { self.db.select_one::<Site>(site_num)?.map(|s| s.description).unwrap_or_default() })
    }

    /// RequiredFields.GetRequiredFields with their conditions (ordered as 24.3's caches order them), less the ones whose
    /// boxes this database's settings hide.
    pub(crate) fn patient_required_fields(&mut self) -> Result<Vec<(RequiredField, Vec<RequiredFieldCondition>)>> {
        let ehr = self.pa_on("ShowFeatureEhr")?;
        let trophy = self.db.rows("SELECT COUNT(*) FROM program WHERE ProgName='TrophyEnhanced' AND Enabled=1", ())?[0][0].as_i64() > 0;
        let hide_hosp = self.pa_on("EasyHideHospitals")?;
        let hide_ph = self.pa_on("EasyHidePublicHealth")?;
        let mut out = vec![];
        for f in self.db.select::<RequiredField>("WHERE FieldType = ? ORDER BY FieldType,FieldName", (RequiredFieldType::PatientInfo.0,))? {
            let n = f.field_name.as_str();
            let drop = matches!(n, "InsuranceSubscriber" | "InsuranceSubscriberID" | "Carrier" | "InsurancePhone" | "GroupName" | "GroupNum" | "EligibilityExceptCode")
                || (!ehr && matches!(n, "MothersMaidenFirstName" | "MothersMaidenLastName" | "DateTimeDeceased"))
                || (!trophy && n == "TrophyFolder")
                || (hide_hosp && matches!(n, "Ward" | "AdmitDate" | "DischargeDate"))
                || (hide_ph && matches!(n, "Race" | "Ethnicity" | "County" | "Site" | "GradeLevel" | "TreatmentUrgency" | "ResponsibleParty" | "SexualOrientation" | "GenderIdentity"));
            if drop {
                continue;
            }
            let conds = self.db.select::<RequiredFieldCondition>("WHERE RequiredFieldNum = ? ORDER BY ConditionType,RequiredFieldConditionNum", (f.required_field_num,))?;
            out.push((f, conds));
        }
        Ok(out)
    }

    /// SetRequiredFields: whether any required field (its conditions met) is blank or holds a value it may not.
    pub fn patient_required_missing(&mut self, e: &PatientEdit) -> Result<bool> {
        let fields = e.required.clone();
        let today = self.db.now()?.date();
        let hide_medicaid = self.pa_on("EasyHideMedicaid")?;
        let hide_hosp = e.lists.hide_hospitals;
        let ehr = self.pa_on("ShowFeatureEhr")?;
        let clinics = e.lists.clinics_enabled;
        let select_prov = self.pa_on("PriProvDefaultToSelectProv")?;
        let mut missing = false;
        for (f, conds) in &fields {
            let met = conditions_met(e, conds, today, hide_medicaid, hide_hosp, ehr, clinics);
            if !met {
                continue;
            }
            let p = &e.pat;
            let blank = |s: &str| s.is_empty();
            let miss = match f.field_name.as_str() {
                "Address" => blank(&p.address),
                "Address2" => blank(&p.address2),
                "AddressPhoneNotes" => blank(&p.addr_note),
                "AdmitDate" => crate::patient_select::pin_date(&e.admit_date).is_none_or(|d| d == MIN_DATE),
                "AskArriveEarly" => blank(&e.arrive_early),
                "BillingType" => !e.lists.billing_types.iter().any(|b| b.0 == p.billing_type),
                "Birthdate" => !(e.birth_masked && e.old.birthdate.year() >= 1880) && crate::patient_select::pin_date(&e.birthdate).is_none_or(|d| d == MIN_DATE),
                "ChartNumber" => blank(&p.chart_number),
                "City" => blank(&p.city),
                "Clinic" => p.clinic_num == 0,
                "CollegeName" => blank(&p.school_name),
                "County" => blank(&p.county),
                "CreditType" => blank(&p.credit_type),
                "DateFirstVisit" => crate::patient_select::pin_date(&e.first_visit).is_none_or(|d| d == MIN_DATE),
                "DateTimeDeceased" => blank(&e.deceased),
                "DischargeDate" => crate::patient_select::pin_date(&e.discharge_date).is_none_or(|d| d == MIN_DATE),
                "EmailAddress" => blank(&p.email),
                "EmergencyName" => blank(&e.note.ice_name),
                "EmergencyPhone" => blank(&e.note.ice_phone),
                "Employer" => blank(&e.employer),
                "FeeSchedule" => p.fee_sched == 0,
                "FirstName" => blank(&p.f_name),
                "Gender" => p.gender == PatientGender::Unknown,
                "GradeLevel" => p.grade_level.0 == 0,
                "HomePhone" => blank(&p.hm_phone),
                "Language" => e.language == 0,
                "LastName" => blank(&p.l_name),
                "MedicaidID" => blank(&p.medicaid_id),
                "MedicaidState" => {
                    let st = e.ehr.medicaid_state.clone();
                    let mut m = blank(&st);
                    if !st.is_empty() && !self.state_abbr_valid(&st)? {
                        m = true;
                    }
                    let len = self.medicaid_id_length(&st)?;
                    if len != 0 && len != p.medicaid_id.chars().count() as i64 {
                        m = true;
                    }
                    m
                }
                "MiddleInitial" => blank(&p.middle_i),
                "MothersMaidenFirstName" => blank(&e.ehr.mother_maiden_fname),
                "MothersMaidenLastName" => blank(&e.ehr.mother_maiden_lname),
                "PreferConfirmMethod" => p.prefer_confirm_method.0 == 0,
                "PreferContactMethod" => p.prefer_contact_method.0 == 0,
                "PreferRecallMethod" => p.prefer_recall_method.0 == 0,
                "PreferredName" => blank(&p.preferred),
                "PrimaryProvider" => select_prov && p.pri_prov == 0,
                "ReferredFrom" => blank(&e.referred_from),
                "ResponsibleParty" => p.respons_party == 0,
                "Salutation" => blank(&p.salutation),
                "SecondaryProvider" => p.sec_prov == 0,
                "Site" => blank(&e.site),
                "SocialSecurityNumber" => blank(&e.ssn),
                "State" => blank(&p.state) || (!p.state.is_empty() && !self.state_abbr_valid(&p.state)?),
                "StudentStatus" => false,
                "TextOK" => !e.txt_yes && !e.txt_no,
                "Title" => blank(&p.title),
                "TreatmentUrgency" => p.urgency.0 == 0,
                "TrophyFolder" => blank(&p.trophy_folder),
                "Ward" => blank(&p.ward),
                "WirelessPhone" => blank(&p.wireless_phone),
                "WorkPhone" => blank(&p.wk_phone),
                "Zip" => blank(&p.zip),
                // Race, Ethnicity, sexual orientation and gender identity are on the public health tab, whose editing is
                // not built; with that tab shown they count as filled.
                _ => false,
            };
            missing |= miss;
        }
        Ok(missing)
    }

    fn state_abbr_valid(&mut self, abbr: &str) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM stateabbr WHERE LOWER(Abbr) = LOWER(?)", (abbr.to_string(),))?[0][0].as_i64() > 0)
    }

    fn medicaid_id_length(&mut self, abbr: &str) -> Result<i64> {
        Ok(self.db.rows("SELECT MedicaidIDLength FROM stateabbr WHERE LOWER(Abbr) = LOWER(?) ORDER BY StateAbbrNum LIMIT 1", (abbr.to_string(),))?.first().map_or(0, |r| r[0].as_i64()))
    }

    /// The future scheduled appointments a change to Deceased offers to delete (Appointments.GetFutureSchedApts).
    pub(crate) fn future_sched_appts(&mut self, pat_num: i64) -> Result<Vec<Appointment>> {
        Ok(self.db.select::<Appointment>("WHERE PatNum = ? AND AptDateTime > NOW() AND AptStatus = ? ORDER BY AptDateTime", (pat_num, ApptStatus::Scheduled.0))?)
    }

    /// Appointments.Delete(aptNum, true): the appointment taken away and the appointment signals
    /// (Signalods.SetInvalidAppt for a deleted appointment, when it is in the refresh range).
    pub(crate) fn delete_appt_with_signal(&mut self, a: &Appointment) -> Result<()> {
        self.remove_appt(a)?;
        let days: i64 = self.pa_pref("ApptAutoRefreshRange")?.trim().parse().unwrap_or(0);
        let today = self.db.now()?.date();
        let in_range = days == -1 || (a.apt_date_time >= today.and_hms_opt(0, 0, 0).unwrap() && a.apt_date_time <= (today + chrono::TimeDelta::days(days)).and_hms_opt(0, 0, 0).unwrap());
        if in_range {
            let mut sigs = vec![(a.prov_num, "Provider")];
            if a.prov_hyg > 0 {
                sigs.push((a.prov_hyg, "Provider"));
            }
            if a.op > 0 {
                sigs.push((a.op, "Operatory"));
            }
            sigs.push((a.pat_num, "PatNum"));
            for (k, t) in sigs {
                self.db.insert(&mut Signalod { date_viewing: a.apt_date_time.date(), i_type: InvalidType::Appointment, f_key: k, f_key_type: t.into(), ..Default::default() })?;
            }
        }
        Ok(())
    }

    /// PhoneNumbers.SyncPats: the patients' home, work and wireless numbers written again to the phone number table.
    pub(crate) fn phone_sync_pats(&mut self, pats: &[Patient]) -> Result<()> {
        if pats.is_empty() {
            return Ok(());
        }
        let nums: Vec<String> = pats.iter().map(|p| p.pat_num.to_string()).collect();
        self.db.execute(&format!("DELETE FROM phonenumber WHERE PatNum IN ({}) AND PhoneType!={}", nums.join(","), PhoneType::Other.0), ())?;
        for p in pats {
            for (t, v) in [(PhoneType::HmPhone, &p.hm_phone), (PhoneType::WkPhone, &p.wk_phone), (PhoneType::WirelessPhone, &p.wireless_phone)] {
                let digits: String = v.chars().filter(|c| c.is_ascii_digit()).collect::<String>().trim_start_matches(['0', '1']).to_string();
                if v.is_empty() || digits.is_empty() {
                    continue;
                }
                self.db.insert(&mut PhoneNumber { pat_num: p.pat_num, phone_number_val: v.clone(), phone_number_digits: digits, phone_type: t, ..Default::default() })?;
            }
        }
        Ok(())
    }
}

/// ConditionsAreMet, with the boxes as they are in the window.
fn conditions_met(e: &PatientEdit, conds: &[RequiredFieldCondition], today: NaiveDate, hide_medicaid: bool, hide_hosp: bool, ehr: bool, clinics: bool) -> bool {
    if conds.is_empty() {
        return true;
    }
    let mut met = false;
    let mut prev: Option<&str> = None;
    for (i, c) in conds.iter().enumerate() {
        let t = c.condition_type.as_str();
        if met && prev == Some(t) {
            continue;
        }
        if !met && prev.is_some() && prev != Some(t) {
            return false;
        }
        let same: Vec<&RequiredFieldCondition> = conds.iter().filter(|x| x.condition_type == c.condition_type).collect();
        let comparer = |val: &str| match c.operator {
            ConditionOperator::Equals => same.iter().any(|x| x.condition_value == val),
            ConditionOperator::NotEquals => !same.iter().any(|x| x.condition_value == val),
            _ => false,
        };
        let date_conds = |s: &str, skip: bool| -> bool {
            if skip {
                return true;
            }
            let Some(d) = crate::format::parse_date_time(s).or_else(|| crate::patient_select::pin_date(s).and_then(|d| d.and_hms_opt(0, 0, 0))) else { return false };
            let r: Vec<bool> = same.iter().map(|x| op_cmp(d.cmp(&crate::patient_select::pin_date(&x.condition_value).unwrap_or(MIN_DATE).and_hms_opt(0, 0, 0).unwrap()) as i32, x.operator, 0)).collect();
            if r.len() < 2 || same[1].condition_relationship == LogicalOperator::And {
                !r.contains(&false)
            } else {
                r.contains(&true)
            }
        };
        let medicaid = |val: &str| hide_medicaid || (c.operator == ConditionOperator::Equals && val.is_empty()) || (c.operator == ConditionOperator::NotEquals && !val.is_empty());
        let shown_date = |s: &str| crate::patient_select::pin_date(s).filter(|d| *d != MIN_DATE).map(|d| d.format("%-m/%-d/%Y 12:00:00 AM").to_string()).unwrap_or_default();
        met = match t {
            "AdmitDate" => date_conds(&shown_date(&e.admit_date), hide_hosp),
            "BillingType" => comparer(&e.pat.billing_type.to_string()),
            "Birthdate" => {
                let b = if e.birth_masked { Some(e.old.birthdate) } else { crate::patient_select::pin_date(&e.birthdate) };
                match b.filter(|d| d.year() >= 1880) {
                    None => false,
                    Some(b) => {
                        let mut a = today.year() - b.year();
                        if b > today.with_year(today.year() - a).unwrap_or(today) {
                            a -= 1;
                        }
                        let r: Vec<bool> = same.iter().map(|x| op_cmp(a, x.operator, x.condition_value.trim().parse().unwrap_or(0))).collect();
                        if r.len() < 2 || same[1].condition_relationship == LogicalOperator::And {
                            !r.contains(&false)
                        } else {
                            r.contains(&true)
                        }
                    }
                }
            }
            "Clinic" => !clinics || comparer(&e.pat.clinic_num.to_string()),
            "DateTimeDeceased" => date_conds(&e.deceased, !ehr),
            "DischargeDate" => date_conds(&shown_date(&e.discharge_date), hide_hosp),
            "Gender" => comparer(e.pat.gender.name()),
            "Language" => comparer(&if e.language == 0 { "None".to_string() } else { e.lists.languages.get(e.language - 1).map(|l| l.1.clone()).unwrap_or_default() }),
            "MedicaidID" => medicaid(&e.pat.medicaid_id),
            "MedicaidState" => medicaid(&e.ehr.medicaid_state),
            "PatientStatus" => comparer(super::status_name(e.pat.pat_status)),
            "Position" => comparer(e.pat.position.name()),
            "PrimaryProvider" => comparer(&e.pat.pri_prov.to_string()),
            "StudentStatus" => {
                let s = e.pat.student_status.as_str();
                let (n, f, p) = (s == "N" || s.is_empty(), s == "F", s == "P");
                if c.operator == ConditionOperator::Equals {
                    (n && c.condition_value == "Nonstudent") || (f && c.condition_value == "Fulltime") || (p && c.condition_value == "Parttime")
                } else {
                    !((n && same.iter().any(|x| x.condition_value == "Nonstudent")) || (f && same.iter().any(|x| x.condition_value == "Fulltime")) || (p && same.iter().any(|x| x.condition_value == "Parttime")))
                }
            }
            _ => false,
        };
        let _ = i;
        prev = Some(t);
    }
    met
}

/// RequiredFieldConditions.CondOpComparer.
fn op_cmp(a: i32, op: ConditionOperator, b: i32) -> bool {
    match op.0 {
        0 => a == b,
        1 => a != b,
        2 => a > b,
        3 => a < b,
        4 => a >= b,
        5 => a <= b,
        _ => false,
    }
}
