//! The Monthly reports (display report category 2), as 24.3's report windows build them (FormRp* with ReportComplex):
//! each query's rows shown with ReportComplex's formatting (numbers "n", dates "d"), a total under every number
//! column, and the group summaries after the tables.
mod aging_sql;
mod aging;
mod claims;
mod plans;
mod misc;
mod treat;
mod overpaid;
mod receivables;
mod unearned;
mod dpp;

pub use aging::*;
pub use aging_sql::AgingSql;
pub use claims::*;
pub use misc::*;
pub use plans::*;
pub use treat::*;
pub use overpaid::*;
pub use receivables::*;
pub use unearned::*;
pub use dpp::*;

use crate::report::{RCol, ReportOutput, ReportTable};
use crate::{security_log, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime};

/// The kind of a report column (ReportComplex's FieldValueType).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Str,
    /// "n" with a total.
    Num,
    Date,
    Int,
    Bool,
    Age,
}

/// A raw cell as a DataTable holds it.
#[derive(Clone, Debug, PartialEq)]
pub enum Raw {
    S(String),
    F(f64),
    I(i64),
    D(NaiveDateTime),
    Null,
}

impl Raw {
    pub fn from_val(v: &Val) -> Raw {
        match v {
            Val::I64(x) => Raw::I(*x),
            Val::I32(x) => Raw::I(*x as i64),
            Val::U8(x) => Raw::I(*x as i64),
            Val::Bool(x) => Raw::I(*x as i64),
            Val::F64(x) => Raw::F(*x),
            Val::F32(x) => Raw::F(*x as f64),
            Val::Str(s) => Raw::S(s.clone()),
            Val::DateTime(t) => Raw::D(*t),
            Val::Date(d) => Raw::D(d.and_hms_opt(0, 0, 0).unwrap()),
            Val::Time(t) => Raw::S(format!("{t:?}")),
        }
    }
    /// PIn.Double of the cell's text.
    pub fn f(&self) -> f64 {
        match self {
            Raw::F(x) => *x,
            Raw::I(x) => *x as f64,
            Raw::S(s) => s.trim().parse().unwrap_or(0.0),
            _ => 0.0,
        }
    }
    fn is_blank(&self) -> bool {
        match self {
            Raw::Null => true,
            Raw::S(s) => s.trim().is_empty(),
            _ => false,
        }
    }
    /// DataRow.ToString for a string column.
    pub fn text(&self) -> String {
        match self {
            Raw::S(s) => s.clone(),
            Raw::F(x) => fmt_g(*x),
            Raw::I(x) => x.to_string(),
            Raw::D(t) => crate::format::date_time(*t),
            Raw::Null => String::new(),
        }
    }
}

pub fn s(x: impl Into<String>) -> Raw {
    Raw::S(x.into())
}

/// double.ToString(): the shortest round trip text .NET Framework gives for ordinary amounts.
pub fn fmt_g(x: f64) -> String {
    let r = cd_db::dotnet_round(x, 10);
    let mut t = format!("{r}");
    if t == "-0" {
        t = "0".into();
    }
    t
}

/// ToString("n"): 1,234.56, negative -1,234.56 (a negative that rounds to zero shows 0.00).
pub fn fmt_n(x: f64) -> String {
    let r = cd_db::dotnet_round(x, 2);
    let neg = r < 0.0;
    let t = format!("{:.2}", r.abs());
    let (w, f) = t.split_once('.').unwrap();
    let mut g = String::new();
    for (i, c) in w.chars().enumerate() {
        if i > 0 && (w.len() - i) % 3 == 0 {
            g.push(',');
        }
        g.push(c);
    }
    format!("{}{g}.{f}", if neg { "-" } else { "" })
}

/// ToString("c").
pub fn fmt_c(x: f64) -> String {
    crate::format::currency(x)
}

/// ToString("d") for a date: 12/24/2026.
pub fn fmt_d(d: NaiveDate) -> String {
    d.format("%-m/%-d/%Y").to_string()
}

