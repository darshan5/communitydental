//! The Perio Chart (FormPerio with its grid, ContrPerio): the exams, the grid of 16 teeth by three sites for each
//! arch and side with mobility, furcation, auto CAL, gingival margin, MGJ and the probing rows (with the previous
//! exams' values greyed), bleeding/suppuration/plaque/calculus marks, red values by the office's thresholds, the
//! counts and indexes, skipped teeth, entry with 24.3's auto-advance (max first or facials first, three at a time,
//! the +10 key, gingival margin as hyperplasia), and the exam buttons (Add, Copy Previous, Default, Delete, edit).
use crate::format::{parse_short_date, short_date_raw};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use std::collections::HashSet;

/// PerioSequenceType values as 24.3 numbers them (the newer AttGing type is not part of 24.3's chart).
pub const MOB: i64 = 0;
pub const FURC: i64 = 1;
pub const GING: i64 = 2;
pub const MGJ: i64 = 3;
pub const PROB: i64 = 4;
pub const SKIP: i64 = 5;
pub const BSPC: i64 = 6;
pub const CAL: i64 = 7;
const SEQ_COUNT: i64 = 8;

/// BleedingFlags.
pub const BLOOD: i32 = 1;
pub const SUPP: i32 = 2;
pub const PLAQUE: i32 = 4;
pub const CALC: i32 = 8;

const ROWS_PROBING: usize = 6;
pub const COLS: usize = 49;
pub const ROWS: usize = 43;
/// The maxillary and mandibular tooth-number rows.
pub const ROW_TEETH_MAX: usize = 11;
pub const ROW_TEETH_MAND: usize = 31;

// PerioSurf.
const S_MB: usize = 1;
const S_B: usize = 2;
const S_DB: usize = 3;
const S_ML: usize = 4;
const S_L: usize = 5;
const S_DL: usize = 6;

fn seq_rows(section: usize) -> &'static [i64] {
    const S0: [i64; 11] = [MOB, FURC, CAL, GING, MGJ, PROB, PROB, PROB, PROB, PROB, PROB];
    const S1: [i64; 9] = [FURC, CAL, GING, PROB, PROB, PROB, PROB, PROB, PROB];
    const S2: [i64; 10] = [FURC, CAL, GING, MGJ, PROB, PROB, PROB, PROB, PROB, PROB];
    const S3: [i64; 11] = [MOB, FURC, CAL, GING, MGJ, PROB, PROB, PROB, PROB, PROB, PROB];
    match section {
        0 => &S0,
        1 => &S1,
        2 => &S2,
        _ => &S3,
    }
}

/// A cell (PerioCell): this exam's value, the bleeding flags, and the value from earlier exams.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub text: String,
    pub bleeding: i32,
    pub old_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advance {
    MaxFirst,
    FacialsFirst,
}

/// A position in an auto-advance path (PerioAdvancePos).
#[derive(Clone, Copy, Debug, PartialEq)]
struct AdvPos {
    tooth: i32,
    facial: bool,
    dir: Direction,
}

fn path(seq: Advance) -> Vec<AdvPos> {
    let range = |a: i32, b: i32, facial: bool, dir: Direction| -> Vec<AdvPos> {
        let teeth: Vec<i32> = if a > b { (b..=a).rev().collect() } else { (a..=b).collect() };
        teeth.into_iter().map(|tooth| AdvPos { tooth, facial, dir }).collect()
    };
    match seq {
        Advance::FacialsFirst => [range(1, 16, true, Direction::Left), range(17, 32, true, Direction::Right), range(32, 17, false, Direction::Left), range(16, 1, false, Direction::Right)].concat(),
        Advance::MaxFirst => [range(1, 16, true, Direction::Left), range(16, 1, false, Direction::Right), range(32, 17, true, Direction::Left), range(17, 32, false, Direction::Right)].concat(),
    }
}

/// The red thresholds (PerioRed... preferences).
#[derive(Clone, Debug, Default)]
pub struct RedPrefs {
    pub prob: i64,
    pub mgj: i64,
    pub ging: i64,
    pub cal: i64,
    pub furc: i64,
    pub mob: i64,
}

impl RedPrefs {
    pub fn for_seq(&self, seq: i64) -> i64 {
        match seq {
            PROB => self.prob,
            MGJ => self.mgj,
            GING => self.ging,
            CAL => self.cal,
            FURC => self.furc,
            MOB => self.mob,
            _ => 0,
        }
    }
}

/// The grid (ContrPerio).
#[derive(Clone, Debug)]
pub struct Chart {
    pub cells: Vec<Vec<Cell>>,
    pub exams: Vec<PerioExam>,
    pub measures: Vec<PerioMeasure>,
    pub idx_exam: i32,
    offset_exam: i32,
    pub show_current_only: bool,
    pub skipped: Vec<i32>,
    pub selected_teeth: Vec<i32>,
    /// The cells chosen (ListColRowsSelected): (col, row).
    pub sel: Vec<(i32, i32)>,
    pub direction: Direction,
    pub advance: Advance,
    pub three_at_a_time: bool,
    pub ging_marg_plus: bool,
    pub allow_edit: bool,
    /// (sequence, tooth) of what changed since loading.
    pub changed: Vec<(i64, i32)>,
    should_jump_back: bool,
    pub implants: HashSet<i32>,
    pub nomenclature: i64,
    pub red: RedPrefs,
}

const PALMER: [&str; 32] = [
    "UR8", "UR7", "UR6", "UR5", "UR4", "UR3", "UR2", "UR1", "UL1", "UL2", "UL3", "UL4", "UL5", "UL6", "UL7", "UL8", "LR8", "LR7", "LR6", "LR5", "LR4", "LR3", "LR2", "LR1", "LL1", "LL2", "LL3", "LL4",
    "LL5", "LL6", "LL7", "LL8",
];

/// Tooth.Display for a permanent tooth number.
pub fn tooth_display(tooth: i32, nomenclature: i64) -> String {
    let id = tooth.to_string();
    if nomenclature == 3 {
        let universal_index = if tooth <= 16 { tooth - 1 } else { 16 + (32 - tooth) };
        return PALMER.get(universal_index as usize).map_or("-".into(), |s| s.to_string());
    }
    crate::tooth_chart::display_graphic(&id, nomenclature)
}

fn parse_int(s: &str) -> i64 {
    s.trim().parse::<i64>().unwrap_or(0)
}

impl Chart {
    pub fn new(nomenclature: i64, implants: HashSet<i32>, red: RedPrefs) -> Chart {
        let mut c = Chart {
            cells: vec![vec![Cell::default(); ROWS]; COLS],
            exams: vec![],
            measures: vec![],
            idx_exam: -1,
            offset_exam: 0,
            show_current_only: true,
            skipped: vec![],
            selected_teeth: vec![],
            sel: vec![],
            direction: Direction::Left,
            advance: Advance::MaxFirst,
            three_at_a_time: false,
            ging_marg_plus: false,
            allow_edit: false,
            changed: vec![],
            should_jump_back: false,
            implants,
            nomenclature,
            red,
        };
        c.clear_data();
        c
    }

    // ---- geometry ----
    pub fn section(row: i32) -> i32 {
        if row < 11 {
            0
        } else if row == 11 {
            -1
        } else if row < 21 {
            1
        } else if row < 31 {
            2
        } else if row == 31 {
            -1
        } else {
            3
        }
    }

    pub fn section_row(row: i32) -> i32 {
        if row < 11 {
            11 - row - 1
        } else if row == 11 {
            -1
        } else if row < 21 {
            row - 12
        } else if row < 31 {
            31 - row - 1
        } else if row == 31 {
            -1
        } else {
            row - 32
        }
    }

    fn table_row(section: i32, srow: i32) -> i32 {
        match section {
            0 => 11 - srow - 1,
            1 => 12 + srow,
            2 => 31 - srow - 1,
            _ => 32 + srow,
        }
    }

    /// The sequence type of a row (None for the tooth rows).
    pub fn row_seq(row: i32) -> Option<i64> {
        let s = Self::section(row);
        if s < 0 {
            return None;
        }
        seq_rows(s as usize).get(Self::section_row(row) as usize).copied()
    }

    fn exam_row(&self, exam: i32, section: i32, seq: i64) -> i32 {
        let rows = seq_rows(section as usize);
        if seq == PROB || seq == BSPC {
            if exam - self.offset_exam < 0 {
                return -1;
            }
            let srow = exam - self.offset_exam + rows.len() as i32 - ROWS_PROBING as i32;
            return Self::table_row(section, srow);
        }
        for (i, s) in rows.iter().enumerate().take(rows.len() - ROWS_PROBING) {
            if *s == seq {
                return Self::table_row(section, i as i32);
            }
        }
        -1
    }

    /// Whether a probing row is the selected exam's.
    fn is_current_probing(&self, section: i32, srow: i32) -> bool {
        self.idx_exam - self.offset_exam + seq_rows(section as usize).len() as i32 - ROWS_PROBING as i32 == srow
    }

