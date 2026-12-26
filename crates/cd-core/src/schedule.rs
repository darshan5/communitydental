//! One day of the appointment book, read only (ControlAppt, ControlApptPanel and Appointments.GetPeriodApptsTable in 24.3).
use crate::format::{age_string, short_date};
use crate::{Result, Session};
use cd_model::table::MIN_DATE;
use cd_model::*;
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike};
use std::collections::HashMap;

mod week;
pub use week::{week_start, Week};

/// Appointment lengths are stored as a pattern, one character for every five minutes ('X' provider, '/' assistant).
pub const PATTERN_MINUTES: i64 = 5;

/// Statuses that take a place in an operatory. Planned and unscheduled appointments are lists, not on the book.
const ON_BOOK: [ApptStatus; 6] =
    [ApptStatus::Scheduled, ApptStatus::Complete, ApptStatus::ASAP, ApptStatus::Broken, ApptStatus::PtNote, ApptStatus::PtNoteCompleted];

/// Colors of the book (AppointmentColors definitions), as 0xRRGGBB.
#[derive(Clone, Debug)]
pub struct BookColors {
    pub open: u32,
    pub closed: u32,
    pub holiday: u32,
    pub complete: u32,
    pub pt_note: u32,
    pub pt_note_complete: u32,
    pub blockout_text: u32,
}
impl Default for BookColors {
    fn default() -> Self {
        BookColors { open: 0xFFFFFF, closed: 0xDBDBDB, holiday: 0xFF8080, complete: 0xE0E0E0, pt_note: 0xF0F0F0, pt_note_complete: 0x808080, blockout_text: 0x000000 }
    }
}

/// A span of the day, in minutes from midnight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: i64,
    pub end: i64,
}

#[derive(Clone, Debug)]
pub struct Strip {
    pub span: Span,
    pub color: u32,
    /// Secondary providers' bars sit to the right of the primary's.
    pub secondary: bool,
}

#[derive(Clone, Debug)]
pub struct Column {
    pub op_num: i64,
    pub name: String,
    pub abbrev: String,
    /// The provider color of the operatory's dentist (or hygienist in a hygiene operatory).
    pub header_color: Option<u32>,
    /// Times a provider is scheduled in this operatory. The rest of the day is drawn as closed.
    pub open: Vec<Span>,
    /// Provider bars down the left edge, for schedules assigned to this operatory.
    pub strips: Vec<Strip>,
}

