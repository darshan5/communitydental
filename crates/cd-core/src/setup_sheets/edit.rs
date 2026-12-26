//! The sheet definition editor's model (FormSheetDefEdit): the field list, selection, hit tests, dragging and
//! resizing, alignment, copy and paste, pages, undo, the field windows (static text, input, output, check box, line,
//! rectangle, image) and Save with its checks and revision number.
use super::{avail, field_type_description, fonts, is_chart_module, is_mobile_allowed, new_field, Sheet, BLACK};
use crate::{Result, Session};
use cd_model::{GrowthBehaviorEnum, SheetDef, SheetFieldDef, SheetFieldType, SheetTypeEnum};
use std::cmp::Ordering;

/// The editor's page margins (FormSheetDefEdit._margins: top 40, bottom 60).
pub const MARGIN_TOP: i32 = 40;
pub const MARGIN_BOTTOM: i32 = 60;

/// SheetDef.HeightTotal: the editable height, every page.
pub fn height_total(d: &SheetDef) -> i32 {
    if d.is_landscape {
        d.width.max(d.width * d.page_count)
    } else {
        d.height.max(d.height * d.page_count)
    }
}

/// HeightPage / WidthPage.
pub fn height_page(d: &SheetDef) -> i32 {
    if d.is_landscape {
        d.width
    } else {
        d.height
    }
}
pub fn width_page(d: &SheetDef) -> i32 {
    if d.is_landscape {
        d.height
    } else {
        d.width
    }
}

/// SetPanelMainSize: the canvas size.
pub fn panel_size(d: &SheetDef) -> (i32, i32) {
    let w = width_page(d);
    let mut h = height_total(d);
    if d.page_count > 1 {
        h -= MARGIN_BOTTOM;
        h -= (d.page_count - 1) * (MARGIN_TOP + MARGIN_BOTTOM);
    }
    (w, h)
}

/// SheetFieldDefs.CompareTabOrder.
pub fn compare_tab_order(a: &SheetFieldDef, b: &SheetFieldDef) -> Ordering {
    use SheetFieldType as T;
    if a.field_type != b.field_type {
        for t in [T::Image, T::PatImage, T::Special, T::OutputText] {
            if a.field_type == t {
                return Ordering::Less;
            }
            if b.field_type == t {
                return Ordering::Greater;
            }
        }
        if a.field_type == T::MobileHeader {
            return Ordering::Greater;
        }
        if b.field_type == T::MobileHeader {
            return Ordering::Less;
        }
    }
    if a.tab_order != b.tab_order {
        return a.tab_order.cmp(&b.tab_order);
    }
    let c = crate::format::compare_codes(&format!("{}{}", a.field_name, a.radio_button_value), &format!("{}{}", b.field_name, b.radio_button_value));
    if c != Ordering::Equal {
        return c;
    }
    a.y_pos.cmp(&b.y_pos).then(a.x_pos.cmp(&b.x_pos)).then(a.tab_order_mobile.cmp(&b.tab_order_mobile))
}

/// The text the field list shows for a field (FillFieldList). `def_name` gives an image category's name.
pub fn list_text(f: &SheetFieldDef, def_name: &dyn Fn(i64) -> String) -> String {
    use SheetFieldType as T;
    match f.field_type {
        T::StaticText => f.field_value.clone(),
        T::Image => format!("Image:{}", f.field_name),
        T::PatImage => format!("PatImg:{}", def_name(f.field_name.trim().parse().unwrap_or(0))),
        T::Line => format!("Line:{},{},W:{},H:{}", f.x_pos, f.y_pos, f.width, f.height),
        T::Rectangle => format!("Rect:{},{},W:{},H:{}", f.x_pos, f.y_pos, f.width, f.height),
        T::SigBox => "Signature Box".into(),
        T::SigBoxPractice => "Practice Signature Box".into(),
        T::CheckBox => {
            let mut t = format!("{}: ", f.tab_order);
            if f.field_name.starts_with("allergy:") || f.field_name.starts_with("problem:") {
                t.push_str(f.field_name.get(8..).unwrap_or(""));
            } else {
                t.push_str(&f.field_name);
            }
            if !f.radio_button_value.is_empty() {
                if !f.ui_label_mobile_radio_button.is_empty() {
                    t.push_str(&format!(" - {}", f.ui_label_mobile_radio_button));
                } else {
                    t.push_str(&format!(" - {}", f.radio_button_value));
                }
            }
            t
        }
        T::ComboBox => {
            let mut t = if f.tab_order > 0 { format!("{}: ", f.tab_order) } else { String::new() };
            t.push_str(&format!("ComboBox:{},{},W:{}", f.x_pos, f.y_pos, f.width));
            t
        }
        T::InputField => format!("{}: {}", f.tab_order, f.field_name),
        T::Grid => format!("Grid:{}", f.field_name),
        T::MobileHeader => format!("Mobile Only: {}", f.ui_label_mobile),
        _ => f.field_name.clone(),
    }
}

#[derive(Clone)]
struct Undo {
    description: String,
    def: SheetDef,
    fields: Vec<SheetFieldDef>,
}

/// The editor's state.
pub struct Editor {
    pub sheet: Sheet,
    pub is_new: bool,
    pub is_internal: bool,
    /// Field types shown (the Show checkboxes), by SheetFieldType value.
    pub show: [bool; 17],
    /// Selected rows of `showing()`.
    pub selected: Vec<usize>,
    undo: Vec<Undo>,
    undo_level: usize,
    clipboard: Vec<SheetFieldDef>,
    paste_offset: i32,
    paste_offset_y: i32,
    rng: u64,
    /// Set by any change since the window opened (for the caller's "changed" flag).
    pub dirty: bool,
    /// The mobile designer's copy and order (patient forms, medical histories, consents, exam sheets).
    pub mobile: super::mobile::Mobile,
    /// eClipboard rules use this sheet (the designer then refuses to turn the mobile layout off).
    pub eclipboard_uses: bool,
    /// A message from the last refill for the caller to show (the designer refusing to drop the mobile layout).
    pub message: Option<String>,
    /// Tab Order mode: clicks on input fields, check boxes and combo boxes number them in click order.
    pub tab_mode: bool,
    /// The fields clicked in Tab Order mode, in order (keys).
    pub tab_list: Vec<i64>,
    /// The auto snap column width (0 = off).
    pub snap: i32,
}

impl Editor {
    pub fn new(sheet: Sheet, is_new: bool, is_internal: bool) -> Editor {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
        let mut e = Editor {
            sheet,
            is_new,
            is_internal,
            show: [true; 17],
            selected: vec![],
            undo: vec![],
            undo_level: 0,
            clipboard: vec![],
            paste_offset: 0,
            paste_offset_y: 0,
            rng: seed,
            dirty: false,
            mobile: Default::default(),
            eclipboard_uses: false,
            message: None,
            tab_mode: false,
            tab_list: vec![],
            snap: 0,
        };
        e.fill();
        // Load opens the mobile designer when the sheet uses its mobile layout.
        e.mobile.visible = e.sheet.def.has_mobile_layout;
        e.add_undo("Base");
        e
    }

    /// FillFieldList: the sort, then the mobile designer refreshed (writing its order into the sheet after the first time).
    pub fn fill(&mut self) {
        self.sort();
        self.refresh_mobile();
    }

    fn refresh_mobile(&mut self) {
        let (ro, ec) = (self.is_internal, self.eclipboard_uses);
        if let Some(m) = self.mobile.refresh(&mut self.sheet, ro, ec) {
            self.message = Some(m.to_string());
        }
    }

    /// The mobile designer's Add Header: a mobile-only heading (the input box allows 255 characters).
    pub fn add_mobile_header(&mut self, label: &str) {
        let l: String = label.chars().take(255).collect();
        self.add_field(new_mobile_header(&l));
        self.fill();
    }

    /// A mobile header's input box: a new caption, or Delete (None). 24.3 records no undo step for either.
    pub fn edit_mobile_header(&mut self, field: usize, label: Option<&str>) {
        match label {
            None => {
                self.sheet.fields.remove(field);
                self.selected.clear();
            }
            Some(l) => self.sheet.fields[field].ui_label_mobile = l.chars().take(255).collect(),
        }
        self.fill();
    }

    /// A Show box, Show All or Show None changed (24.3 refills the list).
    pub fn show_changed(&mut self) {
        self.fill();
    }

    /// The window title.
    pub fn title(&self) -> String {
        format!("Sheet Def Edit - Revision {}", self.sheet.def.rev_id)
    }

    /// Field types with an Add button and a Show box (SheetDefs.GetVisibleButtons).
    pub fn buttons(&self) -> Vec<SheetFieldType> {
        avail::buttons(self.sheet.def.sheet_type).iter().filter_map(|n| (0..17).map(SheetFieldType).find(|t| t.name() == *n)).collect()
    }

    /// FillFieldList's sort: the chart layout puts grids first and buttons last; every other sheet sorts by tab order.
    pub fn sort(&mut self) {
        if is_chart_module(self.sheet.def.sheet_type) {
            let mut v = std::mem::take(&mut self.sheet.fields);
            v.sort_by_key(|f| (f.field_type != SheetFieldType::Grid, f.field_name.contains("Button")));
            self.sheet.fields = v;
        } else {
            crate::dotnet_sort::sort_by(&mut self.sheet.fields, compare_tab_order);
        }
    }

    fn type_showing(&self, t: SheetFieldType) -> bool {
        self.show.get(t.0 as usize).copied().unwrap_or(false)
    }

    /// The fields the list and the canvas show (default layout, default language, shown types): indexes into fields.
    pub fn showing(&self) -> Vec<usize> {
        (0..self.sheet.fields.len())
            .filter(|i| {
                let f = &self.sheet.fields[*i];
                f.layout_mode.0 == 0 && f.language.is_empty() && self.type_showing(f.field_type)
            })
            .collect()
    }

    /// The selected fields (indexes into fields).
    pub fn selected_fields(&self) -> Vec<usize> {
        let s = self.showing();
        self.selected.iter().filter_map(|i| s.get(*i).copied()).collect()
    }

    fn add_undo(&mut self, description: &str) {
        if self.undo_level > 0 {
            let n = self.undo.len();
            self.undo.truncate(n - self.undo_level);
            self.undo_level = 0;
        }
        if self.undo.len() > 100 {
            let n = self.undo.len() - 100;
            self.undo.drain(0..n);
        }
        self.undo.push(Undo { description: description.into(), def: self.sheet.def.clone(), fields: self.sheet.fields.clone() });
        if description != "Base" {
            self.dirty = true;
        }
    }

    /// Records a change made through the canvas (a drag or a resize) as one undo step.
    pub fn changed(&mut self, description: &str) {
        self.add_undo(description);
    }

    pub fn can_undo(&self) -> bool {
        self.undo_level + 1 < self.undo.len()
    }
    pub fn can_redo(&self) -> bool {
        self.undo_level > 0
    }
    /// The step Undo would take back.
    pub fn undo_text(&self) -> Option<&str> {
        self.can_undo().then(|| self.undo[self.undo.len() - 1 - self.undo_level].description.as_str())
    }

