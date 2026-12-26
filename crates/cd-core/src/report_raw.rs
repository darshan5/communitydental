//! Standard Reports that build a query and show its result: Patients - Raw (FormRpPatients, whose result goes to
//! the User Query window), Referrals - Raw (FormRpReferrals) and Patient Notes (FormSearchPatNotes), both shown in
//! the older query window. The SQL text is built exactly as 24.3 builds it, quirks included.
use crate::user_query::net_parse_date_time;
use crate::{security_log, Result, Session};
use cd_model::{Def, DefCat, EnumPermType, FeeSched, Provider, ProviderStatus};
use chrono::{Datelike, NaiveDate};

/// The conditions list (LIKE first; = is the second).
pub const CONDITIONS: [&str; 7] = ["LIKE", "=", ">", "<", ">=", "<=", "<>"];

/// FormRpPatients' WHERE drop-down.
pub const PAT_FILTER: [&str; 45] = [
    "Address", "Address2", "Age", "ApptModNote", "BillingType", "Birthdate", "Birthday", "City", "ChartNumber", "CreditType", "Email", "EstBalance", "AddrNote", "FamFinUrgNote", "FeeSched",
    "First Complete Proc", "First Visit Date", "FName", "Gender", "HmPhone", "Last Complete Proc", "Last Visit Date", "LName", "MedUrgNote", "MiddleI", "PatNum", "PatStatus", "Position",
    "Preferred", "PriProv", "RecallStatus", "Referred From Provider", "Referred From Patient", "Salutation", "SecProv", "SchoolName", "SSN", "State", "StudentStatus", "WirelessPhone",
    "WkPhone", "Zip", "", "", "",
];

/// The filters' real count (the array is padded).
pub fn pat_filters() -> &'static [&'static str] {
    &PAT_FILTER[..42]
}

/// FormRpPatients' patient SELECT list.
pub const PAT_SELECT: [&str; 70] = [
    "PatNum", "LName", "FName", "MiddleI", "Preferred", "Salutation", "Address", "Address2", "City", "State", "Zip", "HmPhone", "WkPhone", "WirelessPhone", "Birthdate", "Email", "SSN",
    "Gender", "PatStatus", "Position", "CreditType", "BillingType", "ChartNumber", "PriProv", "SecProv", "FeeSched", "ApptModNote", "AddrNote", "EstBalance", "FamFinUrgNote", "Guarantor",
    "ImageFolder", "MedUrgNote", "RecallStatus", "SchoolName", "StudentStatus", "MedicaidID", "Bal_0_30", "Bal_31_60", "Bal_61_90", "BalOver90", "InsEst", "BalTotal", "EmployerNum",
    "County", "GradeLevel", "Urgency", "DateFirstVisit", "ClinicNum", "HasIns", "TrophyFolder", "Ward", "AdmitDate", "Title", "PayPlanDue", "SiteNum", "DateTStamp", "ResponsParty",
    "First Complete Proc", "Last Complete Proc", "", "", "", "", "", "", "", "", "", "",
];

pub fn pat_select() -> &'static [&'static str] {
    &PAT_SELECT[..60]
}

/// FormRpPatients' referral SELECT list (each shown as name_1).
pub const PAT_REF_SELECT: [&str; 20] =
    ["LName", "FName", "MName", "Title", "Address", "Address2", "City", "ST", "Zip", "Telephone", "Phone2", "Email", "IsHidden", "NotPerson", "PatNum", "ReferralNum", "Specialty", "SSN", "UsingTIN", "Note"];

/// FormRpReferrals' SELECT list and its WHERE drop-down (the same names).
pub const REF_FIELDS: [&str; 19] =
    ["Address", "Address2", "City", "Email", "FName", "IsHidden", "LName", "MName", "Note", "NotPerson", "Phone2", "ReferralNum", "Specialty", "SSN", "ST", "Telephone", "Title", "UsingTIN", "Zip"];

/// How a filter is entered.
#[derive(Clone, Debug, PartialEq)]
pub enum FilterKind {
    Text,
    Date,
    Age,
    /// Pick from a list; `fixed_condition` is Position's (= only).
    List { options: Vec<String>, fixed_condition: bool },
}

/// What the user typed or picked for a filter.
#[derive(Clone, Debug, PartialEq)]
pub enum FilterValue {
    Text(String),
    Items(Vec<usize>),
}

/// The lists the patient builder picks from (in the caches' orders).
#[derive(Clone, Debug, Default)]
pub struct PatLists {
    pub fee_scheds: Vec<FeeSched>,
    pub providers: Vec<Provider>,
    pub billing_types: Vec<Def>,
    pub recall_status: Vec<Def>,
}

