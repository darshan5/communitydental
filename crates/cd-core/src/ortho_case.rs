//! Ortho cases: a patient's banding, visit and debond procedures tied to one case with a fee schedule of their own.
//! OrthoCases, OrthoSchedules, OrthoPlanLinks, OrthoProcLinks, OrthoCaseProcedureLinker (linking procedures as they are
//! completed, with the fee the case's schedule gives them), ClaimProcs.ComputeEstimatesByOrthoCase (their insurance
//! estimates from the case's insurance portions), the Ortho Case window (FormOrthoCase), the banding picker
//! (FormProcBandingSelect) and the Account module's Ortho Cases grid.
use crate::{fail, Result, Session};
use cd_model::*;

/// CompareDouble's epsilon (0.0000001f).
const EPS: f64 = 0.000_000_1_f32 as f64;

/// OrthoSchedules.CalculatePlannedVisitsCount.
pub fn planned_visits(banding: f64, debond: f64, visit: f64, total: f64) -> i64 {
    if visit.abs() <= EPS {
        return 0;
    }
    let all = ((total - (banding + debond)) * 100.0).round_ties_even() / 100.0;
    let mut n = (all / visit).round_ties_even() as i64;
    if all - (n as f64) * visit > EPS {
        n += 1;
    }
    n
}

/// .NET Framework's ToString("f"): the value as 15 significant decimal digits, then rounded half away from zero to
/// two places (166.665 gives 166.67), with no negative zero.
fn f2(x: f64) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "NaN".into() } else if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x == 0.0 {
        return "0.00".into();
    }
    // 15 significant digits: d.dddddddddddddde<exp>.
    let e = format!("{:.14e}", x.abs());
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: Vec<u8> = mant.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
    // Value = 0.d1d2... * 10^(exp+1). Keep digits up to 2 places after the point.
    let int_len = exp + 1;
    let keep = (int_len + 2).max(0) as usize;
    let mut kept: Vec<u8> = digits.iter().take(keep).cloned().collect();
    while kept.len() < keep {
        kept.push(0);
    }
    // Below 0.001 the digit after the second place is a leading zero.
    let round_up = int_len + 2 >= 0 && digits.get(keep).is_some_and(|d| *d >= 5);
    if round_up {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, 1);
                break;
            }
            i -= 1;
            if kept[i] == 9 {
                kept[i] = 0;
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    // kept holds the value * 100 as digits.
    let mut n: Vec<u8> = kept;
    while n.len() < 3 {
        n.insert(0, 0);
    }
    let split = n.len() - 2;
    let whole: String = n[..split].iter().map(|d| (d + b'0') as char).collect::<String>();
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let frac: String = n[split..].iter().map(|d| (d + b'0') as char).collect();
    let body = format!("{whole}.{frac}");
    if x < 0.0 && body != "0.00" { format!("-{body}") } else { body }
}

/// PIn.Double: blank or bad text is 0.
fn num(t: &str) -> f64 {
    t.trim().parse().unwrap_or(0.0)
}

/// Patient's active case and what linking a procedure needs (OrthoCaseProcedureLinker).
#[derive(Clone, Default)]
pub struct OrthoLinker {
    pub pat_num: i64,
    pub active: Option<OrthoCase>,
    pub links: Vec<OrthoProcLink>,
    pub schedule: Option<OrthoSchedule>,
    banding: Option<Procedure>,
    pay_plan: Option<PayPlan>,
    plan_credits: Vec<PayPlanCharge>,
    plan_links: Vec<PayPlanLink>,
    schedule_link: Option<OrthoPlanLink>,
}

