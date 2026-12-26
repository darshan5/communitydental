//! The schedule window (Manage > View Schedule): the calendar of provider and employee schedules by week.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::schedule_setup::{DayEdit, PasteStep, SchedClip, SchedFields, ScheduleWindow};
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) struct ScheduleState {
    pub win: ScheduleWindow,
    /// 0 work week (Mon-Fri), 1 full week, 2 weekend.
    pub days: u8,
    pub start: chrono::NaiveDate,
    pub rows: Vec<[String; 7]>,
    pub selected: Option<(usize, usize)>,
    pub error: Option<String>,
    pub tab_providers: bool,
    pub day: Option<DayWin>,
    /// Copy and Paste: the clipboard and its text, Replace Existing (on), Warn on Provider Overlap (on), the repeat
    /// count, a question waiting (text, step, repeat or paste), the Clear Week question and the holiday notice.
    pub clip: Option<SchedClip>,
    pub clip_text: String,
    pub replace: bool,
    pub warn: bool,
    pub repeat: String,
    pub question: Option<(String, u8, bool)>,
    pub clear_question: Option<String>,
    pub notice: Option<String>,
    /// The cell selected: row and column.
    pub cell: Option<(usize, usize)>,
}

/// FormScheduleDayEdit over the calendar, and FormScheduleEdit over it.
pub(super) struct DayWin {
    pub day: DayEdit,
    pub provs: Vec<i64>,
    pub emps: Vec<i64>,
    pub tab_providers: bool,
    pub search: String,
    pub selected: Vec<usize>,
    pub error: Option<String>,
    /// The schedule window: what it's for (0 add time, 1 provider note, 2 practice note, 3 holiday, 4 edit row) and
    /// its boxes; the row index for 4.
    pub edit: Option<(u8, SchedFields, usize)>,
    /// A question: its text and what Yes does (0 add anyway (overlap), 1 add for both providers and employees,
    /// 2 delete, 3 edit anyway (overlap)).
    pub question: Option<(String, u8)>,
}

impl Main {
    /// FormScheduleDayEdit for one day over the schedule window (the Appointments module's Emp and Prov grids).
    pub(super) fn open_schedule_day(&mut self, date: chrono::NaiveDate) {
        let Some(st) = self.sched_win.as_mut() else { return };
        match self.session.schedule_day_open_for(date, st.win.filter.clinic_num) {
            Ok(day) => st.day = Some(DayWin { day, provs: vec![], emps: vec![], tab_providers: true, search: String::new(), selected: vec![], error: None, edit: None, question: None }),
            Err(e) => st.error = Some(e.0),
        }
    }

