//! The ERA's Print and Preview (FormEtrans835Edit.PrintClickHelper): the ERA sheet (SheetInternalType.ERA, or the
//! first custom ERA sheet) filled as SheetFiller.FillFieldsForERA does, its EraClaimsPaid grid laid out claim by claim
//! as SheetUtil.CalculateHeights measures it and SheetDrawingJob.DrawFieldGrid draws it: each claim's ERAGridHeader
//! sheet (FillFieldsForERAGridHeader), its procedures (GetTable_EraClaimsPaid) and its adjustment and remark codes
//! (GetTable_EraClaimsPaidCodes), 25 pixels apart, or one claim per page with EraPrintOneClaimPerPage.
use crate::sheets_fill::{field_from_def, Filled};
use crate::sheets_print::grid::{Col, ColAlign, Grid, Row, Title};
use crate::sheets_print::{draw_text, p, Align, Doc, Extras, Mode, Op, PField};
use crate::x835::{f2, Era, EraClaim};
use crate::{fail, Result, Session};
use cd_model::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use chrono::Timelike;

const TOP: i32 = 40;
const BOTTOM: i32 = 60;

/// decimal.ToString("C2").
fn c2(d: Decimal) -> String {
    crate::format::currency(d.to_f64().unwrap_or(0.0))
}

fn short(d: chrono::NaiveDate) -> String {
    crate::format::short_date_raw(d)
}

/// One row of GetTable_EraClaimsPaid / GetTable_EraClaimsPaidCodes: the claim's ClpSegmentIndex and the cells.
#[derive(Clone, Debug)]
pub struct EraRowData {
    pub clp: usize,
    pub cells: Vec<String>,
}

/// SheetUtil.GetGridColumnsAvailable for the two ERA grids, with DrawFieldGridHelper's alignments (the codes centered).
fn era_cols(name: &str) -> Vec<Col> {
    let c = |h: &str, w: i32, a: ColAlign| Col { heading: h.into(), width: w, align: a };
    use ColAlign::{Center, Left, Right};
    if name == "EraClaimsPaidCodes" {
        return vec![c("Code", 70, Center), c("Description", 730, Left)];
    }
    vec![
        c("Proc Code", 70, Center),
        c("Proc Descript", 100, Left),
        c("Fee Billed", 75, Right),
        c("Pat Resp.", 75, Right),
        c("Contractual", 75, Right),
        c("Payor Red.", 75, Right),
        c("Other Adj", 75, Right),
        c("Ins Paid", 75, Right),
        c("Adj Codes", 90, Right),
        c("Remark Codes", 90, Right),
    ]
}

/// The pieces of an ERA printout: the ERA sheet filled, the grid header sheet (unfilled), the two grids' rows.
pub struct EraPrint {
    pub sheet: Filled,
    pub header: Sheet,
    pub header_fields: Vec<SheetField>,
    pub procs: Vec<EraRowData>,
    pub codes: Vec<EraRowData>,
    pub one_per_page: bool,
    pub claims: Vec<EraClaim>,
}

impl EraPrint {
    /// A claim's grid (DrawFieldGridHelper with its ClpSegmentIndex: the table's rows for that claim).
    pub fn grid(&self, name: &str, field: &SheetField, clp: usize) -> Grid {
        let (font, size) = Grid::font_for(&field.font_name, field.font_size);
        let rows = if name == "EraClaimsPaidCodes" { &self.codes } else { &self.procs };
        Grid {
            name: name.into(),
            title: name.into(),
            cols: era_cols(name),
            rows: rows.iter().filter(|r| r.clp == clp).map(|r| Row { cells: r.cells.clone(), ..Default::default() }).collect(),
            font,
            size,
            font_bold: field.font_is_bold,
            title_kind: Title::None,
            footer: None,
        }
    }

    /// CalculateGridHeightHelper: the grid's printed height at `y`.
    fn grid_height(&self, name: &str, field: &SheetField, clp: usize, y: i32) -> i32 {
        let g = self.grid(name, field, clp);
        let h = g.row_heights();
        g.sheet_rows(&h, y, self.sheet.sheet.height, TOP, BOTTOM).1
    }

