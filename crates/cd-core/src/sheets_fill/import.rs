//! Importing a filled patient form or medical history into the patient's record (FormSheetImport, for sheets).
//! Insurance rows (ins1*, ins2*) and eForms are not built: their fields are left out of the grid.
use crate::format::short_date;
use crate::grid::{Cell, Grid};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

pub const INVALID_DATE: &str = "Invalid Date";

/// What a row holds (FormSheetImport's TypeObj).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Text,
    Gender,
    Position,
    Contact,
    Date,
    Referral,
    Allergy,
    Med,
    Disease,
}

/// The value to import (ImpValObj): None is null.
#[derive(Clone, Debug, PartialEq)]
pub enum Imp {
    None,
    Text(String),
    Enum(i64),
    Date(NaiveDate),
    Referral(i64),
    /// A Y/N row (allergy, medication, problem): the value is in the import display.
    Mark,
    /// A medication the patient typed: the medication picked (0 until one is).
    MedPick(i64),
}

#[derive(Clone, Debug)]
pub struct ImportRow {
    pub field_name: String,
    pub field_display: Option<String>,
    pub old_display: String,
    /// The record the row compares with: the enum value, or the allergy / medication / problem row's key.
    pub old: Option<i64>,
    pub new_display: String,
    /// For allergies, medications and problems: the sheet field the row came from.
    pub new_field: Option<SheetField>,
    pub imp_display: String,
    pub imp: Imp,
    pub do_import: bool,
    pub is_header: bool,
    pub kind: Kind,
    pub new_red: bool,
    pub imp_red: bool,
    /// The current value is null (the ICE fields of a patient note row just made): it never equals a value.
    pub old_null: bool,
}

impl ImportRow {
    fn new(name: &str, kind: Kind) -> ImportRow {
        ImportRow {
            field_name: name.into(),
            field_display: None,
            old_display: String::new(),
            old: None,
            new_display: String::new(),
            new_field: None,
            imp_display: String::new(),
            imp: Imp::None,
            do_import: false,
            is_header: false,
            kind,
            new_red: false,
            imp_red: false,
            old_null: false,
        }
    }
    fn header(text: &str) -> ImportRow {
        ImportRow { is_header: true, ..ImportRow::new(text, Kind::Text) }
    }
    /// A plain text row: imported when the entered value differs.
    fn text(name: &str, old: &str, new: String) -> ImportRow {
        let mut r = ImportRow::new(name, Kind::Text);
        r.old_display = old.into();
        r.imp_display = new.clone();
        r.imp = Imp::Text(new.clone());
        r.do_import = r.old_display != new;
        r.new_display = new;
        r
    }
    /// The grid's first column.
    pub fn label(&self) -> &str {
        self.field_display.as_deref().unwrap_or(&self.field_name)
    }
}

/// The import window.
#[derive(Clone, Debug, Default)]
pub struct ImportWindow {
    pub sheet: Sheet,
    pub fields: Vec<SheetField>,
    pub patient: Patient,
    pub note: PatientNote,
    pub rows: Vec<ImportRow>,
    pub same_for_family: bool,
    /// Messages FillRows showed (an unreadable gender, position or contact method).
    pub messages: Vec<String>,
    /// The patient had no note row: PatientNotes.Refresh made one and its fields are null.
    pub note_new: bool,
}

const GENDERS: [&str; 4] = ["Male", "Female", "Unknown", "Other"];
const POSITIONS: [&str; 5] = ["Single", "Married", "Child", "Widowed", "Divorced"];
const CONTACTS: [&str; 9] = ["None", "DoNotCall", "HmPhone", "WkPhone", "WirelessPh", "Email", "SeeNotes", "Mail", "TextMessage"];

/// Enum.Parse: a name (exact case) or a number.
fn parse_enum(names: &[&str], v: &str) -> Option<i64> {
    if let Some(i) = names.iter().position(|n| *n == v) {
        return Some(i as i64);
    }
    v.trim().parse::<i64>().ok()
}

fn enum_name(names: &[&str], v: i64) -> String {
    names.get(v as usize).map(|s| s.to_string()).unwrap_or_else(|| v.to_string())
}

fn names_for(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Gender => &GENDERS,
        Kind::Position => &POSITIONS,
        _ => &CONTACTS,
    }
}

