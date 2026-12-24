//! Setup > Auto Notes (FormAutoNotes / FormAutoNoteEdit / FormAutoNoteControlEdit): the tree of notes by category
//! with moving by drag, the note window with its prompts, and the prompt window. Each user's expanded categories
//! are kept in userodpref as 24.3 does.
use crate::{fail, Result, Session};
use cd_model::*;

/// Prompt types, in the window's order.
pub const AUTO_NOTE_CONTROL_TYPES: [&str; 3] = ["Text", "OneResponse", "MultiResponse"];

fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod {
        i_type: t,
        f_key_type: "Undefined".into(),
        ..Default::default()
    };
    s.db.insert(&mut sig)?;
    Ok(())
}

/// Signalods.SetInvalid(UserOdPrefs): the user goes in FKey.
fn user_pref_signal(s: &mut Session) -> Result<()> {
    let mut sig = Signalod { i_type: InvalidType::UserOdPrefs, f_key: s.user.user_num, f_key_type: "UserOd".into(), ..Default::default() };
    s.db.insert(&mut sig)?;
    Ok(())
}

/// A tree row.
#[derive(Clone, Debug, PartialEq)]
pub enum NoteNode {
    Cat(Def, Vec<NoteNode>),
    Note(AutoNote),
}

impl NoteNode {
    pub fn name(&self) -> &str {
        match self {
            NoteNode::Cat(d, _) => &d.item_name,
            NoteNode::Note(n) => &n.auto_note_name,
        }
    }
}

/// What a tree row refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKey {
    Cat(i64),
    Note(i64),
}

/// The Auto Notes window.
#[derive(Clone, Debug, Default)]
pub struct AutoNotesWin {
    pub tree: Vec<NoteNode>,
    /// Expanded categories.
    pub expanded: Vec<i64>,
    pref: Option<UserOdPref>,
}

/// The note window.
#[derive(Clone, Debug, Default)]
pub struct AutoNoteEdit {
    pub note: AutoNote,
    pub is_new: bool,
    pub name: String,
    pub text: String,
    pub prompts: Vec<AutoNoteControl>,
    /// Without AutoNoteQuickNoteEdit the window is read only.
    pub can_edit: bool,
}

/// The prompt window.
#[derive(Clone, Debug, Default)]
pub struct AutoNoteControlEdit {
    pub control: AutoNoteControl,
    pub is_new: bool,
    pub descript: String,
    pub label: String,
    /// Index into AUTO_NOTE_CONTROL_TYPES, None when the stored type is none of them.
    pub type_index: Option<usize>,
    pub options: String,
}

impl AutoNoteControlEdit {
    /// The label over the options box.
    pub fn options_label(&self) -> &'static str {
        match self.type_index {
            Some(0) => "Default text",
            Some(_) => "Possible responses (one line per item)",
            None => "Possible responses (one line per item)",
        }
    }
}

fn build(cat: &Def, defs: &[Def], notes: &[AutoNote]) -> NoteNode {
    let n = cat.def_num.to_string();
    let mut kids: Vec<NoteNode> = defs
        .iter()
        .filter(|d| d.item_value == n)
        .map(|d| build(d, defs, notes))
        .collect();
    kids.extend(
        notes
            .iter()
            .filter(|x| x.category == cat.def_num)
            .map(|x| NoteNode::Note(x.clone())),
    );
    NoteNode::Cat(cat.clone(), kids)
}

fn find<'a>(
    nodes: &'a [NoteNode],
    key: NoteKey,
    parent: Option<&'a Def>,
) -> Option<(&'a NoteNode, Option<&'a Def>)> {
    for n in nodes {
        match n {
            NoteNode::Cat(d, kids) => {
                if key == NoteKey::Cat(d.def_num) {
                    return Some((n, parent));
                }
                if let Some(x) = find(kids, key, Some(d)) {
                    return Some(x);
                }
            }
            NoteNode::Note(a) => {
                if key == NoteKey::Note(a.auto_note_num) {
                    return Some((n, parent));
                }
            }
        }
    }
    None
}

/// Whether `inner` sits under (or is) category `outer`.
fn is_within(nodes: &[NoteNode], outer: i64, inner: i64) -> bool {
    let Some((NoteNode::Cat(_, kids), _)) = find(nodes, NoteKey::Cat(outer), None) else {
        return false;
    };
    outer == inner || find(kids, NoteKey::Cat(inner), None).is_some()
}

