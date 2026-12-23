//! Claim history for insurance estimates: deductibles already met, annual and lifetime maximums, age limits and
//! frequency limits, as 24.3 computes them for the Treatment Plan module and claims (ClaimProcs.GetHistList and
//! GetHistForProc, Benefits.GetDeductibleByCode and GetLimitationByCode, Procedures.HasMetFrequencyLimitation).
use crate::estimates::{tooth, InsData};
use crate::{Result, Session};
use cd_model::*;
use chrono::{Datelike, Months, NaiveDate};
use std::collections::HashSet;

/// What an estimate needs to know of an earlier claim procedure (ClaimProcHist).
#[derive(Clone, Debug, Default)]
pub struct ClaimProcHist {
    pub proc_date: NaiveDate,
    pub str_proc_code: String,
    pub status: ClaimProcStatus,
    /// Paid, or for a claim not yet received, the estimate.
    pub amount: f64,
    /// Deductible applied, or estimated.
    pub deduct: f64,
    pub pat_num: i64,
    pub claim_num: i64,
    pub ins_sub_num: i64,
    pub proc_num: i64,
    pub plan_num: i64,
    pub surf: String,
    pub tooth_range: String,
    pub tooth_num: String,
    pub no_bill_ins: bool,
}

/// The history one estimate is made with: claims sent or paid, and the procedures estimated before it in the same
/// treatment plan (24.3's histList and loopList).
#[derive(Clone, Copy)]
pub struct History<'a> {
    pub hist: &'a [ClaimProcHist],
    pub looped: &'a [ClaimProcHist],
}

/// Which limitation reduced an estimate (LimitationTypeMet).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LimitMet {
    None,
    PeriodMax,
    FamilyPeriodMax,
    Aging,
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap_or_default()
}

pub(crate) fn min_date() -> NaiveDate {
    ymd(1, 1, 1)
}

fn add_years(d: NaiveDate, years: i32) -> NaiveDate {
    if years >= 0 {
        d.checked_add_months(Months::new(years as u32 * 12)).unwrap_or(NaiveDate::MAX)
    } else {
        d.checked_sub_months(Months::new((-years) as u32 * 12)).unwrap_or(min_date())
    }
}

/// BenefitLogic.ComputeRenewDate: the start of the benefit year a date falls in.
pub fn renew_date(as_of: NaiveDate, month_renew: u8, today: NaiveDate) -> NaiveDate {
    if as_of.year() < 1880 {
        return today;
    }
    let m = month_renew as u32;
    if m == 0 {
        return ymd(as_of.year(), 1, 1);
    }
    if m <= as_of.month() {
        ymd(as_of.year(), m, 1)
    } else {
        ymd(as_of.year() - 1, m, 1)
    }
}

/// DateTimeOD.CalculateForEndOfMonthOffset: the earliest date that is still `months` before `date` when counted
/// forward (so the 31st minus a month lands after a short month's end).
pub fn end_of_month_offset(date: NaiveDate, months: u32) -> NaiveDate {
    let mut d = date.checked_sub_months(Months::new(months)).unwrap_or(min_date());
    while d.checked_add_months(Months::new(months)).unwrap_or(NaiveDate::MAX) < date {
        d = d.succ_opt().unwrap_or(d);
    }
    d
}

/// Patients.DateToAge: whole years today, 0 without a birth date.
pub fn age(birth: NaiveDate, today: NaiveDate) -> i32 {
    if birth.year() < 1880 {
        return 0;
    }
    if birth.month() < today.month() || (birth.month() == today.month() && birth.day() <= today.day()) {
        today.year() - birth.year()
    } else {
        today.year() - birth.year() - 1
    }
}

fn applies(b: &Benefit, plan_num: i64, pat_plan_num: i64) -> bool {
    !(b.plan_num == 0 && b.pat_plan_num != pat_plan_num) && !(b.pat_plan_num == 0 && b.plan_num != plan_num)
}

fn is_frequency_qualifier(q: BenefitQuantity) -> bool {
    matches!(q, BenefitQuantity::NumberOfServices | BenefitQuantity::Months | BenefitQuantity::Years)
}

/// Benefits.IsFrequencyLimitation.
pub fn is_frequency_limitation(b: &Benefit, quantity_required: bool) -> bool {
    if b.benefit_type != InsBenefitType::Limitations || b.monetary_amt != -1.0 || b.percent != -1 {
        return false;
    }
    match b.quantity_qualifier {
        BenefitQuantity::Months | BenefitQuantity::Years => {
            if b.time_period != BenefitTimePeriod::None {
                return false;
            }
        }
        BenefitQuantity::NumberOfServices => {
            if !matches!(b.time_period, BenefitTimePeriod::ServiceYear | BenefitTimePeriod::CalendarYear | BenefitTimePeriod::NumberInLast12Months) {
                return false;
            }
        }
        _ => return false,
    }
    if b.coverage_level != BenefitCoverageLevel::None {
        return false;
    }
    !(quantity_required && b.quantity == 0)
}

/// Benefits.IsAgeLimit: a code group's age limit.
fn is_age_limit(b: &Benefit) -> bool {
    b.code_group_num != 0
        && b.benefit_type == InsBenefitType::Limitations
        && b.monetary_amt == -1.0
        && b.pat_plan_num == 0
        && b.percent == -1
        && b.quantity_qualifier == BenefitQuantity::AgeLimit
        && b.coverage_level == BenefitCoverageLevel::None
}

