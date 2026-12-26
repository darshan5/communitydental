//! The Treatment Plan module's rules: keeping the active and unassigned plans in step with the treatment-planned
//! procedures, loading a patient's plans, estimating the active plan with claim history in priority order, and the grid
//! rows with subtotals and totals (TreatPlans.AuditPlans, TreatmentPlanModules).
use crate::estimates::InsData;
use crate::ins_hist::{hist_for_proc, ClaimProcHist, History};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate};
use std::collections::HashMap;

/// What a grid row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TpRowType {
    Proc,
    SubTotal,
    Total,
}

/// One row of the treatment plan grid (TpRow).
#[derive(Clone, Debug)]
pub struct TpRow {
    pub row_type: TpRowType,
    /// The procedure, for a procedure row of a current plan; the saved line's original procedure for a saved plan.
    pub proc_num: i64,
    pub done: String,
    pub priority: String,
    pub tth: String,
    pub surf: String,
    pub code: String,
    pub description: String,
    pub fee: f64,
    pub pri_ins: f64,
    pub sec_ins: f64,
    pub discount: f64,
    pub pat: f64,
    /// -1 when the procedure isn't billed to insurance.
    pub fee_allowed: f64,
    pub tax_est: f64,
    pub cat_perc_ucr: f64,
    pub prognosis: String,
    pub dx: String,
    pub proc_abbr: String,
    pub prov_num: i64,
    pub date_tp: NaiveDate,
    pub clinic_num: i64,
    pub appt: String,
    /// Text color as 0xRRGGBB; priority colors, black for none.
    pub color: u32,
    pub bold: bool,
}

impl TpRow {
    fn new(row_type: TpRowType) -> TpRow {
        TpRow {
            row_type,
            proc_num: 0,
            done: String::new(),
            priority: String::new(),
            tth: String::new(),
            surf: String::new(),
            code: String::new(),
            description: String::new(),
            fee: 0.0,
            pri_ins: 0.0,
            sec_ins: 0.0,
            discount: 0.0,
            pat: 0.0,
            fee_allowed: 0.0,
            tax_est: 0.0,
            cat_perc_ucr: 0.0,
            prognosis: String::new(),
            dx: String::new(),
            proc_abbr: String::new(),
            prov_num: 0,
            date_tp: NaiveDate::default(),
            clinic_num: 0,
            appt: String::new(),
            color: 0,
            bold: false,
        }
    }
}

/// Which totals and amounts the grid shows (the module's check boxes).
#[derive(Clone, Copy, Debug)]
pub struct TpShow {
    pub max_deductions: bool,
    pub discount: bool,
    pub subtotals: bool,
    pub totals: bool,
}

impl Default for TpShow {
    fn default() -> Self {
        TpShow { max_deductions: true, discount: true, subtotals: true, totals: true }
    }
}

/// A patient's treatment plans and what the module shows of them (TPModuleData).
pub struct TpModule {
    pub ins: InsData,
    /// Active first, then inactive, then saved by date.
    pub plans: Vec<TreatPlan>,
    pub procs: Vec<Procedure>,
    pub proc_tps: Vec<ProcTP>,
    pub priorities: Vec<Def>,
    pub prognoses: Vec<Def>,
    pub diagnoses: Vec<Def>,
    pub appointments: Vec<Appointment>,
    /// DisplayFields.GetForCategory(TreatmentPlanModule): the saved columns, or the defaults.
    pub fields: Vec<DisplayField>,
    pub prov_abbrs: HashMap<i64, String>,
    pub clinic_abbrs: HashMap<i64, String>,
}

impl TpModule {
    /// HasSubstCodeForTpRow: a valid code that one of the patient's plans allows a different substitute for.
    pub fn has_subst_code(&self, code: &str, tooth: &str) -> bool {
        let Some(pc) = self.ins.codes.values().find(|c| !code.is_empty() && c.proc_code == code) else { return false };
        let subs: Vec<&InsSub> = self.ins.subs.iter().filter(|s| self.ins.pat_plans.iter().any(|pp| pp.ins_sub_num == s.ins_sub_num)).collect();
        self.ins.plans.iter().filter(|p| subs.iter().any(|s| s.plan_num == p.plan_num)).any(|plan| {
            if !self.ins.has_subst_code_for_plan(plan, pc.code_num) {
                return false;
            }
            let sub = self.ins.substitute_code_num(&pc.proc_code, tooth, plan.plan_num);
            sub != pc.code_num && sub > 0
        })
    }

    pub(crate) fn def_name(defs: &[Def], num: i64) -> String {
        defs.iter().find(|d| d.def_num == num).map(|d| d.item_name.clone()).unwrap_or_default()
    }

    /// Defs.GetColor for a priority, white shown as black.
    pub(crate) fn priority_color(&self, num: i64) -> u32 {
        let c = self.priorities.iter().find(|d| d.def_num == num).map_or(0, |d| d.item_color as u32 & 0xFF_FFFF);
        if c == 0xFF_FFFF { 0 } else { c }
    }

    /// GetApptStatusAbbr: X on a scheduled appointment, U on one in the unscheduled list, P on a planned one.
    fn appt_abbr(&self, planned: i64, apt: i64) -> String {
        if apt > 0 {
            let unsched = self.appointments.iter().find(|a| a.apt_num == apt).is_some_and(|a| a.apt_status == ApptStatus::UnschedList);
            return if unsched { "U" } else { "X" }.into();
        }
        if planned > 0 { "P".into() } else { String::new() }
    }
}

/// Tooth.DisplayRange for the universal numbering: two teeth with a comma, three or more in a row with a dash.
pub fn display_range(teeth: &str) -> String {
    display_range_nom(teeth, 0)
}

/// Tooth.DisplayRange in the office's numbering (UseInternationalToothNumbers): ranges use dashes and each tooth goes
/// through Tooth.Display.
pub fn display_range_nom(teeth: &str, nomenclature: i64) -> String {
    let d = |t: &str| crate::tooth_chart::display(t, nomenclature);
    let t = teeth.replace(' ', "");
    if t.is_empty() {
        return String::new();
    }
    let mut list: Vec<String> = t.split(',').map(String::from).collect();
    if list.len() <= 2 {
        return list.iter().map(|t| d(t)).collect::<Vec<_>>().join(",");
    }
    let ordinal = |s: &str| -> i64 {
        // Tooth.ToOrdinal: permanent 1-32, primary A-T after them.
        if let Ok(n) = s.parse::<i64>() {
            return n;
        }
        let c = s.chars().next().unwrap_or('A');
        if c.is_ascii_uppercase() && c <= 'T' { 32 + (c as i64 - 'A' as i64 + 1) } else { 0 }
    };
    list.sort_by_key(|s| ordinal(s));
    let mut out = String::new();
    let mut in_row = 1;
    for i in 0..list.len() - 1 {
        let cur = ordinal(&list[i]);
        let next = ordinal(&list[i + 1]);
        if next - cur == 1 && cur != 16 && cur != 32 {
            in_row += 1;
        } else {
            in_row = 1;
        }
        if in_row < 3 {
            if !out.is_empty() && !out.ends_with('-') {
                out.push(',');
            }
            out += &d(&list[i]);
        } else if in_row == 3 {
            out.push('-');
        }
    }
    if !out.is_empty() && !out.ends_with('-') {
        out.push(',');
    }
    out += &d(&list[list.len() - 1]);
    out
}