impl Session {
    /// Setup > Auto Notes.
    pub fn autonotes_open(&mut self) -> Result<AutoNotesWin> {
        let pref = self
            .db
            .select::<UserOdPref>(
                "WHERE UserNum = ? AND FkeyType = ? ORDER BY UserOdPrefNum",
                (self.user.user_num, UserOdFkeyType::AutoNoteExpandedCats.0),
            )?
            .into_iter()
            .next();
        let expanded = pref.as_ref().map_or(vec![], |p| {
            p.value_string
                .split(',')
                .filter(|x| !x.is_empty() && *x != "0")
                .map(|x| x.trim().parse().unwrap_or(0))
                .collect()
        });
        let mut w = AutoNotesWin {
            expanded,
            pref,
            ..Default::default()
        };
        self.autonotes_fill(&mut w)?;
        Ok(w)
    }

    /// AutoNoteL.FillListTree: top categories (blank ItemValue) with their subcategories and notes, then notes with no category.
    pub fn autonotes_fill(&mut self, w: &mut AutoNotesWin) -> Result<()> {
        let defs = self.db.select::<Def>(
            "WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder",
            (DefCat::AutoNoteCats.0,),
        )?;
        let notes = self.db.select::<AutoNote>("ORDER BY AutoNoteName", ())?;
        let mut tree: Vec<NoteNode> = defs
            .iter()
            .filter(|d| d.item_value.is_empty())
            .map(|d| build(d, &defs, &notes))
            .collect();
        tree.extend(
            notes
                .iter()
                .filter(|n| n.category == 0)
                .map(|n| NoteNode::Note(n.clone())),
        );
        w.tree = tree;
        Ok(())
    }

    /// The category Add puts a new note in: the selected category, or the selected note's.
    pub fn autonotes_add_category(&self, w: &AutoNotesWin, sel: Option<NoteKey>) -> i64 {
        match sel.and_then(|k| find(&w.tree, k, None)) {
            Some((NoteNode::Cat(d, _), _)) => d.def_num,
            Some((NoteNode::Note(n), _)) => n.category,
            None => 0,
        }
    }

    /// Dropping `src` on `dest` (None = empty space, the root). Returns the question to ask, or None when the
    /// drop does nothing.
    pub fn autonotes_drop_question(
        &mut self,
        w: &AutoNotesWin,
        src: NoteKey,
        dest: Option<NoteKey>,
    ) -> Result<Option<String>> {
        let Some((node, parent)) = find(&w.tree, src, None) else {
            return Ok(None);
        };
        let what = if matches!(node, NoteNode::Note(_)) {
            "Auto Note"
        } else {
            "category"
        };
        if let NoteKey::Cat(_) = src {
            self.require(EnumPermType::DefEdit)?;
        }
        let dest_cat = match dest.and_then(|d| find(&w.tree, d, None)) {
            None => {
                if parent.is_none() {
                    return Ok(None);
                }
                return Ok(Some(format!("Move the selected {what} to the root level?")));
            }
            Some((NoteNode::Cat(d, _), _)) => Some(d.def_num),
            Some((NoteNode::Note(_), p)) => p.map(|d| d.def_num),
        };
        // IsValidDestination
        if parent.map(|p| p.def_num) == dest_cat {
            return Ok(None);
        }
        if let (NoteKey::Cat(s), Some(d)) = (src, dest_cat) {
            if is_within(&w.tree, s, d) {
                return Ok(None);
            }
        }
        Ok(Some(format!(
            "Move the selected {what}{}?",
            if dest_cat.is_none() {
                " to the root level"
            } else {
                ""
            }
        )))
    }

    /// The drop, after Yes.
    pub fn autonotes_drop(
        &mut self,
        w: &mut AutoNotesWin,
        src: NoteKey,
        dest: Option<NoteKey>,
    ) -> Result<()> {
        let dest_cat = match dest.and_then(|d| find(&w.tree, d, None)) {
            Some((NoteNode::Cat(d, _), _)) => d.def_num,
            Some((NoteNode::Note(_), p)) => p.map_or(0, |d| d.def_num),
            None => 0,
        };
        match find(&w.tree, src, None).map(|x| x.0.clone()) {
            Some(NoteNode::Cat(d, _)) => {
                let mut n = d.clone();
                n.item_value = if dest_cat == 0 {
                    String::new()
                } else {
                    dest_cat.to_string()
                };
                self.db.update(&n, &d)?;
                signal(self, InvalidType::Defs)?;
            }
            Some(NoteNode::Note(a)) => {
                let mut n = a.clone();
                n.category = dest_cat;
                self.db.update(&n, &a)?;
                signal(self, InvalidType::AutoNotes)?;
            }
            None => {}
        }
        self.autonotes_fill(w)
    }

