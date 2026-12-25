//! Manage > Accounting: the chart of accounts with balances (FormAccounting, Accounts.GetFullList), an account's
//! window (FrmAccountEdit), its register (FormJournal, JournalEntries.GetForAccount) and transactions
//! (FormTransactionEdit, FormJournalEntryEdit).
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate};

/// decimal.ToString("N"): two decimals with thousands separators.
fn n2(x: f64) -> String {
    crate::supplies::n2(x)
}

/// Accounts.DebitIsPos: debits add to assets and expenses; liabilities, equity and income grow with credits.
fn debit_is_pos(t: AccountType) -> bool {
    !matches!(t, AccountType::Liability | AccountType::Equity | AccountType::Income)
}

fn type_name(t: AccountType) -> &'static str {
    t.name()
}

/// A row of the chart of accounts.
#[derive(Clone, Debug)]
pub struct ChartRow {
    pub account_num: i64,
    /// Type, description, balance, bank number, inactive.
    pub cells: [String; 5],
    pub color: u32,
    /// A dark line under the last account of each type.
    pub line_below: bool,
}

/// A row of an account's register.
#[derive(Clone, Debug)]
pub struct RegisterRow {
    pub transaction_num: i64,
    /// Check number, date, memo, splits, debit, credit, balance, created by, last edited by, cleared.
    pub cells: [String; 10],
}

/// The transaction window's state.
#[derive(Clone, Debug, Default)]
pub struct TransView {
    pub transaction: Transaction,
    pub origin: Option<Account>,
    pub is_new: bool,
    pub can_save: bool,
    /// The simple view (one amount between this account and another) or the compound list of splits.
    pub simple: bool,
    pub entries: Vec<JournalEntry>,
    old: Vec<JournalEntry>,
    pub date: String,
    /// Simple view: the other account, the amount (positive adds to this account), memo and check number.
    pub picked: Option<Account>,
    pub amount: String,
    pub memo: String,
    pub check_number: String,
    pub memo_same: bool,
    pub reconciled: bool,
}


/// FormAccounting.Export_Click: the chart of accounts grid as text, the headings then each row, joined by the
/// delimiter (a tab for .txt, a comma for .csv), each line ended by CRLF as StreamWriter.WriteLine writes it.
/// Headings starting with - or = get a leading space; cells lose CR, LF, tabs and quotes, and in .csv a cell with a
/// comma is quoted.
pub fn accounting_export_text(rows: &[ChartRow], delimiter: &str) -> String {
    let headings = ["Type", "Description", "Balance", "Bank Number", "Inactive"];
    let mut out = String::new();
    let head: Vec<String> = headings.iter().map(|h| if h.starts_with('-') || h.starts_with('=') { format!(" {h}") } else { h.to_string() }).collect();
    out += &head.join(delimiter);
    out += "\r\n";
    for r in rows {
        let cells: Vec<String> = r
            .cells
            .iter()
            .map(|c| {
                let c = c.replace(['\r', '\n', '\t', '"'], "");
                if delimiter == "," && c.contains(',') {
                    format!("\"{c}\"")
                } else {
                    c
                }
            })
            .collect();
        out += &cells.join(delimiter);
        out += "\r\n";
    }
    out
}

impl Session {
    /// Accounts.GetFullList: assets, liabilities and equity with balances as of the date; income and expenses for the
    /// year so far; the retained earnings account with the earlier years' net income.
    pub fn accounting_chart(&mut self, as_of: NaiveDate, show_inactive: bool) -> Result<Vec<ChartRow>> {
        let first_of_year = NaiveDate::from_ymd_opt(as_of.year(), 1, 1).unwrap();
        let re_prev: f64 = self
            .db
            .rows(
                "SELECT SUM(CreditAmt-DebitAmt) FROM account,journalentry WHERE journalentry.AccountNum=account.AccountNum AND DateDisplayed < ? AND (AcctType=? OR AcctType=?)",
                (first_of_year.format("%Y-%m-%d").to_string(), AccountType::Income.0, AccountType::Expense.0),
            )?
            .first()
            .map_or(0.0, |r| r[0].as_f64());
        let inactive = if show_inactive { "" } else { "AND Inactive=0 " };
        let group = "GROUP BY account.AccountNum, account.AcctType, account.Description, account.BankNumber,account.Inactive, account.AccountColor ORDER BY AcctType, Description";
        let a = as_of.format("%Y-%m-%d").to_string();
        let f = first_of_year.format("%Y-%m-%d").to_string();
        let mut rows = vec![];
        let q1 = format!(
            "SELECT account.AcctType, account.Description, account.AccountNum,account.IsRetainedEarnings, SUM(DebitAmt), SUM(CreditAmt), account.BankNumber, account.Inactive, account.AccountColor \
             FROM account LEFT JOIN journalentry ON journalentry.AccountNum=account.AccountNum AND DateDisplayed <= '{a}' WHERE AcctType<=2 {inactive}{group}"
        );
        let q2 = format!(
            "SELECT account.AcctType, account.Description, account.AccountNum,0, SUM(DebitAmt), SUM(CreditAmt), account.BankNumber, account.Inactive, account.AccountColor \
             FROM account LEFT JOIN journalentry ON journalentry.AccountNum=account.AccountNum AND DateDisplayed <= '{a}' AND DateDisplayed >= '{f}' WHERE (AcctType=3 OR AcctType=4) {inactive}{group}"
        );
        for q in [q1, q2] {
            for r in self.db.rows(&q, ())? {
                let t = AccountType(r[0].as_i64());
                // Summed as decimal: in cents.
                let cents = |x: f64| (x * 100.0).round() as i64;
                let (debit, credit) = (cents(r[4].as_f64()), cents(r[5].as_f64()));
                let bal = if r[3].as_i64() != 0 { credit - debit + cents(re_prev) } else if debit_is_pos(t) { debit - credit } else { credit - debit };
                rows.push(ChartRow {
                    account_num: r[2].as_i64(),
                    cells: [type_name(t).into(), r[1].as_str(), n2(bal as f64 / 100.0), r[6].as_str(), if r[7].as_i64() == 0 { String::new() } else { "X".into() }],
                    color: r[8].as_i64() as u32,
                    line_below: false,
                });
            }
        }
        for i in 0..rows.len().saturating_sub(1) {
            rows[i].line_below = rows[i].cells[0] != rows[i + 1].cells[0];
        }
        Ok(rows)
    }