impl Session {
    /// TreatPlans.AuditPlans: makes the active plan when there are treatment-planned procedures and none exists, keeps
    /// one active plan, puts loose inactive procedures on an "Unassigned" plan, and keeps procedure statuses, priorities
    /// and attachments in step.
    pub fn audit_plans(&mut self, pat_num: i64) -> Result<()> {
        // The callers pass Discount when the patient has a discount plan, else Insurance.
        let tp_type = self.dp_tp_type(pat_num)?;
        let discount_sub = self.dp_sub_for_pat(pat_num)?;
        let discount_plan = self.dp_plan_for_pat(pat_num)?;
        let mut plans = self.db.select::<TreatPlan>("WHERE PatNum = ?", (pat_num,))?;
        let mut active = plans.iter().find(|p| p.tp_status == TreatPlanStatus::Active).cloned();
        let mut unassigned = plans.iter().find(|p| p.tp_status == TreatPlanStatus::Inactive && p.heading == "Unassigned").cloned();
        let plan_nums: Vec<String> = plans.iter().map(|p| p.treat_plan_num.to_string()).collect();
        let mut attaches = if plan_nums.is_empty() { vec![] } else { self.db.select::<TreatPlanAttach>(&format!("WHERE TreatPlanNum IN ({})", plan_nums.join(",")), ())? };
        let mut procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus IN (?, ?)", (pat_num, ProcStat::TP.0, ProcStat::TPi.0))?;
        // Procedures.GetProcsByStatusForPat has no ORDER BY, and the discount plan amounts follow its order: the rows as
        // 24.3's text query returns them (a prepared statement can come back in another order).
        let order: Vec<i64> = self
            .db
            .rows_text(&format!("SELECT * FROM procedurelog WHERE PatNum={pat_num} AND ProcStatus IN ({},{})", ProcStat::TP.0, ProcStat::TPi.0))?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        procs.sort_by_key(|p| order.iter().position(|n| *n == p.proc_num).unwrap_or(usize::MAX));
        let attached: Vec<i64> = attaches.iter().map(|a| a.proc_num).collect();
        let (mut for_active, mut for_inactive): (Vec<Procedure>, Vec<Procedure>) = (vec![], vec![]);
        for p in &procs {
            let on_active = active.as_ref().is_some_and(|ap| attaches.iter().any(|a| a.proc_num == p.proc_num && a.treat_plan_num == ap.treat_plan_num));
            if p.proc_status == ProcStat::TP || p.apt_num > 0 || p.planned_apt_num > 0 || on_active {
                for_active.push(p.clone());
            } else {
                for_inactive.push(p.clone());
            }
        }
        let note = self.db.pref("TreatmentPlanNote")?.unwrap_or_default();
        if active.is_none() && !for_active.is_empty() {
            let mut tp = TreatPlan {
                heading: "Active Treatment Plan".into(),
                note: note.clone(),
                tp_status: TreatPlanStatus::Active,
                pat_num,
                sec_user_num_entry: self.user.user_num,
                tp_type,
                ..Default::default()
            };
            self.db.insert(&mut tp)?;
            plans.push(tp.clone());
            active = Some(tp);
        }
        if let Some(ap) = &active {
            for p in plans.iter_mut().filter(|p| p.tp_status == TreatPlanStatus::Active && p.treat_plan_num != ap.treat_plan_num) {
                let old = p.clone();
                p.tp_status = TreatPlanStatus::Inactive;
                self.db.update(&*p, &old)?;
            }
        }
        if unassigned.is_none() && for_inactive.iter().any(|p| !attached.contains(&p.proc_num)) {
            let mut tp = TreatPlan {
                heading: "Unassigned".into(),
                note,
                tp_status: TreatPlanStatus::Inactive,
                pat_num,
                sec_user_num_entry: self.user.user_num,
                tp_type,
                ..Default::default()
            };
            self.db.insert(&mut tp)?;
            plans.push(tp.clone());
            unassigned = Some(tp);
        }
        let discounts = if discount_sub.is_some() && !for_active.is_empty() { self.dp_procs(&for_active, discount_sub.as_ref(), discount_plan.as_ref(), None)? } else { vec![] };
        let un_num = unassigned.as_ref().map(|u| u.treat_plan_num);
        for p in &mut for_active {
            let old = p.clone();
            p.proc_status = ProcStat::TP;
            let ap = active.as_ref().map_or(0, |a| a.treat_plan_num);
            if attached.contains(&p.proc_num) {
                if let Some(u) = un_num {
                    attaches.retain(|a| !(a.proc_num == p.proc_num && a.treat_plan_num == u));
                }
                match attaches.iter().find(|a| a.proc_num == p.proc_num && a.treat_plan_num == ap) {
                    None => attaches.push(TreatPlanAttach { proc_num: p.proc_num, treat_plan_num: ap, priority: p.priority, ..Default::default() }),
                    Some(a) => p.priority = a.priority,
                }
            } else {
                attaches.push(TreatPlanAttach { proc_num: p.proc_num, treat_plan_num: ap, priority: p.priority, ..Default::default() });
            }
            p.discount_plan_amt = if discount_sub.is_some() {
                // First(): a missing entry would throw in 24.3; the plan is always found here.
                discounts.iter().find(|d| d.proc_num == p.proc_num).map_or(0.0, |d| d.amt)
            } else {
                0.0
            };
            self.db.update(&*p, &old)?;
        }
        for p in &mut for_inactive {
            let old = p.clone();
            p.priority = 0;
            self.db.update(&*p, &old)?;
            if let Some(u) = un_num {
                if !attached.contains(&p.proc_num) {
                    attaches.push(TreatPlanAttach { treat_plan_num: u, proc_num: p.proc_num, priority: 0, ..Default::default() });
                }
            }
        }
        let proc_nums: Vec<i64> = procs.iter().map(|p| p.proc_num).collect();
        attaches.retain(|a| proc_nums.contains(&a.proc_num));
        if let Some(u) = un_num {
            let others: Vec<(i64, i64)> = attaches.iter().map(|a| (a.proc_num, a.treat_plan_num)).collect();
            attaches.retain(|a| !(a.treat_plan_num == u && others.iter().any(|(p, t)| *p == a.proc_num && *t != u)));
        }
        for plan in &plans {
            let wanted: Vec<TreatPlanAttach> = attaches.iter().filter(|a| a.treat_plan_num == plan.treat_plan_num).cloned().collect();
            self.sync_attaches(plan.treat_plan_num, wanted)?;
        }
        if let Some(u) = un_num {
            if self.db.select::<TreatPlanAttach>("WHERE TreatPlanNum = ?", (u,))?.is_empty() {
                self.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (u,))?;
            }
        }
        Ok(())
    }

    /// TreatPlanAttaches.Sync: makes a plan's attachments the given ones (matched by procedure).
    fn sync_attaches(&mut self, treat_plan_num: i64, wanted: Vec<TreatPlanAttach>) -> Result<()> {
        let existing = self.db.select::<TreatPlanAttach>("WHERE TreatPlanNum = ?", (treat_plan_num,))?;
        for e in &existing {
            match wanted.iter().find(|w| w.proc_num == e.proc_num && (w.treat_plan_attach_num == 0 || w.treat_plan_attach_num == e.treat_plan_attach_num)) {
                None => {
                    self.db.execute("DELETE FROM treatplanattach WHERE TreatPlanAttachNum = ?", (e.treat_plan_attach_num,))?;
                }
                Some(w) if w.priority != e.priority => {
                    let mut n = e.clone();
                    n.priority = w.priority;
                    self.db.update(&n, e)?;
                }
                _ => {}
            }
        }
        for w in wanted {
            if !existing.iter().any(|e| e.proc_num == w.proc_num) {
                let mut n = TreatPlanAttach { treat_plan_attach_num: 0, ..w };
                self.db.insert(&mut n)?;
            }
        }
        Ok(())
    }

    /// TreatmentPlanModules.GetModuleData, after AuditPlans: everything the module shows for a patient.
    pub fn tp_module(&mut self, pat_num: i64) -> Result<TpModule> {
        self.audit_plans(pat_num)?;
        let ins = self.ins_data(pat_num)?;
        let mut plans = self.db.select::<TreatPlan>("WHERE PatNum = ?", (pat_num,))?;
        plans.sort_by_key(|p| (p.tp_status != TreatPlanStatus::Active, p.tp_status != TreatPlanStatus::Inactive, p.date_tp));
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? ORDER BY ProcDate", (pat_num,))?;
        let proc_tps = self.db.select::<ProcTP>("WHERE PatNum = ? ORDER BY ItemOrder", (pat_num,))?;
        let defs = |s: &mut Session, c: DefCat| s.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (c.0,));
        let priorities = defs(self, DefCat::TxPriorities)?;
        let prognoses = defs(self, DefCat::Prognosis)?;
        let diagnoses = defs(self, DefCat::Diagnosis)?;
        let apt_nums: Vec<String> = procs.iter().flat_map(|p| [p.apt_num, p.planned_apt_num]).filter(|n| *n != 0).map(|n| n.to_string()).collect();
        let appointments = if apt_nums.is_empty() { vec![] } else { self.db.select::<Appointment>(&format!("WHERE AptNum IN ({})", apt_nums.join(",")), ())? };
        let ctx = self.display_fields_ctx()?;
        let fields = self.display_fields_for(DisplayFieldCategory::TreatmentPlanModule, &ctx)?;
        let prov_abbrs = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let clinic_abbrs = self.db.select::<Clinic>("", ())?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        crate::security_log::write(&mut self.db, &self.user, EnumPermType::TPModule, pat_num, "", 0)?;
        Ok(TpModule { ins, plans, procs, proc_tps, priorities, prognoses, diagnoses, appointments, fields, prov_abbrs, clinic_abbrs })
    }

    /// The procedures of a current plan in grid order (Procedures.SortListByTreatPlanPriority with the plan's
    /// attachments): by priority with none last, then tooth when sorting by tooth, then date and number.
    pub fn plan_procs(&mut self, m: &TpModule, plan: &TreatPlan) -> Result<(Vec<Procedure>, Vec<TreatPlanAttach>)> {
        let attaches = self.db.select::<TreatPlanAttach>("WHERE TreatPlanNum = ?", (plan.treat_plan_num,))?;
        let by_tooth = self.db.pref("TreatPlanSortByTooth")?.as_deref() == Some("1");
        let order: HashMap<i64, i64> = m.priorities.iter().map(|d| (d.def_num, d.item_order as i64)).collect();
        let prio = |proc_num: i64| -> i64 {
            let p = attaches.iter().rev().find(|a| a.proc_num == proc_num).map_or(0, |a| a.priority);
            if p == 0 { -1 } else { *order.get(&p).unwrap_or(&0) }
        };
        let mut procs: Vec<Procedure> = m
            .procs
            .iter()
            .filter(|p| attaches.iter().any(|a| a.proc_num == p.proc_num))
            .filter(|p| p.proc_status == ProcStat::TP || p.proc_status == ProcStat::TPi)
            .cloned()
            .collect();
        procs.sort_by_key(|p| (prio(p.proc_num) < 0, prio(p.proc_num), if by_tooth { crate::appt_edit::tooth_int(&p.tooth_num) } else { 0 }, p.proc_date, p.proc_num));
        Ok((procs, attaches))
    }

    /// The rows of a current (active or inactive) plan, estimating each procedure with the claim history and those
    /// before it (TreatmentPlanModules.GetActiveTpPlanTpRows). The active plan's estimates are saved when the plan's
    /// date is today, as 24.3 saves them.
    pub fn current_plan_rows(&mut self, m: &TpModule, plan: &TreatPlan, date_tp: NaiveDate, show: TpShow) -> Result<Vec<TpRow>> {
        let data = &m.ins;
        let (mut procs, attaches) = self.plan_procs(m, plan)?;
        if procs.iter().any(|p| !data.codes.contains_key(&p.code_num)) {
            return fail("Missing procedure code. Please run database maintenance.");
        }
        let pat_num = data.patient.pat_num;
        let today = self.today();
        let mut claim_procs = self.db.select::<ClaimProc>("WHERE (Status = ? OR Status = ?) AND PatNum = ?", (ClaimProcStatus::Estimate.0, ClaimProcStatus::CapEstimate.0, pat_num))?;
        let old = claim_procs.clone();
        let checks_frequency = self.db.pref("InsChecksFrequency")?.as_deref() == Some("1");
        let hist: Vec<ClaimProcHist> = if checks_frequency { self.hist_list(data, pat_num, date_tp, -1)? } else { self.hist_list(data, pat_num, today, -1)? };
        let mut looped: Vec<ClaimProcHist> = vec![];
        for p in procs.iter_mut() {
            if checks_frequency {
                p.proc_date = date_tp;
            }
            if p.proc_num_lab != 0 {
                continue;
            }
            let tax = self.compute_estimates(p, &mut claim_procs, false, data, Some(History { hist: &hist, looped: &looped }), false)?;
            if let Some(t) = tax {
                p.tax_amt = t;
            }
            let mut add = hist_for_proc(&claim_procs, p, p.code_num, data, today);
            if checks_frequency {
                for a in &mut add {
                    a.proc_date = date_tp;
                }
            }
            looped.extend(add);
        }
        if date_tp == today && plan.tp_status == TreatPlanStatus::Active {
            self.sync_claim_procs(&mut claim_procs, &old)?;
        }
        self.rows_for(m, &procs, &attaches, &claim_procs, show)
    }

    /// ClaimProcs.Synch: saves new estimates, changes and removals.
    fn sync_claim_procs(&mut self, list: &mut [ClaimProc], old: &[ClaimProc]) -> Result<()> {
        for o in old {
            if !list.iter().any(|c| c.claim_proc_num == o.claim_proc_num) {
                self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (o.claim_proc_num,))?;
            }
        }
        for c in list.iter_mut() {
            if c.claim_proc_num == 0 {
                self.db.insert(c)?;
            } else if let Some(o) = old.iter().find(|o| o.claim_proc_num == c.claim_proc_num) {
                self.db.update(&*c, o)?;
            }
        }
        Ok(())
    }

    fn rows_for(&mut self, m: &TpModule, procs: &[Procedure], attaches: &[TreatPlanAttach], claim_procs: &[ClaimProc], show: TpShow) -> Result<Vec<TpRow>> {
        let data = &m.ins;
        let plan_of = |i: usize| -> Option<(&InsPlan, i64)> {
            let pp = data.pat_plans.get(i)?;
            let sub = data.sub(pp.ins_sub_num);
            data.plan(sub.plan_num).map(|p| (p, pp.ins_sub_num))
        };
        let pri = plan_of(0);
        let sec = plan_of(1);
        let estimate = |proc_num: i64, plan: &InsPlan, sub: i64| claim_procs.iter().find(|c| c.status != ClaimProcStatus::Preauth && c.proc_num == proc_num && c.plan_num == plan.plan_num && c.ins_sub_num == sub);
        let ins_est = |c: &ClaimProc| if c.ins_est_total_override != -1.0 { c.ins_est_total_override } else { c.ins_est_total };
        let ded_display = |c: &ClaimProc| -> f64 {
            if matches!(c.status, ClaimProcStatus::CapEstimate | ClaimProcStatus::CapComplete) {
                -1.0
            } else if c.status == ClaimProcStatus::Estimate {
                if c.ded_est_override != -1.0 { c.ded_est_override } else { c.ded_est }
            } else {
                c.ded_applied
            }
        };
        let priority_of = |proc_num: i64| attaches.iter().find(|a| a.proc_num == proc_num).map_or(0, |a| a.priority);
        // The discount plan's amounts, each counting the ones before it (DiscountPlans.GetDiscountPlanProc).
        let discount_sub = self.dp_sub_for_pat(data.patient.pat_num)?;
        let discount_plan = self.dp_plan_for_pat(data.patient.pat_num)?;
        let discounts = if discount_sub.is_some() && !procs.is_empty() { self.dp_procs(procs, discount_sub.as_ref(), discount_plan.as_ref(), None)? } else { vec![] };
        let mut rows = vec![];
        let mut sub = TpRow::new(TpRowType::SubTotal);
        let mut tot = TpRow::new(TpRowType::Total);
        for (i, p) in procs.iter().enumerate() {
            let code = data.code(p.code_num);
            let mut row = TpRow::new(TpRowType::Proc);
            row.proc_num = p.proc_num;
            row.proc_abbr = code.abbr_desc.clone();
            row.prov_num = p.prov_num;
            row.date_tp = p.date_tp;
            row.clinic_num = p.clinic_num;
            row.appt = m.appt_abbr(p.planned_apt_num, p.apt_num);
            let fee = p.proc_fee * crate::appt_edit::quantity(p);
            let mut pri_deduct = String::new();
            let mut sec_deduct = String::new();
            let mut pri_ins = 0.0;
            let mut allowed = 0.0;
            let dproc = if discount_sub.is_some() { discounts.iter().find(|d| d.proc_num == p.proc_num).cloned() } else { None };
            if let Some(d) = &dproc {
                pri_ins = d.amt;
            }
            if let Some((plan, sub_num)) = pri {
                let cp = estimate(p.proc_num, plan, sub_num);
                match cp {
                    Some(c) if !c.estimate_note.contains("Frequency Limitation") => {
                        if show.max_deductions {
                            pri_ins = ins_est(c);
                            let d = ded_display(c);
                            if d > 0.0 {
                                pri_deduct = format!("\r\nPri Deduct Applied: {}", crate::format::currency(d));
                            }
                        } else {
                            pri_ins = c.base_est;
                        }
                    }
                    Some(c) if c.ins_est_total_override != -1.0 => pri_ins = c.ins_est_total_override,
                    _ => pri_ins = 0.0,
                }
                let no_bill = data.no_bill_ins(&code, Some(plan));
                if cp.is_some_and(|c| c.no_bill_ins) || (cp.is_none() && no_bill) {
                    allowed = -1.0;
                } else if let Some(c) = cp {
                    allowed = if c.allowed_override != -1.0 {
                        c.allowed_override
                    } else {
                        let a = self.allowed_for_proc(data, p, c)?;
                        if a == -1.0 { 0.0 } else { a }
                    };
                }
            }
            let mut sec_ins = 0.0;
            if let Some((plan, sub_num)) = sec {
                if let Some(c) = estimate(p.proc_num, plan, sub_num) {
                    if show.max_deductions {
                        sec_ins = ins_est(c);
                        let d = ded_display(c);
                        if d > 0.0 {
                            sec_deduct = format!("\r\nSec Deduct Applied: {}", crate::format::currency(d));
                        }
                    } else {
                        sec_ins = c.base_est;
                    }
                }
            }
            let write_off: f64 = claim_procs
                .iter()
                .filter(|c| c.proc_num == p.proc_num)
                .map(|c| if c.write_off_est_override != -1.0 { c.write_off_est_override } else if c.write_off_est != -1.0 { c.write_off_est } else { 0.0 })
                .sum();
            let discount = write_off + p.discount;
            let tax = p.tax_amt;
            let pat = (fee - pri_ins - sec_ins - write_off - p.discount + tax).max(0.0);
            let prio = priority_of(p.proc_num);
            row.priority = TpModule::def_name(&m.priorities, prio);
            row.tth = p.tooth_num.clone();
            row.surf = p.surf.clone();
            row.code = code.proc_code.clone();
            let mut descript = if code.layman_term.is_empty() { code.descript.clone() } else { code.layman_term.clone() };
            if !p.tooth_range.is_empty() {
                descript += &format!(" #{}", display_range(&p.tooth_range));
            }
            if show.max_deductions {
                let notes: Vec<&str> = claim_procs.iter().filter(|c| c.proc_num == p.proc_num && !c.estimate_note.is_empty()).map(|c| c.estimate_note.as_str()).collect();
                if !notes.is_empty() {
                    descript += &format!("\r\n{}", notes.join(", "));
                }
            }
            row.description = descript;
            if p.proc_num_lab != 0 {
                row.description = format!("^ ^ {}", row.description);
            }
            row.description += &pri_deduct;
            row.description += &sec_deduct;
            if let Some(d) = &dproc {
                if d.exceeds_freq {
                    row.description += " - Frequency Limitation";
                } else if d.exceeds_max {
                    row.description += " - Over Annual Max";
                }
            }
            row.prognosis = TpModule::def_name(&m.prognoses, p.prognosis);
            row.dx = m.diagnoses.iter().find(|d| d.def_num == p.dx).map(|d| d.item_value.clone()).unwrap_or_default();
            row.fee = fee;
            row.pri_ins = pri_ins;
            row.sec_ins = sec_ins;
            row.discount = discount;
            row.pat = pat;
            row.fee_allowed = allowed;
            row.tax_est = tax;
            row.color = m.priority_color(prio);
            for t in [&mut sub, &mut tot] {
                t.fee += fee;
                t.pri_ins += pri_ins;
                t.sec_ins += sec_ins;
                if allowed > -1.0 {
                    t.fee_allowed += allowed;
                }
                t.tax_est += tax;
                t.discount += discount;
                t.pat += pat;
            }
            rows.push(row);
            let last = i == procs.len() - 1 || priority_of(procs[i + 1].proc_num) != prio;
            if show.subtotals && last {
                let mut s = std::mem::replace(&mut sub, TpRow::new(TpRowType::SubTotal));
                s.description = "Subtotal".into();
                s.color = m.priority_color(prio);
                s.bold = true;
                rows.push(s);
            }
        }
        if show.totals {
            tot.description = "Total".into();
            tot.bold = true;
            rows.push(tot);
        }
        Ok(rows)
    }

    /// InsPlans.GetAllowedForProc: the plan's allowed fee for the procedure's units, held to the fee.
    fn allowed_for_proc(&mut self, data: &InsData, p: &Procedure, c: &ClaimProc) -> Result<f64> {
        let Some(plan) = data.plan(c.plan_num) else { return Ok(-1.0) };
        let subst_none = !data.has_subst_code_for_plan(plan, p.code_num);
        // The Blue Book's allowed amount for the primary plan when the feature is on (BlueBookEstimateData.GetAllowed).
        let bb = if data.prefs.blue_book { self.blue_book_data(data, std::slice::from_ref(p))? } else { None };
        let carrier = match bb.as_ref().filter(|bb| bb.valid_for(c)) {
            Some(bb) => self.blue_book_allowed(bb, data, p, subst_none)?,
            None => self.allowed(data, &data.code(p.code_num).proc_code, plan.fee_sched, plan.allowed_fee_sched, subst_none, &plan.plan_type, &p.tooth_num, p.prov_num, p.clinic_num, plan.plan_num)?,
        };
        Ok(if carrier == -1.0 {
            -1.0
        } else if carrier > p.proc_fee {
            p.proc_fee * crate::appt_edit::quantity(p)
        } else {
            carrier * crate::appt_edit::quantity(p)
        })
    }

    /// The rows of a saved plan, as it was saved (TreatmentPlanModules.GetArchivedTpRows).
    pub fn saved_plan_rows(&self, m: &TpModule, plan: &TreatPlan, show: TpShow) -> Vec<TpRow> {
        let lines: Vec<&ProcTP> = m.proc_tps.iter().filter(|x| x.treat_plan_num == plan.treat_plan_num).collect();
        let mut rows = vec![];
        let mut sub = TpRow::new(TpRowType::SubTotal);
        let mut tot = TpRow::new(TpRowType::Total);
        for (i, l) in lines.iter().enumerate() {
            let mut row = TpRow::new(TpRowType::Proc);
            row.proc_num = l.proc_num_orig;
            if let Some(p) = m.procs.iter().find(|p| p.proc_num == l.proc_num_orig) {
                if p.proc_status == ProcStat::C {
                    row.done = "X".into();
                }
                row.appt = m.appt_abbr(p.planned_apt_num, p.apt_num);
            }
            row.proc_abbr = l.proc_abbr.clone();
            row.priority = TpModule::def_name(&m.priorities, l.priority);
            row.tth = l.tooth_num_tp.clone();
            row.surf = l.surf.clone();
            row.code = l.proc_code.clone();
            row.description = l.descript.clone();
            row.fee = l.fee_amt;
            row.pri_ins = l.pri_ins_amt;
            row.sec_ins = l.sec_ins_amt;
            row.fee_allowed = l.fee_allowed;
            row.tax_est = l.tax_amt;
            row.prov_num = l.prov_num;
            row.date_tp = l.date_tp;
            row.clinic_num = l.clinic_num;
            row.cat_perc_ucr = l.cat_perc_ucr;
            row.discount = l.discount;
            row.pat = l.pat_amt;
            row.prognosis = l.prognosis.clone();
            row.dx = l.dx.clone();
            row.color = m.priority_color(l.priority);
            for t in [&mut sub, &mut tot] {
                t.fee += l.fee_amt;
                if l.fee_allowed > -1.0 {
                    t.fee_allowed += l.fee_allowed;
                }
                t.pri_ins += l.pri_ins_amt;
                t.sec_ins += l.sec_ins_amt;
                t.discount += l.discount;
                t.pat += l.pat_amt;
                t.tax_est += l.tax_amt;
                t.cat_perc_ucr += l.cat_perc_ucr;
            }
            rows.push(row);
            if show.subtotals && (i == lines.len() - 1 || lines[i + 1].priority != l.priority) {
                let mut s = std::mem::replace(&mut sub, TpRow::new(TpRowType::SubTotal));
                s.description = "Subtotal".into();
                s.color = m.priority_color(l.priority);
                s.bold = true;
                rows.push(s);
            }
        }
        if show.totals {
            tot.description = "Total".into();
            tot.bold = true;
            rows.push(tot);
        }
        rows
    }
}