    /// Closing: the expanded categories are saved to the user's pref (inserted the first time).
    pub fn autonotes_close(&mut self, w: &AutoNotesWin) -> Result<()> {
        let mut all = vec![];
        fn cats(nodes: &[NoteNode], out: &mut Vec<i64>) {
            for n in nodes {
                if let NoteNode::Cat(d, kids) = n {
                    out.push(d.def_num);
                    cats(kids, out);
                }
            }
        }
        cats(&w.tree, &mut all);
        let value = all
            .iter()
            .filter(|n| w.expanded.contains(n) && **n > 0)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        match &w.pref {
            None => {
                let mut p = UserOdPref {
                    user_num: self.user.user_num,
                    fkey_type: UserOdFkeyType::AutoNoteExpandedCats,
                    value_string: value,
                    ..Default::default()
                };
                self.db.insert(&mut p)?;
                user_pref_signal(self)?;
            }
            Some(old) => {
                let mut p = old.clone();
                p.value_string = value;
                if self.db.update(&p, old)? {
                    user_pref_signal(self)?;
                }
            }
        }
        Ok(())
    }

    /// Add (needs AutoNoteQuickNoteEdit) or double-click a note.
    pub fn autonote_open(
        &mut self,
        w: &AutoNotesWin,
        key: Option<NoteKey>,
        category: i64,
    ) -> Result<AutoNoteEdit> {
        let (note, is_new) = match key.and_then(|k| find(&w.tree, k, None)) {
            Some((NoteNode::Note(n), _)) => (n.clone(), false),
            _ => {
                self.require(EnumPermType::AutoNoteQuickNoteEdit)?;
                (
                    AutoNote {
                        category,
                        ..Default::default()
                    },
                    true,
                )
            }
        };
        let can_edit = self.has_permission(EnumPermType::AutoNoteQuickNoteEdit)?;
        let mut e = AutoNoteEdit {
            name: note.auto_note_name.clone(),
            text: note.main_text.clone(),
            note,
            is_new,
            can_edit,
            prompts: vec![],
        };
        self.autonote_fill(&mut e)?;
        Ok(e)
    }

    pub fn autonote_fill(&mut self, e: &mut AutoNoteEdit) -> Result<()> {
        e.prompts = self.db.select::<AutoNoteControl>("ORDER BY Descript", ())?;
        Ok(())
    }

    /// Insert: the selected prompt's tag at `cursor` (a char index), or at the end. Returns the new cursor.
    pub fn autonote_insert_prompt(
        e: &mut AutoNoteEdit,
        sel: Option<usize>,
        cursor: usize,
    ) -> Result<usize> {
        let Some(p) = sel.and_then(|i| e.prompts.get(i)) else {
            return fail("Please select a prompt first.");
        };
        let tag = format!("[Prompt:\"{}\"]", p.descript);
        let len = e.text.chars().count();
        if (cursor as i64) < len as i64 - 1 {
            let at: usize = e
                .text
                .char_indices()
                .nth(cursor)
                .map_or(e.text.len(), |(i, _)| i);
            e.text.insert_str(at, &tag);
        } else {
            e.text.push_str(&tag);
        }
        Ok(cursor + p.descript.chars().count() + 11)
    }

    /// Sheet field defs that use the note (asked about before Delete).
    pub fn autonote_sheet_fields(&mut self, e: &AutoNoteEdit) -> Result<Vec<SheetFieldDef>> {
        let needle = format!("AutoNoteNum:{}", e.note.auto_note_num);
        Ok(self
            .db
            .select::<SheetFieldDef>(
                "WHERE FieldType = ? ORDER BY SheetFieldDefNum",
                (SheetFieldType::InputField.0,),
            )?
            .into_iter()
            .filter(|f| f.field_value.contains(&needle))
            .collect())
    }

