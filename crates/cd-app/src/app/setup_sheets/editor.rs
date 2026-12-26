//! The sheet definition editor (FormSheetDefEdit): the page canvas with the fields at their places, selection,
//! dragging and resizing, the Add buttons and field windows, the field list, Show boxes, align, pages, copy and
//! paste, undo, Delete and Save.
use super::{btn, btn_on, card, font_list, PropsWin, State};
use cd_core::setup_sheets::edit::{self, Align, Drag, Editor, FieldWin, MedicalLists};
use cd_core::setup_sheets::{self as sh, Props};
use cd_core::Session;
use cd_model::SheetFieldType as T;
use eframe::egui::{self, pos2, vec2, Button, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind};

/// The editor window's state.
pub(in crate::app) struct EditorWin {
    pub(in crate::app) e: Editor,
    /// An open field window: the field's index (None for a new field) and its boxes.
    pub(in crate::app) field_win: Option<(Option<usize>, FieldWin)>,
    drag: Option<Drag>,
    pub(super) ask: Option<Ask>,
    lists: MedicalLists,
    cat_names: Vec<(i64, String)>,
    pub(super) images_in_db: bool,
    image_folder: Option<String>,
    textures: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// The canvas's visible center, in sheet units (where Paste puts fields).
    view_center: (i32, i32),
}

#[derive(Clone, Debug)]
pub(super) enum Ask {
    DeleteSheet,
    DeleteFields,
    Copy(String),
    /// Save's eClipboard question (the box checked or not).
    EClipboard(bool),
    /// "Are you sure...?" after the box was checked.
    EClipboardSure,
    /// The Auto Snap box (its text).
    Snap(String),
    /// A mobile header's box: the field (None for a new one) and its text.
    MobileHeader(Option<usize>, String),
    /// FrmSheetFieldGridType: the grid types the sheet offers and the one picked.
    GridType(Vec<&'static str>, usize),
    /// FormSheetFieldGrid's growth behavior question.
    GridGrowth,
}

impl EditorWin {
    pub(in crate::app) fn new(s: &mut Session, mut e: Editor) -> Result<EditorWin, String> {
        if e.sheet.def.sheet_def_num > 0 {
            e.eclipboard_uses = s.sheet_eclipboard_in_use(e.sheet.def.sheet_def_num).map_err(|x| x.0)?;
        }
        let lists = s.sheet_medical_lists().map_err(|x| x.0)?;
        let cat_names = s.sheet_image_cat_names().map_err(|x| x.0)?;
        let images_in_db = s.sheet_images_in_db().unwrap_or(true);
        let image_folder = s.sheet_image_folder().ok();
        Ok(EditorWin { e, field_win: None, drag: None, ask: None, lists, cat_names, images_in_db, image_folder, textures: Default::default(), view_center: (400, 300) })
    }

    fn cat_name(&self, n: i64) -> String {
        self.cat_names.iter().find(|c| c.0 == n).map(|c| c.1.clone()).unwrap_or_default()
    }

    /// Opens the window for an existing field (a double click or the field list).
    pub(in crate::app) fn edit_field(&mut self, field: usize, s: &mut Session) {
        let f = self.e.sheet.fields[field].clone();
        if f.field_type == T::MobileHeader {
            if !self.e.is_internal {
                self.ask = Some(Ask::MobileHeader(Some(field), f.ui_label_mobile.clone()));
            }
            return;
        }
        if f.field_type == T::Grid {
            // FormSheetFieldGrid sizes the field itself as it loads.
            let width = s.sheet_grid_width(&f.field_name).unwrap_or(0);
            let sheet = self.e.sheet.clone();
            let w = edit::grid_window(&sheet, &mut self.e.sheet.fields[field], width);
            self.field_win = Some((Some(field), FieldWin::Grid(w)));
            return;
        }
        let mut w = FieldWin::open(&self.e.sheet, &f, false, &self.lists);
        if let FieldWin::Image(iw) = &mut w {
            iw.files = s.sheet_image_files().unwrap_or_default();
            iw.image_size = self.image_size(&iw.file);
        }
        if let FieldWin::PatImage(pw) = &mut w {
            pw.set_cats(s.sheet_props_lists().map(|l| l.image_cats).unwrap_or_default());
        }
        self.field_win = Some((Some(field), w));
    }

    /// An Add button: 24.3's refusals, else the field's window on a new field.
    pub(in crate::app) fn add_button(&mut self, t: T, s: &mut Session) -> Option<String> {
        if let Some(m) = edit::add_refusal(self.e.sheet.def.sheet_type, t) {
            return Some(m.into());
        }
        if t == T::Grid {
            // FrmSheetFieldGridType first (nothing when the sheet type offers no grids).
            let types = cd_core::sheets_fill::grids::grids_available(self.e.sheet.def.sheet_type);
            if !types.is_empty() {
                self.ask = Some(Ask::GridType(types, 0));
            }
            return None;
        }
        if t == T::ScreenChart {
            // butScreenChart_Click: the chart is added at once, with no window.
            match cd_core::screening::new_chart_field(&self.e.sheet.fields) {
                Ok(f) => self.e.add_from_window(f),
                Err(m) => return Some(m.into()),
            }
            return None;
        }
        if (t == T::Image || t == T::PatImage) && self.images_in_db {
            return Some("Not allowed because not using AtoZ folder".into());
        }
        let f = edit::new_for_button(&self.e.sheet.def, t);
        let mut w = FieldWin::open(&self.e.sheet, &f, true, &self.lists);
        if let FieldWin::Image(iw) = &mut w {
            iw.files = s.sheet_image_files().unwrap_or_default();
        }
        if let FieldWin::PatImage(pw) = &mut w {
            pw.set_cats(s.sheet_props_lists().map(|l| l.image_cats).unwrap_or_default());
        }
        self.field_win = Some((None, w));
        None
    }

    fn image_size(&self, file: &str) -> Option<(i32, i32)> {
        if file == "Patient Info.gif" {
            return image::load_from_memory(sh::PATIENT_INFO_GIF).ok().map(|i| (i.width() as i32, i.height() as i32));
        }
        let folder = self.image_folder.as_ref()?;
        let p = std::path::Path::new(folder).join(file);
        image::image_dimensions(&p).ok().map(|(w, h)| (w as i32, h as i32))
    }

