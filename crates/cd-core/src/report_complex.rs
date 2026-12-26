//! A printed report laid out the way 24.3's ReportComplex and its print preview (FormReportComplex) lay one out: a
//! report header (title, sub-titles and any text placed in it), query tables (a group title, column headings, the
//! rows and a total under each number column), and a report footer, on pages of 1/100 inch with margins of 30 left
//! and 50 top and bottom. The rules followed:
//!
//! - AddTitle and AddSubTitle measure their text (Graphics.MeasureString on a 96 dpi screen, in 1/100 inch) and center
//!   it 30 left of the page's middle (50 in landscape); each sub-title goes under the lowest header object.
//! - QueryObject.AddColumn: the heading in the column font one point smaller and bold, number columns right aligned
//!   with "n", date columns with "d"; the heading's height is the pixel height MeasureString gives (a heading whose
//!   text is changed afterwards gets its height in 1/100 inch plus 2, as ReportObject.StaticText does).
//! - Row heights (QueryObject.CalculateRowHeights): the tallest shown cell of the row, its MeasureString height times
//!   100/96, blank cells not counted; wrapped to the column width only with the ReportsWrapColumns preference.
//! - Printing (FormReportComplex.pagePrinter): the report header on the first page; the query centered on the page
//!   when it is centered; the group title and headings on every page the table reaches; a row that does not fit
//!   (or the last row, with the totals under it) goes to the next page; the totals (bold, measured on the page)
//!   then a 20 gap; the report footer where the table ended when the page has room left.
//! - Text is drawn as Graphics.DrawString draws it into its box: GDI+'s padding of a sixth of an em at the sides,
//!   lines wrapped to the box, centered or bottom aligned by the lines' measured height, clipped to the box. Cells are drawn
//!   one unit right and down in a box one unit shorter.
use crate::report_daily::n2;
use crate::sheets_fill::measure;
use crate::sheets_print::{p, Doc, Op, Page, TextRun};
use chrono::{Datelike, NaiveDate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HAlign {
    Near,
    Center,
    Far,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

/// ContentAlignment: vertical, then horizontal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Align(pub VAlign, pub HAlign);

pub const TOP_LEFT: Align = Align(VAlign::Top, HAlign::Near);
pub const TOP_CENTER: Align = Align(VAlign::Top, HAlign::Center);
pub const TOP_RIGHT: Align = Align(VAlign::Top, HAlign::Far);
pub const MIDDLE_LEFT: Align = Align(VAlign::Middle, HAlign::Near);
pub const MIDDLE_CENTER: Align = Align(VAlign::Middle, HAlign::Center);
pub const MIDDLE_RIGHT: Align = Align(VAlign::Middle, HAlign::Far);

impl Align {
    /// ContentAlignment's name, for the layout dump.
    pub fn name(&self) -> String {
        let v = match self.0 {
            VAlign::Top => "Top",
            VAlign::Middle => "Middle",
            VAlign::Bottom => "Bottom",
        };
        let h = match self.1 {
            HAlign::Near => "Left",
            HAlign::Center => "Center",
            HAlign::Far => "Right",
        };
        format!("{v}{h}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub name: String,
    pub size: f32,
    pub bold: bool,
    /// FontStyle.Underline (a group title: IsUnderlined).
    pub underline: bool,
}

impl Font {
    pub fn new(name: &str, size: f32, bold: bool) -> Font {
        Font { name: name.into(), size, bold, underline: false }
    }
    /// new Font("Tahoma",9), ReportComplex's default.
    pub fn tahoma(size: f32, bold: bool) -> Font {
        Font::new("Tahoma", size, bold)
    }
}

/// Graphics.MeasureString(text, font[, width]) on a 96 dpi screen: (width, height) in pixels. `width` 0 for no
/// wrapping. No text measures as nothing.
pub fn measure_string(text: &str, font: &Font, width: i32) -> (f32, f32) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let wrap = if width > 0 { width } else { 1_000_000 };
    let em = font.size * 96.0 / 72.0;
    let mut start = 0usize;
    let chars: Vec<char> = text.chars().collect();
    let mut w = 0.0f32;
    for n in measure::line_lengths(text, &font.name, font.size, font.bold, wrap as f32) {
        let line: String = chars[start..(start + n).min(chars.len())].iter().filter(|c| **c != '\r' && **c != '\n').collect();
        start += n;
        let adv = measure::gdi_advances(&line, &font.name, font.size, font.bold);
        let lw: f32 = adv.iter().take(line.trim_end().chars().count()).sum::<f32>() * 96.0 / 72.0;
        w = w.max(lw);
    }
    let mut w = w + em / 3.0;
    if width > 0 {
        w = w.min(width as f32);
    }
    (w, measure::height_f(text, &font.name, font.size, font.bold, wrap))
}

/// A text object: its box (x, y, width, height in 1/100 inch, from its section's top left), text, font and alignment.
#[derive(Clone, Debug, PartialEq)]
pub struct TextObj {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub text: String,
    pub font: Font,
    pub align: Align,
}

impl TextObj {
    pub fn new(name: &str, (x, y): (i32, i32), (w, h): (i32, i32), text: &str, font: &Font, align: Align) -> TextObj {
        TextObj { name: name.into(), x, y, w, h, text: text.into(), font: font.clone(), align }
    }
}

/// FieldValueType: how a column shows its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColKind {
    Str,
    /// Parsed as a date and shown with "d"; blank before 1880.
    Date,
    /// Parsed as a number (blank or not a number as 0) and shown with "n"; totaled under the column.
    Num,
    /// PIn.Long(...).ToString(): a whole number, left aligned, not totaled.
    Int,
    /// "X" when true.
    Bool,
    /// The age from a birth date.
    Age,
}

impl ColKind {
    /// FieldValueType's name and the default StringFormat AddColumn gives it, for the layout dump.
    fn names(&self) -> (&'static str, &'static str) {
        match self {
            ColKind::Str => ("String", ""),
            ColKind::Date => ("Date", "d"),
            ColKind::Num => ("Number", "n"),
            ColKind::Int => ("Integer", ""),
            ColKind::Bool => ("Boolean", ""),
            ColKind::Age => ("Age", ""),
        }
    }
}

/// SummaryOrientation: where a summary label sits relative to the column's total.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SummaryOrientation {
    North,
    South,
    West,
    East,
}

/// AddGroupSummaryField: a label (MiddleRight, ending where the column's heading starts) and the summed value
/// (MiddleLeft, at the heading), both moved down by the offset; printed under the last part of a split query only.
/// The value is given already summed over the query groups (FormReportComplex.GetGroupSummaryValue) and formatted.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupSummary {
    pub label: TextObj,
    pub text: TextObj,
    pub offset_x: i32,
    pub offset_y: i32,
    /// The DataField summed (may be a column of the data table not shown).
    pub data_field: String,
    /// AddGroupSummaryField's formatString ("c0"), shown in the layout dump.
    pub fmt: String,
}

