//! Payment plans: the Edit Payment Plan window for insurance plans (FormPayPlan with IsInsPayPlan) and its
//! amortization schedule (PayPlanEdit), as 24.3 does them.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use cd_model::*;

use crate::{security_log, Result, Session};

/// Tx Credits, Recalculate and the negative adjustment of an old patient payment plan.
#[path = "pay_plans/more.rs"]
pub mod more;
pub mod sheet;
pub mod terms;

fn fail<T>(msg: impl Into<String>) -> Result<T> {
    Err(crate::Error(msg.into()))
}

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this payment plan."))
}

/// The open Edit Payment Plan window.
#[derive(Clone, Debug)]
pub struct PayPlanView {
    pub plan: PayPlan,
    /// The plan as it was opened (_payPlanOld); `is_new` stands for its IsNew flag.
    pub old: PayPlan,
    pub is_new: bool,
    pub is_ins: bool,
    pub patient: Patient,
    /// _listPayPlanCharges, as edited in the window (saved by Save).
    pub charges: Vec<PayPlanCharge>,
    /// The insurance payments attached (ClaimProcs.GetBundlesForPayPlan).
    pub bundles: Vec<ClaimBundle>,
    /// A patient plan's payments (PaySplits.GetForPayPlan, with the payment's check number, amount and type).
    pub splits: Vec<PlanSplit>,
    pub ins_plan_text: String,
    pub amt_paid: f64,
    /// Change log lines for PayPlanChargeEdit entries (_listLogs).
    pub logs: Vec<String>,
    /// Account adjustments made with the plan adjustments, inserted on Save.
    pub adjustments: Vec<Adjustment>,
    /// The note before Create Schedule appended to it (_payPlanNote).
    pub note_base: String,
    pub categories: Vec<Def>,
    pub providers: Vec<Provider>,
    /// The window's (disabled) signature box, and _isSigOldValid.
    pub sig_box: sheet::PpSigBox,
    pub sig_old_valid: bool,
}

/// One insurance payment bundle: a claim's received lines on one date and check.
#[derive(Clone, Debug, Default)]
pub struct ClaimBundle {
    pub claim_num: i64,
    pub check_num: String,
    pub date_cp: NaiveDate,
    pub check_amt: f64,
    pub claim_payment_num: i64,
    pub pay_type: i64,
    pub prov_num: i64,
    pub ins_pay_amt: f64,
}

/// One patient payment split on a patient payment plan.
#[derive(Clone, Debug, Default)]
pub struct PlanSplit {
    pub split: PaySplit,
    pub check_num: String,
    pub pay_amt: f64,
    pub pay_type: i64,
}

/// What the boxes of the window hold.
#[derive(Clone, Debug, Default)]
pub struct PayPlanFields {
    pub date: String,
    pub amount: String,
    pub date_first_pay: String,
    pub down_payment: String,
    pub apr: String,
    pub interest_delay: String,
    pub date_interest_start: String,
    pub pay_count: String,
    pub period_payment: String,
    pub completed_amt: String,
    pub note: String,
    pub category: i64,
    pub prov_num: i64,
    pub clinic_num: i64,
    /// PayPlanFrequency: 0 weekly, 1 every other week, 2 ordinal weekday, 3 monthly, 4 quarterly.
    pub frequency: i64,
    pub exclude_past: bool,
}

/// What a grid row points at.
#[derive(Clone, Debug, PartialEq)]
pub enum RowTag {
    /// An index into `charges`.
    Charge(usize),
    Claim(i64),
    /// A patient payment split (its SplitNum); double-click opens the payment.
    Split(i64),
}

#[derive(Clone, Debug)]
pub struct PayPlanRow {
    pub cells: Vec<String>,
    pub tag: RowTag,
    /// The last row already due: 24.3 draws a line under it and bolds its payment.
    pub totals_line: bool,
    /// AccountColors: Adjustment or Insurance Payment, as argb.
    pub color: Option<i32>,
}

/// FillCharges: the amortization grid and the totals beside it.
#[derive(Clone, Debug, Default)]
pub struct PayPlanTotals {
    pub rows: Vec<PayPlanRow>,
    pub principal: String,
    pub interest: String,
    pub due: String,
    pub payment: String,
    pub adjustment: String,
    pub balance: String,
    pub total_cost: String,
    pub accumulated_due: String,
    pub princ_paid: String,
    pub total_tx: String,
}

/// Save's questions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PayPlanQuestion {
    /// "Tx Completed Amt and Total Amount do not match, continue?" (OK/Cancel)
    CompletedMismatch,
    /// "Replace existing amortization schedule?" (OK/Cancel)
    ReplaceSchedule,
    /// "Total Tx Amt and Total Amount do not match, continue?" (OK/Cancel; patient plans)
    TxMismatch,
}

impl PayPlanQuestion {
    pub fn text(&self) -> &'static str {
        match self {
            PayPlanQuestion::CompletedMismatch => "Tx Completed Amt and Total Amount do not match, continue?",
            PayPlanQuestion::ReplaceSchedule => "Replace existing amortization schedule?",
            PayPlanQuestion::TxMismatch => "Total Tx Amt and Total Amount do not match, continue?",
        }
    }
}

fn f2(x: f64) -> String {
    format!("{x:.2}")
}

/// ToString("n"): 1,234.56.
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

/// PIn.Double: blank or bad text is 0.
fn pin(t: &str) -> f64 {
    t.trim().replace(',', "").parse().unwrap_or(0.0)
}

fn parse_date(t: &str) -> Option<NaiveDate> {
    crate::format::parse_short_date(t)
}

/// PayPlanEdit.CalcPeriodRate.
pub fn period_rate(apr: f64, frequency: i64) -> f64 {
    if apr == 0.0 {
        return 0.0;
    }
    match frequency {
        0 => apr / 100.0 / 52.0,
        1 => apr / 100.0 / 26.0,
        2 | 3 => apr / 100.0 / 12.0,
        _ => apr / 100.0 / 4.0,
    }
}

/// DateTime.AddMonths.
pub fn add_months_pub(d: NaiveDate, months: i32) -> NaiveDate {
    add_months(d, months)
}

fn add_months(d: NaiveDate, months: i32) -> NaiveDate {
    // DateTime.AddMonths: the day is clipped to the month's length.
    let total = d.year() * 12 + d.month0() as i32 + months;
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    let last = (28..=31).rev().find(|day| NaiveDate::from_ymd_opt(y, m, *day).is_some()).unwrap_or(28);
    NaiveDate::from_ymd_opt(y, m, d.day().min(last)).unwrap_or(d)
}

/// PayPlanEdit.GetOrdinalOfMonth.
fn ordinal_of_month(d: NaiveDate) -> i64 {
    let same = |days: i64| (d - Duration::days(days)).month() == d.month();
    if same(28) || same(21) {
        4
    } else if same(14) {
        3
    } else if same(7) {
        2
    } else {
        1
    }
}

