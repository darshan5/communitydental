//! The payment window's money logic (PaymentEdit in 24.3): the family's charges, existing credits linked to them
//! explicitly (by what each split is attached to) and implicitly (unattached money applied oldest first, bucket by
//! bucket), and the auto split of a new payment. Payment plans and treatment-planned prepayments are refused as not
//! built yet, before anything is shown.
use crate::account_entries::{is_zero, le_zero, EPS};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;
use std::cmp::Ordering;

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this payment."))
}

fn gt_zero(x: f64) -> bool {
    x > EPS
}

fn lt_zero(x: f64) -> bool {
    x < -EPS
}

#[derive(Clone, Debug)]
pub enum PayKind {
    Proc(Procedure),
    Adj(Adjustment),
    /// A payment plan charge as the window works with it (FauxAccountEntry).
    Faux(Box<Faux>),
}

/// FauxAccountEntry's own fields.
#[derive(Clone, Debug)]
pub struct Faux {
    pub guarantor: i64,
    pub charge_type: PayPlanChargeType,
    pub is_adjustment: bool,
    pub principal: f64,
    pub principal_adjusted: f64,
    pub interest: f64,
    /// AccountEntryProc: the procedure the credit pays (as an index while charges are built, then its procedure).
    pub proc_entry: Option<usize>,
    pub proc: Option<Procedure>,
    pub is_offset: bool,
}

/// One charge in the payment window (AccountEntry).
#[derive(Clone, Debug)]
pub struct PayEntry {
    pub kind: PayKind,
    pub date: NaiveDate,
    pub pri_key: i64,
    pub pat_num: i64,
    pub prov_num: i64,
    pub clinic_num: i64,
    pub proc_num: i64,
    pub adj_num: i64,
    pub amount_original: f64,
    pub amount_available: f64,
    pub amount_end: f64,
    pub ins_pay_amt: f64,
    pub adjusted_amt: f64,
    pub income_amt: f64,
    pub pay_plan_num: i64,
    pub pay_plan_charge_num: i64,
    pub pay_plan_debit_type: PayPlanDebitTypes,
    /// ListPayPlanPrincipalApplieds, summed.
    pub principal_applied: f64,
    /// SplitCollection: the splits explicitly attached to it.
    pub splits: Vec<PaySplit>,
    pub warning: String,
}

impl PayEntry {
    fn is_proc(&self) -> bool {
        matches!(self.kind, PayKind::Proc(_))
    }
    fn is_adj(&self) -> bool {
        matches!(self.kind, PayKind::Adj(_))
    }
    fn is_tp(&self) -> bool {
        matches!(&self.kind, PayKind::Proc(p) if p.proc_status == ProcStat::TP)
    }
    pub fn faux(&self) -> Option<&Faux> {
        match &self.kind {
            PayKind::Faux(f) => Some(f),
            _ => None,
        }
    }
    fn faux_mut(&mut self) -> Option<&mut Faux> {
        match &mut self.kind {
            PayKind::Faux(f) => Some(f),
            _ => None,
        }
    }
    /// A pay plan credit whose procedure is treatment planned (never implicitly paid or auto split).
    fn is_faux_on_tp(&self) -> bool {
        self.faux().is_some_and(|f| f.proc.as_ref().is_some_and(|p| p.proc_status == ProcStat::TP))
    }

    /// FauxAccountEntry(PayPlanCharge, isPrincipal).
    fn from_charge(c: &PayPlanCharge, is_principal: bool) -> PayEntry {
        let is_adjustment = (c.charge_type == PayPlanChargeType::Credit && c.link_type == PayPlanLinkType::None && c.principal < -EPS)
            || (c.charge_type == PayPlanChargeType::Credit && c.link_type == PayPlanLinkType::Adjustment)
            || (c.charge_type == PayPlanChargeType::Debit && c.link_type == PayPlanLinkType::None && c.principal < -EPS)
            || (c.charge_type == PayPlanChargeType::Debit && c.link_type == PayPlanLinkType::Adjustment);
        let (mut proc_num, mut adj_num, amount, principal, interest) = if is_principal {
            let (p, a) = match c.link_type {
                PayPlanLinkType::Adjustment => (0, c.f_key),
                PayPlanLinkType::Procedure => (c.f_key, 0),
                PayPlanLinkType::OrthoCase => (0, 0),
                _ => (c.proc_num, if is_adjustment { c.f_key } else { 0 }),
            };
            (p, a, c.principal, c.principal, 0.0)
        } else {
            (0, 0, c.interest, 0.0, c.interest)
        };
        let mut debit_type = PayPlanDebitTypes::Unknown;
        if c.charge_type == PayPlanChargeType::Debit {
            if is_principal {
                debit_type = PayPlanDebitTypes::Principal;
            } else {
                debit_type = PayPlanDebitTypes::Interest;
                proc_num = 0;
                adj_num = 0;
            }
        }
        PayEntry {
            date: c.charge_date,
            pri_key: c.pay_plan_charge_num,
            pat_num: c.pat_num,
            prov_num: c.prov_num,
            clinic_num: c.clinic_num,
            proc_num,
            adj_num,
            amount_original: amount,
            amount_available: amount,
            amount_end: amount,
            ins_pay_amt: 0.0,
            adjusted_amt: 0.0,
            income_amt: 0.0,
            pay_plan_num: c.pay_plan_num,
            pay_plan_charge_num: if c.charge_type == PayPlanChargeType::Credit { 0 } else { c.pay_plan_charge_num },
            pay_plan_debit_type: debit_type,
            principal_applied: 0.0,
            splits: vec![],
            warning: String::new(),
            kind: PayKind::Faux(Box::new(Faux {
                guarantor: c.guarantor,
                charge_type: c.charge_type,
                is_adjustment,
                principal,
                principal_adjusted: principal,
                interest,
                proc_entry: None,
                proc: None,
                is_offset: c.is_offset,
            })),
        }
    }

    fn from_proc(p: &Procedure) -> PayEntry {
        let amt = crate::appt_edit::quantity(p) * p.proc_fee;
        PayEntry {
            date: p.proc_date,
            pri_key: p.proc_num,
            pat_num: p.pat_num,
            prov_num: p.prov_num,
            clinic_num: p.clinic_num,
            proc_num: p.proc_num,
            adj_num: 0,
            amount_original: amt,
            amount_available: amt,
            amount_end: amt,
            ins_pay_amt: 0.0,
            adjusted_amt: 0.0,
            income_amt: 0.0,
            pay_plan_num: 0,
            pay_plan_charge_num: 0,
            pay_plan_debit_type: PayPlanDebitTypes::Unknown,
            principal_applied: 0.0,
            splits: vec![],
            warning: String::new(),
            kind: PayKind::Proc(p.clone()),
        }
    }

    fn from_adj(a: &Adjustment) -> PayEntry {
        PayEntry {
            date: a.adj_date,
            pri_key: a.adj_num,
            pat_num: a.pat_num,
            prov_num: a.prov_num,
            clinic_num: a.clinic_num,
            proc_num: a.proc_num,
            adj_num: a.adj_num,
            amount_original: a.adj_amt,
            amount_available: a.adj_amt,
            amount_end: a.adj_amt,
            ins_pay_amt: 0.0,
            adjusted_amt: 0.0,
            income_amt: 0.0,
            pay_plan_num: 0,
            pay_plan_charge_num: 0,
            pay_plan_debit_type: PayPlanDebitTypes::Unknown,
            principal_applied: 0.0,
            splits: vec![],
            warning: String::new(),
            kind: PayKind::Adj(a.clone()),
        }
    }
}

/// A ledger entry selected before Payment was clicked (ListAccountEntriesPayFirst): a procedure or an adjustment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayFirst {
    Proc(i64),
    Adj(i64),
}

impl PayFirst {
    fn matches(&self, e: &PayEntry) -> bool {
        match (self, &e.kind) {
            (PayFirst::Proc(n), PayKind::Proc(_)) => e.pri_key == *n,
            (PayFirst::Adj(n), PayKind::Adj(_)) => e.pri_key == *n,
            _ => false,
        }
    }
}

/// An insurance payment made "as total" on a claim, not yet transferred (PayAsTotal).
#[derive(Clone, Debug, Default)]
pub struct PayAsTotal {
    pub claim_num: i64,
    pub pat_num: i64,
    pub prov_num: i64,
    pub clinic_num: i64,
    pub summed: f64,
    /// From the group's first claimproc (the offsetting supplemental copies them).
    pub code_sent: String,
    pub ins_sub_num: i64,
    pub plan_num: i64,
    pub proc_date: chrono::NaiveDate,
}

/// ConstructChargesData.
#[derive(Clone, Debug, Default)]
pub struct ChargesData {
    pub splits: Vec<PaySplit>,
    pub procs: Vec<Procedure>,
    pub ins_pay_as_total: Vec<PayAsTotal>,
    pub adjustments: Vec<Adjustment>,
    pub claim_procs: Vec<ClaimProc>,
    pub pay_plans: Vec<PayPlan>,
    pub pay_plan_charges: Vec<PayPlanCharge>,
    /// Dynamic plans' production (PayPlanProductionEntry) and each plan's treatment-planned option.
    pub dyn_prod: Vec<crate::dyn_plans::ProdEntry>,
    pub dyn_plans: Vec<(i64, DynamicPayPlanTPOptions)>,
    /// Every loaded plan's links (PayPlanLinks.GetForPayPlans).
    pub links: Vec<PayPlanLink>,
}

/// ConstructListCharges' "Production Outside the Family": production of patients outside the family that sits on
/// one of the family's payment plans counts only as much as the plans hold of it (the credits, or the dynamic
/// plan's override when set).
fn cap_outside_family(entries: &mut [PayEntry], fam: &[i64], charges: &[PayPlanCharge], links: &[PayPlanLink]) {
    let credit_procs: Vec<i64> = charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit && c.proc_num > 0).map(|c| c.proc_num).collect();
    let dyn_procs: Vec<i64> = links.iter().filter(|l| l.link_type == PayPlanLinkType::Procedure).map(|l| l.f_key).collect();
    for e in entries.iter_mut() {
        if !(e.is_proc() && e.proc_num > 0 && !fam.contains(&e.pat_num)) {
            continue;
        }
        if !credit_procs.contains(&e.proc_num) && !dyn_procs.contains(&e.proc_num) {
            continue;
        }
        let total = match links.iter().find(|l| l.link_type == PayPlanLinkType::Procedure && l.f_key == e.proc_num) {
            None => charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit && c.proc_num == e.proc_num).map(|c| c.principal).sum(),
            Some(l) if l.amount_override == 0.0 => e.amount_end,
            Some(l) => l.amount_override,
        };
        e.amount_end = e.amount_end.min(total);
    }
    let adj_links: Vec<&PayPlanLink> = links.iter().filter(|l| l.link_type == PayPlanLinkType::Adjustment).collect();
    for e in entries.iter_mut() {
        if !(e.is_adj() && e.adj_num > 0 && !fam.contains(&e.pat_num)) {
            continue;
        }
        let Some(l) = adj_links.iter().find(|l| l.f_key == e.adj_num) else { continue };
        let total = if l.amount_override == 0.0 { e.amount_end } else { l.amount_override };
        e.amount_end = e.amount_end.min(total);
    }
}

/// Groups in order of first appearance, as LINQ's GroupBy does.
fn group_by<K: PartialEq + Clone>(items: impl Iterator<Item = (usize, K)>) -> Vec<(K, Vec<usize>)> {
    let mut out: Vec<(K, Vec<usize>)> = vec![];
    for (i, k) in items {
        match out.iter_mut().find(|(key, _)| *key == k) {
            Some((_, v)) => v.push(i),
            None => out.push((k, vec![i])),
        }
    }
    out
}

/// AccountEntrySort: by date; on the same day procedures, then adjustments, then the rest.
pub(crate) fn entry_sort(x: &PayEntry, y: &PayEntry) -> Ordering {
    if x.date == y.date {
        if x.is_proc() && !y.is_proc() {
            return Ordering::Less;
        }
        if !x.is_proc() && y.is_proc() {
            return Ordering::Greater;
        }
        if x.is_adj() && !y.is_adj() {
            return Ordering::Less;
        }
        if !x.is_adj() && y.is_adj() {
            return Ordering::Greater;
        }
        if let (Some(a), Some(b)) = (x.faux(), y.faux()) {
            if gt_zero(a.interest) && b.interest.abs() <= EPS {
                return Ordering::Less;
            }
            if a.interest.abs() <= EPS && gt_zero(b.interest) {
                return Ordering::Greater;
            }
            if gt_zero(a.interest) && gt_zero(b.interest) {
                return a.interest.partial_cmp(&b.interest).unwrap_or(Ordering::Equal);
            }
            return a.principal.partial_cmp(&b.principal).unwrap_or(Ordering::Equal);
        }
    }
    x.date.cmp(&y.date)
}

/// Parents before their children: unsaved splits first, then by date (OrderBy, stable).
pub(crate) fn split_link_order(splits: &[PaySplit]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..splits.len()).collect();
    order.sort_by(|&a, &b| (splits[a].split_num > 0).cmp(&(splits[b].split_num > 0)).then(splits[a].date_pay.cmp(&splits[b].date_pay)));
    order
}

/// BalanceAccountEntries over the entries at `idx`: positive ones take from negative ones in order.
fn balance(entries: &mut [PayEntry], idx: &[usize]) {
    let pos: Vec<usize> = idx.iter().copied().filter(|&i| gt_zero(entries[i].amount_end)).collect();
    let neg: Vec<usize> = idx.iter().copied().filter(|&i| lt_zero(entries[i].amount_end)).collect();
    for &p in &pos {
        if le_zero(entries[p].amount_end) {
            continue;
        }
        for &n in &neg {
            if le_zero(entries[p].amount_end) {
                break;
            }
            if !lt_zero(entries[n].amount_end) {
                continue;
            }
            let amt = entries[p].amount_end.abs().min(entries[n].amount_end.abs());
            entries[p].amount_end -= amt;
            entries[n].amount_end += amt;
        }
    }
}

impl Session {
    /// Procedures.GetCompleteForPats.
    pub fn complete_procs_for_pats(&mut self, pats: &[i64]) -> Result<Vec<Procedure>> {
        self.procs_for_status(pats, ProcStat::C)
    }

