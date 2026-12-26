//! The classic Payment Plan Terms printout (butPrint_Click of FormPayPlan and FormPayPlanDynamic when payment plan
//! sheets are off): a ReportComplex with the plan's terms in its header, the window's charges grid as a table, and
//! the note and a guarantor signature line in its footer. See [`crate::report_complex`] for the layout.
use super::*;
use crate::dyn_plans::{DynRow, DynTerms, DynView, DynFields};
use crate::report_complex::{ColKind, Font, Query, Report, TextObj, MIDDLE_LEFT, MIDDLE_RIGHT, TOP_LEFT};
use crate::report_daily::{n2, num_fmt};

/// The values beside the labels in the header, as the window shows them.
#[derive(Clone, Debug, Default)]
pub struct TermsHead {
    pub patient: String,
    pub guarantor: String,
    pub date: NaiveDate,
    pub principal: String,
    pub apr: f64,
    pub finance: String,
    /// "Total Adjustments" (old patient plans only).
    pub adjustments: Option<String>,
    pub cost: String,
}

const SIGNATURE: &str = "Signature of Guarantor: ____________________________________________";

/// The report's title, sub-titles and terms (the header 30 under its last line).
pub fn terms_report(practice_title: &str, today: NaiveDate, h: &TermsHead) -> Report {
    let font = Font::tahoma(9.0, false);
    let mut r = Report::new(false);
    r.add_title("Title", "Payment Plan Terms", &Font::tahoma(17.0, true));
    r.add_subtitle("PracTitle", practice_title, &Font::tahoma(10.0, true), 0);
    r.add_subtitle("Date SubTitle", &crate::format::short_date_raw(today), &Font::tahoma(10.0, true), 0);
    let (x1, x2, space) = (175, 275, 30);
    let mut y = 140;
    let mut pairs: Vec<(&str, &str, String)> = vec![
        ("Patient", "Patient", h.patient.clone()),
        ("Guarantor", "Guarantor", h.guarantor.clone()),
        ("Date of Agreement", "Date of Agreement", crate::format::short_date_raw(h.date)),
        ("Principal", "Principal", h.principal.clone()),
        ("Annual Percentage Rate", "Annual Percentage Rate", num_fmt(h.apr, 1).replace(',', "")),
        ("Total Finance Charges", "Total Finance Charges", h.finance.clone()),
    ];
    if let Some(a) = &h.adjustments {
        pairs.push(("Total Cost of Loan", "Total Adjustments", a.clone()));
    }
    pairs.push(("Total Cost of Loan", "Total Cost of Loan", h.cost.clone()));
    for (name, label, value) in pairs {
        r.header.push(TextObj::new(&format!("{name} Title"), (x1, y), (300, 20), label, &font, MIDDLE_LEFT));
        r.header.push(TextObj::new(&format!("{name} Detail"), (x2, y), (300, 20), &value, &font, MIDDLE_RIGHT));
        y += space;
    }
    r.header_h = y + 30;
    r
}

/// The note and the signature line in the report footer.
pub fn terms_footer(r: &mut Report, note: &str) {
    let font = Font::tahoma(9.0, false);
    r.footer.push(TextObj::new("Note", (175, 20), (500, 200), note, &font, TOP_LEFT));
    r.footer.push(TextObj::new("Signature", (175, 220), (500, 20), SIGNATURE, &font, MIDDLE_LEFT));
}

/// An old patient plan's table: the window's grid rows (date, provider, description, principal, interest, due,
/// payment, adjustment, balance).
pub fn terms_query_pat(rows: Vec<Vec<String>>) -> Query {
    let font = Font::tahoma(9.0, false);
    let mut q = Query::new("", true);
    q.add_column("ChargeDate", 80, ColKind::Date, &font);
    q.set_header_text("ChargeDate", "Date");
    q.add_column("Provider", 75, ColKind::Str, &font);
    q.add_column("Description", 130, ColKind::Str, &font);
    q.add_column("Principal", 70, ColKind::Num, &font);
    q.add_column("Interest", 52, ColKind::Num, &font);
    q.add_column("Due", 70, ColKind::Num, &font);
    q.add_column("Payment", 70, ColKind::Num, &font);
    q.add_column("Adjustment", 75, ColKind::Num, &font);
    q.add_column("Balance", 70, ColKind::Str, &font);
    q.set_header_align("Balance", MIDDLE_RIGHT);
    q.set_detail_align("Balance", MIDDLE_RIGHT);
    q.rows = rows;
    q
}

/// A dynamic plan's table: date, provider (only with planned charges awaiting completion), description,
/// principal, interest, due, payment, balance.
pub fn terms_query_dyn(rows: Vec<Vec<String>>, with_prov: bool) -> Query {
    let font = Font::tahoma(9.0, false);
    let mut q = Query::new("", true);
    q.add_column("ChargeDate", 80, ColKind::Str, &font);
    q.set_header_text("ChargeDate", "Date");
    if with_prov {
        q.add_column("Provider", 75, ColKind::Str, &font);
    }
    q.add_column("Description", 130, ColKind::Str, &font);
    q.set_detail_align("Description", MIDDLE_LEFT);
    q.add_column("Principal", 70, ColKind::Num, &font);
    q.add_column("Interest", 52, ColKind::Num, &font);
    q.add_column("Due", 70, ColKind::Num, &font);
    q.add_column("Payment", 70, ColKind::Num, &font);
    q.add_column("Balance", 70, ColKind::Str, &font);
    q.set_header_align("Balance", MIDDLE_RIGHT);
    q.set_detail_align("Balance", MIDDLE_RIGHT);
    q.rows = rows;
    q
}

