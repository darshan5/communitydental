//! The Income Transfer Manager and 24.3's income transfer logic (PaymentEdit.TryCreateIncomeTransfer and
//! GetIncomeTransferDataFIFO): the family's charges and every payment split as account entries, explicit linking,
//! then transfers bucket by bucket (pat/prov/clinic down to nothing) and whatever is left to unearned.
use crate::payment::{explicitly_link, split_link_order, PayEntry, PayKind};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;
use std::cmp::Ordering;

const EPS: f64 = 0.0000001;

fn gt0(x: f64) -> bool {
    x > EPS
}
fn lt0(x: f64) -> bool {
    x < -EPS
}
fn is0(x: f64) -> bool {
    x.abs() <= EPS
}
/// Decimal arithmetic as 24.3 keeps it: money values without binary noise.
fn d(x: f64) -> f64 {
    (x * 1e9).round() / 1e9
}

/// What an account entry stands for.
#[derive(Clone, Debug)]
pub enum AeKind {
    Proc { fee: f64, code_num: i64, surf: String, tooth: String, tp: bool },
    Adj { adj_type: i64 },
    /// A payment plan charge (FauxAccountEntry).
    Faux { guarantor: i64, is_adjustment: bool, interest: f64, principal: f64, is_offset: bool },
    /// A payment split; `split` is its Tag (a placeholder holding only the unearned type for combined entries).
    Split { split: PaySplit },
}

/// AccountEntry as the income transfer works with it.
#[derive(Clone, Debug)]
pub struct Ae {
    pub kind: AeKind,
    pub date: NaiveDate,
    pub pri_key: i64,
    pub pat_num: i64,
    pub prov_num: i64,
    pub clinic_num: i64,
    pub proc_num: i64,
    pub adj_num: i64,
    pub pay_plan_num: i64,
    pub pay_plan_charge_num: i64,
    pub debit_type: PayPlanDebitTypes,
    pub unearned_type: i64,
    pub amount_original: f64,
    pub amount_end: f64,
    pub income_amt: f64,
    pub error: String,
    pub warning: String,
}

impl Ae {
    fn is_proc(&self) -> bool {
        matches!(self.kind, AeKind::Proc { .. })
    }
    fn is_adj(&self) -> bool {
        matches!(self.kind, AeKind::Adj { .. })
    }
    fn is_faux(&self) -> bool {
        matches!(self.kind, AeKind::Faux { .. })
    }
    fn is_split(&self) -> bool {
        matches!(self.kind, AeKind::Split { .. })
    }
    fn tag_split(&self) -> Option<&PaySplit> {
        match &self.kind {
            AeKind::Split { split } => Some(split),
            _ => None,
        }
    }
    /// IsUnearned.
    pub fn is_unearned(&self) -> bool {
        self.is_split() && self.unearned_type > 0
    }
    /// IsUnallocated (from the Tag's own fields).
    pub fn is_unallocated(&self) -> bool {
        self.tag_split().is_some_and(|s| s.proc_num == 0 && s.adj_num == 0 && s.pay_plan_num == 0 && s.pay_plan_charge_num == 0 && s.unearned_type == 0)
    }
    /// IsPaySplitAttachedToProd.
    fn attached_to_prod(&self) -> bool {
        self.tag_split().is_some_and(|s| s.proc_num > 0 || s.adj_num > 0)
    }
    fn faux_is_adjustment(&self) -> bool {
        matches!(self.kind, AeKind::Faux { is_adjustment: true, .. })
    }

    /// AccountEntry(PaySplit).
    fn from_split(s: &PaySplit) -> Ae {
        Ae {
            kind: AeKind::Split { split: s.clone() },
            date: s.date_pay,
            pri_key: s.split_num,
            pat_num: s.pat_num,
            prov_num: s.prov_num,
            clinic_num: s.clinic_num,
            proc_num: s.proc_num,
            adj_num: s.adj_num,
            pay_plan_num: s.pay_plan_num,
            pay_plan_charge_num: s.pay_plan_charge_num,
            debit_type: s.pay_plan_debit_type,
            unearned_type: s.unearned_type,
            amount_original: d(-s.split_amt),
            amount_end: d(-s.split_amt),
            income_amt: 0.0,
            error: String::new(),
            warning: String::new(),
        }
    }

    fn from_pay_entry(e: &PayEntry) -> Ae {
        let kind = match &e.kind {
            PayKind::Proc(p) => AeKind::Proc { fee: p.proc_fee, code_num: p.code_num, surf: p.surf.clone(), tooth: p.tooth_num.clone(), tp: p.proc_status == ProcStat::TP },
            PayKind::Adj(a) => AeKind::Adj { adj_type: a.adj_type },
            PayKind::Faux(f) => AeKind::Faux { guarantor: f.guarantor, is_adjustment: f.is_adjustment, interest: f.interest, principal: f.principal, is_offset: f.is_offset },
        };
        Ae {
            kind,
            date: e.date,
            pri_key: e.pri_key,
            pat_num: e.pat_num,
            prov_num: e.prov_num,
            clinic_num: e.clinic_num,
            proc_num: e.proc_num,
            adj_num: e.adj_num,
            pay_plan_num: e.pay_plan_num,
            pay_plan_charge_num: e.pay_plan_charge_num,
            debit_type: e.pay_plan_debit_type,
            unearned_type: 0,
            amount_original: d(e.amount_original),
            amount_end: d(e.amount_end),
            income_amt: d(e.income_amt),
            error: String::new(),
            warning: e.warning.clone(),
        }
    }
}

/// IncomeTransferData.
#[derive(Clone, Debug, Default)]
pub struct TransferData {
    pub splits: Vec<PaySplit>,
    pub errors: String,
    pub warnings: String,
    pub has_invalid_splits: bool,
    pub has_invalid_neg_prod: bool,
}

impl TransferData {
    fn err(&mut self, line: &str) {
        self.errors.push_str(line);
        self.errors.push_str("\r\n");
    }
}

/// The settings the transfer reads.
#[derive(Clone, Debug)]
struct Cfg {
    use_guar: bool,
    prepay_prov: bool,
    prepay_type: i64,
    neg_as_income: bool,
}

/// One item before sorting: an entry or one of the family's splits (by index, with its date).
enum Item {
    Entry(PayEntry),
    Split(usize, NaiveDate),
}

/// What AccountEntrySort looks at: date, procedure, adjustment, and a payment plan charge's interest and principal.
fn item_view(it: &Item) -> (NaiveDate, bool, bool, Option<(f64, f64)>) {
    match it {
        Item::Entry(e) => (e.date, matches!(e.kind, PayKind::Proc(_)), matches!(e.kind, PayKind::Adj(_)), e.faux().map(|f| (f.interest, f.principal))),
        Item::Split(_, date) => (*date, false, false, None),
    }
}

fn item_sort(a: &Item, b: &Item) -> Ordering {
    let (xd, xp, xa, xf) = item_view(a);
    let (yd, yp, ya, yf) = item_view(b);
    if xd == yd {
        if xp && !yp {
            return Ordering::Less;
        }
        if !xp && yp {
            return Ordering::Greater;
        }
        if xa && !ya {
            return Ordering::Less;
        }
        if !xa && ya {
            return Ordering::Greater;
        }
        if let (Some((ai, ap)), Some((bi, bp))) = (xf, yf) {
            if gt0(ai) && bi.abs() <= EPS {
                return Ordering::Less;
            }
            if ai.abs() <= EPS && gt0(bi) {
                return Ordering::Greater;
            }
            if gt0(ai) && gt0(bi) {
                return ai.partial_cmp(&bi).unwrap_or(Ordering::Equal);
            }
            return ap.partial_cmp(&bp).unwrap_or(Ordering::Equal);
        }
    }
    xd.cmp(&yd)
}

/// Groups in order of first appearance (LINQ GroupBy).
fn group<K: PartialEq + Clone>(items: impl Iterator<Item = (usize, K)>) -> Vec<Vec<usize>> {
    let mut keys: Vec<K> = vec![];
    let mut out: Vec<Vec<usize>> = vec![];
    for (i, k) in items {
        match keys.iter().position(|x| *x == k) {
            Some(p) => out[p].push(i),
            None => {
                keys.push(k);
                out.push(vec![i]);
            }
        }
    }
    out
}

/// The income transfer's balancing layers, ProvPatClinic first (Unearned is handled on its own).
const LAYERS: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

fn buckets(all: &[Ae], idx: &[usize], layer: u8) -> Vec<Vec<usize>> {
    let key = |e: &Ae| -> (i64, i64, i64) {
        match layer {
            0 => (e.prov_num, e.pat_num, e.clinic_num),
            1 => (e.prov_num, e.pat_num, 0),
            2 => (e.prov_num, e.clinic_num, 0),
            3 => (e.pat_num, e.clinic_num, 0),
            4 => (e.prov_num, 0, 0),
            5 => (e.pat_num, 0, 0),
            6 => (e.clinic_num, 0, 0),
            _ => (0, 0, 0),
        }
    };
    if layer == 7 {
        return vec![idx.to_vec()];
    }
    group(idx.iter().map(|&i| (i, key(&all[i]))))
}