    fn cell_at(&self, col: i32, row: i32) -> &Cell {
        &self.cells[col as usize][row as usize]
    }

    fn cell_mut(&mut self, col: i32, row: i32) -> &mut Cell {
        &mut self.cells[col as usize][row as usize]
    }

    pub fn cell_text(&self, col: i32, row: i32) -> String {
        if col == -1 || row == -1 {
            return String::new();
        }
        self.cell_at(col, row).text.clone()
    }

    /// GetPerioCell: facial or not, the tooth and the probing position of a cell.
    pub fn cell_info(col: i32, row: i32) -> (bool, i32, i32) {
        let facial = !(12..=30).contains(&row);
        let tooth = if row <= 20 { (col + 2) / 3 } else { 33 - (col + 2) / 3 };
        let pos = if facial { (col - 1).rem_euclid(3) + 1 } else { 3 - (col - 1).rem_euclid(3) };
        (facial, tooth, pos)
    }

    fn tooth_from_colrow(section: i32, col: i32) -> i32 {
        let t = (col as f64 / 3.0).ceil() as i32;
        if section == 2 || section == 3 {
            33 - t
        } else {
            t
        }
    }

    fn section_for_tooth(tooth: i32, facial: bool) -> i32 {
        if tooth <= 16 {
            if facial {
                0
            } else {
                1
            }
        } else if facial {
            3
        } else {
            2
        }
    }

    fn set_offset(&mut self) {
        self.offset_exam = 0;
        if self.show_current_only {
            self.offset_exam = self.idx_exam;
            return;
        }
        if self.idx_exam > ROWS_PROBING as i32 - 1 {
            self.offset_exam = self.idx_exam - ROWS_PROBING as i32 + 1;
        }
    }

    pub fn set_idx_exam(&mut self, i: i32) {
        self.idx_exam = i;
        self.set_offset();
    }

    pub fn set_show_current_only(&mut self, on: bool) {
        self.show_current_only = on;
        self.set_offset();
    }

    fn clear_data(&mut self) {
        self.cells = vec![vec![Cell::default(); ROWS]; COLS];
        for section in 0..4 {
            for (i, s) in seq_rows(section).iter().enumerate() {
                let y = Self::table_row(section as i32, i as i32) as usize;
                self.cells[0][y].text = match *s {
                    MOB => "Mobility",
                    FURC => "Furc",
                    CAL => "auto CAL",
                    GING => "Ging Marg",
                    MGJ => "MGJ",
                    _ => "",
                }
                .into();
            }
        }
        for i in 1..=16 {
            let mut t = tooth_display(i, self.nomenclature);
            if self.implants.contains(&i) {
                t += "i";
            }
            self.cells[(3 * i - 1) as usize][ROW_TEETH_MAX].text = t;
            let mut t = tooth_display(33 - i, self.nomenclature);
            if self.implants.contains(&(33 - i)) {
                t += "i";
            }
            self.cells[(3 * i - 1) as usize][ROW_TEETH_MAND].text = t;
        }
    }

    /// GetCell: where a measurement goes.
    fn cell_for(&self, exam: i32, seq: i64, tooth: i32, surf: usize) -> (i32, i32) {
        let mut col;
        if tooth <= 16 {
            col = tooth * 3 - 2;
            if surf == S_B || surf == S_L {
                col += 1;
            }
            if tooth <= 8 {
                if surf == S_MB || surf == S_ML {
                    col += 2;
                }
            } else if surf == S_DB || surf == S_DL {
                col += 2;
            }
        } else {
            col = (33 - tooth) * 3 - 2;
            if surf == S_B || surf == S_L {
                col += 1;
            }
            if tooth >= 25 {
                if surf == S_MB || surf == S_ML {
                    col += 2;
                }
            } else if surf == S_DB || surf == S_DL {
                col += 2;
            }
        }
        let facial = surf == S_MB || surf == S_B || surf == S_DB;
        let section = if tooth <= 16 {
            if facial {
                0
            } else {
                1
            }
        } else if facial {
            3
        } else {
            2
        };
        (col, self.exam_row(exam, section, seq))
    }

    fn measure(&self, exam_num: i64, seq: i64, tooth: i32) -> Option<&PerioMeasure> {
        self.measures.iter().find(|m| m.perio_exam_num == exam_num && m.sequence_type.0 == seq && m.int_tooth == tooth)
    }

    fn calc_cal(&mut self, col: i32, prob_row: i32) {
        let section = Self::section(prob_row);
        let cal_row = self.exam_row(self.idx_exam, section, CAL);
        let ging_row = self.exam_row(self.idx_exam, section, GING);
        let p = self.cell_at(col, prob_row).text.clone();
        let g = self.cell_at(col, ging_row).text.clone();
        if p.is_empty() || g.is_empty() {
            self.cell_mut(col, cal_row).text.clear();
            return;
        }
        let pv = parse_int(&p);
        let mut gv = parse_int(&g);
        if gv > 100 {
            gv = 100 - gv;
        }
        self.cell_mut(col, cal_row).text = (gv + pv).to_string();
    }

    /// LoadData: the exams up to the selected one into the grid; then the first cell of the first tooth not skipped.
    pub fn load(&mut self, select_cell: bool) {
        self.clear_data();
        self.selected_teeth.clear();
        self.skipped.clear();
        self.changed.clear();
        if self.idx_exam == -1 {
            return;
        }
        for e in 0..=self.idx_exam {
            for section in 0..4 {
                let row = self.exam_row(e, section, PROB);
                if row != -1 {
                    self.cells[0][row as usize].text = short_date_raw(self.exams[e as usize].exam_date);
                }
            }
        }
        for e in 0..=self.idx_exam {
            let exam_num = self.exams[e as usize].perio_exam_num;
            let current = e == self.idx_exam;
            for seq in 0..SEQ_COUNT {
                for tooth in 1..33 {
                    let Some(m) = self.measure(exam_num, seq, tooth).cloned() else { continue };
                    if seq == SKIP {
                        if current && m.tooth_value == 1 {
                            self.skipped.push(tooth);
                        }
                        continue;
                    }
                    if seq == MOB {
                        let (c, r) = self.cell_for(e, m.sequence_type.0, tooth, S_B);
                        if r == -1 {
                            continue;
                        }
                        let mut t = m.tooth_value.to_string();
                        if t == "-1" {
                            t.clear();
                        }
                        if current {
                            self.cell_mut(c, r).text = t;
                        } else {
                            self.cell_mut(c, r).old_text = t;
                        }
                        continue;
                    }
                    for surf in 1..=6 {
                        let v = match surf {
                            S_B => m.bvalue,
                            S_DB => m.d_bvalue,
                            S_DL => m.d_lvalue,
                            S_L => m.lvalue,
                            S_MB => m.m_bvalue,
                            _ => m.m_lvalue,
                        };
                        if seq == BSPC {
                            let (c, r) = self.cell_for(e, PROB, tooth, surf);
                            if c == -1 || r == -1 {
                                continue;
                            }
                            self.cell_mut(c, r).bleeding = if v == -1 { 0 } else { v };
                            continue;
                        }
                        let (c, r) = self.cell_for(e, m.sequence_type.0, tooth, surf);
                        if c == -1 || r == -1 {
                            continue;
                        }
                        let mut t = v.to_string();
                        if t == "-1" {
                            t.clear();
                        }
                        if current {
                            self.cell_mut(c, r).text = t;
                        } else {
                            self.cell_mut(c, r).old_text = t;
                        }
                        if seq == PROB {
                            self.calc_cal(c, r);
                        }
                    }
                }
            }
        }
        if !select_cell {
            return;
        }
        self.sel = vec![(1, self.exam_row(self.idx_exam, 0, PROB))];
        self.direction = Direction::Left;
        if self.skipped.len() == 32 {
            return;
        }
        let mut tooth = self.tooth_cur();
        let mut guard = 0;
        while self.skipped.contains(&tooth) && guard < 200 {
            self.advance_cell(false);
            self.advance_cell(false);
            self.advance_cell(false);
            tooth = self.tooth_cur();
            guard += 1;
        }
    }

    fn tooth_cur(&self) -> i32 {
        let (c, r) = self.sel[0];
        Self::tooth_from_colrow(Self::section(r), c)
    }

    fn set_changed(&mut self, col: i32, row: i32) {
        let section = Self::section(row);
        let srow = Self::section_row(row);
        let mut tooth = (col as f64 / 3.0).ceil() as i32;
        if section == 2 || section == 3 {
            tooth = 33 - tooth;
        }
        if srow == -1 || section < 0 || srow as usize >= seq_rows(section as usize).len() || !(1..=32).contains(&tooth) {
            return;
        }
        self.changed.push((seq_rows(section as usize)[srow as usize], tooth));
    }

