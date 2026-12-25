//! The Statement button's other items and the statement window (ControlAccount menuItemStatementWalkout /
//! menuItemReceipt / menuItemStatementMore, and FormStatementOptions for one statement): the statement each item
//! makes, the window's boxes as 24.3 loads them, Save (SaveToDb then SaveAsDocument), Print (butPrintSheets),
//! Delete (Statements.DeleteStatements) and closing.
use super::StmtData;
use crate::account::AccountRow;
use crate::format::short_date;
use crate::sheets_fill::Filled;
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// FormStatementOptions for one statement: what the boxes hold.
#[derive(Clone, Debug)]
pub struct StmtOptions {
    pub st: Statement,
    /// The statement isn't in the database yet (More Options).
    pub is_new: bool,
    /// _wasInitiallySent: opened sent, so the boxes start disabled.
    pub was_sent: bool,
    pub date: String,
    pub is_sent: bool,
    pub mode: StatementMode,
    pub hide_payment: bool,
    pub single_patient: bool,
    pub intermingled: bool,
    pub is_receipt: bool,
    pub is_invoice: bool,
    pub date_start: String,
    pub date_end: String,
    pub note: String,
    pub note_bold: String,
    /// checkBoxBillShowTransSinceZero (BillingShowTransSinceBalZero): the date boxes give way to the last zero balance.
    pub since_zero: bool,
    pub limited: bool,
    /// checkIsInvoiceCopy (hidden in en-US): set when an invoice is checked sent, cleared when unchecked.
    pub is_invoice_copy: bool,
    /// checkSuperStatement: shown for statements that aren't limited when ShowFeatureSuperfamilies is on; enabled
    /// for a new unsent statement of a super billing guarantor whose super family head bills that way too.
    pub super_visible: bool,
    pub super_enabled: bool,
    pub is_super: bool,
    /// _patientSuperHead.
    pub super_head: i64,
    /// checkExportCSV: shown with the StatementCSV permission; on Save or Print the statement is also written as CSV.
    pub csv_visible: bool,
    pub export_csv: bool,
}

/// What a print leaves for the printer.
pub struct Printed {
    pub st: Statement,
    pub sheet: Filled,
    pub data: StmtData,
    pub pdf: Vec<u8>,
}

/// PIn.Date for the date boxes: blank (or unreadable) is MinValue.
fn date_in(s: &str) -> Option<NaiveDate> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    crate::format::parse_date_time(t).map(|d| d.date())
}

impl Session {
    fn guarantor_bal(&mut self, pat_num: i64, st: &mut Statement) -> Result<()> {
        if let Some(p) = self.db.select_one::<Patient>(pat_num)? {
            if let Some(g) = self.db.select_one::<Patient>(p.guarantor)? {
                st.is_bal_valid = true;
                st.bal_total = g.bal_total;
                st.ins_est = g.ins_est;
            }
        }
        Ok(())
    }

    fn intermingle_default(&mut self) -> Result<bool> {
        Ok(self.db.pref("IntermingleFamilyDefault")?.as_deref() == Some("1"))
    }

    /// menuItemStatementWalkout_Click: today's transactions for the patient (the family when intermingled), sent, in
    /// person, payments hidden.
    pub fn statement_walkout_new(&mut self, pat_num: i64) -> Result<Statement> {
        let today = self.today();
        let intermingled = self.intermingle_default()?;
        let mut st = Statement {
            pat_num,
            date_sent: today,
            is_sent: true,
            mode: StatementMode::InPerson,
            hide_payment: true,
            intermingled,
            single_patient: !intermingled,
            statement_type: "NotSet".into(),
            date_range_from: today,
            date_range_to: today,
            ..Default::default()
        };
        self.guarantor_bal(pat_num, &mut st)?;
        Ok(st)
    }

    /// menuItemReceipt_Click: as the walkout, marked a receipt (hidden payment splits shown).
    pub fn statement_receipt_new(&mut self, pat_num: i64) -> Result<Statement> {
        let mut st = self.statement_walkout_new(pat_num)?;
        st.is_receipt = true;
        Ok(st)
    }

