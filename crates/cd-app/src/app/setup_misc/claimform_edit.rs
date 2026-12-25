//! The claim form editor (24.3's FormClaimFormEdit) and its item window (FormClaimFormItemEdit).
use cd_core::setup_misc::claimform_fields::FIELD_NAMES;
use cd_core::setup_misc::claimforms::{is_right_aligned, ClaimFormEdit, ItemEdit};
use cd_core::Session;
use eframe::egui::{self, vec2, Color32, Pos2, Rect, Stroke, TextEdit};
use std::collections::HashMap;

/// The editor window's state.
pub(crate) struct EditWin {
    pub(crate) e: ClaimFormEdit,
    pub(crate) item: Option<ItemEdit>,
    /// Pictures by file name (None: not found).
    pictures: HashMap<String, Option<egui::TextureHandle>>,
    fonts: Vec<String>,
    font_size: String,
}

impl EditWin {
    pub(crate) fn new(e: ClaimFormEdit) -> EditWin {
        let font_size = cd_core::setup_prefs::imaging_manage::g7(e.def.form.font_size);
        EditWin { e, item: None, pictures: HashMap::new(), fonts: cd_core::setup_sheets::fonts::installed(), font_size }
    }
}

/// What closing the editor asks of the list window.
pub(crate) enum Closed {
    Saved,
    Cancelled,
}

/// Graphics.MeasureString's size of a field's sample text in the form's font (for items without a size).
fn measure(font: &str, size: f32, text: &str) -> (f32, f32) {
    let em = size * 96.0 / 72.0;
    let w: f32 = cd_core::sheets_fill::measure::gdi_advances(text, font, size, false).iter().sum::<f32>() * 96.0 / 72.0;
    (w + em / 3.0, cd_core::sheets_fill::measure::line_height(font, size, false))
}

fn texture(ctx: &egui::Context, name: &str, img: &image::RgbaImage) -> egui::TextureHandle {
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    ctx.load_texture(format!("cfe_{name}"), ci, egui::TextureOptions::LINEAR)
}

/// Shows the editor; gives Saved or Cancelled when it closes, and a message for the notice box.
pub(crate) fn show(ctx: &egui::Context, w: &mut EditWin, s: &mut Session, msg: &mut Option<String>) -> Option<Closed> {
    let internal = w.e.is_internal();
    let busy = w.item.is_some();
    let mut out = None;
    let mut open = true;
    let screen = ctx.content_rect();
    egui::Window::new("Claim Form")
        .id(egui::Id::unique("cfe_win"))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .max_size(vec2((screen.width() - 40.0).min(1240.0), (screen.height() - 60.0).min(860.0)))
        .show(ctx, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(250.0);
                        side_panel(ui, w, s, msg, internal, &mut out);
                    });
                    ui.separator();
                    canvas(ui, w, s, internal);
                });
            });
        });
    if !open && out.is_none() {
        out = Some(Closed::Cancelled);
    }
    // The item window, in front of the editor.
    if busy {
        show_item(ctx, w, s, msg);
    }
    // Arrow keys move the selected items when no box is being typed in (internal forms included, as in 24.3).
    if !busy && ctx.memory(|m| m.focused().is_none()) {
        let (mut dx, mut dy, mut shift) = (0, 0, false);
        ctx.input(|i| {
            shift = i.modifiers.shift;
            if i.key_pressed(egui::Key::ArrowUp) {
                dy = -1;
            }
            if i.key_pressed(egui::Key::ArrowDown) {
                dy = 1;
            }
            if i.key_pressed(egui::Key::ArrowLeft) {
                dx = -1;
            }
            if i.key_pressed(egui::Key::ArrowRight) {
                dx = 1;
            }
        });
        if dx != 0 || dy != 0 {
            w.e.arrow(dx, dy, shift);
        }
    }
    out
}

