//! The Pay Split window (FormPaySplitEdit in 24.3): one split of the payment being edited, its patient, provider,
//! unearned type, payment plan, and the procedure or adjustment it pays, with the breakdown of what remains.
use crate::account::f2;
use crate::format::{currency, patient_lf, short_date};
use crate::payment::PaymentForm;
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// The window as it opens.
#[derive(Clone, Debug)]
pub struct SplitEdit {
    pub split: PaySplit,
    /// The split as it opened (for the audit text).
    pub copy: PaySplit,
    pub is_new: bool,
    pub family: Vec<(i64, String)>,
    pub unearned_types: Vec<Def>,
    pub providers: Vec<Provider>,
    pub proc: Option<Procedure>,
    pub adj: Option<Adjustment>,
    pub edit_anyway: bool,
    pub rigorous: i64,
    pub allow_prepay_provider: bool,
    /// Patient portion of the attached procedure (before this split).
    pub pat_port: f64,
    pub proc_prev_paid: f64,
    pub proc_prev_count: usize,
    pub adj_prev_paid: f64,
    /// "Is from another family": the split's patient isn't in the payment's family (shown by name).
    pub other_fam: bool,
    pub other_fam_name: String,
}

/// What checking "Attached to Payment Plan" did.
#[derive(Clone, Debug)]
pub enum AttachPlan {
    /// The one plan, attached.
    Attached,
    /// Not allowed while "Is from another family" is checked: the box goes back off, without a message.
    Unchecked,
    /// Several plans: FormPayPlanSelect asks which (then split_attach_plan_pick, or nothing on Cancel).
    Choose(Vec<crate::pay_plan_select::PlanSelectRow>),
}

/// The procedure breakdown (FillProcedure) and the adjustment one (FillAdjustment).
#[derive(Clone, Debug, Default)]
pub struct SplitInfo {
    pub proc_date: String,
    pub proc_prov: String,
    pub proc_tooth: String,
    pub proc_descript: String,
    pub proc_fee: String,
    pub proc_writeoff: String,
    pub proc_ins_paid: String,
    pub proc_ins_est: String,
    pub proc_adj: String,
    pub proc_prev_paid: String,
    pub proc_paid_here: String,
    pub proc_remain: String,
    pub adj_date: String,
    pub adj_prov: String,
    pub adj_amt: String,
    pub adj_prev_used: String,
    pub adj_paid_here: String,
    pub adj_remain: String,
    pub remain_amt: f64,
}

/// Questions Save can ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitQuestion {
    /// OK/Cancel "Remaining amount is negative.  Continue?"
    NegativeRemaining,
    /// Yes/No about a provider of None.
    Prepayment,
}

impl SplitQuestion {
    pub fn text(self) -> &'static str {
        match self {
            SplitQuestion::NegativeRemaining => "Remaining amount is negative.  Continue?",
            SplitQuestion::Prepayment => "Having a provider of \"None\" will mark this paysplit as a prepayment.  Continue?",
        }
    }
}

pub enum SplitSave {
    /// The split as saved, or None when it was deleted.
    Done(Option<PaySplit>),
    Ask(SplitQuestion),
}

fn same(a: &PaySplit, b: &PaySplit) -> bool {
    if a.split_num > 0 || b.split_num > 0 {
        return a.split_num == b.split_num;
    }
    std::ptr::eq(a, b) || (a.proc_num == b.proc_num && a.adj_num == b.adj_num && a.pat_num == b.pat_num && a.prov_num == b.prov_num && a.split_amt == b.split_amt && a.unearned_type == b.unearned_type)
}

