//! The Add Multiple Adjustments window (FormAdjMulti in 24.3): the patient's completed procedures with what is left on
//! them, the credit filter, the amount (fixed or a percentage), the provider and date overrides, the adjustment types,
//! and Add / Update / Delete / Save.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::account_entries::CreditCalc;
use cd_core::adj_multi::{AdjMulti, AmtType, MultiAsk, MultiResult, RowTag};
use cd_core::grid::Grid;
use cd_core::Session;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

pub(super) struct AdjMultiForm {
    pub w: AdjMulti,
    pub message: Option<String>,
    /// A Yes/No question waiting, and what it answers.
    pub question: Option<MultiAsk>,
    /// The answer to the overpaid question for the Add or Save that asked it.
    overpaid: Option<bool>,
    negative: Option<bool>,
    /// The question came from Save (else from Add).
    asked_by_save: bool,
}

pub(super) enum Closed {
    Open,
    Saved,
    Cancelled,
}

impl AdjMultiForm {
    pub fn open(s: &mut Session, pat_num: i64, procs: &[i64]) -> cd_core::Result<AdjMultiForm> {
        let w = s.adj_multi_open(pat_num, procs)?;
        Ok(AdjMultiForm { w, message: None, question: None, overpaid: None, negative: None, asked_by_save: false })
    }