    fn texture(&mut self, ctx: &egui::Context, file: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(file) {
            return t.clone();
        }
        let img = if file == "Patient Info.gif" {
            image::load_from_memory(sh::PATIENT_INFO_GIF).ok()
        } else {
            self.image_folder.as_ref().and_then(|f| image::open(std::path::Path::new(f).join(file)).ok())
        };
        let t = img.map(|i| {
            let rgba = i.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            ctx.load_texture(format!("sheet_img_{file}"), egui::ColorImage::from_rgba_unmultiplied(size, &rgba), Default::default())
        });
        self.textures.insert(file.to_string(), t.clone());
        t
    }
}

fn color(argb: i32) -> Color32 {
    if argb == 0 {
        return Color32::BLACK;
    }
    let u = argb as u32;
    Color32::from_rgb((u >> 16) as u8, (u >> 8) as u8, u as u8)
}

fn argb(c: Color32) -> i32 {
    (0xFF00_0000u32 | (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32) as i32
}

const TYPE_LABELS: &[(T, &str)] = &[
    (T::OutputText, "Output Text"),
    (T::InputField, "Input Field"),
    (T::StaticText, "Static Text"),
    (T::CheckBox, "Check Box"),
    (T::ComboBox, "Combo Box"),
    (T::Image, "Static Image"),
    (T::PatImage, "Pat Image"),
    (T::Line, "Line"),
    (T::Rectangle, "Rectangle"),
    (T::SigBox, "Signature"),
    (T::SigBoxPractice, "SigPractice"),
    (T::Special, "Special"),
    (T::Grid, "Grid"),
    (T::ScreenChart, "ScreenChart"),
    (T::MobileHeader, "MobileHeader"),
];

/// The field types this part of the port adds and edits.
fn editable(t: T) -> bool {
    matches!(t, T::OutputText | T::InputField | T::StaticText | T::CheckBox | T::Image | T::Line | T::Rectangle | T::SigBox | T::SigBoxPractice | T::ComboBox | T::PatImage | T::Grid | T::Special | T::ScreenChart)
}

pub(super) fn show(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Result<(), String> {
    let Some(ew) = &mut st.editor else { return Ok(()) };
    if let Some(Ask::EClipboard(mut checked)) = ew.ask.clone() {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sheets_eclip")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(edit::ECLIPBOARD_QUESTION);
            ui.checkbox(&mut checked, edit::ECLIPBOARD_CHECK);
            ui.horizontal(|ui| {
                if btn(ui, "OK", 80.0) {
                    answer = Some(true);
                }
                if btn(ui, "Cancel", 80.0) {
                    answer = Some(false);
                }
            });
        });
        ew.ask = Some(Ask::EClipboard(checked));
        match answer {
            Some(false) => ew.ask = None,
            Some(true) if checked => ew.ask = Some(Ask::EClipboardSure),
            Some(true) => {
                ew.ask = None;
                return finish_save(st, s, false);
            }
            None => {}
        }
        return Ok(());
    }
    if let Some(Ask::Snap(mut text)) = ew.ask.clone() {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sheets_snap")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label("Please enter auto snap column width between 10 and 100, or 0 to disable.");
            ui.text_edit_singleline(&mut text);
            ui.horizontal(|ui| {
                if btn(ui, "OK", 80.0) {
                    answer = Some(true);
                }
                if btn(ui, "Cancel", 80.0) {
                    answer = Some(false);
                }
            });
        });
        ew.ask = Some(Ask::Snap(text.clone()));
        match answer {
            Some(true) => match ew.e.set_snap(&text) {
                Ok(()) => ew.ask = None,
                Err(m) => st.notice = Some(m),
            },
            Some(false) => ew.ask = None,
            None => {}
        }
        return Ok(());
    }
    if let Some(Ask::GridType(types, mut sel)) = ew.ask.clone() {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sheets_grid_type")).show(ctx, |ui| {
            ui.set_max_width(300.0);
            ui.label("Grid Type");
            egui::ComboBox::from_id_salt("sheets_grid_type_combo").selected_text(types[sel]).width(220.0).show_ui(ui, |ui| {
                for (i, t) in types.iter().enumerate() {
                    if ui.selectable_label(sel == i, *t).clicked() {
                        sel = i;
                    }
                }
            });
            ui.horizontal(|ui| {
                if btn(ui, "OK", 80.0) {
                    answer = Some(true);
                }
                if btn(ui, "Cancel", 80.0) {
                    answer = Some(false);
                }
            });
        });
        ew.ask = Some(Ask::GridType(types.clone(), sel));
        match answer {
            Some(true) => {
                ew.ask = None;
                let mut f = edit::new_grid(types[sel]);
                if sh::is_chart_module(ew.e.sheet.def.sheet_type) {
                    f.growth_behavior = cd_model::GrowthBehaviorEnum::None;
                }
                let width = s.sheet_grid_width(&f.field_name).unwrap_or(0);
                let w = edit::grid_window(&ew.e.sheet, &mut f, width);
                ew.field_win = Some((None, FieldWin::Grid(w)));
            }
            Some(false) => ew.ask = None,
            None => {}
        }
        return Ok(());
    }
    if let Some(Ask::GridGrowth) = ew.ask {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sheets_grid_growth")).show(ctx, |ui| {
            ui.set_max_width(400.0);
            ui.label(edit::GRID_GROWTH_QUESTION);
            ui.horizontal(|ui| {
                if btn(ui, "Yes", 80.0) {
                    answer = Some(true);
                }
                if btn(ui, "No", 80.0) {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            ew.ask = None;
            if let Some((_, FieldWin::Grid(w))) = &mut ew.field_win {
                w.growth_enabled = yes;
            }
        }
        return Ok(());
    }
    if let Some(Ask::MobileHeader(field, mut text)) = ew.ask.clone() {
        let mut answer: Option<Option<bool>> = None;
        egui::Modal::new(egui::Id::unique("sheets_mobile_header")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label("Mobile Header");
            ui.add(egui::TextEdit::singleline(&mut text).char_limit(255).desired_width(340.0));
            ui.horizontal(|ui| {
                if field.is_some() && btn(ui, "Delete", 80.0) {
                    answer = Some(None);
                }
                if btn(ui, "OK", 80.0) {
                    answer = Some(Some(true));
                }
                if btn(ui, "Cancel", 80.0) {
                    answer = Some(Some(false));
                }
            });
        });
        ew.ask = Some(Ask::MobileHeader(field, text.clone()));
        if let Some(a) = answer {
            ew.ask = None;
            match (a, field) {
                (None, Some(i)) => ew.e.edit_mobile_header(i, None),
                (Some(true), Some(i)) => ew.e.edit_mobile_header(i, Some(&text)),
                (Some(true), None) => ew.e.add_mobile_header(&text),
                _ => {}
            }
        }
        return Ok(());
    }
    if let Some(Ask::EClipboardSure) = ew.ask {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sheets_eclip_sure")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(edit::ECLIPBOARD_SURE);
            ui.horizontal(|ui| {
                if btn(ui, "Yes", 80.0) {
                    answer = Some(true);
                }
                if btn(ui, "No", 80.0) {
                    answer = Some(false);
                }
            });
        });
        if let Some(force) = answer {
            ew.ask = None;
            return finish_save(st, s, force);
        }
        return Ok(());
    }
    if let Some(a) = ew.ask.clone() {
        let text = match &a {
            Ask::DeleteSheet => "Delete entire sheet?".to_string(),
            Ask::DeleteFields => "Delete selected fields?".to_string(),
            Ask::Copy(m) => m.clone(),
            Ask::EClipboard(_) | Ask::EClipboardSure | Ask::Snap(_) | Ask::MobileHeader(..) | Ask::GridType(..) | Ask::GridGrowth => String::new(),
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sheets_ask")).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.label(text);
            ui.horizontal(|ui| {
                if btn(ui, "OK", 80.0) {
                    answer = Some(true);
                }
                if btn(ui, "Cancel", 80.0) {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            ew.ask = None;
            if yes {
                match a {
                    Ask::DeleteSheet => match s.sheet_delete(&ew.e.sheet.def) {
                        Ok(()) => {
                            st.editor = None;
                            refresh_list(st, s)?;
                        }
                        Err(e) => st.notice = Some(e.0),
                    },
                    Ask::DeleteFields => {
                        if let Some(m) = ew.e.delete_selected() {
                            st.notice = Some(m);
                        }
                    }
                    Ask::Copy(_) => ew.e.copy(),
                    Ask::EClipboard(_) | Ask::EClipboardSure | Ask::Snap(_) | Ask::MobileHeader(..) | Ask::GridType(..) | Ask::GridGrowth => {}
                }
            }
        }
        return Ok(());
    }
    if ew.field_win.is_some() {
        return show_field_win(ctx, st, s);
    }
    let mut action: Option<&str> = None;
    let mut add: Option<T> = None;
    let mut open = true;
    let mut edit_field = None;
    let screen = ctx.content_rect();
    let size = vec2((screen.width() - 40.0).min(1400.0), (screen.height() - 60.0).min(1000.0));
    let internal = ew.e.is_internal;
    let title = ew.e.title();
    let t = ew.e.sheet.def.sheet_type;
    let buttons = ew.e.buttons();
    let ctrl = ctx.input(|i| i.modifiers.command);
    egui::Window::new(title).id(egui::Id::unique("sheets_editor")).open(&mut open).collapsible(false).resizable(false).fixed_size(size).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 20.0)).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            let canvas_w = size.x - 290.0;
            ui.vertical(|ui| {
                ui.set_width(canvas_w);
                ui.set_height(size.y - 10.0);
                egui::ScrollArea::both().id_salt("sheets_canvas").auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
                    ew.view_center = ((viewport.center().x) as i32, (viewport.center().y) as i32);
                    canvas(ui, ew, ctrl, &mut edit_field);
                });
            });
            ui.vertical(|ui| {
                ui.set_width(270.0);
                egui::ScrollArea::vertical().id_salt("sheets_side").auto_shrink([false, false]).max_height(size.y - 50.0).show(ui, |ui| {
                    ui.label(RichText::new(&ew.e.sheet.def.description).strong().size(15.0));
                    if internal {
                        ui.label(RichText::new("This is an internal sheet, so it may not be edited.  Make a copy instead.").color(Color32::from_rgb(160, 30, 30)));
                    }
                    let tab = ew.e.tab_mode;
                    ui.horizontal(|ui| {
                        if btn_on(ui, !tab, "Edit Properties", 130.0) {
                            action = Some("props");
                        }
                        if !internal {
                            let label = if tab { RichText::new("Tab Order").strong().color(Color32::from_rgb(30, 60, 200)) } else { RichText::new("Tab Order") };
                            if ui.add(Button::new(label).selected(tab).min_size(vec2(90.0, 24.0))).clicked() {
                                action = Some("tab");
                            }
                        }
                    });
                    if !internal {
                        ui.horizontal(|ui| {
                            if btn_on(ui, !tab, "Auto Snap", 90.0) {
                                action = Some("snap");
                            }
                            if ew.e.snap > 0 {
                                ui.label(format!("every {}", ew.e.snap));
                            }
                        });
                    }
                    if !internal && sh::is_mobile_allowed(t) && btn_on(ui, !tab, "Add Mobile Header", 150.0) {
                        action = Some("mobileheader");
                    }
                    if tab {
                        ui.label(RichText::new("Click input fields, check boxes and combo boxes in the order the Tab key should visit them. Click one again to take it out.").color(Color32::from_rgb(30, 60, 200)));
                    }
                    if !internal {
                        ui.add_enabled_ui(!tab, |ui| ui.group(|ui| {
                            ui.label(RichText::new("Add Field").strong());
                            ui.horizontal_wrapped(|ui| {
                                for (ty, label) in TYPE_LABELS {
                                    if !buttons.contains(ty) {
                                        continue;
                                    }
                                    let on = editable(*ty);
                                    let r = ui.add_enabled(on, Button::new(*label).min_size(vec2(118.0, 24.0)));
                                    if r.clicked() {
                                        add = Some(*ty);
                                    }
                                    if !on {
                                        r.on_disabled_hover_text("Not built yet in this program.");
                                    }
                                }
                            });
                        }));
                        ui.add_enabled_ui(!tab, |ui| ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Show").strong());
                                if btn(ui, "All", 50.0) {
                                    action = Some("all");
                                }
                                if btn(ui, "None", 50.0) {
                                    action = Some("none");
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                for (ty, label) in TYPE_LABELS {
                                    if !buttons.contains(ty) {
                                        continue;
                                    }
                                    let i = ty.0 as usize;
                                    let mut v = ew.e.show[i];
                                    if ui.checkbox(&mut v, *label).changed() {
                                        ew.e.show[i] = v;
                                        ew.e.selected.clear();
                                        ew.e.show_changed();
                                    }
                                }
                            });
                        }));
                    }
                    ui.label("Fields");
                    let showing = ew.e.showing();
                    let cat = |n: i64| ew.cat_name(n);
                    let texts: Vec<String> = showing.iter().map(|i| edit::list_text(&ew.e.sheet.fields[*i], &cat)).collect();
                    card(ui, vec2(255.0, 220.0), |ui| {
                        egui::ScrollArea::vertical().id_salt("sheets_fields").auto_shrink([false, false]).show(ui, |ui| {
                            for (r, text) in texts.iter().enumerate() {
                                let one_line: String = text.lines().next().unwrap_or("").chars().take(60).collect();
                                let resp = ui.selectable_label(ew.e.selected.contains(&r), one_line);
                                if resp.clicked() {
                                    if ctrl {
                                        if let Some(p) = ew.e.selected.iter().position(|x| *x == r) {
                                            ew.e.selected.remove(p);
                                        } else {
                                            ew.e.selected.push(r);
                                            ew.e.selected.sort_unstable();
                                        }
                                    } else {
                                        ew.e.selected = vec![r];
                                    }
                                }
                                if resp.double_clicked() {
                                    edit_field = Some(showing[r]);
                                }
                            }
                        });
                    });
                    if !internal {
                        ui.add_enabled_ui(!tab, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Align");
                                for (k, l) in [("left", "Left"), ("center", "Center"), ("right", "Right"), ("top", "Top")] {
                                    if btn(ui, l, 52.0) {
                                        action = Some(k);
                                    }
                                }
                            });
                        });
                        if !sh::is_single_page(t) && !sh::is_chart_module(t) {
                            ui.horizontal(|ui| {
                                ui.label(format!("Pages ({})", ew.e.sheet.def.page_count));
                                if btn(ui, "Add", 60.0) {
                                    action = Some("pageadd");
                                }
                                if btn(ui, "Remove", 70.0) {
                                    action = Some("pageremove");
                                }
                            });
                        }
                        ui.add_enabled_ui(!tab, |ui| {
                        ui.horizontal(|ui| {
                            if btn(ui, "Copy Ctrl-C", 120.0) {
                                action = Some("copy");
                            }
                            if btn_on(ui, ew.e.can_paste(), "Paste Ctrl-V", 120.0) {
                                action = Some("paste");
                            }
                        });
                        ui.horizontal(|ui| {
                            if btn_on(ui, ew.e.can_undo(), "Undo Ctrl-Z", 120.0) {
                                action = Some("undo");
                            }
                            if btn_on(ui, ew.e.can_redo(), "Redo Ctrl-Y", 120.0) {
                                action = Some("redo");
                            }
                        });
                        });
                    }
                });
                // The window's buttons stay in view below the scrolling side panel.
                ui.add_space(6.0);
                let tab = ew.e.tab_mode;
                if !internal {
                    ui.horizontal(|ui| {
                        if btn_on(ui, !tab, "Delete", 80.0) {
                            action = Some("delete");
                        }
                        if ui.add_enabled(!tab, Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                            action = Some("save");
                        }
                        if btn(ui, "Cancel", 80.0) {
                            action = Some("cancel");
                        }
                    });
                } else if btn(ui, "Close", 80.0) {
                    action = Some("cancel");
                }
            });
        });
    });
    // Keys, while no text box has the focus.
    if !internal && action.is_none() && ctx.memory(|m| m.focused().is_none()) {
        let (shift, keys) = ctx.input(|i| {
            let k = [egui::Key::ArrowUp, egui::Key::ArrowDown, egui::Key::ArrowLeft, egui::Key::ArrowRight, egui::Key::Delete, egui::Key::Backspace, egui::Key::C, egui::Key::V, egui::Key::Z, egui::Key::Y];
            (i.modifiers.shift, k.iter().filter(|k| i.key_pressed(**k)).copied().collect::<Vec<_>>())
        });
        let step = if shift { 7 } else { 1 };
        for k in keys {
            match k {
                egui::Key::ArrowUp if !ew.e.selected.is_empty() => ew.e.nudge(0, -step),
                egui::Key::ArrowDown if !ew.e.selected.is_empty() => ew.e.nudge(0, step),
                egui::Key::ArrowLeft if !ew.e.selected.is_empty() => ew.e.nudge(-step, 0),
                egui::Key::ArrowRight if !ew.e.selected.is_empty() => ew.e.nudge(step, 0),
                egui::Key::Delete | egui::Key::Backspace if !ew.e.selected.is_empty() => ew.ask = Some(Ask::DeleteFields),
                egui::Key::C if ctrl && !ew.e.tab_mode => action = Some("copy"),
                egui::Key::V if ctrl && !ew.e.tab_mode => action = Some("paste"),
                egui::Key::Z if ctrl => action = Some("undo"),
                egui::Key::Y if ctrl => action = Some("redo"),
                _ => {}
            }
        }
    }
    if !open || action == Some("cancel") {
        st.editor = None;
        refresh_list(st, s)?;
        return Ok(());
    }
    if let Some(f) = edit_field {
        let ty = ew.e.sheet.fields[f].field_type;
        if editable(ty) || internal {
            ew.edit_field(f, s);
        } else {
            st.notice = Some(format!("Editing {} fields is not built yet in this program.", sh::field_type_description(ty)));
        }
        return Ok(());
    }
    if let Some(ty) = add {
        if let Some(m) = ew.add_button(ty, s) {
            st.notice = Some(m);
        }
        return Ok(());
    }
    let mut msg: Option<String> = None;
    match action {
        Some("props") => {
            let lists = s.sheet_props_lists().map_err(|e| e.0)?;
            let p = Props::open(&ew.e.sheet.def, Some(&ew.e.sheet.fields), false, internal);
            st.props = Some(PropsWin { p, lists, def: ew.e.sheet.def.clone(), from_editor: true });
            return Ok(());
        }
        Some("tab") => ew.e.toggle_tab_mode(),
        Some("mobileheader") => ew.ask = Some(Ask::MobileHeader(None, String::new())),
        Some("snap") => ew.ask = Some(Ask::Snap(ew.e.snap.to_string())),
        Some("all") => {
            ew.e.show = [true; 17];
            ew.e.selected.clear();
            ew.e.show_changed();
        }
        Some("none") => {
            ew.e.show = [false; 17];
            ew.e.selected.clear();
            ew.e.show_changed();
        }
        Some("left") => msg = ew.e.align(Align::Left).err(),
        Some("center") => msg = ew.e.align(Align::Center).err(),
        Some("right") => msg = ew.e.align(Align::Right).err(),
        Some("top") => msg = ew.e.align(Align::Top).err(),
        Some("pageadd") => msg = ew.e.page_add().err(),
        Some("pageremove") => msg = ew.e.page_remove().err(),
        Some("copy") => match ew.e.copy_question() {
            Some(q) => ew.ask = Some(Ask::Copy(q)),
            None => ew.e.copy(),
        },
        Some("paste") => ew.e.paste(None, ew.view_center),
        Some("undo") => ew.e.undo(),
        Some("redo") => ew.e.redo(),
        Some("delete") => {
            if ew.e.is_new {
                st.editor = None;
                refresh_list(st, s)?;
                return Ok(());
            }
            ew.ask = Some(Ask::DeleteSheet);
        }
        Some("save") => match s.sheet_editor_save(&mut ew.e) {
            Ok(edit::SaveOutcome::AskEClipboard(removed)) => {
                msg = removed;
                ew.ask = Some(Ask::EClipboard(false));
            }
            Ok(out) => {
                if let edit::SaveOutcome::SavedRemoved(m) = out {
                    st.notice = Some(m);
                }
                return saved(st, s);
            }
            Err(e) => msg = Some(e.0),
        },
        _ => {}
    }
    if let Some(m) = msg {
        st.notice = Some(m);
    }
    if let Some(ew) = &mut st.editor {
        if let Some(m) = ew.e.message.take() {
            st.notice = Some(m);
        }
    }
    Ok(())
}

