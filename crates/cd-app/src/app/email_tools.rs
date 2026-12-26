//! The Edit HTML window's helper windows: the email master template (FrmEmailMasterTemplate), the image picker over
//! the email images folder (FormImagePicker), the table editor with its Headers window (FormMarkupTableEdit,
//! FrmWikiTableHeaders); and the pictures of shown HTML (local email images, and Show Images for received mail).
use cd_core::markup_table::{self, Cell, MarkupTable};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};
use std::collections::HashMap;

// ---------------------------------------------------------------------------------------------------------------
// Pictures in shown HTML.

/// The pictures an HTML view can draw, by their source as written.
#[derive(Default)]
pub(super) struct HtmlImages {
    /// Files on this computer may be read (the email images folder in the message being written); a received
    /// message's view never reads them.
    pub(super) local_files: bool,
    /// Pictures given for a source (Show Images).
    pub(super) bytes: HashMap<String, Vec<u8>>,
    textures: HashMap<String, Option<egui::TextureHandle>>,
}

impl HtmlImages {
    pub(super) fn local() -> Self {
        Self { local_files: true, ..Default::default() }
    }
    /// Forget every picture (another message).
    pub(super) fn clear(&mut self) {
        self.bytes.clear();
        self.textures.clear();
    }
    pub(super) fn add(&mut self, src: &str, b: Vec<u8>) {
        self.textures.remove(src);
        self.bytes.insert(src.to_string(), b);
    }
    /// Whether a picture is ready for the source.
    pub(super) fn has(&self, src: &str) -> bool {
        self.bytes.contains_key(src)
    }
    fn texture(&mut self, ctx: &egui::Context, src: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(src) {
            return t.clone();
        }
        let bytes = match self.bytes.get(src) {
            Some(b) => Some(b.clone()),
            None if self.local_files && std::path::Path::new(src).is_absolute() => std::fs::read(src).ok(),
            None => None,
        };
        let tex = bytes.and_then(|b| image::load_from_memory(&b).ok()).map(|img| {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            ctx.load_texture(format!("html_img:{src}"), egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), egui::TextureOptions::LINEAR)
        });
        self.textures.insert(src.to_string(), tex.clone());
        tex
    }
}

/// The HTML shown as text with its links, and its pictures where `imgs` has them (placeholders otherwise). Returns
/// the link clicked.
pub(super) fn show_html_images(ui: &mut egui::Ui, html: &str, mut imgs: Option<&mut HtmlImages>) -> Option<String> {
    use cd_core::html_text::Run;
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for r in cd_core::html_text::render(html) {
            match r {
                Run::Text { text, bold, italic, heading } => {
                    let mut t = RichText::new(text.replace('\t', "    "));
                    if bold {
                        t = t.strong();
                    }
                    if italic {
                        t = t.italics();
                    }
                    if heading > 0 {
                        t = t.size(match heading {
                            1 => 20.0,
                            2 => 17.0,
                            _ => 15.0,
                        });
                    }
                    ui.label(t);
                }
                Run::Link { text, href } => {
                    if ui.link(text).on_hover_text(&href).clicked() {
                        clicked = Some(href);
                    }
                }
                Run::Image { name, src } => {
                    let tex = imgs.as_deref_mut().and_then(|i| i.texture(ui.ctx(), &src));
                    match tex {
                        Some(t) => {
                            let mut size = t.resolution_vec2();
                            let max = ui.available_width().max(60.0);
                            if size.x > max {
                                size *= max / size.x;
                            }
                            ui.add(egui::Image::new(&t).fit_to_exact_size(size)).on_hover_text(&name);
                        }
                        None => {
                            ui.label(RichText::new(format!("[image: {name}]")).weak());
                        }
                    }
                }
                Run::Break => ui.end_row(),
            }
        }
    });
    clicked
}

// ---------------------------------------------------------------------------------------------------------------
// The master template.

/// FrmEmailMasterTemplate: "Master Page:" and its text.
pub(super) struct MasterState {
    pub(super) text: String,
}

