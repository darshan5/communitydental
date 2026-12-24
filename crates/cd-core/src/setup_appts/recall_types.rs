//! Setup > Appointments > Recall Types (FormRecallTypes / FormRecallTypeEdit): the list, the type window (description,
//! special type with 24.3's in-use refusals, triggers, interval, time pattern, procedures, blockout restrictions,
//! the adult age for child prophy), Save with its preference changes and audit entries, deleting all recalls of a type.
use crate::recall_edit::{interval_pack, interval_text};
use crate::{fail, security_log, Result, Session};
use cd_model::*;

#[derive(Clone, Debug, Default)]
pub struct RecallTypesSetup {
    pub types: Vec<RecallType>,
    pub rows: Vec<Vec<String>>,
    pub changed: bool,
}

/// The type window.
#[derive(Clone, Debug, Default)]
pub struct RecallTypeEdit {
    pub t: RecallType,
    pub is_new: bool,
    /// 0 none, 1 Prophy, 2 ChildProphy, 3 Perio.
    pub special: usize,
    pub special_at_open: usize,
    pub count_for_type: i64,
    pub triggers: Vec<i64>,
    pub age_adult: String,
    pub years: String,
    pub months: String,
    pub weeks: String,
    pub days: String,
    pub interval_old: i32,
    pub blockouts: Vec<Def>,
    pub blockouts_old: Vec<Def>,
}

pub const SPECIALS: [&str; 4] = ["none", "Prophy", "ChildProphy", "Perio"];
const SPECIAL_PREFS: [&str; 3] = ["RecallTypeSpecialProphy", "RecallTypeSpecialChildProphy", "RecallTypeSpecialPerio"];

impl Session {
    fn pref_i64(&mut self, n: &str) -> Result<i64> {
        Ok(self.db.pref(n)?.and_then(|s| s.trim().parse().ok()).unwrap_or(0))
    }

    fn code_text(&mut self, code_num: i64) -> Result<(String, String)> {
        Ok(self.db.select_one::<ProcedureCode>(code_num)?.map(|c| (c.proc_code, c.layman_term)).unwrap_or_default())
    }

    /// FillGrid: Description, Special Type, Triggers, Interval, Time Pattern, Procedures.
    pub fn recall_types_open(&mut self) -> Result<RecallTypesSetup> {
        self.require(EnumPermType::Setup)?;
        let mut v = RecallTypesSetup::default();
        self.recall_types_fill(&mut v)?;
        Ok(v)
    }

    pub fn recall_types_fill(&mut self, v: &mut RecallTypesSetup) -> Result<()> {
        v.types = self.db.select::<RecallType>("ORDER BY Description", ())?;
        let specials: Vec<i64> = SPECIAL_PREFS.iter().map(|p| self.pref_i64(p)).collect::<Result<_>>()?;
        // The cache is "SELECT * FROM recalltrigger" in the table's own order.
        let triggers = self.db.select::<RecallTrigger>("", ())?;
        v.rows.clear();
        for t in v.types.clone() {
            let special = specials.iter().position(|s| *s == t.recall_type_num).map_or("", |i| SPECIALS[i + 1]);
            let mut trig = vec![];
            for g in triggers.iter().filter(|g| g.recall_type_num == t.recall_type_num) {
                trig.push(self.code_text(g.code_num)?.0);
            }
            v.rows.push(vec![t.description.clone(), special.into(), trig.join(","), interval_text(t.default_interval), t.time_pattern.clone(), t.procedures.clone()]);
        }
        Ok(())
    }

