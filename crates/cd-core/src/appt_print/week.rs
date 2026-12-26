//! Printing the week view (ControlApptPanel.PrintPage with IsWeeklyView): always one page across, the days side by side
//! with their operatories, no provider bars, and the "Weekly Appointments" title with the week's first and last dates.
use super::{c, desaturate, draw_appt, draw_timebar, pages_for, weekday, Metrics, Pen, PrintOpts, BLACK, CONTROL, DARK_GRAY, FONT, FULL_COLOR, GRAYSCALE, LESS_COLOR, WHITE};
use crate::schedule::Week;
use crate::sheets_fill::measure;
use crate::sheets_print::{p, Doc, Op, Page};
use chrono::Timelike;

/// Pens.Silver.
const SILVER: [u8; 3] = [192, 192, 192];

/// The week's background, blockouts, grid and appointments (SetBitmapMain in week view), at (ox, oy).
fn draw_main_week(pen: &mut Pen, week: &Week, m: &Metrics, o: &PrintOpts, width_main: f32, ox: f32, oy: f32) {
    let Some(first) = week.first() else { return };
    let less = o.color == LESS_COLOR || o.color == GRAYSCALE;
    let gray = o.color == GRAYSCALE;
    let row_h = m.height_line;
    let ops = first.columns.len().max(1);
    let width_day = width_main / week.days.len().max(1) as f32;
    let width_appt = width_day / ops as f32;
    let y_of = |minute: i64| oy + minute as f32 / first.increment.max(1) as f32 * first.rows_per_incr as f32 * row_h;
    let height_main = row_h * m.rows_per_hr * 24.0;
    pen.fill(ox, oy, width_main, height_main, if less { WHITE } else { CONTROL });
    // DrawMainBackground: one rectangle closed, each holiday's day, each operatory's scheduled time open.
    let closed = c(first.colors.closed);
    if less {
        pen.hatch(ox, oy, width_main, height_main, if gray { desaturate(closed) } else { closed }, WHITE, 8.0, true);
    } else {
        pen.fill(ox, oy, width_main, height_main, closed);
    }
    for (d, day) in week.days.iter().enumerate() {
        let x_day = ox + d as f32 * width_day;
        if day.holiday {
            let holiday = c(day.colors.holiday);
            if less {
                // HatchStyle.DiagonalCross.
                let fore = if gray { desaturate(holiday) } else { holiday };
                pen.hatch(x_day, oy, width_day, height_main, fore, WHITE, 8.0, true);
                pen.hatch_lines(x_day, oy, width_day, height_main, fore, 8.0, false);
            } else {
                pen.fill(x_day, oy, width_day, height_main, holiday);
            }
        }
        for (i, cl) in day.columns.iter().enumerate() {
            for s in &cl.open {
                pen.fill(x_day + i as f32 * width_appt, y_of(s.start), width_appt, y_of(s.end) - y_of(s.start), if less { WHITE } else { c(day.colors.open) });
            }
        }
    }
    // DrawBlockouts' weekly branch (solid): the operatory column of the day, less one.
    for (d, day) in week.days.iter().enumerate() {
        for b in &day.blockouts {
            let x = ox + d as f32 * width_day + width_appt * b.column as f32;
            let (y0, y1) = (y_of(b.span.start), y_of(b.span.end));
            let w = width_appt - 1.0;
            let back = c(b.color);
            match o.color {
                LESS_COLOR => pen.hatch(x, y0, w, y1 - y0, back, WHITE, 8.0, false),
                GRAYSCALE => pen.hatch(x, y0, w, y1 - y0, desaturate(back), WHITE, 8.0, false),
                _ => pen.fill(x, y0, w, y1 - y0, back),
            }
            pen.line(x, y0 + 1.0, x + w - 1.0, y0 + 1.0, BLACK);
            let tc = if gray { desaturate(c(day.colors.blockout_text)) } else { c(day.colors.blockout_text) };
            let clip = pen.clip;
            if let Some(inner) = pen.inside(x, y0, w, y1 - y0) {
                pen.clip = [inner.0, inner.1, inner.2, inner.3];
                pen.text_box(&b.text, x, y0, w, y1 - y0, o.font_size as f32, row_h, tc);
                pen.clip = clip;
            }
        }
    }
    // DrawGridLinesMain's weekly branch: each day's line, then its operatory lines in silver (the first over the day's).
    for d in 0..week.days.len() {
        let x_day = ox + width_day * d as f32;
        pen.line(x_day, oy, x_day, oy + height_main, DARK_GRAY);
        for i in 0..ops {
            let x = x_day + width_appt * i as f32;
            pen.line(x, oy, x, oy + height_main, SILVER);
        }
    }
    let mut yy = 0.0;
    while yy < height_main {
        pen.line(ox, oy + yy, ox + width_main, oy + yy, super::LIGHT_GRAY);
        yy += row_h * first.rows_per_incr.max(1) as f32;
    }
    let mut yy = 0.0;
    while yy < height_main {
        pen.line(ox, oy + yy - 1.0, ox + width_main, oy + yy - 1.0, super::LIGHT_GRAY);
        pen.line(ox, oy + yy, ox + width_main, oy + yy, BLACK);
        yy += row_h * m.rows_per_hr;
    }
    // DrawRedTimeLineMain.
    let now = chrono::Local::now().time();
    let red = if gray { desaturate([255, 0, 0]) } else { [255, 0, 0] };
    let ny = oy + (now.num_seconds_from_midnight() as f32 / 3600.0) * row_h * m.rows_per_hr;
    pen.line(ox, ny, ox + width_main, ny, red);
    // DrawAppts: PlaceAppointments' weekly rectangles, whole pixels when alone.
    for (d, day) in week.days.iter().enumerate() {
        for b in &day.blocks {
            let start = b.start.hour() as i64 * 60 + b.start.minute() as i64;
            let lanes = b.lanes.max(1) as f32;
            let width = width_appt / lanes;
            let x = width_day * d as f32 + width_appt * b.column as f32 + width_appt * b.lane as f32 / lanes;
            let x = ox + if lanes == 1.0 { x.round() } else { x };
            let y0 = oy + ((start as f32 / first.increment.max(1) as f32) * row_h * first.rows_per_incr as f32).round();
            let h = b.minutes as f32 / first.increment.max(1) as f32 * row_h * first.rows_per_incr as f32;
            let clip = pen.clip;
            if let Some(inner) = pen.inside(x, y0, width + 1.0, h + 1.0) {
                pen.clip = [inner.0, inner.1, inner.2, inner.3];
                draw_appt(pen, day, o, b, x, y0, width, h, row_h);
                pen.clip = clip;
            }
        }
    }
}

