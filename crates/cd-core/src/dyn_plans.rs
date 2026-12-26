//! Dynamic payment plans (FormPayPlanDynamic and the dynamic parts of PayPlanEdit): production linked to the plan,
//! terms, the expected charges, charges issued as they come due, Save, Delete and Cancel, as 24.3 does them.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use cd_model::*;

use crate::pay_plans::{next_period_date, period_payment, period_rate};
use crate::{security_log, Result, Session};

fn fail<T>(msg: impl Into<String>) -> Result<T> {
    Err(crate::Error(msg.into()))
}

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this payment plan."))
}

const EPS: f64 = 0.0000001;

/// Money as C# decimal keeps it: to the cent.
fn cents(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Math.Round(double, 2) in .NET Framework (halves to even).
pub(crate) fn math_round2(x: f64) -> f64 {
    let v = x * 100.0;
    let mut flr = (v + 0.5).floor();
    if flr == v + 0.5 && flr % 2.0 != 0.0 {
        flr -= 1.0;
    }
    flr / 100.0
}

/// PayPlanProductionEntry: a procedure or adjustment linked to the plan.
#[derive(Clone, Debug)]
pub struct ProdEntry {
    pub link: PayPlanLink,
    pub amount_original: f64,
    pub amount_override: f64,
    pub amount_remaining: f64,
    pub production_date: NaiveDate,
    pub credit_date: NaiveDateTime,
    pub pri_key: i64,
    pub prov_num: i64,
    pub clinic_num: i64,
    pub pat_num: i64,
    pub description: String,
    pub link_type: PayPlanLinkType,
    pub is_completed: bool,
    pub proc: Option<Procedure>,
}

impl ProdEntry {
    /// GetAmountAttached.
    pub fn attached(&self) -> f64 {
        if self.amount_override.abs() > EPS { self.amount_override } else { self.amount_original }
    }
}

/// PayPlanEdit.OrderDynamicPayPlanProductionEntries.
fn order_prod(x: &ProdEntry, y: &ProdEntry) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let tp = |e: &ProdEntry| e.link_type == PayPlanLinkType::Procedure && !e.is_completed;
    if tp(x) && !tp(y) {
        return Greater;
    }
    if tp(y) && !tp(x) {
        return Less;
    }
    if x.production_date != y.production_date {
        return x.production_date.cmp(&y.production_date);
    }
    if x.link_type != y.link_type {
        // Procedure 1, Adjustment 2, OrthoCase 3 sort by type descending among themselves.
        if x.link_type.0 <= 3 && y.link_type.0 <= 3 {
            return y.link_type.0.cmp(&x.link_type.0);
        }
        return x.link_type.0.cmp(&y.link_type.0);
    }
    x.pri_key.cmp(&y.pri_key)
}

/// PayPlanTerms for a dynamic plan.
#[derive(Clone, Debug, Default)]
pub struct DynTerms {
    pub apr: f64,
    pub date_interest_start: NaiveDate,
    pub date_agreement: NaiveDate,
    pub date_first_payment: NaiveDate,
    pub down_payment: f64,
    /// PayPlanFrequency.
    pub frequency: i64,
    pub period_payment: f64,
    pub tp_option: DynamicPayPlanTPOptions,
    pub principal_amount: f64,
    pub are_terms_valid: bool,
    pub note: String,
}

/// DynamicPaymentPlanModuleData.
#[derive(Clone, Debug)]
pub struct DynView {
    pub plan: PayPlan,
    pub old: PayPlan,
    pub is_new: bool,
    pub patient: Patient,
    pub family: Vec<i64>,
    pub amount_paid: f64,
    pub charges_db: Vec<PayPlanCharge>,
    pub links: Vec<PayPlanLink>,
    pub prod: Vec<ProdEntry>,
    pub splits: Vec<PaySplit>,
    pub splits_for_charges: Vec<PaySplit>,
    pub expected: Vec<PayPlanCharge>,
    pub total_interest: f64,
    pub categories: Vec<Def>,
    /// Create Schedule has been used since the terms changed (_createdSchedule).
    pub created_schedule: bool,
    /// Permanent Lock checked in the window.
    pub lock_checked: bool,
    /// The window's (disabled) signature box, and _isSigOldValid.
    pub sig_box: crate::pay_plans::sheet::PpSigBox,
    pub sig_old_valid: bool,
}

impl DynView {
    /// _sumAttachedProduction.
    pub fn sum_attached(&self) -> f64 {
        cents(self.prod.iter().map(|p| if p.amount_override == 0.0 { p.amount_original } else { p.amount_override }).sum())
    }
}

/// The window's boxes.
#[derive(Clone, Debug, Default)]
pub struct DynFields {
    pub date: String,
    pub date_first_pay: String,
    pub down_payment: String,
    pub apr: String,
    pub interest_delay: String,
    pub date_interest_start: String,
    pub pay_count: String,
    pub period_payment: String,
    pub total_principal: String,
    pub completed_amt: String,
    pub note: String,
    pub category: i64,
    pub frequency: i64,
    /// DynamicPayPlanTPOptions: 1 await complete, 2 treat as complete.
    pub tp_option: i64,
    pub exclude_past: bool,
}

/// One account entry the production picker offers (FormProdSelect).
#[derive(Clone, Debug)]
pub struct ProdChoice {
    pub proc: Option<Procedure>,
    pub adj: Option<Adjustment>,
    pub date: NaiveDate,
    pub prov_num: i64,
    pub prov_abbr: String,
    pub clinic_num: i64,
    pub status: String,
    pub description: String,
    pub amount_original: f64,
    pub amount_end: f64,
}

/// A row of the charges grid (grouped by date) or the production grid.
#[derive(Clone, Debug)]
pub struct DynRow {
    pub cells: Vec<String>,
    pub future: bool,
    pub totals_line: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DynTotals {
    pub rows: Vec<DynRow>,
    pub principal: String,
    pub interest: String,
    pub due: String,
    pub payment: String,
    pub balance: String,
    pub total_cost: String,
    pub accumulated_due: String,
    pub princ_paid: String,
}

fn pin(t: &str) -> f64 {
    t.trim().replace(',', "").parse().unwrap_or(0.0)
}

fn n2(x: f64) -> String {
    let s = format!("{:.2}", x.abs());
    let (int, dec) = s.split_once('.').unwrap_or((&s, "00"));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}.{dec}", if x < 0.0 && s != "0.00" { "-" } else { "" })
}

/// PayPlanEdit.CalcPeriodsForFrequency: how many periods have started before today.
fn periods_for_frequency(first: NaiveDate, frequency: i64, today: NaiveDate) -> i64 {
    if first.year() <= 1 {
        return 0;
    }
    let mut n = 0;
    match frequency {
        2 => {
            let mut d = first;
            while today > d {
                d = next_period_date(d, 1, 2);
                n += 1;
            }
        }
        _ => {
            while today > next_period_date(first, n, frequency) {
                n += 1;
            }
        }
    }
    n
}

impl Session {
    /// The Payment Plan button's Dynamic Payment Plan (PayPlanHelper with PayPlanModes.Dynamic): the plan is inserted
    /// first, then its window opens as new; Cancel deletes it again.
    pub fn dyn_plan_new(&mut self, pat_num: i64) -> Result<(DynView, DynFields)> {
        self.require(EnumPermType::PayPlanEdit)?;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let mut plan = PayPlan { pat_num, guarantor: pat.guarantor, pay_plan_date: self.today(), is_dynamic: true, charge_frequency: PayPlanFrequency(3), ..Default::default() };
        self.db.insert(&mut plan)?;
        let plan = self.db.select_one::<PayPlan>(plan.pay_plan_num)?.unwrap_or(plan);
        self.dyn_plan_view(plan, true)
    }

    /// Double-click on a dynamic plan's ledger row: charges due are issued first, as the window does on load.
    pub fn dyn_plan_open(&mut self, pay_plan_num: i64) -> Result<(DynView, DynFields)> {
        let Some(plan) = self.db.select_one::<PayPlan>(pay_plan_num)? else { return fail("This payment plan has been deleted by another user.") };
        self.dyn_issue_charges_due(&plan)?;
        self.dyn_plan_view(plan, false)
    }

