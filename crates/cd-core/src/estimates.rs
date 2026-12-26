//! Fees and insurance estimates, as 24.3 computes them (Fees, FeeScheds, InsPlans.GetAllowed and GetCopay, Benefits,
//! Procedures.ComputeEstimates, ComputeForOrdinal and ClaimProcs.ComputeBaseEst).
//!
//! Without a claim history (what 24.3 runs when it charts a procedure) deductibles, annual maximums and frequency limits
//! are skipped, as the original skips them; with one (the Treatment Plan module, claims) they are applied, see
//! [`crate::ins_hist`].
use crate::family::BenefitOrder;
use crate::format::{compare_codes, round_money};
use crate::ins_hist::{age, History, LimitMet};
use crate::{Result, Session};
use cd_model::*;
use chrono::NaiveDate;
use std::cmp::Ordering;
use std::collections::HashMap;

/// A patient's insurance and what estimates read, loaded once (the lists 24.3 passes around).
pub struct InsData {
    pub patient: Patient,
    /// PatPlans.Refresh: by ordinal.
    pub pat_plans: Vec<PatPlan>,
    /// InsSubs.RefreshForFam.
    pub subs: Vec<InsSub>,
    /// InsPlans.RefreshForSubList.
    pub plans: Vec<InsPlan>,
    /// Benefits.Refresh, sorted as Benefit.CompareTo.
    pub benefits: Vec<Benefit>,
    pub subst_links: Vec<SubstitutionLink>,
    pub plan_prefs: Vec<InsPlanPreference>,
    pub(crate) cov_cats: Vec<CovCat>,
    pub(crate) cov_spans: Vec<CovSpan>,
    pub(crate) code_groups: Vec<CodeGroup>,
    pub codes: HashMap<i64, ProcedureCode>,
    pub(crate) fee_scheds: Vec<FeeSched>,
    pub(crate) providers: Vec<Provider>,
    pub(crate) prefs: EstimatePrefs,
    /// The Blue Book's data while ComputeEstimates runs for a procedure (BlueBookEstimateData), else None.
    pub(crate) blue_book: std::cell::RefCell<Option<crate::bluebook::BlueBook>>,
    /// The patient has ortho cases: estimates of procedures linked to one come from the case (ComputeEstimatesByOrthoCase).
    pub(crate) has_ortho_cases: bool,
}

impl InsData {
    /// ComputeEstimates' isForOrtho: estimates are added for a completed procedure even when older than today.
    pub(crate) fn set_for_ortho(&mut self) {
        self.prefs.claim_procs_allowed_to_backdate = true;
    }
}

/// The settings estimates read.
#[derive(Default)]
pub(crate) struct EstimatePrefs {
    ins_est_recalc_received: bool,
    claim_procs_allowed_to_backdate: bool,
    ins_out_of_network_blank_like_zero: bool,
    ins_ppo_always_use_ucr_fee: bool,
    fixed_benefit_blank_like_zero: bool,
    copay_blank_like_zero: bool,
    ins_plan_use_ucr_fee_for_exclusions: bool,
    ins_plan_exclusions_mark_do_not_bill_ins: bool,
    ins_ppo_sec_writeoffs: bool,
    zero_write_offs_on_annual_max: bool,
    zero_write_offs_on_freq_or_aging: bool,
    enterprise_hyg_proc_use_pri_prov_fee: bool,
    sales_tax_percentage: f64,
    practice_default_prov: i64,
    pub(crate) blue_book: bool,
    pub(crate) ins_checks_frequency: bool,
    /// The InsHist code preferences, by the fixed code group whose frequency limit reads them.
    pub(crate) ins_hist_codes: Vec<(EnumCodeGroupFixed, String)>,
}

fn eq(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.000_000_1
}

impl InsData {
    pub fn sub(&self, ins_sub_num: i64) -> InsSub {
        self.subs.iter().find(|s| s.ins_sub_num == ins_sub_num).cloned().unwrap_or_default()
    }

    pub fn plan(&self, plan_num: i64) -> Option<&InsPlan> {
        self.plans.iter().find(|p| p.plan_num == plan_num)
    }

    pub fn code(&self, code_num: i64) -> ProcedureCode {
        self.codes.get(&code_num).cloned().unwrap_or_default()
    }

    pub(crate) fn code_num(&self, proc_code: &str) -> i64 {
        self.codes.values().find(|c| c.proc_code == proc_code).map_or(0, |c| c.code_num)
    }

    /// The provider's fee schedule (Providers.GetProv(...).FeeSched).
    pub(crate) fn prov_fee_sched(&self, prov_num: i64) -> i64 {
        self.prov(prov_num).fee_sched
    }

    fn prov(&self, prov_num: i64) -> Provider {
        self.providers.iter().find(|p| p.prov_num == prov_num).cloned().unwrap_or_default()
    }

    fn fee_sched(&self, num: i64) -> Option<&FeeSched> {
        self.fee_scheds.iter().find(|f| f.fee_sched_num == num)
    }

    pub(crate) fn spans(&self, cov_cat_num: i64) -> impl Iterator<Item = &CovSpan> {
        self.cov_spans.iter().filter(move |s| s.cov_cat_num == cov_cat_num)
    }

    pub(crate) fn in_spans(&self, proc_code: &str, cov_cat_num: i64) -> bool {
        self.spans(cov_cat_num).any(|s| compare_codes(proc_code, &s.from_code) != Ordering::Less && compare_codes(proc_code, &s.to_code) != Ordering::Greater)
    }

    /// CodeGroups.IsProcInCodeGroup: the code anywhere in the group's list.
    pub(crate) fn in_code_group(&self, proc_code: &str, code_group_num: i64) -> bool {
        self.code_groups.iter().find(|g| g.code_group_num == code_group_num).is_some_and(|g| g.proc_codes.contains(proc_code))
    }

    fn code_group_order(&self, num: i64) -> i32 {
        self.code_groups.iter().find(|g| g.code_group_num == num).map_or(0, |g| g.item_order)
    }

    /// CovCats.GetOrderShort: the place among the categories shown.
    pub(crate) fn cov_cat_order_short(&self, num: i64) -> i64 {
        self.cov_cats.iter().filter(|c| !c.is_hidden).position(|c| c.cov_cat_num == num).map_or(-1, |i| i as i64)
    }

    pub(crate) fn pat_plan_by_sub(&self, ins_sub_num: i64) -> Option<&PatPlan> {
        self.pat_plans.iter().find(|p| p.ins_sub_num == ins_sub_num)
    }

    pub(crate) fn pat_plan_by_num(&self, pat_plan_num: i64) -> Option<&PatPlan> {
        self.pat_plans.iter().find(|p| p.pat_plan_num == pat_plan_num)
    }

    pub(crate) fn ordinal_of_sub(&self, ins_sub_num: i64) -> i64 {
        self.pat_plan_by_sub(ins_sub_num).map_or(0, |p| p.ordinal as i64)
    }

