//! Clinics: the clinic list and the user's clinics (Clinics, UserClinics), the clinic this workstation works in
//! (Clinics.ClinicNum with LoadClinicNumForUser, SetClinicNum and LogOff), Setup > Clinics (FormClinics,
//! FormClinicEdit) and turning the feature on (FormShowFeatures' clinic box).
use crate::{fail, security_log, Result, Session};
use cd_db::Db;
use cd_model::*;
use std::sync::atomic::{AtomicI64, Ordering};

/// Clinics._clinicNum: the clinic this workstation works in; 0 is headquarters (and always 0 with clinics off).
static CURRENT: AtomicI64 = AtomicI64::new(0);
/// Clinics._clinicNumT: set with _clinicNum by SetClinicNum and never cleared by LogOff or the log-on load, so 24.3
/// keeps the last clinic chosen in a running program over a log off and back on.
static CURRENT_T: AtomicI64 = AtomicI64::new(0);

/// Clinics.ClinicNum: _clinicNumT when set, else _clinicNum.
pub fn current() -> i64 {
    let t = CURRENT_T.load(Ordering::Relaxed);
    if t > 0 {
        return t;
    }
    CURRENT.load(Ordering::Relaxed)
}

/// Sets _clinicNum only (the log-on load and LogOff).
pub fn set_current_raw(clinic_num: i64) {
    CURRENT.store(clinic_num, Ordering::Relaxed)
}

/// Sets both (SetClinicNum), and tests.
pub fn set_current_both(clinic_num: i64) {
    CURRENT.store(clinic_num, Ordering::Relaxed);
    CURRENT_T.store(clinic_num, Ordering::Relaxed);
}

/// The EasyNoClinics setting alone (the Show Features box), for the few places 24.3 reads PrefName.EasyNoClinics
/// directly: the main window's Clinics menu items, so Setup > Clinics shows before the first clinic exists.
pub fn setting_on(db: &mut Db) -> Result<bool> {
    let v = db.pref("EasyNoClinics")?.unwrap_or_default();
    Ok(!matches!(v.trim(), "1" | "true" | "True"))
}

/// PrefC.HasClinicsEnabled: the setting on and at least one clinic in the short (not hidden) list, as 24.3's
/// `!GetBool(EasyNoClinics) && Clinics.GetCount(true)>0` (and Prefs.HasClinicsEnabledNoCache) counts it.
pub fn enabled(db: &mut Db) -> Result<bool> {
    if !setting_on(db)? {
        return Ok(false);
    }
    Ok(db.rows("SELECT COUNT(*) FROM clinic WHERE IsHidden = 0", ())?[0][0].as_i64() > 0)
}

/// The clinic cache: every clinic, by Abbr when ClinicListIsAlphabetical is on, else by ItemOrder (read as 24.3 reads it).
pub fn all(db: &mut Db) -> Result<Vec<Clinic>> {
    let alpha = matches!(db.pref("ClinicListIsAlphabetical")?.unwrap_or_default().trim(), "1" | "true" | "True");
    let order = if alpha { "Abbr" } else { "ItemOrder" };
    Ok(db.query_text::<Clinic>(&format!("SELECT * FROM clinic ORDER BY {order}"))?)
}

/// Clinics.GetForUserod: the user's clinics, not hidden; all of them unless clinics are on and the user is restricted
/// (with a default clinic). With `hq`, the practice as clinic 0 first.
pub fn for_user(db: &mut Db, user: &Userod, hq: bool) -> Result<Vec<Clinic>> {
    let mut list = Vec::new();
    if hq {
        list.push(practice_as_clinic_zero(db)?);
    }
    list.extend(all(db)?.into_iter().filter(|c| !c.is_hidden));
    if !enabled(db)? || !user.clinic_is_restricted || user.clinic_num == 0 {
        return Ok(list);
    }
    let mine = user_clinic_nums(db, user.user_num)?;
    list.retain(|c| mine.contains(&c.clinic_num));
    Ok(list)
}

/// Clinics.GetAllForUserod: as for_user, hidden clinics included, no headquarters.
pub fn all_for_user(db: &mut Db, user: &Userod) -> Result<Vec<Clinic>> {
    let list = all(db)?;
    if !enabled(db)? || !user.clinic_is_restricted || user.clinic_num == 0 {
        return Ok(list);
    }
    let mine = user_clinic_nums(db, user.user_num)?;
    Ok(list.into_iter().filter(|c| mine.contains(&c.clinic_num)).collect())
}

fn user_clinic_nums(db: &mut Db, user_num: i64) -> Result<Vec<i64>> {
    Ok(db.select::<UserClinic>("WHERE UserNum = ?", (user_num,))?.into_iter().map(|u| u.clinic_num).collect())
}

