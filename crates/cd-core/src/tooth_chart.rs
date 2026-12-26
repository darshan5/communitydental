//! The graphical tooth chart's state (ControlChart.FillToothChart and DrawProcGraphics in 24.3, with the
//! ToothChartWrapper/ToothGraphic rules of its OpenGL chart): which teeth show, how they are moved, and how each
//! procedure paints them. The drawing itself is the app's.

use std::collections::BTreeMap;

use cd_model::*;

use crate::prog_notes::ProgRow;
use crate::{Result, Session};

/// ToothGroupType: the parts of a tooth model that are colored separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Enamel,
    Cementum,
    M,
    O,
    D,
    B,
    L,
    F,
    I,
    V,
    Buildup,
    EnamelF,
    DF,
    MF,
    IF,
    Implant,
    Canals,
    None,
}

impl Group {
    /// The group a model's "g cube1_..." line names.
    pub fn from_obj(name: &str) -> Group {
        match name {
            "g cube1_Cementum" => Group::Cementum,
            "g cube1_Enamel2" => Group::Enamel,
            "g cube1_M" => Group::M,
            "g cube1_D" => Group::D,
            "g cube1_F" => Group::F,
            "g cube1_I" => Group::I,
            "g cube1_L" => Group::L,
            "g cube1_V" => Group::V,
            "g cube1_B" => Group::B,
            "g cube1_O" => Group::O,
            "g cube1_Canals" => Group::Canals,
            "g cube1_Buildup" => Group::Buildup,
            "g cube1_Implant" => Group::Implant,
            "g cube1_EnamelF" => Group::EnamelF,
            "g cube1_DF" => Group::DF,
            "g cube1_MF" => Group::MF,
            "g cube1_IF" => Group::IF,
            _ => Group::None,
        }
    }
}

/// ARGB as 24.3 stores colors.
pub type Argb = i32;

const ENAMEL: Argb = argb(255, 250, 250, 240);
const CEMENTUM: Argb = argb(255, 250, 245, 223);

