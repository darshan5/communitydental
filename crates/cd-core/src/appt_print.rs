//! Printing the appointment book (the Appointments toolbar's Print): FormApptPrintSetup's options and
//! ControlApptPanel.PrintPage, which draws the day in pages of hours down and operatories across, each page with the
//! time bars on both sides, the provider bars, the operatory headers and the "Daily Appointments" title and page
//! number. The drawing is laid out in the printer's units (1/100 inch, as GDI+ prints) and written as points.
use crate::schedule::{pattern_showing, Block, Day, Span};
use crate::sheets_fill::measure;
use crate::sheets_print::{p, text_width, Doc, Op, Page, TextRun};
use crate::{fail, Result, Session};
use cd_model::{ApptStatus, ApptViewAlignment};
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};

/// ApptPrintColorBehavior.
pub const FULL_COLOR: i64 = 0;
pub const LESS_COLOR: i64 = 1;
pub const GRAYSCALE: i64 = 2;

/// PrintSituation.Appointments.
pub const PRINT_SITUATION: i32 = 8;

/// FormApptPrintSetup's boxes. `start`/`stop` are the hour combos' indexes (0 to 24, "12:00 AM" to "12:00 AM").
#[derive(Clone, Debug, PartialEq)]
pub struct PrintSetup {
    pub start: u32,
    pub stop: u32,
    pub font_size: String,
    pub cols: String,
    pub landscape: bool,
    pub color: i64,
}

/// The options PrintPage uses (PrintViewSetup's results).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrintOpts {
    pub start_hour: u32,
    pub stop_hour: u32,
    pub font_size: i32,
    pub cols: i32,
    pub landscape: bool,
    pub color: i64,
}

/// TimeSpan.ToShortTimeString for the combo items: 12:00 AM .. 11:00 PM, 12:00 AM.
pub fn hour_item(i: u32) -> String {
    let h = i % 24;
    let h12 = (h + 11) % 12 + 1;
    format!("{h12}:00 {}", if h < 12 { "AM" } else { "PM" })
}

fn pref_hour(v: &str) -> u32 {
    NaiveDateTime::parse_from_str(v.trim(), "%Y-%m-%d %H:%M:%S").map(|d| d.hour()).unwrap_or(0)
}

/// ValidNum's check: a whole number in range (an empty box is not a number).
fn valid_num(text: &str, min: i32, max: i32) -> bool {
    text.trim().parse::<i32>().is_ok_and(|v| v >= min && v <= max) && text == text.trim()
}

impl PrintSetup {
    /// ValidEntries.
    pub fn check(&self) -> Result<()> {
        let (start, stop) = (self.start % 24, self.stop % 24);
        if stop == start && stop != 0 && start != 0 {
            return fail("Start time must be different than stop time.");
        }
        if stop != 0 && stop < start {
            return fail("Start time cannot exceed stop time.");
        }
        if !valid_num(&self.cols, 0, 255) || !valid_num(&self.font_size, 2, 50) {
            return fail("Please fix data entry errors first.");
        }
        if self.cols.trim().parse::<i32>().unwrap_or(0) < 1 {
            return fail("Columns per page cannot be 0 or less.");
        }
        Ok(())
    }

    /// PrintViewSetup's results, once the entries are valid.
    pub fn opts(&self) -> PrintOpts {
        PrintOpts {
            start_hour: self.start % 24,
            stop_hour: self.stop % 24,
            font_size: self.font_size.trim().parse().unwrap_or(8),
            cols: self.cols.trim().parse().unwrap_or(1),
            landscape: self.landscape,
            color: self.color,
        }
    }
}

impl Session {
    /// FormApptPrintSetup_Load: the saved choices. A combo's last matching item is selected, so midnight shows as the
    /// last "12:00 AM".
    pub fn appt_print_setup_open(&mut self) -> Result<PrintSetup> {
        let start = pref_hour(&self.db.pref("ApptPrintTimeStart")?.unwrap_or_default());
        let stop = pref_hour(&self.db.pref("ApptPrintTimeStop")?.unwrap_or_default());
        let idx = |h: u32| if h == 0 { 24 } else { h };
        let color = self.db.pref("ApptPrintColorBehavior")?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        Ok(PrintSetup {
            start: idx(start),
            stop: idx(stop),
            font_size: self.db.pref("ApptPrintFontSize")?.unwrap_or_default(),
            cols: self.db.pref("ApptPrintColumnsPerPage")?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0).to_string(),
            landscape: self.db.pref("ApptPrintIsLandscape")?.as_deref() == Some("1"),
            color: if (0..=2).contains(&color) { color } else { 0 },
        })
    }

    /// PrintViewSetup's comparison with the saved choices ("Save the changes that were made?").
    pub fn appt_print_setup_changed(&mut self, s: &PrintSetup) -> Result<bool> {
        let saved = self.appt_print_setup_open()?;
        Ok(saved.start % 24 != s.start % 24
            || saved.stop % 24 != s.stop % 24
            || saved.font_size != s.font_size
            || saved.cols != s.cols
            || saved.color != s.color
            || saved.landscape != s.landscape)
    }

    fn set_pref_if(&mut self, name: &str, value: &str) -> Result<()> {
        if self.db.pref(name)?.as_deref() != Some(value) {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value, name))?;
        }
        Ok(())
    }

    /// SaveChanges: the times as today's date at the hour (PIn.DateT of the combo text), the rest as typed.
    pub fn appt_print_setup_save(&mut self, s: &PrintSetup) -> Result<()> {
        s.check()?;
        let today = chrono::Local::now().date_naive();
        let at = |h: u32| today.and_hms_opt(h % 24, 0, 0).unwrap().format("%Y-%m-%d %H:%M:%S").to_string();
        self.set_pref_if("ApptPrintTimeStart", &at(s.start))?;
        self.set_pref_if("ApptPrintTimeStop", &at(s.stop))?;
        self.set_pref_if("ApptPrintFontSize", &s.font_size)?;
        self.set_pref_if("ApptPrintColumnsPerPage", &s.cols.trim().parse::<i64>().unwrap_or(0).to_string())?;
        self.set_pref_if("ApptPrintIsLandscape", if s.landscape { "1" } else { "0" })?;
        self.set_pref_if("ApptPrintColorBehavior", &s.color.to_string())?;
        Ok(())
    }

    /// toolBarPrint_Click's job description, written as the Printing log entry once the printer is chosen.
    pub fn appt_print_title(date: NaiveDate) -> String {
        format!("Daily appointment view for {} printed", crate::format::short_date_raw(date))
    }
}

