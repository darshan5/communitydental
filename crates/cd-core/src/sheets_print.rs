//! Sheets on paper and as PDF files, as 24.3's SheetDrawingJob (PDF) and SheetPrintingJob (printer) draw them: the
//! heights grown for printing (SheetUtil.CalculateHeights with its page breaks between lines of text), the pages,
//! and every field drawn where 24.3 draws it. `layout` gives the pages as drawing operations in points (1/72 inch,
//! from the page's top left); `pdf::write` makes the PDF file from them and the app sends them to a printer.
//!
//! The PDF path matches PdfSharp's: text lines are broken with GDI+'s measuring at 96 dpi (our approximation in
//! sheets_fill::measure), each line's top is the field's top plus the font's line spacing at 96 dpi times the line
//! number (in the sheet's 100 dpi pixels), and the baseline sits the font's ascent below. The printer path matches
//! GraphicsHelper.DrawString: text boxes 4% bigger, line spacing at the printer's 100 dpi, GDI+'s padding, clipped
//! to the box.
pub mod forms;
pub mod grid;
pub mod pdf;

use crate::sheets_fill::{self, measure, Filled};
use crate::{fail, Result, Session};
use cd_model::*;
use std::sync::Arc;

pub type Rgb = [u8; 3];

/// Which of 24.3's two drawing paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// SheetDrawingJob.CreatePdf (PdfSharp).
    Pdf,
    /// SheetPrintingJob (GDI+ on the printer).
    Print,
}

/// A line of text: the left end of its baseline, in points.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub x: f32,
    pub y: f32,
    /// The em size in points.
    pub size: f32,
    pub font: String,
    pub bold: bool,
    pub color: Rgb,
    pub text: String,
    /// Drawn only inside this box (x, y, w, h), for the printer path.
    pub clip: Option<[f32; 4]>,
    /// Each character's advance in points as GDI+ spaces them (the printer path); None for the font's own.
    pub advances: Option<Vec<f32>>,
}

#[derive(Clone, Debug)]
pub enum Op {
    Text(TextRun),
    Line { x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Rgb },
    Rect { x: f32, y: f32, w: f32, h: f32, width: f32, color: Rgb },
    /// A filled box, outlined in the same color `outline` wide when given.
    Fill { x: f32, y: f32, w: f32, h: f32, color: Rgb, outline: Option<f32> },
    Image { x: f32, y: f32, w: f32, h: f32, image: Arc<image::RgbaImage> },
    /// Connected lines (a signature or a drawing), each stroke a list of points, drawn inside `clip`.
    Strokes { strokes: Vec<Vec<(f32, f32)>>, width: f32, color: Rgb, clip: [f32; 4] },
}

pub struct Page {
    pub width: f32,
    pub height: f32,
    pub ops: Vec<Op>,
}

pub struct Doc {
    pub pages: Vec<Page>,
}

/// A field to draw, with its signature's strokes (read from the stored signature) for signature boxes.
#[derive(Clone, Debug, Default)]
pub struct PField {
    pub f: SheetField,
    pub strokes: Vec<Vec<(f32, f32)>>,
}

/// GraphicsHelper.PixelsToPoints: the sheet's 100 dpi pixels in points.
pub fn p(px: f32) -> f32 {
    (px as f64 * 0.72) as f32
}

pub(crate) fn color(argb: i32) -> Rgb {
    if argb == 0 {
        return [0, 0, 0];
    }
    let u = argb as u32;
    [(u >> 16) as u8, (u >> 8) as u8, u as u8]
}

/// Sheets.SheetTypeIsSinglePage.
pub fn single_page(t: SheetTypeEnum) -> bool {
    use SheetTypeEnum as S;
    [S::LabelPatient, S::LabelCarrier, S::LabelReferral, S::LabelAppointment, S::Rx, S::DepositSlip, S::PatientDashboardWidget].contains(&t)
}

/// Sheets.SetPageMargin: (top, bottom).
fn margins(t: SheetTypeEnum) -> (i32, i32) {
    if single_page(t) {
        (0, 0)
    } else if t == SheetTypeEnum::MedLabResults {
        (120, 60)
    } else {
        (40, 60)
    }
}

fn height_page(s: &Sheet) -> i32 {
    if s.is_landscape { s.width } else { s.height }
}

pub(crate) fn width_page(s: &Sheet) -> i32 {
    if s.is_landscape { s.height } else { s.width }
}

/// Sheets.CalculatePageCount.
pub fn page_count(sheet: &Sheet, fields: &[SheetField]) -> i32 {
    let bottom_last = fields.iter().map(|f| f.y_pos + f.height).max().unwrap_or(0);
    let hp = height_page(sheet);
    if bottom_last <= hp && sheet.sheet_type != SheetTypeEnum::MedLabResults {
        return 1;
    }
    if single_page(sheet.sheet_type) {
        return 1;
    }
    let (top, bottom) = margins(sheet.sheet_type);
    let printable = hp - (top + bottom);
    if printable < 1 {
        return 1;
    }
    let max_y = bottom_last - top;
    ((max_y as f64 / printable as f64).ceil() as i32).max(1)
}

/// SheetPrinting.BottomCurPage.
fn bottom_cur_page(y: i32, sheet: &Sheet, fields: &[SheetField]) -> i32 {
    let hp = height_page(sheet);
    if page_count(sheet, fields) == 1 && sheet.sheet_type != SheetTypeEnum::MedLabResults {
        return hp;
    }
    let (top, bottom) = margins(sheet.sheet_type);
    let mut r = hp - bottom;
    while r < y {
        r += hp - bottom - top;
    }
    r
}

/// System.Windows.Forms.HorizontalAlignment, a text field's TextAlign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Center,
}

impl Align {
    pub fn of(v: i32) -> Align {
        match v {
            1 => Align::Right,
            2 => Align::Center,
            _ => Align::Left,
        }
    }
}

fn is_text(t: SheetFieldType) -> bool {
    matches!(t, SheetFieldType::StaticText | SheetFieldType::OutputText | SheetFieldType::InputField)
}