    pub fn undo(&mut self) {
        if !self.can_undo() {
            return;
        }
        let target = &self.undo[self.undo.len() - 2 - self.undo_level].fields;
        let only_movements = target.len() == self.sheet.fields.len() && target.iter().zip(&self.sheet.fields).all(|(a, b)| a.sheet_field_def_num == b.sheet_field_def_num);
        self.undo_level += 1;
        self.restore_level();
        if !only_movements {
            self.fill();
        } else if self.mobile.visible {
            self.refresh_mobile();
        }
    }

    pub fn redo(&mut self) {
        if !self.can_redo() {
            return;
        }
        self.undo_level -= 1;
        self.restore_level();
        self.fill();
    }

    fn restore_level(&mut self) {
        let u = self.undo[self.undo.len() - 1 - self.undo_level].clone();
        self.sheet.def = u.def;
        self.sheet.fields = u.fields;
        self.selected.clear();
        self.sort();
        self.dirty = true;
    }

    fn next_random(&mut self) -> i64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % (i32::MAX as u64)) as i64
    }

    /// AddNewSheetFieldDef: default layout and language, and a random key the save replaces.
    pub fn add_field(&mut self, mut f: SheetFieldDef) -> usize {
        f.layout_mode = cd_model::SheetFieldLayoutMode::Default;
        let mut tries = 0;
        loop {
            f.sheet_field_def_num = self.next_random();
            tries += 1;
            if !self.sheet.fields.iter().any(|x| x.sheet_field_def_num == f.sheet_field_def_num) || tries >= 100 {
                break;
            }
        }
        let key = f.sheet_field_def_num;
        self.sheet.fields.push(f);
        self.sort();
        self.sheet.fields.iter().position(|x| x.sheet_field_def_num == key).unwrap_or(0)
    }

    /// Adds a field from its window, then selects nothing (as 24.3's FillFieldList leaves the list).
    pub fn add_from_window(&mut self, f: SheetFieldDef) {
        self.add_field(f);
        self.selected.clear();
        self.fill();
    }

    /// The showing row of a field index.
    pub fn row_of(&self, field: usize) -> Option<usize> {
        self.showing().iter().position(|i| *i == field)
    }

    /// HitTest: the topmost showing field under a point (images never; a rectangle's middle doesn't count).
    pub fn hit_test(&self, x: i32, y: i32) -> Option<usize> {
        let s = self.showing();
        for r in (0..s.len()).rev() {
            let f = &self.sheet.fields[s[r]];
            match f.field_type {
                SheetFieldType::Image => continue,
                SheetFieldType::Line => {
                    if f.width.abs() < 2 {
                        if (x - f.x_pos).abs() < 2 {
                            let (a, b) = if f.height < 0 { (f.y_pos + f.height, f.y_pos) } else { (f.y_pos, f.y_pos + f.height) };
                            if y > a && y < b {
                                return Some(r);
                            }
                        }
                    } else if f.height.abs() < 2 {
                        if (y - f.y_pos).abs() < 2 {
                            let (a, b) = if f.width < 0 { (f.x_pos + f.width, f.x_pos) } else { (f.x_pos, f.x_pos + f.width) };
                            if x > a && x < b {
                                return Some(r);
                            }
                        }
                    } else if diagonal_hit(f, (x - 1, y - 1, 3, 3)) {
                        return Some(r);
                    }
                    continue;
                }
                _ => {}
            }
            if contains((f.x_pos, f.y_pos, f.width, f.height), x, y) {
                if f.field_type == SheetFieldType::Rectangle && contains((f.x_pos + 4, f.y_pos + 4, f.width - 8, f.height - 8), x, y) {
                    continue;
                }
                return Some(r);
            }
        }
        None
    }

    /// HitTestResize: the single selected field's lower right grab handle (not images or lines).
    pub fn hit_resize(&self, x: i32, y: i32) -> Option<usize> {
        if self.selected.len() != 1 {
            return None;
        }
        let s = self.showing();
        let fi = *s.get(self.selected[0])?;
        let f = &self.sheet.fields[fi];
        if matches!(f.field_type, SheetFieldType::Image | SheetFieldType::Line) {
            return None;
        }
        contains((f.x_pos + f.width - 2, f.y_pos + f.height - 2, 5, 5), x, y).then_some(fi)
    }

    /// The Tab Order button: turns the mode on (starting a new click order) or off.
    pub fn toggle_tab_mode(&mut self) {
        self.tab_mode = !self.tab_mode;
        if self.tab_mode {
            self.tab_list.clear();
        }
    }

    /// RenumberTabOrderHelper: the clicked fields numbered from 1, then the list refilled.
    fn renumber_tab_order(&mut self) {
        for (i, k) in self.tab_list.clone().iter().enumerate() {
            if let Some(f) = self.sheet.fields.iter_mut().find(|f| f.sheet_field_def_num == *k) {
                f.tab_order = i as i32 + 1;
            }
        }
        self.fill();
    }

    /// A field clicked in Tab Order mode: input fields, check boxes and combo boxes join the click order, or leave it
    /// (their tab order becoming 0); the clicked ones are then numbered from 1.
    pub fn tab_click(&mut self, fi: usize) {
        let f = &mut self.sheet.fields[fi];
        if !matches!(f.field_type, SheetFieldType::InputField | SheetFieldType::CheckBox | SheetFieldType::ComboBox) {
            return;
        }
        let k = f.sheet_field_def_num;
        if let Some(p) = self.tab_list.iter().position(|x| *x == k) {
            f.tab_order = 0;
            self.tab_list.remove(p);
        } else {
            self.tab_list.push(k);
        }
        self.renumber_tab_order();
    }

    /// The tab number box drawn on a field in Tab Order mode: (number, clicked this time).
    pub fn tab_badge(&self, field: usize) -> Option<(i32, bool)> {
        let f = &self.sheet.fields[field];
        if !self.tab_mode || !matches!(f.field_type, SheetFieldType::InputField | SheetFieldType::CheckBox | SheetFieldType::ComboBox) {
            return None;
        }
        Some((f.tab_order, self.tab_list.contains(&f.sheet_field_def_num)))
    }

    /// The Auto Snap box's OK: Err is 24.3's message (the box stays open).
    pub fn set_snap(&mut self, text: &str) -> std::result::Result<(), String> {
        let v: i32 = text.trim().parse().unwrap_or(0);
        if v != 0 && !(10..=100).contains(&v) {
            return Err("Please enter a value between 10 and 100, or 0 to disable.".into());
        }
        self.snap = v;
        Ok(())
    }

    /// The snap grid's columns and rows (from 0 every `snap` across the page area).
    pub fn snap_lines(&self) -> (Vec<i32>, Vec<i32>) {
        if self.snap <= 0 {
            return (vec![], vec![]);
        }
        let (w, h) = panel_size(&self.sheet.def);
        let step = self.snap as usize;
        ((0..=w.max(0)).step_by(step).collect(), (0..=h.max(0)).step_by(step).collect())
    }

    /// A click on the canvas (MouseDown): selects, adds to the selection with Ctrl, or starts a selection rectangle.
    /// Returns what the drag that follows does.
    pub fn mouse_down(&mut self, x: i32, y: i32, ctrl: bool) -> Drag {
        if self.tab_mode {
            if let Some(r) = self.hit_test(x, y) {
                let fi = self.showing()[r];
                self.tab_click(fi);
            }
            return Drag::None;
        }
        if self.is_internal {
            if let Some(r) = self.hit_test(x, y) {
                self.selected = vec![r];
            } else if !ctrl {
                self.selected.clear();
            }
            return Drag::None;
        }
        if let Some(fi) = self.hit_resize(x, y) {
            let f = &self.sheet.fields[fi];
            return Drag::Resize { field: fi, w: f.width, h: f.height, x, y };
        }
        let Some(r) = self.hit_test(x, y) else {
            if !ctrl {
                self.selected.clear();
            }
            return Drag::Select { x, y };
        };
        if ctrl {
            if let Some(p) = self.selected.iter().position(|s| *s == r) {
                self.selected.remove(p);
            } else {
                self.selected.push(r);
                self.selected.sort_unstable();
            }
        } else if !self.selected.contains(&r) {
            self.selected = vec![r];
        }
        let s = self.showing();
        let orig = self.selected.iter().map(|i| (s[*i], self.sheet.fields[s[*i]].x_pos, self.sheet.fields[s[*i]].y_pos)).collect();
        Drag::Move { orig, x, y, moved: false }
    }

    /// The mouse moved with the button down.
    pub fn mouse_drag(&mut self, d: &mut Drag, x: i32, y: i32) {
        match d {
            Drag::Resize { field, w, h, x: x0, y: y0 } => {
                let nw = (*w + x - *x0).max(5);
                let nh = (*h + y - *y0).max(5);
                let f = &mut self.sheet.fields[*field];
                f.width = nw;
                f.height = nh;
            }
            Drag::Move { orig, x: x0, y: y0, moved } => {
                *moved = true;
                for (fi, ox, oy) in orig.iter() {
                    let f = &mut self.sheet.fields[*fi];
                    f.x_pos = ox + x - *x0;
                    f.y_pos = oy + y - *y0;
                }
            }
            _ => {}
        }
    }

    /// The button came up: a selection rectangle selects what it touches; a drag or resize becomes an undo step.
    pub fn mouse_up(&mut self, d: Drag, x: i32, y: i32) {
        // Auto snap: every mouse up that is not a selection rectangle snaps the selected fields to the grid corner up
        // and to the left (before the drag becomes an undo step).
        if self.snap > 0 && !matches!(d, Drag::Select { .. }) {
            let (xs, ys) = self.snap_lines();
            for fi in self.selected_fields() {
                let f = &mut self.sheet.fields[fi];
                f.x_pos = xs.iter().rev().find(|v| **v <= f.x_pos).copied().unwrap_or(0);
                f.y_pos = ys.iter().rev().find(|v| **v <= f.y_pos).copied().unwrap_or(0);
            }
        }
        match d {
            Drag::Select { x: x0, y: y0 } => {
                let rect = (x0.min(x), y0.min(y), (x - x0).abs(), (y - y0).abs());
                let s = self.showing();
                for (r, fi) in s.iter().enumerate() {
                    let f = &self.sheet.fields[*fi];
                    let hit = match f.field_type {
                        SheetFieldType::Line => {
                            if f.width.abs() < 2 {
                                let t = if f.height < 0 { (f.x_pos, f.y_pos + f.height, 2, -f.height) } else { (f.x_pos - 1, f.y_pos, 2, f.height) };
                                intersects(t, rect)
                            } else if f.height.abs() < 2 {
                                let t = if f.width < 0 { (f.x_pos + f.width, f.y_pos - 1, -f.width, 2) } else { (f.x_pos, f.y_pos - 1, f.width, 2) };
                                intersects(t, rect)
                            } else {
                                diagonal_hit(f, rect)
                            }
                        }
                        SheetFieldType::Image | SheetFieldType::MobileHeader => false,
                        SheetFieldType::Rectangle if contains_rect((f.x_pos + 4, f.y_pos + 4, f.width - 8, f.height - 8), rect) => false,
                        _ => intersects((f.x_pos, f.y_pos, f.width, f.height), rect),
                    };
                    if hit && !self.selected.contains(&r) {
                        self.selected.push(r);
                    }
                }
                self.selected.sort_unstable();
            }
            Drag::Resize { .. } => {
                let t = self.selected_text();
                self.add_undo(&format!("Resize {t}"));
            }
            Drag::Move { moved: true, .. } => {
                let t = if self.selected.len() == 1 { self.selected_text() } else { format!("{} items", self.selected.len()) };
                self.add_undo(&format!("Drag {t}"));
            }
            _ => {}
        }
    }

    fn selected_text(&self) -> String {
        let s = self.showing();
        self.selected.iter().filter_map(|r| s.get(*r)).map(|fi| list_text(&self.sheet.fields[*fi], &|_| String::new())).collect::<Vec<_>>().join(", ")
    }

    /// The arrow keys: one pixel, seven with Shift.
    pub fn nudge(&mut self, dx: i32, dy: i32) {
        if self.is_internal {
            return;
        }
        for fi in self.selected_fields() {
            let f = &mut self.sheet.fields[fi];
            f.x_pos += dx;
            f.y_pos += dy;
        }
        self.add_undo("Move arrow key");
    }

    /// Delete (after "Delete selected fields?"). The treatment plan's last main grid stays, with 24.3's message.
    pub fn delete_selected(&mut self) -> Option<String> {
        let mut msg = None;
        let mut sel = self.selected_fields();
        sel.sort_unstable();
        for fi in sel.into_iter().rev() {
            let f = &self.sheet.fields[fi];
            if f.field_type == SheetFieldType::Grid
                && f.field_name == "TreatPlanMain"
                && self.sheet.fields.iter().filter(|x| x.field_type == SheetFieldType::Grid && x.field_name == "TreatPlanMain").count() == 1
            {
                msg = Some("Cannot delete the last main grid from treatment plan.".to_string());
                continue;
            }
            self.sheet.fields.remove(fi);
        }
        self.selected.clear();
        self.add_undo("Delete");
        self.fill();
        msg
    }

    /// The four align buttons: Err is 24.3's message.
    pub fn align(&mut self, how: Align) -> std::result::Result<(), String> {
        let sel = self.selected_fields();
        if sel.len() < 2 {
            return Ok(());
        }
        let f = &self.sheet.fields;
        let overlap = if how == Align::Top {
            sel.iter().any(|a| sel.iter().any(|b| a != b && f[*a].x_pos == f[*b].x_pos))
        } else {
            sel.iter().any(|a| sel.iter().any(|b| a != b && f[*a].y_pos == f[*b].y_pos))
        };
        if overlap {
            return Err("Cannot align controls. Two or more selected controls will overlap.".into());
        }
        let min_x = sel.iter().map(|i| f[*i].x_pos).min().unwrap_or(0);
        let max_x = sel.iter().map(|i| f[*i].x_pos + f[*i].width).max().unwrap_or(0);
        let min_y = sel.iter().map(|i| f[*i].y_pos).min().unwrap_or(0);
        for i in &sel {
            let fd = &mut self.sheet.fields[*i];
            match how {
                Align::Left => fd.x_pos = min_x,
                Align::Right => fd.x_pos = max_x - fd.width,
                Align::Center => fd.x_pos = (min_x + max_x) / 2 - fd.width / 2,
                Align::Top => fd.y_pos = min_y,
            }
        }
        self.add_undo(match how {
            Align::Left => "Align Left",
            Align::Right => "Align Right",
            Align::Center => "Align Center",
            Align::Top => "Align Tops",
        });
        Ok(())
    }

    /// Copy: the question 24.3 asks when the selection has fields that can conflict (None when there is nothing to ask).
    pub fn copy_question(&self) -> Option<String> {
        let mut s = String::from("The following selected fields can cause conflicts if they are copied:\r\n");
        let mut any = false;
        for fi in self.selected_fields() {
            let f = &self.sheet.fields[fi];
            match f.field_type {
                SheetFieldType::CheckBox if f.field_name != "misc" => {
                    s.push_str(&format!("{}.{}\r\n", f.field_name, f.radio_button_value));
                    any = true;
                }
                SheetFieldType::InputField | SheetFieldType::OutputText if f.field_name != "misc" => {
                    s.push_str(&format!("{}\r\n", f.field_name));
                    any = true;
                }
                _ => {}
            }
        }
        s.push_str("Would you like to continue anyway?");
        any.then_some(s)
    }

    /// Copy (after the question, if any).
    pub fn copy(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.clipboard = self.selected_fields().iter().map(|i| self.sheet.fields[*i].clone()).collect();
        self.paste_offset = 0;
        self.paste_offset_y = 0;
    }

    pub fn can_paste(&self) -> bool {
        !self.clipboard.is_empty()
    }

    /// Paste at the view's center (cascading), or at a point (Alt-click): the copies are selected.
    pub fn paste(&mut self, at: Option<(i32, i32)>, view_center: (i32, i32)) {
        if self.clipboard.is_empty() {
            return;
        }
        let origin = match at {
            Some(p) => p,
            None => {
                let max_h = self.clipboard.iter().map(|f| f.height).max().unwrap_or(0);
                let max_w = self.clipboard.iter().map(|f| f.width).max().unwrap_or(0);
                (view_center.0 - max_w / 2 + self.paste_offset, view_center.1 - max_h / 2 + self.paste_offset + self.paste_offset_y)
            }
        };
        let min_x = self.clipboard.iter().map(|f| f.x_pos).min().unwrap_or(0);
        let min_y = self.clipboard.iter().map(|f| f.y_pos).min().unwrap_or(0);
        let mut keys = vec![];
        for f in self.clipboard.clone() {
            let mut c = f.clone();
            c.x_pos = c.x_pos - min_x + origin.0;
            c.y_pos = c.y_pos - min_y + origin.1;
            let i = self.add_field(c);
            keys.push(self.sheet.fields[i].sheet_field_def_num);
        }
        if at.is_none() {
            self.paste_offset_y += ((self.paste_offset + 10) / 100) * 10;
            self.paste_offset = (self.paste_offset + 10) % 100;
        }
        self.add_undo("Paste");
        self.fill();
        let s = self.showing();
        self.selected = (0..s.len()).filter(|r| keys.contains(&self.sheet.fields[s[*r]].sheet_field_def_num)).collect();
    }

    /// Add Page.
    pub fn page_add(&mut self) -> std::result::Result<(), String> {
        if self.sheet.def.page_count > 9 {
            return Err("More than 10 pages are not allowed.".into());
        }
        self.sheet.def.page_count += 1;
        self.add_undo("Page Add");
        Ok(())
    }

    /// Remove Page: refused while fields reach past the remaining pages.
    pub fn page_remove(&mut self) -> std::result::Result<(), String> {
        let d = &mut self.sheet.def;
        if d.page_count < 2 {
            return Err("Already at one page minimum.".into());
        }
        d.page_count -= 1;
        let lowest = lowest_y(&self.sheet.fields);
        let one = if d.is_landscape { d.width } else { d.height };
        let min_pages = if d.page_count == 1 {
            (lowest as f64 / one as f64).ceil() as i32
        } else {
            ((lowest - MARGIN_BOTTOM) as f64 / (one - MARGIN_TOP - MARGIN_BOTTOM) as f64).ceil() as i32
        };
        if min_pages > d.page_count {
            d.page_count += 1;
            return Err("Cannot remove pages that contain sheet fields. The fields might be hidden or in another language.".into());
        }
        self.add_undo("Page Remove");
        Ok(())
    }

    /// A field window's result: the field replaced (or removed), then the list refilled; the field stays selected.
    pub fn apply_edit(&mut self, field: usize, result: Option<SheetFieldDef>) {
        match result {
            None => {
                self.sheet.fields.remove(field);
                self.selected.clear();
                self.add_undo("Delete");
                self.fill();
            }
            Some(f) if self.tab_mode => {
                // In Tab Order mode the field takes its typed place in the click order.
                let key = f.sheet_field_def_num;
                let t = f.tab_order;
                self.sheet.fields[field] = f;
                self.tab_list.retain(|k| *k != key);
                if t > 0 && t as usize <= self.tab_list.len() + 1 {
                    self.tab_list.insert(t as usize - 1, key);
                }
                self.renumber_tab_order();
            }
            Some(f) => {
                let key = f.sheet_field_def_num;
                self.sheet.fields[field] = f;
                self.fill();
                let s = self.showing();
                self.selected = (0..s.len()).filter(|r| self.sheet.fields[s[*r]].sheet_field_def_num == key).take(1).collect();
                self.dirty = true;
            }
        }
    }

    /// The properties window saved (FormSheetDef OK).
    pub fn apply_properties(&mut self, d: SheetDef, fields: Option<Vec<SheetFieldDef>>) {
        self.sheet.def = d;
        if let Some(f) = fields {
            self.sheet.fields = f;
        }
        self.fill();
        if self.sheet.def.has_mobile_layout {
            self.mobile.visible = true;
        }
        self.add_undo("Edit Properties");
    }
}

