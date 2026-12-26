//! The group note window (FormProcGroup): the note over several completed procedures, Save, Delete, Cancel.
use super::shell::Main;
use super::Outcome;
use cd_core::group_note::GroupNote;
use cd_core::format::short_date;
use eframe::egui::{self, vec2, Button, Color32, RichText};

pub(super) struct GroupNoteWindow {
    pub view: GroupNote,
    pub note: String,
    pub confirm_delete: bool,
    pub confirm_lose: bool,
    pub error: Option<String>,
    /// FormProcNoteAppend's text, while it is open.
    pub append: Option<String>,
    /// The note's signature box and the append window's box.
    pub sig: super::sig_box::SigBox,
    pub append_sig: super::sig_box::SigBox,
    /// The re-sign question is showing (OK saves without the signature); `lock` when Lock asked it.
    pub confirm_resign: bool,
}

impl Main {
    pub(super) fn open_group_note(&mut self, v: GroupNote) {
        let note = v.old_note.clone();
        let sig = super::sig_box::SigBox::shown(&v.sig_shown);
        self.group_note = Some(Box::new(GroupNoteWindow {
            view: v,
            note,
            confirm_delete: false,
            confirm_lose: false,
            error: None,
            append: None,
            sig,
            append_sig: Default::default(),
            confirm_resign: false,
        }));
    }

    pub(super) fn show_group_note(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = &mut self.group_note else { return Ok(()) };
        let mut closed = false;
        if let Some(text) = &mut w.append {
            // FormProcNoteAppend: the text to add to the locked note.
            let (mut ok, mut cancel) = (false, false);
            let can_sign = w.view.can_sign;
            let append_sig = &mut w.append_sig;
            egui::Modal::new(egui::Id::unique("group_note_append")).show(ctx, |ui| {
                ui.set_min_width(460.0);
                ui.label(RichText::new("Append to Note").strong());
                ui.add(egui::TextEdit::multiline(text).desired_width(440.0).desired_rows(5));
                ui.label("Signature");
                super::sig_box::show(ui, append_sig, can_sign, vec2(362.0, 79.0));
                if !can_sign {
                    ui.weak("Notes can only be signed by providers.");
                }
                ui.horizontal(|ui| {
                    ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
            if cancel {
                w.append = None;
            } else if ok {
                let text = text.clone();
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                let points = w.append_sig.points();
                match self.session.group_note_append_signed(&w.view, &text, &points) {
                    Ok(()) => closed = true,
                    Err(e) => w.error = Some(e.0),
                }
                w.append = None;
            }
        } else if w.confirm_resign {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("group_note_resign")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(cd_core::Session::GROUP_NOT_RESIGNED);
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => return Ok(()),
                Some(false) => w.confirm_resign = false,
                Some(true) => {
                    w.confirm_resign = false;
                    self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                    let sig = w.sig.changed.then(|| w.sig.points());
                    match self.session.group_note_save_signed(&w.view, &w.note, sig.as_deref(), true, false) {
                        Ok(_) => closed = true,
                        Err(e) => w.error = Some(e.0),
                    }
                }
            }
        } else if w.confirm_delete || w.confirm_lose {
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
            let (mut lock, mut invalidate, mut append) = (false, false, false);
            let v = &w.view;
            let sig = &mut w.sig;
            let me = self.session.user.user_name.clone();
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
                ui.allocate_ui(vec2(560.0, 140.0), |ui| {
                    super::widgets::grid(ui, "gn_procs", &v.grid, None);
                });
                ui.label(RichText::new("Notes").strong());
                let before = w.note.clone();
                super::spell::note_qp_enabled(ui, v.can_edit, &mut w.note, super::note_box::NoteOpts::qp_auto(1), |t| t.desired_width(620.0).desired_rows(8));
                // textNotes_TextChanged: a change clears the original signature.
                if w.note != before && !sig.changed {
                    sig.clear();
                }
                ui.horizontal(|ui| {
                    ui.label("User");
                    let mut name = if sig.changed { me.clone() } else { v.note_user_name.clone() };
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut name).desired_width(120.0));
                    ui.label("Signature");
                    super::sig_box::show(ui, sig, v.can_edit && v.can_sign, vec2(362.0, 79.0));
                });
                if !v.can_sign {
                    ui.weak("Notes can only be signed by providers.");
                }
                if v.invalid {
                    ui.colored_label(Color32::DARK_RED, "Invalid");
                } else if v.locked {
                    ui.colored_label(Color32::DARK_RED, "Locked");
                }
                if v.signed {
                    ui.weak("Rx and exam sheets from a group note are not built yet in this program.");
                }
                if let Some(e) = &w.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    delete = ui.add_enabled(!v.locked && !v.invalid && v.can_edit, Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                    if v.can_lock {
                        lock = ui.add_enabled(v.lock_enabled, Button::new("Lock").min_size(vec2(75.0, 24.0))).clicked();
                    }
                    if v.locked && !v.invalid {
                        invalidate = ui.add(Button::new("Invalidate").min_size(vec2(75.0, 24.0))).clicked();
                        append = ui.add(Button::new("Append").min_size(vec2(75.0, 24.0))).clicked();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add_enabled(!v.locked && !v.invalid, Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if delete {
                w.confirm_delete = true;
            }
            if append {
                w.append = Some(String::new());
            }
            if lock {
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                let sig = w.sig.changed.then(|| w.sig.points());
                match self.session.group_note_save_signed(&w.view, &w.note, sig.as_deref(), true, true) {
                    Ok(_) => closed = true,
                    Err(e) => w.error = Some(e.0),
                }
            }
            if invalidate {
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                match self.session.group_note_invalidate(&w.view) {
                    Ok(()) => closed = true,
                    Err(e) => w.error = Some(e.0),
                }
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
                let sig = w.sig.changed.then(|| w.sig.points());
                match self.session.group_note_save_signed(&w.view, &w.note, sig.as_deref(), false, false) {
                    Ok(true) => closed = true,
                    Ok(false) => w.confirm_resign = true,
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