/// BalanceAccountEntries: positive entries take from negative ones in order.
fn balance(all: &mut [Ae], idx: &[usize]) {
    let pos: Vec<usize> = idx.iter().copied().filter(|&i| gt0(all[i].amount_end)).collect();
    let neg: Vec<usize> = idx.iter().copied().filter(|&i| lt0(all[i].amount_end)).collect();
    for &p in &pos {
        if !gt0(all[p].amount_end) {
            continue;
        }
        for &n in &neg {
            if !gt0(all[p].amount_end) {
                break;
            }
            if !lt0(all[n].amount_end) {
                continue;
            }
            let amt = all[p].amount_end.abs().min(all[n].amount_end.abs());
            all[p].amount_end = d(all[p].amount_end - amt);
            all[n].amount_end = d(all[n].amount_end + amt);
        }
    }
}

/// CreatePaySplitHelper.
fn split_helper(e: &Ae, amt: f64, date: NaiveDate, unearned_type: i64, cfg: &Cfg) -> PaySplit {
    let (proc_num, adj_num) = match e.kind {
        AeKind::Adj { .. } => (0, e.adj_num),
        AeKind::Proc { .. } => (e.proc_num, 0),
        _ if e.debit_type == PayPlanDebitTypes::Interest => (0, 0),
        _ => (e.proc_num, e.adj_num),
    };
    let pat_num = match e.kind {
        AeKind::Faux { guarantor, .. } if cfg.use_guar => guarantor,
        _ => e.pat_num,
    };
    PaySplit {
        adj_num,
        proc_num,
        clinic_num: e.clinic_num,
        date_pay: date,
        pat_num,
        pay_plan_charge_num: e.pay_plan_charge_num,
        pay_plan_debit_type: e.debit_type,
        pay_plan_num: e.pay_plan_num,
        prov_num: e.prov_num,
        split_amt: amt,
        unearned_type,
        ..Default::default()
    }
}

/// CreateUnearnedTransfer(splitAmount, ...): the offsetting split and the split to unearned.
#[allow(clippy::too_many_arguments)]
fn unearned_transfer(amt: f64, pat: i64, prov: i64, clinic: i64, proc_num: i64, adj_num: i64, unearned_type: i64, pay_plan_num: i64, date: NaiveDate, debit_type: PayPlanDebitTypes, cfg: &Cfg) -> (PaySplit, PaySplit) {
    let offset_type = if pay_plan_num > 0 { unearned_type } else { 0 };
    let offset = PaySplit {
        adj_num,
        clinic_num: clinic,
        date_pay: date,
        pat_num: pat,
        pay_plan_charge_num: 0,
        pay_plan_debit_type: debit_type,
        pay_plan_num,
        proc_num,
        prov_num: prov,
        split_amt: d(amt),
        unearned_type: offset_type,
        ..Default::default()
    };
    let unearned = PaySplit {
        clinic_num: clinic,
        date_pay: date,
        pat_num: pat,
        prov_num: if cfg.prepay_prov { prov } else { 0 },
        split_amt: d(-amt),
        unearned_type: if unearned_type == 0 { cfg.prepay_type } else { unearned_type },
        ..Default::default()
    };
    (offset, unearned)
}

/// CreateUnearnedTransfer(accountEntry): its whole AmountEnd to unearned.
fn unearned_transfer_entry(e: &Ae, date: NaiveDate, cfg: &Cfg) -> (PaySplit, PaySplit) {
    let unearned_type = e.tag_split().map_or(0, |s| s.unearned_type);
    let offset_type = if e.pay_plan_num > 0 { unearned_type } else { 0 };
    let offset = split_helper(e, e.amount_end, date, offset_type, cfg);
    let unearned = PaySplit {
        clinic_num: offset.clinic_num,
        date_pay: date,
        pat_num: offset.pat_num,
        prov_num: if cfg.prepay_prov { offset.prov_num } else { 0 },
        split_amt: d(-offset.split_amt),
        unearned_type: if unearned_type == 0 { cfg.prepay_type } else { unearned_type },
        ..Default::default()
    };
    (offset, unearned)
}

/// The transfer state: every account entry (shared by the lists that refer to them by index) and the result.
struct Tx<'a> {
    all: Vec<Ae>,
    out: TransferData,
    date: NaiveDate,
    cfg: &'a Cfg,
    /// Names for the negative production messages (patient, provider and clinic abbreviations, procedure text).
    names: &'a Names,
}

/// What the error messages show.
#[derive(Default)]
struct Names {
    pats: Vec<(i64, String)>,
    provs: Vec<(i64, String)>,
    clinics: Vec<(i64, String)>,
    adj_types: Vec<(i64, String)>,
    codes: Vec<ProcedureCode>,
}

/// Procedures.ConvertProcToString(forAccount): the surface or area without the tooth, then the layman term or description.
fn proc_text(codes: &[ProcedureCode], code_num: i64, surf: &str) -> String {
    let c = codes.iter().find(|c| c.code_num == code_num).cloned().unwrap_or_default();
    let mut line = match c.treat_area {
        TreatmentArea::Surf => surf.to_string(),
        TreatmentArea::Quad | TreatmentArea::Arch => format!("{surf}-"),
        TreatmentArea::Sextant => format!("S{surf}-"),
        _ => String::new(),
    };
    line += &format!(" {}", if c.layman_term.is_empty() { c.descript } else { c.layman_term });
    line
}

fn lookup(v: &[(i64, String)], k: i64) -> String {
    v.iter().find(|(n, _)| *n == k).map(|(_, s)| s.clone()).unwrap_or_default()
}

