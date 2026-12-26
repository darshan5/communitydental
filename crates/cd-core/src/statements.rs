//! Patient statements as 24.3 makes them from the Account module's Statement button (ControlAccount
//! toolBarButStatement_Click / PrintStatement): the statement (Statements.GenerateStatement) inserted, its data set
//! (AccountModules.GetAccount for a statement: the ledger per patient or intermingled with balances forward, the
//! patient balances, the payment plans, the future appointments and the misc values), the Statement sheet filled
//! (SheetFiller.FillFieldsForStatement) with its grids (StatementMain, StatementAging, StatementEnclosed and the
//! payment plan grids, SheetDataTableUtil), the PDF made and saved to the patient's images as a document
//! attached to the statement, and the statement production rows synced (StatementProds.SyncForStatement).
pub mod data;
pub mod limited_custom;
pub mod options;

use crate::account::AccountRow;
use crate::format::{currency, short_date};
use crate::sheets_fill::{field_from_def, Filled};
use crate::sheets_print::grid::{Col, ColAlign, Grid, Row, Title};
use crate::sheets_print::{self, Mode, PField};
use crate::{fail, setup_sheets, Result, Session};
use cd_model::*;
pub use data::StmtData;

/// .NET's ToString("F") / ("f"): 1234.50.
fn f2(x: f64) -> String {
    crate::account::f2(x)
}