    /// Procedures.GetProceduresForStatusHelper: the family's procedures with this status, and those on their
    /// guarantors' payment plans.
    pub(crate) fn procs_for_status(&mut self, pats: &[i64], status: ProcStat) -> Result<Vec<Procedure>> {
        let list = pats.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        let mut filter = format!("procedurelog.PatNum IN ({list})");
        let plans: Vec<i64> = self.db.rows(&format!("SELECT PayPlanNum FROM payplan WHERE Guarantor IN ({list})"), ())?.iter().map(|r| r[0].as_i64()).collect();
        if !plans.is_empty() {
            let pl = plans.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT ProcNum FROM payplancharge WHERE PayPlanNum IN ({pl}) AND ProcNum!=0 UNION SELECT FKey ProcNum FROM payplanlink WHERE PayPlanNum IN ({pl}) AND LinkType={} AND FKey!=0",
                PayPlanLinkType::Procedure.0
            );
            let procs: Vec<String> = self.db.rows(&sql, ())?.iter().map(|r| r[0].as_i64().to_string()).collect();
            if !procs.is_empty() {
                filter += &format!(" OR procedurelog.ProcNum IN({})", procs.join(","));
            }
        }
        let mut procs = self.db.query::<Procedure>(&format!(" SELECT procedurelog.* FROM procedurelog WHERE ProcStatus = {} AND ({filter}) ORDER BY ProcDate ", status.0), ())?;
        let order: std::collections::HashMap<i64, i32> = self.db.select::<Def>("WHERE Category = ?", (DefCat::TxPriorities.0,))?.into_iter().map(|d| (d.def_num, d.item_order)).collect();
        let codes: std::collections::HashMap<i64, String> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c.proc_code)).collect();
        procs.sort_by(|x, y| crate::treat_plan::compare_procedures(x, y, &order, &codes));
        Ok(procs)
    }

    /// What the payment window can't handle yet, checked before it opens.
    pub fn payment_refusals(&mut self, pat_num: i64, pats: &[i64]) -> Result<()> {
        // Insurance payment plans need nothing more here: the charges take their debits (distribute_ins_pay_plans) and
        // the plan pickers leave them out, as 24.3's do.
        let _ = (pat_num, pats);
        Ok(())
    }

    /// PrePayAllowedForTpProcs is Yes (YN: 1): the payment window has its Treat Plan tab.
    pub fn prepay_tp_allowed(&mut self) -> Result<bool> {
        Ok(self.db.pref("PrePayAllowedForTpProcs")?.as_deref() == Some("1"))
    }

    /// ClaimProcs.GetOutstandingClaimPayByTotal.
    pub(crate) fn outstanding_pay_as_total(&mut self, pats: &[i64]) -> Result<Vec<PayAsTotal>> {
        let list = pats.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
        // Read as 24.3 reads it (text protocol): the groups follow the rows' order.
        let mut cps = self.db.query_text::<ClaimProc>(&format!(
            "SELECT * from claimproc WHERE PatNum IN({list}) AND ProcNum=0 AND (InsPayAmt!=0 OR WriteOff!=0) AND Status IN ({},{},{})",
            ClaimProcStatus::Received.0,
            ClaimProcStatus::Supplemental.0,
            ClaimProcStatus::CapClaim.0
        ))?;
        cps.retain(|c| !matches!(c.status, ClaimProcStatus::CapClaim | ClaimProcStatus::CapComplete | ClaimProcStatus::CapEstimate));
        let mut drop = vec![];
        for c in &cps {
            let sum: f64 = cps.iter().filter(|x| x.claim_num == c.claim_num).map(|x| x.ins_pay_amt).sum();
            if sum <= 0.0 {
                drop.push(c.claim_num);
            }
        }
        cps.retain(|c| !drop.contains(&c.claim_num));
        let mut seeds: Vec<&ClaimProc> = vec![];
        for c in &cps {
            if !seeds.iter().any(|s| s.claim_num == c.claim_num && s.pat_num == c.pat_num && s.prov_num == c.prov_num && s.clinic_num == c.clinic_num) {
                seeds.push(c);
            }
        }
        let mut out = vec![];
        for s in seeds {
            let sum: f64 = cps.iter().filter(|x| x.claim_num == s.claim_num && x.pat_num == s.pat_num && x.prov_num == s.prov_num && x.clinic_num == s.clinic_num).map(|x| x.ins_pay_amt).sum();
            if sum.abs() <= EPS {
                continue;
            }
            out.push(PayAsTotal { claim_num: s.claim_num, pat_num: s.pat_num, prov_num: s.prov_num, clinic_num: s.clinic_num, summed: sum, code_sent: s.code_sent.clone(), ins_sub_num: s.ins_sub_num, plan_num: s.plan_num, proc_date: s.proc_date });
        }
        Ok(out)
    }

    /// PaymentEdit.GetConstructChargesData (no income transfer). `pat_num` is the current patient, whose payment plans
    /// as guarantor count too.
    pub fn charges_data(&mut self, pat_num: i64, pats: &[i64], pay_num: i64, splits_for_payment: &[PaySplit]) -> Result<ChargesData> {
        self.charges_data_tp(pat_num, pats, pay_num, splits_for_payment, false)
    }

    /// GetConstructChargesData with the treatment-planned procedures too when asked (PrePayAllowedForTpProcs in the
    /// payment window, not for income transfers).
    pub(crate) fn charges_data_tp(&mut self, pat_num: i64, pats: &[i64], pay_num: i64, splits_for_payment: &[PaySplit], with_tp: bool) -> Result<ChargesData> {
        let list = pats.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
        // Read as 24.3 reads it (text protocol), so rows without an ORDER BY come back in its order.
        let mut splits = self.db.query_text::<PaySplit>(&format!("SELECT * FROM paysplit WHERE PatNum IN({list})"))?;
        let mut procs = self.complete_procs_for_pats(pats)?;
        if with_tp {
            procs.extend(self.procs_for_status(pats, ProcStat::TP)?);
        }
        let ins_pay_as_total = self.outstanding_pay_as_total(pats)?;
        let list2 = pats.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        let pay_plans = self.db.query::<PayPlan>(&format!("SELECT * FROM payplan WHERE Guarantor={pat_num} OR PatNum IN({list2})"), ())?;
        let mut pay_plan_charges = vec![];
        if !pay_plans.is_empty() {
            let nums = pay_plans.iter().map(|p| p.pay_plan_num.to_string()).collect::<Vec<_>>();
            let plan_splits = self.db.query::<PaySplit>(&format!("SELECT paysplit.* FROM paysplit WHERE paysplit.PayPlanNum IN ({}) ORDER BY DatePay", nums.join(",")), ())?;
            pay_plan_charges = self.db.query::<PayPlanCharge>(
                &format!(
                    "SELECT payplancharge.* FROM payplan INNER JOIN payplancharge ON payplancharge.PayPlanNum = payplan.PayPlanNum \
                     WHERE (payplan.PatNum IN({list2}) OR payplan.Guarantor IN({list2})) AND payplan.PayPlanNum IN({}) AND payplan.PlanNum = 0 ",
                    nums.join(", ")
                ),
                (),
            )?;
            let have: Vec<i64> = splits.iter().map(|x| x.split_num).collect();
            splits.extend(plan_splits.into_iter().filter(|x| !have.contains(&x.split_num)));
        }
        if pay_num > 0 {
            let showing: Vec<i64> = splits_for_payment.iter().filter(|s| s.pay_num == pay_num && s.split_num > 0).map(|s| s.split_num).collect();
            splits.retain(|s| !(s.pay_num == pay_num && s.split_num > 0 && !showing.contains(&s.split_num)));
        }
        let adjustments = self.db.query::<Adjustment>(&format!("SELECT * FROM adjustment WHERE PatNum IN({list}) "), ())?;
        let mut claim_procs = self.db.query::<ClaimProc>(&format!("SELECT * FROM claimproc WHERE PatNum IN({list2})"), ())?;
        claim_procs.retain(|c| c.proc_num != 0);
        let dyn_plans: Vec<(i64, DynamicPayPlanTPOptions)> = pay_plans.iter().filter(|p| p.is_dynamic).map(|p| (p.pay_plan_num, p.dynamic_pay_plan_tp_option)).collect();
        let mut dyn_prod = vec![];
        if !dyn_plans.is_empty() {
            let nums = dyn_plans.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>().join(",");
            let links = self.db.query::<PayPlanLink>(&format!("SELECT * FROM payplanlink WHERE PayPlanNum IN ({nums})"), ())?;
            dyn_prod = self.production_for_links(&links)?;
        }
        let links = if pay_plans.is_empty() {
            vec![]
        } else {
            let nums = pay_plans.iter().map(|p| p.pay_plan_num.to_string()).collect::<Vec<_>>().join(",");
            self.db.query_text::<PayPlanLink>(&format!("SELECT * FROM payplanlink WHERE PayPlanNum IN ({nums})"))?
        };
        let mut procs = procs;
        let mut adjustments = adjustments;
        // A payment plan for a patient outside the family: its production (and that production's adjustments and
        // claim lines) comes too, so debits and credits balance.
        if pay_plans.iter().any(|p| p.guarantor != p.pat_num && !pats.contains(&p.pat_num)) {
            let linked: Vec<String> = links.iter().filter(|l| l.link_type == PayPlanLinkType::Procedure).map(|l| l.f_key.to_string()).collect();
            if !linked.is_empty() {
                for p in self.db.query_text::<Procedure>(&format!("SELECT * FROM procedurelog WHERE ProcNum IN({})", linked.join(",")))? {
                    if !procs.iter().any(|x| x.proc_num == p.proc_num) {
                        procs.push(p);
                    }
                }
            }
            let proc_list: Vec<String> = procs.iter().map(|p| p.proc_num.to_string()).collect();
            if !proc_list.is_empty() {
                for a in self.db.query_text::<Adjustment>(&format!("SELECT * FROM adjustment WHERE ProcNum IN({})", proc_list.join(",")))? {
                    if !adjustments.iter().any(|x| x.adj_num == a.adj_num) {
                        adjustments.push(a);
                    }
                }
            }
            let adj_links: Vec<String> = links.iter().filter(|l| l.link_type == PayPlanLinkType::Adjustment).map(|l| l.f_key.to_string()).collect();
            if !adj_links.is_empty() {
                for a in self.db.query_text::<Adjustment>(&format!("SELECT * FROM adjustment WHERE AdjNum IN({})", adj_links.join(",")))? {
                    if !adjustments.iter().any(|x| x.adj_num == a.adj_num) {
                        adjustments.push(a);
                    }
                }
            }
            let with_procs: Vec<String> = procs.iter().filter(|p| p.proc_num != 0).map(|p| p.proc_num.to_string()).collect();
            if !with_procs.is_empty() {
                for c in self.db.query_text::<ClaimProc>(&format!("SELECT * FROM claimproc WHERE ProcNum IN({})", with_procs.join(",")))? {
                    if !claim_procs.iter().any(|x| x.claim_proc_num == c.claim_proc_num) {
                        claim_procs.push(c);
                    }
                }
            }
        }
        Ok(ChargesData { splits, procs, ins_pay_as_total, adjustments, claim_procs, pay_plans, pay_plan_charges, dyn_prod, dyn_plans, links })
    }

    /// The hidden unearned types ("do not show on account"), which implicit linking leaves alone.
    fn hidden_unearned(&mut self) -> Result<Vec<i64>> {
        Ok(self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|d| !d.item_value.is_empty()).map(|d| d.def_num).collect())
    }

    /// ConstructAndLinkChargeCredits followed by AutoSplitForPayment, as PaymentEdit.Init runs them. `pay_amt` is
    /// what is left of the payment after its existing splits. Returns the charges and the suggested splits.
    #[allow(clippy::too_many_arguments)]
    pub fn link_and_auto_split(
        &mut self,
        data: &mut ChargesData,
        pat_num: i64,
        pay_num: i64,
        clinic_num: i64,
        pay_amt: f64,
        pay_date: NaiveDate,
        splits_for_payment: &[PaySplit],
        do_auto_split: bool,
        pay_first: &[PayFirst],
    ) -> Result<(Vec<PayEntry>, Vec<PaySplit>)> {
        // ConstructListCharges.
        let include_estimates = self.db.pref("BalancesDontSubtractIns")?.as_deref() != Some("1");
        let mut entries: Vec<PayEntry> = data.procs.iter().map(PayEntry::from_proc).collect();
        for e in entries.iter_mut() {
            let PayKind::Proc(p) = &e.kind else { continue };
            let p = p.clone();
            let mine: Vec<&ClaimProc> = data.claim_procs.iter().filter(|c| c.proc_num == p.proc_num).collect();
            if mine.iter().all(|c| c.no_bill_ins) {
                e.amount_end = crate::appt_edit::quantity(&p) * p.proc_fee;
            } else {
                let (ins, port) = ins_pay_and_portion(&p, &mine, include_estimates);
                e.ins_pay_amt = ins;
                e.amount_end = port;
            }
        }
        entries.extend(data.adjustments.iter().map(PayEntry::from_adj));
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.parse().ok()).unwrap_or(1);
        let use_guar = version != 4;
        if !data.pay_plan_charges.is_empty() || !data.links.is_empty() {
            // PaymentEdit.Init's patients: the family and Patients.GetAssociatedPatients (those on open plans a
            // family member guarantees).
            let mut fam_for_cap = self.family_of(pat_num)?;
            let assoc = self.db.rows_text(&format!(
                "SELECT pplans.PatNum FROM patient pat LEFT JOIN patient fam ON fam.Guarantor = pat.Guarantor LEFT JOIN payplan ON payplan.Guarantor = fam.PatNum \
                 LEFT JOIN patient pplans ON pplans.PatNum = payplan.PatNum WHERE pat.PatNum = {pat_num} AND payplan.IsClosed = 0 GROUP BY pplans.PatNum"
            ))?;
            fam_for_cap.extend(assoc.iter().map(|r| r[0].as_i64()));
            cap_outside_family(&mut entries, &fam_for_cap, &data.pay_plan_charges, &data.links);
        }
        if !data.pay_plan_charges.is_empty() {
            let today = self.today();
            let faux = build_faux(&mut entries, &data.pay_plan_charges, today, &data.dyn_prod, &data.dyn_plans);
            entries.extend(faux);
        }
        self.distribute_ins_pay_plans(&mut entries, data)?;
        crate::dotnet_sort::sort_by(&mut entries, entry_sort);
        // Explicit linking.
        let mut current: Vec<PaySplit> = splits_for_payment.iter().filter(|s| s.split_num == 0).cloned().collect();
        let historic_start = current.len();
        current.extend(data.splits.iter().cloned());
        // OrderBy(SplitNum > 0).ThenBy(DatePay), stable.
        let mut order: Vec<usize> = (0..current.len()).collect();
        order.sort_by(|&a, &b| (current[a].split_num > 0).cmp(&(current[b].split_num > 0)).then(current[a].date_pay.cmp(&current[b].date_pay)));
        let zzzfix = self.db.select::<ProcedureCode>("WHERE ProcCode = 'ZZZFIX'", ())?.first().map(|c| c.code_num);
        let offset_adjs = self.db.pref("AdjustmentsOffsetEachOther")?.as_deref() == Some("1");
        explicitly_link(&mut entries, &mut current, &order, zzzfix, offset_adjs, use_guar, false);
        // Pay Selected Entries First.
        let mut suggested = vec![];
        let is_first = |e: &PayEntry| pay_first.iter().any(|f| f.matches(e));
        if !pay_first.is_empty() {
            let mut related: Vec<usize> = (0..entries.len()).filter(|&i| gt_zero(entries[i].amount_end) && is_first(&entries[i])).collect();
            crate::dotnet_sort::sort_by(&mut related, |&a, &b| entry_sort(&entries[a], &entries[b]));
            let mut amt = pay_amt;
            for i in related {
                if amt <= EPS {
                    break;
                }
                if le_zero(entries[i].amount_end) {
                    continue;
                }
                let split_amt = amt.min(entries[i].amount_end);
                let sp = split_for_entry_v(&entries[i], split_amt, pay_date, pay_num, use_guar);
                entries[i].amount_end -= split_amt;
                amt -= split_amt;
                entries[i].splits.push(sp.clone());
                suggested.push(sp);
            }
        }
        // Implicit linking, with the historic splits as explicit linking left them.
        let mut historic: Vec<PaySplit> = current[historic_start..].to_vec();
        let hidden = self.hidden_unearned()?;
        let last: Vec<bool> = entries.iter().map(|e| is_first(e)).collect();
        implicitly_link(&mut entries, &mut historic, &mut data.ins_pay_as_total, &hidden, &last);
        // AmountAvailable and IncomeAmt.
        for e in entries.iter_mut().filter(|e| e.pay_plan_charge_num == 0) {
            let used: f64 = e.splits.iter().filter(|s| s.split_num > 0 && s.pay_num != pay_num).map(|s| s.split_amt).sum();
            e.amount_available = (e.amount_original + e.adjusted_amt) - used;
            if e.is_tp() {
                if let PayKind::Proc(p) = &e.kind {
                    e.amount_available -= p.discount;
                }
            }
        }
        // Payment plan charges: one charge can be several entries; its splits fill them in order.
        for (_, group) in group_by((0..entries.len()).filter(|&i| entries[i].pay_plan_charge_num > 0).map(|i| (i, entries[i].pay_plan_charge_num))) {
            let mut used: Vec<PaySplit> = vec![];
            for &i in &group {
                for sp in entries[i].splits.iter().filter(|x| x.split_num > 0 && x.pay_num != pay_num) {
                    if !used.iter().any(|u| u.split_num == sp.split_num) {
                        used.push(sp.clone());
                    }
                }
            }
            let mut amt: f64 = used.iter().map(|x| x.split_amt).sum();
            for &i in &group {
                let take = amt.min(entries[i].amount_original);
                entries[i].amount_available = entries[i].amount_original - take;
                amt -= take;
            }
        }
        for e in entries.iter_mut() {
            e.income_amt = e.splits.iter().map(|s| s.split_amt).sum();
        }
        // AutoSplitForPayment.
        let rigorous: i64 = self.db.pref("RigorousAccounting")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if !do_auto_split || rigorous == 2 {
            return Ok((entries, suggested));
        }
        let mut candidates: Vec<usize> = (0..entries.len()).filter(|&i| gt_zero(entries[i].amount_end) && !entries[i].is_tp() && !entries[i].is_faux_on_tp()).collect();
        if !pay_first.is_empty() {
            candidates.sort_by_key(|&i| !is_first(&entries[i]));
        }
        let mut amt = pay_amt - suggested.iter().map(|x: &PaySplit| x.split_amt).sum::<f64>();
        for i in candidates {
            if amt.abs() <= EPS {
                break;
            }
            if lt_zero(amt) {
                return Ok((entries, suggested));
            }
            if le_zero(entries[i].amount_end) {
                continue;
            }
            let split_amt = amt.min(entries[i].amount_end);
            let s = split_for_entry_v(&entries[i], split_amt, pay_date, pay_num, use_guar);
            entries[i].amount_end -= split_amt;
            amt -= split_amt;
            entries[i].splits.push(s.clone());
            suggested.push(s);
        }
        if amt.abs() > EPS {
            let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
            let unearned = self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            suggested.push(PaySplit { split_amt: amt, date_pay: pay_date, pat_num, prov_num: 0, unearned_type: unearned, clinic_num: if clinics_on { clinic_num } else { 0 }, pay_num, ..Default::default() });
        }
        Ok((entries, suggested))
    }
}

impl Session {
    /// ConstructListCharges for open insurance payment plans: what the plan's debits still expect from insurance comes
    /// off the procedures whose claim lines are on the plan, up to each received line's estimate.
    fn distribute_ins_pay_plans(&mut self, entries: &mut [PayEntry], data: &ChargesData) -> Result<()> {
        let plans: Vec<&PayPlan> = data.pay_plans.iter().filter(|p| p.plan_num > 0 && !p.is_closed && data.claim_procs.iter().any(|c| c.pay_plan_num == p.pay_plan_num)).collect();
        for plan in plans {
            let debits = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ? AND ChargeType = ?", (plan.pay_plan_num, PayPlanChargeType::Debit.0))?;
            if debits.is_empty() {
                continue;
            }
            let mut amt: f64 = debits.iter().map(|c| c.principal).sum();
            if amt <= 0.0 {
                continue;
            }
            let cps: Vec<&ClaimProc> = data.claim_procs.iter().filter(|c| c.pay_plan_num == plan.pay_plan_num && c.ins_pay_est >= 0.0).collect();
            for e in entries.iter_mut().filter(|e| e.is_proc() && e.amount_end > 0.0) {
                if amt <= 0.0 {
                    break;
                }
                if !cps.iter().any(|c| c.proc_num == e.proc_num) {
                    continue;
                }
                let mine: Vec<&&ClaimProc> = cps.iter().filter(|c| c.proc_num == e.proc_num).collect();
                let Some(est) = mine.iter().find(|c| c.status == ClaimProcStatus::Received) else { continue };
                let mut take = est.ins_pay_est - mine.iter().map(|c| c.ins_pay_amt).sum::<f64>();
                take = e.amount_end.min(take);
                if take <= 0.0 {
                    continue;
                }
                let remove = take.min(amt);
                e.amount_end -= remove;
                amt -= remove;
            }
        }
        Ok(())
    }

