//! The sheet import window (FormSheetImport for patient forms and medical histories), opened by the Forms window's
//! Import. Click the Do Import column to switch a row; double click the Import Value to change it.
use super::State;
use cd_core::sheets_fill::import::{ImportWindow, Kind};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, TextEdit};

pub struct ImportWin {
    pub w: ImportWindow,
    pub sel: Option<usize>,
    pub edit: Option<Edit>,
}

/// The box a double click opens on an import value.
pub enum Edit {
    Text { row: usize, value: String },
    Date { row: usize, value: String },
    Enum { row: usize, names: Vec<&'static str>, choice: Option<i64> },
    YesNo { row: usize, choice: usize },
    Referral { row: usize, list: Vec<cd_model::Referral>, choice: Option<usize> },
    Medication { row: usize, search: String, list: Vec<(i64, String)>, choice: Option<usize> },
}

const GENDERS: [&str; 4] = ["Male", "Female", "Unknown", "Other"];
const POSITIONS: [&str; 5] = ["Single", "Married", "Child", "Widowed", "Divorced"];
const CONTACTS: [&str; 9] = ["None", "DoNotCall", "HmPhone", "WkPhone", "WirelessPh", "Email", "SeeNotes", "Mail", "TextMessage"];

/// The Forms window's Import for a sheet: the import window, or the message that stops it.
pub fn open(st: &mut State, s: &mut Session, sheet_num: i64) {
    match s.sheet_import_open(sheet_num) {
        Ok(w) => {
            if let Some(m) = w.messages.first().cloned() {
                st.notice = Some(m);
            }
            st.import = Some(ImportWin { w, sel: None, edit: None });
        }
        Err(e) => st.notice = Some(e.0),
    }
}

fn medications(s: &mut Session, search: &str) -> Vec<(i64, String)> {
    let mut v = vec![];
    for m in s.db.select::<cd_model::Medication>("ORDER BY MedName", ()).unwrap_or_default() {
        let d = s.medication_description(m.medication_num).unwrap_or_default();
        if search.trim().is_empty() || d.to_lowercase().contains(&search.trim().to_lowercase()) {
            v.push((m.medication_num, d));
        }
    }
    v
}

/// gridMain_CellDoubleClick on the Import Value.
fn start_edit(st: &mut State, s: &mut Session, row: usize) {
    let Some(iw) = st.import.as_mut() else { return };
    let r = &iw.w.rows[row];
    if r.is_header {
        return;
    }
    if let Some(m) = iw.w.not_editable(row) {
        st.notice = Some(m);
        return;
    }
    iw.edit = Some(match r.kind {
        Kind::Referral => {
            let list = s.db.select::<cd_model::Referral>("WHERE IsHidden = 0 ORDER BY LName", ()).unwrap_or_default();
            Edit::Referral { row, list, choice: None }
        }
        Kind::Text => Edit::Text { row, value: r.imp_display.clone() },
        Kind::Date => Edit::Date { row, value: if r.imp_display == cd_core::sheets_fill::import::INVALID_DATE { r.new_display.clone() } else { r.imp_display.clone() } },
        Kind::Gender | Kind::Position | Kind::Contact => {
            let names: Vec<&'static str> = match r.kind {
                Kind::Gender => GENDERS.to_vec(),
                Kind::Position => POSITIONS.to_vec(),
                _ => CONTACTS.to_vec(),
            };
            let choice = if let cd_core::sheets_fill::import::Imp::Enum(n) = r.imp { Some(n) } else { None };
            Edit::Enum { row, names, choice }
        }
        Kind::Med if matches!(r.imp, cd_core::sheets_fill::import::Imp::MedPick(_)) => {
            let search = r.field_name.trim().to_string();
            let list = medications(s, &search);
            Edit::Medication { row, search, list, choice: None }
        }
        Kind::Med | Kind::Allergy | Kind::Disease => {
            let choice = match r.imp_display.as_str() {
                "Y" => 1,
                "N" => 2,
                _ => 0,
            };
            Edit::YesNo { row, choice }
        }
    });
}

