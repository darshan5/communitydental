//! What Procedures.Update does besides the row itself when a procedure's status changes: the multi-visit group
//! (ProcMultiVisits.UpdateGroupForProc) and the payment plan charges attached to it
//! (PayPlanCharges.UpdateAttachedPayPlanCharges).
use crate::{Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// ProcMultiVisits.IsGroupInProcess: at least one procedure treatment planned and at least one complete.
pub(crate) fn is_group_in_process(list: &[ProcMultiVisit]) -> bool {
    list.iter().any(|x| matches!(x.proc_status, ProcStat::TP | ProcStat::TPi)) && list.iter().any(|x| x.proc_status == ProcStat::C)
}

impl Session {
    /// ProcMultiVisits.GetGroupsForProcsFromDb: every row of the groups the procedures belong to.
    pub(crate) fn pmv_groups(&mut self, proc_nums: &[i64]) -> Result<Vec<ProcMultiVisit>> {
        if proc_nums.is_empty() {
            return Ok(vec![]);
        }
        let list = proc_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        Ok(self.db.query::<ProcMultiVisit>(
            &format!("SELECT * FROM procmultivisit WHERE GroupProcMultiVisitNum IN (SELECT GroupProcMultiVisitNum FROM procmultivisit p2 WHERE p2.ProcNum IN ({list}))"),
            (),
        )?)
    }

    /// ProcMultiVisits.IsProcInProcess: the procedure's row says its group is in process and it is complete.
    pub(crate) fn pmv_proc_in_process(&mut self, proc_num: i64) -> Result<bool> {
        Ok(self.db.select::<ProcMultiVisit>("WHERE ProcNum = ? ORDER BY ProcMultiVisitNum LIMIT 1", (proc_num,))?.first().is_some_and(|p| p.is_in_process && p.proc_status == ProcStat::C))
    }

    /// ProcMultiVisits.UpdateGroupForProc: the procedure's row follows its status (or goes, when deleted), the group's
    /// In Process flag follows, and claims for the group that are not sent yet get In Process or Waiting to Send with
    /// the group's dates. Returns the claims it changed.
    pub(crate) fn update_group_for_proc(&mut self, proc_num: i64, stat: ProcStat) -> Result<Vec<i64>> {
        let mut list = self.pmv_groups(&[proc_num])?;
        let Some(pmv) = list.iter().find(|x| x.proc_num == proc_num).cloned() else { return Ok(vec![]) };
        let in_process_old = is_group_in_process(&list);
        if stat == ProcStat::D {
            list.retain(|x| x.proc_multi_visit_num != pmv.proc_multi_visit_num);
            if pmv.proc_multi_visit_num == pmv.group_proc_multi_visit_num && !list.is_empty() {
                let replacement = list[0].proc_multi_visit_num;
                self.db.execute("UPDATE procmultivisit SET GroupProcMultiVisitNum = ? WHERE GroupProcMultiVisitNum = ?", (replacement, pmv.proc_multi_visit_num))?;
                for x in list.iter_mut() {
                    x.group_proc_multi_visit_num = replacement;
                }
            }
            self.db.execute("DELETE FROM procmultivisit WHERE ProcMultiVisitNum = ?", (pmv.proc_multi_visit_num,))?;
        } else {
            let mut n = pmv.clone();
            n.proc_status = stat;
            self.db.update(&n, &pmv)?;
            if let Some(x) = list.iter_mut().find(|x| x.proc_multi_visit_num == pmv.proc_multi_visit_num) {
                x.proc_status = stat;
            }
        }
        let in_process = is_group_in_process(&list);
        if in_process != in_process_old {
            // The group number as the removed row had it (24.3 uses that row's number, also after a replacement).
            self.db.execute("UPDATE procmultivisit SET IsInProcess = ? WHERE GroupProcMultiVisitNum = ?", (in_process, pmv.group_proc_multi_visit_num))?;
        }
        crate::setup_misc::signal(self, InvalidType::ProcMultiVisits)?;
        // Claims for the group's procedures (not preauthorizations) that are unsent, waiting, in process or on hold.
        let proc_nums: Vec<i64> = list.iter().map(|x| x.proc_num).collect();
        let mut claim_nums: Vec<i64> = vec![];
        if !proc_nums.is_empty() {
            let ps = proc_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            for c in self.db.select::<ClaimProc>(&format!("WHERE ProcNum IN ({ps})"), ())? {
                if !claim_nums.contains(&c.claim_num) {
                    claim_nums.push(c.claim_num);
                }
            }
        }
        let mut modified = vec![];
        if claim_nums.is_empty() {
            return Ok(modified);
        }
        let cs = claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let claims: Vec<Claim> = self.db.select::<Claim>(&format!("WHERE ClaimNum IN ({cs})"), ())?.into_iter().filter(|c| c.claim_type != "PreAuth").collect();
        for claim in claims {
            if !matches!(claim.claim_status.as_str(), "U" | "W" | "I" | "H") {
                continue;
            }
            let old_claim = claim.clone();
            let mut claim = claim;
            let mut cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (claim.claim_num,))?;
            if cps.is_empty() {
                continue;
            }
            let mut any_in_process = false;
            for c in &cps {
                if self.pmv_proc_in_process(c.proc_num)? {
                    any_in_process = true;
                    break;
                }
            }
            if any_in_process {
                claim.claim_status = "I".into();
            } else {
                claim.claim_status = "W".into();
                if claim.claim_type != "P" {
                    let ps = cps.iter().map(|c| c.proc_num.to_string()).collect::<Vec<_>>().join(",");
                    let others = self.db.select::<ClaimProc>(&format!("WHERE ProcNum IN ({ps})"), ())?;
                    let ocs: Vec<i64> = others.iter().map(|c| c.claim_num).filter(|n| *n != 0).collect();
                    if !ocs.is_empty() {
                        let list = ocs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                        if self.db.select::<Claim>(&format!("WHERE ClaimNum IN ({list})"), ())?.iter().any(|c| c.claim_type == "P") {
                            claim.claim_status = "H".into();
                        }
                    }
                }
                let groups = self.pmv_groups(&cps.iter().map(|c| c.proc_num).collect::<Vec<_>>())?;
                let pat_procs = self.db.select::<Procedure>("WHERE PatNum = ?", (old_claim.pat_num,))?;
                for c in cps.iter_mut() {
                    let before = c.clone();
                    match groups.iter().find(|x| x.proc_num == c.proc_num) {
                        None => {
                            if let Some(p) = pat_procs.iter().find(|p| p.proc_num == c.proc_num) {
                                c.proc_date = p.proc_date;
                            }
                        }
                        Some(g) => {
                            let mut date: Option<NaiveDate> = None;
                            for m in groups.iter().filter(|x| x.group_proc_multi_visit_num == g.group_proc_multi_visit_num) {
                                if let Some(p) = pat_procs.iter().find(|p| p.proc_num == m.proc_num) {
                                    if date.is_none_or(|d| p.proc_date > d) {
                                        date = Some(p.proc_date);
                                    }
                                }
                            }
                            if let Some(d) = date {
                                c.proc_date = d;
                            }
                        }
                    }
                    self.db.update(&*c, &before)?;
                }
                claim.date_service = if !groups.is_empty() { cps.iter().map(|c| c.proc_date).max().unwrap_or(claim.date_service) } else { cps[cps.len() - 1].proc_date };
            }
            self.db.update(&claim, &old_claim)?;
            modified.push(claim.claim_num);
        }
        Ok(modified)
    }

    /// PayPlanCharges.UpdateAttachedPayPlanCharges: a patient payment plan's charges for the procedure are dated with
    /// it when complete (far in the future otherwise), and the plans' completed amounts are worked out again.
    pub(crate) fn update_attached_pay_plan_charges(&mut self, p: &Procedure) -> Result<()> {
        let charges = self.db.select::<PayPlanCharge>("WHERE ProcNum = ?", (p.proc_num,))?;
        let plans: Vec<PayPlan> = if charges.is_empty() {
            vec![]
        } else {
            let list = charges.iter().map(|c| c.pay_plan_num.to_string()).collect::<Vec<_>>().join(",");
            self.db.select::<PayPlan>(&format!("WHERE PayPlanNum IN ({list})"), ())?
        };
        for c in &charges {
            if plans.iter().find(|x| x.pay_plan_num == c.pay_plan_num).is_some_and(|x| x.is_dynamic) {
                continue;
            }
            let mut n = c.clone();
            n.charge_date = if p.proc_status == ProcStat::C { p.proc_date } else { NaiveDate::from_ymd_opt(9999, 12, 31).unwrap() };
            self.db.update(&n, c)?;
        }
        // PayPlans.UpdateTreatmentCompletedAmt: credits dated today or earlier.
        let today = self.today();
        for plan in &plans {
            let credits: f64 = self
                .db
                .select::<PayPlanCharge>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?
                .iter()
                .filter(|c| c.charge_type == PayPlanChargeType::Credit && c.charge_date <= today)
                .map(|c| c.principal)
                .sum();
            let mut n = plan.clone();
            n.completed_amt = credits;
            self.db.update(&n, plan)?;
        }
        // PayPlans.UpdateTreatmentCompletedAmtsDynamicPaymentPlan for the dynamic plans linked to the procedure.
        let links = self.db.select::<PayPlanLink>("WHERE FKey = ? AND LinkType = ?", (p.proc_num, PayPlanLinkType::Procedure.0))?;
        let mut seen: Vec<i64> = vec![];
        for l in &links {
            if seen.contains(&l.pay_plan_num) {
                continue;
            }
            seen.push(l.pay_plan_num);
            let Some(plan) = self.db.select_one::<PayPlan>(l.pay_plan_num)? else { continue };
            if !plan.is_dynamic {
                continue;
            }
            let plan_links = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
            let prod = self.production_for_links(&plan_links)?;
            let mut n = plan.clone();
            n.completed_amt = self.dyn_completed(&plan, &prod);
            self.db.update(&n, &plan)?;
        }
        Ok(())
    }

    /// Payments.CreateTransferForTpProcs: a treatment planned procedure's prepayments move onto it as it is completed,
    /// by an income transfer (a payment with a negative unearned split and a positive split on the procedure).
    pub(crate) fn create_transfer_for_tp_procs(&mut self, p: &Procedure, splits: &[PaySplit]) -> Result<()> {
        self.create_transfer_for_tp_procs_to(p, splits, p, 0.0)
    }

    /// CreateTransferForTpProcs(procOriginal, splits, procAttaching, transferAmountOverride): the prepayments leave
    /// `orig` and land on `attaching`; a non-zero `amount` replaces each split's amount.
    pub(crate) fn create_transfer_for_tp_procs_to(&mut self, orig: &Procedure, splits: &[PaySplit], attaching: &Procedure, amount: f64) -> Result<()> {
        let p = orig;
        if splits.is_empty() || splits.iter().map(|s| s.split_amt).sum::<f64>() == 0.0 {
            return Ok(());
        }
        let splits: Vec<PaySplit> = splits.iter().filter(|s| s.pay_plan_charge_num == 0).cloned().collect();
        if splits.is_empty() {
            return Ok(());
        }
        let today = self.today();
        let user = self.user.clone();
        let mut pay = Payment {
            pay_date: today,
            date_entry: today,
            clinic_num: p.clinic_num,
            pay_note: "Automatic transfer from treatment planned procedure prepayment.".into(),
            pat_num: attaching.pat_num,
            pay_type: 0,
            process_status: ProcessStat::OfficeProcessed,
            sec_user_num_entry: user.user_num,
            ..Default::default()
        };
        self.db.insert(&mut pay)?;
        for pre in splits {
            let mut neg = PaySplit {
                clinic_num: p.clinic_num,
                date_pay: today,
                proc_num: 0,
                pat_num: p.pat_num,
                pay_num: pay.pay_num,
                split_amt: -(if amount == 0.0 { pre.split_amt } else { amount }),
                unearned_type: pre.unearned_type,
                proc_date: p.proc_date,
                prov_num: pre.prov_num,
                sec_user_num_entry: user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut neg)?;
            let mut moved = pre.clone();
            moved.proc_num = 0;
            self.db.update(&moved, &pre)?;
            let mut pos = PaySplit {
                clinic_num: attaching.clinic_num,
                date_pay: today,
                proc_num: attaching.proc_num,
                pat_num: attaching.pat_num,
                pay_num: pay.pay_num,
                split_amt: if amount == 0.0 { pre.split_amt } else { amount },
                proc_date: attaching.proc_date,
                prov_num: attaching.prov_num,
                unearned_type: 0,
                sec_user_num_entry: user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut pos)?;
        }
        crate::security_log::write(&mut self.db, &user, EnumPermType::PaymentCreate, pay.pat_num, "Automatic transfer of funds for treatment plan procedure pre-payments.", 0)?;
        Ok(())
    }

    /// What Procedures.Update does after writing the row when the status changed: the payment plan charges (for a
    /// procedure going to or from complete or treatment planned), the prepayment transfer when a treatment planned
    /// procedure is completed (`changed`: the row update changed something), and the multi-visit group.
    pub(crate) fn proc_status_followups(&mut self, p: &Procedure, old: &Procedure, changed: bool) -> Result<()> {
        if p.proc_status == old.proc_status {
            return Ok(());
        }
        let to = old.proc_status != ProcStat::C && matches!(p.proc_status, ProcStat::C | ProcStat::TP);
        let from = p.proc_status != ProcStat::C && matches!(old.proc_status, ProcStat::C | ProcStat::TP);
        if to || from {
            self.update_attached_pay_plan_charges(p)?;
        }
        if changed && old.proc_status == ProcStat::TP && p.proc_status == ProcStat::C {
            let unearned = self.db.select::<PaySplit>("WHERE ProcNum = ? AND UnearnedType > 0", (p.proc_num,))?;
            self.create_transfer_for_tp_procs(p, &unearned)?;
        }
        self.update_group_for_proc(p.proc_num, p.proc_status)?;
        Ok(())
    }
}