/// FormRpPatients.
#[derive(Clone, Debug, Default)]
pub struct PatientsRaw {
    pub lists: PatLists,
    /// Selected rows of the patient SELECT list, the referral SELECT list and the referral types (ascending).
    pub pat_selected: Vec<usize>,
    pub ref_selected: Vec<usize>,
    pub ref_types: Vec<i64>,
    /// The WHERE rows.
    pub prereq: Vec<String>,
    using_ins: Vec<bool>,
    using_ref_dent: Vec<bool>,
    using_ref_pat: Vec<bool>,
    using_first: Vec<bool>,
    using_last: Vec<bool>,
    using_recall: Vec<bool>,
    using_fcomplete: Vec<bool>,
    using_lcomplete: Vec<bool>,
    last_date: String,
    first_date: String,
    // CreateSQL's results.
    is_where_relation: bool,
    need_ins: bool,
    need_ref_dent: bool,
    need_ref_pat: bool,
    need_first: bool,
    need_last: bool,
    need_recall: bool,
    ref_to_sel: bool,
    sql_select: String,
    sql_from: String,
    sql_where_rel: String,
    sql_where_cmp: String,
    sql_group: String,
    /// The SQL box.
    pub sql: String,
    /// OK is enabled (a field is selected).
    pub ok_enabled: bool,
}

/// TextDate: blank or a date from 1880 to 2100 (M/d alone is this year, as DateTime.Parse reads it).
fn valid_date(s: &str, today: NaiveDate) -> Option<Option<NaiveDate>> {
    let t = s.trim();
    if t.is_empty() {
        return Some(None);
    }
    let d = if let Some((m, d)) = t.split_once('/').filter(|(_, d)| !d.contains('/')) {
        NaiveDate::from_ymd_opt(today.year(), m.trim().parse().ok()?, d.trim().parse().ok()?)?
    } else {
        net_parse_date_time(t, today)?.date()
    };
    if d.year() < 1880 || d.year() > 2100 {
        return None;
    }
    Some(Some(d))
}

impl PatientsRaw {
    pub fn kind(&self, field: &str) -> Option<FilterKind> {
        let list = |options: Vec<String>| Some(FilterKind::List { options, fixed_condition: false });
        match field {
            "Address" | "Address2" | "ApptModNote" | "ChartNumber" | "City" | "CreditType" | "Email" | "EstBalance" | "AddrNote" | "FamFinUrgNote" | "FName" | "HmPhone" | "LName"
            | "MedUrgNote" | "MiddleI" | "PatNum" | "Preferred" | "Salutation" | "SchoolName" | "State" | "StudentStatus" | "WirelessPhone" | "WkPhone" | "Zip" | "SSN"
            | "Referred From Provider" | "Referred From Patient" => Some(FilterKind::Text),
            "Age" => Some(FilterKind::Age),
            "Birthdate" | "Last Visit Date" | "First Visit Date" | "Birthday" | "First Complete Proc" | "Last Complete Proc" => Some(FilterKind::Date),
            "PatStatus" => list(crate::user_query::old::patient_status_names().iter().map(|x| x.to_string()).collect()),
            "Gender" => list(crate::user_query::old::patient_gender_names().iter().map(|x| x.to_string()).collect()),
            "Position" => Some(FilterKind::List { options: crate::user_query::old::patient_position_names().iter().map(|x| x.to_string()).collect(), fixed_condition: true }),
            "FeeSched" => list(self.lists.fee_scheds.iter().map(|f| if f.is_hidden { format!("{}(hidden)", f.description) } else { f.description.clone() }).collect()),
            "BillingType" => list(self.lists.billing_types.iter().map(|d| if d.is_hidden { format!("{}(hidden)", d.item_name) } else { d.item_name.clone() }).collect()),
            "RecallStatus" => list(self.lists.recall_status.iter().map(|d| if d.is_hidden { format!("{}(hidden)", d.item_name) } else { d.item_name.clone() }).collect()),
            "PriProv" | "SecProv" => list(
                self.lists
                    .providers
                    .iter()
                    .map(|p| {
                        let mut s = format!("{}, {} {}", p.l_name, p.mi, p.f_name);
                        if p.is_hidden {
                            s += "(hidden)";
                        }
                        if p.prov_status == ProviderStatus::Deleted {
                            s += "(deleted)";
                        }
                        s
                    })
                    .collect(),
            ),
            _ => None,
        }
    }

