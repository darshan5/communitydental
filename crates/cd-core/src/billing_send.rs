//! Manage > Billing's Send (FormBilling.butSend_Click and BillingL.SendStatements / PrintBatch / SendEBills /
//! SendTextMessages): the selected statements, in batches (by the guarantor's clinic with clinics on, else by the
//! electronic batch size), each made into its statement PDF in the patient's images, the mailed and in-person ones
//! put together for printing and marked sent, with 24.3's skips and its closing message.
//! Offline only: statements are not e-mailed, texted or sent to an electronic billing vendor.
use crate::{clinics, security_log, sheets_print, Result, Session};
use cd_model::*;

/// SkipReason, in its numbering (the skipped list is ordered by it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkipReason {
    BadEmailAddress,
    BadMailingAddress,
    BadSmsSetup,
    Misc,
}

impl SkipReason {
    pub fn name(self) -> &'static str {
        match self {
            SkipReason::BadEmailAddress => "BadEmailAddress",
            SkipReason::BadMailingAddress => "BadMailingAddress",
            SkipReason::BadSmsSetup => "BadSmsSetup",
            SkipReason::Misc => "Misc",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Skipped {
    pub pat_num: i64,
    pub reason: SkipReason,
    pub error: String,
}

/// What Send did: the counts, the skipped patients, the pages to print (Mail and InPerson statements, in order),
/// and the closing message (with the skipped patients' list to offer when there are any).
#[derive(Default)]
pub struct SendResult {
    pub printed: usize,
    pub emailed: usize,
    pub sent_elect: usize,
    pub texted: usize,
    pub skipped_deleted: usize,
    pub skipped: Vec<Skipped>,
    /// The master print document (PdfMasterDocument), when any statement was added to it.
    pub master: Option<sheets_print::Doc>,
    /// The PDF bytes of the master document.
    pub master_pdf: Option<Vec<u8>>,
    pub message: String,
    /// "Skipped Patients..." and one line per skipped patient, shown when the user answers Yes to the message.
    pub skipped_list: String,
    /// Stopped part way with this prompt (no SMTP server, aging locked, ...).
    pub stopped: Option<String>,
}

/// The questions Send asks before it starts.
pub enum SendCheck {
    /// "Please select items first."
    NothingSelected,
    /// Not built in this program (e-mailing, electronic vendors).
    NotBuilt(String),
    /// Ready: the questions to ask (in order), then send.
    Ask(Vec<String>),
}

const WAIT_QUESTION: &str = "Please be prepared to wait up to ten minutes while all the bills get processed.\r\nOnce complete, the pdf print preview will be launched in Adobe Reader.  You will print from that program.  Continue?";
const SMS_QUESTION: &str = "Cannot send blank text messages. Please update the SMS Statements template in Billing Defaults. Statements will still be printed and sent electronically.  Continue?";
/// The question SendStatements asks when an electronic statement covers all account history.
pub const HISTORY_QUESTION: &str = "Sending statements electronically for all account history could result in many pages. Continue?";

impl Session {
    /// The checks and questions of butSend_Click before sending, plus this program's refusals for what it can't do
    /// offline: e-mailing statements when an SMTP server is set up (24.3 would send them), and electronic billing
    /// to a vendor.
    pub fn billing_send_check(&mut self, statement_nums: &[i64]) -> Result<SendCheck> {
        if statement_nums.is_empty() {
            return Ok(SendCheck::NothingSelected);
        }
        let list = self.billing_send_statements(statement_nums)?;
        let elect = self.db.pref("BillingUseElectronic")?.unwrap_or_default().trim().parse::<i64>().unwrap_or(0);
        if elect != 0 && list.iter().any(|s| s.mode == StatementMode::Electronic) {
            return Ok(SendCheck::NotBuilt("Sending statements to an electronic billing vendor is not built yet in this program.".into()));
        }
        for st in list.iter().filter(|s| s.mode == StatementMode::Email && !s.is_sent) {
            let clinic = self.db.select_one::<Patient>(st.pat_num)?.map_or(0, |p| p.clinic_num);
            let smtp = self.billing_sender_smtp(clinic)?;
            if !smtp.is_empty() {
                return Ok(SendCheck::NotBuilt("E-mailing statements is not built yet in this program.".into()));
            }
        }
        let mut ask = vec![WAIT_QUESTION.to_string()];
        if self.db.pref("BillingDefaultsSmsTemplate")?.unwrap_or_default().trim().is_empty() {
            ask.push(SMS_QUESTION.to_string());
        }
        Ok(SendCheck::Ask(ask))
    }

    /// True when SendStatements will ask HISTORY_QUESTION: the first electronic statement covers all history (or the
    /// billing options' start date was the minimum).
    pub fn billing_send_history_question(&mut self, statement_nums: &[i64], history_start_min: bool) -> Result<bool> {
        let list = self.billing_send_statements(statement_nums)?;
        Ok(list.iter().find(|s| s.mode == StatementMode::Electronic).is_some_and(|s| history_start_min || chrono::Datelike::year(&s.date_range_from) < 1880))
    }

    /// EmailAddresses.GetByClinic's SMTP server (the clinic's address, else the practice default, else the first one
    /// not for a user).
    fn billing_sender_smtp(&mut self, clinic_num: i64) -> Result<String> {
        let mut num = 0;
        if clinics::enabled(&mut self.db)? && clinic_num != 0 {
            if let Some(c) = self.db.select_one::<Clinic>(clinic_num)? {
                num = c.email_address_num;
            }
        }
        let mut addr = if num != 0 { self.db.select_one::<EmailAddress>(num)? } else { None };
        if addr.is_none() {
            let def = self.db.pref("EmailDefaultAddressNum")?.unwrap_or_default().trim().parse::<i64>().unwrap_or(0);
            addr = self.db.select_one::<EmailAddress>(def)?;
        }
        if addr.is_none() {
            addr = self.db.select::<EmailAddress>("WHERE UserNum = 0 ORDER BY EmailAddressNum LIMIT 1", ())?.into_iter().next();
        }
        Ok(addr.map_or(String::new(), |a| a.smt_pserver))
    }

    /// Statements.GetStatements: by patient name with clinics on and PrintStatementsAlphabetically, else in the
    /// order given (the grid's).
    fn billing_send_statements(&mut self, nums: &[i64]) -> Result<Vec<Statement>> {
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let alpha = clinics::enabled(&mut self.db)? && self.db.pref("PrintStatementsAlphabetically")?.as_deref() == Some("1");
        if alpha {
            return Ok(self.db.select::<Statement>(&format!("INNER JOIN patient ON patient.PatNum = statement.PatNum WHERE statement.StatementNum IN ({list}) ORDER BY patient.LName, patient.FName"), ())?);
        }
        let mut v = self.db.select::<Statement>(&format!("WHERE StatementNum IN ({list})"), ())?;
        let pos = |n: i64| nums.iter().position(|x| *x == n).unwrap_or(usize::MAX);
        // OrderBy: stable.
        v.sort_by(|a, b| pos(a.statement_num).cmp(&pos(b.statement_num)));
        Ok(v)
    }

    /// BillingL.SendStatements (from FormBilling): aging, the history question's answer, the batches, each printed,
    /// e-billed and texted as far as this program does offline, then the closing message.
    /// `history_proceeded`: HISTORY_QUESTION was asked and answered Yes (the caller stops on No).
    pub fn billing_send(&mut self, statement_nums: &[i64], history_proceeded: bool) -> Result<SendResult> {
        let mut r = SendResult::default();
        if let Err(e) = self.run_aging_enterprise("FormBilling") {
            r.stopped = Some(e.0);
            return Ok(r);
        }
        let list = self.billing_send_statements(statement_nums)?;
        if history_proceeded {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::Billing, 0, "User proceeded with electronic billing for all dates.", 0)?;
        }
        let clinics_on = clinics::enabled(&mut self.db)?;
        // GetBatchesForStatements.
        let mut batches: Vec<(i64, Vec<Statement>)> = vec![];
        if clinics_on {
            for st in &list {
                let pat = self.db.select_one::<Patient>(st.pat_num)?.unwrap_or_default();
                let guar = self.db.select_one::<Patient>(pat.guarantor)?;
                let clinic = guar.map_or(pat.clinic_num, |g| g.clinic_num);
                match batches.iter_mut().find(|b| b.0 == clinic) {
                    Some(b) => b.1.push(st.clone()),
                    None => batches.push((clinic, vec![st.clone()])),
                }
            }
        } else {
            let elect = self.db.pref("BillingUseElectronic")?.unwrap_or_default().trim().parse::<i64>().unwrap_or(0);
            let mut max = self.db.pref("BillingElectBatchMax")?.unwrap_or_default().trim().parse::<usize>().unwrap_or(0);
            // BillingUseElectronicEnum: POS 3, EDS 4.
            if max == 0 || elect == 3 || elect == 4 {
                max = list.len().max(1);
            }
            for (i, st) in list.iter().enumerate() {
                if i % max == 0 {
                    batches.push((0, vec![]));
                }
                batches.last_mut().unwrap().1.push(st.clone());
            }
        }
        let template_blank = self.db.pref("BillingDefaultsSmsTemplate")?.unwrap_or_default().trim().is_empty();
        let today = crate::tasks_edit::client_now().date();
        let mut sent: Vec<i64> = vec![];
        let mut master = sheets_print::Doc { pages: vec![] };
        for (_clinic, mut batch) in batches {
            // PrintBatch: emails before electronic (a stable sort by Mode_).
            batch.sort_by(|a, b| a.mode.0.cmp(&b.mode.0));
            let mut ebills: Vec<Statement> = vec![];
            for st in &batch {
                if st.is_sent {
                    r.skipped.push(Skipped { pat_num: st.pat_num, reason: SkipReason::Misc, error: "Statement was adjusted elsewhere.".into() });
                    continue;
                }
                let Some(pat) = self.db.select_one::<Patient>(st.pat_num)? else {
                    r.skipped_deleted += 1;
                    continue;
                };
                if st.mode == StatementMode::Email {
                    if self.billing_sender_smtp(pat.clinic_num)?.is_empty() {
                        r.stopped = Some("You need to enter an SMTP server name in e-mail setup before you can send e-mail.".into());
                        return self.billing_send_finish(r, master);
                    }
                    if pat.email.is_empty() {
                        r.skipped.push(Skipped { pat_num: st.pat_num, reason: SkipReason::BadEmailAddress, error: "Empty patient Email".into() });
                        continue;
                    }
                }
                // CreateStatementPdfSheets (the batch writes no StatementProds).
                let made = self.statement_save_document_doc(st.clone(), false);
                let (saved, doc) = match made {
                    Ok((saved, _, _, _, doc)) => (saved, doc),
                    Err(e) => {
                        r.skipped.push(Skipped { pat_num: st.pat_num, reason: SkipReason::Misc, error: format!("Error creating PDF: {}", e.0) });
                        continue;
                    }
                };
                if saved.doc_num == 0 {
                    r.stopped = Some("Failed to save PDF.  In Setup, DataPaths, please make sure the top radio button is checked.".into());
                    return self.billing_send_finish(r, master);
                }
                if st.mode == StatementMode::InPerson || st.mode == StatementMode::Mail {
                    master.pages.extend(doc.pages);
                    r.printed += 1;
                    sent.push(st.statement_num);
                    self.db.execute("UPDATE statement SET DateSent = ?, IsSent = 1 WHERE StatementNum = ?", (today.format("%Y-%m-%d").to_string(), st.statement_num))?;
                }
                if st.mode == StatementMode::Electronic {
                    let fam_guar = self.db.select_one::<Patient>(pat.guarantor)?.unwrap_or_default();
                    if fam_guar.address.trim().is_empty() || fam_guar.city.trim().is_empty() || fam_guar.state.trim().is_empty() || fam_guar.zip.trim().is_empty() {
                        r.skipped.push(Skipped { pat_num: st.pat_num, reason: SkipReason::BadMailingAddress, error: "Error with patient address".into() });
                        continue;
                    }
                    if st.statement_type == "LimitedStatement" || st.is_receipt || st.is_invoice {
                        r.skipped.push(Skipped { pat_num: st.pat_num, reason: SkipReason::Misc, error: "Limited statements, Receipts, and Invoices cannot be sent electronically.".into() });
                        continue;
                    }
                    ebills.push(st.clone());
                }
            }
            // SendEBills with 'No billing electronic' (the only electronic setting allowed here): every statement
            // fails to generate.
            for st in &ebills {
                r.skipped.push(Skipped {
                    pat_num: st.pat_num,
                    reason: SkipReason::Misc,
                    error: "Error sending statement: System.Exception: 'No billing electronic' is currently selected in Billing Defaults.".into(),
                });
            }
            // SendTextMessages: only the blank-template skip; texting itself is not built (a patient for whom texting
            // isn't an option is passed over, as it is in 24.3 without texting set up).
            for st in &batch {
                if r.skipped.iter().any(|x| x.pat_num == st.pat_num) || !sent.contains(&st.statement_num) {
                    continue;
                }
                if st.sms_send_status != AutoCommStatus::SendNotAttempted {
                    continue;
                }
                if template_blank {
                    r.skipped.push(Skipped { pat_num: st.pat_num, reason: SkipReason::BadSmsSetup, error: "SMS Statements template not setup".into() });
                }
            }
        }
        self.billing_send_finish(r, master)
    }

    /// The closing message (SendStatements' report) and the master PDF.
    fn billing_send_finish(&mut self, mut r: SendResult, master: sheets_print::Doc) -> Result<SendResult> {
        if !master.pages.is_empty() {
            r.master_pdf = Some(sheets_print::pdf::write(&master, "Statements"));
            r.master = Some(master);
        }
        if r.stopped.is_some() {
            return Ok(r);
        }
        let mut m = String::new();
        let count = |reason| r.skipped.iter().filter(|x| x.reason == reason).count();
        let c = count(SkipReason::BadEmailAddress);
        if c > 0 {
            m += &format!("Skipped due to missing or bad email address: {c}\r\n");
        }
        let c = count(SkipReason::BadMailingAddress);
        if c > 0 {
            m += &format!("Skipped due to missing or bad mailing address: {c}\r\n");
        }
        let c = count(SkipReason::BadSmsSetup);
        if c > 0 {
            m += &format!("No text message sent due to SMS setup issue: {c}\r\n");
        }
        if r.skipped_deleted > 0 {
            m += &format!("Skipped due to being deleted by another user: {}\r\n", r.skipped_deleted);
        }
        let c = count(SkipReason::Misc);
        if c > 0 {
            m += &format!("Skipped due to miscellaneous error: {c}\r\n");
        }
        m += &format!("Printed: {}\r\nEmailed: {}\r\nSentElect: {}\r\nTexted: {}", r.printed, r.emailed, r.sent_elect, r.texted);
        if !r.skipped.is_empty() {
            m += "\r\n\r\nWould you like to see skipped patnums?";
            let mut sorted = r.skipped.clone();
            sorted.sort_by(|a, b| (a.reason as i32).cmp(&(b.reason as i32)));
            r.skipped_list = "Skipped Patients...\r\n".to_string() + &sorted.iter().map(|x| format!("PatNum: {} ({}) {}", x.pat_num, x.reason.name(), x.error)).collect::<Vec<_>>().join("\r\n");
        }
        r.message = m;
        Ok(r)
    }
}
