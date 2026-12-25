//! The rest of an old patient payment plan's window: the Tx Credits window (FormPayPlanCredits and PayPlanEdit's
//! PayPlanEntry helpers), Recalculate (FormPayPlanRecalculate and PayPlanEdit.RecalculateScheduleCharges) and the
//! negative adjustment (butAdj_Click and PayPlanEdit.CreatePayPlanAdjustments).
use super::*;
use crate::payment::PayKind;

/// DateTime.MaxValue's date: treatment-planned credits are dated so the ledger never shows them.
pub fn max_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(9999, 12, 31).unwrap()
}

/// PayPlanEdit.PayPlanEntry: a procedure of the patient or a credit of the plan, as the Tx Credits grid lists it.
#[derive(Clone, Debug)]
pub struct CreditEntry {
    pub proc_num_ord: i64,
    pub date_ord: NaiveDate,
    pub amt_ord: f64,
    /// True for a credit (PayPlanCharge), false for a procedure or the "Unattached" row.
    pub is_charge: bool,
    pub stat_ord: ProcStat,
    pub date_str: String,
    pub pat_str: String,
    pub stat_str: String,
    pub proc_str: String,
    pub fee_str: String,
    pub rem_bef: String,
    pub cred_date: String,
    pub amt: String,
    pub rem_aft: String,
    pub note: String,
    pub prov_abbr: String,
    pub proc: Option<Procedure>,
    /// The credit: an index into the window's `credits`.
    pub charge: Option<usize>,
    pub prov_num: i64,
}

impl CreditEntry {
    fn blank() -> CreditEntry {
        CreditEntry {
            proc_num_ord: 0,
            date_ord: cd_model::table::MIN_DATE,
            amt_ord: 0.0,
            is_charge: false,
            stat_ord: ProcStat::TP,
            date_str: String::new(),
            pat_str: String::new(),
            stat_str: String::new(),
            proc_str: String::new(),
            fee_str: String::new(),
            rem_bef: String::new(),
            cred_date: String::new(),
            amt: String::new(),
            rem_aft: String::new(),
            note: String::new(),
            prov_abbr: String::new(),
            proc: None,
            charge: None,
            prov_num: 0,
        }
    }
}

/// The open Tx Credits window.
#[derive(Clone, Debug)]
pub struct CreditsWindow {
    /// ListPayPlanChargesCredit: the plan's credits as edited here.
    pub credits: Vec<PayPlanCharge>,
    pub entries: Vec<CreditEntry>,
    pub show_implicit: bool,
    pub hide_unattached: bool,
    /// Procedures attached to dynamic payment plans (they may not get credits here).
    dyn_procs: Vec<i64>,
    pat: Patient,
    pay_plan_num: i64,
    prov_num: i64,
    codes: HashMap<i64, ProcedureCode>,
}

/// The boxes under the grid (SetTextBoxes).
#[derive(Clone, Debug, Default)]
pub struct CreditBoxes {
    /// "Add" or "Update".
    pub button: String,
    pub amt: String,
    pub date: String,
    pub code: String,
    pub note: String,
    pub read_only: bool,
    pub date_read_only: bool,
    pub add_enabled: bool,
    pub delete_enabled: bool,
}

/// The Tx Credits window's questions (Yes/No or OK/Cancel).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreditQuestion {
    /// "Add a payment plan credit for each of the selected procedure's remaining amount?  Selected credits will be ignored."
    AddForEach,
    /// "Delete selected payment plan charges?"
    Delete,
    /// "Provider(s) for procedure credits do not match the provider on the payment plan. Continue?"
    ProvMismatch,
}

impl CreditQuestion {
    pub fn text(&self) -> &'static str {
        match self {
            CreditQuestion::AddForEach => "Add a payment plan credit for each of the selected procedure's remaining amount?  Selected credits will be ignored.",
            CreditQuestion::Delete => "Delete selected payment plan charges?",
            CreditQuestion::ProvMismatch => "Provider(s) for procedure credits do not match the provider on the payment plan. Continue?",
        }
    }
}

/// The Tx Credits window's Add/Update outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreditOutcome {
    Done,
    Ask(CreditQuestion),
    /// Done, with a message to show after (the procedures skipped for dynamic plans).
    DoneWith(String),
}

/// Recalculate's choices (FormPayPlanRecalculate): Prepay or Pay on principal, and Recalculate Interest.
#[derive(Clone, Copy, Debug)]
pub struct RecalcChoice {
    pub is_prepay: bool,
    pub recalc_interest: bool,
}

impl Default for RecalcChoice {
    fn default() -> RecalcChoice {
        RecalcChoice { is_prepay: true, recalc_interest: true }
    }
}

/// RigorousAccounting.EnforceFully.
const ENFORCE_FULLY: &str = "0";

