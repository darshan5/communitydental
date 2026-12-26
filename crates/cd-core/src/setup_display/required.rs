//! Setup > Required Fields (FormRequiredFields) and its condition window (FormReqFieldCondEdit).
use crate::{fail, security_log, Result, Session};
use cd_model::{ConditionOperator, Def, DefCat, EnumPermType, InvalidType, LogicalOperator, Provider, RequiredField, RequiredFieldCondition, RequiredFieldType};

/// RequiredFields.GetFieldNamesForType.
pub fn field_names_for_type(t: RequiredFieldType) -> &'static [&'static str] {
    match t.0 {
        0 => &[
            "Address", "Address2", "AddressPhoneNotes", "AdmitDate", "AskArriveEarly", "BillingType", "Birthdate", "Carrier", "ChartNumber", "City", "Clinic",
            "CollegeName", "County", "CreditType", "DateFirstVisit", "DateTimeDeceased", "DischargeDate", "EligibilityExceptCode", "EmailAddress", "EmergencyName",
            "EmergencyPhone", "Employer", "Ethnicity", "FeeSchedule", "FirstName", "Gender", "GenderIdentity", "GradeLevel", "GroupName", "GroupNum", "HomePhone",
            "InsurancePhone", "InsuranceSubscriber", "InsuranceSubscriberID", "Language", "LastName", "Position", "MedicaidID", "MedicaidState", "MiddleInitial",
            "MothersMaidenFirstName", "MothersMaidenLastName", "PatientStatus", "PreferConfirmMethod", "PreferContactMethod", "PreferRecallMethod", "PreferredName",
            "PrimaryProvider", "Race", "ReferredFrom", "ResponsibleParty", "Salutation", "SecondaryProvider", "SexualOrientation", "Site", "SocialSecurityNumber",
            "State", "StudentStatus", "TextOK", "Title", "TreatmentUrgency", "TrophyFolder", "Ward", "WirelessPhone", "WorkPhone", "Zip",
        ],
        1 => &["BatchNumber", "CheckDate", "CheckNumber", "DepositAccountNumber", "DepositDate", "InsPayEditClinic", "PaymentAmount", "PaymentType"],
        _ => &[],
    }
}

/// The label under the grid for one selected field.
pub fn explanation(name: &str) -> String {
    let tail = match name {
        "PreferContactMethod" | "PreferConfirmMethod" | "PreferRecallMethod" | "Language" | "SecondaryProvider" | "FeeSchedule" | "Race" | "Ethnicity" | "InsuranceSubscriber" => "cannot be 'None'.",
        "Clinic" => "cannot be 'Unassigned'.",
        "TextOK" | "StudentStatus" => "must be chosen.",
        "EligibilityExceptCode" => "cannot be '0 - Please Choose'.",
        "GradeLevel" | "TreatmentUrgency" | "Gender" => "cannot be 'Unknown'.",
        "PrimaryProvider" => "cannot be 'Select Provider'.",
        "MedicaidState" | "State" => "cannot be blank and must be a valid state abbreviation.",
        _ => "cannot be blank.",
    };
    format!("{name} {tail}")
}

fn is_continuous(t: &str) -> bool {
    matches!(t, "Birthdate" | "AdmitDate" | "DateTimeDeceased" | "DischargeDate")
}

/// A required field with its conditions (in the cache's order: by type, then number).
#[derive(Clone, Debug)]
pub struct ReqField {
    pub field: RequiredField,
    pub conditions: Vec<RequiredFieldCondition>,
}

/// The window.
#[derive(Clone, Debug)]
pub struct RequiredWindow {
    pub fields: Vec<ReqField>,
    /// comboFieldTypes: 0 PatientInfo, 1 InsPayEdit.
    pub field_type: usize,
    pub available: Vec<String>,
    /// checkMedicaidLength, and whether it shows (MedicaidState selected).
    pub medicaid_length: bool,
    pub medicaid_visible: bool,
    /// The selected required field (exactly one selected) and its explanation.
    pub selected: Option<usize>,
    pub explanation: String,
    /// What the labels show, for the condition grid.
    lists: Lookups,
}

