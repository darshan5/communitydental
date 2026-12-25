//! Billing setup windows: Setup Dunning Messages (FormDunningSetup / FormDunningEdit), Billing Defaults
//! (FormBillingDefaults) and the email address setup (FormEmailAddresses / FormEmailAddressEdit).
//!
//! The electronic billing password (Ebill.ElectPassword) is encrypted with 24.3's closed library, so it is kept as stored
//! and can't be edited here. Email address passwords use 24.3's own open-source AES text encryption (MiscUtils), which
//! this ports.
use crate::{fail, security_log, Result, Session};
use cd_model::{Clinic, Def, DefCat, Dunning, Ebill, EbillAddress, EmailAddress, EnumPermType, InvalidType, OAuthType, Signalod, Userod, YN};

/// Prefs.Update*: writes the value when it differs; true when written.
fn pref_update(s: &mut Session, name: &str, value: &str) -> Result<bool> {
    let cur = s.db.pref(name)?.unwrap_or_default();
    if cur == value {
        return Ok(false);
    }
    s.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value.to_string(), name.to_string()))?;
    Ok(true)
}

fn pref(s: &mut Session, name: &str) -> Result<String> {
    Ok(s.db.pref(name)?.unwrap_or_default())
}

fn pref_bool(s: &mut Session, name: &str) -> Result<bool> {
    Ok(pref(s, name)? == "1")
}

fn b(x: bool) -> &'static str {
    if x { "1" } else { "0" }
}

fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
    s.db.insert(&mut sig)?;
    Ok(())
}

/// Convert.ToInt32 as ValidNum and int.Parse read it: surrounding white space and a sign allowed.
fn parse_int(text: &str) -> Option<i64> {
    let t = text.trim_matches(|c: char| c.is_whitespace());
    if t.is_empty() {
        return None;
    }
    let v: i64 = t.parse().ok()?;
    (i32::MIN as i64..=i32::MAX as i64).contains(&v).then_some(v)
}

/// ValidNum.IsValid with its MinVal, MaxVal and ShowZero.
fn valid_num(text: &str, min: i64, max: i64, show_zero: bool) -> bool {
    if !show_zero && text.is_empty() {
        return true;
    }
    matches!(parse_int(text), Some(v) if v >= min && v <= max)
}

/// The "All Clinics" dunning clinic.
pub const ALL_CLINICS: i64 = -2;

// ---------------------------------------------------------------------------------------------------------------
// Dunning messages

/// FormDunningSetup: every dunning (the user's clinics only when restricted), with the filters.
pub struct DunningSetup {
    pub all: Vec<Dunning>,
    /// Defs.GetDefsForCategory(BillingTypes, true).
    pub bill_types: Vec<Def>,
    pub clinics_on: bool,
    pub super_fam: bool,
    /// The clinics for the clinic combo (All, Unassigned, the user's clinics) and their abbreviations for the grid.
    pub clinic_choices: Vec<(i64, String)>,
    clinic_abbrs: Vec<(i64, String)>,
    /// Hidden billing types' names (Defs.GetName finds hidden definitions too).
    hidden_names: Vec<(i64, String)>,
    /// The filters: the clinic (-2 All), billing type list indices (0 = all), aging (0 any, 1 30, 2 60, 3 90), days in
    /// advance text, insurance (0 any, 1 Y, 2 N).
    pub f_clinic: i64,
    pub f_bill: Vec<usize>,
    pub f_age: usize,
    pub f_adv: String,
    pub f_ins: usize,
}

/// FormDunningEdit's boxes.
#[derive(Clone)]
pub struct DunningEdit {
    pub is_new: bool,
    pub dunning: Dunning,
    /// The clinic combo (-2 All); only used with clinics on.
    pub clinic: i64,
    pub super_family: bool,
    /// Billing type list index (0 = all).
    pub bill_type: usize,
    /// 0 any, 1 over 30, 2 over 60, 3 over 90.
    pub age: usize,
    /// 0 any, 1 yes, 2 no.
    pub ins: usize,
    pub days: String,
    pub message: String,
    pub bold: String,
    pub email_subject: String,
    pub email_body: String,
}

impl DunningSetup {
    /// ValidateDunningFilters.
    fn shows(&self, d: &Dunning) -> bool {
        // ComboBoxClinicPicker: with clinics off the 0 clinic is always selected and All never is.
        let clinic = if self.clinics_on { self.f_clinic } else { 0 };
        if clinic != ALL_CLINICS && clinic != d.clinic_num {
            return false;
        }
        if !self.f_bill.contains(&0) && !self.f_bill.iter().filter_map(|i| self.bill_types.get(i.wrapping_sub(1))).any(|t| t.def_num == d.billing_type) {
            return false;
        }
        if self.f_age != 0 && d.age_account as i64 != 30 * self.f_age as i64 {
            return false;
        }
        if !self.f_adv.trim().is_empty() && d.days_in_advance as i64 != parse_int(&self.f_adv).unwrap_or(0) {
            return false;
        }
        if self.f_ins != 0 && d.ins_is_pending.0 != self.f_ins as i64 {
            return false;
        }
        true
    }