/// A ReportComplex query: its group title, columns and raw rows.
pub struct Query {
    pub title: String,
    pub cols: Vec<(String, f32, Kind)>,
    pub rows: Vec<Vec<Raw>>,
    /// Columns whose repeated value is left blank (SuppressIfDuplicate).
    pub suppress: Vec<usize>,
    /// How 24.3's window adds it for printing (fonts, alignments); None for AddQuery(table, title) with Tahoma 9.
    pub style: Option<crate::report_daily::QStyle>,
}

impl Query {
    pub fn new(title: impl Into<String>) -> Query {
        Query { title: title.into(), cols: vec![], rows: vec![], suppress: vec![], style: None }
    }
    pub fn col(&mut self, heading: &str, width: f32, kind: Kind) -> &mut Self {
        self.cols.push((heading.to_string(), width, kind));
        self
    }

    /// The table as the report window shows it.
    pub fn table(&self) -> ReportTable {
        let cell = |r: &Vec<Raw>, i: usize, k: Kind| -> String {
            let raw = r.get(i).cloned().unwrap_or(Raw::Null);
            if raw.is_blank() {
                return String::new();
            }
            display(&raw, k)
        };
        let rows: Vec<Vec<String>> = self
            .rows
            .iter()
            .enumerate()
            .map(|(ri, r)| {
                self.cols
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let d = cell(r, i, c.2);
                        if ri > 0 && self.suppress.contains(&i) {
                            let prev = &self.rows[ri - 1];
                            let pd = if c.2 == Kind::Str { prev.get(i).map_or(String::new(), Raw::text) } else { display(prev.get(i).unwrap_or(&Raw::Null), c.2) };
                            if d == pd {
                                return String::new();
                            }
                        }
                        d
                    })
                    .collect()
            })
            .collect();
        let has_num = self.cols.iter().any(|c| c.2 == Kind::Num);
        let totals = has_num.then(|| {
            self.cols
                .iter()
                .enumerate()
                .map(|(i, c)| if c.2 == Kind::Num { fmt_n(self.rows.iter().map(|r| r.get(i).map_or(0.0, Raw::f)).sum()) } else { String::new() })
                .collect()
        });
        ReportTable {
            title: self.title.clone(),
            columns: self.cols.iter().map(|c| RCol { heading: c.0.clone(), width: c.1, right: c.2 == Kind::Num }).collect(),
            rows,
            totals,
        }
    }

    /// The sum of a column (for group summaries).
    pub fn sum(&self, col: usize) -> f64 {
        self.rows.iter().map(|r| r.get(col).map_or(0.0, Raw::f)).sum()
    }
}

/// QueryObject.GetDisplayString for one cell.
pub fn display(raw: &Raw, kind: Kind) -> String {
    match kind {
        Kind::Str => raw.text(),
        Kind::Num => fmt_n(raw.f()),
        Kind::Int => match raw {
            Raw::I(x) => x.to_string(),
            r => (r.text().trim().parse::<i64>().unwrap_or(0)).to_string(),
        },
        Kind::Date => {
            let t = match raw {
                Raw::D(t) => *t,
                Raw::S(s) => crate::format::parse_db_date(s).and_then(|d| d.and_hms_opt(0, 0, 0)).or_else(|| crate::format::parse_date_time(s)).unwrap_or(cd_model::table::MIN_DATETIME),
                _ => cd_model::table::MIN_DATETIME,
            };
            if t.year() > 1880 {
                fmt_d(t.date())
            } else {
                String::new()
            }
        }
        Kind::Bool => {
            let b = match raw {
                Raw::I(x) => *x != 0,
                Raw::S(s) => s == "1" || s.eq_ignore_ascii_case("true"),
                _ => false,
            };
            if b { "X".into() } else { String::new() }
        }
        Kind::Age => String::new(),
    }
}