/// AddLine(name, GroupHeader, Horizontal, position, Black, thickness, percent, offsetX, offsetY): a horizontal line
/// as wide as `percent` of the page, centered on the page, drawn with the column headings (North: at their top).
#[derive(Clone, Debug, PartialEq)]
pub struct HLine {
    pub name: String,
    /// How many headings were added before it (its place among the GroupHeader objects).
    pub at: usize,
    pub thickness: f32,
    pub percent: i32,
    pub offset_x: i32,
    pub offset_y: i32,
}

/// A column: its heading (GroupHeader), its cells' box (Detail, the height is unused) and its kind. A number column
/// has a total (GroupFooter) of the footer height given.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub data_field: String,
    pub header: TextObj,
    pub detail: TextObj,
    pub kind: ColKind,
    pub footer_h: Option<i32>,
    /// GetColumnDetail(field).StringFormat set after AddColumn ("t", "C"), shown in the layout dump.
    pub fmt: Option<String>,
    /// AddColumn's formatString for the total ("n0"); None: "n".
    pub footer_fmt: Option<String>,
}

/// A QueryObject filled from a table: rows of raw text, one cell per column.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub title: TextObj,
    /// AddInitialHeader: the query's own title above the first part of a split query, two points larger.
    pub initial_title: Option<TextObj>,
    pub summaries: Vec<GroupSummary>,
    /// AddSummaryLabel: (the column it labels, where it goes, the label) in the group footer beside the column's total.
    pub labels: Vec<(String, SummaryOrientation, TextObj)>,
    /// IsLastSplit: the group summaries print under this part (every query that is not split, and the last part of
    /// one that is).
    pub last_split: bool,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
    pub centered: bool,
    pub width: i32,
    /// The rows hold the cells as shown already (formatted, duplicates suppressed) rather than raw values.
    pub shown: bool,
    /// AddLine: lines drawn with the column headings.
    pub lines: Vec<HLine>,
}

impl Query {
    /// new QueryObject(title, table, font: Tahoma 9, isCentered): the group title measured (plus 2 each way).
    pub fn new(title: &str, centered: bool) -> Query {
        Query::with_font(title, centered, &Font::tahoma(9.0, false))
    }

    /// new QueryObject(title, ..., font): the group title in the given font (the AddQuery overloads that take one).
    pub fn with_font(title: &str, centered: bool, font: &Font) -> Query {
        let font = font.clone();
        let (w, h) = measure_string(title, &font, 0);
        // The Group Title is IsUnderlined: drawn with FontStyle.Underline added.
        let ufont = Font { underline: true, ..font.clone() };
        Query {
            title: TextObj::new("Group Title", (0, 0), ((w / 96.0 * 100.0 + 2.0) as i32, (h / 96.0 * 100.0 + 2.0) as i32), title, &ufont, MIDDLE_LEFT),
            initial_title: None,
            summaries: vec![],
            labels: vec![],
            last_split: true,
            columns: vec![],
            rows: vec![],
            centered,
            width: 0,
            shown: false,
            lines: vec![],
        }
    }

    /// AddInitialHeader(title, font): the title in its font two points larger, above the group title.
    pub fn add_initial_header(&mut self, title: &str) {
        let f = &self.title.font;
        let font = Font { name: f.name.clone(), size: f.size + 2.0, bold: f.bold, underline: true };
        let (w, h) = measure_string(title, &font, 0);
        self.initial_title = Some(TextObj::new("Initial Group Title", (0, 0), ((w / 96.0 * 100.0 + 2.0) as i32, (h / 96.0 * 100.0 + 2.0) as i32), title, &font, MIDDLE_LEFT));
    }

    /// GetGroupTitle().StaticText = text (SubmitQueries naming a split part): setting the text measures the box
    /// again (ReportObject.CalculateNewSize).
    pub fn set_title(&mut self, text: &str) {
        let (w, h) = measure_string(text, &self.title.font, 0);
        self.title.w = (w / 96.0 * 100.0 + 2.0) as i32;
        self.title.h = (h / 96.0 * 100.0 + 2.0) as i32;
        self.title.text = text.into();
    }

    /// AddGroupSummaryField(label, column, dataField, Sum, groups, Black, font, offsetX, offsetY) with its value as
    /// shown (ToString("c") when no StringFormat is given).
    #[allow(clippy::too_many_arguments)]
    pub fn add_group_summary(&mut self, label: &str, column: &str, data_field: &str, value: &str, font: &Font, offset_x: i32, offset_y: i32) {
        let head = self.columns.iter().find(|c| c.data_field == column).map(|c| (c.header.x, c.header.y)).unwrap_or((0, 0));
        let (w, h) = measure_string(label, font, 0);
        let size = ((w / 96.0 * 100.0 + 2.0) as i32, (h / 96.0 * 100.0 + 2.0) as i32);
        self.summaries.push(GroupSummary {
            label: TextObj::new(&format!("{column}GroupSummaryLabel"), (head.0 - size.0, 0), size, label, font, Align(VAlign::Middle, HAlign::Far)),
            text: TextObj::new(&format!("{column}GroupSummaryText"), head, (0, 0), value, font, MIDDLE_LEFT),
            offset_x,
            offset_y,
            data_field: data_field.into(),
            fmt: String::new(),
        });
    }

