//! The main window's everyday pieces: the Select Patient button's drop-down (PatientL: the last five patients and
//! the family), Patient Popups (FormPopupsForFam, FrmPopupEdit, FrmPopupAudit, FormPopupDisplay and the popups
//! FillPatientButton shows when a patient is selected), the Tasks button's counts (RefreshTasksNotification) and the
//! Alerts menu (CheckAlerts, AddAlertsToMenu, FormAlerts and its actions).
use crate::format::{name_lf, short_date, short_time};
use crate::{Result, Session};
use cd_model::*;
use chrono::{Duration, NaiveDateTime};

// ---------------------------------------------------------------------------------------------------------------
// The Select Patient drop-down

/// PatientL._listPatientsLastFive: the patients selected most recently, newest first, each with the name it had
/// when it was added (24.3 keeps the Patient object and names it with GetNameLF).
#[derive(Clone, Debug, Default)]
pub struct PatHistory {
    pats: Vec<(i64, String)>,
}

/// One item of the drop-down: a patient to select, the separator, or the FAMILY heading (no event attached).
#[derive(Clone, Debug, PartialEq)]
pub enum PatMenuItem {
    Pat(i64, String),
    Separator,
    Family,
}

impl PatHistory {
    /// AddPatsToMenu: true when the patient is not the first of the list (the patient changed); it then moves to the
    /// front and the list keeps five.
    pub fn add(&mut self, p: &Patient) -> bool {
        if p.pat_num == 0 {
            return false;
        }
        if self.pats.first().is_some_and(|x| x.0 == p.pat_num) {
            return false;
        }
        self.pats.retain(|x| x.0 != p.pat_num);
        self.pats.insert(0, (p.pat_num, name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)));
        self.pats.truncate(5);
        true
    }
    /// RemoveFromMenu: Delete Patient.
    pub fn remove(&mut self, pat_num: i64) {
        self.pats.retain(|x| x.0 != pat_num);
    }
    /// RemoveAllFromMenu: log off.
    pub fn clear(&mut self) {
        self.pats.clear();
    }
    pub fn pat_nums(&self) -> Vec<i64> {
        self.pats.iter().map(|x| x.0).collect()
    }
    /// AddFamilyToMenu: the last five, a separator, FAMILY, then the current patient's family (none when no patient).
    /// Empty when there is no history and no patient.
    pub fn menu(&self, pat_num: i64, family: &[Patient]) -> Vec<PatMenuItem> {
        if self.pats.is_empty() && pat_num == 0 {
            return vec![];
        }
        let mut out: Vec<PatMenuItem> = self.pats.iter().map(|(n, name)| PatMenuItem::Pat(*n, name.clone())).collect();
        out.push(PatMenuItem::Separator);
        out.push(PatMenuItem::Family);
        if pat_num != 0 {
            for p in family {
                out.push(PatMenuItem::Pat(p.pat_num, name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)));
            }
        }
        out
    }
}

impl Session {
    /// Patients.GetFamily: the family with the guarantor first, then by birthdate (deleted members included).
    pub fn main_family(&mut self, pat_num: i64) -> Result<Vec<Patient>> {
        if pat_num == 0 {
            return Ok(vec![]);
        }
        Ok(self.db.query_text::<Patient>(&format!(
            "SELECT DISTINCT f.* FROM patient p INNER JOIN patient f ON f.Guarantor=p.Guarantor WHERE p.PatNum IN ({pat_num}) \
             ORDER BY CASE WHEN f.Guarantor != f.PatNum THEN 1 ELSE 0 END, f.Birthdate"
        ))?)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Popups

/// FormOpenDental._listPopupEvents: popups put off on this workstation (FormPopupDisplay's MinutesDisabled), and when
/// each was last viewed.
#[derive(Clone, Debug, Default)]
pub struct PopupEvents {
    pub events: Vec<PopupEvent>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PopupEvent {
    pub popup_num: i64,
    pub disable_until: NaiveDateTime,
    pub last_viewed: NaiveDateTime,
}

impl PopupEvents {
    /// The popup was shown and put off for `minutes` (FillPatientButton after FormPopupDisplay).
    pub fn put_off(&mut self, popup_num: i64, minutes: i64) {
        let n = chrono::Local::now().naive_local();
        self.events.push(PopupEvent { popup_num, disable_until: n + Duration::minutes(minutes), last_viewed: n });
        // PopupEvent.CompareTo: by DateTimeDisableUntil.
        self.events.sort_by_key(|e| e.disable_until);
    }
    fn drop_expired(&mut self) {
        let n = chrono::Local::now().naive_local();
        self.events.retain(|e| e.disable_until >= n);
    }
    fn is_put_off(&self, popup_num: i64) -> bool {
        self.events.iter().any(|e| e.popup_num == popup_num)
    }
    pub fn last_viewed(&self, popup_num: i64) -> Option<NaiveDateTime> {
        self.events.iter().find(|e| e.popup_num == popup_num).map(|e| e.last_viewed).filter(|d| chrono::Datelike::year(d) > 1880)
    }
}

/// EnumPopupLevel 3: the dummy level FormPopupsForFam gives PopUpThenDisable10Min automations.
pub const POPUP_LEVEL_AUTOMATION: i64 = 3;

/// One row of FormPopupsForFam.
#[derive(Clone, Debug, PartialEq)]
pub struct PopupRow {
    pub popup: Popup,
    pub patient: String,
    pub level: String,
    pub disabled: String,
    pub last_viewed: String,
    /// Only with Show Deleted.
    pub deleted: String,
    pub message: String,
}

/// FormPopupDisplay: the popup and what the window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct PopupShow {
    pub popup: Popup,
    pub text: String,
    pub user: String,
    pub created: String,
    pub edited: String,
    /// The note can be changed (the popup's own user, or PopupEdit).
    pub editable: bool,
}

/// FrmPopupEdit.
#[derive(Clone, Debug, PartialEq)]
pub struct PopupEdit {
    pub popup: Popup,
    pub is_new: bool,
    pub patient: String,
    pub user: String,
    pub created: String,
    pub edited: String,
    pub disabled_text: String,
    /// The levels offered (Patient, Family, and SuperFamily for a super family member or a super family popup).
    pub levels: Vec<&'static str>,
    pub level: usize,
    pub description: String,
    pub editable: bool,
    /// "Some fields disabled due to lack of Edit Popup permission."
    pub no_perms: bool,
    pub audit_visible: bool,
}

/// FrmPopupAudit's rows: Create Date, Edit Date, Level, Disabled, Popup Message, and each archive with the edit date
/// FrmPopupEdit shows for it.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditRow {
    pub cells: [String; 5],
    pub popup: Popup,
    pub last_edit: Option<NaiveDateTime>,
}

pub fn level_name(level: i64) -> &'static str {
    match level {
        0 => "Patient",
        1 => "Family",
        2 => "SuperFamily",
        _ => "Automation",
    }
}

