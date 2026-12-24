//! The Enterprise pages (UserControlEnterpriseGeneral, Account, Appts, Family, Manage, Reports). 24.3 shows them in the
//! tree only when ShowFeatureEnterprise is on, but fills and saves them on every Save either way.
use super::main_misc::NumBox;
use super::{pin_bool, pin_date_t, pin_long, PrefsWindow, Saver, TimeBox};
use crate::{security_log, Result, Session};
use cd_model::*;

/// RigorousAccounting and RigorousAdjustments, by index.
pub const RIGOROUS_ACCOUNTING: [&str; 3] = ["Rigorous", "Auto-Split Only", "Manual"];
pub const RIGOROUS_ADJUSTMENTS: [&str; 3] = ["Rigorous", "Link Only", "Manual"];

/// The Enterprise - General page.
#[derive(Clone, Debug, Default)]
pub struct EnterpriseGeneral {
    /// The read-only boxes for preferences the database may not have: None hides the box.
    pub dbm_disable_optimize: Option<bool>,
    pub dbm_skip_check_table: Option<bool>,
    pub update_streamline: Option<bool>,
    pub update_alter_large: Option<bool>,
    pub clinics: bool,
    pub passwords_strong: bool,
    pub passwords_special: bool,
    pub passwords_weak_change: bool,
    pub lock_includes_admin: bool,
    pub log_off_minutes: String,
    pub user_name_manual: bool,
    pub lock_date: String,
    pub lock_days: String,
    pub min_chars: NumBox,
    pub pause_ms: NumBox,
    /// The three-state box: None is the middle state, which isn't saved.
    pub search_empty: Option<bool>,
    pub exact_digits: NumBox,
    pub exact_phone: bool,
    pub email_autocomplete: bool,
    pub commlog_omit_defaults: bool,
    pub db_globals_dont_set: bool,
    /// The two signal boxes (shared with Miscellaneous).
    pub process_sigs: NumBox,
    pub signal_inactive: NumBox,
    /// The phone numbers were synced in this window (_doUsePhonenumTable).
    pub phone_table_synced: bool,
}

/// The Enterprise Account page.
#[derive(Clone, Debug, Default)]
pub struct EnterpriseAccount {
    pub aging_payplan_payments: Option<bool>,
    pub aging_on_batch: bool,
    pub trans_since_zero: bool,
    pub reports_by_service: bool,
    /// Receive at an interval (else at a set time).
    pub at_interval: bool,
    pub interval: String,
    pub interval_enabled: bool,
    pub receive_time: TimeBox,
    /// -1 when nothing is selected.
    pub rigorous_accounting: i64,
    pub rigorous_adjustments: i64,
    pub hide_splits: bool,
    /// The shared boxes' texts: the claim prefix and the statements per batch.
    pub claim_prefix: String,
    pub batch_max: NumBox,
    /// The aging time as the page shows it (read only here).
    pub aging_time: String,
}

/// The Enterprise Appts page.
#[derive(Clone, Debug, Default)]
pub struct EnterpriseAppts {
    pub appt_list: bool,
    pub none_view_disabled: bool,
    pub hyg_uses_pri_prov_fee: bool,
    /// The Changed flag, kept across saves of one window.
    pub changed: bool,
}

/// The Enterprise Family page.
#[derive(Clone, Debug, Default)]
pub struct EnterpriseFamily {
    pub snapshot_enabled: Option<bool>,
    pub fee_sched_groups: bool,
    pub snapshot_visible: bool,
    pub snapshot_time: String,
    pub snapshot_dirty: bool,
}

/// The Enterprise Manage page.
#[derive(Clone, Debug, Default)]
pub struct EnterpriseManage {
    pub era_refresh_on_load: bool,
    pub era_strict_matching: bool,
    pub era_status_clinic: bool,
    pub manual_refresh_task_lists: bool,
}

/// The Enterprise Reports page: the reporting server.
#[derive(Clone, Debug, Default)]
pub struct EnterpriseReports {
    pub use_server: bool,
    pub direct: bool,
    pub server: String,
    pub database: String,
    pub user: String,
    pub uri: String,
    pub changed: bool,
}

