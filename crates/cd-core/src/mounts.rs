//! Mounts: Setup > Mounts (FormMountDefs, FormMountDefEdit with its layout drawing, FormMountDefGenerate,
//! FormMountItemDefEdit) and mounts in the Images module (Mounts.CreateMountFromDef from Mount / Acquire,
//! FrmMountEdit, FrmMountItemEdit, a copied document pasted into an empty item, Unmount and the unmounted area's
//! remount, dragging an image onto another item), a mount's own layout and the Adjust drag (see more.rs). Acquiring
//! from devices is not built.
mod more;
mod print;
pub use more::*;
pub use print::*;
use crate::images::{parse_tooth_range, ImagesView};
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// Color.Black / White / Transparent as 24.3 stores them (ToArgb).
pub const BLACK: i32 = -16777216;
pub const WHITE: i32 = -1;
pub const TRANSPARENT: i32 = 0x00FF_FFFF;

/// FormMountDefs.
#[derive(Clone, Debug, Default)]
pub struct MountDefsView {
    pub defs: Vec<MountDef>,
    pub changed: bool,
}

/// FormMountDefEdit's boxes and its items.
#[derive(Clone, Debug, Default)]
pub struct MountDefEdit {
    pub def: MountDef,
    pub is_new: bool,
    pub items: Vec<MountItemDef>,
    pub description: String,
    pub default_cat: i64,
    pub width: String,
    pub height: String,
    pub color_back: i32,
    pub color_fore: i32,
    pub color_text_back: i32,
    pub transparent: bool,
    pub flip_on_acquire: bool,
    pub adj_mode_after_series: bool,
    pub units: String,
    pub scale: String,
    pub decimals: String,
    pub warning: bool,
    /// Index within `items` (not the item order); -1 for none.
    pub selected: i32,
    pub reordering: bool,
    pub reorder_index: i32,
}

/// The kinds FormMountDefGenerate offers, in its list's order.
pub const GENERATE_KINDS: [&str; 7] = ["FMX with horiz BW", "FMX with vert BW", "4BW horiz", "4BW vert", "Comparison (2 side by side)", "Blank", "Photo Grid"];

/// FormMountDefGenerate's boxes.
#[derive(Clone, Debug)]
pub struct Generate {
    pub kind: usize,
    pub width: String,
    pub height: String,
    pub columns: String,
    pub rows: String,
}
impl Default for Generate {
    fn default() -> Self {
        Generate { kind: 0, width: "1700".into(), height: "1300".into(), columns: String::new(), rows: String::new() }
    }
}

/// The result of a step that may stop on 24.3's OK/Cancel question.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Done,
    Ask(&'static str),
}

/// FormMountItemDefEdit / FrmMountItemEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct ItemBoxes {
    pub xpos: String,
    pub ypos: String,
    pub width: String,
    pub height: String,
    pub rotate: String,
    pub teeth: String,
    pub text_showing: String,
    pub font_size: String,
}

/// FrmMountEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct MountEdit {
    pub mount: Mount,
    pub category: i32,
    pub date: String,
    pub time: String,
    pub prov_num: i64,
    pub description: String,
    pub note: String,
    pub color_back: i32,
    pub color_fore: i32,
    pub color_text_back: i32,
    pub transparent: bool,
    pub flip_on_acquire: bool,
    pub adj_mode_after_series: bool,
    /// The visible image categories the list shows.
    pub categories: Vec<Def>,
}

/// ValidNum: blank is 0; otherwise a whole number within the range.
fn valid_int(text: &str, min: i64, max: i64) -> Option<i32> {
    let t = text.trim();
    if t.is_empty() {
        return if min <= 0 && 0 <= max { Some(0) } else { None };
    }
    let n: i64 = t.parse().ok()?;
    (min..=max).contains(&n).then_some(n as i32)
}

/// ValidDouble within a range; blank is 0.
fn valid_double(text: &str, min: f64, max: f64) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    let n: f64 = t.parse().ok()?;
    (n >= min && n <= max).then_some(n)
}

/// float.ToString() (7 significant digits, no trailing zeros, as .NET Framework writes a float).
pub fn float_text(v: f32) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.fract() == 0.0 && v.abs() < 1e7 {
        return format!("{}", v as i64);
    }
    let mut s = format!("{:.*e}", 6, v);
    // Back to positional when the exponent is small.
    if let Some((m, e)) = s.split_once('e') {
        let e: i32 = e.parse().unwrap_or(0);
        if (-5..7).contains(&e) {
            let digits = (6 - e).max(0) as usize;
            s = format!("{:.*}", digits, v);
            if s.contains('.') {
                s = s.trim_end_matches('0').trim_end_matches('.').to_string();
            }
        } else {
            let m = m.trim_end_matches('0').trim_end_matches('.');
            s = format!("{m}E{}{:02}", if e < 0 { "-" } else { "+" }, e.abs());
        }
    }
    s
}

/// MountDefs.SetScale.
pub fn set_scale(scale: f32, decimals: i32, units: &str) -> String {
    let mut s = format!("{} {}", float_text(scale), decimals);
    if !units.is_empty() {
        s += &format!(" {units}");
    }
    s
}

/// MountDefs.GetScale / GetDecimals / GetScaleUnits.
pub fn get_scale(v: &str) -> f32 {
    v.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0.0)
}
pub fn get_decimals(v: &str) -> i32 {
    v.split(' ').nth(1).and_then(|x| x.parse().ok()).unwrap_or(0)
}
pub fn get_units(v: &str) -> String {
    let p: Vec<&str> = v.split(' ').collect();
    if p.len() == 3 {
        p[2].to_string()
    } else {
        String::new()
    }
}

