//! Deposit slips (Manage > Deposits): the list of deposits (FormDeposits) and the deposit window (FormDepositEdit):
//! a new deposit picks the patient payments and insurance checks not on a deposit yet; an existing one shows what is on
//! it and can change its date, bank account, memo and batch, or be deleted.
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;
use std::collections::HashMap;

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this deposit."))
}

/// The deposit window's state.
#[derive(Clone, Debug, Default)]
pub struct DepositView {
    pub deposit: Deposit,
    pub old: Deposit,
    pub is_new: bool,
    /// Saved already (a new deposit is inserted by its first Save).
    pub saved: bool,
    /// The user may change it (DepositSlips for its date); otherwise Save and Delete are greyed out.
    pub can_edit: bool,
    /// New deposits: the payment types offered (patient, then insurance), each with whether it is selected.
    pub pay_types: Vec<(Def, bool)>,
    pub ins_types: Vec<(Def, bool)>,
    pub pats: Vec<Payment>,
    pub ins: Vec<ClaimPayment>,
    pub sel_pats: Vec<bool>,
    pub sel_ins: Vec<bool>,
    /// The rows as the grids show them.
    pub pat_rows: Vec<Vec<String>>,
    pub ins_rows: Vec<Vec<String>>,
}

/// The deposit window's boxes.
#[derive(Clone, Debug, Default)]
pub struct DepositFields {
    pub date: String,
    pub date_start: String,
    pub bank: String,
    pub memo: String,
    pub batch: String,
}

impl DepositView {
    /// The item count and amount (ComputeAmt): a new deposit counts what is selected, an existing one all its rows.
    pub fn totals(&self) -> (usize, f64) {
        if !self.is_new {
            return (self.pats.len() + self.ins.len(), self.deposit.amount);
        }
        // Summed as decimal: in cents.
        let mut cents: i64 = 0;
        for (p, s) in self.pats.iter().zip(&self.sel_pats) {
            if *s {
                cents += (p.pay_amt * 100.0).round() as i64;
            }
        }
        for (c, s) in self.ins.iter().zip(&self.sel_ins) {
            if *s {
                cents += (c.check_amt * 100.0).round() as i64;
            }
        }
        let n = self.sel_pats.iter().filter(|x| **x).count() + self.sel_ins.iter().filter(|x| **x).count();
        (n, cents as f64 / 100.0)
    }
}

