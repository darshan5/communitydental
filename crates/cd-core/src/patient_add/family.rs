//! Add Many (FrmPatientAddAll): up to five family members sharing an address, two insurance plans, a referral.
use super::{cap_first, ssn_remove_dashes};
use crate::patient_select::pin_date;
use crate::{fail, security_log, Result, Session};
use cd_model::table::MIN_DATE;
use cd_model::*;
use chrono::{Datelike, NaiveDate};

/// One family member's row.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub l_name: String,
    pub f_name: String,
    pub birthdate: String,
    /// None until picked (Unknown on Save).
    pub gender: Option<PatientGender>,
    /// The first two rows only; the others are children.
    pub position: PatientPosition,
    /// Index in the primary provider list (with "Select Provider" first when the office wants it).
    pub pri_prov: usize,
    /// 0 is none, else the provider list's item + 1.
    pub sec_prov: usize,
    pub ssn: String,
    pub email: String,
    pub wireless: String,
    pub txt_yes: bool,
    pub txt_no: bool,
    /// Index in the status list (Deleted left out).
    pub status: usize,
    /// Index in the billing type list; None when the default billing type is not in it.
    pub billing: Option<usize>,
    pub clinic: i64,
    pub ins1: bool,
    pub ins2: bool,
}

/// One insurance box.
#[derive(Clone, Debug, Default)]
pub struct InsBox {
    /// 0 is none, else the family row (1 to 5).
    pub subscriber: usize,
    pub subscriber_id: String,
    pub employer: String,
    pub carrier: String,
    pub phone: String,
    pub group_name: String,
    pub group_num: String,
    /// The plan picked from the list, kept only while the boxes still match it.
    pub plan: Option<InsPlan>,
    pub carrier_picked: Option<Carrier>,
}

/// The Add Family window.
#[derive(Clone, Debug, Default)]
pub struct AddFamily {
    pub m: [Member; 5],
    pub hm_phone: String,
    pub address: String,
    pub address2: String,
    pub city: String,
    pub state: String,
    pub country: String,
    pub zip: String,
    pub addr_note: String,
    pub referral: Option<Referral>,
    pub ins: [InsBox; 2],
    // Lists.
    pub providers: Vec<(i64, String)>,
    pub select_prov: bool,
    pub statuses: Vec<PatientStatus>,
    pub billing_types: Vec<(i64, String)>,
    pub clinics_enabled: bool,
    pub clinics: Vec<(i64, String)>,
    pub country_visible: bool,
    pub can_edit_ins: bool,
    pub can_add_referral: bool,
    pub inherits_email: bool,
    // What the automatic boxes compare with.
    l_name_old1: String,
    f_name_old: [String; 5],
    email_old: [String; 5],
    phone_old1: String,
}

/// What Save needs answered or did.
#[derive(Clone, Debug, PartialEq)]
pub enum FamSave {
    /// "Patient 'Last, First' may already exist. Continue anyway?" for this row.
    Duplicate(usize, String),
    /// Done: the guarantor.
    Saved(i64),
}

impl AddFamily {
    pub fn pri_prov_num(&self, i: usize) -> i64 {
        let idx = self.m[i].pri_prov;
        if self.select_prov {
            if idx == 0 {
                return 0;
            }
            return self.providers.get(idx - 1).map_or(0, |p| p.0);
        }
        self.providers.get(idx).map_or(0, |p| p.0)
    }

    pub fn pri_prov_items(&self) -> Vec<String> {
        let mut v = vec![];
        if self.select_prov {
            v.push("Select Provider".to_string());
        }
        v.extend(self.providers.iter().map(|p| p.1.clone()));
        v
    }

    /// The subscriber lists' items.
    pub fn subscriber_items(&self) -> Vec<String> {
        let mut v = vec!["none".to_string()];
        for (i, m) in self.m.iter().enumerate() {
            v.push(format!("{} - {}, {}", i + 1, m.l_name, m.f_name));
        }
        v
    }

    fn set_l_name(&mut self, i: usize) {
        let first = self.m[0].l_name.clone();
        let old1 = self.l_name_old1.clone();
        let f_old = self.f_name_old[i].clone();
        let m = &mut self.m[i];
        if m.l_name.is_empty() && m.f_name.is_empty() {
            m.l_name.clear();
        } else if m.l_name.is_empty() && !m.f_name.is_empty() {
            m.l_name = first;
        } else if m.l_name == old1 && m.f_name.is_empty() {
            m.l_name = if !f_old.is_empty() { String::new() } else { first };
        } else if m.l_name == old1 && !m.f_name.is_empty() {
            m.l_name = first;
        }
    }

