//! The Appointments module's right-hand panel, as 24.3's ControlAppt lays it out beside the book (panelCalendar and
//! tabControl): the day's labels, the month calendar, the Day/Week toggle and the date buttons, Search, the view,
//! Lab Cases, daily production and goal, the confirmation statuses, the pinboard, and the Waiting / Emp / Prov /
//! Reminders tabs.
use super::super::shell::Main;
use super::super::widgets::{grid_with, rgb};
use super::super::Outcome;
use super::PinDrag;
use cd_core::appt_panel::{ReminderRow, SchedRow, WaitRow};
use cd_core::grid::{cells, Grid};
use chrono::{Datelike, Local, Months, NaiveDate, TimeDelta};
use eframe::egui::{self, vec2, Color32, ComboBox, RichText, Sense, Stroke};
use std::time::Instant;

pub(in super::super) const PANEL_WIDTH: f32 = 232.0;

/// What the panel has read for the period showing, and its own state.
#[derive(Default)]
pub(in super::super) struct Panel {
    /// The month the calendar shows (its first day); None follows the selected date.
    pub cal_month: Option<NaiveDate>,
    /// The period, view and reload count the data below was read for.
    pub read_for: Option<(NaiveDate, NaiveDate, i64, u64)>,
    pub lab: (String, bool),
    pub production: String,
    pub goal: String,
    pub statuses: Vec<(i64, String)>,
    pub prov: Vec<SchedRow>,
    pub emp: Vec<SchedRow>,
    pub waiting: Vec<WaitRow>,
    pub waiting_read: Option<Instant>,
    pub wait_style: cd_model::EnumWaitingRmName,
    pub wait_ops: (Option<Vec<i64>>, Option<Vec<i64>>),
    pub wait_alert: (i64, u32),
    pub reminders: Vec<ReminderRow>,
    /// 0 Waiting, 1 Emp, 2 Prov, 3 Reminders.
    pub tab: usize,
    pub error: Option<String>,
    /// The openings search box ("Openings in View") and the Advanced search window.
    pub search: Option<super::search::SearchBox>,
    pub adv: Option<super::search::AdvSearch>,
}

/// What a click in the panel asks for.
pub(in super::super) enum PanelAct {
    Date(NaiveDate),
    Week(bool),
    View(i64),
    Refresh,
    LabCases,
    Confirm(i64),
    PinPick(usize),
    ClearPin,
    SchedDay,
    Reminder(i64),
    Search,
    AdvSearch,
    /// A click in the search box, with the view's providers (for Providers / Hygienists).
    SearchBox(super::search::SearchAct, Vec<i64>),
}

/// The days the calendar shows: six weeks from the Sunday on or before the month's first day.
pub(in super::super) fn calendar_days(month: NaiveDate) -> Vec<NaiveDate> {
    let first = month.with_day(1).unwrap_or(month);
    let back = first.weekday().num_days_from_sunday() as i64;
    let start = first - TimeDelta::days(back);
    (0..42).map(|i| start + TimeDelta::days(i)).collect()
}

