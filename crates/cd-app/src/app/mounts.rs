//! Mounts: Setup > Mounts (the list, the def window with its layout drawing, Generate, the item window) and the Images
//! module's mount windows (choosing a mount to create, the mount's info window and its Layout, a text item's window).
use super::images::Sel;
use super::shell::Main;
use super::Outcome;
use cd_core::mounts::{self as mt, Asked, Generate, ItemBoxes, MountDefEdit, MountDefsView, MountEdit};
use cd_model::{MountDef, MountItem, MountItemDef};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, Rect, RichText, Sense, Stroke, TextEdit};

/// What the Images module asks these windows to open.
#[derive(Clone, Debug)]
pub(super) enum MountReq {
    Pick,
    Edit(i64),
    ItemEdit(MountItem),
}

#[derive(Clone, Debug, PartialEq)]
enum Ask {
    /// "Delete mount?" for an existing def (Delete) or on Cancel of a new one.
    DeleteDef,
    CancelNew,
    /// "All orders will now be cleared."
    Reorder,
    /// "Delete?" in the item window.
    DeleteItem,
    /// Generate's "Width should normally be greater than height."
    HigherThanWide,
}

struct DefsWin {
    v: MountDefsView,
    sel: Option<usize>,
}

struct EditWin {
    e: MountDefEdit,
    /// Mouse down point and the item's original position, while dragging.
    drag: Option<(egui::Pos2, i32, i32)>,
}

#[derive(Default)]
pub(super) struct State {
    defs: Option<DefsWin>,
    edit: Option<EditWin>,
    /// Generate's boxes, and whether it opened from Load of a new def.
    gen: Option<(Generate, bool)>,
    item_def: Option<(usize, ItemBoxes)>,
    pick: Option<(Vec<(MountDef, Vec<MountItemDef>)>, usize)>,
    pub(super) mount_edit: Option<MountEdit>,
    item_edit: Option<(MountItem, ItemBoxes)>,
    ask: Option<Ask>,
    pub(super) notice: Option<String>,
    /// The mount's own layout window (mount_layout.rs), from Layout in the mount's info window.
    pub(super) layout: Option<super::mount_layout::LayoutWin>,
}

/// An ARGB number as 24.3 stores colors.
fn color(v: i32) -> Color32 {
    let u = v as u32;
    Color32::from_rgba_unmultiplied((u >> 16) as u8, (u >> 8) as u8, u as u8, 255)
}
fn argb(c: Color32) -> i32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    (0xFF00_0000u32 | (r as u32) << 16 | (g as u32) << 8 | b as u32) as i32
}

fn color_button(ui: &mut egui::Ui, label: &str, v: &mut i32) -> bool {
    ui.label(label);
    let mut c = color(*v);
    let changed = ui.color_edit_button_srgba(&mut c).changed();
    if changed {
        *v = argb(c);
    }
    changed
}

fn item_grid(ui: &mut egui::Ui, b: &mut ItemBoxes) {
    egui::Grid::new("mt_item_boxes").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        for (label, t) in [("X", &mut b.xpos), ("Y", &mut b.ypos), ("Width", &mut b.width), ("Height", &mut b.height), ("Rotate on acquire", &mut b.rotate), ("Tooth numbers", &mut b.teeth)] {
            ui.label(label);
            ui.add(TextEdit::singleline(t).desired_width(120.0));
            ui.end_row();
        }
        ui.label("Text showing");
        ui.add(TextEdit::multiline(&mut b.text_showing).desired_rows(4).desired_width(240.0));
        ui.end_row();
        ui.label("Font size");
        ui.add(TextEdit::singleline(&mut b.font_size).desired_width(60.0));
        ui.end_row();
    });
    ui.weak("Fields like [NameLF], [PatNum], [MountDate], [MountDescript], [MountProv] are filled in on the mount.");
}

