//! The insurance plan window for a plan opened from Lists > Insurance Plans (FormInsPlan with no subscriber and no
//! patient plan: the plan, carrier, employer and fee schedule fields, Save with 24.3's checks, insurance edit log,
//! audit entries and benefit sync), its benefits window in the full-list view (FormInsBenefits with Simplified View
//! unchecked) and the benefit window (FormBenefitEdit).
use super::carriers::{carrier_fields, color_text, tf, trusted_text};
use super::ins_signal;
use crate::family::BenefitOrder;
use crate::ins_hist::is_frequency_limitation;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::Datelike;
use std::collections::HashMap;

/// The plan type box (InsPlanTypeComboItem).
pub const PLAN_TYPES: [&str; 5] = ["Category Percentage", "PPO Percentage", "PPO Fixed Benefit", "Medicaid or Flat Co-pay", "Capitation"];
pub const PT_CATEGORY: usize = 0;
pub const PT_PPO: usize = 1;
pub const PT_FIXED: usize = 2;
pub const PT_FLAT: usize = 3;
pub const PT_CAPITATION: usize = 4;

/// The carrier boxes (GetCarrierFromForm).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarrierForm {
    pub name: String,
    pub phone: String,
    pub address: String,
    pub address2: String,
    pub city: String,
    pub state: String,
    pub zip: String,
    pub elect_id: String,
    pub no_send: NoSendElectType,
}

impl CarrierForm {
    fn of(c: &Carrier) -> Self {
        CarrierForm {
            name: c.carrier_name.clone(),
            phone: c.phone.clone(),
            address: c.address.clone(),
            address2: c.address2.clone(),
            city: c.city.clone(),
            state: c.state.clone(),
            zip: c.zip.clone(),
            elect_id: c.elect_id.clone(),
            no_send: c.no_send_elect,
        }
    }
    /// Carriers.Compare.
    fn same(&self, c: &Carrier) -> bool {
        *self == CarrierForm::of(c)
    }
}

/// The lists the window's boxes offer.
#[derive(Clone, Debug, Default)]
pub struct PlanLists {
    /// Every fee schedule, hidden ones too (FeeScheds cache, by ItemOrder).
    pub fee_scheds: Vec<FeeSched>,
    pub claim_forms: Vec<(i64, String)>,
    pub filing_codes: Vec<InsFilingCode>,
    pub filing_subtypes: Vec<InsFilingCodeSubtype>,
    pub billing_types: Vec<(i64, String)>,
    /// Every category by CovOrder (hidden ones too).
    pub cov_cats: Vec<CovCat>,
    pub code_groups: Vec<CodeGroup>,
    pub codes: HashMap<i64, ProcedureCode>,
}

impl PlanLists {
    /// FeeScheds.GetListForType without hidden ones.
    pub fn fee_list(&self, t: FeeScheduleType) -> Vec<&FeeSched> {
        self.fee_scheds.iter().filter(|f| !f.is_hidden && f.fee_sched_type == t).collect()
    }
    /// FeeScheds.GetDescription.
    pub fn fee_desc(&self, num: i64) -> String {
        self.fee_scheds.iter().find(|f| f.fee_sched_num == num).map_or(String::new(), |f| format!("{}{}", f.description, if f.is_hidden { " (hidden)" } else { "" }))
    }
    pub fn subtypes(&self, filing_code: i64) -> Vec<&InsFilingCodeSubtype> {
        self.filing_subtypes.iter().filter(|s| s.ins_filing_code_num == filing_code).collect()
    }
    fn order(&self) -> BenefitOrder {
        BenefitOrder { cov_cats: self.cov_cats.clone(), code_groups: self.code_groups.iter().map(|g| (g.code_group_num, g.clone())).collect(), codes: self.codes.clone() }
    }
    pub fn sort(&self, list: &mut [Benefit]) {
        let order = self.order();
        list.sort_by(|a, b| order.compare(a, b));
    }
    fn group(&self, num: i64) -> Option<&CodeGroup> {
        self.code_groups.iter().find(|g| g.code_group_num == num)
    }
    /// Benefits.GetCategoryString.
    pub fn category(&self, b: &Benefit) -> String {
        let mut hidden = false;
        if is_age_limit(b) && b.code_group_num != 0 && self.group(b.code_group_num).is_none_or(|g| g.show_in_age_limit) == false {
            hidden = true;
        }
        if is_frequency_limitation(b, false) && b.code_group_num != 0 && self.group(b.code_group_num).is_none_or(|g| g.is_hidden) {
            hidden = true;
        }
        if b.code_group_num != 0 {
            return self.group(b.code_group_num).map_or(String::new(), |g| format!("{}{}", g.group_name, if hidden { " (hidden)" } else { "" }));
        }
        if b.cov_cat_num != 0 {
            return self.cov_cats.iter().find(|c| c.cov_cat_num == b.cov_cat_num).map_or(String::new(), |c| c.description.clone());
        }
        let c = self.codes.get(&b.code_num);
        format!("{}-{}", c.map_or("", |c| &c.proc_code), c.map_or("", |c| &c.abbr_desc))
    }
    pub fn proc_code(&self, num: i64) -> String {
        self.codes.get(&num).map_or(String::new(), |c| c.proc_code.clone())
    }
}

/// Benefits.IsAgeLimit.
pub fn is_age_limit(b: &Benefit) -> bool {
    b.code_group_num != 0
        && b.benefit_type == InsBenefitType::Limitations
        && b.monetary_amt == -1.0
        && b.pat_plan_num == 0
        && b.percent == -1
        && b.quantity_qualifier == BenefitQuantity::AgeLimit
        && b.coverage_level == BenefitCoverageLevel::None
}

/// The insurance plan window.
#[derive(Clone, Debug, Default)]
pub struct PlanEdit {
    /// The plan as the boxes have it; checkboxes and lists write here directly.
    pub plan: InsPlan,
    /// _insPlanOriginal.
    pub original: InsPlan,
    /// _carrier: the plan's carrier, or the one picked.
    pub carrier: Carrier,
    carrier_num_orig: i64,
    pub car: CarrierForm,
    pub employer: String,
    employer_orig: String,
    pub plan_type: usize,
    pub per_visit_pat: String,
    pub per_visit_ins: String,
    pub benefits: Vec<Benefit>,
    benefits_old: Vec<Benefit>,
    pub lists: PlanLists,
    /// Other subscribers: the count and their names.
    pub linked: i64,
    pub linked_names: Vec<String>,
    pub date_verified: String,
    /// InsPlanEdit: without it every plan box is read only.
    pub can_edit: bool,
    /// The carrier group: InsPlanEdit and CarrierEdit.
    pub can_carrier: bool,
    /// CarrierCreate: the carrier boxes.
    pub can_carrier_create: bool,
    pub show_medical: bool,
    pub show_bin: bool,
    pub ortho_enabled: bool,
    pub hide_capitation: bool,
    pub blue_book: bool,
    pub default_ucr: bool,
    /// The Ortho tab: OrthoAutoProcCodeNumOverride's code, or the practice default.
    pub ortho_proc: String,
    pub ortho_fee: String,
    /// The patient whose plan this is (0 from the plans list), for the audit entries.
    pub pat_num: i64,
    /// Opened from a patient with other subscribers and "Create new plan if needed": a changed plan is saved as a copy
    /// with copies of its benefits (regions 9 and 10).
    pub insert_copy: bool,
    /// Region 2's entry (subscriber, text before the carrier's name), written once the carrier is settled.
    pub assign_log: Option<(i64, String)>,
}

/// Questions Save asks before going on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanAsk {
    BlueBook,
    HiddenFee,
    HiddenCopay,
    HiddenOutNet,
    HiddenManual,
    ReceivedClaims,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlanSave {
    Saved,
    /// A Yes/No (or OK/Cancel) question; Save again with the answer to go on.
    Ask(PlanAsk, String),
}

/// .NET's Double.ToString (15 significant digits).
fn net_double(v: f64) -> String {
    let r: f64 = format!("{:.14e}", v).parse().unwrap_or(v);
    format!("{}", r)
}