impl Session {
    /// OrthoCases.HasOrthoCasesEnabled: any banding, visit or debond codes in Setup.
    pub fn ortho_cases_enabled(&mut self) -> Result<bool> {
        for p in ["OrthoBandingCodes", "OrthoVisitCodes", "OrthoDebondCodes"] {
            if !self.db.pref(p)?.unwrap_or_default().is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// OrthoCases.GetListProcTypeProcCodes: the setting split on commas and trimmed.
    pub(crate) fn ortho_codes(&mut self, pref: &str) -> Result<Vec<String>> {
        Ok(self.db.pref(pref)?.unwrap_or_default().split(',').map(|x| x.trim().to_string()).collect())
    }

    /// OrthoCaseProcedureLinker.CreateOneForPatient.
    pub fn ortho_linker(&mut self, pat_num: i64) -> Result<OrthoLinker> {
        let blank = OrthoLinker { pat_num, ..Default::default() };
        if !self.ortho_cases_enabled()? {
            return Ok(blank);
        }
        let Some(active) = self.db.select::<OrthoCase>("WHERE PatNum = ? AND IsActive = 1", (pat_num,))?.into_iter().next() else { return Ok(blank) };
        let plan_links = self.db.select::<OrthoPlanLink>("WHERE OrthoCaseNum = ?", (active.ortho_case_num,))?;
        let Some(schedule_link) = plan_links.iter().find(|x| x.link_type == OrthoPlanLinkType::OrthoSchedule).cloned() else { return Ok(blank) };
        let Some(schedule) = self.db.select_one::<OrthoSchedule>(schedule_link.f_key)? else { return Ok(blank) };
        let links = self.db.select::<OrthoProcLink>("WHERE OrthoCaseNum = ?", (active.ortho_case_num,))?;
        let banding_nums: Vec<i64> = links.iter().filter(|x| x.proc_link_type == OrthoProcType::Banding).map(|x| x.proc_num).collect();
        let banding = match banding_nums.first() {
            Some(n) => self.db.select_one::<Procedure>(*n)?,
            None => None,
        };
        let mut l = OrthoLinker { pat_num, links, schedule: Some(schedule), banding, schedule_link: Some(schedule_link), ..Default::default() };
        if let Some(pl) = plan_links.iter().find(|x| x.link_type == OrthoPlanLinkType::PatPayPlan) {
            let plans = self.db.select::<PayPlan>("WHERE PatNum = ? AND InsSubNum = 0", (pat_num,))?;
            l.pay_plan = plans.iter().find(|x| x.pay_plan_num == pl.f_key).cloned();
            if l.pay_plan.is_some() {
                let nums = plans.iter().map(|x| x.pay_plan_num.to_string()).collect::<Vec<_>>().join(",");
                l.plan_links = self.db.select::<PayPlanLink>(&format!("WHERE PayPlanNum IN ({nums}) AND LinkType = ?"), (PayPlanLinkType::Procedure.0,))?;
                l.plan_credits = self.db.select::<PayPlanCharge>(&format!("WHERE ChargeType = ? AND ProcNum != 0 AND PayPlanNum IN ({nums})"), (PayPlanChargeType::Credit.0,))?;
            }
        }
        l.active = Some(active);
        Ok(l)
    }

    /// Procedures.IsAnOrthoCaseProcCode.
    fn is_ortho_case_code(&mut self, code: &str) -> Result<bool> {
        let mut all = self.ortho_codes("OrthoBandingCodes")?;
        all.extend(self.ortho_codes("OrthoVisitCodes")?);
        all.extend(self.ortho_codes("OrthoDebondCodes")?);
        Ok(all.iter().any(|x| x == code))
    }

    /// OrthoCaseProcedureLinker.ShouldProcedureLinkToOrthoCase.
    pub(crate) fn ortho_should_link(&mut self, l: &OrthoLinker, p: &Procedure, code: &str) -> Result<bool> {
        if !self.ortho_cases_enabled()? {
            return Ok(false);
        }
        let Some(active) = &l.active else { return Ok(false) };
        if l.links.iter().any(|x| x.proc_link_type == OrthoProcType::Debond) || p.proc_status != ProcStat::C || !self.is_ortho_case_code(code)? {
            return Ok(false);
        }
        let has_banding = l.banding.is_some();
        let incomplete_banding = l.banding.as_ref().is_some_and(|b| b.proc_status != ProcStat::C);
        let is_banding = l.banding.as_ref().is_some_and(|b| b.proc_num == p.proc_num);
        if incomplete_banding && !is_banding {
            return Ok(false);
        }
        let banding_code = self.ortho_codes("OrthoBandingCodes")?.iter().any(|x| x == code);
        if has_banding && !is_banding && banding_code {
            return Ok(false);
        }
        if active.is_transfer && banding_code {
            return Ok(false);
        }
        Ok(!l.links.iter().any(|x| x.proc_link_type == OrthoProcType::Visit && x.proc_num == p.proc_num))
    }

    /// OrthoCaseProcedureLinker.LinkProcedureToActiveOrthoCaseIfNeeded: the banding's date, a new visit or debond link
    /// (the debond closes the case), the fee from the case's schedule, the case's payment plan, and with `update` the
    /// procedure's row (Procedures.Update with the procedure linked: no discount adjustments).
    pub(crate) fn ortho_link_if_needed(&mut self, l: &mut OrthoLinker, p: &mut Procedure, update: bool) -> Result<Option<OrthoProcLink>> {
        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default().proc_code;
        if !self.ortho_should_link(l, p, &code)? {
            return Ok(None);
        }
        let old_proc = p.clone();
        let mut case = l.active.clone().unwrap_or_default();
        let case_old = case.clone();
        let link;
        if l.banding.as_ref().is_some_and(|b| b.proc_num == p.proc_num) {
            case.banding_date = p.proc_date;
            self.db.update(&case, &case_old)?;
            link = l.links.iter().find(|x| x.proc_num == p.proc_num).cloned();
        } else if self.ortho_codes("OrthoVisitCodes")?.iter().any(|x| *x == code) {
            let mut n = OrthoProcLink { ortho_case_num: case.ortho_case_num, proc_num: p.proc_num, proc_link_type: OrthoProcType::Visit, sec_user_num_entry: self.user.user_num, ..Default::default() };
            self.db.insert(&mut n)?;
            l.links.push(n.clone());
            link = Some(n);
        } else if self.ortho_codes("OrthoDebondCodes")?.iter().any(|x| *x == code) {
            let mut n = OrthoProcLink { ortho_case_num: case.ortho_case_num, proc_num: p.proc_num, proc_link_type: OrthoProcType::Debond, sec_user_num_entry: self.user.user_num, ..Default::default() };
            self.db.insert(&mut n)?;
            l.links.push(n.clone());
            link = Some(n);
            case.debond_date = p.proc_date;
            // OrthoCases.SetActiveState(case, the schedule's link, the schedule, false, the case before).
            case.is_active = false;
            self.db.update(&case, &case_old)?;
            if let Some(s) = l.schedule.clone() {
                let mut n = s.clone();
                n.is_active = false;
                self.db.update(&n, &s)?;
                l.schedule = Some(n);
            }
            if let Some(s) = l.schedule_link.clone() {
                let mut n = s.clone();
                n.is_active = false;
                self.db.update(&n, &s)?;
                l.schedule_link = Some(n);
            }
        } else {
            return Ok(None);
        }
        l.active = Some(case.clone());
        // SetProcFeeForLinkedProc.
        let s = l.schedule.clone().unwrap_or_default();
        let fee = match link.as_ref().map(|x| x.proc_link_type) {
            Some(OrthoProcType::Banding) => s.banding_amount,
            Some(OrthoProcType::Debond) => s.debond_amount,
            Some(OrthoProcType::Visit) => {
                let all = ((case.fee - s.banding_amount - s.debond_amount) * 100.0).round_ties_even() / 100.0;
                let planned = planned_visits(s.banding_amount, s.debond_amount, s.visit_amount, case.fee);
                let visits = l.links.iter().filter(|x| x.proc_link_type == OrthoProcType::Visit).count() as i64;
                if visits == planned {
                    ((all - s.visit_amount * (planned - 1) as f64) * 100.0).round_ties_even() / 100.0
                } else if visits < planned {
                    s.visit_amount
                } else {
                    0.0
                }
            }
            _ => 0.0,
        };
        p.proc_fee = fee;
        p.base_units = 0;
        p.unit_qty = 1;
        // LinkOrthoCaseProcedureToPayPlanIfNeeded.
        if let Some(plan) = l.pay_plan.clone() {
            if !plan.is_closed && !plan.is_locked && !l.plan_links.iter().any(|x| x.f_key == p.proc_num) && !l.plan_credits.iter().any(|x| x.proc_num == p.proc_num) {
                let mut n = PayPlanLink { pay_plan_num: plan.pay_plan_num, link_type: PayPlanLinkType::Procedure, f_key: p.proc_num, ..Default::default() };
                self.db.insert(&mut n)?;
                l.plan_links.push(n);
            }
        }
        if update {
            self.db.update(&*p, &old_proc)?;
        }
        Ok(link)
    }

    /// OrthoCaseProcedureLinker.CreateOrUpdateOrthoProcLink: a procedure becoming complete may link to the active case;
    /// an already linked one moves the case's dates with its own.
    pub(crate) fn ortho_create_or_update_link(&mut self, old: &Procedure, p: &mut Procedure) -> Result<Option<OrthoProcLink>> {
        let mut link = None;
        if old.proc_status != ProcStat::C && p.proc_status == ProcStat::C {
            let mut l = self.ortho_linker(p.pat_num)?;
            link = self.ortho_link_if_needed(&mut l, p, false)?;
        }
        if link.is_none() {
            link = self.db.select::<OrthoProcLink>("WHERE ProcNum = ?", (p.proc_num,))?.into_iter().next();
            if let Some(x) = &link {
                if old.proc_date != p.proc_date {
                    self.ortho_update_dates(x, p)?;
                }
            }
        }
        Ok(link)
    }

    /// OrthoCases.UpdateDatesByLinkedProc (24.3's condition kept: a scheduled treatment-planned procedure sets the
    /// banding date whatever its link type).
    pub(crate) fn ortho_update_dates(&mut self, link: &OrthoProcLink, p: &Procedure) -> Result<()> {
        if link.proc_link_type == OrthoProcType::Visit {
            return Ok(());
        }
        let Some(case) = self.db.select_one::<OrthoCase>(link.ortho_case_num)? else { return Ok(()) };
        let mut n = case.clone();
        if (link.proc_link_type == OrthoProcType::Banding && p.proc_status == ProcStat::C) || (p.proc_status == ProcStat::TP && p.apt_num != 0) {
            n.banding_date = p.proc_date;
        } else if link.proc_link_type == OrthoProcType::Debond {
            n.debond_date = p.proc_date;
        }
        self.db.update(&n, &case)?;
        Ok(())
    }

    /// The procedure's ortho link when the patient has ortho cases (ComputeEstimates takes the ortho path for it).
    pub(crate) fn ortho_link_for_estimate(&mut self, proc_num: i64, has_cases: bool) -> Result<Option<OrthoProcLink>> {
        if !has_cases || proc_num == 0 {
            return Ok(None);
        }
        Ok(self.db.select::<OrthoProcLink>("WHERE ProcNum = ?", (proc_num,))?.into_iter().next())
    }

    /// ClaimProcs.ComputeEstimatesByOrthoCase: the primary and secondary estimates are the case's insurance share of the
    /// procedure's fee, the last planned visit absorbing the rounding so the case's estimates add up to its portion.
    /// `all` is the patient's claim procedures as 24.3 reads them (the database's, plus any not saved yet).
    pub(crate) fn ortho_estimates(&mut self, proc: &Procedure, link: &OrthoProcLink, claim_procs: &mut [ClaimProc], all: &mut [ClaimProc], ordinal: &dyn Fn(i64) -> Option<i64>, save: bool) -> Result<()> {
        let case = self.db.select_one::<OrthoCase>(link.ortho_case_num)?.unwrap_or_default();
        let sched_num = self.db.select::<OrthoPlanLink>("WHERE OrthoCaseNum = ? AND LinkType = ?", (case.ortho_case_num, OrthoPlanLinkType::OrthoSchedule.0))?.first().map_or(0, |x| x.f_key);
        let sched = self.db.select_one::<OrthoSchedule>(sched_num)?.unwrap_or_default();
        let case_links = self.db.select::<OrthoProcLink>("WHERE OrthoCaseNum = ?", (case.ortho_case_num,))?;
        let before: Vec<ClaimProc> = claim_procs.to_vec();
        for i in 0..claim_procs.len() {
            if claim_procs[i].proc_num != proc.proc_num {
                continue;
            }
            zero(&mut claim_procs[i]);
            let ci = all.iter().position(|x| x.claim_proc_num == claim_procs[i].claim_proc_num);
            if let Some(ci) = ci {
                zero(&mut all[ci]);
            }
            if claim_procs[i].claim_num == 0 {
                claim_procs[i].proc_date = proc.proc_date;
                if let Some(ci) = ci {
                    all[ci].proc_date = proc.proc_date;
                }
            }
            let ins_sub = claim_procs[i].ins_sub_num;
            let Some(ord) = ordinal(ins_sub).filter(|o| *o <= 2) else { continue };
            let fee_ins = if ord == 1 { case.fee_ins_primary } else { case.fee_ins_secondary };
            let ratio = fee_ins / case.fee;
            let mut pay = ratio * proc.proc_fee * crate::appt_edit::quantity(proc);
            if link.proc_link_type == OrthoProcType::Visit {
                let planned = planned_visits(sched.banding_amount, sched.debond_amount, sched.visit_amount, case.fee);
                let done = case_links.iter().filter(|x| x.proc_link_type == OrthoProcType::Visit).count() as i64;
                if done >= planned {
                    let sum: f64 = all
                        .iter()
                        .filter(|x| x.ins_sub_num == ins_sub && case_links.iter().any(|y| y.proc_num == x.proc_num && y.proc_link_type != OrthoProcType::Debond))
                        .map(|x| x.ins_est_total_override)
                        .sum();
                    pay = fee_ins - (sum + ratio * sched.debond_amount);
                }
            }
            pay = (pay * 100.0).round() / 100.0;
            claim_procs[i].ins_pay_est = pay;
            claim_procs[i].ins_est_total_override = pay;
            if let Some(ci) = ci {
                all[ci].ins_pay_est = pay;
                all[ci].ins_est_total_override = pay;
            }
        }
        if save {
            // UpdateMany(listClaimProcsToUpdate): every row of the list.
            for (n, o) in claim_procs.iter().zip(before.iter()) {
                if n.claim_proc_num != 0 {
                    self.db.update(n, o)?;
                }
            }
        }
        Ok(())
    }
}

/// ClaimProcs.ZeroOutClaimProcOverrides.
fn zero(c: &mut ClaimProc) {
    c.allowed_override = 0.0;
    c.copay_override = 0.0;
    c.ded_est_override = 0.0;
    c.percent_override = 0;
    c.paid_other_ins_override = 0.0;
    c.ins_est_total_override = 0.0;
    c.write_off_est_override = 0.0;
    c.ins_pay_est = 0.0;
}

/// A row of the Account module's Ortho Cases grid (Is Active, Is Transfer, Start Date, Completion Date).
#[derive(Clone, Debug, Default)]
pub struct OrthoCaseRow {
    pub case: OrthoCase,
    pub cells: [String; 4],
}

/// The Ortho Case window (FormOrthoCase): its boxes as text, as 24.3 keeps them.
#[derive(Clone, Debug, Default)]
pub struct OrthoCaseEdit {
    pub is_new: bool,
    pub pat_num: i64,
    pub case: OrthoCase,
    case_old: OrthoCase,
    schedule: OrthoSchedule,
    schedule_old: OrthoSchedule,
    plan_link: OrthoPlanLink,
    plan_link_old: OrthoPlanLink,
    banding_link: Option<OrthoProcLink>,
    debond_link: Option<OrthoProcLink>,
    pub banding: Option<Procedure>,
    pub banding_text: String,
    pub debond: Option<Procedure>,
    visit_links: Vec<OrthoProcLink>,
    pub visits: Vec<Procedure>,
    detached: Vec<OrthoProcLink>,
    pat_plan_link: Option<OrthoPlanLink>,
    pub show_secondary: bool,
    pub is_transfer: bool,
    pub total_fee: String,
    pub primary: String,
    pub secondary: String,
    pub patient_fee: String,
    pub banding_percent: String,
    pub banding_amount: String,
    pub debond_percent: String,
    pub debond_amount: String,
    pub all_visits_percent: String,
    pub all_visits_amount: String,
    pub visit_count: String,
    pub visit_percent: String,
    pub visit_amount: String,
    pub banding_date: String,
    pub debond_date: String,
    /// The completed / remaining figures (read only): total, primary, secondary, patient; and visits completed.
    pub completed: [String; 4],
    pub remaining: [String; 4],
    pub visits_complete: String,
    pub banding_date_label: String,
    pub debond_date_label: String,
    pub length_label: String,
    pub length: String,
    /// Boxes enabled: the fee and schedule boxes, the banding boxes, transfer and banding button, the dates.
    pub fields_on: bool,
    pub banding_on: bool,
    pub transfer_on: bool,
    pub banding_date_on: bool,
    pub debond_date_on: bool,
    pub can_delete: bool,
    pub can_detach: bool,
    pub can_close: bool,
}

/// A row of the window's schedule grid; `proc_num` for completed rows (the ones Detach works on).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OrthoScheduleRow {
    pub cells: [String; 4],
    pub done: bool,
    pub proc_num: i64,
}

/// Which box the user changed, for the window's linked recalculations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OrthoBox {
    TotalFee,
    Primary,
    Secondary,
    PatientFee,
    BandingPercent,
    BandingAmount,
    DebondPercent,
    DebondAmount,
    AllVisitsPercent,
    AllVisitsAmount,
    VisitCount,
    VisitPercent,
    VisitAmount,
}

