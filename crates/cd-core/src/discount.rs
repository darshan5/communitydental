//! Discount plans (DiscountPlans, DiscountPlanSubs, Procedures.GetDiscountAmountForDiscountPlan*, the discount plan
//! parts of Adjustments): the discount a procedure gets from the patient's discount plan, with the plan's frequency
//! limitations and annual maximum, and the adjustment made when such a procedure is completed.
use crate::{security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};

/// DateTime.MaxValue's date.
pub(crate) const MAX_DATE: NaiveDate = match NaiveDate::from_ymd_opt(9999, 12, 31) {
    Some(d) => d,
    None => panic!(),
};

/// DateTime.AddYears: the same day in another year, February 29 becoming the 28th.
pub(crate) fn add_years(d: NaiveDate, n: i32) -> NaiveDate {
    let y = d.year() + n;
    d.with_year(y).or_else(|| NaiveDate::from_ymd_opt(y, d.month(), 28)).unwrap_or(d)
}

/// DiscountPlanSubs.GetAnnualMaxDateEffective: an unset date becomes January 1 of this year.
pub(crate) fn annual_eff(d: NaiveDate, this_year: i32) -> NaiveDate {
    if d.year() < 1880 {
        add_years(d, this_year - d.year())
    } else {
        d
    }
}

/// DiscountPlanSubs.GetAnnualMaxDateTerm: an unset date becomes the end of time.
pub(crate) fn annual_term(d: NaiveDate) -> NaiveDate {
    if d.year() < 1880 {
        MAX_DATE
    } else {
        d
    }
}

/// The yearly segment's start (DiscountPlanSubs.GetDateEffectiveForAnnualDateRangeSegment).
pub(crate) fn seg_eff(r: NaiveDate, mut eff: NaiveDate, term: NaiveDate) -> NaiveDate {
    if r < eff || r > term {
        return eff;
    }
    if add_years(eff, 1) <= r {
        let limit = r.year() - eff.year();
        for _ in 0..limit {
            if eff > r {
                eff = add_years(eff, -1);
                break;
            }
            eff = add_years(eff, 1);
        }
    }
    eff
}

/// The yearly segment's end (DiscountPlanSubs.GetDateTermForAnnualDateRangeSegment).
pub(crate) fn seg_term(r: NaiveDate, mut eff: NaiveDate, mut term: NaiveDate) -> NaiveDate {
    if r < eff || r > term {
        return term;
    }
    if add_years(eff, 1) <= r {
        let limit = r.year() - eff.year();
        for _ in 0..limit {
            if eff > r {
                eff = add_years(eff, -1);
                break;
            }
            eff = add_years(eff, 1);
        }
    }
    if term > add_years(eff, 1) {
        term = add_years(eff, 1) - Duration::days(1);
    }
    term
}

/// Adjustments.GetDifferenceNumberOfYears.
fn years_diff(start: NaiveDate, end: NaiveDate) -> usize {
    let mut n = 0;
    let mut d = start;
    while d <= end {
        n += 1;
        if d.year() >= 9999 {
            break;
        }
        d = add_years(d, 1);
    }
    n
}

/// Adjustments.GetAnnualMaxSegmentIndex: -1 for a date outside the plan.
fn seg_index(start: NaiveDate, stop: NaiveDate, idx: NaiveDate, this_year: i32) -> i64 {
    if idx == table::MIN_DATE {
        return -1;
    }
    let s = annual_eff(start, this_year);
    let e = annual_term(stop);
    if idx < s || idx > e {
        return -1;
    }
    let mut i = years_diff(s, idx) as i64;
    if i > 0 {
        i -= 1;
    }
    i
}

/// DiscountPlanProc: a procedure's discount, and whether a limitation held it back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiscountProc {
    pub proc_num: i64,
    pub amt: f64,
    pub exceeds_freq: bool,
    pub exceeds_max: bool,
}

impl Session {
    /// DiscountPlanSubs.GetSubForPat.
    pub fn dp_sub_for_pat(&mut self, pat_num: i64) -> Result<Option<DiscountPlanSub>> {
        Ok(self.db.select::<DiscountPlanSub>("WHERE PatNum = ?", (pat_num,))?.into_iter().next())
    }

    /// DiscountPlans.GetForPats for one patient, the first.
    pub fn dp_plan_for_pat(&mut self, pat_num: i64) -> Result<Option<DiscountPlan>> {
        Ok(self
            .db
            .query::<DiscountPlan>(
                "SELECT discountplan.* FROM discountplan INNER JOIN discountplansub ON discountplansub.DiscountPlanNum=discountplan.DiscountPlanNum WHERE discountplansub.PatNum IN (?)",
                (pat_num,),
            )?
            .into_iter()
            .next())
    }

    fn dp_this_year(&self) -> i32 {
        self.today().year()
    }

    /// Fees.GetFee from the database: exact, the provider's, the clinic's, then the default; a global schedule only has
    /// the default.
    pub(crate) fn fee_get_db(&mut self, code_num: i64, sched: i64, clinic: i64, prov: i64) -> Result<Option<Fee>> {
        let global = self.db.select_one::<FeeSched>(sched)?.is_some_and(|f| f.is_global);
        let (clinic, prov) = if global { (0, 0) } else { (clinic, prov) };
        Ok(self
            .db
            .query::<Fee>(
                "SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = ? AND ProvNum = ? \
                 UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = 0 AND ProvNum = ? \
                 UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = ? AND ProvNum = 0 \
                 UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = 0 AND ProvNum = 0",
                (code_num, sched, clinic, prov, code_num, sched, prov, code_num, sched, clinic, code_num, sched),
            )?
            .into_iter()
            .next())
    }