/// A report being built (ReportComplex): title, sub-titles, queries and the summary lines.
pub struct Report {
    pub title: String,
    pub subtitles: Vec<String>,
    pub queries: Vec<Query>,
    pub footer: Vec<String>,
    /// ReportName, the sub-titles' names, landscape and grid lines as 24.3's window sets them.
    pub print: crate::report_daily::PrintOpts,
    /// The footer lines printed as AddFooterText in this font (MiddleLeft); not printed when None.
    pub footer_font: Option<crate::report_complex::Font>,
    /// The footer lines' names and alignment when 24.3 gives them (Footer0, Footer1 ... MiddleLeft otherwise).
    pub footer_names: Vec<String>,
    pub footer_align: Option<crate::report_complex::Align>,
}

impl Report {
    pub fn new(title: &str) -> Report {
        Report { title: title.into(), subtitles: vec![], queries: vec![], footer: vec![], print: Default::default(), footer_font: None, footer_names: vec![], footer_align: None }
    }
    pub fn sub(&mut self, t: impl Into<String>) {
        self.subtitles.push(t.into());
    }
    /// The sub-title names and report name 24.3's window gives.
    pub fn named(&mut self, name: &str, subs: &[&str]) {
        self.print.name = name.into();
        self.print.sub_names = subs.iter().map(|x| x.to_string()).collect();
    }

    pub fn output(&self) -> ReportOutput {
        let tables: Vec<ReportTable> = self.queries.iter().filter(|q| !q.rows.is_empty()).map(|q| q.table()).collect();
        ReportOutput { title: self.title.clone(), subtitles: self.subtitles.clone(), tables, footer: self.footer.clone(), layout: Some(self.layout()), grid: None }
    }

    /// The ReportComplex 24.3's window prints.
    pub fn layout(&self) -> crate::report_complex::Report {
        use crate::report_complex::{ColKind, Font, MIDDLE_LEFT};
        let mut rep = crate::report_complex::Report::new(self.print.landscape);
        rep.name = if self.print.no_name { String::new() } else if self.print.name.is_empty() { self.title.clone() } else { self.print.name.clone() };
        rep.grid_lines = !self.print.no_grid;
        rep.add_title(if self.print.title_name.is_empty() { "Title" } else { &self.print.title_name }, &self.title, &Font::tahoma(17.0, true));
        for (i, st) in self.subtitles.iter().enumerate() {
            let nm = self.print.sub_names.get(i).cloned().unwrap_or_else(|| format!("SubTitle{i}"));
            rep.add_subtitle(&nm, st, &Font::tahoma(10.0, true), 0);
        }
        for q in &self.queries {
            let style = q.style.clone().unwrap_or_default();
            let mut pq = crate::report_complex::Query::with_font(&q.title, style.centered, &style.title_font);
            for c in &q.cols {
                let k = match c.2 {
                    Kind::Num => ColKind::Num,
                    Kind::Date => ColKind::Date,
                    Kind::Int => ColKind::Int,
                    _ => ColKind::Str,
                };
                let f = style.col_fonts.iter().find(|x| x.0 == c.0).map_or(&style.col_font, |x| &x.1);
                pq.add_column(&c.0, c.1.round() as i32, k, f);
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
            for (c, text, o, f) in &style.sum_labels {
                pq.add_summary_label(c, text, *o, f);
            }
            for (label, c, field, value, f, x, y) in &style.group_sums {
                pq.add_group_summary(label, c, field, value, f, *x, *y);
            }
            pq.rows = q.table().rows;
            rep.add_query(pq);
        }
        if let Some(f) = &self.footer_font {
            for (i, line) in self.footer.iter().enumerate() {
                let nm = self.footer_names.get(i).cloned().unwrap_or_else(|| format!("Footer{i}"));
                rep.add_footer_text(&nm, line, f, 0, self.footer_align.unwrap_or(MIDDLE_LEFT));
            }
        }
        if !self.print.no_page_num {
            rep.add_page_num(&Font::tahoma(9.0, false));
        }
        for (i, f) in self.print.page_footer.iter().enumerate() {
            rep.add_page_footer_text(if i == 0 { "PageFooter" } else { "PageFooter2" }, f, &Font::tahoma(9.0, false), 0, MIDDLE_LEFT);
        }
        rep
    }
}

/// Provider.GetLongDesc.
pub fn long_desc(p: &Provider, hide_schools: bool) -> String {
    let mut s = if hide_schools { format!("{}- {}, {}", p.abbr, p.l_name, p.f_name) } else { format!("{}- {}, {}", p.prov_num, p.l_name, p.f_name) };
    if p.is_hidden {
        s += " (hidden)";
    }
    s
}

impl Session {
    pub(crate) fn rm_pref(&mut self, name: &str) -> Result<String> {
        Ok(self.db.pref(name)?.unwrap_or_default())
    }
    pub(crate) fn rm_pref_bool(&mut self, name: &str) -> Result<bool> {
        Ok(self.db.pref(name)?.as_deref() == Some("1"))
    }
    pub(crate) fn rm_rows(&mut self, sql: &str) -> Result<Vec<Vec<Raw>>> {
        // As text, the way 24.3 sends it: rows that tie in the ORDER BY come back in its order.
        Ok(self.db.rows_text(sql)?.iter().map(|r| r.iter().map(Raw::from_val).collect()).collect())
    }
    /// The audit entry OpenReportHelper writes when a report is opened.
    pub fn report_log(&mut self, text: &str) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Reports, 0, text, 0)
    }
    /// Providers.GetListReports: not hidden on reports, not deleted, in the cache's order.
    pub fn report_providers(&mut self) -> Result<Vec<Provider>> {
        Ok(self.db.select::<Provider>("WHERE IsHiddenReport = 0 AND ProvStatus != 1 ORDER BY ItemOrder", ())?)
    }
    /// The providers' long descriptions as the lists show them.
    pub fn report_provider_names(&mut self, provs: &[Provider]) -> Result<Vec<String>> {
        let hide = self.rm_pref_bool("EasyHideDentalSchools")?;
        Ok(provs.iter().map(|p| long_desc(p, hide)).collect())
    }
}