fn time_note(b: &Benefit, lifetime: &str, annual: &str) -> String {
    if b.time_period == BenefitTimePeriod::Lifetime {
        lifetime.into()
    } else if matches!(b.time_period, BenefitTimePeriod::CalendarYear | BenefitTimePeriod::ServiceYear) {
        annual.into()
    } else {
        String::new()
    }
}

/// Tooth.IsMaxillary.
fn is_maxillary(t: &str) -> bool {
    tooth::is_valid(t) && (1..=16).contains(&tooth::to_int(t))
}

/// Procedures.IsSameProcedureArea: whether an earlier procedure was on the same teeth, surfaces or arch, as far as the
/// frequency limit's treatment area cares.
#[allow(clippy::too_many_arguments)]
pub fn is_same_procedure_area(hist_tooth: &str, cur_tooth: &str, hist_range: &str, cur_range: &str, hist_surf: &str, cur_surf: &str, cur_area: TreatmentArea, ben_area: TreatmentArea) -> bool {
    if hist_tooth.is_empty() && cur_tooth.is_empty() && hist_range.is_empty() && cur_range.is_empty() && hist_surf.is_empty() && cur_surf.is_empty() {
        return true;
    }
    if ben_area == TreatmentArea::Mouth {
        return true;
    }
    let split = |s: &str| -> Vec<String> { s.split(',').filter(|x| !x.is_empty()).map(String::from).collect() };
    let upper: Vec<String> = (1..=16).map(|n| n.to_string()).collect();
    let lower: Vec<String> = (17..=32).map(|n| n.to_string()).collect();
    let mut hr = split(hist_range);
    let mut cr = split(cur_range);
    if ben_area == TreatmentArea::ToothRange {
        if hr.is_empty() && hist_surf == "U" {
            hr = upper.clone();
        } else if hr.is_empty() && hist_surf == "L" {
            hr = lower.clone();
        } else if cr.is_empty() && cur_surf == "U" {
            cr = upper;
        } else if cr.is_empty() && cur_surf == "L" {
            cr = lower;
        }
    }
    let overlap = hr.iter().any(|h| cr.contains(h));
    let cur_in_hist = hr.iter().any(|y| !y.is_empty() && y == cur_tooth);
    let hist_in_cur = !hist_tooth.trim().is_empty() && cr.iter().any(|c| c == hist_tooth);
    let same_tooth = !cur_tooth.trim().is_empty() && hist_tooth == cur_tooth;
    let mut hs = hist_surf.to_string();
    let mut cs = cur_surf.to_string();
    if ben_area == TreatmentArea::Arch {
        if hs.is_empty() && !hr.is_empty() {
            hs = if is_maxillary(&hr[0]) { "U" } else { "L" }.into();
        }
        if cs.is_empty() && !cr.is_empty() {
            cs = if is_maxillary(&cr[0]) { "U" } else { "L" }.into();
        }
    }
    let same_surf = hs == cs;
    match ben_area {
        TreatmentArea::Arch => same_surf,
        TreatmentArea::Tooth => same_tooth,
        TreatmentArea::ToothRange => overlap,
        _ => same_surf && (same_tooth || hist_in_cur || cur_in_hist || overlap || matches!(cur_area, TreatmentArea::Arch | TreatmentArea::Quad | TreatmentArea::Sextant)),
    }
}

impl InsData {
    /// ProcedureCodes.GetStringProcCode: "" for none.
    pub(crate) fn str_code(&self, code_num: i64) -> String {
        if code_num == 0 {
            return String::new();
        }
        self.codes.get(&code_num).map(|c| c.proc_code.clone()).unwrap_or_default()
    }

    /// ProcedureCodes.GetCodeNumsForProcCodes: codes listed by comma, with D-code ranges like D0210-D0277.
    pub(crate) fn code_nums_for_proc_codes(&self, list: &str) -> Vec<i64> {
        let mut codes: Vec<String> = list.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let dashed: Vec<String> = codes.iter().filter(|x| x.contains('-')).cloned().collect();
        for d in dashed {
            let parts: Vec<&str> = d.split('-').filter(|x| !x.is_empty()).collect();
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
            if let Some(i) = codes.iter().position(|x| *x == d) {
                codes.remove(i);
            }
        }
        let set: HashSet<&str> = codes.iter().map(String::as_str).collect();
        self.codes.values().filter(|c| set.contains(c.proc_code.as_str())).map(|c| c.code_num).collect()
    }

    /// CodeGroups.GetCodeNums.
    fn code_group_code_nums(&self, code_group_num: i64) -> Vec<i64> {
        self.code_groups.iter().find(|g| g.code_group_num == code_group_num).map(|g| self.code_nums_for_proc_codes(&g.proc_codes)).unwrap_or_default()
    }

    /// Benefits.IsFrequencyLimitationForCodeGroupFixed.
    fn is_fixed_group_frequency(&self, b: &Benefit, fixed: EnumCodeGroupFixed, pat_plan_num: i64, quantity_required: bool) -> bool {
        let Some(group) = self.code_groups.iter().find(|g| !g.is_hidden && g.code_group_fixed == fixed) else { return false };
        if b.code_group_num != group.code_group_num && !self.code_nums_for_proc_codes(&group.proc_codes).contains(&b.code_num) {
            return false;
        }
        if b.pat_plan_num > 0 && b.pat_plan_num != pat_plan_num {
            return false;
        }
        is_frequency_limitation(b, quantity_required)
    }

