//! The rest of the appointment toolbar's Lists: the Planned Tracker (FormTrackNext with Appointments
//! .RefreshPlannedTracker and FormTrackNextSetup), the Unscheduled List (FormUnsched with Appointments.RefreshUnsched,
//! its Delete, FormUnschedListSetup), the Radiology list (FormRadOrderList with Procedures
//! .GetProcsNonCpoeAttachedToApptsForProv and UpdateCpoeForProcs), Make Recall (ControlAppt.butMakeRecall_Click), and
//! Setup > Appointments > Confirmations (FormConfirmationSetup) and ASAP (FormASAPSetup, offline settings).
use crate::format::{name_lf, parse_short_date, short_date_raw};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate};

/// The Planned Tracker grid's columns (FillGrid).
pub const TRACK_COLUMNS: [(&str, f32); 6] = [("Patient", 140.0), ("Date", 65.0), ("Status", 110.0), ("Prov", 50.0), ("Procedures", 150.0), ("Notes", 200.0)];
/// The Unscheduled List grid's columns.
pub const UNSCHED_COLUMNS: [(&str, f32); 7] =
    [("Patient", 140.0), ("Date", 65.0), ("AptStatus", 90.0), ("UnschedStatus", 110.0), ("Prov", 50.0), ("Procedures", 150.0), ("Notes", 200.0)];
/// The Radiology list's columns.
pub const RAD_COLUMNS: [(&str, f32); 5] = [("Date", 90.0), ("Name", 220.0), ("Code", 50.0), ("Abbr", 90.0), ("Description", 110.0)];
/// The Planned Tracker's order choices (comboOrder).
pub const TRACK_ORDER: [&str; 3] = ["Status", "Alphabetical", "Date"];
/// The Unscheduled List's order choices.
pub const UNSCHED_ORDER: [&str; 3] = ["UnschedStatus", "Alphabetical", "Date"];

pub(crate) fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

fn qd(d: NaiveDate) -> String {
    format!("'{}'", d.format("%Y-%m-%d"))
}

/// ODCodeRangeFilter.StartRange / EndRange: "D0120-D0150", or one code for both ends; a leading lower-case d made upper.
pub fn code_range(text: &str) -> (String, String) {
    let t = text.trim();
    if t.is_empty() {
        return (String::new(), String::new());
    }
    let (a, b) = match text.split_once('-') {
        Some((a, b)) => (a.trim().to_string(), b.split('-').next().unwrap_or("").trim().to_string()),
        None => (t.to_string(), t.to_string()),
    };
    let fix = |s: String| if let Some(r) = s.strip_prefix('d') { format!("D{r}") } else { s };
    (fix(a), fix(b))
}

/// The lists' shared boxes (Planned Tracker and Unscheduled).
#[derive(Clone, Debug, Default)]
pub struct ListFilter {
    /// Index into the order choices.
    pub order: usize,
    /// 0: All.
    pub prov_num: i64,
    pub site_num: i64,
    /// None: All (only with clinics).
    pub clinic: Option<i64>,
    /// The code range box.
    pub codes: String,
    pub date_from: String,
    pub date_to: String,
    /// The Unscheduled List's Show Broken box.
    pub show_broken: bool,
}

/// FormTrackNext or FormUnsched as loaded.
#[derive(Clone, Debug, Default)]
pub struct ListView {
    pub filter: ListFilter,
    pub providers: Vec<(i64, String)>,
    pub sites: Option<Vec<(i64, String)>>,
    pub clinics: Option<Vec<(i64, String)>>,
    pub clinic_all_allowed: bool,
    pub rows: Vec<(Appointment, Vec<String>)>,
}

impl ListView {
    /// The (clinic, site) the query takes: -1 for no clinic filter, 0 for all sites.
    fn clinic_site(&self) -> (i64, i64) {
        let clinic = if self.clinics.is_some() { self.filter.clinic.unwrap_or(-1) } else { -1 };
        let site = if self.sites.is_some() { self.filter.site_num } else { 0 };
        (clinic, site)
    }

    /// dateRangePicker.GetDateTimeFrom / To: blank is the empty date.
    fn dates(&self) -> (NaiveDate, NaiveDate) {
        let min = cd_model::table::MIN_DATE;
        let p = |t: &str| if t.trim().is_empty() { min } else { parse_short_date(t).unwrap_or(min) };
        (p(&self.filter.date_from), p(&self.filter.date_to))
    }
}

fn order_word(i: usize) -> &'static str {
    match i {
        0 => "status",
        1 => "alph",
        _ => "date",
    }
}

