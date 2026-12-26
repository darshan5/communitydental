//! Setup > Preferences (FormPreferences): the module preference pages. Each page is filled from the preferences when the
//! window opens and saved in 24.3's order when Save is clicked: a page that fails its checks stops the save with its
//! message, leaving the pages before it saved, as 24.3 does. Preferences are written only when they change, in 24.3's
//! formats (Prefs.UpdateBool / UpdateLong / UpdateString / UpdateDouble). Closing the window (Save or Cancel) sends the
//! Prefs signal when anything was written and makes the "Preferences" Setup entry.
//!
//! Every page of 24.3's tree is built. The Enterprise pages show only when ShowFeatureEnterprise is on, but are filled
//! and saved either way, as in 24.3.
use crate::{fail, security_log, Result, Session};
use chrono::{NaiveDate, NaiveDateTime};
use cd_model::*;
use std::collections::HashMap;

pub mod account;
pub mod account2;
pub mod replacements;
pub mod tp_chart;
pub mod appts;
pub mod family;
pub mod main_misc;
pub mod imaging_manage;
pub mod enterprise;

pub use account::AccountGeneral;
pub use account2::{AccountAdjustments, AccountClaimReceive, AccountClaimSend, AccountPayments, AccountRecRep};
pub use appts::{ApptAppearance, ApptGeneral};
pub use tp_chart::{ChartGeneral, ChartProcedures, TreatPlanFreqLimit, TreatPlanGeneral};
pub use family::{FamilyGeneral, FamilyInsurance};
pub use main_misc::{MainWindowGeneral, MainWindowMisc};
pub use imaging_manage::{Experimental, ImagingGeneral, ManageBilling, ManageGeneral, Ortho, ServerConnections};
pub use enterprise::{EnterpriseAccount, EnterpriseAppts, EnterpriseFamily, EnterpriseGeneral, EnterpriseManage, EnterpriseReports};

/// The pages of 24.3's tree, in order, with whether this program has them yet. Children are indented.
pub const PAGES: &[(&str, bool, bool)] = &[
    ("Main Window - General", false, true),
    ("Miscellaneous", true, true),
    ("Appointment - General", false, true),
    ("Appearance", true, true),
    ("Family - General", false, true),
    ("Insurance", true, true),
    ("Account - General", false, true),
    ("Adjustments", true, true),
    ("Claim - Send", true, true),
    ("Claim - Receive", true, true),
    ("Payments", true, true),
    ("Recurring and Repeating Charges", true, true),
    ("Treat' Plan - General", false, true),
    ("Frequency Limitations", true, true),
    ("Chart - General", false, true),
    ("Procedures", true, true),
    ("Imaging - General", false, true),
    ("Manage - General", false, true),
    ("Billing Statements", true, true),
    ("Ortho", false, true),
    ("Enterprise - General", false, true),
    ("Account", true, true),
    ("Appts", true, true),
    ("Family", true, true),
    ("Manage", true, true),
    ("Reports", true, true),
    ("Server Connections - General", false, true),
    ("Experimental", false, true),
];

/// The Enterprise pages: in the tree only when ShowFeatureEnterprise is on.
pub const ENTERPRISE_PAGES: &[&str] = &["Enterprise - General", "Account", "Appts", "Family", "Manage", "Reports"];

/// Whether the tree shows a page.
pub fn page_visible(w: &PrefsWindow, name: &str) -> bool {
    w.enterprise || !ENTERPRISE_PAGES.contains(&name)
}

/// A choice in a list: its value and what the list shows.
pub type Choice = (i64, String);

