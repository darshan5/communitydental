//! A treatment plan on paper and as a PDF (ControlTreat's Print with TreatPlanToSheet, 24.3's "Treatment Plans use
//! sheets" path): the plan's lines (ProcTPs: a saved plan's rows, or a current plan's shown rows as LoadTP turns them
//! into ProcTPs), the TreatmentPlan sheet filled (SheetFiller.FillFieldsForTreatPlan), its grids (TreatPlanMain and
//! the two benefit grids of SheetDataTableUtil), the tooth chart legend and the note's box, and the copy kept in the
//! patient's images (SaveTPAsDocument).
use crate::estimates::InsData;
use crate::format::short_date_raw;
use crate::sheets_fill::static_text::{annual_max_at, ded_remain, deductible_at, ins_used, pending};
use crate::sheets_fill::{Filled, PickDef};
use crate::sheets_print::grid::{Col, ColAlign, Grid, Row, Title};
use crate::sheets_print::{self, draw_text, p, Align, Doc, Extras, Mode, Op, PField};
use crate::treat_plan::{TpModule, TpRow, TpRowType};
use crate::{fail, setup_sheets, Result, Session};
use cd_model::*;
use chrono::Datelike;

/// The module's check boxes the sheet reads (TreatPlanToSheet's parameters).
#[derive(Clone, Copy, Debug)]
pub struct TpPrintOpts {
    pub show_discount: bool,
    pub show_max_ded: bool,
    pub show_subtotals: bool,
    pub show_totals: bool,
    pub show_completed: bool,
    pub show_fees: bool,
    pub show_ins: bool,
}

impl Default for TpPrintOpts {
    fn default() -> Self {
        TpPrintOpts { show_discount: true, show_max_ded: true, show_subtotals: true, show_totals: true, show_completed: true, show_fees: true, show_ins: true }
    }
}

/// What the sheet is made from: the plan and its lines (TreatPlan with ListProcTPs).
#[derive(Clone, Debug)]
pub struct TpSheetPlan {
    pub plan: TreatPlan,
    pub lines: Vec<ProcTP>,
}

/// TextRenderer.MeasureText of the legend's words in Arial 9 points (GDI's widths, padding included).
/// The legend's words with their widths (TextRenderer.MeasureText in Arial 9).
pub const LEGEND_WORDS: [(&str, i32); 4] = [("Existing", 50), ("Complete", 61), ("Referred Out", 77), ("Treatment Planned", 112)];

/// Money as decimal.ToString("F") shows it: two places, half away from zero, no negative zero.
fn f2(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    let s = format!("{r:.2}");
    if s == "-0.00" { "0.00".into() } else { s }
}

/// A double as a .NET decimal holds it ((decimal)double keeps 15 significant digits), in millionths so sums stay
/// exact.
fn dec(x: f64) -> i128 {
    if x == 0.0 || !x.is_finite() {
        return 0;
    }
    let digits = 15 - (x.abs().log10().floor() as i32 + 1);
    let scale = 10f64.powi(digits.clamp(0, 15));
    let rounded = (x * scale).round() / scale;
    (rounded * 1_000_000.0).round() as i128
}

fn undec(x: i128) -> f64 {
    x as f64 / 1_000_000.0
}

/// One row of GetTable_TreatPlanMain.
#[derive(Clone, Debug, Default)]
struct MainRow {
    done: String,
    priority: String,
    tth: String,
    surf: String,
    code: String,
    description: String,
    fee: i128,
    pri_ins: i128,
    sec_ins: i128,
    discount: i128,
    pat: i128,
    prognosis: String,
    dx: String,
    abbr: String,
    fee_allowed: i128,
    tax: i128,
    cat_perc: i128,
    color: u32,
    bold: bool,
    prov_num: i64,
    date_tp: chrono::NaiveDate,
    clinic_num: i64,
    total: bool,
}