#[derive(Clone, Debug)]
pub struct ProvBar {
    pub prov_num: i64,
    pub abbr: String,
    pub color: u32,
    pub open: Vec<Span>,
    /// For each increment of the day, how many appointments use this provider's time (the 'X' of the pattern).
    pub booked: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Blockout {
    pub column: usize,
    pub span: Span,
    pub color: u32,
    pub text: String,
}

/// One text element of an appointment, from the appointment view.
#[derive(Clone, Debug)]
pub struct Element {
    pub desc: String,
    pub text: String,
    /// ProcsColored: each procedure in its own color.
    pub segments: Vec<(String, u32)>,
    pub color: u32,
    pub align: ApptViewAlignment,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub apt_num: i64,
    pub pat_num: i64,
    pub column: usize,
    /// Side by side with other appointments booked at the same time in the same operatory: `lane` of `lanes`.
    pub lane: usize,
    pub lanes: usize,
    pub start: NaiveDateTime,
    pub minutes: i64,
    pub status: ApptStatus,
    pub back_color: u32,
    pub prov_color: u32,
    pub prov_color2: u32,
    /// The time patterns, one character per five minutes.
    pub pattern: String,
    pub pattern2: String,
    pub prov_bar_text: String,
    pub elements: Vec<Element>,
    pub confirmed_color: Option<u32>,
    // For the tooltip.
    pub patient: String,
    pub procedures: String,
    pub note: String,
    pub provider: String,
    pub confirmed: String,
}

impl Block {
    pub fn end(&self) -> NaiveDateTime {
        self.start + TimeDelta::minutes(self.minutes)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Day {
    pub date: NaiveDate,
    /// The appointment view shown, and the ones to choose from.
    pub view: i64,
    pub views: Vec<(i64, String)>,
    pub columns: Vec<Column>,
    pub prov_bars: Vec<ProvBar>,
    pub blocks: Vec<Block>,
    pub blockouts: Vec<Blockout>,
    pub colors: BookColors,
    pub holiday: bool,
    /// Booked in an operatory that is not shown: counted so that nobody thinks the day is free.
    pub hidden: usize,
    /// Minutes per increment (preference AppointmentTimeIncrement) and rows per increment (the view).
    pub increment: i64,
    pub rows_per_incr: i64,
    /// Where the book first scrolls to, in minutes from midnight.
    pub scroll_start: i64,
    pub stack_ur: ApptViewStackBehavior,
    pub stack_lr: ApptViewStackBehavior,
    /// Width of the provider bar on the left of each appointment (preference ApptProvbarWidth).
    pub prov_bar_width: f32,
}

impl Day {
    /// The whole day is drawn, as in the original; it opens scrolled to the view's start time.
    pub fn hours(&self) -> (u32, u32) {
        (0, 24)
    }
}

/// Stored colors are signed ARGB numbers. A transparent value (0) means none.
pub fn rgb(argb: i32) -> Option<u32> {
    let v = argb as u32;
    (v >> 24 != 0).then_some(v & 0xFF_FFFF)
}

/// Providers.GetColor: white for none or transparent.
fn prov_color(p: Option<&Provider>) -> u32 {
    p.and_then(|p| rgb(p.prov_color)).unwrap_or(0xFFFFFF)
}

fn minutes(t: TimeDelta) -> i64 {
    t.num_minutes()
}

impl Session {
    /// `view`: an appointment view, or None for the user's own (or the computer's, or the built-in default).
    pub fn schedule(&mut self, date: NaiveDate, view: Option<i64>) -> Result<Day> {
        self.require(EnumPermType::AppointmentsModule)?;
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let cur_clinic = if clinics_on { crate::clinics::current() } else { 0 };
        // ApptViews.GetForClinic(Clinics.ClinicNum): a clinic's own views, or every view at headquarters.
        let views: Vec<ApptView> = self.db.select::<ApptView>("ORDER BY ItemOrder", ())?.into_iter().filter(|v| cur_clinic == 0 || v.clinic_num == cur_clinic).collect();
        let view_num = match view {
            Some(v) => v,
            None => self.default_view()?,
        };
        let view = views.iter().find(|v| v.appt_view_num == view_num).cloned();
        let items = match &view {
            Some(v) => self.db.select::<ApptViewItem>("WHERE ApptViewNum = ? ORDER BY ElementOrder, ApptViewItemNum", (v.appt_view_num,))?,
            None => vec![],
        };
        let all_ops = self.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder, OperatoryNum", ())?;
        let all_provs = self.db.select::<Provider>("ORDER BY ItemOrder, ProvNum", ())?;
        let (ops, provs): (Vec<Operatory>, Vec<Provider>) = match &view {
            // ApptViewItemL.FillForApptView's none view: the clinic's operatories (all at headquarters or without
            // clinics); with clinics on, the providers are those operatories' dentists and hygienists.
            None if clinics_on => {
                let ops: Vec<Operatory> = all_ops.iter().filter(|o| cur_clinic == 0 || o.clinic_num == cur_clinic).cloned().collect();
                let mut provs: Vec<Provider> = Vec::new();
                for o in &ops {
                    for n in [o.prov_dentist, o.prov_hygienist] {
                        if let Some(p) = all_provs.iter().find(|p| p.prov_num == n) {
                            if !provs.iter().any(|x| x.prov_num == p.prov_num) {
                                provs.push(p.clone());
                            }
                        }
                    }
                }
                (ops, provs)
            }
            None => (all_ops.clone(), all_provs.iter().filter(|p| !p.is_hidden).cloned().collect()),
            Some(_) => (
                all_ops.iter().filter(|o| items.iter().any(|i| i.op_num == o.operatory_num)).cloned().collect(),
                all_provs.iter().filter(|p| items.iter().any(|i| i.prov_num == p.prov_num)).cloned().collect(),
            ),
        };
        let prov_by_num: HashMap<i64, &Provider> = all_provs.iter().map(|p| (p.prov_num, p)).collect();
        let defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::AppointmentColors.0,))?;
        let def_color = |i: usize, fallback: u32| defs.get(i).and_then(|d| rgb(d.item_color)).unwrap_or(fallback);
        let base = BookColors::default();
        let colors = BookColors {
            open: def_color(0, base.open),
            closed: def_color(1, base.closed),
            complete: def_color(2, base.complete),
            holiday: def_color(3, base.holiday),
            blockout_text: defs.iter().filter(|d| !d.is_hidden).nth(4).and_then(|d| rgb(d.item_color)).unwrap_or(base.blockout_text),
            pt_note: def_color(5, base.pt_note),
            pt_note_complete: def_color(6, base.pt_note_complete),
        };
        let increment = self.db.pref("AppointmentTimeIncrement")?.and_then(|x| x.parse().ok()).filter(|x| [5, 10, 15].contains(x)).unwrap_or(10);
        let unassigned = self.db.pref("ScheduleProvUnassigned")?.and_then(|x| x.parse().ok()).unwrap_or(0i64);
        let date_text = date.format("%Y-%m-%d").to_string();
        let schedules = self.db.select::<Schedule>("WHERE SchedDate = ? ORDER BY StartTime, ScheduleNum", (date_text.clone(),))?;
        let sched_ops: Vec<ScheduleOp> = if schedules.is_empty() {
            vec![]
        } else {
            let nums: Vec<String> = schedules.iter().map(|s| s.schedule_num.to_string()).collect();
            self.db.select::<ScheduleOp>(&format!("WHERE ScheduleNum IN ({})", nums.join(",")), ())?
        };
        let ops_of = |s: &Schedule| -> Vec<i64> { sched_ops.iter().filter(|o| o.schedule_num == s.schedule_num && o.operatory_num != 0).map(|o| o.operatory_num).collect() };
        let span_of = |s: &Schedule| Span { start: minutes(s.start_time), end: minutes(s.stop_time) };
        let provider_scheds: Vec<&Schedule> = schedules.iter().filter(|s| s.sched_type == ScheduleType::Provider).collect();
        let mut columns = vec![];
        for o in &ops {
            // Schedules.GetProvSchedsForOp.
            let mut open = vec![];
            let mut strips = vec![];
            for s in &provider_scheds {
                let assigned = ops_of(s);
                let applies = if !assigned.is_empty() {
                    assigned.contains(&o.operatory_num)
                } else if o.prov_dentist > 0 && !o.is_hygiene {
                    s.prov_num == o.prov_dentist
                } else if o.prov_hygienist > 0 && o.is_hygiene {
                    s.prov_num == o.prov_hygienist
                } else {
                    s.prov_num == unassigned
                };
                if !applies || minutes(s.start_time) >= 24 * 60 {
                    continue;
                }
                open.push(span_of(s));
                if !assigned.is_empty() {
                    let p = prov_by_num.get(&s.prov_num).copied();
                    strips.push(Strip { span: span_of(s), color: prov_color(p), secondary: p.is_some_and(|p| p.is_secondary) });
                }
            }
            let header = if o.prov_dentist != 0 && !o.is_hygiene {
                Some(prov_color(prov_by_num.get(&o.prov_dentist).copied()))
            } else if o.prov_hygienist != 0 && o.is_hygiene {
                Some(prov_color(prov_by_num.get(&o.prov_hygienist).copied()))
            } else {
                None
            };
            columns.push(Column { op_num: o.operatory_num, name: o.op_name.clone(), abbrev: o.abbrev.clone(), header_color: header, open, strips });
        }
        let incr_per_day = (24 * 60 / increment) as usize;
        let mut prov_bars: Vec<ProvBar> = provs
            .iter()
            .map(|p| ProvBar {
                prov_num: p.prov_num,
                abbr: p.abbr.clone(),
                color: prov_color(Some(p)),
                open: provider_scheds.iter().filter(|s| s.prov_num == p.prov_num).map(|s| span_of(s)).collect(),
                booked: vec![0; incr_per_day],
            })
            .collect();
        let blockout_defs: HashMap<i64, Def> = self.db.select::<Def>("WHERE Category = ?", (DefCat::BlockoutTypes.0,))?.into_iter().map(|d| (d.def_num, d)).collect();
        let index: HashMap<i64, usize> = columns.iter().enumerate().map(|(i, c)| (c.op_num, i)).collect();
        let mut blockouts = vec![];
        for s in schedules.iter().filter(|s| s.sched_type == ScheduleType::Blockout) {
            let def = blockout_defs.get(&s.blockout_type);
            for op in ops_of(s) {
                if let Some(&column) = index.get(&op) {
                    blockouts.push(Blockout {
                        column,
                        span: span_of(s),
                        color: def.and_then(|d| rgb(d.item_color)).unwrap_or(0xFFFFFF),
                        text: format!("{}\r\n{}", def.map_or("", |d| d.item_name.as_str()), s.note),
                    });
                }
            }
        }
        let holiday = schedules.iter().any(|s| s.sched_type == ScheduleType::Practice && s.status == SchedStatus::Holiday && s.clinic_num == 0);
        let rows_per_incr = view.as_ref().map_or(1, |v| v.rows_per_incr.max(1) as i64);
        let mut day = Day {
            date,
            view: view.as_ref().map_or(0, |v| v.appt_view_num),
            views: views.iter().map(|v| (v.appt_view_num, v.description.clone())).collect(),
            columns,
            blockouts,
            colors,
            holiday,
            increment,
            rows_per_incr,
            scroll_start: view.as_ref().map_or(8 * 60, |v| minutes(v.appt_time_scroll_start)),
            stack_ur: view.as_ref().map_or(ApptViewStackBehavior::Vertical, |v| v.stack_behav_ur),
            stack_lr: view.as_ref().map_or(ApptViewStackBehavior::Vertical, |v| v.stack_behav_lr),
            prov_bar_width: self.db.pref("ApptProvbarWidth")?.and_then(|x| x.parse().ok()).unwrap_or(8.0),
            ..Default::default()
        };
        let elements = view_elements(&items, view.is_some());
        let start = date.and_time(NaiveTime::MIN);
        let fmt = |d: NaiveDateTime| d.format("%Y-%m-%d %H:%M:%S").to_string();
        let statuses: Vec<String> = ON_BOOK.iter().map(|s| s.0.to_string()).collect();
        let appts = self.db.select::<Appointment>(
            &format!("WHERE AptDateTime >= ? AND AptDateTime < ? AND AptStatus IN ({}) ORDER BY AptDateTime, AptNum", statuses.join(",")),
            (fmt(start), fmt(start + TimeDelta::days(1))),
        )?;
        if appts.is_empty() {
            day.prov_bars = prov_bars;
            return Ok(day);
        }
        let confirms: HashMap<i64, Def> =
            self.db.select::<Def>("WHERE Category = ?", (DefCat::ApptConfirmed.0,))?.into_iter().map(|d| (d.def_num, d)).collect();
        let pat_list: Vec<String> = appts.iter().map(|a| a.pat_num.to_string()).collect();
        let pats = pat_list.join(",");
        let patients: HashMap<i64, Patient> = self.db.select::<Patient>(&format!("WHERE PatNum IN ({pats})"), ())?.into_iter().map(|p| (p.pat_num, p)).collect();
        let insured: Vec<i64> = self.db.select::<PatPlan>(&format!("WHERE PatNum IN ({pats})"), ())?.into_iter().map(|p| p.pat_num).collect();
        let discounted: Vec<i64> = self.db.select::<DiscountPlanSub>(&format!("WHERE PatNum IN ({pats})"), ())?.into_iter().map(|p| p.pat_num).collect();
        // Problems and allergies flag a patient with the + of MedOrPremed, as a medical note does.
        let medical: Vec<i64> = {
            let mut v: Vec<i64> = self.db.select::<Disease>(&format!("WHERE PatNum IN ({pats}) AND ProbStatus = 0"), ())?.into_iter().map(|d| d.pat_num).collect();
            v.extend(self.db.select::<Allergy>(&format!("WHERE PatNum IN ({pats}) AND StatusIsActive = 1"), ())?.into_iter().map(|a| a.pat_num));
            v
        };
        let apt_list: Vec<String> = appts.iter().map(|a| a.apt_num.to_string()).collect();
        let labs = self.db.select::<LabCase>(&format!("WHERE AptNum IN ({})", apt_list.join(",")), ())?;
        let laboratories: HashMap<i64, String> = self.db.select::<Laboratory>("", ())?.into_iter().map(|l| (l.laboratory_num, l.description)).collect();
        let employees: HashMap<i64, String> = self.db.select::<Employee>("", ())?.into_iter().map(|e| (e.employee_num, e.f_name)).collect();
        let now = Local::now().naive_local();
        for a in appts {
            let Some(&column) = index.get(&a.op) else {
                day.hidden += 1;
                continue;
            };
            let p = patients.get(&a.pat_num).cloned().unwrap_or_default();
            let (main_prov, other_prov) = if a.prov_num != 0 && !a.is_hygiene {
                (prov_by_num.get(&a.prov_num).copied(), prov_by_num.get(&a.prov_hyg).copied())
            } else if a.prov_hyg != 0 && a.is_hygiene {
                (prov_by_num.get(&a.prov_hyg).copied(), prov_by_num.get(&a.prov_num).copied())
            } else {
                (None, None)
            };
            let (color1, color2) = if main_prov.is_some() || other_prov.is_some() { (prov_color(main_prov), prov_color(other_prov)) } else { (0xFFFFFF, 0xFFFFFF) };
            let mut back = color1;
            match a.apt_status {
                ApptStatus::Complete => back = day.colors.complete,
                ApptStatus::PtNote => back = rgb(a.color_override).filter(|_| a.color_override != 0).unwrap_or(day.colors.pt_note),
                ApptStatus::PtNoteCompleted => back = day.colors.pt_note_complete,
                _ if a.color_override != 0 => back = rgb(a.color_override).unwrap_or(back),
                _ => {}
            }
            // Late: a scheduled patient not yet arrived after the time, or arrived late.
            let arrived = a.date_time_arrived;
            let late = a.apt_status == ApptStatus::Scheduled
                && ((arrived.time() == NaiveTime::MIN && now > a.apt_date_time) || (arrived.time() > NaiveTime::MIN && arrived > a.apt_date_time));
            if late {
                if let Some(e) = elements.iter().find(|e| e.0 == "LateColor") {
                    back = e.1;
                }
            }
            let confirm = confirms.get(&a.confirmed);
            let lab_text = lab_text(labs.iter().filter(|l| l.apt_num == a.apt_num).collect(), &laboratories);
            let facts = Facts {
                appt: &a,
                patient: &p,
                insured: insured.contains(&a.pat_num),
                discounted: discounted.contains(&a.pat_num),
                medical: medical.contains(&a.pat_num),
                lab: lab_text,
                provider: provider_text(&a, &prov_by_num),
                assistant: employees.get(&a.assistant).map(|n| n.chars().take(2).collect()).unwrap_or_default(),
                now,
            };
            let texts: Vec<Element> = elements
                .iter()
                .filter(|(desc, ..)| desc != "LateColor")
                .map(|(desc, color, align)| Element {
                    desc: desc.clone(),
                    text: element_text(desc, &facts),
                    segments: if desc == "ProcsColored" && !matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) { procs_colored(&a.procs_colored, *color) } else { vec![] },
                    color: *color,
                    align: *align,
                })
                .collect();
            // ControlApptPanel.ProvBarShading: the provider's time ('X') in the bar of that provider.
            if a.apt_status != ApptStatus::Broken {
                let shown = |pattern: &str| -> Vec<char> { pattern_showing(pattern, increment, 1) };
                let first = (a.apt_date_time.hour() as i64 * 60 + a.apt_date_time.minute() as i64) / increment;
                let (bar1, bar2) = if a.is_hygiene { (a.prov_hyg, a.prov_num) } else { (a.prov_num, a.prov_hyg) };
                let p1 = shown(&a.pattern);
                if let Some(bar) = prov_bars.iter_mut().find(|b| b.prov_num == bar1) {
                    for (k, c) in p1.iter().enumerate() {
                        if *c == 'X' {
                            if let Some(slot) = bar.booked.get_mut(first as usize + k) {
                                *slot = slot.saturating_add(1);
                            }
                        }
                    }
                    if let Some(bar) = prov_bars.iter_mut().find(|b| b.prov_num == bar2) {
                        for (k, c) in shown(&a.pattern_secondary).iter().enumerate().take(p1.len()) {
                            if *c == 'X' {
                                if let Some(slot) = bar.booked.get_mut(first as usize + k) {
                                    *slot = slot.saturating_add(1);
                                }
                            }
                        }
                    }
                }
            }
            day.blocks.push(Block {
                apt_num: a.apt_num,
                pat_num: a.pat_num,
                column,
                lane: 0,
                lanes: 1,
                start: a.apt_date_time,
                minutes: (a.pattern.chars().count() as i64 * PATTERN_MINUTES).max(PATTERN_MINUTES),
                status: a.apt_status,
                back_color: back,
                prov_color: color1,
                prov_color2: color2,
                pattern: a.pattern.clone(),
                pattern2: a.pattern_secondary.clone(),
                prov_bar_text: a.prov_bar_text.clone(),
                elements: texts,
                confirmed_color: confirm.and_then(|d| rgb(d.item_color)),
                patient: name_lf_appt(&p, a.is_new_patient),
                procedures: a.proc_descript.clone(),
                note: a.note.clone(),
                provider: facts.provider.clone(),
                confirmed: confirm.map(|d| d.item_name.clone()).unwrap_or_default(),
            });
        }
        assign_lanes(&mut day.blocks);
        day.prov_bars = prov_bars;
        Ok(day)
    }