impl OrthoCaseEdit {
    /// The box's text.
    pub fn text(&mut self, b: OrthoBox) -> String {
        self.get(b).clone()
    }

    fn get(&mut self, b: OrthoBox) -> &mut String {
        match b {
            OrthoBox::TotalFee => &mut self.total_fee,
            OrthoBox::Primary => &mut self.primary,
            OrthoBox::Secondary => &mut self.secondary,
            OrthoBox::PatientFee => &mut self.patient_fee,
            OrthoBox::BandingPercent => &mut self.banding_percent,
            OrthoBox::BandingAmount => &mut self.banding_amount,
            OrthoBox::DebondPercent => &mut self.debond_percent,
            OrthoBox::DebondAmount => &mut self.debond_amount,
            OrthoBox::AllVisitsPercent => &mut self.all_visits_percent,
            OrthoBox::AllVisitsAmount => &mut self.all_visits_amount,
            OrthoBox::VisitCount => &mut self.visit_count,
            OrthoBox::VisitPercent => &mut self.visit_percent,
            OrthoBox::VisitAmount => &mut self.visit_amount,
        }
    }

    /// ClearSubordinateFields.
    fn clear_subordinate(&mut self, b: OrthoBox) {
        use OrthoBox::*;
        if matches!(b, TotalFee | BandingAmount | BandingPercent | DebondAmount | DebondPercent | AllVisitsAmount | AllVisitsPercent) {
            self.visit_count.clear();
            self.visit_percent.clear();
            self.visit_amount.clear();
        }
        if b == TotalFee {
            self.primary.clear();
            if self.show_secondary {
                self.secondary.clear();
            }
            self.patient_fee.clear();
            self.banding_percent.clear();
            self.banding_amount.clear();
            self.debond_percent.clear();
            self.debond_amount.clear();
            self.all_visits_percent.clear();
            self.all_visits_amount.clear();
        }
    }