impl Session {
    /// The plan's lines for printing: a saved plan's ProcTPs (ProcTPs.RefreshForTP); a current plan's shown rows as
    /// LoadTP makes them into ProcTPs (GetProcTPsFromTpRows: procedure rows only, numbered in order).
    pub fn tp_print_lines(&mut self, m: &TpModule, plan: &TreatPlan, rows: &[TpRow]) -> Result<Vec<ProcTP>> {
        if plan.tp_status == TreatPlanStatus::Saved {
            return Ok(self.db.select::<ProcTP>("WHERE TreatPlanNum = ? ORDER BY ItemOrder", (plan.treat_plan_num,))?);
        }
        let attaches = self.db.select::<TreatPlanAttach>("WHERE TreatPlanNum = ?", (plan.treat_plan_num,))?;
        let mut out = vec![];
        for (i, r) in rows.iter().filter(|r| r.row_type == TpRowType::Proc).enumerate() {
            let Some(pr) = m.procs.iter().find(|x| x.proc_num == r.proc_num).cloned() else { continue };
            out.push(ProcTP {
                pat_num: m.ins.patient.pat_num,
                proc_num_orig: pr.proc_num,
                item_order: i as i32,
                priority: attaches.iter().find(|a| a.proc_num == pr.proc_num).map_or(0, |a| a.priority),
                tooth_num_tp: pr.tooth_num.clone(),
                surf: pr.surf.clone(),
                proc_code: m.ins.code(pr.code_num).proc_code,
                descript: r.description.clone(),
                fee_amt: r.fee,
                pri_ins_amt: r.pri_ins,
                sec_ins_amt: r.sec_ins,
                discount: r.discount,
                pat_amt: r.pat,
                prognosis: r.prognosis.clone(),
                dx: r.dx.clone(),
                proc_abbr: r.proc_abbr.clone(),
                fee_allowed: r.fee_allowed,
                tax_amt: r.tax_est,
                prov_num: r.prov_num,
                date_tp: r.date_tp,
                clinic_num: r.clinic_num,
                cat_perc_ucr: r.cat_perc_ucr,
                ..Default::default()
            });
        }
        Ok(out)
    }

    /// SheetDefs.GetSheetsDefault for treatment plans at headquarters: the clinic preference row, else the default
    /// preference's sheet, else the internal TreatmentPlan sheet.
    fn tp_sheet_def(&mut self) -> Result<setup_sheets::Sheet> {
        let cp = self.db.rows("SELECT ValueString FROM clinicpref WHERE PrefName = 'SheetsDefaultTreatmentPlan' AND ClinicNum = 0 LIMIT 1", ())?;
        let num: i64 = match cp.first() {
            Some(r) => r[0].as_str().trim().parse().unwrap_or(0),
            None => self.db.pref("SheetsDefaultTreatmentPlan")?.unwrap_or_default().trim().parse().unwrap_or(0),
        };
        if num != 0 {
            if let Some(s) = self.sheet_load(num)? {
                return Ok(s);
            }
        }
        let hq = self.sheets_hq()?;
        match setup_sheets::internal_sheet("TreatmentPlan", hq) {
            Some(s) => Ok(s),
            None => fail("The internal TreatmentPlan sheet is missing."),
        }
    }

    /// TreatPlanToSheet: the sheet made and filled (FillFieldsForTreatPlan, then the static text).
    pub fn tp_sheet(&mut self, tp: &TpSheetPlan) -> Result<Filled> {
        let def = self.tp_sheet_def()?;
        let (mut f, pat) = self.sheet_new(&PickDef { sheet: def }, tp.plan.pat_num, vec![], 0)?;
        let plan = &tp.plan;
        let clinics = self.db.pref("EasyNoClinics")?.as_deref() != Some("1");
        let heading = {
            let (desc, phone) = if pat.clinic_num == 0 || !clinics {
                (self.db.pref("PracticeTitle")?.unwrap_or_default(), self.db.pref("PracticePhone")?.unwrap_or_default())
            } else {
                let c = self.db.select_one::<Clinic>(pat.clinic_num)?.unwrap_or_default();
                (c.description, c.phone)
            };
            let mut v = desc;
            if phone.chars().count() == 10 {
                v += &format!("\r\n{}", crate::setup_provs::phone_reformat(&phone));
            } else {
                v += &format!("\r\n{phone}");
            }
            v += &format!("\r\n{}, DOB {}", crate::statements::name_fl_formal(&pat), short_date_raw(pat.birthdate));
            if plan.respons_party != 0 {
                let party = self.db.select_one::<Patient>(plan.respons_party)?.unwrap_or_default();
                v += &format!("\r\nResponsible Party: {}", crate::format::name_fl(&party.l_name, &party.f_name, &party.preferred, &party.middle_i));
            }
            if plan.tp_status == TreatPlanStatus::Saved {
                v += &format!("\r\n{}", short_date_raw(plan.date_tp));
            } else {
                v += &format!("\r\n{}", short_date_raw(self.today()));
            }
            v
        };
        let signed = |t: chrono::NaiveDateTime| if t.date().year() > 1880 { crate::format::date_time(t) } else { String::new() };
        let pat_portion: i128 = tp.lines.iter().map(|l| dec(l.pat_amt)).sum();
        for x in f.fields.iter_mut() {
            match x.field_name.as_str() {
                "Heading" => x.field_value = plan.heading.clone(),
                "DateTSigned" => x.field_value = signed(plan.date_t_signed),
                "DateTPracticeSigned" => x.field_value = signed(plan.date_t_practice_signed),
                "defaultHeading" => x.field_value = heading.clone(),
                "Note" => x.field_value = plan.note.clone(),
                "SignatureText" => x.field_value = plan.signature_text.clone(),
                "SignaturePracticeText" => x.field_value = plan.signature_practice_text.clone(),
                "tpPatPortionEst" => x.field_value = f2(undec(pat_portion)),
                _ => {}
            }
        }
        self.replace_static(&mut f, &pat)?;
        Ok(f)
    }

