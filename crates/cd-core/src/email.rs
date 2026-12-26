//! Manage > Emails (FormEmailInbox) for the mail already in the database: the addresses the user may read, the inbox
//! and sent lists with their filters and 24.3's sort, read and unread, Change Patient, the Show In flags, delete or
//! hide, search, and opening a message.
use crate::format::name_lf;
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use std::collections::HashMap;

// EmailSentOrReceived values.
const NEITHER: i64 = 0;
const SENT: i64 = 1;
const RECEIVED: i64 = 2;
const READ: i64 = 3;
const WEB_RECEIVED: i64 = 4;
const WEB_RECD_READ: i64 = 5;
const WEB_SENT: i64 = 6;
const WEB_SENT_READ: i64 = 7;
const SENT_DIRECT: i64 = 8;
const RECEIVED_ENCRYPTED: i64 = 9;
const RECEIVED_DIRECT: i64 = 10;
const READ_DIRECT: i64 = 11;
const ACK_PROCESSED: i64 = 12;
const ACK_NOT_SENT: i64 = 13;
const SECURE_SENT: i64 = 14;
const SECURE_UNREAD: i64 = 15;
const SECURE_READ: i64 = 16;
const SEND_FAILED: i64 = 17;

// EmailPlatform flags.
const UNSECURE: u32 = 1;
const DIRECT: u32 = 2;
const ACK: u32 = 4;
const WEBMAIL: u32 = 8;
const SECURE: u32 = 16;
const ALL: u32 = !0;

fn unread_types(p: u32) -> Vec<i64> {
    let mut v = vec![];
    if p & UNSECURE != 0 {
        v.push(RECEIVED);
    }
    if p & DIRECT != 0 {
        v.extend([RECEIVED_ENCRYPTED, RECEIVED_DIRECT]);
    }
    if p & WEBMAIL != 0 {
        v.push(WEB_RECEIVED);
    }
    if p & SECURE != 0 {
        v.push(SECURE_UNREAD);
    }
    v
}

fn read_types(p: u32) -> Vec<i64> {
    let mut v = vec![];
    if p & UNSECURE != 0 {
        v.push(READ);
    }
    if p & DIRECT != 0 {
        v.push(READ_DIRECT);
    }
    if p & WEBMAIL != 0 {
        v.push(WEB_RECD_READ);
    }
    if p & SECURE != 0 {
        v.push(SECURE_READ);
    }
    v
}

fn sent_types(p: u32, fails: bool) -> Vec<i64> {
    let mut v = vec![];
    if p & UNSECURE != 0 {
        v.push(SENT);
    }
    if p & DIRECT != 0 {
        v.push(SENT_DIRECT);
    }
    if p & WEBMAIL != 0 {
        v.extend([WEB_SENT, WEB_SENT_READ]);
    }
    if p & SECURE != 0 {
        v.push(SECURE_SENT);
    }
    if p & ACK != 0 {
        v.push(ACK_PROCESSED);
    }
    if fails {
        v.push(SEND_FAILED);
    }
    v
}

fn is_type(s: i64, p: u32) -> bool {
    unread_types(p).contains(&s) || read_types(p).contains(&s) || sent_types(p, false).contains(&s)
}

pub fn is_received(s: i64) -> bool {
    unread_types(ALL).contains(&s) || read_types(ALL).contains(&s)
}
pub fn is_unread(s: i64) -> bool {
    unread_types(ALL).contains(&s)
}
pub fn is_sent(s: i64) -> bool {
    sent_types(ALL, false).contains(&s)
}
pub fn is_secure_webmail(s: i64) -> bool {
    is_type(s, WEBMAIL)
}

/// EmailMessages.GetEmailSentOrReceivedDescript.
pub fn sent_or_received_descript(s: i64) -> &'static str {
    if is_type(s, UNSECURE) {
        "Regular Email"
    } else if is_type(s, DIRECT | ACK) || s == ACK_NOT_SENT {
        "Encrypted Email"
    } else if is_type(s, WEBMAIL) {
        "Secure Web Mail"
    } else if is_type(s, SECURE) {
        "Secure Email"
    } else if s == NEITHER {
        "Unsent"
    } else {
        ""
    }
}

fn sent_or_received_name(s: i64) -> &'static str {
    [
        "Neither", "Sent", "Received", "Read", "WebMailReceived", "WebMailRecdRead", "WebMailSent", "WebMailSentRead", "SentDirect", "ReceivedEncrypted", "ReceivedDirect",
        "ReadDirect", "AckDirectProcessed", "AckDirectNotSent", "SecureEmailSent", "SecureEmailReceivedUnread", "SecureEmailReceivedRead", "SendFailed",
    ]
    .get(s as usize)
    .copied()
    .unwrap_or("")
}

/// EmailMessageSource names, in enum order.
pub const SOURCES: [&str; 29] = [
    "Undefined", "Legacy", "Confirmation", "Cryo", "EConfirmation", "EHR", "EReminder", "Forward", "Hosting", "JobManager", "Manual", "PatPortalInvite", "PatPortalReset",
    "PaymentReceipt", "Promotion", "Recall", "Reply", "Sheet", "Statement", "ThankYou", "TreatmentPlan", "Verification", "WebMail", "WebSchedASAP", "WebSchedRecall",
    "GeneralMessage", "NewPatThankYou", "MsgToPay", "",
];
const AUTOMATED: [&str; 8] = ["EConfirmation", "EReminder", "PatPortalInvite", "PatPortalReset", "Promotion", "ThankYou", "WebSchedASAP", "WebSchedRecall"];

/// EmailMessage.GetMsgTypesForEmailClient: the manual sources (not automated, not Cryo or JobManager outside HQ, not
/// WebMail) or the automated ones.
pub fn client_sources(automated: bool) -> Vec<&'static str> {
    if automated {
        return AUTOMATED.to_vec();
    }
    SOURCES[..28].iter().copied().filter(|s| !AUTOMATED.contains(s) && *s != "Cryo" && *s != "JobManager" && *s != "WebMail").collect()
}

/// HideInFlags shown in the Show In list (all but None and AccountProgNotes), with their descriptions.
pub const SHOW_IN: [(i64, &str); 4] = [(1, "Email Inbox"), (2, "Appointment Edit"), (4, "Chart Progress Notes"), (16, "Account Commlog")];

/// EmailMessages.GetAddressSimple: the part in angle brackets, if any.
pub fn address_simple(a: &str) -> String {
    if a.is_empty() {
        return String::new();
    }
    match (a.find('<'), a.find('>')) {
        (Some(s), Some(e)) if e >= s + 1 => a[s + 1..e].trim().to_string(),
        (Some(_), Some(_)) => a.trim().to_string(),
        _ => a.trim().to_string(),
    }
}

/// An address in the drop-down (WebMail is the provider's patient portal mail).
#[derive(Clone, Debug, Default)]
pub struct MailAddress {
    pub address: EmailAddress,
    pub webmail_prov: i64,
    pub label: String,
}

impl MailAddress {
    pub fn is_webmail(&self) -> bool {
        self.address.email_username == "WebMail"
    }
}

/// A message as listed (body cut to 50 characters, attachments' names).
#[derive(Clone, Debug, Default)]
pub struct MailItem {
    pub msg: EmailMessage,
    pub attachments: Vec<String>,
}

/// A row of the inbox or the sent list.
#[derive(Clone, Debug, Default)]
pub struct MailRow {
    pub email_message_num: i64,
    pub bold: bool,
    pub cells: Vec<String>,
}