    /// ConstructAndLinkChargeCredits(isIncomeTxfr): the family's charges (with treatment-planned procedures when
    /// asked) and explicit linking only. `offset_adjs` is hasOffsettingAdjustmets (with AdjustmentsOffsetEachOther).
    pub(crate) fn construct_explicit(&mut self, pat_num: i64, fam: &[i64], include_tp: bool, offset_adjs: bool) -> Result<(Vec<PayEntry>, ChargesData)> {
        let (mut entries, data) = self.transfer_charges_unsorted(pat_num, fam, include_tp)?;
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.parse().ok()).unwrap_or(1);
        let use_guar = version != 4;
        crate::dotnet_sort::sort_by(&mut entries, entry_sort);
        let mut current: Vec<PaySplit> = data.splits.clone();
        let order = split_link_order(&current);
        let zzzfix = self.db.select::<ProcedureCode>("WHERE ProcCode = 'ZZZFIX'", ())?.first().map(|c| c.code_num);
        let offset_adjs = offset_adjs && self.db.pref("AdjustmentsOffsetEachOther")?.as_deref() == Some("1");
        explicitly_link(&mut entries, &mut current, &order, zzzfix, offset_adjs, use_guar, false);
        for e in entries.iter_mut() {
            e.income_amt = e.splits.iter().map(|s| s.split_amt).sum();
        }
        Ok((entries, data))
    }

    /// The income transfer's charges (GetConstructChargesData with isIncomeTransfer and ConstructListCharges), before
    /// they are sorted: procedures, adjustments and payment plan charges. Splits are the caller's to add.
    pub(crate) fn transfer_charges_unsorted(&mut self, pat_num: i64, fam: &[i64], include_tp: bool) -> Result<(Vec<PayEntry>, ChargesData)> {
        self.transfer_charges_unsorted_with(pat_num, fam, include_tp, 0, &[])
    }

    pub(crate) fn transfer_charges_unsorted_with(&mut self, pat_num: i64, fam: &[i64], include_tp: bool, pay_num: i64, window: &[PaySplit]) -> Result<(Vec<PayEntry>, ChargesData)> {
        let fam = fam.to_vec();
        // GetConstructChargesData with isIncomeTransfer.
        let mut data = self.charges_data(pat_num, &fam, pay_num, window)?;
        if include_tp {
            let tp = self.procs_for_status(&fam, ProcStat::TP)?;
            data.procs.extend(tp);
        }
        data.ins_pay_as_total.clear();
        let proc_set: Vec<i64> = data.procs.iter().map(|p| p.proc_num).collect();
        data.splits.retain(|x| !(x.unearned_type != 0 && x.proc_num != 0 && !proc_set.contains(&x.proc_num)));
        // ConstructAndLinkChargeCredits(isIncomeTxfr): the charges and explicit linking only.
        let include_estimates = self.db.pref("BalancesDontSubtractIns")?.as_deref() != Some("1");
        let mut entries: Vec<PayEntry> = data.procs.iter().map(PayEntry::from_proc).collect();
        for e in entries.iter_mut() {
            let PayKind::Proc(p) = &e.kind else { continue };
            let p = p.clone();
            let mine: Vec<&ClaimProc> = data.claim_procs.iter().filter(|c| c.proc_num == p.proc_num).collect();
            if mine.iter().all(|c| c.no_bill_ins) {
                e.amount_end = crate::appt_edit::quantity(&p) * p.proc_fee;
            } else {
                let (ins, port) = ins_pay_and_portion(&p, &mine, include_estimates);
                e.ins_pay_amt = ins;
                e.amount_end = port;
            }
            if p.proc_status == ProcStat::TP {
                e.amount_end -= p.discount_plan_amt;
                e.amount_end -= p.discount;
            }
        }
        entries.extend(data.adjustments.iter().map(PayEntry::from_adj));
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.parse().ok()).unwrap_or(1);
        let use_guar = version != 4;
        if !data.pay_plan_charges.is_empty() || !data.links.is_empty() {
            let fam_for_cap = fam.to_vec();
            cap_outside_family(&mut entries, &fam_for_cap, &data.pay_plan_charges, &data.links);
        }
        if !data.pay_plan_charges.is_empty() {
            let today = self.today();
            let faux = build_faux(&mut entries, &data.pay_plan_charges, today, &data.dyn_prod, &data.dyn_plans);
            entries.extend(faux);
        }
        self.distribute_ins_pay_plans(&mut entries, &data)?;
        let _ = use_guar;
        Ok((entries, data))
    }

    /// ConstructAndLinkChargeCredits as the Add Multiple Adjustments window runs it: the family's charges data
    /// (GetLoadData, no income transfer), explicit linking with hasInsOverpay, then implicit linking unless
    /// `explicit_only` (isIncomeTxfr). Nothing is paid first and nothing is split.
    pub(crate) fn construct_linked(&mut self, pat_num: i64, fam: &[i64], explicit_only: bool) -> Result<Vec<PayEntry>> {
        self.construct_linked_with(pat_num, fam, explicit_only, false, true)
    }

    /// ConstructAndLinkChargeCredits with doIncludeTreatmentPlanned and hasInsOverpay as given (the payment plan's Tx
    /// Credits window asks for treatment-planned procedures and no insurance overpayment).
    pub(crate) fn construct_linked_with(&mut self, pat_num: i64, fam: &[i64], explicit_only: bool, include_tp: bool, ins_overpay: bool) -> Result<Vec<PayEntry>> {
        let mut data = self.charges_data(pat_num, fam, 0, &[])?;
        if include_tp {
            let tp = self.procs_for_status(fam, ProcStat::TP)?;
            data.procs.extend(tp);
        }
        let include_estimates = self.db.pref("BalancesDontSubtractIns")?.as_deref() != Some("1");
        let mut entries: Vec<PayEntry> = data.procs.iter().map(PayEntry::from_proc).collect();
        for e in entries.iter_mut() {
            let PayKind::Proc(p) = &e.kind else { continue };
            let p = p.clone();
            let mine: Vec<&ClaimProc> = data.claim_procs.iter().filter(|c| c.proc_num == p.proc_num).collect();
            if mine.iter().all(|c| c.no_bill_ins) {
                e.amount_end = crate::appt_edit::quantity(&p) * p.proc_fee;
            } else {
                let (ins, port) = ins_pay_and_portion(&p, &mine, include_estimates);
                e.ins_pay_amt = ins;
                e.amount_end = port;
            }
            if p.proc_status == ProcStat::TP {
                e.amount_end -= p.discount_plan_amt;
                e.amount_end -= p.discount;
            }
        }
        entries.extend(data.adjustments.iter().map(PayEntry::from_adj));
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.parse().ok()).unwrap_or(1);
        let use_guar = version != 4;
        if !data.pay_plan_charges.is_empty() || !data.links.is_empty() {
            let fam_for_cap = fam.to_vec();
            cap_outside_family(&mut entries, &fam_for_cap, &data.pay_plan_charges, &data.links);
        }
        if !data.pay_plan_charges.is_empty() {
            let today = self.today();
            let faux = build_faux(&mut entries, &data.pay_plan_charges, today, &data.dyn_prod, &data.dyn_plans);
            entries.extend(faux);
        }
        self.distribute_ins_pay_plans(&mut entries, &data)?;
        crate::dotnet_sort::sort_by(&mut entries, entry_sort);
        let mut current: Vec<PaySplit> = data.splits.clone();
        let mut order: Vec<usize> = (0..current.len()).collect();
        order.sort_by(|&a, &b| (current[a].split_num > 0).cmp(&(current[b].split_num > 0)).then(current[a].date_pay.cmp(&current[b].date_pay)));
        let zzzfix = self.db.select::<ProcedureCode>("WHERE ProcCode = 'ZZZFIX'", ())?.first().map(|c| c.code_num);
        let offset_adjs = self.db.pref("AdjustmentsOffsetEachOther")?.as_deref() == Some("1");
        explicitly_link(&mut entries, &mut current, &order, zzzfix, offset_adjs, use_guar, ins_overpay);
        if !explicit_only {
            let mut historic: Vec<PaySplit> = current.clone();
            let hidden = self.hidden_unearned()?;
            let last = vec![false; entries.len()];
            implicitly_link(&mut entries, &mut historic, &mut data.ins_pay_as_total, &hidden, &last);
        }
        Ok(entries)
    }

    /// Payments.AllocationRequired: the payment is more than the patient's estimated balance (less outstanding
    /// insurance estimates unless BalancesDontSubtractIns).
    fn allocation_required(&mut self, pay_amt: f64, pat_num: i64) -> Result<bool> {
        let mut est = self.db.rows_text(&format!("SELECT EstBalance FROM patient WHERE PatNum = {pat_num}"))?.first().map_or(0.0, |r| r[0].as_str().parse().unwrap_or(0.0));
        if self.db.pref("BalancesDontSubtractIns")?.as_deref() != Some("1") {
            let ins = self.db.rows_text(&format!("SELECT SUM(InsPayEst)+SUM(Writeoff) FROM claimproc WHERE PatNum={pat_num} AND Status=0"))?;
            est -= ins.first().map_or(0.0, |r| r[0].as_str().parse().unwrap_or(0.0));
        }
        Ok(pay_amt > est)
    }

    /// Payments.Allocate: the current patient first, then the others in the query's order, each up to its balance;
    /// what is left goes to the current patient.
    fn allocate_family(&mut self, pay: &Payment) -> Result<Vec<PaySplit>> {
        let Some(guar) = self.db.rows_text(&format!("SELECT Guarantor FROM patient WHERE PatNum = {}", pay.pat_num))?.first().map(|r| r[0].as_str().to_string()) else {
            return Ok(vec![]);
        };
        let rows = self.db.rows_text(&format!(
            "SELECT patient.PatNum,EstBalance,PriProv,SUM(InsPayEst)+SUM(Writeoff) insEst_ FROM patient LEFT JOIN claimproc ON patient.PatNum=claimproc.PatNum AND Status=0 WHERE Guarantor = {guar} GROUP BY  patient.PatNum,EstBalance,PriProv"
        ))?;
        let subtract = self.db.pref("BalancesDontSubtractIns")?.as_deref() != Some("1");
        let num = |x: &cd_model::table::Val| -> f64 { x.as_str().parse().unwrap_or(0.0) };
        let mut pats: Vec<(i64, f64)> = vec![];
        for pass in 0..2 {
            for r in &rows {
                let pn: i64 = r[0].as_str().parse().unwrap_or(0);
                if (pn == pay.pat_num) != (pass == 0) {
                    continue;
                }
                let mut est = num(&r[1]);
                if subtract {
                    est -= num(&r[3]);
                }
                pats.push((pn, est));
            }
        }
        let mut remain = pay.pay_amt;
        let mut amts = vec![0.0; pats.len()];
        for (i, (_, est)) in pats.iter().enumerate() {
            if *est == 0.0 || *est < 0.0 {
                continue;
            }
            if remain < *est {
                amts[i] = remain;
                remain = 0.0;
                break;
            }
            amts[i] = *est;
            remain -= *est;
        }
        if !amts.is_empty() {
            amts[0] += remain;
        }
        let mut out = vec![];
        for (i, (pn, _)) in pats.iter().enumerate() {
            if amts[i] == 0.0 {
                continue;
            }
            let prov = self.pat_prov_num_full(*pn)?;
            out.push(PaySplit { pat_num: *pn, pay_num: pay.pay_num, date_pay: pay.pay_date, clinic_num: pay.clinic_num, prov_num: prov, split_amt: crate::dyn_plans::math_round2(amts[i]), ..Default::default() });
        }
        Ok(out)
    }

    /// Patients.GetProvNum: the primary provider, else the practice default, else the first provider.
    fn pat_prov_num_full(&mut self, pat_num: i64) -> Result<i64> {
        let p = self.pat_prov_num(pat_num)?;
        if p != 0 {
            return Ok(p);
        }
        Ok(self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.first().map_or(0, |x| x.prov_num))
    }

    /// PaymentEdit.GetLoadData's ListValidPayPlans: the patient's open plans as guarantor (by date), else the open
    /// plans of the family (or where the patient is the guarantor), insurance payment plans left out.
    fn valid_pay_plans(&mut self, f: &PaymentForm) -> Result<Vec<PayPlan>> {
        let pat = f.patient.pat_num;
        let mut plans = self.db.query::<PayPlan>("SELECT * FROM payplan WHERE Guarantor = ? AND PlanNum = 0 AND IsClosed = 0 ORDER BY payplandate", (pat,))?;
        if plans.is_empty() {
            let list = f.family.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            plans = self.db.query::<PayPlan>(&format!("SELECT * FROM payplan WHERE Guarantor={pat} OR PatNum IN({list})"), ())?.into_iter().filter(|p| !p.is_closed && p.plan_num == 0).collect();
        }
        Ok(plans)
    }

    /// The rows FormPayPlanSelect shows when Save asks ChoosePlan.
    pub fn payment_plan_choices(&mut self, f: &PaymentForm) -> Result<Vec<crate::pay_plan_select::PlanSelectRow>> {
        let plans = self.valid_pay_plans(f)?;
        self.pay_plan_select_rows(&plans)
    }

    /// AddOneSplit(true) with Don't Enforce: the whole amount to the patient's provider, attached to the payment plan
    /// FormPayPlanSelect picked when the patient has open ones (asked first; None attaches none). Ok(false): ask.
    fn add_one_split_dont_enforce(&mut self, f: &mut PaymentForm, amt: f64, answered: &[PayQuestion]) -> Result<bool> {
        let pat = f.patient.pat_num;
        let mut pay_plan_num = 0;
        if !self.valid_pay_plans(f)?.is_empty() {
            match answered.iter().find_map(|q| if let PayQuestion::PlanPicked(n) = q { Some(*n) } else { None }) {
                Some(n) => pay_plan_num = n,
                None => return Ok(false),
            }
        }
        let prov = self.pat_prov_num_full(pat)?;
        f.splits.push(PaySplit { pat_num: pat, pay_num: f.payment.pay_num, date_pay: f.payment.pay_date, prov_num: prov, clinic_num: f.payment.clinic_num, split_amt: amt, pay_plan_num, ..Default::default() });
        f.payment.pay_amt = amt;
        Ok(true)
    }

}

/// ClaimProcs.GetInsPay and GetPatPortion for one procedure (its claimprocs passed in).
fn ins_pay_and_portion(p: &Procedure, cps: &[&ClaimProc], include_estimates: bool) -> (f64, f64) {
    let filtered: Vec<&&ClaimProc> = cps.iter().filter(|c| c.status != ClaimProcStatus::Preauth).collect();
    let ins_of = |list: &[&&ClaimProc]| -> f64 {
        let mut ins = 0.0;
        if include_estimates {
            for c in list.iter().filter(|c| matches!(c.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist)) {
                let wo = if c.write_off_est_override != -1.0 { c.write_off_est_override } else if c.write_off_est != -1.0 { c.write_off_est } else { 0.0 };
                ins += c.ins_pay_est + wo;
            }
        }
        for c in list.iter().filter(|c| matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim)) {
            ins += c.ins_pay_amt + c.write_off;
        }
        ins
    };
    let all: Vec<&&ClaimProc> = cps.iter().collect();
    let ins_all = ins_of(&all);
    let port = crate::format::round_money(crate::appt_edit::quantity(p) * p.proc_fee - ins_of(&filtered));
    (ins_all, port)
}

/// CreatePaySplitHelper, with payment plan splits on the guarantor (PayPlansVersion other than NoCharges).
pub fn split_for_entry_v(e: &PayEntry, amt: f64, date: NaiveDate, pay_num: i64, use_guar: bool) -> PaySplit {
    let (proc_num, adj_num) = match e.kind {
        PayKind::Adj(_) => (0, e.adj_num),
        PayKind::Proc(_) => (e.proc_num, 0),
        PayKind::Faux(_) if e.pay_plan_debit_type == PayPlanDebitTypes::Interest => (0, 0),
        PayKind::Faux(_) => (e.proc_num, e.adj_num),
    };
    let pat_num = match e.faux() {
        Some(f) if use_guar => f.guarantor,
        _ => e.pat_num,
    };
    PaySplit {
        adj_num,
        proc_num,
        clinic_num: e.clinic_num,
        date_pay: date,
        pat_num,
        pay_plan_charge_num: e.pay_plan_charge_num,
        pay_plan_debit_type: e.pay_plan_debit_type,
        pay_plan_num: e.pay_plan_num,
        pay_num,
        prov_num: e.prov_num,
        split_amt: amt,
        ..Default::default()
    }
}

/// CreatePaySplitHelper for a procedure or adjustment.
pub fn split_for_entry(e: &PayEntry, amt: f64, date: NaiveDate, pay_num: i64) -> PaySplit {
    split_for_entry_v(e, amt, date, pay_num, true)
}

/// PaymentEdit.GetFauxEntriesForPayPlans for patient payment plans: the plans' credits tied to their procedures, then the
/// debits allocated to the credits (AllocatePatientPayPlanDebitsToCredits). Returns the allocated debits.
fn build_faux(entries: &mut [PayEntry], charges: &[PayPlanCharge], today: NaiveDate, dyn_prod: &[crate::dyn_plans::ProdEntry], dyn_plans: &[(i64, DynamicPayPlanTPOptions)]) -> Vec<PayEntry> {
    let n0 = entries.len();
    let mut list: Vec<PayEntry> = vec![];
    for c in charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit) {
        let mut f = PayEntry::from_charge(c, true);
        if c.proc_num > 0 {
            if let Some(pi) = (0..n0).find(|&i| entries[i].proc_num > 0 && entries[i].proc_num == c.proc_num) {
                link_positive_adjustments(entries, pi);
                f.pat_num = entries[pi].pat_num;
                f.prov_num = entries[pi].prov_num;
                f.clinic_num = entries[pi].clinic_num;
                if let Some(x) = f.faux_mut() {
                    x.proc_entry = Some(pi);
                }
            }
        }
        list.push(f);
    }
    // Dynamic payment plan credits: the production linked to the plan.
    for e in dyn_prod.iter().filter(|e| e.link_type == PayPlanLinkType::Procedure || e.link_type == PayPlanLinkType::Adjustment) {
        let amt = if e.amount_override.abs() < EPS { e.amount_original } else { e.amount_override };
        let is_adj = e.link_type == PayPlanLinkType::Adjustment;
        let mut f = PayEntry {
            date: e.production_date,
            pri_key: e.pri_key,
            pat_num: e.pat_num,
            prov_num: e.prov_num,
            clinic_num: e.clinic_num,
            proc_num: if is_adj { 0 } else { e.pri_key },
            adj_num: if is_adj { e.pri_key } else { 0 },
            amount_original: amt,
            amount_available: amt,
            amount_end: amt,
            ins_pay_amt: 0.0,
            adjusted_amt: 0.0,
            income_amt: 0.0,
            pay_plan_num: e.link.pay_plan_num,
            pay_plan_charge_num: 0,
            pay_plan_debit_type: PayPlanDebitTypes::Unknown,
            principal_applied: 0.0,
            splits: vec![],
            warning: String::new(),
            kind: PayKind::Faux(Box::new(Faux { guarantor: 0, charge_type: PayPlanChargeType::Credit, is_adjustment: is_adj, principal: amt, principal_adjusted: amt, interest: 0.0, proc_entry: None, proc: None, is_offset: false })),
        };
        if is_adj {
            let Some(ai) = (0..n0).find(|&i| entries[i].is_adj() && entries[i].adj_num > 0 && entries[i].adj_num == e.pri_key) else { continue };
            if f.amount_end > EPS {
                entries[ai].amount_end -= entries[ai].amount_end.min(f.amount_end);
            } else if f.amount_end < -EPS {
                entries[ai].amount_end -= entries[ai].amount_end.max(f.amount_end);
            }
        } else {
            let Some(pi) = (0..n0).find(|&i| entries[i].proc_num > 0 && entries[i].proc_num == e.pri_key) else { continue };
            link_positive_adjustments(entries, pi);
            if let Some(x) = f.faux_mut() {
                x.proc_entry = Some(pi);
            }
            if f.amount_end > EPS {
                entries[pi].amount_end -= entries[pi].amount_end.min(f.amount_end);
            }
        }
        list.push(f);
    }
    for c in charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit) {
        if c.principal.abs() > EPS {
            list.push(PayEntry::from_charge(c, true));
        }
        if c.interest.abs() > EPS {
            list.push(PayEntry::from_charge(c, false));
        }
    }
    // Offsetting debits take value from the debits for the same production.
    let offsets: Vec<usize> = (0..list.len()).filter(|&i| list[i].faux().is_some_and(|f| f.is_offset)).collect();
    for o in offsets {
        let (adj, ct, pn, an, plan) = { let f = list[o].faux().unwrap(); (f.is_adjustment, f.charge_type, list[o].proc_num, list[o].adj_num, list[o].pay_plan_num) };
        let related: Vec<usize> = (0..list.len())
            .filter(|&j| list[j].faux().is_some_and(|f| !f.is_offset && f.is_adjustment == adj && f.charge_type == ct) && list[j].proc_num == pn && list[j].adj_num == an && list[j].pay_plan_num == plan)
            .collect();
        for j in related {
            if list[o].amount_end >= 0.0 {
                break;
            }
            if list[j].amount_end <= 0.0 {
                continue;
            }
            let amt = list[o].amount_end.abs().min(list[j].amount_end.abs());
            list[o].amount_end += amt;
            list[j].amount_end -= amt;
        }
    }
    let mut allocated = vec![];
    for (_, group) in group_by((0..list.len()).map(|i| (i, list[i].pay_plan_num))) {
        let credits: Vec<usize> = group.iter().copied().filter(|&i| list[i].faux().unwrap().charge_type == PayPlanChargeType::Credit).collect();
        let debits: Vec<usize> = group.iter().copied().filter(|&i| list[i].faux().unwrap().charge_type == PayPlanChargeType::Debit).collect();
        let plan_num = list[group[0]].pay_plan_num;
        match dyn_plans.iter().find(|(n, _)| *n == plan_num) {
            Some((_, opt)) => allocated.extend(allocate_dynamic_plan(entries, &mut list, &credits, &debits, *opt)),
            None => allocated.extend(allocate_patient_plan(entries, &mut list, &credits, &debits)),
        }
    }
    for a in allocated.iter_mut() {
        if a.date > today {
            a.amount_end = 0.0;
        }
        // Keep the procedure itself for later (TP checks, descriptions); indices change when the list is sorted.
        let pi = a.faux().and_then(|f| f.proc_entry);
        if let Some(pi) = pi {
            let proc = match &entries[pi].kind {
                PayKind::Proc(p) => Some(p.clone()),
                _ => None,
            };
            if let Some(f) = a.faux_mut() {
                f.proc = proc;
            }
        }
    }
    allocated
}

