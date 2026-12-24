//! The patient's recalls (FormRecallsPat: the list after a synch, Set Perio / Set Prophy, Add, the duplicate check
//! on closing) and the Edit Recall window (FormRecallEdit: type for a new one, previous and due dates, disabled,
//! disabled until a date or balance, interval, time pattern, status, ASAP, note, Save, Delete).
use crate::format::{parse_short_date, short_date_raw};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::Datelike;

/// Interval.ToString: 1y3m1w1d.
pub fn interval_text(packed: i32) -> String {
    let b = packed as u32;
    let (d, w, m, y) = (b & 255, b >> 8 & 255, b >> 16 & 255, b >> 24 & 255);
    let mut s = String::new();
    for (n, u) in [(y, "y"), (m, "m"), (w, "w"), (d, "d")] {
        if n > 0 {
            s += &format!("{n}{u}");
        }
    }
    s
}

pub fn interval_pack(days: i32, weeks: i32, months: i32, years: i32) -> i32 {
    ((years as u32 & 255) << 24 | (months as u32 & 255) << 16 | (weeks as u32 & 255) << 8 | (days as u32 & 255)) as i32
}

fn interval_parts(packed: i32) -> (i32, i32, i32, i32) {
    let b = packed as u32;
    ((b & 255) as i32, (b >> 8 & 255) as i32, (b >> 16 & 255) as i32, (b >> 24 & 255) as i32)
}

/// A row of the list.
#[derive(Clone, Debug)]
pub struct RecallRow {
    pub recall_num: i64,
    pub cells: Vec<String>,
    /// The due date is past (bold, firebrick).
    pub overdue: bool,
}

/// The list window.
#[derive(Clone, Debug, Default)]
pub struct RecallsPat {
    pub pat_num: i64,
    pub recalls: Vec<Recall>,
    pub is_perio: bool,
    pub rows: Vec<RecallRow>,
}

/// The Edit Recall window.
#[derive(Clone, Debug, Default)]
pub struct RecallEdit {
    pub recall: Recall,
    pub is_new: bool,
    pub types: Vec<RecallType>,
    pub type_index: Option<usize>,
    pub statuses: Vec<Def>,
    /// 0 None, else the status's index + 1.
    pub status_index: usize,
    pub asap: bool,
    pub disabled: bool,
    pub balance: String,
    pub disable_date: String,
    pub date_previous: String,
    pub date_due_calc: String,
    pub date_due: String,
    pub date_scheduled: String,
    pub years: String,
    pub months: String,
    pub weeks: String,
    pub days: String,
    pub pattern: String,
    pub note: String,
}