impl Session {
    pub(super) fn prefs_fill_enterprise(&mut self, w: &mut PrefsWindow) -> Result<()> {
        let pw = w.clone();
        let b = |n: &str| pw.bool(n);
        // A preference the database doesn't have hides its box (Prefs.GetOne throws).
        let opt = |n: &str| pw.has(n).then(|| pw.bool(n));
        let lock_date = super::super::format::parse_db_date(pw.raw("SecurityLockDate")).unwrap_or(cd_model::table::MIN_DATE);
        let clamp = |n: &str, lo: i64, hi: i64| super::conv_int(pw.raw(n)).map(|v| v as i64).unwrap_or(0).clamp(lo, hi).to_string();
        let mut min_chars = NumBox::new(1, 10, true);
        min_chars.text = clamp("PatientSelectSearchMinChars", 1, 10);
        let mut pause = NumBox::new(1, 10000, true);
        pause.text = clamp("PatientSelectSearchPauseMs", 1, 10000);
        let mut digits = NumBox::new(1, 25, true);
        digits.text = pw.long("EnterpriseExactMatchPhoneNumDigits").to_string();
        let search_empty = match pw.long("PatientSelectSearchWithEmptyParams") {
            1 => Some(true),
            0 => None,
            _ => Some(false),
        };
        w.ent = EnterpriseGeneral {
            dbm_disable_optimize: opt("DatabaseMaintenanceDisableOptimize"),
            dbm_skip_check_table: opt("DatabaseMaintenanceSkipCheckTable"),
            update_streamline: pw.has("UpdateStreamLinePassword").then(|| pw.raw("UpdateStreamLinePassword") == "abracadabra"),
            update_alter_large: pw.has("UpdateAlterLargeTablesDirectly").then(|| pw.raw("UpdateAlterLargeTablesDirectly") == "1"),
            clinics: pw.clinics,
            passwords_strong: b("PasswordsMustBeStrong"),
            passwords_special: b("PasswordsStrongIncludeSpecial"),
            passwords_weak_change: b("PasswordsWeakChangeToStrong"),
            lock_includes_admin: b("SecurityLockIncludesAdmin"),
            log_off_minutes: pw.long("SecurityLogOffAfterMinutes").to_string(),
            user_name_manual: b("UserNameManualEntry"),
            lock_date: super::super::format::short_date_raw(lock_date),
            lock_days: pw.long("SecurityLockDays").to_string(),
            min_chars,
            pause_ms: pause,
            search_empty,
            exact_digits: digits,
            exact_phone: b("EnterpriseExactMatchPhone"),
            email_autocomplete: b("EnableEmailAddressAutoComplete"),
            commlog_omit_defaults: b("EnterpriseCommlogOmitDefaults"),
            db_globals_dont_set: b("DatabaseGlobalVariablesDontSet"),
            process_sigs: NumBox::new(1, 1000000, false),
            signal_inactive: NumBox::new(1, 1000000, false),
            phone_table_synced: false,
        };
        // Account
        let interval = pw.long("ClaimReportReceiveInterval");
        let mut a = EnterpriseAccount {
            aging_payplan_payments: opt("AgingReportShowAgePatPayplanPayments"),
            aging_on_batch: b("AgingCalculateOnBatchClaimReceipt"),
            trans_since_zero: b("BillingShowTransSinceBalZero"),
            reports_by_service: b("ClaimReportReceivedByService"),
            rigorous_accounting: super::sel(pw.long("RigorousAccounting"), 3),
            rigorous_adjustments: super::sel(pw.long("RigorousAdjustments"), 3),
            hide_splits: b("PaymentWindowDefaultHideSplits"),
            batch_max: NumBox::new(0, 255, true),
            ..Default::default()
        };
        if interval == 0 {
            // Checking "at a set time" runs the interval radio's handler: the interval clears and greys.
            a.at_interval = false;
            a.interval_enabled = false;
            let t = pin_date_t(pw.raw("ClaimReportReceiveTime")).unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap());
            a.receive_time = TimeBox::new(super::super::format::short_time(t), true);
        } else {
            // The interval radio is already checked in the designer: no handler, the time box stays greyed and blank.
            a.at_interval = true;
            a.interval_enabled = true;
            a.interval = interval.to_string();
            a.receive_time = TimeBox::new(String::new(), false);
        }
        w.ent_acct = a;
        w.ent_appts = EnterpriseAppts {
            appt_list: b("EnterpriseApptList"),
            none_view_disabled: b("EnterpriseNoneApptViewDefaultDisabled"),
            hyg_uses_pri_prov_fee: b("EnterpriseHygProcUsePriProvFee"),
            changed: false,
        };
        w.ent_fam = EnterpriseFamily {
            snapshot_enabled: opt("ClaimSnapshotEnabled"),
            fee_sched_groups: b("ShowFeeSchedGroups"),
            snapshot_visible: pw.sync_raw("ClaimSnapshotTriggerType") != "ClaimCreate",
            ..Default::default()
        };
        w.ent_manage = EnterpriseManage {
            era_refresh_on_load: b("EraRefreshOnLoad"),
            era_strict_matching: b("EraStrictClaimMatching"),
            era_status_clinic: b("EraShowStatusAndClinic"),
            manual_refresh_task_lists: b("EnterpriseManualRefreshMainTaskLists"),
        };
        let uri = pw.raw("ReportingServerURI").to_string();
        w.ent_reports = EnterpriseReports {
            use_server: !pw.raw("ReportingServerCompName").is_empty() || !uri.is_empty(),
            // The designer checks the direct radio; nothing on opening changes it.
            direct: true,
            database: pw.raw("ReportingServerDbName").into(),
            user: pw.raw("ReportingServerMySqlUser").into(),
            ..Default::default()
        };
        Ok(())
    }

    /// The Sync button by "Store patient phone numbers in a separate table", and that box checked for the first time
    /// after its question: the whole phone number table rebuilt.
    pub fn prefs_ent_sync_phones(&mut self, w: &mut PrefsWindow) -> Result<()> {
        self.prefs_sync_phone_numbers(w)?;
        w.ent.phone_table_synced = true;
        Ok(())
    }
}

