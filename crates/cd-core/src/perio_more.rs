//! The perio chart's extras from 24.3's FormPerio: Print (pd2_PrintPage: the title block, the grid as ContrPerio's
//! DrawChart draws it, the F/L letters, the indexes and the counts), Save to Images (butSaveImage_Click: the title
//! block centred over the grid as the screen draws it, a 750 by 1000 picture saved as a photo in the tooth chart image
//! category), the four flag colors (the MiscColors definitions) and Setup (FormPerioSetup's default probing depths).
use crate::perio::{self, Chart, PerioView, CAL, FURC, GING, MGJ, MOB, PROB};
use crate::security_log;
use crate::sheets_fill::measure;
use crate::sheets_print::{Doc, Op, Page, Rgb, TextRun};
use crate::{fail, Result, Session};
use cd_model::*;
use std::sync::Arc;

const W_LEFT: f32 = 72.0;
const W_TOOTH: f32 = 33.0;
const H_PROB: f32 = 15.0;
const H_SHORT: f32 = 12.0;
const H_TOOTH: f32 = 16.0;
const GRID_FONT: &str = "Microsoft Sans Serif";
const GRID_SIZE: f32 = 8.25;
const BACK_SHORT: Rgb = [225, 225, 225];
const CONTROL: Rgb = [240, 240, 240];
const SILVER: Rgb = [192, 192, 192];
const BLACK: Rgb = [0, 0, 0];
const GRAY: Rgb = [128, 128, 128];
const RED: Rgb = [255, 0, 0];
const OLD_RED: Rgb = [200, 80, 80];

/// The four flag colors in 24.3's order on screen: bleeding, suppuration, plaque, calculus.
pub type FlagColors = [Rgb; 4];

/// What the printout's header shows.
#[derive(Clone, Debug, Default)]
pub struct Heading {
    pub clinic: String,
    pub patient: String,
    pub date: String,
}

/// The grid's rows and columns (FillPosArrays): the top of each row, the left of each column, the width and height
/// showing.
pub fn positions() -> (Vec<f32>, Vec<f32>, f32, f32) {
    let mut rows = vec![0f32; perio::ROWS];
    let mut y = 0.0;
    let h = |row: usize| if Chart::row_seq(row as i32) == Some(PROB) { H_PROB + 1.0 } else { H_SHORT + 1.0 };
    for (r, top) in rows.iter_mut().enumerate().take(11) {
        *top = y;
        y += h(r);
    }
    rows[perio::ROW_TEETH_MAX] = y;
    y += H_TOOTH + 1.0;
    for (r, top) in rows.iter_mut().enumerate().take(21).skip(12) {
        *top = y;
        y += h(r);
    }
    y += 1.0;
    for (r, top) in rows.iter_mut().enumerate().take(31).skip(21) {
        *top = y;
        y += h(r);
    }
    rows[perio::ROW_TEETH_MAND] = y;
    y += H_TOOTH + 1.0;
    for (r, top) in rows.iter_mut().enumerate().take(43).skip(32) {
        *top = y;
        y += h(r);
    }
    let mut cols = vec![0f32; perio::COLS];
    let mut x = 1.0 + W_LEFT + 1.0;
    for i in 0..16 {
        cols[i * 3 + 1] = x;
        cols[i * 3 + 2] = x + W_TOOTH / 3.0;
        cols[i * 3 + 3] = x + W_TOOTH * 2.0 / 3.0;
        x += W_TOOTH;
    }
    (rows, cols, x - 1.0, y)
}

/// Drawing in 24.3's units (hundredths of an inch on paper, pixels on screen) into ops in points.
struct Pen {
    ops: Vec<Op>,
    /// Points per unit.
    k: f32,
    /// Units per inch.
    dpi: f32,
    ox: f32,
    oy: f32,
    /// Half a unit added to lines on screen, where GDI's one-pixel lines fill the pixel below and right of the point.
    line_off: f32,
}