fn short_dt(d: NaiveDateTime) -> String {
    format!("{} {}", short_date(d.date()), short_time(d))
}

fn is_disabled(p: &Popup, n: NaiveDateTime) -> bool {
    chrono::Datelike::year(&p.date_time_disabled) > 1 && p.date_time_disabled < n
}

/// TimeSpan.Parse with the invariant culture: "d", "hh:mm", "hh:mm:ss", "d.hh:mm[:ss]" (fractions ignored).
pub fn parse_timespan(text: &str) -> Option<Duration> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let neg = t.starts_with('-');
    let t = t.trim_start_matches('-');
    let (days, rest) = match (t.find('.'), t.find(':')) {
        (Some(d), Some(c)) if d < c => (t[..d].parse::<i64>().ok()?, &t[d + 1..]),
        (_, None) => return Some(Duration::days(t.parse::<i64>().ok()?) * if neg { -1 } else { 1 }),
        _ => (0, t),
    };
    let parts: Vec<&str> = rest.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let h: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let s: f64 = if parts.len() == 3 { parts[2].parse().ok()? } else { 0.0 };
    if h > 23 || m > 59 || s >= 60.0 {
        return None;
    }
    let d = Duration::days(days) + Duration::hours(h) + Duration::minutes(m) + Duration::seconds(s as i64);
    Some(if neg { -d } else { d })
}

impl Session {
    fn user_name_or_unknown(&mut self, user_num: i64) -> Result<String> {
        Ok(match self.db.select_one::<Userod>(user_num)? {
            Some(u) => u.user_name,
            None => format!("Unknown({user_num})"),
        })
    }

    /// Popups.GetForPatient: the active popups for the patient: its own, its family's family-level ones and its super
    /// family's super-family-level ones; not archived, not disabled yet.
    pub fn popups_for_patient(&mut self, p: &Patient) -> Result<Vec<Popup>> {
        if p.pat_num == 0 {
            return Ok(vec![]);
        }
        let fam: Vec<i64> = self.db.rows("SELECT PatNum FROM patient WHERE Guarantor IN (?)", (p.guarantor,))?.iter().map(|r| r[0].as_i64()).filter(|n| *n != p.pat_num).collect();
        let sup: Vec<i64> = if p.super_family > 0 {
            self.db.rows("SELECT PatNum FROM patient WHERE SuperFamily IN (?)", (p.super_family,))?.iter().map(|r| r[0].as_i64()).filter(|n| *n != p.pat_num).collect()
        } else {
            vec![]
        };
        let n = self.db.now()?;
        let mut sql = format!(
            "SELECT * FROM popup WHERE (DateTimeDisabled>'{}' OR DateTimeDisabled='0001-01-01 00:00:00') AND IsArchived=0 AND (PatNum={}",
            n.format("%Y-%m-%d %H:%M:%S"),
            p.pat_num
        );
        let join = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        if !fam.is_empty() {
            sql += &format!(" OR (PatNum IN ({}) AND PopupLevel={})", join(&fam), EnumPopupLevel::Family.0);
        }
        if !sup.is_empty() {
            sql += &format!(" OR (PatNum IN ({}) AND PopupLevel={})", join(&sup), EnumPopupLevel::SuperFamily.0);
        }
        sql += ")";
        Ok(self.db.query_text::<Popup>(&sql)?)
    }

    /// FillPatientButton's popups for a newly selected patient: expired put-offs dropped, then the patient's popups
    /// not put off, in order (each shows in its own FormPopupDisplay).
    pub fn popups_to_show(&mut self, events: &mut PopupEvents, p: &Patient) -> Result<Vec<PopupShow>> {
        events.drop_expired();
        let mut out = vec![];
        for pop in self.popups_for_patient(p)? {
            if events.is_put_off(pop.popup_num) {
                continue;
            }
            out.push(self.popup_display(pop)?);
        }
        Ok(out)
    }

    /// FormPopupDisplay_Load.
    pub fn popup_display(&mut self, pop: Popup) -> Result<PopupShow> {
        let text = pop.description.replace("\r\n", "\n").replace('\n', "\r\n");
        let user = if pop.user_num != 0 { self.user_name_or_unknown(pop.user_num)? } else { String::new() };
        let created = if chrono::Datelike::year(&pop.date_time_entry) > 1880 { short_dt(pop.date_time_entry) } else { String::new() };
        let last = self.popup_last_edit(pop.popup_num)?;
        let edited = last.map(short_dt).unwrap_or_default();
        let editable = pop.user_num == self.user.user_num || self.has_permission(EnumPermType::PopupEdit)?;
        Ok(PopupShow { popup: pop, text, user, created, edited, editable })
    }

    /// Popups.GetLastEditDateTimeForPopup: the newest archive's entry time.
    pub fn popup_last_edit(&mut self, popup_num: i64) -> Result<Option<NaiveDateTime>> {
        let r = self.db.rows("SELECT DateTimeEntry FROM popup WHERE PopupNumArchive = ? ORDER BY DateTimeEntry DESC LIMIT 1", (popup_num,))?;
        Ok(r.first().map(|r| r[0].as_date_time()).filter(|d| chrono::Datelike::year(d) > 1880))
    }

    /// FormPopupDisplay's Save. `confirmed` is the answer to "Save changes to note?" when the note changed. Returns
    /// the minutes it is put off for (10 when the note is unchanged, else 0).
    pub fn popup_display_save(&mut self, show: &PopupShow, text: &str, confirmed: bool) -> Result<i64> {
        if show.popup.description.replace('\r', "") != text.replace('\r', "") {
            if confirmed {
                let mut archive = show.popup.clone();
                archive.is_archived = true;
                archive.popup_num_archive = show.popup.popup_num;
                self.db.insert(&mut archive)?;
                let old = show.popup.clone();
                let mut p = show.popup.clone();
                p.description = text.to_string();
                p.user_num = self.user.user_num;
                self.db.update(&p, &old)?;
            }
            return Ok(0);
        }
        Ok(10)
    }