/// One page of the printout: the hours down and the operatory columns across it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PagePart {
    pub hour_begin: f32,
    pub hour_end: f32,
    pub col_start: usize,
    pub col_stop: usize,
}

/// The sizes PrintPage works with, in 1/100 inch.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub page_w: f32,
    pub page_h: f32,
    pub margin_x: f32,
    pub margin_y: f32,
    pub margin_w: f32,
    pub margin_h: f32,
    pub width_time: f32,
    pub width_prov: f32,
    pub widths_provs: f32,
    pub width_col: f32,
    pub height_line: f32,
    pub rows_per_hr: f32,
    pub header_h: f32,
}

pub const WIDTH_TIME: f32 = 37.0;
pub const WIDTH_PROV: f32 = 8.0;
const FONT: &str = "Microsoft Sans Serif";

/// PrintPage's sizes and the pages in print order (rows of hours, each across the operatories).
pub fn pages(day: &Day, o: &PrintOpts) -> (Metrics, Vec<PagePart>) {
    pages_for(day, o, false)
}

/// PrintPage's sizes and pages, for the day view or the week view (no provider bars, always one page across).
fn pages_for(day: &Day, o: &PrintOpts, weekly: bool) -> (Metrics, Vec<PagePart>) {
    let (page_w, page_h) = if o.landscape { (1100.0, 850.0) } else { (850.0, 1100.0) };
    let (mx, my) = (30.0, 65.0);
    let (mw, mh) = (page_w - 30.0 - 30.0, page_h - 65.0 - 40.0);
    let widths_provs = if weekly { 0.0 } else { WIDTH_PROV * day.prov_bars.len() as f32 };
    let width_main_one = mw - WIDTH_TIME * 2.0 - widths_provs;
    let cols = o.cols.max(1);
    let width_col = width_main_one / cols as f32;
    let height_line = measure::font_height(FONT, o.font_size as f32, false) as f32;
    let rows_per_hr = 60.0 / day.increment.max(1) as f32 * day.rows_per_incr.max(1) as f32;
    // ComputeHeightProvOpHeader: taller headers when an operatory's name is wider than its column (when printing the
    // week, ComputeColWidth makes that column the whole page's width over the operatories).
    let width_op = if weekly { width_main_one / day.columns.len().max(1) as f32 } else { width_col };
    let header_h = if day.columns.iter().any(|c| text_width(&c.name, FONT, 8.0, false) / 0.72 * 100.0 / 96.0 > width_op) { 27.0 } else { 16.0 };
    let m = Metrics { page_w, page_h, margin_x: mx, margin_y: my, margin_w: mw, margin_h: mh, width_time: WIDTH_TIME, width_prov: WIDTH_PROV, widths_provs, width_col, height_line, rows_per_hr, header_h };
    let start_hour = o.start_hour as i32;
    let mut stop_hour = o.stop_hour as i32;
    if stop_hour == 0 {
        stop_hour = 24;
    }
    let height_main_one = (mh - header_h) as i32;
    let ops = day.columns.len();
    let pages_across = ((ops as f64) / cols as f64).ceil() as usize;
    let mut d_hours = height_main_one as f64 / height_line as f64 / rows_per_hr as f64;
    let hours_per_page = d_hours.trunc().max(1.0) as i32;
    let pages_tall = (((stop_hour - start_hour) as f64 / hours_per_page as f64).max(1.0)).ceil() as usize;
    let mut total = pages_across * pages_tall;
    let pages_across = if weekly { 1 } else { pages_across };
    if weekly {
        total = pages_tall;
    }
    if d_hours < 1.0 && d_hours >= 0.5 {
        d_hours = 0.5;
    } else if d_hours < 0.5 && d_hours >= 0.25 {
        d_hours = 0.25;
    } else if d_hours < 0.25 && d_hours >= 0.2 {
        d_hours = 0.2;
    } else if d_hours < 0.2 {
        d_hours = 0.10;
    }
    if d_hours < 1.0 {
        total *= (1.0 / d_hours) as usize;
    }
    let mut out = vec![];
    let (mut row, mut col) = (0usize, 0usize);
    for printed in 0..total {
        let mut hour_begin = start_hour as f32 + (hours_per_page * row as i32) as f32;
        let mut hour_end = hour_begin + hours_per_page as f32;
        if d_hours < 1.0 {
            hour_begin = start_hour as f32 + (d_hours * row as f64) as f32;
            hour_end = hour_begin + d_hours as f32;
        }
        if hour_end > stop_hour as f32 {
            hour_end = stop_hour as f32;
        }
        let col_start = col * cols as usize;
        let col_stop = (col_start + cols as usize).min(ops);
        let (col_start, col_stop) = if weekly { (0, ops) } else { (col_start, col_stop) };
        out.push(PagePart { hour_begin, hour_end, col_start, col_stop });
        col += 1;
        if printed + 1 == pages_across * (row + 1) {
            row += 1;
            col = 0;
        }
    }
    (m, out)
}