    /// AddSummaryLabel(column, text, orientation, hasWordWrap: false, font): a label beside the column's total, in the
    /// total's alignment, sized by MeasureString (1/100 inch, plus 2).
    pub fn add_summary_label(&mut self, column: &str, text: &str, orientation: SummaryOrientation, font: &Font) {
        let (x, w, align) = self.columns.iter().find(|c| c.data_field == column).map(|c| (c.detail.x, c.detail.w, TOP_RIGHT)).unwrap_or((0, 0, TOP_RIGHT));
        let (mw, mh) = measure_string(text, font, 0);
        let size = ((mw / 96.0 * 100.0 + 2.0) as i32, (mh / 96.0 * 100.0 + 2.0) as i32);
        let at = match orientation {
            SummaryOrientation::West => x - size.0,
            SummaryOrientation::East => x + size.0 + w,
            _ => x,
        };
        self.labels.push((column.into(), orientation, TextObj::new(&format!("{column}Label"), (at, 0), size, text, font, align)));
    }

    /// QueryObject.AddColumn.
    pub fn add_column(&mut self, data_field: &str, width: i32, kind: ColKind, font: &Font) {
        let header_font = Font::new(&font.name, font.size - 1.0, true);
        let footer_font = Font::new(&font.name, font.size, true);
        let align = if kind == ColKind::Num { TOP_RIGHT } else { TOP_LEFT };
        let max = (width as f32 / 96.0 * 100.0 + 2.0) as i32;
        let hh = measure_string(data_field, &header_font, max).1 as i32;
        let dh = measure_string(data_field, font, max).1 as i32;
        let fh = measure_string(data_field, &footer_font, max).1 as i32;
        let x = self.columns.iter().map(|c| c.header.x + c.header.w).max().unwrap_or(0).max(0);
        self.width += width;
        self.columns.push(Column {
            data_field: data_field.into(),
            header: TextObj::new(&format!("{data_field}Header"), (x, 0), (width, hh), data_field, &header_font, align),
            detail: TextObj::new(&format!("{data_field}Detail"), (x, 0), (width, dh), "", font, align),
            kind,
            footer_h: (kind == ColKind::Num).then_some(fh),
            fmt: None,
            footer_fmt: None,
        });
    }

    fn col_mut(&mut self, data_field: &str) -> &mut Column {
        self.columns.iter_mut().find(|c| c.data_field == data_field).expect("column")
    }

    /// GetColumnHeader(field).StaticText = text: the heading's height measured again (1/100 inch, plus 2).
    pub fn set_header_text(&mut self, data_field: &str, text: &str) {
        let c = self.col_mut(data_field);
        let h = measure_string(text, &c.header.font, 0).1;
        c.header.text = text.into();
        c.header.h = (h / 96.0 * 100.0 + 2.0) as i32;
    }

    /// GetColumnDetail(field).StringFormat = fmt.
    /// AddColumn(..., formatString): the cells' and the total's format.
    pub fn set_column_format(&mut self, data_field: &str, fmt: &str) {
        let c = self.col_mut(data_field);
        c.fmt = Some(fmt.into());
        c.footer_fmt = Some(fmt.into());
    }

    /// AddLine in the GroupHeader, horizontal at its top (LinePosition.North).
    pub fn add_header_line(&mut self, name: &str, thickness: f32, percent: i32, offset_x: i32, offset_y: i32) {
        self.lines.push(HLine { name: name.into(), at: self.columns.len(), thickness, percent, offset_x, offset_y });
    }

    pub fn set_detail_format(&mut self, data_field: &str, fmt: &str) {
        self.col_mut(data_field).fmt = Some(fmt.into());
    }

    pub fn set_header_align(&mut self, data_field: &str, align: Align) {
        self.col_mut(data_field).header.align = align;
    }

    pub fn set_detail_align(&mut self, data_field: &str, align: Align) {
        self.col_mut(data_field).detail.align = align;
    }

    /// GetColumnDetail(field).Font = font: the box's height measured again from its (empty) text, as
    /// ReportObject.CalculateNewSize does for a Detail object.
    pub fn set_detail_font(&mut self, data_field: &str, font: &Font) {
        let d = &mut self.col_mut(data_field).detail;
        d.font = font.clone();
        d.h = (measure_string(&d.text, font, 0).1 / 96.0 * 100.0 + 2.0) as i32;
    }

    /// GetDisplayString: a cell as shown.
    pub fn display(&self, row: usize, col: usize) -> String {
        let raw = self.rows[row].get(col).map(String::as_str).unwrap_or("");
        if self.shown {
            return raw.to_string();
        }
        match self.columns[col].kind {
            ColKind::Str | ColKind::Age => raw.to_string(),
            ColKind::Bool => if matches!(raw.trim(), "1" | "True" | "true") { "X".into() } else { String::new() },
            ColKind::Date => match parse_date(raw) {
                Some(d) if d.year() > 1880 => crate::format::short_date_raw(d),
                _ => String::new(),
            },
            ColKind::Num => n2(parse_double(raw)),
            ColKind::Int => raw.trim().parse::<i64>().unwrap_or(0).to_string(),
        }
    }

    /// The total under a number column (ReportObject.GetSummaryValue).
    pub fn total(&self, col: usize) -> f64 {
        self.rows.iter().map(|r| parse_double(r.get(col).map(String::as_str).unwrap_or(""))).sum()
    }

    /// QueryObject.CalculateRowHeights.
    pub fn row_heights(&self, wrap: bool) -> Vec<i32> {
        (0..self.rows.len())
            .map(|i| {
                let mut h = 0;
                for (k, c) in self.columns.iter().enumerate() {
                    let raw = self.rows[i].get(k).map(String::as_str).unwrap_or("");
                    if raw.trim().is_empty() {
                        continue;
                    }
                    let shown = self.display(i, k);
                    let ch = (measure_string(&shown, &c.detail.font, if wrap { c.detail.w } else { 0 }).1 * (100.0 / 96.0)) as i32;
                    h = h.max(ch);
                }
                h
            })
            .collect()
    }

    fn header_height(&self) -> i32 {
        self.columns.iter().map(|c| c.header.h).max().unwrap_or(0)
    }

