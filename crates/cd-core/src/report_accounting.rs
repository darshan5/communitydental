//! Manage > Accounting > Reports: Balance Sheet (FormRpAccountingBalanceSheet) and Profit and Loss
//! (FormRpAccountingProfitLoss), from Accounts.GetAccountTotalByType, and General Ledger Detail (FormRpAccountingGenLedg,
//! from Accounts.GetGeneralLedger), as 24.3's report windows lay them out.
use crate::format::short_date_raw;
use crate::report::{col, col_r, ReportOutput, ReportTable};
use crate::report_daily::num_fmt;
use crate::{Result, Session};
use chrono::{Datelike, NaiveDate};
use cd_model::*;

/// ToString("c0") on the 15-digit value: $1,235, negatives in parentheses.
fn c0(x: f64) -> String {
    let n = num_fmt(x.abs(), 0);
    if x < 0.0 && n.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("(${n})")
    } else {
        format!("${n}")
    }
}

/// ToString("c") on the 15-digit value.
fn c2(x: f64) -> String {
    let n = num_fmt(x.abs(), 2);
    if x < 0.0 && n.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("(${n})")
    } else {
        format!("${n}")
    }
}

fn d(x: NaiveDate) -> String {
    x.format("%Y-%m-%d").to_string()
}

impl Session {
    fn acct_totals(&mut self, sql: &str) -> Result<Vec<(String, f64, bool)>> {
        // Read as text, as 24.3 reads the table.
        Ok(self
            .db
            .rows_text(sql)?
            .iter()
            .map(|r| (r[0].as_str().to_string(), r[1].as_str().parse::<f64>().unwrap_or(0.0), r.get(3).map(|x| x.as_str() == "1").unwrap_or(false)))
            .collect())
    }

    /// Accounts.GetAccountTotalByType as of a date (assets, liabilities, equity with the retained earnings account
    /// carrying every earlier year's income less expenses).
    fn acct_total_as_of(&mut self, as_of: NaiveDate, t: AccountType) -> Result<Vec<(String, f64, bool)>> {
        let sum = if t == AccountType::Asset { "SUM(ROUND(DebitAmt,3)-ROUND(CreditAmt,3))" } else { "SUM(ROUND(CreditAmt,3)-ROUND(DebitAmt,3))" };
        let sql = format!(
            "SELECT Description, {sum} AS SumTotal, AcctType, IsRetainedEarnings,Inactive FROM account, journalentry WHERE account.AccountNum=journalentry.AccountNum AND DateDisplayed <= '{}' AND AcctType={} GROUP BY account.AccountNum HAVING (SumTotal<>0 OR Inactive=0) ORDER BY Description, DateDisplayed ",
            d(as_of),
            t.0
        );
        let mut rows = self.acct_totals(&sql)?;
        if t == AccountType::Equity {
            // GetRE_PreviousYears.
            let first = NaiveDate::from_ymd_opt(as_of.year(), 1, 1).unwrap();
            let re: f64 = self
                .db
                .rows_text(&format!(
                    "SELECT SUM(CreditAmt-DebitAmt) FROM account,journalentry WHERE journalentry.AccountNum=account.AccountNum AND DateDisplayed < '{}' AND (AcctType={} OR AcctType={})",
                    d(first),
                    AccountType::Income.0,
                    AccountType::Expense.0
                ))?
                .first()
                .and_then(|r| r[0].as_str().parse().ok())
                .unwrap_or(0.0);
            if let Some(r) = rows.iter_mut().find(|r| r.2) {
                r.1 += re;
            }
        }
        Ok(rows)
    }

    /// Accounts.NetIncomeThisYear: income less expenses from January 1 of the date's year to the date.
    fn net_income_this_year(&mut self, as_of: NaiveDate) -> Result<f64> {
        let first = NaiveDate::from_ymd_opt(as_of.year(), 1, 1).unwrap();
        let rows = self.db.rows_text(&format!(
            "SELECT SUM(ROUND(CreditAmt,3)), SUM(ROUND(DebitAmt,3)), AcctType FROM journalentry,account WHERE journalentry.AccountNum=account.AccountNum AND DateDisplayed >= '{}' AND DateDisplayed <= '{}' GROUP BY AcctType",
            d(first),
            d(as_of)
        ))?;
        let mut v = 0.0;
        for r in rows {
            if r[2].as_str() == "3" || r[2].as_str() == "4" {
                v += r[0].as_str().parse::<f64>().unwrap_or(0.0);
                v -= r[1].as_str().parse::<f64>().unwrap_or(0.0);
            }
        }
        Ok(v)
    }

