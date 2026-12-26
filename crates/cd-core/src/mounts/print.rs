//! Printing a document or mount from the Images module (ControlImages.ToolBarPrint_Click with ControlImageDisplay's
//! printDocument_PrintPage) and a mount drawn into one picture (MountHelper.GetBitmapOfMount, as sheets' patient image
//! fields draw "MountNum:" values). A document's picture is read as 24.3 loads it: DICOM files through their windowing,
//! other pictures with the brightness/contrast applied.
use super::formal_name;
use crate::dicom;
use crate::images::{apply_document_settings, ImagesView};
use crate::sheets_fill::measure;
use crate::sheets_print::{Doc, Op, Page, Rgb, TextRun};
use crate::{fail, Result, Session};
use cd_model::{Document, Mount, MountItem, Patient, Provider};
use std::sync::Arc;

const SANS: &str = "Microsoft Sans Serif";
/// The page in hundredths of an inch (GDI+'s printer units): Letter with ODprintout's default margins (25 left and
/// right, 40 top and bottom).
const MARGIN_X: i32 = 25;
const MARGIN_Y: i32 = 40;
const MARGIN_W: i32 = 800;
const MARGIN_H: i32 = 1020;
/// Hundredths of an inch to points.
const K: f32 = 0.72;

/// What the Images module has showing when Print is clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrintWhat {
    Doc(i64),
    /// The mount, and the selected item (its index among the mount's items) when one is selected.
    Mount(i64, Option<usize>),
}

fn rgb(argb: i32) -> Rgb {
    [((argb >> 16) & 255) as u8, ((argb >> 8) & 255) as u8, (argb & 255) as u8]
}

fn alpha(argb: i32) -> u8 {
    ((argb as u32) >> 24) as u8
}

/// DateTime.ToShortDateString (en-US).
fn short_date(d: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    format!("{}/{}/{}", d.month(), d.day(), d.year())
}

/// The document's picture as 24.3's display loads it: a DICOM file windowed by the document's range (and nothing
/// more), another picture as decoded (None when the file isn't a picture or can't be read).
pub fn decode_document(d: &Document, bytes: &[u8]) -> Option<image::RgbaImage> {
    if dicom::is_dicom_name(&d.file_name) {
        let b = dicom::read(bytes)?;
        return Some(dicom::apply_windowing(&b, d.windowing_min, d.windowing_max));
    }
    image::load_from_memory(bytes).ok().map(|i| i.to_rgba8())
}

/// ApplyDocumentSettingsToImage for a decoded picture; a DICOM picture already has its windowing.
fn settings_applied(d: &Document, raw: &image::RgbaImage) -> image::RgbaImage {
    if dicom::is_dicom_name(&d.file_name) {
        let mut x = d.clone();
        x.windowing_min = 0;
        x.windowing_max = 0;
        return apply_document_settings(&x, raw);
    }
    apply_document_settings(d, raw)
}

/// ImageTools.CalcScaleFit.
fn calc_scale_fit(cw: i32, ch: i32, iw: i32, ih: i32, degrees: f32) -> f32 {
    let (w, _) = super::calc_size_fit_canvas(iw, ih, degrees, cw, ch);
    cw as f32 / w as f32
}

/// The text ops of GDI+'s DrawString at a point (units of `unit` points each), and its MeasureString width.
struct Pen {
    ops: Vec<Op>,
    /// Points per unit.
    unit: f32,
}

