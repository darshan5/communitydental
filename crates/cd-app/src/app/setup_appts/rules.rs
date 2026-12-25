//! Setup > Appointments > Appointment Rules (FormApptRules) and its edit window (FrmApptRuleEdit).
use super::super::shell::Main;
use super::super::widgets;
use super::super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_appts::rules::ApptRulesSetup;
use cd_model::AppointmentRule;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

/// The open windows.
#[derive(Default)]
pub(in super::super) struct RulesState {
    pub(in super::super) win: Option<ApptRulesSetup>,
    /// The rule being edited, whether it is new, and the message shown under it.
    pub(in super::super) edit: Option<(AppointmentRule, bool)>,
    pub(in super::super) error: Option<String>,
}

impl Main {
    /// Opens the list (the Setup permission).
    pub(in super::super) fn appt_rules_open(&mut self) {
        match self.session.appt_rules_open() {
            Ok(v) => self.setup_appts.rules.win = Some(v),
            Err(e) => self.setup_appts.notice = Some(e.0),
        }
    }

    pub(in super::super) fn appt_rules_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let s = &mut self.session;
        let st = &mut self.setup_appts.rules;
        if let Some((r, is_new)) = &mut st.edit {
            let (mut save, mut delete, mut cancel) = (false, false, false);
            let mut open = true;
            egui::Window::new("Edit Appointment Rule").id(egui::Id::unique("sa_rule_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sa_rule_fields").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut r.rule_desc).desired_width(260.0));
                    ui.end_row();
                    ui.label("Code Start");
                    ui.add(TextEdit::singleline(&mut r.code_start).desired_width(100.0));
                    ui.end_row();
                    ui.label("Code End");
                    ui.add(TextEdit::singleline(&mut r.code_end).desired_width(100.0));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut r.is_enabled, "Enabled");
                    ui.end_row();
                });
                if let Some(e) = &st.error {
                    ui.colored_label(egui::Color32::DARK_RED, e);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    delete = ui.add(Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                    });
                });
            });
            let is_new = *is_new;
            let mut closed_ok = false;
            if save {
                s.db.ensure_connected().map_err(|e| e.to_string())?;
                let mut rule = r.clone();
                match s.appt_rule_save(&mut rule, is_new) {
                    Ok(()) => closed_ok = true,
                    Err(e) => st.error = Some(e.0),
                }
            }
            if delete {
                if !is_new {
                    let rule = r.clone();
                    s.appt_rule_delete(&rule).map_err(|e| e.to_string())?;
                    closed_ok = true;
                } else {
                    st.edit = None;
                    st.error = None;
                }
            }
            if closed_ok || cancel || !open {
                st.edit = None;
                st.error = None;
                if let Some(v) = &mut st.win {
                    // A double-click always counts as a change; an Add only when it was saved, as 24.3 does.
                    if !is_new || closed_ok {
                        v.changed = true;
                    }
                    s.appt_rules_refill(v).map_err(|e| e.to_string())?;
                }
            }
            return Ok(());
        }
        let Some(v) = &mut st.win else { return Ok(()) };
        let mut open = true;
        let (mut add, mut close) = (false, false);
        let mut dbl = None;
        egui::Window::new("Appointment Rules").id(egui::Id::unique("sa_rules")).default_size([520.0, 360.0]).max_size([800.0, 600.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("", &[("Description", 200.0), ("Start Code", 100.0), ("End Code", 100.0), ("Enabled", 50.0)]);
            for r in v.rows() {
                g.add(cells(r));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), (ui.available_height() - 40.0).max(120.0)), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "sa_rules_rows", &g, None);
            dbl = r.double_clicked;
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if let Some(i) = dbl {
            if let Some(r) = v.rules.get(i) {
                st.edit = Some((r.clone(), false));
            }
        }
        if add {
            st.edit = Some((AppointmentRule { is_enabled: true, ..Default::default() }, true));
        }
        if !open || close {
            let v = st.win.take().unwrap_or_default();
            s.db.ensure_connected().map_err(|e| e.to_string())?;
            s.appt_rules_close(&v).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
