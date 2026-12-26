//! The Letter button's patient letters (with the appointment chooser SetApptProcParamsForSheet shows) and the Exam
//! Sheets window (FormExamSheets).
use super::{win, FillWin, PickKind, PickerWin, State};
use cd_core::grid::{cells, Grid};
use cd_core::sheets_fill::letters::{needs_appointment, ExamRow};
use cd_core::sheets_fill::PickDef;
use cd_core::Session;
use cd_model::{Appointment, SheetDef, SheetTypeEnum};
use eframe::egui;

pub struct ExamWin {
    pub pat_num: i64,
    pub title: String,
    /// "All" (-1) and the custom exam sheets.
    pub types: Vec<(i64, String)>,
    pub type_sel: usize,
    pub rows: Vec<ExamRow>,
    pub sel: Option<usize>,
}

/// FormApptsOther with AllowSelectOnly: which appointment a letter is about.
pub struct ApptChoice {
    pub pat_num: i64,
    pub pick: PickDef,
    pub appts: Vec<Appointment>,
    pub sel: Option<usize>,
    /// A referral letter: the referral and the procedures picked for its procedure grids.
    pub referral: Option<Referral>,
}

/// A referral letter being made: the referral, and FormSheetProcSelect's picks (None when cancelled).
#[derive(Clone, Debug, PartialEq)]
pub struct Referral {
    pub referral_num: i64,
    pub procs: Option<Vec<i64>>,
}

pub(super) fn open_letter_picker(st: &mut State, s: &mut Session, pat_num: i64) {
    match s.sheet_picker_for(SheetTypeEnum::PatientLetter) {
        Ok(list) => st.picker = Some(PickerWin { list, sel: vec![], search: String::new(), kind: PickKind::Letter(pat_num) }),
        Err(e) => st.notice = Some(e.0),
    }
}

pub(super) fn open_exams(st: &mut State, s: &mut Session, pat_num: i64) {
    let title = match s.db.select_one::<cd_model::Patient>(pat_num) {
        Ok(Some(p)) => format!("Exam Sheets for {}", cd_core::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)),
        _ => "Exam Sheets".into(),
    };
    let mut types = vec![(-1, "All".to_string())];
    match s.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (SheetTypeEnum::ExamSheet.0,)) {
        Ok(defs) => types.extend(defs.into_iter().map(|d| (d.sheet_def_num, d.description))),
        Err(e) => st.notice = Some(e.to_string()),
    }
    st.exams = Some(ExamWin { pat_num, title, types, type_sel: 0, rows: vec![], sel: None });
    refresh_exams(st, s);
}

pub(super) fn refresh_exams(st: &mut State, s: &mut Session) {
    let Some(w) = st.exams.as_mut() else { return };
    let selected = w.sel.and_then(|i| w.rows.get(i)).map(|r| r.sheet_num);
    let def = w.types.get(w.type_sel).map_or(-1, |t| t.0);
    match s.exam_sheets(w.pat_num, def) {
        Ok(rows) => {
            // FillGrid selects the row selected before, else the first.
            w.sel = if rows.is_empty() { None } else { Some(selected.and_then(|n| rows.iter().position(|r| r.sheet_num == n)).unwrap_or(0)) };
            w.rows = rows;
        }
        Err(e) => st.notice = Some(e.0),
    }
}

/// The picker's OK for a letter: SetApptProcParamsForSheet, then the sheet.
pub(super) fn letter_picked(st: &mut State, s: &mut Session, pick: PickDef, pat_num: i64) {
    letter_appt_step(st, s, pick, pat_num, None)
}

/// SetApptProcParamsForSheet, then the letter (a patient letter, or a referral letter with its referral).
pub(super) fn letter_appt_step(st: &mut State, s: &mut Session, pick: PickDef, pat_num: i64, referral: Option<Referral>) {
    if !needs_appointment(&pick) {
        return create_letter(st, s, &pick, pat_num, None, referral.as_ref());
    }
    match s.letter_appointments(pat_num) {
        Ok(appts) if appts.is_empty() => create_letter(st, s, &pick, pat_num, Some(0), referral.as_ref()),
        Ok(appts) if appts.len() == 1 => {
            let a = appts[0].apt_num;
            create_letter(st, s, &pick, pat_num, Some(a), referral.as_ref())
        }
        Ok(appts) => st.appt_choice = Some(ApptChoice { pat_num, pick, appts, sel: None, referral }),
        Err(e) => st.notice = Some(e.0),
    }
}

fn create_letter(st: &mut State, s: &mut Session, pick: &PickDef, pat_num: i64, apt: Option<i64>, referral: Option<&Referral>) {
    let made = match referral {
        Some(r) => s.referral_letter_create(pick, pat_num, r.referral_num, r.procs.as_deref(), apt),
        None => s.letter_create(pick, pat_num, apt),
    };
    match made {
        Ok(f) => st.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None }),
        Err(e) => st.notice = Some(e.0),
    }
}