/// GraphicsHelper.MeasureStringH: the characters that fit in `height_avail` (both sizes 4% smaller, a whole number of
/// lines) and the height of the text in `width` (no more than the height available).
fn measure_h(f: &SheetField, width: i32, height_avail: i64) -> (usize, i32) {
    let line = measure::line_height(&f.font_name, f.font_size, f.font_is_bold);
    let full = measure::height(&f.field_value, &f.font_name, f.font_size, f.font_is_bold, width);
    let height = if height_avail >= full as i64 { full } else { height_avail.max(0) as i32 };
    let small_h = height_avail as f64 * 0.96;
    let fit_lines = if line > 0.0 { (small_h / line as f64).floor().max(0.0) as usize } else { 0 };
    let lines = measure::line_lengths(&f.field_value, &f.font_name, f.font_size, f.font_is_bold, width as f32 * 0.96);
    let chars = lines.iter().take(fit_lines).sum::<usize>();
    (chars, height)
}

fn char_slice(s: &str, from: usize, to: Option<usize>) -> String {
    let it = s.chars().skip(from);
    match to {
        Some(n) => it.take(n).collect(),
        None => it.collect(),
    }
}

/// SheetUtil.CalculateHeights for printing or a PDF (`printing_only` for the printer: growth by 4% more), then the
/// page breaks between lines of text. Leaves the fields in drawing order.
pub fn calculate_heights(sheet: &Sheet, fields: &mut Vec<PField>, printing_only: bool, image_exists: &dyn Fn(&SheetField) -> bool) {
    calculate_heights_with(sheet, fields, printing_only, image_exists, &|_| None)
}

/// A sheet's grids, built from its data (statements): the grid for a grid field, none for one this program
/// doesn't fill.
pub type GridsFn<'a> = &'a dyn Fn(&SheetField) -> Option<grid::Grid>;

/// The grids that may shrink away (CalculateHeights lets these get smaller, other fields only grow).
fn may_shrink(name: &str) -> bool {
    ["StatementPayPlanOld", "StatementPayPlan", "StatementDynamicPayPlan", "StatementPayPlanGrid", "TreatPlanBenefitsFamily", "TreatPlanBenefitsIndividual"].contains(&name)
}

/// SheetUtil.MoveAllUpBelowThis: the fields below a field that shrank move up only as far as nothing on its rows
/// stops them.
fn move_up_below(fields: &mut [SheetField], i: usize, height_old: i32) {
    let me = fields[i].clone();
    let mut shrink = height_old - me.height;
    let others: Vec<(i32, i32)> = fields.iter().enumerate().filter(|(j, f)| *j != i && f.height > 0).map(|(_, f)| (f.y_pos, f.height)).collect();
    if others.iter().any(|(y, _)| *y == me.y_pos) {
        return;
    }
    let mut top = me.y_pos;
    let bottom = me.y_pos + height_old;
    let danglers: Vec<i32> = others.iter().filter(|(y, h)| top > *y && y + h > top && y + h < bottom).map(|(y, h)| y + h).collect();
    if let Some(deepest) = danglers.iter().copied().max() {
        let dangle = bottom - deepest;
        if shrink > dangle {
            top = deepest;
            shrink = dangle;
        }
    }
    if let Some(topmost) = others.iter().filter(|(y, _)| *y > top && *y < bottom).map(|(y, _)| *y).min() {
        let peek = topmost - top;
        if shrink > peek {
            shrink = peek;
        }
    }
    for f in fields.iter_mut() {
        if f.y_pos > top {
            f.y_pos -= shrink;
        }
    }
}

/// calculate_heights with the sheet's grids measured (CalculateGridHeightHelper).
pub fn calculate_heights_with(sheet: &Sheet, fields: &mut Vec<PField>, printing_only: bool, image_exists: &dyn Fn(&SheetField) -> bool, grids: GridsFn) {
    let (top, bottom) = margins(sheet.sheet_type);
    // OrderBy(YPos).ThenBy(XPos): stable.
    fields.sort_by(|a, b| a.f.y_pos.cmp(&b.f.y_pos).then(a.f.x_pos.cmp(&b.f.x_pos)));
    let mut plain: Vec<SheetField> = fields.iter().map(|x| x.f.clone()).collect();
    for i in 0..plain.len() {
        let t = plain[i].field_type;
        if t == SheetFieldType::MobileHeader {
            continue;
        }
        if t == SheetFieldType::Image && plain[i].field_name != "Patient Info.gif" && !image_exists(&plain[i]) {
            plain[i].height = 0;
        }
        let printable = sheet.height - top - bottom;
        if sheets_fill::is_sig(t) && plain[i].height <= printable && printable > 0 {
            let page = ((plain[i].y_pos - top) as f64 / printable as f64).ceil() as i32;
            let bottom_cur = bottom_cur_page(plain[i].y_pos, sheet, &plain);
            if plain[i].y_pos <= bottom_cur && plain[i].y_pos + plain[i].height > bottom_cur {
                let y_new = page * printable + top + 1;
                let amount = y_new - plain[i].y_pos;
                sheets_fill::move_down_below(&mut plain, i, amount);
                plain[i].y_pos = y_new;
            }
        }
        if plain[i].growth_behavior == GrowthBehaviorEnum::None {
            continue;
        }
        let f = &plain[i];
        let calc = match t {
            SheetFieldType::Special => f.height,
            // Grids the caller fills are measured; others keep their height (not drawn by this program).
            SheetFieldType::Grid => match grids(f) {
                Some(g) => {
                    let heights = g.row_heights();
                    g.sheet_rows(&heights, f.y_pos, height_page(sheet), top, bottom).1
                }
                None => f.height,
            },
            _ => measure::height(&f.field_value, &f.font_name, f.font_size, f.font_is_bold, f.width),
        };
        let mut for_growth = calc;
        if printing_only && matches!(f.growth_behavior, GrowthBehaviorEnum::DownLocal | GrowthBehaviorEnum::DownGlobal) {
            for_growth = (calc as f64 * 1.04).ceil() as i32;
        }
        if for_growth <= f.height && !may_shrink(&f.field_name) {
            continue;
        }
        let amount = for_growth - f.height;
        let height_old = f.height;
        plain[i].height = calc;
        match plain[i].growth_behavior {
            GrowthBehaviorEnum::DownLocal => sheets_fill::move_down_intersect(&mut plain, i, amount),
            GrowthBehaviorEnum::DownGlobal if amount < 0 => move_up_below(&mut plain, i, height_old),
            GrowthBehaviorEnum::DownGlobal => sheets_fill::move_down_below(&mut plain, i, amount),
            _ => {}
        }
    }
    // Carry the strokes along with the fields from here on.
    let mut all: Vec<PField> = plain.into_iter().zip(fields.drain(..)).map(|(f, o)| PField { f, strokes: o.strokes }).collect();
    if !single_page(sheet.sheet_type) {
        crate::dotnet_sort::sort_by(&mut all, |a, b| sheets_fill::drawing_order(&a.f, &b.f));
        let original = all.len();
        for i in 0..original {
            if is_text(all[i].f.field_type) {
                page_break_text(sheet, &mut all, i);
            }
        }
    }
    crate::dotnet_sort::sort_by(&mut all, |a, b| sheets_fill::drawing_order(&a.f, &b.f));
    *fields = all;
}