    pub fn accounting_open(&mut self) -> Result<()> {
        self.require(EnumPermType::Accounting)
    }

    /// FrmAccountEdit Save. Ok(Some(question)) asks before renaming an account in use (the splits text of its
    /// transactions after the lock date changes); call again with `rename_ok`.
    pub fn account_save(&mut self, a: &mut Account, new: &Account, rename_ok: bool) -> Result<Option<String>> {
        if new.description.is_empty() {
            return fail("Description is required.");
        }
        let old = a.clone();
        if a.account_num != 0 && a.description != new.description && !rename_ok {
            let used = self.db.rows("SELECT COUNT(*) FROM journalentry WHERE AccountNum = ?", (a.account_num,))?.first().is_some_and(|r| r[0].as_i64() > 0);
            if used {
                return Ok(Some("This will update the Splits column for all Transactions attached to this account that have a date after the Accounting Lock Date. Are you sure you want to continue?".into()));
            }
        }
        a.description = new.description.clone();
        a.acct_type = new.acct_type;
        a.bank_number = new.bank_number.clone();
        a.inactive = new.inactive;
        a.account_color = new.account_color;
        if a.account_num == 0 {
            self.db.insert(a)?;
            return Ok(None);
        }
        self.db.update(a, &old)?;
        if a.description != old.description {
            self.account_rename_splits(a)?;
        }
        Ok(None)
    }

    /// Accounts.Update with a new description: the other entries of its transactions after the lock date show it.
    fn account_rename_splits(&mut self, a: &Account) -> Result<()> {
        let lock = self.db.pref("AccountingLockDate")?.unwrap_or_default();
        let lock = if lock.is_empty() { "0001-01-01".to_string() } else { lock };
        let rows = self.db.rows(
            "SELECT je2.JournalEntryNum,account.Description FROM journalentry INNER JOIN journalentry je2 ON je2.TransactionNum=journalentry.TransactionNum \
             INNER JOIN account ON account.AccountNum=je2.AccountNum WHERE journalentry.AccountNum = ? AND journalentry.DateDisplayed > ? ORDER BY je2.TransactionNum",
            (a.account_num, lock),
        )?;
        let mut entries: Vec<(JournalEntry, String)> = vec![];
        for r in rows {
            if let Some(j) = self.db.select_one::<JournalEntry>(r[0].as_i64())? {
                entries.push((j, r[1].as_str()));
            }
        }
        let mut trans: Vec<i64> = entries.iter().map(|e| e.0.transaction_num).collect();
        trans.dedup();
        let user = self.user.user_num;
        for t in trans {
            let group: Vec<(JournalEntry, String)> = entries.iter().filter(|e| e.0.transaction_num == t).cloned().collect();
            for (j, _) in &group {
                if j.account_num == a.account_num {
                    continue;
                }
                let splits = if group.len() == 2 {
                    a.description.clone()
                } else {
                    let mut s = String::new();
                    for (k, desc) in &group {
                        if k.journal_entry_num == j.journal_entry_num {
                            continue;
                        }
                        let amt = if k.debit_amt > 0.0 { k.debit_amt } else { k.credit_amt };
                        s += &format!("{desc} {}\r\n", n2(amt));
                    }
                    s
                };
                let mut n = j.clone();
                n.splits = splits;
                n.sec_user_num_edit = user;
                self.db.update(&n, j)?;
            }
        }
        Ok(())
    }

    /// Accounts.Delete: not with journal entries or while used in setup.
    pub fn account_delete(&mut self, a: &Account) -> Result<()> {
        if self.db.rows("SELECT COUNT(*) FROM journalentry WHERE AccountNum = ?", (a.account_num,))?.first().is_some_and(|r| r[0].as_i64() > 0) {
            return fail("Not allowed to delete an account with existing journal entries.");
        }
        let n = a.account_num.to_string();
        if self.db.pref("AccountingDepositAccounts")?.unwrap_or_default().split(',').any(|x| x == n)
            || self.db.pref("AccountingIncomeAccount")?.as_deref() == Some(n.as_str())
            || self.db.pref("AccountingCashIncomeAccount")?.as_deref() == Some(n.as_str())
            || self.db.select::<AccountingAutoPay>("", ())?.iter().any(|p| p.pick_list.split(',').any(|x| x == n))
        {
            return fail("Account is in use in the setup section.");
        }
        self.db.execute("DELETE FROM account WHERE AccountNum = ?", (a.account_num,))?;
        Ok(())
    }

    /// FormJournal's dates: from the first of the year (income, expense) or a year before (others), to the date.
    pub fn register_dates(&self, a: &Account, as_of: NaiveDate) -> (String, String) {
        let first = NaiveDate::from_ymd_opt(as_of.year(), 1, 1).unwrap();
        let from = if matches!(a.acct_type, AccountType::Income | AccountType::Expense) { first } else { NaiveDate::from_ymd_opt(as_of.year() - 1, 1, 1).unwrap() };
        (crate::format::short_date_raw(from), crate::format::short_date_raw(as_of))
    }