const fn argb(a: u8, r: u8, g: u8, b: u8) -> Argb {
    ((a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32) as i32
}

/// ToothGraphic: one tooth's state.
#[derive(Clone, Debug)]
pub struct ToothState {
    pub id: String,
    pub visible: bool,
    pub hide_number: bool,
    pub show_primary_letter: bool,
    pub rotate: f32,
    pub tip_m: f32,
    pub tip_b: f32,
    pub shift_m: f32,
    pub shift_o: f32,
    pub shift_b: f32,
    /// Per group: paint color and visibility (groups not listed keep the defaults).
    pub colors: BTreeMap<Group, (Argb, bool)>,
    pub is_crown: bool,
    pub is_pontic: bool,
    pub is_implant: bool,
    pub color_implant: Argb,
    pub is_rct: bool,
    pub color_rct: Argb,
    pub big_x: Option<Argb>,
    pub is_sealant: bool,
    pub color_sealant: Argb,
    pub watch: Option<Argb>,
}

impl ToothState {
    fn new(id: &str) -> ToothState {
        ToothState {
            id: id.into(),
            visible: !is_primary(id),
            hide_number: false,
            show_primary_letter: false,
            rotate: 0.0,
            tip_m: 0.0,
            tip_b: 0.0,
            shift_m: 0.0,
            shift_o: 0.0,
            shift_b: 0.0,
            colors: BTreeMap::new(),
            is_crown: false,
            is_pontic: false,
            is_implant: false,
            color_implant: 0,
            is_rct: false,
            color_rct: 0,
            big_x: None,
            is_sealant: false,
            color_sealant: 0,
            watch: None,
        }
    }

    /// A group's paint color and visibility (SetDefaultColors when untouched).
    pub fn group(&self, g: Group) -> (Argb, bool) {
        if let Some(c) = self.colors.get(&g) {
            return *c;
        }
        let color = if g == Group::Cementum { CEMENTUM } else { ENAMEL };
        (color, !matches!(g, Group::Canals | Group::Buildup))
    }

    fn set_color(&mut self, g: Group, c: Argb) {
        let vis = self.group(g).1;
        self.colors.insert(g, (c, vis));
    }

    fn set_visible(&mut self, g: Group, v: bool) {
        let c = self.group(g).0;
        self.colors.insert(g, (c, v));
    }

    /// ToothGraphic.SetSurfaceColors.
    fn set_surfaces(&mut self, surfaces: &str, c: Argb) {
        for ch in surfaces.chars() {
            match ch {
                'M' => {
                    self.set_color(Group::M, c);
                    self.set_color(Group::MF, c);
                }
                'O' => self.set_color(Group::O, c),
                'D' => {
                    self.set_color(Group::D, c);
                    self.set_color(Group::DF, c);
                }
                'B' => self.set_color(Group::B, c),
                'L' => self.set_color(Group::L, c),
                'V' => self.set_color(Group::V, c),
                'I' => {
                    self.set_color(Group::I, c);
                    self.set_color(Group::IF, c);
                }
                'F' => self.set_color(Group::F, c),
                _ => {}
            }
        }
    }
}

/// ToothChartData as the chart draws it.
#[derive(Clone, Debug)]
pub struct ToothChartState {
    /// 1-32 and A-T, by ID.
    pub teeth: BTreeMap<String, ToothState>,
    pub color_background: Argb,
    pub color_text: Argb,
    pub color_text_highlight: Argb,
    pub color_back_highlight: Argb,
    /// UseInternationalToothNumbers: 0 Universal, 1 FDI, 2 Haderup, 3 Palmer.
    pub nomenclature: i64,
    /// Drawing segments: color and points in pixels of the original 410 by 307 chart.
    pub drawings: Vec<(Argb, Vec<(f32, f32)>)>,
}

const UNIVERSAL: [&str; 52] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "32", "31", "30", "29", "28", "27", "26", "25", "24", "23", "22", "21", "20", "19", "18", "17", "A", "B", "C", "D", "E", "F",
    "G", "H", "I", "J", "T", "S", "R", "Q", "P", "O", "N", "M", "L", "K",
];
const FDI: [&str; 52] = [
    "18", "17", "16", "15", "14", "13", "12", "11", "21", "22", "23", "24", "25", "26", "27", "28", "48", "47", "46", "45", "44", "43", "42", "41", "31", "32", "33", "34", "35", "36", "37", "38", "55", "54",
    "53", "52", "51", "61", "62", "63", "64", "65", "85", "84", "83", "82", "81", "71", "72", "73", "74", "75",
];
const HADERUP: [&str; 52] = [
    "8+", "7+", "6+", "5+", "4+", "3+", "2+", "1+", "+1", "+2", "+3", "+4", "+5", "+6", "+7", "+8", "8-", "7-", "6-", "5-", "4-", "3-", "2-", "1-", "-1", "-2", "-3", "-4", "-5", "-6", "-7", "-8", "A", "B",
    "C", "D", "E", "F", "G", "H", "I", "J", "T", "S", "R", "Q", "P", "O", "N", "M", "L", "K",
];
const PALMER_SIMPLE: [&str; 52] = [
    "8", "7", "6", "5", "4", "3", "2", "1", "1", "2", "3", "4", "5", "6", "7", "8", "8", "7", "6", "5", "4", "3", "2", "1", "1", "2", "3", "4", "5", "6", "7", "8", "E", "D", "C", "B", "A", "A", "B", "C",
    "D", "E", "E", "D", "C", "B", "A", "A", "B", "C", "D", "E",
];

