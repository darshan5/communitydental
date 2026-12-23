//! The group note window (FormProcGroup): the note over several completed procedures, Save, Delete, Cancel.
use super::shell::Main;
use super::Outcome;
use cd_core::group_note::GroupNote;
use cd_core::format::short_date;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) struct GroupNoteWindow {
    pub view: GroupNote,
    pub note: String,
    pub confirm_delete: bool,
    pub confirm_lose: bool,
    pub error: Option<String>,
}

impl Main {
    pub(super) fn open_group_note(&mut self, v: GroupNote) {
        let note = v.old_note.clone();
        self.group_note = Some(Box::new(GroupNoteWindow { view: v, note, confirm_delete: false, confirm_lose: false, error: None }));
    }

    pub(super) fn show_group_note(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = &mut self.group_note else { return Ok(()) };
        let mut closed = false;
        if w.confirm_delete || w.confirm_lose {
            let text = if w.confirm_delete { "Delete this group note?" } else { "Note has been changed.  Unsaved changes will be lost.  Continue?" };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("group_note_q")).show(ctx, |ui| {
                ui.label(text);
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
                None => return Ok(()),
                Some(false) => {
                    w.confirm_delete = false;
                    w.confirm_lose = false;
                    return Ok(());
                }
                Some(true) => {
                    self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                    let r = if w.confirm_delete { self.session.group_note_delete(&w.view) } else { self.session.group_note_cancel(&w.view) };
                    w.confirm_delete = false;
                    w.confirm_lose = false;
                    match r {
                        Ok(()) => closed = true,
                        Err(e) => w.error = Some(e.0),
                    }
                }
            }
        } else {
            let (mut save, mut delete, mut cancel) = (false, false, false);
            let v = &w.view;
            egui::Modal::new(egui::Id::unique("group_note")).show(ctx, |ui| {
                ui.set_min_width(640.0);
                ui.set_max_width(640.0);
                ui.label(RichText::new("Group Note").strong().size(15.0));
                egui::Grid::new("gn_top").num_columns(2).show(ui, |ui| {
                    ui.label("Date");
                    ui.label(short_date(v.group.proc_date));
                    ui.end_row();
                    ui.label("Entry Date");
                    ui.label(short_date(v.group.date_entry_c));
                    ui.end_row();
                });
                ui.label(RichText::new("Procedures").strong());
                for p in &v.procs {
                    ui.label(format!("{}  #{} {}  {:.2}", short_date(p.proc_date), p.tooth_num, p.surf, p.proc_fee));
                }
                ui.label(RichText::new("Notes").strong());
                ui.add_enabled(v.can_edit && !v.signed, TextEdit::multiline(&mut w.note).desired_width(620.0).desired_rows(8));
                if v.signed {
                    ui.weak("Signed note: changing a signed note, signatures, locking, Rx and exam sheets are not built yet in this program.");
                }
                if let Some(e) = &w.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    delete = ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if delete {
                w.confirm_delete = true;
            }
            if cancel {
                if w.view.old_note.replace('\r', "").trim() != w.note.replace('\r', "").trim() {
                    w.confirm_lose = true;
                } else {
                    self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                    self.session.group_note_cancel(&w.view).map_err(|e| e.0)?;
                    closed = true;
                }
            }
            if save {
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                match self.session.group_note_save(&w.view, &w.note) {
                    Ok(()) => closed = true,
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        if closed {
            self.group_note = None;
            if let Some(c) = &mut self.chart {
                c.refresh(&mut self.session).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}
