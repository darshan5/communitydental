//! Group notes: one note over several completed procedures of the same day and provider (the Chart's right-click Group
//! Note and FormProcGroup in 24.3). Signatures, locking, prescriptions and exam sheets in the window are not built yet.
use crate::format::short_date;
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// The group note window as it opens.
#[derive(Clone, Debug)]
pub struct GroupNote {
    pub group: Procedure,
    pub old_note: String,
    pub note_user: i64,
    pub signed: bool,
    pub is_new: bool,
    pub procs: Vec<Procedure>,
    pub items: Vec<ProcGroupItem>,
    /// Whether any grouped procedure is complete (or existing), for the delete entry and permission.
    pub attached_to_completed: bool,
    pub can_edit: bool,
    /// The procedure grid (FillProcedures), with the ProcedureGroupNote display fields.
    pub grid: crate::grid::Grid,
}

impl Session {
    /// CanAddGroupNote and CanGroupRow for the selected procedures, in the order selected.
    fn group_note_procs(&mut self, proc_nums: &[i64]) -> Result<Vec<Procedure>> {
        if proc_nums.is_empty() {
            return fail("Please select procedures to attach a group note to.");
        }
        let today = self.today();
        let mut out = vec![];
        for n in proc_nums {
            if *n == 0 {
                return fail("You may only attach a group note to procedures.");
            }
            let Some(p) = self.db.select_one::<Procedure>(*n)? else { return fail("Procedure not found.") };
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            if code.proc_code == "~GRP~" {
                return fail("You cannot attach a group note to another group note.");
            }
            if p.is_locked {
                return fail("Locked procedures cannot be attached to a group note.");
            }
            if p.proc_status != ProcStat::C {
                return fail("Procedures must be complete to attach a group note.");
            }
            if p.proc_date > today && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
                return fail("Completed procedures cannot be set complete for days in the future.");
            }
            out.push(p);
        }
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let (d, c, pv) = (out[0].proc_date, out[0].clinic_num, out[0].prov_num);
        for p in &out {
            if p.proc_date != d {
                return fail("Procedures must have the same date to attach a group note.");
            }
            if clinics_on && p.clinic_num != c {
                return fail("Procedures must have the same clinic to attach a group note.");
            }
            if p.prov_num != pv {
                return fail("Procedures must have the same provider to attach a group note.");
            }
        }
        Ok(out)
    }

    /// The latest note of a procedure: (text, user, signed).
    fn group_latest_note(&mut self, proc_num: i64) -> Result<(String, i64, bool)> {
        let n = self.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC, ProcNoteNum DESC LIMIT 1", (proc_num,))?.pop().unwrap_or_default();
        Ok((n.note, n.user_num, !n.signature.is_empty()))
    }

    /// menuItemGroupSelected_Click up to the window: the group note charted with its items.
    pub fn group_note_create(&mut self, pat_num: i64, proc_nums: &[i64]) -> Result<GroupNote> {
        let procs = self.group_note_procs(proc_nums)?;
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let Some(code) = self.db.select::<ProcedureCode>("WHERE ProcCode = '~GRP~'", ())?.pop() else { return fail("The group note procedure code (~GRP~) is missing.") };
        let now = self.db.now()?;
        let mut g = Procedure {
            pat_num,
            proc_status: ProcStat::EC,
            date_entry_c: now.date(),
            proc_date: procs[0].proc_date,
            prov_num: procs[0].prov_num,
            clinic_num: if clinics_on { procs[0].clinic_num } else { 0 },
            code_num: code.code_num,
            unit_qty: 1,
            icd_version: self.db.pref("DxIcdVersion")?.and_then(|v| v.parse().ok()).unwrap_or(0),
            ..Default::default()
        };
        let note = if self.db.pref("ProcGroupNoteDoesAggregate")?.as_deref() == Some("1") {
            let mut notes = vec![];
            for p in &procs {
                let (n, _, _) = self.group_latest_note(p.proc_num)?;
                if !n.trim().is_empty() {
                    notes.push(n);
                }
            }
            notes.join("\r\n")
        } else {
            // ProcCodeNotes.GetNote for a group note: the provider's completed-procedure note, else the code's.
            let rows = self.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ?", (g.prov_num, g.code_num))?;
            let mut n = rows.iter().find(|r| r.proc_status == ProcStat::C).map(|r| r.note.clone()).unwrap_or_else(|| code.default_note.clone());
            if self.db.pref("ProcPromptForAutoNote")?.as_deref() != Some("1") {
                n = crate::proc_edit_strip(&n);
            }
            n
        };
        // Procedures.Insert.
        g.sec_user_num_entry = self.user.user_num;
        g.date_complete = cd_model::table::MIN_DATE;
        self.dp_before_insert(&mut g)?;
        self.db.insert(&mut g)?;
        self.dp_after_insert(&g)?;
        if !note.is_empty() {
            let mut pn = ProcNote { pat_num, proc_num: g.proc_num, user_num: 0, note: note.clone(), ..Default::default() };
            self.db.insert(&mut pn)?;
        }
        let mut items = vec![];
        for p in &procs {
            let mut it = ProcGroupItem { proc_num: p.proc_num, group_num: g.proc_num, ..Default::default() };
            self.db.insert(&mut it)?;
            items.push(it);
        }
        let mut v = self.group_note_view(g, procs, items, true)?;
        v.old_note = note;
        Ok(v)
    }

    /// Opens an existing group note (double-click in the progress notes).
    pub fn group_note_open(&mut self, group_num: i64) -> Result<GroupNote> {
        let Some(g) = self.db.select_one::<Procedure>(group_num)? else { return fail("Group note not found.") };
        if g.is_locked {
            return fail("Locked group notes are not built yet in this program. Use the original program for this note.");
        }
        let items = self.db.select::<ProcGroupItem>("WHERE GroupNum = ? ORDER BY ProcGroupItemNum", (group_num,))?;
        let mut procs = vec![];
        for it in &items {
            if let Some(p) = self.db.select_one::<Procedure>(it.proc_num)? {
                procs.push(p);
            }
        }
        self.group_note_view(g, procs, items, false)
    }

    fn group_note_view(&mut self, g: Procedure, procs: Vec<Procedure>, items: Vec<ProcGroupItem>, is_new: bool) -> Result<GroupNote> {
        let (note, user, signed) = self.group_latest_note(g.proc_num)?;
        let attached = procs.iter().any(|p| matches!(p.proc_status, ProcStat::C | ProcStat::EO | ProcStat::EC));
        let (perm, date) = if attached { (EnumPermType::ProcCompleteNote, g.proc_date) } else { (EnumPermType::ProcDelete, g.date_entry_c) };
        let mut can_edit = self.require_dated(perm, date, 0, -1.0).is_ok();
        if signed && !(self.permissions(EnumPermType::GroupNoteEditSigned)?.len() > 0 || user == self.user.user_num) {
            can_edit = false;
        }
        let grid = self.group_note_grid(&procs)?;
        Ok(GroupNote { group: g, old_note: note, note_user: user, signed, is_new, procs, items, attached_to_completed: attached, can_edit, grid })
    }

    /// FillProcedures: one column per display field, the saved ones or the defaults.
    fn group_note_grid(&mut self, procs: &[Procedure]) -> Result<crate::grid::Grid> {
        let ctx = self.display_fields_ctx()?;
        let fields = self.display_fields_for(DisplayFieldCategory::ProcedureGroupNote, &ctx)?;
        let nomen: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let cols: Vec<(&str, f32)> =
            fields.iter().map(|f| (if f.description.is_empty() { f.internal_name.as_str() } else { f.description.as_str() }, f.column_width as f32)).collect();
        let mut g = crate::grid::Grid::new("", &cols);
        for p in procs {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?;
            let in_process = !self.db.rows("SELECT 1 FROM procmultivisit WHERE ProcNum=? AND IsInProcess=1", (p.proc_num,))?.is_empty();
            let prov = self.db.select_one::<Provider>(p.prov_num)?.map(|x| x.abbr).unwrap_or_default();
            let cells: Vec<String> = fields
                .iter()
                .map(|f| match f.internal_name.as_str() {
                    "Date" => short_date(p.proc_date),
                    "Th" => {
                        if p.tooth_num.is_empty() || nomen == 0 { p.tooth_num.clone() } else { crate::tooth_chart::display_graphic(&p.tooth_num, nomen) }
                    }
                    "Surf" => p.surf.clone(),
                    "Description" => code.as_ref().map(|c| if c.layman_term.is_empty() { c.descript.clone() } else { c.layman_term.clone() }).unwrap_or_default(),
                    "Stat" => if in_process { "InProcess".into() } else { p.proc_status.name().to_string() },
                    "Prov" => prov.clone(),
                    "Amount" => format!("{:.2}", p.proc_fee),
                    "Proc Code" => code.as_ref().map(|c| c.proc_code.clone()).unwrap_or_default(),
                    _ => String::new(),
                })
                .collect();
            g.add(crate::grid::cells(cells)).key = p.proc_num;
        }
        Ok(g)
    }

    /// Save: the note (its author becomes the user when it changed), then with aggregating notes on, the procedures'
    /// own unsigned notes are cleared.
    pub fn group_note_save(&mut self, v: &GroupNote, note: &str) -> Result<()> {
        if note != v.old_note && v.signed {
            return fail("Changing a signed group note is not built yet in this program. Use the original program for this note.");
        }
        if note != v.old_note {
            let mut n = ProcNote { pat_num: v.group.pat_num, proc_num: v.group.proc_num, user_num: self.user.user_num, note: note.to_string(), ..Default::default() };
            self.db.insert(&mut n)?;
        }
        if self.db.pref("ProcGroupNoteDoesAggregate")?.as_deref() == Some("1") {
            for p in &v.procs {
                let (n, user, signed) = self.group_latest_note(p.proc_num)?;
                if !n.trim().is_empty() && !signed {
                    let mut row = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: user, note: String::new(), ..Default::default() };
                    self.db.insert(&mut row)?;
                }
            }
        }
        Ok(())
    }

    /// Delete: the group note and its items, with 24.3's entry.
    pub fn group_note_delete(&mut self, v: &GroupNote) -> Result<()> {
        self.proc_delete(v.group.proc_num)?;
        self.db.execute("DELETE FROM procgroupitem WHERE GroupNum = ?", (v.group.proc_num,))?;
        let perm = if v.attached_to_completed { EnumPermType::ProcCompleteStatusEdit } else { EnumPermType::ProcDelete };
        let text = format!(":~GRP~ ({}), {}", v.group.proc_status.name(), short_date(v.group.proc_date));
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, perm, v.group.pat_num, &text, 0)
    }

    /// Cancel: a new group note is deleted again, without an entry.
    pub fn group_note_cancel(&mut self, v: &GroupNote) -> Result<()> {
        if v.is_new {
            self.proc_delete(v.group.proc_num)?;
            self.db.execute("DELETE FROM procgroupitem WHERE GroupNum = ?", (v.group.proc_num,))?;
        }
        Ok(())
    }
}