impl Session {
    fn al2_pref_i64(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0))
    }

    fn al2_list_open(&mut self, past: &str, future: &str) -> Result<ListView> {
        let mut v = ListView {
            providers: self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.iter().map(|p| (p.prov_num, crate::recall_list::long_desc(p))).collect(),
            ..Default::default()
        };
        if self.db.pref("EasyHidePublicHealth")?.as_deref() != Some("1") {
            v.sites = Some(self.db.select::<Site>("ORDER BY Description", ())?.into_iter().map(|s| (s.site_num, s.description)).collect());
        }
        if crate::clinics::enabled(&mut self.db)? {
            let user = self.user.clone();
            let mut list = vec![(0, "Unassigned".to_string())];
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            v.clinics = Some(list);
            v.clinic_all_allowed = self.db.pref("EnterpriseApptList")?.as_deref() != Some("1");
            let cur = crate::clinics::current();
            v.filter.clinic = if cur == 0 && v.clinic_all_allowed { None } else { Some(cur) };
        }
        self.al2_init_dates(&mut v, past, future)?;
        Ok(v)
    }

    /// InitDateRange: the days-past and days-future preferences (-1 leaves the box blank).
    fn al2_init_dates(&mut self, v: &mut ListView, past: &str, future: &str) -> Result<()> {
        let today = self.today();
        let p = self.al2_pref_i64(past)?;
        let f = self.al2_pref_i64(future)?;
        v.filter.date_from = if p == -1 { String::new() } else { short_date_raw(today - Duration::days(p)) };
        v.filter.date_to = if f == -1 { String::new() } else { short_date_raw(today + Duration::days(f)) };
        Ok(())
    }

    /// FormTrackNext_Load and the first fill.
    pub fn track_next_open(&mut self) -> Result<ListView> {
        let mut v = self.al2_list_open("PlannedApptDaysPast", "PlannedApptDaysFuture")?;
        self.track_next_fill(&mut v)?;
        Ok(v)
    }

    /// The Setup window closed with OK: the dates from the preferences again.
    pub fn track_next_reset_dates(&mut self, v: &mut ListView) -> Result<()> {
        self.al2_init_dates(v, "PlannedApptDaysPast", "PlannedApptDaysFuture")
    }

    /// RefreshAptList and FillGrid.
    pub fn track_next_fill(&mut self, v: &mut ListView) -> Result<()> {
        let (clinic, site) = v.clinic_site();
        let (from, to) = v.dates();
        let (cs, ce) = code_range(&v.filter.codes);
        let list = self.refresh_planned_tracker(order_word(v.filter.order), v.filter.prov_num, site, clinic, &cs, &ce, from, to)?;
        let defs = self.db.select::<Def>("WHERE Category = ?", (DefCat::RecallUnschedStatus.0,))?;
        let provs = self.db.select::<Provider>("", ())?;
        let names = self.al2_names(&list.iter().map(|a| a.pat_num).collect::<Vec<_>>())?;
        v.rows = list
            .into_iter()
            .map(|a| {
                let name = names.iter().find(|n| n.0 == a.pat_num).map(|n| n.1.clone()).unwrap_or_else(|| "UNKNOWN".into());
                let date = if a.apt_date_time.year() < 1880 { String::new() } else { short_date_raw(a.apt_date_time.date()) };
                let status = def_name(&defs, a.unsched_status);
                let p = if a.is_hygiene { a.prov_hyg } else { a.prov_num };
                let prov = provs.iter().find(|x| x.prov_num == p).map(|x| x.abbr.clone()).unwrap_or_else(|| "INVALID".into());
                let cells = vec![name, date, status, prov, a.proc_descript.clone(), a.note.clone()];
                (a, cells)
            })
            .collect();
        Ok(())
    }

    /// Patients.GetLimForPats with GetNameLF.
    fn al2_names(&mut self, pats: &[i64]) -> Result<Vec<(i64, String)>> {
        if pats.is_empty() {
            return Ok(vec![]);
        }
        let list = pats.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        Ok(self
            .db
            .rows_text(&format!("SELECT PatNum,LName,FName,MiddleI,Preferred FROM patient WHERE PatNum IN ({list})"))?
            .iter()
            .map(|r| (r[0].as_i64(), name_lf(&r[1].as_str().to_string(), &r[2].as_str().to_string(), &r[4].as_str().to_string(), &r[3].as_str().to_string())))
            .collect())
    }

    /// Appointments.RefreshPlannedTracker (its query as written, including the missing space before GROUP BY).
    #[allow(clippy::too_many_arguments)]
    pub fn refresh_planned_tracker(&mut self, order: &str, prov: i64, site: i64, clinic: i64, start: &str, end: &str, from: NaiveDate, to: NaiveDate) -> Result<Vec<Appointment>> {
        let from = if from.year() < 1880 { cd_model::table::MIN_DATE } else { from };
        let to = if to.year() < 1880 { NaiveDate::from_ymd_opt(9999, 12, 31).unwrap() } else { to };
        let mut sql = "SELECT a.* FROM appointment a INNER JOIN patient p ON p.PatNum=a.PatNum LEFT JOIN appointment tregular ON a.AptNum=tregular.NextAptNum ".to_string();
        if !start.is_empty() {
            sql += &format!(
                "INNER JOIN ( SELECT procedurelog.PlannedAptNum FROM procedurelog INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum \
                 AND procedurecode.ProcCode >= '{}' AND procedurecode.ProcCode <= '{}' WHERE procedurelog.ProcStatus=1 AND procedurelog.PlannedAptNum!=0 \
                 AND procedurelog.ProcDate BETWEEN {} AND {}GROUP BY procedurelog.PlannedAptNum )ProcCheck ON ProcCheck.PlannedAptNum=a.AptNum ",
                esc(start),
                esc(end),
                qd(from),
                qd(to)
            );
        }
        if order == "status" {
            sql += "LEFT JOIN definition d ON d.DefNum=a.UnschedStatus ";
        }
        sql += "WHERE a.AptStatus=6 AND p.PatStatus=0 ";
        if prov > 0 {
            sql += &format!("AND (a.ProvNum={prov} OR a.ProvHyg={prov}) ");
        }
        if site > 0 {
            sql += &format!("AND p.SiteNum={site} ");
        }
        if clinic >= 0 {
            sql += &format!("AND a.ClinicNum={clinic} ");
        }
        sql += &format!("AND DATE(a.AptDateTime) BETWEEN {} AND {} AND tregular.NextAptNum IS NULL ", qd(from), qd(to));
        sql += match order {
            "status" => "ORDER BY d.ItemName,a.AptDateTime",
            "alph" => "ORDER BY p.LName,p.FName",
            _ => "ORDER BY a.AptDateTime",
        };
        Ok(self.db.query_text::<Appointment>(&sql)?)
    }

    /// FormUnsched_Load and the first fill.
    pub fn unsched_open(&mut self) -> Result<ListView> {
        let mut v = self.al2_list_open("UnschedDaysPast", "UnschedDaysFuture")?;
        self.unsched_fill(&mut v)?;
        Ok(v)
    }

    pub fn unsched_reset_dates(&mut self, v: &mut ListView) -> Result<()> {
        self.al2_init_dates(v, "UnschedDaysPast", "UnschedDaysFuture")
    }

    /// FormUnsched.FillGrid.
    pub fn unsched_fill(&mut self, v: &mut ListView) -> Result<()> {
        let (clinic, site) = v.clinic_site();
        let (from, to) = v.dates();
        let (cs, ce) = code_range(&v.filter.codes);
        let list = self.refresh_unsched(order_word(v.filter.order), v.filter.prov_num, site, v.filter.show_broken, clinic, &cs, &ce, from, to)?;
        let defs = self.db.select::<Def>("WHERE Category = ?", (DefCat::RecallUnschedStatus.0,))?;
        let provs = self.db.select::<Provider>("", ())?;
        let names = self.al2_names(&list.iter().map(|a| a.pat_num).collect::<Vec<_>>())?;
        v.rows = list
            .into_iter()
            .map(|a| {
                // Dictionary.TryGetValue leaves the name null (blank) when the patient is missing.
                let name = names.iter().find(|n| n.0 == a.pat_num).map(|n| n.1.clone()).unwrap_or_default();
                let date = if a.apt_date_time.year() < 1880 { String::new() } else { short_date_raw(a.apt_date_time.date()) };
                let st = if a.apt_status == ApptStatus::Broken { "Broken" } else { "Unscheduled" };
                let prov = provs.iter().find(|x| x.prov_num == a.prov_num).map(|x| x.abbr.clone()).unwrap_or_default();
                let cells = vec![name, date, st.to_string(), def_name(&defs, a.unsched_status), prov, a.proc_descript.clone(), a.note.clone()];
                (a, cells)
            })
            .collect();
        Ok(())
    }

    /// Appointments.RefreshUnsched.
    #[allow(clippy::too_many_arguments)]
    pub fn refresh_unsched(&mut self, order: &str, prov: i64, site: i64, broken: bool, clinic: i64, start: &str, end: &str, from: NaiveDate, to: NaiveDate) -> Result<Vec<Appointment>> {
        let max = NaiveDate::from_ymd_opt(9999, 12, 31).unwrap();
        let mut sql = "SELECT * FROM appointment LEFT JOIN patient ON patient.PatNum=appointment.PatNum ".to_string();
        if !start.is_empty() {
            sql += &format!(
                "INNER JOIN ( SELECT procedurelog.AptNum FROM procedurelog INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum \
                 AND procedurecode.ProcCode >= '{}' AND procedurecode.ProcCode <= '{}' WHERE procedurelog.ProcStatus=1 AND procedurelog.AptNum!=0 \
                 AND procedurelog.ProcDate BETWEEN {} AND {}GROUP BY procedurelog.AptNum )ProcCheck ON ProcCheck.AptNum=appointment.AptNum ",
                esc(start),
                esc(end),
                qd(from),
                qd(if to.year() < 1880 { max } else { to })
            );
        }
        sql += "WHERE ";
        sql += if broken { "(AptStatus = 3 OR AptStatus = 5) " } else { "AptStatus = 3 " };
        if prov > 0 {
            sql += &format!("AND (appointment.ProvNum={prov} OR appointment.ProvHyg={prov}) ");
        }
        if site > 0 {
            sql += &format!("AND patient.SiteNum={site} ");
        }
        if clinic >= 0 {
            sql += &format!("AND appointment.ClinicNum={clinic} ");
        }
        if to.year() < 1880 {
            sql += &format!("AND appointment.AptDateTime>={} ", qd(from));
        } else {
            sql += &format!("AND appointment.AptDateTime>='{} 00:00:00' AND appointment.AptDateTime<='{} 23:59:59' ", from.format("%Y-%m-%d"), to.format("%Y-%m-%d"));
        }
        sql += &format!("AND patient.PatStatus IN({},{}) ", PatientStatus::Patient.0, PatientStatus::Prospective.0);
        sql += match order {
            "status" => "ORDER BY UnschedStatus,AptDateTime",
            "alph" => "ORDER BY LName,FName",
            _ => "ORDER BY AptDateTime",
        };
        // SELECT * over both tables: the appointment's own columns come first, so the row is read by position.
        let rows = self.db.rows_text(&sql)?;
        let n = <Appointment as cd_model::table::Table>::COLS.len();
        let cols: Vec<String> = self.db.rows_text("SHOW COLUMNS FROM appointment")?.iter().map(|r| r[0].as_str().to_string()).collect();
        use cd_model::table::{Table, Val};
        let blank = Appointment::default();
        let mut out = vec![];
        for r in rows {
            let mut a = Appointment::default();
            for (i, c) in cols.iter().enumerate() {
                let Some(j) = <Appointment as Table>::COLS.iter().position(|x| x.name.eq_ignore_ascii_case(c)) else { continue };
                if j >= n || i >= r.len() {
                    continue;
                }
                let v = match (&r[i], blank.get(j)) {
                    (Val::Str(t), Val::DateTime(_)) => Val::DateTime(
                        chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S%.f")
                            .or_else(|_| NaiveDate::parse_from_str(t, "%Y-%m-%d").map(|d| d.and_hms_opt(0, 0, 0).unwrap()))
                            .unwrap_or(cd_model::table::MIN_DATETIME),
                    ),
                    (Val::Str(t), Val::Date(_)) => Val::Date(NaiveDate::parse_from_str(&t[..t.len().min(10)], "%Y-%m-%d").unwrap_or(cd_model::table::MIN_DATE)),
                    (v, _) => v.clone(),
                };
                a.set(j, &v);
            }
            out.push(a);
        }
        Ok(out)
    }

    /// Delete_Click's question when notes would be lost (None: no question). `count` is how many are selected.
    pub fn unsched_delete_question(&mut self, appts: &[Appointment]) -> Option<String> {
        let with_note: Vec<&Appointment> = appts.iter().filter(|a| !a.note.is_empty()).collect();
        if with_note.is_empty() {
            return None;
        }
        if appts.len() == 1 {
            let a = with_note[0];
            let mut m = if matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
                "Save patient note in CommLog?\r\n\r\n".to_string()
            } else {
                "Save appointment note in CommLog?\r\n\r\n".to_string()
            };
            let chars: Vec<char> = a.note.chars().collect();
            m += &chars[..chars.len().min(30)].iter().collect::<String>();
            if chars.len() > 30 {
                m += "...";
            }
            return Some(m);
        }
        Some("One or more appointments have notes.  Save appointment notes in CommLogs?".into())
    }

    /// Delete_Click after its questions: the notes kept as commlogs when asked, Appointments.Delete(list), and an entry
    /// for each appointment.
    pub fn unsched_delete(&mut self, appts: &[Appointment], keep_notes: bool) -> Result<()> {
        self.require(EnumPermType::AppointmentEdit)?;
        let user = self.user.clone();
        if keep_notes {
            let types = self.comm_types(true)?;
            let comm_type = types.iter().find(|d| d.item_value == "APPT").or(types.first()).map_or(0, |d| d.def_num);
            for a in appts.iter().filter(|a| !a.note.is_empty()) {
                let mut note = "Deleted Appt. & saved note: ".to_string();
                if !a.proc_descript.is_empty() {
                    note += &format!("{}: ", a.proc_descript);
                }
                note += &a.note;
                let mut log = Commlog { pat_num: a.pat_num, comm_date_time: chrono::Local::now().naive_local(), comm_type, note, user_num: user.user_num, ..Default::default() };
                self.db.insert(&mut log)?;
            }
        }
        self.appointments_delete_list(&appts.iter().map(|a| a.apt_num).collect::<Vec<_>>())?;
        for a in appts {
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentEdit, a.pat_num, "Appointment deleted from the Unscheduled list.", a.apt_num, a.date_t_stamp)?;
        }
        Ok(())
    }

    /// Appointments.Delete(List&lt;long&gt;), as 24.3 writes it (its NextAptNum clean-up uses the list that isn't planned, and
    /// only when the selection mixes planned and other appointments).
    pub fn appointments_delete_list(&mut self, nums: &[i64]) -> Result<()> {
        if nums.is_empty() {
            return Ok(());
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let rows = self.db.rows_text(&format!("SELECT PatNum,IsNewPatient,AptStatus,AptNum FROM appointment WHERE AptNum IN({list})"))?;
        if rows.is_empty() {
            return Ok(());
        }
        let (mut planned, mut other, mut all) = (vec![], vec![], vec![]);
        for r in &rows {
            if r[1].as_i64() == 1 {
                // Procedures.SetDateFirstVisit, situation 3.
                let pat = r[0].as_i64();
                let done = self.db.rows_text(&format!(
                    "SELECT procedurelog.ProcNum FROM procedurelog INNER JOIN procedurecode ON procedurecode.CodeNum = procedurelog.CodeNum \
                     AND procedurecode.ProcCode NOT IN ('D9986','D9987') WHERE PatNum = {pat} AND ProcStatus = 2 LIMIT 1"
                ))?;
                if done.is_empty() {
                    self.db.execute("UPDATE patient SET DateFirstVisit = '0001-01-01' WHERE PatNum = ?", (pat,))?;
                }
            }
            let n = r[3].as_i64().to_string();
            if r[2].as_i64() == 6 {
                planned.push(n.clone());
            } else {
                other.push(n.clone());
            }
            all.push(n);
        }
        let (all, planned, other) = (all.join(","), planned.join(","), other.join(","));
        self.db.execute(&format!("UPDATE procedurelog SET ProcDate=CURDATE() WHERE ProcDate<'1880-01-01' AND (AptNum IN({all}) OR PlannedAptNum IN({all})) AND procedurelog.ProcStatus=1"), ())?;
        if !planned.is_empty() {
            self.db.execute(&format!("UPDATE procedurelog SET PlannedAptNum=0 WHERE PlannedAptNum IN({planned})"), ())?;
        }
        if !other.is_empty() {
            self.db.execute(&format!("UPDATE procedurelog SET AptNum=0 WHERE AptNum IN({other})"), ())?;
        }
        if !planned.is_empty() {
            self.db.execute(&format!("UPDATE labcase SET PlannedAptNum=0 WHERE PlannedAptNum IN({planned})"), ())?;
        }
        if !other.is_empty() {
            self.db.execute(&format!("UPDATE labcase SET AptNum=0 WHERE AptNum IN({other})"), ())?;
        }
        if !planned.is_empty() && !other.is_empty() {
            self.db.execute(&format!("UPDATE appointment SET NextAptNum=0 WHERE NextAptNum IN({other})"), ())?;
        }
        self.db.execute(&format!("DELETE FROM apptfield WHERE AptNum IN({all})"), ())?;
        self.db.execute(&format!("UPDATE securitylog SET FKey = 0 WHERE FKey IN({all}) AND PermType IN (96,25,27,26,237,238)"), ())?;
        let appts = self.db.select::<Appointment>(&format!("WHERE AptNum IN({all})"), ())?;
        for a in &appts {
            self.history_entry(a, HistAppointmentAction::Deleted)?;
        }
        for a in &appts {
            self.delete_callback_alerts(a.apt_num)?;
        }
        self.db.execute(&format!("DELETE FROM appointment WHERE AptNum IN({all})"), ())?;
        self.prefs_signal_type(InvalidType::Appointment)?;
        Ok(())
    }

    /// SendPinboard_Click (Unscheduled): the appointments that may go, and the message (if any). Err: all skipped.
    pub fn unsched_pinboard(&mut self, appts: &[Appointment]) -> Result<(Vec<i64>, Option<String>)> {
        if appts.is_empty() {
            return fail("Please select an appointment first.");
        }
        let mut out = vec![];
        let mut restricted = 0;
        for a in appts {
            if !self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (a.pat_num, PatRestrict::ApptSchedule.0))?.is_empty() {
                restricted += 1;
                continue;
            }
            out.push(a.apt_num);
        }
        if restricted > 0 {
            if out.is_empty() {
                return fail("All selected appointments have been skipped due to patient restriction Appointment Scheduling.");
            }
            return Ok((out, Some(format!("Appointments skipped due to patient restriction Appointment Scheduling: {restricted}."))));
        }
        Ok((out, None))
    }

    /// FormTrackNextSetup / FormUnschedListSetup's boxes: the two preferences (blank for -1).
    pub fn list_setup_open(&mut self, unsched: bool) -> Result<(String, String)> {
        let (p, f) = if unsched { ("UnschedDaysPast", "UnschedDaysFuture") } else { ("PlannedApptDaysPast", "PlannedApptDaysFuture") };
        let a = self.al2_pref_i64(p)?;
        let b = self.al2_pref_i64(f)?;
        let t = |x: i64| if x == -1 { String::new() } else { x.to_string() };
        Ok((t(a), t(b)))
    }

    /// butSave_Click: 0 to 10000, or blank for -1; the Prefs signal when either changed.
    pub fn list_setup_save(&mut self, unsched: bool, past: &str, future: &str) -> Result<()> {
        // int.Parse / ValidNum: blank is -1; surrounding spaces are allowed, spaces alone are not.
        let parse = |t: &str| -> Result<i64> {
            if t.is_empty() {
                return Ok(-1);
            }
            let v: i64 = t.trim().parse().map_err(|_| crate::Error("Please fix data entry errors first.".into()))?;
            if !(0..=10000).contains(&v) {
                return fail("Please fix data entry errors first.");
            }
            Ok(v)
        };
        let (a, b) = (parse(past)?, parse(future)?);
        let (p, f) = if unsched { ("UnschedDaysPast", "UnschedDaysFuture") } else { ("PlannedApptDaysPast", "PlannedApptDaysFuture") };
        let c1 = crate::setup_misc::pref_update(self, p, &a.to_string())?;
        let c2 = crate::setup_misc::pref_update(self, f, &b.to_string())?;
        if c1 || c2 {
            self.prefs_signal_type(InvalidType::Prefs)?;
        }
        Ok(())
    }
}