fn stat_name(s: ProcStat) -> String {
    s.name().to_string()
}

impl Session {
    // ---------------- Tx Credits ----------------

    /// butPayPlanTx_Click and FormPayPlanCredits_Load: the window with copies of the plan's credits.
    pub fn pay_plan_credits_open(&mut self, v: &PayPlanView, f: &PayPlanFields) -> Result<CreditsWindow> {
        let credits: Vec<PayPlanCharge> = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit).cloned().collect();
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let mut w = CreditsWindow {
            credits,
            entries: vec![],
            show_implicit: false,
            hide_unattached: false,
            dyn_procs: vec![],
            pat: v.patient.clone(),
            pay_plan_num: v.plan.pay_plan_num,
            prov_num: f.prov_num,
            codes,
        };
        self.pay_plan_credits_fill(&mut w)?;
        Ok(w)
    }

    /// FillGrid's CreatePayPlanEntries: the patient's procedures and the plan's credits, ordered as 24.3 orders them.
    pub fn pay_plan_credits_fill(&mut self, w: &mut CreditsWindow) -> Result<()> {
        let fam = self.family_of(w.pat.pat_num)?;
        // ConstructAndLinkChargeCredits(patNum, isIncomeTxfr: showImplicit, doIncludeTreatmentPlanned: true).
        let entries = if w.show_implicit {
            self.construct_explicit(w.pat.pat_num, &fam, true, true)?.0
        } else {
            self.construct_linked_with(w.pat.pat_num, &fam, false, true, false)?
        };
        let provs: HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        // The dynamic payment plans' procedures (FauxAccountEntry.IsDynamic with a procedure).
        let list = fam.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        let dyn_plans: Vec<i64> = self.db.query::<PayPlan>(&format!("SELECT * FROM payplan WHERE IsDynamic = 1 AND (PatNum IN ({list}) OR Guarantor = {})", w.pat.pat_num), ())?.iter().map(|p| p.pay_plan_num).collect();
        w.dyn_procs = entries.iter().filter(|e| e.faux().is_some() && dyn_plans.contains(&e.pay_plan_num) && e.proc_num > 0).map(|e| e.proc_num).collect();
        w.dyn_procs.dedup();
        let mut out: Vec<CreditEntry> = vec![];
        // CreatePayPlanEntriesForAccountCharges.
        let on_plan: Vec<i64> = entries.iter().filter(|e| e.pay_plan_num == w.pay_plan_num).filter_map(|e| e.faux().and_then(|x| x.proc.as_ref()).map(|p| p.proc_num)).collect();
        for e in entries.iter().filter(|e| e.pat_num == w.pat.pat_num) {
            let PayKind::Proc(p) = &e.kind else { continue };
            if e.amount_end.abs() < 1e-9 && (on_plan.is_empty() || !on_plan.contains(&e.proc_num)) {
                continue;
            }
            let rem = e.amount_end + e.principal_applied;
            let code = w.codes.get(&p.code_num).map(|c| c.proc_code.clone()).unwrap_or_default();
            out.push(CreditEntry {
                proc_num_ord: p.proc_num,
                amt_ord: e.amount_original,
                date_ord: p.proc_date,
                stat_ord: p.proc_status,
                is_charge: false,
                date_str: crate::format::short_date(p.proc_date),
                pat_str: w.pat.f_name.clone(),
                stat_str: stat_name(p.proc_status),
                proc_str: code,
                fee_str: f2(crate::appt_edit::quantity(p) * p.proc_fee),
                rem_bef: f2(rem),
                proc: Some(p.clone()),
                prov_abbr: provs.get(&p.prov_num).cloned().unwrap_or_default(),
                ..CreditEntry::blank()
            });
        }
        // ListPayPlanChargesCredit.OrderBy(ChargeDate) (stable), which is also the list's new order.
        let mut order: Vec<usize> = (0..w.credits.len()).collect();
        order.sort_by_key(|&i| w.credits[i].charge_date);
        w.credits = order.iter().map(|&i| w.credits[i].clone()).collect();
        // CreatePayPlanEntriesForPayPlanCredits.
        let mut applied: Vec<usize> = vec![];
        for (ci, c) in w.credits.iter().enumerate() {
            let entry = entries.iter().find(|e| e.pri_key == c.proc_num && matches!(e.kind, PayKind::Proc(_)));
            let p = entry.and_then(|e| if let PayKind::Proc(p) = &e.kind { Some(p.clone()) } else { None });
            let rem_bef = entry.map_or(0.0, |e| e.amount_end + e.principal_applied);
            applied.push(ci);
            let used: f64 = applied.iter().filter(|&&j| w.credits[j].proc_num == c.proc_num).map(|&j| w.credits[j].principal).sum();
            let rem_aft = rem_bef - used;
            let stat = p.as_ref().map_or(ProcStat::TP, |p| p.proc_status);
            out.push(CreditEntry {
                proc_num_ord: c.proc_num,
                amt_ord: c.principal,
                date_ord: c.charge_date,
                stat_ord: stat,
                is_charge: true,
                cred_date: if p.as_ref().is_some_and(|p| p.proc_status == ProcStat::TP) { "None".into() } else { crate::format::short_date(c.charge_date) },
                amt: f2(c.principal),
                rem_aft: if entry.is_some() { f2(rem_aft) } else { String::new() },
                note: c.note.clone(),
                prov_num: p.as_ref().map_or(0, |p| p.prov_num),
                proc: p,
                charge: Some(ci),
                ..CreditEntry::blank()
            });
        }
        if w.credits.iter().any(|c| c.proc_num == 0) {
            out.push(CreditEntry { date_str: "Unattached".into(), pat_str: w.pat.f_name.clone(), ..CreditEntry::blank() });
        }
        // OrderByDescending(ProcStatOrd).ThenByDescending(ProcNumOrd).ThenBy(IsChargeOrd).ThenBy(DateOrd), stable.
        out.sort_by(|a, b| b.stat_ord.0.cmp(&a.stat_ord.0).then(b.proc_num_ord.cmp(&a.proc_num_ord)).then(a.is_charge.cmp(&b.is_charge)).then(a.date_ord.cmp(&b.date_ord)));
        w.entries = out;
        Ok(())
    }

    /// The rows the grid shows (Hide Unattached leaves out procedures without a credit) and the Total box.
    pub fn pay_plan_credits_rows(&self, w: &CreditsWindow) -> (Vec<usize>, String) {
        let mut shown = vec![];
        let mut total = 0.0;
        for (i, e) in w.entries.iter().enumerate() {
            if w.hide_unattached && !w.credits.iter().any(|c| c.proc_num == e.proc_num_ord) {
                continue;
            }
            total += pin(&e.amt);
            shown.push(i);
        }
        (shown, f2(total))
    }

    /// A grid row's cells: Date, Provider, Stat, Code, Fee, Rem Before, Credit Date, Amount, Rem After, Note.
    pub fn pay_plan_credit_cells(e: &CreditEntry) -> Vec<String> {
        vec![e.date_str.clone(), e.prov_abbr.clone(), e.stat_str.clone(), e.proc_str.clone(), e.fee_str.clone(), e.rem_bef.clone(), e.cred_date.clone(), e.amt.clone(), e.rem_aft.clone(), e.note.clone()]
    }

    /// SetTextBoxes for the selected entries (indexes into `entries`).
    pub fn pay_plan_credit_boxes(&mut self, w: &CreditsWindow, sel: &[usize]) -> CreditBoxes {
        let mut b = CreditBoxes { button: "Add".into(), code: "None".into(), add_enabled: true, delete_enabled: true, ..Default::default() };
        let mut is_update = false;
        if sel.len() == 1 {
            let e = &w.entries[sel[0]];
            if e.is_charge {
                b.button = "Update".into();
                is_update = true;
                b.amt = e.amt.clone();
                b.note = e.note.clone();
                if e.stat_ord == ProcStat::TP && e.proc_num_ord != 0 {
                    b.date_read_only = true;
                } else {
                    b.date = e.cred_date.clone();
                }
                b.code = match &e.proc {
                    None => "Unattached".into(),
                    Some(p) => w.codes.get(&p.code_num).map(|c| c.proc_code.clone()).unwrap_or_default(),
                };
            } else {
                match &e.proc {
                    None => {
                        b.code = "Unattached".into();
                        b.amt = "0.00".into();
                        b.date = crate::format::short_date(self.today());
                    }
                    Some(p) => {
                        let others: Vec<&CreditEntry> = w.entries.iter().filter(|x| x.proc_num_ord == e.proc_num_ord && x.is_charge).collect();
                        b.amt = if others.is_empty() { e.rem_bef.clone() } else { f2(others.iter().map(|x| pin(&x.rem_aft)).fold(f64::INFINITY, f64::min)) };
                        b.date = crate::format::short_date(self.today());
                        let code = w.codes.get(&p.code_num);
                        b.note = format!("{}: {}", code.map(|c| c.proc_code.clone()).unwrap_or_default(), code.map(|c| crate::payment::proc_description(c, &p.surf, &p.tooth_num)).unwrap_or_default());
                        b.code = code.map(|c| c.proc_code.clone()).unwrap_or_default();
                    }
                }
            }
        } else if sel.len() > 1 {
            b.code = "Multiple".into();
            b.read_only = true;
            b.date_read_only = true;
        }
        let locked = sel.iter().any(|&i| self.global_date_lock(EnumPermType::PayPlanEdit, w.entries[i].date_ord).is_err());
        if locked {
            b.add_enabled = !is_update;
            b.delete_enabled = false;
        }
        b
    }

    /// butAddOrUpdate_Click. `confirmed` answers the "Add a credit for each" question.
    pub fn pay_plan_credit_add(&mut self, w: &mut CreditsWindow, sel: &[usize], amt: &str, date: &str, note: &str, confirmed: bool) -> Result<CreditOutcome> {
        if sel.len() <= 1 {
            let bad = amt.trim().is_empty() || amt.trim().replace(',', "").parse::<f64>().is_err() || pin(amt) == 0.0;
            if bad {
                return fail("Please enter a valid amount.");
            }
            if !date.trim().is_empty() && parse_date(date).is_none() {
                return fail("Please enter a valid date.");
            }
        }
        let date = if date.trim().is_empty() { crate::format::short_date(self.today()) } else { date.to_string() };
        let d = parse_date(&date).unwrap_or(cd_model::table::MIN_DATE);
        self.global_date_lock(EnumPermType::PayPlanEdit, d)?;
        let rigorous = self.db.pref("RigorousAccounting")?.unwrap_or_default();
        let mut msg = None;
        if sel.is_empty() {
            if rigorous == ENFORCE_FULLY {
                return fail("All treatment credits (excluding adjustments) must have a procedure.");
            }
            // CreateUnattachedCredit.
            w.credits.push(PayPlanCharge {
                charge_date: d,
                charge_type: PayPlanChargeType::Credit,
                guarantor: w.pat.pat_num,
                note: note.to_string(),
                pat_num: w.pat.pat_num,
                pay_plan_num: w.pay_plan_num,
                principal: pin(amt),
                ..Default::default()
            });
        } else if sel.len() == 1 {
            let e = w.entries[sel[0]].clone();
            if e.proc.as_ref().is_some_and(|p| w.dyn_procs.contains(&p.proc_num)) {
                return fail("This procedure is already linked to a payment plan.");
            }
            if rigorous == ENFORCE_FULLY {
                let adj = e.charge.is_some_and(|i| is_credit_adjustment(&w.credits[i]));
                if e.proc.as_ref().is_none_or(|p| p.proc_num == 0) && !adj {
                    return fail("All treatment credits (excluding adjustments) must have a procedure.");
                }
            }
            // CreateOrUpdateChargeForSelectedEntry.
            let date_val = if e.stat_ord == ProcStat::TP && e.proc_num_ord != 0 { max_date() } else { d };
            match e.charge {
                Some(i) => {
                    let c = &mut w.credits[i];
                    c.principal = pin(amt);
                    c.note = note.to_string();
                    c.charge_date = date_val;
                }
                None => {
                    w.credits.push(PayPlanCharge {
                        principal: pin(amt),
                        note: note.to_string(),
                        charge_date: date_val,
                        charge_type: PayPlanChargeType::Credit,
                        guarantor: w.pat.pat_num,
                        pat_num: w.pat.pat_num,
                        pay_plan_num: w.pay_plan_num,
                        proc_num: e.proc_num_ord,
                        ..Default::default()
                    });
                }
            }
        } else {
            let mut procs: Vec<CreditEntry> = sel.iter().map(|&i| w.entries[i].clone()).filter(|e| !e.is_charge && e.proc.is_some()).collect();
            if !confirmed {
                return Ok(CreditOutcome::Ask(CreditQuestion::AddForEach));
            }
            let before = procs.len();
            procs.retain(|e| !w.dyn_procs.contains(&e.proc.as_ref().unwrap().proc_num));
            let skipped = before - procs.len();
            // CreateCreditsForAllSelectedEntries.
            let today = self.today();
            for e in &procs {
                let p = e.proc.as_ref().unwrap();
                let mine: Vec<&CreditEntry> = w.entries.iter().filter(|x| x.proc_num_ord == e.proc_num_ord && x.is_charge).collect();
                let code = w.codes.get(&p.code_num);
                let mut principal = pin(&e.rem_bef);
                if !mine.is_empty() {
                    principal = mine.iter().map(|x| pin(&x.rem_aft)).fold(f64::INFINITY, f64::min);
                }
                let c = PayPlanCharge {
                    charge_date: if e.stat_ord == ProcStat::TP { max_date() } else { today },
                    charge_type: PayPlanChargeType::Credit,
                    guarantor: w.pat.pat_num,
                    note: format!("{}: {}", code.map(|c| c.proc_code.clone()).unwrap_or_default(), code.map(|c| crate::payment::proc_description(c, &p.surf, &p.tooth_num)).unwrap_or_default()),
                    pat_num: w.pat.pat_num,
                    pay_plan_num: w.pay_plan_num,
                    principal,
                    proc_num: e.proc_num_ord,
                    ..Default::default()
                };
                if c.principal > 0.0000001 {
                    w.credits.push(c);
                }
            }
            if skipped > 0 {
                msg = Some("Credits were not made for some procedures because they were linked to one or more payment plans.".to_string());
            }
        }
        self.pay_plan_credits_fill(w)?;
        Ok(match msg {
            Some(m) => CreditOutcome::DoneWith(m),
            None => CreditOutcome::Done,
        })
    }

    /// butDelete_Click after its Yes/No question (`confirmed`).
    pub fn pay_plan_credit_delete(&mut self, w: &mut CreditsWindow, sel: &[usize], confirmed: bool) -> Result<CreditOutcome> {
        let mut which: Vec<usize> = sel.iter().filter_map(|&i| w.entries[i].charge).collect();
        if which.is_empty() {
            return fail("You must have at least one payment plan charge selected.");
        }
        if !confirmed {
            return Ok(CreditOutcome::Ask(CreditQuestion::Delete));
        }
        which.sort_unstable();
        which.dedup();
        for i in which.into_iter().rev() {
            w.credits.remove(i);
        }
        self.pay_plan_credits_fill(w)?;
        Ok(CreditOutcome::Done)
    }

    /// butSave_Click: its checks, then the plan takes the credits (UpdateTxPaymentPlanChargeSummary). Returns
    /// Some(question) when 24.3 asks; then Ok(true) when the plan's window should ask "Change term Total Amount to
    /// match Total Tx Amount?" (see `pay_plan_credits_match_amount`).
    pub fn pay_plan_credits_save(&mut self, w: &CreditsWindow, v: &mut PayPlanView, f: &mut PayPlanFields, prov_ok: bool) -> Result<std::result::Result<bool, CreditQuestion>> {
        if self.db.pref("RigorousAccounting")?.as_deref() == Some(ENFORCE_FULLY) && w.credits.iter().any(|c| c.proc_num == 0 && !is_credit_adjustment(c)) {
            return fail("All treatment credits (excluding adjustments) must have a procedure.");
        }
        if !prov_ok && !w.credits.is_empty() && w.entries.iter().filter(|e| e.charge.is_some() && e.prov_num != 0).any(|e| e.prov_num != w.prov_num) {
            return Ok(Err(CreditQuestion::ProvMismatch));
        }
        self.pay_plan_tx_summary(v, f, w.credits.clone());
        let totals = self.pay_plan_fill(v, f)?;
        let no_debits = !v.charges.iter().any(|c| c.charge_type == PayPlanChargeType::Debit);
        Ok(Ok(no_debits && pin(&totals.total_tx) != pin(&f.amount)))
    }

    /// The Yes to "Change term Total Amount to match Total Tx Amount?".
    pub fn pay_plan_credits_match_amount(&mut self, v: &PayPlanView, f: &mut PayPlanFields) -> Result<()> {
        let totals = self.pay_plan_fill(v, f)?;
        f.amount = totals.total_tx;
        Ok(())
    }

    /// UpdateTxPaymentPlanChargeSummary: the window's credits replaced, and Tx Completed Amt from the credits that
    /// aren't treatment planned.
    fn pay_plan_tx_summary(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, credits: Vec<PayPlanCharge>) {
        v.charges.retain(|c| c.charge_type != PayPlanChargeType::Credit);
        let done: f64 = credits.iter().filter(|c| c.charge_date != max_date()).map(|c| c.principal).sum();
        v.charges.extend(credits);
        f.completed_amt = f2(done);
    }

    // ---------------- Recalculate ----------------

    /// butRecalculate_Click's checks before FormPayPlanRecalculate opens.
    pub fn pay_plan_recalc_check(&mut self, v: &PayPlanView, f: &mut PayPlanFields) -> Result<()> {
        let bad = |t: &str| !t.trim().is_empty() && t.trim().replace(',', "").parse::<f64>().is_err();
        let bad_date = |t: &str| !t.trim().is_empty() && parse_date(t).is_none();
        if bad_date(&f.date) || bad(&f.amount) || bad_date(&f.date_first_pay) || bad(&f.down_payment) || bad(&f.apr) || bad(&f.interest_delay) || bad_date(&f.date_interest_start) || bad(&f.pay_count) || bad(&f.period_payment) || bad(&f.completed_amt) {
            return fail("Please fix data entry errors first.");
        }
        if !v.charges.iter().any(|c| c.charge_type == PayPlanChargeType::Debit) {
            return fail("There is no payment plan to recalculate.");
        }
        if v.is_ins {
            return fail("Insurance payment plans can't be recalculated.");
        }
        if f.pay_count.trim().is_empty() && f.period_payment.trim().is_empty() {
            return fail("Please enter a term or payment amount first.");
        }
        let t = self.pay_plan_fill(v, f)?;
        if pin(&t.total_cost) <= v.amt_paid {
            return fail("The payment plan has been completely paid and can't be recalculated.");
        }
        let date = parse_date(&f.date).unwrap_or(cd_model::table::MIN_DATE);
        self.global_date_lock(EnumPermType::PayPlanEdit, date)?;
        Ok(())
    }

    /// FormPayPlanRecalculate's Save: CreateOrRecalculateScheduleCharges(true).
    pub fn pay_plan_recalculate(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, choice: RecalcChoice) -> Result<()> {
        // GetTermsFromUI.
        let apr = pin(&f.apr);
        let interest_start = parse_date(&f.date_interest_start).unwrap_or(cd_model::table::MIN_DATE);
        let count = pin(&f.pay_count) as i64;
        let principal_amount = pin(&f.amount);
        let down = pin(&f.down_payment);
        let pay = period_payment(apr, f.frequency, pin(&f.period_payment), count, principal_amount, down);
        v.plan.down_payment = down;
        v.plan.apr = apr;
        v.plan.pay_schedule = schedule_of(f.frequency);
        v.plan.number_of_payments = count as i32;
        v.plan.pay_amt = if count == 0 { pay } else { 0.0 };
        v.plan.date_interest_start = interest_start;
        let plan = v.plan.clone();
        let today = self.today();
        let freq = f.frequency;
        // PayPlanRecalculationData.CreateRecalculationData.
        let past: Vec<usize> = (0..v.charges.len()).filter(|&i| v.charges[i].charge_type == PayPlanChargeType::Debit && v.charges[i].charge_date <= today).collect();
        let future: Vec<usize> = (0..v.charges.len()).filter(|&i| v.charges[i].charge_type == PayPlanChargeType::Debit && v.charges[i].charge_date > today).collect();
        let counted = past
            .iter()
            .filter(|&&i| {
                let n = v.charges[i].note.trim().to_lowercase();
                !n.contains("recalculated based on") && (!n.contains("downpayment") || !n.contains("down payment"))
            })
            .count() as i64;
        let remaining_count = count - counted;
        let mut with_interest = remaining_count;
        let interest_future: f64 = future.iter().map(|&i| v.charges[i].interest).sum();
        let mut interest_unpaid_dec = cents(interest_future);
        let rate = period_rate(apr, freq);
        let first_future = if !future.is_empty() {
            future.iter().map(|&i| v.charges[i].charge_date).min().unwrap()
        } else if !past.is_empty() {
            next_period_date(past.iter().map(|&i| v.charges[i].charge_date).max().unwrap(), 1, freq)
        } else {
            next_period_date(today, 1, freq)
        };
        let past_principal: f64 = past.iter().map(|&i| v.charges[i].principal).sum();
        let mut principal_remaining = principal_amount - past_principal;
        // CalcPeriodPaymentForRecalc.
        let period_amt: i64 = if count == 0 {
            cents(pay)
        } else {
            let mut exact = principal_remaining + interest_future;
            if remaining_count > 0 {
                if apr == 0.0 {
                    exact = principal_remaining / remaining_count as f64;
                } else if !choice.recalc_interest {
                    exact = (principal_remaining + interest_future) / remaining_count as f64;
                } else {
                    exact = principal_remaining * rate / (1.0 - (1.0 + rate).powf(-(remaining_count as f64)));
                }
            }
            cents((exact * 100.0).ceil() / 100.0)
        };
        // RecalculateScheduleCharges: CreateChargeMatchOverpayment.
        let past_splits: f64 = v.splits.iter().filter(|s| s.split.date_pay <= today).map(|s| s.split.split_amt).sum();
        let past_debits: f64 = past.iter().map(|&i| v.charges[i].principal + v.charges[i].interest).sum();
        let mut overpaid = past_splits - past_debits;
        if overpaid > 0.0000001 {
            let note = if choice.is_prepay { "Recalculated based on prepayment" } else { "Recalculated based on pay on principal" };
            let c = self.pay_plan_debit(&plan, f.prov_num, f.clinic_num, overpaid, 0.0, today, note)?;
            v.charges.push(c);
        }
        if !choice.is_prepay && overpaid > 0.0 {
            principal_remaining -= overpaid;
            overpaid = 0.0;
        }
        let mut overpaid_dec = cents(overpaid);
        let mut principal_dec = cents(principal_remaining);
        let mut add: Vec<PayPlanCharge> = vec![];
        while principal_dec > 0 && add.len() < 2000 {
            let mut c = self.pay_plan_debit(&plan, f.prov_num, f.clinic_num, 0.0, 0.0, next_period_date(first_future, add.len() as i64, freq), "")?;
            if c.charge_date >= interest_start {
                // CalcInterestForRecalc.
                c.interest = if choice.recalc_interest {
                    math_round2((principal_dec as f64 / 100.0) * rate)
                } else if remaining_count > 0 {
                    math_round2(interest_future / with_interest as f64)
                } else {
                    math_round2(interest_future / ((principal_remaining + interest_future) / (period_amt as f64 / 100.0)))
                };
            }
            // CalcPrincipalForRecalc.
            c.principal = if principal_dec < period_amt - cents(c.interest) { principal_dec as f64 / 100.0 } else { period_amt as f64 / 100.0 - c.interest };
            // ApplyPrepaymentForRecalc.
            let mut applied = 0i64;
            if overpaid_dec > 0 {
                if overpaid_dec as f64 / 100.0 >= c.principal + c.interest {
                    applied = cents(c.principal + c.interest);
                    c.principal = 0.0;
                    c.interest = 0.0;
                    c.note = "Prepaid".into();
                } else {
                    c.principal -= overpaid_dec as f64 / 100.0;
                    if choice.recalc_interest && c.charge_date >= interest_start {
                        c.interest = math_round2(((principal_dec - overpaid_dec) as f64 / 100.0) * rate);
                    }
                    applied = overpaid_dec;
                }
            }
            if c.interest == 0.0 {
                with_interest -= 1;
            }
            // HandleLastCharge.
            if (remaining_count > 0 && add.len() as i64 == remaining_count - 1) || principal_dec + cents(c.interest) <= period_amt {
                c.principal = principal_dec as f64 / 100.0;
                if !choice.recalc_interest && c.charge_date >= interest_start {
                    c.interest = interest_unpaid_dec as f64 / 100.0;
                }
            }
            overpaid_dec -= applied;
            principal_dec -= applied;
            if principal_dec < 0 {
                c.principal = (0 - overpaid_dec + principal_dec) as f64 / 100.0;
                c.interest = 0.0;
                principal_dec = 0;
            } else {
                principal_dec -= cents(c.principal);
                interest_unpaid_dec -= cents(c.interest);
            }
            add.push(c);
        }
        // HandleIncreasedInterest.
        if overpaid < -0.0000001 {
            let interest = (principal_remaining + overpaid.abs()) * rate;
            if !add.is_empty() && add[0].charge_date >= interest_start {
                let inc = interest - add[0].interest;
                add[0].interest = interest;
                add[0].note = format!("Increased interest: {}", crate::format::currency(inc));
            } else if add.is_empty() && first_future >= interest_start && v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit).count() == past.len() {
                let c = self.pay_plan_debit(&plan, f.prov_num, f.clinic_num, 0.0, interest, first_future, &format!("Increased interest: {}", crate::format::currency(interest)))?;
                v.charges.push(c);
            }
        }
        // The old future charges out, the recalculated ones in.
        let mut k = 0;
        v.charges.retain(|_| {
            let keep = !future.contains(&k);
            k += 1;
            keep
        });
        v.charges.extend(add);
        let totals = self.pay_plan_fill(v, f)?;
        self.pay_plan_set_note(v, f, &totals.total_cost);
        Ok(())
    }

    /// SetNote.
    fn pay_plan_set_note(&mut self, v: &PayPlanView, f: &mut PayPlanFields, total_cost: &str) {
        f.note = format!("{}{} - Date of Agreement: {}, Total Amount: {}, APR: {}, Total Cost of Loan: {}", v.note_base, crate::format::short_date(self.today()), f.date, f.amount, f.apr, total_cost);
        let neg: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal < 0.0).map(|c| c.principal).sum();
        if neg != 0.0 {
            f.note += &format!(", Adjustment: {}", f2(neg));
        }
    }

    // ---------------- Negative adjustment ----------------

    /// butAdj_Click's checks before its input box: Ok(whether "Also make line item in Account Module" may be checked).
    pub fn pay_plan_adj_check(&mut self, v: &PayPlanView) -> Result<bool> {
        if v.plan.is_closed {
            return fail("Cannot add adjustments to closed payment plans.");
        }
        let def_num: i64 = self.db.pref("PayPlanAdjType")?.and_then(|x| x.parse().ok()).unwrap_or(0);
        if def_num == 0 {
            return fail("Adjustments cannot be created for payment plans until a default adjustment type has been selected in account preferences.");
        }
        let allowed = self.adj_type_allowed(def_num)? && self.require_dated(EnumPermType::AdjustmentCreate, self.today(), 0, -1.0).is_ok();
        Ok(allowed)
    }

    /// The input box's OK (its checks) and the rest of butAdj_Click.
    pub fn pay_plan_adj(&mut self, v: &mut PayPlanView, f: &mut PayPlanFields, amount: &str, make_line_item: bool) -> Result<()> {
        let amt = pin(amount);
        if amount.trim().replace(',', "").parse::<f64>().is_err() || amt == 0.0 {
            return fail("Please enter a valid value");
        }
        if amt < 0.0 {
            return fail("Please enter a positive value for the negative adjustment");
        }
        let neg = -amt;
        let today = self.today();
        // PayPlans.GetBalance.
        let mut bal = 0.0;
        for c in v.charges.iter().filter(|c| c.pay_plan_num == v.plan.pay_plan_num && c.charge_type == PayPlanChargeType::Debit) {
            bal += c.principal;
            if c.charge_date <= today {
                bal += c.interest;
            }
        }
        for s in v.splits.iter().filter(|s| s.split.pay_plan_num == v.plan.pay_plan_num) {
            bal -= s.split.split_amt;
        }
        if neg.abs() - bal > 0.0000001 {
            return fail("Cannot add an adjustment totaling more than remaining balance due");
        }
        let future_neg: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal < 0.0 && c.charge_date > today).map(|c| c.principal).sum();
        create_adjustments(neg, &mut v.charges, future_neg, today);
        if make_line_item {
            let def_num: i64 = self.db.pref("PayPlanAdjType")?.and_then(|x| x.parse().ok()).unwrap_or(0);
            let adj_type = self.db.select_one::<Def>(def_num)?.map_or(0, |d| d.def_num);
            v.adjustments.push(Adjustment {
                adj_amt: neg,
                date_entry: today,
                adj_date: today,
                pat_num: v.patient.pat_num,
                prov_num: f.prov_num,
                adj_note: "Payment plan adjustment".into(),
                sec_user_num_entry: self.user.user_num,
                clinic_num: f.clinic_num,
                adj_type,
                ..Default::default()
            });
        }
        if pin(&f.completed_amt) > 0.0 {
            v.charges.push(PayPlanCharge {
                charge_date: today,
                charge_type: PayPlanChargeType::Credit,
                guarantor: v.patient.pat_num,
                note: "Adjustment".into(),
                pat_num: v.patient.pat_num,
                pay_plan_num: v.plan.pay_plan_num,
                principal: neg,
                ..Default::default()
            });
            let credits: Vec<PayPlanCharge> = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit).cloned().collect();
            self.pay_plan_tx_summary(v, f, credits);
        }
        let totals = self.pay_plan_fill(v, f)?;
        self.pay_plan_set_note(v, f, &totals.total_cost);
        Ok(())
    }

    /// The patient payment splits again, after a payment opened from the plan was edited.
    pub fn pay_plan_refresh_splits(&mut self, v: &mut PayPlanView) -> Result<()> {
        let (fresh, _) = self.pay_plan_open(v.plan.pay_plan_num)?;
        v.splits = fresh.splits;
        v.amt_paid = fresh.amt_paid;
        Ok(())
    }
}