#[derive(Clone, Debug, Default)]
struct Lookups {
    clinics: Vec<(i64, String, String)>,
    billing: Vec<(i64, String, bool)>,
    provs: Vec<Provider>,
    hide_schools: bool,
}

/// A row of the conditions grid: Type, Operator, Value, and the condition type it stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct CondRow {
    pub cells: [String; 3],
    pub condition_type: String,
}

fn long_desc(p: &Provider, hide_schools: bool) -> String {
    crate::report_monthly::long_desc(p, hide_schools)
}

impl RequiredWindow {
    /// The grid: Field Name, Conditions (X when any).
    pub fn rows(&self) -> Vec<[String; 2]> {
        self.fields.iter().map(|f| [f.field.field_name.clone(), if f.conditions.is_empty() { String::new() } else { "X".into() }]).collect()
    }

    /// FillAvailable: the type's fields that are not required yet (of any type). 24.3 means to hide fields of turned-off
    /// features here, but its loop does nothing, so every field of the type is offered.
    pub fn fill_available(&mut self) {
        let used: Vec<&str> = self.fields.iter().map(|f| f.field.field_name.as_str()).collect();
        self.available = field_names_for_type(RequiredFieldType(self.field_type as i64)).iter().filter(|n| !used.contains(n)).map(|n| n.to_string()).collect();
    }

    /// gridMain's click: one row selected shows its explanation and conditions.
    pub fn select(&mut self, selected: &[usize]) {
        self.medicaid_visible = false;
        if selected.len() != 1 {
            self.selected = None;
            self.explanation.clear();
            return;
        }
        self.selected = Some(selected[0]);
        let name = self.fields[selected[0]].field.field_name.clone();
        if name == "MedicaidState" {
            self.medicaid_visible = true;
        }
        self.explanation = explanation(&name);
    }

    /// FillConditions.
    pub fn condition_rows(&self) -> Vec<CondRow> {
        let Some(i) = self.selected else { return vec![] };
        let conds = &self.fields[i].conditions;
        let mut out = vec![];
        let mut all = String::new();
        for (k, c) in conds.iter().enumerate() {
            let t = c.condition_type.as_str();
            let type_text = if t == "Birthdate" { "Age".to_string() } else { t.to_string() };
            let op = if c.operator == ConditionOperator::NotEquals { "Is not" } else { "Is" };
            if is_continuous(t) {
                match c.operator.0 {
                    2 => all += "greater than ",
                    3 => all += "less than ",
                    4 => all += "greater than or equal to ",
                    5 => all += "less than or equal to ",
                    _ => {}
                }
                if let Some(first) = all.chars().next() {
                    all = first.to_uppercase().collect::<String>() + &all[first.len_utf8()..];
                }
            }
            let mut val = c.condition_value.clone();
            match t {
                "Clinic" => {
                    let n: i64 = val.trim().parse().unwrap_or(0);
                    val = if val == "0" { "Unassigned".into() } else { self.lists.clinics.iter().find(|x| x.0 == n).map(|x| x.2.clone()).unwrap_or_default() };
                }
                "BillingType" => {
                    let n: i64 = val.trim().parse().unwrap_or(0);
                    val = if n == 0 { String::new() } else { self.lists.billing.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_default() };
                }
                "PrimaryProvider" => {
                    let n: i64 = val.trim().parse().unwrap_or(0);
                    val = self.lists.provs.iter().find(|p| p.prov_num == n).map(|p| long_desc(p, self.lists.hide_schools)).unwrap_or_default();
                }
                _ => {}
            }
            all += &val;
            if k + 1 < conds.len() && conds[k + 1].condition_type == c.condition_type {
                if is_continuous(t) && c.condition_relationship == LogicalOperator::And {
                    all += " and\r\n";
                } else {
                    all += " or\r\n";
                }
            } else {
                out.push(CondRow { cells: [type_text, op.into(), std::mem::take(&mut all)], condition_type: t.to_string() });
            }
        }
        out
    }
}

