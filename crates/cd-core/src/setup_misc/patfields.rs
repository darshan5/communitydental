//! Setup > Patient Field Defs (FormPatFieldDefs, FormPatFieldDefEdit and the pick list item window).
use super::{pref_update, signal};
use crate::{fail, Result, Session};
use cd_model::{DisplayFieldCategory, InvalidType, PatFieldDef, PatFieldPickItem, PatFieldType};

/// The field types offered (every type but the deprecated In Case Of Emergency), with 24.3's descriptions.
pub const FIELD_TYPES: [(PatFieldType, &str); 8] = [
    (PatFieldType::Text, "Text"),
    (PatFieldType::PickList, "PickList"),
    (PatFieldType::Date, "Date"),
    (PatFieldType::Checkbox, "Checkbox"),
    (PatFieldType::Currency, "Currency"),
    (PatFieldType(6), "CareCredit Pre-Approval Status"),
    (PatFieldType(7), "CareCredit Pre-Approval Amount"),
    (PatFieldType(8), "CareCredit Available Credit"),
];

pub fn type_description(t: PatFieldType) -> String {
    match FIELD_TYPES.iter().find(|(x, _)| *x == t) {
        Some((_, d)) => d.to_string(),
        None if t.0 == 5 => "InCaseOfEmergency".into(),
        None => t.0.to_string(),
    }
}

/// The CareCredit types (6-8).
pub fn is_care_credit(t: PatFieldType) -> bool {
    (6..=8).contains(&t.0)
}

/// The list window.
#[derive(Clone, Debug, Default)]
pub struct DefsWindow {
    pub defs: Vec<PatFieldDef>,
    pub display_renamed: bool,
    /// Something changed: the PatFields signal goes out on closing.
    pub changed: bool,
}

/// The edit window.
#[derive(Clone, Debug, Default)]
pub struct DefEdit {
    pub def: PatFieldDef,
    pub is_new: bool,
    pub name_old: Option<String>,
    pub name: String,
    pub hidden: bool,
    pub field_type: PatFieldType,
    /// Filled when the pick list is shown (on opening a pick list, or after its items change).
    pub picks: Vec<PatFieldPickItem>,
    pub has_changed: bool,
}

impl DefEdit {
    pub fn is_pick_list(&self) -> bool {
        self.field_type == PatFieldType::PickList
    }
    /// The type box: disabled for the CareCredit types, and while a pick list has items.
    pub fn type_enabled(&self) -> bool {
        !(is_care_credit(self.def.field_type) && is_care_credit(self.field_type)) && !(self.is_pick_list() && !self.picks.is_empty())
    }
    pub fn type_label(&self) -> &'static str {
        if self.is_pick_list() && !self.picks.is_empty() {
            "Field Type  (Picklist must be empty to change type)"
        } else {
            "Field Type"
        }
    }
}

/// The pick list item window.
#[derive(Clone, Debug, Default)]
pub struct PickEdit {
    pub item: PatFieldPickItem,
    pub is_new: bool,
    pub name: String,
    pub abbreviation: String,
    pub hidden: bool,
}

impl Session {
    pub fn pat_field_defs_open(&mut self) -> Result<DefsWindow> {
        self.require(cd_model::EnumPermType::Setup)?;
        let display_renamed = self.db.pref("DisplayRenamedPatFields")?.map(|v| crate::setup_prefs::pin_bool(&v)).unwrap_or(false);
        let mut w = DefsWindow { display_renamed, ..Default::default() };
        self.pat_field_defs_fill(&mut w)?;
        Ok(w)
    }

    pub fn pat_field_defs_fill(&mut self, w: &mut DefsWindow) -> Result<()> {
        w.defs = self.db.select::<PatFieldDef>("ORDER BY ItemOrder", ())?;
        Ok(())
    }