type Rgb = [u8; 3];

fn c(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// DesaturateColor at 100%.
fn desaturate(x: Rgb) -> Rgb {
    let luma = (1.0 / 3.0f32) * x[0] as f32 + (1.0 / 3.0f32) * x[1] as f32 + (1.0 / 3.0f32) * x[2] as f32;
    let f = |v: u8| (v as f32 + (luma - v as f32)) as u8;
    [f(x[0]), f(x[1]), f(x[2])]
}

const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];
const LIGHT_GRAY: Rgb = [211, 211, 211];
const DARK_GRAY: Rgb = [169, 169, 169];
const DARK_SLATE: Rgb = [47, 79, 79];
const CONTROL: Rgb = [240, 240, 240];

/// Drawing in the printer's 1/100 inch onto a page in points, clipped to a box.
struct Pen<'a> {
    ops: &'a mut Vec<Op>,
    clip: [f32; 4],
}

impl Pen<'_> {
    fn inside(&self, x: f32, y: f32, w: f32, h: f32) -> Option<(f32, f32, f32, f32)> {
        let [cx, cy, cw, ch] = self.clip;
        let (x0, y0) = (x.max(cx), y.max(cy));
        let (x1, y1) = ((x + w).min(cx + cw), (y + h).min(cy + ch));
        (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
    }
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        if let Some((x, y, w, h)) = self.inside(x, y, w, h) {
            self.ops.push(Op::Fill { x: p(x), y: p(y), w: p(w), h: p(h), color, outline: None });
        }
    }
    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: Rgb) {
        let [cx, cy, cw, ch] = self.clip;
        // Horizontal and vertical lines are cut to the box; slanted ones are kept when both ends are inside.
        let (mut a, mut b, mut cc, mut d) = (x1, y1, x2, y2);
        if y1 == y2 {
            if y1 < cy || y1 > cy + ch {
                return;
            }
            a = a.max(cx).min(cx + cw);
            cc = cc.max(cx).min(cx + cw);
        } else if x1 == x2 {
            if x1 < cx || x1 > cx + cw {
                return;
            }
            b = b.max(cy).min(cy + ch);
            d = d.max(cy).min(cy + ch);
        } else if !(self.inside(x1.min(x2), y1.min(y2), (x2 - x1).abs().max(0.01), (y2 - y1).abs().max(0.01)).is_some()) {
            return;
        }
        if (a - cc).abs() < 0.001 && (b - d).abs() < 0.001 {
            return;
        }
        self.ops.push(Op::Line { x1: p(a), y1: p(b), x2: p(cc), y2: p(d), width: p(1.0), color });
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        self.line(x, y, x + w, y, color);
        self.line(x + w, y, x + w, y + h, color);
        self.line(x + w, y + h, x, y + h, color);
        self.line(x, y + h, x, y, color);
    }
    /// A HatchBrush fill: the back color, then diagonal lines of the fore color every 8 (or 4) units.
    fn hatch(&mut self, x: f32, y: f32, w: f32, h: f32, fore: Rgb, back: Rgb, step: f32, up: bool) {
        let Some((x, y, w, h)) = self.inside(x, y, w, h) else { return };
        self.fill(x, y, w, h, back);
        self.hatch_lines(x, y, w, h, fore, step, up);
    }
    /// The hatch's diagonal lines alone (a second direction makes HatchStyle.DiagonalCross).
    fn hatch_lines(&mut self, x: f32, y: f32, w: f32, h: f32, fore: Rgb, step: f32, up: bool) {
        let Some((x, y, w, h)) = self.inside(x, y, w, h) else { return };
        let mut t = -h;
        while t < w {
            // A line from the bottom (or top) edge rising to the right, cut to the box.
            let (x0, x1) = ((x + t).max(x), (x + t + h).min(x + w));
            if x1 > x0 {
                let (y0, y1) = if up { (y + h - (x0 - x - t), y + h - (x1 - x - t)) } else { (y + (x0 - x - t), y + (x1 - x - t)) };
                self.ops.push(Op::Line { x1: p(x0), y1: p(y0), x2: p(x1), y2: p(y1), width: p(1.0), color: fore });
            }
            t += step;
        }
    }
    /// Graphics.DrawString at a point: the text's top left (GDI+ adds a sixth of an em on the left), one line.
    fn text(&mut self, s: &str, x: f32, y: f32, size: f32, bold: bool, color: Rgb) {
        self.text_in(FONT, s, x, y, size, bold, color)
    }
    #[allow(clippy::too_many_arguments)]
    fn text_in(&mut self, font: &str, s: &str, x: f32, y: f32, size: f32, bold: bool, color: Rgb) {
        if s.trim().is_empty() {
            return;
        }
        let pad = size * 100.0 / 72.0 / 6.0;
        let asc = measure::ascent(font, bold) * size;
        let [cx, cy, cw, ch] = self.clip;
        self.ops.push(Op::Text(TextRun {
            x: p(x + pad),
            y: p(y) + asc,
            size,
            font: font.into(),
            bold,
            color,
            text: s.replace(['\r', '\n'], " "),
            clip: Some([p(cx), p(cy), p(cw), p(ch)]),
            advances: Some(measure::gdi_advances(s, font, size, bold)),
        }));
    }
    /// The text's width as DrawString lays it out at 100 dpi, without the padding.
    fn width(s: &str, size: f32, bold: bool) -> f32 {
        measure::gdi_advances(s, FONT, size, bold).iter().sum::<f32>() / 0.72
    }
    /// DrawString in a box (DrawStringWithSpacing): words wrapped to the width, one line every `line_h`.
    fn text_box(&mut self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, line_h: f32, color: Rgb) -> usize {
        let em_px_96 = size * 96.0 / 72.0;
        let _ = em_px_96;
        let text = s.replace("\r\n", "\n");
        let mut lines = 0usize;
        for para in text.split('\n') {
            // Lengths at the box width, measured at 96 dpi as the screen does (the printer draws the same breaks).
            let lens = measure::typographic_line_lengths(para, FONT, size, false, w * 96.0 / 100.0);
            let chars: Vec<char> = para.chars().collect();
            let mut at = 0usize;
            for n in lens {
                let line: String = chars[at..(at + n).min(chars.len())].iter().collect();
                at += n;
                let ly = y + lines as f32 * line_h;
                if ly >= y + h {
                    return lines;
                }
                self.text(line.trim_end(), x, ly, size, false, color);
                lines += 1;
            }
            if para.is_empty() {
                lines += 1;
            }
        }
        lines
    }
}