/// POut.Date: '2026-12-24'.
pub fn qd(d: NaiveDate) -> String {
    format!("'{}'", d.format("%Y-%m-%d"))
}

/// The audit text FormReportsMore.OpenReportHelper writes for each Monthly report.
pub fn monthly_log_text(name: &str) -> Option<&'static str> {
    Some(match name {
        "ODAgingAR" => "Aging of A/R report run.",
        "ODClaimsNotSent" => "Claims Not Sent report run.",
        "ODCapitation" => "Capitation report run.",
        "ODFinanceCharge" => "Finance Charges report run.",
        "ODOutstandingInsClaims" => "Outstanding Insurance Claims report run.",
        "ODProcsNotBilled" => "Procedures not billed to insurance report run.",
        "ODPPOWriteoffs" => "PPO Writeoffs report run.",
        "ODPaymentPlans" => "Payment Plans report run.",
        "ODReceivablesBreakdown" => "Receivable Breakdown report run.",
        "ODUnearnedIncome" => "Unearned Income report run.",
        "ODInsuranceOverpaid" => "Insurance Overpaid report run.",
        "ODPresentedTreatmentProd" => "Treatment Plan Presenter report run.",
        "ODTreatmentPresentationStats" => "Treatment Plan Presented Procedures report run.",
        "ODInsurancePayPlansPastDue" => "Insurance Payment Plan report run.",
        "ODInsAging" => "Insurance Aging report run",
        "ODCustomAging" => "Custom Aging report run",
        "ODProcOverpaid" => "Procedures overpaid report run.",
        "ODDynamicPayPlanOvercharged" => "Payment Plans Overcharged report run.",
        _ => return None,
    })
}

impl Session {
    /// The billing types the aging windows list: not hidden, in order.
    pub fn rpt_billing_types(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?)
    }
}