    /// JournalEntries.GetForAccount and FormJournal.FillGrid: the starting balance, the automatic year-end entries,
    /// the entries in the range, with the running balance and the amount and text filters.
    pub fn register_rows(&mut self, a: &Account, from: &str, to: &str, amt_from: &str, amt_to: &str, find: &str) -> Result<Vec<RegisterRow>> {
        let bad = || crate::Error("Please fix data entry errors first.".into());
        let from = crate::format::parse_short_date(from).ok_or_else(bad)?;
        let to = if to.trim().is_empty() { NaiveDate::from_ymd_opt(9999, 12, 31).unwrap() } else { crate::format::parse_short_date(to).ok_or_else(bad)? };
        let pos = debit_is_pos(a.acct_type);
        let first_from = NaiveDate::from_ymd_opt(from.year(), 1, 1).unwrap();
        let first_to = NaiveDate::from_ymd_opt(to.year(), 1, 1).unwrap();
        let d = |x: NaiveDate| x.format("%Y-%m-%d").to_string();
        let ie = matches!(a.acct_type, AccountType::Income | AccountType::Expense);
        let mut sql = "SELECT SUM(ROUND(CreditAmt,3)), SUM(ROUND(DebitAmt,3)) FROM journalentry WHERE AccountNum = ? AND DateDisplayed < ?".to_string();
        if ie {
            sql += &format!(" AND DateDisplayed >= '{}'", d(first_from));
        }
        let r = self.db.rows(&sql, (a.account_num, d(from)))?;
        let (credit, debit) = r.first().map_or((0.0, 0.0), |r| (r[0].as_f64(), r[1].as_f64()));
        let mut start = if pos { debit - credit } else { credit - debit };
        if a.is_retained_earnings {
            start += self
                .db
                .rows(
                    "SELECT SUM(ROUND(CreditAmt,3))-SUM(ROUND(DebitAmt,3)) FROM journalentry,account WHERE journalentry.AccountNum=account.AccountNum AND (account.AcctType=? OR account.AcctType=?) AND DateDisplayed < ?",
                    (AccountType::Income.0, AccountType::Expense.0, d(first_from)),
                )?
                .first()
                .map_or(0.0, |r| r[0].as_f64());
        }
        let mut list: Vec<JournalEntry> = vec![];
        let mut sb = JournalEntry { memo: "(starting balance)".into(), date_displayed: if from.year() > 1880 { from - chrono::Duration::days(1) } else { cd_model::table::MIN_DATE }, ..Default::default() };
        if (pos && start >= 0.0) || (!pos && start < 0.0) {
            sb.debit_amt = start.abs();
        } else {
            sb.credit_amt = start.abs();
        }
        list.push(sb);
        let auto = |s: &mut Session, sql: &str, args: (i64, i64, String, String), credit_pos: bool| -> Result<Vec<JournalEntry>> {
            let mut out = vec![];
            for r in s.db.rows(sql, args)? {
                let amount = r[0].as_f64();
                let year = r[1].as_i64() as i32;
                let mut j = JournalEntry { memo: "(auto)".into(), date_displayed: NaiveDate::from_ymd_opt(year, 12, 31).unwrap(), ..Default::default() };
                if (amount > 0.0) == credit_pos {
                    j.credit_amt = amount.abs();
                } else {
                    j.debit_amt = amount.abs();
                }
                out.push(j);
            }
            Ok(out)
        };
        if a.is_retained_earnings {
            list.extend(auto(
                self,
                "SELECT SUM(ROUND(CreditAmt,3))-SUM(ROUND(DebitAmt,3)) AS Amount, YEAR(journalentry.DateDisplayed) AS yearDis FROM journalentry,account WHERE journalentry.AccountNum=account.AccountNum AND (account.AcctType=? OR account.AcctType=?) AND DateDisplayed < ? AND DateDisplayed >= ? GROUP BY yearDis",
                (AccountType::Income.0, AccountType::Expense.0, d(first_to), d(first_from)),
                true,
            )?);
        }
        if ie {
            let sql = format!(
                "SELECT SUM(ROUND(CreditAmt,3))-SUM(ROUND(DebitAmt,3)) AS Amount, YEAR(DateDisplayed) AS yearDis FROM journalentry WHERE AccountNum = {} AND ? = ? AND DateDisplayed < ? AND DateDisplayed >= ? GROUP BY yearDis",
                a.account_num
            );
            list.extend(auto(self, &sql, (0, 0, d(first_to), d(first_from)), false)?);
        }
        list.extend(self.db.select::<JournalEntry>("WHERE AccountNum = ? AND DateDisplayed >= ? AND DateDisplayed <= ? ORDER BY DateDisplayed", (a.account_num, d(from), d(to)))?);
        // OrderBy(DateDisplayed).ThenByDescending(AccountNum): the auto entries after the others on a date.
        list.sort_by(|x, y| x.date_displayed.cmp(&y.date_displayed).then(y.account_num.cmp(&x.account_num)));
        let users: std::collections::HashMap<i64, String> = self.db.select::<Userod>("", ())?.into_iter().map(|u| (u.user_num, u.user_name)).collect();
        let parse_amt = |t: &str| if t.trim().is_empty() { Some(0.0) } else { t.trim().replace(',', "").parse::<f64>().ok() };
        let fa = parse_amt(amt_from).unwrap_or(0.0);
        let fb = parse_amt(amt_to).unwrap_or(0.0);
        let mut bal_cents: i64 = 0;
        let mut out = vec![];
        for (i, j) in list.iter().enumerate() {
            let delta = ((j.debit_amt - j.credit_amt) * 100.0).round() as i64;
            bal_cents += if pos { delta } else { -delta };
            if i == 0 && bal_cents == 0 {
                continue;
            }
            if amt_to.trim().is_empty() {
                if fa != 0.0 && fa != j.credit_amt && fa != j.debit_amt {
                    continue;
                }
            } else {
                let between = |x: f64| x >= fa && x <= fb;
                if (!between(j.credit_amt) && j.debit_amt == 0.0) || (!between(j.debit_amt) && j.credit_amt == 0.0) {
                    continue;
                }
            }
            let fu = find.to_uppercase();
            if !find.is_empty() && [&j.memo, &j.check_number, &j.splits].iter().all(|x| !x.to_uppercase().contains(&fu)) {
                continue;
            }
            let name = |n: i64| users.get(&n).cloned().unwrap_or_default();
            out.push(RegisterRow {
                transaction_num: j.transaction_num,
                cells: [
                    j.check_number.clone(),
                    crate::format::short_date_raw(j.date_displayed),
                    j.memo.clone(),
                    j.splits.clone(),
                    if i == 0 || j.debit_amt == 0.0 { String::new() } else { n2(j.debit_amt) },
                    if i == 0 || j.credit_amt == 0.0 { String::new() } else { n2(j.credit_amt) },
                    n2(bal_cents as f64 / 100.0),
                    name(j.sec_user_num_entry),
                    name(j.sec_user_num_edit),
                    if j.reconcile_num == 0 { String::new() } else { "X".into() },
                ],
            });
        }
        Ok(out)
    }