    /// The user's own view (UserodApptView), else this computer's (ComputerPref), else none.
    pub(crate) fn default_view(&mut self) -> Result<i64> {
        let user = self.user.user_num;
        // GetApptViewForUser: the user's view for this clinic, else this computer's view when the computer's clinic is
        // the current one.
        let clinic = if crate::clinics::enabled(&mut self.db)? { crate::clinics::current() } else { 0 };
        if let Some(v) = self.db.select::<UserodApptView>("WHERE UserNum = ? AND ClinicNum = ? LIMIT 1", (user, clinic))?.pop() {
            return Ok(v.appt_view_num);
        }
        let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
        Ok(self.db.select::<ComputerPref>("WHERE ComputerName = ? LIMIT 1", (computer,))?.pop().filter(|c| c.clinic_num == clinic).map_or(0, |c| c.appt_view_num))
    }
}

/// The elements an appointment shows: the view's, or the built-in default view's.
fn view_elements(items: &[ApptViewItem], has_view: bool) -> Vec<(String, u32, ApptViewAlignment)> {
    if !has_view {
        const DARK_RED: u32 = 0x8B0000;
        return [("PatientName", 0), ("ASAP", DARK_RED), ("MedUrgNote", DARK_RED), ("PremedFlag", DARK_RED), ("Lab", DARK_RED), ("Procs", 0), ("Note", 0)]
            .into_iter()
            .map(|(d, c)| (d.to_string(), c, ApptViewAlignment::Main))
            .collect();
    }
    items
        .iter()
        .filter(|i| !i.element_desc.is_empty())
        .map(|i| (i.element_desc.clone(), (i.element_color as u32) & 0xFF_FFFF, i.element_alignment))
        .collect()
}

