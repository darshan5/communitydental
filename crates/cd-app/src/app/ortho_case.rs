//! The Ortho Case window (FormOrthoCase) with its banding picker (FormProcBandingSelect), and the questions it asks.
use super::widgets;
use cd_core::grid::{cells, Grid};
use cd_core::ortho_case::{OrthoBox, OrthoCaseEdit};
use cd_core::Session;
use cd_model::Procedure;
use eframe::egui::{self, vec2, Button, Color32, Context, RichText, TextEdit};

/// A Yes/No question the window waits on.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    /// "Do you want to delete this ortho case?"
    Delete,
    /// Detaching the banding needs the case deleted.
    DeleteForBanding,
    /// "Detach all procedures for the selected rows?" from this row down.
    Detach(usize),
}

pub struct OrthoCaseWindow {
    pub edit: OrthoCaseEdit,
    /// The banding picker's rows and its selection, while open.
    banding: Option<(Vec<(Procedure, String, String)>, Option<usize>)>,
    selected: Option<usize>,
    ask: Option<Ask>,
    pub message: Option<String>,
}

pub enum Closed {
    Open,
    Cancel,
    Done,
}

impl OrthoCaseWindow {
    pub fn new(edit: OrthoCaseEdit) -> Self {
        OrthoCaseWindow { edit, banding: None, selected: None, ask: None, message: None }
    }

