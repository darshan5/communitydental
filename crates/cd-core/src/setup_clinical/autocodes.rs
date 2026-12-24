//! Setup > Auto Codes (FormAutoCode, FormAutoCodeEdit, FormAutoItemEdit): the list, the auto code window with its
//! items and 24.3's checks on closing, and the item window with its conditions.
use crate::{fail, Result, Session};
use cd_model::*;

/// AutoCondition names, in enum order.
pub const AUTO_CONDITIONS: [&str; 18] = [
    "Anterior",
    "Posterior",
    "Premolar",
    "Molar",
    "One_Surf",
    "Two_Surf",
    "Three_Surf",
    "Four_Surf",
    "Five_Surf",
    "First",
    "EachAdditional",
    "Maxillary",
    "Mandibular",
    "Primary",
    "Permanent",
    "Pontic",
    "Retainer",
    "AgeOver18",
];

fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod {
        i_type: t,
        f_key_type: "Undefined".into(),
        ..Default::default()
    };
    s.db.insert(&mut sig)?;
    Ok(())
}

/// The Auto Codes list.
#[derive(Clone, Debug, Default)]
pub struct AutoCodeList {
    pub codes: Vec<AutoCode>,
    pub changed: bool,
}

impl AutoCodeList {
    /// Description, "(hidden)" after hidden ones.
    pub fn rows(&self) -> Vec<String> {
        self.codes
            .iter()
            .map(|c| {
                if c.is_hidden {
                    format!("{}(hidden)", c.description)
                } else {
                    c.description.clone()
                }
            })
            .collect()
    }
}

/// The auto code window.
#[derive(Clone, Debug, Default)]
pub struct AutoCodeEdit {
    pub code: AutoCode,
    pub is_new: bool,
    pub description: String,
    pub hidden: bool,
    pub less_intrusive: bool,
    pub items: Vec<AutoCodeItem>,
    conds: Vec<AutoCodeCond>,
}

/// The item window.
#[derive(Clone, Debug, Default)]
pub struct AutoItemEdit {
    pub item: AutoCodeItem,
    pub is_new: bool,
    pub code: String,
    pub conds: Vec<bool>,
}

impl Session {
    fn proc_code_text(&mut self, code_num: i64) -> Result<String> {
        if code_num == 0 {
            return Ok(String::new());
        }
        Ok(self
            .db
            .select_one::<ProcedureCode>(code_num)?
            .map(|c| c.proc_code)
            .unwrap_or_default())
    }

    fn proc_code_num(&mut self, text: &str) -> Result<i64> {
        Ok(self
            .db
            .select::<ProcedureCode>("WHERE ProcCode = ?", (text,))?
            .into_iter()
            .find(|c| c.proc_code == text)
            .map_or(0, |c| c.code_num))
    }

    /// Setup > Auto Codes.
    pub fn autocodes_open(&mut self) -> Result<AutoCodeList> {
        Ok(AutoCodeList {
            codes: self.db.select::<AutoCode>("", ())?,
            changed: false,
        })
    }

    pub fn autocodes_refill(&mut self, v: &mut AutoCodeList) -> Result<()> {
        v.codes = self.db.select::<AutoCode>("", ())?;
        Ok(())
    }

    /// AutoCodes.Delete: refused while procedure buttons use it; its items and their conditions go with it.
    pub fn autocode_delete_num(&mut self, num: i64) -> Result<()> {
        let buttons = self.db.select::<ProcButton>("ORDER BY ItemOrder", ())?;
        let items = self.db.select::<ProcButtonItem>("ORDER BY ItemOrder", ())?;
        let mut in_use = String::new();
        for b in &buttons {
            if items
                .iter()
                .any(|i| i.proc_button_num == b.proc_button_num && i.auto_code_num == num)
            {
                if !in_use.is_empty() {
                    in_use += "; ";
                }
                in_use += &b.description;
            }
        }
        if !in_use.is_empty() {
            return fail(format!("Not allowed to delete autocode because it is in use.  Procedure buttons using this autocode include {in_use}"));
        }
        for it in self
            .db
            .select::<AutoCodeItem>("", ())?
            .into_iter()
            .filter(|i| i.auto_code_num == num)
        {
            self.db.execute(
                "DELETE FROM autocodecond WHERE AutoCodeItemNum = ?",
                (it.auto_code_item_num,),
            )?;
            self.db.execute(
                "DELETE FROM autocodeitem WHERE AutoCodeItemNum = ?",
                (it.auto_code_item_num,),
            )?;
        }
        self.db
            .execute("DELETE FROM autocode WHERE AutoCodeNum = ?", (num,))?;
        Ok(())
    }