/// The window.
#[derive(Clone, Debug, Default)]
pub struct InboxView {
    pub addresses: Vec<MailAddress>,
    pub address_index: usize,
    /// false: Inbox, true: Sent Messages.
    pub sent_tab: bool,
    pub inbox: Vec<MailItem>,
    pub sent: Vec<MailItem>,
    pub show_hidden: bool,
    pub show_failed: bool,
    pub manual_sources: Vec<(&'static str, bool)>,
    pub automated_sources: Vec<(&'static str, bool)>,
    /// The date boxes (also the search's dates).
    pub date_from: String,
    pub date_to: String,
    pub search_body: String,
    pub search_email: String,
    pub search_pat: i64,
    pub search_attach: bool,
    pub searching: bool,
    pub inbox_searched: Vec<MailItem>,
    pub sent_searched: Vec<MailItem>,
    pub pat_names: HashMap<i64, String>,
    pub user_prov: i64,
}

/// DateTime.ToString() for en-US: 12/24/2026 9:05:03 AM.
fn date_time_long(t: NaiveDateTime) -> String {
    let (pm, h) = t.hour12();
    format!("{} {}:{:02}:{:02} {}", t.format("%-m/%-d/%Y"), h, t.minute(), t.second(), if pm { "PM" } else { "AM" })
}

/// ToShortDateString()+" "+ToShortTimeString(): 12/24/2026 9:05 AM.
fn date_time_short(t: NaiveDateTime) -> String {
    let (pm, h) = t.hour12();
    format!("{} {}:{:02} {}", t.format("%-m/%-d/%Y"), h, t.minute(), if pm { "PM" } else { "AM" })
}

fn parse_date(text: &str) -> Option<NaiveDate> {
    crate::format::parse_short_date(text)
}

impl InboxView {
    pub fn address(&self) -> &MailAddress {
        &self.addresses[self.address_index]
    }

    fn pat_name(&self, n: i64) -> String {
        if n == 0 {
            return String::new();
        }
        self.pat_names.get(&n).cloned().unwrap_or_default()
    }

    /// FillGridInbox: From, Subject, Date Received, MessageType, Sig, Patient; unread bold; newest first.
    pub fn inbox_rows(&self) -> Vec<MailRow> {
        let a = self.address();
        let base = if self.searching { &self.inbox_searched } else { &self.inbox };
        let user = a.address.email_username.to_lowercase();
        let list: Vec<&MailItem> = if !self.searching && a.is_webmail() {
            base.iter().filter(|m| m.msg.prov_num_web_mail == self.user_prov).collect()
        } else {
            base.iter().filter(|m| address_simple(&m.msg.recipient_address).to_lowercase().contains(&user)).collect()
        };
        let mut rows: Vec<(NaiveDateTime, MailRow)> = vec![];
        for m in list {
            if !self.show_hidden && m.msg.hide_in.0 & 1 != 0 {
                continue;
            }
            let s = m.msg.sent_or_received.0;
            let sig = if m.attachments.iter().any(|x| x.to_lowercase() == "smime.p7s") { "N" } else { "" };
            let pat = if is_secure_webmail(s) { m.msg.pat_num_subj } else { m.msg.pat_num };
            rows.push((
                m.msg.msg_date_time,
                MailRow {
                    email_message_num: m.msg.email_message_num,
                    bold: is_unread(s),
                    cells: vec![
                        m.msg.from_address.clone(),
                        m.msg.subject.clone(),
                        date_time_long(m.msg.msg_date_time),
                        sent_or_received_descript(s).into(),
                        sig.into(),
                        self.pat_name(pat),
                    ],
                },
            ));
        }
        // SortForced on Date Received, descending (DateParse to the second).
        crate::dotnet_sort::sort_by(&mut rows, |x, y| y.0.with_nanosecond(0).cmp(&x.0.with_nanosecond(0)));
        rows.into_iter().map(|r| r.1).collect()
    }

    /// FillGridSent: Sent From, Sent To, Subject, Date Sent, MsgType, MsgSource, IsAutomated, Sig, Patient (and
    /// FailReason when failed ones are shown); newest first.
    pub fn sent_rows(&self) -> Vec<MailRow> {
        let a = self.address();
        let mut addrs = vec![a.address.email_username.to_lowercase()];
        if !a.address.sender_address.is_empty() {
            addrs.push(a.address.sender_address.to_lowercase());
        }
        let base = if self.searching { &self.sent_searched } else { &self.sent };
        let list: Vec<&MailItem> = if !self.searching && a.is_webmail() {
            base.iter().filter(|m| m.msg.prov_num_web_mail == self.user_prov).collect()
        } else {
            base.iter().filter(|m| addrs.contains(&address_simple(&m.msg.from_address).to_lowercase())).collect()
        };
        let chosen: Vec<&str> = self.manual_sources.iter().chain(&self.automated_sources).filter(|x| x.1).map(|x| x.0).collect();
        let mut rows: Vec<(NaiveDateTime, MailRow)> = vec![];
        for m in list {
            if !self.show_hidden && m.msg.hide_in.0 & 1 != 0 {
                continue;
            }
            let s = m.msg.sent_or_received.0;
            if a.is_webmail() {
                if !sent_types(WEBMAIL, false).contains(&s) {
                    continue;
                }
            } else if !chosen.contains(&m.msg.msg_type.as_str()) {
                continue;
            }
            if !self.show_failed && s == SEND_FAILED {
                continue;
            }
            let sig = if m.attachments.iter().any(|x| x.to_lowercase() == "smime.p7s") { "N" } else { "" };
            let pat = if is_secure_webmail(s) { m.msg.pat_num_subj } else { m.msg.pat_num };
            let mut cells = vec![
                m.msg.from_address.clone(),
                m.msg.to_address.clone(),
                m.msg.subject.clone(),
                date_time_short(m.msg.msg_date_time),
                sent_or_received_name(s).into(),
                m.msg.msg_type.clone(),
                if AUTOMATED.contains(&m.msg.msg_type.as_str()) { "X".into() } else { String::new() },
                sig.into(),
                self.pat_name(pat),
            ];
            if self.show_failed {
                cells.push(m.msg.fail_reason.clone());
            }
            let t = m.msg.msg_date_time;
            let key = t.with_second(0).and_then(|t| t.with_nanosecond(0)).unwrap_or(t);
            rows.push((key, MailRow { email_message_num: m.msg.email_message_num, bold: false, cells }));
        }
        crate::dotnet_sort::sort_by(&mut rows, |x, y| y.0.cmp(&x.0));
        rows.into_iter().map(|r| r.1).collect()
    }

    fn find(&self, num: i64) -> Option<&MailItem> {
        self.inbox.iter().chain(&self.sent).chain(&self.inbox_searched).chain(&self.sent_searched).find(|m| m.msg.email_message_num == num)
    }

    fn find_mut(&mut self, num: i64) -> impl Iterator<Item = &mut MailItem> {
        self.inbox.iter_mut().chain(self.sent.iter_mut()).chain(self.inbox_searched.iter_mut()).chain(self.sent_searched.iter_mut()).filter(move |m| m.msg.email_message_num == num)
    }

    /// RefreshShowIn: for each Show In flag, whether it shows and whether it varies among the messages chosen.
    pub fn show_in(&self, chosen: &[i64]) -> Option<Vec<(bool, bool)>> {
        let first = self.find(*chosen.first()?)?;
        let h0 = first.msg.hide_in.0;
        Some(
            SHOW_IN
                .iter()
                .map(|(f, _)| {
                    let varies = chosen.iter().filter_map(|n| self.find(*n)).any(|m| (m.msg.hide_in.0 & f != 0) != (h0 & f != 0));
                    (varies || h0 & f == 0, varies)
                })
                .collect(),
        )
    }
}

impl Session {
    /// FillComboEmail: the user's own address first, then the practice default, then those not tied to a user (no
    /// clinics), and WebMail for providers.
    fn mail_addresses(&mut self) -> Result<Vec<MailAddress>> {
        let user = self.user.user_num;
        let default: i64 = self.db.pref("EmailDefaultAddressNum")?.and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        // With clinics on, an address with no user shows only when it belongs to one of the user's clinics or to no
        // clinic at all (FillComboEmail).
        let (mine, any): (Vec<i64>, Vec<i64>) = if crate::clinics_more::on(&mut self.db)? {
            let u = self.user.clone();
            (crate::clinics::for_user(&mut self.db, &u, false)?.into_iter().map(|c| c.email_address_num).collect(), crate::clinics::all(&mut self.db)?.into_iter().map(|c| c.email_address_num).collect())
        } else {
            (vec![], vec![])
        };
        let mut list: Vec<EmailAddress> = self
            .db
            .select::<EmailAddress>("", ())?
            .into_iter()
            .filter(|x| x.user_num == user || x.email_address_num == default || (x.user_num == 0 && mine.contains(&x.email_address_num)) || (x.user_num == 0 && !any.contains(&x.email_address_num)))
            .collect();
        // OrderByDescending(user's) then (default): stable.
        list.sort_by_key(|x| (x.user_num != user, x.email_address_num != default));
        let mut out: Vec<MailAddress> = list
            .into_iter()
            .map(|a| {
                let label = if default != 0 && a.email_address_num == default {
                    format!("Default <{}>", a.email_username)
                } else if user == a.user_num {
                    format!("Me <{}>", a.email_username)
                } else {
                    a.email_username.clone()
                };
                MailAddress { address: a, webmail_prov: 0, label }
            })
            .collect();
        if self.user.prov_num != 0 {
            out.push(MailAddress { address: EmailAddress { email_username: "WebMail".into(), ..Default::default() }, webmail_prov: self.user.prov_num, label: "WebMail".into() });
        }
        Ok(out)
    }

    /// FormEmailInbox_Load: the addresses (refused when there are none), the last month, every manual source chosen.
    pub fn inbox_open(&mut self) -> Result<InboxView> {
        let addresses = self.mail_addresses()?;
        if addresses.is_empty() {
            return fail("No email addresses available for current user.  Edit email address info in the File menu or Setup menu.");
        }
        let today = self.db.now()?.date();
        let mut v = InboxView {
            addresses,
            date_from: crate::format::short_date_raw(today - chrono::Duration::days(31)),
            date_to: crate::format::short_date_raw(today),
            user_prov: self.user.prov_num,
            ..Default::default()
        };
        let webmail = v.address().is_webmail();
        v.manual_sources = client_sources(false).into_iter().map(|s| (s, !webmail)).collect();
        v.automated_sources = client_sources(true).into_iter().map(|s| (s, false)).collect();
        self.inbox_refresh(&mut v)?;
        Ok(v)
    }

    /// EmailMessages.GetMailboxForAddress for the inbox and the sent list (bodies cut to 50 characters).
    fn mailbox(&mut self, a: &MailAddress, from: Option<NaiveDate>, to: Option<NaiveDate>, inbox: bool, sent: bool) -> Result<Vec<MailItem>> {
        let from = from.unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let to = to.unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap()) + chrono::Duration::days(1);
        let esc = |s: &str| s.replace('\\', "\\\\").replace('\'', "\\'");
        let join = |v: Vec<i64>| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut cond = String::new();
        if a.webmail_prov == 0 {
            if inbox {
                let types = [unread_types(ALL & !WEBMAIL), read_types(ALL & !WEBMAIL)].concat();
                cond += &format!(" (SentOrReceived IN ({}) AND RecipientAddress = '{}') ", join(types), esc(a.address.email_username.trim()));
            }
            if sent {
                if !cond.is_empty() {
                    cond += " OR ";
                }
                cond += &format!(" (SentOrReceived IN ({}) AND (FromAddress LIKE '%{}%'", join(sent_types(ALL & !ACK, true)), esc(address_simple(&a.address.email_username).trim()));
                if !a.address.sender_address.is_empty() && address_simple(&a.address.sender_address).trim() != address_simple(&a.address.email_username) {
                    cond += &format!(" OR FromAddress LIKE '%{}%'", esc(address_simple(&a.address.sender_address).trim()));
                }
                cond += ")) ";
            }
        } else {
            let mut types = vec![];
            if inbox {
                types.extend(read_types(WEBMAIL));
                types.extend(unread_types(WEBMAIL));
            }
            if sent {
                types.extend(sent_types(WEBMAIL, false));
            }
            if !types.is_empty() {
                cond += &format!("ProvNumWebMail={} AND SentOrReceived IN ({}) ", a.webmail_prov, join(types));
            }
        }
        let sql = format!(
            "WHERE MsgDateTime BETWEEN '{}' AND '{}' AND ( {cond}) ORDER BY MsgDateTime",
            from.format("%Y-%m-%d"),
            to.format("%Y-%m-%d")
        );
        let mut msgs = self.db.select::<EmailMessage>(&sql, ())?;
        for m in &mut msgs {
            m.body_text = m.body_text.chars().take(50).collect();
            m.raw_email_in.clear();
        }
        let attach = self.attachments_for(&msgs)?;
        Ok(msgs.into_iter().map(|m| MailItem { attachments: attach.get(&m.email_message_num).cloned().unwrap_or_default(), msg: m }).collect())
    }

    fn attachments_for(&mut self, msgs: &[EmailMessage]) -> Result<HashMap<i64, Vec<String>>> {
        let mut out: HashMap<i64, Vec<String>> = HashMap::new();
        if msgs.is_empty() {
            return Ok(out);
        }
        let list = msgs.iter().map(|m| m.email_message_num.to_string()).collect::<Vec<_>>().join(",");
        for a in self.db.select::<EmailAttach>(&format!("WHERE EmailMessageNum IN ({list})"), ())? {
            out.entry(a.email_message_num).or_default().push(a.displayed_file_name);
        }
        Ok(out)
    }

    fn refresh_names(&mut self, v: &mut InboxView) -> Result<()> {
        let nums: Vec<i64> = v.inbox.iter().chain(&v.sent).chain(&v.inbox_searched).chain(&v.sent_searched).flat_map(|m| [m.msg.pat_num, m.msg.pat_num_subj]).filter(|n| *n != 0 && !v.pat_names.contains_key(n)).collect();
        for n in nums {
            if let Some(p) = self.db.select_one::<Patient>(n)? {
                v.pat_names.insert(n, name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i));
            }
        }
        Ok(())
    }

    /// RefreshLists: both mailboxes read again for the address and dates.
    pub fn inbox_refresh(&mut self, v: &mut InboxView) -> Result<()> {
        let a = v.address().clone();
        let (from, to) = (parse_date(&v.date_from), parse_date(&v.date_to));
        let all = self.mailbox(&a, from, to, true, true)?;
        v.inbox = all.iter().filter(|m| is_received(m.msg.sent_or_received.0)).cloned().collect();
        v.sent = all.into_iter().filter(|m| !is_received(m.msg.sent_or_received.0)).collect();
        if v.searching {
            self.inbox_search(v)?;
        }
        self.refresh_names(v)
    }