/// SheetUtil.GetLowestYPos: the lowest bottom edge of any field.
pub fn lowest_y(fields: &[SheetFieldDef]) -> i32 {
    fields.iter().map(|f| f.y_pos + f.height).max().unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Right,
    Center,
    Top,
}

/// What a drag on the canvas does.
#[derive(Clone, Debug)]
pub enum Drag {
    None,
    Select { x: i32, y: i32 },
    Move { orig: Vec<(usize, i32, i32)>, x: i32, y: i32, moved: bool },
    Resize { field: usize, w: i32, h: i32, x: i32, y: i32 },
}

type Rect = (i32, i32, i32, i32);

fn contains(r: Rect, x: i32, y: i32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

fn contains_rect(outer: Rect, inner: Rect) -> bool {
    outer.0 <= inner.0 && inner.0 + inner.2 <= outer.0 + outer.2 && outer.1 <= inner.1 && inner.1 + inner.3 <= outer.1 + outer.3
}

fn intersects(a: Rect, b: Rect) -> bool {
    b.0 < a.0 + a.2 && a.0 < b.0 + b.2 && b.1 < a.1 + a.3 && a.1 < b.1 + b.3
}

/// HasSelectedDiagonalLine: whether the rectangle touches the line from the field's corner to the opposite one.
fn diagonal_hit(f: &SheetFieldDef, r: Rect) -> bool {
    let (x1, y1) = (f.x_pos as f64, f.y_pos as f64);
    let (x2, y2) = ((f.x_pos + f.width) as f64, (f.y_pos + f.height) as f64);
    let steps = (f.width.abs().max(f.height.abs())).max(1);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = (x1 + (x2 - x1) * t).round() as i32;
        let y = (y1 + (y2 - y1) * t).round() as i32;
        if contains(r, x, y) {
            return true;
        }
    }
    false
}

/// ValidNum.IsValid: Convert.ToInt32 of the text within the range.
pub fn valid_num(text: &str, min: i32, max: i32) -> bool {
    text.trim().parse::<i32>().is_ok_and(|v| v >= min && v <= max)
}

