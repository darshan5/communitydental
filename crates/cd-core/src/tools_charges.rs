//! Tools > Billing/Finance Charges (FormFinanceCharges) and Tools > Late Charges (FormLateCharges): the aging run
//! each window starts with, adding the charges as adjustments, and undoing a day's charges.
use crate::format::{currency, name_fl, name_lf, parse_short_date, short_date};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Duration, NaiveDate, NaiveDateTime};
use rust_decimal::prelude::*;
use std::collections::HashMap;

const EPS: f64 = 0.0000001;

fn valid_double(s: &str, min: f64, max: f64) -> bool {
    let t = s.trim();
    if t.is_empty() {
        // ValidDouble: blank is zero, allowed when zero is in range (or the minimum is 0.01).
        return min == 0.01 || (0.0 >= min && 0.0 <= max);
    }
    t.parse::<f64>().is_ok_and(|v| v >= min && v <= max)
}

/// ValidNum: blank is allowed only without ShowZero.
fn valid_num(s: &str, min: i64, max: i64, show_zero: bool) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return !show_zero;
    }
    t.parse::<i64>().is_ok_and(|v| v >= min && v <= max)
}

fn valid_date(s: &str) -> bool {
    s.trim().is_empty() || parse_short_date(s).is_some()
}

fn pin_double(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(0.0)
}

fn pin_date(s: &str) -> NaiveDate {
    parse_short_date(s).unwrap_or(table::MIN_DATE)
}

/// PrefC.GetDate on a preference: a database date, else none.
fn pref_date(v: &str) -> NaiveDate {
    crate::format::parse_db_date(v).unwrap_or(table::MIN_DATE)
}

/// .NET's Math.Round(decimal, 2): halves to even.
fn dec_round2(x: Decimal) -> Decimal {
    x.round_dp_with_strategy(2, RoundingStrategy::MidpointNearestEven)
}

/// A double amount as .NET converts it to decimal (15 significant digits).
fn dec(x: f64) -> Decimal {
    Decimal::from_str(&format!("{:.10}", cd_db::dotnet_round(x, 10))).unwrap_or_default()
}

/// Which window runs the aging (for its messages and audit entries).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChargeWindow {
    Finance,
    Late,
}

impl ChargeWindow {
    fn name(self) -> &'static str {
        match self {
            ChargeWindow::Finance => "Finance Charges window",
            ChargeWindow::Late => "Late Charges window",
        }
    }
    fn what(self) -> &'static str {
        match self {
            ChargeWindow::Finance => "finance",
            ChargeWindow::Late => "late",
        }
    }
}

/// The Billing/Finance Charges window.
#[derive(Clone, Debug)]
pub struct FinanceForm {
    pub bill_types: Vec<Def>,
    pub provs: Vec<Provider>,
    pub date: String,
    pub apr: String,
    pub billing_charge: String,
    pub at_least: String,
    pub over: String,
    /// The Finance Charge radio button (else Billing Charge).
    pub finance: bool,
    /// 30, 60 or 90.
    pub age: i32,
    pub compound: bool,
    pub bill_types_sel: Vec<bool>,
    pub bad_address: bool,
    pub exclude_ins_pending: bool,
    pub days_ins_pending: String,
    pub exclude_less_than: String,
    pub exclude_not_billed_since: String,
    pub exclude_inactive: bool,
    pub ignore_in_person: bool,
    pub exclude_no_til: bool,
    /// The Specific Provider radio button and its choice (index into provs).
    pub specific_prov: bool,
    pub prov_sel: usize,
    pub date_last_run: String,
    pub date_undo: String,
}

/// A question a run or undo asks first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChargeAsk {
    OnceAMonth,
    LowApr,
    Undo,
    RunLate,
}

/// What a run or undo did: ask a question, or the message boxes to show and whether the window closes.
#[derive(Clone, Debug, PartialEq)]
pub enum ChargeOutcome {
    Ask(ChargeAsk, String),
    Done { messages: Vec<String>, skipped: Option<String>, close: bool },
}

/// One guarantor (or patient) the aging list found (PatAging, the parts the charges use).
#[derive(Clone, Debug, Default)]
struct AgingRow {
    pat_num: i64,
    pri_prov: i64,
    bal_31_60: f64,
    bal_61_90: f64,
    bal_over90: f64,
}

/// The Late Charges window.
#[derive(Clone, Debug)]
pub struct LateForm {
    pub bill_types: Vec<Def>,
    pub provs: Vec<Provider>,
    pub bill_types_sel: Vec<bool>,
    pub date_new: String,
    pub exclude_no_til: bool,
    pub exclude_existing: bool,
    pub exclude_less_than: String,
    pub percent: String,
    pub min_charge: String,
    pub max_charge: String,
    pub range_end: String,
    pub range_start: String,
    pub date_last_run: String,
    pub date_undo: String,
    pub specific_prov: bool,
    pub prov_sel: usize,
}

impl Session {
    fn tc_pref(&mut self, name: &str) -> Result<String> {
        Ok(self.db.pref(name)?.unwrap_or_default())
    }