/// AllocateDynamicPayPlanDebitsToCredits: a dynamic plan's charges go to the production they name.
fn allocate_dynamic_plan(entries: &mut [PayEntry], list: &mut [PayEntry], credits: &[usize], debits: &[usize], opt: DynamicPayPlanTPOptions) -> Vec<PayEntry> {
    let mut out = vec![];
    let credits: Vec<usize> = credits
        .iter()
        .copied()
        .filter(|&c| {
            if opt == DynamicPayPlanTPOptions::TreatAsComplete {
                return true;
            }
            match list[c].faux().and_then(|f| f.proc_entry) {
                Some(pi) => !matches!(&entries[pi].kind, PayKind::Proc(p) if p.proc_status == ProcStat::TP),
                None => true,
            }
        })
        .collect();
    let is_adj = |l: &[PayEntry], i: usize| l[i].faux().is_some_and(|f| f.is_adjustment);
    // Adjustments.
    let adj_credits: Vec<usize> = credits.iter().copied().filter(|&c| is_adj(list, c)).collect();
    let pos_adj_debits: Vec<usize> = debits.iter().copied().filter(|&d| is_adj(list, d) && list[d].amount_end > EPS).collect();
    for &c in &adj_credits {
        let mine: Vec<usize> = pos_adj_debits.iter().copied().filter(|&d| list[d].adj_num == list[c].adj_num).collect();
        for d in mine {
            if list[c].amount_end <= EPS {
                break;
            }
            if list[d].amount_end <= EPS {
                continue;
            }
            let amt = list[c].amount_end.min(list[d].amount_end);
            list[d].amount_end -= amt;
            list[c].amount_end -= amt;
            if let Some(f) = list[c].faux_mut() {
                f.principal_adjusted -= amt;
            }
            out.push(allocated_debit(amt, &list[c], &list[d]));
        }
    }
    // Procedures.
    let proc_credits: Vec<usize> = credits.iter().copied().filter(|&c| !is_adj(list, c)).collect();
    let pos_proc_debits: Vec<usize> = debits.iter().copied().filter(|&d| !is_adj(list, d) && list[d].amount_end > EPS).collect();
    for &c in &proc_credits {
        let mine: Vec<usize> = pos_proc_debits.iter().copied().filter(|&d| list[d].proc_num == list[c].proc_num).collect();
        for d in mine {
            if list[c].faux().map_or(0.0, |f| f.principal_adjusted) <= EPS {
                break;
            }
            if list[d].amount_end <= EPS {
                continue;
            }
            let amt = list[c].faux().unwrap().principal_adjusted.min(list[d].amount_end);
            list[d].amount_end -= amt;
            list[c].amount_end -= amt;
            if let Some(f) = list[c].faux_mut() {
                f.principal_adjusted -= amt;
            }
            out.push(allocated_debit(amt, &list[c], &list[d]));
        }
    }
    // What is left of the debits.
    let remaining: Vec<usize> = debits.iter().copied().filter(|&d| list[d].faux().is_some_and(|f| f.is_offset) || list[d].amount_end > EPS).collect();
    for d in remaining {
        if list[d].faux().is_some_and(|f| f.interest > EPS) {
            out.push(list[d].clone());
            continue;
        }
        if list[d].faux().is_some_and(|f| f.is_offset) {
            out.push(list[d].clone());
            continue;
        }
        let mut added = false;
        let rem_credits: Vec<usize> = credits.iter().copied().filter(|&c| (list[c].amount_end - list[c].faux().unwrap().principal_adjusted).abs() > EPS).collect();
        for c in rem_credits {
            if list[c].faux().unwrap().principal_adjusted <= EPS {
                break;
            }
            if list[d].amount_end <= EPS {
                continue;
            }
            let amt = list[c].faux().unwrap().principal_adjusted.min(list[d].amount_end);
            list[d].amount_end -= amt;
            list[c].amount_end -= amt;
            if let Some(f) = list[c].faux_mut() {
                f.principal_adjusted -= amt;
            }
            out.push(allocated_debit(amt, &list[c], &list[d]));
            added = true;
        }
        if added && list[d].amount_end <= EPS {
            continue;
        }
        out.push(list[d].clone());
    }
    out
}

/// ExplicitlyLinkPositiveAdjustmentsToProcedure.
fn link_positive_adjustments(entries: &mut [PayEntry], pi: usize) {
    if !entries[pi].is_proc() {
        return;
    }
    let adjs: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].is_adj() && gt_zero(entries[i].amount_end) && entries[i].proc_num == entries[pi].proc_num && entries[i].pat_num == entries[pi].pat_num && entries[i].prov_num == entries[pi].prov_num && entries[i].clinic_num == entries[pi].clinic_num)
        .collect();
    for a in adjs {
        entries[pi].amount_end += entries[a].amount_end;
        entries[a].amount_end = 0.0;
    }
}

/// GetAllocatedDebit.
fn allocated_debit(amt: f64, credit: &PayEntry, debit: &PayEntry) -> PayEntry {
    let mut d = debit.clone();
    let (proc_entry, is_adjustment) = credit.faux().map_or((None, false), |f| (f.proc_entry, f.is_adjustment));
    d.amount_end = amt;
    d.prov_num = credit.prov_num;
    d.clinic_num = credit.clinic_num;
    d.adj_num = credit.adj_num;
    d.proc_num = credit.proc_num;
    if let Some(f) = d.faux_mut() {
        f.proc_entry = proc_entry;
        f.principal_adjusted = amt;
        f.is_adjustment = is_adjustment;
    }
    d
}

/// AllocatePatientPayPlanDebitsToCredits.
fn allocate_patient_plan(entries: &mut [PayEntry], list: &mut [PayEntry], credits: &[usize], debits: &[usize]) -> Vec<PayEntry> {
    let mut out = vec![];
    let fx = |list: &[PayEntry], i: usize| list[i].faux().unwrap().clone();
    // Procedure credits take value from their procedures.
    let proc_credits: Vec<usize> = credits.iter().copied().filter(|&i| { let f = fx(list, i); f.proc_entry.is_some() && !f.is_adjustment && gt_zero(list[i].amount_end) }).collect();
    for &i in &proc_credits {
        let pi = fx(list, i).proc_entry.unwrap();
        let for_proc = entries[pi].amount_end + entries[pi].ins_pay_amt;
        let take = for_proc.min(list[i].amount_end);
        list[i].amount_end -= take;
        entries[pi].amount_end -= take;
        entries[pi].principal_applied += take;
    }
    // Adjustment credits on procedures give value back to them.
    let proc_adj_credits: Vec<usize> = credits.iter().copied().filter(|&i| { let f = fx(list, i); f.proc_entry.is_some() && f.is_adjustment }).collect();
    for &i in &proc_adj_credits {
        let pi = fx(list, i).proc_entry;
        let for_proc: Vec<usize> = proc_credits.iter().copied().filter(|&j| fx(list, j).proc_entry == pi).collect();
        for j in for_proc {
            if list[i].amount_end >= -EPS {
                break;
            }
            let pa = fx(list, j).principal_adjusted;
            if pa <= EPS {
                continue;
            }
            let amt = pa.min(list[i].amount_end.abs());
            list[i].amount_end += amt;
            list[j].faux_mut().unwrap().principal_adjusted -= amt;
            let pj = fx(list, j).proc_entry.unwrap();
            entries[pj].amount_end += amt;
            entries[pj].principal_applied -= amt;
        }
    }
    // Remaining adjustment credits.
    let adj_credits: Vec<usize> = credits.iter().copied().filter(|&i| fx(list, i).is_adjustment && lt_zero(list[i].amount_end)).collect();
    for &i in &adj_credits {
        let non_proc: Vec<usize> = credits.iter().copied().filter(|&j| { let f = fx(list, j); !f.is_adjustment && f.proc_entry.is_none() && gt_zero(f.principal_adjusted) }).collect();
        for j in non_proc {
            if list[i].amount_end >= -EPS {
                break;
            }
            let pa = fx(list, j).principal_adjusted;
            if pa <= EPS {
                continue;
            }
            let amt = pa.min(list[i].amount_end.abs());
            list[j].faux_mut().unwrap().principal_adjusted -= amt;
            list[i].amount_end += amt;
        }
        if list[i].amount_end >= -EPS {
            continue;
        }
        let rest: Vec<usize> = credits.iter().copied().filter(|&j| { let f = fx(list, j); !f.is_adjustment && f.proc_entry.is_some() && gt_zero(f.principal_adjusted) }).collect();
        for j in rest {
            if list[i].amount_end >= -EPS {
                break;
            }
            let pa = fx(list, j).principal_adjusted;
            if pa <= EPS {
                continue;
            }
            let amt = pa.min(list[i].amount_end.abs());
            list[i].amount_end += amt;
            list[j].faux_mut().unwrap().principal_adjusted -= amt;
            let pj = fx(list, j).proc_entry.unwrap();
            entries[pj].amount_end += amt;
            entries[pj].principal_applied -= amt;
        }
    }
    for &i in credits {
        list[i].amount_end = 0.0;
    }
    // Debits.
    let mut total: f64 = debits.iter().map(|&i| list[i].amount_end).sum();
    for &d in debits {
        let f = fx(list, d);
        if f.is_adjustment {
            list[d].amount_end = 0.0;
            out.push(list[d].clone());
            continue;
        }
        if gt_zero(f.interest) {
            out.push(list[d].clone());
            continue;
        }
        let mut added = false;
        let mut avail = total.min(list[d].amount_end);
        if avail < -EPS {
            avail = 0.0;
        }
        let open: Vec<usize> = credits.iter().copied().filter(|&j| { let c = fx(list, j); !c.is_adjustment && c.principal_adjusted - list[j].amount_end > EPS }).collect();
        for j in open {
            if avail <= EPS {
                break;
            }
            let can = (fx(list, j).principal_adjusted - list[j].amount_end).min(avail);
            if can <= EPS {
                continue;
            }
            let amt = can.min(total);
            list[j].amount_end += amt;
            total -= amt;
            avail -= amt;
            list[d].amount_end -= amt;
            let mut a = allocated_debit(amt, &list[j], &list[d]);
            let cf = fx(list, j);
            let credit_tp = cf.proc_entry.is_some_and(|pi| matches!(&entries[pi].kind, PayKind::Proc(p) if p.proc_status == ProcStat::TP));
            if (cf.proc_entry.is_none() && list[j].proc_num > 0) || credit_tp {
                a.proc_num = 0;
                a.pat_num = list[d].pat_num;
                a.prov_num = list[d].prov_num;
                a.clinic_num = list[d].clinic_num;
            }
            out.push(a);
            added = true;
        }
        if added && avail <= EPS {
            continue;
        }
        if credits.is_empty() {
            total -= avail;
            list[d].amount_end = avail;
            out.push(list[d].clone());
        } else {
            total -= avail;
            list[d].amount_end -= avail;
            let first = credits[0];
            list[first].amount_end += avail;
            out.push(allocated_debit(avail, &list[first], &list[d]));
        }
    }
    out
}

