//! Setup > Sheets: the Sheets window (internal and custom lists, type filter, New, Copy, Duplicate, Defaults, Tools
//! with Import and Export), the properties window and, in `editor`, the sheet definition editor with its field windows.
use super::shell::Main;
use super::Outcome;
use cd_core::setup_sheets::edit::Editor;
use cd_core::setup_sheets::{self as sh, DefaultsWindow, Props, PropsLists, SheetsWindow};
use cd_core::Session;
use cd_model::SheetTypeEnum;
use eframe::egui::{self, vec2, Button, Color32, RichText};

mod editor;
pub(super) use editor::EditorWin;

#[cfg(test)]
#[path = "setup_sheets/sheets_test.rs"]
pub(crate) mod sheets_test;

/// The Sheets window and its selections.
pub(super) struct ListWin {
    pub(super) w: SheetsWindow,
    /// Selected filter items (indexes into w.filter_types).
    pub(super) filter: Vec<usize>,
    /// Selected internal row (index into w.internal) or custom row (index into w.custom); one at a time.
    pub(super) sel_internal: Option<usize>,
    pub(super) sel_custom: Option<usize>,
}

impl ListWin {
    fn filter_types(&self) -> Vec<SheetTypeEnum> {
        self.filter.iter().filter_map(|i| self.w.filter_types.get(*i).copied()).collect()
    }
}

/// The properties window (New, or Edit from the editor).
pub(super) struct PropsWin {
    pub(super) p: Props,
    pub(super) lists: PropsLists,
    /// The sheet being created or edited.
    pub(super) def: cd_model::SheetDef,
    /// Opened from the editor's Edit button (else from New).
    pub(super) from_editor: bool,
}

/// Tools: Import and Export.
pub(super) struct ToolsWin {
    pub(super) export_sel: Option<usize>,
    pub(super) exporting: bool,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) list: Option<ListWin>,
    pub(super) props: Option<PropsWin>,
    pub(super) editor: Option<EditorWin>,
    pub(super) defaults: Option<DefaultsWindow>,
    pub(super) tools: Option<ToolsWin>,
    pub(super) notice: Option<String>,
    /// A path the next Import reads (tests), instead of asking.
    pub(super) import_path: Option<std::path::PathBuf>,
    /// A path the next Export writes (tests), instead of asking.
    pub(super) export_path: Option<std::path::PathBuf>,
    /// The Sheets window closed: the Sheets signal if it changed anything.
    closed: bool,
}

pub(super) fn btn(ui: &mut egui::Ui, text: &str, w: f32) -> bool {
    ui.add(Button::new(text).min_size(vec2(w, 26.0))).clicked()
}

fn btn_on(ui: &mut egui::Ui, on: bool, text: &str, w: f32) -> bool {
    ui.add_enabled(on, Button::new(text).min_size(vec2(w, 26.0))).clicked()
}

fn card<R>(ui: &mut egui::Ui, size: egui::Vec2, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .stroke(egui::Stroke::new(1.0, Color32::from_gray(200)))
        .corner_radius(6)
        .inner_margin(4)
        .show(ui, |ui| {
            ui.set_min_size(size);
            ui.set_max_size(size);
            f(ui)
        })
        .inner
}

impl Main {
    pub(super) fn setup_sheets_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            return;
        }
        if ui.button("Sheets").clicked() {
            ui.close();
            match self.session.sheets_window() {
                Ok(w) => self.setup_sheets.list = Some(ListWin { w, filter: vec![], sel_internal: None, sel_custom: None }),
                Err(e) => self.info = Some(e.0),
            }
        }
    }

    pub(super) fn setup_sheets_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.setup_sheets.closed {
            self.setup_sheets.closed = false;
            return self.after_change();
        }
        let st = &mut self.setup_sheets;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("sheets_notice")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(&m);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if btn(ui, "OK", 80.0) {
                        st.notice = None;
                    }
                });
            });
            return Ok(());
        }
        if st.props.is_some() {
            show_props(ctx, st, s)?;
            return Ok(());
        }
        if st.editor.is_some() {
            editor::show(ctx, st, s)?;
            return Ok(());
        }
        if st.defaults.is_some() {
            show_defaults(ctx, st, s)?;
            return Ok(());
        }
        if st.tools.is_some() {
            show_tools(ctx, st, s)?;
            return Ok(());
        }
        show_list(ctx, st, s)
    }
}