    /// Prefs.UpdateString: true when the value changed.
    fn tc_set(&mut self, name: &str, value: &str) -> Result<bool> {
        if self.tc_pref(name)? == value {
            return Ok(false);
        }
        self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value.to_string(), name.to_string()))?;
        Ok(true)
    }

    fn tc_signal(&mut self, t: InvalidType) -> Result<()> {
        let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// The charge windows' RunAgingEnterprise: every family's aging (skipped as the window opens when it already ran
    /// today). Err: the lock message (only as the window opens). Ok(false): aging failed or was locked.
    pub fn charges_run_aging(&mut self, w: ChargeWindow, on_load: bool) -> Result<bool> {
        let now = self.db.now()?;
        let today = now.date();
        if on_load && pref_date(&self.tc_pref("DateLastAging")?) == today {
            return Ok(true);
        }
        if !self.aging_allowed_to_start()? {
            if on_load {
                let v = self.tc_pref("AgingBeginDateTime")?;
                let began = NaiveDateTime::parse_from_str(v.trim(), "%Y-%m-%d %H:%M:%S").map(crate::format::date_time).unwrap_or(v);
                return fail(format!(
                    "In order to add {} charges, aging must be calculated, but you cannot run aging until it has finished the current calculations which began on {began}.\r\nIf you believe the current aging process has finished, a user with SecurityAdmin permission can manually clear the date and time by going to Setup | Preferences | Account - General and pressing the 'Clear' button.",
                    w.what()
                ));
            }
            return Ok(false);
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::AgingRan, 0, &format!("Starting Aging - {}", w.name()), 0)?;
        self.tc_set("AgingBeginDateTime", &now.format("%Y-%m-%d %H:%M:%S").to_string())?;
        self.tc_signal(InvalidType::Prefs)?;
        let r = self.compute_aging_all(today).and_then(|_| self.tc_set("DateLastAging", &today.format("%Y-%m-%d").to_string()).map(|_| ()));
        self.tc_set("AgingBeginDateTime", "")?;
        self.tc_signal(InvalidType::Prefs)?;
        if r.is_err() {
            return Ok(false);
        }
        security_log::write(&mut self.db, &user, EnumPermType::AgingRan, 0, &format!("Aging complete - {}", w.name()), 0)?;
        Ok(true)
    }

    /// Transworld collections (out of scope) would log its adjustments: refused while it is turned on.
    fn tc_refuse_transworld(&mut self) -> Result<()> {
        if !self.db.select::<Program>("WHERE ProgName = 'Transworld' AND Enabled = 1", ())?.is_empty() {
            return fail("Adding charges with Transworld collections turned on is not built yet in this program.");
        }
        Ok(())
    }

    fn tc_bill_types(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?)
    }

    fn tc_provs(&mut self) -> Result<Vec<Provider>> {
        let on = crate::clinics::enabled(&mut self.db)?;
        self.providers_for_clinic(crate::clinics::current(), on)
    }

    /// Opening Billing/Finance Charges: the load checks, the aging run, then the boxes.
    pub fn finance_open(&mut self) -> Result<FinanceForm> {
        self.finance_open_with(true)
    }

    /// The window's boxes without the aging run (for comparing the charges with 24.3's).
    pub fn finance_open_no_aging(&mut self) -> Result<FinanceForm> {
        self.finance_open_with(false)
    }

    fn finance_open_with(&mut self, aging: bool) -> Result<FinanceForm> {
        if self.tc_pref("FinanceChargeAdjustmentType")?.trim().parse::<i64>().unwrap_or(0) == 0 {
            return fail("No finance charge adjustment type has been set.  Please go to Setup | Account to fix this.");
        }
        if self.tc_pref("BillingChargeAdjustmentType")?.trim().parse::<i64>().unwrap_or(0) == 0 {
            return fail("No billing charge adjustment type has been set.  Please go to Setup | Account to fix this.");
        }
        let bill_types = self.tc_bill_types()?;
        if bill_types.is_empty() {
            return fail("No billing types have been set up or are visible.");
        }
        if aging && !self.charges_run_aging(ChargeWindow::Finance, true)? {
            return fail("");
        }
        let finance = self.tc_pref("BillingChargeOrFinanceIsDefault")? != "Billing";
        let exclude_ins_pending = self.tc_pref("BillingExcludeInsPending")? == "1";
        let days = if exclude_ins_pending { self.tc_pref("BillingDaysExcludeInsPending")?.trim().parse::<i64>().unwrap_or(0) } else { 0 };
        let mut f = FinanceForm {
            provs: self.tc_provs()?,
            bill_types_sel: vec![true; bill_types.len()],
            bill_types,
            date: short_date(self.today()),
            apr: self.tc_pref("FinanceChargeAPR")?,
            billing_charge: self.tc_pref("BillingChargeAmount")?,
            at_least: self.tc_pref("FinanceChargeAtLeast")?,
            over: self.tc_pref("FinanceChargeOnlyIfOver")?,
            finance,
            age: 90,
            compound: true,
            bad_address: false,
            exclude_ins_pending,
            days_ins_pending: if days == 0 { String::new() } else { days.to_string() },
            exclude_less_than: String::new(),
            exclude_not_billed_since: String::new(),
            exclude_inactive: false,
            ignore_in_person: false,
            exclude_no_til: false,
            specific_prov: false,
            prov_sel: 0,
            date_last_run: String::new(),
            date_undo: String::new(),
        };
        // Neither radio button checked (an unknown default) shows no last-run date, as 24.3.
        let default = self.tc_pref("BillingChargeOrFinanceIsDefault")?;
        if default == "Finance" || default == "Billing" {
            self.finance_radio(&mut f, default == "Finance")?;
        }
        f.exclude_not_billed_since = short_date(self.finance_last_run()?);
        Ok(f)
    }

    /// GetFinanceBillingLastRun.
    fn finance_last_run(&mut self) -> Result<NaiveDate> {
        let name = if self.tc_pref("BillingChargeOrFinanceIsDefault")? == "Finance" { "FinanceChargeLastRun" } else { "BillingChargeLastRun" };
        Ok(pref_date(&self.tc_pref(name)?))
    }

    /// The Finance Charge / Billing Charge radio buttons: the last-run and undo dates follow.
    pub fn finance_radio(&mut self, f: &mut FinanceForm, finance: bool) -> Result<()> {
        f.finance = finance;
        let d = pref_date(&self.tc_pref(if finance { "FinanceChargeLastRun" } else { "BillingChargeLastRun" })?);
        f.date_last_run = short_date(d);
        f.date_undo = short_date(d);
        Ok(())
    }

    /// Patients.GetAgingList for Finance/Billing Charges (isFinanceBilling, credits included).
    fn finance_aging_list(&mut self, f: &FinanceForm) -> Result<Vec<AgingRow>> {
        let types: Vec<i64> = f.bill_types.iter().zip(&f.bill_types_sel).filter(|(_, s)| **s).map(|(d, _)| d.def_num).collect();
        let days = f.days_ins_pending.trim().parse::<i64>().unwrap_or(0);
        let mut pending: Vec<i64> = vec![];
        if f.exclude_ins_pending {
            let sent = if days > 0 { format!("AND claim.DateSent>CURDATE() - INTERVAL {days} DAY") } else { String::new() };
            pending = self
                .db
                .rows(
                    &format!(
                        "SELECT guar.PatNum,guar.ClinicNum FROM claim INNER JOIN patient ON patient.PatNum=claim.PatNum INNER JOIN patient guar ON guar.PatNum=patient.Guarantor \
                         WHERE claim.ClaimStatus IN ('U','H','W','S','I') AND claim.ClaimType IN ('P','S','Other') {sent} GROUP BY guar.PatNum"
                    ),
                    (),
                )?
                .iter()
                .map(|r| r[0].as_i64())
                .collect();
        }
        let (last_statement, filter_since) = if f.exclude_not_billed_since.trim().is_empty() { (self.finance_last_run()?, false) } else { (pin_date(&f.exclude_not_billed_since), true) };
        let minus = if self.tc_pref("BalancesDontSubtractIns")? == "1" { "" } else { "-guar.InsEst" };
        let less = pin_double(&f.exclude_less_than);
        let mut wh: Vec<String> = vec![format!(
            "(ROUND(guar.BalTotal{minus},3) >= ROUND({less:.2},3) OR (guar.PayPlanDue > 0 AND guar.PayPlanDue >= ROUND({less:.2},3)) OR ROUND(guar.BalTotal{minus},3) < 0)"
        )];
        wh.push("(guar.Bal_0_30 + guar.Bal_31_60 + guar.Bal_61_90 + guar.BalOver90 - guar.InsEst > '0.005')".into());
        if !types.is_empty() {
            wh.push(format!("guar.BillingType IN ({})", types.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")));
        }
        if f.bad_address {
            wh.push("guar.Zip!=''".into());
        }
        if f.exclude_no_til {
            wh.push("guar.HasSignedTil".into());
        }
        wh.push(format!("(guar.PatStatus!={} OR ROUND(guar.BalTotal,3) != 0)", PatientStatus::Archived.0));
        let mut excl = vec![PatientStatus::Deleted.0];
        if f.exclude_inactive {
            excl.push(PatientStatus::Inactive.0);
        }
        let in_person = if f.ignore_in_person { format!("AND statement.Mode_!={} ", StatementMode::InPerson.0) } else { String::new() };
        let sql = format!(
            "SELECT guar.PatNum,guar.FName,guar.MiddleI,guar.Preferred,guar.LName,guar.ClinicNum,guar.SuperFamily,guar.HasSuperBilling,guar.BillingType,\
             guar.Bal_0_30,guar.Bal_31_60,guar.Bal_61_90,guar.BalOver90,guar.BalTotal,guar.InsEst,guar.PayPlanDue,COALESCE(MAX(statement.DateSent),'0001-01-01') AS lastStatement,guar.PriProv,guar.Zip,guar.PatStatus,guar.HasSignedTil \
             FROM patient guar INNER JOIN patient pat ON guar.PatNum=pat.Guarantor AND pat.PatStatus NOT IN ({}) LEFT JOIN statement ON guar.PatNum=statement.PatNum {in_person}\
             WHERE {} GROUP BY guar.PatNum ORDER BY guar.LName,guar.FName ",
            excl.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","),
            wh.join(" AND ")
        );
        let rows = self.db.rows(&sql, ())?;
        // The super family heads' last super statements.
        let supers: Vec<i64> = rows.iter().map(|r| r[6].as_i64()).filter(|x| *x != 0).collect();
        let mut super_last: HashMap<i64, NaiveDate> = HashMap::new();
        if !supers.is_empty() {
            let q = format!(
                "SELECT supe.PatNum,COALESCE(MAX(statement.DateSent),'0001-01-01') lastSuperStatement FROM patient supe LEFT JOIN statement ON supe.PatNum=statement.SuperFamily {in_person}\
                 WHERE supe.PatNum=supe.SuperFamily AND supe.HasSuperBilling=1 GROUP BY supe.PatNum ORDER BY NULL"
            );
            for r in self.db.rows(&q, ())? {
                if supers.contains(&r[0].as_i64()) {
                    super_last.insert(r[0].as_i64(), r[1].as_date());
                }
            }
        }
        let mut out = vec![];
        for r in rows {
            let pat_num = r[0].as_i64();
            let mut last = table::MIN_DATE;
            if r[7].as_bool() {
                if let Some(d) = super_last.get(&r[6].as_i64()) {
                    last = *d;
                }
            }
            last = last.max(r[16].as_date());
            if pending.contains(&pat_num) || (last < last_statement && filter_since) {
                continue;
            }
            out.push(AgingRow { pat_num, pri_prov: r[17].as_i64(), bal_31_60: r[10].as_f64(), bal_61_90: r[11].as_f64(), bal_over90: r[12].as_f64() });
        }
        Ok(out)
    }

    /// Run. `answered`: the questions already answered OK.
    pub fn finance_run(&mut self, f: &mut FinanceForm, answered: &[ChargeAsk]) -> Result<ChargeOutcome> {
        let days_ok = valid_num(&f.days_ins_pending, 0, 50000, false);
        if !valid_date(&f.date)
            || !valid_double(&f.apr, 0.0, 100.0)
            || !valid_double(&f.at_least, -100000000.0, 100000000.0)
            || !valid_double(&f.over, -100000000.0, 100000000.0)
            || !valid_double(&f.exclude_less_than, -100000000.0, 100000000.0)
            || !valid_date(&f.exclude_not_billed_since)
        {
            return fail("Please fix data entry errors first.");
        }
        let _ = days_ok;
        let date = pin_date(&f.date);
        if date > self.today() && self.tc_pref("FutureTransDatesAllowed")? != "1" {
            return fail("Adjustments cannot be made for future dates");
        }
        let fin_last = pref_date(&self.tc_pref("FinanceChargeLastRun")?);
        let bill_last = pref_date(&self.tc_pref("BillingChargeLastRun")?);
        if fin_last + Duration::days(25) > date && f.finance {
            if !answered.contains(&ChargeAsk::OnceAMonth) {
                return Ok(ChargeOutcome::Ask(ChargeAsk::OnceAMonth, "Warning.  Finance charges should not be run more than once per month.  Continue?".into()));
            }
        } else if bill_last + Duration::days(25) > date && !f.finance && !answered.contains(&ChargeAsk::OnceAMonth) {
            return Ok(ChargeOutcome::Ask(ChargeAsk::OnceAMonth, "Warning.  Billing charges should not be run more than once per month.  Continue?".into()));
        }
        if !f.bill_types_sel.iter().any(|x| *x) {
            return fail("Please select at least one billing type first.");
        }
        if pin_double(&f.apr) < 2.0 && !answered.contains(&ChargeAsk::LowApr) {
            return Ok(ChargeOutcome::Ask(ChargeAsk::LowApr, "The APR is much lower than normal. Do you wish to proceed?".into()));
        }
        self.tc_refuse_transworld()?;
        let charge_type = if f.finance { "Finance" } else { "Billing" };
        let (_, added) = self.finance_add(f)?;
        let mut changed = false;
        if f.finance {
            changed |= self.tc_set("FinanceChargeAPR", &f.apr)?;
            changed |= self.tc_set("FinanceChargeLastRun", &date.format("%Y-%m-%d").to_string())?;
            changed |= self.tc_set("FinanceChargeAtLeast", &f.at_least)?;
            changed |= self.tc_set("FinanceChargeOnlyIfOver", &f.over)?;
            changed |= self.tc_set("BillingChargeOrFinanceIsDefault", "Finance")?;
        } else {
            changed |= self.tc_set("BillingChargeAmount", &f.billing_charge)?;
            changed |= self.tc_set("BillingChargeLastRun", &date.format("%Y-%m-%d").to_string())?;
            changed |= self.tc_set("BillingChargeOrFinanceIsDefault", "Billing")?;
            changed |= self.tc_set("BillingExcludeInsPending", if f.exclude_ins_pending { "1" } else { "0" })?;
            changed |= self.tc_set("BillingDaysExcludeInsPending", &f.days_ins_pending.trim().parse::<i64>().unwrap_or(0).to_string())?;
        }
        if changed {
            self.tc_signal(InvalidType::Prefs)?;
        }
        let mut messages = vec![format!("{charge_type} charges added: {added}")];
        if !self.charges_run_aging(ChargeWindow::Finance, false)? {
            messages.push(format!("There was an error calculating aging after the {} charge adjustments were added.\r\nYou should run aging later to update affected accounts.", charge_type.to_lowercase()));
        }
        Ok(ChargeOutcome::Done { messages, skipped: None, close: true })
    }

    /// The aging list and the charges added for it (the run without its checks, preferences and aging): the
    /// guarantors listed and how many charges were added.
    pub fn finance_add(&mut self, f: &FinanceForm) -> Result<(Vec<i64>, usize)> {
        let date = pin_date(&f.date);
        let list = self.finance_aging_list(f)?;
        let adj_type: i64 = self.tc_pref("FinanceChargeAdjustmentType")?.trim().parse().unwrap_or(0);
        let pat_nums: Vec<String> = list.iter().map(|x| x.pat_num.to_string()).collect();
        let mut prev_adjs: Vec<Adjustment> = vec![];
        if !f.compound && !pat_nums.is_empty() {
            let max = self.db.now()?.date() - Duration::days(f.age as i64);
            prev_adjs = self.db.select::<Adjustment>(&format!("WHERE PatNum IN ({}) AND AdjType={adj_type} AND AdjDate < '{} 00:00:00'", pat_nums.join(","), max.format("%Y-%m-%d")), ())?;
        }
        let mut installments: Vec<InstallmentPlan> = vec![];
        if f.finance && !pat_nums.is_empty() {
            installments = self.db.select::<InstallmentPlan>(&format!("WHERE PatNum IN({}) ", pat_nums.join(",")), ())?;
        }
        let billing_type: i64 = self.tc_pref("BillingChargeAdjustmentType")?.trim().parse().unwrap_or(0);
        let today = self.db.now()?.date();
        let prov_pick = if f.specific_prov { f.provs.get(f.prov_sel).map_or(0, |p| p.prov_num) } else { -1 };
        let mut added = 0;
        for a in &list {
            let mut bal = a.bal_over90;
            if f.age == 60 {
                bal += a.bal_61_90;
            } else if f.age == 30 {
                bal += a.bal_31_60 + a.bal_61_90;
            }
            if bal <= 0.01 {
                continue;
            }
            let prov = if prov_pick >= 0 { prov_pick } else { a.pri_prov };
            let mut adj = Adjustment { pat_num: a.pat_num, adj_date: date, proc_date: date, prov_num: prov, date_entry: today, sec_user_num_entry: self.user.user_num, ..Default::default() };
            if !f.finance {
                adj.adj_type = billing_type;
                adj.adj_amt = pin_double(&f.billing_charge);
            } else {
                if prev_adjs.iter().any(|x| x.pat_num == a.pat_num) {
                    bal -= prev_adjs.iter().filter(|x| x.pat_num == a.pat_num).map(|x| x.adj_amt).sum::<f64>();
                }
                let apr = match installments.iter().find(|x| x.pat_num == a.pat_num) {
                    Some(i) => i.apr.to_string().parse::<f64>().unwrap_or(0.0),
                    None => pin_double(&f.apr),
                };
                adj.adj_type = adj_type;
                adj.adj_amt = crate::dyn_plans::math_round2((apr * 0.01 / 12.0) * bal);
                if adj.adj_amt.abs() <= EPS || adj.adj_amt < pin_double(&f.over) {
                    continue;
                }
                adj.adj_amt = adj.adj_amt.max(pin_double(&f.at_least));
            }
            self.db.insert(&mut adj)?;
            self.tc_signal(InvalidType::BillingList)?;
            added += 1;
        }
        Ok((list.iter().map(|x| x.pat_num).collect(), added))
    }

    /// Undo: the day's finance (or billing) charge adjustments without pay splits or payment plans.
    pub fn finance_undo(&mut self, f: &FinanceForm, answered: &[ChargeAsk]) -> Result<ChargeOutcome> {
        let undo = pin_date(&f.date_undo);
        if chrono::Datelike::year(&undo) < 1880 {
            return fail("There are no previous billing/finance charges to undo.");
        }
        let charge_type = if f.finance { "Finance" } else { "Billing" };
        if !answered.contains(&ChargeAsk::Undo) {
            return Ok(ChargeOutcome::Ask(ChargeAsk::Undo, format!("Undo all {} charges for {}?", charge_type.to_lowercase(), f.date_undo)));
        }
        let (nums, skipped) = self.finance_undo_rows(undo, f.finance)?;
        let user = self.user.clone();
        let mut messages = vec![format!("{charge_type} charge adjustments deleted: {}", nums.len())];
        let skipped_text = self.tc_skipped_text(&skipped)?;
        if nums.is_empty() {
            return Ok(ChargeOutcome::Done { messages, skipped: skipped_text, close: true });
        }
        if !self.charges_run_aging(ChargeWindow::Finance, false)? {
            messages.push(format!("There was an error calculating aging after the {} charge adjustments were deleted.\r\nYou should run aging later to update affected accounts.", charge_type.to_lowercase()));
        }
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, &format!("{charge_type} Charges undo. Date {}", f.date_undo), 0)?;
        Ok(ChargeOutcome::Done { messages, skipped: skipped_text, close: true })
    }

    /// Adjustments.UndoFinanceOrBillingCharges: the adjustments deleted (with their entries) and the patients skipped.
    pub fn finance_undo_rows(&mut self, undo: NaiveDate, finance: bool) -> Result<(Vec<i64>, Vec<i64>)> {
        let charge_type = if finance { "Finance" } else { "Billing" };
        let adj_type: i64 = self.tc_pref(if finance { "FinanceChargeAdjustmentType" } else { "BillingChargeAdjustmentType" })?.trim().parse().unwrap_or(0);
        let rows = self.db.rows(
            &format!(
                "SELECT adjustment.AdjNum,adjustment.AdjAmt,patient.PatNum,patient.LName,patient.FName,patient.Preferred,patient.MiddleI,adjustment.SecDateTEdit,\
                 (CASE WHEN paysplit.SplitNum IS NULL THEN 0 ELSE 1 END) AS 'HasPaySplits' ,(CASE WHEN payplanlink.PayPlanLinkNum IS NULL THEN 0 ELSE 1 END) AS 'HasPayPlan' \
                 FROM adjustment INNER JOIN patient ON patient.PatNum=adjustment.PatNum LEFT JOIN paysplit ON adjustment.AdjNum=paysplit.AdjNum \
                 LEFT JOIN payplanlink ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType={} WHERE AdjDate='{}' AND AdjType={adj_type} GROUP BY adjustment.AdjNum",
                PayPlanLinkType::Adjustment.0,
                undo.format("%Y-%m-%d")
            ),
            (),
        )?;
        let mut skipped: Vec<i64> = vec![];
        let mut keep = vec![];
        for r in rows.iter().rev() {
            if r[8].as_i64() != 0 || r[9].as_i64() != 0 {
                skipped.push(r[2].as_i64());
            } else {
                keep.push(r.clone());
            }
        }
        keep.reverse();
        let user = self.user.clone();
        let mut nums = vec![];
        for r in &keep {
            nums.push(r[0].as_i64());
            let text = format!(
                "Delete adjustment for patient, undo {} charges: {}, {}",
                charge_type.to_lowercase(),
                name_lf(&r[3].as_str(), &r[4].as_str(), &r[5].as_str(), &r[6].as_str()),
                currency(r[1].as_f64())
            );
            security_log::write_full(&mut self.db, &user, EnumPermType::AdjustmentEdit, r[2].as_i64(), &text, 0, r[7].as_date_time())?;
        }
        if !nums.is_empty() {
            let list = nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM adjustment WHERE AdjNum IN ({list})"), ())?;
            self.db.execute(&format!("UPDATE statementprod SET statementprod.LateChargeAdjNum=0 WHERE statementprod.LateChargeAdjNum IN ({list})"), ())?;
        }
        Ok((nums, skipped))
    }

    /// The list of patients whose charges could not be deleted (MsgBoxCopyPaste), or None.
    fn tc_skipped_text(&mut self, pats: &[i64]) -> Result<Option<String>> {
        if pats.is_empty() {
            return Ok(None);
        }
        let list = pats.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut s = String::new();
        for p in self.db.select::<Patient>(&format!("WHERE PatNum IN ({list})"), ())? {
            s += &format!("PatNum: {}, {}\r\n", p.pat_num, name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i));
        }
        Ok(Some(s))
    }

    // ------------------------------------------------------------------ Late Charges

    /// Opening Late Charges: the load checks, the aging run, then the boxes.
    pub fn late_open(&mut self) -> Result<LateForm> {
        self.late_open_with(true)
    }

    /// The window's boxes without the aging run (for comparing the charges with 24.3's).
    pub fn late_open_no_aging(&mut self) -> Result<LateForm> {
        self.late_open_with(false)
    }

    fn late_open_with(&mut self, aging: bool) -> Result<LateForm> {
        if self.tc_pref("LateChargeAdjustmentType")?.trim().parse::<i64>().unwrap_or(0) == 0 {
            return fail("Late charge adjustment type has not been set. Please go to Setup | Account to fix this.");
        }
        let bill_types = self.tc_bill_types()?;
        if bill_types.is_empty() {
            return fail("No billing types have been set up or are visible.");
        }
        match if aging { self.charges_run_aging(ChargeWindow::Late, true) } else { Ok(true) } {
            Ok(true) => {}
            Ok(false) => return fail("There was a problem calculating aging."),
            Err(e) => return fail(format!("{}\r\n\r\nThere was a problem calculating aging.", e.0)),
        }
        let defaults: Vec<i64> = self.tc_pref("LateChargeDefaultBillingTypes")?.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().parse::<i64>().unwrap_or(0)).collect();
        let last = pref_date(&self.tc_pref("LateChargeLastRunDate")?);
        Ok(LateForm {
            provs: self.tc_provs()?,
            bill_types_sel: bill_types.iter().map(|d| defaults.contains(&d.def_num)).collect(),
            bill_types,
            date_new: short_date(self.today()),
            exclude_no_til: self.tc_pref("LateChargeExcludeAccountNoTil")? == "1",
            exclude_existing: self.tc_pref("LateChargeExcludeExistingLateCharges")? == "1",
            exclude_less_than: self.tc_pref("LateChargeExcludeBalancesLessThan")?,
            percent: self.tc_pref("LateChargePercent")?,
            min_charge: self.tc_pref("LateChargeMin")?,
            max_charge: self.tc_pref("LateChargeMax")?,
            range_end: self.tc_pref("LateChargeDateRangeEnd")?,
            range_start: self.tc_pref("LateChargeDateRangeStart")?,
            date_last_run: short_date(last),
            date_undo: short_date(last),
            specific_prov: false,
            prov_sel: 0,
        })
    }

    fn late_settings_valid(f: &LateForm) -> bool {
        valid_double(&f.exclude_less_than, 0.01, 100000000.0)
            && valid_num(&f.percent, 0, 100000000, false)
            && valid_double(&f.min_charge, 0.0, 100000000.0)
            && valid_double(&f.max_charge, 0.0, 100000000.0)
            && valid_num(&f.range_end, 0, 100000000, true)
            && valid_num(&f.range_start, 0, 100000000, true)
    }

    fn late_round_fields(f: &mut LateForm) {
        f.exclude_less_than = format!("{:.2}", pin_double(&f.exclude_less_than));
        f.min_charge = format!("{:.2}", pin_double(&f.min_charge));
        f.max_charge = format!("{:.2}", pin_double(&f.max_charge));
    }

    /// Save As Default.
    pub fn late_save_defaults(&mut self, f: &mut LateForm) -> Result<()> {
        if !Self::late_settings_valid(f) {
            return fail("Please fix data entry errors first.");
        }
        Self::late_round_fields(f);
        if !Self::late_settings_valid(f) {
            return fail("Please fix data entry errors first.");
        }
        let types = f.bill_types.iter().zip(&f.bill_types_sel).filter(|(_, s)| **s).map(|(d, _)| d.def_num.to_string()).collect::<Vec<_>>().join(",");
        let mut c = false;
        c |= self.tc_set("LateChargeDefaultBillingTypes", &types)?;
        c |= self.tc_set("LateChargeExcludeAccountNoTil", if f.exclude_no_til { "1" } else { "0" })?;
        c |= self.tc_set("LateChargeExcludeExistingLateCharges", if f.exclude_existing { "1" } else { "0" })?;
        c |= self.tc_set("LateChargeExcludeBalancesLessThan", &f.exclude_less_than)?;
        c |= self.tc_set("LateChargePercent", &f.percent)?;
        c |= self.tc_set("LateChargeMin", &f.min_charge)?;
        c |= self.tc_set("LateChargeMax", &f.max_charge)?;
        c |= self.tc_set("LateChargeDateRangeEnd", &f.range_end)?;
        c |= self.tc_set("LateChargeDateRangeStart", &f.range_start)?;
        if c {
            self.tc_signal(InvalidType::Prefs)?;
        }
        Ok(())
    }

    /// HasErrors: the checks before the question (the boxes rounded as 24.3 does).
    pub fn late_check(&mut self, f: &mut LateForm) -> Result<()> {
        match self.late_run(f, &[])? {
            ChargeOutcome::Ask(..) => Ok(()),
            _ => Ok(()),
        }
    }

    /// Run: the statements sent in the date range, a late charge for each with production still owed.
    pub fn late_run(&mut self, f: &mut LateForm, answered: &[ChargeAsk]) -> Result<ChargeOutcome> {
        if !valid_date(&f.date_new) || !Self::late_settings_valid(f) {
            return fail("Please fix data entry errors first.");
        }
        Self::late_round_fields(f);
        let blank = f.exclude_less_than.is_empty() || f.min_charge.is_empty() || f.max_charge.is_empty() || f.range_end.is_empty() || f.range_start.is_empty() || f.date_new.is_empty() || !f.bill_types_sel.iter().any(|x| *x);
        if blank {
            return fail("All fields other than the percentage must be filled out and at least one Billing Type must be selected.");
        }
        let date_new = pin_date(&f.date_new);
        if date_new > self.today() && self.tc_pref("FutureTransDatesAllowed")? != "1" {
            return fail("Adjustments cannot be made for future dates. Late charges were not made.");
        }
        let (min, max) = (pin_double(&f.min_charge), pin_double(&f.max_charge));
        if max <= EPS {
            return fail("The maximum charge is less than or equal to zero. Late Charges were not made.");
        }
        if min - max > EPS {
            return fail("The maximum charge must be greater than or equal to the minimum charge.");
        }
        if !answered.contains(&ChargeAsk::RunLate) {
            return Ok(ChargeOutcome::Ask(ChargeAsk::RunLate, "Run Late Charges?".into()));
        }
        self.tc_refuse_transworld()?;
        let (_, adj_nums) = self.late_add(f)?;
        let mut messages = vec![format!("Late Charges ran successfully. Adjustments created: {}", adj_nums.len())];
        if self.tc_set("LateChargeLastRunDate", &date_new.and_hms_opt(0, 0, 0).unwrap().format("%Y-%m-%d %H:%M:%S").to_string())? {
            self.tc_signal(InvalidType::Prefs)?;
        }
        self.tc_signal(InvalidType::BillingList)?;
        if adj_nums.is_empty() {
            return Ok(ChargeOutcome::Done { messages, skipped: None, close: true });
        }
        if !self.charges_run_aging(ChargeWindow::Late, false)? {
            messages.push("There was an problem calculating aging. You should run aging later to update affected accounts.".into());
        }
        Ok(ChargeOutcome::Done { messages, skipped: None, close: true })
    }

    /// The statements found and the late charges made for them (the run without its checks, preference and aging).
    pub fn late_add(&mut self, f: &LateForm) -> Result<(usize, Vec<i64>)> {
        let date_new = pin_date(&f.date_new);
        let types: Vec<i64> = f.bill_types.iter().zip(&f.bill_types_sel).filter(|(_, s)| **s).map(|(d, _)| d.def_num).collect();
        let today = chrono::Local::now().date_naive();
        let mut end = today - Duration::days(f.range_end.trim().parse::<i64>().unwrap_or(0));
        let mut start = today - Duration::days(f.range_start.trim().parse::<i64>().unwrap_or(0));
        if end < start {
            std::mem::swap(&mut end, &mut start);
        }
        let datas = self.late_statement_datas(f.exclude_no_til, f.exclude_existing, dec(pin_double(&f.exclude_less_than)), start, end, &types)?;
        let made = self.late_create(f, &datas, date_new, end)?;
        Ok((datas.len(), made))
    }

    /// Statements.GetListStatementDataForLateCharges: per statement (by date sent), its guarantor(s) and production.
    fn late_statement_datas(&mut self, no_til: bool, existing: bool, less_than: Decimal, start: NaiveDate, end: NaiveDate, types: &[i64]) -> Result<Vec<LateData>> {
        if types.is_empty() {
            return Ok(vec![]);
        }
        let mut c = format!(
            "SELECT statementprod.*,statement.SuperFamily,statement.DateSent,guar.PatNum,guar.PriProv FROM statementprod INNER JOIN statement ON statement.StatementNum=statementprod.StatementNum \
             AND statement.DocNum=statementprod.DocNum AND statementprod.LateChargeAdjNum=0 AND statement.IsInvoice=0 AND statement.IsReceipt=0 AND statement.IsSent=1 AND statement.Mode_!={} \
             AND statement.DateSent BETWEEN '{}' AND '{}' INNER JOIN patient ON statement.PatNum=patient.PatNum INNER JOIN patient guar ON patient.Guarantor=guar.PatNum AND guar.BillingType IN({}) ",
            StatementMode::InPerson.0,
            start.format("%Y-%m-%d"),
            end.format("%Y-%m-%d"),
            types.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
        );
        if no_til {
            c += "AND guar.HasSignedTil=1 ";
        }
        c += "LEFT JOIN document ON statement.DocNum=document.DocNum LEFT JOIN (SELECT patient.SuperFamily,SUM(CASE WHEN (patient.BalTotal-patient.InsEst)>0 THEN (patient.BalTotal-patient.InsEst) ELSE 0 END) AS 'SuperFamBal' \
              FROM patient WHERE patient.PatNum=patient.Guarantor AND patient.SuperFamily!=0 GROUP BY patient.SuperFamily) AS superfam ON superfam.SuperFamily=patient.PatNum ";
        if existing {
            c += &format!("LEFT JOIN statementprod sp ON statementprod.FKey=sp.LateChargeAdjNum AND statementprod.ProdType={} ", ProductionType::Adjustment.0);
        }
        c += &format!(
            "WHERE (CASE WHEN statementprod.DocNum!=0 AND document.DocNum IS NULL THEN 0 ELSE 1 END) AND (CASE WHEN statement.SuperFamily=0 THEN guar.BalTotal-guar.InsEst ELSE COALESCE(superfam.SuperFamBal,0) END) >={} ",
            less_than
        );
        if existing {
            c += "AND sp.LateChargeAdjNum IS NULL ";
        }
        c += "ORDER BY statement.DateSent,statement.StatementNum";
        let rows = self.db.rows(&c, ())?;
        let mut out: Vec<LateData> = vec![];
        for r in rows {
            // statementprod's columns, then the extra ones.
            let (sp_num, stmt, fkey, kind, late) = (r[0].as_i64(), r[1].as_i64(), r[2].as_i64(), r[3].as_i64(), r[4].as_i64());
            let n = r.len();
            let (sfam, sent, guar, prov) = (r[n - 4].as_i64(), r[n - 3].as_date(), r[n - 2].as_i64(), r[n - 1].as_i64());
            let _ = (sp_num, late);
            let pos = out.iter().position(|d| d.prods.iter().any(|p| p.0 == stmt));
            let i = match pos {
                Some(i) => i,
                None => {
                    let mut guars = vec![guar];
                    if sfam != 0 {
                        guars = self.db.rows(&format!("SELECT DISTINCT PatNum FROM patient WHERE SuperFamily={guar} AND PatStatus!={} AND PatNum=Guarantor", PatientStatus::Deleted.0), ())?.iter().map(|x| x[0].as_i64()).collect();
                    }
                    out.push(LateData { date_sent: sent, guarantor: guar, prov, guars, prods: vec![] });
                    out.len() - 1
                }
            };
            out[i].prods.push((stmt, fkey, kind));
        }
        Ok(out)
    }

    /// CreateLateCharges.
    fn late_create(&mut self, f: &LateForm, datas: &[LateData], date_new: NaiveDate, end: NaiveDate) -> Result<Vec<i64>> {
        // FamilyProdBalances for each guarantor, in order of first appearance.
        let mut guar_order: Vec<i64> = vec![];
        for d in datas {
            for g in &d.guars {
                if !guar_order.contains(g) {
                    guar_order.push(*g);
                }
            }
        }
        let mut balances: Vec<(i64, Vec<crate::payment::PayEntry>)> = vec![];
        for g in guar_order {
            let fam = self.family_of(g)?;
            let entries = self.construct_linked_with(g, &fam, false, false, false)?;
            balances.push((g, entries));
        }
        let adj_type: i64 = self.tc_pref("LateChargeAdjustmentType")?.trim().parse().unwrap_or(0);
        let min = dec(pin_double(&f.min_charge));
        let max = dec(pin_double(&f.max_charge));
        let percent: i64 = f.percent.trim().parse().unwrap_or(0);
        let user = self.user.clone();
        let today = self.db.now()?.date();
        let mut made = vec![];
        for d in datas {
            let mut remaining = Decimal::ZERO;
            let (mut procs, mut adjs, mut ppcs) = (vec![], vec![], vec![]);
            for &(_, fkey, kind) in &d.prods {
                let amt = late_find_and_remove(&mut balances, &d.guars, fkey, kind);
                if amt <= Decimal::from_str("0.0000001").unwrap() {
                    continue;
                }
                remaining += amt;
                match ProductionType(kind) {
                    ProductionType::Procedure => procs.push(fkey),
                    ProductionType::Adjustment => adjs.push(fkey),
                    ProductionType::PayPlanCharge => ppcs.push(fkey),
                    _ => {}
                }
            }
            if remaining <= Decimal::from_str("0.0000001").unwrap() {
                continue;
            }
            // CalculateLateChargeAmount.
            let amount = if percent == 0 {
                min
            } else {
                let c = Decimal::from(percent) / Decimal::from(100) * remaining;
                if c - min <= Decimal::from_str("0.0000001").unwrap() {
                    min
                } else if c - max > Decimal::from_str("0.0000001").unwrap() {
                    max
                } else {
                    dec_round2(c)
                }
            };
            if amount <= Decimal::from_str("0.0000001").unwrap() {
                continue;
            }
            let prov = if f.specific_prov { f.provs.get(f.prov_sel).map_or(0, |p| p.prov_num) } else { d.prov };
            // Adjustments.CreateLateChargeAdjustment: the entry first, then the row, then the production marked.
            let amt = amount.to_f64().unwrap_or(0.0);
            let sent = crate::format::short_date_raw(d.date_sent);
            security_log::write(&mut self.db, &user, EnumPermType::AdjustmentCreate, d.guarantor, &format!("Adjustment for late charge for statement sent on {sent}, Amount: {}", currency(amt)), 0)?;
            let mut adj = Adjustment {
                adj_date: date_new,
                pat_num: d.guarantor,
                adj_amt: amt,
                adj_type,
                prov_num: prov,
                adj_note: format!("Late charge for statement sent on {sent}."),
                date_entry: today,
                sec_user_num_entry: user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut adj)?;
            if !(procs.is_empty() && adjs.is_empty() && ppcs.is_empty()) {
                let mut parts = vec![];
                let join = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
                if !procs.is_empty() {
                    parts.push(format!("(statementprod.ProdType={} AND FKey IN({}))", ProductionType::Procedure.0, join(&procs)));
                }
                if !adjs.is_empty() {
                    parts.push(format!("(statementprod.ProdType={} AND FKey IN({}))", ProductionType::Adjustment.0, join(&adjs)));
                }
                if !ppcs.is_empty() {
                    parts.push(format!("(statementprod.ProdType={} AND FKey IN({}))", ProductionType::PayPlanCharge.0, join(&ppcs)));
                }
                self.db.execute(
                    &format!(
                        "UPDATE statementprod INNER JOIN statement ON statementprod.StatementNum=statement.StatementNum AND statement.DateSent<='{}' SET statementprod.LateChargeAdjNum={} WHERE statementprod.LateChargeAdjNum=0 AND {}",
                        end.format("%Y-%m-%d"),
                        adj.adj_num,
                        parts.join(" OR ")
                    ),
                    (),
                )?;
            }
            made.push(adj.adj_num);
        }
        Ok(made)
    }

    /// Undo: the late charge adjustments of the day without pay splits or payment plans.
    pub fn late_undo(&mut self, f: &LateForm, answered: &[ChargeAsk]) -> Result<ChargeOutcome> {
        if f.date_undo.trim().is_empty() {
            return fail("Late Charges have never been run. There are no late charge adjustments to undo.");
        }
        let undo = pin_date(&f.date_undo);
        if !answered.contains(&ChargeAsk::Undo) {
            return Ok(ChargeOutcome::Ask(ChargeAsk::Undo, format!("Delete all Late Charge adjustments from {}?", short_date(undo))));
        }
        let (deleted, skipped) = self.late_undo_rows(undo)?;
        let mut messages = vec![format!("Late charge adjustments deleted: {deleted}")];
        let skipped_text = self.tc_skipped_text(&skipped)?;
        if deleted == 0 {
            return Ok(ChargeOutcome::Done { messages, skipped: skipped_text, close: true });
        }
        if !self.charges_run_aging(ChargeWindow::Late, false)? {
            messages.push("There was an problem calculating aging. You should run aging later to update affected accounts.".into());
        }
        Ok(ChargeOutcome::Done { messages, skipped: skipped_text, close: true })
    }

    /// Adjustments.UndoLateCharges: how many were deleted (with their entries) and the patients skipped.
    pub fn late_undo_rows(&mut self, undo: NaiveDate) -> Result<(usize, Vec<i64>)> {
        let rows = self.db.rows(
            &format!(
                "SELECT adjustment.AdjNum,adjustment.AdjAmt,adjustment.PatNum,(CASE WHEN paysplit.SplitNum IS NULL THEN 0 ELSE 1 END) AS 'HasPaySplits', \
                 (CASE WHEN payplanlink.PayPlanLinkNum IS NULL THEN 0 ELSE 1 END) AS 'HasPayPlan' FROM adjustment INNER JOIN statementprod ON adjustment.AdjNum=statementprod.LateChargeAdjNum \
                 LEFT JOIN paysplit ON adjustment.AdjNum=paysplit.AdjNum LEFT JOIN payplanlink ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType={} \
                 WHERE adjustment.AdjDate='{}' GROUP BY adjustment.AdjNum",
                PayPlanLinkType::Adjustment.0,
                undo.format("%Y-%m-%d")
            ),
            (),
        )?;
        let user = self.user.clone();
        let mut skipped = vec![];
        let mut deleted = 0;
        for r in rows {
            if r[3].as_i64() != 0 || r[4].as_i64() != 0 {
                skipped.push(r[2].as_i64());
                continue;
            }
            deleted += 1;
            let text = format!("Late charges dated {} undone, Adjustment deleted, Amount: {}", crate::format::short_date_raw(undo), currency(r[1].as_f64()));
            security_log::write(&mut self.db, &user, EnumPermType::AdjustmentEdit, r[2].as_i64(), &text, 0)?;
            self.db.execute("DELETE FROM adjustment WHERE AdjNum = ?", (r[0].as_i64(),))?;
            self.db.execute("UPDATE statementprod SET statementprod.LateChargeAdjNum=0 WHERE statementprod.LateChargeAdjNum IN (?)", (r[0].as_i64(),))?;
        }
        Ok((deleted, skipped))
    }
}

