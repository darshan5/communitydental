//! The appointment's fields in Edit Appointment (gridFields_CellDoubleClick in 24.3): FrmApptFieldEdit for a text field,
//! FrmApptFieldPickEdit for a pick list.
use super::{ApptEditForm, Question};
use cd_core::appt_fields::ApptFieldEditor;
use cd_core::grid::{cells, Grid};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

/// The field window open over Edit Appointment.
pub(crate) struct FieldEdit {
    pub editor: ApptFieldEditor,
    /// The text box (FrmApptFieldEdit).
    pub value: String,
    /// The pick list's selection (FrmApptFieldPickEdit).
    pub sel: Option<usize>,
    pub notice: Option<String>,
}

impl ApptEditForm {
    /// gridFields_CellDoubleClick: a new appointment is written first (UpdateListAndDB(isClosing: false)), then the field's
    /// window opens.
    pub(super) fn open_field(&mut self, s: &mut Session, index: usize) -> Result<(), String> {
        if self.edit.appt.apt_num == 0 {
            let mut c = self.changes.clone();
            c.frequency_ok = true;
            let out = s.save_appt_full(&self.edit, &c).map_err(|e| e.to_string())?;
            if let Some(ask) = out.ask {
                self.question = Some(Question::Save(ask));
                return Ok(());
            }
            let changes = self.changes.clone();
            self.edit = s.appt_edit(out.apt_num).map_err(|e| e.to_string())?;
            self.changes = cd_core::appt_edit::ApptChanges { status: self.edit.appt.apt_status, ..changes };
            self.saved_new = Some(out.apt_num);
        }
        let rows = s.appt_fields(self.edit.appt.apt_num).map_err(|e| e.to_string())?;
        let Some(row) = rows.get(index) else { return Ok(()) };
        let editor = s.appt_field_editor(self.edit.appt.apt_num, row).map_err(|e| e.to_string())?;
        let (value, sel) = match &editor {
            ApptFieldEditor::Text(f) => (f.field_value.clone(), None),
            ApptFieldEditor::Pick(_, _, sel) => (String::new(), *sel),
        };
        self.field_edit = Some(FieldEdit { editor, value, sel, notice: None });
        Ok(())
    }

    /// The field's window; true while it shows.
    pub(super) fn show_field_edit(&mut self, ctx: &egui::Context, s: &mut Session) -> Result<bool, String> {
        let Some(fe) = &mut self.field_edit else { return Ok(false) };
        if let Some(m) = fe.notice.clone() {
            egui::Modal::new(egui::Id::unique("ae_field_notice")).show(ctx, |ui| {
                ui.label(&m);
                if ui.button("OK").clicked() {
                    fe.notice = None;
                }
            });
            return Ok(true);
        }
        let mut done: Option<bool> = None;
        match &fe.editor {
            ApptFieldEditor::Text(f) => {
                let name = f.field_name.clone();
                egui::Modal::new(egui::Id::unique("ae_field_edit")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.label(RichText::new("Edit Appointment Field").strong());
                    ui.label(name);
                    let r = ui.add(TextEdit::multiline(&mut fe.value).desired_width(340.0).desired_rows(3));
                    if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift) {
                        done = Some(true);
                    }
                    ui.horizontal(|ui| {
                        if ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked() {
                            done = Some(true);
                        }
                        if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                            done = Some(false);
                        }
                    });
                });
            }
            ApptFieldEditor::Pick(f, items, _) => {
                let name = f.field_name.clone();
                let items = items.clone();
                egui::Modal::new(egui::Id::unique("ae_field_pick")).show(ctx, |ui| {
                    ui.set_width(300.0);
                    ui.label(RichText::new("Edit Appointment Field Pick List").strong());
                    ui.label(name);
                    let mut g = Grid::new("", &[("", 260.0)]);
                    for i in &items {
                        g.add(cells([i.clone()]));
                    }
                    let r = crate::app::widgets::grid_with_room(ui, "ae_field_pick_list", &g, 40.0, 420.0, |i| fe.sel == Some(i));
                    if let Some(i) = r.clicked {
                        fe.sel = Some(i);
                    }
                    ui.horizontal(|ui| {
                        if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                            done = Some(true);
                        }
                        if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                            done = Some(false);
                        }
                    });
                });
            }
        }
        let Some(ok) = done else { return Ok(true) };
        if ok {
            let (field, value) = match &fe.editor {
                ApptFieldEditor::Text(f) => (f.clone(), fe.value.clone()),
                ApptFieldEditor::Pick(f, items, _) => match fe.sel.and_then(|i| items.get(i)) {
                    Some(v) => (f.clone(), v.clone()),
                    None => {
                        fe.notice = Some("Please select an item in the list first.".into());
                        return Ok(true);
                    }
                },
            };
            s.appt_field_save(&field, &value).map_err(|e| e.to_string())?;
        }
        self.field_edit = None;
        // _tableFields read again and FillFields.
        self.edit.fields_grid = s.appt_fields_grid(self.edit.appt.apt_num).map_err(|e| e.to_string())?;
        Ok(true)
    }
}