/// The item text FormMountDefEdit draws for a numbered item.
pub fn item_label(it: &MountItemDef) -> String {
    format!("#{}\r\nPos: {}, {}\r\nSize: {} x {}\r\nRot: {}\r\nTeeth: {}", it.item_order, it.xpos, it.ypos, it.width, it.height, it.rotate_on_acquire, it.tooth_numbers)
}

impl Session {
    fn tooth_buts_signal(&mut self) -> Result<()> {
        crate::setup_provs::signal(self, InvalidType::ToolButsAndMounts)
    }

    // ---------------------------------------------------------------- Setup > Mounts

    /// menuItemMounts_Click: Setup permission; FormMountDefs_Load.
    pub fn mount_defs_open(&mut self) -> Result<MountDefsView> {
        self.require(EnumPermType::Setup)?;
        let mut v = MountDefsView::default();
        self.mount_defs_fill(&mut v)?;
        Ok(v)
    }

    /// FillList: the defs by ItemOrder, renumbered 0.. where they are off.
    pub fn mount_defs_fill(&mut self, v: &mut MountDefsView) -> Result<()> {
        v.defs = self.db.select::<MountDef>("ORDER BY ItemOrder", ())?;
        for i in 0..v.defs.len() {
            if v.defs[i].item_order != i as i32 {
                let old = v.defs[i].clone();
                v.defs[i].item_order = i as i32;
                self.db.update(&v.defs[i], &old)?;
                v.changed = true;
            }
        }
        Ok(())
    }

    /// butAdd_Click: the new def is inserted at once, then edited (Generate first).
    pub fn mount_def_add(&mut self, v: &mut MountDefsView) -> Result<MountDefEdit> {
        let mut d = MountDef { description: "Mount".into(), width: 600, height: 400, ..Default::default() };
        if !v.defs.is_empty() {
            d.item_order = v.defs.len() as i32;
        }
        self.db.insert(&mut d)?;
        v.changed = true;
        self.mount_def_edit_open(d, true)
    }

    /// Double-click a def.
    pub fn mount_def_open(&mut self, v: &mut MountDefsView, idx: usize) -> Result<MountDefEdit> {
        v.changed = true;
        let d = v.defs[idx].clone();
        self.mount_def_edit_open(d, false)
    }

    /// butUp_Click / butDown_Click; gives the new selection.
    pub fn mount_def_move(&mut self, v: &mut MountDefsView, idx: usize, up: bool) -> Result<usize> {
        if (up && idx == 0) || (!up && idx + 1 >= v.defs.len()) {
            return Ok(idx);
        }
        let other = if up { idx - 1 } else { idx + 1 };
        let (a, b) = (v.defs[idx].clone(), v.defs[other].clone());
        let mut na = a.clone();
        let mut nb = b.clone();
        if up {
            na.item_order -= 1;
            nb.item_order += 1;
        } else {
            na.item_order += 1;
            nb.item_order -= 1;
        }
        self.db.update(&na, &a)?;
        self.db.update(&nb, &b)?;
        self.mount_defs_fill(v)?;
        v.changed = true;
        Ok(other)
    }