/// Some(true) saved, Some(false) closed without saving.
pub(super) fn show_master(ctx: &egui::Context, s: &mut cd_core::Session, st: &mut MasterState, notice: &mut Option<String>) -> Option<bool> {
    let mut open = true;
    let mut save = false;
    egui::Window::new("Email Master Template").id(egui::Id::unique("email_master_tpl")).default_size([900.0, 680.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
        ui.label("Master Page:");
        let h = ui.available_height() - 40.0;
        egui::ScrollArea::vertical().max_height(h).show(ui, |ui| {
            ui.add(TextEdit::multiline(&mut st.text).code_editor().desired_width(f32::INFINITY).desired_rows(30));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            save = ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked() || ui.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::S));
        });
    });
    if save {
        return match s.email_master_template_save(&st.text) {
            Ok(()) => Some(true),
            Err(e) => {
                *notice = Some(e.0);
                None
            }
        };
    }
    (!open).then_some(false)
}

// ---------------------------------------------------------------------------------------------------------------
// The image picker.

pub(super) struct PickerState {
    folder: String,
    search: String,
    pub(super) list: Vec<String>,
    sel: Option<usize>,
    preview: Option<(egui::TextureHandle, [u32; 2])>,
    /// Files chosen to import, still to copy in.
    pending: Vec<String>,
    /// How many files the last Import chose, and the name to select after (24.3 selects a single import).
    import_count: usize,
    import_select: Option<String>,
    /// A file whose name is taken: the new name being typed.
    pub(super) rename: Option<(String, String)>,
    pub(super) notice: Option<String>,
}

impl PickerState {
    pub(super) fn new(folder: String) -> Result<Self, String> {
        let mut st = Self { folder, search: String::new(), list: vec![], sel: None, preview: None, pending: vec![], import_count: 0, import_select: None, rename: None, notice: None };
        st.fill(None)?;
        Ok(st)
    }
    /// FillGrid.
    fn fill(&mut self, select: Option<&str>) -> Result<(), String> {
        self.list = cd_core::email::image_picker_list(&self.folder, &self.search)?;
        self.sel = select.and_then(|n| self.list.iter().position(|p| file_name(p) == n));
        self.preview = None;
        Ok(())
    }
    /// Import with the files chosen (also used by the tests in place of the file dialog).
    pub(super) fn import(&mut self, files: Vec<String>) {
        self.import_count = files.len();
        self.import_select = (files.len() == 1).then(|| file_name(&files[0]));
        self.pending = files;
        self.pending.reverse();
    }
}

