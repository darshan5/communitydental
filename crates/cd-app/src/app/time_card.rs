//! The time card window (View Time Card, View Breaks, or double-click an employee in the Manage module).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::time_card::TimeCardView;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) struct TimeCardWindow {
    pub view: TimeCardView,
    pub selected: Option<usize>,
    pub error: Option<String>,
}

impl Main {
    pub(super) fn open_time_card(&mut self, employee_num: i64, breaks: bool) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match self.session.time_card_open(employee_num, breaks) {
            Ok(view) => self.time_card = Some(Box::new(TimeCardWindow { view, selected: None, error: None })),
            Err(e) => self.manage_ui.message = Some(e.0),
        }
        Ok(())
    }

    pub(super) fn show_time_card(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = &mut self.time_card else { return Ok(()) };
        let s = &mut self.session;
        let v = &mut w.view;
        let (mut close, mut left, mut right, mut save_note) = (false, false, false, false);
        let mut breaks: Option<bool> = None;
        if v.breaks {
            // timerUpdateBreak: a break still going counts up.
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            let _ = s.time_card_fill_main(v, false);
        }
        egui::Modal::new(egui::Id::unique("time_card")).show(ctx, |ui| {
            ui.set_min_width(1000.0);
            ui.label(RichText::new(&v.title).strong().size(15.0));
            ui.horizontal(|ui| {
                left = ui.button("<").on_hover_text("Previous pay period").clicked();
                let p = &v.periods[v.period];
                ui.label(format!("Pay Period  {}  to  {}", cd_core::format::short_date_raw(p.date_start), cd_core::format::short_date_raw(p.date_stop)));
                if chrono::Datelike::year(&p.date_paycheck) > 1880 {
                    ui.label(format!("   Paycheck Date  {}", cd_core::format::short_date_raw(p.date_paycheck)));
                }
                right = ui.button(">").on_hover_text("Next pay period").clicked();
                if v.allow_break {
                    ui.separator();
                    if ui.radio(!v.breaks, "Time Card").clicked() {
                        breaks = Some(false);
                    }
                    if ui.radio(v.breaks, "Breaks").clicked() {
                        breaks = Some(true);
                    }
                }
            });
            let mut g = cd_core::grid::Grid::new(if v.breaks { "Breaks" } else { "Time Card" }, &v.columns);
            for r in &v.rows {
                let row = g.add(cd_core::grid::cells(r.cells.clone()));
                for &k in &r.red {
                    if let Some(c) = row.cells.get_mut(k) {
                        c.color = Some(0xFF0000);
                    }
                }
            }
            let (rect, _) = ui.allocate_exact_size(vec2(980.0, 420.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "time_card_rows", &g, w.selected);
            if let Some(i) = r.clicked {
                w.selected = Some(i);
            }
            if r.double_clicked.is_some() {
                w.error = Some("Editing clock events and adjustments is not built yet in this program.".into());
            }
            if !v.breaks {
                egui::Grid::new("time_card_totals").num_columns(3).spacing([12.0, 3.0]).show(ui, |ui| {
                    for (label, (a, b)) in ["Regular Time", "Overtime", "Rate 2", "Rate 3", "PTO", "Unpaid Protected Leave"].iter().zip(&v.totals) {
                        ui.label(*label);
                        ui.label(RichText::new(a).monospace());
                        ui.label(RichText::new(b).monospace());
                        ui.end_row();
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label("Note");
                ui.add(TextEdit::multiline(&mut v.note_text).desired_width(500.0).desired_rows(2));
            });
            if let Some(e) = &w.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                for b in ["Add Adjustment", "Calc Daily", "Calc Week OT", "Print"] {
                    if !v.breaks || b == "Print" {
                        ui.add_enabled(false, Button::new(b)).on_disabled_hover_text("Not built yet in this program.");
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    save_note = ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).on_hover_text("Save the pay period note").clicked();
                });
            });
        });
        w.error = w.error.take().filter(|_| !(left || right || breaks.is_some()));
        let r = if left || right {
            s.time_card_move(v, right)
        } else if let Some(b) = breaks {
            s.time_card_show_breaks(v, b)
        } else if save_note {
            s.time_card_save_note(v)
        } else {
            Ok(())
        };
        if let Err(e) = r {
            w.error = Some(e.0);
        }
        if close {
            // 24.3 saves the note only with Save or the arrows; closing refreshes the module.
            self.time_card = None;
            self.manage_ui.loaded = false;
        }
        Ok(())
    }
}