fn refresh_list(st: &mut State, s: &mut Session) -> Result<(), String> {
    if let Some(l) = &mut st.list {
        l.w.custom = s.sheets_custom().map_err(|e| e.0)?;
        l.sel_custom = None;
    }
    Ok(())
}

/// The page: fields drawn at their places; clicks select, drags move or resize, a drag on empty paper selects what it
/// touches, a double click edits.
fn canvas(ui: &mut egui::Ui, ew: &mut EditorWin, ctrl: bool, edit_field: &mut Option<usize>) {
    let d = ew.e.sheet.def.clone();
    let (w, h) = edit::panel_size(&d);
    let (rect, resp) = ui.allocate_exact_size(vec2(w as f32 + 8.0, h as f32 + 8.0), Sense::click_and_drag());
    let origin = rect.min + vec2(4.0, 4.0);
    let painter = ui.painter_at(rect);
    painter.rect_filled(Rect::from_min_size(origin, vec2(w as f32, h as f32)), 0.0, Color32::WHITE);
    painter.rect_stroke(Rect::from_min_size(origin, vec2(w as f32, h as f32)), 0.0, Stroke::new(1.0, Color32::from_gray(170)), StrokeKind::Outside);
    let to_doc = |p: Pos2| ((p.x - origin.x).round() as i32, (p.y - origin.y).round() as i32);
    let at = |x: i32, y: i32| origin + vec2(x as f32, y as f32);
    // The auto snap grid (light gray).
    let (sx, sy) = ew.e.snap_lines();
    for x in &sx {
        painter.line_segment([at(*x, 0), at(*x, h)], Stroke::new(1.0, Color32::from_gray(235)));
    }
    for y in &sy {
        painter.line_segment([at(0, *y), at(w, *y)], Stroke::new(1.0, Color32::from_gray(235)));
    }
    // Page breaks (dashed green), as panelMain_Paint draws them.
    let hp = edit::height_page(&d);
    let wp = edit::width_page(&d);
    let margins = edit::MARGIN_TOP + edit::MARGIN_BOTTOM;
    for i in 1..=d.page_count {
        let y = if d.page_count == 1 {
            i * (hp - 1)
        } else {
            let bottom = ew.e.sheet.fields.iter().map(|f| f.y_pos + f.height).max().unwrap_or(0);
            if bottom <= hp && i == 1 {
                i * (hp - 1)
            } else {
                i * (hp - margins) + edit::MARGIN_TOP - 1
            }
        };
        let mut x = 0;
        while x < wp {
            painter.line_segment([at(x, y), at((x + 4).min(wp), y)], Stroke::new(1.0, Color32::from_rgb(0, 128, 0)));
            x += 9;
        }
    }
    let showing = ew.e.showing();
    let selected: Vec<usize> = ew.e.selected_fields();
    for fi in &showing {
        let f = ew.e.sheet.fields[*fi].clone();
        let sel = selected.contains(fi);
        let r = Rect::from_min_size(at(f.x_pos, f.y_pos), vec2(f.width as f32, f.height as f32));
        let c = if sel { Color32::RED } else { color(f.item_color) };
        let text_at = |p: &egui::Painter, text: &str, color: Color32, size: f32, bold: bool, align: i32| {
            let fid = FontId::proportional((size.max(2.0) * 100.0 / 72.0).max(6.0));
            let galley = p.layout(text.replace('\r', ""), fid, color, r.width().max(1.0));
            let x = match align {
                1 => r.right() - galley.size().x,
                2 => r.center().x - galley.size().x / 2.0,
                _ => r.left(),
            };
            let clip = p.with_clip_rect(r.intersect(rect));
            clip.galley(pos2(x, r.top()), galley.clone(), color);
            if bold {
                clip.galley(pos2(x + 0.6, r.top()), galley, color);
            }
        };
        match f.field_type {
            T::StaticText => text_at(&painter, &f.field_value, c, f.font_size, f.font_is_bold, f.text_align),
            T::OutputText => text_at(&painter, &f.field_name, if sel { Color32::RED } else { Color32::from_rgb(60, 60, 60) }, f.font_size, f.font_is_bold, f.text_align),
            T::InputField => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, if sel { Color32::RED } else { Color32::from_rgb(120, 150, 220) }), StrokeKind::Inside);
                text_at(&painter, &f.field_name, if sel { Color32::RED } else { Color32::from_rgb(40, 80, 200) }, f.font_size, f.font_is_bold, 0);
            }
            T::CheckBox => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, c), StrokeKind::Inside);
                painter.line_segment([r.left_top(), r.right_bottom()], Stroke::new(1.0, c));
                painter.line_segment([r.right_top(), r.left_bottom()], Stroke::new(1.0, c));
            }
            T::Line => {
                painter.line_segment([at(f.x_pos, f.y_pos), at(f.x_pos + f.width, f.y_pos + f.height)], Stroke::new(1.0, c));
            }
            T::Rectangle => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, c), StrokeKind::Inside);
            }
            T::ComboBox => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, if sel { Color32::RED } else { Color32::from_gray(120) }), StrokeKind::Inside);
                let shown = f.field_value.split(';').next().unwrap_or("").to_string();
                text_at(&painter, &shown, if sel { Color32::RED } else { Color32::BLACK }, 8.5, false, 0);
                let a = r.right_center() + vec2(-8.0, -2.0);
                painter.line_segment([a + vec2(-3.0, 0.0), a + vec2(0.0, 3.0)], Stroke::new(1.0, Color32::DARK_GRAY));
                painter.line_segment([a + vec2(0.0, 3.0), a + vec2(3.0, 0.0)], Stroke::new(1.0, Color32::DARK_GRAY));
            }
            T::ScreenChart => {
                // DrawScreenChart: the outline and its caption.
                let c = if sel { Color32::RED } else { Color32::from_gray(120) };
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, c), StrokeKind::Inside);
                text_at(&painter, &cd_core::screening::chart_caption(&f), c, 8.25, false, 0);
            }
            T::Image => match ew.texture(ui.ctx(), &f.field_name) {
                Some(tex) => {
                    painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    painter.rect_filled(r, 0.0, Color32::from_gray(235));
                    text_at(&painter, &format!("Image: {}", f.field_name), Color32::DARK_GRAY, 9.0, false, 0);
                }
            },
            _ => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, if sel { Color32::RED } else { Color32::from_gray(120) }), StrokeKind::Inside);
                let cat = |n: i64| ew.cat_name(n);
                text_at(&painter, &edit::list_text(&f, &cat), if sel { Color32::RED } else { Color32::from_gray(90) }, 8.0, false, 0);
            }
        }
        if let Some((n, clicked)) = ew.e.tab_badge(*fi) {
            let fid = FontId::proportional(9.0);
            let galley = painter.layout_no_wrap(n.to_string(), fid, if clicked { Color32::BLUE } else { Color32::WHITE });
            let b = Rect::from_min_size(at(f.x_pos - 1, f.y_pos - 1), vec2(galley.size().x + 2.0, 12.0));
            if clicked {
                painter.rect_filled(b, 0.0, Color32::WHITE);
                painter.rect_stroke(b, 0.0, Stroke::new(1.0, Color32::BLUE), StrokeKind::Inside);
            } else {
                painter.rect_filled(b, 0.0, Color32::BLUE);
            }
            painter.galley(b.min + vec2(1.0, 0.0), galley, Color32::BLUE);
        }
        if sel && selected.len() == 1 && !matches!(f.field_type, T::Image | T::Line) {
            // The resize handle.
            painter.rect_filled(Rect::from_min_size(at(f.x_pos + f.width - 2, f.y_pos + f.height - 2), vec2(5.0, 5.0)), 0.0, Color32::RED);
        }
    }
    if let Some(Drag::Select { x, y }) = &ew.drag {
        if let Some(p) = ui.ctx().pointer_latest_pos() {
            let (cx, cy) = to_doc(p);
            let r = Rect::from_two_pos(at(*x, *y), at(cx, cy));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::BLUE), StrokeKind::Inside);
        }
    }
    let (pressed, down, released, latest) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.interact_pos()));
    if resp.double_clicked() {
        ew.drag = None;
        if let Some(p) = latest {
            let (x, y) = to_doc(p);
            if let Some(r) = ew.e.hit_test(x, y) {
                *edit_field = Some(ew.e.showing()[r]);
            }
        }
        return;
    }
    if pressed && resp.hovered() {
        if let Some(p) = latest {
            let (x, y) = to_doc(p);
            ew.drag = Some(ew.e.mouse_down(x, y, ctrl));
        }
    } else if down {
        if let (Some(dr), Some(p)) = (&mut ew.drag, latest) {
            let (x, y) = to_doc(p);
            ew.e.mouse_drag(dr, x, y);
        }
    }
    if released {
        if let Some(dr) = ew.drag.take() {
            let (x, y) = latest.map(to_doc).unwrap_or((0, 0));
            ew.e.mouse_up(dr, x, y);
        }
    }
}

