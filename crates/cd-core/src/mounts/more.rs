//! A mount's own layout (FrmMountLayoutEdit, opened by Layout in FrmMountEdit) with its item window in layout mode
//! (FrmMountItemEdit with IsLayout: Delete shown), and the Adjust drag of an image within its item or onto an empty
//! item with the crop worked out again (ControlImageDisplay's mouse-up in Adj mode).
use super::{valid_int, ItemBoxes};
use crate::{fail, Result, Session};
use cd_model::{Document, EnumPermType, Mount, MountItem};

/// FrmMountLayoutEdit's state: the mount (its size as typed is used for the layout but saved only by Save), the
/// items as FillItems keeps them, the boxes and the selection.
#[derive(Clone, Debug, Default)]
pub struct MountLayout {
    pub mount: Mount,
    pub items: Vec<MountItem>,
    pub width: String,
    pub height: String,
    pub warning: bool,
    /// Index within `items`; -1 for none.
    pub selected: i32,
    pub reordering: bool,
    pub reorder_index: i32,
}

impl Session {
    /// FrmMountLayoutEdit_Load.
    pub fn mount_layout_open(&mut self, mount_num: i64) -> Result<MountLayout> {
        let Some(mount) = self.db.select_one::<Mount>(mount_num)? else { return fail("Mount not found.") };
        let mut e = MountLayout { width: mount.width.to_string(), height: mount.height.to_string(), mount, selected: -1, reorder_index: 1, ..Default::default() };
        self.mount_layout_fill(&mut e)?;
        Self::mount_layout_warning(&mut e);
        Ok(e)
    }

    /// FillItems: the items by ItemOrder; text items get order 0, unmounted ones (-1) are left, the rest numbered from
    /// 1, each change saved (the list keeps the order it was read in).
    pub fn mount_layout_fill(&mut self, e: &mut MountLayout) -> Result<()> {
        e.items = self.db.query_text::<MountItem>(&format!("SELECT * FROM mountitem WHERE MountNum='{}' ORDER BY ItemOrder", e.mount.mount_num))?;
        let mut idx = 1;
        for i in 0..e.items.len() {
            let old = e.items[i].clone();
            if !e.items[i].text_showing.is_empty() {
                if e.items[i].item_order != 0 {
                    e.items[i].item_order = 0;
                    self.db.update(&e.items[i], &old)?;
                }
                continue;
            }
            if e.items[i].item_order == -1 {
                continue;
            }
            if e.items[i].item_order != idx {
                e.items[i].item_order = idx;
                self.db.update(&e.items[i], &old)?;
            }
            idx += 1;
        }
        if e.selected >= e.items.len() as i32 {
            e.selected = e.items.len() as i32 - 1;
        }
        Ok(())
    }

    /// ShowWarning: a mounted item starting past the mount's edge.
    pub fn mount_layout_warning(e: &mut MountLayout) {
        e.warning = e.items.iter().any(|it| it.item_order != -1 && (it.xpos > e.mount.width - 2 || it.ypos > e.mount.height - 2));
    }

    /// The width or height box left: a valid size is used for the layout (not saved).
    pub fn mount_layout_size_typed(e: &mut MountLayout) {
        if let Some(w) = valid_int(&e.width, 1, 20000) {
            e.mount.width = w;
        }
        if let Some(h) = valid_int(&e.height, 1, 10000) {
            e.mount.height = h;
        }
        Self::mount_layout_warning(e);
    }

    /// butAdd_Click: a new item a little in from the corner, the last item's size, inserted at once.
    pub fn mount_layout_add(&mut self, e: &mut MountLayout) -> Result<()> {
        let mut it = MountItem { mount_num: e.mount.mount_num, xpos: e.mount.width / 25, ypos: -e.mount.height / 25, width: e.mount.width / 4, height: e.mount.height / 4, item_order: 1, ..Default::default() };
        if let Some(last) = e.items.last() {
            it.width = last.width;
            it.height = last.height;
            it.item_order = e.items.len() as i32 + 1;
        }
        self.db.insert(&mut it)?;
        self.mount_layout_fill(e)
    }

