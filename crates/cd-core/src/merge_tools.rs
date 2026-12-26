//! Tools > Misc Tools merge windows: Merge Patients (FormPatientMerge with Patients.MergeTwoPatients), Merge Providers
//! (FormProviderMerge), Merge Referrals (FormReferralMerge), Merge Medications (FormMedicationMerge), Merge Billing
//! Types (FormBillingTypeMerge), Merge Image Categories (FormImageCatMerge) and Merge Discount Plans
//! (FormDiscountPlanMerge), with 24.3's checks, questions, queries, logs and signals.
use crate::images::Storage;
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// Patients.StringArrayPatNumForeignKeys: every PatNum column re-pointed to the patient merged into.
pub const PAT_NUM_FOREIGN_KEYS: &[&str] = &[
    "adjustment.PatNum", "allergy.PatNum", "appointment.PatNum", "apptgeneralmessagesent.PatNum", "apptremindersent.PatNum",
    "apptthankyousent.PatNum", "apptnewpatthankyousent.PatNum", "asapcomm.PatNum", "carecreditwebresponse.PatNum", "claim.PatNum",
    "claimproc.PatNum", "clinicerx.PatNum", "commlog.PatNum", "commoptout.PatNum", "confirmationrequest.PatNum", "creditcard.PatNum",
    "custrefentry.PatNumCust", "custrefentry.PatNumRef", "disease.PatNum", "eclipboardimagecapture.PatNum", "ehramendment.PatNum",
    "ehrcareplan.PatNum", "ehrlab.PatNum", "ehrmeasureevent.PatNum", "ehrnotperformed.PatNum", "ehrprovkey.PatNum",
    "ehrquarterlykey.PatNum", "ehrsummaryccd.PatNum", "emailmessage.PatNum", "emailmessage.PatNumSubj", "emailsecure.PatNum",
    "encounter.PatNum", "erxlog.PatNum", "eservicelog.PatNum", "etrans.PatNum", "familyhealth.PatNum", "erouting.PatNum",
    "formpat.PatNum", "guardian.PatNumChild", "guardian.PatNumGuardian", "hiequeue.PatNum", "histappointment.PatNum",
    "hl7msg.PatNum", "inssub.Subscriber", "installmentplan.PatNum", "intervention.PatNum", "labcase.PatNum", "labpanel.PatNum",
    "medicalorder.PatNum", "medicationpat.PatNum", "medlab.PatNum", "mount.PatNum", "mobileappdevice.PatNum",
    "mobiledatabyte.PatNum", "msgtopaysent.PatNum", "orthocase.PatNum", "orthohardware.PatNum", "orthochartrow.PatNum",
    "patrestriction.PatNum", "patient.ResponsParty", "patient.SuperFamily", "patientportalinvite.PatNum", "patplan.PatNum",
    "payconnectresponseweb.PatNum", "payment.PatNum", "payortype.PatNum", "payplan.Guarantor", "payplan.PatNum",
    "payplancharge.Guarantor", "payplancharge.PatNum", "paysplit.PatNum", "perioexam.PatNum", "phonenumber.PatNum", "popup.PatNum",
    "procedurelog.PatNum", "procnote.PatNum", "proctp.PatNum", "promotionlog.PatNum", "providererx.PatNum", "question.PatNum",
    "reactivation.PatNum", "recurringcharge.PatNum", "refattach.PatNum", "registrationkey.PatNum", "repeatcharge.PatNum",
    "reqstudent.PatNum", "rxpat.PatNum", "screenpat.PatNum", "sheet.PatNum", "smsfrommobile.PatNum", "smstomobile.PatNum",
    "statement.PatNum", "terminalactive.PatNum", "toothinitial.PatNum", "treatplan.PatNum", "treatplan.ResponsParty",
    "treatplanparam.PatNum", "vaccinepat.PatNum", "vitalsign.PatNum", "webschedrecall.PatNum", "xchargetransaction.PatNum",
    "xwebresponse.PatNum",
];

/// Providers.Merge's list of ProvNum columns.
pub const PROV_NUM_FOREIGN_KEYS: &[&str] = &[
    "adjustment.ProvNum", "appointment.ProvNum", "appointment.ProvHyg", "apptviewitem.ProvNum", "claim.ProvTreat", "claim.ProvBill",
    "claim.ReferringProv", "claim.ProvOrderOverride", "claimproc.ProvNum", "clinic.DefaultProv", "clinic.InsBillingProv",
    "dispsupply.ProvNum", "ehrnotperformed.ProvNum", "emailmessage.ProvNumWebMail", "encounter.ProvNum",
    "equipment.ProvNumCheckedOut", "erxlog.ProvNum", "evaluation.InstructNum", "evaluation.StudentNum", "fee.ProvNum",
    "intervention.ProvNum", "labcase.ProvNum", "medicalorder.ProvNum", "medicationpat.ProvNum", "operatory.ProvDentist",
    "operatory.ProvHygienist", "orthocase.ProvNum", "patient.PriProv", "patient.SecProv", "payplancharge.ProvNum",
    "paysplit.ProvNum", "perioexam.ProvNum", "proccodenote.ProvNum", "procedurecode.ProvNumDefault", "procedurelog.ProvNum",
    "procedurelog.ProvOrderOverride", "provider.ProvNumBillingOverride", "providerident.ProvNum", "refattach.ProvNum",
    "reqstudent.ProvNum", "reqstudent.InstructorNum", "rxpat.ProvNum", "schedule.ProvNum", "userod.ProvNum",
    "vaccinepat.ProvNumAdminister", "vaccinepat.ProvNumOrdering",
];

const DOSE_SPOT_OID: &str = "2.16.840.1.113883.3.4337.25128";