const PALMER: [&str; 52] = [
    "UR8", "UR7", "UR6", "UR5", "UR4", "UR3", "UR2", "UR1", "UL1", "UL2", "UL3", "UL4", "UL5", "UL6", "UL7", "UL8", "LR8", "LR7", "LR6", "LR5", "LR4", "LR3", "LR2", "LR1", "LL1", "LL2", "LL3",
    "LL4", "LL5", "LL6", "LL7", "LL8", "URE", "URD", "URC", "URB", "URA", "ULA", "ULB", "ULC", "ULD", "ULE", "LRE", "LRD", "LRC", "LRB", "LRA", "LLA", "LLB", "LLC", "LLD", "LLE",
];

/// Tooth.IsValidEntry: a tooth number as typed in the office's numbering (0 Universal, 1 FDI, 2 Haderup, 3 Palmer).
pub fn is_valid_entry(label: &str, nomenclature: i64) -> bool {
    match nomenclature {
        0 => crate::chart_entry::is_valid_tooth(label),
        1 => {
            let b = label.as_bytes();
            if b.len() == 2 && b.iter().all(|c| c.is_ascii_digit()) {
                let (x, y) = (b[0] - b'0', b[1] - b'0');
                if (1..=4).contains(&x) && (1..=8).contains(&y) || (5..=8).contains(&x) && (1..=5).contains(&y) {
                    return true;
                }
            }
            label == "99"
        }
        2 => !label.is_empty() && HADERUP.contains(&label),
        _ => !label.is_empty() && PALMER.contains(&label),
    }
}

/// Tooth.Parse: a valid entry in the office's numbering as the database keeps it (Universal).
pub fn parse_entry(label: &str, nomenclature: i64) -> String {
    let i = match nomenclature {
        0 => return label.to_string(),
        1 if label == "99" => return "51".into(),
        1 => FDI.iter().position(|x| *x == label),
        2 => HADERUP.iter().position(|x| *x == label),
        _ => PALMER.iter().position(|x| *x == label),
    };
    UNIVERSAL[i.unwrap_or(0)].to_string()
}

/// Tooth.Display: a tooth number in the office's numbering (0 Universal, 1 FDI, 2 Haderup, 3 Palmer). Unknown teeth
/// show "-", except FDI's supernumerary 51, which is "99".
pub fn display(id: &str, nomenclature: i64) -> String {
    if id.is_empty() {
        return String::new();
    }
    if nomenclature == 0 {
        return id.to_string();
    }
    let Some(i) = UNIVERSAL.iter().position(|x| *x == id) else {
        return if nomenclature == 1 && id == "51" { "99".into() } else { "-".into() };
    };
    match nomenclature {
        1 => FDI[i].into(),
        2 => HADERUP[i].into(),
        3 => PALMER[i].into(),
        _ => "-".into(),
    }
}

/// Tooth.GetSextant: a sextant's label in the office's numbering (FDI uses 03-08; others as stored).
pub fn sextant(surf: &str, nomenclature: i64) -> String {
    if nomenclature != 1 {
        return surf.to_string();
    }
    match surf {
        "1" => "03",
        "2" => "04",
        "3" => "05",
        "4" => "06",
        "5" => "07",
        "6" => "08",
        _ => "00",
    }
    .into()
}

/// Tooth.DisplayGraphic: a tooth's label on the chart in the office's numbering.
pub fn display_graphic(id: &str, nomenclature: i64) -> String {
    if id.is_empty() {
        return String::new();
    }
    if nomenclature == 0 {
        return id.to_string();
    }
    let Some(i) = UNIVERSAL.iter().position(|x| *x == id) else { return "-".into() };
    match nomenclature {
        1 => FDI[i].into(),
        2 => HADERUP[i].into(),
        3 => PALMER_SIMPLE[i].into(),
        _ => "-".into(),
    }
}

pub fn is_primary(id: &str) -> bool {
    id.len() == 1 && id.chars().next().is_some_and(|c| ('A'..='T').contains(&c))
}