impl Session {
    /// TreatPlans.SetPriorityForProcs: a current plan's attachments, or a saved plan's lines (which needs TreatPlanEdit
    /// for the plan's date).
    pub fn set_tp_priority(&mut self, plan: &TreatPlan, priority: i64, proc_nums: &[i64], plan_count: usize) -> Result<()> {
        if proc_nums.is_empty() {
            return Ok(());
        }
        let list = proc_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        if plan_count > 0 && matches!(plan.tp_status, TreatPlanStatus::Active | TreatPlanStatus::Inactive) {
            self.db.execute(&format!("UPDATE treatplanattach SET Priority = ? WHERE TreatPlanNum = ? AND ProcNum IN ({list})"), (priority, plan.treat_plan_num))?;
            return Ok(());
        }
        self.require_for_date(EnumPermType::TreatPlanEdit, plan.date_tp)?;
        self.db.execute(&format!("UPDATE proctp SET Priority = ? WHERE TreatPlanNum = ? AND ProcNumOrig IN ({list})"), (priority, plan.treat_plan_num))?;
        Ok(())
    }

    /// Saves a plan's note (UpdateTPNoteIfNeeded). The caller has checked that the note may be edited.
    pub fn save_tp_note(&mut self, plan: &TreatPlan, note: &str) -> Result<TreatPlan> {
        let mut new = plan.clone();
        new.note = note.to_string();
        self.db.update(&new, plan)?;
        Ok(new)
    }