    /// Up/Down: the two rows' orders move by one each (as 24.3 does, not renumbered); gives the new selection.
    pub fn pat_field_defs_move(&mut self, w: &mut DefsWindow, sel: Option<usize>, up: bool) -> Result<Option<usize>> {
        let Some(i) = sel else { return fail("Please select an item in the grid first.") };
        if (up && i == 0) || (!up && i + 1 >= w.defs.len()) {
            return Ok(Some(i));
        }
        let j = if up { i - 1 } else { i + 1 };
        let (old_i, old_j) = (w.defs[i].clone(), w.defs[j].clone());
        let mut a = old_i.clone();
        let mut b = old_j.clone();
        if up {
            a.item_order -= 1;
            b.item_order += 1;
        } else {
            a.item_order += 1;
            b.item_order -= 1;
        }
        self.db.update(&a, &old_i)?;
        self.db.update(&b, &old_j)?;
        w.changed = true;
        self.pat_field_defs_fill(w)?;
        Ok(Some(j))
    }

    /// Add: the field def is inserted first (its pick items need its key); Cancel deletes it again.
    pub fn pat_field_def_add(&mut self, w: &DefsWindow) -> Result<DefEdit> {
        let mut def = PatFieldDef { item_order: w.defs.len() as i32, ..Default::default() };
        self.db.insert(&mut def)?;
        Ok(self.pat_field_def_edit_open(def, true))
    }

    pub fn pat_field_def_edit_open(&mut self, def: PatFieldDef, is_new: bool) -> DefEdit {
        let mut e = DefEdit { name: def.field_name.clone(), field_type: def.field_type, is_new, ..Default::default() };
        if !is_new {
            e.name_old = Some(def.field_name.clone());
            e.hidden = def.is_hidden;
        }
        e.def = def;
        if e.is_pick_list() {
            let _ = self.pat_field_def_fill_picks(&mut e);
        }
        e
    }

    pub fn pat_field_def_fill_picks(&mut self, e: &mut DefEdit) -> Result<()> {
        let mut picks = self.db.select::<PatFieldPickItem>("WHERE PatFieldDefNum = ?", (e.def.pat_field_def_num,))?;
        picks.sort_by_key(|p| p.item_order);
        e.picks = picks;
        Ok(())
    }

    /// The edit window closed with Cancel (or Delete of a new one): a new def is deleted again.
    pub fn pat_field_def_edit_cancel(&mut self, e: &DefEdit) -> Result<()> {
        if e.is_new {
            self.db.execute("DELETE FROM patfielddef WHERE PatFieldDefNum = ?", (e.def.pat_field_def_num,))?;
        }
        Ok(())
    }

    /// The edit window closed with OK: the list refreshes and remembers the change.
    pub fn pat_field_def_edit_done(&mut self, w: &mut DefsWindow, e: &DefEdit) -> Result<()> {
        w.changed |= if e.is_new { true } else { e.has_changed };
        self.pat_field_defs_fill(w)
    }

    /// Save: 24.3's rename checks, then the row, the patients' field names, and the display fields signal when a
    /// SuperFamily column used the old name.
    pub fn pat_field_def_save(&mut self, e: &mut DefEdit) -> Result<()> {
        let old_name = e.name_old.clone();
        if !e.is_new && old_name.as_deref() != Some(e.name.as_str()) {
            let old = old_name.clone().unwrap_or_default();
            if is_care_credit(e.def.field_type) && self.db.rows("SELECT COUNT(*) FROM patfield WHERE FieldName = ?", (old.clone(),))?[0][0].as_i64() != 0 {
                e.name = old;
                return fail("CareCredit field name currently being used. Cannot rename.");
            }
            if !self.db.rows("SELECT PatFieldDefNum FROM patfielddef WHERE FieldName = ?", (e.name.clone(),))?.is_empty() {
                return fail("Field name currently being used.");
            }
        }
        let before = e.def.clone();
        e.def.field_name = e.name.clone();
        e.def.is_hidden = e.hidden;
        e.def.field_type = e.field_type;
        if e.def.field_type == PatFieldType::PickList && e.picks.is_empty() {
            return fail("List cannot be blank.");
        }
        self.db.update(&e.def, &before)?;
        e.has_changed = true;
        if let Some(old) = &old_name {
            if !e.is_new && &e.def.field_name != old {
                self.db.execute("UPDATE patfield SET FieldName = ? WHERE FieldName = ?", (e.def.field_name.clone(), old.clone()))?;
            }
        }
        // 24.3 renames the SuperFamily grid column in its cache only (nothing is saved) and signals DisplayFields.
        if let Some(old) = &old_name {
            let used = self.db.rows(
                "SELECT COUNT(*) FROM displayfield WHERE Category = ? AND InternalName = '' AND Description = ?",
                (DisplayFieldCategory::SuperFamilyGridCols.0, old.clone()),
            )?[0][0]
                .as_i64();
            if used > 0 {
                signal(self, InvalidType::DisplayFields)?;
            }
        }
        Ok(())
    }

