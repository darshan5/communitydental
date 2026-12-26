//! Setup > Alert Categories (FormAlertCategorySetup / FrmAlertCategoryEdit), Code Groups (FormCodeGroups /
//! FormCodeGroupEdit), Scheduled Processes (FormScheduledProcesses / Edit), Data Paths (FormPath, A to Z folder only),
//! Security > Add User and Badges; File > Printers (FormPrinterSetup / FormPrinterEdit), User Email Address and
//! Choose Database's log entry.
use crate::setup_misc::{pref_update, signal};
use crate::{fail, security_log, Error, Result, Session};
use cd_model::{
    AlertCategory, AlertCategoryLink, AlertType, CodeGroup, ComputerPref, DrawingMode, EmailAddress, EnumCodeGroupFixed, EnumPermType, InvalidType, Printer,
    ReplicationServer, ScheduledProcess, Userod,
};
use chrono::{NaiveDateTime, NaiveTime};

fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

fn log(s: &mut Session, perm: EnumPermType, text: &str) -> Result<()> {
    let user = s.user.clone();
    security_log::write(&mut s.db, &user, perm, 0, text, 0)
}

fn pref_bool(s: &mut Session, name: &str) -> Result<bool> {
    Ok(s.db.pref(name)?.as_deref().map(str::trim) == Some("1"))
}

// ---------------------------------------------------------------------------------------------------------------
// Alert categories

/// 24.3's AlertType values with their descriptions, in enum order; the IsODHQ ones flagged.
const ALERT_TYPES: &[(i64, &str, bool)] = &[
    (0, "Generic", false),
    (1, "Online Payments Pending", false),
    (2, "Voice Mail Monitor Issues", true),
    (3, "Radiology Orders", false),
    (4, "Patient Requests Callback", false),
    (5, "Web Sched New Patient", false),
    (6, "Web Sched New Patient Appointment Created", false),
    (7, "Number Barred From Texting", false),
    (8, "MySQL Maximum Connection Issues", false),
    (9, "Web Sched ASAP Appointment Created", false),
    (10, "Phone Tracking Server Issues", true),
    (11, "Multiple eConnectors", false),
    (12, "eConnection Down", false),
    (13, "eConnection Error", false),
    (14, "DoseSpot Provider Registered", false),
    (15, "DoseSpot Clinic Registered", false),
    (16, "Web Sched Recall Appointment Created", false),
    (17, "Clinic Feature Changed", false),
    (18, "Clinic Feature Changed (internal)", false),
    (19, "Multiple OpenDentalServices", false),
    (20, "OpenDentalService Down", false),
    (21, "New WebMail", false),
    (22, "eConnector Email Send Failures", false),
    (23, "Supplemental Backups", false),
    (24, "eConnector Time", false),
    (25, "CareCredit Batch Errors", false),
    (26, "Patient Arrival", false),
    (27, "New Secure Email", false),
    (28, "Web Sched Existing Pat Appointment Created", false),
    (29, "Cloud Sessions Limit", false),
    (30, "Web Forms Ready to Retrieve", false),
    (31, "Push Hub client is down", true),
    (32, "Update Completed - Action Required", false),
    (33, "Replication Monitor Warning", false),
    (34, "Web Sched Recalls Not Sending", false),
    (35, "Clinic Has Gone Over Daily Max Message Limit for TenDlc", false),
    (36, "Invalid Automated Messaging Tags Detected - AddToCalendar Not Allowed When Not Signed Up For eConfirmations", false),
    (37, "Couldn't generate a tooth chart or perio chart image in the mobile app", false),
    (38, "The SMS thread is not configured to run and we have queued messages.", false),
    (39, "Procedure or Group Note's Signature Cleared", false),
    (40, "Pearl AI Imaging Error", false),
];

/// AlertType.GetDescription.
pub fn alert_type_description(t: i64) -> Option<&'static str> {
    ALERT_TYPES.iter().find(|x| x.0 == t).map(|x| x.1)
}

/// The two grids: internal (IsHQCategory) and custom categories, in cache order.
#[derive(Clone, Debug, Default)]
pub struct AlertCategories {
    pub internal: Vec<AlertCategory>,
    pub custom: Vec<AlertCategory>,
}

/// FrmAlertCategoryEdit.
#[derive(Clone, Debug, Default)]
pub struct AlertCategoryEdit {
    pub cat: AlertCategory,
    pub description: String,
    /// The types listed (value, description) and which are picked.
    pub types: Vec<(i64, &'static str)>,
    pub picked: Vec<bool>,
    links_old: Vec<AlertCategoryLink>,
    /// An internal category: nothing can be changed.
    pub read_only: bool,
}

impl AlertCategoryEdit {
    /// InitAlertTypeSelections: the picks as saved (listBoxAlertTypes_MouseDown on an internal category).
    pub fn reset_picks(&mut self) {
        self.picked = self.types.iter().map(|(t, _)| self.links_old.iter().any(|l| l.alert_type.0 == *t)).collect();
    }
}

impl Session {
    /// Setup > Alert Categories: SecurityAdmin, then the grids.
    pub fn alert_categories_open(&mut self) -> Result<AlertCategories> {
        self.require(EnumPermType::SecurityAdmin)?;
        self.alert_categories_fill()
    }