    /// The box's TextChanged handler, after the user typed `text` into it.
    pub fn changed(&mut self, b: OrthoBox, text: &str) {
        use OrthoBox::*;
        *self.get(b) = text.to_string();
        let total = num(&self.total_fee);
        let helper = |e: &mut OrthoCaseEdit, limit: f64, linked: OrthoBox, kind: u8, second: Option<OrthoBox>| {
            let v = num(text);
            if v >= 0.0 && v <= limit {
                match kind {
                    0 => {
                        if !e.show_secondary {
                            *e.get(linked) = f2(total - v);
                        }
                    }
                    1 => *e.get(linked) = f2(v / total * 100.0),
                    _ => *e.get(linked) = f2(total * v / 100.0),
                }
            } else {
                e.get(linked).clear();
                if e.show_secondary {
                    if let Some(s) = second {
                        e.get(s).clear();
                    }
                }
            }
            e.clear_subordinate(b);
        };
        match b {
            TotalFee => self.clear_subordinate(TotalFee),
            Primary => helper(self, total, PatientFee, 0, Some(Secondary)),
            Secondary => helper(self, total, PatientFee, 0, Some(Primary)),
            PatientFee => helper(self, total, Primary, 0, Some(Secondary)),
            BandingPercent => helper(self, 100.0, BandingAmount, 2, None),
            DebondPercent => helper(self, 100.0, DebondAmount, 2, None),
            AllVisitsPercent => helper(self, 100.0, AllVisitsAmount, 2, None),
            BandingAmount => helper(self, total, BandingPercent, 1, None),
            DebondAmount => helper(self, total, DebondPercent, 1, None),
            AllVisitsAmount => helper(self, total, AllVisitsPercent, 1, None),
            VisitCount => {
                let n: i64 = text.trim().parse().unwrap_or(0);
                if n < 0 {
                    self.visit_percent.clear();
                    self.visit_amount.clear();
                } else if n == 0 {
                    self.visit_percent = "0".into();
                    self.visit_amount = "0.00".into();
                } else {
                    let all = num(&self.all_visits_amount);
                    self.visit_amount = f2(all / n as f64);
                    self.visit_percent = f2(num(&self.visit_amount) / total * 100.0);
                    if num(&self.visit_amount).abs() <= EPS {
                        self.visit_percent.clear();
                        self.visit_amount.clear();
                    }
                }
            }
            VisitPercent => {
                let v = num(text);
                if v < 0.0 || v > num(&self.all_visits_percent) {
                    self.visit_count.clear();
                    self.visit_amount.clear();
                } else if v == 0.0 {
                    self.visit_count = "0".into();
                    self.visit_amount = "0.00".into();
                } else {
                    self.visit_amount = f2(total * v / 100.0);
                    self.visit_count = planned_visits(num(&self.banding_amount), num(&self.debond_amount), num(&self.visit_amount), total).to_string();
                }
            }
            VisitAmount => {
                let v = num(text);
                if v < 0.0 || v > num(&self.all_visits_amount) + EPS {
                    self.visit_count.clear();
                    self.visit_percent.clear();
                } else if v == 0.0 {
                    self.visit_count = "0".into();
                    self.visit_percent = "0".into();
                } else {
                    self.visit_percent = f2(v / total * 100.0);
                    self.visit_count = planned_visits(num(&self.banding_amount), num(&self.debond_amount), v, total).to_string();
                }
            }
        }
    }

    /// The Leave handler: the box's number formatted.
    pub fn left(&mut self, b: OrthoBox) {
        let t = self.get(b).clone();
        *self.get(b) = if b == OrthoBox::VisitCount { t.trim().parse::<i64>().unwrap_or(0).to_string() } else { f2(num(&t)) };
    }

    /// CheckIsTransfer_CheckedChanged; `keep` when the banding button unchecks it (fields kept).
    pub fn set_transfer(&mut self, on: bool, keep: bool) {
        self.is_transfer = on;
        if on {
            self.banding = None;
            self.banding_text.clear();
            self.banding_amount.clear();
            self.banding_percent.clear();
            self.fields_on = true;
            self.banding_on = false;
            self.banding_date_label = "Transfer Date".into();
        } else {
            self.banding_date_label = "Banding Date".into();
            if !keep {
                self.total_fee.clear();
                self.primary.clear();
                if self.show_secondary {
                    self.secondary.clear();
                }
                self.patient_fee.clear();
                self.banding_percent.clear();
                self.banding_amount.clear();
                self.debond_percent.clear();
                self.debond_amount.clear();
                self.all_visits_percent.clear();
                self.all_visits_amount.clear();
                self.visit_count.clear();
                self.visit_percent.clear();
                self.visit_amount.clear();
                self.fields_on = false;
                self.banding_on = false;
            }
        }
    }

    /// The red/black state of the boxes: (amounts add up to the total, fees add up to the total, banding date not after debond).
    pub fn colors_ok(&self) -> (bool, bool, bool) {
        let total = num(&self.total_fee);
        let amounts = num(&self.banding_amount) + num(&self.debond_amount) + num(&self.all_visits_amount);
        let fees = num(&self.primary) + num(&self.secondary) + num(&self.patient_fee);
        let dates = match (crate::format::parse_short_date(&self.banding_date), crate::format::parse_short_date(&self.debond_date)) {
            (Some(a), Some(b)) => a <= b,
            _ => true,
        };
        ((amounts - total).abs() <= EPS, (fees - total).abs() <= EPS, dates)
    }