/// The open field window. OK applies it to the editor; Delete removes the field.
fn show_field_win(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Result<(), String> {
    let Some(ew) = &mut st.editor else { return Ok(()) };
    let read_only = ew.e.is_internal;
    let sheet_type = ew.e.sheet.def.sheet_type;
    let mobile = sh::is_mobile_allowed(sheet_type);
    let fonts = font_list();
    let mut result: Option<Option<Result<cd_model::SheetFieldDef, String>>> = None;
    let mut close = false;
    let mut auto_note_pick: Option<(i64, String)> = None;
    let lists = ew.lists.clone();
    let (target, win) = ew.field_win.as_mut().unwrap();
    let is_new = target.is_none();
    let title = match win {
        FieldWin::Static(_) => "Edit Static Text",
        FieldWin::Output(_) => "Edit Output Text",
        FieldWin::Input(_) => "Edit Input Field",
        FieldWin::Check(_) => "Edit Check Box",
        FieldWin::Line(_) => "Edit Line",
        FieldWin::Rect(_) => "Edit Rectangle",
        FieldWin::Image(_) => "Edit Image",
        FieldWin::Sig(_) => "Edit Signature Box Field",
        FieldWin::Combo(_) => "Edit ComboBox",
        FieldWin::PatImage(_) => "Edit Patient Image",
        FieldWin::Grid(_) => "Edit Grid",
        FieldWin::Special(_) => "Edit Special Field",
        FieldWin::ScreenChart(_) => "Edit Screen Chart",
        FieldWin::Other(_) => "Field",
    };
    let mut open = true;
    let sheet_snapshot = ew.e.sheet.clone();
    let mut check_reselect = false;
    let mut image_changed = false;
    let mut preset: Option<&'static str> = None;
    let mut grid_growth_ask = false;
    egui::Window::new(title).id(egui::Id::unique("sheets_field_win")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 40.0)).max_width(700.0).max_height(ctx.content_rect().height() - 60.0).show(ctx, |ui| {
        egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 140.0).show(ui, |ui| {
            ui.add_enabled_ui(!read_only, |ui| match win {
                FieldWin::Static(w) => {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.label("Field Value");
                            ui.add(egui::TextEdit::multiline(&mut w.value).desired_width(380.0).desired_rows(8));
                            font_boxes(ui, fonts, &mut w.font_name, &mut w.font_size, &mut w.bold);
                            growth_align(ui, &mut w.growth, Some(&mut w.align));
                            pos_boxes(ui, &mut w.pos);
                            ui.checkbox(&mut w.locked, "Lock text editing");
                            if sheet_type == cd_model::SheetTypeEnum::Statement {
                                ui.checkbox(&mut w.payment_option, "Is Payment Option");
                            }
                            if mobile {
                                ui.checkbox(&mut w.in_mobile, "Include in mobile layout");
                            }
                            color_box(ui, &mut w.color);
                        });
                        ui.vertical(|ui| {
                            ui.label("Click a field to insert it");
                            card(ui, vec2(190.0, 360.0), |ui| {
                                egui::ScrollArea::vertical().id_salt("sheets_static_fields").auto_shrink([false, false]).show(ui, |ui| {
                                    for f in edit::static_fields(sheet_type) {
                                        if ui.selectable_label(false, f).clicked() {
                                            w.value.push_str(&format!("[{f}]"));
                                        }
                                    }
                                });
                            });
                        });
                    });
                }
                FieldWin::Output(w) | FieldWin::Input(w) => {
                    let is_input = w.field.field_type == T::InputField;
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.label("Field Name");
                            card(ui, vec2(220.0, 300.0), |ui| {
                                egui::ScrollArea::vertical().id_salt("sheets_names").auto_shrink([false, false]).show(ui, |ui| {
                                    for i in 0..w.names.len() {
                                        let r = ui.selectable_label(w.sel == Some(i), w.names[i]);
                                        if r.clicked() {
                                            if is_input {
                                                edit::input_pick(w, i);
                                            } else {
                                                edit::output_pick(w, i);
                                            }
                                        }
                                    }
                                });
                            });
                            if is_input {
                                ui.horizontal(|ui| {
                                    ui.label("Auto Note");
                                    let name = w.auto_note.as_ref().map_or(String::new(), |a| a.1.clone());
                                    egui::ComboBox::from_id_salt("sheets_autonote").selected_text(name).width(150.0).show_ui(ui, |ui| {
                                        for (n, t) in &lists.auto_notes {
                                            if ui.selectable_label(false, t).clicked() {
                                                auto_note_pick = Some((*n, t.clone()));
                                            }
                                        }
                                    });
                                    if btn(ui, "Clear", 50.0) {
                                        w.auto_note = None;
                                    }
                                });
                            }
                        });
                        ui.vertical(|ui| {
                            font_boxes(ui, fonts, &mut w.font_name, &mut w.font_size, &mut w.bold);
                            if is_input {
                                growth_align(ui, &mut w.growth, None);
                            } else {
                                growth_align(ui, &mut w.growth, Some(&mut w.align));
                            }
                            pos_boxes(ui, &mut w.pos);
                            if is_input {
                                if w.sel.is_some_and(|i| w.names[i] == "misc") {
                                    ui.horizontal(|ui| {
                                        ui.label("Reportable Name");
                                        ui.text_edit_singleline(&mut w.reportable);
                                    });
                                }
                                ui.checkbox(&mut w.required, "Required");
                                ui.horizontal(|ui| {
                                    ui.label("Tab Order");
                                    ui.add(egui::TextEdit::singleline(&mut w.tab_order).desired_width(50.0));
                                });
                            } else {
                                ui.checkbox(&mut w.locked, "Lock text editing");
                                color_box(ui, &mut w.color);
                            }
                            if mobile {
                                ui.horizontal(|ui| {
                                    ui.label("Mobile Caption");
                                    ui.text_edit_singleline(&mut w.ui_label);
                                });
                            }
                        });
                    });
                }
                FieldWin::Line(w) => {
                    ui.label("Width and Height may be negative.");
                    pos_boxes(ui, &mut w.pos);
                    if sheet_type == cd_model::SheetTypeEnum::Statement {
                        ui.checkbox(&mut w.payment_option, "Is Payment Option");
                    }
                    color_box(ui, &mut w.color);
                }
                FieldWin::Rect(w) => {
                    pos_boxes(ui, &mut w.pos);
                    color_box(ui, &mut w.color);
                }
                FieldWin::Image(w) => {
                    ui.horizontal(|ui| {
                        ui.label("File Name");
                        let before = w.file.clone();
                        egui::ComboBox::from_id_salt("sheets_image_file").selected_text(&w.file).width(240.0).show_ui(ui, |ui| {
                            for f in w.files.clone() {
                                ui.selectable_value(&mut w.file, f.clone(), f);
                            }
                            ui.selectable_value(&mut w.file, "Patient Info.gif".to_string(), "Patient Info.gif");
                        });
                        if w.file != before {
                            image_changed = true;
                        }
                    });
                    if let Some((iw, ih)) = w.image_size {
                        ui.label(format!("Image size: {iw} x {ih}"));
                    } else {
                        ui.label("The image could not be read.");
                    }
                    pos_boxes(ui, &mut w.pos);
                    ui.checkbox(&mut w.keep_ratio, "Maintain Ratio");
                    if btn(ui, "Shrink to Fit", 110.0) {
                        if let Some((iw, ih)) = w.image_size {
                            let (sw, shh) = (sheet_snapshot.def.width, sheet_snapshot.def.height);
                            let (nw, nh) = shrink(iw, ih, sw, shh);
                            w.pos.w = nw.to_string();
                            w.pos.h = nh.to_string();
                        }
                    }
                }
                FieldWin::Check(w) => {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.label("Field Name");
                            card(ui, vec2(200.0, 260.0), |ui| {
                                egui::ScrollArea::vertical().id_salt("sheets_check_names").auto_shrink([false, false]).show(ui, |ui| {
                                    for i in 0..w.names.len() {
                                        if ui.selectable_label(w.sel == Some(i), &w.names[i]).clicked() {
                                            w.sel = Some(i);
                                            check_reselect = true;
                                        }
                                    }
                                });
                            });
                            if w.shows_medical(sheet_type) {
                                ui.label(if w.names[w.sel.unwrap_or(0)] == "allergy" { "Allergies" } else { "Problems" });
                                card(ui, vec2(200.0, 160.0), |ui| {
                                    egui::ScrollArea::vertical().id_salt("sheets_check_med").auto_shrink([false, false]).show(ui, |ui| {
                                        for i in 0..w.medical.len() {
                                            if ui.selectable_label(w.medical_sel == Some(i), &w.medical[i]).clicked() {
                                                w.medical_sel = Some(i);
                                            }
                                        }
                                    });
                                });
                                ui.horizontal(|ui| {
                                    ui.radio_value(&mut w.yes, true, "Yes");
                                    ui.radio_value(&mut w.yes, false, "No");
                                });
                            }
                        });
                        ui.vertical(|ui| {
                            if w.shows_radio(sheet_type) {
                                ui.label("Radio Button Value");
                                card(ui, vec2(180.0, 160.0), |ui| {
                                    egui::ScrollArea::vertical().id_salt("sheets_check_radio").auto_shrink([false, false]).show(ui, |ui| {
                                        for i in 0..w.radio_values.len() {
                                            if ui.selectable_label(w.radio_sel == Some(i), w.radio_values[i]).clicked() {
                                                w.radio_sel = Some(i);
                                            }
                                        }
                                    });
                                });
                                if mobile {
                                    ui.horizontal(|ui| {
                                        ui.label("Mobile Caption");
                                        ui.text_edit_singleline(&mut w.ui_label);
                                    });
                                }
                            }
                            if w.is_misc() {
                                ui.horizontal(|ui| {
                                    ui.label("Reportable Name");
                                    ui.text_edit_singleline(&mut w.reportable);
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Radio Group");
                                    egui::ComboBox::from_id_salt("sheets_check_group").selected_text(&w.group).width(120.0).show_ui(ui, |ui| {
                                        for g in w.groups.clone() {
                                            if ui.selectable_label(w.group == g, &g).clicked() {
                                                w.group = g.clone();
                                                if let Some(x) = sheet_snapshot.fields.iter().find(|x| !x.radio_button_group.is_empty() && x.radio_button_group == g) {
                                                    w.ui_label_misc = x.ui_label_mobile.clone();
                                                }
                                            }
                                        }
                                    });
                                    ui.add(egui::TextEdit::singleline(&mut w.group).desired_width(100.0));
                                });
                                if mobile {
                                    ui.horizontal(|ui| {
                                        ui.label("Mobile Caption");
                                        ui.text_edit_singleline(&mut w.ui_label_misc);
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Mobile Item Caption");
                                        ui.text_edit_singleline(&mut w.ui_label_misc_radio);
                                    });
                                }
                            }
                            if w.shows_nonmisc_label(sheet_type) {
                                ui.horizontal(|ui| {
                                    ui.label("Mobile Caption");
                                    ui.text_edit_singleline(&mut w.ui_label_nonmisc);
                                });
                            }
                            pos_boxes(ui, &mut w.pos);
                            ui.checkbox(&mut w.required, "Required");
                            ui.horizontal(|ui| {
                                ui.label("Tab Order");
                                ui.add(egui::TextEdit::singleline(&mut w.tab_order).desired_width(50.0));
                            });
                        });
                    });
                }
                FieldWin::PatImage(w) => {
                    ui.horizontal(|ui| {
                        ui.label("Image Category");
                        let shown = w.sel.map(|i| w.cats[i].1.clone()).unwrap_or_default();
                        egui::ComboBox::from_id_salt("sheets_patimage_cat").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                            for (i, c) in w.cats.clone().iter().enumerate() {
                                if ui.selectable_label(w.sel == Some(i), &c.1).clicked() {
                                    w.sel = Some(i);
                                }
                            }
                        });
                    });
                    pos_boxes(ui, &mut w.pos);
                }
                FieldWin::Sig(w) => {
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(&mut w.name);
                    });
                    pos_boxes(ui, &mut w.pos);
                    if mobile {
                        ui.horizontal(|ui| {
                            ui.label("Mobile Caption");
                            ui.text_edit_singleline(&mut w.ui_label);
                        });
                    }
                    ui.checkbox(&mut w.required, "Required");
                    ui.checkbox(&mut w.allow_electronic, "Allow Electronic Signatures");
                    ui.checkbox(&mut w.restrict_to_providers, "Restrict Signatures to Providers");
                }
                FieldWin::Combo(w) => {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            pos_boxes(ui, &mut w.pos);
                            ui.horizontal(|ui| {
                                ui.label("Tab Order");
                                ui.add(egui::TextEdit::singleline(&mut w.tab_order).desired_width(50.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Reportable Name");
                                ui.text_edit_singleline(&mut w.reportable);
                            });
                            if mobile {
                                ui.horizontal(|ui| {
                                    ui.label("Mobile Caption");
                                    ui.text_edit_singleline(&mut w.ui_label);
                                });
                            }
                            ui.horizontal(|ui| {
                                ui.label("Option");
                                let r = ui.add(egui::TextEdit::singleline(&mut w.option).desired_width(150.0));
                                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    w.add();
                                }
                                if btn(ui, "Add", 60.0) {
                                    w.add();
                                }
                            });
                            ui.label("Pre-set options");
                            card(ui, vec2(160.0, 110.0), |ui| {
                                for p in edit::COMBO_PRESETS {
                                    if ui.selectable_label(false, p).clicked() {
                                        preset = Some(p);
                                    }
                                }
                            });
                        });
                        ui.vertical(|ui| {
                            card(ui, vec2(220.0, 300.0), |ui| {
                                egui::ScrollArea::vertical().id_salt("sheets_combo_opts").auto_shrink([false, false]).show(ui, |ui| {
                                    for (i, o) in w.options.clone().iter().enumerate() {
                                        if ui.selectable_label(w.sel == Some(i), o).clicked() {
                                            w.sel = Some(i);
                                        }
                                    }
                                });
                            });
                            ui.horizontal(|ui| {
                                if btn(ui, "Up", 50.0) {
                                    w.up();
                                }
                                if btn(ui, "Down", 50.0) {
                                    w.down();
                                }
                                if btn(ui, "Remove", 70.0) {
                                    w.remove();
                                }
                            });
                        });
                    });
                }
                FieldWin::Grid(w) => {
                    ui.horizontal(|ui| {
                        ui.label("Grid Type");
                        ui.add_enabled(false, egui::TextEdit::singleline(&mut w.field.field_name.clone()).desired_width(200.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("X");
                        ui.add(egui::TextEdit::singleline(&mut w.pos.x).desired_width(50.0));
                        ui.label("Y");
                        ui.add(egui::TextEdit::singleline(&mut w.pos.y).desired_width(50.0));
                    });
                    ui.add_enabled_ui(w.chart, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Width");
                            ui.add(egui::TextEdit::singleline(&mut w.pos.w).desired_width(50.0));
                            ui.label("Height");
                            ui.add(egui::TextEdit::singleline(&mut w.pos.h).desired_width(50.0));
                        });
                    });
                    if w.tp_benefits {
                        let mut on = w.growth_enabled;
                        if ui.checkbox(&mut on, "Enable Growth Behavior").changed() {
                            if on {
                                grid_growth_ask = true;
                            } else {
                                w.growth_enabled = false;
                            }
                        }
                    }
                    ui.add_enabled_ui(w.growth_enabled, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Growth Behavior");
                            egui::ComboBox::from_id_salt("sheets_grid_growth_combo").selected_text(w.growth.name()).show_ui(ui, |ui| {
                                let mut opts = edit::GROWTH.to_vec();
                                if w.chart {
                                    opts.extend([cd_model::GrowthBehaviorEnum::FillRightDown, cd_model::GrowthBehaviorEnum::FillDown, cd_model::GrowthBehaviorEnum::FillRight, cd_model::GrowthBehaviorEnum::FillDownFitColumns]);
                                }
                                for g in opts {
                                    if ui.selectable_label(w.growth == g, g.name()).clicked() {
                                        w.growth = g;
                                    }
                                }
                            });
                        });
                    });
                }
                FieldWin::Special(w) => {
                    ui.label("Available Fields");
                    let mut pick = None;
                    ui.add_enabled_ui(w.is_new, |ui| {
                        egui::ScrollArea::vertical().id_salt("sheets_special_list").max_height(120.0).show(ui, |ui| {
                            for (i, a) in w.avail.iter().enumerate() {
                                if ui.selectable_label(w.sel == i, &a.field_name).clicked() {
                                    pick = Some(i);
                                }
                            }
                        });
                    });
                    if let Some(i) = pick {
                        w.select(i);
                    }
                    ui.horizontal(|ui| {
                        ui.label("X Pos");
                        ui.add(egui::TextEdit::singleline(&mut w.pos.x).desired_width(50.0));
                        ui.label("Y Pos");
                        ui.add(egui::TextEdit::singleline(&mut w.pos.y).desired_width(50.0));
                    });
                    ui.add_enabled_ui(w.size_enabled, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Width");
                            if ui.add(egui::TextEdit::singleline(&mut w.pos.w).desired_width(50.0)).changed() {
                                w.width_changed();
                            }
                            ui.label("Height");
                            ui.add(egui::TextEdit::singleline(&mut w.pos.h).desired_width(50.0).interactive(!w.height_readonly));
                        });
                    });
                    if !w.info.is_empty() {
                        ui.label(&w.info);
                    }
                }
                FieldWin::ScreenChart(w) => {
                    ui.group(|ui| {
                        ui.label("Chart Type");
                        ui.radio_value(&mut w.primary, false, "Permanent Teeth");
                        ui.radio_value(&mut w.primary, true, "Primary Teeth");
                    });
                }
                FieldWin::Other(f) => {
                    ui.label(format!("{} ({})", f.field_name, sh::field_type_description(f.field_type)));
                    ui.label("Editing this kind of field is not built yet in this program.");
                }
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if btn(ui, "Cancel", 80.0) {
                close = true;
            }
            if ui.add_enabled(!read_only, Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                result = Some(None);
            }
            if ui.add_enabled(!read_only, Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked() {
                result = Some(Some(Err(String::new())));
            }
        });
    });
    if grid_growth_ask {
        st.editor.as_mut().unwrap().ask = Some(Ask::GridGrowth);
        return Ok(());
    }
    if let Some(p) = preset {
        let (hide, snomed) = s.sheet_combo_preset_checks().map_err(|e| e.0)?;
        if let Some((_, FieldWin::Combo(w))) = &mut st.editor.as_mut().unwrap().field_win {
            if let Err(m) = w.preset(p, hide, snomed) {
                st.notice = Some(m);
            }
        }
        return Ok(());
    }
    if let Some(p) = auto_note_pick {
        if let FieldWin::Input(w) = win {
            edit::input_auto_note(w, p.0, &p.1);
        }
    }
    if check_reselect {
        if let FieldWin::Check(w) = win {
            edit::check_select(w, &sheet_snapshot, &lists);
        }
    }
    if image_changed {
        let ew = st.editor.as_mut().unwrap();
        let file = match &ew.field_win {
            Some((_, FieldWin::Image(w))) => w.file.clone(),
            _ => String::new(),
        };
        let size = ew.image_size(&file);
        if let Some((_, FieldWin::Image(w))) = &mut ew.field_win {
            w.image_size = size;
            if let Some((iw, ih)) = size {
                let (nw, nh) = shrink(iw, ih, sheet_snapshot.def.width, sheet_snapshot.def.height);
                w.pos.w = nw.to_string();
                w.pos.h = nh.to_string();
            }
        }
        return Ok(());
    }
    if !open || close {
        st.editor.as_mut().unwrap().field_win = None;
        return Ok(());
    }
    let Some(r) = result else { return Ok(()) };
    let ew = st.editor.as_mut().unwrap();
    let (target, win) = ew.field_win.take().unwrap();
    match r {
        Some(_) => {
            // Delete: a new field is just dropped.
            if let Some(i) = target {
                ew.e.apply_edit(i, None);
            }
        }
        None => match edit::field_save(&win, &mut ew.e.sheet) {
            // butSpecial_Click: the chart module takes each special field once.
            Ok(f) if target.is_none() && f.field_type == T::Special && sh::is_chart_module(ew.e.sheet.def.sheet_type) && ew.e.sheet.fields.iter().any(|x| x.field_name == f.field_name) => {
                st.notice = Some("Field already exists.".into());
            }
            Ok(f) => match target {
                Some(i) => ew.e.apply_edit(i, Some(f)),
                None => ew.e.add_from_window(f),
            },
            Err(m) => {
                ew.field_win = Some((target, win));
                st.notice = Some(m);
            }
        },
    }
    let _ = (s, is_new);
    Ok(())
}

