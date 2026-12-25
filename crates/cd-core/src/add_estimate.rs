//! Edit Procedure's Add Estimate (FormProcEdit.butAddEstimate_Click): the family's plan chosen (FormInsPlanSelectFam,
//! picked for you when the patient has one plan), the procedure's estimate for that plan (the one there is, or a new
//! one made by ClaimProcs.CreateEst and ComputeBaseEst), then the estimate window (FormClaimProc): the overrides,
//! recomputed as they're typed (ComputeAmounts), saved on Save, a new estimate deleted again on Cancel.
use crate::estimates::InsData;
use crate::{fail, Result, Session};
use cd_model::*;

/// One plan in the picker: the subscription, the plan, and its carrier and subscriber for the grid.
#[derive(Clone, Debug)]
pub struct PlanChoice {
    pub sub: InsSub,
    pub plan: InsPlan,
    pub carrier: String,
    pub subscriber: String,
}

/// FormClaimProc for an estimate.
#[derive(Clone, Debug)]
pub struct EstEdit {
    pub cp: ClaimProc,
    pub old: ClaimProc,
    pub is_new: bool,
    pub proc: Procedure,
    pub plan: InsPlan,
    pub pat_plan_num: i64,
    pub allowed: String,
    pub copay: String,
    pub ded: String,
    pub percent: String,
    pub paid_other: String,
    pub ins_est_total: String,
    pub write_off_est: String,
    pub no_bill: bool,
    pub remarks: String,
    paid_other_tot: f64,
    write_off_other: f64,
}

fn over(v: f64) -> String {
    if v == -1.0 {
        String::new()
    } else {
        format!("{v:.2}")
    }
}

/// The boxes' ValidDouble check (empty is fine).
fn valid(t: &str) -> bool {
    t.trim().is_empty() || t.trim().parse::<f64>().is_ok()
}

impl Session {
    /// FormInsPlanSelectFam: the family's subscriptions with their plans, and the one chosen without asking when the
    /// patient has exactly one plan.
    pub fn add_estimate_plans(&mut self, pat_num: i64) -> Result<(Vec<PlanChoice>, Option<usize>)> {
        let data = self.ins_data(pat_num)?;
        let mut out = vec![];
        for sub in &data.subs {
            let Some(plan) = data.plans.iter().find(|p| p.plan_num == sub.plan_num).cloned() else { continue };
            let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
            let subscriber = self.db.select_one::<Patient>(sub.subscriber)?.map(|p| format!("{}, {}", p.l_name, p.f_name)).unwrap_or_default();
            out.push(PlanChoice { sub: sub.clone(), plan, carrier, subscriber });
        }
        let auto = if data.pat_plans.len() == 1 { out.iter().position(|c| c.sub.ins_sub_num == data.pat_plans[0].ins_sub_num) } else { None };
        Ok((out, auto))
    }