    /// Popups.GetForFamily / GetDeletedForFamily, then FormPopupsForFam's dummy automation rows and sorting.
    pub fn popups_family_rows(&mut self, p: &Patient, show_deleted: bool, events: &PopupEvents) -> Result<Vec<PopupRow>> {
        let fam_sub = format!("PatNum IN (SELECT PatNum FROM patient WHERE Guarantor = {})", p.guarantor);
        let sup_sub = format!("PatNum IN (SELECT PatNum FROM patient WHERE SuperFamily = {})", p.super_family);
        let sql = if show_deleted {
            // 24.3's query: "... OR ... AND PopupNumArchive = 0", with AND binding to the super family part only.
            let mut s = format!("SELECT * FROM popup WHERE {fam_sub} ");
            if p.super_family != 0 {
                s += &format!("OR {sup_sub} ");
            }
            s + "AND PopupNumArchive = 0 ORDER BY PopupLevel DESC, PatNum"
        } else {
            let mut s = format!("SELECT * FROM popup WHERE ({fam_sub} ");
            if p.super_family != 0 {
                s += &format!("OR {sup_sub} ");
            }
            s + ") AND IsArchived = 0 ORDER BY PopupLevel DESC, PatNum"
        };
        let mut pops = self.db.query_text::<Popup>(&sql)?;
        let fam_nums: Vec<i64> = self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = ?", (p.guarantor,))?.iter().map(|r| r[0].as_i64()).collect();
        // The PopUpThenDisable10Min automations blocked for someone in this family.
        let autos = self.db.select::<Automation>("", ())?;
        for (auto_num, pat, until) in crate::automation::blocked_snapshot() {
            let g = self.db.rows("SELECT Guarantor FROM patient WHERE PatNum = ?", (pat,))?.first().map(|r| r[0].as_i64());
            let same = match g {
                Some(g) => self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = ?", (g,))?.iter().any(|r| r[0].as_i64() == p.pat_num),
                None => false,
            };
            if !same {
                continue;
            }
            let Some(a) = autos.iter().find(|a| a.automation_num == auto_num) else { continue };
            pops.push(Popup {
                popup_num: auto_num,
                pat_num: pat,
                popup_level: EnumPopupLevel(POPUP_LEVEL_AUTOMATION),
                date_time_entry: until - Duration::minutes(10),
                description: a.message_content.clone(),
                ..Default::default()
            });
        }
        // OrderByDescending(level), ThenByDescending(the patient's own), ThenBy(PatNum): stable.
        pops.sort_by(|a, b| b.popup_level.0.cmp(&a.popup_level.0).then((b.pat_num == p.pat_num).cmp(&(a.pat_num == p.pat_num))).then(a.pat_num.cmp(&b.pat_num)));
        let n = self.db.now()?;
        let (mut pat, mut hidden, mut auto, mut d_pat, mut d_hidden, mut d_auto) = (vec![], vec![], vec![], vec![], vec![], vec![]);
        for x in pops {
            let off = chrono::Datelike::year(&x.date_time_disabled) > 1 && x.date_time_disabled < n;
            if x.popup_level.0 == POPUP_LEVEL_AUTOMATION {
                if off { d_auto.push(x) } else { auto.push(x) }
            } else if x.pat_num == p.pat_num || x.popup_level == EnumPopupLevel::SuperFamily || (fam_nums.contains(&x.pat_num) && x.popup_level == EnumPopupLevel::Family) {
                if off { d_pat.push(x) } else { pat.push(x) }
            } else if off {
                d_hidden.push(x)
            } else {
                hidden.push(x)
            }
        }
        let mut all = pat;
        all.extend(hidden);
        all.extend(auto);
        all.extend(d_pat);
        all.extend(d_hidden);
        all.extend(d_auto);
        all.retain(|x| x.popup_level.0 != POPUP_LEVEL_AUTOMATION || autos.iter().any(|a| a.automation_num == x.popup_num));
        let mut rows = vec![];
        for x in all {
            let patient = match self.db.select_one::<Patient>(x.pat_num)? {
                Some(pp) => name_lf(&pp.l_name, &pp.f_name, &pp.preferred, &pp.middle_i),
                None => String::new(),
            };
            let (level, disabled, last_viewed) = if x.popup_level.0 == POPUP_LEVEL_AUTOMATION {
                let a = autos.iter().find(|a| a.automation_num == x.popup_num).unwrap();
                (format!("Auto: {}", crate::automation::trigger_name(a.autotrigger)), String::new(), short_time(x.date_time_entry))
            } else {
                (
                    level_name(x.popup_level.0).to_string(),
                    if is_disabled(&x, n) { "X".into() } else { String::new() },
                    events.last_viewed(x.popup_num).map(short_time).unwrap_or_default(),
                )
            };
            let deleted = if show_deleted && x.is_archived { "X".to_string() } else { String::new() };
            rows.push(PopupRow { message: x.description.clone(), patient, level, disabled, last_viewed, deleted, popup: x });
        }
        Ok(rows)
    }