fn file_name(p: &str) -> String {
    std::path::Path::new(p).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Some(Some(name)) picked, Some(None) cancelled.
pub(super) fn show_picker(ctx: &egui::Context, st: &mut PickerState) -> Option<Option<String>> {
    if let Some(msg) = st.notice.clone() {
        egui::Modal::new(egui::Id::unique("img_picker_notice")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(&msg);
            if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                st.notice = None;
            }
        });
        return None;
    }
    if let Some((src, text)) = &mut st.rename {
        let (mut ok, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("img_picker_rename")).show(ctx, |ui| {
            ui.label("New file name.");
            ui.add(TextEdit::singleline(text).desired_width(320.0));
            ui.horizontal(|ui| {
                ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
        if ok {
            match cd_core::email::image_picker_import_as(&st.folder, src, text) {
                Ok(n) => {
                    if st.import_count == 1 {
                        st.import_select = Some(n);
                    }
                    st.rename = None;
                }
                Err(e) => st.notice = Some(e),
            }
        } else if cancel {
            st.rename = None;
        }
        return None;
    }
    // Copy in the chosen files one by one, asking for a name when one is taken.
    while let Some(src) = st.pending.pop() {
        match cd_core::email::image_picker_import(&st.folder, &src) {
            Ok(Ok(_)) => {}
            Ok(Err(name)) => {
                st.rename = Some((src, name));
                return None;
            }
            Err(e) => st.notice = Some(e),
        }
    }
    if st.import_count > 0 {
        // The import is done: the list again, a single import selected.
        st.import_count = 0;
        let sel = st.import_select.take();
        if let Err(e) = st.fill(sel.as_deref()) {
            st.notice = Some(e);
        }
    }
    let mut open = true;
    let mut result = None;
    let mut search_changed = false;
    let mut clicked = None;
    egui::Window::new("Image Picker").id(egui::Id::unique("img_picker")).default_size([760.0, 560.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Search");
            search_changed = ui.add(TextEdit::singleline(&mut st.search).desired_width(220.0)).changed();
            if ui.button("Import").clicked() {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    st.import(files.iter().map(|p| p.to_string_lossy().into_owned()).collect());
                }
            }
        });
        ui.horizontal_top(|ui| {
            let h = ui.available_height() - 40.0;
            ui.vertical(|ui| {
                ui.set_width(260.0);
                ui.label(RichText::new("Image Name").strong());
                egui::ScrollArea::vertical().id_salt("img_picker_list").max_height(h).show(ui, |ui| {
                    for (i, p) in st.list.iter().enumerate() {
                        let r = ui.selectable_label(st.sel == Some(i), file_name(p));
                        if r.double_clicked() {
                            clicked = Some((i, true));
                        } else if r.clicked() {
                            clicked = Some((i, false));
                        }
                    }
                });
            });
            ui.vertical(|ui| {
                let size_text = match &st.preview {
                    Some((_, [w, h])) => format!("Image Size: {w} x {h}"),
                    None => "Image Size:".to_string(),
                };
                ui.label(size_text);
                if let Some((t, _)) = &st.preview {
                    let max = vec2(ui.available_width().max(80.0), (h - 24.0).max(80.0));
                    let mut size = t.resolution_vec2();
                    let k = (max.x / size.x).min(max.y / size.y).min(1.0);
                    size *= k;
                    ui.add(egui::Image::new(t).fit_to_exact_size(size));
                }
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                result = Some(None);
            }
            if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                if let Some(i) = st.sel {
                    result = Some(Some(file_name(&st.list[i])));
                }
            }
        });
    });
    if search_changed {
        if let Err(e) = st.fill(None) {
            st.notice = Some(e);
        }
    }
    if let Some((i, double)) = clicked {
        st.sel = Some(i);
        if double {
            return Some(Some(file_name(&st.list[i])));
        }
        // paintPreviewPicture.
        st.preview = std::fs::read(&st.list[i]).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|img| {
            let rgba = img.to_rgba8();
            let wh = [rgba.width(), rgba.height()];
            let tex = ctx.load_texture("img_picker_preview", egui::ColorImage::from_rgba_unmultiplied([wh[0] as usize, wh[1] as usize], rgba.as_raw()), egui::TextureOptions::LINEAR);
            (tex, wh)
        });
    }
    if !open {
        return Some(None);
    }
    result
}

// ---------------------------------------------------------------------------------------------------------------
// The table editor.

#[derive(Clone, PartialEq)]
enum TableAsk {
    DeleteTable,
    /// Paste Cells over cells with text: the clipboard text.
    Overwrite(String),
}

pub(super) struct TableState {
    pub(super) t: MarkupTable,
    /// Where the table stands in the page; None for a new one.
    pub(super) at: Option<(usize, usize)>,
    sel: Cell,
    /// Man Edit (MsgBoxCopyPaste): the markup being edited by hand, and whether it came from a corrupt table (Cancel
    /// then closes the editor).
    man: Option<(String, bool)>,
    headers: Option<(Vec<String>, Vec<String>)>,
    ask: Option<TableAsk>,
    pub(super) notice: Option<String>,
    /// After a notice, the hand edit to open (a corrupt table).
    then_man: Option<String>,
}

/// What the table editor ended with.
pub(super) enum TableDone {
    Cancel,
    /// The markup (None deletes the table).
    Ok(Option<String>),
}

impl TableState {
    /// The editor opened on markup (FormMarkupTableEdit_Load).
    pub(super) fn open(markup: &str, at: Option<(usize, usize)>) -> Self {
        let mut st = Self { t: MarkupTable::default(), at, sel: (-1, -1), man: None, headers: None, ask: None, notice: None, then_man: None };
        st.parse(markup);
        st
    }
    fn parse(&mut self, markup: &str) {
        match markup_table::parse(markup) {
            Ok(t) => self.t = t,
            Err(e) => {
                self.notice = Some(e);
                self.then_man = Some(markup.to_string());
            }
        }
    }
}

