//! The patient field edit windows (PatFieldL.OpenPatField): FormPatFieldEdit (text, and fields whose definition was
//! renamed away), FormPatFieldPickEdit, FormPatFieldDateEdit, FormPatFieldCheckEdit and FormPatFieldCurrencyEdit.
//! They are opened from the Family, Account and Chart modules' patient grids and the ortho chart.
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate};

/// Which of the five windows opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatFieldKind {
    Text,
    Pick,
    Date,
    Check,
    Currency,
}

/// One open patient field window.
#[derive(Clone, Debug)]
pub struct PatFieldEdit {
    pub kind: PatFieldKind,
    pub is_new: bool,
    /// The row being edited (a new one is not in the database yet).
    pub field: PatField,
    /// _patFieldOld's value.
    pub old_value: String,
    /// The text box (Text, Date, Currency).
    pub text: String,
    /// The check box.
    pub checked: bool,
    /// The pick list as shown: (name, hidden, item key); the patient's hidden item is added at the end.
    pub picks: Vec<(String, bool, i64)>,
    /// The selected row of the pick list.
    pub pick_sel: Option<usize>,
    /// _patFieldPickItem: the item whose name is the field's value (by key), if any.
    pick_orig: Option<(String, bool, i64)>,
    /// Opened from the ortho chart (FormPatFieldEdit shows its Auto Note button).
    pub from_ortho: bool,
}

/// What Save did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatFieldSaved {
    /// DialogResult.OK.
    Ok,
    /// DialogResult.Cancel (nothing to save).
    Cancel,
    /// "You will not be able to revert this change because the previous value is hidden.  Continue?" (OK/Cancel).
    AskHidden,
}

impl PatFieldEdit {
    /// The window's title.
    pub fn title(&self) -> &'static str {
        match self.kind {
            PatFieldKind::Text => "Edit Patient Field",
            PatFieldKind::Pick => "Edit Patient Field Pick List",
            PatFieldKind::Date => "Edit Patient Field Date",
            PatFieldKind::Check => "Edit Patient Field Checkbox",
            PatFieldKind::Currency => "Edit Patient Field Currency",
        }
    }
}

/// ValidDate.ParseValue (en-US): blank is valid; four, six or eight digits get slashes; the text is parsed and shown as
/// a short date; years before 1880 or after 2100 are refused.
pub fn valid_date(text: &str, today: NaiveDate) -> std::result::Result<String, &'static str> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let mut t = text.to_string();
    if t.chars().all(|c| c.is_numeric()) {
        match t.chars().count() {
            4 => t = format!("{}/{}", &t[0..2], &t[2..4]),
            6 => t = format!("{}/{}/{}", &t[0..2], &t[2..4], &t[4..6]),
            8 => t = format!("{}/{}/{}", &t[0..2], &t[2..4], &t[4..8]),
            _ => {}
        }
    }
    let d = parse_date_text(&t, today).ok_or("Invalid date.")?;
    if d.year() < 1880 || d.year() > 2100 {
        return Err("Valid dates between 1880 and 2100");
    }
    Ok(crate::format::short_date_raw(d))
}

/// DateTime.Parse for the forms typed into a date box: M/D (this year), M/D/YY (two-digit years to 2049), M/D/YYYY,
/// with slashes, dashes or dots, or YYYY-MM-DD.
fn parse_date_text(t: &str, today: NaiveDate) -> Option<NaiveDate> {
    let t = t.trim();
    if t.split('-').next().is_some_and(|y| y.len() == 4) {
        if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
            return Some(d);
        }
    }
    let parts: Vec<&str> = t.split(['/', '-', '.']).map(|p| p.trim()).collect();
    let num = |s: &str| -> Option<u32> {
        if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    };
    match parts.len() {
        2 => NaiveDate::from_ymd_opt(today.year(), num(parts[0])?, num(parts[1])?),
        3 => {
            let mut y = num(parts[2])? as i32;
            if parts[2].len() <= 2 {
                y += if y <= 49 { 2000 } else { 1900 };
            }
            NaiveDate::from_ymd_opt(y, num(parts[0])?, num(parts[1])?)
        }
        _ => None,
    }
}

