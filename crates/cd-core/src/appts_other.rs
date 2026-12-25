//! The Other Appointments window: a patient's appointments and the family's recall (FormApptsOther in 24.3).
use crate::format::*;
use crate::grid::{cells, Grid, GridRow};
use crate::schedule::rgb;
use crate::{Result, Session};
use cd_model::*;
use chrono::{Datelike, Local};

pub struct ApptsOther {
    pub patient: Patient,
    pub title: String,
    pub family_grid: Grid,
    pub appt_mod_note: String,
    pub fin_urgent_note: String,
    pub planned_done: bool,
    pub grid: Grid,
    /// 24.3 warns about patients who are not active.
    pub warning: Option<String>,
}

impl Session {
    /// Appointments.HasOutstandingAppts: broken, unscheduled, future or planned (not yet scheduled) appointments.
    pub fn has_outstanding_appts(&mut self, pat_num: i64) -> Result<bool> {
        let rows = self.db.query::<Appointment>(
            "SELECT * FROM appointment WHERE PatNum = ? AND (AptStatus = ? OR AptStatus = ? OR (AptStatus = ? AND AptDateTime > CURDATE()) \
             OR (AptStatus = ? AND NOT EXISTS (SELECT * FROM appointment a2 WHERE a2.PatNum = ? AND a2.NextAptNum = appointment.AptNum))) LIMIT 1",
            (pat_num, ApptStatus::Broken.0, ApptStatus::UnschedList.0, ApptStatus::Scheduled.0, ApptStatus::Planned.0, pat_num),
        )?;
        Ok(!rows.is_empty())
    }

    /// Appointments.GetUnschedApptsForPat.
    pub fn unsched_appts(&mut self, pat_num: i64) -> Result<Vec<Appointment>> {
        Ok(self.db.select::<Appointment>("WHERE PatNum = ? AND AptStatus = ? ORDER BY AptDateTime", (pat_num, ApptStatus::UnschedList.0))?)
    }

