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
        let mut pick = None;
        let mut edit: Option<(i64, bool)> = None;
        let mut pat_field: Option<(String, i64)> = None;
        // gridPat's Referral rows: the patient's referrals window.
        let mut referrals = false;
        // As in the original: family members and recall across the top, patient information down the left, insurance beside it.
        let mut toolbar_result = Ok(());
        egui::Panel::top("family_toolbar").show(ui, |ui| {
            toolbar_result = self.family_toolbar(ui, patient.pat_num);
        });
        toolbar_result?;
        let Some(f) = &self.family else { return Ok(()) };
        let top = (ui.available_height() * 0.24).clamp(140.0, 240.0);
        egui::Panel::top("family_top").exact_size(top).show(ui, |ui| {
            let full = ui.available_size();
            ui.allocate_ui_with_layout(full, egui::Layout::left_to_right(egui::Align::Min), |ui| {
                let left = (full.x * 0.4).clamp(420.0, 560.0);
                ui.allocate_ui(vec2(left, full.y), |ui| {
                    let selected = f.family_grid.rows.iter().position(|r| r.key == f.patient.pat_num);
                    let r = grid(ui, "family_members", &f.family_grid, selected);
                    pick = r.clicked.or(r.double_clicked).map(|i| f.family_grid.rows[i].key);
                    // gridFamily_CellDoubleClick: the edit window for the patient just picked (no terminal check).
                    if let Some(i) = r.double_clicked {
                        edit = Some((f.family_grid.rows[i].key, false));
                    }
                });
                ui.allocate_ui(vec2(ui.available_width(), full.y), |ui| {
                    grid(ui, "recall", &f.recall_grid, None);
                });
            });
        });
        egui::Panel::left("family_patient").resizable(true).default_size(300.0).min_size(240.0).show(ui, |ui| {
            let r = grid(ui, "patient_info", &f.patient_grid, None);
            // gridPat_CellDoubleClick: rows without a link of their own (and the masked SS# and birthdate rows).
            if let Some(i) = r.double_clicked {
                if matches!(f.patient_grid.rows[i].tag.as_str(), "" | "SS#" | "DOB") {
                    edit = Some((f.patient.pat_num, true));
                } else if f.patient_grid.rows[i].tag == "Referral" {
                    referrals = true;
                } else if matches!(f.patient_grid.rows[i].tag.as_str(), "PatFieldDef" | "PatField") {
                    pat_field = Some((f.patient_grid.rows[i].tag.clone(), f.patient_grid.rows[i].key));
                }
            }
        });
        // gridIns' double click for a patient with a discount plan (the toolbar's button is in the toolbar).
        let mut discount_grid = false;
        let mut plan_col: Option<usize> = None;
        let mut super_pick = None;
        if let Some((g, sel)) = &f.super_grid {
            let width: f32 = g.columns.iter().map(|c| c.width).sum::<f32>() + 16.0;
            egui::Panel::left("family_super").exact_size(width).show(ui, |ui| {
                let r = grid(ui, "super_family", g, *sel);
                // gridSuperFam_CellClick: the family's guarantor picked.
                super_pick = r.clicked.map(|i| g.rows[i].key);
            });
        }
        egui::CentralPanel::default().show(ui, |ui| {
            let r = grid(ui, "insurance", &f.ins_grid, None);
            if r.double_clicked.is_some() && f.discount_plan_num != 0 {
                discount_grid = true;
            } else if let Some(i) = r.double_clicked {
                // Rows tagged for the insurance history window aren't the plan's own rows.
                if f.ins_grid.rows.get(i).is_some_and(|row| row.tag.is_empty()) {
                    plan_col = r.double_clicked_col;
                }
            }
        });
        let shown_plan = f.discount_plan_num;
        if discount_grid {
            self.discount_plan_family_grid(patient.pat_num, shown_plan);
        }
        if let Some(col) = plan_col {
            self.acct_ins_open(patient.pat_num, col)?;
        }
        match pick.or(super_pick) {
            Some(num) if num != patient.pat_num => self.select_patient_num(num)?,
            _ => {}
        }
        if referrals {
            self.referrals_open(patient.pat_num);
        }
        if let Some((tag, key)) = pat_field {
            self.note_tools_open_pat_field(&tag, key, patient.pat_num, false);
        }
        match edit {
            Some((num, terminal)) => self.patient_edit_existing(num, terminal),
            None => Ok(()),
        }
    }
}

/// For tests.
#[allow(dead_code)]
pub(super) fn loaded(f: &Option<FamilyModule>) -> bool {
    f.is_some()
}