/// PayPlanEdit.CalcNextPeriodDate.
pub fn next_period_date(first: NaiveDate, n: i64, frequency: i64) -> NaiveDate {
    match frequency {
        0 => first + Duration::days(7 * n),
        1 => first + Duration::days(14 * n),
        2 => {
            let rough = add_months(first, n as i32);
            let dow_first = first.weekday().num_days_from_sunday() as i64;
            let first_of_month = NaiveDate::from_ymd_opt(rough.year(), rough.month(), 1).unwrap();
            let dow_month = first_of_month.weekday().num_days_from_sunday() as i64;
            let day = if dow_month == dow_first {
                1
            } else if dow_month < dow_first {
                dow_first - dow_month + 1
            } else {
                7 - (dow_month - dow_first) + 1
            };
            let base = NaiveDate::from_ymd_opt(rough.year(), rough.month(), day as u32).unwrap();
            base + Duration::days(7 * (ordinal_of_month(first) - 1))
        }
        3 => add_months(first, n as i32),
        _ => add_months(first, 3 * n as i32),
    }
}

/// PayPlanEdit.CalculatePeriodPayment: the payment per period, from the term or as typed.
pub fn period_payment(apr: f64, frequency: i64, typed: f64, pay_count: i64, principal: f64, down: f64) -> f64 {
    if pay_count == 0 {
        return typed;
    }
    let p = principal - down;
    let rate = period_rate(apr, frequency);
    let exact = if apr == 0.0 { p / pay_count as f64 } else { p * rate / (1.0 - (1.0 + rate).powf(-(pay_count as f64))) };
    (exact * 100.0).ceil() / 100.0
}

/// PayPlanEdit.GetPayScheduleFromFrequency.
fn schedule_of(frequency: i64) -> PaymentSchedule {
    PaymentSchedule(match frequency {
        0 => 2,
        1 => 3,
        2 => 1,
        4 => 4,
        _ => 0,
    })
}

/// FormPaymentPlanOptions: the radio checked for a schedule.
fn frequency_of(s: PaymentSchedule) -> i64 {
    match s.0 {
        2 => 0,
        3 => 1,
        1 => 2,
        4 => 4,
        _ => 3,
    }
}

/// Math.Round(double, 2) in .NET Framework: scaled by 100, then halves to even.
fn math_round2(x: f64) -> f64 {
    if x.abs() >= 1e16 {
        return x;
    }
    let v = x * 100.0;
    let mut flr = (v + 0.5).floor();
    if flr == v + 0.5 && flr % 2.0 != 0.0 {
        flr -= 1.0;
    }
    flr / 100.0
}

/// Money in decimal steps as 24.3 does it (C# decimal): cents as integers.
/// PayPlanCharge.IsCreditAdjustment.
fn is_credit_adjustment(c: &PayPlanCharge) -> bool {
    (c.charge_type == PayPlanChargeType::Credit && c.link_type == PayPlanLinkType::None && c.principal < -0.0000001)
        || (c.charge_type == PayPlanChargeType::Credit && c.link_type == PayPlanLinkType::Adjustment)
}

fn cents(x: f64) -> i64 {
    (x * 100.0).round() as i64
}

impl Session {
    /// The Payment Plan button's Insurance Payment Plan (PayPlanHelper with PayPlanModes.Insurance): the plan is
    /// inserted first, then its window opens as new; Cancel deletes it again.
    pub fn pay_plan_new_ins(&mut self, pat_num: i64) -> Result<(PayPlanView, PayPlanFields)> {
        self.require(EnumPermType::PayPlanEdit)?;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        if self.db.pref("TransworldServiceEnabled")?.as_deref() == Some("1") {
            return not_built("Payment plans for families sent to collections");
        }
        let mut plan = PayPlan { pat_num, guarantor: 0, pay_plan_date: self.today(), completed_amt: 0.0, ..Default::default() };
        self.db.insert(&mut plan)?;
        let plan = self.db.select_one::<PayPlan>(plan.pay_plan_num)?.unwrap_or(plan);
        self.pay_plan_view(plan, true, true, pat.est_balance)
    }

    /// Double-click on a payment plan in the Account (FormPayPlan for a plan that exists).
    pub fn pay_plan_open(&mut self, pay_plan_num: i64) -> Result<(PayPlanView, PayPlanFields)> {
        let Some(plan) = self.db.select_one::<PayPlan>(pay_plan_num)? else { return fail("This payment plan has been deleted by another user.") };
        if plan.is_dynamic {
            return not_built("Dynamic payment plans");
        }
        // A patient plan (no insurance plan) opens as 24.3's "Old Payment Plan".
        let is_ins = plan.plan_num != 0;
        self.pay_plan_view(plan, false, is_ins, 0.0)
    }