    /// Delete in the list.
    pub fn autocodes_delete(&mut self, v: &mut AutoCodeList, i: Option<usize>) -> Result<()> {
        let Some(c) = i.and_then(|i| v.codes.get(i)).cloned() else {
            return fail("You must first select a row");
        };
        self.autocode_delete_num(c.auto_code_num)?;
        v.changed = true;
        self.autocodes_refill(v)
    }

    /// Closing the list: the AutoCodes signal when something changed.
    pub fn autocodes_close(&mut self, v: &AutoCodeList) -> Result<()> {
        if v.changed {
            signal(self, InvalidType::AutoCodes)?;
        }
        Ok(())
    }

    /// Add (the auto code is saved at once, removed again on Cancel) or double-click.
    pub fn autocode_open(&mut self, num: Option<i64>) -> Result<AutoCodeEdit> {
        let (code, is_new) = match num {
            Some(n) => (
                self.db
                    .select_one::<AutoCode>(n)?
                    .ok_or_else(|| crate::Error("The auto code was deleted.".into()))?,
                false,
            ),
            None => {
                let mut c = AutoCode::default();
                self.db.insert(&mut c)?;
                (c, true)
            }
        };
        let mut e = AutoCodeEdit {
            description: if is_new {
                String::new()
            } else {
                code.description.clone()
            },
            hidden: !is_new && code.is_hidden,
            less_intrusive: !is_new && code.less_intrusive,
            code,
            is_new,
            ..Default::default()
        };
        self.autocode_fill(&mut e)?;
        Ok(e)
    }

    fn autocode_fill(&mut self, e: &mut AutoCodeEdit) -> Result<()> {
        e.conds = self.db.select::<AutoCodeCond>("ORDER BY Cond", ())?;
        // 24.3's cache keeps the server's order (no ORDER BY), so this does too.
        let num = e.code.auto_code_num;
        e.items = self.db.select::<AutoCodeItem>("", ())?.into_iter().filter(|i| i.auto_code_num == num).collect();
        Ok(())
    }

    /// The grid: Code, Description, Conditions.
    pub fn autocode_rows(&mut self, e: &AutoCodeEdit) -> Result<Vec<Vec<String>>> {
        let mut out = vec![];
        for it in &e.items {
            let pc = self
                .db
                .select_one::<ProcedureCode>(it.code_num)?
                .unwrap_or_default();
            let conds: Vec<&str> = e
                .conds
                .iter()
                .filter(|c| c.auto_code_item_num == it.auto_code_item_num)
                .map(|c| {
                    AUTO_CONDITIONS
                        .get(c.cond.0 as usize)
                        .copied()
                        .unwrap_or("")
                })
                .collect();
            out.push(vec![pc.proc_code, pc.descript, conds.join(", ")]);
        }
        Ok(out)
    }

    /// Delete an item (with its conditions).
    pub fn autocode_item_delete(&mut self, e: &mut AutoCodeEdit, i: Option<usize>) -> Result<()> {
        let Some(it) = i.and_then(|i| e.items.get(i)).cloned() else {
            return fail("Please select an item first.");
        };
        self.db.execute(
            "DELETE FROM autocodecond WHERE AutoCodeItemNum = ?",
            (it.auto_code_item_num,),
        )?;
        self.db.execute(
            "DELETE FROM autocodeitem WHERE AutoCodeItemNum = ?",
            (it.auto_code_item_num,),
        )?;
        self.autocode_fill(e)
    }