/// Tooth.PermToPri / PriToPerm.
pub fn perm_to_pri(id: &str) -> String {
    let n: i32 = id.parse().unwrap_or(0);
    let c = match n {
        4..=13 => (b'A' + (n - 4) as u8) as char,
        20..=29 => (b'K' + (n - 20) as u8) as char,
        _ => return String::new(),
    };
    c.to_string()
}

pub fn pri_to_perm(id: &str) -> String {
    let Some(c) = id.chars().next().filter(|_| is_primary(id)) else { return String::new() };
    let i = c as i32 - 'A' as i32;
    if i < 10 { (4 + i).to_string() } else { (20 + i - 10).to_string() }
}

/// Tooth.ToInt: primary teeth count as the permanent tooth under them.
pub fn to_int(id: &str) -> i32 {
    if is_primary(id) {
        return pri_to_perm(id).parse().unwrap_or(-1);
    }
    id.parse().unwrap_or(-1)
}

pub fn is_maxillary(id: &str) -> bool {
    let n = to_int(id);
    (1..=16).contains(&n)
}

pub fn is_anterior(id: &str) -> bool {
    let n = to_int(id);
    (6..=11).contains(&n) || (22..=27).contains(&n)
}

/// ToothGraphic.IsRight: 1-8 and 25-32.
pub fn is_right(id: &str) -> bool {
    let n = to_int(id);
    (1..=8).contains(&n) || (25..=32).contains(&n)
}

/// Tooth.FromOrdinal: 1-32, then A-J, then K-T.
pub fn from_ordinal(i: i32) -> String {
    if i < 33 {
        i.to_string()
    } else if i < 43 {
        perm_to_pri(&(i - 29).to_string())
    } else {
        perm_to_pri(&(i - 23).to_string())
    }
}

impl ToothChartState {
    fn tooth(&mut self, id: &str) -> Option<&mut ToothState> {
        self.teeth.get_mut(id)
    }

    /// The tooth initials other than primary: missing, hidden, movements and drawings.
    fn apply_initials(&mut self, initials: &[ToothInitial]) {
    for ti in initials {
        let id = ti.tooth_num.as_str();
        match ti.initial_type {
            ToothInitialType::Missing => {
                if let Some(t) = self.tooth(id) {
                    t.visible = false;
                }
            }
            ToothInitialType::Hidden => {
                if let Some(t) = self.tooth(id) {
                    t.visible = false;
                    t.hide_number = true;
                }
            }
            ToothInitialType::Rotate => self.tooth(id).into_iter().for_each(|t| t.rotate += ti.movement),
            ToothInitialType::TipM => self.tooth(id).into_iter().for_each(|t| t.tip_m += ti.movement),
            ToothInitialType::TipB => self.tooth(id).into_iter().for_each(|t| t.tip_b += ti.movement),
            ToothInitialType::ShiftM => self.tooth(id).into_iter().for_each(|t| t.shift_m += ti.movement),
            ToothInitialType::ShiftO => self.tooth(id).into_iter().for_each(|t| t.shift_o += ti.movement),
            ToothInitialType::ShiftB => self.tooth(id).into_iter().for_each(|t| t.shift_b += ti.movement),
            ToothInitialType::Drawing => {
                // DrawingSegment: "x,y;x,y;..." in pixels of the original 410 by 307 chart.
                let pts: Vec<(f32, f32)> = ti
                    .drawing_segment
                    .split(';')
                    .filter_map(|p| {
                        let (x, y) = p.split_once(',')?;
                        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
                    })
                    .collect();
                if !self.drawings.iter().any(|(_, d)| *d == pts) {
                    self.drawings.push((ti.color_draw, pts));
                }
            }
            _ => {}
        }
    }
    }