impl Tx<'_> {
    /// Adds the offsetting split's entry (no value) and the unearned split's entry; returns the unearned entry's index.
    fn push_pair(&mut self, off: PaySplit, un: PaySplit, process: &mut Vec<usize>) -> usize {
        self.out.splits.push(off.clone());
        self.out.splits.push(un.clone());
        let mut eo = Ae::from_split(&off);
        eo.amount_end = 0.0;
        let eu = Ae::from_split(&un);
        self.all.push(eo);
        let io = self.all.len() - 1;
        self.all.push(eu);
        let iu = self.all.len() - 1;
        process.push(io);
        process.push(iu);
        iu
    }

    /// CreateTransferHelper.
    fn transfer(&mut self, p: usize, n: usize) {
        if let AeKind::Proc { fee, .. } = self.all[n].kind {
            if fee < -EPS {
                return;
            }
        }
        let amt = self.all[p].amount_end.abs().min(self.all[n].amount_end.abs());
        if is0(amt) {
            return;
        }
        let ps = split_helper(&self.all[p], amt, self.date, self.all[p].unearned_type, self.cfg);
        let ns = split_helper(&self.all[n], -amt, self.date, self.all[n].unearned_type, self.cfg);
        if !self.cfg.prepay_prov && ps.unearned_type != 0 && ps.prov_num != 0 {
            self.out.has_invalid_splits = true;
            return;
        }
        self.out.splits.push(ps);
        self.out.splits.push(ns);
        self.all[p].amount_end = d(self.all[p].amount_end - amt);
        self.all[n].amount_end = d(self.all[n].amount_end + amt);
    }

    /// TransferLoopHelper over one bucket.
    fn loop_bucket(&mut self, b: &[usize]) {
        let pos: Vec<usize> = b.iter().copied().filter(|&i| gt0(self.all[i].amount_end)).collect();
        let neg: Vec<usize> = b.iter().copied().filter(|&i| lt0(self.all[i].amount_end)).collect();
        for &p in &pos {
            if !gt0(self.all[p].amount_end) {
                continue;
            }
            for &n in &neg {
                if !gt0(self.all[p].amount_end) {
                    break;
                }
                if !lt0(self.all[n].amount_end) {
                    continue;
                }
                if self.all[p].attached_to_prod() && self.all[n].attached_to_prod() {
                    continue;
                }
                self.transfer(p, n);
            }
        }
    }

    /// GetTransferableIncomeAmount.
    fn transferable_income(&mut self, offset: f64, list: &[usize]) -> f64 {
        let neg: Vec<usize> = list.iter().copied().filter(|&i| lt0(self.all[i].amount_end)).collect();
        let mut total = 0.0;
        let cands: Vec<usize> = neg.into_iter().filter(|&i| gt0(self.all[i].income_amt)).collect();
        for i in cands {
            if (offset - total).abs() <= EPS {
                break;
            }
            let t = self.all[i].amount_end.abs().min(self.all[i].income_amt.abs());
            self.all[i].income_amt = d(self.all[i].income_amt - t);
            total = d(total - t);
            self.all[i].amount_end = d(self.all[i].amount_end + t);
        }
        if (offset - total).abs() > EPS {
            self.out.has_invalid_neg_prod = true;
            for &i in list {
                if !lt0(self.all[i].amount_end) {
                    continue;
                }
                let e = &self.all[i];
                let type_name = match e.kind {
                    AeKind::Proc { .. } => "Procedure",
                    AeKind::Adj { .. } => "Adjustment",
                    AeKind::Faux { .. } => "FauxAccountEntry",
                    AeKind::Split { .. } => "PaySplit",
                };
                let mut desc = format!("{}  {}", crate::format::short_date(e.date), type_name);
                match &e.kind {
                    AeKind::Adj { adj_type } => desc += &format!(": '{}'", lookup(&self.names.adj_types, *adj_type)),
                    AeKind::Proc { code_num, surf, .. } => desc += &format!(": '{}'", proc_text(&self.names.codes, *code_num, surf)),
                    _ => {}
                }
                desc += &format!("  {}\r\n  Patient: '{}'", crate::format::currency(e.amount_original), lookup(&self.names.pats, e.pat_num));
                if e.prov_num > 0 {
                    desc += &format!("\r\n  Provider: {}", lookup(&self.names.provs, e.prov_num));
                }
                if e.clinic_num > 0 {
                    desc += &format!("\r\n  Clinic: {}", lookup(&self.names.clinics, e.clinic_num));
                }
                self.all[i].error.push_str(&desc);
                self.all[i].error.push_str("\r\n");
            }
        }
        total
    }

    /// PreprocessProvPatClinicBuckets.
    fn preprocess(&mut self, bks: &[Vec<usize>], process: &mut Vec<usize>) {
        for b in bks {
            let mut unalloc: Vec<usize> = vec![];
            let mut unearned: Vec<usize> = vec![];
            let non_plan: Vec<usize> = b.iter().copied().filter(|&i| self.all[i].pay_plan_num == 0 && !self.all[i].is_faux()).collect();
            let plan: Vec<usize> = b.iter().copied().filter(|&i| self.all[i].pay_plan_num > 0).collect();
            let by_proc = group(non_plan.iter().map(|&i| (i, self.all[i].proc_num)));
            for g in by_proc {
                let proc_num = self.all[g[0]].proc_num;
                if proc_num == 0 {
                    unalloc = g.iter().copied().filter(|&i| self.all[i].is_unallocated()).collect();
                    unearned = g.iter().copied().filter(|&i| self.all[i].is_unearned()).collect();
                    continue;
                }
                if let Some(iu) = self.preprocess_group(&g, proc_num, 0, process) {
                    unearned.push(iu);
                }
            }
            let by_adj = group(non_plan.iter().map(|&i| (i, self.all[i].adj_num)));
            for g in by_adj {
                let adj_num = self.all[g[0]].adj_num;
                if adj_num == 0 {
                    continue;
                }
                if let Some(iu) = self.preprocess_group(&g, 0, adj_num, process) {
                    unearned.push(iu);
                }
            }
            for g in group(plan.iter().map(|&i| (i, self.all[i].pay_plan_num))) {
                let plan_num = self.all[g[0]].pay_plan_num;
                if plan_num == 0 {
                    continue;
                }
                let g: Vec<usize> = g.into_iter().filter(|&i| !self.all[i].faux_is_adjustment()).collect();
                if g.is_empty() {
                    continue;
                }
                let total: f64 = g.iter().map(|&i| self.all[i].amount_end).sum();
                if is0(total) {
                    g.iter().for_each(|&i| self.all[i].amount_end = 0.0);
                    continue;
                }
                if gt0(total) {
                    continue;
                }
                let (clinic, pat, prov) = (self.all[g[0]].clinic_num, self.all[g[0]].pat_num, self.all[g[0]].prov_num);
                balance(&mut self.all, &g);
                for sub in group(g.iter().map(|&i| (i, (self.all[i].unearned_type, self.all[i].debit_type)))) {
                    let (ut, dt) = (self.all[sub[0]].unearned_type, self.all[sub[0]].debit_type);
                    let offset: f64 = d(sub.iter().map(|&i| self.all[i].amount_end).sum());
                    if !lt0(offset) {
                        continue;
                    }
                    let (off, un) = unearned_transfer(offset, pat, prov, clinic, 0, 0, ut, plan_num, self.date, dt, self.cfg);
                    for i in sub.iter().copied().filter(|&i| lt0(self.all[i].amount_end)).collect::<Vec<_>>() {
                        self.all[i].amount_end = 0.0;
                    }
                    let iu = self.push_pair(off, un, process);
                    unearned.push(iu);
                }
            }
            if unalloc.len() > 1 {
                balance(&mut self.all, &unalloc);
            }
            if unearned.len() > 1 {
                balance(&mut self.all, &unearned);
            }
        }
    }

    /// The procedure or adjustment part of PreprocessProvPatClinicBuckets: an over-allocated group's excess to unearned.
    fn preprocess_group(&mut self, g: &[usize], proc_num: i64, adj_num: i64, process: &mut Vec<usize>) -> Option<usize> {
        let total: f64 = g.iter().map(|&i| self.all[i].amount_end).sum();
        if is0(total) {
            g.iter().for_each(|&i| self.all[i].amount_end = 0.0);
            return None;
        }
        if gt0(total) {
            return None;
        }
        let (clinic, pat, prov) = (self.all[g[0]].clinic_num, self.all[g[0]].pat_num, self.all[g[0]].prov_num);
        balance(&mut self.all, g);
        let mut offset: f64 = d(g.iter().map(|&i| self.all[i].amount_end).sum());
        if !self.cfg.neg_as_income {
            offset = self.transferable_income(offset, g);
        }
        let (off, un) = unearned_transfer(offset, pat, prov, clinic, proc_num, adj_num, 0, 0, self.date, PayPlanDebitTypes::Unknown, self.cfg);
        for i in g.iter().copied().filter(|&i| lt0(self.all[i].amount_end)).collect::<Vec<_>>() {
            self.all[i].amount_end = 0.0;
        }
        Some(self.push_pair(off, un, process))
    }

    /// TransferForLayer.
    fn layer(&mut self, layer: u8, process: &mut Vec<usize>) {
        let bks = buckets(&self.all, process, layer);
        if layer == 0 {
            self.preprocess(&bks, process);
        }
        for b in &bks {
            self.loop_bucket(b);
        }
    }

    fn layers(&mut self, process: &mut Vec<usize>) {
        for l in LAYERS {
            self.layer(l, process);
        }
    }

    fn outside_unearned(&self, include_unallocated: bool) -> Vec<usize> {
        (0..self.all.len())
            .filter(|&i| {
                let e = &self.all[i];
                e.is_split() && e.pay_plan_num == 0 && (e.is_unearned() || (include_unallocated && e.is_unallocated())) && lt0(e.amount_end)
            })
            .collect()
    }

    /// PreprocessPayPlanSplits.
    fn preprocess_plan_splits(&mut self) {
        let mut process: Vec<usize> = vec![];
        let list: Vec<usize> = (0..self.all.len()).filter(|&i| self.all[i].pay_plan_num > 0 && self.all[i].is_unearned()).collect();
        for g in group(list.iter().map(|&i| {
            let e = &self.all[i];
            (i, (e.pay_plan_num, e.pat_num, e.prov_num, e.clinic_num, e.proc_num, e.adj_num, e.unearned_type))
        })) {
            let offset: f64 = d(g.iter().map(|&i| self.all[i].amount_end).sum());
            if offset >= -EPS {
                continue;
            }
            let f = self.all[g[0]].clone();
            let (off, un) = unearned_transfer(offset, f.pat_num, f.prov_num, f.clinic_num, f.proc_num, f.adj_num, f.unearned_type, f.pay_plan_num, self.date, PayPlanDebitTypes::Unknown, self.cfg);
            g.iter().for_each(|&i| self.all[i].amount_end = 0.0);
            self.push_pair(off, un, &mut process);
        }
        let list: Vec<usize> = (0..self.all.len()).filter(|&i| self.all[i].pay_plan_num > 0 && self.all[i].is_split()).collect();
        for g in group(list.iter().map(|&i| {
            let e = &self.all[i];
            (i, (e.pay_plan_num, e.pat_num, e.prov_num, e.clinic_num, e.proc_num, e.adj_num, e.unearned_type, e.debit_type))
        })) {
            let offset: f64 = d(g.iter().map(|&i| self.all[i].amount_end).sum());
            if is0(offset) {
                continue;
            }
            let f = self.all[g[0]].clone();
            let (off, un) = unearned_transfer(offset, f.pat_num, f.prov_num, f.clinic_num, f.proc_num, f.adj_num, f.unearned_type, f.pay_plan_num, self.date, f.debit_type, self.cfg);
            g.iter().for_each(|&i| self.all[i].amount_end = 0.0);
            self.push_pair(off, un, &mut process);
        }
    }

    /// TryCreateIncomeTransfer after its payment plan checks.
    fn run(&mut self) {
        // AccountEntrySort over the whole list.
        let mut order: Vec<usize> = (0..self.all.len()).collect();
        crate::dotnet_sort::sort_by(&mut order, |&a, &b| ae_sort(&self.all[a], &self.all[b]));
        self.all = order.iter().map(|&i| self.all[i].clone()).collect();
        self.preprocess_plan_splits();
        // Unearned and unallocated balance among themselves first.
        let mut ul: Vec<usize> = (0..self.all.len()).filter(|&i| self.all[i].is_unearned() || self.all[i].is_unallocated()).collect();
        for l in LAYERS {
            self.layer(l, &mut ul);
        }
        // Payment plans: within each plan, with unearned outside the plan available to them; twice, then again after
        // the other entries.
        let mut plans: Vec<(i64, Vec<usize>)> = vec![];
        for i in 0..self.all.len() {
            let pn = self.all[i].pay_plan_num;
            if pn == 0 {
                continue;
            }
            match plans.iter_mut().find(|(k, _)| *k == pn) {
                Some((_, v)) => v.push(i),
                None => plans.push((pn, vec![i])),
            }
        }
        for _ in 0..2 {
            for k in 0..plans.len() {
                let extra = self.outside_unearned(false);
                plans[k].1.extend(extra);
                let mut list = std::mem::take(&mut plans[k].1);
                self.layers(&mut list);
                plans[k].1 = list;
            }
        }
        for l in LAYERS {
            let mut list: Vec<usize> = (0..self.all.len()).filter(|&i| self.all[i].pay_plan_num == 0 || (self.all[i].is_split() && lt0(self.all[i].amount_end))).collect();
            self.layer(l, &mut list);
        }
        for k in 0..plans.len() {
            let extra = self.outside_unearned(true);
            plans[k].1.extend(extra);
            let mut list = std::mem::take(&mut plans[k].1);
            self.layers(&mut list);
            plans[k].1 = list;
        }
        // Unearned: excess production, then remaining income, to unearned with the same pat/prov/clinic.
        let negs: Vec<usize> = (0..self.all.len()).filter(|&i| (self.all[i].is_proc() || self.all[i].is_adj()) && lt0(self.all[i].amount_end)).collect();
        for i in negs {
            if let AeKind::Proc { fee, .. } = self.all[i].kind {
                if fee < -EPS {
                    continue;
                }
            }
            // CreateUnearnedTransfer(accountEntry) only goes into the entry's own collection: 24.3 suggests nothing here.
            self.all[i].amount_end = d(self.all[i].amount_end + self.all[i].amount_end.abs());
        }
        let remaining: Vec<usize> = (0..self.all.len()).filter(|&i| self.all[i].is_split() && !self.all[i].is_unearned() && !is0(self.all[i].amount_end)).collect();
        let adj_inc: Vec<usize> = remaining.iter().copied().filter(|&i| self.all[i].tag_split().is_some_and(|s| s.adj_num > 0)).collect();
        for b in buckets(&self.all, &adj_inc, 0) {
            for g in group(b.iter().map(|&i| (i, self.all[i].adj_num))) {
                let sum: f64 = d(g.iter().map(|&i| self.all[i].amount_end).sum());
                if is0(sum) {
                    continue;
                }
                let f = self.all[g[0]].clone();
                let (off, un) = unearned_transfer(sum, f.pat_num, f.prov_num, f.clinic_num, 0, f.adj_num, 0, f.pay_plan_num, self.date, PayPlanDebitTypes::Unknown, self.cfg);
                self.out.splits.push(off);
                self.out.splits.push(un);
                g.iter().for_each(|&i| self.all[i].amount_end = 0.0);
            }
        }
        let proc_inc: Vec<usize> = remaining.iter().copied().filter(|&i| self.all[i].tag_split().is_some_and(|s| s.proc_num > 0)).collect();
        for b in buckets(&self.all, &proc_inc, 0) {
            for g in group(b.iter().map(|&i| (i, self.all[i].proc_num))) {
                let sum: f64 = d(g.iter().map(|&i| self.all[i].amount_end).sum());
                if is0(sum) {
                    continue;
                }
                let f = self.all[g[0]].clone();
                let (off, un) = unearned_transfer(sum, f.pat_num, f.prov_num, f.clinic_num, f.proc_num, 0, 0, f.pay_plan_num, self.date, PayPlanDebitTypes::Unknown, self.cfg);
                self.out.splits.push(off);
                self.out.splits.push(un);
                g.iter().for_each(|&i| self.all[i].amount_end = 0.0);
            }
        }
        let unalloc: Vec<usize> = (0..self.all.len()).filter(|&i| self.all[i].is_unallocated()).collect();
        for b in buckets(&self.all, &unalloc, 0) {
            let sum: f64 = d(b.iter().map(|&i| self.all[i].amount_end).sum());
            if is0(sum) {
                continue;
            }
            let f = self.all[b[0]].clone();
            let (off, un) = unearned_transfer(sum, f.pat_num, f.prov_num, f.clinic_num, 0, 0, 0, f.pay_plan_num, self.date, PayPlanDebitTypes::Unknown, self.cfg);
            self.out.splits.push(off);
            self.out.splits.push(un);
            b.iter().for_each(|&i| self.all[i].amount_end = 0.0);
        }
        if self.out.has_invalid_neg_prod {
            self.out.err("Negative production needs to be manually allocated before making an income transfer:");
        }
        let errs: Vec<String> = self.all.iter().filter(|e| !e.error.is_empty()).map(|e| e.error.trim().to_string()).collect();
        for e in errs {
            self.out.err(&e);
        }
        for e in self.all.iter().filter(|e| !e.warning.is_empty()) {
            self.out.warnings.push_str(e.warning.trim());
            self.out.warnings.push_str("\r\n");
        }
    }
}

