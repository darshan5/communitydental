//! The Preferences pages on cdtest, as the reference program SetupPrefsRef: set|page|control|value, sync|PrefName|value,
//! validate|page|method, save. Controls go by 24.3's names.
use cd_core::setup_prefs::{account, account2, family, tp_chart, KeyPick, PrefsWindow};
use cd_core::{auth, open};
use cd_db::Settings;

fn set(w: &mut PrefsWindow, page: &str, c: &str, v: &str) {
    let y = v == "Y";
    let i: i64 = v.parse().unwrap_or(-1);
    let idx = |i: i64| if i < 0 { None } else { Some(i as usize) };
    match (page, c) {
        ("ag", "checkBrokenApptAdjustment") => w.appt.broken_adjustment = y,
        ("ag", "checkBrokenApptCommLog") => w.appt.broken_commlog = y,
        ("ag", "comboBrokenApptProc") => w.appt.broken_proc = idx(i).map(|i| w.appt.broken_procs[i].0),
        ("ag", "comboBrokenApptAdjType") => w.appt.adj_type = idx(i).map(|i| w.appt.adj_types[i].0),
        ("ag", "comboSearchBehavior") => w.appt.search = i,
        ("ag", "checkAppointmentTimeIsLocked") => w.appt.time_locked = y,
        ("ag", "checkApptTimeReset") => w.appt.time_reset = y,
        ("ag", "checkApptModuleAdjInProd") => w.appt.adj_in_prod = y,
        ("ag", "checkApptModuleProductionUsesOps") => w.appt.prod_uses_ops = y,
        ("ag", "checkApptAllowFutureComplete") => w.appt.future_complete = y,
        ("ag", "checkApptAllowEmptyComplete") => w.appt.empty_complete = y,
        ("ag", "textApptWithoutProcsDefaultLength") => w.appt.no_procs_length = v.into(),
        ("ag", "checkUnscheduledListNoRecalls") => w.appt.unsched_no_recalls = y,
        ("ag", "comboApptProvChangePrompt") => w.appt.prov_prompt = i,
        ("ag", "textApptAutoRefreshRange") => w.appt.auto_refresh = v.into(),
        ("ag", "checkPreventChangesToComplAppts") => w.appt.prevent_changes = y,
        ("ag", "checkApptsAllowOverlap") => w.appt.allow_overlap = y,
        ("ag", "checkBrokenApptRequiredOnMove") => w.appt.broken_required_on_move = y,
        ("aa", "checkSolidBlockouts") => w.appear.solid_blockouts = y,
        ("aa", "checkApptBubbleDelay") => w.appear.bubble_delay = y,
        ("aa", "checkAppointmentBubblesDisabled") => w.appear.bubbles_disabled = y,
        ("aa", "checkApptExclamation") => w.appear.exclamation = y,
        ("aa", "checkApptRefreshEveryMinute") => w.appear.refresh_every_minute = y,
        ("aa", "comboDelay") => w.appear.delay = idx(i),
        ("aa", "butColor") => w.appear.waiting_color = i as i32,
        ("aa", "butApptLineColor") => w.appear.time_line_color = i as i32,
        ("aa", "checkApptModuleDefaultToWeek") => w.appear.default_to_week = y,
        ("aa", "comboWeekViewStartDay") => w.appear.week_start = idx(i),
        ("aa", "textApptFontSize") => w.appear.font_size = v.into(),
        ("aa", "textApptProvbarWidth") => w.appear.provbar_width = v.into(),
        ("aa", "comboTimeArrived") | ("aa", "comboTimeSeated") | ("aa", "comboTimeDismissed") => {
            let val = idx(i).map(|i| if i == 0 { 0 } else { w.appear.confirm_defs[i - 1].0 });
            match c {
                "comboTimeArrived" => w.appear.arrived = val,
                "comboTimeSeated" => w.appear.seated = val,
                _ => w.appear.dismissed = val,
            }
        }
        ("aa", "checkWaitingRoomFilterByView") => w.appear.filter_by_view = y,
        ("aa", "textWaitRoomWarn") => w.appear.wait_warn = v.into(),
        ("aa", "textApptBubNoteLength") => w.appear.bubble_note_length = v.into(),
        ("aa", "comboApptSchedEnforceSpecialty") => w.appear.enforce_specialty = i,
        ("aa", "checkReplaceBlockouts") => w.appear.replace_blockouts = y,
        ("fg", "checkTextMsgOkStatusTreatAsNo") => w.fam.text_ok_treat_as_no = y,
        ("fg", "checkDoSendOptOutText") => w.fam.send_opt_out_text = y,
        ("fg", "checkFamPhiAccess") => w.fam.fam_phi_access = y,
        ("fg", "checkGoogleAddress") => w.fam.google_maps = y,
        ("fg", "checkSelectProv") => w.fam.select_prov = y,
        ("fg", "comboSuperFamSort") => w.fam.super_sort = i,
        ("fg", "checkSuperFamSync") => w.fam.super_sync = y,
        ("fg", "checkSuperFamAddIns") => w.fam.super_add_ins = y,
        ("fg", "textClaimSnapshotRunTime") => {
            w.fam.snapshot_time = v.into();
            w.fam.snapshot_dirty = true;
        }
        ("fg", "checkPreferredReferrals") => w.fam.preferred_referrals = y,
        ("fg", "checkAutoFillPatEmail") => w.fam.autofill_email = y,
        ("fg", "checkAllowPatsAtHQ") => w.fam.allow_pats_at_hq = y,
        ("fg", "checkPatientSSNMasked") => w.fam.ssn_masked = y,
        ("fg", "checkPatientDOBMasked") => w.fam.dob_masked = y,
        ("fg", "checkSameForFamily") => w.fam.same_for_family = y,
        ("fg", "checkPreferredPronouns") => w.fam.pronouns = y,
        ("fg", "checkAddressVerifyWithUSPS") => w.fam.usps = y,
        ("fi", "checkInsurancePlansShared") => w.ins.plans_shared = y,
        ("fi", "checkPPOpercentage") => w.ins.ppo_percent = y,
        ("fi", "checkCoPayFeeScheduleBlankLikeZero") => w.ins.copay_blank_zero = y,
        ("fi", "checkFixedBenefitBlankLikeZero") => w.ins.fixed_blank_zero = y,
        ("fi", "checkOutOfNetworkBlankLikeZero") => w.ins.out_of_network_blank_zero = y,
        ("fi", "checkInsDefaultShowUCRonClaims") => w.ins.show_ucr = y,
        ("fi", "checkInsDefaultAssignmentOfBenefits") => w.ins.assign_ben = y,
        ("fi", "checkInsPPOsecWriteoffs") => w.ins.ppo_sec_writeoffs = y,
        ("fi", "checkClaimUseOverrideProcDescript") => w.ins.charted_desc = y,
        ("fi", "checkClaimTrackingRequireError") => w.ins.tracking_requires_error = y,
        ("fi", "checkInsPlanExclusionsUseUCR") => w.ins.exclusions_ucr = y,
        ("fi", "checkInsPlanExclusionsMarkDoNotBill") => w.ins.exclusions_do_not_bill = y,
        ("fi", "checkPatInitBillingTypeFromPriInsPlan") => w.ins.billing_type_from_plan = y,
        ("fi", "checkEnableZeroWriteoffOnAnnualMax") => w.ins.zero_wo_annual_max = y,
        ("fi", "checkEnableZeroWriteoffOnLimitations") => w.ins.zero_wo_freq = y,
        ("fi", "comboCobRule") => w.ins.cob_rule = i,
        ("fi", "comboCobSendPaidByInsAt") => w.ins.cob_paid = idx(i).map(|i| family::COB_PAID[i].0),
        ("fi", "textPerVisitPatAmountProcCode") => w.ins.per_visit_pat_code = v.into(),
        ("fi", "textPerVisitInsAmountProcCode") => w.ins.per_visit_ins_code = v.into(),
        ("cg", "checkBalancesDontSubtractIns") => w.acct.balances_dont_subtract_ins = y,
        ("cg", "checkAccountShowPaymentNums") => w.acct.show_payment_nums = y,
        ("cg", "checkShowFamilyCommByDefault") => w.acct.show_family_comm = y,
        ("cg", "checkCommLogAutoSave") => w.acct.commlog_auto_save = y,
        ("cg", "checkStatementInvoiceGridShowWriteoffs") => w.acct.invoice_show_writeoffs = y,
        ("cg", "checkAllowFutureTrans") => w.acct.allow_future_trans = y,
        ("cg", "checkAllowFuturePayments") => w.acct.allow_future_payments = y,
        ("cg", "checkAllowFutureDebits") => w.acct.allow_future_debits = y,
        ("cg", "textAgingServiceTimeDue") => {
            w.acct.aging_time = v.into();
            w.acct.aging_dirty = true;
        }
        ("aj", c) if c.starts_with("combo") && c != "comboNegativeAdjustments" => {
            let p: &mut KeyPick = match c {
                "comboPayPlanAdj" => &mut w.adj.pay_plan_adj,
                "comboFinanceChargeAdjType" => &mut w.adj.finance_charge,
                "comboBillingChargeAdjType" => &mut w.adj.billing_charge,
                "comboLateChargeAdjType" => &mut w.adj.late_charge,
                "comboSalesTaxAdjType" => &mut w.adj.sales_tax_adj,
                "comboSalesTaxDefaultProvider" => &mut w.adj.sales_tax_prov,
                _ => panic!("unknown control {c}"),
            };
            pick(p, i);
        }
        ("aj", "comboNegativeAdjustments") => w.adj.negative_adj = i,
        ("aj", "textTaxPercent") => w.adj.tax_percent = v.into(),
        ("aj", "checkAutomateSalesTax") => w.adj.automate_sales_tax = y,
        ("cs", "checkPpoUseUcr") => w.claim_send.ppo_use_ucr = y,
        ("cs", "checkClaimMedTypeIsInstWhenInsPlanIsMedical") => w.claim_send.med_type_inst = y,
        ("cs", "checkClaimFormTreatDentSaysSigOnFile") => w.claim_send.sig_on_file = y,
        ("cs", "textInsWriteoffDescript") => w.claim_send.writeoff_descript = v.into(),
        ("cs", "textClaimAttachPath") => w.claim_send.attach_path = v.into(),
        ("cs", "checkEclaimsMedicalProvTreatmentAsOrdering") => w.claim_send.med_prov_as_ordering = y,
        ("cs", "checkEclaimsSeparateTreatProv") => w.claim_send.separate_treat_prov = y,
        ("cs", "checkEclaimsSubscIDUsesPatID") => w.claim_send.subsc_id_uses_pat_id = y,
        ("cs", "checkClaimsValidateACN") => w.claim_send.validate_acn = y,
        ("cs", "comboZeroDollarProcClaimBehavior") => w.claim_send.zero_dollar = i,
        ("cs", "checkPriClaimAllowSetToHoldUntilPriReceived") => w.claim_send.pri_hold = y,
        ("cs", "checkCanadianPpoLabEst") => w.claim_send.canadian_lab_est = y,
        ("cs", "checkClaimEditRequireNoMissingData") => w.claim_send.require_no_missing = y,
        ("cs", "textClaimIdPrefix") => w.claim_send.claim_id_prefix = v.into(),
        ("cr", "checkProviderIncomeShows") => w.claim_recv.provider_income_shows = y,
        ("cr", "checkAllowProcAdjFromClaim") => w.claim_recv.allow_proc_adj = y,
        ("cr", "comboClaimCredit") => w.claim_recv.claim_credit = i,
        ("cr", "checkClaimTrackingExcludeNone") => w.claim_recv.tracking_exclude_none = y,
        ("cr", "checkInsPayNoWriteoffMoreThanProc") => w.claim_recv.no_writeoff_more_than_proc = y,
        ("cr", "checkNoInitialPrimaryInsMoreThanProc") => w.claim_recv.no_initial_primary_more_than_proc = y,
        ("cr", "checkPromptForSecondaryClaim") => w.claim_recv.prompt_secondary = y,
        ("cr", "checkInsEstRecalcReceived") => w.claim_recv.est_recalc_received = y,
        ("cr", "checkShowClaimPayTracking") => w.claim_recv.show_pay_tracking = y,
        ("cr", "checkShowClaimPatResp") => w.claim_recv.show_pat_resp = y,
        ("cr", "checkClaimPrimaryRecievedForceSecondaryStatus") => w.claim_recv.force_secondary_status = y,
        ("cr", "checkInsAutoReceiveNoAssign") => w.claim_recv.auto_receive_no_assign = y,
        ("cr", "checkClaimPaymentPickStatementType") => w.claim_recv.pick_statement_type = y,
        ("cr", "checkClaimFinalizeWarning") => w.claim_recv.finalize_warning = y,
        ("cr", "checkClaimPrimaryReceivedRecalcSecondary") => w.claim_recv.recalc_secondary = y,
        ("cr", "checkClaimMedReceivedPromptForPrimaryClaim") => w.claim_recv.med_prompt_primary = y,
        ("cr", "checkClaimMedReceivedForcePrimaryStatus") => w.claim_recv.med_force_primary = y,
        ("py", "checkStoreCCTokens") => w.pay.store_cc_tokens = y,
        ("py", "comboPaymentClinicSetting") => w.pay.pay_clinic = i,
        ("py", "checkPaymentsPromptForPayType") => w.pay.prompt_pay_type = y,
        ("py", "comboUnallocatedSplits") => pick(&mut w.pay.unallocated, i),
        ("py", "checkAllowEmailCCReceipt") => w.pay.email_cc_receipt = y,
        ("py", "checkIncTxfrTreatNegProdAsIncome") => w.pay.neg_prod_as_income = y,
        ("py", "checkPaymentCompletedDisableMerchantButtons") => w.pay.disable_merchant_buttons = y,
        ("py", "checkAllowPrepayProvider") => w.pay.prepay_provider = y,
        ("py", "comboDppUnearnedType") => pick(&mut w.pay.dpp_unearned, i),
        ("py", "checkPayPlanSaveSignedPdf") => w.pay.save_signed_pdf = y,
        ("py", "checkPayPlansExcludePastActivity") => w.pay.exclude_past_activity = y,
        ("py", "checkPayPlansUseSheets") => w.pay.use_sheets = y,
        ("py", "checkPayPlanRequireLockForAPR") => w.pay.require_lock_apr = y,
        ("py", "comboPayPlansVersion") => w.pay.version = i,
        ("py", "checkHideDueNow") => w.pay.hide_due_now = y,
        ("py", "textDynamicPayPlan") => {
            w.pay.run_time.text = v.into();
            w.pay.run_time.dirty = true;
        }
        ("py", "_payPlanTermsAndConditions") => w.pay.terms = v.into(),
        ("py", "checkShowAllocateUnearnedPaymentPrompt") => w.pay.allocate_unearned_prompt = y,
        ("py", "checkOnlinePaymentsMarkAsProcessed") => w.pay.online_mark_processed = y,
        ("py", "checkPayPlanItemDateShowProc") => w.pay.item_date_show_proc = y,
        ("rr", "comboRecurringChargePayType") => pick(&mut w.recrep.pay_type, i),
        ("rr", "checkRecurChargPriProv") => w.recrep.use_pri_prov = y,
        ("rr", "checkRecurringChargesUseTransDate") => w.recrep.use_trans_date = y,
        ("rr", "checkRecurringChargesShowInactive") => w.recrep.show_inactive = y,
        ("rr", "checkRecurringChargesAutomated") => w.recrep.recurring_automated = y,
        ("rr", "textRecurringChargesTime") => {
            w.recrep.recurring_time.text = v.into();
            w.recrep.recurring_time.dirty = true;
        }
        ("rr", "checkRecurPatBal0") => w.recrep.allow_no_pat_bal = y,
        ("rr", "checkRecurringChargesInactivateDeclinedCards") => w.recrep.inactivate_declined = y,
        ("rr", "checkRepeatingChargesRunAging") => w.recrep.repeating_run_aging = y,
        ("rr", "checkRepeatingChargesAutomated") => w.recrep.repeating_automated = y,
        ("rr", "textRepeatingChargesAutomatedTime") => {
            w.recrep.repeating_time.text = v.into();
            w.recrep.repeating_time.dirty = true;
        }
        ("tg", "textDiscountPercentage") => w.tp.discount_percent = v.into(),
        ("tg", "comboProcDiscountType") => pick(&mut w.tp.discount_type, i),
        ("tg", "textTreatNote") => w.tp.note = v.into(),
        ("tg", "checkTreatPlanShowCompleted") => w.tp.show_completed = y,
        ("tg", "checkTreatPlanItemized") => w.tp.itemized = y,
        ("tg", "checkTPSaveSigned") => w.tp.save_signed = y,
        ("tg", "radioTreatPlanSortTooth") => w.tp.sort_tooth = y,
        ("tg", "radioTreatPlanSortOrder") => w.tp.sort_tooth = !y,
        ("tg", "checkPromptSaveTP") => w.tp.prompt_save = y,
        ("tg", c) if c.starts_with("textInsHist") => {
            let key = match &c[11..] {
                "BW" => "InsHistBWCodes",
                "FMX" => "InsHistPanoCodes",
                "Exam" => "InsHistExamCodes",
                "Prophy" => "InsHistProphyCodes",
                "Debridement" => "InsHistDebridementCodes",
                "PerioMaint" => "InsHistPerioMaintCodes",
                x => return w.tp.ins_hist[tp_chart::INS_HIST.iter().position(|(n, _)| *n == format!("InsHist{x}Codes")).unwrap()] = v.into(),
            };
            w.tp.ins_hist[tp_chart::INS_HIST.iter().position(|(n, _)| *n == key).unwrap()] = v.into();
        }
        ("tf", "checkFrequency") => w.freq.check_frequency = y,
        ("tf", c) if c.starts_with("textDiscount") => {
            let key = match &c[12..] {
                "PACodes" => "DiscountPlanPACodes",
                "XrayCodes" => "DiscountPlanXrayCodes",
                x => return w.freq.codes[tp_chart::FREQ_CODES.iter().position(|(n, _)| *n == format!("DiscountPlan{x}")).unwrap()] = v.into(),
            };
            w.freq.codes[tp_chart::FREQ_CODES.iter().position(|(n, _)| *n == key).unwrap()] = v.into();
        }
        ("ch", "comboToothNomenclature") => w.chart.tooth_nomenclature = i,
        ("ch", "checkAutoClearEntryStatus") => w.chart.auto_clear_entry = y,
        ("ch", "_diseaseDefNum") => w.chart.problems_none = i,
        ("ch", "_medicationNum") => w.chart.meds_none = i,
        ("ch", "_alergyDefNum") => w.chart.allergies_none = i,
        ("ch", "checkChartNonPatientWarn") => w.chart.non_patient_warn = y,
        ("ch", "checkMedicalFeeUsedForNewProcs") => w.chart.medical_fee = y,
        ("ch", "checkProvColorChart") => w.chart.prov_color = y,
        ("ch", "checkPerioSkipMissingTeeth") => w.chart.perio_skip_missing = y,
        ("ch", "checkPerioTreatImplantsAsNotMissing") => w.chart.perio_implants = y,
        ("ch", "checkDxIcdVersion") => w.chart.icd10 = y,
        ("ch", "textICD9DefaultForNewProcs") => w.chart.icd_default = v.into(),
        ("ch", "textMedDefaultStopDays") => w.chart.med_stop_days = v.into(),
        ("ch", "checkScreeningsUseSheets") => w.chart.screenings_sheets = y,
        ("ch", "comboProcCodeListSort") => w.chart.proc_code_sort = i,
        ("ch", "checkBoxRxClinicUseSelected") => w.chart.rx_clinic_selected = y,
        ("ch", "checkIsAlertRadiologyProcsEnabled") => w.chart.alert_radiology = y,
        ("ch", "checkShowPlannedApptPrompt") => w.chart.planned_prompt = y,
        ("ch", "checkChartOrthoTabAutomaticCheckboxes") => w.chart.ortho_checkboxes = y,
        ("cp", "checkProcGroupNoteDoesAggregate") => w.procs.group_note_aggregate = y,
        ("cp", "checkProcsPromptForAutoNote") => w.procs.prompt_auto_note = y,
        ("cp", "checkSignatureAllowDigital") => w.procs.signature_digital = y,
        ("cp", "checkProcNoteConcurrencyMerge") => w.procs.note_concurrency_merge = y,
        ("cp", "checkNotesProviderSigOnly") => w.procs.provider_sig_only = y,
        ("cp", "checkAllowSettingProcsComplete") => w.procs.allow_complete = y,
        ("cp", "checkProcLockingIsAllowed") => w.procs.locking_allowed = y,
        ("cp", "checkProcEditRequireAutoCode") => w.procs.require_auto_codes = y,
        ("cp", "checkClaimProcsAllowEstimatesOnCompl") => w.procs.backdate_estimates = y,
        ("cp", "comboProcFeeUpdatePrompt") => w.procs.fee_update_prompt = i,
        ("cp", "checkProcProvChangesCp") => w.procs.prov_changes_cp = y,
        ("cp", "checkProcNoteSigsBlocked") => w.procs.sigs_blocked = y,
        ("mw", "textMainWindowTitle") => w.main_win.title = v.into(),
        ("mw", "comboShowID") => w.main_win.show_id = i,
        ("mw", "checkTitleBarShowSpecialty") => w.main_win.show_specialty = y,
        ("mw", "checkTitleBarShowSite") => w.main_win.show_site = y,
        ("mw", "checkUseClinicAbbr") => w.main_win.clinic_abbr = y,
        ("mw", "checkRefresh") => w.main_win.refresh = y,
        ("mw", "checkPrefFName") => w.main_win.pref_fname = y,
        ("mw", "checkPatientSelectWindowShowGetAll") => w.main_win.show_get_all = y,
        ("mw", "checkShowInactivePatientsDefault") => w.main_win.show_inactive = y,
        ("mw", "checkEnterpriseAllowRefreshWhileTyping") => w.main_win.allow_refresh_typing = y,
        ("mw", "textPopupsDisableDays") => w.main_win.popup_days = v.into(),
        ("mw", "textPopupsDisableTimeSpan") => w.main_win.popup_time = v.into(),
        ("ms", "textProcessSigsIntervalInSecs") => {
            w.misc.process_sigs.text = v.into();
            w.misc.process_sigs.dirty = true;
        }
        ("ms", "textSignalInactiveMinutes") => {
            w.misc.signal_inactive.text = v.into();
            w.misc.signal_inactive.dirty = true;
        }
        ("ms", "textAlertInterval") => w.misc.alert_interval.text = v.into(),
        ("ms", "textInactiveAlert") => w.misc.inactive_alert.text = v.into(),
        ("ms", "checkImeCompositionCompatibility") => w.misc.ime = y,
        ("ms", "textSyncCode") => w.misc.sync_code = v.into(),
        ("ms", "textWebServiceServerName") => w.misc.web_service_server = v.into(),
        ("ms", "textAlertCloudSessions") => w.misc.cloud_sessions.text = v.into(),
        ("ms", "comboTrackClinic") => w.misc.track_clinic = i,
        ("ms", "checkSubmitExceptions") => w.misc.submit_exceptions = y,
        ("ms", "textAuditEntries") => w.misc.audit_entries.text = v.into(),
        ("ms", "checkAuditTrailUseReportingServer") => w.misc.audit_reporting_server = y,
        ("ms", "checkBackupIndexesDisabled") => w.misc.backup_indexes_disabled = y,
        _ => panic!("unknown control {page} {c}"),
    }
}