struct Facts<'a> {
    appt: &'a Appointment,
    patient: &'a Patient,
    insured: bool,
    discounted: bool,
    medical: bool,
    lab: String,
    provider: String,
    assistant: String,
    now: NaiveDateTime,
}

/// PatientLogic.GetNameLF, with "NP-" for a new patient.
fn name_lf_appt(p: &Patient, new_patient: bool) -> String {
    let name = if p.l_name.is_empty() {
        String::new()
    } else if p.preferred.is_empty() {
        format!("{}, {} {}", p.l_name, p.f_name, p.middle_i)
    } else {
        format!("{}, '{}' {} {}", p.l_name, p.preferred, p.f_name, p.middle_i)
    };
    if new_patient { format!("NP-{name}") } else { name }
}

fn provider_text(a: &Appointment, provs: &HashMap<i64, &Provider>) -> String {
    let abbr = |n: i64| provs.get(&n).map(|p| if p.is_hidden { format!("{} (hidden)", p.abbr) } else { p.abbr.clone() }).unwrap_or_default();
    if a.is_hygiene && a.prov_hyg != 0 {
        let mut s = abbr(a.prov_hyg);
        if a.prov_num != 0 {
            s += &format!(" ({})", abbr(a.prov_num));
        }
        s
    } else {
        abbr(a.prov_num)
    }
}

