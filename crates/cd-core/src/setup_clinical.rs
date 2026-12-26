//! Clinical setup windows: Quick Paste Notes (FrmQuickPaste with its category and note windows).
mod autocodes;
mod autonotes;
mod lists;
mod procbuttons;
pub use autocodes::*;
pub use autonotes::*;
pub use lists::*;
pub use procbuttons::*;

use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// EnumQuickPasteType names, in order (the category window's "default for" list leaves out the HQ-only ones).
pub const QUICK_PASTE_TYPES: [&str; 44] = [
    "None", "Procedure", "Appointment", "CommLog", "Adjustment", "Claim", "Email", "InsPlan", "Letter", "MedicalSummary", "ServiceNotes", "MedicalHistory", "MedicationEdit",
    "MedicationPat", "PatAddressNote", "Payment", "PayPlan", "Query", "Referral", "Rx", "FinancialNotes", "ChartTreatment", "MedicalUrgent", "Statement", "Recall", "Popup",
    "TxtMsg", "Task", "Schedule", "TreatPlan", "ClaimCustomTrack", "AutoNotePrompt", "JobManager", "ReadOnly", "Lab", "Equipment", "Etrans834Import", "InCaseOfEmergency",
    "ProviderSearchFilter", "ProgramLink", "PhoneEmpDefaultStatus", "WebChat", "FAQ", "Sheets",
];
/// HQ-only types (WebChat, ProviderSearchFilter, JobManager, PhoneEmpDefaultStatus, FAQ).
const HQ_TYPES: [usize; 5] = [41, 38, 32, 40, 42];

/// The types offered in the category window: (enum value, name).
pub fn quick_paste_types_offered() -> Vec<(i32, &'static str)> {
    QUICK_PASTE_TYPES.iter().enumerate().filter(|(i, _)| !HQ_TYPES.contains(i)).map(|(i, n)| (i as i32, *n)).collect()
}

/// The Quick Paste Notes window (setup mode).
#[derive(Clone, Debug, Default)]
pub struct QuickPasteView {
    pub cats: Vec<QuickPasteCat>,
    cats_old: Vec<QuickPasteCat>,
    pub notes: Vec<QuickPasteNote>,
    notes_old: Vec<QuickPasteNote>,
    pub cat_index: Option<usize>,
    /// The selected row of the notes grid.
    pub note_sel: Option<usize>,
    pub has_changes: bool,
    pub can_edit: bool,
}

/// StringTools.Truncate with the ellipsis.
fn truncate(s: &str, max: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() > max {
        return c[..max - 3].iter().collect::<String>() + "...";
    }
    s.to_string()
}

impl QuickPasteView {
    /// FillCats: keep the selection if it still exists, else the last category.
    fn fill_cats(&mut self) {
        if self.cat_index.is_some_and(|i| i >= self.cats.len()) {
            self.cat_index = None;
        }
        if self.cat_index.is_none() && !self.cats.is_empty() {
            self.cat_index = Some(self.cats.len() - 1);
        }
    }

    /// FillMain: the notes are ordered by item order (a stable sort, kept), and those of the category listed.
    pub fn fill_main(&mut self) {
        self.notes.sort_by_key(|n| n.item_order);
        let count = self.row_notes().len();
        match self.note_sel {
            None if count > 0 => self.note_sel = Some(count - 1),
            Some(i) if i >= count => self.note_sel = None,
            _ => {}
        }
    }

    /// Indexes into `notes` of the rows shown.
    pub fn row_notes(&self) -> Vec<usize> {
        let Some(ci) = self.cat_index else { return vec![] };
        let cat = self.cats[ci].quick_paste_cat_num;
        let mut idx: Vec<usize> = (0..self.notes.len()).filter(|&i| self.notes[i].quick_paste_cat_num == cat).collect();
        idx.sort_by_key(|&i| self.notes[i].item_order);
        idx
    }

    /// The grid: Abbr ("?" before it), Note (one line, 120 characters).
    pub fn rows(&self) -> Vec<Vec<String>> {
        self.row_notes()
            .into_iter()
            .map(|i| {
                let n = &self.notes[i];
                let abbr = if n.abbreviation.trim().is_empty() { String::new() } else { format!("?{}", n.abbreviation) };
                vec![abbr, truncate(&n.note.replace(['\r', '\n'], ""), 120)]
            })
            .collect()
    }

    pub fn select_cat(&mut self, i: usize) {
        self.cat_index = Some(i);
        self.fill_main();
    }

