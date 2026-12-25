//! A grid on a sheet as 24.3 lays it out and draws it into a PDF: GridOD with IsForSheets (ComputeRows,
//! ComputeSheetSupplemental: each row's height from GDI+'s measuring times the font's line spacing factor, a title
//! and header where a statement's patient changes, rows pushed to the next page with the header repeated) and
//! SheetDrawingJob.DrawFieldGridHelper with GridOD's SheetDrawHeaderX / SheetDrawRowX / DrawStringX (text measured
//! with StringFormat.GenericTypographic, each line's baseline 10 points below the line's top).
use super::{draw_text, p, Align, Mode, Op, Rgb, TextRun};
use crate::sheets_fill::measure;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct Col {
    pub heading: String,
    pub width: i32,
    pub align: ColAlign,
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub cells: Vec<String>,
    /// GridRow.Tag: the patient, where statements split their accounts.
    pub tag: String,
    pub color: Rgb,
    pub bold: bool,
    /// The lower border's color (paramIsBorderBoldBottom), none for the grid line.
    pub lower_border: Option<Rgb>,
}

/// A row's place on the sheet (GridSheetRow).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SheetRow {
    pub y: i32,
    pub title: bool,
    pub header: bool,
    pub footer: bool,
    pub bottom: bool,
}

/// What a grid's title row shows (DrawFieldGridHelper draws titles by the grid's name).
#[derive(Clone, Debug)]
pub enum Title {
    /// StatementMain: the patient's name at the left, over the grid and 10 pixels left of it.
    Patient(Vec<String>),
    /// The payment plan grids: "Payment Plans" centered.
    Centered(String),
    None,
}

#[derive(Clone, Debug)]
pub struct Grid {
    /// The sheet field's name.
    pub name: String,
    /// GridOD.Title: the name, with ".Intermingled" or ".NotIntermingled" for a statement.
    pub title: String,
    pub cols: Vec<Col>,
    pub rows: Vec<Row>,
    pub font: String,
    pub size: f32,
    pub font_bold: bool,
    pub title_kind: Title,
    /// The footer's text (payment plan grids: the amount due), drawn right aligned under the last row.
    pub footer: Option<String>,
}

pub const HEIGHT_TITLE: i32 = 18;
pub const HEIGHT_HEADER: i32 = 15;
const GRIDLINE: Rgb = [220, 220, 220];
const SEPARATOR: Rgb = [120, 120, 120];
const BLACK: Rgb = [0, 0, 0];
/// The titles' and footer's font: 24.3 names an Arial font by its family's ToString ("[FontFamily: Name=Arial]"),
/// which neither GDI+ nor PdfSharp finds, so both use Microsoft Sans Serif.
const TITLE_FONT: &str = "Microsoft Sans Serif";

/// GridOD.LineSpacingForFont.
fn line_spacing_for_font(font: &str) -> f32 {
    match font.to_lowercase().as_str() {
        "arial" | "courier new" => 1.055,
        _ => 1.05,
    }
}

/// GridOD.ToPoints / p: the sheet's 100 dpi pixels in points, in double precision.
fn to_points(px: f64) -> f64 {
    px / 100.0 * 72.0
}

impl Grid {
    /// The font a grid uses: the field's, else GridOD's own (GenericSansSerif 8.5).
    pub fn font_for(field_font: &str, size: f32) -> (String, f32) {
        if field_font.trim().is_empty() {
            ("Microsoft Sans Serif".into(), 8.5)
        } else {
            (field_font.to_string(), size)
        }
    }

    pub fn width(&self) -> i32 {
        self.cols.iter().map(|c| c.width).sum()
    }

    fn col_x(&self, i: usize) -> i32 {
        self.cols[..i].iter().map(|c| c.width).sum()
    }

    /// ComputeRowHeightOne for sheets: the tallest cell's MeasureString height times the line spacing factor, cut
    /// to a pixel; at least the font's height when nearly empty.
    pub fn row_heights(&self) -> Vec<i32> {
        self.rows
            .iter()
            .map(|r| {
                let bold = self.font_bold || r.bold;
                let mut h = 0;
                for (j, c) in r.cells.iter().enumerate() {
                    let Some(col) = self.cols.get(j) else { continue };
                    let text: String = c.chars().take(4000).collect();
                    let t = measure::height_f(&text, &self.font, self.size, bold, col.width) * line_spacing_for_font(&self.font);
                    h = h.max(t.floor() as i32);
                }
                if h < 4 {
                    h = measure::font_height(&self.font, self.size, bold);
                }
                h
            })
            .collect()
    }

