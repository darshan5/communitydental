//! What follows breaking an appointment with a charted procedure: FormProcBroken ("Broken Appointment Procedure"), the
//! commlog when Setup asks for one, then the appointment sent on and the recalls synced.
use super::shell::Module;
use super::shell::{CommlogForm, Main};
use super::Outcome;
use super::widgets;
use cd_core::appt_break::{BreakTo, ProcBrokenView};
use cd_model::{CommItemMode, CommSentOrReceived};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

pub(super) struct BreakFlow {
    pub apt_num: i64,
    pub pat_num: i64,
    pub to: BreakTo,
    pub previous: chrono::NaiveDateTime,
    pub proc: Option<ProcBrokenForm>,
    /// The broken procedure FormProcBroken kept (0 when none was charted or Cancel removed it).
    pub broken_proc: i64,
    /// The commlog step has been offered (it opens over the module once).
    pub commlog_done: bool,
    /// The broken-appointment adjustment step has been offered, and its window closed.
    pub adjust_offered: bool,
    pub adjust_done: bool,
    /// Broken from the toolbar: the appointment as it was read, for the end of the break there.
    pub from_book: Option<cd_model::Appointment>,
    /// Broken because Delete required it (DoApptBreakRequired): the appointment is deleted at the end.
    pub then_delete: bool,
}

pub(super) struct ProcBrokenForm {
    pub view: ProcBrokenView,
    pub proc_date: String,
    pub amount: String,
    pub prov_num: i64,
    pub chart_note: String,
    pub account_note: String,
    pub error: Option<String>,
}

impl ProcBrokenForm {
    pub fn new(view: ProcBrokenView) -> ProcBrokenForm {
        ProcBrokenForm {
            proc_date: view.proc_date.clone(),
            amount: view.amount.clone(),
            prov_num: view.proc.prov_num,
            chart_note: view.note.replace("\r\n", "\n"),
            account_note: view.proc.billing_note.replace("\r\n", "\n"),
            error: None,
            view,
        }
    }
}

impl Main {
    pub(super) fn start_break_flow(&mut self, apt_num: i64, pat_num: i64, proc: Option<i64>, to: BreakTo, previous: chrono::NaiveDateTime) -> Outcome<()> {
        let proc = match proc {
            Some(p) => Some(ProcBrokenForm::new(self.session.proc_broken_view(p).map_err(|e| e.to_string())?)),
            None => None,
        };
        self.break_flow = Some(BreakFlow { apt_num, pat_num, to, previous, proc, broken_proc: 0, commlog_done: false, adjust_offered: false, adjust_done: false, from_book: None, then_delete: false });
        Ok(())
    }

