//! The Edit Appointment window, laid out at the original's positions (FormApptEdit in 24.3: 1230 by 698).
use super::widgets::{self, rgb};
use cd_core::appt_break::BreakTo;
use cd_core::appt_edit::{ApptChanges, ApptEdit};
use cd_core::grid::Grid;
use cd_core::Session;
use cd_model::{ApptStatus, EnumPermType, Patient, PatientStatus, SecurityLog};
use eframe::egui::{self, pos2, vec2, Align2, Button, Color32, ComboBox, FontId, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder};

const WIDTH: f32 = 1230.0;
const HEIGHT: f32 = 698.0;
const NOT_BUILT: &str = "Not built yet in this program.";

pub(crate) mod more;
pub(crate) mod fields;

pub(super) struct ApptEditForm {
    /// The frequency conflicts asked (Question::FreqSave / FreqCancel).
    freq_text: String,
    pub edit: ApptEdit,
    pub changes: ApptChanges,
    show_auto_comm: bool,
    audit: Option<Vec<SecurityLog>>,
    /// The Commlog window was asked for.
    pub wants_commlog: bool,
    /// To Task List was clicked.
    pub wants_task: bool,
    /// Pinboard (butPin_Click): saved, then onto the pinboard.
    pub pin_clicked: bool,
    /// An unscheduled appointment being scheduled at this operatory and time once saved.
    pub schedule_into: Option<(i64, chrono::NaiveDateTime)>,
    /// A new appointment Save already wrote but kept open (a procedure is required): Close takes it away again.
    pub saved_new: Option<i64>,
    /// One of the window's own message boxes, over it.
    question: Option<Question>,
    info: Option<String>,
    /// FormApptBreak, open over the window after Broken was chosen.
    breaking: Option<BreakDialog>,
    /// The status as last seen, to notice the user choosing Broken.
    last_status: ApptStatus,
    /// Pickers and windows open over this one (the last on top).
    subs: Vec<more::Sub>,
    /// Delete's question, while asked.
    del_ask: Option<cd_core::appt_edit::DeleteProcsAsk>,
    /// Messages shown one after another after `info`.
    more_info: Vec<String>,
    /// An appointment type just chosen in the box, for AptTypeHelper.
    pending_type: Option<i64>,
    /// The Time Locked box as last seen (checkTimeLocked_Click recalculates the length).
    last_locked: bool,
    /// The appointment field being edited (FrmApptFieldEdit / FrmApptFieldPickEdit).
    field_edit: Option<fields::FieldEdit>,
}

/// FormApptBreak ("Broken Appt Options"): which broken procedure to chart and where the appointment goes.
struct BreakDialog {
    missed_ok: bool,
    cancelled_ok: bool,
    /// The radio chosen: Some(true) Missed, Some(false) Cancelled.
    missed: Option<bool>,
    /// FrmApptBreakRequired (BrokenApptRequiredOnMove) instead of FormApptBreak.
    required: bool,
}

/// The window's message boxes (MsgBox in 24.3), and what each leads to.
#[derive(Clone, Copy, PartialEq)]
enum Question {
    /// "Delete appointment?" OK or Cancel.
    ConfirmDelete,
    /// "Save appointment note in CommLog?" Yes or No, then the delete.
    KeepNote,
    /// UnscheduledListNoRecalls: "Delete appointment instead?" Yes or No.
    RecallDelete,
    /// A question of Save itself (plans changed, fee update), then Save again with the answer.
    Save(cd_core::appt_edit::SaveAsk),
    /// FormClosing's frequency conflicts after Save (the text in freq_text): Yes closes, No keeps the window open.
    FreqSave(i64),
    /// The same on Cancel of an existing scheduled appointment.
    FreqCancel,
    /// Delete (procedures): OK/Cancel, its text in del_ask.
    DeleteProcs,
    /// AptTypeHelper's OK/Cancel before the type's procedures are attached.
    TypeWarning(i64),
}

pub(super) enum Closed {
    Saved(i64),
    /// Broken with a charted procedure: what follows it (FormProcBroken, the commlog, the unscheduled list).
    Broken { apt_num: i64, pat_num: i64, proc: Option<i64>, to: BreakTo, previous: chrono::NaiveDateTime },
    Cancelled,
    Deleted,
}

impl ApptEditForm {
    pub fn open(session: &mut Session, apt_num: i64) -> cd_core::Result<ApptEditForm> {
        session.db.ensure_connected()?;
        let edit = session.appt_edit(apt_num)?;
        let changes = edit.changes();
        Ok(ApptEditForm::with(edit, changes))
    }

    fn with(edit: ApptEdit, changes: ApptChanges) -> ApptEditForm {
        let last_status = changes.status;
        let last_locked = changes.time_locked;
        ApptEditForm { pin_clicked: false, freq_text: String::new(), edit, changes, show_auto_comm: true, audit: None, wants_commlog: false, wants_task: false, schedule_into: None, saved_new: None, question: None, info: None, breaking: None, last_status, subs: vec![], del_ask: None, more_info: vec![], pending_type: None, last_locked, field_edit: None }
    }

    fn is_new(&self) -> bool {
        self.edit.is_new || self.saved_new.is_some()
    }

    /// Save (butSave_Click): the recall rule, the save, then the required procedure.
    fn save(&mut self, session: &mut Session) -> Result<Option<Closed>, String> {
        session.db.ensure_connected().map_err(|e| e.to_string())?;
        let c = &self.changes;
        if !self.edit.is_new && c.status == ApptStatus::UnschedList && self.edit.appt.apt_status != ApptStatus::UnschedList {
            let attached: Vec<i64> = c.attached.iter().copied().collect();
            if session.is_recall_appointment(&self.edit.appt, &attached).map_err(|e| e.to_string())? {
                self.question = Some(Question::RecallDelete);
                return Ok(None);
            }
        }
        // The point of no return: ValidateApptToPinboard for a break sent to the pinboard (its message; the break
        // goes on without the pinboard).
        if self.changes.status == ApptStatus::Broken && self.changes.break_to == cd_core::appt_break::BreakTo::Pinboard {
            if let Some(m) = session.validate_appt_to_pinboard(&self.edit.appt).map_err(|e| e.to_string())? {
                self.info = Some(m);
                self.changes.break_to = cd_core::appt_break::BreakTo::None;
            }
        }
        let out = session.save_appt_full(&self.edit, &self.changes).map_err(|e| e.to_string())?;
        if let Some(ask) = out.ask {
            self.question = Some(Question::Save(ask));
            return Ok(None);
        }
        if let Some(text) = out.freq {
            self.freq_text = text;
            self.question = Some(Question::FreqSave(out.apt_num));
            return Ok(None);
        }
        self.after_save(session, out.apt_num, out.broken_proc)
    }

