//! A mount's own layout (FrmMountLayoutEdit, from Layout in the mount's info window): the drawing of its items, drag
//! to move, the arrow keys, Add, Up/Down, Reorder All, the width and height, and the item window in layout mode
//! (FrmMountItemEdit with Delete).
use super::shell::Main;
use super::Outcome;
use cd_core::mounts::{ItemBoxes, MountLayout};
use cd_model::MountItem;
use eframe::egui::{self, vec2, Color32, Rect, RichText, Sense, Stroke, TextEdit};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    /// "All orders will now be cleared."
    Reorder,
    /// "Delete?" in the item window.
    DeleteItem,
}

pub(super) struct LayoutWin {
    pub(super) e: MountLayout,
    /// Mouse down point and the item's original position, while dragging.
    drag: Option<(egui::Pos2, i32, i32)>,
    item: Option<(usize, ItemBoxes)>,
    ask: Option<Ask>,
    notice: Option<String>,
}

impl LayoutWin {
    pub(super) fn new(e: MountLayout) -> Self {
        LayoutWin { e, drag: None, item: None, ask: None, notice: None }
    }
}

/// The text 24.3 draws in an item without text.
fn item_label(it: &MountItem) -> String {
    format!("#{}\nPos: {}, {}\nSize: {} x {}\nRot: {}\nTeeth: {}", it.item_order, it.xpos, it.ypos, it.width, it.height, it.rotate_on_acquire, it.tooth_numbers)
}

impl Main {
    /// Opens the layout window on the mount the info window shows.
    pub(super) fn mount_layout_open(&mut self, mount_num: i64) -> cd_core::Result<()> {
        let e = self.session.mount_layout_open(mount_num)?;
        self.mounts.layout = Some(LayoutWin::new(e));
        Ok(())
    }

