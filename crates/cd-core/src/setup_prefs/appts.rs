//! Appointment - General (UserControlApptGeneral) and Appearance (UserControlApptAppearance).
use super::{conv_int, stop, valid_num, Choice, PrefsWindow, Saver};
use crate::{Result, Session};
use cd_model::*;

pub const SEARCH_BEHAVIOR: &[&str] = &["Provider Time", "Provider Time Operatory"];
pub const PROV_PROMPT: &[&str] = &["Prompt, default Yes", "Prompt, default No", "Don't prompt, change provider", "Don't prompt, don't change provider"];
pub const WEEK_START: &[&str] = &["Sunday", "Monday"];
pub const ENFORCE_SPECIALTY: &[&str] = &["Don't Enforce", "Warn", "Block"];

/// The Appointment - General page.
#[derive(Clone, Debug, Default)]
pub struct ApptGeneral {
    /// BrokenApptProcedure choices: None, then Missed / Cancelled / Both when the office has D9986 / D9987.
    pub broken_procs: Vec<Choice>,
    /// The selected broken procedure type (None: nothing selected, as when the saved type isn't offered).
    pub broken_proc: Option<i64>,
    pub broken_adjustment: bool,
    pub broken_commlog: bool,
    pub adj_types: Vec<Choice>,
    /// The selected adjustment type; None with `adj_type_text` when the saved one isn't in the list.
    pub adj_type: Option<i64>,
    pub adj_type_text: String,
    /// List selections are -1 when nothing is selected.
    pub search: i64,
    pub time_locked: bool,
    pub time_reset: bool,
    pub adj_in_prod: bool,
    pub prod_uses_ops: bool,
    pub future_complete: bool,
    pub empty_complete: bool,
    pub no_procs_length: String,
    pub unsched_no_recalls: bool,
    pub prov_prompt: i64,
    pub auto_refresh: String,
    pub prevent_changes: bool,
    pub allow_overlap: bool,
    pub broken_required_on_move: bool,
}

/// The Appearance page.
#[derive(Clone, Debug, Default)]
pub struct ApptAppearance {
    pub solid_blockouts: bool,
    pub bubble_delay: bool,
    pub bubbles_disabled: bool,
    pub exclamation: bool,
    pub refresh_every_minute: bool,
    /// Click delay choices 0.0 to 1.0 seconds; None when the saved delay isn't one of them.
    pub delay: Option<usize>,
    pub waiting_color: i32,
    pub time_line_color: i32,
    pub default_to_week: bool,
    pub week_start: Option<usize>,
    pub font_size: String,
    pub provbar_width: String,
    pub confirm_defs: Vec<Choice>,
    /// Time Arrived / Seated / Dismissed triggers: Some(0) is the None row; None is nothing selected (a hidden status),
    /// shown with the matching text.
    pub arrived: Option<i64>,
    pub seated: Option<i64>,
    pub dismissed: Option<i64>,
    pub arrived_text: String,
    pub seated_text: String,
    pub dismissed_text: String,
    pub filter_by_view: bool,
    pub wait_warn: String,
    pub bubble_note_length: String,
    pub enforce_specialty: i64,
    pub replace_blockouts: bool,
}

/// The click delay choices: "No delay", "0.1 seconds" .. "1.0 seconds".
pub fn delays() -> Vec<(f64, String)> {
    (0..11).map(|i| {
        let s = i as f64 / 10.0;
        (s, if i == 0 { "No delay".to_string() } else { format!("{:.1} seconds", s) })
    })
    .collect()
}

