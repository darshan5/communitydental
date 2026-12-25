//! The Add Multiple Adjustments window (FormAdjMulti in 24.3): one adjustment per selected procedure (or one for the
//! patient), with a fixed amount or a percentage of the fee or of what is left, and the credit filter that decides
//! what "left" means (PaymentEdit.ConstructAndLinkChargeCredits with hasInsOverpay).
use crate::account_entries::{is_zero, CreditCalc};
use crate::adjust::{RIGOROUS_DONT_ENFORCE, RIGOROUS_ENFORCE_FULLY};
use crate::format::{currency, parse_short_date, short_date};
use crate::payment::PayKind;
use crate::{fail, security_log, Error, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// The amount box's meaning (AdjAmtType).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmtType {
    Fixed,
    PercentRemBal,
    PercentFee,
}

/// A procedure with the new adjustments the window added to it (ProcAdjs). `proc` is None for unassigned ones.
#[derive(Clone, Debug)]
pub struct ProcAdjs {
    pub proc: Option<Procedure>,
    pub amount_original: f64,
    pub amount_end: f64,
    /// Indexes into `AdjMulti::new`, in account entry order.
    pub adjs: Vec<usize>,
}

impl ProcAdjs {
    pub fn proc_num(&self) -> i64 {
        self.proc.as_ref().map_or(0, |p| p.proc_num)
    }
}

/// What a grid row stands for (its Tag).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowTag {
    Proc(i64),
    Adj(usize),
    /// The "Unassigned" header.
    Header,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub tag: RowTag,
    pub cells: Vec<String>,
    /// Which cells are coloured: procedure fee cells light yellow, adjustment amounts light cyan, the header light yellow.
    pub yellow: Vec<usize>,
    pub cyan: Vec<usize>,
    pub header: bool,
}

/// The window.
#[derive(Clone, Debug)]
pub struct AdjMulti {
    pub pat: Patient,
    /// The procedures selected in the Account module: always shown, selected as the window opens.
    pub proc_nums: Vec<i64>,
    pub new: Vec<Adjustment>,
    pub rigorous: i64,
    pub clinics_on: bool,
    pub pos: Vec<Def>,
    pub neg: Vec<Def>,
    /// "Inherit" (0) first, then the providers.
    pub providers: Vec<(i64, String)>,
    pub groups: Vec<ProcAdjs>,
    pub rows: Vec<Row>,
    pub columns: Vec<(String, f32)>,
    // What the user set.
    pub calc: CreditCalc,
    pub amt_type: AmtType,
    pub date: String,
    pub amount: String,
    pub note: String,
    pub sel_pos: Option<usize>,
    pub sel_neg: Option<usize>,
    pub prov_idx: Option<usize>,
    pub prov_locked: bool,
    /// Selected grid rows.
    pub selected: Vec<usize>,
}

/// A step that needs the user: a message (the step stops) or a Yes/No question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MultiAsk {
    Message(String),
    /// "Remaining amount on N procedure(s) is negative. Continue?" (Add, AdjustmentBlockNegativeExceedingPatPortion = Warn).
    OverpaidAdd(String),
    /// "There are N procedure(s) with negative amounts. Proceed?" (Save, Warn).
    NegativeSave(String),
}

pub enum MultiResult {
    Done,
    Ask(MultiAsk),
    /// The user answered No: the step stops with nothing shown.
    Stopped,
}

/// AdjustmentBlockNegativeExceedingPatPortion (EnumAdjustmentBlockOrWarn).
const WARN: i64 = 0;
const BLOCK: i64 = 1;
const ALLOW: i64 = 2;

fn parse_amount(text: &str) -> std::result::Result<f64, ()> {
    let t = text.trim();
    if t.is_empty() {
        return Err(());
    }
    let v: f64 = t.replace(',', "").parse().map_err(|_| ())?;
    if !(-100_000_000.0..=100_000_000.0).contains(&v) {
        return Err(());
    }
    Ok(v)
}

impl AdjMulti {
    /// The adjustment type picked (positive first, as GetSelectedAdjDef).
    fn type_def(&self) -> Option<&Def> {
        self.sel_pos.map(|i| &self.pos[i]).or_else(|| self.sel_neg.map(|i| &self.neg[i]))
    }