impl Main {
    /// Reads what the panel shows for the period, when the period, the view or the book changed.
    fn panel_refresh(&mut self, start: NaiveDate, end: NaiveDate, view: i64, ops: &[i64], provs: &[i64]) {
        let key = (start, end, view, self.schedule.reloads);
        let minute = self.schedule.panel.waiting_read.is_none_or(|t| t.elapsed().as_secs() >= 60);
        if self.schedule.panel.read_for == Some(key) && !minute {
            return;
        }
        let s = &mut self.session;
        let p = &mut self.schedule.panel;
        let full = p.read_for != Some(key);
        let r = (|| -> cd_core::Result<()> {
            if full {
                p.lab = s.lab_summary(start, end)?;
                p.production = s.daily_production(view, ops, provs, start, end)?;
                p.goal = s.daily_production_goal(view, start, end)?;
                p.statuses = s.confirm_statuses()?;
                p.prov = s.prov_sched_rows(start, end)?;
                p.emp = s.emp_sched_rows(start, end)?;
                p.wait_style = s.waiting_name_style(view)?;
                p.wait_ops = s.waiting_room_ops(Some(view), Local::now().date_naive())?;
                let alert_time = s.db.pref("WaitingRoomAlertTime")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                let alert_color = s.db.pref("WaitingRoomAlertColor")?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0) as u32 & 0xFF_FFFF;
                p.wait_alert = (alert_time, alert_color);
            }
            // TickRefresh / RefreshPeriod: the waiting room read again.
            p.waiting = s.waiting_room(cd_core::tasks_edit::client_now())?;
            p.waiting_read = Some(Instant::now());
            Ok(())
        })();
        p.read_for = Some(key);
        p.error = r.err().map(|e| e.0);
        let list = self.reminders.list();
        if let Ok(rows) = self.session.reminder_rows(&list, Local::now().date_naive()) {
            self.schedule.panel.reminders = rows;
        }
    }

    /// Draws the panel; returns what was clicked.
    pub(in super::super) fn draw_appt_panel(&mut self, ui: &mut egui::Ui, start: NaiveDate, end: NaiveDate, ops: &[i64], provs: &[i64]) -> Outcome<Option<PanelAct>> {
        let date = self.schedule.date;
        let week = self.schedule.week;
        let view = self.schedule.day.as_ref().map_or(0, |d| d.view);
        self.panel_refresh(start, end, view, ops, provs);
        let views: Vec<(i64, String)> = self.schedule.day.as_ref().map(|d| d.views.clone()).unwrap_or_default();
        let pins = self.schedule.pinboard.clone();
        let pin_selected = self.schedule.pin_selected;
        let selected_apt = self.schedule.selected_apt;
        let p = &mut self.schedule.panel;
        let mut act: Option<PanelAct> = None;
        ui.vertical(|ui| {
            ui.set_width(PANEL_WIDTH);
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            egui::ScrollArea::vertical().id_salt("appt_panel").auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(PANEL_WIDTH - 12.0);
                // labelDate / labelDate2: the period's first day.
                ui.horizontal(|ui| {
                    ui.label(RichText::new(start.format("%a").to_string()).strong().size(15.0));
                    ui.label(RichText::new(start.format("-  %b %-d").to_string()).strong().size(15.0));
                });
                // monthCalendarOD.
                let month = p.cal_month.filter(|m| m.year() != 1).unwrap_or_else(|| date.with_day(1).unwrap_or(date));
                if let Some(d) = draw_calendar(ui, month, date, &mut p.cal_month) {
                    act = Some(PanelAct::Date(d));
                }
                // panelCalendarLower: toggleDayWeek and the forward-months buttons.
                ui.horizontal(|ui| {
                    if ui.selectable_label(!week, "Day").on_hover_text("Show one day").clicked() {
                        act = Some(PanelAct::Week(false));
                    }
                    if ui.selectable_label(week, "Week").on_hover_text("Show the week").clicked() {
                        act = Some(PanelAct::Week(true));
                    }
                    ui.add_space(8.0);
                    for m in [3u32, 4, 6] {
                        if ui.small_button(m.to_string()).on_hover_text(format!("Forward {m} months")).clicked() {
                            act = Some(PanelAct::Date(date.checked_add_months(Months::new(m)).unwrap_or(date)));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.small_button("Previous day").clicked() {
                        act = Some(PanelAct::Date(date.pred_opt().unwrap_or(date)));
                    }
                    if ui.small_button("Today").clicked() {
                        act = Some(PanelAct::Date(Local::now().date_naive()));
                    }
                    if ui.small_button("Next day").clicked() {
                        act = Some(PanelAct::Date(date.succ_opt().unwrap_or(date)));
                    }
                });
                ui.horizontal(|ui| {
                    // butBackWeek / butFwdWeek: seven days either way.
                    if ui.small_button("Previous week").clicked() {
                        act = Some(PanelAct::Date(date - TimeDelta::days(7)));
                    }
                    if ui.small_button("Next week").clicked() {
                        act = Some(PanelAct::Date(date + TimeDelta::days(7)));
                    }
                });
                ui.horizontal(|ui| {
                    // butBackMonth / butFwdMonth: AddMonths, the day kept or the month's last.
                    if ui.small_button("Previous month").clicked() {
                        act = Some(PanelAct::Date(date.checked_sub_months(Months::new(1)).unwrap_or(date)));
                    }
                    if ui.small_button("Next month").clicked() {
                        act = Some(PanelAct::Date(date.checked_add_months(Months::new(1)).unwrap_or(date)));
                    }
                    if ui.small_button("Refresh").clicked() {
                        act = Some(PanelAct::Refresh);
                    }
                });
                // butAdvSearch / butSearch: the openings search.
                ui.horizontal(|ui| {
                    if ui.small_button("Advanced").on_hover_text("Search for openings by dates, providers and blockout types").clicked() {
                        act = Some(PanelAct::AdvSearch);
                    }
                    if ui.small_button("Search").on_hover_text("Find the next openings for the pinboard appointment").clicked() {
                        act = Some(PanelAct::Search);
                    }
                });
                // groupSearch ("Openings in View"), right under its buttons so its results stay in sight.
                if let Some(b) = p.search.as_mut() {
                    if let Some(a) = super::search::draw_search_box(ui, b, PANEL_WIDTH - 12.0) {
                        act = Some(PanelAct::SearchBox(a, provs.to_vec()));
                    }
                }
                // comboView, as in the original: "none" first, then the views; the first twelve named after their keys.
                ui.horizontal(|ui| {
                    ui.label("View");
                    let label = |i: usize, name: &str| if i < 12 { format!("F{}-{name}", i + 1) } else { name.to_string() };
                    let current = views.iter().position(|v| v.0 == view).map_or("none".to_string(), |i| label(i, &views[i].1));
                    ComboBox::from_id_salt("appt_view").width(150.0).selected_text(current).show_ui(ui, |ui| {
                        if ui.selectable_label(view == 0, "none").clicked() {
                            act = Some(PanelAct::View(0));
                        }
                        for (i, (num, name)) in views.iter().enumerate() {
                            if ui.selectable_label(view == *num, label(i, name)).clicked() {
                                act = Some(PanelAct::View(*num));
                            }
                        }
                    });
                });
                // butLab / textLab.
                ui.horizontal(|ui| {
                    if ui.small_button("Lab Cases").clicked() {
                        act = Some(PanelAct::LabCases);
                    }
                    let (text, red) = &p.lab;
                    let t = RichText::new(text);
                    ui.label(if *red { t.strong().color(Color32::from_rgb(139, 0, 0)) } else { t });
                });
                // textProduction / textProdGoal.
                egui::Grid::new("appt_prod").num_columns(2).spacing(vec2(8.0, 2.0)).show(ui, |ui| {
                    ui.label("Daily Prod");
                    ui.label(&p.production);
                    ui.end_row();
                    ui.label("Daily Goal");
                    ui.label(&p.goal);
                    ui.end_row();
                });
                // listConfirmed: a click sets the selected appointment's status.
                ui.label(RichText::new("Confirmation Status").strong());
                egui::Frame::new().stroke(Stroke::new(1.0, Color32::from_gray(200))).inner_margin(2).show(ui, |ui| {
                    ui.set_width(PANEL_WIDTH - 20.0);
                    egui::ScrollArea::vertical().id_salt("appt_confirm").max_height(110.0).show(ui, |ui| {
                        for (num, value) in &p.statuses {
                            if ui.add(egui::Button::selectable(false, value.as_str()).min_size(vec2(PANEL_WIDTH - 30.0, 0.0))).clicked() && selected_apt > 0 {
                                act = Some(PanelAct::Confirm(*num));
                            }
                        }
                    });
                });
                // pinBoard / butClearPin.
                ui.label(RichText::new("Pinboard").strong());
                for (i, item) in pins.iter().enumerate() {
                    let id = egui::Id::unique(("pin", item.apt_num));
                    let selected = pin_selected == Some(i);
                    let r = ui.dnd_drag_source(id, PinDrag { apt_num: item.apt_num, minutes: item.minutes }, |ui| {
                        egui::Frame::new()
                            .fill(rgb(item.color))
                            .stroke(Stroke::new(if selected { 2.0 } else { 1.0 }, Color32::from_gray(if selected { 20 } else { 120 })))
                            .inner_margin(4)
                            .show(ui, |ui| {
                                ui.set_width(PANEL_WIDTH - 28.0);
                                ui.label(RichText::new(&item.patient).strong().color(Color32::BLACK));
                                ui.label(RichText::new(&item.procs).small().color(Color32::BLACK));
                                ui.label(RichText::new(format!("{} min", item.minutes)).small().color(Color32::BLACK));
                            });
                    });
                    if r.response.clicked() {
                        act = Some(PanelAct::PinPick(i));
                    }
                }
                if pins.is_empty() {
                    ui.label(RichText::new("Drag an appointment here with Copy to Pinboard (right-click it).").small());
                }
                if ui.button("Clear").on_hover_text("Clear the selected appointment off the pinboard").clicked() {
                    act = Some(PanelAct::ClearPin);
                }

                ui.separator();
                // tabControl: Waiting, Emp, Prov, Reminders.
                ui.horizontal(|ui| {
                    let reminders = if p.reminders.is_empty() { "Reminders".to_string() } else { "Reminders*".to_string() };
                    for (i, name) in ["Waiting", "Emp", "Prov", reminders.as_str()].into_iter().enumerate() {
                        if ui.selectable_label(p.tab == i, name).clicked() {
                            p.tab = i;
                        }
                    }
                });
                let g = match p.tab {
                    0 => waiting_grid(p),
                    1 => sched_grid(&p.emp, "Employee"),
                    2 => sched_grid(&p.prov, "Provider"),
                    _ => reminder_grid(&p.reminders),
                };
                let (rect, _) = ui.allocate_exact_size(vec2(PANEL_WIDTH - 14.0, 170.0), Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = grid_with(&mut child, "appt_panel_tab", &g, |_| false);
                if let Some(i) = r.double_clicked {
                    match p.tab {
                        1 | 2 => act = Some(PanelAct::SchedDay),
                        3 => {
                            if let Some(row) = p.reminders.get(i) {
                                act = Some(PanelAct::Reminder(row.task_num));
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(e) = &p.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
            });
        });
        // The waiting room ticks every second while it shows.
        if self.schedule.panel.tab == 0 && !self.schedule.panel.waiting.is_empty() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        Ok(act)
    }
}

impl Main {
    /// Carries out a click in the panel.
    pub(in super::super) fn panel_action(&mut self, act: PanelAct) -> Outcome<()> {
        match act {
            PanelAct::Date(d) => {
                // ModuleSelected(date): the calendar follows the date.
                self.schedule.date = d;
                self.schedule.panel.cal_month = None;
            }
            PanelAct::Week(w) => self.schedule.week = w,
            PanelAct::View(v) => self.schedule.view = Some(v),
            PanelAct::Refresh => {
                // RefreshPeriod: the book and the panel read again.
                self.schedule.day = None;
                self.schedule.panel.read_for = None;
            }
            PanelAct::LabCases => self.lists_lab_cases_open(),
            PanelAct::Confirm(def) => {
                let apt = self.schedule.selected_apt;
                if apt <= 0 {
                    return Ok(());
                }
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                if let Err(e) = self.session.appt_panel_set_confirmed(apt, def) {
                    // "Patient appointment was removed.": nothing selected any more.
                    self.schedule.selected_apt = 0;
                    self.schedule.day = None;
                    return Err(e.0);
                }
                self.schedule.day = None;
            }
            PanelAct::PinPick(i) => self.schedule.pin_selected = Some(i),
            PanelAct::ClearPin => self.clear_pin()?,
            PanelAct::SchedDay => {
                // GridEmpOrProv_DoubleClick.
                if self.schedule.week {
                    self.info = Some("Not available in weekly view".into());
                    return Ok(());
                }
                self.session.require(cd_model::EnumPermType::Schedules).map_err(|e| e.0)?;
                let date = self.schedule.date;
                self.open_schedule(vec![])?;
                self.open_schedule_day(date);
                let user = self.session.user.clone();
                let _ = cd_core::security_log::write(&mut self.session.db, &user, cd_model::EnumPermType::Schedules, 0, "", 0);
                self.schedule.day = None;
            }
            PanelAct::Search => self.search_open()?,
            PanelAct::AdvSearch => self.adv_search_open()?,
            PanelAct::SearchBox(a, view_provs) => self.search_action(a, &view_provs)?,
            PanelAct::Reminder(task) => match self.session.task_edit_open(task) {
                Ok(e) => self.tasks_push_edit(e)?,
                Err(_) => self.info = Some("The task no longer exists.".into()),
            },
        }
        Ok(())
    }
}

/// FillWaitingRoom: the rows kept by the view's and the clinic's operatories, the wait ticking from when the table
/// was read, bold in the alert color past WaitingRoomAlertTime minutes.
fn waiting_grid(p: &Panel) -> Grid {
    let mut g = Grid::new("", &[("Patient", 130.0), ("Waited", 70.0)]);
    let since = p.waiting_read.map_or(0, |t| t.elapsed().as_secs() as i64);
    for r in &p.waiting {
        if p.wait_ops.0.as_ref().is_some_and(|ops| !ops.contains(&r.op_num)) || p.wait_ops.1.as_ref().is_some_and(|ops| !ops.contains(&r.op_num)) {
            continue;
        }
        let secs = r.wait_secs + since;
        let row = g.add(cells([cd_core::Session::waiting_name(r, p.wait_style), cd_core::appt_panel::wait_text(secs)]));
        let minutes = (secs.rem_euclid(24 * 3600)) / 60;
        if p.wait_alert.0 > 0 && p.wait_alert.0 <= minutes {
            row.text_color = Some(p.wait_alert.1);
            row.bold = true;
        }
    }
    g
}

/// FillProvSched / FillEmpSched (with the Notes column, as outside headquarters).
fn sched_grid(rows: &[SchedRow], who: &str) -> Grid {
    let mut g = Grid::new("", &[(who, 80.0), ("Schedule", 70.0), ("Notes", 100.0)]);
    for r in rows {
        g.add(cells([r.name.clone(), r.schedule.clone(), r.note.clone()]));
    }
    g
}

/// RefreshReminders' grid: the status, the description on the priority's color.
fn reminder_grid(rows: &[ReminderRow]) -> Grid {
    let mut g = Grid::new("", &[("", 24.0), ("Description", 200.0)]);
    for r in rows {
        let status = match r.status.as_str() {
            "1" => "x",
            "4" => "N",
            _ => "",
        };
        let row = g.add(cells([status.to_string(), r.text.clone()]));
        row.back_color = r.color;
    }
    g
}

/// MonthCalendarOD: year and month arrows around "MMMM yyyy", six weeks of days (Sunday first), the selected day
/// filled, other months' days dimmed, and the "Today:" footer. Returns a day clicked.
fn draw_calendar(ui: &mut egui::Ui, month: NaiveDate, selected: NaiveDate, showing: &mut Option<NaiveDate>) -> Option<NaiveDate> {
    let mut picked = None;
    let today = Local::now().date_naive();
    egui::Frame::new().stroke(Stroke::new(1.0, Color32::from_gray(150))).fill(Color32::WHITE).inner_margin(4).show(ui, |ui| {
        ui.set_width(PANEL_WIDTH - 22.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if ui.small_button("<Y").on_hover_text("Back a year").clicked() {
                *showing = month.checked_sub_months(Months::new(12));
            }
            if ui.small_button("<M").on_hover_text("Back a month").clicked() {
                *showing = month.checked_sub_months(Months::new(1));
            }
            ui.label(RichText::new(month.format("%B %Y").to_string()).strong());
            if ui.small_button("M>").on_hover_text("Forward a month").clicked() {
                *showing = month.checked_add_months(Months::new(1));
            }
            if ui.small_button("Y>").on_hover_text("Forward a year").clicked() {
                *showing = month.checked_add_months(Months::new(12));
            }
        });
        let w = (PANEL_WIDTH - 30.0) / 7.0;
        egui::Grid::new("appt_cal").num_columns(7).spacing(vec2(0.0, 0.0)).min_col_width(w).max_col_width(w).show(ui, |ui| {
            for d in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] {
                ui.label(RichText::new(d).small().color(Color32::from_gray(90)));
            }
            ui.end_row();
            for (i, d) in calendar_days(month).into_iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 18.0), Sense::click());
                let is_sel = d == selected;
                if is_sel {
                    ui.painter().rect_filled(rect.shrink(1.0), 3.0, Color32::from_rgb(0, 120, 215));
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect.shrink(1.0), 3.0, Color32::from_rgb(229, 239, 251));
                }
                if d == today {
                    ui.painter().rect_stroke(rect.shrink(1.0), 3.0, Stroke::new(1.0, Color32::from_rgb(200, 30, 30)), egui::StrokeKind::Inside);
                }
                let color = if is_sel {
                    Color32::WHITE
                } else if d.month() == month.month() {
                    Color32::BLACK
                } else {
                    Color32::from_gray(170)
                };
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, d.day().to_string(), egui::FontId::proportional(12.0), color);
                let long = d.format("%A, %B %-d, %Y").to_string();
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &long));
                let resp = resp.on_hover_text(&long);
                if resp.clicked() {
                    picked = Some(d);
                    // A day in another month shows that month.
                    *showing = None;
                }
                if i % 7 == 6 {
                    ui.end_row();
                }
            }
        });
        if ui.link(format!("Today: {}", today.format("%-m/%-d/%Y"))).clicked() {
            picked = Some(today);
            *showing = None;
        }
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_starts_on_sunday() {
        let days = calendar_days(NaiveDate::from_ymd_opt(2034, 5, 1).unwrap());
        assert_eq!(days[0], NaiveDate::from_ymd_opt(2034, 4, 30).unwrap());
        assert_eq!(days.len(), 42);
        let days = calendar_days(NaiveDate::from_ymd_opt(2033, 1, 1).unwrap());
        // 1/1/2033 is a Saturday.
        assert_eq!(days[0], NaiveDate::from_ymd_opt(2032, 12, 26).unwrap());
    }
}