impl ImportWindow {
    fn input(&self, name: &str) -> Option<String> {
        self.fields.iter().find(|f| f.field_type == SheetFieldType::InputField && f.field_name == name).map(|f| f.field_value.clone())
    }
    fn radio(&self, name: &str) -> Option<String> {
        let list: Vec<&SheetField> = self.fields.iter().filter(|f| f.field_type == SheetFieldType::CheckBox && f.field_name == name).collect();
        if list.is_empty() {
            return None;
        }
        Some(list.iter().find(|f| f.field_value == "X").map(|f| f.radio_button_value.clone()).unwrap_or_default())
    }
    fn is_checked(&self, name: &str) -> bool {
        self.fields.iter().find(|f| f.field_type == SheetFieldType::CheckBox && f.field_name == name).is_some_and(|f| f.field_value == "X")
    }
    fn has_any(&self, names: &[&str]) -> bool {
        self.fields.iter().any(|f| names.contains(&f.field_name.as_str()))
    }
    fn starting(&self, prefix: &str) -> Vec<SheetField> {
        self.fields.iter().filter(|f| f.field_name.starts_with(prefix)).cloned().collect()
    }

    /// An enum row from a radio group (or, on a transfer sheet, an input).
    fn enum_row(&mut self, name: &str, kind: Kind, value: Option<String>, current: i64, label: &str) {
        let Some(v) = value else { return };
        let names = names_for(kind);
        let mut r = ImportRow::new(name, kind);
        r.old_display = enum_name(names, current);
        r.old = Some(current);
        if !v.is_empty() {
            match parse_enum(names, &v) {
                Some(n) => {
                    r.new_display = enum_name(names, n);
                    r.imp = Imp::Enum(n);
                }
                None => self.messages.push(format!("{v} is not a valid {label}.")),
            }
        }
        r.imp_display = r.new_display.clone();
        r.do_import = matches!(r.imp, Imp::Enum(n) if n != current);
        self.rows.push(r);
    }

    /// The grid (FillGrid).
    pub fn grid(&self) -> Grid {
        let mut g = Grid::new("Sheet Import", &[("FieldName", 140.0), ("Current Value", 175.0), ("Entered Value", 175.0), ("Import Value", 175.0), ("Do Import", 60.0)]);
        for r in &self.rows {
            if r.is_header {
                let row = g.add(vec![Cell::from(r.field_name.clone()), "".into(), "".into(), "".into(), "".into()]);
                row.back_color = Some(0x2F4F4F);
                row.text_color = Some(0xFFFFFF);
                continue;
            }
            let red = |text: &str, on: bool| {
                let mut c = Cell::from(text.to_string());
                if on {
                    c.color = Some(0xB22222);
                    c.bold = true;
                }
                c
            };
            let row = g.add(vec![
                Cell::from(r.label().to_string()),
                Cell::from(r.old_display.clone()),
                red(&r.new_display, r.new_red),
                red(&r.imp_display, r.imp_red),
                Cell::from(if r.do_import { "X" } else { "" }.to_string()),
            ]);
            if r.do_import {
                row.back_color = Some(0xE1E1E1);
            }
        }
        g
    }

    /// IsEditable: the message when the row can't be edited.
    pub fn not_editable(&self, i: usize) -> Option<String> {
        let r = &self.rows[i];
        if r.field_name == "wirelessCarrier" {
            return Some(format!("{} cannot be imported.", r.field_name));
        }
        if r.field_name == "referredFrom" && r.old.is_some() {
            return Some("This patient already has a referral source selected and it cannot be changed from here.".into());
        }
        None
    }

    /// A click in the Do Import column (gridMain_CellClick). Some(message) when it can't be changed.
    pub fn toggle(&mut self, i: usize) -> Option<String> {
        if self.rows[i].is_header {
            return None;
        }
        if self.rows[i].imp == Imp::None {
            return Some("Please enter a value for this row first.".into());
        }
        if let Some(m) = self.not_editable(i) {
            return Some(m);
        }
        self.rows[i].do_import = !self.rows[i].do_import;
        None
    }

    /// Double click on a text row's import value, OK in the input box (the string branch).
    pub fn set_text(&mut self, i: usize, value: &str) -> Option<String> {
        if self.rows[i].field_name == "addressAndHmPhoneIsSameEntireFamily" {
            if value.is_empty() {
                self.same_for_family = false;
            } else if value != "X" {
                self.same_for_family = true;
            } else {
                return Some("The only allowed values are X or blank.".into());
            }
        }
        let r = &mut self.rows[i];
        r.do_import = r.old_null || r.old_display != value;
        r.imp_display = value.into();
        r.imp = Imp::Text(value.into());
        None
    }

    /// Double click on an enum row, OK in the picker with an item (or none) selected.
    pub fn set_enum(&mut self, i: usize, selected: Option<i64>) {
        let names = names_for(self.rows[i].kind);
        let r = &mut self.rows[i];
        if let Some(n) = selected {
            let changed = !matches!(r.imp, Imp::Enum(x) if x == n);
            if changed {
                r.imp = Imp::Enum(n);
                r.imp_display = enum_name(names, n);
            }
        }
        r.do_import = match (selected, r.old, &r.imp) {
            (None, _, _) => false,
            (Some(_), Some(o), Imp::Enum(n)) if *n == o => false,
            _ => true,
        };
    }