    pub fn appts_other(&mut self, pat_num: i64, show_complete_planned: bool) -> Result<ApptsOther> {
        let patient = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let today = Local::now().date_naive();
        let family = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY (PatNum <> Guarantor), Birthdate", (patient.guarantor,))?;
        let recalls = self.db.select::<Recall>(&format!("WHERE PatNum IN ({})", family.iter().map(|p| p.pat_num.to_string()).collect::<Vec<_>>().join(",")), ())?;
        let prophy: i64 = self.db.pref("RecallTypeSpecialProphy")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let perio: i64 = self.db.pref("RecallTypeSpecialPerio")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut family_grid = Grid::new("Recall for Family", &[("Family Member", 150.0), ("Age", 40.0), ("Gender", 60.0), ("Due Date", 70.0), ("Sched Date", 70.0)]);
        for p in &family {
            let mut due = cd_model::table::MIN_DATE;
            let mut sched = cd_model::table::MIN_DATE;
            let mut disabled = false;
            for r in recalls.iter().filter(|r| r.pat_num == p.pat_num && (r.recall_type_num == perio || r.recall_type_num == prophy)) {
                due = r.date_due;
                sched = r.date_scheduled;
                disabled = r.is_disabled;
            }
            let age = if p.birthdate.year() > 1880 { today.years_since(p.birthdate).unwrap_or(0).to_string() } else { "0".into() };
            let row = family_grid.add(cells([
                name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i),
                age,
                p.gender.name().to_string(),
                if disabled { "disabled".into() } else { short_date(due) },
                short_date(sched),
            ]));
            row.key = p.pat_num;
            if p.pat_num == patient.pat_num {
                row.back_color = Some(0xC0C0C0);
            }
            if !disabled && due.year() >= 1880 && due <= today {
                row.text_color = Some(crate::grid::colors::RED);
            }
        }
        let colors: Vec<Option<u32>> = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ProgNoteColors.0,))?.iter().map(|d| rgb(d.item_color)).collect();
        let color = |i: usize| colors.get(i).copied().flatten();
        let mut appts = self.db.select::<Appointment>(
            "WHERE PatNum = ? AND NOT (AptDateTime < '1880-01-01' AND AptStatus = ?) ORDER BY AptDateTime",
            (pat_num, ApptStatus::UnschedList.0),
        )?;
        let mut planned = self.db.select::<Appointment>("WHERE AptStatus = ? AND PatNum = ?", (ApptStatus::Planned.0, pat_num))?;
        planned.sort_by_key(|a| a.item_order_planned);
        let count = appts.len() as i64;
        let order: Vec<(i64, i64)> = appts.iter().enumerate().map(|(i, a)| (a.apt_num, planned.iter().find(|p| p.apt_num == a.apt_num).map_or(i as i64, |p| p.item_order_planned as i64 + count))).collect();
        appts.sort_by_key(|a| order.iter().find(|o| o.0 == a.apt_num).map_or(0, |o| o.1));
        let incomplete: Vec<&Appointment> = planned.iter().filter(|p| !appts.iter().any(|y| y.next_apt_num == p.apt_num && y.apt_status == ApptStatus::Complete)).collect();
        let planned_procs: Vec<Procedure> = if planned.is_empty() {
            vec![]
        } else {
            self.db.select::<Procedure>(&format!("WHERE PlannedAptNum IN ({})", planned.iter().map(|p| p.apt_num.to_string()).collect::<Vec<_>>().join(",")), ())?
        };
        let provs: std::collections::HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let mut grid = Grid::new("Appointments", &[("Appt Status", 100.0), ("Prov", 50.0), ("Date", 70.0), ("Time", 70.0), ("Min", 40.0), ("Procedures", 150.0), ("Notes", 320.0)]);
        for a in &appts {
            let mut row = GridRow { key: a.apt_num, tag: "Appointment".into(), ..Default::default() };
            let mut status = a.apt_status.name().to_string();
            let (mut date, mut time) = (String::new(), String::new());
            if a.apt_date_time.year() > 1880 {
                match a.apt_status {
                    ApptStatus::Planned => {
                        let mut text = "Planned ".to_string();
                        let idx = incomplete.iter().position(|p| p.apt_num == a.apt_num);
                        let procs: Vec<&Procedure> = planned_procs.iter().filter(|p| p.planned_apt_num == a.apt_num).collect();
                        let done = procs.iter().any(|p| p.proc_status == ProcStat::C);
                        let open = procs.iter().any(|p| p.proc_status != ProcStat::C);
                        if show_complete_planned {
                            text += &format!("#{}", a.item_order_planned);
                        } else if let Some(i) = idx.filter(|_| !done || open) {
                            text += &format!("#{}", i + 1);
                        } else {
                            continue;
                        }
                        if idx.is_none() || (done && !open) {
                            text += " (Complete)";
                        }
                        if appts.iter().any(|x| x.next_apt_num == a.apt_num && x.apt_status == ApptStatus::Scheduled) {
                            text += " (Scheduled)";
                        }
                        status = text;
                        (row.back_color, row.text_color) = (color(17), color(16));
                    }
                    ApptStatus::PtNote => (row.back_color, row.text_color) = (color(19), color(18)),
                    ApptStatus::PtNoteCompleted => (row.back_color, row.text_color) = (color(21), color(20)),
                    ApptStatus::Broken => {
                        date = short_date(a.apt_date_time.date());
                        time = short_time(a.apt_date_time);
                        (row.back_color, row.text_color) = (color(15), color(14));
                    }
                    ApptStatus::UnschedList => (row.back_color, row.text_color) = (color(15), color(14)),
                    _ => {
                        date = short_date(a.apt_date_time.date());
                        time = short_time(a.apt_date_time);
                        let d = a.apt_date_time.date();
                        if a.apt_date_time < today.and_time(chrono::NaiveTime::MIN) {
                            (row.back_color, row.text_color) = (color(11), color(10));
                        } else if d == today {
                            (row.back_color, row.text_color) = (color(9), color(8));
                            status = "Today".into();
                        } else {
                            (row.back_color, row.text_color) = (color(13), color(12));
                        }
                    }
                }
            }
            row.cells = cells([status, provs.get(&a.prov_num).cloned().unwrap_or_default(), date, time, (a.pattern.chars().count() * 5).to_string(), a.proc_descript.clone(), a.note.clone()]);
            grid.rows.push(row);
        }
        let warning = match patient.pat_status {
            PatientStatus::Inactive | PatientStatus::Archived | PatientStatus::Prospective => Some("Warning. Patient is not active.".to_string()),
            PatientStatus::Deceased => Some("Warning. Patient is deceased.".to_string()),
            _ => None,
        };
        Ok(ApptsOther {
            title: format!("Appointments for {}", patient_lf(&patient)),
            fin_urgent_note: family.first().map_or(String::new(), |g| g.fam_fin_urg_note.clone()),
            appt_mod_note: patient.appt_mod_note.clone(),
            planned_done: patient.planned_is_done,
            family_grid,
            grid,
            warning,
            patient,
        })
    }
}

