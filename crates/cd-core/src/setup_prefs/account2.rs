//! The Account pages after General: Adjustments, Claim - Send, Claim - Receive, Payments and Recurring and Repeating
//! Charges (UserControlAccountAdjustments, AccountClaimSend, AccountClaimReceive, AccountPayments,
//! AccountRecAndRepCharges).
use super::{g15, parse_double, pin_date_t, sel, stop, Choice, KeyPick, PrefsWindow, Saver, TimeBox};
use crate::{Result, Session};
use cd_model::*;

/// EnumAdjustmentBlockOrWarn.
pub const NEGATIVE_ADJ: [&str; 3] = ["Warn", "Block", "Allow"];
/// ClaimZeroDollarProcBehavior.
pub const ZERO_DOLLAR: [&str; 3] = ["Allow", "Warn", "Block"];
/// ClaimProcCreditsGreaterThanProcFee.
pub const CLAIM_CREDIT: [&str; 3] = ["Allow", "Warn", "Block"];
/// PayClinicSetting.
pub const PAY_CLINIC: [&str; 3] = ["Selected Clinic", "Patient Default Clinic", "Selected Except HQ"];
/// PayPlanVersions (1-based in the preference).
pub const PAY_PLAN_VERSIONS: [&str; 4] = ["Do Not Age (legacy)", "Age Credits and Debits (default)", "Age Credits Only", "No Charges to Account (rarely used)"];

/// The Adjustments page.
#[derive(Clone, Debug, Default)]
pub struct AccountAdjustments {
    pub pay_plan_adj: KeyPick,
    pub finance_charge: KeyPick,
    pub billing_charge: KeyPick,
    pub late_charge: KeyPick,
    pub sales_tax_adj: KeyPick,
    pub tax_percent: String,
    /// The bad debt adjustment types shown in the list, in order.
    pub bad_debt: Vec<Choice>,
    pub sales_tax_prov: KeyPick,
    pub automate_sales_tax: bool,
    /// AdjustmentBlockNegativeExceedingPatPortion (-1: nothing selected).
    pub negative_adj: i64,
}

/// The Claim - Send page.
#[derive(Clone, Debug, Default)]
pub struct AccountClaimSend {
    pub ppo_use_ucr: bool,
    pub med_type_inst: bool,
    pub sig_on_file: bool,
    pub writeoff_descript: String,
    pub attach_path: String,
    pub med_prov_as_ordering: bool,
    pub separate_treat_prov: bool,
    pub subsc_id_uses_pat_id: bool,
    pub validate_acn: bool,
    pub zero_dollar: i64,
    pub pri_hold: bool,
    pub canadian_lab_est: bool,
    pub require_no_missing: bool,
    /// The claim identification prefix (a shared preference, set when the box is left).
    pub claim_id_prefix: String,
}

/// The Claim - Receive page.
#[derive(Clone, Debug, Default)]
pub struct AccountClaimReceive {
    pub provider_income_shows: bool,
    pub allow_proc_adj: bool,
    pub claim_credit: i64,
    pub tracking_exclude_none: bool,
    pub no_writeoff_more_than_proc: bool,
    pub no_initial_primary_more_than_proc: bool,
    pub prompt_secondary: bool,
    pub est_recalc_received: bool,
    pub show_pay_tracking: bool,
    pub show_pat_resp: bool,
    pub force_secondary_status: bool,
    pub auto_receive_no_assign: bool,
    pub pick_statement_type: bool,
    pub finalize_warning: bool,
    pub recalc_secondary: bool,
    pub med_prompt_primary: bool,
    pub med_force_primary: bool,
}