/// SheetUtil.CalculateHeightsPageBreakForText: a text field crossing a page break is split between its lines, the
/// rest moved to the next page (repeated for the new field).
fn page_break_text(sheet: &Sheet, all: &mut Vec<PField>, start: usize) {
    let (top, bottom) = margins(sheet.sheet_type);
    let mut idx = start;
    loop {
        let mut plain: Vec<SheetField> = all.iter().map(|x| x.f.clone()).collect();
        let f = plain[idx].clone();
        let bottom_cur = bottom_cur_page(f.y_pos, sheet, &plain);
        let height_max = (bottom_cur - f.y_pos) as i64;
        let (_, height_calc) = measure_h(&f, f.width, height_max);
        if f.growth_behavior != GrowthBehaviorEnum::None && f.height < height_calc {
            let amt = height_calc - f.height;
            plain[idx].height += amt;
            match f.growth_behavior {
                GrowthBehaviorEnum::DownLocal => sheets_fill::move_down_intersect(&mut plain, idx, amt),
                GrowthBehaviorEnum::DownGlobal => sheets_fill::move_down_below(&mut plain, idx, amt),
                _ => {}
            }
        }
        let f = plain[idx].clone();
        let font_height = measure::line_height(&f.font_name, f.font_size, f.font_is_bold).ceil() as i32;
        let write_back = |all: &mut Vec<PField>, plain: Vec<SheetField>| {
            for (a, b) in all.iter_mut().zip(plain) {
                a.f = b;
            }
        };
        if f.y_pos + f.height <= bottom_cur {
            write_back(all, plain);
            return;
        }
        if font_height + 2 > height_page(sheet) - bottom - top || f.field_value.is_empty() {
            write_back(all, plain);
            return;
        }
        let (chars, _) = measure_h(&f, f.width, height_max);
        if chars == 0 || (height_max as f64 * 0.96) < (font_height + 2) as f64 {
            let move_amount = bottom_cur + 1 - f.y_pos;
            sheets_fill::move_down_intersect(&mut plain, idx, move_amount);
            plain[idx].y_pos += move_amount;
            write_back(all, plain);
            continue;
        }
        let mut new = f.clone();
        new.field_value = char_slice(&f.field_value, chars, None);
        plain[idx].field_value = char_slice(&f.field_value, 0, Some(chars));
        let before = f.height;
        plain[idx].height = height_calc;
        new.height = measure::height(&new.field_value, &new.font_name, new.font_size, new.font_is_bold, f.width);
        new.y_pos += height_calc;
        let growth = new.height + plain[idx].height - before;
        new.height -= growth;
        plain.push(new);
        let ni = plain.len() - 1;
        sheets_fill::move_down_intersect(&mut plain, ni, growth + 1);
        plain[ni].height += growth;
        plain[ni].y_pos += 1;
        let pushed = plain.pop().unwrap();
        write_back(all, plain);
        all.push(PField { f: pushed, strokes: vec![] });
        idx = all.len() - 1;
    }
}

/// SheetDrawingJob.FieldOnCurPageHelper.
fn on_page(f: &SheetField, sheet: &Sheet, count: i32, top_printable: i32, page: i32) -> bool {
    let (top, bottom) = margins(sheet.sheet_type);
    let bottom_printable = top_printable + height_page(sheet) - bottom;
    if f.y_pos >= bottom_printable && page < count - 1 {
        return false;
    }
    if f.y_pos + f.height - top <= top_printable && page > 0 {
        return false;
    }
    true
}

/// A font's ascent over its em size, as PdfSharp places a line below its top.
fn ascent_ratio(font: &str, bold: bool) -> f32 {
    measure::ascent(font, bold)
}

/// The width of `text` in points at `size` as PdfSharp measures it: the font's advance widths without the spaces
/// it ends on, and a fiftieth of an em more per character other than a space for a bold the font has no face for.
pub fn text_width(text: &str, font: &str, size: f32, bold: bool) -> f32 {
    let text = text.trim_end_matches(' ');
    let Some((d, i, sim)) = measure::face_for(font, bold) else {
        return text.chars().count() as f32 * size * 0.5;
    };
    let Ok(face) = ttf_parser::Face::parse(d, i) else { return 0.0 };
    let upem = face.units_per_em() as f32;
    let notdef = face.glyph_hor_advance(ttf_parser::GlyphId(0)).unwrap_or(0) as f32;
    let w = text.chars().map(|c| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).map(|a| a as f32).unwrap_or(notdef)).sum::<f32>() * size / upem;
    if sim {
        w + text.chars().filter(|c| *c != ' ').count() as f32 * size * 0.02
    } else {
        w
    }
}

/// The installed face's family for a field's font name (GDI's substitute when it isn't installed), so the PDF and
/// the printer use the font the measuring used.
fn font_of(name: &str) -> String {
    if measure::face_data(name, false).is_some() && name.trim() != "" {
        name.to_string()
    } else {
        "Microsoft Sans Serif".to_string()
    }
}

