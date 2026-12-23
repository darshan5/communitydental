//! Finding a patient and reading the chart.
use crate::{security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDateTime;
use std::collections::HashMap;

pub const MAX_FOUND: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Commlog,
    Procedure { proc_num: i64, status: ProcStat, is_locked: bool },
}

/// One line of the progress notes.
#[derive(Clone, Debug)]
pub struct Line {
    pub source: Source,
    pub date: NaiveDateTime,
    pub code: String,
    pub description: String,
    pub tooth: String,
    pub fee: Option<f64>,
    pub user: String,
    pub note: String,
    pub is_signed: bool,
}

pub fn status_name(s: ProcStat) -> &'static str {
    match s {
        ProcStat::TP => "Treatment planned",
        ProcStat::C => "Complete",
        ProcStat::EC => "Existing, current provider",
        ProcStat::EO => "Existing, other provider",
        ProcStat::R => "Referred",
        ProcStat::Cn => "Condition",
        ProcStat::TPi => "Treatment planned, inactive",
        _ => "",
    }
}

impl Session {
    /// "Last", "Last, First" or a patient number. Archived and deleted patients are left out: opening an archived
    /// one takes its own permissions, which this program does not check yet.
    pub fn find_patients(&mut self, text: &str) -> Result<Vec<Patient>> {
        let like = |s: &str| format!("{}%", s.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let (last, first) = text.split_once(',').unwrap_or((text, ""));
        let num: i64 = text.trim().parse().unwrap_or(0);
        Ok(self.db.select::<Patient>(
            &format!("WHERE PatStatus NOT IN (?, ?) AND ((LName LIKE ? AND (FName LIKE ? OR Preferred LIKE ?)) OR PatNum = ?) ORDER BY LName, FName, PatNum LIMIT {MAX_FOUND}"),
            (PatientStatus::Archived.0, PatientStatus::Deleted.0, like(last), like(first), like(first), num),
        )?)
    }

    /// Opening the chart is recorded in the audit trail.
    pub fn open_chart(&mut self, pat_num: i64) -> Result<Vec<Line>> {
        self.require(EnumPermType::ChartModule)?;
        security_log::write(&mut self.db, &self.user, EnumPermType::ChartModule, pat_num, "", 0)?;
        self.progress_notes(pat_num)
    }

    /// Procedures with their latest note, and commlogs, newest first.
    pub fn progress_notes(&mut self, pat_num: i64) -> Result<Vec<Line>> {
        let users: HashMap<i64, String> = self.db.select::<Userod>("", ())?.into_iter().map(|u| (u.user_num, u.user_name)).collect();
        let user = |n: i64| users.get(&n).cloned().unwrap_or_default();
        let codes: HashMap<i64, ProcedureCode> = self
            .db
            .select::<ProcedureCode>("WHERE CodeNum IN (SELECT CodeNum FROM procedurelog WHERE PatNum = ?)", (pat_num,))?
            .into_iter()
            .map(|c| (c.code_num, c))
            .collect();
        let mut notes: HashMap<i64, ProcNote> = HashMap::new();
        for n in self.db.select::<ProcNote>("WHERE PatNum = ? ORDER BY EntryDateTime, ProcNoteNum", (pat_num,))? {
            notes.insert(n.proc_num, n);
        }
        let types: HashMap<i64, String> = self.comm_types(true)?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let mut lines = vec![];
        for p in self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus <> ?", (pat_num, ProcStat::D.0))? {
            let note = notes.remove(&p.proc_num).unwrap_or_default();
            let code = codes.get(&p.code_num);
            lines.push(Line {
                source: Source::Procedure { proc_num: p.proc_num, status: p.proc_status, is_locked: p.is_locked },
                date: p.proc_date.and_time(chrono::NaiveTime::MIN),
                code: code.map(|c| c.proc_code.clone()).unwrap_or_default(),
                description: code.map(|c| c.descript.clone()).unwrap_or_default(),
                tooth: if p.surf.is_empty() { p.tooth_num } else { format!("{} {}", p.tooth_num, p.surf) },
                fee: Some(p.proc_fee),
                user: user(note.user_num),
                is_signed: !note.signature.trim().is_empty() || !note.signature2.trim().is_empty(),
                note: note.note,
            });
        }
        for c in self.db.select::<Commlog>("WHERE PatNum = ?", (pat_num,))? {
            lines.push(Line {
                source: Source::Commlog,
                date: c.comm_date_time,
                code: "Comm".into(),
                description: types.get(&c.comm_type).cloned().unwrap_or_default(),
                tooth: String::new(),
                fee: None,
                user: user(c.user_num),
                is_signed: !c.signature.trim().is_empty(),
                note: c.note,
            });
        }
        lines.sort_by(|a, b| b.date.cmp(&a.date));
        Ok(lines)
    }

    pub fn comm_types(&mut self, with_hidden: bool) -> Result<Vec<Def>> {
        let mut defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::CommLogTypes.0,))?;
        defs.retain(|d| with_hidden || !d.is_hidden);
        Ok(defs)
    }
}