impl Pen {
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let k = self.k;
        self.ops.push(Op::Fill { x: (self.ox + x) * k, y: (self.oy + y) * k, w: w * k, h: h * k, color, outline: None });
    }
    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Rgb) {
        let (k, o) = (self.k, if width == 1.0 { self.line_off } else { 0.0 });
        let (dx, dy) = if y1 == y2 { (0.0, o) } else if x1 == x2 { (o, 0.0) } else { (0.0, 0.0) };
        self.ops.push(Op::Line { x1: (self.ox + x1 + dx) * k, y1: (self.oy + y1 + dy) * k, x2: (self.ox + x2 + dx) * k, y2: (self.oy + y2 + dy) * k, width: width * k, color });
    }
    /// The padding GDI+ puts before a string: a sixth of the em.
    fn pad(&self, size: f32) -> f32 {
        size * self.dpi / 72.0 / 6.0
    }
    /// The string's width as GDI+ draws it, without the padding, in units.
    fn adv(&self, s: &str, font: &str, size: f32, bold: bool) -> f32 {
        measure::gdi_advances(s, font, size, bold).iter().sum::<f32>() / self.k
    }
    /// DrawString at a point: the text's box at (x, y).
    fn text(&mut self, s: &str, font: &str, size: f32, bold: bool, x: f32, y: f32, color: Rgb) {
        if s.is_empty() {
            return;
        }
        let pad = self.pad(size);
        let k = self.k;
        self.ops.push(Op::Text(TextRun {
            x: (self.ox + x + pad) * k,
            y: (self.oy + y) * k + measure::ascent(font, bold) * size,
            size,
            font: font.into(),
            bold,
            color,
            text: s.into(),
            clip: None,
            advances: Some(measure::gdi_advances(s, font, size, bold)),
        }));
    }
    /// DrawString centred in a box `w` wide.
    fn text_center(&mut self, s: &str, font: &str, size: f32, bold: bool, x: f32, w: f32, y: f32) {
        let a = self.adv(s, font, size, bold);
        let pad = self.pad(size);
        self.text(s, font, size, bold, x + (w - (a + 2.0 * pad)) / 2.0, y, BLACK);
    }
    /// FillEllipse: a round dot as a small picture.
    fn dot(&mut self, x: f32, y: f32, d: f32, color: Rgb) {
        let n = 32u32;
        let mut img = image::RgbaImage::new(n, n);
        let r = n as f32 / 2.0;
        for (px, py, p) in img.enumerate_pixels_mut() {
            let (cx, cy) = (px as f32 + 0.5 - r, py as f32 + 0.5 - r);
            let dist = (cx * cx + cy * cy).sqrt();
            let a = (r - dist + 0.5).clamp(0.0, 1.0);
            *p = image::Rgba([color[0], color[1], color[2], (a * 255.0) as u8]);
        }
        let k = self.k;
        self.ops.push(Op::Image { x: (self.ox + x) * k, y: (self.oy + y) * k, w: d * k, h: d * k, image: Arc::new(img) });
    }
}

/// The grid's table row for a section's row (GetTableRow(section, sectionRow)).
fn table_row(section: i32, srow: i32) -> usize {
    (match section {
        0 => 11 - srow - 1,
        1 => 12 + srow,
        2 => 31 - srow - 1,
        _ => 32 + srow,
    }) as usize
}