/// The condition window.
#[derive(Clone, Debug)]
pub struct CondEdit {
    pub is_new: bool,
    /// The field's number and its conditions when the window opened.
    pub field_num: i64,
    /// The type the window opened on (the grid row's), "" for a new one.
    pub opened_type: String,
    /// The conditions of that type.
    pub originals: Vec<RequiredFieldCondition>,
    /// listConditionType: (type, text).
    pub types: Vec<(String, String)>,
    pub type_sel: Option<usize>,
    /// For list types: the values, which are selected, and Is / Is not.
    pub values: Vec<String>,
    pub value_sel: Vec<usize>,
    /// listRelationships: 0 And / Is, 1 Or / Is not.
    pub relationship: Option<usize>,
    /// For continuous types: two operators (0 >, 1 <, 2 >=, 3 <=) and two values.
    pub op1: Option<usize>,
    pub op2: Option<usize>,
    pub text1: String,
    pub text2: String,
    langs: Vec<String>,
    lists: Lookups,
}

/// CultureInfo.DisplayName for a three-letter language code, for the codes offices use most; others show the code.
pub fn language_name(code: &str) -> String {
    let n = match code {
        "eng" => "English",
        "spa" => "Spanish",
        "fra" | "fre" => "French",
        "deu" | "ger" => "German",
        "zho" | "chi" => "Chinese",
        "vie" => "Vietnamese",
        "kor" => "Korean",
        "rus" => "Russian",
        "ara" => "Arabic",
        "por" => "Portuguese",
        "ita" => "Italian",
        "jpn" => "Japanese",
        "hin" => "Hindi",
        "pol" => "Polish",
        "fas" | "per" => "Persian",
        "tha" => "Thai",
        "ukr" => "Ukrainian",
        "heb" => "Hebrew",
        "nld" | "dut" => "Dutch",
        "ell" | "gre" => "Greek",
        "tur" => "Turkish",
        _ => return code.to_string(),
    };
    n.to_string()
}

impl CondEdit {
    pub fn is_continuous(&self) -> bool {
        self.type_sel.is_some_and(|i| is_continuous(&self.types[i].0))
    }
    /// Whether "Format mm/dd/yyyy" shows (the date types).
    pub fn shows_date_format(&self) -> bool {
        self.type_sel.is_some_and(|i| matches!(self.types[i].0.as_str(), "DateTimeDeceased" | "AdmitDate" | "DischargeDate"))
    }
    pub fn relationship_items(&self) -> [&'static str; 2] {
        if self.is_continuous() {
            ["And", "Or"]
        } else {
            ["Is", "Is not"]
        }
    }
    pub fn shows_pick_prov(&self) -> bool {
        self.type_sel.is_some_and(|i| self.types[i].0 == "PrimaryProvider")
    }
    /// The providers the pick button offers (index into `values`).
    pub fn provider_choices(&self) -> Vec<(usize, String)> {
        self.lists.provs.iter().enumerate().map(|(i, p)| (i, long_desc(p, self.lists.hide_schools))).collect()
    }