    /// menuItemStatementMore_Click: a new statement for the window (not inserted until saved or printed): the
    /// account's date boxes, else MinValue and today.
    pub fn statement_more_new(&mut self, pat_num: i64, date_start: Option<NaiveDate>, date_end: Option<NaiveDate>) -> Result<StmtOptions> {
        let today = self.today();
        let mut st = Statement {
            pat_num,
            date_sent: today,
            is_sent: false,
            mode: StatementMode::InPerson,
            intermingled: self.intermingle_default()?,
            statement_type: "NotSet".into(),
            date_range_from: date_start.unwrap_or(cd_model::table::MIN_DATE),
            date_range_to: date_end.unwrap_or(today),
            ..Default::default()
        };
        self.guarantor_bal(pat_num, &mut st)?;
        self.statement_options_open(st, true)
    }

    /// PrintStatement for an item that prints at once (Walkout, Receipt): inserted, then as the Statement button.
    pub fn statement_print_now(&mut self, mut st: Statement) -> Result<Printed> {
        self.db.insert(&mut st)?;
        let (st, sheet, data, pdf) = self.statement_save_document(st)?;
        Ok(Printed { st, sheet, data, pdf })
    }

    /// An existing statement opened from the account (FormStatementOptions with StatementCur).
    pub fn statement_options_for(&mut self, statement_num: i64) -> Result<StmtOptions> {
        let Some(st) = self.db.select_one::<Statement>(statement_num)? else { return fail("The statement no longer exists.") };
        self.statement_options_open(st, false)
    }

    /// FormStatementOptions_Load for one statement.
    pub fn statement_options_open(&mut self, st: Statement, is_new: bool) -> Result<StmtOptions> {
        let since_zero = self.db.pref("BillingShowTransSinceBalZero")?.as_deref() == Some("1");
        let mut o = StmtOptions {
            is_new,
            was_sent: st.is_sent,
            date: short_date(st.date_sent),
            is_sent: st.is_sent,
            mode: st.mode,
            hide_payment: st.hide_payment,
            single_patient: st.single_patient,
            intermingled: st.intermingled,
            is_receipt: st.is_receipt,
            is_invoice: st.is_invoice,
            date_start: String::new(),
            date_end: String::new(),
            note: st.note.clone(),
            note_bold: st.note_bold.clone(),
            since_zero,
            limited: st.statement_type == "LimitedStatement",
            is_invoice_copy: st.is_invoice_copy,
            super_visible: false,
            super_enabled: false,
            is_super: false,
            super_head: 0,
            csv_visible: false,
            export_csv: false,
            st,
        };
        o.csv_visible = self.has_permission(EnumPermType::StatementCSV)?;
        if o.st.statement_type != "LimitedStatement" && self.db.pref("ShowFeatureSuperfamilies")?.as_deref() == Some("1") {
            o.super_visible = true;
            let guar_num = self.db.select_one::<Patient>(o.st.pat_num)?.map_or(0, |p| p.guarantor);
            if let Some(g) = self.db.select_one::<Patient>(guar_num)? {
                let head = self.db.select_one::<Patient>(g.super_family)?;
                if let Some(h) = &head {
                    o.super_head = h.pat_num;
                    o.super_enabled = o.is_new && !o.st.is_sent && g.has_super_billing && g.super_family > 0 && h.has_super_billing;
                    o.is_super = o.st.super_family != 0 && h.pat_num == o.st.super_family;
                }
            }
        }
        // An invoice: the family intermingled, not a single patient.
        if o.st.is_invoice {
            o.single_patient = false;
            o.intermingled = true;
        }
        if o.st.mode == StatementMode::Electronic {
            o.single_patient = false;
            o.intermingled = true;
        }
        if chrono::Datelike::year(&o.st.date_range_from) > 1880 {
            o.date_start = short_date(o.st.date_range_from);
        }
        if chrono::Datelike::year(&o.st.date_range_to) < 2100 {
            o.date_end = short_date(o.st.date_range_to);
        }
        Ok(o)
    }