    fn set_l_names(&mut self) {
        for i in 1..5 {
            self.set_l_name(i);
        }
    }

    fn set_email(&mut self) {
        if !self.inherits_email {
            return;
        }
        for i in 1..5 {
            let first = self.m[0].email.clone();
            let old1 = self.email_old[0].clone();
            let e_old = self.email_old[i].clone();
            let m = &mut self.m[i];
            if m.email.is_empty() && m.f_name.is_empty() {
                m.email.clear();
            } else if m.email.is_empty() && !m.f_name.is_empty() {
                m.email = first;
            } else if m.email == old1 && m.f_name.is_empty() {
                m.email = if !e_old.is_empty() { String::new() } else { first };
            } else if m.email == old1 && !m.f_name.is_empty() {
                m.email = first;
            }
        }
    }

    fn set_wireless(&mut self) {
        for i in 1..5 {
            let first = self.m[0].wireless.clone();
            let old1 = self.phone_old1.clone();
            let m = &mut self.m[i];
            if m.f_name.is_empty() {
                m.wireless.clear();
            } else if m.wireless.is_empty() || m.wireless == old1 {
                m.wireless = first;
            }
        }
    }

    /// textLName#_TextChanged: one letter in capitals; the guarantor's name carried to the others.
    pub fn l_name_changed(&mut self, i: usize) {
        if self.m[i].l_name.chars().count() == 1 {
            self.m[i].l_name = self.m[i].l_name.to_uppercase();
        }
        if i == 0 {
            self.set_l_names();
            self.l_name_old1 = self.m[0].l_name.clone();
        }
    }

    /// textFName#_TextChanged.
    pub fn f_name_changed(&mut self, i: usize) {
        if self.m[i].f_name.chars().count() == 1 {
            self.m[i].f_name = self.m[i].f_name.to_uppercase();
        }
        self.set_l_names();
        self.set_email();
        self.set_wireless();
        if i > 0 {
            self.f_name_old[i] = self.m[i].f_name.clone();
            self.email_old[i] = self.m[i].email.clone();
        }
    }

    pub fn email1_changed(&mut self) {
        self.set_email();
        self.email_old[0] = self.m[0].email.clone();
    }

    pub fn wireless1_changed(&mut self) {
        self.set_wireless();
        self.phone_old1 = self.m[0].wireless.clone();
    }

    /// checkInsOne1_Click and checkInsTwo1_Click: the others with a first name follow the guarantor.
    pub fn ins_check1(&mut self, which: usize) {
        let on = if which == 0 { self.m[0].ins1 } else { self.m[0].ins2 };
        for i in 1..5 {
            let v = !self.m[i].f_name.is_empty() && on;
            if which == 0 {
                self.m[i].ins1 = v;
            } else {
                self.m[i].ins2 = v;
            }
        }
    }

    /// The guarantor's provider, secondary provider and billing type are copied to the others.
    pub fn pri_prov1_changed(&mut self) {
        for i in 1..5 {
            self.m[i].pri_prov = self.m[0].pri_prov;
        }
    }

    pub fn sec_prov1_changed(&mut self) {
        for i in 1..5 {
            self.m[i].sec_prov = self.m[0].sec_prov;
        }
    }

    pub fn billing1_changed(&mut self) {
        for i in 1..5 {
            self.m[i].billing = self.m[0].billing;
        }
    }

    fn txt_ok(m: &Member) -> YN {
        if m.txt_yes {
            YN::Yes
        } else if m.txt_no {
            YN::No
        } else {
            YN::Unknown
        }
    }
}