/// ContrPerio.DrawChart at the pen's origin: the control (`client` units) cleared, the background, skipped teeth,
/// grid lines and text.
fn draw_chart(pen: &mut Pen, c: &Chart, colors: &FlagColors, client: (f32, f32)) {
    let (rows, cols, width, height) = positions();
    let row_at = |i: usize| if i < rows.len() { rows[i] } else { height };
    // DrawBackground.
    pen.fill(0.0, 0.0, client.0, client.1, CONTROL);
    pen.fill(0.0, 0.0, width, height, [255, 255, 255]);
    let len = [11.0f32, 9.0, 10.0, 11.0];
    let probing = 6.0f32;
    let mut y1 = 1.0 + probing * (H_PROB + 1.0);
    let mut y2 = y1 + (len[0] - probing) * (H_SHORT + 1.0) - 1.0;
    pen.fill(0.0, y1, width, y2 - y1, BACK_SHORT);
    y1 = y2 + 1.0 + H_TOOTH + 1.0;
    y2 = y1 + (len[1] - probing) * (H_SHORT + 1.0) - 1.0;
    pen.fill(0.0, y1, width, y2 - y1, BACK_SHORT);
    y1 = y2 + 1.0 + probing * (H_PROB + 1.0) + 1.0 + probing * (H_PROB + 1.0);
    y2 = y1 + (len[2] - probing) * (H_SHORT + 1.0) - 1.0;
    pen.fill(0.0, y1, width, y2 - y1, BACK_SHORT);
    y1 = y2 + 1.0 + H_TOOTH + 1.0;
    y2 = y1 + (len[3] - probing) * (H_SHORT + 1.0) - 1.0;
    pen.fill(0.0, y1, width, y2 - y1, BACK_SHORT);
    // DrawSkippedTeeth.
    for t in &c.skipped {
        let (x, y, h) = if *t < 17 {
            let y = 1.0;
            (1.0 + W_LEFT + 1.0 + (*t as f32 - 1.0) * W_TOOTH, y, rows[table_row(1, 8)] - y + H_PROB)
        } else {
            let y = rows[table_row(2, 9)];
            (1.0 + W_LEFT + 1.0 + (33.0 - *t as f32 - 1.0) * W_TOOTH, y, rows[table_row(3, 10)] - y + H_PROB)
        };
        let (l, tp, r, b) = (x.trunc(), y.trunc(), (x + W_TOOTH).trunc(), (y + h).trunc());
        pen.fill(l, tp, r - l, b - tp, BACK_SHORT);
    }
    // DrawGridlines.
    for r in &rows {
        pen.line(0.0, r.trunc(), width, r.trunc(), 1.0, SILVER);
    }
    pen.line(0.0, 0.0, 0.0, height, 1.0, BLACK);
    let mut i = 1;
    while i < cols.len() {
        pen.line(cols[i], 0.0, cols[i], height, 1.0, if i == 1 || i == 25 { BLACK } else { SILVER });
        i += 3;
    }
    pen.line(width, 0.0, width, height, 1.0, BLACK);
    pen.line(0.0, 0.0, width, 0.0, 1.0, BLACK);
    for idx in [table_row(0, 4), table_row(0, 0) + 1, table_row(1, 0), table_row(1, 2) + 1] {
        let y = row_at(idx).trunc();
        pen.line(0.0, y, width, y, 1.0, BLACK);
    }
    let y = row_at(12 + 9).trunc();
    pen.line(0.0, y, width, y, 2.0, BLACK);
    for idx in [table_row(2, 3), table_row(2, 0) + 1, table_row(3, 0), table_row(3, 4) + 1] {
        let y = row_at(idx).trunc();
        pen.line(0.0, y, width, y, 1.0, BLACK);
    }
    pen.line(0.0, height, width, height, 1.0, BLACK);
    // DrawText: each row's cells.
    for row in 0..perio::ROWS {
        let top = rows[row];
        let seq = Chart::row_seq(row as i32);
        let h = match seq {
            None => H_TOOTH,
            Some(PROB) => H_PROB,
            _ => H_SHORT + 1.0,
        };
        // The first column: dates and row labels, right-aligned.
        let label = &c.cells[0][row].text;
        if !label.is_empty() {
            let w = pen.adv(label, GRID_FONT, GRID_SIZE, false) + 2.0 * pen.pad(GRID_SIZE);
            let mut y = top - 1.0;
            if seq == Some(PROB) {
                y += 3.0;
            }
            pen.text(label, GRID_FONT, GRID_SIZE, false, W_LEFT + 1.0 - w - 1.0, y, BLACK);
        }
        if seq.is_none() {
            for col in 1..perio::COLS {
                let t = &c.cells[col][row].text;
                if t.is_empty() {
                    continue;
                }
                let x = cols[col] - (W_TOOTH / 3.0 - 1.0);
                let w = W_TOOTH - 3.0;
                let a = pen.adv(t, GRID_FONT, GRID_SIZE, true);
                let pad = pen.pad(GRID_SIZE);
                pen.text(t, GRID_FONT, GRID_SIZE, true, x + (w - (a + 2.0 * pad)) / 2.0, top + 2.0, BLACK);
            }
            continue;
        }
        let _ = h;
        for col in 1..perio::COLS {
            let (mut x, mut y) = (cols[col], top);
            if seq == Some(PROB) {
                let b = c.cells[col][row].bleeding;
                for (n, (flag, color)) in [(perio::PLAQUE, colors[2]), (perio::CALC, colors[3]), (perio::BLOOD, colors[0]), (perio::SUPP, colors[1])].iter().enumerate() {
                    if b & flag > 0 {
                        pen.fill(x + 2.5 * n as f32, y, 2.5, 3.5, *color);
                    }
                }
                y += 4.0;
            }
            let Some((text, red, old)) = c.display(col as i32, row as i32) else { continue };
            let mut color = if old || !c.allow_edit { GRAY } else { BLACK };
            let (mut font, mut size, mut bold) = (GRID_FONT, GRID_SIZE, false);
            if red {
                color = if old || !c.allow_edit { OLD_RED } else { RED };
                bold = true;
            }
            let v: i32 = text.replace('+', "-").parse().unwrap_or(0);
            if v > 9 {
                font = "SmallFont";
                size = 7.0;
                bold = false;
                x -= 2.0;
                y += 1.0;
            }
            if v < 0 {
                font = "SmallFont";
                size = 7.0;
                bold = false;
                x -= 3.0;
                y += 1.0;
            }
            pen.text(&text, font, size, bold, x, y, color);
        }
    }
}

