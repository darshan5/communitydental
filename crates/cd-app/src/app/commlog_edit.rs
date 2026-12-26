//! The Communication Item window (FrmCommItem) for a new or saved commlog: patient, user, Date / Time, the type, mode
//! and sent-or-received lists, the note (quick paste, auto notes), the signature, Delete and Save. A change to what the
//! signature covers clears it, as 24.3's handlers do.
use cd_core::commlog_edit::CommEdit;
use cd_core::Session;
use cd_model::Commlog;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

const MODES: [&str; 9] = ["None", "Email", "Mail", "Phone", "In Person", "Text", "Email and Text", "Phone and Text", "Fax"];
const SENT: [&str; 3] = ["Neither", "Sent", "Received"];

pub(super) struct CommWin {
    pub(super) edit: CommEdit,
    pub(super) sig: super::sig_box::SigBox,
    /// The values the signature covered when the window opened (a change clears it once).
    covered: (String, usize, usize, Option<usize>, String),
    error: Option<String>,
    ask_delete: bool,
    note_id: Option<egui::Id>,
}

/// How the window closed.
#[derive(Clone, Debug)]
pub(super) enum CommClosed {
    Saved(Commlog),
    Deleted,
    Cancelled,
}

impl CommWin {
    pub(super) fn new(edit: CommEdit) -> Self {
        let sig = super::sig_box::SigBox::shown(&edit.sig);
        let covered = (edit.date_text.clone(), edit.mode, edit.sent, edit.type_idx, edit.note.clone());
        CommWin { edit, sig, covered, error: None, ask_delete: false, note_id: None }
    }

    /// Opens the window on a commlog (new or saved); fails with 24.3's message without CommlogCreate for a new one.
    pub(super) fn open(s: &mut Session, commlog: Commlog, is_new: bool) -> Result<Self, String> {
        s.comm_edit_open(commlog, is_new).map(CommWin::new).map_err(|e| e.0)
    }
}

/// Draws the window; returns how it closed.
pub(super) fn show(ctx: &egui::Context, s: &mut Session, w: &mut CommWin) -> Option<CommClosed> {
    if let Some(e) = w.error.clone() {
        let mut ok = false;
        egui::Modal::new(egui::Id::unique("comm_item_msg")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(e);
            ok = ui.button("OK").clicked();
        });
        if ok {
            w.error = None;
        }
        return None;
    }
    if w.ask_delete {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("comm_item_del")).show(ctx, |ui| {
            ui.label("Delete?");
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
            Some(true) => {
                w.ask_delete = false;
                return match s.comm_edit_delete(&w.edit) {
                    Ok(()) => Some(CommClosed::Deleted),
                    Err(e) => {
                        w.error = Some(e.0);
                        None
                    }
                };
            }
            Some(false) => w.ask_delete = false,
            None => {}
        }
        return None;
    }
    let (mut save, mut delete, mut cancel) = (false, false, false);
    let editable = !w.edit.read_only;
    let modal = egui::Modal::new(egui::Id::unique("comm_item")).show(ctx, |ui| {
        ui.set_width(700.0);
        ui.label(RichText::new("Communication Item").strong().size(15.0));
        egui::Grid::new("comm_item_top").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Patient");
            ui.add_enabled(false, TextEdit::singleline(&mut w.edit.patient_name.clone()).desired_width(220.0));
            ui.label("User");
            ui.add_enabled(false, TextEdit::singleline(&mut w.edit.user_name.clone()).desired_width(160.0));
            ui.end_row();
            ui.label("Date / Time");
            ui.add_enabled(editable, TextEdit::singleline(&mut w.edit.date_text).desired_width(220.0));
            ui.label("Date Time Created");
            ui.add_enabled(false, TextEdit::singleline(&mut w.edit.created.clone()).desired_width(160.0));
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            // Fixed-height lists, so the window keeps its size.
            ui.vertical(|ui| {
                ui.set_width(170.0);
                ui.label("Type");
                egui::ScrollArea::vertical().id_salt("comm_types").max_height(150.0).min_scrolled_height(150.0).show(ui, |ui| {
                    for (i, d) in w.edit.types.iter().enumerate() {
                        if ui.add_enabled(editable, egui::Button::selectable(w.edit.type_idx == Some(i), &d.item_name)).clicked() {
                            w.edit.type_idx = Some(i);
                        }
                    }
                });
            });
            ui.vertical(|ui| {
                ui.set_width(150.0);
                ui.label("Mode");
                for (i, m) in MODES.iter().enumerate() {
                    if ui.add_enabled(editable, egui::Button::selectable(w.edit.mode == i, *m)).clicked() {
                        w.edit.mode = i;
                    }
                }
            });
            ui.vertical(|ui| {
                ui.set_width(130.0);
                ui.label("Sent or Received");
                for (i, m) in SENT.iter().enumerate() {
                    if ui.add_enabled(editable, egui::Button::selectable(w.edit.sent == i, *m)).clicked() {
                        w.edit.sent = i;
                    }
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Note");
            if ui.add_enabled(editable, Button::new("Auto Note")).clicked() {
                if let Some(id) = w.note_id {
                    super::note_box::request(id, super::note_box::NoteReq::AutoNote);
                }
            }
            if super::note_box::has_prompt(&w.edit.note) && ui.add_enabled(editable, Button::new("Edit Auto Note")).clicked() {
                if let Some(id) = w.note_id {
                    super::note_box::request(id, super::note_box::NoteReq::EditAutoNote(w.edit.note.clone()));
                }
            }
            if ui.add_enabled(editable, Button::new("Clear")).clicked() {
                w.edit.note.clear();
            }
        });
        let r = super::spell::note_qp_enabled(ui, editable, &mut w.edit.note, super::note_box::NoteOpts::qp_auto(3), |t| t.desired_rows(8).desired_width(f32::INFINITY));
        w.note_id = Some(r.id);
        ui.add_space(4.0);
        ui.label("Signature");
        if super::sig_box::show(ui, &mut w.sig, editable, vec2(362.0, 79.0)) {
            s.comm_edit_signed(&mut w.edit);
        }
        if w.sig.invalid {
            ui.colored_label(Color32::DARK_RED, "Invalid Signature");
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            delete = ui.add_enabled(editable, Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add_enabled(editable, Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    // ClearSignature_Handler: a change to the note, mode, direction, date or type clears a signature still showing.
    let now = (w.edit.date_text.clone(), w.edit.mode, w.edit.sent, w.edit.type_idx, w.edit.note.clone());
    if now != w.covered {
        if !w.sig.changed && !w.sig.is_blank() {
            w.sig.clear();
            s.comm_edit_signed(&mut w.edit);
        }
        w.covered = now;
    }
    if delete {
        if w.edit.is_new {
            return Some(CommClosed::Cancelled);
        }
        w.ask_delete = true;
        return None;
    }
    if save {
        let points = w.sig.changed.then(|| w.sig.points());
        return match s.comm_edit_save(&mut w.edit, points.as_deref()) {
            Ok(c) => Some(CommClosed::Saved(c)),
            Err(e) => {
                w.error = Some(e.0);
                None
            }
        };
    }
    if cancel || (modal.should_close() && w.edit.note == w.covered.4 && !w.sig.changed && w.edit.is_new && w.edit.note.trim().is_empty()) {
        return Some(CommClosed::Cancelled);
    }
    None
}
