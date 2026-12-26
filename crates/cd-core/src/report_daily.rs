//! The Production and Income and Daily reports: Daily Adjustments (FormRpAdjSheet), Daily Write-offs
//! (FormRpWriteoffSheet), Daily Procedures (FormRpProcSheet), Daily Payments (FormRpPaySheet), and the reports in the
//! submodules. Each report runs 24.3's queries and lays the result out as 24.3's ReportComplex does (see [`Layout`]).
use crate::format::short_date_raw;
use crate::report::{col, col_r, ReportOutput, ReportTable};
use crate::{fail, security_log, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, NaiveDate};
use std::collections::HashMap;
use crate::report_complex::{ColKind, Font, MIDDLE_LEFT};

pub mod prod_inc;
pub mod grids;

/// How ReportComplex shows a column's values (FieldValueType).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Str,
    /// ToString("d").
    Date,
    /// ToString("n"), right aligned, with a sum in the footer.
    Num,
    /// PIn.Long(...).ToString().
    Int,
}

/// A column of a query: heading, width, kind.
#[derive(Clone, Debug)]
pub struct QCol {
    pub name: String,
    pub width: f32,
    pub kind: Kind,
}

pub fn qc(name: &str, width: f32, kind: Kind) -> QCol {
    QCol { name: name.into(), width, kind }
}

/// How a query is split into one table per value of a column (SplitByKind).
#[derive(Clone, Debug)]
pub enum Split {
    /// By a definition number, named from the dictionary ("Undefined" if missing).
    Definition(HashMap<i64, String>),
    /// By the value itself.
    Value,
    /// By a date (ToShortDateString).
    Date,
}

/// One QueryObject: the data table (column names and rows, in the query's order), the columns shown (by position),
/// the group it belongs to, how it splits, and its group summaries.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub title: String,
    pub names: Vec<String>,
    pub rows: Vec<Vec<Val>>,
    pub cols: Vec<QCol>,
    pub group: i32,
    pub split: Option<(String, Split)>,
    /// (label, data field, groups summed, format "" = "c").
    pub summaries: Vec<(String, String, Vec<i32>, String)>,
    pub negative_summary: bool,
    /// How it prints (24.3's AddQuery font, AddColumn font, each summary's font and offset); None for the defaults.
    pub style: Option<QStyle>,
}

/// A query's printing as its FormRp* window adds it: the title font (AddQuery's font, Tahoma 9 when none is
/// given), the columns' font, and for each group summary (by position) its column, font and Y offset.
#[derive(Clone, Debug)]
pub struct QStyle {
    pub title_font: Font,
    pub col_font: Font,
    /// (column, font, offset X, offset Y).
    pub summaries: Vec<(String, Font, i32, i32)>,
    /// isCentered (AddQuery's; true unless given).
    pub centered: bool,
    /// GetColumnDetail(column).ContentAlignment set after AddColumn.
    pub aligns: Vec<(String, crate::report_complex::Align)>,
    /// GetColumnHeader(column).ContentAlignment set after AddColumn.
    pub head_aligns: Vec<(String, crate::report_complex::Align)>,
    /// Columns whose cells are bold (GetColumnDetail(column).Font made bold).
    pub bold: Vec<String>,
    /// AddSummaryLabel(column, text, orientation, false, font).
    pub sum_labels: Vec<(String, String, crate::report_complex::SummaryOrientation, Font)>,
    /// AddGroupSummaryField with its value already worked out (label, column, data field, value, font, x, y), for
    /// the builders that sum it themselves.
    pub group_sums: Vec<(String, String, String, String, Font, i32, i32)>,
    /// Columns added with their own font (AddColumn(..., font)).
    pub col_fonts: Vec<(String, Font)>,
}

impl Default for QStyle {
    fn default() -> QStyle {
        QStyle { title_font: Font::tahoma(9.0, false), col_font: Font::tahoma(9.0, false), summaries: vec![], aligns: vec![], head_aligns: vec![], bold: vec![], centered: true, sum_labels: vec![], group_sums: vec![], col_fonts: vec![] }
    }
}

impl QStyle {
    /// The split queries' style: AddQuery(..., fontSubTitle), columns Tahoma 9.
    pub fn sub_title() -> QStyle {
        QStyle { title_font: Font::tahoma(10.0, true), ..Default::default() }
    }
    /// A group summary under `column` in Tahoma 9 bold, moved down `offset`.
    pub fn sum(mut self, column: &str, offset: i32) -> QStyle {
        self.summaries.push((column.into(), Font::tahoma(9.0, true), 0, offset));
        self
    }
    /// A group summary under `column` in Tahoma 9 bold, moved right `x` and down `y`.
    pub fn sum_at(mut self, column: &str, x: i32, y: i32) -> QStyle {
        self.summaries.push((column.into(), Font::tahoma(9.0, true), x, y));
        self
    }
    /// The columns in Tahoma `size` (bold).
    pub fn cols(mut self, size: f32, bold: bool) -> QStyle {
        self.col_font = Font::tahoma(size, bold);
        self
    }
    /// AddQuery(..., isCentered: false).
    pub fn left(mut self) -> QStyle {
        self.centered = false;
        self
    }
    /// A column's heading and cells aligned so (GetColumnHeader/GetColumnDetail(column).ContentAlignment).
    pub fn align_both(mut self, column: &str, a: crate::report_complex::Align) -> QStyle {
        self.head_aligns.push((column.into(), a));
        self.aligns.push((column.into(), a));
        self
    }
    /// A column's cells MiddleRight.
    pub fn middle_right(mut self, column: &str) -> QStyle {
        self.aligns.push((column.into(), crate::report_complex::MIDDLE_RIGHT));
        self
    }
}

/// A ReportComplex: title, sub-titles and queries, and how 24.3's window prints it.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub title: String,
    pub subtitles: Vec<String>,
    pub queries: Vec<Query>,
    pub print: PrintOpts,
}

/// What a FormRp* window sets on its ReportComplex besides the queries: ReportName (the title when blank), the
/// sub-titles' object names, landscape, no grid lines, and the page footer texts (Tahoma 9, MiddleLeft, after
/// AddPageNum).
#[derive(Clone, Debug, Default)]
pub struct PrintOpts {
    pub name: String,
    /// The title object's name ("Title" when blank).
    pub title_name: String,
    pub sub_names: Vec<String>,
    pub landscape: bool,
    pub no_grid: bool,
    /// No AddPageNum.
    pub no_page_num: bool,
    pub page_footer: Vec<String>,
    /// ReportName left unset (blank), as some windows leave it.
    pub no_name: bool,
}

/// .NET Framework's double.ToString("n"): 15 significant digits, halves away from zero, groups of three.
pub fn n2(x: f64) -> String {
    num_fmt(x, 2)
}

pub fn num_fmt(x: f64, decimals: usize) -> String {
    let r = round_15(x);
    let text = round_half_away_15(r.abs(), decimals);
    let (whole, frac) = text.split_once('.').map_or((text.as_str(), ""), |(w, f)| (w, f));
    let mut g = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            g.push(',');
        }
        g.push(c);
    }
    let body = if frac.is_empty() { g } else { format!("{g}.{frac}") };
    if r < 0.0 && body.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("-{body}")
    } else {
        body
    }
}