fn num(text: &str) -> i32 {
    text.trim().parse().unwrap_or(0)
}

/// float.Parse of a font size.
pub fn parse_font_size(text: &str) -> Option<f32> {
    text.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

/// The growth combo's items (SheetUtilL.FillComboGrowthBehavior for a non-dynamic sheet).
pub const GROWTH: [GrowthBehaviorEnum; 3] = [GrowthBehaviorEnum::None, GrowthBehaviorEnum::DownLocal, GrowthBehaviorEnum::DownGlobal];

/// The common position boxes.
#[derive(Clone, Debug, Default)]
pub struct Pos {
    pub x: String,
    pub y: String,
    pub w: String,
    pub h: String,
}

impl Pos {
    fn of(f: &SheetFieldDef) -> Pos {
        Pos { x: f.x_pos.to_string(), y: f.y_pos.to_string(), w: f.width.to_string(), h: f.height.to_string() }
    }
    fn valid(&self, y_max: i32, wh_min: i32, wh_max: i32) -> bool {
        valid_num(&self.x, -100, 2000) && valid_num(&self.y, -100, y_max) && valid_num(&self.w, wh_min, wh_max) && valid_num(&self.h, wh_min, wh_max)
    }
    fn put(&self, f: &mut SheetFieldDef) {
        f.x_pos = num(&self.x);
        f.y_pos = num(&self.y);
        f.width = num(&self.w);
        f.height = num(&self.h);
    }
}

/// Which field window, with its boxes.
#[derive(Clone, Debug)]
pub enum FieldWin {
    Static(StaticWin),
    Output(TextWin),
    Input(TextWin),
    Check(CheckWin),
    Line(ShapeWin),
    Rect(ShapeWin),
    Image(ImageWin),
    Sig(SigWin),
    Combo(ComboWin),
    PatImage(PatImageWin),
    Grid(GridWin),
    Special(SpecialWin),
    /// FormSheetFieldChart: a screen chart's type.
    ScreenChart(ChartWin),
    /// A field type not editable yet: shown read only.
    Other(SheetFieldDef),
}

/// The screen chart window (FormSheetFieldChart): permanent or primary teeth.
#[derive(Clone, Debug)]
pub struct ChartWin {
    pub field: SheetFieldDef,
    pub primary: bool,
}

/// The signature box window (FormSheetFieldSigBox), for patient and practice signature boxes.
#[derive(Clone, Debug)]
pub struct SigWin {
    pub field: SheetFieldDef,
    pub name: String,
    pub pos: Pos,
    pub required: bool,
    pub allow_electronic: bool,
    pub restrict_to_providers: bool,
    pub ui_label: String,
}

/// The grid window (FormSheetFieldGrid): the grid type shown, its position; the width and height follow the grid
/// type (only chart module sheets set them, and the growth behavior), and the treatment plan benefit grids may change
/// their growth behavior after a question.
#[derive(Clone, Debug)]
pub struct GridWin {
    pub field: SheetFieldDef,
    pub pos: Pos,
    /// Chart module sheets: width, height and growth behavior are the user's.
    pub chart: bool,
    /// TreatPlanBenefitsFamily / TreatPlanBenefitsIndividual: the "enable growth behavior" box.
    pub tp_benefits: bool,
    pub growth_enabled: bool,
    pub growth: GrowthBehaviorEnum,
}

/// FormSheetFieldGrid's question when the growth behavior box is checked.
pub const GRID_GROWTH_QUESTION: &str = "Changing the growth behavior of a grid element might produce unexpected results. Do you want to proceed?";

/// SheetFieldDef.NewGrid as the Grid button makes it (the window then sizes it).
pub fn new_grid(name: &str) -> SheetFieldDef {
    let mut f = new_field(SheetFieldType::Grid, name, "", 8.5, "", 0, 0, 100, 100);
    f.growth_behavior = GrowthBehaviorEnum::DownGlobal;
    f
}

/// FormSheetFieldGrid's Load: outside the chart module the grid's width becomes its columns' total (`width`, from
/// `Session::sheet_grid_width`) and its height the header and one row's; 24.3 writes these into the field itself, so
/// they stay even when the window is cancelled.
pub fn grid_window(sheet: &Sheet, f: &mut SheetFieldDef, width: i32) -> GridWin {
    let chart = is_chart_module(sheet.def.sheet_type);
    if !chart {
        f.width = width;
        if f.field_name != "EraClaimsPaid" {
            f.height = crate::sheets_fill::grids::grid_field_height(&f.field_name);
        }
    }
    let tp_benefits = f.field_name == "TreatPlanBenefitsFamily" || f.field_name == "TreatPlanBenefitsIndividual";
    GridWin { field: f.clone(), pos: Pos::of(f), chart, tp_benefits, growth_enabled: chart, growth: f.growth_behavior }
}

/// SheetFieldsAvailable.GetSpecial for the default layout: the special fields a sheet type offers, at their default
/// sizes (SheetFieldDef.NewSpecial).
pub fn specials_available(t: SheetTypeEnum) -> Vec<SheetFieldDef> {
    let sp = |name: &str, w: i32, h: i32| new_field(SheetFieldType::Special, name, "", 0.0, "Calibri", 0, 0, w, h);
    match t {
        SheetTypeEnum::PatientDashboardWidget => vec![sp("familyInsurance", 193, 80), sp("individualInsurance", 193, 160), sp("toothChart", 500, 370), sp("toothChartLegend", 640, 14)],
        SheetTypeEnum::TreatmentPlan | SheetTypeEnum::ReferralLetter => vec![sp("toothChart", 500, 370), sp("toothChartLegend", 640, 14)],
        SheetTypeEnum::ChartModule => vec![sp("ChartModuleTabs", 524, 259), sp("TreatmentNotes", 412, 69), sp("toothChart", 410, 307), sp("TrackToothProcDates", 329, 27)],
        _ => vec![],
    }
}

/// The special field window (FormSheetFieldSpecial): which special field (new ones only), its position and size, by
/// each special's rules (the tooth chart legend's fixed size outside dashboards; the chart module's tooth chart keeps
/// 410:307 from its width).
#[derive(Clone, Debug)]
pub struct SpecialWin {
    pub field: SheetFieldDef,
    pub pos: Pos,
    pub avail: Vec<SheetFieldDef>,
    pub sel: usize,
    pub is_new: bool,
    /// The help text under the boxes (labelSpecialInfo).
    pub info: String,
    /// Width and height can be typed (off for the legend outside dashboards).
    pub size_enabled: bool,
    /// The height box is read only (the chart module's tooth chart).
    pub height_readonly: bool,
    /// The chart module's tooth chart (minimum 410 by 307).
    pub chart_tooth: bool,
    pub growth: GrowthBehaviorEnum,
    dashboard: bool,
    chart: bool,
}

impl SpecialWin {
    /// FillFields for the selected special.
    fn fill(&mut self) {
        self.pos = Pos::of(&self.field);
        self.info.clear();
        self.size_enabled = true;
        self.height_readonly = false;
        self.chart_tooth = false;
        match self.avail.get(self.sel).map(|f| f.field_name.as_str()).unwrap_or("") {
            "toothChart" => {
                self.info = "The tooth chart will display a graphical toothchart based on which patient and treatment plan is selected. Fixed aspect ratio of 410/307".into();
                if self.chart {
                    self.height_readonly = true;
                    self.chart_tooth = true;
                }
            }
            "toothChartLegend" => {
                self.info = "The tooth chart legend shows what the colors on the tooth chart mean.".into();
                self.pos.w = "600".into();
                self.pos.h = "14".into();
                if !self.dashboard {
                    self.size_enabled = false;
                }
            }
            _ => {}
        }
    }

    /// listBoxAvailable_SelectedIndexChanged: a new field takes the picked special's defaults.
    pub fn select(&mut self, i: usize) {
        if !self.is_new || i >= self.avail.len() {
            return;
        }
        self.sel = i;
        self.field = self.avail[i].clone();
        self.fill();
    }

    /// SheetFilterChanged: the chart module's tooth chart height follows its width ((int)Math.Round(w*307)/410).
    pub fn width_changed(&mut self) {
        if self.chart && self.field.field_name == "toothChart" {
            let w: f64 = self.pos.w.trim().parse().unwrap_or(0.0);
            self.pos.h = ((w * 307.0).round_ties_even() as i64 / 410).to_string();
        }
    }
}

/// FormSheetFieldSpecial's Load for a new special field (the first available selected) or an existing one.
pub fn special_window(sheet: &Sheet, f: &SheetFieldDef, is_new: bool) -> SpecialWin {
    let t = sheet.def.sheet_type;
    let avail = specials_available(t);
    let (field, sel) = if is_new {
        (avail.first().cloned().unwrap_or_else(|| f.clone()), 0)
    } else {
        (f.clone(), avail.iter().position(|x| x.field_name == f.field_name).unwrap_or(0))
    };
    let mut w = SpecialWin {
        pos: Pos::of(&field),
        growth: field.growth_behavior,
        field,
        avail,
        sel,
        is_new,
        info: String::new(),
        size_enabled: true,
        height_readonly: false,
        chart_tooth: false,
        dashboard: super::is_dashboard(t),
        chart: is_chart_module(t),
    };
    w.fill();
    w
}

/// The patient image window (FormSheetFieldPatImage): which image category's picture the sheet shows.
#[derive(Clone, Debug)]
pub struct PatImageWin {
    pub field: SheetFieldDef,
    pub pos: Pos,
    /// The visible image categories (number, name), in order; the caller fills them (`pat_image_cats`).
    pub cats: Vec<(i64, String)>,
    pub sel: Option<usize>,
}

impl PatImageWin {
    /// FillCombo: the categories, with the field's own selected.
    pub fn set_cats(&mut self, cats: Vec<(i64, String)>) {
        self.sel = cats.iter().position(|c| c.0.to_string() == self.field.field_name);
        self.cats = cats;
    }
}

/// The combo box window (FormSheetFieldComboBox).
#[derive(Clone, Debug)]
pub struct ComboWin {
    pub field: SheetFieldDef,
    pub pos: Pos,
    pub tab_order: String,
    pub reportable: String,
    pub ui_label: String,
    /// The selected option kept from the field (24.3's _selectedOption; None for a new combo box).
    pub selected: Option<String>,
    pub options: Vec<String>,
    /// The Option box.
    pub option: String,
    /// The options list's selection.
    pub sel: Option<usize>,
}

/// The combo box window's "Pre-set options" list.
pub const COMBO_PRESETS: [&str; 6] = ["Clear", "Gender Identity", "Sexual Orientation", "Patient Race", "Patient Grade", "Urgency"];

impl ComboWin {
    /// A pre-set picked (listComboType_SelectionChangeCommitted): the options are replaced by the list's values. Err is
    /// 24.3's message (Gender Identity and Sexual Orientation need public health on and SNOMED CT codes); the options
    /// are cleared either way.
    pub fn preset(&mut self, name: &str, hide_public_health: bool, snomed_count: i64) -> std::result::Result<(), String> {
        self.options.clear();
        self.sel = None;
        if name == "Gender Identity" || name == "Sexual Orientation" {
            if hide_public_health {
                return Err(format!("Public Health is required to use {name}. Turn on Public Health in the Show Features window"));
            }
            if snomed_count == 0 {
                return Err(format!("SNOMEDCT codes must be downloaded to use {name}. SNOMEDCT codes can be imported from the Code Systems Importer window"));
            }
        }
        let values: &[&str] = match name {
            "Gender Identity" => &["Male", "Female", "TransgenderMale", "TransgenderFemale", "Genderqueer", "AdditionalGenderCategory", "ChooseNotToDisclose"],
            "Sexual Orientation" => &["GayLesbian", "Straight", "Bisexual", "AdditionalOrientation", "DontKnow", "ChooseNotToDisclose"],
            "Patient Race" => &["Unknown", "Multiracial", "HispanicLatino", "AfricanAmerican", "White", "HawaiiOrPacIsland", "AmericanIndian", "Asian", "Other", "Aboriginal", "BlackHispanic"],
            "Patient Grade" => &[
                "Unknown", "First", "Second", "Third", "Fourth", "Fifth", "Sixth", "Seventh", "Eighth", "Ninth", "Tenth", "Eleventh", "Twelfth", "PrenatalWIC", "PreK", "Kindergarten", "Other",
            ],
            "Urgency" => &["Unknown", "NoProblems", "NeedsCare", "Urgent"],
            _ => &[],
        };
        self.options = values.iter().map(|v| v.to_string()).collect();
        Ok(())
    }

    /// Add (or Enter in the Option box): a non-blank option is appended and the box cleared.
    pub fn add(&mut self) {
        if self.option.trim().is_empty() {
            return;
        }
        self.options.push(std::mem::take(&mut self.option));
    }

    pub fn remove(&mut self) {
        if let Some(i) = self.sel.filter(|i| *i < self.options.len()) {
            self.options.remove(i);
            self.sel = None;
        }
    }

    pub fn up(&mut self) {
        if let Some(i) = self.sel.filter(|i| *i > 0 && *i < self.options.len()) {
            self.options.swap(i, i - 1);
            self.sel = Some(i - 1);
        }
    }

    pub fn down(&mut self) {
        if let Some(i) = self.sel.filter(|i| *i + 1 < self.options.len()) {
            self.options.swap(i, i + 1);
            self.sel = Some(i + 1);
        }
    }
}

/// The static text window (FormSheetFieldStatic).
#[derive(Clone, Debug)]
pub struct StaticWin {
    pub field: SheetFieldDef,
    pub value: String,
    pub font_name: String,
    pub font_size: String,
    pub bold: bool,
    pub growth: Option<usize>,
    pub align: usize,
    pub pos: Pos,
    pub payment_option: bool,
    pub color: i32,
    pub locked: bool,
    pub in_mobile: bool,
}

/// The output and input windows (FormSheetFieldOutput, FormSheetFieldInput).
#[derive(Clone, Debug)]
pub struct TextWin {
    pub field: SheetFieldDef,
    pub names: Vec<&'static str>,
    pub sel: Option<usize>,
    pub font_name: String,
    pub font_size: String,
    pub bold: bool,
    pub growth: Option<usize>,
    pub align: usize,
    pub pos: Pos,
    pub color: i32,
    pub locked: bool,
    pub ui_label: String,
    /// Input only.
    pub required: bool,
    pub tab_order: String,
    pub reportable: String,
    pub auto_note: Option<(i64, String)>,
    pub is_new: bool,
}

/// The line and rectangle windows.
#[derive(Clone, Debug)]
pub struct ShapeWin {
    pub field: SheetFieldDef,
    pub pos: Pos,
    pub payment_option: bool,
    pub color: i32,
}

/// The image window (FormSheetFieldImage).
#[derive(Clone, Debug)]
pub struct ImageWin {
    pub field: SheetFieldDef,
    pub file: String,
    pub files: Vec<String>,
    pub pos: Pos,
    pub keep_ratio: bool,
    /// The picture's size, when the file could be read.
    pub image_size: Option<(i32, i32)>,
}

/// The check box window (FormSheetFieldCheckBox).
#[derive(Clone, Debug)]
pub struct CheckWin {
    pub field: SheetFieldDef,
    pub names: Vec<String>,
    pub sel: Option<usize>,
    pub radio_values: Vec<&'static str>,
    pub radio_sel: Option<usize>,
    pub pos: Pos,
    pub required: bool,
    pub tab_order: String,
    pub reportable: String,
    pub group: String,
    pub groups: Vec<String>,
    pub ui_label_misc: String,
    pub ui_label_misc_radio: String,
    pub ui_label: String,
    pub ui_label_nonmisc: String,
    pub item_override: String,
    pub check_override: String,
    pub medical_override: String,
    /// Medical history: the allergy or problem list and its selection, and Yes/No.
    pub medical: Vec<String>,
    pub medical_sel: Option<usize>,
    pub yes: bool,
}

impl CheckWin {
    fn sel_name(&self) -> &str {
        self.sel.and_then(|i| self.names.get(i)).map_or("", |s| s.as_str())
    }
    pub fn is_misc(&self) -> bool {
        self.sel_name() == "misc"
    }
    /// groupRadio: a non-misc field with radio values (not on a medical history).
    pub fn shows_radio(&self, t: SheetTypeEnum) -> bool {
        let n = self.sel_name();
        self.sel.is_some() && n != "misc" && t != SheetTypeEnum::MedicalHistory && !self.radio_values.is_empty()
    }
    pub fn shows_medical(&self, t: SheetTypeEnum) -> bool {
        t == SheetTypeEnum::MedicalHistory && (self.sel_name() == "allergy" || self.sel_name() == "problem")
    }
    /// labelUiLabelMobileCheckBoxNonMisc: a plain check box (no radio values) on a mobile sheet.
    pub fn shows_nonmisc_label(&self, t: SheetTypeEnum) -> bool {
        let n = self.sel_name();
        self.sel.is_some() && n != "misc" && t != SheetTypeEnum::MedicalHistory && self.radio_values.is_empty() && is_mobile_allowed(t)
    }
}

fn font_or_missing(name: &str) -> String {
    name.to_string()
}

impl FieldWin {
    /// Opens the window for a field (new or existing). `lists` supplies the allergy and problem names.
    pub fn open(sheet: &Sheet, f: &SheetFieldDef, is_new: bool, lists: &MedicalLists) -> FieldWin {
        use SheetFieldType as T;
        let t = sheet.def.sheet_type;
        let growth = |g: GrowthBehaviorEnum| GROWTH.iter().position(|x| *x == g);
        match f.field_type {
            T::StaticText => FieldWin::Static(StaticWin {
                field: f.clone(),
                value: super::crlf(&f.field_value),
                font_name: font_or_missing(&f.font_name),
                font_size: super::xml::float_text(f.font_size),
                bold: f.font_is_bold,
                growth: growth(f.growth_behavior),
                align: f.text_align.clamp(0, 2) as usize,
                pos: Pos::of(f),
                payment_option: f.is_payment_option,
                color: f.item_color,
                locked: if is_new { true } else { f.is_locked },
                in_mobile: f.tab_order_mobile >= 1,
            }),
            T::OutputText | T::InputField => {
                let kind = if f.field_type == T::OutputText { avail::Kind::Out } else { avail::Kind::In };
                let names: Vec<&'static str> = avail::fields(t, kind).to_vec();
                let sel = if kind == avail::Kind::Out {
                    names.iter().position(|n| *n == f.field_name)
                } else {
                    names.iter().rposition(|n| f.field_name.starts_with(n))
                };
                let auto_note = f.field_value.find("AutoNoteNum:").map(|_| {
                    let n: i64 = f.field_value[f.field_value.find(':').unwrap_or(0) + 1..].trim().parse().unwrap_or(0);
                    (n, lists.auto_note_name(n))
                });
                let w = TextWin {
                    field: f.clone(),
                    names,
                    sel,
                    font_name: font_or_missing(&f.font_name),
                    font_size: super::xml::float_text(f.font_size),
                    bold: f.font_is_bold,
                    growth: growth(f.growth_behavior),
                    align: f.text_align.clamp(0, 2) as usize,
                    pos: Pos::of(f),
                    color: f.item_color,
                    locked: if is_new { true } else { f.is_locked },
                    ui_label: f.ui_label_mobile.clone(),
                    required: f.is_required,
                    tab_order: f.tab_order.to_string(),
                    reportable: if f.field_name.starts_with("misc") { f.reportable_name.clone() } else { String::new() },
                    auto_note,
                    is_new,
                };
                if kind == avail::Kind::Out {
                    let mut w = w;
                    // listFields_SelectedIndexChanged runs while loading; the saved label then wins only if not empty.
                    if w.ui_label.is_empty() {
                        w.ui_label = output_label(w.sel.map_or("", |i| w.names[i])).unwrap_or_default();
                    }
                    FieldWin::Output(w)
                } else {
                    FieldWin::Input(w)
                }
            }
            T::Line | T::Rectangle => {
                let w = ShapeWin { field: f.clone(), pos: Pos::of(f), payment_option: f.is_payment_option, color: f.item_color };
                if f.field_type == T::Line {
                    FieldWin::Line(w)
                } else {
                    FieldWin::Rect(w)
                }
            }
            T::Image => FieldWin::Image(ImageWin { field: f.clone(), file: f.field_name.clone(), files: vec![], pos: Pos::of(f), keep_ratio: true, image_size: None }),
            T::CheckBox => {
                let mut names: Vec<String> = avail::fields(t, avail::Kind::Check).iter().map(|s| s.to_string()).collect();
                if f.field_name == "FluorideProc" || f.field_name == "AssessmentProc" || f.field_name.starts_with("Proc:") {
                    names.push(f.field_name.clone());
                }
                let sel = names.iter().rposition(|n| f.field_name.starts_with(n.as_str()));
                let mut groups: Vec<String> = vec![];
                for x in &sheet.fields {
                    if !x.radio_button_group.is_empty() && !groups.contains(&x.radio_button_group) {
                        groups.push(x.radio_button_group.clone());
                    }
                }
                let mut w = CheckWin {
                    field: f.clone(),
                    names,
                    sel,
                    radio_values: vec![],
                    radio_sel: None,
                    pos: Pos::of(f),
                    required: f.is_required,
                    tab_order: f.tab_order.to_string(),
                    reportable: if f.field_name.starts_with("misc") { f.reportable_name.clone() } else { String::new() },
                    group: f.radio_button_group.clone(),
                    groups,
                    ui_label_misc: f.ui_label_mobile.clone(),
                    ui_label_misc_radio: f.ui_label_mobile_radio_button.clone(),
                    ui_label: f.ui_label_mobile.clone(),
                    ui_label_nonmisc: f.ui_label_mobile_radio_button.clone(),
                    item_override: f.ui_label_mobile_radio_button.clone(),
                    check_override: String::new(),
                    medical_override: f.ui_label_mobile.clone(),
                    medical: vec![],
                    medical_sel: None,
                    yes: true,
                };
                if t == SheetTypeEnum::MedicalHistory && f.radio_button_value == "N" {
                    w.yes = false;
                }
                let label = if w.yes { "Yes" } else { "No" };
                if f.ui_label_mobile_radio_button != label {
                    w.check_override = f.ui_label_mobile_radio_button.clone();
                }
                check_select(&mut w, sheet, lists);
                FieldWin::Check(w)
            }
            T::PatImage => FieldWin::PatImage(PatImageWin { field: f.clone(), pos: Pos::of(f), cats: vec![], sel: None }),
            T::SigBox | T::SigBoxPractice => FieldWin::Sig(SigWin {
                field: f.clone(),
                name: f.field_name.clone(),
                pos: Pos::of(f),
                required: f.is_required,
                allow_electronic: f.can_electronically_sign,
                restrict_to_providers: f.is_sig_prov_restricted,
                ui_label: f.ui_label_mobile.clone(),
            }),
            T::ComboBox => {
                let (selected, options) = if f.field_value.is_empty() {
                    (None, vec![])
                } else {
                    let mut parts = f.field_value.split(';');
                    let sel = parts.next().unwrap_or("").to_string();
                    let opts = parts.next().unwrap_or("").split('|').filter(|o| !o.trim().is_empty()).map(|o| o.to_string()).collect();
                    (Some(sel), opts)
                };
                FieldWin::Combo(ComboWin {
                    field: f.clone(),
                    pos: Pos::of(f),
                    tab_order: f.tab_order.to_string(),
                    reportable: f.reportable_name.clone(),
                    ui_label: f.ui_label_mobile.clone(),
                    selected,
                    options,
                    option: String::new(),
                    sel: None,
                })
            }
            T::Special => FieldWin::Special(special_window(sheet, f, is_new)),
            T::ScreenChart => {
                let mut field = f.clone();
                field.field_value = crate::screening::chart_field_load(&f.field_value);
                let primary = field.field_value.starts_with('1');
                FieldWin::ScreenChart(ChartWin { field, primary })
            }
            _ => FieldWin::Other(f.clone()),
        }
    }
}

/// The output window's label for a picked field (listFields_SelectedIndexChanged), if it sets one.
pub fn output_label(name: &str) -> Option<String> {
    match name {
        "dateTime.Today" => Some("Date".into()),
        "patient.nameFL" => Some("Full Name".into()),
        _ => None,
    }
}

/// The output window: a field picked in the list.
pub fn output_pick(w: &mut TextWin, i: usize) {
    w.sel = Some(i);
    if let Some(l) = output_label(w.names[i]) {
        w.ui_label = l;
    }
}

/// The input window: a field picked in the list (listFields_SelectionChangeCommitted).
pub fn input_pick(w: &mut TextWin, i: usize) {
    w.sel = Some(i);
    let name = w.names[i];
    if name == "misc" {
        w.reportable = w.field.reportable_name.clone();
        w.ui_label = "Misc".into();
    } else {
        w.reportable.clear();
    }
    w.ui_label = if let Some(n) = name.strip_prefix("inputMed").and_then(|n| n.parse::<i32>().ok()) {
        format!("Input Medication {n}")
    } else {
        match name {
            "Birthdate" => "Birthdate".into(),
            "FName" => "First Name".into(),
            "LName" => "Last Name".into(),
            "ICEName" => "Emergency Contact Name".into(),
            "ICEPhone" => "Emergency Phone".into(),
            "toothNum" => "Tooth Number(s)".into(),
            "MiddleI" => "Middle Initial".into(),
            "Preferred" => "Preferred Name".into(),
            n if n.starts_with("inputMed") => w.ui_label.clone(),
            n => n.to_string(),
        }
    };
    w.auto_note = None;
}

/// The input window's Auto Note pick: clears the field list (and a misc field's reportable name) and the label.
pub fn input_auto_note(w: &mut TextWin, num: i64, name: &str) {
    w.auto_note = Some((num, name.to_string()));
    if w.sel.is_some_and(|i| w.names[i] == "misc") {
        w.reportable.clear();
    }
    w.sel = None;
    w.ui_label.clear();
}

/// The allergy and problem lists and auto note names a check box or input window needs.
#[derive(Clone, Debug, Default)]
pub struct MedicalLists {
    pub allergies: Vec<String>,
    pub problems: Vec<String>,
    pub auto_notes: Vec<(i64, String)>,
}

impl MedicalLists {
    fn auto_note_name(&self, n: i64) -> String {
        self.auto_notes.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_default()
    }
}

/// The check box window's listFields_SelectedIndexChanged: fills the radio values or the medical list.
pub fn check_select(w: &mut CheckWin, sheet: &Sheet, lists: &MedicalLists) {
    let t = sheet.def.sheet_type;
    w.radio_values.clear();
    w.radio_sel = None;
    w.medical.clear();
    w.medical_sel = None;
    let name = w.sel_name().to_string();
    if w.sel.is_none() {
        return;
    }
    if t == SheetTypeEnum::MedicalHistory && (name == "allergy" || name == "problem") {
        let pick = w.field.field_name.get(8.min(w.field.field_name.len())..).unwrap_or("").to_string();
        w.medical = if name == "allergy" { lists.allergies.clone() } else { lists.problems.clone() };
        w.medical_sel = w.medical.iter().position(|m| *m == pick);
    }
    if name == "misc" {
        w.reportable = w.field.reportable_name.clone();
        return;
    }
    if t == SheetTypeEnum::MedicalHistory {
        return;
    }
    w.reportable.clear();
    w.radio_values = avail::radio(&name).to_vec();
    if w.radio_values.is_empty() {
        return;
    }
    w.radio_sel = w.radio_values.iter().position(|v| *v == w.field.radio_button_value);
    let group = sheet.fields.iter().find(|x| x.field_type == SheetFieldType::CheckBox && !x.field_name.is_empty() && x.field_name == name && x.language == w.field.language);
    w.ui_label = group.map_or(String::new(), |g| g.ui_label_mobile.clone());
}

/// A field window's OK: the field as saved, or 24.3's message.
pub fn field_save(win: &FieldWin, sheet: &mut Sheet) -> std::result::Result<SheetFieldDef, String> {
    let d = &sheet.def;
    let y_max = height_total(d) - 1;
    let fix = || Err("Please fix data entry errors first.".to_string());
    match win {
        FieldWin::Static(w) => {
            if !w.pos.valid(y_max, 1, 2000) {
                return fix();
            }
            if w.value.is_empty() {
                return Err("Please set a field value first.".into());
            }
            let bad: Vec<String> = w.value.chars().filter(|c| (*c as u32) < 0x20 && !matches!(c, '\t' | '\r' | '\n')).map(|c| format!("{:?}", c)).collect();
            if !bad.is_empty() {
                return Err(format!("Invalid characters found. Please remove or replace the following: {}", bad.join(", ")));
            }
            if w.font_name.is_empty() {
                return Err("Please select a font name first.".into());
            }
            let Some(size) = parse_font_size(&w.font_size) else { return Err("Font size is invalid.".into()) };
            if size < 2.0 {
                return Err("Font size is invalid.".into());
            }
            let mut f = w.field.clone();
            f.field_value = w.value.clone();
            f.font_name = w.font_name.clone();
            f.font_size = size;
            f.font_is_bold = w.bold;
            w.pos.put(&mut f);
            f.growth_behavior = w.growth.map_or(GrowthBehaviorEnum::None, |i| GROWTH[i]);
            f.text_align = w.align as i32;
            f.is_payment_option = w.payment_option;
            f.item_color = w.color;
            f.is_locked = w.locked;
            f.tab_order_mobile = if w.in_mobile && is_mobile_allowed(d.sheet_type) { 1 } else { 0 };
            Ok(f)
        }
        FieldWin::Output(w) => {
            if !(valid_num(&w.pos.x, -100, 2000) && valid_num(&w.pos.y, -100, y_max) && valid_num(&w.pos.w, -100, 2000) && valid_num(&w.pos.h, -100, 2000)) {
                return fix();
            }
            let Some(i) = w.sel else { return Err("Please select a field name first.".into()) };
            if w.font_name.is_empty() {
                return Err("Please select a font name first.".into());
            }
            let Some(size) = parse_font_size(&w.font_size) else { return Err("Font size is invalid.".into()) };
            if size < 2.0 {
                return Err("Font size must be greater than 2.".into());
            }
            let mut f = w.field.clone();
            f.field_name = w.names[i].to_string();
            f.font_name = w.font_name.clone();
            f.font_size = size;
            f.font_is_bold = w.bold;
            w.pos.put(&mut f);
            f.growth_behavior = w.growth.map_or(GrowthBehaviorEnum::None, |i| GROWTH[i]);
            f.text_align = w.align as i32;
            f.item_color = w.color;
            f.is_locked = w.locked;
            f.ui_label_mobile = w.ui_label.clone();
            Ok(f)
        }
        FieldWin::Input(w) => {
            if !w.pos.valid(y_max, 1, 2000) || !valid_num(&w.tab_order, -100, 2000) {
                return fix();
            }
            if w.sel.is_none() && w.auto_note.as_ref().is_none_or(|a| a.0 == 0) {
                return Err("Please select a field name first.".into());
            }
            if w.font_name.is_empty() {
                return Err("Please select a font name first.".into());
            }
            if d.sheet_type == SheetTypeEnum::ExamSheet && (w.reportable.contains(';') || w.reportable.contains(':')) {
                return Err("Reportable name for Exam Sheet fields may not contain a ':' or a ';'.".into());
            }
            let Some(size) = parse_font_size(&w.font_size) else { return Err("Font size is invalid.".into()) };
            if size < 2.0 {
                return Err("Font size must be greater than 2.".into());
            }
            let mut f = w.field.clone();
            match w.sel {
                None => {
                    let (n, name) = w.auto_note.clone().unwrap_or_default();
                    f.field_name = format!("AutoNote: {name}");
                    f.field_value = format!("AutoNoteNum:{n}");
                }
                Some(i) => {
                    f.field_name = w.names[i].to_string();
                    f.field_value = String::new();
                }
            }
            f.reportable_name = w.reportable.clone();
            f.font_name = w.font_name.clone();
            f.font_size = size;
            f.font_is_bold = w.bold;
            w.pos.put(&mut f);
            f.growth_behavior = w.growth.map_or(GrowthBehaviorEnum::None, |i| GROWTH[i]);
            f.is_required = w.required;
            f.tab_order = num(&w.tab_order);
            f.ui_label_mobile = w.ui_label.clone();
            Ok(f)
        }
        FieldWin::Line(w) => {
            if !(valid_num(&w.pos.x, -100, 2000) && valid_num(&w.pos.y, -100, y_max) && valid_num(&w.pos.w, -2000, 2000) && valid_num(&w.pos.h, -2000, 2000)) {
                return fix();
            }
            let mut f = w.field.clone();
            w.pos.put(&mut f);
            f.is_payment_option = w.payment_option;
            f.item_color = w.color;
            Ok(f)
        }
        FieldWin::Rect(w) => {
            if !w.pos.valid(y_max, 1, 2000) {
                return fix();
            }
            let mut f = w.field.clone();
            w.pos.put(&mut f);
            f.item_color = w.color;
            Ok(f)
        }
        FieldWin::Image(w) => {
            if !(valid_num(&w.pos.x, -100, 2000) && valid_num(&w.pos.y, -100, y_max.min(20000)) && valid_num(&w.pos.w, 1, 4000) && valid_num(&w.pos.h, 1, 4000)) {
                return fix();
            }
            if w.file.is_empty() {
                return Err("Please enter a file name first.".into());
            }
            if w.image_size.is_none() && w.file != "Patient Info.gif" {
                return Err("Image file does not exist.".into());
            }
            let mut f = w.field.clone();
            f.field_name = w.file.clone();
            w.pos.put(&mut f);
            Ok(f)
        }
        FieldWin::Check(w) => check_save(w, sheet),
        FieldWin::Grid(w) => {
            if w.growth == GrowthBehaviorEnum::FillDownFitColumns && w.field.field_name != "ProgressNotes" {
                return Err("FillDownFitColumns can only be selected for the ProgressNotes grid.".into());
            }
            if !w.pos.valid(2000, 1, 2000) {
                return fix();
            }
            let mut f = w.field.clone();
            f.x_pos = num(&w.pos.x);
            f.y_pos = num(&w.pos.y);
            if w.chart {
                f.height = num(&w.pos.h);
                f.width = num(&w.pos.w);
                f.growth_behavior = w.growth;
            }
            if w.tp_benefits {
                f.growth_behavior = w.growth;
            }
            Ok(f)
        }
        FieldWin::Special(w) => {
            // SaveAndClose: the four boxes valid (the chart module's tooth chart at least 410 by 307), nothing else.
            let (wmin, hmin) = if w.chart_tooth { (410, 307) } else { (1, 1) };
            if !(valid_num(&w.pos.x, -100, 2000) && valid_num(&w.pos.y, -100, y_max) && valid_num(&w.pos.w, wmin, 2000) && valid_num(&w.pos.h, hmin, 2000)) {
                return fix();
            }
            let mut f = w.field.clone();
            w.pos.put(&mut f);
            f.growth_behavior = w.growth;
            Ok(f)
        }
        FieldWin::PatImage(w) => {
            if !w.pos.valid(y_max, 1, 2000) {
                return fix();
            }
            let Some(i) = w.sel else { return Err("Please select an image category first.".into()) };
            let mut f = w.field.clone();
            f.field_name = w.cats[i].0.to_string();
            w.pos.put(&mut f);
            Ok(f)
        }
        FieldWin::Sig(w) => {
            if !w.pos.valid(y_max, 1, 2000) {
                return fix();
            }
            if w.required && w.restrict_to_providers {
                return Err("You may not require signature boxes that are restricted to providers.".into());
            }
            let mut f = w.field.clone();
            w.pos.put(&mut f);
            f.is_required = w.required;
            f.can_electronically_sign = w.allow_electronic;
            f.is_sig_prov_restricted = w.restrict_to_providers;
            f.ui_label_mobile = w.ui_label.clone();
            f.field_name = w.name.clone();
            Ok(f)
        }
        FieldWin::Combo(w) => {
            // 24.3 does not check the tab order box (an unreadable number stops its save with an error); refused here.
            if !(valid_num(&w.pos.x, -100, 2000) && valid_num(&w.pos.y, -100, y_max) && valid_num(&w.pos.w, 1, 2000) && valid_num(&w.pos.h, -100, 2000))
                || (!w.tab_order.trim().is_empty() && w.tab_order.trim().parse::<i32>().is_err())
            {
                return fix();
            }
            let mut f = w.field.clone();
            // The pre-set list's selection is cleared after each pick, so the name is always blank.
            f.field_name = String::new();
            w.pos.put(&mut f);
            f.tab_order = num(&w.tab_order);
            f.reportable_name = w.reportable.clone();
            f.ui_label_mobile = w.ui_label.clone();
            f.field_value = format!("{};{}", w.selected.clone().unwrap_or_default(), w.options.join("|"));
            Ok(f)
        }
        FieldWin::ScreenChart(w) => {
            let mut f = w.field.clone();
            f.field_value = crate::screening::chart_field_save(&w.field.field_value, w.primary);
            Ok(f)
        }
        FieldWin::Other(f) => Ok(f.clone()),
    }
}

fn check_save(w: &CheckWin, sheet: &mut Sheet) -> std::result::Result<SheetFieldDef, String> {
    let t = sheet.def.sheet_type;
    let y_max = height_total(&sheet.def) - 1;
    if !w.pos.valid(y_max, 1, 2000) || !valid_num(&w.tab_order, -100, 2000) {
        return Err("Please fix data entry errors first.".into());
    }
    let Some(i) = w.sel else { return Err("Please select a field name first.".into()) };
    if t == SheetTypeEnum::ExamSheet {
        if w.reportable.contains(';') || w.reportable.contains(':') {
            return Err("Reportable name for Exam Sheet fields may not contain a ':' or a ';'.".into());
        }
        if w.group.contains(';') || w.group.contains(':') {
            return Err("Radio button group name for Exam Sheet fields may not contain a ':' or a ';'.".into());
        }
    }
    let mut name = w.names[i].clone();
    let mut radio_value = String::new();
    let mut radio_item = String::new();
    let medical_visible = w.shows_medical(t);
    let medical_name = w.medical_sel.and_then(|m| w.medical.get(m)).cloned().unwrap_or_default();
    if t == SheetTypeEnum::MedicalHistory && name != "misc" {
        if medical_visible {
            if w.medical_sel.is_none() {
                return Err(if name == "allergy" { "Please select an allergy first.".into() } else { "Please select a problem first.".into() });
            }
            name = format!("{name}:{medical_name}");
        }
        if !w.yes || name.starts_with("checkMed") {
            radio_value = "N".into();
            radio_item = if w.check_override.is_empty() { "No".into() } else { w.check_override.clone() };
        } else {
            radio_value = "Y".into();
            radio_item = if w.check_override.is_empty() { "Yes".into() } else { w.check_override.clone() };
        }
    }
    let radio = w.shows_radio(t);
    if radio && w.radio_sel.is_none() {
        return Err("Please select a Radio Button Value first.".into());
    }
    let mut f = w.field.clone();
    f.field_name = name.clone();
    f.reportable_name = w.reportable.clone();
    w.pos.put(&mut f);
    f.radio_button_group = String::new();
    f.ui_label_mobile = String::new();
    f.ui_label_mobile_radio_button = String::new();
    f.radio_button_value = radio_value;
    let key = f.sheet_field_def_num;
    let lang = f.language.clone();
    let set_group_caption = |f: &mut SheetFieldDef, caption: &str, fields: &mut Vec<SheetFieldDef>| {
        f.ui_label_mobile = caption.to_string();
        for x in fields.iter_mut().filter(|x| x.field_type == SheetFieldType::CheckBox && !x.field_name.is_empty() && x.field_name == f.field_name && x.language == lang && x.sheet_field_def_num != key) {
            x.ui_label_mobile = caption.to_string();
        }
    };
    if radio {
        set_group_caption(&mut f, &w.ui_label, &mut sheet.fields);
        if !w.item_override.is_empty() {
            f.ui_label_mobile_radio_button = w.item_override.clone();
        }
        if let Some(r) = w.radio_sel {
            f.radio_button_value = w.radio_values[r].to_string();
        }
    } else if w.is_misc() {
        f.radio_button_group = w.group.clone();
        f.ui_label_mobile = w.ui_label_misc.clone();
        f.ui_label_mobile_radio_button = w.ui_label_misc_radio.clone();
        let (g, cap) = (f.radio_button_group.clone(), f.ui_label_mobile.clone());
        for x in sheet.fields.iter_mut().filter(|x| x.field_type == SheetFieldType::CheckBox && !x.radio_button_group.is_empty() && x.radio_button_group == g && x.language == lang) {
            x.ui_label_mobile = cap.clone();
        }
    } else if t == SheetTypeEnum::MedicalHistory && !name.starts_with("checkMed") {
        let mut caption = medical_name.clone();
        if medical_visible && is_mobile_allowed(t) && !w.medical_override.is_empty() {
            caption = w.medical_override.clone();
        }
        set_group_caption(&mut f, &caption, &mut sheet.fields);
        f.ui_label_mobile_radio_button = radio_item;
    } else if w.shows_nonmisc_label(t) {
        f.ui_label_mobile_radio_button = w.ui_label_nonmisc.clone();
    }
    f.is_required = w.required;
    f.tab_order = num(&w.tab_order);
    Ok(f)
}

/// The new field each Add button starts its window with (24.3's SheetFieldDef.New... calls).
pub fn new_for_button(d: &SheetDef, t: SheetFieldType) -> SheetFieldDef {
    use SheetFieldType as T;
    let h = fonts::height(&d.font_name, d.font_size);
    match t {
        T::OutputText => new_field(T::OutputText, "", "", d.font_size, &d.font_name, 0, 0, 100, h),
        T::InputField => new_field(T::InputField, "", "", d.font_size, &d.font_name, 0, 0, 100, h),
        T::StaticText => new_field(T::StaticText, "", "", d.font_size, &d.font_name, 0, 0, 100, h),
        T::CheckBox => new_field(T::CheckBox, "", "", 0.0, "", 0, 0, 11, 11),
        T::Image => new_field(T::Image, "", "", 0.0, "", 0, 0, 100, 100),
        T::Line => new_field(T::Line, "", "", 0.0, "", 0, 0, 0, 0),
        T::Rectangle => new_field(T::Rectangle, "", "", 0.0, "", 0, 0, 0, 0),
        T::SigBox | T::SigBoxPractice => new_field(t, "", "", 0.0, "", 0, 0, 364, 81),
        T::PatImage => new_field(T::PatImage, "", "", 0.0, "", 0, 0, 100, 100),
        T::ComboBox => new_field(T::ComboBox, "", "", 0.0, "", 0, 0, 155, 19),
        _ => new_field(t, "", "", 0.0, "", 0, 0, 0, 0),
    }
}

/// The message an Add button gives instead of its window, when the sheet type offers no fields of that kind.
pub fn add_refusal(t: SheetTypeEnum, field: SheetFieldType) -> Option<&'static str> {
    match field {
        SheetFieldType::OutputText if avail::fields(t, avail::Kind::Out).is_empty() => Some("There are no output fields available for this type of sheet."),
        SheetFieldType::InputField if avail::fields(t, avail::Kind::In).is_empty() => Some("There are no input fields available for this type of sheet."),
        SheetFieldType::CheckBox if avail::fields(t, avail::Kind::Check).is_empty() => Some("There are no checkbox fields available for this type of sheet."),
        _ => None,
    }
}

