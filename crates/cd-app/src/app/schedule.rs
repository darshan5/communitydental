//! The schedule window (Manage > View Schedule): the calendar of provider and employee schedules by week.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::schedule_setup::ScheduleWindow;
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
}

impl Main {
    pub(super) fn open_schedule(&mut self, employees_picked: Vec<i64>) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match self.session.schedule_window(&employees_picked) {
            Ok(win) => {
                let mut st = ScheduleState { win, days: 0, start: chrono::NaiveDate::MIN, rows: vec![], selected: None, error: None, tab_providers: false };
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
        let (mut close, mut refresh) = (false, false);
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
                        for b in ["Clear Week", "Copy Day", "Copy Week", "Paste", "Repeat"] {
                            ui.add_enabled(false, Button::new(b)).on_disabled_hover_text("Editing schedules is not built yet in this program.");
                        }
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
                if let Some(i) = r.clicked {
                    st.selected = Some((i, 0));
                }
                if r.double_clicked.is_some() {
                    st.error = Some(if st.win.setup { "Editing a day's schedules is not built yet in this program." } else { "Not authorized for Schedules." }.into());
                }
            });
            if let Some(e) = &st.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                ui.add_enabled(false, Button::new("Print")).on_disabled_hover_text("Printing is not built yet in this program.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if refresh {
            st.error = None;
            st.refill(s);
        }
        if close {
            self.sched_win = None;
        }
        Ok(())
    }
}

impl ScheduleState {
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