/// Clinics.GetPracticeAsClinicZero (the parts a list shows).
pub fn practice_as_clinic_zero(db: &mut Db) -> Result<Clinic> {
    let p = |db: &mut Db, n: &str| db.pref(n).map(|v| v.unwrap_or_default());
    Ok(Clinic {
        clinic_num: 0,
        abbr: p(db, "PracticeTitle")?,
        description: p(db, "PracticeTitle")?,
        address: p(db, "PracticeAddress")?,
        address2: p(db, "PracticeAddress2")?,
        city: p(db, "PracticeCity")?,
        state: p(db, "PracticeST")?,
        zip: p(db, "PracticeZip")?,
        phone: p(db, "PracticePhone")?,
        fax: p(db, "PracticeFax")?,
        ..Default::default()
    })
}

/// Clinics.GetAbbr: "" for an unknown clinic; hidden ones too.
pub fn abbr(db: &mut Db, clinic_num: i64) -> Result<String> {
    Ok(db.select_one::<Clinic>(clinic_num)?.map(|c| c.abbr).unwrap_or_default())
}

/// Clinics.GetDesc: "" for an unknown clinic; hidden ones too.
pub fn desc(db: &mut Db, clinic_num: i64) -> Result<String> {
    Ok(db.select_one::<Clinic>(clinic_num)?.map(|c| c.description).unwrap_or_default())
}

fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

