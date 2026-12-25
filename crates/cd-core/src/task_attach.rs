//! A task's attachments (FormTaskAttachments, FormTaskAttachmentEdit): text attachments written and changed; a
//! document attachment's link is kept and its description follows the attachment's.

use crate::{fail, Result, Session};
use cd_model::*;

/// Edit Task's attachment box (FillTextAttachments): the descriptions joined, and the label with the count.
pub fn attachments_text(list: &[TaskAttachment]) -> (String, String) {
    (list.iter().map(|a| a.description.as_str()).collect::<Vec<_>>().join(", "), format!("Attachments ({})", list.len()))
}

/// The grid's rows: Doc ("X" for a linked document) and Description.
pub fn attachment_rows(list: &[TaskAttachment]) -> Vec<[String; 2]> {
    list.iter().map(|a| [if a.doc_num > 0 { "X".to_string() } else { String::new() }, a.description.clone()]).collect()
}

/// FormTaskAttachmentEdit, open.
#[derive(Clone, Debug, Default)]
pub struct AttachEdit {
    pub att: TaskAttachment,
    pub is_new: bool,
    pub description: String,
    pub text_value: String,
    /// textDocNum: the linked document's number (blank when none, or when it could not be found).
    pub doc_text: String,
    /// CanEditAttachments: false shows everything disabled but the text (read only).
    pub can_edit: bool,
    /// IsReadOnly (the task is read only): Delete, Import, Attach, Save and the boxes disabled.
    pub read_only: bool,
}

impl Session {
    pub fn task_attachments(&mut self, task_num: i64) -> Result<Vec<TaskAttachment>> {
        Ok(self.db.select::<TaskAttachment>("WHERE TaskNum = ?", (task_num,))?)
    }

    fn task_deleted(&mut self, task_num: i64) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM task WHERE TaskNum = ?", (task_num,))?[0][0].as_i64() == 0)
    }

    /// FormTaskAttachments.CanAddAttachment: Ok(None) when Add may go on, else the message.
    pub fn task_attach_can_add(&mut self, task: &Task) -> Result<Option<String>> {
        if self.task_deleted(task.task_num)? {
            return Ok(Some("The task for this attachment was deleted.".into()));
        }
        let mut sb = String::new();
        if self.db.pref("TaskAttachmentCategory")?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0) == 0 {
            sb.push_str("Task attachments have not been set up. Set an Image Category with a usage of TaskAttachment in Setup>Definitions>Image Categories. Set the Image Category folder for attachments in Setup>Tasks.\r\n");
        }
        if task.object_type == TaskObjectType::Patient {
            if task.key_num == 0 {
                sb.push_str("A patient must be attached to task to add new attachments or edit existing attachments.\r\n");
            }
        } else {
            sb.push_str("Task Object Type must be set to 'Patient'.\r\n");
        }
        if sb.trim().is_empty() {
            return Ok(None);
        }
        sb.push_str("Any existing attachments are viewable only.\r\n");
        Ok(Some(sb))
    }

    /// FormTaskAttachmentEdit_Load: Err when a linked document is missing ("Document could not be found."), shown
    /// after the window opens.
    pub fn task_attach_edit_open(&mut self, task: &Task, task_is_new: bool, att: Option<TaskAttachment>, read_only: bool) -> Result<(AttachEdit, Option<String>)> {
        let is_new = att.is_none();
        let att = att.unwrap_or_default();
        // CanEditAttachments.
        let mut can_edit = !self.task_deleted(task.task_num)?;
        if can_edit && !task_is_new && !is_new && !self.has_permission(EnumPermType::TaskEdit)? {
            can_edit = false;
        }
        if self.db.pref("TaskAttachmentCategory")?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0) == 0 {
            can_edit = false;
        }
        if task.object_type != TaskObjectType::Patient || task.key_num == 0 {
            can_edit = false;
        }
        let mut doc_text = String::new();
        let mut msg = None;
        if !is_new && att.doc_num > 0 {
            match self.db.select_one::<Document>(att.doc_num)? {
                Some(d) => doc_text = d.doc_num.to_string(),
                None => msg = Some("Document could not be found.".to_string()),
            }
        }
        let e = AttachEdit { description: att.description.clone(), text_value: att.text_value.clone(), att, is_new, doc_text, can_edit, read_only };
        Ok((e, msg))
    }

    /// butSave_Click: a linked document's description follows; the attachment updated or inserted.
    pub fn task_attach_save(&mut self, task: &Task, e: &mut AttachEdit) -> Result<()> {
        if self.task_deleted(task.task_num)? {
            return fail("The task for this attachment was deleted.");
        }
        if e.description.trim().is_empty() {
            return fail("Description field cannot be empty.");
        }
        if e.att.doc_num == 0 && e.text_value.trim().is_empty() {
            return fail("Text field cannot be empty if no document is linked.");
        }
        if e.att.doc_num > 0 {
            if let Some(old) = self.db.select_one::<Document>(e.att.doc_num)? {
                let mut d = old.clone();
                d.description = e.description.clone();
                self.db.update(&d, &old)?;
            }
        }
        e.att.description = e.description.clone();
        e.att.text_value = e.text_value.clone();
        if !e.is_new {
            let old = self.db.select_one::<TaskAttachment>(e.att.task_attachment_num)?.unwrap_or_default();
            self.db.update(&e.att, &old)?;
            return Ok(());
        }
        e.att.task_num = task.task_num;
        self.db.insert(&mut e.att)?;
        e.is_new = false;
        Ok(())
    }

    /// butDelete_Click's question: None when a new attachment just closes.
    pub fn task_attach_delete_question(&mut self, task: &Task, e: &AttachEdit) -> Result<Option<String>> {
        if self.task_deleted(task.task_num)? {
            return fail("The task for this attachment was deleted.");
        }
        if e.is_new {
            return Ok(None);
        }
        let mut sb = "Are you sure you would like to delete this attachment?\r\n".to_string();
        if e.att.doc_num > 0 {
            sb.push_str("If yes, the document linked to this attachment will need to be deleted via the imaging module, if desired.\r\n");
        }
        Ok(Some(sb))
    }

    pub fn task_attach_delete(&mut self, e: &AttachEdit) -> Result<()> {
        self.db.execute("DELETE FROM taskattachment WHERE TaskAttachmentNum = ?", (e.att.task_attachment_num,))?;
        Ok(())
    }

    /// The attachments window closed after a change (butAttachmnents_Click): the task signal.
    pub fn task_attach_changed(&mut self, task_num: i64) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::Task, f_key: task_num, f_key_type: "Task".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }
}