    /// The code numbers a discount plan frequency preference lists (GetProcedureCodesByPref).
    fn dp_codes(&mut self, pref: &str) -> Result<Vec<i64>> {
        let codes = crate::family::expand_codes(&self.db.pref(pref)?.unwrap_or_default());
        if codes.is_empty() {
            return Ok(vec![]);
        }
        let all = self.db.select::<ProcedureCode>("", ())?;
        Ok(all.into_iter().filter(|c| codes.contains(&c.proc_code)).map(|c| c.code_num).collect())
    }

    /// Procedures.SortListByTreatPlanPriority (without labs): priority (none last), tooth when sorting by tooth, date,
    /// number.
    pub(crate) fn dp_sort_tp(&mut self, list: &mut [Procedure]) -> Result<()> {
        let short: Vec<i64> = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::TxPriorities.0,))?.iter().map(|d| d.def_num).collect();
        let by_tooth = self.db.pref("TreatPlanSortByTooth")?.as_deref() == Some("1");
        let order = |p: &Procedure| short.iter().position(|d| *d == p.priority).map_or(-1, |i| i as i64);
        list.sort_by(|a, b| {
            (order(a) < 0)
                .cmp(&(order(b) < 0))
                .then(order(a).cmp(&order(b)))
                .then(if by_tooth { crate::chart_entry::tooth_to_int(&a.tooth_num).cmp(&crate::chart_entry::tooth_to_int(&b.tooth_num)) } else { std::cmp::Ordering::Equal })
                .then(a.proc_date.cmp(&b.proc_date))
                .then(a.proc_num.cmp(&b.proc_num))
        });
        Ok(())
    }

    /// DiscountPlans.CheckDiscountFrequency: the codes (one per line) of procedures that would exceed a limitation.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dp_check_frequency(&mut self, procs: &[Procedure], pat_num: i64, apt: NaiveDateTime, eff: NaiveDate, term: NaiveDate, plan: &DiscountPlan, add_hist: &[Procedure]) -> Result<String> {
        // The appointment's time counts: on the term date itself, any time after midnight is past the plan.
        if apt < eff.and_time(chrono::NaiveTime::MIN) || (term.year() >= 1880 && apt > term.and_time(chrono::NaiveTime::MIN)) {
            return Ok(String::new());
        }
        if procs.is_empty() {
            return Ok(String::new());
        }
        let term_date = if term == table::MIN_DATE { MAX_DATE } else { term };
        let mut sorted: Vec<Procedure> = procs.to_vec();
        self.dp_sort_tp(&mut sorted)?;
        sorted.retain(|p| p.proc_status != ProcStat::C);
        let mut done: Vec<Procedure> = procs.iter().filter(|p| p.proc_status == ProcStat::C).cloned().collect();
        done.extend(sorted);
        let sorted = done;
        let mut hist = self.db.select::<Procedure>(
            "WHERE ProcStatus IN (?) AND ProcDate >= ? AND ProcDate <= ? AND PatNum IN (?)",
            (ProcStat::C.0, eff.format("%Y-%m-%d").to_string(), term_date.format("%Y-%m-%d").to_string(), pat_num),
        )?;
        hist.extend(add_hist.iter().cloned());
        let nums: Vec<i64> = procs.iter().map(|p| p.proc_num).collect();
        hist.retain(|h| !nums.contains(&h.proc_num));
        let cats: Vec<(Vec<i64>, i32)> = vec![
            (self.dp_codes("DiscountPlanExamCodes")?, plan.exam_freq_limit),
            (self.dp_codes("DiscountPlanXrayCodes")?, plan.xray_freq_limit),
            (self.dp_codes("DiscountPlanProphyCodes")?, plan.prophy_freq_limit),
            (self.dp_codes("DiscountPlanFluorideCodes")?, plan.fluoride_freq_limit),
            (self.dp_codes("DiscountPlanPerioCodes")?, plan.perio_freq_limit),
            (self.dp_codes("DiscountPlanLimitedCodes")?, plan.limited_exam_freq_limit),
            (self.dp_codes("DiscountPlanPACodes")?, plan.pa_freq_limit),
        ];
        let all: Vec<i64> = cats.iter().flat_map(|(c, _)| c.iter().copied()).collect();
        let year = self.dp_this_year();
        let mut out = String::new();
        for p in &sorted {
            if !all.contains(&p.code_num) {
                continue;
            }
            // HasMetDiscountFrequencyLimitation.
            let met = cats.iter().any(|(codes, limit)| {
                if *limit == -1 || !codes.contains(&p.code_num) {
                    return false;
                }
                let e = annual_eff(eff, year);
                let t = annual_term(term);
                if p.proc_date < e || p.proc_date > t {
                    return false;
                }
                let se = seg_eff(p.proc_date, e, t);
                let st = seg_term(p.proc_date, e, t);
                let count = hist.iter().filter(|h| codes.contains(&h.code_num) && h.proc_date >= se && h.proc_date <= st).count() as i64;
                count >= *limit as i64
            });
            if met {
                let code = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default();
                if !code.is_empty() {
                    out += &code;
                    out += "\r\n";
                }
            }
            hist.push(p.clone());
        }
        Ok(out)
    }

    /// DiscountPlans.CheckDiscountFrequencyAndValidateDiscountPlanSub.
    pub(crate) fn dp_check_frequency_sub(&mut self, procs: &[Procedure], pat_num: i64, apt: NaiveDateTime, sub: Option<&DiscountPlanSub>, add_hist: &[Procedure]) -> Result<String> {
        let sub = match sub {
            Some(s) => s.clone(),
            None => match self.dp_sub_for_pat(pat_num)? {
                Some(s) => s,
                None => return Ok(String::new()),
            },
        };
        let Some(plan) = self.db.select_one::<DiscountPlan>(sub.discount_plan_num)? else { return Ok(String::new()) };
        self.dp_check_frequency(procs, pat_num, apt, sub.date_effective, sub.date_term, &plan, add_hist)
    }

    /// Adjustments.GetTotForPatByType with no procedure left out.
    pub(crate) fn dp_total_by_type_pub(&mut self, pat_num: i64, adj_type: i64, start: NaiveDate, stop: NaiveDate) -> Result<f64> {
        self.dp_total_by_type(pat_num, adj_type, start, stop, 0)
    }

    /// Adjustments.GetTotForPatByType: the negative adjustments of a type attached to procedures in the date range.
    fn dp_total_by_type(&mut self, pat_num: i64, adj_type: i64, start: NaiveDate, stop: NaiveDate, exclude: i64) -> Result<f64> {
        if stop < start {
            return Ok(0.0);
        }
        let list = self.db.select::<Adjustment>(
            "WHERE ProcDate >= ? AND ProcDate <= ? AND PatNum IN (?) AND AdjType = ?",
            (start.format("%Y-%m-%d").to_string(), stop.format("%Y-%m-%d").to_string(), pat_num, adj_type),
        )?;
        Ok(list.iter().filter(|a| a.adj_amt < 0.0 && a.proc_num > 0 && a.proc_num != exclude).map(|a| a.adj_amt).sum::<f64>().abs())
    }

    /// Procedures.GetDiscountAmountForDiscountPlan: the discount and whether the annual maximum held it back.
    #[allow(clippy::too_many_arguments)]
    fn dp_amount(&mut self, p: &Procedure, pat_num: i64, start: NaiveDate, stop: NaiveDate, fee_sched: i64, plan: &DiscountPlan, mut running: f64) -> Result<(f64, bool)> {
        let mut fee = self.fee_get_db(p.code_num, fee_sched, p.clinic_num, p.prov_num)?;
        if fee.is_none() {
            let prov = self.db.select_one::<Provider>(p.prov_num)?.unwrap_or_default();
            fee = self.fee_get_db(p.code_num, prov.fee_sched, p.clinic_num, prov.prov_num)?;
            if fee.is_none() {
                let pat = self.db.select_one::<Patient>(p.pat_num)?.unwrap_or_default();
                let pprov = self.db.select_one::<Provider>(pat.pri_prov)?.unwrap_or_default();
                fee = self.fee_get_db(p.code_num, pprov.fee_sched, p.clinic_num, pprov.prov_num)?;
                if fee.is_none() {
                    let def: i64 = self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0);
                    let dprov = self.db.select_one::<Provider>(def)?.unwrap_or_default();
                    fee = self.fee_get_db(p.code_num, dprov.fee_sched, p.clinic_num, dprov.prov_num)?;
                }
            }
        }
        let Some(fee) = fee.filter(|f| f.amount != -1.0) else { return Ok((0.0, false)) };
        let qty = crate::appt_edit::quantity(p);
        let est = p.proc_fee * qty - fee.amount * qty;
        if est <= 0.0 {
            return Ok((0.0, false));
        }
        if running == 0.0 {
            running = self.dp_total_by_type(pat_num, plan.def_num, start, stop, p.proc_num)?;
        }
        if plan.annual_max == -1.0 {
            return Ok((est, false));
        }
        if running > plan.annual_max {
            return Ok((0.0, true));
        } else if running + est > plan.annual_max {
            return Ok((plan.annual_max - running, true));
        }
        Ok((est, false))
    }

    /// Procedures.GetDiscountAmountForDiscountPlanAndValidate: the discount, held back by a frequency limitation or the
    /// annual maximum (and which).
    pub(crate) fn dp_amount_validate(&mut self, p: &Procedure, sub: Option<&DiscountPlanSub>, plan: Option<&DiscountPlan>, running: f64, add_hist: &[Procedure]) -> Result<DiscountProc> {
        let mut r = DiscountProc { proc_num: p.proc_num, ..Default::default() };
        let sub = match sub {
            Some(s) => s.clone(),
            None => match self.dp_sub_for_pat(p.pat_num)? {
                Some(s) => s,
                None => return Ok(r),
            },
        };
        let plan = match plan {
            Some(x) => x.clone(),
            None => match self.db.select_one::<DiscountPlan>(sub.discount_plan_num)? {
                Some(x) => x,
                None => return Ok(r),
            },
        };
        let year = self.dp_this_year();
        let eff = annual_eff(sub.date_effective, year);
        let term = annual_term(sub.date_term);
        if p.proc_date < eff || p.proc_date > term {
            return Ok(r);
        }
        let se = seg_eff(p.proc_date, eff, term);
        let st = seg_term(p.proc_date, eff, term);
        let freq = self.dp_check_frequency_sub(std::slice::from_ref(p), p.pat_num, p.proc_date.and_time(chrono::NaiveTime::MIN), Some(&sub), add_hist)?;
        if !freq.is_empty() {
            r.exceeds_freq = true;
            return Ok(r);
        }
        // DiscountPlans.GetFeeSchedNumsByPatNums: the patient's plan's schedule.
        let scheds = self.db.rows(
            "SELECT discountplan.FeeSchedNum FROM patient INNER JOIN discountplansub ON discountplansub.PatNum=patient.PatNum \
             INNER JOIN discountplan ON discountplan.DiscountPlanNum=discountplansub.DiscountPlanNum WHERE patient.PatNum IN (?)",
            (p.pat_num,),
        )?;
        let Some(sched) = scheds.first().map(|r| r[0].as_i64()) else { return Ok(r) };
        let (amt, over) = self.dp_amount(p, sub.pat_num, se, st, sched, &plan, running)?;
        r.amt = amt;
        r.exceeds_max = over;
        Ok(r)
    }

    /// Adjustments.GetAnnualTotalsForPatByDiscountPlan: the discounts already given in each plan year.
    fn dp_annual_totals(&mut self, pat_num: i64, start: NaiveDate, stop: NaiveDate, plan: &DiscountPlan, max_proc: NaiveDate, adjustments: Option<&[Adjustment]>) -> Result<Vec<f64>> {
        if max_proc.year() < 1880 && adjustments.map_or(true, |a| a.is_empty()) {
            return Ok(vec![]);
        }
        let year = self.dp_this_year();
        let s = annual_eff(start, year);
        let e = annual_term(stop);
        let mut upper = e;
        let fetched;
        let adjs: &[Adjustment] = match adjustments {
            Some(a) => a,
            None => {
                fetched = if upper < s {
                    vec![]
                } else {
                    self.db.select::<Adjustment>("WHERE AdjDate >= ? AND AdjDate <= ? AND PatNum IN (?)", (s.format("%Y-%m-%d").to_string(), upper.format("%Y-%m-%d").to_string(), pat_num))?
                };
                &fetched
            }
        };
        if upper == MAX_DATE {
            upper = max_proc;
        }
        if upper < s {
            return Ok(vec![]);
        }
        let mut tots = vec![0.0; years_diff(s, upper)];
        for a in adjs {
            let i = seg_index(s, e, a.proc_date, year);
            if a.pat_num != pat_num || a.adj_type != plan.def_num || a.adj_amt > 0.0 || i == -1 || i as usize >= tots.len() {
                continue;
            }
            tots[i as usize] += a.adj_amt.abs();
        }
        Ok(tots)
    }

    /// DiscountPlans.GetDiscountPlanProc: each procedure's discount in turn, counting the ones before it toward the
    /// annual maximum and the frequency limitations.
    pub fn dp_procs(&mut self, procs: &[Procedure], sub: Option<&DiscountPlanSub>, plan: Option<&DiscountPlan>, adjustments: Option<&[Adjustment]>) -> Result<Vec<DiscountProc>> {
        let (Some(sub), Some(plan)) = (sub, plan) else { return Ok(vec![]) };
        if procs.is_empty() {
            return Ok(vec![]);
        }
        let max_date = procs.iter().map(|p| p.proc_date).max().unwrap_or(table::MIN_DATE);
        let mut tots = self.dp_annual_totals(sub.pat_num, sub.date_effective, sub.date_term, plan, max_date, adjustments)?;
        let year = self.dp_this_year();
        let mut hist: Vec<Procedure> = vec![];
        let mut out = vec![];
        for p in procs {
            let i = seg_index(sub.date_effective, sub.date_term, p.proc_date, year);
            let mut r = DiscountProc { proc_num: p.proc_num, ..Default::default() };
            if i != -1 && (i as usize) < tots.len() {
                r = self.dp_amount_validate(p, Some(sub), Some(plan), tots[i as usize], &hist)?;
                tots[i as usize] += r.amt;
            }
            out.push(r);
            hist.push(p.clone());
        }
        Ok(out)
    }

    /// Adjustments.CreateAdjustmentForDiscountPlan: the discount plan adjustment for a procedure being completed, with
    /// its log entry and the procedure's DiscountPlanAmt; the amount (0 for none).
    pub(crate) fn dp_create_adjustment(&mut self, p: &Procedure) -> Result<f64> {
        let Some(sub) = self.dp_sub_for_pat(p.pat_num)? else { return Ok(0.0) };
        let Some(plan) = self.db.select_one::<DiscountPlan>(sub.discount_plan_num)? else { return Ok(0.0) };
        let amt = self.dp_amount_validate(p, Some(&sub), Some(&plan), 0.0, &[])?.amt;
        if amt <= 0.0 {
            return Ok(0.0);
        }
        let today = self.today();
        let mut adj = Adjustment {
            date_entry: today,
            adj_date: today,
            proc_date: p.proc_date,
            prov_num: p.prov_num,
            pat_num: p.pat_num,
            adj_type: plan.def_num,
            clinic_num: p.clinic_num,
            adj_amt: -amt,
            proc_num: p.proc_num,
            sec_user_num_entry: self.user.user_num,
            ..Default::default()
        };
        self.db.insert(&mut adj)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::AdjustmentCreate, p.pat_num, &format!("Adjustment made for discount plan: {:.2}", adj.adj_amt), 0)?;
        self.db.execute("UPDATE procedurelog SET DiscountPlanAmt = ? WHERE ProcNum = ?", (amt, p.proc_num))?;
        Ok(amt)
    }

    /// DiscountPlanSubs.UpdateAssociatedDiscountPlanAmts: the treatment-planned procedures' discounts again, or 0 when
    /// the plan is being dropped.
    pub fn dp_update_associated(&mut self, subs: &[DiscountPlanSub], deleting: bool) -> Result<()> {
        if subs.is_empty() {
            return Ok(());
        }
        let mut pats: Vec<i64> = subs.iter().map(|s| s.pat_num).collect();
        pats.dedup();
        let list = pats.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        let procs = self.db.select::<Procedure>(&format!("WHERE PatNum IN ({list}) AND ProcStatus IN ({})", ProcStat::TP.0), ())?;
        let adjs = self.db.select::<Adjustment>(&format!("WHERE PatNum IN ({list})"), ())?;
        let plans = self.db.query::<DiscountPlan>(
            &format!("SELECT discountplan.* FROM discountplan INNER JOIN discountplansub ON discountplansub.DiscountPlanNum=discountplan.DiscountPlanNum WHERE discountplansub.PatNum IN ({list})"),
            (),
        )?;
        for sub in subs {
            let Some(plan) = plans.iter().find(|p| p.discount_plan_num == sub.discount_plan_num).cloned() else { continue };
            let mut mine: Vec<Procedure> = procs.iter().filter(|p| p.pat_num == sub.pat_num).cloned().collect();
            let adj_mine: Vec<Adjustment> = adjs.iter().filter(|a| a.pat_num == sub.pat_num && a.adj_type == plan.def_num).cloned().collect();
            if mine.is_empty() {
                continue;
            }
            if deleting {
                for p in mine.iter_mut() {
                    p.discount_plan_amt = 0.0;
                }
            } else {
                self.dp_sort_tp(&mut mine)?;
                let d = self.dp_procs(&mine, Some(sub), Some(&plan), Some(&adj_mine))?;
                for p in mine.iter_mut() {
                    p.discount_plan_amt = d.iter().find(|x| x.proc_num == p.proc_num).map_or(0.0, |x| x.amt);
                }
            }
            for p in &mine {
                self.db.execute("UPDATE procedurelog SET DiscountPlanAmt = ? WHERE ProcNum = ?", (p.discount_plan_amt, p.proc_num))?;
            }
        }
        Ok(())
    }

    /// Procedures.Insert's discount plan part before the row: the procedure's DiscountPlanAmt.
    pub(crate) fn dp_before_insert(&mut self, p: &mut Procedure) -> Result<()> {
        p.discount_plan_amt = self.dp_amount_validate(p, None, None, 0.0, &[])?.amt;
        Ok(())
    }

    /// Procedures.Insert's discount plan part after the row: a completed procedure's adjustment.
    pub(crate) fn dp_after_insert(&mut self, p: &Procedure) -> Result<()> {
        if p.proc_status == ProcStat::C {
            self.dp_create_adjustment(p)?;
        }
        Ok(())
    }

    /// The appointment frequency question with a discount plan (ControlAppt's move and pinboard checks): the codes that
    /// would exceed a limitation, or None without a discount plan.
    pub fn dp_appt_conflicts(&mut self, a: &Appointment, planned: bool) -> Result<Option<String>> {
        let Some(sub) = self.dp_sub_for_pat(a.pat_num)? else { return Ok(None) };
        let col = if planned { "PlannedAptNum" } else { "AptNum" };
        let procs = self.db.select::<Procedure>(&format!("WHERE {col} = ? ORDER BY ProcNum"), (a.apt_num,))?;
        Ok(Some(self.dp_check_frequency_sub(&procs, a.pat_num, a.apt_date_time, Some(&sub), &[])?))
    }

    /// The treatment plan type a patient's current plans take (TreatPlanType.Discount with a discount plan).
    pub(crate) fn dp_tp_type(&mut self, pat_num: i64) -> Result<TreatPlanType> {
        Ok(if self.dp_sub_for_pat(pat_num)?.is_some() { TreatPlanType::Discount } else { TreatPlanType::Insurance })
    }

    /// TreatPlans.UpdateTreatmentPlanType: the patient's active and inactive plans take the current type.
    pub fn dp_update_tp_type(&mut self, pat_num: i64) -> Result<()> {
        let t = self.dp_tp_type(pat_num)?;
        for tp in self.db.select::<TreatPlan>("WHERE PatNum = ? AND TPStatus != ?", (pat_num, TreatPlanStatus::Saved.0))? {
            if tp.tp_type != t {
                let mut n = tp.clone();
                n.tp_type = t;
                self.db.update(&n, &tp)?;
            }
        }
        Ok(())
    }
}