    /// Benefits.GetPercent. Like 24.3, the procedure-code pass reads the full list where it means the short one.
    pub fn percent(&self, proc_code: &str, plan_type: &str, plan_num: i64, pat_plan_num: i64) -> i32 {
        if plan_type == "f" || plan_type == "c" {
            return 100;
        }
        let short: Vec<&Benefit> = self
            .benefits
            .iter()
            .filter(|b| !(b.plan_num == 0 && b.pat_plan_num != pat_plan_num))
            .filter(|b| !(b.pat_plan_num == 0 && b.plan_num != plan_num))
            .filter(|b| b.benefit_type == InsBenefitType::CoInsurance && b.percent != -1)
            .collect();
        let mut plan: Option<&Benefit> = None;
        let mut pat: Option<&Benefit> = None;
        for b in &short {
            if b.code_num > 0 || b.code_group_num > 0 || b.cov_cat_num != 0 {
                continue;
            }
            if b.pat_plan_num != 0 {
                pat = Some(b);
            } else {
                plan = Some(b);
            }
        }
        for b in &short {
            if b.code_num > 0 || b.code_group_num > 0 || b.cov_cat_num == 0 || !self.in_spans(proc_code, b.cov_cat_num) {
                continue;
            }
            let slot = if b.pat_plan_num == 0 { &mut plan } else { &mut pat };
            match slot {
                Some(cur) if cur.cov_cat_num != 0 => {
                    if self.cov_cat_order_short(b.cov_cat_num) > self.cov_cat_order_short(cur.cov_cat_num) {
                        *slot = Some(b);
                    }
                }
                _ => *slot = Some(b),
            }
        }
        for b in &short {
            if b.code_num > 0 || b.code_group_num == 0 || b.cov_cat_num > 0 {
                continue;
            }
            let group = self.code_groups.iter().find(|g| g.code_group_num == b.code_group_num);
            if !group.is_some_and(|g| g.proc_codes.to_lowercase().contains(&proc_code.to_lowercase())) {
                continue;
            }
            let slot = if b.pat_plan_num != 0 { &mut pat } else { &mut plan };
            match slot {
                Some(cur) if cur.code_group_num != 0 => {
                    if self.code_group_order(b.code_group_num) > self.code_group_order(cur.code_group_num) {
                        *slot = Some(b);
                    }
                }
                _ => *slot = Some(b),
            }
        }
        for (i, b) in short.iter().enumerate() {
            if b.code_num == 0 || self.code(b.code_num).proc_code != proc_code {
                continue;
            }
            if self.benefits.get(i).is_some_and(|full| full.pat_plan_num != 0) {
                pat = Some(b);
            } else {
                plan = Some(b);
            }
        }
        pat.or(plan).map_or(0, |b| b.percent)
    }

    /// Benefits.IsExcluded.
    pub(crate) fn is_excluded(&self, proc_code: &str, plan_num: i64, pat_plan_num: i64) -> bool {
        for b in &self.benefits {
            if (b.plan_num == 0 && b.pat_plan_num != pat_plan_num) || (b.pat_plan_num == 0 && b.plan_num != plan_num) || b.benefit_type != InsBenefitType::Exclusions {
                continue;
            }
            if b.code_num > 0 {
                if proc_code == self.code(b.code_num).proc_code {
                    return true;
                }
                continue;
            }
            if b.code_group_num > 0 {
                if self.in_code_group(proc_code, b.code_group_num) {
                    return true;
                }
                continue;
            }
            if b.cov_cat_num != 0 && self.in_spans(proc_code, b.cov_cat_num) {
                return true;
            }
        }
        false
    }

    /// InsPlanPreferences.NoBillIns.
    pub fn no_bill_ins(&self, code: &ProcedureCode, plan: Option<&InsPlan>) -> bool {
        let Some(plan) = plan else { return code.no_bill_ins };
        let pref = self.plan_prefs.iter().find(|p| p.f_key == code.code_num && p.f_key_type == InsPlanPrefFKeyType::ProcCodeNoBillIns && p.plan_num == plan.plan_num);
        match pref.map(|p| p.value_string.trim()) {
            Some("0") => false,
            Some("1") => true,
            _ => code.no_bill_ins,
        }
    }

    /// SubstitutionLinks.HasSubstCodeForPlan.
    pub(crate) fn has_subst_code_for_plan(&self, plan: &InsPlan, code_num: i64) -> bool {
        if plan.code_subst_none {
            return false;
        }
        !self.subst_links.iter().any(|x| x.plan_num == plan.plan_num && x.code_num == code_num && x.subst_only_if == SubstitutionCondition::Never)
    }

    /// ProcedureCodes.GetSubstituteCodeNum.
    pub fn substitute_code_num(&self, proc_code: &str, tooth: &str, plan_num: i64) -> i64 {
        if proc_code.is_empty() {
            return 0;
        }
        let Some(code) = self.codes.values().find(|c| c.proc_code == proc_code) else { return 0 };
        let links: Vec<&SubstitutionLink> = self.subst_links.iter().filter(|x| x.plan_num == plan_num).collect();
        let this_code: Vec<&&SubstitutionLink> = links.iter().filter(|x| x.code_num == code.code_num).collect();
        let first = |c: SubstitutionCondition| this_code.iter().find(|x| x.subst_only_if == c).map(|x| **x);
        let link = if first(SubstitutionCondition::Never).is_some() {
            first(SubstitutionCondition::Never)
        } else if first(SubstitutionCondition::SecondMolar).is_some() && tooth::is_second_molar(tooth) {
            first(SubstitutionCondition::SecondMolar)
        } else if first(SubstitutionCondition::Molar).is_some() && tooth::is_molar(tooth) {
            first(SubstitutionCondition::Molar)
        } else if first(SubstitutionCondition::Posterior).is_some() && tooth::is_posterior(tooth) {
            first(SubstitutionCondition::Posterior)
        } else {
            first(SubstitutionCondition::Always)
        };
        let valid = |c: &str| !c.is_empty() && self.code_num(c) != 0;
        let mut num = code.code_num;
        let link_ok = link.is_some_and(|l| valid(&l.substitution_code));
        if !link_ok && valid(&code.substitution_code) && links.iter().all(|x| x.code_num != code.code_num) {
            num = self.substitution_helper(num, code.subst_only_if, &code.substitution_code, tooth);
        } else if let Some(l) = link.filter(|_| link_ok) {
            num = self.substitution_helper(num, l.subst_only_if, &l.substitution_code, tooth);
        }
        if num == 0 { code.code_num } else { num }
    }

    fn substitution_helper(&self, default: i64, cond: SubstitutionCondition, subst: &str, tooth: &str) -> i64 {
        let applies = match cond {
            SubstitutionCondition::Never => false,
            SubstitutionCondition::Always => true,
            SubstitutionCondition::Molar => tooth::is_molar(tooth),
            SubstitutionCondition::SecondMolar => tooth::is_second_molar(tooth),
            SubstitutionCondition::Posterior => tooth::is_posterior(tooth),
            _ => false,
        };
        if applies { self.code_num(subst) } else { default }
    }

    /// InsPlans.UsesUcrFeeForExclusions.
    fn uses_ucr_fee_for_exclusions(&self, rule: ExclusionRule) -> bool {
        rule == ExclusionRule::UseUcrFee || (rule == ExclusionRule::PracticeDefault && self.prefs.ins_plan_use_ucr_fee_for_exclusions)
    }