fn side_panel(ui: &mut egui::Ui, w: &mut EditWin, s: &mut Session, msg: &mut Option<String>, internal: bool, out: &mut Option<Closed>) {
    let e = &mut w.e;
    if internal {
        ui.label(egui::RichText::new("This is an internal claim form. Copy it to the custom list to make changes.").color(Color32::DARK_RED));
    }
    egui::Grid::new("cfe_props").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label("Description");
        ui.add_enabled(!internal, TextEdit::singleline(&mut e.description).desired_width(160.0));
        ui.end_row();
        ui.label("Width");
        let r = ui.add_enabled(!internal, TextEdit::singleline(&mut e.form_width).desired_width(60.0));
        if r.lost_focus() {
            e.form_size_validated();
        }
        ui.end_row();
        ui.label("Height");
        let r = ui.add_enabled(!internal, TextEdit::singleline(&mut e.form_height).desired_width(60.0));
        if r.lost_focus() {
            e.form_size_validated();
        }
        ui.end_row();
        ui.label("Offset X");
        ui.add_enabled(!internal, TextEdit::singleline(&mut e.offset_x).desired_width(60.0));
        ui.end_row();
        ui.label("Offset Y");
        ui.add_enabled(!internal, TextEdit::singleline(&mut e.offset_y).desired_width(60.0));
        ui.end_row();
    });
    ui.add_enabled(!internal, egui::Checkbox::new(&mut e.is_hidden, "Hidden"));
    ui.add_enabled(!internal, egui::Checkbox::new(&mut e.print_images, "Print Images"));
    ui.horizontal(|ui| {
        ui.label("Font");
        let mut name = e.def.form.font_name.clone();
        ui.add_enabled_ui(!internal, |ui| {
            egui::ComboBox::from_id_salt("cfe_font").width(120.0).selected_text(&name).show_ui(ui, |ui| {
                for f in &w.fonts {
                    ui.selectable_value(&mut name, f.clone(), f);
                }
            });
        });
        let r = ui.add_enabled(!internal, TextEdit::singleline(&mut w.font_size).desired_width(36.0));
        let size = w.font_size.trim().parse::<f32>().ok().filter(|v| *v > 0.0);
        if name != e.def.form.font_name || (r.lost_focus() && size.is_some()) {
            e.set_font(&name, size.unwrap_or(e.def.form.font_size));
        }
    });
    ui.separator();
    ui.label("Items");
    let texts = e.list_texts();
    let mut open_item = false;
    egui::ScrollArea::vertical().id_salt("cfe_list").max_height(260.0).show(ui, |ui| {
        ui.set_width(236.0);
        for (i, t) in texts.iter().enumerate() {
            let r = ui.selectable_label(e.selected.contains(&i), if t.is_empty() { " " } else { t.as_str() });
            if r.clicked() {
                let m = ui.input(|i| i.modifiers);
                let mut sel = e.selected.clone();
                if m.command || m.ctrl {
                    if let Some(p) = sel.iter().position(|x| *x == i) {
                        sel.remove(p);
                    } else {
                        sel.push(i);
                    }
                } else if m.shift && !sel.is_empty() {
                    let a = sel[0].min(i);
                    let b = sel[0].max(i);
                    sel = (a..=b).collect();
                } else {
                    sel = vec![i];
                }
                e.select(sel);
            }
            if r.double_clicked() {
                e.select(vec![i]);
                open_item = true;
            }
        }
    });
    if open_item {
        w.item = w.e.item_open();
    }
    let e = &mut w.e;
    egui::Grid::new("cfe_xywh").num_columns(4).spacing([4.0, 4.0]).show(ui, |ui| {
        let mut boxed = |ui: &mut egui::Ui, label: &str, which: usize| {
            ui.label(label);
            let text = match which {
                0 => &mut e.x_text,
                1 => &mut e.y_text,
                2 => &mut e.w_text,
                _ => &mut e.h_text,
            };
            let r = ui.add_enabled(!internal, TextEdit::singleline(text).desired_width(60.0));
            if r.lost_focus() {
                let t = text.clone();
                e.set_box(which, &t);
            }
        };
        boxed(ui, "X", 0);
        boxed(ui, "Y", 1);
        ui.end_row();
        boxed(ui, "W", 2);
        boxed(ui, "H", 3);
        ui.end_row();
    });
    ui.horizontal(|ui| {
        if ui.add_enabled(!internal, egui::Button::new("Add").min_size(vec2(70.0, 26.0))).clicked() {
            w.item = Some(w.e.item_add());
        }
        ui.add_enabled(false, egui::Button::new("Print").min_size(vec2(70.0, 26.0))).on_disabled_hover_text("Printing a test page is not built yet in this program.");
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if !internal && ui.add(egui::Button::new("Save").min_size(vec2(80.0, 26.0))).clicked() {
            match s.claim_form_edit_save(&mut w.e) {
                Ok(()) => *out = Some(Closed::Saved),
                Err(er) => *msg = Some(er.0),
            }
        }
        if ui.add(egui::Button::new(if internal { "Close" } else { "Cancel" }).min_size(vec2(80.0, 26.0))).clicked() {
            *out = Some(Closed::Cancelled);
        }
    });
}