/// One row of the discount plans list (FormDiscountPlans.FillGrid).
#[derive(Clone, Debug, Default)]
pub struct DpRow {
    pub plan: DiscountPlan,
    pub fee_sched: String,
    pub adj_type: String,
    pub pats: i64,
}

/// The patient's discount plan subscription window (FormDiscountPlanSubEdit).
#[derive(Clone, Debug, Default)]
pub struct DpSubEdit {
    pub sub: DiscountPlanSub,
    pub plan: DiscountPlan,
    pub is_new: bool,
    pub pat_num: i64,
    pub name: String,
    pub fee_sched: String,
    pub adj_type: String,
    pub date_effective: String,
    pub date_term: String,
    pub sub_note: String,
    pub plan_note: String,
    /// InsPlanEdit: the plan note can be changed.
    pub plan_note_enabled: bool,
}

/// The discount plan edit window (FormDiscountPlanEdit).
#[derive(Clone, Debug, Default)]
pub struct DpPlanEdit {
    pub plan: DiscountPlan,
    pub old: DiscountPlan,
    pub is_new: bool,
    pub description: String,
    pub annual_max: String,
    pub freq: [String; 7],
    pub fee_sched: Option<FeeSched>,
    pub adj_types: Vec<Def>,
    pub adj_index: Option<usize>,
    pub hidden: bool,
    pub plan_note: String,
    pub pat_count: i64,
    pub pat_names: Vec<String>,
    pub can_edit: bool,
}

