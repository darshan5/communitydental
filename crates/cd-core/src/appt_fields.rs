//! Setup > Appointments > Appointment Field Defs (FormApptFieldDefs, FrmApptFieldDefEdit with ApptFieldDefs' Insert,
//! Update, Delete and Sync) and the appointment's fields in Edit Appointment (Appointments.GetApptFields,
//! FrmApptFieldEdit, FrmApptFieldPickEdit with ApptFields.Upsert and DeleteFieldForAppt).
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// The Appointment Field Defs window: the defs in their order, each with " (Hidden)" when a field def link hides it.
#[derive(Clone, Debug, Default)]
pub struct ApptFieldDefsView {
    pub defs: Vec<ApptFieldDef>,
    pub hidden: Vec<bool>,
}

/// A row of the appointment's fields grid: the field (0 when not set yet), its name and value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApptFieldRow {
    pub appt_field_num: i64,
    pub field_name: String,
    pub field_value: String,
}

/// What double-clicking a field opens.
#[derive(Clone, Debug, PartialEq)]
pub enum ApptFieldEditor {
    /// FrmApptFieldEdit: the field and its value.
    Text(ApptField),
    /// FrmApptFieldPickEdit: the field, the pick list's items and the one selected (when the field is not new).
    Pick(ApptField, Vec<String>, Option<usize>),
}

impl Session {
    /// FormApptFieldDefs_Load / FillListMain: the defs sorted by ItemOrder, ItemOrder renumbered (and saved through Sync
    /// when any was off).
    pub fn appt_field_defs_open(&mut self) -> Result<ApptFieldDefsView> {
        self.require(EnumPermType::Setup)?;
        let mut v = ApptFieldDefsView { defs: self.db.select::<ApptFieldDef>("ORDER BY ApptFieldDefNum", ())?, hidden: vec![] };
        self.appt_field_defs_fill(&mut v)?;
        Ok(v)
    }

    /// FillListMain.
    pub fn appt_field_defs_fill(&mut self, v: &mut ApptFieldDefsView) -> Result<()> {
        // List.Sort is not stable; ItemOrder ties keep the cache's order closely enough.
        v.defs.sort_by_key(|d| d.item_order);
        let links = self.db.rows(&format!("SELECT FieldDefNum FROM fielddeflink WHERE FieldDefType = {}", FieldDefTypes::Appointment.0), ())?;
        let linked: Vec<i64> = links.iter().map(|r| r[0].as_i64()).collect();
        let mut needs = false;
        v.hidden.clear();
        for (i, d) in v.defs.iter_mut().enumerate() {
            v.hidden.push(linked.contains(&d.appt_field_def_num));
            if d.item_order != i as i32 {
                d.item_order = i as i32;
                needs = true;
            }
        }
        if needs {
            self.appt_field_defs_sync(&v.defs)?;
        }
        Ok(())
    }

    /// ApptFieldDefs.Sync: inserts the new defs, updates the changed, deletes those gone.
    pub fn appt_field_defs_sync(&mut self, defs: &[ApptFieldDef]) -> Result<()> {
        let db_defs = self.db.select::<ApptFieldDef>("", ())?;
        for d in &db_defs {
            if !defs.iter().any(|x| x.appt_field_def_num == d.appt_field_def_num) {
                self.db.execute("DELETE FROM apptfielddef WHERE ApptFieldDefNum = ?", (d.appt_field_def_num,))?;
            }
        }
        for d in defs {
            match db_defs.iter().find(|x| x.appt_field_def_num == d.appt_field_def_num && d.appt_field_def_num != 0) {
                Some(old) => {
                    self.db.update(d, old)?;
                }
                None => {
                    let mut n = d.clone();
                    self.db.insert(&mut n)?;
                }
            }
        }
        Ok(())
    }

