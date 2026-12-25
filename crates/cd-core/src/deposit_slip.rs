//! The deposit slip (FormDepositEdit's Print and PDF): the first custom DepositSlip sheet, else the internal one,
//! with the DepositNum parameter, filled as SheetFiller.FillFieldsForDepositSlip does.
use crate::format::{name_lf, short_date_raw};
use crate::sheets_fill::{field_from_def, Filled};
use crate::{fail, Result, Session};
use cd_model::*;

/// .NET's ToString("F") (two decimals, no grouping) on a money amount.
fn f2(x: f64) -> String {
    crate::report_daily::num_fmt(x, 2).replace(',', "")
}

/// decimal.ToString("n"): two decimals with grouping (the sums are decimal in 24.3: in cents here).
fn n2_cents(cents: i64) -> String {
    let neg = cents < 0;
    let c = cents.abs();
    let whole = (c / 100).to_string();
    let mut g = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            g.push(',');
        }
        g.push(ch);
    }
    format!("{}{g}.{:02}", if neg { "-" } else { "" }, c % 100)
}

fn cents(x: f64) -> i64 {
    (x * 100.0).round() as i64
}

/// Substring to the column's width, padded right with spaces.
fn col(s: &str, w: usize) -> String {
    let t: String = s.chars().take(w).collect();
    format!("{t:<w$}")
}

impl Session {
    /// FormDepositEdit.ValidateDatePermission before Print and PDF: a new deposit is saved (SaveToDB); an existing one
    /// only when the user may change deposits on the date showing, otherwise it prints without saving.
    pub fn deposit_print_save(&mut self, v: &mut crate::deposits::DepositView, f: &crate::deposits::DepositFields, many_ok: bool) -> Result<Option<String>> {
        let Some(date) = crate::format::parse_short_date(&f.date) else { return fail("Please fix data entry errors first.") };
        if v.is_new {
            return self.deposit_save_db(v, f, many_ok);
        }
        if self.require_dated(EnumPermType::DepositSlips, date, 0, -1.0).is_ok() {
            return self.deposit_save_db(v, f, many_ok);
        }
        Ok(None)
    }

