//! Setup > Security (FormSecurity): the users list with its filters and the groups of the user chosen, the user
//! groups with their associated users, the permission tree (UserControlSecurityTree: check, uncheck, date-limited
//! permissions, Set All / Set None, adjustment types denied), the user window (FormUserEdit with FormUserPassword:
//! 24.3's SHA3-512 password format, so the password works in both programs), Copy User, the user group window, and
//! Global Security Settings with the global lock date (FormGlobalSecurity, FormSecurityLock).
pub mod tree;

use crate::format::{parse_short_date, short_date_raw};
use crate::{fail, security_log, Error, Result, Session};
use base64::{engine::general_purpose::STANDARD, Engine};
use cd_model::table::{MIN_DATE, MIN_DATETIME};
use cd_model::*;
use chrono::Datelike;
use sha3::Digest;
use tree::{perm_desc, perm_name, Cond, PERM_COUNT, TAKES_DATES, TREE};

const SECURITY_ADMIN: i64 = 24;
const REPORTS: i64 = 22;
const ADJ_DENY: i64 = 222;
const PROC_EXISTING_EDIT: i64 = 163;
const NEWER_DAYS_MAX: i32 = 3000;

fn perm_by_name(name: &str) -> i64 {
    (0..PERM_COUNT).find(|p| perm_name(*p) == name).unwrap_or(-1)
}

pub fn takes_dates(p: i64) -> bool {
    TAKES_DATES.contains(&p)
}

/// Userods.IsPasswordStrong: "" when strong, else the reason.
pub fn password_strength(p: &str, include_special: bool) -> String {
    let m = " when the strong password feature is turned on";
    if p.is_empty() {
        return format!("Password may not be blank{m}.");
    }
    if p.chars().count() < 8 {
        return format!("Password must be at least eight characters long{m}.");
    }
    if !p.chars().any(|c| c.is_uppercase()) {
        return format!("Password must contain at least one capital letter{m}.");
    }
    if !p.chars().any(|c| c.is_lowercase()) {
        return format!("Password must contain at least one lower case letter{m}.");
    }
    if include_special && !p.chars().any(|c| !c.is_alphanumeric()) {
        return "Password must contain at least one special character when the 'strong passwords require a special character' feature is turned on.".into();
    }
    if !p.chars().any(|c| c.is_numeric()) {
        return format!("Password must contain at least one number{m}.");
    }
    String::new()
}

/// Authentication.GenerateLoginDetailsSHA512 as the stored text: "SHA3_512$salt$hash", the salt 64 random bytes in
/// base 64 and the hash SHA3-512 of the UTF-16 salt+password (empty for an empty password), as 24.3 stores it.
pub fn hash_password(password: &str) -> String {
    let mut salt = Vec::with_capacity(64);
    while salt.len() < 64 {
        salt.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    salt.truncate(64);
    let salt = STANDARD.encode(salt);
    let hash = if password.is_empty() { String::new() } else { STANDARD.encode(sha3::Sha3_512::digest(crate::auth::utf16(&format!("{salt}{password}")))) };
    format!("SHA3_512${salt}${hash}")
}

/// The stored password's hash part ("" when there is none).
pub fn password_hash_part(stored: &str) -> String {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() == 3 {
        parts[2].to_string()
    } else {
        stored.to_string()
    }
}

/// UserFilters.
pub const FILTERS: [&str; 6] = ["All Users", "Providers", "Employees", "Students", "Instructors", "Other"];

/// A row of the permission tree.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    pub depth: u8,
    /// -1 for a heading.
    pub perm: i64,
    pub text: String,
    /// 0 heading, 1 empty, 2 checked, 3 partly (Reports, adjustment types).
    pub status: u8,
}

/// The Security window.
#[derive(Clone, Debug, Default)]
pub struct SecurityView {
    pub users: Vec<Userod>,
    pub groups: Vec<UserGroup>,
    pub attaches: Vec<UserGroupAttach>,
    pub perms: Vec<GroupPermission>,
    pub provs: Vec<Provider>,
    pub emps: Vec<Employee>,
    pub hide_schools: bool,
    pub medical: bool,
    pub daycare: bool,
    pub filter: usize,
    pub group_filter: Option<i64>,
    pub search: String,
    pub show_hidden: bool,
    pub selected_user: Option<i64>,
    /// The groups chosen in the Users tab's group list (the tree shows their permissions).
    pub user_groups_selected: Vec<i64>,
    pub selected_group: Option<i64>,
    /// Clinics on: the clinic filter's choices (non-hidden clinics, in cache order) and the pick (0 = All Clinics).
    pub clinics_on: bool,
    pub clinics: Vec<(i64, String)>,
    pub clinic_filter: usize,
    /// Every clinic's abbreviation (hidden ones too), for the Clinic column.
    pub clinic_abbrs: Vec<(i64, String)>,
}

impl SecurityView {
    fn prov(&self, n: i64) -> Option<&Provider> {
        self.provs.iter().find(|p| p.prov_num == n)
    }

    fn long_desc(&self, n: i64) -> String {
        let Some(p) = self.prov(n) else { return String::new() };
        let mut s = if self.hide_schools { format!("{}- {}, {}", p.abbr, p.l_name, p.f_name) } else { format!("{}- {}, {}", p.prov_num, p.l_name, p.f_name) };
        if p.is_hidden {
            s += " (hidden)";
        }
        s
    }

    fn emp_name(&self, n: i64) -> String {
        self.emps.iter().find(|e| e.employee_num == n).map(|e| format!("{} {} {}", e.f_name, e.middle_i, e.l_name)).unwrap_or_default()
    }

    pub fn groups_of(&self, user: i64) -> Vec<i64> {
        self.attaches.iter().filter(|a| a.user_num == user).map(|a| a.user_group_num).collect()
    }

    /// The filters the window offers (students and instructors only for dental schools).
    pub fn filters(&self) -> Vec<(usize, &'static str)> {
        FILTERS.iter().enumerate().filter(|(i, _)| !(self.hide_schools && (*i == 3 || *i == 4))).map(|(i, s)| (i, *s)).collect()
    }

    /// GetFilteredUsersHelper.
    pub fn filtered(&self) -> Vec<&Userod> {
        let search = self.search.to_lowercase();
        self.users
            .iter()
            .filter(|u| u.user_num_cemt == 0)
            .filter(|u| self.show_hidden || !u.is_hidden)
            .filter(|u| match self.filter {
                1 => u.prov_num != 0,
                2 => u.employee_num != 0,
                3 => self.prov(u.prov_num).is_some_and(|p| !p.is_instructor),
                4 => self.prov(u.prov_num).is_some_and(|p| p.is_instructor),
                5 => u.employee_num == 0 && u.prov_num == 0,
                _ => true,
            })
            .filter(|u| self.group_filter.is_none_or(|g| self.groups_of(u.user_num).contains(&g)))
            .filter(|u| !self.clinics_on || self.clinic_filter == 0 || self.clinics.get(self.clinic_filter - 1).is_some_and(|c| c.0 == u.clinic_num))
            .filter(|u| {
                search.trim().is_empty()
                    || match self.filter {
                        2 => self.emp_name(u.employee_num).to_lowercase().contains(&search),
                        1 | 3 | 4 => self.long_desc(u.prov_num).to_lowercase().contains(&search),
                        _ => u.user_name.to_lowercase().contains(&search),
                    }
            })
            .collect()
    }

    /// FillGridUsers: Username, Employee, Provider, then Clinic and Clinic Restr with clinics on, then Strong Pwd.
    pub fn user_rows(&self) -> Vec<(i64, Vec<String>)> {
        self.filtered()
            .iter()
            .map(|u| {
                let mut row = vec![u.user_name.clone(), self.emp_name(u.employee_num), self.long_desc(u.prov_num)];
                if self.clinics_on {
                    row.push(self.clinic_abbrs.iter().find(|c| c.0 == u.clinic_num).map(|c| c.1.clone()).unwrap_or_default());
                    row.push(if u.clinic_is_restricted { "X".into() } else { String::new() });
                }
                row.push(if u.password_is_strong { "X".into() } else { String::new() });
                (u.user_num, row)
            })
            .collect()
    }