    fn selected_procs(&self) -> Vec<i64> {
        let mut rows = self.selected.clone();
        rows.sort();
        rows.iter().filter_map(|&r| match self.rows.get(r).map(|x| x.tag) {
            Some(RowTag::Proc(n)) => Some(n),
            _ => None,
        }).collect()
    }

    fn selected_adjs(&self) -> Vec<usize> {
        let mut rows = self.selected.clone();
        rows.sort();
        rows.iter().filter_map(|&r| match self.rows.get(r).map(|x| x.tag) {
            Some(RowTag::Adj(i)) => Some(i),
            _ => None,
        }).collect()
    }

    fn group(&self, proc_num: i64) -> Option<&ProcAdjs> {
        self.groups.iter().find(|g| g.proc.as_ref().is_some_and(|p| p.proc_num == proc_num))
    }

    /// GetAdjFromUI: the adjustment the boxes describe, for a procedure (or none), into `into` when updating.
    fn from_ui(&self, into: Option<Adjustment>, proc: Option<&Procedure>, related: &[f64]) -> Adjustment {
        let def = self.type_def().cloned().unwrap_or_default();
        let mut a = into.unwrap_or_default();
        a.adj_type = def.def_num;
        a.adj_date = parse_short_date(&self.date).unwrap_or(cd_model::table::MIN_DATE);
        a.adj_note = self.note.replace("\r\n", "\n").replace('\n', "\r\n");
        a.clinic_num = if self.clinics_on { proc.map_or(self.pat.clinic_num, |p| p.clinic_num) } else { 0 };
        a.pat_num = self.pat.pat_num;
        a.proc_date = proc.map_or(cd_model::table::MIN_DATE, |p| p.proc_date);
        a.proc_num = proc.map_or(0, |p| p.proc_num);
        let mut prov = self.prov_idx.and_then(|i| self.providers.get(i)).map_or(0, |p| p.0);
        if prov == 0 {
            prov = proc.map_or(self.pat.pri_prov, |p| p.prov_num);
        }
        a.prov_num = prov;
        let v = parse_amount(&self.amount).unwrap_or(0.0);
        let g = proc.and_then(|p| self.group(p.proc_num));
        a.adj_amt = match self.amt_type {
            AmtType::Fixed => v,
            AmtType::PercentFee => crate::dyn_plans::math_round2((v / 100.0) * g.map_or(0.0, |g| g.amount_original)),
            AmtType::PercentRemBal => {
                let rem = g.map_or(0.0, |g| g.amount_end) + related.iter().sum::<f64>();
                crate::dyn_plans::math_round2((v / 100.0) * rem)
            }
        };
        if def.item_value == "-" {
            a.adj_amt *= -1.0;
        }
        a
    }
}