    fn set_cell(&mut self, col: i32, row: i32) {
        self.sel = if col == -1 { vec![] } else { vec![(col, row)] };
    }

    fn advance_cell(&mut self, reverse: bool) {
        if self.sel.len() > 1 || self.sel.is_empty() {
            return;
        }
        if let Some((c, r)) = self.try_find_next_cell(self.sel[0], reverse, true) {
            self.set_cell(c, r);
        }
    }

    /// ComputeIndex: the percentage of sites with the flag.
    pub fn compute_index(&self, flag: i32) -> String {
        if self.idx_exam == -1 {
            return String::new();
        }
        let mut n = 0;
        for section in 0..4 {
            let row = self.exam_row(self.idx_exam, section, PROB);
            for x in 1..COLS as i32 {
                if self.cell_at(x, row).bleeding & flag > 0 {
                    n += 1;
                }
            }
        }
        if n == 0 {
            return "0".into();
        }
        let unskipped = 32 - self.skipped.len() as i32;
        if unskipped == 0 {
            return String::new();
        }
        (100 * n / (unskipped * 6)).to_string()
    }

    /// CountTeeth: the teeth with a red value of the type.
    pub fn count_teeth(&self, seq: i64) -> Vec<String> {
        if self.idx_exam == -1 {
            return vec![];
        }
        let pref = self.red.for_seq(seq);
        let mut out: Vec<String> = vec![];
        for section in 0..4 {
            for x in 1..COLS as i32 {
                let row = self.exam_row(self.idx_exam, section, seq);
                if row == -1 {
                    continue;
                }
                let t = &self.cell_at(x, row).text;
                if t.is_empty() {
                    continue;
                }
                let v = parse_int(t);
                if (seq == MGJ && v <= pref) || (seq != MGJ && v >= pref) {
                    let mut tooth = (x as f64 / 3.0).ceil() as i32;
                    if section == 2 || section == 3 {
                        tooth = 33 - tooth;
                    }
                    let d = tooth_display(tooth, self.nomenclature);
                    if !out.contains(&d) {
                        out.push(d);
                    }
                }
            }
        }
        out
    }

    /// How a cell's value is shown: (text, red, from an earlier exam). None when nothing shows.
    pub fn display(&self, col: i32, row: i32) -> Option<(String, bool, bool)> {
        let seq = Self::row_seq(row)?;
        if col == 0 {
            return None;
        }
        let c = self.cell_at(col, row);
        if c.text.is_empty() && c.old_text.is_empty() {
            return None;
        }
        let old = c.text.is_empty();
        let mut v = parse_int(if old { &c.old_text } else { &c.text });
        if v > 100 {
            v = 100 - v;
        }
        let thresh = self.red.for_seq(seq);
        let red = (seq == MGJ && v <= thresh) || (seq != MGJ && v >= thresh);
        let mut s = v.to_string();
        if seq == GING {
            s = s.replace('-', "+");
        }
        Some((s, red, old))
    }

    // ---- entry ----
    /// ButtonPressedLetter: b, s, p, c, j, g, f, m or the period.
    pub fn letter(&mut self, l: char) {
        if !self.allow_edit {
            return;
        }
        let n = if self.three_at_a_time { 3 } else { 1 };
        for _ in 0..n {
            self.enter_letter(l);
        }
    }

    /// ButtonPressedNumber: 0-19, or 101-109 for gingival margin hyperplasia.
    pub fn number(&mut self, mut number: i32) -> Result<()> {
        if self.sel.is_empty() || !self.allow_edit {
            return Ok(());
        }
        if self.ging_marg_plus && Self::row_seq(self.sel[0].1) == Some(GING) && number < 100 {
            number %= 10;
            if number != 0 {
                number += 100;
            }
        }
        let n = if self.three_at_a_time { 3 } else { 1 };
        for _ in 0..n {
            self.enter_number(number)?;
        }
        Ok(())
    }

    fn toggle_flag(&mut self, col: i32, row: i32, l: char) {
        let f = match l {
            'b' => BLOOD,
            's' => SUPP,
            'p' => PLAQUE,
            _ => CALC,
        };
        self.cell_mut(col, row).bleeding ^= f;
    }

    fn enter_letter(&mut self, l: char) {
        if self.sel.is_empty() {
            return;
        }
        if matches!(l, 'b' | 's' | 'p' | 'c') {
            let mut has_text = false;
            let mut k = 0;
            while k < self.sel.len() {
                let (c, r) = self.sel[k];
                let (_, tooth, _) = Self::cell_info(c, r);
                let skipped = self.skipped.contains(&tooth);
                if self.three_at_a_time {
                } else if !self.cell_at(c, r).text.is_empty() {
                    has_text = true;
                } else if skipped {
                    has_text = true;
                } else {
                    has_text = false;
                    self.advance_cell(true);
                    let (c2, r2) = self.sel[k];
                    if self.cell_at(c2, r2).text.is_empty() {
                        has_text = true;
                        self.advance_cell(false);
                    }
                }
                let (c, r) = self.sel[k];
                self.toggle_flag(c, r, l);
                self.set_changed(c, r);
                k += 1;
            }
            if self.three_at_a_time || !has_text {
                self.advance_cell(false);
            }
            return;
        }
        if self.sel.len() > 1 {
            return;
        }
        let (col0, row0) = self.sel[0];
        let section = Self::section(row0);
        for i in 0..ROWS as i32 {
            let srow = Self::section_row(i);
            if Self::section(i) != section || section < 0 {
                continue;
            }
            let seq = seq_rows(section as usize)[srow as usize];
            match l {
                'j' if seq == MGJ => return self.set_cell(col0, i),
                'g' if seq == GING => return self.set_cell(col0, i),
                'f' if seq == FURC => return self.set_cell(col0, i),
                'm' if seq == MOB => {
                    let mut c = col0;
                    if col0 % 3 == 0 {
                        c = col0 - 1;
                    } else if (col0 + 2) % 3 == 0 {
                        c = col0 + 1;
                    }
                    return self.set_cell(c, i);
                }
                '.' if seq == PROB => {
                    if !self.is_current_probing(section, srow) {
                        continue;
                    }
                    return self.set_cell(col0, i);
                }
                _ => {}
            }
        }
    }

    fn enter_number(&mut self, number: i32) -> Result<()> {
        if self.sel.is_empty() {
            return Ok(());
        }
        for i in 0..self.sel.len() {
            let (c, r) = self.sel[i];
            let seq = Self::row_seq(r).unwrap_or(-1);
            if !(0..=19).contains(&number) && seq != GING {
                return fail("Only values 0 through 19 allowed");
            }
            self.cell_mut(c, r).text = number.to_string();
            self.set_changed(c, r);
            if seq == PROB {
                self.calc_cal(c, r);
            } else if seq == GING {
                let pr = self.exam_row(self.idx_exam, Self::section(r), PROB);
                self.calc_cal(c, pr);
            }
        }
        self.advance_cell(false);
        Ok(())
    }

    fn clear_value(&mut self) {
        for i in 0..self.sel.len() {
            let (c, r) = self.sel[i];
            self.cell_mut(c, r).text.clear();
            self.set_changed(c, r);
            match Self::row_seq(r) {
                Some(PROB) => self.calc_cal(c, r),
                Some(GING) => {
                    let pr = self.exam_row(self.idx_exam, Self::section(r), PROB);
                    self.calc_cal(c, pr);
                }
                _ => {}
            }
        }
    }

    /// The keys ContrPerio handles itself besides digits and letters.
    pub fn key(&mut self, k: Key) {
        if !self.allow_edit || self.sel.is_empty() || self.idx_exam == -1 {
            return;
        }
        let n = if self.three_at_a_time { 3 } else { 1 };
        match k {
            Key::Back => {
                for _ in 0..n {
                    self.advance_cell(true);
                    self.clear_value();
                }
            }
            Key::Delete => self.clear_value(),
            Key::Left | Key::Right => {
                for _ in 0..n {
                    let last_sec = Self::section(self.sel.last().unwrap().1);
                    if self.advance == Advance::FacialsFirst {
                        let rev = if k == Key::Left { last_sec == 0 || last_sec == 2 } else { last_sec == 1 || last_sec == 3 };
                        self.advance_cell(rev);
                    } else if self.three_at_a_time {
                        if k == Key::Left {
                            self.advance_cell(self.direction == Direction::Left);
                        } else {
                            self.advance_cell(self.direction == Direction::Right);
                        }
                    } else if k == Key::Left {
                        self.advance_cell(self.direction != Direction::Right);
                    } else {
                        self.advance_cell(self.direction == Direction::Right);
                    }
                }
            }
            Key::Up => self.arrow(false),
            Key::Down => self.arrow(true),
        }
    }

