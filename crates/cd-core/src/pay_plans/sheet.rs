//! A payment plan's sheet (Sign & Print and Print with PayPlansUseSheets on): the internal or custom PaymentPlan
//! sheet filled for a patient payment plan (FormPayPlan.PayPlanToSheet) or a dynamic plan
//! (FormPayPlanDynamic.PayPlanToSheet), its PayPlanMain grid (SheetDataTableUtil.GetTable_PatientPayPlanMain and
//! GetTable_DynamicPayPlanMain), its signature box keyed by PayPlans.GetKeyDataForSignature, and the fill window's
//! save (FormSheetFillEdit.SaveSignaturePayPlan: the plan's Signature, and a PDF in the images when the plan is new
//! or its signature changed). The sheet itself is never saved.
use super::PayPlanView;
use crate::account::n2;
use crate::dyn_plans::DynView;
use crate::format::{compare_codes, short_date_raw};
use crate::sheets_fill::{sig, Filled, PickDef};
use crate::sheets_print::grid::{Col, ColAlign, Grid, Row, Title};
use crate::signatures::{self, SigShown};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::NaiveDate;
use std::cmp::Ordering;

/// The plan a payment plan sheet was made for, and the parameters FormSheetFillEdit reads.
#[derive(Clone, Debug, Default)]
pub struct PpSheet {
    /// The "payplan" parameter: the plan as saved by the window (its IsNew as the window's).
    pub plan: PayPlan,
    pub is_new: bool,
    /// The "keyData" parameter: PayPlans.GetKeyDataForSignature (already hashed).
    pub key: String,
    /// "Principal", "totalFinanceCharge" and "totalCostOfLoan".
    pub principal: String,
    pub finance: f64,
    pub cost: String,
}

/// The payment plan window's signature box (a disabled SignatureBoxWrapper): what it shows, and SigChanged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PpSigBox {
    pub points: String,
    pub invalid: bool,
    /// Set by ClearSignature (a blank signature saved from the sheet); never reset in the window.
    pub changed: bool,
}

impl PpSigBox {
    /// FillSignature: nothing for an empty signature, else the stored points (or Invalid Signature).
    pub fn fill(&mut self, shown: Option<SigShown>) {
        if let Some(s) = shown {
            self.points = s.points;
            self.invalid = s.invalid;
        }
    }
    /// ClearSignature.
    pub fn clear(&mut self) {
        self.points.clear();
        self.invalid = false;
        self.changed = true;
    }
    /// SigIsBlank.
    pub fn blank(&self) -> bool {
        self.points.is_empty()
    }
}

/// PayPlanL.MakeSecLogEntries' signature lines: "signed" or "signature invalidated" when the box changed.
pub fn sig_log_text(kind: &str, b: &PpSigBox, old_valid: bool) -> Option<String> {
    if !b.changed {
        return None;
    }
    if !old_valid && !b.blank() && !b.invalid {
        return Some(format!("{kind}Payment Plan signed."));
    }
    if old_valid && (b.invalid || b.blank()) {
        return Some(format!("{kind}Payment Plan signature invalidated."));
    }
    None
}

/// One row of the PayPlanMain data table (its columns by name; Provider and Adjustment absent in a dynamic plan's
/// table unless it has charges awaiting completion).
#[derive(Clone, Debug, Default)]
struct DtRow {
    date: String,
    prov: String,
    descript: String,
    principal: String,
    interest: String,
    due: String,
    payment: String,
    adjustment: String,
    balance: String,
    kind: &'static str,
    bold: bool,
}

/// PIn.Date: a short date, else MinValue.
fn pin_date(s: &str) -> NaiveDate {
    crate::format::parse_short_date(s).unwrap_or(cd_model::table::MIN_DATE)
}

fn pin(s: &str) -> f64 {
    s.trim().replace(',', "").parse::<f64>().unwrap_or(0.0)
}

fn f2(x: f64) -> String {
    format!("{x:.2}")
}

fn max_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(9999, 12, 31).unwrap()
}

