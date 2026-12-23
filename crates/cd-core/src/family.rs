//! The Family module: patient information, family members, recall and insurance (ControlFamily in 24.3).
use crate::format::*;
use crate::grid::{cells, colors, Cell, Grid, GridRow};
use crate::schedule::rgb;
use crate::{Result, Session};
use cd_model::table::MIN_DATE;
use cd_model::*;
use chrono::{Datelike, Local, NaiveDate};
use std::cmp::Ordering;
use std::collections::HashMap;

pub struct FamilyModule {
    pub patient: Patient,
    /// Family members as listed: guarantor first, then by birthdate. Deleted and merged-away members are left out.
    pub members: Vec<Patient>,
    pub patient_grid: Grid,
    pub family_grid: Grid,
    pub recall_grid: Grid,
    pub ins_grid: Grid,
}

/// Indexes into the MiscColors definitions (DefCatMiscColors).
mod misc {
    pub const FAMILY_COVERAGE: usize = 0;
    pub const FAMILY_REFERRAL: usize = 8;
    pub const FAMILY_ICE: usize = 9;
    pub const FAMILY_PAT_RESTRICT: usize = 10;
}

struct Ctx {
    prefs: HashMap<String, String>,
    today: NaiveDate,
    misc_colors: Vec<Option<u32>>,
}
impl Ctx {
    fn pref(&self, name: &str) -> &str {
        self.prefs.get(name).map_or("", |s| s.as_str())
    }
    fn pref_bool(&self, name: &str) -> bool {
        self.pref(name) == "1"
    }
    fn pref_long(&self, name: &str) -> i64 {
        self.pref(name).trim().parse().unwrap_or(0)
    }
    fn misc(&self, index: usize) -> Option<u32> {
        self.misc_colors.get(index).copied().flatten()
    }
}

/// DisplayFields.GetDefaultList(PatientInformation), and (FamilyRecallGrid). Name and column width.
fn default_fields(category: DisplayFieldCategory, ctx: &Ctx) -> Vec<(String, i32)> {
    let names: Vec<&str> = if category == DisplayFieldCategory::FamilyRecallGrid {
        return vec![("Type".into(), 90), ("Due Date".into(), 80), ("Sched Date".into(), 80), ("Notes".into(), 255)];
    } else {
        let mut v = vec![
            "Last", "First", "Middle", "Preferred", "Preferred Pronoun", "Title", "Salutation", "Status", "Gender", "Position",
            "Birthdate", "Age", "SS#", "Address", "Address2", "City", "State",
        ];
        if ctx.pref_bool("DockPhonePanelShow") {
            v.push("Country");
        }
        v.extend(["Zip", "Hm Phone", "Wk Phone", "Wireless Ph", "E-mail", "Contact Method", "ABC0", "Billing Type", "Primary Provider",
            "Sec. Provider", "Payor Types", "Language", "Referrals", "Addr/Ph Note", "PatFields"]);
        if ctx.pref_bool("DistributorKey") {
            v.push("References");
        }
        v.extend(["Pat Restrictions", "ICE Name", "ICE Phone"]);
        v
    };
    names.into_iter().map(|n| (n.to_string(), 0)).collect()
}

