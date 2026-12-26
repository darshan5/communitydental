//! PaymentEdit.AllocateUnearned: moving a family's unearned money onto charges picked by the user (the Account
//! module's Allocate Unearned) or onto a repeating charge's new procedure (RepeatCharges.AllocateUnearned).

use super::{balance, d, gt0, lt0, split_helper, Ae, AeKind};
use crate::{Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// A charge picked to receive unearned money (ListAccountEntriesPayFirst / the repeating charge's procedure).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllocTarget {
    Proc(i64),
    Adj(i64),
    PayPlanCharge(i64),
}

fn le0(x: f64) -> bool {
    !gt0(x)
}

impl Session {
    /// PaymentEdit.AllocateUnearned(payNum, amountUnearned, listAccountEntries, fam, excludeHiddenUnearned): the splits
    /// that take `amount` off the family's unearned money (the matching provider's first) and put it on the targets,
    /// dated `date`. What no unearned entry covers is taken from the prepayment (or treatment plan) unearned type on
    /// provider 0.
    pub fn allocate_unearned_splits(&mut self, pay_num: i64, amount: f64, targets: &[AllocTarget], fam_pat: i64, exclude_hidden: bool, date: NaiveDate) -> Result<Vec<PaySplit>> {
        if le0(amount) || targets.is_empty() {
            return Ok(vec![]);
        }
        let fam = self.family_of(fam_pat)?;
        let guar = fam.first().copied().unwrap_or(fam_pat);
        // ConstructAndLinkChargeCredits(isIncomeTxfr, isAllocateUnearned): the charges and the family's splits as
        // entries, explicitly linked.
        let mut all: Vec<Ae> = self.transfer_entries_window(guar, &fam, 0, &[])?;
        // Implicit linking for AllocateUnearned leaves unearned and unallocated money out; what is left is
        // BalanceAccountEntries over the other charges (treatment-planned procedures never take part).
        let mut implicit: Vec<usize> = (0..all.len()).filter(|&i| !all[i].is_unearned() && !all[i].is_unallocated() && !matches!(all[i].kind, AeKind::Proc { tp: true, .. })).collect();
        // The entries to receive the money go to the end (OrderBy the same entry, ThenBy the same payment plan), so
        // other money prefers the other charges.
        let plan_of = |t: &AllocTarget, s: &mut Session| -> Result<i64> {
            Ok(match *t {
                AllocTarget::PayPlanCharge(n) => s.db.select_one::<PayPlanCharge>(n)?.map_or(0, |c| c.pay_plan_num),
                _ => 0,
            })
        };
        let mut target_plans = vec![];
        for t in targets {
            target_plans.push(plan_of(t, self)?);
        }
        let same = |e: &Ae| {
            targets.iter().any(|t| match *t {
                AllocTarget::Proc(n) => matches!(e.kind, AeKind::Proc { .. }) && e.pri_key == n,
                AllocTarget::Adj(n) => matches!(e.kind, AeKind::Adj { .. }) && e.pri_key == n,
                AllocTarget::PayPlanCharge(_) => false,
            })
        };
        let same_plan = |e: &Ae| target_plans.iter().any(|&p| p > 0 && p == e.pay_plan_num);
        implicit.sort_by_key(|&i| (same(&all[i]), same_plan(&all[i])));
        balance(&mut all, &implicit);
        let cfg = self.transfer_cfg()?;
        // The entries matching what was picked, in the order picked.
        let mut alloc: Vec<usize> = vec![];
        for t in targets {
            for (i, e) in all.iter().enumerate() {
                let hit = match *t {
                    AllocTarget::Proc(n) => n > 0 && e.proc_num == n,
                    AllocTarget::Adj(n) => n > 0 && e.adj_num == n,
                    AllocTarget::PayPlanCharge(n) => n > 0 && e.pay_plan_charge_num == n,
                };
                if hit {
                    alloc.push(i);
                }
            }
        }
        let hidden: Vec<i64> = if exclude_hidden {
            self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|x| x.item_value == "X").map(|x| x.def_num).collect()
        } else {
            vec![]
        };
        let unearned: Vec<usize> = (0..all.len()).filter(|&i| all[i].is_unearned() && le0(all[i].amount_end) && !hidden.contains(&all[i].unearned_type)).collect();
        let mut out = vec![];
        let mut remaining = amount;
        let first_pass: Vec<usize> = alloc.iter().copied().filter(|&i| gt0(all[i].amount_end)).collect();
        for a in first_pass {
            if le0(remaining) {
                break;
            }
            // OrderByDescending(ProvNum == the entry's provider): stable.
            let mut order = unearned.clone();
            order.sort_by_key(|&u| all[u].prov_num != all[a].prov_num);
            for u in order {
                if le0(remaining) || le0(all[a].amount_end) {
                    break;
                }
                if !lt0(all[u].amount_end) {
                    continue;
                }
                let amt = all[u].amount_end.abs().min(all[a].amount_end).min(remaining);
                let mut off = split_helper(&all[u], -amt, date, all[u].unearned_type, &cfg);
                off.pay_num = pay_num;
                let mut on = split_helper(&all[a], amt, date, 0, &cfg);
                on.pay_num = pay_num;
                out.push(off);
                out.push(on);
                all[u].amount_end = d(all[u].amount_end + amt);
                all[a].amount_end = d(all[a].amount_end - amt);
                remaining -= amt;
            }
        }
        let prepay: i64 = self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let tp_type: i64 = self.db.pref("TpUnearnedType")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        for &a in &alloc {
            if le0(remaining) {
                break;
            }
            if le0(all[a].amount_end) {
                continue;
            }
            let unearned_type = if matches!(all[a].kind, AeKind::Proc { tp: true, .. }) { tp_type } else { prepay };
            let amt = remaining.min(all[a].amount_end);
            out.push(PaySplit { date_pay: date, pat_num: all[a].pat_num, pay_num, split_amt: -amt, unearned_type, ..Default::default() });
            let mut on = split_helper(&all[a], amt, date, 0, &cfg);
            on.pay_num = pay_num;
            out.push(on);
            remaining -= amt;
            all[a].amount_end = d(all[a].amount_end - amt);
        }
        Ok(out)
    }
}
