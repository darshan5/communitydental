//! Laid-out pages drawn into a picture (for the images 24.3 saves from what it draws on screen, such as the perio
//! chart's Save to Images): fills, lines, boxes, pictures and text (the fonts' outlines, spaced as GDI+ spaces them),
//! anti-aliased.
use crate::sheets_fill::measure;
use crate::sheets_print::{Op, Page, Rgb};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

fn paint(c: Rgb) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], 255);
    p.anti_alias = true;
    p
}

struct Outline<'a>(&'a mut PathBuilder, f32, f32, f32);

impl ttf_parser::OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(self.1 + x * self.3, self.2 - y * self.3);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(self.1 + x * self.3, self.2 - y * self.3);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(self.1 + x1 * self.3, self.2 - y1 * self.3, self.1 + x * self.3, self.2 - y * self.3);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(self.1 + x1 * self.3, self.2 - y1 * self.3, self.1 + x2 * self.3, self.2 - y2 * self.3, self.1 + x * self.3, self.2 - y * self.3);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// The page drawn on white, `scale` pixels per point, `width` by `height` pixels.
pub fn render(page: &Page, scale: f32, width: u32, height: u32) -> image::RgbaImage {
    let mut pm = Pixmap::new(width.max(1), height.max(1)).expect("picture size");
    pm.fill(tiny_skia::Color::WHITE);
    let tf = Transform::from_scale(scale, scale);
    for op in &page.ops {
        match op {
            Op::Fill { x, y, w, h, color, .. } => {
                if let Some(r) = Rect::from_xywh(*x, *y, *w, *h) {
                    pm.fill_rect(r, &paint(*color), tf, None);
                }
            }
            Op::Line { x1, y1, x2, y2, width, color } => {
                let mut pb = PathBuilder::new();
                pb.move_to(*x1, *y1);
                pb.line_to(*x2, *y2);
                if let Some(path) = pb.finish() {
                    pm.stroke_path(&path, &paint(*color), &Stroke { width: *width, ..Default::default() }, tf, None);
                }
            }
            Op::Rect { x, y, w, h, width, color } => {
                if let Some(r) = Rect::from_xywh(*x, *y, *w, *h) {
                    let path = PathBuilder::from_rect(r);
                    pm.stroke_path(&path, &paint(*color), &Stroke { width: *width, ..Default::default() }, tf, None);
                }
            }
            Op::Image { x, y, w, h, image } => {
                let (iw, ih) = image.dimensions();
                let Some(mut src) = Pixmap::new(iw.max(1), ih.max(1)) else { continue };
                for (i, px) in image.pixels().enumerate() {
                    let a = px[3] as u16;
                    let pre = |c: u8| ((c as u16 * a + 127) / 255) as u8;
                    src.pixels_mut()[i] = tiny_skia::PremultipliedColorU8::from_rgba(pre(px[0]), pre(px[1]), pre(px[2]), px[3]).unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT);
                }
                let t = tf.pre_translate(*x, *y).pre_scale(w / iw as f32, h / ih as f32);
                pm.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, t, None);
            }
            Op::Strokes { strokes, width, color, .. } => {
                for s in strokes {
                    if s.len() < 2 {
                        continue;
                    }
                    let mut pb = PathBuilder::new();
                    pb.move_to(s[0].0, s[0].1);
                    for pt in &s[1..] {
                        pb.line_to(pt.0, pt.1);
                    }
                    if let Some(path) = pb.finish() {
                        pm.stroke_path(&path, &paint(*color), &Stroke { width: *width, ..Default::default() }, tf, None);
                    }
                }
            }
            Op::Text(t) => {
                let Some((data, index, sim)) = measure::face_for(&t.font, t.bold) else { continue };
                let Ok(face) = ttf_parser::Face::parse(data, index) else { continue };
                let em = t.size / face.units_per_em() as f32;
                let adv = t.advances.clone().unwrap_or_else(|| measure::gdi_advances(&t.text, &t.font, t.size, t.bold));
                let mut pb = PathBuilder::new();
                let mut x = t.x;
                for (i, ch) in t.text.chars().enumerate() {
                    if let Some(g) = face.glyph_index(ch) {
                        face.outline_glyph(g, &mut Outline(&mut pb, x, t.y, em));
                    }
                    x += adv.get(i).copied().unwrap_or(0.0);
                }
                if let Some(path) = pb.finish() {
                    let mask = t.clip.and_then(|[cx, cy, cw, ch]| {
                        let mut m = tiny_skia::Mask::new(width.max(1), height.max(1))?;
                        let r = Rect::from_xywh(cx, cy, cw, ch)?;
                        m.fill_path(&PathBuilder::from_rect(r), FillRule::Winding, false, tf);
                        Some(m)
                    });
                    pm.fill_path(&path, &paint(t.color), FillRule::Winding, tf, mask.as_ref());
                    if sim {
                        // A bold the font has no face for: GDI smears the regular glyphs one pixel to the right.
                        pm.fill_path(&path, &paint(t.color), FillRule::Winding, tf.pre_translate(1.0 / scale, 0.0), mask.as_ref());
                    }
                }
            }
        }
    }
    let mut out = image::RgbaImage::new(pm.width(), pm.height());
    for (i, px) in pm.pixels().iter().enumerate() {
        let c = px.demultiply();
        out.as_mut()[i * 4..i * 4 + 4].copy_from_slice(&[c.red(), c.green(), c.blue(), 255]);
    }
    out
}
