//! The clinic list the 24.3 report windows show when clinics are on (listClin with its "All" box): Load's starting
//! selection, the "At least one clinic must be selected." check, the clinic numbers a report filters on (with All, every
//! clinic the user may see, hidden ones included) and the clinic subtitle.
use crate::{clinics, fail, Result};
use cd_db::Db;
use cd_model::{Clinic, Userod};

#[derive(Clone, Debug, Default)]
pub struct ClinicPick {
    /// Clinics are on: the list shows, and the reports add their Clinic column and filter.
    pub enabled: bool,
    /// The user is restricted to certain clinics: no "Unassigned" row, the list is the user's clinics only.
    pub restricted: bool,
    /// Clinics.GetForUserod: the list after "Unassigned".
    pub clinics: Vec<Clinic>,
    /// The rows shown: "Unassigned" (unless restricted), then each clinic's Abbr.
    pub items: Vec<String>,
    /// Selected rows, in list order.
    pub sel: Vec<usize>,
    /// checkAllClin.
    pub all: bool,
    /// The windows whose All box clears the list instead of selecting every row (checkAllClinics_Click:
    /// listClin.ClearSelected), loaded with All checked and nothing selected.
    pub all_clears: bool,
}

impl ClinicPick {
    /// The Load of 24.3's report windows: "Unassigned" selected first, then each clinic; at headquarters every row is
    /// selected and All checked, otherwise only the current clinic's row.
    pub fn load(db: &mut Db, user: &Userod) -> Result<ClinicPick> {
        if !clinics::enabled(db)? {
            return Ok(ClinicPick::default());
        }
        let list = clinics::for_user(db, user, false)?;
        let restricted = user.clinic_is_restricted;
        let mut p = ClinicPick { enabled: true, restricted, clinics: list, ..Default::default() };
        if !restricted {
            p.items.push("Unassigned".into());
            p.sel.push(0);
        }
        let current = clinics::current();
        for c in p.clinics.clone() {
            p.items.push(c.abbr.clone());
            let row = p.items.len() - 1;
            if current == 0 {
                if !p.sel.contains(&row) {
                    p.sel.push(row);
                }
                p.all = true;
            }
            if c.clinic_num == current {
                p.sel.clear();
                p.sel.push(row);
            }
        }
        Ok(p)
    }

    /// The Load of FormRpAppointments: "Unassigned" (unless restricted) selected, then the current clinic's row instead;
    /// All is never checked at load.
    pub fn load_no_all(db: &mut Db, user: &Userod) -> Result<ClinicPick> {
        let mut p = ClinicPick::load(db, user)?;
        if p.enabled {
            p.all = false;
            let current = clinics::current();
            p.sel = if p.restricted { vec![] } else { vec![0] };
            if let Some(i) = p.clinics.iter().position(|c| c.clinic_num == current) {
                p.sel = vec![i + if p.restricted { 0 } else { 1 }];
            }
        }
        Ok(p)
    }

    /// checkAllClin_Click: checking selects every row, unchecking clears the list (for `all_clears` windows checking
    /// clears the list).
    pub fn set_all(&mut self, on: bool) {
        self.all = on;
        self.sel = if on && !self.all_clears { (0..self.items.len()).collect() } else { vec![] };
    }

    /// The Load of the windows with checkAllClinics checked and nothing selected (Presented Treatment, Presented
    /// Procedure Totals, Treatment Finder...): the same list, "Unassigned" first unless restricted.
    pub fn load_all_checked(db: &mut Db, user: &Userod) -> Result<ClinicPick> {
        let mut p = ClinicPick::load(db, user)?;
        if p.enabled {
            p.all = true;
            p.sel.clear();
            p.all_clears = true;
        }
        Ok(p)
    }

    /// The clinics behind the selected rows, "Unassigned" as clinic 0 with Description "Unassigned"
    /// (FormRpTreatPlanPresentationStatistics' listSelectedClinics without All).
    pub fn selected_clinics(&self) -> Vec<Clinic> {
        self.sel
            .iter()
            .filter_map(|r| {
                if self.restricted {
                    self.clinics.get(*r).cloned()
                } else if *r == 0 {
                    Some(Clinic { clinic_num: 0, description: "Unassigned".into(), ..Default::default() })
                } else {
                    self.clinics.get(r - 1).cloned()
                }
            })
            .collect()
    }

    /// A row clicked (listClin_Click): any selection unchecks All.
    pub fn toggle(&mut self, row: usize) {
        if let Some(i) = self.sel.iter().position(|x| *x == row) {
            self.sel.remove(i);
        } else {
            self.sel.push(row);
            self.sel.sort();
        }
        if !self.sel.is_empty() {
            self.all = false;
        }
    }