/// AccountEntrySort: by date; on the same day procedures, then adjustments, then the rest (payment plan charges by
/// interest, then principal).
fn ae_sort(x: &Ae, y: &Ae) -> Ordering {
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
        if let (AeKind::Faux { interest: ai, principal: ap, .. }, AeKind::Faux { interest: bi, principal: bp, .. }) = (&x.kind, &y.kind) {
            if gt0(*ai) && bi.abs() <= EPS {
                return Ordering::Less;
            }
            if ai.abs() <= EPS && gt0(*bi) {
                return Ordering::Greater;
            }
            if gt0(*ai) && gt0(*bi) {
                return ai.partial_cmp(bi).unwrap_or(Ordering::Equal);
            }
            return ap.partial_cmp(bp).unwrap_or(Ordering::Equal);
        }
    }
    x.date.cmp(&y.date)
}

/// ExplicitlyLinkPositiveNegativeEntries.
fn link_pos_neg(all: &mut [Ae], pos: &[usize], neg: &[usize]) {
    for &p in pos {
        for &n in neg {
            if all[p].amount_end <= EPS {
                continue;
            }
            if all[p].prov_num != all[n].prov_num || all[p].pat_num != all[n].pat_num || all[p].clinic_num != all[n].clinic_num || all[p].unearned_type != all[n].unearned_type {
                continue;
            }
            let amt = all[p].amount_end.abs().min(all[n].amount_end.abs());
            all[p].amount_end = d(all[p].amount_end - amt);
            all[n].amount_end = d(all[n].amount_end + amt);
        }
    }
}

/// One line of the manager's imbalance grid.
#[derive(Clone, Debug)]
pub struct ImbalanceRow {
    pub prov: String,
    pub patient: String,
    pub clinic: String,
    pub kind: String,
    pub charges: f64,
    pub credits: f64,
    pub balance: f64,
    /// A group's first line (bold with the breakdown).
    pub is_group: bool,
}

/// One payment in the manager's transfer grid.
#[derive(Clone, Debug)]
pub struct TransferRow {
    pub pay_num: i64,
    pub date: NaiveDate,
    pub clinic: String,
    pub paid_by: String,
}

/// The Income Transfer Manager.
#[derive(Clone, Debug)]
pub struct TransferManager {
    pub pat_num: i64,
    pub family: Vec<i64>,
    pub as_of: NaiveDate,
    pub show_breakdown: bool,
    pub entries: Vec<Ae>,
    pub transfers: Vec<TransferRow>,
    pub can_transfer: bool,
    pub can_fifo: bool,
    pub clinics_on: bool,
}