impl Pen {
    /// DrawString(s, font, x, y) with the font's size in points; x, y in units.
    fn text(&mut self, s: &str, size_pt: f32, bold: bool, x: f32, y: f32, color: Rgb) {
        if s.is_empty() {
            return;
        }
        let pad = size_pt / 6.0;
        self.ops.push(Op::Text(TextRun {
            x: x * self.unit + pad,
            y: y * self.unit + measure::ascent(SANS, bold) * size_pt,
            size: size_pt,
            font: SANS.into(),
            bold,
            color,
            text: s.into(),
            clip: None,
            advances: Some(measure::gdi_advances(s, SANS, size_pt, bold)),
        }));
    }
    /// (int)MeasureString(s).Width in units.
    fn width(&self, s: &str, size_pt: f32, bold: bool) -> i32 {
        let pts: f32 = measure::gdi_advances(s, SANS, size_pt, bold).iter().sum::<f32>() + size_pt / 3.0;
        (pts / self.unit) as i32
    }
    /// Font.Height in units (24.3 adds the screen-pixel height to printer hundredths as is).
    fn height(&self, size_pt: f32, bold: bool) -> i32 {
        measure::font_height(SANS, size_pt, bold)
    }
    /// The centred heading lines of 24.3's printout; gives the y after them.
    fn heading(&mut self, x_center: i32, mut y: i32, lines: &[String]) -> i32 {
        for (i, s) in lines.iter().enumerate() {
            let (size, bold) = if i == 0 { (12.0, true) } else { (10.0, false) };
            let w = self.width(s, size, bold);
            self.text(s, size, bold, (x_center - w / 2) as f32, y as f32, [0, 0, 0]);
            y += self.height(size, bold) + if i == 0 { 4 } else { 0 };
        }
        y
    }
}

impl Session {
    /// A document's picture for printing or drawing: its file read and decoded (see [`decode_document`]).
    pub fn document_picture(&mut self, v: &ImagesView, d: &Document) -> Result<Option<image::RgbaImage>> {
        let bytes = self.image_bytes(v, d)?;
        Ok(decode_document(d, &bytes))
    }