    /// The OK check: "At least one clinic must be selected."
    pub fn check(&self) -> Result<()> {
        if self.enabled && !self.all && self.sel.is_empty() {
            return fail("At least one clinic must be selected.");
        }
        Ok(())
    }

    /// The rows a report reads: with All checked every row (the windows call listClin.SetAll(true) first).
    pub fn rows(&self) -> Vec<usize> {
        if self.all {
            (0..self.items.len()).collect()
        } else {
            self.sel.clone()
        }
    }

    /// The clinic behind a selected row (0 for "Unassigned").
    fn row_clinic(&self, row: usize) -> i64 {
        if self.restricted {
            self.clinics.get(row).map_or(0, |c| c.clinic_num)
        } else if row == 0 {
            0
        } else {
            self.clinics.get(row - 1).map_or(0, |c| c.clinic_num)
        }
    }

    fn row_abbr(&self, row: usize) -> String {
        if self.restricted {
            self.clinics.get(row).map(|c| c.abbr.clone()).unwrap_or_default()
        } else if row == 0 {
            "Unassigned".into()
        } else {
            self.clinics.get(row - 1).map(|c| c.abbr.clone()).unwrap_or_default()
        }
    }

    /// listClinicNums: the selected rows' clinics; with All, Union with every clinic the user may see (hidden ones
    /// too), keeping the first occurrence of each. Empty when clinics are off.
    pub fn nums(&self, db: &mut Db, user: &Userod) -> Result<Vec<i64>> {
        if !self.enabled {
            return Ok(vec![]);
        }
        let mut v: Vec<i64> = vec![];
        for row in &self.rows() {
            let n = self.row_clinic(*row);
            v.push(n);
        }
        if self.all {
            let mut out: Vec<i64> = vec![];
            for n in v.into_iter().chain(clinics::all_for_user(db, user)?.into_iter().map(|c| c.clinic_num)) {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
            return Ok(out);
        }
        Ok(v)
    }

    /// The selected rows' clinic numbers (with All every row), without the hidden clinics All adds elsewhere
    /// (FormRpHiddenPaySplits' listBoxClinic items). Empty when clinics are off.
    pub fn row_nums(&self) -> Vec<i64> {
        if !self.enabled {
            return vec![];
        }
        self.rows().iter().map(|r| self.row_clinic(*r)).collect()
    }

    /// The selected rows' clinic numbers (no All handling), then with All every clinic the user may see
    /// (FormRpAppointments / FormRpBrokenAppointments: SelectedIndices, then Union GetAllForUserod).
    pub fn sel_nums(&self, db: &mut Db, user: &Userod) -> Result<Vec<i64>> {
        if !self.enabled {
            return Ok(vec![]);
        }
        let mut out: Vec<i64> = self.sel.iter().map(|r| self.row_clinic(*r)).collect();
        if self.all {
            for c in clinics::all_for_user(db, user)? {
                if !out.contains(&c.clinic_num) {
                    out.push(c.clinic_num);
                }
            }
        }
        Ok(out)
    }

    /// GetClinicsForReport: the selected rows' clinics ("Unassigned" as clinic 0 with that Abbr and no Description),
    /// then with All every clinic the user may see that isn't listed yet. Empty when clinics are off.
    pub fn report_clinics(&self, db: &mut Db, user: &Userod) -> Result<Vec<Clinic>> {
        if !self.enabled {
            return Ok(vec![]);
        }
        let mut v: Vec<Clinic> = vec![];
        for row in &self.rows() {
            if self.restricted {
                if let Some(c) = self.clinics.get(*row) {
                    v.push(c.clone());
                }
            } else if *row == 0 {
                v.push(Clinic { clinic_num: 0, abbr: "Unassigned".into(), ..Default::default() });
            } else if let Some(c) = self.clinics.get(row - 1) {
                v.push(c.clone());
            }
        }
        if self.all {
            for c in clinics::all_for_user(db, user)? {
                if !v.iter().any(|x| x.clinic_num == c.clinic_num) {
                    v.push(c);
                }
            }
        }
        Ok(v)
    }

    /// hasAllClinics (Production and Income): All checked, "Unassigned" among the clinics, and every clinic in the
    /// database among them.
    pub fn has_all(&self, db: &mut Db, user: &Userod) -> Result<bool> {
        if !self.enabled || !self.all {
            return Ok(false);
        }
        let nums = self.nums(db, user)?;
        if !nums.contains(&0) {
            return Ok(false);
        }
        let every: Vec<i64> = db.rows("SELECT ClinicNum FROM clinic", ())?.iter().map(|r| r[0].as_i64()).collect();
        Ok(every.iter().all(|n| nums.contains(n)))
    }

    /// The clinic subtitle: `all_text` with All checked, else the selected rows' names joined by ", ".
    pub fn subtitle(&self, all_text: &str) -> String {
        if self.all {
            return all_text.to_string();
        }
        self.sel.iter().map(|r| self.row_abbr(*r)).collect::<Vec<_>>().join(", ")
    }

    /// As subtitle, but a restricted user's All lists the clinics (FormRpPaySheet).
    pub fn subtitle_unless_restricted(&self, all_text: &str) -> String {
        if self.all && !self.restricted {
            return all_text.to_string();
        }
        self.sel.iter().map(|r| self.row_abbr(*r)).collect::<Vec<_>>().join(", ")
    }

    /// FormRpProcSheet.AnyClinicSelectedIsMedical (clinics on): a restricted user's current clinic, or any selected row
    /// whose clinic (or the practice, for "Unassigned") is medical only.
    pub fn any_medical(&self, db: &mut Db) -> Result<bool> {
        if self.restricted {
            return is_medical(db, clinics::current());
        }
        for row in &self.sel {
            if *row == 0 {
                if is_medical(db, 0)? {
                    return Ok(true);
                }
            } else if let Some(c) = self.clinics.get(row - 1) {
                if c.is_medical_only {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

/// Clinics.IsMedicalPracticeOrClinic: the practice's PracticeIsMedicalOnly for 0, else the clinic's IsMedicalOnly.
pub fn is_medical(db: &mut Db, clinic_num: i64) -> Result<bool> {
    if clinic_num == 0 {
        return Ok(db.pref("PracticeIsMedicalOnly")?.as_deref() == Some("1"));
    }
    Ok(db.select_one::<Clinic>(clinic_num)?.is_some_and(|c| c.is_medical_only))
}

/// "IF(clinic.IsHidden,CONCAT(clinic.Abbr,'(hidden)'),clinic.Abbr)", the Clinic column of the report queries.
pub const CLINIC_COL: &str = "IF(clinic.IsHidden,CONCAT(clinic.Abbr,'(hidden)'),clinic.Abbr)";

/// The other clinic list 24.3's report windows use (FormRpAging and its kind): Clinics.GetForUserod with headquarters
/// named "Unassigned" first, the current clinic added when it is hidden, each shown as Abbr (" (hidden)" added); the
/// current clinic selected, and All checked at headquarters.
#[derive(Clone, Debug, Default)]
pub struct ClinicList {
    pub enabled: bool,
    pub restricted: bool,
    pub clinics: Vec<Clinic>,
    pub items: Vec<String>,
    pub sel: Vec<usize>,
    pub all: bool,
}

impl ClinicList {
    pub fn load(db: &mut Db, user: &Userod) -> Result<ClinicList> {
        if !clinics::enabled(db)? {
            return Ok(ClinicList::default());
        }
        let mut list = clinics::for_user(db, user, true)?;
        if let Some(h) = list.iter_mut().find(|c| c.clinic_num == 0) {
            h.abbr = "Unassigned".into();
            h.description = "Unassigned".into();
        }
        let current = clinics::current();
        if !list.iter().any(|c| c.clinic_num == current) {
            if let Some(c) = db.select_one::<Clinic>(current)? {
                list.push(c);
            }
        }
        let items = list.iter().map(|c| if c.is_hidden { format!("{} (hidden)", c.abbr) } else { c.abbr.clone() }).collect();
        let sel = list.iter().position(|c| c.clinic_num == current).into_iter().collect();
        Ok(ClinicList { enabled: true, restricted: user.clinic_is_restricted, clinics: list, items, sel, all: current == 0 })
    }

    /// A row clicked unchecks All (the selection stays).
    pub fn toggle(&mut self, row: usize) {
        if let Some(i) = self.sel.iter().position(|x| *x == row) {
            self.sel.remove(i);
        } else {
            self.sel.push(row);
            self.sel.sort();
        }
        self.all = false;
    }

    pub fn check(&self) -> Result<()> {
        if self.enabled && !self.all && self.sel.is_empty() {
            return fail("At least one clinic must be selected.");
        }
        Ok(())
    }

    /// The clinics filtered on: with All (unrestricted) "Unassigned" and every clinic, else the selected ones. Empty
    /// when clinics are off.
    pub fn nums(&self, db: &mut Db) -> Result<Vec<i64>> {
        if !self.enabled {
            return Ok(vec![]);
        }
        if self.all && !self.restricted {
            let mut v = vec![0];
            v.extend(clinics::all(db)?.into_iter().map(|c| c.clinic_num));
            return Ok(v);
        }
        Ok(self.sel.iter().filter_map(|i| self.clinics.get(*i)).map(|c| c.clinic_num).collect())
    }

    /// The Clinics subtitle: "All Clinics (includes hidden)" with All, else the selected Abbrs (blank when clinics are
    /// off).
    pub fn subtitle(&self) -> String {
        if self.all {
            return "All Clinics (includes hidden)".into();
        }
        self.sel.iter().filter_map(|i| self.clinics.get(*i)).map(|c| c.abbr.clone()).collect::<Vec<_>>().join(", ")
    }
}

/// ComboBoxClinicPicker (multi-select): "All" first (with " (includes hidden)" when All means hidden ones too), then
/// "Unassigned" (when included and the user may see it), then the user's clinics. Starts on Unassigned (or All) at
/// headquarters, else the current clinic. Clinic numbers: none when clinics are off.
#[derive(Clone, Debug, Default)]
pub struct ClinicCombo {
    pub enabled: bool,
    pub include_all: bool,
    pub include_hidden_in_all: bool,
    /// The rows; "All" has clinic number -2.
    pub clinics: Vec<Clinic>,
    pub sel: Vec<usize>,
}

impl ClinicCombo {
    pub const ALL: i64 = -2;

    pub fn load(db: &mut Db, user: &Userod, include_all: bool, include_unassigned: bool, include_hidden_in_all: bool, hq: &str) -> Result<ClinicCombo> {
        if !clinics::enabled(db)? {
            return Ok(ClinicCombo::default());
        }
        let mut list = vec![];
        if include_all {
            let t = if include_hidden_in_all { "All (includes hidden)" } else { "All" };
            list.push(Clinic { clinic_num: Self::ALL, abbr: t.into(), description: t.into(), ..Default::default() });
        }
        let mut for_user = clinics::for_user(db, user, true)?;
        if let Some(h) = for_user.iter_mut().find(|c| c.clinic_num == 0) {
            h.abbr = hq.into();
            h.description = hq.into();
        }
        if include_unassigned {
            if let Some(h) = for_user.iter().find(|c| c.clinic_num == 0) {
                list.push(h.clone());
            }
        }
        list.extend(for_user.into_iter().filter(|c| c.clinic_num != 0));
        let mut c = ClinicCombo { enabled: true, include_all, include_hidden_in_all, clinics: list, sel: vec![] };
        let current = clinics::current();
        if current == 0 {
            if include_unassigned {
                c.select_num(0);
            } else if include_all {
                c.select_num(Self::ALL);
            }
        } else {
            c.select_num(current);
        }
        Ok(c)
    }

    pub fn select_num(&mut self, n: i64) {
        self.sel = self.clinics.iter().position(|c| c.clinic_num == n).into_iter().collect();
    }

    /// IsAllSelected = true.
    pub fn select_all(&mut self) {
        if self.include_all {
            self.sel = vec![0];
        }
    }

    /// GetStringSelectedClinics: "All Clinics" when All is picked, else the picked Abbrs joined by commas.
    pub fn selected_string(&self) -> String {
        let picked: Vec<&Clinic> = self.sel.iter().filter_map(|i| self.clinics.get(*i)).collect();
        if picked.iter().any(|c| c.clinic_num == Self::ALL) {
            return "All Clinics".into();
        }
        picked.iter().map(|c| c.abbr.clone()).collect::<Vec<_>>().join(",")
    }

    /// ListClinicNumsSelected.
    pub fn nums(&self, db: &mut Db, user: &Userod) -> Result<Vec<i64>> {
        if !self.enabled || self.sel.is_empty() {
            return Ok(vec![]);
        }
        if self.include_all && self.sel.contains(&0) {
            if self.include_hidden_in_all {
                let mut v: Vec<i64> = clinics::all_for_user(db, user)?.into_iter().map(|c| c.clinic_num).collect();
                v.push(0);
                return Ok(v);
            }
            return Ok(self.clinics.iter().filter(|c| c.clinic_num != Self::ALL).map(|c| c.clinic_num).collect());
        }
        Ok(self.sel.iter().filter_map(|i| self.clinics.get(*i)).map(|c| c.clinic_num).collect())
    }
}