/// The book's main area for one page, drawn at its place on the page (SetBitmapMain with the page's translation
/// and clip): background, operatories' open time, provider strips, blockouts, grid lines, appointments.
fn draw_main(pen: &mut Pen, day: &Day, m: &Metrics, o: &PrintOpts, ox: f32, oy: f32) {
    let less = o.color == LESS_COLOR || o.color == GRAYSCALE;
    let gray = o.color == GRAYSCALE;
    let col = m.width_col;
    let row_h = m.height_line;
    let y_of = |minute: i64| oy + minute as f32 / day.increment.max(1) as f32 * day.rows_per_incr as f32 * row_h;
    let height_main = row_h * m.rows_per_hr * 24.0;
    let width_main = col * day.columns.len() as f32;
    pen.fill(ox, oy, width_main, height_main, if less { WHITE } else { CONTROL });
    // DrawMainBackground: closed where no provider is scheduled, open where one is, the holiday color on holidays.
    for (i, cl) in day.columns.iter().enumerate() {
        let x = ox + col * i as f32;
        let closed = c(day.colors.closed);
        if less {
            let fore = if gray { desaturate(closed) } else { closed };
            pen.hatch(x, oy, col, height_main, fore, WHITE, 8.0, true);
        } else {
            pen.fill(x, oy, col, height_main, if day.holiday { c(day.colors.holiday) } else { closed });
        }
        for s in &cl.open {
            pen.fill(x, y_of(s.start), col, y_of(s.end) - y_of(s.start), if less { WHITE } else { c(day.colors.open) });
        }
        for strip in &cl.strips {
            let shift = if strip.secondary { day.prov_bar_width } else { 0.0 };
            let color = if gray { desaturate(c(strip.color)) } else { c(strip.color) };
            pen.fill(x + shift, y_of(strip.span.start), day.prov_bar_width, y_of(strip.span.end) - y_of(strip.span.start), color);
        }
    }
    // DrawBlockouts (solid blockouts, as cdtest's SolidBlockouts): the type's color, a black line on top, the text.
    for b in &day.blockouts {
        let x = ox + col * b.column as f32 + day.prov_bar_width * 2.0;
        let (y0, y1) = (y_of(b.span.start), y_of(b.span.end));
        let w = col - 1.0 - day.prov_bar_width * 2.0;
        let back = c(b.color);
        match o.color {
            LESS_COLOR => pen.hatch(x, y0, w, y1 - y0, back, WHITE, 8.0, false),
            GRAYSCALE => pen.hatch(x, y0, w, y1 - y0, desaturate(back), WHITE, 8.0, false),
            _ => pen.fill(x, y0, w, y1 - y0, back),
        }
        pen.line(x, y0 + 1.0, x + w - 1.0, y0 + 1.0, BLACK);
        let tc = if gray { desaturate(c(day.colors.blockout_text)) } else { c(day.colors.blockout_text) };
        let clip = pen.clip;
        if let Some(inner) = pen.inside(x, y0, w, y1 - y0) {
            pen.clip = [inner.0, inner.1, inner.2, inner.3];
            pen.text_box(&b.text, x, y0, w, y1 - y0, o.font_size as f32, row_h, tc);
            pen.clip = clip;
        }
    }
    // DrawGridLinesMain.
    for i in 0..day.columns.len() {
        let x = ox + col * i as f32;
        pen.line(x, oy, x, oy + height_main, DARK_GRAY);
    }
    let mut yy = 0.0;
    while yy < height_main {
        pen.line(ox, oy + yy, ox + width_main, oy + yy, LIGHT_GRAY);
        yy += row_h * day.rows_per_incr.max(1) as f32;
    }
    let mut yy = 0.0;
    while yy < height_main {
        pen.line(ox, oy + yy - 1.0, ox + width_main, oy + yy - 1.0, LIGHT_GRAY);
        pen.line(ox, oy + yy, ox + width_main, oy + yy, BLACK);
        yy += row_h * m.rows_per_hr;
    }
    // DrawRedTimeLineMain: the time now, on any day's printout.
    let now = chrono::Local::now().time();
    let red = if gray { desaturate([255, 0, 0]) } else { [255, 0, 0] };
    let ny = oy + (now.num_seconds_from_midnight() as f32 / 3600.0) * row_h * m.rows_per_hr;
    pen.line(ox, ny, ox + width_main, ny, red);
    // DrawAppts.
    for b in &day.blocks {
        let start = b.start.hour() as i64 * 60 + b.start.minute() as i64;
        // PlaceAppointments: the column less 3 on the right, at the whole pixel; overlapping ones share the width.
        let width = if col < 5.0 { 0.0 } else { (col - 3.0) / b.lanes.max(1) as f32 };
        let x = ox + (col * b.column as f32 + width * b.lane as f32).round();
        let y0 = oy + ((start as f32 / day.increment.max(1) as f32) * row_h * day.rows_per_incr as f32).round();
        let h = b.minutes as f32 / day.increment.max(1) as f32 * row_h * day.rows_per_incr as f32;
        let clip = pen.clip;
        if let Some(inner) = pen.inside(x, y0, width + 1.0, h + 1.0) {
            pen.clip = [inner.0, inner.1, inner.2, inner.3];
            draw_appt(pen, day, o, b, x, y0, width, h, row_h);
            pen.clip = clip;
        }
    }
}

