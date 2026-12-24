//! Setup > Preferences (FormPreferences): the module preference pages. Each page is filled from the preferences when the
//! window opens and saved in 24.3's order when Save is clicked: a page that fails its checks stops the save with its
//! message, leaving the pages before it saved, as 24.3 does. Preferences are written only when they change, in 24.3's
//! formats (Prefs.UpdateBool / UpdateLong / UpdateString / UpdateDouble). Closing the window (Save or Cancel) sends the
//! Prefs signal when anything was written and makes the "Preferences" Setup entry.
//!
//! Pages built: Appointment - General and Appearance, Family - General and Insurance, Account - General.
use crate::{fail, security_log, Result, Session};
use chrono::{NaiveDate, NaiveDateTime};
use cd_model::*;
use std::collections::HashMap;

pub mod account;
pub mod appts;
pub mod family;

pub use account::AccountGeneral;
pub use appts::{ApptAppearance, ApptGeneral};
pub use family::{FamilyGeneral, FamilyInsurance};

/// The pages of 24.3's tree, in order, with whether this program has them yet. Children are indented.
pub const PAGES: &[(&str, bool, bool)] = &[
    ("Main Window - General", false, false),
    ("Miscellaneous", true, false),
    ("Appointment - General", false, true),
    ("Appearance", true, true),
    ("Family - General", false, true),
    ("Insurance", true, true),
    ("Account - General", false, true),
    ("Adjustments", true, false),
    ("Claim - Send", true, false),
    ("Claim - Receive", true, false),
    ("Payments", true, false),
    ("Recurring and Repeating Charges", true, false),
    ("Treat' Plan - General", false, false),
    ("Frequency Limitations", true, false),
    ("Chart - General", false, false),
    ("Procedures", true, false),
    ("Imaging - General", false, false),
    ("Manage - General", false, false),
    ("Billing and Statements", true, false),
    ("Ortho", false, false),
    ("Server Connections", false, false),
    ("Experimental", false, false),
];

/// A choice in a list: its value and what the list shows.
pub type Choice = (i64, String);

/// The preferences shared by more than one page (PrefValSync): kept as the raw text, written with UpdateString at the
/// end of the save.
pub const SYNCED: &[&str] = &[
    "ApptsRequireProc",
    "ApptSecondaryProviderConsiderOpOnly",
    "PatientPhoneUsePhonenumberTable",
    "ClaimSnapshotRunTime",
    "ClaimSnapshotTriggerType",
    "ShowFeatureSuperfamilies",
    "CloneCreateSuperFamily",
    "AgingServiceTimeDue",
];

/// The Preferences window.
#[derive(Clone, Debug, Default)]
pub struct PrefsWindow {
    /// The preferences as 24.3's cache holds them: as loaded, then as written.
    cache: HashMap<String, String>,
    /// The shared preferences' values (raw text), by name.
    pub synced: HashMap<String, String>,
    pub clinics: bool,
    pub appt: ApptGeneral,
    pub appear: ApptAppearance,
    pub fam: FamilyGeneral,
    pub ins: FamilyInsurance,
    pub acct: AccountGeneral,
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

/// A list's selection set from a preference: out of range selects nothing (-1), as 24.3's list ignores it.
pub fn sel(v: i64, count: usize) -> i64 {
    if v >= 0 && (v as usize) < count { v } else { -1 }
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
    fn cur(&self, name: &str) -> String {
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
        w.clinics = w.raw("EasyNoClinics") == "0";
        for n in SYNCED {
            let v = w.raw(n).to_string();
            w.synced.insert((*n).into(), v);
        }
        self.prefs_fill_appts(&mut w)?;
        self.prefs_fill_family(&mut w)?;
        self.prefs_fill_account(&mut w)?;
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
        let mut cache = std::mem::take(&mut w.cache);
        let r = (|| -> Result<()> {
            let mut sv = Saver { s: self, cache: &mut cache };
            w.changed |= appts::save_general(&mut sv, &w.appt)?;
            w.changed |= appts::save_appearance(&mut sv, &w.appear)?;
            w.changed |= family::save_general(&mut sv, &w.fam, FamilyGeneral::super_visible_raw(&w.synced), w.today)?;
            w.changed |= family::save_insurance(&mut sv, &w.ins)?;
            w.changed |= account::save_general(&mut sv, &w.acct, w.today)?;
            // SaveSyncedPrefs. 24.3 keeps these changes out of its Changed flags (so no Prefs signal for them alone);
            // here they count, so other workstations reload.
            for n in SYNCED {
                let v = w.synced.get(*n).cloned().unwrap_or_default();
                w.changed |= sv.string(n, &v)?;
            }
            Ok(())
        })();
        w.cache = cache;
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

/// Unused-value guard for the pages: a failure with 24.3's message.
pub(crate) fn stop<T>(msg: &str) -> Result<T> {
    fail(msg)
}