impl Session {
    pub fn family_module(&mut self, pat_num: i64) -> Result<FamilyModule> {
        self.require(EnumPermType::FamilyModule)?;
        let ctx = Ctx {
            prefs: self.db.select::<Pref>("", ())?.into_iter().map(|p| (p.pref_name, p.value_string)).collect(),
            today: Local::now().date_naive(),
            misc_colors: self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::MiscColors.0,))?.iter().map(|d| rgb(d.item_color)).collect(),
        };
        let Some(patient) = self.db.select_one::<Patient>(pat_num)? else {
            return crate::fail("The patient no longer exists.");
        };
        let family = self.db.query::<Patient>(
            "SELECT DISTINCT f.*, CASE WHEN f.Guarantor <> f.PatNum THEN 1 ELSE 0 END AS IsNotGuar FROM patient p \
             INNER JOIN patient f ON f.Guarantor = p.Guarantor WHERE p.PatNum = ? ORDER BY IsNotGuar, f.Birthdate",
            (pat_num,),
        )?;
        let nums: Vec<String> = family.iter().map(|p| p.pat_num.to_string()).collect();
        let in_family = nums.join(",");
        let recalls = self.db.select::<Recall>(&format!("WHERE PatNum IN ({in_family}) ORDER BY RecallNum"), ())?;
        let links = self.db.select::<PatientLink>(
            &format!("WHERE LinkType = ? AND (PatNumFrom IN ({in_family}) OR PatNumTo IN ({in_family}))"),
            (PatientLinkType::Merge.0,),
        )?;
        let members: Vec<Patient> = family
            .iter()
            .filter(|p| p.pat_num == patient.pat_num || !was_merged(p.pat_num, &links))
            .filter(|p| p.pat_status != PatientStatus::Deleted)
            .cloned()
            .collect();
        Ok(FamilyModule {
            patient_grid: self.patient_grid(&ctx, &patient, &family)?,
            family_grid: family_grid(&ctx, &patient, &family, &links, &recalls),
            recall_grid: self.recall_grid(&ctx, &patient, &recalls)?,
            ins_grid: self.ins_grid(&ctx, &patient, &family)?,
            members,
            patient,
        })
    }

    fn display_fields(&mut self, category: DisplayFieldCategory, ctx: &Ctx) -> Result<Vec<(String, String, i32)>> {
        let rows = self.db.select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (category.0,))?;
        if rows.is_empty() {
            return Ok(default_fields(category, ctx).into_iter().map(|(n, w)| (n, String::new(), w)).collect());
        }
        Ok(rows.into_iter().map(|f| (f.internal_name, f.description, f.column_width)).collect())
    }

    fn provider_long(&mut self, ctx: &Ctx, prov_num: i64) -> Result<String> {
        let Some(p) = self.db.select_one::<Provider>(prov_num)? else { return Ok(String::new()) };
        let mut s = if ctx.pref_bool("EasyHideDentalSchools") {
            format!("{}- {}, {}", p.abbr, p.l_name, p.f_name)
        } else {
            format!("{}- {}, {}", p.prov_num, p.l_name, p.f_name)
        };
        if p.is_hidden {
            s += " (hidden)";
        }
        Ok(s)
    }

    /// Patients.GetProvNum: the patient's provider, else the practice default, else the first provider.
    fn patient_prov(&mut self, ctx: &Ctx, p: &Patient) -> Result<i64> {
        if p.pri_prov != 0 {
            return Ok(p.pri_prov);
        }
        if ctx.pref_long("PracticeDefaultProv") != 0 {
            return Ok(ctx.pref_long("PracticeDefaultProv"));
        }
        Ok(self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |p| p.prov_num))
    }

    fn patient_grid(&mut self, ctx: &Ctx, pat: &Patient, family: &[Patient]) -> Result<Grid> {
        let mut grid = Grid::new("Patient Information", &[("", 100.0), ("", 150.0)]);
        let fields = self.display_fields(DisplayFieldCategory::PatientInformation, ctx)?;
        let note = self.db.select_one::<PatientNote>(pat.pat_num)?.unwrap_or_default();
        let phone_link = !self.db.select::<Program>("WHERE ProgName = 'DentalTekSmartOfficePhone' AND Enabled = 1", ())?.is_empty();
        let fam_first = |num: i64| family.iter().find(|p| p.pat_num == num).map(|p| name_first(&p.f_name, &p.preferred));
        for (internal, description, _) in fields {
            if internal == "PatFields" {
                self.add_pat_fields(ctx, pat, &mut grid)?;
                continue;
            }
            let label = if !description.is_empty() {
                description.clone()
            } else {
                match internal.as_str() {
                    "SS#" => "SS#".into(),
                    "State" => "State".into(),
                    "Zip" => "Zip".into(),
                    other => other.into(),
                }
            };
            let mut row = GridRow { cells: vec![label.clone().into()], ..Default::default() };
            let value = |row: &mut GridRow, text: String| row.cells.push(text.into());
            let date_or_blank = |d: NaiveDate| if d.year() < 1880 { String::new() } else { short_date(d) };
            match internal.as_str() {
                "ABC0" => value(&mut row, pat.credit_type.clone()),
                "Addr/Ph Note" => {
                    value(&mut row, pat.addr_note.clone());
                    if !pat.addr_note.is_empty() {
                        row.text_color = Some(colors::RED);
                        row.bold = true;
                    }
                }
                "Address" => {
                    value(&mut row, pat.address.clone());
                    row.bold = true;
                }
                "Address2" => value(&mut row, pat.address2.clone()),
                "AdmitDate" => value(&mut row, date_or_blank(pat.admit_date)),
                "Age" => value(&mut row, age_string(pat.birthdate, pat.date_time_deceased.date(), ctx.today)),
                "Arrive Early" => value(&mut row, if pat.ask_to_arrive_early == 0 { String::new() } else { pat.ask_to_arrive_early.to_string() }),
                "Billing Type" => {
                    let def = self.db.select_one::<Def>(pat.billing_type)?.filter(|d| d.category == DefCat::BillingTypes);
                    let mut name = def.as_ref().map_or(String::new(), |d| d.item_name.clone());
                    if def.is_some_and(|d| d.is_hidden) {
                        name += " (hidden)";
                    }
                    value(&mut row, name);
                }
                "Birthdate" => {
                    let mask = ctx.pref_bool("PatientDOBMasked") || !self.has_permission(EnumPermType::PatientDOBView)?;
                    value(&mut row, birthdate(pat.birthdate, mask));
                    if mask {
                        row.tag = "DOB".into();
                    }
                }
                "Chart Num" => value(&mut row, pat.chart_number.clone()),
                "City" => value(&mut row, pat.city.clone()),
                "Clinic" => {
                    let abbr = self.db.select_one::<Clinic>(pat.clinic_num)?.map(|c| c.abbr).unwrap_or_default();
                    value(&mut row, abbr);
                }
                "Contact Method" => {
                    value(&mut row, pat.prefer_contact_method.name().into());
                    row.bold = matches!(pat.prefer_contact_method, ContactMethod::DoNotCall | ContactMethod::SeeNotes);
                }
                "Country" => value(&mut row, pat.country.clone()),
                "DischargeDate" => {
                    let ehr = self.db.select_one::<EhrPatient>(pat.pat_num)?.unwrap_or_default();
                    value(&mut row, date_or_blank(ehr.discharge_date.date()));
                }
                "E-mail" => {
                    value(&mut row, pat.email.clone());
                    row.bold = pat.prefer_contact_method == ContactMethod::Email;
                }
                "First" => value(&mut row, pat.f_name.clone()),
                "Gender" => value(&mut row, pat.gender.name().into()),
                "Guardians" => {
                    let guardians = self.db.select::<Guardian>("WHERE PatNumChild = ? ORDER BY GuardianNum", (pat.pat_num,))?;
                    let mut s = String::new();
                    for (g, guardian) in guardians.iter().enumerate() {
                        if !guardian.is_guardian {
                            continue;
                        }
                        if g > 0 {
                            s.push(',');
                        }
                        let name = match fam_first(guardian.pat_num_guardian) {
                            Some(n) => n,
                            None => self.db.select_one::<Patient>(guardian.pat_num_guardian)?.map(|p| name_first(&p.f_name, &p.preferred)).unwrap_or_default(),
                        };
                        s += &name;
                        s += guardian_abbr(guardian.relationship);
                    }
                    value(&mut row, s);
                }
                "Hm Phone" | "Wk Phone" | "Wireless Ph" => {
                    let (number, bold) = match internal.as_str() {
                        "Hm Phone" => (&pat.hm_phone, matches!(pat.prefer_contact_method, ContactMethod::HmPhone | ContactMethod::None)),
                        "Wk Phone" => (&pat.wk_phone, pat.prefer_contact_method == ContactMethod::WkPhone),
                        _ => (&pat.wireless_phone, pat.prefer_contact_method == ContactMethod::WirelessPh),
                    };
                    row.cells.push(Cell { text: number.clone(), color: phone_link.then_some(colors::BLUE), underline: phone_link, ..Default::default() });
                    row.bold = bold;
                }
                "ICE Name" => {
                    value(&mut row, note.ice_name.clone());
                    row.back_color = ctx.misc(misc::FAMILY_ICE);
                }
                "ICE Phone" => {
                    value(&mut row, note.ice_phone.clone());
                    row.back_color = ctx.misc(misc::FAMILY_ICE);
                }
                "Language" => value(&mut row, if pat.language.is_empty() { String::new() } else { language(&pat.language) }),
                "Last" => value(&mut row, pat.l_name.clone()),
                "Middle" => value(&mut row, pat.middle_i.clone()),
                "Pat Restrictions" => {
                    let restrictions = self.db.select::<PatRestriction>("WHERE PatNum = ?", (pat.pat_num,))?;
                    if restrictions.is_empty() {
                        value(&mut row, "None".into());
                    }
                    for (i, r) in restrictions.iter().enumerate() {
                        let mut each = GridRow { cells: vec![label.clone().into()], ..Default::default() };
                        each.cells.push(if r.pat_restrict_type == PatRestrict::ApptSchedule { "Appointment Scheduling" } else { "" }.into());
                        each.back_color = ctx.misc(misc::FAMILY_PAT_RESTRICT);
                        if i == restrictions.len() - 1 {
                            row = each;
                            break;
                        }
                        grid.rows.push(each);
                    }
                }
                "Payor Types" => {
                    row.tag = "Payor Types".into();
                    let current = self.db.select::<PayorType>("WHERE PatNum = ? ORDER BY DateStart DESC LIMIT 1", (pat.pat_num,))?;
                    let text = match current.first() {
                        None => String::new(),
                        Some(t) => {
                            let desc = self.db.select::<Sop>("WHERE SopCode = ? LIMIT 1", (t.sop_code.clone(),))?.first().map(|s| s.description.clone()).unwrap_or_default();
                            format!("{} - {desc}", t.sop_code)
                        }
                    };
                    value(&mut row, text);
                }
                "Position" => value(&mut row, pat.position.name().into()),
                "Preferred" => value(&mut row, pat.preferred.clone()),
                "Preferred Pronoun" => value(&mut row, note.pronoun.name().into()),
                "Primary Provider" => {
                    let text = if pat.pri_prov != 0 {
                        let num = self.patient_prov(ctx, pat)?;
                        self.provider_long(ctx, num)?
                    } else {
                        "None".into()
                    };
                    value(&mut row, text);
                }
                "References" => {
                    let entries = self.db.select::<CustRefEntry>("WHERE PatNumCust = ? OR PatNumRef = ? ORDER BY DateEntry", (pat.pat_num, pat.pat_num))?;
                    row.tag = "References".into();
                    row.back_color = ctx.misc(misc::FAMILY_REFERRAL);
                    value(&mut row, if entries.is_empty() { "None".into() } else { String::new() });
                    if !entries.is_empty() {
                        grid.rows.push(row.clone());
                    }
                    for (i, e) in entries.iter().enumerate() {
                        let other = if e.pat_num_ref == pat.pat_num { e.pat_num_cust } else { e.pat_num_ref };
                        let name = self.db.select_one::<Patient>(other)?.map(|p| patient_fl(&p)).unwrap_or_default();
                        let mut each = GridRow { back_color: ctx.misc(misc::FAMILY_REFERRAL), tag: "References".into(), ..Default::default() };
                        if e.pat_num_ref == pat.pat_num {
                            each.cells = cells([short_date(e.date_entry), format!("For: {name}")]);
                        } else {
                            each.cells = cells([String::new(), name]);
                        }
                        if i < entries.len() - 1 {
                            grid.rows.push(each);
                        } else {
                            row = each;
                        }
                    }
                }
                "Referrals" => {
                    let attaches = self.db.select::<RefAttach>("WHERE PatNum = ? ORDER BY ItemOrder", (pat.pat_num,))?;
                    let mut shown: Vec<RefAttach> = vec![];
                    for kind in [ReferralType::RefCustom, ReferralType::RefFrom, ReferralType::RefTo] {
                        for a in attaches.iter().filter(|a| a.ref_type == kind) {
                            if !shown.iter().any(|s| s.ref_type == kind && s.referral_num == a.referral_num) {
                                shown.push(a.clone());
                            }
                        }
                    }
                    if shown.is_empty() {
                        value(&mut row, "None".into());
                        row.tag = "Referral".into();
                        row.back_color = ctx.misc(misc::FAMILY_REFERRAL);
                    }
                    for (i, a) in shown.iter().enumerate() {
                        let kind = match a.ref_type {
                            ReferralType::RefFrom => "Referred From".to_string(),
                            ReferralType::RefTo => "Referred To".into(),
                            _ if !description.trim().is_empty() => description.clone(),
                            _ => "Referral".into(),
                        };
                        let mut each = GridRow { cells: vec![kind.into()], tag: "Referral".into(), key: a.ref_attach_num, back_color: ctx.misc(misc::FAMILY_REFERRAL), ..Default::default() };
                        match self.db.select_one::<Referral>(a.referral_num)? {
                            None => each.cells.push("".into()),
                            Some(r) => {
                                let mut info = referral_lf(&r);
                                let phone = referral_phone(&r);
                                if !phone.trim().is_empty() {
                                    info += &format!("\r\n{phone}");
                                }
                                if !r.display_note.trim().is_empty() {
                                    info += &format!("\r\nRef Note: {}", r.display_note);
                                }
                                if r.l_name == "Other" && r.f_name.is_empty() {
                                    info += &format!(": {}", a.note);
                                } else if !a.note.trim().is_empty() {
                                    info += &format!("\r\nNote: {}", a.note);
                                }
                                each.cells.push(info.into());
                            }
                        }
                        if i < shown.len() - 1 {
                            grid.rows.push(each);
                        } else {
                            row = each;
                        }
                    }
                }
                "ResponsParty" => {
                    let text = if pat.respons_party == 0 {
                        String::new()
                    } else {
                        self.db.select_one::<Patient>(pat.respons_party)?.map(|p| patient_lf(&p)).unwrap_or_default()
                    };
                    value(&mut row, text);
                    row.back_color = ctx.misc(misc::FAMILY_REFERRAL);
                }
                "Salutation" => value(&mut row, pat.salutation.clone()),
                "Sec. Provider" => {
                    let text = if pat.sec_prov != 0 { self.provider_long(ctx, pat.sec_prov)? } else { "None".into() };
                    value(&mut row, text);
                }
                "SS#" => {
                    let mask = ctx.pref_bool("PatientSSNMasked");
                    value(&mut row, ssn(&pat.ssn, mask));
                    if mask {
                        row.tag = "SS#".into();
                    }
                }
                "State" => value(&mut row, pat.state.clone()),
                "Status" => {
                    value(&mut row, pat.pat_status.name().into());
                    if pat.pat_status == PatientStatus::Deceased {
                        row.text_color = Some(colors::RED);
                    }
                }
                "Super Head" => {
                    let text = if pat.super_family == 0 {
                        String::new()
                    } else {
                        self.db.select_one::<Patient>(pat.super_family)?.map(|h| format!("{} ({})", patient_lf(&h), h.pat_num)).unwrap_or_default()
                    };
                    value(&mut row, text);
                }
                // The original shows a tax address only for its own company; elsewhere the row has its label alone.
                "Tax Address" => {}
                "Title" => value(&mut row, pat.title.clone()),
                "Ward" => value(&mut row, pat.ward.clone()),
                "Zip" => value(&mut row, pat.zip.clone()),
                _ => {}
            }
            grid.rows.push(row);
        }
        Ok(grid)
    }

    /// PatFieldL.AddPatFieldsToGrid.
    fn add_pat_fields(&mut self, ctx: &Ctx, pat: &Patient, grid: &mut Grid) -> Result<()> {
        let defs = self.db.select::<PatFieldDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let fields = self.db.select::<PatField>("WHERE PatNum = ? ORDER BY PatFieldNum", (pat.pat_num,))?;
        let hidden = self.db.select::<FieldDefLink>("WHERE FieldDefType = ? AND FieldLocation = ?", (FieldDefTypes::Patient.0, FieldLocations::Family.0))?;
        for def in &defs {
            if hidden.iter().any(|h| h.field_def_num == def.pat_field_def_num) || def.field_type == PatFieldType::InCaseOfEmergency {
                continue;
            }
            let field = fields.iter().find(|f| f.field_name == def.field_name);
            let text = match field {
                None => String::new(),
                Some(_) if def.field_type == PatFieldType::Checkbox => "X".into(),
                Some(f) if def.field_type == PatFieldType::Currency => currency(f.field_value.trim().parse().unwrap_or(0.0)),
                Some(f) => f.field_value.clone(),
            };
            grid.add(cells([def.field_name.clone(), text])).tag = "PatFieldDef".into();
        }
        if !ctx.pref_bool("DisplayRenamedPatFields") {
            return Ok(());
        }
        let all_defs = self.db.select::<PatFieldDef>("", ())?;
        for f in fields.iter().filter(|f| !all_defs.iter().any(|d| d.field_name == f.field_name)) {
            let row = grid.add(cells([f.field_name.clone(), f.field_value.clone()]));
            row.text_color = Some(colors::DARK_SLATE_GRAY);
            row.tag = "PatField".into();
            row.key = f.pat_field_num;
        }
        Ok(())
    }

    fn recall_grid(&mut self, ctx: &Ctx, pat: &Patient, recalls: &[Recall]) -> Result<Grid> {
        let fields = self.display_fields(DisplayFieldCategory::FamilyRecallGrid, ctx)?;
        let mut grid = Grid {
            title: "Recall".into(),
            columns: fields
                .iter()
                .map(|(n, d, w)| crate::grid::GridColumn { heading: if d.is_empty() { n.clone() } else { d.clone() }, width: *w as f32 })
                .collect(),
            rows: vec![],
        };
        let types: HashMap<i64, String> = self.db.select::<RecallType>("", ())?.into_iter().map(|t| (t.recall_type_num, t.description)).collect();
        for r in recalls.iter().filter(|r| r.pat_num == pat.pat_num) {
            let mut row = GridRow { key: r.recall_num, tag: "Recall".into(), ..Default::default() };
            for (name, _, _) in &fields {
                let cell: Cell = match name.as_str() {
                    "Type" => types.get(&r.recall_type_num).cloned().unwrap_or_default().into(),
                    "Due Date" if r.date_due.year() < 1880 => "".into(),
                    "Due Date" => {
                        let late = r.date_due < ctx.today;
                        Cell { text: short_date(r.date_due), bold: late, color: late.then_some(colors::FIREBRICK), ..Default::default() }
                    }
                    "Sched Date" => if r.date_scheduled.year() < 1880 { "".into() } else { short_date(r.date_scheduled).into() },
                    "Notes" => self.recall_notes(r)?.into(),
                    "Previous Date" => if r.date_previous.year() > 1880 { short_date(r.date_previous).into() } else { "".into() },
                    "Interval" => interval(r.recall_interval).into(),
                    _ => continue,
                };
                row.cells.push(cell);
            }
            grid.rows.push(row);
        }
        Ok(grid)
    }

    fn recall_notes(&mut self, r: &Recall) -> Result<String> {
        let mut parts: Vec<String> = vec![];
        if !r.time_pattern_override.is_empty() {
            parts.push(format!("Time Pattern Override: {}", r.time_pattern_override));
        }
        if r.is_disabled {
            let mut s = "Disabled".to_string();
            if r.date_previous.year() > 1800 {
                s += &format!(". Previous: {}", short_date(r.date_previous));
                if r.recall_interval != 0 {
                    s += &format!(". (Due): {}", short_date(add_interval(r.date_previous, r.recall_interval)));
                }
            }
            parts.push(s);
        }
        if r.disable_until_date.year() > 1880 {
            parts.push(format!("Disabled until {}", short_date(r.disable_until_date)));
        }
        if r.disable_until_balance > 0.0 {
            parts.push(format!("Disabled until balance {}", currency(r.disable_until_balance)));
        }
        if r.recall_status != 0 {
            let name = self.db.select_one::<Def>(r.recall_status)?.map(|d| d.item_name).unwrap_or_default();
            parts.push(name);
        }
        if !r.note.is_empty() {
            parts.push(r.note.clone());
        }
        Ok(parts.join(", "))
    }

    fn ins_grid(&mut self, ctx: &Ctx, pat: &Patient, family: &[Patient]) -> Result<Grid> {
        if let Some(sub) = self.db.select::<DiscountPlanSub>("WHERE PatNum = ? LIMIT 1", (pat.pat_num,))?.pop() {
            return self.discount_grid(ctx, &sub);
        }
        let mut grid = Grid { title: "Insurance Plans".into(), ..Default::default() };
        let plans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat.pat_num,))?;
        if plans.is_empty() {
            return Ok(grid);
        }
        let mut subs = vec![];
        let mut ins = vec![];
        for p in &plans {
            let sub = self.db.select_one::<InsSub>(p.ins_sub_num)?.unwrap_or_default();
            ins.push(self.db.select_one::<InsPlan>(sub.plan_num)?.unwrap_or_default());
            subs.push(sub);
        }
        grid.columns.push(crate::grid::GridColumn { heading: String::new(), width: 150.0 });
        let mut dental = 1;
        for plan in &ins {
            let heading = if plan.is_medical {
                "Medical"
            } else {
                dental += 1;
                match dental - 1 {
                    1 => "Primary",
                    2 => "Secondary",
                    _ => "Other",
                }
            };
            grid.columns.push(crate::grid::GridColumn { heading: heading.into(), width: 170.0 });
        }
        let coverage = ctx.misc(misc::FAMILY_COVERAGE);
        let mut names = vec![];
        for s in &subs {
            names.push(match family.iter().find(|p| p.pat_num == s.subscriber) {
                Some(p) => patient_fl(p),
                None => self.db.select_one::<Patient>(s.subscriber)?.map(|p| patient_fl(&p)).unwrap_or_default(),
            });
        }
        let line = |grid: &mut Grid, label: &str, values: Vec<String>| -> usize {
            let mut row = GridRow { cells: vec![label.into()], ..Default::default() };
            row.cells.extend(values.into_iter().map(Cell::from));
            grid.rows.push(row);
            grid.rows.len() - 1
        };
        for (label, values) in [
            ("Subscriber", names),
            ("Subscriber ID", subs.iter().map(|s| s.subscriber_id.clone()).collect()),
            ("Rel'ship to Sub", plans.iter().map(|p| p.relationship.name().to_string()).collect()),
            ("Patient ID", plans.iter().map(|p| p.pat_id.clone()).collect()),
            ("Pending", plans.iter().map(|p| if p.is_pending { "X".to_string() } else { String::new() }).collect()),
        ] {
            let i = line(&mut grid, label, values);
            grid.rows[i].back_color = coverage;
            grid.rows[i].line_below = label == "Pending";
        }
        let mut employers = vec![];
        let mut carriers = vec![];
        let mut fee_scheds = vec![];
        let mut types = vec![];
        for plan in &ins {
            employers.push(self.db.select_one::<Employer>(plan.employer_num)?.map(|e| e.emp_name).unwrap_or_default());
            carriers.push(self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default());
            fee_scheds.push(self.db.select_one::<FeeSched>(plan.fee_sched)?.map(|f| f.description).unwrap_or_default());
            types.push(match plan.plan_type.as_str() {
                "" => "Category Percentage".to_string(),
                "p" => {
                    let copay = self.db.select_one::<FeeSched>(plan.copay_fee_sched)?;
                    if copay.is_some_and(|f| f.fee_sched_type == FeeScheduleType::FixedBenefit) { "PPO Fixed Benefit".into() } else { "PPO Percentage".into() }
                }
                "f" => "Medicaid or Flat Co-pay".into(),
                "c" => "Capitation".into(),
                _ => String::new(),
            });
        }
        line(&mut grid, "Employer", employers);
        line(&mut grid, "Carrier", carriers);
        line(&mut grid, "Group Name", ins.iter().map(|p| p.group_name.clone()).collect());
        line(&mut grid, "Group Number", ins.iter().map(|p| p.group_num.clone()).collect());
        line(&mut grid, "Type", types);
        let i = line(&mut grid, "Fee Schedule", fee_scheds);
        grid.rows[i].line_below = true;
        line(&mut grid, "Benefit Period", ins.iter().map(|p| {
            if p.month_renew == 0 {
                "Calendar Year".to_string()
            } else {
                let month = NaiveDate::from_ymd_opt(2000, p.month_renew as u32, 1).map_or(String::new(), |d| d.format("%B").to_string());
                format!("Service year begins: {month}")
            }
        }).collect());
        self.benefit_rows(&mut grid, &plans, &subs)?;
        let note_row = |grid: &mut Grid, label: &str, values: Vec<String>, below: bool| {
            let mut row = GridRow { cells: vec![label.into()], line_below: below, ..Default::default() };
            row.cells.extend(values.into_iter().map(|t| Cell { text: t, color: Some(colors::RED), bold: true, ..Default::default() }));
            grid.rows.push(row);
        };
        note_row(&mut grid, "Ins Plan Note", ins.iter().map(|p| p.plan_note.clone()).collect(), false);
        note_row(&mut grid, "Subscriber Note", subs.iter().map(|s| s.subsc_note.clone()).collect(), true);
        self.ins_history_rows(ctx, &mut grid, pat, &plans)?;
        Ok(grid)
    }

    fn discount_grid(&mut self, ctx: &Ctx, sub: &DiscountPlanSub) -> Result<Grid> {
        let mut grid = Grid::new("Discount Plan", &[("", 170.0), ("Discount Plan", 170.0)]);
        let plan = self.db.select_one::<DiscountPlan>(sub.discount_plan_num)?.unwrap_or_default();
        let adj = self.db.select_one::<Def>(plan.def_num)?.map(|d| d.item_name).unwrap_or_default();
        let fee = self.db.select_one::<FeeSched>(plan.fee_sched_num)?.map(|f| f.description).unwrap_or_default();
        let date = |d: NaiveDate| if d.year() < 1880 { String::new() } else { short_date(d) };
        grid.add(cells(["Description".to_string(), plan.description.clone()])).back_color = ctx.misc(0);
        grid.add(cells(["Adjustment Type".to_string(), adj]));
        grid.add(cells(["Fee Schedule".to_string(), fee]));
        // As in the original, the Date Effective row is added after the limits.
        let effective = cells(["Date Effective".to_string(), date(sub.date_effective)]);
        grid.add(cells(["Annual Max".to_string(), if plan.annual_max == -1.0 { String::new() } else { trim_float(plan.annual_max) }]));
        for (label, limit) in [
            ("Exam Frequency", plan.exam_freq_limit),
            ("Prophy Frequency", plan.prophy_freq_limit),
            ("Fluoride Frequency", plan.fluoride_freq_limit),
            ("Perio Frequency", plan.perio_freq_limit),
            ("Limited Frequency", plan.limited_exam_freq_limit),
            ("X-Ray Frequency", plan.xray_freq_limit),
            ("PA Frequency", plan.pa_freq_limit),
        ] {
            if limit >= 0 {
                grid.add(cells([label.to_string(), limit.to_string()]));
            }
        }
        grid.add(effective);
        let term = grid.add(cells(["Date Term".to_string(), date(sub.date_term)]));
        if sub.date_term.year() >= 1880 && sub.date_term < ctx.today {
            term.bold = true;
            term.back_color = Some(colors::LIGHT_SALMON);
        }
        for (label, text) in [("Plan Note", &plan.plan_note), ("Subscriber Note", &sub.sub_note)] {
            let short = if text.chars().count() > 1000 { format!("{}...", text.chars().take(1000).collect::<String>()) } else { text.clone() };
            grid.add(vec![label.into(), Cell { text: short, bold: true, color: Some(colors::RED), ..Default::default() }]);
        }
        Ok(grid)
    }

    /// The benefit rows of the insurance grid (Benefits.GetDisplayMatrix and its descriptions).
    fn benefit_rows(&mut self, grid: &mut Grid, plans: &[PatPlan], subs: &[InsSub]) -> Result<()> {
        let plan_nums: Vec<String> = subs.iter().map(|s| s.plan_num.to_string()).collect();
        let pat_plan_nums: Vec<String> = plans.iter().map(|p| p.pat_plan_num.to_string()).collect();
        let mut benefits = self.db.select::<Benefit>(
            &format!("WHERE PlanNum IN ({}) OR PatPlanNum IN ({})", plan_nums.join(","), pat_plan_nums.join(",")),
            (),
        )?;
        let order = BenefitOrder {
            cov_cats: self.db.select::<CovCat>("ORDER BY CovOrder", ())?,
            code_groups: self.db.select::<CodeGroup>("", ())?.into_iter().map(|g| (g.code_group_num, g)).collect(),
            codes: {
                let nums: Vec<String> = benefits.iter().filter(|b| b.code_num != 0).map(|b| b.code_num.to_string()).collect();
                if nums.is_empty() {
                    HashMap::new()
                } else {
                    self.db.select::<ProcedureCode>(&format!("WHERE CodeNum IN ({})", nums.join(",")), ())?.into_iter().map(|c| (c.code_num, c)).collect()
                }
            },
        };
        benefits.sort_by(|a, b| order.compare(a, b));
        let matrix = display_matrix(&benefits, plans, subs, &order);
        let ortho = order.cov_cats.iter().find(|c| c.ebenefit_cat == EbenefitCategory::Orthodontics).map(|c| c.cov_cat_num);
        for line in &matrix {
            let mut row = GridRow::default();
            let mut is_age = false;
            if let Some(b) = line.iter().flatten().next() {
                let mut d = String::new();
                if b.pat_plan_num != 0 {
                    d += "(pat) ";
                }
                if b.coverage_level == BenefitCoverageLevel::Family {
                    d += "Fam ";
                }
                let code = order.codes.get(&b.code_num);
                let year = matches!(b.time_period, BenefitTimePeriod::ServiceYear | BenefitTimePeriod::CalendarYear);
                if b.benefit_type == InsBenefitType::CoInsurance && b.percent != -1 {
                    if b.code_num > 0 {
                        d += &format!("{}-{} % ", code.map_or("", |c| &c.proc_code), code.map_or("", |c| &c.abbr_desc));
                    } else if b.code_group_num > 0 {
                        d += &format!("{} % ", order.group_name(b.code_group_num));
                    } else {
                        d += &format!("{} % ", order.cov_cat(b.cov_cat_num));
                    }
                } else if b.benefit_type == InsBenefitType::Deductible {
                    d += &format!("Deductible {} ", order.cov_cat(b.cov_cat_num));
                } else if b.benefit_type == InsBenefitType::Limitations && b.quantity_qualifier == BenefitQuantity::None && year {
                    d += "Annual Max ";
                } else if b.benefit_type == InsBenefitType::Limitations
                    && ortho.is_some_and(|o| o == b.cov_cat_num)
                    && b.quantity_qualifier == BenefitQuantity::None
                    && b.time_period == BenefitTimePeriod::Lifetime
                {
                    d += "Ortho Max ";
                } else if is_age_limit(b) {
                    d += &format!("{} age limit ", order.group_name(b.code_group_num));
                    is_age = true;
                } else if is_frequency_limitation(b) {
                    d += &format!("{} frequency ", order.group_name(b.code_group_num));
                } else {
                    d += &format!("{} ", b.benefit_type.name());
                }
                row.cells.push(d.into());
            }
            for slot in line {
                let Some(b) = slot else {
                    row.cells.push("".into());
                    continue;
                };
                let mut v = String::new();
                if b.percent != -1 {
                    v += &format!("{}% ", b.percent);
                }
                if b.monetary_amt != -1.0 {
                    v += &format!("{} ", currency0(b.monetary_amt));
                }
                if matches!(b.benefit_type, InsBenefitType::Exclusions | InsBenefitType::Limitations) && !is_age {
                    if b.code_num != 0 {
                        let code = order.codes.get(&b.code_num);
                        v += &format!("{}-{} ", code.map_or("", |c| &c.proc_code), code.map_or("", |c| &c.abbr_desc));
                    } else if b.cov_cat_num != 0 {
                        v += &format!("{} ", order.cov_cat(b.cov_cat_num));
                    } else if b.code_group_num != 0 {
                        v += &format!("{} ", order.group_name(b.code_group_num));
                    }
                }
                match b.quantity_qualifier {
                    BenefitQuantity::NumberOfServices if b.time_period == BenefitTimePeriod::NumberInLast12Months => {
                        v += &format!("{} times in the last 12 months ", b.quantity);
                    }
                    BenefitQuantity::NumberOfServices => v += &format!("{} times per {} ", b.quantity, b.time_period.name()),
                    BenefitQuantity::Months => v += &format!("Every {} month{}", b.quantity, if b.quantity > 1 { "s" } else { "" }),
                    BenefitQuantity::Years => v += &format!("Every {} year{}", b.quantity, if b.quantity > 1 { "s" } else { "" }),
                    q => {
                        if q != BenefitQuantity::None && !is_age {
                            v += &format!("{} ", q.name());
                        }
                        if b.quantity != 0 {
                            v += &format!("{} ", b.quantity);
                        }
                        if is_age {
                            v += "years old";
                        }
                    }
                }
                if b.benefit_type == InsBenefitType::WaitingPeriod && matches!(b.quantity_qualifier, BenefitQuantity::Months | BenefitQuantity::Years) {
                    let unit = if b.quantity_qualifier == BenefitQuantity::Months { "Month" } else { "Year" };
                    v = format!("{} Wait {} {unit}{}", order.cov_cat(b.cov_cat_num), b.quantity, if b.quantity > 1 { "s" } else { "" });
                }
                row.cells.push(v.into());
            }
            grid.rows.push(row);
        }
        Ok(())
    }

    /// The most recent date of each kind of procedure that insurance counts, for each plan.
    fn ins_history_rows(&mut self, ctx: &Ctx, grid: &mut Grid, pat: &Patient, plans: &[PatPlan]) -> Result<()> {
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus IN (?, ?)", (pat.pat_num, ProcStat::EO.0, ProcStat::C.0))?;
        let nums: Vec<String> = procs.iter().map(|p| p.proc_num.to_string()).collect();
        let claim_procs = if nums.is_empty() { vec![] } else { self.db.select::<ClaimProc>(&format!("WHERE ProcNum IN ({})", nums.join(",")), ())? };
        let all_codes = self.db.select::<ProcedureCode>("", ())?;
        let groups = self.db.select::<CodeGroup>("WHERE IsHidden = 0", ())?;
        let code_nums = |text: &str| -> Vec<i64> {
            let wanted = expand_codes(text);
            all_codes.iter().filter(|c| wanted.contains(&c.proc_code)).map(|c| c.code_num).collect()
        };
        let fixed = |kind: EnumCodeGroupFixed| groups.iter().find(|g| g.code_group_fixed == kind).map_or(vec![], |g| code_nums(&g.proc_codes));
        for (pref, label, group, quadrant) in [
            ("InsHistBWCodes", "Bitewing Ins Hist Codes", Some(EnumCodeGroupFixed::BW), ""),
            ("InsHistPanoCodes", "FMX/Pano Ins Hist Codes", Some(EnumCodeGroupFixed::PanoFMX), ""),
            ("InsHistExamCodes", "Exam Ins Hist Codes", Some(EnumCodeGroupFixed::Exam), ""),
            ("InsHistProphyCodes", "Prophy Ins Hist Codes", Some(EnumCodeGroupFixed::Prophy), ""),
            ("InsHistPerioURCodes", "Perio Scaling UR Ins Hist Codes", Some(EnumCodeGroupFixed::SRP), "UR"),
            ("InsHistPerioULCodes", "Perio Scaling UL Ins Hist Codes", Some(EnumCodeGroupFixed::SRP), "UL"),
            ("InsHistPerioLRCodes", "Perio Scaling LR Ins Hist Codes", Some(EnumCodeGroupFixed::SRP), "LR"),
            ("InsHistPerioLLCodes", "Perio Scaling LL Ins Hist Codes", Some(EnumCodeGroupFixed::SRP), "LL"),
            ("InsHistPerioMaintCodes", "Perio Maint Ins Hist Codes", Some(EnumCodeGroupFixed::Perio), ""),
            ("InsHistDebridementCodes", "Debridement Ins Hist Codes", None, ""),
        ] {
            let mut codes = code_nums(ctx.pref(pref));
            if let Some(g) = group {
                codes.extend(fixed(g));
            }
            let mut row = GridRow { cells: vec![label.into()], tag: pref.into(), ..Default::default() };
            for plan in plans {
                let counted: Vec<i64> = claim_procs
                    .iter()
                    .filter(|c| c.ins_sub_num == plan.ins_sub_num && matches!(c.status, ClaimProcStatus::InsHist | ClaimProcStatus::Received))
                    .map(|c| c.proc_num)
                    .collect();
                let mut matching: Vec<&Procedure> = procs
                    .iter()
                    .filter(|p| counted.contains(&p.proc_num) && codes.contains(&p.code_num) && p.surf.contains(quadrant))
                    .collect();
                matching.sort_by_key(|p| p.proc_date);
                row.cells.push(matching.last().map_or("No History".to_string(), |p| short_date(p.proc_date)).into());
            }
            grid.rows.push(row);
        }
        Ok(())
    }
}

