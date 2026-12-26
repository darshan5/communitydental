//! Lists > Zip Codes (FrmZipCodes / FrmZipCodeEdit), State Abbreviations (FormStateAbbrs / FormStateAbbrEdit),
//! Counties (FormCounties / FrmCountyEdit) and Contacts (FormContacts / FormContactEdit), with 24.3's queries, checks,
//! logs and signals.
use crate::grid::{cells, Grid};
use crate::{fail, security_log, Result, Session};
use cd_model::*;

fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
    s.db.insert(&mut sig)?;
    Ok(())
}

/// The edit windows' first-letter capitalizing (textCity/textLName/textCountyName_TextChanged: a one-letter box is
/// upper-cased).
pub fn cap_first(text: &mut String) {
    if text.chars().count() == 1 {
        *text = text.to_uppercase();
    }
}

/// textState_TextChanged for en-US: one or two letters are upper-cased.
pub fn cap_state(text: &mut String) {
    let n = text.chars().count();
    if n == 1 || n == 2 {
        *text = text.to_uppercase();
    }
}

impl Session {
    // ---- Zip Codes ----

    /// ZipCodes.RefreshCache: every zip code by digits.
    pub fn zip_codes(&mut self) -> Result<Vec<ZipCode>> {
        Ok(self.db.select::<ZipCode>("ORDER BY ZipCodeDigits", ())?)
    }

    /// FrmZipCodes.FillGrid: ZipCode 75, City 270, State 80, Frequent (the rest).
    pub fn zip_codes_grid(list: &[ZipCode]) -> Grid {
        let mut g = Grid::new("Zip Codes", &[("ZipCode", 75.0), ("City", 270.0), ("State", 80.0), ("Frequent", 80.0)]);
        for z in list {
            g.add(cells([z.zip_code_digits.as_str(), z.city.as_str(), z.state.as_str(), if z.is_frequent { "X" } else { "" }])).key = z.zip_code_num;
        }
        g
    }

    /// FrmZipCodeEdit's Save.
    pub fn zip_code_save(&mut self, z: &mut ZipCode, digits: &str, city: &str, state: &str, frequent: bool) -> Result<()> {
        if digits.is_empty() || city.is_empty() || state.is_empty() {
            return fail("City,State, or Zip Cannot be left blank");
        }
        let old = z.clone();
        z.city = city.into();
        z.state = state.into();
        z.zip_code_digits = digits.into();
        z.is_frequent = frequent;
        if z.zip_code_num == 0 {
            self.db.insert(z)?;
        } else {
            self.db.update(&*z, &old)?;
        }
        Ok(())
    }

