//! The Family module.
use super::shell::Main;
use super::widgets::grid;
use super::Outcome;
use cd_core::family::FamilyModule;
use eframe::egui::{self, vec2};

impl Main {
    pub(super) fn show_family(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        let Some(patient) = self.patient.clone() else {
            ui.vertical_centered(|ui| {
                ui.add_space(120.0);
                ui.label("Select a patient to see their family.");
            });
            return Ok(());
        };
        if self.family.as_ref().is_none_or(|f| f.patient.pat_num != patient.pat_num) {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            match self.session.family_module(patient.pat_num) {
                Ok(f) => self.family = Some(f),
                Err(e) => {
                    self.module = super::shell::Module::Appointments;
                    return Err(e.to_string());
                }
            }
        }
        let Some(f) = &self.family else { return Ok(()) };
        let mut pick = None;
        // As in the original: family members and recall across the top, patient information down the left, insurance beside it.
        let top = (ui.available_height() * 0.24).clamp(140.0, 240.0);
        egui::Panel::top("family_top").exact_size(top).show(ui, |ui| {
            let full = ui.available_size();
            ui.allocate_ui_with_layout(full, egui::Layout::left_to_right(egui::Align::Min), |ui| {
                let left = (full.x * 0.4).clamp(420.0, 560.0);
                ui.allocate_ui(vec2(left, full.y), |ui| {
                    let selected = f.family_grid.rows.iter().position(|r| r.key == f.patient.pat_num);
                    let r = grid(ui, "family_members", &f.family_grid, selected);
                    pick = r.clicked.or(r.double_clicked).map(|i| f.family_grid.rows[i].key);
                });
                ui.allocate_ui(vec2(ui.available_width(), full.y), |ui| {
                    grid(ui, "recall", &f.recall_grid, None);
                });
            });
        });
        egui::Panel::left("family_patient").resizable(true).default_size(300.0).min_size(240.0).show(ui, |ui| {
            grid(ui, "patient_info", &f.patient_grid, None);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            grid(ui, "insurance", &f.ins_grid, None);
        });
        match pick {
            Some(num) if num != patient.pat_num => self.select_patient_num(num),
            _ => Ok(()),
        }
    }
}

/// For tests.
#[allow(dead_code)]
pub(super) fn loaded(f: &Option<FamilyModule>) -> bool {
    f.is_some()
}