/// The static text window's field list (EnumStaticTextField, not obsolete, the letter-only ones on letters only).
pub fn static_fields(t: SheetTypeEnum) -> Vec<&'static str> {
    let letters = t == SheetTypeEnum::PatientLetter || t == SheetTypeEnum::ReferralLetter;
    avail::STATIC_FIELDS
        .iter()
        .filter(|(n, _, obsolete)| !obsolete && (letters || !["apptDateMonthSpelled", "apptProcs", "apptProvNameFormal"].contains(n)))
        .filter(|(n, _, _)| !(super::is_dashboard(t) && *n == "patientPortalCredentials"))
        .map(|(_, d, _)| *d)
        .collect()
}

/// What Save needs to do next.
#[derive(Debug, PartialEq)]
pub enum SaveOutcome {
    Saved,
    /// Public health is off: these patient form fields were removed (24.3 says so and goes on).
    SavedRemoved(String),
    /// The revision went up and eClipboard rules ask patients to fill this sheet out once: 24.3 asks whether to force
    /// them to fill it out again (EClipboard prompt), then saves with `sheet_editor_save_eclipboard`. The removal
    /// message, if any, comes first.
    AskEClipboard(Option<String>),
}

/// The eClipboard question's text (an input box with one check box, OK and Cancel).
pub const ECLIPBOARD_QUESTION: &str = "At least one eClipboard sheet currently uses this Sheet Def. If you check the box and press 'OK', patients will be forced to fill this form out again the next time they check in using eClipboard.";
pub const ECLIPBOARD_CHECK: &str = "Force patients to fill out again";
/// The Yes/No question when the box is checked.
pub const ECLIPBOARD_SURE: &str = "Are you sure you want to force all patients to fill out this form again? Clicking 'No' will not update the eClipboard version of this sheet.";

