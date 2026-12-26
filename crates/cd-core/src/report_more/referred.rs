//! Referred Proc Tracking (FormReferralProcTrack): procedures attached to referrals, referred in a date range, with
//! the referral, the procedure's layman term, the note, the dates and the status.
use crate::format::{name_lf, parse_short_date, short_date_raw};
use crate::report_daily::{cell_date, cell_f64, cell_text, text_rows};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration};

#[derive(Clone, Debug)]
pub struct ReferredOpts {
    pub from: String,
    pub to: String,
    /// checkComplete: include procedures not complete yet.
    pub incomplete: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ReferredGrid {
    pub columns: Vec<(String, i32)>,
    pub rows: Vec<Vec<String>>,
    /// The attachment behind each row (RefreshForReferralProcTrack), for double-click.
    pub attaches: Vec<RefAttach>,
}

const STATUS: [&str; 6] = ["", "Declined", "Scheduled", "Consulted", "InTreatment", "Complete"];

impl Session {
    /// FormReferralProcTrack_Load: the last month (DateTime.Now.AddMonths(-1) to now).
    pub fn referred_open(&self) -> ReferredOpts {
        let today = self.today();
        let from = today.checked_sub_months(chrono::Months::new(1)).unwrap_or(today - Duration::days(30));
        ReferredOpts { from: short_date_raw(from), to: short_date_raw(today), incomplete: false }
    }

    /// FillGrid.
    pub fn referred_fill(&mut self, o: &ReferredOpts) -> Result<ReferredGrid> {
        let (Some(from), Some(to)) = (parse_short_date(&o.from), parse_short_date(&o.to)) else {
            return fail("Please enter valid To and From dates.");
        };
        if to < from {
            return fail("Date To cannot be before Date From.");
        }
        let d = |x: chrono::NaiveDate| format!("'{}'", x.format("%Y-%m-%d"));
        let incomplete = if o.incomplete { String::new() } else { "AND refattach.DateProcComplete='0001-01-01' ".into() };
        let attaches = self.db.select::<RefAttach>(&format!(
            "INNER JOIN referral ON refattach.ReferralNum=referral.ReferralNum INNER JOIN procedurelog ON refattach.ProcNum=procedurelog.ProcNum WHERE refattach.RefDate>={} AND refattach.RefDate<={} {}ORDER BY refattach.RefDate",
            d(from),
            d(to),
            incomplete
        ), ())?;
        let table = text_rows(&mut self.db, &format!(
            "SELECT procedurelog.CodeNum,procedurelog.PatNum,LName,FName,MName,RefDate,DateProcComplete,refattach.Note,RefToStatus FROM procedurelog JOIN refattach ON procedurelog.ProcNum=refattach.ProcNum JOIN referral ON refattach.ReferralNum=referral.ReferralNum WHERE RefDate>={} AND RefDate<={} {}ORDER BY RefDate",
            d(from),
            d(to),
            if o.incomplete { "" } else { "AND DateProcComplete='0001-01-01' " }
        ))?;
        let mut rows = vec![];
        for r in &table {
            let pat = self.db.select_one::<Patient>(cell_f64(&r[1]) as i64)?.unwrap_or_default();
            let code = self.db.select_one::<ProcedureCode>(cell_f64(&r[0]) as i64)?;
            let layman = code.map(|c| if c.layman_term.is_empty() { c.descript } else { c.layman_term }).unwrap_or_default();
            let date = |v| cell_date(v).filter(|x: &chrono::NaiveDate| x.year() >= 1880).map(short_date_raw).unwrap_or_default();
            let status = STATUS.get(cell_f64(&r[8]) as usize).copied().unwrap_or("").to_string();
            rows.push(vec![
                name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                format!("{}, {} {}", cell_text(&r[2]), cell_text(&r[3]), cell_text(&r[4])),
                layman,
                cell_text(&r[7]),
                date(&r[5]),
                date(&r[6]),
                status,
            ]);
        }
        let columns = [("Patient", 125), ("Referred To", 125), ("Description", 125), ("Note", 125), ("Date Referred", 86), ("Date Done", 86), ("Status", 84)].iter().map(|(h, w)| (h.to_string(), *w)).collect();
        Ok(ReferredGrid { columns, rows, attaches })
    }

    /// butPrint_Click / pd_PrintPage (logged "Referred procedure tracking list printed"): "Referred Procedure
    /// Tracking", which procedures are included and the date range, each 20 below the one before, then the grid
    /// (its last column stretched to the 762 wide control) and "Total Referrals:" right-aligned after it.
    pub fn referred_print(o: &ReferredOpts, g: &ReferredGrid) -> crate::grid_print::GridPrint {
        use crate::grid_print::{stretch_last, ColAlign, GridPrint};
        let date = |t: &str| parse_short_date(t).map(short_date_raw).unwrap_or_else(|| t.to_string());
        let sub = if o.incomplete { "Including Incomplete Procedures" } else { "Including Only Complete Procedures" };
        let mut columns: Vec<(String, i32, ColAlign)> = g.columns.iter().map(|(h, w)| (h.clone(), *w, ColAlign::Left)).collect();
        stretch_last(&mut columns, 762);
        GridPrint {
            headings: vec![
                ("Referred Procedure Tracking".into(), 13.0, true),
                (sub.into(), 10.0, true),
                (format!("From {} to {}", date(&o.from), date(&o.to)), 10.0, true),
            ],
            steps: vec![crate::sheets_fill::measure::font_height("Arial", 13.0, true), 20, 20],
            columns,
            rows: g.rows.clone(),
            // center + gridMain.Width / 2 - 10.
            total_line: Some((format!("Total Referrals: {}", g.attaches.len()), 762 / 2 - 10)),
            ..Default::default()
        }
    }
}