    /// Add Entry in the register: a new transaction (inserted now, deleted on Cancel).
    pub fn transaction_new(&mut self, origin: &Account) -> Result<TransView> {
        let today = self.today();
        self.require_dated(EnumPermType::AccountingCreate, today, 0, -1.0)?;
        let mut t = Transaction { user_num: self.user.user_num, sec_user_num_edit: self.user.user_num, ..Default::default() };
        self.db.insert(&mut t)?;
        let mut v = TransView { transaction: t, origin: Some(origin.clone()), is_new: true, can_save: true, simple: true, date: crate::format::short_date_raw(today), ..Default::default() };
        self.trans_fill_simple(&mut v, vec![])?;
        Ok(v)
    }

    /// Double-click a register row: its transaction (auto entries can't be edited).
    pub fn transaction_open(&mut self, num: i64, origin: &Account) -> Result<TransView> {
        if num == 0 {
            return fail("Cannot edit auto entries.");
        }
        let Some(t) = self.db.select_one::<Transaction>(num)? else { return fail("Cannot edit this transaction since it was removed by another user.") };
        let entries = self.db.select::<JournalEntry>("WHERE TransactionNum = ? ORDER BY JournalEntryNum", (num,))?;
        let date = entries.first().map_or(self.today(), |j| j.date_displayed);
        let can_save = self.require_dated(EnumPermType::AccountingEdit, date, 0, -1.0).is_ok();
        let reconciled = entries.iter().any(|j| j.reconcile_num != 0);
        let mut v = TransView { transaction: t, origin: Some(origin.clone()), can_save, date: crate::format::short_date_raw(date), old: entries.clone(), reconciled, ..Default::default() };
        if reconciled || entries.len() > 2 || (entries.len() == 2 && entries[0].memo != entries[1].memo) {
            v.simple = false;
            v.entries = entries;
            v.memo_same = v.entries.windows(2).all(|w| w[0].memo == w[1].memo);
        } else {
            v.simple = true;
            self.trans_fill_simple(&mut v, entries)?;
        }
        Ok(v)
    }

    /// FillSimple: the other account, the amount as this account sees it, memo and check number.
    fn trans_fill_simple(&mut self, v: &mut TransView, entries: Vec<JournalEntry>) -> Result<()> {
        let origin = v.origin.clone().unwrap_or_default();
        let pos = debit_is_pos(origin.acct_type);
        v.entries.clear();
        if entries.is_empty() {
            v.picked = None;
            v.amount.clear();
            v.memo.clear();
            return Ok(());
        }
        let signed = |j: &JournalEntry| if pos { if j.debit_amt > 0.0 { j.debit_amt } else { -j.credit_amt } } else if j.debit_amt > 0.0 { -j.debit_amt } else { j.credit_amt };
        if entries.len() == 1 {
            let j = &entries[0];
            let mut amt = signed(j);
            if j.account_num != origin.account_num {
                amt = -amt;
            }
            v.amount = n2(amt);
            v.picked = if j.account_num == 0 || j.account_num == origin.account_num { None } else { self.db.select_one::<Account>(j.account_num)? };
            v.memo = j.memo.clone();
            v.check_number = j.check_number.clone();
            return Ok(());
        }
        let (mine, other) = if entries[0].account_num == origin.account_num { (&entries[0], &entries[1]) } else { (&entries[1], &entries[0]) };
        v.amount = n2(signed(mine));
        v.picked = if other.account_num == 0 { None } else { self.db.select_one::<Account>(other.account_num)? };
        v.memo = mine.memo.clone();
        if !mine.check_number.is_empty() {
            v.check_number = mine.check_number.clone();
        }
        if !other.check_number.is_empty() {
            v.check_number = other.check_number.clone();
        }
        Ok(())
    }

    /// The Simple box: to compound (CreateTwoEntries) or back to simple (24.3's checks).
    pub fn transaction_set_simple(&mut self, v: &mut TransView, simple: bool, note_ok: bool) -> Result<Option<String>> {
        if simple {
            if v.entries.len() > 2 {
                return fail("Not allowed to switch to simple view when there are more then two entries.");
            }
            if v.entries.len() == 2 && v.entries[0].memo != v.entries[1].memo && !note_ok {
                return Ok(Some("Note might be lost. Continue?".into()));
            }
            let e = std::mem::take(&mut v.entries);
            self.trans_fill_simple(v, e)?;
            v.simple = true;
        } else {
            self.trans_two_entries(v);
            v.simple = false;
            v.memo_same = true;
        }
        Ok(None)
    }