impl Session {
    /// Whether eClipboard rules use a sheet (EClipboardSheetDefs.IsSheetDefInUse).
    pub fn sheet_eclipboard_in_use(&mut self, sheet_def_num: i64) -> Result<bool> {
        Ok(!self.db.rows("SELECT EClipboardSheetDefNum FROM eclipboardsheetdef WHERE SheetDefNum = ? LIMIT 1", (sheet_def_num,))?.is_empty())
    }

    /// The editor's Save (butSave_Click): the checks of ValidateInOK, the mobile designer's order written into the
    /// sheet, web forms (none: 24.3 asks the vendor's server, which this program does not use), then the revision
    /// number (one more when fields were added or removed or static text changed) and the rows.
    pub fn sheet_editor_save(&mut self, e: &mut Editor) -> Result<SaveOutcome> {
        let hide_public_health = self.db.pref("EasyHidePublicHealth")?.as_deref() == Some("1");
        let removed = validate(&mut e.sheet, hide_public_health).map_err(crate::Error)?;
        let ro = e.is_internal;
        e.mobile.merge(&mut e.sheet, true, ro).map_err(crate::Error)?;
        if let Some(stored) = self.sheet_load(e.sheet.def.sheet_def_num)?.filter(|_| e.sheet.def.sheet_def_num != 0) {
            let changed = e.sheet.fields.iter().filter(|f| f.field_type == SheetFieldType::StaticText).any(|f| {
                stored.fields.iter().find(|o| o.sheet_field_def_num == f.sheet_field_def_num).is_some_and(|o| o.field_value != f.field_value)
            });
            if stored.fields.len() != e.sheet.fields.len() || changed {
                e.sheet.def.rev_id += 1;
                if !self.sheet_eclipboard_once(e.sheet.def.sheet_def_num)?.is_empty() {
                    return Ok(SaveOutcome::AskEClipboard(removed));
                }
            }
        }
        self.sheet_editor_write(e)?;
        Ok(match removed {
            Some(m) => SaveOutcome::SavedRemoved(m),
            None => SaveOutcome::Saved,
        })
    }