    fn arrow(&mut self, down: bool) {
        if self.sel.len() != 1 {
            return;
        }
        let (col0, row0) = *self.sel.last().unwrap();
        let mut col = col0;
        let steps: Vec<i32> = if down { (row0 + 1..ROWS as i32).collect() } else { (0..row0).rev().collect() };
        for next in steps {
            let srow = Self::section_row(next);
            let section = Self::section(next);
            if srow == -1 && section == -1 {
                continue;
            }
            let seq = seq_rows(section as usize)[srow as usize];
            if seq == CAL {
                continue;
            }
            if seq == PROB && !self.is_current_probing(section, srow) {
                continue;
            }
            if seq == MOB {
                if col % 3 == 0 {
                    col -= 1;
                } else if (col + 2) % 3 == 0 {
                    col += 1;
                }
            }
            self.set_cell(col, next);
            return;
        }
    }

    /// OnMouseUp on a cell: a tooth number toggles it for Skip; otherwise the cell is chosen where allowed and the
    /// direction set by the section.
    pub fn click(&mut self, col: i32, row: i32) {
        if !self.allow_edit {
            return;
        }
        // OnMouseDown clears the cells chosen.
        self.sel.clear();
        if col == 0 {
            return;
        }
        let section = Self::section(row);
        if section == -1 {
            let mut tooth = (col as f64 / 3.0).ceil() as i32;
            if row == ROW_TEETH_MAND as i32 {
                tooth = 33 - tooth;
            }
            if let Some(i) = self.selected_teeth.iter().position(|t| *t == tooth) {
                self.selected_teeth.remove(i);
            } else {
                self.selected_teeth.push(tooth);
            }
            return;
        }
        if !self.selected_teeth.is_empty() {
            self.selected_teeth.clear();
        }
        let srow = Self::section_row(row);
        if srow < 0 || srow as usize >= seq_rows(section as usize).len() {
            return;
        }
        let seq = seq_rows(section as usize)[srow as usize];
        if seq == PROB {
            if !self.is_current_probing(section, srow) {
                return;
            }
        } else if seq == MOB {
            if (col + 1) % 3 != 0 {
                return;
            }
        } else if seq == CAL {
            return;
        }
        self.direction = if section == 0 || section == 3 { Direction::Left } else { Direction::Right };
        self.set_cell(col, row);
    }

    /// The start of a drag (OnMouseDown): nothing chosen.
    pub fn drag_start(&mut self) {
        if self.allow_edit {
            self.sel.clear();
        }
    }

    /// A drag over cells (OnMouseMove): the selected exam's probing cells of teeth not skipped are added.
    pub fn drag_add(&mut self, col: i32, row: i32) {
        if !self.allow_edit || col == 0 {
            return;
        }
        let section = Self::section(row);
        let srow = Self::section_row(row);
        if section < 0 || srow < 0 || srow as usize >= seq_rows(section as usize).len() {
            return;
        }
        if seq_rows(section as usize)[srow as usize] == PROB {
            if !self.is_current_probing(section, srow) {
                return;
            }
            let (_, tooth, _) = Self::cell_info(col, row);
            if !self.sel.contains(&(col, row)) && !self.skipped.contains(&tooth) {
                self.sel.push((col, row));
            }
        }
    }

    // ---- auto advance ----
    fn auto_advance_colrow(&self, tooth: i32, facial: bool, seq: i64, reverse: bool) -> (i32, i32) {
        let mut x;
        if facial {
            if (1..=16).contains(&tooth) {
                x = tooth * 3 - if reverse { 0 } else { 2 };
                if seq == MOB {
                    x += if reverse { -1 } else { 1 };
                }
            } else {
                x = (32 - tooth) * 3 + if reverse { 1 } else { 3 };
                if seq == MOB {
                    x += if reverse { 1 } else { -1 };
                }
            }
        } else if (1..=16).contains(&tooth) {
            x = tooth * 3 + if reverse { -2 } else { 0 };
        } else {
            x = (32 - tooth) * 3 + if reverse { 3 } else { 1 };
        }
        (x, self.exam_row(self.idx_exam, Self::section_for_tooth(tooth, facial), seq))
    }

    fn adv_from_list(&self, pos: usize, next: bool, seq: i64, list: &[AdvPos]) -> Option<usize> {
        let mv = if next {
            if pos + 1 < list.len() {
                pos + 1
            } else {
                return None;
            }
        } else if pos == 0 {
            return None;
        } else {
            pos - 1
        };
        let p = list[mv];
        let max_mgj = seq == MGJ && (1..=16).contains(&p.tooth);
        if (max_mgj || seq == MOB) && !p.facial {
            return self.adv_from_list(mv, next, seq, list);
        }
        if self.skipped.contains(&p.tooth) {
            return self.adv_from_list(mv, next, seq, list);
        }
        Some(mv)
    }

    /// TryFindNextCell.
    fn try_find_next_cell(&mut self, start: (i32, i32), reverse: bool, set_dir: bool) -> Option<(i32, i32)> {
        let mut next = start;
        let seq = Self::row_seq(next.1)?;
        let section0 = Self::section(next.1);
        let started_on_skipped = self.skipped.contains(&self.tooth_cur_from(section0));
        let mut count = 0;
        let mut limit = 0;
        loop {
            if limit > 400 {
                return None;
            }
            limit += 1;
            let section = Self::section(next.1);
            if self.advance == Advance::FacialsFirst {
                return self.facials_first(start, started_on_skipped, reverse, set_dir);
            }
            if (self.direction == Direction::Left && reverse) || (self.direction == Direction::Right && !reverse) {
                next = self.adv_right(next, section, set_dir, seq, started_on_skipped, count)?;
                if self.should_jump_back {
                    count += 1;
                }
            } else {
                next = self.adv_left(next, section, set_dir, seq)?;
            }
            let tooth = Self::tooth_from_colrow(Self::section(next.1), next.0);
            let mut valid = true;
            if self.skipped.contains(&tooth) && !started_on_skipped {
                valid = false;
            }
            if Self::row_seq(next.1) == Some(MOB) {
                if (next.0 + 1) % 3 != 0 {
                    valid = false;
                }
            } else if started_on_skipped {
                return Some(next);
            }
            if valid {
                return Some(next);
            }
        }
    }

    fn facials_first(&mut self, start: (i32, i32), started_on_skipped: bool, reverse: bool, set_dir: bool) -> Option<(i32, i32)> {
        let (facial, tooth, _) = Self::cell_info(start.0, start.1);
        let mut next = start;
        let seq = Self::row_seq(next.1)?;
        let section = Self::section(next.1);
        let list = path(Advance::FacialsFirst);
        let Some(pos) = list.iter().position(|p| p.tooth == tooth && p.facial == facial) else { return Some(next) };
        let mut pos_next = self.adv_from_list(pos, true, seq, &list);
        let mut left = list[pos].dir == Direction::Left;
        if reverse {
            left = !left;
        }
        let started_on_one = next.0 == 1;
        if left {
            next = self.adv_left(next, section, set_dir, seq)?;
            self.direction = Direction::Left;
        } else {
            next = self.adv_right(next, section, set_dir, seq, started_on_skipped, 0)?;
            self.direction = Direction::Right;
        }
        let (nfacial, ntooth, _) = Self::cell_info(next.0, next.1);
        let pos_prev = self.adv_from_list(pos, false, seq, &list);
        let started_one_auto = started_on_one && next.0 == 1 && !list[pos].facial && pos_prev.is_some();
        let skip_same = started_one_auto || seq == MOB;
        if !skip_same && tooth == ntooth && facial == nfacial {
            return Some(next);
        }
        if reverse {
            pos_next = pos_prev;
        }
        let Some(pn) = pos_next else { return Some(start) };
        Some(self.auto_advance_colrow(list[pn].tooth, list[pn].facial, seq, reverse))
    }

    fn has_lower_teeth(&self) -> bool {
        (17..=32).any(|t| !self.skipped.contains(&t))
    }

    /// TryAutoAdvanceLeft (to the right on screen).
    fn adv_left(&mut self, cur: (i32, i32), section: i32, set_dir: bool, seq: i64) -> Option<(i32, i32)> {
        let mut next = cur;
        if next.0 != COLS as i32 - 1 {
            return Some((next.0 + 1, next.1));
        }
        let mut new_row = 0;
        match section {
            0 => {
                new_row = self.exam_row(self.idx_exam, 1, seq);
                if new_row != -1 && set_dir {
                    self.direction = Direction::Right;
                }
            }
            1 => {
                new_row = self.exam_row(self.idx_exam, 0, seq);
                if set_dir {
                    self.direction = Direction::Left;
                }
            }
            2 => {
                new_row = self.exam_row(self.idx_exam, 3, seq);
                if set_dir {
                    self.direction = Direction::Left;
                }
            }
            3 => {
                new_row = self.exam_row(self.idx_exam, 2, seq);
                if new_row != -1 && set_dir {
                    self.direction = Direction::Right;
                }
            }
            _ => {}
        }
        if new_row == -1 {
            let s = Self::row_seq(next.1);
            if s == Some(MOB) {
                if section == 0 {
                    next = (1, self.exam_row(self.idx_exam, 3, MOB));
                }
                if section == 3 {
                    return None;
                }
            } else if s == Some(MGJ) {
                next = (1, self.exam_row(self.idx_exam, 3, MGJ));
            }
        } else {
            next = (next.0, new_row);
        }
        if section == 3 && !self.has_lower_teeth() {
            return None;
        }
        Some(next)
    }