/// The lab line: the state of each lab case attached to the appointment.
fn lab_text(cases: Vec<&LabCase>, labs: &HashMap<i64, String>) -> String {
    let mut text = String::new();
    let many = cases.len() > 1;
    for c in cases {
        if !text.is_empty() {
            text += "\r\n";
        }
        if many {
            if let Some(name) = labs.get(&c.laboratory_num) {
                text += &format!("{name}: ");
            }
        }
        if c.date_time_checked.year() > 1880 {
            text += "Lab Quality Checked";
        } else if c.date_time_recd.year() > 1880 {
            text += "Lab Received";
        } else {
            text += if c.date_time_sent.year() > 1880 { "Lab Sent" } else { "Lab Not Sent" };
            if c.date_time_due.year() > 1880 {
                text += &format!(", Due: {}", short_date(c.date_time_due.date()));
            }
        }
    }
    text
}

/// The text of one view element (DrawElement and GetPeriodApptsTable). Elements not listed here show nothing.
fn element_text(desc: &str, f: &Facts) -> String {
    let a = f.appt;
    let p = f.patient;
    let is_note = matches!(a.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted);
    let blank_on_note = |s: String| if is_note { String::new() } else { s };
    let np = if a.is_new_patient { "NP-" } else { "" };
    let name = name_lf_appt(p, false);
    match desc {
        "Address" => blank_on_note(address_full(p)),
        "AddrNote" => blank_on_note(p.addr_note.clone()),
        "Age" => {
            let until = if p.date_time_deceased.year() > 1880 { p.date_time_deceased.date() } else { f.now.date() };
            let mut s = if p.birthdate.checked_add_months(chrono::Months::new(18 * 12)).is_some_and(|d| d < until) { "Age: ".to_string() } else { String::new() };
            s += &if p.birthdate.year() > 1880 { age_string(p.birthdate, until, f.now.date()) } else { "?".into() };
            blank_on_note(s)
        }
        "ASAP" => blank_on_note(if a.priority == ApptPriority::ASAP { "ASAP".into() } else { String::new() }),
        "ASAP[A]" => if a.priority == ApptPriority::ASAP { "A".into() } else { String::new() },
        "AssistantAbbr" => blank_on_note(f.assistant.clone()),
        "Birthdate" => blank_on_note(short_date(p.birthdate)),
        "ChartNumAndName" => format!("{np}{} {name}", p.chart_number),
        "ChartNumber" => p.chart_number.clone(),
        "CreditType" => p.credit_type.clone(),
        "HasDiscount[D]" => if f.discounted { "D".into() } else { String::new() },
        "HasIns[I]" => if f.insured { "I".into() } else { String::new() },
        "HmPhone" => blank_on_note(format!("Hm: {}", p.hm_phone)),
        "Lab" => blank_on_note(f.lab.clone()),
        "MedOrPremed[+]" => blank_on_note(if !p.med_urg_note.is_empty() || p.premed || f.medical { "+".into() } else { String::new() }),
        "MedUrgNote" => blank_on_note(p.med_urg_note.clone()),
        "Note" => a.note.clone(),
        "PatientName" => format!("{np}{name}"),
        "PatientNameF" => format!("{np}{}", p.f_name),
        "PatientNamePref" => p.preferred.clone(),
        "PatientWard" => format!("Patient Ward: {}", p.ward),
        "PatNum" => format!("PatNum: {}", a.pat_num),
        "PatNumAndName" => format!("{np}{} {name}", a.pat_num),
        "PremedFlag" => blank_on_note(if p.premed { "Premedicate".into() } else { String::new() }),
        "Procs" => blank_on_note(a.proc_descript.clone()),
        // Shown as plain text until the colors of ProcsColored are drawn.
        "ProcsColored" => blank_on_note(strip_markup(&a.procs_colored)),
        "Provider" => blank_on_note(f.provider.clone()),
        "TimeAskedToArrive" => blank_on_note(if a.date_time_asked_to_arrive.year() > 1880 { crate::format::short_time(a.date_time_asked_to_arrive) } else { String::new() }),
        "WirelessPhone" => blank_on_note(format!("Cell: {}", p.wireless_phone)),
        "WkPhone" => blank_on_note(format!("Wk: {}", p.wk_phone)),
        // The circle is drawn from the confirmation color.
        "ConfirmedColor" => " ".into(),
        _ => String::new(),
    }
}