fn freq_text(v: i32) -> String {
    if v < 0 { String::new() } else { v.to_string() }
}

/// The frequency labels of the plan edit window, in the order of DpPlanEdit::freq.
pub const DP_FREQ_LABELS: [&str; 7] = ["Exam", "X-ray", "Prophy", "Fluoride", "Perio", "Limited Exam", "PA"];

impl Session {
    /// FormDiscountPlans.FillGrid: not hidden first, then by description.
    pub fn dp_list(&mut self, show_hidden: bool) -> Result<Vec<DpRow>> {
        let mut plans = if show_hidden { self.db.select::<DiscountPlan>("", ())? } else { self.db.select::<DiscountPlan>("WHERE IsHidden=0", ())? };
        let counts: Vec<(i64, i64)> = if plans.is_empty() {
            vec![]
        } else {
            let nums = plans.iter().map(|p| p.discount_plan_num.to_string()).collect::<Vec<_>>().join(",");
            self.db
                .rows(&format!(
                    "SELECT discountplansub.DiscountPlanNum,COUNT(discountplansub.PatNum) PatCount FROM discountplansub LEFT JOIN patient ON discountplansub.PatNum=patient.PatNum \
                     WHERE discountplansub.DiscountPlanNum IN ({nums}) AND patient.PatStatus NOT IN ({},{}) GROUP BY discountplansub.DiscountPlanNum",
                    PatientStatus::Deleted.0,
                    PatientStatus::Deceased.0
                ), ())?
                .iter()
                .map(|r| (r[0].as_i64(), r[1].as_i64()))
                .collect()
        };
        // DiscountPlanComparer: hidden last, then String.CompareTo on the description.
        plans.sort_by(|a, b| a.is_hidden.cmp(&b.is_hidden).then_with(|| crate::format::compare_codes(&a.description, &b.description)));
        let mut out = vec![];
        for p in plans {
            let fee_sched = self.db.select_one::<FeeSched>(p.fee_sched_num)?.map(|f| f.description).unwrap_or_default();
            let adj_type = self.db.select_one::<Def>(p.def_num)?.filter(|d| d.category == DefCat::AdjTypes).map(|d| d.item_name).unwrap_or_default();
            let pats = counts.iter().find(|c| c.0 == p.discount_plan_num).map_or(0, |c| c.1);
            out.push(DpRow { plan: p, fee_sched, adj_type, pats });
        }
        Ok(out)
    }