fn def_name(defs: &[Def], num: i64) -> String {
    if num == 0 {
        return String::new();
    }
    defs.iter().find(|d| d.def_num == num).map(|d| d.item_name.clone()).unwrap_or_default()
}

/// FormRadOrderList as filled.
#[derive(Clone, Debug, Default)]
pub struct RadView {
    /// (procedure, patient, cells).
    pub rows: Vec<(i64, i64, Vec<String>)>,
}

impl Session {
    /// RefreshRadOrdersForUser: the user's provider's non-CPOE radiology procedures on today's or later scheduled
    /// appointments.
    pub fn rad_orders(&mut self) -> Result<RadView> {
        let prov = self.user.prov_num;
        self.rad_orders_for(prov)
    }

    /// The radiology list for one provider.
    pub fn rad_orders_for(&mut self, prov: i64) -> Result<RadView> {
        let mut v = RadView::default();
        if prov == 0 {
            return Ok(v);
        }
        let procs = self.db.query_text::<Procedure>(&format!(
            "SELECT procedurelog.* FROM procedurelog INNER JOIN appointment ON procedurelog.AptNum=appointment.AptNum \
             INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum WHERE procedurecode.IsRadiology=1 \
             AND appointment.AptStatus=1 AND procedurelog.ProcStatus=1 AND procedurelog.IsCpoe=0 AND procedurelog.ProvNum={prov} \
             AND DATE(appointment.AptDateTime) >= CURDATE() ORDER BY appointment.AptDateTime"
        ))?;
        for p in procs {
            let pat = self.db.select_one::<Patient>(p.pat_num)?;
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?;
            let apt = self.db.select_one::<Appointment>(p.apt_num)?;
            let (Some(pat), Some(code), Some(apt)) = (pat, code, apt) else { continue };
            let cells = vec![
                short_date_raw(apt.apt_date_time.date()),
                name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                code.proc_code.clone(),
                code.abbr_desc.clone(),
                code.descript.clone(),
            ];
            v.rows.push((p.proc_num, p.pat_num, cells));
        }
        Ok(v)
    }