    /// SaveToDb for one statement: the date checks, the boxes into the statement, then insert (new, not an invoice)
    /// or update.
    fn statement_options_to_db(&mut self, o: &mut StmtOptions) -> Result<()> {
        if o.date.trim().is_empty() {
            return fail("Please enter a Date.");
        }
        if date_in(&o.date).is_none() {
            return fail("Please fix Date.");
        }
        if !o.date_start.trim().is_empty() && date_in(&o.date_start).is_none() {
            return fail("Please fix Start Date.");
        }
        if !o.date_end.trim().is_empty() && date_in(&o.date_end).is_none() {
            return fail("Please fix End Date.");
        }
        if o.is_super {
            o.st.pat_num = o.super_head;
            o.st.super_family = o.super_head;
        }
        let st = &mut o.st;
        st.date_sent = date_in(&o.date).unwrap_or(cd_model::table::MIN_DATE);
        st.is_sent = o.is_sent;
        st.mode = o.mode;
        st.hide_payment = o.hide_payment;
        st.single_patient = o.single_patient;
        st.intermingled = o.intermingled;
        st.is_receipt = o.is_receipt;
        st.is_invoice = o.is_invoice;
        st.statement_type = if o.limited { "LimitedStatement".into() } else { "NotSet".into() };
        st.date_range_from = date_in(&o.date_start).unwrap_or(cd_model::table::MIN_DATE);
        if o.since_zero {
            let guar = self.db.select_one::<Patient>(o.st.pat_num)?.map_or(o.st.pat_num, |p| p.guarantor);
            if let Some((_, _, zero)) = self.date_balance_began(Some(vec![guar]))?.into_iter().next() {
                o.st.date_range_from = match zero {
                    Some(d) if chrono::Datelike::year(&d) > 1 => d,
                    // A zero or credit balance: DateTime.Now (the time part is dropped by the date column).
                    _ => self.today(),
                };
            }
        }
        let st = &mut o.st;
        st.date_range_to = date_in(&o.date_end).unwrap_or(NaiveDate::from_ymd_opt(2200, 1, 1).unwrap());
        st.note = o.note.clone();
        st.note_bold = o.note_bold.clone();
        st.is_invoice_copy = o.is_invoice_copy;
        // checkSendSms is disabled outside billing: unchecked unless the text was already sent.
        if st.sms_send_status != AutoCommStatus::SendSuccessful {
            st.sms_send_status = AutoCommStatus::DoNotSend;
        }
        if st.is_invoice || !o.is_new {
            let old = self.db.select_one::<Statement>(st.statement_num)?.unwrap_or_default();
            self.db.update(st, &old)?;
        } else {
            self.db.insert(st)?;
        }
        o.is_new = false;
        Ok(())
    }

    fn billing_list_signal(&mut self) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::BillingList, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// butSave_Click: saved, and the PDF made and attached when the statement has none.
    pub fn statement_options_save(&mut self, o: &mut StmtOptions) -> Result<()> {
        self.statement_options_to_db(o)?;
        if o.st.doc_num == 0 {
            let (st, ..) = self.statement_save_document(o.st.clone())?;
            o.st = st;
        }
        if o.export_csv {
            let st = o.st.clone();
            self.statement_save_csv(&st)?;
        }
        self.billing_list_signal()
    }