/// GraphicsHelper.DrawStringX (PDF) or DrawString (printer): `rect` in the sheet's pixels.
#[allow(clippy::too_many_arguments)]
pub fn draw_text(ops: &mut Vec<Op>, mode: Mode, text: &str, font: &str, size: f32, bold: bool, c: Rgb, rect: (f32, f32, f32, f32), align: Align) {
    if text.trim().is_empty() {
        return;
    }
    let font = font_of(font);
    let (rx, ry, rw, rh) = rect;
    let asc = ascent_ratio(&font, bold) * size;
    let lines_at = |width: f32| measure::line_lengths(text, &font, size, bold, width);
    let mut start = 0usize;
    match mode {
        Mode::Pdf => {
            let per_line = measure::line_height(&font, size, bold);
            for (k, n) in lines_at(rw).into_iter().enumerate() {
                if k != 0 && ry + per_line * (k as f32 + 1.0) > ry + rh {
                    break;
                }
                let sub = char_slice(text, start, Some(n)).replace("\r\n", "").replace(['\r', '\n'], "").replace('\t', "    ");
                start += n;
                let w = text_width(&sub, &font, size, bold);
                let x = match align {
                    Align::Right => p(rx + rw) - w,
                    Align::Center => p(rx + rw / 2.0) - w / 2.0,
                    _ => p(rx),
                };
                let y = p(ry + per_line * k as f32) + asc;
                ops.push(Op::Text(TextRun { x, y, size, font: font.clone(), bold, color: c, text: sub, clip: None, advances: None }));
            }
        }
        Mode::Print => {
            // The box 4% bigger; the font at the printer's 100 dpi: line spacing 100/96 of the screen's, wrapping at
            // the same em-relative width, GDI+'s padding of a sixth of an em on each side, its 3% wider spacing. The
            // lines that fit in the box are drawn, the last of them holding the rest of the text cut to the width by
            // character.
            let (bw, bh) = (rw * 1.04, rh * 1.04);
            let per_line = measure::line_height(&font, size, bold) * 100.0 / 96.0;
            let pad = size * 100.0 / 72.0 / 6.0;
            let clip = [p(rx), p(ry), p(bw), p(bh)];
            let fit = ((bh / per_line).floor() as usize).max(1);
            let lines = lines_at(bw * 0.96);
            let total = text.chars().count();
            for (k, n) in lines.iter().copied().enumerate() {
                if k >= fit {
                    break;
                }
                let n = if k + 1 == fit && start + n < total { measure::fit_chars(&char_slice(text, start, None), &font, size, bold, bw * 0.96) } else { n };
                let sub = char_slice(text, start, Some(n)).replace("\r\n", "").replace(['\r', '\n'], "").replace('\t', "    ");
                start += n;
                let adv = measure::gdi_advances(&sub, &font, size, bold);
                let w: f32 = adv.iter().take(sub.trim_end().chars().count()).sum();
                let x = match align {
                    Align::Right => p(rx + bw - pad) - w,
                    Align::Center => p(rx + bw / 2.0) - w / 2.0,
                    _ => p(rx + pad),
                };
                let y = p(ry + per_line * k as f32) + asc;
                ops.push(Op::Text(TextRun { x, y, size, font: font.clone(), bold, color: c, text: sub, clip: Some(clip), advances: Some(adv) }));
            }
        }
    }
}

/// The pages of a sheet as 24.3 draws them (CreatePdf / pd_PrintPage). `fields` as loaded (signatures' strokes
/// read); `image` loads a static image field's picture.
pub fn layout(sheet: &Sheet, fields: Vec<PField>, mode: Mode, image: &dyn Fn(&SheetField) -> Option<Arc<image::RgbaImage>>) -> Doc {
    layout_with(sheet, fields, mode, image, &|_| None)
}

/// layout with the sheet's grids (statements).
pub fn layout_with(sheet: &Sheet, fields: Vec<PField>, mode: Mode, image: &dyn Fn(&SheetField) -> Option<Arc<image::RgbaImage>>, grids: GridsFn) -> Doc {
    layout_ex(sheet, fields, mode, image, &Extras { heights: grids, draw: grids, grid_x: &|_| None, special: &|_, _, _| {} })
}

/// What a sheet type adds to the layout: the grids measured for the heights (SheetUtil.GetGridHeights) and the ones
/// drawn (DrawFieldGrid, whose columns may be fewer), a grid's x moved when drawn (FilterColumnsHelper), and the
/// special fields (DrawFieldSpecial: the field, the page's ops, the page's first sheet pixel).
pub struct Extras<'a> {
    pub heights: GridsFn<'a>,
    pub draw: GridsFn<'a>,
    pub grid_x: &'a dyn Fn(&SheetField) -> Option<i32>,
    pub special: &'a dyn Fn(&SheetField, &mut Vec<Op>, i32),
}