    /// GetTable_TreatPlanMain's rows.
    fn tp_main_rows(&mut self, m: &TpModule, tp: &TpSheetPlan, opts: TpPrintOpts) -> Result<Vec<MainRow>> {
        let procs = self.db.select::<Procedure>("WHERE PatNum = ?", (tp.plan.pat_num,))?;
        let mut rows = vec![];
        let (mut sub, mut tot) = (MainRow::default(), MainRow::default());
        let lines = &tp.lines;
        for (i, l) in lines.iter().enumerate() {
            let mut r = MainRow::default();
            if procs.iter().any(|x| x.proc_num == l.proc_num_orig && x.proc_status == ProcStat::C) {
                r.done = "X".into();
            }
            r.priority = TpModule::def_name(&m.priorities, l.priority);
            r.tth = l.tooth_num_tp.clone();
            r.surf = l.surf.clone();
            r.code = l.proc_code.clone();
            r.description = l.descript.clone();
            r.fee = dec(l.fee_amt);
            r.pri_ins = dec(l.pri_ins_amt);
            r.sec_ins = dec(l.sec_ins_amt);
            r.discount = dec(l.discount);
            r.pat = dec(l.pat_amt);
            r.prognosis = l.prognosis.clone();
            r.abbr = l.proc_abbr.clone();
            r.fee_allowed = dec(l.fee_allowed);
            r.tax = dec(l.tax_amt);
            r.cat_perc = dec(l.cat_perc_ucr);
            r.dx = l.dx.clone();
            r.color = m.priority_color(l.priority);
            r.prov_num = l.prov_num;
            r.date_tp = l.date_tp;
            r.clinic_num = l.clinic_num;
            for t in [&mut sub, &mut tot] {
                t.fee += r.fee;
                t.pri_ins += r.pri_ins;
                t.sec_ins += r.sec_ins;
                t.discount += r.discount;
                t.pat += r.pat;
                if r.fee_allowed > -1_000_000 {
                    t.fee_allowed += r.fee_allowed;
                }
                t.tax += r.tax;
                t.cat_perc += r.cat_perc;
            }
            rows.push(r);
            if opts.show_subtotals && (i == lines.len() - 1 || lines[i + 1].priority != l.priority) {
                let mut s = std::mem::take(&mut sub);
                s.description = "Subtotal".into();
                s.color = m.priority_color(l.priority);
                s.bold = true;
                s.total = true;
                rows.push(s);
            }
        }
        if opts.show_totals {
            tot.description = "Total".into();
            tot.bold = true;
            tot.color = 0;
            tot.total = true;
            rows.push(tot);
        }
        Ok(rows)
    }

    /// GetTable_TreatPlanMain's rows as name=value pairs (for comparing with 24.3's table).
    pub fn tp_main_table(&mut self, m: &TpModule, tp: &TpSheetPlan, opts: TpPrintOpts) -> Result<Vec<Vec<(String, String)>>> {
        let itemized = self.db.pref("TreatPlanItemized")?.as_deref() == Some("1");
        let rows = self.tp_main_rows(m, tp, opts)?;
        Ok(rows
            .iter()
            .map(|r| {
                let amounts = itemized || r.total;
                let money = |v: i128| if amounts { f2(undec(v)) } else { String::new() };
                let argb = if r.color == 0 { -16777216i64 } else { (0xFF00_0000u32 | r.color) as i32 as i64 };
                vec![
                    ("Done", r.done.clone()),
                    ("Priority", r.priority.clone()),
                    ("Tth", r.tth.clone()),
                    ("Surf", r.surf.clone()),
                    ("Code", r.code.clone()),
                    ("Sub", if m.has_subst_code(&r.code, &r.tth) { "X".into() } else { String::new() }),
                    ("Description", r.description.clone()),
                    ("Fee", money(r.fee)),
                    ("Pri Ins", money(r.pri_ins)),
                    ("Sec Ins", money(r.sec_ins)),
                    ("Discount", money(r.discount)),
                    ("Pat", money(r.pat)),
                    ("Prognosis", r.prognosis.clone()),
                    ("Dx", r.dx.clone()),
                    ("Abbr", r.abbr.clone()),
                    ("Allowed", if !amounts { String::new() } else if r.fee_allowed > -1_000_000 { f2(undec(r.fee_allowed)) } else { "X".into() }),
                    ("paramTextColor", argb.to_string()),
                    ("paramIsBold", if r.bold { "True" } else { "False" }.into()),
                    ("Tax Est", money(r.tax)),
                    ("ProvNum", r.prov_num.to_string()),
                    ("ClinicNum", r.clinic_num.to_string()),
                    ("Cat% UCR", money(r.cat_perc)),
                ]
                .into_iter()
                .map(|(a, b)| (a.to_string(), b))
                .collect()
            })
            .collect())
    }

