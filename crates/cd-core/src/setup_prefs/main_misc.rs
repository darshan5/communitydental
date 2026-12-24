//! Main Window - General and Miscellaneous (UserControlMainWindow, UserControlMainWindowMisc).
use super::{sel, stop, valid_num, PrefsWindow, SaveQuestion, Saver};
use crate::{fail, Result, Session};
use cd_model::*;

pub const SHOW_ID: [&str; 4] = ["None", "PatNum", "ChartNumber", "Birthdate"];
/// ClinicTrackLast's values (stored in English).
pub const TRACK_CLINIC: [&str; 3] = ["None", "Workstation", "User"];

/// The Main Window - General page.
#[derive(Clone, Debug, Default)]
pub struct MainWindowGeneral {
    pub title: String,
    pub show_id: i64,
    pub show_specialty: bool,
    pub show_site: bool,
    pub clinic_abbr: bool,
    pub clinics: bool,
    /// "Refresh while typing" (PatientSelectUsesSearchButton reversed).
    pub refresh: bool,
    pub pref_fname: bool,
    pub show_get_all: bool,
    /// PatientSelectFilterRestrictedClinics (shared; shown with clinics).
    pub filter_restricted: bool,
    pub show_inactive: bool,
    /// EnterpriseAllowRefreshWhileTyping (shared).
    pub allow_refresh_typing: bool,
    pub popup_days: String,
    pub popup_time: String,
}

/// A ValidNum box: its text and its range.
#[derive(Clone, Debug, Default)]
pub struct NumBox {
    pub text: String,
    pub min: i32,
    pub max: i32,
    pub show_zero: bool,
    /// Typed in since its Validating event last ran (the signal boxes copy their value to the shared preference then).
    pub dirty: bool,
}

impl NumBox {
    pub(crate) fn new(min: i32, max: i32, show_zero: bool) -> Self {
        NumBox { min, max, show_zero, ..Default::default() }
    }

    pub fn is_valid(&self) -> bool {
        valid_num(&self.text, self.min, self.max, self.show_zero)
    }

    /// Value set: zero shows blank when zero isn't shown.
    pub(crate) fn set(&mut self, v: i32) {
        self.text = if v == 0 && !self.show_zero { String::new() } else { v.to_string() };
    }

    /// The error mark's text (blank when valid).
    pub fn error(&self) -> String {
        if self.is_valid() {
            return String::new();
        }
        match super::conv_int(&self.text) {
            None => "Must be a number. No letters or symbols allowed".into(),
            Some(v) if v > self.max => format!("Number must be less than or equal to {}", self.max),
            Some(_) => format!("Number must be greater than or equal to {}", self.min),
        }
    }

    /// Value (a valid box): blank is zero.
    pub(crate) fn value(&self) -> i32 {
        super::conv_int(&self.text).unwrap_or(0)
    }
}

/// The Miscellaneous page.
#[derive(Clone, Debug, Default)]
pub struct MainWindowMisc {
    /// ProcessSigsIntervalInSecs (shared, copied when the box is left).
    pub process_sigs: NumBox,
    /// SignalInactiveMinutes (shared, copied when the box is left).
    pub signal_inactive: NumBox,
    pub alert_interval: NumBox,
    pub inactive_alert: NumBox,
    pub language_region: String,
    pub ime: bool,
    pub sync_code: String,
    pub num_decimals: String,
    pub web_service_server: String,
    pub cloud_sessions: NumBox,
    pub track_clinic: i64,
    pub clinics: bool,
    pub submit_exceptions: bool,
    pub audit_entries: NumBox,
    pub audit_reporting_server: bool,
    /// Shown only when a reporting server is named (saved only then).
    pub audit_reporting_visible: bool,
    pub backup_indexes_disabled: bool,
}