    /// Double click on the birthdate, OK in the date box (None: blank).
    pub fn set_date(&mut self, i: usize, text: &str) -> Option<String> {
        let d = if text.trim().is_empty() { Some(cd_model::table::MIN_DATE) } else { crate::patient_select::pin_date(text) };
        let Some(d) = d else { return Some("Please fix data entry errors first.".into()) };
        let r = &mut self.rows[i];
        if d == cd_model::table::MIN_DATE {
            r.imp_display = String::new();
        } else if chrono::Datelike::year(&d) < 1880 || chrono::Datelike::year(&d) > 2050 {
            return Some(INVALID_DATE.into());
        } else {
            r.imp_display = short_date(d);
        }
        r.imp = Imp::Date(d);
        r.do_import = r.imp_display != r.old_display;
        None
    }

    /// Double click on an allergy, medication or problem row, OK in the Y/N picker (0 unknown, 1 Y, 2 N).
    pub fn set_yn(&mut self, i: usize, choice: usize) {
        let r = &mut self.rows[i];
        r.imp_display = ["", "Y", "N"][choice.min(2)].into();
        r.do_import = r.old_display != r.imp_display && choice != 0;
    }

    /// Double click on the referral row, a referral picked.
    pub fn set_referral(&mut self, i: usize, referral: &Referral) {
        let r = &mut self.rows[i];
        r.do_import = true;
        r.imp_red = false;
        r.imp_display = crate::referrals::referral_name_fl(referral);
        r.imp = Imp::Referral(referral.referral_num);
    }

    /// Double click on a medication the patient typed, a medication picked.
    pub fn set_medication(&mut self, i: usize, medication_num: i64, description: &str) {
        let r = &mut self.rows[i];
        r.imp_display = "Y".into();
        r.imp = Imp::MedPick(medication_num);
        r.field_display = Some(description.into());
        if let Some(f) = r.new_field.as_mut() {
            f.field_value = description.into();
        }
        r.new_display = "Y".into();
        r.do_import = true;
        r.imp_red = false;
    }
}

impl Session {
    /// FormSheetImport's Load and FillRows for a saved sheet.
    pub fn sheet_import_open(&mut self, sheet_num: i64) -> Result<ImportWindow> {
        let Some(sheet) = self.db.select_one::<Sheet>(sheet_num)? else { return fail("The sheet no longer exists.") };
        if sheet.sheet_type != SheetTypeEnum::PatientForm && sheet.sheet_type != SheetTypeEnum::MedicalHistory {
            return fail("For now, only sheets of type 'PatientForm' and 'MedicalHistory' can be imported.");
        }
        if sheet.is_web_form {
            return fail("Importing web forms is not built yet in this program.");
        }
        let fields = self.db.select::<SheetField>("WHERE SheetNum = ? ORDER BY SheetFieldNum", (sheet_num,))?;
        let Some(patient) = self.db.select_one::<Patient>(sheet.pat_num)? else { return fail("The patient no longer exists.") };
        let note_new = self.db.select_one::<PatientNote>(patient.pat_num)?.is_none();
        self.patient_note_rows(patient.pat_num, patient.guarantor)?;
        let note = self.db.select_one::<PatientNote>(patient.pat_num)?.unwrap_or_default();
        let family = self.db.select::<Patient>("WHERE Guarantor = ?", (patient.guarantor,))?;
        let same = family.iter().all(|p| {
            p.hm_phone == patient.hm_phone && p.address == patient.address && p.address2 == patient.address2 && p.city == patient.city && p.state == patient.state && p.zip == patient.zip
        });
        let mut w = ImportWindow { sheet, fields, patient, note, same_for_family: same, note_new, ..Default::default() };
        self.import_fill_rows(&mut w)?;
        Ok(w)
    }