/// layout with a sheet type's extras.
pub fn layout_ex(sheet: &Sheet, fields: Vec<PField>, mode: Mode, image: &dyn Fn(&SheetField) -> Option<Arc<image::RgbaImage>>, ex: &Extras) -> Doc {
    let grids = ex.draw;
    let mut fields = fields;
    let exists = |f: &SheetField| image(f).is_some();
    calculate_heights_with(sheet, &mut fields, mode == Mode::Print, &exists, ex.heights);
    let plain: Vec<SheetField> = fields.iter().map(|x| x.f.clone()).collect();
    let count = page_count(sheet, &plain);
    let (top, bottom) = margins(sheet.sheet_type);
    let (hp, wp) = (height_page(sheet), width_page(sheet));
    // PdfSharp's page: the sheet's width by height, turned for landscape.
    let (pw, ph) = if sheet.is_landscape { (p(sheet.height as f32), p(sheet.width as f32)) } else { (p(sheet.width as f32), p(sheet.height as f32)) };
    // Pen widths: PdfSharp's are points, the printer's are its 1/100 inch.
    let unit = |w: f32| if mode == Mode::Pdf { w } else { p(w) };
    let mut pages = vec![];
    let mut y_pos = 0;
    for page in 0..count {
        let mut ops = vec![];
        for pf in &fields {
            let f = &pf.f;
            if !on_page(f, sheet, count, y_pos, page) {
                continue;
            }
            let (x, y, w, h) = (f.x_pos as f32, (f.y_pos - y_pos) as f32, f.width as f32, f.height as f32);
            match f.field_type {
                SheetFieldType::Image | SheetFieldType::PatImage => {
                    let Some(img) = image(f) else { continue };
                    let (iw, ih) = (img.width() as f32, img.height() as f32);
                    let (mut dw, mut dh, mut ax, mut ay) = (w, h, 0i32, 0i32);
                    if f.field_type == SheetFieldType::PatImage && ih > 0.0 && h > 0.0 {
                        let (ir, fr) = (iw / ih, w / h);
                        if ir > fr {
                            dh = ih * (w / iw);
                            ay = ((h - dh) / 2.0) as i32;
                        } else if ir < fr {
                            dw = iw * (h / ih);
                            ax = ((w - dw) / 2.0) as i32;
                        }
                    }
                    ops.push(Op::Image { x: p(x + ax as f32), y: p(y + ay as f32), w: p(dw), h: p(dh), image: img });
                }
                SheetFieldType::Drawing => {
                    let pts: Vec<(f32, f32)> = f
                        .field_value
                        .split(';')
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            let mut it = s.split(',');
                            let a = it.next().and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0);
                            let b = it.next().and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0);
                            (p(a as f32), p((b - y_pos) as f32))
                        })
                        .collect();
                    if pts.len() > 1 {
                        ops.push(Op::Strokes { strokes: vec![pts], width: p(2.0), color: [0, 0, 0], clip: [0.0, 0.0, pw.max(ph) * 2.0, pw.max(ph) * 2.0] });
                    }
                }
                SheetFieldType::Grid => {
                    if let Some(g) = grids(f) {
                        let gx = (ex.grid_x)(f).unwrap_or(f.x_pos);
                        g.draw_page(&mut ops, (gx, f.y_pos, f.width), sheet.width, hp, top, bottom, y_pos, mode == Mode::Print);
                    }
                }
                SheetFieldType::Special => (ex.special)(f, &mut ops, y_pos),
                SheetFieldType::Rectangle => ops.push(Op::Rect { x: p(x), y: p(y), w: p(w), h: p(h), width: unit(1.0), color: color(f.item_color) }),
                SheetFieldType::Line => ops.push(Op::Line { x1: p(x), y1: p(y), x2: p(x + w), y2: p(y + h), width: unit(1.0), color: color(f.item_color) }),
                SheetFieldType::InputField | SheetFieldType::OutputText | SheetFieldType::StaticText => {
                    let align = Align::of(f.text_align);
                    draw_text(&mut ops, mode, &f.field_value, &f.font_name, f.font_size, f.font_is_bold, color(f.item_color), (x, y, w, h), align);
                    // A treatment plan's note gets a dark gray box: DrawStringX returns the field's rectangle (the
                    // printer's DrawString the rectangle 4% larger), widened and heightened by 4 for the border.
                    if f.field_type == SheetFieldType::OutputText && sheet.sheet_type == SheetTypeEnum::TreatmentPlan && f.field_name == "Note" {
                        let (bw, bh) = if mode == Mode::Print { (w * 1.04, h * 1.04) } else { (w, h) };
                        let rw = (w as i32).max((bw + 4.0).ceil() as i32) as f32;
                        let rh = (bh + 4.0).ceil();
                        ops.push(Op::Rect { x: p(x.trunc()), y: p(y.trunc()), w: p(rw), h: p(rh), width: unit(1.0), color: [169, 169, 169] });
                    }
                }
                SheetFieldType::CheckBox => {
                    if f.field_value == "X" {
                        let wd = p(1.6);
                        ops.push(Op::Line { x1: p(x), y1: p(y), x2: p(x + w), y2: p(y + h), width: wd, color: [0, 0, 0] });
                        ops.push(Op::Line { x1: p(x + w), y1: p(y), x2: p(x), y2: p(y + h), width: wd, color: [0, 0, 0] });
                    }
                }
                SheetFieldType::ComboBox => {
                    let choice = f.field_value.split(';').next().unwrap_or("").to_string();
                    let font = if sheet.font_name.is_empty() { "Courier New" } else { &sheet.font_name };
                    draw_text(&mut ops, mode, &choice, font, h * 0.58, false, [0, 0, 0], (x, y, w, h), Align::Left);
                }
                SheetFieldType::ScreenChart => draw_screen_chart(&mut ops, mode, f, y_pos),
                SheetFieldType::SigBox | SheetFieldType::SigBoxPractice => {
                    // GetSigImage: a white picture of the box less its border, the strokes 2 pixels wide.
                    let (sw, sh) = (w - 2.0, h - 2.0);
                    ops.push(Op::Fill { x: p(x), y: p(y), w: p(sw), h: p(sh), color: [255, 255, 255], outline: None });
                    if !pf.strokes.is_empty() {
                        let strokes = pf.strokes.iter().map(|s| s.iter().map(|&(a, b)| (p(x + a), p(y + b))).collect()).collect();
                        ops.push(Op::Strokes { strokes, width: p(2.0), color: [0, 0, 0], clip: [p(x), p(y), p(sw), p(sh)] });
                    }
                    let signed = f.date_time_sig;
                    if f.field_value.len() > 0 && signed.date() > chrono::NaiveDate::from_ymd_opt(1880, 12, 31).unwrap() {
                        let text = format!("Signed: {}", crate::format::date_time(signed));
                        let font = if sheet.font_name.is_empty() { "Courier New" } else { &sheet.font_name };
                        draw_text(&mut ops, mode, &text, font, 8.25, false, [0, 0, 0], (x + 1.0, y + h - 15.0, sw - 2.0, 14.0), Align::Left);
                    }
                }
                _ => {}
            }
        }
        // DrawHeader: the top margin whited out on pages after the first.
        if page > 0 {
            ops.push(Op::Fill { x: 0.0, y: 0.0, w: p(wp as f32), h: p(top as f32), color: [255, 255, 255], outline: Some(unit(1.0)) });
        }
        // DrawFooter: the bottom margin whited out on sheets of more than one page (PdfSharp's is given in points
        // unconverted, so it lands below the page).
        if count > 1 {
            let (fy, fw, fh) = ((hp - bottom) as f32, wp as f32, hp as f32);
            match mode {
                Mode::Pdf => ops.push(Op::Fill { x: 0.0, y: fy, w: fw, h: fh, color: [255, 255, 255], outline: Some(1.0) }),
                Mode::Print => ops.push(Op::Fill { x: 0.0, y: p(fy), w: p(fw), h: p(fh), color: [255, 255, 255], outline: None }),
            }
        }
        pages.push(Page { width: pw, height: ph, ops });
        y_pos += hp - (bottom + top);
    }
    Doc { pages }
}