/// PayPlanEdit.CreatePayPlanAdjustments: the new negative adjustment (with any future ones) spread over the plan's
/// charges from the last one back.
fn create_adjustments(neg: f64, charges: &mut Vec<PayPlanCharge>, future_neg: f64, today: NaiveDate) {
    let mut money = (future_neg + neg) * -1.0;
    // Remaining charges, latest first (OrderByDescending, stable).
    let mut remaining: Vec<PayPlanCharge> = charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal >= 0.0).cloned().collect();
    remaining.sort_by(|a, b| b.charge_date.cmp(&a.charge_date));
    let cur_adjs: Vec<PayPlanCharge> = charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal < 0.0 && c.charge_date > today).cloned().collect();
    charges.retain(|c| !(c.charge_type == PayPlanChargeType::Debit && c.principal < 0.0 && c.charge_date > today));
    for charge in &remaining {
        let mut left = charge.principal;
        let mut existing: Vec<PayPlanCharge> = cur_adjs.iter().filter(|x| x.charge_date == charge.charge_date).cloned().collect();
        existing.sort_by_key(|x| x.charge_date);
        if !existing.is_empty() {
            let total: f64 = existing.iter().map(|x| x.principal).sum();
            if total * -1.0 == left {
                charges.extend(existing);
                money -= left;
                continue;
            }
            for adj in existing {
                if left == 0.0 {
                    break;
                } else if money < adj.principal * -1.0 {
                    continue;
                }
                if adj.principal * -1.0 <= left {
                    left -= adj.principal * -1.0;
                    money -= adj.principal * -1.0;
                    charges.push(adj);
                } else {
                    money += adj.principal * -1.0;
                }
            }
        }
        if (money - 0.0).abs() < 0.0000001 {
            break;
        }
        let mut c = PayPlanCharge {
            charge_date: charge.charge_date,
            pat_num: charge.pat_num,
            pay_plan_num: charge.pay_plan_num,
            guarantor: charge.guarantor,
            prov_num: charge.prov_num,
            proc_num: charge.proc_num,
            note: String::new(),
            charge_type: PayPlanChargeType::Debit,
            ..Default::default()
        };
        if money <= left {
            c.principal = money * -1.0;
            charges.push(c);
            break;
        }
        c.principal = left * -1.0;
        money -= left;
        charges.push(c);
    }
}