    /// Up (true) or Down: the def swapped with its neighbour and the ItemOrders moved. Returns the new index.
    pub fn appt_field_defs_move(&mut self, v: &mut ApptFieldDefsView, idx: Option<usize>, up: bool) -> Result<Option<usize>> {
        let Some(i) = idx else { return fail("Please select an Appointment Field Definition first.") };
        if (up && i == 0) || (!up && i + 1 >= v.defs.len()) {
            return Ok(Some(i));
        }
        let j = if up { i - 1 } else { i + 1 };
        v.defs.swap(i, j);
        if up {
            v.defs[i].item_order += 1;
            v.defs[j].item_order -= 1;
        } else {
            v.defs[i].item_order -= 1;
            v.defs[j].item_order += 1;
        }
        self.appt_field_defs_fill(v)?;
        Ok(Some(j))
    }

    /// FormApptFieldDefs_FormClosing: Sync, and the setup log entry the Setup menu writes after.
    pub fn appt_field_defs_close(&mut self, v: &ApptFieldDefsView) -> Result<()> {
        self.appt_field_defs_sync(&v.defs)?;
        for t in [InvalidType::PatFields, InvalidType::Views] {
            let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Appointment Field Defs", 0)
    }

    /// FrmApptFieldDefEdit's Save: the name's uniqueness, the pick list, then Insert or Update (the appointment fields
    /// of the old name renamed).
    pub fn appt_field_def_save(&mut self, def: &mut ApptFieldDef, is_new: bool, name_old: &str, name: &str, field_type: ApptFieldType, pick_list: &str) -> Result<()> {
        if name_old != name || is_new {
            let exists = self.db.select::<ApptFieldDef>("", ())?.iter().any(|d| d.field_name == name);
            if exists && (is_new || name_old != name) {
                return fail("Field name currently being used.");
            }
        }
        def.field_name = name.to_string();
        def.field_type = field_type;
        if field_type == ApptFieldType::PickList {
            if pick_list.is_empty() {
                return fail("List cannot be blank.");
            }
            def.pick_list = pick_list.to_string();
        }
        if is_new {
            let n = self.db.rows("SELECT COUNT(*) FROM apptfielddef WHERE FieldName = ?", (def.field_name.clone(),))?[0][0].as_i64();
            if n != 0 {
                return fail("Field name already in use.");
            }
            self.db.insert(def)?;
        } else {
            let n = self.db.rows("SELECT COUNT(*) FROM apptfielddef WHERE FieldName = ? AND ApptFieldDefNum != ?", (def.field_name.clone(), def.appt_field_def_num))?[0][0].as_i64();
            if n != 0 {
                return fail("Field name already in use.");
            }
            if let Some(old) = self.db.select_one::<ApptFieldDef>(def.appt_field_def_num)? {
                self.db.update(def, &old)?;
            }
            self.db.execute("UPDATE apptfield SET FieldName = ? WHERE FieldName = ?", (def.field_name.clone(), name_old.to_string()))?;
        }
        Ok(())
    }

    /// FrmApptFieldDefEdit's Delete (ApptFieldDefs.Delete refuses a def in use) with its field def links.
    pub fn appt_field_def_delete(&mut self, def: &ApptFieldDef) -> Result<()> {
        let rows = self.db.rows_text(&format!(
            "SELECT LName,FName,AptDateTime FROM patient,apptfield,appointment WHERE patient.PatNum=appointment.PatNum AND appointment.AptNum=apptfield.AptNum AND FieldName='{}'",
            def.field_name.replace('\\', "\\\\").replace('\'', "\\'")
        ))?;
        if !rows.is_empty() {
            let mut s = format!("Not allowed to delete. Already in use by {} appointments, including \r\n", rows.len());
            for (i, r) in rows.iter().enumerate() {
                if i > 5 {
                    break;
                }
                // POut.DateT(aptDateTime,false): 'yyyy-MM-dd HH:mm:ss' without the quotes.
                let at = chrono::NaiveDateTime::parse_from_str(&r[2].as_str(), "%Y-%m-%d %H:%M:%S").map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_else(|_| r[2].as_str());
                s += &format!("{}, {}{}\r\n", r[0].as_str(), r[1].as_str(), at);
            }
            return fail(s);
        }
        self.db.execute("DELETE FROM apptfielddef WHERE ApptFieldDefNum = ?", (def.appt_field_def_num,))?;
        self.db.execute("DELETE FROM fielddeflink WHERE FieldDefNum = ? AND FieldDefType = ?", (def.appt_field_def_num, FieldDefTypes::Appointment.0))?;
        Ok(())
    }

    /// Appointments.GetApptFields(aptNum): every def not hidden in Edit Appointment, in order, with the appointment's
    /// value.
    pub fn appt_fields(&mut self, apt_num: i64) -> Result<Vec<ApptFieldRow>> {
        let sql = format!(
            "SELECT appointmentfield.ApptFieldNum,apptfielddef.FieldName,appointmentfield.FieldValue FROM apptfielddef \
            LEFT JOIN fielddeflink ON apptfielddef.ApptFieldDefNum=fielddeflink.FieldDefNum AND fielddeflink.FieldDefType={} AND fielddeflink.FieldLocation={} \
            LEFT JOIN (SELECT apptfield.ApptFieldNum,apptfield.FieldName,apptfield.FieldValue FROM apptfield WHERE AptNum = {apt_num} GROUP BY apptfield.FieldName) appointmentfield \
            ON apptfielddef.FieldName=appointmentfield.FieldName WHERE fielddeflink.FieldDefLinkNum IS NULL ORDER BY apptfielddef.ItemOrder",
            FieldDefTypes::Appointment.0,
            FieldLocations::AppointmentEdit.0
        );
        Ok(self.db.rows_text(&sql)?.iter().map(|r| ApptFieldRow { appt_field_num: r[0].as_i64(), field_name: r[1].as_str(), field_value: r[2].as_str() }).collect())
    }

    /// FillFields: the grid of Edit Appointment's fields (two untitled columns).
    pub fn appt_fields_grid(&mut self, apt_num: i64) -> Result<crate::grid::Grid> {
        let mut g = crate::grid::Grid::new("Appt Fields", &[("", 100.0), ("", 100.0)]);
        for f in self.appt_fields(apt_num)? {
            g.add(crate::grid::cells([f.field_name, f.field_value]));
        }
        Ok(g)
    }

    /// gridFields_CellDoubleClick: the editor the field's def calls for.
    pub fn appt_field_editor(&mut self, apt_num: i64, row: &ApptFieldRow) -> Result<ApptFieldEditor> {
        let dup = !self.db.rows("SELECT COUNT(*) FROM apptfielddef GROUP BY FieldName HAVING COUNT(FieldName) > 1", ())?.is_empty();
        if dup {
            return fail("There are duplicate appointment field defs, go rename or delete the duplicates.");
        }
        let existing = if row.appt_field_num > 0 { self.db.select_one::<ApptField>(row.appt_field_num)? } else { None };
        let field = existing.clone().unwrap_or(ApptField { apt_num, field_name: row.field_name.clone(), ..Default::default() });
        let Some(def) = self.db.select::<ApptFieldDef>("", ())?.into_iter().find(|d| d.field_name == field.field_name) else {
            return fail("This Appointment Field Def no longer exists.");
        };
        if def.field_type == ApptFieldType::PickList {
            let items: Vec<String> = def.pick_list.split("\r\n").map(|s| s.to_string()).collect();
            let sel = if existing.is_some() { items.iter().position(|i| *i == field.field_value) } else { None };
            return Ok(ApptFieldEditor::Pick(field, items, sel));
        }
        Ok(ApptFieldEditor::Text(field))
    }

    /// FrmApptFieldEdit / FrmApptFieldPickEdit's Save or OK: a blank value deletes the field (or does nothing for a new
    /// one); otherwise ApptFields.Upsert (any copy deleted, then inserted).
    pub fn appt_field_save(&mut self, field: &ApptField, value: &str) -> Result<()> {
        if value.is_empty() {
            if field.appt_field_num == 0 {
                return Ok(());
            }
            self.db.execute("DELETE FROM apptfield WHERE AptNum = ? AND FieldName = ?", (field.apt_num, field.field_name.clone()))?;
            return Ok(());
        }
        self.db.execute("DELETE FROM apptfield WHERE AptNum = ? AND FieldName = ?", (field.apt_num, field.field_name.clone()))?;
        let mut f = ApptField { appt_field_num: 0, field_value: value.to_string(), ..field.clone() };
        self.db.insert(&mut f)?;
        Ok(())
    }
}
