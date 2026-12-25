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

    /// checkAllClin_Click: checking selects every row, unchecking clears the list.
    pub fn set_all(&mut self, on: bool) {
        self.all = on;
        self.sel = if on { (0..self.items.len()).collect() } else { vec![] };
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
        for row in &self.sel {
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