impl Session {
    /// Statements.GenerateStatement for the Account module (in person, the whole family): sent today, the dates
    /// from the account's date boxes, else BillingDefaultsLastDays (or the last zero balance with
    /// BillingShowTransSinceBalZero), the guarantor's balance and estimate as they stand (before aging).
    pub fn statement_generate(&mut self, pat_num: i64, date_start: Option<chrono::NaiveDate>, date_end: Option<chrono::NaiveDate>, mode: StatementMode) -> Result<Statement> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let today = self.today();
        let mut st = Statement {
            pat_num: pat.guarantor,
            date_sent: today,
            is_sent: true,
            mode,
            intermingled: self.db.pref("BillingDefaultsIntermingle")?.as_deref() == Some("1"),
            statement_type: "NotSet".into(),
            date_range_to: date_end.unwrap_or(today),
            date_range_from: cd_model::table::MIN_DATE,
            ..Default::default()
        };
        if let Some(d) = date_start {
            st.date_range_from = d;
        } else {
            let days: i64 = self.db.pref("BillingDefaultsLastDays")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            if days > 0 {
                st.date_range_from = today - chrono::Duration::days(days);
            }
            if self.db.pref("BillingShowTransSinceBalZero")?.as_deref() == Some("1") {
                let guar = self.db.select_one::<Patient>(st.pat_num)?.map_or(st.pat_num, |p| p.guarantor);
                if let Some((_, _, Some(zero))) = self.date_balance_began(Some(vec![guar]))?.into_iter().next() {
                    if chrono::Datelike::year(&zero) > 1880 {
                        st.date_range_from = zero;
                    }
                }
            }
        }
        if let Some(g) = self.db.select_one::<Patient>(pat.guarantor)? {
            st.is_bal_valid = true;
            st.bal_total = g.bal_total;
            st.ins_est = g.ins_est;
        }
        Ok(st)
    }

    /// SheetUtil.GetStatementSheetDef: the sheet the statement's kind defaults to (SheetsDefaultStatement and
    /// the others), else the internal Statement.
    pub fn statement_sheet_def(&mut self, st: &Statement) -> Result<setup_sheets::Sheet> {
        let pref = if st.is_receipt {
            "SheetsDefaultReceipt"
        } else if st.is_invoice {
            "SheetsDefaultInvoice"
        } else if st.statement_type == "LimitedStatement" {
            "SheetsDefaultLimited"
        } else {
            "SheetsDefaultStatement"
        };
        let v: i64 = self.db.pref(pref)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        if v != 0 {
            if let Some(s) = self.sheet_load(v)? {
                return Ok(s);
            }
        }
        let hq = self.sheets_hq()?;
        match setup_sheets::internal_sheet("Statement", hq) {
            Some(s) => Ok(s),
            None => fail("The internal Statement sheet is missing."),
        }
    }

    /// SheetUtil.CreateSheet (the payment options left out when the statement hides them) and
    /// SheetFiller.FillFields for a statement.
    pub fn statement_sheet(&mut self, st: &Statement, data: &StmtData) -> Result<Filled> {
        let def = self.statement_sheet_def(st)?;
        let Some(pat) = self.db.select_one::<Patient>(st.pat_num)? else { return fail("The patient no longer exists.") };
        let has_lang = def.fields.iter().any(|f| f.language == pat.language);
        let fields: Vec<SheetField> = def
            .fields
            .iter()
            .filter(|f| if has_lang { f.language == pat.language } else { f.language.trim().is_empty() })
            .filter(|f| !(st.hide_payment && (f.is_payment_option || f.field_name == "StatementEnclosed" || f.field_name == "StatementAging")))
            .map(field_from_def)
            .collect();
        let d = &def.def;
        let sheet = Sheet {
            date_time_sheet: chrono::Local::now().naive_local(),
            font_name: d.font_name.clone(),
            font_size: d.font_size,
            height: d.height,
            width: d.width,
            sheet_type: d.sheet_type,
            pat_num: st.pat_num,
            description: d.description.clone(),
            is_landscape: d.is_landscape,
            is_multi_page: d.is_multi_page,
            sheet_def_num: d.sheet_def_num,
            ..Default::default()
        };
        let mut f = Filled { sheet, fields, is_new: true, ..Default::default() };
        self.fill_statement(&mut f, st, data)?;
        self.replace_static(&mut f, &pat)?;
        Ok(f)
    }

    /// SheetFiller.FillFieldsForStatement (en-US).
    fn fill_statement(&mut self, f: &mut Filled, st: &Statement, data: &StmtData) -> Result<()> {
        let pat_num = if st.super_family != 0 { st.super_family } else { st.pat_num };
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let Some(guar) = self.db.select_one::<Patient>(pat.guarantor)? else { return fail("The patient no longer exists.") };
        let (labels, values) = self.statement_totals(st, data, &pat, &guar)?;
        let pref = |s: &mut Session, n: &str| -> Result<String> { Ok(s.db.pref(n)?.unwrap_or_default()) };
        let use_chart = pref(self, "StatementAccountsUseChartNumber")? == "1";
        let show_return = pref(self, "StatementShowReturnAddress")? == "1";
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let clinic = if clinics_on && guar.clinic_num != 0 { self.db.select_one::<Clinic>(guar.clinic_num)? } else { None };
        let practice = [
            pref(self, "PracticeTitle")?,
            pref(self, "PracticeAddress")?,
            pref(self, "PracticeAddress2")?,
            pref(self, "PracticeCity")?,
            pref(self, "PracticeST")?,
            pref(self, "PracticeZip")?,
            pref(self, "PracticePhone")?,
        ];
        let enclosed = self.statement_enclosed(st, data, &guar)?;
        let pay_plan_due: f64 = data.misc_value("payPlanDue").parse().unwrap_or(0.0);
        for x in f.fields.iter_mut() {
            let v: Option<String> = match x.field_name.as_str() {
                "accountNumber" => Some(format!("Account Number {}", if use_chart { guar.chart_number.clone() } else { guar.pat_num.to_string() })),
                "futureAppointments" => {
                    let mut s = String::new();
                    if !st.is_receipt && !st.is_invoice {
                        if !data.appts.is_empty() {
                            s = "Scheduled Appointments:".into();
                        }
                        for (d, _) in &data.appts {
                            s += &format!("\r\n{d}");
                        }
                    }
                    Some(s)
                }
                "statement.NoteBold" => Some(st.note_bold.clone()),
                "statement.Note" => Some(st.note.clone()),
                "totalLabel" => Some(labels[0].clone()),
                "insEstLabel" => Some(labels[1].clone()),
                "balanceLabel" => Some(labels[2].clone()),
                "invoicePaymentLabel" => Some(labels[3].clone()),
                "invoiceTotalLabel" => Some(labels[4].clone()),
                "totalValue" => Some(values[0].clone()),
                "insEstValue" => Some(values[1].clone()),
                "balanceValue" => Some(values[2].clone()),
                "amountDueValue" => Some(currency(enclosed.0.parse::<f64>().unwrap_or(0.0))),
                "payPlanAmtDueValue" => Some(if st.statement_type == "LimitedStatement" { "N/A".into() } else { currency(pay_plan_due) }),
                "invoicePaymentValue" => Some(values[3].clone()),
                "invoiceTotalValue" => Some(values[4].clone()),
                "invoicePayPlanValue" => Some(values[5].clone()),
                "invoicePayPlanLabel" => Some(labels[5].clone()),
                "statementReceiptInvoice" => Some(if st.is_invoice {
                    format!("INVOICE #{}", st.statement_num)
                } else if st.is_receipt {
                    "RECEIPT".into()
                } else if st.statement_type == "LimitedStatement" {
                    "STATEMENT (Limited)".into()
                } else {
                    "STATEMENT".into()
                }),
                "returnAddress" => Some(if !show_return {
                    String::new()
                } else if let Some(c) = &clinic {
                    let mut s = format!("{}\r\n{}\r\n", c.description, c.address);
                    if !c.address2.is_empty() {
                        s += &format!("{}\r\n", c.address2);
                    }
                    s += &format!("{}, {} {}\r\n", c.city, c.state, c.zip);
                    s += &format!("{}\r\n", if c.phone.len() == 10 { crate::setup_provs::phone_reformat(&c.phone) } else { c.phone.clone() });
                    s
                } else {
                    let mut s = format!("{}\r\n{}\r\n", practice[0], practice[1]);
                    if !practice[2].is_empty() {
                        s += &format!("{}\r\n", practice[2]);
                    }
                    s += &format!("{}, {} {}\r\n", practice[3], practice[4], practice[5]);
                    s += &format!("{}\r\n", if practice[6].len() == 10 { crate::setup_provs::phone_reformat(&practice[6]) } else { practice[6].clone() });
                    s
                }),
                "billingAddress" => {
                    let mut s = if st.single_patient { format!("{}\r\n", name_fl_no_pref(&pat)) } else { format!("{}\r\n", name_fl_formal(&guar)) };
                    s += &format!("{}\r\n", guar.address);
                    if !guar.address2.is_empty() {
                        s += &format!("{}\r\n", guar.address2);
                    }
                    let city_state = format!("{}, {}", guar.city, guar.state).trim_matches(|c| c == ',' || c == ' ').to_string();
                    s += format!("{} {}", city_state, guar.zip).trim();
                    if !guar.country.trim().is_empty() {
                        if !(guar.city.clone() + &guar.state + &guar.zip).trim().is_empty() {
                            s += "\r\n";
                        }
                        s += &guar.country;
                    }
                    Some(s)
                }
                "practiceTitle" => Some(practice[0].clone()),
                "statementIsCopy" => Some(if st.is_invoice_copy { "COPY".into() } else { String::new() }),
                "statementIsTaxReceipt" => Some(if st.is_receipt { "KEEP THIS RECEIPT FOR INCOME TAX PURPOSES".into() } else { String::new() }),
                "practiceAddress" => Some(if practice[2].is_empty() { practice[1].clone() } else { format!("{}\r\n{}", practice[1], practice[2]) }),
                "practiceCityStateZip" => Some(format!("{}, {}  {}", practice[3], practice[4], practice[5])),
                "statement.DateSent" => Some(crate::format::short_date_raw(st.date_sent)),
                "ProviderLegendAUS" => Some(String::new()),
                "StatementNum" => Some(format!("{} #{}", x.field_value, st.statement_num)),
                _ => None,
            };
            if let Some(v) = v {
                x.field_value = v;
            }
        }
        Ok(())
    }

    /// totInsBalLabsHelper / totInsBalValsHelper (not super family statements).
    fn statement_totals(&mut self, st: &Statement, data: &StmtData, pat: &Patient, guar: &Patient) -> Result<([String; 6], [String; 6])> {
        let dont_subtract = self.db.pref("BalancesDontSubtractIns")?.as_deref() == Some("1");
        let mut labels: [String; 6] = Default::default();
        let mut values: [String; 6] = Default::default();
        let all_rows = || data.accounts.iter().flat_map(|(_, rs)| rs.iter());
        if st.is_invoice {
            labels[0] = "Procedures:".into();
            labels[1] = "Adjustments:".into();
            labels[5] = "Pay Plan Charges:".into();
            labels[2] = "Total:".into();
            labels[3] = if self.db.pref("InvoicePaymentsGridShowNetProd")?.as_deref() == Some("1") { "Payments & WriteOffs".into() } else { "Payments:".into() };
            labels[4] = "Balance Remaining:".into();
            let (mut adj, mut procs, mut plan) = (0.0, 0.0, 0.0);
            for r in all_rows() {
                if r.adj_num != 0 {
                    adj -= r.credits_d;
                    adj += r.charges_d;
                } else if r.pay_plan_charge_num != 0 {
                    plan += r.charges_d;
                } else {
                    procs += r.charges_d;
                }
            }
            let payments: f64 = self.invoice_payments(st)?.iter().map(|r| r[6].parse::<f64>().unwrap_or(0.0)).sum();
            values[0] = currency(procs);
            values[1] = currency(adj);
            values[2] = currency(procs + adj + plan);
            values[3] = currency(payments);
            values[4] = currency(payments + procs + adj + plan);
            values[5] = currency(plan);
            return Ok((labels, values));
        }
        if dont_subtract {
            labels[0] = if st.super_family != 0 { "Sum of Balances:".into() } else { "Balance:".into() };
        } else if st.super_family != 0 {
            labels[0] = "Sum of Totals:".into();
            labels[1] = "-Sum of Ins Estimates:".into();
            labels[2] = "=Sum of Balances:".into();
        } else {
            labels[0] = "Total:".into();
            labels[1] = "-Ins Estimate:".into();
            labels[2] = "=Balance:".into();
        }
        if st.statement_type == "LimitedStatement" {
            let rows: Vec<&AccountRow> = all_rows().collect();
            let only_charges = rows.iter().filter(|r| r.pay_plan_charge_num != 0).count() == rows.len();
            let total: f64 = rows
                .iter()
                .filter(|r| r.adj_num != 0 || r.proc_num != 0 || r.pay_num != 0 || r.claim_payment || (r.pay_plan_charge_num != 0 && only_charges))
                .map(|r| r.charges_d - r.credits_d)
                .sum();
            values[0] = currency(total);
            if !dont_subtract {
                let ins: f64 = data.misc.iter().filter(|(d, _)| d == "patInsEst").map(|(_, v)| v.parse::<f64>().unwrap_or(0.0)).sum();
                values[1] = currency(ins);
                values[2] = currency(total - ins);
            }
            return Ok((labels, values));
        }
        // Super family statements: the super family's guarantors that allow super billing.
        let super_guars = if st.super_family != 0 && !st.single_patient {
            self.db.query::<Patient>(&format!("SELECT DISTINCT * FROM patient WHERE SuperFamily={} AND PatStatus!=4 AND PatNum=Guarantor", st.super_family), ())?
        } else {
            vec![]
        };
        if dont_subtract {
            labels[0] = if st.super_family != 0 { "Sum of Balances:".into() } else { "Balance:".into() };
            values[0] = currency(if st.single_patient {
                pat.est_balance
            } else if st.super_family != 0 {
                super_guars.iter().filter(|x| x.has_super_billing && x.bal_total > 0.0).map(|x| x.bal_total).sum()
            } else {
                guar.bal_total
            });
        } else {
            if st.super_family != 0 {
                labels[0] = "Sum of Totals:".into();
                labels[1] = "-Sum of Ins Estimates:".into();
                labels[2] = "=Sum of Balances:".into();
            } else {
                labels[0] = "Total:".into();
                labels[1] = "-Ins Estimate:".into();
                labels[2] = "=Balance:".into();
            }
            if st.single_patient {
                // The last patInsEst row (24.3 loops over them all).
                let ins: f64 = data.misc.iter().filter(|(d, _)| d == "patInsEst").last().map(|(_, v)| v.parse().unwrap_or(0.0)).unwrap_or(0.0);
                values[0] = currency(pat.est_balance);
                values[1] = currency(ins);
                values[2] = currency(pat.est_balance - ins);
            } else if st.super_family != 0 {
                let guars: Vec<&Patient> = super_guars.iter().filter(|x| x.has_super_billing && x.bal_total - x.ins_est >= 0.0).collect();
                let bal: f64 = guars.iter().map(|x| x.bal_total).sum();
                let ins: f64 = guars.iter().map(|x| x.ins_est).sum();
                values[0] = currency(bal);
                values[1] = currency(ins);
                values[2] = currency(bal - ins);
            } else {
                values[0] = currency(guar.bal_total);
                values[1] = currency(guar.ins_est);
                values[2] = currency(guar.bal_total - guar.ins_est);
            }
        }
        Ok((labels, values))
    }

    /// SheetDataTableUtil.GetTable_StatementEnclosed: (amount due, date due, "").
    fn statement_enclosed(&mut self, st: &Statement, data: &StmtData, guar: &Patient) -> Result<(String, String, String)> {
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.trim().parse().ok()).unwrap_or(1);
        let subtract = self.db.pref("BalancesDontSubtractIns")?.as_deref() != Some("1");
        let mut bal = 0.0;
        if st.super_family != 0 {
            // Each super billing guarantor's balance, those at or below zero left out.
            let head_guar = self.db.select_one::<Patient>(st.super_family)?.map(|p| p.guarantor).unwrap_or(0);
            let sf = self.db.select_one::<Patient>(head_guar)?.map(|p| p.super_family).unwrap_or(0);
            for g in self.db.query::<Patient>(&format!("SELECT DISTINCT * FROM patient WHERE SuperFamily={sf} AND PatStatus!=4 AND PatNum=Guarantor"), ())?.iter().filter(|g| g.has_super_billing) {
                let cur = if subtract { g.bal_total - g.ins_est } else { g.bal_total };
                if cur > 0.0 {
                    bal += cur;
                }
            }
        } else {
            bal = guar.bal_total;
            if subtract {
                bal -= guar.ins_est;
            }
        }
        if version == 1 {
            bal += data.misc.iter().filter(|(d, _)| d == "payPlanDue").map(|(_, v)| v.parse::<f64>().unwrap_or(0.0)).sum::<f64>();
        }
        let amount = if st.statement_type == "LimitedStatement" {
            // The statement's own rows: adjustments, procedures, payments, claim payments, and payment plan charges
            // when they're all there is; less the insurance estimates unless BalancesDontSubtractIns.
            let rows: Vec<&AccountRow> = data.accounts.iter().flat_map(|(_, rs)| rs.iter()).collect();
            let only_charges = rows.iter().filter(|x| x.pay_plan_charge_num != 0).count() == rows.len();
            let total: f64 = rows
                .iter()
                .filter(|x| x.adj_num != 0 || x.proc_num != 0 || x.pay_num != 0 || x.claim_payment || (x.pay_plan_charge_num != 0 && only_charges))
                .map(|x| x.charges_d - x.credits_d)
                .sum();
            if !subtract {
                currency(total)
            } else {
                let ins: f64 = data.misc.iter().filter(|(d, _)| d == "patInsEst").map(|(_, v)| v.parse::<f64>().unwrap_or(0.0)).sum();
                currency(total - ins)
            }
        } else if st.super_family != 0 {
            let head_guar = self.db.select_one::<Patient>(st.super_family)?.map(|p| p.guarantor).unwrap_or(0);
            let sf = self.db.select_one::<Patient>(head_guar)?.map(|p| p.super_family).unwrap_or(0);
            let plans = self.db.query::<InstallmentPlan>(&format!("SELECT installmentplan.* FROM installmentplan INNER JOIN patient ON installmentplan.PatNum=patient.PatNum WHERE patient.SuperFamily IN({sf})"), ())?;
            let total: f64 = plans.iter().map(|p| p.monthly_payment).sum();
            if !plans.is_empty() && total < bal { f2(total) } else { f2(bal) }
        } else {
            let plan = self.db.select::<InstallmentPlan>("WHERE PatNum = ? LIMIT 1", (guar.pat_num,))?.into_iter().next();
            match plan {
                Some(p) if p.monthly_payment < bal => f2(p.monthly_payment),
                _ => f2(bal),
            }
        };
        let due_days: i64 = self.db.pref("StatementsCalcDueDate")?.and_then(|v| v.trim().parse().ok()).unwrap_or(-1);
        let date = if due_days == -1 { "Upon Receipt".to_string() } else { short_date(self.today() + chrono::Duration::days(due_days)) };
        let _ = st;
        Ok((amount, date, String::new()))
    }

    /// The grid a statement's grid field shows (DrawFieldGridHelper's columns and rows; FilterColumnsHelper drops
    /// the super family columns).
    pub fn statement_grid(&mut self, field: &SheetField, st: &Statement, data: &StmtData) -> Result<Option<Grid>> {
        let (font, size) = Grid::font_for(&field.font_name, field.font_size);
        let title = format!("{}{}", field.field_name, if st.intermingled || st.single_patient { ".Intermingled" } else { ".NotIntermingled" });
        let col = |name: &str, heading: &str, width: i32, align: ColAlign| (name.to_string(), Col { heading: heading.into(), width, align });
        let mut grid = Grid { name: field.field_name.clone(), title, cols: vec![], rows: vec![], font, size, font_bold: field.font_is_bold, title_kind: Title::None, footer: None };
        match field.field_name.as_str() {
            "StatementMain" => {
                let ctx = self.display_fields_ctx()?;
                let fields = self.display_fields_for(DisplayFieldCategory::StatementMainGrid, &ctx)?;
                let cols: Vec<(String, Col)> = fields
                    .iter()
                    .map(|d| {
                        let align = if ["charges", "credits", "balance"].contains(&d.internal_name.as_str()) { ColAlign::Right } else { ColAlign::Left };
                        col(&d.internal_name, if d.description.is_empty() { &d.internal_name } else { &d.description }, d.column_width, align)
                    })
                    .collect();
                let mut names = vec![];
                for r in self.statement_main_rows(st, data)? {
                    let p = data.family.iter().find(|p| p.pat_num == r.pat_num).cloned().or(self.db.select_one::<Patient>(r.pat_num)?);
                    // The patient number is added on super family statements.
                    names.push(p.map(|p| if st.super_family != 0 { format!("{} - {}", name_fl_no_pref(&p), p.pat_num) } else { name_fl_no_pref(&p) }).unwrap_or_default());
                    grid.rows.push(Row { cells: cols.iter().map(|(n, _)| main_cell(&r, n)).collect(), tag: r.pat_num.to_string(), ..Default::default() });
                }
                grid.cols = cols.into_iter().map(|(_, c)| c).collect();
                grid.title_kind = Title::Patient(names);
            }
            "StatementAging" => {
                // Super family statements: a row for each super billing guarantor with any balance over zero (24.3 also
                // measures it on limited statements, which only skip drawing it).
                if st.super_family != 0 {
                    for (h, _) in [("0-30", 0), ("31-60", 1), ("61-90", 2), ("over 90", 3)] {
                        grid.cols.push(Col { heading: h.into(), width: 75, align: ColAlign::Center });
                    }
                    let guars = self.db.query::<Patient>(&format!("SELECT DISTINCT * FROM patient WHERE SuperFamily={} AND PatStatus!=4 AND PatNum=Guarantor", st.super_family), ())?;
                    for g in guars.iter().filter(|g| g.has_super_billing && [g.bal_0_30, g.bal_31_60, g.bal_61_90, g.bal_over90, g.bal_total].iter().any(|y| *y > 0.0)) {
                        grid.rows.push(Row { cells: vec![f2(g.bal_0_30), f2(g.bal_31_60), f2(g.bal_61_90), f2(g.bal_over90)], ..Default::default() });
                    }
                    return Ok(Some(grid));
                }
                if st.statement_type == "LimitedStatement" {
                    return Ok(None);
                }
                let Some(g) = self.db.select_one::<Patient>(data.family.first().map_or(st.pat_num, |p| p.guarantor))? else { return Ok(None) };
                for (h, _) in [("0-30", 0), ("31-60", 1), ("61-90", 2), ("over 90", 3)] {
                    grid.cols.push(Col { heading: h.into(), width: 75, align: ColAlign::Center });
                }
                grid.rows.push(Row { cells: vec![f2(g.bal_0_30), f2(g.bal_31_60), f2(g.bal_61_90), f2(g.bal_over90)], ..Default::default() });
            }
            "StatementEnclosed" => {
                let Some(g) = self.db.select_one::<Patient>(data.family.first().map_or(st.pat_num, |p| p.guarantor))? else { return Ok(None) };
                let e = self.statement_enclosed(st, data, &g)?;
                grid.cols = vec![
                    Col { heading: "Amount Due".into(), width: 107, align: ColAlign::Center },
                    Col { heading: "Date Due".into(), width: 107, align: ColAlign::Center },
                    Col { heading: "Amount Enclosed".into(), width: 107, align: ColAlign::Left },
                ];
                grid.rows.push(Row { cells: vec![e.0, e.1, e.2], ..Default::default() });
            }
            "StatementPayPlan" | "StatementPayPlanOld" | "StatementDynamicPayPlan" | "StatementPayPlanGrid" => {
                let dynamic = matches!(field.field_name.as_str(), "StatementDynamicPayPlan" | "StatementPayPlanGrid");
                let rows = if dynamic { &data.dyn_pay_plans } else { &data.pay_plans };
                grid.cols = vec![
                    Col { heading: "Date".into(), width: 80, align: ColAlign::Left },
                    Col { heading: "Description".into(), width: 250, align: ColAlign::Left },
                    Col { heading: "Charges".into(), width: 60, align: ColAlign::Right },
                    Col { heading: "Credits".into(), width: 60, align: ColAlign::Right },
                    Col { heading: "Balance".into(), width: 60, align: ColAlign::Right },
                ];
                for r in rows {
                    grid.rows.push(Row { cells: vec![r.date.clone(), r.description.clone(), r.charges.clone(), r.credits.clone(), r.balance.clone()], tag: r.pat_num.to_string(), ..Default::default() });
                }
                grid.title_kind = Title::Centered("Payment Plans".into());
                let due: f64 = data.misc_value(if dynamic { "dynamicPayPlanDue" } else { "patientPayPlanDue" }).parse().unwrap_or(0.0);
                grid.footer = Some(format!("{}{}", if dynamic { "Payment Plan Amount Due:" } else { "Payment Plan Amount Due: " }, currency(due)));
            }
            "StatementInvoicePayment" => {
                let names = ["date", "prov", "patient", "type", "ProcCode", "description", "amt"];
                let heads = [("Date", 80), ("Prov", 60), ("Patient", 60), ("Type", 60), ("Proc", 60), ("Description", 250), ("Amt", 60)];
                grid.cols = heads.iter().zip(names).map(|((h, w), n)| Col { heading: (*h).into(), width: *w, align: if n == "amt" { ColAlign::Right } else { ColAlign::Left } }).collect();
                let rows = self.invoice_payments(st)?;
                let total: f64 = rows.iter().map(|r| r[6].parse::<f64>().unwrap_or(0.0)).sum();
                for r in rows {
                    grid.rows.push(Row { cells: r.to_vec(), ..Default::default() });
                }
                grid.title_kind = Title::Centered("Payments".into());
                let net = self.db.pref("InvoicePaymentsGridShowNetProd")?.as_deref() == Some("1");
                grid.footer = Some(format!("{}{}", if net { "Total Payments & WriteOffs: " } else { "Total Payments: " }, currency(total)));
            }
            _ => return Ok(None),
        }
        Ok(Some(grid))
    }

    /// GetTable_StatementInvoicePayment (AccountModules.GetPaymentsForInvoice): the family's patient and insurance
    /// payments (and write-offs, by InvoicePaymentsGridShowNetProd) made on the invoice's date and not on a procedure, or
    /// on the invoice's procedures: date, prov, patient, type, ProcCode, description, amt.
    pub fn invoice_payments(&mut self, st: &Statement) -> Result<Vec<[String; 7]>> {
        if !st.is_invoice {
            return Ok(vec![]);
        }
        let Some(pat) = self.db.select_one::<Patient>(st.pat_num)? else { return Ok(vec![]) };
        let fam: Vec<String> = self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = ?", (pat.guarantor,))?.iter().map(|r| r[0].as_i64().to_string()).collect();
        if fam.is_empty() {
            return Ok(vec![]);
        }
        let fam = fam.join(",");
        let procs: Vec<String> = if st.statement_num == 0 {
            vec![]
        } else {
            self.db.rows(&format!("SELECT ProcNum FROM procedurelog WHERE procedurelog.StatementNum = {}", st.statement_num), ())?.iter().map(|r| r[0].as_i64().to_string()).collect()
        };
        let mut sql = format!(
            "SELECT tran.PriKey, patient.LName, patient.FName, tran.Date, tran.Amt, COALESCE(provider.Abbr,'') Provider, procedurecode.ProcCode, \
             CONCAT(definition.ItemName,': ',tran.CheckNum,'   ',tran.Note) Descript, tran.TranType FROM (\
             SELECT paysplit.SplitNum PriKey, paysplit.PatNum, paysplit.DatePay Date, -paysplit.SplitAmt Amt, paysplit.ProvNum, paysplit.ProcNum, payment.PayType, \
             payment.PayNote Note, payment.CheckNum, 'PAT' TranType FROM paysplit INNER JOIN payment ON payment.PayNum = paysplit.PayNum \
             WHERE paysplit.PatNum IN ({fam}) UNION ALL \
             SELECT claimproc.ClaimProcNum PriKey, claimproc.PatNum, claimproc.DateCP Date, -claimproc.InsPayAmt Amt, claimproc.ProvNum, claimproc.ProcNum, \
             claimpayment.PayType, claimpayment.Note, claimpayment.CheckNum, 'INS' TranType FROM claimproc \
             INNER JOIN claimpayment ON claimpayment.ClaimPaymentNum = claimproc.ClaimPaymentNum WHERE claimproc.PatNum IN ({fam}) "
        );
        if self.db.pref("InvoicePaymentsGridShowNetProd")?.as_deref() == Some("1") {
            sql += &format!(
                "UNION ALL SELECT claimproc.ClaimProcNum PriKey, claimproc.PatNum, claimproc.DateCP Date, -claimproc.WriteOff Amt, claimproc.ProvNum, claimproc.ProcNum, \
                 '', claimproc.Remarks, '', 'WO' TranType FROM claimproc WHERE claimproc.Status IN(0,1,4,7) AND PatNum IN ({fam}) "
            );
        }
        sql += &format!(
            ") tran LEFT JOIN definition ON definition.DefNum = tran.PayType LEFT JOIN provider ON provider.ProvNum = tran.ProvNum \
             INNER JOIN patient ON patient.PatNum = tran.PatNum LEFT JOIN procedurelog ON procedurelog.ProcNum = tran.ProcNum \
             LEFT JOIN procedurecode ON procedurecode.CodeNum = procedurelog.CodeNum WHERE ((tran.Date = '{}' AND tran.ProcNum = 0) ",
            st.date_sent.format("%Y-%m-%d")
        );
        if !procs.is_empty() {
            sql += &format!("OR tran.ProcNum IN ({}) ", procs.join(","));
        }
        sql += ")";
        Ok(self
            .db
            .rows_text(&sql)?
            .iter()
            .map(|r| {
                // The text protocol gives the date as text (DatePay and DateCP are dates).
                let t = r[3].as_str();
                let d = chrono::NaiveDate::parse_from_str(t.get(..10).unwrap_or(""), "%Y-%m-%d").unwrap_or(cd_model::table::MIN_DATE);
                let date = crate::format::short_date_raw(d);
                [date, r[5].as_str(), r[2].as_str(), r[8].as_str(), r[6].as_str(), r[7].as_str(), f2(r[4].as_f64())]
            })
            .collect())
    }

    /// GetTable_StatementMain: the account tables one after another (receipts keep only payments), a table with no
    /// rows shown as "No Account Activity".
    pub(crate) fn statement_main_rows_pub(&mut self, st: &Statement, data: &StmtData) -> Result<Vec<AccountRow>> {
        self.statement_main_rows(st, data)
    }

    fn statement_main_rows(&mut self, st: &Statement, data: &StmtData) -> Result<Vec<AccountRow>> {
        let mut out = vec![];
        for (pat, rows) in &data.accounts {
            for r in rows {
                if st.is_receipt && r.pay_num == 0 {
                    continue;
                }
                out.push(r.clone());
            }
            if rows.is_empty() {
                let p = match pat {
                    Some(n) => self.db.select_one::<Patient>(*n)?,
                    None => None,
                };
                let p = match p {
                    Some(p) => Some(p),
                    None => self.db.select_one::<Patient>(st.pat_num)?,
                };
                let Some(p) = p else { continue };
                let today = self.today();
                out.push(AccountRow {
                    date: crate::format::short_date_raw(today),
                    date_time: today.and_hms_opt(0, 0, 0).unwrap(),
                    description: "No Account Activity".into(),
                    patient: p.f_name.clone(),
                    pat_num: p.pat_num,
                    prov: "0".into(),
                    ..Default::default()
                });
            }
        }
        Ok(out)
    }

    /// The statement's sheet as PrintStatement makes it, with its data: filled, its fields ready to lay out.
    pub fn statement_filled(&mut self, st: &Statement) -> Result<(Filled, StmtData)> {
        let data = self.statement_data(st, true)?;
        let f = self.statement_sheet(st, &data)?;
        Ok((f, data))
    }

    /// The statement's pages (SheetDrawingJob.CreatePdf with the data set, or the printer's path).
    pub fn statement_layout(&mut self, st: &Statement, f: &Filled, data: &StmtData, mode: Mode) -> Result<sheets_print::Doc> {
        let mut grids = vec![];
        for x in f.fields.iter().filter(|x| x.field_type == SheetFieldType::Grid) {
            if let Some(g) = self.statement_grid(x, st, data)? {
                grids.push((x.field_name.clone(), g));
            }
        }
        let fields: Vec<PField> = f.fields.iter().map(|x| PField { f: x.clone(), strokes: vec![] }).collect();
        let image = self.sheet_image_loader();
        let find = |x: &SheetField| grids.iter().find(|(n, _)| *n == x.field_name).map(|(_, g)| g.clone());
        // SheetDrawingJob doesn't draw the aging grid of a limited statement (it's still measured).
        let limited = st.statement_type == "LimitedStatement";
        let draw = |x: &SheetField| if limited && x.field_name.starts_with("StatementAging") { None } else { find(x) };
        let no_x = |_: &SheetField| None;
        let no_special = |_: &SheetField, _: &mut Vec<sheets_print::Op>, _: i32| {};
        let ex = sheets_print::Extras { heights: &find, draw: &draw, grid_x: &no_x, special: &no_special };
        Ok(sheets_print::layout_ex(&f.sheet, fields, mode, &*image, &ex))
    }

    /// The statement as a PDF file.
    pub fn statement_pdf(&mut self, st: &Statement) -> Result<Vec<u8>> {
        let (f, data) = self.statement_filled(st)?;
        let doc = self.statement_layout(st, &f, &data, Mode::Pdf)?;
        Ok(sheets_print::pdf::write(&doc, &f.sheet.description))
    }

    /// The Account module's Statement button up to printing (PrintStatement): the statement inserted, its PDF
    /// imported into the guarantor's images (the first image category marked for statements, else the first),
    /// described and attached, the statement production rows synced. Returns the statement, its data and sheet
    /// (for printing) and the PDF.
    pub fn statement_from_account(&mut self, pat_num: i64, date_start: Option<chrono::NaiveDate>, date_end: Option<chrono::NaiveDate>) -> Result<(Statement, Filled, StmtData, Vec<u8>)> {
        let mut st = self.statement_generate(pat_num, date_start, date_end, StatementMode::InPerson)?;
        self.db.insert(&mut st)?;
        self.statement_save_document(st)
    }

    /// The statement (already in the database) made into a PDF, imported into the guarantor's images (the first
    /// image category marked for statements, else the first), described and attached, the statement production
    /// rows synced (PrintStatement after the insert; Documents.CreateAndSaveStatementPDF).
    pub fn statement_save_document(&mut self, st: Statement) -> Result<(Statement, Filled, StmtData, Vec<u8>)> {
        let (st, f, data, pdf, _) = self.statement_save_document_doc(st, true)?;
        Ok((st, f, data, pdf))
    }

    /// statement_save_document, also giving the laid-out pages; `sync_prods` false for the billing list's Send, whose
    /// StatementProds sync (SyncStatementProdsForMultipleStatements with StatementDatas built without their prods) writes none.
    pub(crate) fn statement_save_document_doc(&mut self, mut st: Statement, sync_prods: bool) -> Result<(Statement, Filled, StmtData, Vec<u8>, sheets_print::Doc)> {
        let (f, data) = self.statement_filled(&st)?;
        let doc = self.statement_layout(&st, &f, &data, Mode::Pdf)?;
        let pdf = sheets_print::pdf::write(&doc, &f.sheet.description);
        let cats = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ImageCats.0,))?;
        let category = cats.iter().find(|d| d.item_value.contains('S')).or(cats.first()).map_or(0, |d| d.def_num);
        let Some(guar) = self.db.select_one::<Patient>(st.pat_num)? else { return fail("The patient no longer exists.") };
        let mut v = self.images_view_for(&guar)?;
        let mut d = match self.image_import_named(&mut v, &pdf, &format!("{}.pdf", st.pat_num), category) {
            Ok(d) => d,
            Err(_) => return fail("Error saving document."),
        };
        let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
        d.img_type = ImageType::Document;
        d.description = if st.is_invoice {
            "Invoice".into()
        } else if st.is_receipt {
            "Receipt".into()
        } else {
            "Statement".into()
        };
        st.date_sent = d.date_created.date();
        st.doc_num = d.doc_num;
        self.db.update(&d, &old)?;
        self.db.execute("UPDATE statement SET DocNum = ? WHERE StatementNum = ?", (d.doc_num, st.statement_num))?;
        if sync_prods {
            self.statement_prods_sync(&data, st.statement_num, st.doc_num)?;
        }
        Ok((st, f, data, pdf, doc))
    }

    /// StatementProds.SyncForStatement: a row for each procedure, adjustment not on a procedure and payment plan
    /// charge (not a credit) on the statement, kept for the ones already there.
    fn statement_prods_sync(&mut self, data: &StmtData, statement_num: i64, doc_num: i64) -> Result<()> {
        if doc_num == 0 {
            return Ok(());
        }
        let mut db_rows = self.db.select::<StatementProd>("WHERE StatementNum = ?", (statement_num,))?;
        let mut new_rows: Vec<StatementProd> = vec![];
        for (_, rows) in &data.accounts {
            for r in rows {
                let (fkey, kind) = if r.proc_num != 0 {
                    (r.proc_num, ProductionType::Procedure)
                } else if r.adj_num != 0 && r.procs_on_obj.trim().parse::<i64>().unwrap_or(0) == 0 {
                    (r.adj_num, ProductionType::Adjustment)
                } else if r.pay_plan_charge_num != 0 && r.credits_d == 0.0 {
                    (r.pay_plan_charge_num, ProductionType::PayPlanCharge)
                } else {
                    continue;
                };
                let mut sp = db_rows.iter().find(|x| x.prod_type == kind && x.f_key == fkey).cloned().unwrap_or(StatementProd { statement_num, f_key: fkey, prod_type: kind, ..Default::default() });
                sp.doc_num = doc_num;
                new_rows.push(sp);
                db_rows.retain(|x| x.f_key != fkey);
            }
        }
        new_rows.extend(db_rows.iter().cloned());
        let mut db_all = self.db.select::<StatementProd>("WHERE StatementNum = ?", (statement_num,))?;
        // StatementProdCrud.Sync: both lists sorted by key, inserts first, then updates, then deletes.
        crate::dotnet_sort::sort_by(&mut new_rows, |a, b| a.statement_prod_num.cmp(&b.statement_prod_num));
        crate::dotnet_sort::sort_by(&mut db_all, |a, b| a.statement_prod_num.cmp(&b.statement_prod_num));
        let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
        let (mut i, mut j) = (0, 0);
        while i < new_rows.len() || j < db_all.len() {
            match (new_rows.get(i), db_all.get(j)) {
                (Some(n), None) => {
                    ins.push(n.clone());
                    i += 1;
                }
                (None, Some(o)) => {
                    del.push(o.clone());
                    j += 1;
                }
                (Some(n), Some(o)) if n.statement_prod_num < o.statement_prod_num => {
                    ins.push(n.clone());
                    i += 1;
                }
                (Some(n), Some(o)) if n.statement_prod_num > o.statement_prod_num => {
                    del.push(o.clone());
                    j += 1;
                }
                (Some(n), Some(o)) => {
                    upd.push((n.clone(), o.clone()));
                    i += 1;
                    j += 1;
                }
                (None, None) => break,
            }
        }
        for mut n in ins {
            self.db.insert(&mut n)?;
        }
        for (n, o) in upd {
            self.db.update(&n, &o)?;
        }
        for o in del {
            self.db.execute("DELETE FROM statementprod WHERE StatementProdNum = ?", (o.statement_prod_num,))?;
        }
        Ok(())
    }
}