    pub(crate) fn zero_write_off_on_other_limitation(&self, plan: &InsPlan) -> bool {
        match plan.ins_plans_zero_write_offs_on_freq_or_aging_override {
            YN::Unknown => self.prefs.zero_write_offs_on_freq_or_aging,
            v => v == YN::Yes,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn zero_write_off_on_annual_max(&self, plan: &InsPlan) -> bool {
        match plan.ins_plans_zero_write_offs_on_annual_max_override {
            YN::Unknown => self.prefs.zero_write_offs_on_annual_max,
            v => v == YN::Yes,
        }
    }
}

/// The tooth classes substitution codes depend on (Tooth.IsMolar and the others).
pub mod tooth {
    fn is_primary(t: &str) -> bool {
        let b = t.as_bytes();
        (b.len() == 1 && (b'A'..=b'T').contains(&b[0])) || (b.len() == 2 && (b'A'..=b'T').contains(&b[0]) && b[1] == b'S')
    }

    /// Tooth.IsValidDB.
    pub fn is_valid(t: &str) -> bool {
        if t.is_empty() {
            return false;
        }
        if is_primary(t) {
            return true;
        }
        let b = t.as_bytes();
        if b[0] == b'0' || b.len() > 2 || !b.iter().all(u8::is_ascii_digit) {
            return false;
        }
        let n: i64 = t.parse().unwrap_or(0);
        n <= 32 || (51..=82).contains(&n)
    }

    /// Tooth.ToInt: primary and supernumerary teeth as the permanent tooth in their place.
    pub fn to_int(t: &str) -> i64 {
        crate::appt_edit::tooth_int(t.trim_end_matches('S'))
    }

    pub fn is_molar(t: &str) -> bool {
        if !is_valid(t) {
            return false;
        }
        let n = to_int(t);
        if is_primary(t) {
            return n <= 5 || n >= 28 || (12..=21).contains(&n);
        }
        (1..=3).contains(&n) || (14..=19).contains(&n) || (30..=32).contains(&n)
    }

    pub fn is_second_molar(t: &str) -> bool {
        is_valid(t) && matches!(to_int(t), 2 | 15 | 18 | 31)
    }

    pub fn is_posterior(t: &str) -> bool {
        if !is_valid(t) {
            return false;
        }
        let n = to_int(t);
        (1..=5).contains(&n) || (12..=21).contains(&n) || (28..=32).contains(&n)
    }
}

impl Session {
    /// Everything about a patient's insurance that estimates read.
    pub fn ins_data(&mut self, pat_num: i64) -> Result<InsData> {
        let patient = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("The patient no longer exists.".into()))?;
        let pat_plans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,))?;
        let has_ortho_cases = !self.db.rows("SELECT OrthoCaseNum FROM orthocase WHERE PatNum = ? LIMIT 1", (pat_num,))?.is_empty();
        let family = self.db.select::<Patient>("WHERE Guarantor = ?", (patient.guarantor,))?;
        let fam: Vec<String> = family.iter().map(|p| p.pat_num.to_string()).collect();
        // InsSubs.RefreshForFam: the family's own subscriptions and any the family's patient plans use (a subscriber
        // outside the family).
        let fam_list = fam.join(",");
        let subs = self.db.select::<InsSub>(
            &format!("WHERE Subscriber IN ({fam_list}) OR InsSubNum IN (SELECT InsSubNum FROM patplan WHERE PatNum IN ({fam_list})) ORDER BY DateEffective"),
            (),
        )?;
        let plan_nums: Vec<String> = subs.iter().map(|s| s.plan_num.to_string()).collect();
        let plans = if plan_nums.is_empty() { vec![] } else { self.db.select::<InsPlan>(&format!("WHERE PlanNum IN ({})", plan_nums.join(",")), ())? };
        let mut benefits = vec![];
        if !pat_plans.is_empty() {
            let of_plans: Vec<String> = pat_plans.iter().map(|pp| subs.iter().find(|s| s.ins_sub_num == pp.ins_sub_num).map_or(0, |s| s.plan_num).to_string()).collect();
            let of_pat: Vec<String> = pat_plans.iter().map(|pp| pp.pat_plan_num.to_string()).collect();
            benefits = self.db.select::<Benefit>(&format!("WHERE PlanNum IN ({}) OR PatPlanNum IN ({})", of_plans.join(","), of_pat.join(",")), ())?;
        }
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let cov_cats = self.db.select::<CovCat>("ORDER BY CovOrder", ())?;
        let code_groups = self.db.select::<CodeGroup>("ORDER BY ItemOrder", ())?;
        let order = BenefitOrder {
            cov_cats: cov_cats.clone(),
            code_groups: code_groups.iter().map(|g| (g.code_group_num, g.clone())).collect(),
            codes: benefits.iter().filter(|b| b.code_num != 0).filter_map(|b| codes.get(&b.code_num).map(|c| (c.code_num, c.clone()))).collect(),
        };
        benefits.sort_by(|a, b| order.compare(a, b));
        let subst_links = if plan_nums.is_empty() { vec![] } else { self.db.select::<SubstitutionLink>(&format!("WHERE PlanNum IN ({})", plan_nums.join(",")), ())? };
        let plan_prefs = if plan_nums.is_empty() { vec![] } else { self.db.select::<InsPlanPreference>(&format!("WHERE PlanNum IN ({})", plan_nums.join(",")), ())? };
        let yes = |s: &mut Session, name: &str| -> Result<bool> { Ok(s.db.pref(name)?.as_deref() == Some("1")) };
        let prefs = EstimatePrefs {
            ins_est_recalc_received: yes(self, "InsEstRecalcReceived")?,
            claim_procs_allowed_to_backdate: yes(self, "ClaimProcsAllowedToBackdate")?,
            ins_out_of_network_blank_like_zero: yes(self, "InsOutOfNetworkBlankLikeZero")?,
            ins_ppo_always_use_ucr_fee: yes(self, "InsPpoAlwaysUseUcrFee")?,
            fixed_benefit_blank_like_zero: yes(self, "FixedBenefitBlankLikeZero")?,
            copay_blank_like_zero: yes(self, "CoPay_FeeSchedule_BlankLikeZero")?,
            ins_plan_use_ucr_fee_for_exclusions: yes(self, "InsPlanUseUcrFeeForExclusions")?,
            ins_plan_exclusions_mark_do_not_bill_ins: yes(self, "InsPlanExclusionsMarkDoNotBillIns")?,
            ins_ppo_sec_writeoffs: yes(self, "InsPPOsecWriteoffs")?,
            zero_write_offs_on_annual_max: yes(self, "InsPlansZeroWriteOffsOnAnnualMax")?,
            zero_write_offs_on_freq_or_aging: yes(self, "InsPlansZeroWriteOffsOnFreqOrAging")?,
            enterprise_hyg_proc_use_pri_prov_fee: yes(self, "EnterpriseHygProcUsePriProvFee")?,
            sales_tax_percentage: self.db.pref("SalesTaxPercentage")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0.0),
            practice_default_prov: self.db.pref("PracticeDefaultProv")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0),
            // AllowedFeeSchedsAutomate = BlueBook (2).
            blue_book: self.db.pref("AllowedFeeSchedsAutomate")?.as_deref() == Some("2"),
            ins_checks_frequency: yes(self, "InsChecksFrequency")?,
            ins_hist_codes: {
                let mut v = vec![];
                for (g, name) in [
                    (EnumCodeGroupFixed::BW, "InsHistBWCodes"),
                    (EnumCodeGroupFixed::PanoFMX, "InsHistPanoCodes"),
                    (EnumCodeGroupFixed::Exam, "InsHistExamCodes"),
                    (EnumCodeGroupFixed::Prophy, "InsHistProphyCodes"),
                    (EnumCodeGroupFixed::SRP, "InsHistPerioLLCodes"),
                    (EnumCodeGroupFixed::SRP, "InsHistPerioLRCodes"),
                    (EnumCodeGroupFixed::SRP, "InsHistPerioULCodes"),
                    (EnumCodeGroupFixed::SRP, "InsHistPerioURCodes"),
                    (EnumCodeGroupFixed::FMDebride, "InsHistDebridementCodes"),
                    (EnumCodeGroupFixed::Perio, "InsHistPerioMaintCodes"),
                ] {
                    v.push((g, self.db.pref(name)?.unwrap_or_default()));
                }
                v
            },
        };
        Ok(InsData {
            patient,
            pat_plans,
            subs,
            plans,
            benefits,
            subst_links,
            plan_prefs,
            cov_cats,
            cov_spans: self.db.select::<CovSpan>("", ())?,
            code_groups,
            codes,
            fee_scheds: self.db.select::<FeeSched>("ORDER BY ItemOrder", ())?,
            providers: self.db.select::<Provider>("ORDER BY ItemOrder", ())?,
            prefs,
            blue_book: std::cell::RefCell::new(None),
            has_ortho_cases,
        })
    }

    /// Fees.GetAmount: the fee for a code in a schedule, preferring the clinic and provider's own; -1 when none is entered
    /// or the schedule is hidden.
    pub fn fee_amount(&mut self, data: &InsData, code_num: i64, fee_sched: i64, clinic_num: i64, prov_num: i64) -> Result<f64> {
        let Some(sched) = data.fee_sched(fee_sched) else { return Ok(-1.0) };
        if sched.is_hidden {
            return Ok(-1.0);
        }
        let (clinic, prov) = if sched.is_global { (0, 0) } else { (clinic_num, prov_num) };
        let fees = self.db.query::<Fee>(
            "SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = ? AND ProvNum = ? \
             UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = 0 AND ProvNum = ? \
             UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = ? AND ProvNum = 0 \
             UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = 0 AND ProvNum = 0",
            (code_num, fee_sched, clinic, prov, code_num, fee_sched, prov, code_num, fee_sched, clinic, code_num, fee_sched),
        )?;
        Ok(fees.first().map_or(-1.0, |f| f.amount))
    }

    /// Fees.GetAmount0: as GetAmount, but 0 when there is none.
    pub fn fee_amount0(&mut self, data: &InsData, code_num: i64, fee_sched: i64, clinic_num: i64, prov_num: i64) -> Result<f64> {
        let v = self.fee_amount(data, code_num, fee_sched, clinic_num, prov_num)?;
        Ok(if v == -1.0 { 0.0 } else { v })
    }

    /// FeeScheds.GetFeeSched: the primary plan's schedule, else the patient's, else the provider's.
    pub fn fee_sched_for(&self, data: &InsData, prov_num: i64) -> i64 {
        let pri = data.pat_plans.iter().find(|p| p.ordinal == 1).and_then(|pp| data.plan(data.sub(pp.ins_sub_num).plan_num)).map_or(0, |p| p.fee_sched);
        let prov = if prov_num != 0 { prov_num } else { data.patient.pri_prov };
        [pri, data.patient.fee_sched, data.prov(prov).fee_sched].into_iter().find(|f| *f > 0).unwrap_or(0)
    }

    /// InsPlans.GetAllowed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn allowed(&mut self, data: &InsData, proc_code: &str, fee_sched: i64, fee_sched_allowed: i64, subst_none: bool, plan_type: &str, tooth: &str, prov_num: i64, clinic_num: i64, plan_num: i64) -> Result<f64> {
        let code_num = data.code_num(proc_code);
        let subst = if subst_none { code_num } else { data.substitute_code_num(proc_code, tooth, plan_num) };
        if plan_type == "p" || plan_type == "f" {
            let with_sub = self.fee_amount(data, subst, fee_sched, clinic_num, prov_num)?;
            let without = if code_num == subst { with_sub } else { self.fee_amount(data, code_num, fee_sched, clinic_num, prov_num)? };
            return Ok(if with_sub == -1.0 || with_sub > without { without } else { with_sub });
        }
        if fee_sched_allowed != 0 && !data.fee_sched(fee_sched_allowed).is_some_and(|f| f.is_hidden) {
            return self.fee_amount(data, subst, fee_sched_allowed, clinic_num, prov_num);
        }
        if code_num == subst {
            return Ok(-1.0);
        }
        if fee_sched == 0 {
            let p = if prov_num == 0 { data.prefs.practice_default_prov } else { prov_num };
            let sched = data.prov(p).fee_sched;
            return self.fee_amount(data, subst, sched, clinic_num, prov_num);
        }
        self.fee_amount(data, subst, fee_sched, clinic_num, prov_num)
    }

    /// InsPlans.GetCopay.
    #[allow(clippy::too_many_arguments)]
    /// InsPlans.GetCopay, for other modules.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn copay_pub(&mut self, data: &InsData, code_num: i64, fee_sched: i64, fee_sched_copay: i64, subst_none: bool, tooth: &str, clinic_num: i64, prov_num: i64, plan_num: i64) -> Result<f64> {
        self.copay(data, code_num, fee_sched, fee_sched_copay, subst_none, tooth, clinic_num, prov_num, plan_num)
    }

    fn copay(&mut self, data: &InsData, code_num: i64, fee_sched: i64, fee_sched_copay: i64, subst_none: bool, tooth: &str, clinic_num: i64, prov_num: i64, plan_num: i64) -> Result<f64> {
        if fee_sched_copay == 0 {
            return Ok(-1.0);
        }
        let subst = if subst_none { code_num } else { data.substitute_code_num(&data.code(code_num).proc_code, tooth, plan_num) };
        let v = self.fee_amount(data, subst, fee_sched_copay, clinic_num, prov_num)?;
        if v == -1.0 {
            if data.prefs.copay_blank_like_zero {
                return Ok(-1.0);
            }
            return self.fee_amount(data, subst, fee_sched, clinic_num, prov_num);
        }
        Ok(v)
    }

    /// Procedures.ComputeEstimates (saveToDb), with or without the claim history: makes the missing estimates for the patient's plans,
    /// removes those of dropped plans, then computes each. `claim_procs` is the patient's list and is refreshed when an
    /// estimate is added. Returns the procedure's sales tax for a treatment-planned one.
    /// With `save` false nothing is written (24.3's saveToDb false): new estimates are added to the list unsaved, and
    /// those of dropped plans are taken out of it.
    pub fn compute_estimates(&mut self, proc_in: &Procedure, claim_procs: &mut Vec<ClaimProc>, is_initial_entry: bool, data: &InsData, hist: Option<History>, save: bool) -> Result<Option<f64>> {
        // ComputeEstimates makes the Blue Book's data for this procedure when the caller passed none (24.3 passes it in
        // from a few callers for several procedures; it only reads the rows for these codes, so the result is the same).
        let bb = if data.prefs.blue_book { self.blue_book_data(data, std::slice::from_ref(proc_in))? } else { None };
        let was = data.blue_book.replace(bb);
        let r = self.compute_estimates_inner(proc_in, claim_procs, is_initial_entry, data, hist, save);
        data.blue_book.replace(was);
        r
    }

    fn compute_estimates_inner(&mut self, proc_in: &Procedure, claim_procs: &mut Vec<ClaimProc>, is_initial_entry: bool, data: &InsData, hist: Option<History>, save: bool) -> Result<Option<f64>> {
        let mut proc = proc_in.clone();
        if data.prefs.enterprise_hyg_proc_use_pri_prov_fee && data.code(proc.code_num).is_hygiene {
            for apt in [proc.apt_num, proc.planned_apt_num] {
                if apt != 0 {
                    if let Some(a) = self.db.select_one::<Appointment>(apt)? {
                        proc.prov_num = a.prov_num;
                        break;
                    }
                }
            }
        }
        let today = self.today();
        let mut historical = false;
        if proc.proc_date < today && proc.proc_status == ProcStat::C {
            historical = true;
            let active_plans: Vec<&InsPlan> = data.plans.iter().filter(|p| data.subs.iter().any(|s| s.plan_num == p.plan_num && data.pat_plans.iter().any(|pp| pp.ins_sub_num == s.ins_sub_num))).collect();
            let has_cap = claim_procs.iter().any(|c| c.proc_num == proc.proc_num && matches!(c.status, ClaimProcStatus::CapClaim | ClaimProcStatus::CapComplete | ClaimProcStatus::CapEstimate));
            if active_plans.iter().any(|p| p.plan_type == "c") && !has_cap {
                return Ok(None);
            }
        }
        // Estimates of plans the patient no longer has.
        let mut dropped: Vec<i64> = vec![];
        for c in claim_procs.iter() {
            if c.proc_num != proc.proc_num || c.plan_num == 0 || !matches!(c.status, ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate) {
                continue;
            }
            let current = data.pat_plans.iter().any(|pp| pp.ins_sub_num == c.ins_sub_num && data.sub(pp.ins_sub_num).plan_num == c.plan_num);
            if !current {
                if save {
                    self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (c.claim_proc_num,))?;
                }
                dropped.push(c.claim_proc_num);
            }
        }
        let mut added = false;
        for pp in &data.pat_plans {
            if historical && !data.prefs.claim_procs_allowed_to_backdate {
                break;
            }
            if proc.proc_num_lab != 0 {
                break;
            }
            let exists = claim_procs.iter().any(|x| {
                x.proc_num == proc.proc_num && x.plan_num != 0 && x.ins_sub_num == pp.ins_sub_num && !matches!(x.status, ClaimProcStatus::CapClaim | ClaimProcStatus::Preauth | ClaimProcStatus::Supplemental)
            });
            if exists {
                continue;
            }
            let sub = data.sub(pp.ins_sub_num);
            let Some(plan) = data.plan(sub.plan_num) else { continue };
            let status = if plan.plan_type == "c" {
                if proc.proc_status == ProcStat::C { ClaimProcStatus::CapComplete } else { ClaimProcStatus::CapEstimate }
            } else {
                ClaimProcStatus::Estimate
            };
            let mut cp = ClaimProc {
                proc_num: proc.proc_num,
                pat_num: data.patient.pat_num,
                prov_num: proc.prov_num,
                status,
                plan_num: plan.plan_num,
                ins_sub_num: sub.ins_sub_num,
                date_cp: proc.proc_date,
                allowed_override: -1.0,
                percent_override: -1,
                no_bill_ins: data.no_bill_ins(&data.code(proc.code_num), Some(plan)),
                paid_other_ins: -1.0,
                copay_override: -1.0,
                proc_date: proc.proc_date,
                base_est: 0.0,
                ins_est_total: 0.0,
                ins_est_total_override: -1.0,
                ded_est: -1.0,
                ded_est_override: -1.0,
                paid_other_ins_override: -1.0,
                write_off_est: -1.0,
                write_off_est_override: -1.0,
                sec_user_num_entry: self.user.user_num,
                ..Default::default()
            };
            if save {
                self.db.insert(&mut cp)?;
            } else {
                claim_procs.push(cp);
            }
            added = true;
        }
        if added && save {
            *claim_procs = self.db.select::<ClaimProc>("WHERE PatNum = ? ORDER BY LineNumber", (data.patient.pat_num,))?;
        }
        // Procedures linked to ortho cases: estimates come from the case's insurance portions, not the plans.
        if let Some(link) = self.ortho_link_for_estimate(proc.proc_num, data.has_ortho_cases)? {
            let mut all = if added && save {
                claim_procs.clone()
            } else {
                let mut v = self.db.select::<ClaimProc>("WHERE PatNum = ? ORDER BY LineNumber", (data.patient.pat_num,))?;
                v.extend(claim_procs.iter().filter(|c| c.claim_proc_num == 0).cloned());
                v
            };
            let ordinal = |sub: i64| data.pat_plan_by_sub(sub).map(|pp| pp.ordinal as i64);
            self.ortho_estimates(&proc, &link, claim_procs, &mut all, &ordinal, save)?;
            if !save {
                claim_procs.retain(|c| c.claim_proc_num == 0 || !dropped.contains(&c.claim_proc_num));
            }
            return Ok(None);
        }
        let mut paid_other_tot = 0.0;
        let mut paid_other_base = 0.0;
        let mut write_off_other = 0.0;
        for ordinal in 1..=4 {
            self.compute_for_ordinal(ordinal, claim_procs, &proc, data, hist, is_initial_entry, &mut paid_other_tot, &mut paid_other_base, &mut write_off_other, save)?;
        }
        // With two or more plans, a PPO primary's write-off can't take the total past the fee.
        if data.pat_plans.len() > 1 {
            let sub = data.sub(data.pat_plans[0].ins_sub_num);
            if let Some(plan) = data.plan(sub.plan_num).filter(|p| p.plan_type == "p") {
                let mut pri: Option<usize> = None;
                let mut sum = 0.0;
                for (i, c) in claim_procs.iter().enumerate() {
                    if c.proc_num != proc.proc_num || (c.status == ClaimProcStatus::Received && !data.prefs.ins_est_recalc_received) {
                        continue;
                    }
                    if matches!(c.status, ClaimProcStatus::Adjustment | ClaimProcStatus::CapClaim | ClaimProcStatus::CapComplete | ClaimProcStatus::CapEstimate | ClaimProcStatus::Preauth | ClaimProcStatus::InsHist) {
                        continue;
                    }
                    if c.plan_num == plan.plan_num && c.write_off_est > 0.0 {
                        pri = Some(i);
                    }
                    match c.status {
                        ClaimProcStatus::Received | ClaimProcStatus::Supplemental => sum += c.ins_pay_amt,
                        ClaimProcStatus::Estimate => sum += if eq(c.ins_est_total_override, -1.0) { c.ins_est_total } else { c.ins_est_total_override },
                        ClaimProcStatus::NotReceived => sum += c.ins_pay_est,
                        _ => {}
                    }
                }
                if let Some(i) = pri {
                    let fee = proc.proc_fee * crate::appt_edit::quantity(&proc);
                    if sum + claim_procs[i].write_off_est > fee {
                        let old = claim_procs[i].clone();
                        claim_procs[i].write_off_est = (fee - sum).max(0.0);
                        if save {
                            self.db.update(&claim_procs[i], &old)?;
                        }
                    }
                }
            }
        }
        let tax = if proc.proc_status == ProcStat::TP { Some(sales_tax(&proc, claim_procs, data)) } else { None };
        if !save {
            claim_procs.retain(|c| c.claim_proc_num == 0 || !dropped.contains(&c.claim_proc_num));
        }
        Ok(tax)
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_for_ordinal(&mut self, ordinal: i64, claim_procs: &mut [ClaimProc], proc: &Procedure, data: &InsData, hist: Option<History>, is_initial_entry: bool, paid_other_tot: &mut f64, paid_other_base: &mut f64, write_off_other: &mut f64, save: bool) -> Result<()> {
        let code = data.code(proc.code_num);
        let today = self.today();
        for i in 0..claim_procs.len() {
            let has_calc = !(claim_procs[i].status == ClaimProcStatus::Received && !data.prefs.ins_est_recalc_received);
            if claim_procs[i].proc_num != proc.proc_num {
                continue;
            }
            let Some(plan) = data.plan(claim_procs[i].plan_num).cloned() else { continue };
            let old = claim_procs[i].clone();
            let pat_plan = data.pat_plan_by_sub(claim_procs[i].ins_sub_num).cloned();
            let cp = &mut claim_procs[i];
            if plan.plan_type == "c" && matches!(cp.status, ClaimProcStatus::CapComplete | ClaimProcStatus::CapEstimate) {
                if is_initial_entry {
                    cp.status = ClaimProcStatus::CapEstimate;
                } else if proc.proc_status == ProcStat::C {
                    cp.status = ClaimProcStatus::CapComplete;
                    cp.date_cp = proc.proc_date;
                } else {
                    cp.status = ClaimProcStatus::CapEstimate;
                }
            }
            let round = match &pat_plan {
                None => 4,
                Some(pp) => (pp.ordinal as i64).min(4),
            };
            if round != ordinal {
                continue;
            }
            let (pp_num, tot, base, wo) = match &pat_plan {
                None => (0, 0.0, 0.0, 0.0),
                Some(pp) => (pp.pat_plan_num, *paid_other_tot, *paid_other_base, *write_off_other),
            };
            self.compute_base_est(cp, proc, &plan, pp_num, data, hist, tot, base, wo)?;
            let has_met_frequency_limit = data.has_met_frequency_limitation(cp, hist, proc, &code, &plan, pat_plan.as_ref(), today);
            if cp.claim_num == 0 {
                cp.proc_date = proc.proc_date;
                // A multi-visit group in process dates its estimates today.
                let mv = self.db.query::<ProcMultiVisit>(
                    "SELECT * FROM procmultivisit WHERE GroupProcMultiVisitNum = (SELECT GroupProcMultiVisitNum FROM procmultivisit WHERE ProcNum = ? LIMIT 1)",
                    (proc.proc_num,),
                )?;
                // IsGroupInProcess: some of the group planned, some complete.
                if mv.iter().any(|m| matches!(m.proc_status, ProcStat::TP | ProcStat::TPi)) && mv.iter().any(|m| m.proc_status == ProcStat::C) {
                    cp.proc_date = today;
                }
            }
            cp.clinic_num = proc.clinic_num;
            if is_initial_entry && cp.status == ClaimProcStatus::CapEstimate && proc.proc_status == ProcStat::C {
                cp.status = ClaimProcStatus::CapComplete;
                cp.date_cp = proc.proc_date;
            }
            if matches!(cp.status, ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate) {
                cp.prov_num = proc.prov_num;
            }
            if has_met_frequency_limit && has_calc {
                cp.base_est = 0.0;
                cp.ins_est_total = 0.0;
                cp.ded_est = 0.0;
                cp.ded_est_override = -1.0;
                cp.ded_applied = 0.0;
                if !cp.estimate_note.is_empty() {
                    cp.estimate_note += ", ";
                }
                cp.estimate_note += "Frequency Limitation";
            }
            // Waiting periods.
            let waits: Vec<&Benefit> = data
                .benefits
                .iter()
                .filter(|x| {
                    x.benefit_type == InsBenefitType::WaitingPeriod
                        && (x.plan_num == plan.plan_num || pat_plan.as_ref().is_some_and(|pp| x.pat_plan_num == pp.pat_plan_num))
                        && (code.code_num == x.code_num || data.in_code_group(&code.proc_code, x.code_group_num) || data.in_spans(&code.proc_code, x.cov_cat_num))
                })
                .collect();
            if !waits.is_empty() && has_calc {
                let date = if cp.proc_date < today { today } else { cp.proc_date };
                let sub = data.sub(cp.ins_sub_num);
                let cutoff = |b: &Benefit| -> NaiveDate {
                    match b.quantity_qualifier {
                        BenefitQuantity::Months => sub.date_effective.checked_add_months(chrono::Months::new(b.quantity as u32)).unwrap_or(sub.date_effective),
                        BenefitQuantity::Years => sub.date_effective.checked_add_months(chrono::Months::new(b.quantity as u32 * 12)).unwrap_or(sub.date_effective),
                        _ => NaiveDate::from_ymd_opt(1, 1, 1).unwrap(),
                    }
                };
                let waiting = |cp: &mut ClaimProc, b: &Benefit| -> bool {
                    if date < cutoff(b) && date >= sub.date_effective {
                        cp.base_est = 0.0;
                        cp.ins_est_total = 0.0;
                        cp.ded_est = 0.0;
                        cp.ded_est_override = -1.0;
                        cp.ded_applied = 0.0;
                        if !cp.estimate_note.is_empty() {
                            cp.estimate_note += ", ";
                        }
                        cp.estimate_note += "Waiting Period";
                        return true;
                    }
                    false
                };
                let by_code: Vec<&&Benefit> = waits.iter().filter(|b| b.code_num == code.code_num).collect();
                if !by_code.is_empty() {
                    for b in by_code {
                        if waiting(cp, b) {
                            break;
                        }
                    }
                } else {
                    let by_group: Vec<&&Benefit> = waits.iter().filter(|b| data.in_code_group(&code.proc_code, b.code_group_num)).collect();
                    if !by_group.is_empty() {
                        for b in by_group {
                            if waiting(cp, b) {
                                break;
                            }
                        }
                    } else {
                        for b in &waits {
                            if waiting(cp, b) {
                                break;
                            }
                        }
                    }
                }
            }
            if has_met_frequency_limit && data.zero_write_off_on_other_limitation(&plan) && matches!(cp.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist) {
                cp.write_off_est = 0.0;
            }
            if pat_plan.as_ref().is_some_and(|pp| (1..=3).contains(&pp.ordinal)) && cp.status != ClaimProcStatus::Preauth {
                if matches!(cp.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental) {
                    *paid_other_tot += cp.ins_pay_amt;
                    *paid_other_base += cp.ins_pay_amt;
                    *write_off_other += cp.write_off;
                } else {
                    *paid_other_tot += if cp.ins_est_total_override != -1.0 { cp.ins_est_total_override } else { cp.ins_est_total };
                    *paid_other_base += cp.base_est;
                    *write_off_other += write_off_estimate(cp);
                }
            }
            cp.ins_pay_est = if eq(cp.ins_est_total_override, -1.0) { cp.ins_est_total } else { cp.ins_est_total_override };
            if save {
                // A log row when the Blue Book made this estimate and it changed (CreateInsBlueBookLog).
                if let Some(bb) = data.blue_book.borrow().as_ref() {
                    self.blue_book_log(bb, cp)?;
                }
                self.db.update(&*cp, &old)?;
            }
        }
        Ok(())
    }

    /// ClaimProcs.ComputeBaseEst.
    #[allow(clippy::too_many_arguments)]
    /// ClaimProcs.ComputeBaseEst without claim history (as deleting a claim runs it).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn compute_base_est_pub(&mut self, cp: &mut ClaimProc, proc: &Procedure, plan: &InsPlan, pat_plan_num: i64, data: &InsData, paid_other_tot: f64, paid_other_base: f64, write_off_other: f64) -> Result<()> {
        self.compute_base_est(cp, proc, plan, pat_plan_num, data, None, paid_other_tot, paid_other_base, write_off_other)
    }

    /// ComputeBaseEst with the patient's claim history (the Chart's ListClaimProcHists) and no loop list.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn compute_base_est_hist(&mut self, cp: &mut ClaimProc, proc: &Procedure, plan: &InsPlan, pat_plan_num: i64, data: &InsData, hist: &[crate::ins_hist::ClaimProcHist], paid_other_tot: f64, paid_other_base: f64, write_off_other: f64) -> Result<()> {
        self.compute_base_est(cp, proc, plan, pat_plan_num, data, Some(History { hist, looped: &[] }), paid_other_tot, paid_other_base, write_off_other)
    }

    fn compute_base_est(&mut self, cp: &mut ClaimProc, proc: &Procedure, plan: &InsPlan, pat_plan_num: i64, data: &InsData, hist: Option<History>, paid_other_tot: f64, paid_other_base: f64, write_off_other: f64) -> Result<()> {
        if cp.status == ClaimProcStatus::Received && !data.prefs.ins_est_recalc_received {
            return Ok(());
        }
        // A claim procedure being recalculated leaves itself out of the history.
        let own: Vec<crate::ins_hist::ClaimProcHist>;
        let hist = match hist {
            None => None,
            Some(h) => {
                own = h.hist.iter().filter(|x| x.proc_num != cp.proc_num || x.claim_num != cp.claim_num).cloned().collect();
                Some(History { hist: &own, looped: h.looped })
            }
        };
        let today = self.today();
        let proc_fee = proc.proc_fee * crate::appt_edit::quantity(proc);
        let tooth = proc.tooth_num.as_str();
        let code_num = proc.code_num;
        let proc_code = data.code(code_num).proc_code;
        if matches!(cp.status, ClaimProcStatus::CapClaim | ClaimProcStatus::CapComplete | ClaimProcStatus::Preauth | ClaimProcStatus::Supplemental) {
            return Ok(());
        }
        if plan.plan_type == "c" && cp.status == ClaimProcStatus::Estimate {
            cp.status = ClaimProcStatus::CapEstimate;
        }
        if plan.plan_type != "c" && cp.status == ClaimProcStatus::CapEstimate {
            cp.status = ClaimProcStatus::Estimate;
        }
        if cp.no_bill_ins {
            zero_out(cp);
            return Ok(());
        }
        cp.estimate_note.clear();
        cp.base_est = proc_fee;
        cp.ins_est_total = proc_fee;
        let mut allowed = proc_fee;
        let subst_none = !data.has_subst_code_for_plan(plan, code_num);
        if cp.allowed_override != -1.0 {
            if cp.allowed_override > proc_fee {
                cp.allowed_override = proc_fee;
            }
            allowed = cp.allowed_override;
            cp.base_est = cp.allowed_override;
            cp.ins_est_total = cp.allowed_override;
        } else if plan.plan_type == "c" {
            allowed = proc_fee;
            cp.base_est = proc_fee;
            cp.ins_est_total = proc_fee;
        } else {
            let bb_ref = data.blue_book.borrow();
            let mut carrier = match bb_ref.as_ref().filter(|bb| bb.valid_for(cp)) {
                Some(bb) => self.blue_book_allowed(bb, data, proc, subst_none)?,
                None => self.allowed(data, &proc_code, plan.fee_sched, plan.allowed_fee_sched, subst_none, &plan.plan_type, tooth, proc.prov_num, proc.clinic_num, plan.plan_num)?,
            };
            drop(bb_ref);
            if carrier == -1.0 {
                if data.prefs.ins_out_of_network_blank_like_zero && plan.allowed_fee_sched != 0 {
                    allowed = 0.0;
                    cp.base_est = 0.0;
                    cp.ins_est_total = 0.0;
                }
            } else {
                carrier *= crate::appt_edit::quantity(proc);
                if carrier > proc_fee {
                    allowed = proc_fee;
                } else {
                    allowed = carrier;
                }
                cp.base_est = allowed;
                cp.ins_est_total = allowed;
            }
        }
        let copay_sched = data.fee_sched(plan.copay_fee_sched).cloned();
        let fixed_benefit = plan.plan_type == "p" && copay_sched.as_ref().is_some_and(|f| f.fee_sched_type == FeeScheduleType::FixedBenefit);
        if fixed_benefit {
            let sched = copay_sched.as_ref().unwrap();
            let code_fixed = if subst_none { code_num } else { data.substitute_code_num(&proc_code, tooth, plan.plan_num) };
            let fixed = self.fee_amount(data, code_fixed, sched.fee_sched_num, proc.clinic_num, proc.prov_num)?;
            let ppo = self.fee_amount(data, code_fixed, plan.fee_sched, proc.clinic_num, proc.prov_num)?;
            cp.copay_amt = if ppo == -1.0 { proc_fee } else { ppo };
            if fixed != -1.0 && fixed > 0.0 {
                if data.prefs.ins_ppo_always_use_ucr_fee && cp.copay_amt > cp.base_est {
                    cp.copay_amt = cp.base_est;
                }
                cp.copay_amt -= fixed;
            }
            if fixed == -1.0 && !data.prefs.fixed_benefit_blank_like_zero {
                cp.copay_amt = -1.0;
            }
        } else {
            cp.copay_amt = self.copay(data, code_num, plan.fee_sched, plan.copay_fee_sched, subst_none, tooth, proc.clinic_num, proc.prov_num, plan.plan_num)?;
        }
        if cp.copay_amt != -1.0 {
            cp.copay_amt *= crate::appt_edit::quantity(proc);
        }
        if cp.copay_amt > allowed {
            cp.copay_amt = allowed;
        }
        if cp.copay_override > allowed {
            cp.copay_override = allowed;
        }
        let percent = |d: &InsData| d.percent(&proc_code, &plan.plan_type, plan.plan_num, pat_plan_num);
        let excluded = data.is_excluded(&proc_code, plan.plan_num, pat_plan_num);
        if cp.status == ClaimProcStatus::CapEstimate {
            if cp.copay_amt == -1.0 {
                cp.copay_amt = 0.0;
            }
            if data.uses_ucr_fee_for_exclusions(plan.exclusion_fee_rule) && (excluded || percent(data) == 0) {
                cp.write_off_est = 0.0;
            } else if cp.copay_override != -1.0 {
                cp.write_off_est = cp.base_est - cp.copay_override;
            } else if cp.copay_amt != -1.0 {
                cp.write_off_est = cp.base_est - cp.copay_amt;
            }
            if cp.write_off_est < 0.0 {
                cp.write_off_est = 0.0;
            }
            cp.write_off = cp.write_off_est;
            cp.ded_applied = 0.0;
            cp.ded_est = 0.0;
            cp.percentage = -1;
            cp.percent_override = -1;
            cp.base_est = 0.0;
            cp.ins_est_total = 0.0;
            return Ok(());
        }
        if cp.copay_override != -1.0 {
            cp.base_est -= cp.copay_override;
            cp.ins_est_total -= cp.copay_override;
        } else if cp.copay_amt != -1.0 {
            cp.base_est -= cp.copay_amt;
            cp.ins_est_total -= cp.copay_amt;
        }
        let date_proc = if cp.status == ClaimProcStatus::Estimate { today } else { cp.proc_date };
        if let Some(h) = hist {
            cp.ded_est = data.deductible_by_code(plan, pat_plan_num, date_proc, &proc_code, h, cp.pat_num, today);
        }
        if percent(data) == 0 {
            cp.ded_est = 0.0;
        }
        if cp.ded_est > cp.ins_est_total {
            cp.ded_est = cp.ins_est_total;
        }
        if cp.ded_est_override > cp.ins_est_total {
            cp.ded_est_override = cp.ins_est_total;
        }
        if cp.ded_est_override != -1.0 {
            cp.ins_est_total -= cp.ded_est_override;
        } else if cp.ded_est != -1.0 {
            cp.ins_est_total -= cp.ded_est;
        }
        cp.percentage = if fixed_benefit { 100 } else { percent(data) };
        if cp.percent_override != -1 {
            cp.base_est = cp.base_est * cp.percent_override as f64 / 100.0;
            cp.ins_est_total = cp.ins_est_total * cp.percent_override as f64 / 100.0;
        } else if cp.percentage != -1 {
            cp.base_est = cp.base_est * cp.percentage as f64 / 100.0;
            cp.ins_est_total = cp.ins_est_total * cp.percentage as f64 / 100.0;
        }
        match data.pat_plan_by_num(pat_plan_num) {
            None => {}
            Some(pp) if pp.ordinal == 1 || cp.proc_num == 0 => cp.paid_other_ins = 0.0,
            Some(_) => {
                cp.paid_other_ins = paid_other_tot;
                let ordinal = data.ordinal_of_sub(cp.ins_sub_num);
                let basic = plan.cob_rule == EnumCobRule::Basic || (plan.cob_rule == EnumCobRule::SecondaryMedicaid && ordinal == 2);
                let standard = plan.cob_rule == EnumCobRule::Standard || (plan.cob_rule == EnumCobRule::SecondaryMedicaid && ordinal > 2);
                let tot = if cp.paid_other_ins_override != -1.0 { cp.paid_other_ins_override } else { cp.paid_other_ins };
                if tot != -1.0 {
                    let max = if basic {
                        allowed - tot
                    } else if standard {
                        cp.base_est.min(proc_fee - tot - write_off_other)
                    } else {
                        cp.ins_est_total - tot
                    }
                    .max(0.0);
                    if cp.ins_est_total > max {
                        cp.ins_est_total = max;
                    }
                }
                let base = if cp.paid_other_ins_override != -1.0 { cp.paid_other_ins_override } else { paid_other_base };
                if base != -1.0 {
                    let max = if basic {
                        allowed - base
                    } else if standard {
                        cp.base_est.min(proc_fee - base - write_off_other)
                    } else {
                        cp.base_est - base
                    }
                    .max(0.0);
                    if cp.base_est > max {
                        cp.base_est = max;
                    }
                }
            }
        }
        if excluded {
            cp.base_est = 0.0;
            cp.ins_est_total = 0.0;
            if !cp.estimate_note.is_empty() {
                cp.estimate_note += ", ";
            }
            if data.prefs.ins_plan_exclusions_mark_do_not_bill_ins {
                cp.no_bill_ins = true;
            }
            cp.estimate_note += "Exclusion";
        }
        let mut zero_write_off = false;
        if let Some(h) = hist {
            let (total, note, met) = data.limitation_by_code(plan, pat_plan_num, date_proc, &proc_code, h, cp.pat_num, cp.ins_est_total, age(data.patient.birthdate, today), cp.ins_sub_num, cp.ins_est_total_override, today);
            cp.ins_est_total = total;
            if matches!(met, LimitMet::PeriodMax | LimitMet::FamilyPeriodMax) && cp.ins_est_total <= 0.000_000_1 && data.zero_write_off_on_annual_max(plan) {
                zero_write_off = true;
            } else if met == LimitMet::Aging && data.zero_write_off_on_other_limitation(plan) {
                zero_write_off = true;
            }
            if !note.is_empty() {
                if !cp.estimate_note.is_empty() {
                    cp.estimate_note += ", ";
                }
                cp.estimate_note += &note;
            }
        }
        let ordinal = data.ordinal_of_sub(cp.ins_sub_num);
        if data.uses_ucr_fee_for_exclusions(plan.exclusion_fee_rule) && (excluded || percent(data) == 0) {
            cp.write_off_est = if plan.plan_type == "p" { 0.0 } else { -1.0 };
        } else if plan.cob_rule == EnumCobRule::SecondaryMedicaid && ordinal == 2 {
            cp.write_off_est = (proc_fee - paid_other_tot - write_off_other - cp.ins_est_total).max(0.0);
        } else if plan.plan_type == "p" && !subst_none && !plan.has_ppo_subst_writeoffs && data.substitute_code_num(&proc_code, tooth, plan.plan_num) != code_num {
            cp.write_off_est = -1.0;
        } else if plan.plan_type == "p" {
            let no_subst = self.allowed(data, &proc_code, plan.fee_sched, 0, true, "p", "", proc.prov_num, proc.clinic_num, plan.plan_num)?;
            let mut allowed_no_subst = proc_fee;
            if no_subst != -1.0 {
                let c = no_subst * crate::appt_edit::quantity(proc);
                allowed_no_subst = if c > proc_fee { proc_fee } else { c };
            }
            let normal = (proc_fee - allowed_no_subst).max(0.0);
            let remaining = (proc_fee - paid_other_tot - write_off_other).max(0.0);
            cp.write_off_est = if (!data.prefs.ins_ppo_sec_writeoffs && paid_other_tot > 0.0) || write_off_other > 0.0 {
                0.0
            } else if remaining == 0.0 || normal == 0.0 {
                0.0
            } else if remaining <= normal {
                remaining
            } else if cp.is_overpay {
                0.0
            } else {
                normal
            };
            if paid_other_tot + write_off_other + cp.ins_est_total + cp.write_off_est > proc_fee {
                cp.write_off_est = (proc_fee - paid_other_tot - write_off_other - cp.ins_est_total).max(0.0);
            }
        } else {
            cp.write_off_est = -1.0;
        }
        cp.base_est = round_money(cp.base_est);
        cp.ins_est_total = round_money(cp.ins_est_total);
        cp.ins_pay_est = if eq(cp.ins_est_total_override, -1.0) { cp.ins_est_total } else { cp.ins_est_total_override };
        if zero_write_off && matches!(cp.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist) {
            cp.write_off_est = 0.0;
        }
        Ok(())
    }
}