impl Session {
    /// FrmPatientSelect.butAddMany_Click and FrmPatientAddAll_Load: the permission, the search first, the boxes filled
    /// from the search and the defaults.
    pub fn add_family_open(&mut self, l_name: &str, f_name: &str, chart: &str, birthdate: &str) -> Result<AddFamily> {
        self.require(EnumPermType::PatientEdit)?;
        if l_name.is_empty() && f_name.is_empty() && chart.is_empty() {
            return fail("Not allowed to add a new patient until you have done a search to see if that patient already exists. Hint: just type a few letters into the Last Name box above.");
        }
        let mut f = AddFamily { select_prov: self.pa_on("PriProvDefaultToSelectProv")?, ..Default::default() };
        if l_name.chars().count() > 1 {
            f.m[0].l_name = cap_first(l_name);
        }
        if f_name.chars().count() > 1 {
            f.m[0].f_name = cap_first(f_name);
        }
        if birthdate.chars().count() > 1 {
            if let Some(d) = pin_date(birthdate) {
                if d.year() >= 1880 {
                    f.m[0].birthdate = d.format("%-m/%-d/%Y").to_string();
                }
            }
        }
        f.l_name_old1 = f.m[0].l_name.clone();
        f.providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.iter().map(|p| (p.prov_num, crate::recall_list::long_desc(p))).collect();
        f.clinics_enabled = self.clinics_on()?;
        let mut default_index = 0;
        if !f.select_prov {
            // Clinics.ClinicNum is 0 here: the practice's default provider.
            let n: i64 = self.pa_pref("PracticeDefaultProv")?.trim().parse().unwrap_or(0);
            default_index = f.providers.iter().position(|p| p.0 == n).unwrap_or(0);
        }
        f.statuses = (0..=6).map(PatientStatus).filter(|s| *s != PatientStatus::Deleted).collect();
        f.billing_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let default_bill: i64 = self.clinic_pref("PracticeDefaultBillType", 0)?.trim().parse().unwrap_or(0);
        let billing = f.billing_types.iter().position(|b| b.0 == default_bill);
        for (i, m) in f.m.iter_mut().enumerate() {
            m.pri_prov = default_index;
            m.billing = billing;
            m.position = if i < 2 { PatientPosition::Married } else { PatientPosition::Child };
        }
        if f.clinics_enabled {
            f.clinics = self.db.select::<Clinic>("ORDER BY ItemOrder", ())?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        }
        f.country_visible = self.pa_on("DockPhonePanelShow")?;
        f.can_edit_ins = self.has_permission(EnumPermType::InsPlanEdit)?;
        f.can_add_referral = self.has_permission(EnumPermType::RefAttachAdd)?;
        f.inherits_email = self.pa_on("AddFamilyInheritsEmail")?;
        Ok(f)
    }

    /// The referral list the Referred From button picks from (not hidden), by last name.
    pub fn add_family_referrals(&mut self) -> Result<Vec<Referral>> {
        Ok(self.db.select::<Referral>("WHERE IsHidden = 0 ORDER BY LName, FName", ())?)
    }

    /// butPick#_Click: the plan picked fills the box.
    pub fn add_family_pick_plan(&mut self, f: &mut AddFamily, which: usize, plan_num: i64) -> Result<()> {
        let Some(plan) = self.db.select_one::<InsPlan>(plan_num)? else { return fail("Insurance plan selected no longer exists.") };
        let b = &mut f.ins[which];
        b.employer = if plan.employer_num == 0 { String::new() } else { self.db.select_one::<Employer>(plan.employer_num)?.map(|e| e.emp_name).unwrap_or_default() };
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.unwrap_or_default();
        b.carrier = carrier.carrier_name.clone();
        b.phone = carrier.phone.clone();
        b.carrier_picked = Some(carrier);
        b.group_name = plan.group_name.clone();
        b.group_num = plan.group_num.clone();
        b.plan = Some(plan);
        Ok(())
    }