    /// The group summary labels (each with its offset), the tallest total and the gap: what the last row needs
    /// under it.
    fn footer_needed(&self) -> i32 {
        let labels: i32 = self.summaries.iter().map(|s| s.label.h + s.offset_y).sum();
        labels + self.columns.iter().filter_map(|c| c.footer_h).max().unwrap_or(0) + GROUP_FOOTER_BUFFER
    }

    fn title_objs(&self) -> Vec<&TextObj> {
        self.initial_title.iter().chain(std::iter::once(&self.title)).collect()
    }
}

const GROUP_FOOTER_BUFFER: i32 = 20;

/// PIn.Double with the en-US culture: blank or not a number is 0; thousands separators allowed.
pub fn parse_double(t: &str) -> f64 {
    let s = t.trim().replace(',', "");
    if s.is_empty() {
        return 0.0;
    }
    if let Some(inner) = s.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        return inner.parse::<f64>().map(|v| -v).unwrap_or(0.0);
    }
    s.parse().unwrap_or(0.0)
}

/// PIn.DateT with the en-US culture, for the dates the windows' grids show (M/d/yyyy) or a database date.
fn parse_date(t: &str) -> Option<NaiveDate> {
    let t = t.trim();
    let first = t.split(' ').next().unwrap_or("");
    NaiveDate::parse_from_str(first, "%m/%d/%Y").ok().or_else(|| NaiveDate::parse_from_str(first, "%Y-%m-%d").ok())
}

/// A ReportComplex: its sections' objects and heights, and its queries.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub landscape: bool,
    pub header: Vec<TextObj>,
    pub header_h: i32,
    pub footer: Vec<TextObj>,
    pub footer_h: i32,
    pub queries: Vec<Query>,
    /// The page footer's objects (AddPageFooterText) and height, printed at the bottom of every page.
    pub page_footer: Vec<TextObj>,
    pub page_footer_h: i32,
    /// AddPageNum: "Page n" at the left of the page footer in this box.
    pub page_num: Option<TextObj>,
    /// Where PageNum sits among the page footer's objects (it is listed before the texts added after it).
    pub page_num_at: usize,
    /// AddGridLines: light gray boxes around each cell.
    pub grid_lines: bool,
    /// ReportName (the Printing log entry's text and the Export file name).
    pub name: String,
}

impl Report {
    /// new ReportComplex(hasGridLines: false, isLandscape).
    pub fn new(landscape: bool) -> Report {
        Report { landscape, header: vec![], header_h: 0, footer: vec![], footer_h: 0, queries: vec![], page_footer: vec![], page_footer_h: 0, page_num: None, page_num_at: 0, grid_lines: false, name: String::new() }
    }

    fn center_x(&self, w: i32) -> i32 {
        let x = if self.landscape { 1100 / 2 - 50 } else { 850 / 2 - 30 };
        x - w / 2
    }

    /// AddTitle: centered at the top; the header 10 taller than the title.
    pub fn add_title(&mut self, name: &str, text: &str, font: &Font) {
        let (w, h) = measure_string(text, font, 0);
        let size = ((w / 96.0 * 100.0 + 2.0) as i32, (h / 96.0 * 100.0) as i32);
        let x = self.center_x(size.0);
        self.header.push(TextObj::new(name, (x, 0), size, text, font, MIDDLE_CENTER));
        self.header_h = size.1 + 10;
    }

    /// AddSubTitle: centered under the lowest header object.
    pub fn add_subtitle(&mut self, name: &str, text: &str, font: &Font, padding: i32) {
        let (w, h) = measure_string(text, font, 0);
        let size = ((w / 96.0 * 100.0 + 2.0) as i32, (h / 96.0 * 100.0) as i32);
        let x = self.center_x(size.0);
        let y = self.header.iter().map(|o| o.y + o.h).filter(|v| *v > 0).max().unwrap_or(0);
        self.header.push(TextObj::new(name, (x, y + padding), size, text, font, MIDDLE_CENTER));
        self.header_h += size.1 + padding;
    }

    /// SubmitQueries: tables with no rows are left out.
    pub fn add_query(&mut self, q: Query) {
        if !q.rows.is_empty() {
            self.queries.push(q);
        }
    }

    /// AddPageNum(font): a 150-wide box at the left of the page footer; the footer at least that tall.
    pub fn add_page_num(&mut self, font: &Font) {
        let h = (measure_string("anytext", font, 0).1 / 96.0 * 100.0 + 2.0) as i32;
        if self.page_footer_h == 0 {
            self.page_footer_h = h;
        }
        self.page_num = Some(TextObj::new("PageNum", (0, 0), (150, h), "", font, MIDDLE_LEFT));
        self.page_num_at = self.page_footer.len();
    }

    /// AddFooterText: the page width less 50 each side, under the report footer's last object.
    pub fn add_footer_text(&mut self, name: &str, text: &str, font: &Font, padding: i32, align: Align) {
        let w = if self.landscape { 1100 - 100 } else { 850 - 100 };
        let h = (measure_string(text, font, 0).1 / 96.0 * 100.0 + 2.0) as i32;
        let y = self.footer.iter().map(|o| o.y + o.h).max().unwrap_or(0).max(0);
        self.footer.push(TextObj::new(name, (50, y + padding), (w, h), text, font, align));
        self.footer_h += h + padding;
    }

    /// AddPageFooterText: as AddFooterText, in the page footer.
    pub fn add_page_footer_text(&mut self, name: &str, text: &str, font: &Font, padding: i32, align: Align) {
        let w = if self.landscape { 1100 - 100 } else { 850 - 100 };
        let h = (measure_string(text, font, 0).1 / 96.0 * 100.0 + 2.0) as i32;
        let y = self.page_footer.iter().chain(self.page_num.iter()).map(|o| o.y + o.h).max().unwrap_or(0).max(0);
        self.page_footer.push(TextObj::new(name, (50, y + padding), (w, h), text, font, align));
        self.page_footer_h += h + padding;
    }

    fn paper(&self) -> (i32, i32) {
        if self.landscape {
            (1100, 850)
        } else {
            (850, 1100)
        }
    }