    /// What follows a done Save: the break steps, the required procedure, then the window closes.
    fn after_save(&mut self, session: &mut Session, num: i64, broken_proc: Option<i64>) -> Result<Option<Closed>, String> {
        let out = cd_core::appt_edit::SaveOutcome { apt_num: num, broken_proc, ..Default::default() };
        if (self.changes.broken_code != 0 || self.changes.break_required) && self.edit.appt.apt_status != ApptStatus::Broken {
            let (pat_num, previous) = (self.edit.appt.pat_num, self.edit.appt.date_t_stamp);
            return Ok(Some(Closed::Broken { apt_num: num, pat_num, proc: out.broken_proc, to: self.changes.break_to, previous }));
        }
        if session.needs_a_procedure(self.changes.status, self.changes.attached.len()).map_err(|e| e.to_string())? {
            // 24.3 has saved by now and keeps the window open; a new one becomes the saved one.
            if self.edit.is_new {
                let changes = self.changes.clone();
                self.edit = session.appt_edit(num).map_err(|e| e.to_string())?;
                self.changes = ApptChanges { status: self.edit.appt.apt_status, ..changes };
                self.saved_new = Some(num);
            } else {
                let changes = self.changes.clone();
                self.edit = session.appt_edit(num).map_err(|e| e.to_string())?;
                self.changes = changes;
            }
            self.info = Some("At least one procedure must be attached to the appointment.".into());
            return Ok(None);
        }
        session.after_appt_window(self.edit.appt.pat_num).map_err(|e| e.to_string())?;
        Ok(Some(Closed::Saved(num)))
    }

    /// Close (Cancel, FormClosing): an existing appointment without a required procedure stays open; a new one is
    /// taken away again.
    fn cancel(&mut self, session: &mut Session) -> Result<Option<Closed>, String> {
        self.cancel_checked(session, false)
    }

    fn cancel_checked(&mut self, session: &mut Session, freq_ok: bool) -> Result<Option<Closed>, String> {
        session.db.ensure_connected().map_err(|e| e.to_string())?;
        if !self.is_new() && session.needs_a_procedure(self.edit.appt.apt_status, self.changes.attached.len()).map_err(|e| e.to_string())? {
            self.info = Some("At least one procedure must be attached to the appointment.".into());
            return Ok(None);
        }
        // FormClosing on Cancel of an existing scheduled appointment: its frequency conflicts, No keeps the window open.
        if !freq_ok && !self.is_new() && self.edit.appt.apt_status == ApptStatus::Scheduled {
            let attached: Vec<i64> = self.changes.attached.iter().copied().collect();
            if let Some(text) = session.appt_frequency_question(&self.edit.appt, &attached).map_err(|e| e.to_string())? {
                self.freq_text = text;
                self.question = Some(Question::FreqCancel);
                return Ok(None);
            }
        }
        if self.is_new() {
            session.cancel_new_appt(&self.edit, self.saved_new).map_err(|e| e.to_string())?;
        }
        session.after_appt_window(self.edit.appt.pat_num).map_err(|e| e.to_string())?;
        Ok(Some(Closed::Cancelled))
    }

    /// Delete (OnDelete_Click), after its questions.
    fn delete(&mut self, session: &mut Session, keep_note: bool) -> Result<Option<Closed>, String> {
        session.db.ensure_connected().map_err(|e| e.to_string())?;
        if self.edit.is_new {
            let descript = self.edit.appt.proc_descript.clone();
            session.delete_unsaved_appt(&self.edit, &self.changes.note, &descript, keep_note).map_err(|e| e.to_string())?;
            session.after_appt_window(self.edit.appt.pat_num).map_err(|e| e.to_string())?;
            return Ok(Some(Closed::Cancelled));
        }
        let num = self.edit.appt.apt_num;
        if self.changes.note != self.edit.appt.note && keep_note {
            // The note kept is the one in the window.
            session.db.execute("UPDATE appointment SET Note = ? WHERE AptNum = ?", (self.changes.note.clone(), num)).map_err(|e| e.to_string())?;
        }
        session.delete_appt(num, keep_note).map_err(|e| e.to_string())?;
        session.after_appt_window(self.edit.appt.pat_num).map_err(|e| e.to_string())?;
        if self.saved_new.is_some() {
            session.cancel_new_appt(&self.edit, None).map_err(|e| e.to_string())?;
            return Ok(Some(Closed::Cancelled));
        }
        Ok(Some(Closed::Deleted))
    }

    /// Delete: the guard for completed appointments, then "Delete appointment?".
    fn ask_delete(&mut self, session: &mut Session, confirm: bool) -> Result<(), String> {
        let attached: Vec<i64> = self.changes.attached.iter().copied().collect();
        if let Some(msg) = session.completed_appt_guard(&self.edit.appt, &attached, "delete the appointment").map_err(|e| e.to_string())? {
            return Err(msg);
        }
        self.question = Some(if confirm { Question::ConfirmDelete } else if self.changes.note.is_empty() { return self.after_confirm(session) } else { Question::KeepNote });
        Ok(())
    }

    fn after_confirm(&mut self, _session: &mut Session) -> Result<(), String> {
        self.question = if self.changes.note.is_empty() { None } else { Some(Question::KeepNote) };
        Ok(())
    }