/// A StatementMain cell (GetStringFromInternalName: the column of that name, case ignored).
fn main_cell(r: &AccountRow, name: &str) -> String {
    match name.to_lowercase().as_str() {
        "date" => r.date.clone(),
        "patient" => r.patient.clone(),
        "proccode" => r.proc_code.clone(),
        "tth" => r.tth.clone(),
        "description" => r.description.clone(),
        "charges" => r.charges.clone(),
        "credits" => r.credits.clone(),
        "balance" => r.balance.clone(),
        "prov" => r.prov.clone(),
        "invoicenum" => r.invoice_num.clone(),
        _ => String::new(),
    }
}

/// Patients.GetNameFLnoPref: First M Last.
pub(crate) fn name_fl_no_pref(p: &Patient) -> String {
    let mut s = p.f_name.clone();
    let space = |s: &mut String| {
        if !s.is_empty() && !s.ends_with(' ') {
            s.push(' ');
        }
    };
    if !p.middle_i.trim().is_empty() {
        space(&mut s);
        s += &p.middle_i;
    }
    space(&mut s);
    s + &p.l_name
}

/// Patients.GetNameFLFormal: Title First M Last, the blank parts left out.
pub(crate) fn name_fl_formal(p: &Patient) -> String {
    [p.title.as_str(), p.f_name.as_str(), p.middle_i.as_str(), p.l_name.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" ")
}