/// Patients.GetAddressFull.
fn address_full(p: &Patient) -> String {
    let mut s = p.address.clone();
    if !p.address2.is_empty() {
        s += &format!(", {}", p.address2);
    }
    format!("{s}, {}, {} {}", p.city, p.state, p.zip)
}

/// The colored procedure text: `<span color="-16777216">D0120</span>...`, with commas between, as the original draws it.
pub fn procs_colored(stored: &str, default: u32) -> Vec<(String, u32)> {
    let text = stored.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
    let parts: Vec<&str> = text.split("</span>").filter(|p| !p.is_empty()).collect();
    let mut out = vec![];
    for (i, part) in parts.iter().enumerate() {
        let (color, mut proc) = match part.strip_prefix("<span color=\"").and_then(|r| r.split_once("\">")) {
            Some((c, p)) => (c.parse::<i32>().ok().map(|c| (c as u32) & 0xFF_FFFF).unwrap_or(default), p.to_string()),
            None => (default, part.to_string()),
        };
        if i != parts.len() - 1 && !proc.is_empty() {
            proc.push(',');
        }
        if !proc.is_empty() {
            out.push((proc, color));
        }
    }
    out
}

/// The colored procedure text is stored with markup; its text alone, for the tooltip.
fn strip_markup(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// ControlApptPanel.GetPatternShowing: the five-minute pattern as rows of the book.
pub fn pattern_showing(pattern: &str, increment: i64, rows_per_incr: i64) -> Vec<char> {
    let chars: Vec<char> = pattern.chars().collect();
    let skip = (increment / PATTERN_MINUTES).max(1) as usize;
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        for _ in 0..rows_per_incr {
            out.push(chars[i]);
        }
        i += skip;
    }
    out
}