    fn dyn_plan_view(&mut self, plan: PayPlan, is_new: bool) -> Result<(DynView, DynFields)> {
        if !self.db.select::<OrthoPlanLink>("WHERE FKey = ? AND LinkType = 1", (plan.pay_plan_num,))?.is_empty() {
            return not_built("Dynamic payment plans for ortho cases");
        }
        let patient = self.db.select_one::<Patient>(plan.pat_num)?.unwrap_or_default();
        let family = self.family_of(plan.pat_num)?;
        let categories = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::PayPlanCategories.0,))?;
        let mut v = DynView {
            old: plan.clone(),
            plan,
            is_new,
            patient,
            family,
            amount_paid: 0.0,
            charges_db: vec![],
            links: vec![],
            prod: vec![],
            splits: vec![],
            splits_for_charges: vec![],
            expected: vec![],
            total_interest: 0.0,
            categories,
            created_schedule: true,
            lock_checked: false,
            sig_box: Default::default(),
            sig_old_valid: false,
        };
        self.dyn_load(&mut v)?;
        let shown = self.pay_plan_sig_shown(&v.plan)?;
        v.sig_box.fill(shown);
        v.sig_old_valid = !v.plan.signature.is_empty() && !v.sig_box.invalid && !v.sig_box.blank();
        v.lock_checked = v.plan.is_locked;
        let p = &v.plan;
        // SetTermsFromDb.
        let mut f = DynFields {
            date: crate::format::short_date(p.pay_plan_date),
            down_payment: format!("{:.2}", p.down_payment),
            apr: p.apr.to_string(),
            period_payment: format!("{:.2}", p.pay_amt),
            completed_amt: format!("{:.2}", p.completed_amt),
            note: p.note.clone(),
            category: p.plan_category,
            frequency: match p.charge_frequency.0 {
                0..=4 => p.charge_frequency.0,
                _ => 3,
            },
            tp_option: if p.dynamic_pay_plan_tp_option.0 == 2 { 2 } else { 1 },
            exclude_past: self.db.pref("PayPlansExcludePastActivity")?.as_deref() == Some("1"),
            ..Default::default()
        };
        if is_new {
            f.date_first_pay = crate::format::short_date(crate::pay_plans::add_months_pub(self.today(), 1));
            let sum = v.sum_attached();
            f.total_principal = if sum != 0.0 { format!("{sum:.2}") } else { String::new() };
        } else {
            f.date_first_pay = crate::format::short_date(p.date_pay_plan_start);
            if p.date_interest_start.year() >= 1880 {
                f.date_interest_start = crate::format::short_date(p.date_interest_start);
            }
            f.total_principal = format!("{:.2}", v.sum_attached());
        }
        if pin(&f.apr) == 0.0 {
            f.date_interest_start.clear();
            f.interest_delay.clear();
        }
        Ok((v, f))
    }

    /// GetDynamicPaymentPlanModuleData.
    fn dyn_load(&mut self, v: &mut DynView) -> Result<()> {
        let num = v.plan.pay_plan_num;
        v.amount_paid = self.db.rows("SELECT SUM(paysplit.SplitAmt) FROM paysplit WHERE paysplit.PayPlanNum = ? GROUP BY paysplit.PayPlanNum", (num,))?.first().map_or(0.0, |r| r[0].as_f64());
        let mut charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (num,))?;
        charges.sort_by(|a, b| a.charge_date.cmp(&b.charge_date).then(a.pay_plan_charge_num.cmp(&b.pay_plan_charge_num)));
        v.charges_db = charges;
        v.links = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (num,))?;
        v.prod = self.production_for_links(&v.links)?;
        crate::dotnet_sort::sort_by(&mut v.prod, order_prod);
        v.splits = self.db.select::<PaySplit>("WHERE PayPlanNum = ?", (num,))?;
        let nums: Vec<i64> = v.charges_db.iter().map(|c| c.pay_plan_charge_num).collect();
        v.splits_for_charges = v.splits.iter().filter(|s| nums.contains(&s.pay_plan_charge_num)).cloned().collect();
        let terms = self.dyn_terms_of(&v.plan, &v.links)?;
        v.expected = self.dyn_schedule(&v.plan, v.is_new, &terms, &v.charges_db, &v.links, &v.splits)?;
        v.total_interest = v.expected.iter().map(|c| c.interest).sum();
        Ok(())
    }

    /// PayPlanProductionEntry.GetProductionForLinks.
    pub(crate) fn production_for_links(&mut self, links: &[PayPlanLink]) -> Result<Vec<ProdEntry>> {
        let mut out = vec![];
        let codes: std::collections::HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let adj_types: std::collections::HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::AdjTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let sales_tax = self.db.pref("SalesTaxDoAutomate")?.as_deref() == Some("1");
        let tax_percent: f64 = self.db.pref("SalesTaxPercentage")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0.0);
        for l in links {
            if l.link_type == PayPlanLinkType::Procedure {
                let Some(p) = self.db.select_one::<Procedure>(l.f_key)? else { continue };
                let cps = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (p.proc_num,))?;
                let adjs: Vec<Adjustment> = self.db.select::<Adjustment>("WHERE ProcNum = ?", (p.proc_num,))?.into_iter().filter(|a| a.pat_num == p.pat_num && a.prov_num == p.prov_num && a.clinic_num == p.clinic_num).collect();
                let splits = self.db.select::<PaySplit>("WHERE ProcNum = ?", (p.proc_num,))?;
                // ClaimProcs.GetPatPortion with the procedure's own adjustments.
                let mut port = p.proc_fee * crate::appt_edit::quantity(&p);
                for c in cps.iter().filter(|c| c.status != ClaimProcStatus::Preauth) {
                    if matches!(c.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist) {
                        let wo = if c.write_off_est_override != -1.0 { c.write_off_est_override } else if c.write_off_est != -1.0 { c.write_off_est } else { 0.0 };
                        port -= c.ins_pay_est + wo;
                    }
                    if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim) {
                        port -= c.ins_pay_amt + c.write_off;
                    }
                }
                port += adjs.iter().map(|a| a.adj_amt).sum::<f64>();
                port = math_round2(port);
                if p.proc_status == ProcStat::TP {
                    // Completed procedures carry their sales tax as an adjustment; planned ones get the estimate
                    // added here (ClaimProcs.ComputeSalesTax, isEstimate).
                    if sales_tax && codes.get(&p.code_num).is_some_and(|c| c.is_taxed) {
                        let mut write_off = 0.0;
                        for c in cps.iter().filter(|c| c.proc_num == p.proc_num) {
                            if c.status == ClaimProcStatus::Estimate {
                                if c.write_off_est_override != -1.0 {
                                    write_off += c.write_off_est_override;
                                } else if c.write_off_est != -1.0 {
                                    write_off += c.write_off_est;
                                }
                            } else if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::NotReceived) && c.write_off != -1.0 {
                                write_off += c.write_off;
                            }
                        }
                        port += math_round2((p.proc_fee - write_off) * (tax_percent / 100.0));
                    }
                    port -= p.discount_plan_amt;
                    port -= p.discount;
                }
                let paid: f64 = splits.iter().filter(|s| s.pay_plan_num == 0 && s.pay_plan_charge_num == 0).map(|s| s.split_amt).sum();
                let code = codes.get(&p.code_num).cloned().unwrap_or_default();
                let original = cents(port - paid);
                out.push(ProdEntry {
                    link: l.clone(),
                    amount_original: original,
                    amount_override: l.amount_override,
                    amount_remaining: if l.amount_override == 0.0 { original } else { l.amount_override },
                    production_date: p.proc_date,
                    credit_date: l.sec_date_t_entry,
                    pri_key: p.proc_num,
                    prov_num: p.prov_num,
                    clinic_num: p.clinic_num,
                    pat_num: p.pat_num,
                    description: format!("{}: {} - Procedure Status: {}", code.proc_code, crate::payment::proc_description(&code, &p.surf, &p.tooth_num), proc_status_name(p.proc_status)),
                    link_type: PayPlanLinkType::Procedure,
                    is_completed: p.proc_status == ProcStat::C,
                    proc: Some(p),
                });
            } else if l.link_type == PayPlanLinkType::Adjustment {
                let Some(a) = self.db.select_one::<Adjustment>(l.f_key)? else { continue };
                let paid: f64 = self.db.select::<PaySplit>("WHERE AdjNum = ?", (a.adj_num,))?.iter().filter(|s| s.date_pay <= l.sec_date_t_entry.date() && s.pay_plan_num == 0 && s.pay_plan_charge_num == 0).map(|s| s.split_amt).sum();
                let original = cents(a.adj_amt - paid);
                out.push(ProdEntry {
                    link: l.clone(),
                    amount_original: original,
                    amount_override: l.amount_override,
                    amount_remaining: if l.amount_override == 0.0 { original } else { l.amount_override },
                    production_date: a.adj_date,
                    credit_date: l.sec_date_t_entry,
                    pri_key: a.adj_num,
                    prov_num: a.prov_num,
                    clinic_num: a.clinic_num,
                    pat_num: a.pat_num,
                    description: format!("Adjustment - {}", adj_types.get(&a.adj_type).cloned().unwrap_or_default()),
                    link_type: PayPlanLinkType::Adjustment,
                    is_completed: false,
                    proc: None,
                });
            }
        }
        Ok(out)
    }

    /// PayPlanEdit.GetPayPlanTerms.
    pub(crate) fn dyn_terms_of(&mut self, p: &PayPlan, links: &[PayPlanLink]) -> Result<DynTerms> {
        let prod = self.production_for_links(links)?;
        Ok(DynTerms {
            apr: p.apr,
            date_interest_start: p.date_interest_start,
            date_agreement: p.pay_plan_date,
            date_first_payment: p.date_pay_plan_start,
            down_payment: p.down_payment,
            frequency: p.charge_frequency.0,
            period_payment: p.pay_amt,
            tp_option: p.dynamic_pay_plan_tp_option,
            principal_amount: cents(prod.iter().map(|x| if x.amount_override == 0.0 { x.amount_original } else { x.amount_override }).sum()),
            are_terms_valid: true,
            note: p.note.clone(),
        })
    }

    /// PayPlanEdit.CreateDebitChargeDynamic.
    fn dyn_debit(&mut self, plan: &PayPlan, fam: &[i64], prov: i64, clinic: i64, principal: f64, interest: f64, date: NaiveDate, note: &str, f_key: i64, link_type: PayPlanLinkType) -> PayPlanCharge {
        let guarantor = if fam.contains(&plan.guarantor) { plan.pat_num } else { plan.guarantor };
        PayPlanCharge {
            pay_plan_num: plan.pay_plan_num,
            guarantor,
            pat_num: plan.pat_num,
            charge_date: date,
            interest,
            principal,
            note: note.into(),
            charge_type: PayPlanChargeType::Debit,
            prov_num: prov,
            clinic_num: clinic,
            f_key,
            link_type,
            ..Default::default()
        }
    }

    /// PayPlanProductionEntry.GetWithAmountRemaining: the production still to be charged, in the plan's order.
    fn dyn_with_remaining(&mut self, links: &[PayPlanLink], charges_db: &[PayPlanCharge]) -> Result<Vec<ProdEntry>> {
        let mut prod = self.production_for_links(links)?;
        for e in prod.iter_mut() {
            if e.amount_remaining.abs() < EPS {
                continue;
            }
            for c in charges_db.iter().filter(|c| c.link_type == e.link_type && c.f_key == e.pri_key) {
                e.amount_remaining = cents(e.amount_remaining - c.principal.min(e.amount_remaining));
                if e.amount_remaining.abs() < EPS {
                    break;
                }
            }
        }
        prod.retain(|e| e.amount_remaining.abs() >= EPS);
        crate::dotnet_sort::sort_by(&mut prod, order_prod);
        Ok(prod)
    }

    /// PayPlanEdit.ApplyPrepaymentToDynamicPaymentPlan: hidden unearned prepayments are moved onto the charges given
    /// (interest first, then principal) by a $0 income transfer; when closing, what is left goes to regular unearned.
    pub(crate) fn dyn_apply_prepayment(&mut self, pat_num: i64, mut hidden: f64, charges: &[PayPlanCharge], splits: &[PaySplit], pay_plan_num: i64, closing: bool) -> Result<()> {
        if charges.is_empty() && hidden.abs() < EPS {
            return Ok(());
        }
        let prepay_type: i64 = self.db.pref("DynamicPayPlanPrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let prepay_prov = self.db.pref("AllowPrepayProvider")?.as_deref() == Some("1");
        let no_charges_version = self.db.pref("PayPlansVersion")?.as_deref() == Some("4");
        let regular_unearned: i64 = self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let today = self.today();
        let mut transfer: Vec<PaySplit> = vec![];
        for c in charges {
            if hidden <= EPS {
                break;
            }
            let mut interest = c.interest;
            let mut principal = c.principal;
            let paid = |t: PayPlanDebitTypes, unknown: bool| -> f64 {
                splits.iter().filter(|x| x.pay_plan_charge_num != 0 && x.pay_plan_charge_num == c.pay_plan_charge_num && x.pay_plan_debit_type == t && (!unknown || x.unearned_type == 0)).map(|x| x.split_amt).sum()
            };
            let principal_paid = paid(PayPlanDebitTypes::Principal, false);
            let interest_paid = paid(PayPlanDebitTypes::Interest, false);
            let mut unknown = paid(PayPlanDebitTypes::Unknown, true);
            interest -= interest.min(interest_paid);
            if interest.abs() > EPS {
                let u = interest.min(unknown);
                unknown -= u;
                interest -= u;
            }
            principal -= principal.min(principal_paid);
            if principal.abs() > EPS {
                let u = principal.min(unknown);
                unknown -= u;
                principal -= u;
            }
            if interest <= EPS && principal <= EPS {
                continue;
            }
            let split_interest = hidden.min(interest);
            hidden -= split_interest;
            let split_principal = hidden.min(principal);
            hidden -= split_principal;
            // PayPlanEdit.CreateUnearnedTransfer with isForDynamicPaymentPlanBalancing.
            for (amt, t) in [(split_interest, PayPlanDebitTypes::Interest), (split_principal, PayPlanDebitTypes::Principal)] {
                if amt.abs() < EPS {
                    continue;
                }
                let (proc_num, adj_num) = match c.link_type {
                    PayPlanLinkType::Procedure if t != PayPlanDebitTypes::Interest => (c.f_key, 0),
                    PayPlanLinkType::Adjustment if t != PayPlanDebitTypes::Interest => (0, c.f_key),
                    _ => (0, 0),
                };
                let pat = if no_charges_version { c.pat_num } else { c.guarantor };
                transfer.push(PaySplit { adj_num, clinic_num: c.clinic_num, date_pay: today, pat_num: pat, pay_plan_charge_num: c.pay_plan_charge_num, pay_plan_debit_type: t, pay_plan_num: c.pay_plan_num, proc_num, prov_num: c.prov_num, split_amt: amt, ..Default::default() });
                transfer.push(PaySplit {
                    clinic_num: c.clinic_num,
                    date_pay: today,
                    pat_num: pat,
                    pay_plan_num: c.pay_plan_num,
                    prov_num: if prepay_prov { c.prov_num } else { 0 },
                    split_amt: -amt,
                    unearned_type: if prepay_type == 0 { regular_unearned } else { prepay_type },
                    ..Default::default()
                });
            }
        }
        if transfer.is_empty() && !closing {
            return Ok(());
        }
        if transfer.iter().map(|x| x.split_amt).sum::<f64>().abs() > EPS {
            return fail("Applying prepayments to payment plan tried to create a non-zero amount income transfer.");
        }
        let user = self.user.clone();
        let name = self.db.select_one::<Patient>(pat_num)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default();
        let text = format!("Payment created for {name} with payment type 'Income Transfer', amount '$0.00', from the payment plan prepayment processing service.");
        let insert = |s: &mut Session, splits: Vec<PaySplit>| -> Result<()> {
            // Payments.Insert(payment, splits): nothing without splits.
            if splits.is_empty() {
                return Ok(());
            }
            let mut pay = Payment { date_entry: today, pay_date: today, pat_num, process_status: ProcessStat::OfficeProcessed, sec_user_num_entry: user.user_num, ..Default::default() };
            s.db.insert(&mut pay)?;
            for mut x in splits {
                x.pay_num = pay.pay_num;
                x.sec_user_num_entry = user.user_num;
                s.db.insert(&mut x)?;
            }
            security_log::write(&mut s.db, &user, EnumPermType::PaymentCreate, pat_num, &text, 0)?;
            Ok(())
        };
        insert(self, transfer)?;
        if hidden > EPS && pay_plan_num != 0 {
            // CreateUnearnedTransfer moving from hidden unearned to unearned: the amount negated.
            let amt = -hidden;
            let off = PaySplit { clinic_num: 0, date_pay: today, pat_num, pay_plan_num, split_amt: amt, unearned_type: prepay_type, ..Default::default() };
            let un = PaySplit { clinic_num: 0, date_pay: today, pat_num, prov_num: 0, split_amt: -amt, unearned_type: regular_unearned, ..Default::default() };
            insert(self, vec![off, un])?;
        }
        Ok(())
    }

    /// The hidden unearned prepayments on a plan (GetDynamicPayPlanPrepaymentAmount).
    fn dyn_prepaid(&mut self, splits: &[PaySplit]) -> Result<f64> {
        let t: i64 = self.db.pref("DynamicPayPlanPrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        Ok(splits.iter().filter(|s| s.unearned_type == t).map(|s| s.split_amt).sum())
    }

    /// PayPlanEdit.GetListExpectedCharges.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dyn_expected(
        &mut self,
        charges_db: &[PayPlanCharge],
        terms: &mut DynTerms,
        links: &[PayPlanLink],
        splits: &[PaySplit],
        plan: &PayPlan,
        next_period_only: bool,
        for_down_payment: bool,
        down_payments: Option<&[PayPlanCharge]>,
    ) -> Result<Vec<PayPlanCharge>> {
        let today = self.today();
        let fam = self.family_of(plan.pat_num)?;
        let mut charges_count = charges_db.len() as i64;
        let mut period = periods_for_frequency(terms.date_first_payment, terms.frequency, today);
        let mut out: Vec<PayPlanCharge> = vec![];
        let mut prod = self.dyn_with_remaining(links, charges_db)?;
        if let Some(dp) = down_payments {
            for e in prod.iter_mut() {
                e.amount_remaining = cents(e.amount_remaining - dp.iter().filter(|x| x.f_key == e.pri_key && x.link_type == e.link_type).map(|x| x.principal).sum::<f64>());
            }
        }
        let mut not_charged = cents(terms.principal_amount - charges_db.iter().map(|c| c.principal).sum::<f64>());
        if terms.tp_option == DynamicPayPlanTPOptions::AwaitComplete && !for_down_payment {
            let all = self.production_for_links(links)?;
            for (i, e) in all.iter().enumerate() {
                if e.link_type == PayPlanLinkType::Procedure {
                    // 24.3 looks the procedure up by the link at the same index.
                    let Some(l) = links.get(i) else { continue };
                    if let Some(p) = self.db.select_one::<Procedure>(l.f_key)? {
                        if p.proc_status != ProcStat::C {
                            not_charged = cents(not_charged - e.attached());
                        }
                    }
                }
            }
        }
        if charges_db.is_empty() && !for_down_payment {
            not_charged = cents(not_charged - terms.down_payment);
        }
        let mut prev = not_charged;
        while not_charged > 0.0 && charges_count < 2000 {
            let date = next_period_date(terms.date_first_payment, period, terms.frequency);
            let mut interest = self.dyn_interest(not_charged, terms, date, next_period_only, splits, charges_db, &out);
            let mut principal = dyn_principal(not_charged, terms, interest);
            if principal.abs() < EPS {
                break;
            }
            if not_charged > prev && interest > 0.0 {
                terms.are_terms_valid = false;
                return Ok(vec![]);
            }
            prev = not_charged;
            let mut cur_pay = 0.0;
            while (cur_pay - terms.period_payment).abs() > EPS && principal.abs() > EPS && charges_count < 2000 {
                let Some(k) = prod.iter().position(|x| x.amount_remaining > EPS) else { return Ok(out) };
                if prod[k].proc.as_ref().is_some_and(|p| p.proc_status == ProcStat::TP) && terms.tp_option == DynamicPayPlanTPOptions::AwaitComplete && !for_down_payment {
                    prod[k].amount_remaining = 0.0;
                    continue;
                }
                let for_charge = principal.min(prod[k].amount_remaining);
                if cur_pay > 0.0 {
                    interest = 0.0;
                }
                let e = prod[k].clone();
                let c = self.dyn_debit(plan, &fam, e.prov_num, e.clinic_num, for_charge, interest, date, "", e.pri_key, e.link_type);
                if charges_db.iter().any(|x| x.charge_date == c.charge_date && !x.note.contains("Down Payment")) {
                    principal = cents(principal - c.principal);
                    continue;
                }
                prod[k].amount_remaining = cents(prod[k].amount_remaining - for_charge);
                not_charged = cents(not_charged - c.principal);
                principal = cents(principal - c.principal);
                cur_pay = cents(cur_pay + c.principal);
                out.push(c);
                charges_count += 1;
            }
            period += 1;
            if next_period_only && !out.is_empty() {
                return Ok(out);
            }
        }
        Ok(out)
    }

    /// CalculateInterestAmountForPeriod.
    #[allow(clippy::too_many_arguments)]
    fn dyn_interest(&self, not_charged: f64, terms: &DynTerms, date: NaiveDate, next_only: bool, splits: &[PaySplit], charges_db: &[PayPlanCharge], expected: &[PayPlanCharge]) -> f64 {
        if date < terms.date_interest_start {
            return 0.0;
        }
        let rate = period_rate(terms.apr, terms.frequency);
        let all_principal: f64 = charges_db.iter().map(|c| c.principal).sum::<f64>() + expected.iter().map(|c| c.principal).sum::<f64>();
        let principal_amount = all_principal + not_charged;
        let remaining = principal_remaining(principal_amount, splits, charges_db, expected, next_only);
        math_round2(remaining * rate)
    }

    /// PayPlanCharges.GetForDownPayment.
    fn dyn_down_payment_charges(&mut self, terms: &DynTerms, links: &[PayPlanLink], plan: &PayPlan) -> Result<Vec<PayPlanCharge>> {
        let mut t = terms.clone();
        t.period_payment = t.down_payment;
        t.apr = 0.0;
        let date = if t.date_first_payment < self.today() { t.date_first_payment } else { self.today() };
        let mut list = self.dyn_expected(&[], &mut t, links, &[], plan, true, true, None)?;
        for c in list.iter_mut() {
            c.note = "Down Payment".into();
            c.charge_date = date;
            c.interest = 0.0;
        }
        Ok(list)
    }

    /// The Payment Plan Terms printout's planned charges (FormPayPlanDynamic.butPrint_Click): for a plan awaiting
    /// completion, PayPlanEdit.GetDownPaymentCharges (which inserts the down payment charges when the plan has a down
    /// payment and no charges yet), then GetListExpectedChargesAwaitingCompletion: the charges the procedures not
    /// complete yet would have if treated as complete, dated MaxValue (each production entry paired with the link at
    /// its index, as 24.3 does). None for other plans.
    pub fn dyn_terms_awaiting(&mut self, v: &DynView, terms: &DynTerms) -> Result<Vec<PayPlanCharge>> {
        if terms.tp_option != DynamicPayPlanTPOptions::AwaitComplete {
            return Ok(vec![]);
        }
        let plan = v.plan.clone();
        let mut down = vec![];
        if terms.down_payment.abs() > EPS && self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?.is_empty() {
            for mut c in self.dyn_down_payment_charges(terms, &v.links, &plan)? {
                self.db.insert(&mut c)?;
                down.push(c);
            }
        }
        let mut t = terms.clone();
        t.tp_option = DynamicPayPlanTPOptions::TreatAsComplete;
        let mut with_tp = self.dyn_expected(&v.charges_db, &mut t, &v.links, &v.splits, &plan, false, false, Some(&down))?;
        let prod = self.production_for_links(&v.links)?;
        let mut out = vec![];
        for (i, e) in prod.iter().enumerate() {
            if e.link_type != PayPlanLinkType::Procedure {
                continue;
            }
            let Some(l) = v.links.get(i) else { continue };
            let Some(p) = self.db.select_one::<Procedure>(l.f_key)? else { continue };
            if p.proc_status == ProcStat::C {
                continue;
            }
            for c in with_tp.iter_mut().filter(|c| c.link_type == PayPlanLinkType::Procedure && c.f_key == p.proc_num) {
                c.charge_date = crate::pay_plans::more::max_date();
            }
            out.extend(with_tp.iter().filter(|c| c.link_type == PayPlanLinkType::Procedure && c.f_key == p.proc_num).cloned());
        }
        Ok(out)
    }

    /// GetPayPlanChargesForDynamicPaymentPlanSchedule: the charges in the database and those still expected.
    pub(crate) fn dyn_schedule(&mut self, plan: &PayPlan, is_new: bool, terms: &DynTerms, charges_db: &[PayPlanCharge], links: &[PayPlanLink], splits: &[PaySplit]) -> Result<Vec<PayPlanCharge>> {
        let mut out: Vec<PayPlanCharge> = charges_db.to_vec();
        let mut t = terms.clone();
        if is_new && t.down_payment != 0.0 {
            let dp = self.dyn_down_payment_charges(&t, links, plan)?;
            out.extend(dp.iter().cloned());
            out.extend(self.dyn_expected(charges_db, &mut t, links, splits, plan, false, false, Some(&dp))?);
        } else {
            out.extend(self.dyn_expected(charges_db, &mut t, links, splits, plan, false, false, None)?);
        }
        Ok(out)
    }

    /// AccountModules.SetPrincipalAndInterestForDynamicPayPlans for one plan: the terms' principal, and the interest of
    /// the charges made plus those still expected.
    pub(crate) fn dyn_principal_interest(&mut self, plan: &PayPlan) -> Result<(f64, f64)> {
        let charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        let splits = self.db.select::<PaySplit>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        let links = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        let mut terms = self.dyn_terms_of(plan, &links)?;
        let expected = self.dyn_expected(&charges, &mut terms, &links, &splits, plan, false, false, None)?;
        let interest = charges.iter().map(|c| c.interest).sum::<f64>() + expected.iter().map(|c| c.interest).sum::<f64>();
        Ok((terms.principal_amount, interest))
    }

    /// The expected part of PayPlans.GetTotalCost for a dynamic plan: GetListExpectedCharges with the plan's terms and
    /// the charges given (no splits), summed with interest.
    pub(crate) fn dyn_expected_total(&mut self, plan: &PayPlan, charges: &[PayPlanCharge]) -> Result<f64> {
        let links = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        let mut terms = self.dyn_terms_of(plan, &links)?;
        let expected = self.dyn_expected(charges, &mut terms, &links, &[], plan, false, false, None)?;
        Ok(expected.iter().map(|c| c.principal + c.interest).sum())
    }

    /// PayPlanEdit.IssueChargesDueForDynamicPaymentPlans for one plan: the charges whose dates have come are added.
    pub fn dyn_issue_charges_due(&mut self, plan: &PayPlan) -> Result<()> {
        if !plan.is_dynamic {
            return Ok(());
        }
        let today = self.today();
        let mut charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        charges.sort_by_key(|c| c.charge_date);
        let splits = self.db.select::<PaySplit>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        let links = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        let mut terms = self.dyn_terms_of(plan, &links)?;
        let mut period = periods_for_frequency(terms.date_first_payment, terms.frequency, today);
        let mut next = next_period_date(plan.date_pay_plan_start, period, plan.charge_frequency.0);
        let prepay_type: i64 = self.db.pref("DynamicPayPlanPrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let prepaid: f64 = splits.iter().filter(|s| s.unearned_type == prepay_type).map(|s| s.split_amt).sum();
        let due_today: Vec<&PayPlanCharge> = charges.iter().filter(|c| c.charge_date == next && !c.note.contains("Down Payment")).collect();
        if next == today && !due_today.is_empty() {
            // Any prepayments are applied to the charges due today.
            let due: Vec<PayPlanCharge> = due_today.into_iter().cloned().collect();
            if prepaid > EPS {
                self.dyn_apply_prepayment(plan.guarantor, prepaid, &due, &splits, 0, false)?;
            }
            return Ok(());
        }
        if next > today {
            return Ok(());
        }
        let prod = self.production_for_links(&links)?;
        // GetDynamicPayPlanCompletedAmount.
        let actual: f64 = prod
            .iter()
            .map(|e| match &e.proc {
                Some(p) if e.link_type == PayPlanLinkType::Procedure => {
                    let opt = plan.dynamic_pay_plan_tp_option;
                    if ((opt == DynamicPayPlanTPOptions::AwaitComplete || opt == DynamicPayPlanTPOptions::None) && p.proc_status == ProcStat::C) || opt == DynamicPayPlanTPOptions::TreatAsComplete {
                        e.attached()
                    } else {
                        0.0
                    }
                }
                None if e.link_type == PayPlanLinkType::Procedure => 0.0,
                _ => e.attached(),
            })
            .sum();
        let mut new_charges: Vec<PayPlanCharge> = vec![];
        let mut missable = 100;
        while charges.iter().map(|c| c.principal).sum::<f64>() < actual && next <= today && missable > 0 {
            let this = self.dyn_expected(&charges, &mut terms, &links, &splits, plan, true, false, None)?;
            if this.is_empty() {
                break;
            }
            new_charges.extend(this.iter().cloned());
            charges.extend(this);
            period += 1;
            next = next_period_date(plan.date_pay_plan_start, period, plan.charge_frequency.0);
            missable -= 1;
        }
        let mut inserted = vec![];
        for mut c in new_charges {
            self.db.insert(&mut c)?;
            inserted.push(c);
        }
        if prepaid > EPS {
            self.dyn_apply_prepayment(plan.guarantor, prepaid, &inserted, &splits, 0, false)?;
        }
        Ok(())
    }

    /// Add (butAddProd_Click, FormProdSelect): the patient's production not yet on a plan
    /// (GetAccountEntriesUnattachedToDynamicPaymentPlan).
    pub fn dyn_prod_choices(&mut self, v: &DynView) -> Result<Vec<ProdChoice>> {
        let pat_num = v.patient.pat_num;
        let (entries, _) = self.construct_explicit(pat_num, &v.family, true, false)?;
        let procs: Vec<i64> = entries.iter().filter_map(|e| if let crate::payment::PayKind::Proc(p) = &e.kind { Some(p.proc_num) } else { None }).collect();
        let mut invalid_procs: Vec<i64> = v.links.iter().filter(|l| l.link_type == PayPlanLinkType::Procedure).map(|l| l.f_key).collect();
        if !procs.is_empty() {
            let list = procs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            // Patient plan credits and any plan's links for these procedures.
            for r in self.db.rows(&format!("SELECT payplancharge.ProcNum FROM payplancharge INNER JOIN payplan ON payplan.PayPlanNum=payplancharge.PayPlanNum WHERE payplancharge.ChargeType=1 AND payplan.PlanNum=0 AND payplancharge.ProcNum IN ({list})"), ())? {
                invalid_procs.push(r[0].as_i64());
            }
            for r in self.db.rows(&format!("SELECT FKey FROM payplanlink WHERE LinkType={} AND FKey IN ({list})", PayPlanLinkType::Procedure.0), ())? {
                invalid_procs.push(r[0].as_i64());
            }
        }
        let adjs: Vec<i64> = entries.iter().filter_map(|e| if let crate::payment::PayKind::Adj(a) = &e.kind { Some(a.adj_num) } else { None }).collect();
        let mut invalid_adjs: Vec<i64> = v.links.iter().filter(|l| l.link_type == PayPlanLinkType::Adjustment).map(|l| l.f_key).collect();
        if !adjs.is_empty() {
            let list = adjs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            for r in self.db.rows(&format!("SELECT FKey FROM payplanlink WHERE LinkType={} AND FKey IN ({list})", PayPlanLinkType::Adjustment.0), ())? {
                invalid_adjs.push(r[0].as_i64());
            }
        }
        let codes: std::collections::HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let adj_types: std::collections::HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::AdjTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let provs: std::collections::HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let mut out = vec![];
        for e in entries.iter() {
            if e.pat_num != pat_num || e.amount_end == 0.0 {
                continue;
            }
            match &e.kind {
                crate::payment::PayKind::Adj(a) => {
                    if invalid_adjs.contains(&a.adj_num) || (e.proc_num == 0 && e.amount_original < 0.0) {
                        continue;
                    }
                    out.push(ProdChoice {
                        proc: None,
                        adj: Some(a.clone()),
                        date: e.date,
                        prov_num: e.prov_num,
                        prov_abbr: provs.get(&e.prov_num).cloned().unwrap_or_default(),
                        clinic_num: e.clinic_num,
                        status: "Adjustment".into(),
                        description: adj_types.get(&a.adj_type).cloned().unwrap_or_default(),
                        amount_original: e.amount_original,
                        amount_end: cents(e.amount_end),
                    });
                }
                crate::payment::PayKind::Proc(p) => {
                    if invalid_procs.contains(&p.proc_num) {
                        continue;
                    }
                    let mut end = e.amount_end;
                    if p.proc_status == ProcStat::TP {
                        end += p.tax_amt;
                    }
                    let code = codes.get(&p.code_num).cloned().unwrap_or_default();
                    out.push(ProdChoice {
                        proc: Some(p.clone()),
                        adj: None,
                        date: e.date,
                        prov_num: e.prov_num,
                        prov_abbr: provs.get(&e.prov_num).cloned().unwrap_or_default(),
                        clinic_num: e.clinic_num,
                        status: match p.proc_status {
                            ProcStat::TP => "Treatment Planned".into(),
                            ProcStat::C => "Completed".into(),
                            _ => String::new(),
                        },
                        description: format!("{}: {}", code.proc_code, crate::payment::proc_description(&code, &p.surf, &p.tooth_num)),
                        amount_original: e.amount_original,
                        amount_end: cents(end),
                    });
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// AddProductionToDynamicPaymentPlan with the picked entries (their remaining amount becomes the production's).
    pub fn dyn_add_production(&mut self, v: &mut DynView, f: &mut DynFields, picked: &[ProdChoice]) -> Result<()> {
        let codes: std::collections::HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let adj_types: std::collections::HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::AdjTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        for c in picked {
            if let Some(a) = &c.adj {
                let link = PayPlanLink { pay_plan_num: v.plan.pay_plan_num, link_type: PayPlanLinkType::Adjustment, f_key: a.adj_num, ..Default::default() };
                v.prod.push(ProdEntry {
                    link: link.clone(),
                    amount_original: c.amount_end,
                    amount_override: 0.0,
                    amount_remaining: c.amount_end,
                    production_date: a.adj_date,
                    credit_date: link.sec_date_t_entry,
                    pri_key: a.adj_num,
                    prov_num: a.prov_num,
                    clinic_num: a.clinic_num,
                    pat_num: a.pat_num,
                    description: format!("Adjustment - {}", adj_types.get(&a.adj_type).cloned().unwrap_or_default()),
                    link_type: PayPlanLinkType::Adjustment,
                    is_completed: false,
                    proc: None,
                });
                v.links.push(link);
            } else if let Some(p) = &c.proc {
                let link = PayPlanLink { pay_plan_num: v.plan.pay_plan_num, link_type: PayPlanLinkType::Procedure, f_key: p.proc_num, ..Default::default() };
                let code = codes.get(&p.code_num).cloned().unwrap_or_default();
                v.prod.push(ProdEntry {
                    link: link.clone(),
                    amount_original: c.amount_end,
                    amount_override: 0.0,
                    amount_remaining: c.amount_end,
                    production_date: p.proc_date,
                    credit_date: link.sec_date_t_entry,
                    pri_key: p.proc_num,
                    prov_num: p.prov_num,
                    clinic_num: p.clinic_num,
                    pat_num: p.pat_num,
                    description: format!("{}: {} - Procedure Status: {}", code.proc_code, crate::payment::proc_description(&code, &p.surf, &p.tooth_num), proc_status_name(p.proc_status)),
                    link_type: PayPlanLinkType::Procedure,
                    is_completed: p.proc_status == ProcStat::C,
                    proc: Some(p.clone()),
                });
                v.links.push(link);
            }
        }
        crate::dotnet_sort::sort_by(&mut v.prod, order_prod);
        f.total_principal = format!("{:.2}", v.sum_attached());
        Ok(())
    }

    /// Delete (ButDeleteProduction_Click) after its Yes/No question: production without patient payments goes,
    /// with its charges. Ok(true) when some could not be removed.
    pub fn dyn_remove_production(&mut self, v: &mut DynView, f: &mut DynFields, which: &[usize]) -> Result<bool> {
        if which.is_empty() {
            return fail("Please select an item from the grid to remove.");
        }
        let remove: Vec<ProdEntry> = which.iter().filter_map(|i| v.prod.get(*i).cloned()).collect();
        let mut kept = false;
        for e in &remove {
            let paid = match e.link_type {
                PayPlanLinkType::Adjustment => v.splits_for_charges.iter().any(|s| s.adj_num == e.pri_key),
                PayPlanLinkType::Procedure => v.splits_for_charges.iter().any(|s| s.proc_num == e.pri_key),
                _ => true,
            };
            if paid {
                kept = true;
                continue;
            }
            // PayPlanCharges.GetForLinkTypeAndFKeys over all the entries removed, then DeleteMany.
            for r in &remove {
                self.db.execute("DELETE FROM payplancharge WHERE LinkType = ? AND FKey = ?", (r.link_type.0, r.pri_key))?;
            }
            if e.link.pay_plan_link_num != 0 {
                self.db.execute("DELETE FROM payplanlink WHERE PayPlanLinkNum = ?", (e.link.pay_plan_link_num,))?;
            }
            v.links.retain(|l| !(l.link_type == e.link_type && l.f_key == e.pri_key));
            v.prod.retain(|p| !(p.link_type == e.link_type && p.pri_key == e.pri_key));
            let mut charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (v.plan.pay_plan_num,))?;
            charges.sort_by_key(|c| c.charge_date);
            v.charges_db = charges;
        }
        f.total_principal = format!("{:.2}", v.sum_attached());
        Ok(kept)
    }

    /// The production grid's Amount Override cell (SetOverride).
    pub fn dyn_set_override(&mut self, v: &mut DynView, f: &mut DynFields, index: usize, text: &str) {
        if v.lock_checked {
            return;
        }
        let val = cents(pin(text));
        if let Some(e) = v.prod.get_mut(index) {
            e.amount_override = val;
            e.link.amount_override = val;
            let (lt, fk) = (e.link_type, e.pri_key);
            if let Some(l) = v.links.iter_mut().find(|l| l.link_type == lt && l.f_key == fk) {
                l.amount_override = val;
            }
        }
        f.total_principal = format!("{:.2}", v.sum_attached());
    }

    /// TryGetTermsFromUI, with ValidateTerms (24.3's messages, joined) unless `validate` is false.
    pub fn dyn_terms_from_ui(&mut self, v: &DynView, f: &DynFields, validate: bool, check_apr: bool) -> Result<DynTerms> {
        let bad_num = |t: &str| !t.trim().is_empty() && t.trim().replace(',', "").parse::<f64>().is_err();
        let bad_date = |t: &str| !t.trim().is_empty() && crate::format::parse_short_date(t).is_none();
        let mut errors = String::new();
        if validate {
            if bad_date(&f.date) || bad_date(&f.date_first_pay) || bad_num(&f.down_payment) || bad_num(&f.apr) || bad_num(&f.interest_delay) || bad_date(&f.date_interest_start) || bad_num(&f.pay_count) || bad_num(&f.completed_amt) {
                errors += "Please fix data entry errors.\r\n";
            } else if bad_num(&f.period_payment) && !v.prod.is_empty() {
                errors += "Please fix data entry errors.\r\n";
            }
        }
        let date = |t: &str| crate::format::parse_short_date(t).unwrap_or(cd_model::table::MIN_DATE);
        let mut t = DynTerms {
            apr: pin(&f.apr),
            date_first_payment: date(&f.date_first_pay),
            frequency: f.frequency,
            tp_option: DynamicPayPlanTPOptions(f.tp_option),
            date_interest_start: date(&f.date_interest_start),
            period_payment: cents(pin(&f.period_payment)),
            principal_amount: pin(&f.total_principal),
            date_agreement: date(&f.date),
            down_payment: pin(&f.down_payment),
            are_terms_valid: true,
            note: f.note.clone(),
        };
        let pay_count = pin(&f.pay_count) as i64;
        if validate {
            // PayPlanEdit.ValidateDynamicPaymentPlanTerms.
            let linked = v.prod.len();
            if linked == 0 && t.period_payment == 0.0 && pay_count == 0 {
                errors += "Please enter a payment amount.\r\n";
            } else if linked != 0 && t.period_payment == 0.0 && pay_count == 0 {
                errors += "Please enter a term or payment amount first.\r\n";
            }
            if t.date_agreement > self.today() && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
                errors += "Payment plan date cannot be set for the future.\r\n";
            }
            if linked != 0 && pay_count == 0 && t.period_payment == 0.0 {
                errors += "Payment cannot be 0.\r\n";
            }
            if pay_count != 0 && t.period_payment != 0.0 {
                errors += "Please choose either Number of Payments or Payment Amt.\r\n";
            }
            if linked != 0 && t.period_payment == 0.0 && pay_count < 1 {
                errors += "Term cannot be less than 1.\r\n";
            }
            if t.principal_amount - t.down_payment < 0.0 {
                errors += "Down payment must be less than or equal to total amount.\r\n";
            }
            if check_apr && t.apr != 0.0 && self.db.pref("PayPlanRequireLockForAPR")?.as_deref() == Some("1") && !v.lock_checked {
                errors += "Payment plans with APR must be locked. Remove the APR or check the box for Permanent Lock.\r\n";
            }
            if let Err(e) = self.global_date_lock(EnumPermType::PayPlanEdit, t.date_agreement) {
                errors += &format!("{}\r\n", e.0);
            }
            if !errors.trim().is_empty() {
                return fail(errors.trim().to_string());
            }
        }
        if pay_count != 0 {
            t.period_payment = period_payment(t.apr, t.frequency, t.period_payment, pay_count, t.principal_amount, t.down_payment);
        }
        Ok(t)
    }

    /// FillCharges: the expected schedule (grouped by date, with payments) and the totals.
    pub fn dyn_fill(&mut self, v: &mut DynView, f: &DynFields) -> Result<DynTotals> {
        let terms = self.dyn_terms_from_ui(v, f, false, true)?;
        let plan = v.plan.clone();
        let charges_db = v.charges_db.clone();
        let links = v.links.clone();
        let splits = v.splits.clone();
        let mut terms2 = terms.clone();
        let mut expected = self.dyn_schedule_checked(&plan, v.is_new, &mut terms2, &charges_db, &links, &splits)?;
        expected.sort_by_key(|c| c.charge_date);
        v.expected = expected.clone();
        if !terms2.are_terms_valid {
            return fail("This payment plan will never be paid off. The interest is too high or the payment amount is too low.");
        }
        let today = self.today();
        // PayPlanL.CreateRowsForDynamicPayPlanCharges, grouped by date.
        let mut rows: Vec<(NaiveDate, bool, Vec<String>)> = vec![];
        let mut dates: Vec<NaiveDate> = expected.iter().map(|c| c.charge_date).collect();
        dates.sort();
        dates.dedup();
        for (i, d) in dates.iter().enumerate() {
            let list: Vec<&PayPlanCharge> = expected.iter().filter(|c| c.charge_date == *d).collect();
            let p: f64 = list.iter().map(|c| c.principal).sum();
            let int: f64 = list.iter().map(|c| c.interest).sum();
            let mut descript = format!("#{}", i + 1);
            if list.iter().any(|c| c.note == "Down Payment") {
                descript += " Down Payment";
            }
            rows.push((*d, true, vec![crate::format::short_date(*d), descript, n2(p), n2(int), n2(p + int), String::new(), String::new()]));
        }
        let mut pay_nums: Vec<i64> = vec![];
        for s in &v.splits {
            if !pay_nums.contains(&s.pay_num) {
                pay_nums.push(s.pay_num);
            }
        }
        for pn in pay_nums {
            let list: Vec<&PaySplit> = v.splits.iter().filter(|s| s.pay_num == pn).collect();
            let sum: f64 = list.iter().map(|s| s.split_amt).sum();
            rows.push((list[0].date_pay, false, vec![crate::format::short_date(list[0].date_pay), "Payment".into(), String::new(), String::new(), String::new(), n2(sum), String::new()]));
        }
        // CompareMergedPayPlanRows: by date, charges before payments.
        crate::dotnet_sort::sort_by(&mut rows, |a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let mut t = DynTotals::default();
        let (mut bal, mut princ, mut int, mut pay) = (0.0, 0.0, 0.0, 0.0);
        let mut totals_at = None;
        for (d, _, cells) in &rows {
            let future = *d > today;
            if !f.exclude_past || future {
                t.rows.push(DynRow { cells: cells.clone(), future, totals_line: false });
            }
            if !cells[2].is_empty() {
                princ += pin(&cells[2]);
                bal += pin(&cells[2]);
            }
            if !cells[3].is_empty() {
                int += pin(&cells[3]);
                bal += pin(&cells[3]);
            } else if !cells[5].is_empty() {
                pay += pin(&cells[5]);
                bal -= pin(&cells[5]);
            }
            if !f.exclude_past || future {
                let k = t.rows.len() - 1;
                t.rows[k].cells[6] = format!("{bal:.2}");
            }
            if !future {
                t.principal = format!("{princ:.2}");
                t.interest = format!("{int:.2}");
                t.due = format!("{:.2}", princ + int);
                t.payment = format!("{pay:.2}");
                t.balance = format!("{bal:.2}");
                if !t.rows.is_empty() {
                    totals_at = Some(t.rows.len() - 1);
                }
            }
        }
        if let Some(i) = totals_at {
            t.rows[i].totals_line = true;
        }
        v.total_interest = expected.iter().map(|c| c.interest).sum();
        t.total_cost = format!("{:.2}", v.sum_attached() + v.total_interest);
        let accum: f64 = v.charges_db.iter().filter(|c| c.charge_date <= today && c.charge_type == PayPlanChargeType::Debit).map(|c| c.principal + c.interest).sum();
        t.accumulated_due = format!("{accum:.2}");
        let mut left = v.amount_paid;
        let mut princ_paid = 0.0;
        for c in v.charges_db.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit) {
            if left > c.interest {
                left -= c.interest;
            } else {
                break;
            }
            if left > c.principal {
                princ_paid += c.principal;
                left -= c.principal;
            } else {
                princ_paid += left;
                break;
            }
        }
        t.princ_paid = format!("{princ_paid:.2}");
        Ok(t)
    }

    fn dyn_schedule_checked(&mut self, plan: &PayPlan, is_new: bool, terms: &mut DynTerms, charges_db: &[PayPlanCharge], links: &[PayPlanLink], splits: &[PaySplit]) -> Result<Vec<PayPlanCharge>> {
        let mut out: Vec<PayPlanCharge> = charges_db.to_vec();
        if is_new && terms.down_payment != 0.0 {
            let dp = self.dyn_down_payment_charges(terms, links, plan)?;
            out.extend(dp.iter().cloned());
            out.extend(self.dyn_expected(charges_db, terms, links, splits, plan, false, false, Some(&dp))?);
        } else {
            out.extend(self.dyn_expected(charges_db, terms, links, splits, plan, false, false, None)?);
        }
        Ok(out)
    }

    /// The production grid (CreateGridRowsForProductionTab without the attached charges).
    pub fn dyn_prod_rows(&mut self, v: &DynView) -> Result<Vec<Vec<String>>> {
        let show_proc_date = self.db.pref("PayPlanItemDateShowProc")?.as_deref() == Some("1");
        let provs: std::collections::HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let today = self.today();
        Ok(v.prod
            .iter()
            .map(|e| {
                let showing = if show_proc_date { e.production_date } else { e.credit_date.date() };
                vec![
                    crate::format::short_date(if showing.year() <= 1 { today } else { showing }),
                    crate::format::short_date(e.production_date),
                    provs.get(&e.prov_num).cloned().unwrap_or_default(),
                    e.description.clone(),
                    format!("{:.2}", e.amount_original),
                    if e.amount_override == 0.0 { String::new() } else { format!("{:.2}", e.amount_override) },
                ]
            })
            .collect())
    }

    /// Create Schedule (CreateSchedule): terms checked (APR's lock aside), the interest delay turned into a date, the
    /// schedule shown, and the note's line added. Ok(true) when 24.3 instead checks Permanent Lock (APR with
    /// PayPlanRequireLockForAPR), which then creates the schedule.
    pub fn dyn_create_schedule(&mut self, v: &mut DynView, f: &mut DynFields) -> Result<DynTotals> {
        self.dyn_terms_from_ui(v, f, true, false)?;
        if pin(&f.apr) != 0.0 && !v.lock_checked && self.db.pref("PayPlanRequireLockForAPR")?.as_deref() == Some("1") {
            v.lock_checked = true;
        }
        // CalculateDateInterestStartFromInterestDelay.
        let delay = pin(&f.interest_delay) as i64;
        if delay != 0 {
            let first = crate::format::parse_short_date(&f.date_first_pay).unwrap_or(self.today());
            f.date_interest_start = crate::format::short_date(next_period_date(first, delay, f.frequency));
            f.interest_delay.clear();
        }
        let totals = self.dyn_fill(v, f)?;
        if !f.note.is_empty() {
            f.note += "\r\n";
        }
        f.note += &format!(
            "{} - Date of Agreement: {}, Total Amount: {}, APR: {}, Total Cost of Loan: {}",
            crate::format::short_date(self.today()),
            f.date,
            f.total_principal,
            f.apr,
            totals.total_cost
        );
        f.completed_amt = format!("{:.2}", self.dyn_completed(&v.plan, &v.prod));
        v.created_schedule = true;
        Ok(totals)
    }

    /// PayPlanProductionEntry.GetDynamicPayPlanCompletedAmount.
    pub(crate) fn dyn_completed(&self, plan: &PayPlan, prod: &[ProdEntry]) -> f64 {
        prod.iter()
            .map(|e| match &e.proc {
                Some(p) if e.link_type == PayPlanLinkType::Procedure => {
                    let opt = plan.dynamic_pay_plan_tp_option;
                    if ((opt == DynamicPayPlanTPOptions::AwaitComplete || opt == DynamicPayPlanTPOptions::None) && p.proc_status == ProcStat::C) || opt == DynamicPayPlanTPOptions::TreatAsComplete {
                        e.attached()
                    } else {
                        0.0
                    }
                }
                None if e.link_type == PayPlanLinkType::Procedure => 0.0,
                _ => e.attached(),
            })
            .sum()
    }

    /// Save (butSave_Click and SaveData): SaveDynamicPaymentPlanAndTerms, the links synced, the log entries.
    /// `changed_ok`: Yes to "The payment plan terms have been changed..." when Create Schedule wasn't used.
    /// Ok(false) when that question is to be asked.
    pub fn dyn_save(&mut self, v: &mut DynView, f: &mut DynFields, changed_ok: bool) -> Result<bool> {
        self.dyn_save_with(v, f, changed_ok, false)
    }

    /// Close Plan (butCloseOut_Click, after "Closing out this payment plan will remove interest from all future charges
    /// and make them due immediately.  Do you want to continue?"): PayPlanEdit.CloseOutDynamicPaymentPlan. Production
    /// never charged is detached; the rest gets a "Close Out Charge" for what remains, prepayments are applied, the
    /// plan is closed and saved with its terms, and future charges become due today.
    pub fn dyn_close_out(&mut self, v: &mut DynView, f: &mut DynFields) -> Result<()> {
        if self.db.select_one::<PayPlan>(v.plan.pay_plan_num)?.is_none() {
            return fail("This payment plan has been deleted by another user.");
        }
        if f.apr.trim().is_empty() {
            f.apr = "0".into();
        }
        self.dyn_terms_from_ui(v, f, true, true)?;
        self.dyn_close_out_core(v, f)
    }

    /// Tools > Misc Tools > Close Payment Plans on a dynamic plan: PayPlanEdit.CloseOutDynamicPaymentPlan with the
    /// plan's own terms, not locking it.
    pub(crate) fn dyn_close_out_tool(&mut self, pay_plan_num: i64) -> Result<()> {
        let (mut v, mut f) = self.dyn_plan_open(pay_plan_num)?;
        v.lock_checked = false;
        self.dyn_close_out_core(&mut v, &mut f)
    }

    fn dyn_close_out_core(&mut self, v: &mut DynView, f: &mut DynFields) -> Result<()> {
        let today = self.today();
        let charges_db = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (v.plan.pay_plan_num,))?;
        // GetCloseoutChargesForDynamicPaymentPlan.
        let links = v.links.clone();
        let fam = self.family_of(v.plan.pat_num)?;
        let mut closing: Vec<PayPlanCharge> = vec![];
        for e in self.dyn_with_remaining(&links, &charges_db)? {
            if !charges_db.iter().any(|c| c.link_type == e.link_type && c.f_key == e.pri_key) {
                v.links.retain(|l| !(l.link_type == e.link_type && l.f_key == e.pri_key));
                v.prod.retain(|x| !(x.link_type == e.link_type && x.pri_key == e.pri_key));
                continue;
            }
            let plan = v.plan.clone();
            closing.push(self.dyn_debit(&plan, &fam, e.prov_num, e.clinic_num, e.amount_remaining, 0.0, today, "Close Out Charge", e.pri_key, e.link_type));
        }
        let splits = self.db.select::<PaySplit>("WHERE PayPlanNum = ?", (v.plan.pay_plan_num,))?;
        let hidden = self.dyn_prepaid(&splits)?;
        let (pat, num) = (v.plan.pat_num, v.plan.pay_plan_num);
        self.dyn_apply_prepayment(pat, hidden, &closing, &splits, num, true)?;
        v.plan.is_closed = true;
        self.dyn_save_with(v, f, true, true)?;
        for mut c in closing {
            self.db.insert(&mut c)?;
        }
        for c in charges_db.iter().filter(|c| c.charge_date > today) {
            let mut n = c.clone();
            n.charge_date = today;
            self.db.update(&n, c)?;
        }
        // CreditCards.RemoveRecurringCharges.
        self.db.execute(
            "UPDATE creditcard SET PayPlanNum=0,ChargeAmt=0,DateStart='0001-01-01',DateStop='0001-01-01',ChargeFrequency='' WHERE PayPlanNum = ?",
            (num,),
        )?;
        Ok(())
    }

    fn dyn_save_with(&mut self, v: &mut DynView, f: &mut DynFields, changed_ok: bool, closing: bool) -> Result<bool> {
        if v.plan.is_closed && !closing {
            v.plan.is_closed = false;
            return Ok(true);
        }
        if self.db.select_one::<PayPlan>(v.plan.pay_plan_num)?.is_none() {
            return fail("This payment plan has been deleted by another user.");
        }
        if f.apr.trim().is_empty() {
            f.apr = "0".into();
        }
        let mut terms = self.dyn_terms_from_ui(v, f, true, true)?;
        if !v.created_schedule && !closing {
            if !changed_ok {
                return Ok(false);
            }
            v.created_schedule = true;
        }
        // A signed plan keeps its signature (PayPlans.Update); changed terms change its key, so it then shows invalid.
        // ApplyPayPlanTermsToDynamicPaymentPlan.
        let today = self.today();
        let p = &mut v.plan;
        p.pay_plan_date = terms.date_agreement;
        p.is_dynamic = true;
        p.note = terms.note.clone();
        p.charge_frequency = PayPlanFrequency(terms.frequency);
        p.number_of_payments = 0;
        p.pay_amt = terms.period_payment;
        p.apr = terms.apr;
        p.down_payment = terms.down_payment;
        p.pay_schedule = PaymentSchedule(match terms.frequency {
            0 => 2,
            1 => 3,
            2 => 1,
            4 => 4,
            _ => 0,
        });
        p.date_pay_plan_start = terms.date_first_payment;
        p.date_interest_start = terms.date_interest_start;
        p.dynamic_pay_plan_tp_option = terms.tp_option;
        p.plan_category = f.category;
        let plan_now = v.plan.clone();
        v.plan.completed_amt = self.dyn_completed(&plan_now, &v.prod);
        // Links first, so the new production counts for the charges made now (24.3 builds them from its in-memory
        // links; the rows are the same).
        let mut links = v.links.clone();
        let mut down: Vec<PayPlanCharge> = vec![];
        if v.is_new {
            // GetDownPaymentCharges.
            if terms.down_payment.abs() > EPS && self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (v.plan.pay_plan_num,))?.is_empty() {
                let plan = v.plan.clone();
                for mut c in self.dyn_down_payment_charges(&terms, &links, &plan)? {
                    self.db.insert(&mut c)?;
                    down.push(c);
                }
            }
        }
        if v.is_new && terms.date_first_payment <= today {
            let plan = v.plan.clone();
            let charges_db = v.charges_db.clone();
            let splits = v.splits.clone();
            let now: Vec<PayPlanCharge> = self.dyn_expected(&charges_db, &mut terms, &links, &splits, &plan, false, false, Some(&down))?.into_iter().filter(|c| c.charge_date <= today).collect();
            for mut c in now {
                self.db.insert(&mut c)?;
                v.charges_db.push(c);
            }
        } else if !down.is_empty() {
            v.charges_db.extend(down);
        }
        if !v.plan.is_locked && v.lock_checked {
            for e in &v.prod {
                if let Some(l) = links.iter_mut().find(|l| l.f_key == e.pri_key && l.link_type == e.link_type) {
                    if l.amount_override.abs() < EPS {
                        l.amount_override = e.amount_original;
                    }
                }
            }
            v.plan.is_locked = true;
        }
        let db_plan = self.db.select_one::<PayPlan>(v.plan.pay_plan_num)?.unwrap_or_default();
        self.db.update(&v.plan, &db_plan)?;
        // PayPlanLinks.Sync.
        let in_db = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (v.plan.pay_plan_num,))?;
        crate::dotnet_sort::sort_by(&mut links, |a, b| a.pay_plan_link_num.cmp(&b.pay_plan_link_num));
        for l in links.iter_mut() {
            l.pay_plan_num = v.plan.pay_plan_num;
            if l.pay_plan_link_num == 0 {
                self.db.insert(l)?;
            } else if let Some(o) = in_db.iter().find(|o| o.pay_plan_link_num == l.pay_plan_link_num) {
                self.db.update(&*l, o)?;
            }
        }
        for o in &in_db {
            if !links.iter().any(|l| l.pay_plan_link_num == o.pay_plan_link_num) {
                self.db.execute("DELETE FROM payplanlink WHERE PayPlanLinkNum = ?", (o.pay_plan_link_num,))?;
            }
        }
        // PayPlanL.MakeSecLogEntries for a dynamic plan.
        let user = self.user.clone();
        let (pn, o) = (v.plan.clone(), v.old.clone());
        let stamp = cd_model::table::MIN_DATE.and_hms_opt(0, 0, 0).unwrap();
        let log = |s: &mut Session, text: &str| security_log::write_full(&mut s.db, &user, EnumPermType::PayPlanEdit, pn.pat_num, text, o.pay_plan_num, stamp);
        if v.is_new {
            log(self, "Payment Plan created.")?;
        } else {
            if !pn.is_closed && o.is_closed {
                log(self, "Payment Plan reopened.")?;
            }
            if let Some(t) = crate::pay_plans::sheet::sig_log_text("", &v.sig_box, v.sig_old_valid) {
                log(self, &t)?;
            }
            if o.guarantor != pn.guarantor {
                let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Patient>(n)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default()) };
                let (from, to) = (name(self, o.guarantor)?, name(self, pn.guarantor)?);
                log(self, &format!("Payment Plan guarantor changed from {from} to {to}."))?;
            }
            if o.completed_amt != pn.completed_amt {
                log(self, "Payment Plan completed amount changed.")?;
            }
            if o.note != pn.note {
                log(self, "Payment Plan note changed.")?;
            }
            if pn.is_closed && !o.is_closed {
                log(self, "Payment Plan closed.")?;
            }
        }
        v.is_new = false;
        v.old = v.plan.clone();
        self.dyn_load(v)?;
        Ok(true)
    }

    /// The guarantor's "..." button (butChangeGuar_Click): not with payments attached or charges made.
    pub fn dyn_guarantor_check(&mut self, v: &DynView) -> Result<()> {
        if v.amount_paid.abs() > EPS {
            return fail("Not allowed to change the guarantor because payments are attached.");
        }
        if !v.charges_db.is_empty() {
            return fail("Not allowed to change the guarantor when charges have been created.");
        }
        Ok(())
    }

    /// The patient picked as the new guarantor (the window then fills its charges again, silently).
    pub fn dyn_guarantor_set(&mut self, v: &mut DynView, pat_num: i64) -> Result<String> {
        v.plan.guarantor = pat_num;
        Ok(self.db.select_one::<Patient>(pat_num)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default())
    }

    /// Delete (butDelete_Click) after its OK/Cancel question.
    pub fn dyn_delete(&mut self, v: &DynView, f: &DynFields) -> Result<()> {
        let date = crate::format::parse_short_date(&f.date).unwrap_or(cd_model::table::MIN_DATE);
        self.global_date_lock(EnumPermType::PayPlanEdit, date)?;
        self.pay_plan_delete_row_pub(&v.plan)?;
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, EnumPermType::PayPlanEdit, v.patient.pat_num, "Payment Plan deleted.", v.old.pay_plan_num, cd_model::table::MIN_DATE.and_hms_opt(0, 0, 0).unwrap())
    }

    /// Cancel on a new plan: it is deleted again.
    pub fn dyn_cancel_new(&mut self, v: &DynView) -> Result<()> {
        if !v.is_new {
            return Ok(());
        }
        self.pay_plan_delete_row_pub(&v.plan)
    }
}