impl Session {
    /// UserOdPrefs.GetByUserAndFkeyType(user, ClinicLast).
    fn clinic_last_prefs(&mut self) -> Result<Vec<UserOdPref>> {
        Ok(self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (self.user.user_num, UserOdFkeyType::ClinicLast.0))?)
    }

    fn user_od_prefs_signal(&mut self) -> Result<()> {
        // Signalods.SetInvalid(UserOdPrefs) names the user (FKeyType UserOd).
        let mut sig = Signalod { i_type: InvalidType::UserOdPrefs, f_key: self.user.user_num, f_key_type: "UserOd".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// The local computer's computerpref row (ComputerPrefs.LocalComputer), if any.
    fn local_computer_pref(&mut self) -> Result<Option<ComputerPref>> {
        Ok(self.db.select::<ComputerPref>("WHERE ComputerName = ?", (computer_name(),))?.into_iter().next())
    }

    /// Clinics.LoadClinicNumForUser, at log on: the clinic to start in by ClinicTrackLast.
    pub fn clinic_load_for_user(&mut self) -> Result<()> {
        set_current_raw(0);
        if !enabled(&mut self.db)? {
            return Ok(());
        }
        let user = self.user.clone();
        let list = for_user(&mut self.db, &user, false)?;
        let track = self.db.pref("ClinicTrackLast")?.unwrap_or_default();
        match track.as_str() {
            "Workstation" => {
                let comp = self.local_computer_pref()?.map(|c| c.clinic_num).unwrap_or(0);
                if user.clinic_is_restricted && user.clinic_num != comp {
                    if list.iter().any(|c| c.clinic_num == comp) {
                        set_current_raw(comp);
                    } else {
                        set_current_raw(user.clinic_num);
                    }
                } else {
                    set_current_raw(comp);
                }
            }
            "User" => {
                let mut prefs = self.clinic_last_prefs()?;
                if prefs.is_empty() {
                    let mut p = UserOdPref { user_num: user.user_num, fkey_type: UserOdFkeyType::ClinicLast, fkey: user.clinic_num, ..Default::default() };
                    self.db.insert(&mut p)?;
                    prefs.push(p);
                    self.user_od_prefs_signal()?;
                }
                if !list.iter().any(|c| c.clinic_num == prefs[0].fkey) {
                    return Ok(());
                }
                set_current_raw(prefs[0].fkey);
            }
            _ => {
                if list.iter().any(|c| c.clinic_num == user.clinic_num) {
                    set_current_raw(user.clinic_num);
                }
            }
        }
        Ok(())
    }

    /// Clinics.SetClinicNum: the main window's clinic choice, saved for the user when ClinicTrackLast is "User".
    pub fn clinic_set(&mut self, clinic_num: i64) -> Result<()> {
        if CURRENT.load(Ordering::Relaxed) == clinic_num && CURRENT_T.load(Ordering::Relaxed) == clinic_num {
            return Ok(());
        }
        set_current_both(clinic_num);
        if self.db.pref("ClinicTrackLast")?.unwrap_or_default() != "User" {
            return Ok(());
        }
        let prefs = self.clinic_last_prefs()?;
        if !prefs.is_empty() {
            let mut changed = false;
            for old in prefs {
                let mut n = old.clone();
                n.fkey = clinic_num;
                if self.db.update(&n, &old)? {
                    changed = true;
                }
            }
            if changed {
                self.user_od_prefs_signal()?;
            }
            return Ok(());
        }
        let mut p = UserOdPref { user_num: self.user.user_num, fkey_type: UserOdFkeyType::ClinicLast, fkey: clinic_num, ..Default::default() };
        self.db.insert(&mut p)?;
        self.user_od_prefs_signal()
    }

    /// Clinics.LogOff: the workstation's clinic saved (Workstation) and the user's last clinic upserted, then headquarters.
    pub fn clinic_log_off(&mut self) -> Result<()> {
        if !enabled(&mut self.db)? {
            set_current_raw(0);
            return Ok(());
        }
        let cur = current();
        if self.db.pref("ClinicTrackLast")?.unwrap_or_default() == "Workstation" {
            if let Some(old) = self.local_computer_pref()? {
                let mut n = old.clone();
                n.clinic_num = cur;
                self.db.update(&n, &old)?;
            }
        }
        let prefs = self.clinic_last_prefs()?;
        if prefs.is_empty() {
            let mut p = UserOdPref { user_num: self.user.user_num, fkey_type: UserOdFkeyType::ClinicLast, fkey: cur, ..Default::default() };
            self.db.insert(&mut p)?;
        }
        let mut changed = false;
        for old in prefs {
            let mut n = old.clone();
            n.fkey = cur;
            if self.db.update(&n, &old)? {
                changed = true;
            }
        }
        if changed {
            self.user_od_prefs_signal()?;
        }
        set_current_raw(0);
        Ok(())
    }

    /// The main window's clinic menu (RefreshMenuClinics): Headquarters (unless the user is restricted) then the user's
    /// clinics, each with whether it is the current one. Over 29 clinics 24.3 opens a picker instead (`picker` true).
    pub fn clinic_menu(&mut self) -> Result<ClinicMenu> {
        let user = self.user.clone();
        let list = for_user(&mut self.db, &user, false)?;
        let mut items = Vec::new();
        if !user.clinic_is_restricted {
            items.push((0, "Headquarters".to_string()));
        }
        for c in &list {
            items.push((c.clinic_num, c.abbr.clone()));
        }
        Ok(ClinicMenu { picker: list.len() >= 30, items, current: current() })
    }
}

/// The main window's Clinics menu.
#[derive(Clone, Debug, Default)]
pub struct ClinicMenu {
    pub picker: bool,
    pub items: Vec<(i64, String)>,
    pub current: i64,
}

// ---------------------------------------------------------------------------------------------------------------
// Setup > Clinics (FormClinics)

/// FormClinics' working state.
#[derive(Clone, Debug, Default)]
pub struct ClinicsView {
    pub list: Vec<Clinic>,
    pub old: Vec<Clinic>,
    pub alphabetical: bool,
    pub show_hidden: bool,
    /// DoIncludeHQInList (Setup opens with it).
    pub include_hq: bool,
    pub counts: Vec<(i64, i64)>,
    pub specialties: Vec<DefLink>,
    pub changed: bool,
}

/// A row of the clinics grid: (clinic, Abbr, Description, Specialty, Pat Count, Hidden).
pub type ClinicRow = (i64, [String; 5]);

impl ClinicsView {
    /// ClinicSort.
    pub fn sort(&mut self) {
        let (alpha, hq) = (self.alphabetical, self.include_hq);
        self.list.sort_by(|x, y| clinic_cmp(x, y, alpha, hq));
    }

    /// FillGrid (setup mode): the rows shown.
    pub fn rows(&self, spec_names: &[(i64, String)]) -> Vec<ClinicRow> {
        let mut out = Vec::new();
        for c in &self.list {
            if !self.show_hidden && c.is_hidden {
                continue;
            }
            let specs: Vec<String> = self
                .specialties
                .iter()
                .filter(|l| l.f_key == c.clinic_num)
                .filter_map(|l| spec_names.iter().find(|(d, _)| *d == l.def_num).map(|(_, n)| n.clone()))
                .filter(|n| !n.trim().is_empty())
                .collect();
            let count = self.counts.iter().find(|(n, _)| *n == c.clinic_num).map_or(0, |(_, k)| *k);
            out.push((
                c.clinic_num,
                [
                    if c.clinic_num == 0 { String::new() } else { c.abbr.clone() },
                    c.description.clone(),
                    specs.join(","),
                    count.to_string(),
                    if c.is_hidden { "X".into() } else { String::new() },
                ],
            ));
        }
        out
    }

    /// Up (FormClinics.butUp_Click) on the shown row `i`.
    pub fn up(&mut self, shown: &[i64], i: usize) {
        if i == 0 || (self.include_hq && i == 1) || i >= shown.len() {
            return;
        }
        self.swap(shown[i], shown[i - 1], -1);
    }

    /// Down on the shown row `i`.
    pub fn down(&mut self, shown: &[i64], i: usize) {
        if i + 1 >= shown.len() || (self.include_hq && i == 0) {
            return;
        }
        self.swap(shown[i], shown[i + 1], 1);
    }

    fn swap(&mut self, src: i64, dst: i64, step: i32) {
        let (Some(si), Some(di)) = (self.list.iter().position(|c| c.clinic_num == src), self.list.iter().position(|c| c.clinic_num == dst)) else { return };
        if self.list[si].item_order == self.list[di].item_order {
            self.list[si].item_order += step;
        } else {
            let o = self.list[si].item_order;
            self.list[si].item_order = self.list[di].item_order;
            self.list[di].item_order = o;
        }
        self.sort();
    }
}

/// .NET's string.CompareTo (culture order) approximated by a case-insensitive compare, then ordinal.
fn str_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

fn clinic_cmp(x: &Clinic, y: &Clinic, alpha: bool, hq: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if hq {
        if x.clinic_num == 0 && y.clinic_num != 0 {
            return Less;
        }
        if y.clinic_num == 0 && x.clinic_num != 0 {
            return Greater;
        }
    }
    let mut r = if alpha { str_cmp(&x.abbr, &y.abbr) } else { x.item_order.cmp(&y.item_order) };
    if r == Equal {
        r = str_cmp(&x.description, &y.description);
    }
    if r == Equal {
        r = x.clinic_num.cmp(&y.clinic_num);
    }
    r
}

/// FormClinicEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct ClinicEdit {
    pub clinic: Clinic,
    pub is_new: bool,
    pub phone: String,
    pub fax: String,
    pub external_id: String,
    /// 0 default, 1 treating, 2 specific.
    pub ins_billing_mode: u8,
    pub ins_billing_prov: i64,
    pub default_prov: i64,
    /// The billing type (0: Use Global Preference).
    pub billing_type: i64,
    /// InsAutoReceiveNoAssign: 0 Off, 1 On, 2 Use Global Preference.
    pub auto_receive: usize,
    pub always_assign_ben: bool,
    pub specialties: Vec<DefLink>,
    /// The list's other clinics for the abbreviation check (_listClinicsForValidation).
    pub others: Vec<Clinic>,
}