    /// RefreshGridOrthoScheduleRows.
    pub fn schedule_rows(&self) -> Vec<OrthoScheduleRow> {
        let mut out = vec![];
        if (self.banding_on && self.banding_amount.is_empty())
            || (self.banding_on && self.banding_percent.is_empty())
            || self.total_fee.is_empty()
            || self.all_visits_amount.is_empty()
            || self.debond_amount.is_empty()
            || self.all_visits_percent.is_empty()
            || self.debond_percent.is_empty()
            || self.visit_percent.is_empty()
            || self.visit_amount.is_empty()
            || self.visit_count.is_empty()
        {
            return out;
        }
        let nc = "Not Complete".to_string();
        if !self.is_transfer {
            let mut r = OrthoScheduleRow { cells: ["Banding".into(), self.banding_percent.clone(), self.banding_amount.clone(), nc.clone()], ..Default::default() };
            if let Some(b) = self.banding.as_ref().filter(|b| b.proc_status == ProcStat::C) {
                r.cells[3] = crate::format::short_date(b.proc_date);
                r.done = true;
                r.proc_num = b.proc_num;
            }
            out.push(r);
        }
        let planned: i64 = self.visit_count.trim().parse().unwrap_or(0);
        let rows = planned.max(self.visits.len() as i64);
        for i in 0..rows {
            let mut r = OrthoScheduleRow { cells: ["Visit".into(), String::new(), String::new(), nc.clone()], ..Default::default() };
            if i + 1 < planned {
                r.cells[1] = f2(num(&self.visit_percent));
                r.cells[2] = f2(num(&self.visit_amount));
            } else if i + 1 == planned {
                let last = num(&self.all_visits_amount) - i as f64 * num(&self.visit_amount);
                r.cells[1] = f2(last / num(&self.total_fee) * 100.0);
                r.cells[2] = f2(last);
            } else {
                r.cells[1] = "0".into();
                r.cells[2] = "0.00".into();
            }
            if let Some(v) = self.visits.get(i as usize) {
                r.cells[3] = crate::format::short_date(v.proc_date);
                r.done = true;
                r.proc_num = v.proc_num;
            }
            out.push(r);
        }
        let mut r = OrthoScheduleRow { cells: ["Debond".into(), self.debond_percent.clone(), self.debond_amount.clone(), nc], ..Default::default() };
        if let Some(d) = self.debond.as_ref().filter(|d| d.proc_status == ProcStat::C) {
            r.cells[3] = crate::format::short_date(d.proc_date);
            r.done = true;
            r.proc_num = d.proc_num;
        }
        out.push(r);
        out
    }

    /// HasErrors: the message 24.3 shows, or None.
    pub fn errors(&self) -> Option<&'static str> {
        let date = |t: &str| crate::format::parse_short_date(t);
        if (self.banding_date_on || self.debond_date_on) && date(&self.banding_date).unwrap_or_default() > date(&self.debond_date).unwrap_or_default() {
            return Some("Expected Debond Date cannot be earlier than Banding Date.");
        }
        let total = num(&self.total_fee);
        if (num(&self.primary) + num(&self.secondary) + num(&self.patient_fee) - total).abs() > EPS {
            return Some("Sum of Patient Portion and insurance fees must equal Total Fee.");
        }
        if (num(&self.banding_amount) + num(&self.debond_amount) + num(&self.all_visits_amount) - total).abs() > EPS {
            return Some("Sum of Banding, Debond, and All Visits amounts must equal the Total Fee.");
        }
        if num(&self.visit_amount) > num(&self.all_visits_amount) + EPS || num(&self.visit_percent) > num(&self.all_visits_percent) {
            return Some("Percent or amount per visit cannot exceed percent or amount for all visits.");
        }
        if self.banding.is_some() && self.is_transfer {
            return Some("Transfers cannot have a banding procedure.");
        }
        let bad_num = |t: &str| !t.trim().is_empty() && t.trim().parse::<f64>().is_err();
        let bad_date = |t: &str| !t.trim().is_empty() && date(t).is_none();
        let bad_int = |t: &str| !t.trim().is_empty() && t.trim().parse::<i64>().is_err();
        if [&self.total_fee, &self.primary, &self.secondary, &self.patient_fee, &self.banding_amount, &self.banding_percent, &self.debond_amount, &self.debond_percent, &self.all_visits_amount, &self.all_visits_percent, &self.visit_percent, &self.visit_amount]
            .iter()
            .any(|t| bad_num(t))
            || bad_date(&self.banding_date)
            || bad_date(&self.debond_date)
            || bad_int(&self.visit_count)
        {
            return Some("Please fix data entry errors first.");
        }
        if self.visit_count.trim().parse::<i64>().unwrap_or(0) < 1 && num(&self.all_visits_amount) != 0.0 {
            return Some("Number of Visits cannot be zero if an amount is entered for All Visits.");
        }
        if self.total_fee.is_empty()
            || self.primary.is_empty()
            || self.secondary.is_empty()
            || self.patient_fee.is_empty()
            || self.banding_date.is_empty()
            || self.debond_date.is_empty()
            || (self.banding_on && self.banding_amount.is_empty())
            || (self.banding_on && self.banding_percent.is_empty())
            || self.debond_percent.is_empty()
            || self.debond_amount.is_empty()
            || self.all_visits_percent.is_empty()
            || self.all_visits_amount.is_empty()
            || self.visit_count.is_empty()
            || self.visit_percent.is_empty()
            || self.visit_amount.is_empty()
        {
            return Some("All fields must be completed.");
        }
        None
    }

    /// SetExistingOrthoCaseControls and EnableControls.
    fn fill_existing(&mut self) {
        let c = self.case.clone();
        let s = self.schedule.clone();
        if self.is_transfer {
            self.banding_date_label = "Transfer Date".into();
        } else {
            self.banding_date_label = "Banding Date".into();
            self.banding_amount = f2(s.banding_amount);
            self.banding_percent = f2(s.banding_amount / c.fee * 100.0);
        }
        if c.fee_ins_secondary > 0.0 {
            self.show_secondary = true;
        }
        self.total_fee = f2(c.fee);
        self.primary = f2(c.fee_ins_primary);
        self.secondary = f2(c.fee_ins_secondary);
        self.patient_fee = f2(c.fee_pat);
        let fee_total = |p: &Procedure| p.proc_fee * crate::appt_edit::quantity(p);
        let mut done: f64 = self.visits.iter().map(fee_total).sum();
        if let Some(b) = self.banding.as_ref().filter(|b| b.proc_status == ProcStat::C) {
            done += fee_total(b);
        }
        if let Some(d) = self.debond.as_ref().filter(|d| d.proc_status == ProcStat::C) {
            done += fee_total(d);
        }
        let total_done = f2(done);
        let pri_done = f2(done * c.fee_ins_primary / c.fee);
        let sec_done = f2(done * c.fee_ins_secondary / c.fee);
        let pat_done = f2(done - (num(&pri_done) + num(&sec_done)));
        self.remaining = [
            f2(c.fee - num(&total_done)),
            f2(c.fee_ins_primary - num(&pri_done)),
            f2(c.fee_ins_secondary - num(&sec_done)),
            f2(c.fee_pat - num(&pat_done)),
        ];
        self.completed = [total_done, pri_done, sec_done, pat_done];
        self.debond_amount = f2(s.debond_amount);
        self.all_visits_amount = f2(c.fee - s.banding_amount - s.debond_amount);
        self.debond_percent = f2(s.debond_amount / c.fee * 100.0);
        self.all_visits_percent = f2(num(&self.all_visits_amount) / c.fee * 100.0);
        self.visit_amount = f2(s.visit_amount);
        self.visit_percent = f2(s.visit_amount / c.fee * 100.0);
        self.visit_count = planned_visits(s.banding_amount, s.debond_amount, s.visit_amount, c.fee).to_string();
        self.visits_complete = self.visits.len().to_string();
        if s.visit_amount == 0.0 {
            self.visit_count = "0".into();
        }
        self.banding_date = crate::format::short_date(c.banding_date);
        self.debond_date = crate::format::short_date(c.debond_date_expected);
        self.debond_date_label = "Expected Debond Date".into();
        self.length_label = "Expected days of treatment".into();
        let debond_done = self.debond.as_ref().is_some_and(|d| d.proc_status == ProcStat::C);
        if debond_done {
            self.debond_date = crate::format::short_date(c.debond_date);
            self.debond_date_label = "Debond Date".into();
            self.length_label = "Days of treatment".into();
        }
        self.set_length();
        // EnableControls.
        self.transfer_on = true;
        self.fields_on = true;
        self.banding_on = !self.is_transfer;
        self.banding_date_on = true;
        self.debond_date_on = true;
        self.can_delete = true;
        self.can_detach = true;
        self.can_close = true;
        if !c.is_active {
            self.transfer_on = false;
            self.fields_on = false;
            self.banding_on = false;
            self.banding_date_on = false;
            self.debond_date_on = false;
            self.can_delete = false;
            self.can_detach = false;
            self.can_close = false;
            return;
        }
        if !self.visits.is_empty() || debond_done || self.banding.as_ref().is_some_and(|b| b.proc_status == ProcStat::C) {
            self.transfer_on = false;
            self.fields_on = false;
            self.banding_on = false;
            self.banding_date_on = false;
            if debond_done {
                self.debond_date_on = false;
            }
        } else {
            self.can_close = false;
        }
    }

    /// The treatment length box (days between the two dates).
    pub fn set_length(&mut self) {
        let a = crate::format::parse_short_date(&self.banding_date).unwrap_or_default();
        let b = crate::format::parse_short_date(&self.debond_date).unwrap_or_default();
        self.length = (b - a).num_days().to_string();
    }
}

