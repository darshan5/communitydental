//! The Appointments module's right-hand panel (ControlAppt's panelCalendar and tabControl): the waiting room, the
//! provider and employee schedules for the day, the lab summary, daily production and its goal, the confirmation
//! status list and the reminder tasks.
use crate::{security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta};

/// One waiting room row (Appointments.GetPeriodWaitingRoomTable).
#[derive(Clone, Debug, PartialEq)]
pub struct WaitRow {
    /// patName (Patient.GetNameLF with LName, FName and Preferred), FName and LName.
    pub pat_name: String,
    pub f_name: String,
    pub l_name: String,
    /// How long the patient had waited when the table was read, in seconds.
    pub wait_secs: i64,
    pub op_num: i64,
}

/// A provider or employee schedule row: the name (blank for an employee's second schedule), "h:mm-h:mm", the note.
#[derive(Clone, Debug, PartialEq)]
pub struct SchedRow {
    pub name: String,
    pub schedule: String,
    pub note: String,
}

/// A reminder row (SetReminderGridRow): the status column's image index ("1" done, "2" viewed, "4" new), the
/// description, and the priority's color.
#[derive(Clone, Debug, PartialEq)]
pub struct ReminderRow {
    pub task_num: i64,
    pub status: String,
    pub text: String,
    pub color: Option<u32>,
}

/// TimeSpan → DateTime.ToString("h:mm").
fn hmm(t: TimeDelta) -> String {
    let m = t.num_minutes().rem_euclid(24 * 60);
    let h = (m / 60) % 12;
    format!("{}:{:02}", if h == 0 { 12 } else { h }, m % 60)
}