    /// FormRpAccountingBalanceSheet's report for a date.
    pub fn report_balance_sheet(&mut self, as_of: NaiveDate) -> Result<ReportOutput> {
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let assets = self.acct_total_as_of(as_of, AccountType::Asset)?;
        let liabilities = self.acct_total_as_of(as_of, AccountType::Liability)?;
        let mut equity = self.acct_total_as_of(as_of, AccountType::Equity)?;
        equity.push(("NetIncomeThisYear".into(), self.net_income_this_year(as_of)?, false));
        let table = |title: &str, rows: &[(String, f64, bool)]| {
            let sum: f64 = rows.iter().map(|r| r.1).sum();
            ReportTable {
                title: title.into(),
                columns: vec![col("Description", 300.0), col_r("Amount", 150.0)],
                rows: rows.iter().map(|r| vec![r.0.clone(), num_fmt(r.1, 0)]).collect(),
                totals: Some(vec![String::new(), num_fmt(sum, 0)]),
            }
        };
        // The group summary: liabilities and equity (the queries of group 0).
        let total: f64 = liabilities.iter().chain(equity.iter()).map(|r| r.1).sum();
        // ReportComplex leaves out queries with no rows, and the group summary when its queries have none.
        let footer = if liabilities.is_empty() && equity.is_empty() { vec![] } else { vec![format!("Total (Equity+Liabilities):\t{}", c0(total))] };
        let tables = [("Assets", &assets), ("Liabilities", &liabilities), ("Equity", &equity)].into_iter().filter(|(_, r)| !r.is_empty()).map(|(t, r)| table(t, r)).collect();
        Ok(ReportOutput { title: "Balance Sheet".into(), subtitles: vec![practice, short_date_raw(as_of)], tables, footer, layout: None, grid: None })
    }

    /// FormRpAccountingProfitLoss's report for a date range.
    pub fn report_profit_loss(&mut self, from: NaiveDate, to: NaiveDate) -> Result<ReportOutput> {
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let range = |s: &mut Session, t: AccountType| -> Result<Vec<(String, f64, bool)>> {
            let sum = if t == AccountType::Expense { "SUM(ROUND(DebitAmt,3)-ROUND(CreditAmt,3))" } else { "SUM(ROUND(CreditAmt,3)-ROUND(DebitAmt,3))" };
            s.acct_totals(&format!(
                "SELECT Description, {sum} SumTotal, AcctType FROM account, journalentry WHERE account.AccountNum=journalentry.AccountNum AND DateDisplayed >= '{}' AND DateDisplayed <= '{}' AND AcctType={} GROUP BY account.AccountNum ORDER BY Description, DateDisplayed ",
                d(from),
                d(to),
                t.0
            ))
        };
        let income = range(self, AccountType::Income)?;
        let expense = range(self, AccountType::Expense)?;
        let table = |title: &str, rows: &[(String, f64, bool)]| {
            let sum: f64 = rows.iter().map(|r| r.1).sum();
            ReportTable {
                title: title.into(),
                columns: vec![col("Description", 300.0), col_r("Amount", 150.0)],
                rows: rows.iter().map(|r| vec![r.0.clone(), num_fmt(r.1, 2)]).collect(),
                totals: Some(vec![String::new(), num_fmt(sum, 2)]),
            }
        };
        // Net income: income less expense (the expense query's summary is negative).
        let net: f64 = income.iter().map(|r| r.1).sum::<f64>() - expense.iter().map(|r| r.1).sum::<f64>();
        let footer = if income.is_empty() && expense.is_empty() { vec![] } else { vec![format!("Net Income:\t{}", c2(net))] };
        let tables = [("Income", &income), ("Expense", &expense)].into_iter().filter(|(_, r)| !r.is_empty()).map(|(t, r)| table(t, r)).collect();
        Ok(ReportOutput { title: "Profit & Loss Statement".into(), subtitles: vec![practice, format!("{} - {}", short_date_raw(from), short_date_raw(to))], tables, footer, layout: None, grid: None })
    }

    /// Accounts.GetRE_PreviousYears: income less expenses before January 1 of the date's year.
    fn re_previous_years(&mut self, date: NaiveDate) -> Result<f64> {
        let first = NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap();
        Ok(self
            .db
            .rows_text(&format!(
                "SELECT SUM(CreditAmt-DebitAmt) FROM account,journalentry WHERE journalentry.AccountNum=account.AccountNum AND DateDisplayed < '{}' AND (AcctType={} OR AcctType={})",
                d(first),
                AccountType::Income.0,
                AccountType::Expense.0
            ))?
            .first()
            .and_then(|r| r[0].as_str().parse().ok())
            .unwrap_or(0.0))
    }