/// PaymentSchedule's and PayPlanFrequency's GetDescription, lower cased, for [ChargeFrequency].
fn frequency_text(plan: &PayPlan) -> String {
    if plan.is_dynamic {
        match plan.charge_frequency.0 {
            0 => "weekly".into(),
            1 => "every other week".into(),
            2 => "on a specific day of each month".into(),
            3 => "monthly".into(),
            4 => "quarterly".into(),
            n => n.to_string(),
        }
    } else {
        match plan.pay_schedule.0 {
            0 => "monthly".into(),
            1 => "on a specific day of each month".into(),
            2 => "weekly".into(),
            3 => "biweekly".into(),
            4 => "quarterly".into(),
            n => n.to_string(),
        }
    }
}

/// ReplaceTags.ReplaceOneTag (case-insensitive, the value as a regex replacement).
fn replace_tag(text: &str, tag: &str, value: &str) -> String {
    let re = regex::RegexBuilder::new(&regex::escape(tag)).case_insensitive(true).build().unwrap();
    // .NET's replacement pattern: "$$" is a dollar sign.
    re.replace_all(text, regex::NoExpand(&value.replace("$$", "$"))).into_owned()
}

/// PayPlans.GetTermsAndConditionsString.
pub fn terms_and_conditions(template: &str, plan: &PayPlan) -> String {
    let mut s = replace_tag(template, "[APR]", &crate::report_daily::dotnet_double(plan.apr));
    s = replace_tag(&s, "[PaymentAmt]", &crate::format::currency(plan.pay_amt).replace('$', "$$"));
    s = replace_tag(&s, "[NumOfPayments]", &plan.number_of_payments.to_string());
    replace_tag(&s, "[ChargeFrequency]", &frequency_text(plan))
}

/// PayPlanEdit.ComparePayPlanRowsDT.
fn compare_rows(x: &DtRow, y: &DtRow) -> Ordering {
    let (dx, dy) = (pin_date(&x.date), pin_date(&y.date));
    if dx != dy {
        return dx.cmp(&dy);
    }
    let xr = x.descript.to_lowercase().contains("recalculated based on");
    let yr = y.descript.to_lowercase().contains("recalculated based on");
    if xr != yr {
        return xr.cmp(&yr);
    }
    if xr && yr {
        return pin(&x.principal).partial_cmp(&pin(&y.principal)).unwrap_or(Ordering::Equal);
    }
    if x.kind != y.kind {
        return compare_codes(x.kind, y.kind);
    }
    compare_codes(&x.descript, &y.descript)
}

/// PayPlanEdit.CompareDynamicPayPlanRowsDT.
fn compare_dyn_rows(x: &DtRow, y: &DtRow) -> Ordering {
    let d = |r: &DtRow| if r.date == "TBD" { max_date() } else { pin_date(&r.date) };
    let (dx, dy) = (d(x), d(y));
    if dx != dy {
        return dx.cmp(&dy);
    }
    if x.kind != y.kind {
        return compare_codes(x.kind, y.kind);
    }
    Ordering::Equal
}

impl Session {
    /// The window shows Sign & Print instead of Print: PayPlansUseSheets on and the plan's sheet has a signature box.
    pub fn pay_plan_sheet_has_sig(&mut self) -> Result<bool> {
        if self.db.pref("PayPlansUseSheets")?.as_deref() != Some("1") {
            return Ok(false);
        }
        let def = self.sp_internal_or_custom("PaymentPlan", SheetTypeEnum::PaymentPlan)?;
        Ok(def.fields.iter().any(|f| f.field_type == SheetFieldType::SigBox))
    }

    /// FillSignature of a payment plan window's box with the plan's signature under its key as it stands now.
    pub fn pay_plan_box_refill(&mut self, plan: &PayPlan, b: &mut PpSigBox) -> Result<()> {
        let shown = self.pay_plan_sig_shown(plan)?;
        b.fill(shown);
        Ok(())
    }

    /// PayPlans.GetKeyDataForSignature for a plan as saved.
    pub fn pay_plan_sig_key(&mut self, plan: &PayPlan) -> Result<String> {
        let name = |s: &mut Session, n: i64| -> Result<String> {
            Ok(s.db.select_one::<Patient>(n)?.map(|p| signatures::name_first_or_pref_l(&p.l_name, &p.f_name, &p.preferred)).unwrap_or_default())
        };
        let (pat, guar) = (name(self, plan.pat_num)?, name(self, plan.guarantor)?);
        Ok(signatures::pay_plan_key(plan.apr, plan.number_of_payments, plan.pay_amt, plan.charge_frequency.0 as i64, &pat, &guar))
    }