    /// The pages as printed (or previewed), with the row heights wrapped when `wrap` (ReportsWrapColumns).
    pub fn doc(&self, wrap: bool) -> Doc {
        Doc { pages: self.print(wrap).into_iter().map(|(ops, _)| self.page(ops)).collect() }
    }

    fn page(&self, ops: Vec<Op>) -> Page {
        let (w, h) = self.paper();
        Page { width: p(w as f32), height: p(h as f32), ops }
    }

    /// The pages, each with the drawn objects listed for the layout dump.
    fn print(&self, wrap: bool) -> Vec<(Vec<Op>, Vec<String>)> {
        let (pw, ph) = self.paper();
        let (left, top, bottom) = (30, 50, 50);
        let printable = ph - top - bottom;
        let y_limit = ph - bottom;
        // maxGridCellHeight (the first page's, the smallest): no cell taller than a page holds.
        let max_cell = printable - self.footer_h - self.header_h;
        let heights: Vec<Vec<i32>> = self.queries.iter().map(|q| q.row_heights(wrap).into_iter().map(|h| h.min(max_cell)).collect()).collect();
        let mut st = State { header_done: false, done: false, rows_printed: 0, printed: vec![false; self.queries.len()], rem: 0 };
        let mut pages = vec![];
        while !st.done && pages.len() < 500 {
            let mut ops = vec![];
            let mut log = vec![];
            let x = left;
            let mut y = top;
            if !st.header_done {
                for o in &self.header {
                    draw_obj(&mut ops, &mut log, o, (x + o.x) as f32, (y + o.y) as f32, o.w as f32, o.h as f32, o.align);
                }
                y += self.header_h;
                st.header_done = true;
                if self.header_h > printable {
                    st.done = true;
                    pages.push((ops, log));
                    break;
                }
            }
            st.rem = y_limit - y - self.page_footer_h;
            y += self.print_queries(&mut st, &heights, &mut ops, &mut log, pw, x, y);
            if st.rem - self.footer_h > 0 {
                for o in &self.footer {
                    draw_obj(&mut ops, &mut log, o, (x + o.x) as f32, (y + o.y) as f32, o.w as f32, o.h as f32, o.align);
                }
                st.done = true;
            }
            // The page footer, at the bottom of every page.
            if self.page_footer_h > 0 || self.page_num.is_some() {
                let fy = y_limit - self.page_footer_h;
                for o in &self.page_footer {
                    draw_obj(&mut ops, &mut log, o, (x + o.x) as f32, (fy + o.y) as f32, o.w as f32, o.h as f32, o.align);
                }
                if let Some(o) = &self.page_num {
                    let pn = TextObj { text: format!("Page {}", pages.len() + 1), ..o.clone() };
                    draw_obj(&mut ops, &mut log, &pn, (x + o.x) as f32, (fy + o.y) as f32, o.w as f32, o.h as f32, o.align);
                }
            }
            pages.push((ops, log));
        }
        pages
    }