    /// FrmPopupEdit_Load for a new popup on the patient (butAdd_Click) or an existing one. `audit` is FrmPopupAudit's
    /// current popup and the edit date it passes when an archive is opened from it.
    pub fn popup_edit_open(&mut self, popup: Popup, is_new: bool, audit: Option<(&Popup, Option<NaiveDateTime>)>) -> Result<PopupEdit> {
        let pat = self.db.select_one::<Patient>(popup.pat_num)?.unwrap_or_default();
        let patient = name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i);
        let (mut user, mut created, mut edited, mut disabled_text) = (String::new(), String::new(), String::new(), String::new());
        let mut audit_visible = true;
        let n = chrono::Local::now().naive_local();
        if is_new {
            audit_visible = false;
            user = self.user.user_name.clone();
            created = short_dt(n);
            if let Some(ts) = self.db.pref("PopupsDisableTimeSpan")?.filter(|s| !s.trim().is_empty()) {
                if let Some(d) = parse_timespan(&ts) {
                    disabled_text = (n + d).format("%m/%d/%Y %H:%M:%S").to_string();
                }
            }
        } else {
            if popup.user_num != 0 {
                user = self.user_name_or_unknown(popup.user_num)?;
            }
            if let Some((a, last)) = audit {
                if chrono::Datelike::year(&a.date_time_entry) > 1880 {
                    created = short_dt(a.date_time_entry);
                }
                if let Some(l) = last.filter(|d| chrono::Datelike::year(d) > 1880) {
                    edited = short_dt(l);
                }
            } else {
                if chrono::Datelike::year(&popup.date_time_entry) > 1880 {
                    created = short_dt(popup.date_time_entry);
                }
                edited = self.popup_last_edit(popup.popup_num)?.map(short_dt).unwrap_or_default();
                if chrono::Datelike::year(&popup.date_time_disabled) > 1880 {
                    disabled_text = popup.date_time_disabled.format("%m/%d/%Y %H:%M:%S").to_string();
                }
            }
        }
        let mut levels = vec!["Patient", "Family"];
        if pat.super_family != 0 || popup.popup_level == EnumPopupLevel::SuperFamily {
            levels.push("SuperFamily");
        }
        let level = if is_new { 0 } else { popup.popup_level.0.clamp(0, levels.len() as i64 - 1) as usize };
        let has = is_new || popup.user_num == self.user.user_num || self.has_permission(EnumPermType::PopupEdit)?;
        let editable = has && !popup.is_archived;
        let no_perms = !has && !popup.is_archived;
        if popup.popup_num_archive != 0 {
            audit_visible = false;
        }
        Ok(PopupEdit { description: popup.description.clone(), popup, is_new, patient, user, created, edited, disabled_text, levels, level, editable, no_perms, audit_visible })
    }

    /// FrmPopupEdit's OK: Err with 24.3's message, else the popup inserted, or updated with an archive of the old
    /// text when the text changed.
    pub fn popup_edit_save(&mut self, e: &PopupEdit) -> Result<()> {
        if e.description.is_empty() {
            return crate::fail("Please enter text first");
        }
        let mut p = e.popup.clone();
        if e.disabled_text.trim().is_empty() {
            p.date_time_disabled = cd_model::table::MIN_DATETIME;
        } else {
            match crate::format::parse_date_time(&e.disabled_text) {
                Some(d) => p.date_time_disabled = d,
                None => return crate::fail("Date Time Disabled is invalid."),
            }
        }
        if e.is_new {
            p.popup_level = EnumPopupLevel(e.level as i64);
            p.description = e.description.clone();
            p.user_num = self.user.user_num;
            self.db.insert(&mut p)?;
        } else {
            let old = e.popup.clone();
            if p.description != e.description {
                let mut archive = e.popup.clone();
                archive.is_archived = true;
                archive.popup_num_archive = e.popup.popup_num;
                self.db.insert(&mut archive)?;
                p.description = e.description.clone();
                p.user_num = self.user.user_num;
            }
            p.popup_level = EnumPopupLevel(e.level as i64);
            self.db.update(&p, &old)?;
        }
        Ok(())
    }

    /// FrmPopupEdit's Delete: a new popup is just dropped; an existing one is archived (shown under Show Deleted).
    pub fn popup_edit_delete(&mut self, e: &PopupEdit) -> Result<()> {
        if e.is_new {
            return Ok(());
        }
        let old = e.popup.clone();
        let mut p = e.popup.clone();
        p.is_archived = true;
        p.popup_num_archive = 0;
        self.db.update(&p, &old)?;
        Ok(())
    }

    /// FrmPopupAudit.FillGrid: the popup's archives, oldest first.
    pub fn popup_audit_rows(&mut self, popup: &Popup) -> Result<Vec<AuditRow>> {
        let list = self.db.query_text::<Popup>(&format!("SELECT * FROM popup WHERE PopupNumArchive = {} ORDER BY DateTimeEntry", popup.popup_num))?;
        let n = self.db.now()?;
        let created = if chrono::Datelike::year(&popup.date_time_entry) < 1880 { String::new() } else { crate::format::date_time(popup.date_time_entry) };
        let mut rows = vec![];
        for (i, a) in list.iter().enumerate() {
            let edit = if i == 0 { String::new() } else { crate::format::date_time(list[i - 1].date_time_entry) };
            let last_edit = if i > 0 { Some(list[i - 1].date_time_entry).filter(|d| chrono::Datelike::year(d) > 1880) } else { None };
            rows.push(AuditRow {
                cells: [created.clone(), edit, level_name(a.popup_level.0).into(), if is_disabled(a, n) { "X".into() } else { String::new() }, a.description.clone()],
                popup: a.clone(),
                last_edit,
            });
        }
        Ok(rows)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Tasks button

/// _listTaskNumsNormal and the reminders' new count, for the Tasks button's notification number and its menu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskCounts {
    /// "for [User] (n)": the user's new normal tasks (and due repeating reminders with repeating tasks on).
    pub normal: usize,
    /// "Reminders (n)": due reminders still new.
    pub reminders: usize,
    /// TasksUseRepeating: the Reminders item is hidden.
    pub repeating: bool,
}

impl TaskCounts {
    /// RefreshTasksNotification: the total, at most 99, blank when none.
    pub fn notification(&self) -> String {
        let t = self.normal + self.reminders;
        if t == 0 { String::new() } else { t.min(99).to_string() }
    }
}