fn family_grid(ctx: &Ctx, pat: &Patient, family: &[Patient], links: &[PatientLink], recalls: &[Recall]) -> Grid {
    let mut grid = Grid::new("Family Members", &[("Name", 140.0), ("Position", 65.0), ("Gender", 55.0), ("Status", 65.0), ("Age", 45.0), ("Recall Due", 80.0)]);
    let (prophy, perio) = (ctx.pref_long("RecallTypeSpecialProphy"), ctx.pref_long("RecallTypeSpecialPerio"));
    for (i, p) in family.iter().enumerate() {
        if was_merged(p.pat_num, links) && p.pat_num != pat.pat_num || p.pat_status == PatientStatus::Deleted {
            continue;
        }
        let mut due = MIN_DATE;
        for r in recalls.iter().filter(|r| r.pat_num == p.pat_num) {
            if r.recall_type_num == prophy || r.recall_type_num == perio {
                due = r.date_due;
            }
        }
        let mut due_cell = Cell::default();
        if due.year() > 1880 {
            due_cell.text = short_date(due);
            if due < ctx.today {
                due_cell.bold = true;
                due_cell.color = Some(colors::FIREBRICK);
            }
        }
        let mut row = GridRow {
            cells: cells([patient_lf(p), p.position.name().into(), p.gender.name().into(), p.pat_status.name().into(), age_string(p.birthdate, p.date_time_deceased.date(), ctx.today)]),
            bold: i == 0,
            tag: "Patient".into(),
            key: p.pat_num,
            ..Default::default()
        };
        row.cells.push(due_cell);
        grid.rows.push(row);
    }
    grid
}