    /// comboEmailAddress changed: WebMail clears the source choices and Show Failed.
    pub fn inbox_set_address(&mut self, v: &mut InboxView, i: usize) -> Result<()> {
        v.address_index = i;
        if v.address().is_webmail() {
            for s in v.manual_sources.iter_mut().chain(v.automated_sources.iter_mut()) {
                s.1 = false;
            }
            v.show_failed = false;
        }
        self.inbox_refresh(v)
    }

    /// Clicking a message: an inbox message is marked read; the whole message is read for the preview.
    pub fn inbox_open_message(&mut self, v: &mut InboxView, num: i64) -> Result<Option<(EmailMessage, Vec<String>)>> {
        if !v.sent_tab {
            self.inbox_mark(v, &[num], true)?;
        }
        let Some(m) = self.db.select_one::<EmailMessage>(num)? else {
            self.inbox_refresh(v)?;
            return fail("Email has been deleted.");
        };
        let att = self.db.select::<EmailAttach>("WHERE EmailMessageNum = ?", (num,))?.into_iter().map(|a| a.displayed_file_name).collect();
        Ok(Some((m, att)))
    }

    /// Mark Read / Mark Unread (UpdateSentOrReceivedRead / Unread).
    pub fn inbox_mark(&mut self, v: &mut InboxView, nums: &[i64], read: bool) -> Result<()> {
        for &n in nums {
            let Some(cur) = v.find(n).map(|m| m.msg.sent_or_received.0) else { continue };
            let new = if read {
                match cur {
                    RECEIVED => READ,
                    WEB_RECEIVED => WEB_RECD_READ,
                    RECEIVED_DIRECT => READ_DIRECT,
                    SECURE_UNREAD => SECURE_READ,
                    x => x,
                }
            } else {
                match cur {
                    READ => RECEIVED,
                    WEB_RECD_READ => WEB_RECEIVED,
                    READ_DIRECT => RECEIVED_DIRECT,
                    SECURE_READ => SECURE_UNREAD,
                    x => x,
                }
            };
            if new == cur {
                continue;
            }
            self.db.execute(&format!("UPDATE emailmessage SET SentOrReceived={new} WHERE EmailMessageNum=?"), (n,))?;
            for m in v.find_mut(n) {
                m.msg.sent_or_received = EmailSentOrReceived(new);
            }
        }
        Ok(())
    }

    /// Change Patient: the messages moved to the patient chosen. Returns 24.3's message.
    pub fn inbox_change_patient(&mut self, v: &mut InboxView, nums: &[i64], pat_num: i64) -> Result<String> {
        if nums.is_empty() {
            return fail("Please select an email message.");
        }
        for &n in nums {
            self.db.execute("UPDATE emailmessage SET PatNum=? WHERE EmailMessageNum=?", (pat_num, n))?;
            for a in self.db.select::<EmailAttach>("WHERE EmailMessageNum = ?", (n,))? {
                self.db.execute("UPDATE ehrsummaryccd SET PatNum=? WHERE EmailAttachNum=?", (pat_num, a.email_attach_num))?;
            }
            for m in v.find_mut(n) {
                m.msg.pat_num = pat_num;
            }
        }
        self.refresh_names(v)?;
        Ok(format!("Email messages moved successfully: {}", nums.len()))
    }

    /// The Show In list clicked: `showing` is what the list now shows; the messages' HideIn set to the rest.
    pub fn inbox_set_show_in(&mut self, v: &mut InboxView, nums: &[i64], showing: &[bool]) -> Result<()> {
        let all: i64 = SHOW_IN.iter().map(|x| x.0).sum();
        let shown: i64 = SHOW_IN.iter().zip(showing).filter(|(_, s)| **s).map(|(x, _)| x.0).sum();
        let hide = all - shown;
        for &n in nums {
            let Some(cur) = v.find(n).map(|m| m.msg.hide_in.0) else { continue };
            if cur == hide {
                continue;
            }
            self.db.execute("UPDATE emailmessage SET HideIn=? WHERE EmailMessageNum=?", (hide, n))?;
            for m in v.find_mut(n) {
                m.msg.hide_in = HideInFlags(hide);
            }
        }
        Ok(())
    }

    /// Delete after "Permanently delete or hide selected email(s)?": a patient's message is hidden everywhere but the
    /// Account commlog and the Chart; web mail is deleted with an audit entry; the rest deleted.
    pub fn inbox_delete(&mut self, v: &mut InboxView, nums: &[i64]) -> Result<()> {
        for &n in nums {
            let Some(m) = v.find(n).map(|m| m.msg.clone()) else { continue };
            if m.pat_num != 0 {
                self.db.execute("UPDATE emailmessage SET HideIn=? WHERE EmailMessageNum=?", (1 + 2, n))?;
                continue;
            }
            self.db.execute("DELETE FROM emailmessage WHERE EmailMessageNum=?", (n,))?;
            if is_secure_webmail(m.sent_or_received.0) {
                let mut t = String::new();
                t += &format!("\r\nFrom: {}. ", m.from_address);
                t += &format!("\r\nTo: {}. ", m.to_address);
                if !m.subject.is_empty() {
                    t += &format!("\r\nSubject: {}. ", m.subject);
                }
                if !m.body_text.is_empty() {
                    let chars: Vec<char> = m.body_text.chars().collect();
                    if chars.len() > 50 {
                        t += &format!("\r\nBody Text: {}... ", chars[..49].iter().collect::<String>());
                    } else {
                        t += &format!("\r\nBody Text: {}", m.body_text);
                    }
                }
                if m.msg_date_time.date().year_ce().1 > 1 {
                    t += &format!("\r\nDate: {}. ", crate::format::short_date_raw(m.msg_date_time.date()));
                }
                let user = self.user.clone();
                crate::security_log::write(&mut self.db, &user, EnumPermType::WebMailDelete, m.pat_num, &format!("Webmail deleted. {t}"), 0)?;
            }
        }
        self.inbox_refresh(v)
    }

    /// Search: refused without criteria; with body text the database is searched, otherwise the lists are filtered.
    pub fn inbox_search_start(&mut self, v: &mut InboxView) -> Result<()> {
        if v.search_body.is_empty() && v.date_from.is_empty() && v.date_to.is_empty() && v.search_email.is_empty() && v.search_pat == 0 && !v.search_attach {
            return fail("Please specify some search criteria before searching.");
        }
        v.searching = true;
        self.inbox_search(v)
    }

    /// FillSearch.
    fn inbox_search(&mut self, v: &mut InboxView) -> Result<()> {
        let from = parse_date(&v.date_from);
        let to = parse_date(&v.date_to);
        if !v.search_body.is_empty() {
            let esc = |s: &str| s.replace('\\', "\\\\").replace('\'', "\\'");
            let mut sql = "WHERE TRUE ".to_string();
            if v.search_pat != 0 {
                sql += &format!("AND PatNum={} ", v.search_pat);
            }
            if !v.search_email.is_empty() {
                let e = esc(&v.search_email);
                sql += &format!("AND (FromAddress LIKE '%{e}%' OR ToAddress LIKE '%{e}%' OR RecipientAddress LIKE '%{e}%' OR CcAddress LIKE '%{e}%' OR BccAddress LIKE '%{e}%') ");
            }
            if let Some(d) = from {
                sql += &format!("AND DATE(MsgDateTime)>='{}' ", d.format("%Y-%m-%d"));
            }
            if let Some(d) = to {
                sql += &format!("AND DATE(MsgDateTime)<='{}' ", d.format("%Y-%m-%d"));
            }
            let b = esc(&v.search_body);
            sql += &format!("AND (Subject LIKE '%{b}%' OR BodyText LIKE '%{b}%')");
            let msgs = self.db.select::<EmailMessage>(&sql, ())?;
            let att = self.attachments_for(&msgs)?;
            let mut items: Vec<MailItem> = msgs.into_iter().map(|m| MailItem { attachments: att.get(&m.email_message_num).cloned().unwrap_or_default(), msg: m }).collect();
            if v.search_attach {
                items.retain(|m| !m.attachments.is_empty());
            }
            v.inbox_searched = items.iter().filter(|m| is_received(m.msg.sent_or_received.0)).cloned().collect();
            v.sent_searched = items.into_iter().filter(|m| is_sent(m.msg.sent_or_received.0)).collect();
        } else {
            let term = v.search_email.to_lowercase();
            let keep = |m: &MailItem| {
                (v.search_pat == 0 || m.msg.pat_num == v.search_pat)
                    && (term.is_empty()
                        || [&m.msg.from_address, &m.msg.to_address, &m.msg.recipient_address, &m.msg.cc_address, &m.msg.bcc_address].iter().any(|a| a.to_lowercase().contains(&term)))
                    && (!v.search_attach || !m.attachments.is_empty())
                    && from.is_none_or(|d| m.msg.msg_date_time.date() >= d)
                    && to.is_none_or(|d| m.msg.msg_date_time.date() <= d)
            };
            v.inbox_searched = v.inbox.iter().filter(|m| keep(m)).cloned().collect();
            v.sent_searched = v.sent.iter().filter(|m| keep(m)).cloned().collect();
        }
        self.refresh_names(v)
    }

    /// Clear: the search boxes emptied and the lists shown again.
    pub fn inbox_search_clear(&mut self, v: &mut InboxView) {
        v.search_body.clear();
        v.date_from.clear();
        v.date_to.clear();
        v.search_email.clear();
        v.search_pat = 0;
        v.search_attach = false;
        v.searching = false;
    }
}

use chrono::Datelike;

// ---------------------------------------------------------------------------------------------------------------
// FormEmailMessageEdit (composing): new, reply, reply all and forward as EmailMessages builds them, templates and
// autographs, attachments, Save (patient emails and drafts stay unsent: SentOrReceived Neither) and Send's checks.

/// The message being written, with what the window shows beside it.
#[derive(Clone, Debug, Default)]
pub struct Compose {
    pub msg: EmailMessage,
    pub attachments: Vec<EmailAttach>,
    /// No row yet (the window's IsNew).
    pub is_new: bool,
    /// The account the message goes out from (EmailAddressPreview).
    pub sender: EmailAddress,
    pub replying_to_secure: bool,
    pub patient: Option<Patient>,
    pub templates: Vec<EmailTemplate>,
    pub autographs: Vec<EmailAutograph>,
    /// The body shown as HTML (an HTML template), and whether it is raw HTML.
    pub is_html: bool,
    pub is_raw_html: bool,
    /// Saved at least once (DidEmailChange): the inbox is refreshed and a signal sent on close.
    pub changed: bool,
    /// The HTML the view shows (EmailPreviewControl.HtmlText): the markup translated, or raw HTML as it is.
    pub html_text: String,
    /// 24.3's "Error loading HTML." when the view could not be shown as HTML on opening.
    pub load_error: Option<String>,
}

impl Compose {
    /// Composing: the message is not sent or received yet (EmailMessages.IsUnsent).
    pub fn is_composing(&self) -> bool {
        self.msg.sent_or_received.0 == NEITHER
    }
    /// Save is only offered for a patient's email.
    pub fn can_save(&self) -> bool {
        self.msg.pat_num != 0
    }
}

