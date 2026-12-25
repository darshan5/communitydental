//! What is still owed on each charge of a patient (ProcExtended, AccountEntry and
//! AccountModules.GetListUnpaidAccountCharges in 24.3), for the procedure picker and the payment window.
use crate::{Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// The three ways FormProcSelect can count credits (CreditCalcType).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditCalc {
    /// "Include all credits": unattached credits are applied to the oldest charges first.
    IncludeAll,
    /// "Only allocated credits".
    AllocatedOnly,
    /// "Exclude all credits".
    ExcludeAll,
}

fn paid_status(s: ClaimProcStatus) -> bool {
    matches!(s, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim)
}

fn est_status(s: ClaimProcStatus) -> bool {
    matches!(s, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist)
}

/// A procedure with everything attached to it (ProcExtended).
#[derive(Clone, Debug, Default)]
pub struct ProcExt {
    pub proc: Procedure,
    pub adjustments: Vec<Adjustment>,
    pub splits: Vec<PaySplit>,
    pub claim_procs: Vec<ClaimProc>,
    /// Pay plan credits; for dynamic plans only the principal is set.
    pub pay_plan_credits: Vec<f64>,
}

impl ProcExt {
    pub fn negative_adj_total(&self) -> f64 {
        self.adjustments.iter().filter(|a| a.adj_amt < 0.0).map(|a| a.adj_amt).sum()
    }
    pub fn positive_adj_total(&self) -> f64 {
        self.adjustments.iter().filter(|a| a.adj_amt > 0.0).map(|a| a.adj_amt).sum()
    }
    pub fn ins_pay_total(&self) -> f64 {
        self.claim_procs.iter().filter(|c| paid_status(c.status)).map(|c| c.ins_pay_amt).sum()
    }
    pub fn write_off_total(&self) -> f64 {
        self.claim_procs.iter().filter(|c| paid_status(c.status)).map(|c| c.write_off).sum()
    }
    pub fn write_off_est_total(&self) -> f64 {
        self.claim_procs
            .iter()
            .filter(|c| est_status(c.status))
            .map(|c| if c.write_off_est_override == -1.0 { if c.write_off_est == -1.0 { 0.0 } else { c.write_off_est } } else { c.write_off_est_override })
            .sum()
    }
    pub fn ins_est_total(&self) -> f64 {
        self.claim_procs
            .iter()
            .filter(|c| est_status(c.status))
            .map(|c| if c.ins_est_total_override == -1.0 { if c.ins_est_total == -1.0 { 0.0 } else { c.ins_est_total } } else { c.ins_est_total_override })
            .sum()
    }
    /// Splits on a payment plan don't count: the plan's credit pays the procedure.
    pub fn pay_split_total(&self) -> f64 {
        self.splits.iter().filter(|s| s.pay_plan_num == 0).map(|s| s.split_amt).sum()
    }
    pub fn pay_plan_credit_total(&self) -> f64 {
        self.pay_plan_credits.iter().sum()
    }
    pub fn amount_original(&self) -> f64 {
        crate::appt_edit::quantity(&self.proc) * self.proc.proc_fee
    }
    /// AmountStart (and AmountEnd, with no splits of a payment being edited).
    pub fn amount_end(&self) -> f64 {
        let mut amt = self.amount_original();
        amt += self.positive_adj_total() + self.negative_adj_total();
        amt -= self.ins_est_total();
        amt -= self.ins_pay_total();
        amt -= self.pay_plan_credit_total();
        amt -= self.pay_split_total();
        amt -= self.write_off_est_total();
        amt -= self.write_off_total();
        amt
    }
}

#[derive(Clone, Debug)]
pub enum EntryKind {
    Proc(Box<ProcExt>),
    Adjustment(Adjustment),
    PayPlanCharge(PayPlanCharge),
}

/// One charge and what is left of it (AccountEntry).
#[derive(Clone, Debug)]
pub struct AccountEntry {
    pub kind: EntryKind,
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
}

/// CompareDecimal's epsilon.
pub const EPS: f64 = 0.0000001;

pub fn is_zero(x: f64) -> bool {
    x.abs() <= EPS
}

pub fn le_zero(x: f64) -> bool {
    x < -EPS || x.abs() <= EPS
}

impl AccountEntry {
    fn from_proc(p: ProcExt) -> AccountEntry {
        let (orig, end) = (p.amount_original(), p.amount_end());
        AccountEntry {
            date: p.proc.proc_date,
            pri_key: p.proc.proc_num,
            pat_num: p.proc.pat_num,
            prov_num: p.proc.prov_num,
            clinic_num: p.proc.clinic_num,
            // 24.3 reads these from the tag's type, which a ProcExtended is not among: 0.
            proc_num: 0,
            adj_num: 0,
            amount_original: orig,
            amount_available: orig,
            amount_end: end,
            kind: EntryKind::Proc(Box::new(p)),
        }
    }

