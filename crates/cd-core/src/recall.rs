//! Keeping a patient's recalls in step with their procedures and appointments (Recalls.Synch, SynchScheduledApptFull).
use crate::format::add_interval;
use crate::{security_log, Result, Session};
use cd_model::table::MIN_DATE;
use cd_model::*;
use chrono::{Datelike, NaiveDate};

impl Session {
    /// Recalls.Synch: each recall type with trigger procedures gets the patient's last trigger procedure as its previous
    /// date, and the due date from it. A patient with a perio recall has no prophy one, and the other way round. Only for
    /// active patients with at least one trigger procedure done.
    pub fn recall_synch(&mut self, pat_num: i64) -> Result<()> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(()) };
        if pat.pat_status != PatientStatus::Patient {
            return Ok(());
        }
        let triggers = self.db.select::<RecallTrigger>("", ())?;
        let active: Vec<RecallType> = self.db.select::<RecallType>("ORDER BY Description", ())?.into_iter().filter(|t| triggers.iter().any(|x| x.recall_type_num == t.recall_type_num)).collect();
        let prophy: i64 = self.db.pref("RecallTypeSpecialProphy")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let perio: i64 = self.db.pref("RecallTypeSpecialPerio")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let recalls = self.db.select::<Recall>("WHERE PatNum = ?", (pat_num,))?;
        let is_perio = recalls.iter().any(|r| r.recall_type_num == perio);
        let mut types = active.clone();
        let drop = if is_perio { prophy } else { perio };
        if let Some(i) = types.iter().position(|t| t.recall_type_num == drop) {
            types.remove(i);
        }
        if active.is_empty() {
            return Ok(());
        }
        let list: Vec<String> = active.iter().map(|t| t.recall_type_num.to_string()).collect();
        let rows: Vec<(i64, NaiveDate)> = self.db.rows(
            &format!(
                "SELECT RecallTypeNum, MAX(ProcDate) FROM procedurelog, recalltrigger WHERE PatNum = ? AND procedurelog.CodeNum = recalltrigger.CodeNum \
                 AND RecallTypeNum IN ({}) AND ProcStatus IN (?, ?, ?) GROUP BY RecallTypeNum",
                list.join(",")
            ),
            (pat_num, ProcStat::C.0, ProcStat::EC.0, ProcStat::EO.0),
        )?
        .iter()
        .map(|r| (r[0].as_i64(), r[1].as_date()))
        .collect();
        if rows.is_empty() {
            return Ok(());
        }
        let date_for = |type_num: i64| rows.iter().find(|r| r.0 == type_num).map(|r| r.1);
        let mut prev_prophy = MIN_DATE;
        for t in active.iter().filter(|t| t.recall_type_num == prophy || t.recall_type_num == perio) {
            if let Some(d) = date_for(t.recall_type_num) {
                if d > prev_prophy {
                    prev_prophy = d;
                }
            }
        }
        let user = self.user.clone();
        for t in &types {
            let special = t.recall_type_num == prophy || t.recall_type_num == perio;
            let prev = if special { prev_prophy } else { date_for(t.recall_type_num).unwrap_or(MIN_DATE) };
            let Some(existing) = recalls.iter().find(|r| r.recall_type_num == t.recall_type_num) else {
                if special || prev.year() > 1880 {
                    let due = if prev.year() < 1880 { MIN_DATE } else { add_interval(prev, t.default_interval) };
                    let mut r = Recall {
                        recall_type_num: t.recall_type_num,
                        pat_num,
                        date_previous: prev,
                        recall_interval: t.default_interval,
                        date_due_calc: due,
                        date_due: due,
                        ..Default::default()
                    };
                    self.db.insert(&mut r)?;
                    security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, pat_num, "Recall added by Recall Sync.", 0)?;
                }
                continue;
            };
            let mut r = existing.clone();
            if !r.is_disabled && r.disable_until_balance == 0.0 && r.disable_until_date.year() < 1880 && prev.year() > 1880 && prev != r.date_previous {
                r.recall_status = 0;
                r.note.clear();
                r.date_due = r.date_due_calc;
            }
            if prev.year() < 1880 {
                r.date_previous = MIN_DATE;
                if r.date_due == r.date_due_calc {
                    r.date_due = MIN_DATE;
                }
                r.date_due_calc = MIN_DATE;
            } else {
                r.date_previous = prev;
                if r.is_disabled {
                    r.date_due = MIN_DATE;
                } else if r.date_due == r.date_due_calc || r.date_due.year() < 1880 {
                    r.date_due = add_interval(r.date_previous, r.recall_interval);
                }
                r.date_due_calc = add_interval(r.date_previous, r.recall_interval);
            }
            if self.db.update(&r, existing)? {
                security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, pat_num, "Recall updated by Recall Sync.", 0)?;
            }
        }
        Ok(())
    }

    /// Recalls.SynchScheduledApptFull: each recall's scheduled date is the first future scheduled appointment with one of
    /// its trigger procedures. Not for archived patients.
    pub fn recall_synch_scheduled(&mut self, pat_num: i64) -> Result<()> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(()) };
        if pat.pat_status == PatientStatus::Archived {
            return Ok(());
        }
        self.db.execute("UPDATE recall SET DateScheduled = '0001-01-01' WHERE PatNum = ?", (pat_num,))?;
        let rows: Vec<(i64, NaiveDate)> = self.db.rows(
            "SELECT recalltrigger.RecallTypeNum, MIN(DATE(appointment.AptDateTime)) FROM procedurelog \
             INNER JOIN recalltrigger ON procedurelog.CodeNum = recalltrigger.CodeNum \
             INNER JOIN recall ON recalltrigger.RecallTypeNum = recall.RecallTypeNum AND recall.PatNum = ? \
             INNER JOIN appointment ON appointment.AptNum = procedurelog.AptNum AND appointment.PatNum = ? AND appointment.AptStatus = ? AND appointment.AptDateTime > CURDATE() \
             WHERE procedurelog.PatNum = ? GROUP BY recalltrigger.RecallTypeNum",
            (pat_num, pat_num, ApptStatus::Scheduled.0, pat_num),
        )?
        .iter()
        .map(|r| (r[0].as_i64(), r[1].as_date()))
        .collect();
        for (type_num, date) in rows {
            let d = date.format("%Y-%m-%d").to_string();
            self.db.execute("UPDATE recall SET DateScheduled = ? WHERE RecallTypeNum = ? AND PatNum = ?", (d, type_num, pat_num))?;
        }
        Ok(())
    }

    /// What the Edit Appointment window does every time it closes (FormApptEdit_FormClosing): both recall syncs.
    pub fn after_appt_window(&mut self, pat_num: i64) -> Result<()> {
        self.recall_synch(pat_num)?;
        self.recall_synch_scheduled(pat_num)
    }
}