/// The enterprise boxes that show shared preferences, refilled from them (FillSynced).
pub(super) fn fill_synced(w: &mut PrefsWindow) {
    let int = |w: &PrefsWindow, n: &str| super::conv_int(w.sync_raw(n)).unwrap_or(0);
    let v = int(w, "SignalInactiveMinutes");
    w.ent.signal_inactive.set(v);
    let v = int(w, "ProcessSigsIntervalInSecs");
    w.ent.process_sigs.set(v);
    w.ent_acct.aging_time = pin_date_t(w.sync_raw("AgingServiceTimeDue")).map(super::super::format::short_time).unwrap_or_else(|| "12:00 AM".into());
    w.ent_acct.claim_prefix = w.sync_raw("ClaimIdPrefix").to_string();
    let v = int(w, "BillingElectBatchMax");
    w.ent_acct.batch_max.set(v);
    w.ent_fam.snapshot_time = pin_date_t(w.sync_raw("ClaimSnapshotRunTime")).map(super::super::format::short_time).unwrap_or_else(|| "12:00 AM".into());
    w.ent_reports.server = w.sync_raw("ReportingServerCompName").to_string();
    w.ent_reports.uri = w.sync_raw("ReportingServerURI").to_string();
}

pub const SIGNALS_INVALID: &str = "Please fix the following errors:\r\nSignal interval must be a valid number or blank.\r\n";
pub const INACTIVE_INVALID: &str = "Please fix the following errors:\r\nDisable signal interval must be a valid number or blank.\r\n";

/// Leaving the signal interval box on Enterprise - General.
pub fn ent_process_sigs_validating(w: &mut PrefsWindow) -> Option<&'static str> {
    w.ent.process_sigs.dirty = false;
    if !w.ent.process_sigs.is_valid() {
        return Some(SIGNALS_INVALID);
    }
    let v = w.ent.process_sigs.value();
    w.synced.insert("ProcessSigsIntervalInSecs".into(), v.to_string());
    super::fill_synced3(w);
    None
}

pub fn ent_signal_inactive_validating(w: &mut PrefsWindow) -> Option<&'static str> {
    w.ent.signal_inactive.dirty = false;
    if !w.ent.signal_inactive.is_valid() {
        return Some(INACTIVE_INVALID);
    }
    let v = w.ent.signal_inactive.value();
    w.synced.insert("SignalInactiveMinutes".into(), v.to_string());
    super::fill_synced3(w);
    None
}

/// A shared check box on an enterprise page clicked.
pub fn ent_sync_clicked(w: &mut PrefsWindow, name: &str, on: bool) {
    w.set_sync_bool(name, on);
    super::fill_synced3(w);
}