/// ShrinkToFit: the image's size, or smaller to fit the sheet keeping its shape.
fn shrink(iw: i32, ih: i32, sw: i32, shh: i32) -> (i32, i32) {
    if iw > sw || ih > shh {
        let ratio_img = iw as f32 / ih as f32;
        let ratio_sheet = sw as f32 / shh as f32;
        let r = if ratio_img < ratio_sheet { shh as f32 / ih as f32 } else { sw as f32 / iw as f32 };
        ((iw as f32 * r) as i32, (ih as f32 * r) as i32)
    } else {
        (iw, ih)
    }
}

fn font_boxes(ui: &mut egui::Ui, fonts: &[String], name: &mut String, size: &mut String, bold: &mut bool) {
    ui.horizontal(|ui| {
        ui.label("Font");
        let missing = !name.is_empty() && !fonts.iter().any(|f| f == name);
        let shown = if missing { format!("{name} (missing)") } else { name.clone() };
        egui::ComboBox::from_id_salt("sheets_font").selected_text(shown).width(200.0).height(300.0).show_ui(ui, |ui| {
            for f in fonts {
                ui.selectable_value(name, f.clone(), f);
            }
        });
    });
    ui.horizontal(|ui| {
        ui.label("Size");
        ui.add(egui::TextEdit::singleline(size).desired_width(50.0));
        ui.checkbox(bold, "Bold");
    });
}