    /// butUp_Click / butDown_Click.
    pub fn mount_layout_move(&mut self, e: &mut MountLayout, up: bool) -> Result<()> {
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
        self.mount_layout_fill(e)?;
        e.selected = o as i32;
        Ok(())
    }

    /// butReorder_Click after OK on "All orders will now be cleared.": every mounted item's order 0.
    pub fn mount_layout_reorder_start(&mut self, e: &mut MountLayout) -> Result<()> {
        e.selected = -1;
        for i in 0..e.items.len() {
            if e.items[i].item_order == -1 {
                continue;
            }
            let old = e.items[i].clone();
            e.items[i].item_order = 0;
            self.db.update(&e.items[i], &old)?;
        }
        e.reordering = true;
        e.reorder_index = 1;
        Ok(())
    }

    /// butReorder_Click while reordering (Stop): the orders are left as clicked.
    pub fn mount_layout_reorder_stop(e: &mut MountLayout) {
        e.reordering = false;
    }

    /// A click while reordering: an unnumbered, non-text item gets the next number; stops itself once the number
    /// passes the count of all items.
    pub fn mount_layout_reorder_click(&mut self, e: &mut MountLayout, idx: usize) -> Result<()> {
        if e.items[idx].item_order != 0 || !e.items[idx].text_showing.is_empty() {
            return Ok(());
        }
        let old = e.items[idx].clone();
        e.items[idx].item_order = e.reorder_index;
        self.db.update(&e.items[idx], &old)?;
        e.reorder_index += 1;
        if e.reorder_index == e.items.len() as i32 + 1 {
            e.reordering = false;
        }
        Ok(())
    }

    /// The arrow keys: the selected item one unit, saved at once.
    pub fn mount_layout_nudge(&mut self, e: &mut MountLayout, dx: i32, dy: i32) -> Result<()> {
        if e.selected == -1 {
            return Ok(());
        }
        let i = e.selected as usize;
        let old = e.items[i].clone();
        e.items[i].xpos += dx;
        e.items[i].ypos += dy;
        self.db.update(&e.items[i], &old)?;
        self.mount_layout_fill(e)
    }

    /// MouseUp after dragging the item to x, y (mount units, kept inside the mount): saved.
    pub fn mount_layout_dragged(&mut self, e: &mut MountLayout, idx: usize, x: i32, y: i32) -> Result<()> {
        let old = e.items[idx].clone();
        let mut x = x.max(0);
        if x > e.mount.width - e.items[idx].width {
            x = e.mount.width - e.items[idx].width;
        }
        let mut y = y.max(0);
        if y > e.mount.height - e.items[idx].height {
            y = e.mount.height - e.items[idx].height;
        }
        e.items[idx].xpos = x;
        e.items[idx].ypos = y;
        self.db.update(&e.items[idx], &old)?;
        self.mount_layout_fill(e)
    }

    /// FrmMountItemEdit's Save in layout mode, then FillItems.
    pub fn mount_layout_item_save(&mut self, e: &mut MountLayout, idx: usize, b: &ItemBoxes) -> Result<()> {
        let item = e.items[idx].clone();
        self.mount_item_save(&item, b)?;
        self.mount_layout_fill(e)
    }

    /// FrmMountItemEdit's Delete (after OK on "Delete?"): MountItems.Delete refuses an item with an image.
    pub fn mount_layout_item_delete(&mut self, e: &mut MountLayout, idx: usize) -> Result<()> {
        let num = e.items[idx].mount_item_num;
        let n = self.db.rows("SELECT COUNT(*) FROM document WHERE MountItemNum=?", (num,))?;
        if n.first().map_or(0, |r| r[0].as_i64()) != 0 {
            return fail("Not allowed to delete a MountItem that has an attached image.");
        }
        self.db.execute("DELETE FROM mountitem WHERE MountItemNum=?", (num,))?;
        self.mount_layout_fill(e)
    }