    /// butSave_Click: the checks, then the family, its plans, benefits, subscribers and patient plans.
    pub fn add_family_save(&mut self, f: &mut AddFamily, yes: &[usize]) -> Result<FamSave> {
        let date_ok = |t: &str| t.trim().is_empty() || pin_date(t).is_some();
        if !f.m.iter().all(|m| date_ok(&m.birthdate)) {
            return fail("Please fix data entry errors first.");
        }
        if f.m[0].l_name.is_empty() || f.m[0].f_name.is_empty() {
            return fail("Guarantor name must be entered.");
        }
        let named = |m: &Member| !m.l_name.is_empty() && !m.f_name.is_empty();
        for s in [f.ins[0].subscriber, f.ins[1].subscriber] {
            if (2..=5).contains(&s) && !named(&f.m[s - 1]) {
                return fail("Subscriber must have name entered.");
            }
        }
        let complete: Vec<bool> = f.ins.iter().map(|b| b.subscriber > 0 && !b.subscriber_id.is_empty() && !b.carrier.is_empty()).collect();
        let needed = "Subscriber, Subscriber ID, and Carrier are all required fields if adding insurance.";
        for (k, b) in f.ins.iter().enumerate() {
            if (b.subscriber > 0 || !b.subscriber_id.is_empty() || !b.carrier.is_empty()) && !complete[k] {
                return fail(needed);
            }
        }
        if f.m.iter().any(|m| m.ins1) && !complete[0] {
            return fail(needed);
        }
        if f.m.iter().any(|m| m.ins2) && !complete[1] {
            return fail(needed);
        }
        for k in 0..2 {
            if !complete[k] {
                continue;
            }
            let assigned = |m: &Member| if k == 0 { m.ins1 } else { m.ins2 };
            if !f.m.iter().any(assigned) {
                return fail(format!("Insurance information {} has been filled in, but has not been assigned to any patients.", if k == 0 { "" } else { "2" }).replace("information  has", "information has"));
            }
            if f.m.iter().any(|m| assigned(m) && (m.l_name.is_empty() || m.f_name.is_empty())) {
                return fail(format!("Insurance information {} has been filled in, but has been assigned to a patient with no name.", k + 1));
            }
        }
        if f.clinics_enabled && !self.pa_on("ClinicAllowPatientsAtHeadquarters")? && f.m.iter().any(|m| m.clinic == 0 && named(m)) {
            return fail("Current settings for clinics do not allow patients to be added to the 'Unassigned' clinic. Please select a clinic.");
        }
        if f.select_prov && f.m.iter().any(|m| m.pri_prov == 0 && named(m)) {
            return fail("Primary provider must be set.");
        }
        // Possible duplicates: each row with a name, against patients with the same names.
        for (i, m) in f.m.iter().enumerate() {
            let (l, fi) = (m.l_name.trim().to_string(), m.f_name.trim().to_string());
            if l.is_empty() && fi.is_empty() {
                continue;
            }
            let birth = if m.birthdate.is_empty() { MIN_DATE } else { pin_date(&m.birthdate).unwrap_or(MIN_DATE) };
            let same: Vec<Patient> = self.db.select("WHERE PatNum != 0 AND PatStatus != ? AND FName = ? AND LName = ?", (PatientStatus::Deleted.0, fi.clone(), l.clone()))?;
            if same.iter().any(|x| x.birthdate == birth || x.birthdate.year() < 1880 || birth.year() < 1880) && !yes.contains(&i) {
                return Ok(FamSave::Duplicate(i, format!("Patient '{l}, {fi}' may already exist. Continue anyway?")));
            }
        }
        if f.m.iter().any(|m| named(m) && m.billing.is_none()) || f.m[0].billing.is_none() {
            return fail("Please select a billing type.");
        }
        // Create Family: one patient object reused for every member, as 24.3 does.
        let storage = self.image_storage()?;
        let mut fam: [Option<Patient>; 5] = Default::default();
        let mut p = Patient {
            pat_status: PatientStatus::Patient,
            hm_phone: f.hm_phone.clone(),
            address: f.address.clone(),
            address2: f.address2.clone(),
            city: f.city.clone(),
            state: f.state.trim().to_string(),
            country: f.country.clone(),
            zip: f.zip.trim().to_string(),
            addr_note: f.addr_note.clone(),
            billing_cycle_day: 1,
            ..Default::default()
        };
        let ref_attach = f.referral.as_ref().map(|r| RefAttach {
            referral_num: r.referral_num,
            ref_type: ReferralType::RefFrom,
            ref_date: self.today(),
            is_transition_of_care: r.is_doctor,
            item_order: 1,
            ..Default::default()
        });
        for i in 0..5 {
            p.pat_num = 0;
            p.image_folder = String::new();
            if f.clinics_enabled {
                p.clinic_num = f.m[i].clinic;
            }
            let m = f.m[i].clone();
            if i > 0 && (m.f_name.is_empty() || m.l_name.is_empty()) {
                continue;
            }
            p.l_name = m.l_name.clone();
            p.f_name = m.f_name.clone();
            p.gender = m.gender.unwrap_or(PatientGender::Unknown);
            p.position = if i < 2 { m.position } else { PatientPosition::Child };
            p.birthdate = pin_date(&m.birthdate).unwrap_or(MIN_DATE);
            let prov = f.pri_prov_num(i);
            if !f.select_prov || prov != 0 {
                p.pri_prov = prov;
            }
            if m.sec_prov > 0 {
                p.sec_prov = f.providers.get(m.sec_prov - 1).map_or(0, |x| x.0);
            }
            p.ssn = ssn_remove_dashes(&m.ssn);
            p.email = m.email.clone();
            p.wireless_phone = m.wireless.clone();
            p.txt_msg_ok = AddFamily::txt_ok(&m);
            p.pat_status = f.statuses.get(m.status).copied().unwrap_or(PatientStatus::Patient);
            p.billing_type = m.billing.and_then(|b| f.billing_types.get(b)).map_or(0, |b| b.0);
            p.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut p)?;
            if self.db.rows("SELECT COUNT(*) FROM ehrpatient WHERE patnum = ?", (p.pat_num,))?[0][0].as_i64() == 0 {
                self.db.execute(
                    "INSERT INTO ehrpatient (PatNum,MotherMaidenFname,MotherMaidenLname,VacShareOk,MedicaidState,SexualOrientation,GenderIdentity,SexualOrientationNote,GenderIdentityNote) VALUES(?,'','',0,'','','','','') ON DUPLICATE KEY UPDATE PatNum=?",
                    (p.pat_num, p.pat_num),
                )?;
            }
            self.image_patient_folder(&mut p, &storage)?;
            security_log::write(&mut self.db, &self.user, EnumPermType::PatientCreate, p.pat_num, "Created from Add Family window.", 0)?;
            if i == 0 {
                let old = p.clone();
                p.guarantor = p.pat_num;
                self.db.update(&p, &old)?;
            }
            fam[i] = Some(p.clone());
            if let (Some(mut a), Some(r)) = (ref_attach.clone(), f.referral.as_ref()) {
                a.pat_num = p.pat_num;
                self.db.insert(&mut a)?;
                let text = format!("Referred From {}", crate::x837::referral_name_fl(r));
                security_log::write(&mut self.db, &self.user, EnumPermType::RefAttachAdd, p.pat_num, &text, 0)?;
            }
            self.db.insert(&mut CustReference { pat_num: p.pat_num, ..Default::default() })?;
        }
        // Insurance.
        let cov_cats: Vec<CovCat> = self.db.select("WHERE IsHidden = 0 ORDER BY CovOrder", ())?;
        let mut subs: [Option<InsSub>; 2] = [None, None];
        for k in 0..2 {
            let b = f.ins[k].clone();
            let mut plan = b.plan.clone();
            if let Some(pl) = &plan {
                let emp = if pl.employer_num == 0 { String::new() } else { self.db.select_one::<Employer>(pl.employer_num)?.map(|e| e.emp_name).unwrap_or_default() };
                let car = self.db.select_one::<Carrier>(pl.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
                if emp != b.employer || car != b.carrier || pl.group_name != b.group_name || pl.group_num != b.group_num {
                    plan = None;
                }
            }
            let mut carrier = b.carrier_picked.clone().filter(|c| c.carrier_name == b.carrier && c.phone == b.phone);
            if !complete[k] {
                continue;
            }
            if carrier.is_none() {
                carrier = Some(self.carrier_by_name_and_phone(&b.carrier, &b.phone)?);
            }
            let carrier = carrier.unwrap();
            let plan = match plan {
                Some(pl) => pl,
                None => self.add_family_new_plan(&b, carrier.carrier_num, &cov_cats)?,
            };
            let mut sub = InsSub {
                plan_num: plan.plan_num,
                assign_ben: self.pa_on("InsDefaultAssignBen")?,
                release_info: true,
                date_effective: MIN_DATE,
                date_term: MIN_DATE,
                subscriber: if b.subscriber > 0 { fam[b.subscriber - 1].as_ref().map_or(0, |x| x.pat_num) } else { 0 },
                subscriber_id: b.subscriber_id.clone(),
                sec_user_num_entry: self.user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut sub)?;
            self.ins_edit_pat_log_new("InsSubNum", sub.ins_sub_num, InsEditPatLogType::Subscriber)?;
            subs[k] = Some(sub);
        }
        // Patient plans.
        let mut added = false;
        if complete[0] || complete[1] {
            let s1 = f.ins[0].subscriber;
            let s2 = f.ins[1].subscriber;
            for i in 0..5 {
                let Some(pat) = fam[i].clone() else { continue };
                let m = f.m[i].clone();
                let mut pp1 = PatPlan { pat_num: pat.pat_num, ordinal: 1, relationship: Relat::Child, ins_sub_num: subs[0].as_ref().map_or(0, |s| s.ins_sub_num), ortho_auto_fee_billed_override: -1.0, ..Default::default() };
                let mut pp2 = PatPlan { pat_num: pat.pat_num, ordinal: 2, relationship: Relat::Child, ins_sub_num: subs[1].as_ref().map_or(0, |s| s.ins_sub_num), ortho_auto_fee_billed_override: -1.0, ..Default::default() };
                if i < 2 {
                    // The two adults: row 1 is subscriber 1, row 2 subscriber 2; the other adult is the spouse.
                    let (me, other) = if i == 0 { (1, 2) } else { (2, 1) };
                    if complete[0] && m.ins1 {
                        if m.ins2 && s1 != me && s2 == me {
                            pp1.ordinal = 2;
                        }
                        pp1.relationship = if s1 == other { Relat::Spouse } else { Relat::Self_ };
                        self.add_family_patplan(&mut pp1)?;
                        added = true;
                    }
                    if complete[1] && m.ins2 {
                        if !m.ins1 || (s2 == me && s1 != me) {
                            pp2.ordinal = 1;
                        }
                        pp2.relationship = if s2 == other { Relat::Spouse } else { Relat::Self_ };
                        self.add_family_patplan(&mut pp2)?;
                        added = true;
                    }
                } else {
                    if complete[0] && m.ins1 {
                        self.add_family_patplan(&mut pp1)?;
                        added = true;
                    }
                    if complete[1] && m.ins2 {
                        if !m.ins1 {
                            pp2.ordinal = 1;
                        }
                        self.add_family_patplan(&mut pp2)?;
                        added = true;
                    }
                }
                self.set_has_ins(pat.pat_num)?;
            }
        }
        let guar = fam[0].as_ref().map_or(0, |p| p.pat_num);
        if added {
            security_log::write(&mut self.db, &self.user, EnumPermType::PatPlanCreate, guar, "Multiple PatPlans created when adding multiple patients.", 0)?;
        }
        Ok(FamSave::Saved(guar))
    }