/// PatientLinks.WasPatientMerged.
fn was_merged(pat_num: i64, links: &[PatientLink]) -> bool {
    let mut from: Vec<&PatientLink> = links.iter().filter(|l| l.pat_num_from == pat_num).collect();
    from.sort_by_key(|l| l.date_time_link);
    let Some(last) = from.last() else { return false };
    !links.iter().any(|l| l.pat_num_to == pat_num && l.date_time_link > last.date_time_link)
}

fn guardian_abbr(r: GuardianRelationship) -> &'static str {
    match r.name() {
        "Brother" => "(br)",
        "CareGiver" => "(cg)",
        "Child" => "(c)",
        "Father" => "(d)",
        "FosterChild" => "(fc)",
        "Friend" => "(f)",
        "Grandchild" => "(gc)",
        "Grandfather" => "(gf)",
        "Grandmother" => "(gm)",
        "Grandparent" => "(gp)",
        "Guardian" => "(g)",
        "LifePartner" => "(lp)",
        "Mother" => "(m)",
        "Other" => "(o)",
        "Parent" => "(p)",
        "Self" => "(se)",
        "Sibling" => "(sb)",
        "Sister" => "(ss)",
        "Sitter" => "(s)",
        "Spouse" => "(sp)",
        "Stepchild" => "(sc)",
        "Stepfather" => "(sf)",
        "Stepmother" => "(sm)",
        _ => "",
    }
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