/// CalculatePrincipalAmountForPeriod.
fn dyn_principal(not_charged: f64, terms: &DynTerms, interest: f64) -> f64 {
    let mut p = if not_charged < terms.period_payment - interest { not_charged } else { cents(terms.period_payment - interest) };
    if not_charged + interest <= terms.period_payment {
        p = not_charged;
    }
    p
}

/// CalculatePrincipalRemaining with GetDynamicPaymentPlanRecalculationBuckets.
fn principal_remaining(principal_amount: f64, splits: &[PaySplit], charges_db: &[PayPlanCharge], expected: &[PayPlanCharge], next_only: bool) -> f64 {
    let splits: Vec<&PaySplit> = splits.iter().filter(|s| s.unearned_type == 0).collect();
    let charges: Vec<&PayPlanCharge> = charges_db.iter().chain(expected.iter()).collect();
    let not_yet = principal_amount - charges.iter().map(|c| c.principal).sum::<f64>();
    let (mut ps, mut is, mut us) = (0.0, 0.0, 0.0);
    let (mut ic, mut pc) = (0.0, 0.0);
    if charges.is_empty() || splits.is_empty() {
        if !charges.is_empty() {
            ic = charges.iter().map(|c| c.interest).sum();
            pc = charges.iter().map(|c| c.principal).sum();
        }
        let _ = ic;
    } else {
        let sum = |t: i64, pos: bool| -> f64 { splits.iter().filter(|s| s.pay_plan_debit_type.0 == t && (s.split_amt >= 0.0) == pos).map(|s| if pos { s.split_amt } else { -s.split_amt }).sum() };
        // PayPlanDebitTypes: 0 unknown, 1 principal, 2 interest.
        ps = sum(1, true);
        let tp = sum(1, false);
        is = sum(2, true);
        let ti = sum(2, false);
        us = sum(0, true);
        let mut tu = sum(0, false);
        ic = charges.iter().map(|c| c.interest).sum();
        pc = charges.iter().map(|c| c.principal).sum();
        ps -= tp.min(ps);
        is -= ti.min(is);
        let a = tu.min(us);
        tu -= a;
        us -= a;
        if tu.abs() > EPS {
            let b = tu.min(ps);
            ps -= b;
            tu -= b;
        }
        if tu.abs() > EPS {
            let c = tu.min(is);
            is -= c;
        }
        let x = is.min(ic);
        ic -= x;
        is -= x;
        if ic != 0.0 {
            let y = us.min(ic);
            us -= y;
        }
        ps += is;
        is = 0.0;
        let z = ps.min(pc);
        pc -= z;
        ps -= z;
        if pc != 0.0 {
            let w = us.min(pc);
            us -= w;
            pc -= w;
        }
    }
    let against = (ps + us + is).max(0.0);
    let unpaid = if next_only { pc } else { 0.0 };
    (not_yet + unpaid - against).max(0.0)
}