/// The Payments page.
#[derive(Clone, Debug, Default)]
pub struct AccountPayments {
    pub store_cc_tokens: bool,
    /// PaymentClinicSetting (shared), -1 when nothing is selected.
    pub pay_clinic: i64,
    /// PaymentsPromptForPayType (shared).
    pub prompt_pay_type: bool,
    pub unallocated: KeyPick,
    pub email_cc_receipt: bool,
    pub neg_prod_as_income: bool,
    pub disable_merchant_buttons: bool,
    pub prepay_provider: bool,
    pub dpp_unearned: KeyPick,
    pub save_signed_pdf: bool,
    pub exclude_past_activity: bool,
    pub use_sheets: bool,
    pub require_lock_apr: bool,
    /// PayPlansVersion - 1 (shared), -1 when nothing is selected.
    pub version: i64,
    pub hide_due_now: bool,
    pub hide_due_now_visible: bool,
    pub run_time: TimeBox,
    pub terms: String,
    pub allocate_unearned_prompt: bool,
    pub online_mark_processed: bool,
    pub item_date_show_proc: bool,
}

/// The Recurring and Repeating Charges page.
#[derive(Clone, Debug, Default)]
pub struct AccountRecRep {
    pub pay_type: KeyPick,
    pub use_pri_prov: bool,
    pub use_trans_date: bool,
    pub show_inactive: bool,
    pub recurring_automated: bool,
    pub recurring_time: TimeBox,
    pub allow_no_pat_bal: bool,
    pub inactivate_declined: bool,
    /// EasyHideRepeatCharges: the repeating charge boxes are disabled.
    pub repeat_hidden: bool,
    pub repeating_run_aging: bool,
    pub repeating_automated: bool,
    pub repeating_time: TimeBox,
}

/// The two Edit-picker results for bad debt types: every adjustment type (hidden ones included) in order.
pub type DefRow = (i64, String, String, bool);

impl Session {
    pub(super) fn prefs_fill_account2(&mut self, w: &mut PrefsWindow) -> Result<()> {
        // The preferences as loaded (the closures read these while the pages are filled in).
        let pw = w.clone();
        let b = |n: &str| pw.bool(n);
        // Adjustments
        let adj = self.prefs_def_rows(DefCat::AdjTypes, true)?;
        let pos: Vec<Choice> = adj.iter().filter(|d| d.2 == "+").map(|d| (d.0, d.1.clone())).collect();
        let neg: Vec<Choice> = adj.iter().filter(|d| d.2 == "-").map(|d| (d.0, d.1.clone())).collect();
        let mut a = AccountAdjustments {
            pay_plan_adj: KeyPick::new(neg),
            finance_charge: KeyPick::new(pos.clone()),
            billing_charge: KeyPick::new(pos.clone()),
            late_charge: KeyPick::new(pos.clone()),
            sales_tax_adj: KeyPick::new(pos),
            tax_percent: g15(parse_double(pw.raw("SalesTaxPercentage")).unwrap_or(0.0)),
            automate_sales_tax: b("SalesTaxDoAutomate"),
            negative_adj: sel(pw.long("AdjustmentBlockNegativeExceedingPatPortion"), NEGATIVE_ADJ.len()),
            ..Default::default()
        };
        self.prefs_set_def(&mut a.pay_plan_adj, pw.long("PayPlanAdjType"))?;
        self.prefs_set_def(&mut a.finance_charge, pw.long("FinanceChargeAdjustmentType"))?;
        self.prefs_set_def(&mut a.billing_charge, pw.long("BillingChargeAdjustmentType"))?;
        self.prefs_set_def(&mut a.late_charge, pw.long("LateChargeAdjustmentType"))?;
        self.prefs_set_def(&mut a.sales_tax_adj, pw.long("SalesTaxAdjustmentType"))?;
        let nums: Vec<i64> = pw.raw("BadDebtAdjustmentTypes").split(',').map(|x| x.trim().parse().unwrap_or(0)).collect();
        a.bad_debt = self.prefs_def_rows(DefCat::AdjTypes, false)?.into_iter().filter(|d| nums.contains(&d.0)).map(|d| (d.0, d.1)).collect();
        let mut provs = vec![(0, "Default".to_string())];
        for p in self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())? {
            provs.push((p.prov_num, p.abbr));
        }
        a.sales_tax_prov = KeyPick::new(provs);
        let prov = pw.long("SalesTaxDefaultProvider");
        self.prefs_set_prov(&mut a.sales_tax_prov, prov)?;
        w.adj = a;