/// The preferences shared by more than one page (PrefValSync), in SaveSyncedPrefs' order: kept as the raw text,
/// written with UpdateString at the end of the save. Those on pages not built yet keep the loaded text, so they're
/// never written.
pub const SYNCED: &[&str] = &[
    "ProcessSigsIntervalInSecs",
    "SignalInactiveMinutes",
    "PatientPhoneUsePhonenumberTable",
    "PatientSelectFilterRestrictedClinics",
    "EnterpriseAllowRefreshWhileTyping",
    "AgingServiceTimeDue",
    "PaymentClinicSetting",
    "PaymentsPromptForPayType",
    "ClaimIdPrefix",
    "PayPlansVersion",
    "BillingElectBatchMax",
    "ApptsRequireProc",
    "ApptSecondaryProviderConsiderOpOnly",
    "ClaimSnapshotRunTime",
    "ClaimSnapshotTriggerType",
    "ShowFeatureSuperfamilies",
    "CloneCreateSuperFamily",
    "ReportingServerCompName",
    "ReportingServerURI",
    "ShowFeaturePatientClone",
];

/// The Preferences window.
#[derive(Clone, Debug, Default)]
pub struct PrefsWindow {
    /// The preferences as 24.3's cache holds them: as loaded, then as written.
    cache: HashMap<String, String>,
    /// The shared preferences' values (raw text), by name.
    pub synced: HashMap<String, String>,
    pub clinics: bool,
    pub main_win: MainWindowGeneral,
    pub misc: MainWindowMisc,
    pub appt: ApptGeneral,
    pub appear: ApptAppearance,
    pub fam: FamilyGeneral,
    pub ins: FamilyInsurance,
    pub acct: AccountGeneral,
    pub adj: AccountAdjustments,
    pub claim_send: AccountClaimSend,
    pub claim_recv: AccountClaimReceive,
    pub pay: AccountPayments,
    pub recrep: AccountRecRep,
    pub tp: TreatPlanGeneral,
    pub freq: TreatPlanFreqLimit,
    pub chart: ChartGeneral,
    pub procs: ChartProcedures,
    pub imaging: ImagingGeneral,
    pub manage: ManageGeneral,
    pub billing: ManageBilling,
    pub ortho: Ortho,
    pub ent: EnterpriseGeneral,
    pub ent_acct: EnterpriseAccount,
    pub ent_appts: EnterpriseAppts,
    pub ent_fam: EnterpriseFamily,
    pub ent_manage: EnterpriseManage,
    pub ent_reports: EnterpriseReports,
    pub servers: ServerConnections,
    pub experimental: Experimental,
    /// ShowFeatureEnterprise: the Enterprise pages are in the tree.
    pub enterprise: bool,
    /// Messages a save showed without stopping (24.3's notices in the middle of the save), for the window to show.
    pub notices: Vec<String>,
    /// The old imaging interface preference changed: 24.3 closes the program after the save.
    pub close_program: bool,
    /// A question a page's save is waiting on (the save stopped with an empty message).
    pub question: Option<SaveQuestion>,
    /// The answers given so far in this save.
    pub answers: SaveAnswers,
    /// Some preference was written (the pages' Changed flags).
    pub changed: bool,
    /// The day the window opened, for times typed without a date.
    pub today: NaiveDate,
}

impl PrefsWindow {
    /// PrefC.GetString: the raw value ("" for a preference the database doesn't have).
    pub fn raw(&self, name: &str) -> &str {
        self.cache.get(name).map(|s| s.as_str()).unwrap_or("")
    }

    /// The database has the preference (Prefs.GetOne doesn't throw).
    pub fn has(&self, name: &str) -> bool {
        self.cache.contains_key(name)
    }

    /// PrefC.GetBool.
    pub fn bool(&self, name: &str) -> bool {
        pin_bool(self.raw(name))
    }

    /// PrefC.GetLong / GetInt.
    pub fn long(&self, name: &str) -> i64 {
        self.raw(name).trim().parse().unwrap_or(0)
    }

    /// A shared preference's current value as a bool (PIn.Bool of the synced text).
    pub fn sync_bool(&self, name: &str) -> bool {
        pin_bool(self.synced.get(name).map(|s| s.as_str()).unwrap_or(""))
    }

    /// The click on a shared preference's box: POut.Bool into the synced value.
    pub fn set_sync_bool(&mut self, name: &str, on: bool) {
        self.synced.insert(name.into(), if on { "1" } else { "0" }.into());
    }

    pub fn sync_raw(&self, name: &str) -> &str {
        self.synced.get(name).map(|s| s.as_str()).unwrap_or("")
    }
}

