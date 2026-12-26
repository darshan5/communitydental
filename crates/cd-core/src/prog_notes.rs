//! The Chart module's progress notes (ChartModules.GetProgNotes in 24.3): procedures, commlogs, appointments and lab
//! cases, questionnaires, prescriptions, tasks, emails, sheets and eForms as rows, with 24.3's text, colors and sort.
//! Web chats (24.3's own office only) are left out.
use crate::chart_entry::{is_valid_tooth, surf_to_db, tooth_to_int};
use crate::format::{short_date, short_time};
use crate::{Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDateTime, Timelike};
use std::cmp::Ordering;
use std::collections::HashMap;

/// Which rows to build (ChartModuleFilters).
#[derive(Clone, Copy, Debug)]
pub struct ProgFilters {
    pub appointments: bool,
    pub commlog: bool,
    pub completed: bool,
    pub conditions: bool,
    pub existing: bool,
    pub family_commlog: bool,
    pub super_family_commlog: bool,
    pub lab_cases: bool,
    pub proc_notes: bool,
    pub referred: bool,
    pub treat_plan: bool,
    pub email: bool,
    pub form_pat: bool,
    pub rx: bool,
    pub sheets_eforms: bool,
    pub tasks: bool,
}

impl Default for ProgFilters {
    /// The default chart view: everything but the super family's commlogs.
    fn default() -> ProgFilters {
        ProgFilters {
            appointments: true,
            commlog: true,
            completed: true,
            conditions: true,
            existing: true,
            family_commlog: true,
            super_family_commlog: false,
            lab_cases: true,
            proc_notes: true,
            referred: true,
            treat_plan: true,
            email: true,
            form_pat: true,
            rx: true,
            sheets_eforms: true,
            tasks: true,
        }
    }
}

/// One row, with 24.3's column values.
#[derive(Clone, Debug, Default)]
pub struct ProgRow {
    pub apt_num: i64,
    pub proc_num: i64,
    pub commlog_num: i64,
    pub task_num: i64,
    pub email_message_num: i64,
    pub lab_case_num: i64,
    pub rx_num: i64,
    pub sheet_num: i64,
    pub form_pat_num: i64,
    pub eform_num: i64,
    pub doc_num: i64,
    /// EmailMessage.HideIn (HideInFlags) and HtmlType.
    pub email_hide_in: i64,
    pub email_html_type: i64,
    pub proc_date: NaiveDateTime,
    pub color_text: String,
    pub color_back: String,
    pub proc_date_text: String,
    pub proc_time: String,
    pub tooth_num: String,
    pub surf: String,
    pub dx: String,
    pub description: String,
    pub proc_status_text: String,
    pub prov: String,
    pub proc_fee: String,
    pub proc_code: String,
    pub user: String,
    pub signature: String,
    pub note: String,
    pub length: String,
    pub clinic: String,
    pub is_locked: String,
    pub quadrant: String,
    pub priority_text: String,
    pub prognosis: String,
    pub date_tp: String,
    pub date_entry_c: String,
    pub comm_source: String,
    pub comm_type: String,
    // For sorting and filtering.
    pub proc_status: Option<ProcStat>,
    pub priority: i64,
    pub tooth_range: String,
    pub raw_tooth: String,
    /// Procedure.Surf as stored (the chart paints from it).
    pub surf_raw: String,
    pub proc_num_lab: i64,
    pub pat_num: i64,
    pub hide_graphics: bool,
}

/// Lans.GetShortDateTimeFormat: "MM/dd/yyyy".
fn padded(d: chrono::NaiveDate) -> String {
    d.format("%m/%d/%Y").to_string()
}

fn argb(c: i32) -> String {
    c.to_string()
}

/// DateTime.ToString("h:mm") + "%t" lowered: "9:05a".
fn short_hm(t: NaiveDateTime) -> String {
    let h = t.hour() % 12;
    let h = if h == 0 { 12 } else { h };
    format!("{}:{:02}{}", h, t.minute(), if t.hour() < 12 { "a" } else { "p" })
}

/// TimeSpan.ToStringHmm.
fn hmm(minutes: i64) -> String {
    if minutes == 0 {
        return String::new();
    }
    let (sign, m) = if minutes < 0 { ("-", -minutes) } else { ("", minutes) };
    format!("{sign}{}:{:02}", m / 60, m % 60)
}

/// Tooth.DisplayRange (Universal numbering).
fn display_range(range: &str) -> String {
    let r = range.replace(' ', "");
    if r.is_empty() {
        return String::new();
    }
    let mut teeth: Vec<String> = r.split(',').map(String::from).collect();
    if teeth.len() == 1 {
        return teeth[0].clone();
    }
    if teeth.len() == 2 {
        return format!("{},{}", teeth[0], teeth[1]);
    }
    teeth.sort_by_key(|t| tooth_to_int(t));
    let mut out = String::new();
    let mut in_row = 1;
    for i in 0..teeth.len() - 1 {
        let cur = tooth_to_int(&teeth[i]);
        let next = tooth_to_int(&teeth[i + 1]);
        if next - cur == 1 && cur != 16 && cur != 32 {
            in_row += 1;
        } else {
            in_row = 1;
        }
        if in_row < 3 {
            if !out.is_empty() && !out.ends_with('-') {
                out.push(',');
            }
            out += &teeth[i];
        } else if in_row == 3 {
            out.push('-');
        }
    }
    if !out.is_empty() && !out.ends_with('-') {
        out.push(',');
    }
    out += &teeth[teeth.len() - 1];
    out
}

