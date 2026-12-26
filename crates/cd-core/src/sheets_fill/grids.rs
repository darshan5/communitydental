//! Grid fields on sheets: the grid types each sheet type offers (SheetUtil.GetGridsAvailable), their columns
//! (SheetUtil.GetGridColumnsAvailable), the grid field window's size rules (FormSheetFieldGrid's Load), the
//! procedure picker for the procedure grids (FormSheetProcSelect) and the procedure grids' rows
//! (SheetDataTableUtil.GetTable_ProcsWithFee / GetTable_ProcsNoFee, drawn as SheetDrawingJob.DrawFieldGridHelper).
use crate::sheets_print::grid::{Col, ColAlign, Grid, Row, Title};
use crate::{Result, Session};
use cd_model::*;

/// The grids holding procedures the user picks when the sheet is made (FormSheetProcSelect).
pub const PROC_GRIDS: [&str; 2] = ["ProcsWithFee", "ProcsNoFee"];

/// SheetUtil.GetGridsAvailable for the default layout: the grid types a sheet type offers.
pub fn grids_available(t: SheetTypeEnum) -> Vec<&'static str> {
    use SheetTypeEnum as S;
    match t {
        S::Consent | S::PatientForm | S::PatientLetter => vec!["ProcsWithFee", "ProcsNoFee"],
        S::Statement => vec!["StatementAging", "StatementEnclosed", "StatementMain", "StatementPayPlanOld", "StatementPayPlanGrid", "StatementInvoicePayment"],
        S::MedLabResults => vec!["MedLabResults"],
        S::PaymentPlan => vec!["PayPlanMain"],
        S::TreatmentPlan => vec!["TreatPlanMain", "TreatPlanBenefitsFamily", "TreatPlanBenefitsIndividual"],
        S::ERA => vec!["EraClaimsPaid"],
        S::ReferralLetter => vec!["ProcsWithFee", "ProcsNoFee", "ReferralLetterProceduresCompleted"],
        S::ChartModule => vec!["ProgressNotes", "PatientInfo"],
        _ => vec![],
    }
}

/// SheetUtil.GetGridColumnsAvailable for the grids with fixed columns: (internal name, heading, width). The grids
/// whose columns come from Display Fields (StatementMain, TreatPlanMain, ProgressNotes) are not listed here.
pub fn grid_columns(name: &str) -> Vec<(&'static str, &'static str, i32)> {
    match name {
        "ProcsWithFee" => vec![("Procedure Code", "Code", 65), ("Description", "Description", 440), ("ToothNum", "Th", 30), ("Surface", "Surf", 40), ("Fee", "Fee", 65)],
        // 24.3 spells this grid's tooth column "toothNum"; its data column is "ToothNum" (DataTable lookups ignore case).
        "ProcsNoFee" => vec![("Procedure Code", "Code", 65), ("Description", "Description", 440), ("toothNum", "Th", 30), ("Surface", "Surf", 40)],
        "StatementEnclosed" => vec![("AmountDue", "Amount Due", 107), ("DateDue", "Date Due", 107), ("AmountEnclosed", "Amount Enclosed", 107)],
        "StatementAging" => vec![
            ("PatNum", "PatNum", 75),
            ("Account", "Account", 200),
            ("Age00to30", "0-30", 75),
            ("Age31to60", "31-60", 75),
            ("Age61to90", "61-90", 75),
            ("Age90plus", "over 90", 75),
            ("AcctTotal", "Total", 75),
        ],
        "StatementPayPlan" | "StatementPayPlanOld" | "StatementDynamicPayPlan" | "StatementPayPlanGrid" => {
            vec![("date", "Date", 80), ("description", "Description", 250), ("charges", "Charges", 60), ("credits", "Credits", 60), ("balance", "Balance", 60)]
        }
        "StatementInvoicePayment" => vec![
            ("date", "Date", 80),
            ("prov", "Prov", 60),
            ("patient", "Patient", 60),
            ("type", "Type", 60),
            ("ProcCode", "Proc", 60),
            ("description", "Description", 250),
            ("amt", "Amt", 60),
        ],
        "MedLabResults" => vec![("obsIDValue", "Test / Result", 500), ("obsAbnormalFlag", "Flag", 75), ("obsUnits", "Units", 70), ("obsRefRange", "Ref Interval", 97), ("facilityID", "Lab", 28)],
        "PayPlanMain" => vec![
            ("ChargeDate", "Date", 75),
            ("Provider", "Provider", 60),
            ("Description", "Description", 140),
            ("Principal", "Principal", 75),
            ("Interest", "Interest", 75),
            ("due", "Due", 75),
            ("payment", "Payment", 75),
            ("Adjustment", "Adjustment", 70),
            ("balance", "Balance", 75),
        ],
        "TreatPlanBenefitsFamily" | "TreatPlanBenefitsIndividual" => vec![("BenefitName", "", 150), ("Primary", "Primary", 75), ("Secondary", "Secondary", 75)],
        "EraClaimsPaid" => vec![
            ("ProcCode", "Proc Code", 70),
            ("ProcDescript", "Proc Descript", 100),
            ("FeeBilled", "Fee Billed", 75),
            ("PatResp", "Pat Resp.", 75),
            ("Contractual", "Contractual", 75),
            ("PayorReduct", "Payor Red.", 75),
            ("OtherAdjust", "Other Adj", 75),
            ("InsPaid", "Ins Paid", 75),
            ("AdjCodes", "Adj Codes", 90),
            ("RemarkCodes", "Remark Codes", 90),
        ],
        "ReferralLetterProceduresCompleted" => vec![
            ("Date", "Date", 65),
            ("Prov", "Prov", 70),
            ("ProcCode", "Proc Code", 90),
            ("Tth", "Tth", 25),
            ("Surf", "Surf", 35),
            ("Description", "Description", 200),
            ("Note", "Note", 200),
        ],
        "EraClaimsPaidCodes" => vec![("Code", "Code", 70), ("Description", "Description", 730)],
        "PatientInfo" => vec![("FieldName", "FieldName", 100), ("FieldValue", "FieldValue", 0)],
        "TreatmentPlans" => vec![("Status", "Status", 50), ("Heading", "Heading", 315), ("Procs", "Procs", 0)],
        "Procedures" => vec![("Priority", "Priority", 50), ("Tth", "Tth", 35), ("Surf", "Surf", 40), ("Code", "Code", 50), ("Description", "Description", 0)],
        _ => vec![],
    }
}