    /// ProcedureCodes.GetCodeNumsForAllLimitations: the codes any frequency limit counts.
    fn code_nums_for_all_limitations(&self, benefits: &[&Benefit], pat_plan_num: i64) -> Vec<i64> {
        let limits: Vec<&Benefit> = benefits.iter().copied().filter(|b| is_frequency_limitation(b, false)).collect();
        let mut out = vec![];
        let mut seen_fixed: Vec<EnumCodeGroupFixed> = vec![];
        for (fixed, pref) in &self.prefs.ins_hist_codes {
            // Only bitewings, panos and exams count a limit without a quantity.
            let qty = !matches!(*fixed, EnumCodeGroupFixed::BW | EnumCodeGroupFixed::PanoFMX | EnumCodeGroupFixed::Exam);
            let has = seen_fixed.contains(fixed) || limits.iter().any(|b| self.is_fixed_group_frequency(b, *fixed, pat_plan_num, qty));
            if has {
                seen_fixed.push(*fixed);
                out.extend(self.code_nums_for_proc_codes(pref));
            }
        }
        for b in &limits {
            if b.code_num > 0 {
                out.push(b.code_num);
            } else if b.code_group_num > 0 {
                out.extend(self.code_group_code_nums(b.code_group_num));
            }
        }
        out
    }

    /// CovCats.GetEbenCat among the categories shown.
    fn eben_cat(&self, cov_cat_num: i64) -> EbenefitCategory {
        self.cov_cats.iter().filter(|c| !c.is_hidden).find(|c| c.cov_cat_num == cov_cat_num).map_or(EbenefitCategory::None, |c| c.ebenefit_cat)
    }

    /// CovCats.GetForEbenCat(General).
    fn general_cat(&self) -> Option<i64> {
        self.cov_cats.iter().filter(|c| !c.is_hidden).find(|c| c.ebenefit_cat == EbenefitCategory::General).map(|c| c.cov_cat_num)
    }

    /// Benefits.IsCodeInGeneralSpan: true when there is no General category.
    fn in_general_span(&self, proc_code: &str) -> bool {
        match self.general_cat() {
            None => true,
            Some(cat) => self.in_spans(proc_code, cat),
        }
    }

    fn group_contains(&self, code_group_num: i64, proc_code: &str) -> bool {
        self.in_code_group(proc_code, code_group_num)
    }

    /// Benefits.GetDeductibleByCode: the deductible still to meet for a code, after what the history and the plan's
    /// earlier procedures used, held to the family deductible.
    #[allow(clippy::too_many_arguments)]
    pub fn deductible_by_code(&self, plan: &InsPlan, pat_plan_num: i64, date_proc: NaiveDate, proc_code: &str, h: History, pat_num: i64, today: NaiveDate) -> f64 {
        let plan_num = plan.plan_num;
        if self.is_excluded(proc_code, plan_num, pat_plan_num) {
            return 0.0;
        }
        let short: Vec<&Benefit> = self
            .benefits
            .iter()
            .filter(|b| applies(b, plan_num, pat_plan_num))
            .filter(|b| b.benefit_type == InsBenefitType::Deductible)
            .filter(|b| matches!(b.time_period, BenefitTimePeriod::CalendarYear | BenefitTimePeriod::ServiceYear | BenefitTimePeriod::Lifetime))
            .collect();
        let pick = |family: bool| -> (Option<&Benefit>, Option<&Benefit>) {
            let lvl = |b: &Benefit| (b.coverage_level == BenefitCoverageLevel::Family) == family;
            let mut general: Option<&Benefit> = None;
            let mut best: Option<&Benefit> = None;
            for b in short.iter().copied().filter(|b| lvl(b) && b.code_num <= 0 && b.code_group_num <= 0) {
                if b.cov_cat_num == 0 {
                    best = Some(b);
                    general = Some(b);
                }
            }
            for b in short.iter().copied().filter(|b| lvl(b) && b.code_num <= 0 && b.code_group_num <= 0 && b.cov_cat_num != 0) {
                if !self.in_spans(proc_code, b.cov_cat_num) {
                    continue;
                }
                match best {
                    Some(cur) if cur.cov_cat_num != 0 => {
                        if self.cov_cat_order_short(b.cov_cat_num) > self.cov_cat_order_short(cur.cov_cat_num) {
                            best = Some(b);
                        }
                    }
                    _ => best = Some(b),
                }
            }
            for b in short.iter().copied().filter(|b| lvl(b) && b.code_num <= 0 && b.cov_cat_num <= 0 && b.code_group_num != 0) {
                if !self.group_contains(b.code_group_num, proc_code) {
                    continue;
                }
                match best {
                    Some(cur) if cur.code_group_num != 0 => {
                        if b.monetary_amt > cur.monetary_amt {
                            best = Some(b);
                        }
                    }
                    _ => best = Some(b),
                }
            }
            for b in short.iter().copied().filter(|b| lvl(b) && b.code_num != 0 && b.code_group_num <= 0) {
                if proc_code == self.str_code(b.code_num) {
                    best = Some(b);
                }
            }
            (best, general)
        };
        let (ind, ind_general) = pick(false);
        let (fam, fam_general) = pick(true);
        let Some(ind) = ind.filter(|b| b.monetary_amt != -1.0 && b.monetary_amt != 0.0) else { return 0.0 };
        let pat_hist: Vec<&ClaimProcHist> = h.hist.iter().filter(|x| x.pat_num == pat_num).collect();
        let mut ret = self.deductible_remaining(plan, date_proc, Some(ind), ind_general, &pat_hist, today);
        // A diagnostic deductible also counts preventive codes and the other way round, when the plan has both.
        let mut other_spans_cat: Option<i64> = None;
        let ind_cat = self.eben_cat(ind.cov_cat_num);
        let want = if ind_cat == EbenefitCategory::Diagnostic {
            Some(EbenefitCategory::RoutinePreventive)
        } else if ind_cat == EbenefitCategory::RoutinePreventive {
            Some(EbenefitCategory::Diagnostic)
        } else {
            None
        };
        if let Some(want) = want {
            for b in &short {
                if b.coverage_level == BenefitCoverageLevel::Individual && self.eben_cat(b.cov_cat_num) == want {
                    other_spans_cat = Some(b.cov_cat_num);
                }
            }
        }
        let matches_ben = |b: &Benefit, code: &str, other: Option<i64>| -> bool {
            if b.code_num != 0 {
                self.str_code(b.code_num) == code
            } else if b.code_group_num != 0 {
                self.in_code_group(code, b.code_group_num)
            } else if b.cov_cat_num != 0 {
                self.in_spans(code, b.cov_cat_num) || other.is_some_and(|c| self.in_spans(code, c))
            } else {
                true
            }
        };
        for l in h.looped {
            if l.plan_num != plan_num || l.pat_num != pat_num || !matches_ben(ind, &l.str_proc_code, other_spans_cat) || l.deduct == -1.0 {
                continue;
            }
            ret -= l.deduct;
        }
        if ret <= 0.0 {
            return 0.0;
        }
        let used_in_loop: f64 = h.looped.iter().filter(|x| x.plan_num == plan_num && x.pat_num == pat_num).map(|x| x.deduct.max(0.0)).sum();
        if let Some(g) = ind_general {
            if ret + used_in_loop > g.monetary_amt {
                ret = g.monetary_amt - used_in_loop;
            }
        }
        if (fam.is_none() && fam_general.is_none()) || (fam.map(|b| b.monetary_amt) == Some(-1.0) && fam_general.map(|b| b.monetary_amt) == Some(-1.0)) {
            return ret;
        }
        let all: Vec<&ClaimProcHist> = h.hist.iter().collect();
        let mut ded_fam = self.deductible_remaining(plan, date_proc, fam, fam_general, &all, today);
        // 24.3 reads the family benefit here without checking it; a family general deductible always sets it too.
        if let Some(fam) = fam {
            for l in h.looped {
                if l.plan_num != plan_num || !matches_ben(fam, &l.str_proc_code, None) || l.deduct == -1.0 {
                    continue;
                }
                ded_fam -= l.deduct;
            }
        }
        if ded_fam <= 0.0 {
            return 0.0;
        }
        if ret > ded_fam {
            return ded_fam;
        }
        ret
    }