/// Tooth.GetQuadrant.
fn quadrant(t: &str) -> &'static str {
    if !is_valid_tooth(t) {
        return "";
    }
    match tooth_to_int(t) {
        1..=8 => "UR",
        9..=16 => "UL",
        17..=24 => "LL",
        25..=32 => "LR",
        _ => "",
    }
}

/// C#'s culture string comparison, near enough for codes, tooth ranges and numbers.
fn culture_cmp(a: &str, b: &str) -> Ordering {
    crate::format::compare_codes(a, b)
}

impl Session {
    /// The rows of the progress notes for a patient.
    pub fn prog_notes(&mut self, pat_num: i64, f: &ProgFilters) -> Result<Vec<ProgRow>> {
        let colors = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ProgNoteColors.0,))?;
        let misc = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::MiscColors.0,))?;
        let color = |i: usize| colors.get(i).map_or(0, |d| d.item_color);
        let users: HashMap<i64, String> = self.db.select::<Userod>("", ())?.into_iter().map(|u| (u.user_num, u.user_name)).collect();
        let defs_all = self.db.select::<Def>("ORDER BY Category, ItemOrder", ())?;
        let def_by_num: HashMap<i64, &Def> = defs_all.iter().map(|d| (d.def_num, d)).collect();
        let def_name = |n: i64| def_by_num.get(&n).map_or(String::new(), |d| d.item_name.clone());
        let today = self.db.now()?.date();
        let white = -1i32;
        let mut rows: Vec<ProgRow> = vec![];
        let mut lab_rows: Vec<ProgRow> = vec![];
        if f.treat_plan || f.completed || f.existing || f.referred || f.conditions {
            let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND (ProcStatus != 6 OR IsLocked = 1) ORDER BY ProcDate", (pat_num,))?;
            let notes = self.db.select::<ProcNote>("WHERE PatNum = ? ORDER BY EntryDateTime", (pat_num,))?;
            let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
            let provs: HashMap<i64, Provider> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p)).collect();
            let clinics: HashMap<i64, Clinic> = self.db.select::<Clinic>("", ())?.into_iter().map(|c| (c.clinic_num, c)).collect();
            let appts: HashMap<i64, Appointment> = self.db.select::<Appointment>("WHERE PatNum = ?", (pat_num,))?.into_iter().map(|a| (a.apt_num, a)).collect();
            for p in procs {
                let code = codes.get(&p.code_num).cloned().unwrap_or_default();
                let mut r = ProgRow { proc_num: p.proc_num, proc_status: Some(p.proc_status), priority: p.priority, tooth_range: p.tooth_range.clone(), raw_tooth: p.tooth_num.clone(), surf_raw: p.surf.clone(), proc_num_lab: p.proc_num_lab, pat_num, hide_graphics: p.hide_graphics, ..Default::default() };
                // The appointment, when scheduled, broken or complete.
                let apt_dt = appts.get(&p.apt_num).filter(|a| matches!(a.apt_status, ApptStatus::Scheduled | ApptStatus::Broken | ApptStatus::Complete)).map(|a| a.apt_date_time);
                r.clinic = clinics.get(&p.clinic_num).map_or(String::new(), |c| c.abbr.clone());
                r.color_back = argb(white);
                if apt_dt.is_some_and(|d| d.date() == today) {
                    r.color_back = argb(misc.get(6).map_or(0, |d| d.item_color));
                }
                r.color_text = argb(match p.proc_status {
                    ProcStat::TP | ProcStat::TPi => color(0),
                    ProcStat::C => color(1),
                    ProcStat::EC => color(2),
                    ProcStat::EO => color(3),
                    ProcStat::R => color(4),
                    ProcStat::D => -16777216,
                    ProcStat::Cn => color(22),
                    _ => 0,
                });
                r.date_entry_c = if p.date_entry_c.year() < 1880 { String::new() } else { padded(p.date_entry_c) };
                r.date_tp = if p.date_tp.year() < 1880 { String::new() } else { padded(p.date_tp) };
                r.description = if code.layman_term.is_empty() { code.descript.clone() } else { code.layman_term.clone() };
                if !p.tooth_range.is_empty() {
                    r.description += &format!(" #{}", display_range(&p.tooth_range));
                }
                r.dx = def_by_num.get(&p.dx).map_or(String::new(), |d| d.item_value.clone());
                r.is_locked = if p.is_locked { "X".into() } else { String::new() };
                let mut mine: Vec<&ProcNote> = notes.iter().filter(|n| n.proc_num == p.proc_num).collect();
                mine.sort_by(|a, b| b.entry_date_time.cmp(&a.entry_date_time));
                if f.proc_notes {
                    r.note = mine.first().map_or(String::new(), |n| n.note.clone());
                }
                if let Some(n) = mine.first() {
                    r.user = users.get(&n.user_num).cloned().unwrap_or_default();
                    r.signature = if n.signature.is_empty() { String::new() } else { "Signed".into() };
                }
                r.priority_text = def_name(p.priority);
                r.proc_code = code.proc_code.clone();
                r.proc_date = p.proc_date.and_hms_opt(0, 0, 0).unwrap();
                r.proc_date_text = if p.proc_date.year() < 1880 { String::new() } else { padded(p.proc_date) };
                let qty = p.unit_qty + p.base_units;
                let amt = if qty > 0 { p.proc_fee * qty as f64 } else { p.proc_fee };
                r.proc_fee = format!("{amt:.2}");
                r.proc_status_text = p.proc_status.name().to_string();
                if p.proc_status == ProcStat::D && p.is_locked {
                    r.proc_status_text = "Invalid".into();
                    r.description = format!("-invalid- {}", r.description);
                }
                if p.proc_time != chrono::TimeDelta::zero() {
                    r.proc_time = short_hm(p.proc_date.and_hms_opt(0, 0, 0).unwrap() + p.proc_time);
                }
                r.prognosis = def_name(p.prognosis);
                r.prov = provs.get(&p.prov_num).map_or(String::new(), |x| x.abbr.clone());
                r.quadrant = match code.treat_area {
                    TreatmentArea::Tooth | TreatmentArea::Surf => quadrant(&p.tooth_num).to_string(),
                    TreatmentArea::Quad => p.surf.clone(),
                    TreatmentArea::ToothRange => {
                        let teeth: Vec<&str> = p.tooth_range.split(',').collect();
                        let q0 = quadrant(teeth[0]);
                        if teeth.iter().all(|t| quadrant(t) == q0) { q0.to_string() } else { String::new() }
                    }
                    _ => String::new(),
                };
                r.surf = match code.treat_area {
                    TreatmentArea::Surf => surf_to_db(&p.surf, &p.tooth_num),
                    TreatmentArea::Sextant => p.surf.clone(),
                    _ => p.surf.clone(),
                };
                r.tooth_num = p.tooth_num.clone();
                if p.proc_num_lab == 0 {
                    rows.push(r);
                } else {
                    r.description = format!("^ ^ {}", r.description);
                    lab_rows.push(r);
                }
            }
        }
        if f.commlog {
            let types = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::CommLogTypes.0,))?;
            let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
            let who = if f.super_family_commlog && pat.super_family > 0 {
                self.db.select::<Patient>("WHERE Guarantor = ? OR SuperFamily = ?", (pat.guarantor, pat.super_family))?
            } else if f.family_commlog || f.super_family_commlog {
                self.db.select::<Patient>("WHERE Guarantor = ?", (pat.guarantor,))?
            } else {
                vec![pat.clone()]
            };
            let names: HashMap<i64, (String, String)> = who.iter().map(|p| (p.pat_num, (p.f_name.clone(), p.l_name.clone()))).collect();
            let mut comms: Vec<Commlog> = vec![];
            for p in &who {
                comms.extend(self.db.select::<Commlog>("WHERE PatNum = ?", (p.pat_num,))?);
            }
            // Podium's commlogs are hidden unless its program says to show them.
            let podium = self.db.select::<Program>("WHERE ProgName = 'Podium'", ())?.pop();
            let show_podium = match &podium {
                Some(pg) => self.db.select::<ProgramProperty>("WHERE ProgramNum = ? AND PropertyDesc = 'Show Commlogs in Chart and Account'", (pg.program_num,))?.first().is_some_and(|x| x.property_value == "1"),
                None => false,
            };
            let podium_num = podium.map_or(0, |p| p.program_num);
            comms.retain(|c| show_podium || c.comm_source != CommItemSource::ProgramLink || c.program_num != podium_num);
            comms.sort_by(|a, b| a.comm_date_time.cmp(&b.comm_date_time));
            for c in comms {
                let mut r = ProgRow { commlog_num: c.commlog_num, pat_num: c.pat_num, ..Default::default() };
                r.color_back = argb(white);
                let t = types.iter().find(|d| d.def_num == c.comm_type);
                r.color_text = argb(match t {
                    Some(d) if d.item_color != 0 => d.item_color,
                    _ => color(6),
                });
                r.comm_source = c.comm_source.0.to_string();
                r.comm_type = t.map_or(String::new(), |d| d.item_value.clone());
                let prefix = if c.pat_num == pat_num {
                    String::new()
                } else {
                    let (f_name, l_name) = names.get(&c.pat_num).cloned().unwrap_or_default();
                    if f_name.is_empty() { format!("({l_name}) ") } else { format!("({f_name}) ") }
                };
                r.description = format!("{prefix}Comm - {}", t.map_or(String::new(), |d| d.item_name.clone()));
                if c.date_time_end.year() > 1880 {
                    r.length = hmm((c.date_time_end - c.comm_date_time).num_minutes());
                }
                r.note = c.note.clone();
                r.proc_date = c.comm_date_time;
                r.proc_date_text = if c.comm_date_time.year() < 1880 { String::new() } else { padded(c.comm_date_time.date()) };
                if c.comm_date_time.time() != chrono::NaiveTime::MIN {
                    r.proc_time = short_hm(c.comm_date_time);
                }
                r.signature = if c.signature.is_empty() { String::new() } else { "Signed".into() };
                r.user = users.get(&c.user_num).cloned().unwrap_or_default();
                rows.push(r);
            }
        }
        if f.form_pat {
            for fp in self.db.select::<FormPat>("WHERE PatNum = ? ORDER BY FormDateTime", (pat_num,))? {
                let d = fp.form_date_time;
                let mut r = ProgRow { form_pat_num: fp.form_pat_num, color_back: argb(white), color_text: argb(color(6)), description: "Questionnaire".into(), ..Default::default() };
                if d.time() != chrono::NaiveTime::MIN {
                    r.proc_time = short_hm(d);
                }
                r.proc_date_text = if d.year() < 1880 { String::new() } else { padded(d.date()) };
                // 24.3 stores the date as text in the DateTime column, so the time is lost.
                r.proc_date = d.date().and_hms_opt(0, 0, 0).unwrap();
                rows.push(r);
            }
        }
        if f.rx {
            let pharmacies: HashMap<i64, String> = self.db.select::<Pharmacy>("", ())?.into_iter().map(|p| (p.pharmacy_num, p.store_name)).collect();
            let provs: HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
            for rx in self.db.select::<RxPat>("WHERE PatNum = ? ORDER BY RxDate", (pat_num,))? {
                let mut r = ProgRow { rx_num: rx.rx_num, color_back: argb(white), color_text: argb(color(5)), ..Default::default() };
                r.description = format!("Rx - {} - #{}", rx.drug, rx.disp);
                if rx.pharmacy_num != 0 {
                    r.description += &format!("\r\n{}", pharmacies.get(&rx.pharmacy_num).cloned().unwrap_or_default());
                }
                r.note = rx.notes.clone();
                let d = rx.rx_date;
                r.proc_date_text = if d.year() < 1880 { String::new() } else { padded(d) };
                r.proc_date = d.and_hms_opt(0, 0, 0).unwrap();
                r.prov = provs.get(&rx.prov_num).cloned().unwrap_or_default();
                if rx.rx_type.0 != 0 {
                    let desc = match rx.rx_type.0 {
                        1 => "Logicoy",
                        2 => "Bamboo",
                        _ => "",
                    };
                    r.description = format!("PDMP Access: {desc}\nTime Accessed: {}", short_time(rx.date_t_stamp));
                    r.color_text = argb(-16777216);
                    r.user = users.get(&rx.user_num).cloned().unwrap_or_default();
                }
                rows.push(r);
            }
        }
        if f.lab_cases {
            let labs = self.db.select::<LabCase>("WHERE PatNum = ? ORDER BY DateTimeCreated", (pat_num,))?;
            for l in labs {
                let Some(lab) = self.db.select_one::<Laboratory>(l.laboratory_num)? else { continue };
                let mut r = ProgRow { lab_case_num: l.lab_case_num, ..Default::default() };
                r.color_back = argb(white);
                r.color_text = argb(color(7));
                r.description = format!("LabCase - {} {}", lab.description, lab.phone);
                if l.date_time_due.year() > 1880 {
                    let d = l.date_time_due;
                    r.description += &format!("\r\nDue {} {} {}", d.format("%a"), short_date(d.date()), short_time(d));
                }
                if l.date_time_checked.year() > 1880 {
                    r.description += "\r\nQuality Checked";
                } else if l.date_time_recd.year() > 1880 {
                    r.description += "\r\nReceived";
                } else if l.date_time_sent.year() > 1880 {
                    r.description += "\r\nSent";
                }
                r.note = l.instructions.clone();
                r.proc_date = l.date_time_created;
                r.proc_date_text = if l.date_time_created.year() < 1880 { String::new() } else { padded(l.date_time_created.date()) };
                if l.date_time_created.time() != chrono::NaiveTime::MIN {
                    r.proc_time = short_hm(l.date_time_created);
                }
                rows.push(r);
            }
        }
        if f.tasks {
            let mut fam: Vec<i64> = {
                let g = self.db.select_one::<Patient>(pat_num)?.map_or(pat_num, |p| p.guarantor);
                self.db.select::<Patient>("WHERE Guarantor = ?", (g,))?.iter().map(|p| p.pat_num).collect()
            };
            if fam.is_empty() {
                // The family always holds the patient; a patient row gone mid-read must not give "IN ()".
                fam.push(pat_num);
            }
            let fam_list = fam.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT task.TaskNum,task.TaskListNum,task.DateTask,task.Descript,task.TaskStatus,task.DateTimeEntry,task.UserNum,task.ObjectType,fampat.FName,fampat.PatNum \
                 FROM patient pat INNER JOIN patient fampat ON fampat.Guarantor=pat.Guarantor \
                 INNER JOIN task ON task.KeyNum=fampat.PatNum AND task.ObjectType=1 \
                 WHERE pat.PatNum={pat_num} GROUP BY task.TaskNum \
                 UNION ALL \
                 SELECT task.TaskNum,task.TaskListNum,task.DateTask,task.Descript,task.TaskStatus,task.DateTimeEntry,task.UserNum,task.ObjectType,patient.FName,patient.PatNum \
                 FROM task INNER JOIN appointment ON appointment.AptNum=task.KeyNum AND task.ObjectType=2 \
                 LEFT JOIN patient ON patient.PatNum=appointment.PatNum \
                 WHERE appointment.PatNum IN ({fam_list}) GROUP BY task.TaskNum ORDER BY DateTimeEntry"
            );
            let lists = self.db.select::<TaskList>("", ())?;
            for t in self.db.rows(&sql, ())? {
                let task_num = t[0].as_i64();
                let mut r = ProgRow { task_num, color_text: argb(color(18)), color_back: argb(color(19)), ..Default::default() };
                let mut txt = String::new();
                let obj = t[7].as_i64();
                if (obj == 1 || obj == 2) && t[9].as_i64() != pat_num {
                    txt = format!("({}) ", t[8].as_str());
                }
                if t[4].as_i64() == 2 {
                    txt += "Completed ";
                    r.color_text = argb(color(20));
                    r.color_back = argb(color(21));
                }
                // TaskLists.GetFullPath.
                let mut path = String::new();
                if let Some(mut l) = lists.iter().find(|l| l.task_list_num == t[1].as_i64()) {
                    path = l.descript.clone();
                    while l.parent != 0 {
                        let Some(p) = lists.iter().find(|x| x.task_list_num == l.parent) else { break };
                        path = format!("{}/{}", p.descript, path);
                        l = p;
                    }
                }
                r.description = format!("{txt}Task - In List: {path}");
                let descript = t[3].as_str();
                let mut note = String::new();
                if !descript.starts_with("==") {
                    note += &format!("{} - ", users.get(&t[6].as_i64()).cloned().unwrap_or_default());
                }
                note += &descript;
                for n in self.db.select::<TaskNote>("WHERE TaskNum = ? ORDER BY DateTimeNote", (task_num,))? {
                    note += &format!("\r\n=={} - {} {} - {}", users.get(&n.user_num).cloned().unwrap_or_default(), short_date(n.date_time_note.date()), short_time(n.date_time_note), n.note);
                }
                r.note = note;
                r.pat_num = t[9].as_i64();
                let mut d = t[2].as_date_time();
                if d.year() < 1880 {
                    d = t[5].as_date_time();
                    r.proc_date_text = if d.year() < 1880 { String::new() } else { short_date(d.date()) };
                } else {
                    r.proc_date_text = padded(d.date());
                }
                if d.time() != chrono::NaiveTime::MIN {
                    r.proc_time = short_hm(d);
                }
                r.proc_date = d;
                rows.push(r);
            }
        }
        // Appointments: all of them when shown, otherwise the planned ones.
        let appts = if f.appointments {
            self.db.select::<Appointment>("WHERE PatNum = ? ORDER BY AptDateTime", (pat_num,))?
        } else {
            self.db.select::<Appointment>("WHERE PatNum = ? AND AptStatus = ? ORDER BY AptDateTime", (pat_num, ApptStatus::Planned.0))?
        };
        for a in appts {
            let d = a.apt_date_time;
            let mut r = ProgRow { apt_num: a.apt_num, ..Default::default() };
            r.color_text = argb(color(8));
            r.description = format!("Appointment - {}\r\n{}", short_time(d), a.proc_descript);
            if d.date() == today {
                r.color_back = argb(color(9));
                r.color_text = argb(color(8));
            } else if d.date() < today {
                r.color_back = argb(color(11));
                r.color_text = argb(color(10));
            } else {
                r.color_back = argb(color(13));
                r.color_text = argb(color(12));
            }
            match a.apt_status {
                ApptStatus::Broken => {
                    r.color_text = argb(color(14));
                    r.color_back = argb(color(15));
                    r.description = format!("BROKEN Appointment - {}\r\n{}", short_time(d), a.proc_descript);
                }
                ApptStatus::UnschedList => {
                    r.color_text = argb(color(14));
                    r.color_back = argb(color(15));
                    r.description = format!("UNSCHEDULED Appointment - {}\r\n{}", short_time(d), a.proc_descript);
                }
                ApptStatus::Planned => {
                    r.color_text = argb(color(16));
                    r.color_back = argb(color(17));
                    r.description = format!("PLANNED Appointment\r\n{}", a.proc_descript);
                }
                ApptStatus::PtNote => {
                    r.color_text = argb(color(18));
                    r.color_back = argb(color(19));
                    r.description = format!("*** Patient NOTE  *** - {}", short_time(d));
                }
                ApptStatus::PtNoteCompleted => {
                    r.color_text = argb(color(20));
                    r.color_back = argb(color(21));
                    r.description = format!("** Complete Patient NOTE ** - {}", short_time(d));
                }
                _ => {}
            }
            if !a.pattern.is_empty() {
                r.length = hmm(a.pattern.len() as i64 * 5);
            }
            r.note = a.note.clone();
            r.proc_date_text = if d.year() < 1880 { String::new() } else { padded(d.date()) };
            if d.time() != chrono::NaiveTime::MIN {
                r.proc_time = short_hm(d);
            }
            r.proc_date = d;
            rows.push(r);
        }
        if f.email {
            for e in self.db.select::<EmailMessage>("WHERE PatNum = ? AND SentOrReceived NOT IN (13,12) ORDER BY MsgDateTime", (pat_num,))? {
                let mut r = ProgRow { email_message_num: e.email_message_num, color_back: argb(white), color_text: argb(color(6)), email_hide_in: e.hide_in.0, email_html_type: e.html_type.0, ..Default::default() };
                let unsent = if e.sent_or_received.0 == 0 { "(unsent) " } else { "" };
                r.description = format!("Email - {unsent}{}", e.subject);
                r.note = e.body_text.clone();
                let d = e.msg_date_time;
                r.proc_date_text = if d.year() < 1880 { String::new() } else { padded(d.date()) };
                r.proc_date = d;
                if d.time() != chrono::NaiveTime::MIN {
                    r.proc_time = short_hm(d);
                }
                r.user = users.get(&e.user_num).cloned().unwrap_or_default();
                rows.push(r);
            }
        }
        if f.sheets_eforms {
            let sigs = |s: &mut Session, sql: &str| -> Result<Vec<Vec<cd_model::table::Val>>> { Ok(s.db.rows(sql, ())?) };
            // With patient clones on, every sheet of any clone or the master of the clones (Patients.GetClonePatNumsAll),
            // the clones' first names in front of their sheets' descriptions.
            let clones_on = self.db.pref("ShowFeaturePatientClone")?.as_deref() == Some("1");
            let mut clone_names: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
            let mut pat_where = format!("sheet.PatNum={pat_num}");
            if clones_on {
                let clones = self.clone_pat_nums_all(pat_num)?;
                if !clones.is_empty() {
                    pat_where += &format!(" OR PatNum IN({})", clones.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
                }
                for c in clones {
                    if let Some(p) = self.db.select_one::<Patient>(c)? {
                        clone_names.insert(c, p.f_name);
                    }
                }
            }
            let sheet_sql = format!(
                "SELECT PatNum,Description,sheet.SheetNum,sheet.DocNum,sheet.IsDeleted,DateTimeSheet,SheetType,AVG(CASE WHEN FieldValue!='' THEN 1 ELSE 0 END) AS SigPresent \
                 FROM sheet LEFT JOIN sheetfield ON sheet.SheetNum=sheetfield.SheetNum AND sheetfield.FieldType=9 \
                 WHERE ({pat_where}) AND SheetType!=5 AND SheetType!=12 AND IsDeleted=0 \
                 GROUP BY sheet.SheetNum,PatNum,Description,DateTimeSheet,SheetType ORDER BY DateTimeSheet"
            );
            for x in sigs(self, &sheet_sql)? {
                let d = x[5].as_date_time();
                let mut r = ProgRow { sheet_num: x[2].as_i64(), doc_num: x[3].as_i64(), color_back: argb(white), color_text: argb(-16777216), ..Default::default() };
                if d.year() >= 1880 {
                    r.date_entry_c = padded(d.date());
                    r.date_tp = padded(d.date());
                    r.proc_date_text = padded(d.date());
                }
                r.description = String::new();
                if clones_on && x[0].as_i64() != pat_num {
                    if let Some(f) = clone_names.get(&x[0].as_i64()).filter(|f| !f.trim().is_empty()) {
                        r.description = format!("({f}) ");
                    }
                }
                r.description += &x[1].as_str();
                if x[4].as_i64() == 1 {
                    r.description += " (deleted)";
                }
                r.proc_date = d;
                if d.time() != chrono::NaiveTime::MIN {
                    r.proc_time = short_hm(d);
                }
                r.signature = sig_text(x[7].as_f64());
                rows.push(r);
            }
            let eform_sql = format!(
                "SELECT eform.PatNum,Description,eform.EFormNum,DateTimeShown,AVG(CASE WHEN ValueString!='' THEN 1 ELSE 0 END) AS SigPresent \
                 FROM eform LEFT JOIN eformfield ON eform.EFormNum=eformfield.EFormNum AND eformfield.FieldType=5 \
                 WHERE (eform.PatNum={pat_num}) GROUP BY eform.EFormNum,eform.PatNum,Description,DateTimeShown ORDER BY DateTimeShown"
            );
            for x in sigs(self, &eform_sql)? {
                let d = x[3].as_date_time();
                let mut r = ProgRow { eform_num: x[2].as_i64(), color_back: argb(white), color_text: argb(-16777216), ..Default::default() };
                if d.year() >= 1880 {
                    r.date_entry_c = padded(d.date());
                    r.date_tp = padded(d.date());
                    r.proc_date_text = padded(d.date());
                }
                r.description = x[1].as_str();
                r.proc_date = d;
                if d.time() != chrono::NaiveTime::MIN {
                    r.proc_time = short_hm(d);
                }
                r.signature = sig_text(x[4].as_f64());
                rows.push(r);
            }
        }
        // CompareChartRowsProper, with .NET's List.Sort.
        let prio_order: HashMap<i64, usize> = defs_all.iter().filter(|d| d.category == DefCat::TxPriorities).enumerate().map(|(i, d)| (d.def_num, i)).collect();
        crate::dotnet_sort::sort_by(&mut rows, |x, y| compare_rows(x, y, &prio_order));
        for l in lab_rows {
            if let Some(i) = rows.iter().position(|r| r.proc_num == l.proc_num_lab) {
                rows.insert(i + 1, l);
            }
        }
        Ok(rows)
    }
}