impl Session {
    fn transfer_cfg(&mut self) -> Result<Cfg> {
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.parse().ok()).unwrap_or(1);
        Ok(Cfg {
            use_guar: version != 4,
            prepay_prov: self.db.pref("AllowPrepayProvider")?.as_deref() == Some("1"),
            prepay_type: self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0),
            neg_as_income: self.db.pref("IncomeTransfersTreatNegativeProductionAsIncome")?.as_deref() == Some("1"),
        })
    }

    fn transfer_names(&mut self, pats: &[i64]) -> Result<Names> {
        let mut n = Names::default();
        for &p in pats {
            if let Some(pt) = self.db.select_one::<Patient>(p)? {
                n.pats.push((p, crate::format::name_fl(&pt.l_name, &name_first(&pt), "", "")));
            }
        }
        n.provs = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        n.clinics = self.db.select::<Clinic>("", ())?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        n.adj_types = self.db.select::<Def>("WHERE Category = ?", (DefCat::AdjTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        n.codes = self.db.select::<ProcedureCode>("", ())?;
        Ok(n)
    }

    /// ConstructListCharges with isIncomeTxfr, sorted, cut at the "as of" date, and explicitly linked (with the
    /// unearned splits linked together). `combine`: ExplicitAndImplicitLinkingForConstructResults' setting of
    /// IncomeAmt and combining of the unallocated and unearned entries (the manager and the claim's transfer);
    /// without it, FIFO's plain ExplicitlyLinkCredits.
    pub fn transfer_entries(&mut self, pat_num: i64, fam: &[i64], as_of: Option<NaiveDate>, combine: bool) -> Result<Vec<Ae>> {
        self.transfer_entries_inner(pat_num, fam, as_of, combine, 0, &[])
    }

    /// The payment window in transfer mode (ConstructAndLinkChargeCredits with isIncomeTxfr): the payment's saved
    /// splits the window no longer shows are left out, and its new splits are added (after the sort) and linked first.
    pub fn transfer_entries_window(&mut self, pat_num: i64, fam: &[i64], pay_num: i64, window: &[PaySplit]) -> Result<Vec<Ae>> {
        self.transfer_entries_inner(pat_num, fam, None, true, pay_num, window)
    }

    fn transfer_entries_inner(&mut self, pat_num: i64, fam: &[i64], as_of: Option<NaiveDate>, combine: bool, pay_num: i64, window: &[PaySplit]) -> Result<Vec<Ae>> {
        let (entries, mut data) = self.transfer_charges_unsorted_with(pat_num, fam, false, pay_num, window)?;
        let hidden: Vec<i64> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|d| !d.item_value.is_empty()).map(|d| d.def_num).collect();
        let mut items: Vec<Item> = entries.into_iter().map(Item::Entry).collect();
        for i in (0..data.splits.len()).rev() {
            let s = &data.splits[i];
            if hidden.contains(&s.unearned_type) && (s.proc_num > 0 || s.pay_plan_num > 0) {
                continue;
            }
            items.push(Item::Split(i, s.date_pay));
        }
        crate::dotnet_sort::sort_by(&mut items, item_sort);
        if let Some(day) = as_of {
            items.retain(|it| item_view(it).0 <= day);
        }
        // The window's new splits, after the sort (24.3 adds them to the list afterwards).
        for s in window.iter().filter(|s| s.split_num == 0) {
            data.splits.push(s.clone());
            items.push(Item::Split(data.splits.len() - 1, s.date_pay));
        }
        // Explicit linking over the charges (the splits' own entries follow what is left of each split).
        let mut charges: Vec<PayEntry> = vec![];
        let mut slots: Vec<(bool, usize)> = vec![];
        for it in items {
            match it {
                Item::Entry(e) => {
                    slots.push((true, charges.len()));
                    charges.push(e);
                }
                Item::Split(k, _) => slots.push((false, k)),
            }
        }
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.parse().ok()).unwrap_or(1);
        let mut current = data.splits.clone();
        // FIFO hands ExplicitlyLinkCredits the splits as loaded; the construct orders parents before children.
        let order = if combine { split_link_order(&current) } else { (0..current.len()).collect() };
        let zzzfix = self.db.select::<ProcedureCode>("WHERE ProcCode = 'ZZZFIX'", ())?.first().map(|c| c.code_num);
        let offset_adjs = self.db.pref("AdjustmentsOffsetEachOther")?.as_deref() == Some("1");
        explicitly_link(&mut charges, &mut current, &order, zzzfix, offset_adjs, version != 4, false);
        let mut all: Vec<Ae> = vec![];
        for (is_entry, k) in slots {
            if is_entry {
                let mut a = Ae::from_pay_entry(&charges[k]);
                a.income_amt = if combine { d(charges[k].splits.iter().map(|s| s.split_amt).sum()) } else { 0.0 };
                all.push(a);
            } else {
                let mut a = Ae::from_split(&data.splits[k]);
                a.amount_end = d(-current[k].split_amt);
                a.income_amt = if combine { d(data.splits[k].split_amt) } else { 0.0 };
                all.push(a);
            }
        }
        // ExplicitlyLinkUnearnedTogether.
        let unearned: Vec<usize> = (0..all.len()).filter(|&i| all[i].is_unearned()).collect();
        for g in group(unearned.iter().map(|&i| (i, all[i].pay_plan_num))) {
            let pos: Vec<usize> = g.iter().copied().filter(|&i| gt0(all[i].amount_end)).collect();
            let neg: Vec<usize> = g.iter().copied().filter(|&i| lt0(all[i].amount_end)).collect();
            link_pos_neg(&mut all, &pos, &neg);
        }
        let pos: Vec<usize> = unearned.iter().copied().filter(|&i| gt0(all[i].amount_end)).collect();
        let neg: Vec<usize> = unearned.iter().copied().filter(|&i| lt0(all[i].amount_end)).collect();
        link_pos_neg(&mut all, &pos, &neg);
        if combine && all.iter().any(|e| e.pay_plan_num == 0 && (e.is_unallocated() || e.is_unearned())) {
            let pick = |e: &Ae| (e.is_unallocated() || e.is_unearned()) && e.pay_plan_num == 0 && !is0(e.amount_end);
            let taken: Vec<Ae> = all.iter().filter(|e| pick(e)).cloned().collect();
            all.retain(|e| !pick(e));
            let combined = |g: &[&Ae]| -> Ae {
                let f = g[0];
                let tag = PaySplit { unearned_type: f.unearned_type, ..Default::default() };
                let mut a = Ae::from_split(&tag);
                a.pri_key = 0;
                a.amount_original = d(g.iter().map(|e| e.amount_original).sum());
                a.amount_end = d(g.iter().map(|e| e.amount_end).sum());
                a.clinic_num = f.clinic_num;
                a.date = g.iter().map(|e| e.date).min().unwrap_or(f.date);
                a.pat_num = f.pat_num;
                a.prov_num = f.prov_num;
                a.unearned_type = f.unearned_type;
                a.proc_num = 0;
                a.adj_num = 0;
                a.pay_plan_num = 0;
                a.pay_plan_charge_num = 0;
                a.debit_type = PayPlanDebitTypes::Unknown;
                a.income_amt = 0.0;
                a
            };
            let ua: Vec<&Ae> = taken.iter().filter(|e| e.is_unallocated()).collect();
            let ue: Vec<&Ae> = taken.iter().filter(|e| e.is_unearned()).collect();
            let mut add: Vec<Ae> = vec![];
            for g in group(ua.iter().enumerate().map(|(i, e)| (i, (e.pat_num, e.prov_num, e.clinic_num)))) {
                let v: Vec<&Ae> = g.iter().map(|&i| ua[i]).collect();
                add.push(combined(&v));
            }
            for g in group(ue.iter().enumerate().map(|(i, e)| (i, (e.pat_num, e.prov_num, e.clinic_num)))) {
                let v: Vec<&Ae> = g.iter().map(|&i| ue[i]).collect();
                add.push(combined(&v));
            }
            all.extend(add);
        }
        Ok(all)
    }

    /// TryCreateIncomeTransfer: Ok((true, data)) when the transfer may be used, Ok((false, data)) with its errors.
    pub fn income_transfer_create(&mut self, entries: Vec<Ae>, date_pay: NaiveDate, fam_pat: i64) -> Result<(bool, TransferData)> {
        let mut out = TransferData::default();
        if entries.is_empty() {
            return Ok((true, out));
        }
        // PayPlans.GetForPats for the family of the first entry, by the family's guarantor.
        let fam = self.family_of(entries.first().map_or(fam_pat, |e| e.pat_num))?;
        let guar = self.db.select_one::<Patient>(fam[0])?.map_or(fam[0], |p| p.guarantor);
        let list = fam.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        let plans = self.db.query::<PayPlan>(&format!("SELECT * FROM payplan WHERE Guarantor={guar} OR PatNum IN({list})"), ())?;
        let patient: Vec<&PayPlan> = plans.iter().filter(|p| !p.is_dynamic && p.plan_num == 0).collect();
        let dynamic: Vec<&PayPlan> = plans.iter().filter(|p| p.is_dynamic && p.plan_num == 0).collect();
        if !patient.is_empty() {
            let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.parse().ok()).unwrap_or(1);
            if version == 4 {
                out.err("Transfers cannot be made while 'Pay Plan charge logic' is set to 'Do not make payment plan charges'.");
                return Ok((false, out));
            }
            let mut invalid: Vec<&PayPlan> = vec![];
            for p in &patient {
                let charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (p.pay_plan_num,))?;
                if charges.is_empty() {
                    continue;
                }
                let tx: f64 = charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Credit).map(|c| c.principal).sum();
                let princ: f64 = charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit).map(|c| c.principal).sum();
                if (tx - princ).abs() > EPS {
                    invalid.push(p);
                }
            }
            if !invalid.is_empty() {
                out.err("Transfers cannot be made for this family at this time.");
                let mut t = String::from("The following payment plans have a 'Total Tx Amt' that does not match the 'Total Amount':");
                for p in invalid {
                    let charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (p.pay_plan_num,))?;
                    let princ: f64 = charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit).map(|c| c.principal).sum();
                    let g = self.db.select_one::<Patient>(p.guarantor)?.unwrap_or_default();
                    let pt = self.db.select_one::<Patient>(p.pat_num)?.unwrap_or_default();
                    let cat = if p.plan_category > 0 { self.db.select_one::<Def>(p.plan_category)?.map(|d| d.item_name).unwrap_or_default() } else { "None".into() };
                    t += &format!(
                        "\r\nDate: {}\r\n  Guarantor: {}\r\n  Patient: {}\r\n  Type: PP\r\n  Category: {}\r\n  Principal: {}",
                        crate::format::short_date(p.pay_plan_date),
                        crate::format::patient_lf(&g),
                        crate::format::patient_lf(&pt),
                        cat,
                        crate::format::currency(princ)
                    );
                }
                out.err(t.trim());
                return Ok((false, out));
            }
        }
        for p in &dynamic {
            let links = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (p.pay_plan_num,))?;
            let prod = self.production_for_links(&links)?;
            if links.is_empty() || prod.is_empty() {
                out.err("Transfers cannot be made for this family due to a payment plan with no production attached.");
                return Ok((false, out));
            }
            if prod.iter().any(|x| lt0(x.amount_original)) {
                out.err("Transfers cannot be made for this family due to a payment plan with negative production attached.");
                return Ok((false, out));
            }
            let charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (p.pay_plan_num,))?;
            let mut keys: Vec<(i64, PayPlanLinkType)> = vec![];
            for c in &charges {
                if !keys.contains(&(c.f_key, c.link_type)) {
                    keys.push((c.f_key, c.link_type));
                }
            }
            for (fk, lt) in keys {
                let Some(pe) = prod.iter().find(|x| x.link_type == lt && x.pri_key == fk) else {
                    out.err("Transfers cannot be made for this family due to a payment plan with a charge for production no longer linked to the plan.");
                    return Ok((false, out));
                };
                let sum: f64 = charges.iter().filter(|c| c.f_key == fk && c.link_type == lt).map(|c| c.principal).sum();
                if sum > pe.amount_original + EPS {
                    out.err("Transfers cannot be made for this family due to a payment plan with overcharged production.");
                    return Ok((false, out));
                }
            }
        }
        let cfg = self.transfer_cfg()?;
        let pats: Vec<i64> = {
            let mut v: Vec<i64> = entries.iter().map(|e| e.pat_num).collect();
            v.sort();
            v.dedup();
            v
        };
        let names = self.transfer_names(&pats)?;
        let mut tx = Tx { all: entries, out, date: date_pay, cfg: &cfg, names: &names };
        tx.run();
        let ok = tx.out.errors.is_empty();
        Ok((ok, tx.out))
    }

    /// GetIncomeTransferDataFIFO.
    pub fn income_transfer_fifo(&mut self, pat_num: i64, date_pay: NaiveDate, as_of: Option<NaiveDate>) -> Result<TransferData> {
        let fam = self.family_of(pat_num)?;
        let cfg = self.transfer_cfg()?;
        let mut all = self.transfer_entries(pat_num, &fam, as_of, false)?;
        let mut out = TransferData::default();
        // Adjustments with a procedure blindly go to it.
        let adjs: Vec<usize> = (0..all.len()).filter(|&i| !is0(all[i].amount_end) && all[i].proc_num > 0 && all[i].is_adj()).collect();
        for a in adjs {
            if let Some(p) = (0..all.len()).find(|&p| all[p].proc_num == all[a].proc_num && all[p].is_proc()) {
                all[p].amount_end = d(all[p].amount_end + all[a].amount_end);
                all[a].amount_end = 0.0;
            }
        }
        // ApplyAssociatedSplits.
        let prod: Vec<usize> = (0..all.len()).filter(|&i| (all[i].proc_num > 0 && all[i].is_proc()) || (all[i].adj_num > 0 && all[i].is_adj())).collect();
        let income: Vec<usize> = (0..all.len()).filter(|&i| all[i].attached_to_prod()).collect();
        for &p in &prod {
            let mine: Vec<usize> = if all[p].is_proc() { income.iter().copied().filter(|&i| all[i].proc_num == all[p].proc_num).collect() } else { income.iter().copied().filter(|&i| all[i].adj_num == all[p].adj_num).collect() };
            for i in mine {
                all[p].amount_end = d(all[p].amount_end + all[i].amount_end);
                all[i].amount_end = 0.0;
            }
        }
        let plan_prod: Vec<usize> = (0..all.len()).filter(|&i| all[i].is_faux()).collect();
        let plan_inc: Vec<usize> = (0..all.len()).filter(|&i| all[i].is_split() && (all[i].pay_plan_num > 0 || all[i].pay_plan_charge_num > 0)).collect();
        for &p in &plan_prod {
            for i in plan_inc.iter().copied().filter(|&i| all[i].pay_plan_charge_num == all[p].pay_plan_charge_num).collect::<Vec<_>>() {
                all[p].amount_end = d(all[p].amount_end + all[i].amount_end);
                all[i].amount_end = 0.0;
            }
            for i in plan_inc.iter().copied().filter(|&i| all[i].pay_plan_num == all[p].pay_plan_num).collect::<Vec<_>>() {
                if all[p].amount_end <= EPS {
                    break;
                }
                let amt = all[p].amount_end.abs().min(all[i].amount_end.abs());
                all[p].amount_end = d(all[p].amount_end + amt);
                all[i].amount_end = d(all[i].amount_end - amt);
            }
        }
        // Overpaid production.
        let over: Vec<usize> = (0..all.len()).filter(|&i| lt0(all[i].amount_end) && ((all[i].proc_num > 0 && all[i].is_proc()) || (all[i].adj_num > 0 && all[i].is_adj()))).collect();
        for i in over {
            if cfg.neg_as_income {
                let (off, un) = unearned_transfer_entry(&all[i], date_pay, &cfg);
                let mut eo = Ae::from_split(&off);
                eo.amount_end = 0.0;
                all.push(eo);
                all.push(Ae::from_split(&un));
                out.splits.push(off);
                out.splits.push(un);
            }
            all[i].amount_end = 0.0;
        }
        let outstanding: Vec<usize> = (0..all.len()).filter(|&i| gt0(all[i].amount_end) && !all[i].is_split()).collect();
        let ua: Vec<usize> = (0..all.len()).filter(|&i| all[i].is_unallocated()).collect();
        let ue: Vec<usize> = (0..all.len()).filter(|&i| all[i].is_unearned()).collect();
        if ua.len() > 1 {
            balance(&mut all, &ua);
        }
        if ue.len() > 1 {
            balance(&mut all, &ue);
        }
        let mut pool = ua.clone();
        pool.extend(ue);
        let names = Names::default();
        let mut tx = Tx { all, out, date: date_pay, cfg: &cfg, names: &names };
        for &p in &outstanding {
            for &n in &pool {
                if !gt0(tx.all[p].amount_end) {
                    break;
                }
                if !lt0(tx.all[n].amount_end) {
                    continue;
                }
                // CreateTransferHelper's result replaces the running data, so its invalid-split flag is not kept.
                let before = tx.out.has_invalid_splits;
                tx.transfer(p, n);
                tx.out.has_invalid_splits = before;
            }
        }
        let mut res = TransferData { splits: tx.out.splits, ..Default::default() };
        for e in tx.all.iter().filter(|e| !e.error.is_empty()) {
            res.err(e.error.trim());
        }
        for e in tx.all.iter().filter(|e| !e.warning.is_empty()) {
            res.warnings.push_str(e.warning.trim());
            res.warnings.push_str("\r\n");
        }
        Ok(res)
    }

    /// Inserts a transfer payment with its splits (Payments.Insert) for the patient: PayType 0, $0, office processed.
    fn insert_transfer_payment(&mut self, pat_num: i64, pay_date: NaiveDate, splits: &[PaySplit]) -> Result<Option<i64>> {
        if splits.is_empty() {
            return Ok(None);
        }
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let mut clinic = 0;
        if self.db.pref("EasyNoClinics")?.as_deref() == Some("0") {
            // Clinics.ClinicNum: this program has no selected clinic (headquarters).
            let selected = 0;
            clinic = selected;
            match self.db.pref("PaymentClinicSetting")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) {
                1 => clinic = pat.clinic_num,
                2 => clinic = if selected == 0 { pat.clinic_num } else { selected },
                _ => {}
            }
        }
        let today = self.today();
        let mut payment = Payment { pay_date, pat_num, clinic_num: clinic, date_entry: today, process_status: ProcessStat(0), pay_amt: 0.0, pay_type: 0, sec_user_num_entry: self.user.user_num, ..Default::default() };
        self.db.insert(&mut payment)?;
        for sp in splits {
            let mut sp = sp.clone();
            sp.pay_num = payment.pay_num;
            sp.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut sp)?;
        }
        Ok(Some(payment.pay_num))
    }

    /// Ledgers.ComputeAgingForPaysplitsAllocatedToDiffPats: aging for other families the splits went to.
    pub(crate) fn aging_for_other_families(&mut self, pat_num: i64, splits: &[PaySplit]) -> Result<()> {
        let fam = self.family_of(pat_num)?;
        let mut others: Vec<i64> = splits.iter().map(|s| s.pat_num).filter(|p| !fam.contains(p)).collect();
        others.sort();
        others.dedup();
        if others.is_empty() {
            return Ok(());
        }
        let today = self.today();
        let mut guars: Vec<i64> = vec![];
        for p in others {
            if let Some(pt) = self.db.select_one::<Patient>(p)? {
                if !guars.contains(&pt.guarantor) {
                    guars.push(pt.guarantor);
                }
            }
        }
        let _ = today;
        for g in guars {
            self.compute_aging(g)?;
        }
        Ok(())
    }

    /// PaymentEdit.MakeIncomeTransferForProcs, when a claim is received: the transfer for the claim's procedures.
    pub fn income_transfer_for_claim_procs(&mut self, pat_num: i64, proc_nums: &[i64]) -> Result<Option<i64>> {
        if proc_nums.is_empty() {
            return Ok(None);
        }
        let fam = self.family_of(pat_num)?;
        let entries = self.transfer_entries(pat_num, &fam, None, true)?;
        let procs: Vec<Ae> = entries.into_iter().filter(|e| e.is_proc() && proc_nums.contains(&e.proc_num)).collect();
        let today = self.today();
        let (_, data) = self.income_transfer_create(procs, today, pat_num)?;
        let Some(pay_num) = self.insert_transfer_payment(pat_num, today, &data.splits)? else { return Ok(None) };
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::PaymentCreate, pat_num, "Income transfer automatically created upon claim received.", 0)?;
        self.aging_for_other_families(pat_num, &data.splits)?;
        Ok(Some(pay_num))
    }

    // ======================================= Claims paid as total (on open) ========================================

    /// ClaimProcs.FixClaimsNoProcedures: claims with only "as total" lines get a $0 ZZZFIX procedure (and a received
    /// line for it) for each patient/provider/clinic of their totals. True when anything was added.
    pub(crate) fn fix_claims_no_procedures(&mut self, fam: &[i64]) -> Result<bool> {
        let list = fam.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        let claim_nums: Vec<i64> = self
            .db
            .rows_text(&format!("SELECT claimproc.ClaimNum FROM claimproc WHERE claimproc.PatNum IN ({list}) AND claimproc.ClaimNum > 0 GROUP BY claimproc.ClaimNum HAVING SUM(claimproc.ProcNum)=0 "))?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        if claim_nums.is_empty() {
            return Ok(false);
        }
        let mut nums = claim_nums.clone();
        nums.dedup();
        let cl = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let by_claim = self.db.query_text::<ClaimProc>(&format!("SELECT * FROM claimproc WHERE ClaimNum IN({cl})"))?;
        let claims = self.db.query_text::<Claim>(&format!("SELECT * FROM claim WHERE ClaimNum IN({cl})"))?;
        let mut new_cps: Vec<ClaimProc> = vec![];
        for claim in &claims {
            let totals: Vec<&ClaimProc> = by_claim.iter().filter(|c| c.claim_num == claim.claim_num && !c.is_transfer).collect();
            // CreateDummyDataForClaimMissingClaimProcs.
            let code = match self.db.select::<ProcedureCode>("WHERE ProcCode = 'ZZZFIX'", ())?.into_iter().next() {
                Some(c) => c,
                None => {
                    let cats = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ProcCodeCats.0,))?;
                    let cat = cats.iter().find(|d| d.item_name == "Obsolete").or_else(|| cats.iter().find(|d| !d.is_hidden)).map_or(0, |d| d.def_num);
                    let mut c = ProcedureCode { proc_code: "ZZZFIX".into(), abbr_desc: "ZZZFIX".into(), descript: "ClaimPayAsTotalFix".into(), proc_cat: cat, ..Default::default() };
                    self.db.insert(&mut c)?;
                    let user = self.user.clone();
                    security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, &format!("Income Transfer Manager automatically added Procedure Code: {}", c.proc_code), 0)?;
                    let mut sig = Signalod { i_type: InvalidType::ProcCodes, f_key_type: "Undefined".into(), ..Default::default() };
                    self.db.insert(&mut sig)?;
                    c
                }
            };
            let log_text = format!("Income Transfer Manager automatically added {}, Fee: {}, {}", code.proc_code, "0.00", code.descript);
            let mut seeds: Vec<&ClaimProc> = vec![];
            for c in &totals {
                if !seeds.iter().any(|x| x.pat_num == c.pat_num && x.prov_num == c.prov_num && x.clinic_num == c.clinic_num) {
                    seeds.push(c);
                }
            }
            for g in seeds {
                let mut p = Procedure {
                    pat_num: g.pat_num,
                    proc_fee: 0.0,
                    proc_status: ProcStat::C,
                    prov_num: g.prov_num,
                    clinic_num: g.clinic_num,
                    code_num: code.code_num,
                    proc_date: g.date_cp,
                    date_entry_c: g.date_cp,
                    ..Default::default()
                };
                // Procedures.Insert.
                p.sec_user_num_entry = self.user.user_num;
                p.date_complete = self.today();
                self.dp_before_insert(&mut p)?;
                self.db.insert(&mut p)?;
                self.dp_after_insert(&p)?;
                let user = self.user.clone();
                security_log::write(&mut self.db, &user, EnumPermType::ProcComplCreate, g.pat_num, &log_text, 0)?;
                new_cps.push(ClaimProc {
                    claim_num: claim.claim_num,
                    clinic_num: p.clinic_num,
                    date_cp: g.date_cp,
                    code_sent: code.proc_code.clone(),
                    ins_pay_amt: 0.0,
                    ins_pay_est: 0.0,
                    ins_sub_num: claim.ins_sub_num,
                    pat_num: p.pat_num,
                    plan_num: claim.plan_num,
                    proc_date: p.proc_date,
                    proc_num: p.proc_num,
                    prov_num: p.prov_num,
                    status: ClaimProcStatus::Received,
                    write_off_est: 0.0,
                    date_entry: g.date_cp,
                    ..Default::default()
                });
            }
        }
        if new_cps.is_empty() {
            return Ok(false);
        }
        for mut c in new_cps {
            self.db.insert(&mut c)?;
        }
        Ok(true)
    }

    /// PaymentEdit.TransferClaimsPayAsTotal (ClaimProcs.TransferClaimsAsTotalToProcedures): each claim paid as
    /// total gets an offsetting supplemental line, and supplementals moving the money onto its procedures (up to
    /// the smaller of fee and estimate, then up to the larger, then the rest on the first procedure). True when lines
    /// were inserted.
    pub fn transfer_claims_pay_as_total(&mut self, pat_num: i64, fam: &[i64], log_text: &str) -> Result<bool> {
        self.fix_claims_no_procedures(fam)?;
        let totals = self.outstanding_pay_as_total(fam)?;
        if totals.is_empty() {
            return Ok(false);
        }
        let procs = self.complete_procs_for_pats(fam)?;
        let proc_nums: Vec<String> = procs.iter().map(|p| p.proc_num.to_string()).collect();
        let cps = if proc_nums.is_empty() { vec![] } else { self.db.query_text::<ClaimProc>(&format!("SELECT * FROM claimproc WHERE ProcNum IN({})", proc_nums.join(",")))? };
        let today = self.today();
        let supp = |c: &ClaimProc| ClaimProc {
            status: ClaimProcStatus::Supplemental,
            pat_num: c.pat_num,
            proc_num: c.proc_num,
            claim_num: c.claim_num,
            clinic_num: c.clinic_num,
            date_entry: today,
            proc_date: c.proc_date,
            pay_plan_num: 0,
            plan_num: c.plan_num,
            prov_num: c.prov_num,
            ins_sub_num: c.ins_sub_num,
            code_sent: c.code_sent.clone(),
            is_transfer: true,
            ..Default::default()
        };
        // ClaimProcTxfr: (is_offset, line, supplemental already paid, min, max).
        let mut txfrs: Vec<(bool, ClaimProc, f64, f64, f64)> = vec![];
        let mut splits: Vec<PaySplit> = vec![];
        let allow_prepay_prov = self.db.pref("AllowPrepayProvider")?.as_deref() == Some("1");
        let prepay_type: i64 = self.db.pref("PrepaymentUnearnedType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        for t in &totals {
            let claim_num = t.claim_num;
            let mut to_alloc = t.summed.max(0.0);
            if is0(to_alloc) {
                continue;
            }
            let for_claim: Vec<&ClaimProc> = cps.iter().filter(|c| c.claim_num == claim_num).collect();
            let claim_procs: Vec<i64> = for_claim.iter().map(|c| c.proc_num).collect();
            let other: Vec<&ClaimProc> = cps.iter().filter(|c| c.claim_num != claim_num && c.status != ClaimProcStatus::Supplemental && claim_procs.contains(&c.proc_num)).collect();
            let offset = ClaimProc {
                status: ClaimProcStatus::Supplemental,
                pat_num: t.pat_num,
                proc_num: 0,
                claim_num,
                clinic_num: t.clinic_num,
                date_entry: today,
                proc_date: t.proc_date,
                plan_num: t.plan_num,
                prov_num: t.prov_num,
                ins_sub_num: t.ins_sub_num,
                code_sent: t.code_sent.clone(),
                is_transfer: true,
                ins_pay_amt: -t.summed,
                ..Default::default()
            };
            txfrs.push((true, offset, 0.0, 0.0, 0.0));
            for c in &for_claim {
                if is0(to_alloc) {
                    break;
                }
                if txfrs.iter().any(|x| !x.0 && x.1.claim_num == claim_num && x.1.proc_num == c.proc_num) {
                    continue;
                }
                let proc = procs.iter().find(|p| p.proc_num == c.proc_num);
                let mut other_ins: f64 = other.iter().filter(|o| o.proc_num == c.proc_num).map(|o| o.ins_pay_amt).sum();
                other_ins += txfrs.iter().filter(|x| x.1.claim_num != claim_num && x.1.proc_num == c.proc_num).map(|x| x.1.ins_pay_amt).sum::<f64>();
                let supplemental: f64 = cps.iter().filter(|o| o.proc_num == c.proc_num && o.status == ClaimProcStatus::Supplemental).map(|o| o.ins_pay_amt).sum();
                let ins_pay_est = c.ins_pay_est.max(0.0);
                let covered = (c.ins_pay_amt + c.write_off).max(0.0);
                let can = (ins_pay_est - covered).max(0.0);
                let fee = proc.map_or(0.0, |p| p.proc_fee * crate::appt_edit::quantity(p) - other_ins - covered);
                txfrs.push((false, supp(c), supplemental, can.min(fee), can.max(fee)));
            }
            let idx: Vec<usize> = (0..txfrs.len()).filter(|&i| !txfrs[i].0 && txfrs[i].1.claim_num == claim_num).collect();
            let take = |line: &ClaimProc, supp_paid: f64, est: f64, to_alloc: f64| -> f64 {
                let remaining = est - line.ins_pay_amt;
                if est != 0.0 && to_alloc != 0.0 {
                    let amt = to_alloc.min(est) - supp_paid;
                    remaining.min(amt).max(0.0)
                } else {
                    0.0
                }
            };
            for layer in 0..2 {
                for &i in &idx {
                    if is0(to_alloc) {
                        break;
                    }
                    let est = if layer == 0 { txfrs[i].3 } else { txfrs[i].4 };
                    let amt = take(&txfrs[i].1, txfrs[i].2, est, to_alloc);
                    txfrs[i].1.ins_pay_amt += amt;
                    to_alloc -= amt;
                }
                if is0(to_alloc) {
                    break;
                }
            }
            if is0(to_alloc) {
                continue;
            }
            if let Some(&i) = idx.first() {
                txfrs[i].1.ins_pay_amt += to_alloc;
                continue;
            }
            // A claim with only totals and no procedures: the money goes to unearned.
            // 24.3 puts the claim number in ClinicNum here; kept.
            let mut payment = Payment { pat_num: t.pat_num, clinic_num: claim_num, pay_date: today, pay_amt: to_alloc, pay_note: "Transfer from claim with no claim procedures".into(), ..Default::default() };
            payment.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut payment)?;
            splits.push(PaySplit {
                clinic_num: 0,
                date_entry: today,
                date_pay: today,
                pat_num: t.pat_num,
                pay_num: payment.pay_num,
                prov_num: if allow_prepay_prov { t.prov_num } else { 0 },
                split_amt: payment.pay_amt,
                unearned_type: prepay_type,
                ..Default::default()
            });
        }
        let total: f64 = txfrs.iter().map(|x| x.1.ins_pay_amt + x.1.write_off).sum::<f64>() + splits.iter().map(|x| x.split_amt).sum::<f64>();
        if !is0(total) {
            return fail("Transfer returned a value other than 0. Please call support.");
        }
        txfrs.retain(|x| !(is0(x.1.ins_pay_amt) && is0(x.1.write_off)));
        let inserted = !txfrs.is_empty();
        for (_, mut c, ..) in txfrs {
            self.db.insert(&mut c)?;
        }
        for mut sp in splits {
            self.db.insert(&mut sp)?;
        }
        if inserted {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::ClaimProcReceivedEdit, pat_num, log_text, 0)?;
        }
        Ok(inserted)
    }

    // ===================================== The Income Transfer Manager window =====================================

    /// FormIncomeTransferManage_Load: claims paid as total moved to their procedures first, then the window.
    pub fn transfer_manager_open(&mut self, pat_num: i64) -> Result<TransferManager> {
        let family = self.family_of(pat_num)?;
        // Intentionally checked by the payment create permission (24.3 does, though it is claim supplementals).
        let today = self.today();
        if self.require_dated(EnumPermType::PaymentCreate, today, 0, -1.0).is_ok() {
            self.transfer_claims_pay_as_total(pat_num, &family, "Automatic transfer of claims pay as total from income transfer.")?;
        }
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let mut m = TransferManager { pat_num, family, as_of: self.today(), show_breakdown: false, entries: vec![], transfers: vec![], can_transfer: false, can_fifo: false, clinics_on };
        self.transfer_manager_refresh(&mut m)?;
        Ok(m)
    }

    /// RefreshWindow.
    pub fn transfer_manager_refresh(&mut self, m: &mut TransferManager) -> Result<()> {
        let mut pays = self.db.query::<Payment>(&format!("SELECT * FROM payment WHERE PayType=0 AND PatNum IN({})", m.family.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",")), ())?;
        pays.sort_by(|a, b| a.pay_date.cmp(&b.pay_date));
        let clinics: Vec<(i64, String)> = self.db.select::<Clinic>("", ())?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        m.transfers.clear();
        for p in pays {
            let pt = self.db.select_one::<Patient>(p.pat_num)?.unwrap_or_default();
            m.transfers.push(TransferRow { pay_num: p.pay_num, date: p.pay_date, clinic: lookup(&clinics, p.clinic_num), paid_by: crate::format::name_fl(&pt.l_name, &name_first(&pt), "", "") });
        }
        m.entries = self.transfer_entries(m.pat_num, &m.family.clone(), Some(m.as_of), true)?;
        let (ok, data) = self.income_transfer_create(m.entries.clone(), self.today(), m.pat_num)?;
        m.can_transfer = !ok || data.has_invalid_splits || !data.splits.is_empty();
        let rigorous: i64 = self.db.pref("RigorousAccounting")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        m.can_fifo = if rigorous == 0 {
            false
        } else {
            match self.income_transfer_fifo(m.pat_num, self.today(), None) {
                Ok(f) => !f.splits.is_empty(),
                Err(_) => true,
            }
        };
        Ok(())
    }

    /// FillGridCharges: the groups by pat/prov/clinic that don't balance, with each entry under them on Show Breakdown.
    pub fn transfer_manager_rows(&mut self, m: &TransferManager) -> Result<Vec<ImbalanceRow>> {
        let provs: Vec<(i64, String)> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let clinics: Vec<(i64, String)> = self.db.select::<Clinic>("", ())?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        let unearned_names: Vec<(i64, String)> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let mut rows = vec![];
        for g in group(m.entries.iter().enumerate().map(|(i, e)| (i, (e.pat_num, e.prov_num, e.clinic_num)))) {
            let sum: f64 = g.iter().map(|&i| m.entries[i].amount_end).sum();
            if is0(sum) {
                continue;
            }
            let f = &m.entries[g[0]];
            let pt = self.db.select_one::<Patient>(f.pat_num)?.unwrap_or_default();
            let pos: f64 = g.iter().map(|&i| m.entries[i].amount_end).filter(|x| gt0(*x)).sum();
            let neg: f64 = g.iter().map(|&i| m.entries[i].amount_end).filter(|x| lt0(*x)).sum();
            rows.push(ImbalanceRow {
                prov: lookup(&provs, f.prov_num),
                patient: crate::format::name_fl(&pt.l_name, &pt.f_name, "", &pt.middle_i),
                clinic: lookup(&clinics, f.clinic_num),
                kind: String::new(),
                charges: pos,
                credits: neg,
                balance: sum,
                is_group: true,
            });
            if !m.show_breakdown {
                continue;
            }
            let mut running = 0.0;
            for &i in &g {
                let e = &m.entries[i];
                if e.amount_end == 0.0 && e.is_adj() && e.proc_num > 0 {
                    continue;
                }
                let kind = match &e.kind {
                    AeKind::Split { .. } if e.is_unearned() => lookup(&unearned_names, e.unearned_type),
                    AeKind::Split { .. } => "Unallocated".into(),
                    AeKind::Proc { code_num, surf, tooth, .. } => {
                        let c = self.db.select_one::<ProcedureCode>(*code_num)?.unwrap_or_default();
                        format!("Proc: {}", crate::payment::proc_description(&c, surf, tooth))
                    }
                    AeKind::Faux { is_adjustment, interest, .. } => {
                        let mut t = String::from("PayPlanCharge");
                        if e.proc_num > 0 {
                            let p = self.db.select_one::<Procedure>(e.proc_num)?.unwrap_or_default();
                            let c = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                            t += &format!("\r\nProc: {}", crate::payment::proc_description(&c, &p.surf, &p.tooth_num));
                        } else if *is_adjustment {
                            t += "\r\nAdjustment";
                        } else if gt0(*interest) {
                            t += "\r\nInterest";
                        } else if e.adj_num == 0 {
                            t += "\r\nUnattached";
                        }
                        t
                    }
                    AeKind::Adj { .. } => "Adjustment".into(),
                };
                running += e.amount_end;
                rows.push(ImbalanceRow {
                    prov: String::new(),
                    patient: String::new(),
                    clinic: String::new(),
                    kind,
                    charges: if gt0(e.amount_end) { e.amount_end } else { 0.0 },
                    credits: if lt0(e.amount_end) { e.amount_end } else { 0.0 },
                    balance: running,
                    is_group: false,
                });
            }
        }
        Ok(rows)
    }

    /// IsValid and the Transfer / FIFO buttons: Ok(messages to show) after the payment is made (or nothing to do).
    pub fn transfer_manager_run(&mut self, m: &mut TransferManager, rigorous: bool) -> Result<Vec<String>> {
        self.require_dated(EnumPermType::PaymentCreate, m.as_of, 0, -1.0)?;
        let deleted = self.db.rows_text(&format!(
            "SELECT DISTINCT procedurelog.ProcNum FROM procedurelog INNER JOIN paysplit ON paysplit.ProcNum=procedurelog.ProcNum WHERE procedurelog.ProcStatus={} AND procedurelog.PatNum={}",
            ProcStat::D.0,
            m.pat_num
        ))?;
        if !deleted.is_empty() {
            return fail("There are deleted procedures with income attached to them for this patient. Run Database Maintenance (ProcedurelogDeletedWithAttachedIncome) in the original program before making an income transfer.");
        }
        let mut msgs = vec![];
        let data = if rigorous {
            let (ok, data) = self.income_transfer_create(m.entries.clone(), m.as_of, m.pat_num)?;
            if !ok {
                return fail(data.errors.trim_end());
            }
            if data.has_invalid_splits {
                msgs.push("One or more transfers were not created due to 'Allow prepayments to providers' being turned off.\r\nPlease create them manually.".into());
            }
            data
        } else {
            self.income_transfer_fifo(m.pat_num, m.as_of, Some(m.as_of)).map_err(|_| crate::Error("There was a problem making a FIFO transfer. Please call support.".into()))?
        };
        if !data.splits.is_empty() {
            let pay_num = self.insert_transfer_payment(m.pat_num, m.as_of, &data.splits)?.unwrap_or(0);
            let mut sig = Signalod { i_type: InvalidType::BillingList, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
            let pat = self.db.select_one::<Patient>(m.pat_num)?.unwrap_or_default();
            let logic = if rigorous { "Rigorous logic" } else { "FIFO logic" };
            let text = format!("Payment created for {} with payment type 'Income Transfer', amount '{}', from Income Transfer Manager using {logic}.", crate::format::patient_lf(&pat), crate::format::currency(0.0));
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::PaymentCreate, m.pat_num, &text, 0)?;
            let _ = pay_num;
            self.aging_for_other_families(m.pat_num, &data.splits)?;
            self.transfer_manager_refresh(m)?;
        }
        if !data.warnings.is_empty() {
            msgs.push(format!("The following warnings happened during the income transfer process.\r\n{}", data.warnings));
        }
        Ok(msgs)
    }
}

/// Patient.GetNameFirst.
fn name_first(p: &Patient) -> String {
    if p.preferred.is_empty() {
        p.f_name.clone()
    } else {
        p.preferred.clone()
    }
}