    /// Save: the description and at least one item.
    pub fn autocode_save(&mut self, e: &mut AutoCodeEdit) -> Result<()> {
        if e.description.is_empty() {
            return fail("The Description cannot be blank");
        }
        if e.items.is_empty() {
            return fail("Must have at least one item in the list.");
        }
        let old = e.code.clone();
        e.code.description = e.description.clone();
        e.code.is_hidden = e.hidden;
        e.code.less_intrusive = e.less_intrusive;
        self.db.update(&e.code, &old)?;
        Ok(())
    }

    /// FormAutoCodeEdit_FormClosing. `saved` is true after Save. Cancel deletes a new code (or one left with no
    /// items); otherwise 24.3's checks of the items' conditions must pass, else the window stays open with the message.
    pub fn autocode_closing(&mut self, e: &mut AutoCodeEdit, saved: bool) -> Result<()> {
        if !saved {
            if e.is_new {
                return self.autocode_delete_num(e.code.auto_code_num);
            }
            if e.items.is_empty() {
                let _ = self.autocode_delete_num(e.code.auto_code_num);
                return Ok(());
            }
        }
        self.autocode_fill(e)?;
        let lists: Vec<Vec<i64>> = e
            .items
            .iter()
            .map(|it| {
                e.conds
                    .iter()
                    .filter(|c| c.auto_code_item_num == it.auto_code_item_num)
                    .map(|c| c.cond.0)
                    .collect()
            })
            .collect();
        if lists.is_empty() {
            return Ok(());
        }
        if lists.iter().skip(1).any(|l| l.len() != lists[0].len()) {
            return fail("All AutoCode items must have the same number of conditions.");
        }
        if lists[0].is_empty() {
            return Ok(());
        }
        for i in 1..lists.len() {
            for j in 0..i {
                let matches = (0..lists[i].len())
                    .filter(|&k| lists[i][k] == lists[j][k])
                    .count();
                if matches == lists[i].len() {
                    return fail("Cannot have two AutoCode Items with duplicate conditions.");
                }
            }
        }
        let (
            mut ant,
            mut ant_post,
            mut ant_pre_mol,
            mut num_surf,
            mut first_each,
            mut max_mand,
            mut pri_perm,
            mut pont_ret,
        ) = (false, false, false, false, false, false, false, false);
        for l in &lists {
            for &c in l {
                match c {
                    0 => ant = true,
                    1 => ant_post = true,
                    2 | 3 => ant_pre_mol = true,
                    4..=8 => num_surf = true,
                    9 | 10 => first_each = true,
                    11 | 12 => max_mand = true,
                    13 | 14 => pri_perm = true,
                    15 | 16 => pont_ret = true,
                    _ => {}
                }
            }
        }
        if ant_post && ant_pre_mol {
            return fail("Cannot have both Posterior and Premolar/Molar categories.");
        }
        if ant && !ant_post && !ant_pre_mol {
            return fail("Anterior condition is present without any corresponding posterior or premolar/molar condition.");
        }
        let n = [
            ant_post,
            ant_pre_mol,
            num_surf,
            first_each,
            max_mand,
            pri_perm,
            pont_ret,
        ]
        .iter()
        .filter(|x| **x)
        .count();
        let per = lists[0].len();
        if n != per {
            return fail(format!("When using {per} condition(s), you must use conditions from {per} logical categories. You are using conditions from {n} logical categories."));
        }
        let mut req = 1;
        if ant_post {
            req *= 2;
        }
        if ant_pre_mol {
            req *= if pri_perm { 5 } else { 3 };
        } else if pri_perm {
            req *= 2;
        }
        if num_surf {
            req *= 5;
        }
        if first_each {
            req *= 2;
        }
        if max_mand {
            req *= 2;
        }
        if pont_ret {
            req *= 2;
        }
        if lists.len() != req {
            return fail(format!("For the condition categories you are using, you should have {req} entries in your list. You have {}.", lists.len()));
        }
        Ok(())
    }