/// "Store patient phone numbers in a separate table" clicked: true when the sync question comes first (checked now
/// and not synced yet). The box's value goes to the shared preference afterwards (`ent_phone_table_set`).
pub fn ent_phone_table_needs_sync(w: &PrefsWindow, on: bool) -> bool {
    !w.ent.phone_table_synced && !pin_bool(w.sync_raw("PatientPhoneUsePhonenumberTable")) && on
}

pub fn ent_phone_table_set(w: &mut PrefsWindow, on: bool) {
    ent_sync_clicked(w, "PatientPhoneUsePhonenumberTable", on);
}

/// The receive-reports radios (radioInterval_CheckedChanged).
pub fn ent_interval_changed(a: &mut EnterpriseAccount, at_interval: bool) {
    a.at_interval = at_interval;
    if at_interval {
        a.interval_enabled = true;
        a.receive_time.text.clear();
        a.receive_time.enabled = false;
        a.receive_time.error = false;
    } else {
        a.interval_enabled = false;
        a.interval.clear();
        a.receive_time.enabled = true;
    }
}

/// The enterprise claim prefix box left.
pub fn ent_claim_prefix_validating(w: &mut PrefsWindow) {
    let v = w.ent_acct.claim_prefix.clone();
    w.synced.insert("ClaimIdPrefix".into(), v);
    super::fill_synced3(w);
}

/// The Patients Payments Use list changed on Enterprise Account.
pub fn ent_pay_clinic_changed(w: &mut PrefsWindow, index: i64) {
    w.synced.insert("PaymentClinicSetting".into(), index.to_string());
    super::fill_synced3(w);
}

/// The Pay Plan charge logic list changed on Enterprise Account: the enum value (1-based) goes to the preference.
pub fn ent_pay_plans_version_changed(w: &mut PrefsWindow, index: i64) {
    w.synced.insert("PayPlansVersion".into(), (index + 1).to_string());
    super::fill_synced3(w);
}

/// The enterprise snapshot run time box left (DateTime.TryParse, then the time on 1881-01-01).
pub fn ent_snapshot_validating(w: &mut PrefsWindow) -> Option<&'static str> {
    w.ent_fam.snapshot_dirty = false;
    match super::parse_time_text(&w.ent_fam.snapshot_time, w.today) {
        Some(t) => {
            let d = chrono::NaiveDate::from_ymd_opt(1881, 1, 1).unwrap().and_time(t.time());
            w.synced.insert("ClaimSnapshotRunTime".into(), super::pout_date_t(d));
            super::fill_synced3(w);
            None
        }
        None => Some("Service Snapshot Run Time must be a valid time value."),
    }
}

/// The enterprise snapshot trigger picked (stored by name).
pub fn ent_snapshot_trigger_changed(w: &mut PrefsWindow, index: usize) {
    if let Some(t) = super::family::SNAPSHOT_TRIGGERS.get(index) {
        w.synced.insert("ClaimSnapshotTriggerType".into(), t.0.into());
        super::fill_synced3(w);
    }
}

/// The reporting server boxes left.
pub fn ent_reporting_server_validating(w: &mut PrefsWindow) {
    let v = w.ent_reports.server.clone();
    w.synced.insert("ReportingServerCompName".into(), v);
    super::fill_synced3(w);
}

pub fn ent_reporting_uri_validating(w: &mut PrefsWindow) {
    let v = w.ent_reports.uri.clone();
    w.synced.insert("ReportingServerURI".into(), v);
    super::fill_synced3(w);
}