    /// Delete's checks before the question ("Delete this item?"). Ok(false): a new def, closed as Cancel.
    pub fn pat_field_def_delete_check(&mut self, e: &DefEdit) -> Result<bool> {
        if e.is_new {
            return Ok(false);
        }
        if is_care_credit(e.def.field_type) {
            // As in 24.3: refused when another visible def has the same CareCredit type.
            let others = self.db.rows(
                "SELECT COUNT(*) FROM patfielddef WHERE PatFieldDefNum <> ? AND FieldType = ? AND IsHidden = 0",
                (e.def.pat_field_def_num, e.def.field_type.0),
            )?[0][0]
                .as_i64();
            if others > 0 {
                return fail(format!("Not allowed to delete because this is the last field def with the type {}.", e.def.field_type.name()));
            }
        }
        if e.is_pick_list() {
            let mut msg = String::new();
            let picks = self.db.select::<PatFieldPickItem>("WHERE PatFieldDefNum = ?", (e.def.pat_field_def_num,))?;
            for p in &picks {
                let used = self.db.rows("SELECT PatNum FROM patfield WHERE FieldName = ? AND FieldValue = ?", (e.def.field_name.clone(), p.name.clone()))?;
                if !used.is_empty() {
                    msg += &format!("\r\n{}", p.name);
                }
            }
            if !msg.is_empty() {
                return fail(format!("Not allowed to delete because the following pick list items are still in use:{msg}"));
            }
        }
        Ok(true)
    }

    /// Delete after the question: refused when patients use the field (24.3's message); also removes its field links.
    pub fn pat_field_def_delete(&mut self, e: &mut DefEdit) -> Result<()> {
        let users = self.db.rows(
            "SELECT LName,FName FROM patient,patfield WHERE patient.PatNum=patfield.PatNum AND FieldName = ?",
            (e.def.field_name.clone(),),
        )?;
        if !users.is_empty() {
            let mut s = format!("Not allowed to delete. Already in use by {} patients, including \r\n", users.len());
            for r in users.iter().take(6) {
                s += &format!("{}, {}\r\n", r[0].as_str(), r[1].as_str());
            }
            return fail(s);
        }
        if is_care_credit(e.def.field_type) {
            let desc = match e.def.field_type.0 {
                7 => "CareCreditPatFieldPreApprovalAmt",
                8 => "CareCreditPatFieldAvailableCredit",
                _ => "CareCreditPatField",
            };
            let n = self.db.rows(
                "SELECT COUNT(*) FROM programproperty WHERE ProgramNum = (SELECT ProgramNum FROM program WHERE ProgName = 'CareCredit') AND PropertyDesc = ? AND PropertyValue = ?",
                (desc, e.def.pat_field_def_num.to_string()),
            )?[0][0]
                .as_i64();
            if n != 0 {
                return fail("Not allowed to delete. Already in use by CareCredit.");
            }
        }
        self.db.execute("DELETE FROM patfielddef WHERE PatFieldDefNum = ?", (e.def.pat_field_def_num,))?;
        e.has_changed = true;
        if e.def.pat_field_def_num != 0 {
            self.db.execute("DELETE FROM fielddeflink WHERE FieldDefNum = ? AND FieldDefType = 1", (e.def.pat_field_def_num,))?;
        }
        Ok(())
    }

