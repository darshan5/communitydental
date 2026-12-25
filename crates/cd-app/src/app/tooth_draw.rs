//! The graphical tooth chart, drawn as 24.3's OpenGL chart draws it: its tooth models (from its source) in an
//! orthographic front view of both arches, facial and occlusal, lit with its light and materials, and painted from
//! the chart state (cd_core::tooth_chart). Triangles are sorted back to front and filled as one mesh.
use std::collections::HashMap;

use cd_core::tooth_chart::{from_ordinal, is_maxillary, is_primary, is_right, perm_to_pri, pri_to_perm, Group, ToothChartState, ToothState};
use eframe::egui::{self, epaint, Color32, Pos2, Rect, Sense, Stroke, Vec2};

use cd_core::tooth_render::{models, place_facial, place_occlusal, rct_lines, rgba, rot, shade, trans_x, Model, Place};

pub fn color32(argb: i32) -> Color32 {
    let c = rgba(argb);
    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

/// One triangle to fill: screen points with colors, and its depth (nearer is larger).
struct Tri {
    p: [(Pos2, Color32); 3],
    z: f32,
}

/// What a frame of the chart needs: the mesh, then lines, points and text on top.
pub struct ChartPicture {
    mesh: epaint::Mesh,
    lines: Vec<(Vec<Pos2>, Stroke)>,
    points: Vec<(Pos2, f32, Color32)>,
    numbers: Vec<(Rect, String, Color32, Option<Color32>)>,
    background: Color32,
    /// The size it was drawn for.
    size: Vec2,
}

/// The view: the chart's 130 by 97.34 mm, kept whole in the rectangle given.
struct View {
    rect: Rect,
    w: f32,
    h: f32,
}

impl View {
    fn new(rect: Rect) -> View {
        let (mut w, mut h) = (130.0f32, 97.34f32);
        if rect.width() / rect.height() > w / h {
            w = h * rect.width() / rect.height();
        } else {
            h = w * rect.height() / rect.width();
        }
        View { rect, w, h }
    }
    fn pos(&self, p: [f32; 3]) -> Pos2 {
        Pos2::new(self.rect.left() + (p[0] + self.w / 2.0) / self.w * self.rect.width(), self.rect.top() + (self.h / 2.0 - p[1]) / self.h * self.rect.height())
    }
    fn scale(&self) -> f32 {
        self.rect.width() / self.w
    }
    fn mm(&self, p: Pos2) -> (f32, f32) {
        ((p.x - self.rect.left()) / self.rect.width() * self.w - self.w / 2.0, self.h / 2.0 - (p.y - self.rect.top()) / self.rect.height() * self.h)
    }
}

fn add_model(tris: &mut Vec<Tri>, view: &View, model: &Model, place: &Place, color_of: &dyn Fn(Group) -> Option<([f32; 3], f32)>) {
    for (g, faces) in &model.groups {
        let Some((mat, spec)) = color_of(*g) else { continue };
        for f in faces {
            if f.len() < 3 {
                continue;
            }
            let pts: Vec<([f32; 3], Color32)> = f
                .iter()
                .map(|&(vi, ni)| {
                    let p = place.point(model.verts.get(vi).copied().unwrap_or_default());
                    let n = place.normal(model.norms.get(ni).copied().unwrap_or([0.0, 0.0, 1.0]));
                    let c = shade(n, mat, spec);
                    (p, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8))
                })
                .collect();
            for k in 1..pts.len() - 1 {
                let tri = [pts[0], pts[k], pts[k + 1]];
                let z = (tri[0].0[2] + tri[1].0[2] + tri[2].0[2]) / 3.0;
                tris.push(Tri { p: tri.map(|(p, c)| (view.pos(p), c)), z });
            }
        }
    }
}