    /// butSave_Click: the size boxes checked, then the mount's width and height saved.
    pub fn mount_layout_save(&mut self, e: &mut MountLayout) -> Result<Mount> {
        let (Some(w), Some(h)) = (valid_int(&e.width, 1, 20000), valid_int(&e.height, 1, 10000)) else {
            return fail("Please fix data entry errors first.");
        };
        let old = self.db.select_one::<Mount>(e.mount.mount_num)?.unwrap_or_else(|| e.mount.clone());
        e.mount.width = w;
        e.mount.height = h;
        let mut n = old.clone();
        n.width = w;
        n.height = h;
        self.db.update(&n, &old)?;
        e.mount = n.clone();
        Ok(n)
    }

    /// The Adjust drag released over item `to` after starting on item `from` (whose image is `bitmap_w` by
    /// `bitmap_h`), `x_drag`/`y_drag` the drag in mount units. Onto another occupied item the two swap; onto an empty
    /// one without a crop the image just moves; otherwise (a move with a crop, or a drag within the same item) the
    /// crop is made if missing, shifted by the drag, pulled back to the centre if it would leave the turned image,
    /// saved, and 24.3's "moved using the Adjust button" entry written.
    #[allow(clippy::too_many_arguments)]
    pub fn mount_adjust_drag(&mut self, m: &Mount, from: usize, to: usize, x_drag: i32, y_drag: i32, bitmap_w: i32, bitmap_h: i32) -> Result<()> {
        let items = self.mount_documents(m.mount_num)?;
        if to >= items.len() || from >= items.len() || items[to].0.item_order == -1 {
            return Ok(());
        }
        let Some(old) = items[from].1.clone() else { return Ok(()) };
        if to != from && items[to].1.is_some() {
            return self.mount_drag_image(m.mount_num, from, to);
        }
        let (mut x_drag, mut y_drag) = (x_drag, y_drag);
        let mut d = old.clone();
        let mut idx = from;
        if to != from {
            d.mount_item_num = items[to].0.mount_item_num;
            if d.tooth_numbers == items[from].0.tooth_numbers {
                d.tooth_numbers = items[to].0.tooth_numbers.clone();
            }
            let no_crop = d.crop_w == 0 || d.crop_h == 0;
            self.db.update(&d, &old)?;
            let (a, b) = (&items[from].0, &items[to].0);
            x_drag += a.xpos + a.width / 2 - (b.xpos + b.width / 2);
            y_drag += a.ypos + a.height / 2 - (b.ypos + b.height / 2);
            idx = to;
            if no_crop {
                return Ok(());
            }
        }
        let before = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_else(|| d.clone());
        let it = &items[idx].0;
        if d.crop_w == 0 || d.crop_h == 0 {
            let (w, h) = calc_size_fit_canvas(bitmap_w, bitmap_h, d.degrees_rotated, it.width, it.height);
            d.crop_w = w;
            d.crop_h = h;
        }
        let scale: f32 = if d.crop_w > 0 && d.crop_h > 0 {
            it.width as f32 / d.crop_w as f32
        } else {
            let (w, _) = calc_size_fit_canvas(bitmap_w, bitmap_h, d.degrees_rotated, it.width, it.height);
            it.width as f32 / w as f32
        };
        let xd = ((-x_drag as f32 / scale) as f64).round_ties_even() as i32;
        let yd = ((y_drag as f32 / scale) as f64).round_ties_even() as i32;
        d.crop_x += xd;
        d.crop_y += yd;
        if !crop_meets_image(bitmap_w, bitmap_h, d.degrees_rotated, d.crop_x - d.crop_w / 2, -d.crop_y - d.crop_h / 2, d.crop_w, d.crop_h) {
            d.crop_x = 0;
            d.crop_y = 0;
        }
        self.db.update(&d, &before)?;
        let cat = self.cat_name(d.doc_category)?;
        let text = format!("Document Edited: {} within mount {} with category {} was moved using the Adjust button", d.file_name, m.description, cat);
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::ImageEdit, m.pat_num, &text, 0)?;
        Ok(())
    }
}