impl Session {
    pub(super) fn prefs_fill_appts(&mut self, w: &mut PrefsWindow) -> Result<()> {
        let has = |s: &mut Session, c: &str| -> Result<bool> {
            Ok(!s.db.rows("SELECT 1 FROM procedurecode WHERE BINARY ProcCode = ? LIMIT 1", (c.to_string(),))?.is_empty())
        };
        let (missed, cancelled) = (has(self, "D9986")?, has(self, "D9987")?);
        let a = &mut w.appt;
        a.broken_procs = vec![(0, "None".into())];
        if missed {
            a.broken_procs.push((1, "Missed".into()));
        }
        if cancelled {
            a.broken_procs.push((2, "Cancelled".into()));
        }
        if missed && cancelled {
            a.broken_procs.push((3, "Both".into()));
        }
        let cur = w.cache.get("BrokenApptProcedure").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        a.broken_proc = if a.broken_procs.len() == 1 { Some(0) } else { a.broken_procs.iter().find(|c| c.0 == cur).map(|c| c.0) };
        a.adj_types = self.prefs_defs(DefCat::AdjTypes, true)?;
        let adj = w.long("BrokenAppointmentAdjustmentType");
        let a = &mut w.appt;
        a.adj_type = a.adj_types.iter().find(|c| c.0 == adj).map(|c| c.0);
        a.adj_type_text = if a.adj_type.is_none() { if adj == 0 { "none".into() } else { self.prefs_def_name(adj)? } } else { String::new() };
        let a = &mut w.appt;
        let b = |n: &str| super::pin_bool(w.cache.get(n).map(|s| s.as_str()).unwrap_or(""));
        let l = |n: &str| w.cache.get(n).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        let r = |n: &str| w.cache.get(n).cloned().unwrap_or_default();
        a.broken_adjustment = b("BrokenApptAdjustment");
        a.broken_commlog = b("BrokenApptCommLog");
        a.search = super::sel(l("AppointmentSearchBehavior"), SEARCH_BEHAVIOR.len());
        a.time_locked = b("AppointmentTimeIsLocked");
        a.time_reset = b("AppointmentClinicTimeReset");
        a.adj_in_prod = b("ApptModuleAdjustmentsInProd");
        a.prod_uses_ops = b("ApptModuleProductionUsesOps");
        a.future_complete = b("ApptAllowFutureComplete");
        a.empty_complete = b("ApptAllowEmptyComplete");
        a.no_procs_length = r("AppointmentWithoutProcsDefaultLength");
        a.unsched_no_recalls = b("UnscheduledListNoRecalls");
        a.prov_prompt = super::sel(l("ApptModuleProviderPrompt"), PROV_PROMPT.len());
        a.auto_refresh = r("ApptAutoRefreshRange");
        a.prevent_changes = b("ApptPreventChangesToCompleted");
        a.allow_overlap = b("ApptsAllowOverlap");
        a.broken_required_on_move = b("BrokenApptRequiredOnMove");

        let confirm = self.prefs_defs(DefCat::ApptConfirmed, false)?;
        let trig = |s: &mut Session, name: &str| -> Result<(Option<i64>, String)> {
            let n = w.cache.get(name).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
            if n == 0 || confirm.iter().any(|c| c.0 == n) {
                Ok((Some(n), String::new()))
            } else {
                Ok((None, s.prefs_def_name(n)?))
            }
        };
        let (arrived, arrived_text) = trig(self, "AppointmentTimeArrivedTrigger")?;
        let (seated, seated_text) = trig(self, "AppointmentTimeSeatedTrigger")?;
        let (dismissed, dismissed_text) = trig(self, "AppointmentTimeDismissedTrigger")?;
        let b = |n: &str| super::pin_bool(w.cache.get(n).map(|s| s.as_str()).unwrap_or(""));
        let l = |n: &str| w.cache.get(n).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        let r = |n: &str| w.cache.get(n).cloned().unwrap_or_default();
        let delay = w.cache.get("FormClickDelay").map(|v| if v.is_empty() { Some(0.0) } else { v.trim().replace(',', "").parse::<f64>().ok() }).unwrap_or(Some(0.0));
        w.appear = ApptAppearance {
            solid_blockouts: b("SolidBlockouts"),
            bubble_delay: b("ApptBubbleDelay"),
            bubbles_disabled: b("AppointmentBubblesDisabled"),
            exclamation: b("ApptExclamationShowForUnsentIns"),
            refresh_every_minute: b("ApptModuleRefreshesEveryMinute"),
            delay: delay.and_then(|d| delays().iter().position(|x| x.0 == d)),
            waiting_color: l("WaitingRoomAlertColor") as i32,
            time_line_color: l("AppointmentTimeLineColor") as i32,
            default_to_week: b("ApptModuleDefaultToWeek"),
            week_start: Some(l("ApptWeekViewStartDay") as usize).filter(|i| *i < 2),
            font_size: r("ApptFontSize"),
            provbar_width: r("ApptProvbarWidth"),
            confirm_defs: confirm.clone(),
            arrived,
            seated,
            dismissed,
            arrived_text,
            seated_text,
            dismissed_text,
            filter_by_view: b("WaitingRoomFilterByView"),
            wait_warn: l("WaitingRoomAlertTime").to_string(),
            bubble_note_length: l("AppointmentBubblesNoteLength").to_string(),
            enforce_specialty: super::sel(l("ApptSchedEnforceSpecialty"), ENFORCE_SPECIALTY.len()),
            replace_blockouts: b("ReplaceExistingBlockout"),
        };
        Ok(())
    }

