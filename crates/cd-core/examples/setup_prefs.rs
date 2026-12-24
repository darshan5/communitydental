//! The Preferences pages on cdtest, as the reference program SetupPrefsRef: set|page|control|value, sync|PrefName|value,
//! validate|page|method, save. Controls go by 24.3's names.
use cd_core::setup_prefs::{account, family, PrefsWindow};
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
        _ => panic!("unknown control {page} {c}"),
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
                    "fg" => family::claim_snapshot_validating(&mut w),
                    _ => account::aging_time_validating(&mut w),
                };
                if let Some(m) = m {
                    println!("MSG {m}");
                }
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