/// ProcessInlineEncodedText: "=?charset?B|Q?text?=" words decoded.
pub fn inline_decoded(text: &str) -> String {
    let re = regex::Regex::new(r"=\?([^?]+)\?([^?]+)\?([^?]+)\?=").unwrap();
    re.replace_all(text, |c: &regex::Captures| {
        let charset = c[1].to_lowercase();
        let bytes = if c[2].eq_ignore_ascii_case("B") {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(c[3].trim()).unwrap_or_default()
        } else {
            decode_qp_bytes(&c[3].replace('_', " "))
        };
        decode_charset(&bytes, &charset)
    })
    .into_owned()
}

/// DecodeBodyText with "=": "=XX" (upper-case hexadecimal) becomes the byte; any other "=" stays.
fn decode_qp_bytes(text: &str) -> Vec<u8> {
    let mut out = vec![];
    let mut parts = text.split('=');
    out.extend_from_slice(parts.next().unwrap_or("").as_bytes());
    for p in parts {
        let b = p.as_bytes();
        if b.len() >= 2 && b[..2].iter().all(|c| c.is_ascii_digit() || (b'A'..=b'F').contains(c)) {
            out.push(u8::from_str_radix(&p[..2], 16).unwrap_or(0));
            out.extend_from_slice(&b[2..]);
        } else {
            out.push(b'=');
            out.extend_from_slice(b);
        }
    }
    out
}