    /// ComputeSheetSupplemental: where each row lands for a grid at `sheet_y` (titles, headers, page breaks) and the
    /// grid's printed height (0 without rows).
    pub fn sheet_rows(&self, heights: &[i32], sheet_y: i32, page_height: i32, top: i32, bottom: i32) -> (Vec<SheetRow>, i32) {
        let mut out: Vec<SheetRow> = vec![];
        if self.rows.is_empty() {
            return (out, 0);
        }
        let t = self.title.as_str();
        let pay_grid = t.starts_with("StatementPayPlanOld")
            || t.starts_with("StatementPayPlan")
            || t.starts_with("StatementDynamicPayPlan")
            || t.starts_with("StatementPayPlanGrid")
            || t.starts_with("StatementInvoicePayment");
        let not_inter = t.starts_with("StatementMain.NotIntermingled");
        let (mut draw_title, mut draw_header, mut draw_footer) = (false, true, false);
        let mut y = sheet_y;
        let mut bottom_cur = page_height - bottom;
        while y > bottom_cur {
            bottom_cur += page_height - (top + bottom);
        }
        let mut print_height = 0;
        for i in 0..self.rows.len() {
            if i == 0 && (t.starts_with("TreatPlanBenefitsFamily") || t.starts_with("TreatPlanBenefitsIndividual") || pay_grid || not_inter) {
                draw_title = true;
            } else if not_inter && i > 0 && self.rows[i].tag != self.rows[i - 1].tag {
                y += 20;
                out[i - 1].bottom = true;
                draw_title = true;
                draw_header = true;
            }
            if i == self.rows.len() - 1 && pay_grid {
                draw_footer = true;
            }
            let need = y + heights[i] + if draw_title { HEIGHT_TITLE } else { 0 } + if draw_header { HEIGHT_HEADER } else { 0 } + if draw_footer { HEIGHT_TITLE } else { 0 };
            if need >= bottom_cur {
                if i > 0 {
                    out[i - 1].bottom = true;
                }
                y = bottom_cur + 1;
                bottom_cur += page_height - (top + bottom);
                draw_header = true;
            }
            out.push(SheetRow { y, title: draw_title, header: draw_header, footer: draw_footer, bottom: false });
            y += if draw_title { HEIGHT_TITLE } else { 0 };
            y += if draw_header { HEIGHT_HEADER } else { 0 };
            y += heights[i];
            y += if draw_footer { HEIGHT_TITLE } else { 0 };
            draw_title = false;
            draw_header = false;
            draw_footer = false;
            if i == self.rows.len() - 1 {
                out[i].bottom = true;
                print_height = y - sheet_y;
            }
        }
        (out, print_height)
    }

    /// GridOD.DrawStringX: `text` line by line in the box (points), each line as many characters as fit the box's
    /// width less 5 pixels (GenericTypographic), lines the font's height less half a pixel apart, baselines 10
    /// points below.
    #[allow(clippy::too_many_arguments)]
    fn draw_string(ops: &mut Vec<Op>, text: &str, font: &str, size: f32, bold: bool, color: Rgb, rect: (f64, f64, f64, f64), align: ColAlign) {
        let scale = 1.0 / to_points(1.0);
        let (bx, by, bw, bh) = ((scale * rect.0) as i32, (scale * rect.1) as i32, (scale * rect.2) as i32, (scale * rect.3) as i32);
        let _ = bx;
        let fit = (bw - 5) as f32;
        let ppl = measure::font_height(font, size, bold) as f32 - 0.5;
        let chars: Vec<char> = text.chars().collect();
        let face = super::font_of(font);
        let mut ix = 0usize;
        let mut idx = 0.0f32;
        while ix < chars.len() {
            if by as f32 + ppl * idx > (by + bh) as f32 {
                break;
            }
            let rest: String = chars[ix..].iter().collect();
            let n = measure::typographic_line_lengths(&rest, font, size, bold, fit).first().copied().unwrap_or(0);
            if n == 0 {
                break;
            }
            let sub: String = chars[ix..ix + n].iter().collect::<String>().replace(['\r', '\n'], "").replace('\t', "    ");
            ix += n;
            let w = super::text_width(&sub, &face, size, bold) as f64;
            let x = match align {
                ColAlign::Left => rect.0,
                ColAlign::Center => rect.0 - w / 2.0,
                ColAlign::Right => rect.0 - w,
            };
            let y = rect.1 + 10.0 + (ppl as f64 / scale) * idx as f64;
            if !sub.trim().is_empty() {
                ops.push(Op::Text(TextRun { x: x as f32, y: y as f32, size, font: face.clone(), bold, color, text: sub, clip: None, advances: None }));
            }
            idx += 1.0;
        }
    }