/// MarkupEdit.ConvertMarkupToPlainText, roughly: tags and wiki brackets removed.
fn strip_markup(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("[[", "").replace("]]", "")
}

/// "Signed" when every signature box is filled, "Partial" when some are.
fn sig_text(avg: f64) -> String {
    if avg == 1.0 {
        "Signed".into()
    } else if avg == 0.0 {
        String::new()
    } else {
        "Partial".into()
    }
}

fn kind(r: &ProgRow) -> i32 {
    if r.apt_num != 0 {
        0
    } else if r.proc_num != 0 {
        1
    } else if r.commlog_num != 0 || r.task_num != 0 {
        2
    } else if r.email_message_num != 0 {
        3
    } else if r.lab_case_num != 0 {
        4
    } else if r.rx_num != 0 {
        5
    } else if r.sheet_num != 0 {
        6
    } else {
        0
    }
}

/// ChartModules.CompareChartRowsProper.
fn compare_rows(x: &ProgRow, y: &ProgRow, prio_order: &HashMap<i64, usize>) -> Ordering {
    if x.proc_date.date() != y.proc_date.date() {
        return x.proc_date.date().cmp(&y.proc_date.date());
    }
    let (kx, ky) = (kind(x), kind(y));
    if kx != ky {
        return kx.cmp(&ky);
    }
    if x.proc_num != 0 && y.proc_num != 0 {
        // ProcedureLogic.CompareProcedures (DataRow).
        let rank = |s: Option<ProcStat>| match s {
            Some(ProcStat::TPi) => 0,
            Some(ProcStat::Cn) => 1,
            Some(ProcStat::TP) => 2,
            Some(ProcStat::R) => 3,
            Some(ProcStat::EO) => 4,
            Some(ProcStat::C) => 5,
            Some(ProcStat::EC) => 6,
            Some(ProcStat::D) => 7,
            _ => 0,
        };
        if x.proc_status != y.proc_status {
            return rank(x.proc_status).cmp(&rank(y.proc_status));
        }
        if x.priority != y.priority {
            if x.priority == 0 {
                return Ordering::Greater;
            }
            if y.priority == 0 {
                return Ordering::Less;
            }
            let o = |p: i64| prio_order.get(&p).map_or(-1, |i| *i as i64);
            return o(x.priority).cmp(&o(y.priority));
        }
        if x.tooth_range != y.tooth_range {
            return culture_cmp(&x.tooth_range, &y.tooth_range);
        }
        if x.raw_tooth != y.raw_tooth {
            return tooth_to_int(&x.raw_tooth).cmp(&tooth_to_int(&y.raw_tooth));
        }
        if x.proc_code != y.proc_code {
            return culture_cmp(&x.proc_code, &y.proc_code);
        }
        return culture_cmp(&x.proc_num.to_string(), &y.proc_num.to_string());
    }
    x.proc_date.cmp(&y.proc_date)
}