    /// The user grid's headings.
    pub fn user_columns(&self) -> Vec<&'static str> {
        let mut c = vec!["Username", "Employee", "Provider"];
        if self.clinics_on {
            c.extend(["Clinic", "Clinic\r\nRestr"]);
        }
        c.push("Strong\r\nPwd");
        c
    }

    /// The Users tab's group list: the chosen user's groups, or every group.
    pub fn user_tab_groups(&self) -> Vec<&UserGroup> {
        match self.selected_user {
            Some(u) => {
                let mine = self.groups_of(u);
                self.groups.iter().filter(|g| mine.contains(&g.user_group_num)).collect()
            }
            None => self.groups.iter().collect(),
        }
    }

    /// FillAssociatedUsers: the group's users ("None" when there are none).
    pub fn associated(&self, group: i64) -> Vec<String> {
        let mut v: Vec<String> = self.users.iter().filter(|u| self.groups_of(u.user_num).contains(&group)).map(|u| u.user_name.clone()).collect();
        if v.is_empty() {
            v.push("None".into());
        }
        v
    }

    /// FillTreePerm / FillNodes for the groups given.
    pub fn tree(&self, groups: &[i64]) -> Vec<TreeRow> {
        let today = chrono::Local::now().date_naive();
        let mut out = vec![];
        for &(depth, label, perm, cond) in TREE {
            let shown = match cond {
                Cond::Always => true,
                Cond::Never => false,
                Cond::NotMedical => !self.medical,
                Cond::Daycare => self.daycare,
            };
            if !shown {
                continue;
            }
            if perm < 0 {
                out.push(TreeRow { depth, perm, text: label.into(), status: 0 });
                continue;
            }
            let mut text = perm_desc(perm).to_string();
            let mut status = 1;
            // One row per group and type, the one reaching furthest back first.
            let mine: Vec<&GroupPermission> = self.perms.iter().filter(|g| groups.contains(&g.user_group_num)).collect();
            let key = |g: &GroupPermission| {
                if g.newer_days == 0 && g.newer_date.year() < 1880 {
                    MIN_DATE
                } else if g.newer_days == 0 {
                    g.newer_date
                } else {
                    today - chrono::Duration::days(g.newer_days as i64)
                }
            };
            let first = mine.iter().filter(|g| g.perm_type.0 == perm).min_by_key(|g| key(g)).copied();
            if let Some(g) = first {
                status = 2;
                if g.newer_date.year() > 1880 {
                    text += &format!(" (if date newer than {})", short_date_raw(g.newer_date));
                } else if g.newer_days > 0 {
                    text += &format!(" (if days newer than {})", g.newer_days);
                }
                if perm == ADJ_DENY {
                    let denied: Vec<&&GroupPermission> = mine.iter().filter(|x| x.perm_type.0 == ADJ_DENY && x.user_group_num == g.user_group_num).collect();
                    let count = if denied.iter().any(|x| x.f_key == 0) { "All".to_string() } else { denied.len().to_string() };
                    text += &format!(" ({count} adjustment types denied)");
                }
            }
            if perm == ADJ_DENY || perm == REPORTS {
                // GetNodeStatusForPerm, on the one row per type found above.
                let firsts: Vec<&GroupPermission> = {
                    let mut by_type: Vec<&GroupPermission> = vec![];
                    for t in mine.iter().map(|g| g.perm_type.0).collect::<std::collections::BTreeSet<_>>() {
                        if let Some(g) = mine.iter().filter(|g| g.perm_type.0 == t).min_by_key(|g| key(g)) {
                            by_type.push(g);
                        }
                    }
                    by_type
                };
                let all = firsts.iter().filter(|g| g.perm_type.0 == perm && g.f_key == 0).count();
                let some = firsts.iter().filter(|g| g.perm_type.0 == perm && g.f_key != 0).count();
                status = if some == 0 && all == groups.len() {
                    2
                } else if some > 0 || all > 0 {
                    3
                } else {
                    1
                };
            }
            out.push(TreeRow { depth, perm, text, status });
        }
        out
    }
}

/// What a click on a permission's box needs before it can be done.
#[derive(Clone, Debug, PartialEq)]
pub enum PermClick {
    Done,
    /// The permission takes a date or days: the date window opens for a new one.
    Dates(GroupPermission),
    /// The adjustment types to deny are picked.
    AdjTypes,
    /// Reports are picked one by one (FormReportSetup).
    Reports,
}

/// The user window.
#[derive(Clone, Debug, Default)]
pub struct UserEdit {
    pub user: Userod,
    pub is_new: bool,
    pub groups: Vec<UserGroup>,
    pub selected_groups: Vec<i64>,
    pub emps: Vec<Employee>,
    pub provs: Vec<Provider>,
    /// 0 none, else the list index + 1.
    pub emp_index: usize,
    pub prov_index: usize,
    pub alert_cats: Vec<AlertCategory>,
    pub alert_selected: Vec<bool>,
    alert_old: Vec<AlertSub>,
    pub logoff: String,
    logoff_old: String,
    logoff_pref: Option<UserOdPref>,
    pub password_typed: Option<String>,
    pub domain_enabled: bool,
    pub hide_schools: bool,
    /// Clinics on: the Clinics tab. `clinics` are the non-hidden clinics in cache order (Clinics.GetDeepCopy(true)).
    /// `clinic_default` is the User Default Clinic list's pick
    /// (0 = All, else the clinic's index + 1, None = nothing picked); `clinic_multi` the restricted-to list;
    /// `alert_clinics` the alert clinic list (0 All, 1 Headquarters, then the clinics).
    pub clinics_on: bool,
    pub clinics: Vec<Clinic>,
    pub clinic_default: Option<usize>,
    pub clinic_multi: Vec<bool>,
    pub alert_clinics: Vec<bool>,
    alert_all_old: Vec<AlertSub>,
    /// Opened from Setup > Security > Add User (FormUserEdit's isFromAddUser), and whether the user is a SecurityAdmin
    /// there (without it the password button is hidden, a reset is required and only the default group is allowed).
    pub from_add_user: bool,
    pub add_user_admin: bool,
}

/// Global Security Settings.
#[derive(Clone, Debug, Default)]
pub struct GlobalSecurity {
    pub logoff_minutes: String,
    pub allow_override: bool,
    pub must_be_strong: bool,
    pub include_special: bool,
    pub weak_to_strong: bool,
    pub timecard_security: bool,
    pub cant_edit_past: bool,
    pub cant_edit_own: bool,
    pub domain_enabled: bool,
    pub domain_path: String,
    pub logoff_windows: bool,
    pub manual_user_name: bool,
    pub badge_password: bool,
    pub disable_backup_reminder: bool,
    pub lock_days: String,
    pub lock_date: String,
    pub lock_locked: bool,
    /// The groups without Security Admin, and the default one chosen.
    pub groups: Vec<UserGroup>,
    pub default_group: Option<usize>,
}

impl Session {
    fn sec_pref_bool(&mut self, n: &str) -> Result<bool> {
        Ok(self.db.pref(n)?.as_deref() == Some("1"))
    }