    fn from_adj(a: &Adjustment) -> AccountEntry {
        AccountEntry {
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
            kind: EntryKind::Adjustment(a.clone()),
        }
    }

    fn from_charge(c: &PayPlanCharge) -> AccountEntry {
        let amt = c.principal + c.interest;
        // GetProcNumFromTag / GetAdjNumFromTag for a charge: its link.
        let proc_num = if c.link_type == PayPlanLinkType::Procedure && c.f_key > 0 { c.f_key } else { c.proc_num };
        let adj_num = if c.link_type == PayPlanLinkType::Adjustment && c.f_key > 0 { c.f_key } else { 0 };
        AccountEntry {
            date: c.charge_date,
            pri_key: c.pay_plan_charge_num,
            pat_num: c.pat_num,
            prov_num: c.prov_num,
            clinic_num: c.clinic_num,
            proc_num,
            adj_num,
            amount_original: amt,
            amount_available: amt,
            amount_end: amt,
            kind: EntryKind::PayPlanCharge(c.clone()),
        }
    }
}

/// The patient's data FormProcSelect loads.
#[derive(Clone, Debug, Default)]
pub struct ChargeData {
    pub procs: Vec<Procedure>,
    pub adjustments: Vec<Adjustment>,
    pub splits: Vec<PaySplit>,
    pub claim_procs: Vec<ClaimProc>,
    pub pay_plan_charges: Vec<PayPlanCharge>,
    pub ins_pay_totals: Vec<ClaimProc>,
    pub pay_plan_links: Vec<PayPlanLink>,
}

impl Session {
    /// Procedures.GetCompleteForPats for one patient: completed procedures, with those on the patient's payment plans
    /// (as guarantor), oldest first.
    pub fn complete_procs_for_pat(&mut self, pat_num: i64) -> Result<Vec<Procedure>> {
        let mut filter = format!("procedurelog.PatNum IN ({pat_num})");
        let plans: Vec<i64> = self.db.rows(&format!("SELECT PayPlanNum FROM payplan WHERE Guarantor IN ({pat_num})"), ())?.iter().map(|r| r[0].as_i64()).collect();
        if !plans.is_empty() {
            let list = plans.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT ProcNum FROM payplancharge WHERE PayPlanNum IN ({list}) AND ProcNum!=0 UNION SELECT FKey ProcNum FROM payplanlink WHERE PayPlanNum IN ({list}) AND LinkType={} AND FKey!=0",
                PayPlanLinkType::Procedure.0
            );
            let procs: Vec<String> = self.db.rows(&sql, ())?.iter().map(|r| r[0].as_i64().to_string()).collect();
            if !procs.is_empty() {
                filter += &format!(" OR procedurelog.ProcNum IN({})", procs.join(","));
            }
        }
        let mut procs = self.db.query::<Procedure>(&format!(" SELECT procedurelog.* FROM procedurelog WHERE ProcStatus = {} AND ({filter}) ORDER BY ProcDate ", ProcStat::C.0), ())?;
        // Then 24.3 sorts them with ProcedureLogic.CompareProcedures (a total order, ending with the number).
        let order: std::collections::HashMap<i64, i32> = self.db.select::<Def>("WHERE Category = ?", (DefCat::TxPriorities.0,))?.into_iter().map(|d| (d.def_num, d.item_order)).collect();
        let codes: std::collections::HashMap<i64, String> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c.proc_code)).collect();
        procs.sort_by(|x, y| crate::treat_plan::compare_procedures(x, y, &order, &codes));
        Ok(procs)
    }

    /// What FormProcSelect_Load reads for one patient (TP procedures left out, as from the adjustment window).
    pub fn charge_data(&mut self, pat_num: i64) -> Result<ChargeData> {
        self.charge_data_tp(pat_num, false)
    }

    /// FormProcSelect_Load with the treatment-planned procedures too (PrePayAllowedForTpProcs and
    /// doShowTreatmentPlanProcs, as the Pay Split window opens it).
    pub fn charge_data_tp(&mut self, pat_num: i64, with_tp: bool) -> Result<ChargeData> {
        let mut procs = self.complete_procs_for_pat(pat_num)?;
        if with_tp {
            procs.extend(self.procs_for_status(&[pat_num], ProcStat::TP)?);
        }
        procs.retain(|p| p.pat_num == pat_num);
        let adjustments = self.db.query::<Adjustment>(&format!("SELECT * FROM adjustment WHERE PatNum IN({pat_num}) "), ())?;
        let plans: Vec<i64> = self.db.rows(&format!("SELECT PayPlanNum FROM payplan WHERE Guarantor={pat_num}"), ())?.iter().map(|r| r[0].as_i64()).collect();
        let pay_plan_charges = if plans.is_empty() {
            vec![]
        } else {
            let list = plans.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
            self.db.query::<PayPlanCharge>(
                &format!(
                    "SELECT payplancharge.* FROM payplan INNER JOIN payplancharge ON payplancharge.PayPlanNum = payplan.PayPlanNum AND payplancharge.ChargeDate <= CURDATE() \
                     WHERE payplan.Guarantor={pat_num} AND payplan.PayPlanNum IN({list}) AND payplan.PlanNum = 0 "
                ),
                (),
            )?
        };
        let splits = self.db.query::<PaySplit>(&format!("SELECT * FROM paysplit WHERE PatNum IN({pat_num})"), ())?;
        let ins_pay_totals = self.db.query::<ClaimProc>(
            &format!(
                "SELECT * from claimproc WHERE PatNum IN({pat_num}) AND ProcNum=0 AND (InsPayAmt!=0 OR WriteOff!=0) AND Status IN ({},{},{})",
                ClaimProcStatus::Received.0,
                ClaimProcStatus::Supplemental.0,
                ClaimProcStatus::CapClaim.0
            ),
            (),
        )?;
        let nums = procs.iter().map(|p| p.proc_num.to_string()).collect::<Vec<_>>().join(",");
        let (claim_procs, pay_plan_links) = if procs.is_empty() {
            (vec![], vec![])
        } else {
            (
                self.db.query::<ClaimProc>(&format!("SELECT * FROM claimproc WHERE ProcNum IN({nums})"), ())?,
                self.db.query::<PayPlanLink>(&format!("SELECT * FROM payplanlink WHERE payplanlink.FKey IN ({nums}) AND payplanlink.LinkType={} ", PayPlanLinkType::Procedure.0), ())?,
            )
        };
        Ok(ChargeData { procs, adjustments, splits, claim_procs, pay_plan_charges, ins_pay_totals, pay_plan_links })
    }
}