    /// FrmZipCodes' Delete (after "Delete Zipcode?").
    pub fn zip_code_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE from zipcode WHERE zipcodenum = ?", (num,))?;
        Ok(())
    }

    /// Closing the window: the ZipCodes signal when anything changed.
    pub fn zip_codes_close(&mut self, changed: bool) -> Result<()> {
        if changed {
            signal(self, InvalidType::ZipCodes)?;
        }
        Ok(())
    }

    // ---- State Abbreviations ----

    /// StateAbbrs.GetDeepCopy (the cache: ORDER BY Abbr).
    pub fn state_abbrs(&mut self) -> Result<Vec<StateAbbr>> {
        Ok(self.db.select::<StateAbbr>("ORDER BY Abbr", ())?)
    }

    pub fn enforce_medicaid_id_length(&mut self) -> Result<bool> {
        Ok(self.db.pref("EnforceMedicaidIDLength")?.as_deref() == Some("1"))
    }

    /// FormStateAbbrs.FillGrid: Description 175, Abbr 70, and Medicaid ID Length 200 with EnforceMedicaidIDLength.
    pub fn state_abbrs_grid(list: &[StateAbbr], medicaid: bool) -> Grid {
        let mut cols = vec![("Description", 175.0), ("Abbr", 70.0)];
        if medicaid {
            cols.push(("Medicaid ID Length", 200.0));
        }
        let mut g = Grid::new("State Abbreviations", &cols);
        for a in list {
            let mut c = vec![a.description.clone(), a.abbr.clone()];
            if medicaid {
                c.push(if a.medicaid_id_length == 0 { String::new() } else { a.medicaid_id_length.to_string() });
            }
            g.add(cells(c)).key = a.state_abbr_num;
        }
        g
    }

    /// Add and double-click: Setup permission, then the "StateAbbrs" Setup log entry (before the window opens).
    pub fn state_abbr_open_check(&mut self) -> Result<()> {
        self.require(EnumPermType::Setup)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "StateAbbrs", 0)
    }

    /// FormStateAbbrEdit's Save. `med_len` is the Medicaid ID length box (shown only with EnforceMedicaidIDLength).
    pub fn state_abbr_save(&mut self, a: &mut StateAbbr, description: &str, abbr: &str, med_len: Option<&str>) -> Result<()> {
        if description.is_empty() {
            return fail("Description cannot be blank.");
        }
        if abbr.is_empty() {
            return fail("Abbrevation cannot be blank.");
        }
        let len = match med_len {
            // ValidNum, 0 to 255; blank is valid.
            Some(t) if !t.is_empty() => match t.trim().parse::<i32>() {
                Ok(n) if (0..=255).contains(&n) => Some(n),
                _ => return fail("Medicaid ID length is invalid."),
            },
            Some(_) => Some(0),
            None => None,
        };
        let old = a.clone();
        a.description = description.into();
        a.abbr = abbr.into();
        if let Some(n) = len {
            a.medicaid_id_length = n;
        }
        if a.state_abbr_num == 0 {
            self.db.insert(a)?;
        } else {
            self.db.update(&*a, &old)?;
        }
        Ok(())
    }

    /// FormStateAbbrEdit's Delete (after "Delete State Abbr?").
    pub fn state_abbr_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM stateabbr WHERE StateAbbrNum = ?", (num,))?;
        Ok(())
    }

    pub fn state_abbrs_close(&mut self, changed: bool) -> Result<()> {
        if changed {
            signal(self, InvalidType::StateAbbrs)?;
        }
        Ok(())
    }

    // ---- Counties ----

    /// The menu item: Setup permission and the "Counties" Setup log entry.
    pub fn counties_open_check(&mut self) -> Result<()> {
        self.require(EnumPermType::Setup)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Counties", 0)
    }

    /// Counties.Refresh(""), by name.
    pub fn counties(&mut self) -> Result<Vec<County>> {
        Ok(self.db.select::<County>("WHERE CountyName LIKE '%' ORDER BY CountyName", ())?)
    }

    /// FormCounties.FillList's line: the name, then ", code" when there is a code.
    pub fn county_line(c: &County) -> String {
        if c.county_code.is_empty() {
            c.county_name.clone()
        } else {
            format!("{}, {}", c.county_name, c.county_code)
        }
    }

    fn county_exists(&mut self, name: &str) -> Result<bool> {
        Ok(!self.db.rows("SELECT * FROM county WHERE CountyName = ?", (name,))?.is_empty())
    }

    /// FrmCountyEdit's Save. A rename also renames the patients' County (Counties.Update, keyed on the old name).
    pub fn county_save(&mut self, c: &mut County, name: &str, code: &str) -> Result<()> {
        let old_name = c.county_name.clone();
        if c.county_num == 0 {
            if self.county_exists(name)? {
                return fail("County name already exists. Duplicate not allowed.");
            }
            c.county_name = name.into();
            c.county_code = code.into();
            self.db.insert(c)?;
            return Ok(());
        }
        if name != old_name && self.county_exists(name)? {
            return fail("County name already exists. Duplicate not allowed.");
        }
        c.county_name = name.into();
        c.county_code = code.into();
        self.db.execute("UPDATE county SET CountyName = ?,CountyCode = ? WHERE CountyName = ?", (name, code, old_name.as_str()))?;
        self.db.execute("UPDATE patient SET County = ? WHERE County = ?", (name, old_name.as_str()))?;
        Ok(())
    }

    /// FormCounties' Delete: refused while patients use it (Counties.UsedBy), otherwise deleted by name, with no question.
    pub fn county_delete(&mut self, c: &County) -> Result<()> {
        let used: Vec<String> = self.db.rows("SELECT LName,FName FROM patient WHERE County = ?", (c.county_name.as_str(),))?.iter().map(|r| format!("{}, {}", r[0].as_str(), r[1].as_str())).collect();
        if !used.is_empty() {
            return fail(format!("Cannot delete County because it is already in use by the following patients: \r{}", used.join("\r")));
        }
        self.db.execute("DELETE from county WHERE CountyName = ?", (c.county_name.as_str(),))?;
        Ok(())
    }

    // ---- Contacts ----

    /// The ContactCategories definitions shown (Defs.GetDefsForCategory(ContactCategories, true): not hidden).
    pub fn contact_categories(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ContactCategories.0,))?)
    }

    /// Contacts.Refresh(category), by last name.
    pub fn contacts(&mut self, category: i64) -> Result<Vec<Contact>> {
        Ok(self.db.select::<Contact>("WHERE category = ? ORDER BY LName", (category,))?)
    }

    /// FormContacts.FillGrid: Last Name 100, First Name 100, Wk Phone 90, Fax 90, Note 250.
    pub fn contacts_grid(list: &[Contact]) -> Grid {
        let mut g = Grid::new("Contacts", &[("Last Name", 100.0), ("First Name", 100.0), ("Wk Phone", 90.0), ("Fax", 90.0), ("Note", 250.0)]);
        for c in list {
            g.add(cells([c.l_name.as_str(), c.f_name.as_str(), c.wk_phone.as_str(), c.fax.as_str(), c.notes.as_str()])).key = c.contact_num;
        }
        g
    }

    /// FormContactEdit's Save.
    pub fn contact_save(&mut self, c: &mut Contact, category: i64, l_name: &str, f_name: &str, wk_phone: &str, fax: &str, notes: &str) -> Result<()> {
        if l_name.is_empty() {
            return fail("Last Name cannot be blank.");
        }
        let old = c.clone();
        c.category = category;
        c.l_name = l_name.into();
        c.f_name = f_name.into();
        c.wk_phone = wk_phone.into();
        c.fax = fax.into();
        c.notes = notes.into();
        if c.contact_num == 0 {
            self.db.insert(c)?;
        } else {
            self.db.update(&*c, &old)?;
        }
        Ok(())
    }

    /// FormContactEdit's Delete (after "Delete contact").
    pub fn contact_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM contact WHERE ContactNum = ?", (num,))?;
        Ok(())
    }
}