    fn pay_plan_view(&mut self, plan: PayPlan, is_new: bool, is_ins: bool, total_amt: f64) -> Result<(PayPlanView, PayPlanFields)> {
        let patient = self.db.select_one::<Patient>(plan.pat_num)?.unwrap_or_default();
        let charges = if is_new { vec![] } else { self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ? ORDER BY ChargeDate, PayPlanChargeNum", (plan.pay_plan_num,))? };
        let categories = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::PayPlanCategories.0,))?;
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let clinic_num = if !clinics_on {
            0
        } else if is_new {
            patient.clinic_num
        } else {
            charges.first().map_or(0, |c| c.clinic_num)
        };
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let prov_num = charges.first().map_or(patient.pri_prov, |c| c.prov_num);
        let amt_paid = self.pay_plan_amt_paid(&plan)?;
        let ins_plan_text = self.ins_plan_descript(plan.plan_num, plan.ins_sub_num, plan.pat_num)?;
        let today = self.today();
        let mut f = PayPlanFields {
            date: crate::format::short_date(plan.pay_plan_date),
            down_payment: f2(plan.down_payment),
            apr: plan.apr.to_string(),
            completed_amt: f2(plan.completed_amt),
            note: plan.note.clone(),
            category: plan.plan_category,
            prov_num,
            clinic_num,
            frequency: frequency_of(plan.pay_schedule),
            exclude_past: self.db.pref("PayPlansExcludePastActivity")?.as_deref() == Some("1"),
            ..Default::default()
        };
        if plan.number_of_payments != 0 {
            f.pay_count = plan.number_of_payments.to_string();
        } else {
            f.period_payment = f2(plan.pay_amt);
        }
        if is_new {
            f.amount = f2(total_amt);
            f.date_first_pay = crate::format::short_date(add_months(today, 1));
        } else if plan.date_interest_start.year() >= 1880 {
            f.date_interest_start = crate::format::short_date(plan.date_interest_start);
        }
        if pin(&f.apr) == 0.0 {
            f.date_interest_start.clear();
            f.interest_delay.clear();
        }
        let bundles = self.pay_plan_bundles(plan.pay_plan_num)?;
        let splits = if plan.plan_num == 0 { self.pay_plan_splits(plan.pay_plan_num)? } else { vec![] };
        let mut v = PayPlanView {
            old: plan.clone(),
            plan,
            is_new,
            is_ins,
            patient,
            charges,
            bundles,
            splits,
            ins_plan_text,
            amt_paid,
            logs: vec![],
            adjustments: vec![],
            note_base: f.note.clone(),
            categories,
            providers,
            sig_box: Default::default(),
            sig_old_valid: false,
        };
        // Load: FillSignatureBox, then _isSigOldValid.
        let shown = self.pay_plan_sig_shown(&v.plan)?;
        v.sig_box.fill(shown);
        v.sig_old_valid = !v.plan.signature.is_empty() && !v.sig_box.invalid && !v.sig_box.blank();
        Ok((v, f))
    }

    /// PayPlans.GetAmtPaid.
    fn pay_plan_amt_paid(&mut self, plan: &PayPlan) -> Result<f64> {
        let rows = if plan.plan_num == 0 {
            self.db.rows("SELECT SUM(paysplit.SplitAmt) FROM paysplit WHERE paysplit.PayPlanNum = ? GROUP BY paysplit.PayPlanNum", (plan.pay_plan_num,))?
        } else {
            self.db.rows(
                &format!(
                    "SELECT SUM(claimproc.InsPayAmt) FROM claimproc WHERE claimproc.Status IN({},{},{}) AND claimproc.PayPlanNum = ?",
                    ClaimProcStatus::Received.0,
                    ClaimProcStatus::Supplemental.0,
                    ClaimProcStatus::CapClaim.0
                ),
                (plan.pay_plan_num,),
            )?
        };
        Ok(rows.first().map_or(0.0, |r| r[0].as_f64()))
    }

    /// PaySplits.GetForPayPlan: the plan's splits with their payment's check number, amount and type, by DatePay.
    fn pay_plan_splits(&mut self, pay_plan_num: i64) -> Result<Vec<PlanSplit>> {
        let splits = self.db.select::<PaySplit>("WHERE PayPlanNum = ? ORDER BY DatePay", (pay_plan_num,))?;
        let mut out = vec![];
        for sp in splits {
            let pay = self.db.select_one::<Payment>(sp.pay_num)?.unwrap_or_default();
            out.push(PlanSplit { split: sp, check_num: pay.check_num, pay_amt: pay.pay_amt, pay_type: pay.pay_type });
        }
        Ok(out)
    }

    /// ClaimProcs.GetBundlesForPayPlan.
    fn pay_plan_bundles(&mut self, pay_plan_num: i64) -> Result<Vec<ClaimBundle>> {
        let rows = self.db.rows(
            &format!(
                "SELECT claimproc.ClaimNum,MAX(claimpayment.CheckNum) CheckNum,claimproc.DateCP,MAX(claimpayment.CheckAmt) CheckAmt,claimproc.ClaimPaymentNum,MAX(claimpayment.PayType) PayType, claimproc.ProvNum,SUM(claimproc.InsPayAmt) InsPayAmt \
                 FROM claimproc LEFT JOIN claimpayment ON claimproc.ClaimPaymentNum=claimpayment.ClaimPaymentNum \
                 WHERE PayPlanNum = ? AND claimproc.Status IN ({},{},{}) \
                 GROUP BY claimproc.ClaimNum,claimproc.DateCP,claimproc.ClaimPaymentNum,claimproc.ProvNum ORDER BY claimproc.DateCP",
                ClaimProcStatus::Received.0,
                ClaimProcStatus::Supplemental.0,
                ClaimProcStatus::CapClaim.0
            ),
            (pay_plan_num,),
        )?;
        Ok(rows
            .iter()
            .map(|r| ClaimBundle {
                claim_num: r[0].as_i64(),
                check_num: r[1].as_str(),
                date_cp: r[2].as_date(),
                check_amt: r[3].as_f64(),
                claim_payment_num: r[4].as_i64(),
                pay_type: r[5].as_i64(),
                prov_num: r[6].as_i64(),
                ins_pay_amt: r[7].as_f64(),
            })
            .collect())
    }

    /// InsPlans.GetDescript.
    pub fn ins_plan_descript(&mut self, plan_num: i64, ins_sub_num: i64, pat_num: i64) -> Result<String> {
        if plan_num == 0 {
            return Ok(String::new());
        }
        let Some(plan) = self.db.select_one::<InsPlan>(plan_num)? else { return Ok(String::new()) };
        let Some(sub) = self.db.select_one::<InsSub>(ins_sub_num)? else { return Ok(String::new()) };
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let fam = self.db.select::<Patient>("WHERE Guarantor = ?", (pat.guarantor,))?;
        let subscriber = match fam.iter().find(|p| p.pat_num == sub.subscriber) {
            Some(p) => crate::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i),
            None => self.db.select_one::<Patient>(sub.subscriber)?.map(|p| crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).unwrap_or_default(),
        };
        let fam_nums: Vec<String> = fam.iter().map(|p| p.pat_num.to_string()).collect();
        let fam_plans = self.db.rows(&format!("SELECT DISTINCT PlanNum FROM inssub WHERE Subscriber IN ({})", fam_nums.join(",")), ())?;
        let mut out = String::new();
        if !fam_plans.iter().any(|r| r[0].as_i64() == plan_num) {
            out += "(other fam):";
        }
        let mut carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
        if carrier.chars().count() > 20 {
            carrier = carrier.chars().take(20).collect::<String>() + "...";
        }
        out += &carrier;
        out += &format!(" ({subscriber})");
        Ok(out)
    }

    /// Change (butChangePlan_Click): the insurance plan picked from the family's plans.
    pub fn pay_plan_set_ins(&mut self, v: &mut PayPlanView, ins_sub_num: i64) -> Result<()> {
        let Some(sub) = self.db.select_one::<InsSub>(ins_sub_num)? else { return fail("Please select a plan first.") };
        v.plan.plan_num = sub.plan_num;
        v.plan.ins_sub_num = sub.ins_sub_num;
        v.ins_plan_text = self.ins_plan_descript(v.plan.plan_num, v.plan.ins_sub_num, v.plan.pat_num)?;
        Ok(())
    }

    /// FillCharges: the grid rows with running balances, the totals, and the Total Amount and first payment date
    /// as the charges give them (written back into `f`).
    pub fn pay_plan_fill(&mut self, v: &PayPlanView, f: &mut PayPlanFields) -> Result<PayPlanTotals> {
        let provs: HashMap<i64, Provider> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p)).collect();
        let colors = self.db.select::<Def>("WHERE Category = ?", (DefCat::AccountColors.0,))?;
        let color = |name: &str| colors.iter().find(|d| d.item_name == name).map(|d| d.item_color);
        let pay_types: HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::InsurancePaymentType.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let today = self.today();
        let mut rows: Vec<(NaiveDate, PayPlanRow)> = vec![];
        let mut ordinal = 1;
        for (i, c) in v.charges.iter().enumerate() {
            if c.charge_type == PayPlanChargeType::Credit {
                continue;
            }
            // PayPlanL.CreateRowForPayPlanCharge.
            let mut descript = format!("#{ordinal}");
            if !c.note.is_empty() {
                descript += &format!(" {}", c.note);
                if c.note.trim().to_lowercase().contains("recalculated based on") {
                    descript = c.note.clone();
                }
            }
            let abbr = provs.get(&c.prov_num).map_or(String::new(), |p| p.abbr.clone());
            let mut cells = vec![crate::format::short_date(c.charge_date), abbr, descript];
            let mut col = None;
            if c.principal < 0.0 && c.is_offset {
                cells.extend([n2(c.principal), String::new(), String::new(), String::new()]);
            } else if c.principal < 0.0 {
                cells.extend([String::new(), String::new(), String::new(), String::new()]);
                col = color("Adjustment");
                cells.push(n2(c.principal));
            } else {
                cells.extend([n2(c.principal), n2(c.interest), n2(c.principal + c.interest), String::new(), String::new()]);
            }
            if cells.len() < 8 {
                cells.push(String::new());
            }
            cells.push(String::new());
            rows.push((c.charge_date, PayPlanRow { cells, tag: RowTag::Charge(i), totals_line: false, color: col }));
            if !c.note.trim().to_lowercase().contains("recalculated based on") {
                ordinal += 1;
            }
        }
        if v.plan.plan_num == 0 {
            let pay_types: HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaymentTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
            for ps in &v.splits {
                // PayPlanL.CreateRowForPatientPayPlanSplit.
                let mut descript = pay_types.get(&ps.pay_type).cloned().unwrap_or_default();
                if !ps.check_num.is_empty() {
                    descript += &format!(" #{}", ps.check_num);
                }
                descript += &format!(" {}", crate::format::currency(ps.split.split_amt));
                if ps.pay_amt != ps.split.split_amt {
                    descript += "(split)";
                }
                let abbr = provs.get(&ps.split.prov_num).map_or(String::new(), |p| p.abbr.clone());
                let cells = vec![crate::format::short_date(ps.split.date_pay), abbr, descript, String::new(), String::new(), String::new(), n2(ps.split.split_amt), String::new(), String::new()];
                rows.push((ps.split.date_pay, PayPlanRow { cells, tag: RowTag::Split(ps.split.split_num), totals_line: false, color: color("Payment") }));
            }
        }
        for b in &v.bundles {
            // PayPlanL.CreateRowForClaimProcs.
            let mut descript = pay_types.get(&b.pay_type).cloned().unwrap_or_default();
            if !b.check_num.is_empty() {
                descript += &format!(" #{}", b.check_num);
            }
            if b.claim_payment_num == 0 {
                descript += "No Finalized Payment";
            } else {
                descript += &format!(" {}", crate::format::currency(b.check_amt));
                if b.check_amt != b.ins_pay_amt {
                    descript += " (split)";
                }
            }
            let lname = provs.get(&b.prov_num).map_or(String::new(), |p| p.l_name.clone());
            let cells = vec![crate::format::short_date(b.date_cp), lname, descript, String::new(), String::new(), String::new(), n2(b.ins_pay_amt), String::new(), String::new()];
            rows.push((b.date_cp, PayPlanRow { cells, tag: RowTag::Claim(b.claim_num), totals_line: false, color: color("Insurance Payment") }));
        }
        // PayPlanL.ComparePayPlanRows, with List.Sort.
        let recalc = |r: &PayPlanRow| r.cells[2].trim().to_lowercase().contains("recalculated based on");
        crate::dotnet_sort::sort_by(&mut rows, |(da, a), (db, b)| {
            da.cmp(db).then_with(|| {
                use std::cmp::Ordering::*;
                match (recalc(a), recalc(b)) {
                    (true, false) => return Greater,
                    (false, true) => return Less,
                    (true, true) => return if pin(&a.cells[3]) < pin(&b.cells[3]) { Greater } else { Less },
                    _ => {}
                }
                match (&a.tag, &b.tag) {
                    (RowTag::Charge(_), RowTag::Claim(_) | RowTag::Split(_)) => return Less,
                    (RowTag::Claim(_) | RowTag::Split(_), RowTag::Charge(_)) => return Greater,
                    (RowTag::Charge(_), RowTag::Charge(_)) => {
                        if a.cells[7].is_empty() && !b.cells[7].is_empty() {
                            return Less;
                        }
                        if !a.cells[7].is_empty() && b.cells[7].is_empty() {
                            return Greater;
                        }
                    }
                    _ => {}
                }
                a.cells[2].cmp(&b.cells[2])
            })
        });
        let mut t = PayPlanTotals::default();
        let (mut bal, mut neg_adj, mut princ, mut int, mut pay) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let mut totals_at: Option<usize> = None;
        for (d, r) in rows.iter() {
            let shown = !f.exclude_past || *d > today;
            if shown {
                t.rows.push(r.clone());
            }
            if !r.cells[3].is_empty() {
                princ += pin(&r.cells[3]);
                bal += pin(&r.cells[3]);
            }
            if !r.cells[4].is_empty() {
                int += pin(&r.cells[4]);
                bal += pin(&r.cells[4]);
            } else if !r.cells[6].is_empty() {
                pay += pin(&r.cells[6]);
                bal -= pin(&r.cells[6]);
            }
            if !r.cells[7].is_empty() {
                bal += pin(&r.cells[7]);
                neg_adj -= pin(&r.cells[7]);
            }
            if shown {
                let last = t.rows.len() - 1;
                t.rows[last].cells[8] = f2(bal);
            }
            if *d <= today {
                t.principal = f2(princ);
                t.interest = f2(int);
                t.due = f2(princ + int);
                t.payment = f2(pay);
                t.adjustment = f2(neg_adj);
                t.balance = f2(bal);
                if !t.rows.is_empty() {
                    totals_at = Some(t.rows.len() - 1);
                }
            }
        }
        if let Some(i) = totals_at {
            t.rows[i].totals_line = true;
        }
        let neg_total: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal < 0.0).map(|c| c.principal).sum();
        let (mut tp, mut ti, mut debits) = (0.0, 0.0, 0);
        for c in v.charges.iter().filter(|c| c.charge_type != PayPlanChargeType::Credit) {
            debits += 1;
            if c.charge_type == PayPlanChargeType::Debit && c.principal >= 0.0 {
                tp += c.principal;
                ti += c.interest;
            }
        }
        if debits > 0 {
            f.amount = f2(tp + neg_total);
        }
        t.total_cost = f2(tp + ti + neg_total);
        let mut debits_sorted: Vec<&PayPlanCharge> = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit).collect();
        debits_sorted.sort_by_key(|c| c.charge_date);
        if debits_sorted.len() > 1 {
            debits_sorted.retain(|c| !c.note.contains("Down payment"));
        }
        if let Some(first) = debits_sorted.first() {
            f.date_first_pay = crate::format::short_date(first.charge_date);
        }
        // PayPlans.GetAccumDue and GetPrincPaid.
        let accum: f64 = v.charges.iter().filter(|c| c.charge_date <= today && c.charge_type == PayPlanChargeType::Debit).map(|c| c.principal + c.interest).sum();
        t.accumulated_due = f2(accum);
        let mut left = v.amt_paid;
        let mut princ_paid = 0.0;
        for c in v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit) {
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
        t.princ_paid = f2(princ_paid);
        t.total_tx = f2(v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit).map(|c| c.principal).sum());
        Ok(t)
    }

    /// PayPlanEdit.CreateDebitCharge.
    fn pay_plan_debit(&mut self, plan: &PayPlan, prov: i64, clinic: i64, principal: f64, interest: f64, date: NaiveDate, note: &str) -> Result<PayPlanCharge> {
        let pat = self.db.select_one::<Patient>(plan.pat_num)?.unwrap_or_default();
        let in_fam = plan.guarantor != 0 && !self.db.select::<Patient>("WHERE Guarantor = ? AND PatNum = ?", (pat.guarantor, plan.guarantor))?.is_empty();
        Ok(PayPlanCharge {
            pay_plan_num: plan.pay_plan_num,
            guarantor: if in_fam { plan.pat_num } else { plan.guarantor },
            pat_num: plan.pat_num,
            charge_date: date,
            interest,
            principal,
            note: note.into(),
            charge_type: PayPlanChargeType::Debit,
            prov_num: prov,
            clinic_num: clinic,
            ..Default::default()
        })
    }

    /// Create Schedule (butCreateSched_Click). `replace_ok`: OK to "Replace existing amortization schedule?".
    /// Ok(Some(question)) when 24.3 asks; the note gets its line and `info` 24.3's warning when the terms never pay off.
    pub fn pay_plan_create_schedule(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, replace_ok: bool) -> Result<Option<PayPlanQuestion>> {
        let bad = |t: &str| !t.trim().is_empty() && t.trim().replace(',', "").parse::<f64>().is_err();
        let bad_date = |t: &str| !t.trim().is_empty() && parse_date(t).is_none();
        if bad_date(&f.date) || bad(&f.amount) || bad_date(&f.date_first_pay) || bad(&f.down_payment) || bad(&f.apr) || bad(&f.interest_delay) || bad_date(&f.date_interest_start) || bad(&f.pay_count) || bad(&f.period_payment) || bad(&f.completed_amt) {
            return fail("Please fix data entry errors first.");
        }
        if f.amount.trim().is_empty() || pin(&f.amount) == 0.0 {
            return fail("Please enter an amount first.");
        }
        if f.date_first_pay.trim().is_empty() {
            f.date_first_pay = crate::format::short_date(self.today());
        }
        if f.down_payment.trim().is_empty() {
            f.down_payment = "0".into();
        }
        if f.apr.trim().is_empty() {
            f.apr = "0".into();
        }
        // CalculateDateInterestStartFromInterestDelay.
        let delay = pin(&f.interest_delay) as i64;
        if delay != 0 {
            let first = parse_date(&f.date_first_pay).unwrap_or(self.today());
            f.date_interest_start = crate::format::short_date(next_period_date(first, delay, f.frequency));
            f.interest_delay.clear();
        }
        if f.pay_count.trim().is_empty() && f.period_payment.trim().is_empty() {
            return fail("Please enter a term or payment amount first.");
        }
        if f.pay_count.trim().is_empty() && pin(&f.period_payment) == 0.0 {
            return fail("Payment cannot be 0.");
        }
        if !f.pay_count.trim().is_empty() && !f.period_payment.trim().is_empty() {
            return fail("Please choose either Number of Payments or Payment Amt.");
        }
        if f.period_payment.trim().is_empty() && (pin(&f.pay_count) as i64) < 1 {
            return fail("Term cannot be less than 1.");
        }
        if pin(&f.amount) - pin(&f.down_payment) < 0.0 {
            return fail("Down payment must be less than or equal to total amount.");
        }
        if v.charges.iter().any(|c| c.charge_type == PayPlanChargeType::Debit) {
            if !replace_ok {
                return Ok(Some(PayPlanQuestion::ReplaceSchedule));
            }
            v.charges.retain(|c| c.charge_type != PayPlanChargeType::Debit);
        }
        let date = parse_date(&f.date).unwrap_or(cd_model::table::MIN_DATE);
        self.global_date_lock(EnumPermType::PayPlanEdit, date)?;
        // GetTermsFromUI.
        let apr = pin(&f.apr);
        let first = parse_date(&f.date_first_pay).unwrap_or(cd_model::table::MIN_DATE);
        let interest_start = parse_date(&f.date_interest_start).unwrap_or(cd_model::table::MIN_DATE);
        let count = pin(&f.pay_count) as i64;
        let principal = pin(&f.amount);
        let down = pin(&f.down_payment);
        let pay = period_payment(apr, f.frequency, pin(&f.period_payment), count, principal, down);
        v.plan.down_payment = down;
        v.plan.apr = apr;
        v.plan.pay_schedule = schedule_of(f.frequency);
        v.plan.number_of_payments = count as i32;
        v.plan.pay_amt = if count == 0 { pay } else { 0.0 };
        v.plan.date_interest_start = interest_start;
        // PayPlanEdit.CreateScheduleCharges.
        let plan = v.plan.clone();
        let rate = period_rate(apr, f.frequency);
        let mut left = cents(principal - down);
        let mut prev = left;
        let mut n = 0;
        let mut valid = true;
        if down != 0.0 {
            let c = self.pay_plan_debit(&plan, f.prov_num, f.clinic_num, down, 0.0, self.today(), "Down payment")?;
            v.charges.push(c);
        }
        while left > 0 && n < 2000 {
            if left > prev {
                v.charges.retain(|c| c.charge_type != PayPlanChargeType::Debit);
                valid = false;
                break;
            }
            prev = left;
            let mut c = self.pay_plan_debit(&plan, f.prov_num, f.clinic_num, 0.0, 0.0, next_period_date(first, n, f.frequency), "")?;
            if c.charge_date >= interest_start {
                c.interest = math_round2((left as f64 / 100.0) * rate);
            }
            c.principal = pay - c.interest;
            if (count > 0 && n == count - 1) || left + cents(c.interest) <= cents(pay) {
                c.principal = left as f64 / 100.0;
            }
            left -= cents(c.principal);
            v.charges.push(c);
            n += 1;
        }
        let totals = self.pay_plan_fill(v, f)?;
        // SetNote.
        f.note = format!(
            "{}{} - Date of Agreement: {}, Total Amount: {}, APR: {}, Total Cost of Loan: {}",
            v.note_base,
            crate::format::short_date(self.today()),
            f.date,
            f.amount,
            f.apr,
            totals.total_cost
        );
        let neg: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal < 0.0).map(|c| c.principal).sum();
        if neg != 0.0 {
            f.note += &format!(", Adjustment: {}", f2(neg));
        }
        if !valid {
            return fail("This payment plan will never be paid off. The interest being charged on each payment is greater than the payment amount. Choose a lower interest rate or a higher payment amount.");
        }
        Ok(None)
    }

    /// HasErrors.
    fn pay_plan_errors(&mut self, f: &PayPlanFields, rows: usize, allow_no_charges: bool, closing: bool) -> Result<()> {
        let bad_date = |t: &str| !t.trim().is_empty() && parse_date(t).is_none();
        if bad_date(&f.date) || (!f.completed_amt.trim().is_empty() && f.completed_amt.trim().replace(',', "").parse::<f64>().is_err()) {
            return fail("Please fix data entry errors first.");
        }
        if rows == 0 && !allow_no_charges {
            return fail("An amortization schedule must be created first.");
        }
        if f.prov_num == 0 {
            return fail("A provider must be selected first.");
        }
        let date = parse_date(&f.date).unwrap_or(cd_model::table::MIN_DATE);
        if date > self.today() && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
            return fail("Payment plan date cannot be set for the future.");
        }
        if !closing {
            self.global_date_lock(EnumPermType::PayPlanEdit, date)?;
        }
        Ok(())
    }

    /// Save (butSave_Click): Ok(Some(question)) when 24.3 asks; `answered` lists the questions answered OK. A closed
    /// plan's Save is Reopen: it only reopens the window's plan (returns Ok(None) without saving; `v.plan.is_closed`
    /// turns false).
    pub fn pay_plan_save(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, answered: &[PayPlanQuestion]) -> Result<Option<PayPlanQuestion>> {
        if v.plan.is_closed {
            v.plan.is_closed = false;
            return fail("");
        }
        let rows = self.pay_plan_fill(v, f)?.rows.len();
        self.pay_plan_errors(f, rows, true, false)?;
        if v.is_ins && v.plan.plan_num == 0 {
            return fail("An insurance plan must be selected.");
        }
        if self.db.pref("RigorousAccounting")?.as_deref() == Some("0") {
            let total_tx: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit).map(|c| c.principal).sum();
            if total_tx != 0.0 && v.plan.plan_num == 0 && v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit).any(|c| c.proc_num == 0 && !is_credit_adjustment(c)) {
                return fail("All treatment credits (excluding adjustments) must have a procedure.");
            }
        }
        if v.is_ins {
            if pin(&f.completed_amt) != pin(&f.amount) && !answered.contains(&PayPlanQuestion::CompletedMismatch) {
                return Ok(Some(PayPlanQuestion::CompletedMismatch));
            }
        } else {
            let total_tx: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit).map(|c| c.principal).sum();
            let version = self.db.pref("PayPlansVersion")?.unwrap_or_default();
            // textTotalTxAmt holds the sum as "f" text; compare as 24.3 does, through that text.
            if pin(&f2(total_tx)) != pin(&f.amount) && version != "4" && !answered.contains(&PayPlanQuestion::TxMismatch) {
                return Ok(Some(PayPlanQuestion::TxMismatch));
            }
        }
        self.pay_plan_save_data(v, f, false)?;
        Ok(None)
    }

    /// Print and Sign & Print: HasErrors(allowNoCharges) then SaveData (Print's skips the log entries).
    pub fn pay_plan_save_for_sheet(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, printing: bool) -> Result<()> {
        let rows = self.pay_plan_fill(v, f)?.rows.len();
        self.pay_plan_errors(f, rows, true, false)?;
        self.pay_plan_save_data(v, f, printing)
    }

    /// SaveData.
    fn pay_plan_save_data(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, printing: bool) -> Result<()> {
        if f.apr.trim().is_empty() {
            f.apr = "0".into();
        }
        v.plan.pay_plan_date = parse_date(&f.date).unwrap_or(cd_model::table::MIN_DATE);
        v.plan.note = f.note.clone();
        v.plan.completed_amt = pin(&f.completed_amt);
        v.plan.plan_category = f.category;
        if v.is_ins {
            v.charges.retain(|c| c.charge_type != PayPlanChargeType::Credit);
            v.charges.push(PayPlanCharge {
                charge_date: v.plan.pay_plan_date,
                charge_type: PayPlanChargeType::Credit,
                guarantor: v.plan.guarantor,
                note: format!("Expected Payments from {}", v.ins_plan_text),
                pat_num: v.plan.pat_num,
                pay_plan_num: v.plan.pay_plan_num,
                principal: pin(&f.completed_amt),
                ..Default::default()
            });
        }
        let user = self.user.clone();
        let pat = v.patient.clone();
        for a in v.adjustments.iter_mut() {
            self.db.insert(a)?;
            let text = format!("Adjustment created from payment plan for {}, {}", crate::format::patient_fl(&pat), crate::format::currency(a.adj_amt));
            security_log::write(&mut self.db, &user, EnumPermType::AdjustmentCreate, pat.pat_num, &text, 0)?;
        }
        v.adjustments.clear();
        let Some(db) = self.db.select_one::<PayPlan>(v.plan.pay_plan_num)? else { return fail("This payment plan has been deleted by another user.") };
        self.db.update(&v.plan, &db)?;
        if !printing {
            self.pay_plan_logs(v)?;
        }
        for c in v.charges.iter_mut() {
            c.clinic_num = f.clinic_num;
            c.prov_num = f.prov_num;
        }
        // PayPlanCharges.Sync: the list is sorted by key first with List.Sort, which is not stable, so new charges
        // go in in that order (and the window's list keeps it).
        crate::dotnet_sort::sort_by(&mut v.charges, |a, b| a.pay_plan_charge_num.cmp(&b.pay_plan_charge_num));
        let in_db = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (v.plan.pay_plan_num,))?;
        for c in v.charges.iter_mut() {
            if c.pay_plan_charge_num == 0 {
                self.db.insert(c)?;
            } else if let Some(o) = in_db.iter().find(|o| o.pay_plan_charge_num == c.pay_plan_charge_num) {
                self.db.update(&*c, o)?;
            }
        }
        for o in &in_db {
            if !v.charges.iter().any(|c| c.pay_plan_charge_num == o.pay_plan_charge_num) {
                self.db.execute("DELETE FROM payplancharge WHERE PayPlanChargeNum = ?", (o.pay_plan_charge_num,))?;
            }
        }
        if let Some(first) = v.charges.first() {
            for l in std::mem::take(&mut v.logs) {
                security_log::write(&mut self.db, &user, EnumPermType::PayPlanChargeEdit, first.pat_num, &l, 0)?;
            }
        }
        v.logs.clear();
        // Later saves of this window are not "created" any more.
        v.old = v.plan.clone();
        v.is_new = false;
        Ok(())
    }

    /// FillSignatureBox: the window's box refilled with the plan's signature under its key as it stands now (after
    /// Create Schedule, Recalculate and Add).
    pub fn pay_plan_sig_refill(&mut self, v: &mut PayPlanView) -> Result<()> {
        let shown = self.pay_plan_sig_shown(&v.plan)?;
        v.sig_box.fill(shown);
        Ok(())
    }

    /// PayPlanL.MakeSecLogEntries (the signature lines from the window's box).
    fn pay_plan_logs(&mut self, v: &PayPlanView) -> Result<()> {
        let (p, o) = (&v.plan, &v.old);
        let kind = if p.plan_num == 0 { if p.is_dynamic { "" } else { "Patient " } } else { "Insurance " };
        let user = self.user.clone();
        let log = |s: &mut Session, text: String| security_log::write_full(&mut s.db, &user, EnumPermType::PayPlanEdit, p.pat_num, &text, o.pay_plan_num, cd_model::table::MIN_DATE.and_hms_opt(0, 0, 0).unwrap());
        if v.is_new {
            return log(self, format!("{kind}Payment Plan created."));
        }
        if !p.is_closed && o.is_closed {
            log(self, format!("{kind}Payment Plan reopened."))?;
        }
        if let Some(t) = sheet::sig_log_text(kind, &v.sig_box, v.sig_old_valid) {
            log(self, t)?;
        }
        if o.guarantor != p.guarantor {
            let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Patient>(n)?.map(|x| crate::format::name_lf(&x.l_name, &x.f_name, &x.preferred, &x.middle_i)).unwrap_or_default()) };
            let (a, b) = (name(self, o.guarantor)?, name(self, p.guarantor)?);
            log(self, format!("{kind}Payment Plan guarantor changed from {a} to {b}."))?;
        }
        if o.completed_amt != p.completed_amt {
            log(self, format!("{kind}Payment Plan completed amount changed."))?;
        }
        if o.plan_num != p.plan_num {
            log(self, format!("{kind}Payment Plan ins plan changed."))?;
        }
        if o.note != p.note {
            log(self, format!("{kind}Payment Plan note changed."))?;
        }
        if p.is_closed && !o.is_closed {
            log(self, format!("{kind}Payment Plan closed."))?;
        }
        Ok(())
    }

    /// Delete (butDelete_Click) after its OK/Cancel question; PayPlans.Delete.
    pub fn pay_plan_delete(&mut self, v: &PayPlanView, f: &PayPlanFields) -> Result<()> {
        let date = parse_date(&f.date).unwrap_or(cd_model::table::MIN_DATE);
        self.global_date_lock(EnumPermType::PayPlanEdit, date)?;
        self.pay_plan_delete_row(&v.plan)?;
        let user = self.user.clone();
        let text = format!("{} Payment Plan deleted.", if v.old.plan_num == 0 { "Patient" } else { "Insurance" });
        security_log::write_full(&mut self.db, &user, EnumPermType::PayPlanEdit, v.patient.pat_num, &text, v.old.pay_plan_num, cd_model::table::MIN_DATE.and_hms_opt(0, 0, 0).unwrap())
    }

    /// Cancel on a new plan (FormPayPlan_Closing): the plan inserted for the window is deleted again.
    pub fn pay_plan_cancel_new(&mut self, v: &PayPlanView) -> Result<()> {
        if !v.is_new {
            return Ok(());
        }
        self.pay_plan_delete_row(&v.plan)
    }

    pub(crate) fn pay_plan_delete_row_pub(&mut self, plan: &PayPlan) -> Result<()> {
        self.pay_plan_delete_row(plan)
    }

    /// PayPlans.Delete.
    fn pay_plan_delete_row(&mut self, plan: &PayPlan) -> Result<()> {
        let num = plan.pay_plan_num;
        if plan.plan_num == 0 || plan.is_dynamic {
            let n = self.db.rows("SELECT COUNT(*) FROM paysplit WHERE PayPlanNum = ?", (num,))?;
            if n.first().map_or(0, |r| r[0].as_i64()) != 0 {
                return fail("You cannot delete a payment plan with patient payments attached.  Unattach the payments first.");
            }
        } else {
            let n = self.db.rows(&format!("SELECT COUNT(*) FROM claimproc WHERE PayPlanNum = ? AND claimproc.Status IN ({},{})", ClaimProcStatus::Received.0, ClaimProcStatus::Supplemental.0), (num,))?;
            if n.first().map_or(0, |r| r[0].as_i64()) != 0 {
                return fail("You cannot delete a payment plan with insurance payments attached.  Unattach the payments first.");
            }
            for c in self.db.select::<ClaimProc>("WHERE PayPlanNum = ?", (num,))? {
                let mut n = c.clone();
                n.pay_plan_num = 0;
                self.cp_update(&mut n, &c, false)?;
            }
        }
        self.db.execute("DELETE FROM payplancharge WHERE PayPlanNum = ?", (num,))?;
        self.db.execute("DELETE FROM payplanlink WHERE PayPlanNum = ?", (num,))?;
        self.db.execute("DELETE FROM payplan WHERE PayPlanNum = ?", (num,))?;
        self.db.execute("DELETE FROM orthoplanlink WHERE FKey = ? AND LinkType IN (1,2)", (num,))?;
        self.remove_recurring_charges(num)?;
        Ok(())
    }

    /// Close (butCloseOut_Click) for an insurance plan, after "Closing out an insurance payment plan will change
    /// the Tx Completed Amt to match the amount insurance actually paid.  Do you want to continue?" (Yes):
    /// the completed amount becomes what insurance paid, then the plan is closed and saved.
    pub fn pay_plan_close_ins(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields) -> Result<()> {
        let rows = self.pay_plan_fill(v, f)?.rows.len();
        self.pay_plan_errors(f, rows, true, true)?;
        let paid: f64 = v.bundles.iter().map(|b| b.ins_pay_amt).sum();
        f.completed_amt = f2(paid);
        v.plan.is_closed = true;
        self.pay_plan_fill(v, f)?;
        self.pay_plan_save_data(v, f, false)?;
        self.remove_recurring_charges(v.plan.pay_plan_num)?;
        Ok(())
    }

    /// CreditCards.RemoveRecurringCharges: the plan's recurring charges stop and their settings are cleared.
    pub(crate) fn remove_recurring_charges(&mut self, pay_plan_num: i64) -> Result<()> {
        self.db.execute(
            "UPDATE creditcard SET PayPlanNum=0,ChargeAmt=0,DateStart='0001-01-01',DateStop='0001-01-01',ChargeFrequency='' WHERE PayPlanNum=?",
            (pay_plan_num,),
        )?;
        Ok(())
    }

    /// Close Plan for a patient plan (AdjustPatPayPlanChargesForClose): the Yes/No question 24.3 asks first.
    pub fn pay_plan_close_pat_question(&mut self, v: &PayPlanView, f: &PayPlanFields) -> Result<String> {
        let rows = self.pay_plan_fill(v, &mut f.clone())?.rows.len();
        self.pay_plan_errors(f, rows, true, true)?;
        let nums: Vec<i64> = v.charges.iter().filter(|c| c.proc_num != 0).map(|c| c.proc_num).collect();
        let mut prompt = "Interest will be removed from future charges and they will be made due immediately. Would you like to continue?".to_string();
        for n in nums {
            if self.db.select_one::<Procedure>(n)?.is_some_and(|p| p.proc_status != ProcStat::C) {
                prompt = format!("Credits for treatment planned procedures will be removed and total principal may be reduced. {prompt}");
                break;
            }
        }
        Ok(prompt)
    }

    /// Close Plan for a patient plan after Yes: PayPlanEdit.CalculatePatPayPlanCloseoutCharge replaces the future charges
    /// (and the treatment planned credits, dated far ahead), then ClosePayPlan.
    pub fn pay_plan_close_pat(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields) -> Result<()> {
        let today = self.today();
        let nums: Vec<i64> = v.charges.iter().filter(|c| c.proc_num != 0).map(|c| c.proc_num).collect();
        let mut tp: Vec<i64> = vec![];
        for n in nums {
            if let Some(p) = self.db.select_one::<Procedure>(n)? {
                if p.proc_status != ProcStat::C {
                    tp.push(p.proc_num);
                }
            }
        }
        let total_principal: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit).map(|c| c.principal).sum();
        let tp_credits: f64 = v.charges.iter().filter(|c| tp.contains(&c.proc_num)).map(|c| c.principal).sum();
        let other_credits = v.charges.iter().filter(|c| !tp.contains(&c.proc_num) && c.charge_type == PayPlanChargeType::Credit).map(|c| c.principal).sum::<f64>().max(0.0);
        let future: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.charge_date > today).map(|c| c.principal).sum();
        let subtract = tp_credits.min(total_principal - other_credits).max(0.0);
        let closeout = PayPlanCharge {
            pay_plan_num: v.plan.pay_plan_num,
            guarantor: v.plan.pat_num,
            pat_num: v.plan.pat_num,
            charge_date: today,
            interest: 0.0,
            principal: future - subtract,
            note: "Close Out Charge".into(),
            charge_type: PayPlanChargeType::Debit,
            ..Default::default()
        };
        v.charges.retain(|c| c.charge_date <= today);
        v.charges.push(closeout);
        // ClosePayPlan.
        v.plan.is_closed = true;
        self.pay_plan_fill(v, f)?;
        self.pay_plan_save_data(v, f, false)?;
        self.remove_recurring_charges(v.plan.pay_plan_num)?;
        Ok(())
    }

    /// Change guarantor (butChangeGuar_Click) before the patient is picked: 24.3's two refusals.
    pub fn pay_plan_guar_check(&mut self, v: &PayPlanView, f: &PayPlanFields) -> Result<()> {
        if self.pay_plan_amt_paid(&v.plan)? != 0.0 {
            return fail("Not allowed to change the guarantor because payments are attached.");
        }
        if !self.pay_plan_fill(v, &mut f.clone())?.rows.is_empty() {
            return fail("Not allowed to change the guarantor without first clearing the amortization schedule.");
        }
        Ok(())
    }

    /// The picked guarantor.
    pub fn pay_plan_set_guar(&mut self, v: &mut PayPlanView, pat_num: i64) {
        v.plan.guarantor = pat_num;
    }

    /// The guarantor's name for the window (Patients.GetLim(...).GetNameLF()).
    pub fn pay_plan_guar_name(&mut self, v: &PayPlanView) -> Result<String> {
        Ok(self.db.select_one::<Patient>(v.plan.guarantor)?.map(|p| crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).unwrap_or_default())
    }

    /// Add (butAdd_Click): a new charge for today, edited in the charge window before it joins the schedule.
    pub fn pay_plan_new_charge(&mut self, v: &PayPlanView, f: &PayPlanFields) -> Result<PayPlanCharge> {
        let plan = v.plan.clone();
        self.pay_plan_debit(&plan, f.prov_num, f.clinic_num, 0.0, 0.0, self.today(), "")
    }

    /// The charge window's Save (FormPayPlanChargeEdit, not dynamic): the change log, and the charge updated in
    /// place (`index` None adds it). Total Amount follows a changed adjustment.
    pub fn pay_plan_charge_save(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, index: Option<usize>, mut c: PayPlanCharge, date: &str, principal: &str, interest: &str, note: &str) -> Result<()> {
        let bad = |t: &str| t.trim().replace(',', "").parse::<f64>().is_err();
        let Some(d) = parse_date(date) else { return fail("Please fix data entry errors first.") };
        if bad(principal) || (c.principal >= 0.0 && bad(interest)) {
            return fail("Please fix data entry errors first.");
        }
        let p = pin(principal);
        if c.principal < 0.0 && p > 0.0 {
            return fail("Please fix data entry errors first.");
        }
        if note.contains("Down Payment") {
            return fail("The phrase 'Down Payment' cannot be used in the notes.");
        }
        let i = pin(interest);
        let mut log = vec![];
        if c.charge_date != d {
            log.push("Charge Date");
        }
        if c.principal != p {
            log.push("Principal");
        }
        if c.interest != i {
            log.push("Interest");
        }
        if c.note != note {
            log.push("Note");
        }
        let old_p = c.principal;
        c.charge_date = d;
        c.principal = p;
        c.interest = i;
        c.note = note.into();
        match index {
            None => {
                v.charges.push(c);
                v.logs.push("Added.".into());
            }
            Some(k) => {
                if c.principal < 0.0 {
                    let changed = if c.principal > old_p { (old_p - c.principal) * -1.0 } else { c.principal - old_p };
                    f.amount = f2(pin(&f.amount) + changed);
                }
                v.charges[k] = c;
                if !log.is_empty() {
                    // PayPlans.GetChangeLog.
                    let mut text = String::new();
                    for (k, x) in log.iter().enumerate() {
                        if k > 0 {
                            text += ", ";
                        }
                        if k == log.len() - 1 && log.len() != 1 {
                            text += "and ";
                        }
                        text += x;
                    }
                    v.logs.push(text + " changed.");
                }
            }
        }
        Ok(())
    }

    /// Delete in the charge window: down payments and charges with payments attached can't go
    /// (PayPlanCharges.DeleteDebitsWithoutPayments).
    pub fn pay_plan_charge_delete(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, index: usize) -> Result<()> {
        let c = v.charges[index].clone();
        if c.note.to_lowercase().contains("down payment") {
            return fail("Cannot delete down payment charges, or charges with payments attached.");
        }
        if c.pay_plan_charge_num != 0 && !self.db.select::<PaySplit>("WHERE PayPlanChargeNum = ?", (c.pay_plan_charge_num,))?.is_empty() {
            return fail("Cannot delete charges with payments attached.");
        }
        v.charges.remove(index);
        v.logs.push("Deleted.".into());
        if c.principal < 0.0 {
            f.amount = f2(pin(&f.amount) - c.principal);
        }
        Ok(())
    }

    /// Clear (butClear_Click) after its Yes/No question: the debits go; credits stay.
    pub fn pay_plan_clear(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields) {
        let princ: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal >= 0.0).map(|c| c.principal).sum();
        f.amount = f2(princ);
        v.charges.retain(|c| c.charge_type != PayPlanChargeType::Debit);
    }
}
