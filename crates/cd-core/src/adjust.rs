//! The Edit Adjustment window (FormAdjust in 24.3) and how a new adjustment starts from the Account module
//! (ControlAccount.AddAdjustmentToSelectedProcsHelper), with the procedure picker it opens (FormProcSelect).
use crate::account::f2;
use crate::account_entries::{is_zero, unpaid_charges, AccountEntry, CreditCalc, EntryKind};
use crate::format::{currency, parse_short_date, patient_lf, short_date};
use crate::{fail, security_log, Error, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this adjustment."))
}

/// RigorousAdjustments.
pub const RIGOROUS_ENFORCE_FULLY: i64 = 0;
pub const RIGOROUS_LINK_ONLY: i64 = 1;
pub const RIGOROUS_DONT_ENFORCE: i64 = 2;

/// The window as it opens.
#[derive(Clone, Debug)]
pub struct AdjustView {
    pub adj: Adjustment,
    pub is_new: bool,
    /// The patient's name as 24.3's entries write it (GetNameLF).
    pub patient_name: String,
    pub pos: Vec<Def>,
    pub neg: Vec<Def>,
    pub sel_pos: Option<usize>,
    pub sel_neg: Option<usize>,
    /// A discount plan adjustment: its type can't change ("Discount Plan: name").
    pub discount_plan: Option<String>,
    pub can_save: bool,
    pub can_delete: bool,
    /// Attach and Detach are off while payments or a payment plan use the adjustment.
    pub procs_locked: bool,
    pub has_splits: bool,
    pub on_pay_plan: bool,
    /// Without AdjustmentCreate, only a zero amount may be saved.
    pub check_zero: bool,
    pub rigorous: i64,
    /// Provider and clinic are locked to the attached procedure (EnforceFully); Edit Anyway for Setup users.
    pub prov_locked: bool,
    pub can_edit_anyway: bool,
    pub providers: Vec<Provider>,
    pub clinics: Option<Vec<Clinic>>,
    pub date_entry: String,
    pub adj_date: String,
    pub proc_date: String,
    pub amount: String,
    /// A message 24.3 shows as the window opens (it still opens, read-only).
    pub load_message: Option<String>,
}

/// The attached procedure's breakdown (FillProcedure).
#[derive(Clone, Debug, Default)]
pub struct AdjProcInfo {
    pub proc_date: String,
    pub prov: String,
    pub tooth: String,
    pub descript: String,
    pub fee: String,
    pub writeoff: String,
    pub ins_paid: String,
    pub ins_est: String,
    pub adj: String,
    pub pat_paid: String,
    pub adj_cur: String,
    pub remaining: String,
    pub rem_amt: f64,
    pub is_negative: bool,
}

/// What the user entered.
#[derive(Clone, Debug, Default)]
pub struct AdjInput {
    pub adj_date: String,
    pub proc_date: String,
    pub amount: String,
    pub sel_pos: Option<usize>,
    pub sel_neg: Option<usize>,
    pub prov_num: i64,
    pub clinic_num: i64,
    pub note: String,
    pub proc_num: i64,
}

/// The OK/Cancel questions Save can ask; answered ones are passed back in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdjQuestion {
    /// "Remaining amount is negative.  Continue?"
    NegativeRemaining,
    /// "The provider for the associated payment splits will be changed..."
    SplitProvider,
}

impl AdjQuestion {
    pub fn text(self) -> &'static str {
        match self {
            AdjQuestion::NegativeRemaining => "Remaining amount is negative.  Continue?",
            AdjQuestion::SplitProvider => "The provider for the associated payment splits will be changed to match the provider on the adjustment.",
        }
    }
}

pub enum AdjSave {
    Saved,
    Ask(AdjQuestion),
}

/// A row of the procedure picker.
#[derive(Clone, Debug)]
pub struct ProcPick {
    pub proc: Procedure,
    pub cells: Vec<String>,
}

/// The procedure picker as FormAdjust opens it: completed procedures with what is left on them.
#[derive(Clone, Debug)]
pub struct ProcPicker {
    pub calc: CreditCalc,
    pub columns: Vec<(String, f32)>,
    pub rows: Vec<ProcPick>,
    pub entries: Vec<AccountEntry>,
}