fn growth_align(ui: &mut egui::Ui, growth: &mut Option<usize>, align: Option<&mut usize>) {
    ui.horizontal(|ui| {
        ui.label("Growth");
        let text = growth.map_or(String::new(), |i| edit::GROWTH[i].name().to_string());
        egui::ComboBox::from_id_salt("sheets_growth").selected_text(text).width(110.0).show_ui(ui, |ui| {
            for (i, g) in edit::GROWTH.iter().enumerate() {
                if ui.selectable_label(*growth == Some(i), g.name()).clicked() {
                    *growth = Some(i);
                }
            }
        });
        if let Some(a) = align {
            ui.label("Align");
            egui::ComboBox::from_id_salt("sheets_align").selected_text(sh::xml::ALIGN[*a]).width(80.0).show_ui(ui, |ui| {
                for (i, n) in sh::xml::ALIGN.iter().enumerate() {
                    ui.selectable_value(a, i, *n);
                }
            });
        }
    });
}

fn pos_boxes(ui: &mut egui::Ui, p: &mut edit::Pos) {
    egui::Grid::new(ui.next_auto_id()).num_columns(4).show(ui, |ui| {
        ui.label("X Pos");
        ui.add(egui::TextEdit::singleline(&mut p.x).desired_width(55.0));
        ui.label("Y Pos");
        ui.add(egui::TextEdit::singleline(&mut p.y).desired_width(55.0));
        ui.end_row();
        ui.label("Width");
        ui.add(egui::TextEdit::singleline(&mut p.w).desired_width(55.0));
        ui.label("Height");
        ui.add(egui::TextEdit::singleline(&mut p.h).desired_width(55.0));
        ui.end_row();
    });
}

fn color_box(ui: &mut egui::Ui, c: &mut i32) {
    ui.horizontal(|ui| {
        ui.label("Color");
        let mut col = color(*c);
        if ui.color_edit_button_srgba(&mut col).changed() {
            *c = argb(col);
        }
    });
}

/// The window closes after a save, and the list selects the saved sheet.
fn saved(st: &mut State, s: &mut Session) -> Result<(), String> {
    let num = st.editor.as_ref().map_or(0, |ew| ew.e.sheet.def.sheet_def_num);
    st.editor = None;
    refresh_list(st, s)?;
    if let Some(l) = &mut st.list {
        l.sel_custom = l.w.custom.iter().position(|d| d.sheet_def_num == num);
    }
    Ok(())
}

/// Save after the eClipboard question.
fn finish_save(st: &mut State, s: &mut Session, force: bool) -> Result<(), String> {
    let Some(ew) = &mut st.editor else { return Ok(()) };
    match s.sheet_editor_save_eclipboard(&mut ew.e, force) {
        Ok(()) => saved(st, s),
        Err(e) => {
            st.notice = Some(e.0);
            Ok(())
        }
    }
}