    /// Benefits.GetDeductibleRemainingHelper: what is left of a deductible after the benefit year's history.
    fn deductible_remaining(&self, plan: &InsPlan, date_proc: NaiveDate, ind: Option<&Benefit>, general: Option<&Benefit>, hist: &[&ClaimProcHist], today: NaiveDate) -> f64 {
        let Some(ind) = ind else { return 0.0 };
        let start = renew_date(date_proc, plan.month_renew, today);
        let end = add_years(start, 1).pred_opt().unwrap_or(start);
        let mut general_used = 0.0;
        let mut category_used = 0.0;
        for x in hist {
            if x.plan_num != plan.plan_num || x.proc_date < start || x.proc_date > end || x.deduct == -1.0 {
                continue;
            }
            if ind.cov_cat_num > 0 && self.in_spans(&x.str_proc_code, ind.cov_cat_num) {
                category_used += x.deduct;
            }
            if ind.code_group_num > 0 && self.in_code_group(&x.str_proc_code, ind.code_group_num) {
                category_used += x.deduct;
            }
            general_used += x.deduct;
        }
        let general_remain = general.map(|g| (g.monetary_amt - general_used).max(0.0));
        let category_remain = if ind.cov_cat_num > 0 || ind.code_num > 0 || ind.code_group_num > 0 { Some((ind.monetary_amt - category_used).max(0.0)) } else { None };
        match (general_remain, category_remain) {
            (Some(g), Some(c)) => g.min(c),
            (Some(g), None) => g,
            (None, Some(c)) => (c - general_used).max(0.0),
            (None, None) => 0.0,
        }
    }

    /// Benefits.TighterLimitExists: whether an earlier payment falls under a narrower maximum than this one, which then
    /// counts it instead.
    fn tighter_limit_exists(&self, short: &[&Benefit], ben: &Benefit, x: &ClaimProcHist) -> bool {
        if x.str_proc_code.is_empty() || ben.code_num != 0 {
            return false;
        }
        for b in short {
            if b.benefit_num == ben.benefit_num || b.quantity_qualifier != BenefitQuantity::None {
                continue;
            }
            if b.code_num != 0 {
                if b.code_num == self.code_num(&x.str_proc_code) {
                    return true;
                }
                continue;
            }
            if b.code_group_num != 0 {
                if !self.in_code_group(&x.str_proc_code, b.code_group_num) {
                    continue;
                }
                if ben.cov_cat_num != 0 {
                    return true;
                }
                if ben.code_group_num != 0 && b.monetary_amt < ben.monetary_amt {
                    return true;
                }
                continue;
            }
            if b.cov_cat_num == 0 {
                continue;
            }
            if ben.cov_cat_num != 0 {
                let order_ben = self.cov_cat_order_short(ben.cov_cat_num);
                let order_test = self.cov_cat_order_short(b.cov_cat_num);
                if order_ben != -1 && order_test < order_ben {
                    continue;
                }
            }
            if self.in_spans(&x.str_proc_code, b.cov_cat_num) {
                return true;
            }
        }
        false
    }