    /// Add or double-click an item.
    pub fn autoitem_open(&mut self, e: &AutoCodeEdit, i: Option<usize>) -> Result<AutoItemEdit> {
        let (item, is_new) = match i {
            Some(i) => (e.items[i].clone(), false),
            None => (
                AutoCodeItem {
                    auto_code_num: e.code.auto_code_num,
                    ..Default::default()
                },
                true,
            ),
        };
        let conds = self.db.select::<AutoCodeCond>(
            "WHERE AutoCodeItemNum = ? ORDER BY Cond",
            (item.auto_code_item_num,),
        )?;
        let mut sel = vec![false; AUTO_CONDITIONS.len()];
        if !is_new {
            for c in conds {
                if let Some(x) = sel.get_mut(c.cond.0 as usize) {
                    *x = true;
                }
            }
        }
        let code = if is_new {
            String::new()
        } else {
            self.proc_code_text(item.code_num)?
        };
        Ok(AutoItemEdit {
            item,
            is_new,
            code,
            conds: sel,
        })
    }

    /// Change, with the code picked (None when the picker was cancelled): refused when another auto code uses
    /// it; an item left behind by a deleted auto code is removed.
    pub fn autoitem_change(&mut self, it: &mut AutoItemEdit, picked: Option<i64>) -> Result<()> {
        let Some(num) = picked else {
            it.code = self.proc_code_text(it.item.code_num)?;
            return Ok(());
        };
        let other = self
            .db
            .select::<AutoCodeItem>("", ())?
            .into_iter()
            .find(|i| i.code_num == num);
        if let Some(o) = other.filter(|o| o.auto_code_num != it.item.auto_code_num) {
            if self.db.select_one::<AutoCode>(o.auto_code_num)?.is_some() {
                it.code = self.proc_code_text(it.item.code_num)?;
                return fail("That procedure code is already in use in a different Auto Code.  Not allowed to use it here.");
            }
            self.db.execute(
                "DELETE FROM autocodeitem WHERE AutoCodeItemNum = ?",
                (o.auto_code_item_num,),
            )?;
        }
        it.code = self.proc_code_text(num)?;
        Ok(())
    }

    /// Save the item and its conditions.
    pub fn autoitem_save(&mut self, e: &mut AutoCodeEdit, it: &mut AutoItemEdit) -> Result<()> {
        if it.code.is_empty() {
            let conds = self.db.select::<AutoCodeCond>(
                "WHERE AutoCodeItemNum = ? ORDER BY Cond",
                (it.item.auto_code_item_num,),
            )?;
            it.conds = vec![false; AUTO_CONDITIONS.len()];
            for c in conds {
                if let Some(x) = it.conds.get_mut(c.cond.0 as usize) {
                    *x = true;
                }
            }
            return fail("Code cannot be left blank.");
        }
        it.item.code_num = self.proc_code_num(&it.code)?;
        if it.is_new {
            self.db.insert(&mut it.item)?;
        } else {
            let old = self
                .db
                .select_one::<AutoCodeItem>(it.item.auto_code_item_num)?
                .unwrap_or_default();
            self.db.update(&it.item, &old)?;
        }
        self.db.execute(
            "DELETE FROM autocodecond WHERE AutoCodeItemNum = ?",
            (it.item.auto_code_item_num,),
        )?;
        for (i, on) in it.conds.iter().enumerate() {
            if *on {
                let mut c = AutoCodeCond {
                    auto_code_item_num: it.item.auto_code_item_num,
                    cond: AutoCondition(i as i64),
                    ..Default::default()
                };
                self.db.insert(&mut c)?;
            }
        }
        it.is_new = false;
        self.autocode_fill(e)
    }
}