/// DrawOneAppt: the provider's time down the left, the view's elements on the right, the outline, the broken X.
#[allow(clippy::too_many_arguments)]
fn draw_appt(pen: &mut Pen, day: &Day, o: &PrintOpts, b: &Block, x: f32, y: f32, w: f32, h: f32, row_h: f32) {
    let complete = b.status == ApptStatus::Complete;
    let back = c(b.back_color);
    let fill_back = |pen: &mut Pen, bx: f32, bw: f32| match o.color {
        LESS_COLOR | GRAYSCALE if complete => {
            let fore = if o.color == GRAYSCALE { desaturate(back) } else { back };
            pen.hatch(bx, y, bw, h, fore, WHITE, 4.0, true);
        }
        LESS_COLOR | GRAYSCALE => pen.fill(bx, y, bw, h, WHITE),
        _ => pen.fill(bx, y, bw, h, back),
    };
    if w < 14.0 {
        fill_back(pen, x, w);
        pen.rect(x, y, w, h, BLACK);
        return;
    }
    let w_prov = day.prov_bar_width.min(w / 3.0);
    fill_back(pen, x + w_prov, w - w_prov);
    pen.fill(x, y, w_prov, h, WHITE);
    let shown = pattern_showing(&b.pattern, day.increment, day.rows_per_incr);
    let shown2 = pattern_showing(&b.pattern2, day.increment, day.rows_per_incr);
    let pc = |v: u32| if o.color == GRAYSCALE { desaturate(c(v)) } else { c(v) };
    for (i, ch) in shown.iter().enumerate() {
        let ry = y + i as f32 * row_h;
        if ry >= y + h {
            break;
        }
        let second = shown2.get(i) == Some(&'X');
        if *ch == 'X' && second {
            pen.fill(x, ry, w_prov, row_h, pc(b.prov_color));
            pen.fill(x + w_prov / 2.0, ry, w_prov / 2.0, row_h, pc(b.prov_color2));
        } else if *ch == 'X' {
            pen.fill(x, ry, w_prov, row_h, pc(b.prov_color));
        } else if second {
            pen.fill(x, ry, w_prov, row_h, pc(b.prov_color2));
        }
        if i % day.rows_per_incr.max(1) as usize == 0 {
            pen.line(x, ry, x + w_prov, ry, DARK_GRAY);
        }
    }
    pen.line(x + w_prov, y, x + w_prov, y + h, BLACK);
    let size = o.font_size as f32;
    let tc = |v: u32| if o.color == GRAYSCALE { desaturate(c(v)) } else { c(v) };
    let tx = x + w_prov + 1.0;
    let tw = w - w_prov - 1.0;
    let mut ty = y + 1.0;
    for e in b.elements.iter().filter(|e| e.align == ApptViewAlignment::Main) {
        if ty >= y + h {
            break;
        }
        if e.desc == "ConfirmedColor" {
            if let Some(cc) = b.confirmed_color {
                pen.fill(tx + 2.0, ty + 2.0, row_h - 4.0, row_h - 4.0, pc(cc));
            }
            ty += row_h;
            continue;
        }
        if !e.segments.is_empty() {
            let mut xx = tx;
            for (t, color) in &e.segments {
                let tw_ = Pen::width(t, size, false);
                if xx + tw_ > x + w && xx > tx {
                    xx = tx;
                    ty += row_h;
                }
                pen.text(t, xx, ty, size, false, tc(*color));
                xx += tw_;
            }
            ty += row_h;
            continue;
        }
        if e.text.is_empty() {
            continue;
        }
        let n = pen.text_box(&e.text, tx, ty, tw, y + h - ty, size, row_h, tc(e.color));
        ty += n.max(1) as f32 * row_h;
    }
    // Upper right and lower right: boxed letters and short items (filled with their color for the letter flags), the
    // confirmed circle, right to left or stacked, as the view says.
    for (align, from_bottom) in [(ApptViewAlignment::UR, false), (ApptViewAlignment::LR, true)] {
        let mut items: Vec<_> = b.elements.iter().filter(|e| e.align == align && e.desc != "ProcsColored" && !e.text.is_empty()).collect();
        if from_bottom {
            items.reverse();
        }
        let stack = if from_bottom { day.stack_lr } else { day.stack_ur };
        let mut xr = x + w - 1.0;
        let mut yr = if from_bottom { y + h - 1.0 - row_h } else { y };
        for e in items {
            if xr - w_prov < x || yr < y - 1.0 || yr + row_h > y + h + 1.0 {
                break;
            }
            let iw = if e.desc == "ConfirmedColor" {
                let d = row_h - 2.0;
                let (cx, cy) = (xr - row_h + d / 2.0, yr + 1.0 + d / 2.0);
                // The icon: a disc of the confirmation color (white for none), outlined in black.
                let fillc = b.confirmed_color.map_or(WHITE, |v| if o.color == GRAYSCALE { desaturate(c(v)) } else { c(v) });
                let mut yy = -d / 2.0;
                while yy < d / 2.0 {
                    let mid = yy + 0.25;
                    let half = ((d / 2.0) * (d / 2.0) - mid * mid).max(0.0).sqrt();
                    pen.fill(cx - half, cy + yy, half * 2.0, 0.5, fillc);
                    yy += 0.5;
                }
                let pts: Vec<(f32, f32)> = (0..=24).map(|k| {
                    let a = k as f32 / 24.0 * std::f32::consts::TAU;
                    (p(cx + d / 2.0 * a.cos()), p(cy + d / 2.0 * a.sin()))
                }).collect();
                let [ccx, ccy, ccw, cch] = pen.clip;
                pen.ops.push(Op::Strokes { strokes: vec![pts], width: p(1.0), color: BLACK, clip: [p(ccx), p(ccy), p(ccw), p(cch)] });
                row_h
            } else {
                let iw = (Pen::width(&e.text, size, false) + 4.0).max(5.0);
                let filled = matches!(e.desc.as_str(), "MedOrPremed[+]" | "HasIns[I]" | "InsToSend[!]" | "RecallPastDue[R]" | "Prophy/PerioPastDue[P]");
                pen.fill(xr - iw, yr + 1.0, iw, row_h - 1.0, if filled && o.color != GRAYSCALE { c(e.color) } else { WHITE });
                pen.text(&e.text, xr - iw + 2.0 - size * 100.0 / 72.0 / 6.0, yr + 1.0, size, false, if filled { BLACK } else { tc(e.color) });
                pen.rect(xr - iw, yr + 1.0, iw, row_h - 1.0, BLACK);
                iw
            };
            match stack {
                cd_model::ApptViewStackBehavior::Horizontal => xr -= iw + if e.desc == "ConfirmedColor" { 3.0 } else { 0.0 },
                _ => yr += if from_bottom { -row_h } else { row_h },
            }
        }
    }
    pen.rect(x, y, w, h, BLACK);
    if b.status == ApptStatus::Broken {
        pen.ops.push(Op::Line { x1: p(x + w_prov), y1: p(y + 1.0), x2: p(x + w - 1.0), y2: p(y + h - 1.0), width: p(1.0), color: BLACK });
        pen.ops.push(Op::Line { x1: p(x + w_prov), y1: p(y + h - 1.0), x2: p(x + w - 1.0), y2: p(y + 1.0), width: p(1.0), color: BLACK });
    }
}