/// Referrals.GetPhone: ten digits shown as (123)456-7890.
fn referral_phone(r: &Referral) -> String {
    let t = &r.telephone;
    if t.len() == 10 && t.chars().all(|c| c.is_ascii_digit()) {
        format!("({}){}-{}", &t[0..3], &t[3..6], &t[6..])
    } else {
        t.clone()
    }
}

fn trim_float(x: f64) -> String {
    if x.fract() == 0.0 { format!("{x:.0}") } else { x.to_string() }
}

/// ProcedureCodes.GetCodeNumsForProcCodes: comma separated codes, with ranges such as D0210-D0277.
pub fn expand_codes(text: &str) -> Vec<String> {
    let mut codes: Vec<String> = text.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    for entry in codes.clone().into_iter().filter(|c| c.contains('-')) {
        let parts: Vec<&str> = entry.split('-').filter(|s| !s.is_empty()).collect();
        if parts.len() < 2 || !parts[0].contains('D') || !parts[1].contains('D') {
            continue;
        }
        let (Ok(start), Ok(end)) = (parts[0].replace('D', "").parse::<i32>(), parts[1].replace('D', "").parse::<i32>()) else { continue };
        if end - start + 1 < 0 {
            continue;
        }
        for n in start..=end {
            let s = n.to_string();
            codes.push(if s.len() == 3 { format!("D0{s}") } else { format!("D{s}") });
        }
        if let Some(i) = codes.iter().position(|c| *c == entry) {
            codes.remove(i);
        }
    }
    codes
}