/// ExplicitlyLinkCredits (no payment plan entries). `splits` are the current and historic splits, visited in `order`.
pub(crate) fn explicitly_link(entries: &mut [PayEntry], splits: &mut [PaySplit], order: &[usize], zzzfix: Option<i64>, offset_adjs: bool, use_guar: bool, ins_overpay: bool) {
    let n = entries.len();
    // Adjustments attached to a procedure of the same patient, provider and clinic.
    for p in 0..n {
        if !entries[p].is_proc() {
            continue;
        }
        let adjs: Vec<usize> = (0..n)
            .filter(|&a| entries[a].is_adj() && entries[a].proc_num == entries[p].proc_num && entries[a].pat_num == entries[p].pat_num && entries[a].prov_num == entries[p].prov_num && entries[a].clinic_num == entries[p].clinic_num)
            .collect();
        if adjs.is_empty() {
            continue;
        }
        let sum: f64 = adjs.iter().map(|&a| entries[a].amount_end).sum();
        entries[p].adjusted_amt = sum;
        entries[p].amount_end += sum;
        for a in adjs {
            entries[a].amount_end = 0.0;
        }
    }
    let neg: Vec<usize> = (0..n).filter(|&i| entries[i].is_adj() && entries[i].proc_num > 0 && lt_zero(entries[i].amount_end)).collect();
    let pos: Vec<usize> = (0..n).filter(|&i| entries[i].is_adj() && entries[i].proc_num > 0 && gt_zero(entries[i].amount_end)).collect();
    for &ni in &neg {
        let mut group = vec![ni];
        group.extend(pos.iter().copied().filter(|&p| entries[p].proc_num == entries[ni].proc_num && entries[p].pat_num == entries[ni].pat_num && entries[p].prov_num == entries[ni].prov_num && entries[p].clinic_num == entries[ni].clinic_num));
        balance(entries, &group);
    }
    // Splits grouped by patient, provider and clinic.
    let nonzero = order.iter().copied().filter(|&i| splits[i].split_amt.abs() > EPS).map(|i| (i, (splits[i].pat_num, splits[i].prov_num, splits[i].clinic_num)));
    for ((pat, prov, clinic), group) in group_by(nonzero) {
        let matching: Vec<usize> = (0..n).filter(|&i| entries[i].pat_num == pat && entries[i].prov_num == prov && entries[i].clinic_num == clinic).collect();
        let procs: Vec<usize> = matching.iter().copied().filter(|&i| entries[i].is_proc()).collect();
        for e in procs {
            let mine: Vec<usize> = group.iter().copied().filter(|&s| splits[s].proc_num == entries[e].proc_num && splits[s].pay_plan_num == 0).collect();
            for s in mine {
                let amt = splits[s].split_amt;
                entries[e].amount_end -= amt;
                entries[e].splits.push(splits[s].clone());
                splits[s].split_amt -= amt;
            }
        }
        // Payment plan charges (FauxAccountEntry): by guarantor unless the plans don't make charges.
        let plan_entries: Vec<usize> = (0..n)
            .filter(|&i| entries[i].prov_num == prov && entries[i].clinic_num == clinic && entries[i].faux().is_some_and(|f| if use_guar { f.guarantor == pat } else { entries[i].pat_num == pat }))
            .collect();
        let negatives: Vec<usize> = group.iter().copied().filter(|&s| lt_zero(splits[s].split_amt) && splits[s].unearned_type == 0 && splits[s].pay_plan_num > 0).collect();
        for &ng in &negatives {
            if splits[ng].split_amt >= -EPS {
                continue;
            }
            let mut pos: Vec<usize> = group
                .iter()
                .copied()
                .filter(|&s| gt_zero(splits[s].split_amt) && splits[s].unearned_type == splits[ng].unearned_type && splits[s].pay_plan_num == splits[ng].pay_plan_num && splits[s].adj_num == splits[ng].adj_num && splits[s].proc_num == splits[ng].proc_num)
                .collect();
            let neg = splits[ng].clone();
            pos.sort_by(|&a, &b| {
                let (x, y) = (&splits[a], &splits[b]);
                (y.pay_plan_charge_num == neg.pay_plan_charge_num)
                    .cmp(&(x.pay_plan_charge_num == neg.pay_plan_charge_num))
                    .then((y.pay_plan_debit_type == neg.pay_plan_debit_type).cmp(&(x.pay_plan_debit_type == neg.pay_plan_debit_type)))
                    .then((y.pay_plan_debit_type == PayPlanDebitTypes::Principal).cmp(&(x.pay_plan_debit_type == PayPlanDebitTypes::Principal)))
                    .then(y.date_pay.cmp(&x.date_pay))
                    .then(((y.split_amt.abs() - neg.split_amt.abs()).abs() <= EPS).cmp(&((x.split_amt.abs() - neg.split_amt.abs()).abs() <= EPS)))
            });
            for ps in pos {
                if splits[ps].split_amt <= EPS {
                    break;
                }
                if splits[ng].split_amt >= -EPS {
                    continue;
                }
                let amt = splits[ng].split_amt.abs().min(splits[ps].split_amt);
                splits[ng].split_amt += amt;
                splits[ps].split_amt -= amt;
            }
        }
        for &e in &plan_entries {
            let (pn, an) = (entries[e].proc_num, entries[e].adj_num);
            let mut mine: Vec<usize> = group
                .iter()
                .copied()
                .filter(|&s| gt_zero(splits[s].split_amt) && splits[s].unearned_type == 0 && splits[s].pay_plan_num == entries[e].pay_plan_num && splits[s].pay_plan_charge_num == entries[e].pay_plan_charge_num)
                .collect();
            mine.sort_by_key(|&s| !(splits[s].proc_num == pn && splits[s].adj_num == an));
            for sidx in mine {
                let sp = &splits[sidx];
                if ((sp.proc_num > 0 || sp.adj_num > 0) && (sp.proc_num != pn || sp.adj_num != an)) || (sp.proc_num == 0 && sp.adj_num == 0 && (sp.proc_num != pn || sp.adj_num != an)) {
                    continue;
                }
                let amt = splits[sidx].split_amt.min(entries[e].amount_end);
                entries[e].amount_end -= amt;
                entries[e].splits.push(splits[sidx].clone());
                splits[sidx].split_amt -= amt;
            }
        }
        let still: Vec<usize> = plan_entries.iter().copied().filter(|&e| gt_zero(entries[e].amount_end)).collect();
        for e in still {
            let (pn, an) = (entries[e].proc_num, entries[e].adj_num);
            let mine: Vec<usize> = group.iter().copied().filter(|&s| gt_zero(splits[s].split_amt) && splits[s].unearned_type == 0 && splits[s].pay_plan_num == entries[e].pay_plan_num).collect();
            for sidx in mine {
                let amt = splits[sidx].split_amt.min(entries[e].amount_end);
                if amt.abs() <= EPS {
                    break;
                }
                let sp = &splits[sidx];
                if (sp.proc_num > 0 || sp.adj_num > 0) && (sp.proc_num != pn || sp.adj_num != an) {
                    continue;
                }
                entries[e].amount_end -= amt;
                entries[e].splits.push(splits[sidx].clone());
                splits[sidx].split_amt -= amt;
            }
        }
        // Adjustments: splits on the adjustment, or on its procedure.
        let live: Vec<usize> = group.iter().copied().filter(|&s| splits[s].pay_plan_num == 0 && splits[s].split_amt.abs() > EPS).collect();
        let by_adj = group_by(live.iter().copied().filter(|&s| splits[s].adj_num > 0).map(|s| (s, splits[s].adj_num)));
        let by_proc = group_by(live.iter().copied().filter(|&s| splits[s].proc_num > 0).map(|s| (s, splits[s].proc_num)));
        let adjs: Vec<usize> = matching.iter().copied().filter(|&i| entries[i].is_adj()).collect();
        for e in adjs {
            let mut list: Vec<usize> = vec![];
            if let Some((_, v)) = by_adj.iter().find(|(k, _)| *k == entries[e].adj_num) {
                list.extend(v);
            }
            if let Some((_, v)) = by_proc.iter().find(|(k, _)| *k == entries[e].proc_num) {
                list.extend(v);
            }
            let mut seen = vec![];
            for s in list {
                if seen.contains(&s) {
                    continue;
                }
                seen.push(s);
                let amt = splits[s].split_amt;
                entries[e].amount_end -= amt;
                entries[e].splits.push(splits[s].clone());
                splits[s].split_amt -= amt;
            }
        }
    }
    // Insurance overpayments: only the patient's own payments may be moved around (unless the caller keeps the whole
    // overpayment in AmountEnd: hasInsOverpay).
    for e in 0..n {
        if ins_overpay {
            break;
        }
        let PayKind::Proc(p) = &entries[e].kind else { continue };
        if entries[e].ins_pay_amt <= 0.0 || Some(p.code_num) == zzzfix {
            continue;
        }
        let after_ins = crate::appt_edit::quantity(p) * p.proc_fee + entries[e].adjusted_amt - entries[e].principal_applied - entries[e].ins_pay_amt;
        if after_ins >= 0.0 {
            continue;
        }
        if entries[e].amount_end >= 0.0 || entries[e].amount_end + after_ins >= 0.0 {
            continue;
        }
        let paid: f64 = entries[e].splits.iter().map(|s| s.split_amt).sum();
        let over = entries[e].amount_end.abs();
        let movable = paid.min(over);
        entries[e].warning = format!("ProcNum #{} for PatNum #{} has ignored insurance overpayment: {:.2}", entries[e].proc_num, entries[e].pat_num, over - movable);
        entries[e].amount_end = -movable;
    }
    if offset_adjs {
        let un: Vec<usize> = (0..n).filter(|&i| entries[i].is_adj() && entries[i].adj_num > 0 && entries[i].proc_num == 0).collect();
        let pos: Vec<usize> = un.iter().copied().filter(|&i| gt_zero(entries[i].amount_end)).collect();
        let neg: Vec<usize> = un.iter().copied().filter(|&i| lt_zero(entries[i].amount_end)).collect();
        for &p in &pos {
            for &q in &neg {
                if le_zero(entries[p].amount_end) {
                    continue;
                }
                if entries[p].prov_num != entries[q].prov_num || entries[p].pat_num != entries[q].pat_num || entries[p].clinic_num != entries[q].clinic_num {
                    continue;
                }
                let amt = entries[p].amount_end.abs().min(entries[q].amount_end.abs());
                entries[p].amount_end -= amt;
                entries[q].amount_end += amt;
            }
        }
    }
}

/// BalancePaymentPlanSplits: negative and positive splits on the same payment plan offset each other.
fn balance_plan_splits(splits: &mut [PaySplit]) {
    for (_, group) in group_by((0..splits.len()).filter(|&i| splits[i].pay_plan_num > 0).map(|i| (i, splits[i].pay_plan_num))) {
        let order_key = |s: &PaySplit| (s.pay_plan_debit_type == PayPlanDebitTypes::Unknown, s.pay_plan_debit_type == PayPlanDebitTypes::Principal, s.pay_plan_debit_type == PayPlanDebitTypes::Interest);
        let mut pos: Vec<usize> = group.iter().copied().filter(|&i| gt_zero(splits[i].split_amt)).collect();
        let mut neg: Vec<usize> = group.iter().copied().filter(|&i| lt_zero(splits[i].split_amt)).collect();
        // Three chained OrderBy calls: the last one wins, with the earlier ones breaking its ties (stable sorts).
        pos.sort_by_key(|&i| order_key(&splits[i]));
        neg.sort_by_key(|&i| order_key(&splits[i]));
        for &p in &pos {
            if le_zero(splits[p].split_amt) {
                continue;
            }
            for &q in &neg {
                if le_zero(splits[p].split_amt) {
                    break;
                }
                if splits[q].split_amt >= -EPS {
                    continue;
                }
                let amt = splits[p].split_amt.abs().min(splits[q].split_amt.abs());
                splits[p].split_amt -= amt;
                splits[q].split_amt += amt;
            }
        }
    }
}

/// ImplicitlyLinkCredits: unattached money applied layer by layer, most specific bucket first.
fn implicitly_link(entries: &mut [PayEntry], historic: &mut [PaySplit], totals: &mut [PayAsTotal], hidden: &[i64], last: &[bool]) {
    let mut charges: Vec<usize> = (0..entries.len()).filter(|&i| !entries[i].is_tp() && !entries[i].is_faux_on_tp()).collect();
    // The entries to be paid first go to the end, so unattached money prefers the others.
    if last.iter().any(|x| *x) {
        charges.sort_by_key(|&i| last[i]);
    }
    let mut splits: Vec<PaySplit> = historic.to_vec();
    balance_plan_splits(&mut splits);
    type Key = (i64, i64, i64);
    let layers: [fn(i64, i64, i64) -> Key; 8] = [
        |p, a, c| (p, a, c),
        |p, a, _| (p, a, -1),
        |p, _, c| (p, -1, c),
        |_, a, c| (-1, a, c),
        |p, _, _| (p, -1, -1),
        |_, a, _| (-1, a, -1),
        |_, _, c| (-1, -1, c),
        |_, _, _| (-1, -1, -1),
    ];
    for key in layers {
        let buckets = group_by(charges.iter().map(|&i| (i, key(entries[i].prov_num, entries[i].pat_num, entries[i].clinic_num))));
        for (k, bucket) in buckets {
            let t: Vec<usize> = (0..totals.len()).filter(|&i| key(totals[i].prov_num, totals[i].pat_num, totals[i].clinic_num) == k).collect();
            let s: Vec<usize> = (0..splits.len()).filter(|&i| key(splits[i].prov_num, splits[i].pat_num, splits[i].clinic_num) == k).collect();
            process_bucket(entries, &bucket, &mut splits, &s, totals, &t, hidden);
        }
    }
    balance(entries, &charges);
}

fn process_bucket(entries: &mut [PayEntry], bucket: &[usize], splits: &mut [PaySplit], sidx: &[usize], totals: &mut [PayAsTotal], tidx: &[usize], hidden: &[i64]) {
    for &t in tidx {
        if totals[t].summed == 0.0 {
            continue;
        }
        for &e in bucket {
            if totals[t].summed == 0.0 {
                break;
            }
            if entries[e].amount_end == 0.0 || entries[e].faux().is_some() {
                continue;
            }
            let amt = entries[e].amount_end.min(totals[t].summed);
            entries[e].amount_end -= amt;
            totals[t].summed -= amt;
        }
    }
    let linkable: Vec<usize> = sidx.iter().copied().filter(|&s| !hidden.contains(&splits[s].unearned_type)).collect();
    let pos: Vec<usize> = linkable.iter().copied().filter(|&s| gt_zero(splits[s].split_amt)).collect();
    let neg: Vec<usize> = linkable.iter().copied().filter(|&s| lt_zero(splits[s].split_amt)).collect();
    for &p in pos.iter().filter(|&&s| splits[s].pay_plan_num > 0).collect::<Vec<_>>() {
        let plan_entries: Vec<usize> = bucket.iter().copied().filter(|&e| entries[e].pay_plan_num == splits[p].pay_plan_num).collect();
        for e in plan_entries {
            if splits[p].split_amt.abs() <= EPS {
                break;
            }
            if entries[e].amount_end.abs() <= EPS || entries[e].is_tp() {
                continue;
            }
            let amt = entries[e].amount_end.min(splits[p].split_amt);
            entries[e].amount_end -= amt;
            splits[p].split_amt -= amt;
        }
    }
    let pos_np: Vec<usize> = pos.iter().copied().filter(|&s| splits[s].pay_plan_num == 0).collect();
    let neg_np: Vec<usize> = neg.iter().copied().filter(|&s| splits[s].pay_plan_num == 0).collect();
    for &p in &pos_np {
        if le_zero(splits[p].split_amt) {
            continue;
        }
        for &q in &neg_np {
            if le_zero(splits[p].split_amt) {
                break;
            }
            if !lt_zero(splits[q].split_amt) {
                continue;
            }
            let amt = splits[p].split_amt.abs().min(splits[q].split_amt.abs());
            splits[p].split_amt -= amt;
            splits[q].split_amt += amt;
        }
    }
    for &p in &pos {
        if le_zero(splits[p].split_amt) {
            continue;
        }
        for &e in bucket {
            if le_zero(splits[p].split_amt) {
                break;
            }
            if le_zero(entries[e].amount_end) || entries[e].is_tp() {
                continue;
            }
            let amt = entries[e].amount_end.min(splits[p].split_amt);
            entries[e].amount_end -= amt;
            splits[p].split_amt -= amt;
        }
    }
    let neg_adjs: Vec<usize> = bucket.iter().copied().filter(|&e| entries[e].is_adj() && entries[e].proc_num == 0 && lt_zero(entries[e].amount_end)).collect();
    for &q in &neg_np {
        if !lt_zero(splits[q].split_amt) {
            continue;
        }
        for &e in &neg_adjs {
            if !lt_zero(splits[q].split_amt) {
                break;
            }
            if !lt_zero(entries[e].amount_end) {
                continue;
            }
            let amt = entries[e].amount_end.max(splits[q].split_amt);
            entries[e].amount_end -= amt;
            splits[q].split_amt -= amt;
        }
    }
    let mut group: Vec<usize> = bucket.iter().copied().filter(|&e| entries[e].is_adj() && entries[e].proc_num == 0 && lt_zero(entries[e].amount_end)).collect();
    group.extend(bucket.iter().copied().filter(|&e| entries[e].is_proc() && gt_zero(entries[e].amount_end)));
    balance(entries, &group);
    // Payment plan adjustments take value from the plan's other charges.
    let neg_plan_adjs = group_by(bucket.iter().copied().filter(|&e| entries[e].faux().is_some_and(|f| f.is_adjustment) && lt_zero(entries[e].amount_end)).map(|e| (e, entries[e].pay_plan_num)));
    for (plan, negs) in neg_plan_adjs {
        let mut g = negs.clone();
        g.extend(bucket.iter().copied().filter(|&e| entries[e].faux().is_some() && gt_zero(entries[e].amount_end) && entries[e].pay_plan_num == plan));
        balance(entries, &g);
    }
    let _ = is_zero;
}

/// What the payment window works with after PaymentEdit.Init.
#[derive(Clone, Debug)]
pub struct PaymentInit {
    pub family: Vec<i64>,
    pub data: ChargesData,
    pub entries: Vec<PayEntry>,
    /// The payment's splits: those already saved, then the suggested ones.
    pub splits: Vec<PaySplit>,
    /// The sum of the splits saved before (textSplitTotal as it opens).
    pub split_total_saved: f64,
}

impl Session {
    /// The family's patient numbers, guarantor first (Patients.GetFamily).
    pub fn family_of(&mut self, pat_num: i64) -> Result<Vec<i64>> {
        Ok(self
            .db
            .rows("SELECT f.PatNum FROM patient p INNER JOIN patient f ON f.Guarantor = p.Guarantor WHERE p.PatNum = ? ORDER BY f.PatNum != f.Guarantor, f.Birthdate", (pat_num,))?
            .iter()
            .map(|r| r[0].as_i64())
            .collect())
    }

    /// PaymentEdit.GetLoadData and Init for the payment window (auto split for a new payment).
    pub fn payment_init(&mut self, pat_num: i64, payment: &Payment, is_new: bool, pay_first: &[PayFirst]) -> Result<PaymentInit> {
        let family = self.family_of(pat_num)?;
        self.payment_refusals(pat_num, &family)?;
        let saved = if payment.pay_num > 0 { self.db.select::<PaySplit>("WHERE PayNum = ?", (payment.pay_num,))? } else { vec![] };
        let with_tp = self.prepay_tp_allowed()? && payment.pay_type != 0;
        let mut data = self.charges_data_tp(pat_num, &family, payment.pay_num, &saved, with_tp)?;
        let split_total_saved: f64 = saved.iter().map(|s| s.split_amt).sum();
        let pay_amt = ((payment.pay_amt - split_total_saved) * 1000.0).round() / 1000.0;
        let (entries, suggested) = self.link_and_auto_split(&mut data, pat_num, payment.pay_num, payment.clinic_num, pay_amt, payment.pay_date, &saved, is_new, pay_first)?;
        let mut splits = saved;
        splits.extend(suggested);
        Ok(PaymentInit { family, data, entries, splits, split_total_saved })
    }
}

// ---- The payment window ----------------------------------------------------------------------------------------

/// FormPayment's state.
#[derive(Clone, Debug)]
pub struct PaymentForm {
    pub patient: Patient,
    pub family: Vec<i64>,
    pub is_new: bool,
    /// The payment as the window works on it, and as it was when it opened.
    pub payment: Payment,
    pub old: Payment,
    pub data: ChargesData,
    pub entries: Vec<PayEntry>,
    pub splits: Vec<PaySplit>,
    pub splits_old: Vec<PaySplit>,
    /// Saved splits deleted in the window, for their audit entries on Save.
    pub deleted: Vec<PaySplit>,
    pub pay_types: Vec<Def>,
    pub pay_type: Option<usize>,
    /// PaymentEdit (or PaymentCreate) for the payment's date: without it the window is read only.
    pub can_edit: bool,
    pub deposit: Option<String>,
    pub date_entry: String,
    pub paid_by: String,
    pub pay_first: Vec<PayFirst>,
    /// checkPayTypeNone: the payment is an income transfer (no payment type; Pay becomes Transfer and the charges
    /// group by patient and provider).
    pub transfer: bool,
    /// Whether the box can be changed.
    pub transfer_enabled: bool,
    /// The charges as the transfer mode builds them (ConstructAndLinkChargeCredits with isIncomeTxfr).
    pub transfer_entries: Vec<crate::income_transfer::Ae>,
    /// textDepositAccount: an existing payment's linked accounting entry ("date amount"), until the payment type is
    /// clicked. None hides it.
    pub deposit_text: Option<String>,
    /// comboDepositAccount (Automatic Payment Entries for the payment type): (account, description). None hides it.
    pub deposit_accounts: Option<Vec<(i64, String)>>,
    pub deposit_sel: Option<usize>,
    /// comboClinic (clinics on): "None" (0) plus the user's clinics, as (ClinicNum, abbreviation). None hides it.
    pub clinics: Option<Vec<(i64, String)>>,
}

/// The questions Save and Delete can ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayQuestion {
    /// Yes/No.
    NegativeUnearned,
    /// Yes/No.
    TransferFromProc,
    /// Yes/No "Apply part of payment to other family members?" (RigorousAccounting Don't Enforce, no splits).
    AllocateFamily,
    /// The answer No to AllocateFamily: one split for the patient.
    AllocateFamilyDeclined,
    /// FormPayPlanSelect ("Attach to payment plan?", with None) for a payment saved without splits when the patient
    /// has open payment plans (RigorousAccounting Don't Enforce). The rows come from payment_plan_choices; Cancel
    /// stops the save.
    ChoosePlan,
    /// FormPayPlanSelect's answer: the plan, or 0 for None.
    PlanPicked(i64),
    /// Yes/No/Cancel "Payment Plan Overpayment Detected" (CheckDynamicPaymentPlanRebalance); answered, it means Yes
    /// (pay on principal).
    DynamicOverpaid,
    /// The answer No to DynamicOverpaid: a prepayment.
    DynamicOverpaidPrepay,
}

impl PayQuestion {
    pub fn text(self) -> &'static str {
        match self {
            PayQuestion::NegativeUnearned => "You are attempting to create a negative unearned amount. Continue?",
            PayQuestion::TransferFromProc => "You are attempting to transfer value away from a procedure with a remaining amount. Continue?",
            PayQuestion::AllocateFamily | PayQuestion::AllocateFamilyDeclined => "Apply part of payment to other family members?",
            PayQuestion::ChoosePlan | PayQuestion::PlanPicked(_) => "Attach to payment plan?",
            PayQuestion::DynamicOverpaid | PayQuestion::DynamicOverpaidPrepay => "One or more Current Payment Splits are overpaying interest or principal for payment plan charges.\r\n\r\nDo you want to re-apply the overpayment to principal?\r\n\r\nYes pays on principal, No makes a prepayment, and Cancel returns to the Payment window.",
        }
    }
}