    /// Statements.SaveStatementAsCSV: the file name ("_<statement image category>_" first, then the patient's last
    /// and first names and the statement's document number) in the patient's folder (with images in the database,
    /// 24.3 gets no folder and writes the bare file name, so in the working folder). Gives the path.
    pub fn statement_save_csv(&mut self, st: &Statement) -> Result<String> {
        let cat = self
            .db
            .select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ImageCats.0,))?
            .into_iter()
            .find(|d| d.item_value.contains('S'))
            .map_or(0, |d| d.def_num);
        let prefix = if cat > 0 { format!("_{cat}_") } else { String::new() };
        let Some(mut pat) = self.db.select_one::<Patient>(st.pat_num)? else { return fail("The patient no longer exists.") };
        let storage = self.image_storage()?;
        let folder = self.image_patient_folder(&mut pat, &storage)?;
        let name = format!("{prefix}{}{}{}.csv", pat.l_name, pat.f_name, st.doc_num);
        let path = if folder.is_empty() { name } else { std::path::Path::new(&folder).join(&name).to_string_lossy().into_owned() };
        let text = self.statement_csv_text(st)?;
        if std::fs::write(&path, text).is_err() {
            return fail(format!("Could not write {path}"));
        }
        Ok(path)
    }

    /// WriteStatementToCSV's text: the statement's number, date and amounts (as .NET writes doubles), then the
    /// statement's main grid rows, each line ended by CR LF.
    pub fn statement_csv_text(&mut self, st: &Statement) -> Result<String> {
        let data = self.statement_data(st, true)?;
        let rows = self.statement_main_rows_pub(st, &data)?;
        let q = |v: &str| format!("\"{v}\",");
        let mut out = String::from("Invoice/Statement Number,Date Created,Procedure Total,Ins Estimate,Total Amount,\r\n");
        out += &q(&st.statement_num.to_string());
        out += &q(&crate::format::short_date_raw(st.date_sent));
        out += &q(&net_double(st.bal_total));
        out += &q(&net_double(st.ins_est));
        out += &q(&net_double(st.bal_total - st.ins_est));
        out += "\r\n\r\n\r\n";
        out += "Date,Patient Number,Patient Name,Code,Description,Charges,Credits,Balance\r\n";
        for r in rows {
            let name = if r.pat_num == 0 { String::new() } else { self.db.select_one::<Patient>(r.pat_num)?.map(|p| crate::format::patient_fl(&p)).unwrap_or_default() };
            for v in [r.date.as_str(), &r.pat_num.to_string(), &name, &r.proc_code, &r.description, &r.charges, &r.credits, &r.balance] {
                out += &q(v);
            }
            out += "\r\n";
        }
        Ok(out)
    }

    /// butPrint_Click / butPrintSheets: a sent statement with its archived PDF gives that file back (Ok(None) with
    /// the document); otherwise saved as sent, the PDF remade and attached, and the sheet returned for the printer.
    /// The message 24.3 shows first when a sent statement has no archive comes back in `notice`.
    pub fn statement_options_print(&mut self, o: &mut StmtOptions) -> Result<(Option<Printed>, Option<Document>, Option<&'static str>)> {
        if o.st.doc_num != 0 && o.is_sent && !o.st.is_invoice {
            let doc = self.db.select_one::<Document>(o.st.doc_num)?;
            self.billing_list_signal()?;
            return Ok((None, doc, None));
        }
        let notice = if o.was_sent && o.is_sent && o.st.doc_num == 0 && !o.st.is_invoice { Some("There was no archived image of this statement.  The printout will be based on current data.") } else { None };
        if o.mode == StatementMode::Email {
            o.mode = StatementMode::InPerson;
        }
        o.is_sent = true;
        let pat = o.st.pat_num;
        let guar = self.db.select_one::<Patient>(pat)?.map(|p| p.guarantor);
        let guar = match guar {
            Some(g) => self.db.select_one::<Patient>(g)?,
            None => None,
        };
        match guar {
            Some(g) if o.is_super && g.super_family != 0 => {
                // The super family's guarantors that bill that way, those with negative balances left out.
                let mut gs: Vec<Patient> = self.db.query::<Patient>(&format!("SELECT DISTINCT * FROM patient WHERE SuperFamily={} AND PatStatus!=4 AND PatNum=Guarantor", g.super_family), ())?.into_iter().filter(|x| x.has_super_billing).collect();
                if self.db.pref("BalancesDontSubtractIns")?.as_deref() == Some("1") {
                    gs.retain(|x| x.bal_total > 0.0);
                } else {
                    gs.retain(|x| x.bal_total - x.ins_est >= 0.0);
                    o.st.ins_est = gs.iter().map(|x| x.ins_est).sum();
                }
                o.st.bal_total = gs.iter().map(|x| x.bal_total).sum();
                o.st.is_bal_valid = true;
            }
            _ => self.guarantor_bal(pat, &mut o.st)?,
        }
        self.statement_options_to_db(o)?;
        let (st, sheet, data, pdf) = self.statement_save_document(o.st.clone())?;
        o.st = st.clone();
        if o.export_csv {
            self.statement_save_csv(&st)?;
        }
        self.billing_list_signal()?;
        Ok((Some(Printed { st, sheet, data, pdf }), None, notice))
    }

    /// butDelete_Click after "Delete?": a new statement is just dropped; else Statements.DeleteStatements (its
    /// document deleted when the user may delete images for that date) and the BillingList signal.
    pub fn statement_options_delete(&mut self, o: &StmtOptions) -> Result<()> {
        if o.is_new {
            return Ok(());
        }
        self.statements_delete(&[o.st.clone()], false)?;
        self.billing_list_signal()
    }

    /// Statements.DeleteStatements.
    pub fn statements_delete(&mut self, list: &[Statement], force_image_delete: bool) -> Result<()> {
        for st in list {
            if st.doc_num != 0 && (force_image_delete || self.require_dated(EnumPermType::ImageDelete, st.date_sent, 0, -1.0).is_ok()) {
                if let Some(d) = self.db.select_one::<Document>(st.doc_num)? {
                    let pat = self.db.select_one::<Patient>(st.pat_num)?.unwrap_or_default();
                    let v = self.images_view_for(&pat)?;
                    self.delete_documents(&v, std::slice::from_ref(&d))?;
                }
            }
            let n = st.statement_num;
            self.db.execute("DELETE FROM stmtlink WHERE StatementNum IN (?)", (n,))?;
            self.db.execute("UPDATE procedurelog SET StatementNum=0 WHERE StatementNum IN (?)", (n,))?;
            self.db.execute("UPDATE adjustment SET StatementNum=0 WHERE StatementNum IN(?)", (n,))?;
            self.db.execute("UPDATE payplancharge SET StatementNum=0 WHERE StatementNum IN(?)", (n,))?;
            self.db.execute("DELETE FROM statement WHERE StatementNum IN (?)", (n,))?;
        }
        Ok(())
    }

    /// FormStatementOptions_FormClosing on Cancel: a new invoice is deleted with its image; the BillingList signal.
    pub fn statement_options_cancel(&mut self, o: &StmtOptions, was_new: bool) -> Result<()> {
        if was_new && o.st.is_invoice && o.st.statement_num != 0 {
            self.statements_delete(&[o.st.clone()], true)?;
        }
        self.billing_list_signal()
    }

    /// checkIsSent_Click checking Sent on an invoice: it becomes a copy.
    /// checkSuperStatement_CheckedChanged: a super statement is neither intermingled nor for one patient.
    pub fn stmt_options_super_checked(o: &mut StmtOptions) {
        if o.is_super {
            o.intermingled = false;
            o.single_patient = false;
        }
    }

    pub fn stmt_options_sent_checked(o: &mut StmtOptions) {
        if o.st.is_invoice && o.is_sent {
            o.is_invoice_copy = true;
        }
    }

    /// checkIsSent_Click after OK on a sent statement: its archived PDF deleted at once and detached (an invoice is
    /// no longer a copy).
    pub fn stmt_options_unsend(&mut self, o: &mut StmtOptions) -> Result<()> {
        if o.st.is_invoice {
            o.is_invoice_copy = false;
        }
        if o.st.doc_num == 0 {
            return Ok(());
        }
        if let Some(d) = self.db.select_one::<Document>(o.st.doc_num)? {
            let pat = self.db.select_one::<Patient>(o.st.pat_num)?.unwrap_or_default();
            let v = self.images_view_for(&pat)?;
            self.delete_documents(&v, std::slice::from_ref(&d))?;
        }
        self.db.execute("UPDATE statement SET DocNum=0 WHERE DocNum=?", (o.st.doc_num,))?;
        o.st.doc_num = 0;
        Ok(())
    }
}