fn modal_ok(ctx: &egui::Context, id: &str, msg: &str) -> bool {
    let mut ok = false;
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(msg);
        ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
    });
    ok
}

pub(super) fn show_table(ctx: &egui::Context, st: &mut TableState) -> Option<TableDone> {
    if let Some(msg) = st.notice.clone() {
        if modal_ok(ctx, "tbl_notice", &msg) {
            st.notice = None;
            if let Some(m) = st.then_man.take() {
                st.man = Some((m, true));
            }
        }
        return None;
    }
    if let Some((text, from_corrupt)) = &mut st.man {
        let (mut ok, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("tbl_man")).show(ctx, |ui| {
            ui.set_width(640.0);
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                ui.add(TextEdit::multiline(text).code_editor().desired_width(f32::INFINITY).desired_rows(16));
            });
            ui.horizontal(|ui| {
                ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
        if ok {
            let m = text.replace("\r\n", "\n").replace('\n', "\r\n");
            st.man = None;
            st.parse(&m);
        } else if cancel {
            let corrupt = *from_corrupt;
            st.man = None;
            if corrupt {
                return Some(TableDone::Cancel);
            }
        }
        return None;
    }
    if let Some((names, widths)) = &mut st.headers {
        let (mut save, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("tbl_headers")).show(ctx, |ui| {
            ui.label(RichText::new("Table Headers").strong());
            egui::ScrollArea::horizontal().show(ui, |ui| {
                egui::Grid::new("tbl_headers_grid").show(ui, |ui| {
                    for n in names.iter_mut() {
                        ui.add(TextEdit::singleline(n).desired_width(90.0));
                    }
                    ui.end_row();
                    for w in widths.iter_mut() {
                        ui.add(TextEdit::singleline(w).desired_width(90.0));
                    }
                    ui.end_row();
                });
            });
            ui.horizontal(|ui| {
                save = ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked();
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
        if save {
            match markup_table::headers_save(names, widths) {
                Ok((n, w)) => {
                    st.t.names = n;
                    st.t.widths = w;
                    st.headers = None;
                }
                Err(e) => st.notice = Some(e),
            }
        } else if cancel {
            st.headers = None;
        }
        return None;
    }
    if let Some(a) = st.ask.clone() {
        let msg = match &a {
            TableAsk::DeleteTable => "Delete this entire table?",
            TableAsk::Overwrite(_) => "Would you like to continue and overwrite existing content?",
        };
        let (mut yes, mut no) = (false, false);
        egui::Modal::new(egui::Id::unique("tbl_ask")).show(ctx, |ui| {
            ui.label(msg);
            ui.horizontal(|ui| {
                let (y, n) = if a == TableAsk::DeleteTable { ("OK", "Cancel") } else { ("Yes", "No") };
                yes = ui.add(Button::new(y).min_size(vec2(75.0, 24.0))).clicked();
                no = ui.add(Button::new(n).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
        if yes {
            st.ask = None;
            match a {
                TableAsk::DeleteTable => {
                    // A new table is only dropped.
                    return Some(if st.at.is_none() { TableDone::Cancel } else { TableDone::Ok(None) });
                }
                TableAsk::Overwrite(clip) => st.t.paste(st.sel, &clip),
            }
        } else if no {
            st.ask = None;
        }
        return None;
    }
    let mut open = true;
    let mut done = None;
    let mut action: Option<&str> = None;
    egui::Window::new("Edit Wiki Table").id(egui::Id::unique("tbl_edit")).default_size([1000.0, 640.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            let w = ui.available_width() - 130.0;
            let h = ui.available_height() - 40.0;
            ui.vertical(|ui| {
                ui.set_width(w);
                egui::ScrollArea::both().id_salt("tbl_cells").max_height(h).show(ui, |ui| {
                    egui::Grid::new("tbl_cells_grid").striped(true).spacing([2.0, 2.0]).show(ui, |ui| {
                        for (c, n) in st.t.names.iter().enumerate() {
                            let width = st.t.widths.get(c).copied().unwrap_or(100).max(30) as f32;
                            ui.add_sized([width, 20.0], egui::Label::new(RichText::new(n).strong()).truncate());
                        }
                        ui.end_row();
                        for (r, row) in st.t.rows.iter_mut().enumerate() {
                            for (c, cell) in row.iter_mut().enumerate() {
                                let width = st.t.widths.get(c).copied().unwrap_or(100).max(30) as f32;
                                let resp = ui.add(TextEdit::singleline(cell).desired_width(width).id(egui::Id::unique(("tbl_cell", r, c))));
                                if resp.gained_focus() || resp.clicked() {
                                    st.sel = (c as i64, r as i64);
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
            });
            ui.vertical(|ui| {
                if ui.button("Man Edit").clicked() {
                    action = Some("man");
                }
                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label("Column");
                    ui.horizontal(|ui| {
                        if ui.button("L").clicked() {
                            action = Some("left");
                        }
                        if ui.button("R").clicked() {
                            action = Some("right");
                        }
                    });
                    if ui.button("Headers").clicked() {
                        action = Some("headers");
                    }
                    if ui.button("Add Column").clicked() {
                        action = Some("col_add");
                    }
                    if ui.button("Delete").clicked() {
                        action = Some("col_del");
                    }
                });
                ui.group(|ui| {
                    ui.label("Row");
                    if ui.button("Up").clicked() {
                        action = Some("up");
                    }
                    if ui.button("Down").clicked() {
                        action = Some("down");
                    }
                    if ui.button("Add Row").clicked() {
                        action = Some("row_add");
                    }
                    if ui.button("Delete").clicked() {
                        action = Some("row_del");
                    }
                });
                if ui.button("Paste Cells").clicked() {
                    action = Some("paste");
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked() {
                action = Some("delete");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked() || ui.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::S)) {
                    action = Some("save");
                }
            });
        });
    });
    let sel = st.sel;
    let r: Result<Option<Cell>, String> = match action {
        Some("man") => {
            st.man = Some((markup_table::generate(&st.t).replace("\r\n", "\n"), false));
            Ok(None)
        }
        Some("left") => st.t.column_left(sel).map(Some),
        Some("right") => st.t.column_right(sel).map(Some),
        Some("headers") => {
            st.headers = Some((st.t.names.clone(), st.t.widths.iter().map(|w| w.to_string()).collect()));
            Ok(None)
        }
        Some("col_add") => Ok(st.t.column_add(sel)),
        Some("col_del") => st.t.column_delete(sel).map(Some),
        Some("up") => st.t.row_up(sel).map(Some),
        Some("down") => st.t.row_down(sel).map(Some),
        Some("row_add") => Ok(Some(st.t.row_add(sel))),
        Some("row_del") => st.t.row_delete(sel).map(Some),
        Some("paste") => match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            Err(_) => Err("Could not paste contents from the clipboard.  Please try again.".into()),
            Ok(clip) => match st.t.paste_check(sel, &clip) {
                Err(e) => Err(e),
                Ok(true) => {
                    st.ask = Some(TableAsk::Overwrite(clip));
                    Ok(None)
                }
                Ok(false) => {
                    st.t.paste(sel, &clip);
                    Ok(None)
                }
            },
        },
        Some("delete") => {
            st.ask = Some(TableAsk::DeleteTable);
            Ok(None)
        }
        Some("save") => match st.t.save() {
            Ok(m) => {
                done = Some(TableDone::Ok(Some(m)));
                Ok(None)
            }
            Err(e) => Err(e),
        },
        _ => Ok(None),
    };
    match r {
        Ok(Some(p)) => {
            st.sel = p;
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique(("tbl_cell", p.1.max(0) as usize, p.0.max(0) as usize))));
        }
        Ok(None) => {}
        Err(e) => st.notice = Some(e),
    }
    if done.is_some() {
        return done;
    }
    (!open).then_some(TableDone::Cancel)
}
