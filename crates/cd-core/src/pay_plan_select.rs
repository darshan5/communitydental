//! FormPayPlanSelect for patient payment plans: the grid of plans to attach a split (or a payment saved without
//! splits) to, as 24.3 fills it.
use crate::account::f2;
use crate::{Result, Session};
use cd_model::*;

/// A row of the grid: the plan, its cells (date, patient, category, total cost, balance, due now, active) and
/// whether it is closed (hidden while "Show Active Only" is checked).
#[derive(Clone, Debug, Default)]
pub struct PlanSelectRow {
    pub pay_plan_num: i64,
    pub cells: Vec<String>,
    pub is_closed: bool,
}

/// The rows the grid shows: closed plans are left out while "Show Active Only" is checked (unchecked when it opens).
pub fn visible_rows(rows: &[PlanSelectRow], active_only: bool) -> Vec<&PlanSelectRow> {
    rows.iter().filter(|r| !(active_only && r.is_closed)).collect()
}

impl Session {
    /// FormPayPlanSelect.FillGrid for the plans given, in their order.
    pub fn pay_plan_select_rows(&mut self, plans: &[PayPlan]) -> Result<Vec<PlanSelectRow>> {
        if plans.is_empty() {
            return Ok(vec![]);
        }
        let nums = plans.iter().map(|p| p.pay_plan_num.to_string()).collect::<Vec<_>>().join(",");
        // PayPlanCharges.GetForPayPlans and PaySplits.GetForPayPlans.
        let charges = self.db.query::<PayPlanCharge>(&format!("SELECT * FROM payplancharge WHERE PayPlanNum IN ({nums}) ORDER BY ChargeDate"), ())?;
        let splits = self.db.query::<PaySplit>(&format!("SELECT paysplit.* FROM paysplit WHERE paysplit.PayPlanNum IN ({nums}) ORDER BY DatePay"), ())?;
        let today = self.today();
        let mut out = vec![];
        for plan in plans {
            let pat = self.db.select_one::<Patient>(plan.pat_num)?.unwrap_or_default();
            let category = if plan.plan_category == 0 {
                "None".to_string()
            } else {
                self.db.select_one::<Def>(plan.plan_category)?.map(|d| d.item_name).unwrap_or_default()
            };
            let mine: Vec<PayPlanCharge> = charges.iter().filter(|c| c.pay_plan_num == plan.pay_plan_num).cloned().collect();
            let debit = |c: &&PayPlanCharge| c.charge_type == PayPlanChargeType::Debit;
            let paid: f64 = splits.iter().filter(|s| s.pay_plan_num == plan.pay_plan_num).map(|s| s.split_amt).sum();
            // PayPlans.GetTotalCost: the debits made, and for a dynamic plan the charges still expected.
            let mut total: f64 = mine.iter().filter(debit).map(|c| c.principal + c.interest).sum();
            if plan.is_dynamic {
                total += self.dyn_expected_total(plan, &mine)?;
            }
            // PayPlans.GetBalance and GetDueNow.
            let mut balance = 0.0;
            let mut due = 0.0;
            for c in mine.iter().filter(debit) {
                balance += c.principal;
                if c.charge_date <= today {
                    balance += c.interest;
                    due += c.principal + c.interest;
                }
            }
            balance -= paid;
            due -= paid;
            out.push(PlanSelectRow {
                pay_plan_num: plan.pay_plan_num,
                cells: vec![
                    crate::format::short_date_raw(plan.pay_plan_date),
                    format!("{}, {}", pat.l_name, pat.f_name),
                    category,
                    f2(total),
                    f2(balance),
                    f2(due),
                    if plan.is_closed { String::new() } else { "X".into() },
                ],
                is_closed: plan.is_closed,
            });
        }
        Ok(out)
    }
}