/// A row of the account grid as the Invoice and Limited items read it.
fn picked(rows: &[AccountRow], selected: &[usize]) -> Vec<AccountRow> {
    selected.iter().filter_map(|&i| rows.get(i).cloned()).collect()
}

impl Session {
    fn future_allowed(&mut self) -> Result<bool> {
        Ok(self.db.pref("FutureTransDatesAllowed")?.as_deref() == Some("1"))
    }

    /// menuItemInvoice_Click (not super billing): with nothing selected, today's procedures, adjustments and
    /// payment plan debits of the patient not on an invoice yet; the checks on what is selected; then the invoice
    /// inserted and its rows attached (StatementNum), for the statement window. `selected` may be changed (the
    /// rows picked automatically).
    pub fn statement_invoice_new(&mut self, pat_num: i64, rows: &[AccountRow], selected: &mut Vec<usize>) -> Result<StmtOptions> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let Some(guar) = self.db.select_one::<Patient>(pat.guarantor)? else { return fail("The patient no longer exists.") };
        let today = self.today();
        if selected.is_empty() {
            for (i, r) in rows.iter().enumerate() {
                if r.proc_num == 0 && r.adj_num == 0 && r.pay_plan_charge_num == 0 {
                    continue;
                }
                if r.date_time.date() != today {
                    continue;
                }
                if r.proc_num != 0 {
                    let Some(p) = self.db.select_one::<Procedure>(r.proc_num)? else { continue };
                    if p.statement_num != 0 || p.pat_num != pat_num {
                        continue;
                    }
                } else if r.pay_plan_charge_num != 0 {
                    let Some(c) = self.db.select_one::<PayPlanCharge>(r.pay_plan_charge_num)? else { continue };
                    if c.pat_num != pat_num || c.charge_type != PayPlanChargeType::Debit || c.statement_num != 0 {
                        continue;
                    }
                } else {
                    let Some(a) = self.db.select_one::<Adjustment>(r.adj_num)? else { continue };
                    if a.statement_num != 0 || a.pat_num != pat_num {
                        continue;
                    }
                }
                selected.push(i);
            }
            if selected.is_empty() {
                return fail("Please select procedures, adjustments or payment plan charges first.");
            }
        }
        let future = self.future_allowed()?;
        let chosen = picked(rows, selected);
        for r in &chosen {
            if r.proc_num == 0 && r.adj_num == 0 && r.pay_plan_charge_num == 0 {
                selected.clear();
                return fail("You can only select procedures, payment plan charges or adjustments.");
            }
            if r.proc_num != 0 {
                let p = self.db.select_one::<Procedure>(r.proc_num)?.unwrap_or_default();
                if p.pat_num != pat_num {
                    selected.clear();
                    return fail("You can only select procedures, payment plan charges or adjustments for the current patient on an invoice.");
                }
                if p.statement_num != 0 {
                    selected.clear();
                    return fail("Selected procedure(s) are already attached to an invoice.");
                }
            } else if r.pay_plan_charge_num != 0 {
                let c = self.db.select_one::<PayPlanCharge>(r.pay_plan_charge_num)?.unwrap_or_default();
                if c.pat_num != pat_num {
                    selected.clear();
                    return fail("You can only select procedures, payment plan charges or adjustments for a single patient on an invoice.");
                }
                if c.charge_type != PayPlanChargeType::Debit {
                    selected.clear();
                    return fail("You can only select payment plan Charges.");
                }
                if c.statement_num != 0 {
                    selected.clear();
                    return fail("Selected payment plan charges(s) are already attached to an invoice.");
                }
            } else {
                let a = self.db.select_one::<Adjustment>(r.adj_num)?.unwrap_or_default();
                if a.adj_date > today && !future {
                    return fail("Adjustments cannot be made for future dates");
                }
                if a.pat_num != pat_num {
                    selected.clear();
                    return fail("You can only select procedures, payment plan charges or adjustments for a single patient on an invoice.");
                }
                if a.statement_num != 0 {
                    selected.clear();
                    return fail("Selected adjustment(s) are already attached to an invoice.");
                }
            }
        }
        let mut st = Statement {
            pat_num,
            date_sent: today,
            is_sent: false,
            mode: StatementMode::InPerson,
            hide_payment: true,
            single_patient: true,
            intermingled: false,
            is_receipt: false,
            is_invoice: true,
            statement_type: "NotSet".into(),
            date_range_from: cd_model::table::MIN_DATE,
            date_range_to: today,
            note: self.db.pref("BillingDefaultsInvoiceNote")?.unwrap_or_default(),
            note_bold: String::new(),
            is_bal_valid: true,
            bal_total: guar.bal_total,
            ins_est: guar.ins_est,
            ..Default::default()
        };
        self.db.insert(&mut st)?;
        for r in &chosen {
            if r.proc_num != 0 {
                let Some(old) = self.db.select_one::<Procedure>(r.proc_num)? else { continue };
                let mut p = old.clone();
                p.statement_num = st.statement_num;
                // 24.3 stops here with the invoice already saved and the earlier rows attached.
                if p.proc_status == ProcStat::C && p.proc_date > today && !future {
                    return fail("Completed procedures cannot be set for future dates.");
                }
                self.db.update(&p, &old)?;
            } else if r.pay_plan_charge_num != 0 {
                let Some(old) = self.db.select_one::<PayPlanCharge>(r.pay_plan_charge_num)? else { continue };
                let mut c = old.clone();
                c.statement_num = st.statement_num;
                self.db.update(&c, &old)?;
            } else {
                let Some(old) = self.db.select_one::<Adjustment>(r.adj_num)? else { continue };
                let mut a = old.clone();
                a.statement_num = st.statement_num;
                self.db.update(&a, &old)?;
            }
        }
        self.statement_options_open(st, false)
    }

    /// menuItemLimited_Click: with nothing selected, today's procedures of the patient; the checks (no statements,
    /// no payment plan credits, claim payments only for selected procedures); then Statements.CreateLimitedStatement.
    pub fn statement_limited_new(&mut self, pat_num: i64, rows: &[AccountRow], selected: &mut Vec<usize>) -> Result<StmtOptions> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let today = self.today();
        if selected.is_empty() {
            for (i, r) in rows.iter().enumerate() {
                if r.proc_num == 0 || r.date_time.date() != today || r.pat_num != pat_num {
                    continue;
                }
                selected.push(i);
            }
            if selected.is_empty() {
                return fail("Please select procedures, adjustments, payments, or claims first.");
            }
        }
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.trim().parse().ok()).unwrap_or(1);
        let chosen = picked(rows, selected);
        let statements = chosen.iter().any(|r| r.statement_num != 0);
        let plan_credits = match version {
            2 | 3 => chosen.iter().any(|r| r.pay_plan_charge_num != 0 && r.charges.is_empty()),
            1 => chosen.iter().any(|r| r.pay_plan_num != 0 && r.charges.is_empty()),
            _ => false,
        };
        if statements || plan_credits {
            selected.clear();
            return fail("You can only select procedures, adjustments, payments, or claims.");
        }
        let procs: Vec<i64> = chosen.iter().filter(|r| r.proc_num != 0).map(|r| r.proc_num).collect();
        let proc_claims: Vec<i64> = if procs.is_empty() {
            vec![]
        } else {
            let list = procs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            self.db.rows(&format!("SELECT ClaimNum FROM claimproc WHERE ProcNum IN ({list})"), ())?.iter().map(|r| r[0].as_i64()).filter(|n| *n != 0).collect()
        };
        let pay_claims: Vec<i64> = chosen.iter().filter(|r| r.claim_num != 0 && r.claim_payment).map(|r| r.claim_num).collect();
        if pay_claims.iter().any(|c| !proc_claims.contains(c)) {
            selected.clear();
            return fail("You can only select claim payments for the selected procedures.");
        }
        let mut pats: Vec<i64> = vec![];
        for r in &chosen {
            if !pats.contains(&r.pat_num) {
                pats.push(r.pat_num);
            }
        }
        let adjs: Vec<i64> = chosen.iter().filter(|r| r.adj_num != 0).map(|r| r.adj_num).collect();
        let pays: Vec<i64> = chosen.iter().filter(|r| r.pay_num != 0).map(|r| r.pay_num).collect();
        let stmt_pat = if pats.len() == 1 { pat_num } else { pat.guarantor };
        let st = self.statement_limited_create(&pats, stmt_pat, &pay_claims, &adjs, &pays, &procs, 0, EnumLimitedCustomFamily(0))?;
        self.statement_options_open(st, false)
    }

    /// Statements.CreateLimitedStatement: the statement, then its links (adjustments, every split of each payment,
    /// procedures, claim payments, and the patients when they aren't just the statement's).
    #[allow(clippy::too_many_arguments)]
    pub fn statement_limited_create(
        &mut self,
        pats: &[i64],
        pat_num: i64,
        pay_claims: &[i64],
        adjs: &[i64],
        pays: &[i64],
        procs: &[i64],
        super_family: i64,
        custom: EnumLimitedCustomFamily,
    ) -> Result<Statement> {
        let today = self.today();
        let intermingle = self.intermingle_default()?;
        let mut st = Statement {
            pat_num,
            date_sent: today,
            is_sent: false,
            mode: StatementMode::InPerson,
            hide_payment: false,
            single_patient: pats.len() == 1,
            intermingled: pats.len() > 1 && intermingle,
            is_receipt: false,
            is_invoice: false,
            statement_type: "LimitedStatement".into(),
            date_range_from: cd_model::table::MIN_DATE,
            date_range_to: today,
            note: String::new(),
            note_bold: String::new(),
            is_bal_valid: true,
            bal_total: 0.0,
            ins_est: 0.0,
            super_family,
            limited_custom_family: custom,
            ..Default::default()
        };
        self.db.insert(&mut st)?;
        let link = |s: &mut Session, fkey: i64, t: i64| -> Result<()> {
            let mut l = StmtLink { f_key: fkey, statement_num: st.statement_num, stmt_link_type: StmtLinkTypes(t), ..Default::default() };
            s.db.insert(&mut l)?;
            Ok(())
        };
        for a in adjs {
            link(self, *a, 2)?;
        }
        for p in pays {
            // PaySplits.GetForPayment, in the order 24.3's text query returns them (SplitNum is the first column).
            for sp in self.db.rows_text(&format!("SELECT * FROM paysplit WHERE PayNum={p}"))? {
                link(self, sp[0].as_i64(), 1)?;
            }
        }
        for p in procs {
            link(self, *p, 0)?;
        }
        for c in pay_claims {
            link(self, *c, 3)?;
        }
        if custom.0 != 0 || pats.iter().any(|p| *p != pat_num) {
            for p in pats {
                link(self, *p, 5)?;
            }
        }
        Ok(st)
    }

    /// After the statement window an Invoice or Limited item opened: a statement not saved or printed is deleted
    /// (Statements.DeleteStatements); the Invoice item also sends the BillingList signal.
    pub fn statement_menu_closed(&mut self, st: &Statement, ok: bool) -> Result<()> {
        if !ok {
            if let Some(cur) = self.db.select_one::<Statement>(st.statement_num)? {
                self.statements_delete(&[cur], false)?;
            } else {
                self.statements_delete(&[st.clone()], false)?;
            }
        }
        if st.is_invoice {
            self.billing_list_signal()?;
        }
        Ok(())
    }
}

/// A double as .NET Framework's ToString() writes it (15 significant digits, no trailing zeros).
fn net_double(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let g: f64 = format!("{x:.14e}").parse().unwrap_or(x);
    format!("{g}")
}