    /// CreateTwoEntries: the simple view's amount as this account's entry and the other account's.
    fn trans_two_entries(&mut self, v: &mut TransView) {
        let origin = v.origin.clone().unwrap_or_default();
        let date = crate::format::parse_short_date(&v.date).unwrap_or(self.today());
        let amt: f64 = v.amount.trim().replace(',', "").parse().unwrap_or(0.0);
        let pos = debit_is_pos(origin.acct_type);
        let mut a = JournalEntry { transaction_num: v.transaction.transaction_num, date_displayed: date, account_num: origin.account_num, memo: v.memo.clone(), check_number: v.check_number.clone(), ..Default::default() };
        if amt > 0.0 {
            if pos {
                a.debit_amt = amt;
            } else {
                a.credit_amt = amt;
            }
        } else if amt < 0.0 {
            if pos {
                a.credit_amt = -amt;
            } else {
                a.debit_amt = -amt;
            }
        }
        if !v.is_new {
            if let Some(o) = v.old.first() {
                a.sec_user_num_entry = o.sec_user_num_entry;
                a.sec_date_t_entry = o.sec_date_t_entry;
                a.journal_entry_num = o.journal_entry_num;
            }
        }
        let mut b = JournalEntry {
            transaction_num: v.transaction.transaction_num,
            date_displayed: date,
            debit_amt: a.credit_amt,
            credit_amt: a.debit_amt,
            account_num: v.picked.as_ref().map_or(0, |p| p.account_num),
            memo: v.memo.clone(),
            check_number: v.check_number.clone(),
            ..Default::default()
        };
        if !v.is_new && v.old.len() > 1 {
            b.sec_user_num_entry = v.old[1].sec_user_num_entry;
            b.sec_date_t_entry = v.old[1].sec_date_t_entry;
            b.journal_entry_num = v.old[1].journal_entry_num;
        }
        v.entries = vec![a, b];
    }

    /// FormJournalEntryEdit's Save checks, then the split is added or changed (the memo spread when Memo Same).
    pub fn journal_entry_set(&mut self, v: &mut TransView, index: Option<usize>, account: Option<&Account>, debit: &str, credit: &str, memo: &str, check: &str) -> Result<()> {
        let p = |t: &str| if t.trim().is_empty() { Some(0.0) } else { t.trim().replace(',', "").parse::<f64>().ok() };
        let (Some(d), Some(c)) = (p(debit), p(credit)) else { return fail("Please fix data entry errors first.") };
        if d < 0.0 || c < 0.0 {
            return fail("Both amounts not allowed to be less than 0.");
        }
        if d == 0.0 && c == 0.0 {
            return fail("One amount must be filled in.");
        }
        if d > 0.0 && c > 0.0 {
            return fail("Only one amount can be filled in.");
        }
        let Some(account) = account.filter(|a| a.account_num != 0) else { return fail("Please select an account.") };
        let mut j = match index {
            Some(i) => v.entries[i].clone(),
            None => JournalEntry { transaction_num: v.transaction.transaction_num, ..Default::default() },
        };
        j.account_num = account.account_num;
        j.debit_amt = d;
        j.credit_amt = c;
        j.memo = memo.into();
        j.check_number = check.into();
        match index {
            Some(i) => v.entries[i] = j,
            None => v.entries.push(j),
        }
        if v.memo_same {
            for e in v.entries.iter_mut() {
                e.memo = memo.into();
            }
        }
        Ok(())
    }

    /// The compound view's totals: debits and credits.
    pub fn transaction_totals(v: &TransView) -> (String, String) {
        let d: f64 = v.entries.iter().map(|j| j.debit_amt).sum();
        let c: f64 = v.entries.iter().map(|j| j.credit_amt).sum();
        (n2(d), n2(c))
    }

    /// FormTransactionEdit Save: the entries with their splits text, the transaction, the entry.
    pub fn transaction_save(&mut self, v: &mut TransView) -> Result<()> {
        let date = crate::format::parse_short_date(&v.date).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        let perm = if v.is_new { EnumPermType::AccountingCreate } else { EnumPermType::AccountingEdit };
        self.require_dated(perm, date, 0, -1.0)?;
        if v.simple {
            if !v.amount.trim().is_empty() && v.amount.trim().replace(',', "").parse::<f64>().is_err() {
                return fail("Please fix data entry errors first.");
            }
            if v.picked.is_none() {
                return fail("Please select an account first.");
            }
            self.trans_two_entries(v);
        } else {
            let (d, c) = Self::transaction_totals(v);
            if d != c {
                return fail("Debits and Credits must be equal.");
            }
            if v.entries.iter().any(|j| j.account_num == 0) {
                return fail("Accounts must be selected for each entry first.");
            }
        }
        let descs: std::collections::HashMap<i64, String> = self.db.select::<Account>("", ())?.into_iter().map(|a| (a.account_num, a.description)).collect();
        let n = v.entries.len();
        let snapshot = v.entries.clone();
        for (i, j) in v.entries.iter_mut().enumerate() {
            j.date_displayed = date;
            let mut splits = String::new();
            for (k, o) in snapshot.iter().enumerate() {
                if i == k {
                    continue;
                }
                if !splits.is_empty() {
                    splits += "\r\n";
                }
                splits += &descs.get(&o.account_num).cloned().unwrap_or_default();
                if n < 3 {
                    continue;
                }
                if o.credit_amt > 0.0 {
                    splits += &format!("  {}", n2(o.credit_amt));
                } else if o.debit_amt > 0.0 {
                    splits += &format!("  {}", n2(o.debit_amt));
                }
            }
            j.splits = splits;
        }
        // JournalEntries.UpdateList.
        if v.entries.iter().any(|j| j.debit_amt < 0.0 || j.credit_amt < 0.0) {
            return fail("Error. Credit and debit must both be positive.");
        }
        let user = self.user.clone();
        for o in &v.old {
            match v.entries.iter().find(|j| j.journal_entry_num != 0 && j.journal_entry_num == o.journal_entry_num) {
                None => {
                    self.db.execute("DELETE FROM journalentry WHERE JournalEntryNum = ?", (o.journal_entry_num,))?;
                }
                Some(j) => {
                    if j.account_num != o.account_num || j.date_displayed != o.date_displayed || j.debit_amt != o.debit_amt || j.credit_amt != o.credit_amt || j.memo != o.memo || j.splits != o.splits || j.check_number != o.check_number {
                        let mut n = j.clone();
                        n.sec_user_num_edit = user.user_num;
                        self.db.update(&n, o)?;
                    }
                }
            }
        }
        for j in v.entries.iter_mut() {
            if j.journal_entry_num == 0 {
                j.sec_user_num_entry = user.user_num;
                j.sec_user_num_edit = user.user_num;
                self.db.insert(j)?;
            }
        }
        let previous = v.transaction.sec_date_t_edit;
        let old_t = self.db.select_one::<Transaction>(v.transaction.transaction_num)?.unwrap_or_default();
        v.transaction.sec_user_num_edit = user.user_num;
        let t = v.transaction.clone();
        self.db.update(&t, &old_t)?;
        let tot: f64 = v.entries.iter().map(|j| j.debit_amt).sum();
        let origin = v.origin.as_ref().map(|a| a.description.clone());
        let mut text = crate::format::short_date_raw(date);
        if let Some(o) = &origin {
            text += &format!(" {o}");
        }
        text += &format!(" {}", crate::format::currency(tot));
        if v.is_new {
            security_log::write_full(&mut self.db, &user, EnumPermType::AccountingCreate, 0, &text, t.transaction_num, cd_model::table::MIN_DATETIME)?;
        } else {
            security_log::write_full(&mut self.db, &user, EnumPermType::AccountingEdit, 0, &text, t.transaction_num, previous)?;
        }
        v.old = v.entries.clone();
        v.is_new = false;
        Ok(())
    }