    fn sheet_eclipboard_once(&mut self, sheet_def_num: i64) -> Result<Vec<cd_model::EClipboardSheetDef>> {
        Ok(self.db.select::<cd_model::EClipboardSheetDef>("WHERE SheetDefNum = ? AND Frequency = ?", (sheet_def_num, cd_model::EnumEClipFreq::Once.0))?)
    }

    /// After the eClipboard question was answered OK: `force` when the box was checked and the second question
    /// answered Yes (each once-rule then refills from this revision). Cancel saves nothing (the revision stays raised
    /// in the window, as in 24.3).
    pub fn sheet_editor_save_eclipboard(&mut self, e: &mut Editor, force: bool) -> Result<()> {
        if force {
            for o in self.sheet_eclipboard_once(e.sheet.def.sheet_def_num)? {
                let mut n = o.clone();
                n.prefill_status_override = e.sheet.def.rev_id as i64;
                self.db.update(&n, &o)?;
            }
        }
        self.sheet_editor_write(e)
    }

    fn sheet_editor_write(&mut self, e: &mut Editor) -> Result<()> {
        let is_new = e.is_new;
        let mut s = e.sheet.clone();
        self.sheet_insert_or_update(&mut s, is_new, false)?;
        e.sheet = s;
        e.is_new = false;
        Ok(())
    }
}

