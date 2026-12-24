//! Lists > Medications (FormMedications / FormMedicationEdit), Allergies (FormAllergySetup / FormAllergyDefEdit),
//! Laboratories (FormLaboratories / FormLaboratoryEdit with turnarounds) and Employers (FormEmployers /
//! FrmEmployerEdit with Combine), with 24.3's checks, logs and signals.
use crate::{fail, security_log, Result, Session};
use cd_model::*;

fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
    s.db.insert(&mut sig)?;
    Ok(())
}

fn pref_num(s: &mut Session, name: &str) -> Result<i64> {
    Ok(s.db.pref(name)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

/// SnomedAllergy names, in order.
pub const SNOMED_ALLERGY: [&str; 10] = [
    "None", "AllergyToSubstance", "DrugAllergy", "DrugIntolerance", "FoodAllergy", "FoodIntolerance", "AdverseReactions", "AdverseReactionsToDrug",
    "AdverseReactionsToFood", "AdverseReactionsToSubstance",
];

/// A medication in the medication window.
#[derive(Clone, Debug, Default)]
pub struct MedEdit {
    pub med: Medication,
    pub is_new: bool,
    pub name: String,
    pub generic_name: String,
    pub notes: String,
    /// Notes are the generic's (read only) for a brand.
    pub is_generic: bool,
    pub brands: Vec<String>,
    pub patients: Vec<String>,
    pub allergy_patients: Vec<String>,
    pub rx_norm: String,
    pub can_edit: bool,
    /// "This medication had a missing generic name..." shown once on open.
    pub notice: Option<String>,
}

impl Session {
    // ---------------------------------------------------------------- Medications

    /// FillGridAllMedications: Drug Name, Generic Name, InUse, RxNorm ("(select)" when none), Notes for Generic. Names
    /// containing the search text (any case), by name.
    pub fn medications_rows(&mut self, search: &str) -> Result<Vec<(i64, Vec<String>, bool)>> {
        let all = self.db.select::<Medication>("ORDER BY MedName", ())?;
        let mut in_use: Vec<i64> = self
            .db
            .rows("SELECT MedicationNum FROM medicationpat WHERE MedicationNum!=0 UNION SELECT MedicationNum FROM allergydef WHERE MedicationNum!=0 UNION SELECT MedicationNum FROM eduresource WHERE MedicationNum!=0 GROUP BY MedicationNum", ())?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        let none = pref_num(self, "MedicationsIndicateNone")?;
        if none != 0 {
            in_use.push(none);
        }
        let up = search.to_uppercase();
        Ok(all
            .iter()
            .filter(|m| search.is_empty() || m.med_name.to_uppercase().contains(&up))
            .map(|m| {
                let generic = if m.medication_num == m.generic_num { String::new() } else { all.iter().find(|g| g.medication_num == m.generic_num).map(|g| g.med_name.clone()).unwrap_or_default() };
                let no_cui = m.rx_cui == 0;
                (
                    m.medication_num,
                    vec![
                        m.med_name.clone(),
                        generic,
                        if in_use.contains(&m.medication_num) { "X".into() } else { String::new() },
                        if no_cui { "(select)".into() } else { m.rx_cui.to_string() },
                        m.notes.clone(),
                    ],
                    no_cui,
                )
            })
            .collect())
    }

    /// Add Generic / Add Brand (the generic selected): MedicationDefEdit, the medication saved at once, then its window.
    pub fn medication_add(&mut self, generic_of: Option<i64>) -> Result<MedEdit> {
        self.require(EnumPermType::MedicationDefEdit)?;
        if let Some(g) = generic_of {
            let Some(gm) = self.db.select_one::<Medication>(g)? else { return fail("You must first highlight the generic medication from the list.  If it is not already on the list, then you must add it first.") };
            if gm.medication_num != gm.generic_num {
                return fail("The selected medication is not generic.");
            }
        }
        let mut m = Medication::default();
        self.db.insert(&mut m)?;
        // 24.3 keeps GenericNum in memory until Save; the row is updated then.
        m.generic_num = generic_of.unwrap_or(m.medication_num);
        let mut e = self.medication_load(m)?;
        e.is_new = true;
        Ok(e)
    }

    /// Double-click: the medication window.
    pub fn medication_open(&mut self, num: i64) -> Result<MedEdit> {
        let Some(m) = self.db.select_one::<Medication>(num)? else { return fail("An error occurred loading medication.") };
        self.medication_load(m)
    }

    fn medication_load(&mut self, mut m: Medication) -> Result<MedEdit> {
        let mut notice = None;
        if m.generic_num == 0 {
            m.generic_num = m.medication_num;
            notice = Some("This medication had a missing generic name.  The generic name has been set to the medication name.".to_string());
        }
        let is_generic = m.medication_num == m.generic_num;
        let (generic_name, notes, brands) = if is_generic {
            let brands = self.db.rows("SELECT MedName FROM medication WHERE GenericNum=? AND MedicationNum !=?", (m.medication_num, m.medication_num))?.iter().map(|r| r[0].as_str()).collect();
            (m.med_name.clone(), m.notes.clone(), brands)
        } else {
            let g = self.db.select_one::<Medication>(m.generic_num)?.unwrap_or_default();
            (g.med_name, g.notes, vec![])
        };
        let names = |s: &mut Session, sql: &str, n: i64| -> Result<Vec<String>> { Ok(s.db.rows(sql, (n,))?.iter().map(|r| r[0].as_str()).collect()) };
        let patients = names(self, "SELECT CONCAT(CONCAT(CONCAT(CONCAT(LName,', '),FName),' '),Preferred) FROM medicationpat,patient WHERE medicationpat.PatNum=patient.PatNum AND medicationpat.MedicationNum=?", m.medication_num)?;
        let mut allergy_patients = vec![];
        if m.medication_num != 0 {
            if let Some(a) = self.db.select::<AllergyDef>("WHERE MedicationNum = ?", (m.medication_num,))?.first() {
                allergy_patients = names(self, "SELECT CONCAT(CONCAT(CONCAT(CONCAT(LName,', '),FName),' '),Preferred) FROM allergy,patient WHERE allergy.PatNum=patient.PatNum AND allergy.AllergyDefNum=?", a.allergy_def_num)?;
            }
        }
        let rx_norm = self.db.rows("SELECT Description FROM rxnorm WHERE RxCui=? LIMIT 1", (m.rx_cui.to_string(),))?.first().map(|r| r[0].as_str()).unwrap_or_default();
        Ok(MedEdit {
            name: m.med_name.clone(),
            generic_name,
            notes,
            is_generic,
            brands,
            patients,
            allergy_patients,
            rx_norm,
            can_edit: self.has_permission(EnumPermType::MedicationDefEdit)?,
            notice,
            med: m,
            is_new: false,
        })
    }

    /// Medications.IsInUse: why it can't be deleted, or "".
    fn medication_in_use(&mut self, m: &Medication) -> Result<String> {
        if m.medication_num == m.generic_num && !self.db.rows("SELECT 1 FROM medication WHERE GenericNum=? AND MedicationNum !=?", (m.medication_num, m.medication_num))?.is_empty() {
            return Ok("You can not delete a medication that has brand names attached.".into());
        }
        let count = |s: &mut Session, t: &str| -> Result<i64> { Ok(s.db.rows(&format!("SELECT COUNT(*) FROM {t} WHERE MedicationNum=?"), (m.medication_num,))?[0][0].as_i64()) };
        if count(self, "medicationpat")? != 0 {
            return Ok("Not allowed to delete medication because it is in use by a patient".into());
        }
        if count(self, "allergydef")? != 0 {
            return Ok("Not allowed to delete medication because it is in use by an allergy".into());
        }
        if count(self, "eduresource")? != 0 {
            return Ok("Not allowed to delete medication because it is in use by an education resource".into());
        }
        if count(self, "rxalert")? != 0 {
            return Ok("Not allowed to delete medication because it is in use by an Rx alert".into());
        }
        if pref_num(self, "MedicationsIndicateNone")? == m.medication_num {
            return Ok("Not allowed to delete medication because it is in use by a medication".into());
        }
        Ok(String::new())
    }

    /// Delete (after "Delete this medication?" for an existing one), refused while in use.
    pub fn medication_delete(&mut self, e: &MedEdit) -> Result<()> {
        let why = self.medication_in_use(&e.med)?;
        if !why.is_empty() {
            return fail(why);
        }
        self.db.execute("DELETE from medication WHERE medicationNum = ?", (e.med.medication_num,))?;
        signal(self, InvalidType::Medications)
    }

    /// Save (after the RxNorm warning when there is none: the caller asks OK/Cancel).
    pub fn medication_save(&mut self, e: &mut MedEdit) -> Result<()> {
        if e.name.is_empty() {
            return fail("Not allowed to save a medication without a Drug Name.");
        }
        if e.med.rx_cui != 0 && self.db.rows("SELECT 1 FROM medication WHERE RxCui=? AND MedicationNum!=?", (e.med.rx_cui, e.med.medication_num))?.len() > 0 {
            return fail("A medication in the medication list is already using the selected RxNorm.\r\nPlease select a different RxNorm or use the other medication instead.");
        }
        let old = self.db.select_one::<Medication>(e.med.medication_num)?.unwrap_or_default();
        e.med.med_name = e.name.clone();
        e.med.notes = if e.med.medication_num == e.med.generic_num { e.notes.clone() } else { String::new() };
        self.db.update(&e.med, &old)?;
        self.db.execute("UPDATE medicationpat SET RxCui=? WHERE MedicationNum=?", (e.med.rx_cui, e.med.medication_num))?;
        e.is_new = false;
        signal(self, InvalidType::Medications)
    }

    /// Closing without Save: a new medication is deleted again (24.3's own message when it can't be).
    pub fn medication_cancel(&mut self, e: &MedEdit) -> Result<()> {
        if !e.is_new {
            return Ok(());
        }
        if !self.medication_in_use(&e.med)?.is_empty() {
            return fail("The medication failed to delete due to existing dependencies.");
        }
        self.db.execute("DELETE from medication WHERE medicationNum = ?", (e.med.medication_num,))?;
        Ok(())
    }

    // ---------------------------------------------------------------- Allergies

    /// FillGrid: Description, Hidden, by description.
    pub fn allergy_defs(&mut self, show_hidden: bool) -> Result<Vec<AllergyDef>> {
        let w = if show_hidden { "ORDER BY Description" } else { "WHERE IsHidden=0 ORDER BY Description" };
        Ok(self.db.select::<AllergyDef>(w, ())?)
    }

    /// Medications.GetDescription: the name, with the generic's in brackets for a brand.
    pub fn medication_description(&mut self, num: i64) -> Result<String> {
        let Some(m) = self.db.select_one::<Medication>(num)? else { return Ok(String::new()) };
        if m.generic_num == m.medication_num {
            return Ok(m.med_name);
        }
        Ok(match self.db.select_one::<Medication>(m.generic_num)? {
            Some(g) => format!("{}({})", m.med_name, g.med_name),
            None => m.med_name,
        })
    }

    /// Add: AllergyDefEdit permission first.
    pub fn allergy_def_new(&mut self) -> Result<AllergyDef> {
        self.require(EnumPermType::AllergyDefEdit)?;
        Ok(AllergyDef::default())
    }

    /// The allergy window's Save: description, one code only, the UNII rules; insert or update.
    pub fn allergy_def_save(&mut self, d: &mut AllergyDef, description: &str, unii: &str, has_medication: bool) -> Result<()> {
        if description.trim().is_empty() {
            return fail("Description cannot be blank.");
        }
        if !unii.is_empty() && has_medication {
            return fail("Only one code is allowed per allergy def.");
        }
        let bad: String = unii.chars().filter(|c| !"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".contains(*c)).collect();
        if !bad.is_empty() {
            return fail(format!("UNII code has invalid characters: {bad}"));
        }
        if !unii.is_empty() && unii.chars().count() != 10 {
            return fail("UNII code must be 10 characters in length.");
        }
        d.description = description.into();
        d.unii_code = unii.into();
        if d.allergy_def_num == 0 {
            self.db.insert(d)?;
        } else {
            let old = self.db.select_one::<AllergyDef>(d.allergy_def_num)?.unwrap_or_default();
            self.db.update(&*d, &old)?;
        }
        Ok(())
    }

    /// Delete: refused while patients, Rx alerts or the "none" preference use it; the caller then asks "Delete Allergy?".
    pub fn allergy_def_delete_check(&mut self, num: i64) -> Result<()> {
        let used = self.db.rows("SELECT COUNT(*) FROM allergy WHERE AllergyDefNum=?", (num,))?[0][0].as_i64() != 0
            || self.db.rows("SELECT COUNT(*) FROM rxalert WHERE AllergyDefNum=?", (num,))?[0][0].as_i64() != 0
            || pref_num(self, "AllergiesIndicateNone")? == num;
        if used {
            return fail("Cannot delete allergies in use.");
        }
        Ok(())
    }

    pub fn allergy_def_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM allergydef WHERE AllergyDefNum = ?", (num,))?;
        Ok(())
    }

    /// Combine (two selected, after OK): AllergyDefs.Combine keeping the first, and its AllergyMerge entry.
    pub fn allergy_defs_combine(&mut self, keep: &AllergyDef, other: &AllergyDef) -> Result<()> {
        self.require(EnumPermType::AllergyMerge)?;
        let (k, c) = (keep.allergy_def_num, other.allergy_def_num);
        self.db.execute("UPDATE allergy SET AllergyDefNum = ? WHERE AllergyDefNum = ?", (k, c))?;
        self.db.execute("UPDATE reminderrule SET CriterionFK = ? WHERE ReminderCriterion = 2 AND CriterionFK = ?", (k, c))?;
        self.db.execute("UPDATE rxalert SET AllergyDefNum = ? WHERE AllergyDefNum = ?", (k, c))?;
        for r in self.db.rows("SELECT EhrTriggerNum,AllergyDefNumList FROM ehrtrigger WHERE LENGTH(AllergyDefNumList) > 0", ())? {
            let list: Vec<String> = r[1].as_str().split(' ').filter(|x| !x.is_empty()).map(String::from).collect();
            if !list.iter().any(|x| *x == c.to_string()) {
                continue;
            }
            let joined: String = list.iter().map(|x| format!(" {} ", if *x == c.to_string() { k.to_string() } else { x.clone() })).collect();
            self.db.execute("Update ehrtrigger SET AllergyDefNumList = ? WHERE EhrTriggerNum = ?", (joined, r[0].as_i64()))?;
        }
        self.db.execute("Delete FROM allergydef WHERE AllergyDefNum = ?", (c,))?;
        let user = self.user.clone();
        let text = format!("Allergy with name {} was merged with {}", other.description, keep.description);
        security_log::write(&mut self.db, &user, EnumPermType::AllergyMerge, 0, &text, 0)
    }

    // ---------------------------------------------------------------- Laboratories

    /// FillGrid: Description, Phone, Hidden, Notes, by description.
    pub fn laboratories(&mut self) -> Result<Vec<Laboratory>> {
        Ok(self.db.select::<Laboratory>("ORDER BY Description", ())?)
    }

    pub fn lab_turnarounds(&mut self, lab: i64) -> Result<Vec<LabTurnaround>> {
        Ok(self.db.select::<LabTurnaround>("WHERE LaboratoryNum = ?", (lab,))?)
    }

    /// The custom lab slip sheets offered (Default first).
    pub fn lab_slips(&mut self) -> Result<Vec<(i64, String)>> {
        Ok(self.db.rows("SELECT SheetDefNum,Description FROM sheetdef WHERE SheetType=? ORDER BY Description", (SheetTypeEnum::LabSlip.0,))?.iter().map(|r| (r[0].as_i64(), r[1].as_str())).collect())
    }

    /// The turnaround window's Save checks.
    pub fn lab_turnaround_check(description: &str, published: &str, actual: &str) -> Result<(i32, i32)> {
        let num = |t: &str| -> Option<i32> { if t.trim().is_empty() { Some(0) } else { t.trim().parse::<i32>().ok().filter(|n| (0..=255).contains(n)) } };
        let (Some(p), Some(a)) = (num(published), num(actual)) else { return fail("Please fix data entry errors first.") };
        if a == 0 {
            return fail("Actual Days cannot be zero.");
        }
        if description.is_empty() {
            return fail("Please enter a description.");
        }
        Ok((p, a))
    }

    /// The laboratory window's Save: description required; insert or update, then the turnarounds replaced.
    pub fn laboratory_save(&mut self, l: &mut Laboratory, turnarounds: &mut [LabTurnaround]) -> Result<()> {
        if l.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        if l.laboratory_num == 0 {
            self.db.insert(l)?;
        } else {
            let old = self.db.select_one::<Laboratory>(l.laboratory_num)?.unwrap_or_default();
            self.db.update(&*l, &old)?;
        }
        self.db.execute("DELETE FROM labturnaround WHERE LaboratoryNum=?", (l.laboratory_num,))?;
        for t in turnarounds.iter_mut() {
            t.laboratory_num = l.laboratory_num;
            t.lab_turnaround_num = 0;
            self.db.insert(t)?;
        }
        Ok(())
    }

    /// Delete (after "Delete this entire Laboratory?"): refused while lab cases use it, naming up to 30 patients.
    pub fn laboratory_delete(&mut self, num: i64) -> Result<()> {
        let pats = self.db.rows("SELECT LName,FName FROM patient,labcase WHERE patient.PatNum=labcase.PatNum AND LaboratoryNum =? LIMIT 30", (num,))?;
        if !pats.is_empty() {
            let list: String = pats.iter().map(|r| format!("\r{}, {}", r[0].as_str(), r[1].as_str())).collect();
            return fail(format!("Cannot delete Laboratory because cases exist for{list}"));
        }
        self.db.execute("DELETE FROM laboratory WHERE LaboratoryNum = ?", (num,))?;
        Ok(())
    }

    // ---------------------------------------------------------------- Employers

    /// FillGrid: every employer, sorted by name (List.Sort with the culture comparison).
    pub fn employers(&mut self) -> Result<Vec<Employer>> {
        let mut v = self.db.select::<Employer>("ORDER BY EmployerNum", ())?;
        crate::dotnet_sort::sort_by(&mut v, |a, b| crate::format::compare_codes(&a.emp_name, &b.emp_name));
        Ok(v)
    }

    fn ins_log(&mut self, field: &str, old: &str, new: &str, log_type: InsEditLogType, f_key: i64, descript: &str) -> Result<()> {
        let mut l = InsEditLog { f_key, log_type, field_name: field.into(), old_value: old.into(), new_value: new.into(), user_num: self.user.user_num, description: descript.into(), ..Default::default() };
        self.db.insert(&mut l)?;
        Ok(())
    }

    fn employer_fields(e: &Employer) -> [(&'static str, String); 8] {
        [
            ("EmployerNum", e.employer_num.to_string()),
            ("EmpName", e.emp_name.clone()),
            ("Address", e.address.clone()),
            ("Address2", e.address2.clone()),
            ("City", e.city.clone()),
            ("State", e.state.clone()),
            ("Zip", e.zip.clone()),
            ("Phone", e.phone.clone()),
        ]
    }

    /// The employer window's Save: a name required; a new one is logged before its insert (24.3 logs key 0) and gets an
    /// EmployerCreate entry; an edit logs the changed fields.
    pub fn employer_save(&mut self, e: &mut Employer, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return fail("Please enter an employer name.");
        }
        let old = e.clone();
        e.emp_name = name.into();
        if e.employer_num == 0 {
            self.ins_log("EmployerNum", "NEW", "0", InsEditLogType::Employer, 0, &e.emp_name.clone())?;
            self.db.insert(e)?;
            let mut t = format!("Creating 'EmployerNum #{}:\r\n   Employer Name: {}\r\n", e.employer_num, e.emp_name);
            if !e.phone.is_empty() {
                t += &format!("   Phone: {}\r\n", e.phone);
            }
            if !e.address.is_empty() {
                t += &format!("   Address: {}'\r\n", e.address);
            }
            let user = self.user.clone();
            return security_log::write(&mut self.db, &user, EnumPermType::EmployerCreate, 0, &t, 0);
        }
        self.db.update(&*e, &old)?;
        for ((f, nv), (_, ov)) in Self::employer_fields(e).iter().zip(Self::employer_fields(&old).iter()) {
            if nv != ov {
                self.ins_log(f, ov, nv, InsEditLogType::Employer, e.employer_num, &e.emp_name.clone())?;
            }
        }
        Ok(())
    }

    fn employer_delete_rows(&mut self, e: &Employer) -> Result<()> {
        self.db.execute("DELETE from employer WHERE EmployerNum = ?", (e.employer_num,))?;
        for (f, v) in Self::employer_fields(e) {
            self.ins_log(f, &v, "DELETED", InsEditLogType::Employer, e.employer_num, &e.emp_name.clone())?;
        }
        Ok(())
    }

    /// Delete: refused while patients or plans use it (naming them); the caller then asks "Delete Employer?".
    pub fn employer_delete_check(&mut self, e: &Employer) -> Result<()> {
        let pats: Vec<String> = self.db.rows("SELECT CONCAT(CONCAT(LName,', '),FName) FROM patient WHERE EmployerNum = ?", (e.employer_num,))?.iter().map(|r| r[0].as_str()).collect();
        if !pats.is_empty() {
            return fail(format!("Not allowed to delete this employer because it it attached to the following patients.  You should combine employers instead.\r\n\r\n{}", pats.join("\r\n")));
        }
        let plans: Vec<String> = self
            .db
            .rows(
                "SELECT carrier.CarrierName,CONCAT(CONCAT(patient.LName,', '),patient.FName) FROM insplan LEFT JOIN inssub ON insplan.PlanNum=inssub.PlanNum LEFT JOIN patient ON inssub.Subscriber=patient.PatNum LEFT JOIN carrier ON insplan.CarrierNum=carrier.CarrierNum WHERE insplan.EmployerNum = ?",
                (e.employer_num,),
            )?
            .iter()
            .map(|r| format!("{}: {}", r[1].as_str(), r[0].as_str()))
            .collect();
        if !plans.is_empty() {
            return fail(format!("Not allowed to delete this employer because it is attached to the following insurance plans.  You should combine employers instead.\r\n\r\n{}", plans.join("\r\n")));
        }
        Ok(())
    }

    pub fn employer_delete(&mut self, e: &Employer) -> Result<()> {
        self.employer_delete_rows(e)
    }

    /// Combine (after OK): patients and plans moved to the first selected, each plan logged, the others deleted.
    pub fn employers_combine(&mut self, nums: &[i64]) -> Result<()> {
        let Some(&keep) = nums.first() else { return Ok(()) };
        for &n in &nums[1..] {
            for r in self.db.rows("SELECT PatNum FROM patient WHERE EmployerNum = ?", (n,))? {
                self.db.execute("UPDATE patient SET EmployerNum = ? WHERE PatNum = ?", (keep, r[0].as_i64()))?;
            }
            for p in self.db.select::<InsPlan>("WHERE EmployerNum = ?", (n,))? {
                self.db.execute("UPDATE insplan SET EmployerNum = ? WHERE PlanNum = ?", (keep, p.plan_num))?;
                let d = format!("{} - {}", p.group_num, p.group_name);
                self.ins_log("EmployerNum", &n.to_string(), &keep.to_string(), InsEditLogType::InsPlan, p.plan_num, &d)?;
            }
            if let Some(e) = self.db.select_one::<Employer>(n)? {
                self.employer_delete_rows(&e)?;
            }
        }
        Ok(())
    }

    /// Closing the employers window: the Employers signal.
    pub fn employers_close(&mut self) -> Result<()> {
        signal(self, InvalidType::Employers)
    }
}
