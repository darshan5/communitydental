//! The Letter button's Merge (FormLetterMerges, FormLetterMergeEdit): letters per category, the fields each one
//! merges, and the data file written for the patient. 24.3 runs the merge through Microsoft Word; here the template is
//! opened with the program Windows has for it, after the data file it is linked to has been written.
use super::shell::Main;
use super::Outcome;
use cd_core::letter_merge::{LetterMergeEdit, LetterMergesView, OTHER_FIELDS, REF_FIELDS};
use cd_model::LetterMerge;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

pub(super) struct LetterMergesState {
    pub(super) v: LetterMergesView,
    pub(super) edit: Option<LetterMergeEdit>,
    ask_delete: bool,
    pub(super) notice: Option<String>,
    /// The definitions window was opened from here: the categories are filled again when it closes.
    cats_open: bool,
    /// The edit window is for a new letter.
    edit_new: bool,
}

impl Main {
    /// menuLetter_Click "Merge".
    pub(super) fn open_letter_merges(&mut self, pat_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let v = self.session.letter_merges_open(pat_num).map_err(|e| e.0)?;
        self.letter_merges = Some(Box::new(LetterMergesState { v, edit: None, ask_delete: false, notice: None, cats_open: false, edit_new: false }));
        Ok(())
    }

    pub(super) fn show_letter_merges(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.letter_merges.as_ref().is_some_and(|st| st.cats_open) && self.setup_core.defs.is_none() {
            let st = self.letter_merges.as_mut().unwrap();
            st.cats_open = false;
            if let Err(e) = self.session.letter_merges_fill(&mut st.v) {
                st.notice = Some(e.0);
            }
        }
        let mut open_cats = false;
        let Some(st) = &mut self.letter_merges else { return Ok(()) };
        let s = &mut self.session;
        if let Some(msg) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("lm_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&msg);
                if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if st.edit.is_some() {
            if show_edit(ctx, s, st) {
                // After the edit window, whatever its result: the letters filled again, the row selected again for an
                // edit (none after Add), and the list marked changed.
                st.edit = None;
                st.v.changed = true;
                let (row, folder) = (st.v.letter, st.v.image_folder);
                if let Err(x) = s.letter_merges_fill(&mut st.v) {
                    st.notice = Some(x.0);
                }
                if st.edit_new {
                    st.v.letter = None;
                    st.v.image_folder = folder;
                } else if let Some(r) = row.filter(|r| *r < st.v.letters.len()) {
                    s.letter_merges_select(&mut st.v, Some(r));
                }
            }
            return Ok(());
        }
        let mut open = true;
        let (mut add, mut edit, mut close) = (false, false, false);
        let (mut create, mut view, mut template, mut preview) = (false, false, false, false);
        let mut cat_click = None;
        let mut letter_click = None;
        egui::Window::new("Letter Merge").id(egui::Id::unique("letter_merges")).default_size([620.0, 460.0]).open(&mut open).collapsible(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                // Capped: the separators span the row, and in a self-sizing window they would grow it every frame.
                ui.set_max_height(360.0);
                ui.vertical(|ui| {
                    ui.set_width(200.0);
                    ui.label(RichText::new("Categories").strong());
                    egui::ScrollArea::vertical().id_salt("lm_cats").max_height(300.0).show(ui, |ui| {
                        for (i, d) in st.v.categories.iter().enumerate() {
                            if ui.selectable_label(st.v.cat == Some(i), &d.item_name).clicked() {
                                cat_click = Some(i);
                            }
                        }
                    });
                    open_cats = ui.button("Edit Categories").clicked();
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(220.0);
                    ui.label(RichText::new("Letters").strong());
                    egui::ScrollArea::vertical().id_salt("lm_letters").max_height(300.0).show(ui, |ui| {
                        for (i, l) in st.v.letters.iter().enumerate() {
                            let r = ui.selectable_label(st.v.letter == Some(i), &l.description);
                            if r.clicked() {
                                letter_click = Some(i);
                            }
                            if r.double_clicked() {
                                letter_click = Some(i);
                                edit = true;
                            }
                        }
                    });
                    add = ui.button("Add").clicked();
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.label("Image Folder");
                    let name = st.v.image_cats.iter().find(|d| d.def_num == st.v.image_folder).map(|d| d.item_name.clone()).unwrap_or_else(|| "None".into());
                    ComboBox::from_id_salt("lm_img").selected_text(name).width(150.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.v.image_folder, 0, "None");
                        for d in &st.v.image_cats {
                            ui.selectable_value(&mut st.v.image_folder, d.def_num, &d.item_name);
                        }
                    });
                    ui.add_space(8.0);
                    let w = vec2(130.0, 24.0);
                    create = ui.add(Button::new("Create Data").min_size(w)).clicked();
                    view = ui.add(Button::new("View Data").min_size(w)).clicked();
                    template = ui.add(Button::new("Edit Template").min_size(w)).on_hover_text("Write the data file, then open the template").clicked();
                    preview = ui.add(Button::new("Preview").min_size(w)).on_hover_text("Write the data file, open the template to merge and print it, and record the letter in the commlog").clicked();
                    ui.add_enabled(false, Button::new("Print").min_size(w))
                        .on_disabled_hover_text("Printing runs Word's mail merge, which this program does not use: Preview opens the template, print from there.");
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
        if let Some(i) = cat_click {
            st.v.cat = Some(i);
            if let Err(e) = s.letter_merges_fill(&mut st.v) {
                st.notice = Some(e.0);
            }
        }
        if let Some(i) = letter_click {
            s.letter_merges_select(&mut st.v, Some(i));
        }
        if add {
            match st.v.cat.and_then(|i| st.v.categories.get(i)).map(|d| d.def_num) {
                None => st.notice = Some("Please select a category first.".into()),
                Some(cat) => match s.letter_merge_edit_open(LetterMerge { category: cat, ..Default::default() }, true) {
                    Ok(e) => {
                        st.edit = Some(e);
                        st.edit_new = true;
                    }
                    Err(e) => st.notice = Some(e.0),
                },
            }
        }
        if edit {
            if let Some(l) = st.v.letter.and_then(|i| st.v.letters.get(i)).cloned() {
                match s.letter_merge_edit_open(l, false) {
                    Ok(e) => {
                        st.edit = Some(e);
                        st.edit_new = false;
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            }
        }
        if create {
            match s.letter_merge_create_data(&st.v) {
                Ok(_) => st.notice = Some("done".into()),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if view {
            match s.letter_merge_create_data(&st.v) {
                Ok(p) => {
                    if let Err(e) = super::printing::open_file(&p) {
                        st.notice = Some(e);
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        let mut done = false;
        if template || preview {
            match s.letter_merge_prepare(&st.v, template) {
                Err(e) => st.notice = Some(e.0),
                Ok((t, _)) => match super::printing::open_file(&t) {
                    Err(e) => st.notice = Some(format!("Error opening document:\r\n{e}")),
                    Ok(()) if preview => match s.letter_merge_sent(&st.v) {
                        // The window closes once the letter is recorded (DialogResult OK).
                        Ok(_) => done = true,
                        Err(e) => st.notice = Some(e.0),
                    },
                    Ok(()) => {}
                },
            }
        }
        if open_cats {
            if let Err(e) = s.require(cd_model::EnumPermType::DefEdit) {
                st.notice = Some(e.0);
            } else {
                st.cats_open = true;
            }
        }
        if done || close || !open {
            if let Err(e) = s.letter_merges_close(&st.v) {
                st.notice = Some(e.0);
                return Ok(());
            }
            self.letter_merges = None;
            return Ok(());
        }
        if open_cats && self.letter_merges.as_ref().is_some_and(|x| x.cats_open) {
            self.open_defs_at(cd_model::DefCat::LetterMergeCats);
        }
        Ok(())
    }
}

/// FormLetterMergeEdit. Returns true when it closed.
fn show_edit(ctx: &egui::Context, s: &mut cd_core::Session, st: &mut LetterMergesState) -> bool {
    let e = st.edit.as_mut().unwrap();
    if st.ask_delete {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("lm_del")).show(ctx, |ui| {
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
        if let Some(a) = answer {
            st.ask_delete = false;
            if a {
                match s.letter_merge_delete(e.letter.letter_merge_num) {
                    Ok(()) => return true,
                    Err(x) => st.notice = Some(x.0),
                }
            }
        }
        return false;
    }
    let mut open = true;
    let (mut save, mut cancel, mut delete, mut browse) = (false, false, false, false);
    egui::Window::new("Edit Letter Merge").id(egui::Id::unique("letter_merge_edit")).default_size([760.0, 560.0]).open(&mut open).collapsible(false).show(ctx, |ui| {
        egui::Grid::new("lm_edit_head").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label("Description");
            ui.add(TextEdit::singleline(&mut e.letter.description).desired_width(300.0));
            ui.end_row();
            ui.label("Category");
            let name = e.category.and_then(|i| e.categories.get(i)).map(|d| d.item_name.clone()).unwrap_or_default();
            ComboBox::from_id_salt("lm_edit_cat").selected_text(name).width(300.0).show_ui(ui, |ui| {
                for (i, d) in e.categories.iter().enumerate() {
                    ui.selectable_value(&mut e.category, Some(i), &d.item_name);
                }
            });
            ui.end_row();
            ui.label("Image Folder");
            let name = e.image_cats.iter().find(|d| d.def_num == e.letter.image_folder).map(|d| d.item_name.clone()).unwrap_or_else(|| "None".into());
            ComboBox::from_id_salt("lm_edit_img").selected_text(name).width(300.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut e.letter.image_folder, 0, "None");
                for d in &e.image_cats {
                    ui.selectable_value(&mut e.letter.image_folder, d.def_num, &d.item_name);
                }
            });
            ui.end_row();
            ui.label("Letter Merge Path");
            ui.label(&e.merge_path);
            ui.add_enabled(false, Button::new("Edit Paths")).on_disabled_hover_text("The data paths window is not built yet in this program.");
            ui.end_row();
            ui.label("Template File Name");
            ui.add(TextEdit::singleline(&mut e.letter.template_name).desired_width(300.0));
            ui.horizontal(|ui| {
                browse = ui.button("Browse").clicked();
                ui.add_enabled(false, Button::new("New")).on_disabled_hover_text("A new template is made in Word, which this program does not use: make the document in your word processor and Browse to it.");
            });
            ui.end_row();
            ui.label("Data File Name");
            ui.add(TextEdit::singleline(&mut e.letter.data_file_name).desired_width(300.0));
            ui.end_row();
        });
        ui.separator();
        ui.horizontal_top(|ui| {
            let lists: [(&str, &[&str], &mut Vec<bool>); 3] =
                [("Patient Fields", cd_core::letter_merge::pat_fields(), &mut e.pat_sel), ("Referral Fields", &REF_FIELDS, &mut e.ref_sel), ("Other Fields", &OTHER_FIELDS, &mut e.other_sel)];
            for (title, names, sel) in lists {
                ui.vertical(|ui| {
                    ui.set_width(220.0);
                    ui.label(RichText::new(title).strong());
                    egui::ScrollArea::vertical().id_salt(title).max_height(300.0).show(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            let on = sel[i];
                            if ui.selectable_label(on, *n).clicked() {
                                sel[i] = !on;
                            }
                        }
                    });
                });
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            delete = ui.add_enabled(!e.is_new, Button::new("Delete")).clicked();
            save = ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked();
            cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
        });
    });
    if browse {
        // butBrowse_Click: the merge path must exist; the chosen file's name goes in the box.
        if !std::path::Path::new(&e.merge_path).is_dir() {
            st.notice = Some("Letter merge path invalid".into());
        } else if let Some(f) = rfd::FileDialog::new().set_directory(&e.merge_path).pick_file() {
            e.letter.template_name = f.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        }
    }
    if delete {
        st.ask_delete = true;
    }
    if save {
        match s.letter_merge_edit_save(e) {
            Ok(()) => return true,
            Err(x) => st.notice = Some(x.0),
        }
        return false;
    }
    cancel || !open
}
