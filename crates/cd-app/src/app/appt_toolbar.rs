//! The Appointments module's toolbar (ControlAppt.LayoutToolBar) and the questions its buttons ask: Unsched, Break,
//! Complete and Delete on the appointment selected in the book, and Pat Appts.
use super::appt_break::{BreakFlow, ProcBrokenForm};
use super::shell::Main;
use super::Outcome;
use cd_core::appt_break::BreakTo;
use cd_core::appt_toolbar::BookBreak;
use cd_core::Session;
use eframe::egui::{self, vec2, Button, Id, RichText};


/// A message box one of the buttons shows, and what each answer leads to.
pub(super) struct BookQuestion {
    pub text: String,
    /// "OK"/"Cancel" or "Yes"/"No", as 24.3's box has them.
    pub ok_cancel: bool,
    pub yes: BookAction,
    pub no: BookAction,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum BookAction {
    Nothing,
    Unsched(i64),
    /// Break with nothing charted ("Break appointment?").
    BreakPlain(i64),
    /// The delete was confirmed (or not asked): next, the note question when there is a note.
    DeleteConfirmed(i64),
    Delete(i64, bool),
    /// Complete, with DoRemoveCompletedProcs' answer (true: completed procedures take the appointment's provider).
    Complete(i64, bool),
}

/// FormApptBreak ("Broken Appt Options") opened from the toolbar.
pub(super) struct BookBreakDialog {
    pub apt_num: i64,
    pub missed_ok: bool,
    pub cancelled_ok: bool,
    pub missed: Option<bool>,
    pub error: Option<String>,
    /// FrmApptBreakRequired (BrokenApptRequiredOnMove, DoApptBreakRequired) instead of FormApptBreak, and what follows
    /// the break.
    pub required: Option<RequiredThen>,
}

/// What DoApptBreakRequired leads to once the appointment is broken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum RequiredThen {
    Unsched,
    Pinboard,
    Delete,
    /// A drag to another day (MoveAppointment): the move goes on after the break.
    Move,
}

impl Main {
    /// Whether the selected appointment is on the book shown (UpdateToolbarButtons).
    fn selected_on_book(&self) -> bool {
        let n = self.schedule.selected_apt;
        n > 0 && self.schedule.day.as_ref().is_some_and(|d| d.blocks.iter().any(|b| b.apt_num == n))
    }