    fn import_fill_rows(&mut self, w: &mut ImportWindow) -> Result<()> {
        let transfer = w.fields.iter().any(|f| f.field_name == "isTransfer" && matches!(f.field_value.as_str(), "1" | "true" | "True"));
        let personal = w.has_any(&["LName", "FName", "MiddleI", "Preferred", "Gender", "Position", "Birthdate", "SSN", "WkPhone", "WirelessPhone", "wirelessCarrier", "Email", "PreferContactMethod", "PreferConfirmMethod", "PreferRecallMethod", "referredFrom", "ICEName", "ICEPhone"]);
        let addr = w.has_any(&["addressAndHmPhoneIsSameEntireFamily", "Address", "Address2", "City", "State", "StateNoValidation", "Zip", "HmPhone"]);
        let p = w.patient.clone();
        let fmt = crate::setup_ins::phone_auto_format;
        if w.sheet.sheet_type == SheetTypeEnum::PatientForm {
            if personal {
                w.rows.push(ImportRow::header("Personal"));
            }
            for (name, old) in [("LName", &p.l_name), ("FName", &p.f_name), ("MiddleI", &p.middle_i), ("Preferred", &p.preferred)] {
                if let Some(v) = w.input(name) {
                    w.rows.push(ImportRow::text(name, old, v));
                }
            }
            let g = w.radio("Gender");
            w.enum_row("Gender", Kind::Gender, g, p.gender.0, "gender");
            let g = w.radio("Position");
            w.enum_row("Position", Kind::Position, g, p.position.0, "PatientPosition");
            if let Some(v) = w.input("Birthdate") {
                let mut r = ImportRow::new("Birthdate", Kind::Date);
                r.old_display = short_date(p.birthdate);
                let d = crate::patient_select::pin_date(&v).unwrap_or(cd_model::table::MIN_DATE);
                r.imp = Imp::Date(d);
                if v.trim().is_empty() {
                    r.new_display = String::new();
                    r.imp_display = String::new();
                } else if chrono::Datelike::year(&d) < 1880 {
                    r.new_display = v.clone();
                    r.imp_display = INVALID_DATE.into();
                    r.imp_red = true;
                } else {
                    r.new_display = short_date(d);
                    r.imp_display = r.new_display.clone();
                }
                r.do_import = r.old_display != r.new_display;
                w.rows.push(r);
            }
            if let Some(v) = w.input("SSN") {
                w.rows.push(ImportRow::text("SSN", &p.ssn, v.replace('-', "")));
            }
            for (name, old) in [("WkPhone", &p.wk_phone), ("WirelessPhone", &p.wireless_phone)] {
                if let Some(v) = w.input(name) {
                    w.rows.push(ImportRow::text(name, old, fmt(&v)));
                }
            }
            if let Some(v) = w.input("wirelessCarrier") {
                let mut r = ImportRow::text("wirelessCarrier", "", v);
                r.do_import = false;
                r.new_red = true;
                w.rows.push(r);
            }
            if let Some(v) = w.input("Email") {
                w.rows.push(ImportRow::text("Email", &p.email, v));
            }
            for (name, cur) in [("PreferContactMethod", p.prefer_contact_method.0), ("PreferConfirmMethod", p.prefer_confirm_method.0), ("PreferRecallMethod", p.prefer_recall_method.0)] {
                let v = if transfer { w.input(name) } else { w.radio(name) };
                w.enum_row(name, Kind::Contact, v, cur, "ContactMethod");
            }
            if let Some(v) = w.input("referredFrom") {
                let mut r = ImportRow::new("referredFrom", Kind::Referral);
                let existing = self.referral_for_pat(p.pat_num)?;
                r.new_display = v.clone();
                match existing {
                    None => {
                        if !v.is_empty() {
                            r.imp_display = "[double click to pick]".into();
                            r.imp_red = true;
                        }
                    }
                    Some(rf) => {
                        r.old_display = crate::referrals::referral_name_fl(&rf);
                        r.old = Some(rf.referral_num);
                        r.new_red = r.old_display != r.new_display;
                    }
                }
                w.rows.push(r);
            }
            if let Some(v) = w.radio("StudentStatus") {
                let mut r = ImportRow::new("StudentStatus", Kind::Text);
                r.old_display = match p.student_status.as_str() {
                    "N" => "Nonstudent",
                    "P" => "Part-time",
                    "F" => "Full-time",
                    _ => "",
                }
                .into();
                let (disp, val) = match v.as_str() {
                    "Nonstudent" | "N" => ("Nonstudent", Some("N")),
                    "Parttime" | "P" => ("Part-time", Some("P")),
                    "Fulltime" | "F" => ("Full-time", Some("F")),
                    _ => ("", None),
                };
                r.new_display = disp.into();
                r.imp_display = disp.into();
                if let Some(val) = val {
                    r.imp = Imp::Text(val.into());
                    r.do_import = val != p.student_status;
                }
                w.rows.push(r);
            }
            self.import_ice_rows(w);
            if addr {
                w.rows.push(ImportRow::header("Address and Home Phone"));
            }
            if w.has_any(&["addressAndHmPhoneIsSameEntireFamily"]) {
                let mut r = ImportRow::new("addressAndHmPhoneIsSameEntireFamily", Kind::Text);
                r.field_display = Some("Same for entire family".into());
                r.old_display = if w.same_for_family { "X".into() } else { String::new() };
                w.same_for_family = w.is_checked("addressAndHmPhoneIsSameEntireFamily");
                let v = if w.same_for_family { "X" } else { "" };
                r.new_display = v.into();
                r.imp_display = v.into();
                r.imp = Imp::Text(v.into());
                r.do_import = r.old_display != r.new_display;
                w.rows.push(r);
            }
            for (name, old) in [("Address", &p.address), ("Address2", &p.address2), ("City", &p.city)] {
                if let Some(v) = w.input(name) {
                    w.rows.push(ImportRow::text(name, old, v));
                }
            }
            if let Some(v) = w.input("State") {
                let two = v.chars().count() == 2 && v.chars().all(|c| c.is_ascii_alphabetic());
                w.rows.push(ImportRow::text("State", &p.state, if two { v.to_uppercase() } else { v }));
            }
            if let Some(v) = w.input("StateNoValidation") {
                w.rows.push(ImportRow::text("StateNoValidation", &p.state, v));
            }
            if let Some(v) = w.input("Zip") {
                w.rows.push(ImportRow::text("Zip", &p.zip, v));
            }
            if let Some(v) = w.input("HmPhone") {
                w.rows.push(ImportRow::text("HmPhone", &p.hm_phone, fmt(&v)));
            }
        }
        if w.sheet.sheet_type == SheetTypeEnum::MedicalHistory {
            self.import_ice_rows(w);
            self.import_medical_rows(w)?;
        }
        Ok(())
    }