/// The counts' teeth as 24.3 lists them (ConvertListToString).
fn teeth_list(v: &[String]) -> String {
    if v.is_empty() {
        "none".into()
    } else {
        v.join(",")
    }
}

/// The printout (pd2_PrintPage) on a letter page, in points.
pub fn print_doc(c: &Chart, colors: &FlagColors, h: &Heading) -> Doc {
    let mut pen = Pen { ops: vec![], k: 0.72, dpi: 100.0, ox: 100.0, oy: 67.0 + 25.0 + 20.0 + 20.0 + 20.0 + 6.0, line_off: 0.5 };
    draw_chart(&mut pen, c, colors, (602.0, 642.0));
    for (s, y) in [("F", 92.0), ("L", 212.0), ("L", 416.0), ("F", 552.0)] {
        pen.text(s, "Arial", 15.0, false, -26.0, y, BLACK);
    }
    pen.ox = 0.0;
    pen.oy = 0.0;
    let (x, mut y) = (100.0, 67.0);
    pen.text_center("Periodontal Charting", "Arial", 15.0, false, x, 650.0, y);
    y += 25.0;
    pen.text_center(&h.clinic, "Arial", 11.0, false, x, 650.0, y);
    y += 20.0;
    pen.text_center(&h.patient, "Arial", 11.0, false, x, 650.0, y);
    y += 20.0;
    pen.text_center(&h.date, "Arial", 11.0, false, x, 650.0, y);
    y += 20.0;
    y += 688.0;
    for (i, (label, flag)) in [("Plaque Index:", perio::PLAQUE), ("Calculus Index:", perio::CALC), ("Bleeding Index:", perio::BLOOD), ("Suppuration Index:", perio::SUPP)].iter().enumerate() {
        let color = [colors[2], colors[3], colors[0], colors[1]][i];
        pen.dot(x, y + 3.0, 8.0, color);
        pen.text(&format!("{label} {} %", c.compute_index(*flag)), "Arial", 9.0, false, x + 12.0, y, BLACK);
        y += 20.0;
    }
    let r = &c.red;
    for (label, val, seq) in [
        ("Teeth with Probing greater than or equal to", format!("{} mm: ", r.prob), PROB),
        ("Teeth with MGJ less than or equal to", format!("{} mm: ", r.mgj), MGJ),
        ("Teeth with Gingival Margin greater than or equal to", format!("{} mm: ", r.ging), GING),
        ("Teeth with CAL greater than or equal to", format!("{} mm: ", r.cal), CAL),
        ("Teeth with Furcations greater than or equal to class", format!("{}: ", r.furc), FURC),
        ("Teeth with Mobility greater than or equal to", format!("{}: ", r.mob), MOB),
    ] {
        pen.text(&format!("{label} {val}{}", teeth_list(&c.count_teeth(seq))), "Arial", 9.0, false, x, y, BLACK);
        y += 20.0;
    }
    Doc { pages: vec![Page { width: 612.0, height: 792.0, ops: pen.ops }] }
}

