//! The time card's Print (FormTimeCard.pd_PrintPage): the employee and pay period note as a title, the grid's
//! columns with a gray header, the rows (red cells kept red) on as many pages as they need, and the totals under
//! the rows on every page. Drawn as 24.3 draws it on a Letter page at 100 dpi, no margins.
use crate::sheets_fill::measure;
use crate::sheets_print::{draw_text, Align, Doc, Mode, Op, Page};
use crate::time_card::TimeCardView;

const FONT: &str = "Microsoft Sans Serif";
const BLACK: [u8; 3] = [0, 0, 0];
const GRAY: [u8; 3] = [128, 128, 128];
const LIGHT_GRAY: [u8; 3] = [211, 211, 211];
const RED: [u8; 3] = [255, 0, 0];
const PAGE_W: f32 = 850.0;
const PAGE_H: f32 = 1100.0;

fn pt(px: f32) -> f32 {
    crate::sheets_print::p(px)
}

/// The pages of a time card as 24.3 prints it (Mode::Print: GDI+ on the printer). `clinics`: the extra Clinic column
/// 24.3 prints when clinics are on.
pub fn time_card_print_doc(v: &TimeCardView, clinics: bool) -> Doc {
    let mut col_w: Vec<f32> = vec![70.0, 45.0, 60.0, 60.0, 45.0, 45.0, 45.0, 45.0, 45.0, 45.0, 45.0, 45.0, 50.0, 130.0];
    let mut caps: Vec<String> = ["Date", "Day", if v.breaks { "Out" } else { "In" }, if v.breaks { "In" } else { "Out" }, "Total", "Adjust", "Rate 2", "Rate 3", "PTO", "OT", "PL", "Day", "Week", "Note"]
        .iter()
        .map(|x| x.to_string())
        .collect();
    if clinics {
        col_w[13] = 50.0;
        col_w.push(80.0);
        caps[13] = "Clinic".into();
        caps.push("Note".into());
    }
    let mut col_pos = vec![45.0f32];
    for w in &col_w {
        col_pos.push(col_pos.last().unwrap() + w);
    }
    let left = col_pos[0];
    let right = *col_pos.last().unwrap();
    let x_pos = 55.0f32;
    let row_h = measure::line_height(FONT, 8.0, false) * 100.0 / 96.0;
    let mut pages = vec![];
    let mut printed = 0usize;
    loop {
        let mut ops: Vec<Op> = vec![];
        let mut y = 75.0f32;
        // Title: the name and the note, at most three lines.
        let title = format!("{} {}\r\nNote: {}", v.employee.f_name, v.employee.l_name, v.note.note);
        let three = measure::height("1\r\n2\r\n3", FONT, 11.0, true, 0) as f32;
        let width = PAGE_W - x_pos * 2.0;
        let note_h = measure::height(&title, FONT, 11.0, true, width as i32) as f32;
        let rect_h = note_h.min(three);
        draw_text(&mut ops, Mode::Print, &title, FONT, 11.0, true, BLACK, (x_pos, y, width, rect_h), Align::Left);
        y += rect_h + 5.0;
        // Column headers.
        ops.push(Op::Fill { x: pt(left), y: pt(y), w: pt(right - left), h: pt(18.0), color: LIGHT_GRAY, outline: None });
        ops.push(Op::Rect { x: pt(left), y: pt(y), w: pt(right - left), h: pt(18.0), width: pt(1.0), color: BLACK });
        for p in col_pos.iter().skip(1) {
            ops.push(Op::Line { x1: pt(*p), y1: pt(y), x2: pt(*p), y2: pt(y + 18.0), width: pt(1.0), color: BLACK });
        }
        for (i, c) in caps.iter().enumerate() {
            draw_text(&mut ops, Mode::Print, c, FONT, 8.0, true, BLACK, (col_pos[i] + 2.0, y + 1.0, col_w[i] + 50.0, 20.0), Align::Left);
        }
        y += 18.0;
        while y < PAGE_H - 75.0 - 50.0 - 32.0 - 16.0 && printed < v.rows.len() {
            let r = &v.rows[printed];
            for i in 0..col_w.len() {
                let text = r.cells.get(i).map(String::as_str).unwrap_or("");
                let color = if r.red.contains(&i) { RED } else { BLACK };
                draw_text(&mut ops, Mode::Print, text, FONT, 8.0, false, color, (col_pos[i] + 2.0, y, col_pos[i + 1] - col_pos[i] - 5.0, row_h), Align::Left);
            }
            for p in &col_pos {
                ops.push(Op::Line { x1: pt(*p), y1: pt(y + 16.0), x2: pt(*p), y2: pt(y), width: pt(1.0), color: GRAY });
            }
            printed += 1;
            y += 16.0;
            ops.push(Op::Line { x1: pt(left), y1: pt(y), x2: pt(right), y2: pt(y), width: pt(1.0), color: GRAY });
        }
        // The totals, on every page.
        y += 10.0;
        let tot = |i: usize| v.totals.get(i).cloned().unwrap_or_default();
        for (i, label) in ["Regular Time", "Overtime", "Rate 2 Time", "Rate 3 Time", "PTO Time", "Protected Leave"].iter().enumerate() {
            let (a, b) = tot(i);
            draw_text(&mut ops, Mode::Print, &format!("{label}: {a} ({b})"), FONT, 8.0, true, BLACK, (x_pos, y, PAGE_W, 20.0), Align::Left);
            y += 16.0;
        }
        pages.push(Page { width: pt(PAGE_W), height: pt(PAGE_H), ops });
        if printed >= v.rows.len() {
            break;
        }
    }
    Doc { pages }
}

/// The print job's title, which is also its Printing log entry ("Time card for Last,First printed").
pub fn time_card_print_title(v: &TimeCardView) -> String {
    format!("Time card for {},{} printed", v.employee.l_name, v.employee.f_name)
}

impl crate::Session {
    /// The time card Manage window's Print All and Print Selected (PrintTimeCard): one page per employee, in the
    /// grid's order, each the employee's time card for the pay period cut to its first page.
    pub fn time_cards_print_doc(&mut self, employees: &[i64], period: usize) -> crate::Result<Doc> {
        let clinics = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let mut doc = Doc { pages: vec![] };
        for &e in employees {
            let v = self.time_card_open_at(e, period)?;
            if let Some(first) = time_card_print_doc(&v, clinics).pages.into_iter().next() {
                doc.pages.push(first);
            }
        }
        Ok(doc)
    }
}