    /// The "Appointment time locked by default" box being checked: 24.3 asks "Would you like to lock appointment times
    /// for all existing appointments?" and on Yes locks them all (Appointments.SetAptTimeLocked).
    pub fn prefs_lock_all_appt_times(&mut self) -> Result<()> {
        self.prefs_signal_type(InvalidType::Appointment)?;
        self.db.execute("UPDATE appointment SET TimeLocked=1", ())?;
        Ok(())
    }
}

/// SaveApptGeneral.
pub(super) fn save_general(sv: &mut Saver, a: &ApptGeneral) -> Result<bool> {
    if !valid_num(&a.no_procs_length, 5, 600, false) | !valid_num(&a.auto_refresh, -1, 600, false) {
        return stop("Please fix data entry errors first.");
    }
    let mut c = false;
    c |= sv.bool("BrokenApptAdjustment", a.broken_adjustment)?;
    c |= sv.bool("BrokenApptCommLog", a.broken_commlog)?;
    // 24.3 indexes its list with the selection; with nothing selected it fails, so nothing is written here instead.
    if let Some(p) = a.broken_proc {
        c |= sv.long("BrokenApptProcedure", p)?;
    }
    c |= sv.long("AppointmentSearchBehavior", a.search)?;
    c |= sv.bool("AppointmentTimeIsLocked", a.time_locked)?;
    c |= sv.bool("AppointmentClinicTimeReset", a.time_reset)?;
    c |= sv.bool("ApptModuleAdjustmentsInProd", a.adj_in_prod)?;
    c |= sv.bool("ApptModuleProductionUsesOps", a.prod_uses_ops)?;
    c |= sv.bool("ApptAllowFutureComplete", a.future_complete)?;
    c |= sv.bool("ApptAllowEmptyComplete", a.empty_complete)?;
    c |= sv.string("AppointmentWithoutProcsDefaultLength", &a.no_procs_length)?;
    c |= sv.bool("UnscheduledListNoRecalls", a.unsched_no_recalls)?;
    c |= sv.long("ApptModuleProviderPrompt", a.prov_prompt)?;
    c |= sv.string("ApptAutoRefreshRange", &a.auto_refresh)?;
    c |= sv.bool("ApptPreventChangesToCompleted", a.prevent_changes)?;
    c |= sv.bool("ApptsAllowOverlap", a.allow_overlap)?;
    c |= sv.bool("BrokenApptRequiredOnMove", a.broken_required_on_move)?;
    if let Some(t) = a.adj_type {
        c |= sv.long("BrokenAppointmentAdjustmentType", t)?;
    }
    Ok(c)
}

/// float.TryParse (whitespace, sign, decimals, exponent and thousands separators allowed).
fn parse_float(s: &str) -> Option<f32> {
    s.trim().replace(',', "").parse::<f32>().ok().filter(|f| !f.is_infinite())
}

