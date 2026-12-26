//! Core setup windows: Setup > Definitions (with the definition, blockout type and image category editors).
//! `menu` adds this group's items to the Setup or Lists menu; `show` draws its open windows.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_core::defs::{categories, CatOptions, DefEdit, DefRow, IMAGE_EXCLUSIVE};
use cd_model::Def;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

/// A question waiting for OK/Cancel (or Yes/No).
#[derive(Clone)]
enum Ask {
    /// Hide from the list after DefL.CanHideDef's warnings.
    Hide(Def, Vec<String>),
    /// The edit window's Save after the hide warnings.
    EditHide(Vec<String>),
    Alphabetize,
    /// Delete in the edit window, after the auto note question.
    DeleteAutoNote,
    /// The image category editor's question.
    Image(String),
}

/// The blockout type editor (FormDefEditBlockout).
#[derive(Clone)]
struct BlockoutEdit {
    def: Def,
    is_new: bool,
    name: String,
    dont_copy: bool,
    no_schedule: bool,
    hidden: bool,
    color: i32,
}

/// The image category editor (FormDefEditImages).
#[derive(Clone)]
struct ImageEdit {
    def: Def,
    is_new: bool,
    name: String,
    flags: String,
    hidden: bool,
}

pub(super) struct DefsWin {
    cats: Vec<CatOptions>,
    cat: usize,
    rows: Vec<DefRow>,
    selected: Option<usize>,
    changed: bool,
    edit: Option<DefEdit>,
    blockout: Option<BlockoutEdit>,
    image: Option<ImageEdit>,
    parent_pick: Option<Vec<Def>>,
    ask: Option<Ask>,
    notice: Option<String>,
    /// The closing log entry's text: "Definitions" from the Setup menu, "Definitions." from Supply Inventory's
    /// Categories.
    log_text: &'static str,
}

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {
    pub(super) defs: Option<Box<DefsWin>>,
}