    /// ToothChartWrapper.SetPrimary.
    fn set_primary(&mut self, id: &str) {
        if is_primary(id) || !self.teeth.contains_key(id) {
            return;
        }
        if let Some(t) = self.tooth(id) {
            t.shift_o -= 12.0;
        }
        let pri = perm_to_pri(id);
        if self.teeth.contains_key(&pri) {
            if let Some(p) = self.tooth(&pri) {
                p.visible = true;
            }
            if let Some(t) = self.tooth(id) {
                t.show_primary_letter = true;
            }
        }
        let shift = |s: &mut ToothChartState, t: &str, d: f32| {
            if let Some(x) = s.tooth(t) {
                x.shift_m += d;
            }
        };
        match id {
            "21" => shift(self, "J", 0.5),
            "28" => shift(self, "S", 0.5),
            "4" => {
                shift(self, "A", -0.5);
                for t in ["1", "2", "3"] {
                    shift(self, t, -1.0);
                }
            }
            "13" => {
                shift(self, "J", -0.5);
                for t in ["14", "15", "16"] {
                    shift(self, t, -1.0);
                }
            }
            "20" => {
                shift(self, "K", -1.2);
                for t in ["17", "18", "19"] {
                    shift(self, t, -2.3);
                }
            }
            "29" => {
                shift(self, "T", -1.2);
                for t in ["30", "31", "32"] {
                    shift(self, t, -2.3);
                }
            }
            _ => {}
        }
    }

    /// SetCrown and SetPontic: the whole crown painted (the root hidden when the tooth isn't showing).
    fn set_crown(&mut self, id: &str, c: Argb, pontic: bool) {
        let Some(t) = self.tooth(id) else { return };
        if pontic {
            t.is_pontic = true;
        } else {
            t.is_crown = true;
        }
        if !t.visible {
            t.set_visible(Group::Cementum, false);
        }
        t.set_surfaces("MODBLFIV", c);
        t.set_color(Group::Enamel, c);
        t.set_color(Group::EnamelF, c);
    }
}

impl Session {
    /// The chart for a patient: tooth initials (primary, missing, hidden, movements, drawings) and the procedures among
    /// the progress-note rows shown (FillToothChart with the slider at today).
    pub fn tooth_chart_state(&mut self, pat_num: i64, rows: &[ProgRow]) -> Result<ToothChartState> {
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ChartGraphicColors.0,))?;
        let all_defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ChartGraphicColors.0,))?;
        let dc = |i: usize| all_defs.get(i).map_or(0, |d| d.item_color);
        let mut st = ToothChartState {
            teeth: BTreeMap::new(),
            color_background: dc(10),
            color_text: dc(11),
            color_text_highlight: dc(12),
            color_back_highlight: dc(13),
            nomenclature: self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0),
            drawings: vec![],
        };
        for i in 1..=52 {
            let id = from_ordinal(i);
            st.teeth.insert(id.clone(), ToothState::new(&id));
        }
        let initials = self.db.select::<ToothInitial>("WHERE PatNum = ?", (pat_num,))?;
        for ti in initials.iter().filter(|t| t.initial_type == ToothInitialType::Primary) {
            st.set_primary(&ti.tooth_num);
        }
        let today = self.today();
        let codes: std::collections::HashMap<String, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.proc_code.clone(), c)).collect();
        // The procedure rows shown, through ShouldRowShowGraphical with the slider at today.
        let parse = |t: &str| crate::format::parse_short_date(t);
        let mut graphical: Vec<(ProgRow, ProcStat)> = vec![];
        let mut skipped: Vec<ProgRow> = vec![];
        for r in rows.iter().filter(|r| r.proc_num != 0) {
            let Some(stat) = r.proc_status else { continue };
            let (Some(tp), Some(done)) = (parse(&r.date_tp), parse(&r.date_entry_c)) else { continue };
            if today < tp {
                skipped.push(r.clone());
                continue;
            }
            if !matches!(stat, ProcStat::C | ProcStat::TP) && today < done {
                skipped.push(r.clone());
                continue;
            }
            let shown = if stat == ProcStat::C && today < done && today >= tp { ProcStat::TP } else { stat };
            graphical.push((r.clone(), shown));
        }
        // Missing teeth from extractions not shown yet come back.
        let mut initials_copy = initials.clone();
        for r in &skipped {
            if !matches!(r.proc_status, Some(ProcStat::C) | Some(ProcStat::EO) | Some(ProcStat::EC)) {
                continue;
            }
            if codes.get(&r.proc_code).is_some_and(|c| c.paint_type == ToothPaintingType::Extraction) {
                initials_copy.retain(|t| !(t.initial_type == ToothInitialType::Missing && t.tooth_num == r.raw_tooth));
            }
        }
        st.apply_initials(&initials_copy);
        let procs: Vec<PaintProc> = graphical
            .iter()
            .map(|(r, stat)| PaintProc { code: r.proc_code.clone(), stat: *stat, tooth: r.raw_tooth.clone(), surf: r.surf_raw.clone(), tooth_range: r.tooth_range.clone(), hide_graphics: r.hide_graphics })
            .collect();
        paint_procs(&mut st, &procs, &codes, &defs, &initials_copy, false);
        Ok(st)
    }
}