fn decode_charset(bytes: &[u8], charset: &str) -> String {
    match charset {
        "iso-8859-1" | "latin1" | "windows-1252" | "cp1252" | "us-ascii" | "ascii" => bytes.iter().map(|&b| b as char).collect(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// HttpUtility.HtmlDecode for the named entities mail uses and numeric ones.
fn html_decode(s: &str) -> String {
    let re = regex::Regex::new(r"&(#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z]+);").unwrap();
    re.replace_all(s, |c: &regex::Captures| {
        let e = &c[1];
        let ch = if let Some(h) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
            u32::from_str_radix(h, 16).ok().and_then(char::from_u32)
        } else if let Some(d) = e.strip_prefix('#') {
            d.parse::<u32>().ok().and_then(char::from_u32)
        } else {
            match e {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                "copy" => Some('©'),
                "reg" => Some('®'),
                _ => None,
            }
        };
        ch.map(|x| x.to_string()).unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

/// A MIME leaf part: its content type, transfer encoding and body.
struct MimePart {
    content_type: String,
    encoding: String,
    disposition: String,
    /// The Content-ID header as it stands.
    content_id: String,
    body: String,
}

/// The headers (unfolded) and body of a MIME entity.
fn mime_split(raw: &str) -> (Vec<(String, String)>, String) {
    let raw = raw.replace("\r\n", "\n");
    let (head, body) = match raw.find("\n\n") {
        Some(i) => (raw[..i].to_string(), raw[i + 2..].to_string()),
        None => (raw.clone(), String::new()),
    };
    let mut headers: Vec<(String, String)> = vec![];
    for line in head.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(h) = headers.last_mut() {
                h.1 += " ";
                h.1 += line.trim();
            }
        } else if let Some((n, v)) = line.split_once(':') {
            headers.push((n.trim().to_lowercase(), v.trim().to_string()));
        }
    }
    (headers, body.replace('\n', "\r\n"))
}

/// GetMimeLeafNodes: the leaves of a message, multipart bodies followed down by their boundaries.
fn mime_leaves(raw: &str, out: &mut Vec<MimePart>) {
    let (headers, body) = mime_split(raw);
    let get = |n: &str| headers.iter().find(|h| h.0 == n).map(|h| h.1.clone()).unwrap_or_default();
    let ct = get("content-type");
    if ct.to_lowercase().starts_with("multipart/") {
        let low = ct.to_lowercase();
        if let Some(i) = low.find("boundary=") {
            let b = ct[i + 9..].split(';').next().unwrap_or("").trim().trim_matches('"').to_string();
            let delim = format!("--{b}");
            let parts: Vec<&str> = body.split(delim.as_str()).collect();
            for p in parts.iter().skip(1) {
                if p.starts_with("--") {
                    break;
                }
                // The line break before a boundary belongs to the boundary.
                let p = p.strip_suffix("\r\n").unwrap_or(p);
                mime_leaves(p.trim_start_matches(['\r', '\n']), out);
            }
            return;
        }
    }
    out.push(MimePart { content_type: ct, encoding: get("content-transfer-encoding"), disposition: get("content-disposition"), content_id: get("content-id"), body });
}

/// ProcessMimeTextPart: base64 text decoded, soft line breaks joined, "=XX" decoded.
fn mime_text(p: &MimePart) -> String {
    let low = p.content_type.to_lowercase();
    let charset = low.find("charset").and_then(|i| low[i + 7..].split_once('=')).map(|(_, r)| r.split(';').next().unwrap_or("").trim().trim_matches('"').to_string()).unwrap_or_else(|| "utf-8".into());
    let mut text = p.body.clone();
    if low.contains("text/") && p.encoding.to_lowercase().contains("base64") {
        use base64::Engine;
        let clean: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        text = decode_charset(&base64::engine::general_purpose::STANDARD.decode(clean).unwrap_or_default(), &charset);
    }
    let lines: Vec<&str> = text.split("\r\n").flat_map(|l| l.split('\n')).collect();
    let mut joined = String::new();
    for l in &lines {
        if let Some(x) = l.strip_suffix('=') {
            joined += x;
            continue;
        }
        joined += l;
        joined += "\r\n";
    }
    decode_charset(&decode_qp_bytes(&joined), &charset)
}

/// The account's address for matching (EmailMessages.GetAddressSimple of the user name and sender).
fn lower_contains(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

/// FillEmailAddressesForReply.
fn reply_addresses(reply: &mut EmailMessage, received: &EmailMessage, sender: &EmailAddress, reply_all: bool) {
    reply.to_address = inline_decoded(&received.from_address);
    if reply_all {
        for a in received.to_address.split(',') {
            let a = inline_decoded(a).trim().to_string();
            if lower_contains(&a, &sender.email_username) {
                continue;
            }
            if !sender.sender_address.is_empty() && lower_contains(&a, &sender.sender_address) {
                continue;
            }
            reply.to_address += &format!(",{a}");
        }
    }
    reply.from_address = inline_decoded(&received.recipient_address);
}

/// FillCCAddressesForReply (24.3's filter keeps an address unless it holds both the user name and the sender).
fn reply_cc(reply: &mut EmailMessage, received: &EmailMessage, sender: &EmailAddress) {
    if received.cc_address.is_empty() {
        return;
    }
    let list: Vec<String> = received
        .cc_address
        .split(',')
        .map(|x| inline_decoded(x).trim().to_string())
        .filter(|x| !lower_contains(x, &sender.email_username) || (!sender.sender_address.is_empty() && !lower_contains(x, &sender.sender_address)))
        .collect();
    reply.cc_address = list.join(",");
}

/// GetMimePartsForMimeTypes' leaves: a message that cannot be read (Health.Direct refuses one without a sender
/// address) has no parts.
fn readable_leaves(raw: &str) -> Vec<MimePart> {
    let mut leaves = vec![];
    if !raw.is_empty() {
        let (headers, _) = mime_split(raw);
        if headers.iter().any(|h| h.0 == "from" && address_simple(&h.1).contains('@')) {
            mime_leaves(raw, &mut leaves);
        }
    }
    leaves
}

/// The image parts (image/ then application/octet-stream), as GetMimePartsForMimeTypes lists them.
fn image_leaves(leaves: &[MimePart]) -> Vec<&MimePart> {
    let mut v: Vec<&MimePart> = leaves.iter().filter(|p| p.content_type.contains("image/")).collect();
    v.extend(leaves.iter().filter(|p| p.content_type.contains("application/octet-stream")));
    v
}

/// EmailMessages.GetMimeImageFileName: the name= (or filename=) value of the content type, else of the disposition.
fn mime_image_file_name(p: &MimePart) -> Option<String> {
    fn from_field(field: &str) -> Option<String> {
        let low = field.to_lowercase();
        let start = match low.find("name=") {
            Some(i) => i + 5,
            None => low.find("filename=")? + 9,
        };
        let end = field.get(start + 1..).and_then(|r| r.find(';')).map(|i| i + start + 1);
        let name = match end {
            Some(e) => &field[start..=e],
            None => &field[start..],
        };
        Some(name.replace('"', "").trim_end_matches(';').to_string())
    }
    from_field(&p.content_type).filter(|x| !x.is_empty()).or_else(|| from_field(&p.disposition))
}

/// ImageStore.HasImageExtension.
fn has_image_extension(name: &str) -> bool {
    let ext = std::path::Path::new(name).extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    [".jpg", ".jpeg", ".tga", ".bmp", ".tif", ".tiff", ".gif", ".emf", ".exif", ".ico", ".png", ".wmf", ".tig"].contains(&ext.as_str())
}

/// SetForwardOrReplyBody: the received body quoted with ">" under "On {date} {from} sent:".
fn quoted_body(received: &EmailMessage) -> String {
    let header = format!("\r\n\r\n\r\nOn {} {} sent:\r\n", crate::format::date_time(received.msg_date_time), inline_decoded(&received.from_address));
    let leaves = readable_leaves(&received.raw_email_in);
    let html = leaves.iter().find(|p| p.content_type.contains("text/html"));
    let text = leaves.iter().find(|p| p.content_type.contains("text/plain"));
    let body = if let Some(h) = html {
        let re = regex::Regex::new(r"<(.|\n)*?>").unwrap();
        html_decode(&re.replace_all(&mime_text(h), ""))
    } else if let Some(t) = text {
        html_decode(&mime_text(t))
    } else {
        received.body_text.clone()
    };
    let mark = ".!(-&>";
    let body = body.trim().replace("\r\n", mark);
    let body = body.trim().replace('\n', mark);
    let body = body.trim().replace('\r', mark);
    let body = body.trim().replace(mark, "\r\n>");
    format!("{header}>{body}")
}

/// Patients.GetNameFirstOrPrefML.
fn name_first_or_pref_ml(p: &Patient) -> String {
    let mut s = if p.preferred.is_empty() { p.f_name.clone() } else { p.preferred.clone() };
    if !p.middle_i.trim().is_empty() {
        if !s.is_empty() {
            s += " ";
        }
        s += &format!("{}.", p.middle_i);
    }
    if !s.is_empty() {
        s += " ";
    }
    s + &p.l_name
}

/// ReplaceTags.ReplaceOneTag: case-insensitive.
fn replace_tag(text: &mut String, tag: &str, value: &str) {
    let re = regex::RegexBuilder::new(&regex::escape(tag)).case_insensitive(true).build().unwrap();
    *text = re.replace_all(text, regex::NoExpand(value)).into_owned();
}

impl Session {
    /// Compose (FormEmailInbox): a new message from the chosen account, manual.
    pub fn compose_new(&mut self, sender: &EmailAddress, pat_num: i64) -> Result<Compose> {
        self.require(EnumPermType::EmailSend)?;
        let from = if sender.sender_address.is_empty() { sender.email_username.clone() } else { sender.sender_address.clone() };
        let msg = EmailMessage { pat_num, from_address: from, msg_type: "Manual".into(), ..Default::default() };
        self.compose_open(msg, vec![], sender, false)
    }

    /// Reply / Reply All (EmailMessages.CreateReply); secure mail is always Reply All.
    pub fn compose_reply(&mut self, received_num: i64, sender: &EmailAddress, reply_all: bool) -> Result<Compose> {
        self.require(EnumPermType::EmailSend)?;
        let Some(received) = self.db.select_one::<EmailMessage>(received_num)? else { return fail("Email has been deleted.") };
        let secure = is_type(received.sent_or_received.0, SECURE);
        let mut reply = create_reply(&received, sender, reply_all || secure);
        let att = self.reply_images(&mut reply, &received)?;
        self.compose_open(reply, att, sender, secure)
    }

    /// Forward (EmailMessages.CreateForward): from the account's user name.
    pub fn compose_forward(&mut self, received_num: i64, sender: &EmailAddress) -> Result<Compose> {
        self.require(EnumPermType::EmailSend)?;
        let Some(received) = self.db.select_one::<EmailMessage>(received_num)? else { return fail("Email has been deleted.") };
        let mut fwd = create_forward(&received, sender);
        let att = self.reply_images(&mut fwd, &received)?;
        self.compose_open(fwd, att, sender, false)
    }
}

/// EmailMessages.CreateReply.
pub fn create_reply(received: &EmailMessage, sender: &EmailAddress, reply_all: bool) -> EmailMessage {
    {
        let secure = is_type(received.sent_or_received.0, SECURE);
        let mut reply = EmailMessage { pat_num: received.pat_num, ..Default::default() };
        reply_addresses(&mut reply, &received, sender, reply_all);
        if !secure && reply_all {
            reply_cc(&mut reply, &received, sender);
        }
        let subject = inline_decoded(&received.subject);
        let t = subject.trim();
        reply.subject = if t.chars().count() >= 3 && t.chars().take(3).collect::<String>().to_lowercase() == "re:" { subject } else { format!("RE: {subject}") };
        reply.body_text = quoted_body(&received);
        reply.msg_type = "Reply".into();
        reply
    }
}

/// EmailMessages.CreateForward.
pub fn create_forward(received: &EmailMessage, sender: &EmailAddress) -> EmailMessage {
    {
        let mut fwd = EmailMessage { pat_num: received.pat_num, from_address: sender.email_username.clone(), ..Default::default() };
        let subject = inline_decoded(&received.subject);
        fwd.subject = if subject.trim().to_lowercase().starts_with("fwd:") { subject } else { format!("FWD: {subject}") };
        fwd.body_text = quoted_body(&received);
        fwd.msg_type = "Forward".into();
        fwd
    }
}

impl Session {

    /// An existing unsent message (a saved draft) opened again.
    pub fn compose_existing(&mut self, num: i64, sender: &EmailAddress) -> Result<Compose> {
        let Some(m) = self.db.select_one::<EmailMessage>(num)? else { return fail("Email has been deleted.") };
        let att = self.db.select::<EmailAttach>("WHERE EmailMessageNum = ?", (num,))?;
        let mut c = self.compose_open(m, att, sender, false)?;
        c.is_new = false;
        Ok(c)
    }

    /// FormEmailMessageEdit_Load for a new message: the patient, the templates and autographs, the user, and the
    /// default autograph (the first whose address matches the sender) added to the body unless it is HTML.
    pub(crate) fn compose_open(&mut self, mut msg: EmailMessage, attachments: Vec<EmailAttach>, sender: &EmailAddress, replying_to_secure: bool) -> Result<Compose> {
        let patient = if msg.pat_num == 0 { None } else { self.db.select_one::<Patient>(msg.pat_num)? };
        let is_new = msg.email_message_num == 0;
        if msg.sent_or_received.0 == NEITHER {
            msg.user_num = self.user.user_num;
        }
        let templates = self.db.select::<EmailTemplate>("ORDER BY Description", ())?;
        let autographs = self.db.select::<EmailAutograph>("ORDER BY Description", ())?;
        let is_raw_html = msg.html_type == EmailType::RawHtml;
        let is_html = msg.html_type != EmailType::Regular;
        let mut c = Compose { msg, attachments, is_new, sender: sender.clone(), replying_to_secure, patient, templates, autographs, is_html, is_raw_html, changed: false, html_text: String::new(), load_error: None };
        if c.is_html {
            // DisplayEmail: an HTML message opens in the HTML view; markup that cannot be translated opens as text.
            match self.compose_html(&c) {
                Ok(h) => c.html_text = h,
                Err(e) => {
                    c.is_html = false;
                    c.load_error = Some(format!("Error loading HTML.\r\n{e}"));
                }
            }
        }
        if c.is_composing() && c.is_new {
            if let Some(a) = self.compose_default_autograph(&c)? {
                if !autograph_is_html(&a.autograph_text) {
                    c.msg.body_text = insert_autograph(&c.msg.body_text, &a);
                }
            }
        }
        Ok(c)
    }

    /// EmailPreviewControl.TryGetFromEmailAddress: the sender account when the From box still shows it, otherwise the
    /// accounts whose user name or sender address matches the text. Err(()) when none matched.
    pub fn compose_from_accounts(&mut self, c: &Compose) -> Result<Vec<EmailAddress>> {
        let all = self.db.select::<EmailAddress>("ORDER BY EmailAddressNum", ())?;
        let from_preview = if c.sender.sender_address.is_empty() { &c.sender.email_username } else { &c.sender.sender_address };
        if c.sender.email_address_num != 0 && *from_preview == c.msg.from_address {
            return Ok(all.into_iter().filter(|a| a.email_address_num == c.sender.email_address_num).collect());
        }
        let from = c.msg.from_address.trim().to_lowercase();
        Ok(all
            .into_iter()
            .filter(|a| {
                let s = a.sender_address.trim().to_lowercase();
                let u = a.email_username.trim().to_lowercase();
                (!s.is_empty() && from.contains(&s)) || (!u.is_empty() && from.contains(&u)) || (!from.is_empty() && (u.contains(&from) || s.contains(&from)))
            })
            .collect())
    }

    /// FindDefaultEmailAutograph (EmailAutographs.GetForOutgoing).
    fn compose_default_autograph(&mut self, c: &Compose) -> Result<Option<EmailAutograph>> {
        let Some(out) = self.compose_from_accounts(c)?.into_iter().next() else { return Ok(None) };
        let user = address_simple(&out.email_username);
        let sender = address_simple(&out.sender_address);
        Ok(c.autographs
            .iter()
            .find(|a| {
                let e = address_simple(a.email_address.trim());
                (!user.trim().is_empty() && e.contains(&user)) || (!sender.trim().is_empty() && e.contains(&sender))
            })
            .cloned())
    }

    /// Insert template: subject and body replaced (the fields filled in for the patient), the template's
    /// attachments copied onto the message. HTML templates switch the view to HTML.
    pub fn compose_insert_template(&mut self, c: &mut Compose, idx: usize) -> Result<()> {
        let Some(t) = c.templates.get(idx).cloned() else { return fail("Please select an item first.") };
        c.is_html = false;
        let mut att = self.db.select::<EmailAttach>("WHERE EmailTemplateNum = ? AND EmailTemplateNum <> 0", (t.email_template_num,))?;
        for a in &mut att {
            a.email_template_num = 0;
            a.email_attach_num = 0;
        }
        let html = t.template_type != EmailType::Regular;
        if html && t.template_type != EmailType::RawHtml {
            self.inline_images_valid(&t.body_text)?;
        }
        c.msg.subject = self.template_fields(&t.subject, c)?;
        c.msg.body_text = self.template_fields(&t.body_text, c)?;
        c.attachments.extend(att);
        if html {
            // The body goes through the window's rich text box, which keeps "\n" line ends.
            c.msg.body_text = c.msg.body_text.replace("\r\n", "\n").replace('\r', "\n");
            c.is_raw_html = t.template_type == EmailType::RawHtml;
            c.is_html = true;
            // ChangeViewToHtml: the translation shown; when it fails 24.3 shows its error over the markup.
            match self.compose_html(c) {
                Ok(h) => c.html_text = h,
                Err(e) => {
                    c.html_text = c.msg.body_text.clone();
                    return fail(format!("Error loading HTML.\r\n{e}"));
                }
            }
        }
        Ok(())
    }

    /// Insert autograph: appended to a plain body; an HTML one (or an HTML body) needs the Edit HTML window. Returns
    /// 24.3's message in that case.
    pub fn compose_insert_autograph(c: &mut Compose, idx: usize) -> Result<Option<String>> {
        let Some(a) = c.autographs.get(idx).cloned() else { return fail("Please select an autograph before inserting.") };
        if c.is_html || autograph_is_html(&a.autograph_text) {
            return Ok(Some("Adding an autograph to an email with images or HTML tags must be done from the Edit HTML window.".into()));
        }
        c.is_html = false;
        c.msg.body_text = insert_autograph(&c.msg.body_text, &a);
        Ok(None)
    }

    /// EmailPreviewControl.ReplaceTemplateFields: patient, guarantor, family, next appointment, user, office,
    /// month and recall fields.
    pub fn template_fields(&mut self, text: &str, c: &Compose) -> Result<String> {
        let mut t = text.to_string();
        let pat = c.patient.clone();
        let clinic_num = pat.as_ref().map(|p| p.clinic_num).unwrap_or(0);
        if let Some(p) = &pat {
            let pref = if p.preferred.trim().is_empty() { p.f_name.clone() } else { p.preferred.clone() };
            let l1 = p.l_name.chars().next().map(|x| x.to_uppercase().to_string()).unwrap_or_default();
            let fl = crate::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
            let lf = crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
            let prov = self.formal_name(p.pri_prov)?;
            let gender = p.gender.name().to_string();
            let pairs: Vec<(&str, String)> = vec![
                ("[FName]", p.f_name.clone()),
                ("[LName]", p.l_name.clone()),
                ("[LNameLetter]", l1),
                ("[NameF]", p.f_name.clone()),
                ("[NameFL]", fl),
                ("[NameLF]", lf),
                ("[NamePreferredOrFirst]", pref),
                ("[PatNum]", p.pat_num.to_string()),
                ("[ChartNumber]", p.chart_number.clone()),
                ("[HmPhone]", p.hm_phone.clone()),
                ("[WkPhone]", p.wk_phone.clone()),
                ("[Gender]", gender),
                ("[Email]", p.email.clone()),
                ("[ProvNum]", p.pri_prov.to_string()),
                ("[ClinicNum]", p.clinic_num.to_string()),
                ("[WirelessPhone]", p.wireless_phone.clone()),
                ("[Birthdate]", crate::format::short_date_raw(p.birthdate)),
                ("[Birthdate_yyyyMMdd]", p.birthdate.format("%Y%m%d").to_string()),
                ("[SSN]", p.ssn.clone()),
                ("[Address]", p.address.clone()),
                ("[Address2]", p.address2.clone()),
                ("[City]", p.city.clone()),
                ("[State]", p.state.clone()),
                ("[Zip]", p.zip.clone()),
            ];
            for (tag, v) in pairs {
                replace_tag(&mut t, tag, &v);
            }
            replace_tag(&mut t, "[PatientTitle]", &p.title);
            replace_tag(&mut t, "[PatientMiddleInitial]", &p.middle_i);
            replace_tag(&mut t, "[PatientPreferredName]", &p.preferred);
            replace_tag(&mut t, "[PrimaryProviderNameFLSuffix]", &prov);
            if text.contains("[PatientGenderMF]") {
                let mf = match p.gender {
                    PatientGender::Male => "M",
                    PatientGender::Female => "F",
                    _ => "",
                };
                replace_tag(&mut t, "[PatientGenderMF]", mf);
            }
            // Guarantor.
            if let Some(g) = self.db.select_one::<Patient>(p.guarantor)? {
                for (tag, v) in [
                    ("[GuarantorPatNum]", g.pat_num.to_string()),
                    ("[GuarantorTitle]", g.title.clone()),
                    ("[GuarantorNameF]", g.f_name.clone()),
                    ("[GuarantorNameL]", g.l_name.clone()),
                    ("[GuarantorMiddleInitial]", g.middle_i.clone()),
                    ("[GuarantorHmPhone]", g.hm_phone.clone()),
                    ("[GuarantorWkPhone]", g.wk_phone.clone()),
                    ("[GuarantorAddress]", g.address.clone()),
                    ("[GuarantorAddress2]", g.address2.clone()),
                    ("[GuarantorCity]", g.city.clone()),
                    ("[GuarantorState]", g.state.clone()),
                    ("[GuarantorZip]", g.zip.clone()),
                ] {
                    t = t.replace(tag, &v);
                }
            }
            // Family.
            let fam = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY (PatNum <> Guarantor), Birthdate", (p.guarantor,))?;
            t = t.replace("[FamilyList]", &fam.iter().map(name_first_or_pref_ml).collect::<Vec<_>>().join(","));
        }
        // Next scheduled appointment.
        let now = chrono::Local::now().naive_local();
        let apt = match &pat {
            Some(p) => self.db.select::<Appointment>("WHERE PatNum = ? AND AptDateTime > NOW() AND AptStatus = ? ORDER BY AptDateTime", (p.pat_num, ApptStatus::Scheduled.0))?.into_iter().next(),
            None => None,
        };
        match &apt {
            None => {
                for tag in ["[ApptDate]", "[date]", "[ApptTime]", "[time]", "[ApptDayOfWeek]", "[ApptProcsList]", "[ProvName]", "[ProvAbbr]", "[ApptTimeAskedArrive]"] {
                    replace_tag(&mut t, tag, "");
                }
            }
            Some(a) => {
                let fmt = self.db.pref("PatientCommunicationDateFormat")?.unwrap_or_default();
                let fmt = if fmt.is_empty() { "d".to_string() } else { fmt };
                let date = crate::claim_print::netfmt::date(a.apt_date_time.date(), &fmt);
                let time = crate::format::short_time(a.apt_date_time);
                replace_tag(&mut t, "[ApptDate]", &date);
                replace_tag(&mut t, "[date]", &date);
                replace_tag(&mut t, "[ApptTime]", &time);
                replace_tag(&mut t, "[time]", &time);
                replace_tag(&mut t, "[ApptDayOfWeek]", &a.apt_date_time.format("%A").to_string());
                let prov = self.formal_name(a.prov_num)?;
                replace_tag(&mut t, "[ProvName]", &prov);
                let abbr = self.db.select_one::<Provider>(a.prov_num)?.map(|p| p.abbr).unwrap_or_default();
                replace_tag(&mut t, "[ProvAbbr]", &abbr);
                let asked = if a.date_time_asked_to_arrive.year() > 1880 { crate::format::short_time(a.date_time_asked_to_arrive) } else { time.clone() };
                replace_tag(&mut t, "[ApptTimeAskedArrive]", &asked);
                if text.contains("[ApptProcsList]") {
                    let procs = if a.apt_status == ApptStatus::Planned {
                        self.db.select::<Procedure>("WHERE PlannedAptNum = ?", (a.apt_num,))?
                    } else {
                        self.db.select::<Procedure>("WHERE AptNum = ?", (a.apt_num,))?
                    };
                    let mut lines = vec![];
                    for p in procs {
                        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                        let d = if code.layman_term.is_empty() { code.descript.clone() } else { code.layman_term.clone() };
                        lines.push(format!("{} {} {}", crate::format::short_date_raw(p.proc_date), code.proc_code, d));
                    }
                    replace_tag(&mut t, "[ApptProcsList]", &lines.join("\n"));
                }
            }
        }
        // The user.
        let (uf, ul) = if self.user.prov_num != 0 {
            self.db.select_one::<Provider>(self.user.prov_num)?.map(|p| (p.f_name, p.l_name)).unwrap_or_default()
        } else if self.user.employee_num != 0 {
            self.db.select_one::<Employee>(self.user.employee_num)?.map(|e| (e.f_name, e.l_name)).unwrap_or_default()
        } else {
            Default::default()
        };
        t = t.replace("[UserNameF]", &uf).replace("[UserNameL]", &ul).replace("[UserNameFL]", &crate::format::name_fl(&ul, &uf, "", ""));
        // The office.
        let clinic = if clinic_num == 0 { None } else { self.db.select_one::<Clinic>(clinic_num)? };
        let pref = |s: &mut Session, n: &str| -> Result<String> { Ok(s.db.pref(n)?.unwrap_or_default()) };
        let phone = match clinic.as_ref().map(|c| c.phone.clone()).filter(|x| !x.is_empty()) { Some(x) => x, None => pref(self, "PracticePhone")? };
        let fax = match clinic.as_ref().map(|c| c.fax.clone()).filter(|x| !x.is_empty()) { Some(x) => x, None => pref(self, "PracticeFax")? };
        let name = match clinic.as_ref().map(|c| c.description.clone()).filter(|x| !x.is_empty()) { Some(x) => x, None => pref(self, "PracticeTitle")? };
        let addr = match clinic.as_ref().filter(|c| c.clinic_num != 0 && !c.address.trim().is_empty()) {
            Some(c) => address_full(&c.address, &c.address2, &c.city, &c.state, &c.zip),
            None => address_full(&pref(self, "PracticeAddress")?, &pref(self, "PracticeAddress2")?, &pref(self, "PracticeCity")?, &pref(self, "PracticeST")?, &pref(self, "PracticeZip")?),
        };
        replace_tag(&mut t, "[OfficePhone]", &crate::setup_provs::phone_reformat(&phone));
        replace_tag(&mut t, "[OfficeFax]", &crate::setup_provs::phone_reformat(&fax));
        replace_tag(&mut t, "[OfficeName]", &name);
        replace_tag(&mut t, "[OfficeAddress]", &addr);
        t = t.replace("[CurrentMonth]", &now.format("%B").to_string());
        // Recall.
        if let Some(p) = &pat {
            let due = self.db.select::<Recall>("WHERE PatNum = ?", (p.pat_num,))?.into_iter().map(|r| r.date_due).max();
            if let Some(d) = due {
                t = t.replace("[DueDate]", &crate::format::short_date_raw(d));
            }
            t = t.replace("[URL]", &pref(self, "PatientPortalURL")?);
        }
        Ok(t)
    }

    /// EmailAttaches.GetAttachPath: the A to Z folder's EmailAttachments, or the temporary folder when images are
    /// kept in the database.
    pub fn email_attach_path(&mut self) -> Result<String> {
        match self.image_storage()? {
            crate::images::Storage::InDatabase => Ok(std::env::temp_dir().join("opendental").to_string_lossy().into_owned()),
            crate::images::Storage::LocalAtoZ(Some(p)) => {
                let dir = std::path::Path::new(&p).join("EmailAttachments");
                let _ = std::fs::create_dir_all(&dir);
                Ok(dir.to_string_lossy().into_owned())
            }
            crate::images::Storage::LocalAtoZ(None) => fail("Could not find the path for the AtoZ folder."),
        }
    }

    /// Add file (EmailAttaches.CreateAttach): the file copied into the attachments' "Out" folder under a unique name
    /// ending in its own name.
    pub fn compose_add_file(&mut self, c: &mut Compose, path: &str) -> Result<()> {
        if !c.is_composing() {
            return fail("Attachments cannot be modified on historical email.");
        }
        let bytes = std::fs::read(path).map_err(|e| crate::Error(e.to_string()))?;
        let display = std::path::Path::new(path).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let a = self.create_attach(&display, &bytes)?;
        c.attachments.push(a);
        Ok(())
    }

    /// EmailAttaches.CreateAttach(displayedFileName, bytes): outbound.
    pub fn create_attach(&mut self, display: &str, bytes: &[u8]) -> Result<EmailAttach> {
        let display = if display.is_empty() { "attach".to_string() } else { display.to_string() };
        let dir = self.email_attach_path()?;
        let out = std::path::Path::new(&dir).join("Out");
        let _ = std::fs::create_dir_all(&out);
        let actual = loop {
            let now = chrono::Local::now().naive_local();
            let ticks = (now.time().num_seconds_from_midnight() as i64) * 10_000_000 + (now.time().nanosecond() as i64 / 100);
            let name = format!("Out\\{}_{}_{}_{}", now.format("%Y%m%d"), ticks, random_alnum(4), clean_file_name(&display));
            if !std::path::Path::new(&dir).join(&name).exists() {
                break name;
            }
        };
        let full = std::path::Path::new(&dir).join(&actual);
        std::fs::write(&full, bytes).map_err(|e| crate::Error(e.to_string()))?;
        Ok(EmailAttach { displayed_file_name: display, actual_file_name: actual, ..Default::default() })
    }

    /// The full path of an attachment's file (to open it).
    pub fn attach_file_path(&mut self, a: &EmailAttach) -> Result<String> {
        Ok(std::path::Path::new(&self.email_attach_path()?).join(&a.actual_file_name).to_string_lossy().into_owned())
    }

    /// SaveMsg: the date set, inserted the first time (with its attachments) and updated after, the attachments
    /// synced with the rows already saved.
    pub fn compose_save(&mut self, c: &mut Compose) -> Result<()> {
        c.msg.msg_date_time = chrono::Local::now().naive_local().with_nanosecond(0).unwrap_or_default();
        if c.is_composing() {
            if c.is_html {
                c.msg.html_type = EmailType::Html;
            }
            if c.is_raw_html {
                c.msg.html_type = EmailType::RawHtml;
            }
        }
        if c.is_new {
            self.db.insert(&mut c.msg)?;
            for a in &mut c.attachments {
                a.email_message_num = c.msg.email_message_num;
                a.email_attach_num = 0;
                self.db.insert(a)?;
            }
            c.is_new = false;
        } else {
            let old = self.db.select_one::<EmailMessage>(c.msg.email_message_num)?.unwrap_or_default();
            self.db.update(&c.msg, &old)?;
            let old_att = self.db.select::<EmailAttach>("WHERE EmailMessageNum = ?", (c.msg.email_message_num,))?;
            for a in &mut c.attachments {
                a.email_message_num = c.msg.email_message_num;
                match old_att.iter().find(|o| o.email_attach_num == a.email_attach_num && a.email_attach_num != 0) {
                    Some(o) => {
                        self.db.update(a, o)?;
                    }
                    None => {
                        a.email_attach_num = 0;
                        self.db.insert(a)?;
                    }
                }
            }
            for o in old_att.iter().filter(|o| !c.attachments.iter().any(|a| a.email_attach_num == o.email_attach_num)) {
                self.db.execute("DELETE FROM emailattach WHERE EmailAttachNum=?", (o.email_attach_num,))?;
            }
        }
        c.changed = true;
        Ok(())
    }

    /// The window closed: a signal for the other workstations when the message was saved.
    pub fn compose_close(&mut self, c: &Compose) -> Result<()> {
        if c.changed {
            let mut sig = Signalod { i_type: InvalidType::EmailMessages, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// Send: 24.3's checks (a sender, a recipient, the account in Email Setup, its SMTP server). Sending itself is not
    /// built, so every path ends in a message.
    pub fn compose_send(&mut self, c: &Compose) -> Result<()> {
        let mut err = String::new();
        if c.msg.from_address.is_empty() {
            err += "Sender address is required.\r\n";
        }
        if c.msg.to_address.is_empty() && c.msg.cc_address.is_empty() && c.msg.bcc_address.is_empty() {
            err += "At least one recipient is required.\r\n";
        }
        if !err.is_empty() {
            return fail(format!("The following error(s) need to be addressed before you can send your email:\n{err}"));
        }
        let accounts = self.compose_from_accounts(c)?;
        let Some(a) = accounts.first() else { return fail(format!("No email account found in Email Setup for: {}", c.msg.from_address)) };
        if a.smt_pserver.is_empty() {
            return fail("The email address in email setup must have an SMTP server.");
        }
        fail("Sending email is not built yet in this program. Save the message, or send it from the other program.")
    }

    /// Template list: add or edit (FormEmailTemplateEdit's Save).
    pub fn email_template_save(&mut self, t: &mut EmailTemplate) -> Result<()> {
        if t.subject.is_empty() && t.body_text.is_empty() {
            return fail("Both the subject and body of the template cannot be left blank.");
        }
        if t.description.is_empty() {
            return fail("Please enter a description.");
        }
        if t.email_template_num == 0 {
            self.db.insert(t)?;
        } else {
            let old = self.db.select_one::<EmailTemplate>(t.email_template_num)?.unwrap_or_default();
            self.db.update(t, &old)?;
        }
        let mut sig = Signalod { i_type: InvalidType::Email, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Template list: Delete (after "Delete e-mail template?").
    pub fn email_template_delete(&mut self, num: i64) -> Result<()> {
        self.require(EnumPermType::Setup)?;
        self.db.execute("DELETE from emailtemplate WHERE EmailTemplateNum = ?", (num,))?;
        let mut sig = Signalod { i_type: InvalidType::Email, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Autograph list: add or edit (FormEmailAutographEdit's Save).
    pub fn email_autograph_save(&mut self, a: &mut EmailAutograph) -> Result<()> {
        if a.autograph_text.is_empty() {
            return fail("Autograph Text cannot be blank.");
        }
        if a.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        if a.email_autograph_num == 0 {
            self.db.insert(a)?;
        } else {
            let old = self.db.select_one::<EmailAutograph>(a.email_autograph_num)?.unwrap_or_default();
            self.db.update(a, &old)?;
        }
        let mut sig = Signalod { i_type: InvalidType::Email, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Autograph list: Delete (after "Delete autograph?").
    pub fn email_autograph_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM emailautograph WHERE EmailAutographNum = ?", (num,))?;
        let mut sig = Signalod { i_type: InvalidType::Email, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// The lists refreshed after an edit.
    pub fn compose_refresh_lists(&mut self, c: &mut Compose) -> Result<()> {
        c.templates = self.db.select::<EmailTemplate>("ORDER BY Description", ())?;
        c.autographs = self.db.select::<EmailAutograph>("ORDER BY Description", ())?;
        Ok(())
    }
}

/// EmailMessages.InsertAutograph.
pub fn insert_autograph(body: &str, a: &EmailAutograph) -> String {
    if a.autograph_text.is_empty() {
        return body.to_string();
    }
    if body.trim_end().to_lowercase().ends_with(&a.autograph_text.to_lowercase().trim().to_string()) {
        return body.to_string();
    }
    format!("{body}\r\n\r\n{}", a.autograph_text)
}

/// EmailAutographs.IsAutographHTML: a paired HTML tag or an image link.
pub fn autograph_is_html(text: &str) -> bool {
    // MarkupEdit.GetHtmlTagRegex: <tag ...>...</tag> (the regex crate has no back-references, so the names are compared).
    let open = regex::Regex::new(r"<\s*([^ >/]+)[^>]*>").unwrap();
    for c in open.captures_iter(text) {
        let name = regex::escape(&c[1]);
        let close = regex::Regex::new(&format!(r"<\s*/\s*{name}\s*>")).unwrap();
        let rest = &text[c.get(0).unwrap().end()..];
        let line_end = rest.find('\n').unwrap_or(rest.len());
        if close.is_match(&rest[..line_end]) {
            return true;
        }
    }
    regex::RegexBuilder::new(r"\[\[img:.*(bmp|gif|jpeg|jpg|png|svg)\]\]").case_insensitive(true).build().unwrap().is_match(text)
}

/// Patients.GetAddressFull: address 2 after a space when it starts with "#", otherwise on its own line.
fn address_full(a: &str, a2: &str, city: &str, st: &str, zip: &str) -> String {
    let mut s = a.to_string();
    if !a2.is_empty() {
        s += if a2.starts_with('#') { " " } else { "\r\n" };
        s += a2;
    }
    format!("{s}\r\n{city}, {st} {zip}")
}

/// ODFileUtils.CleanFileName.
fn clean_file_name(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '"' | '<' | '>' | '|' | ':' | '*' | '?' | '\\' | '/') || (c as u32) < 32 { '_' } else { c }).collect()
}

fn random_alnum(n: usize) -> String {
    use std::hash::{BuildHasher, Hasher};
    const C: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    (0..n)
        .map(|_| {
            let r = std::collections::hash_map::RandomState::new().build_hasher().finish();
            C[(r % (C.len() as u64 - 1)) as usize] as char
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// HTML email: the view (EmailPreviewControl.DisplayEmail/RefreshView), the Edit HTML window (FormEmailEdit) and the
// reply to a message with images (SetForwardOrReplyBody's image branch).

/// The Edit HTML window (FormEmailEdit): the markup, Raw HTML, and the preview of the moment.
#[derive(Clone, Debug, Default)]
pub struct EditHtml {
    pub markup: String,
    pub is_raw: bool,
    /// The preview's HTML, or None while the markup cannot be translated (_isInvalidPreview).
    pub preview: Option<String>,
}

/// What the message windows show for a message (DisplayEmail).
#[derive(Clone, Debug, Default)]
pub struct EmailDisplay {
    /// The text (the HTML part's source for a received HTML message).
    pub body: String,
    /// The HTML shown, when the message is shown as HTML.
    pub html: Option<String>,
    /// Images or other parts came with it (the Show Images button).
    pub has_images: bool,
    /// 24.3's "Error loading HTML." with the reason, when the HTML could not be made.
    pub error: Option<String>,
}

impl Session {
    /// ImageStore.GetEmailImagePath: "EmailImages" in the A to Z folder (made when missing); an error for images in
    /// the database.
    pub fn email_image_path(&mut self) -> std::result::Result<String, String> {
        match self.image_storage().map_err(|e| e.0)? {
            crate::images::Storage::InDatabase => Err("Must be using AtoZ folders.".into()),
            crate::images::Storage::LocalAtoZ(p) => {
                let dir = crate::images::combine(&[p.as_deref().unwrap_or(""), "EmailImages"]);
                if p.is_some() && !std::path::Path::new(&dir).is_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                }
                Ok(dir)
            }
        }
    }

    /// MarkupEdit.TranslateToXhtml(markup, isEmail: true): inside the email master template unless `aggregate` is false.
    pub fn markup_to_html(&mut self, markup: &str, aggregate: bool) -> std::result::Result<String, String> {
        let master = if aggregate { Some(self.db.pref("EmailMasterTemplate").map_err(|e| e.to_string())?.unwrap_or_default()) } else { None };
        let mut path: Option<std::result::Result<String, String>> = None;
        let mut get = || -> std::result::Result<String, String> {
            if path.is_none() {
                path = Some(self.email_image_path());
            }
            path.clone().unwrap()
        };
        crate::markup::translate_to_xhtml_email(markup, master.as_deref(), &mut get)
    }

    /// The HTML view of the message being written: raw HTML as it is, markup translated into the master template.
    pub fn compose_html(&mut self, c: &Compose) -> std::result::Result<String, String> {
        if c.is_raw_html {
            return Ok(c.msg.body_text.clone());
        }
        self.markup_to_html(&c.msg.body_text, true)
    }

    /// Edit HTML (OpenEditHtmlWindow): the body as markup, Raw HTML as the message has it.
    pub fn edit_html_open(&mut self, c: &Compose) -> EditHtml {
        let mut e = EditHtml { markup: c.msg.body_text.replace("\r\n", "\n").replace('\r', "\n"), is_raw: c.is_raw_html, preview: None };
        self.edit_html_refresh(&mut e);
        e
    }

    /// RefreshHTML: the preview as it stands.
    pub fn edit_html_refresh(&mut self, e: &mut EditHtml) {
        e.preview = if e.is_raw { Some(e.markup.clone()) } else { self.markup_to_html(&e.markup, true).ok() };
    }

    /// Save in the Edit HTML window: the markup checked unless raw, then the message's body, HTML and view set.
    pub fn edit_html_save(&mut self, e: &mut EditHtml, c: &mut Compose) -> Result<()> {
        self.edit_html_refresh(e);
        if !e.is_raw {
            let folder = self.email_image_path();
            let mut path = || folder.clone();
            let mut exists = |p: &str| std::path::Path::new(p).is_file();
            let rows = self.db.rows_text("SHOW TABLES LIKE 'wikilist\\_%'")?;
            let lists: Vec<String> = rows.iter().map(|r| r[0].as_str().to_lowercase()).collect();
            let mut list_exists = |n: &str| lists.iter().any(|t| *t == format!("wikilist_{}", n.to_lowercase()));
            crate::markup::validate_markup_email(&e.markup, true, &mut path, &mut exists, &mut list_exists).map_err(crate::Error)?;
            if e.preview.is_none() {
                return fail("This page is in an invalid state and cannot be saved.");
            }
        }
        let short = self.db.pref("RedirectShortURLsFromHQ")?.unwrap_or_default();
        if let Some(u) = short.split(',').find(|u| e.markup.contains(u)) {
            if !u.is_empty() {
                return fail(format!("Message cannot contain the URL {u} as this is only allowed for eServices."));
            }
        }
        c.msg.body_text = e.markup.clone();
        c.html_text = e.preview.clone().unwrap_or_default();
        c.is_raw_html = e.is_raw;
        c.is_html = true;
        Ok(())
    }

    /// FormEmailMessageEdit.HasValidInlineAttachments: each [[img:...]] must be a file in the email images folder.
    fn inline_images_valid(&mut self, body: &str) -> Result<()> {
        let mut rest = body;
        while let Some(i) = rest.find("[[img:") {
            if !rest.contains("]]") {
                return fail("One or more image tags do not close within this template.");
            }
            rest = &rest[i + 6..];
            let Some(end) = rest.find("]]") else { return fail("Length cannot be less than zero.") };
            let name = &rest[..end];
            let folder = self.email_image_path().map_err(crate::Error)?;
            let full = crate::images::combine(&[&folder, &pout(name)]);
            if !std::path::Path::new(&full).exists() {
                return fail(format!("{name} could not be found."));
            }
        }
        Ok(())
    }

    /// SetForwardOrReplyBody for a received message with images: the header and text with [cid:name] made image
    /// tags, translated into raw HTML (blank when it cannot be), the received attachments kept. Returns the
    /// attachments; a message without images is left as it is.
    pub fn reply_images(&mut self, msg: &mut EmailMessage, received: &EmailMessage) -> Result<Vec<EmailAttach>> {
        let leaves = readable_leaves(&received.raw_email_in);
        let images = image_leaves(&leaves);
        if images.is_empty() {
            return Ok(vec![]);
        }
        let header = format!("\r\n\r\n\r\nOn {} {} sent:\r\n", crate::format::date_time(received.msg_date_time), inline_decoded(&received.from_address)).replace('<', "&<").replace('>', "&>");
        let text = match leaves.iter().find(|p| p.content_type.contains("text/plain")) {
            Some(t) => mime_text(t),
            None => received.body_text.clone(),
        };
        let mut body = header + &text;
        for p in images {
            let Some(name) = mime_image_file_name(p) else { return fail("Object reference not set to an instance of an object.") };
            if !has_image_extension(&name) {
                continue;
            }
            body = body.replace(&format!("[cid:{name}]"), &format!("[[img:{name}]]"));
        }
        let html = self.markup_to_html(&body, true).unwrap_or_default();
        msg.body_text = html.clone();
        msg.raw_email_in = html;
        msg.html_type = EmailType::RawHtml;
        let mut att = self.db.select::<EmailAttach>("WHERE EmailMessageNum = ?", (received.email_message_num,))?;
        for a in &mut att {
            a.email_attach_num = 0;
        }
        Ok(att)
    }

    /// DisplayEmailUnsafe: a received message's MIME read (its HTML part shown as raw HTML, else its text part),
    /// Html markup translated, raw HTML as it is.
    pub fn email_display(&mut self, m: &EmailMessage) -> EmailDisplay {
        let mut html_type = m.html_type;
        let received = is_received(m.sent_or_received.0);
        // FixReceivedEmailWithInvalidHtmlType.
        if html_type == EmailType::Html && received {
            html_type = if matches!(m.sent_or_received.0, SECURE_UNREAD | SECURE_READ) { EmailType::RawHtml } else { EmailType::Regular };
        }
        let mut d = EmailDisplay { body: m.body_text.clone(), ..Default::default() };
        let leaves = readable_leaves(&m.raw_email_in);
        if received && html_type == EmailType::Regular {
            if let Some(h) = leaves.iter().find(|p| p.content_type.contains("text/html")) {
                html_type = EmailType::RawHtml;
                d.body = mime_text(h);
            } else if let Some(t) = leaves.iter().find(|p| p.content_type.contains("text/plain")) {
                d.body = mime_text(t);
            }
        }
        d.has_images = !image_leaves(&leaves).is_empty();
        match html_type {
            EmailType::Regular => {}
            EmailType::Html => match self.markup_to_html(&d.body, true) {
                Ok(h) => d.html = Some(h),
                Err(e) => d.error = Some(format!("Error loading HTML.\r\n{e}")),
            },
            _ => d.html = Some(d.body.clone()),
        }
        d
    }
}

/// Show Images (butShowImages_Click / ParseAndSaveAttachement): the shown HTML with inline images' "cid:" links
/// pointing at their file names, and the images to show beside it.
#[derive(Clone, Debug, Default)]
pub struct ShownImages {
    pub html: String,
    /// (file name, bytes) of each image 24.3 saves beside the page.
    pub images: Vec<(String, Vec<u8>)>,
    /// A part was not an image: 24.3 says "This message contains some elements that may not be safe and will not be
    /// loaded."
    pub unsafe_parts: bool,
}

/// The message for parts that are not images.
pub const UNSAFE_PARTS: &str = "This message contains some elements that may not be safe and will not be loaded.";

impl Session {
    /// Show Images for a received message: its application/octet-stream parts then its image parts; a part whose
    /// name is not an image's is skipped (and flagged), an inline part's "cid:{Content-ID}" becomes its file name,
    /// and a base64 part's image is taken from its saved attachment when that reads, else from the part itself.
    pub fn email_show_images(&mut self, m: &EmailMessage, html: &str) -> Result<ShownImages> {
        let leaves = readable_leaves(&m.raw_email_in);
        let mut parts: Vec<&MimePart> = leaves.iter().filter(|p| p.content_type.contains("application/octet-stream")).collect();
        parts.extend(leaves.iter().filter(|p| p.content_type.contains("image/")));
        let attaches = self.db.select::<EmailAttach>("WHERE EmailMessageNum = ?", (m.email_message_num,))?;
        let mut out = ShownImages { html: html.to_string(), ..Default::default() };
        for p in parts {
            let cid = p.content_id.replace(['<', '>'], "");
            let Some(name) = mime_image_file_name(p) else { return fail("Object reference not set to an instance of an object.") };
            if !has_image_extension(&name) {
                out.unsafe_parts = true;
                continue;
            }
            if p.disposition.to_lowercase().contains("inline") {
                out.html = out.html.replace(&format!("cid:{cid}"), &name);
            }
            // SaveMimeImageToFile: nothing for a part that isn't base64.
            if !p.encoding.to_lowercase().contains("base64") {
                continue;
            }
            let saved = attaches.iter().find(|a| a.displayed_file_name.trim().eq_ignore_ascii_case(name.trim())).cloned();
            let mut bytes = None;
            if let Some(a) = saved.filter(|a| !a.actual_file_name.is_empty()) {
                if let Ok(path) = self.attach_file_path(&a) {
                    bytes = std::fs::read(path).ok().filter(|b| is_image_bytes(b));
                }
            }
            if bytes.is_none() {
                use base64::Engine;
                let clean: String = p.body.chars().filter(|c| !c.is_whitespace()).collect();
                bytes = base64::engine::general_purpose::STANDARD.decode(clean).ok().filter(|b| is_image_bytes(b));
            }
            if let Some(b) = bytes {
                out.images.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
                out.images.push((name, b));
            }
        }
        Ok(out)
    }

    /// The email master template (FrmEmailMasterTemplate's text).
    pub fn email_master_template(&mut self) -> Result<String> {
        Ok(self.db.pref("EmailMasterTemplate")?.unwrap_or_default())
    }

    /// FrmEmailMasterTemplate's Save: the preference written when it changed, with a Prefs signal.
    pub fn email_master_template_save(&mut self, text: &str) -> Result<()> {
        let cur = self.db.pref("EmailMasterTemplate")?.unwrap_or_default();
        if cur != text {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'EmailMasterTemplate'", (text,))?;
            let mut sig = Signalod { i_type: InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }
}

/// Whether bytes start as a picture 24.3's Bitmap would read (PNG, JPEG, GIF, BMP, TIFF, ICO).
fn is_image_bytes(b: &[u8]) -> bool {
    b.starts_with(&[0x89, b'P', b'N', b'G'])
        || b.starts_with(&[0xFF, 0xD8])
        || b.starts_with(b"GIF8")
        || b.starts_with(b"BM")
        || b.starts_with(b"II*\0")
        || b.starts_with(b"MM\0*")
        || b.starts_with(&[0, 0, 1, 0])
}

/// The remote (http or https) image addresses of shown HTML: fetched only when the user presses Show Images.
pub fn remote_image_srcs(html: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for r in crate::html_text::render(html) {
        if let crate::html_text::Run::Image { src, .. } = r {
            let low = src.to_lowercase();
            if (low.starts_with("http://") || low.starts_with("https://")) && !v.contains(&src) {
                v.push(src);
            }
        }
    }
    v
}

/// One remote image, fetched for Show Images (at most 10 MB, 15 seconds).
pub fn fetch_remote_image(url: &str) -> std::result::Result<Vec<u8>, String> {
    use std::io::Read;
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(15))).build().into();
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut buf = vec![];
    resp.into_body().into_reader().take(10 * 1024 * 1024).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if !is_image_bytes(&buf) {
        return Err("not an image".into());
    }
    Ok(buf)
}

// ---------------------------------------------------------------------------------------------------------------
// The image picker of the Edit HTML window (FormImagePicker over the email images folder).

/// ImageHelper.HasImageExtension.
pub fn is_image_file_name(name: &str) -> bool {
    has_image_extension(name)
}

/// FillGrid: the image files of the folder whose names hold the search text (case ignored), as full paths in the
/// folder's order (by name).
pub fn image_picker_list(folder: &str, search: &str) -> std::result::Result<Vec<String>, String> {
    let rd = std::fs::read_dir(folder).map_err(|e| e.to_string())?;
    let mut v: Vec<String> = rd.filter_map(|e| e.ok()).filter(|e| e.path().is_file()).map(|e| e.path().to_string_lossy().into_owned()).collect();
    v.sort();
    let s = search.to_lowercase();
    Ok(v.into_iter()
        .filter(|p| {
            let name = std::path::Path::new(p).file_name().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            (s.is_empty() || name.contains(&s)) && has_image_extension(p)
        })
        .collect())
}

/// Import, one file: `Ok(Ok(name))` copied in under its own name, `Ok(Err(name))` when that name is taken (24.3 then
/// asks for a new file name), `Err` when the copy failed.
pub fn image_picker_import(folder: &str, source: &str) -> std::result::Result<std::result::Result<String, String>, String> {
    let name = std::path::Path::new(source).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let dest = crate::images::combine(&[folder, &name]);
    if std::path::Path::new(&dest).exists() {
        return Ok(Err(name));
    }
    std::fs::copy(source, &dest).map_err(|e| e.to_string())?;
    Ok(Ok(name))
}

/// Import under the new name typed: "File name cannot be blank or in use." when it is.
pub fn image_picker_import_as(folder: &str, source: &str, new_name: &str) -> std::result::Result<String, String> {
    if new_name.trim().is_empty() || std::path::Path::new(&crate::images::combine(&[folder, new_name])).exists() {
        return Err("File name cannot be blank or in use.".into());
    }
    std::fs::copy(source, crate::images::combine(&[folder, new_name])).map_err(|e| e.to_string())?;
    Ok(new_name.to_string())
}

/// Image_Click's insertion: `<img src="name" />` in raw HTML, else `[[img:name]]`.
pub fn image_insert_text(name: &str, raw: bool) -> String {
    if raw {
        format!("<img src=\"{name}\" />")
    } else {
        format!("[[img:{name}]]")
    }
}

/// POut.String.
fn pout(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\'' => o += "\\'",
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\r' => o += "\\r",
            '\n' => o += "\\n",
            '\t' => o += "\\t",
            _ => o.push(c),
        }
    }
    o
}