    /// Whether a history line counts toward a maximum limited to one code, code group or category. A payment not
    /// attached to a procedure counts toward the General category.
    fn counts_toward(&self, b: &Benefit, code: &str) -> bool {
        if b.code_num != 0 {
            self.str_code(b.code_num) == code
        } else if b.code_group_num != 0 {
            self.in_code_group(code, b.code_group_num)
        } else if b.cov_cat_num != 0 {
            if code.is_empty() {
                self.eben_cat(b.cov_cat_num) == EbenefitCategory::General
            } else {
                self.in_spans(code, b.cov_cat_num)
            }
        } else {
            true
        }
    }

    /// Benefits.GetLimitationByCode: the estimate held to the remaining individual and family maximums, or zero past an
    /// age limit, with the note 24.3 writes.
    #[allow(clippy::too_many_arguments)]
    pub fn limitation_by_code(&self, plan: &InsPlan, pat_plan_num: i64, date_proc: NaiveDate, proc_code: &str, h: History, pat_num: i64, ins_est_total: f64, patient_age: i32, ins_sub_num: i64, ins_est_total_override: f64, today: NaiveDate) -> (f64, String, LimitMet) {
        let plan_num = plan.plan_num;
        let short: Vec<&Benefit> = self.benefits.iter().filter(|b| applies(b, plan_num, pat_plan_num)).filter(|b| b.benefit_type == InsBenefitType::Limitations).collect();
        let age_note = |q: u8| (0.0, format!("Age limitation: {q}"), LimitMet::Aging);
        // The individual limit.
        let mut ind: Option<&Benefit> = None;
        let indiv = |b: &&&Benefit| b.coverage_level != BenefitCoverageLevel::Family;
        for b in short.iter().filter(indiv).filter(|b| b.code_group_num <= 0 && b.code_num <= 0 && b.cov_cat_num == 0) {
            if self.in_general_span(proc_code) {
                ind = Some(b);
            }
        }
        for b in short.iter().filter(indiv).filter(|b| b.code_group_num <= 0 && b.code_num <= 0 && b.cov_cat_num != 0) {
            if !self.in_spans(proc_code, b.cov_cat_num) || is_frequency_qualifier(b.quantity_qualifier) {
                continue;
            }
            if b.quantity_qualifier == BenefitQuantity::AgeLimit && b.quantity > 0 {
                if patient_age > b.quantity as i32 {
                    return age_note(b.quantity);
                }
                continue;
            }
            match ind {
                Some(cur) if cur.cov_cat_num != 0 => {
                    if self.cov_cat_order_short(b.cov_cat_num) > self.cov_cat_order_short(cur.cov_cat_num) {
                        ind = Some(b);
                    }
                }
                _ => ind = Some(b),
            }
        }
        for b in short.iter().filter(indiv).filter(|b| b.cov_cat_num <= 0 && b.code_num <= 0 && b.code_group_num != 0) {
            if is_frequency_qualifier(b.quantity_qualifier) || !self.group_contains(b.code_group_num, proc_code) {
                continue;
            }
            if b.quantity_qualifier == BenefitQuantity::AgeLimit && b.quantity > 0 {
                if patient_age > b.quantity as i32 {
                    return age_note(b.quantity);
                }
                continue;
            }
            match ind {
                Some(cur) if cur.code_group_num > 0 => {
                    if b.monetary_amt < cur.monetary_amt {
                        ind = Some(b);
                    }
                }
                _ => ind = Some(b),
            }
        }
        for b in short.iter().filter(indiv).filter(|b| b.code_group_num <= 0 && b.code_num != 0) {
            if proc_code != self.str_code(b.code_num) || is_frequency_qualifier(b.quantity_qualifier) {
                continue;
            }
            if b.quantity_qualifier == BenefitQuantity::AgeLimit && b.quantity > 0 {
                if patient_age > b.quantity as i32 {
                    return age_note(b.quantity);
                }
            } else {
                ind = Some(b);
            }
        }
        // Age limits of every code group holding the code, hidden ones too.
        for g in &self.code_groups {
            if !g.proc_codes.contains(proc_code) {
                continue;
            }
            if let Some(b) = short.iter().find(|x| x.code_group_num == g.code_group_num && is_age_limit(x)) {
                if b.quantity > 0 && patient_age > b.quantity as i32 {
                    return age_note(b.quantity);
                }
            }
        }
        // The family limit.
        let mut fam: Option<&Benefit> = None;
        let family = |b: &&&Benefit| b.coverage_level == BenefitCoverageLevel::Family;
        for b in short.iter().filter(family).filter(|b| b.code_group_num <= 0 && b.code_num <= 0 && b.cov_cat_num == 0) {
            if self.in_general_span(proc_code) {
                fam = Some(b);
            }
        }
        for b in short.iter().filter(family).filter(|b| b.code_group_num <= 0 && b.code_num <= 0 && b.cov_cat_num != 0) {
            if !self.in_spans(proc_code, b.cov_cat_num) {
                continue;
            }
            match fam {
                Some(cur) if cur.cov_cat_num != 0 => {
                    if self.cov_cat_order_short(b.cov_cat_num) > self.cov_cat_order_short(cur.cov_cat_num) {
                        fam = Some(b);
                    }
                }
                _ => fam = Some(b),
            }
        }
        for b in short.iter().filter(family).filter(|b| b.cov_cat_num <= 0 && b.code_num <= 0 && b.code_group_num != 0) {
            if is_frequency_qualifier(b.quantity_qualifier) || !self.group_contains(b.code_group_num, proc_code) {
                continue;
            }
            if b.quantity_qualifier == BenefitQuantity::AgeLimit && b.quantity > 0 {
                if patient_age > b.quantity as i32 {
                    return age_note(b.quantity);
                }
                continue;
            }
            match fam {
                Some(cur) if cur.code_group_num > 0 => {
                    if b.monetary_amt < cur.monetary_amt {
                        fam = Some(b);
                    }
                }
                _ => fam = Some(b),
            }
        }
        for b in short.iter().filter(family).filter(|b| b.code_group_num <= 0 && b.code_num != 0) {
            if proc_code == self.str_code(b.code_num) {
                fam = Some(b);
            }
        }
        let none_or_zero = |b: Option<&Benefit>| b.is_none_or(|b| b.monetary_amt == -1.0 || b.monetary_amt == 0.0);
        if none_or_zero(ind) && none_or_zero(fam) {
            return (ins_est_total, String::new(), LimitMet::None);
        }
        let mut note = String::new();
        let mut met = LimitMet::None;
        let mut max_ind = ind.map_or(0.0, |b| b.monetary_amt);
        let mut start = renew_date(date_proc, plan.month_renew, today);
        let end = add_years(start, 1).pred_opt().unwrap_or(start);
        if let Some(ind) = ind {
            if ind.time_period == BenefitTimePeriod::Lifetime {
                start = min_date();
            }
            for x in h.hist {
                if x.ins_sub_num != ins_sub_num || x.proc_date < start || x.proc_date > end || x.pat_num != pat_num {
                    continue;
                }
                if !self.counts_toward(ind, &x.str_proc_code) || self.tighter_limit_exists(&short, ind, x) {
                    continue;
                }
                max_ind -= x.amount;
            }
            for x in h.looped {
                if x.ins_sub_num != ins_sub_num || x.pat_num != pat_num {
                    continue;
                }
                if ind.code_num == 0 && ind.code_group_num == 0 && ind.cov_cat_num == 0 {
                    // A maximum entered without a category still leaves out codes outside General, like ortho.
                    if let Some(cat) = self.general_cat() {
                        if !x.str_proc_code.is_empty() && !self.in_spans(&x.str_proc_code, cat) {
                            continue;
                        }
                    }
                } else if !self.counts_toward(ind, &x.str_proc_code) {
                    continue;
                }
                if self.tighter_limit_exists(&short, ind, x) {
                    continue;
                }
                max_ind -= x.amount;
            }
            if ind.monetary_amt != -1.0 && max_ind <= 0.0 {
                note += &time_note(ind, "Over lifetime max", "Over annual max");
                return (0.0, note, LimitMet::PeriodMax);
            }
        }
        let mut ret = ins_est_total;
        let ind_amt = ind.filter(|b| b.monetary_amt != -1.0);
        if ind_amt.is_some() && max_ind < ins_est_total {
            ret = max_ind;
        }
        let mut remaining_override = ins_est_total_override;
        if ind_amt.is_some() && max_ind < ins_est_total_override {
            remaining_override = max_ind;
        }
        let Some(fam) = fam.filter(|b| b.monetary_amt != -1.0) else {
            if (ins_est_total_override == -1.0 && ret != ins_est_total) || (ins_est_total_override != -1.0 && remaining_override != ins_est_total_override) {
                if let Some(ind) = ind {
                    note += &time_note(ind, "Over lifetime max", "Over annual max");
                }
                met = LimitMet::PeriodMax;
            }
            return (ret, note, met);
        };
        let mut max_fam = fam.monetary_amt;
        let fam_counts = |x: &ClaimProcHist| -> bool {
            if !self.counts_toward(fam, &x.str_proc_code) {
                return false;
            }
            // An umbrella family maximum leaves out codes outside General.
            !(fam.cov_cat_num == 0 && !self.in_general_span(&x.str_proc_code) && !x.str_proc_code.is_empty())
        };
        for x in h.hist {
            if x.proc_date < start || x.proc_date > end || x.plan_num != plan_num || !fam_counts(x) {
                continue;
            }
            max_fam -= x.amount;
        }
        for x in h.looped {
            if x.plan_num != plan_num || !fam_counts(x) {
                continue;
            }
            max_fam -= x.amount;
        }
        let fam_note = |ind: Option<&Benefit>| -> String {
            match ind.filter(|b| b.monetary_amt != -1.0) {
                None => "Over family max".into(),
                Some(b) => time_note(b, "Over family lifetime max", "Over family annual max"),
            }
        };
        if max_fam <= 0.0 {
            note += &fam_note(ind);
            return (0.0, note, LimitMet::FamilyPeriodMax);
        }
        if ind_amt.is_none() || max_fam < max_ind {
            if ins_est_total_override == -1.0 {
                if max_fam < ret {
                    note += &fam_note(ind);
                    return (max_fam, note, LimitMet::FamilyPeriodMax);
                }
            } else {
                if max_fam < remaining_override {
                    note += &fam_note(ind);
                    met = LimitMet::FamilyPeriodMax;
                }
                if max_fam < ret {
                    return (max_fam, note, met);
                }
            }
        }
        let ind_note = |ind: Option<&Benefit>| -> String {
            match ind.filter(|b| b.monetary_amt != -1.0) {
                None => "Over annual max".into(),
                Some(b) => time_note(b, "Over lifetime max", "Over annual max"),
            }
        };
        if ins_est_total_override == -1.0 {
            if ret < ins_est_total {
                note += &ind_note(ind);
                met = LimitMet::PeriodMax;
            }
        } else if remaining_override < ins_est_total_override {
            note += &ind_note(ind);
            met = LimitMet::PeriodMax;
        }
        (ret, note, met)
    }