/// Save to Images' picture (butSaveImage_Click): 750 by 1000 pixels, the heading centred from y 50, the grid as the
/// screen draws it below, no cell highlighted.
pub fn image_page(c: &Chart, colors: &FlagColors, h: &Heading) -> (Page, u32, u32) {
    let (w, hgt) = (750.0f32, 1000.0f32);
    let mut pen = Pen { ops: vec![], k: 0.75, dpi: 96.0, ox: 0.0, oy: 0.0, line_off: 0.5 };
    let mut y = 50.0f32;
    for (s, size) in [("Periodontal Charting", 15.0), (h.clinic.as_str(), 11.0), (h.patient.as_str(), 11.0), (h.date.as_str(), 11.0)] {
        let sw = pen.adv(s, "Arial", size, false) + 2.0 * pen.pad(size);
        pen.text(s, "Arial", size, false, w / 2.0 - sw / 2.0, y, BLACK);
        y += measure::height_f(s, "Arial", size, false, 100_000);
    }
    let (_, _, gw, gh) = positions();
    let (bw, bh) = (gw + 2.0, gh + 2.0);
    pen.ox = ((w - bw) / 2.0).trunc();
    pen.oy = y.trunc();
    let mut grid = Pen { ops: vec![], k: 0.75, dpi: 96.0, ox: pen.ox, oy: pen.oy, line_off: 0.5 };
    let mut chart = c.clone();
    chart.sel.clear();
    draw_chart(&mut grid, &chart, colors, (bw, bh));
    // DrawToBitmap clips the control to the bitmap's size.
    let clip = [pen.ox * 0.75, pen.oy * 0.75, bw * 0.75, bh * 0.75];
    for op in grid.ops.iter_mut() {
        if let Op::Text(t) = op {
            t.clip = Some(clip);
        }
    }
    let mut ops = pen.ops;
    ops.push(Op::Fill { x: clip[0], y: clip[1], w: clip[2], h: clip[3], color: CONTROL, outline: None });
    ops.extend(grid.ops.into_iter().filter(|op| match op {
        Op::Fill { x, y, w, h, .. } => *x < clip[0] + clip[2] && *y < clip[1] + clip[3] && *w > 0.0 && *h > 0.0,
        _ => true,
    }).map(|op| match op {
        Op::Fill { x, y, w, h, color, outline } => {
            let (x2, y2) = ((x + w).min(clip[0] + clip[2]), (y + h).min(clip[1] + clip[3]));
            Op::Fill { x, y, w: x2 - x, h: y2 - y, color, outline }
        }
        o => o,
    }));
    (Page { width: w * 0.75, height: hgt * 0.75, ops }, w as u32, hgt as u32)
}

/// The setup window's four rows (FormPerioSetup.FillTextBoxes): facial 1-16, lingual 1-16, lingual 32-17, facial 32-17.
pub fn setup_rows(raw: &str) -> [String; 4] {
    if raw.chars().count() != 192 {
        return Default::default();
    }
    let commas = |s: &str| {
        let mut out = String::new();
        for (i, ch) in s.chars().enumerate() {
            out.push(ch);
            if (i + 1) % 3 == 0 && i != 47 {
                out.push(',');
            }
        }
        out
    };
    let c: Vec<char> = raw.chars().collect();
    let part = |a: usize, b: usize| commas(&c[a..b].iter().collect::<String>());
    [part(0, 48), part(48, 96), part(96, 144), part(144, 192)]
}

/// FormPerioSetup.IsValid, then the value saved (the rows' digits in the order F1, L1, L32, F32).
pub fn setup_value(f1: &str, l1: &str, l32: &str, f32_: &str) -> Result<String> {
    let rows = [f1, l1, l32, f32_];
    if rows.iter().all(|r| r.is_empty()) {
        return Ok(String::new());
    }
    if !rows.iter().all(|r| r.chars().count() == 63) {
        return fail("Invalid entry. Please fill out all 4 rows and enter 3 values for each tooth.");
    }
    let cs: Vec<Vec<char>> = [f1, f32_, l1, l32].iter().map(|r| r.chars().collect()).collect();
    for i in 0..63 {
        if (i + 1) % 4 == 0 {
            if cs.iter().any(|r| r[i] != ',') {
                return fail("Invalid entry. Please make sure there is a comma every 3 values.");
            }
            continue;
        }
        if cs.iter().any(|r| !r[i].is_ascii_digit()) {
            return fail("Invalid entry. Please ensure all non-comma values are numeric [0-9].");
        }
    }
    Ok(rows.iter().map(|r| r.replace(',', "")).collect())
}

