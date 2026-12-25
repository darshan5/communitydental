//! Setup > Family / Insurance > Insurance Blue Book (FormInsBlueBookRules) and its rule window (FormInsBlueBookRuleEdit).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::bluebook::{RuleEdit, RulesAsk, RulesSaved, RulesWindow, FEATURE_CHOICES, LIMIT_TYPES, METHOD_CHOICES};
use cd_core::grid::{cells, Grid};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

#[cfg(test)]
#[path = "bluebook_test.rs"]
mod bluebook_test;

/// The open windows.
#[derive(Default)]
pub(super) struct State {
    pub(super) win: Option<RulesWindow>,
    pub(super) sel: Option<usize>,
    /// The rule being edited (its row).
    pub(super) edit: Option<(usize, RuleEdit)>,
    /// A question Save is waiting on, with its text.
    pub(super) ask: Option<(RulesAsk, &'static str)>,
    pub(super) legacy: Option<bool>,
    pub(super) share: Option<bool>,
    /// A message box (24.3's MsgBox) over the window.
    pub(super) message: Option<String>,
}

impl Main {
    pub(super) fn bluebook_open(&mut self) {
        match self.session.blue_book_rules_open() {
            Ok(w) => {
                self.bluebook = State { win: Some(w), ..Default::default() };
            }
            Err(e) => self.info = Some(e.0),
        }
    }

    pub(super) fn bluebook_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let s = &mut self.session;
        let st = &mut self.bluebook;
        if let Some(m) = st.message.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("bb_msg")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(m);
                ok = ui.button("OK").clicked();
            });
            if ok {
                st.message = None;
            }
            return Ok(());
        }
        if st.win.is_none() {
            return Ok(());
        }
        if let Some((kind, text)) = st.ask {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("bb_ask")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(text);
                ui.horizontal(|ui| {
                    let (yes, no) = if kind == RulesAsk::GenerateLegacy { ("OK", "Cancel") } else { ("Yes", "No") };
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(a) = answer else { return Ok(()) };
            st.ask = None;
            match kind {
                RulesAsk::GenerateLegacy => st.legacy = Some(a),
                RulesAsk::AnonShare => st.share = Some(a),
            }
            return save(st, s);
        }
        let Some(w) = &mut st.win else { return Ok(()) };
        if let Some((row, e)) = &mut st.edit {
            let (mut save_rule, mut cancel) = (false, false);
            let mut open = true;
            let mut err = None;
            egui::Window::new("Edit Blue Book Rule").id(egui::Id::unique("bb_rule_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("bb_rule_fields").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    ui.label("Rule");
                    let mut t = cd_core::bluebook::rule_type_description(e.rule.rule_type).to_string();
                    ui.add_enabled(false, TextEdit::singleline(&mut t).desired_width(240.0));
                    ui.end_row();
                    ui.label("Limit Type");
                    ui.vertical(|ui| {
                        for (i, name) in LIMIT_TYPES.iter().enumerate() {
                            if ui.selectable_label(e.limit_type == i, *name).clicked() {
                                e.limit_type = i;
                                e.limit_type_changed();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Limit Value");
                    let read_only = e.limit_type == 0;
                    ui.add_enabled(!read_only, TextEdit::singleline(&mut e.limit_value).desired_width(80.0));
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save_rule = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
            if save_rule {
                let (i, ed) = (*row, e.clone());
                match w.edit_save(i, &ed) {
                    Ok(()) => st.edit = None,
                    Err(m) => err = Some(m),
                }
            }
            if cancel || !open {
                st.edit = None;
            }
            if err.is_some() {
                st.message = err;
            }
            return Ok(());
        }
        let mut open = true;
        let (mut up, mut down, mut save_btn, mut cancel) = (false, false, false, false);
        let mut dbl = None;
        let mut clicked = None;
        let mut feature_changed = false;
        let mut plan_toggled = false;
        egui::Window::new("Insurance Blue Book").id(egui::Id::unique("bb_rules")).default_size([760.0, 520.0]).max_size([900.0, 680.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Blue Book Feature").strong());
                    for (i, name) in FEATURE_CHOICES.iter().enumerate() {
                        if ui.selectable_label(w.feature == i, *name).clicked() && w.feature != i {
                            w.feature = i;
                            feature_changed = true;
                        }
                    }
                });
                ui.add_space(16.0);
                ui.add_enabled_ui(w.feature == 2, |ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Blue Book Settings").strong());
                        ui.horizontal(|ui| {
                            ui.label("UCR Fee Percent");
                            ui.add(TextEdit::singleline(&mut w.ucr_percent).desired_width(50.0));
                        });
                        ui.checkbox(&mut w.anon_share, "Anonymously share insurance payment data");
                        if ui.checkbox(&mut w.use_plan_num, "Use plan number in hierarchy").clicked() {
                            plan_toggled = true;
                        }
                        ui.label("Allowed Fee Method");
                        for (i, name) in METHOD_CHOICES.iter().enumerate() {
                            if ui.selectable_label(w.method == i, *name).clicked() {
                                w.method = i;
                            }
                        }
                    });
                });
            });
            ui.add_space(6.0);
            let mut g = Grid::new("Rules", &[("RuleType", 260.0), ("Matching", 130.0), ("LimitType", 70.0), ("LimitValue", 70.0)]);
            for r in w.rows() {
                g.add(cells(r.to_vec()));
            }
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2((ui.available_width() - 90.0).max(300.0), 200.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "bb_rules_rows", &g, st.sel);
                clicked = r.clicked;
                dbl = r.double_clicked;
                ui.vertical(|ui| {
                    up = ui.add(Button::new("Up").min_size(vec2(70.0, 26.0))).clicked();
                    down = ui.add(Button::new("Down").min_size(vec2(70.0, 26.0))).clicked();
                });
            });
            ui.label("*Allowed fees from received claims come from primary claims on category percentage plans with Use Blue Book checked.");
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                save_btn = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
            });
        });
        let _ = plan_toggled;
        if feature_changed {
            w.feature_changed();
        }
        if let Some(i) = clicked {
            st.sel = Some(i);
        }
        if let Some(i) = dbl {
            match w.edit_open(i) {
                Ok(e) => st.edit = Some((i, e)),
                Err(m) => st.message = Some(m),
            }
        }
        if up || down {
            match w.move_rule(st.sel, up) {
                Ok(sel) => st.sel = sel,
                Err(m) => st.message = Some(m),
            }
        }
        if save_btn {
            st.legacy = None;
            st.share = None;
            return save(st, s);
        }
        if cancel || !open {
            st.win = None;
            s.db.ensure_connected().map_err(|e| e.to_string())?;
            s.blue_book_rules_closed().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Save, with the questions answered so far; closes the window when done.
fn save(st: &mut State, s: &mut cd_core::Session) -> Outcome<()> {
    let Some(w) = &mut st.win else { return Ok(()) };
    s.db.ensure_connected().map_err(|e| e.to_string())?;
    match s.blue_book_rules_save(w, st.legacy, st.share) {
        Ok(RulesSaved::Ask(k, text)) => st.ask = Some((k, text)),
        Ok(RulesSaved::Done(done)) => {
            st.win = None;
            s.blue_book_rules_closed().map_err(|e| e.to_string())?;
            // The "Done." box shows after the window has gone (24.3 shows it during Save).
            st.message = done;
        }
        Err(e) => st.message = Some(e.0),
    }
    Ok(())
}