/// .NET Framework's number formatting: the value's 15 significant decimal digits, then rounded half away from zero
/// to `decimals` places (so 166.665, stored as 166.66499999999999, shows as 166.67).
pub(crate) fn round_half_away_15(x: f64, decimals: usize) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{:.*}", decimals, 0.0);
    }
    // 15 significant digits as text: d.dddddddddddddde±x
    let e = format!("{:.14e}", x);
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: Vec<u8> = mant.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
    // Place value: digits[0] is 10^exp. Keep digits down to 10^-decimals.
    let keep = exp + 1 + decimals as i32; // number of digits kept
    let mut kept: Vec<u8> = if keep <= 0 { vec![] } else { digits.iter().take(keep as usize).cloned().collect() };
    while (kept.len() as i32) < keep {
        kept.push(0);
    }
    let next = if keep < 0 { 0 } else { digits.get(keep as usize).cloned().unwrap_or(0) };
    let mut carry = next >= 5;
    let mut i = kept.len();
    while carry && i > 0 {
        i -= 1;
        if kept[i] == 9 {
            kept[i] = 0;
        } else {
            kept[i] += 1;
            carry = false;
        }
    }
    let mut lead_exp = exp; // exponent of kept[0]
    if carry {
        kept.insert(0, 1);
        lead_exp += 1;
    }
    if keep <= 0 && !carry {
        return format!("{:.*}", decimals, 0.0);
    }
    if keep <= 0 && carry {
        lead_exp = -(decimals as i32);
        kept = vec![1];
    }
    // Build the text: integer part from digits with place >= 0, fraction from the rest.
    let mut int_part = String::new();
    let mut frac = String::new();
    for (k, d) in kept.iter().enumerate() {
        let place = lead_exp - k as i32;
        if place >= 0 {
            int_part.push((b'0' + d) as char);
        } else {
            frac.push((b'0' + d) as char);
        }
    }
    if lead_exp < 0 {
        // leading zeros after the point
        let zeros = (-lead_exp - 1) as usize;
        frac = "0".repeat(zeros) + &frac;
    }
    if int_part.is_empty() {
        int_part.push('0');
    }
    while frac.len() < decimals {
        frac.push('0');
    }
    frac.truncate(decimals);
    if decimals == 0 { int_part } else { format!("{int_part}.{frac}") }
}

/// ToString("c") on the 15-digit value.
pub fn money(x: f64) -> String {
    crate::format::currency(round_15(x))
}

/// What double.ToString() keeps: 15 significant digits.
pub fn round_15(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    format!("{:.14e}", x).parse().unwrap_or(x)
}

/// PIn.Double on a cell's text.
pub fn cell_f64(v: &Val) -> f64 {
    match v {
        Val::F64(x) => *x,
        Val::F32(x) => (*x as f64 * 1e6).round() / 1e6,
        Val::I64(x) => *x as f64,
        Val::I32(x) => *x as f64,
        Val::U8(x) => *x as f64,
        Val::Bool(b) => *b as i64 as f64,
        Val::Str(s) => s.trim().replace(',', "").parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// The cell's raw text as the DataTable gives it (for strings and splitting).
pub fn cell_text(v: &Val) -> String {
    match v {
        Val::Str(s) => s.clone(),
        Val::F64(x) => dotnet_double(*x),
        Val::F32(x) => dotnet_double(*x as f64),
        Val::I64(x) => x.to_string(),
        Val::I32(x) => x.to_string(),
        Val::U8(x) => x.to_string(),
        Val::Bool(b) => if *b { "True".into() } else { "False".into() },
        Val::Date(d) => format!("{} 12:00:00 AM", short_date_raw(*d)),
        Val::DateTime(t) => crate::format::date_time(*t),
        Val::Time(t) => format!("{t}"),
    }
}

/// double.ToString() (15 significant digits, no trailing zeros).
pub fn dotnet_double(x: f64) -> String {
    let r = round_15(x);
    if r == r.trunc() && r.abs() < 1e15 {
        return format!("{}", r as i64);
    }
    // The value rounded to 15 significant digits, written as briefly as it reads back (10.72, not 10.720000000000001).
    format!("{r}")
}

/// A report query sent as plain text (Db::rows_text), as 24.3 sends it: rows that tie in its ORDER BY come back in the
/// same order as there, and every value as text.
pub fn text_rows(db: &mut cd_db::Db, sql: &str) -> Result<Vec<Vec<Val>>> {
    Ok(db.rows_text(sql)?)
}

pub fn cell_date(v: &Val) -> Option<NaiveDate> {
    match v {
        Val::Date(d) => Some(*d),
        Val::DateTime(t) => Some(t.date()),
        Val::Str(s) => crate::format::parse_db_date(s).or_else(|| crate::format::parse_short_date(s)),
        _ => None,
    }
}

impl Query {
    fn col_index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// A cell as shown (FormReportComplex.GetDisplayString); blank cells stay blank.
    fn display(&self, row: &[Val], i: usize) -> String {
        let Some(v) = row.get(i) else { return String::new() };
        let raw = cell_text(v);
        if raw.trim().is_empty() {
            return String::new();
        }
        match self.cols[i].kind {
            Kind::Str => raw,
            Kind::Date => cell_date(v).filter(|d| d.year() > 1880).map(|d| short_date_raw(d)).unwrap_or_default(),
            Kind::Num => n2(cell_f64(v)),
            Kind::Int => (cell_f64(v) as i64).to_string(),
        }
    }
}

impl Layout {
    /// ReportComplex.SubmitQueries and the preview: empty queries left out, split queries made one table per value,
    /// footer sums under number columns, group summaries after the last part of each query.
    pub fn render(&self) -> ReportOutput {
        let mut out = ReportOutput { title: self.title.clone(), subtitles: self.subtitles.clone(), ..Default::default() };
        // The parts kept, with the query they came from and whether each is its query's last part.
        let mut parts: Vec<(usize, String, Vec<Vec<Val>>, bool)> = vec![];
        // For printing, by part: the initial title and the split name.
        let mut heads: Vec<(Option<String>, Option<String>)> = vec![];
        for (qi, q) in self.queries.iter().enumerate() {
            if q.rows.is_empty() {
                continue;
            }
            match &q.split {
                None => {
                    parts.push((qi, q.title.clone(), q.rows.clone(), true));
                    heads.push((None, None));
                }
                Some((colname, kind)) => {
                    let ci = q.col_index(colname).unwrap_or(0);
                    let mut groups: Vec<(String, Vec<Vec<Val>>)> = vec![];
                    let mut last = None::<String>;
                    for r in &q.rows {
                        let key = cell_text(&r[ci]);
                        if last.as_deref() == Some(key.as_str()) {
                            groups.last_mut().unwrap().1.push(r.clone());
                        } else {
                            groups.push((key.clone(), vec![r.clone()]));
                        }
                        last = Some(key);
                    }
                    let n = groups.len();
                    for (gi, (key, rows)) in groups.into_iter().enumerate() {
                        let first = &rows[0][ci];
                        let name = match kind {
                            Split::Definition(d) => d.get(&(cell_f64(first) as i64)).cloned().unwrap_or_else(|| "Undefined".into()),
                            Split::Value => cell_text(first),
                            Split::Date => cell_date(first).map(short_date_raw).unwrap_or_default(),
                        };
                        let initial = gi == 0 && (!q.title.is_empty() || key.is_empty());
                        heads.push((initial.then(|| q.title.clone()), Some(name.clone())));
                        // The first part keeps the query's own title above it (AddInitialHeader) when there is one, or
                        // when the first split value is blank (then even an empty title).
                        let title = if gi == 0 && (!q.title.is_empty() || key.is_empty()) { format!("{}\n{name}", q.title) } else { name };
                        parts.push((qi, title, rows, gi + 1 == n));
                    }
                }
            }
        }
        let mut summaries: Vec<String> = vec![];
        // FormReportComplex.GetGroupSummaryValue: every kept part of every query in the groups.
        let sum_of = |field: &str, groups: &[i32], fmt: &str| -> String {
            let mut v = 0.0;
            for (qj, _, rows2, _) in &parts {
                let q2 = &self.queries[*qj];
                if !groups.contains(&q2.group) {
                    continue;
                }
                let Some(ci) = q2.col_index(field) else { continue };
                for r in rows2 {
                    if q2.negative_summary {
                        v -= cell_f64(&r[ci]);
                    } else {
                        v += cell_f64(&r[ci]);
                    }
                }
            }
            if fmt.is_empty() { money(v) } else { num_fmt(v, 2) }
        };
        let mut rep = crate::report_complex::Report::new(self.print.landscape);
        rep.name = if self.print.no_name { String::new() } else if self.print.name.is_empty() { self.title.clone() } else { self.print.name.clone() };
        rep.grid_lines = !self.print.no_grid;
        rep.add_title(if self.print.title_name.is_empty() { "Title" } else { &self.print.title_name }, &self.title, &Font::tahoma(17.0, true));
        for (i, st) in self.subtitles.iter().enumerate() {
            let nm = self.print.sub_names.get(i).cloned().unwrap_or_else(|| format!("SubTitle{i}"));
            rep.add_subtitle(&nm, st, &Font::tahoma(10.0, true), 0);
        }
        for (pi, (qi, title, rows, is_last)) in parts.iter().enumerate() {
            let q = &self.queries[*qi];
            let mut t = ReportTable { title: title.clone(), ..Default::default() };
            t.columns = q.cols.iter().map(|c| if c.kind == Kind::Num { col_r(&c.name, c.width) } else { col(&c.name, c.width) }).collect();
            for r in rows {
                t.rows.push((0..q.cols.len()).map(|i| q.display(r, i)).collect());
            }
            if q.cols.iter().any(|c| c.kind == Kind::Num) {
                t.totals = Some(
                    q.cols
                        .iter()
                        .enumerate()
                        .map(|(i, c)| if c.kind == Kind::Num { n2(rows.iter().map(|r| r.get(i).map_or(0.0, cell_f64)).sum()) } else { String::new() })
                        .collect(),
                );
            }
            // The part as 24.3 prints it.
            let style = q.style.clone().unwrap_or_default();
            let mut pq = crate::report_complex::Query::with_font(&q.title, style.centered, &style.title_font);
            let (initial, split) = &heads[pi];
            if let Some(it) = initial {
                pq.add_initial_header(it);
            }
            if let Some(name) = split {
                pq.set_title(name);
            }
            for c in &q.cols {
                let k = match c.kind {
                    Kind::Str => ColKind::Str,
                    Kind::Date => ColKind::Date,
                    Kind::Num => ColKind::Num,
                    Kind::Int => ColKind::Int,
                };
                pq.add_column(&c.name, c.width.round() as i32, k, &style.col_font);
            }
            for (c, a) in &style.aligns {
                pq.set_detail_align(c, *a);
            }
            for (c, a) in &style.head_aligns {
                pq.set_header_align(c, *a);
            }
            for c in &style.bold {
                pq.set_detail_font(c, &Font::new(&style.col_font.name, style.col_font.size, true));
            }
            pq.rows = t.rows.clone();
            pq.last_split = *is_last;
            for (k, (label, field, groups, fmt)) in q.summaries.iter().enumerate() {
                let (column, font, ox, oy) = style.summaries.get(k).cloned().unwrap_or_else(|| (q.cols.last().map(|c| c.name.clone()).unwrap_or_default(), Font::tahoma(8.0, true), 0, 0));
                pq.add_group_summary(label, &column, field, &sum_of(field, groups, fmt), &font, ox, oy);
            }
            rep.add_query(pq);
            out.tables.push(t);
            if *is_last {
                for (label, field, groups, fmt) in &q.summaries {
                    summaries.push(format!("{label}\t{}", sum_of(field, groups, fmt)));
                }
            }
        }
        if !self.print.no_page_num {
            rep.add_page_num(&Font::tahoma(9.0, false));
        }
        for (i, f) in self.print.page_footer.iter().enumerate() {
            rep.add_page_footer_text(if i == 0 { "PageFooter" } else { "PageFooter2" }, f, &Font::tahoma(9.0, false), 0, MIDDLE_LEFT);
        }
        out.footer = summaries;
        out.layout = Some(rep);
        out
    }
}

/// FormRpProcSheet's sub-title names.
fn proc_subs() -> Vec<String> {
    ["Practice Title", "Dates of Report", "Providers", "Clinics"].iter().map(|x| x.to_string()).collect()
}

/// Options shared by the daily sheets: the dates and the provider and clinic choices.
#[derive(Clone, Debug)]
pub struct DailyOpts {
    pub from: String,
    pub to: String,
    pub all_provs: bool,
    /// Indexes into `provs`.
    pub prov_sel: Vec<usize>,
    pub provs: Vec<Provider>,
    /// For the provider list: whether the user may pick any provider.
    pub all_allowed: bool,
    /// The clinic list (shown only with clinics on).
    pub clinics: crate::clinics_reports::ClinicPick,
}

impl Session {
    /// Providers.GetListReports (not hidden on reports, not deleted), in their order.
    pub fn daily_providers(&mut self) -> Result<Vec<Provider>> {
        Ok(self.db.select::<Provider>("WHERE IsHiddenReport = 0 AND ProvStatus != 2 ORDER BY ItemOrder", ())?)
    }

    /// Provider.GetLongDesc for a list box.
    pub fn daily_prov_long_desc(&mut self, p: &Provider) -> Result<String> {
        if p.prov_num == 0 {
            return Ok(p.abbr.clone());
        }
        let hide_schools = self.db.pref("EasyHideDentalSchools")?.as_deref() == Some("1");
        let mut s = if hide_schools { format!("{}- {}, {}", p.abbr, p.l_name, p.f_name) } else { format!("{}- {}, {}", p.prov_num, p.l_name, p.f_name) };
        if p.is_hidden {
            s += " (hidden)";
        }
        Ok(s)
    }

    /// The check OpenReportHelper makes for the daily reports, then the options as their Load sets them.
    pub fn daily_opts(&mut self, with_unearned: bool) -> Result<DailyOpts> {
        let all_allowed = self.has_permission(EnumPermType::ReportDailyAllProviders)?;
        if self.user.prov_num == 0 && !all_allowed {
            return fail("The current user needs to be a provider or have the 'All Providers' permission for Daily reports");
        }
        let mut provs = self.daily_providers()?;
        if with_unearned {
            // Providers.GetUnearnedProv: "No Provider", number 0, first in the list.
            provs.insert(0, Provider { prov_num: 0, abbr: "No Provider".into(), ..Default::default() });
        }
        let today = short_date_raw(self.today());
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicPick::load(&mut self.db, &user)?;
        let mut o = DailyOpts { from: today.clone(), to: today, all_provs: true, prov_sel: vec![], provs, all_allowed, clinics };
        if !all_allowed {
            let me = self.user.prov_num;
            let first = o.provs.iter().find(|p| p.prov_num == me).cloned();
            o.provs.retain(|p| p.prov_num == me);
            if with_unearned {
                if let Some(p) = first {
                    let more = self.db.select::<Provider>("WHERE FName = ? AND LName = ? AND ProvNum != ? ORDER BY ItemOrder", (p.f_name.clone(), p.l_name.clone(), p.prov_num))?;
                    o.provs.extend(more);
                }
            }
            o.all_provs = false;
            o.prov_sel = (0..o.provs.len().min(if with_unearned { o.provs.len() } else { 1 })).collect();
        }
        Ok(o)
    }

    fn daily_practice_title(&mut self) -> Result<String> {
        Ok(self.db.pref("PracticeTitle")?.unwrap_or_default())
    }

    /// listClinicNums for the daily sheets (empty with clinics off).
    fn daily_clinics(&mut self, o: &DailyOpts) -> Result<Vec<i64>> {
        let user = self.user.clone();
        o.clinics.nums(&mut self.db, &user)
    }

    fn daily_log(&mut self, text: &str) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Reports, 0, text, 0)
    }
}

