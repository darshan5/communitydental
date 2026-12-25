//! The Statement button's other items and the statement window (ControlAccount menuItemStatementWalkout /
//! menuItemReceipt / menuItemStatementMore, and FormStatementOptions for one statement): the statement each item
//! makes, the window's boxes as 24.3 loads them, Save (SaveToDb then SaveAsDocument), Print (butPrintSheets),
//! Delete (Statements.DeleteStatements) and closing.
use super::StmtData;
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
            st,
        };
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
        self.billing_list_signal()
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
        self.guarantor_bal(pat, &mut o.st)?;
        self.statement_options_to_db(o)?;
        let (st, sheet, data, pdf) = self.statement_save_document(o.st.clone())?;
        o.st = st.clone();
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

    /// checkIsSent_Click after OK on a sent statement: its archived PDF deleted at once and detached.
    pub fn stmt_options_unsend(&mut self, o: &mut StmtOptions) -> Result<()> {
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