    /// New TP: an inactive plan for the patient with the default heading and note, before its edit window opens.
    pub fn new_tp(&mut self, pat_num: i64, note: String) -> TreatPlan {
        let tp_type = if self.db.rows("SELECT 1 FROM discountplansub WHERE PatNum = ? LIMIT 1", (pat_num,)).is_ok_and(|r| !r.is_empty()) { TreatPlanType::Discount } else { TreatPlanType::Insurance };
        TreatPlan { heading: "Inactive Treatment Plan".into(), note, pat_num, tp_status: TreatPlanStatus::Inactive, tp_type, ..Default::default() }
    }
}

/// ProcedureLogic.CompareProcedures: by status (TPi, Cn, TP, R, EO, C, EC, D), then priority (none last), tooth range,
/// tooth, code and number.
pub fn compare_procedures(x: &Procedure, y: &Procedure, priority_order: &HashMap<i64, i32>, codes: &HashMap<i64, String>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let rank = |s: ProcStat| [ProcStat::TPi, ProcStat::Cn, ProcStat::TP, ProcStat::R, ProcStat::EO, ProcStat::C, ProcStat::EC, ProcStat::D].iter().position(|x| *x == s).map_or(-1, |i| i as i64);
    if x.proc_status != y.proc_status {
        return rank(x.proc_status).cmp(&rank(y.proc_status));
    }
    if x.priority != y.priority {
        if x.priority == 0 {
            return Ordering::Greater;
        }
        if y.priority == 0 {
            return Ordering::Less;
        }
        return priority_order.get(&x.priority).unwrap_or(&-1).cmp(priority_order.get(&y.priority).unwrap_or(&-1));
    }
    if x.tooth_range != y.tooth_range {
        return crate::format::compare_codes(&x.tooth_range, &y.tooth_range);
    }
    if x.tooth_num != y.tooth_num {
        return crate::appt_edit::tooth_int(&x.tooth_num).cmp(&crate::appt_edit::tooth_int(&y.tooth_num));
    }
    if x.code_num != y.code_num {
        let empty = String::new();
        return crate::format::compare_codes(codes.get(&x.code_num).unwrap_or(&empty), codes.get(&y.code_num).unwrap_or(&empty));
    }
    x.proc_num.cmp(&y.proc_num)
}