    pub fn show(&mut self, ctx: &Context, s: &mut Session) -> Closed {
        let mut out = Closed::Open;
        let mut open = true;
        let e = &mut self.edit;
        let (amounts_ok, fees_ok, dates_ok) = e.colors_ok();
        let (mut save, mut close_case, mut delete, mut detach, mut pick_banding, mut cancel) = (false, false, false, false, false, false);
        egui::Window::new("Ortho Case").id(egui::Id::unique("ortho_case_win")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.set_max_width(760.0);
            let money = |ui: &mut egui::Ui, e: &mut OrthoCaseEdit, b: OrthoBox, on: bool, ok: bool| {
                let mut t = e.text(b);
                let mut te = TextEdit::singleline(&mut t).desired_width(80.0);
                if !ok {
                    te = te.text_color(Color32::RED);
                }
                let r = ui.add_enabled(on, te);
                if r.changed() {
                    e.changed(b, &t);
                }
                if r.lost_focus() {
                    e.left(b);
                }
            };
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let mut t = e.is_transfer;
                        if ui.add_enabled(e.transfer_on, egui::Checkbox::new(&mut t, "Is Transfer")).changed() {
                            e.set_transfer(t, false);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Banding Procedure");
                        ui.add_enabled(false, TextEdit::singleline(&mut e.banding_text.clone()).desired_width(160.0));
                        pick_banding = ui.add_enabled(e.transfer_on, Button::new("...")).clicked();
                    });
                    egui::Grid::new("oc_fees").num_columns(4).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new("Fee").strong());
                        ui.label(RichText::new("Completed").strong());
                        ui.label(RichText::new("Remaining").strong());
                        ui.end_row();
                        let rows: Vec<(&str, OrthoBox, usize, bool)> = vec![("Total Fee", OrthoBox::TotalFee, 0, true), ("Primary Insurance", OrthoBox::Primary, 1, true), ("Secondary Insurance", OrthoBox::Secondary, 2, e.show_secondary), ("Patient Portion", OrthoBox::PatientFee, 3, true)];
                        for (label, b, i, visible) in rows {
                            if !visible {
                                continue;
                            }
                            ui.label(label);
                            money(ui, e, b, e.fields_on, b == OrthoBox::TotalFee || fees_ok);
                            ui.label(e.completed[i].clone());
                            ui.label(e.remaining[i].clone());
                            ui.end_row();
                        }
                    });
                    ui.add_space(4.0);
                    egui::Grid::new("oc_sched").num_columns(3).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new("Percent").strong());
                        ui.label(RichText::new("Amount").strong());
                        ui.end_row();
                        ui.label("Banding");
                        money(ui, e, OrthoBox::BandingPercent, e.banding_on, true);
                        money(ui, e, OrthoBox::BandingAmount, e.banding_on, amounts_ok);
                        ui.end_row();
                        ui.label("Debond");
                        money(ui, e, OrthoBox::DebondPercent, e.fields_on, true);
                        money(ui, e, OrthoBox::DebondAmount, e.fields_on, amounts_ok);
                        ui.end_row();
                        ui.label("All Visits");
                        money(ui, e, OrthoBox::AllVisitsPercent, e.fields_on, true);
                        money(ui, e, OrthoBox::AllVisitsAmount, e.fields_on, amounts_ok);
                        ui.end_row();
                        ui.label("Each Visit");
                        money(ui, e, OrthoBox::VisitPercent, e.fields_on, true);
                        money(ui, e, OrthoBox::VisitAmount, e.fields_on, true);
                        ui.end_row();
                        ui.label("Visits Planned");
                        money(ui, e, OrthoBox::VisitCount, e.fields_on, true);
                        ui.label(format!("Completed: {}", e.visits_complete));
                        ui.end_row();
                    });
                    ui.add_space(4.0);
                    egui::Grid::new("oc_dates").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                        ui.label(e.banding_date_label.clone());
                        let color = if dates_ok { None } else { Some(Color32::RED) };
                        let mut te = TextEdit::singleline(&mut e.banding_date).desired_width(90.0);
                        if let Some(c) = color {
                            te = te.text_color(c);
                        }
                        if ui.add_enabled(e.banding_date_on, te).changed() {
                            e.set_length();
                        }
                        ui.end_row();
                        ui.label(e.debond_date_label.clone());
                        let mut te = TextEdit::singleline(&mut e.debond_date).desired_width(90.0);
                        if let Some(c) = color {
                            te = te.text_color(c);
                        }
                        if ui.add_enabled(e.debond_date_on, te).changed() {
                            e.set_length();
                        }
                        ui.end_row();
                        ui.label(e.length_label.clone());
                        ui.label(e.length.clone());
                        ui.end_row();
                    });
                });
                ui.vertical(|ui| {
                    let rows = e.schedule_rows();
                    let mut g = Grid::new("Ortho Schedule", &[("Procedure", 80.0), ("Percent", 60.0), ("Amount", 80.0), ("Date Completed", 100.0)]);
                    for r in &rows {
                        let row = g.add(cells(r.cells.iter().cloned()));
                        if r.done {
                            row.text_color = Some(0x008000);
                        }
                    }
                    ui.allocate_ui(vec2(340.0, 320.0), |ui| {
                        // 24.3 selects the clicked row and every row below it.
                        let sel = self.selected;
                        let r = widgets::grid_with(ui, "oc_grid", &g, |i| sel.is_some_and(|s| i >= s));
                        if let Some(i) = r.clicked.or(r.double_clicked) {
                            self.selected = Some(i);
                        }
                    });
                    if e.can_detach {
                        detach = ui.button("Detach Procedures").clicked();
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if e.can_delete {
                    delete = ui.button("Delete").clicked();
                }
                if e.can_close {
                    close_case = ui.button("Close Ortho Case").on_hover_text("Make this ortho case inactive").clicked();
                }
                ui.add_enabled(false, Button::new("Patient Payment Plan")).on_disabled_hover_text("Payment plans for ortho cases are not built yet in this program.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.button("Cancel").clicked();
                    save = ui.button("Save").clicked();
                });
            });
            if let Some(m) = &self.message {
                ui.colored_label(Color32::DARK_RED, m);
            }
        });
        if !open || cancel {
            return Closed::Cancel;
        }
        if pick_banding {
            match s.ortho_banding_choices(self.edit.pat_num) {
                Ok(list) => self.banding = Some((list, None)),
                Err(err) => self.message = Some(err.0),
            }
        }
        if save {
            match s.ortho_case_save(&mut self.edit) {
                Ok(()) => out = Closed::Done,
                Err(err) => self.message = Some(err.0),
            }
        }
        if close_case {
            match s.ortho_case_close(&mut self.edit) {
                Ok(()) => out = Closed::Done,
                Err(err) => self.message = Some(err.0),
            }
        }
        if delete {
            self.ask = Some(Ask::Delete);
        }
        if detach {
            if let Some(first) = self.selected {
                let banding = self.edit.schedule_rows().get(first).is_some_and(|r| r.done && self.edit.banding.as_ref().is_some_and(|b| b.proc_num == r.proc_num));
                if self.edit.schedule_rows().iter().skip(first).any(|r| r.done) {
                    self.ask = Some(if banding { Ask::DeleteForBanding } else { Ask::Detach(first) });
                }
            }
        }
        // The banding picker.
        if let Some((list, sel)) = self.banding.as_mut() {
            let mut ok = false;
            let mut close = false;
            let mut pick: Option<usize> = None;
            egui::Window::new("Select Banding Procedure").id(egui::Id::unique("oc_banding")).collapsible(false).resizable(false).show(ctx, |ui| {
                let mut g = Grid::new("", &[("Code", 70.0), ("Description", 220.0)]);
                for (_, code, descript) in list.iter() {
                    g.add(cells([code.clone(), descript.clone()]));
                }
                ui.allocate_ui(vec2(300.0, 220.0), |ui| {
                    let r = widgets::grid(ui, "oc_banding_grid", &g, *sel);
                    if let Some(i) = r.clicked {
                        *sel = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        pick = Some(i);
                    }
                });
                ui.horizontal(|ui| {
                    ok = ui.button("OK").clicked();
                    close = ui.button("Cancel").clicked();
                });
            });
            if ok {
                match *sel {
                    Some(i) => pick = Some(i),
                    None => self.message = Some("Please select a procedure first.".into()),
                }
            }
            if let Some(i) = pick {
                let p = list[i].0.clone();
                match s.ortho_banding_pick(&mut self.edit, &p) {
                    // 24.3's picker shows the message and still closes with OK, leaving no procedure picked.
                    Ok(Some(m)) => self.message = Some(m.into()),
                    Ok(None) => self.message = None,
                    Err(err) => self.message = Some(err.0),
                }
                close = true;
            }
            if close {
                self.banding = None;
            }
        }
        // The window's questions.
        if let Some(a) = self.ask {
            let text = match a {
                Ask::Delete => "Do you want to delete this ortho case?",
                Ask::DeleteForBanding => "Detaching the banding procedure requires that the ortho case be deleted. Do you want to delete this ortho case?",
                Ask::Detach(_) => "Detach all procedures for the selected rows?",
            };
            let (mut yes, mut no) = (false, false);
            egui::Window::new("Question").id(egui::Id::unique("oc_ask")).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(text);
                ui.horizontal(|ui| {
                    yes = ui.button("Yes").clicked();
                    no = ui.button("No").clicked();
                });
            });
            if yes {
                self.ask = None;
                match a {
                    Ask::Delete | Ask::DeleteForBanding => match s.ortho_case_delete(&self.edit) {
                        Ok(()) => out = Closed::Done,
                        Err(err) => self.message = Some(err.0),
                    },
                    Ask::Detach(first) => {
                        if let Err(err) = s.ortho_case_detach(&mut self.edit, first) {
                            self.message = Some(err.0);
                        }
                        self.selected = None;
                    }
                }
            } else if no {
                self.ask = None;
            }
        }
        out
    }
}
