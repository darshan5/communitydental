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