    /// FormApptBreak. Cancel puts the status back as it was when the window opened.
    fn show_break(&mut self, ctx: &egui::Context, session: &mut Session) -> (Option<Closed>, Result<(), String>) {
        if self.question.is_some() || self.info.is_some() {
            return (None, Ok(()));
        }
        let Some(d) = &mut self.breaking else { return (None, Ok(())) };
        if d.required {
            // FrmApptBreakRequired: Missed or Cancelled (as BrokenApptProcedure allows); closing it leaves the status.
            let (mut pick, mut close) = (None, false);
            let (missed_ok, cancelled_ok) = (d.missed_ok, d.cancelled_ok);
            egui::Modal::new(egui::Id::unique("ae_break_req")).show(ctx, |ui| {
                ui.set_width(260.0);
                ui.label(RichText::new("Broken Appointment Required").strong());
                ui.add_space(4.0);
                ui.label("The appointment must be broken before it is moved.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(missed_ok, Button::new("Missed").min_size(vec2(80.0, 24.0))).clicked() {
                        pick = Some(true);
                    }
                    if ui.add_enabled(cancelled_ok, Button::new("Cancelled").min_size(vec2(80.0, 24.0))).clicked() {
                        pick = Some(false);
                    }
                    close = ui.button("Close").clicked();
                });
            });
            if let Some(missed) = pick {
                match session.break_required_code(missed) {
                    Ok(code) => {
                        self.changes.broken_code = code;
                        self.changes.break_to = BreakTo::Unsched;
                        self.breaking = None;
                    }
                    Err(e) => return (None, Err(e.to_string())),
                }
            } else if close {
                self.breaking = None;
            }
            return (None, Ok(()));
        }
        let mut choice: Option<BreakTo> = None;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("ae_break")).show(ctx, |ui| {
            ui.set_width(206.0);
            ui.label(RichText::new("Broken Appt Options").strong());
            ui.add_space(4.0);
            ui.group(|ui| {
                ui.set_width(191.0);
                ui.label(RichText::new("Broken Procedure Type").small());
                ui.horizontal(|ui| {
                    if ui.add_enabled(d.missed_ok, egui::RadioButton::new(d.missed == Some(true), "Missed")).clicked() {
                        d.missed = Some(true);
                    }
                    if ui.add_enabled(d.cancelled_ok, egui::RadioButton::new(d.missed == Some(false), "Cancelled")).clicked() {
                        d.missed = Some(false);
                    }
                });
            });
            ui.add_space(4.0);
            let size = vec2(160.0, 23.0);
            if ui.add_sized(size, Button::new("Send to Unscheduled List")).clicked() {
                choice = Some(BreakTo::Unsched);
            }
            if ui.add_sized(size, Button::new("Copy to Pinboard")).clicked() {
                choice = Some(BreakTo::Pinboard);
            }
            if ui.add_sized(size, Button::new("Leave in Appt Module")).clicked() {
                choice = Some(BreakTo::ApptBook);
            }
            ui.add_space(4.0);
            cancel = ui.button("Cancel").clicked();
        });
        if cancel {
            self.breaking = None;
            self.changes.status = self.edit.appt.apt_status;
            self.last_status = self.changes.status;
            return (None, Ok(()));
        }
        let Some(to) = choice else { return (None, Ok(())) };
        let Some(missed) = d.missed else {
            self.info = Some("Please select a broken procedure type.".into());
            return (None, Ok(()));
        };
        if to == BreakTo::Unsched {
            let attached = self.edit.attached_start.clone();
            match session.is_recall_appointment(&self.edit.appt, &attached) {
                Ok(true) => {
                    // "Delete appointment instead?": either way the status goes back.
                    self.breaking = None;
                    self.changes.status = self.edit.appt.apt_status;
                    self.last_status = self.changes.status;
                    self.question = Some(Question::RecallDelete);
                    return (None, Ok(()));
                }
                Ok(false) => {}
                Err(e) => return (None, Err(e.to_string())),
            }
        }
        match session.break_code(missed) {
            Ok(code) => {
                self.changes.broken_code = code.code_num;
                self.changes.break_to = to;
                self.breaking = None;
                (None, Ok(()))
            }
            Err(e) => (None, Err(e.to_string())),
        }
    }

    /// The window's message boxes. Returns how the window closed, when an answer closed it.
    fn show_question(&mut self, ctx: &egui::Context, session: &mut Session) -> (Option<Closed>, Result<(), String>) {
        if let Some(text) = &self.info {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("ae_info")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(text);
                ui.add_space(8.0);
                ok = ui.button("OK").clicked();
            });
            if ok {
                self.info = if self.more_info.is_empty() { None } else { Some(self.more_info.remove(0)) };
            }
            return (None, Ok(()));
        }
        let Some(q) = self.question else { return (None, Ok(())) };
        let pt_note = matches!(self.edit.appt.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted);
        let (text, yes, no) = match q {
            Question::ConfirmDelete => (if pt_note { "Delete Patient Note?".to_string() } else { "Delete appointment?".to_string() }, "OK", "Cancel"),
            Question::KeepNote => (Session::delete_note_question(&self.changes.note, self.edit.appt.apt_status).replace("\r\n", "\n"), "Yes", "No"),
            Question::RecallDelete => ("Recall appointments cannot be sent to the Unscheduled List.\nDelete appointment instead?".to_string(), "Yes", "No"),
            Question::Save(ask) => {
                let (yes, no) = if ask == cd_core::appt_edit::SaveAsk::PlansChanged {
                    ("OK", "Cancel")
                } else if ask.is_message() {
                    ("OK", "")
                } else {
                    ("Yes", "No")
                };
                (ask.text().replace("\r\n", "\n"), yes, no)
            }
            Question::FreqSave(_) | Question::FreqCancel => (self.freq_text.replace("\r\n", "\n"), "Yes", "No"),
            Question::DeleteProcs => (self.del_ask.as_ref().map(|a| a.question.replace("\r\n", "\n")).unwrap_or_default(), "OK", "Cancel"),
            Question::TypeWarning(_) => (Self::type_warning_text().to_string(), "OK", "Cancel"),
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("ae_question")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(&text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(yes).clicked() {
                    answer = Some(true);
                }
                if !no.is_empty() && ui.button(no).clicked() {
                    answer = Some(false);
                }
            });
        });
        let Some(answer) = answer else { return (None, Ok(())) };
        self.question = None;
        let done = |r: Result<Option<Closed>, String>| match r {
            Ok(c) => (c, Ok(())),
            Err(e) => (None, Err(e)),
        };
        match (q, answer) {
            (Question::ConfirmDelete, true) => {
                if self.changes.note.is_empty() {
                    done(self.delete(session, false))
                } else {
                    self.question = Some(Question::KeepNote);
                    (None, Ok(()))
                }
            }
            (Question::ConfirmDelete, false) | (Question::RecallDelete, false) => (None, Ok(())),
            (Question::KeepNote, keep) => done(self.delete(session, keep)),
            // Cancel on the plans question stops Save; the fee answers go on with it.
            (Question::Save(cd_core::appt_edit::SaveAsk::PlansChanged), false) => (None, Ok(())),
            (Question::Save(cd_core::appt_edit::SaveAsk::PlansChanged), true) => {
                self.changes.plans_ok = true;
                done(self.save(session))
            }
            // DoRemoveCompletedProcs: Yes changes the completed procedures' provider; No, or OK on its messages, keeps it.
            (Question::Save(ask @ (cd_core::appt_edit::SaveAsk::CompleteProvs | cd_core::appt_edit::SaveAsk::ProvsOnClaim | cd_core::appt_edit::SaveAsk::ProvsPaySplit | cd_core::appt_edit::SaveAsk::ProvsNotAuthorized(_))), yes) => {
                self.changes.complete_provs = Some(yes && !ask.is_message());
                done(self.save(session))
            }
            (Question::Save(_), yes) => {
                self.changes.update_fees = Some(yes);
                done(self.save(session))
            }
            // Saved already: Yes runs the closing steps, No keeps the (saved) window open.
            (Question::FreqSave(num), true) => match session.save_appt_close(&self.edit, num) {
                Ok(()) => done(self.after_save(session, num, None)),
                Err(e) => (None, Err(e.to_string())),
            },
            (Question::FreqSave(num), false) => {
                let changes = self.changes.clone();
                match session.appt_edit(num) {
                    Ok(edit) => {
                        if self.edit.is_new {
                            self.saved_new = Some(num);
                        }
                        self.edit = edit;
                        self.changes = ApptChanges { status: self.edit.appt.apt_status, ..changes };
                        (None, Ok(()))
                    }
                    Err(e) => (None, Err(e.to_string())),
                }
            }
            (Question::DeleteProcs, true) => (None, self.delete_procs_go(session)),
            (Question::DeleteProcs, false) => {
                self.del_ask = None;
                (None, Ok(()))
            }
            (Question::TypeWarning(n), true) => (None, self.appt_type_go(session, n)),
            (Question::TypeWarning(_), false) => (None, Ok(())),
            (Question::FreqCancel, true) => done(self.cancel_checked(session, true)),
            (Question::FreqCancel, false) => (None, Ok(())),
            // The delete without "Delete appointment?", as 24.3's isSkipDeletePrompt.
            (Question::RecallDelete, true) => match self.ask_delete(session, false) {
                Ok(()) if self.question.is_none() => done(self.delete(session, false)),
                Ok(()) => (None, Ok(())),
                Err(e) => (None, Err(e)),
            },
        }
    }

    /// An appointment already inserted as new (NOTE for Patient): the window treats it as new, and Cancel deletes it.
    pub fn open_inserted_new(session: &mut Session, apt_num: i64) -> cd_core::Result<ApptEditForm> {
        let mut form = ApptEditForm::open(session, apt_num)?;
        form.saved_new = Some(apt_num);
        Ok(form)
    }

    /// ControlApptProvSlider.Pattern's setter: longer than the slider can show (GetLengthMax: its 677 high, rows 12
    /// high, less a row and 5) is cut to fit, with 24.3's message.
    fn clamp_pattern(&mut self) {
        let step = (self.edit.increment / 5).clamp(1, 3) as usize;
        let max = ((677 - 12 - 5) / 12) as usize * step;
        if self.changes.pattern.chars().count() > max {
            self.changes.pattern = self.changes.pattern.chars().take(max).collect();
            self.info = Some("Appointment time shortened because it was too long to handle.".into());
        }
    }

    /// A new appointment at an operatory and time, not saved until Save.
    pub fn open_new(session: &mut Session, pat_num: i64, op_num: i64, at: chrono::NaiveDateTime) -> cd_core::Result<ApptEditForm> {
        session.db.ensure_connected()?;
        let edit = session.appt_edit_new(pat_num, op_num, at)?;
        let changes = edit.changes();
        let prompt = session.appt_type_prompt(&edit.appt)?;
        let mut form = ApptEditForm::with(edit, changes);
        if let Some(rows) = prompt {
            form.subs.push(more::Sub::TypePick { rows, sel: None });
        }
        Ok(form)
    }

    /// An unscheduled appointment, to be put at an operatory and time when saved. As in 24.3, its confirmation starts over.
    pub fn open_unscheduled(session: &mut Session, apt_num: i64, op_num: i64, at: chrono::NaiveDateTime) -> cd_core::Result<ApptEditForm> {
        let mut form = ApptEditForm::open(session, apt_num)?;
        if form.edit.can_confirm {
            if let Some(first) = form.edit.confirmed.first() {
                form.changes.confirmed = first.def_num;
            }
        }
        form.schedule_into = Some((op_num, at));
        Ok(form)
    }

    /// Shows the window. Returns how it was closed, if it was.
    pub fn show(&mut self, ctx: &egui::Context, session: &mut Session) -> (Option<Closed>, Result<(), String>) {
        self.clamp_pattern();
        let mut closed = None;
        let mut result = Ok(());
        let screen = ctx.content_rect();
        let modal = egui::Modal::new(egui::Id::unique("appt_edit")).show(ctx, |ui| {
            ui.set_max_size(screen.size() - vec2(40.0, 40.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.edit.title).strong().size(15.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").on_hover_text("Close without saving").clicked() {
                        match self.cancel(session) {
                            Ok(c) => closed = c,
                            Err(e) => result = Err(e),
                        }
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::both().auto_shrink([true, true]).show(ui, |ui| {
                let (canvas, _) = ui.allocate_exact_size(vec2(WIDTH, HEIGHT), Sense::hover());
                let o = canvas.min;
                let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(o + vec2(x, y), vec2(w, h));
                self.time_bar(ui, at(1.0, 0.0, 45.0, 693.0));
                place(ui, at(48.0, 2.0, 252.0, 289.0), |ui| {
                    widgets::grid(ui, "ae_patient", &self.edit.patient_grid, None);
                });
                let mut field_dbl = None;
                place(ui, at(48.0, 293.0, 252.0, 403.0), |ui| {
                    field_dbl = widgets::grid(ui, "ae_fields", &self.edit.fields_grid, None).double_clicked;
                });
                if let Some(i) = field_dbl {
                    if let Err(e) = self.open_field(session, i) {
                        self.info = Some(e);
                    }
                }
                self.fields_panel(ui, o + vec2(302.0, 2.0), session);
                // Quick add list.
                place(ui, at(540.0, 6.0, 145.0, 39.0), |ui| {
                    ui.add(egui::Label::new(RichText::new("Single click on items in the list below to add them to this appointment.").small()).wrap());
                });
                place(ui, at(539.0, 48.0, 150.0, 355.0), |ui| {
                    egui::Frame::new().stroke(Stroke::new(1.0, widgets::BORDER)).fill(Color32::WHITE).inner_margin(2).show(ui, |ui| {
                        ui.set_min_size(vec2(144.0, 349.0));
                        egui::ScrollArea::vertical().id_salt("ae_quick").show(ui, |ui| {
                            let mut clicked = None;
                            for (i, d) in self.edit.quick_add.iter().enumerate() {
                                if ui.add_enabled(self.edit.can_edit, egui::Label::new(&d.item_name).sense(Sense::click())).clicked() {
                                    clicked = Some(i);
                                }
                            }
                            if let Some(i) = clicked {
                                if let Err(e) = self.quick_add(session, i) {
                                    result = Err(e);
                                }
                            }
                        });
                    });
                });
                // Procedures.
                let can_edit = self.edit.can_edit;
                if ui.add_enabled_ui(can_edit, |ui| ui.put(at(691.0, 2.0, 75.0, 24.0), Button::new("Delete"))).inner.clicked() {
                    if let Err(e) = self.delete_procs(session) {
                        result = Err(e);
                    }
                }
                if ui.add_enabled_ui(can_edit, |ui| ui.put(at(767.0, 2.0, 75.0, 24.0), Button::new("Add"))).inner.clicked() {
                    if let Err(e) = self.add_proc(session) {
                        result = Err(e);
                    }
                }
                if ui.put(at(843.0, 2.0, 75.0, 24.0), Button::new("Attach All")).clicked() && can_edit {
                    let r = session.appt_attach_all(&self.edit, &mut self.changes).map_err(|e| e.to_string()).and_then(|_| self.recalc_pattern(session, false));
                    if let Err(e) = r {
                        result = Err(e);
                    }
                }
                let mut recalc = false;
                let mut locked_msg: Option<String> = None;
                place(ui, at(691.0, 28.0, 538.0, 375.0), |ui| {
                    let mut grid = self.edit.proc_grid.clone();
                    for row in &mut grid.rows {
                        if self.changes.attached.contains(&row.key) {
                            row.back_color = Some(0xC8D7F5);
                            row.bold = true;
                        }
                    }
                    let r = widgets::grid(ui, "ae_procs", &grid, None);
                    // As in the original, a click selects or unselects a procedure: selected ones are attached on Save.
                    if let Some(i) = r.clicked.or(r.double_clicked).filter(|_| can_edit) {
                        let num = grid.rows[i].key;
                        match session.appt_proc_locked(&self.edit, num) {
                            Ok(Some(msg)) => {
                                locked_msg = Some(msg);
                                return;
                            }
                            Ok(None) => {}
                            Err(e) => {
                                locked_msg = Some(e.0);
                                return;
                            }
                        }
                        match self.changes.attached.iter().position(|n| *n == num) {
                            Some(k) => {
                                self.changes.attached.remove(k);
                            }
                            None => self.changes.attached.push(num),
                        }
                        recalc = true;
                    }
                });
                if let Some(m) = locked_msg {
                    self.info = Some(m);
                }
                if recalc {
                    if let Err(e) = self.recalc_pattern(session, false) {
                        result = Err(e);
                    }
                }
                // Commlogs.
                let mut auto = self.show_auto_comm;
                if ui.put(at(692.0, 406.0, 200.0, 17.0), egui::Checkbox::new(&mut auto, "Show Automated Commlogs")).changed() {
                    self.show_auto_comm = auto;
                    match session.appt_comm_grid(&self.edit.appt, auto) {
                        Ok(g) => self.edit.comm_grid = g,
                        Err(e) => result = Err(e.to_string()),
                    }
                }
                place(ui, at(691.0, 425.0, 443.0, 271.0), |ui| {
                    widgets::grid(ui, "ae_comm", &self.edit.comm_grid, None);
                });
                // Buttons down the right.
                if ui.put(at(1137.0, 426.0, 92.0, 24.0), Button::new("Comm")).clicked() {
                    self.wants_commlog = true;
                }
                ui.add_enabled_ui(false, |ui| ui.put(at(1137.0, 452.0, 92.0, 24.0), Button::new("Text"))).inner.on_disabled_hover_text(NOT_BUILT);
                if ui.put(at(1137.0, 530.0, 92.0, 24.0), Button::new("Audit Trail")).clicked() {
                    let num = self.edit.appt.apt_num;
                    match session.db.select::<SecurityLog>("WHERE FKey = ? ORDER BY LogDateTime, SecurityLogNum", (num,)) {
                        Ok(rows) => self.audit = Some(rows.into_iter().filter(|l| is_appt_perm(l.perm_type)).collect()),
                        Err(e) => result = Err(e.to_string()),
                    }
                }
                if ui.put(at(1137.0, 556.0, 92.0, 24.0), Button::new("To Task List")).clicked() {
                    self.wants_task = true;
                }
                if ui.put(at(1137.0, 582.0, 92.0, 24.0), Button::new("Pinboard")).clicked() {
                    let st = self.edit.appt.apt_status;
                    let pat = session.db.select_one::<Patient>(self.edit.appt.pat_num).ok().flatten().unwrap_or_default();
                    if (st == ApptStatus::UnschedList || st == ApptStatus::Planned) && (pat.pat_status == PatientStatus::Archived || pat.pat_status == PatientStatus::Deceased) {
                        result = Err(format!("Appointments cannot be scheduled for {} patients.", pat.pat_status.name().to_lowercase()));
                    } else if let Err(e) = session.require(EnumPermType::AppointmentMove) {
                        result = Err(e.0);
                    } else {
                        self.pin_clicked = true;
                        match self.save(session) {
                            Ok(c) => closed = c,
                            Err(e) => result = Err(e),
                        }
                    }
                }
                let delete = ui.scope_builder(UiBuilder::new().max_rect(at(1137.0, 608.0, 92.0, 24.0)), |ui| {
                    ui.add_enabled(self.edit.can_delete, Button::new("Delete").min_size(vec2(92.0, 24.0)))
                });
                if delete.inner.clicked() {
                    if let Err(e) = self.ask_delete(session, true) {
                        result = Err(e);
                    }
                }
                let save = ui.put(at(1138.0, 662.0, 91.0, 24.0), egui::Button::new(RichText::new("Save").strong()).fill(widgets::ACCENT.gamma_multiply(0.25)));
                if save.clicked() {
                    self.pin_clicked = false;
                    match self.save(session) {
                        Ok(c) => closed = c,
                        Err(e) => result = Err(e),
                    }
                }
                // Note.
                ui.put(at(301.0, 568.0, 197.0, 16.0), egui::Label::new(&self.edit.note_label));
                super::spell::note_qp_at(ui, at(302.0, 587.0, 387.0, 109.0), &mut self.changes.note, super::note_box::NoteOpts::qp_auto(2), |t| t.desired_rows(5));
            });
        });
        // As in the original, the window closes only by its own buttons, never by a click beside it.
        let _ = modal;
        if let Some(n) = self.pending_type.take() {
            if let Err(e) = self.appt_type_chosen(session, n) {
                result = Err(e);
            }
        }
        if self.changes.time_locked != self.last_locked {
            self.last_locked = self.changes.time_locked;
            if let Err(e) = self.recalc_pattern(session, false) {
                result = Err(e);
            }
        }
        if self.question.is_none() && self.info.is_none() && self.field_edit.is_some() {
            match self.show_field_edit(ctx, session) {
                Ok(true) => return (None, result),
                Ok(false) => {}
                Err(e) => result = Err(e),
            }
        }
        if self.question.is_none() && self.info.is_none() {
            match self.show_subs(ctx, session) {
                Ok(true) => return (None, result),
                Ok(false) => {}
                Err(e) => result = Err(e),
            }
        }
        if self.changes.status != self.last_status {
            self.last_status = self.changes.status;
            self.changes.broken_code = 0;
            self.changes.break_to = BreakTo::None;
            self.changes.break_required = false;
            // BrokenApptRequiredOnMove: a scheduled appointment sent to the unscheduled list is broken first.
            if self.changes.status == ApptStatus::UnschedList {
                match session.break_required_choices(&self.edit.appt) {
                    Ok(Some((missed_ok, cancelled_ok))) => {
                        // Answered or not, Save breaks it (AppointmentL.BreakApptHelper); only an answer sends it on.
                        self.changes.break_required = true;
                        self.changes.break_to = BreakTo::ApptBook;
                        self.breaking = Some(BreakDialog { missed_ok, cancelled_ok, missed: None, required: true });
                    }
                    Ok(None) => {}
                    Err(e) => result = Err(e.to_string()),
                }
            }
            // comboStatus_SelectionChangeCommitted: Broken opens FormApptBreak when a broken procedure is charted.
            if self.changes.status == ApptStatus::Broken && self.edit.appt.apt_status != ApptStatus::Broken {
                match session.break_choices(&self.edit.appt) {
                    Ok(Some((missed_ok, cancelled_ok))) => {
                        let missed = if !missed_ok && cancelled_ok { Some(false) } else { None };
                        self.breaking = Some(BreakDialog { missed_ok, cancelled_ok, missed, required: false });
                    }
                    Ok(None) => {}
                    Err(e) => result = Err(e.to_string()),
                }
            }
        }
        if closed.is_none() {
            let (c, r) = self.show_break(ctx, session);
            closed = c;
            if r.is_err() {
                result = r;
            }
        }
        self.show_audit(ctx);
        if closed.is_none() {
            let (c, r) = self.show_question(ctx, session);
            closed = c;
            if r.is_err() {
                result = r;
            }
        }
        (closed, result)
    }

    /// The panel of fields (panel1), at its original positions.
    fn fields_panel(&mut self, ui: &mut Ui, o: egui::Pos2, session: &mut Session) {
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(o + vec2(x, y), vec2(w, h));
        let label = |ui: &mut Ui, x: f32, y: f32, w: f32, text: &str| {
            ui.put(at(x, y, w, 16.0), egui::Label::new(RichText::new(text).small()).halign(egui::Align::Max));
        };
        let plans_pickable = self.plans_pickable();
        let e = &self.edit;
        let c = &mut self.changes;
        let pending_type = &mut self.pending_type;
        let enabled = e.can_edit;
        if !e.statuses.is_empty() {
            label(ui, 17.0, 6.0, 86.0, "Status");
            place(ui, at(105.0, 4.0, 126.0, 21.0), |ui| {
                ui.add_enabled_ui(enabled && e.status_enabled, |ui| {
                    let current = e.statuses.iter().find(|s| s.0 == c.status).map_or(c.status.name(), |s| s.1);
                    ComboBox::from_id_salt("ae_status").width(120.0).selected_text(current).show_ui(ui, |ui| {
                        for (s, name) in &e.statuses {
                            ui.selectable_value(&mut c.status, *s, *name);
                        }
                    });
                });
            });
        }
        place(ui, at(-3.0, 27.0, 121.0, 16.0), |ui| {
            ui.add_enabled(enabled, egui::Checkbox::new(&mut c.asap, "ASAP"));
        });
        label(ui, -3.0, 46.0, 106.0, "Unscheduled Status");
        def_combo(ui, at(105.0, 44.0, 126.0, 21.0), "ae_unsched", &e.unsched, &mut c.unsched_status, true, enabled);
        label(ui, -3.0, 67.0, 106.0, "Confirmed");
        def_combo(ui, at(105.0, 65.0, 126.0, 21.0), "ae_confirmed", &e.confirmed, &mut c.confirmed, false, enabled && e.can_confirm);
        place(ui, at(-3.0, 88.0, 121.0, 16.0), |ui| {
            ui.add_enabled(enabled, egui::Checkbox::new(&mut c.is_new_patient, "New Patient"));
        });
        label(ui, -3.0, 128.0, 106.0, "Provider");
        prov_combo(ui, at(105.0, 126.0, 106.0, 21.0), "ae_prov", e, &mut c.prov_num, false, enabled);
        let pick_dent = small_button_on(ui, at(213.0, 127.0, 18.0, 20.0), "...", enabled).clicked();
        label(ui, -3.0, 149.0, 106.0, "Hygienist");
        prov_combo(ui, at(105.0, 147.0, 106.0, 21.0), "ae_hyg", e, &mut c.prov_hyg, true, enabled);
        let pick_hyg = small_button_on(ui, at(213.0, 148.0, 18.0, 20.0), "...", enabled).clicked();
        place(ui, at(-3.0, 170.0, 121.0, 16.0), |ui| {
            ui.add_enabled(enabled, egui::Checkbox::new(&mut c.is_hygiene, "Is Hygiene"));
        });
        ui.put(at(119.0, 170.0, 113.0, 16.0), egui::Label::new(RichText::new("(use hyg color)").small()));
        label(ui, -3.0, 189.0, 106.0, "Assistant");
        place(ui, at(105.0, 187.0, 126.0, 21.0), |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                let current = e.employees.iter().find(|x| x.employee_num == c.assistant).map_or("none".to_string(), |x| x.f_name.clone());
                ComboBox::from_id_salt("ae_assistant").width(120.0).selected_text(current).show_ui(ui, |ui| {
                    ui.selectable_value(&mut c.assistant, 0, "none");
                    for x in &e.employees {
                        ui.selectable_value(&mut c.assistant, x.employee_num, &x.f_name);
                    }
                });
            });
        });
        place(ui, at(-3.0, 210.0, 121.0, 16.0), |ui| {
            ui.add_enabled(enabled, egui::Checkbox::new(&mut c.time_locked, "Time Locked"));
        });
        label(ui, -3.0, 229.0, 106.0, "Color");
        // butColor opens a colour picker (colorDialog); butColorClear ("none") sets Color.FromArgb(0).
        let swatch = at(105.0, 227.0, 21.0, 19.0);
        let argb = c.color_override as u32;
        let mut col = if c.color_override == 0 { Color32::from_gray(240) } else { Color32::from_rgb((argb >> 16) as u8, (argb >> 8) as u8, argb as u8) };
        place(ui, swatch, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                if ui.color_edit_button_srgba(&mut col).changed() {
                    c.color_override = (0xFF00_0000u32 | (col.r() as u32) << 16 | (col.g() as u32) << 8 | col.b() as u32) as i32;
                }
            });
        });
        if c.color_override == 0 {
            ui.painter().rect_stroke(swatch, 2.0, Stroke::new(1.0, Color32::GRAY), StrokeKind::Inside);
        }
        if small_button(ui, at(128.0, 226.0, 39.0, 20.0), "none").clicked() && enabled {
            c.color_override = 0;
        }
        label(ui, -3.0, 250.0, 106.0, "Appointment Type");
        place(ui, at(105.0, 248.0, 126.0, 21.0), |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                let current = e.appt_types.iter().find(|t| t.appointment_type_num == c.appt_type).map_or("none".to_string(), |t| t.appointment_type_name.clone());
                let mut chosen = c.appt_type;
                ComboBox::from_id_salt("ae_type").width(120.0).selected_text(current).show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, 0, "none");
                    for t in &e.appt_types {
                        ui.selectable_value(&mut chosen, t.appointment_type_num, &t.appointment_type_name);
                    }
                });
                // AptTypeHelper runs after the panel (its question may keep the type as it was).
                if chosen != c.appt_type {
                    *pending_type = Some(chosen);
                }
            });
        });
        for (y, text, field) in [
            (271.0, "Time Ask To Arrive", &mut c.time_asked_to_arrive),
            (291.0, "Time Arrived", &mut c.time_arrived),
            (311.0, "Time Seated", &mut c.time_seated),
            (331.0, "Time Dismissed", &mut c.time_dismissed),
        ] {
            label(ui, -3.0, y + 2.0, 106.0, text);
            ui.put(at(105.0, y, 126.0, 20.0), TextEdit::singleline(field).interactive(enabled));
        }
        let lab = small_button_on(ui, at(6.0, 354.0, 46.0, 20.0), "Lab", true).clicked();
        ui.put(at(54.0, 354.0, 177.0, 34.0), TextEdit::multiline(&mut e.lab.clone()).interactive(false));
        label(ui, -3.0, 392.0, 55.0, "InsPlan 1");
        ui.put(at(54.0, 390.0, 158.0, 20.0), TextEdit::singleline(&mut e.ins_plan1.clone()).interactive(false));
        let plan1 = small_button_on(ui, at(213.0, 390.0, 18.0, 20.0), "...", plans_pickable).clicked();
        label(ui, -3.0, 413.0, 55.0, "InsPlan 2");
        ui.put(at(54.0, 411.0, 158.0, 20.0), TextEdit::singleline(&mut e.ins_plan2.clone()).interactive(false));
        let plan2 = small_button_on(ui, at(213.0, 411.0, 18.0, 20.0), "...", plans_pickable).clicked();
        if !e.hide_dental_schools {
            small_button_on(ui, at(6.0, 432.0, 46.0, 20.0), "Req", false).on_disabled_hover_text(NOT_BUILT);
        }
        if e.show_ehr {
            small_button_on(ui, at(6.0, 484.0, 46.0, 20.0), "Obs", false).on_disabled_hover_text(NOT_BUILT);
        }
        if pick_dent {
            self.pick_provider(false);
        }
        if pick_hyg {
            self.pick_provider(true);
        }
        let r = if lab {
            self.open_lab(session)
        } else if plan1 {
            self.pick_plan(session, false)
        } else if plan2 {
            self.pick_plan(session, true)
        } else {
            Ok(())
        };
        if let Err(e) = r {
            self.info = Some(e);
        }
    }

    /// The appointment's length and provider time (ContrApptProvSlider): column 1 the provider, column 2 the secondary
    /// provider. A click on a row switches it between provider time (X) and assistant time (/); dragging the bottom edge
    /// changes the length.
    fn time_bar(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter_at(area);
        p.text(area.min + vec2(6.0, 3.0), Align2::LEFT_TOP, "1", FontId::proportional(10.0), Color32::DARK_GRAY);
        p.text(area.min + vec2(18.0, 3.0), Align2::LEFT_TOP, "2", FontId::proportional(10.0), Color32::DARK_GRAY);
        let step = (self.edit.increment / 5).max(1) as usize;
        let row = 14.0;
        let top = area.top() + 16.0;
        let rows = self.changes.pattern.len().div_ceil(step);
        let prov = self.edit.providers.iter().find(|x| x.prov_num == if self.changes.is_hygiene && self.changes.prov_hyg != 0 { self.changes.prov_hyg } else { self.changes.prov_num });
        let color = prov.and_then(|x| cd_core::schedule::rgb(x.prov_color)).map_or(Color32::WHITE, rgb);
        let chars: Vec<char> = self.changes.pattern.chars().collect();
        for r in 0..rows {
            let cell = Rect::from_min_size(pos2(area.left() + 4.0, top + r as f32 * row), vec2(12.0, row));
            let x = chars.get(r * step) == Some(&'X');
            p.rect(cell, 0.0, if x { color } else { Color32::WHITE }, Stroke::new(1.0, Color32::GRAY), StrokeKind::Inside);
            let second = Rect::from_min_size(pos2(area.left() + 17.0, top + r as f32 * row), vec2(12.0, row));
            let sec: Vec<char> = self.edit.appt.pattern_secondary.chars().collect();
            let x2 = sec.get(r * step) == Some(&'X');
            p.rect(second, 0.0, if x2 { color } else { Color32::WHITE }, Stroke::new(1.0, Color32::from_gray(200)), StrokeKind::Inside);
            let response = ui.interact(cell, ui.scope_id().with(("ae_slot", r)), Sense::click());
            if response.clicked() && self.edit.can_edit {
                let mut v: Vec<char> = self.changes.pattern.chars().collect();
                let c = if x { '/' } else { 'X' };
                for k in r * step..((r + 1) * step).min(v.len()) {
                    v[k] = c;
                }
                self.changes.pattern = v.into_iter().collect();
            }
        }
        // The handle under the last row.
        let handle = Rect::from_min_size(pos2(area.left() + 2.0, top + rows as f32 * row), vec2(28.0, 8.0));
        p.rect_filled(handle, 2.0, Color32::from_gray(150));
        let drag = ui.interact(handle.expand(3.0), ui.scope_id().with("ae_len"), Sense::drag());
        if drag.dragged() && self.edit.can_edit {
            if let Some(pos) = drag.interact_pointer_pos() {
                let wanted = (((pos.y - top) / row).round().max(1.0) as usize).min(((area.bottom() - top) / row) as usize);
                let mut v: Vec<char> = self.changes.pattern.chars().collect();
                let len = wanted * step;
                while v.len() < len {
                    v.push('/');
                }
                v.truncate(len);
                self.changes.pattern = v.into_iter().collect();
            }
        }
        let minutes = self.changes.pattern.len() * 5;
        p.text(handle.left_bottom() + vec2(0.0, 4.0), Align2::LEFT_TOP, format!("{}:{:02}", minutes / 60, minutes % 60), FontId::proportional(10.0), Color32::DARK_GRAY);
    }

    fn show_audit(&mut self, ctx: &egui::Context) {
        let Some(rows) = &self.audit else { return };
        let mut grid = Grid::new("Audit Trail", &[("Date Time", 140.0), ("User", 90.0), ("Permission", 160.0), ("Log Text", 400.0)]);
        for l in rows {
            grid.add(cd_core::grid::cells([l.log_date_time.format("%-m/%-d/%Y %-I:%M %p").to_string(), l.user_num.to_string(), l.perm_type.name().to_string(), l.log_text.clone()]));
        }
        let modal = egui::Modal::new(egui::Id::unique("appt_audit")).show(ctx, |ui| {
            ui.set_width(820.0);
            ui.allocate_ui(vec2(820.0, 360.0), |ui| {
                widgets::grid(ui, "ae_audit", &grid, None);
            });
            ui.button("Close").clicked()
        });
        if modal.inner || modal.should_close() {
            self.audit = None;
        }
    }
}