impl Session {
    fn deposit_checks(&mut self) -> Result<()> {
        let soft = self.db.pref("AccountingSoftware")?.unwrap_or_default();
        let linked = match soft.as_str() {
            "1" => self.db.pref("QuickBooksDepositAccounts")?.unwrap_or_default() != "" && self.db.pref("QuickBooksIncomeAccount")?.unwrap_or_default() != "",
            "2" => return not_built("Deposits with QuickBooks Online"),
            _ => self.db.pref("AccountingDepositAccounts")?.unwrap_or_default() != "" && self.db.pref("AccountingIncomeAccount")?.and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) != 0,
        };
        if linked {
            return not_built("Deposits linked to accounting or QuickBooks");
        }
        if self.db.pref("ShowAutoDeposit")?.as_deref() == Some("1") {
            return not_built("Deposits with automatic deposit accounts");
        }
        if self.db.pref("EasyNoClinics")?.as_deref() == Some("0") {
            return not_built("Deposits with clinics");
        }
        Ok(())
    }

    /// Manage > Deposits (FormDeposits): every deposit by date, with its date and amount cells.
    pub fn deposit_list(&mut self) -> Result<Vec<(Deposit, Vec<String>)>> {
        let today = self.today();
        self.require_dated(EnumPermType::DepositSlips, today, 0, -1.0)?;
        Ok(self
            .db
            .select::<Deposit>("ORDER BY DateDeposit", ())?
            .into_iter()
            .map(|d| {
                let cells = vec![crate::format::short_date_raw(d.date_deposit), format!("{:.2}", d.amount)];
                (d, cells)
            })
            .collect())
    }

    /// Add (butAdd_Click and FormDepositEdit's load for a new deposit): dated today, the practice's bank number, the
    /// payment types shown on deposit slips all selected, and every payment found selected.
    pub fn deposit_new(&mut self) -> Result<(DepositView, DepositFields)> {
        self.deposit_checks()?;
        let today = self.today();
        self.require_dated(EnumPermType::DepositSlips, today, 0, -1.0)?;
        let bank = self.db.pref("PracticeBankNumber")?.unwrap_or_default();
        let deposit = Deposit { date_deposit: today, bank_account_info: bank, ..Default::default() };
        let start = self.db.pref("DateDepositsStarted")?.and_then(|x| NaiveDate::parse_from_str(&x, "%Y-%m-%d").ok()).unwrap_or(cd_model::table::MIN_DATE);
        let defs = |s: &mut Session, cat: DefCat| -> Result<Vec<(Def, bool)>> {
            Ok(s.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,))?.into_iter().filter(|d| d.item_value.is_empty()).map(|d| (d, true)).collect())
        };
        let pay_types = defs(self, DefCat::PaymentTypes)?;
        let ins_types = defs(self, DefCat::InsurancePaymentType)?;
        let mut v = DepositView { old: deposit.clone(), deposit, is_new: true, can_edit: true, pay_types, ins_types, ..Default::default() };
        let f = DepositFields {
            date: crate::format::short_date_raw(today),
            date_start: crate::format::short_date_raw(start),
            bank: v.deposit.bank_account_info.clone(),
            ..Default::default()
        };
        self.deposit_fill(&mut v, start)?;
        Ok((v, f))
    }

    /// Double-click a deposit: what is on it, read only but for the date, bank account, memo and batch.
    pub fn deposit_open(&mut self, deposit_num: i64) -> Result<(DepositView, DepositFields)> {
        self.deposit_checks()?;
        let Some(d) = self.db.select_one::<Deposit>(deposit_num)? else { return fail("Deposit does not exist.") };
        if self.db.rows("SELECT COUNT(*) FROM transaction WHERE DepositNum = ?", (deposit_num,))?.first().is_some_and(|r| r[0].as_i64() > 0) {
            return not_built("Deposits attached to accounting transactions");
        }
        let can_edit = self.require_dated(EnumPermType::DepositSlips, d.date_deposit, 0, -1.0).is_ok();
        let f = DepositFields { date: crate::format::short_date_raw(d.date_deposit), bank: d.bank_account_info.clone(), memo: d.memo.clone(), batch: d.batch.clone(), ..Default::default() };
        let mut v = DepositView { old: d.clone(), deposit: d, can_edit, saved: true, ..Default::default() };
        self.deposit_fill(&mut v, cd_model::table::MIN_DATE)?;
        Ok((v, f))
    }

    /// FillGrids: for a new deposit the payments not on a deposit since the start date of the selected types (plus,
    /// once saved, those on it); otherwise the payments on the deposit.
    fn deposit_fill(&mut self, v: &mut DepositView, start: NaiveDate) -> Result<()> {
        let num = v.deposit.deposit_num;
        if v.is_new {
            let pt: Vec<String> = v.pay_types.iter().filter(|x| x.1).map(|x| x.0.def_num.to_string()).collect();
            let it: Vec<String> = v.ins_types.iter().filter(|x| x.1).map(|x| x.0.def_num.to_string()).collect();
            let d = start.format("%Y-%m-%d").to_string();
            v.pats = if pt.is_empty() {
                vec![]
            } else {
                self.db.select::<Payment>(&format!("WHERE DepositNum = 0 AND PayDate >= ? AND ({}) ORDER BY PayDate,PayNum", pt.iter().map(|x| format!("PayType={x}")).collect::<Vec<_>>().join(" OR ")), (d.clone(),))?
            };
            v.ins = if it.is_empty() {
                vec![]
            } else {
                self.claim_payments_where(&format!("DepositNum = 0 AND definition.ItemValue='' AND CheckDate >= '{d}' AND PayType IN ({}) AND IsPartial=0 AND CheckAmt!=0", it.join(",")))?
            };
            if v.saved && num > 0 {
                v.pats.extend(self.db.select::<Payment>("WHERE DepositNum = ? ORDER BY PayDate,PayNum", (num,))?);
                v.pats.sort_by(|a, b| a.pay_date.cmp(&b.pay_date).then(a.pay_num.cmp(&b.pay_num)));
                v.ins.extend(self.claim_payments_where(&format!("DepositNum = {num} AND definition.ItemValue=''"))?);
                v.ins.sort_by(|a, b| a.check_date.cmp(&b.check_date).then(a.claim_payment_num.cmp(&b.claim_payment_num)));
            }
        } else {
            v.pats = self.db.select::<Payment>("WHERE DepositNum = ? ORDER BY PayDate,PayNum", (num,))?;
            v.ins = self.claim_payments_where(&format!("DepositNum = {num} AND definition.ItemValue=''"))?;
        }
        let defs: HashMap<i64, String> = self.db.select::<Def>("", ())?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let mut pat_rows = vec![];
        for p in &v.pats {
            let pat = self.db.select_one::<Patient>(p.pat_num)?.unwrap_or_default();
            pat_rows.push(vec![
                crate::format::short_date_raw(p.pay_date),
                crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                defs.get(&p.pay_type).cloned().unwrap_or_default(),
                p.check_num.clone(),
                p.bank_branch.clone(),
                format!("{:.2}", p.pay_amt),
            ]);
        }
        v.ins_rows = v
            .ins
            .iter()
            .map(|c| vec![crate::format::short_date_raw(c.check_date), c.carrier_name.clone(), defs.get(&c.pay_type).cloned().unwrap_or_default(), c.check_num.clone(), c.bank_branch.clone(), format!("{:.2}", c.check_amt)])
            .collect();
        v.pat_rows = pat_rows;
        // A new deposit starts with every row selected (gridPat.SetAll).
        v.sel_pats = vec![v.is_new; v.pats.len()];
        v.sel_ins = vec![v.is_new; v.ins.len()];
        if v.is_new {
            v.deposit.amount = v.totals().1;
        }
        Ok(())
    }

    fn claim_payments_where(&mut self, cond: &str) -> Result<Vec<ClaimPayment>> {
        let nums: Vec<i64> = self
            .db
            .rows(&format!("SELECT claimpayment.ClaimPaymentNum FROM claimpayment INNER JOIN definition ON claimpayment.PayType=definition.DefNum WHERE {cond} ORDER BY CheckDate,ClaimPaymentNum"), ())?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        let mut out = vec![];
        for n in nums {
            if let Some(c) = self.db.select_one::<ClaimPayment>(n)? {
                out.push(c);
            }
        }
        Ok(out)
    }

    /// Refresh (new deposits): the start date and the types chosen (none chosen selects them all), every row selected,
    /// the practice's bank number, and the start date remembered (DateDepositsStarted).
    pub fn deposit_refresh(&mut self, v: &mut DepositView, f: &mut DepositFields) -> Result<()> {
        let start = crate::format::parse_short_date(&f.date_start).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        if v.pay_types.iter().all(|x| !x.1) && v.ins_types.iter().all(|x| !x.1) {
            v.pay_types.iter_mut().for_each(|x| x.1 = true);
            v.ins_types.iter_mut().for_each(|x| x.1 = true);
        }
        self.deposit_fill(v, start)?;
        f.bank = self.db.pref("PracticeBankNumber")?.unwrap_or_default();
        let s = start.format("%Y-%m-%d").to_string();
        if self.db.pref("DateDepositsStarted")?.as_deref() != Some(s.as_str()) {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'DateDepositsStarted'", (s,))?;
        }
        Ok(())
    }

    /// Save (SaveToDB and butSave_Click). Ok(Some(question)) asks "No more than 32 items will fit on a deposit slip.
    /// Continue anyway?" (Yes calls again with `many_ok`).
    pub fn deposit_save(&mut self, v: &mut DepositView, f: &DepositFields, many_ok: bool) -> Result<Option<String>> {
        let date = crate::format::parse_short_date(&f.date).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        let (count, amount) = v.totals();
        if v.is_new && count == 0 {
            return fail("Please select at least one payment for this deposit first.");
        }
        self.require_dated(EnumPermType::DepositSlips, date, 0, -1.0)?;
        if v.is_new && count > 32 && !many_ok {
            return Ok(Some("No more than 32 items will fit on a deposit slip. Continue anyway?".into()));
        }
        let pay_nums: Vec<i64> = v.pats.iter().zip(&v.sel_pats).filter(|x| *x.1).map(|x| x.0.pay_num).collect();
        let cp_nums: Vec<i64> = v.ins.iter().zip(&v.sel_ins).filter(|x| *x.1).map(|x| x.0.claim_payment_num).collect();
        let num = v.deposit.deposit_num;
        let attached_elsewhere = |s: &mut Session, table: &str, key: &str, list: &[i64]| -> Result<i64> {
            if list.is_empty() {
                return Ok(0);
            }
            let ids = list.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let mut sql = format!("SELECT COUNT(*) FROM {table} WHERE {key} IN({ids}) AND DepositNum!=0");
            if num != 0 {
                sql += &format!(" AND DepositNum!={num}");
            }
            Ok(s.db.rows(&sql, ())?.first().map_or(0, |r| r[0].as_i64()))
        };
        let n = attached_elsewhere(self, "payment", "PayNum", &pay_nums)?;
        if n > 0 {
            return fail(format!("{n} patient payments are already attached to another deposit."));
        }
        let n = attached_elsewhere(self, "claimpayment", "ClaimPaymentNum", &cp_nums)?;
        if n > 0 {
            return fail(format!("{n} insurance payments are already attached to another deposit."));
        }
        let mut d = v.deposit.clone();
        d.date_deposit = date;
        d.bank_account_info = f.bank.clone();
        d.memo = f.memo.clone();
        d.batch = f.batch.clone();
        if v.is_new {
            d.amount = amount;
        }
        if v.is_new && !v.saved {
            self.db.insert(&mut d)?;
        } else {
            self.db.update(&d, &v.old)?;
        }
        v.old = d.clone();
        v.deposit = d.clone();
        v.saved = true;
        let user = self.user.clone();
        if !v.is_new {
            security_log::write(&mut self.db, &user, EnumPermType::DepositSlips, 0, &format!("{} {}", crate::format::short_date_raw(d.date_deposit), crate::format::currency(d.amount)), 0)?;
            return Ok(None);
        }
        // The selected payments and checks go on the deposit (Payments.Update and ClaimPayments.Update, one by one).
        for (p, s) in v.pats.iter_mut().zip(&v.sel_pats) {
            if *s {
                // payment.DepositNum is left out of ordinary updates; Payments.Update(payment, false) writes it.
                p.deposit_num = d.deposit_num;
                self.db.execute("UPDATE payment SET DepositNum = ? WHERE PayNum = ?", (d.deposit_num, p.pay_num))?;
            }
        }
        for (c, s) in v.ins.iter_mut().zip(&v.sel_ins) {
            if *s {
                let old = c.clone();
                c.deposit_num = d.deposit_num;
                self.db.update(c, &old)?;
            }
        }
        security_log::write(&mut self.db, &user, EnumPermType::DepositSlips, 0, &format!("{} New {}", crate::format::short_date_raw(d.date_deposit), crate::format::currency(d.amount)), 0)?;
        Ok(None)
    }

    /// Delete after "Delete?" (OK): the payments and checks come off the deposit. A new deposit just closes.
    pub fn deposit_delete(&mut self, v: &DepositView) -> Result<()> {
        if v.is_new && !v.saved {
            return Ok(());
        }
        let num = v.deposit.deposit_num;
        if self.db.rows("SELECT COUNT(*) FROM transaction WHERE DepositNum = ?", (num,))?.first().is_some_and(|r| r[0].as_i64() > 0) {
            return not_built("Deleting a deposit attached to an accounting transaction");
        }
        self.db.execute("UPDATE payment SET DepositNum=0 WHERE DepositNum = ?", (num,))?;
        self.db.execute("UPDATE claimpayment SET DepositNum=0 WHERE DepositNum = ?", (num,))?;
        self.db.execute("DELETE FROM deposit WHERE DepositNum = ?", (num,))?;
        Ok(())
    }
}