    /// Delete after "Delete this entire transaction?" (not when on a locked reconcile).
    /// The transaction window's source lines (FormTransactionEdit_Load): the attached deposit as "date  amount" and the
    /// attached payment as "patient date amount"; blank when none.
    pub fn transaction_sources(&mut self, v: &TransView) -> Result<(String, String)> {
        let dep = match self.db.select_one::<Deposit>(v.transaction.deposit_num)? {
            Some(d) if v.transaction.deposit_num != 0 => format!("{}  {}", crate::format::short_date_raw(d.date_deposit), crate::format::currency(d.amount)),
            _ => String::new(),
        };
        let pay = match self.db.select_one::<Payment>(v.transaction.pay_num)? {
            Some(p) if v.transaction.pay_num != 0 => {
                let pat = self.db.select_one::<Patient>(p.pat_num)?.unwrap_or_default();
                format!("{} {} {}", crate::format::name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i), crate::format::short_date_raw(p.pay_date), crate::format::currency(p.pay_amt))
            }
            _ => String::new(),
        };
        Ok((dep, pay))
    }

    /// FormDeposits in selection mode (Deposits.GetUnattached): the deposits no transaction is attached to, by date.
    pub fn deposits_unattached(&mut self) -> Result<Vec<Deposit>> {
        Ok(self.db.select::<Deposit>("WHERE NOT EXISTS(SELECT * FROM transaction WHERE deposit.DepositNum=transaction.DepositNum) ORDER BY DateDeposit", ())?)
    }

    /// butAttachDep: attaches the picked deposit (or detaches when one is attached). Saved with the transaction.
    pub fn transaction_attach_deposit(v: &mut TransView, deposit_num: i64) {
        v.transaction.deposit_num = deposit_num;
    }

    /// butAttachPay: the payment can only be detached (24.3 has no way to attach one from here).
    pub fn transaction_detach_payment(v: &mut TransView) {
        v.transaction.pay_num = 0;
    }

    pub fn transaction_delete(&mut self, v: &TransView) -> Result<()> {
        let num = v.transaction.transaction_num;
        let mut text = String::new();
        if !v.is_new {
            let entries = self.db.select::<JournalEntry>("WHERE TransactionNum = ? ORDER BY JournalEntryNum", (num,))?;
            let descs: std::collections::HashMap<i64, String> = self.db.select::<Account>("", ())?.into_iter().map(|a| (a.account_num, a.description)).collect();
            text = format!("Deleted: {} ", entries.first().map_or(String::new(), |j| crate::format::short_date_raw(j.date_displayed)));
            let mut tot = 0.0;
            for (i, j) in entries.iter().enumerate() {
                tot += j.debit_amt;
                if i > 0 {
                    text += ", ";
                }
                text += &descs.get(&j.account_num).cloned().unwrap_or_default();
            }
            text += &format!(". {}", crate::format::currency(tot));
        }
        let locked = self.db.rows("SELECT COUNT(*) FROM journalentry INNER JOIN reconcile ON reconcile.ReconcileNum=journalentry.ReconcileNum WHERE journalentry.TransactionNum = ? AND reconcile.IsLocked=1", (num,))?.first().is_some_and(|r| r[0].as_i64() > 0);
        if locked {
            return fail("Not allowed to delete transactions because it is attached to a reconcile that is locked.");
        }
        self.db.execute("DELETE FROM journalentry WHERE TransactionNum = ?", (num,))?;
        if v.transaction.transaction_invoice_num != 0 {
            self.db.execute("DELETE FROM transactioninvoice WHERE TransactionInvoiceNum = ?", (v.transaction.transaction_invoice_num,))?;
        }
        self.db.execute("DELETE FROM transaction WHERE TransactionNum = ?", (num,))?;
        if !v.is_new {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::AccountingEdit, 0, &text, 0)?;
        }
        Ok(())
    }

    /// Cancel on a new transaction: it goes away.
    pub fn transaction_cancel(&mut self, v: &TransView) -> Result<()> {
        if v.is_new {
            self.db.execute("DELETE FROM journalentry WHERE TransactionNum = ?", (v.transaction.transaction_num,))?;
            self.db.execute("DELETE FROM transaction WHERE TransactionNum = ?", (v.transaction.transaction_num,))?;
        }
        Ok(())
    }

    /// FormAccountPick: the active accounts by type and description.
    pub fn account_pick_list(&mut self) -> Result<Vec<Account>> {
        Ok(self.db.select::<Account>("WHERE Inactive = 0 ORDER BY AcctType, Description", ())?)
    }
}

/// The reconcile window (FormReconcileEdit).
#[derive(Clone, Debug, Default)]
pub struct RecView {
    pub reconcile: Reconcile,
    pub is_new: bool,
    pub entries: Vec<JournalEntry>,
    pub date: String,
    pub start: String,
    pub end: String,
    pub locked: bool,
    pub find_amount: String,
}