    /// The grid's columns: Billing Type, Aging, Ins, Message, Bold Message, Email, SF (super families on), Clinic
    /// (clinics on).
    pub fn columns(&self) -> Vec<(&'static str, f32)> {
        let mut c = vec![("Billing Type", 80.0), ("Aging", 70.0), ("Ins", 40.0), ("Message", 150.0), ("Bold Message", 150.0), ("Email", 35.0)];
        if self.super_fam {
            c.push(("SF", 30.0));
        }
        if self.clinics_on {
            c.push(("Clinic", 50.0));
        }
        c
    }

    /// FillGrids: the dunnings shown and their cells.
    pub fn rows(&self) -> Vec<(Dunning, Vec<String>)> {
        self.all
            .iter()
            .filter(|d| self.shows(d))
            .filter(|d| self.super_fam || !d.is_super_family)
            .map(|d| {
                let mut r = vec![
                    if d.billing_type == 0 { "all".to_string() } else { self.bill_type_name(d.billing_type) },
                    if d.age_account == 0 { "any".to_string() } else { format!("Over {}", d.age_account) },
                    match d.ins_is_pending.0 {
                        1 => "Y".to_string(),
                        2 => "N".to_string(),
                        _ => "any".to_string(),
                    },
                    d.dun_message.clone(),
                    d.message_bold.clone(),
                    if !d.email_body.is_empty() || !d.email_subject.is_empty() { "X".into() } else { String::new() },
                ];
                if self.super_fam {
                    r.push(if d.is_super_family { "X".into() } else { String::new() });
                }
                if self.clinics_on {
                    r.push(if d.clinic_num == ALL_CLINICS { "All Clinics".into() } else { self.clinic_abbrs.iter().find(|c| c.0 == d.clinic_num).map_or(String::new(), |c| c.1.clone()) });
                }
                (d.clone(), r)
            })
            .collect()
    }

    /// Defs.GetName for billing types: hidden ones included.
    fn bill_type_name(&self, def_num: i64) -> String {
        self.bill_types.iter().find(|d| d.def_num == def_num).map_or_else(|| self.hidden_names.iter().find(|d| d.0 == def_num).map_or(String::new(), |d| d.1.clone()), |d| d.item_name.clone())
    }
}

