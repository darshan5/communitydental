//! The look of the program, and the grid that every module uses.
use cd_core::grid::Grid;
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};

pub const ACCENT: Color32 = Color32::from_rgb(37, 99, 235);
pub const PANEL: Color32 = Color32::from_rgb(246, 248, 251);
pub const BORDER: Color32 = Color32::from_rgb(222, 226, 233);

/// A light, quiet style: more space, rounded corners, one accent color.
pub fn apply_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        style.spacing.interact_size.y = 26.0;
        let v = &mut style.visuals;
        v.panel_fill = PANEL;
        v.window_fill = Color32::WHITE;
        v.extreme_bg_color = Color32::WHITE;
        v.faint_bg_color = Color32::from_rgb(243, 246, 250);
        v.selection.bg_fill = Color32::from_rgb(214, 228, 255);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.hyperlink_color = ACCENT;
        v.window_corner_radius = CornerRadius::same(8);
        v.window_stroke = Stroke::new(1.0, BORDER);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
            w.corner_radius = CornerRadius::same(6);
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(235, 239, 245);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(222, 230, 242);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(205, 218, 238);
    });
}

pub fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

#[derive(Default)]
pub struct GridResponse {
    pub clicked: Option<usize>,
    pub double_clicked: Option<usize>,
    /// The column the double click was in.
    pub double_clicked_col: Option<usize>,
}

/// Draws a grid in a white card with its title. The last column takes the width that is left.
pub fn grid(ui: &mut egui::Ui, id: &str, g: &Grid, selected: Option<usize>) -> GridResponse {
    grid_with(ui, id, g, |i| selected == Some(i))
}

/// As [`grid`], with any number of rows selected.
/// `grid_with` in a window with more below the grid: the grid fills the space it is given, so it gets the height left
/// after `below` (the rows under it), at most `max`. Without the room a self-sizing window grows every frame.
pub fn grid_with_room(ui: &mut egui::Ui, id: &str, g: &Grid, below: f32, max: f32, is_selected: impl Fn(usize) -> bool) -> GridResponse {
    let h = (ui.available_height() - below).clamp(120.0, max.max(120.0));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    grid_with(&mut child, id, g, is_selected)
}

pub fn grid_with(ui: &mut egui::Ui, id: &str, g: &Grid, is_selected: impl Fn(usize) -> bool) -> GridResponse {
    let mut out = GridResponse::default();
    let size = ui.available_size();
    egui::Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, BORDER)).corner_radius(8).inner_margin(6).show(ui, |ui| {
        ui.set_min_size(size - Vec2::splat(14.0));
        ui.set_max_size(size - Vec2::splat(14.0));
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        if !g.title.is_empty() {
            ui.label(RichText::new(&g.title).strong().size(14.0));
        }
        if g.columns.is_empty() {
            ui.weak("None");
            return;
        }
        ui.push_id(id, |ui| {
            let total = ui.available_width();
            let full_width: f32 = g.columns.iter().map(|c| c.width).sum::<f32>() + ui.spacing().item_spacing.x * g.columns.len() as f32;
            let fixed: f32 = g.columns[..g.columns.len() - 1].iter().map(|c| c.width).sum();
            let spacing = ui.spacing().item_spacing.x * (g.columns.len() as f32) + ui.spacing().scroll.allocated_width();
            let last = (total - fixed - spacing).max(g.columns.last().map_or(60.0, |c| c.width.min(80.0)));
            let _ = full_width;
            // Columns wider than the grid are narrowed in proportion, so that none is hidden.
            let room = total - spacing;
            let wanted: f32 = g.columns.iter().map(|c| c.width).sum();
            let widths: Vec<f32> = if wanted > room && room > 0.0 {
                g.columns.iter().map(|c| c.width * room / wanted).collect()
            } else {
                g.columns.iter().enumerate().map(|(i, c)| if i + 1 == g.columns.len() { last } else { c.width }).collect()
            };
            let font = egui::TextStyle::Body.resolve(ui.style());
            let heights: Vec<f32> = g
                .rows
                .iter()
                .map(|r| {
                    r.cells.iter().zip(&widths).map(|(c, w)| ui.painter().layout(c.text.clone(), font.clone(), Color32::BLACK, (w - 6.0).max(10.0)).size().y).fold(15.0, f32::max) + 3.0
                })
                .collect();
            let mut table = TableBuilder::new(ui).id_salt(id).striped(false).sense(Sense::click()).cell_layout(Layout::left_to_right(Align::Min)).auto_shrink([false, false]);
            for w in &widths {
                table = table.column(Column::exact(*w).clip(true));
            }
            let show_header = g.columns.iter().any(|c| !c.heading.is_empty());
            let body = |body: egui_extras::TableBody| {
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let i = row.index();
                    let r = &g.rows[i];
                    let sel = is_selected(i);
                    row.set_selected(sel);
                    let mut col_x: Vec<(f32, f32)> = Vec::with_capacity(g.columns.len());
                    for j in 0..g.columns.len() {
                        let cell = r.cells.get(j);
                        row.col(|ui| {
                            let rect = ui.max_rect().expand2(Vec2::new(ui.spacing().item_spacing.x / 2.0, 1.0));
                            col_x.push((rect.left(), rect.right()));
                            if let Some(back) = r.back_color.filter(|_| !sel) {
                                ui.painter().rect_filled(rect, 0.0, rgb(back).gamma_multiply(0.55));
                            }
                            if r.line_below {
                                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, Color32::from_gray(90)));
                            } else {
                                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, Color32::from_gray(238)));
                            }
                            let Some(cell) = cell else { return };
                            let mut text = RichText::new(&cell.text);
                            if cell.bold || r.bold {
                                text = text.strong();
                            }
                            if let Some(c) = cell.color.or(r.text_color) {
                                text = text.color(rgb(c));
                            }
                            if cell.underline {
                                text = text.underline();
                            }
                            ui.add(egui::Label::new(text).wrap().selectable(false));
                        });
                    }
                    let response = row.response();
                    if response.double_clicked() {
                        out.double_clicked = Some(i);
                        if let Some(p) = response.interact_pointer_pos() {
                            out.double_clicked_col = col_x.iter().position(|(l, r)| p.x >= *l && p.x < *r);
                        }
                    } else if response.clicked() {
                        out.clicked = Some(i);
                    }
                });
            };
            if show_header {
                table
                    .header(22.0, |mut h| {
                        for c in &g.columns {
                            h.col(|ui| {
                                ui.label(RichText::new(&c.heading).small().strong().color(Color32::from_gray(90)));
                            });
                        }
                    })
                    .body(body);
            } else {
                table.body(body);
            }
        });
        });
    });
    out
}

/// A screen for a module that is not built yet.
pub fn not_built(ui: &mut egui::Ui, module: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(120.0);
        ui.heading(format!("{module} module"));
        ui.label("Not built yet. It comes in a later version.");
    });
}
