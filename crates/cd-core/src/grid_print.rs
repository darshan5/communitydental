//! A screen grid printed as 24.3's windows print theirs (a heading drawn by the window's PrintPage, then
//! GridOD.PrintPage): ODprintout's default margins (25, 25, 40, 40 hundredths of an inch), the heading centered in
//! Arial 13 bold with its sub-headings in Arial 10 bold, then the grid centered on the page when narrower than it, its
//! column headers on a light gray band (Microsoft Sans Serif 8.5 bold, centered), the rows in Microsoft Sans Serif 8.5
//! with their grid lines, and the header repeated at the top of each later page.
//!
//! A grid without a horizontal scroll bar stretches its last column to the control's width (GridOD.ComputeColumns:
//! Width - 2, less 17 for the vertical scroll bar, which shows by default): `stretch_last` gives that width.
use crate::sheets_fill::measure;
use crate::sheets_print::{draw_text, p, Align, Doc, Mode, Op, Page};

/// A column's text alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ColAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// What to print.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridPrint {
    /// The window's heading lines: (text, Arial size, bold). The first is the title (13 bold), the rest sub-headings.
    pub headings: Vec<(String, f32, bool)>,
    /// Pixels added under the headings before the grid (the windows add 20, or 15, or 25 with no sub-heading).
    pub gap: i32,
    /// (heading, width in pixels, alignment).
    pub columns: Vec<(String, i32, ColAlign)>,
    pub rows: Vec<Vec<String>>,
    pub landscape: bool,
    /// Margins in hundredths of an inch (left, top, right, bottom); None for ODprintout's default.
    pub margins: Option<(i32, i32, i32, i32)>,
    /// When set, the headings are centered on this x (in pixels) instead of the page's middle (FormSupplyOrders: 425).
    pub center_x: Option<i32>,
    /// How far each heading line moves down, when the window gives its own amounts (yPos+=20) instead of each
    /// line's height; empty for the heights.
    pub steps: Vec<i32>,
    /// A line drawn after the last row on the last page in Arial 10 bold, its right end this far right of the
    /// headings' center ("Total: $..." and "Total Referrals: ...").
    pub total_line: Option<(String, i32)>,
    /// Text drawn on a heading line with its right end at x=800 (Arial 10 bold), by heading line index: the ortho
    /// chart's date and page number.
    pub right_texts: Vec<(usize, String)>,
}

/// GridOD.ComputeColumns for a grid without a horizontal scroll bar: the last column takes what the other columns
/// leave of the control's width (less 2 for the border and 17 for the vertical scroll bar).
pub fn stretch_last(columns: &mut [(String, i32, ColAlign)], grid_width: i32) {
    let n = columns.len();
    if n == 0 {
        return;
    }
    let others: i32 = columns[..n - 1].iter().map(|c| c.1).sum();
    let w = grid_width - 2 - 17 - others;
    if w > 0 {
        columns[n - 1].1 = w;
    }
}

const FONT: &str = "Microsoft Sans Serif";
const SIZE: f32 = 8.5;
const HEADER_H: i32 = 15;
const GRIDLINE: [u8; 3] = [180, 180, 180];
const SEPARATOR: [u8; 3] = [0, 0, 0];

/// (int)Graphics.MeasureString(text, font).Height on the printer (1/100 inch, no hinting): `lines` lines at the font's
/// line spacing plus GDI+'s eighth of an em. A grid row is this tall (GridOD.ComputeRows measures with the printer's
/// Graphics), and the windows move down by it under a heading.
pub fn print_height(font_name: &str, size: f32, bold: bool, lines: i32) -> i32 {
    let em = size * 100.0 / 72.0;
    (measure::line_height(font_name, size, bold) * 100.0 / 96.0 * lines as f32 + em / 8.0).floor() as i32
}

impl GridPrint {
    /// The pages, in 100 dpi pixels (the printer's coordinates in .NET) drawn into points.
    pub fn doc(&self) -> Doc {
        self.render().0
    }

    /// How many rows are printed by the end of each page but the last (the page breaks).
    pub fn page_breaks(&self) -> Vec<usize> {
        self.render().1
    }