impl Session {
    /// FormReconciles: the account's reconciles by date (date, ending balance).
    pub fn reconcile_list(&mut self, account_num: i64) -> Result<Vec<Reconcile>> {
        Ok(self.db.select::<Reconcile>("WHERE AccountNum = ? ORDER BY DateReconcile", (account_num,))?)
    }

    /// Add: a reconcile dated today, inserted now (removed again if the window is cancelled).
    pub fn reconcile_new(&mut self, account_num: i64) -> Result<RecView> {
        let mut r = Reconcile { date_reconcile: self.today(), account_num, ..Default::default() };
        self.db.insert(&mut r)?;
        let mut v = self.reconcile_open(r)?;
        v.is_new = true;
        Ok(v)
    }

    pub fn reconcile_open(&mut self, r: Reconcile) -> Result<RecView> {
        let mut v = RecView { date: crate::format::short_date_raw(r.date_reconcile), start: n2(r.starting_bal), end: n2(r.ending_bal), locked: r.is_locked, reconcile: r, ..Default::default() };
        self.reconcile_reload(&mut v)?;
        Ok(v)
    }

    /// JournalEntries.GetForReconcile: the entries on this reconcile, plus the uncleared ones while unlocked.
    fn reconcile_reload(&mut self, v: &mut RecView) -> Result<()> {
        let r = &v.reconcile;
        let sql = if v.locked { "WHERE AccountNum = ? AND (ReconcileNum = ?) ORDER BY DateDisplayed" } else { "WHERE AccountNum = ? AND (ReconcileNum = ? OR ReconcileNum=0) ORDER BY DateDisplayed" };
        v.entries = self.db.select::<JournalEntry>(sql, (r.account_num, r.reconcile_num))?;
        Ok(())
    }

    /// FillGrid: check number, date, deposits, withdrawals, cleared; the yellow rows matching the amount looked for;
    /// the sum of what is cleared and the target (ending minus starting balance).
    pub fn reconcile_rows(v: &RecView) -> (Vec<([String; 5], bool)>, String, String) {
        let mut cents: i64 = 0;
        let find = if v.find_amount.is_empty() { None } else { Some(v.find_amount.trim().parse::<f64>().unwrap_or(0.0)) };
        let mut rows = vec![];
        for j in &v.entries {
            if j.reconcile_num != 0 {
                cents += ((j.debit_amt - j.credit_amt) * 100.0).round() as i64;
            }
            let hit = find.is_some_and(|f| (f == 0.0 && j.credit_amt == 0.0 && j.debit_amt == 0.0) || (f != 0.0 && (f == j.credit_amt || f == j.debit_amt)));
            rows.push((
                [
                    j.check_number.clone(),
                    crate::format::short_date_raw(j.date_displayed),
                    if j.debit_amt == 0.0 { String::new() } else { n2(j.debit_amt) },
                    if j.credit_amt == 0.0 { String::new() } else { n2(j.credit_amt) },
                    if j.reconcile_num == 0 { String::new() } else { "X".into() },
                ],
                hit,
            ));
        }
        let p = |t: &str| t.trim().replace(',', "").parse::<f64>().unwrap_or(0.0);
        let target = n2(p(&v.end) - p(&v.start));
        (rows, n2(cents as f64 / 100.0), target)
    }

    /// A click in the X column: the entry cleared or uncleared (not while locked).
    pub fn reconcile_toggle(v: &mut RecView, i: usize) {
        if v.locked {
            return;
        }
        let num = v.reconcile.reconcile_num;
        if let Some(j) = v.entries.get_mut(i) {
            j.reconcile_num = if j.reconcile_num == 0 { num } else { 0 };
        }
    }

    /// JournalEntries.SaveList: the uncleared rows set to 0 and the cleared ones to this reconcile.
    fn reconcile_save_list(&mut self, v: &RecView) -> Result<()> {
        let num = v.reconcile.reconcile_num;
        let list = |f: &dyn Fn(&JournalEntry) -> bool| v.entries.iter().filter(|j| f(j)).map(|j| j.journal_entry_num.to_string()).collect::<Vec<_>>().join(",");
        let un = list(&|j: &JournalEntry| j.reconcile_num == 0);
        if !un.is_empty() {
            self.db.execute(&format!("UPDATE journalentry SET ReconcileNum=0 WHERE JournalEntryNum IN ({un})"), ())?;
        }
        let on = list(&|j: &JournalEntry| j.reconcile_num == num);
        if !on.is_empty() {
            self.db.execute(&format!("UPDATE journalentry SET ReconcileNum={num} WHERE JournalEntryNum IN ({on})"), ())?;
        }
        Ok(())
    }

    /// The Locked box: locking needs the target to match the sum; the list is saved and reloaded.
    pub fn reconcile_set_locked(&mut self, v: &mut RecView, locked: bool) -> Result<()> {
        if locked {
            let (_, sum, target) = Self::reconcile_rows(v);
            if sum != target {
                return fail("Target change must match sum of transactions.");
            }
        }
        v.locked = locked;
        self.reconcile_save_list(v)?;
        self.reconcile_reload(v)
    }

    pub fn reconcile_save(&mut self, v: &mut RecView) -> Result<()> {
        let bad = || crate::Error("Please fix data entry errors first.".into());
        let date = crate::format::parse_short_date(&v.date).ok_or_else(bad)?;
        let p = |t: &str| if t.trim().is_empty() { Some(0.0) } else { t.trim().replace(',', "").parse::<f64>().ok() };
        let (Some(start), Some(end)) = (p(&v.start), p(&v.end)) else { return Err(bad()) };
        let old = self.db.select_one::<Reconcile>(v.reconcile.reconcile_num)?.unwrap_or_default();
        v.reconcile.date_reconcile = date;
        v.reconcile.starting_bal = start;
        v.reconcile.ending_bal = end;
        v.reconcile.is_locked = v.locked;
        let r = v.reconcile.clone();
        self.db.update(&r, &old)?;
        self.reconcile_save_list(v)?;
        v.is_new = false;
        Ok(())
    }