/// Whether a plan's note is read only: a signed saved plan, or the Unassigned plan.
pub fn note_read_only(plan: &TreatPlan) -> bool {
    (plan.tp_status == TreatPlanStatus::Saved && !plan.signature.is_empty()) || (plan.tp_status == TreatPlanStatus::Inactive && plan.heading == "Unassigned")
}

/// The plan list's rows (FillPlans): date for saved plans, status, heading with the responsible party, signed.
pub fn plans_grid(plans: &[TreatPlan], party_names: &HashMap<i64, String>) -> crate::grid::Grid {
    let mut g = crate::grid::Grid::new("", &[("Date", 70.0), ("Status", 50.0), ("Heading", 165.0), ("Signed", 50.0), ("eClipboard", 75.0)]);
    for p in plans {
        let mut heading = p.heading.clone();
        if p.respons_party != 0 {
            heading += &format!("\r\nResponsible Party: {}", party_names.get(&p.respons_party).cloned().unwrap_or_default());
        }
        let status = match p.tp_status {
            TreatPlanStatus::Saved => "Saved",
            TreatPlanStatus::Active => "Active",
            _ => "Inactive",
        };
        let date = if p.tp_status == TreatPlanStatus::Saved { crate::format::short_date(p.date_tp) } else { String::new() };
        let row = g.add(crate::grid::cells([date, status.to_string(), heading, if p.signature.is_empty() { String::new() } else { "X".into() }, String::new()]));
        row.key = p.treat_plan_num;
    }
    g
}