impl Session {
    /// PreprocessForTasks' normal list: the user's subscribed tasks not done whose lists aren't archived, new (unread
    /// when tracked by user), plus due repeating reminders when repeating tasks are on.
    pub fn task_normal_count(&mut self) -> Result<usize> {
        let me = self.user.user_num;
        let rows = self.db.rows(
            "SELECT task.TaskNum,task.TaskListNum,task.TaskStatus,task.ReminderGroupId,task.DateTimeEntry,CASE WHEN(taskunread.TaskNum IS NOT NULL) THEN 1 ELSE 0 END IsUnread \
             FROM taskancestor INNER JOIN task ON task.TaskNum=taskancestor.TaskNum AND TaskStatus != 2 \
             INNER JOIN tasklist ON tasklist.TaskListNum=taskancestor.TaskListNum \
             INNER JOIN tasksubscription ON tasksubscription.TaskListNum=tasklist.TaskListNum AND tasksubscription.UserNum=? \
             LEFT JOIN taskunread ON taskunread.TaskNum=task.TaskNum AND taskunread.UserNum=?",
            (me, me),
        )?;
        let tracked = self.db.pref("TasksNewTrackedByUser")?.as_deref() == Some("1");
        let repeating = self.db.pref("TasksUseRepeating")?.as_deref() == Some("1");
        let n = crate::tasks_edit::client_now();
        let mut count = 0;
        for r in rows {
            let list = r[1].as_i64();
            if self.task_list_archived(list)? {
                continue;
            }
            let new = r[2].as_i64() == TaskStatusEnum::New.0;
            let unread = r[5].as_i64() != 0;
            let is_new = (tracked && unread) || (!tracked && new);
            let reminder = !r[3].as_str().is_empty();
            let counts = if !reminder { is_new } else { repeating && r[4].as_date_time() <= n && is_new };
            if counts {
                // 24.3 adds a TaskNum once per subscribed ancestor row; the count follows its list.
                count += 1;
            }
        }
        Ok(count)
    }

    fn task_list_archived(&mut self, list_num: i64) -> Result<bool> {
        let mut p = list_num;
        let mut guard = 0;
        while p != 0 && guard < 100 {
            guard += 1;
            let Some(l) = self.db.select_one::<TaskList>(p)? else { return Ok(false) };
            if l.task_list_status == TaskListStatusEnum::Archived {
                return Ok(true);
            }
            p = l.parent;
        }
        Ok(false)
    }

    /// The Tasks button's counts (menuTask_Popup and RefreshTasksNotification).
    pub fn task_counts(&mut self, reminders: &crate::task_reminders::ReminderTracker) -> Result<TaskCounts> {
        let tracked = self.db.pref("TasksNewTrackedByUser")?.as_deref() == Some("1");
        let repeating = self.db.pref("TasksUseRepeating")?.as_deref() == Some("1");
        Ok(TaskCounts { normal: self.task_normal_count()?, reminders: reminders.new_count(tracked), repeating })
    }

    /// toolButTasks_Click after FormTaskListSelect(Patient): a new task on the patient in the list picked, opened as
    /// new (24.3 inserts it with TaskListNum -1 first).
    pub fn patient_task_new(&mut self, pat_num: i64, list: i64) -> Result<crate::tasks_edit::TaskEdit> {
        self.object_task_new(TaskObjectType::Patient, pat_num, list)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Alerts

/// 24.3's FormType values with their descriptions (FormAlerts' "Window to open").
pub const FORM_TYPES: &[(i64, &str)] = &[
    (0, "None"),
    (1, "eServices Web Sched Recall"),
    (2, "Online Payments"),
    (3, "Radiology Orders"),
    (4, "eServices Signup Portal"),
    (5, "Appointment"),
    (6, "eServices Web Sched New Pat"),
    (7, "Web Sched Appointments"),
    (8, "Edit Patient Information"),
    (9, "eServices eConnector Service"),
    (10, "DoseSpot Assign User ID"),
    (11, "DoseSpot Assign Clinic ID"),
    (12, "WebMail Inbox"),
    (13, "Email Addresses Setup"),
    (14, "CareCredit Transactions"),
    (15, "Cloud User Managements"),
    (16, "Web Forms"),
    (17, "Module Preferences"),
    (18, "eServices Auto Messaging"),
];

/// ActionType flags.
pub const ACTION_MARK_READ: i64 = 1;
pub const ACTION_OPEN_FORM: i64 = 2;
pub const ACTION_DELETE: i64 = 4;
pub const ACTION_SHOW_VALUE: i64 = 8;

/// An alert shown (one of a set of duplicates; `nums` is every duplicate's AlertItemNum, its TagOD).
#[derive(Clone, Debug, PartialEq)]
pub struct AlertShown {
    pub item: AlertItem,
    pub nums: Vec<i64>,
}

/// The alerts for the user (CheckAlerts' _listAlertItems and _listAlertReads).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Alerts {
    pub items: Vec<AlertShown>,
    pub reads: Vec<AlertRead>,
}

impl Alerts {
    /// AddAlertsToMenu: "Alerts (n)" with n at most 99, and red when n isn't 0.
    pub fn menu_text(&self) -> (String, bool) {
        let n = self.items.len() as i64 - self.reads.len() as i64;
        if n > 99 {
            ("Alerts (99)".into(), true)
        } else {
            (format!("Alerts ({n})"), n != 0)
        }
    }
    pub fn is_read(&self, item_num: i64) -> bool {
        self.reads.iter().any(|r| r.alert_item_num == item_num)
    }
    /// FormAlerts.FillGrid: Alert #, Read, Description (with its type's title).
    pub fn grid(&self) -> Vec<[String; 3]> {
        self.items.iter().enumerate().map(|(i, a)| [(i + 1).to_string(), if self.is_read(a.item.alert_item_num) { "X".into() } else { String::new() }, format!("{}{}", alert_title(&a.item), a.item.description)]).collect()
    }
}

fn duplicates(a: &AlertItem, b: &AlertItem) -> bool {
    a.actions == b.actions && a.clinic_num == b.clinic_num && a.description == b.description && a.f_key == b.f_key && a.form_to_open == b.form_to_open && a.item_value == b.item_value && a.severity == b.severity && a.type_ == b.type_ && a.user_num == b.user_num
}

/// FormAlerts.AlertMenuItemHelper: the title before the description.
pub fn alert_title(a: &AlertItem) -> String {
    let t = a.type_.0;
    let named = match t {
        0 | 18 => return String::new(),
        1 => "Pending Online Payments",
        2 => "Voice Mail Monitor",
        3 => "Radiology Orders",
        4 => "Patient would like a callback regarding this appointment",
        5 => "eServices",
        6 => "New Web Sched New Patient Appointment",
        8 => "MySQL Max Connections",
        9 => "New Web Sched ASAP Appointment",
        10 => "Phone Tracking Server",
        16 => "New Web Sched Recall Appointment",
        21 => "Unread Web Mails",
        30 => "Web Forms Ready to Retrieve",
        39 => "Signature Cleared",
        _ => crate::setup_more2::alert_type_description(t).unwrap_or(""),
    };
    format!("{named}: ")
}

/// The description of a FormType.
pub fn form_type_name(f: i64) -> &'static str {
    FORM_TYPES.iter().find(|x| x.0 == f).map_or("", |x| x.1)
}