fn proc_status_name(s: ProcStat) -> &'static str {
    match s.0 {
        1 => "TP",
        2 => "C",
        3 => "EC",
        4 => "EO",
        5 => "R",
        6 => "D",
        7 => "Cn",
        8 => "TPi",
        _ => "",
    }
}

#[allow(dead_code)]
fn _unused(_: Duration) {}

/// DynamicPaymentPlanRecalculationBuckets.
#[derive(Clone, Copy, Default, Debug)]
struct Buckets {
    interest_split_rem: f64,
    principal_split_rem: f64,
    unknown_split_rem: f64,
    interest_charged_rem: f64,
    principal_charged_rem: f64,
}

/// CompareDouble's epsilon (0.0000001f).
const FEPS: f64 = 0.0000001f32 as f64;

fn gt(a: f64, b: f64) -> bool {
    a - b > FEPS
}

/// GetDynamicPaymentPlanRecalculationBuckets (the splits with an unearned type are left out first).
fn buckets(charges: &[PayPlanCharge], splits: &[PaySplit], overpaid_interest_principal: bool) -> Buckets {
    let splits: Vec<&PaySplit> = splits.iter().filter(|x| x.unearned_type <= 0).collect();
    let mut r = Buckets::default();
    if charges.is_empty() || splits.is_empty() {
        if !charges.is_empty() {
            r.interest_charged_rem = charges.iter().map(|c| c.interest).sum();
            r.principal_charged_rem = charges.iter().map(|c| c.principal).sum();
        }
        return r;
    }
    let pos = |t: PayPlanDebitTypes| -> f64 { splits.iter().filter(|x| x.pay_plan_debit_type == t && x.split_amt >= 0.0).map(|x| x.split_amt).sum() };
    let neg = |t: PayPlanDebitTypes| -> f64 { splits.iter().filter(|x| x.pay_plan_debit_type == t && x.split_amt < 0.0).map(|x| -x.split_amt).sum() };
    r.principal_split_rem = pos(PayPlanDebitTypes::Principal);
    let transfer_principal = neg(PayPlanDebitTypes::Principal);
    r.interest_split_rem = pos(PayPlanDebitTypes::Interest);
    let transfer_interest = neg(PayPlanDebitTypes::Interest);
    r.unknown_split_rem = pos(PayPlanDebitTypes::Unknown);
    let mut transfer_unknown = neg(PayPlanDebitTypes::Unknown);
    r.interest_charged_rem = charges.iter().map(|c| c.interest).sum();
    r.principal_charged_rem = charges.iter().map(|c| c.principal).sum();
    r.principal_split_rem -= transfer_principal.min(r.principal_split_rem);
    r.interest_split_rem -= transfer_interest.min(r.interest_split_rem);
    let a = transfer_unknown.min(r.unknown_split_rem);
    transfer_unknown -= a;
    r.unknown_split_rem -= a;
    if transfer_unknown.abs() >= FEPS {
        let b = transfer_unknown.min(r.principal_split_rem);
        r.principal_split_rem -= b;
        transfer_unknown -= b;
    }
    if transfer_unknown.abs() >= FEPS {
        let c = transfer_unknown.min(r.interest_split_rem);
        r.interest_split_rem -= c;
    }
    let x = r.interest_split_rem.min(r.interest_charged_rem);
    r.interest_charged_rem -= x;
    r.interest_split_rem -= x;
    if r.interest_charged_rem != 0.0 {
        let y = r.unknown_split_rem.min(r.interest_charged_rem);
        r.unknown_split_rem -= y;
        r.interest_charged_rem -= y;
    }
    if overpaid_interest_principal {
        r.principal_split_rem += r.interest_split_rem;
        r.interest_split_rem = 0.0;
    }
    let z = r.principal_split_rem.min(r.principal_charged_rem);
    r.principal_charged_rem -= z;
    r.principal_split_rem -= z;
    if r.principal_charged_rem != 0.0 {
        let w = r.unknown_split_rem.min(r.principal_charged_rem);
        r.unknown_split_rem -= w;
        r.principal_charged_rem -= w;
    }
    r
}

