//! Letter merges (FormLetterMerges, FormLetterMergeEdit, LetterMergesQueries): letters per category, the fields
//! each one merges, and the data file written for the patient exactly as 24.3 writes it (tab-delimited, the field
//! names on the first line, the patient's row after it, made readable as the old query window does). 24.3 merges
//! through Microsoft Word; here the template is opened with the program Windows has for it, which reads the data
//! file the template is linked to.
use crate::user_query::QueryResult;
use crate::{fail, Result, Session};
use cd_model::*;

/// The patient fields offered (FillPatSelect), in 24.3's order.
pub const PAT_FIELDS: [&str; 51] = [
    "PatNum", "LName", "FName", "MiddleI", "Preferred", "Title", "Salutation", "Address", "Address2", "City", "State", "Zip", "HmPhone", "WkPhone", "WirelessPhone", "Birthdate",
    "Email", "SSN", "Gender", "PatStatus", "Position", "CreditType", "BillingType", "ChartNumber", "PriProv", "SecProv", "FeeSched", "ApptModNote", "AddrNote", "EstBalance",
    "FamFinUrgNote", "Guarantor", "ImageFolder", "MedUrgNote", "NextAptNum", "SchoolName", "StudentStatus", "MedicaidID", "Bal_0_30", "Bal_31_60", "Bal_61_90", "BalOver90",
    "InsEst", "BalTotal", "EmployerNum", "Race", "County", "GradeSchool", "GradeLevel", "Urgency", "DateFirstVisit",
];
/// The referral fields (FillListReferral); saved with "referral." in front.
pub const REF_FIELDS: [&str; 20] = [
    "LName", "FName", "MName", "Title", "Address", "Address2", "City", "ST", "Zip", "Telephone", "Phone2", "Email", "IsHidden", "NotPerson", "PatNum", "ReferralNum", "Specialty",
    "SSN", "UsingTIN", "Note",
];
/// The other fields (FillListOther).
pub const OTHER_FIELDS: [&str; 14] = [
    "TPResponsPartyNameFL", "TPResponsPartyAddress", "TPResponsPartyCityStZip", "SiteDescription", "DateOfLastSavedTP", "DateRecallDue", "CarrierName", "CarrierAddress",
    "CarrierAddress2", "CarrierCityStZip", "SubscriberNameFL", "SubscriberID", "NextSchedAppt", "Age",
];

/// The patient fields.
pub fn pat_fields() -> &'static [&'static str] {
    &PAT_FIELDS
}

/// ODFileUtils.CombinePaths.
pub fn combine_paths(a: &str, b: &str) -> String {
    crate::images::combine(&[a, b])
}

/// The Letter Merge window.
#[derive(Clone, Debug, Default)]
pub struct LetterMergesView {
    pub pat_num: i64,
    /// Letter merge categories (definitions, not hidden).
    pub categories: Vec<Def>,
    pub cat: Option<usize>,
    /// The selected category's letters, by description.
    pub letters: Vec<LetterMerge>,
    pub letter: Option<usize>,
    /// Image categories for the Image Folder box; 0 is None.
    pub image_cats: Vec<Def>,
    pub image_folder: i64,
    /// A letter was added or edited (DataValid.SetInvalid(LetterMerge) on close).
    pub changed: bool,
}

/// The Edit Letter Merge window.
#[derive(Clone, Debug, Default)]
pub struct LetterMergeEdit {
    pub letter: LetterMerge,
    pub is_new: bool,
    pub merge_path: String,
    pub categories: Vec<Def>,
    pub category: Option<usize>,
    pub image_cats: Vec<Def>,
    pub pat_sel: Vec<bool>,
    pub ref_sel: Vec<bool>,
    pub other_sel: Vec<bool>,
}

