//! The Appointments module: one day of the book, drawn as 24.3 draws it (ControlApptPanel).
use super::shell::Main;
use super::widgets::rgb;
use super::{Outcome, RED};
use cd_core::schedule::{Block, Day, Span};
use cd_model::{ApptStatus, ApptViewAlignment, ApptViewStackBehavior};
use chrono::{Local, NaiveDate, Timelike};
use eframe::egui::{self, pos2, vec2, RichText, Align2, Color32, ComboBox, FontId, Painter, Pos2, Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind};

#[path = "appts_week.rs"]
mod week;

pub(super) struct Schedule {
    pub date: NaiveDate,
    pub day: Option<Day>,
    /// The appointment view chosen; None for the user's own.
    pub view: Option<i64>,
    /// Where each appointment was drawn last, and its patient.
    pub drawn: Vec<(Rect, i64)>,
    pub selected_apt: i64,
    /// The day the book was last scrolled to its start time for.
    pub scrolled: Option<NaiveDate>,
    /// The pinboard: appointments waiting to be dragged onto the book (kept in memory, as 24.3 keeps it).
    pub pinboard: Vec<cd_core::appt_move::PinItem>,
    pub pin_selected: Option<usize>,
    /// The blockout window or question showing, and the blockout Cut or Copy put on the clipboard.
    pub blockout: Option<super::blockouts::BlockoutUi>,
    pub blockout_clip: Option<cd_core::blockouts::Blockout>,
    /// The Blockout menu's items for the last right-clicked slot.
    pub block_menu: Option<((i64, chrono::NaiveDateTime), cd_core::blockouts::BlockoutMenu)>,
    /// The Print Setup window (toolbar Print).
    pub print: Option<super::appt_print::PrintWin>,
    /// The week view (toggleDayWeek), and the week it shows.
    pub week: bool,
    pub week_data: Option<cd_core::schedule::Week>,
    /// The week the week view was last scrolled to its start time for.
    pub week_scrolled: Option<NaiveDate>,
}

impl Schedule {
    pub fn new() -> Schedule {
        Schedule { date: Local::now().date_naive(), day: None, view: None, drawn: vec![], selected_apt: 0, scrolled: None, pinboard: vec![], pin_selected: None, blockout: None, blockout_clip: None, block_menu: None, print: None, week: false, week_data: None, week_scrolled: None }
    }
}

pub(super) enum Picked {
    /// One click selects the patient, as in the original.
    Select(i64, i64),
    /// A double click opens the Edit Appointment window.
    Open(i64, i64),
    /// A double click on an empty slot makes an appointment there: the operatory and the time, rounded down to the increment.
    Empty(i64, chrono::NaiveDateTime),
    /// An appointment dragged to an operatory and time (rounded to the nearest increment).
    Move(i64, i64, chrono::NaiveDateTime),
    /// An appointment's bottom edge dragged: its new length in minutes.
    Resize(i64, i64),
    /// A pinboard appointment dropped on the book.
    FromPin(i64, i64, chrono::NaiveDateTime),
    /// A choice from an appointment's right-click menu.
    Menu(i64, MenuAction),
    /// A choice from the Blockout menu (right-click on an empty slot): the operatory, the time clicked.
    Block(i64, chrono::NaiveDateTime, super::blockouts::BlockAct),
    /// Week view: a day's header clicked opens that day in the day view.
    Header(NaiveDate),
    /// Week view: a click on a day makes it the selected date.
    Day(NaiveDate),
}

/// The appointment right-click menu (menuApt in 24.3) as far as it is built.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MenuAction {
    CopyToPinboard,
    Unsched,
    Break,
    Complete,
    Delete,
    PatAppts,
    RoutingSlip,
    OrthoChart,
}

/// What a pinboard item carries while dragged.
#[derive(Clone, Copy)]
pub(super) struct PinDrag {
    pub apt_num: i64,
    pub minutes: i64,
}

/// An appointment being dragged: which, where the pointer grabbed it, and whether by its bottom edge.
#[derive(Clone, Copy)]
struct Drag {
    apt_num: i64,
    grab: egui::Vec2,
    rect: Rect,
    origin: Pos2,
    resize: bool,
}

/// Height of one row, which is one increment (or part of one, with several rows per increment).
const ROW: f32 = 16.0;
const TIME_WIDTH: f32 = 46.0;
const PROV_WIDTH: f32 = 9.0;
const HEADER: f32 = 22.0;
const LIGHT: Color32 = Color32::from_rgb(211, 211, 211);
const DARK_GRAY: Color32 = Color32::from_rgb(169, 169, 169);
const TIMEBAR: Color32 = Color32::from_rgb(236, 238, 242);