/// CultureInfo(name).DisplayName in en-US, for the language and region box.
pub fn culture_display_name(name: &str) -> String {
    let known = [
        ("en-US", "English (United States)"),
        ("en-CA", "English (Canada)"),
        ("en-GB", "English (United Kingdom)"),
        ("en-AU", "English (Australia)"),
        ("en-NZ", "English (New Zealand)"),
        ("en-IE", "English (Ireland)"),
        ("en-IN", "English (India)"),
        ("en-ZA", "English (South Africa)"),
        ("fr-CA", "French (Canada)"),
        ("fr-FR", "French (France)"),
        ("es-US", "Spanish (United States)"),
        ("es-MX", "Spanish (Mexico)"),
        ("es-ES", "Spanish (Spain, International Sort)"),
        ("de-DE", "German (Germany)"),
        ("da-DK", "Danish (Denmark)"),
        ("nl-NL", "Dutch (Netherlands)"),
        ("pt-BR", "Portuguese (Brazil)"),
    ];
    known.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_string()).unwrap_or_else(|| name.to_string())
}

/// TimeSpan.Parse (invariant) of a stored popup timespan: "d", "h:mm", "h:mm:ss", "d.h:mm" or "d.h:mm:ss".
fn parse_timespan(s: &str) -> Option<(i64, i64, i64, i64)> {
    let t = s.trim();
    let (days, rest) = match t.split_once('.') {
        Some((d, r)) if r.contains(':') => (d.parse().ok()?, r),
        _ if !t.contains(':') => return Some((t.parse().ok()?, 0, 0, 0)),
        _ => (0, t),
    };
    let p: Vec<&str> = rest.split(':').collect();
    let num = |x: &str| x.parse::<i64>().ok();
    let (h, m, sec) = match p.as_slice() {
        [h, m] => (num(h)?, num(m)?, 0),
        [h, m, s] => (num(h)?, num(m)?, num(s)?),
        _ => return None,
    };
    (h < 24 && m < 60 && sec < 60).then_some((days, h, m, sec))
}

/// TimeSpan.ParseExact(days + "." + time, "%d\.hh\:mm\:ss"): the total seconds, or None.
pub fn parse_popup_span(days: &str, time: &str) -> Option<i64> {
    let days = if days.trim().is_empty() { "0" } else { days };
    let time = if time.trim().is_empty() { "00:00:00" } else { time };
    if days.is_empty() || days.len() > 8 || !days.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let d: i64 = days.parse().ok()?;
    let p: Vec<&str> = time.split(':').collect();
    let [h, m, s] = p.as_slice() else { return None };
    let two = |x: &str, max: i64| (x.len() == 2 && x.chars().all(|c| c.is_ascii_digit())).then(|| x.parse::<i64>().ok()).flatten().filter(|v| *v <= max);
    let (h, m, s) = (two(h, 23)?, two(m, 59)?, two(s, 59)?);
    (d <= 10_675_199).then_some(((d * 24 + h) * 60 + m) * 60 + s)
}