/// What Schedule Recall / Entire Family / NOTE for Patient made (FormApptsOther's OtherResult and its lists).
#[derive(Clone, Debug, Default)]
pub struct OthersMade {
    /// The new appointments: for the pinboard, unless `scheduled` (the double-clicked spot on the book).
    pub apt_nums: Vec<i64>,
    /// StringDateJumpTo: the day the book shows for the pinboard ones.
    pub date: Option<chrono::NaiveDate>,
    /// The new appointment went on the clicked spot (OtherResult.CreateNew).
    pub scheduled: bool,
    /// A message 24.3 shows (ask to arrive early, the family's skipped members).
    pub notice: Option<String>,
}

impl Session {
    fn ao_restricted(&mut self, pat_num: i64) -> Result<bool> {
        Ok(!self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (pat_num, PatRestrict::ApptSchedule.0))?.is_empty())
    }

    /// Recalls.GetRecallProphyOrPerio: the patient's first prophy or perio recall.
    fn ao_prophy_or_perio(&mut self, pat_num: i64) -> Result<Option<Recall>> {
        let prophy: i64 = self.db.pref("RecallTypeSpecialProphy")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let perio: i64 = self.db.pref("RecallTypeSpecialPerio")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        Ok(self.db.select::<Recall>("WHERE recall.PatNum IN (?)", (pat_num,))?.into_iter().find(|r| r.recall_type_num == prophy || r.recall_type_num == perio))
    }

    fn ao_jump_date(&mut self, pat_num: i64) -> Result<chrono::NaiveDate> {
        let due = self.ao_prophy_or_perio(pat_num)?.map_or(cd_model::table::MIN_DATE, |r| r.date_due);
        Ok(if due < self.today() { self.today() } else { due })
    }

    /// Schedule Recall (butRecall_Click and MakeRecallAppointment). With a clicked spot the appointment is scheduled
    /// there; otherwise it goes to the pinboard and the book jumps to the recall's due date (today when overdue).
    pub fn others_schedule_recall(&mut self, pat_num: i64, slot: Option<(i64, chrono::NaiveDateTime)>) -> Result<OthersMade> {
        self.require(EnumPermType::AppointmentCreate)?;
        if self.ao_restricted(pat_num)? {
            return crate::fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        let pat = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("The patient no longer exists.".into()))?;
        if pat.pat_status == PatientStatus::Archived || pat.pat_status == PatientStatus::Deceased {
            return crate::fail(format!("Appointments cannot be scheduled for {} patients.", pat.pat_status.name().to_lowercase()));
        }
        let at = slot.map_or(cd_model::table::MIN_DATETIME, |s| s.1);
        let apt_num = self.create_recall_apt_at(&pat, -1, at)?;
        let mut made = OthersMade { apt_nums: vec![apt_num], ..Default::default() };
        let Some((op, _)) = slot else {
            made.date = Some(self.ao_jump_date(pat_num)?);
            return Ok(made);
        };
        let saved = self.db.select_one::<Appointment>(apt_num)?.unwrap_or_default();
        let date_previous = saved.date_t_stamp;
        let old = saved.clone();
        let mut a = saved;
        if pat.ask_to_arrive_early > 0 {
            a.date_time_asked_to_arrive = a.apt_date_time - chrono::TimeDelta::minutes(pat.ask_to_arrive_early as i64);
            made.notice = Some(format!(
                "Ask patient to arrive {} minutes early at {}.",
                pat.ask_to_arrive_early,
                crate::format::short_time(a.date_time_asked_to_arrive)
            ));
        }
        a.apt_status = ApptStatus::Scheduled;
        a.clinic_num = pat.clinic_num;
        a.op = op;
        self.assign_fields_for_operatory(&mut a)?;
        self.appt_update(&a, &old)?;
        self.try_add_per_visit(&a, old.apt_status)?;
        let user = self.user.clone();
        crate::security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentCreate, a.pat_num, &crate::format::date_time(a.apt_date_time), a.apt_num, date_previous)?;
        self.recall_synch(a.pat_num)?;
        self.recall_synch_scheduled(a.pat_num)?;
        made.scheduled = true;
        Ok(made)
    }

    /// Entire Family (butRecallFamily_Click and MakeRecallFamily): a recall appointment for each family member who
    /// has a prophy or perio recall that is not disabled or scheduled, for the pinboard.
    pub fn others_schedule_family(&mut self, pat_num: i64) -> Result<OthersMade> {
        self.require(EnumPermType::AppointmentCreate)?;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let family = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY (PatNum <> Guarantor), Birthdate", (pat.guarantor,))?;
        let prophy: i64 = self.db.pref("RecallTypeSpecialProphy")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let perio: i64 = self.db.pref("RecallTypeSpecialPerio")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let (mut already, mut no_recalls, mut restricted, mut archived) = (0, 0, 0, 0);
        let mut made = OthersMade::default();
        for p in &family {
            if self.ao_restricted(p.pat_num)? {
                restricted += 1;
                continue;
            }
            if p.pat_status == PatientStatus::Archived || p.pat_status == PatientStatus::Deceased {
                archived += 1;
                continue;
            }
            let recalls: Vec<Recall> = self
                .db
                .select::<Recall>("WHERE recall.PatNum IN (?)", (p.pat_num,))?
                .into_iter()
                .filter(|r| r.recall_type_num == perio || r.recall_type_num == prophy)
                .collect();
            if recalls.is_empty() || recalls.iter().any(|r| r.is_disabled) {
                no_recalls += 1;
                continue;
            }
            if recalls.iter().any(|r| r.date_scheduled.year() > 1880) {
                already += 1;
                continue;
            }
            match self.create_recall_apt(p, -1) {
                Ok(n) => {
                    made.apt_nums.push(n);
                    made.date = Some(self.ao_jump_date(p.pat_num)?);
                }
                Err(_) => continue,
            }
        }
        let mut msgs = vec![];
        if restricted > 0 {
            msgs.push(format!("Family members skipped due to patient restriction Appointment Scheduling: {restricted}."));
        }
        if no_recalls > 0 {
            msgs.push(format!("Family members skipped because recall disabled: {no_recalls}."));
        }
        if already > 0 {
            msgs.push(format!("Family members skipped because already scheduled: {already}."));
        }
        if archived > 0 {
            msgs.push(format!("Family members skipped because status is archived or deceased: {archived}."));
        }
        if made.apt_nums.is_empty() {
            msgs.push("There are no recall appointments to schedule.".into());
        }
        if !msgs.is_empty() {
            made.notice = Some(msgs.join("\r\n"));
        }
        Ok(made)
    }

    /// NOTE for Patient (butNote_Click): a patient note appointment, inserted at once; the Edit Appointment window
    /// opens on it as new (Cancel there deletes it, as for any new appointment).
    pub fn others_new_note(&mut self, pat_num: i64, slot: Option<(i64, chrono::NaiveDateTime)>) -> Result<i64> {
        self.require(EnumPermType::AppointmentCreate)?;
        if self.ao_restricted(pat_num)? {
            return crate::fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        let pat = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("The patient no longer exists.".into()))?;
        let mut a = Appointment { pat_num, pattern: "/X/".into(), apt_status: ApptStatus::PtNote, ..Default::default() };
        if pat.date_first_visit.year() < 1880 {
            let complete = self.db.rows("SELECT COUNT(*) FROM procedurelog WHERE PatNum = ? AND ProcStatus = 2", (pat_num,))?;
            if complete.first().map_or(0, |r| r[0].as_i64()) == 0 {
                a.is_new_patient = true;
            }
        }
        a.prov_num = if pat.pri_prov == 0 { self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0) } else { pat.pri_prov };
        a.prov_hyg = pat.sec_prov;
        a.clinic_num = pat.clinic_num;
        a.time_locked = self.db.pref("AppointmentTimeIsLocked")?.as_deref() == Some("1");
        if let Some((op, at)) = slot {
            a.apt_date_time = at;
            a.op = op;
        }
        // Appointments.Insert.
        if a.confirmed == 0 {
            a.confirmed = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder LIMIT 1", (DefCat::ApptConfirmed.0,))?.first().map_or(0, |d| d.def_num);
        }
        if a.prov_num == 0 {
            a.prov_num = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |p| p.prov_num);
        }
        a.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut a)?;
        let saved = self.db.select_one::<Appointment>(a.apt_num)?.unwrap_or_else(|| a.clone());
        self.history_entry(&saved, HistAppointmentAction::Created)?;
        Ok(a.apt_num)
    }
}