fn refill(l: &mut ListWin, s: &mut Session, select: Option<i64>) -> Outcome<()> {
    l.w.custom = s.sheets_custom().map_err(|e| e.0)?;
    l.sel_custom = select.and_then(|n| l.w.custom.iter().position(|d| d.sheet_def_num == n));
    if l.sel_custom.is_some() {
        l.sel_internal = None;
    }
    Ok(())
}

fn show_list(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let Some(l) = &mut st.list else { return Ok(()) };
    let mut open = true;
    let mut action: Option<&str> = None;
    let mut open_internal = None;
    let mut open_custom = None;
    let ctrl = ctx.input(|i| i.modifiers.command);
    let max = ctx.content_rect().size() - vec2(40.0, 60.0);
    egui::Window::new("Sheet Defs").id(egui::Id::unique("sheets_list")).open(&mut open).collapsible(false).resizable(false).max_size(max).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 30.0)).show(ctx, |ui| {
        let filter = l.filter_types();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Internal").strong());
                let rows = l.w.internal_rows(&filter);
                card(ui, vec2(430.0, 250.0), |ui| {
                    egui::ScrollArea::vertical().id_salt("sheets_internal").auto_shrink([false, false]).show(ui, |ui| {
                        for i in rows {
                            let d = &l.w.internal[i].def;
                            let r = ui.selectable_label(l.sel_internal == Some(i), format!("{}    ({})", d.description, d.sheet_type.name()));
                            if r.clicked() {
                                l.sel_internal = Some(i);
                                l.sel_custom = None;
                            }
                            if r.double_clicked() {
                                open_internal = Some(i);
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Copy an internal sheet to the custom list below.");
                    if btn_on(ui, l.w.can_edit, "Copy", 80.0) {
                        action = Some("copy");
                    }
                });
                ui.label(RichText::new("Custom").strong());
                let rows = l.w.custom_rows(&filter);
                card(ui, vec2(430.0, 250.0), |ui| {
                    ui.add_enabled_ui(l.w.can_edit, |ui| {
                        egui::ScrollArea::vertical().id_salt("sheets_custom").auto_shrink([false, false]).show(ui, |ui| {
                            for i in rows {
                                let d = &l.w.custom[i];
                                let mobile = if d.has_mobile_layout { "   [Mobile]" } else { "" };
                                let r = ui.selectable_label(l.sel_custom == Some(i), format!("{}    ({}){}", d.description, d.sheet_type.name(), mobile));
                                if r.clicked() {
                                    l.sel_custom = Some(i);
                                    l.sel_internal = None;
                                }
                                if r.double_clicked() {
                                    open_custom = Some(i);
                                }
                            }
                        });
                    });
                });
                ui.horizontal(|ui| {
                    if btn_on(ui, l.w.can_edit, "New", 80.0) {
                        action = Some("new");
                    }
                    if btn_on(ui, l.w.can_edit, "Duplicate", 90.0) {
                        action = Some("dup");
                    }
                    if btn(ui, "Defaults", 80.0) {
                        action = Some("defaults");
                    }
                    if btn(ui, "Tools", 80.0) {
                        action = Some("tools");
                    }
                });
            });
            ui.vertical(|ui| {
                ui.label(RichText::new("Filter").strong());
                card(ui, vec2(150.0, 540.0), |ui| {
                    egui::ScrollArea::vertical().id_salt("sheets_filter").auto_shrink([false, false]).show(ui, |ui| {
                        for (i, t) in l.w.filter_types.iter().enumerate() {
                            let on = l.filter.contains(&i);
                            if ui.selectable_label(on, t.name()).clicked() {
                                if ctrl {
                                    if on {
                                        l.filter.retain(|x| *x != i);
                                    } else {
                                        l.filter.push(i);
                                    }
                                } else if on && l.filter.len() == 1 {
                                    l.filter.clear();
                                } else {
                                    l.filter = vec![i];
                                }
                            }
                        }
                    });
                });
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::new(RichText::new("Close").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                action = Some("close");
            }
        });
    });
    if !open || action == Some("close") {
        let _ = s.sheets_window_close(&l.w);
        st.list = None;
        st.closed = true;
        return Ok(());
    }
    if let Some(i) = open_internal {
        let sheet = l.w.internal[i].clone();
        st.editor = Some(EditorWin::new(s, Editor::new(sheet, false, true))?);
        return Ok(());
    }
    if let Some(i) = open_custom {
        let num = l.w.custom[i].sheet_def_num;
        let Some(sheet) = s.sheet_load(num).map_err(|e| e.0)? else { return Ok(()) };
        l.w.changed = true;
        st.editor = Some(EditorWin::new(s, Editor::new(sheet, false, false))?);
        return Ok(());
    }
    match action {
        Some("copy") => match l.sel_internal {
            None => st.notice = Some("Please select an internal sheet from the list above first.".into()),
            Some(i) => {
                let a = s.sheets_copy_internal(&l.w, i).map_err(|e| e.0)?;
                st.notice = a.message;
                l.sel_internal = None;
                refill(l, s, Some(a.sheet_def_num))?;
            }
        },
        Some("dup") => match l.sel_custom {
            None => st.notice = Some("Please select a sheet from the list above first.".into()),
            Some(i) => {
                let n = s.sheets_duplicate(l.w.custom[i].sheet_def_num).map_err(|e| e.0)?;
                refill(l, s, Some(n))?;
            }
        },
        Some("new") => {
            let def = sh::new_sheet();
            let lists = s.sheet_props_lists().map_err(|e| e.0)?;
            st.props = Some(PropsWin { p: Props::open(&def, None, true, false), lists, def, from_editor: false });
        }
        Some("defaults") => st.defaults = Some(s.sheet_defaults().map_err(|e| e.0)?),
        Some("tools") => st.tools = Some(ToolsWin { export_sel: None, exporting: false }),
        _ => {}
    }
    Ok(())
}

/// The properties window. From New, OK opens the editor on the new sheet; from the editor, OK applies to it.
fn show_props(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let Some(pw) = &mut st.props else { return Ok(()) };
    let mut open = true;
    let mut ok = false;
    let mut reduce = false;
    let fonts = font_list();
    let can_auto = pw.lists.consider_auto_save;
    let start = sh::new_sheet();
    let mut eclip_msg = None;
    egui::Window::new("Sheet Def").id(egui::Id::unique("sheets_props")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 40.0)).max_width(460.0).show(ctx, |ui| {
        ui.set_max_width(450.0);
        let p = &mut pw.p;
        let row = |ui: &mut egui::Ui, label: &str| {
            ui.add_sized(vec2(90.0, 20.0), egui::Label::new(label));
        };
        ui.horizontal(|ui| {
            row(ui, "Description");
            ui.add_enabled(!p.read_only, egui::TextEdit::singleline(&mut p.description).desired_width(300.0));
        });
        ui.label("Sheet Type");
        ui.add_enabled_ui(p.is_initial, |ui| {
            card(ui, vec2(400.0, 150.0), |ui| {
                egui::ScrollArea::vertical().id_salt("sheets_types").max_width(392.0).auto_shrink([false, false]).show(ui, |ui| {
                    for t in sh::avail::TYPE_LIST {
                        if ui.selectable_label(p.sheet_type == Some(*t), sh::type_description(*t)).clicked() && p.is_initial {
                            p.pick_type(*t, &start, can_auto);
                        }
                    }
                });
            });
        });
        ui.horizontal(|ui| {
            row(ui, "Font");
            let missing = !p.font_name.is_empty() && !fonts.iter().any(|f| f.eq_ignore_ascii_case(&p.font_name));
            let shown = if missing { format!("{} (missing)", p.font_name) } else { p.font_name.clone() };
            ui.add_enabled_ui(!p.read_only, |ui| {
                egui::ComboBox::from_id_salt("sheets_props_font").selected_text(shown).width(300.0).height(300.0).show_ui(ui, |ui| {
                    for f in fonts.iter() {
                        ui.selectable_value(&mut p.font_name, f.clone(), f);
                    }
                });
            });
        });
        ui.horizontal(|ui| {
            row(ui, "Font Size");
            ui.add_enabled(!p.read_only, egui::TextEdit::singleline(&mut p.font_size).desired_width(60.0));
            if pw.from_editor && btn_on(ui, !p.read_only, "Reduce Font Size", 130.0) {
                reduce = true;
            }
        });
        ui.horizontal(|ui| {
            row(ui, "Width");
            ui.add_enabled(!p.read_only, egui::TextEdit::singleline(&mut p.width).desired_width(60.0));
            row(ui, "Height");
            ui.add_enabled(!p.read_only, egui::TextEdit::singleline(&mut p.height).desired_width(60.0));
        });
        ui.add_enabled(!p.read_only, egui::Checkbox::new(&mut p.landscape, "Landscape"));
        let mobile_on = !p.read_only && p.sheet_type.is_some_and(sh::is_mobile_allowed);
        let before = p.mobile;
        ui.add_enabled(mobile_on, egui::Checkbox::new(&mut p.mobile, "Use Mobile Layout"));
        if before && !p.mobile && pw.def.sheet_def_num > 0 && s.sheet_in_eclipboard(pw.def.sheet_def_num).unwrap_or(false) {
            eclip_msg = Some("This sheet is currently being used by eClipboard, which requires sheets to have a mobile layout. You must remove this form from eClipboard rules before you can remove the mobile layout for this sheet.");
            p.mobile = true;
        }
        ui.add_enabled(!p.read_only, egui::Checkbox::new(&mut p.bypass_lock, "Bypass Global Lock Date"));
        if can_auto {
            let on = !p.read_only && p.sheet_type.is_some_and(sh::can_auto_save);
            ui.add_enabled(on, egui::Checkbox::new(&mut p.auto_save, "Auto Save Check"));
            ui.add_enabled_ui(on, |ui| {
                ui.horizontal(|ui| {
                    row(ui, "Save To");
                    let name = pw.lists.image_cats.iter().find(|c| c.0 == p.auto_save_cat).map_or("None".to_string(), |c| c.1.clone());
                    egui::ComboBox::from_id_salt("sheets_props_cat").selected_text(name).width(200.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.auto_save_cat, 0, "None");
                        for (n, t) in &pw.lists.image_cats {
                            ui.selectable_value(&mut p.auto_save_cat, *n, t);
                        }
                    });
                });
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!pw.p.read_only, Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                ok = true;
            }
        });
    });
    if let Some(m) = eclip_msg {
        st.notice = Some(m.into());
        return Ok(());
    }
    if reduce {
        if let Err(m) = pw.p.reduce_font() {
            st.notice = Some(m);
        }
        return Ok(());
    }
    if !open {
        st.props = None;
        return Ok(());
    }
    if ok {
        let mut d = pw.def.clone();
        if let Err(m) = pw.p.save(&mut d, can_auto) {
            st.notice = Some(m);
            return Ok(());
        }
        let from_editor = pw.from_editor;
        let fields = pw.p.fields.clone();
        st.props = None;
        if from_editor {
            if let Some(e) = &mut st.editor {
                e.e.apply_properties(d, fields);
            }
        } else {
            let sheet = sh::Sheet { def: d, fields: vec![] };
            if let Some(l) = &mut st.list {
                l.w.changed = true;
            }
            st.editor = Some(EditorWin::new(s, Editor::new(sheet, true, false))?);
        }
    }
    Ok(())
}