    fn dp_sub_fill(&mut self, mut e: DpSubEdit) -> Result<DpSubEdit> {
        e.fee_sched = self.db.select::<FeeSched>("WHERE FeeSchedNum = ? AND IsHidden = 0", (e.plan.fee_sched_num,))?.first().map(|f| f.description.clone()).unwrap_or_default();
        e.adj_type = self.db.select_one::<Def>(e.plan.def_num)?.map(|d| d.item_name).unwrap_or_default();
        e.plan_note = e.plan.plan_note.clone();
        e.plan_note_enabled = self.has_permission(EnumPermType::InsPlanEdit)?;
        if !e.is_new {
            let p = self.db.select_one::<Patient>(e.sub.pat_num)?.unwrap_or_default();
            e.name = crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
            e.date_effective = if e.sub.date_effective.year() < 1880 { String::new() } else { crate::format::short_date(e.sub.date_effective) };
            e.date_term = if e.sub.date_term.year() < 1880 { String::new() } else { crate::format::short_date(e.sub.date_term) };
            e.sub_note = e.sub.sub_note.clone();
        }
        Ok(e)
    }

    /// FormDiscountPlanSubEdit for the patient's subscription.
    pub fn dp_sub_open(&mut self, sub: DiscountPlanSub) -> Result<DpSubEdit> {
        let plan = self.db.select_one::<DiscountPlan>(sub.discount_plan_num)?.unwrap_or_default();
        let pat_num = sub.pat_num;
        self.dp_sub_fill(DpSubEdit { sub, plan, pat_num, ..Default::default() })
    }