    pub fn pat_field_pick_open(&mut self, e: &DefEdit, row: Option<usize>) -> PickEdit {
        match row.and_then(|r| e.picks.get(r)) {
            Some(p) => PickEdit { item: p.clone(), is_new: false, name: p.name.clone(), abbreviation: p.abbreviation.clone(), hidden: p.is_hidden },
            None => PickEdit {
                item: PatFieldPickItem { item_order: e.picks.len() as i32, pat_field_def_num: e.def.pat_field_def_num, ..Default::default() },
                is_new: true,
                ..Default::default()
            },
        }
    }

    fn field_name_of(&mut self, def_num: i64) -> Result<String> {
        Ok(self.db.rows("SELECT FieldName FROM patfielddef WHERE PatFieldDefNum = ?", (def_num,))?.first().map(|r| r[0].as_str()).unwrap_or_default())
    }

    /// The pick item's Save. Ok(false): nothing changed on an existing item (closed as Cancel).
    pub fn pat_field_pick_save(&mut self, p: &mut PickEdit) -> Result<bool> {
        if !p.is_new && p.item.name == p.name && p.item.abbreviation == p.abbreviation && p.item.is_hidden == p.hidden {
            return Ok(false);
        }
        let list = self.db.select::<PatFieldPickItem>("WHERE PatFieldDefNum = ?", (p.item.pat_field_def_num,))?;
        if p.item.name != p.name && list.iter().any(|x| x.name == p.name) {
            return fail("That name already exists in this picklist, please choose a different name.");
        }
        if !p.abbreviation.is_empty() && p.item.abbreviation != p.abbreviation && list.iter().any(|x| x.abbreviation == p.abbreviation) {
            return fail("That abbreviation already exists in this picklist, please choose a different abbreviation.");
        }
        if !p.is_new && p.item.name != p.name {
            let field = self.field_name_of(p.item.pat_field_def_num)?;
            self.db.execute("UPDATE patfield SET FieldValue = ? WHERE FieldName = ? AND FieldValue = ?", (p.name.clone(), field, p.item.name.clone()))?;
        }
        let before = p.item.clone();
        p.item.name = p.name.clone();
        p.item.abbreviation = p.abbreviation.clone();
        p.item.is_hidden = p.hidden;
        if p.is_new {
            self.db.insert(&mut p.item)?;
        } else {
            self.db.update(&p.item, &before)?;
        }
        Ok(true)
    }

    /// The pick item's Delete before its question. Ok(false): a new item (closed as Cancel). The question is
    /// "This item is not currently associated with any patients. Delete this item?".
    pub fn pat_field_pick_delete_check(&mut self, p: &PickEdit) -> Result<bool> {
        if p.is_new {
            return Ok(false);
        }
        let field = self.field_name_of(p.item.pat_field_def_num)?;
        let pats: Vec<i64> =
            self.db.rows("SELECT PatNum FROM patfield WHERE FieldName = ? AND FieldValue = ?", (field, p.item.name.clone()))?.iter().map(|r| r[0].as_i64()).collect();
        if !pats.is_empty() {
            let mut msg = "Cannot delete this item because it's currently associated with the following patients:".to_string();
            for pat in pats {
                let r = self.db.rows("SELECT FName,Preferred,MiddleI,LName FROM patient WHERE PatNum = ?", (pat,))?;
                if let Some(r) = r.first() {
                    msg += &format!("\r\n  {}", crate::format::name_fl(&r[3].as_str(), &r[0].as_str(), &r[1].as_str(), &r[2].as_str()));
                }
            }
            return fail(msg);
        }
        Ok(true)
    }