    /// PrintQuerySection: the queries not printed yet; the section's height.
    #[allow(clippy::too_many_arguments)]
    fn print_queries(&self, st: &mut State, heights: &[Vec<i32>], ops: &mut Vec<Op>, log: &mut Vec<String>, pw: i32, x0: i32, y0: i32) -> i32 {
        let mut x = x0;
        let mut y = y0;
        let mut height = 0;
        for (qi, q) in self.queries.iter().enumerate() {
            if st.printed[qi] {
                continue;
            }
            if q.centered {
                x = pw / 2 - q.width / 2;
            }
            let rh = &heights[qi];
            let n = q.rows.len();
            // Group title.
            if st.rem > 0 && st.rows_printed < n {
                let h = 'title: {
                    let titles = q.title_objs();
                    if titles.iter().map(|o| o.h).sum::<i32>() + q.header_height() + rh[0] > st.rem {
                        st.rem = 0;
                        break 'title 0;
                    }
                    let mut th = 0;
                    for o in titles {
                        if o.h > st.rem {
                            st.rem = 0;
                            break 'title 0;
                        }
                        // The initial title only above the part's first rows.
                        if st.rows_printed > 0 && o.name == "Initial Group Title" {
                            continue;
                        }
                        draw_obj(ops, log, o, (x + o.x) as f32, (y + th + o.y) as f32, o.w as f32, o.h as f32, TOP_CENTER);
                        th += o.h;
                    }
                    st.rem -= th;
                    th
                };
                y += h;
                height += h;
            }
            // Column headings.
            if st.rem > 0 && st.rows_printed < n {
                let h = 'head: {
                    for l in &q.lines {
                        let length = pw * l.percent / 100;
                        let lx = l.offset_x + pw / 2 - length / 2;
                        let ly = y + l.offset_y;
                        ops.push(Op::Line { x1: p(lx as f32), y1: p(ly as f32), x2: p((lx + length) as f32), y2: p(ly as f32), width: p(l.thickness), color: [0, 0, 0] });
                    }
                    let mut tallest = 0;
                    for c in &q.columns {
                        if c.header.h > st.rem {
                            st.rem = 0;
                            break 'head 0;
                        }
                        let o = &c.header;
                        draw_obj(ops, log, o, (x + o.x) as f32, (y + o.y) as f32, o.w as f32, o.h as f32, TOP_CENTER);
                        tallest = tallest.max(o.h);
                    }
                    st.rem -= tallest;
                    tallest
                };
                y += h;
                height += h;
            }
            // Rows.
            if st.rem > 0 {
                let mut h = 0;
                let mut broke = false;
                for i in st.rows_printed..n {
                    if rh[i] > st.rem {
                        st.rem = 0;
                        broke = true;
                        break;
                    }
                    if st.rows_printed == n - 1 {
                        let need = q.footer_needed();
                        if need + rh[n - 1] > st.rem {
                            st.rem = 0;
                            broke = true;
                            break;
                        }
                    }
                    for (k, c) in q.columns.iter().enumerate() {
                        let o = &c.detail;
                        if self.grid_lines {
                            // DrawRectangle(LightGray, Rectangle.Round(layoutRect)).
                            ops.push(Op::Rect { x: p((x + o.x) as f32), y: p(y as f32), w: p(o.w as f32), h: p(rh[i] as f32), width: p(1.0), color: [211, 211, 211] });
                        }
                        let align = if c.kind == ColKind::Num { TOP_RIGHT } else { o.align };
                        let text = q.display(i, k);
                        let cell = TextObj { text, ..o.clone() };
                        draw_obj(ops, log, &cell, (x + o.x + 1) as f32, (y + 1) as f32, o.w as f32, (rh[i] - 1) as f32, align);
                    }
                    st.rows_printed += 1;
                    y += rh[i];
                    st.rem -= rh[i];
                    h += rh[i];
                }
                if !broke && st.rows_printed == n {
                    st.rows_printed = 0;
                    st.printed[qi] = true;
                }
                height += h;
            }
            // Totals, then the group summaries.
            if st.rem > 0 && st.rows_printed < n {
                let mut add = 0;
                let mut yy = y;
                for (k, c) in q.columns.iter().enumerate() {
                    if c.kind != ColKind::Num {
                        continue;
                    }
                    let font = Font::new(&c.detail.font.name, c.detail.font.size, true);
                    let text = match c.footer_fmt.as_deref() {
                        Some(f) if f.starts_with('n') && f.len() > 1 => crate::report_daily::num_fmt(q.total(k), f[1..].parse().unwrap_or(2)),
                        _ => n2(q.total(k)),
                    };
                    let th = measure_string(&text, &font, c.detail.w).1 * 100.0 / 96.0;
                    let o = TextObj::new(&format!("{}Footer", c.data_field), (c.detail.x, 0), (c.detail.w, th as i32), &text, &font, TOP_RIGHT);
                    draw_obj(ops, log, &o, (x + o.x + 1) as f32, (y + 1) as f32, o.w as f32, th - 1.0, TOP_RIGHT);
                    add = th as i32;
                }
                for (_, _, l) in &q.labels {
                    draw_obj(ops, log, l, (x + l.x) as f32, (y + l.y) as f32, l.w as f32, l.h as f32, l.align);
                }
                let mut cut = false;
                for s in &q.summaries {
                    // Each object must fit (the value's box is empty until it is filled in).
                    if s.label.h > st.rem {
                        cut = true;
                        break;
                    }
                    if !q.last_split {
                        continue;
                    }
                    let l = &s.label;
                    draw_obj(ops, log, l, (x + l.x + s.offset_x) as f32, (yy + l.y + s.offset_y) as f32, l.w as f32, l.h as f32, l.align);
                    let (mw, mh) = measure_string(&s.text.text, &s.text.font, 0);
                    let head_w = q.columns.iter().find(|c| c.header.x == s.text.x).map_or(0, |c| c.header.w);
                    let tw = ((mw * 100.0 / 96.0) as i32 + 2).max(head_w);
                    let th = (mh * 100.0 / 96.0) as i32 + 2;
                    let t = &s.text;
                    draw_obj(ops, log, t, (x + t.x + s.offset_x) as f32, (yy + t.y + s.offset_y) as f32, tw as f32, th as f32, t.align);
                    add += th;
                    yy += th + s.offset_y;
                }
                if cut {
                    st.rem = 0;
                    break;
                }
                add += GROUP_FOOTER_BUFFER;
                st.rem -= add;
                y += add;
                height += add;
            }
            if st.rem <= 0 {
                break;
            }
        }
        height
    }

    /// The report's objects and sections, the row heights and each page's drawn text with its box, one per line,
    /// in the form the reference program prints.
    pub fn dump(&self, wrap: bool) -> String {
        let mut out = vec![];
        out.push(format!("S|ReportHeader|{}", self.header_h));
        out.push(format!("S|ReportFooter|{}", self.footer_h));
        if self.page_footer_h > 0 {
            out.push(format!("S|PageFooter|{}", self.page_footer_h));
        }
        let obj = |o: &TextObj| format!("{}|{},{}|{}x{}|{}|{}", o.name, o.x, o.y, o.w, o.h, o.align.name(), o.text.replace("\r\n", "\\n").replace('\n', "\\n"));
        for o in &self.header {
            out.push(format!("O|ReportHeader|{}", obj(o)));
        }
        for o in &self.footer {
            out.push(format!("O|ReportFooter|{}", obj(o)));
        }
        for o in &self.page_footer {
            out.push(format!("O|PageFooter|{}", obj(o)));
        }
        if let Some(o) = &self.page_num {
            out.push(format!("O|PageFooter|{}", obj(o)));
        }
        for q in &self.queries {
            out.push(format!("Q|{}|{}", q.width, q.rows.len()));
            out.push(format!("O|GroupTitle|{}", obj(&q.title)));
            for c in &q.columns {
                out.push(format!("O|GroupHeader|{}", obj(&c.header)));
            }
            for c in &q.columns {
                out.push(format!("O|Detail|{}", obj(&c.detail)));
            }
            for c in &q.columns {
                if let Some(h) = c.footer_h {
                    out.push(format!("O|GroupFooter|{}Footer|{},0|{}x{}|TopRight|{}", c.data_field, c.detail.x, c.detail.w, h, c.data_field));
                }
            }
            out.push(format!("H|{}", q.row_heights(wrap).iter().map(|h| h.to_string()).collect::<Vec<_>>().join(",")));
        }
        let pages = self.print(wrap);
        out.push(format!("P|{}", pages.len()));
        for (i, (_, log)) in pages.iter().enumerate() {
            for l in log {
                out.push(format!("T|{}|{l}", i + 1));
            }
        }
        out.join("\n")
    }
}