fn rgb(c: i32) -> Color32 {
    let c = c as u32;
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn color_button(ui: &mut egui::Ui, c: &mut i32) -> bool {
    let u = *c as u32;
    let mut col = [((u >> 16) & 0xFF) as u8, ((u >> 8) & 0xFF) as u8, (u & 0xFF) as u8];
    if ui.color_edit_button_srgb(&mut col).changed() {
        *c = (0xFF00_0000u32 | (col[0] as u32) << 16 | (col[1] as u32) << 8 | col[2] as u32) as i32;
        return true;
    }
    false
}

impl Main {
    /// This group's entries in the Setup menu (or the Lists menu where 24.3 has them there): `lists` is true when called
    /// for the Lists menu.
    pub(super) fn setup_core_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            return;
        }
        if ui.button("Definitions").clicked() {
            ui.close();
            self.setup_core_defs_open();
        }
    }

    /// Setup > Definitions (also from the Setup Wizard).
    pub(super) fn setup_core_defs_open(&mut self) {
        {
            match self.session.defs_open() {
                Ok(()) => {
                    let cats = categories();
                    let mut w = DefsWin { cats, cat: 0, rows: vec![], selected: None, changed: false, edit: None, blockout: None, image: None, parent_pick: None, ask: None, notice: None, log_text: "Definitions" };
                    // 24.3 opens on Account Colors.
                    w.cat = w.cats.iter().position(|c| c.cat.0 == 0).unwrap_or(0);
                    if let Err(e) = refill(&mut self.session, &mut w) {
                        self.info = Some(e);
                    }
                    self.setup_core.defs = Some(Box::new(w));
                }
                Err(e) => self.info = Some(e.0),
            }
        }
    }

    /// FormDefinitions opened on one category from elsewhere (Supply Inventory's Categories: DefEdit permission, then
    /// "Definitions." in the log when it closes).
    pub(super) fn open_defs_at(&mut self, cat: cd_model::DefCat) {
        match self.session.defs_open() {
            Ok(()) => {
                let cats = categories();
                let mut w = DefsWin { cats, cat: 0, rows: vec![], selected: None, changed: false, edit: None, blockout: None, image: None, parent_pick: None, ask: None, notice: None, log_text: "Definitions." };
                w.cat = w.cats.iter().position(|c| c.cat == cat).unwrap_or(0);
                if let Err(e) = refill(&mut self.session, &mut w) {
                    self.info = Some(e);
                }
                self.setup_core.defs = Some(Box::new(w));
            }
            Err(e) => self.info = Some(e.0),
        }
    }

    /// Draws this group's open windows each frame.
    pub(super) fn setup_core_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.setup_core.defs.is_some() {
            self.show_defs(ctx);
        }
        Ok(())
    }

    fn show_defs(&mut self, ctx: &egui::Context) {
        let Some(w) = &mut self.setup_core.defs else { return };
        let s = &mut self.session;
        if let Some(m) = w.notice.clone() {
            egui::Modal::new(egui::Id::unique("defs_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    w.notice = None;
                }
            });
            return;
        }
        if let Some(a) = w.ask.clone() {
            let (text, yes, no) = match &a {
                Ask::Hide(_, q) | Ask::EditHide(q) => (q[0].clone(), "OK", "Cancel"),
                Ask::Alphabetize => ("Alphabetizing does not have an 'undo' button.  Continue?".to_string(), "OK", "Cancel"),
                Ask::DeleteAutoNote => ("Deleting this Auto Note Category will uncategorize some auto notes.  Delete anyway?".to_string(), "Yes", "No"),
                Ask::Image(t) => (t.clone(), if t.starts_with("Warning") { "OK" } else { "Yes" }, if t.starts_with("Warning") { "Cancel" } else { "No" }),
            };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("defs_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text);
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(ok) = answer else { return };
            w.ask = None;
            if !ok {
                return;
            }
            let r: Result<(), String> = (|| {
                match a {
                    Ask::Hide(d, mut q) => {
                        q.remove(0);
                        if !q.is_empty() {
                            w.ask = Some(Ask::Hide(d, q));
                            return Ok(());
                        }
                        s.def_hide(&d).map_err(|e| e.0)?;
                        w.changed = true;
                    }
                    Ask::EditHide(mut q) => {
                        q.remove(0);
                        if !q.is_empty() {
                            w.ask = Some(Ask::EditHide(q));
                            return Ok(());
                        }
                        if let Some(e) = &mut w.edit {
                            s.def_edit_save(e, true).map_err(|e| e.0)?;
                            w.edit = None;
                            w.changed = true;
                        }
                    }
                    Ask::Alphabetize => {
                        let cat = w.cats[w.cat].cat;
                        s.defs_alphabetize(cat).map_err(|e| e.0)?;
                        w.changed = true;
                    }
                    Ask::DeleteAutoNote => {
                        if let Some(e) = w.edit.take() {
                            s.def_delete(&e).map_err(|e| e.0)?;
                            w.changed = true;
                        }
                    }
                    Ask::Image(_) => {
                        if let Some(im) = &mut w.image {
                            let r = s.def_image_save(&mut im.def, im.is_new, &im.name.clone(), &im.flags.clone(), im.hidden, true).map_err(|e| e.0)?;
                            if r.is_none() {
                                w.image = None;
                                w.changed = true;
                            }
                        }
                    }
                }
                Ok(())
            })();
            if let Err(e) = r {
                w.notice = Some(e);
            }
            let _ = refill(s, w);
            return;
        }
        if let Some(list) = w.parent_pick.clone() {
            let mut chosen: Option<Option<&Def>> = None;
            egui::Modal::new(egui::Id::unique("defs_parent")).show(ctx, |ui| {
                ui.label(RichText::new("Pick a parent category").strong());
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for d in &list {
                        if ui.selectable_label(false, &d.item_name).double_clicked() {
                            chosen = Some(Some(d));
                        }
                    }
                });
                if ui.button("Cancel").clicked() {
                    chosen = Some(None);
                }
            });
            if let Some(c) = chosen {
                if let (Some(d), Some(e)) = (c, &mut w.edit) {
                    e.selected_value = d.def_num.to_string();
                    e.value = d.item_name.clone();
                }
                w.parent_pick = None;
            }
            return;
        }
        if let Some(e) = &mut w.edit {
            show_def_edit(ctx, s, w_edit_parts(e), &mut w.ask, &mut w.notice, &mut w.parent_pick, &mut w.changed);
            if e_done(&mut w.edit) {
                let _ = refill(s, w);
            }
            return;
        }
        if let Some(b) = &mut w.blockout {
            let mut open = true;
            let (mut ok, mut cancel) = (false, false);
            egui::Window::new("Edit Blockout Type").id(egui::Id::unique("defs_blockout")).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("bo_fields").num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    ui.add(TextEdit::singleline(&mut b.name).desired_width(240.0));
                    ui.end_row();
                    ui.label("Color");
                    color_button(ui, &mut b.color);
                    ui.end_row();
                });
                ui.checkbox(&mut b.dont_copy, "Do not allow Cut/Copy/Paste");
                ui.checkbox(&mut b.no_schedule, "Do not allow appointments to be scheduled over this blockout");
                ui.checkbox(&mut b.hidden, "Hidden");
                ui.horizontal(|ui| {
                    ok = ui.button("OK").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if ok {
                let mut d = b.def.clone();
                match s.def_blockout_save(&mut d, b.is_new, &b.name.clone(), b.dont_copy, b.no_schedule, b.hidden, b.color) {
                    Ok(()) => {
                        w.blockout = None;
                        w.changed = true;
                        let _ = refill(s, w);
                    }
                    Err(e) => w.notice = Some(e.0),
                }
            } else if cancel || !open {
                w.blockout = None;
            }
            return;
        }
        if let Some(im) = &mut w.image {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Edit Image Category").id(egui::Id::unique("defs_image")).open(&mut open).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.add(TextEdit::singleline(&mut im.name).desired_width(240.0));
                });
                ui.label(RichText::new("Usage").strong());
                let labels = [
                    ('X', "Show in Chart module"), ('M', "Show Thumbnails"), ('F', "Patient Forms"), ('L', "Patient Portal"), ('P', "Patient Pictures"), ('S', "Statements"), ('T', "Graphical Tooth Charts"),
                    ('R', "Treatment Plans"), ('A', "Payment Plans"), ('C', "Claim Attachments"), ('B', "Lab Cases"), ('U', "Autosave Forms"), ('Y', "Task Attachments"), ('N', "Claim Responses"),
                ];
                for (c, label) in labels {
                    let mut on = im.flags.contains(c);
                    if ui.checkbox(&mut on, label).changed() {
                        if on {
                            if IMAGE_EXCLUSIVE.contains(c) {
                                im.flags.retain(|x| !IMAGE_EXCLUSIVE.contains(x));
                            }
                            im.flags.push(c);
                        } else {
                            im.flags.retain(|x| x != c);
                        }
                    }
                }
                ui.checkbox(&mut im.hidden, "Hidden");
                ui.horizontal(|ui| {
                    save = ui.button("Save").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if save {
                let mut d = im.def.clone();
                match s.def_image_save(&mut d, im.is_new, &im.name.clone(), &im.flags.clone(), im.hidden, false) {
                    Ok(Some(q)) => w.ask = Some(Ask::Image(q)),
                    Ok(None) => {
                        w.image = None;
                        w.changed = true;
                        let _ = refill(s, w);
                    }
                    Err(e) => w.notice = Some(e.0),
                }
            } else if cancel || !open {
                w.image = None;
            }
            return;
        }
        let mut open = true;
        let (mut add, mut hide, mut up, mut down, mut alpha, mut close) = (false, false, false, false, false, false);
        let mut cat_click: Option<usize> = None;
        let mut dbl: Option<usize> = None;
        let o = w.cats[w.cat].clone();
        egui::Window::new("Definitions").id(egui::Id::unique("defs_win")).default_size([980.0, 640.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(220.0);
                    ui.label(RichText::new("Select Category").strong());
                    egui::ScrollArea::vertical().id_salt("defs_cats").max_height(560.0).show(ui, |ui| {
                        for (i, c) in w.cats.iter().enumerate() {
                            if ui.selectable_label(i == w.cat, cd_core::setup_core::defs::cat_description(c.cat)).clicked() {
                                cat_click = Some(i);
                            }
                        }
                    });
                });
                ui.vertical(|ui| {
                    let mut g = Grid::new("", &[("Name", 190.0), (o.value_text.as_str(), 190.0), (if o.enable_color { "Color" } else { "" }, 40.0), (if o.can_hide { "Hide" } else { "" }, 30.0)]);
                    for r in &w.rows {
                        let mut c = cells(r.cells.to_vec());
                        if let Some(col) = r.color {
                            // The color cell: a swatch drawn in the definition's color.
                            c[2].text = "\u{2588}\u{2588}\u{2588}".into();
                            c[2].color = Some(col as u32 & 0xFFFFFF);
                        }
                        g.add(c);
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(520.0, 420.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let sel = w.selected;
                    let r = widgets::grid(&mut child, "defs_rows", &g, sel);
                    if let Some(i) = r.clicked {
                        w.selected = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        dbl = Some(i);
                    }
                    // Color swatches next to the grid for categories with colors.
                    if o.enable_color {
                        if let Some(r) = w.selected.and_then(|i| w.rows.get(i)) {
                            ui.horizontal(|ui| {
                                ui.label("Color of the selected item:");
                                let (rr, _) = ui.allocate_exact_size(vec2(40.0, 16.0), egui::Sense::hover());
                                ui.painter().rect_filled(rr, 2.0, rgb(r.def.item_color));
                            });
                        }
                    }
                    ui.label(RichText::new("Guidelines").strong());
                    ui.label(&o.help_text);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(o.can_edit_name, |ui| {
                            add = ui.button("Add").clicked();
                            if o.can_hide {
                                hide = ui.button("Hide").clicked();
                            }
                            up = ui.button("Up").clicked();
                            down = ui.button("Down").clicked();
                            alpha = ui.button("Alphabetize").clicked();
                        });
                        if !o.can_edit_name {
                            ui.weak("Not allowed");
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                        });
                    });
                });
            });
        });
        if let Some(i) = cat_click {
            w.cat = i;
            w.selected = None;
            let _ = refill(s, w);
            return;
        }
        let r: Result<(), String> = (|| {
            if let Some(i) = dbl {
                let d = w.rows[i].def.clone();
                open_editor(s, w, d, false)?;
            }
            if add {
                let d = s.def_new(o.cat).map_err(|e| e.0)?;
                open_editor(s, w, d, true)?;
            }
            if hide {
                let Some(d) = w.selected.and_then(|i| w.rows.get(i)).map(|r| r.def.clone()) else { return Err("Please select item first,".into()) };
                let q = s.def_can_hide(&d, &o).map_err(|e| e.0)?;
                if q.is_empty() {
                    s.def_hide(&d).map_err(|e| e.0)?;
                    w.changed = true;
                } else {
                    w.ask = Some(Ask::Hide(d, q));
                }
            }
            if up || down {
                let Some(i) = w.selected else { return Err("Please select an item first.".into()) };
                let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < w.rows.len()) };
                if let Some(j) = j {
                    let (a, b) = (w.rows[i].def.clone(), w.rows[j].def.clone());
                    s.def_swap(&a, &b).map_err(|e| e.0)?;
                    w.changed = true;
                    w.selected = Some(j);
                }
            }
            if alpha {
                w.ask = Some(Ask::Alphabetize);
            }
            Ok(())
        })();
        if let Err(e) = r {
            w.notice = Some(e);
        }
        if add || hide || up || down || dbl.is_some() {
            let _ = refill(s, w);
        }
        if !open || close {
            let changed = w.changed;
            if let Err(e) = s.defs_close(changed).and_then(|_| s.defs_closed_log_text(w.log_text)) {
                self.info = Some(e.0);
            }
            self.setup_core.defs = None;
        }
    }
}