    /// FormMounts_FormClosing (the signal when changed) and the menu's "Mounts" Setup entry.
    pub fn mount_defs_close(&mut self, v: &MountDefsView) -> Result<()> {
        if v.changed {
            self.tooth_buts_signal()?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Mounts", 0)
    }

    /// FormMountDefEdit_Load (without the Generate window a new def opens with: see `mount_def_generate`).
    pub fn mount_def_edit_open(&mut self, d: MountDef, is_new: bool) -> Result<MountDefEdit> {
        let mut e = MountDefEdit { is_new, selected: -1, ..Default::default() };
        self.mount_def_edit_load(&mut e, d)?;
        Ok(e)
    }

    fn mount_def_edit_load(&mut self, e: &mut MountDefEdit, d: MountDef) -> Result<()> {
        e.description = d.description.clone();
        e.default_cat = d.default_cat;
        e.width = d.width.to_string();
        e.height = d.height.to_string();
        e.color_back = d.color_back;
        e.color_fore = d.color_fore;
        e.color_text_back = d.color_text_back;
        e.transparent = d.color_text_back == TRANSPARENT;
        if e.transparent {
            e.color_text_back = d.color_back;
        }
        e.flip_on_acquire = d.flip_on_acquire;
        e.adj_mode_after_series = d.adj_mode_after_series;
        e.units = get_units(&d.scale_value);
        e.scale = float_text(get_scale(&d.scale_value));
        e.decimals = get_decimals(&d.scale_value).to_string();
        e.def = d;
        self.mount_item_defs_fill(e)?;
        self.mount_def_warning(e);
        Ok(())
    }

    /// FillItems: numbered items renumbered 1.. in order, text items 0; resorted when anything changed.
    pub fn mount_item_defs_fill(&mut self, e: &mut MountDefEdit) -> Result<()> {
        e.items = self.db.select::<MountItemDef>("WHERE MountDefNum = ? ORDER BY ItemOrder", (e.def.mount_def_num,))?;
        let mut idx = 1;
        let mut changed = false;
        for i in 0..e.items.len() {
            let old = e.items[i].clone();
            if !e.items[i].text_showing.is_empty() {
                if e.items[i].item_order != 0 {
                    e.items[i].item_order = 0;
                    changed = true;
                    self.db.update(&e.items[i], &old)?;
                }
                continue;
            }
            if e.items[i].item_order != idx {
                e.items[i].item_order = idx;
                changed = true;
                self.db.update(&e.items[i], &old)?;
            }
            idx += 1;
        }
        if changed {
            // OrderBy is stable.
            e.items.sort_by_key(|x| x.item_order);
        }
        Ok(())
    }

    /// ShowWarning: an item starting past the mount's edge.
    pub fn mount_def_warning(&self, e: &mut MountDefEdit) {
        e.warning = e.items.iter().any(|it| it.xpos > e.def.width - 2 || it.ypos > e.def.height - 2);
    }

    /// textWidth_Validated / textHeight_Validated: a valid size is used for the layout (not saved).
    pub fn mount_def_size_typed(&self, e: &mut MountDefEdit) {
        if let Some(w) = valid_int(&e.width, 1, 20000) {
            e.def.width = w;
        }
        if let Some(h) = valid_int(&e.height, 1, 10000) {
            e.def.height = h;
        }
        let mut x = e.clone();
        self.mount_def_warning(&mut x);
        e.warning = x.warning;
    }

    /// FormMountDefGenerate's OK: the "Width should normally be greater than height" question (answer with
    /// `h_over_w_ok`), then the def's items replaced by the kind's layout. The def itself is not saved here.
    pub fn mount_def_generate(&mut self, e: &mut MountDefEdit, g: &Generate, h_over_w_ok: Option<bool>) -> Result<Asked> {
        let (Some(w), Some(h)) = (valid_int(&g.width, 1, 9000000), valid_int(&g.height, 1, 9000000)) else {
            return fail("Please fix data entry errors first.");
        };
        let min_grid = if g.kind == 6 { 1 } else { 0 };
        let cols = valid_int(&g.columns, min_grid, 255);
        let rows = valid_int(&g.rows, min_grid, 20);
        if g.kind == 6 {
            let (Some(c), Some(r)) = (cols, rows) else { return fail("Please fix data entry errors first.") };
            if c == 0 || r == 0 {
                return fail("Enter columns and rows");
            }
        }
        let rows = rows.unwrap_or(0);
        let cols = cols.unwrap_or(0);
        if h > w {
            match h_over_w_ok {
                None => return Ok(Asked::Ask("Width should normally be greater than height.  Continue anyway?")),
                Some(false) => return Ok(Asked::Ask("")),
                Some(true) => {}
            }
        }
        let m = e.def.mount_def_num;
        self.db.execute("DELETE FROM mountitemdef WHERE MountDefNum=?", (m,))?;
        let d = &mut e.def;
        let mut items: Vec<MountItemDef> = vec![];
        let add = |items: &mut Vec<MountItemDef>, order: i32, x: i32, y: i32, iw: i32, ih: i32, rot: i32, teeth: &str| {
            items.push(MountItemDef { mount_def_num: m, item_order: order, xpos: x, ypos: y, width: iw, height: ih, rotate_on_acquire: rot, tooth_numbers: teeth.into(), ..Default::default() });
        };
        let text = |items: &mut Vec<MountItemDef>, x: i32, y: i32, tw: i32, th: i32| {
            items.push(MountItemDef {
                mount_def_num: m,
                xpos: x,
                ypos: y,
                width: tw,
                height: th,
                text_showing: "Patient: [NameLF]\r\nPatNum: [PatNum]\r\nDate: [MountDate]\r\nProvider: [MountProv]\r\n".into(),
                font_size: 80.0,
                ..Default::default()
            });
        };
        let by_name = |s: &mut Session, name: &str| -> Result<i64> { Ok(s.image_cats(true)?.into_iter().find(|x| x.item_name == name).map(|x| x.def_num).unwrap_or(0)) };
        let dark = |d: &mut MountDef| {
            d.color_back = BLACK;
            d.color_fore = WHITE;
            d.color_text_back = BLACK;
        };
        let is_new = e.is_new;
        match g.kind {
            0 | 1 => {
                if is_new {
                    d.description = "FMX".into();
                }
                if d.default_cat == 0 {
                    let n = by_name(self, "FMXs")?;
                    e.def.default_cat = n;
                }
                let d = &mut e.def;
                d.width = w * 4 + h * 3;
                dark(d);
                if g.kind == 0 {
                    d.height = 3 * h;
                    add(&mut items, 1, 0, h, w, h, 0, "2,3,30,31");
                    add(&mut items, 2, w, h, w, h, 0, "4,5,28,29");
                    add(&mut items, 3, 3 * w + 3 * h, h, w, h, 180, "14,15,18,19");
                    add(&mut items, 4, 2 * w + 3 * h, h, w, h, 180, "12,13,20,21");
                    add(&mut items, 5, 0, 0, w, h, 0, "2,3");
                    add(&mut items, 6, w, 0, w, h, 0, "4,5");
                    add(&mut items, 7, 3 * w + 3 * h, 2 * h, w, h, 180, "18,19");
                    add(&mut items, 8, 2 * w + 3 * h, 2 * h, w, h, 180, "20,21");
                    add(&mut items, 9, 0, 2 * h, w, h, 0, "30,31");
                    add(&mut items, 10, w, 2 * h, w, h, 0, "28,29");
                    add(&mut items, 11, 3 * w + 3 * h, 0, w, h, 180, "14,15");
                    add(&mut items, 12, 2 * w + 3 * h, 0, w, h, 180, "12,13");
                    add(&mut items, 13, 2 * w, 0, h, w, 90, "6,7");
                    add(&mut items, 14, 2 * w + h, 0, h, w, 90, "8,9");
                    add(&mut items, 15, 2 * w + 2 * h, 0, h, w, 90, "10,11");
                    add(&mut items, 16, 2 * w, 3 * h - w, h, w, 270, "26,27");
                    add(&mut items, 17, 2 * w + h, 3 * h - w, h, w, 270, "24,25");
                    add(&mut items, 18, 2 * w + 2 * h, 3 * h - w, h, w, 270, "22,23");
                    text(&mut items, 2 * w + h, w, w, 3 * h - 2 * w);
                } else {
                    d.height = 2 * h + w;
                    let l = (w - h) / 2;
                    add(&mut items, 1, l, h, h, w, 90, "2,3,30,31");
                    add(&mut items, 2, w + l, h, h, w, 90, "4,5,28,29");
                    add(&mut items, 3, 3 * w + 3 * h + l, h, h, w, 90, "14,15,18,19");
                    add(&mut items, 4, 2 * w + 3 * h + l, h, h, w, 90, "12,13,20,21");
                    add(&mut items, 5, 0, 0, w, h, 0, "2,3");
                    add(&mut items, 6, w, 0, w, h, 0, "4,5");
                    add(&mut items, 7, 3 * w + 3 * h, h + w, w, h, 180, "18,19");
                    add(&mut items, 8, 2 * w + 3 * h, h + w, w, h, 180, "20,21");
                    add(&mut items, 9, 0, h + w, w, h, 0, "30,31");
                    add(&mut items, 10, w, h + w, w, h, 0, "28,29");
                    add(&mut items, 11, 3 * w + 3 * h, 0, w, h, 180, "14,15");
                    add(&mut items, 12, 2 * w + 3 * h, 0, w, h, 180, "12,13");
                    add(&mut items, 13, 2 * w, 0, h, w, 90, "6,7");
                    add(&mut items, 14, 2 * w + h, 0, h, w, 90, "8,9");
                    add(&mut items, 15, 2 * w + 2 * h, 0, h, w, 90, "10,11");
                    add(&mut items, 16, 2 * w, 2 * h, h, w, 270, "26,27");
                    add(&mut items, 17, 2 * w + h, 2 * h, h, w, 270, "24,25");
                    add(&mut items, 18, 2 * w + 2 * h, 2 * h, h, w, 270, "22,23");
                    text(&mut items, 2 * w + h, w, w, 2 * h - w);
                }
            }
            2 | 3 => {
                if is_new {
                    d.description = "4BW".into();
                }
                if d.default_cat == 0 {
                    let n = by_name(self, "BWs")?;
                    e.def.default_cat = n;
                }
                let d = &mut e.def;
                dark(d);
                if g.kind == 2 {
                    d.height = h;
                    d.width = w * 4;
                    add(&mut items, 1, 0, 0, w, h, 0, "2,3,30,31");
                    add(&mut items, 2, w, 0, w, h, 0, "4,5,28,29");
                    add(&mut items, 3, 3 * w, 0, w, h, 180, "14,15,18,19");
                    add(&mut items, 4, 2 * w, 0, w, h, 180, "12,13,20,21");
                } else {
                    d.height = w;
                    d.width = h * 5;
                    add(&mut items, 1, 0, 0, h, w, 0, "2,3,30,31");
                    add(&mut items, 2, h, 0, h, w, 0, "4,5,28,29");
                    add(&mut items, 3, 4 * h, 0, h, w, 180, "14,15,18,19");
                    add(&mut items, 4, 3 * h, 0, h, w, 180, "12,13,20,21");
                }
            }
            4 => {
                if is_new {
                    d.description = "Comparison".into();
                }
                d.height = h;
                d.width = w * 2;
                dark(d);
                add(&mut items, 1, 0, 0, w, h, 0, "");
                add(&mut items, 2, w, 0, w, h, 0, "");
            }
            5 => {
                if is_new {
                    d.description = "New Mount".into();
                }
                d.height = h;
                d.width = w;
                dark(d);
            }
            _ => {
                if is_new {
                    d.description = "Photos".into();
                }
                d.height = h * rows;
                d.width = w * cols;
                d.color_back = WHITE;
                d.color_fore = BLACK;
                d.color_text_back = WHITE;
                for c in 0..cols {
                    for r in 0..rows {
                        add(&mut items, cols * r + c, w * c, h * r, w, h, 0, "");
                    }
                }
            }
        }
        for mut it in items {
            self.db.insert(&mut it)?;
        }
        // The window shows the generated def (the boxes refilled from it, as Load and butGenerate do).
        let d = e.def.clone();
        if e.is_new {
            e.description = d.description.clone();
            e.default_cat = d.default_cat;
            e.color_fore = d.color_fore;
            e.color_text_back = d.color_text_back;
        }
        e.width = d.width.to_string();
        e.height = d.height.to_string();
        e.color_back = d.color_back;
        self.mount_item_defs_fill(e)?;
        self.mount_def_warning(e);
        Ok(Asked::Done)
    }

    /// FormMountDefEdit_Load when Generate is cancelled for a new def: the def is deleted and the window closes.
    pub fn mount_def_generate_cancelled(&mut self, e: &MountDefEdit) -> Result<()> {
        self.db.execute("DELETE FROM mountdef WHERE MountDefNum=?", (e.def.mount_def_num,))?;
        self.db.execute("DELETE FROM mountitemdef WHERE MountDefNum=?", (e.def.mount_def_num,))?;
        Ok(())
    }

    /// butAdd_Click: a new item inserted at once, slightly offset from 0,0, sized like the last item.
    pub fn mount_item_def_add(&mut self, e: &mut MountDefEdit) -> Result<()> {
        let mut it = MountItemDef { mount_def_num: e.def.mount_def_num, xpos: e.def.width / 25, ypos: -e.def.height / 25, width: e.def.width / 4, height: e.def.height / 4, item_order: 1, ..Default::default() };
        if let Some(last) = e.items.last() {
            it.width = last.width;
            it.height = last.height;
            it.item_order = e.items.len() as i32 + 1;
        }
        self.db.insert(&mut it)?;
        self.mount_item_defs_fill(e)
    }

    /// butUp_Click / butDown_Click on the selected item.
    pub fn mount_item_def_move(&mut self, e: &mut MountDefEdit, up: bool) -> Result<()> {
        if e.selected == -1 {
            return fail("Please select an item first.");
        }
        let i = e.selected as usize;
        if (up && i == 0) || (!up && i + 1 == e.items.len()) {
            return Ok(());
        }
        let o = if up { i - 1 } else { i + 1 };
        let (a, b) = (e.items[i].clone(), e.items[o].clone());
        let (mut na, mut nb) = (a.clone(), b.clone());
        if up {
            na.item_order -= 1;
            nb.item_order += 1;
        } else {
            na.item_order += 1;
            nb.item_order -= 1;
        }
        self.db.update(&na, &a)?;
        self.db.update(&nb, &b)?;
        self.mount_item_defs_fill(e)?;
        e.selected = o as i32;
        Ok(())
    }

    /// butReorder_Click after OK on "All orders will now be cleared.": every order 0, then clicks number them.
    pub fn mount_item_defs_reorder_start(&mut self, e: &mut MountDefEdit) -> Result<()> {
        e.selected = -1;
        for i in 0..e.items.len() {
            let old = e.items[i].clone();
            e.items[i].item_order = 0;
            self.db.update(&e.items[i], &old)?;
        }
        e.reordering = true;
        e.reorder_index = 1;
        Ok(())
    }

    /// butReorder_Click while reordering (Stop).
    pub fn mount_item_defs_reorder_stop(&mut self, e: &mut MountDefEdit) -> Result<()> {
        e.reordering = false;
        self.mount_item_defs_fill(e)?;
        e.selected = -1;
        Ok(())
    }

    /// A click while reordering: an unnumbered, non-text item gets the next number; stops after the last one.
    pub fn mount_item_defs_reorder_click(&mut self, e: &mut MountDefEdit, idx: usize) -> Result<()> {
        if e.items[idx].item_order != 0 || !e.items[idx].text_showing.is_empty() {
            return Ok(());
        }
        let old = e.items[idx].clone();
        e.items[idx].item_order = e.reorder_index;
        self.db.update(&e.items[idx], &old)?;
        e.reorder_index += 1;
        let numbered = e.items.iter().filter(|x| x.text_showing.is_empty()).count() as i32;
        if e.reorder_index == numbered + 1 {
            self.mount_item_defs_reorder_stop(e)?;
        }
        Ok(())
    }

    /// Arrow keys on the selected item: one unit, saved at once.
    pub fn mount_item_def_nudge(&mut self, e: &mut MountDefEdit, dx: i32, dy: i32) -> Result<()> {
        if e.selected == -1 {
            return Ok(());
        }
        let i = e.selected as usize;
        let old = e.items[i].clone();
        e.items[i].xpos += dx;
        e.items[i].ypos += dy;
        self.db.update(&e.items[i], &old)?;
        self.mount_item_defs_fill(e)
    }

    /// MouseUp after dragging the selected item to x, y (mount units, kept inside the mount): saved.
    pub fn mount_item_def_dragged(&mut self, e: &mut MountDefEdit, idx: usize, x: i32, y: i32) -> Result<()> {
        let old = e.items[idx].clone();
        let mut x = x.max(0);
        if x > e.def.width - e.items[idx].width {
            x = e.def.width - e.items[idx].width;
        }
        let mut y = y.max(0);
        if y > e.def.height - e.items[idx].height {
            y = e.def.height - e.items[idx].height;
        }
        e.items[idx].xpos = x;
        e.items[idx].ypos = y;
        self.db.update(&e.items[idx], &old)?;
        self.mount_item_defs_fill(e)
    }

    /// FormMountItemDefEdit_Load.
    pub fn item_boxes(xpos: i32, ypos: i32, width: i32, height: i32, rotate: i32, teeth: &str, text: &str, font: f32) -> ItemBoxes {
        ItemBoxes {
            xpos: xpos.to_string(),
            ypos: ypos.to_string(),
            width: width.to_string(),
            height: height.to_string(),
            rotate: if rotate == 0 { String::new() } else { rotate.to_string() },
            teeth: crate::treat_plan::display_range(teeth),
            text_showing: text.into(),
            font_size: float_text(font),
        }
    }

    /// The checks of FormMountItemDefEdit / FrmMountItemEdit's Save; gives x, y, w, h, rotate, teeth, font.
    fn item_boxes_check(b: &ItemBoxes) -> Result<(i32, i32, i32, i32, i32, String, f32)> {
        let (Some(x), Some(y), Some(w), Some(h), Some(r), Some(f)) = (
            valid_int(&b.xpos, 0, 20000),
            valid_int(&b.ypos, 0, 10000),
            valid_int(&b.width, 1, 20000),
            valid_int(&b.height, 1, 10000),
            valid_int(&b.rotate, 0, 300),
            valid_double(&b.font_size, 0.0, 100000000.0),
        ) else {
            return fail("Please fix data entry errors first.");
        };
        if ![0, 90, 180, 270].contains(&r) {
            return fail("Rotate value invalid.");
        }
        if !b.text_showing.is_empty() && f == 0.0 {
            return fail("Please enter a font size.");
        }
        let teeth = parse_tooth_range(&b.teeth)?;
        Ok((x, y, w, h, r, teeth, f as f32))
    }

    /// FormMountItemDefEdit's Save.
    pub fn mount_item_def_save(&mut self, e: &mut MountDefEdit, idx: usize, b: &ItemBoxes) -> Result<()> {
        let (x, y, w, h, r, teeth, f) = Self::item_boxes_check(b)?;
        let old = e.items[idx].clone();
        let it = &mut e.items[idx];
        it.tooth_numbers = teeth;
        it.xpos = x;
        it.ypos = y;
        it.width = w;
        it.height = h;
        it.rotate_on_acquire = r;
        it.text_showing = b.text_showing.clone();
        it.font_size = f;
        let n = it.clone();
        self.db.update(&n, &old)?;
        self.mount_item_defs_fill(e)
    }

    /// FormMountItemDefEdit's Delete after OK on "Delete?".
    pub fn mount_item_def_delete(&mut self, e: &mut MountDefEdit, idx: usize) -> Result<()> {
        self.db.execute("DELETE FROM mountitemdef WHERE MountItemDefNum=?", (e.items[idx].mount_item_def_num,))?;
        self.mount_item_defs_fill(e)?;
        if e.selected >= e.items.len() as i32 {
            e.selected = e.items.len() as i32 - 1;
        }
        Ok(())
    }

    /// butDelete_Click (after OK on "Delete mount?" for an existing def), or Cancel on a new one after OK.
    pub fn mount_def_delete(&mut self, e: &MountDefEdit) -> Result<()> {
        self.db.execute("DELETE FROM mountitemdef WHERE MountDefNum=?", (e.def.mount_def_num,))?;
        self.db.execute("DELETE FROM mountdef WHERE MountDefNum=?", (e.def.mount_def_num,))?;
        self.db.execute("DELETE FROM mountitemdef WHERE MountDefNum =?", (e.def.mount_def_num,))?;
        Ok(())
    }

    /// butSave_Click. Gives the hidden-category warning 24.3 shows before saving, if any.
    pub fn mount_def_save(&mut self, e: &mut MountDefEdit) -> Result<Option<String>> {
        if e.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        let (Some(w), Some(h), Some(scale), Some(dec)) = (valid_int(&e.width, 1, 20000), valid_int(&e.height, 1, 10000), valid_double(&e.scale, -100000000.0, 100000000.0), valid_int(&e.decimals, 0, 20)) else {
            return fail("Please fix data entry errors first.");
        };
        let old = self.db.select_one::<MountDef>(e.def.mount_def_num)?.unwrap_or_default();
        let d = &mut e.def;
        d.description = e.description.clone();
        d.default_cat = e.default_cat;
        let mut warn = None;
        if let Some(def) = self.db.select_one::<Def>(e.default_cat)? {
            if def.category == DefCat::ImageCats && def.is_hidden {
                warn = Some("Warning: This Mount's default image category is hidden. Mounts with this category will be hidden.".to_string());
            }
        }
        let d = &mut e.def;
        d.width = w;
        d.height = h;
        d.color_back = e.color_back;
        d.color_fore = e.color_fore;
        d.color_text_back = if e.transparent { TRANSPARENT } else { e.color_text_back };
        d.flip_on_acquire = e.flip_on_acquire;
        d.adj_mode_after_series = e.adj_mode_after_series;
        d.scale_value = set_scale(scale as f32, dec, &e.units);
        let n = d.clone();
        self.db.update(&n, &old)?;
        Ok(warn)
    }

    // ---------------------------------------------------------------- Mounts in the Images module

    /// FrmMountAndAcquire's list: the defs by ItemOrder with their items (for the little pictures).
    pub fn mount_pick_list(&mut self) -> Result<Vec<(MountDef, Vec<MountItemDef>)>> {
        let defs = self.db.select::<MountDef>("ORDER BY ItemOrder", ())?;
        let all = self.db.select::<MountItemDef>("ORDER BY ItemOrder", ())?;
        Ok(defs.into_iter().map(|d| {
            let items = all.iter().filter(|x| x.mount_def_num == d.mount_def_num).cloned().collect();
            (d, items)
        }).collect())
    }

    /// ToolBarMountAcquire_Click with a mount chosen: ImageCreate, Mounts.CreateMountFromDef in the def's category
    /// (or `current_category` when it has none), the "Mount Created" entry.
    pub fn mount_create(&mut self, v: &mut ImagesView, def: &MountDef, current_category: i64, now: chrono::NaiveDateTime) -> Result<Mount> {
        self.require(EnumPermType::ImageCreate)?;
        let cat = if def.default_cat == 0 { current_category } else { def.default_cat };
        let mut m = Mount {
            pat_num: v.patient.pat_num,
            doc_category: cat,
            date_created: now,
            description: def.description.clone(),
            width: def.width,
            height: def.height,
            color_back: def.color_back,
            color_fore: def.color_fore,
            color_text_back: def.color_text_back,
            flip_on_acquire: def.flip_on_acquire,
            adj_mode_after_series: def.adj_mode_after_series,
            ..Default::default()
        };
        self.db.insert(&mut m)?;
        let defs = self.db.select::<MountItemDef>("WHERE MountDefNum = ? ORDER BY ItemOrder", (def.mount_def_num,))?;
        for d in defs {
            let mut it = MountItem {
                mount_num: m.mount_num,
                xpos: d.xpos,
                ypos: d.ypos,
                item_order: d.item_order,
                width: d.width,
                height: d.height,
                rotate_on_acquire: d.rotate_on_acquire,
                tooth_numbers: d.tooth_numbers,
                text_showing: d.text_showing,
                font_size: d.font_size,
                ..Default::default()
            };
            self.db.insert(&mut it)?;
        }
        if !def.scale_value.is_empty() {
            let mut dr = ImageDraw { mount_num: m.mount_num, draw_type: ImageDrawType::ScaleValue, drawing_segment: def.scale_value.clone(), ..Default::default() };
            self.db.insert(&mut dr)?;
        }
        let text = format!("Mount Created: {} with category {}", m.description, self.cat_name(m.doc_category)?);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::ImageCreate, v.patient.pat_num, &text, 0)?;
        self.images_refresh(v)?;
        Ok(m)
    }