impl Session {
    /// Patients.GetProvNum: the primary provider, else the practice default.
    pub fn pat_prov_num(&mut self, pat_num: i64) -> Result<i64> {
        let p = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        if p.pri_prov != 0 {
            return Ok(p.pri_prov);
        }
        Ok(self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    /// FormPaySplitEdit_Load.
    pub fn split_edit_open(&mut self, f: &PaymentForm, split: PaySplit, is_new: bool) -> Result<SplitEdit> {
        let mut family = vec![];
        for &n in &f.family {
            let p = self.db.select_one::<Patient>(n)?.unwrap_or_default();
            family.push((n, patient_lf(&p)));
        }
        let mut split = split;
        if split.pat_num == 0 {
            // A new split: the current patient when in the family, else the first (usually the guarantor).
            split.pat_num = if f.family.contains(&f.patient.pat_num) { f.patient.pat_num } else { f.family.first().copied().unwrap_or(0) };
        }
        // FillPatient: a patient outside the family shows by name with "Is from another family" checked.
        let other_fam = !f.family.contains(&split.pat_num);
        let other_fam_name = if other_fam { self.db.select_one::<Patient>(split.pat_num)?.map(|p| patient_lf(&p)).unwrap_or_default() } else { String::new() };
        let unearned_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::PaySplitUnearnedType.0,))?;
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let proc = if split.proc_num == 0 { None } else { self.db.select_one::<Procedure>(split.proc_num)? };
        let adj = if split.adj_num == 0 { None } else { self.db.select_one::<Adjustment>(split.adj_num)? };
        let rigorous: i64 = self.db.pref("RigorousAccounting")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let allow_prepay_provider = self.db.pref("AllowPrepayProvider")?.as_deref() == Some("1");
        let mut e = SplitEdit {
            copy: split.clone(),
            split,
            is_new,
            family,
            unearned_types,
            providers,
            proc,
            adj,
            edit_anyway: false,
            rigorous,
            allow_prepay_provider,
            pat_port: 0.0,
            proc_prev_paid: 0.0,
            proc_prev_count: 0,
            adj_prev_paid: 0.0,
            other_fam,
            other_fam_name,
        };
        self.split_refresh(&mut e, &f.splits)?;
        Ok(e)
    }