    /// Carriers.GetByNameAndPhone: the first carrier (by name) with this name and phone, else a new one with its entry.
    pub(crate) fn carrier_by_name_and_phone(&mut self, name: &str, phone: &str) -> Result<Carrier> {
        if let Some(c) = self.db.select::<Carrier>("WHERE CarrierName = ? AND Phone = ? ORDER BY CarrierName", (name.to_string(), phone.to_string()))?.into_iter().find(|c| c.carrier_name == name && c.phone == phone) {
            return Ok(c);
        }
        let mut c = Carrier { carrier_name: name.into(), phone: phone.into(), sec_user_num_entry: self.user.user_num, ..Default::default() };
        self.db.insert(&mut c)?;
        let descript = format!("{} - {}", c.carrier_num, c.carrier_name);
        self.ins_edit_log_pub("CarrierNum", "NEW", &c.carrier_num.to_string(), InsEditLogType::Carrier, c.carrier_num, 0, &descript)?;
        Ok(c)
    }

    /// A plan from the boxes (not a copy of another), with the default benefits from the categories.
    fn add_family_new_plan(&mut self, b: &InsBox, carrier_num: i64, cats: &[CovCat]) -> Result<InsPlan> {
        let mut plan = InsPlan {
            employer_num: self.employer_num_pub(&b.employer)?,
            carrier_num,
            group_name: b.group_name.clone(),
            group_num: b.group_num.clone(),
            has_ppo_subst_writeoffs: true,
            is_blue_book_enabled: true,
            sec_user_num_entry: self.user.user_num,
            ..Default::default()
        };
        if self.pa_on("InsDefaultPPOpercent")? {
            plan.plan_type = "p".into();
        }
        if plan.plan_type.is_empty() && self.pa_on("InsDefaultShowUCRonClaims")? {
            plan.claims_use_ucr = true;
        }
        plan.cob_rule = EnumCobRule(self.pa_pref("InsDefaultCobRule")?.trim().parse().unwrap_or(0));
        self.db.insert(&mut plan)?;
        let descript = format!("{} - {}", plan.group_num, plan.group_name);
        self.ins_edit_log_pub("PlanNum", "NEW", &plan.plan_num.to_string(), InsEditLogType::InsPlan, plan.plan_num, 0, &descript)?;
        self.ins_verify_upsert(plan.plan_num, VerifyTypes::InsuranceBenefit)?;
        let mut ben = Benefit {
            plan_num: plan.plan_num,
            benefit_type: InsBenefitType::CoInsurance,
            monetary_amt: -1.0,
            time_period: BenefitTimePeriod::CalendarYear,
            coverage_level: BenefitCoverageLevel::None,
            percent: -1,
            ..Default::default()
        };
        for c in cats.iter().filter(|c| c.default_percent != -1) {
            ben.cov_cat_num = c.cov_cat_num;
            ben.percent = c.default_percent;
            self.add_family_benefit(&mut ben)?;
        }
        ben.benefit_type = InsBenefitType::Deductible;
        ben.percent = -1;
        ben.monetary_amt = 0.0;
        ben.coverage_level = BenefitCoverageLevel::Individual;
        for cat in [EbenefitCategory::Diagnostic, EbenefitCategory::RoutinePreventive] {
            if let Some(c) = cats.iter().find(|c| c.ebenefit_cat == cat) {
                ben.cov_cat_num = c.cov_cat_num;
                self.add_family_benefit(&mut ben)?;
            }
        }
        Ok(plan)
    }

