//! The book's week view (ControlApptPanel with IsWeeklyView): the week's days side by side, each split into the view's
//! operatories, with no provider bars and no horizontal scrolling. Appointments are drawn in their narrow operatory
//! column of their day (PlaceAppointments' weekly branch); dropping one rounds to the nearest day and operatory
//! (RoundToNearestDateAndOp).
use super::{book_menu, draw_appt, grid_lines, hour_text, y_of, Drag, Picked, PinDrag, DARK_GRAY, HEADER, LIGHT, ROW, TIMEBAR, TIME_WIDTH};
use cd_core::schedule::{Span, Week};
use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, ScrollArea, Sense, Stroke, StrokeKind};

/// Pens.Silver, the lines between a day's operatories.
const SILVER: Color32 = Color32::from_rgb(192, 192, 192);

/// The geometry of the week (ComputeColWidth's weekly branch): the main area split evenly into the days shown, and each
/// day evenly into the operatories.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WeekGeom {
    pub x_main: f32,
    pub width_day: f32,
    pub width_appt: f32,
    pub days: usize,
    pub ops: usize,
}

impl WeekGeom {
    pub fn new(x_main: f32, width_main: f32, days: usize, ops: usize) -> WeekGeom {
        let width_day = if days == 0 { 0.0 } else { width_main / days as f32 };
        let width_appt = if ops == 0 { 0.0 } else { width_day / ops as f32 };
        WeekGeom { x_main, width_day, width_appt, days, ops }
    }

    /// XPosToDay: the shown day under x (the first when outside).
    pub fn day_at(&self, x: f32) -> usize {
        if self.width_day <= 0.0 || x < self.x_main {
            return 0;
        }
        (((x - self.x_main) / self.width_day).floor() as usize).min(self.days.saturating_sub(1))
    }

    /// XPosToOpIdx's weekly branch: the operatory under x within its day.
    pub fn op_at(&self, x: f32) -> usize {
        if self.width_appt <= 0.0 {
            return 0;
        }
        let d = self.day_at(x) as f32;
        (((x - self.x_main - d * self.width_day) / self.width_appt).floor().max(0.0) as usize).min(self.ops.saturating_sub(1))
    }

    /// RoundToNearestDateAndOp's weekly branch: the left edge of what is dropped, rounded to the nearest operatory
    /// column across the whole week; the last column of the last day can't round over into the next week.
    pub fn nearest(&self, left: f32) -> (usize, usize) {
        if self.width_appt <= 0.0 || self.ops == 0 || self.days == 0 {
            return (0, 0);
        }
        let max = self.ops * self.days;
        let mut idx = ((left - self.x_main) / self.width_appt).round().max(0.0) as usize;
        if idx >= max {
            idx = max - 1;
        }
        let day = idx / self.ops;
        let op = (idx - day * self.ops).min(self.ops - 1);
        (day, op)
    }

    /// PlaceAppointments: one appointment's column (side by side with overlapping ones), whole pixels when alone.
    pub fn appt_x(&self, day: usize, op: usize, lane: usize, lanes: usize) -> (f32, f32) {
        let lanes = lanes.max(1) as f32;
        let x = self.width_day * day as f32 + self.width_appt * op as f32 + self.width_appt * lane as f32 / lanes;
        let x = if lanes == 1.0 { x.round() } else { x };
        (self.x_main + x, self.width_appt / lanes)
    }
}

/// "Wednesday-24": a day's header (ToString("dddd-d")).
pub(super) fn day_header(d: NaiveDate) -> String {
    d.format("%A-%-d").to_string()
}

