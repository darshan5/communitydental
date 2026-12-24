//! Setup > Procedure Buttons (FormProcButtons / FormProcButtonEdit): categories, the buttons of one category with
//! up/down, and the button window with its codes and auto codes. Quick Buttons are listed read only here.
use crate::{fail, Result, Session};
use cd_model::*;

/// The Procedure Buttons window.
#[derive(Clone, Debug, Default)]
pub struct ProcButtonsWin {
    /// "Quick Buttons" first, then the visible ProcButtonCats.
    pub categories: Vec<String>,
    cat_defs: Vec<Def>,
    /// Selected category row (0 = Quick Buttons).
    pub cat_index: usize,
    pub buttons: Vec<ProcButton>,
    pub quick: Vec<ProcButtonQuick>,
    pub changed: bool,
}

impl ProcButtonsWin {
    pub fn cat_selected(&self) -> i64 {
        if self.cat_index == 0 {
            0
        } else {
            self.cat_defs
                .get(self.cat_index - 1)
                .map_or(0, |d| d.def_num)
        }
    }
}

/// The button window.
#[derive(Clone, Debug, Default)]
pub struct ProcButtonEdit {
    pub button: ProcButton,
    pub is_new: bool,
    pub description: String,
    pub categories: Vec<String>,
    cat_defs: Vec<Def>,
    pub cat_index: usize,
    pub multi_visit: bool,
    /// The image as base64 PNG ("" for none).
    pub image: String,
    /// Procedure codes, in order.
    pub codes: Vec<String>,
    /// Non-hidden auto codes, with which are picked.
    pub auto_codes: Vec<AutoCode>,
    pub auto_sel: Vec<bool>,
}

impl Session {
    /// A COUNT(*) query with one number parameter.
    fn pb_count(&mut self, sql: &str, p: i64) -> Result<i64> {
        Ok(self
            .db
            .rows(sql, (p,))?
            .first()
            .map_or(0, |r| r[0].as_i64()))
    }

