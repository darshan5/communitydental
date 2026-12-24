//! Family - General (UserControlFamilyGeneral) and Insurance (UserControlFamilyInsurance), with the actions their boxes
//! run at once: the phone number table sync and the changes to every insurance plan.
use super::{pin_date_t, pout_date_t, stop, PrefsWindow, Saver};
use crate::{security_log, Result, Session};
use cd_model::*;

pub const SUPER_FAM_SORT: &[&str] = &["Name Asc", "Name Desc", "PatNum Asc", "PatNum Desc"];
/// ClaimSnapshotTrigger: stored by name.
pub const SNAPSHOT_TRIGGERS: &[(&str, &str)] = &[("ClaimCreate", "Claim Created"), ("Service", "Service - Specific Time"), ("InsPayment", "Insurance Payment Received")];
pub const COB_RULES: &[&str] = &["Basic", "Standard", "CarveOut", "SecondaryMedicaid"];
/// EclaimCobInsPaidBehavior without Default (that one is only for the carrier window).
pub const COB_PAID: &[(i64, &str)] = &[(1, "Claim Level"), (2, "Procedure Level"), (3, "Both")];

/// The Family - General page.
#[derive(Clone, Debug, Default)]
pub struct FamilyGeneral {
    pub text_ok_treat_as_no: bool,
    pub send_opt_out_text: bool,
    pub fam_phi_access: bool,
    pub google_maps: bool,
    pub select_prov: bool,
    /// -1 when nothing is selected.
    pub super_sort: i64,
    pub super_sync: bool,
    pub super_add_ins: bool,
    /// The Claim Snapshot group is hidden when the trigger was Claim Created on opening.
    pub snapshot_visible: bool,
    /// The Service Run Time box.
    pub snapshot_time: String,
    /// The box was typed in since its last Validating event.
    pub snapshot_dirty: bool,
    pub preferred_referrals: bool,
    pub autofill_email: bool,
    pub allow_pats_at_hq: bool,
    pub ssn_masked: bool,
    pub dob_masked: bool,
    pub same_for_family: bool,
    pub pronouns: bool,
    pub usps: bool,
    /// The phone number table was in use or has been synced (so checking the box won't offer the sync again).
    pub phone_table_synced: bool,
}

/// The Insurance page.
#[derive(Clone, Debug, Default)]
pub struct FamilyInsurance {
    pub plans_shared: bool,
    pub ppo_percent: bool,
    pub copay_blank_zero: bool,
    pub fixed_blank_zero: bool,
    pub out_of_network_blank_zero: bool,
    pub show_ucr: bool,
    pub assign_ben: bool,
    pub ppo_sec_writeoffs: bool,
    pub charted_desc: bool,
    pub tracking_requires_error: bool,
    pub exclusions_ucr: bool,
    pub exclusions_do_not_bill: bool,
    pub billing_type_from_plan: bool,
    pub zero_wo_annual_max: bool,
    pub zero_wo_freq: bool,
    /// -1 when nothing is selected.
    pub cob_rule: i64,
    /// Send Paid By Other Insurance At; None when the saved value isn't offered.
    pub cob_paid: Option<i64>,
    pub per_visit_pat_code: String,
    pub per_visit_ins_code: String,
}

impl FamilyGeneral {
    /// The super family group shows when the shared ShowFeatureSuperfamilies preference is on.
    pub fn super_visible(w: &PrefsWindow) -> bool {
        w.sync_bool("ShowFeatureSuperfamilies")
    }

    pub(super) fn super_visible_raw(synced: &std::collections::HashMap<String, String>) -> bool {
        super::pin_bool(synced.get("ShowFeatureSuperfamilies").map(|s| s.as_str()).unwrap_or(""))
    }
}

/// The trigger's index in SNAPSHOT_TRIGGERS (PIn.Enum by name; unknown is the first).
pub fn snapshot_trigger(w: &PrefsWindow) -> usize {
    SNAPSHOT_TRIGGERS.iter().position(|t| t.0 == w.sync_raw("ClaimSnapshotTriggerType")).unwrap_or(0)
}

/// textClaimSnapShotRunTime_Validating: a valid time becomes the shared preference (on 1881-01-01); an invalid one
/// gives 24.3's message and changes nothing.
pub fn claim_snapshot_validating(w: &mut PrefsWindow) -> Option<&'static str> {
    w.fam.snapshot_dirty = false;
    match super::parse_time_text(&w.fam.snapshot_time, w.today) {
        Some(t) => {
            let d = chrono::NaiveDate::from_ymd_opt(1881, 1, 1).unwrap().and_time(t.time());
            w.synced.insert("ClaimSnapshotRunTime".into(), pout_date_t(d));
            None
        }
        None => Some("Service Snapshot Run Time must be a valid time value."),
    }
}