/// Text centered in a box given in points (StringFormat Center/Center), on one line.
fn center_text(ops: &mut Vec<Op>, text: &str, font: &str, size: f32, c: Rgb, rect: (f32, f32, f32, f32)) {
    if text.is_empty() {
        return;
    }
    let (rx, ry, rw, rh) = rect;
    let w = text_width(text, font, size, false);
    let line = measure::line_height(font, size, false) * 0.72;
    let x = rx + rw / 2.0 - w / 2.0;
    let y = ry + (rh - line) / 2.0 + ascent_ratio(font, false) * size;
    ops.push(Op::Text(TextRun { x, y, size, font: font.to_string(), bold: false, color: c, text: text.to_string(), clip: None, advances: None }));
}

/// SheetDrawingJob.DrawFieldScreenChart: the eight columns of a permanent chart (2-5 and 12-15 over 31-28 and
/// 21-18), each molar box split into its three surfaces, defaults ("d", "m", "ling", "buc") in light gray. The printer
/// draws in the sheet's pixels with lines between the surfaces, the PDF in points with a box per surface and a font
/// sized from the tooth's height. The font is GenericMonospace's description, which isn't a font name, so GDI+ and
/// PdfSharp fall back to the default sans serif.
fn draw_screen_chart(ops: &mut Vec<Op>, mode: Mode, f: &SheetField, y_pos: i32) {
    let vals: Vec<&str> = f.field_value.get(2..).unwrap_or("").split(';').collect();
    let font = "Microsoft Sans Serif";
    let black: Rgb = [0, 0, 0];
    let gray: Rgb = [211, 211, 211];
    let surface = |v: &str, defaults: [&str; 2]| if defaults.contains(&v) { gray } else { black };
    // Everything in points: (x, y, tooth width, tooth height, label height, font size, line width, surface width).
    let (mut x, y, tw, th, size, lw, sw) = match mode {
        Mode::Print => (p(f.x_pos as f32), p((f.y_pos - y_pos - 15) as f32), p((f.width / 8) as f32), p(((f.height / 2) - 10) as f32), 10.0, p(1.0), p(0.5)),
        Mode::Pdf => {
            let th = p(((f.height / 2) - 20) as f32);
            (p(f.x_pos as f32), p((f.y_pos - y_pos - 15) as f32), p((f.width / 8) as f32), th, th - 20.0, 1.0, 0.5)
        }
    };
    let lh = if mode == Mode::Print { p(15.0) } else { 15.0 };
    let get = |i: usize| -> Vec<&str> { vals.get(i).copied().unwrap_or("").split(',').collect() };
    let at = |l: &[&str], k: usize| l.get(k).copied().unwrap_or("").to_string();
    for i in 0..8usize {
        let (top_n, bot_n) = if i < 4 { (i + 2, 31 - i) } else { (i + 8, 25 - i) };
        let top = get(i);
        let bot = get(vals.len().saturating_sub(i + 1));
        center_text(ops, &top_n.to_string(), font, size, black, (x, y, tw, lh));
        center_text(ops, &bot_n.to_string(), font, size, black, (x, y + 2.0 * th + lh, tw, lh));
        ops.push(Op::Rect { x, y: y + lh, w: tw, h: th, width: lw, color: black });
        ops.push(Op::Rect { x, y: y + lh + th, w: tw, h: th, width: lw, color: black });
        if !(2..=5).contains(&i) {
            for (row, vals) in [(0.0, &top), (th, &bot)] {
                let ty = y + lh + row;
                if mode == Mode::Print {
                    ops.push(Op::Line { x1: x, y1: ty + th / 2.0, x2: x + tw, y2: ty + th / 2.0, width: sw, color: black });
                    ops.push(Op::Line { x1: x + tw / 2.0, y1: ty, x2: x + tw / 2.0, y2: ty + th / 2.0, width: sw, color: black });
                } else {
                    ops.push(Op::Rect { x, y: ty, w: tw / 2.0, h: th / 2.0, width: sw, color: black });
                    ops.push(Op::Rect { x: x + tw / 2.0, y: ty, w: tw / 2.0, h: th / 2.0, width: sw, color: black });
                }
                let (a, b, c) = (at(vals, 0), at(vals, 1), at(vals, 2));
                center_text(ops, &a, font, size, surface(&a, ["d", "m"]), (x, ty, tw / 2.0, th / 2.0));
                center_text(ops, &b, font, size, surface(&b, ["d", "m"]), (x + tw / 2.0, ty, tw / 2.0, th / 2.0));
                center_text(ops, &c, font, size, surface(&c, ["ling", "buc"]), (x, ty + th / 2.0, tw, th / 2.0));
            }
        } else {
            center_text(ops, &at(&top, 2), font, size, black, (x, y + lh, tw, th));
            center_text(ops, &at(&bot, 2), font, size, black, (x, y + lh + th, tw, th));
        }
        x += tw;
    }
}

/// The print situation for a sheet (SheetPrintingJob.TryPrint), PrintSituation's value.
pub fn print_situation(t: SheetTypeEnum, rx_controlled: bool) -> i32 {
    use SheetTypeEnum as S;
    match t {
        S::LabelPatient | S::LabelCarrier | S::LabelReferral | S::LabelAppointment => 2,
        S::Rx if rx_controlled => 9,
        S::Rx => 5,
        S::Statement => 1,
        S::TreatmentPlan => 4,
        _ => 0,
    }
}

