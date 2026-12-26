//! More of the Account module (ControlAccount in 24.3): the Payment Plans grid (gridPayPlan, FillPaymentPlans over
//! AccountModules.GetPayPlans), installment plans (the Installment Plan button and FormInstallmentPlanEdit), Quick
//! Procs (the quick charge drop-down and typed codes, AddProcAndValidate) and Allocate Unearned (the Payment
//! drop-down's item: FormProcSelect, then the payment window with PaymentEdit.AllocateUnearned's splits).

use crate::account::{f2, n2};
use crate::format::short_date;
use crate::income_transfer::AllocTarget;
use crate::payment::PaymentForm;
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// One row of the Payment Plans grid.
#[derive(Clone, Debug, Default)]
pub struct PayPlanGridRow {
    pub cells: Vec<String>,
    pub pay_plan_num: i64,
    pub installment_plan_num: i64,
    /// A closed plan: gray text.
    pub closed: bool,
    /// The Due Now cell in bold red (payment plan versions 1, 3 and 4, not insurance plans).
    pub due_red: bool,
    /// "Invalid Guarantor" in bold red in the Guarantor column (an installment plan not on the guarantor).
    pub invalid_guarantor: bool,
    /// Yellow background (PayPlans.GetOverChargedPayPlans: a dynamic plan charging more than its production).
    pub overcharged: bool,
}

/// The Payment Plans grid; None from `pay_plan_grid` when 24.3 hides it.
#[derive(Clone, Debug, Default)]
pub struct PayPlanGrid {
    /// (heading, width, right aligned, centered).
    pub columns: Vec<(String, f32, bool, bool)>,
    pub rows: Vec<PayPlanGridRow>,
    /// _patientPortionBalanceTotal.
    pub balance_total: f64,
}

/// FormInstallmentPlanEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct InstallmentEdit {
    pub plan: InstallmentPlan,
    pub is_new: bool,
    pub date_agreement: String,
    pub date_first_pay: String,
    pub monthly_payment: String,
    pub apr: String,
    pub note: String,
}

/// What a quick procedure came to.
#[derive(Clone, Debug, PartialEq)]
pub enum QuickAdd {
    /// Charged complete (Edit Procedure's Save passed silently).
    Done(i64),
    /// The silent Save stopped (a question or a missing entry): 24.3 shows the Edit Procedure window, whose Cancel
    /// deletes the procedure. The procedure, and what stopped the save.
    Window(i64, String),
}

/// A row of Allocate Unearned's FormProcSelect.
#[derive(Clone, Debug)]
pub struct AllocPick {
    pub target: AllocTarget,
    pub cells: Vec<String>,
}

/// Regex.Replace(note, @"\[\[.+?\]\]", "").
fn strip_prompts(note: &str) -> String {
    let mut out = String::new();
    let mut rest = note;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        match after.char_indices().skip(1).find(|(i, _)| after[*i..].starts_with("]]")) {
            Some((end, _)) => {
                out += &rest[..start];
                rest = &after[end + 2..];
            }
            None => break,
        }
    }
    out + rest
}

/// ValidDouble (±100,000,000; blank is 0).
fn valid_double(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    let v: f64 = t.replace(',', "").parse().ok()?;
    (-100_000_000.0..=100_000_000.0).contains(&v).then_some(v)
}