/// The grid field window's height for a new or edited grid (FormSheetFieldGrid's Load, outside the chart module and
/// dashboards): the header, the default font's height plus 2, and a title for the grids that draw one.
pub fn grid_field_height(name: &str) -> i32 {
    let mut h = 0;
    if ["StatementPayPlan", "StatementDynamicPayPlan", "StatementPayPlanOld", "StatementPayPlanGrid", "StatementInvoicePayment", "TreatPlanBenefitsFamily", "TreatPlanBenefitsIndividual"]
        .contains(&name)
    {
        h += 18;
    }
    h += 15;
    // Font(FontFamily.GenericSansSerif, 8.5f).Height at 96 dpi.
    h += 13 + 2;
    h
}

/// FormSheetProcSelect's row for one of the patient's procedures.
#[derive(Clone, Debug)]
pub struct ProcPick {
    pub proc_num: i64,
    pub cells: Vec<String>,
}

impl Session {
    /// The grid field window's width (FormSheetFieldGrid's Load): the sum of the grid type's column widths.
    pub fn sheet_grid_width(&mut self, name: &str) -> Result<i32> {
        let widths: Vec<i32> = match name {
            "StatementMain" | "TreatPlanMain" => {
                let cat = if name == "StatementMain" { DisplayFieldCategory::StatementMainGrid } else { DisplayFieldCategory::TreatmentPlanModule };
                let ctx = self.display_fields_ctx()?;
                self.display_fields_for(cat, &ctx)?.iter().map(|d| d.column_width).collect()
            }
            _ => grid_columns(name).iter().map(|c| c.2).collect(),
        };
        Ok(widths.iter().sum())
    }

    /// FormSheetProcSelect's grid: the patient's procedures but deleted ones, by date (Procedures.GetPatientData).
    pub fn sheet_proc_picks(&mut self, pat_num: i64) -> Result<Vec<ProcPick>> {
        let rows = self.db.rows_text(&format!("SELECT ProcNum FROM procedurelog WHERE PatNum={pat_num} AND ProcStatus !=6 ORDER BY ProcDate"))?;
        let nums: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
        let nom: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let mut out = vec![];
        for n in nums {
            let Some(p) = self.db.select_one::<Procedure>(n)? else { continue };
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            // Tooth.GetSextant / SurfTidyFromDbToDisplay (outside Canada the surface as stored).
            let surf = if code.treat_area == TreatmentArea::Sextant { sextant(&p.surf, nom) } else { p.surf.clone() };
            let descript = if code.layman_term.is_empty() { code.descript.clone() } else { code.layman_term.clone() };
            let in_process = !self.db.rows("SELECT 1 FROM procmultivisit WHERE ProcNum = ? AND IsInProcess = 1 LIMIT 1", (p.proc_num,))?.is_empty();
            let stat = if in_process { "InProcess".to_string() } else { p.proc_status.name().to_string() };
            out.push(ProcPick {
                proc_num: p.proc_num,
                cells: vec![
                    crate::format::short_date(p.proc_date),
                    crate::tooth_chart::display_graphic(&p.tooth_num, nom),
                    surf,
                    descript,
                    stat,
                    crate::format::currency(p.proc_fee),
                    code.proc_code.clone(),
                ],
            });
        }
        Ok(out)
    }