/// Benefits.IsAgeLimit.
fn is_age_limit(b: &Benefit) -> bool {
    b.code_group_num != 0
        && b.benefit_type == InsBenefitType::Limitations
        && b.monetary_amt == -1.0
        && b.pat_plan_num == 0
        && b.percent == -1
        && b.quantity_qualifier == BenefitQuantity::AgeLimit
        && b.coverage_level == BenefitCoverageLevel::None
}

/// Benefits.IsFrequencyLimitation.
fn is_frequency_limitation(b: &Benefit) -> bool {
    if b.benefit_type != InsBenefitType::Limitations || b.monetary_amt != -1.0 || b.percent != -1 || b.coverage_level != BenefitCoverageLevel::None {
        return false;
    }
    match b.quantity_qualifier {
        BenefitQuantity::Months | BenefitQuantity::Years => b.time_period == BenefitTimePeriod::None,
        BenefitQuantity::NumberOfServices => matches!(b.time_period, BenefitTimePeriod::ServiceYear | BenefitTimePeriod::CalendarYear | BenefitTimePeriod::NumberInLast12Months),
        _ => false,
    }
}

/// The order of benefits (Benefit.CompareTo) and the names used to describe them.
pub(crate) struct BenefitOrder {
    pub(crate) cov_cats: Vec<CovCat>,
    pub(crate) code_groups: HashMap<i64, CodeGroup>,
    pub(crate) codes: HashMap<i64, ProcedureCode>,
}