impl Session {
    fn lm_defs(&mut self, cat: DefCat) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,))?)
    }

    /// PrefName.LetterMergePath.
    pub fn letter_merge_path(&mut self) -> Result<String> {
        Ok(self.db.pref("LetterMergePath")?.unwrap_or_default())
    }

    /// LetterMergeFields.GetForLetter: the letter's field names, by name (the cache's order).
    pub fn letter_merge_fields(&mut self, letter_merge_num: i64) -> Result<Vec<String>> {
        Ok(self.db.select::<LetterMergeField>("WHERE LetterMergeNum = ? ORDER BY FieldName", (letter_merge_num,))?.into_iter().map(|f| f.field_name).collect())
    }

    /// FormLetterMerges_Load: the categories, the first one's letters, the first letter selected.
    pub fn letter_merges_open(&mut self, pat_num: i64) -> Result<LetterMergesView> {
        let mut v = LetterMergesView { pat_num, categories: self.lm_defs(DefCat::LetterMergeCats)?, image_cats: self.lm_defs(DefCat::ImageCats)?, ..Default::default() };
        if !v.categories.is_empty() {
            v.cat = Some(0);
        }
        self.letter_merges_fill(&mut v)?;
        Ok(v)
    }

    /// FillLetters for the selected category, the first letter selected, and its image folder (SelectImageCat).
    pub fn letter_merges_fill(&mut self, v: &mut LetterMergesView) -> Result<()> {
        v.categories = self.lm_defs(DefCat::LetterMergeCats)?;
        v.letters = match v.cat.and_then(|i| v.categories.get(i)) {
            Some(d) => self.db.select::<LetterMerge>("WHERE Category = ? ORDER BY Description", (d.def_num,))?,
            None => vec![],
        };
        v.letter = if v.letters.is_empty() { None } else { Some(0) };
        self.letter_merges_select(v, v.letter);
        Ok(())
    }

    /// A letter clicked: its image folder shown.
    pub fn letter_merges_select(&mut self, v: &mut LetterMergesView, idx: Option<usize>) {
        v.letter = idx.filter(|&i| i < v.letters.len());
        v.image_folder = v.letter.map(|i| v.letters[i].image_folder).unwrap_or(0);
    }

    /// LetterMergesQueries.GetLetterMergeInfo then FormQuery.MakeReadable(table, null, false).
    pub fn letter_merge_table(&mut self, pat_num: i64, fields: &[String]) -> Result<QueryResult> {
        let mut cmd = format!("SET @maxTpDate=(SELECT MAX(treatplan.DateTP) FROM treatplan WHERE PatNum={pat_num});SELECT ");
        for (i, f) in fields.iter().enumerate() {
            if i > 0 {
                cmd += ",";
            }
            cmd += &match f.as_str() {
                "NextAptNum" => "MAX(a.AptNum) NextAptNum".to_string(),
                "TPResponsPartyNameFL" => "CONCAT(MAX(patResp.FName),' ',MAX(patResp.LName)) TPResponsPartyNameFL".into(),
                "TPResponsPartyAddress" => "MAX(patResp.Address) TPResponsPartyAddress".into(),
                "TPResponsPartyCityStZip" => "CONCAT(MAX(patResp.City),', ',MAX(patResp.State),' ',MAX(patResp.Zip)) TPResponsPartyCityStZip".into(),
                "SiteDescription" => "MAX(site.Description) SiteDescription".into(),
                "DateOfLastSavedTP" => "DATE(MAX(treatplan.DateTP)) DateOfLastSavedTP".into(),
                "DateRecallDue" => "MAX(recall.DateDue)  DateRecallDue".into(),
                "CarrierName" => "MAX(CarrierName) CarrierName".into(),
                "CarrierAddress" => "MAX(carrier.Address) CarrierAddress".into(),
                "CarrierAddress2" => "MAX(carrier.Address2) CarrierAddress2".into(),
                "CarrierCityStZip" => "CONCAT(MAX(carrier.City),', ',MAX(carrier.State),' ',MAX(carrier.Zip)) CarrierCityStZip".into(),
                "SubscriberNameFL" => "CONCAT(MAX(patSubsc.FName),' ',MAX(patSubsc.LName)) SubscriberNameFL".into(),
                "SubscriberID" => "MAX(inssub.SubscriberID) SubscriberID".into(),
                "NextSchedAppt" => "MIN(appointment.AptDateTime) NextSchedAppt".into(),
                "Age" => "MAX(patient.Birthdate) BirthdateForAge".into(),
                "Guarantor" => "CONCAT(MAX(patGuar.FName),' ',MAX(patGuar.LName)) Guarantor".into(),
                "GradeSchool" => "MAX(site.Description) GradeSchool".into(),
                x if x.starts_with("referral.") => format!("MAX(referral.{0}) {0}", &x[9..]),
                "Race" => {
                    let rows = self.db.rows_text(&format!(
                        "SELECT COALESCE(cdcrec.Description,'') FROM patientrace LEFT JOIN cdcrec ON cdcrec.CdcrecCode=patientrace.CdcrecCode WHERE PatNum={pat_num}"
                    ))?;
                    let races: Vec<String> = rows.iter().map(|r| r[0].as_str().to_string()).collect();
                    format!("'{}' Race", pout_string(&races.join(",")))
                }
                x => format!("MAX(patient.{x}) {x}"),
            };
        }
        let prophy: i64 = self.db.pref("RecallTypeSpecialProphy")?.and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        let perio: i64 = self.db.pref("RecallTypeSpecialPerio")?.and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        cmd += &format!(
            " FROM patient LEFT JOIN refattach ON patient.PatNum=refattach.PatNum AND refattach.RefType=1 \
             LEFT JOIN referral ON refattach.ReferralNum=referral.ReferralNum \
             LEFT JOIN appointment a ON a.PatNum=patient.PatNum AND a.ItemOrderPlanned=1 AND a.AptStatus=6 \
             LEFT JOIN site ON patient.SiteNum=site.SiteNum \
             LEFT JOIN treatplan ON patient.PatNum=treatplan.PatNum AND DateTP=@maxTpDate \
             LEFT JOIN patient patResp ON treatplan.ResponsParty=patResp.PatNum \
             LEFT JOIN recall ON recall.PatNum=patient.PatNum AND (recall.RecallTypeNum={prophy} OR recall.RecallTypeNum={perio}) \
             LEFT JOIN patplan ON patplan.PatNum=patient.PatNum AND Ordinal=1 \
             LEFT JOIN inssub ON patplan.InsSubNum=inssub.InsSubNum \
             LEFT JOIN insplan ON inssub.PlanNum=insplan.PlanNum \
             LEFT JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum \
             LEFT JOIN patient patSubsc ON patSubsc.PatNum=inssub.Subscriber \
             LEFT JOIN appointment ON appointment.PatNum=patient.PatNum AND appointment.AptStatus=1 AND appointment.AptDateTime > NOW() \
             LEFT JOIN patient patGuar ON patGuar.PatNum=patient.Guarantor \
             WHERE patient.PatNum={pat_num} GROUP BY patient.PatNum ORDER BY refattach.ItemOrder"
        );
        let t = self.db.table_text(&cmd).map_err(|e| crate::Error(format!("There was a error getting letter merge info:\r\n{e}")))?;
        let r = QueryResult::from_table(&t);
        let mut lk = self.user_query_lookups()?;
        let g = self.old_make_readable_ext(&r, &mut lk, "", false)?;
        Ok(QueryResult { columns: g.columns, rows: g.rows })
    }

    /// FormLetterMerges.CreateDataFile's text: the header of field names (referral fields as "Ref..."), then each
    /// row, cells without returns, tabs or double quotes; lines end in CR LF (StreamWriter.WriteLine), UTF-8 with no
    /// byte order mark.
    pub fn letter_merge_data(&mut self, pat_num: i64, letter_merge_num: i64) -> Result<Vec<u8>> {
        let fields = self.letter_merge_fields(letter_merge_num)?;
        let t = self.letter_merge_table(pat_num, &fields)?;
        let head: Vec<String> = fields.iter().map(|f| if let Some(r) = f.strip_prefix("referral.") { format!("Ref{r}") } else { f.clone() }).collect();
        let mut s = head.join("\t") + "\r\n";
        for row in &t.rows {
            let cells: Vec<String> = row.iter().map(|c| c.replace(['\r', '\n', '\t', '"'], "")).collect();
            s += &cells.join("\t");
            s += "\r\n";
        }
        Ok(s.into_bytes())
    }

    fn lm_write(&mut self, path: &str, pat_num: i64, letter_merge_num: i64) -> Result<()> {
        let bytes = self.letter_merge_data(pat_num, letter_merge_num)?;
        std::fs::write(path, bytes).map_err(|_| crate::Error("File in use by another program.  Close and try again.".into()))
    }

    /// CreateData (Create Data, View Data): the file at the merge path joined to the data file name as text (24.3
    /// adds the two strings). Returns its path.
    pub fn letter_merge_create_data(&mut self, v: &LetterMergesView) -> Result<String> {
        let Some(l) = v.letter.and_then(|i| v.letters.get(i)).cloned() else { return fail("Please select a letter first.") };
        let path = self.letter_merge_path()?;
        let data = format!("{path}{}", l.data_file_name);
        if !std::path::Path::new(&path).is_dir() {
            return fail("Letter merge path not valid.");
        }
        self.lm_write(&data, v.pat_num, l.letter_merge_num)?;
        Ok(data)
    }

    /// Preview and Edit Template: the template must exist; the data file is written next to it. Returns the template
    /// and data file paths.
    pub fn letter_merge_prepare(&mut self, v: &LetterMergesView, edit_template: bool) -> Result<(String, String)> {
        let Some(l) = v.letter.and_then(|i| v.letters.get(i)).cloned() else { return fail("Please select a letter first.") };
        let path = self.letter_merge_path()?;
        let template = combine_paths(&path, &l.template_name);
        let data = combine_paths(&path, &l.data_file_name);
        if !std::path::Path::new(&template).is_file() {
            return fail(if edit_template { format!("Template file does not exist:  {template}") } else { "Template file does not exist.".to_string() });
        }
        self.lm_write(&data, v.pat_num, l.letter_merge_num)?;
        Ok((template, data))
    }

    /// After a preview: the commlog entry 24.3 makes ("Letter sent: ...", mail, sent, the MISC type).
    pub fn letter_merge_sent(&mut self, v: &LetterMergesView) -> Result<i64> {
        let Some(l) = v.letter.and_then(|i| v.letters.get(i)).cloned() else { return fail("Please select a letter first.") };
        let ty = self.comm_type_auto("MISC")?;
        let now = chrono::Local::now().naive_local();
        let now = now.date().and_hms_opt(chrono::Timelike::hour(&now), chrono::Timelike::minute(&now), chrono::Timelike::second(&now)).unwrap_or(now);
        let mut c = Commlog {
            pat_num: v.pat_num,
            comm_date_time: now,
            comm_type: ty,
            mode: CommItemMode::Mail,
            sent_or_received: CommSentOrReceived::Sent,
            note: format!("Letter sent: {}. ", l.description),
            user_num: self.user.user_num,
            comm_source: CommItemSource::User,
            ..Default::default()
        };
        self.db.insert(&mut c)?;
        Ok(c.commlog_num)
    }

    /// Closing the window after a letter was added or edited: the other workstations refresh their letter lists.
    pub fn letter_merges_close(&mut self, v: &LetterMergesView) -> Result<()> {
        if v.changed {
            let mut sig = Signalod { i_type: InvalidType::LetterMerge, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// FormLetterMergeEdit_Load. A new letter takes the category selected in the list window.
    pub fn letter_merge_edit_open(&mut self, letter: LetterMerge, is_new: bool) -> Result<LetterMergeEdit> {
        let fields = if is_new { vec![] } else { self.letter_merge_fields(letter.letter_merge_num)? };
        let categories = self.lm_defs(DefCat::LetterMergeCats)?;
        let category = categories.iter().position(|d| d.def_num == letter.category);
        Ok(LetterMergeEdit {
            merge_path: self.letter_merge_path()?,
            image_cats: self.lm_defs(DefCat::ImageCats)?,
            pat_sel: pat_fields().iter().map(|f| fields.iter().any(|x| x == f)).collect(),
            ref_sel: REF_FIELDS.iter().map(|f| fields.iter().any(|x| *x == format!("referral.{f}"))).collect(),
            other_sel: OTHER_FIELDS.iter().map(|f| fields.iter().any(|x| x == f)).collect(),
            letter,
            is_new,
            categories,
            category,
        })
    }

    /// Save: the letter inserted or updated, its fields deleted and written again (patient, referral, other).
    pub fn letter_merge_edit_save(&mut self, e: &mut LetterMergeEdit) -> Result<()> {
        if e.letter.description.is_empty() {
            return fail("Please enter a description");
        }
        if e.letter.data_file_name.is_empty() || e.letter.template_name.is_empty() {
            return fail("Filenames cannot be left blank.");
        }
        let Some(cat) = e.category.and_then(|i| e.categories.get(i)).map(|d| d.def_num) else { return fail("Please select a category") };
        if !e.pat_sel.iter().any(|x| *x) && !e.ref_sel.iter().any(|x| *x) {
            return fail("Please select at least one field.");
        }
        e.letter.category = cat;
        if e.is_new {
            self.db.insert(&mut e.letter)?;
            e.is_new = false;
        } else {
            let old = self.db.select_one::<LetterMerge>(e.letter.letter_merge_num)?.unwrap_or_default();
            self.db.update(&e.letter, &old)?;
        }
        self.db.execute("DELETE FROM lettermergefield WHERE LetterMergeNum = ?", (e.letter.letter_merge_num,))?;
        let mut names: Vec<String> = vec![];
        names.extend(pat_fields().iter().zip(&e.pat_sel).filter(|x| *x.1).map(|x| x.0.to_string()));
        names.extend(REF_FIELDS.iter().zip(&e.ref_sel).filter(|x| *x.1).map(|x| format!("referral.{}", x.0)));
        names.extend(OTHER_FIELDS.iter().zip(&e.other_sel).filter(|x| *x.1).map(|x| x.0.to_string()));
        for n in names {
            let mut f = LetterMergeField { letter_merge_num: e.letter.letter_merge_num, field_name: n, ..Default::default() };
            self.db.insert(&mut f)?;
        }
        Ok(())
    }

    /// Delete: only the letter row, as 24.3 (its field rows stay).
    pub fn letter_merge_delete(&mut self, letter_merge_num: i64) -> Result<()> {
        self.db.execute("DELETE FROM lettermerge WHERE LetterMergeNum = ?", (letter_merge_num,))?;
        Ok(())
    }
}

/// POut.String for MySQL.
fn pout_string(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\'' => o += "\\'",
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\r' => o += "\\r",
            '\n' => o += "\\n",
            '\t' => o += "\\t",
            _ => o.push(c),
        }
    }
    o
}