    /// The procedure grids' rows (GetTable_ProcsWithFee / GetTable_ProcsNoFee) for the sheet's ListProcNums parameter
    /// (Procedures.GetManyProc: the procedures in the table's order).
    fn proc_grid_rows(&mut self, name: &str, list: Option<&str>) -> Result<Vec<Vec<String>>> {
        let Some(list) = list else { return Ok(vec![]) };
        let nums: Vec<i64> = list.split(',').map(|x| x.trim().parse::<i64>().unwrap_or(0)).collect();
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let joined = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let found = self.db.rows_text(&format!("SELECT ProcNum FROM procedurelog WHERE ProcNum IN ({joined})"))?;
        let nom: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let mut out = vec![];
        for r in found {
            let Some(p) = self.db.select_one::<Procedure>(r[0].as_i64())? else { continue };
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            let mut cells = vec![code.proc_code.clone(), code.descript.clone(), crate::tooth_chart::display_graphic(&p.tooth_num, nom), p.surf.clone()];
            if name == "ProcsWithFee" {
                cells.push(crate::format::currency(p.proc_fee));
            }
            out.push(cells);
        }
        Ok(out)
    }

    /// The grids a patient sheet shows (its procedure grids), by field name, built as DrawFieldGridHelper builds them:
    /// the grid type's columns, every column left aligned, the field's font or GridOD's own.
    pub fn sheet_fill_grids(&mut self, fields: &[SheetField], params: &[(String, String)]) -> Result<Vec<(String, Grid)>> {
        let list = params.iter().find(|(n, _)| n == "ListProcNums").map(|(_, v)| v.clone());
        let mut out = vec![];
        for f in fields.iter().filter(|f| f.field_type == SheetFieldType::Grid && (PROC_GRIDS.contains(&f.field_name.as_str()) || f.field_name == super::referral_letter::COMPLETED_GRID)) {
            if out.iter().any(|(n, _): &(String, Grid)| *n == f.field_name) {
                continue;
            }
            if f.field_name == super::referral_letter::COMPLETED_GRID {
                let g = self.referral_letter_grid(f, params)?;
                out.push((f.field_name.clone(), g));
                continue;
            }
            let (font, size) = Grid::font_for(&f.font_name, f.font_size);
            let cols = grid_columns(&f.field_name).iter().map(|c| Col { heading: c.1.to_string(), width: c.2, align: ColAlign::Left }).collect();
            let rows = self.proc_grid_rows(&f.field_name, list.as_deref())?.into_iter().map(|cells| Row { cells, ..Default::default() }).collect();
            out.push((
                f.field_name.clone(),
                Grid { name: f.field_name.clone(), title: f.field_name.clone(), cols, rows, font, size, font_bold: f.font_is_bold, title_kind: Title::None, footer: None },
            ));
        }
        Ok(out)
    }
}

/// Tooth.GetSextant: FDI's sextant numbers, else the surface as stored.
fn sextant(surf: &str, nom: i64) -> String {
    if nom != 1 {
        return surf.to_string();
    }
    match surf {
        "1" => "03",
        "2" => "04",
        "3" => "05",
        "4" => "06",
        "5" => "07",
        "6" => "08",
        _ => "00",
    }
    .to_string()
}

/// Whether a sheet definition holds one of the procedure grids (SheetDefs.ContainsGrids).
pub fn has_proc_grids(fields: &[SheetFieldDef]) -> bool {
    fields.iter().any(|f| f.field_type == SheetFieldType::Grid && PROC_GRIDS.contains(&f.field_name.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_sizes_as_the_grid_window_sets_them() {
        assert_eq!(grid_columns("ProcsWithFee").iter().map(|c| c.2).sum::<i32>(), 640);
        assert_eq!(grid_columns("ProcsNoFee").iter().map(|c| c.2).sum::<i32>(), 575);
        assert_eq!(grid_field_height("ProcsWithFee"), 30);
        assert_eq!(grid_field_height("TreatPlanBenefitsFamily"), 48);
        assert_eq!(grids_available(SheetTypeEnum::Consent), vec!["ProcsWithFee", "ProcsNoFee"]);
        assert!(grids_available(SheetTypeEnum::MedicalHistory).is_empty());
    }
}