    /// FrmMountEdit_Load.
    pub fn mount_edit_open(&mut self, mount_num: i64) -> Result<MountEdit> {
        let Some(m) = self.db.select_one::<Mount>(mount_num)? else { return fail("The mount was not found.") };
        let cats = self.image_cats(false)?;
        let mut e = MountEdit {
            category: cats.iter().position(|c| c.def_num == m.doc_category).map(|i| i as i32).unwrap_or(-1),
            date: crate::format::short_date_raw(m.date_created.date()),
            time: m.date_created.format("%-I:%M %p").to_string(),
            prov_num: m.prov_num,
            description: m.description.clone(),
            note: m.note.clone(),
            color_back: m.color_back,
            color_fore: m.color_fore,
            color_text_back: m.color_text_back,
            transparent: (m.color_text_back as u32) >> 24 == 0,
            flip_on_acquire: m.flip_on_acquire,
            adj_mode_after_series: m.adj_mode_after_series,
            categories: cats,
            mount: m,
        };
        if e.transparent {
            e.color_text_back = e.mount.color_back;
        }
        Ok(e)
    }

    /// FrmMountEdit's Save: its checks, Mounts.Update, then the documents of its items moved to the category.
    pub fn mount_edit_save(&mut self, e: &MountEdit) -> Result<Mount> {
        if e.category < 0 {
            return fail("Please select a category.");
        }
        let date = crate::format::parse_short_date(&e.date);
        if !e.date.trim().is_empty() && date.is_none() {
            return fail("Please fix data entry errors first.");
        }
        let Some(date) = date else { return fail("Please enter a date.") };
        if e.time.trim().is_empty() {
            return fail("Please enter a time.");
        }
        let Some(time) = parse_time(&e.time) else { return fail("Please enter a valid time.") };
        let old = self.db.select_one::<Mount>(e.mount.mount_num)?.unwrap_or_default();
        let mut m = old.clone();
        m.doc_category = e.categories[e.category as usize].def_num;
        m.date_created = date.and_time(time);
        m.prov_num = e.prov_num;
        m.description = e.description.clone();
        m.note = e.note.clone();
        m.color_back = e.color_back;
        m.color_fore = e.color_fore;
        m.color_text_back = if e.transparent { TRANSPARENT } else { e.color_text_back };
        m.flip_on_acquire = e.flip_on_acquire;
        m.adj_mode_after_series = e.adj_mode_after_series;
        self.db.update(&m, &old)?;
        for (_, d) in self.mount_documents(m.mount_num)? {
            if let Some(d) = d {
                let mut n = d.clone();
                n.doc_category = m.doc_category;
                self.db.update(&n, &d)?;
            }
        }
        Ok(m)
    }