impl Session {
    /// RefreshOrthoCasesGridRows; `hide_inactive` the box under the grid. Also whether Add Ortho Case is enabled.
    pub fn ortho_case_rows(&mut self, pat_num: i64, hide_inactive: bool) -> Result<(Vec<OrthoCaseRow>, bool)> {
        let cases = self.db.select::<OrthoCase>("WHERE PatNum = ?", (pat_num,))?;
        let nums = cases.iter().map(|x| x.ortho_case_num.to_string()).collect::<Vec<_>>().join(",");
        let links = if nums.is_empty() { vec![] } else { self.db.select::<OrthoProcLink>(&format!("WHERE OrthoCaseNum IN ({nums})"), ())? };
        let pnums = links.iter().map(|x| x.proc_num.to_string()).collect::<Vec<_>>().join(",");
        let procs = if pnums.is_empty() { vec![] } else { self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({pnums})"), ())? };
        let mut add_on = true;
        let mut rows = vec![];
        for c in cases {
            if hide_inactive && !c.is_active {
                continue;
            }
            let mut cells: [String; 4] = Default::default();
            if c.is_active {
                cells[0] = "X".into();
                add_on = false;
            }
            if c.is_transfer {
                cells[1] = "X".into();
                cells[2] = crate::format::short_date(c.banding_date);
            } else {
                let b = links.iter().find(|x| x.proc_link_type == OrthoProcType::Banding && x.ortho_case_num == c.ortho_case_num).and_then(|l| procs.iter().find(|p| p.proc_num == l.proc_num));
                cells[2] = match b {
                    Some(p) if p.proc_status == ProcStat::C || (p.proc_status == ProcStat::TP && p.apt_num != 0) => crate::format::short_date(p.proc_date),
                    _ => "Banding Not Scheduled".into(),
                };
            }
            let d = links.iter().find(|x| x.proc_link_type == OrthoProcType::Debond && x.ortho_case_num == c.ortho_case_num).and_then(|l| procs.iter().find(|p| p.proc_num == l.proc_num));
            cells[3] = match d {
                Some(p) if p.proc_status == ProcStat::C => crate::format::short_date(p.proc_date),
                _ => "Debond Incomplete".into(),
            };
            rows.push(OrthoCaseRow { case: c, cells });
        }
        Ok((rows, add_on))
    }

    /// ButMakeOrthoCaseActive_Click (OrthoCases.Activate): the message when the case has a completed debond.
    pub fn ortho_case_activate(&mut self, case_num: i64, pat_num: i64) -> Result<Option<&'static str>> {
        let Some(case) = self.db.select_one::<OrthoCase>(case_num)? else { return Ok(None) };
        let link = self.db.select::<OrthoPlanLink>("WHERE OrthoCaseNum = ? AND LinkType = ?", (case_num, OrthoPlanLinkType::OrthoSchedule.0))?.into_iter().next().unwrap_or_default();
        let sched = self.db.select_one::<OrthoSchedule>(link.f_key)?.unwrap_or_default();
        let (mut c, mut s, mut l) = (case.clone(), sched.clone(), link.clone());
        c.is_active = true;
        s.is_active = true;
        l.is_active = true;
        self.db.update(&c, &case)?;
        self.db.update(&s, &sched)?;
        self.db.update(&l, &link)?;
        // DeactivateOthersForPat.
        let others: Vec<i64> = self.db.select::<OrthoCase>("WHERE PatNum = ?", (pat_num,))?.iter().filter(|x| x.ortho_case_num != case_num).map(|x| x.ortho_case_num).collect();
        if !others.is_empty() {
            let list = others.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("UPDATE orthocase SET orthocase.IsActive=0 WHERE orthocase.OrthoCaseNum IN({list})"), ())?;
            self.db.execute(&format!("UPDATE orthoplanlink SET orthoplanlink.IsActive=0 WHERE orthoplanlink.OrthoCaseNum IN({list})"), ())?;
            let scheds: Vec<String> = self.db.select::<OrthoPlanLink>(&format!("WHERE LinkType = 0 AND OrthoCaseNum IN ({list})"), ())?.iter().map(|x| x.f_key.to_string()).collect();
            if !scheds.is_empty() {
                self.db.execute(&format!("UPDATE orthoschedule SET orthoschedule.IsActive=0 WHERE orthoschedule.OrthoScheduleNum IN({})", scheds.join(",")), ())?;
            }
        }
        let debond = !self.db.select::<OrthoProcLink>("WHERE OrthoCaseNum = ? AND ProcLinkType = ?", (case_num, OrthoProcType::Debond.0))?.is_empty();
        Ok(debond.then_some("The activated Ortho Case has a completed debond procedure. This procedure must be detached before others can be added."))
    }

    /// FormProcBandingSelect's list (Procedures.GetProcsForFormProcBandingSelect): the patient's treatment-planned
    /// procedures with a banding code, unordered as 24.3 reads them; with each one's code and description.
    pub fn ortho_banding_choices(&mut self, pat_num: i64) -> Result<Vec<(Procedure, String, String)>> {
        let codes = self.db.pref("OrthoBandingCodes")?.unwrap_or_default();
        if codes.is_empty() {
            return Ok(vec![]);
        }
        let list = codes.split(',').map(|x| format!("'{}'", x.trim().replace('\'', "''"))).collect::<Vec<_>>().join(",");
        let rows = self.db.rows_text(&format!(
            "SELECT procedurelog.ProcNum FROM procedurelog JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum WHERE procedurelog.PatNum={pat_num} AND procedurelog.ProcStatus={} AND procedurecode.ProcCode IN({list})",
            ProcStat::TP.0
        ))?;
        let mut out = vec![];
        for r in rows {
            let n = r[0].as_i64();
            if let Some(p) = self.db.select_one::<Procedure>(n)? {
                let c = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                out.push((p, c.proc_code, c.descript));
            }
        }
        Ok(out)
    }

    /// FormProcBandingSelect's SelectProcedure: the refusal for a discounted procedure.
    pub fn ortho_banding_pick(&mut self, e: &mut OrthoCaseEdit, p: &Procedure) -> Result<Option<&'static str>> {
        // 24.3 shows the message and still closes the picker with OK, with no procedure: the window takes that as the
        // banding (none), keeping the old text, and enables the boxes as for a picked one.
        let msg = if p.discount != 0.0 {
            e.banding = None;
            Some("Banding Procedures with discounts cannot be attached to an ortho case.")
        } else {
            e.banding = Some(p.clone());
            let c = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            e.banding_text = format!("{} - {}", c.proc_code, c.abbr_desc);
            None
        };
        e.set_transfer(false, true);
        e.fields_on = true;
        e.banding_on = true;
        Ok(msg)
    }

    /// FormOrthoCase_Load.
    pub fn ortho_case_open(&mut self, pat_num: i64, case_num: Option<i64>) -> Result<OrthoCaseEdit> {
        let plans = self.db.select::<PatPlan>("WHERE PatNum = ?", (pat_num,))?.len();
        let mut e = OrthoCaseEdit { pat_num, show_secondary: plans > 1, banding_date_label: "Banding Date".into(), debond_date_label: "Expected Debond Date".into(), length_label: "Expected days of treatment".into(), ..Default::default() };
        let Some(num) = case_num else {
            e.is_new = true;
            if !e.show_secondary {
                e.secondary = "0.00".into();
            }
            // A new case starts with only the transfer box and the banding button; the fields come with one of them.
            e.transfer_on = true;
            e.banding_date_on = true;
            e.debond_date_on = true;
            return Ok(e);
        };
        e.case = self.db.select_one::<OrthoCase>(num)?.ok_or_else(|| crate::Error("The ortho case no longer exists.".into()))?;
        e.case_old = e.case.clone();
        e.plan_link = self.db.select::<OrthoPlanLink>("WHERE OrthoCaseNum = ? AND LinkType = ?", (num, OrthoPlanLinkType::OrthoSchedule.0))?.into_iter().next().unwrap_or_default();
        e.plan_link_old = e.plan_link.clone();
        e.schedule = self.db.select_one::<OrthoSchedule>(e.plan_link.f_key)?.unwrap_or_default();
        e.schedule_old = e.schedule.clone();
        if !e.case.is_transfer {
            e.banding_link = self.db.select::<OrthoProcLink>("WHERE OrthoCaseNum = ? AND ProcLinkType = ?", (num, OrthoProcType::Banding.0))?.into_iter().next();
            if let Some(l) = &e.banding_link {
                e.banding = self.db.select_one::<Procedure>(l.proc_num)?;
            }
        }
        e.debond_link = self.db.select::<OrthoProcLink>("WHERE OrthoCaseNum = ? AND ProcLinkType = ?", (num, OrthoProcType::Debond.0))?.into_iter().next();
        if let Some(l) = &e.debond_link {
            e.debond = self.db.select_one::<Procedure>(l.proc_num)?;
        }
        e.visit_links = self.db.select::<OrthoProcLink>("WHERE OrthoCaseNum = ? AND ProcLinkType = ?", (num, OrthoProcType::Visit.0))?;
        // Procedures.GetManyProc: one query, the procedures in the table's order.
        if !e.visit_links.is_empty() {
            let list = e.visit_links.iter().map(|l| l.proc_num.to_string()).collect::<Vec<_>>().join(",");
            e.visits = self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({list})"), ())?;
        }
        e.pat_plan_link = self.db.select::<OrthoPlanLink>("WHERE OrthoCaseNum = ? AND LinkType = ?", (num, OrthoPlanLinkType::PatPayPlan.0))?.into_iter().next();
        e.is_transfer = e.case.is_transfer;
        if let Some(b) = e.banding.clone() {
            let c = self.db.select_one::<ProcedureCode>(b.code_num)?.unwrap_or_default();
            e.banding_text = format!("{} - {}", c.proc_code, c.abbr_desc);
        }
        e.fill_existing();
        Ok(e)
    }

    /// ButSave_Click (after HasErrors): a new case with its schedule, the schedule's link and the banding's link; or
    /// UpdateOrthoCase. Then the detached links are deleted.
    pub fn ortho_case_save(&mut self, e: &mut OrthoCaseEdit) -> Result<()> {
        if let Some(m) = e.errors() {
            return fail(m);
        }
        let date = |t: &str| crate::format::parse_short_date(t).unwrap_or(cd_model::table::MIN_DATE);
        if e.is_new {
            let mut c = OrthoCase {
                pat_num: e.pat_num,
                fee: num(&e.total_fee),
                fee_ins_primary: num(&e.primary),
                fee_ins_secondary: num(&e.secondary),
                fee_pat: num(&e.patient_fee),
                banding_date: date(&e.banding_date),
                debond_date_expected: date(&e.debond_date),
                is_transfer: e.is_transfer,
                sec_user_num_entry: self.user.user_num,
                is_active: true,
                ..Default::default()
            };
            if let Some(b) = e.banding.as_ref().filter(|b| b.apt_num != 0) {
                c.banding_date = b.proc_date;
            }
            self.db.insert(&mut c)?;
            e.case = c.clone();
            let mut s = OrthoSchedule { banding_amount: num(&e.banding_amount), debond_amount: num(&e.debond_amount), visit_amount: num(&e.visit_amount), is_active: true, ..Default::default() };
            self.db.insert(&mut s)?;
            let mut pl = OrthoPlanLink { ortho_case_num: c.ortho_case_num, link_type: OrthoPlanLinkType::OrthoSchedule, f_key: s.ortho_schedule_num, is_active: true, sec_user_num_entry: self.user.user_num, ..Default::default() };
            self.db.insert(&mut pl)?;
            if !c.is_transfer {
                // 24.3 needs the banding procedure here (it fails without one).
                let Some(b) = e.banding.clone() else { return fail("A banding procedure is required.") };
                let mut l = OrthoProcLink { ortho_case_num: c.ortho_case_num, proc_num: b.proc_num, sec_user_num_entry: self.user.user_num, proc_link_type: OrthoProcType::Banding, ..Default::default() };
                self.db.insert(&mut l)?;
            }
        } else {
            self.ortho_case_update(e)?;
        }
        self.ortho_delete_detached(e)?;
        Ok(())
    }

    fn ortho_delete_detached(&mut self, e: &mut OrthoCaseEdit) -> Result<()> {
        let list: Vec<String> = e.detached.iter().map(|x| x.ortho_proc_link_num.to_string()).collect();
        if !list.is_empty() {
            self.db.execute(&format!("DELETE FROM orthoproclink WHERE OrthoProcLinkNum IN({})", list.join(",")), ())?;
        }
        e.detached.clear();
        Ok(())
    }

    /// UpdateOrthoCase.
    fn ortho_case_update(&mut self, e: &mut OrthoCaseEdit) -> Result<()> {
        let date = |t: &str| crate::format::parse_short_date(t).unwrap_or(cd_model::table::MIN_DATE);
        e.case.fee = num(&e.total_fee);
        e.case.fee_ins_primary = num(&e.primary);
        e.case.fee_ins_secondary = num(&e.secondary);
        e.case.fee_pat = num(&e.patient_fee);
        e.case.banding_date = date(&e.banding_date);
        e.case.is_transfer = e.is_transfer;
        if e.debond.is_none() {
            e.case.debond_date_expected = date(&e.debond_date);
            e.case.debond_date = cd_model::table::MIN_DATE;
        }
        if e.is_transfer {
            if let Some(l) = &e.banding_link {
                self.db.execute("DELETE FROM orthoproclink WHERE OrthoProcLinkNum = ?", (l.ortho_proc_link_num,))?;
            }
        } else {
            let banding_num = e.banding.as_ref().map_or(0, |b| b.proc_num);
            match &e.banding_link {
                None => {
                    let mut l = OrthoProcLink { ortho_case_num: e.case.ortho_case_num, proc_num: banding_num, sec_user_num_entry: self.user.user_num, proc_link_type: OrthoProcType::Banding, ..Default::default() };
                    self.db.insert(&mut l)?;
                }
                Some(old) => {
                    let mut n = old.clone();
                    n.proc_num = banding_num;
                    self.db.update(&n, old)?;
                }
            }
            if let Some(b) = e.banding.as_ref().filter(|b| b.apt_num != 0) {
                e.case.banding_date = b.proc_date;
            }
        }
        self.db.update(&e.case, &e.case_old)?;
        e.schedule.banding_amount = num(&e.banding_amount);
        e.schedule.debond_amount = num(&e.debond_amount);
        e.schedule.visit_amount = num(&e.visit_amount);
        self.db.update(&e.schedule, &e.schedule_old)?;
        self.db.update(&e.plan_link, &e.plan_link_old)?;
        Ok(())
    }

    /// ButCloseOrthoCase_Click (after HasErrors): the case, its schedule and their link made inactive and saved.
    pub fn ortho_case_close(&mut self, e: &mut OrthoCaseEdit) -> Result<()> {
        if let Some(m) = e.errors() {
            return fail(m);
        }
        e.case.is_active = false;
        e.schedule.is_active = false;
        e.plan_link.is_active = false;
        self.ortho_case_update(e)?;
        self.ortho_delete_detached(e)
    }

    /// OrthoCases.Delete: the case, its schedule, the schedule's link, its procedure links and its payment plan link.
    pub fn ortho_case_delete(&mut self, e: &OrthoCaseEdit) -> Result<()> {
        let num = e.case.ortho_case_num;
        self.db.execute("DELETE FROM orthocase WHERE OrthoCaseNum = ?", (num,))?;
        self.db.execute("DELETE FROM orthoschedule WHERE OrthoScheduleNum = ?", (e.schedule.ortho_schedule_num,))?;
        self.db.execute("DELETE FROM orthoplanlink WHERE OrthoPlanLinkNum = ?", (e.plan_link.ortho_plan_link_num,))?;
        let links: Vec<String> = self.db.select::<OrthoProcLink>("WHERE OrthoCaseNum = ?", (num,))?.iter().map(|x| x.ortho_proc_link_num.to_string()).collect();
        if !links.is_empty() {
            self.db.execute(&format!("DELETE FROM orthoproclink WHERE OrthoProcLinkNum IN({})", links.join(",")), ())?;
        }
        if let Some(l) = &e.pat_plan_link {
            self.db.execute("DELETE FROM orthoplanlink WHERE OrthoPlanLinkNum = ?", (l.ortho_plan_link_num,))?;
        }
        Ok(())
    }

    /// ButDetachProc_Click's choice: the rows from `first` down (24.3 always selects every row below the clicked one).
    /// Ok(true) when the banding was in them, which needs the case deleted (asked first); else the procedures are
    /// detached in the window (saved with Save or Close).
    pub fn ortho_case_detach(&mut self, e: &mut OrthoCaseEdit, first: usize) -> Result<bool> {
        let rows = e.schedule_rows();
        let picked: Vec<&OrthoScheduleRow> = rows.iter().skip(first).filter(|r| r.done).collect();
        if picked.is_empty() {
            return Ok(false);
        }
        if rows.get(first).is_some_and(|r| r.done && e.banding.as_ref().is_some_and(|b| b.proc_num == r.proc_num)) {
            return Ok(true);
        }
        let nums: Vec<i64> = picked.iter().map(|r| r.proc_num).collect();
        for n in nums {
            if e.debond.as_ref().is_some_and(|d| d.proc_num == n) {
                e.debond = None;
                if let Some(l) = e.debond_link.take() {
                    e.detached.push(l);
                }
            } else {
                let (gone, keep): (Vec<OrthoProcLink>, Vec<OrthoProcLink>) = e.visit_links.drain(..).partition(|x| x.proc_num == n);
                e.detached.extend(gone);
                e.visit_links = keep;
                e.visits.retain(|x| x.proc_num != n);
            }
        }
        e.fill_existing();
        Ok(false)
    }
}