/// SheetPrintingJob.TryPrint's paper: label sheets print on paper their own size (1/100 inch), others on the
/// printer's.
pub fn paper_size(sheet: &Sheet) -> Option<(i32, i32)> {
    use SheetTypeEnum as S;
    let label = [S::LabelPatient, S::LabelCarrier, S::LabelAppointment, S::LabelReferral].contains(&sheet.sheet_type);
    (label && sheet.width > 0 && sheet.height > 0).then_some((sheet.width, sheet.height))
}

/// Where a print job goes (PrinterL.SetPrinter): the printer chosen for the situation on this computer, whether to
/// show the print dialog, and the file for a virtual printer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrintTarget {
    /// None: the Windows default printer.
    pub printer: Option<String>,
    pub prompt: bool,
    /// A virtual printer's output file (in the A to Z folder).
    pub file: Option<String>,
}

impl Session {
    /// The fields of a loaded sheet with its signatures' strokes, ready to lay out.
    pub fn sheet_print_fields(f: &Filled) -> Vec<PField> {
        f.fields
            .iter()
            .enumerate()
            .map(|(i, x)| PField { f: x.clone(), strokes: f.sigs.iter().find(|s| s.field == i).map(|s| s.strokes.clone()).unwrap_or_default() })
            .collect()
    }

    /// The loader for static image fields: the sheet images folder's file, or 24.3's built-in "Patient Info" picture.
    pub fn sheet_image_loader(&mut self) -> Box<dyn Fn(&SheetField) -> Option<Arc<image::RgbaImage>>> {
        let folder = self.sheet_image_folder().ok();
        Box::new(move |f: &SheetField| {
            if f.field_type != SheetFieldType::Image {
                // Patient images in sheets are not built here.
                return None;
            }
            if f.field_name == "Patient Info.gif" {
                return image::load_from_memory(crate::setup_sheets::PATIENT_INFO_GIF).ok().map(|i| Arc::new(i.to_rgba8()));
            }
            let folder = folder.as_ref()?;
            let path = crate::images::combine(&[folder, &f.field_name]);
            image::open(&path).ok().map(|i| Arc::new(i.to_rgba8()))
        })
    }

    /// The patient image fields' files (SheetDrawingJob's PatImage path): a document's file in the patient's A to Z
    /// folder, with the document (its crop, turn, flip and brightness/contrast are applied when drawn). With images in
    /// the database 24.3 finds no file and draws nothing. Mounts are drawn by [`Session::mount_bitmap`].
    pub fn sheet_pat_image_paths(&mut self, fields: &[SheetField]) -> Vec<(i64, String, Document)> {
        let atoz = match self.image_storage() {
            Ok(crate::images::Storage::LocalAtoZ(Some(p))) => p,
            _ => return vec![],
        };
        let mut out = vec![];
        for x in fields.iter().filter(|x| x.field_type == SheetFieldType::PatImage) {
            let Ok(n) = x.field_value.trim().parse::<i64>() else { continue };
            let Ok(Some(doc)) = self.db.select_one::<Document>(n) else { continue };
            let folder = self.db.rows("SELECT ImageFolder FROM patient WHERE PatNum = ?", (doc.pat_num,)).unwrap_or_default().first().map(|r| r[0].as_str().to_string()).unwrap_or_default();
            let letter = folder.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            let path = crate::images::combine(&[&atoz, &letter, &folder, &doc.file_name]);
            out.push((n, path, doc));
        }
        out
    }

    /// A loaded sheet's pages for the PDF or the printer.
    pub fn sheet_layout(&mut self, f: &Filled, mode: Mode) -> Doc {
        let base = self.sheet_image_loader();
        let paths = self.sheet_pat_image_paths(&f.fields);
        // "MountNum:" values: the mount drawn into one picture (MountHelper.GetBitmapOfMountFromDb).
        let mut mounts: Vec<(String, Arc<image::RgbaImage>)> = vec![];
        for x in f.fields.iter().filter(|x| x.field_type == SheetFieldType::PatImage) {
            if let Some(n) = x.field_value.trim().strip_prefix("MountNum:").and_then(|n| n.parse::<i64>().ok()) {
                if let Ok(Some(img)) = self.mount_bitmap(n) {
                    mounts.push((x.field_value.clone(), Arc::new(img)));
                }
            }
        }
        let loader = move |x: &SheetField| -> Option<Arc<image::RgbaImage>> {
            if x.field_type == SheetFieldType::PatImage {
                if let Some((_, img)) = mounts.iter().find(|(v, _)| *v == x.field_value) {
                    return Some(img.clone());
                }
                let n: i64 = x.field_value.trim().parse().ok()?;
                let (_, path, doc) = paths.iter().find(|(d, _, _)| *d == n)?;
                // ApplyDocumentSettingsToImage with all the document's settings (a DICOM file through its windowing).
                if crate::dicom::is_dicom_name(&doc.file_name) {
                    let bytes = std::fs::read(path).ok()?;
                    let raw = crate::mounts::decode_document(doc, &bytes)?;
                    let mut d = doc.clone();
                    d.windowing_min = 0;
                    d.windowing_max = 0;
                    return Some(Arc::new(crate::images::apply_document_settings(&d, &raw)));
                }
                return image::open(path).ok().map(|i| Arc::new(crate::images::apply_document_settings(doc, &i.to_rgba8())));
            }
            base(x)
        };
        // The sheet's grids (its procedure grids), measured and drawn as DrawFieldGridHelper draws them.
        let grids = |fld: &SheetField| f.grids.iter().find(|(n, _)| *n == fld.field_name).map(|(_, g)| g.clone());
        if f.sheet.sheet_type != SheetTypeEnum::ReferralLetter {
            return layout_with(&f.sheet, Self::sheet_print_fields(f), mode, &loader, &grids);
        }
        // A referral letter's special fields (DrawFieldSpecial): the tooth chart picture made when the letter was
        // made (none once reopened, as the picture isn't saved) and the legend.
        let chart = f.chart.clone();
        let legend = f.legend.unwrap_or([[0; 3]; 5]);
        let width = f.sheet.width;
        let special = |x: &SheetField, ops: &mut Vec<Op>, y_pos: i32| {
            if x.field_name == "toothChartLegend" {
                crate::treat_plan_print::draw_legend(ops, mode, x.y_pos, width, y_pos, &legend);
            }
            if x.field_name == "toothChart" {
                if let Some(img) = &chart {
                    crate::treat_plan_print::draw_scaled_image(ops, mode, x.x_pos, x.y_pos - y_pos, x.width, x.height, img);
                }
            }
        };
        layout_ex(&f.sheet, Self::sheet_print_fields(f), mode, &loader, &Extras { heights: &grids, draw: &grids, grid_x: &|_| None, special: &special })
    }