    pub(super) fn open_schedule(&mut self, employees_picked: Vec<i64>) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match self.session.schedule_window(&employees_picked) {
            Ok(win) => {
                let mut st = ScheduleState {
                    win,
                    days: 0,
                    start: chrono::NaiveDate::MIN,
                    rows: vec![],
                    selected: None,
                    error: None,
                    tab_providers: false,
                    day: None,
                    clip: None,
                    clip_text: String::new(),
                    replace: true,
                    warn: true,
                    repeat: "1".into(),
                    question: None,
                    clear_question: None,
                    notice: None,
                    cell: None,
                };
                st.refill(&mut self.session);
                self.sched_win = Some(Box::new(st));
            }
            Err(e) => self.manage_ui.message = Some(e.0),
        }
        Ok(())
    }

    pub(super) fn show_sched_win(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.sched_win else { return Ok(()) };
        let s = &mut self.session;
        if st.day.is_some() {
            if show_day(s, st, ctx) {
                st.day = None;
                st.refill(s);
            }
            return Ok(());
        }
        let mut open_day: Option<chrono::NaiveDate> = None;
        if let Some(n) = st.notice.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("sched_notice")).show(ctx, |ui| {
                ui.label(&n);
                ok = ui.button("OK").clicked();
            });
            if ok {
                st.notice = None;
            }
            return Ok(());
        }
        if let Some(q) = st.clear_question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("sched_clear_q")).show(ctx, |ui| {
                ui.label(&q);
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                st.clear_question = None;
                if a {
                    let row = st.cell.map_or(0, |c| c.0);
                    match s.schedule_clear_week(&st.win.filter, st.start, st.days, row, true) {
                        Ok(_) => st.refill(s),
                        Err(e) => st.error = Some(e.0),
                    }
                }
            }
            return Ok(());
        }
        if let Some((q, step, rep)) = st.question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("sched_paste_q")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&q);
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                st.question = None;
                if a {
                    st.paste(s, rep, step);
                }
            }
            return Ok(());
        }
        let (mut close, mut refresh, mut clear, mut copy_day, mut copy_week, mut paste, mut repeat) = (false, false, false, false, false, false, false);
        let mut print = false;
        let today = s.today();
        egui::Modal::new(egui::Id::unique("schedule_win")).show(ctx, |ui| {
            ui.set_min_width(1180.0);
            ui.label(RichText::new(if st.win.setup { "Schedules" } else { "View Schedule" }).strong().size(15.0));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(200.0);
                    egui::Grid::new("sched_dates").num_columns(2).show(ui, |ui| {
                        ui.label("From");
                        ui.add(TextEdit::singleline(&mut st.win.filter.from).desired_width(90.0));
                        ui.end_row();
                        ui.label("To");
                        ui.add(TextEdit::singleline(&mut st.win.filter.to).desired_width(90.0));
                        ui.end_row();
                    });
                    refresh |= ui.button("Refresh").clicked();
                    refresh |= ui.checkbox(&mut st.win.filter.practice_notes, "Show Practice Notes").clicked();
                    if st.win.clinics_on {
                        refresh |= ui.checkbox(&mut st.win.filter.clinic_notes, "Show Clinic Notes").clicked();
                        refresh |= ui.checkbox(&mut st.win.filter.show_clinic_schedules, "Show Clinic Schedules").clicked();
                        ui.horizontal(|ui| {
                            ui.label("Clinic");
                            let name = st.win.clinics.iter().find(|c| c.0 == st.win.filter.clinic_num).map(|c| c.1.clone()).unwrap_or_default();
                            let mut pick = st.win.filter.clinic_num;
                            egui::ComboBox::from_id_salt("sch_clinic").selected_text(name).show_ui(ui, |ui| {
                                for (n, a) in st.win.clinics.clone() {
                                    ui.selectable_value(&mut pick, n, a);
                                }
                            });
                            if pick != st.win.filter.clinic_num {
                                if let Err(e) = s.schedule_clinic_changed(&mut st.win, pick) {
                                    st.error = Some(e.0);
                                }
                                refresh = true;
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        refresh |= ui.radio_value(&mut st.days, 0, "Work Week").clicked();
                        refresh |= ui.radio_value(&mut st.days, 1, "Full Week").clicked();
                        refresh |= ui.radio_value(&mut st.days, 2, "Weekend").clicked();
                    });
                    ui.horizontal(|ui| {
                        let np = st.win.filter.providers.len();
                        let ne = st.win.filter.employees.len();
                        if ui.selectable_label(st.tab_providers, format!("Providers ({np})")).clicked() {
                            st.tab_providers = true;
                        }
                        if ui.selectable_label(!st.tab_providers, format!("Employees ({ne})")).clicked() {
                            st.tab_providers = false;
                        }
                    });
                    egui::ScrollArea::vertical().id_salt("sched_people").max_height(380.0).show(ui, |ui| {
                        let (list, chosen) = if st.tab_providers { (&st.win.providers, &mut st.win.filter.providers) } else { (&st.win.employees, &mut st.win.filter.employees) };
                        for (n, name) in list {
                            let on = if *n == 0 { chosen.is_empty() } else { chosen.contains(n) };
                            if ui.selectable_label(on, name).clicked() {
                                if *n == 0 {
                                    chosen.clear();
                                } else if let Some(k) = chosen.iter().position(|x| x == n) {
                                    chosen.remove(k);
                                } else {
                                    chosen.push(*n);
                                }
                                refresh = true;
                            }
                        }
                    });
                    if st.win.setup {
                        ui.add_space(6.0);
                        ui.weak("Double-click a day to edit it.");
                        let weekend = st.days == 2;
                        clear = ui.button(if weekend { "Clear Weekend" } else { "Clear Week" }).clicked();
                        ui.group(|ui| {
                            ui.label("Copy");
                            ui.horizontal(|ui| {
                                copy_day = ui.button("Copy Day").clicked();
                                copy_week = ui.button(if weekend { "Copy Weekend" } else { "Copy Week" }).clicked();
                            });
                            ui.label("Clipboard Contents");
                            ui.label(RichText::new(&st.clip_text).monospace());
                        });
                        ui.group(|ui| {
                            ui.label("Paste");
                            ui.checkbox(&mut st.replace, "Replace Existing");
                            ui.checkbox(&mut st.warn, "Warn on Provider Overlap");
                            ui.horizontal(|ui| {
                                paste = ui.button("Paste").clicked();
                                repeat = ui.button("Repeat").clicked();
                                ui.add(TextEdit::singleline(&mut st.repeat).desired_width(40.0));
                            });
                        });
                    }
                });
                // The calendar, a row per week.
                let cols: Vec<(&str, f32, usize)> = match st.days {
                    0 => vec![("Monday", 180.0, 1), ("Tuesday", 180.0, 2), ("Wednesday", 180.0, 3), ("Thursday", 180.0, 4), ("Friday", 180.0, 5)],
                    1 => vec![("Sunday", 128.0, 0), ("Monday", 128.0, 1), ("Tuesday", 128.0, 2), ("Wednesday", 128.0, 3), ("Thursday", 128.0, 4), ("Friday", 128.0, 5), ("Saturday", 128.0, 6)],
                    _ => vec![("Sunday", 450.0, 0), ("Saturday", 450.0, 6)],
                };
                let heads: Vec<(&str, f32)> = cols.iter().map(|c| (c.0, c.1)).collect();
                let mut g = cd_core::grid::Grid::new("Schedule", &heads);
                let today_row = if today >= st.start { Some(cd_core::schedule_setup::row_cal(st.start, today)) } else { None };
                for (ri, r) in st.rows.iter().enumerate() {
                    let row = g.add(cd_core::grid::cells(cols.iter().map(|c| r[c.2].clone())));
                    // Today in red.
                    if Some(ri) == today_row {
                        let dc = chrono::Datelike::weekday(&today).num_days_from_sunday() as usize;
                        if let Some(k) = cols.iter().position(|c| c.2 == dc) {
                            row.cells[k].color = Some(0xFF0000);
                        }
                    }
                }
                let (rect, _) = ui.allocate_exact_size(vec2(940.0, 560.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = st.selected.map(|x| x.0);
                let r = widgets::grid(&mut child, "sched_grid", &g, sel);
                let col_at = |ui: &egui::Ui| ui.input(|x| x.pointer.interact_pos()).map(|p| ((p.x - rect.left()) / (rect.width() / cols.len() as f32)).floor() as usize).unwrap_or(0).min(cols.len() - 1);
                if let Some(i) = r.clicked {
                    st.selected = Some((i, 0));
                    st.cell = Some((i, col_at(ui)));
                }
                if let Some(i) = r.double_clicked {
                    // The column clicked, as a day of the week (gridMain_CellDoubleClick).
                    let col = ui.input(|x| x.pointer.interact_pos()).map(|p| ((p.x - rect.left()) / (rect.width() / cols.len() as f32)).floor() as usize).unwrap_or(0).min(cols.len() - 1);
                    if !st.win.setup {
                        st.error = Some("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\nSchedules".into());
                    } else {
                        let date = cd_core::schedule_setup::date_cal(st.start, i, cols[col].2);
                        let to = cd_core::format::parse_short_date(&st.win.filter.to).unwrap_or(date);
                        if date >= st.start && date <= to {
                            open_day = Some(date);
                        }
                    }
                }
            });
            if let Some(e) = &st.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                if ui.button("Print").clicked() {
                    print = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if print {
            // FormSchedule.butPrint_Click: "Schedule" over the calendar ("Staff schedule printed").
            let cols: Vec<(&str, i32, usize)> = match st.days {
                0 => vec![("Monday", 180, 1), ("Tuesday", 180, 2), ("Wednesday", 180, 3), ("Thursday", 180, 4), ("Friday", 180, 5)],
                1 => vec![("Sunday", 128, 0), ("Monday", 128, 1), ("Tuesday", 128, 2), ("Wednesday", 128, 3), ("Thursday", 128, 4), ("Friday", 128, 5), ("Saturday", 128, 6)],
                _ => vec![("Sunday", 450, 0), ("Saturday", 450, 6)],
            };
            let heads: Vec<(&str, i32)> = cols.iter().map(|c| (c.0, c.1)).collect();
            let rows: Vec<Vec<String>> = st.rows.iter().map(|r| cols.iter().map(|c| r[c.2].clone()).collect()).collect();
            let doc = cd_core::print_more::schedule_doc(&heads, rows);
            if let Err(e) = super::printing::print_logged(s, &doc, "Staff schedule printed", false, 0) {
                st.error = Some(e);
            }
        }
        if refresh {
            st.error = None;
            st.refill(s);
        }
        if clear || copy_day || copy_week || paste || repeat {
            st.error = None;
            match st.cell {
                None => st.error = Some("Please select a date first.".into()),
                Some((row, col)) => {
                    let mode = st.days;
                    if clear {
                        match s.schedule_clear_week(&st.win.filter, st.start, mode, row, false) {
                            Ok(Some(q)) => st.clear_question = Some(q),
                            Ok(None) => st.refill(s),
                            Err(e) => st.error = Some(e.0),
                        }
                    } else if copy_day || copy_week {
                        match s.schedule_copy(&st.win.filter, st.start, mode, row, col, copy_week) {
                            Ok((c, t)) => {
                                st.clip = Some(c);
                                st.clip_text = t;
                            }
                            Err(e) => st.error = Some(e.0),
                        }
                    } else {
                        st.paste(s, repeat, 0);
                    }
                }
            }
        }
        if let Some(date) = open_day.filter(|_| {
            // Schedules cannot be edited while clinic schedules are shown.
            if st.win.filter.show_clinic_schedules {
                st.error = Some("Schedules cannot be edited in clinic view mode".into());
                false
            } else {
                true
            }
        }) {
            match s.schedule_day_open_for(date, st.win.filter.clinic_num) {
                Ok(day) => {
                    // A single provider or employee chosen comes in as the search (FormScheduleDayEdit's filter).
                    let provs = &st.win.filter.providers;
                    let emps = &st.win.filter.employees;
                    let search = if provs.len() == 1 && emps.is_empty() {
                        st.win.providers.iter().find(|x| x.0 == provs[0]).map(|x| x.1.clone()).unwrap_or_default()
                    } else if emps.len() == 1 && provs.is_empty() {
                        st.win.employees.iter().find(|x| x.0 == emps[0]).map(|x| x.1.clone()).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    st.day = Some(DayWin { day, provs: vec![], emps: vec![], tab_providers: true, search, selected: vec![], error: None, edit: None, question: None });
                }
                Err(e) => st.error = Some(e.0),
            }
        }
        if close {
            self.sched_win = None;
        }
        Ok(())
    }
}

impl ScheduleState {
    /// Paste or Repeat, asking 24.3's questions one at a time.
    fn paste(&mut self, s: &mut cd_core::Session, repeat: bool, answered: u8) {
        let Some(clip) = self.clip else {
            self.error = Some("Please copy a selection to the clipboard first.".into());
            return;
        };
        let Some((row, col)) = self.cell else { return };
        let count = if repeat {
            match self.repeat.trim().parse::<i64>() {
                Ok(n) => Some(n),
                Err(_) => {
                    self.error = Some("Please fix number box first.".into());
                    return;
                }
            }
        } else {
            None
        };
        match s.schedule_paste(clip, &self.win.filter, self.start, self.days, row, col, count, self.replace, self.warn, answered) {
            Ok(PasteStep::Ask(q, step)) => self.question = Some((q, step, repeat)),
            Ok(PasteStep::Done(info)) => {
                self.notice = info;
                self.refill(s);
            }
            Err(e) => self.error = Some(e.0),
        }
    }

    fn refill(&mut self, s: &mut cd_core::Session) {
        match s.schedule_period(&self.win.filter) {
            Ok((start, rows)) => {
                self.start = start;
                self.rows = rows;
            }
            Err(e) => self.error = Some(e.0),
        }
    }
}

/// The day window; true when it closes.
fn show_day(s: &mut cd_core::Session, st: &mut ScheduleState, ctx: &egui::Context) -> bool {
    let Some(w) = &mut st.day else { return true };
    // A question first.
    if let Some((q, what)) = w.question.clone() {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("day_q")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(&q);
            ui.horizontal(|ui| {
                let (y, n) = if what == 1 { ("OK", "Cancel") } else { ("Yes", "No") };
                if ui.button(y).clicked() {
                    answer = Some(true);
                }
                if ui.button(n).clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(a) = answer {
            w.question = None;
            if a {
                let r = match what {
                    0 => w.edit.clone().map(|(_, f, _)| s.schedule_day_add_time(&mut w.day, &w.provs, &w.emps, &f, true).map(|_| ())).unwrap_or(Ok(())),
                    1 => {
                        w.edit = Some((0, SchedFields { start: "8:00 AM".into(), stop: "5:00 PM".into(), ..Default::default() }, 0));
                        Ok(())
                    }
                    2 => {
                        let rows = s.schedule_day_rows(&mut w.day, &w.search);
                        let idx: Vec<usize> = w.selected.iter().filter_map(|i| rows.get(*i)).map(|r| r.0).collect();
                        w.selected.clear();
                        s.schedule_day_delete(&mut w.day, &idx, true).map(|_| ())
                    }
                    _ => w.edit.clone().map(|(_, f, i)| s.schedule_day_edit(&mut w.day, i, &f, true).map(|_| ())).unwrap_or(Ok(())),
                };
                if what != 1 {
                    w.edit = None;
                }
                if let Err(e) = r {
                    w.error = Some(e.0);
                }
            }
        }
        return false;
    }
    // FormScheduleEdit.
    if let Some((kind, f, row)) = &mut w.edit {
        let (mut save, mut cancel) = (false, false);
        let times = *kind == 0 || (*kind == 4 && !f.start.is_empty());
        let ops = w.day.operatories.clone();
        egui::Modal::new(egui::Id::unique("sched_edit")).show(ctx, |ui| {
            ui.set_min_width(380.0);
            ui.label(RichText::new(["Add Time", "Provider Note", "Note", "Holiday", "Edit Schedule"][*kind as usize]).strong().size(15.0));
            egui::Grid::new("se_fields").num_columns(2).show(ui, |ui| {
                if times {
                    ui.label("Start");
                    ui.add(TextEdit::singleline(&mut f.start).desired_width(100.0));
                    ui.end_row();
                    ui.label("Stop");
                    ui.add(TextEdit::singleline(&mut f.stop).desired_width(100.0));
                    ui.end_row();
                    ui.label("Operatories");
                    egui::ScrollArea::vertical().id_salt("se_ops").max_height(140.0).show(ui, |ui| {
                        if ui.selectable_label(f.ops.is_empty(), "not specified").clicked() {
                            f.ops.clear();
                        }
                        for o in &ops {
                            let on = f.ops.contains(&o.operatory_num);
                            if ui.selectable_label(on, &o.op_name).clicked() {
                                if on {
                                    f.ops.retain(|x| *x != o.operatory_num);
                                } else {
                                    f.ops.push(o.operatory_num);
                                }
                            }
                        }
                    });
                    ui.end_row();
                }
                ui.label("Note");
                super::spell::note(ui, &mut f.note, |t| t.desired_width(240.0).desired_rows(3));
                ui.end_row();
            });
            if let Some(e) = &w.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if cancel {
            w.edit = None;
            w.error = None;
        } else if save {
            w.error = None;
            let fl = f.clone();
            let (k, i) = (*kind, *row);
            let r = match k {
                0 => s.schedule_day_add_time(&mut w.day, &w.provs, &w.emps, &fl, false).map(|q| q.map(|q| (q, 0u8))),
                4 => s.schedule_day_edit(&mut w.day, i, &fl, false).map(|q| q.map(|q| (q, 3u8))),
                _ => s.schedule_day_add_note(&mut w.day, [0, 0, 1, 2][k as usize], &w.provs, &w.emps, &fl.note).map(|_| None),
            };
            match r {
                Ok(Some(q)) => w.question = Some(q),
                Ok(None) => w.edit = None,
                Err(e) => w.error = Some(e.0),
            }
        }
        return false;
    }
    let (mut save, mut cancel, mut back, mut fwd, mut add, mut pnote, mut note, mut holiday, mut delete) = (false, false, false, false, false, false, false, false, false);
    let mut open_row: Option<usize> = None;
    let rows = s.schedule_day_rows(&mut w.day, &w.search);
    egui::Modal::new(egui::Id::unique("sched_day")).show(ctx, |ui| {
        ui.set_min_width(860.0);
        ui.horizontal(|ui| {
            back = ui.button("<").clicked();
            ui.label(RichText::new(format!("{}  {}", w.day.date.format("%A"), cd_core::format::short_date_raw(w.day.date))).strong().size(15.0));
            fwd = ui.button(">").clicked();
            ui.separator();
            ui.label("Search");
            ui.add(TextEdit::singleline(&mut w.search).desired_width(140.0));
        });
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(160.0);
                ui.horizontal(|ui| {
                    if ui.selectable_label(w.tab_providers, format!("Providers ({})", w.provs.len())).clicked() {
                        w.tab_providers = true;
                    }
                    if ui.selectable_label(!w.tab_providers, format!("Employees ({})", w.emps.len())).clicked() {
                        w.tab_providers = false;
                    }
                });
                egui::ScrollArea::vertical().id_salt("day_people").max_height(300.0).show(ui, |ui| {
                    if w.tab_providers {
                        for p in &w.day.providers {
                            let on = w.provs.contains(&p.prov_num);
                            if ui.selectable_label(on, &p.abbr).clicked() {
                                if on {
                                    w.provs.retain(|x| *x != p.prov_num);
                                } else {
                                    w.provs.push(p.prov_num);
                                }
                            }
                        }
                    } else {
                        for e in &w.day.employees {
                            let on = w.emps.contains(&e.employee_num);
                            if ui.selectable_label(on, &e.f_name).clicked() {
                                if on {
                                    w.emps.retain(|x| *x != e.employee_num);
                                } else {
                                    w.emps.push(e.employee_num);
                                }
                            }
                        }
                    }
                });
                add = ui.button("Add Time").clicked();
                pnote = ui.button("Provider Note").clicked();
                ui.separator();
                ui.label("Practice");
                note = ui.button("Note").clicked();
                holiday = ui.button("Holiday").clicked();
            });
            let mut g = cd_core::grid::Grid::new("Schedules", &[("Provider", 100.0), ("Employee", 100.0), ("Start Time", 80.0), ("Stop Time", 80.0), ("Ops", 150.0), ("Note", 160.0)]);
            for (_, c) in &rows {
                g.add(cd_core::grid::cells(c.to_vec()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(680.0, 400.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let sel = w.selected.clone();
            let r = widgets::grid_with(&mut child, "day_grid", &g, |i| sel.contains(&i));
            if let Some(i) = r.clicked {
                let addm = ui.input(|x| x.modifiers.command || x.modifiers.shift);
                if addm {
                    if let Some(k) = w.selected.iter().position(|x| *x == i) {
                        w.selected.remove(k);
                    } else {
                        w.selected.push(i);
                    }
                } else {
                    w.selected = vec![i];
                }
            }
            open_row = r.double_clicked;
        });
        if let Some(e) = &w.error {
            ui.colored_label(Color32::DARK_RED, e);
        }
        ui.horizontal(|ui| {
            delete = ui.button("Delete").on_hover_text("The schedules selected, or all of them").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    w.error = w.error.take().filter(|_| !(add || pnote || note || holiday || back || fwd));
    if add || pnote {
        match s.schedule_day_check_people(&w.provs, &w.emps) {
            Ok(both) => {
                let f = if add { SchedFields { start: "8:00 AM".into(), stop: "5:00 PM".into(), ..Default::default() } } else { SchedFields::default() };
                if both && add {
                    w.question = Some(("Both providers and employees are selected, would you like to continue?".into(), 1));
                } else {
                    w.edit = Some((if add { 0 } else { 1 }, f, 0));
                }
            }
            Err(e) => w.error = Some(e.0),
        }
    }
    if note {
        w.edit = Some((2, SchedFields::default(), 0));
    }
    if holiday {
        w.edit = Some((3, SchedFields::default(), 0));
    }
    if let Some(i) = open_row {
        let idx = rows[i].0;
        let f = s.schedule_fields(&w.day.items[idx]);
        w.edit = Some((4, f, idx));
    }
    if delete {
        let idx: Vec<usize> = w.selected.iter().filter_map(|i| rows.get(*i)).map(|r| r.0).collect();
        match s.schedule_day_delete(&mut w.day, &idx, false) {
            Ok(Some(q)) => w.question = Some((q, 2)),
            Ok(None) => w.selected.clear(),
            Err(e) => w.error = Some(e.0),
        }
    }
    if back || fwd {
        if let Err(e) = s.schedule_day_move(&mut w.day, fwd) {
            w.error = Some(e.0);
        }
        w.selected.clear();
    }
    if save {
        match s.schedule_day_save(&mut w.day) {
            Ok(()) => return true,
            Err(e) => w.error = Some(e.0),
        }
    }
    cancel
}