/// PhoneNumbers.RemoveNonDigitsAndTrimStart.
fn digits_trimmed(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect::<String>().trim_start_matches(['0', '1']).to_string()
}

impl Session {
    pub(super) fn prefs_fill_family(&mut self, w: &mut PrefsWindow) -> Result<()> {
        let b = |n: &str| w.bool(n);
        let mut f = FamilyGeneral {
            text_ok_treat_as_no: b("TextMsgOkStatusTreatAsNo"),
            send_opt_out_text: b("TextOptOutSendNotification"),
            fam_phi_access: b("FamPhiAccess"),
            google_maps: b("ShowFeatureGoogleMaps"),
            select_prov: b("PriProvDefaultToSelectProv"),
            super_sort: super::sel(w.long("SuperFamSortStrategy"), SUPER_FAM_SORT.len()),
            super_sync: b("PatientAllSuperFamilySync"),
            super_add_ins: b("SuperFamNewPatAddIns"),
            snapshot_visible: true,
            preferred_referrals: b("ShowPreferedReferrals"),
            autofill_email: b("AddFamilyInheritsEmail"),
            allow_pats_at_hq: b("ClinicAllowPatientsAtHeadquarters"),
            ssn_masked: b("PatientSSNMasked"),
            dob_masked: b("PatientDOBMasked"),
            same_for_family: b("SameForFamilyCheckboxesUnchecked"),
            pronouns: b("ShowPreferredPronounsForPats"),
            usps: b("AddressVerifyWithUSPS"),
            ..Default::default()
        };
        f.snapshot_visible = snapshot_trigger(w) != 0;
        // FillSynced: the time as ToShortTimeString (12:00 AM for a blank value).
        let t = pin_date_t(w.sync_raw("ClaimSnapshotRunTime")).map(|d| d.time()).unwrap_or_default();
        f.snapshot_time = crate::format::short_time(w.today.and_time(t));
        f.phone_table_synced = w.sync_bool("PatientPhoneUsePhonenumberTable");
        let cob_paid = w.long("ClaimCobInsPaidBehavior");
        let ins = FamilyInsurance {
            plans_shared: b("InsurancePlansShared"),
            ppo_percent: b("InsDefaultPPOpercent"),
            copay_blank_zero: b("CoPay_FeeSchedule_BlankLikeZero"),
            fixed_blank_zero: b("FixedBenefitBlankLikeZero"),
            out_of_network_blank_zero: b("InsOutOfNetworkBlankLikeZero"),
            show_ucr: b("InsDefaultShowUCRonClaims"),
            assign_ben: b("InsDefaultAssignBen"),
            ppo_sec_writeoffs: b("InsPPOsecWriteoffs"),
            charted_desc: b("ClaimPrintProcChartedDesc"),
            tracking_requires_error: b("ClaimTrackingRequiresError"),
            exclusions_ucr: b("InsPlanUseUcrFeeForExclusions"),
            exclusions_do_not_bill: b("InsPlanExclusionsMarkDoNotBillIns"),
            billing_type_from_plan: b("PatInitBillingTypeFromPriInsPlan"),
            zero_wo_annual_max: b("InsPlansZeroWriteOffsOnAnnualMax"),
            zero_wo_freq: b("InsPlansZeroWriteOffsOnFreqOrAging"),
            cob_rule: super::sel(w.long("InsDefaultCobRule"), COB_RULES.len()),
            cob_paid: COB_PAID.iter().find(|c| c.0 == cob_paid).map(|c| c.0),
            per_visit_pat_code: w.raw("PerVisitPatAmountProcCode").to_string(),
            per_visit_ins_code: w.raw("PerVisitInsAmountProcCode").to_string(),
        };
        w.fam = f;
        w.ins = ins;
        Ok(())
    }

    /// PhoneNumbers.SyncAllPats (the Sync button, or checking "Store patient phone numbers in a separate table"): every
    /// patient's home, work and wireless numbers written to the phone number table, per clinic, and the old rows (all
    /// but Other, and blank ones) deleted after.
    pub fn prefs_sync_phone_numbers(&mut self, w: &mut PrefsWindow) -> Result<()> {
        let old: Vec<i64> = self
            .db
            .rows("SELECT PhoneNumberNum FROM phonenumber WHERE PhoneType!=? OR PhoneNumberVal=''", (PhoneType::Other.0,))?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        let mut clinics: Vec<i64> = self.db.rows("SELECT ClinicNum FROM clinic ORDER BY ItemOrder", ())?.iter().map(|r| r[0].as_i64()).collect();
        clinics.push(0);
        for c in clinics {
            for (t, field) in [(PhoneType::HmPhone, "HmPhone"), (PhoneType::WkPhone, "WkPhone"), (PhoneType::WirelessPhone, "WirelessPhone")] {
                let rows = self.db.rows(&format!("SELECT PatNum, {field} FROM patient WHERE {field}!='' AND ClinicNum=? ORDER BY PatNum"), (c,))?;
                for r in rows {
                    let val = r[1].as_str();
                    let digits = digits_trimmed(&val);
                    if digits.is_empty() {
                        continue;
                    }
                    let mut p = PhoneNumber { pat_num: r[0].as_i64(), phone_number_val: val, phone_number_digits: digits, phone_type: t, ..Default::default() };
                    self.db.insert(&mut p)?;
                }
            }
        }
        for chunk in old.chunks(5000) {
            let list = chunk.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM phonenumber WHERE PhoneNumberNum IN ({list})"), ())?;
        }
        w.fam.phone_table_synced = true;
        Ok(())
    }