    /// Procedures.UpdateCpoeForProcs(list, true): Approve Selected and Approve All.
    pub fn rad_approve(&mut self, procs: &[i64]) -> Result<()> {
        let mut list: Vec<i64> = vec![];
        for p in procs {
            if !list.contains(p) {
                list.push(*p);
            }
        }
        if list.is_empty() {
            return Ok(());
        }
        self.db.execute(&format!("UPDATE procedurelog SET IsCpoe = 1 WHERE ProcNum IN ({})", list.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")), ())?;
        Ok(())
    }

    /// Appointments.HasOutstandingAppts(patNum, excludePlannedAppts: true), Make Recall's check.
    pub fn has_outstanding_appts_no_planned(&mut self, pat_num: i64) -> Result<bool> {
        let n = self.db.rows_text(&format!("SELECT COUNT(*) FROM appointment WHERE PatNum='{pat_num}' AND (AptStatus='5' OR AptStatus='3' OR (AptStatus='1' AND AptDateTime > CURDATE() ) )"))?;
        Ok(n.first().is_some_and(|r| r[0].as_i64() != 0))
    }
}

/// Make Recall's first step: the patient's other appointments are shown instead, or the recall appointment was made.
pub enum MakeRecall {
    Others,
    Made(crate::appts_other::OthersMade),
}

impl Session {
    /// butMakeRecall_Click: the checks, then FormApptsOther.MakeRecallAppointment (to the pinboard, the book jumping to
    /// the recall's due date).
    pub fn make_recall(&mut self, pat_num: i64) -> Result<MakeRecall> {
        self.require(EnumPermType::AppointmentCreate)?;
        if !self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (pat_num, PatRestrict::ApptSchedule.0))?.is_empty() {
            return fail("Not allowed due to patient restriction\r\nAppointment Scheduling");
        }
        let pat = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("Please select a patient first.".into()))?;
        if pat.pat_status == PatientStatus::Archived || pat.pat_status == PatientStatus::Deceased {
            return fail(format!("Appointments cannot be scheduled for {} patients.", pat.pat_status.name().to_lowercase()));
        }
        if self.has_outstanding_appts_no_planned(pat_num)? {
            return Ok(MakeRecall::Others);
        }
        Ok(MakeRecall::Made(self.others_schedule_recall(pat_num, None)?))
    }
}