impl Main {
    pub(super) fn show_schedule(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        self.show_appt_toolbar(ui)?;
        let mut refresh = false;
        let mut date = self.schedule.date;
        let mut view = self.schedule.view;
        let mut week = self.schedule.week;
        let week_range = self.schedule.week_data.as_ref().map(|w| (w.start, w.end));
        ui.horizontal_wrapped(|ui| {
            // toggleDayWeek.
            if ui.selectable_label(!week, "Day").on_hover_text("Show one day").clicked() {
                week = false;
            }
            if ui.selectable_label(week, "Week").on_hover_text("Show the week").clicked() {
                week = true;
            }
            ui.separator();
            if ui.button("Previous day").clicked() {
                date = date.pred_opt().unwrap_or(date);
            }
            if ui.button("Today").clicked() {
                date = Local::now().date_naive();
            }
            if ui.button("Next day").clicked() {
                date = date.succ_opt().unwrap_or(date);
            }
            // butBackWeek / butFwdWeek: seven days either way.
            if ui.button("Previous week").clicked() {
                date -= chrono::TimeDelta::days(7);
            }
            if ui.button("Next week").clicked() {
                date += chrono::TimeDelta::days(7);
            }
            // butBackMonth / butFwdMonth: AddMonths, the day kept or the month's last.
            if ui.button("Previous month").clicked() {
                date = date.checked_sub_months(chrono::Months::new(1)).unwrap_or(date);
            }
            if ui.button("Next month").clicked() {
                date = date.checked_add_months(chrono::Months::new(1)).unwrap_or(date);
            }
            refresh = ui.button("Refresh").clicked();
            match week_range.filter(|_| week) {
                Some((start, end)) if start <= date && date <= end => {
                    ui.heading(format!("{} - {}", start.format("%A, %B %-d, %Y"), end.format("%A, %B %-d, %Y")));
                }
                _ => {
                    ui.heading(date.format("%A, %B %-d, %Y").to_string());
                }
            }
            ui.separator();
            if let Some(day) = &self.schedule.day {
                // As in the original: "none" first, then the views; the first twelve named after their function keys.
                let label = |i: usize, name: &str| if i < 12 { format!("F{}-{name}", i + 1) } else { name.to_string() };
                let current = day.views.iter().position(|v| v.0 == day.view).map_or("none".to_string(), |i| label(i, &day.views[i].1));
                ui.label("View");
                ComboBox::from_id_salt("appt_view").selected_text(current).show_ui(ui, |ui| {
                    if ui.selectable_label(day.view == 0, "none").clicked() {
                        view = Some(0);
                    }
                    for (i, (num, name)) in day.views.iter().enumerate() {
                        if ui.selectable_label(day.view == *num, label(i, name)).clicked() {
                            view = Some(*num);
                        }
                    }
                });
            }
        });
        if let Some(day) = &self.schedule.day {
            for (i, key) in [egui::Key::F1, egui::Key::F2, egui::Key::F3, egui::Key::F4, egui::Key::F5, egui::Key::F6, egui::Key::F7, egui::Key::F8, egui::Key::F9, egui::Key::F10, egui::Key::F11, egui::Key::F12].into_iter().enumerate() {
                if ui.input(|inp| inp.key_pressed(key)) {
                    if let Some((num, _)) = day.views.get(i) {
                        view = Some(*num);
                    }
                }
            }
        }
        let changed_view = view != self.schedule.view;
        let changed_mode = week != self.schedule.week;
        self.schedule.date = date;
        self.schedule.view = view;
        self.schedule.week = week;
        // A refresh, another view, or the book marked stale (day cleared): the week too.
        let stale = refresh || changed_view || self.schedule.day.is_none();
        if refresh || changed_view || self.schedule.day.as_ref().is_none_or(|d| d.date != date) {
            let loaded = self.session.db.ensure_connected().map_err(cd_core::Error::from).and_then(|_| self.session.schedule(date, view));
            match loaded {
                Ok(day) => self.schedule.day = Some(day),
                Err(e) => {
                    // An empty day stops it trying again every frame; Refresh tries again.
                    self.schedule.day = Some(Day { date, increment: 10, rows_per_incr: 1, ..Default::default() });
                    return Err(e.to_string());
                }
            }
        }
        if !week {
            self.schedule.week_data = None;
        } else if changed_mode || stale || self.schedule.week_data.as_ref().is_none_or(|w| date < w.start || date > w.end) {
            // ModuleSelected in week view: the whole week again (the day above is also kept, for the toolbar).
            match self.session.schedule_week(date, view) {
                Ok(w) => self.schedule.week_data = Some(w),
                Err(e) => {
                    self.schedule.week_data = Some(cd_core::schedule::Week { start: date, end: date, days: vec![] });
                    return Err(e.to_string());
                }
            }
        }
        let ortho_item = self.appt_ortho_item();
        self.show_blockout(ui.ctx())?;
        self.show_appt_print(ui.ctx())?;
        // The Blockout menu's items for the slot last right-clicked (worked out here, where the database is at hand).
        let slot: Option<(i64, chrono::NaiveDateTime)> = ui.data(|d| d.get_temp(egui::Id::unique("book_menu_slot"))).flatten();
        if let Some(k) = slot {
            if self.schedule.block_menu.as_ref().map(|m| m.0) != Some(k) {
                let has_clip = self.schedule.blockout_clip.is_some();
                if let Ok(m) = self.session.blockout_menu(k.1, k.0, has_clip) {
                    self.schedule.block_menu = Some((k, m));
                }
            }
        }
        let block_menu = self.schedule.block_menu.clone();
        let Some(day) = &self.schedule.day else { return Ok(()) };
        let week_data = self.schedule.week_data.as_ref().filter(|_| self.schedule.week);
        let hidden = week_data.map_or(day.hidden, |w| w.days.iter().map(|d| d.hidden).sum());
        if hidden > 0 {
            ui.colored_label(RED, format!("{} appointment(s) are in operatories this view does not show.", hidden));
        }
        let scroll_to = match week_data {
            Some(w) => {
                let to = (self.schedule.week_scrolled != Some(w.start)).then(|| y_of(day, day.scroll_start));
                self.schedule.week_scrolled = Some(w.start);
                to
            }
            None => {
                self.schedule.week_scrolled = None;
                (self.schedule.scrolled != Some(day.date)).then(|| y_of(day, day.scroll_start))
            }
        };
        self.schedule.scrolled = Some(day.date);
        let mut pin_clear = false;
        let mut pin_pick: Option<usize> = None;
        let pins = self.schedule.pinboard.clone();
        let pin_selected = self.schedule.pin_selected;
        let (picked, drawn) = ui
            .horizontal_top(|ui| {
                let book_w = (ui.available_width() - 190.0).max(300.0);
                let out = ui
                    .allocate_ui_with_layout(vec2(book_w, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| match week_data {
                        Some(w) => week::draw_week(ui, w, self.schedule.selected_apt, scroll_to, ortho_item.as_deref(), &block_menu),
                        None => draw_day(ui, day, self.schedule.selected_apt, scroll_to, ortho_item.as_deref(), &block_menu),
                    })
                    .inner;
                ui.vertical(|ui| {
                    ui.set_width(180.0);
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
                                    ui.set_width(168.0);
                                    ui.label(RichText::new(&item.patient).strong().color(Color32::BLACK));
                                    ui.label(RichText::new(&item.procs).small().color(Color32::BLACK));
                                    ui.label(RichText::new(format!("{} min", item.minutes)).small().color(Color32::BLACK));
                                });
                        });
                        if r.response.clicked() {
                            pin_pick = Some(i);
                        }
                    }
                    if pins.is_empty() {
                        ui.label(RichText::new("Drag an appointment here with Copy to Pinboard (right-click it).").small());
                    }
                    ui.add_space(4.0);
                    pin_clear = ui.button("Clear").on_hover_text("Clear the selected appointment off the pinboard").clicked();
                });
                out
            })
            .inner;
        if let Some(i) = pin_pick {
            self.schedule.pin_selected = Some(i);
        }
        if pin_clear {
            self.clear_pin()?;
        }
        self.schedule.drawn = drawn;
        match picked {
            None => Ok(()),
            Some(Picked::Select(pat_num, apt_num)) => {
                self.schedule.selected_apt = apt_num;
                self.select_patient_num(pat_num)
            }
            Some(Picked::Open(pat_num, apt_num)) => {
                self.schedule.selected_apt = apt_num;
                self.select_patient_num(pat_num)?;
                let form = super::appt_edit::ApptEditForm::open(&mut self.session, apt_num).map_err(|e| e.to_string())?;
                self.appt_edit = Some(Box::new(form));
                Ok(())
            }
            Some(Picked::Empty(op_num, at)) => self.start_appointment_at(op_num, at),
            Some(Picked::Move(apt_num, op_num, at)) => {
                self.schedule.selected_apt = apt_num;
                self.move_flow = Some(super::appt_toolbar::MoveFlow { apt_num, op_num, at, answers: Default::default(), asking: None, from_pin: false, breaking: false });
                self.step_move()
            }
            Some(Picked::FromPin(apt_num, op_num, at)) => {
                self.move_flow = Some(super::appt_toolbar::MoveFlow { apt_num, op_num, at, answers: Default::default(), asking: None, from_pin: true, breaking: false });
                self.step_move()
            }
            Some(Picked::Menu(apt_num, action)) => {
                self.schedule.selected_apt = apt_num;
                self.menu_action(apt_num, action)
            }
            Some(Picked::Block(op, at, act)) => self.blockout_action(op, at, act),
            Some(Picked::Header(date)) => {
                // Clicking a day's header in week view: that day, in the day view.
                self.schedule.date = date;
                self.schedule.week = false;
                self.schedule.week_data = None;
                Ok(())
            }
            Some(Picked::Day(date)) => {
                self.schedule.date = date;
                Ok(())
            }
            Some(Picked::Resize(apt_num, minutes)) => {
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                self.session.appt_resize(apt_num, minutes).map_err(|e| e.to_string())?;
                self.after_change()
            }
        }
    }
}