impl ProgRow {
    /// The reference program's line for this row (for comparing).
    pub fn oracle_line(&self, pat_num: i64) -> String {
        let esc = |s: &str| s.replace('\r', "\\r").replace('\n', "\\n").replace('\t', " ");
        let vals = [
            self.apt_num.to_string(),
            self.proc_num.to_string(),
            self.commlog_num.to_string(),
            self.task_num.to_string(),
            self.email_message_num.to_string(),
            self.lab_case_num.to_string(),
            self.rx_num.to_string(),
            self.sheet_num.to_string(),
            self.form_pat_num.to_string(),
            self.eform_num.to_string(),
            self.proc_date.format("%Y-%m-%d %H:%M:%S").to_string(),
            self.color_text.clone(),
            self.color_back.clone(),
            self.proc_date_text.clone(),
            self.proc_time.clone(),
            self.tooth_num.clone(),
            self.surf.clone(),
            self.dx.clone(),
            self.description.clone(),
            self.proc_status_text.clone(),
            self.prov.clone(),
            self.proc_fee.clone(),
            self.proc_code.clone(),
            self.user.clone(),
            self.signature.clone(),
            self.note.clone(),
            self.length.clone(),
            self.clinic.clone(),
            self.is_locked.clone(),
            self.quadrant.clone(),
            self.priority_text.clone(),
            self.prognosis.clone(),
            self.date_tp.clone(),
            self.date_entry_c.clone(),
            self.comm_source.clone(),
            self.comm_type.clone(),
        ];
        format!("{pat_num}\t{}", vals.iter().map(|v| esc(v)).collect::<Vec<_>>().join("\t"))
    }
}