    /// FrmMountItemEdit's Save on a mount's item (a double-clicked text item).
    pub fn mount_item_save(&mut self, item: &MountItem, b: &ItemBoxes) -> Result<MountItem> {
        let (x, y, w, h, r, teeth, f) = Self::item_boxes_check(b)?;
        let old = self.db.select_one::<MountItem>(item.mount_item_num)?.unwrap_or_else(|| item.clone());
        let mut n = old.clone();
        n.tooth_numbers = teeth;
        n.xpos = x;
        n.ypos = y;
        n.width = w;
        n.height = h;
        n.rotate_on_acquire = r;
        n.text_showing = b.text_showing.clone();
        n.font_size = f;
        self.db.update(&n, &old)?;
        Ok(n)
    }

    /// GetAvailSlots: the empty numbered items starting at the selected one, wrapping around.
    pub fn mount_avail_slots(items: &[(MountItem, Option<Document>)], selected: i32) -> Vec<usize> {
        let mut out = vec![];
        let start = selected.max(0) as usize;
        for (i, (it, d)) in items.iter().enumerate().skip(start) {
            if d.is_none() && it.item_order != 0 {
                out.push(i);
            }
        }
        if selected > 0 {
            for (i, (it, d)) in items.iter().enumerate().take(selected as usize) {
                if d.is_none() && it.item_order != 0 {
                    out.push(i);
                }
            }
        }
        out
    }