/// Builds the picture for a chart state at a size (ToothChartOpenGL.DrawScene).
pub fn picture(st: &ToothChartState, selected: &[String], rect: Rect, ctx: &egui::Context) -> ChartPicture {
    let view = View::new(rect);
    let models = models();
    let mut tris: Vec<Tri> = vec![];
    let mut lines: Vec<(Vec<Pos2>, Stroke)> = vec![];
    let mut points: Vec<(Pos2, f32, Color32)> = vec![];
    let px = view.scale() / 3.0;
    for i in 1..=52 {
        let id = from_ordinal(i);
        let Some(t) = st.teeth.get(&id) else { continue };
        let Some(model) = models.get(&id) else { continue };
        let unerupted = t.shift_o < -10.0;
        let color_of = |g: Group| -> Option<([f32; 3], f32)> {
            if matches!(g, Group::Buildup | Group::None) {
                return None;
            }
            let (c, vis) = t.group(g);
            if !vis {
                return None;
            }
            let mut m = rgba(c);
            if unerupted {
                m = m.map(|x| x / 2.0);
            }
            Some(([m[0], m[1], m[2]], if g == Group::Cementum { 0.1 } else { 1.0 }))
        };
        // Facial view.
        let pf = place_facial(t);
        if t.visible || (t.is_crown && t.is_implant) || t.is_pontic {
            add_model(&mut tris, &view, model, &pf, &color_of);
        }
        if let Some(cx) = t.big_x {
            let s = Stroke::new((2.0 * px).max(1.0), color32(cx));
            let (top, bottom) = if is_maxillary(&id) { (12.0, -6.0) } else { (6.0, -12.0) };
            let p = |x: f32, y: f32| view.pos(pf.point([x, y, 6.0]));
            lines.push((vec![p(-2.0, top), p(2.0, bottom)], s));
            lines.push((vec![p(2.0, top), p(-2.0, bottom)], s));
        }
        if t.visible && t.is_rct {
            let c = color32(t.color_rct);
            for l in rct_lines(&id) {
                let pts: Vec<Pos2> = l.iter().map(|v| view.pos(pf.point(*v))).collect();
                lines.push((pts.clone(), Stroke::new((2.2 * px).max(1.0), c)));
                for p in pts.iter().skip(1).take(pts.len().saturating_sub(2)) {
                    points.push((*p, (0.9 * px).max(0.8), c));
                }
            }
        }
        let (bu_color, bu_vis) = t.group(Group::Buildup);
        if t.visible && bu_vis {
            let flat = rgba(bu_color);
            let c = Color32::from_rgb((flat[0] * 255.0) as u8, (flat[1] * 255.0) as u8, (flat[2] * 255.0) as u8);
            for (g, faces) in &model.groups {
                if *g != Group::Buildup {
                    continue;
                }
                for f in faces {
                    let pts: Vec<Pos2> = f.iter().map(|&(vi, _)| view.pos(pf.point(model.verts[vi]))).collect();
                    for k in 1..pts.len().saturating_sub(1) {
                        tris.push(Tri { p: [(pts[0], c), (pts[k], c), (pts[k + 1], c)], z: 1000.0 });
                    }
                }
            }
        }
        if t.is_implant {
            let place = if is_maxillary(&id) { pf.then([0.0; 3], &rot(180.0, 2)) } else { pf };
            if let Some(imp) = models.get("implant") {
                let ci = rgba(t.color_implant);
                add_model(&mut tris, &view, imp, &place, &|_| Some(([ci[0], ci[1], ci[2]], 1.0)));
            }
        }
        // Occlusal view.
        let po = place_occlusal(t);
        let pri = perm_to_pri(&id);
        let covered = !is_primary(&id) && !pri.is_empty() && st.teeth.get(&pri).is_some_and(|p| p.visible);
        if !covered && (t.visible || (t.is_crown && t.is_implant)) {
            add_model(&mut tris, &view, model, &po, &color_of);
        }
        if t.visible && t.is_sealant {
            let c = color32(t.color_sealant);
            let line: Vec<[f32; 3]> = if is_maxillary(&id) {
                vec![[1.5, -4.0, 1.5], [0.75, -4.0, 2.25], [-0.75, -4.0, 2.25], [-1.5, -4.0, 1.5], [-1.5, -4.0, 0.75], [1.5, -4.0, -0.75], [1.5, -4.0, -1.5], [0.75, -4.0, -2.25], [-0.75, -4.0, -2.25], [-1.5, -4.0, -1.5]]
            } else {
                vec![[-1.5, 4.0, 1.5], [-0.75, 4.0, 2.25], [0.75, 4.0, 2.25], [1.5, 4.0, 1.5], [1.5, 4.0, 0.75], [-1.5, 4.0, -0.75], [-1.5, 4.0, -1.5], [-0.75, 4.0, -2.25], [0.75, 4.0, -2.25], [1.5, 4.0, -1.5]]
            };
            let pts: Vec<Pos2> = line.iter().map(|v| view.pos(po.point(*v))).collect();
            lines.push((pts.clone(), Stroke::new((2.0 * px).max(1.0), c)));
            for p in pts.iter().skip(1).take(pts.len().saturating_sub(2)) {
                points.push((*p, (0.85 * px).max(0.8), c));
            }
        }
    }
    // Back to front (the depth buffer's job in OpenGL).
    tris.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal));
    let mut mesh = epaint::Mesh::default();
    for t in &tris {
        let base = mesh.vertices.len() as u32;
        for (p, c) in t.p {
            mesh.vertices.push(epaint::Vertex { pos: p, uv: epaint::WHITE_UV, color: c });
        }
        mesh.indices.extend([base, base + 1, base + 2]);
    }
    // Watches (DrawWatches): the W above or below the numbers.
    let mut watch: HashMap<String, &ToothState> = HashMap::new();
    for t in st.teeth.values().filter(|t| t.watch.is_some() && !is_primary(&t.id)) {
        watch.insert(t.id.clone(), t);
    }
    for t in st.teeth.values().filter(|t| t.watch.is_some() && is_primary(&t.id) && t.visible) {
        watch.insert(pri_to_perm(&t.id), t);
    }
    let to_mm = 1.0 / view.scale();
    for t in watch.values() {
        let x = if is_right(&t.id) { trans_x(&t.id) + t.shift_m } else { trans_x(&t.id) - t.shift_m };
        let dy = if is_maxillary(&t.id) { 150.0 * to_mm } else { -140.0 * to_mm };
        let w: Vec<Pos2> = [[0.0, 0.0], [0.8, -2.65], [1.6, 0.0], [2.4, -2.65], [3.2, 0.0]].iter().map(|p| view.pos([x + p[0] - 6.0 * to_mm, p[1] + dy, 0.0])).collect();
        lines.push((w.clone(), Stroke::new((3.0 * px).max(1.0), Color32::WHITE)));
        lines.push((w, Stroke::new((0.6 * px).max(1.0), color32(t.watch.unwrap_or(0)))));
    }
    // The line between the arches, and the numbers (DrawNumbersAndLines).
    lines.push((vec![view.pos([-65.0, 0.0, 0.0]), view.pos([65.0, 0.0, 0.0])], Stroke::new(1.0, color32(st.color_text))));
    let font = egui::FontId::proportional((view.scale() * 2.6).clamp(7.0, 13.0));
    let mut numbers = vec![];
    for i in 1..=52 {
        let id = from_ordinal(i);
        let Some(t) = st.teeth.get(&id) else { continue };
        if t.hide_number {
            continue;
        }
        if is_primary(&id) && !st.teeth.get(&pri_to_perm(&id)).is_some_and(|p| p.show_primary_letter) {
            continue;
        }
        let text = cd_core::tooth_chart::display_graphic(&id, st.nomenclature);
        let galley = ctx.fonts_mut(|f| f.layout_no_wrap(text.clone(), font.clone(), Color32::WHITE));
        let (wmm, hmm) = (galley.size().x * to_mm, galley.size().y * to_mm);
        // ToothChartData.GetNumberRecMm.
        let mut y = 0.0;
        if is_maxillary(&id) {
            y += if is_primary(&id) { 4.9 } else { 0.8 };
        } else {
            y -= hmm + if is_primary(&id) { 4.9 } else { 0.8 };
        }
        let mut x = trans_x(&id) - wmm / 2.0;
        x += if is_right(&id) { t.shift_m } else { -t.shift_m };
        let r = Rect::from_two_pos(view.pos([x, y + hmm, 0.0]), view.pos([x + wmm, y, 0.0]));
        let sel = selected.contains(&id);
        let (fg, bg) = if sel { (color32(st.color_text_highlight), Some(color32(st.color_back_highlight))) } else { (color32(st.color_text), None) };
        numbers.push((r, text, fg, bg));
    }
    for (c, pts) in &st.drawings {
        // ToothChartData.PointDrawingPixToMm at the original size.
        let p: Vec<Pos2> = pts.iter().map(|(x, y)| view.pos([x * 130.0 / 410.0 - 65.0, 97.34 / 2.0 - y * 97.34 / 307.0, 0.0])).collect();
        lines.push((p, Stroke::new((2.0 * px).max(1.0), color32(*c))));
    }
    ChartPicture { mesh, lines, points, numbers, background: color32(st.color_background), size: rect.size() }
}