impl BenefitOrder {
    fn cov_cat(&self, num: i64) -> &str {
        self.cov_cats.iter().find(|c| c.cov_cat_num == num).map_or("", |c| &c.description)
    }
    fn group_name(&self, num: i64) -> &str {
        self.code_groups.get(&num).map_or("", |g| &g.group_name)
    }
    fn code(&self, num: i64) -> &str {
        self.codes.get(&num).map_or("", |c| &c.proc_code)
    }

    pub(crate) fn compare(&self, a: &Benefit, b: &Benefit) -> Ordering {
        if a.coverage_level != b.coverage_level {
            return a.coverage_level.cmp(&b.coverage_level);
        }
        if a.benefit_type != b.benefit_type {
            return a.benefit_type.cmp(&b.benefit_type);
        }
        if a.cov_cat_num != 0 && b.cov_cat_num != 0 && a.cov_cat_num != b.cov_cat_num {
            let index = |n: i64| self.cov_cats.iter().position(|c| c.cov_cat_num == n).map_or(-1, |i| i as i64);
            return index(a.cov_cat_num).cmp(&index(b.cov_cat_num));
        }
        if a.code_group_num != 0 || b.code_group_num != 0 {
            let order = |n: i64| self.code_groups.get(&n).map_or(-1, |g| g.item_order);
            if order(a.code_group_num) != order(b.code_group_num) {
                return order(a.code_group_num).cmp(&order(b.code_group_num));
            }
        }
        if a.code_num != b.code_num {
            return self.code(a.code_num).cmp(self.code(b.code_num));
        }
        let yearly = |t: BenefitTimePeriod| matches!(t, BenefitTimePeriod::CalendarYear | BenefitTimePeriod::ServiceYear);
        if (!yearly(a.time_period) && !yearly(b.time_period) && a.time_period != b.time_period) || yearly(a.time_period) != yearly(b.time_period) {
            return a.time_period.cmp(&b.time_period);
        }
        if a.quantity_qualifier != b.quantity_qualifier {
            return a.quantity_qualifier.cmp(&b.quantity_qualifier);
        }
        if a.pat_plan_num == 0 && b.pat_plan_num != 0 {
            return Ordering::Greater;
        }
        if a.plan_num == 0 && b.plan_num != 0 {
            return Ordering::Less;
        }
        Ordering::Equal
    }