pub enum PaySave {
    Saved,
    Ask(PayQuestion),
}

/// What the user entered.
#[derive(Clone, Debug, Default)]
pub struct PayInput {
    pub date: String,
    pub amount: String,
    pub check_num: String,
    pub bank_branch: String,
    pub note: String,
    pub pay_type: Option<usize>,
}

/// ValidDouble: empty is 0.
fn parse_money(text: &str) -> std::result::Result<f64, ()> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(0.0);
    }
    t.replace(',', "").parse::<f64>().map_err(|_| ())
}

fn f2(x: f64) -> String {
    crate::account::f2(x)
}

impl Session {
    fn pay_types(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::PaymentTypes.0,))?)
    }

    fn paid_by(&mut self, pat_num: i64) -> Result<String> {
        let p = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        Ok(crate::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i))
    }

    /// The Account module's Payment button after "Please enter an amount": the payment is inserted, then the window
    /// opens with its auto split.
    pub fn new_payment(&mut self, pat_num: i64, amount: f64, pay_first: Vec<PayFirst>) -> Result<PaymentForm> {
        let family = self.family_of(pat_num)?;
        self.payment_refusals(pat_num, &family)?;
        if self.db.select::<Program>("WHERE ProgName = 'Transworld' AND Enabled = 1", ())?.first().is_some() {
            return not_built("Payments with Transworld collections turned on");
        }
        let patient = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("The patient no longer exists.".into()))?;
        let today = self.today();
        let pay_types = self.pay_types()?;
        // ControlAccount's new payment: ClinicNum 0, then with clinics on by PaymentClinicSetting (0 selected clinic,
        // 1 the patient's default clinic, 2 the selected clinic except headquarters).
        let clinic_num = crate::clinics_more::new_payment_clinic(&mut self.db, patient.clinic_num)?;
        let mut p = Payment { pay_date: today, pat_num, clinic_num, date_entry: today, pay_type: pay_types.first().map_or(0, |d| d.def_num), pay_amt: amount, ..Default::default() };
        self.require_dated(EnumPermType::PaymentCreate, today, 0, -1.0)?;
        p.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut p)?;
        let p = self.db.select_one::<Payment>(p.pay_num)?.unwrap_or(p);
        self.payment_form(patient, family, p, true, pay_types, pay_first)
    }

    /// A double click on a payment in the ledger.
    pub fn open_payment(&mut self, pay_num: i64, current_pat: i64) -> Result<PaymentForm> {
        let Some(p) = self.db.select_one::<Payment>(pay_num)? else { return fail("No payment exists.") };
        // A card payment processed elsewhere opens like any other: 24.3 only disables its merchant buttons (which this
        // window doesn't have) and the None box (transfer_enabled), and Save keeps its surcharge.
        let family = self.family_of(current_pat)?;
        self.payment_refusals(current_pat, &family)?;
        let patient = self.db.select_one::<Patient>(current_pat)?.unwrap_or_default();
        let pay_types = self.pay_types()?;
        self.payment_form(patient, family, p, false, pay_types, vec![])
    }

    fn payment_form(&mut self, patient: Patient, family: Vec<i64>, payment: Payment, is_new: bool, pay_types: Vec<Def>, pay_first: Vec<PayFirst>) -> Result<PaymentForm> {
        let can_edit = if is_new { true } else { self.require_dated(EnumPermType::PaymentEdit, payment.pay_date, 0, -1.0).is_ok() };
        let init = self.payment_init(patient.pat_num, &payment, is_new, &pay_first)?;
        let deposit = if payment.deposit_num != 0 { self.db.select_one::<Deposit>(payment.deposit_num)?.map(|d| crate::format::short_date(d.date_deposit)) } else { None };
        let prompt = is_new && self.db.pref("PaymentsPromptForPayType")?.as_deref() == Some("1");
        let pay_type = if prompt { None } else { pay_types.iter().position(|d| d.def_num == payment.pay_type) };
        let splits_old: Vec<PaySplit> = init.splits.iter().filter(|s| s.split_num > 0).cloned().collect();
        let accounting = !self.db.select::<AccountingAutoPay>("WHERE PayType = ?", (payment.pay_type,))?.is_empty();
        let transfer_enabled = is_new || !(payment.deposit_num != 0 || payment.pay_type == 0 || accounting || payment.pay_amt != 0.0 || payment.payment_source != CreditCardSource::None);
        let transfer = payment.pay_type == 0;
        let mut f = PaymentForm {
            pay_first,
            paid_by: self.paid_by(payment.pat_num)?,
            date_entry: crate::format::short_date(payment.date_entry),
            patient,
            family,
            is_new,
            old: payment.clone(),
            data: init.data,
            entries: init.entries,
            splits: init.splits,
            splits_old,
            deleted: vec![],
            pay_types,
            pay_type,
            can_edit,
            deposit,
            payment,
            transfer,
            transfer_enabled,
            transfer_entries: vec![],
            deposit_text: None,
            deposit_accounts: None,
            deposit_sel: None,
            clinics: None,
        };
        if crate::clinics_more::on(&mut self.db)? {
            // comboClinic: the user's clinics with None ("0") first, as FormPayment fills it.
            let user = self.user.clone();
            let mut list = vec![(0, "None".to_string())];
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            f.clinics = Some(list);
        }
        if f.transfer {
            self.payment_reinit(&mut f, false)?;
        }
        if f.is_new {
            let pt = f.pay_type;
            self.payment_deposit_accounts(&mut f, pt)?;
        } else {
            f.deposit_text = self.payment_deposit_text(f.payment.pay_num)?;
        }
        Ok(f)
    }

    /// FormClaimEdit.ShowProviderTransferWindow, after an insurance payment: with "Show provider income transfer
    /// window after entering insurance payment" on (and not for preauthorizations), a $0 income transfer payment is
    /// inserted and the payment window opens on it as new.
    pub fn provider_transfer_payment(&mut self, claim_type: &str, pat_num: i64) -> Result<Option<PaymentForm>> {
        if self.db.pref("ProviderIncomeTransferShows")?.as_deref() != Some("1") || claim_type == "PreAuth" {
            return Ok(None);
        }
        let patient = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("The patient no longer exists.".into()))?;
        let today = self.today();
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let mut p = Payment {
            pay_date: today,
            pat_num,
            clinic_num: if clinics_on { patient.clinic_num } else { 0 },
            pay_type: 0,
            date_entry: today,
            payment_source: CreditCardSource::None,
            process_status: ProcessStat::OfficeProcessed,
            ..Default::default()
        };
        p.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut p)?;
        let p = self.db.select_one::<Payment>(p.pay_num)?.unwrap_or(p);
        // FormPayment_Load for a new payment: PaymentCreate for its date, else the window closes (and the new payment
        // goes with it).
        if let Err(e) = self.require_dated(EnumPermType::PaymentCreate, p.pay_date, 0, -1.0) {
            self.db.execute("DELETE FROM payment WHERE PayNum = ?", (p.pay_num,))?;
            return Err(e);
        }
        let family = self.family_of(pat_num)?;
        let pay_types = self.pay_types()?;
        Ok(Some(self.payment_form(patient, family, p, true, pay_types, vec![])?))
    }

    /// checkPayTypeNone clicked: Reinitialize with the construct data refreshed.
    pub fn payment_set_transfer(&mut self, f: &mut PaymentForm, on: bool) -> Result<()> {
        f.transfer = on;
        self.payment_reinit(f, true)
    }

    /// The Transfer button (Pay in transfer mode): the window's splits are replaced by TryCreateIncomeTransfer's over
    /// the family's charges (the payment's own saved splits left out). Returns the messages 24.3 shows: the errors
    /// when no transfer can be made, then any warnings.
    pub fn payment_transfer(&mut self, f: &mut PaymentForm) -> Result<Vec<String>> {
        let removed: Vec<PaySplit> = f.splits.drain(..).filter(|s| s.split_num != 0).collect();
        f.deleted.extend(removed);
        let entries = self.transfer_entries_window(f.patient.pat_num, &f.family.clone(), f.payment.pay_num, &[])?;
        let today = self.today();
        let (ok, data) = self.income_transfer_create(entries, today, f.patient.pat_num)?;
        let mut msgs = vec![];
        if ok {
            f.splits = data.splits.iter().cloned().map(|mut s| {
                s.pay_num = f.payment.pay_num;
                s
            }).collect();
            self.payment_reinit(f, true)?;
        } else {
            msgs.push(data.errors.trim_end().to_string());
        }
        if !data.warnings.is_empty() {
            msgs.push(format!("The following warnings happened during the income transfer process.\r\n{}", data.warnings));
        }
        Ok(msgs)
    }

    /// The Outstanding Charges grid in transfer mode (grouped by Provider, or Clinic and Provider with clinics on):
    /// (the entries of the row, cells: Prov, Patient, [Clinic,] Codes, Amt End).
    pub fn payment_transfer_rows(&mut self, f: &PaymentForm, show_all: bool) -> Result<Vec<(Vec<usize>, Vec<String>)>> {
        use crate::income_transfer::AeKind;
        let today = self.today();
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let shown: Vec<usize> = (0..f.transfer_entries.len())
            .filter(|&i| {
                let e = &f.transfer_entries[i];
                // DoShowAccountEntry and the completed procedures only.
                match &e.kind {
                    AeKind::Faux { is_offset, .. } => !(*is_offset || (is_zero(e.amount_end) && e.date > today)),
                    AeKind::Split { .. } => false,
                    AeKind::Proc { tp, .. } => f.family.contains(&e.pat_num) && !*tp,
                    AeKind::Adj { .. } => f.family.contains(&e.pat_num),
                }
            })
            .filter(|&i| show_all || !is_zero(f.transfer_entries[i].amount_end))
            .collect();
        let mut keys: Vec<(i64, i64, i64)> = vec![];
        for &i in &shown {
            let e = &f.transfer_entries[i];
            let k = (e.prov_num, e.pat_num, if clinics_on { e.clinic_num } else { 0 });
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        let mut rows = vec![];
        for k in keys {
            let idx: Vec<usize> = shown.iter().copied().filter(|&i| {
                let e = &f.transfer_entries[i];
                (e.prov_num, e.pat_num, if clinics_on { e.clinic_num } else { 0 }) == k
            }).collect();
            let prov = self.db.select_one::<Provider>(k.0)?.map(|p| p.abbr).unwrap_or_default();
            let pat = self.db.select_one::<Patient>(k.1)?.unwrap_or_default();
            let mut cells = vec![prov, crate::format::name_lf(&pat.l_name, &pat.f_name, "", &pat.middle_i)];
            if clinics_on {
                cells.push(self.db.select_one::<Clinic>(k.2)?.map(|c| c.abbr).unwrap_or_default());
            }
            // GetCodesDescriptForEntries.
            let limit = if clinics_on { 9 } else { 10 };
            let mut codes: Vec<String> = vec![];
            for &i in &idx {
                let AeKind::Proc { code_num, tp, .. } = &f.transfer_entries[i].kind else { continue };
                if codes.len() >= limit {
                    codes.push("(...)".into());
                    break;
                }
                let c = self.db.select_one::<ProcedureCode>(*code_num)?.map(|c| c.proc_code).unwrap_or_default();
                codes.push(if *tp { format!("(TP){c}") } else { c });
            }
            cells.push(codes.join(", "));
            cells.push(f2(idx.iter().map(|&i| f.transfer_entries[i].amount_end).sum()));
            rows.push((idx, cells));
        }
        Ok(rows)
    }

    /// Reinitialize: the charges again, with the window's splits linked (no auto split).
    /// comboClinic_SelectionChangeCommitted: the payment takes the clinic; with splits, 24.3 asks "Change clinic for all
    /// splits?" and on OK gives every split the clinic and reinitializes (Cancel keeps the splits as they are).
    pub fn payment_clinic_change(&mut self, f: &mut PaymentForm, clinic_num: i64, all_splits: Option<bool>) -> Result<Option<&'static str>> {
        f.payment.clinic_num = clinic_num;
        if f.splits.is_empty() {
            return Ok(None);
        }
        match all_splits {
            None => Ok(Some("Change clinic for all splits?")),
            Some(false) => Ok(None),
            Some(true) => {
                for sp in f.splits.iter_mut() {
                    sp.clinic_num = clinic_num;
                }
                self.payment_reinit(f, false)?;
                Ok(None)
            }
        }
    }

    pub fn payment_reinit(&mut self, f: &mut PaymentForm, refresh: bool) -> Result<()> {
        if refresh {
            let with_tp = self.prepay_tp_allowed()? && !f.transfer && f.old.pay_type != 0;
            f.data = self.charges_data_tp(f.patient.pat_num, &f.family, f.payment.pay_num, &f.splits, with_tp)?;
        }
        let splits = f.splits.clone();
        let (entries, _) = self.link_and_auto_split(&mut f.data, f.patient.pat_num, f.payment.pay_num, f.payment.clinic_num, 0.0, f.payment.pay_date, &splits, false, &[])?;
        f.entries = entries;
        if f.transfer {
            f.transfer_entries = self.transfer_entries_window(f.patient.pat_num, &f.family.clone(), f.payment.pay_num, &splits)?;
        }
        Ok(())
    }

    /// The rows the Outstanding Charges grid shows (grouped by nothing): (entry, cells). Show All keeps paid ones.
    /// The Outstanding Charges grid grouped (comboGroupBy: Provider, or Clinic and Provider): one row per provider and
    /// patient (and clinic), with the entries' indices (FillChargesHelper). The patient column shows with the None box.
    pub fn payment_group_rows(&mut self, f: &PaymentForm, show_all: bool, by_clinic: bool, show_patient: bool) -> Result<Vec<(Vec<usize>, Vec<String>)>> {
        let today = self.today();
        let shown: Vec<usize> = (0..f.entries.len())
            .filter(|&i| {
                let e = &f.entries[i];
                let show = if let Some(fx) = e.faux() { !((is_zero(e.amount_end) && e.date > today) || fx.is_offset) } else { f.family.contains(&e.pat_num) && !e.is_tp() };
                let complete = match &e.kind {
                    PayKind::Proc(p) => p.proc_status == ProcStat::C,
                    _ => true,
                };
                show && complete && (show_all || !is_zero(e.amount_end))
            })
            .collect();
        let mut keys: Vec<(i64, i64, i64)> = vec![];
        for &i in &shown {
            let e = &f.entries[i];
            let k = (e.prov_num, e.pat_num, if by_clinic { e.clinic_num } else { 0 });
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        let mut rows = vec![];
        for k in keys {
            let idx: Vec<usize> = shown.iter().copied().filter(|&i| {
                let e = &f.entries[i];
                (e.prov_num, e.pat_num, if by_clinic { e.clinic_num } else { 0 }) == k
            }).collect();
            let mut cells = vec![self.db.select_one::<Provider>(k.0)?.map(|p| p.abbr).unwrap_or_default()];
            if show_patient {
                let pat = self.db.select_one::<Patient>(k.1)?.unwrap_or_default();
                cells.push(crate::format::name_lf(&pat.l_name, &pat.f_name, "", &pat.middle_i));
            }
            if by_clinic {
                cells.push(self.db.select_one::<Clinic>(k.2)?.map(|c| c.abbr).unwrap_or_default());
            }
            let limit = if by_clinic { 9 } else { 10 };
            let mut codes: Vec<String> = vec![];
            for &i in &idx {
                let PayKind::Proc(p) = &f.entries[i].kind else { continue };
                if codes.len() >= limit {
                    codes.push("(...)".into());
                    break;
                }
                let c = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default();
                codes.push(if p.proc_status == ProcStat::TP { format!("(TP){c}") } else { c });
            }
            cells.push(codes.join(", "));
            cells.push(f2(idx.iter().map(|&i| f.entries[i].amount_end).sum()));
            rows.push((idx, cells));
        }
        Ok(rows)
    }

    pub fn payment_charge_rows(&mut self, f: &PaymentForm, show_all: bool) -> Result<Vec<(usize, Vec<String>)>> {
        let mut rows = vec![];
        let today = self.today();
        for (i, e) in f.entries.iter().enumerate() {
            // DoShowAccountEntry.
            if let Some(fx) = e.faux() {
                if (is_zero(e.amount_end) && e.date > today) || fx.is_offset {
                    continue;
                }
            } else if !f.family.contains(&e.pat_num) || e.is_tp() {
                continue;
            }
            if !show_all && is_zero(e.amount_end) {
                let paid_here = f.splits.iter().any(|s| e.splits.iter().any(|x| same_split(x, s)) && !(e.is_proc() && s.pay_plan_num != 0));
                if !paid_here {
                    continue;
                }
            }
            let pat = self.db.select_one::<Patient>(e.pat_num)?.unwrap_or_default();
            let mut pat_name = crate::format::name_lf(&pat.l_name, &pat.f_name, "", &pat.middle_i);
            let prov = self.db.select_one::<Provider>(e.prov_num)?.map(|p| p.abbr).unwrap_or_default();
            let (code, tth, kind) = match &e.kind {
                PayKind::Proc(p) => {
                    let c = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                    (c.proc_code.clone(), if p.tooth_num.is_empty() { p.surf.clone() } else { p.tooth_num.clone() }, format!("Proc: {}", proc_description(&c, &p.surf, &p.tooth_num)))
                }
                PayKind::Adj(_) => (String::new(), String::new(), "Adjustment".to_string()),
                PayKind::Faux(fx) => {
                    if fx.guarantor > 0 && fx.guarantor != pat.pat_num {
                        let g = self.db.select_one::<Patient>(fx.guarantor)?.unwrap_or_default();
                        pat_name += &format!("\r\nGuar: {}", crate::format::name_lf(&g.l_name, &g.f_name, "", &g.middle_i));
                    }
                    let mut t = "PayPlanCharge".to_string();
                    if let Some(p) = &fx.proc {
                        let c = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                        t += &format!("\r\nProc: {}", proc_description(&c, &p.surf, &p.tooth_num));
                    } else if fx.is_adjustment {
                        t += "\r\nAdjustment";
                    } else if gt_zero(fx.interest) {
                        t += "\r\nInterest";
                    } else if e.proc_num == 0 && e.adj_num == 0 {
                        t += "\r\nUnattached";
                    }
                    (String::new(), String::new(), t)
                }
            };
            rows.push((i, vec![crate::format::short_date(e.date), pat_name, prov, code, tth, kind, f2(e.amount_original), f2(e.amount_end)]));
        }
        Ok(rows)
    }

    /// The Treat Plan tab's grid (FillGridTreatPlan): the family's treatment-planned procedures, with 24.3's columns
    /// (Date, Patient, Prov, Code, Tth, Type, AmtOrig, AmtEnd).
    pub fn payment_tp_rows(&mut self, f: &PaymentForm) -> Result<Vec<(usize, Vec<String>)>> {
        let mut rows = vec![];
        for (i, e) in f.entries.iter().enumerate() {
            let PayKind::Proc(p) = &e.kind else { continue };
            if p.proc_status != ProcStat::TP || !f.family.contains(&e.pat_num) {
                continue;
            }
            let pat = self.db.select_one::<Patient>(e.pat_num)?.unwrap_or_default();
            let pat_name = crate::format::name_lf(&pat.l_name, &pat.f_name, "", &pat.middle_i);
            let prov = self.db.select_one::<Provider>(e.prov_num)?.map(|p| p.abbr).unwrap_or_default();
            let c = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            let tth = if p.tooth_num.is_empty() { p.surf.clone() } else { p.tooth_num.clone() };
            rows.push((i, vec![crate::format::short_date(e.date), pat_name, prov, c.proc_code.clone(), tth, format!("Proc: {}", proc_description(&c, &p.surf, &p.tooth_num)), f2(e.amount_original), f2(e.amount_end)]));
        }
        Ok(rows)
    }

    /// The Current Payment Splits grid: (split, cells, unallocated). Smallest amounts first, as 24.3 orders them.
    pub fn payment_split_rows(&mut self, f: &PaymentForm) -> Result<Vec<(usize, Vec<String>, bool)>> {
        let mut order: Vec<usize> = (0..f.splits.len()).collect();
        order.sort_by(|&a, &b| f.splits[a].split_amt.abs().partial_cmp(&f.splits[b].split_amt.abs()).unwrap_or(Ordering::Equal).then(f.splits[a].split_amt.partial_cmp(&f.splits[b].split_amt).unwrap_or(Ordering::Equal)));
        let mut rows = vec![];
        for i in order {
            let s = &f.splits[i];
            let prov = self.db.select_one::<Provider>(s.prov_num)?.map(|p| p.abbr).unwrap_or_default();
            let pat = self.db.select_one::<Patient>(s.pat_num)?.unwrap_or_default();
            let mut code = String::new();
            let mut types = vec![];
            if s.pay_plan_num > 0 {
                types.push("PayPlanCharge".to_string());
            }
            if s.proc_num > 0 {
                let p = self.db.select_one::<Procedure>(s.proc_num)?.unwrap_or_default();
                let c = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                code = c.proc_code.clone();
                types.push(format!("Proc: {}", proc_description(&c, &p.surf, &p.tooth_num)));
            }
            if s.adj_num > 0 {
                types.push("Adjustment".into());
            }
            if s.unearned_type > 0 {
                types.push(self.db.select_one::<Def>(s.unearned_type)?.map(|d| d.item_name).unwrap_or_default());
            }
            let unallocated = types.is_empty();
            if unallocated {
                types.push("Unallocated".into());
            }
            rows.push((i, vec![prov, format!("{}, {}", pat.l_name, pat.f_name), code, types.join("\r\n"), f2(s.split_amt)], unallocated));
        }
        Ok(rows)
    }

    /// Pay (butPay_Click): splits for the selected charges (all shown when none are selected), up to what is left.
    pub fn payment_pay(&mut self, f: &mut PaymentForm, selected: &[usize], amount_text: &str) -> Result<()> {
        let orig = parse_money(amount_text).map_err(|_| crate::Error("Please fix data entry errors first.".into()))?;
        let mut pay_amt = orig;
        if orig.abs() > EPS {
            let rest = orig - f.splits.iter().map(|s| s.split_amt).sum::<f64>();
            pay_amt = rest.max(0.0);
        }
        let groups: Vec<usize> = selected.iter().copied().filter(|&i| !is_zero(f.entries[i].amount_end)).collect();
        if groups.is_empty() {
            return Ok(());
        }
        let zero_on_entry = pay_amt.abs() <= EPS;
        let today = self.today();
        let tp_unearned: i64 = self.db.pref("TpUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        for i in groups {
            if !zero_on_entry && pay_amt.abs() <= EPS {
                break;
            }
            if is_zero(f.entries[i].amount_end) {
                continue;
            }
            let split_amt = if zero_on_entry { f.entries[i].amount_end } else { pay_amt };
            if !zero_on_entry && le_zero(split_amt) {
                break;
            }
            // CreatePaySplit.
            let amount = if f.entries[i].amount_end.abs() < split_amt.abs() || orig == 0.0 {
                let a = f.entries[i].amount_end;
                f.entries[i].amount_end = 0.0;
                a
            } else {
                f.entries[i].amount_end -= split_amt;
                split_amt
            };
            let mut s = split_for_entry(&f.entries[i], amount, today, f.payment.pay_num);
            // PaySplits for TP procedures always get the TpUnearnedType preference.
            if f.entries[i].is_tp() {
                s.unearned_type = tp_unearned;
            }
            pay_amt -= s.split_amt;
            f.entries[i].splits.push(s.clone());
            f.splits.push(s);
        }
        self.payment_reinit(f, false)
    }

    /// Add Partial (butCreatePartialSplit_Click) after FormAmountEdit: `amount` spread over the selected charges.
    pub fn payment_partial(&mut self, f: &mut PaymentForm, selected: &[usize], amount: f64) -> Result<()> {
        let today = self.today();
        let tp_unearned: i64 = self.db.pref("TpUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut amount = amount;
        for &i in selected {
            f.entries[i].amount_end -= amount;
            let mut s = split_for_entry(&f.entries[i], amount, today, f.payment.pay_num);
            if f.entries[i].is_tp() {
                s.unearned_type = tp_unearned;
            }
            amount -= s.split_amt;
            f.entries[i].splits.push(s.clone());
            f.splits.push(s);
        }
        self.payment_reinit(f, false)
    }

    /// Delete selected splits (DeleteSelected). Splits of other dates the user may not edit stay.
    pub fn payment_delete_splits(&mut self, f: &mut PaymentForm, which: &[usize]) -> Result<Option<String>> {
        let mut message = None;
        let mut remove = vec![];
        for &i in which {
            let s = &f.splits[i];
            if s.date_entry.year_ce_gt() {
                if let Err(e) = self.require_dated(EnumPermType::PaymentEdit, s.date_pay, 0, -1.0) {
                    message.get_or_insert(e.0);
                    continue;
                }
            }
            remove.push(i);
        }
        remove.sort_unstable();
        for i in remove.into_iter().rev() {
            let s = f.splits.remove(i);
            if s.split_num != 0 {
                f.deleted.push(s);
            }
        }
        self.payment_reinit(f, true)?;
        Ok(message)
    }

    /// Save (SavePaymentToDb).
    pub fn payment_save(&mut self, f: &mut PaymentForm, inp: &PayInput, answered: &[PayQuestion]) -> Result<PaySave> {
        let fix = || crate::Error("Please fix data entry errors first.".into());
        let date = if inp.date.trim().is_empty() { cd_model::table::MIN_DATE } else { crate::format::parse_short_date(&inp.date).ok_or_else(fix)? };
        let amt = parse_money(&inp.amount).map_err(|_| fix())?;
        let future_ok = self.db.pref("FutureTransDatesAllowed")?.as_deref() == Some("1") || self.db.pref("AccountAllowFutureDebits")?.as_deref() == Some("1");
        if date > self.today() && !future_ok {
            return fail("Payment date cannot be in the future.");
        }
        if f.transfer {
            if amt != 0.0 {
                return fail("Amount must be zero for a transfer.");
            }
        } else {
            if amt == 0.0 && f.splits.is_empty() {
                return fail("Please enter an amount or create payment splits.");
            }
            if amt != 0.0 && inp.pay_type.is_none() {
                return fail("A payment type must be selected.");
            }
        }
        let rigorous: i64 = self.db.pref("RigorousAccounting")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if rigorous == 0 && f.splits.iter().any(|s| s.proc_num == 0 && s.adj_num == 0 && s.pay_plan_num == 0 && s.pay_plan_charge_num == 0 && s.unearned_type == 0) {
            return fail("A procedure, adjustment, unearned type, or payment plan must be selected for each of the payment splits. In order to save this payment, verify that all attached payment splits meet this criteria.");
        }
        let hidden = self.hidden_unearned()?;
        let unearned_cur: f64 = f.splits.iter().filter(|s| s.unearned_type > 0 && !hidden.contains(&s.unearned_type)).map(|s| s.split_amt).sum();
        let list = f.family.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        let hidden_sql = if hidden.is_empty() { String::new() } else { format!("AND UnearnedType NOT IN({})", hidden.iter().map(|h| h.to_string()).collect::<Vec<_>>().join(",")) };
        let unearned_total: f64 = self
            .db
            .query::<PaySplit>(&format!("SELECT * FROM paysplit WHERE PatNum IN ({list}) AND UnearnedType!=0 AND ProcNum=0 {hidden_sql} ORDER BY DatePay"), ())?
            .iter()
            .filter(|s| s.pay_num != f.payment.pay_num)
            .map(|s| s.split_amt)
            .sum();
        if unearned_cur < -EPS && !(unearned_cur + unearned_total >= -EPS) && !answered.contains(&PayQuestion::NegativeUnearned) {
            return Ok(PaySave::Ask(PayQuestion::NegativeUnearned));
        }
        if (amt == 0.0 && inp.pay_type.is_none()) || f.transfer {
            let procs = group_by(f.splits.iter().enumerate().filter(|(_, s)| s.proc_num > 0).map(|(i, s)| (i, s.proc_num)));
            let warn = procs.iter().any(|(proc_num, idx)| {
                let sum: f64 = idx.iter().map(|&i| f.splits[i].split_amt).sum();
                sum < -EPS
                    && if f.transfer {
                        f.transfer_entries.iter().any(|e| matches!(e.kind, crate::income_transfer::AeKind::Proc { .. }) && e.proc_num == *proc_num && gt_zero(e.amount_end))
                    } else {
                        f.entries.iter().any(|e| e.is_proc() && e.proc_num == *proc_num && gt_zero(e.amount_end))
                    }
            });
            if warn && !answered.contains(&PayQuestion::TransferFromProc) {
                return Ok(PaySave::Ask(PayQuestion::TransferFromProc));
            }
        }
        if f.is_new {
            self.require_dated(EnumPermType::PaymentCreate, date, 0, -1.0)?;
        } else if !self.has_permission(EnumPermType::SplitCreatePastLockDate)? || f.old.pay_date != date {
            self.require_dated(EnumPermType::PaymentEdit, date, 0, -1.0)?;
        }
        // The linked accounting entries (Payments.ValidateLinkedEntries): -1 is no change (the text box shows), 0 is
        // no deposit account.
        let accounting_old_amt = f.old.pay_amt;
        let accounting_new_acct = if f.deposit_text.is_some() {
            -1
        } else {
            match (&f.deposit_accounts, f.deposit_sel) {
                (Some(list), Some(i)) if !list.is_empty() && i < list.len() => list[i].0,
                _ => 0,
            }
        };
        let accounting_synch = self.validate_linked_entries(accounting_old_amt, amt, f.payment.pay_num, accounting_new_acct)?;
        f.payment.pay_amt = amt;
        f.payment.pay_date = date;
        f.payment.check_num = inp.check_num.clone();
        f.payment.bank_branch = inp.bank_branch.clone();
        f.payment.pay_note = inp.note.replace("\r\n", "\n").replace('\n', "\r\n");
        f.payment.pay_type = match inp.pay_type {
            Some(i) if !f.transfer => f.pay_types[i].def_num,
            _ => 0,
        };
        if f.splits.is_empty() {
            if rigorous != 2 {
                let payment = f.payment.clone();
                let (_, suggested) = self.link_and_auto_split(&mut f.data, f.patient.pat_num, payment.pay_num, payment.clinic_num, payment.pay_amt, payment.pay_date, &[], true, &f.pay_first)?;
                f.splits = suggested;
            } else {
                // Don't Enforce: Payments.Allocate when the payment is more than the patient owes and the family has
                // others (asked first), else one split (AddOneSplit).
                if f.family.len() > 1 && self.allocation_required(amt, f.patient.pat_num)? {
                    if answered.contains(&PayQuestion::AllocateFamily) {
                        let payment = f.payment.clone();
                        f.splits = self.allocate_family(&payment)?;
                    } else if !answered.contains(&PayQuestion::AllocateFamilyDeclined) {
                        return Ok(PaySave::Ask(PayQuestion::AllocateFamily));
                    }
                }
                if f.splits.is_empty() && f.transfer {
                    // No splits created and it's an income transfer: the payment is deleted (it's not a useful payment).
                    self.db.execute("DELETE FROM paysplit WHERE PayNum = ?", (f.payment.pay_num,))?;
                    self.db.execute("DELETE FROM payment WHERE PayNum = ?", (f.payment.pay_num,))?;
                    return Ok(PaySave::Saved);
                }
                if f.splits.is_empty() && !self.add_one_split_dont_enforce(f, amt, answered)? {
                    return Ok(PaySave::Ask(PayQuestion::ChoosePlan));
                }
            }
            if f.splits.is_empty() {
                if rigorous == 2 {
                    if !self.add_one_split_dont_enforce(f, amt, answered)? {
                        return Ok(PaySave::Ask(PayQuestion::ChoosePlan));
                    }
                } else {
                    let unearned = self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
                    f.splits.push(PaySplit { pat_num: f.patient.pat_num, pay_num: f.payment.pay_num, date_pay: f.payment.pay_date, unearned_type: unearned, clinic_num: f.payment.clinic_num, split_amt: amt, ..Default::default() });
                }
            }
        } else {
            let total: f64 = f.splits.iter().map(|s| s.split_amt).sum();
            let total_text: f64 = f2(total).parse().unwrap_or(total);
            if f.payment.pay_amt != total_text {
                return fail("Split totals must equal payment amount.");
            }
        }
        // CheckDynamicPaymentPlanRebalance: splits overpaying a dynamic plan's charges (PayPlanEdit.AreAnyPayPlansOverpaid)
        // are balanced by a $0 transfer, paying on principal (Yes) or making a prepayment (No); Cancel stays.
        let dyn_plans: Vec<i64> = {
            let mut nums: Vec<i64> = vec![];
            for x in f.splits.iter().filter(|x| x.pay_plan_num > 0) {
                if !nums.contains(&x.pay_plan_num) {
                    nums.push(x.pay_plan_num);
                }
            }
            if nums.is_empty() {
                vec![]
            } else {
                let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                self.db.query::<PayPlan>(&format!("SELECT * FROM payplan WHERE PayPlanNum IN ({list})"), ())?.into_iter().filter(|p| p.is_dynamic).map(|p| p.pay_plan_num).collect()
            }
        };
        if !dyn_plans.is_empty() {
            let dyn_splits: Vec<PaySplit> = f.splits.iter().filter(|x| dyn_plans.contains(&x.pay_plan_num)).cloned().collect();
            if self.dyn_any_overpaid(f.payment.pay_num, &dyn_splits)? {
                let principal = answered.contains(&PayQuestion::DynamicOverpaid);
                let prepay = answered.contains(&PayQuestion::DynamicOverpaidPrepay);
                if !principal && !prepay {
                    return Ok(PaySave::Ask(PayQuestion::DynamicOverpaid));
                }
                self.dyn_rebalance(f.payment.pay_num, &dyn_splits, principal)?;
            }
        }
        if f.is_new {
            f.splits.retain(|s| s.split_amt.abs() > EPS);
        }
        if f.splits.is_empty() {
            return fail("Please create payment splits.");
        }
        f.payment.is_split = f.splits.len() > 1;
        if f.payment.pay_date.year_ce_lt_1880() {
            return fail("Invalid Payment Date");
        }
        let old_row = self.db.select_one::<Payment>(f.payment.pay_num)?.unwrap_or_else(|| f.old.clone());
        let mut new_row = f.payment.clone();
        new_row.sec_date_t_edit = old_row.sec_date_t_edit;
        self.db.update(&new_row, &old_row)?;
        for s in f.splits.iter_mut() {
            s.date_pay = f.payment.pay_date;
        }
        let changed = self.sync_splits(f)?;
        let user = self.user.clone();
        for s in f.deleted.clone() {
            let text = format!("Paysplit deleted for: {}, {}, with payment type '{}'", self.name_lf_of(s.pat_num)?, crate::format::currency(s.split_amt), self.pay_type_desc(&f.payment)?);
            security_log::write_full(&mut self.db, &user, EnumPermType::PaymentEdit, s.pat_num, &text, 0, s.sec_date_t_edit)?;
        }
        // Accounting synch (all validated above).
        if accounting_synch && !f.transfer {
            let p = self.db.select_one::<Patient>(f.payment.pat_num)?.unwrap_or_default();
            let name = crate::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
            self.alter_linked_entries(accounting_old_amt, f.payment.pay_amt, f.payment.pay_num, accounting_new_acct, f.payment.pay_date, &name)?;
        }
        let text = self.payment_log_text(f)?;
        if f.is_new {
            security_log::write(&mut self.db, &user, EnumPermType::PaymentCreate, f.payment.pat_num, &text, 0)?;
        } else {
            security_log::write_full(&mut self.db, &user, EnumPermType::PaymentEdit, f.payment.pat_num, &text, 0, f.old.sec_date_t_edit)?;
        }
        if changed {
            // Ledgers.ComputeAgingForPaysplitsAllocatedToDiffPats: aging for the other families the splits reach.
            let all: Vec<PaySplit> = f.splits.iter().chain(f.splits_old.iter()).cloned().collect();
            self.aging_for_other_families(f.patient.pat_num, &all)?;
        }
        Ok(PaySave::Saved)
    }

    fn name_lf_of(&mut self, pat_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Patient>(pat_num)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default())
    }

    fn pay_type_desc(&mut self, p: &Payment) -> Result<String> {
        if p.pay_type == 0 {
            return Ok("Income Transfer".into());
        }
        Ok(self.db.select_one::<Def>(p.pay_type)?.map(|d| d.item_name).unwrap_or_default())
    }

    /// Payments.GetSecuritylogEntryText.
    fn payment_log_text(&mut self, f: &PaymentForm) -> Result<String> {
        let name = self.name_lf_of(f.payment.pat_num)?;
        let cur = crate::format::currency;
        if f.is_new {
            return Ok(format!("Payment created for {name} with payment type '{}', amount '{}'", self.pay_type_desc(&f.payment)?, cur(f.payment.pay_amt)));
        }
        let mut t = format!("Payment edited for {name}");
        let pairs = [
            (cur(f.payment.pay_amt), cur(f.old.pay_amt), "amount"),
            (String::new(), String::new(), "clinic"),
            (crate::format::short_date(f.payment.pay_date), crate::format::short_date(f.old.pay_date), "payment date"),
            (self.pay_type_desc(&f.payment)?, self.pay_type_desc(&f.old)?, "payment type"),
        ];
        for (new, old, what) in pairs {
            if new != old {
                t += &format!("\r\n {what} changed from '{old}' to '{new}'");
            }
        }
        Ok(t)
    }

    /// PaySplits.Sync: inserts (by SplitNum, as 24.3 sorts them), updates, then deletes.
    fn sync_splits(&mut self, f: &mut PaymentForm) -> Result<bool> {
        let mut new = f.splits.clone();
        crate::dotnet_sort::sort_by(&mut new, |a, b| a.split_num.cmp(&b.split_num));
        let mut db = self.db.select::<PaySplit>("WHERE PayNum = ?", (f.payment.pay_num,))?;
        crate::dotnet_sort::sort_by(&mut db, |a, b| a.split_num.cmp(&b.split_num));
        let (mut i, mut j) = (0, 0);
        let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
        while i < new.len() || j < db.len() {
            if i < new.len() && (j >= db.len() || new[i].split_num < db[j].split_num) {
                ins.push(i);
                i += 1;
            } else if j < db.len() && (i >= new.len() || new[i].split_num > db[j].split_num) {
                del.push(j);
                j += 1;
            } else {
                upd.push((i, j));
                i += 1;
                j += 1;
            }
        }
        let mut changed = !ins.is_empty() || !del.is_empty();
        for k in ins {
            new[k].sec_user_num_entry = self.user.user_num;
            new[k].pay_num = f.payment.pay_num;
            self.db.insert(&mut new[k])?;
        }
        for (a, b) in upd {
            let mut s = new[a].clone();
            s.sec_date_t_edit = db[b].sec_date_t_edit;
            changed |= self.db.update(&s, &db[b])?;
        }
        if !del.is_empty() {
            let list = del.iter().map(|&k| db[k].split_num.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM paysplit WHERE SplitNum IN({list})"), ())?;
        }
        f.splits = new;
        Ok(changed)
    }

    /// Delete payment (butDeletePayment_Click) after its OK/Cancel question.
    pub fn payment_delete(&mut self, f: &PaymentForm) -> Result<()> {
        if f.deposit.is_some() {
            return fail("This payment is attached to a deposit.  Not allowed to delete.");
        }
        // A payment attached to a transaction more than 48 hours old, or reconciled, is detached from Accounting
        // instead; otherwise the transaction goes with it.
        if let Some(t) = self.db.select::<Transaction>("WHERE PayNum = ?", (f.payment.pay_num,))?.into_iter().next() {
            let now = self.db.now()?;
            if t.date_time_entry < now - chrono::Duration::days(2) {
                return fail("Not allowed to delete.  This payment is already attached to an accounting transaction.  You will need to detach it from within the accounting section of the program.");
            }
            if self.transaction_reconciled(t.transaction_num)? {
                return fail("Not allowed to delete.  This payment is attached to an accounting transaction that has been reconciled.  You will need to detach it from within the accounting section of the program.");
            }
            self.transaction_delete_linked(&t)?;
        }
        self.delete_payment_rows(f.payment.pay_num)?;
        if !f.is_new {
            let user = self.user.clone();
            let text = format!("Delete for: {}, {}, with payment type '{}'", self.name_lf_of(f.payment.pat_num)?, crate::format::currency(f.old.pay_amt), self.pay_type_desc(&f.old)?);
            security_log::write_full(&mut self.db, &user, EnumPermType::PaymentEdit, f.payment.pat_num, &text, 0, f.old.sec_date_t_edit)?;
        }
        Ok(())
    }

    /// Payments.Delete.
    fn delete_payment_rows(&mut self, pay_num: i64) -> Result<()> {
        let Some(p) = self.db.select_one::<Payment>(pay_num)? else { return Ok(()) };
        if p.deposit_num != 0 && p.pay_amt != 0.0 {
            return fail("Not allowed to delete a payment attached to a deposit.");
        }
        self.db.execute("DELETE from payment WHERE PayNum = ?", (pay_num,))?;
        self.db.execute("DELETE from paysplit WHERE PayNum = ?", (pay_num,))?;
        self.db.execute("UPDATE recurringcharge SET PayNum=0 WHERE PayNum=?", (pay_num,))?;
        Ok(())
    }

    /// Cancel (FormPayment_FormClosing without Save): entries for the split changes rolled back, and a new payment
    /// taken away again.
    pub fn payment_cancel(&mut self, f: &PaymentForm) -> Result<()> {
        let user = self.user.clone();
        for s in &f.splits {
            let Some(o) = f.splits_old.iter().find(|o| o.split_num == s.split_num && s.split_num != 0) else {
                security_log::write(&mut self.db, &user, EnumPermType::PaymentEdit, s.pat_num, "New paysplit canceled.", 0)?;
                continue;
            };
            let abbr = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Provider>(n)?.map(|p| p.abbr).unwrap_or_default()) };
            let mut changes = String::new();
            let pairs = [
                (abbr(self, o.prov_num)?, abbr(self, s.prov_num)?, "Provider"),
                (String::new(), String::new(), "Clinic"),
                (format!("{:.2}", o.split_amt), format!("{:.2}", s.split_amt), "Amount"),
                (o.pat_num.to_string(), s.pat_num.to_string(), "Patient number"),
            ];
            for (old, new, what) in pairs {
                if old != new {
                    changes += &format!("\r\n{what} changed back to '{old}' from '{new}'");
                }
            }
            if !changes.is_empty() {
                security_log::write_full(&mut self.db, &user, EnumPermType::PaymentEdit, s.pat_num, &format!("Payment changes canceled:{changes}"), 0, o.sec_date_t_edit)?;
            }
        }
        if f.is_new {
            self.delete_payment_rows(f.payment.pay_num)?;
        }
        Ok(())
    }
}