fn is_appt_perm(p: EnumPermType) -> bool {
    matches!(p.name(), "AppointmentCreate" | "AppointmentEdit" | "AppointmentMove" | "AppointmentCompleteEdit" | "AppointmentCompleteDelete" | "AppointmentDelete" | "ApptConfirmStatusEdit")
}

/// A button sized as the original's, with the little padding its small size allows.
fn small_button(ui: &mut Ui, rect: Rect, text: &str) -> egui::Response {
    small_button_on(ui, rect, text, true)
}

/// A small button that may be greyed (the ones not built yet).
fn small_button_on(ui: &mut Ui, rect: Rect, text: &str, enabled: bool) -> egui::Response {
    let mut response = None;
    place(ui, rect, |ui| {
        ui.spacing_mut().button_padding = vec2(1.0, 0.0);
        response = Some(ui.add_enabled_ui(enabled, |ui| ui.add_sized(rect.size(), Button::new(RichText::new(text).size(11.0)))).inner);
    });
    response.unwrap()
}

/// Puts any content in a rectangle of the window.
fn place(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(rect.expand(2.0));
        add(ui);
    });
}

fn def_combo(ui: &mut Ui, rect: Rect, id: &str, defs: &[cd_model::Def], value: &mut i64, with_none: bool, enabled: bool) {
    place(ui, rect, |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            let current = defs.iter().find(|d| d.def_num == *value).map_or(if with_none { "none".to_string() } else { String::new() }, |d| d.item_name.clone());
            ComboBox::from_id_salt(id).width(rect.width() - 6.0).selected_text(current).show_ui(ui, |ui| {
                if with_none {
                    ui.selectable_value(value, 0, "none");
                }
                for d in defs {
                    ui.selectable_value(value, d.def_num, &d.item_name);
                }
            });
        });
    });
}

fn prov_combo(ui: &mut Ui, rect: Rect, id: &str, e: &ApptEdit, value: &mut i64, with_none: bool, enabled: bool) {
    place(ui, rect, |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            let current = e.providers.iter().find(|p| p.prov_num == *value).map_or(if with_none { "none".to_string() } else { String::new() }, |p| p.abbr.clone());
            ComboBox::from_id_salt(id).width(rect.width() - 6.0).selected_text(current).show_ui(ui, |ui| {
                if with_none {
                    ui.selectable_value(value, 0, "none");
                }
                for p in &e.providers {
                    ui.selectable_value(value, p.prov_num, &p.abbr);
                }
            });
        });
    });
}

#[allow(dead_code)]
const _: ApptStatus = ApptStatus::Scheduled;