/// SaveEnterpriseGeneral.
pub(super) fn save_general(sv: &mut Saver, e: &EnterpriseGeneral) -> Result<bool> {
    let mut err = String::new();
    if !e.log_off_minutes.is_empty() && !matches!(super::conv_int(&e.log_off_minutes), Some(v) if v >= 0) {
        err += "Log off after minutes is invalid. Must be a positive number.\r\n";
    }
    if !e.process_sigs.is_valid() {
        err += "Signal interval must be a valid number or blank.\r\n";
    }
    if !e.signal_inactive.is_valid() {
        err += "Disable signal interval must be a valid number or blank.\r\n";
    }
    if !e.min_chars.is_valid() {
        err += "The patient select number of characters before filling the grid must be a valid number.\r\n";
    }
    if !e.pause_ms.is_valid() {
        err += "The patient select number of milliseconds to wait before filling the grid must be a valid number.\r\n";
    }
    if !e.exact_digits.is_valid() {
        err += "The number of phone digits for exact match searching must be between 1 and 25.\r\n";
    }
    if !err.is_empty() {
        return super::stop(&format!("Please fix the following errors:\r\n{err}"));
    }
    let int = |t: &str| super::conv_int(t).unwrap_or(0) as i64;
    let mut c = false;
    c |= sv.bool("PasswordsMustBeStrong", e.passwords_strong)?;
    c |= sv.bool("PasswordsStrongIncludeSpecial", e.passwords_special)?;
    c |= sv.bool("PasswordsWeakChangeToStrong", e.passwords_weak_change)?;
    c |= sv.bool("SecurityLockIncludesAdmin", e.lock_includes_admin)?;
    c |= sv.long("SecurityLogOffAfterMinutes", if e.log_off_minutes.is_empty() { 0 } else { int(&e.log_off_minutes) })?;
    c |= sv.bool("UserNameManualEntry", e.user_name_manual)?;
    c |= sv.long("PatientSelectSearchMinChars", int(&e.min_chars.text))?;
    c |= sv.long("PatientSelectSearchPauseMs", int(&e.pause_ms.text))?;
    if let Some(on) = e.search_empty {
        c |= sv.long("PatientSelectSearchWithEmptyParams", if on { 1 } else { 2 })?;
    }
    c |= sv.long("EnterpriseExactMatchPhoneNumDigits", int(&e.exact_digits.text))?;
    c |= sv.bool("EnterpriseExactMatchPhone", e.exact_phone)?;
    c |= sv.bool("EnableEmailAddressAutoComplete", e.email_autocomplete)?;
    c |= sv.bool("EnterpriseCommlogOmitDefaults", e.commlog_omit_defaults)?;
    c |= sv.bool("DatabaseGlobalVariablesDontSet", e.db_globals_dont_set)?;
    Ok(c)
}

/// SaveEnterpriseAccount, with its log entries for the allocation lists.
pub(super) fn save_account(sv: &mut Saver, a: &EnterpriseAccount, today: chrono::NaiveDate) -> Result<bool> {
    let mut err = String::new();
    let interval = super::conv_int(&a.interval).unwrap_or(0);
    if a.interval_enabled && !(5..=60).contains(&interval) {
        err += "Report check interval must be between 5 and 60 inclusive.\r\n";
    }
    if !a.at_interval && (a.receive_time.text.is_empty() || !a.receive_time.is_valid()) {
        err += "Please enter a time to receive reports.";
    }
    if !a.batch_max.is_valid() {
        err += "The maximum number of statements per batch must be a valid number or blank.\r\n";
    }
    if !err.is_empty() {
        return super::stop(&format!("Please fix the following errors:\r\n{err}"));
    }
    let mut c = false;
    c |= sv.bool("AgingCalculateOnBatchClaimReceipt", a.aging_on_batch)?;
    c |= sv.bool("BillingShowTransSinceBalZero", a.trans_since_zero)?;
    c |= sv.bool("ClaimReportReceivedByService", a.reports_by_service)?;
    // PIn.DateT of the box: a time alone is on today's date.
    c |= sv.date_t("ClaimReportReceiveTime", a.receive_time.pin(today))?;
    // PIn.Int: blank is 0 (an unreadable interval already stopped the save).
    c |= sv.long("ClaimReportReceiveInterval", if a.interval.is_empty() { 0 } else { interval as i64 })?;
    let old = pin_long(&sv.cur("RigorousAccounting"));
    if sv.long("RigorousAccounting", a.rigorous_accounting)? {
        c = true;
        let text = format!("Rigorous accounting changed from {} to {}.", desc(&RIGOROUS_ACCOUNTING, old), desc(&RIGOROUS_ACCOUNTING, a.rigorous_accounting));
        let user = sv.s.user.clone();
        security_log::write(&mut sv.s.db, &user, EnumPermType::Setup, 0, &text, 0)?;
    }
    let old = pin_long(&sv.cur("RigorousAdjustments"));
    if sv.long("RigorousAdjustments", a.rigorous_adjustments)? {
        c = true;
        let text = format!("Rigorous adjustments changed from {} to {}.", desc(&RIGOROUS_ADJUSTMENTS, old), desc(&RIGOROUS_ADJUSTMENTS, a.rigorous_adjustments));
        let user = sv.s.user.clone();
        security_log::write(&mut sv.s.db, &user, EnumPermType::Setup, 0, &text, 0)?;
    }
    c |= sv.bool("PaymentWindowDefaultHideSplits", a.hide_splits)?;
    Ok(c)
}

