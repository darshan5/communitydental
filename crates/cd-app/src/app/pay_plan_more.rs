//! The old patient payment plan's extra windows: View Tx Credits (FormPayPlanCredits), Recalculate
//! (FormPayPlanRecalculate) and Add Adjustment (the Negative Pay Plan Adjustment input box).
use super::pay_plan::PayPlanWindow;
use super::widgets;
use cd_core::pay_plans::more::{CreditBoxes, CreditOutcome, CreditQuestion, CreditsWindow, RecalcChoice};
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) struct CreditsUi {
    pub w: CreditsWindow,
    /// Selected rows (indexes into the window's entries).
    pub sel: Vec<usize>,
    pub boxes: CreditBoxes,
    pub error: Option<String>,
    pub info: Option<String>,
    pub question: Option<CreditQuestion>,
}

pub(super) struct AdjUi {
    pub amount: String,
    pub line_item: bool,
    pub line_enabled: bool,
    pub error: Option<String>,
}

impl PayPlanWindow {
    /// The credits, recalculate and adjustment windows and the plan's "Change term Total Amount" question. True while
    /// one of them is open (the plan window waits).
    pub(super) fn show_more(&mut self, ctx: &egui::Context, s: &mut cd_core::Session) -> bool {
        if self.ask_amount {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("payplan_amount_q")).show(ctx, |ui| {
                ui.label("Change term Total Amount to match Total Tx Amount?");
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => return true,
                Some(yes) => {
                    self.ask_amount = false;
                    if yes {
                        if let Err(e) = s.pay_plan_credits_match_amount(&self.view, &mut self.fields) {
                            self.error = Some(e.0);
                        }
                    }
                    self.refill_pub(s);
                }
            }
            return true;
        }
        if let Some(choice) = &mut self.recalc {
            let (mut save, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("payplan_recalc")).show(ctx, |ui| {
                ui.label(RichText::new("Payment Plan Recalculate").strong());
                ui.group(|ui| {
                    ui.label("Payment Allocation Method");
                    ui.radio_value(&mut choice.is_prepay, true, "Prepay");
                    ui.radio_value(&mut choice.is_prepay, false, "Pay on principal");
                });
                ui.checkbox(&mut choice.recalc_interest, "Recalculate Interest");
                ui.horizontal(|ui| {
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if save {
                let c: RecalcChoice = *choice;
                self.recalc = None;
                if let Err(e) = s.pay_plan_recalculate(&mut self.view, &mut self.fields, c) {
                    self.error = Some(e.0);
                }
                self.refill_pub(s);
                self.refill_sig(s);
            } else if cancel {
                self.recalc = None;
            }
            return true;
        }
        if let Some(a) = &mut self.adj {
            let (mut ok, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("payplan_adj")).show(ctx, |ui| {
                ui.label(RichText::new("Negative Pay Plan Adjustment").strong());
                ui.horizontal(|ui| {
                    ui.label("Please enter an amount: ");
                    ui.add(TextEdit::singleline(&mut a.amount).desired_width(100.0));
                });
                ui.add_enabled(a.line_enabled, egui::Checkbox::new(&mut a.line_item, "Also make line item in Account Module"));
                if let Some(e) = &a.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    ok = ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if ok {
                let (amount, line) = (a.amount.clone(), a.line_item && a.line_enabled);
                // The input box's own checks keep it open; the rest closes it with the message.
                let v = amount.trim().replace(',', "").parse::<f64>().unwrap_or(0.0);
                if v == 0.0 {
                    a.error = Some("Please enter a valid value".into());
                } else if v < 0.0 {
                    a.error = Some("Please enter a positive value for the negative adjustment".into());
                } else {
                    self.adj = None;
                    if let Err(e) = s.pay_plan_adj(&mut self.view, &mut self.fields, &amount, line) {
                        self.error = Some(e.0);
                    }
                    self.refill_pub(s);
                }
            } else if cancel {
                self.adj = None;
            }
            return true;
        }
        let Some(c) = &mut self.credits else { return false };
        // Questions.
        if let Some(q) = c.question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("payplan_credits_q")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(q.text());
                let (yes, no) = if q == CreditQuestion::AddForEach { ("OK", "Cancel") } else { ("Yes", "No") };
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => return true,
                Some(false) => c.question = None,
                Some(true) => {
                    c.question = None;
                    match q {
                        CreditQuestion::AddForEach => {
                            let sel = c.sel.clone();
                            match s.pay_plan_credit_add(&mut c.w, &sel, "", "", "", true) {
                                Ok(CreditOutcome::DoneWith(m)) => c.info = Some(m),
                                Ok(_) => {}
                                Err(e) => c.error = Some(e.0),
                            }
                            c.sel.clear();
                            c.boxes = s.pay_plan_credit_boxes(&c.w, &[]);
                        }
                        CreditQuestion::Delete => {
                            let sel = c.sel.clone();
                            if let Err(e) = s.pay_plan_credit_delete(&mut c.w, &sel, true) {
                                c.error = Some(e.0);
                            }
                            c.sel.clear();
                            c.boxes = s.pay_plan_credit_boxes(&c.w, &[]);
                        }
                        CreditQuestion::ProvMismatch => {
                            let w = c.w.clone();
                            self.credits_take(s, &w, true);
                        }
                    }
                }
            }
            return true;
        }
        let (shown, total) = s.pay_plan_credits_rows(&c.w);
        let mut g = cd_core::grid::Grid::new(
            "Procedures and Credits",
            &[("Date", 70.0), ("Provider", 65.0), ("Stat", 30.0), ("Code", 70.0), ("Fee", 55.0), ("Rem Before", 70.0), ("Credit Date", 70.0), ("Amount", 55.0), ("Rem After", 60.0), ("Note", 150.0)],
        );
        for &i in &shown {
            g.add(cd_core::grid::cells(cd_core::Session::pay_plan_credit_cells(&c.w.entries[i])));
        }
        let (mut add, mut clear, mut delete, mut save, mut cancel) = (false, false, false, false, false);
        let (mut hide_changed, mut implicit_changed) = (false, false);
        let mut clicked: Option<usize> = None;
        egui::Modal::new(egui::Id::unique("payplan_credits")).show(ctx, |ui| {
            ui.set_min_width(760.0);
            ui.set_max_width(760.0);
            ui.label(RichText::new("Payment Plan Credits").strong().size(15.0));
            let (rect, _) = ui.allocate_exact_size(vec2(750.0, 300.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let sel_row = c.sel.first().and_then(|e| shown.iter().position(|x| x == e));
            let r = widgets::grid(&mut child, "payplan_credit_rows", &g, sel_row);
            if let Some(i) = r.clicked {
                clicked = Some(i);
            }
            ui.horizontal(|ui| {
                hide_changed = ui.checkbox(&mut c.w.hide_unattached, "Hide Unattached").changed();
                implicit_changed = ui.checkbox(&mut c.w.show_implicit, "Show Implicitly Paid Off Procedures").changed();
                ui.label(format!("Total  {total}"));
            });
            egui::Grid::new("payplan_credit_boxes").num_columns(2).show(ui, |ui| {
                ui.label("Code");
                ui.label(&c.boxes.code);
                ui.end_row();
                ui.label("Date");
                ui.add_enabled(!c.boxes.read_only && !c.boxes.date_read_only, TextEdit::singleline(&mut c.boxes.date).desired_width(100.0));
                ui.end_row();
                ui.label("Amount");
                ui.add_enabled(!c.boxes.read_only, TextEdit::singleline(&mut c.boxes.amt).desired_width(100.0));
                ui.end_row();
                ui.label("Note");
                ui.add_enabled(!c.boxes.read_only, TextEdit::singleline(&mut c.boxes.note).desired_width(300.0));
                ui.end_row();
            });
            if let Some(e) = &c.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            if let Some(m) = &c.info {
                ui.label(m);
            }
            ui.horizontal(|ui| {
                add = ui.add_enabled(c.boxes.add_enabled, Button::new(&c.boxes.button)).clicked();
                clear = ui.button("Clear Selection").clicked();
                delete = ui.add_enabled(c.boxes.delete_enabled, Button::new("Delete")).clicked();
                ui.add_enabled(false, Button::new("Print")).on_disabled_hover_text("Printing the credits list is not built yet in this program.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if let Some(i) = clicked {
            let e = shown[i];
            let ctrl = ctx.input(|x| x.modifiers.ctrl);
            if ctrl {
                if let Some(p) = c.sel.iter().position(|x| *x == e) {
                    c.sel.remove(p);
                } else {
                    c.sel.push(e);
                }
            } else {
                c.sel = vec![e];
            }
            c.boxes = s.pay_plan_credit_boxes(&c.w, &c.sel);
        }
        if implicit_changed {
            if let Err(e) = s.pay_plan_credits_fill(&mut c.w) {
                c.error = Some(e.0);
            }
            c.sel.clear();
        }
        if hide_changed {
            c.sel.clear();
            c.boxes = s.pay_plan_credit_boxes(&c.w, &[]);
        }
        if clear {
            c.sel.clear();
            c.boxes = s.pay_plan_credit_boxes(&c.w, &[]);
        }
        if add {
            c.error = None;
            c.info = None;
            let sel = c.sel.clone();
            let (amt, date, note) = (c.boxes.amt.clone(), c.boxes.date.clone(), c.boxes.note.clone());
            match s.pay_plan_credit_add(&mut c.w, &sel, &amt, &date, &note, false) {
                Ok(CreditOutcome::Ask(q)) => c.question = Some(q),
                Ok(CreditOutcome::DoneWith(m)) => {
                    c.info = Some(m);
                    c.sel.clear();
                    c.boxes = s.pay_plan_credit_boxes(&c.w, &[]);
                }
                Ok(CreditOutcome::Done) => {
                    c.sel.clear();
                    c.boxes = s.pay_plan_credit_boxes(&c.w, &[]);
                }
                Err(e) => c.error = Some(e.0),
            }
        }
        if delete {
            c.error = None;
            let sel = c.sel.clone();
            match s.pay_plan_credit_delete(&mut c.w, &sel, false) {
                Ok(CreditOutcome::Ask(q)) => c.question = Some(q),
                Ok(_) => {}
                Err(e) => c.error = Some(e.0),
            }
        }
        if save {
            let w = c.w.clone();
            self.credits_take(s, &w, false);
        } else if cancel {
            self.credits = None;
        }
        true
    }

    /// The credits window's Save: its checks, then the plan takes the credits.
    fn credits_take(&mut self, s: &mut cd_core::Session, w: &CreditsWindow, prov_ok: bool) {
        match s.pay_plan_credits_save(w, &mut self.view, &mut self.fields, prov_ok) {
            Ok(Err(q)) => {
                if let Some(c) = &mut self.credits {
                    c.question = Some(q);
                }
            }
            Ok(Ok(ask)) => {
                self.credits = None;
                self.ask_amount = ask;
                self.refill_pub(s);
            }
            Err(e) => {
                if let Some(c) = &mut self.credits {
                    c.error = Some(e.0);
                }
            }
        }
    }

    /// View Tx Credits.
    pub(super) fn open_credits(&mut self, s: &mut cd_core::Session) {
        match s.pay_plan_credits_open(&self.view, &self.fields) {
            Ok(w) => {
                let boxes = s.pay_plan_credit_boxes(&w, &[]);
                self.credits = Some(CreditsUi { w, sel: vec![], boxes, error: None, info: None, question: None });
            }
            Err(e) => self.error = Some(e.0),
        }
    }
}