/// The Show checkboxes of the Chart (what the grid keeps of the rows).
#[derive(Clone, Copy, Debug)]
pub struct ProgShow {
    pub tp: bool,
    pub completed: bool,
    pub existing: bool,
    pub referred: bool,
    pub conditions: bool,
    pub appointments: bool,
    pub commlog: bool,
    pub commlog_auto: bool,
    pub family: bool,
    pub lab_cases: bool,
    pub notes: bool,
    pub rx: bool,
    pub tasks: bool,
    pub email: bool,
    pub sheets: bool,
    /// The Show tab's date range (_dateTimeShowStart/_dateTimeShowEnd; None: no limit).
    pub date_start: Option<chrono::NaiveDate>,
    pub date_end: Option<chrono::NaiveDate>,
}

impl Default for ProgShow {
    /// The default chart view (statuses TP, C, EC, R and Cn; every object type; notes).
    fn default() -> ProgShow {
        ProgShow { tp: true, completed: true, existing: true, referred: true, conditions: true, appointments: true, commlog: true, commlog_auto: true, family: true, lab_cases: true, notes: true, rx: true, tasks: true, email: true, sheets: true, date_start: None, date_end: None }
    }
}

impl ProgShow {
    pub fn filters(&self) -> ProgFilters {
        ProgFilters {
            appointments: self.appointments,
            commlog: self.commlog,
            completed: self.completed,
            conditions: self.conditions,
            existing: self.existing,
            family_commlog: self.family,
            super_family_commlog: false,
            lab_cases: self.lab_cases,
            proc_notes: self.notes,
            referred: self.referred,
            treat_plan: self.tp,
            email: self.email,
            form_pat: true,
            rx: self.rx,
            sheets_eforms: self.sheets,
            tasks: self.tasks,
        }
    }