    /// The PDF button's file (SheetPrinting.CreatePdf) for a saved sheet as reloaded after saving.
    pub fn sheet_pdf(&mut self, f: &Filled) -> Vec<u8> {
        let doc = self.sheet_layout(f, Mode::Pdf);
        pdf::write(&doc, &f.sheet.description)
    }

    /// The PDF button's log entry (after the file is opened).
    pub fn sheet_pdf_log(&mut self, sheet: &Sheet) -> Result<()> {
        let text = format!("{} from {} pdf was created", sheet.description, crate::format::short_date_raw(sheet.date_time_sheet.date()));
        crate::security_log::write(&mut self.db, &self.user, EnumPermType::SheetEdit, sheet.pat_num, &text, 0)
    }

    /// PrinterL.SetPrinter: the printer set for the situation on this computer (Setup, Printers), falling back to the
    /// default situation's, when it's installed (`installed` lists this computer's printers).
    pub fn print_target(&mut self, situation: i32, installed: &[String]) -> Result<PrintTarget> {
        let name = std::env::var("COMPUTERNAME").unwrap_or_default().to_uppercase();
        let comp = self.db.select::<Computer>("", ())?.into_iter().find(|c| c.comp_name.to_uppercase() == name);
        let Some(comp) = comp else { return Ok(PrintTarget::default()) };
        let printers = self.db.select::<Printer>("WHERE ComputerNum = ?", (comp.computer_num,))?;
        let mut t = PrintTarget::default();
        let mut chosen: Option<Printer> = None;
        if let Some(pr) = printers.iter().find(|x| x.print_sit == 0) {
            t.prompt = pr.display_prompt;
            if installed.contains(&pr.printer_name) {
                t.printer = Some(pr.printer_name.clone());
            }
            chosen = Some(pr.clone());
        }
        if situation != 0 {
            if let Some(pr) = printers.iter().find(|x| x.print_sit == situation) {
                t.prompt = pr.display_prompt;
                if installed.contains(&pr.printer_name) {
                    t.printer = Some(pr.printer_name.clone());
                }
                chosen = Some(pr.clone());
            }
        }
        if let Some(pr) = chosen.filter(|x| x.is_virtual_printer) {
            let folder = match self.image_storage()? {
                crate::images::Storage::LocalAtoZ(Some(p)) => p,
                _ => return fail("Could not find the path for the AtoZ folder."),
            };
            let stamp = chrono::Local::now().format("%m_%d_%y_%-H_%M_%S_%3f").to_string();
            t.file = Some(crate::images::combine(&[folder.trim_end_matches(['\\', '/']), &format!("{stamp}.{}", pr.file_extension)]));
        }
        Ok(t)
    }

    /// The printing log entry PrinterL.SetPrinter writes once the printer is chosen.
    pub fn print_log(&mut self, pat_num: i64, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        crate::security_log::write(&mut self.db, &self.user, EnumPermType::Printing, pat_num, text, 0)
    }

    /// The sheet's print job description: "{description} sheet from {date} printed".
    pub fn sheet_print_text(sheet: &Sheet) -> String {
        format!("{} sheet from {} printed", sheet.description, crate::format::short_date_raw(sheet.date_time_sheet.date()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(t: SheetFieldType, y: i32, h: i32, value: &str) -> PField {
        PField {
            f: SheetField { field_type: t, x_pos: 50, y_pos: y, width: 300, height: h, font_name: "Arial".into(), font_size: 10.0, field_value: value.into(), ..Default::default() },
            strokes: vec![],
        }
    }

    #[test]
    fn pages_and_page_breaks() {
        let sheet = Sheet { sheet_type: SheetTypeEnum::PatientLetter, width: 850, height: 1100, ..Default::default() };
        let long = "word ".repeat(1500);
        let mut f = field(SheetFieldType::StaticText, 100, 20, &long);
        f.f.growth_behavior = GrowthBehaviorEnum::DownGlobal;
        let below = field(SheetFieldType::StaticText, 130, 20, "after");
        let doc = layout(&sheet, vec![f, below], Mode::Pdf, &|_| None);
        assert!(doc.pages.len() >= 2, "{}", doc.pages.len());
        // Every page's text stays above the bottom margin's line or on the next page.
        for pg in &doc.pages {
            assert!((pg.width - 612.0).abs() < 0.01 && (pg.height - 792.0).abs() < 0.01);
        }
        let texts: Vec<&TextRun> = doc.pages.iter().flat_map(|p| p.ops.iter()).filter_map(|o| if let Op::Text(t) = o { Some(t) } else { None }).collect();
        assert!(texts.iter().any(|t| t.text == "after"));
        // Single page sheets: one page and no margins.
        let rx = Sheet { sheet_type: SheetTypeEnum::Rx, width: 850, height: 550, ..Default::default() };
        let doc = layout(&rx, vec![field(SheetFieldType::StaticText, 500, 20, "x")], Mode::Pdf, &|_| None);
        assert_eq!(doc.pages.len(), 1);
    }

    #[test]
    fn text_lines_as_pdfsharp_places_them() {
        let mut ops = vec![];
        draw_text(&mut ops, Mode::Pdf, "Zzprint", "Arial", 12.0, false, [0, 0, 0], (100.0, 227.0, 225.0, 19.0), Align::Left);
        let Op::Text(t) = &ops[0] else { panic!() };
        // 24.3's PDF: 72.0, 174.3 (Arial's ascent 1854/2048 of the em below the line's top).
        assert!((t.x - 72.0).abs() < 0.01 && (t.y - 174.3).abs() < 0.02, "{t:?}");
        assert_eq!(print_situation(SheetTypeEnum::Rx, true), 9);
    }
}