    /// FormDiscountPlanSubEdit for a new subscription to the chosen plan.
    pub fn dp_sub_new(&mut self, plan: DiscountPlan, pat_num: i64) -> Result<DpSubEdit> {
        let sub = DiscountPlanSub { discount_plan_num: plan.discount_plan_num, pat_num, ..Default::default() };
        self.dp_sub_fill(DpSubEdit { sub, plan, is_new: true, pat_num, ..Default::default() })
    }

    /// The Discount Plans button inside the window: another plan.
    pub fn dp_sub_change_plan(&mut self, e: &mut DpSubEdit, plan: DiscountPlan) -> Result<()> {
        e.plan = plan;
        let keep = (e.date_effective.clone(), e.date_term.clone(), e.sub_note.clone(), e.name.clone());
        *e = self.dp_sub_fill(e.clone())?;
        (e.date_effective, e.date_term, e.sub_note, e.name) = keep;
        Ok(())
    }

    /// butSave_Click.
    pub fn dp_sub_save(&mut self, e: &mut DpSubEdit) -> Result<()> {
        let parse = |t: &str| -> Option<NaiveDate> { if t.trim().is_empty() { Some(table::MIN_DATE) } else { crate::format::parse_short_date(t) } };
        let (Some(eff), Some(term)) = (parse(&e.date_effective), parse(&e.date_term)) else { return crate::fail("Please fix data entry errors first.") };
        e.sub.date_effective = eff;
        e.sub.date_term = term;
        e.sub.discount_plan_num = e.plan.discount_plan_num;
        if e.sub.discount_plan_num == 0 {
            return crate::fail("Invald plan. Please select another plan.");
        }
        e.sub.sub_note = e.sub_note.clone();
        let user = self.user.clone();
        match self.dp_sub_for_pat(e.pat_num)? {
            Some(existing) => {
                // DiscountPlanSubs.Update: every column.
                self.db.execute(
                    "UPDATE discountplansub SET DiscountPlanNum = ?, PatNum = ?, DateEffective = ?, DateTerm = ?, SubNote = ? WHERE DiscountSubNum = ?",
                    (e.sub.discount_plan_num, e.sub.pat_num, e.sub.date_effective.format("%Y-%m-%d").to_string(), e.sub.date_term.format("%Y-%m-%d").to_string(), e.sub.sub_note.clone(), e.sub.discount_sub_num),
                )?;
                if existing.discount_plan_num != e.sub.discount_plan_num {
                    security_log::write(&mut self.db, &user, EnumPermType::DiscountPlanAddDrop, e.sub.pat_num, &format!("The discount plan changed to {}.", e.plan.description), 0)?;
                }
            }
            None => {
                self.db.insert(&mut e.sub)?;
                e.is_new = false;
                security_log::write(&mut self.db, &user, EnumPermType::DiscountPlanAddDrop, e.sub.pat_num, &format!("The discount plan {} was added.", e.plan.description), 0)?;
            }
        }
        self.dp_update_associated(std::slice::from_ref(&e.sub), false)?;
        if e.plan.discount_plan_num != 0 && e.plan.plan_note != e.plan_note {
            let text = format!("Discount plan: {} plan note changed from \"{}\" to \"{}\"", e.plan.description, e.plan.plan_note, e.plan_note);
            let old = e.plan.clone();
            e.plan.plan_note = e.plan_note.clone();
            self.db.update(&e.plan, &old)?;
            security_log::write(&mut self.db, &user, EnumPermType::DiscountPlanEdit, e.sub.pat_num, &text, 0)?;
        }
        Ok(())
    }

