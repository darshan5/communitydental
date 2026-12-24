//! Setup windows of this group. `setup_clinical_menu` adds this group's items to the Setup or Lists menu; `setup_clinical_show` draws
//! its open windows.
use super::shell::Main;
use super::Outcome;
use eframe::egui;

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {}

impl Main {
    pub(super) fn setup_clinical_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        let _ = (ui, lists);
    }

    pub(super) fn setup_clinical_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let _ = ctx;
        Ok(())
    }
}
