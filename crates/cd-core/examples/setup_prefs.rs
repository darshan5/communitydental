//! The Preferences pages on cdtest, as the reference program SetupPrefsRef: set|page|control|value, sync|PrefName|value,
//! validate|page|method, save. Controls go by 24.3's names.
use cd_core::setup_prefs::{account, account2, enterprise, family, imaging_manage, tp_chart, KeyPick, PrefsWindow};
use cd_core::{auth, open};
use cd_db::Settings;

fn set(w: &mut PrefsWindow, page: &str, c: &str, v: &str) {
    let y = v == "Y";
    let i: i64 = v.parse().unwrap_or(-1);
    let idx = |i: i64| if i < 0 { None } else { Some(i as usize) };
    let kp = |p: &mut KeyPick, i: i64| {
        if i >= 0 {
            p.select(i as usize)
        }
    };
    match (page, c) {
        ("ig", "textDefaultImageImportFolder") => w.imaging.import_folder = v.into(),
        ("ig", "textAutoImportFolder") => w.imaging.auto_import_folder = v.into(),
        ("ig", "checkPDFLaunchWindow") => w.imaging.pdf_launch_window = y,
        ("ig", "checkImagesModuleUsesOld2020") => w.imaging.uses_old_2020 = y,
        ("ig", "_imageCategoryDefault") => w.imaging.image_category = i,
        ("ig", "_videoImageCategoryDefault") => w.imaging.video_category = i,
        ("ig", "textUnits") => w.imaging.units = v.into(),
        ("ig", "textScale") => w.imaging.scale.text = v.into(),
        ("ig", "textDecimals") => w.imaging.decimals.text = v.into(),
        ("ig", "checkImagingOrderDescending") => w.imaging.order_descending = y,
        ("mg", "textClaimsReceivedDays") => w.manage.claims_received_days.text = v.into(),
        ("mg", "comboTimeCardOvertimeFirstDayOfWeek") => w.manage.overtime_first_day = i,
        ("mg", "checkTimeCardADP") => w.manage.adp_includes_name = y,
        ("mg", "checkClaimsSendWindowValidateOnLoad") => w.manage.claims_send_validate = y,
        ("mg", "checkScheduleProvEmpSelectAll") => w.manage.schedule_select_all = y,
        ("mg", "checkClockEventAllowBreak") => w.manage.allow_break = y,
        ("mg", "checkEraAllowTotalPayment") => w.manage.era_allow_total = y,
        ("mg", "checkClaimPaymentBatchOnly") => w.manage.claim_payment_batch_only = y,
        ("mg", "checkEraOneClaimPerPage") => w.manage.era_one_claim_per_page = y,
        ("mg", "checkIncludeEraWOPercCoPay") => w.manage.era_wo_perc_copay = y,
        ("mg", "checkShowAutoDeposit") => w.manage.show_auto_deposit = y,
        ("mg", "comboEraAutomation") => w.manage.era_automation.sel = idx(i),
        ("mg", "comboDepositSoftware") => w.manage.deposit_software.sel = idx(i),
        ("mg", "checkRxHideProvsWithoutDEA") => w.manage.rx_hide_no_dea = y,
        ("mg", "checkAccountingInvoiceAttachmentsSaveInDatabase") => w.manage.invoice_attachments_in_db = y,
        ("mg", "comboEraWriteoff") => w.manage.era_writeoff.sel = idx(i),
        ("mg", "checkTimeCardUseLocal") => w.manage.time_card_local = y,
        ("mg", "comboEraCheckPaymentType") => kp(&mut w.manage.era_chk, i),
        ("mg", "comboAchPaymentType") => kp(&mut w.manage.era_ach, i),
        ("mg", "comboFwtPaymentType") => kp(&mut w.manage.era_fwt, i),
        ("mg", "comboEraDefaultPaymentType") => kp(&mut w.manage.era_default, i),
        ("mg", "textEraNoAutoProcessCarcCodes") => w.manage.carc_codes = v.into(),
        ("mb", "checkStatementShowReturnAddress") => w.billing.return_address = y,
        ("mb", "checkStatementShowNotes") => w.billing.show_notes = y,
        ("mb", "checkStatementShowAdjNotes") => w.billing.show_adj_notes = y,
        ("mb", "checkStatementShowProcBreakdown") => w.billing.proc_breakdown = y,
        ("mb", "comboUseChartNum") => w.billing.use_chart_num = i,
        ("mb", "checkStatementsAlphabetically") => w.billing.alphabetically = y,
        ("mb", "textStatementsCalcDueDate") => w.billing.calc_due_date.text = v.into(),
        ("mb", "textPayPlansBillInAdvanceDays") => w.billing.bill_in_advance.text = v.into(),
        ("mb", "textBillingElectBatchMax") => w.billing.batch_max.text = v.into(),
        ("mb", "checkIntermingleDefault") => w.billing.intermingle = y,
        ("or", "checkOrthoShowInChart") => w.ortho.show_in_chart = y,
        ("or", "checkOrthoEnabled") => w.ortho.enabled = y,
        ("or", "checkOrthoFinancialInfoInChart") => w.ortho.case_info_in_chart = y,
        ("or", "checkOrthoClaimMarkAsOrtho") => w.ortho.claim_mark_as_ortho = y,
        ("or", "checkOrthoClaimUseDatePlacement") => w.ortho.claim_use_date_placement = y,
        ("or", "checkDebondOverridesMonthsTreat") => w.ortho.debond_sets_months = y,
        ("or", "textOrthoMonthsTreat") => w.ortho.months_treat.text = v.into(),
        ("or", "checkApptModuleShowOrthoChartItem") => w.ortho.appt_show_ortho_chart = y,
        ("or", "_orthoAutoProcCodeNum") => w.ortho.auto_proc = i,
        ("or", "checkConsolidateInsPayment") => w.ortho.consolidate_ins_pay = y,
        ("or", "textBandingCodes") => w.ortho.banding_codes = v.into(),
        ("or", "textVisitCodes") => w.ortho.visit_codes = v.into(),
        ("or", "textDebondCodes") => w.ortho.debond_codes = v.into(),
        ("or", "checkOrthoChartLoggingOn") => w.ortho.chart_logging = y,
        ("eg", "checkPasswordsMustBeStrong") => w.ent.passwords_strong = y,
        ("eg", "checkPasswordsStrongIncludeSpecial") => w.ent.passwords_special = y,
        ("eg", "checkPasswordsWeakChangeToStrong") => w.ent.passwords_weak_change = y,
        ("eg", "checkSecurityLockIncludesAdmin") => w.ent.lock_includes_admin = y,
        ("eg", "textSecurityLogOffAfterMinutes") => w.ent.log_off_minutes = v.into(),
        ("eg", "checkUserNameManualEntry") => w.ent.user_name_manual = y,
        ("eg", "textPatientSelectSearchMinChars") => w.ent.min_chars.text = v.into(),
        ("eg", "textPatientSelectSearchPauseMs") => w.ent.pause_ms.text = v.into(),
        ("eg", "textEnterpriseExactMatchPhoneNumDigits") => w.ent.exact_digits.text = v.into(),
        ("eg", "checkEnterpriseExactMatchPhone") => w.ent.exact_phone = y,
        ("eg", "checkEnableEmailAddressAutoComplete") => w.ent.email_autocomplete = y,
        ("eg", "checkEnterpriseCommlogOmitDefaults") => w.ent.commlog_omit_defaults = y,
        ("eg", "checkDatabaseGlobalVariablesDontSet") => w.ent.db_globals_dont_set = y,
        ("eg", "textProcessSigsIntervalInSecs") => w.ent.process_sigs.text = v.into(),
        ("eg", "textSignalInactiveMinutes") => w.ent.signal_inactive.text = v.into(),
        ("ea", "checkAgingCalculateOnBatchClaimReceipt") => w.ent_acct.aging_on_batch = y,
        ("ea", "checkBillingShowTransSinceBalZero") => w.ent_acct.trans_since_zero = y,
        ("ea", "checkClaimReportReceivedByService") => w.ent_acct.reports_by_service = y,
        ("ea", "radioReceiveAtAnInterval") => enterprise::ent_interval_changed(&mut w.ent_acct, y),
        ("ea", "radioReceiveAtASetTime") => enterprise::ent_interval_changed(&mut w.ent_acct, !y),
        ("ea", "textClaimReportReceiveInterval") => w.ent_acct.interval = v.into(),
        ("ea", "textClaimReportReceiveTime") => w.ent_acct.receive_time.text = v.into(),
        ("ea", "comboRigorousAccounting") => w.ent_acct.rigorous_accounting = i,
        ("ea", "comboRigorousAdjustments") => w.ent_acct.rigorous_adjustments = i,
        ("ea", "checkPaymentWindowDefaultHideSplits") => w.ent_acct.hide_splits = y,
        ("ea", "textClaimIdPrefix") => w.ent_acct.claim_prefix = v.into(),
        ("ea", "textBillingElectBatchMax") => w.ent_acct.batch_max.text = v.into(),
        // Picked with the event step (its index is the step's fourth part).
        ("ea", "comboPayPlansVersion") | ("ea", "comboPaymentClinicSetting") | ("ef", "comboClaimSnapshotTriggerType") => {}
        ("ep", "checkEnterpriseApptList") => w.ent_appts.appt_list = y,
        ("ep", "checkEnterpriseNoneApptViewDefaultDisabled") => w.ent_appts.none_view_disabled = y,
        ("ep", "checkEnterpriseHygProcUsePriProvFee") => w.ent_appts.hyg_uses_pri_prov_fee = y,
        ("ef", "checkShowFeeSchedGroups") => w.ent_fam.fee_sched_groups = y,
        ("ef", "textClaimSnapshotRunTime") => w.ent_fam.snapshot_time = v.into(),
        ("em", "checkEraRefreshOnLoad") => w.ent_manage.era_refresh_on_load = y,
        ("em", "checkEraStrictClaimMatching") => w.ent_manage.era_strict_matching = y,
        ("em", "checkEraShowStatusAndClinic") => w.ent_manage.era_status_clinic = y,
        ("em", "checkEnterpriseManualRefreshMainTaskLists") => w.ent_manage.manual_refresh_task_lists = y,
        ("er", "checkReportingServerCompNameOrURI") => w.ent_reports.use_server = y,
        ("er", "radioReportServerDirect") => w.ent_reports.direct = y,
        ("er", "radioReportServerMiddleTier") => w.ent_reports.direct = !y,
        ("er", "textReportingServerCompName") => w.ent_reports.server = v.into(),
        ("er", "comboReportingServerDbName") => w.ent_reports.database = v.into(),
        ("er", "textReportingServerMySqlUser") => w.ent_reports.user = v.into(),
        ("er", "textReportingServerURI") => w.ent_reports.uri = v.into(),
        ("sc", "checkUseReadOnlyServer") => w.servers.use_read_only = y,
        ("sc", "radioReadOnlyServerDirect") => w.servers.direct = y,
        ("sc", "radioReadOnlyServerMiddleTier") => w.servers.direct = !y,
        ("sc", "comboServerName") => w.servers.server = v.into(),
        ("sc", "comboDatabase") => w.servers.database = v.into(),
        ("sc", "textMysqlUser") => w.servers.user = v.into(),
        ("sc", "textMiddleTierURI") => w.servers.uri = v.into(),
        ("sc", "textSkySQL") => w.servers.ssl_ca = v.into(),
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
    // The shared check boxes on the new pages: a value set here is what their Click handler copies.
    let mut pending: std::collections::HashMap<String, bool> = Default::default();
    const SYNC_CHECKS: &[(&str, &str)] = &[
        ("checkApptsRequireProc", "ApptsRequireProc"),
        ("checkApptSecondaryProviderConsiderOpOnly", "ApptSecondaryProviderConsiderOpOnly"),
        ("checkShowFeatureSuperfamilies", "ShowFeatureSuperfamilies"),
        ("checkCloneCreateSuperFamily", "CloneCreateSuperFamily"),
        ("checkShowFeaturePatientClone", "ShowFeaturePatientClone"),
        ("checkPatClone", "ShowFeaturePatientClone"),
        ("checkEnterpriseAllowRefreshWhileTyping", "EnterpriseAllowRefreshWhileTyping"),
        ("checkPatientSelectFilterRestrictedClinics", "PatientSelectFilterRestrictedClinics"),
        ("checkPaymentsPromptForPayType", "PaymentsPromptForPayType"),
    ];
    for a in std::env::args().skip(1).filter(|a| a != "--") {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "set" if ["eg", "ea", "ep", "ef", "or"].contains(&f[1]) && SYNC_CHECKS.iter().any(|c| c.0 == f[2]) => {
                pending.insert(f[2].to_string(), f[3] == "Y");
            }
            "set" | "text" => set(&mut w, f[1], f[2], f[3]),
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
                    "eg" if f[2] == "textProcessSigsIntervalInSecs_Validating" => enterprise::ent_process_sigs_validating(&mut w),
                    "eg" => enterprise::ent_signal_inactive_validating(&mut w),
                    "ef" => enterprise::ent_snapshot_validating(&mut w),
                    "ea" if f[2] == "textClaimIdPrefix_Validating" => {
                        enterprise::ent_claim_prefix_validating(&mut w);
                        None
                    }
                    "ea" => {
                        let b = w.ent_acct.batch_max.clone();
                        imaging_manage::batch_max_validating(&mut w, b)
                    }
                    "mb" => {
                        let b = w.billing.batch_max.clone();
                        imaging_manage::batch_max_validating(&mut w, b)
                    }
                    "er" if f[2] == "textReportingServerURI_Validating" => {
                        enterprise::ent_reporting_uri_validating(&mut w);
                        None
                    }
                    "er" => {
                        enterprise::ent_reporting_server_validating(&mut w);
                        None
                    }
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
                "comboPaymentClinicSetting_ChangeCommitted" if f[1] == "py" => {
                    let i = w.pay.pay_clinic;
                    account2::pay_clinic_changed(&mut w, i)
                }
                "checkPaymentsPromptForPayType_Click" if f[1] == "py" => {
                    let on = w.pay.prompt_pay_type;
                    account2::prompt_pay_type_clicked(&mut w, on)
                }
                "checkRecurringChargesAutomated_Click" => account2::recurring_automated_clicked(&mut w.recrep),
                "checkRepeatingChargesAutomated_Click" => account2::repeating_automated_clicked(&mut w.recrep),
                "textClaimIdPrefix_Validating" => account2::claim_id_prefix_validating(&mut w),
                "checkPatientSelectFilterRestrictedClinics_Click" if f[1] == "mw" => {
                    let on = w.main_win.filter_restricted;
                    cd_core::setup_prefs::main_misc::filter_restricted_clicked(&mut w, on)
                }
                "checkEnterpriseAllowRefreshWhileTyping_Click" if f[1] == "mw" => {
                    let on = w.main_win.allow_refresh_typing;
                    cd_core::setup_prefs::main_misc::allow_refresh_typing_clicked(&mut w, on)
                }
                "checkPatClone_Click" => {
                    let on = pending.remove("checkPatClone").unwrap_or_else(|| w.sync_bool("ShowFeaturePatientClone"));
                    imaging_manage::ortho_pat_clone_clicked(&mut w, on)
                }
                "comboPaymentClinicSetting_ChangeCommitted" if f[1] == "ea" => {
                    let i: i64 = f.get(3).and_then(|x| x.parse().ok()).unwrap_or(0);
                    enterprise::ent_pay_clinic_changed(&mut w, i)
                }
                "comboPayPlansVersion_ChangeCommitted" => {
                    let i: i64 = f.get(3).and_then(|x| x.parse().ok()).unwrap_or(0);
                    enterprise::ent_pay_plans_version_changed(&mut w, i)
                }
                "checkPaymentsPromptForPayType_Click" if f[1] == "ea" => {
                    let on = pending.remove("checkPaymentsPromptForPayType").unwrap_or_else(|| w.sync_bool("PaymentsPromptForPayType"));
                    enterprise::ent_sync_clicked(&mut w, "PaymentsPromptForPayType", on)
                }
                "checkApptsRequireProc_Click" | "checkApptSecondaryProviderConsiderOpOnly_Click" | "checkShowFeatureSuperFamilies_Click" | "checkCloneCreateSuperFamily_Click" | "checkShowFeaturePatientClone_Click" | "checkEnterpriseAllowRefreshWhileTyping_Click" | "checkPatientSelectFilterRestrictedClinics_Click" => {
                    let name = match f[2] {
                        "checkApptsRequireProc_Click" => "ApptsRequireProc",
                        "checkApptSecondaryProviderConsiderOpOnly_Click" => "ApptSecondaryProviderConsiderOpOnly",
                        "checkShowFeatureSuperFamilies_Click" => "ShowFeatureSuperfamilies",
                        "checkCloneCreateSuperFamily_Click" => "CloneCreateSuperFamily",
                        "checkShowFeaturePatientClone_Click" => "ShowFeaturePatientClone",
                        "checkEnterpriseAllowRefreshWhileTyping_Click" => "EnterpriseAllowRefreshWhileTyping",
                        _ => "PatientSelectFilterRestrictedClinics",
                    };
                    let check = f[2].trim_end_matches("_Click");
                    let check = if check == "checkShowFeatureSuperFamilies" { "checkShowFeatureSuperfamilies" } else { check };
                    let on = pending.remove(check).unwrap_or_else(|| w.sync_bool(name));
                    enterprise::ent_sync_clicked(&mut w, name, on)
                }
                "comboClaimSnapshotTriggerType_ChangeCommitted" => {
                    let i: usize = f.get(3).and_then(|x| x.parse().ok()).unwrap_or(0);
                    enterprise::ent_snapshot_trigger_changed(&mut w, i)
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
            "tri" => {
                let t = match f[3] {
                    "Y" => Some(true),
                    "N" => Some(false),
                    _ => None,
                };
                match f[2] {
                    "checkAgingProcLifo" => w.experimental.aging_proc_lifo = t,
                    _ => w.ent.search_empty = t,
                }
            }
            "place" => {
                let nums: Vec<i64> = f[2].split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                w.ortho.placement.clear();
                for n in nums {
                    s.prefs_ortho_add_placement(&mut w, n).unwrap();
                }
            }
            "save" => match s.prefs_save(&mut w) {
                Ok(()) => {
                    if w.close_program {
                        println!("SWAP");
                    }
                    println!("CHANGED {}", if w.changed { "Y" } else { "N" })
                }
                Err(e) => println!("FAIL {}", e.0),
            },
            "show" => println!("{:#?}", w.appt.broken_procs),
            x => panic!("unknown step {x}"),
        }
    }
}