        // Claim - Send (en-US: the Canadian box is hidden, the subscriber ID box shown)
        w.claim_send = AccountClaimSend {
            ppo_use_ucr: b("InsPpoAlwaysUseUcrFee"),
            med_type_inst: b("ClaimMedTypeIsInstWhenInsPlanIsMedical"),
            sig_on_file: b("ClaimFormTreatDentSaysSigOnFile"),
            writeoff_descript: pw.raw("InsWriteoffDescript").into(),
            attach_path: pw.raw("ClaimAttachExportPath").into(),
            med_prov_as_ordering: b("ClaimMedProvTreatmentAsOrdering"),
            separate_treat_prov: b("EclaimsSeparateTreatProv"),
            subsc_id_uses_pat_id: b("EclaimsSubscIDUsesPatID"),
            validate_acn: b("ClaimsValidateACN"),
            zero_dollar: sel(pw.long("ClaimZeroDollarProcBehavior"), ZERO_DOLLAR.len()),
            pri_hold: b("PriClaimAllowSetToHoldUntilPriReceived"),
            canadian_lab_est: b("CanadaCreatePpoLabEst"),
            require_no_missing: b("ClaimEditRequireNoMissingData"),
            claim_id_prefix: pw.sync_raw("ClaimIdPrefix").into(),
        };

        // Claim - Receive
        w.claim_recv = AccountClaimReceive {
            provider_income_shows: b("ProviderIncomeTransferShows"),
            allow_proc_adj: b("AllowProcAdjFromClaim"),
            claim_credit: sel(pw.long("ClaimProcAllowCreditsGreaterThanProcFee"), CLAIM_CREDIT.len()),
            tracking_exclude_none: b("ClaimTrackingStatusExcludesNone"),
            no_writeoff_more_than_proc: b("InsPayNoWriteoffMoreThanProc"),
            no_initial_primary_more_than_proc: b("InsPayNoInitialPrimaryMoreThanProc"),
            prompt_secondary: b("PromptForSecondaryClaim"),
            est_recalc_received: b("InsEstRecalcReceived"),
            show_pay_tracking: b("ClaimEditShowPayTracking"),
            show_pat_resp: b("ClaimEditShowPatResponsibility"),
            force_secondary_status: b("ClaimPrimaryRecievedForceSecondaryStatus"),
            auto_receive_no_assign: b("InsAutoReceiveNoAssign"),
            pick_statement_type: b("ClaimPaymentPickStatementType"),
            finalize_warning: b("ClaimFinalizeWarning"),
            recalc_secondary: b("ClaimPrimaryReceivedRecalcSecondary"),
            med_prompt_primary: b("ClaimMedReceivedPromptForPrimaryClaim"),
            med_force_primary: b("ClaimMedReceivedForcePrimaryStatus"),
        };