/// TimeSpan.ToString("c"): [d.]hh:mm:ss.
pub fn timespan_c(total: i64) -> String {
    let (d, rem) = (total / 86400, total % 86400);
    let hms = format!("{:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60);
    if d > 0 { format!("{d}.{hms}") } else { hms }
}

impl Session {
    pub(super) fn prefs_fill_main_misc(&mut self, w: &mut PrefsWindow) -> Result<()> {
        let pw = w.clone();
        let b = |n: &str| pw.bool(n);
        let (mut days, mut time) = (String::new(), String::new());
        if !pw.raw("PopupsDisableTimeSpan").is_empty() {
            if let Some((d, h, m, s)) = parse_timespan(pw.raw("PopupsDisableTimeSpan")) {
                days = d.to_string();
                time = format!("{h:02}:{m:02}:{s:02}");
            }
        }
        w.main_win = MainWindowGeneral {
            title: pw.raw("MainWindowTitle").into(),
            show_id: sel(pw.long("ShowIDinTitleBar"), SHOW_ID.len()),
            show_specialty: b("TitleBarShowSpecialty"),
            show_site: b("TitleBarShowSite"),
            clinic_abbr: b("TitleBarClinicUseAbbr"),
            clinics: pw.clinics,
            refresh: !b("PatientSelectUsesSearchButton"),
            pref_fname: b("PatientSelectUseFNameForPreferred"),
            show_get_all: b("PatientSelectWindowShowGetAll"),
            filter_restricted: pw.clinics && pw.sync_bool("PatientSelectFilterRestrictedClinics"),
            show_inactive: b("PatientSelectShowInactive"),
            allow_refresh_typing: pw.sync_bool("EnterpriseAllowRefreshWhileTyping"),
            popup_days: days,
            popup_time: time,
        };
        let num_text = |name: &str| if pw.long(name) == 0 { String::new() } else { pw.raw(name).to_string() };
        let mut m = MainWindowMisc {
            process_sigs: NumBox::new(1, 1_000_000, false),
            signal_inactive: NumBox::new(0, 1_000_000, false),
            alert_interval: NumBox { text: num_text("AlertCheckFrequencySeconds"), ..NumBox::new(1, 1_000_000, false) },
            inactive_alert: NumBox { text: num_text("AlertInactiveMinutes"), ..NumBox::new(1, 1_000_000, false) },
            language_region: if pw.raw("LanguageAndRegion").is_empty() { "None".into() } else { culture_display_name(pw.raw("LanguageAndRegion")) },
            ime: b("ImeCompositionCompatibility"),
            sync_code: pw.raw("CentralManagerSyncCode").into(),
            num_decimals: "2".into(),
            web_service_server: pw.raw("WebServiceServerName").into(),
            cloud_sessions: NumBox { text: pw.raw("CloudAlertWithinLimit").into(), ..NumBox::new(0, 255, false) },
            track_clinic: TRACK_CLINIC.iter().position(|t| *t == pw.raw("ClinicTrackLast")).unwrap_or(0) as i64,
            clinics: pw.clinics,
            submit_exceptions: b("SendUnhandledExceptionsToHQ"),
            audit_entries: NumBox { text: pw.raw("AuditTrailEntriesDisplayed").into(), ..NumBox::new(1, 10000, true) },
            audit_reporting_server: b("AuditTrailUseReportingServer"),
            audit_reporting_visible: false,
            backup_indexes_disabled: b("BackupIndexesDisabled"),
        };
        // FillSynced
        m.signal_inactive.set(pw.sync_raw("SignalInactiveMinutes").trim().parse().unwrap_or(0));
        m.process_sigs.set(pw.sync_raw("ProcessSigsIntervalInSecs").trim().parse().unwrap_or(0));
        m.audit_reporting_visible = !(pw.sync_raw("ReportingServerCompName").is_empty() && pw.sync_raw("ReportingServerURI").is_empty());
        w.misc = m;
        Ok(())
    }
}

/// The restricted clinics box clicked.
pub fn filter_restricted_clicked(w: &mut PrefsWindow, on: bool) {
    w.main_win.filter_restricted = on;
    w.set_sync_bool("PatientSelectFilterRestrictedClinics", on);
}

/// The refresh-while-typing box clicked.
pub fn allow_refresh_typing_clicked(w: &mut PrefsWindow, on: bool) {
    w.main_win.allow_refresh_typing = on;
    w.set_sync_bool("EnterpriseAllowRefreshWhileTyping", on);
}

/// Leaving the signal interval box (textProcessSigsIntervalInSecs_Validating): the value becomes the shared preference,
/// or 24.3's message.
pub fn process_sigs_validating(w: &mut PrefsWindow) -> Option<&'static str> {
    w.misc.process_sigs.dirty = false;
    if !w.misc.process_sigs.is_valid() {
        return Some("Please fix the following errors:\r\nSignal interval must be a valid number or blank.\r\n");
    }
    let v = w.misc.process_sigs.value();
    w.synced.insert("ProcessSigsIntervalInSecs".into(), v.to_string());
    None
}

/// Leaving the inactivity box (textSignalInactiveMinutes_Validating).
pub fn signal_inactive_validating(w: &mut PrefsWindow) -> Option<&'static str> {
    w.misc.signal_inactive.dirty = false;
    if !w.misc.signal_inactive.is_valid() {
        return Some("Please fix the following errors:\r\nDisable signal interval must be a valid number or blank.\r\n");
    }
    let v = w.misc.signal_inactive.value();
    w.synced.insert("SignalInactiveMinutes".into(), v.to_string());
    None
}

pub const NO_SIGNALS_QUESTION: &str = "Disabling the process signal interval prevents the use of kiosks.\r\nThis should not be done if there are multiple workstations in the office.\r\nProceed?";
pub const SIGNAL_TIMES_QUESTION: &str = "The inactive signal time is less than or equal to the signal refresh time.\r\nThis could inadvertently cause signals to not correctly refresh.  Continue?";