/// DateTime.ToString("H:mm:ss") of a number of seconds after midnight.
pub fn wait_text(secs: i64) -> String {
    let s = secs.rem_euclid(24 * 3600);
    format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

impl Session {
    /// Appointments.GetPeriodWaitingRoomTable(DateTime.Now): today's scheduled or complete appointments whose patient
    /// arrived today and is not yet seated or dismissed, by appointment time.
    pub fn waiting_room(&mut self, now: NaiveDateTime) -> Result<Vec<WaitRow>> {
        let today = now.date().format("%Y-%m-%d").to_string();
        let rows = self.db.rows(
            "SELECT DateTimeArrived,LName,FName,Preferred,Op FROM appointment JOIN patient ON appointment.PatNum=patient.PatNum \
             WHERE DATE(AptDateTime) = ? AND DateTimeArrived > ? AND DateTimeArrived < NOW() AND DATE(DateTimeArrived)=DATE(AptDateTime) \
             AND TIME(DateTimeSeated) = 0 AND TIME(DateTimeDismissed) = 0 AND AptStatus IN (2,1) ORDER BY AptDateTime",
            (today.clone(), today),
        )?;
        let now_secs = now.time().signed_duration_since(chrono::NaiveTime::MIN).num_seconds();
        Ok(rows
            .iter()
            .map(|r| {
                let arrived = val_dt(&r[0]).map(|d| d.time().signed_duration_since(chrono::NaiveTime::MIN).num_seconds()).unwrap_or(0);
                WaitRow {
                    pat_name: name_lf_null_mi(&r[1].as_str(), &r[2].as_str(), &r[3].as_str()),
                    f_name: r[2].as_str(),
                    l_name: r[1].as_str(),
                    wait_secs: now_secs - arrived,
                    op_num: r[4].as_i64(),
                }
            })
            .collect())
    }

    /// FillWaitingRoom's name for the view (ApptView.WaitingRmName; the none view is Last, First).
    pub fn waiting_name(row: &WaitRow, how: EnumWaitingRmName) -> String {
        match how {
            EnumWaitingRmName::FirstLastI => format!("{}, {}", row.f_name, row.l_name.chars().next().map(String::from).unwrap_or_default()),
            EnumWaitingRmName::First => row.f_name.clone(),
            _ => format!("{}, {}", row.l_name, row.f_name),
        }
    }

    /// The operatories FillWaitingRoom keeps: WaitingRoomFilterByView (today's operatories in the view), then the
    /// clinic's operatories with clinics on and a clinic chosen. None keeps every row.
    pub fn waiting_room_ops(&mut self, view: Option<i64>, today: NaiveDate) -> Result<(Option<Vec<i64>>, Option<Vec<i64>>)> {
        let by_view = if self.db.pref("WaitingRoomFilterByView")?.as_deref() == Some("1") {
            Some(self.schedule(today, view)?.columns.iter().map(|c| c.op_num).collect())
        } else {
            None
        };
        let by_clinic = if crate::clinics::enabled(&mut self.db)? && crate::clinics::current() != 0 {
            Some(self.db.select::<Operatory>("WHERE ClinicNum = ? AND IsHidden = 0", (crate::clinics::current(),))?.iter().map(|o| o.operatory_num).collect())
        } else {
            None
        };
        Ok((by_view, by_clinic))
    }

    /// The view's WaitingRmName (Last, First for the none view).
    pub fn waiting_name_style(&mut self, view: i64) -> Result<EnumWaitingRmName> {
        Ok(self.db.select_one::<ApptView>(view)?.map_or(EnumWaitingRmName::LastFirst, |v| v.waiting_rm_name))
    }

    /// Schedules.GetPeriodProviderSchedTable for one day (empty for a week): the provider schedules of the clinic's
    /// providers (every visible provider without clinics), in provider order.
    pub fn prov_sched_rows(&mut self, start: NaiveDate, end: NaiveDate) -> Result<Vec<SchedRow>> {
        if start != end {
            return Ok(vec![]);
        }
        let provs: Vec<Provider> = if crate::clinics::enabled(&mut self.db)? {
            crate::clinics_setup::provs_for_clinic(&mut self.db, crate::clinics::current())?
        } else {
            self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?
        };
        if provs.is_empty() {
            return Ok(vec![]);
        }
        let order: Vec<i64> = provs.iter().map(|p| p.prov_num).collect();
        let mut scheds: Vec<Schedule> = self
            .db
            .select::<Schedule>("WHERE SchedDate = ? AND SchedType = ? ORDER BY ScheduleNum", (start.format("%Y-%m-%d").to_string(), ScheduleType::Provider.0))?
            .into_iter()
            .filter(|s| order.contains(&s.prov_num))
            .collect();
        scheds.sort_by_key(|s| order.iter().position(|p| *p == s.prov_num).unwrap_or(usize::MAX));
        let all = self.db.select::<Provider>("", ())?;
        Ok(scheds
            .iter()
            .map(|s| SchedRow {
                name: all.iter().find(|p| p.prov_num == s.prov_num).map(|p| p.abbr.clone()).unwrap_or_default(),
                schedule: format!("{}-{}", hmm(s.start_time), hmm(s.stop_time)),
                note: s.note.clone(),
            })
            .collect())
    }

    /// Schedules.GetPeriodEmployeeSchedTable for one day (empty for a week): visible employees' schedules (ignoring
    /// notes), the first name only on an employee's first row.
    pub fn emp_sched_rows(&mut self, start: NaiveDate, end: NaiveDate) -> Result<Vec<SchedRow>> {
        if start != end {
            return Ok(vec![]);
        }
        let mut sql = format!(
            "SELECT employee.EmployeeNum,StartTime,StopTime,FName,Note,schedule.ScheduleNum,LName FROM employee \
             INNER JOIN schedule ON schedule.EmployeeNum=employee.EmployeeNum WHERE SchedType={} AND SchedDate='{}' \
             AND StopTime>'00:00:00' AND employee.IsHidden=0 ",
            ScheduleType::Employee.0,
            start.format("%Y-%m-%d")
        );
        if crate::clinics::enabled(&mut self.db)? {
            let emps = crate::clinics_setup::emps_for_clinic(&mut self.db, crate::clinics::current(), false, false)?;
            if emps.is_empty() {
                return Ok(vec![]);
            }
            sql += &format!("AND employee.EmployeeNum IN ({}) ", emps.iter().map(|e| e.employee_num.to_string()).collect::<Vec<_>>().join(","));
        }
        sql += "GROUP BY schedule.ScheduleNum ORDER BY FName,LName,employee.EmployeeNum,StartTime";
        let rows = self.db.rows(&sql, ())?;
        let mut out: Vec<SchedRow> = vec![];
        let mut last_emp = 0;
        for r in rows {
            let name = if out.is_empty() || r[0].as_i64() != last_emp { r[3].as_str() } else { String::new() };
            last_emp = r[0].as_i64();
            out.push(SchedRow { name, schedule: format!("{}-{}", hmm(val_td(&r[1])), hmm(val_td(&r[2]))), note: r[4].as_str() });
        }
        Ok(out)
    }

    /// LabCases.GetForPeriod and FillLab: "All Received", or how many cases for the period's scheduled, complete or ASAP
    /// appointments are neither received nor checked (the clinic's operatories with clinics on and a clinic chosen).
    pub fn lab_summary(&mut self, start: NaiveDate, end: NaiveDate) -> Result<(String, bool)> {
        let mut sql = format!(
            "SELECT labcase.* FROM labcase,appointment WHERE labcase.AptNum=appointment.AptNum \
             AND (appointment.AptStatus=1 OR appointment.AptStatus=2 OR appointment.AptStatus=4) \
             AND AptDateTime >= '{}' AND AptDateTime < '{}'",
            start.format("%Y-%m-%d"),
            (end + TimeDelta::days(1)).format("%Y-%m-%d")
        );
        if crate::clinics::enabled(&mut self.db)? && crate::clinics::current() > 0 {
            let ops: Vec<String> = self.db.select::<Operatory>("WHERE ClinicNum = ? AND IsHidden = 0", (crate::clinics::current(),))?.iter().map(|o| o.operatory_num.to_string()).collect();
            if ops.is_empty() {
                return Ok(("All Received".into(), false));
            }
            sql += &format!(" AND Op IN ({})", ops.join(","));
        }
        let cases = self.db.query::<LabCase>(&sql, ())?;
        let not_rec = cases.iter().filter(|c| c.date_time_checked.year() <= 1880 && c.date_time_recd.year() <= 1880).count();
        Ok(if not_rec == 0 { ("All Received".into(), false) } else { (format!("{not_rec} NOT RECEIVED"), true) })
    }

    /// FillProduction: blank unless the view shows Production or NetProduction; otherwise the gross production of the
    /// period's scheduled and complete appointments in the view's operatories (ApptModuleProductionUsesOps) or on its
    /// provider bars, as "c0", with ", net:" and the net amount when they differ.
    pub fn daily_production(&mut self, view: i64, ops: &[i64], provs: &[i64], start: NaiveDate, end: NaiveDate) -> Result<String> {
        if !self.view_shows_production(view)? {
            return Ok(String::new());
        }
        let by_ops = self.db.pref("ApptModuleProductionUsesOps")?.as_deref() == Some("1");
        let adj_in_prod = self.db.pref("ApptModuleAdjustmentsInProd")?.as_deref() == Some("1");
        let clinic = if crate::clinics::enabled(&mut self.db)? { crate::clinics::current() } else { 0 };
        let appts = self.db.select::<Appointment>(
            "WHERE AptDateTime >= ? AND AptDateTime < ? AND AptStatus IN (1,2,5,7,8)",
            (start.format("%Y-%m-%d").to_string(), (end + TimeDelta::days(1)).format("%Y-%m-%d").to_string()),
        )?;
        let mut gross = 0.0f64;
        let mut net = 0.0f64;
        for a in appts {
            let in_view = if by_ops {
                ops.contains(&a.op)
            } else if a.is_hygiene && a.prov_hyg != 0 {
                provs.contains(&a.prov_hyg)
            } else {
                provs.contains(&a.prov_num)
            };
            if !in_view || !(a.apt_status == ApptStatus::Scheduled || a.apt_status == ApptStatus::Complete) {
                continue;
            }
            if clinic != 0 && clinic != a.clinic_num {
                continue;
            }
            let (p, n) = self.appt_production(a.apt_num, adj_in_prod)?;
            gross += p;
            net += n;
        }
        let mut s = c0(gross);
        if (gross - net).abs() > 1e-9 {
            s += &format!(", net:{}", c0(net));
        }
        Ok(s)
    }

    /// The view's appointment rows include Production or NetProduction (the none view's do not).
    fn view_shows_production(&mut self, view: i64) -> Result<bool> {
        if view == 0 {
            return Ok(false);
        }
        Ok(!self
            .db
            .select::<ApptViewItem>("WHERE ApptViewNum = ? AND OpNum = 0 AND ProvNum = 0 AND ElementDesc IN ('Production','NetProduction')", (view,))?
            .is_empty())
    }

    /// Appointments.GetPeriodApptsTable's productionVal and netProductionVal for one appointment: its C, TP and TPi
    /// procedures' fees less capitation write-offs; net also less PPO write-offs (plus adjustments less discounts with
    /// ApptModuleAdjustmentsInProd).
    fn appt_production(&mut self, apt_num: i64, adj_in_prod: bool) -> Result<(f64, f64)> {
        let rows = self.db.rows(
            "SELECT ProcFee*(UnitQty+BaseUnits) ProcFee,\
             SUM(CASE WHEN claimproc.Status IN(8,7) THEN 0 WHEN claimproc.ClaimNum>0 THEN claimproc.WriteOff WHEN WriteOffEstOverride!=-1 THEN WriteOffEstOverride WHEN WriteOffEst!=-1 THEN WriteOffEst ELSE 0 END) writeoffPPO,\
             SUM(CASE WHEN claimproc.Status NOT IN(8,7) THEN 0 WHEN claimproc.ClaimNum>0 THEN claimproc.WriteOff WHEN WriteOffEstOverride!=-1 THEN WriteOffEstOverride WHEN WriteOffEst!=-1 THEN WriteOffEst ELSE 0 END) writeoffCap,\
             procedurelog.ProcNum,procedurelog.ProcStatus,procedurelog.Discount,procedurelog.DiscountPlanAmt \
             FROM procedurelog LEFT JOIN claimproc ON claimproc.ProcNum=procedurelog.ProcNum AND claimproc.Status NOT IN (5,2) \
             WHERE ProcNumLab=0 AND AptNum!=0 AND AptNum IN (?) GROUP BY procedurelog.ProcNum",
            (apt_num,),
        )?;
        let has_discount_plan = !self.db.rows("SELECT 1 FROM discountplansub JOIN appointment ON appointment.PatNum=discountplansub.PatNum WHERE appointment.AptNum=? LIMIT 1", (apt_num,))?.is_empty();
        let num = |v: &cd_model::table::Val| v.as_f64();
        let (mut prod, mut wo, mut adj, mut disc, mut dplan) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for r in rows {
            let stat: i64 = r[4].as_i64();
            // C, TP and TPi.
            if ![2, 1, 8].contains(&stat) {
                continue;
            }
            prod += num(&r[0]) - num(&r[2]);
            wo += num(&r[1]);
            if adj_in_prod {
                adj += self.db.rows("SELECT IFNULL(SUM(AdjAmt),0) FROM adjustment WHERE ProcNum = ?", (r[3].as_i64(),))?[0][0].as_f64();
            }
            if stat != 2 {
                disc += num(&r[5]);
                let dp = num(&r[6]);
                if has_discount_plan && dp >= 0.0 {
                    dplan += dp;
                }
            }
        }
        let mut net = prod - wo;
        if adj_in_prod {
            net += adj - disc - dplan;
        }
        Ok((prod, net))
    }

    /// FillProductionGoal: blank unless the view shows production; otherwise the hourly goal of each provider times
    /// the hours scheduled (Providers.GetProductionGoalForProviders), as "c0".
    pub fn daily_production_goal(&mut self, view: i64, start: NaiveDate, end: NaiveDate) -> Result<String> {
        if !self.view_shows_production(view)? {
            return Ok(String::new());
        }
        let by_ops = self.db.pref("ApptModuleProductionUsesOps")?.as_deref() == Some("1");
        let (provs, ops) = if by_ops { (vec![], self.ops_for_view(view)?) } else { (self.provs_for_view(view)?, vec![]) };
        let hours = self.hours_sched_for_provs(&provs, &ops, start, end)?;
        let all = self.db.select::<Provider>("", ())?;
        let mut amt = 0.0;
        for (prov, h) in hours {
            if let Some(p) = all.iter().find(|p| p.prov_num == prov) {
                amt += h * p.hourly_prod_goal_amt;
            }
        }
        Ok(c0(amt))
    }

    /// ApptViewItems.GetOpsForView.
    fn ops_for_view(&mut self, view: i64) -> Result<Vec<i64>> {
        if view == 0 {
            let clinics_on = crate::clinics::enabled(&mut self.db)?;
            let cur = crate::clinics::current();
            return Ok(self.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.iter().filter(|o| !clinics_on || cur == 0 || o.clinic_num == cur).map(|o| o.operatory_num).collect());
        }
        Ok(self.db.select::<ApptViewItem>("WHERE ApptViewNum = ? AND OpNum != 0", (view,))?.iter().map(|i| i.op_num).collect())
    }

    /// ApptViewItems.GetProvsForView: the view's providers, or for the none view the visible operatories' dentists then
    /// hygienists.
    fn provs_for_view(&mut self, view: i64) -> Result<Vec<i64>> {
        if view == 0 {
            let clinics_on = crate::clinics::enabled(&mut self.db)?;
            let cur = crate::clinics::current();
            let ops: Vec<Operatory> = self.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().filter(|o| !clinics_on || cur == 0 || o.clinic_num == cur).collect();
            let mut out: Vec<i64> = ops.iter().filter(|o| o.prov_dentist != 0).map(|o| o.prov_dentist).collect();
            out.extend(ops.iter().filter(|o| o.prov_hygienist != 0).map(|o| o.prov_hygienist));
            let mut seen = vec![];
            out.retain(|p| if seen.contains(p) { false } else { seen.push(*p); true });
            return Ok(out);
        }
        Ok(self.db.select::<ApptViewItem>("WHERE ApptViewNum = ? AND ProvNum != 0", (view,))?.iter().map(|i| i.prov_num).collect())
    }

    /// Schedules.GetHoursSchedForProvsInRange: each provider's open schedule hours in the range, overlapping and
    /// touching schedules on a day counted once (GetProvSchedsForProductionGoals).
    fn hours_sched_for_provs(&mut self, provs: &[i64], ops: &[i64], start: NaiveDate, end: NaiveDate) -> Result<Vec<(i64, f64)>> {
        let mut sql = "SELECT schedule.* FROM schedule ".to_string();
        if !ops.is_empty() {
            sql += &format!("INNER JOIN scheduleop ON scheduleop.ScheduleNum=schedule.ScheduleNum AND OperatoryNum IN({}) ", ops.iter().map(|o| o.to_string()).collect::<Vec<_>>().join(","));
        }
        sql += &format!(
            "WHERE SchedType={} AND Status={} AND SchedDate BETWEEN '{}' AND '{}' ",
            ScheduleType::Provider.0,
            SchedStatus::Open.0,
            start.format("%Y-%m-%d"),
            end.format("%Y-%m-%d")
        );
        if !provs.is_empty() {
            sql += &format!("AND ProvNum IN ({}) ", provs.iter().map(|o| o.to_string()).collect::<Vec<_>>().join(","));
        }
        sql += "ORDER BY SchedDate,ProvNum,StartTime";
        let scheds = self.db.query::<Schedule>(&sql, ())?;
        let mut order: Vec<i64> = vec![];
        for s in &scheds {
            if !order.contains(&s.prov_num) {
                order.push(s.prov_num);
            }
        }
        let mut out: Vec<(i64, f64)> = vec![];
        for prov in order {
            let list: Vec<&Schedule> = scheds.iter().filter(|s| s.prov_num == prov).collect();
            let mut mark: Option<(NaiveDate, TimeDelta)> = None;
            for s in &list {
                if mark.is_some_and(|(d, t)| s.sched_date == d && s.stop_time <= t) {
                    continue;
                }
                // GetEndTimeForProvSchedStartTime: the day's schedules by start, extended while contiguous.
                let mut day: Vec<&&Schedule> = list.iter().filter(|x| x.sched_date == s.sched_date).collect();
                day.sort_by_key(|x| x.start_time);
                let mut stop = s.stop_time;
                for x in day {
                    if x.start_time > stop {
                        break;
                    }
                    if x.stop_time > stop {
                        stop = x.stop_time;
                    }
                }
                mark = Some((s.sched_date, stop));
                let hours = (stop - s.start_time).num_seconds() as f64 / 3600.0;
                match out.iter_mut().find(|(p, _)| *p == prov) {
                    Some(e) => e.1 += hours,
                    None => out.push((prov, hours)),
                }
            }
        }
        Ok(out)
    }

    /// The confirmation statuses listConfirmed shows (Defs.GetDefsForCategory(ApptConfirmed, true)).
    pub fn confirm_statuses(&mut self) -> Result<Vec<(i64, String)>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ApptConfirmed.0,))?.into_iter().map(|d| (d.def_num, d.item_value)).collect())
    }

    /// ListConfirmed_MouseDown: Appointments.SetConfirmed, then the log entry when the status changed. Err when the
    /// appointment is gone ("Patient appointment was removed.").
    pub fn appt_panel_set_confirmed(&mut self, apt_num: i64, def_num: i64) -> Result<()> {
        let Some(old) = self.db.select_one::<Appointment>(apt_num)? else { return crate::fail("Patient appointment was removed.") };
        self.set_confirmed(&old, def_num)?;
        if def_num != old.confirmed {
            let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Def>(n)?.filter(|d| d.category == DefCat::ApptConfirmed).map(|d| d.item_name).unwrap_or_default()) };
            let text = format!("Appointment confirmation status changed from {} to {} from the appointment module.", name(self, old.confirmed)?, name(self, def_num)?);
            let user = self.user.clone();
            security_log::write_full(&mut self.db, &user, EnumPermType::ApptConfirmStatusEdit, old.pat_num, &text, apt_num, old.date_t_stamp)?;
        }
        Ok(())
    }

    /// Appointments.SetConfirmed: the status, and the arrived, seated or dismissed time when the status is that
    /// trigger; callback alerts go unless the status is the declined one; the appointment signals and a history entry.
    pub fn set_confirmed(&mut self, appt: &Appointment, def_num: i64) -> Result<()> {
        let pref = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        let now = crate::tasks_edit::client_now();
        let mut sql = "UPDATE appointment SET Confirmed=?".to_string();
        if pref(self, "AppointmentTimeArrivedTrigger")? == def_num {
            sql += ",DateTimeArrived=?";
        } else if pref(self, "AppointmentTimeSeatedTrigger")? == def_num {
            sql += ",DateTimeSeated=?";
        } else if pref(self, "AppointmentTimeDismissedTrigger")? == def_num {
            sql += ",DateTimeDismissed=?";
        } else {
            sql += ",Confirmed=Confirmed+0*?";
        }
        sql += " WHERE AptNum=?";
        self.db.execute(&sql, (def_num, now.format("%Y-%m-%d %H:%M:%S").to_string(), appt.apt_num))?;
        if def_num != pref(self, "ApptEConfirmStatusDeclined")? {
            self.delete_callback_alerts(appt.apt_num)?;
        }
        let mut n = appt.clone();
        n.confirmed = def_num;
        self.set_invalid_appt(&n, &n)?;
        self.history_entry_for(appt.apt_num, HistAppointmentAction::Changed)?;
        Ok(())
    }

    /// RefreshReminders: the reminder tasks entered by today, oldest first, as SetReminderGridRow fills them.
    pub fn reminder_rows(&mut self, reminders: &[(Task, bool)], today: NaiveDate) -> Result<Vec<ReminderRow>> {
        let mut list: Vec<&(Task, bool)> = reminders.iter().filter(|(t, _)| t.date_time_entry.date() <= today).collect();
        list.sort_by_key(|(t, _)| t.date_time_entry);
        let tracked = self.db.pref("TasksNewTrackedByUser")?.as_deref() == Some("1");
        let short = |d: NaiveDate| d.format("%-m/%-d/%Y").to_string();
        let mut out = vec![];
        for (t, unread) in list {
            let mut date = String::new();
            if t.date_task.year() > 1880 {
                if t.date_type == TaskDateType::Day {
                    date += &format!("{} - ", short(t.date_task));
                } else if t.date_type == TaskDateType::Week {
                    date += &format!("Week of {} - ", short(t.date_task));
                } else if t.date_type == TaskDateType::Month {
                    date += &format!("{} - ", t.date_task.format("%B"));
                }
            } else if t.date_time_entry.year() > 1880 {
                date += &format!("{} {} - ", short(t.date_time_entry.date()), t.date_time_entry.format("%-I:%M %p"));
            }
            let mut obj = String::new();
            if t.task_status == TaskStatusEnum::Done {
                obj = format!("Done:{} - ", short(t.date_time_finished.date()));
            }
            if t.object_type == TaskObjectType::Patient {
                if t.key_num != 0 {
                    let p = self.db.select_one::<Patient>(t.key_num)?.unwrap_or_default();
                    obj += &format!("{} - ", crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i));
                }
            } else if t.object_type == TaskObjectType::Appointment && t.key_num != 0 {
                if let Some(a) = self.db.select_one::<Appointment>(t.key_num)? {
                    let p = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
                    obj = format!(
                        "{}  {}  {}  {} - ",
                        crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i),
                        a.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p"),
                        a.proc_descript,
                        a.note
                    );
                }
            }
            if !t.descript.starts_with("==") && t.user_num != 0 {
                let name = self.db.select_one::<Userod>(t.user_num)?.map(|u| u.user_name).unwrap_or_default();
                obj += &format!("{name} - ");
            }
            let status = if tracked {
                if t.task_status == TaskStatusEnum::Done {
                    "1"
                } else if *unread {
                    "4"
                } else {
                    "2"
                }
            } else if t.task_status == TaskStatusEnum::New {
                "4"
            } else if t.task_status == TaskStatusEnum::Viewed {
                "2"
            } else {
                "1"
            };
            let color = self.db.select_one::<Def>(t.priority_def_num)?.filter(|d| d.category == DefCat::TaskPriorities).and_then(|d| crate::schedule::rgb(d.item_color));
            out.push(ReminderRow { task_num: t.task_num, status: status.into(), text: format!("{date}{obj}{}", t.descript), color });
        }
        Ok(out)
    }
}