    /// Delete: not while locked; Ok(Some(question)) when entries are cleared on it ("This entire Reconcile will be
    /// deleted.  Are you sure you want to delete?"); call again with `sure`.
    pub fn reconcile_delete(&mut self, v: &mut RecView, sure: bool) -> Result<Option<String>> {
        if v.locked {
            return fail("Reconcile is locked. Unlock first to delete.");
        }
        let cleared = self.db.rows("SELECT COUNT(*) FROM journalentry WHERE AccountNum = ? AND ReconcileNum = ?", (v.reconcile.account_num, v.reconcile.reconcile_num))?.first().is_some_and(|r| r[0].as_i64() > 0);
        if cleared && !sure {
            return Ok(Some("This entire Reconcile will be deleted.  Are you sure you want to delete?".into()));
        }
        self.reconcile_detach_and_delete(v)?;
        Ok(None)
    }

    fn reconcile_detach_and_delete(&mut self, v: &mut RecView) -> Result<()> {
        for j in v.entries.iter_mut() {
            j.reconcile_num = 0;
        }
        self.reconcile_save_list(v)?;
        if self.db.rows("SELECT COUNT(*) FROM journalentry WHERE ReconcileNum = ?", (v.reconcile.reconcile_num,))?.first().is_some_and(|r| r[0].as_i64() > 0) {
            return fail("Not allowed to delete a Reconcile with existing journal entries.");
        }
        self.db.execute("DELETE FROM reconcile WHERE ReconcileNum = ?", (v.reconcile.reconcile_num,))?;
        Ok(())
    }

    /// Closing a new reconcile without Save: its entries come off and it goes away.
    pub fn reconcile_cancel(&mut self, v: &mut RecView) -> Result<()> {
        if v.is_new {
            self.reconcile_detach_and_delete(v)?;
        }
        Ok(())
    }
}

/// FormAccountingSetup's choices.
#[derive(Clone, Debug, Default)]
pub struct AcctSetup {
    pub deposit_accounts: Vec<i64>,
    pub income_account: i64,
    pub cash_income_account: i64,
    pub auto_pays: Vec<AccountingAutoPay>,
}

impl Session {
    pub fn accounting_setup(&mut self) -> Result<AcctSetup> {
        let deps = self.db.pref("AccountingDepositAccounts")?.unwrap_or_default();
        let num = |s: &mut Session, p: &str| -> Result<i64> { Ok(s.db.pref(p)?.and_then(|x| x.parse().ok()).unwrap_or(0)) };
        Ok(AcctSetup {
            deposit_accounts: deps.split(',').filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect(),
            income_account: num(self, "AccountingIncomeAccount")?,
            cash_income_account: num(self, "AccountingCashIncomeAccount")?,
            auto_pays: self.db.select::<AccountingAutoPay>("ORDER BY AccountingAutoPayNum", ())?,
        })
    }

    /// AccountingAutoPays.GetPickListDesc.
    pub fn auto_pay_desc(&mut self, a: &AccountingAutoPay) -> Result<String> {
        let mut out = vec![];
        for n in a.pick_list.split(',').filter(|x| !x.is_empty()) {
            let d = self.db.select_one::<Account>(n.parse::<i64>().unwrap_or(0))?.map(|a| a.description).unwrap_or_default();
            out.push(d);
        }
        Ok(out.join("\r\n"))
    }

    /// FormAccountingAutoPayEdit's checks.
    pub fn auto_pay_check(pay_type: i64, accounts: &[i64]) -> Result<()> {
        if pay_type == 0 {
            return fail("Please select a pay type first.");
        }
        if accounts.is_empty() {
            return fail("Please add at least one account to the pick list first.");
        }
        Ok(())
    }

    /// Save: the deposit, income and cash income accounts, and the auto pays (deleted and inserted again, as
    /// AccountingAutoPays.SaveList does).
    pub fn accounting_setup_save(&mut self, s: &AcctSetup) -> Result<()> {
        let set = |x: &mut Session, name: &str, v: String| -> Result<()> {
            if x.db.pref(name)?.as_deref() != Some(v.as_str()) {
                x.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v, name.to_string()))?;
            }
            Ok(())
        };
        set(self, "AccountingDepositAccounts", s.deposit_accounts.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))?;
        set(self, "AccountingIncomeAccount", s.income_account.to_string())?;
        self.db.execute("DELETE FROM accountingautopay", ())?;
        for a in &s.auto_pays {
            let mut n = AccountingAutoPay { accounting_auto_pay_num: 0, ..a.clone() };
            self.db.insert(&mut n)?;
        }
        set(self, "AccountingCashIncomeAccount", s.cash_income_account.to_string())?;
        Ok(())
    }

    /// Lock: the accounting lock date (SecurityAdmin), with its entry.
    pub fn accounting_lock_date(&mut self) -> Result<String> {
        self.require(EnumPermType::SecurityAdmin)?;
        let d = self.db.pref("AccountingLockDate")?.and_then(|x| NaiveDate::parse_from_str(&x, "%Y-%m-%d").ok());
        Ok(d.filter(|d| d.year() > 1880).map(crate::format::short_date_raw).unwrap_or_default())
    }

    pub fn accounting_lock_save(&mut self, text: &str) -> Result<()> {
        // POut.Date(PIn.Date(text),false): blank is 0001-01-01.
        let v = if text.trim().is_empty() {
            "0001-01-01".to_string()
        } else {
            crate::format::parse_short_date(text).ok_or_else(|| crate::Error("Please fix error first.".into()))?.format("%Y-%m-%d").to_string()
        };
        if self.db.pref("AccountingLockDate")?.as_deref() != Some(v.as_str()) {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'AccountingLockDate'", (v,))?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::SecurityAdmin, 0, "Accounting Lock Changed", 0)
    }
}