/// The provider bars for one page (SetBitmapProvbars): closed, each provider's scheduled time, the time booked.
fn draw_provs(pen: &mut Pen, day: &Day, m: &Metrics, o: &PrintOpts, ox: f32, oy: f32) {
    let row_h = m.height_line;
    let height_main = row_h * m.rows_per_hr * 24.0;
    let y_of = |minute: i64| oy + minute as f32 / day.increment.max(1) as f32 * day.rows_per_incr as f32 * row_h;
    let closed = c(day.colors.closed);
    match o.color {
        LESS_COLOR => pen.hatch(ox, oy, m.widths_provs, height_main, closed, WHITE, 8.0, false),
        GRAYSCALE => pen.hatch(ox, oy, m.widths_provs, height_main, desaturate(closed), WHITE, 8.0, false),
        _ => pen.fill(ox, oy, m.widths_provs, height_main, closed),
    }
    for (i, bar) in day.prov_bars.iter().enumerate() {
        let x = ox + m.width_prov * i as f32;
        for s in &bar.open {
            pen.fill(x, y_of(s.start), m.width_prov, y_of(s.end) - y_of(s.start), if o.color == FULL_COLOR { c(day.colors.open) } else { WHITE });
        }
        for (k, &count) in bar.booked.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let start = k as i64 * day.increment;
            let r = Span { start, end: start + day.increment };
            let color = if o.color == GRAYSCALE { desaturate(c(bar.color)) } else { c(bar.color) };
            let color = if count > 2 { [60, 60, 60] } else { color };
            pen.fill(x + 1.0, y_of(r.start), m.width_prov - 1.0, y_of(r.end) - y_of(r.start), color);
            if count == 2 {
                pen.hatch(x + 1.0, y_of(r.start), m.width_prov - 1.0, y_of(r.end) - y_of(r.start), BLACK, color, 3.0, true);
            }
        }
    }
    let now = chrono::Local::now().time();
    let ny = oy + (now.num_seconds_from_midnight() as f32 / 3600.0) * row_h * m.rows_per_hr;
    let mut yy = 0.0;
    while yy < height_main {
        pen.line(ox, oy + yy, ox + m.widths_provs, oy + yy, LIGHT_GRAY);
        yy += row_h * day.rows_per_incr.max(1) as f32;
    }
    for i in 0..=day.prov_bars.len() {
        let x = ox + m.width_prov * i as f32;
        pen.line(x, oy, x, oy + height_main, DARK_GRAY);
    }
    pen.line(ox, ny, ox + m.widths_provs, ny, if o.color == GRAYSCALE { desaturate([255, 0, 0]) } else { [255, 0, 0] });
}