    /// SheetUtil.CalculateHeights' ERA branch: the EraClaimsPaid field's height.
    pub fn grid_calc_height(&self, field: &SheetField) -> i32 {
        let printable = self.sheet.sheet.height - TOP - BOTTOM;
        let mut calc = 0;
        for claim in &self.claims {
            let page_max = printable * ((calc / printable) + 1);
            let mut y = field.y_pos;
            if self.one_per_page {
                y = TOP + 1;
                calc += printable;
            }
            y += calc;
            if y <= page_max && y + self.header.height > page_max {
                calc += (page_max + TOP + 1) - y;
            }
            let procs = self.grid_height("EraClaimsPaid", field, claim.clp_segment_index, y);
            let codes = self.grid_height("EraClaimsPaidCodes", field, claim.clp_segment_index, y + procs);
            let mut sub = self.header.height + procs + codes;
            if self.one_per_page {
                if sub > printable {
                    calc += printable * (sub / printable);
                }
            } else {
                sub += 25;
                calc += sub;
            }
        }
        calc
    }
}

impl Session {
    /// SheetDefs.GetInternalOrCustom: the first custom sheet of the type by description, else the internal one.
    fn sheet_internal_or_custom(&mut self, t: SheetTypeEnum, internal: &str) -> Result<crate::setup_sheets::Sheet> {
        let customs = self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (t.0,))?;
        if let Some(d) = customs.first() {
            if let Some(s) = self.sheet_load(d.sheet_def_num)? {
                return Ok(s);
            }
        }
        let hq = self.sheets_hq()?;
        match crate::setup_sheets::internal_sheet(internal, hq) {
            Some(s) => Ok(s),
            None => fail(format!("The internal {internal} sheet is missing.")),
        }
    }

    /// SheetUtil.CreateSheet with no patient: the sheet and its fields in no language.
    fn sheet_bare(def: &crate::setup_sheets::Sheet) -> (Sheet, Vec<SheetField>) {
        let d = &def.def;
        let fields: Vec<SheetField> = def.fields.iter().filter(|f| f.language.trim().is_empty()).map(field_from_def).collect();
        let sheet = Sheet {
            date_time_sheet: {
                let n = chrono::Local::now().naive_local();
                n.with_nanosecond(0).unwrap_or(n)
            },
            font_name: d.font_name.clone(),
            font_size: d.font_size,
            height: d.height,
            sheet_type: d.sheet_type,
            width: d.width,
            description: d.description.clone(),
            is_landscape: d.is_landscape,
            is_multi_page: d.is_multi_page,
            sheet_def_num: d.sheet_def_num,
            has_mobile_layout: d.has_mobile_layout,
            rev_id: d.rev_id,
            ..Default::default()
        };
        (sheet, fields)
    }

    /// The ERA sheet filled for `era` (PrintClickHelper up to SheetPrinting.Print), with its grids' data.
    pub fn era_print(&mut self, era: &Era) -> Result<EraPrint> {
        let def = self.sheet_internal_or_custom(SheetTypeEnum::ERA, "ERA")?;
        let (sheet, mut fields) = Self::sheet_bare(&def);
        // FillFieldsForERA.
        for f in fields.iter_mut() {
            let v = match f.field_name.as_str() {
                "PayerName" => era.payer_name.clone(),
                "PayerID" => era.payer_id.clone(),
                "PayerAddress" => era.payer_address.clone(),
                "PayerCity" => era.payer_city.clone(),
                "PayerState" => era.payer_state.clone(),
                "PayerZip" => era.payer_zip.clone(),
                "PayerContactInfo" => era.payer_contact_info(),
                "PayeeName" => era.payee_name.clone(),
                "PayeeId" => era.payee_id.clone(),
                "TransHandlingDesc" => era.transaction_handling_descript.clone(),
                "PaymentMethod" => era.pay_method_descript.clone(),
                "AcctNumEndingIn" => era.account_num_receiving.clone(),
                "Check#" => era.trans_ref_num.clone(),
                "DateEffective" => short(era.date_effective),
                "InsPaid" => c2(era.ins_paid),
                _ => continue,
            };
            f.field_value = v;
        }
        let mut filled = Filled { sheet, fields, is_new: true, ..Default::default() };
        // FillFieldsInStaticText, with no patient.
        self.replace_static(&mut filled, &Patient::default())?;
        let hdef = self.sheet_internal_or_custom(SheetTypeEnum::ERAGridHeader, "ERAGridHeader")?;
        let (header, header_fields) = Self::sheet_bare(&hdef);
        // GetTable_EraClaimsPaid.
        let mut procs = vec![];
        for c in &era.claims {
            for pr in &c.procs {
                let code = pr.proc_code_adjudicated.clone();
                let descript = if code.is_empty() {
                    String::new()
                } else {
                    self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code.as_str(),))?.first().map(|x| x.abbr_desc.clone()).unwrap_or_default()
                };
                let (mut pat, mut co, mut pi, mut other) = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
                for a in &pr.adjustments {
                    match a.adj_code.as_str() {
                        "PR" => pat += a.adj_amt,
                        "CO" => co += a.adj_amt,
                        "PI" => pi += a.adj_amt,
                        _ => other += a.adj_amt,
                    }
                }
                let mut adj: Vec<String> = vec![];
                for a in &pr.adjustments {
                    if !adj.contains(&a.reason_code) {
                        adj.push(a.reason_code.clone());
                    }
                }
                let mut rem: Vec<String> = vec![];
                for (code, _) in &pr.remarks {
                    if !rem.contains(code) {
                        rem.push(code.clone());
                    }
                }
                procs.push(EraRowData {
                    clp: c.clp_segment_index,
                    cells: vec![code, descript, f2(pr.proc_fee), f2(pat), f2(co), f2(pi), f2(other), f2(pr.ins_paid), adj.join(","), rem.join(",")],
                });
            }
        }
        // GetTable_EraClaimsPaidCodes: each claim's adjustment reason codes, then (after all claims) each claim's remarks.
        let mut codes = vec![];
        for c in &era.claims {
            let mut seen: Vec<String> = vec![];
            for a in c.procs.iter().flat_map(|p| p.adjustments.iter()) {
                if seen.contains(&a.reason_code) {
                    continue;
                }
                seen.push(a.reason_code.clone());
                codes.push(EraRowData { clp: c.clp_segment_index, cells: vec![a.reason_code.clone(), a.reason_descript.clone()] });
            }
        }
        for c in &era.claims {
            let mut seen: Vec<String> = vec![];
            for (code, value) in c.procs.iter().flat_map(|p| p.remarks.iter()) {
                if seen.contains(code) {
                    continue;
                }
                seen.push(code.clone());
                codes.push(EraRowData { clp: c.clp_segment_index, cells: vec![code.clone(), value.clone()] });
            }
        }
        let one_per_page = self.db.pref("EraPrintOneClaimPerPage")?.is_some_and(|v| v == "1");
        Ok(EraPrint { sheet: filled, header, header_fields, procs, codes, one_per_page, claims: era.claims.clone() })
    }

    /// The printout's pages: the ERA sheet's fields, then DrawFieldGrid's claims on each page.
    pub fn era_layout(&mut self, ep: &EraPrint, mode: Mode) -> Doc {
        let sheet = &ep.sheet.sheet;
        let mut fields = Self::sheet_print_fields(&ep.sheet);
        // CalculateHeights for the grid field: grown to the claims' height (by 4% more for growth when printing).
        let mut grid_field: Option<SheetField> = None;
        for pf in fields.iter_mut() {
            if pf.f.field_type == SheetFieldType::Grid && pf.f.field_name == "EraClaimsPaid" {
                let calc = ep.grid_calc_height(&pf.f);
                let growth = if mode == Mode::Print && pf.f.growth_behavior != GrowthBehaviorEnum::None { (calc as f64 * 1.04).ceil() as i32 } else { calc };
                if growth > pf.f.height && pf.f.growth_behavior != GrowthBehaviorEnum::None {
                    pf.f.height = calc;
                }
                grid_field = Some(pf.f.clone());
            }
        }
        let none = |_: &SheetField| None;
        let doc_fields: Vec<PField> = fields;
        let mut doc = crate::sheets_print::layout_ex(sheet, doc_fields, mode, &|_| None, &Extras { heights: &none, draw: &none, grid_x: &|_| None, special: &|_, _, _| {} });
        let Some(field) = grid_field else { return doc };
        let printable = sheet.height - TOP - BOTTOM;
        let count = doc.pages.len();
        let unit = |w: f32| if mode == Mode::Pdf { w } else { p(w) };
        let (mut idx, mut y_prev) = (0usize, 0i32);
        for page in 0..count {
            let mut ops: Vec<Op> = vec![];
            if !(ep.one_per_page && page == 0) {
                let mut step = y_prev;
                let page_min = page as i32 * printable;
                let page_max = (page as i32 + 1) * printable;
                while idx < ep.claims.len() {
                    let claim = &ep.claims[idx];
                    let mut fy = field.y_pos;
                    if ep.one_per_page {
                        fy = TOP + 1;
                        step += printable;
                    }
                    fy += step;
                    if fy >= page_max || (fy <= page_max && fy + ep.header.height > page_max) {
                        break;
                    }
                    if fy <= page_min {
                        step += (page_min + TOP + 1) - fy;
                        fy = page_min + TOP + 1;
                    }
                    // The claim's header sheet, its fields moved to the grid field's place.
                    for hf in &ep.header_fields {
                        let mut f = hf.clone();
                        f.x_pos += field.x_pos;
                        f.y_pos += fy;
                        let v = match f.field_name.as_str() {
                            "Subscriber" => Some(claim.subscriber_name.to_string()),
                            "Patient" => Some(claim.patient_name.to_string()),
                            "ClaimIdentifier" => Some(claim.claim_tracking_number.clone()),
                            "PayorControlNum" => Some(claim.payer_control_number.clone()),
                            "Status" => Some(claim.status_code_descript.clone()),
                            "DateService" => Some(short(claim.date_service_start)),
                            "ClaimFee" => Some(c2(claim.claim_fee)),
                            "InsPaid" => Some(c2(claim.ins_paid)),
                            "PatientResponsibility" => Some(c2(claim.patient_resp_amt)),
                            "DatePayerReceived" => Some(if claim.date_payer_received != crate::x835::MIN_DATE { short(claim.date_payer_received) } else { String::new() }),
                            "ClaimIndexNum" => Some((idx + 1).to_string()),
                            _ => None,
                        };
                        if let (Some(v), true) = (v, f.field_type == SheetFieldType::OutputText) {
                            f.field_value = v;
                        }
                        let (x, y, w, h) = (f.x_pos as f32, (f.y_pos - page_min) as f32, f.width as f32, f.height as f32);
                        match f.field_type {
                            SheetFieldType::Rectangle => ops.push(Op::Rect { x: p(x), y: p(y), w: p(w), h: p(h), width: unit(1.0), color: crate::sheets_print::color(f.item_color) }),
                            SheetFieldType::Line => ops.push(Op::Line { x1: p(x), y1: p(y), x2: p(x + w), y2: p(y + h), width: unit(1.0), color: crate::sheets_print::color(f.item_color) }),
                            SheetFieldType::OutputText | SheetFieldType::StaticText | SheetFieldType::InputField => {
                                draw_text(&mut ops, mode, &f.field_value, &f.font_name, f.font_size, f.font_is_bold, crate::sheets_print::color(f.item_color), (x, y, w, h), Align::of(f.text_align));
                            }
                            _ => {}
                        }
                    }
                    fy += ep.header.height;
                    let procs = ep.grid("EraClaimsPaid", &field, claim.clp_segment_index);
                    procs.draw_page(&mut ops, (field.x_pos, fy, field.width), sheet.width, sheet.height, TOP, BOTTOM, page_min, mode == Mode::Print);
                    let ph = procs.sheet_rows(&procs.row_heights(), fy, sheet.height, TOP, BOTTOM).1;
                    let codes = ep.grid("EraClaimsPaidCodes", &field, claim.clp_segment_index);
                    codes.draw_page(&mut ops, (field.x_pos, fy + ph, field.width), sheet.width, sheet.height, TOP, BOTTOM, page_min, mode == Mode::Print);
                    let ch = codes.sheet_rows(&codes.row_heights(), fy + ph, sheet.height, TOP, BOTTOM).1;
                    let mut sub = ep.header.height + ph + ch;
                    if ep.one_per_page {
                        if sub > printable {
                            step += printable * (sub / printable);
                        }
                    } else {
                        sub += 25;
                        step += sub;
                    }
                    idx += 1;
                    y_prev = step;
                }
            }
            // Drawn with the fields, before the header and footer whiteouts.
            let page_ops = &mut doc.pages[page].ops;
            let tail = usize::from(page > 0) + usize::from(count > 1);
            let at = page_ops.len().saturating_sub(tail);
            page_ops.splice(at..at, ops);
        }
        doc
    }

    /// The Preview's PDF (and the printout's pages for a PDF comparison).
    pub fn era_pdf(&mut self, era: &Era) -> Result<Vec<u8>> {
        let ep = self.era_print(era)?;
        let doc = self.era_layout(&ep, Mode::Pdf);
        Ok(crate::sheets_print::pdf::write(&doc, &ep.sheet.sheet.description))
    }
}