/// IsDynamicPaymentPlanInterestOrPrincipalOverpaid.
fn interest_or_principal_overpaid(charges: &[PayPlanCharge], splits: &[PaySplit]) -> bool {
    let b = buckets(charges, splits, false);
    gt(b.interest_split_rem, 0.0) || gt(b.principal_split_rem, 0.0) || gt(b.unknown_split_rem, 0.0)
}

/// IsDynamicPaymentPlanInterestOrPrincipalUnderpaid.
fn interest_or_principal_underpaid(charges: &[PayPlanCharge], splits: &[PaySplit]) -> bool {
    let b = buckets(charges, splits, false);
    gt(b.interest_charged_rem, 0.0) || gt(b.principal_charged_rem, 0.0)
}

/// PayPlanChargeSplits: a charge, the splits already on it and the new transfer splits for it.
struct ChargeSplits {
    charge: PayPlanCharge,
    splits: Vec<PaySplit>,
    to_transfer: Vec<PaySplit>,
}

impl ChargeSplits {
    fn all(&self) -> Vec<PaySplit> {
        self.splits.iter().chain(self.to_transfer.iter()).cloned().collect()
    }
    fn is_overpaid(&self) -> bool {
        self.all().iter().filter(|x| x.unearned_type == 0).map(|x| x.split_amt).sum::<f64>() > self.charge.principal + self.charge.interest
    }
    fn is_underpaid(&self) -> bool {
        let all: Vec<PaySplit> = self.all().into_iter().filter(|x| x.unearned_type == 0).collect();
        interest_or_principal_underpaid(std::slice::from_ref(&self.charge), &all)
    }
}