    /// DoesGridProgRowPassFilter and ProcStatDesired (no tooth filter, no dates).
    pub fn keeps(&self, r: &ProgRow, pat_num: i64) -> bool {
        if !self.keeps_type(r, pat_num) {
            return false;
        }
        // ShouldDisplayRow's date range, after the row's own checks.
        let d = r.proc_date.date();
        if self.date_start.is_some_and(|s| s.year() > 1880 && d < s) {
            return false;
        }
        if self.date_end.is_some_and(|e| e.year() > 1880 && d > e) {
            return false;
        }
        true
    }

    fn keeps_type(&self, r: &ProgRow, pat_num: i64) -> bool {
        if r.proc_num != 0 {
            return match r.proc_status {
                Some(ProcStat::TP) => self.tp,
                Some(ProcStat::C) => self.completed,
                Some(ProcStat::EC) | Some(ProcStat::EO) => self.existing,
                Some(ProcStat::R) => self.referred,
                Some(ProcStat::D) => r.is_locked == "X" && self.completed,
                Some(ProcStat::Cn) => self.conditions,
                Some(ProcStat::TPi) => self.tp,
                _ => false,
            };
        }
        if r.commlog_num != 0 {
            if !self.commlog {
                return false;
            }
            if !self.commlog_auto && is_automated(&r.comm_type, &r.comm_source) {
                return false;
            }
            if r.pat_num != pat_num && !self.family {
                return false;
            }
            return true;
        }
        if r.rx_num != 0 {
            return self.rx;
        }
        if r.lab_case_num != 0 {
            return self.lab_cases;
        }
        if r.task_num != 0 {
            return self.tasks && (r.pat_num == pat_num || self.family);
        }
        if r.email_message_num != 0 {
            // HideInFlags.ChartProgNotes.
            return self.email && r.email_hide_in & 4 == 0;
        }
        if r.apt_num != 0 {
            return self.appointments;
        }
        if r.sheet_num != 0 {
            return self.sheets;
        }
        true
    }
}