/// Vertical position of a time, in minutes from midnight.
fn y_of(day: &Day, minute: i64) -> f32 {
    minute as f32 / day.increment.max(1) as f32 * day.rows_per_incr as f32 * ROW
}

fn hour_text(hour: u32) -> String {
    let h = (hour + 11) % 12 + 1;
    format!("{h}{}", if hour < 12 { "am" } else { "pm" })
}

/// Draws the day. Returns a clicked appointment, and where each was drawn.
fn draw_day(ui: &mut egui::Ui, day: &Day, selected: i64, scroll_to: Option<f32>, ortho_item: Option<&str>, block_menu: &Option<((i64, chrono::NaiveDateTime), cd_core::blockouts::BlockoutMenu)>) -> (Option<Picked>, Vec<(Rect, i64)>) {
    let ops = day.columns.len().max(1) as f32;
    let provs_width = PROV_WIDTH * day.prov_bars.len() as f32;
    let column = ((ui.available_width() - 2.0 * TIME_WIDTH - provs_width - 16.0) / ops).max(120.0);
    let width = 2.0 * TIME_WIDTH + provs_width + column * ops;
    let height = y_of(day, 24 * 60);
    let mut picked = None;
    let mut drawn = vec![];
    ScrollArea::horizontal().id_salt("days").show(ui, |ui| {
        // Headers: provider colors over the provider bars, provider colors and names over the operatories.
        let (head, _) = ui.allocate_exact_size(vec2(width, HEADER), Sense::hover());
        let painter = ui.painter_at(head);
        let x_provs = head.left() + TIME_WIDTH;
        for (i, bar) in day.prov_bars.iter().enumerate() {
            let r = Rect::from_min_size(pos2(x_provs + PROV_WIDTH * i as f32, head.top()), vec2(PROV_WIDTH, HEADER));
            painter.rect_filled(r, 0.0, rgb(bar.color));
            painter.vline(r.left(), r.y_range(), Stroke::new(1.0, DARK_GRAY));
        }
        let x_ops = x_provs + provs_width;
        for (i, c) in day.columns.iter().enumerate() {
            let r = Rect::from_min_size(pos2(x_ops + column * i as f32, head.top()), vec2(column, HEADER));
            if let Some(color) = c.header_color {
                painter.rect_filled(r, 0.0, rgb(color));
            }
            let font = FontId::proportional(13.0);
            let galley = painter.layout_no_wrap(c.name.clone(), font.clone(), Color32::BLACK);
            let at = if galley.size().x > column - 2.0 { pos2(r.left() + 1.0, r.center().y) } else { pos2(r.center().x - galley.size().x / 2.0, r.center().y) };
            painter.with_clip_rect(r).text(at, Align2::LEFT_CENTER, &c.name, font, Color32::BLACK);
            painter.vline(r.left(), r.y_range(), Stroke::new(1.0, DARK_GRAY));
        }
        painter.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, DARK_GRAY));
        let mut area = ScrollArea::vertical().id_salt("hours").auto_shrink(false);
        if let Some(y) = scroll_to {
            area = area.vertical_scroll_offset(y);
        }
        area.show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
            let drag_id = egui::Id::unique("book_drag");
            let p = ui.painter_at(rect);
            let top = rect.top();
            let y = |minute: i64| top + y_of(day, minute);
            let span_rect = |left: f32, w: f32, s: Span| Rect::from_min_max(pos2(left, y(s.start)), pos2(left + w, y(s.end)));
            // Time bars, both sides.
            for left in [rect.left(), rect.right() - TIME_WIDTH] {
                let bar = Rect::from_min_size(pos2(left, top), vec2(TIME_WIDTH, height));
                p.rect_filled(bar, 0.0, TIMEBAR);
                let is_left = left == rect.left();
                for hour in 0..24u32 {
                    let hy = y(hour as i64 * 60);
                    p.hline(bar.x_range(), hy - 1.0, Stroke::new(1.0, LIGHT));
                    p.hline(bar.x_range(), hy, Stroke::new(1.0, Color32::from_gray(110)));
                    let (anchor, x) = if is_left { (Align2::RIGHT_TOP, bar.right() - 3.0) } else { (Align2::LEFT_TOP, bar.left() + 3.0) };
                    p.text(pos2(x, hy + 1.0), anchor, hour_text(hour), FontId::proportional(12.5), Color32::from_gray(20));
                    let marks: &[(&str, i64)] = match day.increment {
                        5 => &[(":15", 15), (":30", 30), (":45", 45)],
                        15 => &[(":15", 15), (":30", 30), (":45", 45)],
                        _ => &[(":10", 10), (":20", 20), (":30", 30), (":40", 40), (":50", 50)],
                    };
                    for (label, m) in marks {
                        p.text(pos2(x, y(hour as i64 * 60 + m) + 1.0), anchor, *label, FontId::proportional(10.5), Color32::from_gray(70));
                    }
                }
            }
            // Provider bars: closed, then each provider's scheduled time, then the time booked with them.
            let x_provs = rect.left() + TIME_WIDTH;
            let bars = Rect::from_min_size(pos2(x_provs, top), vec2(provs_width, height));
            p.rect_filled(bars, 0.0, rgb(day.colors.closed));
            for (i, bar) in day.prov_bars.iter().enumerate() {
                let left = x_provs + PROV_WIDTH * i as f32;
                for s in &bar.open {
                    p.rect_filled(span_rect(left, PROV_WIDTH, *s), 0.0, rgb(day.colors.open));
                }
                for (k, &count) in bar.booked.iter().enumerate() {
                    if count == 0 {
                        continue;
                    }
                    let start = k as i64 * day.increment;
                    let r = span_rect(left + 1.0, PROV_WIDTH - 1.0, Span { start, end: start + day.increment }).shrink2(vec2(0.0, 0.5));
                    match count {
                        1 => {
                            p.rect_filled(r, 0.0, rgb(bar.color));
                        }
                        2 => {
                            p.rect_filled(r, 0.0, rgb(bar.color));
                            hatch(&p, r, Color32::BLACK);
                        }
                        _ => {
                            p.rect_filled(r, 0.0, Color32::from_gray(60));
                        }
                    }
                }
            }
            grid_lines(&p, day, bars, top);
            for i in 0..=day.prov_bars.len() {
                p.vline(x_provs + PROV_WIDTH * i as f32, bars.y_range(), Stroke::new(1.0, DARK_GRAY));
            }
            // Operatories: closed, holiday, open where a provider is scheduled, provider strips, blockouts.
            let x_ops = x_provs + provs_width;
            let main = Rect::from_min_size(pos2(x_ops, top), vec2(column * ops, height));
            p.rect_filled(main, 0.0, rgb(day.colors.closed));
            if day.holiday {
                p.rect_filled(main, 0.0, rgb(day.colors.holiday));
            }
            for (i, c) in day.columns.iter().enumerate() {
                let left = x_ops + column * i as f32;
                for s in &c.open {
                    p.rect_filled(span_rect(left, column, *s), 0.0, rgb(day.colors.open));
                }
                for strip in &c.strips {
                    let shift = if strip.secondary { day.prov_bar_width } else { 0.0 };
                    p.rect_filled(span_rect(left + shift, day.prov_bar_width, strip.span), 0.0, rgb(strip.color));
                }
            }
            for b in &day.blockouts {
                let left = x_ops + column * b.column as f32 + day.prov_bar_width * 2.0;
                let r = span_rect(left, column - 1.0 - day.prov_bar_width * 2.0, b.span);
                p.rect_stroke(r.shrink(1.0), 0.0, Stroke::new(2.0, rgb(b.color)), StrokeKind::Inside);
                let galley = p.layout(b.text.replace("\r\n", "\n"), FontId::proportional(12.0), rgb(day.colors.blockout_text), r.width() - 6.0);
                p.with_clip_rect(r).galley(r.min + vec2(3.0, 2.0), galley, Color32::BLACK);
            }
            grid_lines(&p, day, main, top);
            for i in 0..=day.columns.len() {
                p.vline(x_ops + column * i as f32, main.y_range(), Stroke::new(1.0, DARK_GRAY));
            }
            // Appointments.
            let mut hovered: Option<(&Block, Rect)> = None;
            let mut blocks_drawn: Vec<(i64, Rect)> = vec![];
            for b in &day.blocks {
                let start = b.start.hour() as i64 * 60 + b.start.minute() as i64;
                let lane = (column - 1.0) / b.lanes as f32;
                let left = x_ops + column * b.column as f32 + 1.0 + lane * b.lane as f32;
                let r = Rect::from_min_max(pos2(left, y(start)), pos2(left + lane - 1.0, y(start + b.minutes)));
                draw_appt(&p, day, b, r);
                if b.apt_num == selected {
                    p.rect_stroke(r.expand(1.0), 2.0, Stroke::new(2.5, Color32::from_rgb(20, 20, 20)), StrokeKind::Outside);
                }
                if response.hover_pos().is_some_and(|h| r.contains(h)) {
                    hovered = Some((b, r));
                }
                drawn.push((r, b.pat_num));
                blocks_drawn.push((b.apt_num, r));
            }
            // The time now, on today's book.
            let now = Local::now();
            if now.date_naive() == day.date {
                let ny = y(now.hour() as i64 * 60 + now.minute() as i64);
                p.hline(rect.x_range(), ny, Stroke::new(1.6, Color32::RED));
            }
            // Dragging: grab an appointment (by its bottom edge to resize), let go to move it.
            let to_minute = |py: f32| -> i64 { (((py - top) / ROW) * day.increment as f32 / day.rows_per_incr.max(1) as f32) as i64 };
            let round = |m: i64| -> i64 {
                let inc = day.increment.max(1);
                ((m as f64 / inc as f64).round() as i64) * inc
            };
            if response.drag_started() {
                // Where the button went down, not where the drag was noticed a few pixels later.
                let origin = ui.input(|i| i.pointer.press_origin());
                if let Some((apt_num, r)) = origin.and_then(|o| blocks_drawn.iter().rev().find(|(_, r)| r.contains(o)).copied()) {
                    let origin = origin.unwrap_or_default();
                    let resize = origin.y > r.bottom() - 6.0;
                    ui.data_mut(|d| d.insert_temp(drag_id, Drag { apt_num, grab: origin - r.min, rect: r, origin, resize }));
                }
            }
            let drag: Option<Drag> = ui.data(|d| d.get_temp(drag_id));
            if let (Some(g), Some(pos)) = (drag, response.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos()))) {
                let ghost = if g.resize { Rect::from_min_max(g.rect.min, pos2(g.rect.right(), pos.y.max(g.rect.top() + 4.0))) } else { Rect::from_min_size(pos - g.grab, g.rect.size()) };
                if response.dragged() {
                    p.rect_stroke(ghost, 2.0, Stroke::new(2.0, Color32::from_rgb(37, 99, 235)), StrokeKind::Outside);
                }
                if response.drag_stopped() {
                    ui.data_mut(|d| d.remove::<Drag>(drag_id));
                    let moved = (pos.x - g.origin.x).abs() >= 7.0 || (pos.y - g.origin.y).abs() >= 7.0;
                    if moved && g.resize {
                        let start = to_minute(g.rect.top() + 0.5);
                        let bottom = round(to_minute(ghost.bottom()));
                        picked = Some(Picked::Resize(g.apt_num, bottom - round(start)));
                    } else if moved {
                        let cx = ghost.center().x;
                        let index = if cx < x_ops { 0 } else { (((cx - x_ops) / column) as usize).min(day.columns.len().saturating_sub(1)) };
                        let minute = round(to_minute(ghost.top().max(top))).clamp(0, 24 * 60 - day.increment);
                        if let Some(c) = day.columns.get(index) {
                            picked = Some(Picked::Move(g.apt_num, c.op_num, day.date.and_time(chrono::NaiveTime::MIN) + chrono::TimeDelta::minutes(minute)));
                        }
                    }
                }
            }
            // A pinboard appointment dragged over the book: its outline where it would go, then the drop.
            if let (Some(pin), Some(pos)) = (response.dnd_hover_payload::<PinDrag>(), ui.input(|i| i.pointer.latest_pos())) {
                let rows = pin.minutes as f32 / day.increment.max(1) as f32 * day.rows_per_incr.max(1) as f32;
                p.rect_stroke(Rect::from_min_size(pos, vec2(column - 2.0, rows * ROW)), 2.0, Stroke::new(2.0, Color32::from_rgb(37, 99, 235)), StrokeKind::Outside);
            }
            if let (Some(pin), Some(pos)) = (response.dnd_release_payload::<PinDrag>(), ui.input(|i| i.pointer.latest_pos())) {
                let index = if pos.x < x_ops { 0 } else { (((pos.x + column / 2.0 - x_ops) / column) as usize).min(day.columns.len().saturating_sub(1)) };
                let minute = round(to_minute(pos.y.max(top))).clamp(0, 24 * 60 - day.increment);
                if let Some(c) = day.columns.get(index) {
                    picked = Some(Picked::FromPin(pin.apt_num, c.op_num, day.date.and_time(chrono::NaiveTime::MIN) + chrono::TimeDelta::minutes(minute)));
                }
            }
            let menu_id = egui::Id::unique("book_menu_apt");
            let slot_id = egui::Id::unique("book_menu_slot");
            if response.secondary_clicked() {
                let apt = hovered.map(|(b, _)| (b.apt_num, b.pat_num));
                ui.data_mut(|d| d.insert_temp(menu_id, apt));
                // The operatory and time under the click, for the Blockout menu (e.DateT is not rounded).
                let slot = response.interact_pointer_pos().filter(|p| p.x > x_ops && p.x < x_ops + column * ops).and_then(|p| {
                    let index = (((p.x - x_ops) / column) as usize).min(day.columns.len().saturating_sub(1));
                    let minute = (((p.y - top) / ROW) * day.increment as f32 / day.rows_per_incr.max(1) as f32).floor() as i64;
                    day.columns.get(index).map(|c| (c.op_num, day.date.and_time(chrono::NaiveTime::MIN) + chrono::TimeDelta::minutes(minute.clamp(0, 24 * 60 - 1))))
                });
                ui.data_mut(|d| d.insert_temp(slot_id, slot));
                if let Some((apt_num, pat_num)) = apt {
                    picked = Some(Picked::Select(pat_num, apt_num));
                }
            }
            let menu_apt: Option<(i64, i64)> = ui.data(|d| d.get_temp(menu_id)).flatten();
            let menu_slot: Option<(i64, chrono::NaiveDateTime)> = ui.data(|d| d.get_temp(slot_id)).flatten();
            response.context_menu(|ui| {
                if let Some(p) = book_menu(ui, menu_apt, menu_slot, block_menu, ortho_item) {
                    picked = Some(p);
                }
            });
            if picked.is_some() {
            } else if let Some((b, _)) = hovered {
                if response.double_clicked() {
                    picked = Some(Picked::Open(b.pat_num, b.apt_num));
                } else if response.clicked() {
                    picked = Some(Picked::Select(b.pat_num, b.apt_num));
                }
                let mut details = format!("{}\n{} - {}  {}\n{}", b.patient, b.start.format("%-I:%M %p"), b.end().format("%-I:%M %p"), b.provider, b.procedures);
                if !b.confirmed.is_empty() {
                    details += &format!("\n{}", b.confirmed);
                }
                if !b.note.trim().is_empty() {
                    details += &format!("\n\n{}", b.note.trim());
                }
                response.on_hover_text(details + "\n\nClick to select the patient, double-click to edit the appointment.");
            } else if let Some(p) = response.interact_pointer_pos().filter(|p| response.double_clicked() && p.x > x_ops && p.x < x_ops + column * ops) {
                let index = (((p.x - x_ops) / column) as usize).min(day.columns.len().saturating_sub(1));
                let rows = ((p.y - top) / ROW).floor() as i64;
                let minute = rows * day.increment / day.rows_per_incr.max(1);
                let minute = minute - minute % day.increment.max(1);
                if let Some(c) = day.columns.get(index) {
                    picked = Some(Picked::Empty(c.op_num, day.date.and_time(chrono::NaiveTime::MIN) + chrono::TimeDelta::minutes(minute)));
                }
            }
        });
    });
    (picked, drawn)
}