impl Main {
    pub(super) fn mounts_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Mounts").clicked() {
            ui.close();
            match self.session.mount_defs_open() {
                Ok(v) => self.mounts.defs = Some(DefsWin { v, sel: None }),
                Err(e) => self.mounts.notice = Some(e.0),
            }
        }
    }

    /// The Images module's selection after a mount window: shown again (and the tree refilled).
    fn mounts_images_reload(&mut self, ctx: &egui::Context, sel: Option<Sel>) -> Outcome<()> {
        if let Some(st) = &mut self.images {
            self.session.images_refresh(&mut st.v).map_err(|e| e.0)?;
            if sel.is_some() {
                st.sel = sel;
            }
        }
        self.images_load(ctx)
    }

    pub(super) fn mounts_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // Requests from the Images module.
        if let Some(req) = self.images.as_mut().and_then(|st| st.mount_req.take()) {
            match req {
                MountReq::Pick => match self.session.mount_pick_list() {
                    Ok(list) => self.mounts.pick = Some((list, 0)),
                    Err(e) => self.mounts.notice = Some(e.0),
                },
                MountReq::Edit(n) => match self.session.mount_edit_open(n) {
                    Ok(e) => self.mounts.mount_edit = Some(e),
                    Err(e) => self.mounts.notice = Some(e.0),
                },
                MountReq::ItemEdit(it) => {
                    let b = cd_core::Session::item_boxes(it.xpos, it.ypos, it.width, it.height, it.rotate_on_acquire, &it.tooth_numbers, &it.text_showing, it.font_size);
                    self.mounts.item_edit = Some((it, b));
                }
            }
        }
        if let Some(n) = self.mounts.notice.clone() {
            let mut ok = false;
            egui::Window::new("Mounts").id(egui::Id::new("mt_notice")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).order(egui::Order::Foreground).show(ctx, |ui| {
                ui.label(&n);
                ok = ui.button("OK").clicked();
            });
            if ok {
                self.mounts.notice = None;
            }
            return Ok(());
        }
        if let Some(a) = self.mounts.ask.clone() {
            let text = match a {
                Ask::DeleteDef | Ask::CancelNew => "Delete mount?",
                Ask::Reorder => "All orders will now be cleared.",
                Ask::DeleteItem => "Delete?",
                Ask::HigherThanWide => "Width should normally be greater than height.  Continue anyway?",
            };
            let (mut yes, mut no) = (false, false);
            egui::Window::new("Question").id(egui::Id::new("mt_ask")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).order(egui::Order::Foreground).show(ctx, |ui| {
                ui.label(text);
                ui.horizontal(|ui| {
                    yes = ui.button("OK").clicked();
                    no = ui.button("Cancel").clicked();
                });
            });
            if yes || no {
                self.mounts.ask = None;
                let r = self.mounts_answer(a, yes);
                if let Err(e) = r {
                    self.mounts.notice = Some(e.0);
                }
            }
            return Ok(());
        }
        self.mount_defs_window(ctx);
        self.mount_def_edit_window(ctx);
        self.mount_generate_window(ctx);
        self.mount_item_def_window(ctx);
        let mut result = self.mount_pick_window(ctx);
        result = result.and(self.mount_edit_window(ctx));
        result = result.and(self.mount_layout_window(ctx));
        result.and(self.mount_item_edit_window(ctx))
    }

    fn mounts_answer(&mut self, a: Ask, yes: bool) -> cd_core::Result<()> {
        let refill = self.mounts_answer2(a, yes)?;
        if refill {
            self.mount_defs_refill();
        }
        Ok(())
    }

    fn mounts_answer2(&mut self, a: Ask, yes: bool) -> cd_core::Result<bool> {
        let st = &mut self.mounts;
        let s = &mut self.session;
        let mut refill = false;
        match a {
            Ask::DeleteDef | Ask::CancelNew if yes => {
                if let Some(w) = st.edit.take() {
                    s.mount_def_delete(&w.e)?;
                    refill = true;
                }
            }
            Ask::Reorder if yes => {
                if let Some(w) = &mut st.edit {
                    s.mount_item_defs_reorder_start(&mut w.e)?;
                }
            }
            Ask::DeleteItem if yes => {
                if let (Some(w), Some((i, _))) = (&mut st.edit, st.item_def.take()) {
                    s.mount_item_def_delete(&mut w.e, i)?;
                }
            }
            Ask::HigherThanWide => {
                if let (Some(w), Some((g, _))) = (&mut st.edit, st.gen.clone()) {
                    if yes && s.mount_def_generate(&mut w.e, &g, Some(true))? == Asked::Done {
                        st.gen = None;
                    }
                }
            }
            _ => {}
        }
        Ok(refill)
    }

    fn mount_defs_refill(&mut self) {
        if let Some(d) = &mut self.mounts.defs {
            if let Err(e) = self.session.mount_defs_fill(&mut d.v) {
                self.mounts.notice = Some(e.0);
            }
        }
    }

    fn mount_defs_window(&mut self, ctx: &egui::Context) {
        let busy = self.mounts.edit.is_some();
        let st = &mut self.mounts;
        let s = &mut self.session;
        let Some(d) = &mut st.defs else { return };
        let mut open = true;
        let (mut add, mut up, mut down, mut close, mut dbl) = (false, false, false, false, None);
        egui::Window::new("Mount Definitions").id(egui::Id::new("mt_defs")).open(&mut open).resizable(false).default_width(320.0).show(ctx, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_top(|ui| {
                    egui::ScrollArea::vertical().id_salt("mt_defs_list").max_height(320.0).min_scrolled_height(320.0).show(ui, |ui| {
                        ui.set_width(200.0);
                        for (i, def) in d.v.defs.iter().enumerate() {
                            let r = ui.selectable_label(d.sel == Some(i), &def.description);
                            if r.clicked() {
                                d.sel = Some(i);
                            }
                            if r.double_clicked() {
                                dbl = Some(i);
                            }
                        }
                    });
                    ui.vertical(|ui| {
                        add = ui.button("Add").clicked();
                        up = ui.button("Up").clicked();
                        down = ui.button("Down").clicked();
                        ui.add_space(160.0);
                        close = ui.button("Close").clicked();
                    });
                });
            });
        });
        let mut close_win = false;
        let r: cd_core::Result<()> = if add {
            s.mount_def_add(&mut d.v).map(|e| {
                st.edit = Some(EditWin { e, drag: None });
                st.gen = Some((Generate::default(), true));
            })
        } else if let Some(i) = dbl {
            s.mount_def_open(&mut d.v, i).map(|e| st.edit = Some(EditWin { e, drag: None }))
        } else if up || down {
            match d.sel {
                Some(i) => s.mount_def_move(&mut d.v, i, up).map(|n| d.sel = Some(n)),
                None => Ok(()),
            }
        } else if close || !open {
            close_win = true;
            s.mount_defs_close(&d.v)
        } else {
            Ok(())
        };
        if close_win {
            st.defs = None;
        }
        if let Err(e) = r {
            st.notice = Some(e.0);
        }
    }

    fn mount_def_edit_window(&mut self, ctx: &egui::Context) {
        let st = &mut self.mounts;
        let s = &mut self.session;
        let busy = st.gen.is_some() || st.item_def.is_some();
        let Some(w) = &mut st.edit else { return };
        let mut open = true;
        let (mut save, mut cancel, mut delete, mut add, mut up, mut down, mut reorder, mut generate) = (false, false, false, false, false, false, false, false);
        let mut clicked: Option<usize> = None;
        let mut dragged: Option<(usize, i32, i32)> = None;
        let mut dbl: Option<usize> = None;
        let mut nudge: Option<(i32, i32)> = None;
        let mut size_typed = false;
        let cats = s.image_cats(false).unwrap_or_default();
        let mut refill = false;
        egui::Window::new("Edit Mount Def").id(egui::Id::new("mt_def_edit")).open(&mut open).resizable(false).default_width(900.0).show(ctx, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_top(|ui| {
                    // The drawing: the mount outline and its items, fit to the space as CalcRatio does.
                    let back = vec2(560.0, 520.0);
                    let (rb, resp) = ui.allocate_exact_size(back, Sense::click_and_drag());
                    let e = &mut w.e;
                    let (mw, mh) = (e.def.width.max(1) as f32, e.def.height.max(1) as f32);
                    let ratio = (back.x / mw).min(back.y / mh);
                    let rm = Rect::from_min_size(rb.min + vec2((back.x - mw * ratio) / 2.0, (back.y - mh * ratio) / 2.0), vec2(mw * ratio, mh * ratio));
                    let p = ui.painter_at(rb);
                    p.rect_filled(rb, 0.0, Color32::from_gray(236));
                    p.rect_stroke(rm, 0.0, Stroke::new(1.0, Color32::BLUE), egui::StrokeKind::Middle);
                    let item_rect = |it: &MountItemDef| Rect::from_min_size(rm.min + vec2(it.xpos as f32, it.ypos as f32) * ratio, vec2(it.width as f32, it.height as f32) * ratio);
                    let order: Vec<usize> = (0..e.items.len()).filter(|&i| i as i32 != e.selected).chain((e.selected >= 0).then_some(e.selected as usize)).collect();
                    for i in order {
                        let it = &e.items[i];
                        let on = i as i32 == e.selected;
                        let r = item_rect(it);
                        let col = if on { Color32::RED } else { Color32::BLUE };
                        p.rect_stroke(r, 0.0, Stroke::new(1.0, col), egui::StrokeKind::Middle);
                        let tcol = if on { Color32::DARK_RED } else { Color32::from_rgb(0, 0, 139) };
                        if it.text_showing.is_empty() {
                            p.text(r.center(), egui::Align2::CENTER_CENTER, mt::item_label(it).replace("\r\n", "\n"), egui::FontId::proportional(11.0), tcol);
                        } else {
                            let size = (it.font_size * ratio).clamp(6.0, 40.0);
                            p.text(r.min, egui::Align2::LEFT_TOP, it.text_showing.replace("\r\n", "\n"), egui::FontId::proportional(size), tcol);
                        }
                    }
                    // HitTest: the first item containing the point.
                    let hit = |pos: egui::Pos2| e.items.iter().position(|it| item_rect(it).contains(pos));
                    if resp.drag_started() || resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            if e.reordering {
                                if resp.clicked() {
                                    if let Some(i) = hit(pos) {
                                        clicked = Some(i);
                                    }
                                }
                            } else {
                                e.selected = hit(pos).map_or(-1, |i| i as i32);
                                if e.selected >= 0 && resp.drag_started() {
                                    let it = &e.items[e.selected as usize];
                                    w.drag = Some((pos, it.xpos, it.ypos));
                                }
                            }
                        }
                    }
                    if resp.double_clicked() && !e.reordering && e.selected >= 0 {
                        dbl = Some(e.selected as usize);
                    }
                    if let (Some((start, x0, y0)), Some(pos)) = (w.drag, resp.interact_pointer_pos()) {
                        if e.selected >= 0 {
                            let i = e.selected as usize;
                            let x = (x0 as f32 + (pos.x - start.x) / ratio) as i32;
                            let y = (y0 as f32 + (pos.y - start.y) / ratio) as i32;
                            e.items[i].xpos = x.max(0).min(e.def.width - e.items[i].width);
                            e.items[i].ypos = y.max(0).min(e.def.height - e.items[i].height);
                            if resp.drag_stopped() {
                                dragged = Some((i, e.items[i].xpos, e.items[i].ypos));
                                w.drag = None;
                            }
                        }
                    }
                    if resp.hovered() && e.selected >= 0 {
                        ui.input(|inp| {
                            for (k, d) in [(egui::Key::ArrowLeft, (-1, 0)), (egui::Key::ArrowRight, (1, 0)), (egui::Key::ArrowUp, (0, -1)), (egui::Key::ArrowDown, (0, 1))] {
                                if inp.key_pressed(k) {
                                    nudge = Some(d);
                                }
                            }
                        });
                    }
                    ui.vertical(|ui| {
                        ui.set_width(300.0);
                        egui::Grid::new("mt_def_boxes").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                            ui.label("Description");
                            ui.add(TextEdit::singleline(&mut e.description).desired_width(170.0));
                            ui.end_row();
                            ui.label("Default category");
                            let name = if e.default_cat == 0 { "None".to_string() } else { cats.iter().find(|c| c.def_num == e.default_cat).map(|c| c.item_name.clone()).unwrap_or_default() };
                            ComboBox::from_id_salt("mt_cat").selected_text(name).width(170.0).show_ui(ui, |ui| {
                                ui.selectable_value(&mut e.default_cat, 0, "None");
                                for c in &cats {
                                    ui.selectable_value(&mut e.default_cat, c.def_num, &c.item_name);
                                }
                            });
                            ui.end_row();
                            ui.label("Width");
                            size_typed |= ui.add(TextEdit::singleline(&mut e.width).desired_width(70.0)).lost_focus();
                            ui.end_row();
                            ui.label("Height");
                            size_typed |= ui.add(TextEdit::singleline(&mut e.height).desired_width(70.0)).lost_focus();
                            ui.end_row();
                            color_button(ui, "Background", &mut e.color_back);
                            ui.end_row();
                            color_button(ui, "Text color", &mut e.color_fore);
                            ui.end_row();
                            if color_button(ui, "Text background", &mut e.color_text_back) {
                                e.transparent = false;
                            }
                            ui.end_row();
                            ui.label("");
                            if ui.checkbox(&mut e.transparent, "Transparent").clicked() {
                                e.color_text_back = e.color_back;
                            }
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut e.flip_on_acquire, "Flip on acquire");
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut e.adj_mode_after_series, "Adjust mode after series");
                            ui.end_row();
                            ui.label("Scale");
                            ui.add(TextEdit::singleline(&mut e.scale).desired_width(70.0));
                            ui.end_row();
                            ui.label("Decimals");
                            ui.add(TextEdit::singleline(&mut e.decimals).desired_width(40.0));
                            ui.end_row();
                            ui.label("Units");
                            ui.add(TextEdit::singleline(&mut e.units).desired_width(70.0));
                            ui.end_row();
                        });
                        if e.warning {
                            ui.colored_label(Color32::DARK_RED, "Warning: some items are outside the mount.");
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            add = ui.add_enabled(!e.reordering, Button::new("Add Item")).clicked();
                            up = ui.add_enabled(!e.reordering, Button::new("Up")).clicked();
                            down = ui.add_enabled(!e.reordering, Button::new("Down")).clicked();
                        });
                        ui.horizontal(|ui| {
                            reorder = ui.button(if e.reordering { "Stop" } else { "Reorder All" }).clicked();
                            generate = ui.add_enabled(!e.reordering, Button::new("Generate")).clicked();
                        });
                        ui.weak(if e.reordering { "Click the button again to stop reordering" } else { "This lets you reorder all items by clicking through them in sequence" });
                        ui.weak("Drag an item to move it, arrow keys nudge it, double-click to edit it.");
                        ui.separator();
                        ui.horizontal(|ui| {
                            delete = ui.button("Delete").clicked();
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                cancel = ui.button("Cancel").clicked();
                                save = ui.button(RichText::new("Save").strong()).clicked();
                            });
                        });
                    });
                });
            });
        });
        let e = &mut w.e;
        let (mut item_def, mut ask, mut gen, mut close, mut notice) = (None, None, false, false, None);
        let r: cd_core::Result<()> = (|| {
            if size_typed {
                s.mount_def_size_typed(e);
            }
            if let Some(i) = clicked {
                s.mount_item_defs_reorder_click(e, i)?;
            }
            if let Some((i, x, y)) = dragged {
                s.mount_item_def_dragged(e, i, x, y)?;
            }
            if let Some((dx, dy)) = nudge {
                s.mount_item_def_nudge(e, dx, dy)?;
            }
            if let Some(i) = dbl {
                let it = &e.items[i];
                item_def = Some((i, cd_core::Session::item_boxes(it.xpos, it.ypos, it.width, it.height, it.rotate_on_acquire, &it.tooth_numbers, &it.text_showing, it.font_size)));
            }
            if add {
                s.mount_item_def_add(e)?;
            }
            if up || down {
                s.mount_item_def_move(e, up)?;
            }
            if reorder {
                if e.reordering {
                    s.mount_item_defs_reorder_stop(e)?;
                } else {
                    ask = Some(Ask::Reorder);
                }
            }
            if generate {
                gen = true;
            }
            if delete {
                if e.is_new {
                    s.mount_def_delete(e)?;
                    close = true;
                    refill = true;
                } else {
                    ask = Some(Ask::DeleteDef);
                }
            } else if save {
                if let Some(warn) = s.mount_def_save(e)? {
                    notice = Some(warn);
                }
                close = true;
                refill = true;
            } else if cancel || !open {
                if e.is_new {
                    ask = Some(Ask::CancelNew);
                } else {
                    close = true;
                    refill = true;
                }
            }
            Ok(())
        })();
        if item_def.is_some() {
            st.item_def = item_def;
        }
        if ask.is_some() {
            st.ask = ask;
        }
        if gen {
            st.gen = Some((Generate::default(), false));
        }
        if close {
            st.edit = None;
        }
        if notice.is_some() {
            st.notice = notice;
        }
        if let Err(e) = r {
            st.notice = Some(e.0);
        }
        if refill {
            self.mount_defs_refill();
        }
    }

    fn mount_generate_window(&mut self, ctx: &egui::Context) {
        let st = &mut self.mounts;
        let s = &mut self.session;
        let (Some(w), Some((g, from_load))) = (&mut st.edit, &mut st.gen) else { return };
        let mut open = true;
        let (mut ok, mut cancel) = (false, false);
        let mut refill = false;
        egui::Window::new("Generate Mount").id(egui::Id::new("mt_gen")).open(&mut open).collapsible(false).resizable(false).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.label("Type");
            for (i, k) in mt::GENERATE_KINDS.iter().enumerate() {
                ui.radio_value(&mut g.kind, i, *k);
            }
            egui::Grid::new("mt_gen_boxes").num_columns(2).show(ui, |ui| {
                ui.label("Item width");
                ui.add(TextEdit::singleline(&mut g.width).desired_width(70.0));
                ui.end_row();
                ui.label("Item height");
                ui.add(TextEdit::singleline(&mut g.height).desired_width(70.0));
                ui.end_row();
                if g.kind == 6 {
                    ui.label("Columns");
                    ui.add(TextEdit::singleline(&mut g.columns).desired_width(40.0));
                    ui.end_row();
                    ui.label("Rows");
                    ui.add(TextEdit::singleline(&mut g.rows).desired_width(40.0));
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                ok = ui.button(RichText::new("OK").strong()).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if ok {
            let g2 = g.clone();
            match s.mount_def_generate(&mut w.e, &g2, None) {
                Ok(Asked::Done) => st.gen = None,
                Ok(Asked::Ask(_)) => st.ask = Some(Ask::HigherThanWide),
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            let new_def = *from_load;
            st.gen = None;
            if new_def {
                // Load of a new def: Generate cancelled deletes the def and closes the window.
                if let Err(e) = s.mount_def_generate_cancelled(&w.e) {
                    st.notice = Some(e.0);
                }
                st.edit = None;
                refill = true;
            }
        }
        if refill {
            self.mount_defs_refill();
        }
    }

    fn mount_item_def_window(&mut self, ctx: &egui::Context) {
        let st = &mut self.mounts;
        let s = &mut self.session;
        let (Some(w), Some((i, b))) = (&mut st.edit, &mut st.item_def) else { return };
        let mut open = true;
        let (mut save, mut delete, mut cancel) = (false, false, false);
        egui::Window::new("Edit Mount Item Def").id(egui::Id::new("mt_item_def")).open(&mut open).collapsible(false).resizable(false).order(egui::Order::Foreground).show(ctx, |ui| {
            item_grid(ui, b);
            ui.horizontal(|ui| {
                delete = ui.button("Delete").clicked();
                save = ui.button(RichText::new("Save").strong()).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        let idx = *i;
        if save {
            let b2 = b.clone();
            match s.mount_item_def_save(&mut w.e, idx, &b2) {
                Ok(()) => st.item_def = None,
                Err(e) => st.notice = Some(e.0),
            }
        } else if delete {
            st.ask = Some(Ask::DeleteItem);
        } else if cancel || !open {
            st.item_def = None;
        }
    }

    /// FrmMountAndAcquire: the defs with little pictures; Mount creates the chosen one. Acquiring is not built.
    fn mount_pick_window(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some((list, sel)) = &mut self.mounts.pick else { return Ok(()) };
        let mut open = true;
        let (mut mount, mut cancel) = (false, false);
        egui::Window::new("Mount / Acquire").id(egui::Id::new("mt_pick")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label("Mounts");
            egui::ScrollArea::vertical().id_salt("mt_pick_list").max_height(380.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(460.0);
                    for (i, (d, items)) in list.iter().enumerate() {
                        ui.vertical(|ui| {
                            let (r, resp) = ui.allocate_exact_size(vec2(100.0, 100.0), Sense::click());
                            let p = ui.painter_at(r);
                            p.rect_filled(r, 0.0, Color32::WHITE);
                            let ratio = (100.0 / d.width.max(1) as f32).min(100.0 / d.height.max(1) as f32);
                            let rm = Rect::from_min_size(r.min + vec2((100.0 - d.width as f32 * ratio) / 2.0, (100.0 - d.height as f32 * ratio) / 2.0), vec2(d.width as f32, d.height as f32) * ratio);
                            p.rect_filled(rm, 0.0, color(d.color_back));
                            for it in items {
                                p.rect_stroke(Rect::from_min_size(rm.min + vec2(it.xpos as f32, it.ypos as f32) * ratio, vec2(it.width as f32, it.height as f32) * ratio), 0.0, Stroke::new(1.0, Color32::from_gray(100)), egui::StrokeKind::Middle);
                            }
                            p.rect_stroke(r, 0.0, Stroke::new(if *sel == i { 2.5 } else { 1.0 }, if *sel == i { Color32::from_rgb(40, 110, 220) } else { Color32::from_gray(100) }), egui::StrokeKind::Inside);
                            if resp.clicked() {
                                *sel = i;
                            }
                            if resp.double_clicked() {
                                *sel = i;
                                mount = true;
                            }
                            ui.label(&d.description);
                        });
                    }
                });
            });
            if list.is_empty() {
                ui.weak("No mounts are set up (Setup > Mounts).");
            }
            ui.separator();
            ui.label("Devices");
            ui.weak("Acquiring from imaging devices is not built yet in this program.");
            ui.horizontal(|ui| {
                mount |= ui.button(RichText::new("Mount").strong()).clicked();
                ui.add_enabled(false, Button::new("Acquire")).on_disabled_hover_text("Not built yet in this program.");
                ui.add_enabled(false, Button::new("Mount and Acquire")).on_disabled_hover_text("Not built yet in this program.");
                cancel = ui.button("Cancel").clicked();
            });
        });
        if mount {
            let Some((def, _)) = list.get(*sel).cloned() else {
                self.mounts.notice = Some("Please select a mount first.".into());
                return Ok(());
            };
            self.mounts.pick = None;
            let Some(st) = &mut self.images else { return Ok(()) };
            let cat = super::images::images_category_of(st);
            match self.session.mount_create(&mut st.v, &def, cat, chrono::Local::now().naive_local().with_nanosecond(0).unwrap_or_default()) {
                Ok(m) => return self.mounts_images_reload(ctx, Some(Sel::Mount(m.mount_num))),
                Err(e) => self.mounts.notice = Some(e.0),
            }
        } else if cancel || !open {
            self.mounts.pick = None;
        }
        Ok(())
    }

    fn mount_edit_window(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let busy = self.mounts.layout.is_some();
        let Some(e) = &mut self.mounts.mount_edit else { return Ok(()) };
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        let mut layout = false;
        let provs = self.session.db.select::<cd_model::Provider>("WHERE IsHidden=0 ORDER BY ItemOrder", ()).unwrap_or_default();
        egui::Window::new("Mount Info").id(egui::Id::new("mt_mount_edit")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label("Category");
                    egui::ScrollArea::vertical().id_salt("mt_me_cats").max_height(220.0).show(ui, |ui| {
                        ui.set_width(170.0);
                        for (i, c) in e.categories.iter().enumerate() {
                            if ui.selectable_label(e.category == i as i32, &c.item_name).clicked() {
                                e.category = i as i32;
                            }
                        }
                    });
                });
                egui::Grid::new("mt_me_boxes").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Date");
                    ui.add(TextEdit::singleline(&mut e.date).desired_width(100.0));
                    ui.end_row();
                    ui.label("Time");
                    ui.add(TextEdit::singleline(&mut e.time).desired_width(100.0));
                    ui.end_row();
                    ui.label("Provider");
                    let name = if e.prov_num == 0 { "None".to_string() } else { provs.iter().find(|p| p.prov_num == e.prov_num).map(|p| p.abbr.clone()).unwrap_or_default() };
                    ComboBox::from_id_salt("mt_me_prov").selected_text(name).show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.prov_num, 0, "None");
                        for p in &provs {
                            ui.selectable_value(&mut e.prov_num, p.prov_num, &p.abbr);
                        }
                    });
                    ui.end_row();
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut e.description).desired_width(200.0));
                    ui.end_row();
                    ui.label("Note");
                    ui.add(TextEdit::multiline(&mut e.note).desired_rows(3).desired_width(200.0));
                    ui.end_row();
                    color_button(ui, "Background", &mut e.color_back);
                    ui.end_row();
                    color_button(ui, "Text color", &mut e.color_fore);
                    ui.end_row();
                    if color_button(ui, "Text background", &mut e.color_text_back) {
                        e.transparent = false;
                    }
                    ui.end_row();
                    ui.label("");
                    if ui.checkbox(&mut e.transparent, "Transparent").clicked() {
                        e.color_text_back = e.color_back;
                    }
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.flip_on_acquire, "Flip on acquire");
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.adj_mode_after_series, "Adjust mode after series");
                    ui.end_row();
                });
            });
            if ui.button("Layout").on_hover_text("Edit the positions and sizes of this mount's items").clicked() {
                layout = true;
            }
            ui.horizontal(|ui| {
                save = ui.button(RichText::new("Save").strong()).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if layout && !busy {
            let n = e.mount.mount_num;
            if let Err(err) = self.mount_layout_open(n) {
                self.mounts.notice = Some(err.0);
            }
            return Ok(());
        }
        if busy {
            return Ok(());
        }
        if save {
            let e2 = e.clone();
            match self.session.mount_edit_save(&e2) {
                Ok(m) => {
                    self.mounts.mount_edit = None;
                    return self.mounts_images_reload(ctx, Some(Sel::Mount(m.mount_num)));
                }
                Err(err) => self.mounts.notice = Some(err.0),
            }
        } else if cancel || !open {
            self.mounts.mount_edit = None;
            return self.mounts_images_reload(ctx, None);
        }
        Ok(())
    }

    fn mount_item_edit_window(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some((it, b)) = &mut self.mounts.item_edit else { return Ok(()) };
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        egui::Window::new("Edit Mount Item").id(egui::Id::new("mt_item_edit")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            item_grid(ui, b);
            ui.horizontal(|ui| {
                save = ui.button(RichText::new("Save").strong()).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if save {
            let (it2, b2) = (it.clone(), b.clone());
            match self.session.mount_item_save(&it2, &b2) {
                Ok(_) => {
                    self.mounts.item_edit = None;
                    return self.mounts_images_reload(ctx, None);
                }
                Err(e) => self.mounts.notice = Some(e.0),
            }
        } else if cancel || !open {
            self.mounts.item_edit = None;
        }
        Ok(())
    }
}

use chrono::Timelike;

#[cfg(test)]
#[path = "mounts_test.rs"]
mod mounts_test;