    /// butAddEstimate_Click up to FormClaimProc: the lab and permission checks, then the estimate for the plan.
    pub fn add_estimate_start(&mut self, proc_num: i64, choice: &PlanChoice) -> Result<EstEdit> {
        let proc = self.db.select_one::<Procedure>(proc_num)?.ok_or_else(|| crate::Error("The procedure has been deleted.".into()))?;
        if proc.proc_num_lab != 0 {
            return fail("Estimates cannot be added directly to labs.  Lab estimates will be created automatically when the parent procedure estimates are calculated.");
        }
        self.require_dated(EnumPermType::InsWriteOffEdit, proc.date_entry_c, 0, -1.0)?;
        let data = self.ins_data(proc.pat_num)?;
        let plan = choice.plan.clone();
        let existing = self
            .db
            .select::<ClaimProc>("WHERE ProcNum = ? ORDER BY ClaimProcNum", (proc.proc_num,))?
            .into_iter()
            .find(|c| c.plan_num == plan.plan_num && c.status != ClaimProcStatus::Preauth && !c.is_overpay);
        let pat_plan_num = data.pat_plans.iter().find(|p| p.ins_sub_num == choice.sub.ins_sub_num).map_or(0, |p| p.pat_plan_num);
        let (cp, is_new) = match existing {
            Some(c) => (c, false),
            None => {
                let mut c = self.create_est(&proc, &plan, &choice.sub, &data)?;
                if plan.plan_type == "c" {
                    // Capitation: the fee is the estimate, the copay from the plan's copay fee schedule.
                    let fee = proc.proc_fee;
                    let old = c.clone();
                    c.base_est = fee;
                    c.ins_est_total = fee;
                    c.copay_amt = { let subst_none = !data.has_subst_code_for_plan(&plan, proc.code_num); self.copay_pub(&data, proc.code_num, plan.fee_sched, plan.copay_fee_sched, subst_none, &proc.tooth_num, proc.clinic_num, proc.prov_num, plan.plan_num)? }.min(fee);
                    if c.copay_amt == -1.0 {
                        c.copay_amt = 0.0;
                    }
                    c.write_off_est = (c.base_est - c.copay_amt).max(0.0);
                    c.write_off = c.write_off_est;
                    self.cp_update(&mut c, &old, true)?;
                }
                if pat_plan_num > 0 {
                    let tot = self.paid_other_ins_total(&c, &data)?;
                    let wo = self.write_off_other_ins(&c, &data)?;
                    let hist = self.hist_list(&data, proc.pat_num, self.today(), 0)?;
                    self.compute_base_est_hist(&mut c, &proc, &plan, pat_plan_num, &data, &hist, tot, tot, wo)?;
                }
                (c, true)
            }
        };
        let paid_other_tot = self.paid_other_ins_total(&cp, &data)?;
        let write_off_other = self.write_off_other_ins(&cp, &data)?;
        let old = cp.clone();
        Ok(EstEdit {
            allowed: over(cp.allowed_override),
            copay: over(cp.copay_override),
            ded: over(cp.ded_est_override),
            percent: if cp.percent_override == -1 { String::new() } else { cp.percent_override.to_string() },
            paid_other: over(cp.paid_other_ins_override),
            ins_est_total: over(cp.ins_est_total_override),
            write_off_est: over(cp.write_off_est_override),
            no_bill: cp.no_bill_ins,
            remarks: cp.remarks.clone(),
            cp,
            old,
            is_new,
            proc,
            plan,
            pat_plan_num,
            paid_other_tot,
            write_off_other,
        })
    }

    /// ClaimProcs.CreateEst, inserted.
    fn create_est(&mut self, proc: &Procedure, plan: &InsPlan, sub: &InsSub, data: &InsData) -> Result<ClaimProc> {
        let status = if plan.plan_type == "c" {
            if proc.proc_status == ProcStat::C { ClaimProcStatus::CapComplete } else { ClaimProcStatus::CapEstimate }
        } else {
            ClaimProcStatus::Estimate
        };
        let code = data.codes.get(&proc.code_num).cloned().unwrap_or_default();
        let mut c = ClaimProc {
            proc_num: proc.proc_num,
            pat_num: proc.pat_num,
            prov_num: proc.prov_num,
            status,
            plan_num: plan.plan_num,
            ins_sub_num: sub.ins_sub_num,
            allowed_override: -1.0,
            percentage: -1,
            percent_override: -1,
            copay_amt: -1.0,
            no_bill_ins: data.no_bill_ins(&code, Some(plan)),
            paid_other_ins: -1.0,
            base_est: 0.0,
            ded_est: -1.0,
            ded_est_override: -1.0,
            ins_est_total: 0.0,
            ins_est_total_override: -1.0,
            copay_override: -1.0,
            paid_other_ins_override: -1.0,
            write_off_est: -1.0,
            write_off_est_override: -1.0,
            clinic_num: proc.clinic_num,
            estimate_note: String::new(),
            date_cp: proc.proc_date,
            proc_date: proc.proc_date,
            ..Default::default()
        };
        self.cp_insert(&mut c)?;
        Ok(c)
    }