    /// The benefit grids' rows (for comparing).
    pub fn tp_benefits_table(&mut self, pat_num: i64, family: bool) -> Result<Vec<[String; 3]>> {
        self.tp_benefits(pat_num, family)
    }

    /// The TreatPlanMain grid's columns (DisplayFields for the module, the plan type's and Appt removed); for drawing
    /// also FilterColumnsHelper's (the Fee, insurance, discount and Pat columns by the check boxes).
    fn tp_main_columns(&mut self, m: &TpModule, tp: &TpSheetPlan, opts: TpPrintOpts, for_heights: bool) -> Result<Vec<DisplayField>> {
        let mut cols = m.fields.clone();
        let discount_plan = if for_heights {
            // SheetUtil.GetGridHeights: by whether the patient has a discount plan.
            !self.db.select::<DiscountPlanSub>("WHERE PatNum = ?", (tp.plan.pat_num,))?.is_empty()
        } else {
            tp.plan.tp_type == TreatPlanType::Discount
        };
        if discount_plan {
            cols.retain(|c| !["Pri Ins", "Sec Ins", "Allowed"].contains(&c.internal_name.as_str()));
        } else {
            cols.retain(|c| c.internal_name != "DPlan");
        }
        cols.retain(|c| c.internal_name != "Appt");
        if !for_heights {
            let has_tax = cols.iter().any(|c| c.internal_name == "Tax Est");
            if !opts.show_fees {
                cols.retain(|c| c.internal_name != "Fee");
            }
            if !opts.show_ins {
                cols.retain(|c| !["Pri Ins", "Sec Ins", "DPlan", "Allowed"].contains(&c.internal_name.as_str()));
            }
            if !opts.show_discount {
                cols.retain(|c| c.internal_name != "Discount");
            }
            if !opts.show_ins && !opts.show_discount && !has_tax {
                cols.retain(|c| c.internal_name != "Pat");
            }
        }
        Ok(cols)
    }