impl Session {
    /// AlertItems.GetAlertsItemsForUser then CheckAlerts' de-duplication: the user's alerts for the clinic, with the
    /// user's reads of them.
    pub fn alerts_for_user(&mut self, clinic_num: i64) -> Result<Alerts> {
        let me = self.user.user_num;
        let subs = self.db.select::<AlertSub>("WHERE UserNum = ?", (me,))?;
        let all_clinics = subs.iter().any(|s| s.clinic_num == -1);
        let cats: Vec<i64> = if all_clinics {
            let mut v: Vec<i64> = vec![];
            for s in &subs {
                if !v.contains(&s.alert_category_num) {
                    v.push(s.alert_category_num);
                }
            }
            v
        } else {
            subs.iter().filter(|s| s.clinic_num == clinic_num).map(|s| s.alert_category_num).collect()
        };
        let links = self.db.select::<AlertCategoryLink>("", ())?;
        let types: Vec<i64> = links.iter().filter(|l| cats.contains(&l.alert_category_num)).map(|l| l.alert_type.0).collect();
        let cats_all: Vec<i64> = subs.iter().map(|s| s.alert_category_num).collect();
        let types_all: Vec<i64> = links.iter().filter(|l| cats_all.contains(&l.alert_category_num)).map(|l| l.alert_type.0).collect();
        let mut items = self.alerts_for_clinic_types(clinic_num, &types)?;
        items.extend(self.alerts_for_clinic_types(-1, &types_all)?);
        items.extend(self.db.query_text::<AlertItem>(&format!("SELECT * FROM alertitem WHERE UserNum={me}"))?);
        let mut distinct: Vec<AlertItem> = vec![];
        for a in items {
            if !distinct.iter().any(|x| x.alert_item_num == a.alert_item_num) {
                distinct.push(a);
            }
        }
        let mut unique: Vec<AlertItem> = vec![];
        for a in &distinct {
            if !unique.iter().any(|u| duplicates(a, u)) {
                unique.push(a.clone());
            }
        }
        let shown: Vec<AlertShown> = unique
            .into_iter()
            .filter(|a| a.type_.0 != 18)
            .map(|a| {
                let nums = distinct.iter().filter(|x| duplicates(&a, x)).map(|x| x.alert_item_num).collect();
                AlertShown { item: a, nums }
            })
            .collect();
        let reads = if shown.is_empty() {
            vec![]
        } else {
            let list = shown.iter().map(|a| a.item.alert_item_num.to_string()).collect::<Vec<_>>().join(",");
            self.db.query_text::<AlertRead>(&format!("SELECT * FROM alertread WHERE UserNum = {me} AND  AlertItemNum IN ({list})"))?
        };
        Ok(Alerts { items: shown, reads })
    }

    /// AlertItems.RefreshForClinicAndTypes (MySQL): the types' alerts for everyone or this user, for the clinic or all
    /// clinics; radiology alerts only for the user's provider when the user is a CPOE provider.
    fn alerts_for_clinic_types(&mut self, clinic_num: i64, types: &[i64]) -> Result<Vec<AlertItem>> {
        if types.is_empty() {
            return Ok(vec![]);
        }
        let me = self.user.user_num;
        let mut prov = 0;
        if self.user.prov_num != 0 {
            if let Some(p) = self.db.select_one::<Provider>(self.user.prov_num)? {
                let had = self.db.rows("SELECT COUNT(*) FROM ehrprovkey WHERE ehrprovkey.LName=? AND ehrprovkey.FName=?", (p.l_name.clone(), p.f_name.clone()))?;
                if had.first().is_some_and(|r| r[0].as_i64() != 0) {
                    prov = self.user.prov_num;
                }
            }
        }
        let list = types.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(",");
        Ok(self.db.query_text::<AlertItem>(&format!(
            "SELECT * FROM alertitem WHERE Type IN ({list}) AND (UserNum=0 OR UserNum={me}) AND (CASE TYPE WHEN 3 THEN FKey={prov} ELSE ClinicNum = {clinic_num} OR ClinicNum=-1 END)"
        ))?)
    }

    /// AlertReadsHelper: read marks for the duplicates the user hasn't read yet.
    pub fn alerts_mark_read(&mut self, alerts: &Alerts, nums: &[i64]) -> Result<()> {
        let me = self.user.user_num;
        for n in nums {
            if alerts.reads.iter().any(|r| r.alert_item_num == *n) {
                continue;
            }
            let mut r = AlertRead { alert_item_num: *n, user_num: me, ..Default::default() };
            self.db.insert(&mut r)?;
        }
        Ok(())
    }

