//! Reports: the Standard Reports window (FormReportsMore: the display reports by category, [Locked] when the user's
//! groups lack that report) and what a report gives back to be shown (24.3 lays it out in a print preview; here it is
//! a set of tables with their totals, which can be exported). Each report fills a [`ReportOutput`]; the app's
//! reports window finds a report's options window by its internal name (cd-app reports.rs).
use crate::{fail, Result, Session};
use cd_model::*;

/// A column of a report table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RCol {
    pub heading: String,
    pub width: f32,
    /// Right aligned (amounts).
    pub right: bool,
}

pub fn col(heading: &str, width: f32) -> RCol {
    RCol { heading: heading.into(), width, right: false }
}
pub fn col_r(heading: &str, width: f32) -> RCol {
    RCol { heading: heading.into(), width, right: true }
}

/// One table of a report (24.3's QueryObject): its title, columns, rows and the totals row if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReportTable {
    pub title: String,
    pub columns: Vec<RCol>,
    pub rows: Vec<Vec<String>>,
    pub totals: Option<Vec<String>>,
}

/// A finished report: title and sub-titles (practice name, date range, providers...), its tables and any lines
/// printed after them (grand totals, summaries).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReportOutput {
    pub title: String,
    pub subtitles: Vec<String>,
    pub tables: Vec<ReportTable>,
    pub footer: Vec<String>,
    /// How 24.3's window lays the report out for printing (its ReportComplex), when the report builds one; the
    /// tables above are laid out generically otherwise.
    pub layout: Option<crate::report_complex::Report>,
    /// For a window 24.3 prints as a grid (GridOD.PrintPage under its own heading) instead of a ReportComplex: the
    /// printout and the text its print is logged with.
    pub grid: Option<(crate::grid_print::GridPrint, String)>,
}

impl ReportOutput {
    /// The report as tab-separated text (Export).
    pub fn to_text(&self) -> String {
        let mut s = format!("{}\r\n", self.title);
        for t in &self.subtitles {
            s += &format!("{t}\r\n");
        }
        for t in &self.tables {
            s += "\r\n";
            if !t.title.is_empty() {
                s += &format!("{}\r\n", t.title);
            }
            s += &t.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>().join("\t");
            s += "\r\n";
            for r in &t.rows {
                s += &r.join("\t");
                s += "\r\n";
            }
            if let Some(tot) = &t.totals {
                s += &tot.join("\t");
                s += "\r\n";
            }
        }
        for f in &self.footer {
            s += &format!("{f}\r\n");
        }
        s
    }
}

/// A report in the Standard Reports window.
#[derive(Clone, Debug)]
pub struct ReportEntry {
    pub report: DisplayReport,
    pub locked: bool,
}

/// The window's lists: Production and Income, Daily, Monthly, Lists, Public Health, Arizona Primary Care.
#[derive(Clone, Debug, Default)]
pub struct ReportsMore {
    pub categories: Vec<(&'static str, Vec<ReportEntry>)>,
}

pub const CATEGORIES: [&str; 6] = ["Production and Income", "Daily", "Monthly", "Lists", "Public Health", "Arizona Primary Care"];

impl Session {
    /// GroupPermissions.HasPermission for Reports and one report (a Reports row with FKey 0 opens them all).
    pub fn has_report_permission(&mut self, display_report_num: i64) -> Result<bool> {
        let rows = self.db.select::<GroupPermission>("WHERE PermType = ?", (EnumPermType::Reports.0,))?;
        let mine: Vec<&GroupPermission> = rows.iter().filter(|x| self.groups.contains(&x.user_group_num)).collect();
        Ok(mine.iter().any(|x| x.f_key == 0) || mine.iter().any(|x| x.f_key == display_report_num))
    }

    /// FormReportsMore_Load (FillLists): the visible reports of each category in their order.
    pub fn reports_more_open(&mut self) -> Result<ReportsMore> {
        let all = self.db.select::<DisplayReport>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let mut v = ReportsMore::default();
        for (i, name) in CATEGORIES.iter().enumerate() {
            let mut list = vec![];
            for r in all.iter().filter(|r| r.category.0 == i as i64) {
                let locked = !self.has_report_permission(r.display_report_num)?;
                list.push(ReportEntry { report: r.clone(), locked });
            }
            v.categories.push((name, list));
        }
        Ok(v)
    }

    /// Reports > Standard Favorites (FormReportsFiltered): the visible reports marked to show in the submenu, by
    /// description, those the user may run.
    pub fn reports_favorites(&mut self) -> Result<Vec<DisplayReport>> {
        let mut list = self.db.select::<DisplayReport>("WHERE IsHidden = 0 AND IsVisibleInSubMenu = 1 ORDER BY ItemOrder", ())?;
        crate::dotnet_sort::sort_by(&mut list, |a, b| a.description.to_lowercase().cmp(&b.description.to_lowercase()).then_with(|| b.description.cmp(&a.description)));
        let mut out = vec![];
        for r in list {
            if self.has_report_permission(r.display_report_num)? {
                out.push(r);
            }
        }
        Ok(out)
    }

    /// Reports > Unfinalized Payments: refused when the report is hidden or the user may not run it.
    pub fn reports_unfinalized_pay_check(&mut self) -> Result<()> {
        let r = self.db.select::<DisplayReport>("WHERE InternalName = 'ODUnfinalizedInsPay'", ())?.into_iter().next().unwrap_or_default();
        if r.is_hidden {
            return fail("The administrator has hidden this report.");
        }
        if !self.has_report_permission(r.display_report_num)? {
            return fail("You do not have permission to run this report.");
        }
        Ok(())
    }

    /// OpenReportHelper's permission check before a report's options window opens.
    pub fn report_check(&mut self, r: &DisplayReport) -> Result<()> {
        if !self.has_report_permission(r.display_report_num)? {
            return fail("You do not have permission to run this report.");
        }
        Ok(())
    }
}