    /// A sheet grid of the treatment plan: TreatPlanMain, TreatPlanBenefitsFamily or TreatPlanBenefitsIndividual.
    pub fn tp_grid(&mut self, m: &TpModule, field: &SheetField, tp: &TpSheetPlan, opts: TpPrintOpts, for_heights: bool) -> Result<Option<Grid>> {
        let (font, size) = Grid::font_for(&field.font_name, field.font_size);
        let mut grid = Grid { name: field.field_name.clone(), title: field.field_name.clone(), cols: vec![], rows: vec![], font, size, font_bold: field.font_is_bold, title_kind: Title::None, footer: None };
        match field.field_name.as_str() {
            "TreatPlanMain" => {
                let cols = self.tp_main_columns(m, tp, opts, for_heights)?;
                let itemized = self.db.pref("TreatPlanItemized")?.as_deref() == Some("1");
                let rows = self.tp_main_rows(m, tp, opts)?;
                grid.cols = cols
                    .iter()
                    .map(|c| {
                        let right = ["Allowed", "Fee", "Pri Ins", "Sec Ins", "DPlan", "Discount", "Pat", "Tax Est", "Cat% UCR"].contains(&c.internal_name.as_str());
                        Col {
                            heading: if c.description.is_empty() { c.internal_name.clone() } else { c.description.clone() },
                            width: c.column_width,
                            align: if right && !for_heights { ColAlign::Right } else { ColAlign::Left },
                        }
                    })
                    .collect();
                for r in rows {
                    let amounts = itemized || r.total;
                    let money = |v: i128| if amounts { f2(undec(v)) } else { String::new() };
                    let cells = cols
                        .iter()
                        .map(|c| match c.internal_name.as_str() {
                            "Done" => r.done.clone(),
                            "Priority" => r.priority.clone(),
                            "Tth" => r.tth.clone(),
                            "Surf" => r.surf.clone(),
                            "Code" => r.code.clone(),
                            "Sub" => if m.has_subst_code(&r.code, &r.tth) { "X".into() } else { String::new() },
                            "Description" => r.description.clone(),
                            "Fee" => money(r.fee),
                            "Pri Ins" | "DPlan" => money(r.pri_ins),
                            "Sec Ins" => money(r.sec_ins),
                            "Discount" => money(r.discount),
                            "Tax Est" => money(r.tax),
                            "Pat" => money(r.pat),
                            "Allowed" => {
                                if !amounts {
                                    String::new()
                                } else if r.fee_allowed > -1_000_000 {
                                    f2(undec(r.fee_allowed))
                                } else {
                                    "X".into()
                                }
                            }
                            "Cat% UCR" => money(r.cat_perc),
                            "Prognosis" => r.prognosis.clone(),
                            "Dx" => r.dx.clone(),
                            "Abbr" => r.abbr.clone(),
                            "Prov" => if r.prov_num > 0 { m.prov_abbrs.get(&r.prov_num).cloned().unwrap_or_default() } else { String::new() },
                            "DateTP" => if r.date_tp.year() >= 1880 { short_date_raw(r.date_tp) } else { String::new() },
                            "Clinic" => m.clinic_abbrs.get(&r.clinic_num).cloned().unwrap_or_default(),
                            _ => String::new(),
                        })
                        .collect();
                    let c = r.color;
                    let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
                    grid.rows.push(Row { cells, color: rgb, bold: r.bold, lower_border: r.bold.then_some([0, 0, 0]), ..Default::default() });
                }
            }
            "TreatPlanBenefitsFamily" | "TreatPlanBenefitsIndividual" => {
                let family = field.field_name == "TreatPlanBenefitsFamily";
                grid.cols = vec![
                    Col { heading: "BenefitName".into(), width: 150, align: ColAlign::Left },
                    Col { heading: "Primary".into(), width: 75, align: if for_heights { ColAlign::Left } else { ColAlign::Right } },
                    Col { heading: "Secondary".into(), width: 75, align: if for_heights { ColAlign::Left } else { ColAlign::Right } },
                ];
                grid.title_kind = Title::Centered(if family { "Family Insurance Benefits" } else { "Individual Insurance Benefits" }.into());
                if opts.show_ins {
                    let table = self.tp_benefits(tp.plan.pat_num, family)?;
                    for r in table {
                        grid.rows.push(Row { cells: r.to_vec(), ..Default::default() });
                    }
                }
            }
            _ => return Ok(None),
        }
        Ok(Some(grid))
    }

    /// GetTable_TreatPlanBenefitsFamily / Individual: the rows' names with the first two plans' amounts.
    fn tp_benefits(&mut self, pat_num: i64, family: bool) -> Result<Vec<[String; 3]>> {
        let names: &[&str] = if family { &["Family Maximum", "Family Deductible"] } else { &["Annual Maximum", "Deductible", "Deductible Remaining", "Insurance Used", "Pending", "Remaining"] };
        let mut t: Vec<[String; 3]> = names.iter().map(|n| [n.to_string(), String::new(), String::new()]).collect();
        if self.db.select_one::<Patient>(pat_num)?.is_none() {
            return Ok(t);
        }
        let data: InsData = self.ins_data(pat_num)?;
        let today = self.today();
        let hist = if family { vec![] } else { self.hist_list(&data, pat_num, today, -1)? };
        let mut pps = data.pat_plans.clone();
        pps.sort_by_key(|p| p.ordinal);
        for (i, pp) in pps.iter().take(2).enumerate() {
            let sub = data.sub(pp.ins_sub_num);
            let Some(plan) = data.plan(sub.plan_num).cloned() else { continue };
            let c = i + 1;
            if family {
                let max = annual_max_at(&data, plan.plan_num, pp.pat_plan_num, BenefitCoverageLevel::Family);
                if max != -1.0 {
                    t[0][c] = f2(max);
                }
                let ded = deductible_at(&data, plan.plan_num, pp.pat_plan_num, BenefitCoverageLevel::Family);
                if ded != -1.0 {
                    t[1][c] = f2(ded);
                }
                continue;
            }
            let pend = pending(&data, &hist, &plan, pp.pat_plan_num, pat_num, pp.ins_sub_num, today);
            let used = ins_used(&data, &hist, &plan, pp.pat_plan_num, pat_num, pp.ins_sub_num, today);
            t[3][c] = f2(used);
            t[4][c] = f2(pend);
            let max = annual_max_at(&data, plan.plan_num, pp.pat_plan_num, BenefitCoverageLevel::Individual);
            if max != -1.0 {
                let remain = (max - used - pend).max(0.0);
                t[0][c] = f2(max);
                t[5][c] = f2(remain);
            }
            let ded = deductible_at(&data, plan.plan_num, pp.pat_plan_num, BenefitCoverageLevel::Individual);
            let ded_fam = deductible_at(&data, plan.plan_num, pp.pat_plan_num, BenefitCoverageLevel::Family);
            if ded != -1.0 {
                t[1][c] = f2(ded);
                t[2][c] = f2(ded_remain(&hist, &plan, pat_num, ded, ded_fam, today));
            }
        }
        Ok(t)
    }