        // Payments
        let unearned = self.prefs_def_rows(DefCat::PaySplitUnearnedType, true)?;
        let mut p = AccountPayments {
            store_cc_tokens: b("StoreCCtokens"),
            unallocated: KeyPick::new(unearned.iter().map(|d| (d.0, d.1.clone())).collect()),
            email_cc_receipt: b("AllowEmailCCReceipt"),
            neg_prod_as_income: b("IncomeTransfersTreatNegativeProductionAsIncome"),
            disable_merchant_buttons: b("PaymentsCompletedDisableMerchantButtons"),
            prepay_provider: b("AllowPrepayProvider"),
            dpp_unearned: KeyPick::new(unearned.iter().filter(|d| !d.2.is_empty()).map(|d| (d.0, d.1.clone())).collect()),
            save_signed_pdf: b("PayPlanSaveSignedToPdf"),
            exclude_past_activity: b("PayPlansExcludePastActivity"),
            use_sheets: b("PayPlansUseSheets"),
            require_lock_apr: b("PayPlanRequireLockForAPR"),
            run_time: TimeBox::new(time_of_day_text(pw.raw("DynamicPayPlanRunTime")), true),
            terms: pw.raw("PayPlanTermsAndConditions").into(),
            allocate_unearned_prompt: b("ShowAllocateUnearnedPaymentPrompt"),
            online_mark_processed: b("OnlinePaymentsMarkAsProcessed"),
            item_date_show_proc: b("PayPlanItemDateShowProc"),
            ..Default::default()
        };
        let (u, d) = (pw.long("PrepaymentUnearnedType"), pw.long("DynamicPayPlanPrepaymentUnearnedType"));
        self.prefs_set_def(&mut p.unallocated, u)?;
        self.prefs_set_def(&mut p.dpp_unearned, d)?;
        // FillSynced
        p.pay_clinic = sel(pw.sync_raw("PaymentClinicSetting").trim().parse().unwrap_or(0), PAY_CLINIC.len());
        p.prompt_pay_type = pw.sync_bool("PaymentsPromptForPayType");
        p.version = sel(pw.sync_raw("PayPlansVersion").trim().parse::<i64>().unwrap_or(0) - 1, PAY_PLAN_VERSIONS.len());
        p.hide_due_now_visible = p.version == 1;
        p.hide_due_now = p.hide_due_now_visible && pw.bool("PayPlanHideDueNow");
        w.pay = p;

        // Recurring and Repeating Charges: both time boxes start disabled, whatever the boxes above them say.
        let mut pay_types = vec![(0, "(default)".to_string())];
        pay_types.extend(self.prefs_defs(DefCat::PaymentTypes, false)?);
        let mut r = AccountRecRep {
            pay_type: KeyPick::new(pay_types),
            use_pri_prov: b("RecurringChargesUsePriProv"),
            use_trans_date: b("RecurringChargesUseTransDate"),
            show_inactive: b("RecurringChargesShowInactive"),
            recurring_automated: b("RecurringChargesAutomatedEnabled"),
            recurring_time: TimeBox::new(time_of_day_text(pw.raw("RecurringChargesAutomatedTime")), false),
            allow_no_pat_bal: b("RecurringChargesAllowedWhenNoPatBal"),
            inactivate_declined: b("RecurringChargesInactivateDeclinedCards"),
            repeat_hidden: b("EasyHideRepeatCharges"),
            repeating_run_aging: b("RepeatingChargesRunAging"),
            repeating_automated: b("RepeatingChargesAutomated"),
            repeating_time: TimeBox::new(time_of_day_text(pw.raw("RepeatingChargesAutomatedTime")), false),
        };
        let t = pw.long("RecurringChargesPayTypeCC");
        self.prefs_set_def(&mut r.pay_type, t)?;
        w.recrep = r;
        Ok(())
    }

    /// The bad debt Edit button's picker (FormDefinitionPicker for adjustment types, several at once, hidden ones
    /// offered): every adjustment type in order, as (DefNum, name, ItemValue, hidden).
    pub fn prefs_bad_debt_picker(&mut self) -> Result<Vec<DefRow>> {
        self.prefs_def_rows(DefCat::AdjTypes, false)
    }

    /// Defs.GetDefsForCategory(cat, short) as (DefNum, ItemName, ItemValue, IsHidden).
    pub(crate) fn prefs_def_rows(&mut self, cat: DefCat, short: bool) -> Result<Vec<DefRow>> {
        let defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (cat.0,))?;
        Ok(defs.into_iter().filter(|d| !short || !d.is_hidden).map(|d| (d.def_num, d.item_name, d.item_value, d.is_hidden)).collect())
    }
}

/// PrefC.GetDateT(..).TimeOfDay.ToShortTimeString(): midnight for a blank or unreadable time.
fn time_of_day_text(raw: &str) -> String {
    let t = pin_date_t(raw).map(|d| d.time()).unwrap_or_default();
    crate::format::short_time(chrono::NaiveDate::from_ymd_opt(2000, 1, 1).unwrap().and_time(t))
}