fn show_defaults(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let Some(w) = &mut st.defaults else { return Ok(()) };
    let mut open = true;
    let mut save = false;
    egui::Window::new("Sheet Def Defaults").id(egui::Id::unique("sheets_defaults")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 40.0)).max_width(420.0).show(ctx, |ui| {
        ui.set_max_width(400.0);
        egui::Grid::new("sheets_defaults_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            for (k, c) in w.combos.iter_mut().chain(std::iter::once(&mut w.label)).enumerate() {
                ui.label(c.title);
                let text = c.sel.and_then(|i| c.items.get(i)).map_or(String::new(), |x| x.1.clone());
                egui::ComboBox::from_id_salt(("sheets_def", k)).selected_text(text).width(260.0).show_ui(ui, |ui| {
                    for (i, (_, t)) in c.items.iter().enumerate() {
                        if ui.selectable_label(c.sel == Some(i), t).clicked() {
                            c.sel = Some(i);
                        }
                    }
                });
                ui.end_row();
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                save = true;
            }
        });
    });
    if save {
        s.sheet_defaults_save(w).map_err(|e| e.0)?;
        st.defaults = None;
    } else if !open {
        st.defaults = None;
    }
    Ok(())
}

fn show_tools(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let Some(t) = &mut st.tools else { return Ok(()) };
    let mut open = true;
    let mut action = None;
    let customs: Vec<(i64, String, String)> = match &st.list {
        Some(l) => l.w.custom.iter().map(|d| (d.sheet_def_num, d.description.clone(), d.sheet_type.name().to_string())).collect(),
        None => vec![],
    };
    egui::Window::new(if t.exporting { "Export Custom Sheet" } else { "Sheet Tools" }).id(egui::Id::unique("sheets_tools")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 40.0)).max_width(360.0).show(ctx, |ui| {
        ui.set_max_width(340.0);
        if !t.exporting {
            ui.horizontal(|ui| {
                if btn(ui, "Import", 90.0) {
                    action = Some("import");
                }
                if btn(ui, "Export", 90.0) {
                    t.exporting = true;
                }
            });
            return;
        }
        card(ui, vec2(330.0, 300.0), |ui| {
            egui::ScrollArea::vertical().id_salt("sheets_export").auto_shrink([false, false]).show(ui, |ui| {
                for (i, (_, d, ty)) in customs.iter().enumerate() {
                    if ui.selectable_label(t.export_sel == Some(i), format!("{d}    ({ty})")).clicked() {
                        t.export_sel = Some(i);
                    }
                }
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::new(RichText::new("Export").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                action = Some("export");
            }
        });
    });
    if !open {
        st.tools = None;
        return Ok(());
    }
    match action {
        Some("import") => {
            let path = match st.import_path.take() {
                Some(p) => Some(p),
                None => {
                    let dir = s.db.pref("ExportPath").ok().flatten().unwrap_or_default();
                    let mut d = rfd::FileDialog::new();
                    if std::path::Path::new(&dir).is_dir() {
                        d = d.set_directory(&dir);
                    }
                    d.pick_file()
                }
            };
            let Some(path) = path else { return Ok(()) };
            let Ok(bytes) = std::fs::read(&path) else {
                st.notice = Some("File not found".into());
                return Ok(());
            };
            let text = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string();
            match s.sheet_import(&text) {
                Ok(a) => {
                    st.notice = a.message;
                    if let Some(l) = &mut st.list {
                        refill(l, s, Some(a.sheet_def_num))?;
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        Some("export") => {
            let Some(i) = t.export_sel else {
                st.notice = Some("Please select a sheet from the list first.".into());
                return Ok(());
            };
            let (text, images) = s.sheet_export(customs[i].0).map_err(|e| e.0)?;
            let path = match st.export_path.take() {
                Some(p) => Some(p),
                None => {
                    let dir = s.db.pref("ExportPath").ok().flatten().unwrap_or_default();
                    let mut d = rfd::FileDialog::new().set_file_name("SheetDefCustom.xml");
                    if std::path::Path::new(&dir).is_dir() {
                        d = d.set_directory(&dir);
                    }
                    d.save_file()
                }
            };
            let Some(path) = path else { return Ok(()) };
            if let Err(e) = std::fs::write(&path, text) {
                st.notice = Some(e.to_string());
                return Ok(());
            }
            let mut m = String::new();
            if !images.is_empty() {
                m.push_str("The following images will need to be manually imported with the same file name when importing this sheet to a new environment.\r\n\r\n");
                for i in images {
                    m.push_str(&i);
                    m.push_str("\r\n");
                }
                m.push_str("\r\n");
            }
            m.push_str("Exported");
            st.notice = Some(m);
        }
        _ => {}
    }
    Ok(())
}

/// The installed fonts, read once.
pub(super) fn font_list() -> &'static Vec<String> {
    static F: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    F.get_or_init(sh::fonts::installed)
}