/// Opening a procedure linked to an ortho case: the boxes Edit Procedure disables (fee, Change, Do Not Bill To Ins,
/// discount, the adjustment buttons), and Edit Anyway's message.
pub const ORTHO_EDIT_ANYWAY: &str = "Not allowed to edit specific procedure fields for procedures linked to an ortho case.";


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f2_formats_as_net_framework() {
        assert_eq!(f2(166.665), "166.67");
        assert_eq!(f2(-0.0000001), "0.00");
        assert_eq!(f2(0.004), "0.00");
        assert_eq!(f2(0.005), "0.01");
        assert_eq!(f2(1000.0), "1000.00");
        assert_eq!(f2(233.33333333), "233.33");
        assert_eq!(f2(-12.345), "-12.35");
        assert_eq!(f2(99.995), "100.00");
        let last = 700.0 - 3.0 * 233.33;
        assert_eq!(f2(last / 1000.0 * 100.0), "0.00", "{}", last / 1000.0 * 100.0);
        assert_eq!(f2(0.0004), "0.00");
        assert_eq!(f2(0.006), "0.01");
    }

    #[test]
    fn planned_visits_rounds_up_short_counts() {
        assert_eq!(planned_visits(200.0, 100.0, 300.0, 1000.0), 3);
        // 233.33 x 3 = 699.99 falls short of 700: a fourth visit.
        assert_eq!(planned_visits(200.0, 100.0, 233.33, 1000.0), 4);
        assert_eq!(planned_visits(0.0, 0.0, 0.0, 1000.0), 0);
        assert_eq!(planned_visits(1000.0, 500.0, 250.0, 5000.0), 14);
    }
}