    /// The "Insurance plans default to assignment of benefits" box clicked and the question answered Yes: every
    /// subscriber's assignment set to the box (InsSubs.SetAllSubsAssignBen), with the InsPlanChangeAssign entry.
    /// Returns the count for "Plans affected: N". Needs InsPlanChangeAssign (24.3 stops silently without it: None).
    pub fn prefs_set_all_assign_ben(&mut self, on: bool) -> Result<Option<u64>> {
        if !self.has_permission(EnumPermType::InsPlanChangeAssign)? {
            return Ok(None);
        }
        let v = if on { 1 } else { 0 };
        let n = self.db.execute(&format!("UPDATE inssub SET AssignBen={v} WHERE AssignBen!={v}"), ())?;
        let user = self.user.clone();
        security_log::write(
            &mut self.db,
            &user,
            EnumPermType::InsPlanChangeAssign,
            0,
            &format!("The following count of plan(s) had their assignment of benefits updated in the Family tab in Module Preferences: {n}"),
            0,
        )?;
        Ok(Some(n))
    }

    /// The question before prefs_set_all_assign_ben, with its title "Change all plans?".
    pub fn prefs_assign_ben_question(on: bool) -> &'static str {
        if on {
            "Would you like to immediately change all plans to use assignment of benefits?\r\nWarning: This will update all existing plans to render payment to the provider on all future claims."
        } else {
            "Would you like to immediately change all plans to not use assignment of benefits?\r\nWarning: This will update all existing plans to render payment to the patient on all future claims."
        }
    }

    /// "Insurance plans default to show UCR fee on claims" checked and Yes to "Would you like to immediately change all
    /// plans to show office UCR fees on claims?" (InsPlans.SetAllPlansToShowUCR): logged per plan. Returns the count.
    pub fn prefs_set_all_plans_ucr(&mut self) -> Result<usize> {
        let plans = self.db.select::<InsPlan>("WHERE ClaimsUseUCR = 0", ())?;
        self.db.execute("UPDATE insplan SET ClaimsUseUCR=1", ())?;
        for p in &plans {
            self.prefs_ins_log("ClaimsUseUCR", "0", "1", p)?;
        }
        Ok(plans.len())
    }

    /// The COB rule changed and Yes to "Would you like to change the COB rule for all existing insurance plans?"
    /// (InsPlans.UpdateCobRuleForAll): logged per plan, the old rule by name and the new by number, as 24.3 does.
    pub fn prefs_set_all_cob_rule(&mut self, rule: i64) -> Result<()> {
        let plans = self.db.select::<InsPlan>("WHERE CobRule != ?", (rule,))?;
        self.db.execute(&format!("UPDATE insplan SET CobRule={rule}"), ())?;
        for p in &plans {
            self.prefs_ins_log("CobRule", p.cob_rule.name(), &rule.to_string(), p)?;
        }
        Ok(())
    }

    fn prefs_ins_log(&mut self, field: &str, old: &str, new: &str, p: &InsPlan) -> Result<()> {
        let mut l = InsEditLog {
            field_name: field.into(),
            user_num: self.user.user_num,
            old_value: old.into(),
            new_value: new.into(),
            log_type: InsEditLogType::InsPlan,
            f_key: p.plan_num,
            parent_key: 0,
            description: format!("{} - {}", p.group_num, p.group_name),
            ..Default::default()
        };
        self.db.insert(&mut l)?;
        Ok(())
    }

    /// ProcedureCodes.IsValidCode: in the code list exactly as typed.
    fn prefs_code_exists(&mut self, code: &str) -> Result<bool> {
        Ok(!code.is_empty() && !self.db.rows("SELECT 1 FROM procedurecode WHERE BINARY ProcCode = ? LIMIT 1", (code.to_string(),))?.is_empty())
    }
}

