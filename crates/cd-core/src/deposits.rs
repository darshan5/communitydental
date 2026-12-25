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
    /// Accounting: the deposit accounts offered for a new deposit (the first chosen), or the account an existing
    /// deposit went into with its date and amount ("Deposited into Account").
    pub deposit_accounts: Vec<(i64, String)>,
    pub deposit_account: usize,
    pub deposited_into: Option<String>,
    /// ShowAutoDeposit: the Auto Deposit definitions offered (DefCat AutoDeposit, not hidden) and the one chosen (the
    /// deposit's own when it is among them); empty when the setting is off.
    pub auto_accounts: Vec<(i64, String)>,
    pub auto_account: Option<usize>,
    /// comboClinic (new deposits, clinics on): "All" (0) and the user's clinics; None hides it.
    pub clinics: Option<Vec<(i64, String)>>,
    /// The clinic chosen: 0 is All (IsAllSelected), otherwise the clinic whose payments are listed.
    pub clinic: i64,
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
        match soft.as_str() {
            "1" if self.db.pref("QuickBooksDepositAccounts")?.unwrap_or_default() != "" && self.db.pref("QuickBooksIncomeAccount")?.unwrap_or_default() != "" => {
                return not_built("Deposits linked to QuickBooks");
            }
            "2" => return not_built("Deposits with QuickBooks Online"),
            _ => {}
        }
        Ok(())
    }

    /// Manage > Deposits (FormDeposits): every deposit by date, with its date and amount cells.
    pub fn deposit_list(&mut self) -> Result<Vec<(Deposit, Vec<String>)>> {
        let clinics = if crate::clinics_more::on(&mut self.db)? { Some(vec![crate::clinics::current()]) } else { None };
        self.deposit_list_for(clinics.as_deref())
    }

    /// FormDeposits.FillGrid: with clinics on, Deposits.GetForClinics for the clinics chosen (none chosen is the
    /// current clinic), a Clinic column with the clinic's abbreviation ("(None)" for unassigned, "(n)" for several);
    /// only deposits with payments show, as 24.3's inner join leaves the others out.
    pub fn deposit_list_for(&mut self, clinic_nums: Option<&[i64]>) -> Result<Vec<(Deposit, Vec<String>)>> {
        if let Some(nums) = clinic_nums {
            let today = self.today();
            self.require_dated(EnumPermType::DepositSlips, today, 0, -1.0)?;
            let nums: Vec<i64> = if nums.is_empty() { vec![crate::clinics::current()] } else { nums.to_vec() };
            let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT deposit.DepositNum,(CASE COUNT(DISTINCT COALESCE(clinic.ClinicNum,0)) WHEN 1 THEN COALESCE(clinic.Abbr,'(None)') ELSE CONCAT('(',COUNT(DISTINCT COALESCE(clinic.ClinicNum,0)),')') END) AS ClinicAbbr \
                 FROM deposit INNER JOIN ( SELECT DISTINCT DepositNum,ClinicNum FROM payment WHERE DepositNum!=0 AND ClinicNum IN ({list}) \
                 UNION SELECT DISTINCT DepositNum,ClinicNum FROM claimpayment INNER JOIN definition ON claimpayment.PayType=definition.DefNum AND definition.ItemValue='' \
                 WHERE DepositNum!=0 AND ClinicNum IN ({list}) ) PayInfo ON PayInfo.DepositNum=deposit.DepositNum \
                 LEFT JOIN clinic ON clinic.ClinicNum=PayInfo.ClinicNum GROUP BY deposit.DepositNum ORDER BY deposit.DateDeposit"
            );
            let mut out = vec![];
            for r in self.db.rows_text(&sql)? {
                if let Some(d) = self.db.select_one::<Deposit>(r[0].as_i64())? {
                    let cells = vec![crate::format::short_date_raw(d.date_deposit), format!("{:.2}", d.amount), format!(" {}", r[1].as_str())];
                    out.push((d, cells));
                }
            }
            return Ok(out);
        }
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
        let mut bank = self.db.pref("PracticeBankNumber")?.unwrap_or_default();
        let clinics_on = crate::clinics_more::on(&mut self.db)?;
        let current = crate::clinics::current();
        // butAdd_Click: with clinics on, the current clinic's bank number when there is such a clinic.
        if clinics_on {
            if let Some(c) = self.db.select_one::<Clinic>(current)? {
                bank = c.bank_number;
            }
        }
        let deposit = Deposit { date_deposit: today, bank_account_info: bank, ..Default::default() };
        let start = self.db.pref("DateDepositsStarted")?.and_then(|x| NaiveDate::parse_from_str(&x, "%Y-%m-%d").ok()).unwrap_or(cd_model::table::MIN_DATE);
        let defs = |s: &mut Session, cat: DefCat| -> Result<Vec<(Def, bool)>> {
            Ok(s.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,))?.into_iter().filter(|d| d.item_value.is_empty()).map(|d| (d, true)).collect())
        };
        let pay_types = defs(self, DefCat::PaymentTypes)?;
        let deposit_accounts = self.deposit_accounts_linked()?;
        let ins_types = defs(self, DefCat::InsurancePaymentType)?;
        let mut v = DepositView { old: deposit.clone(), deposit, is_new: true, can_edit: true, pay_types, ins_types, deposit_accounts, ..Default::default() };
        if clinics_on {
            // comboClinic: All when the current clinic is headquarters, otherwise the current clinic.
            let user = self.user.clone();
            let mut list = vec![(0, "All".to_string())];
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            v.clinics = Some(list);
            v.clinic = current;
        }
        let f = DepositFields {
            date: crate::format::short_date_raw(today),
            date_start: crate::format::short_date_raw(start),
            bank: v.deposit.bank_account_info.clone(),
            ..Default::default()
        };
        self.deposit_auto_accounts(&mut v)?;
        self.deposit_fill(&mut v, start)?;
        Ok((v, f))
    }

    /// The Auto Deposit combo (comboDepositAccountNum) when ShowAutoDeposit is on: the definitions, with the
    /// deposit's own selected (SetSelectedDefNum: nothing selected when it isn't among them).
    fn deposit_auto_accounts(&mut self, v: &mut DepositView) -> Result<()> {
        if self.db.pref("ShowAutoDeposit")?.as_deref() != Some("1") {
            return Ok(());
        }
        v.auto_accounts = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::AutoDeposit.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        v.auto_account = v.auto_accounts.iter().position(|a| a.0 == v.deposit.deposit_account_num);
        Ok(())
    }

    /// Double-click a deposit: what is on it, read only but for the date, bank account, memo and batch.
    pub fn deposit_open(&mut self, deposit_num: i64) -> Result<(DepositView, DepositFields)> {
        self.deposit_checks()?;
        let Some(d) = self.db.select_one::<Deposit>(deposit_num)? else { return fail("Deposit does not exist.") };
        // Transactions.GetAttachedToDeposit: the asset account it went into.
        let mut deposited_into = None;
        if let Some(t) = self.db.select::<Transaction>("WHERE DepositNum = ? LIMIT 1", (deposit_num,))?.into_iter().next() {
            for j in self.db.select::<JournalEntry>("WHERE TransactionNum = ? ORDER BY JournalEntryNum", (t.transaction_num,))? {
                let Some(a) = self.db.select_one::<Account>(j.account_num)? else { continue };
                if a.acct_type != AccountType::Asset {
                    continue;
                }
                deposited_into = Some(format!("{}  {} {}", a.description, crate::format::short_date_raw(j.date_displayed), crate::format::currency(j.debit_amt)));
                break;
            }
        }
        let can_edit = self.require_dated(EnumPermType::DepositSlips, d.date_deposit, 0, -1.0).is_ok();
        let f = DepositFields { date: crate::format::short_date_raw(d.date_deposit), bank: d.bank_account_info.clone(), memo: d.memo.clone(), batch: d.batch.clone(), ..Default::default() };
        let mut v = DepositView { old: d.clone(), deposit: d, can_edit, saved: true, deposited_into, ..Default::default() };
        self.deposit_auto_accounts(&mut v)?;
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
            // GetForDeposit(dateStart, clinicNum, payTypes): the clinic filter only when one clinic is chosen.
            let (pclin, cclin) = if v.clinic != 0 { (format!("AND ClinicNum={} ", v.clinic), format!(" AND ClinicNum={}", v.clinic)) } else { (String::new(), String::new()) };
            v.pats = if pt.is_empty() {
                vec![]
            } else {
                self.db.select::<Payment>(&format!("WHERE DepositNum = 0 AND PayDate >= ? {pclin}AND ({}) ORDER BY PayDate,PayNum", pt.iter().map(|x| format!("PayType={x}")).collect::<Vec<_>>().join(" OR ")), (d.clone(),))?
            };
            v.ins = if it.is_empty() {
                vec![]
            } else {
                self.claim_payments_where(&format!("DepositNum = 0 AND definition.ItemValue='' AND CheckDate >= '{d}'{cclin} AND PayType IN ({}) AND IsPartial=0 AND CheckAmt!=0", it.join(",")))?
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
        // The practice's bank number, or with clinics on and one clinic chosen that clinic's.
        f.bank = self.db.pref("PracticeBankNumber")?.unwrap_or_default();
        if crate::clinics_more::on(&mut self.db)? && v.clinic != 0 {
            f.bank = self.db.select_one::<Clinic>(v.clinic)?.map(|c| c.bank_number).unwrap_or_default();
        }
        let s = start.format("%Y-%m-%d").to_string();
        if self.db.pref("DateDepositsStarted")?.as_deref() != Some(s.as_str()) {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'DateDepositsStarted'", (s,))?;
        }
        Ok(())
    }

    /// Save (SaveToDB and butSave_Click). Ok(Some(question)) asks "No more than 32 items will fit on a deposit slip.
    /// Continue anyway?" (Yes calls again with `many_ok`).
    pub fn deposit_save(&mut self, v: &mut DepositView, f: &DepositFields, many_ok: bool) -> Result<Option<String>> {
        self.deposit_save_inner(v, f, many_ok, true)
    }

    /// SaveToDB alone (before Print or PDF): the deposit saved and, when new, its payments and checks attached; no
    /// log entry and no accounting transaction (those come with Save).
    pub fn deposit_save_db(&mut self, v: &mut DepositView, f: &DepositFields, many_ok: bool) -> Result<Option<String>> {
        self.deposit_save_inner(v, f, many_ok, false)
    }

    fn deposit_save_inner(&mut self, v: &mut DepositView, f: &DepositFields, many_ok: bool, finish: bool) -> Result<Option<String>> {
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
        if let Some(a) = v.auto_account.and_then(|i| v.auto_accounts.get(i)) {
            d.deposit_account_num = a.0;
        }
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
        if !v.is_new && !finish {
            return Ok(None);
        }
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
        if !finish {
            return Ok(None);
        }
        // Deposits linked to accounting: a transaction from the deposit account chosen to the income account.
        if !v.deposit_accounts.is_empty() && d.amount > 0.0 {
            let income = self.db.pref("AccountingIncomeAccount")?.and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
            let dep_acct = v.deposit_accounts.get(v.deposit_account).map_or(0, |x| x.0);
            let desc = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Account>(n)?.map(|a| a.description).unwrap_or_default()) };
            let mut t = Transaction { deposit_num: d.deposit_num, user_num: user.user_num, sec_user_num_edit: user.user_num, ..Default::default() };
            self.db.insert(&mut t)?;
            let mut a = JournalEntry {
                account_num: dep_acct,
                check_number: "DEP".into(),
                date_displayed: d.date_deposit,
                debit_amt: d.amount,
                memo: "Deposit".into(),
                splits: desc(self, income)?,
                transaction_num: t.transaction_num,
                sec_user_num_entry: user.user_num,
                sec_user_num_edit: user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut a)?;
            let mut b = JournalEntry {
                account_num: income,
                date_displayed: d.date_deposit,
                credit_amt: d.amount,
                memo: "Deposit".into(),
                splits: desc(self, dep_acct)?,
                transaction_num: t.transaction_num,
                sec_user_num_entry: user.user_num,
                sec_user_num_edit: user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut b)?;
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
        // An accounting transaction: only within two days of its entry and while not reconciled; deleted with it.
        if let Some(t) = self.db.select::<Transaction>("WHERE DepositNum = ? LIMIT 1", (num,))?.into_iter().next() {
            if t.date_time_entry < self.db.now()? - chrono::Duration::days(2) {
                return fail("Not allowed to delete.  This deposit is already attached to an accounting transaction.  You will need to detach it from within the accounting section of the program.");
            }
            if self.db.rows("SELECT COUNT(*) FROM journalentry WHERE TransactionNum = ? AND ReconcileNum != 0", (t.transaction_num,))?.first().is_some_and(|r| r[0].as_i64() > 0) {
                return fail("Not allowed to delete.  This deposit is attached to an accounting transaction that has been reconciled.  You will need to detach it from within the accounting section of the program.");
            }
            self.db.execute("DELETE FROM journalentry WHERE TransactionNum = ?", (t.transaction_num,))?;
            self.db.execute("DELETE FROM transaction WHERE TransactionNum = ?", (t.transaction_num,))?;
        }
        self.db.execute("UPDATE payment SET DepositNum=0 WHERE DepositNum = ?", (num,))?;
        self.db.execute("UPDATE claimpayment SET DepositNum=0 WHERE DepositNum = ?", (num,))?;
        self.db.execute("DELETE FROM deposit WHERE DepositNum = ?", (num,))?;
        Ok(())
    }
}

impl Session {
    /// Accounts.DepositsLinked (this program's accounting): the deposit accounts offered, or none.
    fn deposit_accounts_linked(&mut self) -> Result<Vec<(i64, String)>> {
        if self.db.pref("AccountingSoftware")?.as_deref().is_some_and(|x| x != "0") {
            return Ok(vec![]);
        }
        let deps = self.db.pref("AccountingDepositAccounts")?.unwrap_or_default();
        let income = self.db.pref("AccountingIncomeAccount")?.and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
        if deps.is_empty() || income == 0 {
            return Ok(vec![]);
        }
        let mut out = vec![];
        for n in deps.split(',').filter_map(|x| x.parse::<i64>().ok()) {
            // Accounts.GetDescript.
            let d = self.db.select_one::<Account>(n)?.map(|a| a.description).unwrap_or_default();
            out.push((n, d));
        }
        Ok(out)
    }
}