fn canvas(ui: &mut egui::Ui, w: &mut EditWin, s: &mut Session, internal: bool) {
    let today = chrono::Local::now().date_naive();
    let (fw, fh) = (w.e.def.form.width as f32, w.e.def.form.height as f32);
    // Pictures, loaded once.
    let names: Vec<String> = w.e.def.items.iter().filter(|i| !i.image_file_name.is_empty()).map(|i| i.image_file_name.clone()).collect();
    if names.iter().any(|n| !w.pictures.contains_key(n)) {
        let load = s.claim_form_background();
        for it in w.e.def.items.iter().filter(|i| !i.image_file_name.is_empty()) {
            if !w.pictures.contains_key(&it.image_file_name) {
                let t = load(it).map(|img| texture(ui.ctx(), &it.image_file_name, &img));
                w.pictures.insert(it.image_file_name.clone(), t);
            }
        }
    }
    egui::ScrollArea::both().id_salt("cfe_canvas").max_width(900.0).max_height(760.0).show(ui, |ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(fw, fh), egui::Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, Color32::WHITE);
        let o = rect.min;
        let at = |x: f32, y: f32| Pos2::new(o.x + x, o.y + y);
        let e = &w.e;
        let shown = e.display_strings(today);
        for (i, it) in e.def.items.iter().enumerate() {
            if it.image_file_name.is_empty() {
                continue;
            }
            match w.pictures.get(&it.image_file_name).cloned().flatten() {
                None => {
                    p.text(at(0.0, 0.0), egui::Align2::LEFT_TOP, "IMAGE FILE NOT FOUND", egui::FontId::proportional(16.0), Color32::DARK_RED);
                }
                Some(t) => {
                    let ext = std::path::Path::new(&it.image_file_name).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                    let size = if ext == "gif" { vec2(it.width, it.height) } else { t.resolution_vec2() };
                    p.image(t.id(), Rect::from_min_size(at(it.x_pos, it.y_pos), size), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
            }
            let _ = i;
        }
        let font = egui::FontId::proportional(e.def.form.font_size * 96.0 / 72.0);
        for (i, it) in e.def.items.iter().enumerate() {
            if !it.image_file_name.is_empty() {
                continue;
            }
            let color = if e.selected.contains(&i) { Color32::RED } else { Color32::BLUE };
            let mut xr = it.x_pos;
            let mut xt = xr;
            if is_right_aligned(&shown[i]) {
                xr -= it.width;
                xt -= measure(&e.def.form.font_name, e.def.form.font_size, &shown[i]).0;
            }
            p.rect_stroke(Rect::from_min_size(at(xr, it.y_pos), vec2(it.width, it.height)), 0.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
            p.text(at(xt, it.y_pos), egui::Align2::LEFT_TOP, &shown[i], font.clone(), color);
        }
        if internal {
            return;
        }
        let (fname, fsize) = (w.e.def.form.font_name.clone(), w.e.def.form.font_size);
        if resp.drag_started() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
                w.e.mouse_down(pos.x - o.x, pos.y - o.y, ctrl, today, &|t| measure(&fname, fsize, t));
            }
        }
        if resp.dragged() {
            if let (Some(start), Some(pos)) = (ui.input(|i| i.pointer.press_origin()), resp.interact_pointer_pos()) {
                w.e.drag(pos.x - start.x, pos.y - start.y);
            }
        }
    });
}

fn show_item(ctx: &egui::Context, w: &mut EditWin, s: &mut Session, msg: &mut Option<String>) {
    let Some(ie) = &mut w.item else { return };
    let mut done = None;
    let mut open = true;
    let mut cancel = false;
    egui::Window::new("Claim Form Item").id(egui::Id::unique("cfe_item")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        egui::Grid::new("cfe_item_g").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
            ui.label("Image File Name");
            ui.add(TextEdit::singleline(&mut ie.image_file_name).desired_width(240.0));
            ui.end_row();
            ui.label("Format String");
            ui.add(TextEdit::singleline(&mut ie.format_string).desired_width(240.0));
            ui.end_row();
        });
        ui.label("Field Name (double click to pick)");
        egui::ScrollArea::vertical().id_salt("cfe_fields").max_height(360.0).show(ui, |ui| {
            ui.set_width(340.0);
            for (i, n) in FIELD_NAMES.iter().enumerate() {
                let r = ui.selectable_label(ie.field == Some(i), *n);
                if r.clicked() {
                    ie.field = Some(i);
                }
                if r.double_clicked() {
                    ie.field = Some(i);
                    done = Some(true);
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked() {
                done = Some(false);
            }
            ui.add_space(60.0);
            if ui.add(egui::Button::new("Save").min_size(vec2(80.0, 26.0))).clicked() {
                done = Some(true);
            }
            if ui.add(egui::Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked() {
                cancel = true;
            }
        });
    });
    if !open || cancel {
        w.item = None;
    }
    let Some(save) = done else { return };
    let Some(ie) = w.item.take() else { return };
    if save {
        if let Err(e) = s.claim_form_item_save(&mut w.e, &ie) {
            *msg = Some(e.0);
        }
    } else if !ie.is_new {
        s.claim_form_item_delete(&mut w.e, &ie);
    }
}