    /// Benefits.Insert with its entry.
    fn add_family_benefit(&mut self, b: &mut Benefit) -> Result<()> {
        b.benefit_num = 0;
        self.db.insert(b)?;
        if self.db.has_column("benefit", "ToothRange") {
            self.db.execute("UPDATE benefit SET ToothRange=NULL WHERE BenefitNum=?", (b.benefit_num,))?;
        }
        let descript = self.benefit_category_pub(b)?;
        self.ins_edit_log_pub("BenefitNum", "NEW", &b.benefit_num.to_string(), InsEditLogType::Benefit, b.benefit_num, b.plan_num, &descript)
    }

    /// PatPlans.Insert: the row, its enrollment verification and entry.
    fn add_family_patplan(&mut self, pp: &mut PatPlan) -> Result<()> {
        pp.pat_plan_num = 0;
        self.db.insert(pp)?;
        self.ins_verify_upsert(pp.pat_plan_num, VerifyTypes::PatientEnrollment)?;
        self.ins_edit_pat_log_new("PatPlanNum", pp.pat_plan_num, InsEditPatLogType::PatPlan)
    }

    /// InsEditPatLogs.MakeLogEntry for a new row.
    fn ins_edit_pat_log_new(&mut self, field: &str, key: i64, t: InsEditPatLogType) -> Result<()> {
        let mut l = InsEditPatLog { field_name: field.into(), user_num: self.user.user_num, old_value: "NEW".into(), new_value: key.to_string(), log_type: t, f_key: key, ..Default::default() };
        self.db.insert(&mut l)?;
        Ok(())
    }