    /// Procedures.HasMetFrequencyLimitation: whether a frequency limit on the code is used up in its period.
    #[allow(clippy::too_many_arguments)]
    pub fn has_met_frequency_limitation(&self, cp: &ClaimProc, h: Option<History>, proc: &Procedure, code: &ProcedureCode, plan: &InsPlan, pat_plan: Option<&PatPlan>, today: NaiveDate) -> bool {
        let Some(h) = h else { return false };
        if !self.prefs.ins_checks_frequency || proc.proc_date.year() < 1880 || cp.no_bill_ins {
            return false;
        }
        let all: Vec<&ClaimProcHist> = h.hist.iter().chain(h.looped.iter()).filter(|x| !x.no_bill_ins).filter(|x| !(x.proc_num == cp.proc_num && x.claim_num == cp.claim_num)).collect();
        let pat_plan_num = pat_plan.map_or(0, |p| p.pat_plan_num);
        let mut matching: Vec<(&Benefit, Vec<String>)> = vec![];
        for b in &self.benefits {
            if b.code_num == 0 && b.code_group_num == 0 {
                continue;
            }
            if !applies(b, plan.plan_num, pat_plan_num) {
                continue;
            }
            if b.plan_num != plan.plan_num && b.pat_plan_num != pat_plan_num && pat_plan_num != 0 {
                continue;
            }
            if !is_frequency_limitation(b, false) {
                continue;
            }
            let mut code_nums: Vec<i64> = vec![];
            let mut proc_codes: Vec<String> = vec![];
            if b.code_num > 0 {
                code_nums.push(b.code_num);
                proc_codes.push(self.str_code(b.code_num));
            } else if b.code_group_num > 0 {
                code_nums = self.code_group_code_nums(b.code_group_num);
                proc_codes = self.codes.values().filter(|c| code_nums.contains(&c.code_num)).map(|c| c.proc_code.clone()).collect();
            }
            proc_codes.retain(|x| !x.trim().is_empty());
            code_nums.retain(|x| *x != 0);
            if code_nums.is_empty() || !code_nums.contains(&proc.code_num) {
                continue;
            }
            matching.push((b, proc_codes));
        }
        if matching.iter().any(|(b, _)| b.pat_plan_num != 0) {
            matching.retain(|(b, _)| b.pat_plan_num != 0);
        }
        for (b, codes) in &matching {
            let rows: Vec<&&ClaimProcHist> = all
                .iter()
                .filter(|x| {
                    x.pat_num == proc.pat_num
                        && matches!(x.status, ClaimProcStatus::Received | ClaimProcStatus::InsHist | ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::Supplemental)
                        && x.ins_sub_num == cp.ins_sub_num
                        && codes.contains(&x.str_proc_code)
                        && is_same_procedure_area(&x.tooth_num, &proc.tooth_num, &x.tooth_range, &proc.tooth_range, &x.surf, &proc.surf, code.treat_area, b.treat_area)
                })
                .collect();
            let limit: i32;
            let lower: NaiveDate;
            let upper: NaiveDate;
            let mut lower_inclusive = true;
            match b.quantity_qualifier {
                BenefitQuantity::Months | BenefitQuantity::Years => {
                    limit = 1;
                    let months = if b.quantity_qualifier == BenefitQuantity::Months { b.quantity as u32 } else { b.quantity as u32 * 12 };
                    lower = end_of_month_offset(proc.proc_date, months);
                    upper = NaiveDate::MAX;
                }
                BenefitQuantity::NumberOfServices => {
                    limit = b.quantity as i32;
                    let mut lo;
                    if b.time_period == BenefitTimePeriod::NumberInLast12Months {
                        lo = end_of_month_offset(proc.proc_date, 12);
                        lower_inclusive = false;
                    } else {
                        lo = ymd(proc.proc_date.year(), 1, 1);
                        if b.time_period == BenefitTimePeriod::ServiceYear {
                            let mut ins_plan = self.plans.iter().find(|p| p.plan_num == b.plan_num);
                            if !self.subs.is_empty() && pat_plan_num != 0 && b.pat_plan_num == pat_plan_num {
                                let Some(sub) = pat_plan.and_then(|pp| self.subs.iter().find(|s| s.ins_sub_num == pp.ins_sub_num)) else { continue };
                                ins_plan = self.plans.iter().find(|p| p.plan_num == sub.plan_num);
                            }
                            let Some(ins_plan) = ins_plan else { continue };
                            lo = ymd(proc.proc_date.year(), ins_plan.month_renew.max(1) as u32, 1);
                            if proc.proc_date <= lo && lo > today {
                                lo = add_years(lo, -1);
                            }
                        }
                    }
                    lower = lo;
                    upper = add_years(lo, 1);
                }
                _ => continue,
            }
            let mut procs: HashSet<i64> = HashSet::new();
            for x in rows {
                let after = if lower_inclusive { x.proc_date >= lower } else { x.proc_date > lower };
                if after && x.proc_date <= upper && (x.amount != 0.0 || x.status == ClaimProcStatus::InsHist) {
                    procs.insert(x.proc_num);
                }
            }
            if procs.len() as i32 >= limit {
                return true;
            }
        }
        false
    }
}