/// ImageHelper.CalcSizeFit with a canvas: the turned image's box widened or heightened to the canvas's proportions.
pub fn calc_size_fit_canvas(w: i32, h: i32, degrees: f32, cw: i32, ch: i32) -> (i32, i32) {
    let (s, c) = (degrees as f64).to_radians().sin_cos();
    let (s, c) = (s as f32, c as f32);
    let rot = |x: f32, y: f32| (x * c - y * s, x * s + y * c);
    let a = rot(-(w as f32) / 2.0, -(h as f32) / 2.0);
    let b = rot(-(w as f32) / 2.0, h as f32 / 2.0);
    let wr = (a.0.abs() * 2.0).max(b.0.abs() * 2.0);
    let hr = (a.1.abs() * 2.0).max(b.1.abs() * 2.0);
    let round = |v: f32| (v as f64).round_ties_even() as i32;
    if cw == 0 {
        return (round(wr), round(hr));
    }
    let ratio_image = wr / hr;
    let ratio_target = cw as f32 / ch as f32;
    if ratio_target > ratio_image {
        return (round(hr * ratio_target), round(hr));
    }
    (round(wr), round(wr / ratio_target))
}

/// Region.IsVisible(Rectangle) for the image's rectangle (centred on 0,0) turned by the angle: whether the crop
/// rectangle (GDI coordinates, Y down) overlaps it.
fn crop_meets_image(bw: i32, bh: i32, degrees: f32, x: i32, y: i32, w: i32, h: i32) -> bool {
    let (s, c) = (degrees as f64).to_radians().sin_cos();
    let corners: Vec<(f64, f64)> = [(-bw / 2, -bh / 2), (-bw / 2 + bw, -bh / 2), (-bw / 2 + bw, -bh / 2 + bh), (-bw / 2, -bh / 2 + bh)]
        .iter()
        .map(|&(px, py)| (px as f64 * c - py as f64 * s, px as f64 * s + py as f64 * c))
        .collect();
    let rect = [(x as f64, y as f64), ((x + w) as f64, y as f64), ((x + w) as f64, (y + h) as f64), (x as f64, (y + h) as f64)];
    // Separating axis test between the two convex quadrilaterals.
    let axes = |poly: &[(f64, f64)]| -> Vec<(f64, f64)> { (0..poly.len()).map(|i| { let (a, b) = (poly[i], poly[(i + 1) % poly.len()]); (-(b.1 - a.1), b.0 - a.0) }).collect() };
    let project = |poly: &[(f64, f64)], ax: (f64, f64)| {
        let v: Vec<f64> = poly.iter().map(|p| p.0 * ax.0 + p.1 * ax.1).collect();
        (v.iter().cloned().fold(f64::INFINITY, f64::min), v.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
    };
    for ax in axes(&corners).into_iter().chain(axes(&rect)) {
        let (a0, a1) = project(&corners, ax);
        let (b0, b1) = project(&rect, ax);
        if a1 <= b0 || b1 <= a0 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_fit_canvas() {
        assert_eq!(calc_size_fit_canvas(200, 100, 0.0, 100, 100), (200, 200));
        assert_eq!(calc_size_fit_canvas(200, 100, 90.0, 100, 100), (200, 200));
        assert!(crop_meets_image(100, 100, 0.0, -10, -10, 20, 20));
        assert!(!crop_meets_image(100, 100, 0.0, 60, 60, 20, 20));
    }
}