    /// Add (None) or double-click.
    pub fn recall_type_open(&mut self, num: Option<i64>) -> Result<RecallTypeEdit> {
        let (t, is_new) = match num {
            Some(n) => (self.db.select_one::<RecallType>(n)?.ok_or_else(|| crate::Error("The recall type was deleted.".into()))?, false),
            None => (RecallType::default(), true),
        };
        let specials: Vec<i64> = SPECIAL_PREFS.iter().map(|p| self.pref_i64(p)).collect::<Result<_>>()?;
        let special = if t.recall_type_num == 0 { 0 } else { specials.iter().position(|s| *s == t.recall_type_num).map_or(0, |i| i + 1) };
        let count_for_type = self.recall_count_for_type(t.recall_type_num)?;
        let triggers = self.db.select::<RecallTrigger>("", ())?.into_iter().filter(|g| g.recall_type_num == t.recall_type_num).map(|g| g.code_num).collect();
        let age_adult = if specials[1] == t.recall_type_num { self.db.pref("RecallAgeAdult")?.unwrap_or_default() } else { String::new() };
        let b = t.default_interval as u32;
        let links: Vec<i64> = self.db.select::<DefLink>("WHERE LinkType = ? AND FKey = ?", (DefLinkType::RecallType.0, t.recall_type_num))?.into_iter().map(|l| l.def_num).collect();
        let blockouts_old: Vec<Def> = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::BlockoutTypes.0,))?.into_iter().filter(|d| links.contains(&d.def_num)).collect();
        let blockouts = blockouts_old.iter().filter(|d| !d.is_hidden).cloned().collect();
        Ok(RecallTypeEdit {
            special,
            special_at_open: special,
            count_for_type,
            triggers,
            age_adult,
            years: (b >> 24 & 255).to_string(),
            months: (b >> 16 & 255).to_string(),
            weeks: (b >> 8 & 255).to_string(),
            days: (b & 255).to_string(),
            interval_old: t.default_interval,
            blockouts,
            blockouts_old,
            t,
            is_new,
        })
    }

    fn recall_count_for_type(&mut self, num: i64) -> Result<i64> {
        Ok(self.db.rows("SELECT COUNT(*) FROM recall JOIN recalltype ON recall.RecallTypeNum=recalltype.RecallTypeNum WHERE recalltype.recallTypeNum=?", (num,))?[0][0].as_i64())
    }

    /// The special type changed: refused when the type is in use, or the other type holding that special is.
    pub fn recall_type_set_special(&mut self, e: &mut RecallTypeEdit, special: usize) -> Result<()> {
        if e.count_for_type > 0 {
            return fail(format!("Cannot change Special Type. Patients using this recall type: {}", e.count_for_type));
        }
        let prev = if special == 0 { 0 } else { self.pref_i64(SPECIAL_PREFS[special - 1])? };
        if prev > 0 {
            let n = self.recall_count_for_type(prev)?;
            if n > 0 {
                return fail(format!("Cannot change Special Type to one that is set for another recall type and in use by patients.  Patients using the other recall type: {n}"));
            }
        }
        e.special = special;
        Ok(())
    }

    /// A trigger or procedure typed by its code (24.3 picks it from the procedure code list).
    pub fn recall_type_add_code(&mut self, e: &mut RecallTypeEdit, code: &str, trigger: bool) -> Result<()> {
        let Some(c) = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code.trim().to_string(),))?.pop() else {
            return fail(format!("{} is not a valid procedure code.", code.trim()));
        };
        if trigger {
            e.triggers.push(c.code_num);
        } else {
            if !e.t.procedures.is_empty() {
                e.t.procedures += ",";
            }
            e.t.procedures += &c.proc_code;
        }
        Ok(())
    }

    /// The trigger list's text: "D1110- prophy".
    pub fn recall_type_trigger_lines(&mut self, e: &RecallTypeEdit) -> Result<Vec<String>> {
        if e.special == 2 {
            return Ok(vec![]);
        }
        let mut out = vec![];
        for c in &e.triggers {
            let (code, lay) = self.code_text(*c)?;
            out.push(format!("{code}- {lay}"));
        }
        Ok(out)
    }

    pub fn recall_type_proc_lines(&mut self, e: &RecallTypeEdit) -> Result<Vec<String>> {
        let mut out = vec![];
        if e.t.procedures.is_empty() {
            return Ok(out);
        }
        for p in e.t.procedures.split(',') {
            let lay = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (p.to_string(),))?.pop().map(|c| c.layman_term).unwrap_or_default();
            out.push(format!("{p}- {lay}"));
        }
        Ok(out)
    }

    pub fn recall_type_remove_proc(e: &mut RecallTypeEdit, i: usize) {
        let mut l: Vec<&str> = e.t.procedures.split(',').collect();
        if i < l.len() {
            l.remove(i);
        }
        e.t.procedures = l.join(",");
    }

    /// The blockout types offered for restriction (visible ones).
    pub fn recall_type_blockout_choices(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BlockoutTypes.0,))?)
    }

    /// Delete (SecurityAdmin, no triggers, after "Are you absolutely sure..."): every recall of the type deleted.
    pub fn recall_type_delete_check(&mut self, e: &RecallTypeEdit) -> Result<()> {
        self.require(EnumPermType::SecurityAdmin)?;
        if !e.triggers.is_empty() && e.special != 2 {
            return fail("All triggers must first be deleted.");
        }
        Ok(())
    }

    pub fn recall_type_delete_recalls(&mut self, e: &mut RecallTypeEdit) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, 0, &format!("Recall type deleted with description '{}'", e.t.description), 0)?;
        self.db.execute("DELETE FROM recall WHERE RecallTypeNum= ?", (e.t.recall_type_num,))?;
        e.count_for_type = self.recall_count_for_type(e.t.recall_type_num)?;
        Ok(())
    }

    /// Whether Save will ask to reset patients' intervals (an existing type whose interval changed). Call after
    /// [`Session::recall_type_save`] returned.
    pub fn recall_type_interval_changed(e: &RecallTypeEdit) -> bool {
        !e.is_new && e.interval_old != e.t.default_interval
    }

    /// Save: the checks, the type, its triggers, the special-type preferences, the signals, then the blockout links.
    pub fn recall_type_save(&mut self, e: &mut RecallTypeEdit) -> Result<()> {
        if e.t.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        if e.t.time_pattern.chars().any(|c| c != '/' && c != 'X') {
            return fail("Time Pattern may only contain '/' and 'X'.  Please fix to continue.");
        }
        let int_ok = |s: &str| s.trim().is_empty() || s.trim().parse::<i32>().is_ok_and(|n| (0..=255).contains(&n));
        if !int_ok(&e.years) || !int_ok(&e.months) || !int_ok(&e.weeks) || !int_ok(&e.days) {
            return fail("Please fix data entry errors first.");
        }
        let mut prefs_changed = false;
        if e.special == 2 {
            let Ok(age) = e.age_adult.trim().parse::<i32>() else { return fail("Please fix data entry errors first.") };
            if self.db.pref("RecallAgeAdult")?.as_deref() != Some(age.to_string().as_str()) {
                self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName='RecallAgeAdult'", (age.to_string(),))?;
                prefs_changed = true;
            }
            e.triggers.clear();
        } else {
            let n = |s: &str| s.trim().parse::<i32>().unwrap_or(0);
            e.t.default_interval = interval_pack(n(&e.days), n(&e.weeks), n(&e.months), n(&e.years));
        }
        let user = self.user.clone();
        if e.is_new {
            self.db.insert(&mut e.t)?;
            security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, 0, &format!("Recall type added '{}'", e.t.description), 0)?;
        } else {
            security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, 0, &format!("Recall type having description '{}' edited", e.t.description), 0)?;
            let old = self.db.select_one::<RecallType>(e.t.recall_type_num)?.unwrap_or_default();
            self.db.update(&e.t, &old)?;
        }
        let num = e.t.recall_type_num;
        self.db.execute("DELETE FROM recalltrigger WHERE RecallTypeNum=?", (num,))?;
        for c in &e.triggers {
            let mut g = RecallTrigger { recall_type_num: num, code_num: *c, ..Default::default() };
            self.db.insert(&mut g)?;
        }
        let cur: Vec<i64> = SPECIAL_PREFS.iter().map(|p| self.pref_i64(p)).collect::<Result<_>>()?;
        for (k, p) in SPECIAL_PREFS.iter().enumerate() {
            let want_mine = e.special == k + 1;
            if want_mine && cur[k] != num {
                self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (num.to_string(), *p))?;
                prefs_changed = true;
            } else if !want_mine && cur[k] == num {
                self.db.execute("UPDATE preference SET ValueString='0' WHERE PrefName=?", (*p,))?;
                prefs_changed = true;
            }
        }
        let mut sig = Signalod { i_type: InvalidType::RecallTypes, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        if prefs_changed {
            let mut sig = Signalod { i_type: InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// After Yes to "Reset all other current patient intervals of this type?".
    pub fn recall_type_reset_intervals(&mut self, e: &RecallTypeEdit) -> Result<()> {
        let list = self.db.select::<Recall>("WHERE IsDisabled=0 AND RecallTypeNum=? AND RecallInterval=?", (e.t.recall_type_num, e.interval_old))?;
        let user = self.user.clone();
        for r in list {
            let mut n = r.clone();
            let due = crate::format::add_interval(r.date_previous, e.t.default_interval);
            if r.date_due == r.date_due_calc {
                n.date_due = due;
            }
            n.date_due_calc = due;
            n.recall_interval = e.t.default_interval;
            self.db.update(&n, &r)?;
            security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, r.pat_num, "Recall interval updated to Recall Type default interval.", 0)?;
        }
        Ok(())
    }

    /// The blockout restrictions saved when they differ from those at open.
    pub fn recall_type_save_blockouts(&mut self, e: &RecallTypeEdit) -> Result<()> {
        let same = e.blockouts.len() == e.blockouts_old.len() && e.blockouts.iter().zip(&e.blockouts_old).all(|(a, b)| a == b);
        if same {
            return Ok(());
        }
        self.db.execute("DELETE FROM deflink WHERE FKey=? AND LinkType=?", (e.t.recall_type_num, DefLinkType::RecallType.0))?;
        for d in &e.blockouts {
            let mut l = DefLink { def_num: d.def_num, f_key: e.t.recall_type_num, link_type: DefLinkType::RecallType, ..Default::default() };
            self.db.insert(&mut l)?;
        }
        Ok(())
    }
}