/// The picker's OK for exam sheets: each selected sheet is made and filled; the window shows the last one.
pub(super) fn exams_picked(st: &mut State, s: &mut Session, picks: &[PickDef], pat_num: i64) {
    let mut last = None;
    for pick in picks {
        match s.sheet_create(pick, pat_num) {
            Ok(f) => last = Some(f),
            Err(e) => {
                st.notice = Some(e.0);
                return;
            }
        }
    }
    if let Some(f) = last {
        st.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
    }
}

pub(super) fn show_appt_choice(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(c) = st.appt_choice.as_mut() else { return };
    let mut open = true;
    let mut ok = false;
    let mut cancel = false;
    win("Appointments for Patient", "sf_appt_choice").open(&mut open).default_width(520.0).show(ctx, |ui| {
        let mut g = Grid::new("", &[("Status", 90.0), ("Date", 80.0), ("Time", 70.0), ("Procedures", 240.0)]);
        for a in &c.appts {
            g.add(cells([
                a.apt_status.name().to_string(),
                cd_core::format::short_date(a.apt_date_time.date()),
                if a.apt_date_time.date().year_ce() < 1880 { String::new() } else { cd_core::format::short_time(a.apt_date_time) },
                a.proc_descript.clone(),
            ]));
        }
        let r = egui::ScrollArea::vertical().id_salt("sf_appt_choice_grid").max_height(300.0).show(ui, |ui| super::widgets::grid(ui, "sf_appt_choice_grid", &g, c.sel)).inner;
        if let Some(i) = r.clicked {
            c.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            c.sel = Some(i);
            ok = true;
        }
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                ok = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if ok && c.sel.is_none() {
        st.notice = Some("Please select an appointment first.".into());
        return;
    }
    if !open || cancel {
        // Cancel: the letter is made without an appointment.
        let c = st.appt_choice.take().unwrap();
        return create_letter(st, s, &c.pick, c.pat_num, None, c.referral.as_ref());
    }
    if ok {
        let c = st.appt_choice.take().unwrap();
        let a = c.appts[c.sel.unwrap()].apt_num;
        create_letter(st, s, &c.pick, c.pat_num, Some(a), c.referral.as_ref());
    }
}

trait YearCe {
    fn year_ce(&self) -> i32;
}
impl YearCe for chrono::NaiveDate {
    fn year_ce(&self) -> i32 {
        chrono::Datelike::year(self)
    }
}

pub(super) fn show_exams(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.exams.as_mut() else { return };
    let mut open = true;
    let mut add = false;
    let mut refill = false;
    let mut edit = None;
    win(&w.title.clone(), "sf_exams").open(&mut open).default_width(560.0).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label("Exam Types");
                egui::ScrollArea::vertical().id_salt("sf_exam_types").max_height(300.0).show(ui, |ui| {
                    ui.set_width(130.0);
                    for (i, t) in w.types.iter().enumerate() {
                        if ui.selectable_label(w.type_sel == i, &t.1).clicked() && w.type_sel != i {
                            w.type_sel = i;
                            refill = true;
                        }
                    }
                });
            });
            ui.vertical(|ui| {
                let mut g = Grid::new("", &[("Date", 70.0), ("Time", 54.0), ("Description", 210.0), ("Type", 75.0)]);
                for r in &w.rows {
                    g.add(cells([r.date.clone(), r.time.clone(), r.description.clone(), r.kind.clone()]));
                }
                ui.set_width(430.0);
                let r = egui::ScrollArea::vertical().id_salt("sf_exams_grid").max_height(300.0).show(ui, |ui| super::widgets::grid(ui, "sf_exams_grid", &g, w.sel)).inner;
                if let Some(i) = r.clicked {
                    w.sel = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    w.sel = Some(i);
                    edit = Some(w.rows[i].sheet_num);
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.button("Add").clicked() {
                add = true;
            }
            ui.add_enabled(false, egui::Button::new("Send to Device")).on_disabled_hover_text("eClipboard is not built yet in this program.");
        });
    });
    if !open {
        st.exams = None;
        return;
    }
    if refill {
        refresh_exams(st, s);
    }
    if let Some(n) = edit {
        match s.sheet_open(n) {
            Ok(Some(f)) => st.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None }),
            Ok(None) => refresh_exams(st, s),
            Err(e) => st.notice = Some(e.0),
        }
    }
    if add {
        let pat = st.exams.as_ref().unwrap().pat_num;
        match s.sheet_picker_for(SheetTypeEnum::ExamSheet) {
            Ok(list) => st.picker = Some(PickerWin { list, sel: vec![], search: String::new(), kind: PickKind::Exam(pat) }),
            Err(e) => st.notice = Some(e.0),
        }
    }
}