    /// ToolBarPasteTypeAndKey for a copied document pasted into the selected empty item: the file imported again
    /// for this patient (ImageStore.Import), the copy's crop, rotation, description, flip and windowing, then placed.
    pub fn mount_paste_document(&mut self, v: &mut ImagesView, mount_num: i64, idx: i32, doc_num: i64, current_category: i64) -> Result<Document> {
        let items = self.mount_documents(mount_num)?;
        if idx == -1 || items.get(idx as usize).is_none_or(|x| x.1.is_some()) {
            return fail("If pasting into a mount, please select an empty mount item, first.");
        }
        let Some(orig) = self.db.select_one::<Document>(doc_num)? else { return fail("Cannot paste content, invalid patient attached to the copied content.") };
        let Some(orig_pat) = self.db.select_one::<Patient>(orig.pat_num)? else { return fail("Cannot paste content, invalid patient attached to the copied content.") };
        let ov = self.images_view_for(&orig_pat)?;
        let source = crate::images::combine(&[&ov.pat_folder, &orig.file_name]);
        // 24.3 reads the copied image's file from the A to Z folder; with images kept in the database there is no
        // file, and 24.3's Import throws (an unhandled error). Here that is a message, and nothing is written.
        if !std::path::Path::new(&source).is_file() {
            return fail(format!("Cannot paste content: the copied image's file was not found ({source})."));
        }
        let mut d = self.image_import_file(v, &source, current_category)?;
        let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
        d.crop_h = orig.crop_h;
        d.crop_w = orig.crop_w;
        d.crop_x = orig.crop_x;
        d.crop_y = orig.crop_y;
        d.degrees_rotated = orig.degrees_rotated;
        d.description = orig.description.clone();
        d.is_flipped = orig.is_flipped;
        d.windowing_min = orig.windowing_min;
        d.windowing_max = orig.windowing_max;
        d.mount_item_num = items[idx as usize].0.mount_item_num;
        self.db.update(&d, &old)?;
        Ok(d)
    }