    /// FillGrids (the OrderBy calls in 24.3 discard their result, so the cache order stays).
    pub fn alert_categories_fill(&mut self) -> Result<AlertCategories> {
        let all = self.db.select::<AlertCategory>("", ())?;
        let (internal, custom) = all.into_iter().partition(|c| c.is_hq_category);
        Ok(AlertCategories { internal, custom })
    }

    /// The menu's "Alert Categories" log entry when the window closes.
    pub fn alert_categories_closed(&mut self) -> Result<()> {
        log(self, EnumPermType::SecurityAdmin, "Alert Categories")
    }

    /// Copy (an internal category) and Duplicate (a custom one): InsertCopyAlertCategory.
    pub fn alert_category_copy(&mut self, from: &AlertCategory) -> Result<i64> {
        let mut c = from.clone();
        c.is_hq_category = false;
        c.description.push_str("(Copy)");
        let links = self.db.select::<AlertCategoryLink>("WHERE AlertCategoryNum = ?", (from.alert_category_num,))?;
        c.alert_category_num = 0;
        self.db.insert(&mut c)?;
        for mut l in links {
            l.alert_category_num = c.alert_category_num;
            l.alert_category_link_num = 0;
            self.db.insert(&mut l)?;
        }
        signal(self, InvalidType::AlertCategories)?;
        signal(self, InvalidType::AlertCategoryLinks)?;
        Ok(c.alert_category_num)
    }

    pub fn alert_category_edit_open(&mut self, cat: &AlertCategory) -> Result<AlertCategoryEdit> {
        let hq = pref_bool(self, "DockPhonePanelShow")?;
        let types: Vec<(i64, &'static str)> = ALERT_TYPES.iter().filter(|t| hq || !t.2).map(|t| (t.0, t.1)).collect();
        let links_old = self.db.select::<AlertCategoryLink>("WHERE AlertCategoryNum = ?", (cat.alert_category_num,))?;
        let mut e = AlertCategoryEdit { cat: cat.clone(), description: cat.description.clone(), types, picked: vec![], links_old, read_only: cat.is_hq_category };
        e.reset_picks();
        Ok(e)
    }

    /// Save: the links synced (kept, new ones inserted in list order, unpicked deleted), the category updated.
    pub fn alert_category_save(&mut self, e: &AlertCategoryEdit) -> Result<()> {
        let picked: Vec<i64> = e.types.iter().zip(&e.picked).filter(|(_, p)| **p).map(|(t, _)| t.0).collect();
        for t in &picked {
            if !e.links_old.iter().any(|l| l.alert_type.0 == *t) {
                let mut l = AlertCategoryLink { alert_category_num: e.cat.alert_category_num, alert_type: AlertType(*t), ..Default::default() };
                self.db.insert(&mut l)?;
            }
        }
        let del: Vec<String> = e.links_old.iter().filter(|l| !picked.contains(&l.alert_type.0)).map(|l| l.alert_category_link_num.to_string()).collect();
        if !del.is_empty() {
            self.db.execute(&format!("DELETE FROM alertcategorylink WHERE AlertCategoryLinkNum IN ({})", del.join(",")), ())?;
        }
        let mut c = e.cat.clone();
        c.description = e.description.clone();
        self.db.update(&c, &e.cat)?;
        signal(self, InvalidType::AlertCategoryLinks)?;
        signal(self, InvalidType::AlertCategories)?;
        Ok(())
    }

    /// Delete after Yes (24.3 sends AlertCategories twice).
    pub fn alert_category_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM alertcategorylink WHERE AlertCategoryNum = ?", (num,))?;
        self.db.execute("DELETE FROM alertcategory WHERE AlertCategoryNum = ?", (num,))?;
        signal(self, InvalidType::AlertCategories)?;
        signal(self, InvalidType::AlertCategories)?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Code groups

pub fn code_group_fixed_desc(f: EnumCodeGroupFixed) -> &'static str {
    match f.0 {
        1 => "Bitewing",
        2 => "Pano/FMX",
        3 => "Exam",
        4 => "Perio Maintenance",
        5 => "Prophylaxis",
        6 => "SRP",
        7 => "Full Debridement",
        8 => "Fluoride",
        9 => "Sealant",
        _ => "None",
    }
}

fn cg_visible(c: &CodeGroup) -> bool {
    c.show_in_age_limit || !c.is_hidden
}

#[derive(Clone, Debug, Default)]
pub struct CodeGroups {
    pub list: Vec<CodeGroup>,
    old: Vec<CodeGroup>,
    pub show_hidden: bool,
    /// The grid's rows: indexes into `list`, after FillGrid.
    pub shown: Vec<usize>,
}

impl CodeGroups {
    /// FillGrid: UpdateItemOrder (visible first, then hidden), then the rows shown.
    pub fn fill(&mut self) {
        let mut order = 0;
        for c in self.list.iter_mut().filter(|c| cg_visible(c)) {
            c.item_order = order;
            order += 1;
        }
        for c in self.list.iter_mut().filter(|c| !cg_visible(c)) {
            c.item_order = order;
            order += 1;
        }
        self.list.sort_by_key(|c| c.item_order);
        self.shown = (0..self.list.len()).filter(|i| self.show_hidden || cg_visible(&self.list[*i])).collect();
    }