    /// The parts of FillProcedure and FillAdjustment that come from the database.
    pub fn split_refresh(&mut self, e: &mut SplitEdit, window_splits: &[PaySplit]) -> Result<()> {
        e.pat_port = 0.0;
        e.proc_prev_paid = 0.0;
        e.proc_prev_count = 0;
        e.adj_prev_paid = 0.0;
        if let Some(p) = e.proc.clone() {
            let cps = self.db.select::<ClaimProc>("WHERE PatNum = ?", (p.pat_num,))?;
            let adjs = self.db.select::<Adjustment>("WHERE PatNum = ?", (p.pat_num,))?;
            let mut for_proc: Vec<PaySplit> = self.db.select::<PaySplit>("WHERE PatNum = ?", (p.pat_num,))?.into_iter().filter(|x| x.proc_num == p.proc_num).collect();
            let in_window: Vec<&PaySplit> = window_splits.iter().filter(|x| x.proc_num == p.proc_num && x.pay_num == e.split.pay_num).collect();
            for_proc.extend(in_window.iter().filter(|x| x.split_num == 0).map(|x| (*x).clone()));
            for_proc.retain(|x| !(x.pay_num == e.split.pay_num && !in_window.iter().any(|y| same(y, x))));
            // PaySplits.GetTotForProc, leaving out this split.
            for x in &for_proc {
                if same(x, &e.copy) {
                    continue;
                }
                e.proc_prev_count += 1;
                e.proc_prev_paid -= x.split_amt;
            }
            let fee = crate::appt_edit::quantity(&p) * p.proc_fee;
            let mut port = fee;
            for c in cps.iter().filter(|c| c.proc_num == p.proc_num && c.status != ClaimProcStatus::Preauth) {
                if matches!(c.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist) {
                    let wo = if c.write_off_est_override != -1.0 { c.write_off_est_override } else if c.write_off_est != -1.0 { c.write_off_est } else { 0.0 };
                    port -= c.ins_pay_est + wo;
                }
                if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim) {
                    port -= c.ins_pay_amt + c.write_off;
                }
            }
            port += adjs.iter().filter(|a| a.proc_num == p.proc_num).map(|a| a.adj_amt).sum::<f64>();
            e.pat_port = crate::format::round_money(port);
        }
        if let Some(a) = e.adj.clone() {
            let others: f64 = self.db.select::<PaySplit>("WHERE AdjNum = ? AND PayNum != ?", (a.adj_num, e.split.pay_num))?.iter().map(|x| x.split_amt).sum();
            e.adj_prev_paid = others;
            let mine: Vec<&PaySplit> = window_splits.iter().filter(|x| x.adj_num == a.adj_num).collect();
            if !mine.is_empty() {
                e.adj_prev_paid += mine.iter().map(|x| x.split_amt).sum::<f64>();
                if e.is_new || mine.iter().any(|x| x.split_num == e.split.split_num) {
                    e.adj_prev_paid -= e.copy.split_amt;
                }
            }
        }
        Ok(())
    }

    /// The breakdown for the amount typed (ComputeTotals and the fills).
    pub fn split_info(&mut self, e: &SplitEdit, amount_text: &str) -> Result<SplitInfo> {
        let amount: Option<f64> = amount_text.trim().replace(',', "").parse().ok().or(if amount_text.trim().is_empty() { Some(0.0) } else { None });
        let mut i = SplitInfo::default();
        let (proc_here, adj_here) = amount.map_or((0.0, 0.0), |a| (-a, a));
        if proc_here != 0.0 {
            i.proc_paid_here = f2(proc_here);
            i.adj_paid_here = f2(adj_here);
        }
        if let Some(p) = &e.proc {
            let cps = self.db.select::<ClaimProc>("WHERE PatNum = ? AND ProcNum = ?", (p.pat_num, p.proc_num))?;
            let excluded = |s: ClaimProcStatus| matches!(s, ClaimProcStatus::Preauth | ClaimProcStatus::CapEstimate | ClaimProcStatus::CapComplete | ClaimProcStatus::Estimate | ClaimProcStatus::InsHist);
            let wo = -cps.iter().filter(|c| !excluded(c.status)).map(|c| c.write_off).sum::<f64>();
            let paid = -cps.iter().filter(|c| !excluded(c.status)).map(|c| c.ins_pay_amt).sum::<f64>();
            let est = -cps.iter().filter(|c| c.status == ClaimProcStatus::NotReceived).map(|c| c.ins_pay_est).sum::<f64>();
            let adj: f64 = self.db.select::<Adjustment>("WHERE ProcNum = ?", (p.proc_num,))?.iter().map(|a| a.adj_amt).sum();
            let blank0 = |x: f64| if x == 0.0 { String::new() } else { f2(x) };
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            i.proc_date = short_date(p.proc_date);
            i.proc_prov = self.db.select_one::<Provider>(p.prov_num)?.map(|x| x.abbr).unwrap_or_default();
            i.proc_tooth = p.tooth_num.clone();
            i.proc_descript = format!("{}{}", if p.proc_status == ProcStat::TP { "(TP) " } else { "" }, code.descript);
            i.proc_fee = f2(crate::appt_edit::quantity(p) * p.proc_fee);
            i.proc_writeoff = blank0(wo);
            i.proc_ins_paid = blank0(paid);
            i.proc_ins_est = blank0(est);
            i.proc_adj = blank0(adj);
            i.proc_prev_paid = if e.proc_prev_paid == 0.0 && e.proc_prev_count == 0 { String::new() } else { f2(e.proc_prev_paid) };
            let prev: f64 = i.proc_prev_paid.parse().unwrap_or(0.0);
            i.remain_amt = e.pat_port + proc_here + prev;
            i.proc_remain = currency(i.remain_amt);
        } else if let Some(a) = &e.adj {
            i.adj_date = short_date(a.adj_date);
            i.adj_prov = self.db.select_one::<Provider>(a.prov_num)?.map(|x| x.abbr).unwrap_or_default();
            i.adj_amt = f2(a.adj_amt);
            i.adj_prev_used = f2(-e.adj_prev_paid);
            i.remain_amt = a.adj_amt - e.adj_prev_paid - adj_here;
            i.adj_remain = currency(i.remain_amt);
        }
        Ok(i)
    }

    /// Attach a procedure picked in Select Procedure: its provider and clinic, and the unearned type it implies.
    pub fn split_attach_proc(&mut self, e: &mut SplitEdit, proc: Procedure, window_splits: &[PaySplit]) -> Result<()> {
        e.split.prov_num = proc.prov_num;
        e.split.clinic_num = proc.clinic_num;
        e.split.unearned_type = if proc.proc_status == ProcStat::TP { self.db.pref("TpUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0) } else { 0 };
        e.split.pay_plan_num = 0;
        e.split.pay_plan_charge_num = 0;
        e.proc = Some(proc);
        self.split_refresh(e, window_splits)
    }

    /// butAttachAdjust_Click's FormAdjustSelect: the patient's adjustments not on a procedure, with what each has left
    /// (less splits of other payments, then less this payment's other splits). Rows: the adjustment, Amt Orig,
    /// Amt Avail.
    pub fn split_adjust_choices(&mut self, e: &SplitEdit, window_splits: &[PaySplit]) -> Result<Vec<(Adjustment, f64, f64)>> {
        let adjs = self.db.select::<Adjustment>("WHERE PatNum IN (?)", (e.split.pat_num,))?;
        let nums: Vec<String> = adjs.iter().map(|a| a.adj_num.to_string()).collect();
        let db_splits = if nums.is_empty() { vec![] } else { self.db.select::<PaySplit>(&format!("WHERE AdjNum IN ({})", nums.join(",")), ())? };
        let mut out = vec![];
        for a in adjs.into_iter().filter(|a| a.proc_num == 0) {
            let orig = a.adj_amt;
            let mut avail = orig;
            avail -= db_splits.iter().filter(|x| x.adj_num == a.adj_num && x.pay_num != e.split.pay_num).map(|x| x.split_amt).sum::<f64>();
            // The current payment's splits, but not this one (could be new, could be modified).
            avail -= window_splits.iter().filter(|x| x.adj_num == a.adj_num && !crate::payment::same_split(x, &e.copy)).map(|x| x.split_amt).sum::<f64>();
            out.push((a, orig, avail));
        }
        Ok(out)
    }

    /// The adjustment picked: its provider and clinic, no unearned type, the payment plan off.
    pub fn split_attach_adjust(&mut self, e: &mut SplitEdit, adj: Adjustment, window_splits: &[PaySplit]) -> Result<()> {
        e.split.prov_num = adj.prov_num;
        e.split.clinic_num = adj.clinic_num;
        e.split.unearned_type = 0;
        e.split.pay_plan_num = 0;
        e.split.pay_plan_charge_num = 0;
        e.adj = Some(adj);
        self.split_refresh(e, window_splits)
    }

    /// checkPatOtherFam_Click: Some(patient) picked in Select Patient checks the box; None unchecks it (the split goes
    /// back to the current patient, or the family's first). Unless Edit Anyway, the procedure and plan come off.
    pub fn split_other_family(&mut self, e: &mut SplitEdit, f: &PaymentForm, picked: Option<i64>) -> Result<()> {
        match picked {
            Some(pat) => {
                e.split.pat_num = pat;
            }
            None => {
                e.split.pat_num = if f.family.contains(&f.patient.pat_num) { f.patient.pat_num } else { f.family.first().copied().unwrap_or(0) };
            }
        }
        if !e.edit_anyway {
            e.proc = None;
            e.split.pay_plan_num = 0;
            e.split.pay_plan_charge_num = 0;
        }
        e.other_fam = !f.family.contains(&e.split.pat_num);
        e.other_fam_name = if e.other_fam { self.db.select_one::<Patient>(e.split.pat_num)?.map(|p| patient_lf(&p)).unwrap_or_default() } else { String::new() };
        self.split_refresh(e, &f.splits)
    }

    /// The "Attached to Payment Plan" box when checked (checkPayPlan_Click): the patient's one plan is attached, or
    /// FormPayPlanSelect asks which of several.
    pub fn split_attach_plan(&mut self, e: &mut SplitEdit) -> Result<AttachPlan> {
        if e.other_fam {
            return Ok(AttachPlan::Unchecked);
        }
        if e.unearned_type_selected() && e.proc.as_ref().is_some_and(|p| p.proc_status == ProcStat::TP) {
            return fail("Treatment planned unearned cannot be applied to payment plans.");
        }
        let plans = self.split_plan_choices(e.split.pat_num)?;
        match plans.len() {
            0 => fail("The selected patient is not the guarantor for any payment plans."),
            1 => {
                self.attach_pay_plan(e, &plans[0])?;
                Ok(AttachPlan::Attached)
            }
            _ => Ok(AttachPlan::Choose(self.pay_plan_select_rows(&plans)?)),
        }
    }

    /// PayPlans.GetForPatNum without insurance payment plans: the plans checkPayPlan_Click offers.
    pub fn split_plan_choices(&mut self, pat_num: i64) -> Result<Vec<PayPlan>> {
        Ok(self.db.query::<PayPlan>("SELECT * FROM payplan WHERE PatNum = ? OR Guarantor = ?", (pat_num, pat_num))?.into_iter().filter(|p| p.plan_num == 0).collect())
    }

    /// FormPayPlanSelect's OK for the split: that plan is attached.
    pub fn split_attach_plan_pick(&mut self, e: &mut SplitEdit, pay_plan_num: i64) -> Result<()> {
        let Some(plan) = self.db.select_one::<PayPlan>(pay_plan_num)? else { return Ok(()) };
        self.attach_pay_plan(e, &plan)
    }

    /// AttachPayPlan: the plan, and its oldest charge due (PayPlanCharges.GetDueForPayPlan), else none.
    fn attach_pay_plan(&mut self, e: &mut SplitEdit, plan: &PayPlan) -> Result<()> {
        e.split.pay_plan_num = plan.pay_plan_num;
        let mut due = self.db.query::<PayPlanCharge>(
            "SELECT payplancharge.* FROM payplan INNER JOIN payplancharge ON payplancharge.PayPlanNum = payplan.PayPlanNum AND payplancharge.ChargeDate <= CURDATE() \
             WHERE payplan.Guarantor=? AND payplan.PayPlanNum IN(?) AND payplan.PlanNum = 0 ",
            (plan.guarantor, plan.pay_plan_num),
        )?;
        due.sort_by_key(|c| c.charge_date);
        e.split.pay_plan_charge_num = due.first().map_or(0, |c| c.pay_plan_charge_num);
        Ok(())
    }

    /// Save (IsValid and butSave_Click).
    pub fn split_save(&mut self, e: &mut SplitEdit, amount_text: &str, date_text: &str, answered: &[SplitQuestion]) -> Result<SplitSave> {
        let fix = || crate::Error("Please fix data entry errors first.".into());
        let amount: f64 = if amount_text.trim().is_empty() { 0.0 } else { amount_text.trim().replace(',', "").parse().map_err(|_| fix())? };
        let date = if date_text.trim().is_empty() { cd_model::table::MIN_DATE } else { crate::format::parse_short_date(date_text).ok_or_else(fix)? };
        let tp = e.proc.as_ref().is_some_and(|p| p.proc_status == ProcStat::TP);
        if e.split.pay_plan_num > 0 && e.unearned_type_selected() && tp {
            return fail("Treatment planned unearned cannot be applied to payment plans.");
        }
        if e.rigorous == 0 && e.split.unearned_type != 0 && e.proc.is_some() && !e.edit_anyway && !tp {
            return fail("Cannot have an unallocated split that also has an attached procedure.");
        }
        if e.proc.is_some() && e.adj.is_some() {
            return fail("Cannot have a paysplit with both a procedure and an adjustment.");
        }
        let info = self.split_info(e, amount_text)?;
        if info.remain_amt < 0.0 && e.proc.is_some() && !answered.contains(&SplitQuestion::NegativeRemaining) {
            return Ok(SplitSave::Ask(SplitQuestion::NegativeRemaining));
        }
        if e.rigorous == 0 && e.proc.is_none() && e.split.unearned_type == 0 && e.adj.is_none() && e.split.pay_plan_charge_num == 0 {
            return fail("You must attach a procedure, adjustment, or payment plan to this payment.");
        }
        if !e.unearned_type_selected() && e.split.prov_num == 0 {
            return fail("Please select an unearned type or a provider.");
        }
        if (e.proc.is_none() || e.proc.as_ref().is_some_and(|p| p.proc_status == ProcStat::C)) && e.split.unearned_type != 0 {
            if e.split.prov_num > 0 && !e.allow_prepay_provider {
                e.split.unearned_type = 0;
            } else if e.split.prov_num <= 0 {
                if !e.unearned_type_selected() && !answered.contains(&SplitQuestion::Prepayment) {
                    return Ok(SplitSave::Ask(SplitQuestion::Prepayment));
                }
                e.split.prov_num = 0;
                if !e.unearned_type_selected() {
                    e.split.unearned_type = self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
                }
            }
        }
        e.split.date_pay = date;
        e.split.split_amt = amount;
        e.split.proc_num = e.proc.as_ref().map_or(0, |p| p.proc_num);
        e.split.adj_num = e.adj.as_ref().map_or(0, |a| a.adj_num);
        let user = self.user.clone();
        let abbr = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Provider>(n)?.map(|p| p.abbr).unwrap_or_default()) };
        if e.is_new {
            let mut t = "Paysplit created".to_string();
            if e.edit_anyway {
                t += " using Edit Anyway";
            }
            let a = abbr(self, e.split.prov_num)?;
            t += &if a.is_empty() { " without a provider".to_string() } else { format!(" with provider {a}") };
            t += &format!(", amount {:.2}", e.split.split_amt);
            security_log::write(&mut self.db, &user, EnumPermType::PaymentEdit, e.split.pat_num, &t, 0)?;
        } else {
            let mut t = "Paysplit edited".to_string();
            if e.edit_anyway {
                t += " using Edit Anyway";
            }
            let pairs = [
                (abbr(self, e.copy.prov_num)?, abbr(self, e.split.prov_num)?, "provider"),
                (String::new(), String::new(), "clinic"),
                (format!("{:.2}", e.copy.split_amt), format!("{:.2}", e.split.split_amt), "amount"),
                (e.copy.pat_num.to_string(), e.split.pat_num.to_string(), "patient number"),
            ];
            for (old, new, what) in pairs {
                if old != new {
                    t += &format!("\r\n {what} changed from '{old}' to '{new}'");
                }
            }
            security_log::write_full(&mut self.db, &user, EnumPermType::PaymentEdit, e.split.pat_num, &t, 0, e.copy.sec_date_t_edit)?;
        }
        Ok(SplitSave::Done(Some(e.split.clone())))
    }

    /// Delete (after "Delete Item?"): a saved split's entry; the split goes.
    pub fn split_delete(&mut self, e: &SplitEdit, pay_type_desc: &str) -> Result<SplitSave> {
        if !e.is_new {
            let name = self.db.select_one::<Patient>(e.split.pat_num)?.map(|p| patient_lf(&p)).unwrap_or_default();
            let text = format!("Paysplit deleted for: {name}, {}, with payment type '{pay_type_desc}'", currency(e.split.split_amt));
            let user = self.user.clone();
            security_log::write_full(&mut self.db, &user, EnumPermType::PaymentEdit, e.split.pat_num, &text, 0, e.copy.sec_date_t_edit)?;
        }
        Ok(SplitSave::Done(None))
    }
}