impl Report {
    /// The layout as the reference program prints the report a FormRp* window built (RptDailyRef with
    /// RPT_LAYOUT): landscape, name, sections, every object with its font, each query's objects with their
    /// FieldValueType and StringFormat, the row heights and the page count.
    pub fn layout_dump(&self, wrap: bool) -> String {
        fn font(f: &Font) -> String {
            format!("{} {}{}", f.name, f.size, if f.bold { " B" } else { "" })
        }
        let obj = |sect: &str, o: &TextObj| format!("O|{sect}|{}|{},{}|{}x{}|{}|{}|{}", o.name, o.x, o.y, o.w, o.h, o.align.name(), o.text.replace("\r\n", "\\n").replace('\n', "\\n"), font(&o.font));
        let mut out = vec![format!("L|{}", self.landscape as i32), format!("N|{}", self.name)];
        out.push(format!("S|ReportHeader|{}", self.header_h));
        out.push(format!("S|ReportFooter|{}", self.footer_h));
        if self.page_footer_h > 0 {
            out.push(format!("S|PageFooter|{}", self.page_footer_h));
        }
        for o in &self.header {
            out.push(obj("ReportHeader", o));
        }
        for o in &self.footer {
            out.push(obj("ReportFooter", o));
        }
        for (i, o) in self.page_footer.iter().enumerate() {
            if i == self.page_num_at {
                if let Some(p) = &self.page_num {
                    out.push(obj("PageFooter", p));
                }
            }
            out.push(obj("PageFooter", o));
        }
        if self.page_num_at >= self.page_footer.len() {
            if let Some(p) = &self.page_num {
                out.push(obj("PageFooter", p));
            }
        }
        for q in &self.queries {
            out.push(format!("Q|{}|{}", q.width, q.rows.len()));
            for o in q.title_objs() {
                out.push(format!("{}|Date|", obj("GroupTitle", o)));
            }
            for (i, c) in q.columns.iter().enumerate() {
                for l in q.lines.iter().filter(|l| l.at == i) {
                    out.push(format!("O|GroupHeader|{}|0,0|0x0|TopCenter|||Date|", l.name));
                }
                out.push(format!("{}|Date|", obj("GroupHeader", &c.header)));
            }
            for c in &q.columns {
                let (k, f) = c.kind.names();
                let f = c.fmt.as_deref().unwrap_or(f);
                out.push(format!("{}|{k}|{f}", obj("Detail", &c.detail)));
            }
            for c in &q.columns {
                if let Some(h) = c.footer_h {
                    let f = Font::new(&c.detail.font.name, c.detail.font.size, true);
                    // A summary label is inserted before its total (North, West) or after it (East).
                    for (col, o, l) in &q.labels {
                        if col == &c.data_field && matches!(o, SummaryOrientation::North | SummaryOrientation::West) {
                            out.push(format!("{}|Date|", obj("GroupFooter", l)));
                        }
                    }
                    // The name as it is, the summed field's text with its line breaks shown.
                    let df = c.data_field.replace("\r\n", "\\n").replace('\n', "\\n");
                    out.push(format!("O|GroupFooter|{}Footer|{},0|{}x{}|TopRight|{df}|{}|Number|{}", c.data_field, c.detail.x, c.detail.w, h, font(&f), c.footer_fmt.as_deref().unwrap_or("n")));
                    for (col, o, l) in &q.labels {
                        if col == &c.data_field && *o == SummaryOrientation::East {
                            out.push(format!("{}|Date|", obj("GroupFooter", l)));
                        }
                    }
                }
            }
            for (_, o, l) in &q.labels {
                if *o == SummaryOrientation::South {
                    out.push(format!("{}|Date|", obj("GroupFooter", l)));
                }
            }
            for s in &q.summaries {
                out.push(format!("{}|Date|", obj("GroupFooter", &s.label)));
                let t = TextObj { text: String::new(), ..s.text.clone() };
                out.push(format!("{}|Number|{}", obj("GroupFooter", &t), s.fmt));
            }
            out.push(format!("H|{}", q.row_heights(wrap).iter().map(|h| h.to_string()).collect::<Vec<_>>().join(",")));
        }
        out.push(format!("P|{}", self.print(wrap).len()));
        out.join("\n")
    }
}

struct State {
    header_done: bool,
    done: bool,
    rows_printed: usize,
    printed: Vec<bool>,
    rem: i32,
}

#[allow(clippy::too_many_arguments)]
fn draw_obj(ops: &mut Vec<Op>, log: &mut Vec<String>, o: &TextObj, x: f32, y: f32, w: f32, h: f32, align: Align) {
    if o.text.is_empty() {
        return;
    }
    log.push(format!("{},{},{},{}|{}|{}", x, y, w, h, align.name(), o.text.replace("\r\n", "\\n")));
    draw_string(ops, &o.text, &o.font, (x, y, w, h), align);
}