/// AccountModules.GetListUnpaidAccountCharges (with no payment being edited).
pub fn unpaid_charges(d: &ChargeData, calc: CreditCalc) -> Vec<AccountEntry> {
    let mut list: Vec<AccountEntry> = d
        .procs
        .iter()
        .map(|p| {
            AccountEntry::from_proc(ProcExt {
                proc: p.clone(),
                adjustments: d.adjustments.iter().filter(|a| a.proc_num == p.proc_num).cloned().collect(),
                splits: d.splits.iter().filter(|s| s.proc_num == p.proc_num).cloned().collect(),
                claim_procs: d.claim_procs.iter().filter(|c| c.proc_num == p.proc_num).cloned().collect(),
                pay_plan_credits: d.pay_plan_charges.iter().filter(|c| c.proc_num == p.proc_num).map(|c| c.principal).collect(),
            })
        })
        .collect();
    // Unattached positive adjustments, less what was split to them.
    for a in d.adjustments.iter().filter(|a| a.proc_num == 0 && a.adj_amt > 0.0) {
        let mut e = AccountEntry::from_adj(a);
        let split: f64 = d.splits.iter().filter(|s| s.adj_num == a.adj_num).map(|s| s.split_amt).sum();
        e.amount_end -= split;
        list.push(e);
    }
    if calc == CreditCalc::IncludeAll {
        list.extend(d.pay_plan_charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit).map(AccountEntry::from_charge));
        list.sort_by_key(|e| e.date);
        let mut credit = 0.0;
        credit -= d.adjustments.iter().filter(|a| a.proc_num == 0 && a.adj_amt < 0.0).map(|a| a.adj_amt).sum::<f64>();
        credit += d.splits.iter().filter(|s| s.proc_num == 0 && s.adj_num == 0).map(|s| s.split_amt).sum::<f64>();
        credit += d.ins_pay_totals.iter().filter(|c| c.proc_num == 0).map(|c| c.ins_pay_amt).sum::<f64>();
        credit += d.pay_plan_charges.iter().filter(|c| c.proc_num == 0 && c.charge_type == PayPlanChargeType::Credit).map(|c| c.principal).sum::<f64>();
        for e in list.iter_mut() {
            if le_zero(credit) {
                break;
            }
            if le_zero(e.amount_end) {
                continue;
            }
            let take = e.amount_end.min(credit);
            e.amount_available -= take;
            e.amount_end -= take;
            credit -= take;
        }
    }
    // Dynamic payment plans link straight to production.
    for link in &d.pay_plan_links {
        let found = list.iter_mut().find(|e| match (&e.kind, link.link_type) {
            (EntryKind::Adjustment(_), PayPlanLinkType::Adjustment) => e.adj_num == link.f_key,
            (EntryKind::Proc(_), PayPlanLinkType::Procedure) => e.pri_key == link.f_key,
            _ => false,
        });
        let Some(e) = found else { continue };
        let mut principal = e.amount_end;
        if link.amount_override > 0.0 {
            principal = link.amount_override.min(e.amount_end);
        }
        e.amount_end -= principal;
        if let EntryKind::Proc(p) = &mut e.kind {
            p.pay_plan_credits.push(principal);
        }
    }
    list.sort_by_key(|e| e.date);
    list
}