    /// AlertItems.Delete: the alerts and their read marks, for every user.
    pub fn alerts_delete(&mut self, nums: &[i64]) -> Result<()> {
        if nums.is_empty() {
            return Ok(());
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("DELETE FROM alertread WHERE AlertItemNum IN ({list})"), ())?;
        self.db.execute(&format!("DELETE FROM alertitem WHERE AlertItemNum IN({list})"), ())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_five_newest_first() {
        let mut h = PatHistory::default();
        let p = |n: i64| Patient { pat_num: n, l_name: format!("L{n}"), f_name: "F".into(), ..Default::default() };
        assert!(h.add(&p(1)));
        assert!(!h.add(&p(1)), "the same patient again");
        for n in 2..=7 {
            assert!(h.add(&p(n)));
        }
        assert_eq!(h.pat_nums(), vec![7, 6, 5, 4, 3]);
        assert!(h.add(&p(4)));
        assert_eq!(h.pat_nums(), vec![4, 7, 6, 5, 3]);
        let m = h.menu(4, &[p(4), p(9)]);
        assert_eq!(m[5], PatMenuItem::Separator);
        assert_eq!(m[6], PatMenuItem::Family);
        assert_eq!(m[8], PatMenuItem::Pat(9, "L9, F".into()));
        assert!(PatHistory::default().menu(0, &[]).is_empty());
        assert_eq!(PatHistory::default().menu(3, &[]), vec![PatMenuItem::Separator, PatMenuItem::Family]);
    }

    #[test]
    fn timespans() {
        assert_eq!(parse_timespan("1"), Some(Duration::days(1)));
        assert_eq!(parse_timespan("02:30"), Some(Duration::minutes(150)));
        assert_eq!(parse_timespan("1.02:00:30"), Some(Duration::days(1) + Duration::hours(2) + Duration::seconds(30)));
        assert_eq!(parse_timespan("x"), None);
        assert_eq!(parse_timespan("25:00"), None);
    }

    #[test]
    fn alert_menu_text() {
        let a = Alerts::default();
        assert_eq!(a.menu_text(), ("Alerts (0)".into(), false));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The E-mail button

impl Session {
    /// EmailAddresses.GetByClinic: the clinic's address with clinics on, else the practice default, else the first
    /// address not for a user, else a blank one.
    pub fn email_address_by_clinic(&mut self, clinic_num: i64) -> Result<EmailAddress> {
        let clinic = if clinic_num != 0 { self.db.select_one::<Clinic>(clinic_num)? } else { None };
        let def = self.db.pref("EmailDefaultAddressNum")?.unwrap_or_default().trim().parse::<i64>().unwrap_or(0);
        let addr: Option<EmailAddress> = match clinic.filter(|_| crate::clinics::enabled(&mut self.db).unwrap_or(false)) {
            None => self.db.select_one::<EmailAddress>(def)?,
            Some(c) => match self.db.select_one::<EmailAddress>(c.email_address_num)? {
                Some(a) => Some(a),
                None => self.db.select_one::<EmailAddress>(def)?,
            },
        };
        if let Some(a) = addr {
            return Ok(a);
        }
        Ok(self.db.select::<EmailAddress>("WHERE UserNum = 0 ORDER BY EmailAddressNum LIMIT 1", ())?.into_iter().next().unwrap_or_default())
    }

    /// EmailAddresses.OverrideSenderAddressClinical: the clinic's alias in front of a plain sender address.
    pub fn email_override_alias(&mut self, mut a: EmailAddress, clinic_num: i64) -> Result<EmailAddress> {
        let Some(c) = self.db.select_one::<Clinic>(clinic_num)? else { return Ok(a) };
        if c.email_alias_override.is_empty() {
            return Ok(a);
        }
        let plain = !a.sender_address.is_empty() && !a.sender_address.contains('<') && !a.sender_address.contains('>');
        if !plain {
            return Ok(a);
        }
        a.sender_address = format!("{} <{}>", c.email_alias_override, a.sender_address);
        Ok(a)
    }

    /// toolButEmail_Click: Err with 24.3's message, else a new manual email to the patient from the user's address
    /// (or the clinic's), with the clinic's alias.
    pub fn email_for_patient(&mut self, pat_num: i64) -> Result<crate::email::Compose> {
        if pat_num == 0 {
            return crate::fail("Please select a patient to send an email.");
        }
        self.require(EnumPermType::EmailSend)?;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let mine = self.db.select::<EmailAddress>("WHERE UserNum = ?", (self.user.user_num,))?.into_iter().next();
        let sender = match mine {
            Some(a) => a,
            None => self.email_address_by_clinic(pat.clinic_num)?,
        };
        let sender = self.email_override_alias(sender, pat.clinic_num)?;
        let from = if sender.sender_address.is_empty() { sender.email_username.clone() } else { sender.sender_address.clone() };
        let msg = EmailMessage { pat_num, to_address: pat.email.clone(), from_address: from, msg_type: "Manual".into(), ..Default::default() };
        self.compose_open(msg, vec![], &sender, false)
    }

    /// menuEmail_Popup: "Referrals:" then each referral attached, "From/To/<Referral> name <email or 'no email'>".
    pub fn email_referral_menu(&mut self, pat_num: i64) -> Result<Vec<(i64, String, String)>> {
        let label = self.referral_field_label()?;
        let mut out = vec![];
        for (ra, r) in self.referral_attaches_for_menu(pat_num)? {
            let kind = match ra.ref_type {
                ReferralType::RefFrom => "From".to_string(),
                ReferralType::RefTo => "To".to_string(),
                _ => label.clone(),
            };
            let mail = if r.e_mail.is_empty() { "no email".to_string() } else { r.e_mail.clone() };
            out.push((r.referral_num, format!("{kind} {} <{mail}>", crate::referrals::referral_name_fl(&r)), r.e_mail.clone()));
        }
        Ok(out)
    }

    /// The Referrals display field's description, or "Referral".
    fn referral_field_label(&mut self) -> Result<String> {
        let r = self.db.rows("SELECT Description FROM displayfield WHERE Category = ? AND InternalName = 'Referrals' LIMIT 1", (DisplayFieldCategory::PatientInformation.0,))?;
        Ok(r.first().map(|x| x[0].as_str().to_string()).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Referral".into()))
    }

    /// RefAttaches.Refresh with the referrals that exist.
    fn referral_attaches_for_menu(&mut self, pat_num: i64) -> Result<Vec<(RefAttach, Referral)>> {
        let mut out = vec![];
        for ra in self.db.select::<RefAttach>("WHERE PatNum = ? ORDER BY ItemOrder", (pat_num,))? {
            if let Some(r) = self.db.select_one::<Referral>(ra.referral_num)? {
                out.push((ra, r));
            }
        }
        Ok(out)
    }

    /// menuEmail_Click on a referral with an address: a new manual email to it from the clinic's address, "RE: "
    /// and the patient's name.
    pub fn email_for_referral(&mut self, pat_num: i64, referral_num: i64) -> Result<Option<crate::email::Compose>> {
        let Some(r) = self.db.select_one::<Referral>(referral_num)? else { return Ok(None) };
        if r.e_mail.is_empty() {
            return Ok(None);
        }
        self.require(EnumPermType::EmailSend)?;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let sender = self.email_address_by_clinic(pat.clinic_num)?;
        let sender = self.email_override_alias(sender, pat.clinic_num)?;
        let from = if sender.sender_address.is_empty() { sender.email_username.clone() } else { sender.sender_address.clone() };
        let subject = format!("RE: {}", crate::format::name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i));
        let msg = EmailMessage { pat_num, to_address: r.e_mail.clone(), from_address: from, subject, msg_type: "Manual".into(), ..Default::default() };
        Ok(Some(self.compose_open(msg, vec![], &sender, false)?))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The Label button

/// One item of the Label button's menu (menuLabel_Popup).
#[derive(Clone, Debug, PartialEq)]
pub enum LabelItem {
    /// One of the four internal patient labels: (internal sheet name, menu text).
    Internal(&'static str, &'static str),
    /// A custom patient label sheet: (SheetDefNum, description).
    Custom(i64, String),
    Carrier(i64, String),
    Referral(i64, String),
    Separator,
    /// "Referrals:" (no event).
    ReferralsHeading,
}

impl Session {
    /// menuLabel_Popup: the custom patient label sheets (or the four internal labels), a separator, the patient's
    /// plans' carriers and a separator, then "Referrals:" and the patient's referrals.
    pub fn label_menu(&mut self, pat_num: i64) -> Result<Vec<LabelItem>> {
        let mut out = vec![];
        let custom = self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (SheetTypeEnum::LabelPatient.0,))?;
        if custom.is_empty() {
            out.push(LabelItem::Internal("LabelPatientLFAddress", "LName, FName, Address"));
            out.push(LabelItem::Internal("LabelPatientLFChartNumber", "Name, ChartNumber"));
            out.push(LabelItem::Internal("LabelPatientLFPatNum", "Name, PatNum"));
            out.push(LabelItem::Internal("LabelPatientRadiograph", "Radiograph"));
        } else {
            for d in custom {
                out.push(LabelItem::Custom(d.sheet_def_num, d.description));
            }
        }
        out.push(LabelItem::Separator);
        if !self.main_family(pat_num)?.is_empty() {
            let rows = self.db.rows(
                "SELECT carrier.CarrierNum,carrier.CarrierName FROM patplan INNER JOIN inssub ON inssub.InsSubNum = patplan.InsSubNum \
                 INNER JOIN insplan ON insplan.PlanNum = inssub.PlanNum INNER JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum \
                 WHERE patplan.PatNum = ? ORDER BY patplan.Ordinal",
                (pat_num,),
            )?;
            for r in rows {
                out.push(LabelItem::Carrier(r[0].as_i64(), r[1].as_str().to_string()));
            }
            out.push(LabelItem::Separator);
        }
        out.push(LabelItem::ReferralsHeading);
        let label = self.referral_field_label()?;
        for (ra, r) in self.referral_attaches_for_menu(pat_num)? {
            let kind = match ra.ref_type {
                ReferralType::RefFrom => "From".to_string(),
                ReferralType::RefTo => "To".to_string(),
                _ => label.clone(),
            };
            out.push(LabelItem::Referral(r.referral_num, format!("{kind} {}", crate::referrals::referral_name_fl(&r))));
        }
        Ok(out)
    }

    /// LabelSingle.PrintPat (the Label button itself): the default custom patient label (LabelPatientDefaultSheetDefNum)
    /// or the internal mailing label, for the patient.
    pub fn label_default(&mut self, pat_num: i64) -> Result<crate::sheets_fill::Filled> {
        let num = self.db.pref("LabelPatientDefaultSheetDefNum")?.unwrap_or_default().trim().parse::<i64>().unwrap_or(0);
        let custom = if num != 0 { self.sheet_load(num)? } else { None };
        let sheet = match custom {
            Some(s) => s,
            None => self.label_internal_def("LabelPatientMail")?,
        };
        self.sheet_create(&crate::sheets_fill::PickDef { sheet }, pat_num)
    }

    fn label_internal_def(&mut self, name: &str) -> Result<crate::setup_sheets::Sheet> {
        let hq = self.sheets_hq()?;
        match crate::setup_sheets::internal_sheet(name, hq) {
            Some(s) => Ok(s),
            None => crate::fail(format!("The internal {name} sheet is missing.")),
        }
    }

    /// menuLabel_Click: the label sheet for the item, filled (None for the headings and separators).
    pub fn label_sheet(&mut self, item: &LabelItem, pat_num: i64) -> Result<Option<crate::sheets_fill::Filled>> {
        Ok(match item {
            LabelItem::Internal(name, _) => {
                let sheet = self.label_internal_def(name)?;
                Some(self.sheet_create(&crate::sheets_fill::PickDef { sheet }, pat_num)?)
            }
            LabelItem::Custom(num, _) => match self.sheet_load(*num)? {
                Some(sheet) => Some(self.sheet_create(&crate::sheets_fill::PickDef { sheet }, pat_num)?),
                None => None,
            },
            LabelItem::Carrier(num, _) => {
                let custom = self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (SheetTypeEnum::LabelCarrier.0,))?;
                let def = match custom.first() {
                    Some(d) => self.sheet_load(d.sheet_def_num)?,
                    None => None,
                };
                let def = match def {
                    Some(d) => d,
                    None => self.label_internal_def("LabelCarrier")?,
                };
                let carrier = self.db.select_one::<Carrier>(*num)?.unwrap_or_default();
                Some(crate::claims_more2::carrier_label_filled(&def, &carrier))
            }
            LabelItem::Referral(num, _) => {
                let custom = self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (SheetTypeEnum::LabelReferral.0,))?;
                let def = match custom.first() {
                    Some(d) => self.sheet_load(d.sheet_def_num)?,
                    None => None,
                };
                let def = match def {
                    Some(d) => d,
                    None => self.label_internal_def("LabelReferral")?,
                };
                let r = self.db.select_one::<Referral>(*num)?;
                let mut f = crate::claims_more2::carrier_label_filled(&def, &Carrier::default());
                f.params = vec![("ReferralNum".into(), num.to_string())];
                // SheetFiller.FillFieldsForLabelReferral.
                for x in f.fields.iter_mut() {
                    x.field_value = match (x.field_name.as_str(), &r) {
                        ("nameFL", Some(r)) => crate::referrals::referral_name_fl(r),
                        ("address", Some(r)) => {
                            let mut v = r.address.clone();
                            if !r.address2.is_empty() {
                                v += &format!("\r\n{}", r.address2);
                            }
                            v
                        }
                        ("cityStateZip", Some(r)) => format!("{}, {} {}", r.city, r.st, r.zip),
                        _ => x.field_value.clone(),
                    };
                }
                Some(f)
            }
            LabelItem::Separator | LabelItem::ReferralsHeading => None,
        })
    }
}