/// A time bar for one page (DrawTimebar): the hour lines and the times, right aligned on the left bar.
fn draw_timebar(pen: &mut Pen, day: &Day, m: &Metrics, o: &PrintOpts, ox: f32, oy: f32, is_left: bool) {
    let row_h = m.height_line;
    let height_main = row_h * m.rows_per_hr * 24.0;
    pen.fill(ox, oy, m.width_time, height_main, if o.color == FULL_COLOR { LIGHT_GRAY } else { WHITE });
    let step = row_h * m.rows_per_hr * day.rows_per_incr.max(1) as f32;
    let mut yy = 0.0;
    while yy < height_main {
        pen.line(ox, oy + yy - 1.0, ox + m.width_time, oy + yy - 1.0, LIGHT_GRAY);
        pen.line(ox, oy + yy, ox + m.width_time, oy + yy, DARK_SLATE);
        yy += step;
    }
    let rpi = day.rows_per_incr.max(1) as f32;
    for i in 0..24u32 {
        // Lans.GetShortTimeFormat: the culture's hour with lower case am/pm ("9am").
        let h12 = (i + 11) % 12 + 1;
        let s = format!("{h12}{}", if i < 12 { "am" } else { "pm" });
        let w = Pen::width(&s, 8.0, true) + 8.0 * 100.0 / 72.0 / 3.0;
        let x = if is_left { ox + m.width_time - w - 2.0 } else { ox + 1.0 };
        let hy = oy + i as f32 * row_h * m.rows_per_hr;
        pen.text(&s, x, hy + 2.0, 8.0, true, BLACK);
        let xm = if is_left { ox + m.width_time - 19.0 } else { ox + 1.0 };
        let marks: &[(&str, f32)] = match day.increment {
            5 => &[(":15", 3.0), (":30", 6.0), (":45", 9.0)],
            10 => &[(":10", 1.0), (":20", 2.0), (":30", 3.0), (":40", 4.0), (":50", 5.0)],
            _ => &[(":15", 1.0), (":30", 2.0), (":45", 3.0)],
        };
        for (label, k) in marks {
            pen.text(label, xm, hy + row_h * rpi * k + 1.0, 8.0, false, BLACK);
        }
    }
}