/// GetDescription of an enum value: its name, or the number for a value the enum doesn't have.
fn desc(names: &[&str], v: i64) -> String {
    usize::try_from(v).ok().and_then(|i| names.get(i)).map(|s| s.to_string()).unwrap_or_else(|| v.to_string())
}

/// SaveEnterpriseAppts: the Views signal when the "none" view preference changed.
pub(super) fn save_appts(sv: &mut Saver, a: &mut EnterpriseAppts) -> Result<bool> {
    let mut views = false;
    a.changed |= sv.bool("EnterpriseApptList", a.appt_list)?;
    if sv.bool("EnterpriseNoneApptViewDefaultDisabled", a.none_view_disabled)? {
        a.changed = true;
        views = true;
    }
    a.changed |= sv.bool("EnterpriseHygProcUsePriProvFee", a.hyg_uses_pri_prov_fee)?;
    if a.changed && views {
        sv.s.prefs_signal_type(InvalidType::Views)?;
    }
    Ok(a.changed)
}

/// SaveEnterpriseFamily.
pub(super) fn save_family(sv: &mut Saver, f: &EnterpriseFamily, today: chrono::NaiveDate) -> Result<bool> {
    if super::parse_time_text(&f.snapshot_time, today).is_none() {
        return super::stop("Please fix the following errors:\r\nService Snapshot Run Time must be a valid time value.\r\n");
    }
    sv.bool("ShowFeeSchedGroups", f.fee_sched_groups)
}

/// SaveEnterpriseManage.
pub(super) fn save_manage(sv: &mut Saver, m: &EnterpriseManage) -> Result<bool> {
    let mut c = false;
    c |= sv.bool("EraRefreshOnLoad", m.era_refresh_on_load)?;
    c |= sv.bool("EraStrictClaimMatching", m.era_strict_matching)?;
    c |= sv.bool("EraShowStatusAndClinic", m.era_status_clinic)?;
    c |= sv.bool("EnterpriseManualRefreshMainTaskLists", m.manual_refresh_task_lists)?;
    Ok(c)
}

/// SaveEnterpriseReports. The password is kept as stored (its encryption is not built here). When anything changed in
/// this window: the ConnectionStoreClear signal and two Setup log entries.
pub(super) fn save_reports(sv: &mut Saver, r: &mut EnterpriseReports) -> Result<bool> {
    let old = |sv: &Saver, n: &str| sv.cur(n);
    let (o_server, o_db, o_user, o_uri) = (old(sv, "ReportingServerCompName"), old(sv, "ReportingServerDbName"), old(sv, "ReportingServerMySqlUser"), old(sv, "ReportingServerURI"));
    let hash = sv.cur("ReportingServerMySqlPassHash");
    let vals: [(&str, String); 5] = if !r.use_server {
        Default::default()
    } else if r.direct {
        [("", r.server.clone()), ("", r.database.clone()), ("", r.user.clone()), ("", hash), ("", String::new())]
    } else {
        [("", String::new()), ("", String::new()), ("", String::new()), ("", String::new()), ("", r.uri.clone())]
    };
    let names = ["ReportingServerCompName", "ReportingServerDbName", "ReportingServerMySqlUser", "ReportingServerMySqlPassHash", "ReportingServerURI"];
    for (n, (_, v)) in names.iter().zip(vals.iter()) {
        r.changed |= sv.string(n, v)?;
    }
    if r.changed {
        let mut log = String::new();
        if r.direct {
            for (label, n, o) in [("Server Name", names[0], &o_server), ("Database", names[1], &o_db), ("MySQL User", names[2], &o_user)] {
                let now = sv.cur(n);
                if *o != now {
                    log += &format!("{label} changed from {o} to {now}\n");
                }
            }
        } else {
            let now = sv.cur(names[4]);
            if o_uri != now {
                log += &format!("URI changed from {o_uri} to {now}");
            }
        }
        sv.s.prefs_signal_type(InvalidType::ConnectionStoreClear)?;
        let user = sv.s.user.clone();
        security_log::write(&mut sv.s.db, &user, EnumPermType::Setup, 0, &log, 0)?;
        security_log::write(&mut sv.s.db, &user, EnumPermType::Setup, 0, "Report settings have been changed.", 0)?;
    }
    Ok(r.changed)
}