/// The text boxes' amounts: Convert.ToDouble with thousands separators; blank is zero.
fn parse_amount(s: &str) -> Option<f64> {
    let t = s.trim().replace(',', "");
    if t.is_empty() {
        return Some(0.0);
    }
    t.parse::<f64>().ok()
}

/// "f" format.
fn f2(v: f64) -> String {
    format!("{:.2}", v)
}

/// "n0" format.
pub fn n0(v: f64) -> String {
    let neg = v < 0.0;
    let s = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg && out != "0" {
        format!("-{}", out)
    } else {
        out
    }
}

/// Benefit.GetDisplayMonetaryAmt.
pub fn display_amt(v: f64) -> String {
    if v == -1.0 {
        return String::new();
    }
    let a = (v * 100.0).round() / 100.0;
    if a.fract() == 0.0 {
        return n0(a);
    }
    let whole = n0(a.trunc());
    let cents = format!("{:.2}", a.abs().fract());
    format!("{}{}", if a < 0.0 && whole == "0" { "-" } else { "" }, whole) + &cents[1..]
}

/// The plan's logged fields in 24.3's declaration order, as their ToString (InsEditLogs skips SecUserNumEntry,
/// SecDateEntry and SecDateTEdit; NumberSubscribers is not a column and never differs here).
fn plan_fields(p: &InsPlan) -> Vec<(&'static str, String)> {
    vec![
        ("PlanNum", p.plan_num.to_string()),
        ("GroupName", p.group_name.clone()),
        ("GroupNum", p.group_num.clone()),
        ("PlanNote", p.plan_note.clone()),
        ("FeeSched", p.fee_sched.to_string()),
        ("PlanType", p.plan_type.clone()),
        ("ClaimFormNum", p.claim_form_num.to_string()),
        ("UseAltCode", tf(p.use_alt_code)),
        ("ClaimsUseUCR", tf(p.claims_use_ucr)),
        ("CopayFeeSched", p.copay_fee_sched.to_string()),
        ("EmployerNum", p.employer_num.to_string()),
        ("CarrierNum", p.carrier_num.to_string()),
        ("AllowedFeeSched", p.allowed_fee_sched.to_string()),
        ("TrojanID", p.trojan_id.clone()),
        ("DivisionNo", p.division_no.clone()),
        ("IsMedical", tf(p.is_medical)),
        ("FilingCode", p.filing_code.to_string()),
        ("DentaideCardSequence", p.dentaide_card_sequence.to_string()),
        ("ShowBaseUnits", tf(p.show_base_units)),
        ("CodeSubstNone", tf(p.code_subst_none)),
        ("IsHidden", tf(p.is_hidden)),
        ("MonthRenew", p.month_renew.to_string()),
        ("FilingCodeSubtype", p.filing_code_subtype.to_string()),
        ("CanadianPlanFlag", p.canadian_plan_flag.clone()),
        ("CanadianDiagnosticCode", p.canadian_diagnostic_code.clone()),
        ("CanadianInstitutionCode", p.canadian_institution_code.clone()),
        ("RxBIN", p.rx_bin.clone()),
        ("CobRule", p.cob_rule.name().into()),
        ("SopCode", p.sop_code.clone()),
        ("HideFromVerifyList", tf(p.hide_from_verify_list)),
        ("OrthoType", p.ortho_type.name().into()),
        ("OrthoAutoProcFreq", p.ortho_auto_proc_freq.name().into()),
        ("OrthoAutoProcCodeNumOverride", p.ortho_auto_proc_code_num_override.to_string()),
        ("OrthoAutoFeeBilled", net_double(p.ortho_auto_fee_billed)),
        ("OrthoAutoClaimDaysWait", p.ortho_auto_claim_days_wait.to_string()),
        ("BillingType", p.billing_type.to_string()),
        ("HasPpoSubstWriteoffs", tf(p.has_ppo_subst_writeoffs)),
        ("ExclusionFeeRule", p.exclusion_fee_rule.name().into()),
        ("ManualFeeSchedNum", p.manual_fee_sched_num.to_string()),
        ("IsBlueBookEnabled", tf(p.is_blue_book_enabled)),
        ("InsPlansZeroWriteOffsOnAnnualMaxOverride", p.ins_plans_zero_write_offs_on_annual_max_override.name().into()),
        ("InsPlansZeroWriteOffsOnFreqOrAgingOverride", p.ins_plans_zero_write_offs_on_freq_or_aging_override.name().into()),
        ("PerVisitPatAmount", net_double(p.per_visit_pat_amount)),
        ("PerVisitInsAmount", net_double(p.per_visit_ins_amount)),
    ]
}

/// The benefit's logged fields (InsEditLogs skips SecDateTEntry and SecDateTEdit).
fn benefit_fields(b: &Benefit) -> Vec<(&'static str, String)> {
    vec![
        ("BenefitNum", b.benefit_num.to_string()),
        ("PlanNum", b.plan_num.to_string()),
        ("PatPlanNum", b.pat_plan_num.to_string()),
        ("CovCatNum", b.cov_cat_num.to_string()),
        ("BenefitType", b.benefit_type.name().into()),
        ("Percent", b.percent.to_string()),
        ("MonetaryAmt", net_double(b.monetary_amt)),
        ("TimePeriod", b.time_period.name().into()),
        ("QuantityQualifier", b.quantity_qualifier.name().into()),
        ("Quantity", b.quantity.to_string()),
        ("CodeNum", b.code_num.to_string()),
        ("CoverageLevel", b.coverage_level.name().into()),
        ("CodeGroupNum", b.code_group_num.to_string()),
        ("TreatArea", b.treat_area.name().into()),
    ]
}

/// InsPlans.AreEqualValue.
fn are_equal_value(a: &InsPlan, b: &InsPlan) -> bool {
    a.plan_num == b.plan_num
        && a.group_name == b.group_name
        && a.group_num == b.group_num
        && a.plan_note == b.plan_note
        && a.fee_sched == b.fee_sched
        && a.plan_type == b.plan_type
        && a.claim_form_num == b.claim_form_num
        && a.use_alt_code == b.use_alt_code
        && a.claims_use_ucr == b.claims_use_ucr
        && a.copay_fee_sched == b.copay_fee_sched
        && a.employer_num == b.employer_num
        && a.carrier_num == b.carrier_num
        && a.allowed_fee_sched == b.allowed_fee_sched
        && a.manual_fee_sched_num == b.manual_fee_sched_num
        && a.trojan_id == b.trojan_id
        && a.division_no == b.division_no
        && a.is_medical == b.is_medical
        && a.filing_code == b.filing_code
        && a.dentaide_card_sequence == b.dentaide_card_sequence
        && a.show_base_units == b.show_base_units
        && a.code_subst_none == b.code_subst_none
        && a.is_hidden == b.is_hidden
        && a.month_renew == b.month_renew
        && a.filing_code_subtype == b.filing_code_subtype
        && a.canadian_plan_flag == b.canadian_plan_flag
        && a.cob_rule == b.cob_rule
        && a.hide_from_verify_list == b.hide_from_verify_list
        && a.ortho_type == b.ortho_type
        && a.ortho_auto_proc_code_num_override == b.ortho_auto_proc_code_num_override
        && a.ortho_auto_proc_freq == b.ortho_auto_proc_freq
        && a.ortho_auto_claim_days_wait == b.ortho_auto_claim_days_wait
        && a.ortho_auto_fee_billed == b.ortho_auto_fee_billed
        && a.billing_type == b.billing_type
        && a.has_ppo_subst_writeoffs == b.has_ppo_subst_writeoffs
        && a.exclusion_fee_rule == b.exclusion_fee_rule
        && a.is_blue_book_enabled == b.is_blue_book_enabled
        && a.ins_plans_zero_write_offs_on_annual_max_override == b.ins_plans_zero_write_offs_on_annual_max_override
        && a.ins_plans_zero_write_offs_on_freq_or_aging_override == b.ins_plans_zero_write_offs_on_freq_or_aging_override
        && a.per_visit_pat_amount == b.per_visit_pat_amount
        && a.per_visit_ins_amount == b.per_visit_ins_amount
}

