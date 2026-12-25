//! The main window's message buttons (the light signal grid: SigButDefs lit by unacknowledged SigMessages) and the two
//! messaging setup windows (message elements: FormMessagingSetup / FormSigElementDefEdit; buttons:
//! FormMessagingButSetup / FormSigButDefEdit).
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDateTime;

/// Color.White.ToArgb().
pub const WHITE: i32 = -1;
/// FormMessagingButSetup's _maxNumButtonsInList.
pub const MAX_BUTTONS: usize = 40;

/// One button of the light grid (SignalButtonState).
#[derive(Clone, Debug)]
pub struct LightButton {
    pub def: Option<SigButDef>,
    pub text: String,
    /// ARGB, as Color.ToArgb().
    pub color: i32,
    pub active: Option<SigMessage>,
}

/// The light grid: the computer's button definitions and the buttons drawn from them.
#[derive(Clone, Debug, Default)]
pub struct LightGrid {
    pub defs: Vec<SigButDef>,
    pub buttons: Vec<LightButton>,
}

/// SigButDefs.CompareButtonsByIndex: by index, then computer-specific buttons ahead of the defaults (y compared to x).
fn cmp_buttons(x: &SigButDef, y: &SigButDef) -> std::cmp::Ordering {
    if x.button_index != y.button_index {
        return x.button_index.cmp(&y.button_index);
    }
    // String.CompareTo (culture): case-insensitive first, then case.
    let (a, b) = (&y.computer_name, &x.computer_name);
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

/// SigButDefs.GetByIndex: the first button with the index (computer-specific ones sort first).
pub fn by_index(index: i32, defs: &[SigButDef]) -> Option<SigButDef> {
    defs.iter().find(|d| d.button_index == index).cloned()
}

/// SigElementDefs.GetDefsForSigMessage / GetElementsForButDef: the user, extra and message elements, in that order.
fn elements_of(all: &[SigElementDef], nums: [i64; 3]) -> Vec<SigElementDef> {
    let mut out = vec![];
    for n in nums {
        out.extend(all.iter().filter(|d| d.sig_element_def_num == n).cloned());
    }
    out
}

impl Session {
    /// The sigelementdef cache (ORDER BY ItemOrder).
    pub fn sig_element_defs(&mut self) -> Result<Vec<SigElementDef>> {
        Ok(self.db.select::<SigElementDef>("ORDER BY ItemOrder", ())?)
    }

    /// SigButDefs.GetByComputer: the defaults and the computer's own buttons, sorted by CompareButtonsByIndex.
    pub fn sig_but_defs_by_computer(&mut self, computer: &str) -> Result<Vec<SigButDef>> {
        let all = self.db.select::<SigButDef>("ORDER BY ButtonIndex", ())?;
        let up = computer.to_uppercase();
        let mut list: Vec<SigButDef> = all.into_iter().filter(|d| d.computer_name.is_empty() || d.computer_name.to_uppercase() == up).collect();
        crate::dotnet_sort::sort_by(&mut list, cmp_buttons);
        Ok(list)
    }

    /// FillSignalButtons(): the buttons set from the definitions (keeping lights already showing on the same
    /// definition), then the unacknowledged messages processed (SigMessages.RefreshCurrentButState).
    pub fn light_grid_load(&mut self, computer: &str, old: Option<&LightGrid>) -> Result<LightGrid> {
        let defs = self.sig_but_defs_by_computer(computer)?;
        let mut buttons = vec![];
        if let Some(last) = defs.last() {
            for i in 0..=last.button_index.max(-1) {
                let def = by_index(i, &defs);
                let text = def.as_ref().map(|d| d.button_text.clone()).unwrap_or_default();
                let mut b = LightButton { def: def.clone(), text, color: WHITE, active: None };
                if let (Some(old), Some(d)) = (old, &def) {
                    if let Some(o) = old.buttons.iter().find(|o| o.def.as_ref().is_some_and(|od| od.sig_but_def_num == d.sig_but_def_num)) {
                        b.active = o.active.clone();
                    }
                }
                buttons.push(b);
            }
        }
        let mut grid = LightGrid { defs, buttons };
        let mut msgs = self.db.select::<SigMessage>("WHERE AckDateTime < '1880-01-01' ORDER BY MessageDateTime", ())?;
        crate::dotnet_sort::sort_by(&mut msgs, |a, b| sig_when(a).cmp(&sig_when(b)));
        self.light_grid_apply(&mut grid, &msgs)?;
        Ok(grid)
    }

    /// FillSignalButtons(list): acks turn their light off; other messages light the row and color their elements give.
    pub fn light_grid_apply(&mut self, grid: &mut LightGrid, msgs: &[SigMessage]) -> Result<()> {
        let elements = self.sig_element_defs()?;
        for m in msgs {
            if chrono::Datelike::year(&m.ack_date_time) > 1880 {
                // LightSignalGrid.ProcessAck
                if let Some(b) = grid.buttons.iter_mut().find(|b| b.active.as_ref().is_some_and(|a| a.sig_message_num == m.sig_message_num)) {
                    b.color = WHITE;
                    b.active = None;
                }
                continue;
            }
            let mut row = 0u8;
            let mut color = WHITE;
            for e in elements_of(&elements, [m.sig_element_def_num_user, m.sig_element_def_num_extra, m.sig_element_def_num_msg]) {
                if e.light_row != 0 {
                    row = e.light_row;
                }
                if e.light_color != WHITE {
                    color = e.light_color;
                }
            }
            if row != 0 && color != WHITE {
                if let Some(b) = grid.buttons.get_mut(row as usize - 1) {
                    b.color = color;
                    b.active = Some(m.clone());
                }
            }
        }
        Ok(())
    }

    /// The SigMessages these signal keys point at (SigMessages.GetSigMessages), for light_grid_apply.
    pub fn sig_messages_by_num(&mut self, nums: &[i64]) -> Result<Vec<SigMessage>> {
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        Ok(self.db.select::<SigMessage>(&format!("WHERE SigMessageNum IN ({list})"), ())?)
    }

    /// lightSignalGrid1_ButtonClick: a lit button acks every message lighting its row (sent up to `last_refreshed`, the
    /// last time this computer read signals); an unlit one sends its message and tells the other computers.
    pub fn light_click(&mut self, grid: &mut LightGrid, index: usize, last_refreshed: NaiveDateTime) -> Result<()> {
        let Some(b) = grid.buttons.get(index).cloned() else { return Ok(()) };
        if let Some(active) = b.active {
            self.sig_ack_button(index as i64 + 1, last_refreshed)?;
            let mut acked = active;
            acked.ack_date_time = chrono::Local::now().naive_local();
            self.light_grid_apply(grid, &[acked])?;
            return Ok(());
        }
        let Some(def) = b.def else { return Ok(()) };
        if def.sig_element_def_num_user == 0 && def.sig_element_def_num_extra == 0 && def.sig_element_def_num_msg == 0 {
            return Ok(());
        }
        let mut m = SigMessage { sig_element_def_num_user: def.sig_element_def_num_user, sig_element_def_num_extra: def.sig_element_def_num_extra, sig_element_def_num_msg: def.sig_element_def_num_msg, ..Default::default() };
        if let Some(u) = self.db.select_one::<SigElementDef>(def.sig_element_def_num_user)? {
            m.to_user = u.sig_text;
        }
        self.db.insert(&mut m)?;
        let saved = self.db.select_one::<SigMessage>(m.sig_message_num)?.unwrap_or(m.clone());
        self.light_grid_apply(grid, &[saved])?;
        let mut sig = Signalod { i_type: InvalidType::SigMessages, f_key: m.sig_message_num, f_key_type: "SigMessage".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// SigMessages.AckButton: the unacknowledged messages whose user, extra or message element lights this row.
    fn sig_ack_button(&mut self, row: i64, before: NaiveDateTime) -> Result<()> {
        let rows = self.db.rows(
            "SELECT DISTINCT sigmessage.SigMessageNum FROM sigmessage INNER JOIN sigelementdef ON (sigmessage.SigElementDefNumUser=sigelementdef.SigElementDefNum OR sigmessage.SigElementDefNumExtra=sigelementdef.SigElementDefNum OR sigmessage.SigElementDefNumMsg=sigelementdef.SigElementDefNum) WHERE sigmessage.AckDateTime < '1880-01-01' AND MessageDateTime <= ? AND sigelementdef.LightRow=?",
            (before.format("%Y-%m-%d %H:%M:%S").to_string(), row),
        )?;
        if rows.is_empty() {
            return Ok(());
        }
        let nums: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("UPDATE sigmessage SET AckDateTime = NOW() WHERE SigMessageNum IN ({list})"), ())?;
        for n in nums {
            let mut sig = Signalod { i_type: InvalidType::SigMessages, f_key: n, f_key_type: "SigMessage".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    // ---- Setup > Messaging (message elements) ----

    /// SigElementDefs.GetSubList for one type, in the cache's order.
    pub fn sig_element_sub_list(&mut self, t: SignalElementType) -> Result<Vec<SigElementDef>> {
        Ok(self.sig_element_defs()?.into_iter().filter(|d| d.sig_element_type == t).collect())
    }

    /// FormSigElementDefEdit's Save, plus FormMessagingSetup's ItemOrder for a new one (the count of its type's list
    /// before it was added). Returns the saved definition.
    pub fn sig_element_save(&mut self, def: &SigElementDef, is_new: bool, light_row: &str, text: &str) -> Result<SigElementDef> {
        let row: u8 = if light_row.trim().is_empty() {
            0
        } else {
            match light_row.trim().parse::<i64>() {
                Ok(v) if (0..=255).contains(&v) => v as u8,
                _ => return fail("Please fix data entry errors first."),
            }
        };
        if text.is_empty() {
            return fail("Please enter a text description first.");
        }
        let mut n = def.clone();
        n.sig_text = text.into();
        n.light_row = row;
        if is_new {
            let count = self.sig_element_sub_list(n.sig_element_type)?.len() as i32;
            self.db.insert(&mut n)?;
            let old = n.clone();
            n.item_order = count;
            self.db.update(&n, &old)?;
        } else if let Some(old) = self.db.select_one::<SigElementDef>(n.sig_element_def_num)? {
            self.db.update(&n, &old)?;
        }
        Ok(n)
    }

    pub fn sig_element_delete(&mut self, def: &SigElementDef) -> Result<()> {
        self.db.execute("DELETE FROM sigelementdef WHERE SigElementDefNum = ?", (def.sig_element_def_num,))?;
        Ok(())
    }

    /// SigElementDefs.MoveUp / MoveDown on the type's list.
    pub fn sig_element_move(&mut self, list: &[SigElementDef], selected: usize, up: bool) -> Result<()> {
        if up {
            if selected == 0 || selected >= list.len() {
                return Ok(());
            }
            let order = list[selected].item_order;
            self.sig_element_set_order(&list[selected - 1], order)?;
            self.sig_element_set_order(&list[selected], order - 1)?;
        } else {
            if selected + 1 >= list.len() {
                return Ok(());
            }
            let order = list[selected].item_order;
            self.sig_element_set_order(&list[selected + 1], order)?;
            self.sig_element_set_order(&list[selected], order + 1)?;
        }
        Ok(())
    }

    fn sig_element_set_order(&mut self, d: &SigElementDef, order: i32) -> Result<()> {
        if let Some(old) = self.db.select_one::<SigElementDef>(d.sig_element_def_num)? {
            let mut n = old.clone();
            n.item_order = order;
            self.db.update(&n, &old)?;
        }
        Ok(())
    }

    /// Closing either messaging setup window: DataValid.SetInvalid(SigMessages), then the Setup entry "Messaging".
    pub fn messaging_setup_closed(&mut self) -> Result<()> {
        self.sig_messages_invalid()?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Messaging", 0)
    }

    /// DataValid.SetInvalid(InvalidType.SigMessages).
    pub fn sig_messages_invalid(&mut self) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::SigMessages, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    // ---- Setup > Messaging Buttons ----

    /// FormMessagingButSetup's computer list: "All", then the computers (cache ORDER BY CompName).
    pub fn messaging_computers(&mut self) -> Result<Vec<String>> {
        Ok(self.db.select::<Computer>("ORDER BY CompName", ())?.into_iter().map(|c| c.comp_name).collect())
    }

    /// FormMessagingButSetup.FillList: the 40 rows of the buttons list.
    pub fn messaging_button_rows(&mut self, defs: &[SigButDef], all_selected: bool) -> Result<Vec<String>> {
        let elements = self.sig_element_defs()?;
        let mut out = vec![];
        for i in 0..MAX_BUTTONS as i32 {
            let Some(d) = by_index(i, defs) else {
                out.push(format!("-{}-", i + 1));
                continue;
            };
            let mut text = d.button_text.clone();
            let els = elements_of(&elements, [d.sig_element_def_num_user, d.sig_element_def_num_extra, d.sig_element_def_num_msg]);
            if !els.is_empty() {
                text += &format!(" ({})", els.iter().map(|e| e.sig_text.as_str()).collect::<Vec<_>>().join(","));
            }
            if d.computer_name.is_empty() && !all_selected {
                text += " (all)";
            }
            out.push(text);
        }
        Ok(out)
    }

    /// SigButDefs.UpdateButtonIndexIfChanged: changed indexes written; true when any were.
    pub fn sig_but_update_indexes(&mut self, defs: &[SigButDef]) -> Result<bool> {
        let mut changed = false;
        for old in self.db.select::<SigButDef>("ORDER BY ButtonIndex", ())? {
            for d in defs {
                if d.sig_but_def_num == old.sig_but_def_num && d.button_index != old.button_index {
                    changed = true;
                    self.db.update(d, &old)?;
                }
            }
        }
        Ok(changed)
    }

    /// FormSigButDefEdit's Save (then its FormClosing signal).
    #[allow(clippy::too_many_arguments)]
    pub fn sig_but_save(&mut self, def: &SigButDef, is_new: bool, text: &str, synch: &str, user: i64, extra: i64, msg: i64) -> Result<()> {
        let synch = synch.trim();
        let icon: u8 = if synch.is_empty() {
            0
        } else {
            match synch.parse::<i64>() {
                Ok(v) if (0..=9).contains(&v) => v as u8,
                _ => return fail("Please fix data entry errors first."),
            }
        };
        if text.is_empty() {
            return fail("Please enter a text description first.");
        }
        let mut n = def.clone();
        n.button_text = text.into();
        n.synch_icon = icon;
        n.sig_element_def_num_user = user;
        n.sig_element_def_num_extra = extra;
        n.sig_element_def_num_msg = msg;
        if is_new {
            self.db.insert(&mut n)?;
        } else if let Some(old) = self.db.select_one::<SigButDef>(n.sig_but_def_num)? {
            self.db.update(&n, &old)?;
        }
        self.sig_messages_invalid()
    }

    /// FormSigButDefEdit's Delete (then its FormClosing signal).
    pub fn sig_but_delete(&mut self, def: &SigButDef) -> Result<()> {
        self.db.execute("DELETE FROM sigbutdef WHERE SigButDefNum = ?", (def.sig_but_def_num,))?;
        self.sig_messages_invalid()
    }
}

/// SigMessage.CompareTo's date: the ack time when acknowledged, else the message time.
fn sig_when(m: &SigMessage) -> NaiveDateTime {
    if chrono::Datelike::year(&m.ack_date_time) < 1880 {
        m.message_date_time
    } else {
        m.ack_date_time
    }
}

/// SigButDefs.MoveUp: the selected button up one, swapping with the button there when it may (a default moving, or a
/// computer's own button there). Returns the list re-sorted.
pub fn sig_but_move_up(selected: &SigButDef, defs: &[SigButDef]) -> Vec<SigButDef> {
    let mut list = defs.to_vec();
    if selected.button_index == 0 {
        return list;
    }
    sig_but_move(&mut list, selected, -1);
    list
}

/// SigButDefs.MoveDown.
pub fn sig_but_move_down(selected: &SigButDef, defs: &[SigButDef]) -> Vec<SigButDef> {
    let mut list = defs.to_vec();
    sig_but_move(&mut list, selected, 1);
    list
}

fn sig_but_move(list: &mut Vec<SigButDef>, selected: &SigButDef, step: i32) {
    let mut occupied = None;
    let mut sel = None;
    for (i, d) in list.iter().enumerate() {
        if d.sig_but_def_num != selected.sig_but_def_num && d.button_index == selected.button_index + step && (!d.computer_name.is_empty() || selected.computer_name.is_empty()) {
            occupied = Some(i);
        }
        if d.sig_but_def_num == selected.sig_but_def_num {
            sel = Some(i);
        }
    }
    if let Some(o) = occupied {
        list[o].button_index -= step;
    }
    if let Some(s) = sel {
        list[s].button_index += step;
    }
    crate::dotnet_sort::sort_by(list, cmp_buttons);
}