    pub fn cells(&self, i: usize) -> Vec<String> {
        let c = &self.list[i];
        let fixed = if c.code_group_fixed == EnumCodeGroupFixed::None { String::new() } else { code_group_fixed_desc(c.code_group_fixed).to_string() };
        vec![c.group_name.clone(), fixed, c.proc_codes.clone(), if c.is_hidden { "" } else { "X" }.into(), if c.show_in_age_limit { "X" } else { "" }.into()]
    }

    /// Up / Down on the grid row `row`: swaps ItemOrder with its neighbour; returns the row now selected.
    pub fn move_row(&mut self, row: usize, up: bool) -> std::result::Result<usize, String> {
        let n = self.shown.len();
        if row >= n || (up && row == 0) || (!up && row + 1 >= n) {
            return Ok(row);
        }
        let other = if up { row - 1 } else { row + 1 };
        let (a, b) = (self.shown[row], self.shown[other]);
        let (va, vb) = (cg_visible(&self.list[a]), cg_visible(&self.list[b]));
        if (up && !va && vb) || (!up && va && !vb) {
            return Err("Hidden CodeGroups cannot be ordered above visible codegroups.".into());
        }
        let t = self.list[a].item_order;
        self.list[a].item_order = self.list[b].item_order;
        self.list[b].item_order = t;
        let key = self.list[a].clone();
        self.list.sort_by_key(|c| c.item_order);
        self.fill();
        Ok(self.shown.iter().position(|i| self.list[*i].code_group_num == key.code_group_num && self.list[*i].group_name == key.group_name).unwrap_or(other))
    }
}

#[derive(Clone, Debug, Default)]
pub struct CodeGroupEdit {
    /// None for Add.
    pub index: Option<usize>,
    pub name: String,
    pub codes: String,
    pub show_freq: bool,
    pub show_age: bool,
    pub fixed: EnumCodeGroupFixed,
    pub fixed_choices: Vec<EnumCodeGroupFixed>,
}

/// GetProcCodesFromUI: split on commas, trimmed, distinct (case sensitive), blanks dropped.
pub fn code_group_codes(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for c in text.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().to_string()) {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out.retain(|x| !x.trim().is_empty());
    out
}

impl Session {
    pub fn code_groups_open(&mut self) -> Result<CodeGroups> {
        self.require(EnumPermType::Setup)?;
        let old = self.db.select::<CodeGroup>("ORDER BY ItemOrder", ())?;
        let mut v = CodeGroups { list: old.clone(), old, show_hidden: false, shown: vec![] };
        v.fill();
        Ok(v)
    }

    pub fn code_group_edit_open(&mut self, v: &CodeGroups, index: Option<usize>) -> CodeGroupEdit {
        let c = index.map(|i| v.list[i].clone()).unwrap_or_default();
        let in_use: Vec<EnumCodeGroupFixed> = v.list.iter().map(|x| x.code_group_fixed).filter(|f| *f != EnumCodeGroupFixed::None && *f != c.code_group_fixed).collect();
        let fixed_choices = (0..=9).map(EnumCodeGroupFixed).filter(|f| !in_use.contains(f)).collect();
        CodeGroupEdit { index, name: c.group_name.clone(), codes: c.proc_codes.clone(), show_freq: !c.is_hidden, show_age: c.show_in_age_limit, fixed: c.code_group_fixed, fixed_choices }
    }

    /// The edit window's Save (in memory until the list's Save).
    pub fn code_group_edit_save(&mut self, v: &mut CodeGroups, e: &CodeGroupEdit) -> Result<()> {
        if e.name.trim().is_empty() {
            return fail("Group Name is required.");
        }
        let mut c = e.index.map(|i| v.list[i].clone()).unwrap_or_default();
        c.code_group_fixed = e.fixed;
        c.group_name = e.name.clone();
        c.is_hidden = !e.show_freq;
        c.show_in_age_limit = e.show_age;
        c.proc_codes = code_group_codes(&e.codes).join(",");
        match e.index {
            Some(i) => v.list[i] = c,
            None => {
                if let Some(m) = v.list.iter().map(|x| x.item_order).max() {
                    c.item_order = m + 1;
                }
                v.list.push(c);
            }
        }
        v.fill();
        Ok(())
    }