    /// FormRpAccountingGenLedg's report: every account's entries in the range (with the asset, liability and equity
    /// accounts' starting balances dated the last day of the previous year), grouped by account description, with
    /// 24.3's running balance per account (CalcRunningSum) and the earlier years' retained earnings added to the
    /// retained earnings account's rows.
    pub fn report_general_ledger(&mut self, start: NaiveDate, end: NaiveDate) -> Result<ReportOutput> {
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let balance_re = self.re_previous_years(end)?;
        let acct_re: i64 = self.db.rows("SELECT AccountNum FROM account WHERE IsRetainedEarnings=1 ORDER BY AccountNum LIMIT 1", ())?.first().map(|r| r[0].as_i64()).unwrap_or(0);
        let prev_end = NaiveDate::from_ymd_opt(start.year() - 1, 12, 31).unwrap();
        let sql = format!(
            "SELECT DATE('{}') DateDisplayed, '' Memo, '' Splits, '' CheckNumber, startingbals.SumTotal DebitAmt, 0 CreditAmt, '' Balance, startingbals.Description, startingbals.AcctType, startingbals.AccountNum \
             FROM (SELECT account.AccountNum, account.Description, account.AcctType, ROUND(SUM(journalentry.DebitAmt-journalentry.CreditAmt),2) SumTotal FROM account \
             INNER JOIN journalentry ON journalentry.AccountNum=account.AccountNum AND journalentry.DateDisplayed < '{}' AND account.AcctType IN (0,1,2) GROUP BY account.AccountNum) startingbals \
             UNION ALL \
             SELECT journalentry.DateDisplayed, journalentry.Memo, journalentry.Splits, journalentry.CheckNumber, journalentry.DebitAmt, journalentry.CreditAmt, '' Balance, account.Description, account.AcctType, account.AccountNum \
             FROM account LEFT JOIN journalentry ON account.AccountNum=journalentry.AccountNum AND journalentry.DateDisplayed >= '{}' AND journalentry.DateDisplayed <= '{}' \
             ORDER BY AcctType, Description, DateDisplayed;",
            d(prev_end),
            d(start),
            d(start),
            d(end)
        );
        let rows = self.db.rows_text(&sql)?;
        // CalcRunningSum: a blank debit or credit (an account with no entries) shows 0 and leaves the running sum alone.
        let mut running = 0.0f64;
        let mut running_acct = 0i64;
        let mut groups: Vec<(String, Vec<Vec<String>>)> = vec![];
        for r in &rows {
            // NULL comes back blank (an account with no entries in the range).
            let txt = |i: usize| -> Option<String> { Some(r[i].as_str().to_string()) };
            let acct = r[9].as_i64();
            let acct_type = r[8].as_i64();
            let (debit, credit) = (txt(4), txt(5));
            let mut bal = match (debit.as_deref().and_then(|x| x.parse::<f64>().ok()), credit.as_deref().and_then(|x| x.parse::<f64>().ok())) {
                (Some(dv), Some(cv)) if debit.as_deref() != Some("") && credit.as_deref() != Some("") => {
                    if acct != running_acct {
                        running = 0.0;
                    }
                    running_acct = acct;
                    if acct_type == AccountType::Asset.0 || acct_type == AccountType::Expense.0 {
                        running += dv - cv;
                    } else {
                        running += cv - dv;
                    }
                    running
                }
                _ => 0.0,
            };
            if acct == acct_re {
                bal += balance_re;
            }
            // The Debit and Credit columns show the values as the table holds them (double.ToString()).
            let money = |t: &Option<String>| t.as_deref().filter(|x| !x.is_empty()).and_then(|x| x.parse::<f64>().ok()).map(crate::report_daily::dotnet_double).unwrap_or_default();
            let date = txt(0).filter(|x| !x.is_empty()).and_then(|x| NaiveDate::parse_from_str(&x[..x.len().min(10)], "%Y-%m-%d").ok()).map(short_date_raw).unwrap_or_default();
            let cells = vec![date, r[1].as_str().to_string(), r[2].as_str().to_string(), r[3].as_str().to_string(), money(&debit), money(&credit), num_fmt(bal, 2)];
            let desc = r[7].as_str().to_string();
            match groups.last_mut() {
                Some((g, v)) if *g == desc => v.push(cells),
                _ => groups.push((desc, vec![cells])),
            }
        }
        let cols = vec![col("Date", 75.0), col("Memo", 175.0), col("Splits", 175.0), col("Check", 45.0), col("Debit", 70.0), col("Credit", 70.0), col("Balance", 70.0)];
        let tables = groups.into_iter().map(|(title, rows)| ReportTable { title, columns: cols.clone(), rows, totals: None }).collect();
        Ok(ReportOutput { title: "Detail of General Ledger".into(), subtitles: vec![practice, format!("{} - {}", short_date_raw(start), short_date_raw(end))], tables, footer: vec![], layout: None, grid: None })
    }
}