    /// listConditionType_SelectedIndexChanged.
    pub fn choose_type(&mut self, i: usize) {
        self.type_sel = Some(i);
        let t = self.types[i].0.clone();
        let reload = t == self.opened_type;
        self.relationship = None;
        self.values.clear();
        self.value_sel.clear();
        if is_continuous(&t) {
            self.text1.clear();
            self.text2.clear();
            if reload {
                if let Some(c) = self.originals.first() {
                    self.text1 = c.condition_value.clone();
                    self.op1 = Some((c.operator.0 - 2).max(0) as usize);
                }
                if let Some(c) = self.originals.get(1) {
                    self.text2 = c.condition_value.clone();
                    self.op2 = Some((c.operator.0 - 2).max(0) as usize);
                    self.relationship = Some(if c.condition_relationship == LogicalOperator::And { 0 } else { 1 });
                }
            }
            return;
        }
        self.values = match t.as_str() {
            "Gender" => vec!["Male", "Female", "Unknown", "Other"].into_iter().map(String::from).collect(),
            "Position" => vec!["Single", "Married", "Child", "Widowed", "Divorced"].into_iter().map(String::from).collect(),
            "PatientStatus" => vec!["Patient", "NonPatient", "Inactive", "Archived", "Deleted", "Deceased", "Prospective"].into_iter().map(String::from).collect(),
            "StudentStatus" => vec!["Nonstudent", "Parttime", "Fulltime"].into_iter().map(String::from).collect(),
            "Language" => {
                let mut v = vec!["none".to_string()];
                v.extend(self.langs.iter().filter(|l| !l.is_empty()).map(|l| language_name(l)));
                v
            }
            "Clinic" => {
                let mut v = vec!["Unassigned".to_string()];
                v.extend(self.lists.clinics.iter().map(|c| c.1.clone()));
                v
            }
            "BillingType" => self.lists.billing.iter().filter(|b| !b.2).map(|b| b.1.clone()).collect(),
            "PrimaryProvider" => self.provider_choices().into_iter().map(|x| x.1).collect(),
            "MedicaidID" | "MedicaidState" => vec!["Blank".to_string()],
            _ => vec![],
        };
        if !reload {
            return;
        }
        // ListValuesSetIndices.
        let has = |v: &str| self.originals.iter().any(|c| c.condition_value == v);
        let mut sel = vec![];
        if t == "Clinic" && has("0") {
            sel.push(0);
        }
        let billing: Vec<i64> = self.lists.billing.iter().filter(|b| !b.2).map(|b| b.0).collect();
        for (i, text) in self.values.iter().enumerate() {
            if t == "BillingType" && has(&billing[i].to_string()) {
                sel.push(i);
                continue;
            }
            if t == "Clinic" && i > 0 && has(&self.lists.clinics[i - 1].0.to_string()) {
                sel.push(i);
                continue;
            }
            if t == "PrimaryProvider" && has(&self.lists.provs[i].prov_num.to_string()) {
                sel.push(i);
                continue;
            }
            if has(text) {
                sel.push(i);
            }
        }
        sel.dedup();
        self.value_sel = sel;
        if let Some(c) = self.originals.first() {
            self.relationship = Some(if c.operator == ConditionOperator::Equals { 0 } else { 1 });
        }
    }
}

/// DateTime.Parse for the usual typed forms (m/d/yyyy with an optional time, yyyy-mm-dd).
fn parses_as_date(s: &str) -> bool {
    let s = s.trim();
    let date_part = s.split_whitespace().next().unwrap_or("");
    for f in ["%m/%d/%Y", "%m/%d/%y", "%Y-%m-%d", "%m-%d-%Y", "%Y/%m/%d"] {
        if chrono::NaiveDate::parse_from_str(date_part, f).is_ok() {
            return true;
        }
    }
    false
}