/// The book's right-click menu: the appointment menu over an appointment, else the Blockout menu for the slot.
pub(super) fn book_menu(ui: &mut egui::Ui, menu_apt: Option<(i64, i64)>, menu_slot: Option<(i64, chrono::NaiveDateTime)>, block_menu: &Option<((i64, chrono::NaiveDateTime), cd_core::blockouts::BlockoutMenu)>, ortho_item: Option<&str>) -> Option<Picked> {
    let mut picked = None;
    let Some((apt_num, _)) = menu_apt else {
        // The Blockout menu, with 24.3's enabled items.
        let Some((op, at)) = menu_slot else {
            ui.label("Right-click an operatory.");
            return picked;
        };
        let m = block_menu.as_ref().filter(|m| m.0 == (op, at)).map(|m| m.1.clone()).unwrap_or_default();
        use super::blockouts::BlockAct as A;
        for (label, on, act) in [
            ("Edit Blockout", m.edit, A::Edit),
            ("Cut Blockout", m.cut, A::Cut),
            ("Copy Blockout", m.copy, A::Copy),
            ("Paste Blockout", m.paste, A::Paste),
            ("Delete Blockout", m.delete, A::Delete),
            ("Add Blockout", true, A::Add),
        ] {
            if ui.add_enabled(on, egui::Button::new(label)).clicked() {
                picked = Some(Picked::Block(op, at, act));
                ui.close();
            }
        }
        let clinics_on = m.clinics;
        if ui.button("Blockout Cut-Copy-Paste").clicked() {
            picked = Some(Picked::Block(op, at, A::CutCopyPaste));
            ui.close();
        }
        let clears: Vec<(&str, A)> = if clinics_on {
            vec![("Clear All Blockouts for Day, Op only", A::ClearOp), ("Clear All Blockouts for Day, Clinic only", A::ClearClinic)]
        } else {
            vec![("Clear All Blockouts for Day", A::ClearDay), ("Clear All Blockouts for Day, Op only", A::ClearOp)]
        };
        for (label, act) in clears {
            if ui.add_enabled(m.clear, egui::Button::new(label)).clicked() {
                picked = Some(Picked::Block(op, at, act));
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Edit Blockout Types").clicked() {
            picked = Some(Picked::Block(op, at, A::Types));
            ui.close();
        }
        if m.multiple {
            ui.label(RichText::new("There are multiple blockouts in this slot.  You should try to delete or move one of them.").italics());
        }
        return picked;
    };
    for (label, action) in [
        ("Copy to Pinboard", MenuAction::CopyToPinboard),
        ("Send to Unscheduled List", MenuAction::Unsched),
        ("Break Appointment", MenuAction::Break),
        ("Set Complete", MenuAction::Complete),
        ("Delete", MenuAction::Delete),
        ("Patient Appointments", MenuAction::PatAppts),
    ] {
        if ui.button(label).clicked() {
            picked = Some(Picked::Menu(apt_num, action));
            ui.close();
        }
    }
    ui.separator();
    for label in ["Mark as ASAP", "Copy Appointment Structure", "Print Label", "Print Card"] {
        ui.add_enabled(false, egui::Button::new(label)).on_disabled_hover_text("Not built yet in this program.");
    }
    if ui.button("Routing Slip").clicked() {
        picked = Some(Picked::Menu(apt_num, MenuAction::RoutingSlip));
        ui.close();
    }
    ui.add_enabled(false, egui::Button::new("Show eClipboard QR")).on_disabled_hover_text("Not built yet in this program.");
    if let Some(caption) = ortho_item {
        if ui.button(caption).clicked() {
            picked = Some(Picked::Menu(apt_num, MenuAction::OrthoChart));
            ui.close();
        }
    }
    picked
}

/// Light lines at every increment, and black lines on the hours.
fn grid_lines(p: &Painter, day: &Day, area: Rect, top: f32) {
    let mut m = 0;
    while m <= 24 * 60 {
        let y = top + y_of(day, m);
        if m % 60 == 0 {
            p.hline(area.x_range(), y - 1.0, Stroke::new(1.0, LIGHT));
            p.hline(area.x_range(), y, Stroke::new(1.0, Color32::BLACK));
        } else {
            p.hline(area.x_range(), y, Stroke::new(1.0, LIGHT));
        }
        m += day.increment.max(5);
    }
}

fn hatch(p: &Painter, r: Rect, color: Color32) {
    let clip = p.with_clip_rect(r);
    let mut x = r.left() - r.height();
    while x < r.right() {
        clip.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(1.0, color));
        x += 3.0;
    }
}