    pub fn pat_field_pick_delete(&mut self, p: &PickEdit) -> Result<()> {
        self.db.execute("DELETE FROM patfieldpickitem WHERE PatFieldPickItemNum = ?", (p.item.pat_field_pick_item_num,))?;
        Ok(())
    }

    /// A pick item window closed with OK.
    pub fn pat_field_pick_done(&mut self, e: &mut DefEdit) -> Result<()> {
        e.has_changed = true;
        self.pat_field_def_fill_picks(e)
    }

    /// Pick list Up/Down for the selected rows; gives the new selection.
    pub fn pat_field_picks_move(&mut self, e: &mut DefEdit, sel: &[usize], up: bool) -> Result<Vec<usize>> {
        if sel.is_empty() {
            return fail("Please select an item in the grid first.");
        }
        let mut s = sel.to_vec();
        s.sort_unstable();
        if (up && s[0] == 0) || (!up && *s.last().unwrap() + 1 == e.picks.len()) {
            return Ok(s);
        }
        if up {
            for &i in &s {
                e.picks.swap(i - 1, i);
            }
        } else {
            for &i in s.iter().rev() {
                e.picks.swap(i, i + 1);
            }
        }
        e.has_changed = true;
        for i in 0..e.picks.len() {
            if e.picks[i].item_order != i as i32 {
                let before = e.picks[i].clone();
                e.picks[i].item_order = i as i32;
                self.db.update(&e.picks[i], &before)?;
            }
        }
        self.pat_field_def_fill_picks(e)?;
        Ok(s.iter().map(|i| if up { i - 1 } else { i + 1 }).collect())
    }

    /// Merge's check (exactly two rows) before its question ("Once items have been merged, it is not possible to
    /// unmerge them.  Continue?").
    pub fn pat_field_picks_merge_check(&self, sel: &[usize]) -> Result<()> {
        if sel.len() != 2 {
            return fail("Please select exactly 2 items to merge together.");
        }
        Ok(())
    }

    /// Merge: the first item takes the name "A/B", the patients' values follow, and the second item is deleted.
    pub fn pat_field_picks_merge(&mut self, e: &mut DefEdit, sel: &[usize]) -> Result<()> {
        let a = e.picks[sel[0]].clone();
        let b = e.picks[sel[1]].clone();
        let new_name = format!("{}/{}", a.name, b.name);
        let field = self.field_name_of(e.def.pat_field_def_num)?;
        self.db.execute("UPDATE patfield SET FieldValue = ? WHERE FieldName = ? AND FieldValue = ?", (new_name.clone(), field.clone(), a.name.clone()))?;
        self.db.execute("UPDATE patfield SET FieldValue = ? WHERE FieldName = ? AND FieldValue = ?", (new_name.clone(), field, b.name.clone()))?;
        let mut na = a.clone();
        na.name = new_name;
        self.db.update(&na, &a)?;
        self.db.execute("DELETE FROM patfieldpickitem WHERE PatFieldPickItemNum = ?", (b.pat_field_pick_item_num,))?;
        self.pat_field_def_fill_picks(e)
    }

    /// Closing the list: the renamed-fields box, the order renumbered, the signals, then the menu's log entry.
    pub fn pat_field_defs_close(&mut self, w: &mut DefsWindow) -> Result<()> {
        if pref_update(self, "DisplayRenamedPatFields", if w.display_renamed { "1" } else { "0" })? {
            signal(self, InvalidType::Prefs)?;
        }
        for i in 0..w.defs.len() {
            if w.defs[i].item_order != i as i32 {
                let before = w.defs[i].clone();
                w.defs[i].item_order = i as i32;
                self.db.update(&w.defs[i], &before)?;
                w.changed = true;
            }
        }
        if w.changed {
            signal(self, InvalidType::PatFields)?;
        }
        super::setup_log(self, "Patient Field Defs")
    }
}