    /// ComputeAmounts: the overrides from the boxes, then ComputeBaseEst (not for labs).
    pub fn add_estimate_compute(&mut self, e: &mut EstEdit) -> Result<()> {
        if ![&e.allowed, &e.copay, &e.ded, &e.paid_other, &e.ins_est_total, &e.write_off_est].iter().all(|t| valid(t)) || !(e.percent.trim().is_empty() || e.percent.trim().parse::<i32>().is_ok()) {
            return Ok(());
        }
        e.cp.no_bill_ins = e.no_bill;
        if e.no_bill && !matches!(e.cp.status, ClaimProcStatus::CapEstimate | ClaimProcStatus::CapComplete) {
            return Ok(());
        }
        let num = |t: &str| if t.trim().is_empty() { -1.0 } else { t.trim().parse::<f64>().unwrap_or(0.0) };
        e.cp.allowed_override = num(&e.allowed);
        e.cp.copay_override = num(&e.copay);
        e.cp.ded_est_override = num(&e.ded);
        e.cp.percent_override = if e.percent.trim().is_empty() { -1 } else { e.percent.trim().parse().unwrap_or(0) };
        e.cp.paid_other_ins_override = num(&e.paid_other);
        e.cp.ins_est_total_override = num(&e.ins_est_total);
        e.cp.write_off_est_override = num(&e.write_off_est);
        if e.proc.proc_num_lab == 0 {
            let data = self.ins_data(e.proc.pat_num)?;
            let (tot, wo) = (e.paid_other_tot, e.write_off_other);
            let plan = e.plan.clone();
            let proc = e.proc.clone();
            let hist = self.hist_list(&data, proc.pat_num, self.today(), 0)?;
            self.compute_base_est_hist(&mut e.cp, &proc, &plan, e.pat_plan_num, &data, &hist, tot, tot, wo)?;
        }
        Ok(())
    }

    /// butSave_Click for an estimate: the boxes' checks, then the row (with the remarks).
    pub fn add_estimate_save(&mut self, e: &mut EstEdit) -> Result<()> {
        if ![&e.allowed, &e.copay, &e.ded, &e.paid_other, &e.ins_est_total, &e.write_off_est].iter().all(|t| valid(t)) || !(e.percent.trim().is_empty() || e.percent.trim().parse::<i32>().is_ok()) {
            return fail("Please fix data entry errors first.");
        }
        self.add_estimate_compute(e)?;
        if e.cp.write_off < 0.0 && e.cp.status != ClaimProcStatus::Supplemental {
            return fail("Only supplemental payments may have a negative write-off amount.");
        }
        if !self.db.rows("SELECT ProcNum FROM orthoproclink WHERE ProcNum = ?", (e.cp.proc_num,))?.is_empty()
            && (e.old.allowed_override != e.cp.allowed_override
                || e.old.copay_override != e.cp.copay_override
                || e.old.ded_est_override != e.cp.ded_est_override
                || e.old.percent_override != e.cp.percent_override
                || e.old.paid_other_ins_override != e.cp.paid_other_ins_override
                || e.old.ins_est_total_override != e.cp.ins_est_total_override
                || e.old.write_off_est_override != e.cp.write_off_est_override)
        {
            return fail("Cannot edit estimate information for procedures attached to ortho cases.");
        }
        e.cp.remarks = e.remarks.clone();
        let old = e.old.clone();
        self.cp_update(&mut e.cp, &old, true)?;
        e.old = e.cp.clone();
        e.is_new = false;
        Ok(())
    }

    /// Cancel on FormClaimProc: a new estimate is deleted again.
    pub fn add_estimate_cancel(&mut self, e: &EstEdit) -> Result<()> {
        if e.is_new {
            self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (e.cp.claim_proc_num,))?;
        }
        Ok(())
    }

    /// FillIns after the estimate window closes: the procedure's estimates read again.
    pub fn proc_edit_fill_ins(&mut self, v: &mut crate::proc_edit::ProcEdit) -> Result<()> {
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
        self.proc_edit_rows(v)
    }
}