/// Double-booked appointments in one operatory share its width. Blocks that overlap, directly or through others,
/// form a group; each gets the first lane free at its start, and the group is as wide as its most lanes.
fn assign_lanes(blocks: &mut [Block]) {
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by_key(|&i| (blocks[i].column, blocks[i].start, blocks[i].apt_num));
    let mut group: Vec<usize> = vec![];
    let mut group_end = NaiveDateTime::MIN;
    let mut lane_ends: Vec<NaiveDateTime> = vec![];
    let close = |blocks: &mut [Block], group: &mut Vec<usize>, lanes: usize| {
        for &i in group.iter() {
            blocks[i].lanes = lanes;
        }
        group.clear();
    };
    for &i in &order {
        let starts_new = group.first().is_some_and(|&g| blocks[g].column != blocks[i].column) || blocks[i].start >= group_end;
        if starts_new && !group.is_empty() {
            close(blocks, &mut group, lane_ends.len());
            lane_ends.clear();
        }
        let lane = lane_ends.iter().position(|&e| e <= blocks[i].start).unwrap_or(lane_ends.len());
        if lane == lane_ends.len() {
            lane_ends.push(blocks[i].end());
        } else {
            lane_ends[lane] = blocks[i].end();
        }
        blocks[i].lane = lane;
        group_end = if group.is_empty() { blocks[i].end() } else { group_end.max(blocks[i].end()) };
        group.push(i);
    }
    close(blocks, &mut group, lane_ends.len());
}

