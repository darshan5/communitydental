//! Setup > Appointments > Appointment Types (FormApptTypes / FormApptTypeEdit): the list kept in memory and synced on
//! close with the two prompt preferences, the type window (name, color, hidden, time pattern, procedures, required
//! procedures, blockout types), Delete with 24.3's in-use checks.
use crate::{fail, security_log, Result, Session};
use cd_model::*;

#[derive(Clone, Debug, Default)]
pub struct ApptTypesSetup {
    pub types: Vec<AppointmentType>,
    pub old: Vec<AppointmentType>,
    pub prompt: bool,
    pub warn: bool,
    pub changed: bool,
}

/// AppointmentTypes.SortItemOrder: item order, then key.
fn sort(list: &mut [AppointmentType]) {
    crate::dotnet_sort::sort_by(list, |a, b| a.item_order.cmp(&b.item_order).then(a.appointment_type_num.cmp(&b.appointment_type_num)));
}

impl ApptTypesSetup {
    /// Name, Color (the cell's back color), Hidden.
    pub fn rows(&self) -> Vec<(Vec<String>, i32)> {
        self.types.iter().map(|t| (vec![t.appointment_type_name.clone(), String::new(), if t.is_hidden { "X".into() } else { String::new() }], t.appointment_type_color)).collect()
    }

    /// Up (true) / Down: the item orders of the two rows nudged, the list sorted again. Returns the new selection.
    pub fn move_row(&mut self, i: Option<usize>, up: bool) -> Result<usize> {
        let Some(i) = i else { return fail("Please select an item in the grid first.") };
        if up {
            if i == 0 {
                return Ok(0);
            }
            self.types[i - 1].item_order += 1;
            self.types[i].item_order -= 1;
        } else {
            if i + 1 == self.types.len() {
                return Ok(i);
            }
            self.types[i + 1].item_order -= 1;
            self.types[i].item_order += 1;
        }
        self.changed = true;
        sort(&mut self.types);
        Ok(if up { i - 1 } else { i + 1 })
    }
}

/// The type window.
#[derive(Clone, Debug, Default)]
pub struct ApptTypeEdit {
    pub t: AppointmentType,
    pub is_new: bool,
    /// The row it came from (None for Add).
    pub index: Option<usize>,
    pub color: i32,
    /// The time pattern in the current increment ('X' and '/').
    pub time: String,
    pub increment: i64,
    pub codes: Vec<String>,
    pub required: Vec<String>,
    /// 0 none, 1 at least one, 2 all.
    pub needed: i64,
    pub blockouts: Vec<(Def, bool)>,
}

impl ApptTypeEdit {
    /// The minutes shown under the pattern.
    pub fn time_text(&self) -> String {
        if self.time.is_empty() {
            "Use procedure time pattern".into()
        } else {
            (self.time.len() as i64 * self.increment).to_string()
        }
    }

    pub fn toggle_cell(&mut self, row: usize) {
        if row < self.time.len() {
            let c = if self.time.as_bytes()[row] == b'/' { "X" } else { "/" };
            self.time.replace_range(row..row + 1, c);
        }
    }
}

fn from5(p: &str, inc: i64) -> String {
    let step = match inc {
        10 => 2,
        15 => 3,
        _ => 1,
    };
    p.chars().step_by(step).collect()
}

fn to5(p: &str, inc: i64) -> String {
    let n = match inc {
        10 => 2,
        15 => 3,
        _ => 1,
    };
    let s: String = p.chars().flat_map(|c| std::iter::repeat_n(c, n)).collect();
    if s.is_empty() {
        "/".into()
    } else {
        s
    }
}

impl Session {
    pub fn appt_types_open(&mut self) -> Result<ApptTypesSetup> {
        self.require(EnumPermType::Setup)?;
        let mut types = self.db.select::<AppointmentType>("ORDER BY ItemOrder", ())?;
        sort(&mut types);
        let old = types.clone();
        Ok(ApptTypesSetup {
            types,
            old,
            prompt: self.db.pref("AppointmentTypeShowPrompt")?.as_deref() == Some("1"),
            warn: self.db.pref("AppointmentTypeShowWarning")?.as_deref() == Some("1"),
            changed: false,
        })
    }

