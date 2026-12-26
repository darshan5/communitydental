//! The fill window's combo boxes (painted by panelMain_Paint, picked from CreateFloatingComboOptions' menu) and
//! screen charts (ScreenToothChart: a label over or under each tooth, each tooth's boxes picked from SheetComboBox's
//! menu).
use cd_core::screening::{Chart, CHART_OPTIONS};
use cd_core::sheets_fill::{combo_items, combo_selected, Filled};
use cd_model::{SheetField, SheetFieldType as T};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind};

/// The open menu: the field, and for a screen chart the tooth and its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Menu {
    pub field: usize,
    pub tooth: Option<(usize, usize)>,
    /// Where the menu opens, in sheet pixels (the bottom left of the box clicked).
    pub at: (i32, i32),
}

fn menu_id() -> egui::Id {
    egui::Id::new("sf_combo_menu")
}

pub fn menu(ctx: &egui::Context) -> Option<Menu> {
    ctx.data(|d| d.get_temp::<Option<Menu>>(menu_id())).flatten()
}

pub fn set_menu(ctx: &egui::Context, m: Option<Menu>) {
    ctx.data_mut(|d| d.insert_temp(menu_id(), m));
}

/// A combo box as panelMain_Paint draws it: the input yellow (gray when the sheet can't be edited), the arrow at the
/// right, the selected option in a sans serif sized from the box's height.
pub fn draw_combo(painter: &egui::Painter, r: Rect, f: &SheetField, editable: bool, hover: bool) {
    let back = if hover && editable {
        Color32::from_rgb(240, 210, 100)
    } else if editable {
        Color32::from_rgb(245, 245, 200)
    } else {
        Color32::from_rgb(240, 240, 240)
    };
    painter.rect_filled(r, 0.0, back);
    let a = pos2(r.right(), r.top() + r.height() / 2.0);
    let pen = Stroke::new(1.5, Color32::from_rgb(20, 20, 20));
    painter.line_segment([a + vec2(-13.0, -1.5), a + vec2(-9.5, 1.5)], pen);
    painter.line_segment([a + vec2(-9.5, 1.5), a + vec2(-6.0, -1.5)], pen);
    let size = (f.height as f32 * 0.58 * 96.0 / 72.0).max(6.0);
    let clip = painter.with_clip_rect(r);
    clip.text(r.left_top(), Align2::LEFT_TOP, combo_selected(f), FontId::proportional(size), Color32::BLACK);
}

/// ScreenToothChart drawn at the field: the control's gray, each label in bold, each tooth's boxes white with the
/// selection centered (the defaults "buc", "ling", "d", "m" in light gray).
pub fn draw_chart(painter: &egui::Painter, origin: Pos2, f: &SheetField) {
    let chart = Chart::parse(&f.field_value);
    let area = Rect::from_min_size(origin + vec2(f.x_pos as f32, f.y_pos as f32), vec2(f.width as f32, f.height as f32));
    painter.rect_filled(area, 0.0, Color32::from_rgb(240, 240, 240));
    let clip = painter.with_clip_rect(area.intersect(painter.clip_rect()));
    let at = |x: i32, y: i32| area.min + vec2(x as f32, y as f32);
    for t in &chart.teeth {
        let (x, y, w, h) = t.rect;
        let lr = Rect::from_min_size(at(x, t.label_y), vec2(w as f32, 15.0));
        clip.text(lr.center(), Align2::CENTER_CENTER, &t.label, FontId::proportional(8.25 * 96.0 / 72.0), Color32::BLACK);
        clip.text(lr.center() + vec2(0.5, 0.0), Align2::CENTER_CENTER, &t.label, FontId::proportional(8.25 * 96.0 / 72.0), Color32::BLACK);
        let tr = Rect::from_min_size(at(x, y), vec2(w as f32, h as f32));
        clip.rect_filled(tr, 0.0, Color32::BLACK);
        for (k, bx, by, bw, bh) in t.boxes() {
            let br = Rect::from_min_size(at(bx, by), vec2(bw as f32, bh as f32));
            clip.rect_filled(br, 0.0, Color32::WHITE);
            clip.rect_stroke(br, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
            let v = &t.sel[k];
            let c = if ["buc", "ling", "d", "m", "None"].contains(&v.as_str()) { Color32::LIGHT_GRAY } else { Color32::BLACK };
            clip.text(br.center(), Align2::CENTER_CENTER, v, FontId::proportional(10.0 * 96.0 / 72.0), c);
        }
    }
}

/// The screen chart box under sheet point (x, y): (field, tooth, box, bottom left of the box).
pub fn chart_hit(fields: &[SheetField], x: i32, y: i32) -> Option<Menu> {
    for (i, f) in fields.iter().enumerate() {
        if f.field_type != T::ScreenChart || x < f.x_pos || y < f.y_pos || x > f.x_pos + f.width || y > f.y_pos + f.height {
            continue;
        }
        let chart = Chart::parse(&f.field_value);
        let (cx, cy) = (x - f.x_pos, y - f.y_pos);
        for (ti, t) in chart.teeth.iter().enumerate() {
            for (k, bx, by, bw, bh) in t.boxes() {
                if cx >= bx && cx < bx + bw && cy >= by && cy < by + bh {
                    return Some(Menu { field: i, tooth: Some((ti, k)), at: (f.x_pos + bx, f.y_pos + by + bh) });
                }
            }
        }
        // The chart takes the click even between its teeth.
        return Some(Menu { field: i, tooth: None, at: (x, y) });
    }
    None
}

/// The open menu's items under the box; a pick writes the field. Returns true while the menu is open.
pub fn show_menu(ctx: &egui::Context, origin: Pos2, f: &mut Filled) -> bool {
    let Some(m) = menu(ctx) else { return false };
    let Some(field) = f.fields.get(m.field).cloned() else {
        set_menu(ctx, None);
        return false;
    };
    let items: Vec<String> = match m.tooth {
        Some(_) => CHART_OPTIONS.iter().map(|s| s.to_string()).collect(),
        None if field.field_type == T::ComboBox => combo_items(&field),
        None => {
            set_menu(ctx, None);
            return false;
        }
    };
    let mut pick: Option<String> = None;
    let r = egui::Area::new(egui::Id::new("sf_combo_menu_area")).order(egui::Order::Foreground).fixed_pos(origin + vec2(m.at.0 as f32, m.at.1 as f32)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(60.0);
            for it in &items {
                if ui.add(egui::Button::new(it.as_str()).frame(false)).clicked() {
                    pick = Some(it.clone());
                }
            }
        });
    });
    if let Some(p) = pick {
        match m.tooth {
            Some((t, k)) => {
                let mut chart = Chart::parse(&field.field_value);
                chart.teeth[t].pick(k, &p);
                f.set_chart(m.field, &chart);
            }
            None => f.set_combo(m.field, &p),
        }
        set_menu(ctx, None);
        return false;
    }
    if ctx.input(|i| i.pointer.primary_pressed()) {
        let inside = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| r.response.rect.contains(p));
        if !inside {
            set_menu(ctx, None);
            return false;
        }
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        set_menu(ctx, None);
        return false;
    }
    true
}