/// The same split: by number once saved, otherwise by its values.
pub(crate) fn same_split(a: &PaySplit, b: &PaySplit) -> bool {
    if a.split_num > 0 || b.split_num > 0 {
        return a.split_num == b.split_num;
    }
    a.proc_num == b.proc_num && a.adj_num == b.adj_num && a.pat_num == b.pat_num && a.prov_num == b.prov_num && (a.split_amt - b.split_amt).abs() <= EPS
}

/// Procedures.GetDescription: tooth and surface, then the abbreviation.
pub fn proc_description(c: &ProcedureCode, surf: &str, tooth: &str) -> String {
    let mut line = match c.treat_area {
        TreatmentArea::Surf => format!("#{tooth}-{surf}"),
        TreatmentArea::Tooth => format!("#{tooth}-"),
        TreatmentArea::Quad | TreatmentArea::Arch => format!("{surf}-"),
        TreatmentArea::Sextant => format!("S{surf}-"),
        _ => String::new(),
    };
    line += &format!(" {}", c.abbr_desc);
    line
}

trait DateExt {
    fn year_ce_gt(&self) -> bool;
    fn year_ce_lt_1880(&self) -> bool;
}
impl DateExt for NaiveDate {
    fn year_ce_gt(&self) -> bool {
        chrono::Datelike::year(self) > 1
    }
    fn year_ce_lt_1880(&self) -> bool {
        chrono::Datelike::year(self) < 1880
    }
}