/// Patients.GetNameFLFormal: Title First M Last, the blank parts left out.
pub fn name_fl_formal(p: &Patient) -> String {
    [p.title.as_str(), p.f_name.as_str(), p.middle_i.as_str(), p.l_name.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ")
}

/// DateTime.ToShortDateString for en-US.
fn short_date(d: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    format!("{}/{}/{}", d.month(), d.day(), d.year())
}

/// Referrals.GetNameLF: Last, First Middle, Title.
pub fn referral_name_lf(r: &Referral) -> String {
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

/// One patient field both patients have with different values: MergeTwoPatients asks Yes (take the from value), No
/// (keep the into value) or Cancel (stop the merge).
#[derive(Clone, Debug)]
pub struct FieldConflict {
    pub field_name: String,
    pub value_into: String,
    pub value_from: String,
}

impl FieldConflict {
    /// The question's text.
    pub fn question(&self) -> String {
        format!(
            "The two patients being merged have different values set for the patient field:\r\n\"{}\"\r\n\r\nThe merge into patient has the value: \"{}\"\r\nThe merge from patient has the value: \"{}\"\r\n\r\nWould you like to overwrite the merge into value with the merge from value?\r\n(Cancel will abort the merge)",
            self.field_name, self.value_into, self.value_from
        )
    }
}

/// What butMerge_Click asks before merging patients, in order; each Yes/No question must be answered Yes.
#[derive(Clone, Debug, Default)]
pub struct PatMergeQuestions {
    /// "Both patients have discount plans..." (Yes/No), when both have one.
    pub both_discount: Option<String>,
    /// The name/birthdate mismatch question, or the plain "Merge the patient at the bottom..." question.
    pub confirm: String,
    /// The from patient is a guarantor of a family of more than one.
    pub guarantor: Option<String>,
}

impl Session {
    // ---- Merge Patients ----

    /// FormPatientMerge's patient box text: the formal name and the short birthdate.
    pub fn merge_pat_display(&mut self, pat_num: i64) -> Result<(String, String)> {
        let Some(p) = self.db.select_one::<Patient>(pat_num)? else { return fail("Patient not found.") };
        Ok((name_fl_formal(&p), short_date(p.birthdate)))
    }

    /// butMerge_Click's checks (a refusal is an error with 24.3's message) and the questions to ask.
    pub fn merge_pat_check(&mut self, to: i64, from: i64) -> Result<PatMergeQuestions> {
        if to == from {
            return fail("Cannot merge a patient account into itself. Please select a different patient to merge from.");
        }
        let has_dp = |s: &mut Session, p: i64| -> Result<bool> { Ok(s.db.rows("SELECT COUNT(*) FROM discountplansub WHERE PatNum=?", (p,))?[0][0].as_i64() > 0) };
        let plans = |s: &mut Session, p: i64| -> Result<i64> { Ok(s.db.rows("SELECT COUNT(*) FROM patplan WHERE PatNum=?", (p,))?[0][0].as_i64()) };
        let from_dp = has_dp(self, from)?;
        let to_dp = has_dp(self, to)?;
        if (plans(self, to)? > 0 && from_dp) || (plans(self, from)? > 0 && to_dp) {
            return fail("Cannot merge patients that have both insurance plans and discount plans. One patient must drop their insurance plan or discount plan.");
        }
        let mut q = PatMergeQuestions::default();
        if to_dp && from_dp {
            q.both_discount = Some("Both patients have discount plans, the patient at the top will keep their original discount plan. Continue?".into());
        }
        let Some(pt) = self.db.select_one::<Patient>(to)? else { return fail("Patient not found.") };
        let Some(pf) = self.db.select_one::<Patient>(from)? else { return fail("Patient not found.") };
        if pf.f_name.trim().to_lowercase() != pt.f_name.trim().to_lowercase() || pf.l_name.trim().to_lowercase() != pt.l_name.trim().to_lowercase() || pf.birthdate != pt.birthdate {
            // Patients.GetNameFLnoPref(LName,FName,""): First Last.
            let fl = |p: &Patient| if p.f_name.is_empty() { p.l_name.clone() } else { format!("{} {}", p.f_name, p.l_name) };
            q.confirm = format!(
                "The two patients do not have the same first name, last name, and birthdate.\r\n\r\nInto patient name: {}, Into patient birthdate: {}\r\nFrom patient name: {}, From patient birthdate: {}\r\n\r\nMerge the patient on the bottom into the patient shown on the top?",
                fl(&pt), short_date(pt.birthdate), fl(&pf), short_date(pf.birthdate)
            );
        } else {
            q.confirm = "Merge the patient at the bottom into the patient shown at the top?".into();
        }
        if pf.pat_num == pf.guarantor && self.db.rows("SELECT COUNT(*) FROM patient WHERE Guarantor=?", (pf.pat_num,))?[0][0].as_i64() > 1 {
            q.guarantor = Some("The patient you have chosen to merge from is a guarantor.  Merging this patient into another account will cause all family members of the patient being merged from to be moved into the same family as the patient account being merged into.\r\nDo you wish to continue with the merge?".into());
        }
        Ok(q)
    }

    /// MergeTwoPatients' patient field comparison: the fields both patients have with different values, in order.
    pub fn merge_pat_field_conflicts(&mut self, to: i64, from: i64) -> Result<Vec<FieldConflict>> {
        let to_fields = self.db.select::<PatField>("WHERE PatNum = ?", (to,))?;
        let from_fields = self.db.select::<PatField>("WHERE PatNum = ?", (from,))?;
        let mut out = vec![];
        for f in &from_fields {
            for t in &to_fields {
                if f.field_name == t.field_name && f.field_value != t.field_value {
                    out.push(FieldConflict { field_name: f.field_name.clone(), value_into: t.field_value.clone(), value_from: f.field_value.clone() });
                }
            }
        }
        Ok(out)
    }

    /// FormPatientMerge's merge after the questions: MergeTwoPatients with the field answers (true = Yes, take the
    /// from value; one per conflict in order), the task signals, the documents moved, the log entry. Returns the
    /// number of A to Z files that could not be copied.
    pub fn merge_patients(&mut self, to: i64, from: i64, take_from: &[bool]) -> Result<usize> {
        if to == from {
            return Ok(0);
        }
        let Some(pt) = self.db.select_one::<Patient>(to)? else { return fail("Patient not found.") };
        let Some(pf) = self.db.select_one::<Patient>(from)? else { return fail("Patient not found.") };
        // Tasks.RefreshPatientTickets before the merge (it re-points Task.KeyNum).
        let tasks: Vec<i64> = self
            .db
            .rows("SELECT TaskNum FROM task WHERE ObjectType=? AND KeyNum=? AND TaskStatus!=2 ORDER BY DateTimeEntry", (TaskObjectType::Patient.0, from))?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        // The patient fields: the answers decide; fields the into patient lacks move over.
        let to_fields = self.db.select::<PatField>("WHERE PatNum = ?", (to,))?;
        let from_fields = self.db.select::<PatField>("WHERE PatNum = ?", (from,))?;
        let mut to_delete = vec![];
        let mut to_update = vec![];
        let mut answer = take_from.iter();
        for f in &from_fields {
            let mut matched = false;
            for t in &to_fields {
                if f.field_name == t.field_name {
                    matched = true;
                    if f.field_value != t.field_value && *answer.next().unwrap_or(&false) {
                        let mut n = f.clone();
                        n.pat_num = to;
                        to_update.push((n, f.clone()));
                        to_delete.push(t.pat_field_num);
                    }
                }
            }
            if !matched {
                let mut n = f.clone();
                n.pat_num = to;
                to_update.push((n, f.clone()));
            }
        }
        self.merge_pat_point_of_no_return(&pt, &pf, &to_delete, &to_update)?;
        // FormPatientMerge after a successful merge.
        let mut sig = Signalod { i_type: InvalidType::TaskPatient, f_key_type: "Undefined".into(), f_key: to, ..Default::default() };
        self.db.insert(&mut sig)?;
        for t in &tasks {
            let mut s = Signalod { i_type: InvalidType::Task, f_key_type: "Task".into(), f_key: *t, ..Default::default() };
            self.db.insert(&mut s)?;
        }
        let mut failures = 0;
        if let Storage::LocalAtoZ(_) = self.image_storage()? {
            failures = self.merge_pat_atoz(&pt, &pf)?;
        }
        let user = self.user.clone();
        let text = format!("Patient: {}\r\nPatNum From: {}\r\nPatNum To: {}", crate::format::patient_fl(&pf), pf.pat_num, pt.pat_num);
        security_log::write(&mut self.db, &user, EnumPermType::PatientMerge, to, &text, 0)?;
        Ok(failures)
    }

    /// The A to Z part of FormPatientMerge: each file of the from patient's folder copied into the into patient's
    /// folder (renamed when the name is taken), its document row moved, the original deleted.
    fn merge_pat_atoz(&mut self, pt: &Patient, pf: &Patient) -> Result<usize> {
        let storage = self.image_storage()?;
        let (mut pt, mut pf) = (pt.clone(), pf.clone());
        let from_dir = self.image_patient_folder(&mut pf, &storage)?;
        let to_dir = self.image_patient_folder(&mut pt, &storage)?;
        if from_dir == to_dir {
            // Documents.MergePatientDocuments.
            self.db.execute("UPDATE document SET PatNum=? WHERE PatNum=?", (pt.pat_num, pf.pat_num))?;
            return Ok(0);
        }
        let mut failures = 0;
        let files: Vec<std::path::PathBuf> = std::fs::read_dir(&from_dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect()).unwrap_or_default();
        for path in files {
            let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut dest_name = file_name.clone();
            let mut dest = std::path::Path::new(&to_dir).join(&dest_name);
            if dest.exists() {
                dest_name = format!("{}_{}", pf.pat_num, file_name);
                dest = std::path::Path::new(&to_dir).join(&dest_name);
                while dest.exists() {
                    dest_name = format!("{}_{}_{}", pf.pat_num, file_name, chrono::Local::now().format("%Y%m%d%I%M%S"));
                    dest = std::path::Path::new(&to_dir).join(&dest_name);
                }
            }
            if std::fs::copy(&path, &dest).is_err() {
                failures += 1;
                continue;
            }
            // Documents.MergePatientDocument.
            self.db.execute("UPDATE document SET PatNum=?, FileName=? WHERE PatNum=? AND FileName=?", (pt.pat_num, dest_name.clone(), pf.pat_num, file_name.clone()))?;
            let _ = std::fs::remove_file(&path);
        }
        Ok(failures)
    }

    /// Patients.MergeTwoPatientPointOfNoReturn.
    fn merge_pat_point_of_no_return(&mut self, pt: &Patient, pf: &Patient, to_delete: &[i64], to_update: &[(PatField, PatField)]) -> Result<()> {
        let (to, from) = (pt.pat_num, pf.pat_num);
        for n in to_delete {
            self.db.execute("DELETE FROM patfield WHERE PatFieldNum=?", (*n,))?;
        }
        for (n, o) in to_update {
            self.db.update(n, o)?;
        }
        // CustReference: both rows combined into the into patient's.
        let cr_from = self.db.select::<CustReference>("WHERE PatNum = ?", (from,))?.into_iter().next();
        let cr_to = self.db.select::<CustReference>("WHERE PatNum = ?", (to,))?.into_iter().next();
        if let (Some(f), Some(t)) = (cr_from, cr_to) {
            let mut n = CustReference { cust_reference_num: t.cust_reference_num, pat_num: to, ..Default::default() };
            n.date_most_recent = if t.date_most_recent > f.date_most_recent { t.date_most_recent } else { f.date_most_recent };
            n.note = if t.note.is_empty() {
                f.note.clone()
            } else if f.note.is_empty() {
                t.note.clone()
            } else {
                format!("{} | {}", t.note, f.note)
            };
            n.is_bad_ref = f.is_bad_ref || t.is_bad_ref;
            self.db.update(&n, &t)?;
        }
        // EhrPatient: the from row moves when the into patient has none.
        let ehr_from = self.db.select::<EhrPatient>("WHERE PatNum = ?", (from,))?.into_iter().next();
        let ehr_to = self.db.select::<EhrPatient>("WHERE PatNum = ?", (to,))?.into_iter().next();
        if let (Some(_), None) = (&ehr_from, &ehr_to) {
            self.db.execute("UPDATE ehrpatient SET PatNum=? WHERE PatNum=?", (to, from))?;
        }
        if self.image_storage()? == Storage::InDatabase {
            self.db.execute("UPDATE document SET PatNum=? WHERE PatNum=?", (to, from))?;
        }
        self.db.execute("DELETE FROM guardian WHERE PatNumChild=? OR PatNumGuardian=?", (from, from))?;
        self.merge_pat_notes(pf, pt)?;
        let new_guarantor = if from == pt.guarantor { pt.pat_num } else { pt.guarantor };
        for p in self.db.query_text::<Patient>(&format!("SELECT * FROM patient WHERE Guarantor={from}"))? {
            let mut n = p.clone();
            n.guarantor = new_guarantor;
            self.db.update(&n, &p)?;
        }
        for t in ["famaging", "tsitranslog"] {
            self.db.execute(&format!("UPDATE {t} SET PatNum={new_guarantor} WHERE PatNum={from}"), ())?;
        }
        for fk in PAT_NUM_FOREIGN_KEYS {
            let (table, col) = fk.split_once('.').unwrap_or_default();
            self.db.execute(&format!("UPDATE {table} SET {col}={to} WHERE {col}={from}"), ())?;
        }
        // (The paysplit row hashes are not kept.)
        let has_dp = |s: &mut Session, p: i64| -> Result<bool> { Ok(s.db.rows("SELECT COUNT(*) FROM discountplansub WHERE PatNum=?", (p,))?[0][0].as_i64() > 0) };
        if self.db.rows("SELECT COUNT(*) FROM patplan WHERE PatNum=?", (to,))?[0][0].as_i64() > 0 {
            self.db.execute(&format!("UPDATE patient SET HasIns='I' WHERE PatNum={to}"), ())?;
            if has_dp(self, to)? {
                self.db.execute(&format!("DELETE FROM discountplansub WHERE PatNum = {to}"), ())?;
            }
        } else if !has_dp(self, to)? {
            self.db.execute(&format!("UPDATE discountplansub SET PatNum={to} WHERE PatNum={from}"), ())?;
        }
        if has_dp(self, from)? {
            self.db.execute(&format!("DELETE FROM discountplansub WHERE PatNum = {from}"), ())?;
        }
        self.db.execute(&format!("UPDATE task SET KeyNum={to} WHERE KeyNum={from} AND ObjectType={}", TaskObjectType::Patient.0), ())?;
        self.db.execute(&format!("UPDATE taskhist SET KeyNum={to} WHERE KeyNum={from} AND ObjectType={}", TaskObjectType::Patient.0), ())?;
        // oidexternal: the DoseSpot patient id stays with the into patient when it already has one.
        let dose_root = self
            .db
            .query_text::<OIDExternal>(&format!("SELECT * FROM oidexternal WHERE rootExternal LIKE '{DOSE_SPOT_OID}%' AND IDType='Root'"))?
            .into_iter()
            .next();
        let mut extra = String::new();
        if let Some(root) = dose_root {
            let pat_root = format!("{}.{}", root.root_external, 2);
            let used = self.db.rows("SELECT COUNT(*) FROM oidexternal WHERE rootExternal=? AND IDType='Patient' AND IDInternal=?", (pat_root.clone(), to))?[0][0].as_i64() > 0;
            if used {
                extra = format!("AND rootExternal!='{}'", pat_root.replace('\\', "\\\\").replace('\'', "\\'"));
            }
        }
        self.db.execute(&format!("UPDATE oidexternal SET IDInternal={to} WHERE IDInternal={from} AND IDType='Patient' {extra}"), ())?;
        self.db.execute(&format!("UPDATE patient SET PatStatus={} WHERE PatNum={from} AND PatStatus!={}", PatientStatus::Archived.0, PatientStatus::Deceased.0), ())?;
        if pf.super_family != 0 {
            self.db.execute(&format!("UPDATE patient SET patient.SuperFamily=0 WHERE patient.PatNum={from};"), ())?;
        }
        // PatPlans.SetOrdinal on the first plan by ordinal: the others numbered after it.
        // PatPlans.GetPatPlansForPat (no ORDER BY, the server's order) then OrderBy(Ordinal).
        let mut plans: Vec<PatPlan> = self.db.query_text(&format!("SELECT * FROM patplan WHERE PatNum={to}"))?;
        plans.sort_by_key(|p| p.ordinal);
        if let Some(first) = plans.first().cloned() {
            self.pat_plan_set_ordinal(first.pat_plan_num, first.ordinal as i64)?;
        }
        // The referral made from the from patient takes the into patient's details.
        if let Some(r) = self.db.select::<Referral>("WHERE PatNum = ?", (from,))?.into_iter().next() {
            let mut n = r.clone();
            n.pat_num = pt.pat_num;
            n.l_name = pt.l_name.clone();
            n.f_name = pt.f_name.clone();
            n.m_name = pt.middle_i.clone();
            n.address = pt.address.clone();
            n.address2 = pt.address2.clone();
            n.city = pt.city.clone();
            n.st = pt.state.clone();
            n.ssn = pt.ssn.clone();
            n.zip = pt.zip.clone();
            n.telephone = crate::patient_add::exact_ten(&pt.hm_phone);
            n.e_mail = pt.email.clone();
            self.db.update(&n, &r)?;
        }
        self.recall_synch(to)?;
        self.db.execute(&format!("DELETE FROM patientlink WHERE PatNumTo={from} AND LinkType={}", PatientLinkType::Clone.0), ())?;
        self.db.execute(
            &format!("DELETE FROM patientlink WHERE ((PatNumTo={from} AND PatNumFrom={to}) OR (PatNumTo={to} AND PatNumFrom={from})) AND LinkType={}", PatientLinkType::Clone.0),
            (),
        )?;
        let mut link = PatientLink { pat_num_from: from, pat_num_to: to, link_type: PatientLinkType::Merge, ..Default::default() };
        self.db.insert(&mut link)?;
        self.db.execute(&format!("UPDATE patientlink SET PatNumFrom={to} WHERE PatNumFrom={from} AND LinkType={}", PatientLinkType::Clone.0), ())?;
        Ok(())
    }

    /// PatientNotes.Merge: the from notes appended to the into notes (the guarantor's FamFinancial written).
    fn merge_pat_notes(&mut self, pf: &Patient, pt: &Patient) -> Result<()> {
        let fam = |s: &mut Session, g: i64| -> Result<String> { Ok(s.db.select::<PatientNote>("WHERE PatNum = ?", (g,))?.into_iter().next().map(|n| n.fam_financial).unwrap_or_default()) };
        let mut nf = self.patient_note_refresh(pf.pat_num)?;
        nf.fam_financial = fam(self, pf.guarantor)?;
        let mut nt = self.patient_note_refresh(pt.pat_num)?;
        nt.fam_financial = fam(self, pt.guarantor)?;
        let div = "\r\n";
        let join = |to: &mut String, from: &str| {
            if !to.is_empty() {
                to.push_str(div);
            }
            to.push_str(from);
        };
        join(&mut nt.fam_financial, &nf.fam_financial);
        join(&mut nt.medical, &nf.medical);
        join(&mut nt.service, &nf.service);
        join(&mut nt.medical_comp, &nf.medical_comp);
        join(&mut nt.treatment, &nf.treatment);
        if nt.ice_name.is_empty() {
            nt.ice_name += &nf.ice_name;
        }
        if nt.ice_phone.is_empty() {
            nt.ice_phone += &nf.ice_phone;
        }
        if nt.ortho_months_treat_override == -1 {
            nt.ortho_months_treat_override = nf.ortho_months_treat_override;
        }
        // 24.3's test is inverted: the from date is taken when the into date is set.
        if nt.date_ortho_placement_override != cd_model::table::MIN_DATE {
            nt.date_ortho_placement_override = nf.date_ortho_placement_override;
        }
        self.patient_note_update(&nt)?;
        self.db.execute("UPDATE patientnote SET FamFinancial = ? WHERE patnum = ?", (cd_db::clean_note(&nt.fam_financial), pt.guarantor))?;
        Ok(())
    }

    /// PatPlans.SetOrdinal: the plan set to the ordinal (kept in range) and the patient's others numbered around it,
    /// each change logged. Returns the ordinal set.
    pub fn pat_plan_set_ordinal(&mut self, pat_plan_num: i64, ordinal: i64) -> Result<i64> {
        let Some(pat_num) = self.db.rows("SELECT PatNum FROM patplan WHERE PatPlanNum=?", (pat_plan_num,))?.first().map(|r| r[0].as_i64()) else { return Ok(1) };
        let plans: Vec<PatPlan> = self.db.query_text(&format!("SELECT * from patplan WHERE PatNum = {pat_num} ORDER BY Ordinal"))?;
        let mut new = ordinal.min(plans.len() as i64);
        if new < 1 {
            new = 1;
        }
        let mut cur = 1i64;
        for p in &plans {
            if p.pat_plan_num == pat_plan_num {
                continue;
            }
            if cur == new {
                cur += 1;
            }
            if p.ordinal as i64 != cur {
                self.db.insert(&mut InsEditPatLog {
                    field_name: "Ordinal".into(),
                    user_num: self.user.user_num,
                    old_value: p.ordinal.to_string(),
                    new_value: cur.to_string(),
                    log_type: InsEditPatLogType::PatPlan,
                    f_key: p.pat_plan_num,
                    ..Default::default()
                })?;
            }
            self.db.execute(&format!("UPDATE patplan SET Ordinal={cur} WHERE PatPlanNum={}", p.pat_plan_num), ())?;
            cur += 1;
        }
        self.db.execute(&format!("UPDATE patplan SET Ordinal={new} WHERE PatPlanNum={pat_plan_num}"), ())?;
        Ok(new)
    }

    // ---- Merge Providers ----

    /// FormProviderMerge's confirm text after "Are you sure?": the fields that differ and the counts.
    pub fn merge_prov_question(&mut self, from: i64, into: i64) -> Result<String> {
        if from == into {
            return fail("You must select two different providers to merge.");
        }
        let pf = self.db.select_one::<Provider>(from)?.unwrap_or_default();
        let pi = self.db.select_one::<Provider>(into)?.unwrap_or_default();
        let mut diff = String::new();
        if pf.national_prov_id != pi.national_prov_id {
            diff += "\r\nNPI";
        }
        if prov_full_name(&pf) != prov_full_name(&pi) {
            diff += "\r\nFull Name";
        }
        let pats = self.db.rows(&format!("SELECT COUNT(DISTINCT patient.PatNum) FROM patient WHERE (patient.PriProv={from} OR patient.SecProv={from}) AND patient.PatStatus=0"), ())?[0][0].as_i64();
        let claims = self.db.rows(&format!("SELECT COUNT(DISTINCT claim.ClaimNum) FROM claim WHERE claim.ProvBill={from} OR claim.ProvTreat={from}"), ())?[0][0].as_i64();
        let mut msg = String::new();
        if !diff.is_empty() {
            msg = format!("The following provider fields do not match: {diff}\r\n");
        }
        msg += &format!("This change is irreversible.  This provider is the primary or secondary provider for {pats} active patients, and the billing or treating provider for {claims} claims.  Continue anyways?");
        Ok(msg)
    }

    /// Providers.Merge with the form's log entry and signal. Returns the rows changed.
    pub fn merge_providers(&mut self, from: i64, into: i64) -> Result<u64> {
        let ab_from = self.db.select_one::<Provider>(from)?.map(|p| p.abbr).unwrap_or_default();
        let ab_into = self.db.select_one::<Provider>(into)?.map(|p| p.abbr).unwrap_or_default();
        let mut rows = 0;
        for fk in PROV_NUM_FOREIGN_KEYS {
            let (table, col) = fk.split_once('.').unwrap_or_default();
            rows += self.db.execute(&format!("UPDATE {table} SET {col}={into} WHERE {col}={from}"), ())?;
        }
        let all = self.db.select::<ProviderClinic>("WHERE ProvNum IN (?,?)", (from, into))?;
        let into_clinics: Vec<i64> = all.iter().filter(|p| p.prov_num == into).map(|p| p.clinic_num).collect();
        let nums: Vec<String> = all.iter().filter(|p| p.prov_num == from && !into_clinics.contains(&p.clinic_num)).map(|p| p.provider_clinic_num.to_string()).collect();
        if !nums.is_empty() {
            self.db.execute(&format!("UPDATE providerclinic SET ProvNum = {into} WHERE ProviderClinicNum IN({})", nums.join(",")), ())?;
        }
        self.db.execute(&format!("UPDATE provider SET IsHidden=1 WHERE ProvNum={from}"), ())?;
        self.db.execute(&format!("UPDATE provider SET ProvStatus={} WHERE ProvNum={from}", ProviderStatus::Deleted.0), ())?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::ProviderMerge, 0, &format!("Providers merged: {ab_from} merged into {ab_into}.\r\nRows changed: {rows}"), 0)?;
        self.merge_signal(InvalidType::Providers)?;
        Ok(rows)
    }

    fn merge_signal(&mut self, t: InvalidType) -> Result<()> {
        let mut s = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut s)?;
        Ok(())
    }

    // ---- Merge Referrals ----

    /// FormReferralMerge's checks and its two questions ("Are you sure?" first, then this warning).
    pub fn merge_ref_question(&mut self, into: i64, from: i64) -> Result<String> {
        if into == from {
            return fail("Cannot merge the same referral.");
        }
        let ri = self.db.select_one::<Referral>(into)?.unwrap_or_default();
        let rf = self.db.select_one::<Referral>(from)?.unwrap_or_default();
        let mut diff = String::new();
        // The name boxes show Last, First.
        if format!("{}, {}", ri.l_name, ri.f_name).trim() != format!("{}, {}", rf.l_name, rf.f_name).trim() {
            diff += "Referral Name\r\n";
        }
        if ri.title.trim() != rf.title.trim() {
            diff += "Title\r\n";
        }
        if ri.not_person != rf.not_person {
            diff += "Is Person\r\n";
        }
        if ri.is_doctor != rf.is_doctor {
            diff += "Is Doctor\r\n";
        }
        let mut msg = String::new();
        if !diff.is_empty() {
            msg += &format!("The following referral fields do not match: \r\n{diff}");
        }
        let count = self.db.rows(&format!("SELECT COUNT(*) FROM refattach WHERE ReferralNum={from}"), ())?[0][0].as_i64();
        msg += &format!("The selected referrals may be different.  This change is irreversible! The referral is attached to {count} patients.  Continue anyways?");
        Ok(msg)
    }

    /// Referrals.MergeReferrals with the form's log entry.
    pub fn merge_referrals(&mut self, into: i64, from: i64) -> Result<()> {
        if into == from {
            return fail("Referrals failed to merge.");
        }
        let count = self.db.rows(&format!("SELECT COUNT(*) FROM refattach WHERE ReferralNum={from}"), ())?[0][0].as_i64();
        let name_from = self.db.select_one::<Referral>(from)?.map(|r| referral_name_lf(&r)).unwrap_or_default();
        let name_into = self.db.select_one::<Referral>(into)?.map(|r| referral_name_lf(&r)).unwrap_or_default();
        self.db.execute(&format!("UPDATE claim SET ReferringProv={into} WHERE ReferringProv={from}"), ())?;
        self.db.execute(&format!("UPDATE refattach SET ReferralNum={into} WHERE ReferralNum={from}"), ())?;
        self.db.execute(&format!("DELETE FROM referralcliniclink WHERE ReferralNum={from}"), ())?;
        self.db.execute(&format!("DELETE FROM referral WHERE ReferralNum = {from}"), ())?;
        let user = self.user.clone();
        let text = format!("Referral Merge from {name_from} to {name_into}\r\nPatients attached to this referral: {count}");
        security_log::write(&mut self.db, &user, EnumPermType::ReferralMerge, 0, &text, 0)
    }

    // ---- Merge Medications ----

    /// FormMedicationMerge's checks and the confirm text asked after "Are you sure?".
    pub fn merge_med_question(&mut self, from: i64, into: i64) -> Result<String> {
        if from == into {
            return fail("You must select two different medications to merge.");
        }
        let mf = self.db.select_one::<Medication>(from)?.unwrap_or_default();
        let mi = self.db.select_one::<Medication>(into)?.unwrap_or_default();
        if mf.medication_num == mf.generic_num && self.db.rows("SELECT COUNT(*) FROM medication WHERE MedicationNum!=? AND GenericNum=?", (mf.medication_num, mf.medication_num))?[0][0].as_i64() > 0 {
            return fail("The medication you are merging from is a generic medication associated with other brands. Select a different medication to merge from instead..");
        }
        let mut diff = String::new();
        if mf.med_name != mi.med_name {
            diff += "\r\nMedication Name";
        }
        if mf.generic_num != mi.generic_num {
            diff += "\r\nGenericNum";
        }
        if mf.rx_cui != mi.rx_cui {
            diff += "\r\nRxCui";
        }
        let pats = self.db.rows(&format!("SELECT COUNT(DISTINCT medicationpat.PatNum) FROM medicationpat WHERE MedicationNum={from}"), ())?[0][0].as_i64();
        let mut msg = String::new();
        if !diff.is_empty() {
            msg = format!("The following medication fields do not match: {diff}\r\n");
        }
        msg += &format!("This change is irreversible.  This medication is assigned to {pats} patients.  Continue anyways?");
        Ok(msg)
    }

    /// Medications.Merge with the form's log entry and signal. Returns the rows changed.
    pub fn merge_medications(&mut self, from: i64, into: i64) -> Result<u64> {
        let name_from = self.db.select_one::<Medication>(from)?.map(|m| m.med_name).unwrap_or_default();
        let name_into = self.db.select_one::<Medication>(into)?.map(|m| m.med_name).unwrap_or_default();
        let mut rows = 0;
        for fk in ["allergydef.MedicationNum", "eduresource.MedicationNum", "medication.GenericNum", "medicationpat.MedicationNum", "rxalert.MedicationNum"] {
            let (table, col) = fk.split_once('.').unwrap_or_default();
            rows += self.db.execute(&format!("UPDATE {table} SET {col}={into} WHERE {col}={from}"), ())?;
        }
        let rx = self.db.rows_text(&format!("SELECT medication.RxCui FROM medication WHERE MedicationNum={into}"))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default();
        self.db.execute(&format!("UPDATE medicationpat SET RxCui={rx} WHERE MedicationNum={into}"), ())?;
        let triggers: Vec<EhrTrigger> = self.db.query_text(&format!("SELECT * FROM ehrtrigger WHERE MedicationNumList LIKE '% {from} %'"))?;
        for t in triggers {
            let nums: Vec<&str> = t.medication_num_list.split(' ').collect();
            let has_into = nums.iter().any(|x| *x == into.to_string());
            let mut list = String::new();
            for n in &nums {
                let n = n.trim();
                if n.is_empty() {
                    continue;
                }
                if has_into {
                    if n == from.to_string() {
                        continue;
                    }
                    list += &format!(" {n} ");
                } else if n == from.to_string() {
                    list += &format!(" {into} ");
                } else {
                    list += &format!(" {n} ");
                }
            }
            let mut n = t.clone();
            n.medication_num_list = list;
            self.db.update(&n, &t)?;
        }
        self.db.execute(&format!("DELETE FROM medication WHERE MedicationNum = {from}"), ())?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::MedicationMerge, 0, &format!("Medications merged: {name_from} merged into {name_into}.\r\nRows changed: {rows}"), 0)?;
        self.merge_signal(InvalidType::Medications)?;
        Ok(rows)
    }

    // ---- Merge Billing Types / Image Categories ----

    /// FormBillingTypeMerge's merge (after DefEdit and "Are you sure?"): Defs.MergeBillingTypeDefNums, the from
    /// type hidden, the signals and the log entry.
    pub fn merge_billing_types(&mut self, from: i64, into: i64) -> Result<()> {
        self.require(EnumPermType::DefEdit)?;
        if from == into {
            return fail("Cannot merge the same Billing Type. Please update either the merge into field or the merge From field.");
        }
        let (f, t) = (from.to_string(), into.to_string());
        for (table, col) in [("dunning", "BillingType"), ("insplan", "BillingType"), ("patient", "BillingType"), ("procedurelog", "BillingTypeOne"), ("procedurelog", "BillingTypeTwo")] {
            self.db.execute(&format!("UPDATE {table} SET {col}={t} WHERE {col}={f}"), ())?;
        }
        for pref in ["PracticeDefaultBillType", "TransworldPaidInFullBillingType"] {
            self.db.execute(&format!("UPDATE preference SET ValueString='{t}' WHERE PrefName='{pref}' AND ValueString='{f}'"), ())?;
        }
        for pref in ["ArManagerBillingTypes", "BillingSelectBillingTypes", "LateChargeDefaultBillingTypes"] {
            let cur = self.db.pref(pref)?.unwrap_or_default();
            if let Some(list) = remove_or_replace_def_num(&cur, &f, &t) {
                if list != cur {
                    self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (list, pref.to_string()))?;
                }
            }
        }
        self.db.execute(&format!("UPDATE clinicpref SET ValueString='{t}' WHERE PrefName='PracticeDefaultBillType' AND ValueString='{f}'"), ())?;
        for cp in self.db.select::<ClinicPref>("WHERE PrefName = ?", ("BillingSelectBillingTypes".to_string(),))? {
            if let Some(list) = remove_or_replace_def_num(&cp.value_string, &f, &t) {
                // ClinicPrefs.Upsert: the row exists, so it is updated when the value changed.
                if list != cp.value_string {
                    self.db.execute("UPDATE clinicpref SET ClinicNum=?,PrefName=?,ValueString=? WHERE ClinicPrefNum=?", (cp.clinic_num, cp.pref_name.clone(), list, cp.clinic_pref_num))?;
                }
            }
        }
        let prog = self.db.rows("SELECT ProgramNum FROM program WHERE ProgName='TrojanExpressCollect'", ())?.first().map(|r| r[0].as_i64()).unwrap_or(0);
        self.db.execute(&format!("UPDATE programproperty SET PropertyValue='{t}' WHERE ProgramNum={prog} AND PropertyDesc='BillingType' AND PropertyValue='{f}'"), ())?;
        let def = self.db.select_one::<Def>(from)?.unwrap_or_default();
        self.def_hide(&def)?;
        for s in [InvalidType::Defs, InvalidType::ClinicPrefs, InvalidType::Prefs, InvalidType::Programs] {
            self.merge_signal(s)?;
        }
        let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Def>(n)?.map(|d| d.item_name).unwrap_or_default()) };
        let text = format!("Billing Type Merge from {} to {}", name(self, from)?, name(self, into)?);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::DefEdit, 0, &text, 0)
    }

    /// FormImageCatMerge's question when the from category stores task attachments (None when not asked).
    pub fn merge_image_cat_question(&mut self, from: i64, into: i64) -> Result<Option<String>> {
        if from == into {
            return fail("Cannot merge the same Image Category. Please update either the merge Into field or the merge From field.");
        }
        let task_cat: i64 = self.db.pref("TaskAttachmentCategory")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        Ok((task_cat == from).then(|| {
            "The 'From' image category is currently being used to store task attachments. Images will continue to be stored in this image category but the category will be marked hidden by this tool. Continue Anyway?".to_string()
        }))
    }

    /// FormImageCatMerge's merge: Defs.MergeImageCatDefNums, the from category hidden, the signal and the log entry.
    pub fn merge_image_cats(&mut self, from: i64, into: i64) -> Result<()> {
        self.require(EnumPermType::DefEdit)?;
        if from == into {
            return fail("Cannot merge the same Image Category. Please update either the merge Into field or the merge From field.");
        }
        self.db.execute(&format!("UPDATE document SET DocCategory={into} WHERE DocCategory={from}"), ())?;
        self.db.execute(&format!("UPDATE mount SET DocCategory={into} WHERE DocCategory={from}"), ())?;
        self.db.execute(&format!("UPDATE lettermerge SET Category={into} WHERE Category={from}"), ())?;
        let pat_image = SheetFieldType::PatImage.0;
        self.db.execute(&format!("UPDATE sheetfielddef SET FieldName='{into}' WHERE FieldType={pat_image} AND FieldName='{from}'"), ())?;
        self.db.execute(&format!("UPDATE sheetfield SET FieldName='{into}' WHERE FieldType={pat_image} AND FieldName='{from}'"), ())?;
        let prog = self.db.rows("SELECT ProgramNum FROM program WHERE ProgName='XVWeb'", ())?.first().map(|r| r[0].as_i64()).unwrap_or(0);
        if prog != 0 {
            self.db.execute(&format!("UPDATE programproperty SET PropertyValue='{into}' WHERE ProgramNum={prog} AND PropertyDesc='ImageCategory' AND PropertyValue='{from}'"), ())?;
        }
        let def = self.db.select_one::<Def>(from)?.unwrap_or_default();
        self.def_hide(&def)?;
        self.merge_signal(InvalidType::Defs)?;
        let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Def>(n)?.map(|d| d.item_name).unwrap_or_default()) };
        let text = format!("Image Category Merge from {} to {}", name(self, from)?, name(self, into)?);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, &text, 0)
    }

    // ---- Merge Discount Plans ----

    /// FormDiscountPlanMerge's merge (after its Yes/No question): DiscountPlans.MergeTwoPlans and the log entry.
    pub fn merge_discount_plans(&mut self, into: i64, from: i64) -> Result<()> {
        if into == from {
            return fail("You must select two different Discount Plans to merge.");
        }
        let di = self.db.select_one::<DiscountPlan>(into)?.unwrap_or_default();
        let df = self.db.select_one::<DiscountPlan>(from)?.unwrap_or_default();
        self.db.execute(&format!("UPDATE discountplansub SET DiscountPlanNum={into} WHERE DiscountPlanNum={from}"), ())?;
        self.db.execute(&format!("DELETE FROM discountplan WHERE DiscountPlanNum = {from}"), ())?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::DiscountPlanMerge, 0, &format!("{} merged into {}", df.description, di.description), 0)
    }
}

/// The merge window's Full Name box: First Last.
fn prov_full_name(p: &Provider) -> String {
    format!("{} {}", p.f_name, p.l_name)
}

/// Defs.RemoveOrReplaceDefNum on a comma list: None when the from number isn't there; the from number dropped when
/// the into number is already there, else replaced.
pub fn remove_or_replace_def_num(value: &str, from: &str, into: &str) -> Option<String> {
    let mut list: Vec<String> = value.split(',').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
    if list.is_empty() || !list.iter().any(|x| x == from) {
        return None;
    }
    if list.iter().any(|x| x == into) {
        if let Some(i) = list.iter().position(|x| x == from) {
            list.remove(i);
        }
        return Some(list.join(","));
    }
    for x in list.iter_mut() {
        if x == from {
            *x = into.to_string();
        }
    }
    Some(list.join(","))
}