/// Commlogs.IsAutomated.
pub fn is_automated(comm_type: &str, source: &str) -> bool {
    let names = ["APPT", "FIN", "RECALL", "MISC", "TEXT", "ODHQ", "REACT", "FHIR"];
    let Some(t) = names.iter().find(|n| n.eq_ignore_ascii_case(comm_type)) else { return false };
    source != "0" || *t == "FHIR"
}

/// Commlogs.GetNoteFirstLine.
pub fn note_first_line(v: &str) -> String {
    if let Some(i) = v.find("\r\n") {
        if i <= 38 {
            return format!("{}(...)", &v[..i]);
        }
    }
    if v.chars().count() > 38 {
        return format!("{}(...)", v.chars().take(38).collect::<String>());
    }
    v.to_string()
}

/// One column of the progress notes grid.
#[derive(Clone, Debug)]
pub struct ProgColumn {
    pub internal: String,
    pub title: String,
    pub width: f32,
}

impl Session {
    /// The chart view's columns (DisplayFields.GetForChartView), or 24.3's defaults.
    pub fn prog_columns(&mut self) -> Result<Vec<ProgColumn>> {
        let view = self.db.select::<ChartView>("ORDER BY ItemOrder LIMIT 1", ())?.pop();
        let fields = match &view {
            Some(v) => self.db.select::<DisplayField>("WHERE ChartViewNum = ? ORDER BY ItemOrder", (v.chart_view_num,))?,
            None => vec![],
        };
        if fields.is_empty() {
            let d = [("Date", 67.0), ("Th", 27.0), ("Surf", 40.0), ("Dx", 28.0), ("Description", 218.0), ("Stat", 25.0), ("Prov", 42.0), ("Amount", 48.0), ("Proc Code", 62.0), ("User", 62.0), ("Signed", 55.0)];
            return Ok(d.iter().map(|(n, w)| ProgColumn { internal: n.to_string(), title: if *n == "Proc Code" { "ADA Code".into() } else { n.to_string() }, width: *w }).collect());
        }
        Ok(fields.into_iter().map(|f| ProgColumn { title: if f.description.is_empty() { f.internal_name.clone() } else { f.description.clone() }, internal: f.internal_name, width: f.column_width as f32 }).collect())
    }
}