/// TelephoneNumbers.ReFormat for a 10-digit number.
fn phone_format(p: &str) -> String {
    let d: String = p.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() == 10 && p.chars().all(|c| c.is_ascii_digit()) {
        format!("({}){}-{}", &d[0..3], &d[3..6], &d[6..10])
    } else {
        p.to_string()
    }
}

impl Session {
    fn clinic_pref_row(&mut self, name: &str, clinic: i64) -> Result<Option<ClinicPref>> {
        Ok(self.db.select::<ClinicPref>("WHERE PrefName = ? AND ClinicNum = ?", (name.to_string(), clinic))?.into_iter().next())
    }

    /// ClinicPrefs.Upsert.
    fn clinic_pref_upsert(&mut self, name: &str, clinic: i64, value: &str) -> Result<()> {
        match self.clinic_pref_row(name, clinic)? {
            None => {
                let mut p = ClinicPref { pref_name: name.into(), clinic_num: clinic, value_string: value.into(), ..Default::default() };
                self.db.insert(&mut p)?;
            }
            Some(old) if old.value_string != value => {
                let mut n = old.clone();
                n.value_string = value.into();
                self.db.execute("UPDATE clinicpref SET ClinicNum=?,PrefName=?,ValueString=? WHERE ClinicPrefNum=?", (n.clinic_num, n.pref_name.clone(), n.value_string.clone(), n.clinic_pref_num))?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Setup > Clinics opened (menuItemClinics_Click → FormClinics_Load with DoIncludeHQInList).
    pub fn clinics_open(&mut self) -> Result<ClinicsView> {
        self.require(EnumPermType::ClinicEdit)?;
        let user = self.user.clone();
        let mut list = all_for_user(&mut self.db, &user)?;
        list.insert(0, Clinic { clinic_num: 0, description: "Headquarters".into(), abbr: "HQ".into(), ..Default::default() });
        let alphabetical = matches!(self.db.pref("ClinicListIsAlphabetical")?.unwrap_or_default().trim(), "1" | "true" | "True");
        let mut v = ClinicsView { list, alphabetical, include_hq: true, ..Default::default() };
        v.sort();
        v.old = v.list.clone();
        v.counts = self.clinic_counts(false)?;
        v.specialties = self.db.select::<DefLink>("WHERE LinkType = ?", (DefLinkType::ClinicSpecialty.0,))?;
        Ok(v)
    }

    /// Clinics.GetListClinicPatientCount.
    fn clinic_counts(&mut self, all_statuses: bool) -> Result<Vec<(i64, i64)>> {
        let mut sql = "SELECT ClinicNum,COUNT(*) AS Count FROM patient ".to_string();
        if !all_statuses {
            sql += &format!(
                "WHERE PatStatus NOT IN ({},{},{},{}) ",
                PatientStatus::Deleted.0,
                PatientStatus::Archived.0,
                PatientStatus::Deceased.0,
                PatientStatus::NonPatient.0
            );
        }
        sql += "GROUP BY ClinicNum";
        Ok(self.db.rows_text(&sql)?.iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect())
    }

    /// Specialty names (ClinicSpecialty definitions).
    pub fn clinic_specialty_names(&mut self) -> Result<Vec<(i64, String)>> {
        Ok(self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ClinicSpecialty.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect())
    }

    /// FormClinicEdit_Load for a clinic of the list (or a new one from Add).
    pub fn clinic_edit_open(&mut self, v: &ClinicsView, clinic_num: Option<i64>) -> Result<ClinicEdit> {
        let is_new = clinic_num.is_none();
        let clinic = match clinic_num {
            Some(n) => v.list.iter().find(|c| c.clinic_num == n).cloned().unwrap_or_default(),
            None => {
                self.require(EnumPermType::ClinicEdit)?;
                let medical = matches!(self.db.pref("PracticeIsMedicalOnly")?.unwrap_or_default().trim(), "1" | "true" | "True");
                let shown = v.rows(&[]).len() as i32;
                Clinic { is_medical_only: medical, item_order: shown - if v.include_hq { 1 } else { 0 }, ..Default::default() }
            }
        };
        let others_cache: Vec<Clinic> = all(&mut self.db)?.into_iter().filter(|c| !c.is_hidden && c.clinic_num != clinic.clinic_num).collect();
        let listed: Vec<i64> = v.list.iter().map(|c| c.clinic_num).collect();
        let mut others: Vec<Clinic> = others_cache.into_iter().filter(|c| !listed.contains(&c.clinic_num)).collect();
        others.extend(v.list.iter().filter(|c| !c.is_hidden && c.clinic_num != clinic.clinic_num).cloned());
        let billing_type = self.clinic_pref_row("PracticeDefaultBillType", clinic.clinic_num)?.map(|p| p.value_string.trim().parse().unwrap_or(0)).unwrap_or(0);
        let auto_receive = match self.clinic_pref_row("InsAutoReceiveNoAssign", clinic.clinic_num)? {
            Some(p) => p.value_string.trim().parse::<usize>().unwrap_or(0),
            None => 2,
        };
        let always_assign_ben = self.clinic_pref_row("InsDefaultAssignBen", clinic.clinic_num)?.is_some();
        let specialties = self.db.select::<DefLink>("WHERE LinkType = ? AND FKey = ?", (DefLinkType::ClinicSpecialty.0, clinic.clinic_num))?;
        let (ins_billing_mode, ins_billing_prov) = match clinic.ins_billing_prov {
            0 => (0, 0),
            -1 => (1, 0),
            n => (2, n),
        };
        Ok(ClinicEdit {
            phone: phone_format(&clinic.phone),
            fax: phone_format(&clinic.fax),
            external_id: clinic.external_id.to_string(),
            default_prov: clinic.default_prov.max(0),
            ins_billing_mode,
            ins_billing_prov,
            billing_type,
            auto_receive,
            always_assign_ben,
            specialties,
            others,
            is_new,
            clinic,
        })
    }

    /// checkHidden_CheckedChanged: hiding a clinic with patients is refused.
    pub fn clinic_hide_check(&mut self, clinic_num: i64) -> Result<()> {
        let n = self.db.rows("SELECT COUNT(*) FROM patient WHERE ClinicNum = ?", (clinic_num,))?[0][0].as_i64();
        if n > 0 {
            return fail(format!("There are {n} patient(s) attached to this clinic. It cannot be hidden until they are removed."));
        }
        Ok(())
    }

    /// FormClinicEdit.butSave_Click: the checks, the clinic's values, and its clinicprefs (written at once, as 24.3
    /// does, under the clinic's number, which is 0 for a new clinic). Gives the edited clinic.
    pub fn clinic_edit_save(&mut self, e: &ClinicEdit) -> Result<Clinic> {
        let c = &e.clinic;
        if c.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        if c.abbr.is_empty() {
            return fail("Abbreviation cannot be blank.");
        }
        if e.ins_billing_mode == 2 && e.ins_billing_prov == 0 {
            return fail("You must select a provider.");
        }
        if !c.is_hidden && e.others.iter().any(|x| x.abbr.to_lowercase() == c.abbr.to_lowercase().trim()) {
            return fail("Abbreviation already exists.");
        }
        let strip = |s: &str| s.replace(['(', ')', ' ', '-'], "");
        let phone = strip(&e.phone);
        if !phone.is_empty() && phone.chars().count() != 10 {
            return fail("Invalid phone");
        }
        let fax = strip(&e.fax);
        if !fax.is_empty() && fax.chars().count() != 10 {
            return fail("Invalid fax");
        }
        if c.is_hidden {
            let users = self.db.rows_text(&format!(
                "SELECT userod.UserName FROM (SELECT userclinic.UserNum,COUNT(userclinic.ClinicNum) Clinics FROM userclinic GROUP BY userNum HAVING Clinics = 1 ) users \
                 INNER JOIN userclinic ON userclinic.UserNum = users.UserNum AND userclinic.ClinicNum = {} INNER JOIN userod ON userod.UserNum = userclinic.UserNum ",
                c.clinic_num
            ))?;
            if !users.is_empty() {
                let names: Vec<String> = users.iter().map(|r| r[0].as_str().to_string()).collect();
                return fail(format!("You may not hide this clinic as the following users are restricted to only this clinic: {}", names.join(", ")));
            }
        }
        let mut external_id = 0;
        if !e.external_id.is_empty() {
            match e.external_id.trim().parse::<i64>() {
                Ok(n) if !e.external_id.contains(char::is_whitespace) || e.external_id.trim() == e.external_id => external_id = n,
                _ => return fail("Please fix data entry errors first.\r\n, The External ID must be a number. No letters or symbols allowed."),
            }
        }
        if !c.email_alias_override.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '@') {
            return fail("The Email Alias Override can only contain letters, numbers, period (.), and the at sign (@).");
        }
        let mut n = c.clone();
        n.phone = phone;
        n.fax = fax;
        n.external_id = external_id;
        n.email_alias_override = c.email_alias_override.trim().to_string();
        n.ins_billing_prov = match e.ins_billing_mode {
            0 => 0,
            1 => -1,
            _ => e.ins_billing_prov,
        };
        n.default_prov = e.default_prov;
        let num = n.clinic_num;
        let mut delete: Vec<&str> = Vec::new();
        if e.billing_type > 0 {
            self.clinic_pref_upsert("PracticeDefaultBillType", num, &e.billing_type.to_string())?;
        } else {
            delete.push("PracticeDefaultBillType");
        }
        if e.always_assign_ben {
            self.clinic_pref_upsert("InsDefaultAssignBen", num, "0")?;
        } else {
            delete.push("InsDefaultAssignBen");
        }
        if e.auto_receive == 2 {
            delete.push("InsAutoReceiveNoAssign");
        } else {
            self.clinic_pref_upsert("InsAutoReceiveNoAssign", num, &e.auto_receive.to_string())?;
        }
        let mut nums = Vec::new();
        for name in delete {
            if let Some(p) = self.clinic_pref_row(name, num)? {
                nums.push(p.clinic_pref_num.to_string());
            }
        }
        if !nums.is_empty() {
            self.db.execute(&format!("DELETE FROM clinicpref WHERE ClinicPrefNum IN({})", nums.join(",")), ())?;
        }
        Ok(n)
    }

    /// The edit window's OK, back in FormClinics: a new clinic is inserted at once with its specialty links; an
    /// existing one replaces its row in the list and its links are synced.
    pub fn clinic_edit_done(&mut self, v: &mut ClinicsView, e: &ClinicEdit, mut clinic: Clinic) -> Result<()> {
        if e.is_new {
            clinic.clinic_num = self.db.insert(&mut clinic)?;
            v.list.push(clinic.clone());
            v.old.push(clinic.clone());
            v.counts.push((clinic.clinic_num, 0));
            v.sort();
            for l in &e.specialties {
                let mut l = l.clone();
                l.f_key = clinic.clinic_num;
                l.def_link_num = 0;
                self.db.insert(&mut l)?;
            }
            v.changed = true;
        } else {
            let old_links = self.db.select::<DefLink>("WHERE LinkType = ? AND FKey = ?", (DefLinkType::ClinicSpecialty.0, clinic.clinic_num))?;
            for o in &old_links {
                if !e.specialties.iter().any(|x| x.def_num == o.def_num) {
                    self.db.execute("DELETE FROM deflink WHERE DefLinkNum = ?", (o.def_link_num,))?;
                    v.changed = true;
                }
            }
            for l in &e.specialties {
                if !old_links.iter().any(|x| x.def_num == l.def_num) {
                    let mut l = l.clone();
                    l.f_key = clinic.clinic_num;
                    l.def_link_num = 0;
                    self.db.insert(&mut l)?;
                    v.changed = true;
                }
            }
            if let Some(i) = v.list.iter().position(|c| c.clinic_num == clinic.clinic_num) {
                v.list[i] = clinic;
            }
        }
        v.specialties = self.db.select::<DefLink>("WHERE LinkType = ?", (DefLinkType::ClinicSpecialty.0,))?;
        Ok(())
    }

    /// Move Patients (butMovePats_Click), after its question: every patient of the from-clinics to the to-clinic, with a
    /// PatientEdit entry per clinic. Gives the question first when `confirmed` is false.
    pub fn clinic_move_patients(&mut self, v: &mut ClinicsView, from: &[i64], to: Option<i64>, confirmed: bool) -> Result<Option<String>> {
        if from.is_empty() {
            return fail("You must select at least one clinic to move patients from.");
        }
        let Some(to) = to else { return fail("You must pick a 'To' clinic in the box above to move patients to.") };
        let Some(to_c) = v.list.iter().find(|c| c.clinic_num == to).cloned() else { return fail("The clinic could not be found.") };
        if from.contains(&to) {
            return fail("The 'To' clinic should not also be one of the 'From' clinics.");
        }
        let counts: Vec<(i64, i64)> = self.clinic_counts(true)?.into_iter().filter(|(n, _)| from.contains(n)).collect();
        if counts.iter().map(|(_, k)| k).sum::<i64>() == 0 {
            return fail("There are no patients assigned to the selected clinics.");
        }
        if !confirmed {
            let froms: Vec<String> = v.list.iter().filter(|c| from.contains(&c.clinic_num)).map(|c| c.abbr.clone()).collect();
            return Ok(Some(format!("This will move all patients to {} from the following clinics:\r\n{}\r\nContinue?", to_c.abbr, froms.join("\r\n"))));
        }
        let user = self.user.clone();
        for (n, k) in counts {
            self.db.execute("UPDATE patient SET ClinicNum=? WHERE ClinicNum=?", (to, n))?;
            let from_abbr = abbr(&mut self.db, n)?;
            security_log::write(&mut self.db, &user, EnumPermType::PatientEdit, 0, &format!("Clinic changed for {k} patients from {from_abbr} to {}.", to_c.abbr), 0)?;
        }
        v.counts = self.clinic_counts(false)?;
        Ok(None)
    }

    /// FormClinics_Closing (setup mode), then menuItemClinics_Click's log entry: the alphabetical pref (with its Prefs
    /// signal), Sync, CorrectItemOrders, the PayConnect and XCharge properties for clinics without them, the signals.
    pub fn clinics_close(&mut self, v: &ClinicsView) -> Result<()> {
        let alpha_old = matches!(self.db.pref("ClinicListIsAlphabetical")?.unwrap_or_default().trim(), "1" | "true" | "True");
        if alpha_old != v.alphabetical {
            self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName='ClinicListIsAlphabetical'", (if v.alphabetical { "1" } else { "0" },))?;
            self.clinic_signal(InvalidType::Prefs)?;
        }
        let mut changed = v.changed;
        // Clinics.Sync (headquarters, number 0, is never a row).
        let new: Vec<&Clinic> = v.list.iter().filter(|c| c.clinic_num != 0).collect();
        let old: Vec<&Clinic> = v.old.iter().filter(|c| c.clinic_num != 0).collect();
        for c in &new {
            match old.iter().find(|o| o.clinic_num == c.clinic_num) {
                Some(o) => changed |= self.db.update(*c, *o)?,
                None => {
                    let mut c = (*c).clone();
                    self.db.insert(&mut c)?;
                    changed = true;
                }
            }
        }
        for o in &old {
            if !new.iter().any(|c| c.clinic_num == o.clinic_num) {
                self.db.execute("DELETE FROM clinic WHERE ClinicNum = ?", (o.clinic_num,))?;
                changed = true;
            }
        }
        changed |= self.clinics_correct_item_orders(v.alphabetical)?;
        let mut programs = false;
        let listed: Vec<i64> = v.list.iter().map(|c| c.clinic_num).collect();
        for prog in ["PayConnect", "Xcharge"] {
            let pnum = self.db.rows("SELECT ProgramNum FROM program WHERE ProgName = ?", (prog,))?.first().map(|r| r[0].as_i64()).unwrap_or(0);
            let mut missing = Vec::new();
            for n in &listed {
                let k = self.db.rows("SELECT COUNT(*) FROM programproperty WHERE ProgramNum = ? AND ClinicNum = ?", (pnum, *n))?[0][0].as_i64();
                if k == 0 {
                    missing.push(*n);
                }
            }
            if missing.is_empty() {
                continue;
            }
            let parts: Vec<String> = missing
                .iter()
                .map(|n| format!("SELECT ProgramNum,PropertyDesc,PropertyValue,ComputerName,{n} FROM programproperty WHERE ProgramNum={pnum} AND ClinicNum=0"))
                .collect();
            let sql = format!("INSERT INTO programproperty (ProgramNum,PropertyDesc,PropertyValue,ComputerName,ClinicNum) {}", parts.join(" UNION "));
            if self.db.execute(&sql, ())? > 0 {
                programs = true;
            }
        }
        if programs {
            self.clinic_signal(InvalidType::Programs)?;
        }
        if changed {
            self.clinic_signal(InvalidType::Providers)?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::ClinicEdit, 0, "Clinics", 0)?;
        // A clinic that no longer exists falls back to the user's default clinic.
        if current() != 0 && desc(&mut self.db, current())?.is_empty() {
            let d = user.clinic_num;
            self.clinic_set(d)?;
        }
        Ok(())
    }

    /// CorrectItemOrders: every clinic's ItemOrder renumbered 1.. in list order (not when alphabetical).
    fn clinics_correct_item_orders(&mut self, alpha: bool) -> Result<bool> {
        if alpha {
            return Ok(false);
        }
        let db_list = self.db.query_text::<Clinic>("SELECT * FROM clinic")?;
        let mut sorted = db_list.clone();
        sorted.sort_by(|x, y| clinic_cmp(x, y, false, false));
        let mut changed = false;
        for (i, c) in sorted.iter().enumerate() {
            let mut n = c.clone();
            n.item_order = i as i32 + 1;
            if let Some(o) = db_list.iter().find(|o| o.clinic_num == c.clinic_num) {
                changed |= self.db.update(&n, o)?;
            }
        }
        Ok(changed)
    }

    fn clinic_signal(&mut self, t: InvalidType) -> Result<()> {
        let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// FormShowFeatures' clinic box saved (IsClinicCheckBoxOk): EasyNoClinics, the Prefs signal and 24.3's two alerts.
    /// The password ("abracadabra") and the eConnector question come first in the window.
    pub fn clinics_enable(&mut self, on: bool) -> Result<bool> {
        if enabled(&mut self.db)? == on {
            return Ok(false);
        }
        self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName='EasyNoClinics'", (if on { "0" } else { "1" },))?;
        self.clinic_signal(InvalidType::Prefs)?;
        let state = if on { "On" } else { "Off" };
        let mut a = AlertItem {
            description: "Clinic Feature Changed, you may need to restart the eConnector if you are subscribed to eServices".into(),
            type_: AlertType::ClinicsChanged,
            severity: SeverityType::Low,
            actions: ActionType(ActionType::OpenForm.0 | ActionType::MarkAsRead.0 | ActionType::Delete.0),
            form_to_open: FormType::FormEServicesEConnector,
            item_value: format!("Clinics turned {state}"),
            ..Default::default()
        };
        self.db.insert(&mut a)?;
        let mut b = AlertItem {
            description: "Clinics Changed".into(),
            type_: AlertType::ClinicsChangedInternal,
            severity: SeverityType::Normal,
            actions: ActionType::None,
            item_value: state.into(),
            ..Default::default()
        };
        self.db.insert(&mut b)?;
        Ok(true)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Setup > Show Features (FormShowFeatures)

/// The window's boxes in its order: (label, pref, the box is the pref inverted).
pub const SHOW_FEATURES: [(&str, &str, bool); 18] = [
    ("Capitation", "EasyHideCapitation", true),
    ("Medicaid", "EasyHideMedicaid", true),
    ("Public Health", "EasyHidePublicHealth", true),
    ("Dental Schools", "EasyHideDentalSchools", true),
    ("Hospitals", "EasyHideHospitals", true),
    ("Insurance", "EasyHideInsurance", true),
    ("Clinical (computers in operatories)", "EasyHideClinical", true),
    ("Basic Modules Only", "EasyBasicModules", false),
    ("Repeating Charges", "EasyHideRepeatCharges", true),
    ("Medical Insurance", "ShowFeatureMedicalInsurance", false),
    ("EHR", "ShowFeatureEhr", false),
    ("Super Families", "ShowFeatureSuperfamilies", false),
    ("Patient Clone", "ShowFeaturePatientClone", false),
    ("Enterprise Setup", "ShowFeatureEnterprise", false),
    ("Reactivations", "ShowFeatureReactivations", false),
    ("ERA Show Control ID Filter", "EraShowControlIdFilter", false),
    ("Late Charges (else Billing and Finance Charges)", "ShowFeatureLateCharges", false),
    ("", "", false),
];

/// FormShowFeatures' state.
#[derive(Clone, Debug, Default)]
pub struct ShowFeatures {
    /// The boxes, by SHOW_FEATURES (the last entry unused).
    pub checks: Vec<bool>,
    pub clinics: bool,
    pub clinics_in_db: bool,
}

fn pref_bool(v: Option<String>) -> bool {
    matches!(v.unwrap_or_default().trim(), "1" | "true" | "True")
}

impl Session {
    /// menuItemEasy_Click and FormShowFeatures_Load.
    pub fn show_features_open(&mut self) -> Result<ShowFeatures> {
        self.require(EnumPermType::ShowFeatures)?;
        let mut checks = Vec::new();
        for (_, pref, inv) in SHOW_FEATURES.iter().take(17) {
            let v = pref_bool(self.db.pref(pref)?);
            checks.push(if *inv { !v } else { v });
        }
        let on = enabled(&mut self.db)?;
        Ok(ShowFeatures { checks, clinics: on, clinics_in_db: on })
    }

    /// checkEnableClinics_Click's password ("To prevent accidental changes, please enter password.").
    pub fn show_features_password(&self, typed: &str) -> Result<()> {
        if typed != "abracadabra" {
            return fail("Incorrect password.");
        }
        Ok(())
    }

    /// butSave_Click: the clinic box first, then each changed pref ("1"/"0") and one Prefs signal; then the Show Features
    /// log entry (menuItemEasy_Click). Gives 24.3's restart notice when the clinic box changed.
    pub fn show_features_save(&mut self, f: &ShowFeatures) -> Result<Option<String>> {
        let clinic_changed = f.clinics != f.clinics_in_db;
        if clinic_changed {
            self.clinics_enable(f.clinics)?;
        }
        let mut changed = false;
        for (i, (_, pref, inv)) in SHOW_FEATURES.iter().take(17).enumerate() {
            let val = if *inv { !f.checks[i] } else { f.checks[i] };
            if pref_bool(self.db.pref(pref)?) != val {
                self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (if val { "1" } else { "0" }, pref.to_string()))?;
                changed = true;
            }
        }
        if changed {
            self.clinic_signal(InvalidType::Prefs)?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::ShowFeatures, 0, "Show Features", 0)?;
        Ok(clinic_changed.then(|| "You will need to restart the program for the change to take effect.".to_string()))
    }
}

impl Session {
    /// Show Features closed with Cancel: 24.3 still writes the log entry after the window.
    pub fn show_features_cancel(&mut self) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::ShowFeatures, 0, "Show Features", 0)
    }
}