/// ValidDouble's parse: empty is valid (no value), anything else must be a number within ±100,000,000.
fn parse_amount(text: &str) -> std::result::Result<Option<f64>, ()> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let v: f64 = t.replace(',', "").parse().map_err(|_| ())?;
    if !(-100_000_000.0..=100_000_000.0).contains(&v) {
        return Err(());
    }
    Ok(Some(v))
}

/// ValidDate: empty is valid (no date).
fn parse_date(text: &str) -> std::result::Result<NaiveDate, ()> {
    if text.trim().is_empty() {
        return Ok(cd_model::table::MIN_DATE);
    }
    parse_short_date(text).ok_or(())
}

impl Session {
    pub(crate) fn adj_types_allowed(&mut self, value: &str) -> Result<Vec<Def>> {
        self.adj_types(value)
    }

    fn adj_types(&mut self, value: &str) -> Result<Vec<Def>> {
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 AND ItemValue = ? ORDER BY ItemOrder", (DefCat::AdjTypes.0, value))?;
        let mut out = vec![];
        for d in defs {
            if self.adj_type_allowed(d.def_num)? {
                out.push(d);
            }
        }
        Ok(out)
    }

    /// GroupPermissions.HasPermissionForAdjType: refused only when every group of the user denies this type.
    pub fn adj_type_allowed(&mut self, def_num: i64) -> Result<bool> {
        let groups = self.groups.clone();
        if groups.is_empty() {
            return Ok(true);
        }
        let list = groups.iter().map(|g| g.to_string()).collect::<Vec<_>>().join(",");
        let rows = self.db.select::<GroupPermission>(&format!("WHERE PermType = ? AND UserGroupNum IN ({list}) AND (FKey = ? OR FKey = 0)"), (EnumPermType::AdjustmentTypeDeny.0, def_num))?;
        Ok(rows.is_empty() || rows.len() != groups.len())
    }