    /// The treatment plan's pages for the PDF or the printer.
    pub fn tp_layout(&mut self, m: &TpModule, tp: &TpSheetPlan, f: &Filled, opts: TpPrintOpts, mode: Mode) -> Result<Doc> {
        let mut heights = vec![];
        let mut draw = vec![];
        for x in f.fields.iter().filter(|x| x.field_type == SheetFieldType::Grid) {
            if let Some(g) = self.tp_grid(m, x, tp, opts, true)? {
                heights.push((x.field_name.clone(), g));
            }
            if let Some(g) = self.tp_grid(m, x, tp, opts, false)? {
                draw.push((x.field_name.clone(), g));
            }
        }
        // FilterColumnsHelper recenters the main grid on the page.
        let width_page = sheets_print::width_page(&f.sheet);
        let main_x = draw.iter().find(|(n, _)| n == "TreatPlanMain").map(|(_, g)| (width_page - g.width()) / 2);
        let legend = self.tp_legend_colors()?;
        let sheet_width = f.sheet.width;
        // GetSigTPHelper: the plan's own signatures in its boxes.
        let fields: Vec<PField> = Session::sheet_print_fields(f)
            .into_iter()
            .map(|mut x| {
                if matches!(x.f.field_type, SheetFieldType::SigBox | SheetFieldType::SigBoxPractice) {
                    x.strokes = crate::tp_sign::tp_sheet_strokes(&tp.plan, &tp.lines, &x.f);
                }
                x
            })
            .collect();
        let image = self.sheet_image_loader();
        let hfind = |x: &SheetField| heights.iter().find(|(n, _)| *n == x.field_name).map(|(_, g)| g.clone());
        let dfind = |x: &SheetField| draw.iter().find(|(n, _)| *n == x.field_name).map(|(_, g)| g.clone());
        let grid_x = |x: &SheetField| if x.field_name == "TreatPlanMain" { main_x } else { None };
        let chart = if f.fields.iter().any(|x| x.field_type == SheetFieldType::Special && x.field_name == "toothChart") {
            Some(std::sync::Arc::new(self.tp_tooth_chart_image(tp, opts.show_completed)?))
        } else {
            None
        };
        let special = |x: &SheetField, ops: &mut Vec<Op>, y_pos: i32| {
            if x.field_name == "toothChartLegend" {
                draw_legend(ops, mode, x.y_pos, sheet_width, y_pos, &legend);
            }
            if x.field_name == "toothChart" {
                if let Some(img) = &chart {
                    draw_scaled_image(ops, mode, x.x_pos, x.y_pos - y_pos, x.width, x.height, img);
                }
            }
        };
        let ex = Extras { heights: &hfind, draw: &dfind, grid_x: &grid_x, special: &special };
        Ok(sheets_print::layout_ex(&f.sheet, fields, mode, &*image, &ex))
    }

