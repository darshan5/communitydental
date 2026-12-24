//! Manage > Backup: export the database to a folder (and copy the images folder too, if asked).
use super::shell::Main;
use super::Outcome;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) struct BackupState {
    pub folder: String,
    pub images: bool,
    pub status: Option<String>,
    pub error: Option<String>,
}

impl Main {
    pub(super) fn open_backup(&mut self) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match self.session.backup_open() {
            Ok(folder) => self.backup = Some(Box::new(BackupState { folder, images: false, status: None, error: None })),
            Err(e) => self.manage_ui.message = Some(e.0),
        }
        Ok(())
    }

    pub(super) fn show_backup(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(b) = &mut self.backup else { return Ok(()) };
        let (mut run, mut close) = (false, false);
        egui::Modal::new(egui::Id::unique("backup")).show(ctx, |ui| {
            ui.set_min_width(520.0);
            ui.label(RichText::new("Backup").strong().size(15.0));
            ui.label("Exports the whole database to a file in the folder (definitions and rows a MariaDB or MySQL server can load).");
            ui.horizontal(|ui| {
                ui.label("Backup TO folder");
                ui.add(TextEdit::singleline(&mut b.folder).desired_width(320.0));
            });
            ui.checkbox(&mut b.images, "Also copy the images folder (A to Z)");
            if let Some(st) = &b.status {
                ui.colored_label(Color32::DARK_GREEN, st);
            }
            if let Some(e) = &b.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                run = ui.add(Button::new(RichText::new("Backup").strong()).min_size(vec2(90.0, 24.0))).clicked();
                ui.add_enabled(false, Button::new("Restore")).on_disabled_hover_text("Restoring is not built yet in this program; load the file with the database server's own tools.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if run {
            b.error = None;
            b.status = None;
            let (folder, images) = (b.folder.clone(), b.images);
            match self.session.backup_run(&folder, images, &mut |_| {}) {
                Ok(r) => {
                    let mut t = format!("Done: {} tables, {} rows to {}", r.tables, r.rows, r.file.display());
                    if images {
                        t += &format!("; {} image files copied", r.images);
                    }
                    if let Some(b) = &mut self.backup {
                        b.status = Some(t);
                    }
                }
                Err(e) => {
                    if let Some(b) = &mut self.backup {
                        b.error = Some(e.0);
                    }
                }
            }
        }
        if close {
            self.backup = None;
        }
        Ok(())
    }
}
