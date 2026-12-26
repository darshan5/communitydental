//! A standard report printed and previewed as 24.3 does it (FormReportComplex): each report's [`ReportOutput`] laid
//! out as a ReportComplex the way the FormRp* windows build theirs — the title (Tahoma 17 bold) and sub-titles
//! (Tahoma 10 bold), one centered query per table (a split table's title in Tahoma 10 bold, as the split AddQuery
//! overloads pass fontSubTitle), each column as AddColumn(heading, width, kind, Tahoma 9), the lines after the
//! tables as footer text, grid lines and the page number. Number columns (right aligned, with a total under them)
//! total themselves as 24.3's GroupFooter does. Also 24.3's Export text (OnExport_Click).
use crate::report::{ReportOutput, ReportTable};
use crate::report_complex::{ColKind, Font, Query, Report, MIDDLE_LEFT, TOP_RIGHT};

/// Widest a table may be and still print portrait (the page less the left margin and a right buffer).
const PORTRAIT_MAX: i32 = 820;

/// A cell 24.3's PIn.Double reads as a number (blank counts).
fn numeric(t: &str) -> bool {
    let s = t.trim().replace(',', "").replace('$', "");
    if s.is_empty() {
        return true;
    }
    let s = s.strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or(&s);
    let s = s.strip_prefix('-').unwrap_or(s);
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.') && s.chars().filter(|c| *c == '.').count() <= 1
}

/// How a table's column prints: a Number column when it is right aligned, totaled and every cell is a number.
fn kind(t: &ReportTable, i: usize) -> ColKind {
    let c = &t.columns[i];
    let totaled = t.totals.as_ref().and_then(|r| r.get(i)).is_some_and(|v| !v.trim().is_empty() && numeric(v));
    if c.right && totaled && t.rows.iter().all(|r| numeric(r.get(i).map(String::as_str).unwrap_or(""))) {
        ColKind::Num
    } else {
        ColKind::Str
    }
}

/// The ReportComplex for a report: the one the report built as its 24.3 window does when it has one (its own
/// ReportName kept), otherwise its tables laid out generically and named `name` (the Printing log entry and the
/// Export file name).
pub fn report_from_output(out: &ReportOutput, name: &str) -> Report {
    if let Some(r) = &out.layout {
        let mut r = r.clone();
        if r.name.is_empty() {
            r.name = name.to_string();
        }
        return r;
    }
    let font = Font::tahoma(9.0, false);
    let font_title = Font::tahoma(17.0, true);
    let font_sub = Font::tahoma(10.0, true);
    let widest = out.tables.iter().map(|t| t.columns.iter().map(|c| c.width as i32).sum::<i32>()).max().unwrap_or(0);
    let mut r = Report::new(widest > PORTRAIT_MAX);
    r.name = name.to_string();
    r.grid_lines = true;
    let title = if out.title.is_empty() { name } else { &out.title };
    r.add_title("Title", title, &font_title);
    for (i, s) in out.subtitles.iter().enumerate() {
        r.add_subtitle(&format!("SubTitle{i}"), s, &font_sub, 0);
    }
    for t in &out.tables {
        let mut q = if t.title.is_empty() { Query::new("", true) } else { Query::with_font(&t.title, true, &font_sub) };
        let mut fields = vec![];
        for (i, c) in t.columns.iter().enumerate() {
            // Two columns with one heading would share a data field; the heading shows either way.
            let mut field = c.heading.clone();
            while fields.contains(&field) {
                field.push(' ');
            }
            fields.push(field.clone());
            let k = kind(t, i);
            q.add_column(&field, c.width.round() as i32, k, &font);
            if field != c.heading {
                q.set_header_text(&field, &c.heading);
            }
            if k == ColKind::Str && c.right {
                q.set_detail_align(&field, TOP_RIGHT);
            }
        }
        q.rows = t.rows.iter().map(|row| (0..t.columns.len()).map(|i| row.get(i).cloned().unwrap_or_default()).collect()).collect();
        r.add_query(q);
    }
    for (i, f) in out.footer.iter().enumerate() {
        r.add_footer_text(&format!("Footer{i}"), &f.replace('\t', " "), &Font::tahoma(9.0, true), 0, MIDDLE_LEFT);
    }
    r.add_page_num(&font);
    r
}