/// FormConfirmationSetup as loaded.
#[derive(Clone, Debug, Default)]
pub struct ConfirmSetup {
    /// The confirmation statuses (all, hidden too): (def, name).
    pub statuses: Vec<(i64, String)>,
    pub emailed: i64,
    pub texted: i64,
    pub group_families: bool,
    /// (mode, help, preference, message).
    pub rows: Vec<(String, String, String, String)>,
}

/// The confirmation message rows (FillGrid).
pub const CONFIRM_MSGS: [(&str, &str, &str); 7] = [
    ("Postcard", "Confirmation message. Available variables: [NameF], [date], [time].", "ConfirmPostcardMessage"),
    ("Postcard", "For multiple patients in one family. Available variables: [FamilyApptList].", "ConfirmPostcardFamMessage"),
    ("E-mail", "Confirmation subject line.", "ConfirmEmailSubject"),
    ("E-mail", "Confirmation message. Available variables: [NameF], [date], [time].", "ConfirmEmailMessage"),
    ("E-Mail", "For multiple patients in one family. Available variables: [FamilyApptList].", "ConfirmEmailFamMessage"),
    ("Text", "Confirmation message. Available variables: [NameF], [date], [time].", "ConfirmTextMessage"),
    ("Text", "For multiple patients in one family. Available variables: [FamilyApptList].", "ConfirmTextFamMessage"),
];