/// SaveMainWindow.
pub(super) fn save_main_window(sv: &mut Saver, m: &MainWindowGeneral) -> Result<bool> {
    let Some(span) = parse_popup_span(&m.popup_days, &m.popup_time) else {
        return stop("Popups Disable Timespan is invalid.");
    };
    let mut c = false;
    c |= sv.string("MainWindowTitle", &m.title)?;
    c |= sv.long("ShowIDinTitleBar", m.show_id)?;
    c |= sv.bool("TitleBarShowSpecialty", m.show_specialty)?;
    c |= sv.bool("TitleBarShowSite", m.show_site)?;
    c |= sv.bool("TitleBarClinicUseAbbr", m.clinic_abbr)?;
    c |= sv.bool("PatientSelectUsesSearchButton", !m.refresh)?;
    c |= sv.bool("PatientSelectUseFNameForPreferred", m.pref_fname)?;
    c |= sv.bool("PatientSelectShowInactive", m.show_inactive)?;
    c |= sv.bool("PatientSelectWindowShowGetAll", m.show_get_all)?;
    c |= sv.string("PopupsDisableTimeSpan", &if span == 0 { String::new() } else { timespan_c(span) })?;
    Ok(c)
}

/// SaveMainWindowMisc. Its two questions stop the save until answered; No on the first puts the saved interval back
/// in the box.
pub(super) fn save_misc(sv: &mut Saver, w: &mut PrefsWindow) -> Result<bool> {
    let m = &w.misc;
    if [&m.process_sigs, &m.signal_inactive, &m.alert_interval, &m.inactive_alert, &m.cloud_sessions, &m.audit_entries].iter().any(|b| !b.is_valid()) {
        return stop("Please fix data entry errors first.");
    }
    let saved_sigs = super::pin_long(&sv.cur("ProcessSigsIntervalInSecs"));
    if m.process_sigs.text.trim().is_empty() && saved_sigs != 0 {
        match w.answers.misc_no_signals {
            None => {
                w.question = Some(SaveQuestion::MiscNoSignals);
                return fail("");
            }
            Some(false) => {
                w.answers.misc_no_signals = None;
                w.misc.process_sigs.text = saved_sigs.to_string();
                return fail("");
            }
            Some(true) => {}
        }
    }
    let m = &w.misc;
    let (sigs, inactive) = (super::pin_long(&m.process_sigs.text), super::pin_long(&m.signal_inactive.text));
    if sigs >= 5 + inactive * 60 && inactive != 0 {
        match w.answers.misc_signal_times {
            None => {
                w.question = Some(SaveQuestion::MiscSignalTimes);
                return fail("");
            }
            Some(false) => {
                w.answers.misc_signal_times = None;
                return fail("");
            }
            Some(true) => {}
        }
    }
    let m = w.misc.clone();
    let track = TRACK_CLINIC[usize::try_from(m.track_clinic).unwrap_or(0).min(2)];
    let mut c = false;
    c |= sv.long("AlertCheckFrequencySeconds", super::pin_long(&m.alert_interval.text))?;
    c |= sv.long("AlertInactiveMinutes", super::pin_long(&m.inactive_alert.text))?;
    c |= sv.bool("ImeCompositionCompatibility", m.ime)?;
    c |= sv.string("CentralManagerSyncCode", &m.sync_code)?;
    c |= sv.string("WebServiceServerName", &m.web_service_server)?;
    c |= sv.long("CloudAlertWithinLimit", super::pin_long(&m.cloud_sessions.text))?;
    c |= sv.string("ClinicTrackLast", track)?;
    c |= sv.bool("SendUnhandledExceptionsToHQ", m.submit_exceptions)?;
    c |= sv.string("AuditTrailEntriesDisplayed", &m.audit_entries.text)?;
    c |= sv.bool("BackupIndexesDisabled", m.backup_indexes_disabled)?;
    if m.audit_reporting_visible {
        c |= sv.bool("AuditTrailUseReportingServer", m.audit_reporting_server)?;
    }
    if c {
        // DataValid.SetInvalid(Prefs, Computers) at once (the workstation's own settings are written back unchanged in
        // 24.3; nothing to write here).
        sv.s.prefs_signal_type(InvalidType::Prefs)?;
        sv.s.prefs_signal_type(InvalidType::Computers)?;
    }
    Ok(c)
}