/// One statement's data for late charges (StatementData).
#[derive(Clone, Debug)]
struct LateData {
    date_sent: NaiveDate,
    guarantor: i64,
    prov: i64,
    guars: Vec<i64>,
    /// (StatementNum, FKey, ProdType).
    prods: Vec<(i64, i64, i64)>,
}

/// FindAndRemoveStatementProdBalance with FamilyProdBalances.GetAmountForStatementProdIfExists: the first of the
/// statement's guarantors with balances decides. As 24.3, an adjustment is looked up by the entry's procedure number,
/// and a payment plan charge's entries are summed while the one after each removed entry is skipped.
fn late_find_and_remove(balances: &mut [(i64, Vec<crate::payment::PayEntry>)], guars: &[i64], fkey: i64, kind: i64) -> Decimal {
    use crate::payment::PayKind;
    for g in guars {
        let Some((_, list)) = balances.iter_mut().find(|(x, _)| x == g) else { continue };
        let mut amount = Decimal::ZERO;
        let mut i = 0;
        while i < list.len() {
            let e = &list[i];
            match ProductionType(kind) {
                ProductionType::Procedure => {
                    if matches!(e.kind, PayKind::Proc(_)) && e.proc_num == fkey {
                        let a = dec(e.amount_end);
                        list.remove(i);
                        return a;
                    }
                }
                ProductionType::Adjustment => {
                    if matches!(e.kind, PayKind::Adj(_)) && e.proc_num == fkey {
                        let a = dec(e.amount_end);
                        list.remove(i);
                        return a;
                    }
                }
                ProductionType::PayPlanCharge => {
                    if e.faux().is_some_and(|x| x.charge_type == PayPlanChargeType::Debit) && e.pay_plan_charge_num == fkey {
                        amount += dec(e.amount_end);
                        list.remove(i);
                    }
                }
                _ => {}
            }
            i += 1;
        }
        return amount;
    }
    Decimal::ZERO
}