    fn line(ops: &mut Vec<Op>, x1: f64, y1: f64, x2: f64, y2: f64, color: Rgb) {
        ops.push(Op::Line { x1: x1 as f32, y1: y1 as f32, x2: x2 as f32, y2: y2 as f32, width: 1.0, color });
    }

    /// SheetDrawHeaderX.
    fn draw_header(&self, ops: &mut Vec<Op>, x: i32, y: i32) {
        let tp = |v: i32| to_points(v as f64);
        let w = self.width();
        ops.push(Op::Fill { x: tp(x) as f32, y: tp(y) as f32, w: tp(w) as f32, h: tp(HEIGHT_HEADER) as f32, color: [211, 211, 211], outline: None });
        Self::line(ops, tp(x), tp(y), tp(x + w), tp(y), [102, 102, 122]);
        for (i, c) in self.cols.iter().enumerate() {
            let cx = self.col_x(i);
            if i != 0 {
                Self::line(ops, tp(x + cx), tp(y), tp(x + cx), tp(y + HEIGHT_HEADER), BLACK);
            }
            let xf = x as f32 + (cx + c.width / 2) as f32;
            Self::draw_string(ops, &c.heading, "Microsoft Sans Serif", 8.5, true, BLACK, (to_points(xf as f64), tp(y - 3), 100.0, 100.0), ColAlign::Center);
        }
        ops.push(Op::Rect { x: tp(x) as f32, y: tp(y) as f32, w: tp(w) as f32, h: tp(HEIGHT_HEADER) as f32, width: 1.0, color: BLACK });
        Self::line(ops, tp(x), tp(y + HEIGHT_HEADER), tp(x + w), tp(y + HEIGHT_HEADER), BLACK);
    }

    /// SheetDrawRowX for a sheet grid.
    /// `field_bold`: the printer path (SheetDrawRow) keeps the field font's style; the PDF path (SheetDrawRowX) makes
    /// its cell font from the name and size only, so only bold rows are bold there.
    fn draw_row(&self, ops: &mut Vec<Op>, i: usize, h: i32, x: i32, y: i32, is_bottom: bool, field_bold: bool) {
        let tp = |v: i32| to_points(v as f64);
        let r = &self.rows[i];
        let w = self.width();
        ops.push(Op::Fill { x: tp(x + 1) as f32, y: tp(y + 1) as f32, w: tp(w) as f32, h: tp(h - 1) as f32, color: [255, 255, 255], outline: None });
        let lower = if i == self.rows.len() - 1 { SEPARATOR } else { r.lower_border.unwrap_or(GRIDLINE) };
        let bold = (field_bold && self.font_bold) || r.bold;
        for (j, c) in self.cols.iter().enumerate() {
            let cx = self.col_x(j);
            let right = cx + c.width;
            Self::line(ops, tp(x + right), tp(y + 1), tp(x + right), tp(y + 1 + h), GRIDLINE);
            let left = if j == 0 { x + cx } else { x + cx + 1 };
            Self::line(ops, tp(left), tp(y + 1 + h), tp(x + right), tp(y + 1 + h), lower);
            let Some(text) = r.cells.get(j) else { continue };
            let adj = match c.align {
                ColAlign::Left => 1.0,
                ColAlign::Center => c.width as f32 / 2.0,
                ColAlign::Right => (c.width - 2) as f32,
            };
            let vertical = y - 2;
            let mut horizontal = x + 1 + cx;
            let mut cell_w = c.width;
            if c.align == ColAlign::Right {
                horizontal -= 2;
                cell_w += 2;
            }
            let rect = (p(horizontal as f32 + adj) as f64, tp(vertical), tp(cell_w), tp(h));
            Self::draw_string(ops, text, &self.font, self.size, bold, r.color, rect, c.align);
        }
        // The outline's sides, and its bottom on the last row of a block (its left end a point low, as 24.3 draws it).
        Self::line(ops, tp(x), tp(y), tp(x), tp(y + h + 1), BLACK);
        Self::line(ops, tp(x + w), tp(y), tp(x + w), tp(y + h + 1), BLACK);
        if is_bottom {
            Self::line(ops, tp(x), tp(y + h) + 1.0, tp(x + w), tp(y + h + 1), BLACK);
        }
    }