    pub(super) fn show_appt_toolbar(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        let on = self.selected_on_book();
        let mut clicked = None;
        ui.horizontal(|ui| {
            if ui.add(Button::new("Print").small()).on_hover_text("Print Appointments").clicked() {
                clicked = Some("Print");
            }
            if ui.add(Button::new("Lists").small()).on_hover_text("Appointment Lists").clicked() {
                clicked = Some("Lists");
            }
            ui.separator();
            if ui.add_enabled(self.patient.is_some(), Button::new("Pat Appts").small()).on_hover_text("Patient Appointments").clicked() {
                clicked = Some("PatAppts");
            }
            if ui.add(Button::new("Make Appt").small()).on_hover_text("Make Appointment").clicked() {
                clicked = Some("Make");
            }
            if ui.add(Button::new("Make Recall").small()).on_hover_text("Make Recall").clicked() {
                clicked = Some("Recall");
            }
            ui.separator();
            for (name, tip) in [("Unsched", "Send to Unscheduled List"), ("Break", "Break Appointment"), ("Complete", ""), ("Delete", "")] {
                let r = ui.add_enabled(on, Button::new(name).small());
                let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
                if r.clicked() {
                    clicked = Some(name);
                }
            }
        });
        let Some(name) = clicked else { return Ok(()) };
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let apt = self.schedule.selected_apt;
        match name {
            "Print" => self.appt_print_open(),
            "Lists" => {
                self.appt_lists_open();
                Ok(())
            }
            "PatAppts" => {
                let Some(p) = &self.patient else { return Ok(()) };
                let form = super::appts_other::OthersForm::open(&mut self.session, p.pat_num, None).map_err(|e| e.to_string())?;
                self.others = Some(Box::new(form));
                Ok(())
            }
            "Make" => {
                // butMakeAppt_Click.
                let Some(p) = self.patient.clone() else { return Err("Please select a patient first.".into()) };
                self.session.require(cd_model::EnumPermType::AppointmentCreate).map_err(|e| e.to_string())?;
                if !self.session.db.select::<cd_model::PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (p.pat_num, cd_model::PatRestrict::ApptSchedule.0)).map_err(|e| e.to_string())?.is_empty() {
                    return Err("Not allowed due to patient restriction\r\nAppointment Scheduling".into());
                }
                if matches!(p.pat_status, cd_model::PatientStatus::Archived | cd_model::PatientStatus::Deceased) {
                    return Err(format!("Appointments cannot be scheduled for {} patients.", p.pat_status.name().to_lowercase()));
                }
                if self.session.has_outstanding_appts(p.pat_num).map_err(|e| e.to_string())? {
                    let form = super::appts_other::OthersForm::open(&mut self.session, p.pat_num, None).map_err(|e| e.to_string())?;
                    self.others = Some(Box::new(form));
                    return Ok(());
                }
                self.make_appointment(p.pat_num, 0, cd_model::table::MIN_DATETIME)
            }
            "Recall" => {
                // butMakeRecall_Click.
                let Some(p) = self.patient.clone() else { return Err("Please select a patient first.".into()) };
                match self.session.make_recall(p.pat_num).map_err(|e| e.0)? {
                    cd_core::appt_lists2::MakeRecall::Others => {
                        let form = super::appts_other::OthersForm::open(&mut self.session, p.pat_num, None).map_err(|e| e.to_string())?;
                        self.others = Some(Box::new(form));
                    }
                    cd_core::appt_lists2::MakeRecall::Made(made) => {
                        for n in &made.apt_nums {
                            self.add_to_pinboard(*n)?;
                        }
                        if let Some(d) = made.date {
                            self.schedule.date = d;
                        }
                        self.after_change()?;
                    }
                }
                Ok(())
            }
            "Unsched" => {
                let recall = self.session.book_unsched_check(apt).map_err(|e| e.to_string())?;
                self.book_question = Some(if recall {
                    BookQuestion { text: "Recall appointments cannot be sent to the Unscheduled List.\r\nDelete appointment instead?".into(), ok_cancel: false, yes: BookAction::DeleteConfirmed(apt), no: BookAction::Nothing }
                } else {
                    BookQuestion { text: "Send Appointment to Unscheduled List?".into(), ok_cancel: true, yes: BookAction::Unsched(apt), no: BookAction::Nothing }
                });
                Ok(())
            }
            "Break" => {
                match self.session.book_break_start(apt).map_err(|e| e.to_string())? {
                    BookBreak::Confirm => self.book_question = Some(BookQuestion { text: "Break appointment?".into(), ok_cancel: true, yes: BookAction::BreakPlain(apt), no: BookAction::Nothing }),
                    BookBreak::Options { missed_ok, cancelled_ok } => {
                        let missed = if !missed_ok && cancelled_ok { Some(false) } else { None };
                        self.book_break = Some(BookBreakDialog { apt_num: apt, missed_ok, cancelled_ok, missed, error: None, required: None });
                    }
                }
                Ok(())
            }
            "Complete" => self.book_complete_start(apt),
            "Delete" => {
                let a = self.session.book_delete_check(apt).map_err(|e| e.to_string())?;
                let note = matches!(a.apt_status, cd_model::ApptStatus::PtNote | cd_model::ApptStatus::PtNoteCompleted);
                let text = if note { "Delete Patient Note?" } else { "Delete Appointment?" };
                self.book_question = Some(BookQuestion { text: text.into(), ok_cancel: true, yes: BookAction::DeleteConfirmed(apt), no: BookAction::Nothing });
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The toolbar's message boxes and FormApptBreak.
    pub(super) fn show_book_dialogs(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if let Some(q) = &self.book_question {
            let mut answer = None;
            egui::Modal::new(Id::unique("book_question")).show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(q.text.replace("\r\n", "\n"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let (y, n) = if q.ok_cancel { ("OK", "Cancel") } else { ("Yes", "No") };
                    if ui.add(Button::new(y).min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(q.yes);
                    }
                    if ui.add(Button::new(n).min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(q.no);
                    }
                });
            });
            let Some(action) = answer else { return Ok(()) };
            self.book_question = None;
            return self.book_act(action);
        }
        if self.book_break.is_some() {
            return self.show_book_break(ctx);
        }
        Ok(())
    }