    /// The heading lines 24.3 prints above a document (when its Print Heading is on): the patient's name, DOB, the
    /// date, the provider, the description and the teeth.
    fn print_heading_lines(&mut self, p: &Patient, d: &Document) -> Result<Vec<String>> {
        let mut out = vec![crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i), format!("DOB: {}", short_date(p.birthdate)), short_date(d.date_created.date())];
        if d.prov_num != 0 {
            out.push(self.db.select_one::<Provider>(d.prov_num)?.map(|x| formal_name(&x)).unwrap_or_default());
        }
        if !d.description.is_empty() {
            out.push(d.description.clone());
        }
        if !d.tooth_numbers.is_empty() {
            out.push(format!("Tooth numbers: {}", d.tooth_numbers));
        }
        Ok(out)
    }

    /// The mount drawn in mount units (MountHelper.DrawMount): the background, each item's picture or text, the big
    /// number of an empty item, the outlines; `selected` adds the yellow outline the module's own drawing adds.
    pub fn mount_ops(&mut self, v: &ImagesView, m: &Mount, selected: Option<usize>) -> Result<Vec<Op>> {
        let items = self.mount_documents(m.mount_num)?;
        let p = v.patient.clone();
        let mut ops = vec![Op::Fill { x: 0.0, y: 0.0, w: m.width as f32, h: m.height as f32, color: rgb(m.color_back), outline: None }];
        for (it, d) in &items {
            if it.item_order == -1 {
                continue;
            }
            if !it.text_showing.is_empty() {
                if alpha(m.color_text_back) != 0 {
                    ops.push(Op::Fill { x: it.xpos as f32, y: it.ypos as f32, w: it.width as f32, h: it.height as f32, color: rgb(m.color_text_back), outline: None });
                }
                let text = self.mount_text(&it.text_showing, m, &p)?;
                let em = it.font_size * 96.0 / 72.0;
                let mut y = it.ypos as f32;
                let lh = measure::line_height(SANS, it.font_size, false);
                let mut rest = text.as_str();
                for n in measure::line_lengths(&text, SANS, it.font_size, false, it.width as f32) {
                    let (line, r) = rest.split_at(rest.char_indices().nth(n).map_or(rest.len(), |(i, _)| i));
                    rest = r;
                    if y + lh > (it.ypos + it.height) as f32 + 0.5 {
                        break;
                    }
                    let line = line.trim_end_matches(['\r', '\n']);
                    if !line.is_empty() {
                        ops.push(Op::Text(TextRun {
                            x: it.xpos as f32 + em / 6.0,
                            y: y + measure::ascent(SANS, false) * em,
                            size: em,
                            font: SANS.into(),
                            bold: false,
                            color: rgb(m.color_fore),
                            text: line.into(),
                            clip: Some([it.xpos as f32, it.ypos as f32, it.width as f32, it.height as f32]),
                            advances: Some(measure::gdi_advances(line, SANS, em, false)),
                        }));
                    }
                    y += lh;
                }
                continue;
            }
            let pic = match d {
                Some(d) => self.document_picture(v, d)?.map(|raw| (d.clone(), raw)),
                None => None,
            };
            match pic {
                Some((d, raw)) => {
                    if let Some(op) = item_picture(it, &d, &raw) {
                        ops.push(op);
                    }
                }
                None if it.item_order != 0 => {
                    // DrawMountOneBigNumber: grey, a fifteenth of the short side.
                    let short = it.height.min(it.width) as f32;
                    let size_pt = short / 15.0 * (96.0 / 72.0);
                    let em = size_pt * 96.0 / 72.0;
                    let s = it.item_order.to_string();
                    let adv: f32 = measure::gdi_advances(&s, SANS, em, false).iter().sum::<f32>() + em / 3.0;
                    let h = measure::line_height(SANS, size_pt, false);
                    let (cx, cy) = (it.xpos + it.width / 2, it.ypos + it.height / 2);
                    ops.push(Op::Text(TextRun {
                        x: cx as f32 - adv / 2.0 + em / 6.0,
                        y: cy as f32 - h / 2.0 + measure::ascent(SANS, false) * em,
                        size: em,
                        font: SANS.into(),
                        bold: false,
                        color: [128, 128, 128],
                        text: s.clone(),
                        clip: None,
                        advances: Some(measure::gdi_advances(&s, SANS, em, false)),
                    }));
                }
                None => {}
            }
        }
        for it in items.iter().map(|x| &x.0).filter(|it| it.item_order != -1) {
            ops.push(Op::Rect { x: it.xpos as f32, y: it.ypos as f32, w: it.width as f32, h: it.height as f32, width: 1.0, color: [100, 100, 100] });
        }
        if let Some(i) = selected.filter(|&i| i < items.len()) {
            let it = &items[i].0;
            ops.push(Op::Rect { x: it.xpos as f32, y: it.ypos as f32, w: it.width as f32, h: it.height as f32, width: 1.0, color: [255, 255, 0] });
        }
        Ok(ops)
    }

    /// MountHelper.GetBitmapOfMountFromDb: the mount as one picture, its own size.
    pub fn mount_bitmap(&mut self, mount_num: i64) -> Result<Option<image::RgbaImage>> {
        let Some(m) = self.db.select_one::<Mount>(mount_num)? else { return Ok(None) };
        let Some(p) = self.db.select_one::<Patient>(m.pat_num)? else { return Ok(None) };
        let v = self.images_view_for(&p)?;
        let ops = self.mount_ops(&v, &m, None)?;
        let page = Page { width: m.width as f32, height: m.height as f32, ops };
        Ok(Some(crate::raster::render(&page, 1.0, m.width.max(1) as u32, m.height.max(1) as u32)))
    }

    /// ToolBarPrint_Click's checks and printDocument_PrintPage: the page, and the Printing entry's text.
    pub fn image_print_doc(&mut self, v: &ImagesView, what: PrintWhat) -> Result<(Doc, String)> {
        let p = v.patient.clone();
        let mut pen = Pen { ops: vec![], unit: K };
        let x_title = MARGIN_X + MARGIN_W / 2;
        match what {
            PrintWhat::Doc(n) => {
                let Some(d) = self.db.select_one::<Document>(n)? else { return fail("Cannot print. No document currently selected.") };
                let Some(raw) = self.document_picture(v, &d)? else { return fail("Cannot print. No document currently selected.") };
                let mut y = MARGIN_Y;
                if d.print_heading {
                    let lines = self.print_heading_lines(&p, &d)?;
                    y = pen.heading(x_title, y, &lines);
                }
                y += 20;
                let (aw, ah) = (MARGIN_W, MARGIN_H - y);
                let scale = if d.crop_w == 0 { calc_scale_fit(aw, ah, raw.width() as i32, raw.height() as i32, d.degrees_rotated) } else { calc_scale_fit(aw, ah, d.crop_w, d.crop_h, d.degrees_rotated) };
                let pic = settings_applied(&d, &raw);
                let (cx, cy) = (MARGIN_X as f32 + aw as f32 / 2.0, y as f32 + ah as f32 / 2.0);
                let (w, h) = (pic.width() as f32 * scale, pic.height() as f32 * scale);
                pen.ops.push(Op::Image { x: (cx - w / 2.0) * K, y: (cy - h / 2.0) * K, w: w * K, h: h * K, image: Arc::new(pic) });
                let log = format!("Patient image {} {} printed", d.file_name, d.description);
                Ok((Doc { pages: vec![Page { width: 612.0, height: 792.0, ops: pen.ops }] }, log))
            }
            PrintWhat::Mount(n, sel) => {
                let Some(m) = self.db.select_one::<Mount>(n)? else { return fail("Cannot print. No document currently selected.") };
                let items = self.mount_documents(n)?;
                let log = format!("Patient mount {} printed", m.description);
                if let Some((it, Some(d))) = sel.and_then(|i| items.get(i)).cloned() {
                    // One mount item.
                    let mut y = MARGIN_Y;
                    if d.print_heading {
                        let lines = self.print_heading_lines(&p, &d)?;
                        y = pen.heading(x_title, y, &lines);
                    }
                    y += 20;
                    let (aw, ah) = (MARGIN_W, MARGIN_H - y);
                    let scale = calc_scale_fit(aw, ah, it.width, it.height, 0.0);
                    if let Some(raw) = self.document_picture(v, &d)? {
                        if let Some(Op::Image { y: iy, w, h, image, .. }) = item_picture(&it, &d, &raw) {
                            let (cx, cy) = (MARGIN_X as f32 + aw as f32 / 2.0, y as f32 + ah as f32 / 2.0);
                            let (iw, ih) = (w * scale, h * scale);
                            let top = cy - it.height as f32 * scale / 2.0 + (iy - it.ypos as f32) * scale;
                            pen.ops.push(Op::Image { x: (cx - iw / 2.0) * K, y: top * K, w: iw * K, h: ih * K, image });
                        }
                    }
                    return Ok((Doc { pages: vec![Page { width: 612.0, height: 792.0, ops: pen.ops }] }, log));
                }
                // The whole mount, turned when it is wider than the page.
                let height_title = 55;
                let wide = m.width as f64 / (m.height + height_title) as f64 > MARGIN_W as f64 / MARGIN_H as f64;
                let scale = if wide { calc_scale_fit(MARGIN_H, MARGIN_W - height_title, m.width, m.height, 0.0) } else { calc_scale_fit(MARGIN_W, MARGIN_H - height_title, m.width, m.height, 0.0) };
                // Drawn in a frame centred on 0,0 (hundredths), then placed on the page (turned for a wide mount).
                let mut lines = vec![crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i), format!("DOB: {}", short_date(p.birthdate)), short_date(m.date_created.date())];
                if m.prov_num != 0 {
                    lines.push(self.db.select_one::<Provider>(m.prov_num)?.map(|x| formal_name(&x)).unwrap_or_default());
                }
                if !m.description.is_empty() {
                    lines.push(m.description.clone());
                }
                let (fw, fh) = if wide { (MARGIN_H, MARGIN_W) } else { (MARGIN_W, MARGIN_H) };
                // Frame origin at its top left: the page's centre is (fw/2, fh/2) there.
                let mut fpen = Pen { ops: vec![], unit: 1.0 };
                let y_title = (-(m.height as f32) * scale / 2.0) as i32 - height_title;
                fpen.unit = K;
                fpen.heading(fw / 2, fh / 2 + y_title, &lines);
                let mount_ops = self.mount_ops(v, &m, sel)?;
                let s = scale * K;
                let (ox, oy) = ((fw as f32 / 2.0 - m.width as f32 * scale / 2.0) * K, (fh as f32 / 2.0 + height_title as f32 - m.height as f32 * scale / 2.0) * K);
                for op in mount_ops {
                    fpen.ops.push(place(op, s, ox, oy));
                }
                if !wide {
                    for op in fpen.ops {
                        pen.ops.push(place(op, 1.0, MARGIN_X as f32 * K, MARGIN_Y as f32 * K));
                    }
                } else {
                    // RotateTransform(90) about the page's centre: drawn upright at 2 pixels per point, then turned.
                    let page = Page { width: fw as f32 * K, height: fh as f32 * K, ops: fpen.ops };
                    let pic = crate::raster::render(&page, 2.0, (fw as f32 * K * 2.0) as u32, (fh as f32 * K * 2.0) as u32);
                    let turned = image::imageops::rotate90(&pic);
                    pen.ops.push(Op::Image { x: MARGIN_X as f32 * K, y: MARGIN_Y as f32 * K, w: MARGIN_W as f32 * K, h: MARGIN_H as f32 * K, image: Arc::new(turned) });
                }
                Ok((Doc { pages: vec![Page { width: 612.0, height: 792.0, ops: pen.ops }] }, log))
            }
        }
    }
}