    /// The question Delete asks.
    pub fn autonote_delete_question(&mut self, e: &AutoNoteEdit) -> Result<&'static str> {
        Ok(if self.autonote_sheet_fields(e)?.is_empty() {
            "Delete this autonote?"
        } else {
            "There are sheet field definitions associated with this autonote. Delete this autonote and the associated fields?"
        })
    }

    /// Delete, after OK: the sheet fields that use it go too. Returns true when the tree should refill (false for a new note).
    pub fn autonote_delete(&mut self, e: &AutoNoteEdit) -> Result<bool> {
        for f in self.autonote_sheet_fields(e)? {
            self.db.execute(
                "DELETE FROM sheetfielddef WHERE SheetFieldDefNum = ?",
                (f.sheet_field_def_num,),
            )?;
        }
        if e.is_new {
            return Ok(false);
        }
        self.db.execute(
            "DELETE FROM autonote WHERE AutoNoteNum = ?",
            (e.note.auto_note_num,),
        )?;
        signal(self, InvalidType::AutoNotes)?;
        Ok(true)
    }

    pub fn autonote_save(&mut self, e: &mut AutoNoteEdit) -> Result<()> {
        let old = e.note.clone();
        e.note.auto_note_name = e.name.clone();
        e.note.main_text = e.text.clone();
        if e.is_new {
            self.db.insert(&mut e.note)?;
            e.is_new = false;
        } else {
            self.db.update(&e.note, &old)?;
        }
        signal(self, InvalidType::AutoNotes)
    }

    /// All notes, for the response picker.
    pub fn autonotes_all(&mut self) -> Result<Vec<AutoNote>> {
        Ok(self.db.select::<AutoNote>("ORDER BY AutoNoteName", ())?)
    }

    /// Add (a new Text prompt) or double-click a prompt.
    pub fn autonote_control_open(
        &mut self,
        e: &AutoNoteEdit,
        sel: Option<usize>,
    ) -> AutoNoteControlEdit {
        let (control, is_new) = match sel.and_then(|i| e.prompts.get(i)) {
            Some(c) => (c.clone(), false),
            None => (
                AutoNoteControl {
                    control_type: "Text".into(),
                    ..Default::default()
                },
                true,
            ),
        };
        AutoNoteControlEdit {
            descript: control.descript.clone(),
            label: control.control_label.clone(),
            type_index: AUTO_NOTE_CONTROL_TYPES
                .iter()
                .position(|t| *t == control.control_type),
            options: control.control_options.clone(),
            control,
            is_new,
        }
    }

    pub fn autonote_control_save(&mut self, c: &mut AutoNoteControlEdit) -> Result<()> {
        let Some(t) = c.type_index.filter(|_| !c.descript.is_empty()) else {
            return fail("Please make sure that the Description and Type are not blank");
        };
        if !c
            .descript
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == ' ')
        {
            return fail(
                "The description can only contain letters, numbers, underscore, and space.",
            );
        }
        let old = c.control.clone();
        c.control.descript = c.descript.clone();
        c.control.control_label = c.label.clone();
        c.control.control_type = AUTO_NOTE_CONTROL_TYPES[t].into();
        c.control.control_options = c.options.clone();
        if c.is_new {
            self.db.insert(&mut c.control)?;
            c.is_new = false;
        } else {
            self.db.update(&c.control, &old)?;
        }
        Ok(())
    }

    /// Delete, after "Completely delete this prompt?" (a new prompt just closes).
    pub fn autonote_control_delete(&mut self, c: &AutoNoteControlEdit) -> Result<()> {
        if !c.is_new {
            self.db.execute(
                "DELETE FROM autonotecontrol WHERE AutoNoteControlNum = ?",
                (c.control.auto_note_control_num,),
            )?;
        }
        Ok(())
    }
}

/// Up / Down in the prompt window's options: swaps the line holding `cursor` (a char index) with its neighbor.
/// Returns the new text and the selected line's (start, length) in chars.
pub fn move_option_line(text: &str, cursor: usize, up: bool) -> Option<(String, usize, usize)> {
    if text.is_empty() {
        return None;
    }
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut sum = 0;
    let mut row = 0;
    for (l, line) in lines.iter().enumerate() {
        if l > 0 {
            sum += lines[l - 1].chars().count() + 2;
        }
        if cursor < sum + line.chars().count() {
            row = l;
            break;
        }
    }
    let mut out: Vec<&str> = lines.clone();
    let new_row = if up {
        if row == 0 {
            0
        } else {
            out.swap(row, row - 1);
            row - 1
        }
    } else if row == lines.len() - 1 {
        row
    } else {
        out.swap(row, row + 1);
        row + 1
    };
    let changed = new_row != row;
    let text = if changed {
        out.join("\r\n")
    } else {
        text.to_string()
    };
    let start: usize = out
        .iter()
        .take(new_row)
        .map(|l| l.chars().count() + 2)
        .sum();
    Some((text, start, out[new_row].chars().count()))
}

/// FormAutoNoteResponsePicker's OK then the prompt window's insert: "text : {note}" at `cursor` (a char index), or
/// on its own line at the end.
pub fn insert_note_response(options: &mut String, cursor: usize, response: &str, note: Option<&AutoNote>) -> Result<()> {
    if response.is_empty() {
        return fail("Please enter a response text.");
    }
    let Some(note) = note else { return fail("Please select an AutoNote.") };
    let text = format!("{response} : {{{}}}", note.auto_note_name);
    if (cursor as i64) < options.chars().count() as i64 - 1 {
        let at = options.char_indices().nth(cursor).map_or(options.len(), |(i, _)| i);
        options.insert_str(at, &text);
    } else {
        options.push_str(&text);
        options.push_str("\r\n");
    }
    Ok(())
}