/// The procedure grid (FillMainDisplay): the module's display fields, less the columns the check boxes and the plan's
/// type hide. A discount plan drops the insurance columns; any other plan drops DPlan.
pub fn rows_grid(m: &TpModule, rows: &[TpRow], discount_plan: bool, show_fees: bool, show_ins: bool, show_discount: bool) -> crate::grid::Grid {
    let money = |v: f64| format!("{v:.2}");
    let mut fields: Vec<&DisplayField> = m.fields.iter().collect();
    if discount_plan {
        fields.retain(|f| !matches!(f.internal_name.as_str(), "Pri Ins" | "Sec Ins" | "Allowed"));
    } else {
        fields.retain(|f| f.internal_name != "DPlan");
    }
    let has_tax = fields.iter().any(|f| f.internal_name == "Tax Est");
    let shown = |name: &str| match name {
        "Fee" => show_fees,
        "Pri Ins" | "Sec Ins" | "DPlan" | "Allowed" => show_ins,
        "Discount" => show_discount,
        "Pat" => show_ins || show_discount || has_tax,
        "Tax Est" => has_tax,
        _ => true,
    };
    fields.retain(|f| shown(&f.internal_name));
    let cols: Vec<(&str, f32)> =
        fields.iter().map(|f| (if f.description.is_empty() { f.internal_name.as_str() } else { f.description.as_str() }, f.column_width as f32)).collect();
    let mut g = crate::grid::Grid::new("", &cols);
    for r in rows {
        let cells: Vec<String> = fields
            .iter()
            .map(|f| match f.internal_name.as_str() {
                "Done" => r.done.clone(),
                "Priority" => r.priority.clone(),
                "Tth" => r.tth.clone(),
                "Surf" => r.surf.clone(),
                "Code" => r.code.clone(),
                "Sub" => if m.has_subst_code(&r.code, &r.tth) { "X".into() } else { String::new() },
                "Description" => {
                    let mut d = r.description.replace("\r\n", "\n");
                    if !has_tax && r.tax_est.abs() >= 0.0000001 && r.description != "Subtotal" && r.description != "Total" {
                        d += &format!("\nTax Est: {:.2}", r.tax_est);
                    }
                    d
                }
                "Fee" => money(r.fee),
                "Pri Ins" | "DPlan" => money(r.pri_ins),
                "Sec Ins" => money(r.sec_ins),
                "Discount" => money(r.discount),
                "Pat" => money(r.pat),
                "Prognosis" => r.prognosis.clone(),
                "Dx" => r.dx.clone(),
                "Abbr" => r.proc_abbr.clone(),
                "Allowed" => if r.fee_allowed > -1.0 { money(r.fee_allowed) } else { "X".into() },
                "Tax Est" => money(r.tax_est),
                "Prov" => if r.prov_num > 0 { m.prov_abbrs.get(&r.prov_num).cloned().unwrap_or_default() } else { String::new() },
                "DateTP" => if r.date_tp.year() >= 1880 { crate::format::short_date(r.date_tp) } else { String::new() },
                "Clinic" => m.clinic_abbrs.get(&r.clinic_num).cloned().unwrap_or_default(),
                "Appt" => r.appt.clone(),
                "Cat% UCR" => money(r.cat_perc_ucr),
                _ => String::new(),
            })
            .collect();
        let row = g.add(crate::grid::cells(cells));
        row.bold = r.bold;
        row.text_color = Some(r.color);
        row.line_below = r.row_type == TpRowType::SubTotal;
        row.key = r.proc_num;
    }
    g
}

/// The heading suggested for a saved copy (IsSavedTPHeadingUnique): the plan's heading, with " (n)" added or raised
/// while a saved plan already has it.
pub fn unique_saved_heading(plans: &[TreatPlan], heading: &str) -> String {
    let taken = |h: &str| plans.iter().any(|p| p.tp_status == TreatPlanStatus::Saved && p.heading == h);
    let mut h = heading.to_string();
    let mut n = 0;
    while taken(&h) {
        // A number in brackets anywhere is the one to raise; all of them are taken out before the new one goes on.
        if let Some(num) = bracket_number(&h) {
            n = num;
        }
        h = strip_bracket_numbers(&h).trim_end().to_string();
        h += &format!(" ({})", n + 1);
    }
    h
}

fn bracket_number(h: &str) -> Option<i64> {
    let bytes: Vec<char> = h.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == '(' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < bytes.len() && bytes[j] == ')' {
                return bytes[i + 1..j].iter().collect::<String>().parse().ok();
            }
        }
        i += 1;
    }
    None
}