impl Session {
    pub fn confirm_setup_open(&mut self) -> Result<ConfirmSetup> {
        let mut v = ConfirmSetup {
            statuses: self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ApptConfirmed.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect(),
            emailed: self.al2_pref_i64("ConfirmStatusEmailed")?,
            texted: self.al2_pref_i64("ConfirmStatusTextMessaged")?,
            group_families: self.db.pref("ConfirmGroupByFamily")?.as_deref() == Some("1"),
            rows: vec![],
        };
        self.confirm_setup_fill(&mut v)?;
        Ok(v)
    }

    pub fn confirm_setup_fill(&mut self, v: &mut ConfirmSetup) -> Result<()> {
        v.rows.clear();
        for (m, h, p) in CONFIRM_MSGS {
            let val = self.db.pref(p)?.unwrap_or_default();
            v.rows.push((m.into(), h.into(), p.into(), val));
        }
        Ok(())
    }

    /// The message editor's OK (Prefs.UpdateString, no signal, as 24.3).
    pub fn confirm_setup_message(&mut self, v: &mut ConfirmSetup, pref: &str, text: &str) -> Result<()> {
        crate::setup_misc::pref_update(self, pref, text)?;
        self.confirm_setup_fill(v)
    }

    /// butSave_Click: the three preferences and the Prefs signal.
    pub fn confirm_setup_save(&mut self, v: &ConfirmSetup) -> Result<()> {
        crate::setup_misc::pref_update(self, "ConfirmStatusEmailed", &v.emailed.to_string())?;
        crate::setup_misc::pref_update(self, "ConfirmStatusTextMessaged", &v.texted.to_string())?;
        crate::setup_misc::pref_update(self, "ConfirmGroupByFamily", if v.group_families { "1" } else { "0" })?;
        self.prefs_signal_type(InvalidType::Prefs)?;
        Ok(())
    }
}