impl Session {
    /// The chart a sheet prints (SheetPrinting.GetToothChartHelper): the tooth initials, then the procedures given
    /// (already filtered and sorted) painted as SheetPrinting.DrawProcsGraphics paints them; the sheet's colors.
    pub fn tooth_chart_sheet_state(&mut self, pat_num: i64, procs: &[PaintProc]) -> Result<ToothChartState> {
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ChartGraphicColors.0,))?;
        let all_defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ChartGraphicColors.0,))?;
        let dc = |i: usize| all_defs.get(i).map_or(0, |d| d.item_color);
        let mut st = ToothChartState {
            teeth: BTreeMap::new(),
            color_background: dc(14),
            color_text: dc(15),
            color_text_highlight: dc(12),
            color_back_highlight: dc(13),
            nomenclature: self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0),
            drawings: vec![],
        };
        for i in 1..=52 {
            let id = from_ordinal(i);
            st.teeth.insert(id.clone(), ToothState::new(&id));
        }
        let initials = if pat_num == 0 { vec![] } else { self.db.select::<ToothInitial>("WHERE PatNum = ?", (pat_num,))? };
        for ti in initials.iter().filter(|t| t.initial_type == ToothInitialType::Primary) {
            st.set_primary(&ti.tooth_num);
        }
        st.apply_initials(&initials);
        let codes: std::collections::HashMap<String, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.proc_code.clone(), c)).collect();
        paint_procs(&mut st, procs, &codes, &defs, &initials, true);
        Ok(st)
    }
}

/// A procedure as the chart paints it (raw database values).
#[derive(Clone, Debug)]
pub struct PaintProc {
    pub code: String,
    pub stat: ProcStat,
    pub tooth: String,
    pub surf: String,
    pub tooth_range: String,
    pub hide_graphics: bool,
}