/// OnExport_Click's text: each query's group title, its headings, the rows as shown, then the totals line (a blank
/// cell for each column before the first totaled one, every total followed by a tab).
pub fn export_text(r: &Report) -> String {
    let mut out = String::new();
    let mut line = |s: &str| {
        out.push_str(s);
        out.push_str("\r\n");
    };
    for q in &r.queries {
        line(&q.title.text);
        let heads: Vec<String> = q
            .columns
            .iter()
            .map(|c| {
                let cap = &c.header.text;
                if cap.starts_with(['@', '-', '+', '=', '\'']) {
                    format!("'{cap}")
                } else {
                    cap.clone()
                }
            })
            .collect();
        line(&heads.join("\t").replace("\r\n", " "));
        let last = q.columns.len().saturating_sub(1);
        for i in 0..q.rows.len() {
            let mut l = String::new();
            for (k, _) in q.columns.iter().enumerate() {
                let raw = q.rows[i].get(k).map(String::as_str).unwrap_or("");
                if raw.trim().is_empty() {
                    l.push('\t');
                    continue;
                }
                let cell: String = q.display(i, k).chars().filter(|c| !matches!(c, '\r' | '\n' | '\t' | '"')).collect();
                l.push_str(&cell);
                if k < last {
                    l.push('\t');
                }
            }
            line(&l);
        }
        let mut l = String::new();
        if let Some(first) = q.columns.iter().position(|c| c.kind == ColKind::Num) {
            for _ in 0..first {
                l.push_str(" \t");
            }
            for (k, c) in q.columns.iter().enumerate() {
                if c.kind == ColKind::Num {
                    l.push_str(&crate::report_daily::n2(q.total(k)));
                    l.push('\t');
                }
            }
        }
        line(&l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{col, col_r};

    fn sample(rows: usize) -> ReportOutput {
        ReportOutput {
            title: "Daily Payments".into(),
            subtitles: vec!["Practice".into(), "All Providers".into()],
            tables: vec![ReportTable {
                title: "Insurance Payments".into(),
                columns: vec![col("Date", 90.0), col("Patient Name", 150.0), col_r("Amount", 90.0)],
                rows: (0..rows).map(|i| vec!["12/1/2026".into(), format!("Pat {i}"), "10.00".into()]).collect(),
                totals: Some(vec!["Total".into(), String::new(), format!("{}.00", rows * 10)]),
            }],
            footer: vec!["Total Payments: $10.00".into()],
            layout: None,
            grid: None,
        }
    }

    #[test]
    fn a_report_output_lays_out_with_page_numbers_and_totals() {
        let r = report_from_output(&sample(3), "Daily Payments");
        assert!(!r.landscape);
        assert_eq!(r.queries[0].columns[2].kind, ColKind::Num);
        assert_eq!(r.queries[0].columns[1].kind, ColKind::Str);
        let d = r.dump(false);
        assert!(d.contains("T|1|") && d.contains("|Page 1"), "{d}");
        assert!(d.contains("|30.00"), "the Amount total");
        let x = export_text(&r);
        assert_eq!(x, "Insurance Payments\r\nDate\tPatient Name\tAmount\r\n12/1/2026\tPat 0\t10.00\r\n12/1/2026\tPat 1\t10.00\r\n12/1/2026\tPat 2\t10.00\r\n \t \t30.00\t\r\n");
    }

    #[test]
    fn a_long_report_numbers_its_pages() {
        let r = report_from_output(&sample(120), "Daily Payments");
        let d = r.dump(false);
        assert!(d.contains("|Page 2") && d.contains("|Page 3"), "{d}");
    }
}
