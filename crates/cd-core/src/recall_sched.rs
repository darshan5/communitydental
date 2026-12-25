//! Lists > Recall: Sched Patient and Sched Family (FormRecallList.butSched_Click, SchedPatRecall, SchedFamRecall), with
//! AppointmentL.CreateRecallApt and Appointments.FillAppointmentForRecall: an appointment with the recall's procedures,
//! no time yet (unscheduled list, minimum date), for the pinboard.
use crate::recall_list::RecallListView;
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate};

/// What Sched Patient / Sched Family made: the appointments for the pinboard, the day the book should show, and a
/// notice to show (24.3's message boxes that don't stop the scheduling).
#[derive(Clone, Debug, Default)]
pub struct RecallSched {
    pub apt_nums: Vec<i64>,
    pub date: Option<NaiveDate>,
    pub notice: Option<String>,
    /// The grid is filled again (24.3's FillCurGrid on the refusal paths).
    pub refill: bool,
}

impl Session {
    fn rs_pref_long(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|s| s.trim().parse().ok()).unwrap_or(0))
    }

    /// butSched_Click for the recall grid: the permission, one row, then SchedPatRecall or SchedFamRecall.
    pub fn recall_sched(&mut self, v: &RecallListView, selected: &[usize], family: bool) -> Result<RecallSched> {
        self.require(EnumPermType::AppointmentCreate)?;
        if selected.is_empty() {
            if v.rows.is_empty() {
                return Ok(RecallSched::default());
            }
            return fail("Please select a patient first.");
        }
        if selected.len() > 1 {
            return fail("Please select only one patient first.");
        }
        let Some(row) = v.rows.get(selected[0]).cloned() else { return Ok(RecallSched::default()) };
        let pat_num = row.pat_num;
        let mut out = RecallSched::default();
        if family {
            let recall = self.db.select_one::<Recall>(row.recall_num)?;
            let (prophy, perio) = (self.rs_pref_long("RecallTypeSpecialProphy")?, self.rs_pref_long("RecallTypeSpecialPerio")?);
            if !recall.is_some_and(|r| r.recall_type_num == prophy || r.recall_type_num == perio) {
                return fail("Only recall types of Prophy or Perio can be scheduled for families.");
            }
            let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
            let fam = self.db.select::<Patient>(
                "WHERE Guarantor = ? ORDER BY CASE WHEN Guarantor != PatNum THEN 1 ELSE 0 END, Birthdate",
                (pat.guarantor,),
            )?;
            let nums: Vec<String> = fam.iter().map(|p| p.pat_num.to_string()).collect();
            let recalls = if nums.is_empty() { vec![] } else { self.db.select::<Recall>(&format!("WHERE recall.PatNum IN ({})", nums.join(",")), ())? };
            let mut restricted = 0;
            let mut refresh = false;
            let mut made: Vec<(i64, NaiveDate)> = vec![];
            for p in &fam {
                if self.rs_restricted(p.pat_num)? {
                    restricted += 1;
                    continue;
                }
                if recalls.iter().any(|r| r.pat_num == p.pat_num && (r.recall_type_num == prophy || r.recall_type_num == perio) && r.date_scheduled.year() > 1880) {
                    refresh = true;
                    continue;
                }
                let Some(recall) = recalls.iter().find(|r| r.pat_num == p.pat_num).cloned() else { continue };
                match self.create_recall_apt(p, -1) {
                    Ok(apt_num) => made.push((apt_num, recall.date_due)),
                    Err(_) => continue,
                }
            }
            if restricted > 0 {
                out.notice = Some(format!("Family members skipped due to patient restriction Appointment Scheduling: {restricted}."));
            }
            if made.is_empty() {
                let msg = "No recall is due.".to_string();
                out.notice = Some(match out.notice.take() {
                    Some(n) => format!("{n}\r\n{msg}"),
                    None => msg,
                });
                out.refill = refresh;
                return Ok(out);
            }
            out.apt_nums = made.iter().map(|m| m.0).collect();
            let last = made.last().unwrap().1;
            out.date = Some(if last >= self.today() { last } else { self.today() });
            out.refill = true;
            return Ok(out);
        }
        // SchedPatRecall.
        let prophy = self.rs_pref_long("RecallTypeSpecialProphy")?;
        let perio = self.rs_pref_long("RecallTypeSpecialPerio")?;
        let recalls = self.db.select::<Recall>("WHERE recall.PatNum IN (?)", (pat_num,))?;
        if recalls.iter().any(|r| (r.recall_type_num == prophy || r.recall_type_num == perio) && r.date_scheduled.year() > 1880) {
            out.notice = Some("Recall has already been scheduled.".into());
            out.refill = true;
            return Ok(out);
        }
        if self.rs_restricted(pat_num)? {
            return fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        let pat = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("The patient no longer exists.".into()))?;
        let recall = self.db.select_one::<Recall>(row.recall_num)?;
        let apt_num = self.create_recall_apt(&pat, row.recall_num)?;
        let due = recall.map_or(cd_model::table::MIN_DATE, |r| r.date_due);
        out.apt_nums = vec![apt_num];
        out.date = Some(if due >= self.today() { due } else { self.today() });
        out.refill = true;
        Ok(out)
    }

    fn rs_restricted(&mut self, pat_num: i64) -> Result<bool> {
        Ok(!self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (pat_num, PatRestrict::ApptSchedule.0))?.is_empty())
    }

    /// AppointmentL.CreateRecallApt (recall_num -1: the patient's first prophy or perio recall, if not disabled).
    pub fn create_recall_apt(&mut self, pat: &Patient, recall_num: i64) -> Result<i64> {
        self.create_recall_apt_at(pat, recall_num, cd_model::table::MIN_DATETIME)
    }

    /// CreateRecallApt with dateAppt: the appointment's time (and so its procedures' date) when given.
    pub fn create_recall_apt_at(&mut self, pat: &Patient, recall_num: i64, date_appt: chrono::NaiveDateTime) -> Result<i64> {
        let recalls = self.db.select::<Recall>("WHERE recall.PatNum IN (?)", (pat.pat_num,))?;
        let (prophy, perio) = (self.rs_pref_long("RecallTypeSpecialProphy")?, self.rs_pref_long("RecallTypeSpecialPerio")?);
        let recall = if recall_num > 0 {
            self.db.select_one::<Recall>(recall_num)?
        } else {
            let mut found = None;
            for r in &recalls {
                if r.recall_type_num == perio || r.recall_type_num == prophy {
                    if !r.is_disabled {
                        found = Some(r.clone());
                    }
                    break;
                }
            }
            found
        };
        let Some(recall) = recall else { return fail("No special type recall is due.") };
        if recall.date_scheduled > self.today() {
            return fail(format!("Recall has already been scheduled for {}", crate::format::short_date(recall.date_scheduled)));
        }
        let procs = self.recall_type_procs(recall.recall_type_num)?;
        self.fill_appointment_for_recall(&recall, &recalls, pat, procs, date_appt)
    }

    /// RecallTypes.GetProcs.
    fn recall_type_procs(&mut self, recall_type_num: i64) -> Result<Vec<String>> {
        let t = self.db.select_one::<RecallType>(recall_type_num)?;
        Ok(match t {
            Some(t) if !t.procedures.is_empty() => t.procedures.split(',').map(|s| s.to_string()).collect(),
            _ => vec![],
        })
    }

    /// Recalls.GetRecallTimePattern (the procedure list may be replaced by the child prophy's or added to).
    fn recall_time_pattern(&mut self, recall: &Recall, recalls: &[Recall], pat: &Patient, procs: &mut Vec<String>) -> Result<String> {
        let types = self.db.select::<RecallType>("ORDER BY RecallTypeNum", ())?;
        let pattern_of = |n: i64| types.iter().find(|t| t.recall_type_num == n).map_or(String::new(), |t| t.time_pattern.clone());
        let mut pattern = pattern_of(recall.recall_type_num);
        if !recall.time_pattern_override.is_empty() {
            pattern = recall.time_pattern_override.clone();
        }
        let prophy = self.rs_pref_long("RecallTypeSpecialProphy")?;
        let child = self.rs_pref_long("RecallTypeSpecialChildProphy")?;
        let perio = self.rs_pref_long("RecallTypeSpecialPerio")?;
        let special = |n: i64| n == prophy || n == child || n == perio;
        let adult: i32 = self.rs_pref_long("RecallAgeAdult")? as i32;
        let today = self.today();
        let when = if recall.date_due > today { recall.date_due } else { today };
        let is_child = pat.birthdate.checked_add_months(chrono::Months::new((adult.max(0) * 12) as u32)).is_some_and(|d| d > when);
        if special(recall.recall_type_num) && is_child {
            for t in &types {
                if t.recall_type_num == child && (recall.recall_type_num == child || recall.recall_type_num == prophy) {
                    let child_procs = self.recall_type_procs(t.recall_type_num)?;
                    if !child_procs.is_empty() {
                        procs.clear();
                        procs.extend(child_procs);
                    }
                    let cp = pattern_of(t.recall_type_num);
                    if !cp.is_empty() && recall.time_pattern_override.is_empty() {
                        pattern = cp;
                    }
                }
            }
        }
        let mut patterns = vec![pattern];
        if special(recall.recall_type_num) {
            for r in recalls {
                if r.recall_num == recall.recall_num || r.is_disabled || r.date_due.year() < 1880 {
                    continue;
                }
                if r.date_due > recall.date_due && r.date_due > today {
                    continue;
                }
                let Some(t) = types.iter().find(|t| t.recall_type_num == r.recall_type_num) else { continue };
                if !t.append_to_special {
                    continue;
                }
                procs.extend(self.recall_type_procs(r.recall_type_num)?);
                patterns.push(if r.time_pattern_override.is_empty() { pattern_of(r.recall_type_num) } else { r.time_pattern_override.clone() });
            }
        }
        self.pattern_from_proc_patterns(&patterns)
    }

    /// Appointments.GetApptTimePatternFromProcPatterns.
    fn pattern_from_proc_patterns(&mut self, patterns: &[String]) -> Result<String> {
        if patterns.is_empty() {
            let len = self.rs_pref_long("AppointmentWithoutProcsDefaultLength")?;
            return Ok(if len > 0 { "/".repeat((len / 5) as usize) } else { "//////".into() });
        }
        let (mut prov, mut start, mut end) = (String::new(), String::new(), String::new());
        for raw in patterns {
            if raw.is_empty() {
                continue;
            }
            let p = raw.to_uppercase();
            let s = &p[..p.len() - p.trim_start_matches('/').len()];
            if s.len() > start.len() {
                start = s.to_string();
            }
            prov += p.trim_matches('/');
            if p.contains('X') {
                let e = &p[p.trim_end_matches('/').len()..];
                if e.len() > end.len() {
                    end = e.to_string();
                }
            }
        }
        let mut fin = start + &prov + &end;
        if fin.chars().count() > 39 {
            fin = fin.chars().take(39).collect();
        }
        Ok(fin)
    }

    /// RecallTypes.ConvertTimePattern: to 5-minute steps.
    fn convert_time_pattern(&mut self, pattern: &str) -> Result<String> {
        let inc = self.rs_pref_long("AppointmentTimeIncrement")?;
        let mut out = String::new();
        for c in pattern.chars() {
            out.push(c);
            if inc == 10 {
                out.push(c);
            }
            if inc == 15 {
                out.push(c);
                out.push(c);
            }
        }
        if out.is_empty() {
            out = if inc == 15 { "///XXX///".into() } else { "//XX//".into() };
        }
        Ok(out)
    }

    /// Appointments.FillAppointmentForRecall: the appointment (inserted with its history entry), its procedures with fees,
    /// notes and estimates, then its procedure description.
    fn fill_appointment_for_recall(&mut self, recall: &Recall, recalls: &[Recall], pat: &Patient, mut procs: Vec<String>, date_appt: chrono::NaiveDateTime) -> Result<i64> {
        let mut a = Appointment { pat_num: pat.pat_num, apt_status: ApptStatus::UnschedList, apt_date_time: date_appt, ..Default::default() };
        a.prov_num = if pat.pri_prov == 0 { self.rs_pref_long("PracticeDefaultProv")? } else { pat.pri_prov };
        a.prov_hyg = pat.sec_prov;
        if a.prov_hyg != 0 {
            a.is_hygiene = true;
        }
        a.clinic_num = pat.clinic_num;
        let pattern = self.recall_time_pattern(recall, recalls, pat, &mut procs)?;
        a.pattern = self.convert_time_pattern(&pattern)?;
        a.time_locked = self.db.pref("AppointmentTimeIsLocked")?.as_deref() == Some("1");
        let data = self.ins_data(pat.pat_num)?;
        // PatPlans.GetOrdinal for primary and secondary (dental plans in ordinal order).
        let mut dental = vec![];
        let mut pps = data.pat_plans.clone();
        pps.sort_by_key(|p| p.ordinal);
        for pp in &pps {
            let sub = data.sub(pp.ins_sub_num);
            let medical = data.plan(sub.plan_num).is_some_and(|p| p.is_medical);
            if !medical {
                dental.push(sub.plan_num);
            }
        }
        a.ins_plan1 = dental.first().copied().unwrap_or(0);
        a.ins_plan2 = dental.get(1).copied().unwrap_or(0);
        // Appointments.Insert / InsertIncludeAptNum.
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
        // The appointment has no time, so it is outside the refresh range: no appointment signals.
        let today = self.today();
        let public_health = self.db.pref("EasyHidePublicHealth")?.as_deref() != Some("1");
        let place = match self.db.select_one::<Clinic>(pat.clinic_num)? {
            Some(c) if pat.clinic_num != 0 => c.default_place_service,
            _ => PlaceOfService(self.rs_pref_long("DefaultProcedurePlaceService")?),
        };
        let cpoe = self.user_is_cpoe()?;
        let icd: u8 = self.rs_pref_long("DxIcdVersion")? as u8;
        let icd9 = self.db.pref("ICD9DefaultForNewProcs")?.unwrap_or_default();
        for code_text in &procs {
            let code = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code_text.clone(),))?.into_iter().next().unwrap_or_default();
            let mut p = Procedure { pat_num: pat.pat_num, apt_num: a.apt_num, code_num: code.code_num, unit_qty: 1, icd_version: icd, ..Default::default() };
            p.proc_date = if date_appt.year() > 1800 { date_appt.date() } else { today };
            p.date_tp = today;
            p.prov_num = pat.pri_prov;
            p.clinic_num = pat.clinic_num;
            p.medical_code = code.medical_code.clone();
            p.proc_fee = self.proc_fee(&data, pat, &p)?;
            p.proc_status = ProcStat::TP;
            // ProcCodeNotes.GetNote.
            let notes = self.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ?", (p.prov_num, p.code_num))?;
            let note = notes.iter().find(|n| n.proc_status == ProcStat::TP).map(|n| n.note.clone()).unwrap_or_else(|| code.default_tp_note.clone());
            p.base_units = code.base_units;
            if code.diagnostic_codes.is_empty() {
                p.diagnostic_code = icd9.clone();
            } else {
                let list: Vec<&str> = code.diagnostic_codes.split(',').collect();
                p.diagnostic_code = list[0].to_string();
                p.diagnostic_code2 = list.get(1).map_or(String::new(), |x| x.to_string());
                p.diagnostic_code3 = list.get(2).map_or(String::new(), |x| x.to_string());
                p.diagnostic_code4 = list.get(3).map_or(String::new(), |x| x.to_string());
            }
            p.place_service = place;
            p.is_cpoe = cpoe;
            if public_health {
                p.site_num = pat.site_num;
            }
            // Procedures.Insert.
            p.sec_user_num_entry = self.user.user_num;
            p.date_complete = cd_model::table::MIN_DATE;
            self.dp_before_insert(&mut p)?;
            self.db.insert(&mut p)?;
            self.dp_after_insert(&p)?;
            if !note.is_empty() {
                let mut n = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: 0, note, ..Default::default() };
                self.db.insert(&mut n)?;
            }
            let saved = self.db.select_one::<Procedure>(p.proc_num)?.unwrap_or(p);
            let mut cps = vec![];
            self.compute_estimates(&saved, &mut cps, false, &data, None, true)?;
        }
        // UpdateProcDescriptForAppts.
        let old = self.db.select_one::<Appointment>(a.apt_num)?.unwrap_or_else(|| a.clone());
        let attached = self.db.select::<Procedure>("WHERE AptNum = ?", (a.apt_num,))?;
        let mut new = old.clone();
        self.set_proc_descript(&mut new, &attached)?;
        if self.db.update(&new, &old)? {
            self.history_entry(&new, HistAppointmentAction::Changed)?;
        }
        Ok(a.apt_num)
    }
}