/// A question asked in the middle of the save.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveQuestion {
    /// Plans still carry the old default note (how many): Yes changes them, No leaves them, Cancel stops the save.
    TreatNotes(usize),
    /// Invalid codes on Treat' Plan - General (the list): Yes saves anyway, No stops.
    TreatCodes(String),
    /// Invalid codes on Frequency Limitations.
    FreqCodes(String),
    /// Miscellaneous: the signal interval blanked (Yes / No).
    MiscNoSignals,
    /// Miscellaneous: the inactive time isn't longer than the refresh time (Yes / No).
    MiscSignalTimes,
}

impl SaveQuestion {
    /// The text, and whether it has a Cancel button (Yes / No / Cancel).
    pub fn text(&self) -> (String, bool) {
        match self {
            SaveQuestion::TreatNotes(n) => (tp_chart::tp_notes_question(*n), true),
            SaveQuestion::TreatCodes(e) | SaveQuestion::FreqCodes(e) => (tp_chart::invalid_codes_question(e), false),
            SaveQuestion::MiscNoSignals => (main_misc::NO_SIGNALS_QUESTION.into(), false),
            SaveQuestion::MiscSignalTimes => (main_misc::SIGNAL_TIMES_QUESTION.into(), false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask3 {
    Yes,
    No,
    Cancel,
}

/// The answers to the save's questions.
#[derive(Clone, Debug, Default)]
pub struct SaveAnswers {
    pub tp_notes: Option<Ask3>,
    pub tp_codes: Option<bool>,
    pub freq_codes: Option<bool>,
    pub misc_no_signals: Option<bool>,
    pub misc_signal_times: Option<bool>,
}

impl PrefsWindow {
    /// Answers the waiting question; the caller then saves again.
    pub fn answer(&mut self, a: Ask3) {
        match self.question.take() {
            Some(SaveQuestion::TreatNotes(_)) => self.answers.tp_notes = Some(a),
            Some(SaveQuestion::TreatCodes(_)) => self.answers.tp_codes = Some(a == Ask3::Yes),
            Some(SaveQuestion::FreqCodes(_)) => self.answers.freq_codes = Some(a == Ask3::Yes),
            Some(SaveQuestion::MiscNoSignals) => self.answers.misc_no_signals = Some(a == Ask3::Yes),
            Some(SaveQuestion::MiscSignalTimes) => self.answers.misc_signal_times = Some(a == Ask3::Yes),
            None => {}
        }
    }
}

/// A 24.3 list of keyed items (UI.ComboBox with SetSelectedKey / SetSelectedDefNum / SetSelectedProvNum): a key
/// the list doesn't hold leaves nothing selected but is remembered, shown as `other`, and given back by `get`.
#[derive(Clone, Debug, Default)]
pub struct KeyPick {
    pub items: Vec<Choice>,
    pub sel: Option<usize>,
    pub key: i64,
    pub other: String,
}

impl KeyPick {
    pub fn new(items: Vec<Choice>) -> Self {
        KeyPick { items, ..Default::default() }
    }

    /// GetSelectedKey.
    pub fn get(&self) -> i64 {
        self.sel.map_or(self.key, |i| self.items[i].0)
    }

    /// The text the box shows.
    pub fn text(&self) -> String {
        self.sel.map_or(self.other.clone(), |i| self.items[i].1.clone())
    }

    /// The user picked a row.
    pub fn select(&mut self, i: usize) {
        self.sel = Some(i);
        self.other.clear();
    }

    /// The row holding a key, selected; false when there is none.
    fn find(&mut self, key: i64) -> bool {
        self.sel = self.items.iter().position(|c| c.0 == key);
        self.key = 0;
        self.other.clear();
        self.sel.is_some()
    }
}

/// A ValidTime box: its Validating event rewrites a readable time as a long time ("9:00:00 AM") and marks anything
/// else as an error, which IsValid reports.
#[derive(Clone, Debug, Default)]
pub struct TimeBox {
    pub text: String,
    pub enabled: bool,
    pub error: bool,
    /// Typed in since the box last checked its text.
    pub dirty: bool,
}

impl TimeBox {
    pub fn new(text: String, enabled: bool) -> Self {
        TimeBox { text, enabled, ..Default::default() }
    }

    /// ValidTime_Validating.
    pub fn validate(&mut self, today: NaiveDate) {
        self.dirty = false;
        if self.text.is_empty() {
            self.error = false;
            return;
        }
        match parse_time_text(&self.text, today) {
            Some(d) => {
                self.text = d.format("%-I:%M:%S %p").to_string();
                self.error = false;
            }
            None => self.error = true,
        }
    }

    pub fn is_valid(&self) -> bool {
        !self.error
    }

    /// PIn.DateT of the text: None (DateTime.MinValue) when it doesn't read as a time.
    pub fn pin(&self, today: NaiveDate) -> Option<NaiveDateTime> {
        parse_time_text(&self.text, today)
    }
}

/// double.TryParse in en-US (Float and AllowThousands): spaces around, a sign, thousands commas before the point, an
/// exponent.
pub fn parse_double(text: &str) -> Option<f64> {
    let t = text.trim();
    match t {
        "Infinity" => return Some(f64::INFINITY),
        "-Infinity" => return Some(f64::NEG_INFINITY),
        "NaN" => return Some(f64::NAN),
        _ => {}
    }
    let (mant, exp) = match t.find(['e', 'E']) {
        Some(i) => (&t[..i], Some(&t[i + 1..])),
        None => (t, None),
    };
    let (int, frac) = match mant.find('.') {
        Some(i) => (&mant[..i], &mant[i..]),
        None => (mant, ""),
    };
    if frac.contains(',') {
        return None;
    }
    let (sign, digits) = match int.strip_prefix(['-', '+']) {
        Some(rest) => (&int[..1], rest),
        None => ("", int),
    };
    let digits = digits.replace(',', "");
    if !digits.chars().all(|c| c.is_ascii_digit()) || !frac.chars().skip(1).all(|c| c.is_ascii_digit()) || (digits.is_empty() && frac.len() < 2) {
        return None;
    }
    let mut s = format!("{sign}{}{frac}", if digits.is_empty() { "0" } else { &digits });
    if let Some(e) = exp {
        let ok = e.strip_prefix(['-', '+']).unwrap_or(e);
        if ok.is_empty() || !ok.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s = format!("{s}e{e}");
    }
    s.parse().ok()
}

/// double.ToString() in .NET Framework, en-US: 15 significant digits, scientific below 1E-04 or from 1E+15.
pub fn g15(x: f64) -> String {
    gn(x, 15)
}

/// The "G" format with a precision: scientific below 1E-04 or from 1E+precision.
pub fn gn(x: f64, prec: i32) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if x == 0.0 {
        return "0".into();
    }
    let sci = format!("{:.*e}", (prec - 1) as usize, x);
    let (m, e) = sci.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap();
    let neg = m.starts_with('-');
    let digits: String = m.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_end_matches('0');
    let sign = if neg { "-" } else { "" };
    // Fixed notation when the exponent is greater than -5 and less than the precision.
    if !(-4..prec).contains(&e) {
        let rest = &digits[1..];
        let m = if rest.is_empty() { digits[..1].to_string() } else { format!("{}.{}", &digits[..1], rest) };
        return format!("{sign}{m}E{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    if e < 0 {
        return format!("{sign}0.{}{}", "0".repeat((-e - 1) as usize), digits);
    }
    let point = e as usize + 1;
    if digits.len() <= point {
        format!("{sign}{}{}", digits, "0".repeat(point - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..point], &digits[point..])
    }
}

/// A list's selection set from a preference: out of range selects nothing (-1), as 24.3's list ignores it.
pub fn sel(v: i64, count: usize) -> i64 {
    if v >= 0 && (v as usize) < count { v } else { -1 }
}

/// PIn.Long: blank or unreadable is 0.
pub fn pin_long(s: &str) -> i64 {
    s.trim().parse().unwrap_or(0)
}

/// PIn.Bool.
pub fn pin_bool(s: &str) -> bool {
    !(s.is_empty() || s == "0" || s.eq_ignore_ascii_case("false"))
}

/// Convert.ToInt32 (whitespace and a sign allowed, no separators).
pub fn conv_int(s: &str) -> Option<i32> {
    s.trim().parse::<i32>().ok()
}

/// ValidNum.IsValid: an integer from min to max; blank allowed only when zero isn't shown.
pub fn valid_num(text: &str, min: i32, max: i32, show_zero: bool) -> bool {
    if !show_zero && text.is_empty() {
        return true;
    }
    matches!(conv_int(text), Some(v) if v >= min && v <= max)
}

/// DateTime.TryParse in en-US for a time box: a date and time, or a time alone (on the given day).
pub fn parse_time_text(text: &str, today: NaiveDate) -> Option<NaiveDateTime> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    crate::format::parse_date_time(t).or_else(|| crate::format::parse_date_time(&format!("{} {}", today.format("%-m/%-d/%Y"), t)))
}

/// PIn.DateT of a stored date and time; None for blank or unreadable (DateTime.MinValue).
pub fn pin_date_t(s: &str) -> Option<NaiveDateTime> {
    let t = s.trim();
    NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S")
        .ok()
        .or_else(|| NaiveDate::parse_from_str(t, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)))
        .or_else(|| crate::format::parse_date_time(t))
        .filter(|d| d.and_utc().timestamp() > NaiveDate::from_ymd_opt(1, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp())
}

/// POut.DateT(x, false).
pub fn pout_date_t(d: NaiveDateTime) -> String {
    d.format("%Y-%m-%d %H:%M:%S").to_string()
}

/// POut.Double(x) with rounding: two decimals, a period.
pub fn pout_double(x: f64) -> String {
    format!("{:.2}", x)
}

/// The writes of one save: 24.3's Prefs.Update* against the cache.
pub(crate) struct Saver<'a> {
    pub s: &'a mut Session,
    pub cache: &'a mut HashMap<String, String>,
}

impl Saver<'_> {
    pub(crate) fn cur(&self, name: &str) -> String {
        self.cache.get(name).cloned().unwrap_or_default()
    }

    fn write(&mut self, name: &str, v: String) -> Result<bool> {
        self.s.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v.clone(), name.to_string()))?;
        self.cache.insert(name.into(), v);
        Ok(true)
    }

    /// Prefs.UpdateBool.
    pub fn bool(&mut self, name: &str, v: bool) -> Result<bool> {
        if pin_bool(&self.cur(name)) == v {
            return Ok(false);
        }
        self.write(name, if v { "1" } else { "0" }.into())
    }

    /// Prefs.UpdateLong / UpdateInt.
    pub fn long(&mut self, name: &str, v: i64) -> Result<bool> {
        let c = self.cur(name);
        let cur = if c.is_empty() { Some(0) } else { c.trim().parse::<i64>().ok() };
        if cur == Some(v) {
            return Ok(false);
        }
        self.write(name, v.to_string())
    }

    /// Prefs.UpdateString.
    pub fn string(&mut self, name: &str, v: &str) -> Result<bool> {
        if self.cur(name) == v {
            return Ok(false);
        }
        self.write(name, v.into())
    }

    /// Prefs.UpdateDouble(name, v, doRounding: false): written as double.ToString().
    pub fn double_unrounded(&mut self, name: &str, v: f64) -> Result<bool> {
        let cur = parse_double(&self.cur(name)).unwrap_or(0.0);
        if cur == v {
            return Ok(false);
        }
        self.write(name, g15(v))
    }

    /// Prefs.UpdateDateT: None is DateTime.MinValue.
    pub fn date_t(&mut self, name: &str, v: Option<NaiveDateTime>) -> Result<bool> {
        if pin_date_t(&self.cur(name)) == v {
            return Ok(false);
        }
        self.write(name, v.map(pout_date_t).unwrap_or_else(|| "0001-01-01 00:00:00".into()))
    }

    /// Prefs.UpdateDouble (rounded, en-US).
    pub fn double(&mut self, name: &str, v: f64) -> Result<bool> {
        let c = self.cur(name);
        let cur = if c.is_empty() { Some(0.0) } else { c.trim().replace(',', "").parse::<f64>().ok() };
        if cur == Some(v) {
            return Ok(false);
        }
        self.write(name, pout_double(v))
    }
}