    fn handle(&mut self, r: cd_core::Result<MultiResult>, from_save: bool) -> bool {
        match r {
            Ok(MultiResult::Done) => {
                self.overpaid = None;
                self.negative = None;
                return from_save;
            }
            Ok(MultiResult::Stopped) => {
                self.overpaid = None;
                self.negative = None;
            }
            Ok(MultiResult::Ask(MultiAsk::Message(m))) => {
                self.overpaid = None;
                self.negative = None;
                if !m.is_empty() {
                    self.message = Some(m);
                }
            }
            Ok(MultiResult::Ask(q)) => {
                self.asked_by_save = from_save;
                self.question = Some(q);
            }
            Err(e) => self.message = Some(e.0),
        }
        false
    }

    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) -> Closed {
        let mut result = Closed::Open;
        let mut open = true;
        let (mut add, mut upd, mut del, mut save, mut cancel, mut refill) = (false, false, false, false, false, false);
        let modal = self.message.is_some() || self.question.is_some();
        egui::Window::new("Add Multiple Adjustments")
            .id(egui::Id::unique("adj_multi"))
            .default_size([1000.0, 600.0])
            .max_height(ctx.content_rect().height() - 40.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!modal, |ui| {
                    ui.horizontal_top(|ui| {
                        // The grid.
                        ui.vertical(|ui| {
                            ui.set_width(600.0);
                            ui.set_height(520.0);
                            let cols: Vec<(&str, f32)> = self.w.columns.iter().map(|(h, wd)| (h.as_str(), if *wd == 0.0 { 90.0 } else { *wd })).collect();
                            let mut g = Grid::new("", &cols);
                            for r in &self.w.rows {
                                let row = g.add(r.cells.iter().map(|c| c.as_str().into()).collect());
                                if r.header {
                                    row.back_color = Some(0xFFFFE0);
                                }
                            }
                            let sel = self.w.selected.clone();
                            let resp = widgets::grid_with(ui, "adj_multi_grid", &g, |i| sel.contains(&i));
                            if let Some(i) = resp.clicked {
                                let ctrl = ui.input(|x| x.modifiers.command || x.modifiers.shift);
                                if ctrl {
                                    if let Some(p) = self.w.selected.iter().position(|x| *x == i) {
                                        self.w.selected.remove(p);
                                    } else {
                                        self.w.selected.push(i);
                                    }
                                } else {
                                    self.w.selected = vec![i];
                                }
                                if matches!(self.w.rows.get(i).map(|r| r.tag), Some(RowTag::Adj(_))) {
                                    let mut w = self.w.clone();
                                    s.adj_multi_note_from_selection(&mut w);
                                    self.w.note = w.note;
                                }
                            }
                        });
                        // The boxes.
                        ui.vertical(|ui| {
                            ui.set_width(340.0);
                            ui.group(|ui| {
                                ui.label(RichText::new("Credit Filter").strong());
                                for (c, t) in [(CreditCalc::IncludeAll, "Include all credits"), (CreditCalc::AllocatedOnly, "Only allocated credits"), (CreditCalc::ExcludeAll, "Exclude all credits")] {
                                    if ui.radio(self.w.calc == c, t).clicked() && self.w.calc != c {
                                        self.w.calc = c;
                                        refill = true;
                                    }
                                }
                            });
                            ui.group(|ui| {
                                ui.label(RichText::new("Adjust Per Procedure").strong());
                                for (a, t) in [(AmtType::Fixed, "Fixed Amount"), (AmtType::PercentRemBal, "Percent of Remaining Balance"), (AmtType::PercentFee, "Percent of Fee")] {
                                    if ui.radio(self.w.amt_type == a, t).clicked() {
                                        self.w.amt_type = a;
                                    }
                                }
                                ui.horizontal(|ui| {
                                    ui.label(if self.w.amt_type == AmtType::Fixed { "Amount" } else { "Percent" });
                                    ui.add(TextEdit::singleline(&mut self.w.amount).desired_width(80.0));
                                });
                            });
                            ui.group(|ui| {
                                ui.label(RichText::new("Override").strong());
                                ui.horizontal(|ui| {
                                    ui.label("Provider");
                                    ui.add_enabled_ui(!self.w.prov_locked, |ui| {
                                        let cur = self.w.prov_idx.and_then(|i| self.w.providers.get(i)).map(|p| p.1.clone()).unwrap_or_default();
                                        ComboBox::from_id_salt("adj_multi_prov").selected_text(cur).width(140.0).show_ui(ui, |ui| {
                                            for (i, p) in self.w.providers.iter().enumerate() {
                                                ui.selectable_value(&mut self.w.prov_idx, Some(i), &p.1);
                                            }
                                        });
                                    });
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Date");
                                    ui.add(TextEdit::singleline(&mut self.w.date).desired_width(90.0));
                                });
                            });
                            ui.group(|ui| {
                                ui.label(RichText::new("Adjustment Info").strong());
                                ui.horizontal_top(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label("Additions");
                                        egui::ScrollArea::vertical().id_salt("adj_multi_pos").max_height(120.0).show(ui, |ui| {
                                            for i in 0..self.w.pos.len() {
                                                if ui.selectable_label(self.w.sel_pos == Some(i), &self.w.pos[i].item_name).clicked() {
                                                    self.w.sel_pos = Some(i);
                                                    self.w.sel_neg = None;
                                                }
                                            }
                                        });
                                    });
                                    ui.vertical(|ui| {
                                        ui.label("Subtractions");
                                        egui::ScrollArea::vertical().id_salt("adj_multi_neg").max_height(120.0).show(ui, |ui| {
                                            for i in 0..self.w.neg.len() {
                                                if ui.selectable_label(self.w.sel_neg == Some(i), &self.w.neg[i].item_name).clicked() {
                                                    self.w.sel_neg = Some(i);
                                                    self.w.sel_pos = None;
                                                }
                                            }
                                        });
                                    });
                                });
                                ui.label("Note:");
                                ui.add(TextEdit::multiline(&mut self.w.note).desired_rows(3).desired_width(320.0));
                            });
                            ui.horizontal(|ui| {
                                add = ui.add(Button::new("Add").min_size(vec2(70.0, 24.0))).clicked();
                                upd = ui.add(Button::new("Update").min_size(vec2(70.0, 24.0))).clicked();
                                del = ui.add(Button::new("Delete").min_size(vec2(70.0, 24.0))).clicked();
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                                cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                            });
                        });
                    });
                });
            });
        if let Some(m) = self.message.clone() {
            egui::Modal::new(egui::Id::unique("adj_multi_msg")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    self.message = None;
                }
            });
        }
        if let Some(q) = self.question.clone() {
            let text = match &q {
                MultiAsk::OverpaidAdd(t) | MultiAsk::NegativeSave(t) | MultiAsk::Message(t) => t.clone(),
            };
            let mut answer: Option<bool> = None;
            egui::Modal::new(egui::Id::unique("adj_multi_q")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&text);
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                self.question = None;
                match q {
                    MultiAsk::OverpaidAdd(_) => self.overpaid = Some(a),
                    MultiAsk::NegativeSave(_) => self.negative = Some(a),
                    MultiAsk::Message(_) => {}
                }
                let r = if self.asked_by_save { s.adj_multi_save(&mut self.w, self.overpaid, self.negative) } else { s.adj_multi_add(&mut self.w, self.overpaid) };
                if self.handle(r, self.asked_by_save) {
                    return Closed::Saved;
                }
            }
        }
        if refill {
            if let Err(e) = s.adj_multi_fill(&mut self.w) {
                self.message = Some(e.0);
            }
        }
        if add {
            let r = s.adj_multi_add(&mut self.w, None);
            self.handle(r, false);
        }
        if upd {
            match s.adj_multi_update(&mut self.w) {
                Ok(Some(m)) => self.message = Some(m),
                Ok(None) => {}
                Err(e) => self.message = Some(e.0),
            }
        }
        if del {
            if let Err(e) = s.adj_multi_delete(&mut self.w) {
                self.message = Some(e.0);
            }
        }
        if save {
            let r = s.adj_multi_save(&mut self.w, None, None);
            if self.handle(r, true) {
                result = Closed::Saved;
            }
        }
        if cancel || !open {
            result = Closed::Cancelled;
        }
        result
    }
}

impl Main {
    /// The Adjustment button's "Add Multiple", or the Adjustment button with several procedures selected.
    pub(super) fn start_adj_multi(&mut self, pat_num: i64, procs: &[i64]) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let form = AdjMultiForm::open(&mut self.session, pat_num, procs).map_err(|e| e.to_string())?;
        self.adj_multi = Some(Box::new(form));
        Ok(())
    }

    pub(super) fn show_adj_multi(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(form) = &mut self.adj_multi else { return Ok(()) };
        match form.show(ctx, &mut self.session) {
            Closed::Open => {}
            Closed::Saved | Closed::Cancelled => {
                self.adj_multi = None;
                // ModuleSelected after the window closes.
                self.account = None;
            }
        }
        Ok(())
    }
}