    /// The help line beside the box.
    pub fn help(field: &str) -> &'static str {
        match field {
            "SSN" => "Type in SSN as 123456789",
            "Referred From Provider" => "Type in last name of provider",
            "Referred From Patient" => "Type in last name of patient",
            "Age" => "Please Input a number",
            "Birthdate" | "Last Visit Date" | "First Visit Date" | "First Complete Proc" | "Last Complete Proc" => "Type Date as mm/dd/yyyy",
            "Birthday" => "Type Date as mm/dd",
            _ => "",
        }
    }

    fn push_flags(&mut self) {
        self.using_ref_dent.push(false);
        self.using_ref_pat.push(false);
        self.using_first.push(false);
        self.using_last.push(false);
        self.using_recall.push(false);
        self.using_ins.push(false);
        self.using_fcomplete.push(false);
        self.using_lcomplete.push(false);
    }

    /// butAddFilter_Click. `cond` is the selected condition (Position always uses =).
    pub fn add_filter(&mut self, field: &str, cond: usize, value: &FilterValue, today: NaiveDate) -> std::result::Result<(), String> {
        let Some(kind) = self.kind(field) else { return Ok(()) };
        // Add stays disabled until a list row is picked.
        if matches!(kind, FilterKind::List { .. }) && !matches!(value, FilterValue::Items(v) if !v.is_empty()) {
            return Ok(());
        }
        let text = match value {
            FilterValue::Text(t) => t.clone(),
            _ => String::new(),
        };
        let is_date = kind == FilterKind::Date;
        let date = if is_date { valid_date(&text, today) } else { Some(None) };
        let age_ok = if kind == FilterKind::Age { text.is_empty() || text.trim().parse::<i64>().is_ok_and(|n| (0..=125).contains(&n)) } else { true };
        if date.is_none() || !age_ok || (is_date && text.is_empty()) {
            return Err("Please fix data entry errors first.".into());
        }
        if kind == FilterKind::Age && text.is_empty() {
            return Err("Please enter age.".into());
        }
        let cond = if matches!(kind, FilterKind::List { fixed_condition: true, .. }) { 1 } else { cond };
        let op = CONDITIONS[cond];
        self.push_flags();
        let last = self.using_ins.len() - 1;
        match &kind {
            FilterKind::Text => {
                let t = &text;
                match field {
                    "Referred From Provider" => {
                        self.prereq.push(if cond == 0 { format!("referral.patnum=0 AND referral.LName LIKE '%{t}%'") } else { format!("referral.patnum=0 AND referral.LName {op} '{t}'") });
                        self.using_ref_dent[last] = true;
                    }
                    "Referred From Patient" => {
                        self.prereq.push(if cond == 0 { format!("referral.patnum > '0' AND referral.LName LIKE '%{t}%'") } else { format!("referral.patnum > '0' AND referral.LName {op} '{t}'") });
                        self.using_ref_pat[last] = true;
                    }
                    _ => self.prereq.push(if cond == 0 { format!("patient.{field} LIKE '%{t}%'") } else { format!("patient.{field} {op} '{t}'") }),
                }
            }
            FilterKind::Age => {
                let n: i64 = text.trim().parse().unwrap_or(0);
                self.prereq.push(if cond == 0 {
                    format!("IF(patient.Birthdate > DATE('0001-01-01'),TIMESTAMPDIFF(YEAR, patient.Birthdate,CURDATE()) LIKE '%{n}%' ,false)")
                } else {
                    format!("IF(patient.Birthdate > DATE('0001-01-01'),TIMESTAMPDIFF(YEAR, patient.Birthdate,CURDATE()) {op} {n} ,false)")
                });
            }
            FilterKind::Date => {
                let d = date.flatten().unwrap();
                let iso = d.format("%Y-%m-%d").to_string();
                match field {
                    "First Visit Date" | "Last Visit Date" => {
                        let f = if field == "First Visit Date" { "MIN" } else { "MAX" };
                        let body = if cond == 0 { format!("{f}(procdate) LIKE '%{iso}%'") } else { format!("{f}(procdate) {op} '{iso}'") };
                        self.prereq.push(format!("*HAVING {body}"));
                        if f == "MIN" {
                            self.first_date = body;
                            self.using_first[last] = true;
                        } else {
                            self.last_date = body;
                            self.using_last[last] = true;
                        }
                    }
                    "Birthday" => {
                        self.prereq.push(if cond == 0 { format!("MONTH(Birthdate) = '{}'", d.month()) } else { format!("SUBSTRING(Birthdate,6,5) {op} '{}'", d.format("%m-%d")) });
                    }
                    "First Complete Proc" | "Last Complete Proc" => {
                        let is_min = field.starts_with('F');
                        let body = format!("(SELECT {}(ProcDate) FROM procedurelog WHERE procedurelog.PatNum = patient.PatNum AND procedurelog.ProcStatus = 2)", if is_min { "MIN" } else { "MAX" });
                        let dt = if op == "LIKE" { format!("'%{iso}%'") } else { format!("'{iso}'") };
                        self.prereq.push(format!("{body} {op} {dt}"));
                        let n = self.using_fcomplete.len() - 1;
                        if is_min {
                            self.using_fcomplete[n] = true;
                        } else {
                            self.using_lcomplete[n] = true;
                        }
                    }
                    _ => {
                        self.prereq.push(if cond == 0 { format!("{field} Like '%{iso}%'") } else { format!("{field} {op} '{iso}'") });
                    }
                }
            }
            FilterKind::List { .. } => {
                let FilterValue::Items(items) = value else { return Ok(()) };
                let mut items = items.clone();
                items.sort();
                items.dedup();
                let column = match field {
                    "FeeSched" => "patient.FeeSched",
                    "BillingType" => "patient.BillingType",
                    "RecallStatus" => "recall.RecallStatus",
                    "PriProv" => "patient.PriProv",
                    "SecProv" => "patient.SecProv",
                    "PatStatus" => "patient.PatStatus",
                    "Gender" => "patient.Gender",
                    "Position" => "patient.Position",
                    _ => "",
                };
                if field == "RecallStatus" {
                    let n = self.using_recall.len() - 1;
                    self.using_recall[n] = true;
                }
                for (i, ix) in items.iter().enumerate() {
                    if i > 0 {
                        self.using_ins.push(false);
                        self.using_ref_dent.push(false);
                        self.using_ref_pat.push(false);
                        self.using_first.push(false);
                        self.using_last.push(false);
                        self.using_recall.push(field == "RecallStatus");
                        self.using_fcomplete.push(false);
                        self.using_lcomplete.push(false);
                    }
                    let key = match field {
                        "FeeSched" => self.lists.fee_scheds[*ix].fee_sched_num.to_string(),
                        "BillingType" => self.lists.billing_types[*ix].def_num.to_string(),
                        "RecallStatus" => self.lists.recall_status[*ix].def_num.to_string(),
                        "PriProv" | "SecProv" => self.lists.providers[*ix].prov_num.to_string(),
                        _ => ix.to_string(),
                    };
                    let mut item = if i == 0 { "(".to_string() } else { "OR ".to_string() };
                    item += &format!("{column} {op} '{key}'");
                    if i == items.len() - 1 {
                        item.push(')');
                    }
                    self.prereq.push(item);
                }
            }
        }
        self.create_sql();
        Ok(())
    }

    /// butDeleteFilter_Click (the recall flags aren't removed, as in 24.3).
    pub fn delete_filters(&mut self, selected: &[usize]) {
        let mut sel: Vec<usize> = selected.to_vec();
        sel.sort();
        while let Some(i) = sel.pop() {
            if i >= self.prereq.len() {
                continue;
            }
            self.using_ins.remove(i);
            self.using_ref_dent.remove(i);
            self.using_ref_pat.remove(i);
            self.using_first.remove(i);
            self.using_last.remove(i);
            self.using_fcomplete.remove(i);
            self.using_lcomplete.remove(i);
            remove_prereq(&mut self.prereq, i);
        }
        self.create_sql();
    }

    /// The SELECT lists and referral types chosen (the list box gives selections in list order).
    pub fn set_selected(&mut self, mut pat: Vec<usize>, mut refs: Vec<usize>, mut ref_types: Vec<i64>) {
        pat.sort();
        pat.dedup();
        refs.sort();
        refs.dedup();
        ref_types.sort();
        ref_types.dedup();
        self.pat_selected = pat;
        self.ref_selected = refs;
        self.ref_types = ref_types;
        self.create_sql();
    }

    /// CreateSQL.
    pub fn create_sql(&mut self) {
        self.tables_needed();
        self.create_select();
        self.create_from();
        self.create_where_relation();
        self.create_where_comparison();
        self.create_group();
        self.sql = format!("{}{}{}{}{}", self.sql_select, self.sql_from, self.sql_where_rel, self.sql_where_cmp, self.sql_group);
    }

    fn tables_needed(&mut self) {
        self.is_where_relation = false;
        self.need_ins = false;
        self.need_ref_dent = false;
        self.need_ref_pat = false;
        self.need_first = false;
        self.need_last = false;
        self.need_recall = false;
        for i in 0..self.using_ins.len() {
            let g = |v: &Vec<bool>| v.get(i).copied().unwrap_or(false);
            if g(&self.using_ins) {
                self.need_ins = true;
                self.is_where_relation = true;
            } else if g(&self.using_ref_dent) {
                self.need_ref_dent = true;
                self.is_where_relation = true;
            } else if g(&self.using_ref_pat) {
                self.need_ref_pat = true;
                self.is_where_relation = true;
            } else if g(&self.using_first) {
                self.need_first = true;
                self.is_where_relation = true;
            } else if g(&self.using_last) {
                self.need_last = true;
                self.is_where_relation = true;
            } else if g(&self.using_recall) {
                self.need_recall = true;
                self.is_where_relation = true;
            }
        }
        if self.pat_selected.iter().any(|i| PAT_SELECT[*i] == "RecallStatus") {
            self.need_recall = true;
            self.is_where_relation = true;
        }
    }

    fn create_select(&mut self) {
        let mut pat_sel = false;
        self.ref_to_sel = false;
        self.sql_select.clear();
        self.ok_enabled = false;
        if !self.pat_selected.is_empty() {
            pat_sel = true;
            self.sql_select = "SELECT ".into();
            for (i, ix) in self.pat_selected.iter().enumerate() {
                let field = PAT_SELECT[*ix];
                if i > 0 {
                    self.sql_select.push(',');
                }
                if field.contains("st Complete Proc") {
                    let mm = if field.starts_with('F') { "MIN" } else { "MAX" };
                    self.sql_select += &format!("(SELECT {mm}(ProcDate) FROM procedurelog WHERE procedurelog.PatNum = patient.PatNum AND procedurelog.ProcStatus = 2) AS ");
                    self.sql_select += if mm == "MIN" { "'First Complete Proc Date'" } else { "'Last Complete Proc Date'" };
                } else if field == "RecallStatus" {
                    self.sql_select += &format!("recall.{field}");
                } else {
                    self.sql_select += &format!("patient.{field}");
                }
            }
            self.sql_select.push(' ');
            self.ok_enabled = true;
        }
        if !self.ref_selected.is_empty() {
            self.ref_to_sel = true;
            if !pat_sel {
                self.sql_select = "SELECT ".into();
            } else {
                self.sql_select.push(',');
            }
            for (i, ix) in self.ref_selected.iter().enumerate() {
                let field = PAT_REF_SELECT[*ix];
                if i > 0 {
                    self.sql_select.push(',');
                }
                self.sql_select += &format!("referral.{field} {field}_1");
            }
            self.sql_select.push(' ');
            self.ok_enabled = true;
        }
    }

    fn create_from(&mut self) {
        self.sql_from = "FROM patient".into();
        if self.ref_to_sel || self.need_ref_pat || self.need_ref_dent {
            self.sql_from += ",referral,refattach";
        }
        if self.need_recall {
            self.sql_from += ",recall";
        }
        if self.need_ins {
            self.sql_from += ",insplan";
        }
        if self.need_first || self.need_last {
            self.sql_from += ",procedurelog";
        }
        self.sql_from.push(' ');
    }

    fn create_where_relation(&mut self) {
        let mut w: Vec<String> = vec![];
        if self.ref_to_sel || self.need_ref_pat || self.need_ref_dent {
            w.push("patient.patnum=refattach.patnum".into());
            w.push("referral.referralnum=refattach.referralnum".into());
            if !self.ref_types.is_empty() {
                w.push(format!("refattach.RefType IN ({}) ", self.ref_types.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")));
            }
        }
        if self.need_ins {
            w.push("(patient.priplannum=insplan.plannum OR patient.secplannum=insplan.plannum)".into());
        }
        if self.need_first || self.need_last {
            w.push("procedurelog.patnum=patient.patnum".into());
            w.push("procedurelog.procstatus!=6".into());
        }
        if self.need_recall {
            w.push("recall.PatNum=patient.PatNum".into());
        }
        self.sql_where_rel = if !self.is_where_relation && !self.ref_to_sel { String::new() } else { format!("WHERE {} ", w.join(" AND ")) };
    }

    fn create_where_comparison(&mut self) {
        let mut count = 0;
        if !self.is_where_relation && !self.ref_to_sel && !self.prereq.is_empty() {
            self.sql_where_cmp = "WHERE ".into();
        } else if !self.sql_where_rel.is_empty() && !self.prereq.is_empty() && !self.prereq[0].starts_with('*') {
            self.sql_where_cmp = "AND ".into();
        } else {
            self.sql_where_cmp.clear();
        }
        for (i, field) in self.prereq.iter().enumerate() {
            if field.starts_with('*') {
                continue;
            }
            if count == 0 && !self.is_where_relation {
                self.sql_where_cmp += field;
            } else if field.starts_with("OR") {
                self.sql_where_cmp += &format!(" {field}");
            } else {
                self.sql_where_cmp += &format!("{}{field}", if i == 0 { " " } else { " AND " });
            }
            count += 1;
        }
    }

    fn create_group(&mut self) {
        self.sql_group = match (self.need_last, self.need_first) {
            (true, false) => format!(" GROUP BY procedurelog.patnum HAVING {}", self.last_date),
            (true, true) => format!(" GROUP BY procedurelog.patnum HAVING {} AND {}", self.last_date, self.first_date),
            (false, true) => format!(" GROUP BY procedurelog.patnum HAVING {}", self.first_date),
            _ => String::new(),
        };
    }
}

/// RemoveListPrerequisitesItem: a row with only one of the brackets passes it to its neighbour.
fn remove_prereq(list: &mut Vec<String>, i: usize) {
    let item = list[i].clone();
    if item.contains('(') && item.contains(')') {
        list.remove(i);
    } else if item.contains(')') {
        if i > 0 {
            list[i - 1].push(')');
        }
        list.remove(i);
    } else if item.contains('(') {
        if let Some(next) = list.get(i + 1).cloned() {
            let temp = if next.starts_with("OR") {
                format!("({}", next.get(3..).unwrap_or(""))
            } else if next.starts_with("AND") {
                format!("({}", next.get(4..).unwrap_or(""))
            } else {
                String::new()
            };
            list[i + 1] = temp;
        }
        list.remove(i);
    } else {
        list.remove(i);
    }
}

/// FormRpReferrals.
#[derive(Clone, Debug, Default)]
pub struct ReferralsRaw {
    /// ProviderSpecialties definitions (not hidden), for the Specialty filter.
    pub specialties: Vec<Def>,
    pub selected: Vec<usize>,
    pub prereq: Vec<String>,
    sql_select: String,
    sql_where: String,
    pub sql: String,
    pub ok_enabled: bool,
}

impl ReferralsRaw {
    pub fn kind(&self, field: &str) -> Option<FilterKind> {
        match field {
            "Address" | "Address2" | "City" | "Email" | "FName" | "LName" | "MName" | "Note" | "Phone2" | "ReferralNum" | "ST" | "SSN" | "Telephone" | "Title" | "Zip" => Some(FilterKind::Text),
            "Specialty" => Some(FilterKind::List { options: self.specialties.iter().map(|d| d.item_name.clone()).collect(), fixed_condition: false }),
            "UsingTIN" | "IsHidden" | "NotPerson" => Some(FilterKind::List { options: vec!["False".into(), "True".into()], fixed_condition: false }),
            _ => None,
        }
    }

    fn fill_sql(&mut self) {
        self.sql = format!("{}FROM referral {}", self.sql_select, self.sql_where);
    }

    /// listSelect_SelectedIndexChanged.
    pub fn set_selected(&mut self, mut sel: Vec<usize>) {
        sel.sort();
        sel.dedup();
        self.selected = sel;
        if self.selected.is_empty() {
            self.sql_select.clear();
            self.ok_enabled = false;
        } else {
            self.sql_select = format!("SELECT {} ", self.selected.iter().map(|i| REF_FIELDS[*i]).collect::<Vec<_>>().join(", "));
            self.ok_enabled = true;
        }
        self.fill_sql();
    }

    fn create_where(&mut self) {
        self.sql_where = "WHERE ".into();
        for (i, p) in self.prereq.iter().enumerate() {
            if i == 0 {
                self.sql_where += p;
            } else if p.get(..2) == Some("OR") {
                self.sql_where += &format!(" {p}");
            } else {
                self.sql_where += &format!(" AND {p}");
            }
        }
        self.fill_sql();
        if !self.selected.is_empty() {
            self.ok_enabled = true;
        }
    }

    /// butAddFilter_Click.
    pub fn add_filter(&mut self, field: &str, cond: usize, value: &FilterValue) {
        let Some(kind) = self.kind(field) else { return };
        let op = CONDITIONS[cond];
        match (&kind, value) {
            (FilterKind::Text, FilterValue::Text(t)) => {
                self.prereq.push(if cond == 0 { format!("{field} LIKE '%{t}%'") } else { format!("{field} {op} '{t}'") });
            }
            (FilterKind::List { .. }, FilterValue::Items(items)) => {
                let mut items = items.clone();
                items.sort();
                items.dedup();
                if field == "Specialty" {
                    for (i, ix) in items.iter().enumerate() {
                        let mut s = if i == 0 { "(".to_string() } else { "OR ".to_string() };
                        s += &format!("Specialty {op} '{}'", self.specialties[*ix].def_num);
                        if i == items.len() - 1 {
                            s.push(')');
                        }
                        self.prereq.push(s);
                    }
                } else {
                    for ix in items {
                        self.prereq.push(if cond == 0 { format!("{field} LIKE '%{ix}%'") } else { format!("{field} {op} '{ix}'") });
                    }
                }
            }
            _ => return,
        }
        self.create_where();
    }

    /// butDeleteFilter_Click.
    pub fn delete_filters(&mut self, selected: &[usize]) {
        let mut sel: Vec<usize> = selected.to_vec();
        sel.sort();
        for i in sel.into_iter().rev() {
            if i < self.prereq.len() {
                self.prereq.remove(i);
            }
        }
        if !self.prereq.is_empty() {
            self.create_where();
        } else {
            self.sql_where.clear();
        }
        self.fill_sql();
    }
}

/// FormSearchPatNotes: the query for a phrase (tabs and line feeds taken out).
pub fn patient_notes_sql(phrase: &str) -> String {
    let p = phrase.replace('\t', "").replace('\n', "");
    let mut s = String::from("SELECT LName,FName,Preferred,PatStatus,Gender,Birthdate,Address,Address2,City,State,zip,HmPhone,Wkphone,");
    s += "WirelessPhone,Guarantor,PriProv,AddrNote,FamFinUrgNote,MedUrgNote,ApptModNote,DateFirstVisit";
    s += &format!(" FROM patient WHERE AddrNote LIKE '%{p}%' ");
    s += &format!("or FamFinUrgNote LIKE '%{p}%' ");
    s += &format!("or MedUrgNote LIKE '%{p}%' ");
    s += &format!("or ApptModNote LIKE '%{p}%' ");
    s += &format!("or EmploymentNote LIKE '%{p}%' ");
    s
}

/// FormRpPHRawScreen's dates as it opens: the first and last day of last month.
pub fn screening_raw_dates(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let last = first.pred_opt().unwrap();
    (NaiveDate::from_ymd_opt(last.year(), last.month(), 1).unwrap(), last)
}

/// FormRpPHRawScreen's query: the screenings of the groups dated from..to with their group, school and county (the
/// six dental columns left out for a medical practice or clinic).
pub fn screening_raw_sql(from: NaiveDate, to: NaiveDate, medical: bool) -> String {
    let mut q = "SELECT SGDate,ProvName,County,county.CountyCode,\r\n\t\t\t\tsite.Description AS schoolName,site.Note AS schoolCode,site.PlaceService,screen.GradeLevel,Age,Birthdate,RaceOld,Gender,Urgency,".to_string();
    if !medical {
        q += "HasCaries,EarlyChildCaries,CariesExperience,ExistingSealants,NeedsSealants,MissingAllTeeth,";
    }
    q += "Comments \r\n\t\t\t\tFROM screen\r\n\t\t\t\tLEFT JOIN screengroup ON screengroup.ScreenGroupNum=screen.ScreenGroupNum\r\n\t\t\t\tLEFT JOIN site ON screengroup.GradeSchool=site.Description\r\n\t\t\t\tLEFT JOIN county ON screengroup.County=county.CountyName\r\n\t\t\t\tWHERE SGDate >= ";
    q += &format!("'{}' AND SGDate <= '{}'", from.format("%Y-%m-%d"), to.format("%Y-%m-%d"));
    q
}

/// FormRpPHRawPop's query: the patients with a completed procedure from..to, or with an adjustment of one of the
/// chosen types (the broken appointment types) in the range, with the first procedure date, its provider, county,
/// school, grade, races and the number of those adjustments. `types` are the chosen adjustment types' DefNums, in
/// the list's order. Built as 24.3 builds it, whitespace included.
pub fn population_raw_sql(from: NaiveDate, to: NaiveDate, types: &[i64]) -> String {
    let mut t = String::new();
    for (i, n) in types.iter().enumerate() {
        t += if i == 0 { "(" } else { "OR " };
        t += &format!("AdjType='{n}' ");
    }
    t += ")";
    let d = |x: NaiveDate| format!("'{}'", x.format("%Y-%m-%d"));
    let mut q = "SELECT patient.PatNum,MIN(procedurelog.ProcDate) AS ProcDate,\r\n\t\t\t\tCONCAT(CONCAT(provider.LName,', '),provider.FName) as ProvName,\r\n\t\t\t\tpatient.County,county.CountyCode,\r\n\t\t\t\tsite.Description AS gradeschool,site.Note AS schoolCode,patient.GradeLevel,patient.Birthdate,".to_string();
    q += "GROUP_CONCAT(DISTINCT patientrace.Race SEPARATOR ',')";
    q += " Race,patient.Gender,patient.Urgency,patient.BillingType,\r\n\t\t\t\tpatient.PlannedIsDone,broken.NumberBroken\r\n\t\t\t\tFROM patient\r\n\t\t\t\tLEFT JOIN patientrace ON patient.PatNum=patientrace.PatNum\r\n\t\t\t\tLEFT JOIN procedurelog ON procedurelog.PatNum=patient.PatNum\r\n\t\t\t\tLEFT JOIN provider ON procedurelog.ProvNum=provider.ProvNum\r\n\t\t\t\tLEFT JOIN site ON patient.SiteNum=site.SiteNum\r\n\t\t\t\tLEFT JOIN county ON patient.County=county.CountyName\r\n\t\t\t\tLEFT JOIN (\r\n\t\t\t\t\t\tSELECT PatNum,COUNT(*) NumberBroken\r\n\t\t\t\t\t\tFROM adjustment WHERE ";
    q += &t;
    q += &format!("AND adjustment.AdjDate >= {} ", d(from));
    q += &format!("AND adjustment.AdjDate <= {} ", d(to));
    q += "GROUP BY adjustment.PatNum\r\n\t\t\t\t) broken ON broken.PatNum=patient.PatNum\r\n\t\t\t\tWHERE\t(procedurelog.ProcStatus='2'\r\n\t\t\t\tAND procedurelog.ProcDate >= ";
    q += &format!("{} ", d(from));
    q += &format!("AND procedurelog.ProcDate <= {} )", d(to));
    q += "OR broken.NumberBroken>0 ";
    q += "GROUP BY patient.PatNum\r\n\t\t\t\tORDER By procedurelog.ProcDate;";
    q
}

/// FormRpPHRawPop's OK: its two checks, then the query (`chosen` are rows of the adjustment type list).
pub fn population_raw_run_sql(from: NaiveDate, to: NaiveDate, types: &[Def], chosen: &[usize]) -> std::result::Result<String, String> {
    if to < from {
        return Err("End date cannot be before start date.".into());
    }
    if chosen.is_empty() {
        return Err("At least one adjustment type must be selected.".into());
    }
    let mut rows = chosen.to_vec();
    rows.sort_unstable();
    rows.dedup();
    Ok(population_raw_sql(from, to, &rows.iter().map(|i| types[*i].def_num).collect::<Vec<_>>()))
}

/// The query window's title for Raw Population Data ("RawPopulationData" and today as MMddyyyy).
pub fn population_raw_title(today: NaiveDate) -> String {
    format!("RawPopulationData{}", today.format("%m%d%Y"))
}

/// Which of these reports a Standard Reports name is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RawReport {
    Patients,
    PatientNotes,
    Referrals,
    /// Public Health > Raw Screening Data (FormRpPHRawScreen).
    Screening,
    /// Public Health > Raw Population Data (FormRpPHRawPop).
    Population,
    /// Public Health > FQHC Dental Sealant Measure (FormRpDentalSealantMeasure; no UserQuery check).
    SealantMeasure,
}