    fn book_act(&mut self, action: BookAction) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match action {
            BookAction::Nothing => Ok(()),
            BookAction::Unsched(apt) => {
                if self.ask_break_required(apt, RequiredThen::Unsched)? {
                    return Ok(());
                }
                self.session.book_unsched(apt).map_err(|e| e.to_string())?;
                self.after_change()
            }
            BookAction::BreakPlain(apt) => self.book_break_now(apt, None, BreakTo::None),
            BookAction::DeleteConfirmed(apt) => {
                let a = self.session.book_delete_check(apt).map_err(|e| e.to_string())?;
                if a.note.is_empty() {
                    return self.book_act(BookAction::Delete(apt, false));
                }
                let text = Session::delete_note_question(&a.note, a.apt_status);
                self.book_question = Some(BookQuestion { text, ok_cancel: false, yes: BookAction::Delete(apt, true), no: BookAction::Delete(apt, false) });
                Ok(())
            }
            BookAction::Complete(apt, change) => {
                self.session.book_complete_answered(apt, change).map_err(|e| e.to_string())?;
                self.after_change()
            }
            BookAction::Delete(apt, keep) => {
                // 24.3 writes the delete's commlog and entry, then asks for the required break.
                let a = self.session.book_delete_notes(apt, keep).map_err(|e| e.to_string())?;
                if self.session.break_required_choices(&a).map_err(|e| e.to_string())?.is_some() {
                    self.ask_break_required(apt, RequiredThen::Delete)?;
                    return Ok(());
                }
                self.session.book_delete_remove(apt).map_err(|e| e.to_string())?;
                self.schedule.selected_apt = 0;
                self.after_change()
            }
        }
    }

    /// Complete: ProcedureL.DoRemoveCompletedProcs first (its message or Yes/No about completed procedures whose provider
    /// differs from the appointment's), then the completion.
    fn book_complete_start(&mut self, apt: i64) -> Outcome<()> {
        use cd_core::appt_toolbar::CompleteProvs;
        match self.session.book_complete_provs(apt).map_err(|e| e.to_string())? {
            CompleteProvs::Keep => self.book_act(BookAction::Complete(apt, false)),
            CompleteProvs::Info(msg) => {
                self.book_act(BookAction::Complete(apt, false))?;
                Err(msg)
            }
            CompleteProvs::Ask(text) => {
                self.book_question = Some(BookQuestion { text, ok_cancel: false, yes: BookAction::Complete(apt, true), no: BookAction::Complete(apt, false) });
                Ok(())
            }
        }
    }

    /// DoApptBreakRequired: with BrokenApptRequiredOnMove and a scheduled appointment, FrmApptBreakRequired opens and
    /// true is returned (the rest follows the break).
    fn ask_break_required(&mut self, apt: i64, then: RequiredThen) -> Outcome<bool> {
        let Some(a) = self.session.db.select_one::<cd_model::Appointment>(apt).map_err(|e| e.to_string())? else { return Ok(false) };
        let Some((missed_ok, cancelled_ok)) = self.session.break_required_choices(&a).map_err(|e| e.to_string())? else { return Ok(false) };
        self.book_break = Some(BookBreakDialog { apt_num: apt, missed_ok, cancelled_ok, missed: None, error: None, required: Some(then) });
        Ok(true)
    }

    /// FrmApptBreakRequired: Missed or Cancelled (as BrokenApptProcedure allows), then BreakApptHelper and what follows;
    /// closing it stops there.
    fn show_book_break_required(&mut self, ctx: &egui::Context, then: RequiredThen) -> Outcome<()> {
        let Some(d) = &self.book_break else { return Ok(()) };
        let (apt, missed_ok, cancelled_ok) = (d.apt_num, d.missed_ok, d.cancelled_ok);
        let (mut pick, mut close) = (None, false);
        egui::Modal::new(Id::unique("book_break_required")).show(ctx, |ui| {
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
        if close {
            self.book_break = None;
            if then == RequiredThen::Move {
                // Closing FrmApptBreakRequired ends the move, with nothing written.
                self.move_flow = None;
                return Ok(());
            }
            if then == RequiredThen::Delete {
                // The entry and commlog are written already, as in 24.3; the appointment stays.
                return self.after_change();
            }
            return Ok(());
        }
        let Some(missed) = pick else { return Ok(()) };
        self.book_break = None;
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let num = self.session.break_required_code(missed).map_err(|e| e.to_string())?;
        let code = if num == 0 { None } else { self.session.db.select_one::<cd_model::ProcedureCode>(num).map_err(|e| e.to_string())? };
        if then == RequiredThen::Move {
            // BreakApptHelper on the appointment as the move holds it (its new time and operatory), then its windows.
            let Some(f) = &self.move_flow else { return Ok(()) };
            let (op, at) = (f.op_num, f.at);
            let (appt, proc) = self.session.book_break_moved(apt, op, at, code.as_ref()).map_err(|e| e.to_string())?;
            let proc = match proc {
                Some(p) => Some(ProcBrokenForm::new(self.session.proc_broken_view(p).map_err(|e| e.to_string())?)),
                None => None,
            };
            self.break_flow = Some(BreakFlow { apt_num: apt, pat_num: appt.pat_num, to: BreakTo::ApptBook, previous: appt.date_t_stamp, proc, broken_proc: 0, commlog_done: false, adjust_offered: false, adjust_done: false, from_book: Some(appt), then_delete: false });
            return Ok(());
        }
        let to = match then {
            RequiredThen::Unsched => BreakTo::Unsched,
            RequiredThen::Pinboard => BreakTo::Pinboard,
            RequiredThen::Delete => BreakTo::None,
            RequiredThen::Move => BreakTo::ApptBook,
        };
        self.book_break_now(apt, code, to)?;
        if then == RequiredThen::Delete {
            if let Some(f) = &mut self.break_flow {
                f.then_delete = true;
            }
        }
        Ok(())
    }

    /// BreakApptHelper: the status and the charted procedure now, then FormProcBroken, the commlog and the choice.
    fn book_break_now(&mut self, apt: i64, code: Option<cd_model::ProcedureCode>, to: BreakTo) -> Outcome<()> {
        let (appt, proc) = self.session.book_break(apt, code.as_ref(), to).map_err(|e| e.to_string())?;
        let proc = match proc {
            Some(p) => Some(ProcBrokenForm::new(self.session.proc_broken_view(p).map_err(|e| e.to_string())?)),
            None => None,
        };
        self.break_flow = Some(BreakFlow { apt_num: apt, pat_num: appt.pat_num, to, previous: appt.date_t_stamp, proc, broken_proc: 0, commlog_done: false, adjust_offered: false, adjust_done: false, from_book: Some(appt), then_delete: false });
        Ok(())
    }

    fn show_book_break(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if let Some(then) = self.book_break.as_ref().and_then(|d| d.required) {
            return self.show_book_break_required(ctx, then);
        }
        let Some(d) = &mut self.book_break else { return Ok(()) };
        let mut choice: Option<BreakTo> = None;
        let mut cancel = false;
        egui::Modal::new(Id::unique("book_break")).show(ctx, |ui| {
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
            if let Some(e) = &d.error {
                ui.colored_label(egui::Color32::DARK_RED, e);
            }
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
            self.book_break = None;
            return Ok(());
        }
        let Some(to) = choice else { return Ok(()) };
        let Some(missed) = d.missed else {
            d.error = Some("Please select a broken procedure type.".into());
            return Ok(());
        };
        let apt = d.apt_num;
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        if to == BreakTo::Unsched && self.session.book_break_recall_refused(apt).map_err(|e| e.to_string())? {
            // "Delete appointment instead?": Yes deletes without asking again.
            self.book_break = None;
            self.book_question = Some(BookQuestion { text: "Recall appointments cannot be sent to the Unscheduled List.\r\nDelete appointment instead?".into(), ok_cancel: false, yes: BookAction::DeleteConfirmed(apt), no: BookAction::Nothing });
            return Ok(());
        }
        let code = self.session.break_code(missed).map_err(|e| e.to_string())?;
        self.book_break = None;
        self.book_break_now(apt, Some(code), to)
    }
}

/// A drag-and-drop move waiting on its questions (MoveAppointment's message boxes).
pub(super) struct MoveFlow {
    pub apt_num: i64,
    pub op_num: i64,
    pub at: chrono::NaiveDateTime,
    pub answers: cd_core::appt_move::MoveAnswers,
    pub asking: Option<cd_core::appt_move::MoveQuestion>,
    /// Dropped from the pinboard rather than dragged on the book.
    pub from_pin: bool,
    /// Waiting on the required break (BrokenApptRequiredOnMove) before it goes on.
    pub breaking: bool,
}

impl Main {
    /// Runs the move until it asks something or finishes.
    pub(super) fn step_move(&mut self) -> Outcome<()> {
        let Some(f) = &mut self.move_flow else { return Ok(()) };
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let step = if f.from_pin { self.session.appt_from_pinboard(f.apt_num, f.op_num, f.at, &f.answers) } else { self.session.appt_move(f.apt_num, f.op_num, f.at, &f.answers) };
        match step {
            Ok(cd_core::appt_move::MoveStep::Ask(q)) => {
                f.asking = Some(q);
                Ok(())
            }
            Ok(cd_core::appt_move::MoveStep::Done) => {
                let (apt, from_pin) = (f.apt_num, f.from_pin);
                self.move_flow = None;
                if from_pin {
                    // pinBoard.ClearAt: off the pinboard once it is on the book.
                    self.schedule.pinboard.retain(|p| p.apt_num != apt);
                    self.schedule.pin_selected = self.schedule.pinboard.len().checked_sub(1);
                    self.schedule.selected_apt = apt;
                }
                self.after_change()
            }
            Ok(cd_core::appt_move::MoveStep::Stopped) => {
                self.move_flow = None;
                Ok(())
            }
            Ok(cd_core::appt_move::MoveStep::BreakFirst) => {
                // FrmApptBreakRequired; the move resumes when the break's windows are done.
                f.breaking = true;
                let apt = f.apt_num;
                if !self.ask_break_required(apt, RequiredThen::Move)? {
                    self.move_flow = None;
                }
                Ok(())
            }
            Ok(cd_core::appt_move::MoveStep::OpenNew(num)) => {
                // Some procedures were on another appointment: the message, then Edit Appointment on the new one as new
                // (Cancel deletes it; OK goes on with the rest of the drop).
                let pinned = f.apt_num;
                self.move_flow = None;
                self.info = Some(cd_core::appt_move::PLANNED_ALREADY_ATTACHED.into());
                let mut form = super::appt_edit::ApptEditForm::open(&mut self.session, num).map_err(|e| e.to_string())?;
                form.saved_new = Some(num);
                self.appt_edit = Some(Box::new(form));
                self.planned_after = Some((num, pinned));
                self.after_change()
            }
            Err(e) => {
                self.move_flow = None;
                self.schedule.day = None;
                Err(e.0)
            }
        }
    }

    pub(super) fn show_move_flow(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(f) = &mut self.move_flow else { return Ok(()) };
        let Some(q) = f.asking.clone() else { return Ok(()) };
        let mut answer = None;
        egui::Modal::new(Id::unique("move_question")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(q.text().replace("\r\n", "\n"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if q.is_info() {
                    if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                } else {
                    let (y, n) = if q.is_ok_cancel() { ("OK", "Cancel") } else { ("Yes", "No") };
                    if ui.add(Button::new(y).min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                    if ui.add(Button::new(n).min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(false);
                    }
                }
            });
        });
        let Some(yes) = answer else { return Ok(()) };
        f.answers.answer(&q, yes);
        f.asking = None;
        self.step_move()
    }
}

impl Main {
    /// Puts an appointment on the pinboard (SendToPinboard), once.
    pub(super) fn add_to_pinboard(&mut self, apt_num: i64) -> Outcome<()> {
        if self.schedule.pinboard.iter().any(|p| p.apt_num == apt_num) {
            return Ok(());
        }
        if let Some(item) = self.session.pin_item(apt_num).map_err(|e| e.to_string())? {
            let pat = item.pat_num;
            self.schedule.pinboard.push(item);
            self.schedule.pin_selected = Some(self.schedule.pinboard.len() - 1);
            self.select_patient_num(pat)?;
        }
        Ok(())
    }

    /// Clear (butClearPin_Click).
    pub(super) fn clear_pin(&mut self) -> Outcome<()> {
        if self.schedule.pinboard.is_empty() {
            return Err("There are no appointments on the pinboard to clear.".into());
        }
        let idx = if self.schedule.pinboard.len() == 1 {
            0
        } else {
            match self.schedule.pin_selected {
                Some(i) if i < self.schedule.pinboard.len() => i,
                _ => return Err("Please select an appointment first.".into()),
            }
        };
        let item = self.schedule.pinboard.remove(idx);
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        self.session.clear_from_pinboard(item.apt_num).map_err(|e| e.to_string())?;
        self.schedule.pin_selected = self.schedule.pinboard.len().checked_sub(1);
        self.after_change()
    }

    /// The appointment right-click menu.
    pub(super) fn menu_action(&mut self, apt_num: i64, action: super::appts::MenuAction) -> Outcome<()> {
        use super::appts::MenuAction as M;
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match action {
            M::CopyToPinboard => {
                self.session.check_copy_to_pinboard(apt_num).map_err(|e| e.to_string())?;
                // SendToPinboardDataRow: DoApptBreakRequired first.
                if self.ask_break_required(apt_num, RequiredThen::Pinboard)? {
                    return Ok(());
                }
                self.add_to_pinboard(apt_num)
            }
            M::Unsched => {
                let recall = self.session.book_unsched_check(apt_num).map_err(|e| e.to_string())?;
                self.book_question = Some(if recall {
                    BookQuestion { text: "Recall appointments cannot be sent to the Unscheduled List.\r\nDelete appointment instead?".into(), ok_cancel: false, yes: BookAction::DeleteConfirmed(apt_num), no: BookAction::Nothing }
                } else {
                    BookQuestion { text: "Send Appointment to Unscheduled List?".into(), ok_cancel: true, yes: BookAction::Unsched(apt_num), no: BookAction::Nothing }
                });
                Ok(())
            }
            M::Break => {
                match self.session.book_break_start(apt_num).map_err(|e| e.to_string())? {
                    BookBreak::Confirm => self.book_question = Some(BookQuestion { text: "Break appointment?".into(), ok_cancel: true, yes: BookAction::BreakPlain(apt_num), no: BookAction::Nothing }),
                    BookBreak::Options { missed_ok, cancelled_ok } => {
                        let missed = if !missed_ok && cancelled_ok { Some(false) } else { None };
                        self.book_break = Some(BookBreakDialog { apt_num, missed_ok, cancelled_ok, missed, error: None, required: None });
                    }
                }
                Ok(())
            }
            M::Complete => self.book_complete_start(apt_num),
            M::Delete => {
                let a = self.session.book_delete_check(apt_num).map_err(|e| e.to_string())?;
                let note = matches!(a.apt_status, cd_model::ApptStatus::PtNote | cd_model::ApptStatus::PtNoteCompleted);
                let text = if note { "Delete Patient Note?" } else { "Delete Appointment?" };
                self.book_question = Some(BookQuestion { text: text.into(), ok_cancel: true, yes: BookAction::DeleteConfirmed(apt_num), no: BookAction::Nothing });
                Ok(())
            }
            M::RoutingSlip => {
                // ControlAppt's Routing Slip: the first custom routing slip (or the internal one) for this appointment.
                if self.session.db.select_one::<cd_model::Appointment>(apt_num).map_err(|e| e.to_string())?.is_none() {
                    self.after_change()?;
                    return Err("Selected appointment no longer exists.".into());
                }
                let def = self.session.routing_slip_menu_def().map_err(|e| e.to_string())?;
                super::sheets_fill::print_routing_slips(&mut self.session, &[apt_num], def)
            }
            M::OrthoChart => {
                // ControlAppt's "Go To {first tab}": the patient's ortho chart.
                let Some(a) = self.session.db.select_one::<cd_model::Appointment>(apt_num).map_err(|e| e.to_string())? else { return Ok(()) };
                self.ortho_chart_open(a.pat_num, 0);
                Ok(())
            }
            M::PatAppts => {
                let Some(a) = self.session.db.select_one::<cd_model::Appointment>(apt_num).map_err(|e| e.to_string())? else { return Ok(()) };
                let form = super::appts_other::OthersForm::open(&mut self.session, a.pat_num, None).map_err(|e| e.to_string())?;
                self.others = Some(Box::new(form));
                Ok(())
            }
        }
    }
}
