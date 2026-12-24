//! Setup windows of this group. `menu` adds this group's items to the Setup menu; `show` draws its open windows.
use super::shell::Main;
use super::Outcome;
use eframe::egui;

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {}

impl Main {
    /// This group's entries in the Setup menu (or the Lists menu where 24.3 has them there): `lists` is true when called
    /// for the Lists menu.
    pub(super) fn setup_core_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        let _ = (ui, lists);
    }

    /// Draws this group's open windows each frame.
    pub(super) fn setup_core_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let _ = ctx;
        Ok(())
    }
}