impl RawReport {
    pub fn from_name(name: &str) -> Option<RawReport> {
        match name {
            "ODPatientsRaw" => Some(RawReport::Patients),
            "ODPatientNotes" => Some(RawReport::PatientNotes),
            "ODReferralsRaw" => Some(RawReport::Referrals),
            "ODRawScreeningData" => Some(RawReport::Screening),
            "ODRawPopulationData" => Some(RawReport::Population),
            "ODDentalSealantMeasure" => Some(RawReport::SealantMeasure),
            _ => None,
        }
    }
    /// The "report run" entry written when the builder window closes.
    pub fn log_text(self) -> &'static str {
        match self {
            RawReport::Patients => "Patients - Raw report run.",
            RawReport::PatientNotes => "Patient Notes report run.",
            RawReport::Referrals => "Referrals - Raw report run.",
            RawReport::Screening => "PH Raw Screening",
            RawReport::Population => "PH Raw population",
            RawReport::SealantMeasure => "FQHC Dental Sealant Measure report run.",
        }
    }
}

impl Session {
    /// The menu's check (UserQuery needed; 24.3 shows its not-authorized message and opens nothing).
    pub fn report_raw_open(&mut self) -> Result<()> {
        self.require(EnumPermType::UserQuery)
    }

    /// FormRpPHRawPop_Load: the adjustment types (Defs.GetDefsForCategory(AdjTypes, true): not hidden, in order).
    pub fn population_raw_types(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::AdjTypes.0,))?)
    }

    /// FormRpPatients' lists, in the caches' orders.
    pub fn patients_raw_new(&mut self) -> Result<PatientsRaw> {
        let lists = PatLists {
            fee_scheds: self.db.select::<FeeSched>("ORDER BY ItemOrder", ())?,
            providers: self.db.select::<Provider>("ORDER BY ItemOrder", ())?,
            billing_types: self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?,
            recall_status: self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::RecallUnschedStatus.0,))?,
        };
        let mut p = PatientsRaw { lists, ..Default::default() };
        p.sql_from = "FROM patient ".into();
        p.sql = String::new();
        Ok(p)
    }

    pub fn referrals_raw_new(&mut self) -> Result<ReferralsRaw> {
        let specialties = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ProviderSpecialties.0,))?;
        Ok(ReferralsRaw { specialties, ..Default::default() })
    }

    /// The report-run entry, when the builder closes.
    pub fn report_raw_closed(&mut self, r: RawReport) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Reports, 0, r.log_text(), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
    }

    #[test]
    fn patients_sql_and_messages() {
        let mut p = PatientsRaw::default();
        p.set_selected(vec![1, 0], vec![], vec![]);
        assert_eq!(p.sql, "SELECT patient.PatNum,patient.LName FROM patient ");
        assert_eq!(p.add_filter("Age", 2, &FilterValue::Text(String::new()), today()), Err("Please enter age.".into()));
        assert_eq!(p.add_filter("Age", 2, &FilterValue::Text("130".into()), today()), Err("Please fix data entry errors first.".into()));
        assert_eq!(p.add_filter("Birthdate", 0, &FilterValue::Text(String::new()), today()), Err("Please fix data entry errors first.".into()));
        p.add_filter("LName", 0, &FilterValue::Text("Sm".into()), today()).unwrap();
        p.add_filter("Gender", 1, &FilterValue::Items(vec![1, 0]), today()).unwrap();
        assert_eq!(p.prereq, vec!["patient.LName LIKE '%Sm%'", "(patient.Gender = '0'", "OR patient.Gender = '1')"]);
        assert_eq!(p.sql, "SELECT patient.PatNum,patient.LName FROM patient WHERE patient.LName LIKE '%Sm%' AND (patient.Gender = '0' OR patient.Gender = '1')");
        // Deleting the row with the opening bracket passes the bracket to the next row.
        p.delete_filters(&[1]);
        assert_eq!(p.prereq, vec!["patient.LName LIKE '%Sm%'", "(patient.Gender = '1')"]);
        // Birthday: the month with LIKE, MM-dd otherwise; M/d reads as this year.
        p.add_filter("Birthday", 0, &FilterValue::Text("5/17".into()), today()).unwrap();
        assert_eq!(p.prereq.last().unwrap(), "MONTH(Birthdate) = '5'");
        // Last Visit Date goes to HAVING and joins procedurelog.
        p.add_filter("Last Visit Date", 2, &FilterValue::Text("01/01/2026".into()), today()).unwrap();
        assert!(p.sql.contains("FROM patient,procedurelog WHERE procedurelog.patnum=patient.patnum AND procedurelog.procstatus!=6 "), "{}", p.sql);
        assert!(p.sql.ends_with(" GROUP BY procedurelog.patnum HAVING MAX(procdate) > '2026-01-01'"), "{}", p.sql);
    }

    #[test]
    fn referrals_sql() {
        let mut r = ReferralsRaw::default();
        r.set_selected(vec![6, 4]);
        assert_eq!(r.sql, "SELECT FName, LName FROM referral ");
        r.add_filter("City", 1, &FilterValue::Text("X".into()));
        r.add_filter("IsHidden", 0, &FilterValue::Items(vec![0]));
        assert_eq!(r.sql, "SELECT FName, LName FROM referral WHERE City = 'X' AND IsHidden LIKE '%0%'");
        r.delete_filters(&[0, 1]);
        assert_eq!(r.sql, "SELECT FName, LName FROM referral ");
    }

    #[test]
    fn notes_sql() {
        assert!(patient_notes_sql("a\tb\n").contains("WHERE AddrNote LIKE '%ab%' or FamFinUrgNote LIKE '%ab%' "));
    }
}
