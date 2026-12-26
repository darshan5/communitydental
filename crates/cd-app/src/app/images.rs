//! The Images module: the categories with their documents and mounts, the picture (rotated, flipped, cropped and
//! with its brightness/contrast as the document row keeps them) or a mount's items, and the toolbar: Import, Paste,
//! Copy, Export, Delete, Info, Open, Rotate, Flip, Crop, the windowing slider; files dropped on the window are
//! imported into the selected category; Print (the picture or mount on a page). Scanning, sensors, video, signing and
//! mount acquiring are greyed. DICOM files are shown through their windowing.
use super::shell::Main;
use super::Outcome;
use cd_core::images::{DocInfo, ImagesView, Storage, Turn, IMAGE_TYPES};
use cd_model::{Document, ImageType, Mount, MountItem};
use eframe::egui::{self, vec2, Button, Color32, ColorImage, ComboBox, Rect, RichText, Sense, Stroke, TextEdit, TextureHandle};

/// What is selected in the tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sel {
    Category(i64),
    Doc(i64),
    Mount(i64),
}

#[derive(Clone, Debug, PartialEq)]
enum Ask {
    Delete(Document, bool),
    DeleteMount(i64),
    Crop(i32, i32, i32, i32),
    DropImport(Vec<String>),
}

/// A document shown: its row, the picture as drawn (None for files that aren't pictures) and its texture.
struct Shown {
    doc: Document,
    raw: Option<image::DynamicImage>,
    texture: Option<TextureHandle>,
    /// A DICOM file's 16-bit data, windowed again when the brightness/contrast changes.
    dicom: Option<cd_core::dicom::BitmapDicom>,
}

pub(super) struct ImagesState {
    pub(super) v: ImagesView,
    pub(super) sel: Option<Sel>,
    shown: Option<Shown>,
    /// The mount shown: the mount, its items with their documents, and the textures.
    pub(super) mount: Option<(Mount, Vec<(MountItem, Option<Document>)>, Vec<Option<TextureHandle>>)>,
    pub(super) mount_item: Option<usize>,
    pub(super) info: Option<DocInfo>,
    ask: Option<Ask>,
    pub(super) notice: Option<String>,
    crop_mode: bool,
    crop_start: Option<egui::Pos2>,
    win: (i32, i32),
    last_logged: i64,
    /// What the mount windows are asked to open (see mounts.rs).
    pub(super) mount_req: Option<super::mounts::MountReq>,
    /// The document copied inside this program (24.3 copies its number, so a paste into a mount keeps its settings).
    copied: Option<i64>,
    /// The mount item an image is being dragged from.
    mount_drag: Option<(usize, egui::Pos2)>,
    /// Each mount item's picture size as read (for the Adjust drag's crop).
    mount_sizes: Vec<(i32, i32)>,
}

/// The category new items go to (for the mount windows).
pub(super) fn images_category_of(st: &ImagesState) -> i64 {
    Main::images_category(st)
}