impl Session {
    /// FormAdjMulti's load. `proc_nums` are the procedures selected in the Account module.
    pub fn adj_multi_open(&mut self, pat_num: i64, proc_nums: &[i64]) -> Result<AdjMulti> {
        if !self.has_permission(EnumPermType::AdjustmentCreate)? && !self.has_permission(EnumPermType::AdjustmentEditZero)? {
            return fail(format!(
                "Not authorized for\r\n{} and {}",
                crate::setup_security::tree::perm_desc(EnumPermType::AdjustmentCreate.0),
                crate::setup_security::tree::perm_desc(EnumPermType::AdjustmentEditZero.0)
            ));
        }
        if self.db.select::<Program>("WHERE ProgName = 'Transworld' AND Enabled = 1", ())?.first().is_some() {
            return fail("Adjustments with Transworld collections turned on is not built yet in this program. Use the original program for this adjustment.");
        }
        let pat = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| Error("The patient no longer exists.".into()))?;
        let rigorous: i64 = self.db.pref("RigorousAdjustments")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let pos = self.adj_types_allowed("+")?;
        let neg = self.adj_types_allowed("-")?;
        let mut providers = vec![(0, "Inherit".to_string())];
        for p in self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())? {
            providers.push((p.prov_num, p.abbr));
        }
        let mut columns = vec![("Date".to_string(), 70.0), ("Provider".into(), 0.0)];
        if clinics_on {
            columns.push(("Clinic".into(), 0.0));
        }
        for c in ["Type"] {
            columns.push((c.into(), 0.0));
        }
        for c in ["Fee", "Rem Before", "Adj Amt", "Rem After"] {
            columns.push((c.into(), 70.0));
        }
        let mut w = AdjMulti {
            pat,
            proc_nums: proc_nums.to_vec(),
            new: vec![],
            rigorous,
            clinics_on,
            pos,
            neg,
            providers,
            groups: vec![],
            rows: vec![],
            columns,
            calc: if rigorous == RIGOROUS_DONT_ENFORCE { CreditCalc::IncludeAll } else { CreditCalc::AllocatedOnly },
            amt_type: AmtType::Fixed,
            date: short_date(self.today()),
            amount: String::new(),
            note: String::new(),
            sel_pos: None,
            sel_neg: None,
            prov_idx: Some(0),
            prov_locked: rigorous == RIGOROUS_ENFORCE_FULLY,
            selected: vec![],
        };
        self.adj_multi_fill(&mut w)?;
        w.selected = (0..w.rows.len()).filter(|&i| matches!(w.rows[i].tag, RowTag::Proc(n) if w.proc_nums.contains(&n))).collect();
        Ok(w)
    }

    /// GetProcAdjs: the patient's completed procedures with what is left on them by the credit filter, and the new
    /// adjustments (not linked: added after linking), grouped by procedure, unassigned last.
    fn adj_multi_groups(&mut self, w: &AdjMulti) -> Result<Vec<ProcAdjs>> {
        let fam: Vec<i64> = self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = ? ORDER BY CASE WHEN Guarantor=PatNum THEN 0 ELSE 1 END, Birthdate", (w.pat.guarantor,))?.iter().map(|r| r[0].as_i64()).collect();
        let entries = self.construct_linked(w.pat.pat_num, &fam, w.calc != CreditCalc::IncludeAll)?;
        // Group by ProcNum in order of first appearance (ToDictionary keeps it), then unassigned last (stable).
        let mut groups: Vec<ProcAdjs> = vec![];
        let mut keys: Vec<i64> = vec![];
        let push = |key: i64, g: &mut Vec<ProcAdjs>, keys: &mut Vec<i64>| -> usize {
            if let Some(i) = keys.iter().position(|k| *k == key) {
                return i;
            }
            keys.push(key);
            g.push(ProcAdjs { proc: None, amount_original: 0.0, amount_end: 0.0, adjs: vec![] });
            g.len() - 1
        };
        for e in &entries {
            let PayKind::Proc(p) = &e.kind else { continue };
            if e.pat_num != w.pat.pat_num || p.proc_status != ProcStat::C {
                continue;
            }
            let i = push(e.proc_num, &mut groups, &mut keys);
            if groups[i].proc.is_none() {
                groups[i].proc = Some(p.clone());
                groups[i].amount_original = e.amount_original;
                groups[i].amount_end = e.amount_end;
            }
        }
        for (k, a) in w.new.iter().enumerate() {
            if a.pat_num != w.pat.pat_num {
                continue;
            }
            let i = push(a.proc_num, &mut groups, &mut keys);
            groups[i].adjs.push(k);
        }
        let (with, without): (Vec<ProcAdjs>, Vec<ProcAdjs>) = groups.into_iter().partition(|g| g.proc.is_some());
        Ok(with.into_iter().chain(without).collect())
    }

    /// FillGrid.
    pub fn adj_multi_fill(&mut self, w: &mut AdjMulti) -> Result<()> {
        w.groups = self.adj_multi_groups(w)?;
        let mut rows = vec![];
        let assigned: Vec<ProcAdjs> = w.groups.iter().filter(|g| g.proc.is_some()).cloned().collect();
        let unassigned: Vec<ProcAdjs> = w.groups.iter().filter(|g| g.proc.is_none()).cloned().collect();
        for g in &assigned {
            if w.calc != CreditCalc::ExcludeAll && !w.proc_nums.contains(&g.proc_num()) && g.adjs.is_empty() && is_zero(g.amount_end) {
                continue;
            }
            rows.extend(self.adj_multi_rows(w, g)?);
        }
        for (i, g) in unassigned.iter().enumerate() {
            if i == 0 {
                let mut cells = vec!["Unassigned".to_string(), String::new()];
                if w.clinics_on {
                    cells.push(String::new());
                }
                cells.extend(["", "", "", "", ""].map(String::from));
                rows.push(Row { tag: RowTag::Header, cells, yellow: vec![], cyan: vec![], header: true });
            }
            rows.extend(self.adj_multi_rows(w, g)?);
        }
        w.rows = rows;
        // EndUpdate clears the selection.
        w.selected.clear();
        Ok(())
    }

    /// ProcAdjs.GetGridRows.
    fn adj_multi_rows(&mut self, w: &AdjMulti, g: &ProcAdjs) -> Result<Vec<Row>> {
        let mut out = vec![];
        let mut rem = 0.0;
        let c = usize::from(w.clinics_on);
        if let Some(p) = &g.proc {
            let mut cells = vec![short_date(p.proc_date), self.prov_abbr(p.prov_num)?];
            if w.clinics_on {
                cells.push(self.clinic_abbr(p.clinic_num)?);
            }
            cells.push(self.db.select_one::<ProcedureCode>(p.code_num)?.map(|x| x.proc_code).unwrap_or_default());
            cells.push(currency(g.amount_original));
            rem = g.amount_end;
            cells.push(currency(rem));
            cells.push(String::new());
            cells.push(String::new());
            out.push(Row { tag: RowTag::Proc(p.proc_num), cells, yellow: vec![3 + c, 4 + c], cyan: vec![], header: false });
        }
        for &k in &g.adjs {
            let a = &w.new[k];
            let mut cells = vec![short_date(a.adj_date), self.prov_abbr(a.prov_num)?];
            if w.clinics_on {
                cells.push(self.clinic_abbr(a.clinic_num)?);
            }
            cells.push(self.db.select_one::<Def>(a.adj_type)?.map(|d| d.item_name).unwrap_or_default());
            cells.push(String::new());
            cells.push(String::new());
            let amt = crate::dyn_plans::math_round2(a.adj_amt);
            cells.push(currency(amt));
            let mut after = String::new();
            if g.proc.is_some() {
                rem += amt;
                after = currency(rem);
            }
            cells.push(after);
            out.push(Row { tag: RowTag::Adj(k), cells, yellow: vec![], cyan: vec![5 + c, 6 + c], header: false });
        }
        Ok(out)
    }

    fn prov_abbr(&mut self, prov_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Provider>(prov_num)?.map(|p| p.abbr).unwrap_or_default())
    }

    fn clinic_abbr(&mut self, clinic_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Clinic>(clinic_num)?.map(|c| c.abbr).unwrap_or_default())
    }

    /// IsValid.
    fn adj_multi_valid(&mut self, w: &AdjMulti) -> Result<Option<String>> {
        let procs = w.selected_procs();
        if procs.is_empty() && (w.rigorous == RIGOROUS_ENFORCE_FULLY || w.amt_type != AmtType::Fixed) {
            return Ok(Some("You must select a procedure to add the adjustment to.".into()));
        }
        if w.sel_pos.is_none() && w.sel_neg.is_none() {
            return Ok(Some("Please pick an adjustment type.".into()));
        }
        if w.prov_idx.is_none() {
            return Ok(Some("Please pick a provider.".into()));
        }
        let Some(date) = parse_short_date(&w.date) else { return Ok(Some("Please enter a valid date.".into())) };
        if date > self.today() && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
            return Ok(Some("Adjustments cannot be made for future dates".into()));
        }
        if parse_amount(&w.amount).is_err() {
            return Ok(Some("Please enter a valid amount.".into()));
        }
        if !procs.is_empty() {
            let list = procs.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
            if !self.db.select::<OrthoProcLink>(&format!("WHERE ProcNum IN ({list})"), ())?.is_empty() {
                return Ok(Some("One or more of the selected procedures cannot be adjusted because it is attached to an ortho case. Please deselect these items and try again.".into()));
            }
        }
        Ok(None)
    }

    /// Add (AddAdjustments). `overpaid_ok` is the answer to the overpaid-procedure question when it was asked.
    /// Returns Done when the adjustments were added; a message or the question otherwise.
    pub fn adj_multi_add(&mut self, w: &mut AdjMulti, overpaid_ok: Option<bool>) -> Result<MultiResult> {
        if let Some(m) = self.adj_multi_valid(w)? {
            return Ok(MultiResult::Ask(MultiAsk::Message(m)));
        }
        let procs = w.selected_procs();
        if procs.is_empty() {
            let a = w.from_ui(None, None, &[]);
            w.new.push(a);
        } else {
            let mut list_procs = vec![];
            for n in &procs {
                if let Some(g) = w.group(*n) {
                    list_procs.push(g.proc.clone().unwrap());
                }
            }
            for p in list_procs.iter().filter(|p| p.proc_status == ProcStat::C) {
                let date = self.proc_date_for_perm(p);
                if self.require_dated(EnumPermType::ProcCompleteAddAdj, date, 0, -1.0).is_err() {
                    return Ok(MultiResult::Ask(MultiAsk::Message("Not allowed to add adjustments to completed procedures exceeding date limitation.".into())));
                }
            }
            let mode: i64 = self.db.pref("AdjustmentBlockNegativeExceedingPatPortion")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            let entered: f64 = w.amount.trim().replace(',', "").parse().unwrap_or(0.0);
            let mut warn_or_block = vec![];
            let mut add = vec![];
            for p in &list_procs {
                let g = w.group(p.proc_num).unwrap().clone();
                let related: Vec<f64> = g.adjs.iter().map(|&k| w.new[k].adj_amt).collect();
                let a = w.from_ui(None, Some(p), &related);
                if (g.amount_end <= 0.0 && a.adj_amt > 0.0 && w.sel_neg.is_some() && entered > 0.0) || a.adj_num != 0 {
                    continue;
                }
                let total: f64 = w.new.iter().chain(add.iter()).filter(|x: &&Adjustment| x.proc_num == p.proc_num).map(|x| x.adj_amt).sum();
                if mode != ALLOW && g.amount_end + total + a.adj_amt < 0.0 && a.adj_amt < 0.0 {
                    warn_or_block.push(a);
                    continue;
                }
                add.push(a);
            }
            if !warn_or_block.is_empty() {
                if mode == BLOCK {
                    w.new.extend(add);
                    self.adj_multi_fill(w)?;
                    return Ok(MultiResult::Ask(MultiAsk::Message(format!("Could not create a negative adjustment exceeding the remaining amount on {} procedure(s).", warn_or_block.len()))));
                }
                if mode == WARN {
                    match overpaid_ok {
                        None => return Ok(MultiResult::Ask(MultiAsk::OverpaidAdd(format!("Remaining amount on {} procedure(s) is negative. Continue?", warn_or_block.len())))),
                        Some(true) => add.extend(warn_or_block),
                        Some(false) => {}
                    }
                }
            }
            w.new.extend(add);
        }
        self.adj_multi_fill(w)?;
        Ok(MultiResult::Done)
    }

    /// Delete: the selected new adjustments come off the list.
    pub fn adj_multi_delete(&mut self, w: &mut AdjMulti) -> Result<()> {
        let mut sel = w.selected_adjs();
        if sel.is_empty() {
            return Ok(());
        }
        sel.sort();
        for k in sel.into_iter().rev() {
            w.new.remove(k);
        }
        w.selected.clear();
        self.adj_multi_fill(w)
    }

    /// Update: the selected new adjustments take the boxes' values. Returns the message 24.3 shows, if any.
    pub fn adj_multi_update(&mut self, w: &mut AdjMulti) -> Result<Option<String>> {
        let sel = w.selected_adjs();
        if sel.is_empty() {
            return Ok(None);
        }
        let mut skipped = false;
        let date = parse_short_date(&w.date).unwrap_or(cd_model::table::MIN_DATE);
        for k in sel {
            let a = w.new[k].clone();
            let g = if a.proc_num > 0 { w.group(a.proc_num).cloned() } else { None };
            let mut related = vec![];
            let mut proc = None;
            match &g {
                None => {
                    if w.amt_type != AmtType::Fixed {
                        continue;
                    }
                }
                Some(g) => {
                    proc = g.proc.clone();
                    let idx = g.adjs.iter().position(|x| *x == k).unwrap_or(0);
                    for j in (0..idx).rev() {
                        related.push(w.new[g.adjs[j]].adj_amt);
                    }
                }
            }
            if !self.adj_create_ok(date)? && a.adj_amt != 0.0 {
                skipped = true;
                continue;
            }
            let updated = w.from_ui(Some(a), proc.as_ref(), &related);
            w.new[k] = updated;
        }
        self.adj_multi_fill(w)?;
        Ok(skipped.then(|| "Adjustment amount has to be 0.00 due to security permission.".to_string()))
    }

    /// Security.IsAuthorized(AdjustmentCreate, date, suppress).
    fn adj_create_ok(&mut self, date: NaiveDate) -> Result<bool> {
        Ok(self.require_dated(EnumPermType::AdjustmentCreate, date, 0, -1.0).is_ok())
    }

    /// Save (butSave_Click). `answers` carries the answers to the questions asked so far (overpaid add, negative save).
    pub fn adj_multi_save(&mut self, w: &mut AdjMulti, overpaid_ok: Option<bool>, negative_ok: Option<bool>) -> Result<MultiResult> {
        if w.new.is_empty() {
            match self.adj_multi_add(w, overpaid_ok)? {
                MultiResult::Done => {}
                ask => return Ok(ask),
            }
            // AddAdjustments returned true even when nothing qualified; 24.3 goes on with whatever was added.
        }
        let mode: i64 = self.db.pref("AdjustmentBlockNegativeExceedingPatPortion")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if mode != ALLOW {
            let groups = self.adj_multi_groups(w)?;
            let mut count = 0;
            for g in groups.iter().filter(|g| g.proc.is_some()) {
                if g.adjs.iter().all(|&k| w.new[k].adj_num != 0) {
                    continue;
                }
                let sum: f64 = g.adjs.iter().map(|&k| w.new[k].adj_amt).sum();
                if g.amount_end + sum < 0.0 {
                    count += 1;
                }
            }
            if count > 0 {
                if mode == WARN && negative_ok != Some(true) {
                    if negative_ok.is_none() {
                        return Ok(MultiResult::Ask(MultiAsk::NegativeSave(format!("There are {count} procedure(s) with negative amounts. Proceed?"))));
                    }
                    return Ok(MultiResult::Stopped);
                }
                if mode == BLOCK {
                    return Ok(MultiResult::Ask(MultiAsk::Message(format!("{count} procedure(s) cannot have their adjustments updated due to negative remaining values. Please fix to save"))));
                }
            }
        }
        let date = parse_short_date(&w.date).unwrap_or(cd_model::table::MIN_DATE);
        let mut limited = !self.adj_create_ok(date)?;
        for a in w.new.clone() {
            if !self.adj_create_ok(a.adj_date)? {
                limited = true;
            }
        }
        if limited && w.new.iter().any(|a| a.adj_amt != 0.0) {
            return Ok(MultiResult::Ask(MultiAsk::Message("Amount has to be 0.00 due to security permission.".into())));
        }
        let mut amounts = vec![];
        for a in w.new.iter_mut() {
            a.sec_user_num_entry = self.user.user_num;
            self.db.insert(a)?;
            amounts.push(currency(a.adj_amt));
        }
        if !amounts.is_empty() {
            let user = self.user.clone();
            let text = format!("Adjustment(s) created from Add Multiple Adjustments window: {}", amounts.join(","));
            security_log::write(&mut self.db, &user, EnumPermType::AdjustmentCreate, w.pat.pat_num, &text, 0)?;
        }
        let mut sig = Signalod { i_type: InvalidType::BillingList, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(MultiResult::Done)
    }

    /// Clicking a row: the note box shows the first selected adjustment's note.
    pub fn adj_multi_note_from_selection(&self, w: &mut AdjMulti) {
        if let Some(&k) = w.selected_adjs().first() {
            w.note = w.new[k].adj_note.clone();
        }
    }
}