    fn security_signal(&mut self, t: InvalidType) -> Result<()> {
        let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Setup > Security: SecurityAdmin, then the window as it loads.
    pub fn security_open(&mut self) -> Result<SecurityView> {
        self.require(EnumPermType::SecurityAdmin)?;
        let mut v = SecurityView::default();
        self.security_refresh(&mut v)?;
        v.selected_group = v.groups.first().map(|g| g.user_group_num);
        v.user_groups_selected = v.groups.iter().map(|g| g.user_group_num).collect();
        Ok(v)
    }

    pub fn security_refresh(&mut self, v: &mut SecurityView) -> Result<()> {
        v.users = self.db.select::<Userod>("ORDER BY UserName", ())?;
        v.groups = self.db.select::<UserGroup>("WHERE UserGroupNumCEMT = 0 ORDER BY Description", ())?;
        v.attaches = self.db.select::<UserGroupAttach>("", ())?;
        v.perms = self.db.select::<GroupPermission>("", ())?;
        v.provs = self.db.select::<Provider>("ORDER BY ItemOrder", ())?;
        v.emps = self.db.select::<Employee>("ORDER BY IsHidden,FName,LName", ())?;
        v.hide_schools = self.sec_pref_bool("EasyHideDentalSchools")?;
        v.medical = self.sec_pref_bool("PracticeIsMedicalOnly")?;
        v.daycare = self.sec_pref_bool("ChildDaycare")?;
        v.clinics_on = crate::clinics::enabled(&mut self.db)?;
        let all = crate::clinics::all(&mut self.db)?;
        v.clinic_abbrs = all.iter().map(|c| (c.clinic_num, c.abbr.clone())).collect();
        v.clinics = all.iter().filter(|c| !c.is_hidden).map(|c| (c.clinic_num, c.abbr.clone())).collect();
        if v.clinic_filter > v.clinics.len() {
            v.clinic_filter = 0;
        }
        Ok(())
    }

    fn group_desc(&mut self, g: i64) -> Result<String> {
        Ok(self.db.select_one::<UserGroup>(g)?.map(|x| x.description).unwrap_or_default())
    }

    /// GroupPermissions.Insert's checks, then the insert.
    fn perm_insert(&mut self, p: &mut GroupPermission) -> Result<()> {
        if p.newer_date.year() > 1880 && p.newer_days > 0 {
            return fail("Date or days can be set, but not both.");
        }
        if !takes_dates(p.perm_type.0) && (p.newer_date.year() > 1880 || p.newer_days > 0) {
            return fail("This type of permission may not have a date or days set.");
        }
        if p.perm_type.0 == SECURITY_ADMIN {
            let n = self.db.rows(
                "SELECT COUNT(*) FROM userod INNER JOIN usergroupattach ON usergroupattach.UserNum=userod.UserNum WHERE userod.IsHidden=1 AND usergroupattach.UserGroupNum=?",
                (p.user_group_num,),
            )?[0][0]
                .as_i64();
            if n != 0 {
                return fail("The Security Admin permission cannot be given to a user group with hidden users.");
            }
        }
        self.db.insert(p)?;
        Ok(())
    }

    /// GroupPermissions.RemovePermission.
    fn perm_remove(&mut self, group: i64, perm: i64) -> Result<()> {
        if perm == SECURITY_ADMIN {
            let n = self.db.rows(
                "SELECT COUNT(*) FROM (SELECT DISTINCT grouppermission.UserGroupNum FROM grouppermission INNER JOIN usergroupattach ON usergroupattach.UserGroupNum=grouppermission.UserGroupNum INNER JOIN userod ON userod.UserNum=usergroupattach.UserNum AND userod.IsHidden=0 WHERE grouppermission.PermType=? AND grouppermission.UserGroupNum!=?) t",
                (perm, group),
            )?[0][0]
                .as_i64();
            if n == 0 {
                return fail("There must always be at least one user in a user group that has the Security Admin permission.");
            }
        }
        self.db.execute("DELETE FROM grouppermission WHERE UserGroupNum=? AND PermType=?", (group, perm))?;
        Ok(())
    }

    fn admin_log(&mut self, text: &str) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::SecurityAdmin, 0, text, 0)
    }

    /// treePermissions_MouseDown: a click on a permission's box for one group.
    pub fn security_perm_click(&mut self, v: &mut SecurityView, group: i64, row: &TreeRow) -> Result<PermClick> {
        let perm = row.perm;
        if perm < 0 {
            return Ok(PermClick::Done);
        }
        if perm == REPORTS {
            return Ok(PermClick::Reports);
        }
        if perm == ADJ_DENY {
            return Ok(PermClick::AdjTypes);
        }
        let desc = self.group_desc(group)?;
        let limited = [perm_by_name("ProcCompleteNote"), perm_by_name("ProcCompleteAddAdj"), perm_by_name("ProcCompleteEditMisc")];
        let fee_sched = perm_by_name("FeeSchedEdit");
        let fee_rcv = perm_by_name("AllowFeeEditWhileReceivingClaim");
        match row.status {
            1 => {
                let mut p = GroupPermission { perm_type: EnumPermType(perm), user_group_num: group, ..Default::default() };
                if takes_dates(perm) {
                    return Ok(PermClick::Dates(p));
                }
                self.perm_insert(&mut p)?;
                self.admin_log(&format!("Permission '{}' granted to '{desc}'", perm_name(perm)))?;
                self.perm_added_followups(group, perm, &desc, &limited, fee_sched, fee_rcv)?;
            }
            2 => {
                let has = |s: &mut Session, p: i64| -> Result<bool> { Ok(!s.db.select::<GroupPermission>("WHERE UserGroupNum=? AND PermType=? AND FKey=0", (group, p))?.is_empty()) };
                if perm == fee_rcv && has(self, fee_sched)? {
                    return fail(format!(
                        "{} cannot be removed from a user who has {}. Please remove this permission first.",
                        perm_desc(fee_rcv),
                        perm_desc(fee_sched)
                    ));
                }
                self.perm_remove(group, perm)?;
                self.admin_log(&format!("Permission '{}' revoked from '{desc}'", perm_name(perm)))?;
                if limited.contains(&perm) && has(self, PROC_EXISTING_EDIT)? {
                    self.perm_remove(group, PROC_EXISTING_EDIT)?;
                    self.admin_log(&format!("Permission '{}' revoked from '{desc}'", perm_name(PROC_EXISTING_EDIT)))?;
                }
            }
            3 => {
                self.perm_remove(group, perm)?;
                self.admin_log(&format!("Permission '{}' revoked from '{desc}'", perm_name(perm)))?;
            }
            _ => {}
        }
        self.security_refresh(v)?;
        Ok(PermClick::Done)
    }

    /// After ProcExistingEdit is granted: the three limited procedure permissions with its dates; after FeeSchedEdit:
    /// AllowFeeEditWhileReceivingClaim.
    fn perm_added_followups(&mut self, group: i64, perm: i64, desc: &str, limited: &[i64; 3], fee_sched: i64, fee_rcv: i64) -> Result<()> {
        if perm == PROC_EXISTING_EDIT {
            for &l in limited {
                if !self.db.select::<GroupPermission>("WHERE UserGroupNum=? AND PermType=?", (group, l))?.is_empty() {
                    continue;
                }
                let base = self.db.select::<GroupPermission>("WHERE UserGroupNum=? AND PermType=?", (group, perm))?.into_iter().next().unwrap_or_default();
                let mut p = GroupPermission { newer_date: base.newer_date, newer_days: base.newer_days, user_group_num: group, perm_type: EnumPermType(l), ..Default::default() };
                self.perm_insert(&mut p)?;
                self.admin_log(&format!("Permission '{}' granted to '{desc}'", perm_name(l)))?;
            }
        } else if perm == fee_sched {
            let mut p = GroupPermission { perm_type: EnumPermType(fee_rcv), user_group_num: group, ..Default::default() };
            self.perm_insert(&mut p)?;
            self.admin_log(&format!("Permission '{}' granted to '{desc}'", perm_name(fee_rcv)))?;
        }
        Ok(())
    }

    /// The date window (FormGroupPermEdit) for a new or existing date-limited permission.
    pub fn security_perm_dates(&mut self, v: &mut SecurityView, mut p: GroupPermission, date: &str, days: &str) -> Result<()> {
        let d = if date.trim().is_empty() { MIN_DATE } else { parse_short_date(date).ok_or_else(|| Error("Please fix data entry errors first.".into()))? };
        let n: i32 = if days.trim().is_empty() {
            0
        } else {
            match days.trim().parse::<i32>() {
                Ok(n) if n >= 0 => n,
                _ => return fail("Please fix data entry errors first."),
            }
        };
        if n as f64 > NEWER_DAYS_MAX as f64 {
            return fail(format!("Days must be less than {NEWER_DAYS_MAX}."));
        }
        p.newer_days = n;
        p.newer_date = d;
        let is_new = p.group_perm_num == 0;
        if is_new {
            self.perm_insert(&mut p)?;
        } else {
            if p.newer_date.year() > 1880 && p.newer_days > 0 {
                return fail("Date or days can be set, but not both.");
            }
            let old = self.db.select_one::<GroupPermission>(p.group_perm_num)?.unwrap_or_default();
            self.db.update(&p, &old)?;
        }
        let desc = self.group_desc(p.user_group_num)?;
        self.admin_log(&format!("Permission '{}' granted to '{desc}'", perm_name(p.perm_type.0)))?;
        if is_new {
            let limited = [perm_by_name("ProcCompleteNote"), perm_by_name("ProcCompleteAddAdj"), perm_by_name("ProcCompleteEditMisc")];
            self.perm_added_followups(p.user_group_num, p.perm_type.0, &desc, &limited, perm_by_name("FeeSchedEdit"), perm_by_name("AllowFeeEditWhileReceivingClaim"))?;
        }
        self.security_refresh(v)
    }

    /// A double click on a date-limited permission the group has: its row for the date window.
    pub fn security_perm_for_dates(&mut self, group: i64, perm: i64) -> Result<Option<GroupPermission>> {
        if !takes_dates(perm) {
            return Ok(None);
        }
        Ok(self.db.select::<GroupPermission>("WHERE UserGroupNum=? AND PermType=?", (group, perm))?.into_iter().next())
    }

    /// The adjustment types denied for a group (all when it has the FKey 0 row), and every type.
    pub fn security_adj_types(&mut self, group: i64) -> Result<(Vec<Def>, Vec<i64>)> {
        let all = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::AdjTypes.0,))?;
        let old = self.db.select::<GroupPermission>("WHERE UserGroupNum=? AND PermType=?", (group, ADJ_DENY))?;
        let chosen = if old.iter().any(|g| g.f_key == 0) { all.iter().map(|d| d.def_num).collect() } else { old.iter().map(|g| g.f_key).collect() };
        Ok((all, chosen))
    }

    /// AdjustmentTypeDenyPermissionChecked after the picker's OK: all types become one FKey 0 row, else a row each.
    pub fn security_adj_types_save(&mut self, v: &mut SecurityView, group: i64, chosen: &[i64]) -> Result<()> {
        let all = self.db.select::<Def>("WHERE Category = ?", (DefCat::AdjTypes.0,))?;
        let old = self.db.select::<GroupPermission>("WHERE UserGroupNum=? AND PermType=?", (group, ADJ_DENY))?;
        let mut keep: Vec<i64> = vec![];
        let mut new_rows: Vec<GroupPermission> = vec![];
        if chosen.len() == all.len() {
            new_rows.push(GroupPermission { user_group_num: group, perm_type: EnumPermType(ADJ_DENY), ..Default::default() });
        } else {
            for &c in chosen {
                match old.iter().find(|g| g.f_key == c) {
                    Some(g) => keep.push(g.group_perm_num),
                    None => new_rows.push(GroupPermission { user_group_num: group, perm_type: EnumPermType(ADJ_DENY), f_key: c, ..Default::default() }),
                }
            }
        }
        // GroupPermissions.Sync: inserts, then deletes of rows no longer listed.
        for mut g in new_rows {
            self.db.insert(&mut g)?;
        }
        for g in old.iter().filter(|g| !keep.contains(&g.group_perm_num)) {
            self.db.execute("DELETE FROM grouppermission WHERE GroupPermNum=?", (g.group_perm_num,))?;
        }
        let desc = self.group_desc(group)?;
        self.admin_log(&format!("Permission '{}' changes made for '{desc}'", perm_name(ADJ_DENY)))?;
        self.security_refresh(v)
    }

    /// Set All for one group (all but Security Admin and the old startup and EHR key ones).
    pub fn security_set_all(&mut self, v: &mut SecurityView, group: i64) -> Result<()> {
        let skip = [SECURITY_ADMIN, perm_by_name("StartupMultiUserOld"), perm_by_name("StartupSingleUserOld"), perm_by_name("EhrKeyAdd")];
        let zero_all = [ADJ_DENY, perm_by_name("DashboardWidget"), REPORTS];
        for p in 0..PERM_COUNT {
            if skip.contains(&p) {
                continue;
            }
            if zero_all.contains(&p) {
                self.db.execute("DELETE FROM grouppermission WHERE UserGroupNum=? AND PermType=?", (group, p))?;
                if p != ADJ_DENY {
                    let mut g = GroupPermission { user_group_num: group, perm_type: EnumPermType(p), ..Default::default() };
                    self.db.insert(&mut g)?;
                }
                continue;
            }
            if self.db.select::<GroupPermission>("WHERE UserGroupNum=? AND PermType=?", (group, p))?.is_empty() {
                let mut g = GroupPermission { user_group_num: group, perm_type: EnumPermType(p), ..Default::default() };
                self.perm_insert(&mut g)?;
            }
        }
        self.security_refresh(v)
    }

    /// Set None for one group (adjustment types: one FKey 0 row denying all).
    pub fn security_set_none(&mut self, v: &mut SecurityView, group: i64) -> Result<()> {
        let skip = [SECURITY_ADMIN, perm_by_name("StartupMultiUserOld"), perm_by_name("StartupSingleUserOld"), perm_by_name("EhrKeyAdd")];
        for p in 0..PERM_COUNT {
            if skip.contains(&p) {
                continue;
            }
            self.db.execute("DELETE FROM grouppermission WHERE PermType=? AND UserGroupNum=?", (p, group))?;
            if p == ADJ_DENY {
                let mut g = GroupPermission { user_group_num: group, perm_type: EnumPermType(p), ..Default::default() };
                self.db.insert(&mut g)?;
            }
        }
        self.security_refresh(v)
    }

    /// The user group window's Save.
    pub fn security_group_save(&mut self, v: &mut SecurityView, g: &mut UserGroup, is_new: bool) -> Result<()> {
        if g.description.is_empty() {
            return fail("Please enter a description.");
        }
        if is_new {
            self.db.insert(g)?;
        } else {
            let old = self.db.select_one::<UserGroup>(g.user_group_num)?.unwrap_or_default();
            self.db.update(&*g, &old)?;
        }
        self.security_signal(InvalidType::Security)?;
        self.security_refresh(v)
    }

    /// The user group window's Delete.
    pub fn security_group_delete(&mut self, v: &mut SecurityView, g: &UserGroup) -> Result<()> {
        let num = g.user_group_num;
        let pref = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|x| x.trim().parse().ok()).unwrap_or(0)) };
        if pref(self, "DefaultUserGroup")? == num {
            return fail("Cannot delete user group that is set as the default user group.");
        }
        if self.db.rows("SELECT COUNT(*) FROM usergroupattach WHERE UserGroupNum=?", (num,))?[0][0].as_i64() != 0 {
            return fail("Must move users to another group first.");
        }
        if pref(self, "SecurityGroupForStudents")? == num {
            return fail("Group is the default group for students and cannot be deleted.  Change the default student group before deleting.");
        }
        if pref(self, "SecurityGroupForInstructors")? == num {
            return fail("Group is the default group for instructors and cannot be deleted.  Change the default instructors group before deleting.");
        }
        self.db.execute("DELETE FROM usergroup WHERE UserGroupNum=?", (num,))?;
        self.db.execute("DELETE FROM grouppermission WHERE UserGroupNum=?", (num,))?;
        self.security_signal(InvalidType::Security)?;
        self.security_refresh(v)
    }

    /// Closing the window.
    pub fn security_close(&mut self) -> Result<()> {
        self.security_signal(InvalidType::Security)
    }

    /// Add User (a blank user) or double-click (the user).
    pub fn security_user_open(&mut self, user: Option<i64>) -> Result<UserEdit> {
        let (u, is_new) = match user {
            Some(n) => (self.db.select_one::<Userod>(n)?.ok_or_else(|| Error("The user was not found.".into()))?, false),
            None => (Userod::default(), true),
        };
        let groups = self.db.select::<UserGroup>("WHERE UserGroupNumCEMT = 0 ORDER BY Description", ())?;
        let mut selected: Vec<i64> = if is_new { vec![] } else { self.db.select::<UserGroupAttach>("WHERE UserNum=?", (u.user_num,))?.into_iter().map(|a| a.user_group_num).collect() };
        selected.retain(|g| groups.iter().any(|x| x.user_group_num == *g));
        if selected.is_empty() {
            if let Some(g) = groups.first() {
                selected.push(g.user_group_num);
            }
        }
        let emps = self.db.select::<Employee>("WHERE IsHidden = 0 ORDER BY FName,LName", ())?;
        let provs = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let emp_index = emps.iter().position(|e| e.employee_num == u.employee_num && u.employee_num != 0).map_or(0, |i| i + 1);
        let prov_index = provs.iter().position(|p| p.prov_num == u.prov_num && u.prov_num != 0).map_or(0, |i| i + 1);
        let alert_cats = self.db.select::<AlertCategory>("", ())?;
        let alert_old = if is_new { vec![] } else { self.db.select::<AlertSub>("WHERE UserNum=?", (u.user_num,))? };
        let alert_selected = alert_cats.iter().map(|c| alert_old.iter().any(|a| a.alert_category_num == c.alert_category_num)).collect();
        let alert_old_copy = alert_old.clone();
        // The Clinics tab (FormUserEdit's load with clinics on).
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let clinics: Vec<Clinic> = crate::clinics::all(&mut self.db)?.into_iter().filter(|c| !c.is_hidden).collect();
        let user_clinics: Vec<i64> = if is_new { vec![] } else { self.db.select::<UserClinic>("WHERE UserNum=?", (u.user_num,))?.into_iter().map(|x| x.clinic_num).collect() };
        let clinic_default = if u.clinic_num == 0 { Some(0) } else { clinics.iter().position(|c| c.clinic_num == u.clinic_num).map(|i| i + 1) };
        let clinic_multi = clinics.iter().map(|c| u.clinic_num != 0 && user_clinics.contains(&c.clinic_num)).collect();
        let all_subscribed = alert_old.iter().any(|a| a.clinic_num == -1);
        let mut alert_clinics = vec![false; clinics.len() + 2];
        if all_subscribed {
            alert_clinics[0] = true;
        } else if alert_old.iter().any(|a| a.clinic_num == 0) {
            alert_clinics[1] = true;
        }
        for (i, c) in clinics.iter().enumerate() {
            if !all_subscribed && alert_old.iter().any(|a| a.clinic_num == c.clinic_num) {
                alert_clinics[i + 2] = true;
            }
        }
        let logoff_pref = if is_new { None } else { self.db.select::<UserOdPref>("WHERE UserNum=? AND FkeyType=?", (u.user_num, UserOdFkeyType::LogOffTimerOverride.0))?.into_iter().next() };
        let logoff = logoff_pref.as_ref().map(|p| p.value_string.clone()).unwrap_or_default();
        Ok(UserEdit {
            is_new,
            selected_groups: selected,
            groups,
            emp_index,
            prov_index,
            emps,
            provs,
            alert_cats,
            alert_selected,
            alert_old,
            logoff_old: logoff.clone(),
            logoff,
            logoff_pref,
            password_typed: None,
            domain_enabled: self.sec_pref_bool("DomainLoginEnabled")?,
            hide_schools: self.sec_pref_bool("EasyHideDentalSchools")?,
            clinics_on,
            clinics,
            clinic_default,
            clinic_multi,
            alert_clinics,
            alert_all_old: alert_old_copy,
            from_add_user: false,
            add_user_admin: true,
            user: u,
        })
    }

    /// The password window's Save (from the Security window, so no current password): the strength rule, then the
    /// stored password in 24.3's SHA3-512 format.
    pub fn security_password_set(&mut self, e: &mut UserEdit, password: &str) -> Result<()> {
        let special = self.sec_pref_bool("PasswordsStrongIncludeSpecial")?;
        let why = password_strength(password, special);
        if self.sec_pref_bool("PasswordsMustBeStrong")? && !why.is_empty() {
            return fail(why);
        }
        e.user.password = hash_password(password);
        e.user.password_is_strong = why.is_empty();
        e.password_typed = Some(password.to_string());
        Ok(())
    }

    /// Unlock after Yes.
    pub fn security_user_unlock(&mut self, e: &mut UserEdit) -> Result<()> {
        let old = self.db.select_one::<Userod>(e.user.user_num)?.unwrap_or_default();
        e.user.date_t_fail = MIN_DATETIME;
        e.user.failed_attempts = 0;
        let mut n = old.clone();
        n.date_t_fail = MIN_DATETIME;
        n.failed_attempts = 0;
        self.db.update(&n, &old)?;
        Ok(())
    }

    /// Userods.Validate.
    fn user_validate(&mut self, is_new: bool, u: &Userod, groups: &[i64]) -> Result<()> {
        let exclude = if is_new { 0 } else { u.user_num };
        if !u.is_hidden {
            let count = |s: &mut Session, cemt: bool| -> Result<i64> {
                if u.user_name.is_empty() {
                    return Ok(1);
                }
                let sql = format!("SELECT COUNT(*) FROM userod WHERE UserName=? AND UserNum !=? {}", if cemt { "AND UserNumCEMT!=0" } else { "" });
                Ok(s.db.rows(&sql, (u.user_name.clone(), exclude))?[0][0].as_i64())
            };
            if count(self, true)? != 0 {
                return fail("UserName already in use by CEMT member.");
            }
            if count(self, false)? != 0 {
                return fail("UserName already in use.");
            }
        }
        if groups.is_empty() {
            return fail("The current user must be in at least one user group.");
        }
        let list = groups.iter().map(|g| g.to_string()).collect::<Vec<_>>().join(",");
        let admin = self.db.rows(&format!("SELECT COUNT(*) FROM grouppermission WHERE PermType='{SECURITY_ADMIN}' AND UserGroupNum IN ({list})"), ())?[0][0].as_i64();
        if !is_new && admin == 0 {
            let others = self.db.rows(
                "SELECT COUNT(*) FROM userod INNER JOIN usergroupattach ON usergroupattach.UserNum=userod.UserNum INNER JOIN grouppermission ON usergroupattach.UserGroupNum=grouppermission.UserGroupNum WHERE grouppermission.PermType=? AND userod.IsHidden=0 AND userod.UserNum != ?",
                (SECURITY_ADMIN, u.user_num),
            )?[0][0]
                .as_i64();
            if others == 0 {
                return fail("At least one user must have Security Admin permission.");
            }
        }
        if u.is_hidden && u.user_num_cemt == 0 && admin != 0 {
            return fail("Admins cannot be hidden.");
        }
        Ok(())
    }

    /// UserGroupAttaches.SyncForUser.
    fn user_sync_groups(&mut self, user: i64, groups: &[i64]) -> Result<()> {
        let old = self.db.select::<UserGroupAttach>("WHERE UserNum=?", (user,))?;
        for &g in groups {
            if !old.iter().any(|a| a.user_group_num == g) {
                let mut a = UserGroupAttach { user_num: user, user_group_num: g, ..Default::default() };
                self.db.insert(&mut a)?;
            }
        }
        for a in old.iter().filter(|a| !groups.contains(&a.user_group_num)) {
            self.db.execute("DELETE FROM usergroupattach WHERE UserGroupAttachNum=?", (a.user_group_attach_num,))?;
        }
        Ok(())
    }

    /// The user window's Save (butSave_Click, without clinics).
    pub fn security_user_save(&mut self, e: &mut UserEdit) -> Result<()> {
        if e.user.user_name.is_empty() {
            return fail("Please enter a username.");
        }
        if e.is_new && e.user.user_name != e.user.user_name.trim_end() {
            return fail("User Name cannot end with white space.");
        }
        if !e.from_add_user && e.is_new && self.sec_pref_bool("PasswordsMustBeStrong")? && e.password_typed.as_deref().is_none_or(|p| p.trim().is_empty()) {
            return fail("Password may not be blank when the strong password feature is turned on.");
        }
        if e.clinics_on && e.clinic_default.is_none() {
            return fail("This user does not have a User Default Clinic set.  Please choose one to continue.");
        }
        if e.selected_groups.is_empty() {
            return fail("Users must have at least one user group associated. Please select a user group to continue.");
        }
        if e.from_add_user && !e.add_user_admin {
            let def: i64 = self.db.pref("DefaultUserGroup")?.and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            if e.selected_groups.len() != 1 || !e.selected_groups.contains(&def) {
                e.selected_groups = vec![def];
                return fail("This user must be assigned to the default user group.");
            }
        }
        if !(e.logoff.is_empty() || e.logoff.parse::<i32>().is_ok_and(|m| m >= 0)) {
            return fail("Invalid 'Automatic logoff time in minutes'.\r\nMust be blank, 0, or a positive integer.");
        }
        // The restricted-to clinics; a default clinic outside them is refused.
        let restricted: Vec<i64> = if e.clinics_on { e.clinics.iter().zip(&e.clinic_multi).filter(|(_, s)| **s).map(|(c, _)| c.clinic_num).collect() } else { vec![] };
        if !restricted.is_empty() {
            let def = e.clinic_default.unwrap_or(0);
            let def_num = if def == 0 { None } else { e.clinics.get(def - 1).map(|c| c.clinic_num) };
            if def_num.is_none_or(|d| !restricted.contains(&d)) {
                // 24.3 indexes the list with "All" picked as -1 and throws; with a clinic picked it refuses.
                return fail("User cannot have a default clinic that they are not restricted to.");
            }
        }
        // The groups in the window's order (the list is by description).
        let groups: Vec<i64> = e.groups.iter().map(|g| g.user_group_num).filter(|g| e.selected_groups.contains(g)).collect();
        e.user.clinic_num = match (e.clinics_on, e.clinic_default) {
            (true, Some(i)) if i > 0 => e.clinics[i - 1].clinic_num,
            _ => 0,
        };
        e.user.clinic_is_restricted = !restricted.is_empty();
        e.user.employee_num = if e.emp_index == 0 { 0 } else { e.emps[e.emp_index - 1].employee_num };
        // A provider no longer linked (or linked to another) stops being an instructor.
        let new_prov = if e.prov_index == 0 { 0 } else { e.provs[e.prov_index - 1].prov_num };
        if let Some(p) = self.db.select_one::<Provider>(e.user.prov_num)? {
            let mut n = p.clone();
            if new_prov == 0 || p.prov_num != new_prov {
                n.is_instructor = false;
            }
            self.db.update(&n, &p)?;
        }
        e.user.prov_num = new_prov;
        let user_log = self.user.clone();
        if e.is_new {
            let admin_groups: Vec<i64> = self.db.select::<GroupPermission>("WHERE PermType=?", (SECURITY_ADMIN,))?.into_iter().map(|g| g.user_group_num).collect();
            if e.user.is_hidden && groups.iter().any(|g| admin_groups.contains(g)) {
                return fail("Admins cannot be hidden.");
            }
            self.user_validate(true, &e.user, &groups)?;
            self.db.insert(&mut e.user)?;
            self.user_sync_groups(e.user.user_num, &groups)?;
            security_log::write(&mut self.db, &user_log, EnumPermType::AddNewUser, 0, &format!("New user '{}' added", e.user.user_name), 0)?;
        } else {
            let old_groups: Vec<i64> = self.db.select::<UserGroupAttach>("WHERE UserNum=?", (e.user.user_num,))?.into_iter().map(|a| a.user_group_num).collect();
            self.user_validate(false, &e.user, &groups)?;
            let old = self.db.select_one::<Userod>(e.user.user_num)?.unwrap_or_default();
            self.db.update(&e.user, &old)?;
            self.user_sync_groups(e.user.user_num, &groups)?;
            if e.user.user_num == self.user.user_num {
                self.user = e.user.clone();
            }
            let desc = |s: &mut Session, list: Vec<i64>| -> Result<String> {
                let mut names = vec![];
                for g in list {
                    names.push(s.group_desc(g)?);
                }
                Ok(names.join(", "))
            };
            let removed: Vec<i64> = e.groups.iter().map(|g| g.user_group_num).filter(|g| old_groups.contains(g) && !groups.contains(g)).collect();
            let added: Vec<i64> = groups.iter().copied().filter(|g| !old_groups.contains(g)).collect();
            let me = self.user.user_name.clone();
            if !removed.is_empty() {
                let t = format!("User {} removed from User group(s): {} by: {me}", e.user.user_name, desc(self, removed)?);
                self.admin_log(&t)?;
            }
            if !added.is_empty() {
                let t = format!("User {} added to User group(s): {} by: {me}", e.user.user_name, desc(self, added)?);
                self.admin_log(&t)?;
            }
        }
        // UserClinics.Sync: the new rows are inserted, then the old ones deleted.
        let old_uc = self.db.select::<UserClinic>("WHERE UserNum=? ORDER BY UserClinicNum", (e.user.user_num,))?;
        for c in &restricted {
            let mut uc = UserClinic { user_num: e.user.user_num, clinic_num: *c, ..Default::default() };
            self.db.insert(&mut uc)?;
        }
        for uc in &old_uc {
            self.db.execute("DELETE FROM userclinic WHERE UserClinicNum=?", (uc.user_clinic_num,))?;
        }
        if !restricted.is_empty() || !old_uc.is_empty() {
            self.security_signal(InvalidType::UserClinics)?;
        }
        self.security_signal(InvalidType::Security)?;
        // Alert subscriptions (no clinics: clinic 0).
        let mut prefs_changed = false;
        let chosen: Vec<i64> = e.alert_cats.iter().zip(&e.alert_selected).filter(|(_, s)| **s).map(|(c, _)| c.alert_category_num).collect();
        if !e.clinics_on {
            for c in &chosen {
                if !e.alert_old.iter().any(|a| a.alert_category_num == *c) {
                    let mut a = AlertSub { user_num: e.user.user_num, clinic_num: 0, alert_category_num: *c, ..Default::default() };
                    self.db.insert(&mut a)?;
                }
            }
            for a in e.alert_old.iter().filter(|a| !chosen.contains(&a.alert_category_num)) {
                self.db.execute("DELETE FROM alertsub WHERE AlertSubNum=?", (a.alert_sub_num,))?;
            }
        } else {
            // The clinics picked for alerts: All (-1) alone when chosen, Headquarters (0), then the clinics.
            let mut clinic_nums: Vec<i64> = vec![];
            for (i, sel) in e.alert_clinics.iter().enumerate() {
                if !*sel {
                    continue;
                }
                if i == 0 {
                    clinic_nums.push(-1);
                    break;
                }
                clinic_nums.push(if i == 1 { 0 } else { e.clinics[i - 2].clinic_num });
            }
            let old = e.alert_all_old.clone();
            let kept: Vec<i64> = old.iter().filter(|a| chosen.contains(&a.alert_category_num) && clinic_nums.contains(&a.clinic_num)).map(|a| a.alert_sub_num).collect();
            for c in &chosen {
                for cl in &clinic_nums {
                    if !old.iter().any(|a| a.clinic_num == *cl && a.alert_category_num == *c) {
                        let mut a = AlertSub { user_num: e.user.user_num, clinic_num: *cl, alert_category_num: *c, ..Default::default() };
                        self.db.insert(&mut a)?;
                    }
                }
            }
            for a in old.iter().filter(|a| !kept.contains(&a.alert_sub_num)) {
                self.db.execute("DELETE FROM alertsub WHERE AlertSubNum=?", (a.alert_sub_num,))?;
            }
        }
        // The log-off override.
        if e.logoff.is_empty() && !e.logoff_old.is_empty() {
            if let Some(p) = &e.logoff_pref {
                self.db.execute("DELETE FROM userodpref WHERE UserOdPrefNum=?", (p.user_od_pref_num,))?;
            }
            prefs_changed = true;
        } else if e.logoff != e.logoff_old {
            match e.logoff_pref.clone() {
                Some(old) => {
                    let mut n = old.clone();
                    n.value_string = e.logoff.clone();
                    self.db.update(&n, &old)?;
                }
                None => {
                    let mut n = UserOdPref { fkey: 0, fkey_type: UserOdFkeyType::LogOffTimerOverride, user_num: e.user.user_num, value_string: e.logoff.clone(), ..Default::default() };
                    self.db.insert(&mut n)?;
                }
            }
            prefs_changed = true;
        }
        // The DoseSpot user ID (eRx) row: 24.3's window makes an empty one for clinic 0 when the user has none.
        if let Some(erx) = self.db.rows("SELECT ProgramNum FROM program WHERE ProgName='eRx'", ())?.first().map(|r| r[0].as_i64()) {
            let have = self.db.select::<UserOdPref>("WHERE UserNum=? AND Fkey=? AND FkeyType=? AND ClinicNum=0", (e.user.user_num, erx, UserOdFkeyType::Program.0))?;
            if have.is_empty() {
                let mut n = UserOdPref { user_num: e.user.user_num, fkey: erx, fkey_type: UserOdFkeyType::Program, ..Default::default() };
                self.db.insert(&mut n)?;
                prefs_changed = true;
            }
        }
        if prefs_changed {
            let mut sig = Signalod { i_type: InvalidType::UserOdPrefs, f_key: self.user.user_num, f_key_type: "UserOd".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        e.is_new = false;
        Ok(())
    }

    /// Copy User after the password window: a new user named "name(Copy)" (or "(Copy)(2)"...) in the same groups,
    /// with the same clinic settings.
    pub fn security_user_copy(&mut self, v: &mut SecurityView, from: i64, password: &str) -> Result<i64> {
        let Some(src) = self.db.select_one::<Userod>(from)? else { return fail("Please select a user.") };
        let base = format!("{}(Copy)", src.user_name);
        let mut name = base.clone();
        let mut attempt = 1;
        while self.db.rows("SELECT COUNT(*) FROM userod WHERE UserName=? AND UserNum !=0", (name.clone(),))?[0][0].as_i64() != 0 {
            if attempt > 100 {
                return fail("Could not generate a unique username.");
            }
            attempt += 1;
            name = format!("{base}({attempt})");
        }
        let special = self.sec_pref_bool("PasswordsStrongIncludeSpecial")?;
        let why = password_strength(password, special);
        if self.sec_pref_bool("PasswordsMustBeStrong")? && !why.is_empty() {
            return fail(why);
        }
        let mut u = Userod {
            user_name: name,
            password: hash_password(password),
            password_is_strong: why.is_empty(),
            clinic_is_restricted: src.clinic_is_restricted,
            clinic_num: src.clinic_num,
            ..Default::default()
        };
        self.db.insert(&mut u)?;
        let groups: Vec<i64> = self.db.select::<UserGroupAttach>("WHERE UserNum=?", (from,))?.into_iter().map(|a| a.user_group_num).collect();
        self.user_sync_groups(u.user_num, &groups)?;
        // The source's clinic restrictions and alert subscriptions are copied (UserClinics.Sync, AlertSubs.Sync).
        for uc in self.db.select::<UserClinic>("WHERE UserNum=? ORDER BY UserClinicNum", (from,))? {
            let mut n = UserClinic { user_num: u.user_num, clinic_num: uc.clinic_num, ..Default::default() };
            self.db.insert(&mut n)?;
        }
        for a in self.db.select::<AlertSub>("WHERE UserNum=? ORDER BY AlertSubNum", (from,))? {
            let mut n = AlertSub { user_num: u.user_num, clinic_num: a.clinic_num, alert_category_num: a.alert_category_num, ..Default::default() };
            self.db.insert(&mut n)?;
        }
        self.security_signal(InvalidType::Security)?;
        self.security_signal(InvalidType::UserClinics)?;
        self.security_refresh(v)?;
        Ok(u.user_num)
    }

    /// Global Security Settings as it loads.
    pub fn global_security_open(&mut self) -> Result<GlobalSecurity> {
        let lock_days: i64 = self.db.pref("SecurityLockDays")?.and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        let lock_date = self.db.pref("SecurityLockDate")?.and_then(|x| chrono::NaiveDate::parse_from_str(x.get(..10).unwrap_or(""), "%Y-%m-%d").ok()).unwrap_or(MIN_DATE);
        let backup = self.db.pref("BackupReminderLastDateRun")?.unwrap_or_default();
        let admin: Vec<i64> = self.db.select::<GroupPermission>("WHERE PermType=? AND FKey=0", (SECURITY_ADMIN,))?.into_iter().map(|g| g.user_group_num).collect();
        let groups: Vec<UserGroup> = self.db.select::<UserGroup>("WHERE UserGroupNumCEMT = 0 ORDER BY Description", ())?.into_iter().filter(|g| !admin.contains(&g.user_group_num)).collect();
        let def: i64 = self.db.pref("DefaultUserGroup")?.and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        Ok(GlobalSecurity {
            logoff_minutes: self.db.pref("SecurityLogOffAfterMinutes")?.and_then(|x| x.trim().parse::<i64>().ok()).unwrap_or(0).to_string(),
            allow_override: self.sec_pref_bool("SecurityLogOffAllowUserOverride")?,
            must_be_strong: self.sec_pref_bool("PasswordsMustBeStrong")?,
            include_special: self.sec_pref_bool("PasswordsStrongIncludeSpecial")?,
            weak_to_strong: self.sec_pref_bool("PasswordsWeakChangeToStrong")?,
            timecard_security: self.sec_pref_bool("TimecardSecurityEnabled")?,
            cant_edit_past: self.sec_pref_bool("TimecardUsersCantEditPastPayPeriods")?,
            cant_edit_own: self.sec_pref_bool("TimecardUsersDontEditOwnCard")?,
            domain_enabled: self.sec_pref_bool("DomainLoginEnabled")?,
            domain_path: self.db.pref("DomainLoginPath")?.unwrap_or_default(),
            logoff_windows: self.sec_pref_bool("SecurityLogOffWithWindows")?,
            manual_user_name: self.sec_pref_bool("UserNameManualEntry")?,
            badge_password: self.sec_pref_bool("SecurityBadgesRequirePassword")?,
            disable_backup_reminder: backup.starts_with("9999-11-30"),
            lock_days: if lock_days > 0 { lock_days.to_string() } else { String::new() },
            lock_date: if lock_date.year() > 1880 { short_date_raw(lock_date) } else { String::new() },
            lock_locked: self.sec_pref_bool("CentralManagerSecurityLock")?,
            default_group: groups.iter().position(|g| g.user_group_num == def),
            groups,
        })
    }

    fn sec_pref_set(&mut self, name: &str, value: &str) -> Result<bool> {
        if self.db.pref(name)?.as_deref() == Some(value) {
            return Ok(false);
        }
        self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (value.to_string(), name.to_string()))?;
        Ok(true)
    }

    /// Global Security Settings' Save.
    pub fn global_security_save(&mut self, g: &GlobalSecurity) -> Result<()> {
        let Ok(minutes) = g.logoff_minutes.trim().parse::<i32>() else { return fail("Please enter a numeric minute value.") };
        if minutes < 0 {
            return fail("Log off after minutes is invalid.");
        }
        self.security_signal(InvalidType::Security)?;
        let b = |x: bool| if x { "1" } else { "0" };
        let mut changed = false;
        changed |= self.sec_pref_set("TimecardSecurityEnabled", b(g.timecard_security))?;
        changed |= self.sec_pref_set("TimecardUsersCantEditPastPayPeriods", b(g.cant_edit_past))?;
        changed |= self.sec_pref_set("TimecardUsersDontEditOwnCard", b(g.cant_edit_own))?;
        changed |= self.sec_pref_set("SecurityLogOffWithWindows", b(g.logoff_windows))?;
        changed |= self.sec_pref_set("UserNameManualEntry", b(g.manual_user_name))?;
        changed |= self.sec_pref_set("SecurityBadgesRequirePassword", b(g.badge_password))?;
        changed |= self.sec_pref_set("PasswordsStrongIncludeSpecial", b(g.include_special))?;
        changed |= self.sec_pref_set("PasswordsWeakChangeToStrong", b(g.weak_to_strong))?;
        changed |= self.sec_pref_set("SecurityLogOffAfterMinutes", &minutes.to_string())?;
        changed |= self.sec_pref_set("DomainLoginPath", &g.domain_path)?;
        changed |= self.sec_pref_set("DomainLoginEnabled", b(g.domain_enabled))?;
        let def = g.default_group.and_then(|i| g.groups.get(i)).map_or(0, |x| x.user_group_num);
        changed |= self.sec_pref_set("DefaultUserGroup", &def.to_string())?;
        changed |= self.sec_pref_set("SecurityLogOffAllowUserOverride", b(g.allow_override))?;
        if self.sec_pref_set("PasswordsMustBeStrong", b(g.must_be_strong))? && !g.must_be_strong {
            changed = true;
            self.db.execute("UPDATE userod SET PasswordIsStrong=0", ())?;
        }
        // BackupReminderLastDateRun: a far date disables the reminder, else today (as a date and time).
        let cur = self.db.pref("BackupReminderLastDateRun")?.unwrap_or_default();
        let cur_dt = chrono::NaiveDateTime::parse_from_str(&cur, "%Y-%m-%d %H:%M:%S").ok().or_else(|| chrono::NaiveDate::parse_from_str(cur.get(..10).unwrap_or(""), "%Y-%m-%d").ok().map(|d| d.and_hms_opt(0, 0, 0).unwrap()));
        let new_dt = if g.disable_backup_reminder { chrono::NaiveDate::from_ymd_opt(9999, 11, 30).unwrap().and_hms_opt(23, 59, 59).unwrap() } else { self.today().and_hms_opt(0, 0, 0).unwrap() };
        if cur_dt != Some(new_dt) {
            self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName='BackupReminderLastDateRun'", (new_dt.format("%Y-%m-%d %H:%M:%S").to_string(),))?;
            changed = true;
        }
        if changed {
            self.security_signal(InvalidType::Prefs)?;
        }
        Ok(())
    }

    /// The global lock date window's Save (FormSecurityLock). `yes_disable` answers the more-than-ten-years question
    /// (None: Cancel).
    pub fn security_lock_save(&mut self, date: &str, days: &str, includes_admin: bool, yes_disable: Option<bool>) -> Result<()> {
        let d = if date.trim().is_empty() { MIN_DATE } else { parse_short_date(date).ok_or_else(|| Error("Please fix error first.".into()))? };
        let mut n: i64 = if days.trim().is_empty() {
            0
        } else {
            match days.trim().parse() {
                Ok(n) => n,
                Err(_) => return fail("Invalid number of days."),
            }
        };
        if n < 0 {
            n = 0;
        }
        if n > 3650 {
            match yes_disable {
                None => return Ok(()),
                Some(true) => n = 0,
                Some(false) => {}
            }
        }
        let old_date = self.db.pref("SecurityLockDate")?.and_then(|x| chrono::NaiveDate::parse_from_str(x.get(..10).unwrap_or(""), "%Y-%m-%d").ok()).unwrap_or(MIN_DATE);
        let old_days: i64 = self.db.pref("SecurityLockDays")?.and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        let old_admin = self.sec_pref_bool("SecurityLockIncludesAdmin")?;
        let c1 = self.sec_pref_set("SecurityLockDate", &d.format("%Y-%m-%d").to_string())?;
        let c2 = self.sec_pref_set("SecurityLockDays", &n.to_string())?;
        let c3 = self.sec_pref_set("SecurityLockIncludesAdmin", if includes_admin { "1" } else { "0" })?;
        if c1 | c2 | c3 {
            self.security_signal(InvalidType::Prefs)?;
            // CreateSecurityLog: old values as 24.3's text boxes show them.
            // 24.3 compares against "01/01/0001", which its short dates never are, so an empty lock reads "1/1/0001";
            // the date box shows the date as it reformatted it.
            let old_text = if old_date == MIN_DATE { "1/1/0001".to_string() } else { short_date_raw(old_date) };
            let new_text = if date.trim().is_empty() { String::new() } else { short_date_raw(d) };
            let mut s = String::new();
            if old_text != new_text {
                s += &format!("Global Lock Date changed from '{old_text}' to '{new_text}'\r\n");
            }
            if old_days.to_string() != n.to_string() {
                s += &format!("Global Lock Days changed from '{old_days}' to '{n}'\r\n");
            }
            if old_admin != includes_admin {
                let t = |x: bool| if x { "True" } else { "False" };
                s += &format!("Lock includes administrators changed from '{}' to '{}'\r\n", t(old_admin), t(includes_admin));
            }
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::SecurityGlobal, 0, &s, 0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_read_back() {
        let stored = hash_password("Abcdefg1");
        assert!(stored.starts_with("SHA3_512$"));
        assert_eq!(stored.split('$').nth(1).unwrap().len(), 88, "64 bytes in base 64");
        let parts: Vec<&str> = stored.split('$').collect();
        let again = STANDARD.encode(sha3::Sha3_512::digest(crate::auth::utf16(&format!("{}Abcdefg1", parts[1]))));
        assert_eq!(parts[2], again);
        assert_eq!(hash_password("").split('$').nth(2), Some(""));
    }

    #[test]
    fn strength() {
        assert_eq!(password_strength("Abcdefg1", false), "");
        assert!(password_strength("abcdefg1", false).contains("capital"));
        assert!(password_strength("Abcdefg1", true).contains("special"));
    }

    #[test]
    fn tree_has_every_section() {
        assert!(TREE.iter().any(|t| t.1 == "Main Menu"));
        assert_eq!(perm_name(24), "SecurityAdmin");
        assert!(takes_dates(perm_by_name("ProcDelete")));
    }
}
