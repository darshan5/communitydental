//! Clinical setup windows: Setup > Quick Paste Notes (categories, notes, Up/Down, Alphabetize, the category and note
//! windows, Save).
mod clinical2;
mod lists;

use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_clinical::{quick_paste_types_offered, QuickPasteView};
use cd_model::{QuickPasteCat, QuickPasteNote};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    DeleteCat,
    Alphabetize,
    DeleteNote,
    AbbrInUse,
}

/// The category window.
struct CatEdit {
    cat: QuickPasteCat,
    description: String,
    types: Vec<i32>,
}

/// The note window: the note, the grid row it came from (None for a new one), its boxes.
struct NoteEdit {
    note: QuickPasteNote,
    row: Option<usize>,
    abbr: String,
    text: String,
    question: Option<String>,
}

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {
    pub(super) quick_paste: Option<QuickPasteView>,
    cat_edit: Option<CatEdit>,
    note_edit: Option<NoteEdit>,
    by_abbrev: bool,
    ask: Option<Ask>,
    notice: Option<String>,
    lists: lists::State,
    clinical2: clinical2::State,
}

impl Main {
    pub(super) fn setup_clinical_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            self.setup_lists_menu(ui);
            return;
        }
        if ui.button("Quick Paste Notes").clicked() {
            ui.close();
            match self.session.quick_paste_open() {
                Ok(v) => self.setup_clinical.quick_paste = Some(v),
                Err(e) => self.info = Some(e.0),
            }
        }
        self.setup_clinical2_menu(ui);
    }

    pub(super) fn setup_clinical_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        self.setup_lists_show(ctx)?;
        self.setup_clinical2_show(ctx)?;
        let st = &mut self.setup_clinical;
        let s = &mut self.session;
        let Some(v) = &mut st.quick_paste else { return Ok(()) };
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("cl_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let text = match a {
                Ask::DeleteCat => "Are you sure you want to delete the entire category and all notes in it?".to_string(),
                Ask::Alphabetize => format!("Quick Paste Notes will be ordered alphabetically by {}.  This cannot be undone.  Continue?", if st.by_abbrev { "abbreviation" } else { "note" }),
                Ask::DeleteNote => "Delete note?".to_string(),
                Ask::AbbrInUse => st.note_edit.as_ref().and_then(|n| n.question.clone()).unwrap_or_default(),
            };
            let (yes, no) = if a == Ask::AbbrInUse { ("Yes", "No") } else { ("OK", "Cancel") };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("cl_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text.replace("\r\n", "\n"));
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(ok) = answer else { return Ok(()) };
            st.ask = None;
            match (a, ok) {
                (Ask::DeleteCat, true) => v.delete_cat(),
                (Ask::Alphabetize, true) => v.alphabetize(st.by_abbrev),
                (Ask::DeleteNote, true) => {
                    if let Some(e) = st.note_edit.take() {
                        if let Some(r) = e.row {
                            v.set_note(r, None);
                        }
                    }
                }
                (Ask::AbbrInUse, true) => finish_note(v, &mut st.note_edit),
                _ => {}
            }
            return Ok(());
        }
        // The category window.
        if let Some(c) = &mut st.cat_edit {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("cl_cat")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(RichText::new("Quick Paste Category").strong());
                ui.horizontal(|ui| {
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut c.description).desired_width(260.0));
                });
                ui.label("Default for these types");
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (n, name) in quick_paste_types_offered() {
                        let on = c.types.contains(&n);
                        if ui.selectable_label(on, name).clicked() {
                            if on {
                                c.types.retain(|x| *x != n);
                            } else {
                                c.types.push(n);
                                c.types.sort();
                            }
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                Some(true) => {
                    let c = st.cat_edit.take().unwrap();
                    if let Err(e) = s.quick_paste_cat_save(v, c.cat.clone(), &c.description, &c.types) {
                        st.notice = Some(e.0);
                        st.cat_edit = Some(c);
                    }
                }
                Some(false) => st.cat_edit = None,
                None => {}
            }
            return Ok(());
        }
        // The note window.
        if let Some(n) = &mut st.note_edit {
            let can = v.can_edit;
            let mut act = None;
            egui::Modal::new(egui::Id::unique("cl_note")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(RichText::new("Quick Paste Note").strong());
                ui.add_enabled_ui(can, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Abbreviation");
                        ui.add(TextEdit::singleline(&mut n.abbr).desired_width(140.0));
                    });
                    ui.add(TextEdit::multiline(&mut n.text).desired_width(480.0).desired_rows(8));
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(can && n.row.is_some(), Button::new("Delete")).clicked() {
                        act = Some(0);
                    }
                    if ui.add_enabled(can, Button::new("Save")).clicked() {
                        act = Some(1);
                    }
                    if ui.button("Cancel").clicked() {
                        act = Some(2);
                    }
                });
            });
            match act {
                Some(0) => st.ask = Some(Ask::DeleteNote),
                Some(1) => {
                    let e = st.note_edit.as_mut().unwrap();
                    match s.quick_paste_note_check(v, &e.note, &e.abbr) {
                        Err(err) => st.notice = Some(err.0),
                        Ok(Some(q)) => {
                            e.question = Some(q);
                            st.ask = Some(Ask::AbbrInUse);
                        }
                        Ok(None) => finish_note(v, &mut st.note_edit),
                    }
                }
                Some(_) => st.note_edit = None,
                None => {}
            }
            return Ok(());
        }
        let mut open = true;
        let can = v.can_edit;
        let (mut add_cat, mut del_cat, mut up_cat, mut down_cat) = (false, false, false, false);
        let (mut add_note, mut edit_note, mut up_note, mut down_note, mut alpha, mut save, mut cancel) = (false, false, false, false, false, false, false);
        let mut cat_dbl = None;
        let mut note_dbl = None;
        let rows = v.rows();
        egui::Window::new("Quick Paste Notes").id(egui::Id::unique("cl_qp")).default_size([900.0, 560.0]).max_size([1100.0, 700.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(170.0);
                    ui.label(RichText::new("Category").strong());
                    egui::ScrollArea::vertical().id_salt("cl_cats").max_height(360.0).show(ui, |ui| {
                        for (i, c) in v.cats.iter().enumerate() {
                            let r = ui.selectable_label(v.cat_index == Some(i), &c.description);
                            if r.clicked() {
                                v.cat_index = Some(i);
                                cat_dbl = Some((i, false));
                            }
                            if r.double_clicked() {
                                cat_dbl = Some((i, true));
                            }
                        }
                    });
                    ui.add_enabled_ui(can, |ui| {
                        ui.horizontal(|ui| {
                            add_cat = ui.button("Add").clicked();
                            del_cat = ui.button("Delete").clicked();
                        });
                        ui.horizontal(|ui| {
                            up_cat = ui.button("Up").clicked();
                            down_cat = ui.button("Down").clicked();
                        });
                    });
                });
                ui.vertical(|ui| {
                    let mut g = Grid::new("", &[("Abbr", 75.0), ("Note", 600.0)]);
                    for r in &rows {
                        g.add(cells(r.clone()));
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 400.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let r = widgets::grid(&mut child, "cl_notes", &g, v.note_sel);
                    if let Some(i) = r.double_clicked {
                        note_dbl = Some(i);
                    } else if let Some(i) = r.clicked {
                        v.note_sel = Some(i);
                    }
                    ui.horizontal(|ui| {
                        add_note = ui.add_enabled(can, Button::new("Add")).clicked();
                        edit_note = ui.button(if can { "Edit" } else { "View" }).clicked();
                        up_note = ui.add_enabled(can, Button::new("Up")).clicked();
                        down_note = ui.add_enabled(can, Button::new("Down")).clicked();
                        ui.separator();
                        ui.radio_value(&mut st.by_abbrev, true, "Abbreviation");
                        ui.radio_value(&mut st.by_abbrev, false, "Note");
                        alpha = ui.add_enabled(can, Button::new("Alphabetize")).clicked();
                    });
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                });
            });
        });
        if let Some((i, dbl)) = cat_dbl {
            v.select_cat(i);
            if dbl && can {
                let c = v.cats[i].clone();
                let types = c.default_for_types.split(',').filter_map(|x| x.parse().ok()).collect();
                st.cat_edit = Some(CatEdit { description: c.description.clone(), types, cat: c });
            }
        }
        if add_cat {
            st.cat_edit = Some(CatEdit { cat: QuickPasteCat::default(), description: String::new(), types: vec![] });
        }
        if del_cat {
            match v.delete_cat_check() {
                Ok(()) => st.ask = Some(Ask::DeleteCat),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if up_cat || down_cat {
            if let Err(e) = v.move_cat(down_cat) {
                st.notice = Some(e.0);
            }
        }
        if up_note || down_note {
            if let Err(e) = v.move_note(down_note) {
                st.notice = Some(e.0);
            }
        }
        if alpha && v.cat_index.is_some() {
            st.ask = Some(Ask::Alphabetize);
        }
        if add_note {
            match v.cat_index {
                None => st.notice = Some("Please select a category first.".into()),
                Some(ci) => {
                    let note = QuickPasteNote { quick_paste_cat_num: v.cats[ci].quick_paste_cat_num, ..Default::default() };
                    st.note_edit = Some(NoteEdit { note, row: None, abbr: String::new(), text: String::new(), question: None });
                }
            }
        }
        if edit_note || note_dbl.is_some() {
            if let Some(i) = note_dbl {
                v.note_sel = Some(i);
            }
            match v.note_sel.and_then(|r| v.row_notes().get(r).copied().map(|i| (r, i))) {
                None => st.notice = Some("Please select a note first.".into()),
                Some((r, i)) => {
                    let n = v.notes[i].clone();
                    st.note_edit = Some(NoteEdit { abbr: n.abbreviation.clone(), text: n.note.clone(), note: n, row: Some(r), question: None });
                }
            }
        }
        if save {
            if let Err(e) = s.quick_paste_save(v) {
                st.notice = Some(e.0);
                return Ok(());
            }
        }
        if save || cancel || !open {
            if let Err(e) = s.quick_paste_close(v) {
                self.info = Some(e.0);
            }
            st.quick_paste = None;
        }
        Ok(())
    }
}

/// The note window's Save once its checks passed: line ends made Windows ones, then added or put back.
fn finish_note(v: &mut QuickPasteView, edit: &mut Option<NoteEdit>) {
    let Some(e) = edit.take() else { return };
    let mut n = e.note;
    n.abbreviation = e.abbr;
    n.note = e.text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n");
    match e.row {
        None => v.add_note(n),
        Some(r) => v.set_note(r, Some(n)),
    }
}