/// SelectedIndex set on a keyed list (-1 clears the selection and the text, but the remembered key stays).
fn pick(p: &mut KeyPick, i: i64) {
    if i < 0 {
        p.sel = None;
        p.other.clear();
    } else if (i as usize) < p.items.len() {
        p.select(i as usize);
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut w = s.prefs_open().unwrap();
    for a in std::env::args().skip(1).filter(|a| a != "--") {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "set" => set(&mut w, f[1], f[2], f[3]),
            "sync" => {
                w.synced.insert(f[1].into(), f[2].into());
            }
            "validate" => {
                let m = match f[1] {
                    "ms" if f[2] == "textProcessSigsIntervalInSecs_Validating" => cd_core::setup_prefs::main_misc::process_sigs_validating(&mut w),
                    "ms" => cd_core::setup_prefs::main_misc::signal_inactive_validating(&mut w),
                    "cs" => {
                        account2::claim_id_prefix_validating(&mut w);
                        None
                    }
                    "fg" => family::claim_snapshot_validating(&mut w),
                    _ => account::aging_time_validating(&mut w),
                };
                if let Some(m) = m {
                    println!("MSG {m}");
                }
            }
            "event" => match f[2] {
                "comboPayPlansVersion_SelectionChangeCommitted" => {
                    let i = w.pay.version;
                    account2::pay_plans_version_changed(&mut w, i)
                }
                "comboPaymentClinicSetting_ChangeCommitted" => {
                    let i = w.pay.pay_clinic;
                    account2::pay_clinic_changed(&mut w, i)
                }
                "checkPaymentsPromptForPayType_Click" => {
                    let on = w.pay.prompt_pay_type;
                    account2::prompt_pay_type_clicked(&mut w, on)
                }
                "checkRecurringChargesAutomated_Click" => account2::recurring_automated_clicked(&mut w.recrep),
                "checkRepeatingChargesAutomated_Click" => account2::repeating_automated_clicked(&mut w.recrep),
                "textClaimIdPrefix_Validating" => account2::claim_id_prefix_validating(&mut w),
                "checkPatientSelectFilterRestrictedClinics_Click" => {
                    let on = w.main_win.filter_restricted;
                    cd_core::setup_prefs::main_misc::filter_restricted_clicked(&mut w, on)
                }
                "checkEnterpriseAllowRefreshWhileTyping_Click" => {
                    let on = w.main_win.allow_refresh_typing;
                    cd_core::setup_prefs::main_misc::allow_refresh_typing_clicked(&mut w, on)
                }
                x => panic!("unknown event {x}"),
            },
            "vtime" => {
                let today = w.today;
                match f[2] {
                    "textDynamicPayPlan" => w.pay.run_time.validate(today),
                    "textRecurringChargesTime" => w.recrep.recurring_time.validate(today),
                    _ => w.recrep.repeating_time.validate(today),
                }
            }
            "baddebt" => {
                let nums: Vec<i64> = f[2].split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                let rows = s.prefs_bad_debt_picker().unwrap();
                w.adj.bad_debt = account2::bad_debt_picked(&rows, &nums, true);
            }
            "save" => match s.prefs_save(&mut w) {
                Ok(()) => println!("CHANGED {}", if w.changed { "Y" } else { "N" }),
                Err(e) => println!("FAIL {}", e.0),
            },
            "show" => println!("{:#?}", w.appt.broken_procs),
            x => panic!("unknown step {x}"),
        }
    }
}