/// The pages of the week's printout, as PrintPage draws them in week view.
pub fn layout_week(week: &Week, o: &PrintOpts) -> Doc {
    let mut doc = Doc { pages: vec![] };
    let Some(first) = week.first() else { return doc };
    let (m, parts) = pages_for(first, o, true);
    let width_main = m.margin_w - m.width_time * 2.0;
    let width_day = width_main / week.days.len().max(1) as f32;
    let total = parts.len();
    for (n, part) in parts.iter().enumerate() {
        let mut ops: Vec<Op> = vec![];
        let src_y = part.hour_begin * m.height_line * m.rows_per_hr;
        let src_h = (part.hour_end - part.hour_begin) * m.height_line * m.rows_per_hr;
        let top = m.margin_y + m.header_h;
        let dest_x = m.margin_x + m.width_time;
        let mut pen = Pen { ops: &mut ops, clip: [dest_x, top, width_main, src_h] };
        draw_main_week(&mut pen, week, &m, o, width_main, dest_x, top - src_y);
        // DrawOpsHeader's weekly branch: each day's name, centered, and a line to its left.
        pen.clip = [dest_x, m.margin_y, width_main, m.header_h];
        if o.color == FULL_COLOR {
            pen.fill(dest_x, m.margin_y, width_main, m.header_h, CONTROL);
        }
        for (d, day) in week.days.iter().enumerate() {
            let s = day.date.format("%A-%-d").to_string();
            let w = Pen::width(&s, 8.0, false) + 8.0 * 100.0 / 72.0 / 3.0;
            let x_day = dest_x + d as f32 * width_day;
            pen.text(&s, x_day + width_day / 2.0 - w / 2.0, m.margin_y + 2.0, 8.0, false, BLACK);
            pen.line(x_day, m.margin_y, x_day, m.margin_y + m.header_h, DARK_GRAY);
        }
        // Time bars.
        pen.clip = [m.margin_x, top, m.width_time, src_h];
        draw_timebar(&mut pen, first, &m, o, m.margin_x, top - src_y, true);
        let rx = dest_x + width_main;
        pen.clip = [rx, top, m.width_time, src_h];
        draw_timebar(&mut pen, first, &m, o, rx, top - src_y, false);
        // DrawPrintingHeaderFooter.
        pen.clip = [0.0, 0.0, m.page_w, m.page_h];
        let mw_ = |s: &str, size: f32, bold: bool| measure::gdi_advances(s, "Arial", size, bold).iter().sum::<f32>() / 0.72 + size * 100.0 / 72.0 / 3.0;
        let title = "Weekly Appointments";
        pen.text_in("Arial", title, m.page_w / 2.0 - mw_(title, 12.0, true) / 2.0, 25.0, 12.0, true, BLACK);
        let date = format!("{} {} - {} {}", weekday(week.start), crate::format::short_date_raw(week.start), weekday(week.end), crate::format::short_date_raw(week.end));
        pen.text_in("Arial", &date, m.page_w / 2.0 - mw_(&date, 8.0, false) / 2.0, 45.0, 8.0, false, BLACK);
        let page = format!("{} / {}", n + 1, total);
        pen.text_in("Arial", &page, m.page_w / 2.0 - mw_(&page, 8.0, false) / 2.0, m.page_h - 35.0, 8.0, false, BLACK);
        doc.pages.push(Page { width: p(m.page_w), height: p(m.page_h), ops });
    }
    let _ = FONT;
    doc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::{Column, Day};
    use chrono::NaiveDate;

    #[test]
    fn week_prints_one_page_across_with_the_week_title() {
        let start = NaiveDate::from_ymd_opt(2033, 3, 6).unwrap();
        let mut days = vec![];
        for i in 0..7 {
            let mut day = Day { date: start + chrono::TimeDelta::days(i), increment: 10, rows_per_incr: 1, ..Default::default() };
            for k in 0..12 {
                day.columns.push(Column { op_num: k, name: format!("Op{k}"), abbrev: String::new(), header_color: None, open: vec![], strips: vec![] });
            }
            days.push(day);
        }
        let week = Week { start, end: start + chrono::TimeDelta::days(6), days };
        let o = PrintOpts { start_hour: 0, stop_hour: 23, font_size: 8, cols: 10, landscape: true, color: 0 };
        let (_, parts) = pages_for(week.first().unwrap(), &o, true);
        // The day view would be 2 across; the week is one across, 23 hours / 9 = 3 down.
        assert_eq!(parts.len(), 3);
        assert_eq!((parts[0].col_start, parts[0].col_stop), (0, 12));
        let doc = layout_week(&week, &o);
        assert_eq!(doc.pages.len(), 3);
        let texts: Vec<String> = doc.pages[0]
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Text(t) => Some(t.text.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "Weekly Appointments"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "Sunday 3/6/2033 - Saturday 3/12/2033"));
        assert!(texts.iter().any(|t| t == "Wednesday-9"));
        assert!(texts.iter().any(|t| t == "1 / 3"));
    }
}