    /// ToolBarUnmount_Click: the selected image moves to a copy of its item numbered -1 (the unmounted area).
    pub fn mount_unmount(&mut self, mount_num: i64, idx: i32) -> Result<()> {
        let items = self.mount_documents(mount_num)?;
        let Some((it, Some(d))) = (idx >= 0).then(|| items.get(idx as usize)).flatten().cloned() else {
            return fail("Please select an image in the mount first.");
        };
        let mut copy = it.clone();
        copy.mount_item_num = 0;
        copy.item_order = -1;
        self.db.insert(&mut copy)?;
        let mut n = d.clone();
        n.mount_item_num = copy.mount_item_num;
        self.db.update(&n, &d)?;
        Ok(())
    }

    /// unmountedBar_Remount: the unmounted image goes into the selected item (or the first empty one); an image
    /// already there is unmounted in its place; the unmounted item row is deleted.
    pub fn mount_remount(&mut self, mount_num: i64, unmounted_item_num: i64, selected: i32) -> Result<()> {
        let items = self.mount_documents(mount_num)?;
        let mut idx = selected;
        if idx == -1 {
            match Self::mount_avail_slots(&items, -1).first() {
                Some(&i) => idx = i as i32,
                None => return fail("Please select an item in the mount first."),
            }
        }
        let Some((from_item, Some(doc))) = items.iter().find(|x| x.0.mount_item_num == unmounted_item_num).cloned() else { return Ok(()) };
        // Drawings tied to the document (Pearl / Better Diag) are not built; ours are tied to the mount.
        let target = items[idx as usize].clone();
        if let Some(there) = target.1 {
            let mut copy = target.0.clone();
            copy.mount_item_num = 0;
            copy.item_order = -1;
            self.db.insert(&mut copy)?;
            let mut n = there.clone();
            n.mount_item_num = copy.mount_item_num;
            self.db.update(&n, &there)?;
        }
        let mut n = doc.clone();
        n.mount_item_num = target.0.mount_item_num;
        self.db.update(&n, &doc)?;
        // MountItems.Delete: refused while an image is attached (the remounted one has moved off it).
        let count = self.db.rows("SELECT COUNT(*) FROM document WHERE MountItemNum=?", (from_item.mount_item_num,))?[0][0].as_i64();
        if count != 0 {
            return fail("Not allowed to delete a MountItem that has an attached image.");
        }
        self.db.execute("DELETE FROM mountitem WHERE MountItemNum=?", (from_item.mount_item_num,))?;
        Ok(())
    }