fn luminance(c: Color32) -> f32 {
    (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
}

/// One appointment (DrawOneAppt): the provider's time on the left, the view's elements on the right.
fn draw_appt(p: &Painter, day: &Day, b: &Block, r: Rect) {
    let w_prov = day.prov_bar_width.min(r.width() / 3.0);
    let rows_per_incr = day.rows_per_incr as usize;
    if r.width() < 14.0 {
        p.rect(r, 0.0, rgb(b.back_color), Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
        return;
    }
    let radius = 5.0_f32;
    let left = Rect::from_min_max(r.min, pos2(r.left() + w_prov, r.bottom()));
    let right = Rect::from_min_max(pos2(r.left() + w_prov, r.top()), r.max);
    p.rect_filled(right, egui::CornerRadius { nw: 0, sw: 0, ne: radius as u8, se: radius as u8 }, rgb(b.back_color));
    p.rect_filled(left, egui::CornerRadius { nw: radius as u8, sw: radius as u8, ne: 0, se: 0 }, Color32::WHITE);
    let shown = cd_core::schedule::pattern_showing(&b.pattern, day.increment, day.rows_per_incr);
    let shown2 = cd_core::schedule::pattern_showing(&b.pattern2, day.increment, day.rows_per_incr);
    for (i, c) in shown.iter().enumerate() {
        let y0 = r.top() + i as f32 * ROW;
        if y0 >= r.bottom() {
            break;
        }
        let row = Rect::from_min_max(pos2(r.left() + 0.5, y0 + 0.5), pos2(r.left() + w_prov, (y0 + ROW).min(r.bottom())));
        let second = shown2.get(i) == Some(&'X');
        if *c == 'X' && second {
            p.rect_filled(row, 0.0, rgb(b.prov_color));
            p.rect_filled(Rect::from_min_max(pos2(row.left() + w_prov / 2.0 - 0.5, row.top()), row.max), 0.0, rgb(b.prov_color2));
        } else if *c == 'X' {
            p.rect_filled(row, 0.0, rgb(b.prov_color));
        } else if second {
            p.rect_filled(row, 0.0, rgb(b.prov_color2));
        }
        if i % rows_per_incr == 0 {
            p.hline(r.left() + 1.0..=r.left() + w_prov, y0, Stroke::new(1.0, Color32::from_gray(140)));
        }
    }
    for (i, ch) in b.prov_bar_text.chars().enumerate() {
        let y0 = r.top() + i as f32 * ROW * rows_per_incr as f32;
        if y0 + ROW * rows_per_incr as f32 > r.bottom() {
            break;
        }
        p.text(pos2(r.left() + 1.0, y0), Align2::LEFT_TOP, ch, FontId::monospace(10.0), Color32::BLACK);
    }
    p.vline(r.left() + w_prov, r.y_range(), Stroke::new(1.0, Color32::BLACK));
    let font = FontId::proportional(12.0);
    let text_area = Rect::from_min_max(pos2(r.left() + w_prov + 1.0, r.top() + 1.0), r.max);
    let clip = p.with_clip_rect(r);
    // Main: stacked down from the top left.
    let mut at = text_area.min;
    for e in b.elements.iter().filter(|e| e.align == ApptViewAlignment::Main) {
        if at.y >= r.bottom() {
            break;
        }
        if e.desc == "ConfirmedColor" {
            confirmed_circle(&clip, b, pos2(at.x + 1.0, at.y));
            at.y += ROW;
            continue;
        }
        if !e.segments.is_empty() {
            let mut x = at.x;
            for (text, color) in &e.segments {
                let galley = clip.layout_no_wrap(text.clone(), font.clone(), rgb(*color));
                if x + galley.size().x > r.right() && x > at.x {
                    x = at.x;
                    at.y += ROW;
                }
                let w = galley.size().x;
                clip.galley(pos2(x, at.y), galley, rgb(*color));
                x += w + 3.0;
            }
            at.y += ROW;
            continue;
        }
        if e.text.is_empty() {
            continue;
        }
        let galley = clip.layout(e.text.replace("\r\n", "\n"), font.clone(), rgb(e.color), text_area.width() - 2.0);
        let lines = galley.rows.len().max(1) as f32;
        clip.galley(at, galley, rgb(e.color));
        at.y += lines * ROW;
    }
    // Upper right and lower right: boxed letters and short items.
    corner(&clip, day.stack_ur, b, r, ApptViewAlignment::UR, w_prov);
    corner(&clip, day.stack_lr, b, r, ApptViewAlignment::LR, w_prov);
    p.rect_stroke(r, radius, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
    if b.status == ApptStatus::Broken {
        p.line_segment([pos2(r.left() + w_prov, r.top() + 1.0), pos2(r.right() - 1.0, r.bottom() - 1.0)], Stroke::new(1.0, Color32::BLACK));
        p.line_segment([pos2(r.left() + w_prov, r.bottom() - 1.0), pos2(r.right() - 1.0, r.top() + 1.0)], Stroke::new(1.0, Color32::BLACK));
    }
    let _ = luminance;
}

fn confirmed_circle(p: &Painter, b: &Block, top_left: Pos2) {
    let d = ROW - 2.0;
    let c = top_left + vec2(d / 2.0, d / 2.0 + 1.0);
    p.circle(c, d / 2.0, b.confirmed_color.map_or(Color32::WHITE, rgb), Stroke::new(1.0, Color32::BLACK));
}

/// Elements in the upper or lower right corner, stacked down (or up) or across, as the view says.
fn corner(p: &Painter, stack: ApptViewStackBehavior, b: &Block, r: Rect, align: ApptViewAlignment, w_prov: f32) {
    let from_bottom = align == ApptViewAlignment::LR;
    let mut items: Vec<_> = b.elements.iter().filter(|e| e.align == align && e.desc != "ProcsColored").collect();
    if from_bottom {
        items.reverse();
    }
    let font = FontId::proportional(12.0);
    let mut x = r.right() - 1.0;
    let mut y = if from_bottom { r.bottom() - 1.0 - ROW } else { r.top() };
    for e in items {
        if e.text.is_empty() {
            continue;
        }
        if x - w_prov < r.left() || y < r.top() - 1.0 || y + ROW > r.bottom() + 1.0 {
            break;
        }
        let width = if e.desc == "ConfirmedColor" {
            confirmed_circle(p, b, pos2(x - ROW, y));
            ROW
        } else {
            let galley = p.layout_no_wrap(e.text.clone(), font.clone(), Color32::BLACK);
            let w = (galley.size().x + 4.0).max(5.0);
            let back = Rect::from_min_size(pos2(x - w, y + 1.0), vec2(w, ROW - 1.0));
            // These letters are drawn black on a box of their color; the others in their color on white.
            let filled = matches!(e.desc.as_str(), "MedOrPremed[+]" | "HasIns[I]" | "InsToSend[!]" | "RecallPastDue[R]" | "Prophy/PerioPastDue[P]");
            if filled {
                p.rect_filled(back, 0.0, rgb(e.color));
                p.text(back.left_center() + vec2(2.0, 0.0), Align2::LEFT_CENTER, &e.text, font.clone(), Color32::BLACK);
            } else {
                p.rect_filled(back, 0.0, Color32::WHITE);
                p.text(back.left_center() + vec2(2.0, 0.0), Align2::LEFT_CENTER, &e.text, font.clone(), rgb(e.color));
            }
            p.rect_stroke(back, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
            w
        };
        match stack {
            ApptViewStackBehavior::Horizontal => x -= width + if e.desc == "ConfirmedColor" { 3.0 } else { 0.0 },
            _ => y += if from_bottom { -ROW } else { ROW },
        }
    }
}

#[allow(dead_code)]
fn _unused(_: Shape) {}