    fn render(&self) -> (Doc, Vec<usize>) {
        let mut breaks = vec![];
        let (pw, ph) = if self.landscape { (1100, 850) } else { (850, 1100) };
        let (ml, mt, mr, mb) = self.margins.unwrap_or((25, 40, 25, 40));
        let (left, top, right, bottom) = (ml, mt, pw - mr, ph - mb);
        let width = right - left;
        let center = self.center_x.unwrap_or(left + width / 2);
        let total: i32 = self.columns.iter().map(|c| c.1).sum();
        let x0 = if total < width { left + width / 2 - total / 2 } else { left };
        let mut pages: Vec<Page> = vec![];
        let mut ops: Vec<Op> = vec![];
        let mut y = top;
        for (i, (text, size, bold)) in self.headings.iter().enumerate() {
            let w = measure::gdi_advances(text, "Arial", *size, *bold).iter().sum::<f32>() * 100.0 / 72.0;
            let h = print_height("Arial", *size, *bold, 1);
            let x = center as f32 - w / 2.0;
            draw_text(&mut ops, Mode::Print, text, "Arial", *size, *bold, [0, 0, 0], (p(x), p(y as f32), p(w + 20.0), p(h as f32 + 4.0)), Align::Left);
            for (_, rt) in self.right_texts.iter().filter(|(k, _)| *k == i) {
                let rw = measure::gdi_advances(rt, "Arial", 10.0, true).iter().sum::<f32>() * 100.0 / 72.0;
                let rh = print_height("Arial", 10.0, true, 1);
                draw_text(&mut ops, Mode::Print, rt, "Arial", 10.0, true, [0, 0, 0], (p(800.0 - rw), p(y as f32), p(rw + 20.0), p(rh as f32 + 4.0)), Align::Left);
            }
            y += self.steps.get(i).copied().unwrap_or(h);
        }
        if !self.headings.is_empty() {
            y += self.gap;
        }
        let header = |ops: &mut Vec<Op>, y: i32| {
            ops.push(Op::Fill { x: p(x0 as f32), y: p(y as f32), w: p(total as f32), h: p(HEADER_H as f32), color: [211, 211, 211], outline: None });
            ops.push(Op::Rect { x: p(x0 as f32), y: p(y as f32), w: p(total as f32), h: p(HEADER_H as f32), width: 0.5, color: SEPARATOR });
            let mut x = x0;
            for (i, (h, w, _)) in self.columns.iter().enumerate() {
                if i > 0 {
                    ops.push(Op::Line { x1: p(x as f32), y1: p(y as f32), x2: p(x as f32), y2: p((y + HEADER_H) as f32), width: 0.5, color: SEPARATOR });
                }
                draw_text(ops, Mode::Print, h, FONT, SIZE, true, [0, 0, 0], (p(x as f32), p(y as f32), p(*w as f32), p(HEADER_H as f32)), Align::Center);
                x += w;
            }
        };
        header(&mut ops, y);
        y += HEADER_H;
        let n = self.rows.len();
        for (ri, r) in self.rows.iter().enumerate() {
            // A row as tall as its cell with the most lines (GridOD.ComputeRows measures each cell's text).
            let lines = r.iter().map(|c| c.trim_end_matches(['\r', '\n']).split('\n').count().max(1)).max().unwrap_or(1) as i32;
            let row_h = print_height(FONT, SIZE, false, lines);
            if y + row_h > bottom && y > top + HEADER_H {
                breaks.push(ri);
                pages.push(Page { width: p(pw as f32), height: p(ph as f32), ops: std::mem::take(&mut ops) });
                y = top;
                header(&mut ops, y);
                y += HEADER_H;
            }
            let mut x = x0;
            ops.push(Op::Line { x1: p(x0 as f32), y1: p(y as f32), x2: p(x0 as f32), y2: p((y + row_h) as f32), width: 0.5, color: GRIDLINE });
            for (i, (_, w, align)) in self.columns.iter().enumerate() {
                ops.push(Op::Line { x1: p((x + w) as f32), y1: p(y as f32), x2: p((x + w) as f32), y2: p((y + row_h) as f32), width: 0.5, color: GRIDLINE });
                let cell = r.get(i).cloned().unwrap_or_default();
                // Each line cut to what fits the column.
                let shown: String = cell
                    .trim_end_matches(['\r', '\n'])
                    .split('\n')
                    .map(|l| {
                        let l = l.trim_end_matches('\r');
                        l.chars().take(measure::fit_chars(l, FONT, SIZE, false, *w as f32).max(1)).collect::<String>()
                    })
                    .collect::<Vec<_>>()
                    .join("\r\n");
                let a = match align {
                    ColAlign::Left => Align::Left,
                    ColAlign::Center => Align::Center,
                    ColAlign::Right => Align::Right,
                };
                draw_text(&mut ops, Mode::Print, &shown, FONT, SIZE, false, [0, 0, 0], (p(x as f32), p(y as f32), p(*w as f32), p(row_h as f32)), a);
                x += w;
            }
            let lower = if ri + 1 == n { SEPARATOR } else { GRIDLINE };
            ops.push(Op::Line { x1: p(x0 as f32), y1: p((y + row_h) as f32), x2: p((x0 + total) as f32), y2: p((y + row_h) as f32), width: 0.5, color: lower });
            y += row_h;
        }
        if let Some((text, right)) = &self.total_line {
            let w = measure::gdi_advances(text, "Arial", 10.0, true).iter().sum::<f32>() * 100.0 / 72.0;
            let h = measure::font_height("Arial", 10.0, true);
            let x = (center + right) as f32 - w;
            draw_text(&mut ops, Mode::Print, text, "Arial", 10.0, true, [0, 0, 0], (p(x), p(y as f32), p(w + 20.0), p(h as f32 + 4.0)), Align::Left);
        }
        pages.push(Page { width: p(pw as f32), height: p(ph as f32), ops });
        (Doc { pages }, breaks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_split_and_repeat_the_header() {
        let g = GridPrint {
            headings: vec![("List".into(), 13.0, true)],
            gap: 20,
            columns: vec![("A".into(), 100, ColAlign::Left), ("B".into(), 60, ColAlign::Right)],
            rows: (0..200).map(|i| vec![format!("row {i}"), format!("{i}")]).collect(),
            ..Default::default()
        };
        let d = g.doc();
        assert!(d.pages.len() >= 3, "{}", d.pages.len());
    }
}
