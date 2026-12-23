//! Saving notes, under the rules of the original windows (FrmCommItem, FormProcEdit, FrmProcNoteAppend).
//! Notes are saved unsigned: the signature covers the note text and is made by a closed library.
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::Local;

const DATE: &str = "%-m/%-d/%Y";

impl Session {
    pub fn save_commlog(&mut self, pat_num: i64, comm_type: i64, text: &str) -> Result<i64> {
        self.save_commlog_as(pat_num, comm_type, CommItemMode::None, CommSentOrReceived::Neither, text)
    }

    /// A commlog with its mode (phone, e-mail...) and direction, as the Commlog window saves it.
    pub fn save_commlog_as(&mut self, pat_num: i64, comm_type: i64, mode: CommItemMode, sent: CommSentOrReceived, text: &str) -> Result<i64> {
        if text.trim().is_empty() {
            return fail("The note is empty.");
        }
        self.require(EnumPermType::CommlogCreate)?;
        let mut log = Commlog {
            pat_num,
            comm_date_time: Local::now().naive_local(),
            comm_type: if comm_type > 0 { comm_type } else { self.default_comm_type()? },
            note: text.into(),
            mode,
            sent_or_received: sent,
            user_num: self.user.user_num,
            comm_source: CommItemSource::User,
            ..Default::default()
        };
        let num = self.db.insert(&mut log)?;
        security_log::write(&mut self.db, &self.user, EnumPermType::CommlogCreate, pat_num, "Created by Community Dental.", 0)?;
        Ok(num)
    }

    /// Commlogs.GetTypeAuto(MISC).
    pub fn default_comm_type(&mut self) -> Result<i64> {
        let defs = self.comm_types(false)?;
        Ok(defs.iter().find(|d| d.item_value == "MISC").or(defs.first()).map_or(0, |d| d.def_num))
    }

    /// Adds dated text below the note. Earlier versions stay in the history, and nothing already written is changed,
    /// so this is also allowed on a locked procedure.
    pub fn append_proc_note(&mut self, proc_num: i64, text: &str) -> Result<()> {
        if text.trim().is_empty() {
            return fail("The note is empty.");
        }
        let Some(procedure) = self.db.select_one::<Procedure>(proc_num)? else {
            return fail("The procedure no longer exists.");
        };
        if procedure.proc_status == ProcStat::D {
            return fail("The procedure was deleted.");
        }
        let old = self.latest_note(proc_num)?;
        let may_edit = self.has_permission(EnumPermType::ProcedureNoteFull)?
            || (self.has_permission(EnumPermType::ProcedureNoteUser)? && (old.user_num == self.user.user_num || old.signature.is_empty()));
        if !may_edit {
            return fail("You need the 'Procedure Notes (full)' permission, or 'Procedure Notes (user)' for your own or unsigned notes.");
        }
        match procedure.proc_status {
            ProcStat::C => self.require_for_date(EnumPermType::ProcCompleteNote, procedure.proc_date)?,
            ProcStat::EC | ProcStat::EO => self.require_for_date(EnumPermType::ProcExistingEdit, procedure.date_entry_c)?,
            _ => {}
        }
        let stamp = format!("{} {}:  {}", Local::now().format(&format!("{DATE} %-I:%M %p")), self.user.user_name, text);
        let note = if old.note.is_empty() { stamp } else { format!("{}\r\n{stamp}", old.note) };
        let code = self.db.select_one::<ProcedureCode>(procedure.code_num)?.map(|c| c.proc_code).unwrap_or_default();
        self.alert_previous_signer(&procedure, &old, &code)?;
        self.db.insert(&mut ProcNote { pat_num: procedure.pat_num, proc_num, user_num: self.user.user_num, note, ..Default::default() })?;
        let log = format!("{code} ({}), {}, procedure note appended by Community Dental.", procedure.proc_status.name(), procedure.proc_date.format(DATE));
        security_log::write(&mut self.db, &self.user, EnumPermType::ProcEdit, procedure.pat_num, &log, 0)
    }

    fn latest_note(&mut self, proc_num: i64) -> Result<ProcNote> {
        let rows = self.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC, ProcNoteNum DESC LIMIT 1", (proc_num,))?;
        Ok(rows.into_iter().next().unwrap_or_default())
    }

    /// The new text removes the signature, which its owner may have asked to be told about.
    fn alert_previous_signer(&mut self, procedure: &Procedure, old: &ProcNote, code: &str) -> Result<()> {
        if old.user_num == self.user.user_num || old.signature.is_empty() {
            return Ok(());
        }
        let subscribed = self.db.select::<AlertCategoryLink>(
            "WHERE AlertType = ? AND AlertCategoryNum IN (SELECT AlertCategoryNum FROM alertsub WHERE UserNum = ?) LIMIT 1",
            (AlertType::SignatureCleared.0, old.user_num),
        )?;
        if subscribed.is_empty() {
            return Ok(());
        }
        let kind = if code == "~GRP~" { "Group" } else { "Procedure" };
        self.db.insert(&mut AlertItem {
            actions: ActionType(ActionType::MarkAsRead.0 | ActionType::Delete.0),
            description: format!("{kind} Note Changed for PatNum: {} Date: {} Procedure Code: {code}", procedure.pat_num, procedure.proc_date.format(DATE)),
            severity: SeverityType::Low,
            type_: AlertType::SignatureCleared,
            user_num: old.user_num,
            clinic_num: procedure.clinic_num,
            ..Default::default()
        })?;
        Ok(())
    }
}