/// What the payment plan overpayment transfer needs (PayPlanRecalculationData, the parts it uses).
struct RecalcData {
    plan: PayPlan,
    terms: DynTerms,
    charges: Vec<PayPlanCharge>,
    past_debits: Vec<PayPlanCharge>,
    splits: Vec<PaySplit>,
    links: Vec<PayPlanLink>,
    prod: Vec<ProdEntry>,
}

impl RecalcData {
    /// GetOverpaidAmount.
    fn overpaid(&self) -> f64 {
        let s: f64 = self.splits.iter().map(|x| x.split_amt).sum();
        let d: f64 = self.past_debits.iter().map(|x| x.principal + x.interest).sum();
        (s - d).max(0.0)
    }
}

impl Session {
    /// GetPaymentPlanSplitsWithPaymentOverride: the plans' splits in the database with this payment's replaced by the
    /// splits given.
    fn plan_splits_with_override(&mut self, pay_num: i64, cur: &[PaySplit]) -> Result<Vec<PaySplit>> {
        let mut nums: Vec<i64> = vec![];
        for s in cur.iter().filter(|x| x.pay_plan_num != 0) {
            if !nums.contains(&s.pay_plan_num) {
                nums.push(s.pay_plan_num);
            }
        }
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let mut all = self.db.query_text::<PaySplit>(&format!("SELECT paysplit.* FROM paysplit WHERE paysplit.PayPlanNum IN ({list}) ORDER BY DatePay"))?;
        all.retain(|x| x.pay_num != pay_num);
        all.extend(cur.iter().filter(|x| x.pay_plan_num != 0).cloned());
        Ok(all)
    }