    /// Up / Down for categories.
    pub fn move_cat(&mut self, down: bool) -> Result<()> {
        let Some(i) = self.cat_index else { return fail("Please select a category first.") };
        if down {
            if i + 1 >= self.cats.len() {
                return Ok(());
            }
            self.cats.swap(i, i + 1);
            self.cat_index = Some(i + 1);
        } else {
            if i == 0 {
                return Ok(());
            }
            self.cats.swap(i - 1, i);
            self.cat_index = Some(i - 1);
        }
        self.fill_cats();
        self.fill_main();
        Ok(())
    }

    /// Delete a category (after "Are you sure ...?"): it and its notes leave the lists; saving deletes them.
    pub fn delete_cat_check(&self) -> Result<()> {
        if self.cat_index.is_none() {
            return fail("Please select a category first.");
        }
        Ok(())
    }
    pub fn delete_cat(&mut self) {
        let Some(i) = self.cat_index else { return };
        let c = self.cats.remove(i);
        self.notes.retain(|n| n.quick_paste_cat_num != c.quick_paste_cat_num);
        self.fill_cats();
        self.fill_main();
    }

    /// A category edited in its window (double-click).
    pub fn set_cat(&mut self, c: QuickPasteCat) {
        if let Some(i) = self.cat_index {
            self.cats[i] = c;
        }
        self.fill_cats();
        self.fill_main();
    }

    /// Up / Down for notes: the two swap item orders (as positions in the whole list).
    pub fn move_note(&mut self, down: bool) -> Result<()> {
        let Some(sel) = self.note_sel else { return fail("Please select a note first.") };
        let rows = self.row_notes();
        let dest = sel as i64 + if down { 1 } else { -1 };
        if dest < 0 || dest >= rows.len() as i64 {
            return Ok(());
        }
        let (a, b) = (rows[sel], rows[dest as usize]);
        // IndexOf in the list as it stands (sorted by item order).
        let (ia, ib) = (a as i32, b as i32);
        self.notes[a].item_order = ib;
        self.notes[b].item_order = ia;
        self.fill_main();
        self.note_sel = Some(dest as usize);
        Ok(())
    }

    /// Alphabetize (after its question): the category's notes take its item orders sorted by abbreviation or note.
    pub fn alphabetize(&mut self, by_abbrev: bool) {
        let rows: Vec<usize> = {
            let Some(ci) = self.cat_index else { return };
            let cat = self.cats[ci].quick_paste_cat_num;
            (0..self.notes.len()).filter(|&i| self.notes[i].quick_paste_cat_num == cat).collect()
        };
        let mut sorted = rows.clone();
        let key = |i: &usize| if by_abbrev { self.notes[*i].abbreviation.clone() } else { self.notes[*i].note.clone() };
        sorted.sort_by(|a, b| crate::format::compare_codes(&key(a), &key(b)));
        let mut orders: Vec<i32> = rows.iter().map(|&i| self.notes[i].item_order).collect();
        orders.sort();
        for (k, &i) in sorted.iter().enumerate() {
            self.notes[i].item_order = orders[k];
        }
        self.has_changes = true;
        self.fill_main();
    }

    /// A note added in its window: inserted before the selected row's note (or at the end).
    pub fn add_note(&mut self, n: QuickPasteNote) {
        match self.note_sel.and_then(|s| self.row_notes().get(s).copied()) {
            Some(i) => self.notes.insert(i, n),
            None => self.notes.push(n),
        }
        self.fill_main();
    }

    /// A note edited (Some) or deleted (None) in its window.
    pub fn set_note(&mut self, row: usize, n: Option<QuickPasteNote>) {
        let Some(&i) = self.row_notes().get(row) else { return };
        match n {
            Some(n) => self.notes[i] = n,
            None => {
                self.notes.remove(i);
            }
        }
        self.fill_main();
    }
}

/// Crud Sync for one table: inserts, then updates, then deletes, the lists walked in primary key order (.NET's sort).
fn sync<T: cd_model::table::Table + Clone + PartialEq>(db: &mut cd_db::Db, new: &[T], old: &[T], pk: impl Fn(&T) -> i64) -> Result<bool> {
    let mut n: Vec<T> = new.to_vec();
    let mut o: Vec<T> = old.to_vec();
    crate::dotnet_sort::sort_by(&mut n, |a, b| pk(a).cmp(&pk(b)));
    crate::dotnet_sort::sort_by(&mut o, |a, b| pk(a).cmp(&pk(b)));
    let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
    let (mut i, mut j) = (0, 0);
    while i < n.len() || j < o.len() {
        if j >= o.len() || (i < n.len() && pk(&n[i]) < pk(&o[j])) {
            ins.push(n[i].clone());
            i += 1;
        } else if i >= n.len() || pk(&n[i]) > pk(&o[j]) {
            del.push(o[j].clone());
            j += 1;
        } else {
            upd.push((n[i].clone(), o[j].clone()));
            i += 1;
            j += 1;
        }
    }
    let mut changed = 0;
    for mut x in ins.clone() {
        db.insert(&mut x)?;
    }
    for (a, b) in &upd {
        if db.update(a, b)? {
            changed += 1;
        }
    }
    for d in &del {
        db.execute(&format!("DELETE FROM {} WHERE {} = ?", T::NAME, T::COLS[T::PK].name), (pk(d),))?;
    }
    Ok(!ins.is_empty() || changed > 0 || !del.is_empty())
}