/// The picker's OK: the selected rows that are showing, in the list's order (hidden rows show only with "Show hidden").
pub fn bad_debt_picked(rows: &[DefRow], selected: &[i64], show_hidden: bool) -> Vec<Choice> {
    rows.iter().filter(|r| (show_hidden || !r.3) && selected.contains(&r.0)).map(|r| (r.0, r.1.clone())).collect()
}

/// The picker opens with "Show hidden" checked when a hidden type is already in the list.
pub fn bad_debt_show_hidden(rows: &[DefRow], current: &[Choice]) -> bool {
    rows.iter().any(|r| r.3 && current.iter().any(|c| c.0 == r.0))
}

/// The claim identification prefix box left (textClaimIdPrefix_Validating).
pub fn claim_id_prefix_validating(w: &mut PrefsWindow) {
    let v = w.claim_send.claim_id_prefix.clone();
    w.synced.insert("ClaimIdPrefix".into(), v);
}

/// The pay plan charge logic list changed (comboPayPlansVersion_SelectionChangeCommitted).
pub fn pay_plans_version_changed(w: &mut PrefsWindow, index: i64) {
    w.pay.version = index;
    w.pay.hide_due_now_visible = index == 1;
    w.pay.hide_due_now = w.pay.hide_due_now_visible && w.bool("PayPlanHideDueNow");
    w.synced.insert("PayPlansVersion".into(), (index + 1).to_string());
}

/// The default clinic for payments changed.
pub fn pay_clinic_changed(w: &mut PrefsWindow, index: i64) {
    w.pay.pay_clinic = index;
    w.synced.insert("PaymentClinicSetting".into(), index.to_string());
}

/// "Payments prompt for Payment Type" clicked.
pub fn prompt_pay_type_clicked(w: &mut PrefsWindow, on: bool) {
    w.pay.prompt_pay_type = on;
    w.set_sync_bool("PaymentsPromptForPayType", on);
}

/// The automatic recurring / repeating charge boxes clicked: the time box under each follows it.
pub fn recurring_automated_clicked(r: &mut AccountRecRep) {
    r.recurring_time.enabled = r.recurring_automated;
}

pub fn repeating_automated_clicked(r: &mut AccountRecRep) {
    r.repeating_time.enabled = r.repeating_automated;
}

/// Leaving either run time box (PromptRecurringRepeatingChargesTimes), before the box checks its text.
pub fn rec_rep_times_leave(r: &AccountRecRep, today: chrono::NaiveDate) -> Option<&'static str> {
    let tod = |t: &str| super::parse_time_text(t, today).map(|d| d.time()).unwrap_or_default();
    if r.repeating_automated && r.recurring_automated && tod(&r.repeating_time.text) >= tod(&r.recurring_time.text) {
        return Some(REC_REP_ORDER);
    }
    None
}

pub const REC_REP_ORDER: &str = "Recurring charges run time is currently set before Repeating charges run time.\r\nConsider setting repeating charges to automatically run before recurring charges.";

/// SaveAccountAdjustments.
pub(super) fn save_adjustments(sv: &mut Saver, a: &AccountAdjustments) -> Result<bool> {
    let Some(tax) = parse_double(&a.tax_percent) else {
        return stop("Sales Tax percent is invalid.  Please enter a valid number to continue.");
    };
    if tax < 0.0 {
        return stop("Sales Tax percent cannot be a negative number.");
    }
    let bad: Vec<String> = a.bad_debt.iter().map(|c| c.0.to_string()).collect();
    let mut c = false;
    c |= sv.double_unrounded("SalesTaxPercentage", tax)?;
    c |= sv.string("BadDebtAdjustmentTypes", &bad.join(","))?;
    c |= sv.long("SalesTaxDefaultProvider", a.sales_tax_prov.get())?;
    c |= sv.bool("SalesTaxDoAutomate", a.automate_sales_tax)?;
    for (name, p) in [
        ("FinanceChargeAdjustmentType", &a.finance_charge),
        ("BillingChargeAdjustmentType", &a.billing_charge),
        ("LateChargeAdjustmentType", &a.late_charge),
        ("SalesTaxAdjustmentType", &a.sales_tax_adj),
        ("PayPlanAdjType", &a.pay_plan_adj),
    ] {
        if p.sel.is_some() {
            c |= sv.long(name, p.get())?;
        }
    }
    if a.negative_adj != -1 {
        c |= sv.long("AdjustmentBlockNegativeExceedingPatPortion", a.negative_adj)?;
    }
    Ok(c)
}