/// ValidateInOK's checks that stop a save (Err), in its order; the public health removal (Ok(Some)).
pub fn validate(s: &mut Sheet, hide_public_health: bool) -> std::result::Result<Option<String>, String> {
    let d = &s.def;
    let fields = &s.fields;
    let mut med: Vec<usize> = vec![];
    let mut in_med: Vec<usize> = vec![];
    let mut chk_med: Vec<usize> = vec![];
    let mut dup: Vec<usize> = vec![];
    let mut remove: Vec<usize> = vec![];
    for (i, f) in fields.iter().enumerate() {
        if hide_public_health && d.sheet_type == SheetTypeEnum::PatientForm && (f.field_name == "Sexual Orientation" || f.field_name == "Gender Identity") {
            remove.push(i);
        }
        if f.field_type == SheetFieldType::CheckBox && f.is_required && (!f.radio_button_group.is_empty() || !f.radio_button_value.is_empty()) {
            for f2 in fields {
                if f2.field_type == SheetFieldType::CheckBox
                    && !f2.is_required
                    && f2.radio_button_group.to_lowercase() == f.radio_button_group.to_lowercase()
                    && f2.field_name.to_lowercase() == f.field_name.to_lowercase()
                {
                    let g = if f.radio_button_group.is_empty() { &f.field_name } else { &f.radio_button_group };
                    return Err(format!("Radio buttons in radio button group '{g}' must all be marked required or all be marked not required."));
                }
            }
        }
        if (f.field_type == SheetFieldType::CheckBox && f.field_name.starts_with("allergy:")) || f.field_name.starts_with("problem:") {
            for m in &med {
                let x = &fields[*m];
                if x.field_name == f.field_name && x.radio_button_value == f.radio_button_value && x.language == f.language {
                    dup.push(i);
                }
            }
            med.push(i);
        } else if f.field_type == SheetFieldType::InputField && f.field_name.starts_with("inputMed") {
            for m in &in_med {
                let x = &fields[*m];
                if x.field_name == f.field_name && x.language == f.language {
                    dup.push(i);
                }
            }
            in_med.push(i);
        } else if f.field_type == SheetFieldType::CheckBox && f.field_name.starts_with("checkMed") {
            for m in &chk_med {
                let x = &fields[*m];
                if x.field_name == f.field_name && x.language == f.language {
                    dup.push(i);
                }
            }
            chk_med.push(i);
        }
        if f.field_type == SheetFieldType::InputField && f.field_name == "State" && fields.iter().any(|x| x.field_name == "StateNoValidation") {
            return Err("Input Fields \"State\" and \"StateNoValidation\" may not be present on the same form.  Please remove one of these fields to continue.".into());
        }
    }
    if !dup.is_empty() {
        let mut seen: Vec<(String, i64, String)> = vec![];
        let mut m = String::from("Duplicate fields found. Only one of the following fields is allowed per language:\r\n");
        for i in dup {
            let f = &fields[i];
            let k = (f.field_name.clone(), f.field_type.0, f.language.clone());
            if seen.contains(&k) {
                continue;
            }
            seen.push(k);
            let lang = if f.language.trim().is_empty() { String::new() } else { format!("; Language: {}", f.language) };
            m.push_str(&format!("Field: {}; Type: {}{}\r\n", f.field_name, field_type_description(f.field_type), lang));
        }
        return Err(m);
    }
    let mut removed = None;
    if !remove.is_empty() {
        let mut m = String::from("Public Health is no longer enabled. The following fields have been deleted:\r\n");
        for i in &remove {
            m.push_str(&format!("{}\r\n", fields[*i].field_name));
        }
        removed = Some(m);
    }
    let checks: Vec<String> = chk_med.iter().map(|i| fields[*i].field_name.clone()).collect();
    if !chk_med.is_empty() {
        if let Some(missing) = in_med.iter().map(|i| fields[*i].field_name.clone()).find(|n| !checks.contains(&n.replace("inputMed", "checkMed"))) {
            return Err(format!(
                "Missing checkMed boxes found: '{}'. All inputMed should have a corresponding checkMed, or all checkMeds should be excluded.",
                missing.replace("inputMed", "checkMed")
            ));
        }
    }
    let by_lang = |pred: &dyn Fn(&SheetFieldDef) -> bool| -> Vec<usize> {
        let mut langs: Vec<(String, usize)> = vec![];
        for f in fields.iter().filter(|f| pred(f)) {
            match langs.iter_mut().find(|x| x.0 == f.language) {
                Some(x) => x.1 += 1,
                None => langs.push((f.language.clone(), 1)),
            }
        }
        langs.into_iter().map(|x| x.1).collect()
    };
    match d.sheet_type {
        SheetTypeEnum::TreatmentPlan => {
            if by_lang(&|f| f.field_type == SheetFieldType::SigBox).iter().any(|c| *c != 1) {
                return Err("Treatment plans must have exactly one patient signature box.".into());
            }
            if by_lang(&|f| f.field_type == SheetFieldType::SigBoxPractice).iter().any(|c| *c > 1) {
                return Err("Treatment plans cannot have more than one practice signature box.".into());
            }
        }
        SheetTypeEnum::PaymentPlan => {
            if by_lang(&|f| f.field_type == SheetFieldType::SigBox).iter().any(|c| *c > 1) {
                return Err("Payment plans cannot have more than one signature box.".into());
            }
        }
        _ => {}
    }
    let mut remove = remove;
    remove.sort_unstable();
    for i in remove.into_iter().rev() {
        s.fields.remove(i);
    }
    Ok(removed)
}

/// Whether a field's color is black (for drawing a field 24.3 saved without a color).
pub fn is_unset_color(c: i32) -> bool {
    c == 0 || c == BLACK
}

/// SheetFieldDef.NewMobileHeader: a heading only the mobile layout shows.
pub fn new_mobile_header(label: &str) -> SheetFieldDef {
    let mut f = super::new_field(SheetFieldType::MobileHeader, "misc", "", 8.5, "", 0, 0, 0, 0);
    f.growth_behavior = cd_model::GrowthBehaviorEnum::DownGlobal;
    f.ui_label_mobile = label.into();
    f
}

impl Session {
    /// What the combo box window's Gender Identity and Sexual Orientation pre-sets check: public health hidden, and
    /// the number of SNOMED CT codes.
    pub fn sheet_combo_preset_checks(&mut self) -> Result<(bool, i64)> {
        let hide = self.db.pref("EasyHidePublicHealth")?.as_deref() == Some("1");
        let n = self.db.rows("SELECT COUNT(*) FROM snomed", ())?.first().map_or(0, |r| r[0].as_i64());
        Ok((hide, n))
    }
}