impl Session {
    fn pref_num(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|s| s.trim().parse().ok()).unwrap_or(0))
    }

    /// FillGrid: the recalls synched with procedures and appointments first, then listed.
    pub fn recalls_pat_fill(&mut self, v: &mut RecallsPat) -> Result<()> {
        self.recall_synch(v.pat_num)?;
        self.recall_synch_scheduled(v.pat_num)?;
        v.recalls = self.db.select::<Recall>("WHERE recall.PatNum IN (?)", (v.pat_num,))?;
        let perio = self.pref_num("RecallTypeSpecialPerio")?;
        let types = self.db.select::<RecallType>("", ())?;
        let statuses = self.db.select::<Def>("WHERE Category = ?", (DefCat::RecallUnschedStatus.0,))?;
        let today = self.today();
        v.is_perio = false;
        v.rows.clear();
        for r in &v.recalls {
            if perio == r.recall_type_num {
                v.is_perio = true;
            }
            let d = |x: chrono::NaiveDate| if x.year() < 1880 { String::new() } else { short_date_raw(x) };
            let mut note = String::new();
            let mut add = |t: String| {
                if !note.is_empty() {
                    note += ", ";
                }
                note += &t;
            };
            if r.is_disabled {
                add("Disabled".into());
            }
            if r.disable_until_date.year() > 1880 {
                add(format!("Disabled until {}", short_date_raw(r.disable_until_date)));
            }
            if r.disable_until_balance > 0.0 {
                add(format!("Disabled until balance {}", crate::format::currency(r.disable_until_balance)));
            }
            if !r.note.is_empty() {
                add(r.note.clone());
            }
            v.rows.push(RecallRow {
                recall_num: r.recall_num,
                overdue: r.date_due.year() >= 1880 && r.date_due < today,
                cells: vec![
                    types.iter().find(|t| t.recall_type_num == r.recall_type_num).map(|t| t.description.clone()).unwrap_or_default(),
                    d(r.date_previous),
                    d(r.date_due),
                    d(r.date_scheduled),
                    interval_text(r.recall_interval),
                    statuses.iter().find(|s| s.def_num == r.recall_status).map(|s| s.item_value.clone()).unwrap_or_default(),
                    r.time_pattern_override.clone(),
                    note,
                ],
            });
        }
        Ok(())
    }

    /// The Recall button for a patient.
    pub fn recalls_pat_open(&mut self, pat_num: i64) -> Result<RecallsPat> {
        let mut v = RecallsPat { pat_num, ..Default::default() };
        self.recalls_pat_fill(&mut v)?;
        Ok(v)
    }

    fn recall_type_interval(&mut self, num: i64) -> Result<i32> {
        Ok(self.db.select_one::<RecallType>(num)?.map_or(0, |t| t.default_interval))
    }

    /// Set Perio / Set Prophy.
    pub fn recalls_pat_toggle_perio(&mut self, v: &mut RecallsPat) -> Result<()> {
        let perio = self.pref_num("RecallTypeSpecialPerio")?;
        let prophy = self.pref_num("RecallTypeSpecialProphy")?;
        let has_trigger = |s: &mut Session, t: i64| -> Result<bool> { Ok(t != 0 && !s.db.select::<RecallTrigger>("WHERE RecallTypeNum = ?", (t,))?.is_empty()) };
        if !has_trigger(self, perio)? || !has_trigger(self, prophy)? {
            return fail("Prophy and Perio special recall types are not setup properly.  They must both exist, and they must both have a trigger.");
        }
        let user = self.user.clone();
        let (from, to, text) = if v.is_perio {
            (perio, prophy, "Recall changed to Prophy from the Recalls for Patient window.")
        } else {
            (prophy, perio, "Recall changed to Perio from the Recalls for Patient window.")
        };
        let mut found = false;
        if let Some(r) = v.recalls.iter().find(|r| r.recall_type_num == from).cloned() {
            let mut n = r.clone();
            n.recall_type_num = to;
            n.recall_interval = self.recall_type_interval(to)?;
            self.db.update(&n, &r)?;
            security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, r.pat_num, text, 0)?;
            found = true;
        }
        if !found && !v.is_perio {
            let mut r = Recall { pat_num: v.pat_num, recall_interval: self.recall_type_interval(perio)?, recall_type_num: perio, ..Default::default() };
            self.db.insert(&mut r)?;
            security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, r.pat_num, "Perio recall added from the Recalls for Patient window.", 0)?;
        }
        self.recalls_pat_fill(v)
    }

    /// FormRecallsPat_FormClosing: true when the duplicate question must be asked.
    pub fn recalls_pat_has_duplicates(&mut self, v: &RecallsPat) -> Result<bool> {
        let perio = self.pref_num("RecallTypeSpecialPerio")?;
        let prophy = self.pref_num("RecallTypeSpecialProphy")?;
        Ok(v.recalls.iter().filter(|r| r.recall_type_num == prophy || r.recall_type_num == perio).count() > 1)
    }

    /// Add (a new recall, six months, type to pick) or double-click (a copy of the recall).
    pub fn recall_edit_open(&mut self, pat_num: i64, recall_num: Option<i64>) -> Result<RecallEdit> {
        let (recall, is_new) = match recall_num {
            Some(n) => (self.db.select_one::<Recall>(n)?.ok_or_else(|| crate::Error("The recall was deleted.".into()))?, false),
            None => (Recall { pat_num, recall_interval: interval_pack(0, 0, 6, 0), ..Default::default() }, true),
        };
        let types = self.db.select::<RecallType>("ORDER BY Description", ())?;
        let statuses = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::RecallUnschedStatus.0,))?;
        let d = |x: chrono::NaiveDate| if x.year() > 1880 { short_date_raw(x) } else { String::new() };
        let (days, weeks, months, years) = interval_parts(recall.recall_interval);
        Ok(RecallEdit {
            type_index: types.iter().position(|t| t.recall_type_num == recall.recall_type_num),
            status_index: statuses.iter().position(|s| s.def_num == recall.recall_status).map_or(0, |i| i + 1),
            asap: recall.priority == RecallPriority::ASAP,
            disabled: recall.is_disabled,
            balance: if recall.disable_until_balance == 0.0 { String::new() } else { format!("{:.2}", recall.disable_until_balance) },
            disable_date: if recall.disable_until_date.year() < 1880 { String::new() } else { short_date_raw(recall.disable_until_date) },
            date_previous: d(recall.date_previous),
            date_due_calc: d(recall.date_due_calc),
            date_due: d(recall.date_due),
            date_scheduled: d(recall.date_scheduled),
            years: years.to_string(),
            months: months.to_string(),
            weeks: weeks.to_string(),
            days: days.to_string(),
            pattern: recall.time_pattern_override.clone(),
            note: recall.note.clone(),
            types,
            statuses,
            recall,
            is_new,
        })
    }

    /// The type picked for a new recall: its default interval; a manual type (no triggers) is due one interval from
    /// today.
    pub fn recall_edit_type(&mut self, e: &mut RecallEdit, i: usize) -> Result<()> {
        let Some(t) = e.types.get(i).cloned() else { return Ok(()) };
        e.type_index = Some(i);
        let (days, weeks, months, years) = interval_parts(t.default_interval);
        e.years = years.to_string();
        e.months = months.to_string();
        e.weeks = weeks.to_string();
        e.days = days.to_string();
        if !self.db.select::<RecallTrigger>("WHERE RecallTypeNum = ?", (t.recall_type_num,))?.is_empty() {
            return Ok(());
        }
        let today = self.today();
        e.recall.date_previous = today;
        e.date_due = short_date_raw(crate::format::add_interval(today, t.default_interval));
        Ok(())
    }

    /// The Disabled box: due date cleared, or the calculated one back.
    pub fn recall_edit_disabled(e: &mut RecallEdit) {
        if e.disabled {
            e.date_due.clear();
        } else {
            e.date_due = e.date_due_calc.clone();
        }
    }

    /// Save.
    pub fn recall_edit_save(&mut self, e: &mut RecallEdit) -> Result<()> {
        let Some(ti) = e.type_index else { return fail("Please pick a type first.") };
        if e.pattern.chars().any(|c| c != '/' && c != 'X') {
            return fail("Time Pattern may only contain '/' and 'X'.  Please fix to continue.");
        }
        let date_ok = |t: &str| t.trim().is_empty() || parse_short_date(t).is_some();
        let int_ok = |t: &str| t.trim().is_empty() || t.trim().parse::<i32>().is_ok_and(|n| (0..=255).contains(&n));
        let bal_ok = e.balance.trim().is_empty() || e.balance.trim().parse::<f64>().is_ok();
        if !date_ok(&e.date_due) || !int_ok(&e.years) || !int_ok(&e.months) || !int_ok(&e.weeks) || !int_ok(&e.days) || !bal_ok || !date_ok(&e.disable_date) {
            return fail("Please fix data entry errors first.");
        }
        let balance: f64 = e.balance.trim().parse().unwrap_or(0.0);
        if balance < 0.0 {
            return fail("Disabled balance must be greater than zero.");
        }
        let old = e.recall.clone();
        let r = &mut e.recall;
        let num = |t: &str| t.trim().parse::<i32>().unwrap_or(0);
        r.recall_type_num = e.types[ti].recall_type_num;
        r.is_disabled = e.disabled;
        r.disable_until_balance = balance;
        r.disable_until_date = parse_short_date(&e.disable_date).unwrap_or(cd_model::table::MIN_DATE);
        r.date_due = parse_short_date(&e.date_due).unwrap_or(cd_model::table::MIN_DATE);
        r.recall_interval = interval_pack(num(&e.days), num(&e.weeks), num(&e.months), num(&e.years));
        r.time_pattern_override = e.pattern.clone();
        r.recall_status = if e.status_index == 0 { 0 } else { e.statuses[e.status_index - 1].def_num };
        r.note = e.note.clone();
        r.priority = if e.asap { RecallPriority::ASAP } else { RecallPriority::Normal };
        let user = self.user.clone();
        if e.is_new {
            self.db.insert(r)?;
            security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, r.pat_num, "Recall added from the Edit Recall window.", 0)?;
            e.is_new = false;
            return Ok(());
        }
        self.db.update(&*r, &old)?;
        security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, r.pat_num, "Recall edited from the Edit Recall window.", 0)?;
        Ok(())
    }

    /// The question Delete asks first.
    pub fn recall_delete_question(e: &RecallEdit) -> &'static str {
        if e.recall.date_previous.year() > 1880 {
            "This recall should not normally be deleted because the Previous Date has a value.  You should use the Disabled check box instead.  But if you are just deleting a duplicate, it's ok to continue.  Recalls cannot be deleted unless all recall procedures have been deleted for this patient.  Continue?"
        } else {
            "Delete this recall?"
        }
    }

    /// Delete after OK.
    pub fn recall_delete(&mut self, e: &RecallEdit) -> Result<()> {
        let r = &e.recall;
        self.db.execute("DELETE from recall WHERE RecallNum = ?", (r.recall_num,))?;
        let prophy = self.pref_num("RecallTypeSpecialProphy")?;
        let child = self.pref_num("RecallTypeSpecialChildProphy")?;
        let perio = self.pref_num("RecallTypeSpecialPerio")?;
        let special = if r.recall_type_num == prophy {
            "Prophy"
        } else if r.recall_type_num == child {
            "ChildProphy"
        } else if r.recall_type_num == perio {
            "Perio"
        } else {
            ""
        };
        let text = format!("Recall deleted with type '{special}' and interval '{}'", interval_text(r.recall_interval));
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, r.pat_num, &text, 0)
    }
}