#[allow(dead_code)]
const _: NaiveDate = MIN_DATE;

#[cfg(test)]
mod tests {
    use super::*;
    fn block(column: usize, h: u32, m: u32, minutes: i64) -> Block {
        Block {
            apt_num: 0,
            pat_num: 0,
            column,
            lane: 9,
            lanes: 9,
            start: NaiveDate::from_ymd_opt(2026, 1, 13).unwrap().and_hms_opt(h, m, 0).unwrap(),
            minutes,
            status: ApptStatus::Scheduled,
            back_color: 0,
            prov_color: 0,
            prov_color2: 0,
            pattern: String::new(),
            pattern2: String::new(),
            prov_bar_text: String::new(),
            elements: vec![],
            confirmed_color: None,
            patient: String::new(),
            procedures: String::new(),
            note: String::new(),
            provider: String::new(),
            confirmed: String::new(),
        }
    }
    #[test]
    fn lanes() {
        // 8:00-9:00 and 8:30-9:30 overlap; 9:30 starts after both; another operatory is separate.
        let mut b = vec![block(0, 8, 0, 60), block(0, 8, 30, 60), block(0, 9, 30, 30), block(1, 8, 0, 60)];
        assign_lanes(&mut b);
        let got: Vec<(usize, usize)> = b.iter().map(|x| (x.lane, x.lanes)).collect();
        assert_eq!(got, vec![(0, 2), (1, 2), (0, 1), (0, 1)]);
    }
    #[test]
    fn colors() {
        assert_eq!(rgb(-5963868), Some(0xA4_FFA4));
        assert_eq!(rgb(0), None);
    }
    #[test]
    fn colored_procedures() {
        let got = procs_colored("<span color=\"-65536\">D0120</span><span color=\"-16777216\">D1110</span>", 0x123456);
        assert_eq!(got, vec![("D0120,".to_string(), 0xFF0000), ("D1110".to_string(), 0x000000)]);
        assert!(procs_colored("", 0).is_empty());
    }
    #[test]
    fn patterns() {
        // 10-minute rows keep every second five-minute character.
        assert_eq!(pattern_showing("//XXXX//", 10, 1).into_iter().collect::<String>(), "/XX/");
        assert_eq!(pattern_showing("//XX", 5, 1).into_iter().collect::<String>(), "//XX");
        assert_eq!(pattern_showing("/X", 10, 2).into_iter().collect::<String>(), "//");
    }
}