impl Session {
    fn required_lookups(&mut self) -> Result<Lookups> {
        let alpha = self.db.pref("ClinicListIsAlphabetical")?.as_deref() == Some("1");
        let clinics = self
            .db
            .rows(&format!("SELECT ClinicNum, Abbr, Description FROM clinic ORDER BY {}", if alpha { "Abbr" } else { "ItemOrder" }), ())?
            .into_iter()
            .map(|r| (r[0].as_i64(), r[1].as_str(), r[2].as_str()))
            .collect();
        let billing = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name, d.is_hidden)).collect();
        // The grid names any provider; the condition window lists the visible ones.
        let provs = self.db.select::<Provider>("ORDER BY ItemOrder", ())?;
        let hide_schools = self.db.pref("EasyHideDentalSchools")?.as_deref() == Some("1");
        Ok(Lookups { clinics, billing, provs, hide_schools })
    }

    fn required_fields_load(&mut self) -> Result<Vec<ReqField>> {
        let fields = self.db.select::<RequiredField>("ORDER BY FieldType, FieldName", ())?;
        let conds = self.db.select::<RequiredFieldCondition>("ORDER BY ConditionType, RequiredFieldConditionNum", ())?;
        Ok(fields
            .into_iter()
            .map(|f| {
                let conditions = conds.iter().filter(|c| c.required_field_num == f.required_field_num).cloned().collect();
                ReqField { field: f, conditions }
            })
            .collect())
    }

    /// Opens the window (Setup permission).
    pub fn required_fields_open(&mut self) -> Result<RequiredWindow> {
        self.require(EnumPermType::Setup)?;
        let fields = self.required_fields_load()?;
        let lists = self.required_lookups()?;
        let medicaid_length = self.db.pref("EnforceMedicaidIDLength")?.as_deref() == Some("1");
        let mut w = RequiredWindow { fields, field_type: 0, available: vec![], medicaid_length, medicaid_visible: false, selected: None, explanation: String::new(), lists };
        w.fill_available();
        Ok(w)
    }

    fn required_reload(&mut self, w: &mut RequiredWindow) -> Result<()> {
        w.fields = self.required_fields_load()?;
        Ok(())
    }

    /// The right arrow: the selected available fields become required.
    pub fn required_fields_add(&mut self, w: &mut RequiredWindow, selected: &[usize]) -> Result<()> {
        if selected.is_empty() {
            return Ok(());
        }
        let mut sel = selected.to_vec();
        sel.sort_unstable();
        for i in sel {
            let Some(name) = w.available.get(i).cloned() else { continue };
            let mut f = RequiredField { field_type: RequiredFieldType(w.field_type as i64), field_name: name, ..Default::default() };
            self.db.insert(&mut f)?;
        }
        self.required_reload(w)?;
        w.fill_available();
        w.selected = None;
        w.explanation.clear();
        w.medicaid_visible = false;
        Ok(())
    }

    /// Whether removing these rows needs the question (any has conditions).
    pub fn required_fields_remove_asks(w: &RequiredWindow, selected: &[usize]) -> bool {
        selected.iter().any(|&i| w.fields.get(i).is_some_and(|f| !f.conditions.is_empty()))
    }

    /// The left arrow, after the question when one was asked: the fields and their conditions are deleted. Removing
    /// MedicaidState clears the Medicaid length box.
    pub fn required_fields_remove(&mut self, w: &mut RequiredWindow, selected: &[usize]) -> Result<()> {
        if selected.is_empty() {
            return Ok(());
        }
        for &i in selected {
            let Some(f) = w.fields.get(i) else { continue };
            if f.field.field_name == "MedicaidState" {
                w.medicaid_length = false;
            }
            let n = f.field.required_field_num;
            self.db.execute("DELETE FROM requiredfieldcondition WHERE RequiredFieldNum = ?", (n,))?;
            self.db.execute("DELETE FROM requiredfield WHERE RequiredFieldNum = ?", (n,))?;
        }
        self.required_reload(w)?;
        w.fill_available();
        w.selected = None;
        w.explanation.clear();
        w.medicaid_visible = false;
        Ok(())
    }

    /// Delete under the conditions grid: every condition of the selected rows' types.
    pub fn required_conditions_delete(&mut self, w: &mut RequiredWindow, rows: &[usize]) -> Result<()> {
        if rows.is_empty() {
            return fail("Please select a condition first.");
        }
        let Some(fi) = w.selected else { return Ok(()) };
        let grid = w.condition_rows();
        for &r in rows {
            let Some(row) = grid.get(r) else { continue };
            let nums: Vec<String> = w.fields[fi].conditions.iter().filter(|c| c.condition_type == row.condition_type).map(|c| c.required_field_condition_num.to_string()).collect();
            if !nums.is_empty() {
                self.db.execute(&format!("DELETE FROM requiredfieldcondition WHERE RequiredFieldConditionNum IN({})", nums.join(",")), ())?;
            }
        }
        self.required_reload(w)?;
        Ok(())
    }

    /// Opens the condition window: Add (new) or a conditions row's double click.
    pub fn required_condition_open(&mut self, w: &RequiredWindow, row: Option<usize>) -> Result<CondEdit> {
        let Some(fi) = w.selected else { return fail("Please select one required field first.") };
        let field = &w.fields[fi];
        let (is_new, opened_type) = match row {
            None => (true, String::new()),
            Some(r) => (false, w.condition_rows().get(r).map(|x| x.condition_type.clone()).unwrap_or_default()),
        };
        let originals: Vec<RequiredFieldCondition> = if is_new { vec![] } else { field.conditions.iter().filter(|c| c.condition_type == opened_type).cloned().collect() };
        let pref = |s: &mut Session, n: &str| -> Result<String> { Ok(s.db.pref(n)?.unwrap_or_default()) };
        let langs_pref = pref(self, "LanguagesUsedByPatients")?;
        let hide_hosp = pref(self, "EasyHideHospitals")? == "1";
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let ehr = pref(self, "ShowFeatureEhr")? == "1";
        let hide_medicaid = pref(self, "EasyHideMedicaid")? == "1";
        let mut names: Vec<&str> = vec![];
        if !hide_hosp {
            names.push("AdmitDate");
        }
        names.extend(["Birthdate", "BillingType"]);
        if clinics_on {
            names.push("Clinic");
        }
        if ehr {
            names.push("DateTimeDeceased");
        }
        if !hide_hosp {
            names.push("DischargeDate");
        }
        names.push("Gender");
        if !langs_pref.is_empty() {
            names.push("Language");
        }
        if !hide_medicaid {
            names.extend(["MedicaidID", "MedicaidState"]);
        }
        names.extend(["Position", "PatientStatus", "PrimaryProvider", "StudentStatus"]);
        let types: Vec<(String, String)> = names
            .into_iter()
            .filter(|n| !(is_new && field.conditions.iter().any(|c| c.condition_type == *n)))
            .map(|n| (n.to_string(), if n == "Birthdate" { "Age".to_string() } else { n.to_string() }))
            .collect();
        let mut lists = self.required_lookups()?;
        lists.provs.retain(|p| !p.is_hidden);
        let mut e = CondEdit {
            is_new,
            field_num: field.field.required_field_num,
            opened_type: opened_type.clone(),
            originals,
            types,
            type_sel: None,
            values: vec![],
            value_sel: vec![],
            relationship: None,
            op1: None,
            op2: None,
            text1: String::new(),
            text2: String::new(),
            langs: langs_pref.split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
            lists,
        };
        if let Some(i) = e.types.iter().position(|t| t.0 == opened_type) {
            e.choose_type(i);
        }
        Ok(e)
    }

    /// The condition window's Delete: a new condition just closes (false: nothing changed).
    pub fn required_condition_delete(&mut self, e: &CondEdit) -> Result<bool> {
        if e.is_new {
            return Ok(false);
        }
        self.delete_conditions(&e.originals)?;
        Ok(true)
    }

    fn delete_conditions(&mut self, conds: &[RequiredFieldCondition]) -> Result<()> {
        if conds.is_empty() {
            return Ok(());
        }
        let nums: Vec<String> = conds.iter().map(|c| c.required_field_condition_num.to_string()).collect();
        self.db.execute(&format!("DELETE FROM requiredfieldcondition WHERE RequiredFieldConditionNum IN({})", nums.join(",")), ())?;
        Ok(())
    }

    /// The condition window's Save. Like 24.3, a continuous type's old conditions are deleted before the second
    /// value is checked, so a failed second check leaves the type with no conditions.
    pub fn required_condition_save(&mut self, e: &mut CondEdit) -> Result<()> {
        let Some(ti) = e.type_sel else { return fail("Please select a condition type.") };
        let t = e.types[ti].0.clone();
        let new = |value: String, op: ConditionOperator| RequiredFieldCondition { required_field_num: e.field_num, condition_type: t.clone(), operator: op, condition_value: value, ..Default::default() };
        if is_continuous(&t) {
            if e.text1.is_empty() {
                return fail("Please enter a condition value.");
            }
            let Some(op1) = e.op1 else { return fail("Please select an operator from the drop down list.") };
            if t == "Birthdate" && e.text1.trim().parse::<i32>().is_err() {
                return fail("Please enter a valid integer.");
            }
            if t != "Birthdate" && !parses_as_date(&e.text1) {
                return fail("Please enter a valid date.");
            }
            let mut c1 = new(e.text1.clone(), ConditionOperator(op1 as i64 + 2));
            let originals = std::mem::take(&mut e.originals);
            self.delete_conditions(&originals)?;
            if e.text2.is_empty() {
                self.db.insert(&mut c1)?;
                return Ok(());
            }
            let Some(op2) = e.op2 else { return fail("Please select an operator from the drop down list.") };
            let Some(rel) = e.relationship else { return fail("Please select 'And' or 'Or'.") };
            if t == "Birthdate" && e.text2.trim().parse::<i32>().is_err() {
                return fail("Please enter a valid integer.");
            }
            if t != "Birthdate" && !parses_as_date(&e.text2) {
                return fail("Please enter a valid date.");
            }
            let mut c2 = new(e.text2.clone(), ConditionOperator(op2 as i64 + 2));
            let r = if rel == 0 { LogicalOperator::And } else { LogicalOperator::Or };
            c1.condition_relationship = r;
            c2.condition_relationship = r;
            self.db.insert(&mut c1)?;
            self.db.insert(&mut c2)?;
            return Ok(());
        }
        let fk = matches!(t.as_str(), "BillingType" | "Clinic" | "PrimaryProvider");
        let Some(rel) = e.relationship else { return fail("Please select 'Is' or 'Is not'.") };
        e.value_sel.retain(|&i| i < e.values.len());
        if e.value_sel.is_empty() {
            return fail(if fk { "Please select a condition value." } else { "Please select a value." });
        }
        let values: Vec<String> = if fk {
            let billing: Vec<i64> = e.lists.billing.iter().filter(|b| !b.2).map(|b| b.0).collect();
            e.value_sel
                .iter()
                .map(|&i| match t.as_str() {
                    "PrimaryProvider" => e.lists.provs[i].prov_num,
                    "BillingType" => billing[i],
                    _ => {
                        if i == 0 {
                            0
                        } else {
                            e.lists.clinics[i - 1].0
                        }
                    }
                })
                .map(|n| n.to_string())
                .collect()
        } else {
            e.value_sel.iter().map(|&i| e.values[i].clone()).collect()
        };
        self.delete_conditions(&e.originals)?;
        let op = if rel == 0 { ConditionOperator::Equals } else { ConditionOperator::NotEquals };
        for v in values {
            let mut c = new(v, op);
            self.db.insert(&mut c)?;
        }
        Ok(())
    }

    /// After the condition window's OK: the conditions are read again.
    pub fn required_fields_refresh(&mut self, w: &mut RequiredWindow) -> Result<()> {
        self.required_reload(w)
    }

    /// Changing the field type combo.
    pub fn required_fields_type(w: &mut RequiredWindow, t: usize) {
        w.field_type = t;
        w.fill_available();
    }

    /// Closing: the Medicaid box is saved (with the Prefs signal when it changed), the RequiredFields signal goes out,
    /// and the menu writes its log entry.
    pub fn required_fields_close(&mut self, w: &RequiredWindow) -> Result<()> {
        let v = if w.medicaid_length { "1" } else { "0" };
        if (self.db.pref("EnforceMedicaidIDLength")?.as_deref() == Some("1")) != w.medicaid_length {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'EnforceMedicaidIDLength'", (v,))?;
            crate::setup_provs::signal(self, InvalidType::Prefs)?;
        }
        crate::setup_provs::signal(self, InvalidType::RequiredFields)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Required Fields", 0)
    }
}