/// The picture as 24.3 draws it: flipped, then rotated, then cropped around the center (Y up), then the windowing
/// (brightness/contrast) applied.
pub(super) fn render(raw: &image::DynamicImage, d: &Document) -> ColorImage {
    let mut img = raw.clone();
    if d.is_flipped {
        img = img.fliph();
    }
    img = match (d.degrees_rotated.round() as i32).rem_euclid(360) {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    if d.crop_w > 0 && d.crop_h > 0 {
        let (w, h) = (img.width() as i32, img.height() as i32);
        let cx = w / 2 + d.crop_x;
        let cy = h / 2 - d.crop_y;
        let x0 = (cx - d.crop_w / 2).clamp(0, w - 1);
        let y0 = (cy - d.crop_h / 2).clamp(0, h - 1);
        let cw = d.crop_w.min(w - x0).max(1);
        let ch = d.crop_h.min(h - y0).max(1);
        img = img.crop_imm(x0 as u32, y0 as u32, cw as u32, ch as u32);
    }
    let mut rgba = img.to_rgba8();
    let (lo, hi) = (d.windowing_min.clamp(0, 255), if d.windowing_max <= 0 { 255 } else { d.windowing_max.clamp(1, 255) });
    // A DICOM picture was windowed when it was read.
    if (lo != 0 || hi != 255) && !cd_core::dicom::is_dicom_name(&d.file_name) {
        let span = (hi - lo).max(1) as f32;
        for p in rgba.pixels_mut() {
            for c in 0..3 {
                p[c] = (((p[c] as f32 - lo as f32) * 255.0 / span).round()).clamp(0.0, 255.0) as u8;
            }
        }
    }
    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
}

impl Main {
    pub(super) fn images_load(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.images else { return Ok(()) };
        st.shown = None;
        st.mount = None;
        st.mount_item = None;
        match st.sel {
            Some(Sel::Doc(n)) => {
                let Some(d) = self.session.db.select_one::<Document>(n).map_err(|e| e.to_string())? else {
                    st.sel = None;
                    return Ok(());
                };
                let mut dicom = None;
                let raw = if cd_core::images::has_image_extension(&d.file_name) {
                    let bytes = self.session.image_bytes(&st.v, &d).map_err(|e| e.0)?;
                    image::load_from_memory(&bytes).ok()
                } else if cd_core::dicom::is_dicom_name(&d.file_name) {
                    let bytes = self.session.image_bytes(&st.v, &d).map_err(|e| e.0)?;
                    dicom = cd_core::dicom::read(&bytes);
                    dicom.as_ref().map(|b| image::DynamicImage::ImageRgba8(cd_core::dicom::apply_windowing(b, d.windowing_min, d.windowing_max)))
                } else {
                    None
                };
                let texture = raw.as_ref().map(|r| ctx.load_texture(format!("img{}", d.doc_num), render(r, &d), egui::TextureOptions::LINEAR));
                st.win = (d.windowing_min, if d.windowing_max == 0 { 255 } else { d.windowing_max });
                st.shown = Some(Shown { doc: d, raw, texture, dicom });
            }
            Some(Sel::Mount(n)) => {
                let Some(m) = self.session.db.select_one::<Mount>(n).map_err(|e| e.to_string())? else {
                    st.sel = None;
                    return Ok(());
                };
                let items = self.session.mount_documents(n).map_err(|e| e.0)?;
                let mut tex = vec![];
                st.mount_sizes.clear();
                for (it, d) in &items {
                    let mut size = (0, 0);
                    let t = match d {
                        Some(d) if cd_core::images::has_image_extension(&d.file_name) || cd_core::dicom::is_dicom_name(&d.file_name) => {
                            let bytes = self.session.image_bytes(&st.v, d).map_err(|e| e.0)?;
                            cd_core::mounts::decode_document(d, &bytes).map(|r| {
                                size = (r.width() as i32, r.height() as i32);
                                ctx.load_texture(format!("mi{}", it.mount_item_num), render(&image::DynamicImage::ImageRgba8(r), d), egui::TextureOptions::LINEAR)
                            })
                        }
                        _ => None,
                    };
                    st.mount_sizes.push(size);
                    tex.push(t);
                }
                st.mount = Some((m, items, tex));
            }
            _ => {}
        }
        Ok(())
    }

    /// The category imports go to: the one selected, or the selected item's.
    fn images_category(st: &ImagesState) -> i64 {
        let first = st.v.categories.first().map_or(0, |c| c.def_num);
        match st.sel {
            Some(Sel::Category(c)) => c,
            Some(Sel::Doc(n)) => st.v.rows.iter().find(|r| r.doc_num == n).map_or(first, |r| r.doc_category),
            Some(Sel::Mount(n)) => st.v.rows.iter().find(|r| r.mount_num == n).map_or(first, |r| r.doc_category),
            None => first,
        }
    }

    pub(super) fn show_images_module(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        let Some(patient) = self.patient.clone() else {
            ui.vertical_centered(|ui| {
                ui.add_space(120.0);
                ui.label("Select a patient to see their images.");
            });
            return Ok(());
        };
        let ctx = ui.ctx().clone();
        if self.images.as_ref().is_none_or(|s| s.v.patient.pat_num != patient.pat_num) {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            let last = self.images.as_ref().map_or(0, |s| s.last_logged);
            let v = self.session.images_open(patient.pat_num, last != patient.pat_num).map_err(|e| e.0)?;
            self.images = Some(Box::new(ImagesState { v, sel: None, shown: None, mount: None, mount_item: None, info: None, ask: None, notice: None, crop_mode: false, crop_start: None, win: (0, 255), last_logged: patient.pat_num, mount_req: None, copied: None, mount_drag: None, mount_sizes: vec![] }));
        }
        let mut reload = false;
        let mut result: Outcome<()> = Ok(());
        {
            let s = &mut self.session;
            let st = self.images.as_mut().unwrap();
            // Messages and questions.
            if let Some(m) = st.notice.clone() {
                egui::Modal::new(egui::Id::unique("img_notice")).show(&ctx, |ui| {
                    ui.set_max_width(440.0);
                    ui.label(m.replace("\r\n", "\n"));
                    if ui.button("OK").clicked() {
                        st.notice = None;
                    }
                });
            } else if let Some(a) = st.ask.clone() {
                let text = match &a {
                    Ask::Delete(_, _) => String::new(),
                    Ask::DeleteMount(_) => "Delete the entire mount and all images?".into(),
                    Ask::Crop(..) => "Crop to Rectangle?".into(),
                    Ask::DropImport(f) => format!("Import {} file(s) into the selected category?", f.len()),
                };
                let text = match &a {
                    Ask::Delete(d, m) => s.image_delete_check(d, *m).map(|q| q.to_string()).unwrap_or_default(),
                    _ => text,
                };
                let (yes, no) = if matches!(a, Ask::DeleteMount(_)) { ("Yes", "No") } else { ("OK", "Cancel") };
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("img_ask")).show(&ctx, |ui| {
                    ui.label(&text);
                    ui.horizontal(|ui| {
                        if ui.button(yes).clicked() {
                            answer = Some(true);
                        }
                        if ui.button(no).clicked() {
                            answer = Some(false);
                        }
                    });
                });
                if let Some(ok) = answer {
                    st.ask = None;
                    if ok {
                        let r = match a {
                            Ask::Delete(d, _) => s.image_delete(&mut st.v, &d).map(|_| {
                                st.sel = None;
                            }),
                            Ask::DeleteMount(n) => s.mount_delete(&mut st.v, n).map(|_| {
                                st.sel = None;
                            }),
                            Ask::Crop(x, y, w, h) => {
                                let n = st.shown.as_ref().map_or(0, |x| x.doc.doc_num);
                                s.image_crop(&st.v, n, x, y, w, h).map(|_| ())
                            }
                            Ask::DropImport(files) => {
                                let cat = Self::images_category(st);
                                let mut last = None;
                                let mut err = None;
                                for f in files {
                                    match s.image_import_file(&mut st.v, &f, cat) {
                                        Ok(d) => last = Some(d.doc_num),
                                        Err(e) => err = Some(e),
                                    }
                                }
                                if let Some(n) = last {
                                    st.sel = Some(Sel::Doc(n));
                                }
                                err.map_or(Ok(()), Err)
                            }
                        };
                        if let Err(e) = r {
                            st.notice = Some(e.0);
                        }
                        reload = true;
                    }
                }
            } else if let Some(e) = &mut st.info {
                // The document window.
                let mut save = false;
                let mut cancel = false;
                egui::Window::new("Item Info").id(egui::Id::unique("img_info")).default_size([460.0, 420.0]).show(&ctx, |ui| {
                    egui::Grid::new("img_info_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        if !e.is_mount_item {
                            ui.label("Category");
                            ComboBox::from_id_salt("img_cat").selected_text(st.v.categories.get(e.category_index).map(|c| c.item_name.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                                for (i, c) in st.v.categories.iter().enumerate() {
                                    ui.selectable_value(&mut e.category_index, i, &c.item_name);
                                }
                            });
                            ui.end_row();
                        }
                        ui.label("Date");
                        ui.add(TextEdit::singleline(&mut e.date).desired_width(100.0));
                        ui.end_row();
                        ui.label("Time");
                        ui.add(TextEdit::singleline(&mut e.time).desired_width(100.0));
                        ui.end_row();
                        ui.label("Provider");
                        ComboBox::from_id_salt("img_prov").selected_text(e.provs.iter().find(|p| p.0 == e.prov_num).map(|p| p.1.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                            for (n, a) in &e.provs {
                                ui.selectable_value(&mut e.prov_num, *n, a);
                            }
                        });
                        ui.end_row();
                        ui.label("Type");
                        ComboBox::from_id_salt("img_type").selected_text(IMAGE_TYPES.get(e.img_type as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                            for (i, t) in IMAGE_TYPES.iter().enumerate() {
                                ui.selectable_value(&mut e.img_type, i as i64, *t);
                            }
                        });
                        ui.end_row();
                        ui.label("Tooth Numbers");
                        ui.add(TextEdit::singleline(&mut e.teeth).desired_width(160.0));
                        ui.end_row();
                        ui.label("Description");
                        ui.add(TextEdit::singleline(&mut e.description).desired_width(280.0));
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut e.print_heading, "Print Heading");
                        ui.end_row();
                        if !e.file_name.is_empty() {
                            ui.label("File Name");
                            ui.label(&e.file_name);
                            ui.end_row();
                        }
                        ui.label("Size");
                        ui.label(&e.size);
                        ui.end_row();
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if !e.file_name.is_empty() && ui.button("Open Folder").clicked() {
                            let dir = std::path::Path::new(&e.file_name).parent().map(|p| p.to_path_buf()).unwrap_or_default();
                            let _ = std::process::Command::new("explorer").arg(dir).spawn();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            cancel = ui.button("Cancel").clicked();
                            save = ui.add_enabled(e.can_save, Button::new(RichText::new("Save").strong())).clicked();
                        });
                    });
                });
                if save {
                    match s.doc_info_save(&mut st.v, e) {
                        Ok(()) => {
                            st.info = None;
                            reload = true;
                        }
                        Err(err) => st.notice = Some(err.0),
                    }
                } else if cancel {
                    // A new import that is cancelled is deleted again (DeleteDocument without asking).
                    if e.is_create {
                        let d = e.doc.clone();
                        st.info = None;
                        if let Err(err) = s.image_delete(&mut st.v, &d) {
                            st.notice = Some(err.0);
                        }
                        st.sel = None;
                        reload = true;
                    } else {
                        st.info = None;
                    }
                }
            }
            // Files dropped on the window.
            let dropped: Vec<String> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().into_owned()).filter(|p| !p.is_empty()).collect());
            if !dropped.is_empty() && st.ask.is_none() {
                if s.require(cd_model::EnumPermType::ImageCreate).is_ok() {
                    st.ask = Some(Ask::DropImport(dropped));
                } else {
                    st.notice = Some("Not authorized for ImageCreate".into());
                }
            }
            let busy = st.notice.is_some() || st.ask.is_some() || st.info.is_some();
            // The toolbar.
            let mut act: Option<&'static str> = None;
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (label, key) in [("Import", "import"), ("Paste", "paste"), ("Copy", "copy"), ("Export", "export"), ("Delete", "delete"), ("Info", "info"), ("Open", "open")] {
                        if ui.button(label).clicked() {
                            act = Some(key);
                        }
                    }
                    ui.separator();
                    for (label, key) in [("Rotate L", "rotl"), ("Rotate R", "rotr"), ("Rotate 180", "rot180"), ("Flip", "flip")] {
                        if ui.button(label).clicked() {
                            act = Some(key);
                        }
                    }
                    if ui.selectable_label(st.crop_mode, "Crop").on_hover_text("Drag a rectangle on the picture").clicked() {
                        st.crop_mode = !st.crop_mode;
                    }
                    ui.separator();
                    let off = "Scanners, sensors, cameras and signing pads are not built yet in this program.";
                    if ui.button("Mount / Acquire").on_hover_text("Create Mount and/or Acquire from device").clicked() {
                        act = Some("mount");
                    }
                    let unmount_ok = matches!((&st.mount, st.mount_item), (Some((_, items, _)), Some(i)) if items.get(i).is_some_and(|x| x.1.is_some()));
                    if ui.add_enabled(unmount_ok, Button::new("Unmount")).on_hover_text("Move selected image to unmounted area").clicked() {
                        act = Some("unmount");
                    }
                    for b in ["Scan Doc", "Scan Multi", "Scan Photo", "Scan Xray", "Video", "Sign"] {
                        ui.add_enabled(false, Button::new(b)).on_disabled_hover_text(off);
                    }
                    if ui.add_enabled(st.shown.is_some() || st.mount.is_some(), Button::new("Print")).on_hover_text("Print the image or mount").clicked() {
                        act = Some("print");
                    }
                    if matches!(st.v.storage, Some(Storage::LocalAtoZ(None))) {
                        ui.colored_label(Color32::DARK_RED, "The A to Z folder was not found.");
                    }
                });
            });
            // Category tree on the left, picture on the right.
            let mut select: Option<Sel> = None;
            let mut moved: Option<(Sel, i64)> = None;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(240.0);
                    egui::ScrollArea::vertical().id_salt("img_tree").max_height(ui.available_height()).show(ui, |ui| {
                        for c in &st.v.categories {
                            let resp = ui.dnd_drop_zone::<Sel, _>(egui::Frame::NONE, |ui| {
                                let on = st.sel == Some(Sel::Category(c.def_num));
                                if ui.selectable_label(on, RichText::new(&c.item_name).strong()).clicked() {
                                    select = Some(Sel::Category(c.def_num));
                                }
                                for r in st.v.rows.iter().filter(|r| r.doc_category == c.def_num) {
                                    let item = if r.mount_num != 0 { Sel::Mount(r.mount_num) } else { Sel::Doc(r.doc_num) };
                                    let label = format!("   {}  {}{}", r.date_created.format("%-m/%-d/%Y"), if r.mount_num != 0 { "[Mount] " } else { "" }, r.description);
                                    let id = ui.scope_id().with(("img_row", r.doc_num, r.mount_num));
                                    ui.dnd_drag_source(id, item, |ui| {
                                        if ui.selectable_label(st.sel == Some(item), label).clicked() {
                                            select = Some(item);
                                        }
                                    });
                                }
                            });
                            if let Some(p) = resp.1 {
                                moved = Some((*p, c.def_num));
                            }
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    let avail = ui.available_size();
                    if let Some(sh) = &mut st.shown {
                        if let Some(t) = &sh.texture {
                            let size = t.resolution_vec2();
                            let scale = (avail.x / size.x).min((avail.y - 40.0) / size.y).min(4.0);
                            let (rect, resp) = ui.allocate_exact_size(size * scale, Sense::drag());
                            ui.painter().image(t.id(), rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                            if st.crop_mode {
                                if resp.drag_started() {
                                    st.crop_start = resp.interact_pointer_pos();
                                }
                                if let (Some(a), Some(b)) = (st.crop_start, resp.interact_pointer_pos()) {
                                    ui.painter().rect_stroke(Rect::from_two_pos(a, b), 0.0, Stroke::new(1.5, Color32::YELLOW), egui::StrokeKind::Middle);
                                    if resp.drag_stopped() {
                                        let r = Rect::from_two_pos(a, b);
                                        // To the shown picture's pixels, then to the center-based crop of the image as rotated.
                                        let (x0, y0) = ((r.min.x - rect.min.x) / scale, (r.min.y - rect.min.y) / scale);
                                        let (w, h) = (r.width() / scale, r.height() / scale);
                                        let d = &sh.doc;
                                        let (bw, bh) = if d.crop_w > 0 { (d.crop_w as f32, d.crop_h as f32) } else { (size.x, size.y) };
                                        let cx = (x0 + w / 2.0 - bw / 2.0 + d.crop_x as f32).round() as i32;
                                        let cy = (-(y0 + h / 2.0 - bh / 2.0) + d.crop_y as f32).round() as i32;
                                        if w >= 1.0 && h >= 1.0 {
                                            st.ask = Some(Ask::Crop(cx, cy, w.round() as i32, h.round() as i32));
                                        }
                                        st.crop_start = None;
                                        st.crop_mode = false;
                                    }
                                }
                            }
                            ui.horizontal(|ui| {
                                ui.label("Brightness/contrast");
                                let a = ui.add(egui::Slider::new(&mut st.win.0, 0..=254).text("min"));
                                let b = ui.add(egui::Slider::new(&mut st.win.1, 1..=255).text("max"));
                                if st.win.1 <= st.win.0 {
                                    st.win.1 = st.win.0 + 1;
                                }
                                if a.drag_stopped() || b.drag_stopped() || ((a.changed() || b.changed()) && !(a.dragged() || b.dragged())) {
                                    match s.image_windowing(&st.v, sh.doc.doc_num, st.win.0, st.win.1) {
                                        Ok(d) => {
                                            if let Some(b) = &sh.dicom {
                                                sh.raw = Some(image::DynamicImage::ImageRgba8(cd_core::dicom::apply_windowing(b, d.windowing_min, d.windowing_max)));
                                            }
                                            if let Some(r) = &sh.raw {
                                                sh.texture = Some(ctx.load_texture(format!("img{}", d.doc_num), render(r, &d), egui::TextureOptions::LINEAR));
                                            }
                                            sh.doc = d;
                                        }
                                        Err(e) => st.notice = Some(e.0),
                                    }
                                }
                            });
                        } else {
                            ui.add_space(40.0);
                            ui.label(RichText::new(&sh.doc.file_name).strong());
                            ui.label("This file is not a picture. Use Open to see it in its own program.");
                        }
                    } else if let Some((m, items, tex)) = &st.mount {
                        // The mount: its background, the items (pictures fit inside them, text items with the mount's
                        // fields filled in), then the unmounted images in a strip below.
                        let mw = m.width.max(1) as f32;
                        let mh = m.height.max(1) as f32;
                        let has_unmounted = items.iter().any(|x| x.0.item_order == -1);
                        let strip = if has_unmounted { 120.0 } else { 0.0 };
                        let scale = (avail.x / mw).min((avail.y - 20.0 - strip) / mh);
                        let (rect, back) = ui.allocate_exact_size(vec2(mw, mh) * scale, Sense::click());
                        let back_col = |v: i32| { let u = v as u32; Color32::from_rgb((u >> 16) as u8, (u >> 8) as u8, u as u8) };
                        ui.painter().rect_filled(rect, 0.0, back_col(m.color_back));
                        let mut hit_text: Option<usize> = None;
                        let mut on_item = false;
                        for (i, (it, _)) in items.iter().enumerate() {
                            if it.item_order == -1 {
                                continue;
                            }
                            let r = Rect::from_min_size(rect.min + vec2(it.xpos as f32, it.ypos as f32) * scale, vec2(it.width as f32, it.height as f32) * scale);
                            if !it.text_showing.is_empty() {
                                let text = s.mount_text(&it.text_showing, m, &st.v.patient).unwrap_or_default().replace("\r\n", "\n");
                                if (m.color_text_back as u32) >> 24 != 0 {
                                    ui.painter().rect_filled(r, 0.0, back_col(m.color_text_back));
                                }
                                let size = (it.font_size * scale * 1.33).clamp(6.0, 48.0);
                                ui.painter_at(r).text(r.min, egui::Align2::LEFT_TOP, text, egui::FontId::proportional(size), back_col(m.color_fore));
                                if ui.rect_contains_pointer(r) && back.double_clicked() {
                                    hit_text = Some(i);
                                }
                                continue;
                            }
                            if let Some(Some(t)) = tex.get(i) {
                                let s2 = t.resolution_vec2();
                                let k = (r.width() / s2.x).min(r.height() / s2.y);
                                let ir = Rect::from_center_size(r.center(), s2 * k);
                                ui.painter().image(t.id(), ir, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                            }
                            let on = st.mount_item == Some(i);
                            ui.painter().rect_stroke(r, 0.0, Stroke::new(if on { 2.5 } else { 1.0 }, if on { Color32::YELLOW } else { Color32::GRAY }), egui::StrokeKind::Inside);
                            let resp = ui.interact(r, ui.scope_id().with(("mi", i)), Sense::click_and_drag());
                            on_item |= resp.hovered();
                            if resp.clicked() || resp.drag_started() {
                                st.mount_item = Some(i);
                            }
                            if resp.drag_started() && items[i].1.is_some() {
                                if let Some(p) = resp.interact_pointer_pos() {
                                    st.mount_drag = Some((i, p));
                                }
                            }
                            if resp.double_clicked() && items[i].1.is_some() {
                                if let Some(d) = &items[i].1 {
                                    match s.doc_info_open(&st.v, d.doc_num, false, true) {
                                        Ok(e) => st.info = Some(e),
                                        Err(e) => st.notice = Some(e.0),
                                    }
                                }
                            }
                        }
                        // Dropping a dragged image on another item: they swap, or it moves (Adj).
                        if let Some((from, start)) = st.mount_drag {
                            if ui.input(|i| i.pointer.any_released()) {
                                st.mount_drag = None;
                                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                                    let to = items.iter().position(|(it, _)| it.item_order > 0 && Rect::from_min_size(rect.min + vec2(it.xpos as f32, it.ypos as f32) * scale, vec2(it.width as f32, it.height as f32) * scale).contains(pos));
                                    if let Some(to) = to.filter(|&t| t != from) {
                                        // The drag in mount units, and the picture's size for the crop worked out again.
                                        let (dx, dy) = (((pos.x - start.x) / scale).round() as i32, ((pos.y - start.y) / scale).round() as i32);
                                        let (bw, bh) = st.mount_sizes.get(from).copied().unwrap_or((0, 0));
                                        match s.mount_adjust_drag(m, from, to, dx, dy, bw, bh) {
                                            Ok(()) => {
                                                st.mount_item = Some(to);
                                                reload = true;
                                            }
                                            Err(e) => st.notice = Some(e.0),
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(i) = hit_text {
                            st.mount_req = Some(super::mounts::MountReq::ItemEdit(items[i].0.clone()));
                        } else if back.double_clicked() && !on_item {
                            st.mount_req = Some(super::mounts::MountReq::Edit(m.mount_num));
                        } else if back.clicked() && !on_item {
                            st.mount_item = None;
                        }
                        if has_unmounted {
                            ui.label(RichText::new("Unmounted").strong());
                            ui.horizontal(|ui| {
                                for (i, (it, d)) in items.iter().enumerate() {
                                    if it.item_order != -1 {
                                        continue;
                                    }
                                    ui.vertical(|ui| {
                                        let (r, _) = ui.allocate_exact_size(vec2(80.0, 60.0), Sense::hover());
                                        ui.painter().rect_filled(r, 0.0, Color32::from_gray(30));
                                        if let Some(Some(t)) = tex.get(i) {
                                            let s2 = t.resolution_vec2();
                                            let k = (r.width() / s2.x).min(r.height() / s2.y);
                                            ui.painter().image(t.id(), Rect::from_center_size(r.center(), s2 * k), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                                        }
                                        if d.is_some() && ui.small_button("Remount").on_hover_text("Into the selected item, or the first empty one").clicked() {
                                            let sel = st.mount_item.filter(|&x| items[x].0.item_order > 0).map_or(-1, |x| x as i32);
                                            match s.mount_remount(m.mount_num, it.mount_item_num, sel) {
                                                Ok(()) => reload = true,
                                                Err(e) => st.notice = Some(e.0),
                                            }
                                        }
                                    });
                                }
                            });
                        }
                    } else {
                        ui.add_space(40.0);
                        ui.weak("Select a document or mount.");
                    }
                });
            });
            if let Some((what, cat)) = moved {
                let (d, m) = match what {
                    Sel::Doc(n) => (n, 0),
                    Sel::Mount(n) => (0, n),
                    _ => (0, 0),
                };
                if let Err(e) = s.image_move(&mut st.v, d, m, cat) {
                    st.notice = Some(e.0);
                }
                reload = true;
            }
            if let Some(x) = select {
                if st.sel != Some(x) {
                    st.sel = Some(x);
                    reload = true;
                }
            }
            // The document acted on: the one shown, or the selected mount item's.
            let target: Option<(Document, Option<Mount>)> = match (&st.shown, &st.mount, st.mount_item) {
                (Some(sh), _, _) => Some((sh.doc.clone(), None)),
                (None, Some((m, items, _)), Some(i)) => items.get(i).and_then(|x| x.1.clone()).map(|d| (d, Some(m.clone()))),
                _ => None,
            };
            if let Some(a) = act {
                let r: cd_core::Result<()> = (|| {
                    match a {
                        "import" => {
                            let Some(files) = rfd::FileDialog::new().set_title("Import").pick_files() else { return Ok(()) };
                            s.require(cd_model::EnumPermType::ImageCreate)?;
                            let cat = Self::images_category(st);
                            for f in files {
                                let d = s.image_import_file(&mut st.v, &f.to_string_lossy(), cat)?;
                                st.sel = Some(Sel::Doc(d.doc_num));
                                st.info = Some(s.doc_info_open(&st.v, d.doc_num, true, false)?);
                            }
                            reload = true;
                        }
                        "paste" if st.mount.is_some() && st.copied.is_some() => {
                            // A document copied inside this program, into the selected empty mount item.
                            let (m, _, _) = st.mount.as_ref().unwrap();
                            let idx = st.mount_item.map_or(-1, |x| x as i32);
                            let cat = Self::images_category(st);
                            let mn = m.mount_num;
                            s.mount_paste_document(&mut st.v, mn, idx, st.copied.unwrap(), cat)?;
                            reload = true;
                        }
                        "print" => {
                            // ToolBarPrint_Click: a PDF goes to its own program (24.3 previews it); otherwise the page.
                            let what = if let Some((m, _, _)) = &st.mount {
                                cd_core::mounts::PrintWhat::Mount(m.mount_num, st.mount_item)
                            } else if let Some(sh) = &st.shown {
                                if sh.doc.file_name.to_lowercase().ends_with(".pdf") {
                                    let path = cd_core::Session::image_path(&st.v, &sh.doc);
                                    if path.is_empty() {
                                        return Err(cd_core::Error("This PDF is kept in the database; use Open to print it.".into()));
                                    }
                                    super::printing::open_file(&path).map_err(cd_core::Error)?;
                                    return Ok(());
                                }
                                cd_core::mounts::PrintWhat::Doc(sh.doc.doc_num)
                            } else {
                                return Err(cd_core::Error("Cannot print. No document currently selected.".into()));
                            };
                            let (doc, text) = s.image_print_doc(&st.v, what)?;
                            super::printing::check().map_err(cd_core::Error)?;
                            let target = s.print_target(0, &super::printing::installed())?;
                            let pat = st.v.patient.pat_num;
                            {
                                let mut log = || s.print_log(0, "Image printed.").map_err(|e| e.0);
                                super::printing::print(&doc, "Image printed.", 1, &target, super::printing::Paper::default(), &mut log).map_err(cd_core::Error)?;
                            }
                            s.print_log(pat, &text)?;
                        }
                        "mount" => {
                            s.require(cd_model::EnumPermType::ImageCreate)?;
                            st.mount_req = Some(super::mounts::MountReq::Pick);
                        }
                        "unmount" => {
                            let Some((m, _, _)) = &st.mount else { return Err(cd_core::Error("Only for mounts.".into())) };
                            let mn = m.mount_num;
                            s.mount_unmount(mn, st.mount_item.map_or(-1, |x| x as i32))?;
                            reload = true;
                        }
                        "paste" => {
                            s.require(cd_model::EnumPermType::ImageCreate)?;
                            let img = arboard::Clipboard::new().and_then(|mut c| c.get_image()).map_err(|_| cd_core::Error("No bitmap or file present on clipboard".into()))?;
                            let rgba = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()).ok_or_else(|| cd_core::Error("No bitmap or file present on clipboard".into()))?;
                            let mut jpg = vec![];
                            image::DynamicImage::ImageRgba8(rgba).to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 100)).map_err(|e| cd_core::Error(e.to_string()))?;
                            let cat = Self::images_category(st);
                            let d = s.image_import_bytes(&mut st.v, &jpg, ".jpg", ImageType::Photo, cat)?;
                            st.sel = Some(Sel::Doc(d.doc_num));
                            st.info = Some(s.doc_info_open(&st.v, d.doc_num, true, false)?);
                            reload = true;
                        }
                        "copy" => {
                            let Some(sh) = &st.shown else { return cd_core::Result::Err(cd_core::Error("Please select a document first.".into())) };
                            st.copied = Some(sh.doc.doc_num);
                            let Some(raw) = &sh.raw else { return cd_core::Result::Err(cd_core::Error("Only pictures can be copied.".into())) };
                            let c = render(raw, &sh.doc);
                            let bytes: Vec<u8> = c.pixels().iter().flat_map(|p| p.to_array()).collect();
                            arboard::Clipboard::new()
                                .and_then(|mut cb| cb.set_image(arboard::ImageData { width: c.resolution()[0], height: c.resolution()[1], bytes: bytes.into() }))
                                .map_err(|e| cd_core::Error(e.to_string()))?;
                        }
                        "export" => {
                            let Some((d, _)) = &target else { return Err(cd_core::Error("No item is currently selected".into())) };
                            s.image_export_check(d)?;
                            let tiff = matches!(cd_core::images::extension(&d.file_name).as_str(), ".tiff" | ".tif");
                            let name = if tiff { d.file_name.replace(&cd_core::images::extension(&d.file_name), ".jpg") } else { d.file_name.clone() };
                            let Some(path) = rfd::FileDialog::new().set_title("Export a Document").set_file_name(&name).save_file() else { return Ok(()) };
                            let bytes = s.image_bytes(&st.v, d)?;
                            if cd_core::images::has_image_extension(&d.file_name) {
                                let raw = image::load_from_memory(&bytes).map_err(|_| cd_core::Error("Unable to export, file not found.".into()))?;
                                let c = render(&raw, d);
                                let rgba = image::RgbaImage::from_raw(c.resolution()[0] as u32, c.resolution()[1] as u32, c.pixels().iter().flat_map(|p| p.to_array()).collect()).unwrap();
                                let mut out = vec![];
                                image::DynamicImage::ImageRgba8(rgba).to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)).map_err(|e| cd_core::Error(e.to_string()))?;
                                std::fs::write(&path, out).map_err(|e| cd_core::Error(e.to_string()))?;
                            } else {
                                std::fs::write(&path, bytes).map_err(|e| cd_core::Error(format!("Unable to export file, may be in use: {e}")))?;
                            }
                            s.image_export_log(d, &path.to_string_lossy())?;
                            st.notice = Some("Done.".into());
                        }
                        "delete" => match (&target, st.sel) {
                            (Some((d, m)), _) => {
                                s.image_delete_check(d, m.is_some())?;
                                st.ask = Some(Ask::Delete(d.clone(), m.is_some()));
                            }
                            (None, Some(Sel::Mount(n))) => {
                                if s.mount_delete_check(n)? {
                                    st.ask = Some(Ask::DeleteMount(n));
                                } else {
                                    s.mount_delete(&mut st.v, n)?;
                                    st.sel = None;
                                    reload = true;
                                }
                            }
                            _ => return Err(cd_core::Error("No item is currently selected".into())),
                        },
                        "info" => {
                            let Some((d, m)) = &target else { return Ok(()) };
                            st.info = Some(s.doc_info_open(&st.v, d.doc_num, false, m.is_some())?);
                        }
                        "open" => {
                            let Some((d, _)) = &target else { return Ok(()) };
                            let path = if st.v.pat_folder.is_empty() {
                                let p = std::env::temp_dir().join(&d.file_name);
                                std::fs::write(&p, s.image_bytes(&st.v, d)?).map_err(|e| cd_core::Error(e.to_string()))?;
                                p.to_string_lossy().into_owned()
                            } else {
                                cd_core::Session::image_path(&st.v, d)
                            };
                            let _ = std::process::Command::new("cmd").args(["/C", "start", "", &path]).spawn();
                        }
                        k => {
                            let Some((d, m)) = &target else { return Ok(()) };
                            let t = match k {
                                "rotl" => Turn::Left,
                                "rotr" => Turn::Right,
                                "rot180" => Turn::Half,
                                _ => Turn::Flip,
                            };
                            s.image_turn(&st.v, d.doc_num, t, m.as_ref())?;
                            reload = true;
                        }
                    }
                    Ok(())
                })();
                if let Err(e) = r {
                    st.notice = Some(e.0);
                }
            }
        }
        if reload {
            result = self.images_load(&ctx);
        }
        result
    }
}