    /// Whether two benefits belong on one row: the original groups them by its hash and its CompareTo.
    fn same_row(&self, a: &Benefit, b: &Benefit) -> bool {
        let period = |t: BenefitTimePeriod| if t == BenefitTimePeriod::CalendarYear { BenefitTimePeriod::ServiceYear } else { t };
        a.cov_cat_num == b.cov_cat_num
            && a.benefit_type == b.benefit_type
            && a.coverage_level == b.coverage_level
            && period(a.time_period) == period(b.time_period)
            && (a.pat_plan_num == 0) == (b.pat_plan_num == 0)
            && (a.plan_num == 0) == (b.plan_num == 0)
            && a.code_num == b.code_num
            && self.compare(a, b) == Ordering::Equal
    }
}

/// Benefits.GetDisplayMatrix: one row per kind of benefit, one column per plan of the patient.
fn display_matrix(benefits: &[Benefit], plans: &[PatPlan], subs: &[InsSub], order: &BenefitOrder) -> Vec<Vec<Option<Benefit>>> {
    let mut groups: Vec<(Benefit, Vec<Vec<Option<Benefit>>>)> = vec![];
    for b in benefits {
        for (j, plan) in plans.iter().enumerate() {
            if plan.pat_plan_num != b.pat_plan_num && subs[j].plan_num != b.plan_num {
                continue;
            }
            let Some(group) = groups.iter_mut().find(|(key, _)| order.same_row(key, b)) else {
                let mut row = vec![None; plans.len()];
                row[j] = Some(b.clone());
                groups.push((b.clone(), vec![row]));
                continue;
            };
            if group.1[0][j].is_none() {
                group.1[0][j] = Some(b.clone());
                continue;
            }
            let mut row = vec![None; plans.len()];
            row[j] = Some(b.clone());
            group.1.push(row);
        }
    }
    let mut rows: Vec<Vec<Option<Benefit>>> = groups.into_iter().flat_map(|(_, rows)| rows).collect();
    rows.sort_by(|x, y| {
        let first = |r: &Vec<Option<Benefit>>| r.iter().flatten().next().cloned().unwrap_or_default();
        order.compare(&first(x), &first(y))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn code_ranges() {
        assert_eq!(expand_codes("D0210, D0272-D0274,T1698"), ["D0210", "T1698", "D0272", "D0273", "D0274"]);
        assert_eq!(expand_codes("D1110-2"), ["D1110-2"]);
    }
}