/// InsPlanCrud.UpdateComparison: any saved column differs.
fn crud_differs(a: &InsPlan, b: &InsPlan) -> bool {
    plan_fields(a) != plan_fields(b)
}

/// Carriers.GetSecurityLogMessage for a carrier split off by GetIdentical.
fn split_message(c: &Carrier, old: &Carrier) -> String {
    let mut s = format!("{} has split\r\nNew carrier {}:\r\n", old.carrier_name, c.carrier_name);
    for (col, v) in [
        ("phone", c.phone.clone()),
        ("address", c.address.clone()),
        ("address2", c.address2.clone()),
        ("city", c.city.clone()),
        ("state", c.state.clone()),
        ("zip", c.zip.clone()),
        ("electID", c.elect_id.clone()),
        ("send electronically", c.no_send_elect.name().into()),
        ("send paid by other insurance", c.cob_ins_paid_behavior_override.name().into()),
        ("ERA automation", c.era_automation_override.name().into()),
        ("consolidate ortho ins payments", c.ortho_ins_pay_consolidate.name().into()),
        ("carrier group", c.carrier_group_name.to_string()),
        ("is hidden", tf(c.is_hidden)),
        ("is trusted", trusted_text(c.trusted_etrans_flags)),
        ("is CDA", tf(c.is_cda)),
        // A carrier made in memory has an empty color.
        ("text back color", "Color [Empty]".into()),
        ("import benefit coinsurance inverted", tf(c.is_coinsurance_inverted)),
    ] {
        s += &format!("{} initialized with value '{}'\r\n", col, v);
    }
    s
}

/// GetSecurityLogMessage against Carriers.GetCarrier of a missing carrier (a new plan's): its text fields are null, so
/// each one shows as changed, and its color is empty while the saved carrier's reads back as black.
fn carrier_change_message_from_none(n: &Carrier) -> String {
    let mut s = String::from("Carrier changes:\r\n");
    for (col, nv) in [("name", &n.carrier_name), ("phone", &n.phone), ("address", &n.address), ("address2", &n.address2), ("city", &n.city), ("state", &n.state), ("zip", &n.zip), ("electID", &n.elect_id)] {
        if col != "name" || !nv.is_empty() {
            s += &format!("Carrier {} changed from '' to '{}'\r\n", col, nv);
        }
    }
    let color = if n.appt_text_back_color == 0 { "Color [A=0, R=0, G=0, B=0]".to_string() } else { color_text(n.appt_text_back_color, false) };
    s += &format!("Carrier text back color changed from 'Color [Empty]' to '{}'\r\n", color);
    s
}

/// FormInsPlan.GetSecurityLogMessage.
fn carrier_change_message(n: &Carrier, o: &Carrier) -> String {
    let mut s = String::from("Carrier changes:\r\n");
    for (col, nv, ov) in [
        ("name", n.carrier_name.clone(), o.carrier_name.clone()),
        ("phone", n.phone.clone(), o.phone.clone()),
        ("address", n.address.clone(), o.address.clone()),
        ("address2", n.address2.clone(), o.address2.clone()),
        ("city", n.city.clone(), o.city.clone()),
        ("state", n.state.clone(), o.state.clone()),
        ("zip", n.zip.clone(), o.zip.clone()),
        ("electID", n.elect_id.clone(), o.elect_id.clone()),
        ("send electronically", n.no_send_elect.name().into(), o.no_send_elect.name().into()),
        ("send paid by other insurance", n.cob_ins_paid_behavior_override.name().into(), o.cob_ins_paid_behavior_override.name().into()),
        ("ERA automation", n.era_automation_override.name().into(), o.era_automation_override.name().into()),
        ("consolidate ortho ins payments", n.ortho_ins_pay_consolidate.name().into(), o.ortho_ins_pay_consolidate.name().into()),
        ("carrier group", n.carrier_group_name.to_string(), o.carrier_group_name.to_string()),
        ("is hidden", tf(n.is_hidden), tf(o.is_hidden)),
        ("is trusted", trusted_text(n.trusted_etrans_flags), trusted_text(o.trusted_etrans_flags)),
        ("is CDA", tf(n.is_cda), tf(o.is_cda)),
        ("text back color", color_text(n.appt_text_back_color, false), color_text(o.appt_text_back_color, false)),
        ("import benefit coinsurance inverted", tf(n.is_coinsurance_inverted), tf(o.is_coinsurance_inverted)),
    ] {
        if ov != nv {
            s += &format!("Carrier {} changed from '{}' to '{}'\r\n", col, ov, nv);
        }
    }
    s
}

impl PlanEdit {
    /// The co-pay box's label (GetFilteredCopayFeeSched).
    /// The benefits shown and the list they're compared with on Save.
    pub fn set_benefits(&mut self, list: Vec<Benefit>) {
        self.benefits_old = list.clone();
        self.benefits = list;
    }

    /// The plan's carrier when the window opened (_carrierNumOrig).
    pub fn original_carrier(&self) -> i64 {
        self.carrier_num_orig
    }

    pub fn copay_label(&self) -> &'static str {
        if self.plan_type == PT_FIXED {
            "Fixed Benefit Amounts"
        } else {
            "Patient Co-pay Amounts"
        }
    }
    /// IsFixedBenefitMismatch.
    fn fixed_mismatch(&self, f: &FeeSched) -> bool {
        (self.plan_type == PT_FIXED) != (f.fee_sched_type == FeeScheduleType::FixedBenefit)
    }
    /// The co-pay box's list: co-pay and fixed benefit schedules that match the plan type.
    pub fn copay_list(&self) -> Vec<&FeeSched> {
        self.lists
            .fee_scheds
            .iter()
            .filter(|f| !f.is_hidden && (f.fee_sched_type == FeeScheduleType::CoPay || f.fee_sched_type == FeeScheduleType::FixedBenefit) && !self.fixed_mismatch(f))
            .collect()
    }
    /// The blue book box shows only with the Blue Book setting and a category percentage plan.
    pub fn blue_book_visible(&self) -> bool {
        self.blue_book && self.plan.plan_type.is_empty()
    }
    /// SetAllowedFeeScheduleControls: (out of network enabled, manual blue book enabled).
    pub fn allowed_enabled(&self) -> (bool, bool) {
        let bb = self.plan.is_blue_book_enabled && self.blue_book_visible();
        (!bb && self.can_edit, bb && self.can_edit)
    }
    /// comboFeeSched_SelectionChangeCommitted: picking a schedule clears Use Blue Book on a category percentage plan,
    /// picking none sets it (whether or not the box shows).
    pub fn fee_sched_picked(&mut self, num: i64) {
        self.plan.fee_sched = num;
        if self.plan.plan_type.is_empty() {
            self.plan.is_blue_book_enabled = num == 0;
        }
    }
    /// What comboPlanType_SelectionChangeCommitted asks first, if anything.
    pub fn plan_type_question(&self, item: usize) -> Option<&'static str> {
        let pct = self.plan.plan_type.is_empty() || self.plan.plan_type == "p";
        if pct && (item == PT_FLAT || item == PT_CAPITATION) {
            Some("This will clear all percentages. Continue?")
        } else if item == PT_FIXED {
            Some("This will set all percentages to 100%. Continue?")
        } else {
            None
        }
    }
    /// The plan type change after any OK.
    pub fn set_plan_type(&mut self, item: usize) {
        let pct = self.plan.plan_type.is_empty() || self.plan.plan_type == "p";
        if pct && (item == PT_FLAT || item == PT_CAPITATION) {
            self.benefits.retain(|b| b.benefit_type != InsBenefitType::CoInsurance);
        } else if item == PT_FIXED {
            for b in self.benefits.iter_mut().filter(|b| b.benefit_type == InsBenefitType::CoInsurance) {
                b.percent = 100;
            }
        }
        self.plan_type = item;
        self.plan.plan_type = match item {
            PT_CATEGORY => "",
            PT_FLAT => "f",
            PT_CAPITATION => "c",
            _ => "p",
        }
        .into();
        if self.default_ucr {
            self.plan.claims_use_ucr = self.plan.plan_type.is_empty();
        }
    }
    /// FillCarrier: the boxes from a carrier.
    pub fn fill_carrier(&mut self, c: Carrier) {
        self.car = CarrierForm::of(&c);
        self.carrier = c;
    }
    /// FillBenefits: Pat, Level, Type, Category, %, Amt, Time Period, Quantity.
    pub fn benefit_rows(&self) -> Vec<Vec<String>> {
        self.benefits
            .iter()
            .map(|b| {
                let quantity = if b.quantity == 0 {
                    String::new()
                } else if b.quantity_qualifier == BenefitQuantity::NumberOfServices && matches!(b.time_period, BenefitTimePeriod::ServiceYear | BenefitTimePeriod::CalendarYear) {
                    format!("{} times per year ", b.quantity)
                } else if b.quantity_qualifier == BenefitQuantity::NumberOfServices && b.time_period == BenefitTimePeriod::NumberInLast12Months {
                    format!("{} times in the last 12 months ", b.quantity)
                } else {
                    format!("{} {}", b.quantity, b.quantity_qualifier.name())
                };
                vec![
                    if b.pat_plan_num == 0 { String::new() } else { "X".into() },
                    if b.coverage_level == BenefitCoverageLevel::None { String::new() } else { b.coverage_level.name().into() },
                    benefit_type_text(b, true),
                    self.lists.category(b),
                    if b.percent == -1 { String::new() } else { b.percent.to_string() },
                    if b.monetary_amt == -1.0 { String::new() } else { n0(b.monetary_amt) },
                    if b.time_period == BenefitTimePeriod::None { String::new() } else { b.time_period.name().into() },
                    quantity,
                ]
            })
            .collect()
    }
}