impl Session {
    /// Setup > Preferences: needs Setup. Fills every built page.
    pub fn prefs_open(&mut self) -> Result<PrefsWindow> {
        self.require(EnumPermType::Setup)?;
        let mut w = PrefsWindow { today: self.db.now()?.date(), ..Default::default() };
        for r in self.db.rows("SELECT PrefName, ValueString FROM preference", ())? {
            w.cache.insert(r[0].as_str(), r[1].as_str());
        }
        w.clinics = crate::clinics::enabled(&mut self.db)?;
        for n in SYNCED {
            let v = w.raw(n).to_string();
            w.synced.insert((*n).into(), v);
        }
        self.prefs_fill_main_misc(&mut w)?;
        self.prefs_fill_appts(&mut w)?;
        self.prefs_fill_family(&mut w)?;
        self.prefs_fill_account(&mut w)?;
        self.prefs_fill_account2(&mut w)?;
        self.prefs_fill_tp_chart(&mut w)?;
        w.enterprise = w.bool("ShowFeatureEnterprise");
        self.prefs_fill_imaging_manage(&mut w)?;
        self.prefs_fill_enterprise(&mut w)?;
        fill_synced3(&mut w);
        Ok(w)
    }

    /// Save (butSave_Click): every page's save in 24.3's order, then the shared preferences. An error is the message
    /// 24.3 shows; the window stays open, with what was saved before it kept.
    pub fn prefs_save(&mut self, w: &mut PrefsWindow) -> Result<()> {
        // The time boxes' Validating events, which run as focus leaves an edited box for the Save button.
        if w.fam.snapshot_dirty {
            family::claim_snapshot_validating(w);
        }
        if w.acct.aging_dirty {
            account::aging_time_validating(w);
        }
        account2::claim_id_prefix_validating(w);
        // The signal boxes' messages show as focus leaves them; an invalid one then stops the save with its own message.
        if w.misc.process_sigs.dirty {
            main_misc::process_sigs_validating(w);
        }
        if w.misc.signal_inactive.dirty {
            main_misc::signal_inactive_validating(w);
        }
        if w.ent.process_sigs.dirty {
            enterprise::ent_process_sigs_validating(w);
        }
        if w.ent.signal_inactive.dirty {
            enterprise::ent_signal_inactive_validating(w);
        }
        if w.ent_fam.snapshot_dirty {
            enterprise::ent_snapshot_validating(w);
        }
        for ent in [false, true] {
            let b = if ent { &mut w.ent_acct.batch_max } else { &mut w.billing.batch_max };
            if b.dirty {
                b.dirty = false;
                let b = b.clone();
                imaging_manage::batch_max_validating(w, b);
            }
        }
        if w.ent_acct.receive_time.dirty {
            let today = w.today;
            w.ent_acct.receive_time.validate(today);
        }
        w.notices.clear();
        let today = w.today;
        for b in [&mut w.pay.run_time, &mut w.recrep.recurring_time, &mut w.recrep.repeating_time] {
            if b.dirty {
                b.validate(today);
            }
        }
        let mut cache = std::mem::take(&mut w.cache);
        let r = (|| -> Result<()> {
            let mut sv = Saver { s: self, cache: &mut cache };
            w.changed |= main_misc::save_main_window(&mut sv, &w.main_win)?;
            // Miscellaneous sends its own signals; 24.3 never sets its Changed flag, so it alone sends no Prefs
            // signal when the window closes.
            main_misc::save_misc(&mut sv, w)?;
            w.changed |= appts::save_general(&mut sv, &w.appt)?;
            w.changed |= appts::save_appearance(&mut sv, &w.appear)?;
            w.changed |= family::save_general(&mut sv, &w.fam, FamilyGeneral::super_visible_raw(&w.synced), w.today)?;
            w.changed |= family::save_insurance(&mut sv, &w.ins)?;
            w.changed |= account2::save_adjustments(&mut sv, &w.adj)?;
            w.changed |= account::save_general(&mut sv, &w.acct, w.today)?;
            w.changed |= account2::save_claim_send(&mut sv, &w.claim_send)?;
            w.changed |= account2::save_claim_receive(&mut sv, &w.claim_recv)?;
            w.changed |= account2::save_payments(&mut sv, &w.pay, w.today)?;
            w.changed |= account2::save_rec_rep(&mut sv, &w.recrep, w.today)?;
            w.changed |= tp_chart::save_treat_plan(&mut sv, w)?;
            w.changed |= tp_chart::save_freq_limit(&mut sv, w)?;
            w.changed |= tp_chart::save_chart_general(&mut sv, &w.chart)?;
            w.changed |= tp_chart::save_chart_procedures(&mut sv, &w.procs)?;
            w.changed |= imaging_manage::save_imaging(&mut sv, &mut w.imaging)?;
            w.changed |= imaging_manage::save_manage(&mut sv, &w.manage)?;
            w.changed |= imaging_manage::save_billing(&mut sv, &w.billing)?;
            let (c, notice) = imaging_manage::save_ortho(&mut sv, &w.ortho, w.sync_bool("ShowFeaturePatientClone"))?;
            if notice {
                w.notices.push(imaging_manage::PAT_CLONE_RESTART.into());
            }
            w.changed |= c;
            w.changed |= enterprise::save_general(&mut sv, &w.ent)?;
            w.changed |= enterprise::save_account(&mut sv, &w.ent_acct, w.today)?;
            w.changed |= enterprise::save_appts(&mut sv, &mut w.ent_appts)?;
            w.changed |= enterprise::save_family(&mut sv, &w.ent_fam, w.today)?;
            w.changed |= enterprise::save_manage(&mut sv, &w.ent_manage)?;
            w.changed |= enterprise::save_reports(&mut sv, &mut w.ent_reports)?;
            w.changed |= imaging_manage::save_servers(&mut sv, &mut w.servers)?;
            w.changed |= imaging_manage::save_experimental(&mut sv, &w.experimental)?;
            // SaveSyncedPrefs. 24.3 keeps these changes out of its Changed flags (so no Prefs signal for them alone);
            // here they count, so other workstations reload.
            for n in SYNCED {
                let v = w.synced.get(*n).cloned().unwrap_or_default();
                w.changed |= sv.string(n, &v)?;
            }
            // The read-only server settings changed: connections are rebuilt everywhere.
            if w.servers.changed {
                sv.s.prefs_signal_type(InvalidType::ConnectionStoreClear)?;
                let user = sv.s.user.clone();
                security_log::write(&mut sv.s.db, &user, EnumPermType::Setup, 0, "Read-Only Server settings have been changed.", 0)?;
            }
            w.close_program = w.imaging.do_swap;
            Ok(())
        })();
        w.cache = cache;
        // A finished save (or one stopped by a message) forgets its answers; one waiting on a question keeps them.
        if w.question.is_none() {
            w.answers = SaveAnswers::default();
        }
        r
    }

