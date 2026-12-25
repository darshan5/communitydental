//! The patient information panels of the Chart and Account modules (ContrChart.FillPtInfo and
//! ContrAccount.FillPatInfo in 24.3), each driven by its display field category.
use crate::format::*;
use crate::grid::{colors, Cell, Grid, GridRow};
use crate::schedule::rgb;
use crate::{Result, Session};
use cd_model::*;
use chrono::{Datelike, Local, NaiveDate};
use std::collections::HashMap;

/// Indexes into the MiscColors definitions (DefCatMiscColors).
const CHART_MEDICAL: usize = 3;
const FAMILY_REFERRAL: usize = 8;
const FAMILY_PAT_RESTRICT: usize = 10;

/// What a row opens on double-click (the row's Tag in 24.3).
pub mod tag {
    /// Tag null: the patient edit window.
    pub const NONE: &str = "";
    pub const DOB: &str = "DOB";
    pub const MEDICAL: &str = "tabMedical";
    pub const PROBLEMS: &str = "tabProblems";
    pub const MEDICATIONS: &str = "tabMedications";
    pub const ALLERGIES: &str = "tabAllergies";
    pub const TOBACCO: &str = "tabTobaccoUse";
    /// A registration key; the row's key is its number.
    pub const REG_KEY: &str = "RegistrationKey";
    pub const EHR_PROV_KEYS: &str = "EhrProvKeys";
    pub const REFERRAL: &str = "Referral";
    pub const REFERENCES: &str = "References";
    pub const PORTAL: &str = "Patient Portal";
    pub const PAYOR_TYPES: &str = "Payor Types";
    pub const BROKEN: &str = "Broken Appts";
    /// A customer reference entry; the row's key is its number.
    pub const CUST_REF: &str = "CustRefEntry";
    /// A patient field with a definition; the row's key is the definition's number.
    pub const PAT_FIELD_DEF: &str = "PatFieldDef";
    /// A patient field whose definition no longer exists; the row's key is the field's number.
    pub const PAT_FIELD: &str = "PatField";
}

/// The medical-type rows, which open the medical window in 24.3.
pub fn is_medical(tag: &str) -> bool {
    matches!(tag, tag::MEDICAL | tag::PROBLEMS | tag::MEDICATIONS | tag::ALLERGIES | tag::TOBACCO)
}

struct Ctx {
    prefs: HashMap<String, String>,
    today: NaiveDate,
    /// Defs.GetDefsForCategory(MiscColors): all, and without the hidden ones.
    misc: Vec<Option<u32>>,
    misc_short: Vec<Option<u32>>,
}
impl Ctx {
    fn pref_bool(&self, name: &str) -> bool {
        self.prefs.get(name).is_some_and(|v| v == "1")
    }
    fn pref_long(&self, name: &str) -> i64 {
        self.prefs.get(name).and_then(|v| v.trim().parse().ok()).unwrap_or(0)
    }
    fn medical(&self) -> Option<u32> {
        self.misc.get(CHART_MEDICAL).copied().flatten()
    }
}

fn label(d: &DisplayField) -> String {
    if d.description.is_empty() { d.internal_name.clone() } else { d.description.clone() }
}

fn row(cells: Vec<Cell>) -> GridRow {
    GridRow { cells, ..Default::default() }
}

fn bold(text: impl Into<String>) -> Cell {
    Cell { text: text.into(), bold: true, ..Default::default() }
}

fn red_bold(text: impl Into<String>) -> Cell {
    Cell { text: text.into(), bold: true, color: Some(colors::RED), ..Default::default() }
}

const CRIMSON: u32 = 0xDC143C;
const POWDER_BLUE: u32 = 0xB0E0E6;

/// UserWeb.PasswordHash is not blank (Authentication.DecodePass's hash part).
fn has_password_hash(stored: &str) -> bool {
    if stored.is_empty() {
        return false;
    }
    let parts: Vec<&str> = stored.split('$').collect();
    let known = |s: &str| matches!(s, "None" | "MD5" | "MD5_ECW" | "SHA3_512") || s.trim().parse::<i64>().is_ok();
    if parts.len() == 3 && known(parts[0]) {
        return !parts[2].is_empty();
    }
    true
}