/// Validates the daily options and returns (from, to, provider numbers, provider subtitle).
fn daily_common(o: &DailyOpts, check_order: bool) -> Result<(NaiveDate, NaiveDate, Vec<i64>, String)> {
    let from = crate::format::parse_short_date(&o.from).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
    let to = crate::format::parse_short_date(&o.to).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
    if check_order && to < from {
        return fail("End date cannot be before start date.");
    }
    if !o.all_provs && o.prov_sel.is_empty() {
        return fail("At least one provider must be selected.");
    }
    o.clinics.check()?;
    let provs: Vec<i64> = if o.all_provs { o.provs.iter().map(|p| p.prov_num).collect() } else { o.prov_sel.iter().map(|i| o.provs[*i].prov_num).collect() };
    let sub = if o.all_provs { "All Providers".to_string() } else { o.prov_sel.iter().map(|i| o.provs[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
    Ok((from, to, provs, sub))
}

fn d(x: NaiveDate) -> String {
    x.format("'%Y-%m-%d'").to_string()
}

fn ids(v: &[i64]) -> String {
    v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
}

/// Adjustment types for the list (visible ones).
#[derive(Clone, Debug)]
pub struct AdjOpts {
    pub daily: DailyOpts,
    pub types: Vec<Def>,
    pub all_types: bool,
    pub type_sel: Vec<usize>,
}

/// Write-offs by date of: 0 insurance payment, 1 procedure, 2 claim payment (snapshots).
#[derive(Clone, Debug)]
pub struct WriteoffOpts {
    pub daily: DailyOpts,
    pub by: u8,
}

#[derive(Clone, Debug)]
pub struct ProcSheetOpts {
    pub daily: DailyOpts,
    pub code: String,
    /// true: Individual, false: Grouped by procedure code.
    pub individual: bool,
}

#[derive(Clone, Debug)]
pub struct PaySheetOpts {
    pub daily: DailyOpts,
    pub pat_types: Vec<Def>,
    pub ins_types: Vec<Def>,
    pub pay_groups: Vec<Def>,
    pub all_pat_types: bool,
    pub pat_type_sel: Vec<usize>,
    pub all_ins_types: bool,
    pub ins_type_sel: Vec<usize>,
    pub all_pay_groups: bool,
    pub pay_group_sel: Vec<usize>,
    /// true: group by patient, false: by check.
    pub by_patient: bool,
    pub prov_separate: bool,
    pub unearned: bool,
    pub unearned_tp: bool,
    pub online_separate: bool,
    pub carecredit_fees: bool,
    pub payconnect_fees: bool,
}

impl Session {
    pub fn adj_sheet_open(&mut self) -> Result<AdjOpts> {
        let daily = self.daily_opts(false)?;
        let types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::AdjTypes.0,))?;
        Ok(AdjOpts { daily, types, all_types: true, type_sel: vec![] })
    }

    /// FormRpAdjSheet.butOK_Click (Daily Adjustments).
    pub fn adj_sheet_run(&mut self, o: &AdjOpts) -> Result<ReportOutput> {
        let (from, to, provs, sub) = daily_common(&o.daily, true)?;
        if !o.all_types && o.type_sel.is_empty() {
            return fail("At least one type must be selected.");
        }
        let types: Vec<i64> = if o.all_types {
            self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::AdjTypes.0,))?.iter().map(|x| x.def_num).collect()
        } else {
            o.type_sel.iter().map(|i| o.types[*i].def_num).collect()
        };
        let on = o.daily.clinics.enabled;
        let clinic_nums = self.daily_clinics(&o.daily)?;
        let mut q = "SELECT adjustment.AdjDate,CONCAT(patient.LName,', ',patient.FName,', ',patient.MiddleI),provider.Abbr,".to_string();
        if on {
            q += &format!("{},", crate::clinics_reports::CLINIC_COL);
        }
        q += "definition.ItemName,adjustment.AdjNote,adjustment.AdjAmt \
            FROM adjustment INNER JOIN definition ON definition.DefNum=adjustment.AdjType INNER JOIN patient ON patient.PatNum=adjustment.PatNum \
            LEFT JOIN provider ON provider.ProvNum=adjustment.ProvNum LEFT JOIN clinic ON clinic.ClinicNum=adjustment.ClinicNum ";
        q += &format!("WHERE adjustment.AdjDate >= {} AND adjustment.AdjDate <= {} ", d(from), d(to));
        if !provs.is_empty() {
            q += &format!(" AND adjustment.ProvNum IN({}) ", ids(&provs));
        }
        if on && !clinic_nums.is_empty() {
            q += &format!(" AND adjustment.ClinicNum IN({}) ", ids(&clinic_nums));
        }
        if !types.is_empty() {
            q += &format!(" AND adjustment.AdjType IN({}) ", ids(&types));
        }
        q += "ORDER BY adjustment.AdjDate";
        let rows = text_rows(&mut self.db, &q)?;
        let today = short_date_raw(self.today());
        let mut subtitles = vec![self.daily_practice_title()?, format!("{} - {}", short_date_raw(from), short_date_raw(to)), sub];
        let mut names: Vec<String> = vec!["AdjDate".into(), "Name".into(), "Abbr".into()];
        let mut cols = vec![qc("Date", 90.0, Kind::Date), qc("Patient Name", 130.0, Kind::Str), qc("Prov", 60.0, Kind::Str)];
        if on {
            subtitles.push(o.daily.clinics.subtitle("All Clinics (includes hidden)"));
            names.push("Clinic".into());
            cols.push(qc("Clinic", 70.0, Kind::Str));
        }
        names.extend(["ItemName".into(), "AdjNote".into(), "AdjAmt".into()]);
        cols.extend([qc("AdjustmentType", 150.0, Kind::Str), qc("Note", 180.0, Kind::Str), qc("Amount", 75.0, Kind::Num)]);
        let layout = Layout {
            title: "Daily Adjustments".into(),
            subtitles,
            queries: vec![Query { title: format!("Date: {today}"), names, rows, cols, style: Some(QStyle::default().middle_right("Amount")), ..Default::default() }],
            print: PrintOpts { name: "Daily Adjustments".into(), sub_names: vec!["PracticeTitle".into(), "Date SubTitle".into(), "Provider SubTitle".into(), "Clinic SubTitle".into()], ..Default::default() },
        };
        self.daily_log("Adjustments report run.")?;
        Ok(layout.render())
    }

    pub fn writeoff_sheet_open(&mut self) -> Result<WriteoffOpts> {
        let daily = self.daily_opts(false)?;
        // The radio button 24.3 checks first follows ReportsPPOwriteoffDefaultToProcDate (0 ins pay date, 1 proc date, 2 claim pay date).
        let by = match self.db.pref("ReportsPPOwriteoffDefaultToProcDate")?.as_deref() {
            Some("1") => 1,
            Some("2") => 2,
            _ => 0,
        };
        Ok(WriteoffOpts { daily, by })
    }

    /// FormRpWriteoffSheet.butOK_Click (Daily Write-offs).
    pub fn writeoff_sheet_run(&mut self, o: &WriteoffOpts) -> Result<ReportOutput> {
        let (from, to, provs, sub) = daily_common(&o.daily, true)?;
        let wp = if provs.is_empty() { String::new() } else { format!(" AND claimproc.ProvNum IN({}) ", ids(&provs)) };
        let on = o.daily.clinics.enabled;
        let clinic_nums = self.daily_clinics(&o.daily)?;
        let wc = if on && !clinic_nums.is_empty() { format!(" AND claimproc.ClinicNum IN({}) ", ids(&clinic_nums)) } else { String::new() };
        let wp = format!("{wp}{wc}");
        let cc = if on { format!("{} Clinic,", crate::clinics_reports::CLINIC_COL) } else { String::new() };
        let wcol = if on { "writeoff.Clinic," } else { "" };
        let (fd, td) = ("@FromDate", "@ToDate");
        let name = "CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI)";
        let joins = "LEFT JOIN insplan ON claimproc.PlanNum = insplan.PlanNum LEFT JOIN patient ON claimproc.PatNum = patient.PatNum \
            LEFT JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum LEFT JOIN provider ON provider.ProvNum = claimproc.ProvNum \
            LEFT JOIN clinic ON clinic.ClinicNum=claimproc.ClinicNum ";
        let (q, names, cols): (String, Vec<&str>, Vec<QCol>) = match o.by {
            0 => (
                format!(
                    "SELECT DATE(claimproc.DateCP) date,{name},carrier.CarrierName,provider.Abbr,{cc}SUM(claimproc.WriteOff) $writeoff, claimproc.ClaimNum FROM claimproc {joins}\
                    WHERE claimproc.Status IN (1,4) {wp}AND DATE(claimproc.DateCP) >= {fd} AND DATE(claimproc.DateCP) <= {td} \
                    AND (claimproc.WriteOff > .0001 OR claimproc.WriteOff < -.0001) GROUP BY claimproc.ProvNum,claimproc.DateCP,claimproc.ClinicNum,claimproc.PatNum \
                    ORDER BY claimproc.DateCP,claimproc.PatNum"
                ),
                vec!["date", "name", "CarrierName", "Abbr", "$writeoff", "ClaimNum"],
                vec![qc("Date", 90.0, Kind::Date), qc("Patient Name", 150.0, Kind::Str), qc("Carrier", 150.0, Kind::Str), qc("Provider", 60.0, Kind::Str), qc("Write-off", 70.0, Kind::Num)],
            ),
            1 => (
                format!(
                    "SELECT DATE(claimproc.ProcDate) date, {name}, carrier.CarrierName, provider.Abbr,{cc}SUM(claimproc.WriteOff) $writeoff FROM claimproc {joins}\
                    WHERE claimproc.Status IN (1,4,0) {wp}AND DATE(claimproc.ProcDate) >= {fd} AND DATE(claimproc.ProcDate) <= {td} \
                    AND (claimproc.WriteOff > .0001 OR claimproc.WriteOff < -.0001) GROUP BY claimproc.ProvNum,claimproc.ProcDate,claimproc.ClinicNum,claimproc.PatNum \
                    ORDER BY claimproc.ProcDate,claimproc.PatNum"
                ),
                vec!["date", "name", "CarrierName", "Abbr", "$writeoff"],
                vec![qc("Date", 90.0, Kind::Date), qc("Patient Name", 150.0, Kind::Str), qc("Carrier", 150.0, Kind::Str), qc("Provider", 60.0, Kind::Str), qc("Write-off", 70.0, Kind::Num)],
            ),
            _ => (
                format!(
                    "SELECT writeoff.date, writeoff.patient, writeoff.CarrierName, writeoff.Abbr, {wcol}writeoff.Estimate, writeoff.Adjustment, writeoff.Estimate + writeoff.Adjustment $writeoff FROM( \
                    SELECT DATE(claimsnapshot.DateTEntry) 'date', CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI) patient, carrier.CarrierName, provider.Abbr, \
                    IF(clinic.IsHidden,CONCAT(clinic.Abbr,'(hidden)'),clinic.Abbr) Clinic, SUM(COALESCE(NULLIF(claimsnapshot.WriteOff,-1),0)) 'Estimate', 0 'Adjustment', \
                    claimproc.ProvNum, claimproc.ClinicNum, claimproc.PatNum FROM claimproc INNER JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum {joins}\
                    WHERE claimproc.Status IN(1,4,0) {wp} AND claimsnapshot.DateTEntry BETWEEN {fd} AND {td} + INTERVAL 1 DAY AND claimsnapshot.WriteOff > 0 \
                    GROUP BY claimproc.ProvNum,claimsnapshot.DateTEntry,claimproc.ClinicNum,claimproc.PatNum \
                    UNION ALL \
                    SELECT claimproc.DateCP as 'date', CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI) patient, carrier.CarrierName, provider.Abbr, \
                    IF(clinic.IsHidden,CONCAT(clinic.Abbr,'(hidden)'),clinic.Abbr) Clinic, 0 'Estimate', \
                    SUM(COALESCE(NULLIF(claimproc.WriteOff,-1),0)-COALESCE(NULLIF(claimsnapshot.WriteOff,-1),0)) 'Adjustment', claimproc.ProvNum, claimproc.ClinicNum, claimproc.PatNum \
                    FROM claimproc LEFT JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum {joins}\
                    WHERE claimproc.Status IN(1,4) {wp} AND claimproc.DateCP BETWEEN {fd} AND {td} \
                    AND ABS(COALESCE(NULLIF(claimproc.WriteOff,-1),0)-COALESCE(NULLIF(claimsnapshot.WriteOff,-1),0)) > 0.005 \
                    GROUP BY claimproc.ProvNum,claimproc.ProcDate,claimproc.ClinicNum,claimproc.PatNum ORDER BY date,PatNum ) writeoff"
                ),
                vec!["date", "patient", "CarrierName", "Abbr", "Estimate", "Adjustment", "$writeoff"],
                vec![
                    qc("Date", 90.0, Kind::Date),
                    qc("Patient Name", 150.0, Kind::Str),
                    qc("Carrier", 150.0, Kind::Str),
                    qc("Provider", 60.0, Kind::Str),
                    qc("Write-off Estimate", 70.0, Kind::Num),
                    qc("Write-off Adjustment", 80.0, Kind::Num),
                    qc("Write-off", 70.0, Kind::Num),
                ],
            ),
        };
        self.db.execute(&format!("SET @FromDate={}, @ToDate={}", d(from), d(to)), ())?;
        let rows = text_rows(&mut self.db, &q)?;
        let today = short_date_raw(self.today());
        let mut names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let mut cols = cols;
        if on {
            names.insert(4, "Clinic".into());
            cols.insert(4, qc("Clinic", 80.0, Kind::Str));
        }
        let mut query = Query { title: format!("Date: {today}"), names, rows, cols, style: Some(QStyle::default().middle_right("Write-off")), ..Default::default() };
        if o.by == 2 {
            query.summaries.push(("Write-off (Write-off Estimate + Write-off Adjustment)".into(), "$writeoff".into(), vec![0], String::new()));
            query.style = Some(QStyle::default().middle_right("Write-off").sum("Provider", 50));
        }
        let layout = Layout {
            title: "Daily Write-offs".into(),
            subtitles: {
                let mut v = vec![self.daily_practice_title()?, format!("{} - {}", short_date_raw(from), short_date_raw(to)), sub];
                if on {
                    v.push(o.daily.clinics.subtitle("All Clinics (Includes hidden)"));
                }
                v
            },
            queries: vec![query],
            print: PrintOpts { name: "Daily Write-offs".into(), sub_names: vec!["PracticeTitle".into(), "Date SubTitle".into(), "Providers".into(), "Clinics".into()], ..Default::default() },
        };
        self.daily_log("Daily Writeoffs report run.")?;
        Ok(layout.render())
    }

    pub fn proc_sheet_open(&mut self) -> Result<ProcSheetOpts> {
        Ok(ProcSheetOpts { daily: self.daily_opts(false)?, code: String::new(), individual: true })
    }

    /// FormRpProcSheet.butOK_Click (Daily Procedures, individual or grouped by procedure code).
    pub fn proc_sheet_run(&mut self, o: &ProcSheetOpts) -> Result<ReportOutput> {
        let (from, to, _provs, sub) = daily_common(&o.daily, true)?;
        let provs: Vec<i64> = o.daily.prov_sel.iter().map(|i| o.daily.provs[*i].prov_num).collect();
        let (fd, td) = (d(from), d(to));
        let code = o.code.to_uppercase().replace('\\', "\\\\").replace('\'', "\\'");
        let today = short_date_raw(self.today());
        let practice = self.daily_practice_title()?;
        let on = o.daily.clinics.enabled;
        let clinic_nums = self.daily_clinics(&o.daily)?;
        // AnyClinicSelectedIsMedical: the practice with clinics off, else the clinics picked.
        let medical = if on { o.daily.clinics.any_medical(&mut self.db)? } else { crate::clinics_reports::is_medical(&mut self.db, 0)? };
        let layout = if o.individual {
            let mut q = "SELECT procedurelog.ProcDate,CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI) AS plfname, procedurecode.ProcCode,".to_string();
            if !medical {
                q += "procedurelog.ToothNum,";
            }
            q += "procedurelog.Surf AS Area,procedurecode.Descript,provider.Abbr,";
            if on {
                q += &format!("COALESCE({},\"Unassigned\") Clinic,", crate::clinics_reports::CLINIC_COL);
            }
            q += "procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)-COALESCE(SUM(claimproc.WriteOff),0) $fee \
                FROM patient INNER JOIN procedurelog ON procedurelog.PatNum=patient.PatNum INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum \
                INNER JOIN provider ON provider.ProvNum=procedurelog.ProvNum ";
            if on {
                q += "LEFT JOIN clinic ON clinic.ClinicNum=procedurelog.ClinicNum ";
            }
            q += "LEFT JOIN claimproc ON procedurelog.ProcNum=claimproc.ProcNum AND claimproc.Status=7 \
                WHERE procedurelog.ProcStatus=2 ";
            if !o.daily.all_provs {
                q += &format!("AND procedurelog.ProvNum IN ({}) ", ids(&provs));
            }
            if on && !clinic_nums.is_empty() {
                q += &format!("AND procedurelog.ClinicNum IN ({}) ", ids(&clinic_nums));
            }
            if !code.is_empty() {
                q += &format!("AND UPPER(procedurecode.ProcCode) LIKE '%{code}%' ");
            }
            q += &format!("AND procedurelog.ProcDate >= {fd} AND procedurelog.ProcDate <= {td} GROUP BY procedurelog.ProcNum ORDER BY procedurelog.ProcDate,plfname,procedurecode.ProcCode,ToothNum");
            let mut rows = text_rows(&mut self.db, &q)?;
            let nomen: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            let mut names = vec!["ProcDate", "plfname", "ProcCode"];
            let mut cols = vec![qc("Date", 85.0, Kind::Date), qc("Patient Name", 145.0, Kind::Str)];
            if medical {
                cols.push(qc("Code", 140.0, Kind::Str));
            } else {
                names.push("ToothNum");
                cols.push(qc("Code", 70.0, Kind::Str));
                cols.push(qc("Tooth", 40.0, Kind::Str));
                for r in &mut rows {
                    let t = cell_text(&r[3]);
                    r[3] = Val::Str(if t.is_empty() { String::new() } else if nomen == 0 { t } else { crate::tooth_chart::display_graphic(&t, nomen) });
                }
            }
            names.extend(["Area", "Descript", "Abbr"]);
            cols.extend([qc("Area", 60.0, Kind::Str), qc("Description", 140.0, Kind::Str), qc("Prov", 60.0, Kind::Str)]);
            if on {
                names.push("Clinic");
                cols.push(qc("Clinic", 100.0, Kind::Str));
            }
            names.push("$fee");
            cols.push(qc("Fee", 65.0, Kind::Num));
            let mut subtitles = vec![practice, format!("{} - {}", short_date_raw(from), short_date_raw(to)), sub];
            if on {
                subtitles.push(o.daily.clinics.subtitle("All Clinics (includes hidden)"));
            }
            Layout {
                title: "Daily Procedures".into(),
                subtitles,
                queries: vec![Query { title: format!("Date: {today}"), names: names.iter().map(|s| s.to_string()).collect(), rows, cols, ..Default::default() }],
                print: PrintOpts { name: "Daily Procedures".into(), sub_names: proc_subs(), ..Default::default() },
            }
        } else {
            let mut q = "SELECT procs.ItemName,procs.ProcCode,procs.Descript,COUNT(*),FORMAT(ROUND(AVG(procs.fee),2),2) $AvgFee,SUM(procs.fee) AS $TotFee FROM ( \
                SELECT procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits) -COALESCE(SUM(claimproc.WriteOff),0) fee, procedurecode.ProcCode, procedurecode.Descript, definition.ItemName, definition.ItemOrder \
                FROM procedurelog INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum INNER JOIN definition ON definition.DefNum=procedurecode.ProcCat \
                LEFT JOIN claimproc ON claimproc.ProcNum=procedurelog.ProcNum AND claimproc.Status=7 WHERE procedurelog.ProcStatus=2 "
                .to_string();
            if !o.daily.all_provs {
                q += &format!("AND procedurelog.ProvNum IN ({}) ", ids(&provs));
            }
            if on {
                q += &format!("AND procedurelog.ClinicNum IN ({}) ", ids(&clinic_nums));
            }
            if !code.is_empty() {
                q += &format!("AND UPPER(procedurecode.ProcCode) LIKE '%{code}%' ");
            }
            q += &format!("AND procedurelog.ProcDate >= {fd} AND procedurelog.ProcDate <= {td} GROUP BY procedurelog.ProcNum ) procs GROUP BY procs.ProcCode ORDER BY procs.ItemOrder,procs.ProcCode");
            let rows = text_rows(&mut self.db, &q)?;
            Layout {
                title: "Procedures By Procedure Code".into(),
                subtitles: {
                    let mut v = vec![practice, format!("{} - {}", short_date_raw(from), short_date_raw(to)), sub];
                    if on {
                        v.push(o.daily.clinics.subtitle("All Clinics (includes hidden)"));
                    }
                    v
                },
                queries: vec![Query {
                    title: format!("Date: {today}"),
                    names: ["ItemName", "ProcCode", "Descript", "COUNT(*)", "$AvgFee", "$TotFee"].iter().map(|s| s.to_string()).collect(),
                    rows,
                    cols: vec![qc("Category", 150.0, Kind::Str), qc("Code", 130.0, Kind::Str), qc("Description", 140.0, Kind::Str), qc("Quantity", 60.0, Kind::Int), qc("Average Fee", 110.0, Kind::Str), qc("Total Fees", 110.0, Kind::Num)],
                    style: Some(QStyle::default().middle_right("Quantity").middle_right("Average Fee")),
                    ..Default::default()
                }],
                print: PrintOpts { name: "Procedures By Procedure Code".into(), sub_names: proc_subs(), ..Default::default() },
            }
        };
        self.daily_log("Daily Procedures report run.")?;
        Ok(layout.render())
    }

    pub fn pay_sheet_open(&mut self) -> Result<PaySheetOpts> {
        let daily = self.daily_opts(true)?;
        let mut pat_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::PaymentTypes.0,))?;
        pat_types.push(Def { item_name: "Income Transfer".into(), def_num: 0, ..Default::default() });
        let ins_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::InsurancePaymentType.0,))?;
        let pay_groups = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ClaimPaymentGroups.0,))?;
        let unearned_tp = self.db.pref("ReportsDoShowHiddenTPPrepayments")?.as_deref() == Some("1");
        let mut o = PaySheetOpts {
            daily,
            pat_types,
            ins_types,
            pay_groups,
            all_pat_types: true,
            pat_type_sel: vec![],
            all_ins_types: true,
            ins_type_sel: vec![],
            all_pay_groups: true,
            pay_group_sel: vec![],
            by_patient: false,
            prov_separate: false,
            unearned: true,
            unearned_tp,
            online_separate: false,
            carecredit_fees: false,
            payconnect_fees: false,
        };
        if !o.daily.all_allowed {
            o.daily.prov_sel = (0..o.daily.provs.len()).collect();
        }
        Ok(o)
    }

    /// FormRpPaySheet.butOK_Click (Daily Payments).
    pub fn pay_sheet_run(&mut self, o: &PaySheetOpts) -> Result<ReportOutput> {
        let dopt = &o.daily;
        if !dopt.all_provs && dopt.prov_sel.is_empty() {
            return fail("At least one provider must be selected.");
        }
        dopt.clinics.check()?;
        if !o.all_pat_types && o.pat_type_sel.is_empty() && !o.all_ins_types && o.ins_type_sel.is_empty() {
            return fail("At least one payment type must be selected.");
        }
        if (o.all_ins_types || !o.ins_type_sel.is_empty()) && !o.all_pay_groups && o.pay_group_sel.is_empty() {
            return fail("At least one claim payment group must be selected when any insurance payment types are selected.");
        }
        let on = dopt.clinics.enabled;
        let clinic_nums = self.daily_clinics(dopt)?;
        let from = crate::format::parse_short_date(&dopt.from).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        let to = crate::format::parse_short_date(&dopt.to).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        let provs: Vec<i64> = if dopt.all_provs { dopt.provs.iter().map(|p| p.prov_num).collect() } else { dopt.prov_sel.iter().map(|i| dopt.provs[*i].prov_num).collect() };
        let ins_types: Vec<i64> = if o.all_ins_types { o.ins_types.iter().map(|x| x.def_num).collect() } else { o.ins_type_sel.iter().map(|i| o.ins_types[*i].def_num).collect() };
        let pat_types: Vec<i64> = if o.all_pat_types { o.pat_types.iter().map(|x| x.def_num).collect() } else { o.pat_type_sel.iter().map(|i| o.pat_types[*i].def_num).collect() };
        let groups: Vec<i64> = if o.all_pay_groups { o.pay_groups.iter().map(|x| x.def_num).collect() } else { o.pay_group_sel.iter().map(|i| o.pay_groups[*i].def_num).collect() };
        let (fd, td) = (d(from), d(to));
        // Insurance payments (RpPaySheet.GetInsTable).
        let mut ins_rows: Vec<Vec<Val>> = vec![];
        if !provs.is_empty() {
            let mut q = "SELECT claimproc.DateCP,carrier.CarrierName,MAX(CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI)) lfname,GROUP_CONCAT(DISTINCT provider.Abbr) Provider, ".to_string();
            if on {
                q += "clinic.Abbr Clinic, ";
            }
            q += "claimpayment.CheckNum,SUM(claimproc.InsPayAmt) amt,claimproc.ClaimNum,claimpayment.PayType,COUNT(DISTINCT claimproc.PatNum) countPats \
                FROM claimproc LEFT JOIN insplan ON claimproc.PlanNum = insplan.PlanNum LEFT JOIN patient ON claimproc.PatNum = patient.PatNum \
                LEFT JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum LEFT JOIN provider ON provider.ProvNum=claimproc.ProvNum \
                LEFT JOIN claimpayment ON claimproc.ClaimPaymentNum = claimpayment.ClaimPaymentNum ";
            if on {
                q += "LEFT JOIN clinic ON clinic.ClinicNum=claimproc.ClinicNum ";
            }
            q += "WHERE (claimproc.Status=1 OR claimproc.Status=4) ";
            if !dopt.all_provs {
                q += &format!(" AND claimproc.ProvNum IN({}) ", ids(&provs));
            }
            if on {
                q += &format!(" AND claimproc.ClinicNum IN({}) ", ids(&clinic_nums));
            }
            if !o.all_pay_groups && !groups.is_empty() {
                q += &format!(" AND PayGroup IN ({}) ", ids(&groups));
            }
            q += &format!("AND claimpayment.CheckDate >= {fd} AND claimpayment.CheckDate <= {td} ");
            if !o.all_ins_types && !ins_types.is_empty() {
                q += &format!("AND claimpayment.PayType IN ({}) ", ids(&ins_types));
            }
            q += "GROUP BY claimproc.DateCP,claimproc.ClaimPaymentNum,";
            if o.prov_separate {
                q += "provider.ProvNum,";
            }
            if on {
                q += "claimproc.ClinicNum,clinic.Abbr,";
            }
            q += "carrier.CarrierName,claimpayment.CheckNum";
            if o.by_patient {
                q += ",patient.PatNum";
            }
            q += " ORDER BY claimpayment.PayType,claimproc.DateCP,lfname";
            if !o.all_ins_types && ins_types.is_empty() {
                q += " LIMIT 0";
            }
            ins_rows = text_rows(&mut self.db, &q)?;
            // The Clinic column travels at the end of each row until the table is laid out.
            if on {
                for r in &mut ins_rows {
                    let c = r.remove(4);
                    r.push(c);
                }
            }
            for r in &mut ins_rows {
                if cell_f64(&r[8]) > 1.0 {
                    r[2] = Val::Str(format!("{}*", cell_text(&r[2]).trim_end()));
                }
                let clinic = if on { r.last().cloned() } else { None };
                r.truncate(8);
                if let Some(c) = clinic {
                    r.push(c);
                }
            }
        }
        // Patient payments (RpPaySheet.GetPatTable).
        let hidden_unearned: Vec<i64> = if o.unearned_tp {
            vec![]
        } else {
            self.db.select::<Def>("WHERE Category = ? AND ItemValue != ''", (DefCat::PaySplitUnearnedType.0,))?.iter().map(|x| x.def_num).collect()
        };
        let mut q = "SELECT payment.PayDate DatePay,MAX(CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI)) lfname,GROUP_CONCAT(DISTINCT provider.Abbr),".to_string();
        if on {
            q += &format!("{} clinicAbbr,", crate::clinics_reports::CLINIC_COL);
        }
        q += "payment.CheckNum,SUM(COALESCE(paysplit.SplitAmt,0)) amt,payment.PayNum,ItemName,payment.PayType,MerchantFee,PaymentSource \
            FROM payment LEFT JOIN paysplit ON payment.PayNum=paysplit.PayNum LEFT JOIN patient ON payment.PatNum=patient.PatNum \
            LEFT JOIN provider ON paysplit.ProvNum=provider.ProvNum LEFT JOIN definition ON payment.PayType=definition.DefNum ";
        if on {
            q += "LEFT JOIN clinic ON clinic.ClinicNum=paysplit.ClinicNum ";
        }
        q += &format!("WHERE payment.PayDate BETWEEN {fd} AND {td} ");
        if on && !clinic_nums.is_empty() {
            q += &format!("AND paysplit.ClinicNum IN({}) ", ids(&clinic_nums));
        }
        if !dopt.all_provs && !provs.is_empty() {
            q += &format!("AND paysplit.ProvNum IN({}) ", ids(&provs));
        }
        if !o.all_pat_types && !pat_types.is_empty() {
            q += &format!("AND payment.PayType IN ({}) ", ids(&pat_types));
        }
        if !o.unearned {
            q += "AND paysplit.UnearnedType=0 ";
        } else if !hidden_unearned.is_empty() && !o.unearned_tp {
            q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", ids(&hidden_unearned));
        }
        q += "GROUP BY payment.PayNum,payment.PayDate,payment.CheckNum,definition.ItemName,payment.PayType ";
        if o.prov_separate {
            q += ",provider.ProvNum ";
        }
        if on {
            q += ",clinic.Abbr ";
        }
        if o.by_patient {
            q += ",patient.PatNum ";
        }
        q += "ORDER BY payment.PayType,payment.PayDate,lfname";
        if !o.all_pat_types && pat_types.is_empty() {
            q += " LIMIT 0";
        }
        let mut pat_rows = text_rows(&mut self.db, &q)?;
        // The Clinic column goes to the end of each row (index 10) until the table is laid out.
        if on {
            for r in &mut pat_rows {
                let c = r.remove(3);
                r.push(c);
            }
        }
        // Columns: 0 DatePay,1 lfname,2 provs,3 CheckNum,4 amt,5 PayNum,6 ItemName,7 PayType,8 MerchantFee,9 PaymentSource.
        const CARECREDIT: i64 = 6; // CreditCardSource values: see is_payconnect.
        let is_payconnect = |src: i64| [3, 4, 9, 10, 13, 14].contains(&src);
        if o.carecredit_fees || o.payconnect_fees {
            let mut visited: Vec<i64> = vec![];
            let mut i = pat_rows.len();
            while i > 0 {
                i -= 1;
                let src = cell_f64(&pat_rows[i][9]) as i64;
                let considered = (o.carecredit_fees && src == CARECREDIT) || (o.payconnect_fees && is_payconnect(src));
                let pay = cell_f64(&pat_rows[i][5]) as i64;
                if considered && cell_f64(&pat_rows[i][8]) != 0.0 && !visited.contains(&pay) {
                    let mut n = pat_rows[i].clone();
                    n[4] = Val::I64(0);
                    n[2] = Val::Str(String::new());
                    if on {
                        n[10] = Val::Str(String::new());
                    }
                    pat_rows.insert(i + 1, n);
                    visited.push(pay);
                }
                pat_rows[i][8] = Val::I64(0);
            }
        }
        // afterFee (column 10).
        for r in &mut pat_rows {
            let a = r[4].clone();
            r.insert(10, a);
        }
        for r in &mut ins_rows {
            let a = r[5].clone();
            r.insert(8, a);
        }
        let mut online_rows: Vec<Vec<Val>> = vec![];
        if o.online_separate && !pat_rows.is_empty() {
            let nums: Vec<i64> = pat_rows.iter().map(|r| cell_f64(&r[5]) as i64).collect();
            let online: Vec<i64> = self
                .db
                .rows(&format!("SELECT PayNum FROM payment WHERE PayNum IN ({}) AND ProcessStatus IN (1,2) ORDER BY PayNum", ids(&nums)), ())?
                .iter()
                .map(|r| r[0].as_i64())
                .collect();
            for pn in online {
                let mut j = pat_rows.len();
                while j > 0 {
                    j -= 1;
                    if cell_f64(&pat_rows[j][5]) as i64 == pn {
                        online_rows.push(pat_rows.remove(j));
                    }
                }
            }
        }
        let sub = if dopt.all_provs { "All Providers".to_string() } else { dopt.prov_sel.iter().map(|i| dopt.provs[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
        let name_hidden = |s: &mut Session, cat: DefCat| -> Result<HashMap<i64, String>> {
            Ok(s.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (cat.0,))?.into_iter().map(|d| (d.def_num, if d.is_hidden { format!("{} (hidden)", d.item_name) } else { d.item_name })).collect())
        };
        let ins_names = name_hidden(self, DefCat::InsurancePaymentType)?;
        let mut pat_names = name_hidden(self, DefCat::PaymentTypes)?;
        pat_names.insert(0, "Income Transfer".into());
        let mut len_amt = 120.0;
        let mut len_name = 270.0;
        if o.carecredit_fees {
            len_amt -= 20.0;
            len_name -= 75.0;
        }
        if o.payconnect_fees {
            len_amt -= 25.0;
            len_name -= 75.0;
        }
        let mut queries = vec![];
        if !ins_rows.is_empty() {
            let mut names: Vec<String> = ["DateCP", "CarrierName", "lfname", "Provider", "CheckNum", "amt", "ClaimNum", "PayType", "afterFee"].iter().map(|s| s.to_string()).collect();
            let mut cols = vec![qc("Date", 90.0, Kind::Date), qc("Carrier", 150.0, Kind::Str), qc("Patient Name", 150.0, Kind::Str), qc("Provider", 90.0, Kind::Str), qc("Check#", 75.0, Kind::Str), qc("Amount", 90.0, Kind::Num)];
            let mut ins_rows = ins_rows;
            if on {
                names.insert(4, "Clinic".into());
                cols.insert(4, qc("Clinic", 120.0, Kind::Str));
                for r in &mut ins_rows {
                    let c = r.pop().unwrap_or(Val::Str(String::new()));
                    r.insert(4, c);
                }
            }
            queries.push(Query {
                title: "Insurance Payments".into(),
                names,
                rows: ins_rows,
                cols,
                group: 1,
                split: Some(("PayType".into(), Split::Definition(ins_names))),
                summaries: vec![("Total Insurance Payments:".into(), "amt".into(), vec![1], String::new())],
                ..Default::default()
            });
        }
        let pat_query = |title: &str, rows: Vec<Vec<Val>>, group: i32, label: &str, names: &HashMap<i64, String>| -> Query {
            let mut names_v: Vec<String> = ["DatePay", "lfname", "GROUP_CONCAT(DISTINCT provider.Abbr)"].iter().map(|s| s.to_string()).collect();
            let mut cols = vec![qc("Date", 90.0, Kind::Date), qc("Paying Patient", len_name, Kind::Str), qc("Provider", 90.0, Kind::Str)];
            if on {
                names_v.push("clinicAbbr".into());
                cols.push(qc("Clinic", 120.0, Kind::Str));
            }
            names_v.push("CheckNum".into());
            cols.push(qc("Check#", 75.0, Kind::Str));
            let mut rows = rows;
            // The fee columns go before "amt" in the table (SetOrdinal), and change afterFee.
            if o.carecredit_fees {
                cols.push(qc("CareCredit Fee", 95.0, Kind::Num));
                names_v.push("CareCredit Fee".into());
                for r in &mut rows {
                    let src = cell_f64(&r[r.len() - 2]) as i64;
                    let (amt, fee) = (cell_f64(&r[names_v.len() - 1]), cell_f64(&r[r.len() - 3]));
                    let _ = (amt, fee, src);
                }
            }
            if o.payconnect_fees {
                cols.push(qc("PayConnect Fee", 100.0, Kind::Num));
                names_v.push("PayConnect Fee".into());
            }
            names_v.extend(["amt", "PayNum", "ItemName", "PayType", "MerchantFee", "PaymentSource", "afterFee"].iter().map(|s| s.to_string()));
            cols.push(qc("Amount", len_amt, Kind::Num));
            // Build the rows in the new column order.
            let rows: Vec<Vec<Val>> = rows
                .into_iter()
                .map(|r| {
                    let (amt, fee, src) = (cell_f64(&r[4]), cell_f64(&r[8]), cell_f64(&r[9]) as i64);
                    let mut after = cell_f64(&r[10]);
                    let mut out = vec![r[0].clone(), r[1].clone(), r[2].clone()];
                    if on {
                        out.push(r.get(11).cloned().unwrap_or(Val::Str(String::new())));
                    }
                    out.push(r[3].clone());
                    if o.carecredit_fees {
                        let mut f = 0.0;
                        if src == CARECREDIT {
                            f = -fee;
                            after = amt - fee;
                        }
                        out.push(Val::F64(f));
                    }
                    if o.payconnect_fees {
                        let mut f = 0.0;
                        if is_payconnect(src) {
                            f = fee;
                            after = amt + fee;
                        }
                        out.push(Val::F64(f));
                    }
                    out.extend([r[4].clone(), r[5].clone(), r[6].clone(), r[7].clone(), r[8].clone(), r[9].clone(), Val::F64(after)]);
                    out
                })
                .collect();
            let mut sums = vec![(label.to_string(), "amt".to_string(), vec![group], String::new())];
            let (cc_label, pc_label, after_label) = if group == 2 {
                ("Total CareCredit Fees:", "Total PayConnect Fees:", "Total Patient Payments After Fees:")
            } else {
                ("Total CareCredit Fees:", "Total PayConnect Fees:", "Total Online Payments After Fees:")
            };
            if o.carecredit_fees {
                sums.push((cc_label.into(), "CareCredit Fee".into(), vec![group], String::new()));
            }
            if o.payconnect_fees {
                sums.push((pc_label.into(), "PayConnect Fee".into(), vec![group], String::new()));
            }
            if o.carecredit_fees || o.payconnect_fees {
                sums.push((after_label.into(), "afterFee".into(), vec![group], String::new()));
            }
            Query { title: title.into(), names: names_v, rows, cols, group, split: Some(("PayType".into(), Split::Definition(names.clone()))), summaries: sums, ..Default::default() }
        };
        if !pat_rows.is_empty() {
            queries.push(pat_query("Patient Payments", pat_rows, 2, "Total Patient Payments:", &pat_names));
        }
        if o.online_separate && !online_rows.is_empty() {
            queries.push(pat_query("Online Patient Payments", online_rows, 3, "Total Online Patient Payments:", &pat_names));
        }
        if let Some(last) = queries.last_mut() {
            last.summaries.push(("Total All Payments:".into(), "amt".into(), vec![1, 2, 3], String::new()));
            if o.carecredit_fees {
                last.summaries.push(("Total All CareCredit Fees:".into(), "CareCredit Fee".into(), vec![2, 3], String::new()));
            }
            if o.payconnect_fees {
                last.summaries.push(("Total All PayConnect Fees:".into(), "PayConnect Fee".into(), vec![2, 3], String::new()));
            }
            if o.carecredit_fees || o.payconnect_fees {
                last.summaries.push(("Total All Payments After Fees:".into(), "afterFee".into(), vec![1, 2, 3], String::new()));
            }
        }
        let mut subtitles = vec![self.daily_practice_title()?, sub];
        if on {
            subtitles.push(dopt.clinics.subtitle_unless_restricted("All Clinics (includes hidden)"));
        }
        // Each query: AddQuery(..., fontSubTitle), the summaries under Amount in Tahoma 9 bold, 20 down for the
        // payments and 4 for the fees.
        for q in &mut queries {
            let mut st = QStyle::sub_title();
            for (_, field, _, _) in &q.summaries {
                st = st.sum("Amount", if field == "amt" { 20 } else { 4 });
            }
            q.style = Some(st);
        }
        let print = PrintOpts {
            name: "Daily Payments".into(),
            sub_names: vec!["PracTitle".into(), "Providers".into(), "Clinics".into()],
            page_footer: vec!["*Part of a bulk check, which can be located by going to the listed patient's account".into()],
            ..Default::default()
        };
        let layout = Layout { title: "Daily Payments".into(), subtitles, queries, print };
        self.daily_log("Daily Payments report run.")?;
        Ok(layout.render())
    }
}

#[cfg(test)]
mod num_fmt_tests {
    #[test]
    fn num_fmt_rounds_like_dotnet() {
        assert_eq!(super::num_fmt(166.665, 2), "166.67");
        assert_eq!(super::num_fmt(-166.665, 2), "-166.67");
        assert_eq!(super::num_fmt(1234567.125, 2), "1,234,567.13");
        assert_eq!(super::num_fmt(0.005, 2), "0.01");
        assert_eq!(super::num_fmt(0.004, 2), "0.00");
        assert_eq!(super::num_fmt(-0.004, 2), "0.00");
        assert_eq!(super::num_fmt(999.995, 2), "1,000.00");
        assert_eq!(super::num_fmt(10.72, 2), "10.72");
        assert_eq!(super::num_fmt(5.0, 0), "5");
        assert_eq!(super::num_fmt(0.0, 2), "0.00");
        // Checked against .NET Framework 4.8 ToString("N2").
        for (x, want) in [(2.675, "2.68"), (1.005, "1.01"), (0.125, "0.13"), (0.135, "0.14"), (12345.675, "12,345.68")] {
            assert_eq!(super::num_fmt(x, 2), want, "{x}");
        }
    }
}