    /// The ChartGraphicColors definitions the legend uses (the shown ones, in order): treatment planned, complete,
    /// existing complete, existing, referred out.
    pub(crate) fn tp_legend_colors(&mut self) -> Result<[[u8; 3]; 5]> {
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ChartGraphicColors.0,))?;
        let mut out = [[0u8; 3]; 5];
        for (i, d) in defs.iter().take(5).enumerate() {
            out[i] = sheets_print::color(d.item_color);
        }
        Ok(out)
    }

    /// SheetPrinting.GetToothChartHelper for a treatment plan: the chart picture (500 by 370) with the referred and
    /// condition procedures, the completed ones when shown, and the plan's procedures as treatment planned
    /// (FilterProceduresForToothChart, sorted by CompareProcListFiltered).
    pub fn tp_tooth_chart_image(&mut self, tp: &TpSheetPlan, show_completed: bool) -> Result<image::RgbaImage> {
        let st = self.tp_tooth_chart_state(tp, show_completed)?;
        Ok(crate::tooth_render::render(&st, 500, 370))
    }

    /// The chart state for the treatment plan's picture.
    pub fn tp_tooth_chart_state(&mut self, tp: &TpSheetPlan, show_completed: bool) -> Result<crate::tooth_chart::ToothChartState> {
        let pat_num = tp.plan.pat_num;
        let all = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6 ORDER BY ProcDate", (pat_num,))?;
        let codes: std::collections::HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let by_code: std::collections::HashMap<String, i64> = codes.values().map(|c| (c.proc_code.clone(), c.code_num)).collect();
        let mut list: Vec<Procedure> = all.iter().filter(|x| matches!(x.proc_status, ProcStat::R | ProcStat::Cn)).cloned().collect();
        if show_completed {
            list.extend(all.iter().filter(|x| matches!(x.proc_status, ProcStat::C | ProcStat::EC | ProcStat::EO)).cloned());
        }
        let universal = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) == 0;
        for l in &tp.lines {
            let mut d = all.iter().find(|x| x.proc_num == l.proc_num_orig).cloned().unwrap_or_default();
            // Tooth.IsValidEntry then Parse (Universal numbering is stored as entered).
            if universal && crate::chart_entry::is_valid_tooth(&l.tooth_num_tp) {
                d.tooth_num = l.tooth_num_tp.clone();
            }
            let code_num = by_code.get(&l.proc_code).copied().unwrap_or(0);
            let surf_area = codes.get(&code_num).is_some_and(|c| c.treat_area == TreatmentArea::Surf);
            d.surf = if surf_area { crate::chart_entry::surf_to_db(&l.surf, &d.tooth_num) } else { l.surf.clone() };
            d.proc_status = ProcStat::TP;
            d.code_num = code_num;
            list.push(d);
        }
        self.procs_chart_state(pat_num, list)
    }

    /// GetToothChartHelper's drawing for a list of procedures: sorted by CompareProcListFiltered (List.Sort) and
    /// painted on the patient's chart with the sheet colors.
    pub(crate) fn procs_chart_state(&mut self, pat_num: i64, mut list: Vec<Procedure>) -> Result<crate::tooth_chart::ToothChartState> {
        sort_proc_list_filtered(&mut list);
        self.sorted_procs_chart_state(pat_num, &list)
    }

    /// The chart for procedures already in CompareProcListFiltered order.
    pub(crate) fn sorted_procs_chart_state(&mut self, pat_num: i64, list: &[Procedure]) -> Result<crate::tooth_chart::ToothChartState> {
        use crate::tooth_chart::PaintProc;
        let codes: std::collections::HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let procs: Vec<PaintProc> = list
            .iter()
            .map(|x| PaintProc {
                code: codes.get(&x.code_num).map(|c| c.proc_code.clone()).unwrap_or_default(),
                stat: x.proc_status,
                tooth: x.tooth_num.clone(),
                surf: x.surf.clone(),
                tooth_range: x.tooth_range.clone(),
                hide_graphics: x.hide_graphics,
            })
            .collect();
        self.tooth_chart_sheet_state(pat_num, &procs)
    }

    /// The treatment plan as a PDF file.
    pub fn tp_pdf(&mut self, m: &TpModule, tp: &TpSheetPlan, f: &Filled, opts: TpPrintOpts) -> Result<Vec<u8>> {
        let doc = self.tp_layout(m, tp, f, opts, Mode::Pdf)?;
        Ok(sheets_print::pdf::write(&doc, &f.sheet.description))
    }

    /// SaveTPAsDocument (not a signature save): the PDF kept once in each shown image category marked for treatment
    /// plans ("R"), as TPArchive{DocNum}.pdf. Returns the documents made.
    pub fn tp_save_document(&mut self, pat_num: i64, pdf: &[u8]) -> Result<Vec<Document>> {
        let cats = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ImageCats.0,))?;
        let cats: Vec<i64> = cats.iter().filter(|d| d.item_value.contains('R')).map(|d| d.def_num).collect();
        self.tp_save_document_in(pat_num, pdf, &cats)
    }

    /// The PDF kept once in each of these image categories, as TPArchive{DocNum}.pdf.
    pub(crate) fn tp_save_document_in(&mut self, pat_num: i64, pdf: &[u8], cats: &[i64]) -> Result<Vec<Document>> {
        if cats.is_empty() {
            return Ok(vec![]);
        }
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let storage = self.image_storage()?;
        let mut out = vec![];
        for &cat in cats {
            let mut d = Document::default();
            self.db.insert(&mut d)?;
            let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
            let mut file = format!("TPArchive{}", d.doc_num);
            d.img_type = ImageType::Document;
            d.date_created = crate::tasks_edit::client_now();
            d.pat_num = pat_num;
            d.doc_category = cat;
            d.description = file.clone();
            match &storage {
                crate::images::Storage::InDatabase => {
                    use base64::Engine;
                    d.raw_base64 = base64::engine::general_purpose::STANDARD.encode(pdf);
                }
                crate::images::Storage::LocalAtoZ(Some(_)) => {
                    let folder = self.images_view_for(&pat)?.pat_folder.clone();
                    while std::path::Path::new(&crate::images::combine(&[&folder, &format!("{file}.pdf")])).exists() {
                        file += "x";
                    }
                    if std::fs::write(crate::images::combine(&[&folder, &format!("{file}.pdf")]), pdf).is_err() {
                        return fail("Error saving document.");
                    }
                }
                _ => return fail("Treatment plans can't be saved to this image storage yet in this program."),
            }
            d.file_name = format!("{file}.pdf");
            self.db.update(&d, &old)?;
            out.push(d);
        }
        Ok(out)
    }
}