    pub(super) fn mount_layout_window(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let s = &mut self.session;
        let Some(w) = &mut self.mounts.layout else { return Ok(()) };
        // The notice and the questions over the window.
        if let Some(n) = w.notice.clone() {
            egui::Window::new("Mount Layout ").id(egui::Id::new("mt_layout_notice")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).order(egui::Order::Foreground).show(ctx, |ui| {
                ui.label(&n);
                if ui.button("OK").clicked() {
                    w.notice = None;
                }
            });
        }
        if let Some(a) = w.ask {
            let (mut yes, mut no) = (false, false);
            egui::Window::new("Question").id(egui::Id::new("mt_layout_ask")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).order(egui::Order::Foreground).show(ctx, |ui| {
                ui.label(if a == Ask::Reorder { "All orders will now be cleared." } else { "Delete?" });
                ui.horizontal(|ui| {
                    yes = ui.button("OK").clicked();
                    no = ui.button("Cancel").clicked();
                });
            });
            if yes || no {
                w.ask = None;
                if yes {
                    let r = match a {
                        Ask::Reorder => s.mount_layout_reorder_start(&mut w.e),
                        Ask::DeleteItem => match w.item.as_ref().map(|x| x.0) {
                            Some(i) => s.mount_layout_item_delete(&mut w.e, i).map(|_| {
                                w.item = None;
                            }),
                            None => Ok(()),
                        },
                    };
                    if let Err(e) = r {
                        w.notice = Some(e.0);
                    }
                }
            }
        }
        let busy = w.notice.is_some() || w.ask.is_some();
        // The item window (layout mode).
        if let Some((idx, b)) = &mut w.item {
            let (mut save, mut cancel, mut delete) = (false, false, false);
            egui::Window::new("Edit Mount Item").id(egui::Id::new("mt_layout_item")).collapsible(false).resizable(false).order(egui::Order::Foreground).show(ctx, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    egui::Grid::new("mt_layout_item_boxes").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        for (label, t) in [("X", &mut b.xpos), ("Y", &mut b.ypos), ("Width", &mut b.width), ("Height", &mut b.height), ("Rotate on acquire", &mut b.rotate), ("Tooth numbers", &mut b.teeth), ("Text showing", &mut b.text_showing), ("Font size", &mut b.font_size)] {
                            ui.label(label);
                            ui.add(TextEdit::singleline(t).desired_width(140.0));
                            ui.end_row();
                        }
                    });
                    ui.horizontal(|ui| {
                        delete = ui.button("Delete").clicked();
                        save = ui.button(RichText::new("Save").strong()).clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
            });
            let i = *idx;
            if delete {
                w.ask = Some(Ask::DeleteItem);
            } else if save {
                let b2 = b.clone();
                match s.mount_layout_item_save(&mut w.e, i, &b2) {
                    Ok(()) => w.item = None,
                    Err(e) => w.notice = Some(e.0),
                }
            } else if cancel {
                w.item = None;
                if let Err(e) = s.mount_layout_fill(&mut w.e) {
                    w.notice = Some(e.0);
                }
            }
        }
        let busy = busy || w.item.is_some();
        let mut open = true;
        let (mut save, mut add, mut up, mut down, mut reorder) = (false, false, false, false, false);
        let mut clicked: Option<usize> = None;
        let mut dragged: Option<(usize, i32, i32)> = None;
        let mut dbl: Option<usize> = None;
        let mut nudge: Option<(i32, i32)> = None;
        let mut size_typed = false;
        egui::Window::new("Mount Layout").id(egui::Id::new("mt_layout")).open(&mut open).resizable(false).collapsible(false).default_width(900.0).show(ctx, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_top(|ui| {
                    // The drawing, fit to the space as CalcRatio does.
                    let back = vec2(620.0, 520.0);
                    let (rb, resp) = ui.allocate_exact_size(back, Sense::click_and_drag());
                    let e = &mut w.e;
                    let (mw, mh) = (e.mount.width.max(1) as f32, e.mount.height.max(1) as f32);
                    let ratio = (back.x / mw).min(back.y / mh);
                    let rm = Rect::from_min_size(rb.min + vec2((back.x - mw * ratio) / 2.0, (back.y - mh * ratio) / 2.0), vec2(mw * ratio, mh * ratio));
                    let p = ui.painter_at(rb);
                    p.rect_filled(rb, 0.0, Color32::from_rgb(0xFC, 0xFD, 0xFE));
                    p.rect_stroke(rm, 0.0, Stroke::new(1.0, Color32::BLUE), egui::StrokeKind::Middle);
                    let item_rect = |it: &MountItem| Rect::from_min_size(rm.min + vec2(it.xpos as f32, it.ypos as f32) * ratio, vec2(it.width as f32, it.height as f32) * ratio);
                    let order: Vec<usize> = (0..e.items.len()).filter(|&i| i as i32 != e.selected).chain((e.selected >= 0).then_some(e.selected as usize)).collect();
                    for i in order {
                        let it = &e.items[i];
                        if it.item_order == -1 {
                            continue;
                        }
                        let on = i as i32 == e.selected;
                        let r = item_rect(it);
                        p.rect_stroke(r, 0.0, Stroke::new(1.0, if on { Color32::RED } else { Color32::BLUE }), egui::StrokeKind::Middle);
                        let tcol = if on { Color32::DARK_RED } else { Color32::from_rgb(0, 0, 139) };
                        if it.text_showing.is_empty() {
                            p.text(r.center(), egui::Align2::CENTER_CENTER, item_label(it), egui::FontId::proportional(11.0), tcol);
                        } else {
                            let size = (it.font_size * ratio).clamp(6.0, 40.0);
                            p.text(r.min, egui::Align2::LEFT_TOP, it.text_showing.replace("\r\n", "\n"), egui::FontId::proportional(size), tcol);
                        }
                    }
                    // HitTest: the first mounted item containing the point.
                    let hit = |pos: egui::Pos2| e.items.iter().position(|it| it.item_order != -1 && item_rect(it).contains(pos));
                    if resp.drag_started() || resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            if e.reordering {
                                if resp.clicked() {
                                    clicked = hit(pos);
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
                            e.items[i].xpos = x.max(0).min(e.mount.width - e.items[i].width);
                            e.items[i].ypos = y.max(0).min(e.mount.height - e.items[i].height);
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
                        ui.set_width(250.0);
                        egui::Grid::new("mt_layout_boxes").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                            ui.label("Width");
                            size_typed |= ui.add(TextEdit::singleline(&mut e.width).desired_width(70.0)).lost_focus();
                            ui.end_row();
                            ui.label("Height");
                            size_typed |= ui.add(TextEdit::singleline(&mut e.height).desired_width(70.0)).lost_focus();
                            ui.end_row();
                        });
                        if e.warning {
                            ui.colored_label(Color32::DARK_RED, "Warning: Some items are outside the mount.");
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            add = ui.button("Add").clicked();
                            up = ui.button("Up").clicked();
                            down = ui.button("Down").clicked();
                        });
                        reorder = ui.button(if e.reordering { "Stop" } else { "Reorder All" }).clicked();
                        ui.label(if e.reordering { "Click the button again to stop reordering" } else { "This lets you reorder all items by clicking through them in sequence" });
                        ui.add_space(8.0);
                        ui.weak("Double click an item to edit it. Drag or use the arrow keys to move it.");
                        ui.add_space(8.0);
                        save = ui.button(RichText::new("Save").strong()).clicked();
                    });
                });
            });
        });
        let e = &mut w.e;
        let r: cd_core::Result<()> = (|| {
            if let Some(i) = clicked {
                s.mount_layout_reorder_click(e, i)?;
            }
            if let Some((i, x, y)) = dragged {
                s.mount_layout_dragged(e, i, x, y)?;
            }
            if let Some((dx, dy)) = nudge {
                s.mount_layout_nudge(e, dx, dy)?;
            }
            if size_typed {
                cd_core::Session::mount_layout_size_typed(e);
            }
            if add {
                s.mount_layout_add(e)?;
            }
            if up || down {
                s.mount_layout_move(e, up)?;
            }
            if reorder {
                if e.reordering {
                    cd_core::Session::mount_layout_reorder_stop(e);
                } else {
                    w.ask = Some(Ask::Reorder);
                }
            }
            if let Some(i) = dbl {
                w.drag = None;
                let it = &e.items[i];
                w.item = Some((i, cd_core::Session::item_boxes(it.xpos, it.ypos, it.width, it.height, it.rotate_on_acquire, &it.tooth_numbers, &it.text_showing, it.font_size)));
            }
            Ok(())
        })();
        if let Err(err) = r {
            w.notice = Some(err.0);
        }
        let mut closed = !open;
        if save {
            match s.mount_layout_save(&mut w.e) {
                Ok(_) => closed = true,
                Err(err) => w.notice = Some(err.0),
            }
        }
        if closed {
            let n = w.e.mount.mount_num;
            self.mounts.layout = None;
            if let Some(st) = &mut self.images {
                st.sel = Some(super::images::Sel::Mount(n));
            }
            return self.images_load(ctx);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "images_more2_test.rs"]
mod images_more2_test;