/// Draws the chart in `rect` (rebuilding the picture when the state or size changed) and returns the tooth clicked.
pub fn show(ui: &mut egui::Ui, st: &ToothChartState, selected: &[String], cache: &mut Option<(u64, ChartPicture)>, key: u64, size: Vec2) -> Option<String> {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let rebuild = match cache {
        Some((k, p)) => *k != key || p.size != rect.size(),
        None => true,
    };
    if rebuild {
        let origin = Rect::from_min_size(Pos2::ZERO, rect.size());
        *cache = Some((key, picture(st, selected, origin, ui.ctx())));
    }
    let pic = &cache.as_ref().unwrap().1;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, pic.background);
    let off = rect.min.to_vec2();
    let mut mesh = pic.mesh.clone();
    mesh.translate(off);
    painter.add(egui::Shape::mesh(mesh));
    for (pts, s) in &pic.lines {
        painter.add(egui::Shape::line(pts.iter().map(|p| *p + off).collect(), *s));
    }
    for (p, r, c) in &pic.points {
        painter.circle_filled(*p + off, *r, *c);
    }
    for (r, text, fg, bg) in &pic.numbers {
        let r = r.translate(off);
        if let Some(bg) = bg {
            painter.rect_filled(r, 0.0, *bg);
        }
        painter.text(r.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional((r.height() * 0.8).clamp(7.0, 13.0)), *fg);
    }
    // A click picks the nearest tooth in its arch (the primary tooth where it shows).
    let pos = resp.interact_pointer_pos().filter(|_| resp.clicked())?;
    let view = View::new(rect);
    let (x, y) = view.mm(pos);
    let ids: Vec<i32> = if y >= 0.0 { (1..=16).collect() } else { (17..=32).collect() };
    let best = ids.into_iter().min_by(|a, b| (trans_x(&a.to_string()) - x).abs().partial_cmp(&(trans_x(&b.to_string()) - x).abs()).unwrap())?;
    let perm = best.to_string();
    let pri = perm_to_pri(&perm);
    if !pri.is_empty() && st.teeth.get(&pri).is_some_and(|p| p.visible) {
        return Some(pri);
    }
    Some(perm)
}