    /// The window closing, by Save or Cancel (FormPreferences_FormClosing, then the menu's log entry).
    pub fn prefs_close(&mut self, w: &PrefsWindow) -> Result<()> {
        if w.changed {
            self.prefs_signal_type(InvalidType::Prefs)?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Preferences", 0)
    }

    /// Signalods.SetInvalid for a type.
    pub(crate) fn prefs_signal_type(&mut self, t: InvalidType) -> Result<()> {
        let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Defs.GetDefsForCategory(cat, true) as choices.
    pub(crate) fn prefs_defs(&mut self, cat: DefCat, plus_only: bool) -> Result<Vec<Choice>> {
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,))?;
        Ok(defs.into_iter().filter(|d| !plus_only || d.item_value == "+").map(|d| (d.def_num, d.item_name)).collect())
    }

    /// SetSelectedDefNum: 0 selects a "none" row when the list has one and otherwise shows "none"; a definition the
    /// list doesn't hold shows its name (with "(hidden)").
    pub(crate) fn prefs_set_def(&mut self, p: &mut KeyPick, num: i64) -> Result<()> {
        if !p.find(num) {
            p.key = num;
            p.other = if num == 0 { "none".into() } else { self.prefs_def_name(num)? };
        }
        Ok(())
    }

    /// SetSelectedProvNum: like SetSelectedDefNum, showing a provider the list doesn't hold by its abbreviation.
    pub(crate) fn prefs_set_prov(&mut self, p: &mut KeyPick, num: i64) -> Result<()> {
        if !p.find(num) {
            p.key = num;
            p.other = if num == 0 {
                "none".into()
            } else {
                match self.db.select_one::<Provider>(num)? {
                    Some(pr) if pr.is_hidden => format!("{} (hidden)", pr.abbr),
                    Some(pr) => pr.abbr,
                    None => String::new(),
                }
            };
        }
        Ok(())
    }

