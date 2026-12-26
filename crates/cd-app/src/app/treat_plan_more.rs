//! The Treatment Plan module's Discount window (FormTreatmentPlanDiscount), Update Fees' question and the saved plan
//! edit window (FormTreatPlanEdit).
use cd_core::treat_plan_more::{TpDiscountDone, TpSavedEdit};
use cd_core::Session;
use cd_model::*;
use eframe::egui::{self, vec2};

/// FormTreatmentPlanDiscount and what is typed in it.
pub(super) struct DiscountWin {
    pub procs: Vec<Procedure>,
    pub percent: String,
    /// "One or more of the selected procedures has a discount value already set..." is being asked.
    pub ask_overwrite: bool,
}

/// FormTreatPlanEdit and what is typed in it.
pub(super) struct SavedEditWin {
    pub data: TpSavedEdit,
    pub heading: String,
    pub date_text: String,
    pub note: String,
    /// FrmUserPick for the presenter: the choices and the one picked (None for "None").
    pub presenter_pick: Option<(Vec<Userod>, Option<i64>)>,
    pub opened_message_shown: bool,
}

pub(super) enum WinClosed {
    /// The module reloads (OK).
    Ok,
    /// Cancel: nothing changed.
    Cancel,
}

impl DiscountWin {
    pub fn open(s: &mut Session, procs: Vec<Procedure>) -> cd_core::Result<DiscountWin> {
        Ok(DiscountWin { procs, percent: s.tp_discount_default()?, ask_overwrite: false })
    }

    /// Draws the window. `info` takes the messages to show.
    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session, info: &mut Option<String>) -> Option<WinClosed> {
        let mut closed = None;
        let mut save: Option<bool> = None;
        egui::Modal::new(egui::Id::unique("tp_discount")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("Treatment Plan Discount");
            ui.add_space(4.0);
            ui.label("Percent");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.percent).desired_width(58.0));
                ui.label("0 will clear discounts");
            });
            ui.add_space(6.0);
            ui.label("Clicking Save will apply the discount to selected procedures or all procedures if none were selected.");
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    closed = Some(WinClosed::Cancel);
                }
                if ui.button("Save").clicked() {
                    save = Some(false);
                }
            });
        });
        if self.ask_overwrite {
            egui::Modal::new(egui::Id::unique("tp_discount_ask")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label("One or more of the selected procedures has a discount value already set.  This will overwrite current discount values with a new value.  Continue?");
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        self.ask_overwrite = false;
                        save = Some(true);
                    }
                    if ui.button("No").clicked() {
                        self.ask_overwrite = false;
                    }
                });
            });
        }
        if let Some(overwrite) = save {
            match s.tp_discount_save(&self.procs, &self.percent, overwrite) {
                Ok(TpDiscountDone::AskOverwrite) => self.ask_overwrite = true,
                Ok(TpDiscountDone::Saved { ortho_skipped }) => {
                    if ortho_skipped > 0 {
                        *info = Some(format!("Procedures attached to ortho cases cannot have discounts. Procedures skipped: {ortho_skipped}"));
                    }
                    closed = Some(WinClosed::Ok);
                }
                Err(e) => *info = Some(e.0),
            }
        }
        closed
    }
}

impl SavedEditWin {
    pub fn open(s: &mut Session, plan: TreatPlan) -> cd_core::Result<SavedEditWin> {
        let data = s.tp_saved_edit_open(plan)?;
        Ok(SavedEditWin {
            heading: data.plan.heading.clone(),
            date_text: cd_core::format::short_date(data.plan.date_tp),
            note: data.plan.note.clone(),
            data,
            presenter_pick: None,
            opened_message_shown: false,
        })
    }

