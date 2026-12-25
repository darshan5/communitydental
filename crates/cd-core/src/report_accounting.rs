//! Manage > Accounting > Reports: Balance Sheet (FormRpAccountingBalanceSheet) and Profit and Loss
//! (FormRpAccountingProfitLoss), from Accounts.GetAccountTotalByType, as 24.3's report windows lay them out.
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
        Ok(ReportOutput { title: "Balance Sheet".into(), subtitles: vec![practice, short_date_raw(as_of)], tables, footer })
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
        Ok(ReportOutput { title: "Profit & Loss Statement".into(), subtitles: vec![practice, format!("{} - {}", short_date_raw(from), short_date_raw(to))], tables, footer })
    }
}
