//! The Other Appointments window, at the original's positions (FormApptsOther in 24.3: 924 by 658).
use super::widgets;
use cd_core::appts_other::ApptsOther;
use cd_core::Session;
use chrono::NaiveDateTime;
use eframe::egui::{self, vec2, Button, Rect, RichText, Sense, TextEdit, Ui, UiBuilder};

pub(super) struct OthersForm {
    pub data: ApptsOther,
    /// Where a new appointment goes, when the window was opened by a double click on the book.
    pub slot: Option<(i64, NaiveDateTime)>,
    show_complete_planned: bool,
    selected: Option<usize>,
    /// "Do you really want to move a previously scheduled appointment?" waiting for Yes or No.
    confirm_pin: Option<(i64, &'static str)>,
}

pub(super) enum OthersAction {
    Close,
    /// Create New Appt.
    MakeNew,
    /// Go To Appt: the book jumps to that appointment.
    GoTo(i64),
    /// A double click on an appointment: edit it.
    Edit(i64),
    /// Copy To Pinboard.
    Pin(i64),
    /// A double click in the family list: that patient's recalls.
    Recall(i64),
    /// Schedule Recall.
    SchedRecall,
    /// Entire Family (schedule the family's recalls).
    SchedFamily,
    /// NOTE for Patient.
    Note,
}

impl OthersForm {
    pub fn open(session: &mut Session, pat_num: i64, slot: Option<(i64, NaiveDateTime)>) -> cd_core::Result<OthersForm> {
        session.db.ensure_connected()?;
        Ok(OthersForm { data: session.appts_other(pat_num, false)?, slot, show_complete_planned: false, selected: None, confirm_pin: None })
    }

    pub fn refresh(&mut self, session: &mut Session) -> cd_core::Result<()> {
        self.data = session.appts_other(self.data.patient.pat_num, self.show_complete_planned)?;
        Ok(())
    }

    pub fn show(&mut self, ctx: &egui::Context, session: &mut Session) -> (Option<OthersAction>, Result<(), String>) {
        let mut action = None;
        let mut result = Ok(());
        let modal = egui::Modal::new(egui::Id::unique("appts_other")).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.data.title).strong().size(15.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        action = Some(OthersAction::Close);
                    }
                });
            });
            if let Some(w) = &self.data.warning {
                ui.colored_label(egui::Color32::from_rgb(176, 32, 32), w);
            }
            ui.separator();
            let (canvas, _) = ui.allocate_exact_size(vec2(924.0, 658.0), Sense::hover());
            let o = canvas.min;
            let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(o + vec2(x, y), vec2(w, h));
            place(ui, at(12.0, 13.0, 384.0, 120.0), |ui| {
                let r = widgets::grid(ui, "ao_family", &self.data.family_grid, None);
                if let Some(i) = r.double_clicked {
                    if let Some(row) = self.data.family_grid.rows.get(i) {
                        action = Some(OthersAction::Recall(row.key));
                    }
                }
            });
            ui.put(at(542.0, 40.0, 163.0, 21.0), egui::Label::new(RichText::new("Appointment Module Note").small()));
            ui.put(at(707.0, 36.0, 202.0, 36.0), TextEdit::multiline(&mut self.data.appt_mod_note.clone()).interactive(false));
            ui.put(at(542.0, 81.0, 163.0, 21.0), egui::Label::new(RichText::new("Family Urgent Financial Notes").small()));
            ui.put(at(707.0, 78.0, 202.0, 81.0), TextEdit::multiline(&mut self.data.fin_urgent_note.clone()).interactive(false));
            // Display only, as 24.3 (checkDone.AutoCheck is false and nothing handles a click).
            let mut done = self.data.planned_done;
            ui.put(at(12.0, 145.0, 168.0, 16.0), egui::Checkbox::new(&mut done, "Planned Appt Done"));
            let mut complete = self.show_complete_planned;
            if ui.put(at(182.0, 145.0, 251.0, 16.0), egui::Checkbox::new(&mut complete, "Show Completed Planned Appts")).changed() {
                self.show_complete_planned = complete;
                if let Err(e) = self.refresh(session) {
                    result = Err(e.to_string());
                }
            }
            place(ui, at(12.0, 168.0, 897.0, 398.0), |ui| {
                let r = widgets::grid(ui, "ao_appts", &self.data.grid, self.selected);
                if let Some(i) = r.double_clicked {
                    action = Some(OthersAction::Edit(self.data.grid.rows[i].key));
                } else if let Some(i) = r.clicked {
                    self.selected = Some(i);
                }
            });
            if ui.put(at(308.0, 588.0, 125.0, 24.0), Button::new("Entire Family")).clicked() {
                action = Some(OthersAction::SchedFamily);
            }
            if ui.put(at(31.0, 620.0, 125.0, 24.0), Button::new("Go To Appt")).clicked() {
                match self.selected {
                    None => result = Err("Please select appointment first.".into()),
                    Some(i) => action = Some(OthersAction::GoTo(self.data.grid.rows[i].key)),
                }
            }
            if ui.put(at(165.0, 620.0, 134.0, 24.0), Button::new("Copy To Pinboard")).clicked() {
                match self.selected {
                    None => result = Err("Please select appointment first.".into()),
                    Some(i) => {
                        let n = self.data.grid.rows[i].key;
                        match session.others_to_pinboard(n) {
                            Ok(Some(q)) => self.confirm_pin = Some((n, q)),
                            Ok(None) => action = Some(OthersAction::Pin(n)),
                            Err(e) => result = Err(e.0),
                        }
                    }
                }
            }
            if ui.put(at(308.0, 620.0, 125.0, 24.0), Button::new("Schedule Recall")).clicked() {
                action = Some(OthersAction::SchedRecall);
            }
            if ui.put(at(442.0, 620.0, 125.0, 24.0), Button::new("NOTE for Patient")).clicked() {
                action = Some(OthersAction::Note);
            }
            if ui.put(at(576.0, 620.0, 125.0, 24.0), Button::new("Create New Appt")).clicked() {
                action = Some(OthersAction::MakeNew);
            }
        });
        let _ = modal;
        if let Some((n, q)) = self.confirm_pin {
            egui::Modal::new(egui::Id::unique("ao_pin_confirm")).show(ctx, |ui| {
                ui.label(q);
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        action = Some(OthersAction::Pin(n));
                        self.confirm_pin = None;
                    }
                    if ui.button("No").clicked() {
                        self.confirm_pin = None;
                    }
                });
            });
        }
        (action, result)
    }
}

fn place(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(rect.expand(2.0));
        add(ui);
    });
}
