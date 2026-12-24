//! The Manage module's messaging (the office's quick messages between rooms): the message list with its filters,
//! Send Message, a canned message clicked, and Ack.
use crate::{Result, Session};
use cd_model::*;
use chrono::{Duration, NaiveDateTime};

/// The lists the messaging panel offers (SigElementDefs.GetSubList for users, extras and messages).
#[derive(Clone, Debug, Default)]
pub struct MessageDefs {
    pub users: Vec<SigElementDef>,
    pub extras: Vec<SigElementDef>,
    pub messages: Vec<SigElementDef>,
}

/// What Send uses: the text typed and the users, extra and message picked (indexes into the defs).
#[derive(Clone, Debug, Default)]
pub struct MessageCompose {
    pub text: String,
    pub to: Option<usize>,
    pub from: Option<usize>,
    pub extra: Option<usize>,
}

/// The message grid's filters.
#[derive(Clone, Debug, Default)]
pub struct MessageFilter {
    pub include_acked: bool,
    /// Days of acknowledged messages to show (the box under Include Acknowledged); text as typed.
    pub days: String,
    /// The View User box: None for "all".
    pub view_user: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct MessageRow {
    pub message: SigMessage,
    pub cells: [String; 5],
}

fn when(m: &SigMessage) -> NaiveDateTime {
    if chrono::Datelike::year(&m.ack_date_time) < 1880 {
        m.message_date_time
    } else {
        m.ack_date_time
    }
}

impl Session {
    pub fn message_defs(&mut self) -> Result<MessageDefs> {
        let all = self.db.select::<SigElementDef>("ORDER BY ItemOrder", ())?;
        let of = |t: SignalElementType| all.iter().filter(|d| d.sig_element_type == t).cloned().collect::<Vec<_>>();
        Ok(MessageDefs { users: of(SignalElementType::User), extras: of(SignalElementType::Extra), messages: of(SignalElementType::Message) })
    }

    /// SigMessages.GetSigMessagesSinceDateTime and FillMessages: unacknowledged messages always, acknowledged ones
    /// only when asked for (from the days given), the View User filter, sorted as SigMessage.CompareTo sorts.
    /// Err with "Invalid number.  Usually 1 or 2." when the days can't be read.
    pub fn message_rows(&mut self, f: &MessageFilter, defs: &MessageDefs) -> Result<Vec<MessageRow>> {
        let today = self.today();
        let days: i64 = if f.include_acked { f.days.trim().parse().map_err(|_| crate::Error("Invalid number.  Usually 1 or 2.".into()))? } else { 0 };
        let since = (today - Duration::days(days)).and_hms_opt(0, 0, 0).unwrap();
        let s = since.format("%Y-%m-%d %H:%M:%S").to_string();
        let mut list = self.db.select::<SigMessage>("WHERE (MessageDateTime > ? OR AckDateTime > ? OR AckDateTime < '1880-01-01') ORDER BY MessageDateTime", (s.clone(), s))?;
        crate::dotnet_sort::sort_by(&mut list, |a, b| when(a).cmp(&when(b)));
        let all_defs: Vec<&SigElementDef> = defs.users.iter().chain(defs.extras.iter()).chain(defs.messages.iter()).collect();
        let def_text = |n: i64| all_defs.iter().find(|d| d.sig_element_def_num == n).map(|d| d.sig_text.clone()).unwrap_or_default();
        let cutoff = (today + Duration::days(1 - days)).and_hms_opt(0, 0, 0).unwrap();
        let time_cell = |t: NaiveDateTime| if t.date() == today { crate::format::short_time(t) } else { format!("{}\r\n{}", crate::format::short_date_raw(t.date()), crate::format::short_time(t)) };
        let mut out = vec![];
        for m in list {
            let acked = chrono::Datelike::year(&m.ack_date_time) > 1880;
            if f.include_acked {
                if acked && m.ack_date_time < cutoff {
                    continue;
                }
            } else if acked {
                continue;
            }
            if let Some(u) = f.view_user {
                if !m.to_user.is_empty() && defs.users.get(u).is_some_and(|d| d.sig_text != m.to_user) {
                    continue;
                }
            }
            let mut text = m.sig_text.clone();
            for extra in [def_text(m.sig_element_def_num_extra), def_text(m.sig_element_def_num_msg)] {
                if !extra.is_empty() {
                    if !text.is_empty() {
                        text += ".  ";
                    }
                    text += &extra;
                }
            }
            let cells = [m.to_user.clone(), m.from_user.clone(), time_cell(m.message_date_time), if acked { time_cell(m.ack_date_time) } else { String::new() }, text];
            out.push(MessageRow { message: m, cells });
        }
        Ok(out)
    }

    /// Send Message (or a canned message clicked, `canned`): the message saved and the other computers told.
    pub fn message_send(&mut self, c: &MessageCompose, defs: &MessageDefs, canned: Option<usize>) -> Result<()> {
        if canned.is_none() && c.text.is_empty() {
            return crate::fail("Please type in a message first.");
        }
        let mut m = SigMessage { sig_text: c.text.clone(), ..Default::default() };
        if let Some(d) = c.to.and_then(|i| defs.users.get(i)) {
            m.to_user = d.sig_text.clone();
            m.sig_element_def_num_user = d.sig_element_def_num;
        }
        if let Some(d) = c.from.and_then(|i| defs.users.get(i)) {
            m.from_user = d.sig_text.clone();
        }
        if let Some(d) = c.extra.and_then(|i| defs.extras.get(i)) {
            m.sig_element_def_num_extra = d.sig_element_def_num;
        }
        if let Some(d) = canned.and_then(|i| defs.messages.get(i)) {
            m.sig_element_def_num_msg = d.sig_element_def_num;
        }
        self.db.insert(&mut m)?;
        self.signal_message(m.sig_message_num)
    }

    /// Ack: the selected messages not acknowledged yet are, with the server's time.
    pub fn message_ack(&mut self, messages: &[SigMessage]) -> Result<()> {
        if messages.is_empty() {
            return crate::fail("Please select at least one item first.");
        }
        for m in messages.iter().rev() {
            if chrono::Datelike::year(&m.ack_date_time) > 1880 {
                continue;
            }
            let mut n = m.clone();
            n.ack_date_time = self.db.now()?;
            self.db.update(&n, m)?;
            self.signal_message(m.sig_message_num)?;
        }
        Ok(())
    }

    /// Signalods.SetInvalid(SigMessages, SigMessage, num): tells the other computers to show the change.
    fn signal_message(&mut self, num: i64) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::SigMessages, f_key: num, f_key_type: "SigMessage".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }
}