    /// FormDepositEdit.CreateAndFillSheet for a saved deposit.
    pub fn deposit_slip(&mut self, deposit_num: i64) -> Result<Filled> {
        let Some(deposit) = self.db.select_one::<Deposit>(deposit_num)? else { return fail("Deposit does not exist.") };
        let customs = self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (SheetTypeEnum::DepositSlip.0,))?;
        let def = match customs.first() {
            Some(d) => match self.sheet_load(d.sheet_def_num)? {
                Some(s) => s,
                None => return fail("The deposit slip sheet is missing."),
            },
            None => {
                let hq = self.sheets_hq()?;
                match crate::setup_sheets::internal_sheet("DepositSlip", hq) {
                    Some(s) => s,
                    None => return fail("The internal DepositSlip sheet is missing."),
                }
            }
        };
        // SheetUtil.CreateSheet with no patient: the fields in no language.
        let d = &def.def;
        let fields: Vec<SheetField> = def.fields.iter().filter(|f| f.language.trim().is_empty()).map(field_from_def).collect();
        let now = chrono::Local::now().naive_local();
        let now = chrono::NaiveDateTime::new(now.date(), chrono::NaiveTime::from_hms_opt(now.time().hour_(), now.time().minute_(), now.time().second_()).unwrap());
        let sheet = Sheet {
            date_time_sheet: now,
            font_name: d.font_name.clone(),
            font_size: d.font_size,
            height: d.height,
            sheet_type: d.sheet_type,
            width: d.width,
            pat_num: 0,
            description: d.description.clone(),
            is_landscape: d.is_landscape,
            is_multi_page: d.is_multi_page,
            sheet_def_num: d.sheet_def_num,
            has_mobile_layout: d.has_mobile_layout,
            rev_id: d.rev_id,
            ..Default::default()
        };
        let mut f = Filled { sheet, fields, is_new: true, params: vec![("DepositNum".into(), deposit_num.to_string())], ..Default::default() };
        self.fill_deposit_slip(&mut f, &deposit)?;
        // FillFieldsInStaticText, with no patient.
        self.replace_static(&mut f, &Patient::default())?;
        self.sheet_finish(&mut f)?;
        Ok(f)
    }

    /// SheetFiller.FillFieldsForDepositSlip.
    fn fill_deposit_slip(&mut self, f: &mut Filled, deposit: &Deposit) -> Result<()> {
        // Payments.GetForDeposit and ClaimPayments.GetForDeposit (insurance checks of types shown on deposit slips).
        let pats = self.db.select::<Payment>("WHERE DepositNum = ? ORDER BY PayDate, PayNum", (deposit.deposit_num,))?;
        let ins = self.db.query::<ClaimPayment>(
            "SELECT claimpayment.* FROM claimpayment INNER JOIN definition ON claimpayment.PayType = definition.DefNum WHERE DepositNum = ? AND definition.ItemValue = '' ORDER BY CheckDate, ClaimPaymentNum",
            (deposit.deposit_num,),
        )?;
        let has_cash_sum = f.fields.iter().any(|x| x.field_name == "cashSumTotal");
        let cash_type: i64 = self.db.pref("AccountingCashPaymentType")?.unwrap_or_default().parse().unwrap_or(0);
        let mut size = [11usize, 33, 15, 14, 0];
        for p in &pats {
            size[4] = size[4].max(f2(p.pay_amt).len());
        }
        for c in &ins {
            size[4] = size[4].max(f2(c.check_amt).len());
        }
        let mut list: Vec<[String; 5]> = vec![];
        let mut items: Vec<[String; 5]> = vec![];
        let mut cash_sum: i64 = 0;
        for p in &pats {
            let pat = self.db.select_one::<Patient>(p.pat_num)?.unwrap_or_default();
            let row = [
                col(&short_date_raw(p.pay_date), size[0]) + " ",
                col(&name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i), size[1]) + " ",
                col(&p.check_num, size[2]) + " ",
                col(&p.bank_branch, size[3]) + " ",
                format!("{:>w$}", f2(p.pay_amt), w = size[4]),
            ];
            list.push(row.clone());
            if has_cash_sum && p.pay_type == cash_type {
                cash_sum += cents(p.pay_amt);
                continue;
            }
            items.push(row);
        }
        for c in &ins {
            let row = [
                col(&short_date_raw(c.check_date), size[0]) + " ",
                col(&c.carrier_name, size[1]) + " ",
                col(&c.check_num, size[2]) + " ",
                col(&c.bank_branch, size[3]) + " ",
                format!("{:>w$}", f2(c.check_amt), w = size[4]),
            ];
            list.push(row.clone());
            if has_cash_sum && c.pay_type == cash_type {
                continue;
            }
            items.push(row);
        }
        let total: i64 = pats.iter().map(|p| cents(p.pay_amt)).sum::<i64>() + ins.iter().map(|c| cents(c.check_amt)).sum::<i64>();
        for x in f.fields.iter_mut() {
            let name = x.field_name.clone();
            let v = if let Some(n) = name.strip_prefix("checkNumber").and_then(|s| s.parse::<usize>().ok()) {
                match items.get(n.wrapping_sub(1)) {
                    Some(r) if (1..=18).contains(&n) => format!("{:>15}", r[2]),
                    _ => continue,
                }
            } else if let Some(n) = name.strip_prefix("depositItem").and_then(|s| s.parse::<usize>().ok()) {
                match items.get(n.wrapping_sub(1)) {
                    Some(r) if (1..=18).contains(&n) => format!("{:>12}", r[4]),
                    _ => continue,
                }
            } else {
                match name.as_str() {
                    "cashSumTotal" => format!("{:>12}", n2_cents(cash_sum)),
                    "deposit.BankAccountInfo" => deposit.bank_account_info.clone(),
                    "deposit.DateDeposit" => short_date_raw(deposit.date_deposit),
                    "depositList" => {
                        let mut s = format!("{:<12}{:<34}{:<16}{:<15}{}\r\n", "Date", "Name", "Check Number", "Bank-Branch", "Amount");
                        for (i, r) in list.iter().enumerate() {
                            if i > 0 {
                                s += "\r\n";
                            }
                            for c in r {
                                s += c;
                            }
                        }
                        s
                    }
                    "depositTotal" => format!("{:>12}", n2_cents(total)),
                    "depositItemCount" => format!("{:0>2}", items.len() + usize::from(cash_sum > 0)),
                    _ => continue,
                }
            };
            x.field_value = v;
        }
        Ok(())
    }
}

trait Hms {
    fn hour_(&self) -> u32;
    fn minute_(&self) -> u32;
    fn second_(&self) -> u32;
}
impl Hms for chrono::NaiveTime {
    fn hour_(&self) -> u32 {
        chrono::Timelike::hour(self)
    }
    fn minute_(&self) -> u32 {
        chrono::Timelike::minute(self)
    }
    fn second_(&self) -> u32 {
        chrono::Timelike::second(self)
    }
}