    /// The subscriber note saved as a commlog when a plan is dropped ("Save Subscriber Note to Commlog?" Yes).
    fn dp_note_commlog(&mut self, pat_num: i64, note: &str) -> Result<()> {
        let comm_type = self.comm_type_auto("MISC")?;
        let mut c = Commlog {
            pat_num,
            comm_date_time: chrono::Local::now().naive_local(),
            comm_type,
            note: format!("Subscriber note from dropped discount plan, saved copy: {note}"),
            user_num: self.user.user_num,
            ..Default::default()
        };
        self.db.insert(&mut c)?;
        Ok(())
    }

    /// butDrop_Click after "Drop Discount Plan?" (and the commlog question, asked only with a subscriber note).
    pub fn dp_sub_drop(&mut self, e: &DpSubEdit, save_note: bool) -> Result<()> {
        if !e.sub_note.trim().is_empty() && save_note {
            self.dp_note_commlog(e.sub.pat_num, &e.sub_note)?;
        }
        self.dp_update_associated(std::slice::from_ref(&e.sub), true)?;
        self.db.execute("DELETE FROM discountplansub WHERE DiscountSubNum = ?", (e.sub.discount_sub_num,))?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::DiscountPlanAddDrop, e.sub.pat_num, &format!("The discount plan {} was dropped.", e.plan.description), 0)?;
        Ok(())
    }

    /// ToolButDiscount_Click's first check.
    pub fn dp_family_add_check(&mut self, pat_num: i64) -> Result<()> {
        if !self.db.select::<PatPlan>("WHERE PatNum = ?", (pat_num,))?.is_empty() {
            return crate::fail("Cannot add discount plan when patient has insurance.");
        }
        Ok(())
    }

    /// The insurance grid's double click with a discount plan (gridIns_CellDoubleClick): the subscription again, or
    /// 24.3's message when another user changed it.
    pub fn dp_family_open(&mut self, pat_num: i64, shown_plan: i64) -> Result<DpSubEdit> {
        let Some(sub) = self.dp_sub_for_pat(pat_num)? else { return crate::fail("Discount plan removed by another user.") };
        let Some(plan) = self.db.select_one::<DiscountPlan>(sub.discount_plan_num)? else { return crate::fail("Discount plan deleted by another user.") };
        if plan.discount_plan_num != shown_plan {
            return crate::fail("Discount plan changed by another user.");
        }
        self.dp_sub_open(sub)
    }

    /// FormDiscountPlanEdit_Load.
    pub fn dp_plan_edit_open(&mut self, plan: Option<DiscountPlan>) -> Result<DpPlanEdit> {
        let is_new = plan.is_none();
        // A new DiscountPlan: no limits and no annual maximum (-1).
        let plan = plan.unwrap_or(DiscountPlan {
            exam_freq_limit: -1,
            xray_freq_limit: -1,
            prophy_freq_limit: -1,
            fluoride_freq_limit: -1,
            perio_freq_limit: -1,
            limited_exam_freq_limit: -1,
            pa_freq_limit: -1,
            annual_max: -1.0,
            ..Default::default()
        });
        // Defs.GetDiscountPlanAdjTypes: the adjustment types marked for discount plans (ItemValue "dp"), not hidden.
        let adj_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 AND ItemValue = 'dp' ORDER BY ItemOrder", (DefCat::AdjTypes.0,))?;
        let adj_index = adj_types.iter().position(|d| d.def_num == plan.def_num);
        let fee_sched = self.db.select::<FeeSched>("WHERE FeeSchedNum = ? AND IsHidden = 0", (plan.fee_sched_num,))?.into_iter().next();
        let pat_count = self.db.rows(
            "SELECT COUNT(*) FROM discountplansub INNER JOIN patient ON discountplansub.PatNum=patient.PatNum WHERE discountplansub.DiscountPlanNum = ? AND patient.PatStatus NOT IN (?,?)",
            (plan.discount_plan_num, PatientStatus::Deleted.0, PatientStatus::Deceased.0),
        )?[0][0].as_i64();
        let mut pat_names: Vec<String> = self
            .db
            .rows(
                "SELECT patient.LName,patient.FName,patient.Preferred,patient.MiddleI FROM discountplansub INNER JOIN patient ON discountplansub.PatNum=patient.PatNum WHERE discountplansub.DiscountPlanNum = ? AND patient.PatStatus NOT IN (?,?)",
                (plan.discount_plan_num, PatientStatus::Deleted.0, PatientStatus::Deceased.0),
            )?
            .iter()
            .map(|r| crate::format::name_lf(&r[0].as_str(), &r[1].as_str(), &r[2].as_str(), &r[3].as_str()))
            .collect();
        pat_names.sort_by(|a, b| crate::format::compare_codes(a, b));
        pat_names.dedup();
        let can_edit = self.has_permission(EnumPermType::InsPlanEdit)?;
        Ok(DpPlanEdit {
            description: plan.description.clone(),
            annual_max: if plan.annual_max > -1.0 && !is_new { crate::report_daily::dotnet_double(plan.annual_max) } else { String::new() },
            freq: [
                freq_text(plan.exam_freq_limit),
                freq_text(plan.xray_freq_limit),
                freq_text(plan.prophy_freq_limit),
                freq_text(plan.fluoride_freq_limit),
                freq_text(plan.perio_freq_limit),
                freq_text(plan.limited_exam_freq_limit),
                freq_text(plan.pa_freq_limit),
            ],
            hidden: plan.is_hidden,
            plan_note: plan.plan_note.clone(),
            old: plan.clone(),
            plan,
            is_new,
            fee_sched,
            adj_types,
            adj_index,
            pat_count,
            pat_names,
            can_edit,
        })
    }

    /// butSave_Click: the plan with its log entry.
    pub fn dp_plan_edit_save(&mut self, e: &mut DpPlanEdit) -> Result<()> {
        if e.description.trim().is_empty() {
            return crate::fail("Please enter a description.");
        }
        let Some(sched) = e.fee_sched.clone() else { return crate::fail("Please select a fee schedule.") };
        let Some(adj) = e.adj_index.and_then(|i| e.adj_types.get(i)).cloned() else {
            return crate::fail("Please select an adjustment type.\r\nYou may need to create discount plan adjustment types within definition setup.");
        };
        let max = if e.annual_max.trim().is_empty() {
            -1.0
        } else {
            match e.annual_max.trim().parse::<f64>() {
                Ok(v) if (0.0..=100_000_000.0).contains(&v) => v,
                _ => return crate::fail("Please fix data entry errors first."),
            }
        };
        let mut freqs = [0i32; 7];
        for (i, t) in e.freq.iter().enumerate() {
            freqs[i] = if t.trim().is_empty() {
                -1
            } else {
                match t.trim().parse::<i32>() {
                    Ok(v) if v >= -2 => v,
                    _ => return crate::fail("Please fix data entry errors first."),
                }
            };
        }
        let p = &mut e.plan;
        p.annual_max = max;
        p.exam_freq_limit = freqs[0];
        p.xray_freq_limit = freqs[1];
        p.prophy_freq_limit = freqs[2];
        p.fluoride_freq_limit = freqs[3];
        p.perio_freq_limit = freqs[4];
        p.limited_exam_freq_limit = freqs[5];
        p.pa_freq_limit = freqs[6];
        p.description = e.description.clone();
        p.fee_sched_num = sched.fee_sched_num;
        p.def_num = adj.def_num;
        p.is_hidden = e.hidden;
        p.plan_note = e.plan_note.clone();
        let perm = if e.is_new {
            self.db.insert(&mut e.plan)?;
            EnumPermType::DiscountPlanAdd
        } else {
            self.db.update(&e.plan, &e.old)?;
            EnumPermType::DiscountPlanEdit
        };
        let msg = self.dp_plan_log(e)?;
        if !msg.is_empty() {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, perm, 0, &msg, 0)?;
        }
        Ok(())
    }

    /// GetSecurityLogMessage.
    fn dp_plan_log(&mut self, e: &DpPlanEdit) -> Result<String> {
        let sched = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select::<FeeSched>("WHERE FeeSchedNum = ? AND IsHidden = 0", (n,))?.first().map(|f| f.description.clone()).unwrap_or_default()) };
        let adj = |n: i64| e.adj_types.iter().find(|d| d.def_num == n).map(|d| d.item_name.clone()).unwrap_or_default();
        let (c, o) = (&e.plan, &e.old);
        let b = |v: bool| if v { "True".to_string() } else { "False".to_string() };
        let num = |v: f64| crate::report_daily::dotnet_double(v);
        let items: Vec<(String, String, &str)> = vec![
            (c.description.clone(), o.description.clone(), "description"),
            (sched(self, c.fee_sched_num)?, sched(self, o.fee_sched_num)?, "fee schedule"),
            (adj(c.def_num), adj(o.def_num), "adjustment type"),
            (b(c.is_hidden), b(o.is_hidden), "is hidden"),
            (c.plan_note.clone(), o.plan_note.clone(), "plan note"),
            (c.exam_freq_limit.to_string(), o.exam_freq_limit.to_string(), "exam frequency limit"),
            (c.xray_freq_limit.to_string(), o.xray_freq_limit.to_string(), "xray frequency limit"),
            (c.prophy_freq_limit.to_string(), o.prophy_freq_limit.to_string(), "prophy frequency limit"),
            (c.fluoride_freq_limit.to_string(), o.fluoride_freq_limit.to_string(), "fluoride frequency limit"),
            (c.perio_freq_limit.to_string(), o.perio_freq_limit.to_string(), "perio frequency limit,isNew"),
            (c.limited_exam_freq_limit.to_string(), o.limited_exam_freq_limit.to_string(), "limited exam frequency limit"),
            (c.pa_freq_limit.to_string(), o.pa_freq_limit.to_string(), "PA exam frequency limit"),
            (num(c.annual_max), num(o.annual_max), "annual max"),
        ];
        let mut out = String::new();
        if e.is_new {
            out += "New discount plan added:\r\n";
        }
        for (new, old, col) in items {
            if e.is_new {
                out += &format!("{col} initialized with value '{new}'\r\n");
            } else if old != new {
                out += &format!("Discount plan {col} changed from '{old}' to '{new}'\r\n");
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    #[test]
    fn segments_follow_the_plan_year() {
        let eff = d(2024, 3, 15);
        // 24.3's loop stops after (ref year - effective year) steps without stepping back: a date before the
        // anniversary lands in the next segment, as it does in 24.3.
        assert_eq!(seg_eff(d(2026, 1, 10), eff, MAX_DATE), d(2026, 3, 15));
        assert_eq!(seg_term(d(2026, 1, 10), eff, MAX_DATE), d(2027, 3, 14));
        assert_eq!(seg_eff(d(2026, 5, 10), eff, MAX_DATE), d(2026, 3, 15));
        assert_eq!(seg_eff(d(2024, 5, 1), eff, MAX_DATE), eff);
        assert_eq!(seg_term(d(2024, 5, 1), eff, MAX_DATE), d(2025, 3, 14));
        assert_eq!(annual_eff(table::MIN_DATE, 2026), d(2026, 1, 1));
        assert_eq!(seg_index(eff, table::MIN_DATE, d(2026, 1, 10), 2026), 1);
        assert_eq!(seg_index(eff, table::MIN_DATE, d(2024, 3, 15), 2026), 0);
        assert_eq!(seg_index(eff, table::MIN_DATE, d(2024, 3, 14), 2026), -1);
        assert_eq!(add_years(d(2024, 2, 29), 1), d(2025, 2, 28));
    }
}