impl Session {
    fn dunning_bill_types(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?)
    }

    /// Dunnings.Refresh: every dunning (or the user's clinics plus All Clinics when restricted), in 24.3's order.
    fn dunnings_refresh(&mut self) -> Result<Vec<Dunning>> {
        let mut list = if self.user.clinic_is_restricted && crate::clinics::enabled(&mut self.db)? {
            let user = self.user.clone();
            let mut nums: Vec<i64> = crate::clinics::for_user(&mut self.db, &user, true)?.iter().map(|c| c.clinic_num).collect();
            nums.push(ALL_CLINICS);
            self.db.select::<Dunning>(&format!("WHERE ClinicNum IN ({})", nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")), ())?
        } else {
            self.db.select::<Dunning>("", ())?
        };
        list.sort_by(|a, b| {
            a.clinic_num
                .cmp(&b.clinic_num)
                .then(a.billing_type.cmp(&b.billing_type))
                .then((a.age_account as i32 - a.days_in_advance).cmp(&(b.age_account as i32 - b.days_in_advance)))
                .then(a.ins_is_pending.0.cmp(&b.ins_is_pending.0))
                .then(a.dunning_num.cmp(&b.dunning_num))
        });
        Ok(list)
    }

    /// FormDunningSetup_Load.
    pub fn dunning_setup_open(&mut self) -> Result<DunningSetup> {
        let bill_types = self.dunning_bill_types()?;
        let hidden: Vec<(i64, String)> = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 1", (DefCat::BillingTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let super_fam = pref_bool(self, "ShowFeatureSuperfamilies")?;
        let user = self.user.clone();
        let (clinic_choices, _) = if clinics_on { crate::clinics_setup::picker(&mut self.db, &user, true, true, "Unassigned")? } else { (vec![], 0) };
        let clinic_abbrs: Vec<(i64, String)> = crate::clinics::all(&mut self.db)?.into_iter().map(|c: Clinic| (c.clinic_num, c.abbr)).collect();
        let all = self.dunnings_refresh()?;
        let f_clinic = crate::clinics::current();
        Ok(DunningSetup { all, bill_types, clinics_on, super_fam, clinic_choices, clinic_abbrs, hidden_names: hidden, f_clinic, f_bill: vec![0], f_age: 0, f_adv: String::new(), f_ins: 0 })
    }

    /// FillGrids(true) after an edit.
    pub fn dunning_setup_refresh(&mut self, v: &mut DunningSetup) -> Result<()> {
        v.all = self.dunnings_refresh()?;
        Ok(())
    }

    /// FormDunningEdit_Load for an existing dunning.
    pub fn dunning_edit_open(&mut self, v: &DunningSetup, d: &Dunning) -> DunningEdit {
        let bill_type = v.bill_types.iter().position(|t| t.def_num == d.billing_type).map_or(0, |i| i + 1);
        DunningEdit {
            is_new: false,
            dunning: d.clone(),
            clinic: d.clinic_num,
            // checkSuperFamily is only checked (and shown) with super families on; Save writes the box.
            super_family: v.super_fam && d.is_super_family,
            bill_type,
            age: match d.age_account {
                30 => 1,
                60 => 2,
                90 => 3,
                _ => 0,
            },
            ins: match d.ins_is_pending.0 {
                1 => 1,
                2 => 2,
                _ => 0,
            },
            days: d.days_in_advance.to_string(),
            message: d.dun_message.clone(),
            bold: d.message_bold.clone(),
            email_subject: d.email_subject.clone(),
            email_body: d.email_body.clone(),
        }
    }

    /// Add: a new dunning for the clinic picked (the user's first clinic when restricted).
    pub fn dunning_add(&mut self, v: &DunningSetup) -> Result<DunningEdit> {
        let mut clinic = if v.clinics_on && v.f_clinic != ALL_CLINICS { v.f_clinic } else { 0 };
        if !v.clinics_on {
            clinic = 0;
        }
        if self.user.clinic_is_restricted {
            let user = self.user.clone();
            clinic = crate::clinics::for_user(&mut self.db, &user, true)?.first().map_or(0, |c| c.clinic_num);
        }
        let d = Dunning { clinic_num: clinic, ..Default::default() };
        let mut e = self.dunning_edit_open(v, &d);
        e.is_new = true;
        Ok(e)
    }

    /// Duplicate: a copy of the selected dunning, inserted at once; its number.
    pub fn dunning_duplicate(&mut self, v: &mut DunningSetup, d: Option<&Dunning>) -> Result<i64> {
        let Some(d) = d else { return fail("Please select a message to duplicate first.") };
        let mut c = d.clone();
        c.dunning_num = 0;
        let num = self.db.insert(&mut c)?;
        v.all = self.dunnings_refresh()?;
        Ok(num)
    }

    /// FormDunningEdit's Save: the checks, then the row.
    pub fn dunning_edit_save(&mut self, v: &DunningSetup, e: &DunningEdit) -> Result<()> {
        if !valid_num(&e.days, 0, i32::MAX as i64, false) {
            return fail("Please fix data entry errors first.");
        }
        if e.message.is_empty() && e.bold.is_empty() && e.email_subject.is_empty() && e.email_body.is_empty() {
            return fail("All messages cannot be blank.");
        }
        let mut d = e.dunning.clone();
        d.billing_type = if e.bill_type > 0 { v.bill_types.get(e.bill_type - 1).map_or(0, |t| t.def_num) } else { 0 };
        d.age_account = (30 * e.age) as u8;
        d.ins_is_pending = YN(e.ins as i64);
        d.days_in_advance = 0;
        if e.age != 0 {
            d.days_in_advance = parse_int(&e.days).unwrap_or(0) as i32;
        }
        d.dun_message = e.message.clone();
        d.message_bold = e.bold.clone();
        d.email_body = e.email_body.clone();
        d.email_subject = e.email_subject.clone();
        d.is_super_family = e.super_family;
        if v.clinics_on {
            d.clinic_num = e.clinic;
        }
        if e.is_new {
            self.db.insert(&mut d)?;
        } else {
            self.db.update(&d, &e.dunning)?;
        }
        Ok(())
    }

    /// Delete: a new dunning just closes; an existing one is deleted.
    pub fn dunning_edit_delete(&mut self, e: &DunningEdit) -> Result<()> {
        if !e.is_new {
            self.db.execute("DELETE FROM dunning WHERE DunningNum = ?", (e.dunning.dunning_num,))?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Billing Defaults

/// The electronic billing choices (listElectBilling).
pub const ELECT_BILLING: [&str; 5] = ["No electronic billing", "DentalXChange", "Output to file", "ClaimX / ExtraDent", "EDS"];

/// The EbillAddress names (comboPracticeAddr / comboRemitAddr); with clinics off only the first three.
pub const EBILL_ADDRESSES: [&str; 6] = ["PracticePhysical", "PracticeBilling", "PracticePayTo", "ClinicPhysical", "ClinicBilling", "ClinicPayTo"];

/// FormBillingDefaults' boxes.
#[derive(Clone)]
pub struct BillingDefaults {
    pub user_password_only: bool,
    pub clinics_on: bool,
    pub days: String,
    pub intermingled: bool,
    pub single_patient: bool,
    pub note: String,
    pub create_pdf: bool,
    pub show_trans_since_zero: bool,
    pub include_adjust: bool,
    pub include_clinic_num: bool,
    pub elect: usize,
    /// The output path / URL for each electronic choice (index 0 unused).
    pub paths: [String; 5],
    pub vendor_id: String,
    pub vendor_pms: String,
    pub mc: bool,
    pub v: bool,
    pub d: bool,
    pub amex: bool,
    pub email_subject: String,
    pub email_body: String,
    pub email_autograph: bool,
    pub invoice_note: String,
    /// The statement modes to text (StatementMode values selected).
    pub modes_to_text: Vec<i64>,
    pub sms_template: String,
    /// The Ebill rows (old, as loaded) and as edited; the one shown.
    ebills_old: Vec<Ebill>,
    pub ebills: Vec<Ebill>,
    pub ebill_index: usize,
    /// The clinic combo (clinics on): Unassigned/Default (0) and the user's clinics.
    pub clinic_choices: Vec<(i64, String)>,
    pub clinic: i64,
    /// The text boxes shown for the current Ebill.
    pub acct: String,
    pub user_name: String,
    pub practice_addr: usize,
    pub remit_addr: usize,
}

impl BillingDefaults {
    /// The statement path box for the electronic choice picked.
    pub fn path(&self) -> &str {
        &self.paths[self.elect]
    }

    fn default_ebill(&self) -> &Ebill {
        self.ebills.iter().find(|e| e.clinic_num == 0).expect("the default ebill")
    }

    /// LoadEbill: the boxes for an Ebill (a new one with defaults when the clinic has none).
    fn load_ebill(&mut self, idx: Option<usize>) {
        let idx = match idx {
            Some(i) => i,
            None => {
                self.ebills.push(Ebill {
                    clinic_num: self.clinic,
                    practice_address: EbillAddress(0),
                    remit_address: EbillAddress(1),
                    ..Default::default()
                });
                self.ebills.len() - 1
            }
        };
        let def = self.default_ebill().clone();
        let e = self.ebills[idx].clone();
        self.acct = if e.client_acct_number.is_empty() { def.client_acct_number.clone() } else { e.client_acct_number.clone() };
        self.user_name = if e.elect_user_name.is_empty() { def.elect_user_name.clone() } else { e.elect_user_name.clone() };
        let fix = |a: i64| -> usize {
            if self.clinics_on {
                a as usize
            } else {
                match a {
                    3 => 0,
                    4 => 1,
                    5 => 2,
                    x => x as usize,
                }
            }
        };
        self.practice_addr = fix(e.practice_address.0);
        self.remit_addr = fix(e.remit_address.0);
        self.ebill_index = idx;
    }

    /// SaveEbill: the boxes into the current Ebill. The password stays as stored (24.3's closed encryption).
    fn save_ebill(&mut self) {
        let def = self.default_ebill().clone();
        let (acct, user_name, pa, ra) = (self.acct.clone(), self.user_name.clone(), self.practice_addr, self.remit_addr);
        let e = &mut self.ebills[self.ebill_index];
        if e.clinic_num == 0 {
            e.client_acct_number = acct;
            e.elect_user_name = user_name;
        } else {
            e.client_acct_number = if !acct.is_empty() && acct != def.client_acct_number { acct } else { String::new() };
            e.elect_user_name = if !user_name.is_empty() && user_name != def.elect_user_name { user_name } else { String::new() };
        }
        e.practice_address = EbillAddress(pa as i64);
        e.remit_address = EbillAddress(ra as i64);
    }

    /// The DentalXChange-only boxes are read-only for the other choices.
    pub fn dxc_editable(&self) -> bool {
        self.elect == 1
    }

    pub fn create_pdf_enabled(&self) -> bool {
        self.elect == 1 || self.elect == 3
    }

    pub fn include_clinic_num_visible(&self) -> bool {
        self.clinics_on && self.elect == 2
    }
}

impl Session {
    /// FormBillingDefaults_Load.
    pub fn billing_defaults_open(&mut self, user_password_only: bool) -> Result<BillingDefaults> {
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let elect = pref(self, "BillingUseElectronic")?.trim().parse::<usize>().unwrap_or(0).min(4);
        let card = pref(self, "BillingElectCreditCardChoices")?;
        let ebills = self.db.select::<Ebill>("ORDER BY EbillNum", ())?;
        if !ebills.iter().any(|e| e.clinic_num == 0) {
            return fail("The default ebill entry is missing. Run EbillMissingDefaultEntry in the Database Maintenance Tool before continuing.");
        }
        let modes: Vec<i64> = pref(self, "BillingDefaultsModesToText")?.split(',').filter(|x| !x.is_empty()).filter_map(|x| x.trim().parse().ok()).collect();
        let user = self.user.clone();
        let (clinic_choices, _) = if clinics_on { crate::clinics_setup::picker(&mut self.db, &user, false, true, "Unassigned/Default")? } else { (vec![], 0) };
        let mut v = BillingDefaults {
            user_password_only,
            clinics_on,
            days: pref(self, "BillingDefaultsLastDays")?.trim().parse::<i64>().unwrap_or(0).to_string(),
            intermingled: pref_bool(self, "BillingDefaultsIntermingle")?,
            single_patient: pref_bool(self, "BillingDefaultsSinglePatient")?,
            note: pref(self, "BillingDefaultsNote")?,
            create_pdf: pref_bool(self, "BillingElectCreatePDF")?,
            show_trans_since_zero: pref_bool(self, "BillingShowTransSinceBalZero")?,
            include_adjust: pref_bool(self, "BillingElectIncludeAdjustDescript")?,
            include_clinic_num: pref_bool(self, "BillingElectIncludeClinicNums")?,
            elect,
            paths: [
                String::new(),
                pref(self, "BillingElectStmtUploadURL")?,
                pref(self, "BillingElectStmtOutputPathPos")?,
                pref(self, "BillingElectStmtOutputPathClaimX")?,
                pref(self, "BillingElectStmtOutputPathEds")?,
            ],
            vendor_id: pref(self, "BillingElectVendorId")?,
            vendor_pms: pref(self, "BillingElectVendorPMSCode")?,
            mc: card.contains("MC"),
            v: card.contains('V'),
            d: card.contains('D'),
            amex: card.contains('A'),
            email_subject: pref(self, "BillingEmailSubject")?,
            email_body: pref(self, "BillingEmailBodyText")?,
            email_autograph: pref_bool(self, "BillingEmailIncludeAutograph")?,
            invoice_note: pref(self, "BillingDefaultsInvoiceNote")?,
            modes_to_text: modes,
            sms_template: pref(self, "BillingDefaultsSmsTemplate")?,
            ebills_old: ebills.clone(),
            ebills,
            ebill_index: 0,
            clinic_choices,
            clinic: 0,
            acct: String::new(),
            user_name: String::new(),
            practice_addr: 0,
            remit_addr: 1,
        };
        let def_idx = v.ebills.iter().position(|e| e.clinic_num == 0);
        let mut cur = def_idx;
        if clinics_on {
            v.clinic = crate::clinics::current();
            if v.clinic != 0 {
                cur = v.ebills.iter().position(|e| e.clinic_num == v.clinic);
            }
        }
        v.load_ebill(cur);
        Ok(v)
    }

    /// comboClinic_SelectionChangeCommitted: the shown Ebill saved, the picked clinic's loaded.
    pub fn billing_defaults_clinic(&mut self, v: &mut BillingDefaults, clinic: i64) {
        v.save_ebill();
        v.clinic = clinic;
        let idx = if (!self.user.clinic_is_restricted || crate::clinics::current() == 0) && clinic == 0 {
            v.ebills.iter().position(|e| e.clinic_num == 0)
        } else {
            v.ebills.iter().position(|e| e.clinic_num == clinic)
        };
        v.load_ebill(idx);
    }

    /// Save: the checks, the preferences (Prefs signal when any changed), the Ebills (Ebills signal when any changed).
    pub fn billing_defaults_save(&mut self, v: &mut BillingDefaults) -> Result<()> {
        if !valid_num(&v.days, 0, 255, true) {
            return fail("Please fix data entry errors first.");
        }
        if matches!(v.elect, 2..=4) && !std::path::Path::new(v.path()).is_dir() {
            return fail("Please choose a valid Output Path.");
        }
        if v.single_patient && v.intermingled {
            return fail("Cannot select both 'Intermingle family members' and 'Single patient only' as defaults.");
        }
        let mut card = Vec::new();
        for (on, code) in [(v.mc, "MC"), (v.v, "V"), (v.d, "D"), (v.amex, "A")] {
            if on {
                card.push(code);
            }
        }
        let card = card.join(",");
        v.save_ebill();
        if v.elect == 1 && v.paths[1].is_empty() {
            v.paths[1] = "https://claimconnect.dentalxchange.com/dci/upload.svl".into();
        }
        // GetListSelected: the modes in the order they were selected.
        let mut modes: Vec<i64> = vec![];
        for m in &v.modes_to_text {
            if !modes.contains(m) {
                modes.push(*m);
            }
        }
        let modes = modes.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(",");
        let days = parse_int(&v.days).unwrap_or(0).to_string();
        let path = v.path().to_string();
        let mut changed = false;
        let list: Vec<(&str, String)> = vec![
            ("BillingDefaultsLastDays", days),
            ("BillingDefaultsIntermingle", b(v.intermingled).into()),
            ("BillingDefaultsNote", v.note.clone()),
            ("BillingUseElectronic", v.elect.to_string()),
            ("BillingEmailSubject", v.email_subject.clone()),
            ("BillingEmailBodyText", v.email_body.clone()),
            ("BillingEmailIncludeAutograph", b(v.email_autograph).into()),
            ("BillingElectVendorId", v.vendor_id.clone()),
            ("BillingElectVendorPMSCode", v.vendor_pms.clone()),
            ("BillingElectCreditCardChoices", card),
            ("BillingDefaultsInvoiceNote", v.invoice_note.clone()),
            ("BillingElectCreatePDF", b(v.create_pdf).into()),
        ];
        for (n, val) in list {
            changed |= pref_update(self, n, &val)?;
        }
        if v.elect == 1 {
            changed |= pref_update(self, "BillingElectStmtUploadURL", &path)?;
        }
        if v.elect == 2 {
            changed |= pref_update(self, "BillingElectStmtOutputPathPos", &path)?;
            changed |= pref_update(self, "BillingElectIncludeClinicNums", b(v.include_clinic_num))?;
        }
        if v.elect == 3 {
            changed |= pref_update(self, "BillingElectStmtOutputPathClaimX", &path)?;
        }
        if v.elect == 4 {
            changed |= pref_update(self, "BillingElectStmtOutputPathEds", &path)?;
        }
        let list: Vec<(&str, String)> = vec![
            ("BillingDefaultsSinglePatient", b(v.single_patient).into()),
            ("BillingDefaultsModesToText", modes),
            ("BillingDefaultsSmsTemplate", v.sms_template.clone()),
            ("BillingShowTransSinceBalZero", b(v.show_trans_since_zero).into()),
            ("BillingElectIncludeAdjustDescript", b(v.include_adjust).into()),
        ];
        for (n, val) in list {
            changed |= pref_update(self, n, &val)?;
        }
        if changed {
            signal(self, InvalidType::Prefs)?;
        }
        // Ebills.Sync: new rows inserted, changed rows updated.
        let mut ebill_changed = false;
        for i in 0..v.ebills.len() {
            let e = v.ebills[i].clone();
            if e.ebill_num == 0 {
                let mut n = e.clone();
                self.db.insert(&mut n)?;
                v.ebills[i] = n;
                ebill_changed = true;
            } else if let Some(o) = v.ebills_old.iter().find(|o| o.ebill_num == e.ebill_num) {
                if self.db.update(&e, o)? {
                    ebill_changed = true;
                }
            }
        }
        if ebill_changed {
            signal(self, InvalidType::Ebills)?;
        }
        v.ebills_old = v.ebills.clone();
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Email addresses

/// MiscUtils.Encrypt: AES-128-CBC with 24.3's fixed key and a zero IV, base 64.
pub fn misc_encrypt(text: &str) -> String {
    crate::sheets_fill::sig::aes_cbc_encrypt(b"AKQjlLUjlcABVbqp", text.as_bytes())
}

/// MiscUtils.Decrypt: the text, or None when it isn't valid encrypted text (24.3 then shows a message and uses "").
pub fn misc_decrypt(text: &str) -> Option<String> {
    crate::sheets_fill::sig::aes_cbc_decrypt(b"AKQjlLUjlcABVbqp", text)
}

/// FormEmailAddresses.
pub struct EmailAddresses {
    pub inbox_interval: String,
    pub disclaimer: bool,
    pub rows: Vec<(EmailAddress, Vec<String>)>,
    pub changed: bool,
    default_num: i64,
    notify_num: i64,
}

/// FormEmailAddressEdit's boxes.
#[derive(Clone)]
pub struct EmailAddressEdit {
    pub is_new: bool,
    pub address: EmailAddress,
    pub auth: OAuthType,
    pub smtp: String,
    pub username: String,
    pub password: String,
    pub port: String,
    pub ssl: bool,
    pub sender: String,
    pub pop3: String,
    pub port_in: String,
    /// The user (panelUserod) and whether that box shows; the Pick User button.
    pub user: Option<Userod>,
    pub user_visible: bool,
    pub pick_user: bool,
    /// Set when the stored password isn't valid encrypted text ("Text entered was not valid encrypted text.").
    pub notice: Option<String>,
}

impl Session {
    fn email_fill(&mut self, v: &mut EmailAddresses) -> Result<()> {
        let mut list = self.db.select::<EmailAddress>("ORDER BY EmailUsername", ())?;
        let me = self.user.user_num;
        // OrderByDescending(current user).ThenByDescending(any user): stable.
        list.sort_by_key(|a| (a.user_num != me, a.user_num == 0));
        if !self.has_permission(EnumPermType::SecurityAdmin)? {
            list.retain(|a| a.user_num == me || a.user_num == 0);
        }
        v.default_num = pref(self, "EmailDefaultAddressNum")?.trim().parse().unwrap_or(0);
        v.notify_num = pref(self, "EmailNotifyAddressNum")?.trim().parse().unwrap_or(0);
        let users = self.db.select::<Userod>("", ())?;
        v.rows = list
            .into_iter()
            .map(|a| {
                let name = users.iter().find(|u| u.user_num == a.user_num).map_or(String::new(), |u| u.user_name.clone());
                let r = vec![
                    a.email_username.clone(),
                    a.sender_address.clone(),
                    name,
                    if a.email_address_num == v.default_num { "X".into() } else { String::new() },
                    if a.email_address_num == v.notify_num { "X".into() } else { String::new() },
                ];
                (a, r)
            })
            .collect();
        Ok(())
    }

    /// FormEmailAddresses_Load (not in selection mode).
    pub fn email_addresses_open(&mut self) -> Result<EmailAddresses> {
        let mut v = EmailAddresses {
            inbox_interval: pref(self, "EmailInboxCheckInterval")?.trim().parse::<i64>().unwrap_or(0).to_string(),
            disclaimer: pref_bool(self, "EmailDisclaimerIsOn")?,
            rows: vec![],
            changed: false,
            default_num: 0,
            notify_num: 0,
        };
        self.email_fill(&mut v)?;
        Ok(v)
    }

    pub fn email_addresses_refresh(&mut self, v: &mut EmailAddresses) -> Result<()> {
        self.email_fill(v)
    }

    /// Set Default / WebMail Notify.
    pub fn email_set_default(&mut self, v: &mut EmailAddresses, row: Option<usize>, notify: bool) -> Result<()> {
        let Some(a) = row.and_then(|i| v.rows.get(i)).map(|r| r.0.clone()) else { return fail("Please select a row first.") };
        if a.user_num > 0 {
            return fail(if notify { "User email address cannot be set as WebMail Notify." } else { "User email address cannot be set as the default." });
        }
        let name = if notify { "EmailNotifyAddressNum" } else { "EmailDefaultAddressNum" };
        if pref_update(self, name, &a.email_address_num.to_string())? {
            signal(self, InvalidType::Prefs)?;
        }
        self.email_fill(v)
    }

    /// Save: the interval check, then the two preferences (Prefs signal when either changed).
    pub fn email_addresses_save(&mut self, v: &EmailAddresses) -> Result<()> {
        let n = parse_int(&v.inbox_interval).ok_or_else(|| crate::Error("Inbox check interval must be between 1 and 60 inclusive.".into()))?;
        if !(1..=60).contains(&n) {
            return fail("Inbox check interval must be between 1 and 60 inclusive.");
        }
        let a = pref_update(self, "EmailInboxCheckInterval", &n.to_string())?;
        let b2 = pref_update(self, "EmailDisclaimerIsOn", b(v.disclaimer))?;
        if a || b2 {
            signal(self, InvalidType::Prefs)?;
        }
        Ok(())
    }

    /// FormClosing: the Email signal when an address was added, edited or deleted.
    pub fn email_addresses_closed(&mut self, v: &EmailAddresses, setup_menu: bool) -> Result<()> {
        if v.changed {
            signal(self, InvalidType::Email)?;
        }
        if setup_menu {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Email", 0)?;
        }
        Ok(())
    }

    /// FormEmailAddressEdit (opened from the email setup), for an address or a new one.
    pub fn email_address_edit_open(&mut self, a: Option<&EmailAddress>) -> Result<EmailAddressEdit> {
        let is_new = a.is_none();
        let address = a.cloned().unwrap_or_default();
        let defaults: Vec<i64> = vec![pref(self, "EmailNotifyAddressNum")?.trim().parse().unwrap_or(0), pref(self, "EmailDefaultAddressNum")?.trim().parse().unwrap_or(0)];
        // The constructor checks _isNew before the new-address constructor sets it, so a new address only gets the button
        // when neither default is 0.
        let pick_user = self.has_permission(EnumPermType::SecurityAdmin)? && !defaults.contains(&address.email_address_num);
        let user_visible = is_new || !defaults.contains(&address.email_address_num);
        let user = if user_visible { self.db.select_one::<Userod>(address.user_num)? } else { None };
        let mut notice = None;
        let password = if address.email_password.is_empty() {
            String::new()
        } else {
            match misc_decrypt(&address.email_password) {
                Some(p) => p,
                None => {
                    notice = Some("Text entered was not valid encrypted text.".to_string());
                    String::new()
                }
            }
        };
        Ok(EmailAddressEdit {
            is_new,
            auth: address.authentication_type,
            smtp: address.smt_pserver.clone(),
            username: address.email_username.clone(),
            password,
            port: address.server_port.to_string(),
            ssl: address.use_ssl,
            sender: address.sender_address.clone(),
            pop3: address.pop3_server_incoming.clone(),
            port_in: address.server_port_incoming.to_string(),
            user,
            user_visible,
            pick_user,
            notice,
            address,
        })
    }

    /// Pick User: the address must not belong to a clinic, and the user must not have an email address yet.
    pub fn email_address_pick_user(&mut self, e: &mut EmailAddressEdit, user_num: i64) -> Result<()> {
        let used = self.db.rows("SELECT COUNT(*) FROM clinic WHERE EmailAddressNum = ?", (e.address.email_address_num,))?[0][0].as_i64();
        if used > 0 {
            return fail("Cannot associate a user to an email address that is linked to a clinic.");
        }
        let Some(u) = self.db.select_one::<Userod>(user_num)? else { return Ok(()) };
        if Some(u.user_num) == e.user.as_ref().map(|x| x.user_num) {
            return Ok(());
        }
        if !self.db.select::<EmailAddress>("WHERE UserNum = ?", (u.user_num,))?.is_empty() {
            return fail(format!("User email already exists for {}", u.user_name));
        }
        e.user = Some(u);
        Ok(())
    }

    /// Switching to Password sign-in from a signed-in Gmail or Microsoft address (after its sign-out question): the
    /// tokens and their boxes are cleared.
    pub fn email_address_use_password(&mut self, e: &mut EmailAddressEdit) {
        e.auth = OAuthType::None;
        e.address.access_token.clear();
        e.address.refresh_token.clear();
        e.address.download_inbox = false;
        e.address.query_string.clear();
        e.smtp.clear();
        e.port.clear();
        e.password.clear();
    }

    /// Save: the checks, then the row and the Email signal.
    pub fn email_address_edit_save(&mut self, e: &mut EmailAddressEdit) -> Result<()> {
        // PIn.Int: Convert.ToInt32 of the text; a blank box reads as 0.
        let port = if e.port.trim().is_empty() { Some(0) } else { parse_int(&e.port) };
        let Some(port) = port else { return fail("Invalid outgoing port number.") };
        let port_in = if e.port_in.trim().is_empty() { Some(0) } else { parse_int(&e.port_in) };
        let Some(port_in) = port_in else { return fail("Invalid incoming port number.") };
        if e.username.trim().is_empty() {
            return fail("Please enter a valid email address.");
        }
        let others = self.db.select::<EmailAddress>("WHERE UserNum = 0 AND EmailAddressNum <> ?", (e.address.email_address_num,))?;
        if others.iter().any(|a| a.email_username.trim().to_lowercase() == e.username.trim().to_lowercase()) {
            return fail("This email address already exists.");
        }
        let old = e.address.clone();
        let mut a = e.address.clone();
        a.smt_pserver = e.smtp.clone();
        a.email_username = e.username.clone();
        a.email_password = String::new();
        a.server_port = port as i32;
        a.use_ssl = e.ssl;
        a.sender_address = e.sender.clone();
        a.pop3_server_incoming = e.pop3.clone();
        a.server_port_incoming = port_in as i32;
        a.user_num = e.user.as_ref().map_or(0, |u| u.user_num);
        a.authentication_type = e.auth;
        if e.auth == OAuthType::None {
            a.email_password = misc_encrypt(&e.password);
            a.access_token.clear();
            a.refresh_token.clear();
            a.download_inbox = false;
            a.query_string.clear();
        }
        if e.is_new {
            self.db.insert(&mut a)?;
        } else {
            self.db.update(&a, &old)?;
        }
        e.address = a;
        signal(self, InvalidType::Email)?;
        Ok(())
    }

    /// Delete: a new address just closes (false). Otherwise the checks; true when the "Delete this email address?" question
    /// is next.
    pub fn email_address_delete_check(&mut self, e: &EmailAddressEdit) -> Result<bool> {
        if e.is_new {
            return Ok(false);
        }
        let n = e.address.email_address_num;
        if n == pref(self, "EmailDefaultAddressNum")?.trim().parse::<i64>().unwrap_or(0) {
            return fail("Cannot delete the default email address.");
        }
        if n == pref(self, "EmailNotifyAddressNum")?.trim().parse::<i64>().unwrap_or(0) {
            return fail("Cannot delete the notify email address.");
        }
        let clinic = self.db.rows("SELECT Description FROM clinic WHERE EmailAddressNum = ? ORDER BY ItemOrder LIMIT 1", (n,))?;
        if let Some(r) = clinic.first() {
            return fail(format!("Cannot delete the email address because it is used by clinic {}", r[0].as_str()));
        }
        Ok(true)
    }

    /// OK to "Delete this email address?".
    pub fn email_address_delete(&mut self, e: &EmailAddressEdit) -> Result<()> {
        self.db.execute("DELETE FROM emailaddress WHERE EmailAddressNum = ?", (e.address.email_address_num,))?;
        signal(self, InvalidType::Email)
    }
}