/// The pages of the day's printout, as PrintPage draws them.
pub fn layout(day: &Day, o: &PrintOpts) -> Doc {
    let (m, parts) = pages(day, o);
    let total = parts.len();
    let mut doc = Doc { pages: vec![] };
    for (n, part) in parts.iter().enumerate() {
        let mut ops: Vec<Op> = vec![];
        let src_y = part.hour_begin * m.height_line * m.rows_per_hr;
        let src_h = (part.hour_end - part.hour_begin) * m.height_line * m.rows_per_hr;
        let src_x = part.col_start as f32 * m.width_col;
        let src_w = (part.col_stop - part.col_start) as f32 * m.width_col;
        let top = m.margin_y + m.header_h;
        // Main.
        let dest_x = m.margin_x + m.width_time + m.widths_provs;
        let mut pen = Pen { ops: &mut ops, clip: [dest_x, top, src_w, src_h] };
        draw_main(&mut pen, day, &m, o, dest_x - src_x, top - src_y);
        // Provider bars and their header.
        if !day.prov_bars.is_empty() {
            let px = m.margin_x + m.width_time;
            pen.clip = [px, top, m.widths_provs, src_h];
            draw_provs(&mut pen, day, &m, o, px, top - src_y);
            pen.clip = [px, m.margin_y, m.widths_provs, m.header_h];
            for (i, bar) in day.prov_bars.iter().enumerate() {
                let x = px + m.width_prov * i as f32;
                // DrawProvBarsHeader: the provider's color, desaturated only for Grayscale.
                let color = if o.color == GRAYSCALE { desaturate(c(bar.color)) } else { c(bar.color) };
                pen.fill(x, m.margin_y, m.width_prov, m.header_h, color);
                pen.line(x, m.margin_y, x, m.margin_y + m.header_h, DARK_GRAY);
            }
        }
        // Operatory headers.
        pen.clip = [dest_x, m.margin_y, src_w, m.header_h];
        if o.color == FULL_COLOR {
            pen.fill(dest_x, m.margin_y, src_w, m.header_h, CONTROL);
        }
        for i in part.col_start..part.col_stop {
            let cl = &day.columns[i];
            let x = dest_x + (i - part.col_start) as f32 * m.width_col;
            if let Some(hc) = cl.header_color {
                pen.fill(x, m.margin_y, m.width_col, m.header_h, if o.color == FULL_COLOR { c(hc) } else { WHITE });
            }
            let w = Pen::width(&cl.name, 8.0, false) + 8.0 * 100.0 / 72.0 / 3.0;
            if w < m.width_col {
                pen.text(&cl.name, x + m.width_col / 2.0 - w / 2.0, m.margin_y + 2.0, 8.0, false, BLACK);
            } else {
                // Too wide: drawn in the cell, wrapped, from the left (the header is then 27 tall).
                let clip = pen.clip;
                if let Some(inner) = pen.inside(x, m.margin_y, m.width_col, m.header_h) {
                    pen.clip = [inner.0, inner.1, inner.2, inner.3];
                    pen.text_box(&cl.name, x, m.margin_y, m.width_col, m.header_h, 8.0, measure::font_height(FONT, 8.0, false) as f32, BLACK);
                    pen.clip = clip;
                }
            }
            pen.line(x, m.margin_y, x, m.margin_y + m.header_h, DARK_GRAY);
        }
        // Time bars.
        pen.clip = [m.margin_x, top, m.width_time, src_h];
        draw_timebar(&mut pen, day, &m, o, m.margin_x, top - src_y, true);
        let rx = dest_x + src_w;
        pen.clip = [rx, top, m.width_time, src_h];
        draw_timebar(&mut pen, day, &m, o, rx, top - src_y, false);
        // DrawPrintingHeaderFooter.
        pen.clip = [0.0, 0.0, m.page_w, m.page_h];
        // Arial, centred by MeasureString's width (which includes GDI+'s padding).
        let mw_ = |s: &str, size: f32, bold: bool| measure::gdi_advances(s, "Arial", size, bold).iter().sum::<f32>() / 0.72 + size * 100.0 / 72.0 / 3.0;
        let title = "Daily Appointments";
        pen.text_in("Arial", title, m.page_w / 2.0 - mw_(title, 12.0, true) / 2.0, 25.0, 12.0, true, BLACK);
        let date = format!("{}   {}", weekday(day.date), crate::format::short_date_raw(day.date));
        pen.text_in("Arial", &date, m.page_w / 2.0 - mw_(&date, 8.0, false) / 2.0, 45.0, 8.0, false, BLACK);
        let page = format!("{} / {}", n + 1, total);
        pen.text_in("Arial", &page, m.page_w / 2.0 - mw_(&page, 8.0, false) / 2.0, m.page_h - 35.0, 8.0, false, BLACK);
        doc.pages.push(Page { width: p(m.page_w), height: p(m.page_h), ops });
    }
    doc
}

mod week;
pub use week::layout_week;

fn weekday(d: NaiveDate) -> &'static str {
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][d.weekday().num_days_from_monday() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(start: u32, stop: u32, font: &str, cols: &str) -> PrintSetup {
        PrintSetup { start, stop, font_size: font.into(), cols: cols.into(), landscape: true, color: 0 }
    }

    #[test]
    fn checks_follow_form_appt_print_setup() {
        assert!(setup(24, 23, "8", "10").check().is_ok());
        assert_eq!(setup(8, 8, "8", "10").check().unwrap_err().0, "Start time must be different than stop time.");
        assert!(setup(24, 24, "8", "10").check().is_ok(), "midnight to midnight");
        assert_eq!(setup(9, 8, "8", "10").check().unwrap_err().0, "Start time cannot exceed stop time.");
        assert!(setup(9, 24, "8", "10").check().is_ok(), "stop at midnight");
        assert_eq!(setup(8, 17, "1", "10").check().unwrap_err().0, "Please fix data entry errors first.");
        assert_eq!(setup(8, 17, "8", "").check().unwrap_err().0, "Please fix data entry errors first.");
        assert_eq!(setup(8, 17, "8", "0").check().unwrap_err().0, "Columns per page cannot be 0 or less.");
        assert_eq!(hour_item(0), "12:00 AM");
        assert_eq!(hour_item(13), "1:00 PM");
        assert_eq!(hour_item(24), "12:00 AM");
    }

    #[test]
    fn pages_split_hours_down_and_operatories_across() {
        let mut day = Day { increment: 10, rows_per_incr: 1, ..Default::default() };
        for i in 0..12 {
            day.columns.push(crate::schedule::Column { op_num: i, name: format!("Op{i}"), abbrev: String::new(), header_color: None, open: vec![], strips: vec![] });
        }
        let o = PrintOpts { start_hour: 0, stop_hour: 23, font_size: 8, cols: 10, landscape: true, color: 0 };
        let (m, parts) = pages(&day, &o);
        // 8pt Microsoft Sans Serif: Font.Height 13; 6 rows an hour; (850-105-16)/13/6 = 9.3 hours a page.
        assert_eq!(m.height_line, 13.0);
        assert_eq!(parts.len(), 2 * 3, "2 across, 23 hours / 9 = 3 down");
        assert_eq!(parts[0], PagePart { hour_begin: 0.0, hour_end: 9.0, col_start: 0, col_stop: 10 });
        assert_eq!(parts[1], PagePart { hour_begin: 0.0, hour_end: 9.0, col_start: 10, col_stop: 12 });
        assert_eq!(parts[5], PagePart { hour_begin: 18.0, hour_end: 23.0, col_start: 10, col_stop: 12 });
    }
}