/// UpdateDefNumsList: the list's numbers without blanks and zeros, then the new ones (one "0" taken out of them first:
/// 24.3 removes from the shared list each call).
fn def_nums_list(cur: &str, append: &mut Vec<String>) -> Vec<String> {
    if let Some(i) = append.iter().position(|x| x == "0") {
        append.remove(i);
    }
    let mut out: Vec<String> = vec![];
    for x in cur.split(',').filter(|x| !x.trim().is_empty() && *x != "0").map(|x| x.to_string()).chain(append.iter().cloned()) {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

/// SaveApptAppearance.
pub(super) fn save_appearance(sv: &mut Saver, a: &ApptAppearance) -> Result<bool> {
    let Some(note_len) = conv_int(&a.bubble_note_length) else {
        return stop("Max appointment note length is invalid. Please enter a valid number to continue.");
    };
    if note_len < 0 {
        return stop("Max appointment note length cannot be a negative number.");
    }
    let Some(font) = parse_float(&a.font_size) else {
        return stop("Appt Font Size invalid.");
    };
    if font < 1.0 || font > 40.0 {
        return stop("Appt Font Size must be between 1 and 40.");
    }
    if !valid_num(&a.provbar_width, 0, 20, true) {
        return stop("Please fix data errors first.");
    }
    let wait = if a.wait_warn.is_empty() { Some(0) } else { conv_int(&a.wait_warn) };
    let wait = match wait {
        Some(v) if v >= 0 => v,
        _ => return stop("Waiting room alert time is invalid."),
    };
    let mut c = false;
    c |= sv.long("AppointmentBubblesNoteLength", note_len as i64)?;
    c |= sv.bool("AppointmentBubblesDisabled", a.bubbles_disabled)?;
    c |= sv.bool("ApptBubbleDelay", a.bubble_delay)?;
    c |= sv.bool("SolidBlockouts", a.solid_blockouts)?;
    c |= sv.bool("ApptExclamationShowForUnsentIns", a.exclamation)?;
    c |= sv.bool("ApptModuleRefreshesEveryMinute", a.refresh_every_minute)?;
    c |= sv.long("WaitingRoomAlertColor", a.waiting_color as i64)?;
    c |= sv.long("AppointmentTimeLineColor", a.time_line_color as i64)?;
    c |= sv.bool("ApptModuleDefaultToWeek", a.default_to_week)?;
    c |= sv.long("ApptWeekViewStartDay", a.week_start.map_or(-1, |i| i as i64))?;
    c |= sv.double("FormClickDelay", a.delay.map_or(0.0, |i| delays()[i].0))?;
    c |= sv.string("ApptFontSize", &font.to_string())?;
    c |= sv.long("ApptProvbarWidth", conv_int(&a.provbar_width).unwrap_or(0) as i64)?;
    c |= sv.bool("WaitingRoomFilterByView", a.filter_by_view)?;
    c |= sv.long("WaitingRoomAlertTime", wait as i64)?;
    c |= sv.long("ApptSchedEnforceSpecialty", a.enforce_specialty)?;
    c |= sv.bool("ReplaceExistingBlockout", a.replace_blockouts)?;
    let mut new_nums: Vec<String> = vec![];
    let mut trig = |sv: &mut Saver, name: &str, sel: Option<i64>| -> Result<i64> {
        let v = sel.unwrap_or(0);
        if sv.long(name, v)? {
            new_nums.push(v.to_string());
            c = true;
        }
        Ok(v)
    };
    let arrived = trig(sv, "AppointmentTimeArrivedTrigger", a.arrived)?;
    trig(sv, "AppointmentTimeSeatedTrigger", a.seated)?;
    let dismissed = trig(sv, "AppointmentTimeDismissedTrigger", a.dismissed)?;
    if !new_nums.is_empty() {
        let names = [
            "ApptConfirmExcludeEConfirm",
            "ApptConfirmExcludeESend",
            "ApptConfirmExcludeERemind",
            "ApptConfirmExcludeEThankYou",
            "ApptConfirmExcludeEclipboard",
            "ApptConfirmExcludeArrivalSend",
            "ApptConfirmExcludeArrivalResponse",
            "ApptConfirmExcludeGeneralMessage",
            "ApptConfirmExcludeNewPatThankYou",
        ];
        let lists: Vec<Vec<String>> = names.iter().map(|n| def_nums_list(&sv.cur(n), &mut new_nums)).collect();
        for (n, l) in names.iter().zip(lists) {
            let l: Vec<String> = if *n == "ApptConfirmExcludeGeneralMessage" { l.into_iter().filter(|x| *x != dismissed.to_string()).collect() } else { l };
            sv.string(n, &l.join(","))?;
        }
    }
    let byod = def_nums_list(&sv.cur("ApptConfirmByodEnabled"), &mut vec![arrived.to_string()]);
    sv.string("ApptConfirmByodEnabled", &byod.join(","))?;
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn def_nums_lists() {
        let mut add = vec!["0".to_string(), "5".to_string(), "0".to_string()];
        assert_eq!(def_nums_list("3,0,,5,3", &mut add), vec!["3", "5", "0"]);
        assert_eq!(add, vec!["5", "0"]);
        assert_eq!(def_nums_list("", &mut add), vec!["5"]);
        assert_eq!(add, vec!["5"]);
    }

    #[test]
    fn checks() {
        assert!(valid_num("", 5, 600, false));
        assert!(!valid_num("4", 5, 600, false));
        assert!(valid_num(" 30 ", 5, 600, false));
        assert!(!valid_num("", 0, 20, true));
        assert_eq!(parse_float("9.5").map(|f| f.to_string()), Some("9.5".into()));
        assert_eq!(parse_float("8").map(|f| f.to_string()), Some("8".into()));
        assert_eq!(super::super::pout_double(0.3), "0.30");
    }
}