/// ValidDouble.ParseValue with its default range: blank is valid; otherwise a number (thousands separators allowed)
/// within plus or minus 100,000,000.
pub fn valid_double(text: &str) -> std::result::Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    let t = text.trim().replace(',', "");
    let v: f64 = match t.parse() {
        Ok(v) if !t.is_empty() && !t.eq_ignore_ascii_case("nan") && !t.to_ascii_lowercase().contains("inf") => v,
        _ => return Err("Must be a number. No letters or symbols allowed".into()),
    };
    if v > 100000000.0 {
        return Err("Number must be less than or equal to 100000000".into());
    }
    if v < -100000000.0 {
        return Err("Number must be greater than or equal to -100000000".into());
    }
    Ok(())
}

impl Session {
    /// A grid row for an existing definition (Tag PatFieldDef): PatFieldL.OpenPatField. None for the deprecated
    /// InCaseOfEmergency type (nothing opens).
    pub fn pat_field_open_def(&mut self, def_num: i64, pat_num: i64, from_ortho: bool) -> Result<Option<PatFieldEdit>> {
        let Some(def) = self.db.select_one::<PatFieldDef>(def_num)? else { return Ok(None) };
        let kind = match def.field_type {
            PatFieldType::Text => PatFieldKind::Text,
            PatFieldType::PickList => PatFieldKind::Pick,
            PatFieldType::Date => PatFieldKind::Date,
            PatFieldType::Checkbox => PatFieldKind::Check,
            PatFieldType::Currency => PatFieldKind::Currency,
            _ => return Ok(None),
        };
        // PatFields.GetByName: the patient's first field with the definition's name.
        let existing = self.db.select::<PatField>("WHERE PatNum = ? ORDER BY PatFieldNum", (pat_num,))?.into_iter().find(|f| f.field_name == def.field_name);
        let (field, is_new) = match existing {
            // PatFields.GetPatField: re-read from the database.
            Some(f) => (self.db.select_one::<PatField>(f.pat_field_num)?.unwrap_or(f), false),
            None => (PatField { pat_num, field_name: def.field_name.clone(), ..Default::default() }, true),
        };
        self.pat_field_window(kind, field, is_new, from_ortho).map(Some)
    }

    /// A grid row for a field whose definition no longer exists (Tag PatField): FormPatFieldEdit on it.
    pub fn pat_field_open_field(&mut self, pat_field_num: i64, from_ortho: bool) -> Result<PatFieldEdit> {
        let Some(field) = self.db.select_one::<PatField>(pat_field_num)? else { return fail("This patient field has been deleted by another user.") };
        self.pat_field_window(PatFieldKind::Text, field, false, from_ortho)
    }

    fn pat_field_window(&mut self, kind: PatFieldKind, field: PatField, is_new: bool, from_ortho: bool) -> Result<PatFieldEdit> {
        let mut e = PatFieldEdit {
            kind,
            is_new,
            old_value: field.field_value.clone(),
            text: field.field_value.clone(),
            // PIn.Bool: "1" (or any non-zero number) is checked.
            checked: field.field_value.trim().parse::<i64>().map(|v| v != 0).unwrap_or(false),
            field,
            picks: vec![],
            pick_sel: None,
            pick_orig: None,
            from_ortho,
        };
        if kind == PatFieldKind::Pick {
            // PatFieldDefs.GetFieldDefByFieldName (the cache, hidden definitions included), then its items by order.
            let def = self.db.select::<PatFieldDef>("ORDER BY ItemOrder", ())?.into_iter().find(|d| d.field_name == e.field.field_name);
            let items = match &def {
                Some(d) => self.db.select::<PatFieldPickItem>("WHERE PatFieldDefNum = ? ORDER BY ItemOrder", (d.pat_field_def_num,))?,
                None => vec![],
            };
            let mut sorted = items.clone();
            sorted.sort_by_key(|i| i.item_order);
            e.pick_orig = sorted.iter().find(|i| i.name == e.field.field_value).map(|i| (i.name.clone(), i.is_hidden, i.pat_field_pick_item_num));
            e.picks = sorted.iter().filter(|i| !i.is_hidden).map(|i| (i.name.clone(), false, i.pat_field_pick_item_num)).collect();
            if !is_new {
                if let Some(o) = e.pick_orig.clone().filter(|o| o.1) {
                    e.picks.push(o);
                }
                // listBoxPick.SelectedItem=FieldValue: the first row showing that text.
                e.pick_sel = e.picks.iter().position(|p| p.0 == e.field.field_value);
            }
        }
        Ok(e)
    }