impl Session {
    /// Setup > Quick Paste Notes: the categories and notes in item order; editing needs AutoNoteQuickNoteEdit.
    pub fn quick_paste_open(&mut self) -> Result<QuickPasteView> {
        let can_edit = self.has_permission(EnumPermType::AutoNoteQuickNoteEdit)?;
        let cats = self.db.select::<QuickPasteCat>("ORDER BY ItemOrder", ())?;
        let notes = self.db.select::<QuickPasteNote>("ORDER BY ItemOrder", ())?;
        let mut v = QuickPasteView { cats_old: cats.clone(), cats, notes_old: notes.clone(), notes, can_edit, ..Default::default() };
        v.cat_index = if v.cats.is_empty() { None } else { Some(0) };
        v.fill_cats();
        v.fill_main();
        Ok(v)
    }

    /// FrmQuickPaste in selection mode (an ODtextBox's Ctrl+Q): nothing editable; the category whose "default for"
    /// list holds the box's type is selected (QuickPasteCats.GetDefaultType), else the first; the last note selected.
    pub fn quick_paste_open_select(&mut self, qp_type: i32) -> Result<QuickPasteView> {
        let cats = self.db.select::<QuickPasteCat>("ORDER BY ItemOrder", ())?;
        let notes = self.db.select::<QuickPasteNote>("ORDER BY ItemOrder", ())?;
        let mut v = QuickPasteView { cats_old: cats.clone(), cats, notes_old: notes.clone(), notes, can_edit: false, ..Default::default() };
        v.fill_cats();
        v.cat_index = if v.cats.is_empty() {
            None
        } else if qp_type == 0 {
            Some(0)
        } else {
            Some(v.cats.iter().position(|c| !c.default_for_types.is_empty() && c.default_for_types.split(',').any(|t| t == qp_type.to_string())).unwrap_or(0))
        };
        v.fill_main();
        Ok(v)
    }

    /// QuickPasteNotes.Substitute: each "?abbr" standing alone (whitespace or the ends either side) in the text is
    /// replaced by its note, for the notes of the categories defaulted for the type (or the first category).
    pub fn quick_paste_substitute(&mut self, text: &str, qp_type: i32) -> Result<String> {
        let cats = self.db.select::<QuickPasteCat>("ORDER BY ItemOrder", ())?;
        let notes = self.db.select::<QuickPasteNote>("ORDER BY ItemOrder", ())?;
        Ok(quick_paste_substitute_in(&cats, &notes, text, qp_type))
    }

    /// The category window's Save: refused without a description; a new category is saved at once and placed at the
    /// selected position.
    pub fn quick_paste_cat_save(&mut self, v: &mut QuickPasteView, mut c: QuickPasteCat, description: &str, types: &[i32]) -> Result<()> {
        if description.is_empty() {
            return fail("Description cannot be blank");
        }
        c.description = description.into();
        c.default_for_types = types.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(",");
        if c.quick_paste_cat_num == 0 {
            self.db.insert(&mut c)?;
            v.has_changes = true;
            v.cats_old.push(c.clone());
            match v.cat_index {
                Some(i) => v.cats.insert(i, c),
                None => v.cats.push(c),
            }
            v.fill_cats();
            v.fill_main();
        } else {
            v.set_cat(c);
        }
        Ok(())
    }