pub fn show(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let mut close = false;
    let mut import = false;
    let mut toggle = None;
    let mut dbl = None;
    if let Some(iw) = st.import.as_mut() {
        let title = if iw.w.sheet.sheet_type == cd_model::SheetTypeEnum::MedicalHistory { "Medical History Import" } else { "Patient Form Import" };
        egui::Window::new(title).id(egui::Id::unique("sheet_import")).collapsible(false).resizable(false).max_size(vec2(840.0, 640.0)).show(ctx, |ui| {
            ui.label("Click Do Import to switch a row. Double click an Import Value to change it. Insurance fields are not imported here yet.");
            let g = iw.w.grid();
            let (rect, _) = ui.allocate_exact_size(vec2(800.0, 500.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = super::super::widgets::grid(&mut child, "sheet_import_grid", &g, iw.sel);
            if let Some(i) = r.clicked {
                iw.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                dbl = Some(i);
            }
            ui.horizontal(|ui| {
                if ui.add(Button::new("Do Import").min_size(vec2(90.0, 26.0))).clicked() {
                    toggle = iw.sel;
                }
                if ui.add(Button::new("Edit Value").min_size(vec2(90.0, 26.0))).clicked() {
                    dbl = iw.sel;
                }
                ui.add_space(300.0);
                if ui.add(Button::new("Import").min_size(vec2(90.0, 26.0))).clicked() {
                    import = true;
                }
                if ui.add(Button::new("Cancel").min_size(vec2(90.0, 26.0))).clicked() {
                    close = true;
                }
            });
        });
    }
    if close {
        st.import = None;
        return;
    }
    if let Some(i) = toggle {
        if let Some(iw) = st.import.as_mut() {
            if let Some(m) = iw.w.toggle(i) {
                st.notice = Some(m);
            }
        }
    }
    if let Some(i) = dbl {
        start_edit(st, s, i);
    }
    if import {
        let Some(mut iw) = st.import.take() else { return };
        match s.sheet_import_run(&mut iw.w) {
            Ok(msgs) => {
                // The messages show one after another; the window closes after "Done.".
                st.notice = Some(msgs.join("\r\n\r\n"));
                super::refresh_after_import(st, s);
            }
            Err(e) => {
                st.notice = Some(e.0);
                st.import = Some(iw);
            }
        }
        return;
    }
    show_edit(ctx, st, s);
}

fn show_edit(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(iw) = st.import.as_mut() else { return };
    let Some(edit) = iw.edit.as_mut() else { return };
    let mut ok = false;
    let mut cancel = false;
    let mut refresh_meds = None;
    egui::Window::new("Import Value").id(egui::Id::unique("sheet_import_edit")).collapsible(false).resizable(false).show(ctx, |ui| {
        match edit {
            Edit::Text { value, .. } | Edit::Date { value, .. } => {
                ui.add(TextEdit::singleline(value).desired_width(260.0));
            }
            Edit::Enum { names, choice, .. } => {
                for (i, n) in names.iter().enumerate() {
                    ui.radio_value(choice, Some(i as i64), *n);
                }
            }
            Edit::YesNo { choice, .. } => {
                for (i, n) in ["Unknown", "Yes", "No"].iter().enumerate() {
                    ui.radio_value(choice, i, *n);
                }
            }
            Edit::Referral { list, choice, .. } => {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (i, r) in list.iter().enumerate() {
                        ui.radio_value(choice, Some(i), cd_core::referrals::referral_name_fl(r));
                    }
                });
            }
            Edit::Medication { search, list, choice, .. } => {
                if ui.add(TextEdit::singleline(search).desired_width(220.0)).changed() {
                    refresh_meds = Some(search.clone());
                }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (i, (_, d)) in list.iter().enumerate() {
                        ui.radio_value(choice, Some(i), d);
                    }
                });
            }
        }
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                ok = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if let Some(q) = refresh_meds {
        let l = medications(s, &q);
        if let Some(Edit::Medication { list, choice, .. }) = iw.edit.as_mut() {
            *list = l;
            *choice = None;
        }
    }
    if cancel {
        iw.edit = None;
        return;
    }
    if !ok {
        return;
    }
    let Some(edit) = iw.edit.take() else { return };
    let msg = match edit {
        Edit::Text { row, value } => iw.w.set_text(row, &value),
        Edit::Date { row, value } => iw.w.set_date(row, &value),
        Edit::Enum { row, choice, .. } => {
            iw.w.set_enum(row, choice);
            None
        }
        Edit::YesNo { row, choice } => {
            iw.w.set_yn(row, choice);
            None
        }
        Edit::Referral { row, list, choice } => {
            if let Some(r) = choice.and_then(|i| list.get(i)) {
                iw.w.set_referral(row, r);
            }
            None
        }
        Edit::Medication { row, list, choice, .. } => {
            if let Some((num, d)) = choice.and_then(|i| list.get(i)).cloned() {
                iw.w.set_medication(row, num, &d);
            }
            None
        }
    };
    if let Some(m) = msg {
        st.notice = Some(m);
    }
}