/// SaveAccountClaimSend (the prefix is saved with the shared preferences).
pub(super) fn save_claim_send(sv: &mut Saver, a: &AccountClaimSend) -> Result<bool> {
    let mut c = false;
    c |= sv.bool("InsPpoAlwaysUseUcrFee", a.ppo_use_ucr)?;
    c |= sv.bool("ClaimFormTreatDentSaysSigOnFile", a.sig_on_file)?;
    c |= sv.string("ClaimAttachExportPath", &a.attach_path)?;
    c |= sv.bool("EclaimsSeparateTreatProv", a.separate_treat_prov)?;
    c |= sv.bool("EclaimsSubscIDUsesPatID", a.subsc_id_uses_pat_id)?;
    c |= sv.bool("ClaimsValidateACN", a.validate_acn)?;
    c |= sv.bool("ClaimMedTypeIsInstWhenInsPlanIsMedical", a.med_type_inst)?;
    c |= sv.string("InsWriteoffDescript", &a.writeoff_descript)?;
    c |= sv.bool("ClaimMedProvTreatmentAsOrdering", a.med_prov_as_ordering)?;
    c |= sv.long("ClaimZeroDollarProcBehavior", a.zero_dollar)?;
    c |= sv.bool("CanadaCreatePpoLabEst", a.canadian_lab_est)?;
    c |= sv.bool("PriClaimAllowSetToHoldUntilPriReceived", a.pri_hold)?;
    c |= sv.bool("ClaimEditRequireNoMissingData", a.require_no_missing)?;
    Ok(c)
}

/// SaveAccountClaimReceive.
pub(super) fn save_claim_receive(sv: &mut Saver, a: &AccountClaimReceive) -> Result<bool> {
    let mut c = false;
    c |= sv.bool("ProviderIncomeTransferShows", a.provider_income_shows)?;
    c |= sv.bool("AllowProcAdjFromClaim", a.allow_proc_adj)?;
    c |= sv.long("ClaimProcAllowCreditsGreaterThanProcFee", a.claim_credit)?;
    c |= sv.bool("ClaimTrackingStatusExcludesNone", a.tracking_exclude_none)?;
    c |= sv.bool("InsPayNoWriteoffMoreThanProc", a.no_writeoff_more_than_proc)?;
    c |= sv.bool("InsPayNoInitialPrimaryMoreThanProc", a.no_initial_primary_more_than_proc)?;
    c |= sv.bool("PromptForSecondaryClaim", a.prompt_secondary)?;
    c |= sv.bool("InsEstRecalcReceived", a.est_recalc_received)?;
    c |= sv.bool("ClaimEditShowPayTracking", a.show_pay_tracking)?;
    c |= sv.bool("ClaimEditShowPatResponsibility", a.show_pat_resp)?;
    c |= sv.bool("ClaimPrimaryRecievedForceSecondaryStatus", a.force_secondary_status)?;
    c |= sv.bool("InsAutoReceiveNoAssign", a.auto_receive_no_assign)?;
    c |= sv.bool("ClaimPaymentPickStatementType", a.pick_statement_type)?;
    c |= sv.bool("ClaimFinalizeWarning", a.finalize_warning)?;
    c |= sv.bool("ClaimPrimaryReceivedRecalcSecondary", a.recalc_secondary)?;
    c |= sv.bool("ClaimMedReceivedPromptForPrimaryClaim", a.med_prompt_primary)?;
    c |= sv.bool("ClaimMedReceivedForcePrimaryStatus", a.med_force_primary)?;
    Ok(c)
}