impl Session {
    /// The flag colors (Defs.GetDefsForCategory(MiscColors, isShort): PerioBleeding 1, PerioSuppuration 2,
    /// PerioPlaque 4, PerioCalculus 5).
    pub fn perio_flag_colors(&mut self) -> Result<FlagColors> {
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::MiscColors.0,))?;
        let col = |i: usize, d: Rgb| defs.get(i).map(|x| argb(x.item_color)).unwrap_or(d);
        Ok([col(1, [240, 20, 20]), col(2, [255, 160, 0]), col(4, [240, 20, 20]), col(5, [255, 160, 0])])
    }

    /// A flag color button (butColorBleed_Click and the others): DefEdit, then the definition's color saved through
    /// DefL.Update with its log entry. `which` is 0 bleeding, 1 suppuration, 2 plaque, 3 calculus.
    pub fn perio_flag_color_set(&mut self, v: &mut PerioView, which: usize, color: Rgb) -> Result<()> {
        self.require(EnumPermType::DefEdit)?;
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::MiscColors.0,))?;
        let idx = [1usize, 2, 4, 5][which.min(3)];
        let Some(old) = defs.get(idx).cloned() else { return fail("The color definition is missing.") };
        let mut d = old.clone();
        d.item_color = (0xFFu32 << 24 | (color[0] as u32) << 16 | (color[1] as u32) << 8 | color[2] as u32) as i32;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::DefEdit, 0, &format!("Definition edited: {} with category: Misc Colors", d.item_name), 0)?;
        self.db.update(&d, &old)?;
        v.red_changed = true;
        Ok(())
    }

    /// The heading the printout and the picture show: the patient's clinic (or the practice title), the patient's
    /// formal name and birthdate, and today.
    pub fn perio_heading(&mut self, v: &PerioView) -> Result<Heading> {
        let p = &v.patient;
        let clinic = if p.clinic_num != 0 {
            self.db.rows("SELECT Description FROM clinic WHERE ClinicNum = ?", (p.clinic_num,))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default()
        } else {
            self.db.pref("PracticeTitle")?.unwrap_or_default()
        };
        let patient = format!("{} (DOB: {})", crate::statements::name_fl_formal(p), crate::format::short_date(p.birthdate));
        let date = crate::format::short_date(self.db.now()?.date());
        Ok(Heading { clinic, patient, date })
    }

    /// Print's check and its log text (butPrint_Click): an exam must be selected.
    pub fn perio_print_check(&mut self, v: &PerioView) -> Result<String> {
        let Some(e) = v.exam.as_ref().filter(|_| v.chart.idx_exam >= 0) else { return fail("Please select an exam first.") };
        Ok(format!("Perio chart from {} printed", dotnet_date_time(e.exam_date)))
    }

    /// Save to Images (butSaveImage_Click): the exam saved and reloaded as 24.3 does first, then the picture saved as a
    /// photo (JPEG at quality 100, as ImageStore.Import) in the first image category marked for tooth charts.
    pub fn perio_save_image(&mut self, v: &mut PerioView) -> Result<Document> {
        if v.chart.idx_exam < 0 || v.exam.is_none() {
            return fail("Please select an exam first.");
        }
        self.perio_save_exam(v)?;
        let idx = v.chart.idx_exam;
        self.perio_select(v, idx)?;
        let colors = self.perio_flag_colors()?;
        let h = self.perio_heading(v)?;
        let (page, w, hgt) = image_page(&v.chart, &colors, &h);
        let img = crate::raster::render(&page, 96.0 / 72.0, w, hgt);
        let cats = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ImageCats.0,))?;
        let Some(cat) = cats.iter().find(|d| d.item_value.contains('T')).map(|d| d.def_num) else {
            return fail("No image category set for tooth charts in definitions.");
        };
        let mut jpg = vec![];
        let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 100).encode_image(&rgb).map_err(|e| crate::Error(format!("Unable to save file. {e}")))?;
        let p = v.patient.clone();
        let mut iv = self.images_view_for(&p)?;
        self.image_import_unchecked(&mut iv, &jpg, ".jpg", ImageType::Photo, cat)
    }

    /// FormPerioSetup's rows from PerioDefaultProbeDepths (Setup permission first, as the menu item checks).
    pub fn perio_setup_open(&mut self) -> Result<[String; 4]> {
        self.require(EnumPermType::Setup)?;
        Ok(setup_rows(&self.db.pref("PerioDefaultProbeDepths")?.unwrap_or_default()))
    }

    /// FormPerioSetup's Save: the checks, then the preference written when it changed, with the Prefs signal.
    pub fn perio_setup_save(&mut self, rows: &[String; 4]) -> Result<()> {
        let value = setup_value(&rows[0], &rows[1], &rows[2], &rows[3])?;
        let cur = self.db.pref("PerioDefaultProbeDepths")?.unwrap_or_default();
        if cur != value {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'PerioDefaultProbeDepths'", (value,))?;
            let mut sig = Signalod { i_type: InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }
}

/// An ARGB color as RGB.
fn argb(c: i32) -> Rgb {
    let u = c as u32;
    [(u >> 16) as u8, (u >> 8) as u8, u as u8]
}

/// DateTime.ToString() in en-US (M/d/yyyy h:mm:ss tt), as the print log's exam date shows.
fn dotnet_date_time(d: chrono::NaiveDate) -> String {
    format!("{} 12:00:00 AM", crate::format::short_date(d))
}