fn benefit_type_text(b: &Benefit, waiting: bool) -> String {
    if b.benefit_type == InsBenefitType::CoInsurance && b.percent != -1 {
        "%".into()
    } else if waiting && b.benefit_type == InsBenefitType::WaitingPeriod {
        "Waiting Period".into()
    } else if is_frequency_limitation(b, false) {
        "Frequency".into()
    } else {
        b.benefit_type.name().into()
    }
}

/// The benefits window (FormInsBenefits) in its full list view.
#[derive(Clone, Debug, Default)]
pub struct BenefitsEdit {
    pub list: Vec<Benefit>,
    pub calendar: bool,
    pub month: String,
    plan_num: i64,
}

impl BenefitsEdit {
    /// FillGridBenefits: Pat, Level, Type, Category, %, Amt, Time Period, Quantity, Treat Area.
    pub fn rows(&self, lists: &PlanLists) -> Vec<Vec<String>> {
        self.list
            .iter()
            .map(|b| {
                vec![
                    if b.pat_plan_num == 0 { String::new() } else { "X".into() },
                    if b.coverage_level == BenefitCoverageLevel::None { String::new() } else { b.coverage_level.name().into() },
                    benefit_type_text(b, false),
                    lists.category(b),
                    if b.percent == -1 { String::new() } else { b.percent.to_string() },
                    display_amt(b.monetary_amt),
                    if b.time_period == BenefitTimePeriod::None { String::new() } else { b.time_period.name().into() },
                    if b.quantity > 0 { format!("{} {}", b.quantity, b.quantity_qualifier.name()) } else { String::new() },
                    if b.treat_area == TreatmentArea::None { String::new() } else { b.treat_area.name().into() },
                ]
            })
            .collect()
    }
    /// checkCalendarYear_Click.
    pub fn set_calendar(&mut self, calendar: bool) {
        self.calendar = calendar;
        let (from, to) = if calendar { (BenefitTimePeriod::ServiceYear, BenefitTimePeriod::CalendarYear) } else { (BenefitTimePeriod::CalendarYear, BenefitTimePeriod::ServiceYear) };
        if calendar {
            self.month.clear();
        }
        for b in self.list.iter_mut().filter(|b| b.time_period == from) {
            b.time_period = to;
        }
    }
    /// butAddBenefit_Click: the new benefit FormBenefitEdit starts with.
    pub fn new_benefit(&self, lists: &PlanLists) -> Benefit {
        Benefit {
            plan_num: self.plan_num,
            time_period: if self.calendar { BenefitTimePeriod::CalendarYear } else { BenefitTimePeriod::ServiceYear },
            cov_cat_num: lists.cov_cats.iter().find(|c| !c.is_hidden).map_or(0, |c| c.cov_cat_num),
            benefit_type: InsBenefitType::CoInsurance,
            percent: -1,
            monetary_amt: -1.0,
            ..Default::default()
        }
    }
}

/// The benefit window (FormBenefitEdit).
#[derive(Clone, Debug, Default)]
pub struct BenefitForm {
    pub benefit: Benefit,
    pub is_new: bool,
    /// The grid row it came from.
    pub index: Option<usize>,
    pub pat: bool,
    /// 0 is None; only shown categories are offered, so a hidden category opens as None.
    pub cov_cat: i64,
    pub proc_code: String,
    pub code_group: i64,
    pub benefit_type: InsBenefitType,
    pub percent: String,
    pub amount: String,
    pub time_period: BenefitTimePeriod,
    pub quantity: String,
    pub qualifier: BenefitQuantity,
    pub coverage: BenefitCoverageLevel,
    pub treat_area: TreatmentArea,
}

impl BenefitForm {
    pub fn open(b: Benefit, is_new: bool, index: Option<usize>, lists: &PlanLists) -> Self {
        BenefitForm {
            pat: b.pat_plan_num != 0,
            cov_cat: if lists.cov_cats.iter().any(|c| !c.is_hidden && c.cov_cat_num == b.cov_cat_num) { b.cov_cat_num } else { 0 },
            proc_code: lists.proc_code(b.code_num),
            code_group: b.code_group_num,
            benefit_type: b.benefit_type,
            percent: if b.percent == -1 { String::new() } else { b.percent.to_string() },
            amount: display_amt(b.monetary_amt),
            time_period: b.time_period,
            quantity: b.quantity.to_string(),
            qualifier: b.quantity_qualifier,
            coverage: b.coverage_level,
            treat_area: b.treat_area,
            benefit: b,
            is_new,
            index,
        }
    }
}