impl Session {
    /// ClaimProcs.GetHistList: the patient's claim procedures sent, paid or recorded as history, from the start of each
    /// plan's benefit year (or further back for frequency limits, or all of it for lifetime benefits). Family members'
    /// are included for plans with family benefits.
    pub fn hist_list(&mut self, data: &InsData, pat_num: i64, date_proc: NaiveDate, exclude_claim: i64) -> Result<Vec<ClaimProcHist>> {
        let today = self.today();
        let mut out = vec![];
        // Like 24.3, the frequency limits gather across the plans as the loop goes.
        let mut limits: Vec<&Benefit> = vec![];
        for pp in &data.pat_plans {
            let sub = data.sub(pp.ins_sub_num);
            let Some(plan) = data.plan(sub.plan_num) else { continue };
            let mut fam = false;
            let mut life = false;
            for b in &data.benefits {
                if !applies(b, plan.plan_num, pp.pat_plan_num) {
                    continue;
                }
                if b.time_period == BenefitTimePeriod::Lifetime {
                    life = true;
                }
                if b.coverage_level == BenefitCoverageLevel::Family {
                    fam = true;
                }
                if b.benefit_type == InsBenefitType::Limitations
                    && b.monetary_amt == -1.0
                    && b.percent == -1
                    && matches!(b.quantity_qualifier, BenefitQuantity::Months | BenefitQuantity::Years | BenefitQuantity::NumberOfServices)
                {
                    limits.push(b);
                }
            }
            let mut start = if life { ymd(1880, 1, 1) } else { renew_date(date_proc, plan.month_renew, today) };
            let renew = start;
            if !limits.is_empty() && date_proc != min_date() {
                for b in &limits {
                    let d = match b.quantity_qualifier {
                        BenefitQuantity::Months => end_of_month_offset(date_proc, b.quantity as u32),
                        BenefitQuantity::Years => end_of_month_offset(date_proc, b.quantity as u32 * 12),
                        BenefitQuantity::NumberOfServices => end_of_month_offset(date_proc, 12),
                        _ => date_proc,
                    };
                    if d < start {
                        start = d;
                    }
                }
            }
            // NotReceived, Adjustment, Received, InsHist and Supplemental.
            let mut sql = format!("WHERE InsSubNum = {} AND ProcDate >= '{}' AND Status IN (0,3,1,9,4)", pp.ins_sub_num, start.format("%Y-%m-%d"));
            if !fam {
                sql += &format!(" AND PatNum = {pat_num}");
            }
            if exclude_claim != -1 {
                sql += &format!(" AND ClaimNum != {exclude_claim}");
            }
            let rows = self.db.select::<ClaimProc>(&sql, ())?;
            let proc_nums: Vec<String> = rows.iter().filter(|r| r.proc_num != 0).map(|r| r.proc_num.to_string()).collect::<HashSet<_>>().into_iter().collect();
            let procs: Vec<Procedure> = if proc_nums.is_empty() { vec![] } else { self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({})", proc_nums.join(",")), ())? };
            let limit_codes = data.code_nums_for_all_limitations(&limits, pp.pat_plan_num);
            for r in rows {
                let p = procs.iter().find(|p| p.proc_num == r.proc_num);
                let code_num = p.map_or(0, |p| p.code_num);
                if r.proc_date < renew && !limit_codes.contains(&code_num) {
                    continue;
                }
                out.push(ClaimProcHist {
                    proc_date: r.proc_date,
                    str_proc_code: data.str_code(code_num),
                    status: r.status,
                    amount: if r.status == ClaimProcStatus::NotReceived { r.ins_pay_est } else { r.ins_pay_amt },
                    deduct: r.ded_applied,
                    pat_num: r.pat_num,
                    claim_num: r.claim_num,
                    ins_sub_num: r.ins_sub_num,
                    proc_num: r.proc_num,
                    plan_num: plan.plan_num,
                    surf: p.map(|p| p.surf.clone()).unwrap_or_default(),
                    tooth_range: p.map(|p| p.tooth_range.clone()).unwrap_or_default(),
                    tooth_num: p.map(|p| p.tooth_num.clone()).unwrap_or_default(),
                    no_bill_ins: r.no_bill_ins,
                });
            }
        }
        Ok(out)
    }
}

/// ClaimProcs.GetHistForProc: a procedure's estimates as history for the procedures after it in a treatment plan.
pub fn hist_for_proc(claim_procs: &[ClaimProc], proc: &Procedure, code_num: i64, data: &InsData, today: NaiveDate) -> Vec<ClaimProcHist> {
    claim_procs
        .iter()
        .filter(|c| c.proc_num == proc.proc_num)
        .map(|c| ClaimProcHist {
            proc_num: c.proc_num,
            amount: if c.ins_est_total_override != -1.0 { c.ins_est_total_override } else { c.ins_est_total },
            claim_num: 0,
            deduct: if c.ded_est_override != -1.0 { c.ded_est_override } else { c.ded_est },
            pat_num: c.pat_num,
            plan_num: c.plan_num,
            ins_sub_num: c.ins_sub_num,
            proc_date: today,
            status: ClaimProcStatus::Estimate,
            str_proc_code: data.str_code(code_num),
            surf: proc.surf.clone(),
            tooth_range: proc.tooth_range.clone(),
            tooth_num: proc.tooth_num.clone(),
            no_bill_ins: c.no_bill_ins,
        })
        .collect()
}