    /// TryAutoAdvanceRight (to the left on screen).
    fn adv_right(&mut self, cur: (i32, i32), section: i32, set_dir: bool, seq: i64, started_on_skipped: bool, count: i32) -> Option<(i32, i32)> {
        let mut next = cur;
        let tooth = self.tooth_cur_from(section);
        self.should_jump_back = false;
        if next.0 == 1 && !started_on_skipped {
            let mut new_row = 0;
            if section == 0 && self.skipped.contains(&1) && tooth == 1 {
                return Some((count + 1, next.1));
            } else if section == 0 {
                return None;
            } else if section == 1 {
                new_row = self.exam_row(self.idx_exam, 3, seq);
                if set_dir {
                    self.direction = Direction::Left;
                }
            } else if section == 2 && self.skipped.contains(&32) {
                return Some((count + 1, next.1));
            } else if section == 2 {
                return None;
            } else if section == 3 {
                new_row = self.exam_row(self.idx_exam, 1, seq);
                if new_row != -1 && set_dir {
                    self.direction = Direction::Right;
                }
            }
            if new_row == -1 {
                let s = Self::row_seq(next.1);
                if s == Some(MOB) {
                    if section == 3 {
                        next = (1 + 16 * 3, self.exam_row(self.idx_exam, 0, MOB));
                    }
                } else if s == Some(MGJ) {
                    next = (16 * 3, self.exam_row(self.idx_exam, 0, MGJ));
                }
            } else {
                next = (next.0, new_row);
            }
        } else if section == 1 && next.0 == 1 && started_on_skipped {
            next = (1, self.exam_row(self.idx_exam, 3, seq));
            if set_dir {
                self.direction = Direction::Left;
            }
        } else if (section == 0 && self.skipped.contains(&1)) || (section == 2 && self.skipped.contains(&32)) || (section == 3 && self.skipped.contains(&32)) || (section == 3 && self.skipped.len() == 32) {
            self.should_jump_back = true;
            if (section == 2 || section == 0 || section == 3) && next.0 == 1 {
                return None;
            }
            if section == 3 && !self.has_lower_teeth() {
                return None;
            }
            next = (next.0 - 1, next.1);
        } else {
            next = (next.0 - 1, next.1);
        }
        Some(next)
    }

    /// GetToothNumCur, which always reads the first selected cell.
    fn tooth_cur_from(&self, section: i32) -> i32 {
        Self::tooth_from_colrow(section, self.sel.first().map_or(1, |s| s.0))
    }

    /// SetLabelFwdReverse: Forward when the current direction is the path's, else Reverse.
    pub fn forward_label(&self) -> Option<&'static str> {
        let (c, r) = *self.sel.first()?;
        let (facial, tooth, _) = Self::cell_info(c, r);
        let p = path(self.advance).into_iter().find(|p| p.tooth == tooth && p.facial == facial)?;
        Some(if p.dir != self.direction { "Reverse" } else { "Forward" })
    }

    // ---- saving ----
    fn cell_value(&self, seq: i64, tooth: i32, surf: usize) -> i32 {
        let (c, r) = self.cell_for(self.idx_exam, seq, tooth, surf);
        if c == -1 || r == -1 {
            return -1;
        }
        let t = &self.cell_at(c, r).text;
        if t.is_empty() {
            return -1;
        }
        parse_int(t) as i32
    }

    fn bleed_value(&self, tooth: i32, surf: usize) -> i32 {
        let (c, r) = self.cell_for(self.idx_exam, PROB, tooth, surf);
        if c == -1 || r == -1 {
            return 0;
        }
        self.cell_at(c, r).bleeding
    }
}

/// The keys handled by the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Back,
    Delete,
}

/// The window (FormPerio).
#[derive(Clone, Debug)]
pub struct PerioView {
    pub pat_num: i64,
    pub patient: Patient,
    pub chart: Chart,
    /// The exam selected (a copy of the list's, as 24.3 keeps it).
    pub exam: Option<PerioExam>,
    pub exam_is_new: bool,
    pub notes: String,
    pub missing: Vec<String>,
    pub can_copy: bool,
    /// Exam Date, Provider, Exam Notes.
    pub exam_rows: Vec<Vec<String>>,
    pub user_pref_current: Option<UserOdPref>,
    pub ten_down: bool,
    pub provs: Vec<(i64, String)>,
    /// The red thresholds were changed (Defs and Prefs signals on closing).
    pub red_changed: bool,
    /// The Forward / Reverse label (updated where 24.3 updates it).
    pub fwd_label: String,
    /// The index and count boxes as last filled (FillIndexes, FillCounts, the arrows).
    pub index_text: [String; 4],
    pub count_text: [String; 6],
}

impl PerioView {
    pub fn selected(&self) -> i32 {
        self.chart.idx_exam
    }

    /// SetLabelFwdReverse.
    pub fn update_fwd(&mut self) {
        if let Some(l) = self.chart.forward_label() {
            self.fwd_label = l.into();
        }
    }

    /// Calc Index.
    pub fn fill_indexes(&mut self) {
        self.index_text = self.indexes();
    }

    /// Count.
    pub fn fill_counts(&mut self) {
        self.count_text = self.counts().map(|n| n.to_string());
    }

    /// Plaque, calculus, bleeding, suppuration indexes.
    pub fn indexes(&self) -> [String; 4] {
        [self.chart.compute_index(PLAQUE), self.chart.compute_index(CALC), self.chart.compute_index(BLOOD), self.chart.compute_index(SUPP)]
    }

    /// The counts of teeth with red values: probing, MGJ, gingival margin, CAL, furcation, mobility.
    pub fn counts(&self) -> [usize; 6] {
        [PROB, MGJ, GING, CAL, FURC, MOB].map(|s| self.chart.count_teeth(s).len())
    }

    /// A digit from the window's keypad or the keyboard (NumberClicked, with the +10 key).
    pub fn digit(&mut self, n: i32) -> Result<()> {
        if self.chart.idx_exam == -1 {
            return fail("Please add or select an exam first in the list to the left.");
        }
        let v = if self.ten_down { 10 + n } else { n };
        let r = self.chart.number(v);
        self.ten_down = false;
        self.update_fwd();
        r
    }

    /// A digit typed with Ctrl (or keypad with Ctrl): +10, or hyperplasia on the gingival margin row.
    pub fn ctrl_digit(&mut self, n: i32) -> Result<()> {
        if !self.chart.allow_edit || self.chart.sel.is_empty() {
            return Ok(());
        }
        if self.chart.idx_exam == -1 {
            return fail("Please add or select an exam first in the list to the left.");
        }
        if Chart::row_seq(self.chart.sel[0].1) == Some(GING) {
            self.chart.number(if n == 0 { 0 } else { n + 100 })
        } else {
            self.chart.number(n + 10)
        }
    }
}

fn get_index_count(value: &str, target: &str, count: usize) -> Option<usize> {
    let v: Vec<char> = value.chars().collect();
    let t: Vec<char> = target.chars().collect();
    let mut n = 0;
    if v.len() + 1 < t.len() {
        return None;
    }
    for i in 0..(v.len() + 1).saturating_sub(t.len()) {
        if v[i..i + t.len()] == t[..] {
            n += 1;
            if n == count {
                return Some(i);
            }
        }
    }
    None
}