    /// Defs.GetNameWithHidden: what a list shows for a definition it doesn't hold.
    pub(crate) fn prefs_def_name(&mut self, num: i64) -> Result<String> {
        if num == 0 {
            return Ok(String::new());
        }
        Ok(match self.db.select_one::<Def>(num)? {
            Some(d) if d.is_hidden => format!("{} (hidden)", d.item_name),
            Some(d) => d.item_name,
            None => String::new(),
        })
    }
}

/// FormPreferences.FillSynced for the pages that keep their own copy of a shared preference's box (the Enterprise
/// pages and Billing Statements): run after any of them changes a shared preference.
pub(crate) fn fill_synced3(w: &mut PrefsWindow) {
    enterprise::fill_synced(w);
    // Claim - Send's prefix box shows the shared value too (and copies itself back when Save is clicked).
    w.claim_send.claim_id_prefix = w.sync_raw("ClaimIdPrefix").to_string();
    let v = conv_int(w.sync_raw("BillingElectBatchMax")).unwrap_or(0);
    w.billing.batch_max.set(v);
}

/// Unused-value guard for the pages: a failure with 24.3's message.
pub(crate) fn stop<T>(msg: &str) -> Result<T> {
    fail(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_read_and_print_like_dotnet() {
        assert_eq!(parse_double(" 1,234.5 "), Some(1234.5));
        assert_eq!(parse_double("-.5"), Some(-0.5));
        assert_eq!(parse_double("1e3"), Some(1000.0));
        assert_eq!(parse_double("1.2,3"), None);
        assert_eq!(parse_double("abc"), None);
        assert_eq!(parse_double(""), None);
        assert_eq!(g15(8.875), "8.875");
        assert_eq!(g15(0.1 + 0.2), "0.3");
        assert_eq!(g15(1234.5), "1234.5");
        assert_eq!(g15(100.0), "100");
        assert_eq!(g15(0.00001), "1E-05");
        assert_eq!(g15(0.0001), "0.0001");
        assert_eq!(g15(1e15), "1E+15");
        assert_eq!(g15(-2.5), "-2.5");
        assert_eq!(g15(8.1f32 as f64), "8.10000038146973");
    }

    #[test]
    fn popup_timespans_parse_exactly() {
        use main_misc::{parse_popup_span, timespan_c};
        assert_eq!(parse_popup_span("", ""), Some(0));
        assert_eq!(parse_popup_span("2", "01:30:05").map(timespan_c), Some("2.01:30:05".into()));
        assert_eq!(parse_popup_span("0", "10:00:00").map(timespan_c), Some("10:00:00".into()));
        assert_eq!(parse_popup_span("1", "1:30:00"), None);
        assert_eq!(parse_popup_span("1", "24:00:00"), None);
        assert_eq!(parse_popup_span("-1", "01:00:00"), None);
    }

    #[test]
    fn time_boxes_check_like_valid_time() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let mut b = TimeBox::new("2:30 pm".into(), true);
        b.validate(today);
        assert_eq!((b.text.as_str(), b.is_valid()), ("2:30:00 PM", true));
        b.text = "noon-ish".into();
        b.validate(today);
        assert!(!b.is_valid());
        b.text = String::new();
        b.validate(today);
        assert!(b.is_valid());
    }
}