    /// The ICE name and phone rows (both sheet types list them in the same way).
    fn import_ice_rows(&mut self, w: &mut ImportWindow) {
        let note = w.note.clone();
        let null = w.note_new;
        if let Some(v) = w.input("ICEName") {
            let mut r = ImportRow::text("ICEName", &note.ice_name, v);
            r.new_red = true;
            r.old_null = null;
            r.do_import |= null;
            w.rows.push(r);
        }
        if let Some(v) = w.input("ICEPhone") {
            let mut r = ImportRow::text("ICEPhone", &note.ice_phone, crate::setup_ins::phone_auto_format(&v));
            r.new_red = true;
            r.old_null = null;
            r.do_import |= null;
            w.rows.push(r);
        }
    }

    /// Referrals.GetReferralForPat: the patient's first "referred from" referral, by attachment order.
    fn referral_for_pat(&mut self, pat_num: i64) -> Result<Option<Referral>> {
        let atts = self.db.select::<RefAttach>("WHERE PatNum = ? ORDER BY ItemOrder", (pat_num,))?;
        for a in atts.iter().filter(|a| a.ref_type == ReferralType::RefFrom) {
            if let Some(r) = self.db.select_one::<Referral>(a.referral_num)? {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    /// Allergies, medications and problems (Medical History sheets).
    fn import_medical_rows(&mut self, w: &mut ImportWindow) -> Result<()> {
        let has_allergies = w.fields.iter().any(|f| f.field_name.starts_with("allergy:"));
        let has_meds = w.fields.iter().any(|f| f.field_name.starts_with("inputMed") || f.field_name.starts_with("checkMed"));
        let has_problems = w.fields.iter().any(|f| f.field_name.starts_with("problem:"));
        let pat = w.patient.pat_num;
        if has_allergies {
            w.rows.push(ImportRow::header("Allergies"));
        }
        let allergies = self.db.select::<Allergy>("WHERE PatNum = ?", (pat,))?;
        let defs = self.db.select::<AllergyDef>("", ())?;
        let mut list = w.starting("allergy:");
        let mut i = 0;
        while i < list.len() {
            let name = list[i].field_name[8..].to_string();
            let mut old_display = String::new();
            let mut old = None;
            for a in &allergies {
                let desc = defs.iter().find(|d| d.allergy_def_num == a.allergy_def_num).map(|d| d.description.as_str()).unwrap_or("");
                if desc == name {
                    old_display = if a.status_is_active { "Y".into() } else { "N".into() };
                    old = Some(a.allergy_num);
                    break;
                }
            }
            self.yn_row(w, &mut list, i, name, old_display, old, Kind::Allergy);
            i += 1;
        }
        if has_meds {
            w.rows.push(ImportRow::header("Medications"));
        }
        let inputs = w.starting("inputMed");
        let checks = w.starting("checkMed");
        let current: Vec<SheetField> = inputs.iter().filter(|f| f.field_type == SheetFieldType::OutputText).cloned().collect();
        let typed: Vec<SheetField> = inputs.iter().filter(|f| f.field_type != SheetFieldType::OutputText).cloned().collect();
        let meds = self.db.select::<MedicationPat>("WHERE PatNum = ?", (pat,))?;
        let mut med_names = vec![];
        for m in &meds {
            med_names.push(if m.medication_num != 0 { self.medication_description(m.medication_num)? } else { m.med_descript.clone() });
        }
        for c in &current {
            let mut r = ImportRow::new(&c.field_value, Kind::Med);
            r.old_display = "N".into();
            for (j, m) in meds.iter().enumerate() {
                if c.field_value == med_names[j] {
                    r.old_display = "Y".into();
                    r.old = Some(m.medication_pat_num);
                }
            }
            let related: Vec<&SheetField> = checks.iter().filter(|x| x.field_name.get(8..) == c.field_name.get(8..)).collect();
            let mut value = String::new();
            for (j, b) in related.iter().enumerate() {
                if !b.field_value.is_empty() {
                    // As in the original, the Y or N is read from the j-th medication check box of the whole sheet.
                    value = if checks.get(j).map(|x| x.radio_button_value.as_str()) == Some("Y") { "Y".into() } else { "N".into() };
                    break;
                }
                if related.len() == 1 && b.radio_button_value == "N" && r.old.is_some() && r.old_display == "N" && b.field_value.is_empty() {
                    value = "Y".into();
                }
            }
            if related.len() == 1 && related[0].radio_button_value == "N" && related[0].field_value.is_empty() && r.old_display == "N" && r.old.is_some() {
                r.do_import = true;
            }
            r.new_display = value.clone();
            r.new_field = Some(c.clone());
            r.imp_display = value;
            r.imp = Imp::Mark;
            if r.old_display != r.new_display && !r.new_display.is_empty() {
                r.do_import = true;
            }
            w.rows.push(r);
        }
        for t in typed.iter().filter(|t| !t.field_value.is_empty()) {
            let mut r = ImportRow::new(&t.field_value, Kind::Med);
            r.new_display = "Y".into();
            r.new_field = Some(t.clone());
            r.imp_display = "[double click to pick]".into();
            r.imp = Imp::MedPick(0);
            r.imp_red = true;
            w.rows.push(r);
        }
        if has_problems {
            w.rows.push(ImportRow::header("Problems"));
        }
        let mut list = w.starting("problem:");
        let diseases = if list.is_empty() { vec![] } else { self.db.select::<Disease>("WHERE PatNum = ?", (pat,))? };
        let ddefs = self.db.select::<DiseaseDef>("", ())?;
        let mut i = 0;
        while i < list.len() {
            let name = list[i].field_name[8..].to_string();
            let mut old_display = String::new();
            let mut old = None;
            for d in &diseases {
                let dn = ddefs.iter().find(|x| x.disease_def_num == d.disease_def_num).map(|x| x.disease_name.as_str()).unwrap_or("");
                if dn == name {
                    old_display = if d.prob_status == ProblemStatus::Active { "Y".into() } else { "N".into() };
                    old = Some(d.disease_num);
                    break;
                }
            }
            self.yn_row(w, &mut list, i, name, old_display, old, Kind::Disease);
            i += 1;
        }
        Ok(())
    }

    /// An allergy or problem row from its Y/N boxes (the opposite box is taken off the list).
    #[allow(clippy::too_many_arguments)]
    fn yn_row(&mut self, w: &mut ImportWindow, list: &mut Vec<SheetField>, i: usize, name: String, old_display: String, old: Option<i64>, kind: Kind) {
        let cur = list[i].clone();
        let opp = list.iter().position(|x| x.sheet_field_num != cur.sheet_field_num && x.field_name == cur.field_name);
        let mut r = ImportRow::new(&name, kind);
        r.old_display = old_display;
        r.old = old;
        r.new_field = Some(cur.clone());
        let value;
        if cur.field_value.is_empty() {
            match opp {
                Some(o) if !list[o].field_value.is_empty() => value = if list[o].radio_button_value == "Y" { "Y" } else { "N" },
                _ => {
                    r.imp = Imp::Text(String::new());
                    w.rows.push(r);
                    if let Some(o) = opp {
                        list.remove(o);
                    }
                    return;
                }
            }
        } else {
            value = if cur.radio_button_value == "Y" { "Y" } else { "N" };
        }
        if let Some(o) = opp {
            list.remove(o);
        }
        r.new_display = value.into();
        r.imp_display = value.into();
        r.imp = Imp::Mark;
        r.do_import = r.old_display != r.new_display && !(r.old_display.is_empty() && r.new_display == "N");
        w.rows.push(r);
    }

    /// Import (butImport_Click). Ok(messages to show), the last being "Done."; Err for the checks that stop it.
    pub fn sheet_import_run(&mut self, w: &mut ImportWindow) -> Result<Vec<String>> {
        if !w.rows.iter().any(|r| r.do_import) {
            return fail("No rows are set for import.");
        }
        if w.rows.iter().any(|r| r.do_import && matches!(r.imp, Imp::Date(_)) && r.imp_display == INVALID_DATE) {
            return fail(format!("Please fix data entry errors first (ImportValues with '{INVALID_DATE}')."));
        }
        let mut messages = vec![];
        // SecurityLogHelper reads the grid before the import: imported rows whose import value differs from the current.
        let edited: Vec<(String, String, String)> = w
            .rows
            .iter()
            .filter(|r| !r.is_header && r.do_import && (r.old_null || r.imp_display != r.old_display))
            .map(|r| (r.label().to_string(), r.old_display.clone(), r.imp_display.clone()))
            .collect();
        let pat_num = w.patient.pat_num;
        if w.sheet.sheet_type == SheetTypeEnum::PatientForm {
            let old = w.patient.clone();
            let mut p = w.patient.clone();
            let mut refs = vec![];
            for r in w.rows.iter().filter(|r| r.do_import) {
                let text = r.imp_display.clone();
                let en = || if let Imp::Enum(n) = r.imp { n } else { 0 };
                match r.field_name.as_str() {
                    "LName" => p.l_name = text,
                    "FName" => p.f_name = text,
                    "MiddleI" => p.middle_i = text,
                    "Preferred" => p.preferred = text,
                    "Gender" => p.gender = PatientGender(en()),
                    "Position" => p.position = PatientPosition(en()),
                    "Birthdate" => {
                        if let Imp::Date(d) = r.imp {
                            p.birthdate = d;
                        }
                    }
                    "SSN" => p.ssn = text,
                    "WkPhone" => p.wk_phone = text,
                    "WirelessPhone" => p.wireless_phone = text,
                    "Email" => p.email = text,
                    "PreferContactMethod" => p.prefer_contact_method = ContactMethod(en()),
                    "PreferConfirmMethod" => p.prefer_confirm_method = ContactMethod(en()),
                    "PreferRecallMethod" => p.prefer_recall_method = ContactMethod(en()),
                    "referredFrom" => {
                        if let Imp::Referral(n) = r.imp {
                            refs.push(n);
                        }
                    }
                    "StudentStatus" => {
                        if let Imp::Text(v) = &r.imp {
                            p.student_status = v.clone();
                        }
                    }
                    "Address" => p.address = text,
                    "Address2" => p.address2 = text,
                    "City" => p.city = text,
                    "State" | "StateNoValidation" => p.state = text,
                    "Zip" => p.zip = text,
                    "HmPhone" => p.hm_phone = text,
                    _ => {}
                }
            }
            self.db.update(&p, &old)?;
            let phone_table = self.db.pref("PatientPhoneUsePhonenumberTable")?.as_deref() == Some("1");
            if phone_table && (p.hm_phone != old.hm_phone || p.wk_phone != old.wk_phone || p.wireless_phone != old.wireless_phone) {
                self.phone_sync_pats(std::slice::from_ref(&p))?;
            }
            if w.same_for_family {
                let archived_ok = self.has_permission(EnumPermType::ArchivedPatientEdit)?;
                let fam = self.db.select::<Patient>("WHERE Guarantor = ?", (p.guarantor,))?;
                if !archived_ok && fam.iter().any(|x| x.pat_status == PatientStatus::Archived) {
                    messages.push("Not authorized for\r\nArchived Patient Edit\r\nArchived patients in the family will not be updated.  All other family members will be updated as usual.".into());
                }
                self.update_address_for_family(&p, archived_ok, phone_table)?;
            }
            for (k, n) in refs.iter().enumerate() {
                let _ = k;
                let mut a = RefAttach { ref_type: ReferralType::RefFrom, item_order: 1, pat_num, ref_date: self.today(), referral_num: *n, ..Default::default() };
                self.db.insert(&mut a)?;
                let text = format!("Referred From {}", self.referral_name(*n)?);
                security_log::write(&mut self.db, &self.user, EnumPermType::RefAttachAdd, pat_num, &text, 0)?;
            }
            w.patient = p;
        }
        if w.sheet.sheet_type == SheetTypeEnum::MedicalHistory {
            self.import_medical(w)?;
        }
        let ice: Vec<&ImportRow> = w.rows.iter().filter(|r| r.field_name.starts_with("ICE") && r.do_import).collect();
        if !ice.is_empty() {
            let old = self.db.select_one::<PatientNote>(pat_num)?.unwrap_or_default();
            let mut n = old.clone();
            for r in ice {
                match r.field_name.as_str() {
                    "ICEName" => n.ice_name = r.imp_display.clone(),
                    "ICEPhone" => n.ice_phone = r.imp_display.clone(),
                    _ => {}
                }
            }
            self.db.update(&n, &old)?;
        }
        if !edited.is_empty() {
            let name = self.db.select_one::<Patient>(pat_num)?.map(|p| crate::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).unwrap_or_default();
            let mut text = format!("{} imported {}. The following fields were changed: \r\n", self.user.user_name, name);
            for (label, old, imp) in edited {
                text += &format!("{label} changed from '{old}' to '{imp}'\r\n");
            }
            let now = chrono::Local::now().naive_local();
            let now = chrono::Timelike::with_nanosecond(&now, 0).unwrap_or(now);
            security_log::write_full(&mut self.db, &self.user, EnumPermType::SheetEdit, pat_num, &text, 0, now)?;
        }
        messages.push("Done.".into());
        Ok(messages)
    }

    /// Patients.UpdateAddressForFam (not the super family).
    fn update_address_for_family(&mut self, p: &Patient, archived_ok: bool, phone_table: bool) -> Result<()> {
        let mut wher = format!("WHERE Guarantor = {}", p.guarantor);
        if !archived_ok {
            wher += &format!(" AND patient.PatStatus!={}", PatientStatus::Archived.0);
        }
        let olds = self.pats_text_order(&wher)?;
        self.db.execute(
            &format!("UPDATE patient SET Address = ?,Address2 = ?,City = ?,State = ?,Country = ?,Zip = ?,HmPhone = ? {wher}"),
            (p.address.clone(), p.address2.clone(), p.city.clone(), p.state.clone(), p.country.clone(), p.zip.clone(), p.hm_phone.clone()),
        )?;
        let news = self.db.select::<Patient>(&wher, ())?;
        self.family_change_logs(&olds, &wher, false)?;
        if phone_table && olds.iter().any(|o| news.iter().any(|n| n.pat_num == o.pat_num && n.hm_phone != o.hm_phone)) {
            self.phone_sync_pats(&news)?;
        }
        Ok(())
    }

    /// The medical history import: allergies, medications and problems with a Y or N to import.
    fn import_medical(&mut self, w: &ImportWindow) -> Result<()> {
        let pat = w.patient.pat_num;
        for r in w.rows.iter().filter(|r| r.do_import) {
            let yes = match r.imp_display.as_str() {
                "Y" => true,
                "N" => false,
                _ => continue,
            };
            match r.kind {
                Kind::Allergy => {
                    if let Some(num) = r.old {
                        if let Some(a) = self.db.select_one::<Allergy>(num)? {
                            let mut n = a.clone();
                            n.status_is_active = yes;
                            self.db.update(&n, &a)?;
                        }
                        continue;
                    }
                    if !yes {
                        continue;
                    }
                    let name = r.new_field.as_ref().map(|f| f.field_name[8..].to_string()).unwrap_or_default();
                    if let Some(d) = self.db.select::<AllergyDef>("WHERE IsHidden = 0 ORDER BY Description", ())?.into_iter().find(|d| d.description == name) {
                        let mut a = Allergy { allergy_def_num: d.allergy_def_num, pat_num: pat, status_is_active: true, ..Default::default() };
                        self.db.insert(&mut a)?;
                    }
                }
                Kind::Med => {
                    if let Some(num) = r.old {
                        if let Some(m) = self.db.select_one::<MedicationPat>(num)? {
                            let mut n = m.clone();
                            let today = self.today();
                            if yes {
                                // IsMedActive: no stop date, or one after today.
                                let active = chrono::Datelike::year(&m.date_stop) < 1880 || m.date_stop > today;
                                if !active {
                                    n.date_stop = cd_model::table::MIN_DATE;
                                }
                            } else {
                                n.date_stop = today;
                            }
                            self.db.update(&n, &m)?;
                        }
                        continue;
                    }
                    if !yes {
                        continue;
                    }
                    let text = r.new_field.as_ref().map(|f| f.field_value.clone()).unwrap_or_default();
                    let meds = self.db.select::<Medication>("ORDER BY MedName", ())?;
                    for m in meds {
                        if self.medication_description(m.medication_num)? == text {
                            let mut mp = MedicationPat { pat_num: pat, medication_num: m.medication_num, ..Default::default() };
                            self.db.insert(&mut mp)?;
                            break;
                        }
                    }
                }
                Kind::Disease => {
                    if let Some(num) = r.old {
                        if let Some(d) = self.db.select_one::<Disease>(num)? {
                            let mut n = d.clone();
                            n.prob_status = if yes { ProblemStatus::Active } else { ProblemStatus::Inactive };
                            self.db.update(&n, &d)?;
                        }
                        continue;
                    }
                    if !yes {
                        continue;
                    }
                    let name = r.new_field.as_ref().map(|f| f.field_name[8..].to_string()).unwrap_or_default();
                    if let Some(d) = self.db.select::<DiseaseDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().find(|d| d.disease_name == name) {
                        let mut x = Disease { pat_num: pat, disease_def_num: d.disease_def_num, prob_status: ProblemStatus::Active, ..Default::default() };
                        self.db.insert(&mut x)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}