/// An op scaled by `s` and moved by (ox, oy).
fn place(op: Op, s: f32, ox: f32, oy: f32) -> Op {
    match op {
        Op::Text(mut t) => {
            t.x = t.x * s + ox;
            t.y = t.y * s + oy;
            t.size *= s;
            t.advances = t.advances.map(|a| a.into_iter().map(|v| v * s).collect());
            t.clip = t.clip.map(|c| [c[0] * s + ox, c[1] * s + oy, c[2] * s, c[3] * s]);
            Op::Text(t)
        }
        Op::Line { x1, y1, x2, y2, width, color } => Op::Line { x1: x1 * s + ox, y1: y1 * s + oy, x2: x2 * s + ox, y2: y2 * s + oy, width: width * s, color },
        Op::Rect { x, y, w, h, width, color } => Op::Rect { x: x * s + ox, y: y * s + oy, w: w * s, h: h * s, width: (width * s).max(0.25), color },
        Op::Fill { x, y, w, h, color, outline } => Op::Fill { x: x * s + ox, y: y * s + oy, w: w * s, h: h * s, color, outline },
        Op::Image { x, y, w, h, image } => Op::Image { x: x * s + ox, y: y * s + oy, w: w * s, h: h * s, image },
        Op::Strokes { strokes, width, color, clip } => Op::Strokes {
            strokes: strokes.into_iter().map(|st| st.into_iter().map(|(a, b)| (a * s + ox, b * s + oy)).collect()).collect(),
            width: width * s,
            color,
            clip: [clip[0] * s + ox, clip[1] * s + oy, clip[2] * s, clip[3] * s],
        },
    }
}