/// DrawProcGraphics (the Chart module's; with `sheet`, SheetPrinting.DrawProcsGraphics, which doesn't skip procedures
/// without painting or for the whole mouth). The tooth color by provider preference is off unless the user has it.
fn paint_procs(st: &mut ToothChartState, procs: &[PaintProc], codes: &std::collections::HashMap<String, ProcedureCode>, defs: &[Def], initials: &[ToothInitial], sheet: bool) {
    let short = |i: usize| defs.get(i).map_or(0, |d| d.item_color);
let missing_or_hidden = |id: &str| initials.iter().any(|t| t.tooth_num == id && matches!(t.initial_type, ToothInitialType::Missing | ToothInitialType::Hidden));
    // DrawProcGraphics (the tooth color by provider preference is off unless the user has it).
    for r in procs {
        let stat = r.stat;
        if r.hide_graphics {
            continue;
        }
        let Some(code) = codes.get(&r.code) else { continue };
        if !sheet && (code.paint_type == ToothPaintingType::None || code.treat_area == TreatmentArea::Mouth) {
            continue;
        }
        if code.paint_type == ToothPaintingType::Extraction && matches!(stat, ProcStat::C | ProcStat::EC | ProcStat::EO) {
            continue;
        }
        // ToothChartRelay.GetToothColors.
        let (dark, light) = if code.graphic_color != 0 && stat != ProcStat::TPi {
            (code.graphic_color, code.graphic_color)
        } else {
            match stat {
                ProcStat::C => (short(1), short(6)),
                ProcStat::TP => (short(0), short(5)),
                ProcStat::EC => (short(2), short(7)),
                ProcStat::EO => (short(3), short(8)),
                ProcStat::R => (short(4), short(9)),
                ProcStat::Cn => (short(16), short(17)),
                _ => (-1, -1),
            }
        };
        let tooth = r.tooth.as_str();
        let range: Vec<String> = r.tooth_range.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let surf = r.surf.as_str();
        match code.paint_type {
            ToothPaintingType::BridgeDark | ToothPaintingType::BridgeLight => {
                let c = if code.paint_type == ToothPaintingType::BridgeDark { dark } else { light };
                let p = missing_or_hidden(tooth);
                st.set_crown(tooth, c, p);
            }
            ToothPaintingType::CrownDark => st.set_crown(tooth, dark, false),
            ToothPaintingType::CrownLight => st.set_crown(tooth, light, false),
            ToothPaintingType::DentureDark | ToothPaintingType::DentureLight => {
                let c = if code.paint_type == ToothPaintingType::DentureDark { dark } else { light };
                let teeth: Vec<String> = match surf {
                    "U" => (2..16).map(|t| t.to_string()).collect(),
                    "L" => (18..32).map(|t| t.to_string()).collect(),
                    _ => r.tooth_range.split(',').map(|x| x.to_string()).collect(),
                };
                for t in teeth {
                    let p = missing_or_hidden(&t);
                    st.set_crown(&t, c, p);
                }
            }
            ToothPaintingType::Extraction => {
                if let Some(t) = st.tooth(tooth) {
                    t.big_x = Some(dark);
                }
            }
            ToothPaintingType::FillingDark => {
                if let Some(t) = st.tooth(tooth) {
                    t.set_surfaces(surf, dark);
                }
            }
            ToothPaintingType::FillingLight => {
                if let Some(t) = st.tooth(tooth) {
                    t.set_surfaces(surf, light);
                }
            }
            ToothPaintingType::Implant => {
                if let Some(t) = st.tooth(tooth) {
                    t.is_implant = true;
                    t.color_implant = dark;
                }
            }
            ToothPaintingType::PostBU => {
                if let Some(t) = st.tooth(tooth) {
                    t.set_visible(Group::Buildup, true);
                    t.set_color(Group::Buildup, dark);
                }
            }
            ToothPaintingType::RCT => {
                if let Some(t) = st.tooth(tooth) {
                    t.is_rct = true;
                    t.color_rct = dark;
                }
            }
            ToothPaintingType::Sealant => {
                if let Some(t) = st.tooth(tooth) {
                    t.is_sealant = true;
                    t.color_sealant = dark;
                }
            }
            // The OpenGL chart shows text only for a watch ("W"); retained roots and space maintainers not at all.
            ToothPaintingType::Text => {
                if code.paint_text == "W" {
                    if let Some(t) = st.tooth(tooth) {
                        t.watch = Some(dark);
                    }
                }
            }
            ToothPaintingType::Veneer => {
                if let Some(t) = st.tooth(tooth) {
                    t.set_surfaces("BFV", light);
                    for g in [Group::EnamelF, Group::DF, Group::MF, Group::IF] {
                        t.set_color(g, light);
                    }
                }
            }
            _ => {}
        }
        let _ = &range;
    }
}