    /// PayPlanEdit.AreAnyPayPlansOverpaid, for the splits on dynamic plans.
    pub(crate) fn dyn_any_overpaid(&mut self, pay_num: i64, cur: &[PaySplit]) -> Result<bool> {
        if cur.is_empty() {
            return Ok(false);
        }
        let mut nums: Vec<i64> = vec![];
        for s in cur.iter().filter(|x| x.pay_plan_num != 0) {
            if !nums.contains(&s.pay_plan_num) {
                nums.push(s.pay_plan_num);
            }
        }
        if nums.is_empty() {
            return Ok(false);
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let charges = self.db.query::<PayPlanCharge>(&format!("SELECT * FROM payplancharge WHERE PayPlanNum IN ({list}) ORDER BY ChargeDate"), ())?;
        let splits = self.plan_splits_with_override(pay_num, cur)?;
        for n in nums {
            let paid: f64 = splits.iter().filter(|x| x.pay_plan_num == n && x.unearned_type == 0).map(|x| x.split_amt).sum();
            let charged: f64 = charges.iter().filter(|x| x.pay_plan_num == n).map(|x| x.interest + x.principal).sum();
            if gt(paid, charged) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// GetRecalculationDataForDynamicPaymentPlans: the plans of the splits given whose charges are overpaid.
    fn dyn_recalc_data(&mut self, pay_num: i64, cur: &[PaySplit]) -> Result<Vec<RecalcData>> {
        let mut out = vec![];
        if cur.iter().all(|x| x.pay_plan_num == 0) {
            return Ok(out);
        }
        let mut nums: Vec<i64> = vec![];
        for s in cur.iter().filter(|x| x.pay_plan_num != 0) {
            if !nums.contains(&s.pay_plan_num) {
                nums.push(s.pay_plan_num);
            }
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let today = self.today();
        let plans = self.db.query_text::<PayPlan>(&format!("SELECT * FROM payplan WHERE PayPlanNum IN ({list})"))?;
        let mut charges = self.db.query::<PayPlanCharge>(&format!("SELECT * FROM payplancharge WHERE PayPlanNum IN ({list}) ORDER BY ChargeDate"), ())?;
        charges.retain(|c| c.charge_date <= today);
        let splits = self.plan_splits_with_override(pay_num, cur)?;
        let links = self.db.query::<PayPlanLink>(&format!("SELECT * FROM payplanlink WHERE PayPlanNum IN ({list})"), ())?;
        let prod_all = self.dyn_with_remaining(&links, &charges)?;
        for plan in plans {
            let links_p: Vec<PayPlanLink> = links.iter().filter(|l| l.pay_plan_num == plan.pay_plan_num).cloned().collect();
            let terms = self.dyn_terms_of(&plan, &links_p)?;
            let charges_p: Vec<PayPlanCharge> = charges.iter().filter(|c| c.pay_plan_num == plan.pay_plan_num).cloned().collect();
            let splits_p: Vec<PaySplit> = splits.iter().filter(|s| s.pay_plan_num == plan.pay_plan_num).cloned().collect();
            let mut prod_p: Vec<ProdEntry> = prod_all.iter().filter(|e| e.link.pay_plan_num == plan.pay_plan_num).cloned().collect();
            let earned: Vec<PaySplit> = splits_p.iter().filter(|s| s.unearned_type == 0).cloned().collect();
            if interest_or_principal_overpaid(&charges_p, &earned) {
                if plan.dynamic_pay_plan_tp_option == DynamicPayPlanTPOptions::AwaitComplete {
                    prod_p.retain(|e| !(e.link_type == PayPlanLinkType::Procedure && !e.is_completed));
                }
                let past_debits = charges_p.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.charge_date <= today).cloned().collect();
                out.push(RecalcData { plan, terms, charges: charges_p, past_debits, splits: splits_p, links: links_p, prod: prod_p });
            }
        }
        Ok(out)
    }

    /// PayPlanEdit.CreateUnearnedTransfer(splitAmount, charge, debitType, unearnedType): PaymentEdit.CreateUnearnedTransfer
    /// with isForDynamicPaymentPlanBalancing.
    fn dyn_unearned_transfer(&mut self, amt: f64, c: &PayPlanCharge, debit: PayPlanDebitTypes, unearned_type: i64) -> Result<Vec<PaySplit>> {
        let today = self.today();
        let (proc_num, adj_num) = match c.link_type {
            PayPlanLinkType::Procedure if debit != PayPlanDebitTypes::Interest => (c.f_key, 0),
            PayPlanLinkType::Adjustment if debit != PayPlanDebitTypes::Interest => (0, c.f_key),
            _ => (0, 0),
        };
        let pat = if self.db.pref("PayPlansVersion")?.as_deref() == Some("4") { c.pat_num } else { c.guarantor };
        let prepay_prov = self.db.pref("AllowPrepayProvider")?.as_deref() == Some("1");
        let regular: i64 = self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        Ok(vec![
            PaySplit { adj_num, clinic_num: c.clinic_num, date_pay: today, pat_num: pat, pay_plan_charge_num: c.pay_plan_charge_num, pay_plan_debit_type: debit, pay_plan_num: c.pay_plan_num, proc_num, prov_num: c.prov_num, split_amt: amt, unearned_type: 0, ..Default::default() },
            PaySplit {
                clinic_num: c.clinic_num,
                date_pay: today,
                pat_num: pat,
                pay_plan_num: c.pay_plan_num,
                prov_num: if prepay_prov { c.prov_num } else { 0 },
                split_amt: -amt,
                unearned_type: if unearned_type == 0 { regular } else { unearned_type },
                ..Default::default()
            },
        ])
    }

    /// CreateTransferSplitForDynamicPaymentPlanCharge: CreatePaySplitHelper on the charge's principal entry, with the
    /// debit type given.
    fn dyn_transfer_split(&mut self, amt: f64, c: &PayPlanCharge, debit: PayPlanDebitTypes) -> Result<PaySplit> {
        let today = self.today();
        // IsCreditAdjustment / IsDebitAdjustment for a charge not linked to anything: a negative principal.
        let is_adjustment = c.principal < -FEPS;
        let (mut proc_num, mut adj_num) = match c.link_type {
            PayPlanLinkType::Adjustment => (0, c.f_key),
            PayPlanLinkType::Procedure => (c.f_key, 0),
            PayPlanLinkType::OrthoCase => (0, 0),
            _ => (c.proc_num, if is_adjustment { c.f_key } else { 0 }),
        };
        if debit == PayPlanDebitTypes::Interest {
            proc_num = 0;
            adj_num = 0;
        }
        let pat = if self.db.pref("PayPlansVersion")?.as_deref() == Some("4") { c.pat_num } else { c.guarantor };
        Ok(PaySplit {
            adj_num,
            proc_num,
            clinic_num: c.clinic_num,
            date_pay: today,
            pat_num: pat,
            pay_plan_charge_num: if c.charge_type == PayPlanChargeType::Credit { 0 } else { c.pay_plan_charge_num },
            pay_plan_debit_type: debit,
            pay_plan_num: c.pay_plan_num,
            prov_num: c.prov_num,
            split_amt: amt,
            ..Default::default()
        })
    }

    /// BalanceOverpaidChargeForDynamicPaymentPlan.
    fn dyn_balance_overpaid_charge(&mut self, mut overpaid: f64, debit: PayPlanDebitTypes, list: &mut [ChargeSplits], taking: usize, unearned_type: i64) -> Result<()> {
        while gt(overpaid, 0.0) {
            let Some(giving) = list.iter().position(|x| x.is_underpaid()) else {
                if unearned_type > 0 {
                    let c = list[taking].charge.clone();
                    let t = self.dyn_unearned_transfer(-overpaid, &c, debit, unearned_type)?;
                    list[taking].to_transfer.extend(t);
                }
                return Ok(());
            };
            let b = buckets(std::slice::from_ref(&list[giving].charge), &list[giving].all(), false);
            let take_c = list[taking].charge.clone();
            let give_c = list[giving].charge.clone();
            let amt = overpaid.min(b.interest_charged_rem);
            let negative = self.dyn_transfer_split(-amt, &take_c, debit)?;
            list[taking].to_transfer.push(negative);
            let positive = self.dyn_transfer_split(amt, &give_c, PayPlanDebitTypes::Interest)?;
            list[giving].to_transfer.push(positive);
            overpaid -= amt;
            if overpaid <= FEPS {
                return Ok(());
            }
            let amt = overpaid.min(b.principal_charged_rem);
            let negative = self.dyn_transfer_split(-amt, &take_c, debit)?;
            list[taking].to_transfer.push(negative);
            let positive = self.dyn_transfer_split(amt, &give_c, PayPlanDebitTypes::Principal)?;
            list[giving].to_transfer.push(positive);
            overpaid -= amt;
        }
        Ok(())
    }

    /// CreateTransferForDynamicPaymentPlan: one $0 income transfer that balances the plan's charges, then (pay on
    /// principal) makes principal charges for the overpayment, and moves what is still over the plan's value from its
    /// hidden unearned to regular unearned.
    fn dyn_transfer_for_plan(&mut self, mut r: RecalcData, pay_on_principal: bool) -> Result<()> {
        let prepay: i64 = self.db.pref("DynamicPayPlanPrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let today = self.today();
        let mut list: Vec<ChargeSplits> = r
            .charges
            .iter()
            .map(|c| ChargeSplits { charge: c.clone(), splits: r.splits.iter().filter(|s| s.pay_plan_charge_num == c.pay_plan_charge_num).cloned().collect(), to_transfer: vec![] })
            .collect();
        // BalancePayPlanChargeSplits (the overpaid ones are found first; the buckets drop the splits with an unearned
        // type from the charge's own list, as 24.3's do).
        let overpaid: Vec<usize> = (0..list.len()).filter(|&i| list[i].is_overpaid()).collect();
        for i in overpaid {
            list[i].splits.retain(|x| x.unearned_type <= 0);
            let b = buckets(std::slice::from_ref(&list[i].charge), &list[i].splits, false);
            self.dyn_balance_overpaid_charge(b.interest_split_rem, PayPlanDebitTypes::Interest, &mut list, i, prepay)?;
            self.dyn_balance_overpaid_charge(b.principal_split_rem, PayPlanDebitTypes::Principal, &mut list, i, prepay)?;
            self.dyn_balance_overpaid_charge(b.unknown_split_rem, PayPlanDebitTypes::Unknown, &mut list, i, prepay)?;
        }
        let mut to_insert: Vec<PaySplit> = list.iter().flat_map(|x| x.to_transfer.clone()).collect();
        // Pay on principal: principal charges from the production still to be charged, paid from unearned.
        let first_principal = list.len();
        if pay_on_principal {
            let mut amount = r.overpaid();
            let fam = self.family_of(r.plan.pat_num)?;
            let mut new_charges = vec![];
            if amount > FEPS {
                for e in r.prod.iter_mut().filter(|e| e.amount_remaining > FEPS) {
                    if amount <= FEPS {
                        break;
                    }
                    let principal = amount.min(e.amount_remaining);
                    let guarantor = if fam.contains(&r.plan.guarantor) { r.plan.pat_num } else { r.plan.guarantor };
                    new_charges.push(PayPlanCharge {
                        charge_date: today,
                        charge_type: PayPlanChargeType::Debit,
                        link_type: e.link_type,
                        f_key: e.pri_key,
                        proc_num: 0,
                        pat_num: e.pat_num,
                        prov_num: e.prov_num,
                        clinic_num: e.clinic_num,
                        guarantor,
                        pay_plan_num: r.plan.pay_plan_num,
                        interest: 0.0,
                        principal,
                        note: "(Charge created for pay on principal)".into(),
                        ..Default::default()
                    });
                    e.amount_remaining -= principal;
                    amount -= principal;
                }
            }
            let mut requesting = r.overpaid();
            for c in new_charges {
                let amt = requesting.min(c.principal);
                requesting -= amt;
                let t = self.dyn_unearned_transfer(amt, &c, PayPlanDebitTypes::Principal, prepay)?;
                list.push(ChargeSplits { charge: c, splits: vec![], to_transfer: t });
            }
        }
        // The plan overpaid: hidden unearned beyond the plan's value goes to regular unearned.
        let consider_charges: Vec<PayPlanCharge> = list.iter().map(|x| x.charge.clone()).collect();
        let consider_splits: Vec<PaySplit> = list.iter().flat_map(|x| x.all()).collect();
        let expected = self.dyn_expected(&consider_charges, &mut r.terms, &r.links, &consider_splits, &r.plan, false, false, None)?;
        let total_charges: f64 = consider_charges.iter().map(|c| c.principal + c.interest).sum::<f64>() + expected.iter().map(|c| c.principal + c.interest).sum::<f64>();
        let total_splits: f64 = consider_splits.iter().map(|s| s.split_amt).sum();
        if total_splits > total_charges {
            let over = total_splits - total_charges;
            let hidden: f64 = consider_splits.iter().filter(|s| s.unearned_type == prepay).map(|s| s.split_amt).sum();
            let amt = over.min(hidden);
            if amt > 0.0 {
                // CreateUnearnedTransfer moving from hidden unearned to unearned: the amount negated.
                let regular: i64 = self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
                let a = -amt;
                to_insert.push(PaySplit { date_pay: today, pat_num: r.plan.guarantor, pay_plan_num: r.plan.pay_plan_num, split_amt: a, unearned_type: prepay, ..Default::default() });
                to_insert.push(PaySplit { date_pay: today, pat_num: r.plan.guarantor, split_amt: -a, unearned_type: regular, ..Default::default() });
            }
        }
        // Insert the principal charges and give their splits the charge numbers.
        for x in list.iter_mut().skip(first_principal) {
            self.db.insert(&mut x.charge)?;
            for s in x.to_transfer.iter_mut().filter(|s| s.unearned_type == 0) {
                s.pay_plan_charge_num = x.charge.pay_plan_charge_num;
            }
            to_insert.extend(x.to_transfer.clone());
        }
        to_insert.retain(|s| s.split_amt.abs() >= FEPS);
        if to_insert.is_empty() {
            return Ok(());
        }
        if to_insert.iter().map(|s| s.split_amt).sum::<f64>().abs() >= FEPS {
            return fail("Balancing overpaid interest for payment plan tried to create a non-zero amount income transfer.");
        }
        let user = self.user.clone();
        let mut pay = Payment { date_entry: today, pay_date: today, pat_num: r.plan.pat_num, process_status: ProcessStat::OfficeProcessed, sec_user_num_entry: user.user_num, ..Default::default() };
        self.db.insert(&mut pay)?;
        for mut s in to_insert {
            s.pay_num = pay.pay_num;
            s.sec_user_num_entry = user.user_num;
            self.db.insert(&mut s)?;
        }
        let name = self.db.select_one::<Patient>(r.plan.pat_num)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default();
        let text = format!("Payment created for {name} with payment type 'Income Transfer', amount '$0.00', from Payment Plan Balancer.");
        security_log::write(&mut self.db, &user, EnumPermType::PaymentCreate, r.plan.pat_num, &text, 0)?;
        Ok(())
    }

    /// FormPayment's CheckDynamicPaymentPlanRebalance after the answer (Yes pays on principal, No makes a prepayment).
    pub(crate) fn dyn_rebalance(&mut self, pay_num: i64, cur: &[PaySplit], pay_on_principal: bool) -> Result<()> {
        let data = self.dyn_recalc_data(pay_num, cur)?;
        for r in data {
            self.dyn_transfer_for_plan(r, pay_on_principal)?;
        }
        Ok(())
    }
}