impl Session {
    fn perio_red(&mut self) -> Result<RedPrefs> {
        let mut g = |n: &str| -> Result<i64> { Ok(self.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        Ok(RedPrefs { prob: g("PerioRedProb")?, mgj: g("PerioRedMGJ")?, ging: g("PerioRedGing")?, cal: g("PerioRedCAL")?, furc: g("PerioRedFurc")?, mob: g("PerioRedMob")? })
    }

    /// The teeth with a completed (C, EC, EO) implant procedure (ContrPerio.IsImplant).
    fn perio_implants(&mut self, pat_num: i64) -> Result<HashSet<i32>> {
        let rows = self.db.rows(
            "SELECT procedurelog.ToothNum FROM procedurelog JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum \
             WHERE procedurelog.PatNum=? AND procedurelog.ProcStatus IN (2,3,4) AND procedurecode.PaintType=?",
            (pat_num, ToothPaintingType::Implant.0),
        )?;
        Ok(rows.iter().filter_map(|r| r[0].as_str().parse::<i32>().ok()).filter(|t| (1..=32).contains(t)).collect())
    }

    /// FormPerio_Load: the exams with the last one selected, the user's Show Current and Facials First choices.
    pub fn perio_open(&mut self, pat_num: i64) -> Result<PerioView> {
        let patient = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("The patient was not found.".into()))?;
        let nomen: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let implants = self.perio_implants(pat_num)?;
        let red = self.perio_red()?;
        let missing = self
            .db
            .select::<ToothInitial>("WHERE PatNum = ?", (pat_num,))?
            .into_iter()
            .filter(|t| matches!(t.initial_type, ToothInitialType::Missing | ToothInitialType::Hidden))
            .map(|t| t.tooth_num)
            .filter(|t| t.parse::<i32>().is_ok_and(|n| (1..=32).contains(&n)) || (t.len() == 1 && ('A'..='T').contains(&t.chars().next().unwrap())))
            .fold(vec![], |mut v: Vec<String>, t| {
                if !v.contains(&t) {
                    v.push(t);
                }
                v
            });
        let user = self.user.user_num;
        let pref_current = self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (user, UserOdFkeyType::PerioCurrentExamOnly.0))?.into_iter().next();
        let pref_adv = self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (user, UserOdFkeyType::PerioAutoAdvanceFacialsFirst.0))?.into_iter().next();
        let mut chart = Chart::new(nomen, implants, red);
        // The box starts unchecked; the user's choice checks it.
        chart.show_current_only = false;
        if pref_current.as_ref().is_some_and(|p| p.value_string == "1") {
            chart.show_current_only = true;
        }
        if pref_adv.as_ref().is_some_and(|p| p.value_string == "1") {
            chart.advance = Advance::FacialsFirst;
        }
        let provs = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let mut v = PerioView {
            pat_num,
            patient,
            chart,
            exam: None,
            exam_is_new: false,
            notes: String::new(),
            missing,
            can_copy: self.has_permission(EnumPermType::PerioEditCopy)?,
            exam_rows: vec![],
            user_pref_current: pref_current,
            ten_down: false,
            provs,
            red_changed: false,
            fwd_label: "Forward".into(),
            index_text: Default::default(),
            count_text: Default::default(),
        };
        self.perio_refresh_exams(&mut v, false)?;
        let last = v.chart.exams.len() as i32 - 1;
        self.perio_fill(&mut v, last, true)?;
        Ok(v)
    }

    /// RefreshListExams.
    fn perio_refresh_exams(&mut self, v: &mut PerioView, skip_measures: bool) -> Result<()> {
        v.chart.exams = self.db.select::<PerioExam>("WHERE PatNum = ? ORDER BY perioexam.ExamDate", (v.pat_num,))?;
        if !skip_measures {
            v.chart.measures = self.db.select::<PerioMeasure>(
                "WHERE PerioExamNum IN (SELECT PerioExamNum FROM perioexam WHERE PatNum = ?)",
                (v.pat_num,),
            )?;
        }
        let provs: Vec<Provider> = self.db.select::<Provider>("", ())?;
        v.exam_rows = v
            .chart
            .exams
            .iter()
            .map(|e| {
                let mut note = e.note.clone();
                let idx5 = get_index_count(&e.note, "\n", 5);
                let len = e.note.chars().count();
                if len > 90 || idx5.is_some() {
                    let end = idx5.map_or(90, |i| i.min(90));
                    note = e.note.chars().take(end).collect::<String>() + "(...)";
                }
                vec![short_date_raw(e.exam_date), provs.iter().find(|p| p.prov_num == e.prov_num).map(|p| p.abbr.clone()).unwrap_or_default(), note]
            })
            .collect();
        Ok(())
    }

    /// FillGrid with the exam row selected (-1 for none).
    fn perio_fill(&mut self, v: &mut PerioView, idx: i32, select_cell: bool) -> Result<()> {
        let idx = if idx >= v.chart.exams.len() as i32 { -1 } else { idx };
        if idx != -1 {
            let date = v.chart.exams[idx as usize].exam_date;
            v.chart.allow_edit = self.require_dated(EnumPermType::PerioEdit, date, 0, -1.0).is_ok();
            v.exam = Some(v.chart.exams[idx as usize].clone());
            v.exam_is_new = false;
        }
        let show = v.chart.show_current_only;
        v.chart.set_idx_exam(idx);
        v.chart.set_show_current_only(show);
        v.chart.load(select_cell);
        v.fill_indexes();
        v.fill_counts();
        if let Some(e) = &v.exam {
            v.notes = e.note.clone();
        }
        Ok(())
    }

    /// SaveCurExam: the changed teeth written (updates, inserts, mobility cleared deletes).
    pub fn perio_save_exam(&mut self, v: &mut PerioView) -> Result<Option<String>> {
        if v.chart.changed.is_empty() || v.chart.idx_exam == -1 {
            return Ok(None);
        }
        let Some(mut exam) = v.exam.clone() else { return Ok(None) };
        let mut message = None;
        let from_db = self.db.select_one::<PerioExam>(exam.perio_exam_num)?;
        let mut is_new = v.exam_is_new;
        if from_db.as_ref().is_none_or(|d| d.date_t_measure_edit != exam.date_t_measure_edit) {
            message = Some("This perio exam has been altered by another user. A new exam has been created and saved.".to_string());
            exam.perio_exam_num = 0;
            self.db.insert(&mut exam)?;
            v.chart.exams = self.db.select::<PerioExam>("WHERE PatNum = ? ORDER BY perioexam.ExamDate", (v.pat_num,))?;
            v.chart.measures = self.db.select::<PerioMeasure>("WHERE PerioExamNum IN (SELECT PerioExamNum FROM perioexam WHERE PatNum = ?)", (v.pat_num,))?;
            is_new = true;
        }
        if !is_new {
            exam.date_t_measure_edit = self.db.now()?;
            let old = from_db.clone().unwrap_or_default();
            self.perio_exam_update_full(&exam, &old)?;
        }
        v.exam = Some(exam.clone());
        v.exam_is_new = is_new;
        let mut items: Vec<(i64, i32)> = vec![];
        for it in &v.chart.changed {
            if !items.contains(it) {
                items.push(*it);
            }
        }
        let bleed: Vec<(i64, i32)> = items.iter().filter(|x| x.0 == PROB).map(|x| (BSPC, x.1)).collect();
        items.extend(bleed);
        let sel_exam_num = v.chart.exams[v.chart.idx_exam as usize].perio_exam_num;
        for (seq, tooth) in items {
            let existing = v.chart.measure(sel_exam_num, seq, tooth).cloned();
            let mut m = match (&existing, is_new) {
                (Some(e), false) => e.clone(),
                _ => PerioMeasure { perio_exam_num: exam.perio_exam_num, sequence_type: PerioSequenceType(seq), int_tooth: tooth, ..Default::default() },
            };
            let c = &v.chart;
            if seq == MOB || seq == SKIP {
                m.m_bvalue = -1;
                m.bvalue = -1;
                m.d_bvalue = -1;
                m.m_lvalue = -1;
                m.lvalue = -1;
                m.d_lvalue = -1;
                if seq == MOB {
                    m.tooth_value = c.cell_value(seq, tooth, S_B);
                }
            } else if seq == BSPC {
                m.tooth_value = -1;
                m.m_bvalue = c.bleed_value(tooth, S_MB);
                m.bvalue = c.bleed_value(tooth, S_B);
                m.d_bvalue = c.bleed_value(tooth, S_DB);
                m.m_lvalue = c.bleed_value(tooth, S_ML);
                m.lvalue = c.bleed_value(tooth, S_L);
                m.d_lvalue = c.bleed_value(tooth, S_DL);
            } else {
                m.tooth_value = -1;
                m.m_bvalue = c.cell_value(seq, tooth, S_MB);
                m.bvalue = c.cell_value(seq, tooth, S_B);
                m.d_bvalue = c.cell_value(seq, tooth, S_DB);
                m.m_lvalue = c.cell_value(seq, tooth, S_ML);
                m.lvalue = c.cell_value(seq, tooth, S_L);
                m.d_lvalue = c.cell_value(seq, tooth, S_DL);
            }
            if seq == MOB && m.tooth_value == -1 && !is_new {
                self.db.execute("DELETE from periomeasure WHERE PerioMeasureNum = ?", (m.perio_measure_num,))?;
            } else if existing.is_none() || is_new {
                m.perio_measure_num = 0;
                self.db.insert(&mut m)?;
            } else {
                let old = self.db.select_one::<PerioMeasure>(m.perio_measure_num)?.unwrap_or_default();
                self.db.update(&m, &old)?;
                self.db.execute(
                    "DELETE FROM periomeasure WHERE PerioExamNum = ? AND SequenceType = ? AND IntTooth = ? AND PerioMeasureNum != ?",
                    (m.perio_exam_num, seq, m.int_tooth, m.perio_measure_num),
                )?;
            }
        }
        v.chart.changed.clear();
        Ok(message)
    }

    /// PerioExams.Update (every column).
    fn perio_exam_update_full(&mut self, exam: &PerioExam, old: &PerioExam) -> Result<()> {
        self.db.update(exam, old)?;
        Ok(())
    }

    /// GetSkippedTeeth for a new exam: the last exam's skipped teeth; for the first exam (or with PerioSkipMissingTeeth)
    /// the missing teeth, less implants when PerioTreatImplantsAsNotMissing is on.
    fn perio_skipped_for_new(&mut self, v: &PerioView) -> Result<Vec<i32>> {
        let mut list: Vec<i32> = vec![];
        if let Some(last) = v.chart.exams.last() {
            list = self.db.rows("SELECT IntTooth FROM periomeasure WHERE SequenceType = '5' AND PerioExamNum = ? AND ToothValue = '1'", (last.perio_exam_num,))?.iter().map(|r| r[0].as_i64() as i32).collect();
        }
        if !v.chart.exams.is_empty() && self.db.pref("PerioSkipMissingTeeth")?.as_deref() != Some("1") {
            let mut d = vec![];
            for t in list {
                if !d.contains(&t) {
                    d.push(t);
                }
            }
            return Ok(d);
        }
        let implants_ok = self.db.pref("PerioTreatImplantsAsNotMissing")?.as_deref() == Some("1");
        for m in &v.missing {
            if m.as_str() >= "A" && m.as_str() <= "Z" {
                continue;
            }
            let t: i32 = m.parse().unwrap_or(0);
            if implants_ok && v.chart.implants.contains(&t) {
                list.retain(|x| *x != t);
                continue;
            }
            list.push(t);
        }
        let mut d = vec![];
        for t in list {
            if !d.contains(&t) {
                d.push(t);
            }
        }
        Ok(d)
    }

    /// PerioMeasures.SetSkipped.
    fn perio_set_skipped(&mut self, exam_num: i64, teeth: &[i32]) -> Result<()> {
        self.db.execute("DELETE from periomeasure WHERE PerioExamNum = ? AND SequenceType = '5'", (exam_num,))?;
        let mut done: Vec<i32> = vec![];
        for t in teeth {
            if done.contains(t) {
                continue;
            }
            done.push(*t);
            let mut m = PerioMeasure {
                perio_exam_num: exam_num,
                sequence_type: PerioSequenceType(SKIP),
                int_tooth: *t,
                tooth_value: 1,
                m_bvalue: -1,
                bvalue: -1,
                d_bvalue: -1,
                m_lvalue: -1,
                lvalue: -1,
                d_lvalue: -1,
                ..Default::default()
            };
            self.db.insert(&mut m)?;
        }
        Ok(())
    }

    /// CreateNewPerioChart.
    fn perio_create(&mut self, v: &mut PerioView) -> Result<PerioExam> {
        let mut prov = self.user.prov_num;
        if prov == 0 {
            prov = v.patient.sec_prov;
        }
        if prov == 0 {
            prov = v.patient.pri_prov;
        }
        let now = self.db.now()?;
        let mut e = PerioExam { pat_num: v.pat_num, exam_date: self.today(), prov_num: prov, date_t_measure_edit: now, ..Default::default() };
        self.db.insert(&mut e)?;
        let skipped = self.perio_skipped_for_new(v)?;
        self.perio_set_skipped(e.perio_exam_num, &skipped)?;
        Ok(e)
    }

    fn perio_log(&mut self, pat: i64, text: &str) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::PerioEdit, pat, text, 0)
    }

    /// Add.
    pub fn perio_add(&mut self, v: &mut PerioView) -> Result<Option<String>> {
        let now = self.db.now()?.date();
        self.require_dated(EnumPermType::PerioEdit, now, 0, -1.0)?;
        let msg = if v.chart.idx_exam != -1 { self.perio_save_exam(v)? } else { None };
        self.perio_create(v)?;
        self.perio_refresh_exams(v, false)?;
        let last = v.chart.exams.len() as i32 - 1;
        self.perio_fill(v, last, true)?;
        self.perio_log(v.pat_num, "Perio exam created")?;
        Ok(msg)
    }

    /// Copy Previous's checks; then the question "A copy will be made of the previous exam.  Continue?".
    pub fn perio_copy_check(&mut self, v: &PerioView) -> Result<()> {
        let now = self.db.now()?.date();
        self.require_dated(EnumPermType::PerioEdit, now, 0, -1.0)?;
        if v.chart.exams.is_empty() {
            return fail("Please use the Add button to create an initial exam.");
        }
        if v.chart.idx_exam == -1 {
            return fail("Please select an existing exam first.");
        }
        Ok(())
    }

    /// Copy Previous after OK: a new exam with all of the last exam's measurements.
    pub fn perio_copy_previous(&mut self, v: &mut PerioView) -> Result<Option<String>> {
        let msg = self.perio_save_exam(v)?;
        let e = self.perio_create(v)?;
        let last = v.chart.exams.last().map_or(0, |x| x.perio_exam_num);
        for mut m in self.db.select::<PerioMeasure>("WHERE PerioExamNum = ?", (last,))? {
            m.perio_exam_num = e.perio_exam_num;
            m.perio_measure_num = 0;
            self.db.insert(&mut m)?;
        }
        self.perio_refresh_exams(v, false)?;
        let last = v.chart.exams.len() as i32 - 1;
        self.perio_fill(v, last, true)?;
        self.perio_log(v.pat_num, "Perio exam copied.")?;
        Ok(msg)
    }

    /// Default: a new exam with the PerioDefaultProbeDepths probing values (teeth not skipped).
    pub fn perio_default(&mut self, v: &mut PerioView) -> Result<Option<String>> {
        let now = self.db.now()?.date();
        self.require_dated(EnumPermType::PerioEdit, now, 0, -1.0)?;
        let raw = self.db.pref("PerioDefaultProbeDepths")?.unwrap_or_default();
        if raw.chars().count() != 192 {
            return fail("You have not set up a default exam. Please click Setup to set up a default exam.");
        }
        let msg = if v.chart.idx_exam != -1 { self.perio_save_exam(v)? } else { None };
        let skipped = self.perio_skipped_for_new(v)?;
        let e = self.perio_create(v)?;
        let ch: Vec<i32> = raw.chars().map(|c| c.to_digit(10).map_or(0, |d| d as i32)).collect();
        let (f1, l1, l32, f32) = (&ch[0..48], &ch[48..96], &ch[96..144], &ch[144..192]);
        let mut list = vec![];
        for i in 0..16usize {
            if skipped.contains(&(i as i32 + 1)) {
                continue;
            }
            let mut m = PerioMeasure { perio_exam_num: e.perio_exam_num, int_tooth: i as i32 + 1, sequence_type: PerioSequenceType(PROB), ..Default::default() };
            if i < 8 {
                (m.d_bvalue, m.bvalue, m.m_bvalue) = (f1[i * 3], f1[i * 3 + 1], f1[i * 3 + 2]);
                (m.d_lvalue, m.lvalue, m.m_lvalue) = (l1[i * 3], l1[i * 3 + 1], l1[i * 3 + 2]);
            } else {
                (m.m_bvalue, m.bvalue, m.d_bvalue) = (f1[i * 3], f1[i * 3 + 1], f1[i * 3 + 2]);
                (m.m_lvalue, m.lvalue, m.d_lvalue) = (l1[i * 3], l1[i * 3 + 1], l1[i * 3 + 2]);
            }
            list.push(m);
        }
        for i in 0..16usize {
            if skipped.contains(&(32 - i as i32)) {
                continue;
            }
            let mut m = PerioMeasure { perio_exam_num: e.perio_exam_num, int_tooth: 32 - i as i32, sequence_type: PerioSequenceType(PROB), ..Default::default() };
            if i < 8 {
                (m.d_bvalue, m.bvalue, m.m_bvalue) = (f32[i * 3], f32[i * 3 + 1], f32[i * 3 + 2]);
                (m.d_lvalue, m.lvalue, m.m_lvalue) = (l32[i * 3], l32[i * 3 + 1], l32[i * 3 + 2]);
            } else {
                (m.m_bvalue, m.bvalue, m.d_bvalue) = (f32[i * 3], f32[i * 3 + 1], f32[i * 3 + 2]);
                (m.m_lvalue, m.lvalue, m.d_lvalue) = (l32[i * 3], l32[i * 3 + 1], l32[i * 3 + 2]);
            }
            list.push(m);
        }
        for mut m in list {
            self.db.insert(&mut m)?;
        }
        self.perio_refresh_exams(v, false)?;
        let last = v.chart.exams.len() as i32 - 1;
        self.perio_fill(v, last, true)?;
        self.perio_log(v.pat_num, "Default perio exam created")?;
        Ok(msg)
    }

    /// Delete's checks; then "Delete Exam?".
    pub fn perio_delete_check(&mut self, v: &PerioView) -> Result<()> {
        if v.chart.idx_exam == -1 {
            return fail("Please select an item first.");
        }
        let d = v.chart.exams[v.chart.idx_exam as usize].exam_date;
        self.require_dated(EnumPermType::PerioEdit, d, 0, -1.0)
    }

    /// Delete after OK: the exam and its measurements; the same row (or the last) selected again.
    pub fn perio_delete(&mut self, v: &mut PerioView) -> Result<()> {
        let Some(e) = v.exam.clone() else { return Ok(()) };
        let idx = v.chart.idx_exam;
        self.db.execute("DELETE from perioexam WHERE PerioExamNum = ?", (e.perio_exam_num.to_string(),))?;
        self.db.execute("DELETE from periomeasure WHERE PerioExamNum = ?", (e.perio_exam_num.to_string(),))?;
        self.perio_refresh_exams(v, false)?;
        let n = v.chart.exams.len() as i32;
        let sel = if idx < n { idx } else { n - 1 };
        // 24.3 keeps the deleted exam as the current one when nothing is left to select.
        self.perio_fill(v, sel, true)?;
        if n == 0 {
            v.notes.clear();
        }
        self.perio_log(v.pat_num, "Perio exam deleted")
    }

    /// Clicking another exam in the list: the current one saved, then the list read again and the exam shown.
    pub fn perio_select(&mut self, v: &mut PerioView, idx: i32) -> Result<Option<String>> {
        if idx == v.chart.idx_exam {
            return Ok(None);
        }
        let msg = self.perio_save_exam(v)?;
        v.chart.exams = self.db.select::<PerioExam>("WHERE PatNum = ? ORDER BY perioexam.ExamDate", (v.pat_num,))?;
        v.chart.measures = self.db.select::<PerioMeasure>("WHERE PerioExamNum IN (SELECT PerioExamNum FROM perioexam WHERE PatNum = ?)", (v.pat_num,))?;
        self.perio_fill(v, idx, true)?;
        Ok(msg)
    }

    /// Show Current Exam Only clicked.
    pub fn perio_show_current(&mut self, v: &mut PerioView, on: bool) -> Result<Option<String>> {
        v.chart.show_current_only = on;
        if v.chart.idx_exam == -1 {
            return Ok(None);
        }
        let msg = self.perio_save_exam(v)?;
        v.chart.exams = self.db.select::<PerioExam>("WHERE PatNum = ? ORDER BY perioexam.ExamDate", (v.pat_num,))?;
        v.chart.measures = self.db.select::<PerioMeasure>("WHERE PerioExamNum IN (SELECT PerioExamNum FROM perioexam WHERE PatNum = ?)", (v.pat_num,))?;
        let idx = v.chart.idx_exam;
        self.perio_fill(v, idx, true)?;
        Ok(msg)
    }

    /// Skip: the teeth chosen in the tooth rows toggled skipped for the exam.
    pub fn perio_skip(&mut self, v: &mut PerioView) -> Result<()> {
        if v.chart.idx_exam < 0 {
            return fail("Please select an exam first.");
        }
        if v.chart.selected_teeth.is_empty() {
            return fail("Please select teeth first.");
        }
        for t in v.chart.selected_teeth.clone() {
            if let Some(i) = v.chart.skipped.iter().position(|x| *x == t) {
                v.chart.skipped.remove(i);
            } else {
                v.chart.skipped.push(t);
            }
        }
        let num = v.exam.as_ref().map_or(0, |e| e.perio_exam_num);
        let sk = v.chart.skipped.clone();
        self.perio_set_skipped(num, &sk)?;
        v.chart.selected_teeth.clear();
        Ok(())
    }

    /// Leaving the notes box: saved when changed, the list refreshed.
    pub fn perio_notes_leave(&mut self, v: &mut PerioView) -> Result<()> {
        let Some(e) = v.exam.clone() else { return Ok(()) };
        let mut n = e.clone();
        n.note = v.notes.clone();
        if self.db.update(&n, &e)? {
            v.exam = Some(n);
            self.perio_refresh_exams(v, true)?;
        }
        Ok(())
    }

    /// The exam window (FormPerioEdit) after Save: date, provider, notes. Opened by double-click (PerioEdit for the
    /// exam's date; the current exam is saved first).
    pub fn perio_exam_edit_check(&mut self, v: &mut PerioView) -> Result<Option<String>> {
        if v.chart.idx_exam == -1 {
            return fail("Please select an item first.");
        }
        let d = v.chart.exams[v.chart.idx_exam as usize].exam_date;
        self.require_dated(EnumPermType::PerioEdit, d, 0, -1.0)?;
        let msg = self.perio_save_exam(v)?;
        v.chart.exams = self.db.select::<PerioExam>("WHERE PatNum = ? ORDER BY perioexam.ExamDate", (v.pat_num,))?;
        v.chart.measures = self.db.select::<PerioMeasure>("WHERE PerioExamNum IN (SELECT PerioExamNum FROM perioexam WHERE PatNum = ?)", (v.pat_num,))?;
        Ok(msg)
    }

    pub fn perio_exam_edit_save(&mut self, v: &mut PerioView, date: &str, prov_index: usize, note: &str) -> Result<()> {
        let Some(d) = (if date.trim().is_empty() { None } else { parse_short_date(date) }) else { return fail("Please fix data entry errors first.") };
        let Some(mut e) = v.exam.clone() else { return Ok(()) };
        let old = self.db.select_one::<PerioExam>(e.perio_exam_num)?.unwrap_or_default();
        e.exam_date = d;
        e.note = note.to_string();
        e.prov_num = v.provs.get(prov_index).map_or(0, |p| p.0);
        self.perio_exam_update_full(&e, &old)?;
        v.exam = Some(e);
        let idx = v.chart.idx_exam;
        self.perio_refresh_exams(v, false)?;
        self.perio_fill(v, idx, true)
    }

    /// The red threshold arrows (Setup permission): up, or down to no lower than 0.
    pub fn perio_red_step(&mut self, v: &mut PerioView, seq: i64, up: bool) -> Result<()> {
        self.require(EnumPermType::Setup)?;
        let name = match seq {
            PROB => "PerioRedProb",
            MGJ => "PerioRedMGJ",
            GING => "PerioRedGing",
            CAL => "PerioRedCAL",
            FURC => "PerioRedFurc",
            _ => "PerioRedMob",
        };
        let mut val: i64 = self.db.pref(name)?.and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        if up {
            val += 1;
        } else {
            if val == 0 {
                return Ok(());
            }
            val -= 1;
        }
        self.db.execute(&format!("UPDATE preference SET ValueString='{val}' WHERE PrefName='{name}'"), ())?;
        v.chart.red = self.perio_red()?;
        v.red_changed = true;
        let i = [PROB, MGJ, GING, CAL, FURC, MOB].iter().position(|x| *x == seq).unwrap_or(5);
        v.count_text[i] = v.chart.count_teeth(seq).len().to_string();
        Ok(())
    }

    /// FormPerio_Closing: the notes, the measurements, and the user's two choices saved.
    pub fn perio_close(&mut self, v: &mut PerioView) -> Result<Option<String>> {
        if let Some(e) = v.exam.clone() {
            let mut n = e.clone();
            n.note = v.notes.clone();
            self.db.update(&n, &e)?;
            v.exam = Some(n);
        }
        let msg = if v.chart.idx_exam != -1 { self.perio_save_exam(v)? } else { None };
        let user = self.user.user_num;
        let cur = if v.chart.show_current_only { "1" } else { "0" };
        let mut signals = 0;
        if v.red_changed {
            for t in [InvalidType::Defs, InvalidType::Prefs] {
                let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
                self.db.insert(&mut sig)?;
            }
        }
        let mut changed;
        match v.user_pref_current.clone() {
            None => {
                let mut p = UserOdPref { user_num: user, fkey_type: UserOdFkeyType::PerioCurrentExamOnly, value_string: cur.into(), ..Default::default() };
                self.db.insert(&mut p)?;
                changed = true;
            }
            Some(p) => {
                let mut n = p.clone();
                n.value_string = cur.into();
                changed = self.db.update(&n, &p)?;
            }
        }
        if changed {
            signals += 1;
        }
        let adv = if v.chart.advance == Advance::FacialsFirst { "1" } else { "0" };
        match self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (user, UserOdFkeyType::PerioAutoAdvanceFacialsFirst.0))?.into_iter().next() {
            None => {
                let mut p = UserOdPref { user_num: user, fkey_type: UserOdFkeyType::PerioAutoAdvanceFacialsFirst, value_string: adv.into(), ..Default::default() };
                self.db.insert(&mut p)?;
                changed = true;
            }
            Some(p) => {
                let mut n = p.clone();
                n.value_string = adv.into();
                changed = self.db.update(&n, &p)?;
            }
        }
        if changed {
            signals += 1;
        }
        for _ in 0..signals {
            let mut sig = Signalod { i_type: InvalidType::UserOdPrefs, f_key: self.user.user_num, f_key_type: "UserOd".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(msg)
    }
}