/// The editor for a definition: the special ones for blockout types and image categories.
fn open_editor(s: &mut cd_core::Session, w: &mut DefsWin, d: Def, is_new: bool) -> Result<(), String> {
    let o = w.cats[w.cat].clone();
    match o.cat.0 {
        25 => {
            w.blockout = Some(BlockoutEdit {
                name: d.item_name.clone(),
                dont_copy: d.item_value.contains("DC"),
                no_schedule: d.item_value.contains("NS"),
                hidden: d.is_hidden,
                color: d.item_color,
                def: d,
                is_new,
            });
        }
        18 => {
            w.image = Some(ImageEdit { name: d.item_name.clone(), flags: d.item_value.chars().filter(|c| "XMFLPSTRACBUYN".contains(*c)).collect(), hidden: d.is_hidden, def: d, is_new });
        }
        42 | 51 => return Err("The Web Sched appointment type editor is not built yet in this program.".into()),
        _ => w.edit = Some(s.def_edit_open(d, &o, is_new).map_err(|e| e.0)?),
    }
    Ok(())
}

fn refill(s: &mut cd_core::Session, w: &mut DefsWin) -> Result<(), String> {
    let o = w.cats[w.cat].clone();
    w.rows = s.defs_rows(&o).map_err(|e| e.0)?;
    if w.selected.is_some_and(|i| i >= w.rows.len()) {
        w.selected = None;
    }
    Ok(())
}