/// SaveAccountPayments (the clinic setting, the pay type prompt and the version are saved with the shared ones).
pub(super) fn save_payments(sv: &mut Saver, p: &AccountPayments, today: chrono::NaiveDate) -> Result<bool> {
    if p.run_time.text.trim().is_empty() || !p.run_time.is_valid() {
        return stop("Payment plan time must be a valid time.");
    }
    let mut c = false;
    c |= sv.bool("PayPlansUseSheets", p.use_sheets)?;
    c |= sv.bool("PayPlansExcludePastActivity", p.exclude_past_activity)?;
    c |= sv.bool("PayPlanHideDueNow", p.hide_due_now)?;
    c |= sv.date_t("DynamicPayPlanRunTime", p.run_time.pin(today))?;
    c |= sv.long("DynamicPayPlanPrepaymentUnearnedType", p.dpp_unearned.get())?;
    c |= sv.bool("PayPlanSaveSignedToPdf", p.save_signed_pdf)?;
    c |= sv.string("PayPlanTermsAndConditions", &p.terms)?;
    c |= sv.bool("StoreCCtokens", p.store_cc_tokens)?;
    c |= sv.bool("AllowEmailCCReceipt", p.email_cc_receipt)?;
    c |= sv.bool("IncomeTransfersTreatNegativeProductionAsIncome", p.neg_prod_as_income)?;
    c |= sv.bool("PaymentsCompletedDisableMerchantButtons", p.disable_merchant_buttons)?;
    c |= sv.bool("AllowPrepayProvider", p.prepay_provider)?;
    c |= sv.bool("ShowAllocateUnearnedPaymentPrompt", p.allocate_unearned_prompt)?;
    c |= sv.bool("OnlinePaymentsMarkAsProcessed", p.online_mark_processed)?;
    c |= sv.bool("PayPlanRequireLockForAPR", p.require_lock_apr)?;
    if p.unallocated.sel.is_some() {
        c |= sv.long("PrepaymentUnearnedType", p.unallocated.get())?;
    }
    c |= sv.bool("PayPlanItemDateShowProc", p.item_date_show_proc)?;
    Ok(c)
}

/// SaveAccountRecAndRepCharges.
pub(super) fn save_rec_rep(sv: &mut Saver, r: &AccountRecRep, today: chrono::NaiveDate) -> Result<bool> {
    if r.recurring_automated && (r.recurring_time.text.trim().is_empty() || !r.recurring_time.is_valid()) {
        return stop("Recurring charge time must be a valid time.");
    }
    if r.repeating_automated && (r.repeating_time.text.trim().is_empty() || !r.repeating_time.is_valid()) {
        return stop("Repeating charge time must be a valid time.");
    }
    let mut c = false;
    c |= sv.bool("RecurringChargesUsePriProv", r.use_pri_prov)?;
    c |= sv.bool("RecurringChargesUseTransDate", r.use_trans_date)?;
    c |= sv.bool("RecurringChargesShowInactive", r.show_inactive)?;
    c |= sv.bool("RecurringChargesAutomatedEnabled", r.recurring_automated)?;
    c |= sv.date_t("RecurringChargesAutomatedTime", r.recurring_time.pin(today))?;
    c |= sv.bool("RepeatingChargesAutomated", r.repeating_automated)?;
    c |= sv.date_t("RepeatingChargesAutomatedTime", r.repeating_time.pin(today))?;
    c |= sv.bool("RepeatingChargesRunAging", r.repeating_run_aging)?;
    c |= sv.long("RecurringChargesPayTypeCC", r.pay_type.get())?;
    c |= sv.bool("RecurringChargesAllowedWhenNoPatBal", r.allow_no_pat_bal)?;
    c |= sv.bool("RecurringChargesInactivateDeclinedCards", r.inactivate_declined)?;
    Ok(c)
}