impl Session {
    fn plan_lists(&mut self) -> Result<PlanLists> {
        let fee_scheds = self.db.select::<FeeSched>("ORDER BY ItemOrder", ())?;
        let claim_forms = self.db.select::<ClaimForm>("ORDER BY ClaimFormNum", ())?.into_iter().map(|c| (c.claim_form_num, c.description.clone(), c.is_hidden)).collect::<Vec<_>>();
        let filing_codes = self.db.select::<InsFilingCode>("ORDER BY ItemOrder", ())?;
        let filing_subtypes = self.db.select::<InsFilingCodeSubtype>("ORDER BY InsFilingCodeSubtypeNum", ())?;
        let billing_types = self.db.select::<Def>("WHERE Category=? AND IsHidden=0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let cov_cats = self.db.select::<CovCat>("ORDER BY CovOrder", ())?;
        let code_groups = self.db.select::<CodeGroup>("ORDER BY ItemOrder", ())?;
        Ok(PlanLists {
            fee_scheds,
            claim_forms: claim_forms.into_iter().map(|(n, d, h)| (n, if h { format!("{} (hidden)", d) } else { d }, h)).map(|(n, d, _)| (n, d)).collect(),
            filing_codes,
            filing_subtypes,
            billing_types,
            cov_cats,
            code_groups,
            codes: HashMap::new(),
        })
    }

    /// Opens the plan window for a plan from the plans list (FormInsPlans double click, FormInsPlan_Load with no
    /// subscriber).
    pub fn ins_plan_open(&mut self, plan_num: i64) -> Result<PlanEdit> {
        let Some(plan) = self.db.select_one::<InsPlan>(plan_num)? else {
            return fail("Insurance plan selected no longer exists.");
        };
        let mut lists = self.plan_lists()?;
        // The claim form list hides hidden forms other than the plan's and the default.
        let default_form: i64 = self.db.pref("DefaultClaimForm")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let hidden: Vec<i64> = self.db.select::<ClaimForm>("WHERE IsHidden=1", ())?.into_iter().map(|c| c.claim_form_num).collect();
        lists.claim_forms.retain(|(n, _)| !hidden.contains(n) || *n == plan.claim_form_num || *n == default_form);
        let mut benefits = self.db.select::<Benefit>("WHERE PlanNum=?", (plan_num,))?;
        for b in &benefits {
            if b.code_num != 0 && !lists.codes.contains_key(&b.code_num) {
                if let Some(c) = self.db.select_one::<ProcedureCode>(b.code_num)? {
                    lists.codes.insert(c.code_num, c);
                }
            }
        }
        // Benefits.GetForPlanOrPatPlan sorts them; the window keeps that order as the old list.
        lists.sort(&mut benefits);
        let benefits_old = benefits.clone();
        let employer = self.db.select_one::<Employer>(plan.employer_num)?.map(|e| e.emp_name).unwrap_or_default();
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.unwrap_or_default();
        let linked = self.db.rows("SELECT COUNT(InsSubNum) FROM inssub WHERE PlanNum=?", (plan_num,))?[0][0].as_i64();
        let linked_names = if linked > 10000 {
            vec![]
        } else {
            self.db
                .rows_text(&format!("SELECT CONCAT(CONCAT(LName,', '),FName) FROM inssub LEFT JOIN patient ON patient.PatNum=inssub.Subscriber WHERE inssub.PlanNum={} AND inssub.InsSubNum !=-1  ORDER BY LName,FName", plan_num))?
                .into_iter()
                .map(|r| r[0].as_str())
                .collect()
        };
        let verified = self.db.select::<InsVerify>("WHERE FKey=? AND VerifyType=?", (plan_num, VerifyTypes::InsuranceBenefit.0))?;
        let date_verified = verified.first().filter(|v| v.date_last_verified.year() > 1880).map_or(String::new(), |v| crate::format::short_date(v.date_last_verified));
        let yes = |s: &mut Session, n: &str| -> Result<bool> { Ok(s.db.pref(n)?.as_deref() == Some("1")) };
        let ortho_enabled = yes(self, "OrthoEnabled")?;
        let ortho_proc = if plan.ortho_auto_proc_code_num_override != 0 {
            self.db.select_one::<ProcedureCode>(plan.ortho_auto_proc_code_num_override)?.map(|c| c.proc_code).unwrap_or_default()
        } else {
            let def: i64 = self.db.pref("OrthoAutoProcCodeNum")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            format!("{} (Default)", self.db.select_one::<ProcedureCode>(def)?.map(|c| c.proc_code).unwrap_or_default())
        };
        let plan_type = match plan.plan_type.as_str() {
            "" => PT_CATEGORY,
            "f" => PT_FLAT,
            "c" => PT_CAPITATION,
            "p" if lists.fee_scheds.iter().any(|f| f.fee_sched_num == plan.copay_fee_sched && f.fee_sched_type == FeeScheduleType::FixedBenefit) => PT_FIXED,
            _ => PT_PPO,
        };
        let can_edit = self.has_permission(EnumPermType::InsPlanEdit)?;
        let can_carrier = can_edit && self.has_permission(EnumPermType::CarrierEdit)?;
        let can_carrier_create = self.has_permission(EnumPermType::CarrierCreate)?;
        let mut e = PlanEdit {
            original: plan.clone(),
            carrier_num_orig: plan.carrier_num,
            employer: employer.clone(),
            employer_orig: employer,
            plan_type,
            per_visit_pat: f2(plan.per_visit_pat_amount),
            per_visit_ins: f2(plan.per_visit_ins_amount),
            benefits,
            benefits_old,
            linked,
            linked_names,
            date_verified,
            can_edit,
            can_carrier,
            can_carrier_create,
            show_medical: yes(self, "ShowFeatureMedicalInsurance")?,
            show_bin: yes(self, "ShowFeatureEhr")?,
            ortho_enabled,
            hide_capitation: yes(self, "EasyHideCapitation")?,
            blue_book: self.db.pref("AllowedFeeSchedsAutomate")?.as_deref() == Some("2"),
            default_ucr: yes(self, "InsDefaultShowUCRonClaims")?,
            ortho_proc,
            ortho_fee: if ortho_enabled { net_double(plan.ortho_auto_fee_billed) } else { String::new() },
            plan,
            lists,
            ..Default::default()
        };
        // Capitation is not offered when hidden; such a plan opens with no type picked and keeps "c".
        if e.hide_capitation && e.plan_type == PT_CAPITATION {
            e.plan_type = usize::MAX;
        }
        // comboClaimForm: the default claim form when the plan's isn't listed (always for new plans).
        if !e.lists.claim_forms.iter().any(|(n, _)| *n == e.plan.claim_form_num) && e.lists.claim_forms.iter().any(|(n, _)| *n == default_form) {
            e.plan.claim_form_num = default_form;
        }
        e.fill_carrier(carrier);
        Ok(e)
    }

    /// Carriers for the Pick From List button (FormCarriers in select mode): number and name, by name.
    pub fn ins_plan_carrier_choices(&mut self) -> Result<Vec<(i64, String)>> {
        Ok(self.db.select::<Carrier>("WHERE IsHidden=0 ORDER BY CarrierName", ())?.into_iter().map(|c| (c.carrier_num, c.carrier_name)).collect())
    }

    /// Pick From List: FillCarrier with the carrier picked.
    pub fn ins_plan_pick_carrier(&mut self, e: &mut PlanEdit, carrier_num: i64) -> Result<()> {
        let c = self.db.select_one::<Carrier>(carrier_num)?.unwrap_or_default();
        e.fill_carrier(c);
        Ok(())
    }

    /// The payors using an electronic ID (ElectIDs.GetDescripts), with "multiple payors use this ID" first when more
    /// than one.
    pub fn ins_plan_payors(&mut self, elect_id: &str) -> Result<Vec<String>> {
        if elect_id.is_empty() {
            return Ok(vec![]);
        }
        let mut names: Vec<String> = self.db.select::<ElectID>("WHERE PayorID=?", (elect_id.to_string(),))?.into_iter().map(|e| e.carrier_name).collect();
        if names.len() > 1 {
            names.insert(0, "multiple payors use this ID".into());
        }
        Ok(names)
    }

    /// textElectID_Validating: false asks "Electronic ID not found. Continue anyway?".
    pub fn ins_plan_elect_id_known(&mut self, elect_id: &str) -> Result<bool> {
        if elect_id.is_empty() || !self.ins_plan_payors(elect_id)?.is_empty() {
            return Ok(true);
        }
        Ok(!self.db.rows("SELECT COUNT(*) FROM carrier WHERE ElectID=?", (elect_id.to_string(),))?[0][0].as_i64() == 0)
    }

    /// Employers.GetEmployerNum, for the other windows that add plans and patients.
    pub(crate) fn employer_num_pub(&mut self, name: &str) -> Result<i64> {
        self.employer_num(name)
    }

    /// InsPlans.Update with the old plan: the changed columns and their edit log entries.
    pub(crate) fn ins_plan_update_logged(&mut self, new: &InsPlan, old: &InsPlan) -> Result<()> {
        self.db.update(new, old)?;
        let descript = format!("{} - {}", new.group_num, new.group_name);
        for ((field, nv), (_, ov)) in plan_fields(new).iter().zip(&plan_fields(old)) {
            if nv != ov {
                self.ins_edit_log(field, ov, nv, InsEditLogType::InsPlan, new.plan_num, 0, &descript)?;
            }
        }
        Ok(())
    }

    /// InsEditLogs.MakeLogEntry with its values, for the other windows that add plans.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ins_edit_log_pub(&mut self, field: &str, old: &str, new: &str, log_type: InsEditLogType, f_key: i64, parent: i64, descript: &str) -> Result<()> {
        self.ins_edit_log(field, old, new, log_type, f_key, parent, descript)
    }

    /// Benefits.GetCategoryString, for the other windows that add benefits.
    pub(crate) fn benefit_category_pub(&mut self, b: &Benefit) -> Result<String> {
        Ok(self.plan_lists()?.category(b))
    }

