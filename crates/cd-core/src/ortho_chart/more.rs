//! The ortho chart's Auto Note checks, its ortho case information grid (FillOrtho) and its Print (pd_PrintPage).
use super::{OView, OrthoChartWin};
use crate::grid_print::{ColAlign, GridPrint};
use crate::{Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// butUseAutoNote_Click's checks on the selected cell (grid column, the date being 0): the message 24.3 shows, if any.
pub fn auto_note_refusal(w: &OrthoChartWin, v: &OView, col: Option<usize>) -> Option<&'static str> {
    let sig_col = v.cols.iter().position(|c| c.internal == "Signature").map(|i| i + 1);
    let Some(c) = col.filter(|c| *c != 0 && Some(*c) != sig_col) else {
        return Some("Please select an editable Ortho Chart cell first.");
    };
    let heading = &v.grid.columns.get(c).map(|x| x.heading.clone()).unwrap_or_default();
    // HasPickList / HasProvider compare the column heading with the display field's description.
    if w.fields.iter().any(|f| &f.description == heading && !f.pick_list.is_empty()) {
        return Some("Cannot add auto notes to a field with a pick list.");
    }
    if w.fields.iter().any(|f| &f.description == heading && f.internal_name == "Provider") {
        return Some("Cannot add auto notes to a field with a provider.");
    }
    None
}

fn plural(n: i32, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

impl Session {
    /// FillOrtho: the ortho case information grid (OrthoCaseInfoInOrthoChart), as (label, value) rows.
    pub fn ortho_case_info(&mut self, pat_num: i64) -> Result<Vec<(String, String)>> {
        let note = self.db.select_one::<PatientNote>(pat_num)?;
        let (override_months, placement) = note.map_or((-1, cd_model::table::MIN_DATE), |n| (n.ortho_months_treat_override, n.date_ortho_placement_override));
        let first = self.first_ortho_proc_date(pat_num, placement)?;
        let today = self.db.now()?.date();
        let (y, m, d) = crate::appt_complete::date_span(first, today);
        let default: i32 = self.db.pref("OrthoDefaultMonthsTreat")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let total = if override_months == -1 { default } else { override_months };
        let mut in_tx = y * 12 + m + if d < 15 { 0 } else { 1 };
        // OrthoSchedules.CalculateAutoOrthoTimeInMonths: capped at the total when OrthoDebondProcCompletedSetsMonthsTreat.
        if in_tx > total && self.pref_is("OrthoDebondProcCompletedSetsMonthsTreat", "1")? {
            let end = first.checked_add_months(chrono::Months::new(total.max(0) as u32)).unwrap_or(first);
            let (y2, m2, d2) = crate::appt_complete::date_span(first, end);
            in_tx = y2 * 12 + m2 + if d2 < 15 { 0 } else { 1 };
        }
        if first == cd_model::table::MIN_DATE {
            return Ok(vec![(String::new(), "No ortho procedures charted.".into())]);
        }
        let mut span = String::new();
        if y != 0 {
            span += &plural(y, "year");
        }
        if m != 0 {
            if !span.is_empty() {
                span += ", ";
            }
            span += &plural(m, "month");
        }
        if d != 0 || span.is_empty() {
            if !span.is_empty() {
                span += ", ";
            }
            span += &plural(d, "day");
        }
        Ok(vec![
            ("Total Tx Time: ".into(), span),
            ("Date Start: ".into(), crate::format::short_date(first)),
            ("Tx Months Total: ".into(), total.to_string()),
            ("Months in Treatment: ".into(), in_tx.to_string()),
            ("Months Rem: ".into(), (total - in_tx).max(0).to_string()),
        ])
    }

    /// Procedures.GetFirstOrthoProcDate: the placement override, else the earliest completed ortho banding procedure.
    fn first_ortho_proc_date(&mut self, pat_num: i64, placement: NaiveDate) -> Result<NaiveDate> {
        if placement != cd_model::table::MIN_DATE {
            return Ok(placement);
        }
        let codes = self.ortho_banding_code_nums_pub()?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus = ? ORDER BY ProcDate", (pat_num, ProcStat::C.0))?;
        Ok(procs.iter().filter(|p| codes.contains(&p.code_num)).map(|p| p.proc_date).next().unwrap_or(cd_model::table::MIN_DATE))
    }

    /// butPrint_Click / pd_PrintPage: the first tab's name as the title; with several tabs the selected tab's name and
    /// today's date, then the patient's name and the page number; else the name and the date, then the page number;
    /// then the grid (landscape when its columns are wider than 800).
    pub fn ortho_print_doc(&mut self, w: &OrthoChartWin, v: &OView) -> Result<crate::sheets_print::Doc> {
        let today = crate::format::short_date(self.db.now()?.date());
        let mut name = crate::format::name_fl(&w.pat.l_name, &w.pat.f_name, &w.pat.preferred, &w.pat.middle_i);
        let width = |t: &str| crate::sheets_fill::measure::gdi_advances(t, "Arial", 10.0, true).iter().sum::<f32>() * 100.0 / 72.0;
        if width(&name) > 700.0 {
            name = format!("{}. {}", w.pat.f_name.chars().next().map(String::from).unwrap_or_default(), w.pat.l_name);
        }
        let sub = crate::grid_print::print_height("Arial", 10.0, true, 1);
        let title_h = crate::grid_print::print_height("Arial", 13.0, true, 1);
        let mut g = GridPrint { center_x: Some(400), margins: Some((25, 40, 25, 40)), ..Default::default() };
        g.headings.push((w.tabs.first().map(|t| t.tab_name.clone()).unwrap_or_default(), 13.0, true));
        g.steps.push(title_h);
        if w.tabs.len() > 1 {
            g.headings.push((w.tabs.get(w.tab).map(|t| t.tab_name.clone()).unwrap_or_default(), 10.0, true));
            g.steps.push(sub);
            g.right_texts.push((1, today));
            g.headings.push((name, 10.0, true));
            g.steps.push(0);
            g.right_texts.push((2, "Page 1".into()));
        } else {
            g.headings.push((name, 10.0, true));
            g.steps.push(sub);
            g.right_texts.push((1, today));
            g.headings.push((String::new(), 10.0, true));
            g.steps.push(0);
            g.right_texts.push((2, "Page 1".into()));
        }
        g.gap = 20;
        g.columns = v.grid.columns.iter().map(|c| (c.heading.clone(), c.width as i32, ColAlign::Left)).collect();
        g.landscape = g.columns.iter().map(|c| c.1).sum::<i32>() > 800;
        g.rows = v.grid.rows.iter().map(|r| r.cells.iter().map(|c| c.text.clone()).collect()).collect();
        Ok(g.doc())
    }
}