/// The edit window's parts (kept apart so the window can borrow them one by one).
struct EditParts<'a> {
    e: &'a mut DefEdit,
}

fn w_edit_parts(e: &mut DefEdit) -> EditParts<'_> {
    EditParts { e }
}

thread_local! {
    static EDIT_DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the edit window closed this frame (it then is taken away).
fn e_done(edit: &mut Option<DefEdit>) -> bool {
    if EDIT_DONE.with(|c| c.replace(false)) {
        *edit = None;
        return true;
    }
    false
}

/// FormDefEdit.
fn show_def_edit(ctx: &egui::Context, s: &mut cd_core::Session, p: EditParts, ask: &mut Option<Ask>, notice: &mut Option<String>, parent_pick: &mut Option<Vec<Def>>, changed: &mut bool) {
    let e = p.e;
    let mut open = true;
    let (mut save, mut cancel, mut delete, mut pick, mut clear) = (false, false, false, false, false);
    egui::Window::new("Edit Definition").id(egui::Id::unique("def_edit")).default_size([460.0, 300.0]).open(&mut open).show(ctx, |ui| {
        egui::Grid::new("def_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Name");
            ui.add_enabled(e.opts.can_edit_name, TextEdit::singleline(&mut e.name).desired_width(260.0));
            ui.end_row();
            if e.value_visible || e.opts.is_value_def_num || e.opts.show_item_order_in_value {
                ui.label(&e.value_label);
                ui.horizontal(|ui| {
                    let read_only = e.opts.is_value_def_num || e.opts.show_item_order_in_value;
                    ui.add_enabled(!read_only, TextEdit::singleline(&mut e.value).desired_width(200.0));
                    if e.opts.is_value_def_num {
                        pick = ui.button("...").clicked();
                        clear = ui.button("Clear").clicked();
                    }
                });
                ui.end_row();
            }
            if e.opts.enable_color {
                ui.label("Color");
                ui.horizontal(|ui| {
                    if color_button(ui, &mut e.color) {
                        e.no_color = false;
                    }
                    if e.opts.show_no_color {
                        ui.checkbox(&mut e.no_color, "No Color");
                    }
                });
                ui.end_row();
            }
            if e.opts.can_hide {
                ui.label("");
                ui.add_enabled(!e.hidden_locked, egui::Checkbox::new(&mut e.hidden, "Hidden"));
                ui.end_row();
            }
        });
        if e.def.category.0 == 2 {
            ui.weak("The eConfirmation, eReminder, arrival and eClipboard check boxes for confirmation statuses are not built yet in this program; Save keeps their current settings.");
        }
        ui.separator();
        ui.horizontal(|ui| {
            if e.opts.can_delete {
                delete = ui.button("Delete").clicked();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
            });
        });
    });
    if pick {
        match s.def_parent_choices(&e.def) {
            Ok(l) => *parent_pick = Some(l),
            Err(err) => *notice = Some(err.0),
        }
    }
    if clear {
        e.selected_value.clear();
        e.value.clear();
    }
    if save {
        match s.def_edit_save(e, false) {
            Ok(q) if q.is_empty() => {
                *changed = true;
                EDIT_DONE.with(|c| c.set(true));
            }
            Ok(q) => *ask = Some(Ask::EditHide(q)),
            Err(err) => *notice = Some(err.0),
        }
    }
    if delete {
        if e.is_new {
            EDIT_DONE.with(|c| c.set(true));
            return;
        }
        match s.def_delete_needs_question(e) {
            Ok(true) => *ask = Some(Ask::DeleteAutoNote),
            Ok(false) => match s.def_delete(e) {
                Ok(()) => {
                    *changed = true;
                    EDIT_DONE.with(|c| c.set(true));
                }
                Err(err) => *notice = Some(err.0),
            },
            Err(err) => *notice = Some(err.0),
        }
    }
    if cancel || !open {
        EDIT_DONE.with(|c| c.set(true));
    }
}