/// FormASAPSetup as filled for the clinic chosen (0: the practice's defaults).
#[derive(Clone, Debug, Default)]
pub struct AsapSetup {
    pub clinic: i64,
    pub clinics: Option<Vec<(i64, String)>>,
    /// (type, help, preference, template).
    pub rows: Vec<(String, String, String, String)>,
    pub per_day: String,
    pub prompt_enabled: bool,
    pub use_defaults: bool,
}

const ASAP_TEMPLATES: [(&str, &str, bool); 4] = [
    ("ASAPTextTemplate", "Text manual", false),
    ("WebSchedAsapTextTemplate", "Web Sched Text", true),
    ("WebSchedAsapEmailTemplate", "Web Sched Email Body", true),
    ("WebSchedAsapEmailSubj", "Web Sched Email Subject", false),
];

/// The preferences "Use Defaults" removes or copies for a clinic.
pub const ASAP_PREFS: [&str; 6] = ["ASAPTextTemplate", "WebSchedAsapTextTemplate", "WebSchedAsapEmailTemplate", "WebSchedAsapEmailSubj", "WebSchedAsapTextLimit", "AsapPromptEnabled"];

impl Session {
    fn al2_clinic_pref(&mut self, name: &str, clinic: i64) -> Result<Option<String>> {
        Ok(self.db.rows_text(&format!("SELECT ValueString FROM clinicpref WHERE PrefName='{}' AND ClinicNum={clinic}", esc(name)))?.first().map(|r| r[0].as_str().to_string()))
    }

    pub fn asap_setup_open(&mut self) -> Result<AsapSetup> {
        let mut v = AsapSetup { clinic: crate::clinics::current(), ..Default::default() };
        if crate::clinics::enabled(&mut self.db)? {
            let user = self.user.clone();
            let mut list = vec![(0, "Default".to_string())];
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            v.clinics = Some(list);
        } else {
            v.clinic = 0;
        }
        self.asap_setup_fill(&mut v)?;
        Ok(v)
    }

    /// FillPrefs.
    pub fn asap_setup_fill(&mut self, v: &mut AsapSetup) -> Result<()> {
        v.use_defaults = true;
        v.rows.clear();
        let base = "Available variables: [NameF], [Date], [Time], [OfficeName], [OfficePhone]";
        for (p, name, url) in ASAP_TEMPLATES {
            let vars = if url { format!("{base}, [AsapURL]") } else { base.to_string() };
            let (text, default) = if v.clinic == 0 {
                v.use_defaults = false;
                (self.db.pref(p)?.unwrap_or_default(), false)
            } else {
                match self.al2_clinic_pref(p, v.clinic)? {
                    Some(s) => {
                        v.use_defaults = false;
                        (s, false)
                    }
                    None => (self.db.pref(p)?.unwrap_or_default(), true),
                }
            };
            v.rows.push((format!("{name}{}", if default { " (Default)" } else { "" }), vars, p.into(), text));
        }
        if v.clinic == 0 {
            v.per_day = self.db.pref("WebSchedAsapTextLimit")?.unwrap_or_default();
            v.prompt_enabled = self.db.pref("AsapPromptEnabled")?.as_deref() == Some("1");
            v.use_defaults = false;
            return Ok(());
        }
        match self.al2_clinic_pref("WebSchedAsapTextLimit", v.clinic)? {
            Some(s) => {
                v.per_day = s;
                v.use_defaults = false;
            }
            None => v.per_day = self.db.pref("WebSchedAsapTextLimit")?.unwrap_or_default(),
        }
        match self.al2_clinic_pref("AsapPromptEnabled", v.clinic)? {
            Some(s) => {
                v.prompt_enabled = s == "1";
                v.use_defaults = false;
            }
            None => v.prompt_enabled = self.db.pref("AsapPromptEnabled")?.as_deref() == Some("1"),
        }
        Ok(())
    }