impl Session {
    fn pt_info_ctx(&mut self) -> Result<Ctx> {
        let defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::MiscColors.0,))?;
        Ok(Ctx {
            prefs: self.db.select::<Pref>("", ())?.into_iter().map(|p| (p.pref_name, p.value_string)).collect(),
            today: Local::now().date_naive(),
            misc: defs.iter().map(|d| rgb(d.item_color)).collect(),
            misc_short: defs.iter().filter(|d| !d.is_hidden).map(|d| rgb(d.item_color)).collect(),
        })
    }

    /// Defs.GetName(BillingTypes): the name, hidden or not; blank when missing.
    fn billing_type_name(&mut self, def_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Def>(def_num)?.filter(|d| d.category == DefCat::BillingTypes).map(|d| d.item_name).unwrap_or_default())
    }

    /// PatFieldL.AddPatFieldsToGrid for a module's location.
    fn pt_info_pat_fields(&mut self, ctx: &Ctx, pat_num: i64, location: FieldLocations, grid: &mut Grid) -> Result<()> {
        let defs = self.db.select::<PatFieldDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let fields = self.db.select::<PatField>("WHERE PatNum = ?", (pat_num,))?;
        let links = self.db.select::<FieldDefLink>("WHERE FieldDefType = ? AND FieldLocation = ?", (FieldDefTypes::Patient.0, location.0))?;
        for def in &defs {
            if links.iter().any(|l| l.field_def_num == def.pat_field_def_num) || def.field_type == PatFieldType::InCaseOfEmergency {
                continue;
            }
            let field = fields.iter().find(|f| f.field_name == def.field_name);
            let text = match field {
                None => String::new(),
                Some(_) if def.field_type == PatFieldType::Checkbox => "X".into(),
                Some(f) if def.field_type == PatFieldType::Currency => currency(f.field_value.trim().parse().unwrap_or(0.0)),
                Some(f) => f.field_value.clone(),
            };
            let r = grid.add(vec![def.field_name.clone().into(), text.into()]);
            r.tag = tag::PAT_FIELD_DEF.into();
            r.key = def.pat_field_def_num;
        }
        if !ctx.pref_bool("DisplayRenamedPatFields") {
            return Ok(());
        }
        for f in fields.iter().filter(|f| !defs.iter().any(|d| d.field_name == f.field_name)) {
            let r = grid.add(vec![f.field_name.clone().into(), f.field_value.clone().into()]);
            r.text_color = Some(colors::DARK_SLATE_GRAY);
            r.tag = tag::PAT_FIELD.into();
            r.key = f.pat_field_num;
        }
        Ok(())
    }

    /// The carrier of the patient's primary or secondary dental plan (ContrChart's Pri Ins and Sec Ins rows).
    fn pt_info_ins(&mut self, pat_num: i64, which: usize) -> Result<String> {
        let pat_plans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,))?;
        let mut dental = 0;
        let mut ordinal = 0;
        for pp in &pat_plans {
            let plan_num = self.db.select_one::<InsSub>(pp.ins_sub_num)?.map_or(0, |s| s.plan_num);
            let medical = self.db.select_one::<InsPlan>(plan_num)?.is_some_and(|p| p.is_medical);
            if medical {
                continue;
            }
            dental += 1;
            if dental == which {
                ordinal = pp.ordinal;
                break;
            }
        }
        if ordinal == 0 {
            return Ok(String::new());
        }
        let sub_num = pat_plans.iter().find(|p| p.ordinal == ordinal).map_or(0, |p| p.ins_sub_num);
        let plan_num = self.db.select_one::<InsSub>(sub_num)?.map_or(0, |s| s.plan_num);
        let mut name = match self.db.select_one::<InsPlan>(plan_num)? {
            None => String::new(),
            Some(p) => self.db.select_one::<Carrier>(p.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default(),
        };
        // 24.3 looks at the first (or second) plan in the list for "pending", whatever the ordinal.
        if pat_plans.get(which - 1).is_some_and(|p| p.is_pending) {
            name += " (pending)";
        }
        Ok(name)
    }

    /// The Chart module's patient information grid (ContrChart.FillPtInfo). `prog_rows` are the progress notes the
    /// chart shows (for the Broken Appts count when D9986 is a code).
    pub fn chart_pt_info(&mut self, pat_num: i64, prog_rows: &[crate::prog_notes::ProgRow]) -> Result<Grid> {
        let ctx = self.pt_info_ctx()?;
        let mut grid = Grid::new("Patient Information", &[("", 100.0), ("", 50.0)]);
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(grid) };
        let note = self.db.select_one::<PatientNote>(pat_num)?.unwrap_or_default();
        let fctx = self.display_fields_ctx()?;
        let fields = self.display_fields_for(DisplayFieldCategory::ChartPatientInformation, &fctx)?;
        for d in &fields {
            let mut r = row(vec![label(d).into()]);
            let value = |r: &mut GridRow, text: String| r.cells.push(text.into());
            match d.internal_name.as_str() {
                "ABC0" => value(&mut r, pat.credit_type.clone()),
                "Admit Date" => {
                    if ctx.pref_bool("EasyHideHospitals") {
                        continue;
                    }
                    value(&mut r, short_date(pat.admit_date));
                }
                "Age" => value(&mut r, age_string(pat.birthdate, pat.date_time_deceased.date(), ctx.today)),
                "Allergies" => {
                    let allergies: Vec<Allergy> = self.db.select::<Allergy>("WHERE PatNum = ?", (pat_num,))?.into_iter().filter(|a| a.status_is_active).collect();
                    r = GridRow { cells: vec![bold(label(d))], back_color: ctx.medical(), tag: tag::ALLERGIES.into(), ..Default::default() };
                    if allergies.is_empty() {
                        value(&mut r, "none".into());
                    } else {
                        value(&mut r, String::new());
                        grid.rows.push(r.clone());
                    }
                    for (i, a) in allergies.iter().enumerate() {
                        let desc = self.db.select_one::<AllergyDef>(a.allergy_def_num)?.map_or("MISSING ALLERGY".to_string(), |x| x.description);
                        let each = GridRow { cells: vec![red_bold(desc), a.reaction.clone().into()], back_color: ctx.medical(), tag: tag::ALLERGIES.into(), ..Default::default() };
                        if i == allergies.len() - 1 {
                            r = each;
                            break;
                        }
                        grid.rows.push(each);
                    }
                }
                "AskToArriveEarly" => value(&mut r, if pat.ask_to_arrive_early == 0 { String::new() } else { format!("{} minute(s)", pat.ask_to_arrive_early) }),
                "Billing Type" => {
                    let name = self.billing_type_name(pat.billing_type)?;
                    value(&mut r, name);
                }
                "Birthdate" => {
                    let mask = ctx.pref_bool("PatientDOBMasked") || !self.has_permission(EnumPermType::PatientDOBView)?;
                    value(&mut r, birthdate(pat.birthdate, mask));
                    if mask {
                        r.tag = tag::DOB.into();
                    }
                }
                "Broken Appts" => {
                    r.tag = tag::BROKEN.into();
                    let d9986 = !self.db.select::<ProcedureCode>("WHERE ProcCode = 'D9986' LIMIT 1", ())?.is_empty();
                    let count = if d9986 {
                        prog_rows.iter().filter(|p| p.proc_num != 0 && p.proc_code == "D9986").count()
                    } else {
                        let adj_type = ctx.pref_long("BrokenAppointmentAdjustmentType");
                        self.db.rows("SELECT COUNT(*) FROM adjustment WHERE PatNum = ? AND AdjType = ?", (pat_num, adj_type))?.first().map_or(0, |x| x[0].as_i64() as usize)
                    };
                    value(&mut r, count.to_string());
                }
                "City" => value(&mut r, pat.city.clone()),
                "Date First Visit" => {
                    let text = if pat.date_first_visit.year() < 1880 {
                        "??".to_string()
                    } else if pat.date_first_visit == ctx.today {
                        "NEW PAT".into()
                    } else {
                        short_date(pat.date_first_visit)
                    };
                    value(&mut r, text);
                }
                "Discharge Date" => {
                    if ctx.pref_bool("EasyHideHospitals") {
                        continue;
                    }
                    let ehr = self.db.select_one::<EhrPatient>(pat_num)?.unwrap_or_default();
                    value(&mut r, short_date(ehr.discharge_date.date()));
                }
                "Ehr Provider Keys" => {
                    let keys = if self.db.has_table("ehrprovkey") {
                        let fam: Vec<i64> = self.db.select::<Patient>("WHERE Guarantor = ?", (pat.guarantor,))?.iter().map(|p| p.pat_num).collect();
                        let list = fam.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                        if list.is_empty() {
                            vec![]
                        } else {
                            self.db.select::<EhrProvKey>(&format!("WHERE PatNum IN ({list}) ORDER BY LName, FName"), ())?
                        }
                    } else {
                        vec![]
                    };
                    let desc = keys.iter().map(|k| format!("{}, {}, {}, {}", k.l_name, k.f_name, k.year_value, k.prov_key)).collect::<Vec<_>>().join("\r\n");
                    value(&mut r, desc);
                    r.back_color = Some(POWDER_BLUE);
                    r.tag = tag::EHR_PROV_KEYS.into();
                }
                "Med Urgent" => {
                    r.cells.push(red_bold(pat.med_urg_note.clone()));
                    r.back_color = ctx.medical();
                    r.tag = tag::MEDICAL.into();
                }
                "Medical Summary" => {
                    value(&mut r, note.medical.clone());
                    r.back_color = ctx.medical();
                    r.tag = tag::MEDICAL.into();
                }
                "Medications" => {
                    let today = ctx.today;
                    let meds: Vec<MedicationPat> = self
                        .db
                        .select::<MedicationPat>("WHERE PatNum = ?", (pat_num,))?
                        .into_iter()
                        .filter(|m| m.date_stop.year() < 1880 || m.date_stop >= today)
                        .collect();
                    r = GridRow { cells: vec![bold(label(d))], back_color: ctx.medical(), tag: tag::MEDICATIONS.into(), ..Default::default() };
                    if meds.is_empty() {
                        value(&mut r, "none".into());
                    } else {
                        value(&mut r, String::new());
                        grid.rows.push(r.clone());
                    }
                    for (i, m) in meds.iter().enumerate() {
                        let mut each = GridRow { back_color: ctx.medical(), tag: tag::MEDICATIONS.into(), ..Default::default() };
                        if m.medication_num == 0 {
                            each.cells.push(m.med_descript.clone().into());
                        } else {
                            let med = self.db.select_one::<Medication>(m.medication_num)?;
                            let mut text = med.as_ref().map_or("UNKNOWN".to_string(), |x| x.med_name.clone());
                            if let Some(x) = med.as_ref().filter(|x| x.medication_num != x.generic_num) {
                                if let Some(g) = self.db.select_one::<Medication>(x.generic_num)? {
                                    text += &format!("({})", g.med_name);
                                }
                            }
                            each.cells.push(text.into());
                        }
                        let mut text = m.pat_note.clone();
                        if m.medication_num != 0 {
                            // Medications.GetGeneric: the generic's notes.
                            let generic_notes = match self.db.select_one::<Medication>(m.medication_num)? {
                                Some(x) => self.db.select_one::<Medication>(x.generic_num)?.map(|g| g.notes).unwrap_or_default(),
                                None => String::new(),
                            };
                            if !generic_notes.is_empty() {
                                text += &format!("({generic_notes})");
                            }
                        }
                        each.cells.push(text.into());
                        if i == meds.len() - 1 {
                            r = each;
                            break;
                        }
                        grid.rows.push(each);
                    }
                }
                "PatFields" => {
                    self.pt_info_pat_fields(&ctx, pat_num, FieldLocations::Chart, &mut grid)?;
                    continue;
                }
                "Pat Restrictions" => {
                    let restrictions = self.db.select::<PatRestriction>("WHERE PatNum = ?", (pat_num,))?;
                    if restrictions.is_empty() {
                        value(&mut r, "None".into());
                    }
                    for (i, x) in restrictions.iter().enumerate() {
                        let text = if x.pat_restrict_type == PatRestrict::ApptSchedule { "Appointment Scheduling" } else { "" };
                        let mut each = row(vec![label(d).into(), text.into()]);
                        each.back_color = ctx.misc_short.get(FAMILY_PAT_RESTRICT).copied().flatten();
                        if i == restrictions.len() - 1 {
                            r = each;
                            break;
                        }
                        grid.rows.push(each);
                    }
                }
                "Patient Portal" => {
                    r.tag = tag::PORTAL.into();
                    let web = self.db.select::<UserWeb>("WHERE FKeyType = ? AND FKey = ? LIMIT 1", (UserWebFKeyType::PatientPortal.0, pat_num))?;
                    let online = web.first().is_some_and(|w| has_password_hash(&w.password));
                    value(&mut r, if online { "Online" } else { "No access" }.into());
                }
                "Payor Types" => {
                    r.tag = tag::PAYOR_TYPES.into();
                    let types = self.db.select::<PayorType>("WHERE PatNum = ? ORDER BY DateStart", (pat_num,))?;
                    let text = match types.last() {
                        None => String::new(),
                        Some(t) => {
                            let desc = self.db.select::<Sop>("WHERE SopCode = ? LIMIT 1", (t.sop_code.clone(),))?.first().map(|s| s.description.clone()).unwrap_or_default();
                            format!("{} - {desc}", t.sop_code)
                        }
                    };
                    value(&mut r, text);
                }
                "Premedicate" => {
                    if pat.premed {
                        let each = GridRow { cells: vec!["".into(), red_bold(label(d))], back_color: ctx.medical(), tag: tag::MEDICAL.into(), ..Default::default() };
                        grid.rows.push(each);
                    }
                    continue;
                }
                "Preferred Pronoun" => value(&mut r, note.pronoun.name().into()),
                "Pri Ins" => {
                    let name = self.pt_info_ins(pat_num, 1)?;
                    value(&mut r, name);
                }
                "Problems" => {
                    let problems: Vec<Disease> = self.db.select::<Disease>("WHERE PatNum = ?", (pat_num,))?.into_iter().filter(|x| x.prob_status == ProblemStatus::Active).collect();
                    r = GridRow { cells: vec![bold(label(d))], back_color: ctx.medical(), tag: tag::PROBLEMS.into(), ..Default::default() };
                    if problems.is_empty() {
                        value(&mut r, "none".into());
                    } else {
                        value(&mut r, String::new());
                        grid.rows.push(r.clone());
                    }
                    for (i, x) in problems.iter().enumerate() {
                        let mut each = GridRow { back_color: ctx.medical(), tag: tag::PROBLEMS.into(), ..Default::default() };
                        if x.disease_def_num != 0 {
                            let name = self.db.select_one::<DiseaseDef>(x.disease_def_num)?.map(|d| d.disease_name).unwrap_or_default();
                            each.cells = vec![red_bold(name), x.pat_note.clone().into()];
                        } else {
                            each.cells = vec!["".into(), red_bold("INVALID PROBLEM")];
                        }
                        if i == problems.len() - 1 {
                            r = each;
                            break;
                        }
                        grid.rows.push(each);
                    }
                }
                "Prov. (Pri, Sec)" => {
                    let abbr = |s: &mut Session, num: i64| -> Result<String> {
                        if num == 0 {
                            return Ok("None".into());
                        }
                        Ok(s.db.select_one::<Provider>(num)?.map(|p| p.abbr).unwrap_or_default())
                    };
                    let text = format!("{}, {}", abbr(self, pat.pri_prov)?, abbr(self, pat.sec_prov)?);
                    value(&mut r, text);
                }
                "References" => {
                    let entries = if self.db.has_table("custrefentry") {
                        self.db.select::<CustRefEntry>("WHERE PatNumCust = ? OR PatNumRef = ?", (pat_num, pat_num))?
                    } else {
                        vec![]
                    };
                    let color = ctx.misc_short.get(FAMILY_REFERRAL).copied().flatten();
                    r.tag = tag::REFERENCES.into();
                    r.back_color = color;
                    value(&mut r, if entries.is_empty() { "None".into() } else { String::new() });
                    if !entries.is_empty() {
                        grid.rows.push(r.clone());
                    }
                    for (i, e) in entries.iter().enumerate() {
                        let name = self.db.select_one::<Patient>(e.pat_num_ref)?.map(|p| patient_fl(&p)).unwrap_or_default();
                        let each = GridRow { cells: vec![short_date(e.date_entry).into(), name.into()], tag: tag::CUST_REF.into(), key: e.cust_ref_entry_num, back_color: color, ..Default::default() };
                        if i < entries.len() - 1 {
                            grid.rows.push(each);
                        } else {
                            r = each;
                        }
                    }
                }
                "Referred From" => {
                    let attaches = self.db.select::<RefAttach>("WHERE PatNum = ? ORDER BY ItemOrder", (pat_num,))?;
                    let mut seen: Vec<i64> = vec![];
                    let mut text = String::new();
                    for a in &attaches {
                        if seen.contains(&a.referral_num) {
                            continue;
                        }
                        seen.push(a.referral_num);
                        if a.ref_type == ReferralType::RefFrom {
                            text = match self.db.select_one::<Referral>(a.referral_num)? {
                                Some(x) if a.referral_num != 0 => crate::family::referral_lf(&x),
                                _ => String::new(),
                            };
                            break;
                        }
                    }
                    if text.is_empty() {
                        text = "??".into();
                    }
                    value(&mut r, text);
                    r.tag = tag::REFERRAL.into();
                }
                "Registration Keys" => {
                    if self.db.has_table("registrationkey") {
                        let fam: Vec<i64> = self.db.select::<Patient>("WHERE Guarantor = ?", (pat.guarantor,))?.iter().map(|p| p.pat_num).collect();
                        let list = fam.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                        let keys = if list.is_empty() { vec![] } else { self.db.select::<RegistrationKey>(&format!("WHERE PatNum IN ({list})"), ())? };
                        for k in keys {
                            if pat_num != pat.guarantor && k.is_reseller_customer && k.pat_num != pat_num {
                                continue;
                            }
                            let key: Vec<char> = k.reg_key.chars().collect();
                            let part = |a: usize| key.get(a..a + 4).map(|c| c.iter().collect::<String>()).unwrap_or_default();
                            let mut s = format!("{}-{}-{}-{}  |  PatNum: {}", part(0), part(4), part(8), part(12), k.pat_num);
                            s += if k.is_foreign { "\r\nForeign" } else { "\r\nUSA" };
                            s += &format!("\r\nStarted: {}", short_date_raw(k.date_started));
                            if k.date_disabled.year() > 1880 {
                                s += &format!("\r\nDisabled: {}", short_date(k.date_disabled));
                            }
                            if k.date_ended.year() > 1880 {
                                s += &format!("\r\nEnded: {}", short_date(k.date_ended));
                            }
                            if !k.note.is_empty() {
                                s += &format!("\r\n{}", k.note);
                            }
                            let cell = Cell { text: s, color: (k.date_disabled.year() > 1880).then_some(CRIMSON), ..Default::default() };
                            let each = GridRow { cells: vec!["Registration Key".into(), cell], tag: tag::REG_KEY.into(), key: k.registration_key_num, ..Default::default() };
                            grid.rows.push(each);
                        }
                    }
                    continue;
                }
                "Sec Ins" => {
                    let name = self.pt_info_ins(pat_num, 2)?;
                    value(&mut r, name);
                }
                "Service Notes" => {
                    value(&mut r, note.service.clone());
                    r.back_color = ctx.medical();
                    r.tag = tag::MEDICAL.into();
                }
                "Specialty" => {
                    let def_num = self
                        .db
                        .rows("SELECT DefNum FROM deflink WHERE LinkType = ? AND FKey = ?", (DefLinkType::Patient.0, pat_num))?
                        .first()
                        .map_or(0, |x| x[0].as_i64());
                    let name = self.db.select_one::<Def>(def_num)?.filter(|d| d.category == DefCat::ClinicSpecialty).map(|d| d.item_name).unwrap_or_default();
                    value(&mut r, name);
                }
                "Super Head" => {
                    if pat.super_family == 0 {
                        continue;
                    }
                    let text = self.db.select_one::<Patient>(pat.super_family)?.map(|h| format!("{} ({})", patient_lf(&h), h.pat_num)).unwrap_or_default();
                    value(&mut r, text);
                }
                "Tobacco Use" => {
                    if !ctx.pref_bool("ShowFeatureEhr") {
                        continue;
                    }
                    let mut events = self.db.select::<EhrMeasureEvent>("WHERE PatNum = ? AND EventType = ? ORDER BY DateTEvent", (pat_num, EhrMeasureEventType::TobaccoUseAssessed.0))?;
                    // OrderByDescending (stable: ties keep their order), at most three.
                    events.sort_by(|a, b| b.date_t_event.cmp(&a.date_t_event));
                    events.truncate(3);
                    r = GridRow { cells: vec![bold(label(d))], back_color: ctx.medical(), tag: tag::TOBACCO.into(), ..Default::default() };
                    value(&mut r, if events.is_empty() { "none".into() } else { String::new() });
                    if !events.is_empty() {
                        grid.rows.push(r.clone());
                    }
                    for (i, e) in events.iter().enumerate() {
                        let desc = if self.db.has_table("snomed") {
                            self.db.select::<Snomed>("WHERE SnomedCode = ? LIMIT 1", (e.code_value_result.clone(),))?.first().map(|s| s.description.clone()).unwrap_or_default()
                        } else {
                            String::new()
                        };
                        let when = format!("{}{}", short_date_raw(e.date_t_event.date()), if e.more_info.is_empty() { String::new() } else { format!(" - {}", e.more_info) });
                        let each = GridRow { cells: vec![desc.into(), when.into()], back_color: ctx.medical(), tag: tag::TOBACCO.into(), ..Default::default() };
                        if i == events.len() - 1 {
                            r = each;
                            break;
                        }
                        grid.rows.push(each);
                    }
                }
                _ => {}
            }
            grid.rows.push(r);
        }
        Ok(grid)
    }

    /// The Account module's patient information grid (ContrAccount.FillPatInfo). None when the category has no
    /// fields: 24.3 hides the grid then (it has no default fields).
    pub fn account_pt_info(&mut self, pat_num: i64) -> Result<Option<Grid>> {
        let fctx = self.display_fields_ctx()?;
        let fields = self.display_fields_for(DisplayFieldCategory::AccountPatientInformation, &fctx)?;
        if fields.is_empty() {
            return Ok(None);
        }
        let ctx = self.pt_info_ctx()?;
        let mut grid = Grid::new("Patient Information", &[("", 80.0), ("", 150.0)]);
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(Some(grid)) };
        for d in &fields {
            if d.internal_name == "PatFields" {
                self.pt_info_pat_fields(&ctx, pat_num, FieldLocations::Account, &mut grid)?;
                continue;
            }
            let mut r = row(vec![label(d).into()]);
            if d.internal_name == "Billing Type" {
                let name = self.billing_type_name(pat.billing_type)?;
                r.cells.push(name.into());
            }
            grid.rows.push(r);
        }
        Ok(Some(grid))
    }
}