/// Graphics.DrawString(text, font, brush, layoutRect, format) on a page in 1/100 inch.
pub fn draw_string(ops: &mut Vec<Op>, text: &str, font: &Font, (x, y, w, h): (f32, f32, f32, f32), align: Align) {
    if text.is_empty() {
        return;
    }
    let face = if measure::face_data(&font.name, font.bold).is_some() { font.name.clone() } else { "Microsoft Sans Serif".to_string() };
    let em = font.size * 100.0 / 72.0;
    let pad = em / 6.0;
    let ls = measure::line_height(&face, font.size, font.bold) * 100.0 / 96.0;
    let lines = measure::line_lengths(text, &face, font.size, font.bold, w * 0.96);
    // GDI+ centers by the lines' measured height (MeasureString's, with its extra eighth of an em).
    let total = measure::height_f(text, &face, font.size, font.bold, (w * 0.96) as i32) * 100.0 / 96.0;
    let y0 = match align.0 {
        VAlign::Top => y,
        VAlign::Middle => y + (h - total) / 2.0,
        VAlign::Bottom => y + h - total,
    };
    let asc = measure::ascent(&face, font.bold) * font.size;
    let clip = [p(x), p(y), p(w), p(h)];
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0usize;
    // The lines wholly inside the box (at least the first): the last of them, with more text after it, is cut to
    // the characters that fit (StringTrimming.Character, no LineLimit).
    let fit = ((h + 0.01) / ls).floor().max(1.0) as usize;
    let nlines = lines.len();
    for (k, n) in lines.into_iter().enumerate() {
        let mut sub: String = chars[start..(start + n).min(chars.len())].iter().filter(|c| **c != '\r' && **c != '\n').collect::<String>().replace('\t', "    ");
        let rest: String = chars[start.min(chars.len())..].iter().collect();
        start += n;
        let top = y0 + ls * k as f32;
        if top >= y + h {
            break;
        }
        let last = k + 1 == fit && nlines > fit;
        if last {
            let m = measure::fit_chars(&rest, &face, font.size, font.bold, w * 0.96);
            sub = rest.chars().take(m).collect::<String>().replace('\t', "    ");
        }
        let adv = measure::gdi_advances(&sub, &face, font.size, font.bold);
        let tw: f32 = adv.iter().take(sub.trim_end().chars().count()).sum();
        let tx = match align.1 {
            HAlign::Near => p(x + pad),
            HAlign::Center => p(x + w / 2.0) - tw / 2.0,
            HAlign::Far => p(x + w - pad) - tw,
        };
        if font.underline {
            // The face's underline (position and thickness from its post table) under the text drawn.
            if let Some((d, i, _)) = measure::face_for(&face, font.bold) {
                if let Ok(f) = ttf_parser::Face::parse(d, i) {
                    if let Some(u) = f.underline_metrics() {
                        let k = font.size / f.units_per_em() as f32;
                        let uy = p(top) + asc - u.position as f32 * k;
                        let th = (u.thickness as f32 * k).max(0.5);
                        ops.push(Op::Fill { x: tx, y: uy - th / 2.0, w: tw, h: th, color: [0, 0, 0], outline: None });
                    }
                }
            }
        }
        ops.push(Op::Text(TextRun { x: tx, y: p(top) + asc, size: font.size, font: face.clone(), bold: font.bold, color: [0, 0, 0], text: sub, clip: Some(clip), advances: Some(adv) }));
        if last {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_parts_print_their_initial_title_and_summaries() {
        let f = Font::tahoma(9.0, false);
        let fb = Font::tahoma(9.0, true);
        let sub = Font::tahoma(10.0, true);
        let mut r = Report::new(false);
        r.add_title("Title", "Daily Payments", &Font::tahoma(17.0, true));
        for (i, (name, last)) in [("Check", false), ("Cash", true)].into_iter().enumerate() {
            let mut q = Query::with_font("Patient Payments", true, &sub);
            if i == 0 {
                q.add_initial_header("Patient Payments");
            }
            q.set_title(name);
            q.add_column("Date", 90, ColKind::Date, &f);
            q.add_column("Amount", 90, ColKind::Num, &f);
            q.add_column("Count", 50, ColKind::Int, &f);
            q.rows = vec![vec!["12/1/2026".into(), "10".into(), "3.0".into()]];
            q.last_split = last;
            q.add_group_summary("Total Patient Payments:", "Amount", "amt", "$20.00", &fb, 0, 20);
            r.add_query(q);
        }
        r.add_page_num(&f);
        r.add_page_footer_text("PageFooter", "*bulk check", &f, 0, MIDDLE_LEFT);
        let q = &r.queries[0];
        let it = q.initial_title.as_ref().unwrap();
        assert_eq!((it.font.size, it.text.as_str()), (12.0, "Patient Payments"), "two points larger");
        assert_eq!(q.title.text, "Check");
        assert_eq!(q.summaries[0].label.x, q.columns[1].header.x - q.summaries[0].label.w, "the label ends where Amount starts");
        assert_eq!(q.display(0, 2), "0", "an Integer column shows PIn.Long's value");
        // The page footer text sits under the page number.
        assert_eq!((r.page_footer[0].y, r.page_footer_h), (r.page_num.as_ref().unwrap().h, 2 * r.page_num.as_ref().unwrap().h));
        let d = r.dump(false);
        assert_eq!(d.matches("|Total Patient Payments:").count(), 1, "the summary only under the last part: {d}");
        assert!(d.contains("|$20.00") && d.contains("|Patient Payments") && d.contains("|*bulk check"), "{d}");
        let l = r.layout_dump(false);
        assert!(l.starts_with("L|0\nN|"), "{l}");
        assert!(l.contains("O|GroupTitle|Initial Group Title|0,0|") && l.contains("|Tahoma 12 B|Date|"), "{l}");
        assert!(l.contains("O|GroupFooter|AmountGroupSummaryLabel|") && l.contains("O|Detail|CountDetail|180,0|50x15|TopLeft||Tahoma 9|Integer|"), "{l}");
        assert!(l.find("O|PageFooter|PageNum").unwrap() < l.find("O|PageFooter|PageFooter").unwrap(), "the page number listed first");
    }

    #[test]
    fn numbers_and_dates_as_shown() {
        let mut q = Query::new("", true);
        let f = Font::tahoma(9.0, false);
        q.add_column("ChargeDate", 80, ColKind::Date, &f);
        q.add_column("Principal", 70, ColKind::Num, &f);
        q.rows = vec![vec!["3/5/2026".into(), "1,234.50".into()], vec!["1/1/0001".into(), "".into()], vec!["TBD".into(), "-50.00".into()]];
        assert_eq!(q.display(0, 0), "3/5/2026");
        assert_eq!(q.display(1, 0), "");
        assert_eq!(q.display(1, 1), "0.00");
        assert_eq!(q.display(0, 1), "1,234.50");
        assert_eq!(n2(q.total(1)), "1,184.50");
        assert_eq!(q.width, 150);
        assert_eq!(q.columns[1].header.x, 80);
    }

    #[test]
    fn a_long_table_breaks_to_a_second_page() {
        let f = Font::tahoma(9.0, false);
        let mut r = Report::new(false);
        r.add_title("Title", "Payment Plan Terms", &Font::tahoma(17.0, true));
        r.header_h = 410;
        let mut q = Query::new("", true);
        q.add_column("Description", 130, ColKind::Str, &f);
        q.add_column("Principal", 70, ColKind::Num, &f);
        q.rows = (0..60).map(|i| vec![format!("#{i}"), "10.00".into()]).collect();
        r.add_query(q);
        r.footer.push(TextObj::new("Note", (175, 20), (500, 200), "A note", &f, TOP_LEFT));
        let d = r.doc(false);
        assert_eq!(d.pages.len(), 2);
        let texts: Vec<String> = d.pages[1].ops.iter().filter_map(|o| if let Op::Text(t) = o { Some(t.text.clone()) } else { None }).collect();
        assert!(texts.contains(&"Description".to_string()), "the headings again on the second page");
        assert!(texts.contains(&"600.00".to_string()) && texts.contains(&"A note".to_string()));
    }
}