    /// DrawFieldGridHelper for one PDF page: the rows that belong on the page starting `y_print` pixels into the
    /// sheet, with their titles, headers and footer. `field` is the grid's (x, y, width); `sheet_width` for the footer.
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub fn draw_page(&self, ops: &mut Vec<Op>, field: (i32, i32, i32), sheet_width: i32, page_height: i32, top: i32, bottom: i32, y_print: i32, printing: bool) {
        let heights = self.row_heights();
        let (rows, _) = self.sheet_rows(&heights, field.1, page_height, top, bottom);
        let (fx, _, fw) = field;
        let gw = self.width();
        for (i, sr) in rows.iter().enumerate() {
            if sr.y - top < y_print || sr.y - page_height + bottom > y_print {
                continue;
            }
            let y0 = sr.y - y_print;
            let mut adj = 0;
            if sr.title {
                match &self.title_kind {
                    Title::Patient(names) => {
                        let name = names.get(i).cloned().unwrap_or_default();
                        ops.push(Op::Fill { x: p((fx - 10) as f32), y: p((y0 - 1) as f32), w: p((gw + 10) as f32), h: p(HEIGHT_TITLE as f32), color: [255, 255, 255], outline: None });
                        draw_text(ops, Mode::Pdf, &name, TITLE_FONT, 10.0, true, BLACK, ((fx - 10) as f32, (y0 - 1) as f32, (gw + 10) as f32, HEIGHT_TITLE as f32), Align::Left);
                    }
                    Title::Centered(text) => {
                        // Given in pixels as if points, as 24.3 does.
                        ops.push(Op::Fill { x: fx as f32, y: (y0 - 1) as f32, w: gw as f32, h: HEIGHT_TITLE as f32, color: [255, 255, 255], outline: None });
                        draw_text(ops, Mode::Pdf, text, TITLE_FONT, 10.0, true, BLACK, (fx as f32, (y0 - 1) as f32, gw as f32, HEIGHT_TITLE as f32), Align::Center);
                    }
                    Title::None => {}
                }
                adj += HEIGHT_TITLE;
            }
            if sr.header {
                self.draw_header(ops, fx, y0 + adj);
                adj += HEIGHT_HEADER;
            }
            self.draw_row(ops, i, heights[i], fx, y0 + adj, sr.bottom, printing);
            adj += heights[i];
            if sr.footer {
                adj += 2;
                if let Some(text) = &self.footer {
                    let (rx, ry) = (sheet_width - fw - 60, y0 + adj);
                    ops.push(Op::Fill { x: p(rx as f32), y: p(ry as f32), w: p(fw as f32), h: p(HEIGHT_TITLE as f32), color: [255, 255, 255], outline: None });
                    draw_text(ops, Mode::Pdf, text, TITLE_FONT, 9.0, true, BLACK, (rx as f32, ry as f32, fw as f32, HEIGHT_TITLE as f32), Align::Right);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(tags: &[&str], title: &str) -> Grid {
        Grid {
            name: "StatementMain".into(),
            title: title.into(),
            cols: vec![Col { heading: "Date".into(), width: 75, align: ColAlign::Left }],
            rows: tags.iter().map(|t| Row { cells: vec!["12/01/2026".into()], tag: t.to_string(), ..Default::default() }).collect(),
            font: "Microsoft Sans Serif".into(),
            size: 8.5,
            font_bold: false,
            title_kind: Title::None,
            footer: None,
        }
    }

    #[test]
    fn statement_rows_split_by_patient_and_page() {
        // Each patient's rows get a title and header, 20 pixels below the last patient's.
        let g = grid(&["1", "1", "2"], "StatementMain.NotIntermingled");
        let h = vec![14, 14, 14];
        let (rows, ph) = g.sheet_rows(&h, 100, 1100, 40, 60);
        assert_eq!(rows.iter().map(|r| (r.y, r.title, r.header, r.bottom)).collect::<Vec<_>>(), vec![(100, true, true, false), (147, false, false, true), (181, true, true, true)]);
        assert_eq!(ph, 181 + 18 + 15 + 14 - 100);
        // A row that would cross the page's bottom margin starts the next page with the header again.
        let g = grid(&["1", "1"], "StatementMain.Intermingled");
        let (rows, _) = g.sheet_rows(&h[..2], 1010, 1100, 40, 60);
        assert_eq!((rows[0].y, rows[0].header), (1010, true));
        assert_eq!((rows[1].y, rows[1].header), (1041, true));
        assert!(rows[0].bottom);
        // No rows: nothing printed, no height (the payment plan grids shrink away).
        assert_eq!(grid(&[], "StatementPayPlanOld.NotIntermingled").sheet_rows(&[], 500, 1100, 40, 60).1, 0);
    }
}