    /// InsVerifies.Upsert.
    fn ins_verify_upsert(&mut self, f_key: i64, t: VerifyTypes) -> Result<()> {
        if self.db.select::<InsVerify>("WHERE FKey = ? AND VerifyType = ?", (f_key, t.0))?.is_empty() {
            self.db.insert(&mut InsVerify { verify_type: t, f_key, ..Default::default() })?;
        }
        Ok(())
    }

    /// Patients.SetHasIns.
    fn set_has_ins(&mut self, pat_num: i64) -> Result<()> {
        let rows = self.db.rows(
            "SELECT patient.HasIns,COUNT(patplan.PatNum) FROM patient LEFT JOIN patplan ON patplan.PatNum=patient.PatNum WHERE patient.PatNum=? GROUP BY patplan.PatNum,patient.HasIns",
            (pat_num,),
        )?;
        let Some(r) = rows.first() else { return Ok(()) };
        let new = if r[1].as_i64() != 0 { "I" } else { "" };
        if new != r[0].as_str() {
            self.db.execute("UPDATE patient SET HasIns=? WHERE PatNum=?", (new.to_string(), pat_num))?;
        }
        Ok(())
    }
}

/// For the tests.
pub fn date(s: &str) -> NaiveDate {
    pin_date(s).unwrap_or(MIN_DATE)
}