    /// Add (None) or double-click.
    pub fn appt_type_open(&mut self, v: &ApptTypesSetup, index: Option<usize>) -> Result<ApptTypeEdit> {
        let (t, is_new) = match index {
            Some(i) => (v.types[i].clone(), false),
            None => (AppointmentType { item_order: v.types.len() as i32, appointment_type_color: 0, ..Default::default() }, true),
        };
        let increment: i64 = self.db.pref("AppointmentTimeIncrement")?.and_then(|s| s.trim().parse().ok()).unwrap_or(10);
        let picked: Vec<i64> = t.blockout_types.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().parse().unwrap_or(0)).collect();
        let blockouts = self
            .db
            .select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::BlockoutTypes.0,))?
            .into_iter()
            .filter(|d| !d.item_value.contains("NS"))
            .map(|d| {
                let on = picked.contains(&d.def_num);
                (d, on)
            })
            .collect();
        let split = |s: &str| -> Vec<String> { if s.is_empty() { vec![] } else { s.split(',').map(|x| x.to_string()).collect() } };
        Ok(ApptTypeEdit {
            color: t.appointment_type_color,
            time: from5(&t.pattern, increment),
            increment,
            codes: split(&t.code_str),
            required: split(&t.code_str_required),
            needed: t.required_proc_codes_needed.0,
            blockouts,
            index,
            is_new,
            t,
        })
    }

    /// Codes typed to add (24.3 picks them in the procedure code list): only codes that exist.
    pub fn appt_type_add_codes(&mut self, e: &mut ApptTypeEdit, text: &str, required: bool) -> Result<()> {
        for c in text.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()) {
            if self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (c.to_string(),))?.is_empty() {
                return fail(format!("{c} is not a valid procedure code."));
            }
            if required {
                e.required.push(c.to_string());
            } else {
                e.codes.push(c.to_string());
            }
        }
        if required && e.needed == 0 && !e.required.is_empty() {
            e.needed = 2;
        }
        Ok(())
    }

    /// Delete: refused when in use, else the question is asked by the caller and [`Session::appt_type_remove`] follows.
    pub fn appt_type_delete_check(&mut self, e: &ApptTypeEdit) -> Result<()> {
        if e.is_new || e.t.appointment_type_num == 0 {
            return Ok(());
        }
        if self.db.rows("SELECT COUNT(*) FROM appointment WHERE AppointmentTypeNum = ?", (e.t.appointment_type_num,))?[0][0].as_i64() > 0 {
            return fail("Not allowed to delete appointment types that are in use on an appointment.");
        }
        if self.db.rows("SELECT COUNT(*) FROM deflink WHERE LinkType = ? AND FKey = ?", (DefLinkType::AppointmentType.0, e.t.appointment_type_num))?[0][0].as_i64() > 0 {
            return fail("Not allowed to delete appointment types that are in use by Web Sched New Pat Appt Types definitions.");
        }
        Ok(())
    }

    /// After "Delete Appointment Type?": the row leaves the list (deleted on close).
    pub fn appt_type_remove(v: &mut ApptTypesSetup, e: &ApptTypeEdit) {
        if let Some(i) = e.index {
            v.types.remove(i);
            v.changed = true;
        }
    }

    /// Whether Save asks "update all future appointments of this type to the new color?".
    pub fn appt_type_asks_color(e: &ApptTypeEdit) -> bool {
        e.color != e.t.appointment_type_color && e.t.appointment_type_num != 0 && !e.is_new
    }

    /// Save (with the answer to the color question): the type back into the list.
    pub fn appt_type_save(&mut self, v: &mut ApptTypesSetup, e: &mut ApptTypeEdit, recolor: bool) -> Result<()> {
        let t = &mut e.t;
        if t.appointment_type_color != e.color {
            t.appointment_type_color = e.color;
            if recolor && t.appointment_type_num != 0 && !e.is_new {
                let today = self.today().format("%Y-%m-%d").to_string();
                for a in self.db.select::<Appointment>(&format!("WHERE AptDateTime >= '{today}' AND AppointmentTypeNum = ?"), (t.appointment_type_num,))? {
                    let mut n = a.clone();
                    n.color_override = t.appointment_type_color;
                    self.db.update(&n, &a)?;
                }
            }
        }
        t.code_str = e.codes.join(",");
        t.code_str_required = e.required.join(",");
        t.required_proc_codes_needed = EnumRequiredProcCodesNeeded(if e.required.is_empty() { 0 } else { e.needed });
        t.blockout_types = e.blockouts.iter().filter(|b| b.1).map(|b| b.0.def_num.to_string()).collect::<Vec<_>>().join(",");
        t.pattern = if e.time.is_empty() { String::new() } else { to5(&e.time, e.increment) };
        match e.index {
            Some(i) => v.types[i] = t.clone(),
            None => v.types.push(t.clone()),
        }
        v.changed = true;
        sort(&mut v.types);
        Ok(())
    }

    /// FormApptTypes_FormClosing when anything changed: the two preferences, item orders by position, the sync,
    /// the edit entries for blockout types and codes, the signals.
    pub fn appt_types_close(&mut self, v: &mut ApptTypesSetup) -> Result<()> {
        if !v.changed {
            return Ok(());
        }
        for (name, on) in [("AppointmentTypeShowPrompt", v.prompt), ("AppointmentTypeShowWarning", v.warn)] {
            self.db.execute(&format!("UPDATE preference SET ValueString='{}' WHERE PrefName=?", if on { 1 } else { 0 }), (name,))?;
        }
        for (i, t) in v.types.iter_mut().enumerate() {
            t.item_order = i as i32;
        }
        // Crud Sync: inserts, updates of changed columns, deletes.
        let mut order: Vec<usize> = (0..v.types.len()).collect();
        crate::dotnet_sort::sort_by(&mut order, |a, b| v.types[*a].appointment_type_num.cmp(&v.types[*b].appointment_type_num));
        for &i in &order {
            if v.types[i].appointment_type_num == 0 {
                let mut t = v.types[i].clone();
                self.db.insert(&mut t)?;
                v.types[i] = t;
            }
        }
        for &i in &order {
            let t = &v.types[i];
            if let Some(o) = v.old.iter().find(|o| o.appointment_type_num == t.appointment_type_num) {
                if o != t {
                    self.db.update(t, o)?;
                }
            }
        }
        for o in &v.old {
            if !v.types.iter().any(|t| t.appointment_type_num == o.appointment_type_num) {
                self.db.execute("DELETE FROM appointmenttype WHERE AppointmentTypeNum = ?", (o.appointment_type_num,))?;
            }
        }
        let user = self.user.clone();
        for o in &v.old {
            let Some(t) = v.types.iter().find(|t| t.appointment_type_num == o.appointment_type_num) else { continue };
            let mut s = String::new();
            if t.blockout_types != o.blockout_types {
                s += &format!("BlockoutTypes changed from '{}' to '{}'\r\n", o.blockout_types, t.blockout_types);
            }
            if t.code_str != o.code_str {
                s += &format!("CodeStr changed from '{}' to '{}'\r\n", o.code_str, t.code_str);
            }
            if t.code_str_required != o.code_str_required {
                s += &format!("CodeStrRequired changed from '{}' to '{}'\r\n", o.code_str_required, t.code_str_required);
            }
            if !s.is_empty() {
                let text = format!("Appointment Type \"{}\" edited.\r\n{}", t.appointment_type_name, s.trim());
                security_log::write(&mut self.db, &user, EnumPermType::AppointmentTypeEdit, 0, &text, 0)?;
            }
        }
        for it in [InvalidType::AppointmentTypes, InvalidType::Prefs] {
            let mut sig = Signalod { i_type: it, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        v.old = v.types.clone();
        v.changed = false;
        Ok(())
    }
}