/// DrawMountOne for a picture: the crop (or the fit to the item's proportions) at the item's width, centred on the
/// item and clipped to it.
fn item_picture(it: &MountItem, d: &Document, raw: &image::RgbaImage) -> Option<Op> {
    let (bw, bh) = (raw.width() as i32, raw.height() as i32);
    let mut x = d.clone();
    if x.crop_w <= 0 || x.crop_h <= 0 {
        let (w, h) = super::calc_size_fit_canvas(bw, bh, d.degrees_rotated, it.width, it.height);
        x.crop_w = w;
        x.crop_h = h;
        x.crop_x = 0;
        x.crop_y = 0;
    }
    let pic = settings_applied(&x, raw);
    let scale = it.width as f32 / x.crop_w as f32;
    let full_h = pic.height() as f32 * scale;
    if full_h <= it.height as f32 + 0.5 {
        let top = it.ypos as f32 + it.height as f32 / 2.0 - full_h / 2.0;
        return Some(Op::Image { x: it.xpos as f32, y: top, w: it.width as f32, h: full_h, image: Arc::new(pic) });
    }
    // Taller than the item: only the middle rows show.
    let rows = ((it.height as f32 / scale).round() as u32).clamp(1, pic.height());
    let start = (pic.height() - rows) / 2;
    let cut = image::imageops::crop_imm(&pic, 0, start, pic.width(), rows).to_image();
    Some(Op::Image { x: it.xpos as f32, y: it.ypos as f32, w: it.width as f32, h: it.height as f32, image: Arc::new(cut) })
}