    fn proc_button_cats(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>(
            "WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder",
            (DefCat::ProcButtonCats.0,),
        )?)
    }

    /// Setup > Procedure Buttons.
    pub fn procbuttons_open(&mut self) -> Result<ProcButtonsWin> {
        let mut w = ProcButtonsWin::default();
        let mut q = self
            .db
            .select::<ProcButtonQuick>("ORDER BY ProcButtonQuickNum", ())?;
        q.sort_by_key(|b| (b.y_pos, b.item_order));
        w.quick = q;
        self.procbuttons_fill_categories(&mut w)?;
        self.procbuttons_fill(&mut w)?;
        Ok(w)
    }

    /// FillCategories: keeps the selected category when it is still there, else Quick Buttons.
    pub fn procbuttons_fill_categories(&mut self, w: &mut ProcButtonsWin) -> Result<()> {
        let sel = w.cat_selected();
        w.cat_defs = self.proc_button_cats()?;
        w.categories = std::iter::once("Quick Buttons".to_string())
            .chain(w.cat_defs.iter().map(|d| d.item_name.clone()))
            .collect();
        w.cat_index = w
            .cat_defs
            .iter()
            .position(|d| d.def_num == sel && sel != 0)
            .map_or(0, |i| i + 1);
        Ok(())
    }

    /// FillButtons: the category's buttons, with ItemOrder renumbered from 0 where it differs.
    pub fn procbuttons_fill(&mut self, w: &mut ProcButtonsWin) -> Result<()> {
        let cat = w.cat_selected();
        w.buttons.clear();
        if cat == 0 {
            return Ok(());
        }
        let mut list: Vec<ProcButton> = self
            .db
            .select::<ProcButton>("ORDER BY ItemOrder", ())?
            .into_iter()
            .filter(|b| b.category == cat)
            .collect();
        for (i, b) in list.iter_mut().enumerate() {
            if b.item_order != i as i32 {
                let old = b.clone();
                b.item_order = i as i32;
                self.db.update(b, &old)?;
            }
        }
        w.buttons = list;
        Ok(())
    }

    pub fn procbuttons_select_cat(&mut self, w: &mut ProcButtonsWin, i: usize) -> Result<()> {
        w.cat_index = i.min(w.cat_defs.len());
        self.procbuttons_fill(w)
    }

    /// Up / Down: swaps ItemOrder with the neighbor. Returns the new selected row.
    pub fn procbuttons_move(
        &mut self,
        w: &mut ProcButtonsWin,
        sel: Option<usize>,
        up: bool,
    ) -> Result<Option<usize>> {
        let Some(i) = sel else { return Ok(None) };
        if (up && i == 0) || (!up && i + 1 >= w.buttons.len()) {
            return Ok(sel);
        }
        let j = if up { i - 1 } else { i + 1 };
        let (mut a, mut b) = (w.buttons[i].clone(), w.buttons[j].clone());
        let (oa, ob) = (a.clone(), b.clone());
        if up {
            a.item_order -= 1;
            b.item_order += 1;
        } else {
            a.item_order += 1;
            b.item_order -= 1;
        }
        let selected = a.item_order.max(0) as usize;
        self.db.update(&a, &oa)?;
        self.db.update(&b, &ob)?;
        self.procbuttons_fill(w)?;
        w.changed = true;
        Ok(Some(selected))
    }

    /// Delete: the button and its items.
    pub fn procbuttons_delete(&mut self, w: &mut ProcButtonsWin, sel: Option<usize>) -> Result<()> {
        let Some(b) = sel.and_then(|i| w.buttons.get(i)).cloned() else {
            return fail("Please select an item first.");
        };
        self.db.execute(
            "DELETE FROM procbuttonitem WHERE ProcButtonNum = ?",
            (b.proc_button_num,),
        )?;
        self.db.execute(
            "DELETE FROM procbutton WHERE ProcButtonNum = ?",
            (b.proc_button_num,),
        )?;
        w.changed = true;
        self.procbuttons_fill(w)
    }

    /// Closing: the ProcButtons signal when something changed.
    pub fn procbuttons_close(&mut self, w: &ProcButtonsWin) -> Result<()> {
        if w.changed {
            let mut sig = Signalod {
                i_type: InvalidType::ProcButtons,
                f_key_type: "Undefined".into(),
                ..Default::default()
            };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// Add (sel None, in the selected category) or double-click a button.
    pub fn procbutton_open(
        &mut self,
        w: &ProcButtonsWin,
        sel: Option<usize>,
    ) -> Result<ProcButtonEdit> {
        let (button, is_new) = match sel {
            Some(i) => (w.buttons[i].clone(), false),
            None => (
                ProcButton {
                    category: w.cat_selected(),
                    item_order: w.buttons.len() as i32,
                    ..Default::default()
                },
                true,
            ),
        };
        let cat_defs = self.proc_button_cats()?;
        let cat_index = cat_defs
            .iter()
            .position(|d| d.def_num == button.category)
            .unwrap_or(0);
        let items: Vec<ProcButtonItem> = self
            .db
            .select::<ProcButtonItem>("ORDER BY ItemOrder", ())?
            .into_iter()
            .filter(|i| i.proc_button_num == button.proc_button_num)
            .collect();
        let mut codes = vec![];
        for it in items.iter().filter(|i| i.code_num > 0) {
            codes.push(
                self.db
                    .select_one::<ProcedureCode>(it.code_num)?
                    .map(|c| c.proc_code)
                    .unwrap_or_default(),
            );
        }
        let autos: Vec<i64> = items
            .iter()
            .filter(|i| i.auto_code_num > 0)
            .map(|i| i.auto_code_num)
            .collect();
        let auto_codes: Vec<AutoCode> = self
            .db
            .select::<AutoCode>("", ())?
            .into_iter()
            .filter(|a| !a.is_hidden)
            .collect();
        let auto_sel = auto_codes
            .iter()
            .map(|a| autos.contains(&a.auto_code_num))
            .collect();
        Ok(ProcButtonEdit {
            description: button.description.clone(),
            categories: cat_defs.iter().map(|d| d.item_name.clone()).collect(),
            cat_defs,
            cat_index,
            multi_visit: button.is_multi_visit,
            image: button.button_image.clone(),
            codes,
            auto_codes,
            auto_sel,
            button,
            is_new,
        })
    }

    /// Add a code (from the procedure code picker).
    pub fn procbutton_add_code(&mut self, e: &mut ProcButtonEdit, code_num: i64) -> Result<()> {
        e.codes.push(
            self.db
                .select_one::<ProcedureCode>(code_num)?
                .map(|c| c.proc_code)
                .unwrap_or_default(),
        );
        Ok(())
    }

    /// Save, with 24.3's checks; the items are rewritten.
    pub fn procbutton_save(
        &mut self,
        w: &mut ProcButtonsWin,
        e: &mut ProcButtonEdit,
    ) -> Result<()> {
        if e.description.is_empty() {
            return fail("You must type in a description.");
        }
        if e.codes.is_empty() && !e.auto_sel.iter().any(|x| *x) {
            return fail("You must pick at least one Auto Code or Procedure Code.");
        }
        let picked: Vec<AutoCode> = e
            .auto_codes
            .iter()
            .zip(&e.auto_sel)
            .filter(|(_, s)| **s)
            .map(|(a, _)| a.clone())
            .collect();
        for a in &picked {
            if self.pb_count(
                "SELECT COUNT(*) FROM autocodeitem WHERE AutoCodeNum = ?",
                a.auto_code_num,
            )? == 0
            {
                return fail(format!(
                    "The following AutoCode has no associated Procedure Codes: \r\n{}\r\nAutoCode must be setup correctly before it can be used with a Quick Proc Button.",
                    a.description
                ));
            }
        }
        let Some(cat) = e.cat_defs.get(e.cat_index).map(|d| d.def_num) else {
            return fail("There are no procedure button categories.");
        };
        let old = e.button.clone();
        e.button.description = e.description.clone();
        if e.button.category != cat {
            e.button.item_order =
                self.pb_count("SELECT COUNT(*) FROM procbutton WHERE Category = ?", cat)? as i32;
        }
        e.button.category = cat;
        e.button.button_image = e.image.clone();
        e.button.is_multi_visit = e.multi_visit;
        if e.is_new {
            e.button.item_order =
                self.pb_count("SELECT COUNT(*) FROM procbutton WHERE ProcButtonNum > ?", 0)? as i32;
            self.db.insert(&mut e.button)?;
        } else {
            self.db.update(&e.button, &old)?;
        }
        self.db.execute(
            "DELETE FROM procbuttonitem WHERE ProcButtonNum = ?",
            (e.button.proc_button_num,),
        )?;
        for (i, code) in e.codes.iter().enumerate() {
            let num = self
                .db
                .select::<ProcedureCode>("WHERE ProcCode = ?", (code.as_str(),))?
                .into_iter()
                .find(|c| &c.proc_code == code)
                .map_or(0, |c| c.code_num);
            let mut it = ProcButtonItem {
                proc_button_num: e.button.proc_button_num,
                code_num: num,
                item_order: i as i64 + 1,
                ..Default::default()
            };
            self.db.insert(&mut it)?;
        }
        for (i, a) in picked.iter().enumerate() {
            let mut it = ProcButtonItem {
                proc_button_num: e.button.proc_button_num,
                auto_code_num: a.auto_code_num,
                item_order: i as i64 + 1,
                ..Default::default()
            };
            self.db.insert(&mut it)?;
        }
        e.is_new = false;
        w.changed = true;
        self.procbuttons_fill(w)
    }

    /// Double-click a button with no save: the list is refilled and marked changed, as 24.3 does.
    pub fn procbutton_closed(&mut self, w: &mut ProcButtonsWin) -> Result<()> {
        w.changed = true;
        self.procbuttons_fill(w)
    }
}

/// The stored button image (base64 PNG) as bytes.
pub fn button_image_bytes(image: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    if image.is_empty() {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(image.trim()).ok()
}

/// PNG bytes stored as the button image.
pub fn button_image_text(png: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(png)
}