    /// Save: CodeGroups.Sync (inserts, updates of changed rows, deletes), and the CodeGroups signal when anything changed.
    pub fn code_groups_save(&mut self, v: &CodeGroups) -> Result<()> {
        let mut changed = false;
        for c in &v.list {
            if c.code_group_num == 0 {
                let mut n = c.clone();
                self.db.insert(&mut n)?;
                changed = true;
            }
        }
        for c in v.list.iter().filter(|c| c.code_group_num != 0) {
            if let Some(o) = v.old.iter().find(|o| o.code_group_num == c.code_group_num) {
                if o != c {
                    self.db.update(c, o)?;
                    changed = true;
                }
            }
        }
        for o in &v.old {
            if !v.list.iter().any(|c| c.code_group_num == o.code_group_num) {
                self.db.execute("DELETE FROM codegroup WHERE CodeGroupNum = ?", (o.code_group_num,))?;
                changed = true;
            }
        }
        if changed {
            signal(self, InvalidType::CodeGroups)?;
        }
        Ok(())
    }

    pub fn code_groups_closed(&mut self) -> Result<()> {
        crate::setup_misc::setup_log(self, "Code Groups")
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Scheduled processes

/// ScheduledActionEnum: (stored name, description).
pub const SCHED_ACTIONS: &[(&str, &str)] = &[("RecallSync", "Recall Sync"), ("InsVerifyBatch", "Ins Verify Batch"), ("Statements", "Statements")];
/// FrequencyToRunEnum.
pub const SCHED_FREQS: &[(&str, &str)] = &[("Daily", "Daily")];

const SCHED_PREFS: [&str; 5] =
    ["InsBatchVerifyCheckAnnualMax", "InsBatchVerifyCheckDeductible", "InsBatchVerifyCreateAdjustments", "InsBatchVerifyChangeInsHist", "InsBatchVerifyChangeEffectiveDates"];

fn desc_of(list: &[(&'static str, &'static str)], stored: &str) -> String {
    list.iter().find(|x| x.0 == stored).map(|x| x.1.to_string()).unwrap_or_else(|| stored.to_string())
}

/// DateTime.ToShortTimeString (en-US): "8:05 AM".
pub fn short_time(t: NaiveDateTime) -> String {
    t.format("%-I:%M %p").to_string()
}

/// DateTime.ToString (en-US): "12/26/2026 8:05:00 AM".
pub fn long_date_time(t: NaiveDateTime) -> String {
    t.format("%-m/%-d/%Y %-I:%M:%S %p").to_string()
}

/// PIn.DateT of a time typed alone (DateTime.Parse): today at that time; None when it does not parse.
pub fn parse_time_today(text: &str, today: chrono::NaiveDate) -> Option<NaiveDateTime> {
    let t = text.trim().to_uppercase();
    if t.is_empty() {
        return None;
    }
    let (body, pm) = if let Some(b) = t.strip_suffix("PM") {
        (b.trim(), Some(true))
    } else if let Some(b) = t.strip_suffix("AM") {
        (b.trim(), Some(false))
    } else if let Some(b) = t.strip_suffix('P') {
        (b.trim(), Some(true))
    } else if let Some(b) = t.strip_suffix('A') {
        (b.trim(), Some(false))
    } else {
        (t.as_str(), None)
    };
    let parts: Vec<&str> = body.split(':').collect();
    if parts.is_empty() || parts.len() > 3 || (parts.len() == 1 && pm.is_none()) {
        return None;
    }
    let nums: Option<Vec<u32>> = parts.iter().map(|p| if p.is_empty() || p.len() > 2 { None } else { p.parse().ok() }).collect();
    let nums = nums?;
    let (mut h, m, s) = (nums[0], *nums.get(1).unwrap_or(&0), *nums.get(2).unwrap_or(&0));
    if let Some(pm) = pm {
        if h == 0 || h > 12 {
            return None;
        }
        h = match (h, pm) {
            (12, false) => 0,
            (12, true) => 12,
            (h, true) => h + 12,
            (h, false) => h,
        };
    }
    Some(today.and_time(NaiveTime::from_hms_opt(h, m, s)?))
}

#[derive(Clone, Debug, Default)]
pub struct SchedProcs {
    pub list: Vec<ScheduledProcess>,
    pub prefs: [bool; 5],
}

impl SchedProcs {
    pub fn cells(&self, i: usize) -> Vec<String> {
        let p = &self.list[i];
        let last = if p.last_ran_date_time.date().year_ce().1 > 1880 { long_date_time(p.last_ran_date_time) } else { String::new() };
        vec![desc_of(SCHED_ACTIONS, &p.scheduled_action), desc_of(SCHED_FREQS, &p.frequency_to_run), short_time(p.time_to_run), last]
    }
}

use chrono::Datelike;

#[derive(Clone, Debug, Default)]
pub struct SchedProcEdit {
    pub proc_: ScheduledProcess,
    old: ScheduledProcess,
    pub is_new: bool,
    /// Index into SCHED_ACTIONS / SCHED_FREQS, None when nothing picked.
    pub action: Option<usize>,
    pub freq: Option<usize>,
    pub time: String,
}

impl Session {
    pub fn sched_procs_open(&mut self) -> Result<SchedProcs> {
        let mut prefs = [false; 5];
        for (i, p) in SCHED_PREFS.iter().enumerate() {
            prefs[i] = pref_bool(self, p)?;
        }
        Ok(SchedProcs { list: self.db.select::<ScheduledProcess>("", ())?, prefs })
    }

    pub fn sched_procs_refresh(&mut self, v: &mut SchedProcs) -> Result<()> {
        v.list = self.db.select::<ScheduledProcess>("", ())?;
        Ok(())
    }

    /// FormClosing: the five batch-verify preferences, and the Prefs signal when one changed.
    pub fn sched_procs_closed(&mut self, v: &SchedProcs) -> Result<()> {
        let mut changed = false;
        for (i, p) in SCHED_PREFS.iter().enumerate() {
            changed |= pref_update(self, p, if v.prefs[i] { "1" } else { "0" })?;
        }
        if changed {
            signal(self, InvalidType::Prefs)?;
        }
        Ok(())
    }

    pub fn sched_proc_edit_open(&mut self, p: Option<&ScheduledProcess>) -> SchedProcEdit {
        match p {
            Some(p) => SchedProcEdit {
                proc_: p.clone(),
                old: p.clone(),
                is_new: false,
                action: SCHED_ACTIONS.iter().position(|x| x.0 == p.scheduled_action),
                freq: SCHED_FREQS.iter().position(|x| x.0 == p.frequency_to_run),
                time: short_time(p.time_to_run),
            },
            None => SchedProcEdit { is_new: true, ..Default::default() },
        }
    }

    /// Save: the checks, the identical-schedule check, then the insert or update.
    pub fn sched_proc_save(&mut self, e: &mut SchedProcEdit) -> Result<()> {
        let Some(a) = e.action else { return fail("A Scheduled Action must be selected.") };
        let Some(f) = e.freq else { return fail("A Frequency for the action must be selected.") };
        let today = self.db.now()?.date();
        let Some(t) = parse_time_today(&e.time, today) else { return fail("A valid time to run must be entered.") };
        // ValidTime reformats the box as a short time on leaving it, so seconds are dropped.
        let t = t.date().and_hms_opt(chrono::Timelike::hour(&t), chrono::Timelike::minute(&t), 0).unwrap_or(t);
        e.proc_.scheduled_action = SCHED_ACTIONS[a].0.into();
        e.proc_.frequency_to_run = SCHED_FREQS[f].0.into();
        e.proc_.time_to_run = t;
        let same = e.proc_.scheduled_process_num == e.old.scheduled_process_num
            && e.proc_.scheduled_action == e.old.scheduled_action
            && e.proc_.time_to_run.time() == e.old.time_to_run.time()
            && e.proc_.frequency_to_run == e.old.frequency_to_run;
        if !same {
            let n = self.db.rows(
                "SELECT COUNT(*) FROM scheduledprocess WHERE ScheduledAction=? AND FrequencyToRun=? AND TIME(TimeToRun)=TIME(?)",
                (e.proc_.scheduled_action.clone(), e.proc_.frequency_to_run.clone(), t.format("%Y-%m-%d %H:%M:%S").to_string()),
            )?[0][0]
                .as_i64();
            if n > 0 {
                return fail("There is an identical Action already scheduled for that time and frequency.");
            }
        }
        if e.is_new {
            self.db.insert(&mut e.proc_)?;
        } else {
            self.db.update(&e.proc_, &e.old)?;
        }
        Ok(())
    }

    /// Delete after OK (a new process just closes).
    pub fn sched_proc_delete(&mut self, e: &SchedProcEdit) -> Result<()> {
        if !e.is_new {
            self.db.execute("DELETE FROM scheduledprocess WHERE ScheduledProcessNum = ?", (e.old.scheduled_process_num,))?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Printers

/// PrintSituation: (value, description), in FormPrinterSetup's row order.
pub const PRINT_SITS: &[(i32, &str)] = &[
    (0, "Default"),
    (8, "Appointments"),
    (3, "Claims"),
    (6, "Labels - Sheet"),
    (2, "Labels - Single"),
    (7, "Postcards"),
    (5, "Rx's"),
    (9, "Controlled Rx's"),
    (11, "Multi Rx's"),
    (1, "Statements"),
    (4, "Treatment Plans and Perio"),
    (10, "Receipts"),
];

pub fn print_sit_desc(sit: i32) -> &'static str {
    PRINT_SITS.iter().find(|x| x.0 == sit).map_or("", |x| x.1)
}

#[derive(Clone, Debug, Default)]
pub struct PrinterSetup {
    pub simple: bool,
    simple_old: bool,
    /// One per situation shown; a situation with no row has PrinterNum 0.
    pub rows: Vec<Printer>,
}

impl PrinterSetup {
    pub fn cells(&self, i: usize) -> Vec<String> {
        let p = &self.rows[i];
        let mut c = vec![print_sit_desc(p.print_sit).to_string()];
        if p.printer_num != 0 {
            c.push(p.printer_name.clone());
            c.push(if p.display_prompt { "X" } else { "" }.into());
            c.push(if p.is_virtual_printer { "X" } else { "" }.into());
            c.push(p.file_extension.clone());
        } else {
            c.extend([String::new(), String::new(), String::new(), String::new()]);
        }
        c
    }

    /// Save's question: the simple box newly checked.
    pub fn needs_confirm(&self) -> bool {
        self.simple && !self.simple_old
    }
}

/// FormPrinterEdit.
#[derive(Clone, Debug, Default)]
pub struct PrinterEdit {
    pub sit: i32,
    /// "Windows default" (Default) or "default", then the installed printers; the index picked.
    pub choices: Vec<String>,
    pub picked: usize,
    pub prompt: bool,
    pub is_virtual: bool,
    pub extension: String,
}

impl Session {
    pub fn printers_open(&mut self) -> Result<PrinterSetup> {
        self.require(EnumPermType::PrinterSetup)?;
        let simple = pref_bool(self, "EasyHidePrinters")?;
        let mut v = PrinterSetup { simple, simple_old: simple, rows: vec![] };
        self.printers_fill(&mut v)?;
        Ok(v)
    }

    /// FillGrid: the local computer's row for each situation (only Default when simple).
    pub fn printers_fill(&mut self, v: &mut PrinterSetup) -> Result<()> {
        let comp = self.db.rows("SELECT ComputerNum FROM computer WHERE CompName = ?", (computer_name(),))?.first().map(|r| r[0].as_i64());
        let mine = match comp {
            Some(c) => self.db.select::<Printer>("WHERE ComputerNum = ?", (c,))?,
            None => vec![],
        };
        v.rows = PRINT_SITS
            .iter()
            .filter(|s| !v.simple || s.0 == 0)
            .map(|s| mine.iter().find(|p| p.print_sit == s.0).cloned().unwrap_or(Printer { print_sit: s.0, ..Default::default() }))
            .collect();
        Ok(())
    }

    pub fn printer_edit_open(&mut self, p: &Printer, installed: &[String]) -> PrinterEdit {
        let mut choices = vec![if p.print_sit == 0 { "Windows default" } else { "default" }.to_string()];
        choices.extend(installed.iter().cloned());
        let picked = installed.iter().position(|x| *x == p.printer_name).map_or(0, |i| i + 1);
        PrinterEdit { sit: p.print_sit, choices, picked, prompt: p.display_prompt, is_virtual: p.is_virtual_printer, extension: p.file_extension.clone() }
    }

    /// FormPrinterEdit's Save: Printers.PutForSit, then the Computers signal.
    pub fn printer_edit_save(&mut self, e: &PrinterEdit) -> Result<()> {
        let name = if e.picked > 0 { e.choices[e.picked].clone() } else { String::new() };
        self.printer_put_for_sit(e.sit, &computer_name(), &name, e.prompt, e.is_virtual, &e.extension)?;
        signal(self, InvalidType::Computers)
    }

    /// Printers.PutForSit: no row when nothing is set, else insert or update this computer's row.
    pub fn printer_put_for_sit(&mut self, sit: i32, comp_name: &str, name: &str, prompt: bool, is_virtual: bool, ext: &str) -> Result<()> {
        let Some(comp) = self.db.rows("SELECT ComputerNum FROM computer WHERE CompName = ?", (comp_name.to_string(),))?.first().map(|r| r[0].as_i64()) else {
            return Ok(());
        };
        let existing = self.db.select::<Printer>("WHERE PrintSit = ? AND ComputerNum = ?", (sit, comp))?.into_iter().next();
        if name.is_empty() && !prompt && !is_virtual {
            if let Some(p) = existing {
                self.db.execute("DELETE FROM printer WHERE PrinterNum = ?", (p.printer_num,))?;
            }
        } else if let Some(p) = existing {
            let mut n = p.clone();
            n.printer_name = name.into();
            n.display_prompt = prompt;
            n.is_virtual_printer = is_virtual;
            n.file_extension = ext.into();
            self.db.update(&n, &p)?;
        } else {
            let mut n = Printer { computer_num: comp, print_sit: sit, printer_name: name.into(), display_prompt: prompt, is_virtual_printer: is_virtual, file_extension: ext.into(), ..Default::default() };
            self.db.insert(&mut n)?;
        }
        Ok(())
    }

    /// Save (after Yes to the simple-mode warning when it applies): ClearAll and the Default row when simple was newly
    /// checked, the Computers signal, EasyHidePrinters.
    pub fn printers_save(&mut self, v: &PrinterSetup) -> Result<()> {
        if v.needs_confirm() {
            self.db.execute("DELETE FROM printer", ())?;
            let comps = self.db.rows("SELECT ComputerNum FROM computer", ())?;
            for c in comps {
                let mut p = Printer { computer_num: c[0].as_i64(), print_sit: 0, display_prompt: true, ..Default::default() };
                self.db.insert(&mut p)?;
            }
            if let Some(d) = v.rows.iter().find(|p| p.print_sit == 0) {
                let (name, virt, ext) = (d.printer_name.clone(), d.is_virtual_printer, d.file_extension.clone());
                self.printer_put_for_sit(0, &computer_name(), &name, true, virt, &ext)?;
            }
        }
        signal(self, InvalidType::Computers)?;
        if v.simple != v.simple_old {
            pref_update(self, "EasyHidePrinters", if v.simple { "1" } else { "0" })?;
            signal(self, InvalidType::Prefs)?;
        }
        Ok(())
    }

    /// The menu's "Printers" entry when the window closes.
    pub fn printers_closed(&mut self) -> Result<()> {
        log(self, EnumPermType::PrinterSetup, "Printers")
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Badges, Add User, Choose Database, User Email Address

/// Security > Add User's start.
pub enum AddUserStart {
    Edit(Box<crate::setup_security::UserEdit>),
    /// "Default user group is not set..." with Yes opening Global Security Settings (SecurityAdmin).
    AskGlobal,
    Notice(String),
}

impl Session {
    /// Security > Badges: BadgeIdEdit, then the users not hidden (by name).
    pub fn badge_users(&mut self) -> Result<Vec<Userod>> {
        self.require(EnumPermType::BadgeIdEdit)?;
        Ok(self.db.select::<Userod>("WHERE IsHidden = 0 ORDER BY UserName", ())?)
    }

    /// FrmBadgeEdit's Save.
    pub fn badge_save(&mut self, user_num: i64, badge: &str) -> Result<()> {
        let old = self.db.select_one::<Userod>(user_num)?.ok_or_else(|| Error("The user was not found.".into()))?;
        let mut u = old.clone();
        u.badge_id = badge.into();
        self.db.update(&u, &old)?;
        log(self, EnumPermType::BadgeIdEdit, &format!("The BadgeId for {} was edited.", u.user_name))?;
        signal(self, InvalidType::Security)
    }

    /// menuItemSecurityAddUser_Click.
    pub fn security_add_user_open(&mut self) -> Result<AddUserStart> {
        let add = self.has_permission(EnumPermType::AddNewUser)?;
        let admin = self.has_permission(EnumPermType::SecurityAdmin)?;
        if !add && !admin {
            return Ok(AddUserStart::Notice("Not authorized to add a new user.".into()));
        }
        let def: i64 = self.db.pref("DefaultUserGroup")?.and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        if def == 0 {
            if admin {
                return Ok(AddUserStart::AskGlobal);
            }
            return Ok(AddUserStart::Notice(
                "Default user group is not set.  A user with the SecurityAdmin permission must set a default user group.  To view the default user group, in the Main Menu, click Setup, Security, Security Settings, Global Security Settings.".into(),
            ));
        }
        let mut e = self.security_user_open(None)?;
        e.from_add_user = true;
        e.add_user_admin = admin;
        if e.groups.iter().any(|g| g.user_group_num == def) {
            e.selected_groups = vec![def];
        }
        if !admin {
            e.user.is_password_reset_required = true;
        }
        Ok(AddUserStart::Edit(Box::new(e)))
    }

    /// File > Choose Database: ChooseDatabase, and its log entry made before the window opens.
    pub fn choose_database_open(&mut self) -> Result<()> {
        self.require(EnumPermType::ChooseDatabase)?;
        log(self, EnumPermType::ChooseDatabase, "")
    }

    /// File > User Email Address: the user's own address (EmailAddresses.GetForUserDb), or a new one for the user.
    pub fn user_email_address_open(&mut self) -> Result<crate::billing_setup::EmailAddressEdit> {
        let un = self.user.user_num;
        let existing = self.db.select::<EmailAddress>("WHERE UserNum = ?", (un,))?.into_iter().next();
        let mut e = match &existing {
            Some(a) => self.email_address_edit_open(Some(a))?,
            None => {
                let mut e = self.email_address_edit_open(None)?;
                e.address.user_num = un;
                e.user = self.db.select_one::<Userod>(un)?;
                e
            }
        };
        // Not opened from the email setup: no Pick User button.
        e.pick_user = false;
        Ok(e)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Data paths

#[derive(Clone, Debug, Default)]
pub struct DataPaths {
    /// Setup permission (Save is disabled without it).
    pub can_save: bool,
    pub doc_path: String,
    pub multiple: bool,
    /// The server override row's label and path; None when there are no replication servers.
    pub server: Option<(String, String)>,
    server_old: String,
    pub local_path: String,
    local_old: String,
    pub export_path: String,
    pub letter_path: String,
    /// DataStorageType: 0 in database, 1 A to Z folder, 2 Dropbox, 3 SFTP.
    pub storage: i64,
    storage_old: i64,
    /// Switching away from database storage was confirmed.
    pub verified_leave_db: bool,
}

impl DataPaths {
    /// The database radio button shows only while images are kept in the database.
    pub fn show_db_radio(&self) -> bool {
        self.storage_old == 0
    }

    /// radioUseFolder: the question first when images were in the database (true = ask).
    pub fn needs_leave_db_question(&self) -> bool {
        self.storage_old == 0 && !self.verified_leave_db
    }

    /// IsPathInList (case sensitive).
    pub fn path_in_list(&self, path: &str) -> bool {
        self.doc_path.split(';').any(|p| p == path)
    }
}

/// FileAtoZ.GetValidPathFromString: the first of the ';' paths with an "A" folder.
pub fn valid_atoz_path(paths: &str) -> Option<String> {
    paths.split(';').find(|p| std::path::Path::new(&crate::images::combine(&[p, "A"])).is_dir()).map(str::to_string)
}

impl Session {
    pub fn data_paths_open(&mut self) -> Result<DataPaths> {
        let can_save = self.has_permission(EnumPermType::Setup)?;
        let doc_path = self.db.pref("DocPath")?.unwrap_or_default();
        let servers = self.db.rows("SELECT COUNT(*) FROM replicationserver", ())?[0][0].as_i64();
        let server = if servers == 0 {
            None
        } else {
            let id = self.db.rows("SHOW VARIABLES LIKE 'server_id'", ())?.first().map(|r| r[1].as_str().trim().parse::<i64>().unwrap_or(0)).unwrap_or(0);
            let path = self.db.select::<ReplicationServer>("WHERE ServerId = ?", (id,))?.into_iter().next().map(|r| r.ato_zpath).unwrap_or_default();
            Some((format!("Path override for this server.  Server id = {id}"), path))
        };
        let local = self.db.select::<ComputerPref>("WHERE ComputerName = ?", (computer_name(),))?.into_iter().next().map(|c| c.ato_zpath).unwrap_or_default();
        let storage = self.db.pref("AtoZfolderUsed")?.and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        Ok(DataPaths {
            can_save,
            multiple: doc_path.contains(';'),
            doc_path,
            server_old: server.as_ref().map(|s| s.1.clone()).unwrap_or_default(),
            server,
            local_old: local.clone(),
            local_path: local,
            export_path: self.db.pref("ExportPath")?.unwrap_or_default(),
            letter_path: self.db.pref("LetterMergePath")?.unwrap_or_default(),
            storage,
            storage_old: storage,
            verified_leave_db: false,
        })
    }

    /// Save: the A to Z folder checks, the four preferences, this computer's and this server's overrides, the log entry.
    pub fn data_paths_save(&mut self, v: &DataPaths) -> Result<()> {
        if v.storage == 2 || v.storage == 3 {
            return fail("Images kept in cloud storage (Dropbox or SFTP) are not built yet in this program.");
        }
        if v.storage == 1 {
            let server = v.server.as_ref().map(|s| s.1.clone()).unwrap_or_default();
            if !v.local_path.is_empty() {
                if valid_atoz_path(&v.local_path).is_none() {
                    return fail("The path override for this computer is invalid.  The folder must exist and must contain all 26 A through Z folders.");
                }
            } else if !server.is_empty() {
                if valid_atoz_path(&server).is_none() {
                    return fail("The path override for this server is invalid.  The folder must exist and must contain all 26 A through Z folders.");
                }
            } else if valid_atoz_path(&v.doc_path).is_none() {
                return fail("The path is invalid.  The folder must exist and must contain all 26 A through Z folders.");
            }
        }
        let mut changed = false;
        changed |= pref_update(self, "AtoZfolderUsed", &v.storage.to_string())?;
        changed |= pref_update(self, "DocPath", &v.doc_path)?;
        changed |= pref_update(self, "ExportPath", &v.export_path)?;
        changed |= pref_update(self, "LetterMergePath", &v.letter_path)?;
        if changed {
            signal(self, InvalidType::Prefs)?;
        }
        if v.local_path != v.local_old {
            match self.db.select::<ComputerPref>("WHERE ComputerName = ?", (computer_name(),))?.into_iter().next() {
                Some(old) => {
                    let mut n = old.clone();
                    n.ato_zpath = v.local_path.clone();
                    self.db.update(&n, &old)?;
                }
                None => {
                    // ComputerPrefs.GetForLocalComputer's defaults.
                    let mut n = ComputerPref {
                        computer_name: computer_name(),
                        sensor_type: "D".into(),
                        sensor_exposure: 1,
                        task_x: 900,
                        task_y: 625,
                        scan_doc_resolution: 150,
                        scan_doc_quality: 40,
                        graphics_simple: DrawingMode::DirectX,
                        ato_zpath: v.local_path.clone(),
                        ..Default::default()
                    };
                    self.db.insert(&mut n)?;
                }
            }
        }
        if let Some((_, path)) = &v.server {
            if *path != v.server_old {
                let id = self.db.rows("SHOW VARIABLES LIKE 'server_id'", ())?.first().map(|r| r[1].as_str().trim().parse::<i64>().unwrap_or(0)).unwrap_or(0);
                if let Some(old) = self.db.select::<ReplicationServer>("WHERE ServerId = ?", (id,))?.into_iter().next() {
                    let mut n = old.clone();
                    n.ato_zpath = path.clone();
                    self.db.update(&n, &old)?;
                    signal(self, InvalidType::ReplicationServers)?;
                }
            }
        }
        crate::setup_misc::setup_log(self, "Data Path")
    }
}
