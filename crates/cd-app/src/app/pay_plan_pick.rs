//! FormPayPlanSelect for patient payment plans: the grid, "Show Active Only", OK, Cancel and (when asked for) None.
use super::widgets;
use cd_core::pay_plan_select::{visible_rows, PlanSelectRow};
use eframe::egui::{self, vec2, Button, Color32, RichText};

pub(super) struct PlanPick {
    pub rows: Vec<PlanSelectRow>,
    /// The selected row among those shown (the first when it opens; none after "Show Active Only" refills it).
    pub sel: Option<usize>,
    pub active_only: bool,
    /// "Attach to payment plan?" with a None button (a payment saved without splits).
    pub include_none: bool,
    pub error: Option<String>,
}

pub(super) enum PlanPickAnswer {
    /// A plan, or 0 for None.
    Picked(i64),
    Cancel,
}

impl PlanPick {
    pub fn new(rows: Vec<PlanSelectRow>, include_none: bool) -> PlanPick {
        let sel = if rows.is_empty() { None } else { Some(0) };
        PlanPick { rows, sel, active_only: false, include_none, error: None }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<PlanPickAnswer> {
        let mut answer = None;
        let title = if self.include_none { "Attach to payment plan?" } else { "Select Payment Plan" };
        egui::Modal::new(egui::Id::unique("pay_plan_select")).show(ctx, |ui| {
            ui.set_min_width(600.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).strong().size(15.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.checkbox(&mut self.active_only, "Show Active Only").changed() {
                        self.sel = None;
                    }
                });
            });
            if self.include_none {
                ui.label("Select a payment plan to attach this payment to, or None to leave it unattached.");
            }
            let shown: Vec<PlanSelectRow> = visible_rows(&self.rows, self.active_only).into_iter().cloned().collect();
            let mut g = cd_core::grid::Grid::new("Payment Plans", &[("Date", 70.0), ("Patient", 100.0), ("Category", 80.0), ("Total Cost", 80.0), ("Balance", 80.0), ("Due Now", 80.0), ("Active", 80.0)]);
            for r in &shown {
                g.add(cd_core::grid::cells(r.cells.clone()));
            }
            let current = self.sel;
            let (rect, _) = ui.allocate_exact_size(vec2(600.0, 160.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid_with(&mut child, "pay_plan_select_grid", &g, |i| Some(i) == current);
            if let Some(i) = r.clicked {
                self.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                answer = shown.get(i).map(|x| PlanPickAnswer::Picked(x.pay_plan_num));
            }
            if let Some(e) = &self.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                if self.include_none && ui.add(Button::new("None").min_size(vec2(75.0, 24.0))).clicked() {
                    answer = Some(PlanPickAnswer::Picked(0));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(PlanPickAnswer::Cancel);
                    }
                    if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                        match self.sel.and_then(|i| shown.get(i)) {
                            Some(x) => answer = Some(PlanPickAnswer::Picked(x.pay_plan_num)),
                            None => self.error = Some("Please select a payment plan first.".into()),
                        }
                    }
                });
            });
        });
        answer
    }
}