/// Renders a picture into RGBA pixels without a GPU (for looking at the chart in tests).
#[cfg(test)]
pub fn rasterize(pic: &ChartPicture) -> image::RgbaImage {
    let (w, h) = (pic.size.x as u32, pic.size.y as u32);
    let bg = pic.background;
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([bg.r(), bg.g(), bg.b(), 255]));
    let idx = &pic.mesh.indices;
    let vs = &pic.mesh.vertices;
    for t in idx.chunks(3) {
        let (a, b, c) = (vs[t[0] as usize], vs[t[1] as usize], vs[t[2] as usize]);
        let minx = a.pos.x.min(b.pos.x).min(c.pos.x).floor().max(0.0) as i32;
        let maxx = a.pos.x.max(b.pos.x).max(c.pos.x).ceil().min(w as f32 - 1.0) as i32;
        let miny = a.pos.y.min(b.pos.y).min(c.pos.y).floor().max(0.0) as i32;
        let maxy = a.pos.y.max(b.pos.y).max(c.pos.y).ceil().min(h as f32 - 1.0) as i32;
        let area = (b.pos.x - a.pos.x) * (c.pos.y - a.pos.y) - (c.pos.x - a.pos.x) * (b.pos.y - a.pos.y);
        if area.abs() < 1e-6 {
            continue;
        }
        for y in miny..=maxy {
            for x in minx..=maxx {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((b.pos.x - px) * (c.pos.y - py) - (c.pos.x - px) * (b.pos.y - py)) / area;
                let w1 = ((c.pos.x - px) * (a.pos.y - py) - (a.pos.x - px) * (c.pos.y - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let mix = |f: fn(Color32) -> u8| (w0 * f(a.color) as f32 + w1 * f(b.color) as f32 + w2 * f(c.color) as f32) as u8;
                img.put_pixel(x as u32, y as u32, image::Rgba([mix(|c| c.r()), mix(|c| c.g()), mix(|c| c.b()), 255]));
            }
        }
    }
    let mut dot = |x: f32, y: f32, r: f32, c: Color32| {
        let r = r.max(0.6);
        for yy in (y - r).floor() as i32..=(y + r).ceil() as i32 {
            for xx in (x - r).floor() as i32..=(x + r).ceil() as i32 {
                if xx >= 0 && yy >= 0 && (xx as u32) < w && (yy as u32) < h && ((xx as f32 - x).powi(2) + (yy as f32 - y).powi(2)) <= r * r {
                    img.put_pixel(xx as u32, yy as u32, image::Rgba([c.r(), c.g(), c.b(), 255]));
                }
            }
        }
    };
    for (pts, s) in &pic.lines {
        for seg in pts.windows(2) {
            let n = ((seg[1] - seg[0]).length() * 2.0).ceil().max(1.0) as i32;
            for k in 0..=n {
                let p = seg[0] + (seg[1] - seg[0]) * (k as f32 / n as f32);
                dot(p.x, p.y, s.width / 2.0, s.color);
            }
        }
    }
    for (p, r, c) in &pic.points {
        dot(p.x, p.y, *r, *c);
    }
    for (r, _, _, bg) in &pic.numbers {
        let c = bg.unwrap_or(Color32::from_gray(60));
        for x in [r.left(), r.right()] {
            for y in r.top() as i32..r.bottom() as i32 {
                dot(x, y as f32, 0.5, c);
            }
        }
    }
    img
}