/// A DATETIME column, typed or as text.
fn val_dt(v: &cd_model::table::Val) -> Option<NaiveDateTime> {
    match v {
        cd_model::table::Val::DateTime(d) => Some(*d),
        cd_model::table::Val::Date(d) => d.and_hms_opt(0, 0, 0),
        other => NaiveDateTime::parse_from_str(other.as_str().trim(), "%Y-%m-%d %H:%M:%S").ok(),
    }
}

/// A TIME column, typed or as text ("08:00:00").
fn val_td(v: &cd_model::table::Val) -> TimeDelta {
    match v {
        cd_model::table::Val::Time(t) => *t,
        other => {
            let p: Vec<i64> = other.as_str().split(':').map(|x| x.trim().parse().unwrap_or(0)).collect();
            TimeDelta::seconds(p.first().copied().unwrap_or(0) * 3600 + p.get(1).copied().unwrap_or(0) * 60 + p.get(2).copied().unwrap_or(0))
        }
    }
}

/// decimal.ToString("c0") (en-US): "$1,235", "($5)" for a negative amount; halves away from zero.
fn c0(v: f64) -> String {
    let r = (v.abs() + 1e-9).round() as i64;
    let digits = r.to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    if v < 0.0 && r != 0 {
        format!("(${grouped})")
    } else {
        format!("${grouped}")
    }
}

/// Patient.GetNameLF with MiddleI null (the waiting room's Patient has only LName, FName and Preferred): the comma
/// always, and a space at the end.
fn name_lf_null_mi(l: &str, f: &str, preferred: &str) -> String {
    let mut n = l.to_string() + ",";
    if !preferred.is_empty() {
        n += &format!(" '{preferred}'");
    }
    if !f.is_empty() {
        if !n.ends_with(' ') {
            n.push(' ');
        }
        n += f;
    }
    if !n.is_empty() && !n.ends_with(' ') {
        n.push(' ');
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(hmm(TimeDelta::minutes(8 * 60)), "8:00");
        assert_eq!(hmm(TimeDelta::minutes(13 * 60 + 5)), "1:05");
        assert_eq!(hmm(TimeDelta::minutes(0)), "12:00");
        assert_eq!(wait_text(3725), "1:02:05");
        assert_eq!(c0(1234.5), "$1,235");
        assert_eq!(c0(0.0), "$0");
        assert_eq!(c0(-5.0), "($5)");
        assert_eq!(c0(1_000_000.0), "$1,000,000");
    }
}