/// ClaimProcs.ZeroOutClaimProc.
fn zero_out(cp: &mut ClaimProc) {
    cp.allowed_override = -1.0;
    cp.copay_amt = 0.0;
    cp.copay_override = -1.0;
    cp.percentage = -1;
    cp.percent_override = -1;
    cp.ded_est = -1.0;
    cp.ded_est_override = -1.0;
    cp.paid_other_ins = -1.0;
    cp.base_est = 0.0;
    cp.ins_est_total = 0.0;
    cp.ins_est_total_override = -1.0;
    cp.write_off = 0.0;
    cp.paid_other_ins_override = -1.0;
    cp.write_off_est = -1.0;
    cp.write_off_est_override = -1.0;
    cp.estimate_note.clear();
}

/// ClaimProcs.GetWriteOffEstimate.
pub fn write_off_estimate(cp: &ClaimProc) -> f64 {
    if cp.write_off_est_override != -1.0 {
        cp.write_off_est_override
    } else if cp.write_off_est != -1.0 {
        cp.write_off_est
    } else {
        0.0
    }
}

/// ClaimProcs.ComputeSalesTax for an estimate.
fn sales_tax(proc: &Procedure, claim_procs: &[ClaimProc], data: &InsData) -> f64 {
    if !data.code(proc.code_num).is_taxed {
        return 0.0;
    }
    let mut write_off = 0.0;
    for c in claim_procs.iter().filter(|c| c.proc_num == proc.proc_num) {
        if c.status == ClaimProcStatus::Estimate {
            if c.write_off_est_override != -1.0 {
                write_off += c.write_off_est_override;
            } else if c.write_off_est != -1.0 {
                write_off += c.write_off_est;
            }
        } else if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::NotReceived) && c.write_off != -1.0 {
            write_off += c.write_off;
        }
    }
    round_money((proc.proc_fee - write_off) * (data.prefs.sales_tax_percentage / 100.0))
}