impl SplitEdit {
    /// comboUnearnedTypes.SelectedIndex != 0.
    pub fn unearned_type_selected(&self) -> bool {
        self.split.unearned_type != 0
    }

    /// comboProvider_SelectionChangeCommitted.
    pub fn set_provider(&mut self, prov_num: i64) {
        self.split.prov_num = prov_num;
        if self.edit_anyway || self.allow_prepay_provider {
            return;
        }
        if prov_num > 0 {
            self.split.unearned_type = 0;
            self.split.pay_plan_num = 0;
            self.split.pay_plan_charge_num = 0;
        }
    }

    /// comboUnearnedTypes_SelectionChangeCommitted.
    pub fn set_unearned(&mut self, def_num: i64) {
        self.split.unearned_type = def_num;
        if self.edit_anyway || self.allow_prepay_provider {
            return;
        }
        if def_num > 0 {
            self.split.prov_num = 0;
            self.split.pay_plan_num = 0;
            self.split.pay_plan_charge_num = 0;
        }
    }

    /// Patient, provider and clinic locked while a procedure or adjustment is attached (EnforceFully, no Edit Anyway).
    pub fn locked(&self) -> bool {
        (self.proc.is_some() || self.adj.is_some()) && !self.edit_anyway && self.rigorous == 0
    }
}