    /// FormPayPlan.PayPlanToSheet with the keyData parameter set (after SaveData): _totPrinc and _totInt from the
    /// window's debits (adjustments left out), the total cost with the negative adjustments.
    pub fn pay_plan_sheet_pat(&mut self, v: &PayPlanView, opened_new: bool) -> Result<Filled> {
        let neg: f64 = v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal < 0.0).map(|c| c.principal).sum();
        let (mut tp, mut ti) = (0.0, 0.0);
        for c in v.charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.principal >= 0.0) {
            tp += c.principal;
            ti += c.interest;
        }
        self.pay_plan_sheet(&v.plan, opened_new, n2(tp), ti, n2(tp + ti + neg))
    }

    /// FormPayPlanDynamic.PayPlanToSheet: the attached production, the plan's total interest.
    pub fn pay_plan_sheet_dyn(&mut self, v: &DynView, opened_new: bool) -> Result<Filled> {
        let sum = v.sum_attached();
        self.pay_plan_sheet(&v.plan, opened_new, n2(sum), v.total_interest, n2(crate::format::round_money(sum + v.total_interest)))
    }

    /// SheetUtil.CreateSheet of the internal or custom PaymentPlan sheet for the plan's patient, its parameters,
    /// SheetFiller.FillFields (FillFieldsForPaymentPlan, then the static text), CalculateHeights, and the fill
    /// window's Load: the signature boxes show the plan's signature, locked when the plan is signed.
    pub fn pay_plan_sheet(&mut self, plan: &PayPlan, is_new: bool, principal: String, finance: f64, cost: String) -> Result<Filled> {
        let def = self.sp_internal_or_custom("PaymentPlan", SheetTypeEnum::PaymentPlan)?;
        let key = self.pay_plan_sig_key(plan)?;
        let pp = PpSheet { plan: plan.clone(), is_new, key, principal, finance, cost };
        let (mut f, pat) = self.sheet_new(&PickDef { sheet: def }, plan.pat_num, vec![], 0)?;
        f.pay_plan = Some(pp.clone());
        self.fill_pay_plan(&mut f, &pat, &pp)?;
        self.replace_static(&mut f, &pat)?;
        self.sheet_finish(&mut f)?;
        self.pay_plan_sheet_load(&mut f);
        Ok(f)
    }

    /// SheetFiller.FillFieldsForPaymentPlan.
    fn fill_pay_plan(&mut self, f: &mut Filled, pat: &Patient, pp: &PpSheet) -> Result<()> {
        let plan = &pp.plan;
        let title = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let guar = self.db.select_one::<Patient>(pat.guarantor)?.unwrap_or_default();
        let cards = self.db.select::<CreditCard>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        let terms = terms_and_conditions(&self.db.pref("PayPlanTermsAndConditions")?.unwrap_or_default(), plan);
        let today = self.today();
        for x in f.fields.iter_mut() {
            let v = match x.field_name.as_str() {
                "PracticeTitle" => title.clone(),
                "dateToday" => short_date_raw(today),
                "nameLF" => crate::format::patient_lf(pat),
                "guarantor" => crate::format::name_lf(&guar.l_name, &guar.f_name, "", &guar.middle_i),
                "Principal" => pp.principal.clone(),
                "DateOfAgreement" => short_date_raw(plan.pay_plan_date),
                "APR" => format!("{:.1}", plan.apr),
                "totalFinanceCharge" => n2(pp.finance),
                "totalCostOfLoan" => pp.cost.clone(),
                "Note" => plan.note.clone(),
                "ccNumberMaskedWithExp" => cards.iter().map(|c| format!("{} Exp {}", c.cc_number_masked, c.cc_expiration.format("%m/%y"))).collect::<Vec<_>>().join(", "),
                "TermsAndConditions" => terms.clone(),
                _ => continue,
            };
            x.field_value = v;
        }
        Ok(())
    }

    /// The fill window's Load for a payment plan: each signature box filled with the plan's signature (the box is
    /// the field's size), locked (Unlock shown, Save hidden) when the plan has one.
    fn pay_plan_sheet_load(&mut self, f: &mut Filled) {
        let Some(pp) = f.pay_plan.clone() else { return };
        let shown = if pp.plan.signature.is_empty() { None } else { Some(signatures::fill_default(&pp.key, &pp.plan.signature)) };
        for s in f.sigs.iter_mut() {
            s.changed = false;
            s.invalid = false;
            s.strokes.clear();
            if let Some(sh) = &shown {
                if sh.invalid {
                    s.invalid = true;
                } else {
                    s.strokes = sig::strokes(&sh.points);
                }
            }
        }
        f.locked = !pp.plan.signature.is_empty() && !f.sigs.is_empty();
        f.read_only = false;
        f.can_delete = false;
    }

    /// The PayPlanMain grid of a payment plan sheet.
    pub(crate) fn pay_plan_sheet_grids(&mut self, f: &mut Filled, pp: &PpSheet) -> Result<()> {
        let Some(field) = f.fields.iter().find(|x| x.field_type == SheetFieldType::Grid && x.field_name == "PayPlanMain").cloned() else { return Ok(()) };
        let (rows, has_prov, has_adj) = if pp.plan.is_dynamic { self.pp_table_dynamic(&pp.plan)? } else { (self.pp_table_patient(&pp.plan)?, true, true) };
        let mut cols = vec![];
        let mut picks: Vec<fn(&DtRow) -> String> = vec![];
        for (internal, heading, width) in super::super::sheets_fill::grids::grid_columns("PayPlanMain") {
            if (internal == "Adjustment" && !has_adj) || (internal == "Provider" && !has_prov) {
                continue;
            }
            let align = if ["Principal", "Interest", "due", "payment", "balance", "Adjustment"].contains(&internal) { ColAlign::Right } else { ColAlign::Left };
            cols.push(Col { heading: heading.to_string(), width, align });
            picks.push(match internal {
                "ChargeDate" => |r| r.date.clone(),
                "Provider" => |r| r.prov.clone(),
                "Description" => |r| r.descript.clone(),
                "Principal" => |r| r.principal.clone(),
                "Interest" => |r| r.interest.clone(),
                "due" => |r| r.due.clone(),
                "payment" => |r| r.payment.clone(),
                "Adjustment" => |r| r.adjustment.clone(),
                _ => |r| r.balance.clone(),
            });
        }
        let grid_rows = rows.iter().map(|r| Row { cells: picks.iter().map(|p| p(r)).collect(), bold: r.bold, ..Default::default() }).collect();
        let (font, size) = Grid::font_for(&field.font_name, field.font_size);
        f.grids.retain(|(n, _)| n != "PayPlanMain");
        f.grids.push((
            "PayPlanMain".into(),
            Grid { name: "PayPlanMain".into(), title: "PayPlanMain".into(), cols, rows: grid_rows, font, size, font_bold: field.font_is_bold, title_kind: Title::None, footer: None },
        ));
        Ok(())
    }

    fn prov_abbr_of(&mut self, prov_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Provider>(prov_num)?.map(|p| p.abbr).unwrap_or_default())
    }

    fn def_name_of(&mut self, cat: DefCat, def_num: i64) -> Result<String> {
        Ok(self.db.select::<Def>("WHERE DefNum = ? AND Category = ?", (def_num, cat.0))?.first().map(|d| d.item_name.clone()).unwrap_or_default())
    }

    /// PayPlanEdit.CreateRowForPayPlanChargeDT.
    fn pp_charge_row(&mut self, c: &PayPlanCharge, ordinal: usize, is_dynamic: bool, awaiting: bool) -> Result<DtRow> {
        let mut date = short_date_raw(c.charge_date);
        let mut interest = f2(c.interest);
        let mut due = n2(c.principal + c.interest);
        let mut descript = format!("#{}", ordinal + 1);
        if is_dynamic && c.link_type == PayPlanLinkType::Procedure && c.f_key != 0 {
            let p = self.db.select_one::<Procedure>(c.f_key)?.unwrap_or_default();
            if c.charge_date == max_date() && (p.proc_status == ProcStat::TP || p.proc_status == ProcStat::TPi) {
                date = "TBD".into();
                interest = "TBD".into();
                due = "TBD".into();
                descript = "#-".into();
            }
            if let Some(code) = self.db.select_one::<ProcedureCode>(p.code_num)? {
                descript += &format!(" {}", code.proc_code);
                if !code.abbr_desc.is_empty() {
                    descript += &format!(" - {}", code.abbr_desc);
                }
            }
        }
        if !c.note.is_empty() {
            descript += &format!(" {}", c.note);
            if c.note.trim().to_lowercase().contains("recalculated based on") {
                descript = c.note.clone();
            }
        }
        let mut r = DtRow { date, descript, ..Default::default() };
        if awaiting || !is_dynamic {
            r.prov = self.prov_abbr_of(c.prov_num)?;
        }
        if c.principal < 0.0 {
            if !is_dynamic {
                r.adjustment = f2(c.principal);
            }
            r.kind = "adjustment";
        } else {
            r.principal = f2(c.principal);
            r.interest = interest;
            r.due = due;
            if !is_dynamic {
                r.adjustment = f2(0.0);
            }
            r.kind = "charge";
        }
        Ok(r)
    }

    /// The running balance and the bold totals row (both tables end the same way).
    fn pp_totals(rows: &mut Vec<DtRow>, with_adj: bool) {
        let (mut tp, mut ti, mut td, mut tpay, mut tadj, mut bal) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for r in rows.iter_mut() {
            let (p, i, d, pay) = (pin(&r.principal), pin(&r.interest), pin(&r.due), pin(&r.payment));
            let adj = if with_adj { pin(&r.adjustment) } else { 0.0 };
            tp += p;
            ti += i;
            td += d;
            tpay += pay;
            tadj += adj;
            if d > 0.0 {
                bal += d;
            }
            if with_adj && adj < 0.0 {
                bal += adj;
            }
            if pay == 0.0 {
                r.payment = n2(0.0);
            } else {
                bal -= pay;
            }
            r.balance = n2(bal);
            r.bold = false;
        }
        let mut t = DtRow { principal: n2(tp), interest: n2(ti), due: n2(td), payment: n2(tpay), bold: true, ..Default::default() };
        if with_adj {
            t.adjustment = n2(tadj);
        }
        rows.push(t);
    }

    /// SheetDataTableUtil.GetTable_PatientPayPlanMain.
    fn pp_table_patient(&mut self, plan: &PayPlan) -> Result<Vec<DtRow>> {
        if plan.pat_num == 0 || self.db.select_one::<Patient>(plan.pat_num)?.is_none() {
            return Ok(vec![]);
        }
        let charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ? ORDER BY ChargeDate", (plan.pay_plan_num,))?;
        let mut rows = vec![];
        let mut count = 0usize;
        for (i, c) in charges.iter().enumerate() {
            let note = c.note.trim().to_lowercase();
            if note.contains("recalculated based on") || note.contains("expected") || c.charge_type == PayPlanChargeType::Credit {
                count += 1;
                continue;
            }
            rows.push(self.pp_charge_row(c, i - count, false, false)?);
        }
        if plan.plan_num == 0 {
            let rs = self.db.rows(
                "SELECT paysplit.DatePay,paysplit.SplitAmt,paysplit.ProvNum,payment.CheckNum,payment.PayAmt,payment.PayType FROM paysplit LEFT JOIN payment ON paysplit.PayNum=payment.PayNum WHERE paysplit.PayPlanNum = ? ORDER BY DatePay",
                (plan.pay_plan_num,),
            )?;
            for r in rs {
                let (date, amt, prov, check, pay_amt, pay_type) = (r[0].as_date(), r[1].as_f64(), r[2].as_i64(), r[3].as_str().to_string(), r[4].as_f64(), r[5].as_i64());
                let mut d = self.def_name_of(DefCat::PaymentTypes, pay_type)?;
                if !check.is_empty() {
                    d += &format!(" #{check}");
                }
                d += &format!(" {}", crate::format::currency(amt));
                if pay_amt != amt {
                    d += "(split)";
                }
                let p = self.prov_abbr_of(prov)?;
                rows.push(DtRow { date: short_date_raw(date), prov: p, descript: d, principal: f2(0.0), interest: f2(0.0), due: f2(0.0), payment: f2(amt), adjustment: f2(0.0), kind: "pay", ..Default::default() });
            }
        } else {
            let rs = self.db.rows(
                &format!(
                    "SELECT MAX(claimpayment.CheckNum) CheckNum,claimproc.DateCP,MAX(claimpayment.CheckAmt) CheckAmt,claimproc.ClaimPaymentNum,MAX(claimpayment.PayType) PayType,claimproc.ProvNum,SUM(claimproc.InsPayAmt) InsPayAmt \
                     FROM claimproc LEFT JOIN claimpayment ON claimproc.ClaimPaymentNum=claimpayment.ClaimPaymentNum \
                     WHERE PayPlanNum = ? AND claimproc.Status IN ({},{},{}) \
                     GROUP BY claimproc.ClaimNum,claimproc.DateCP,claimproc.ClaimPaymentNum,claimproc.ProvNum ORDER BY claimproc.DateCP",
                    ClaimProcStatus::Received.0,
                    ClaimProcStatus::Supplemental.0,
                    ClaimProcStatus::CapClaim.0
                ),
                (plan.pay_plan_num,),
            )?;
            for r in rs {
                let mut d = self.def_name_of(DefCat::InsurancePaymentType, r[4].as_i64())?;
                if !r[0].as_str().is_empty() {
                    d += &format!(" #{}", r[0].as_str());
                }
                if r[3].as_i64() == 0 {
                    d += "No Finalized Payment";
                } else {
                    let (check, ins) = (r[2].as_f64(), r[6].as_f64());
                    d += &format!(" {}", crate::format::currency(check));
                    if check != ins {
                        d += " (split)";
                    }
                }
                let lname = self.db.select_one::<Provider>(r[5].as_i64())?.map(|p| p.l_name).unwrap_or_default();
                rows.push(DtRow { date: short_date_raw(r[1].as_date()), prov: lname, descript: d, payment: n2(r[6].as_f64()), kind: "pay", ..Default::default() });
            }
        }
        crate::dotnet_sort::sort_by(&mut rows, compare_rows);
        // TBD rows moved to the bottom (a stable OrderBy).
        let (mut a, b): (Vec<DtRow>, Vec<DtRow>) = rows.into_iter().partition(|r| r.date != "TBD");
        a.extend(b);
        let mut out = vec![];
        let mut count = 0usize;
        for (i, r) in a.iter().enumerate() {
            if pin(&r.payment) > 0.0 {
                count += 1;
            }
            out.push(list_row(r, i as i64 - count as i64));
        }
        Self::pp_totals(&mut out, true);
        Ok(out)
    }

    /// SheetDataTableUtil.GetTable_DynamicPayPlanMain: (rows, has the Provider column, has the Adjustment column).
    fn pp_table_dynamic(&mut self, plan: &PayPlan) -> Result<(Vec<DtRow>, bool, bool)> {
        let mut charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ? ORDER BY ChargeDate", (plan.pay_plan_num,))?;
        let links = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (plan.pay_plan_num,))?;
        let splits_db = self.db.select::<PaySplit>("WHERE PayPlanNum = ? ORDER BY DatePay", (plan.pay_plan_num,))?;
        let mut terms = self.dyn_terms_of(plan, &links)?;
        let mut expected = self.dyn_expected(&charges, &mut terms, &links, &splits_db, plan, false, false, None)?;
        let mut awaiting = false;
        if plan.dynamic_pay_plan_tp_option == DynamicPayPlanTPOptions::AwaitComplete {
            // GetListExpectedChargesAwaitingCompletion: the charges for procedures not complete yet, as if treated
            // as complete, dated MaxValue (each production entry paired with the link at its index, as 24.3 does).
            let mut t = self.dyn_terms_of(plan, &links)?;
            t.tp_option = DynamicPayPlanTPOptions::TreatAsComplete;
            let mut with_tp = self.dyn_expected(&charges, &mut t, &links, &splits_db, plan, false, false, None)?;
            let prod = self.production_for_links(&links)?;
            let mut extra = vec![];
            for (i, e) in prod.iter().enumerate() {
                if e.link_type != PayPlanLinkType::Procedure {
                    continue;
                }
                let Some(l) = links.get(i) else { continue };
                let Some(p) = self.db.select_one::<Procedure>(l.f_key)? else { continue };
                if p.proc_status == ProcStat::C {
                    continue;
                }
                for c in with_tp.iter_mut().filter(|c| c.link_type == PayPlanLinkType::Procedure && c.f_key == p.proc_num) {
                    c.charge_date = max_date();
                }
                extra.extend(with_tp.iter().filter(|c| c.link_type == PayPlanLinkType::Procedure && c.f_key == p.proc_num).cloned());
            }
            awaiting = !extra.is_empty();
            expected.extend(extra);
        }
        charges.extend(expected);
        if plan.pat_num == 0 || self.db.select_one::<Patient>(plan.pat_num)?.is_none() {
            return Ok((vec![], awaiting, false));
        }
        // PayPlanEdit.AddRowsForDynamicPayPlanDT.
        let mut dates: Vec<NaiveDate> = vec![];
        for c in &charges {
            if c.charge_date != max_date() && !dates.contains(&c.charge_date) {
                dates.push(c.charge_date);
            }
        }
        let mut merged = vec![];
        for d in &dates {
            let on: Vec<&PayPlanCharge> = charges.iter().filter(|c| c.charge_date == *d).collect();
            let mut m = PayPlanCharge { principal: on.iter().map(|c| c.principal).sum(), interest: on.iter().map(|c| c.interest).sum(), charge_date: *d, ..Default::default() };
            if on.iter().any(|c| c.note == "Down Payment") {
                m.note = "Down payment".into();
            }
            merged.push(m);
        }
        merged.extend(charges.iter().filter(|c| c.charge_date == max_date()).cloned());
        let mut rows = vec![];
        for (i, c) in merged.iter().enumerate() {
            rows.push(self.pp_charge_row(c, i, true, awaiting)?);
        }
        let mut pay_nums: Vec<i64> = vec![];
        for s in &splits_db {
            if !pay_nums.contains(&s.pay_num) {
                pay_nums.push(s.pay_num);
            }
        }
        for n in pay_nums {
            let on: Vec<&PaySplit> = splits_db.iter().filter(|s| s.pay_num == n).collect();
            let amt: f64 = on.iter().map(|s| s.split_amt).sum();
            rows.push(DtRow { date: short_date_raw(on[0].date_pay), descript: "Payment".into(), principal: f2(0.0), interest: f2(0.0), due: f2(0.0), payment: f2(amt), kind: "pay", ..Default::default() });
        }
        crate::dotnet_sort::sort_by(&mut rows, compare_dyn_rows);
        Self::pp_totals(&mut rows, false);
        Ok((rows, awaiting, false))
    }

    /// The Save button of the fill window for a payment plan (VerifyRequiredFields, SaveSignaturePayPlan, the
    /// SheetEdit log entry). Returns the plan as saved.
    pub fn pay_plan_sheet_save(&mut self, f: &mut Filled) -> Result<PayPlan> {
        if let Some(m) = Session::sheet_fill_check(f) {
            return fail(m);
        }
        let plan = self.pay_plan_sheet_save_sig(f)?;
        let text = format!("{} from {}", f.sheet.description, short_date_raw(f.sheet.date_time_sheet.date()));
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::SheetEdit, f.sheet.pat_num, &text, 0)?;
        Ok(plan)
    }

    /// FormSheetFillEdit.SaveSignaturePayPlan (also before Print and PDF): each valid box's signature (GetSignature
    /// under the key) saved to the plan, then a PDF of the sheet in the payment plan image category when the plan is
    /// new or a signature changed and none is invalid.
    pub fn pay_plan_sheet_save_sig(&mut self, f: &mut Filled) -> Result<PayPlan> {
        let Some(mut pp) = f.pay_plan.clone() else { return fail("This is not a payment plan sheet.") };
        let mut valid = true;
        let mut changed = false;
        for s in f.sigs.clone() {
            if s.invalid {
                valid = false;
                continue;
            }
            let points = if s.strokes.is_empty() { String::new() } else { sig::points_text(&s.strokes) };
            pp.plan.signature = signatures::sign_default(&pp.key, &points);
            if !pp.plan.signature.is_empty() {
                pp.plan.sig_is_topaz = false;
            }
            changed = s.changed;
            let old = self.db.select_one::<PayPlan>(pp.plan.pay_plan_num)?.unwrap_or_default();
            self.db.update(&pp.plan, &old)?;
        }
        f.pay_plan = Some(pp.clone());
        if (pp.is_new || changed) && valid {
            self.pay_plan_sheet_archive(f, &pp.plan)?;
        }
        Ok(pp.plan)
    }

    /// The archive PDF: the first shown image category marked for payment plans ("A"), else the first shown, else the
    /// first; "PPArchive{DocNum}_{date}".
    fn pay_plan_sheet_archive(&mut self, f: &Filled, plan: &PayPlan) -> Result<()> {
        let shown = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ImageCats.0,))?;
        let mut cat = shown.iter().find(|d| d.item_value.contains('A')).map_or(0, |d| d.def_num);
        if cat == 0 {
            cat = match shown.first() {
                Some(d) => d.def_num,
                None => match self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ImageCats.0,))?.first() {
                    Some(d) => d.def_num,
                    None => return fail("Error saving document. Unable to find image category."),
                },
            };
        }
        let bytes = self.sheet_pdf(&pay_plan_print_copy(f));
        let Some(pat) = self.db.select_one::<Patient>(plan.pat_num)? else { return fail("Error saving document.") };
        let mut v = self.images_view_for(&pat)?;
        let mut d = self.image_import_named(&mut v, &bytes, "x.pdf", cat).map_err(|_| crate::Error("Error saving document.".into()))?;
        let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
        d.description = format!("PPArchive{}_{}", d.doc_num, short_date_raw(self.today()));
        d.img_type = ImageType::Document;
        d.date_created = crate::tasks_edit::client_now();
        self.db.update(&d, &old)?;
        Ok(())
    }
}