/// SaveFamilyGeneral (the super family preferences only while their group shows).
pub(super) fn save_general(sv: &mut Saver, f: &FamilyGeneral, super_visible: bool, today: chrono::NaiveDate) -> Result<bool> {
    if super::parse_time_text(&f.snapshot_time, today).is_none() {
        return stop("Service Snapshot Run Time must be a valid time value.");
    }
    let mut c = false;
    c |= sv.bool("TextMsgOkStatusTreatAsNo", f.text_ok_treat_as_no)?;
    c |= sv.bool("TextOptOutSendNotification", f.send_opt_out_text)?;
    c |= sv.bool("FamPhiAccess", f.fam_phi_access)?;
    c |= sv.bool("ShowFeatureGoogleMaps", f.google_maps)?;
    c |= sv.bool("PriProvDefaultToSelectProv", f.select_prov)?;
    if super_visible {
        c |= sv.long("SuperFamSortStrategy", f.super_sort)?;
        c |= sv.bool("PatientAllSuperFamilySync", f.super_sync)?;
        c |= sv.bool("SuperFamNewPatAddIns", f.super_add_ins)?;
    }
    c |= sv.bool("ShowPreferedReferrals", f.preferred_referrals)?;
    c |= sv.bool("AddFamilyInheritsEmail", f.autofill_email)?;
    c |= sv.bool("ClinicAllowPatientsAtHeadquarters", f.allow_pats_at_hq)?;
    c |= sv.bool("PatientSSNMasked", f.ssn_masked)?;
    c |= sv.bool("PatientDOBMasked", f.dob_masked)?;
    c |= sv.bool("SameForFamilyCheckboxesUnchecked", f.same_for_family)?;
    c |= sv.bool("ShowPreferredPronounsForPats", f.pronouns)?;
    c |= sv.bool("AddressVerifyWithUSPS", f.usps)?;
    Ok(c)
}

/// SaveFamilyInsurance.
pub(super) fn save_insurance(sv: &mut Saver, i: &FamilyInsurance) -> Result<bool> {
    let pat = &i.per_visit_pat_code;
    let ins = &i.per_visit_ins_code;
    if !pat.trim().is_empty() && !sv.s.prefs_code_exists(pat)? {
        return stop("Please enter a valid 'Patient copay procedure code'.");
    }
    if !ins.trim().is_empty() && !sv.s.prefs_code_exists(ins)? {
        return stop("Please enter a valid 'Insurance procedure code'.");
    }
    if pat == ins && !ins.trim().is_empty() {
        return stop("'Per Visit' Procedure Codes must be different.");
    }
    let mut c = false;
    c |= sv.bool("InsurancePlansShared", i.plans_shared)?;
    c |= sv.bool("InsDefaultPPOpercent", i.ppo_percent)?;
    c |= sv.bool("CoPay_FeeSchedule_BlankLikeZero", i.copay_blank_zero)?;
    c |= sv.bool("FixedBenefitBlankLikeZero", i.fixed_blank_zero)?;
    c |= sv.bool("InsOutOfNetworkBlankLikeZero", i.out_of_network_blank_zero)?;
    c |= sv.bool("InsDefaultShowUCRonClaims", i.show_ucr)?;
    c |= sv.bool("InsDefaultAssignBen", i.assign_ben)?;
    c |= sv.bool("InsPPOsecWriteoffs", i.ppo_sec_writeoffs)?;
    c |= sv.bool("ClaimPrintProcChartedDesc", i.charted_desc)?;
    c |= sv.bool("ClaimTrackingRequiresError", i.tracking_requires_error)?;
    c |= sv.bool("InsPlanExclusionsMarkDoNotBillIns", i.exclusions_do_not_bill)?;
    c |= sv.bool("InsPlanUseUcrFeeForExclusions", i.exclusions_ucr)?;
    c |= sv.bool("PatInitBillingTypeFromPriInsPlan", i.billing_type_from_plan)?;
    c |= sv.bool("InsPlansZeroWriteOffsOnAnnualMax", i.zero_wo_annual_max)?;
    c |= sv.bool("InsPlansZeroWriteOffsOnFreqOrAging", i.zero_wo_freq)?;
    c |= sv.long("InsDefaultCobRule", i.cob_rule)?;
    c |= sv.long("ClaimCobInsPaidBehavior", i.cob_paid.unwrap_or(0))?;
    c |= sv.string("PerVisitPatAmountProcCode", pat)?;
    c |= sv.string("PerVisitInsAmountProcCode", ins)?;
    Ok(c)
}

#[cfg(test)]
mod tests {
    #[test]
    fn digits() {
        assert_eq!(super::digits_trimmed("1 (503) 555-0100"), "5035550100");
        assert_eq!(super::digits_trimmed("abc"), "");
    }
}