// ---- Accounting links (Setup > Accounting > Automatic Payment Entries) --------------------------------------------

impl Session {
    /// Accounts.PaymentsLinked.
    fn payments_linked(&mut self) -> Result<bool> {
        if self.db.select::<AccountingAutoPay>("", ())?.is_empty() {
            return Ok(false);
        }
        Ok(self.db.pref("AccountingCashIncomeAccount")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) != 0)
    }

    fn account_descript(&mut self, account_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Account>(account_num)?.map(|a| a.description).unwrap_or_default())
    }

    /// SetComboDepositAccounts, when the payment type changes (and for a new payment): the deposit accounts of the
    /// type's Automatic Payment Entry, the first chosen. Clicking a payment type also hides the old text box.
    pub fn payment_deposit_accounts(&mut self, f: &mut PaymentForm, pay_type: Option<usize>) -> Result<()> {
        f.deposit_text = None;
        let Some(i) = pay_type.filter(|_| !f.transfer) else {
            let setting = self.db.pref("PaymentClinicSetting")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            if f.is_new && setting == 1 {
                f.deposit_accounts = None;
                f.deposit_sel = None;
            }
            return Ok(());
        };
        let def = f.pay_types.get(i).map_or(0, |d| d.def_num);
        // AccountingAutoPays.GetForPayType: the first with this type.
        let Some(auto) = self.db.select::<AccountingAutoPay>("", ())?.into_iter().find(|a| a.pay_type == def) else {
            f.deposit_accounts = None;
            f.deposit_sel = None;
            return Ok(());
        };
        let mut list = vec![];
        for n in auto.pick_list.split(',').filter(|x| !x.is_empty()) {
            let n: i64 = n.trim().parse().unwrap_or(0);
            list.push((n, self.account_descript(n)?));
        }
        f.deposit_sel = if list.is_empty() { None } else { Some(0) };
        f.deposit_accounts = Some(list);
        Ok(())
    }

    /// textDepositAccount for an existing payment: the asset entry of its linked transaction, "date amount".
    fn payment_deposit_text(&mut self, pay_num: i64) -> Result<Option<String>> {
        let Some(t) = self.db.select::<Transaction>("WHERE PayNum = ?", (pay_num,))?.into_iter().next() else { return Ok(None) };
        let entries = self.journal_for_trans(t.transaction_num)?;
        let mut text = String::new();
        for j in entries {
            let Some(a) = self.db.select_one::<Account>(j.account_num)? else { continue };
            if a.acct_type == AccountType::Asset {
                text = crate::format::short_date(j.date_displayed);
                if j.debit_amt > 0.0 {
                    text += &format!(" {}", crate::format::currency(j.debit_amt));
                } else {
                    text += &format!(" {}", crate::format::currency(-j.credit_amt));
                }
                break;
            }
        }
        Ok(Some(text))
    }

    /// Transactions.IsTransactionLocked: the first reconcile row's IsLocked.
    fn transaction_locked(&mut self, transaction_num: i64) -> Result<bool> {
        let rows = self.db.rows_text(&format!("SELECT IsLocked FROM journalentry j, reconcile r WHERE j.TransactionNum={transaction_num} AND j.ReconcileNum = r.ReconcileNum"))?;
        Ok(rows.first().is_some_and(|r| r[0].as_i64() == 1))
    }

    /// Transactions.IsReconciled.
    fn transaction_reconciled(&mut self, transaction_num: i64) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM journalentry WHERE ReconcileNum !=0 AND TransactionNum=?", (transaction_num,))?[0][0].as_i64() != 0)
    }

    /// Transactions.Delete.
    fn transaction_delete_linked(&mut self, t: &Transaction) -> Result<()> {
        if self.transaction_locked(t.transaction_num)? {
            return fail("Not allowed to delete transactions because it is attached to a reconcile that is locked.");
        }
        self.db.execute("DELETE FROM journalentry WHERE TransactionNum=?", (t.transaction_num,))?;
        if t.transaction_invoice_num != 0 {
            self.db.execute("DELETE FROM transactioninvoice WHERE TransactionInvoiceNum=?", (t.transaction_invoice_num,))?;
        }
        self.db.execute("DELETE FROM transaction WHERE TransactionNum=?", (t.transaction_num,))?;
        Ok(())
    }

    /// The journal entries (debit, credit) matching the old amount, and the old asset account.
    fn linked_pair(&mut self, entries: &[JournalEntry], old_amt: f64, count: usize) -> Result<(i64, Option<usize>, Option<usize>)> {
        let abs_old = old_amt.abs();
        let (mut old_acct, mut debit, mut credit) = (0, None, None);
        for (i, j) in entries.iter().enumerate().take(count) {
            if self.db.select_one::<Account>(j.account_num)?.is_some_and(|a| a.acct_type == AccountType::Asset) {
                old_acct = j.account_num;
            }
            if j.debit_amt == abs_old {
                debit = Some(i);
            }
            if j.credit_amt == abs_old {
                credit = Some(i);
            }
        }
        Ok((old_acct, debit, credit))
    }

    /// Payments.ValidateLinkedEntries: whether the accounting entries must be changed, or why they can't be.
    fn validate_linked_entries(&mut self, old_amt: f64, new_amt: f64, pay_num: i64, new_acct: i64) -> Result<bool> {
        if !self.payments_linked()? {
            return Ok(false);
        }
        let amt_changed = old_amt != new_amt;
        let trans = self.db.select::<Transaction>("WHERE PayNum = ?", (pay_num,))?.into_iter().next();
        let Some(t) = trans else {
            return Ok(!(new_acct == 0 || new_acct == -1));
        };
        if new_acct == 0 && self.transaction_locked(t.transaction_num)? {
            return fail("Not allowed to change a transaction that is attached to a locked accounting reconcile.");
        }
        let now = self.db.now()?;
        if amt_changed && t.date_time_entry < now - chrono::Duration::days(2) {
            return fail("Not allowed to change amount that is more than 48 hours old.  This payment is already attached to an accounting transaction.  You will need to detach it from within the accounting section of the program.");
        }
        if amt_changed && self.transaction_reconciled(t.transaction_num)? {
            return fail("Not allowed to change amount.  This payment is attached to an accounting transaction that has been reconciled.  You will need to detach it from within the accounting section of the program.");
        }
        let entries = self.journal_for_trans(t.transaction_num)?;
        let (old_acct, debit, credit) = self.linked_pair(&entries, old_amt, entries.len())?;
        if credit.is_none() || debit.is_none() {
            return fail("Not able to automatically make changes in the accounting section to match the change made here.  You will need to detach it from within the accounting section.");
        }
        if old_acct == 0 {
            return fail("Could not locate linked transaction.  You will need to detach it manually from within the accounting section of the program.");
        }
        if new_acct == 0 {
            return Ok(true);
        }
        let acct_changed = new_acct != -1 && old_acct != new_acct;
        if !amt_changed && !acct_changed {
            return Ok(false);
        }
        if entries.len() != 2 {
            return fail("Not able to automatically change the amount in the accounting section to match the change made here.  You will need to detach it from within the accounting section.");
        }
        Ok(true)
    }

    /// Payments.AlterLinkedEntries: a new transaction with its deposit and income entries, the existing one deleted
    /// (no deposit account), or its two entries changed.
    fn alter_linked_entries(&mut self, old_amt: f64, new_amt: f64, pay_num: i64, new_acct: i64, pay_date: chrono::NaiveDate, pat_name: &str) -> Result<()> {
        if !self.payments_linked()? {
            return Ok(());
        }
        let amt_changed = old_amt != new_amt;
        let abs_new = new_amt.abs();
        let user = self.user.user_num;
        let income: i64 = self.db.pref("AccountingCashIncomeAccount")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let trans = self.db.select::<Transaction>("WHERE PayNum = ?", (pay_num,))?.into_iter().next();
        let Some(t) = trans else {
            let mut t = Transaction { pay_num, user_num: user, sec_user_num_edit: user, ..Default::default() };
            self.db.insert(&mut t)?;
            let positive = abs_new == new_amt;
            let memo = format!("Payment - {pat_name}");
            let mut dep = JournalEntry {
                account_num: new_acct,
                check_number: "DEP".into(),
                date_displayed: pay_date,
                memo: memo.clone(),
                splits: self.account_descript(income)?,
                transaction_num: t.transaction_num,
                sec_user_num_entry: user,
                sec_user_num_edit: user,
                ..Default::default()
            };
            if positive {
                dep.debit_amt = new_amt;
            } else {
                dep.credit_amt = abs_new;
            }
            self.insert_journal_entry(&mut dep)?;
            let mut inc = JournalEntry {
                account_num: income,
                check_number: "DEP".into(),
                date_displayed: pay_date,
                memo,
                splits: self.account_descript(new_acct)?,
                transaction_num: t.transaction_num,
                sec_user_num_entry: user,
                sec_user_num_edit: user,
                ..Default::default()
            };
            if positive {
                inc.credit_amt = new_amt;
            } else {
                inc.debit_amt = abs_new;
            }
            self.insert_journal_entry(&mut inc)?;
            return Ok(());
        };
        let entries = self.journal_for_trans(t.transaction_num)?;
        let sign_changed = (old_amt < 0.0 && new_amt > 0.0) || (old_amt > 0.0 && new_amt < 0.0);
        let (old_acct, debit, credit) = self.linked_pair(&entries, old_amt, 2)?;
        if new_acct == 0 {
            return self.transaction_delete_linked(&t);
        }
        let (Some(di), Some(ci)) = (debit, credit) else { return Ok(()) };
        let acct_changed = new_acct != -1 && old_acct != new_acct;
        let (mut jd, mut jc) = (entries[di].clone(), entries[ci].clone());
        if amt_changed {
            if sign_changed {
                jd.debit_amt = 0.0;
                jd.credit_amt = abs_new;
                jc.debit_amt = abs_new;
                jc.credit_amt = 0.0;
            } else {
                jd.debit_amt = abs_new;
                jc.credit_amt = abs_new;
            }
        }
        if acct_changed {
            if jd.account_num == old_acct {
                jd.account_num = new_acct;
            }
            if jc.account_num == old_acct {
                jc.account_num = new_acct;
            }
        }
        for (new, old) in [(jd, &entries[di]), (jc, &entries[ci])] {
            if new.debit_amt < 0.0 || new.credit_amt < 0.0 {
                return fail("Error. Credit and debit must both be positive.");
            }
            let mut n = new.clone();
            n.sec_user_num_edit = user;
            self.db.update(&n, old)?;
        }
        Ok(())
    }

    /// JournalEntries.GetForTrans (no ORDER BY: read as 24.3 reads it).
    fn journal_for_trans(&mut self, transaction_num: i64) -> Result<Vec<JournalEntry>> {
        Ok(self.db.query_text::<JournalEntry>(&format!("SELECT * FROM journalentry WHERE TransactionNum={transaction_num}"))?)
    }

    /// JournalEntries.Insert.
    fn insert_journal_entry(&mut self, j: &mut JournalEntry) -> Result<()> {
        if j.debit_amt < 0.0 || j.credit_amt < 0.0 {
            return fail("Error. Credit and debit must both be positive.");
        }
        self.db.insert(j)?;
        Ok(())
    }
}