impl Session {
    /// ReportsWrapColumns: row heights measured wrapped to the column widths.
    pub fn report_wrap_columns(&mut self) -> Result<bool> {
        Ok(self.db.pref("ReportsWrapColumns")?.as_deref() == Some("1"))
    }

    fn terms_name(&mut self, pat_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Patient>(pat_num)?.map(|p| crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).unwrap_or_default())
    }

    /// FormPayPlan.butPrint_Click's report (after SaveData): the totals from the plan's debits, the grid's rows.
    pub fn pay_plan_terms_pat(&mut self, v: &PayPlanView, f: &PayPlanFields, rows: &[PayPlanRow]) -> Result<Report> {
        let (mut princ, mut int) = (0.0, 0.0);
        for c in v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal >= 0.0) {
            princ += c.principal;
            int += c.interest;
        }
        let neg: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal < 0.0).map(|c| c.principal).sum();
        let head = TermsHead {
            patient: self.terms_name(v.plan.pat_num)?,
            guarantor: self.terms_name(v.plan.guarantor)?,
            date: v.plan.pay_plan_date,
            principal: n2(princ),
            apr: v.plan.apr,
            finance: n2(int),
            adjustments: Some(n2(neg)),
            cost: n2(princ + int + neg),
        };
        let title = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let today = self.today();
        let mut r = terms_report(&title, today, &head);
        r.add_query(terms_query_pat(rows.iter().map(|r| (0..9).map(|k| r.cells.get(k).cloned().unwrap_or_default()).collect()).collect()));
        terms_footer(&mut r, &f.note);
        Ok(r)
    }

    /// FormPayPlanDynamic.butPrint_Click's report (after the terms are checked): the grid's rows, then the planned
    /// charges awaiting completion ("TBD", with the final balance).
    pub fn pay_plan_terms_dyn(&mut self, v: &DynView, f: &DynFields, terms: &DynTerms, rows: &[DynRow]) -> Result<Report> {
        let awaiting = self.dyn_terms_awaiting(v, terms)?;
        let sum = v.sum_attached();
        let head = TermsHead {
            patient: self.terms_name(v.plan.pat_num)?,
            guarantor: self.terms_name(v.plan.guarantor)?,
            date: v.plan.pay_plan_date,
            principal: n2(sum),
            apr: v.plan.apr,
            finance: n2(v.total_interest),
            adjustments: None,
            cost: n2(sum + v.total_interest),
        };
        let title = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let today = self.today();
        let mut r = terms_report(&title, today, &head);
        let with_prov = !awaiting.is_empty();
        let mut table: Vec<Vec<String>> = vec![];
        for row in rows {
            let c = |k: usize| row.cells.get(k).cloned().unwrap_or_default();
            let mut t = vec![c(0)];
            if with_prov {
                t.push(String::new());
            }
            t.extend([c(1), c(2), c(3), c(4), c(5), c(6)]);
            table.push(t);
        }
        let final_balance = rows.last().map(|r| r.cells.get(6).cloned().unwrap_or_default()).unwrap_or_else(|| "0.00".into());
        for ch in &awaiting {
            let (prov, descript, principal) = self.terms_charge_cells(ch)?;
            table.push(vec!["TBD".into(), prov, format!("Planned - {descript}"), principal, String::new(), String::new(), String::new(), final_balance.clone()]);
        }
        r.add_query(terms_query_dyn(table, with_prov));
        terms_footer(&mut r, &f.note);
        Ok(r)
    }

    /// PayPlanL.CreateRowForPayPlanCharge(charge, 0, isDynamic): the provider's abbreviation, the description and
    /// the principal cells.
    fn terms_charge_cells(&mut self, c: &PayPlanCharge) -> Result<(String, String, String)> {
        let mut descript = "#0".to_string();
        if c.link_type == PayPlanLinkType::Procedure {
            if let Some(p) = self.db.select_one::<Procedure>(c.f_key)? {
                if c.charge_date == more::max_date() && (p.proc_status == ProcStat::TP || p.proc_status == ProcStat::TPi) {
                    descript.clear();
                }
                if let Some(code) = self.db.select_one::<ProcedureCode>(p.code_num)? {
                    descript += &format!(" {}", code.proc_code);
                    if !code.abbr_desc.is_empty() {
                        descript += &format!(" - {}", code.abbr_desc);
                    }
                }
            }
        }
        if c.link_type == PayPlanLinkType::Adjustment {
            descript += " - Adjustment";
        }
        if !c.note.is_empty() {
            descript += &format!(" {}", c.note);
            if c.note.trim().to_lowercase().contains("recalculated based on") {
                descript = c.note.clone();
            }
        }
        let prov = self.db.select_one::<Provider>(c.prov_num)?.map(|p| p.abbr).unwrap_or_default();
        let principal = if c.principal < 0.0 && !c.is_offset { String::new() } else { n2(c.principal) };
        Ok((prov, descript, principal))
    }
}