impl Session {
    /// FillPaymentPlans: the grid's rows for the patient (or the whole family when it is selected), or None when
    /// 24.3 hides the grid (no plan for the patient, or only closed paid-off plans with Show Completed off).
    pub fn pay_plan_grid(&mut self, pat_num: i64, family_selected: bool, show_complete: bool) -> Result<Option<PayPlanGrid>> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(None) };
        let mut family = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY CASE WHEN PatNum = Guarantor THEN 0 ELSE 1 END, Birthdate", (pat.guarantor,))?;
        if family.is_empty() {
            family.push(pat.clone());
        }
        // GetAll: intermingled (the family selected) reads the guarantor's account, singlePatient otherwise.
        let single = !family_selected;
        let cur = if family_selected { family[0].clone() } else { pat.clone() };
        let fam = family.iter().map(|p| p.pat_num.to_string()).collect::<Vec<_>>().join(",");
        let raw = self.db.rows(&format!(
            "SELECT SUM(COALESCE(payplancharge.Principal,0)) principal_,SUM(COALESCE(payplancharge.Interest,0)) interest_,\
             SUM(CASE WHEN payplancharge.ChargeDate<=CURDATE() THEN payplancharge.Principal ELSE 0 END) principalDue_,\
             SUM(CASE WHEN payplancharge.ChargeDate<=CURDATE() THEN payplancharge.Interest ELSE 0 END) interestDue_,\
             payplan.Guarantor,payplan.PatNum,payplan.PayPlanDate,payplan.PayPlanNum,payplan.PlanNum,payplan.IsClosed,payplan.PlanCategory,\
             payplan.IsDynamic,payplan.MobileAppDeviceNum \
             FROM payplan LEFT JOIN payplancharge ON payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=0 \
             LEFT JOIN insplan ON insplan.PlanNum=payplan.PlanNum LEFT JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum \
             WHERE payplan.PatNum IN ({fam}) OR payplan.Guarantor IN ({fam}) GROUP BY payplan.PayPlanNum"
        ), ())?;
        // The ledger's split rows (rawPay): the family's splits and those on its plans, hidden unearned types left out.
        let hidden: Vec<String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|d| !d.item_value.is_empty()).map(|d| d.def_num.to_string()).collect();
        let plan_nums: Vec<String> = self
            .db
            .rows(&format!("SELECT PayPlanNum FROM payplan WHERE PatNum IN ({fam}) OR Guarantor IN ({fam}) OR PatNum = {0} OR Guarantor = {0}", cur.pat_num), ())?
            .iter()
            .map(|r| r[0].as_i64().to_string())
            .collect();
        let mut wh = format!("(paysplit.PatNum IN ({fam})");
        if !plan_nums.is_empty() {
            wh += &format!("OR paysplit.PayPlanNum IN ({})", plan_nums.join(","));
        }
        wh += ")";
        if !hidden.is_empty() {
            wh += &format!(" AND paysplit.UnearnedType NOT IN ({}) ", hidden.join(","));
        }
        let pay_rows = self.db.rows(&format!("SELECT paysplit.PayPlanNum,SUM(SplitAmt) FROM paysplit WHERE {wh} GROUP BY paysplit.PayPlanNum"), ())?;
        let paid_splits = |num: i64| pay_rows.iter().filter(|r| r[0].as_i64() == num).map(|r| r[1].as_f64()).sum::<f64>();
        // rawClaimPay's InsPayAmtPayPlan for each claim group's plan.
        let has_overpay = self.db.has_column("claimproc", "IsOverpay");
        let claim_sql = format!(
            "SELECT SUM(CASE WHEN claimproc.PayPlanNum!=0 THEN InsPayAmt ELSE 0 END) InsPayAmtPayPlan,MAX(claimproc.PayPlanNum) PayPlanNum \
             FROM claimproc WHERE ({} (Status IN (1,4,5)) AND (WriteOff!=0 OR InsPayAmt!=0)) AND PatNum IN ({fam}) \
             GROUP BY claimproc.ClaimNum,claimproc.DateCP,claimproc.Status,{}CASE WHEN claimproc.Status=4 THEN claimproc.ClaimPaymentNum ELSE 0 END",
            if has_overpay { "claimproc.IsOverpay=1 OR" } else { "0=1 OR" },
            if has_overpay { "claimproc.IsOverpay," } else { "" }
        );
        let claim_rows = self.db.rows(&claim_sql, ())?;
        let installs = self.db.select::<InstallmentPlan>(&format!("WHERE PatNum IN ({fam})"), ())?;
        let fam_lf = |n: i64| family.iter().find(|p| p.pat_num == n).map(crate::format::patient_lf).unwrap_or_default();
        struct Raw {
            balance: f64,
            closed: bool,
            num: i64,
            inst: i64,
            pat: i64,
            cells: Vec<String>,
            ins: bool,
            due_text: String,
            mobile: bool,
            guar_cell: String,
        }
        let mut list: Vec<Raw> = vec![];
        for r in &raw {
            let pat_cur = r[5].as_i64();
            let guar_cur = r[4].as_i64();
            if pat_cur != cur.pat_num && guar_cur != cur.pat_num && single {
                continue;
            }
            let num = r[7].as_i64();
            let mut paid = paid_splits(num);
            paid += claim_rows.iter().filter(|c| c[1].as_i64() == num).map(|c| c[0].as_f64()).sum::<f64>();
            let dynamic = r[11].as_i64() == 1;
            let (mut princ, mut interest) = (r[0].as_f64(), r[1].as_f64());
            if dynamic {
                // SetPrincipalAndInterestForDynamicPayPlans.
                if let Some(plan) = self.db.select_one::<PayPlan>(num)? {
                    (princ, interest) = self.dyn_principal_interest(&plan)?;
                }
            }
            let princ_due = r[2].as_f64();
            let interest_due = r[3].as_f64();
            let accum_due = princ_due + interest_due;
            let princ_paid = paid - interest_due;
            let tot_cost = princ + interest;
            let due = accum_due - paid;
            let balance = crate::format::round_money(princ - princ_paid);
            let plan_num = r[8].as_i64();
            let date = r[6].as_date();
            let kind = if dynamic { "DPP" } else if plan_num == 0 { "PP" } else { "Ins" };
            let cat = r[10].as_i64();
            let cat_text = if cat == 0 { "None".to_string() } else { self.db.select_one::<Def>(cat)?.map(|d| d.item_name).unwrap_or_default() };
            list.push(Raw {
                balance,
                closed: r[9].as_i64() == 1,
                num,
                inst: 0,
                pat: pat_cur,
                ins: plan_num != 0,
                due_text: if plan_num == 0 { n2(due) } else { n2(0.0) },
                mobile: r[12].as_i64() > 0,
                // payPlan?.PlanNum==0: the guarantor's name only for patient plans.
                guar_cell: if plan_num == 0 { fam_lf(guar_cur) } else { String::new() },
                cells: vec![
                    short_date(date),
                    String::new(),
                    fam_lf(pat_cur),
                    kind.into(),
                    cat_text,
                    n2(princ),
                    n2(tot_cost),
                    n2(paid),
                    n2(princ_paid.max(0.0)),
                    n2(balance),
                ],
            });
        }
        for ip in &installs {
            if ip.pat_num != cur.pat_num && single {
                continue;
            }
            list.push(Raw {
                balance: 0.0,
                closed: false,
                num: 0,
                inst: ip.installment_plan_num,
                pat: ip.pat_num,
                ins: false,
                due_text: f2(ip.monthly_payment),
                mobile: false,
                guar_cell: String::new(),
                cells: vec![short_date(ip.date_agreement), String::new(), fam_lf(ip.pat_num), "IP".into(), "None".into(), String::new(), String::new(), String::new(), String::new(), String::new()],
            });
        }
        // The grid hides with no plan for the patient (unless the family is selected).
        if !list.iter().any(|r| r.pat == pat.pat_num) && !raw.iter().any(|r| r[4].as_i64() == pat.pat_num) && !family_selected {
            return Ok(None);
        }
        let show = |r: &Raw| show_complete || !r.closed || r.balance.abs() > 0.0000001;
        if !show_complete && !list.iter().any(show) {
            return Ok(None);
        }
        let hide_due = self.db.pref("PayPlanHideDueNow")?.as_deref() == Some("1");
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.trim().parse().ok()).unwrap_or(1);
        let mut columns: Vec<(String, f32, bool, bool)> = vec![
            ("Date".into(), 65.0, false, false),
            ("Guarantor".into(), 85.0, false, false),
            ("Patient".into(), 85.0, false, false),
            ("Type".into(), 30.0, false, true),
            ("Category".into(), 60.0, false, true),
            ("Principal".into(), 60.0, true, false),
            ("Total Cost".into(), 60.0, true, false),
            ("Paid".into(), 40.0, true, false),
            ("PrincPaid".into(), 60.0, true, false),
            ("Balance".into(), 60.0, true, false),
        ];
        columns.push(if hide_due { ("Closed".into(), 60.0, false, true) } else { ("Due Now".into(), 60.0, true, false) });
        columns.push(("eClipboard".into(), 65.0, false, true));
        let overcharged = self.overcharged_pay_plans(&raw.iter().map(|r| r[7].as_i64()).collect::<Vec<_>>())?;
        let mut grid = PayPlanGrid { columns, rows: vec![], balance_total: 0.0 };
        for r in list.into_iter().filter(|r| show(r)) {
            let mut row = PayPlanGridRow { pay_plan_num: r.num, installment_plan_num: r.inst, ..Default::default() };
            let mut cells = r.cells.clone();
            if r.inst != 0 && r.pat != cur.guarantor {
                cells[1] = "Invalid Guarantor".into();
                row.invalid_guarantor = true;
            } else {
                cells[1] = r.guar_cell.clone();
            }
            if r.closed {
                cells.push("Closed".into());
                row.closed = true;
            } else if hide_due {
                cells.push(String::new());
            } else {
                cells.push(r.due_text.clone());
                row.due_red = matches!(version, 1 | 3 | 4) && !r.ins;
            }
            cells.push(if r.mobile { "X".into() } else { String::new() });
            row.cells = cells;
            row.overcharged = r.num != 0 && overcharged.contains(&r.num);
            grid.balance_total += r.balance;
            grid.rows.push(row);
        }
        Ok(Some(grid))
    }

    /// PayPlans.GetOverChargedPayPlans: the dynamic plans (started by today) whose debits exceed the production linked
    /// to them, net of insurance, explicit adjustments and payments made outside the plan.
    pub fn overcharged_pay_plans(&mut self, nums: &[i64]) -> Result<Vec<i64>> {
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let links = self.db.select::<PayPlanLink>(&format!("WHERE PayPlanNum IN ({list})"), ())?;
        let charges = self.db.select::<PayPlanCharge>(&format!("WHERE PayPlanNum IN ({list})"), ())?;
        let plans = self.db.select::<PayPlan>(&format!("WHERE PayPlanNum IN ({list})"), ())?;
        let today = self.today();
        let mut out = vec![];
        for plan in plans {
            if plan.date_pay_plan_start > today {
                continue;
            }
            let mut amt = 0.0;
            for link in links.iter().filter(|l| l.pay_plan_num == plan.pay_plan_num) {
                if link.link_type == PayPlanLinkType::Procedure {
                    if let Some(p) = self.db.select_one::<Procedure>(link.f_key)? {
                        if link.amount_override != 0.0 {
                            amt += link.amount_override;
                        } else {
                            amt += p.proc_fee * (p.base_units + p.unit_qty).max(1) as f64;
                            let adjs = self.db.select::<Adjustment>("WHERE ProcNum = ?", (p.proc_num,))?;
                            amt += adjs.iter().filter(|a| a.pat_num == p.pat_num && a.prov_num == p.prov_num && a.clinic_num == p.clinic_num).map(|a| a.adj_amt).sum::<f64>();
                            let mut ins = 0.0;
                            for c in self.db.select::<ClaimProc>("WHERE ProcNum = ?", (p.proc_num,))? {
                                if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim) {
                                    ins += c.ins_pay_amt + c.write_off;
                                } else if matches!(c.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist) {
                                    ins += c.ins_pay_est;
                                    if c.write_off_est_override != -1.0 {
                                        ins += c.write_off_est_override;
                                    } else if c.write_off_est != -1.0 {
                                        ins += c.write_off_est;
                                    }
                                }
                            }
                            amt -= ins;
                            amt -= self.db.select::<PaySplit>("WHERE ProcNum = ? AND PayPlanNum = 0 AND PayPlanChargeNum = 0", (p.proc_num,))?.iter().map(|s| s.split_amt).sum::<f64>();
                        }
                    }
                } else if link.link_type == PayPlanLinkType::Adjustment {
                    if let Some(a) = self.db.select_one::<Adjustment>(link.f_key)? {
                        if link.amount_override != 0.0 {
                            amt += link.amount_override;
                        } else {
                            amt += a.adj_amt;
                            amt -= self.db.select::<PaySplit>("WHERE AdjNum = ? AND PayPlanNum = 0 AND PayPlanChargeNum = 0", (a.adj_num,))?.iter().map(|s| s.split_amt).sum::<f64>();
                        }
                    }
                }
                amt -= charges.iter().filter(|c| c.charge_type == PayPlanChargeType::Debit && c.f_key == link.f_key && c.link_type == link.link_type).map(|c| c.principal).sum::<f64>();
            }
            let over = crate::format::round_money(amt).min(0.0).abs();
            if over > 0.0000001 && plan.is_dynamic {
                out.push(plan.pay_plan_num);
            }
        }
        Ok(out)
    }

    /// Show Completed Pay Plans clicked (Prefs.UpdateBool(AccountShowCompletedPaymentPlans)).
    pub fn set_show_completed_pay_plans(&mut self, on: bool) -> Result<()> {
        self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'AccountShowCompletedPaymentPlans'", (if on { "1" } else { "0" },))?;
        Ok(())
    }

    /// The box's value as the module loads (AccountShowCompletedPaymentPlans).
    pub fn show_completed_pay_plans(&mut self) -> Result<bool> {
        Ok(self.db.pref("AccountShowCompletedPaymentPlans")?.as_deref() == Some("1"))
    }

    /// The Installment Plan button: refused when the family has one, else a new plan on the guarantor dated today.
    pub fn installment_plan_new(&mut self, pat_num: i64) -> Result<InstallmentEdit> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("Patient not found.") };
        if !self.db.select::<InstallmentPlan>("WHERE PatNum = ?", (pat.guarantor,))?.is_empty() {
            return fail("Family already has an installment plan.");
        }
        let today = self.today();
        let plan = InstallmentPlan { pat_num: pat.guarantor, date_agreement: today, date_first_payment: today, ..Default::default() };
        Ok(Self::installment_edit(plan, true))
    }

    /// A double click on an installment plan in the Payment Plans grid.
    pub fn installment_plan_open(&mut self, num: i64) -> Result<InstallmentEdit> {
        let Some(plan) = self.db.select_one::<InstallmentPlan>(num)? else { return fail("The installment plan no longer exists.") };
        Ok(Self::installment_edit(plan, false))
    }

    fn installment_edit(plan: InstallmentPlan, is_new: bool) -> InstallmentEdit {
        InstallmentEdit {
            date_agreement: short_date(plan.date_agreement),
            date_first_pay: short_date(plan.date_first_payment),
            monthly_payment: f2(plan.monthly_payment),
            // float.ToString().
            apr: crate::mounts::float_text(plan.apr),
            note: plan.note.clone(),
            plan,
            is_new,
        }
    }

    /// FormInstallmentPlanEdit's Save.
    pub fn installment_plan_save(&mut self, e: &InstallmentEdit) -> Result<()> {
        let date = |s: &str| crate::format::parse_short_date(s.trim());
        let (Some(agree), Some(first)) = (date(&e.date_agreement).or_else(|| e.date_agreement.trim().is_empty().then_some(cd_model::table::MIN_DATE)), date(&e.date_first_pay).or_else(|| e.date_first_pay.trim().is_empty().then_some(cd_model::table::MIN_DATE))) else {
            return fail("Please enter valid dates.");
        };
        let Some(monthly) = valid_double(&e.monthly_payment) else { return fail("Please enter a valid monthly payment.") };
        let Some(apr) = valid_double(&e.apr) else { return fail("Please enter a valid annual percentage rate (APR).") };
        let mut plan = e.plan.clone();
        plan.date_agreement = agree;
        plan.date_first_payment = first;
        plan.monthly_payment = monthly;
        plan.apr = apr as f32;
        plan.note = e.note.clone();
        if e.is_new {
            self.db.insert(&mut plan)?;
        } else {
            self.db.update(&plan, &e.plan)?;
        }
        Ok(())
    }

    /// FormInstallmentPlanEdit's Delete (after "Are you sure you would like to delete this installment plan?"; a new
    /// plan just closes).
    pub fn installment_plan_delete(&mut self, e: &InstallmentEdit) -> Result<()> {
        if !e.is_new {
            self.db.execute("DELETE FROM installmentplan WHERE InstallmentPlanNum = ?", (e.plan.installment_plan_num,))?;
        }
        Ok(())
    }

    /// The Quick Procs drop-down's items (AccountQuickCharge definitions, not hidden): (name, codes).
    pub fn quick_proc_items(&mut self) -> Result<Vec<(String, String)>> {
        Ok(self
            .db
            .select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::AccountQuickCharge.0,))?
            .into_iter()
            .map(|d| (d.item_name, d.item_value))
            .collect())
    }

    /// ProcedureCodes.GetProcCodesInHiddenCats for the codes of a quick charge item.
    fn quick_hidden_codes(&mut self, codes: &[&str]) -> Result<Vec<String>> {
        let mut out = vec![];
        for c in codes {
            let Some(code) = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (c.to_string(),))?.into_iter().next() else { continue };
            if self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
                out.push(code.proc_code.clone());
            }
        }
        Ok(out)
    }

    /// The Quick Procs button: AccountProcsQuickAdd. Ok(true) when codes may be typed (ProcComplCreate for today),
    /// Ok(false) when only the drop-down opens.
    pub fn quick_proc_start(&mut self) -> Result<bool> {
        self.require(EnumPermType::AccountProcsQuickAdd)?;
        let today = self.today();
        Ok(self.require_dated(EnumPermType::ProcComplCreate, today, 0, -1.0).is_ok())
    }

    /// A quick charge item picked: its codes checked for hidden categories, then each charged (AddProcAndValidate).
    /// Returns what each code came to, or the message refusing them all.
    pub fn quick_proc_item(&mut self, pat_num: i64, codes: &str) -> Result<Vec<std::result::Result<QuickAdd, String>>> {
        self.require(EnumPermType::AccountProcsQuickAdd)?;
        let list: Vec<&str> = codes.split(',').collect();
        let hidden = self.quick_hidden_codes(&list)?;
        if !hidden.is_empty() {
            return fail(format!("Cannot add the following procedures because they are in a hidden category: {}", hidden.join(",")));
        }
        let mut out = vec![];
        for c in list {
            out.push(self.quick_proc_add(pat_num, c)?);
        }
        Ok(out)
    }

    /// AddProcAndValidate: a completed procedure for today on the patient's primary provider (or the code's default
    /// one), then Edit Procedure's Save run silently. Err(message) when the code is refused.
    pub fn quick_proc_add(&mut self, pat_num: i64, code_text: &str) -> Result<std::result::Result<QuickAdd, String>> {
        let Some(code) = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code_text.to_string(),))?.into_iter().next() else {
            return Ok(Err(format!("Invalid Procedure Code: {code_text}")));
        };
        if self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
            return Ok(Err(format!("Cannot add procedure because it is in a hidden category: {}", code.proc_code)));
        }
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("Patient not found.") };
        let now = self.db.now()?;
        let mut p = Procedure {
            unit_qty: 1,
            icd_version: self.db.pref("DxIcdVersion")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0),
            proc_status: ProcStat::D,
            clinic_num: pat.clinic_num,
            code_num: code.code_num,
            date_entry_c: now.date(),
            date_tp: now.date(),
            pat_num,
            proc_date: now.date(),
            tooth_range: String::new(),
            medical_code: code.medical_code.clone(),
            prov_num: if code.prov_num_default != 0 { code.prov_num_default } else { pat.pri_prov },
            ..Default::default()
        };
        // Clinics.GetPlaceService.
        p.place_service = match self.db.select_one::<Clinic>(p.clinic_num)? {
            Some(cl) => cl.default_place_service,
            None => PlaceOfService(self.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)),
        };
        if self.db.pref("EasyHidePublicHealth")?.as_deref() != Some("1") {
            p.site_num = pat.site_num;
        }
        let data = self.ins_data(pat_num)?;
        p.proc_fee = self.proc_fee(&data, &pat, &p)?;
        let mut linker = self.ortho_linker(pat_num)?;
        p.proc_status = ProcStat::D;
        let skip_discount = self.ortho_should_link(&linker, &p, &code.proc_code)?;
        // Procedures.Insert as deleted (DateComplete cleared); the discount plan adjustment only comes with complete.
        p.sec_user_num_entry = self.user.user_num;
        self.dp_before_insert(&mut p)?;
        p.date_complete = cd_model::table::MIN_DATE;
        self.db.insert(&mut p)?;
        let _ = skip_discount;
        p.proc_status = ProcStat::C;
        self.set_ortho_proc_complete(&p, &code)?;
        self.ortho_link_if_needed(&mut linker, &mut p, true)?;
        // FormProcEdit(isQuickAdd): loaded with the procedure complete, the default notes, then Save.
        let mut v = match self.proc_edit_open_as(p.proc_num, true, Some(ProcStat::C)) {
            Ok(v) => v,
            Err(e) => return Ok(Ok(QuickAdd::Window(p.proc_num, e.0))),
        };
        let mut f = self.proc_edit_fields(&v);
        // ProcNotes.SetProcCompleteNoteHelper(isQuickAdd): the treatment plan note, then the complete note (the
        // window's old copy is deleted, as for any new procedure).
        f.note = self.quick_add_note(&v, f.prov_num, &f.note)?;
        match self.proc_edit_save(&mut v, &mut f, &[], false) {
            Ok(crate::proc_edit::ProcSave::Done) => {}
            Ok(crate::proc_edit::ProcSave::Ask(q)) => return Ok(Ok(QuickAdd::Window(p.proc_num, q.text().to_string()))),
            Err(e) => return Ok(Ok(QuickAdd::Window(p.proc_num, e.0))),
        }
        self.quick_proc_after(p.proc_num)?;
        Ok(Ok(QuickAdd::Done(p.proc_num)))
    }

    /// ProcNotes.SetProcCompleteNoteHelper with isQuickAdd (ProcCodeNotes.GetNote for the provider, else the code's
    /// default notes).
    fn quick_add_note(&mut self, v: &crate::proc_edit::ProcEdit, prov_num: i64, current: &str) -> Result<String> {
        let notes = self.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ?", (prov_num, v.proc.code_num))?;
        let get = |status: ProcStat| notes.iter().find(|n| n.proc_status == status).map(|n| n.note.clone()).unwrap_or_else(|| if status == ProcStat::TP { v.code.default_tp_note.clone() } else { v.code.default_note.clone() });
        let mut current = current.to_string();
        let mut default = get(ProcStat::TP);
        if !default.is_empty() {
            default += "\r\n";
        }
        if v.old.proc_status != ProcStat::C && v.proc.proc_status == ProcStat::C {
            default += &get(ProcStat::C);
            if !current.is_empty() && !default.is_empty() {
                current += "\r\n";
            }
            current += &default;
        }
        if v.proc.proc_status == ProcStat::TP && v.old.proc_status == ProcStat::D {
            default += &get(ProcStat::TP);
            if !current.is_empty() && !default.is_empty() {
                current += "\r\n";
            }
            current += &default;
        }
        if self.db.pref("ProcPromptForAutoNote")?.as_deref() != Some("1") {
            current = strip_prompts(&current);
        }
        Ok(current)
    }

    /// After Edit Procedure's OK on a quick procedure (ControlAccount after FormProcEdit): the ProcedureComplete
    /// automations when it is complete. AfterProcsSetComplete ran in the window's Save.
    pub fn quick_proc_after(&mut self, proc_num: i64) -> Result<()> {
        let Some(p) = self.db.select_one::<Procedure>(proc_num)? else { return Ok(()) };
        if p.proc_status == ProcStat::C {
            let codes = self.automation_codes_of(&[p.code_num])?;
            self.automation_trigger(EnumAutomationTrigger::ProcedureComplete, Some(&codes), p.pat_num, 0, &crate::automation::TriggerObj::None)?;
        }
        Ok(())
    }

    /// The Edit Procedure window of a quick procedure closed: Cancel (still deleted) removes it (Procedures.Delete).
    pub fn quick_proc_closed(&mut self, proc_num: i64) -> Result<bool> {
        let Some(p) = self.db.select_one::<Procedure>(proc_num)? else { return Ok(false) };
        if p.proc_status == ProcStat::D {
            self.proc_delete(proc_num)?;
            return Ok(false);
        }
        self.quick_proc_after(proc_num)?;
        Ok(true)
    }

    /// The AccountProcsQuickAdd entry for the codes added.
    pub fn quick_proc_log(&mut self, pat_num: i64, codes: &[String]) -> Result<()> {
        if codes.is_empty() {
            return Ok(());
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::AccountProcsQuickAdd, pat_num, &format!("The following procedures were added via the Quick Charge button from the Account module: {}", codes.join(",")), 0)
    }

    /// The family's unearned amount as the module shows it (labelUnearnedAmt).
    pub fn account_unearned(&mut self, pat_num: i64) -> Result<f64> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(0.0) };
        let fam: Vec<String> = self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = ?", (pat.guarantor,))?.iter().map(|r| r[0].as_i64().to_string()).collect();
        if fam.is_empty() {
            return Ok(0.0);
        }
        // PaySplits.GetUnearnedForAccount: unearned splits not attached to a procedure, hidden types left out.
        let hidden: Vec<String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|d| !d.item_value.is_empty()).map(|d| d.def_num.to_string()).collect();
        let hide = if hidden.is_empty() { String::new() } else { format!("AND UnearnedType NOT IN ({})", hidden.join(",")) };
        let r = self.db.rows(&format!("SELECT COALESCE(SUM(SplitAmt),0) FROM paysplit WHERE PatNum IN ({}) AND UnearnedType!=0 AND ProcNum=0 {hide}", fam.join(",")), ())?;
        Ok(crate::format::round_money(r[0][0].as_f64()))
    }

    /// FormProcSelect as Allocate Unearned opens it (multi-select, with adjustments, no treatment-planned
    /// procedures): the patient's completed procedures and unattached positive adjustments with something left.
    pub fn allocate_picker(&mut self, pat_num: i64, calc: crate::account_entries::CreditCalc) -> Result<(Vec<(String, f32)>, Vec<AllocPick>)> {
        use crate::account_entries::{unpaid_charges, CreditCalc, EntryKind};
        let data = self.charge_data_tp(pat_num, false)?;
        let entries = unpaid_charges(&data, calc);
        let mut columns = vec![("Date".to_string(), 70.0), ("Prov".into(), 55.0), ("Code".into(), 55.0), ("Tooth".into(), 40.0), ("Description".into(), 250.0)];
        if calc == CreditCalc::ExcludeAll {
            columns.push(("Amt".into(), 40.0));
        } else {
            columns.push(("Amt Orig".into(), 90.0));
            columns.push(("Amt End".into(), 90.0));
        }
        let pos_types: Vec<Def> = self.db.select::<Def>("WHERE Category = ? AND ItemValue = '+'", (DefCat::AdjTypes.0,))?;
        let mut rows = vec![];
        for e in &entries {
            let (target, date, code, tooth, desc) = match &e.kind {
                EntryKind::Proc(pe) => {
                    if calc != CreditCalc::ExcludeAll && e.amount_end.abs() <= 0.0000001 {
                        continue;
                    }
                    let p = &pe.proc;
                    let c = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                    let tooth = if p.tooth_num.is_empty() { p.surf.clone() } else { p.tooth_num.clone() };
                    (AllocTarget::Proc(p.proc_num), p.proc_date, c.proc_code, tooth, c.descript)
                }
                EntryKind::Adjustment(a) => {
                    if calc != CreditCalc::ExcludeAll && e.amount_end <= 0.0000001 {
                        continue;
                    }
                    if a.proc_num > 0 {
                        continue;
                    }
                    let name = pos_types.iter().find(|d| d.def_num == a.adj_type).map(|d| d.item_name.clone()).unwrap_or_else(|| "Adjustment".into());
                    (AllocTarget::Adj(a.adj_num), e.date, String::new(), String::new(), name)
                }
                _ => continue,
            };
            let prov = self.db.select_one::<Provider>(e.prov_num)?.map(|x| x.abbr).unwrap_or_default();
            let mut cells = vec![short_date(date), prov, code, tooth, desc, f2(e.amount_original)];
            if calc != CreditCalc::ExcludeAll {
                cells.push(f2(e.amount_end));
            }
            rows.push(AllocPick { target, cells });
        }
        Ok((columns, rows))
    }

    /// Allocate Unearned (toolBarButPay_Click with isPrePay and isIncomeTransfer): with unearned money, the payment
    /// is inserted and the payment window opens as an income transfer with PaymentEdit.AllocateUnearned's splits for
    /// the charges picked (selected in the ledger, or from FormProcSelect).
    pub fn allocate_unearned_payment(&mut self, pat_num: i64, targets: &[AllocTarget]) -> Result<PaymentForm> {
        let unearned = self.account_unearned(pat_num)?;
        let mut f = self.new_payment(pat_num, 0.0, vec![])?;
        let today = self.today();
        let splits = if unearned > 0.0000001 { self.allocate_unearned_splits(f.payment.pay_num, unearned, targets, pat_num, false, today)? } else { vec![] };
        f.transfer = true;
        f.splits = splits;
        self.payment_reinit(&mut f, true)?;
        Ok(f)
    }

    /// RepeatCharges.AllocateUnearned for a posted procedure: with Use Unearned and unearned money of the charge's
    /// types, an income transfer payment allocating it to the procedure (dated the billing date).
    pub(crate) fn repeat_charge_allocate(&mut self, c: &RepeatCharge, p: &Procedure, billing: chrono::NaiveDate) -> Result<()> {
        let Some((note, out)) = self.repeat_charge_alloc_plan(c, p, billing)? else { return Ok(()) };
        let mut pay = Payment {
            clinic_num: p.clinic_num,
            date_entry: billing,
            is_split: true,
            pat_num: c.pat_num,
            pay_date: billing,
            pay_type: 0,
            pay_amt: 0.0,
            pay_note: note,
            ..Default::default()
        };
        pay.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut pay)?;
        for mut s in out {
            s.pay_num = pay.pay_num;
            s.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut s)?;
        }
        Ok(())
    }

    /// What `repeat_charge_allocate` would insert: the payment's note and its splits (None for nothing).
    pub fn repeat_charge_alloc_plan(&mut self, c: &RepeatCharge, p: &Procedure, billing: chrono::NaiveDate) -> Result<Option<(String, Vec<PaySplit>)>> {
        if !c.use_prepay {
            return Ok(None);
        }
        let Some(pat) = self.db.select_one::<Patient>(c.pat_num)? else { return Ok(None) };
        let fam: Vec<String> = self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = ?", (pat.guarantor,))?.iter().map(|r| r[0].as_i64().to_string()).collect();
        if fam.is_empty() {
            return Ok(None);
        }
        // PaySplits.GetUnearnedForPats.
        let hidden: Vec<String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|d| !d.item_value.is_empty()).map(|d| d.def_num.to_string()).collect();
        let hide = if hidden.is_empty() { String::new() } else { format!("AND UnearnedType NOT IN({})", hidden.join(",")) };
        let mut splits = self.db.select::<PaySplit>(&format!("WHERE PatNum IN ({}) AND UnearnedType!=0 AND ProcNum=0 {hide} ORDER BY DatePay", fam.join(",")), ())?;
        if !c.unearned_types.is_empty() {
            let types: Vec<i64> = c.unearned_types.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().parse::<i64>().unwrap_or(0)).collect();
            splits.retain(|s| types.contains(&s.unearned_type));
        }
        if splits.is_empty() {
            return Ok(None);
        }
        let mut amount: f64 = splits.iter().map(|s| s.split_amt).sum();
        if amount <= 0.0000001 {
            return Ok(None);
        }
        // CreateAccountEntries for the procedure: its fee (AccountEntry(Procedure)).
        let entry_amt = p.proc_fee * crate::appt_edit::quantity(p) - p.discount_plan_amt;
        amount = entry_amt.min(amount);
        let mut out = self.allocate_unearned_splits(0, amount, &[AllocTarget::Proc(p.proc_num)], c.pat_num, true, billing)?;
        if out.is_empty() {
            return Ok(None);
        }
        let mut note = String::new();
        for s in out.iter_mut() {
            s.date_entry = billing;
            s.date_pay = billing;
            if s.split_amt > 0.0 {
                if !note.is_empty() {
                    note += ", ";
                }
                note += &crate::format::currency(s.split_amt);
            }
        }
        Ok(Some((format!("Allocated {note} prepayments to repeating charge."), out)))
    }
}