/// PayPlanEdit.CreateRowForPayPlanListDT.
fn list_row(r: &DtRow, ordinal: i64) -> DtRow {
    let note = r.descript.trim().to_lowercase();
    let descript = if note.contains("downpayment") || note.contains("down payment") {
        r.descript.clone()
    } else if note.contains("increased interest:") {
        format!("#{} Increased Interest:", ordinal + 1)
    } else if pin(&r.payment) > 0.0 {
        r.descript.clone()
    } else if r.descript.starts_with("#-") {
        r.descript.replace("#-", "Planned - ")
    } else if r.descript.starts_with('#') {
        let rest = r.descript[1..].trim_start_matches(|c: char| c.is_ascii_digit());
        format!("#{}{}", ordinal + 1, rest)
    } else {
        format!("#{}", ordinal + 1)
    };
    DtRow { descript, kind: r.kind, ..r.clone() }
}

/// The sheet as SheetDrawingJob prints it (GetSigPPHelper): the plan's signature drawn at the wrapper's default size
/// (362 by 79) and scaled to the box less its border; blank when unsigned or invalid.
pub fn pay_plan_print_copy(f: &Filled) -> Filled {
    let mut c = f.clone();
    let Some(pp) = &f.pay_plan else { return c };
    let shown = if pp.plan.signature.is_empty() { None } else { Some(signatures::fill_default(&pp.key, &pp.plan.signature)) };
    for s in c.sigs.iter_mut() {
        s.strokes.clear();
        let Some(sh) = &shown else { continue };
        if sh.invalid || sh.points.is_empty() {
            continue;
        }
        let x = &f.fields[s.field];
        let (sx, sy) = ((x.width - 2) as f32 / 362.0, (x.height - 2) as f32 / 79.0);
        s.strokes = sig::strokes(&sh.points).into_iter().map(|st| st.into_iter().map(|(a, b)| (a * sx, b * sy)).collect()).collect();
    }
    c
}