    /// The window's Save. `hidden_ok`: OK to the pick list's hidden-value question.
    pub fn pat_field_save(&mut self, e: &mut PatFieldEdit, hidden_ok: bool) -> Result<PatFieldSaved> {
        match e.kind {
            PatFieldKind::Pick => return self.pat_field_save_pick(e, hidden_ok),
            PatFieldKind::Date => match valid_date(&e.text, self.today()) {
                Ok(t) => e.text = t,
                Err(_) => return fail("Invalid date"),
            },
            PatFieldKind::Currency => {
                if valid_double(&e.text).is_err() {
                    return fail("Invalid currency");
                }
            }
            PatFieldKind::Text => {}
            PatFieldKind::Check => {}
        }
        let blank = match e.kind {
            PatFieldKind::Check => !e.checked,
            _ => e.text.is_empty(),
        };
        if blank {
            if e.is_new {
                return Ok(PatFieldSaved::Cancel);
            }
            self.pat_field_delete(&e.field)?;
            if !e.old_value.is_empty() {
                self.pat_field_delete_log(e.field.pat_num, &e.field.field_name, &e.old_value)?;
            }
            return Ok(PatFieldSaved::Ok);
        }
        e.field.field_value = if e.kind == PatFieldKind::Check { "1".into() } else { e.text.clone() };
        if e.is_new {
            self.pat_field_insert(&mut e.field)?;
        } else {
            let old = PatField { field_value: e.old_value.clone(), ..e.field.clone() };
            self.db.update(&e.field, &old)?;
            self.pat_field_edit_log(&e.field, &e.old_value)?;
        }
        Ok(PatFieldSaved::Ok)
    }

    fn pat_field_save_pick(&mut self, e: &mut PatFieldEdit, hidden_ok: bool) -> Result<PatFieldSaved> {
        let sel = e.pick_sel.and_then(|i| e.picks.get(i)).cloned();
        // _patFieldPickItem==SelectedItem: the same item (or nothing either way).
        if e.pick_orig.as_ref().map(|o| o.2) == sel.as_ref().map(|s| s.2) {
            return Ok(PatFieldSaved::Cancel);
        }
        let orig = e.pick_orig.clone().or_else(|| sel.clone());
        let Some(sel) = sel else {
            // Cleared: guaranteed not new.
            self.pat_field_delete_log(e.field.pat_num, &e.field.field_name, &e.old_value)?;
            self.pat_field_delete(&e.field)?;
            return Ok(PatFieldSaved::Ok);
        };
        e.field.field_value = sel.0.clone();
        if e.is_new {
            self.pat_field_insert(&mut e.field)?;
            return Ok(PatFieldSaved::Ok);
        }
        if orig.is_some_and(|o| o.1) && !hidden_ok {
            e.field.field_value = e.old_value.clone();
            return Ok(PatFieldSaved::AskHidden);
        }
        let old = PatField { field_value: e.old_value.clone(), ..e.field.clone() };
        self.db.update(&e.field, &old)?;
        self.pat_field_edit_log(&e.field, &e.old_value)?;
        Ok(PatFieldSaved::Ok)
    }

    /// PatFields.Insert: the current user as the entry user.
    fn pat_field_insert(&mut self, f: &mut PatField) -> Result<()> {
        f.sec_user_num_entry = self.user.user_num;
        self.db.insert(f)?;
        Ok(())
    }

    fn pat_field_delete(&mut self, f: &PatField) -> Result<()> {
        self.db.execute("DELETE FROM patfield WHERE PatFieldNum = ?", (f.pat_field_num,))?;
        Ok(())
    }

    /// PatFields.MakeDeleteLogEntry.
    fn pat_field_delete_log(&mut self, pat_num: i64, name: &str, value: &str) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::PatientFieldEdit, pat_num, &format!("Deleted patient field {name}.  Value before deletion: \"{value}\""), 0)
    }

    /// PatFields.MakeEditLogEntry.
    fn pat_field_edit_log(&mut self, f: &PatField, old: &str) -> Result<()> {
        let user = self.user.clone();
        let text = format!("Edited patient field {}\r\nOld value: \"{}\"  New value: \"{}\"", f.field_name, old, f.field_value);
        security_log::write(&mut self.db, &user, EnumPermType::PatientFieldEdit, f.pat_num, &text, 0)
    }

    /// TerminalActives.PatIsInUse: the patient is filling in forms at a reception terminal (the Account module asks
    /// before opening a patient field).
    pub fn pat_in_use_at_terminal(&mut self, pat_num: i64) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM terminalactive WHERE PatNum = ? AND (TerminalStatus = 1 OR TerminalStatus = 3)", (pat_num,))?[0][0].as_i64() != 0)
    }
}