    /// ClinicPrefs.Upsert: true when written.
    fn al2_clinic_pref_upsert(&mut self, name: &str, clinic: i64, value: &str) -> Result<bool> {
        match self.al2_clinic_pref(name, clinic)? {
            Some(old) if old == value => Ok(false),
            Some(_) => {
                self.db.execute("UPDATE clinicpref SET ValueString = ? WHERE PrefName = ? AND ClinicNum = ?", (value, name, clinic))?;
                Ok(true)
            }
            None => {
                self.db.execute("INSERT INTO clinicpref (ClinicNum,PrefName,ValueString) VALUES (?,?,?)", (clinic, name, value))?;
                Ok(true)
            }
        }
    }

    /// checkUseDefaults_Click (checked and the question answered Yes, or unchecked).
    pub fn asap_setup_use_defaults(&mut self, v: &mut AsapSetup, on: bool) -> Result<()> {
        if on {
            let list = ASAP_PREFS.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM clinicpref WHERE ClinicNum={} AND PrefName IN ({list})", v.clinic), ())?;
            self.prefs_signal_type(InvalidType::ClinicPrefs)?;
        } else {
            let mut changed = false;
            for p in ASAP_PREFS {
                let val = self.db.pref(p)?.unwrap_or_default();
                changed |= self.al2_clinic_pref_upsert(p, v.clinic, &val)?;
            }
            if changed {
                self.prefs_signal_type(InvalidType::ClinicPrefs)?;
            }
        }
        self.asap_setup_fill(v)
    }

    /// The template editor's OK for a text template (the HTML e-mail body's editor is the e-mail editor).
    pub fn asap_setup_template(&mut self, v: &mut AsapSetup, pref: &str, text: &str, raw_html: bool) -> Result<()> {
        let email_type = if pref == "WebSchedAsapEmailTemplate" {
            if raw_html { 2 } else { 1 }
        } else {
            // PIn.Enum of the clinic's (or practice's) WebSchedAsapEmailTemplateType.
            let cur = if v.clinic == 0 { None } else { self.al2_clinic_pref("WebSchedAsapEmailTemplateType", v.clinic)?.filter(|s| !s.is_empty()) };
            cur.or(self.db.pref("WebSchedAsapEmailTemplateType")?).and_then(|s| s.trim().parse().ok()).unwrap_or(0)
        };
        if v.clinic == 0 {
            let a = crate::setup_misc::pref_update(self, pref, text)?;
            let b = crate::setup_misc::pref_update(self, "WebSchedAsapEmailTemplateType", &email_type.to_string())?;
            if a || b {
                self.prefs_signal_type(InvalidType::Prefs)?;
            }
        } else {
            let a = self.al2_clinic_pref_upsert(pref, v.clinic, text)?;
            // 24.3 writes the e-mail type into the clinic's WebSchedAsapEmailTemplate.
            let b = self.al2_clinic_pref_upsert("WebSchedAsapEmailTemplate", v.clinic, &email_type.to_string())?;
            if a || b {
                self.prefs_signal_type(InvalidType::ClinicPrefs)?;
            }
        }
        self.asap_setup_fill(v)
    }

    /// The current value a template's editor starts with (GetClinicPrefValue).
    pub fn asap_setup_value(&mut self, v: &AsapSetup, pref: &str) -> Result<String> {
        if v.clinic != 0 {
            if let Some(s) = self.al2_clinic_pref(pref, v.clinic)?.filter(|s| !s.is_empty()) {
                return Ok(s);
            }
        }
        Ok(self.db.pref(pref)?.unwrap_or_default())
    }

    /// The texts-per-day box left (or the window closed): saved when it is a valid number.
    pub fn asap_setup_per_day(&mut self, v: &AsapSetup) -> Result<()> {
        if v.per_day.trim().parse::<i64>().is_err() {
            return Ok(());
        }
        if v.clinic == 0 {
            if crate::setup_misc::pref_update(self, "WebSchedAsapTextLimit", &v.per_day)? {
                self.prefs_signal_type(InvalidType::Prefs)?;
            }
        } else if self.al2_clinic_pref_upsert("WebSchedAsapTextLimit", v.clinic, &v.per_day)? {
            self.prefs_signal_type(InvalidType::ClinicPrefs)?;
        }
        Ok(())
    }

    /// checkAsapPromptEnabled_Click.
    pub fn asap_setup_prompt(&mut self, v: &AsapSetup) -> Result<()> {
        let val = if v.prompt_enabled { "1" } else { "0" };
        if v.clinic == 0 {
            if crate::setup_misc::pref_update(self, "AsapPromptEnabled", val)? {
                self.prefs_signal_type(InvalidType::Prefs)?;
            }
        } else if self.al2_clinic_pref_upsert("AsapPromptEnabled", v.clinic, val)? {
            self.prefs_signal_type(InvalidType::ClinicPrefs)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::code_range;

    #[test]
    fn code_ranges() {
        assert_eq!(code_range(""), (String::new(), String::new()));
        assert_eq!(code_range(" d0120 "), ("D0120".into(), "D0120".into()));
        assert_eq!(code_range("d0120-d0150"), ("D0120".into(), "D0150".into()));
    }
}