/// Draws the week. Returns what was clicked, and where each appointment was drawn.
pub(super) fn draw_week(ui: &mut egui::Ui, week: &Week, selected: i64, scroll_to: Option<f32>, ortho_item: Option<&str>, block_menu: &Option<((i64, NaiveDateTime), cd_core::blockouts::BlockoutMenu)>) -> (Option<Picked>, Vec<(Rect, i64)>) {
    let mut picked = None;
    let mut drawn = vec![];
    let Some(first) = week.first() else {
        ui.label("No days of this week have providers scheduled or appointments booked.");
        return (None, drawn);
    };
    let width = ui.available_width().max(2.0 * TIME_WIDTH + 100.0);
    // Room on the right for the vertical scroll bar, as the panel leaves its width.
    let width_main = width - 2.0 * TIME_WIDTH - 16.0;
    let height = y_of(first, 24 * 60);
    // Headers: each day's name, centered over its operatories; clicking one opens that day.
    let (head, head_resp) = ui.allocate_exact_size(vec2(width, HEADER), Sense::click());
    let g_head = WeekGeom::new(head.left() + TIME_WIDTH, width_main, week.days.len(), first.columns.len());
    {
        let painter = ui.painter_at(head);
        let main_head = Rect::from_min_size(pos2(g_head.x_main, head.top()), vec2(width_main, HEADER));
        painter.rect_filled(main_head, 0.0, Color32::from_rgb(240, 240, 240));
        for (d, day) in week.days.iter().enumerate() {
            let left = g_head.x_main + g_head.width_day * d as f32;
            let r = Rect::from_min_size(pos2(left, head.top()), vec2(g_head.width_day, HEADER));
            painter.with_clip_rect(r).text(pos2(r.center().x, r.top() + 2.0), Align2::CENTER_TOP, day_header(day.date), FontId::proportional(13.0), Color32::BLACK);
            painter.vline(left, r.y_range(), Stroke::new(1.0, DARK_GRAY));
        }
        painter.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, DARK_GRAY));
    }
    if head_resp.clicked() {
        if let Some(p) = head_resp.interact_pointer_pos().filter(|p| p.x > g_head.x_main && p.x < g_head.x_main + width_main) {
            let d = g_head.day_at(p.x);
            if let Some(day) = week.days.get(d) {
                picked = Some(Picked::Header(day.date));
            }
        }
    }
    let mut area = ScrollArea::vertical().id_salt("week_hours").auto_shrink(false);
    if let Some(y) = scroll_to {
        area = area.vertical_scroll_offset(y);
    }
    area.show(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        let drag_id = egui::Id::unique("week_drag");
        let p = ui.painter_at(rect);
        let top = rect.top();
        let g = WeekGeom::new(rect.left() + TIME_WIDTH, width_main, week.days.len(), first.columns.len());
        let y = |minute: i64| top + y_of(first, minute);
        let span_rect = |left: f32, w: f32, s: Span| Rect::from_min_max(pos2(left, y(s.start)), pos2(left + w, y(s.end)));
        // Time bars, both sides.
        for left in [rect.left(), g.x_main + width_main] {
            let bar = Rect::from_min_size(pos2(left, top), vec2(TIME_WIDTH, height));
            p.rect_filled(bar, 0.0, TIMEBAR);
            let is_left = left == rect.left();
            for hour in 0..24u32 {
                let hy = y(hour as i64 * 60);
                p.hline(bar.x_range(), hy - 1.0, Stroke::new(1.0, LIGHT));
                p.hline(bar.x_range(), hy, Stroke::new(1.0, Color32::from_gray(110)));
                let (anchor, x) = if is_left { (Align2::RIGHT_TOP, bar.right() - 3.0) } else { (Align2::LEFT_TOP, bar.left() + 3.0) };
                p.text(pos2(x, hy + 1.0), anchor, hour_text(hour), FontId::proportional(12.5), Color32::from_gray(20));
                let marks: &[(&str, i64)] = match first.increment {
                    5 | 15 => &[(":15", 15), (":30", 30), (":45", 45)],
                    _ => &[(":10", 10), (":20", 20), (":30", 30), (":40", 40), (":50", 50)],
                };
                for (label, m) in marks {
                    p.text(pos2(x, y(hour as i64 * 60 + m) + 1.0), anchor, *label, FontId::proportional(10.5), Color32::from_gray(70));
                }
            }
        }
        // DrawMainBackground's weekly branch: closed; a holiday's whole day; each operatory's scheduled time open.
        let main = Rect::from_min_size(pos2(g.x_main, top), vec2(width_main, height));
        p.rect_filled(main, 0.0, super::rgb(first.colors.closed));
        for (d, day) in week.days.iter().enumerate() {
            let left_day = g.x_main + g.width_day * d as f32;
            if day.holiday {
                p.rect_filled(Rect::from_min_size(pos2(left_day, top), vec2(g.width_day, height)), 0.0, super::rgb(day.colors.holiday));
            }
            for (i, c) in day.columns.iter().enumerate() {
                for s in &c.open {
                    p.rect_filled(span_rect(left_day + g.width_appt * i as f32, g.width_appt, *s), 0.0, super::rgb(day.colors.open));
                }
            }
        }
        // DrawBlockouts' weekly branch: the whole operatory column of the day, less one.
        for (d, day) in week.days.iter().enumerate() {
            for b in &day.blockouts {
                let left = g.x_main + g.width_day * d as f32 + g.width_appt * b.column as f32;
                let r = span_rect(left, (g.width_appt - 1.0).max(1.0), b.span);
                p.rect_stroke(r.shrink(1.0), 0.0, Stroke::new(2.0, super::rgb(b.color)), StrokeKind::Inside);
                let galley = p.layout(b.text.replace("\r\n", "\n"), FontId::proportional(12.0), super::rgb(day.colors.blockout_text), (r.width() - 6.0).max(1.0));
                p.with_clip_rect(r).galley(r.min + vec2(3.0, 2.0), galley, Color32::BLACK);
            }
        }
        // DrawGridLinesMain's weekly branch: each day's line, then the operatory lines (silver, the first over the day's).
        grid_lines(&p, first, main, top);
        for d in 0..week.days.len() {
            let left_day = g.x_main + g.width_day * d as f32;
            p.vline(left_day, main.y_range(), Stroke::new(1.0, DARK_GRAY));
            for i in 0..g.ops {
                p.vline(left_day + g.width_appt * i as f32, main.y_range(), Stroke::new(1.0, SILVER));
            }
        }
        // Appointments.
        let mut hovered: Option<(&cd_core::schedule::Block, Rect)> = None;
        let mut blocks_drawn: Vec<(i64, Rect)> = vec![];
        for (d, day) in week.days.iter().enumerate() {
            for b in &day.blocks {
                let start = b.start.hour() as i64 * 60 + b.start.minute() as i64;
                let (x, w) = g.appt_x(d, b.column, b.lane, b.lanes);
                let r = Rect::from_min_max(pos2(x, y(start).round()), pos2(x + w, y(start + b.minutes)));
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
        }
        // The time now, across the week that holds today.
        let now = Local::now();
        if week.days.iter().any(|d| d.date == now.date_naive()) {
            let ny = y(now.hour() as i64 * 60 + now.minute() as i64);
            p.hline(main.x_range(), ny, Stroke::new(1.6, Color32::RED));
        }
        let date_at = |d: usize| week.days.get(d).map_or(week.start, |x| x.date);
        let to_minute = |py: f32| -> i64 { (((py - top) / ROW) * first.increment as f32 / first.rows_per_incr.max(1) as f32) as i64 };
        let round = |m: i64| -> i64 {
            let inc = first.increment.max(1);
            ((m as f64 / inc as f64).round() as i64) * inc
        };
        let at = |d: usize, minute: i64| date_at(d).and_time(NaiveTime::MIN) + TimeDelta::minutes(minute);
        let op_num = |d: usize, op: usize| week.days.get(d).and_then(|x| x.columns.get(op)).map(|c| c.op_num);
        // Dragging: an appointment to another day, operatory or time; or its bottom edge to resize it.
        if response.drag_started() {
            let origin = ui.input(|i| i.pointer.press_origin());
            if let Some((apt_num, r)) = origin.and_then(|o| blocks_drawn.iter().rev().find(|(_, r)| r.contains(o)).copied()) {
                let origin = origin.unwrap_or_default();
                let resize = origin.y > r.bottom() - 6.0;
                ui.data_mut(|d| d.insert_temp(drag_id, Drag { apt_num, grab: origin - r.min, rect: r, origin, resize }));
            }
        }
        let drag: Option<Drag> = ui.data(|d| d.get_temp(drag_id));
        if let (Some(gd), Some(pos)) = (drag, response.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos()))) {
            let ghost = if gd.resize { Rect::from_min_max(gd.rect.min, pos2(gd.rect.right(), pos.y.max(gd.rect.top() + 4.0))) } else { Rect::from_min_size(pos - gd.grab, gd.rect.size()) };
            if response.dragged() {
                p.rect_stroke(ghost, 2.0, Stroke::new(2.0, Color32::from_rgb(37, 99, 235)), StrokeKind::Outside);
            }
            if response.drag_stopped() {
                ui.data_mut(|d| d.remove::<Drag>(drag_id));
                let moved = (pos.x - gd.origin.x).abs() >= 7.0 || (pos.y - gd.origin.y).abs() >= 7.0;
                if moved && gd.resize {
                    let start = to_minute(gd.rect.top() + 0.5);
                    let bottom = round(to_minute(ghost.bottom()));
                    picked = Some(Picked::Resize(gd.apt_num, bottom - round(start)));
                } else if moved {
                    let (d, op) = g.nearest(ghost.left());
                    let minute = round(to_minute(ghost.top().max(top))).clamp(0, 24 * 60 - first.increment);
                    if let Some(op) = op_num(d, op) {
                        picked = Some(Picked::Move(gd.apt_num, op, at(d, minute)));
                    }
                }
            }
        }
        // A pinboard appointment dragged over the week: its outline, then the drop at the nearest day and operatory.
        if let (Some(pin), Some(pos)) = (response.dnd_hover_payload::<PinDrag>(), ui.input(|i| i.pointer.latest_pos())) {
            let rows = pin.minutes as f32 / first.increment.max(1) as f32 * first.rows_per_incr.max(1) as f32;
            p.rect_stroke(Rect::from_min_size(pos, vec2(g.width_appt.max(4.0), rows * ROW)), 2.0, Stroke::new(2.0, Color32::from_rgb(37, 99, 235)), StrokeKind::Outside);
        }
        if let (Some(pin), Some(pos)) = (response.dnd_release_payload::<PinDrag>(), ui.input(|i| i.pointer.latest_pos())) {
            let (d, op) = g.nearest(pos.x);
            let minute = round(to_minute(pos.y.max(top))).clamp(0, 24 * 60 - first.increment);
            if let Some(op) = op_num(d, op) {
                picked = Some(Picked::FromPin(pin.apt_num, op, at(d, minute)));
            }
        }
        let in_main = |x: f32| x > g.x_main && x < g.x_main + width_main;
        // The operatory and time under the pointer (e.DateT not rounded), on its day.
        let slot_at = |pp: egui::Pos2| -> Option<(i64, NaiveDateTime)> {
            if !in_main(pp.x) {
                return None;
            }
            let d = g.day_at(pp.x);
            let minute = (((pp.y - top) / ROW) * first.increment as f32 / first.rows_per_incr.max(1) as f32).floor() as i64;
            op_num(d, g.op_at(pp.x)).map(|op| (op, at(d, minute.clamp(0, 24 * 60 - 1))))
        };
        let menu_id = egui::Id::unique("book_menu_apt");
        let slot_id = egui::Id::unique("book_menu_slot");
        if response.secondary_clicked() {
            let apt = hovered.map(|(b, _)| (b.apt_num, b.pat_num));
            ui.data_mut(|d| d.insert_temp(menu_id, apt));
            let slot = response.interact_pointer_pos().and_then(slot_at);
            ui.data_mut(|d| d.insert_temp(slot_id, slot));
            if let Some((apt_num, pat_num)) = apt {
                picked = Some(Picked::Select(pat_num, apt_num));
            }
        }
        let menu_apt: Option<(i64, i64)> = ui.data(|d| d.get_temp(menu_id)).flatten();
        let menu_slot: Option<(i64, NaiveDateTime)> = ui.data(|d| d.get_temp(slot_id)).flatten();
        response.context_menu(|ui| {
            if let Some(pk) = book_menu(ui, menu_apt, menu_slot, block_menu, ortho_item) {
                picked = Some(pk);
            }
        });
        if picked.is_some() {
        } else if let Some((b, _)) = hovered {
            if response.double_clicked() {
                picked = Some(Picked::Open(b.pat_num, b.apt_num));
            } else if response.clicked() {
                picked = Some(Picked::Select(b.pat_num, b.apt_num));
            }
            let mut details = format!("{}\n{} {} - {}  {}\n{}", b.patient, b.start.format("%a %-m/%-d"), b.start.format("%-I:%M %p"), b.end().format("%-I:%M %p"), b.provider, b.procedures);
            if !b.confirmed.is_empty() {
                details += &format!("\n{}", b.confirmed);
            }
            if !b.note.trim().is_empty() {
                details += &format!("\n\n{}", b.note.trim());
            }
            response.on_hover_text(details + "\n\nClick to select the patient, double-click to edit the appointment.");
        } else if let Some(pp) = response.interact_pointer_pos().filter(|pp| in_main(pp.x)) {
            let d = g.day_at(pp.x);
            if response.double_clicked() {
                // A new appointment on the day clicked, at the time rounded down to the increment.
                let rows = ((pp.y - top) / ROW).floor() as i64;
                let minute = rows * first.increment / first.rows_per_incr.max(1);
                let minute = minute - minute % first.increment.max(1);
                if let Some(op) = op_num(d, g.op_at(pp.x)) {
                    picked = Some(Picked::Empty(op, at(d, minute)));
                }
            } else if response.clicked() {
                // OnMouseDown in week view: the day clicked becomes the selected date.
                picked = Some(Picked::Day(date_at(d)));
            }
        }
    });
    (picked, drawn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn week_geometry_follows_compute_col_width_and_rounding() {
        // 7 days, 2 operatories, 700 wide: days of 100, columns of 50.
        let g = WeekGeom::new(46.0, 700.0, 7, 2);
        assert_eq!((g.width_day, g.width_appt), (100.0, 50.0));
        assert_eq!(g.day_at(46.0 + 250.0), 2);
        assert_eq!(g.op_at(46.0 + 260.0), 1);
        // 895/50 = 17.9 rounds to 18, past the week's 14 columns: capped at the last day's last operatory.
        assert_eq!(g.nearest(46.0 + 895.0), (6, 1));
        // 430/50 = 8.6 rounds to 9: day 4, operatory 1.
        assert_eq!(g.nearest(46.0 + 430.0), (4, 1));
        assert_eq!(g.nearest(46.0 + 10.0), (0, 0));
        assert_eq!(g.appt_x(1, 1, 0, 1), (46.0 + 150.0, 50.0));
        assert_eq!(g.appt_x(1, 1, 1, 2), (46.0 + 175.0, 25.0));
        assert_eq!(day_header(NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()), "Wednesday-23");
    }

    /// The rectangles 24.3's PlaceAppointments gives in week view (scripts/oracle/ApptWeekRef.exe, main area 703 wide,
    /// 7 days, 2 operatories): two appointments sharing Tuesday's first operatory at 9:00, and three alone.
    #[test]
    fn week_rectangles_match_place_appointments() {
        let g = WeekGeom::new(0.0, 703.0, 7, 2);
        let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        // Week starting Sunday: Tue op0 lanes 0 and 1 of 2; Sat op1; Sun op1; Thu op0.
        assert!(close(g.appt_x(2, 0, 0, 2), (200.8571, 25.10714)));
        assert!(close(g.appt_x(2, 0, 1, 2), (225.9643, 25.10714)));
        assert!(close(g.appt_x(6, 1, 0, 1), (653.0, 50.21429)));
        assert!(close(g.appt_x(0, 1, 0, 1), (50.0, 50.21429)));
        assert!(close(g.appt_x(4, 0, 0, 1), (402.0, 50.21429)));
        // Week starting Monday: Tuesday is the second day, Sunday the last.
        assert!(close(g.appt_x(1, 0, 0, 2), (100.4286, 25.10714)));
        assert!(close(g.appt_x(1, 0, 1, 2), (125.5357, 25.10714)));
        assert!(close(g.appt_x(5, 1, 0, 1), (552.0, 50.21429)));
        assert!(close(g.appt_x(6, 1, 0, 1), (653.0, 50.21429)));
        assert!(close(g.appt_x(3, 0, 0, 1), (301.0, 50.21429)));
    }
}