    /// Each step in turn; the last finishes the break.
    pub(super) fn show_break_flow(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(flow) = &mut self.break_flow else { return Ok(()) };
        if let Some(form) = &mut flow.proc {
            let mut save = false;
            let mut cancel = false;
            egui::Modal::new(egui::Id::unique("proc_broken")).show(ctx, |ui| {
                ui.set_width(526.0);
                ui.label(RichText::new("Broken Appointment Procedure").strong());
                ui.add_space(4.0);
                egui::Grid::new("proc_broken_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Entry Date");
                    ui.add_enabled(false, TextEdit::singleline(&mut form.view.date_entry.clone()).desired_width(100.0));
                    ui.end_row();
                    ui.label("Procedure Date");
                    ui.add(TextEdit::singleline(&mut form.proc_date).desired_width(100.0));
                    ui.end_row();
                    ui.label("Amount");
                    ui.add(TextEdit::singleline(&mut form.amount).desired_width(100.0));
                    ui.end_row();
                    ui.label("Provider");
                    let name = form.view.providers.iter().find(|p| p.prov_num == form.prov_num).map_or(String::new(), |p| p.abbr.clone());
                    ComboBox::from_id_salt("proc_broken_prov").width(160.0).selected_text(name).show_ui(ui, |ui| {
                        for p in &form.view.providers {
                            ui.selectable_value(&mut form.prov_num, p.prov_num, &p.abbr);
                        }
                    });
                    ui.end_row();
                    ui.label("User");
                    ui.add_enabled(false, TextEdit::singleline(&mut form.view.user.clone()).desired_width(160.0));
                    ui.end_row();
                });
                ui.add_space(4.0);
                ui.label(format!("{} - {}", form.view.code.proc_code, form.view.code.descript));
                let l = ui.label("Procedure Notes");
                super::spell::note_qp(ui, &mut form.chart_note, super::note_box::NoteOpts::qp_auto(1), |t| t.desired_rows(6).desired_width(f32::INFINITY)).labelled_by(l.id);
                let l = ui.label("Account Notes");
                super::spell::note_qp(ui, &mut form.account_note, super::note_box::NoteOpts::qp(4), |t| t.desired_rows(4).desired_width(f32::INFINITY)).labelled_by(l.id);
                if let Some(e) = &form.error {
                    ui.colored_label(egui::Color32::DARK_RED, e);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    save = ui.add(Button::new(RichText::new("Save").strong()).fill(widgets::ACCENT.gamma_multiply(0.25)).min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
            if save {
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                let r = self.session.save_proc_broken(&form.view, &form.proc_date, &form.amount, &form.chart_note, &form.account_note, form.prov_num, true);
                match r {
                    Ok(()) => {
                        flow.broken_proc = form.view.proc.proc_num;
                        flow.proc = None;
                    }
                    Err(e) => form.error = Some(e.0),
                }
            } else if cancel {
                // Cancel on a new one takes the procedure away again.
                self.session.delete_proc_broken(form.view.proc.proc_num).map_err(|e| e.to_string())?;
                flow.proc = None;
            }
            return Ok(());
        }
        // BrokenApptAdjustment: FormAdjust for a new adjustment of the setup's type.
        if !flow.adjust_offered {
            flow.adjust_offered = true;
            if let Some(adj) = self.session.broken_adjustment(flow.apt_num).map_err(|e| e.to_string())? {
                let pat = adj.pat_num;
                let form = super::adjust::AdjustForm::open(&mut self.session, adj, true, pat).map_err(|e| e.to_string())?;
                self.adjust = Some(Box::new(form));
                return Ok(());
            }
            flow.adjust_done = true;
        }
        if !flow.adjust_done || self.adjust.is_some() {
            return Ok(());
        }
        if !flow.commlog_done {
            flow.commlog_done = true;
            if let Some((comm_type, note)) = self.session.broken_commlog(flow.apt_num).map_err(|e| e.to_string())? {
                let patient = self.session.db.select_one::<cd_model::Patient>(flow.pat_num).map_err(|e| e.to_string())?;
                let types = self.session.comm_types(false).unwrap_or_default();
                let comm_type = if comm_type > 0 { comm_type } else { self.session.default_comm_type().unwrap_or(0) };
                self.commlog = Some(CommlogForm { types, comm_type, mode: CommItemMode::None, sent: CommSentOrReceived::Neither, note, patient });
                return Ok(());
            }
        }
        if self.commlog.is_some() {
            return Ok(());
        }
        let flow = self.break_flow.take().expect("checked above");
        // BreakApptHelper's transfer from non-refundable prepayments, after the commlog and before the automation.
        if flow.broken_proc != 0 {
            let appt = match &flow.from_book {
                Some(a) => a.clone(),
                None => self.session.db.select_one::<cd_model::Appointment>(flow.apt_num).map_err(|e| e.to_string())?.unwrap_or_default(),
            };
            self.session.book_break_prepay_transfer(&appt, flow.broken_proc).map_err(|e| e.to_string())?;
        }
        match &flow.from_book {
            Some(appt) => {
                if let Some(msg) = self.session.book_break_finish(appt, flow.to).map_err(|e| e.to_string())? {
                    self.info = Some(msg);
                } else if flow.to == BreakTo::Pinboard {
                    let n = appt.apt_num;
                    self.add_to_pinboard(n)?;
                }
                if flow.then_delete {
                    self.session.book_delete_remove(appt.apt_num).map_err(|e| e.to_string())?;
                    self.schedule.selected_apt = 0;
                }
            }
            None => {
                self.session.finish_break(flow.apt_num, flow.to, flow.previous).map_err(|e| e.to_string())?;
                if flow.to == BreakTo::Pinboard {
                    // AppointmentL.CopyAptToPinboardHelper: the Appointments module on today, with it on the pinboard.
                    self.add_to_pinboard(flow.apt_num)?;
                    self.schedule.date = self.session.today();
                    self.switch_module(Module::Appointments)?;
                }
            }
        }
        if let Some(others) = &mut self.others {
            others.refresh(&mut self.session).map_err(|e| e.to_string())?;
        }
        // A move waiting on its required break goes on now.
        let before_break = flow.previous;
        if let Some(f) = &mut self.move_flow {
            if f.breaking {
                f.breaking = false;
                // 24.3 moves its copy read before the break: the move's entries keep that DateTStamp.
                f.answers.set_stamp_before_break(before_break);
                self.after_change()?;
                return self.step_move();
            }
        }
        self.after_change()
    }
}
