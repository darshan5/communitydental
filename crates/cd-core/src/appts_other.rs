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