impl ProgRow {
    /// GridProgRowConstruction's cell for a column.
    pub fn cell(&self, internal: &str) -> String {
        match internal {
            "Date" => self.proc_date_text.clone(),
            "Time" => self.proc_time.clone(),
            "Th" => self.tooth_num.clone(),
            "Surf" => self.surf.clone(),
            "Dx" => self.dx.clone(),
            "Description" => self.description.clone(),
            "Stat" => self.proc_status_text.clone(),
            "Prov" => self.prov.clone(),
            "Amount" => self.proc_fee.clone(),
            "Proc Code" => self.proc_code.clone(),
            "User" => self.user.clone(),
            "Signed" => self.signature.clone(),
            "Priority" => self.priority_text.clone(),
            "Date Entry" => self.date_entry_c.clone(),
            "Prognosis" => self.prognosis.clone(),
            "Date TP" => self.date_tp.clone(),
            "Quadrant" => self.quadrant.clone(),
            "Length" => self.length.clone(),
            "Locked" => self.is_locked.clone(),
            "Clinic" | "ClinicDesc" => self.clinic.clone(),
            _ => String::new(),
        }
    }

    /// The note line under the row, as the grid shows it.
    pub fn grid_note(&self, show: &ProgShow) -> String {
        if !show.notes {
            return String::new();
        }
        if self.email_message_num != 0 {
            // EmailType: HTML notes show as plain text, raw HTML not at all.
            return match self.email_html_type {
                1 => strip_markup(&self.note.chars().take(30000).collect::<String>()),
                2 => "Raw HTML Email".into(),
                _ => self.note.clone(),
            };
        }
        if is_automated(&self.comm_type, &self.comm_source) {
            note_first_line(&self.note)
        } else {
            self.note.clone()
        }
    }
}

impl Session {
    /// Patients.GetClonePatNumsAll: the master of the patient's clones (the patient itself when not a clone) and every
    /// patient linked from it by clone links, recursively (PatientLinks.GetPatNumsLinkedFromRecursive).
    pub(crate) fn clone_pat_nums_all(&mut self, pat_num: i64) -> Result<Vec<i64>> {
        let linked_to = |s: &mut Session, to: i64| -> Result<Vec<i64>> {
            Ok(s.db.rows("SELECT PatNumFrom FROM patientlink WHERE PatNumTo = ? AND LinkType = 2", (to,))?.iter().map(|r| r[0].as_i64()).collect())
        };
        let from = linked_to(self, pat_num)?;
        let original = from.first().copied().unwrap_or(pat_num);
        let mut list = vec![original];
        self.add_linked_from(original, &mut list)?;
        Ok(list)
    }

    fn add_linked_from(&mut self, from: i64, list: &mut Vec<i64>) -> Result<()> {
        let tos: Vec<i64> = self.db.rows("SELECT PatNumTo FROM patientlink WHERE PatNumFrom = ? AND LinkType = 2", (from,))?.iter().map(|r| r[0].as_i64()).collect();
        for to in tos {
            if list.contains(&to) {
                continue;
            }
            list.push(to);
            self.add_linked_from(to, list)?;
        }
        Ok(())
    }
}