/// SheetPrinting.DrawScaledImage: the picture kept in proportion inside the field (GetBoundingBox), its sides in whole
/// points for the PDF.
/// List.Sort with CompareProcListFiltered: by date, then by status (Cn, TP, R, EO, EC, C, D).
pub(crate) fn sort_proc_list_filtered(list: &mut [Procedure]) {
    let idx = |s: ProcStat| match s {
        ProcStat::Cn => 0,
        ProcStat::TP => 1,
        ProcStat::R => 2,
        ProcStat::EO => 3,
        ProcStat::EC => 4,
        ProcStat::C => 5,
        ProcStat::D => 6,
        _ => 0,
    };
    crate::dotnet_sort::sort_by(list, |a, b| if a.proc_date != b.proc_date { a.proc_date.cmp(&b.proc_date) } else { idx(a.proc_status).cmp(&idx(b.proc_status)) });
}

pub(crate) fn draw_scaled_image(ops: &mut Vec<Op>, mode: Mode, x: i32, y: i32, width: i32, height: i32, img: &std::sync::Arc<image::RgbaImage>) {
    let (cw, ch) = (img.width() as i32, img.height() as i32);
    if cw == 0 || ch == 0 {
        return;
    }
    let wf = width as f32 / cw as f32;
    let hf = height as f32 / ch as f32;
    let (bx, by, bw, bh) = if wf < hf {
        (x, y + (height - (ch as f32 * wf) as i32) / 2, width + 1, (ch as f32 * wf) as i32)
    } else {
        (x + (width - (cw as f32 * hf) as i32) / 2, y, (cw as f32 * hf) as i32, height + 1)
    };
    let q = |v: i32| if mode == Mode::Pdf { p(v as f32).trunc() } else { p(v as f32) };
    ops.push(Op::Image { x: q(bx), y: q(by), w: q(bw), h: q(bh), image: img.clone() });
}

/// SheetPrinting.DrawToothChartLegend for a sheet: four colored squares with their words, centered on the sheet.
pub(crate) fn draw_legend(ops: &mut Vec<Op>, mode: Mode, y: i32, width: i32, y_print: i32, colors: &[[u8; 3]; 5]) {
    let total: i32 = LEGEND_WORDS.iter().map(|w| w.1).sum();
    let mut x = 0.5 * (width - (total + 123)) as f32;
    let yp = (y - y_print) as f32;
    let fill = |ops: &mut Vec<Op>, x: f32, w: f32, c: [u8; 3]| ops.push(Op::Fill { x: p(x), y: p(yp), w: p(w), h: p(14.0), color: c, outline: None });
    ops.push(Op::Fill { x: p(x), y: p(yp), w: p(width as f32 - 2.0 * x + 10.0), h: p(14.0), color: [255, 255, 255], outline: None });
    let word = |ops: &mut Vec<Op>, x: f32, i: usize| {
        let (text, w) = LEGEND_WORDS[i];
        draw_text(ops, mode, text, "Arial", 9.0, false, [0, 0, 0], (x + 16.0, yp - 1.0, w as f32, 14.0), Align::Left);
    };
    fill(ops, x, 14.0, colors[3]);
    word(ops, x, 0);
    x += (LEGEND_WORDS[0].1 + 23 + 16) as f32;
    fill(ops, x, 7.0, colors[1]);
    fill(ops, x + 7.0, 7.0, colors[2]);
    word(ops, x, 1);
    x += (LEGEND_WORDS[1].1 + 23 + 16) as f32;
    fill(ops, x, 14.0, colors[4]);
    word(ops, x, 2);
    x += (LEGEND_WORDS[2].1 + 23 + 16) as f32;
    fill(ops, x, 14.0, colors[0]);
    word(ops, x, 3);
}