    /// AddAdjustmentToSelectedProcsHelper: a new adjustment for the patient, or for the one procedure selected.
    pub fn new_adjustment(&mut self, pat_num: i64, selected_procs: &[i64]) -> Result<Adjustment> {
        if selected_procs.contains(&0) {
            return fail("You can only select procedures.");
        }
        if selected_procs.len() > 1 {
            return not_built("Adjusting several procedures at once (Add Multiple Adjustments)");
        }
        if self.db.select::<Program>("WHERE ProgName = 'Transworld' AND Enabled = 1", ())?.first().is_some() {
            return not_built("Adjustments with Transworld collections turned on");
        }
        let pat = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| Error("The patient no longer exists.".into()))?;
        let today = self.today();
        let mut a = Adjustment { date_entry: today, adj_date: today, proc_date: today, prov_num: pat.pri_prov, pat_num, clinic_num: pat.clinic_num, ..Default::default() };
        if let Some(&proc_num) = selected_procs.first() {
            if !self.db.select::<OrthoProcLink>("WHERE ProcNum = ?", (proc_num,))?.is_empty() {
                return fail("Procedures linked to ortho cases cannot be adjusted.");
            }
            let p = self.db.select_one::<Procedure>(proc_num)?.unwrap_or_default();
            self.require_dated(EnumPermType::ProcCompleteAddAdj, self.proc_date_for_perm(&p), p.code_num, p.proc_fee)?;
            a.proc_num = proc_num;
            a.prov_num = p.prov_num;
            a.clinic_num = p.clinic_num;
            a.pat_num = p.pat_num;
        }
        Ok(a)
    }

    /// Procedures.GetDateForPermCheck: completed procedures by their date, others by when they were entered.
    pub(crate) fn proc_date_for_perm(&self, p: &Procedure) -> NaiveDate {
        if matches!(p.proc_status, ProcStat::C | ProcStat::EC | ProcStat::EO) {
            p.proc_date
        } else {
            p.date_entry_c
        }
    }

    /// FormAdjust_Load. `name_pat` is the patient 24.3 names in its entries: the current patient (or, for a new one
    /// on another member's procedure, that member).
    pub fn adjust_open(&mut self, adj: Adjustment, is_new: bool, name_pat: i64) -> Result<AdjustView> {
        if self.db.select::<Program>("WHERE ProgName = 'Transworld' AND Enabled = 1", ())?.first().is_some() {
            return not_built("Adjustments with Transworld collections turned on");
        }
        let pat = self.db.select_one::<Patient>(name_pat)?.unwrap_or_default();
        let mut check_zero = false;
        let mut can_save = true;
        let mut can_delete = true;
        let mut procs_locked = false;
        let mut has_splits = false;
        let mut on_pay_plan = false;
        let mut discount_plan = None;
        let mut load_message = None;
        let type_def = self.db.select_one::<Def>(adj.adj_type)?;
        if is_new {
            let now = self.db.now()?.date();
            if self.require_dated(EnumPermType::AdjustmentCreate, now, 0, -1.0).is_err() {
                if !self.has_permission(EnumPermType::AdjustmentEditZero)? {
                    return fail(format!("Not authorized for\r\n{}", EnumPermType::AdjustmentCreate.name()));
                }
                check_zero = true;
            }
        } else {
            let allowed_type = self.adj_type_allowed(adj.adj_type)?;
            let edit = if !allowed_type {
                Err(Error(format!(
                    "Not authorized.\r\nA user with the SecurityAdmin permission must grant you access for adjustment type:\r\n{}",
                    type_def.as_ref().map_or(String::new(), |d| d.item_name.clone())
                )))
            } else {
                self.require_dated(EnumPermType::AdjustmentEdit, adj.adj_date, 0, -1.0)
            };
            if let Err(e) = edit {
                load_message = Some(e.0);
                can_save = false;
                can_delete = false;
                let today = self.db.now()?.date();
                if allowed_type && self.has_permission(EnumPermType::AdjustmentEditZero)? && adj.adj_amt == 0.0 && adj.date_entry == today {
                    can_delete = true;
                }
            }
            on_pay_plan = !self.db.select::<PayPlanLink>("WHERE FKey = ? AND LinkType = ?", (adj.adj_num, PayPlanLinkType::Adjustment.0))?.is_empty();
            has_splits = !self.db.select::<PaySplit>("WHERE AdjNum = ?", (adj.adj_num,))?.is_empty();
            procs_locked = has_splits || on_pay_plan;
            if type_def.as_ref().is_some_and(|d| d.item_value == "dp") {
                discount_plan = Some(format!("Discount Plan: {}", type_def.as_ref().map_or(String::new(), |d| d.item_name.clone())));
            }
        }
        let value = type_def.as_ref().map_or(String::new(), |d| d.item_value.clone());
        let amount = match value.as_str() {
            "+" => f2(adj.adj_amt),
            "-" | "dp" => f2(-adj.adj_amt),
            _ => String::new(),
        };
        let rigorous: i64 = self.db.pref("RigorousAdjustments")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let prov_locked = adj.proc_num != 0 && rigorous == RIGOROUS_ENFORCE_FULLY;
        let can_edit_anyway = self.has_permission(EnumPermType::Setup)?;
        let pos = self.adj_types("+")?;
        let neg = self.adj_types("-")?;
        let sel_pos = pos.iter().position(|d| d.def_num == adj.adj_type);
        let sel_neg = neg.iter().position(|d| d.def_num == adj.adj_type);
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let providers = self.providers_for_clinic(adj.clinic_num, clinics_on)?;
        let clinics = if clinics_on { Some(self.db.select::<Clinic>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?) } else { None };
        Ok(AdjustView {
            patient_name: patient_lf(&pat),
            is_new,
            pos,
            neg,
            sel_pos,
            sel_neg,
            discount_plan,
            can_save,
            can_delete,
            procs_locked,
            has_splits,
            on_pay_plan,
            check_zero,
            rigorous,
            prov_locked,
            can_edit_anyway,
            providers,
            clinics,
            date_entry: short_date(adj.date_entry),
            adj_date: short_date(adj.adj_date),
            proc_date: if chrono::Datelike::year(&adj.proc_date) > 1880 { short_date(adj.proc_date) } else { String::new() },
            amount,
            load_message,
            adj,
        })
    }

    /// Providers.GetProvsForClinic: every visible provider without clinics; with clinics, those not restricted to
    /// other clinics.
    pub fn providers_for_clinic(&mut self, clinic_num: i64, clinics_on: bool) -> Result<Vec<Provider>> {
        let all = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        if !clinics_on {
            return Ok(all);
        }
        let links = self.db.select::<ProviderClinicLink>("", ())?;
        Ok(all.into_iter().filter(|p| {
            let mine: Vec<&ProviderClinicLink> = links.iter().filter(|l| l.prov_num == p.prov_num).collect();
            mine.is_empty() || mine.iter().any(|l| l.clinic_num == clinic_num)
        }).collect())
    }

    /// FillProcedure: the attached procedure and what would remain with this adjustment (`adj_cur`, signed).
    pub fn adjust_proc_info(&mut self, proc_num: i64, adj_num: i64, adj_cur: f64) -> Result<AdjProcInfo> {
        if proc_num == 0 {
            return Ok(AdjProcInfo::default());
        }
        let p = self.db.select_one::<Procedure>(proc_num)?.unwrap_or_default();
        let cps = self.db.select::<ClaimProc>("WHERE PatNum = ?", (p.pat_num,))?;
        let adjs: Vec<Adjustment> = self.db.select::<Adjustment>("WHERE PatNum = ?", (p.pat_num,))?.into_iter().filter(|a| a.proc_num == p.proc_num && a.adj_num != adj_num).collect();
        let mine: Vec<&ClaimProc> = cps.iter().filter(|c| c.proc_num == p.proc_num).collect();
        let excluded = |s: ClaimProcStatus| matches!(s, ClaimProcStatus::Preauth | ClaimProcStatus::CapEstimate | ClaimProcStatus::CapComplete | ClaimProcStatus::Estimate | ClaimProcStatus::InsHist);
        let wo = -mine.iter().filter(|c| !excluded(c.status)).map(|c| c.write_off).sum::<f64>();
        let ins_paid = -mine.iter().filter(|c| !excluded(c.status)).map(|c| c.ins_pay_amt).sum::<f64>();
        let ins_est = -mine.iter().filter(|c| c.status == ClaimProcStatus::NotReceived).map(|c| c.ins_pay_est).sum::<f64>();
        let adj_total: f64 = adjs.iter().map(|a| a.adj_amt).sum();
        let pat_paid = -self.db.select::<PaySplit>("WHERE ProcNum = ?", (p.proc_num,))?.iter().map(|s| s.split_amt).sum::<f64>();
        let fee_total = crate::appt_edit::quantity(&p) * p.proc_fee;
        // ClaimProcs.GetPatPortion.
        let mut pat_port = fee_total;
        for c in mine.iter().filter(|c| c.status != ClaimProcStatus::Preauth) {
            if matches!(c.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist) {
                let wo_est = if c.write_off_est_override != -1.0 { c.write_off_est_override } else if c.write_off_est != -1.0 { c.write_off_est } else { 0.0 };
                pat_port -= c.ins_pay_est + wo_est;
            }
            if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim) {
                pat_port -= c.ins_pay_amt + c.write_off;
            }
        }
        pat_port += adj_total;
        let pat_port = crate::format::round_money(pat_port);
        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
        let prov = self.db.select_one::<Provider>(p.prov_num)?.map(|x| x.abbr).unwrap_or_default();
        let blank0 = |x: f64| if x == 0.0 { String::new() } else { f2(x) };
        let rem = adj_cur + pat_paid + pat_port;
        Ok(AdjProcInfo {
            proc_date: short_date(p.proc_date),
            prov,
            tooth: p.tooth_num.clone(),
            descript: code.descript,
            fee: f2(fee_total),
            writeoff: blank0(wo),
            ins_paid: blank0(ins_paid),
            ins_est: blank0(ins_est),
            adj: blank0(adj_total),
            pat_paid: blank0(pat_paid),
            adj_cur: blank0(adj_cur),
            remaining: currency(rem),
            rem_amt: rem,
            is_negative: adj_cur < 0.0,
        })
    }

    /// The amount as this adjustment would add it: positive for an addition, negative for a subtraction or a discount plan.
    pub fn signed_amount(v: &AdjustView, amount: &str, sel_pos: Option<usize>, sel_neg: Option<usize>) -> f64 {
        let Ok(Some(x)) = parse_amount(amount) else { return 0.0 };
        if sel_pos.is_some() {
            x
        } else if sel_neg.is_some() || v.discount_plan.is_some() {
            -x
        } else {
            0.0
        }
    }

    /// Save (butSave_Click). `answered` are the questions already answered OK.
    pub fn adjust_save(&mut self, v: &AdjustView, inp: &AdjInput, answered: &[AdjQuestion]) -> Result<AdjSave> {
        let fix = || Error("Please fix data entry error first.".into());
        let adj_date = parse_date(&inp.adj_date).map_err(|_| fix())?;
        let proc_date = parse_date(&inp.proc_date).map_err(|_| fix())?;
        let amount = parse_amount(&inp.amount).map_err(|_| fix())?;
        self.global_date_lock(EnumPermType::AdjustmentEdit, adj_date)?;
        if amount.unwrap_or(0.0) != 0.0 || !self.has_permission(EnumPermType::AdjustmentEditZero)? {
            if v.is_new {
                self.require_dated(EnumPermType::AdjustmentCreate, adj_date, 0, -1.0)?;
            }
        }
        let is_dp = v.discount_plan.is_some();
        if adj_date > self.today() && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
            return fail("Adjustment date can not be in the future.");
        }
        let Some(amount) = amount else { return fail("Please enter an amount.") };
        if !is_dp && inp.sel_neg.is_none() && inp.sel_pos.is_none() {
            return fail("Please select a type first.");
        }
        if v.rigorous == RIGOROUS_ENFORCE_FULLY && inp.proc_num == 0 {
            return fail("You must attach a procedure to the adjustment.");
        }
        if !v.is_new {
            let link = self.db.select::<PayPlanLink>("WHERE FKey = ? AND LinkType = ?", (v.adj.adj_num, PayPlanLinkType::Adjustment.0))?.into_iter().next();
            if let Some(link) = link {
                let dynamic = self.db.select_one::<PayPlan>(link.pay_plan_num)?.is_some_and(|p| p.is_dynamic);
                let value = if inp.sel_neg.is_some() { -amount } else { amount };
                if dynamic && value < 0.0 {
                    return fail("This adjustment is attached to a payment plan and it cannot be negative.");
                }
            }
        }
        let adj_cur = Session::signed_amount(v, &inp.amount, inp.sel_pos, inp.sel_neg);
        let info = self.adjust_proc_info(inp.proc_num, v.adj.adj_num, adj_cur)?;
        if inp.proc_num != 0 && info.rem_amt < 0.0 && info.is_negative {
            match self.db.pref("AdjustmentBlockNegativeExceedingPatPortion")?.and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) {
                // EnumAdjustmentBlockOrWarn: 0 Warn, 1 Block, 2 Allow.
                0 if !answered.contains(&AdjQuestion::NegativeRemaining) => return Ok(AdjSave::Ask(AdjQuestion::NegativeRemaining)),
                1 => return fail("Cannot create a negative adjustment exceeding the remaining amount on the procedure."),
                _ => {}
            }
        }
        let mut change_split_prov = false;
        let mut splits = vec![];
        if v.is_new {
            if self.require_dated(EnumPermType::AdjustmentCreate, adj_date, 0, -1.0).is_err() && !v.check_zero {
                return fail(format!("Not authorized for\r\n{}", EnumPermType::AdjustmentCreate.name()));
            }
        } else {
            self.require_dated(EnumPermType::AdjustmentEdit, adj_date, 0, -1.0)?;
            if v.adj.prov_num != inp.prov_num {
                splits = self.db.select::<PaySplit>("WHERE AdjNum = ?", (v.adj.adj_num,))?;
                let rigorous_acct: i64 = self.db.pref("RigorousAccounting")?.and_then(|x| x.parse().ok()).unwrap_or(0);
                for s in &splits {
                    let pay_date = self.db.select_one::<Payment>(s.pay_num)?.map_or(cd_model::table::MIN_DATE, |p| p.pay_date);
                    self.require_dated(EnumPermType::PaymentEdit, pay_date, 0, -1.0)?;
                    if inp.prov_num != s.prov_num && rigorous_acct == RIGOROUS_ENFORCE_FULLY {
                        change_split_prov = true;
                        break;
                    }
                }
                if change_split_prov && !answered.contains(&AdjQuestion::SplitProvider) {
                    return Ok(AdjSave::Ask(AdjQuestion::SplitProvider));
                }
            }
        }
        let old = self.db.select_one::<Adjustment>(v.adj.adj_num)?;
        let previous = v.adj.sec_date_t_edit;
        let mut a = if v.is_new { v.adj.clone() } else { old.clone().unwrap_or_else(|| v.adj.clone()) };
        a.adj_date = adj_date;
        a.proc_date = proc_date;
        a.prov_num = inp.prov_num;
        a.clinic_num = inp.clinic_num;
        a.proc_num = inp.proc_num;
        if let Some(i) = inp.sel_pos {
            a.adj_type = v.pos[i].def_num;
            a.adj_amt = amount;
        }
        if let Some(i) = inp.sel_neg {
            a.adj_type = v.neg[i].def_num;
            a.adj_amt = -amount;
        }
        if is_dp {
            a.adj_amt = -amount;
        }
        if v.check_zero && a.adj_amt != 0.0 {
            return fail("Amount has to be 0.00 due to security permission.");
        }
        a.adj_note = inp.note.replace("\r\n", "\n").replace('\n', "\r\n");
        let user = self.user.clone();
        let text = format!("{}, {}", v.patient_name, currency(a.adj_amt));
        if v.is_new {
            a.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut a)?;
            security_log::write(&mut self.db, &user, EnumPermType::AdjustmentCreate, a.pat_num, &text, 0)?;
        } else {
            let Some(old) = old else { return fail("The adjustment no longer exists.") };
            self.db.update(&a, &old)?;
            security_log::write_full(&mut self.db, &user, EnumPermType::AdjustmentEdit, a.pat_num, &text, 0, previous)?;
        }
        if change_split_prov && !splits.is_empty() {
            let list = splits.iter().map(|s| s.split_num.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("UPDATE paysplit SET ProvNum = ? WHERE SplitNum IN({list})"), (a.prov_num,))?;
        }
        Ok(AdjSave::Saved)
    }

    /// Delete (butDelete_Click) on a saved adjustment.
    pub fn adjust_delete(&mut self, v: &AdjustView) -> Result<()> {
        if v.is_new {
            return Ok(());
        }
        if v.has_splits {
            return fail("Cannot delete adjustment while a payment split is attached.");
        }
        if !self.db.select::<PayPlanLink>("WHERE FKey = ? AND LinkType = ?", (v.adj.adj_num, PayPlanLinkType::Adjustment.0))?.is_empty() {
            return fail("Cannot delete adjustment that is attached to a payment plan.");
        }
        let user = self.user.clone();
        let text = format!("Delete for patient: {}, {}", v.patient_name, currency(v.adj.adj_amt));
        security_log::write_full(&mut self.db, &user, EnumPermType::AdjustmentEdit, v.adj.pat_num, &text, 0, v.adj.sec_date_t_edit)?;
        let n = v.adj.adj_num;
        self.db.execute("DELETE FROM adjustment WHERE AdjNum = ?", (n,))?;
        self.db.execute("UPDATE paysplit SET AdjNum = 0 WHERE AdjNum = ?", (n,))?;
        self.db.execute("UPDATE statementprod SET statementprod.LateChargeAdjNum=0 WHERE statementprod.LateChargeAdjNum IN (?)", (n,))?;
        Ok(())
    }

    /// The adjustment BreakApptHelper opens when BrokenApptAdjustment is on (after the broken procedure).
    pub fn broken_adjustment(&mut self, apt_num: i64) -> Result<Option<Adjustment>> {
        if self.db.pref("BrokenApptAdjustment")?.as_deref() != Some("1") {
            return Ok(None);
        }
        let Some(a) = self.db.select_one::<Appointment>(apt_num)? else { return Ok(None) };
        let today = self.today();
        let adj_type = self.db.pref("BrokenAppointmentAdjustmentType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        Ok(Some(Adjustment { date_entry: today, adj_date: today, proc_date: today, prov_num: a.prov_num, pat_num: a.pat_num, adj_type, clinic_num: a.clinic_num, ..Default::default() }))
    }

    /// FormProcSelect as the adjustment window opens it (not the simple view, no treatment-planned procedures).
    pub fn proc_picker(&mut self, pat_num: i64, calc: Option<CreditCalc>) -> Result<ProcPicker> {
        self.proc_picker_with(pat_num, calc, &[], false)
    }

    /// FormProcSelect with the splits of a payment being edited (ListPaySplits): new ones count, changed ones count as
    /// changed.
    pub fn proc_picker_cur(&mut self, pat_num: i64, calc: Option<CreditCalc>, splits_cur: &[PaySplit]) -> Result<ProcPicker> {
        // The Pay Split window shows treatment-planned procedures too when prepayments on them are allowed.
        let with_tp = self.prepay_tp_allowed()?;
        self.proc_picker_with(pat_num, calc, splits_cur, with_tp)
    }

    fn proc_picker_with(&mut self, pat_num: i64, calc: Option<CreditCalc>, splits_cur: &[PaySplit], with_tp: bool) -> Result<ProcPicker> {
        let mut data = self.charge_data_tp(pat_num, with_tp)?;
        for c in splits_cur {
            match data.splits.iter_mut().find(|x| c.split_num > 0 && x.split_num == c.split_num) {
                Some(x) => {
                    x.proc_num = c.proc_num;
                    x.split_amt = c.split_amt;
                }
                None => data.splits.push(c.clone()),
            }
        }
        let rigorous: i64 = self.db.pref("RigorousAdjustments")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let calc = calc.unwrap_or(if rigorous == RIGOROUS_DONT_ENFORCE { CreditCalc::IncludeAll } else { CreditCalc::AllocatedOnly });
        let entries = unpaid_charges(&data, calc);
        let mut columns = vec![("Date".to_string(), 70.0), ("Prov".into(), 55.0), ("Code".into(), 55.0), ("Tooth".into(), 40.0), ("Description".into(), 250.0)];
        if calc == CreditCalc::ExcludeAll {
            columns.push(("Amt".into(), 60.0));
        } else {
            columns.push(("Amt Orig".into(), 90.0));
            columns.push(("Amt End".into(), 90.0));
        }
        let mut rows = vec![];
        for e in &entries {
            let EntryKind::Proc(pe) = &e.kind else { continue };
            if calc != CreditCalc::ExcludeAll && is_zero(e.amount_end) {
                continue;
            }
            let p = &pe.proc;
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            let prov = self.db.select_one::<Provider>(e.prov_num)?.map(|x| x.abbr).unwrap_or_default();
            let tooth = if p.tooth_num.is_empty() { p.surf.clone() } else { p.tooth_num.clone() };
            let mut cells = vec![short_date(p.proc_date), prov, code.proc_code, tooth, code.descript, f2(e.amount_original)];
            if calc != CreditCalc::ExcludeAll {
                cells.push(f2(e.amount_end));
            }
            rows.push(ProcPick { proc: p.clone(), cells });
        }
        Ok(ProcPicker { calc, columns, rows, entries })
    }

    /// Attach (butAttachProc_Click) after a procedure is picked: the checks, then the provider and clinic it brings.
    /// Returns (provider, clinic) to use, when RigorousAdjustments links them.
    pub fn adjust_attach_check(&mut self, proc: &Procedure) -> Result<Option<(i64, i64)>> {
        if !self.db.select::<OrthoProcLink>("WHERE ProcNum = ?", (proc.proc_num,))?.is_empty() {
            return fail("Adjustments cannot be attached to a procedure that is linked to an ortho case.");
        }
        self.require_dated(EnumPermType::ProcCompleteAddAdj, self.proc_date_for_perm(proc), proc.code_num, proc.proc_fee)?;
        let rigorous: i64 = self.db.pref("RigorousAdjustments")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        Ok((rigorous < RIGOROUS_DONT_ENFORCE).then_some((proc.prov_num, proc.clinic_num)))
    }
}