    /// Draws the window. `pick_party` is set when Pick is clicked (the patient picker), `view_doc` when View is.
    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session, info: &mut Option<String>, pick_party: &mut bool) -> Option<WinClosed> {
        if !self.opened_message_shown {
            self.opened_message_shown = true;
            if let Some(m) = self.data.open_message.clone() {
                *info = Some(m);
            }
        }
        let mut closed = None;
        let d = &mut self.data;
        egui::Modal::new(egui::Id::unique("tp_saved_edit")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.heading("Edit Treatment Plan");
            ui.add_space(4.0);
            egui::Grid::new("tp_saved_edit_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Date");
                ui.add_enabled(!d.fields_read_only(), egui::TextEdit::singleline(&mut self.date_text).desired_width(90.0));
                ui.end_row();
                ui.label("Heading");
                ui.add_enabled(!d.heading_read_only(), egui::TextEdit::singleline(&mut self.heading).desired_width(400.0));
                ui.end_row();
                if d.show_resp_party {
                    ui.label("Responsible Party");
                    ui.horizontal(|ui| {
                        ui.add_enabled(false, egui::TextEdit::singleline(&mut d.resp_party_text.clone()).desired_width(220.0));
                        let can = !d.fields_read_only();
                        if ui.add_enabled(can, egui::Button::new("Pick")).clicked() {
                            *pick_party = true;
                        }
                        if ui.add_enabled(can, egui::Button::new("Clear")).on_hover_text("No responsible party").clicked() {
                            d.plan.respons_party = 0;
                            d.resp_party_text.clear();
                        }
                    });
                    ui.end_row();
                }
                ui.label("User Entry");
                ui.add_enabled(false, egui::TextEdit::singleline(&mut d.user_entry.clone()).desired_width(160.0));
                ui.end_row();
                ui.label("Presenter");
                ui.horizontal(|ui| {
                    let mut text = d.presenter.as_ref().map(|u| u.user_name.clone()).unwrap_or_default();
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut text).desired_width(160.0));
                    if d.can_presenter && ui.button("...").on_hover_text("Pick the presenter").clicked() {
                        match s.tp_presenter_choices() {
                            Ok(list) => self.presenter_pick = Some((list, d.presenter.as_ref().map(|u| u.user_num))),
                            Err(e) => *info = Some(e.0),
                        }
                    }
                });
                ui.end_row();
                if let Some(doc) = d.document.clone() {
                    ui.label("Saved Document");
                    ui.horizontal(|ui| {
                        ui.add_enabled(false, egui::TextEdit::singleline(&mut doc.clone()).desired_width(220.0));
                        if ui.add_enabled(d.document_viewable, egui::Button::new("View")).clicked() {
                            match s.tp_signed_pdf(&d.plan) {
                                Ok(Some((name, bytes))) => {
                                    let path = std::env::temp_dir().join(format!("{}_{}", chrono::Local::now().format("%Y%m%d%H%M%S%3f"), name));
                                    let r = std::fs::write(&path, &bytes).map_err(|e| e.to_string()).and_then(|_| crate::app::printing::open_file(&path.to_string_lossy()));
                                    if let Err(e) = r {
                                        *info = Some(e);
                                    }
                                }
                                Ok(None) => *info = Some("Error locating document.".into()),
                                Err(_) => *info = Some("Unable to open document.".into()),
                            }
                        }
                        if ui.add_enabled(!d.fields_read_only() && !d.document_detached, egui::Button::new("Detach")).on_hover_text("Detach the saved document from this plan").clicked() {
                            d.detach_document();
                        }
                    });
                    ui.end_row();
                }
                ui.label("Note");
                ui.add_enabled(!d.fields_read_only(), egui::TextEdit::multiline(&mut self.note).desired_rows(5).desired_width(400.0));
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(d.delete_enabled(), egui::Button::new("Delete")).clicked() {
                    match s.tp_saved_edit_delete(d) {
                        Ok(()) => closed = Some(WinClosed::Ok),
                        Err(e) => *info = Some(e.0),
                    }
                }
                if d.sig_clear_visible() && ui.add_enabled(d.sig_clear_enabled(), egui::Button::new("Clear Signature")).clicked() {
                    d.clear_signature();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        closed = Some(WinClosed::Cancel);
                    }
                    if ui.add_enabled(d.save_enabled(), egui::Button::new("Save")).clicked() {
                        match s.tp_saved_edit_save(d, &self.heading, &self.date_text, &self.note) {
                            Ok(()) => closed = Some(WinClosed::Ok),
                            Err(e) => *info = Some(e.0),
                        }
                    }
                });
            });
        });
        // FrmUserPick.
        if let Some((list, picked)) = &mut self.presenter_pick {
            let mut done: Option<bool> = None;
            egui::Modal::new(egui::Id::unique("tp_presenter_pick")).show(ctx, |ui| {
                ui.set_width(260.0);
                ui.heading("Pick User");
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    if ui.selectable_label(picked.is_none(), "None").clicked() {
                        *picked = None;
                    }
                    for u in list.iter() {
                        let r = ui.selectable_label(*picked == Some(u.user_num), &u.user_name);
                        if r.clicked() {
                            *picked = Some(u.user_num);
                        }
                        if r.double_clicked() {
                            done = Some(true);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
            match done {
                Some(true) => {
                    let num = *picked;
                    self.data.presenter = num.and_then(|n| list.iter().find(|u| u.user_num == n).cloned());
                    self.presenter_pick = None;
                }
                Some(false) => self.presenter_pick = None,
                None => {}
            }
        }
        closed
    }

    /// The responsible party picked (FrmPatientSelect).
    pub fn party_picked(&mut self, s: &mut Session, pat_num: i64) {
        self.data.plan.respons_party = pat_num;
        self.data.resp_party_text = s.db.select_one::<Patient>(pat_num).ok().flatten().map(|p| cd_core::format::patient_lf(&p)).unwrap_or_default();
    }
}

/// Update Fees' question; true when OK is clicked, false for Cancel, None while open.
pub(super) fn ask_update(ctx: &egui::Context) -> Option<bool> {
    let mut out = None;
    egui::Modal::new(egui::Id::unique("tp_update_fees")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.label("Update all fees and insurance estimates on this treatment plan to the current fees for this patient?");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new("OK").min_size(vec2(70.0, 0.0))).clicked() {
                out = Some(true);
            }
            if ui.add(egui::Button::new("Cancel").min_size(vec2(70.0, 0.0))).clicked() {
                out = Some(false);
            }
        });
    });
    out
}