    /// Dragging the selected image (Adj) onto another item: onto an occupied item the two swap (crops cleared,
    /// item teeth follow where the user kept them); onto an empty item without a crop it moves. A move of a
    /// cropped image (where 24.3 recalculates the crop) is refused as not built.
    pub fn mount_drag_image(&mut self, mount_num: i64, from: usize, to: usize) -> Result<()> {
        let items = self.mount_documents(mount_num)?;
        if from == to || to >= items.len() || items[to].0.item_order == -1 || items[to].0.item_order == 0 {
            return Ok(());
        }
        let Some(a) = items[from].1.clone() else { return Ok(()) };
        if let Some(b) = items[to].1.clone() {
            let mut na = a.clone();
            na.mount_item_num = items[to].0.mount_item_num;
            na.crop_x = 0;
            na.crop_y = 0;
            na.crop_w = 0;
            na.crop_h = 0;
            if na.tooth_numbers == items[from].0.tooth_numbers {
                na.tooth_numbers = items[to].0.tooth_numbers.clone();
            }
            self.db.update(&na, &a)?;
            let mut nb = b.clone();
            nb.mount_item_num = items[from].0.mount_item_num;
            nb.crop_x = 0;
            nb.crop_y = 0;
            nb.crop_w = 0;
            nb.crop_h = 0;
            if nb.tooth_numbers == items[to].0.tooth_numbers {
                nb.tooth_numbers = items[from].0.tooth_numbers.clone();
            }
            self.db.update(&nb, &b)?;
            return Ok(());
        }
        if a.crop_w != 0 && a.crop_h != 0 {
            return fail("Moving a cropped image to another mount position is not built yet in this program.");
        }
        let mut na = a.clone();
        na.mount_item_num = items[to].0.mount_item_num;
        if na.tooth_numbers == items[from].0.tooth_numbers {
            na.tooth_numbers = items[to].0.tooth_numbers.clone();
        }
        self.db.update(&na, &a)?;
        Ok(())
    }

    /// Mounts.ReplaceMount with the patient tags 24.3 fills in a mount's text items ([NameLF], [PatNum] and the
    /// mount's own); other tags are left as typed.
    pub fn mount_text(&mut self, text: &str, m: &Mount, p: &Patient) -> Result<String> {
        let prov = if m.prov_num == 0 { String::new() } else { self.db.select_one::<Provider>(m.prov_num)?.map(|x| formal_name(&x)).unwrap_or_default() };
        let mut name = format!("{}, {}", p.l_name, p.f_name);
        if !p.preferred.is_empty() {
            name += &format!(" '{}'", p.preferred);
        }
        if !p.middle_i.is_empty() {
            name += &format!(" {}", p.middle_i);
        }
        Ok(text
            .replace("[NameLF]", &name)
            .replace("[PatNum]", &p.pat_num.to_string())
            .replace("[MountDate]", &crate::format::short_date_raw(m.date_created.date()))
            .replace("[MountDescript]", &m.description)
            .replace("[MountProv]", &prov))
    }
}

/// Providers.GetFormalName(provNum), the static one Mounts.ReplaceMount uses: "First Last, Suffix", no middle initial.
fn formal_name(p: &Provider) -> String {
    let mut s = format!("{} {}", p.f_name, p.l_name);
    if !p.suffix.is_empty() {
        s += &format!(", {}", p.suffix);
    }
    s
}

/// DateTime.Parse of a time: 9:05 AM, 9:05:03 PM, 21:05.
fn parse_time(t: &str) -> Option<chrono::NaiveTime> {
    let t = t.trim().to_uppercase();
    for f in ["%I:%M:%S %p", "%I:%M %p", "%H:%M:%S", "%H:%M"] {
        if let Ok(x) = chrono::NaiveTime::parse_from_str(&t, f) {
            return Some(x);
        }
    }
    None
}