fn strip_bracket_numbers(h: &str) -> String {
    let chars: Vec<char> = h.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '(' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == ')' {
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

impl Session {
    /// Save TP (TreatPlans.CreateArchivedTreatPlan): a dated copy of a current plan's chosen procedure rows, with the
    /// amounts as shown. Subtotal and total rows are skipped. Returns the new plan's number.
    pub fn save_tp(&mut self, m: &TpModule, plan: &TreatPlan, rows: &[&TpRow], heading: &str) -> Result<i64> {
        if !matches!(plan.tp_status, TreatPlanStatus::Active | TreatPlanStatus::Inactive) {
            return fail("An Active or Inactive TP must be selected before saving a TP.  You can highlight some procedures in the TP to save a TP with only those procedures in it.");
        }
        if heading.trim().is_empty() {
            return fail("Heading Name cannot be empty.");
        }
        let attaches = self.db.select::<TreatPlanAttach>("WHERE TreatPlanNum = ?", (plan.treat_plan_num,))?;
        let mut saved = TreatPlan {
            heading: heading.to_string(),
            date_tp: self.today(),
            pat_num: m.ins.patient.pat_num,
            note: plan.note.clone(),
            respons_party: m.ins.patient.respons_party,
            user_num_presenter: self.user.user_num,
            tp_type: plan.tp_type,
            tp_status: TreatPlanStatus::Saved,
            sec_user_num_entry: self.user.user_num,
            ..Default::default()
        };
        self.db.insert(&mut saved)?;
        let mut item = 0;
        for r in rows.iter().filter(|r| r.row_type == TpRowType::Proc && r.proc_num != 0) {
            let Some(p) = self.db.select_one::<Procedure>(r.proc_num)? else { continue };
            let mut line = ProcTP {
                treat_plan_num: saved.treat_plan_num,
                pat_num: m.ins.patient.pat_num,
                proc_num_orig: p.proc_num,
                item_order: item,
                priority: attaches.iter().find(|a| a.proc_num == p.proc_num).map_or(0, |a| a.priority),
                tooth_num_tp: p.tooth_num.clone(),
                surf: p.surf.clone(),
                proc_code: m.ins.code(p.code_num).proc_code,
                descript: r.description.clone(),
                fee_amt: r.fee,
                pri_ins_amt: r.pri_ins,
                sec_ins_amt: r.sec_ins,
                discount: r.discount,
                pat_amt: r.pat,
                prognosis: r.prognosis.clone(),
                dx: r.dx.clone(),
                proc_abbr: r.proc_abbr.clone(),
                fee_allowed: r.fee_allowed,
                tax_amt: r.tax_est,
                prov_num: r.prov_num,
                date_tp: r.date_tp,
                clinic_num: r.clinic_num,
                cat_perc_ucr: r.cat_perc_ucr,
                sec_user_num_entry: self.user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut line)?;
            item += 1;
        }
        Ok(saved.treat_plan_num)
    }
}

#[cfg(test)]
mod heading_tests {
    use super::*;

    fn saved(h: &str) -> TreatPlan {
        TreatPlan { heading: h.into(), tp_status: TreatPlanStatus::Saved, ..Default::default() }
    }

    #[test]
    fn saved_headings_get_numbers() {
        assert_eq!(unique_saved_heading(&[], "Active Treatment Plan"), "Active Treatment Plan");
        let plans = [saved("Active Treatment Plan"), saved("Active Treatment Plan (1)")];
        assert_eq!(unique_saved_heading(&plans, "Active Treatment Plan"), "Active Treatment Plan (2)");
        assert_eq!(unique_saved_heading(&plans[..1], "Active Treatment Plan"), "Active Treatment Plan (1)");
    }
}

/// What the plan edit window works on (FormTreatPlanCurEdit): the plan, every treatment-planned procedure of the
/// patient, and which of them are on the plan.
pub struct TpEdit {
    pub plan: TreatPlan,
    pub unassigned_num: i64,
    pub attaches_all: Vec<TreatPlanAttach>,
    pub all: Vec<Procedure>,
    /// The procedures on the plan, by number.
    pub on_plan: Vec<i64>,
    pub appointments: Vec<Appointment>,
    pub make_active: bool,
}

impl TpEdit {
    pub fn is_unassigned(&self) -> bool {
        self.plan.tp_status == TreatPlanStatus::Inactive && self.plan.heading == "Unassigned"
    }

    /// The window's title: heading - {status}.
    pub fn title(&self) -> String {
        let status = match self.plan.tp_status {
            TreatPlanStatus::Active => "Active",
            TreatPlanStatus::Inactive => "Inactive",
            _ => "Saved",
        };
        format!("{} - {{{status}}}", self.plan.heading)
    }

    /// The grid of procedures on the plan (`on` true) or available (`on` false).
    pub fn grid(&self, on: bool, codes: &HashMap<i64, ProcedureCode>) -> crate::grid::Grid {
        let mut g = crate::grid::Grid::new(
            if on { if self.is_unassigned() { "Unassigned Procedures" } else { "Treatment Planned Procedures" } } else { "Available Procedures" },
            &[("Status", 40.0), ("Tth", 30.0), ("Surf", 40.0), ("Code", 40.0), ("Description", 195.0), ("TPs", 35.0), ("Apt", 40.0)],
        );
        for p in self.all.iter().filter(|p| self.on_plan.contains(&p.proc_num) == on) {
            let code = codes.get(&p.code_num).cloned().unwrap_or_default();
            let mut d = if code.layman_term.is_empty() { code.descript.clone() } else { code.layman_term.clone() };
            if code.is_canadian_lab && p.proc_num_lab != 0 {
                d = format!("^ ^ {d}");
            }
            let tps = self.attaches_all.iter().filter(|a| a.proc_num == p.proc_num && a.treat_plan_num != self.unassigned_num).count();
            let mut apt = String::new();
            for n in [p.apt_num, p.planned_apt_num].into_iter().filter(|n| *n > 0) {
                if let Some(a) = self.appointments.iter().find(|a| a.apt_num == n) {
                    apt.push(match a.apt_status {
                        ApptStatus::UnschedList => 'U',
                        ApptStatus::Scheduled => 'S',
                        ApptStatus::Complete => 'C',
                        ApptStatus::Broken => 'B',
                        ApptStatus::Planned => 'P',
                        _ => '!',
                    });
                }
            }
            let status = if p.proc_status == ProcStat::TP { "TP" } else { "TPi" };
            let row = g.add(crate::grid::cells([status.to_string(), p.tooth_num.clone(), p.surf.clone(), code.proc_code.clone(), d, tps.to_string(), apt]));
            row.key = p.proc_num;
        }
        g
    }

    /// The left arrow: chosen available procedures go on the plan.
    pub fn add(&mut self, procs: &[i64]) {
        for p in procs {
            if !self.on_plan.contains(p) {
                self.on_plan.push(*p);
            }
        }
    }

    /// The right arrow: chosen procedures come off the plan, except those on an appointment when the plan is active.
    /// Returns the message 24.3 shows once when some can't.
    pub fn remove(&mut self, procs: &[i64]) -> Option<String> {
        let mut msg = None;
        for n in procs {
            let Some(p) = self.all.iter().find(|p| p.proc_num == *n) else { continue };
            if self.plan.tp_status == TreatPlanStatus::Active && (p.apt_num > 0 || p.planned_apt_num > 0) {
                if msg.is_none() {
                    msg = Some(if p.planned_apt_num > 0 {
                        "Not allowed to move procedures to Available Procedures that are attached to a Planned Appointment."
                    } else {
                        "Not allowed to move procedures to Available Procedures that are attached to an Appointment."
                    }
                    .to_string());
                }
                continue;
            }
            self.on_plan.retain(|x| x != n);
        }
        msg
    }

    /// Make Active Treatment Plan: the plan becomes the active one when saved; a default heading changes to "Active
    /// Treatment Plan", and every procedure on an appointment comes onto it.
    pub fn make_active(&mut self) {
        self.make_active = true;
        if self.plan.tp_status == TreatPlanStatus::Inactive && (self.plan.heading == "Unassigned" || self.plan.heading == "Inactive Treatment Plan") {
            if self.plan.heading == "Unassigned" {
                self.unassigned_num = 0;
            }
            self.plan.heading = "Active Treatment Plan".into();
        }
        self.plan.tp_status = TreatPlanStatus::Active;
        let on_apt: Vec<i64> = self.all.iter().filter(|p| p.apt_num > 0 || p.planned_apt_num > 0).map(|p| p.proc_num).collect();
        self.on_plan.retain(|n| !on_apt.contains(n));
        self.on_plan.extend(on_apt);
    }
}

impl Session {
    /// Opens the plan edit window's data for a current plan, or for a new one (number 0).
    pub fn tp_edit(&mut self, plan: TreatPlan) -> Result<TpEdit> {
        if !matches!(plan.tp_status, TreatPlanStatus::Active | TreatPlanStatus::Inactive) {
            return fail("No treatment plan loaded.");
        }
        let pat = plan.pat_num;
        let unassigned_num = self
            .db
            .select::<TreatPlan>("WHERE PatNum = ? AND TPStatus = ? AND Heading = 'Unassigned'", (pat, TreatPlanStatus::Inactive.0))?
            .first()
            .map_or(0, |p| p.treat_plan_num);
        let attaches_all = self.db.query::<TreatPlanAttach>("SELECT treatplanattach.* FROM treatplanattach JOIN treatplan ON treatplan.TreatPlanNum = treatplanattach.TreatPlanNum WHERE treatplan.PatNum = ?", (pat,))?;
        let mut all = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus IN (?, ?)", (pat, ProcStat::TP.0, ProcStat::TPi.0))?;
        let order: HashMap<i64, i32> = self.db.select::<Def>("WHERE Category = ?", (DefCat::TxPriorities.0,))?.into_iter().map(|d| (d.def_num, d.item_order)).collect();
        let codes: HashMap<i64, String> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c.proc_code)).collect();
        all.sort_by(|x, y| compare_procedures(x, y, &order, &codes));
        let on_plan: Vec<i64> = all
            .iter()
            .filter(|p| attaches_all.iter().any(|a| a.treat_plan_num == plan.treat_plan_num && a.proc_num == p.proc_num) || (plan.tp_status == TreatPlanStatus::Active && (p.apt_num > 0 || p.planned_apt_num > 0)))
            .map(|p| p.proc_num)
            .collect();
        let apt_nums: Vec<String> = all.iter().flat_map(|p| [p.apt_num, p.planned_apt_num]).filter(|n| *n > 0).map(|n| n.to_string()).collect();
        let appointments = if apt_nums.is_empty() { vec![] } else { self.db.select::<Appointment>(&format!("WHERE AptNum IN ({})", apt_nums.join(",")), ())? };
        Ok(TpEdit { plan, unassigned_num, attaches_all, all, on_plan, appointments, make_active: false })
    }

    /// Save in the plan edit window: the plan, then its procedures (TreatPlans.SyncTreatPlanStatusWithProcs).
    pub fn save_tp_edit(&mut self, e: &mut TpEdit, heading: &str, note: &str, tp_type: TreatPlanType) -> Result<i64> {
        if heading.trim().is_empty() {
            return fail("Header name cannot be empty.");
        }
        let old = e.plan.clone();
        e.plan.heading = heading.to_string();
        e.plan.note = note.to_string();
        e.plan.user_num_presenter = 0;
        e.plan.tp_type = tp_type;
        if e.plan.treat_plan_num == 0 {
            e.plan.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut e.plan)?;
        } else {
            let before = self.db.select_one::<TreatPlan>(e.plan.treat_plan_num)?.unwrap_or(old);
            self.db.update(&e.plan, &before)?;
        }
        let plan_num = e.plan.treat_plan_num;
        // The plan's attachments: those kept, plus new ones with no priority.
        let mut wanted: Vec<TreatPlanAttach> = e.attaches_all.iter().filter(|a| a.treat_plan_num == plan_num && e.on_plan.contains(&a.proc_num)).cloned().collect();
        for n in &e.on_plan {
            if !wanted.iter().any(|a| a.proc_num == *n) {
                wanted.push(TreatPlanAttach { treat_plan_num: plan_num, proc_num: *n, priority: 0, ..Default::default() });
            }
        }
        let active_order: Vec<i64> = wanted.iter().map(|a| a.proc_num).collect();
        self.sync_attaches(plan_num, wanted)?;
        if e.make_active {
            // SetOtherActiveTPsToInactive.
            for mut other in self.db.select::<TreatPlan>("WHERE PatNum = ? AND TPStatus = ? AND TreatPlanNum != ?", (e.plan.pat_num, TreatPlanStatus::Active.0, plan_num))? {
                let before = other.clone();
                if other.heading == "Active Treatment Plan" {
                    other.heading = "Inactive Treatment Plan".into();
                }
                other.tp_status = TreatPlanStatus::Inactive;
                self.db.update(&other, &before)?;
            }
        }
        if e.plan.tp_status == TreatPlanStatus::Active {
            // Procedures.SetTPActive: only the plan's procedures stay TP, so the upkeep doesn't put others back on it.
            let pat = e.plan.pat_num;
            if e.on_plan.is_empty() {
                self.db.execute("UPDATE procedurelog SET ProcStatus = ? WHERE PatNum = ? AND ProcStatus = ?", (ProcStat::TPi.0, pat, ProcStat::TP.0))?;
            } else {
                let list = e.on_plan.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                self.db.execute(&format!("UPDATE procedurelog SET ProcStatus = ? WHERE PatNum = ? AND ProcStatus = ? AND ProcNum NOT IN ({list})"), (ProcStat::TPi.0, pat, ProcStat::TP.0))?;
                self.db.execute(&format!("UPDATE procedurelog SET ProcStatus = ? WHERE PatNum = ? AND ProcStatus = ? AND ProcNum IN ({list})"), (ProcStat::TP.0, pat, ProcStat::TPi.0))?;
            }
            // The multiple-visit groups follow: TP for the plan's procedures, TPi for every other attachment's.
            for n in &active_order {
                self.update_group_for_proc(*n, ProcStat::TP)?;
            }
            let inactive: Vec<i64> = e.attaches_all.iter().filter(|a| !active_order.contains(&a.proc_num)).map(|a| a.proc_num).collect();
            for n in inactive {
                self.update_group_for_proc(n, ProcStat::TPi)?;
            }
        }
        Ok(plan_num)
    }

    /// Delete in the plan edit window (TreatPlans.Delete). Not the active plan, and not one with saved lines.
    pub fn delete_tp(&mut self, plan: &TreatPlan) -> Result<()> {
        if plan.tp_status == TreatPlanStatus::Active {
            return fail("Cannot delete active treatment plan.");
        }
        if plan.treat_plan_num == 0 {
            return Ok(());
        }
        if !self.db.select::<ProcTP>("WHERE TreatPlanNum = ?", (plan.treat_plan_num,))?.is_empty() {
            return fail("Cannot delete treatment plan because it has ProcTP's attached");
        }
        self.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (plan.treat_plan_num,))?;
        Ok(())
    }
}