    /// The note window's Save checks (? and * not allowed in the abbreviation) and the "already in use" question text.
    pub fn quick_paste_note_check(&mut self, v: &QuickPasteView, n: &QuickPasteNote, abbr: &str) -> Result<Option<String>> {
        if abbr.contains('?') {
            return fail("Question mark not allowed in abbreviation.  Use the question mark later when trying to insert a quick note.");
        }
        if abbr.contains('*') {
            return fail("Asterisk character not allowed in abbreviation.  Use the asterisk later when trying to insert a quick note.");
        }
        if abbr.is_empty() {
            return Ok(None);
        }
        // QuickPasteNotes.AbbrAlreadyInUse reads the saved notes and categories (the cache).
        let saved = self.db.select::<QuickPasteNote>("ORDER BY ItemOrder", ())?;
        let dups: Vec<i64> = saved.iter().filter(|x| x.abbreviation == abbr && x.quick_paste_note_num != n.quick_paste_note_num).map(|x| x.quick_paste_cat_num).collect();
        if dups.is_empty() {
            return Ok(None);
        }
        let cats = self.db.select::<QuickPasteCat>("ORDER BY ItemOrder", ())?;
        let names: Vec<String> = cats.iter().filter(|c| dups.contains(&c.quick_paste_cat_num)).map(|c| c.description.clone()).collect();
        let _ = v;
        Ok(Some(format!("The abbreviation '{abbr}' is in use in the categories:\r\n{}\r\nDo you wish to continue?", names.join(", "))))
    }

    /// Save: both lists synced.
    pub fn quick_paste_save(&mut self, v: &mut QuickPasteView) -> Result<()> {
        v.has_changes |= sync(&mut self.db, &v.cats, &v.cats_old, |c: &QuickPasteCat| c.quick_paste_cat_num)?;
        v.has_changes |= sync(&mut self.db, &v.notes, &v.notes_old, |n: &QuickPasteNote| n.quick_paste_note_num)?;
        v.cats_old = v.cats.clone();
        v.notes_old = v.notes.clone();
        Ok(())
    }

    /// Closing (after Save or Cancel): item orders put back to positions and saved if they changed; the audit entry and
    /// signal when anything changed.
    pub fn quick_paste_close(&mut self, v: &mut QuickPasteView) -> Result<()> {
        let notes_old = v.notes.clone();
        let cats_old = v.cats.clone();
        let mut fixed = false;
        for (i, n) in v.notes.iter_mut().enumerate() {
            if n.item_order != i as i32 {
                n.item_order = i as i32;
                fixed = true;
            }
        }
        for (i, c) in v.cats.iter_mut().enumerate() {
            if c.item_order != i as i32 {
                c.item_order = i as i32;
                fixed = true;
            }
        }
        if fixed {
            v.has_changes |= sync(&mut self.db, &v.cats, &cats_old, |c: &QuickPasteCat| c.quick_paste_cat_num)?;
            v.has_changes |= sync(&mut self.db, &v.notes, &notes_old, |n: &QuickPasteNote| n.quick_paste_note_num)?;
        }
        if v.has_changes {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::AutoNoteQuickNoteEdit, 0, "Quick Paste Notes/Cats Changed", 0)?;
            let mut sig = Signalod { i_type: InvalidType::QuickPaste, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }
}

/// QuickPasteNotes.Substitute over the categories and notes as read (each in item order).
pub fn quick_paste_substitute_in(all: &[QuickPasteCat], notes: &[QuickPasteNote], text: &str, qp_type: i32) -> String {
    let t = qp_type.to_string();
    let mut cats: Vec<&QuickPasteCat> = all.iter().filter(|c| !c.default_for_types.is_empty() && c.default_for_types.split(',').any(|x| x.trim() == t)).collect();
    if cats.is_empty() {
        match all.first() {
            Some(c) => cats.push(c),
            None => return text.to_string(),
        }
    }
    cats.sort_by_key(|c| c.item_order);
    let mut out = text.to_string();
    for c in cats {
        for n in notes.iter().filter(|n| n.quick_paste_cat_num == c.quick_paste_cat_num) {
            if n.abbreviation.is_empty() {
                continue;
            }
            out = replace_abbr(&out, &format!("?{}", n.abbreviation), &n.note);
        }
    }
    out
}

/// Regex.Replace with (?<!\S)\?abbr(?!\S): every occurrence not touching a non-whitespace character on either side.
fn replace_abbr(text: &str, pat: &str, note: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    let b = text;
    while i < b.len() {
        if b[i..].starts_with(pat) {
            let before_ok = b[..i].chars().next_back().map_or(true, |c| c.is_whitespace());
            let end = i + pat.len();
            let after_ok = b[end..].chars().next().map_or(true, |c| c.is_whitespace());
            if before_ok && after_ok {
                out.push_str(note);
                i = end;
                continue;
            }
        }
        let ch = b[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod qp_tests {
    #[test]
    fn abbr_alone_only() {
        assert_eq!(super::replace_abbr("a ?hi b", "?hi", "HELLO"), "a HELLO b");
        assert_eq!(super::replace_abbr("?hi", "?hi", "X"), "X");
        assert_eq!(super::replace_abbr("x?hi ?hix ?hi\n", "?hi", "X"), "x?hi ?hix X\n");
        assert_eq!(super::replace_abbr("?hi ?hi", "?hi", "X"), "X X");
    }
}