    /// Employers.GetEmployerNum: the employer with this name, added (with its edit log entry and signal) if new.
    fn employer_num(&mut self, name: &str) -> Result<i64> {
        if name.is_empty() {
            return Ok(0);
        }
        if let Some(r) = self.db.rows("SELECT EmployerNum FROM employer WHERE EmpName = ?", (name.to_string(),))?.first() {
            return Ok(r[0].as_i64());
        }
        // Employers.Insert logs before the row exists, so the entry carries key 0.
        self.ins_edit_log("EmployerNum", "NEW", "0", InsEditLogType::Employer, 0, 0, name)?;
        let mut emp = Employer { emp_name: name.into(), ..Default::default() };
        self.db.insert(&mut emp)?;
        ins_signal(self, InvalidType::Employers)?;
        Ok(emp.employer_num)
    }

    /// Carriers.GetIdentical: a carrier matching the boxes, preferring the one the window had, or a new one.
    fn carrier_identical(&mut self, f: &CarrierForm, old: &Carrier) -> Result<Carrier> {
        let mut c = Carrier {
            carrier_name: f.name.clone(),
            phone: f.phone.clone(),
            address: f.address.clone(),
            address2: f.address2.clone(),
            city: f.city.clone(),
            state: f.state.clone(),
            zip: f.zip.clone(),
            elect_id: f.elect_id.clone(),
            no_send_elect: f.no_send,
            appt_text_back_color: 0,
            ..Default::default()
        };
        if f.name.is_empty() {
            return Ok(Carrier::default());
        }
        let rows = self.db.rows(
            &format!(
                "SELECT CarrierNum,Phone FROM carrier WHERE CarrierName = ? AND Address = ? AND Address2 = ? AND City = ? AND State LIKE ? AND Zip = ? AND ElectID = ? AND NoSendElect = ? ORDER BY (CASE WHEN CarrierNum={} THEN 0 ELSE 1 END)",
                old.carrier_num
            ),
            (f.name.clone(), f.address.clone(), f.address2.clone(), f.city.clone(), f.state.clone(), f.zip.clone(), f.elect_id.clone(), f.no_send.0),
        )?;
        let digits = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
        for r in &rows {
            if digits(&r[1].as_str()) == digits(&f.phone) {
                c.carrier_num = r[0].as_i64();
                return Ok(c);
            }
        }
        c.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut c)?;
        // Carriers.Insert logs the new carrier against the old one when the old one had a key.
        let descript = format!("{} - {}", c.carrier_num, c.carrier_name);
        if old.carrier_num != 0 {
            let (nf, of) = (carrier_fields(&c, false), carrier_fields(old, false));
            for ((field, nv), (_, ov)) in nf.iter().zip(&of) {
                let nv = if *field == "ApptTextBackColor" { "Color [Empty]".to_string() } else { nv.clone() };
                if nv != *ov {
                    self.ins_edit_log(field, ov, &nv, InsEditLogType::Carrier, c.carrier_num, 0, &descript)?;
                }
            }
        } else {
            self.ins_edit_log("CarrierNum", "NEW", &c.carrier_num.to_string(), InsEditLogType::Carrier, c.carrier_num, 0, &descript)?;
        }
        // GetIdentical with the window's carrier: the split entry.
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::CarrierCreate, 0, &split_message(&c, old), 0)?;
        Ok(c)
    }

    /// Save (butSave_Click for a plan from the plans list). `yes` holds the questions already answered Yes/OK.
    pub fn ins_plan_save(&mut self, e: &mut PlanEdit, yes: &[PlanAsk]) -> Result<PlanSave> {
        let ask = |k: PlanAsk, text: String| -> Option<PlanSave> { if yes.contains(&k) { None } else { Some(PlanSave::Ask(k, text)) } };
        // radioCreateNew is checked; with no other subscribers 24.3 makes sure the plan still exists.
        if e.linked == 0 && self.db.select_one::<InsPlan>(e.plan.plan_num)?.is_none() {
            return fail("The selected insurance plan was removed by another user and no longer exists.  Open insurance plan again to edit.");
        }
        // DoShowBluebookDeletionMsgBox.
        if e.blue_book && e.original.plan_type.is_empty() && ((e.original.is_blue_book_enabled && !e.plan.is_blue_book_enabled) || !e.plan.plan_type.is_empty()) {
            if let Some(q) = ask(PlanAsk::BlueBook, "Changing a plan's PlanType from Category Percentage to another type or having 'Use Blue Book' not checked will make the plan ineligible for Blue Book estimates and will delete all Blue Book data for the plan. Would you like to continue?".into()) {
                return Ok(q);
            }
        }
        if !e.lists.filing_codes.iter().any(|f| f.ins_filing_code_num == e.plan.filing_code) {
            e.plan.filing_code = 0;
        }
        let sub = e.plan.filing_code_subtype;
        e.plan.filing_code_subtype = if e.lists.subtypes(e.plan.filing_code).iter().any(|s| s.ins_filing_code_subtype_num == sub) { sub } else { 0 };
        // FillPlanCurFromForm.
        if e.car.name.is_empty() {
            return fail("Carrier not allowed to be blank.");
        }
        let pat = parse_amount(&e.per_visit_pat).filter(|v| (0.0..=100000000.0).contains(v));
        let Some(pat) = pat else {
            return fail("Please enter a valid amount for 'Patient Copay' in the 'Other Ins Info' tab.");
        };
        let ins = parse_amount(&e.per_visit_ins).filter(|v| (0.0..=100000000.0).contains(v));
        let Some(ins) = ins else {
            return fail("Please enter a valid amount for 'Insurance' in the 'Other Ins Info' tab.");
        };
        // GetEmployerNum.
        if e.plan.employer_num == 0 {
            if !e.employer.is_empty() {
                let name = e.employer.clone();
                e.plan.employer_num = self.employer_num(&name)?;
            }
        } else if e.employer.is_empty() {
            e.plan.employer_num = 0;
        } else if e.employer != e.employer_orig {
            let name = e.employer.clone();
            e.plan.employer_num = self.employer_num(&name)?;
        }
        if !e.show_bin {
            // The BIN box is hidden but still holds the plan's value.
        }
        if e.can_edit {
            if e.carrier.carrier_num == e.carrier_num_orig && e.car.same(&e.carrier) {
                let Some(db) = self.db.select_one::<InsPlan>(e.plan.plan_num)? else {
                    return fail("Insurance plan has been combined or deleted since the window was opened.  Please press Cancel to continue and refresh the list of insurance plans.");
                };
                e.carrier = self.db.select_one::<Carrier>(db.carrier_num)?.unwrap_or_default();
                e.original.carrier_num = e.carrier.carrier_num;
            } else {
                let old = e.carrier.clone();
                let f = e.car.clone();
                e.carrier = self.carrier_identical(&f, &old)?;
            }
            e.plan.carrier_num = e.carrier.carrier_num;
        } else {
            let db = self.db.select_one::<InsPlan>(e.plan.plan_num)?.unwrap_or_default();
            e.carrier = self.db.select_one::<Carrier>(db.carrier_num)?.unwrap_or_default();
            e.original.carrier_num = e.carrier.carrier_num;
            e.plan.carrier_num = e.carrier.carrier_num;
        }
        let std_list: Vec<i64> = e.lists.fee_list(FeeScheduleType::Normal).iter().map(|f| f.fee_sched_num).collect();
        if e.plan.fee_sched != 0 && !std_list.contains(&e.plan.fee_sched) {
            if let Some(q) = ask(PlanAsk::HiddenFee, "The selected Fee Schedule has been hidden. Are you sure you want to continue?".into()) {
                return Ok(q);
            }
            e.plan.fee_sched = e.original.fee_sched;
        }
        let copay_list: Vec<i64> = e.copay_list().iter().map(|f| f.fee_sched_num).collect();
        if e.plan.copay_fee_sched == 0 {
            if e.plan_type == PT_FIXED {
                return fail("Fixed Benefit insurance plans require a Fixed Benefit Amounts fee schedule to be selected.");
            }
        } else if !copay_list.contains(&e.plan.copay_fee_sched) {
            let sched = e.lists.fee_scheds.iter().find(|f| f.fee_sched_num == e.plan.copay_fee_sched).cloned();
            if sched.is_some_and(|f| e.fixed_mismatch(&f)) {
                return fail(format!("PPO Fixed Benefits Fee Schedules can only be assigned to PPO Fixed Benefits plan types. Please make a valid selection from {}", e.copay_label()));
            }
            if let Some(q) = ask(PlanAsk::HiddenCopay, format!("The selected {} fee schedule has been hidden. Are you sure you want to continue?", e.copay_label())) {
                return Ok(q);
            }
            e.plan.copay_fee_sched = e.original.copay_fee_sched;
        }
        let (out_enabled, manual_enabled) = e.allowed_enabled();
        let out_list: Vec<i64> = e.lists.fee_list(FeeScheduleType::OutNetwork).iter().map(|f| f.fee_sched_num).collect();
        if e.plan.allowed_fee_sched != 0 && !out_list.contains(&e.plan.allowed_fee_sched) {
            if out_enabled {
                if let Some(q) = ask(PlanAsk::HiddenOutNet, "The selected Out Of Network fee schedule has been hidden. Are you sure you want to continue?".into()) {
                    return Ok(q);
                }
            }
            e.plan.allowed_fee_sched = e.original.allowed_fee_sched;
        }
        let manual_list: Vec<i64> = e.lists.fee_list(FeeScheduleType::ManualBlueBook).iter().map(|f| f.fee_sched_num).collect();
        if e.plan.manual_fee_sched_num != 0 && !manual_list.contains(&e.plan.manual_fee_sched_num) {
            if manual_enabled {
                if let Some(q) = ask(PlanAsk::HiddenManual, "The selected Manual Blue book fee schedule has been hidden. Are you sure you want to continue?".into()) {
                    return Ok(q);
                }
            }
            e.plan.manual_fee_sched_num = e.original.manual_fee_sched_num;
        }
        // The ortho boxes; with ortho off the tab is gone and its fields save as zero (the override code stays).
        if e.ortho_enabled {
            if e.plan.ortho_type != OrthoClaimType::InitialPlusPeriodic {
                e.plan.ortho_auto_claim_days_wait = 0;
            }
            e.plan.ortho_auto_fee_billed = parse_amount(&e.ortho_fee).unwrap_or(0.0);
        } else {
            e.plan.ortho_type = OrthoClaimType(0);
            e.plan.ortho_auto_proc_freq = OrthoAutoProcFrequency(0);
            e.plan.ortho_auto_claim_days_wait = 0;
            e.plan.ortho_auto_fee_billed = 0.0;
        }
        e.plan.per_visit_pat_amount = pat;
        e.plan.per_visit_ins_amount = ins;
        // Region 1: received claims when the carrier name changes.
        let name_of = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Carrier>(n)?.map(|c| c.carrier_name).unwrap_or_default()) };
        if e.plan.carrier_num != e.original.carrier_num && name_of(self, e.original.carrier_num)? != name_of(self, e.plan.carrier_num)? {
            let n = self.db.rows("SELECT COUNT(*) FROM claim WHERE claim.ClaimStatus='R' AND claim.PlanNum=?", (e.original.plan_num,))?[0][0].as_i64();
            if n != 0 {
                if let Some(q) = ask(
                    PlanAsk::ReceivedClaims,
                    format!("There are {} received claims for this insurance plan that will have the carrier changed.  You should NOT do this if the patient is changing insurance.  Use the Drop button instead.  Continue?", n),
                ) {
                    return Ok(q);
                }
            }
        }
        let user = self.user.clone();
        if let Some((subscriber, text)) = e.assign_log.take() {
            let carrier = self.db.select_one::<Carrier>(e.plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
            security_log::write(&mut self.db, &user, EnumPermType::InsPlanChangeAssign, subscriber, &format!("{text}{carrier}"), 0)?;
        }
        // Regions 9 and 10 with other subscribers: InsPlans.Insert gives the changed plan a new key; the benefits are
        // copied to it and the substitution links too.
        if e.can_edit && e.insert_copy && !are_equal_value(&e.plan, &e.original) {
            let old_num = e.plan.plan_num;
            e.plan.plan_num = 0;
            e.plan.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut e.plan)?;
            let descript = format!("{} - {}", e.plan.group_num, e.plan.group_name);
            self.ins_edit_log("PlanNum", "NEW", &e.plan.plan_num.to_string(), InsEditLogType::InsPlan, e.plan.plan_num, 0, &descript)?;
            if self.db.select::<InsVerify>("WHERE FKey = ? AND VerifyType = ?", (e.plan.plan_num, VerifyTypes::InsuranceBenefit.0))?.is_empty() {
                self.db.insert(&mut InsVerify { verify_type: VerifyTypes::InsuranceBenefit, f_key: e.plan.plan_num, ..Default::default() })?;
            }
            e.benefits_old.clear();
            let new_num = e.plan.plan_num;
            for b in e.benefits.iter_mut().filter(|b| b.plan_num > 0) {
                b.plan_num = new_num;
                b.benefit_num = 0;
            }
            for mut l in self.db.select::<SubstitutionLink>("WHERE PlanNum = ?", (old_num,))? {
                l.substitution_link_num = 0;
                l.plan_num = new_num;
                self.db.insert(&mut l)?;
            }
        } else if e.can_edit && !are_equal_value(&e.plan, &e.original) {
            // Region 4 (and 6, 8, 10 updating): InsPlans.Update with its edit log.
            let db = self.db.select_one::<InsPlan>(e.plan.plan_num)?.unwrap_or_default();
            self.db.update(&e.plan, &db)?;
            let descript = format!("{} - {}", e.plan.group_num, e.plan.group_name);
            for ((field, nv), (_, ov)) in plan_fields(&e.plan).iter().zip(&plan_fields(&db)) {
                if nv != ov {
                    self.ins_edit_log(field, ov, nv, InsEditLogType::InsPlan, e.plan.plan_num, 0, &descript)?;
                }
            }
        }
        // Benefits.UpdateList.
        let (old, new) = (e.benefits_old.clone(), e.benefits.clone());
        for o in &old {
            let Some(n) = new.iter().find(|n| n.benefit_num != 0 && n.benefit_num == o.benefit_num) else {
                self.db.execute(&format!("DELETE FROM benefit WHERE BenefitNum ={}", o.benefit_num), ())?;
                let descript = e.lists.category(o);
                for (field, v) in benefit_fields(o) {
                    self.ins_edit_log(field, &v, "DELETED", InsEditLogType::Benefit, o.benefit_num, o.plan_num, &descript)?;
                }
                continue;
            };
            if benefit_fields(n) != benefit_fields(o) {
                self.db.update(n, o)?;
                let descript = e.lists.category(n);
                for ((field, nv), (_, ov)) in benefit_fields(n).iter().zip(&benefit_fields(o)) {
                    if nv != ov {
                        self.ins_edit_log(field, ov, nv, InsEditLogType::Benefit, n.benefit_num, n.plan_num, &descript)?;
                    }
                }
            }
        }
        for n in e.benefits.iter_mut().filter(|b| b.benefit_num == 0) {
            self.db.insert(n)?;
            // 24.3 has no ToothRange; its insert leaves the column NULL (when the database has it at all).
            if self.db.has_column("benefit", "ToothRange") {
                self.db.execute("UPDATE benefit SET ToothRange=NULL WHERE BenefitNum=?", (n.benefit_num,))?;
            }
            if n.plan_num != 0 {
                let descript = e.lists.category(n);
                self.ins_edit_log("BenefitNum", "NEW", &n.benefit_num.to_string(), InsEditLogType::Benefit, n.benefit_num, n.plan_num, &descript)?;
            }
        }
        // Carrier audit entries.
        let orig_c = self.db.select_one::<Carrier>(e.original.carrier_num)?.unwrap_or_default();
        let new_c = self.db.select_one::<Carrier>(e.plan.carrier_num)?.unwrap_or_default();
        if e.plan.carrier_num != e.original.carrier_num {
            if orig_c.carrier_name != new_c.carrier_name {
                let blank = |s: &str| if s.is_empty() { "blank".to_string() } else { s.to_string() };
                let text = format!("Carrier name changed in Edit Insurance Plan window from {} to {}", blank(&orig_c.carrier_name), blank(&new_c.carrier_name));
                security_log::write_full(&mut self.db, &user, EnumPermType::InsPlanChangeCarrierName, e.pat_num, &text, e.plan.plan_num, e.original.sec_date_t_edit)?;
            }
            let text = if self.db.select_one::<Carrier>(e.original.carrier_num)?.is_none() { carrier_change_message_from_none(&new_c) } else { carrier_change_message(&new_c, &orig_c) };
            security_log::write(&mut self.db, &user, EnumPermType::CarrierEdit, 0, &text, 0)?;
        }
        if e.original.fee_sched != 0 && e.original.fee_sched != e.plan.fee_sched {
            let text = format!(
                "The fee schedule associated with insurance plan number {} for the carrier {} was changed from {} to {}",
                e.plan.plan_num,
                new_c.carrier_name,
                e.lists.fee_desc(e.original.fee_sched),
                e.lists.fee_desc(e.plan.fee_sched)
            );
            security_log::write_full(&mut self.db, &user, EnumPermType::InsPlanEdit, e.pat_num, &text, e.plan.plan_num, e.original.sec_date_t_edit)?;
        }
        if crud_differs(&e.original, &e.plan) {
            let text = format!("Insurance plan {} for the carrier {} has changed.", e.plan.plan_num, new_c.carrier_name);
            security_log::write_full(&mut self.db, &user, EnumPermType::InsPlanEdit, e.pat_num, &text, e.plan.plan_num, e.original.sec_date_t_edit)?;
        }
        if !e.plan.plan_type.is_empty() || !e.plan.is_blue_book_enabled {
            self.db.execute(&format!("DELETE FROM insbluebook WHERE insbluebook.PlanNum IN ({})", e.plan.plan_num), ())?;
        } else {
            self.db.execute("UPDATE insbluebook SET insbluebook.GroupNum=?,insbluebook.CarrierNum=? WHERE insbluebook.PlanNum=?", (e.plan.group_num.clone(), e.plan.carrier_num, e.plan.plan_num))?;
        }
        Ok(PlanSave::Saved)
    }

    /// Opens the benefits window (FormInsBenefits_Load, FillCalendarYear) on the plan window's benefits.
    pub fn ins_benefits_open(&mut self, e: &PlanEdit) -> BenefitsEdit {
        let mut list = e.benefits.clone();
        let calendar = e.plan.month_renew == 0;
        let (from, to) = if calendar { (BenefitTimePeriod::ServiceYear, BenefitTimePeriod::CalendarYear) } else { (BenefitTimePeriod::CalendarYear, BenefitTimePeriod::ServiceYear) };
        // 24.3 counts the benefits to convert but changes that many from the top of the list.
        let n = list.iter().filter(|b| b.time_period == from).count();
        for b in list.iter_mut().take(n) {
            b.time_period = to;
        }
        BenefitsEdit { list, calendar, month: if calendar { String::new() } else { e.plan.month_renew.to_string() }, plan_num: e.plan.plan_num }
    }

    /// The benefits window's Save: the list and the benefit year back to the plan window.
    pub fn ins_benefits_save(&mut self, e: &mut PlanEdit, b: &BenefitsEdit) -> Result<()> {
        if !b.calendar && b.month.is_empty() {
            return fail("Please enter a starting month for the benefit year.");
        }
        let mixed = b.list.iter().any(|x| (x.time_period == BenefitTimePeriod::CalendarYear && !b.calendar) || (x.time_period == BenefitTimePeriod::ServiceYear && b.calendar));
        if mixed {
            return fail("A mixture of calendar and service year time periods are not allowed.");
        }
        let month = if b.calendar { 0 } else { b.month.trim().parse::<u8>().map_err(|_| crate::Error("Please fix data entry errors first.".into()))? };
        e.benefits = b.list.clone();
        e.lists.sort(&mut e.benefits);
        e.plan.month_renew = month;
        Ok(())
    }

    /// The benefit window's Save (FormBenefitEdit.butSave_Click): the benefit with the boxes' values.
    pub fn ins_benefit_form_save(&mut self, e: &mut PlanEdit, f: &BenefitForm) -> Result<Benefit> {
        if f.benefit.quantity_qualifier == BenefitQuantity::AgeLimit && f.quantity.trim().parse::<i32>().unwrap_or(0) == 0 {
            return fail("Quantity field is invalid.\r\nEnter an age greater than 0 to denote coverage through that year, or click delete to remove this benefit.");
        }
        let percent_ok = f.percent.is_empty() || f.percent.trim().parse::<i32>().is_ok_and(|v| (0..=100).contains(&v));
        let amount_ok = f.amount.is_empty() || parse_amount(&f.amount).is_some_and(|v| (-100000000.0..=100000000.0).contains(&v));
        let quantity_ok = f.quantity.trim().parse::<i32>().is_ok_and(|v| (0..=100).contains(&v));
        if !percent_ok || !amount_ok || !quantity_ok {
            return fail("Please fix data entry errors first.");
        }
        let code_num = if f.proc_code.is_empty() {
            0
        } else {
            match self.db.select::<ProcedureCode>("WHERE ProcCode=?", (f.proc_code.clone(),))?.into_iter().next() {
                Some(c) => {
                    let n = c.code_num;
                    e.lists.codes.insert(n, c);
                    n
                }
                None => 0,
            }
        };
        let percent = if f.percent.is_empty() { -1 } else { f.percent.trim().parse::<i32>().unwrap_or(0) };
        let amount = if f.amount.is_empty() { -1.0 } else { parse_amount(&f.amount).unwrap_or(0.0) };
        let quantity = f.quantity.trim().parse::<i32>().unwrap_or(0) as u8;
        let used = [f.cov_cat != 0, !f.proc_code.is_empty(), f.code_group > 0].iter().filter(|x| **x).count();
        if used > 1 {
            return fail("You may only enter one of Category, or Proc Code, or Code Group.");
        }
        if f.pat {
            return fail("Not allowed to check the Pat box because no patient is available.");
        }
        if f.benefit_type != InsBenefitType::CoInsurance && percent > 0 {
            return fail("Not allowed to enter a percentage unless type is CoInsurance.");
        }
        if !f.proc_code.is_empty() && code_num == 0 {
            return fail("Invalid procedure code.");
        }
        if f.benefit_type == InsBenefitType::WaitingPeriod && f.qualifier != BenefitQuantity::Months && f.qualifier != BenefitQuantity::Years {
            return fail("Waiting period must be months or years.");
        }
        if f.benefit_type == InsBenefitType::WaitingPeriod && f.cov_cat == 0 && code_num == 0 && f.code_group == 0 {
            return fail("Waiting period must have a codegroup, category, or procedure code.");
        }
        let probe = Benefit {
            benefit_type: f.benefit_type,
            monetary_amt: amount,
            percent,
            quantity_qualifier: f.qualifier,
            time_period: f.time_period,
            coverage_level: f.coverage,
            treat_area: f.treat_area,
            quantity,
            code_group_num: f.code_group,
            code_num,
            ..Default::default()
        };
        if is_frequency_limitation(&probe, false) || is_age_limit(&probe) {
            if f.cov_cat > 0 {
                return fail("Category cannot be used for this limitation benefit.\r\nUse Proc Code or Code Group instead.");
            }
            if quantity == 0 {
                return fail("Frequency Limitations cannot have a quantity of zero.");
            }
        }
        if !is_frequency_limitation(&probe, false) && f.treat_area != TreatmentArea::None {
            return fail("Treatment Area can only be used for limitation benefits.");
        }
        let mut b = f.benefit.clone();
        b.pat_plan_num = 0;
        b.plan_num = e.plan.plan_num;
        b.cov_cat_num = f.cov_cat;
        b.code_num = code_num;
        b.code_group_num = f.code_group;
        b.benefit_type = f.benefit_type;
        b.percent = percent;
        b.monetary_amt = amount;
        b.time_period = f.time_period;
        b.quantity = quantity;
        b.quantity_qualifier = f.qualifier;
        b.coverage_level = f.coverage;
        b.treat_area = f.treat_area;
        Ok(b)
    }
}
