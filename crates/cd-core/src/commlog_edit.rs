//! The Communication Item window (FrmCommItem), new or existing: the type list, mode, sent or received, the date and
//! time as typed (minutes only, as 24.3's box shows them), the note, the signature (24.3's open signature format keyed
//! on the user, date, mode, direction and note), Save with its checks and log entries, and Delete. The persistent mode,
//! the auto-save timer (CommLogAutoSave) and the HQ-only end time and history are not built.
use crate::format::{date_time, parse_date_time};
use crate::signatures::{fill_default, sign_default, SigShown};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDateTime, Timelike};

/// CommItemMode's names (Enum.ToString(), used in the signature key).
pub const MODE_NAMES: [&str; 9] = ["None", "Email", "Mail", "Phone", "InPerson", "Text", "EmailAndText", "PhoneAndText", "Fax"];
/// CommSentOrReceived's names.
pub const SENT_NAMES: [&str; 3] = ["Neither", "Sent", "Received"];

#[derive(Clone, Debug, Default)]
pub struct CommEdit {
    pub commlog: Commlog,
    pub is_new: bool,
    /// Defs.GetDefsForCategory(CommLogTypes, isShort), without ODHQ outside the headquarters.
    pub types: Vec<Def>,
    /// listType's selection (None: no type, saved as 0).
    pub type_idx: Option<usize>,
    pub mode: usize,
    pub sent: usize,
    /// textDateTime: ToShortDateString + two spaces + ToShortTimeString.
    pub date_text: String,
    pub note: String,
    pub patient_name: String,
    pub user_name: String,
    /// textDateTimeCreated (blank before it is saved).
    pub created: String,
    /// The signature as stored, shown on load.
    pub sig: SigShown,
    /// Save, Delete and Edit Auto Note are off: no CommlogEdit permission for the commlog's date.
    pub read_only: bool,
}

/// ToShortDateString + "  " + ToShortTimeString.
pub fn box_text(t: NaiveDateTime) -> String {
    let (pm, h) = t.hour12();
    format!("{}  {}:{:02} {}", t.format("%-m/%-d/%Y"), h, t.minute(), if pm { "PM" } else { "AM" })
}

/// GetSignatureKey: UserNum, CommDateTime.ToString(), Mode_, SentOrReceived and the note.
pub fn sig_key(c: &Commlog) -> String {
    format!(
        "{}{}{}{}{}",
        c.user_num,
        date_time(c.comm_date_time),
        MODE_NAMES.get(c.mode.0 as usize).copied().unwrap_or(""),
        SENT_NAMES.get(c.sent_or_received.0 as usize).copied().unwrap_or(""),
        c.note
    )
}

impl Session {
    /// FrmCommItem_Load. A new commlog needs CommlogCreate (the window closes without it); an existing one without
    /// CommlogEdit for its date opens with Save and Delete off.
    pub fn comm_edit_open(&mut self, commlog: Commlog, is_new: bool) -> Result<CommEdit> {
        if is_new {
            self.require(EnumPermType::CommlogCreate)?;
        }
        let hq = self.db.pref("DockPhonePanelShow")?.as_deref() == Some("1");
        let mut types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::CommLogTypes.0,))?;
        if !hq {
            types.retain(|d| d.item_value != "ODHQ");
        }
        let read_only = !is_new && self.require_dated(EnumPermType::CommlogEdit, commlog.comm_date_time.date(), 0, -1.0).is_err();
        let pat = self.db.select_one::<Patient>(commlog.pat_num)?.unwrap_or_default();
        let user_name = self.db.select_one::<Userod>(commlog.user_num)?.map(|u| u.user_name).unwrap_or_default();
        Ok(CommEdit {
            type_idx: types.iter().position(|d| d.def_num == commlog.comm_type),
            types,
            mode: commlog.mode.0 as usize,
            sent: commlog.sent_or_received.0 as usize,
            date_text: box_text(commlog.comm_date_time),
            note: commlog.note.clone(),
            patient_name: crate::format::name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
            user_name,
            created: if commlog.date_t_entry.year() > 1880 { box_text(commlog.date_t_entry) } else { String::new() },
            sig: fill_default(&sig_key(&commlog), &commlog.signature),
            read_only,
            is_new,
            commlog,
        })
    }

    /// The signature changed (SignatureChanged): the commlog takes the current user.
    pub fn comm_edit_signed(&mut self, e: &mut CommEdit) {
        e.commlog.user_num = self.user.user_num;
        e.user_name = self.user.user_name.clone();
    }

    /// Save (SaveCommItem): IsValid's messages, the commlog from the boxes, the new signature when it changed (`points`:
    /// Some with the drawn points), then the insert or update with its log entry. Returns the commlog saved.
    pub fn comm_edit_save(&mut self, e: &mut CommEdit, points: Option<&str>) -> Result<Commlog> {
        let mut err = String::new();
        let date = if e.date_text.trim().is_empty() {
            err += "Date / Time is required\r\n";
            None
        } else {
            let d = parse_date_time(&e.date_text.split_whitespace().collect::<Vec<_>>().join(" "));
            if d.is_none() {
                err += "Date / Time is invalid\r\n";
            }
            d
        };
        if !err.is_empty() {
            return fail(format!("Please fix the following error(s):\r\n\r\n{err}"));
        }
        let mut c = e.commlog.clone();
        c.date_time_end = cd_model::table::MIN_DATETIME;
        c.comm_date_time = date.unwrap();
        c.comm_type = e.type_idx.and_then(|i| e.types.get(i)).map_or(0, |d| d.def_num);
        c.mode = CommItemMode(e.mode as i64);
        c.sent_or_received = CommSentOrReceived(e.sent as i64);
        c.note = e.note.clone();
        if let Some(p) = points {
            c.signature = sign_default(&sig_key(&c), p);
            c.sig_is_topaz = false;
        }
        let user = self.user.clone();
        if e.is_new {
            self.db.insert(&mut c)?;
            security_log::write(&mut self.db, &user, EnumPermType::CommlogCreate, c.pat_num, "", 0)?;
            e.is_new = false;
        } else {
            let old = self.db.select_one::<Commlog>(c.commlog_num)?.unwrap_or_else(|| e.commlog.clone());
            self.db.update(&c, &old)?;
            security_log::write(&mut self.db, &user, EnumPermType::CommlogEdit, c.pat_num, "", 0)?;
        }
        e.commlog = c.clone();
        Ok(c)
    }

    /// Delete (after "Delete?"): refused for a commlog attached to a text message.
    pub fn comm_edit_delete(&mut self, e: &CommEdit) -> Result<()> {
        if e.is_new {
            return Ok(());
        }
        let n = self.db.rows("SELECT COUNT(*) FROM smsfrommobile WHERE CommlogNum = ?", (e.commlog.commlog_num,))?;
        if n.first().map_or(0, |r| r[0].as_i64()) != 0 {
            return fail("Not allowed to delete a commlog attached to a text message.");
        }
        self.db.execute("DELETE FROM commlog WHERE CommlogNum = ?", (e.commlog.commlog_num,))?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::CommlogEdit, e.commlog.pat_num, "Delete", 0)?;
        Ok(())
    }
}
