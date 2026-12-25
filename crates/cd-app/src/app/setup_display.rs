//! Setup > Display Fields (the category list, the fields window, the field window) and Setup > Required Fields (with
//! the condition window).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_display::required::{CondEdit, RequiredWindow};
use cd_core::setup_display::FieldsWindow;
use cd_core::Session;
use cd_model::DisplayFieldCategory;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

#[cfg(test)]
#[path = "setup_display/display_test.rs"]
mod display_test;

/// The category list.
pub(super) struct CatsWin {
    pub(super) cats: Vec<(DisplayFieldCategory, String)>,
    pub(super) sel: usize,
}

/// The fields window and its selections.
pub(super) struct FieldsWin {
    pub(super) w: FieldsWindow,
    pub(super) sel: Vec<usize>,
    pub(super) avail_sel: Vec<usize>,
}

/// The field window: the grid row and its boxes.
pub(super) struct FieldEdit {
    pub(super) row: usize,
    pub(super) internal: String,
    pub(super) description: String,
    pub(super) over: String,
    pub(super) width: String,
    pub(super) pat_field: bool,
}

/// The required fields window and its selections.
pub(super) struct ReqWin {
    pub(super) w: RequiredWindow,
    pub(super) sel: Vec<usize>,
    pub(super) avail_sel: Vec<usize>,
    pub(super) cond_sel: Vec<usize>,
}

#[derive(Default)]
pub(super) struct State {
    /// The ortho chart category was chosen: its own setup window opens (ortho_chart.rs).
    pub(super) open_ortho: bool,
    pub(super) cats: Option<CatsWin>,
    pub(super) fields: Option<FieldsWin>,
    pub(super) field_edit: Option<FieldEdit>,
    pub(super) required: Option<ReqWin>,
    pub(super) cond: Option<CondEdit>,
    /// Removing required fields that have conditions asks first.
    ask_remove: bool,
    pub(super) notice: Option<String>,
    /// The display fields windows closed: the log entry is written and the module refreshed.
    pub(super) closed: bool,
}

fn multi_click(sel: &mut Vec<usize>, i: usize, ctrl: bool) {
    if ctrl {
        if let Some(p) = sel.iter().position(|x| *x == i) {
            sel.remove(p);
        } else {
            sel.push(i);
            sel.sort_unstable();
        }
    } else {
        *sel = vec![i];
    }
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, is_sel: impl Fn(usize) -> bool) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid_with(&mut child, id, g, is_sel)
}

/// A list box with Ctrl-click multi-selection; gives a double-clicked row.
fn list_box(ui: &mut egui::Ui, id: &str, items: &[String], sel: &mut Vec<usize>, size: egui::Vec2, multi: bool) -> Option<usize> {
    let mut dbl = None;
    let ctrl = ui.input(|i| i.modifiers.command);
    egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(200))).corner_radius(6).inner_margin(4).show(ui, |ui| {
        ui.set_min_size(size);
        ui.set_max_size(size);
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            for (i, t) in items.iter().enumerate() {
                let r = ui.selectable_label(sel.contains(&i), t);
                if r.clicked() {
                    multi_click(sel, i, ctrl && multi);
                }
                if r.double_clicked() {
                    dbl = Some(i);
                }
            }
        });
    });
    dbl
}

fn btn(ui: &mut egui::Ui, text: &str, w: f32) -> bool {
    ui.add(Button::new(text).min_size(vec2(w, 26.0))).clicked()
}

impl Main {
    pub(super) fn setup_display_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            return;
        }
        let st = &mut self.setup_display;
        let s = &mut self.session;
        if ui.button("Display Fields").clicked() {
            ui.close();
            match s.display_fields_start().and_then(|_| s.display_field_categories()) {
                Ok(cats) => st.cats = Some(CatsWin { cats, sel: 0 }),
                Err(e) => self.info = Some(e.0),
            }
        }
        if ui.button("Required Fields").clicked() {
            ui.close();
            match s.required_fields_open() {
                Ok(w) => st.required = Some(ReqWin { w, sel: vec![], avail_sel: vec![], cond_sel: vec![] }),
                Err(e) => self.info = Some(e.0),
            }
        }
    }

    pub(super) fn setup_display_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.setup_display.closed {
            self.setup_display.closed = false;
            self.session.display_fields_close().map_err(|e| e.0)?;
            return self.after_change();
        }
        let st = &mut self.setup_display;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("dfs_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if st.ask_remove {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("dfs_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label("Do you want to delete the selected required fields and any conditions from the list?");
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                st.ask_remove = false;
                if yes {
                    if let Some(r) = &mut st.required {
                        let sel = std::mem::take(&mut r.sel);
                        s.required_fields_remove(&mut r.w, &sel).map_err(|e| e.0)?;
                        r.cond_sel.clear();
                    }
                }
            }
            return Ok(());
        }
        show_cats(ctx, st, s);
        show_fields(ctx, st, s)?;
        show_field_edit(ctx, st);
        show_required(ctx, st, s)?;
        show_cond(ctx, st, s)?;
        Ok(())
    }
}

fn show_cats(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if st.fields.is_some() {
        return;
    }
    let Some(c) = &mut st.cats else { return };
    let mut open = true;
    let mut chosen = false;
    egui::Window::new("Setup Display Fields").id(egui::Id::unique("dfs_cats")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.label("Select a category");
        egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(200))).corner_radius(6).inner_margin(4).show(ui, |ui| {
            ui.set_width(240.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (i, (_, t)) in c.cats.iter().enumerate() {
                    let r = ui.selectable_label(c.sel == i, t);
                    if r.clicked() {
                        c.sel = i;
                    }
                    if r.double_clicked() {
                        c.sel = i;
                        chosen = true;
                    }
                }
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                chosen = true;
            }
        });
    });
    if chosen {
        let cat = c.cats[c.sel].0;
        st.cats = None;
        if cat == DisplayFieldCategory::OrthoChart {
            // The log entry and refresh come when the ortho chart's own window closes.
            st.open_ortho = true;
            return;
        }
        match s.display_fields_open(cat) {
            Ok(w) => st.fields = Some(FieldsWin { w, sel: vec![], avail_sel: vec![] }),
            Err(e) => {
                st.notice = Some(e.0);
                st.closed = true;
            }
        }
        return;
    }
    if !open {
        st.cats = None;
        st.closed = true;
    }
}

fn show_fields(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    if st.field_edit.is_some() {
        // The field window is modal over this one; draw it underneath without input.
    }
    let Some(f) = &mut st.fields else { return Ok(()) };
    let mut open = true;
    let mut action: Option<&str> = None;
    let mut edit_row = None;
    let ctrl = ctx.input(|i| i.modifiers.command);
    let enabled = st.field_edit.is_none();
    egui::Window::new("Setup Display Fields").id(egui::Id::unique("dfs_fields")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            ui.label(RichText::new(f.w.label()).strong().size(15.0));
            ui.horizontal(|ui| {
                if btn(ui, "Set to Default", 100.0) {
                    action = Some("default");
                }
                ui.label("Sets entire list to the default.");
            });
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    let mut g = Grid::new("Fields Showing", &[("FieldName", 110.0), ("New Descript", 110.0), ("Width", 60.0)]);
                    for r in f.w.rows() {
                        g.add(cells(r));
                    }
                    let sel = f.sel.clone();
                    let resp = grid_box(ui, "dfs_grid", &g, vec2(300.0, 420.0), |i| sel.contains(&i));
                    if let Some(i) = resp.clicked {
                        multi_click(&mut f.sel, i, ctrl);
                    }
                    if let Some(i) = resp.double_clicked {
                        edit_row = Some(i);
                    }
                    ui.horizontal(|ui| {
                        if btn(ui, "Up", 82.0) {
                            action = Some("up");
                        }
                        if btn(ui, "Down", 82.0) {
                            action = Some("down");
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.add_space(170.0);
                    if btn(ui, "<", 35.0) {
                        action = Some("left");
                    }
                    ui.add_space(14.0);
                    if btn(ui, ">", 35.0) {
                        action = Some("right");
                    }
                });
                ui.vertical(|ui| {
                    ui.label("Available Fields");
                    let texts = f.w.available_texts();
                    list_box(ui, "dfs_avail", &texts, &mut f.avail_sel, vec2(170.0, 412.0), true);
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                    action = Some("save");
                }
            });
        });
    });
    let r: cd_core::Result<()> = match action {
        Some("default") => {
            f.w.set_default();
            f.sel.clear();
            Ok(())
        }
        Some("left") => f.w.add(&f.avail_sel).map(|_| {
            f.avail_sel.clear();
            f.sel.clear();
        }),
        Some("right") => f.w.remove(&f.sel).map(|_| f.sel.clear()),
        Some("up") => f.w.up(&f.sel).map(|n| f.sel = n),
        Some("down") => f.w.down(&f.sel).map(|n| f.sel = n),
        Some("save") => match s.display_fields_save(&mut f.w) {
            Ok(()) => {
                st.fields = None;
                st.closed = true;
                return Ok(());
            }
            Err(e) => Err(e),
        },
        _ => Ok(()),
    };
    if let Err(e) = r {
        st.notice = Some(e.0);
    }
    if let Some(row) = edit_row {
        if let Some(d) = f.w.showing.get(row) {
            st.field_edit = Some(FieldEdit {
                row,
                internal: d.internal_name.clone(),
                description: d.description.clone(),
                over: d.description_override.clone(),
                width: d.column_width.to_string(),
                pat_field: f.w.is_pat_field(row),
            });
        }
    }
    if !open {
        st.fields = None;
        st.field_edit = None;
        st.closed = true;
    }
    Ok(())
}

fn show_field_edit(ctx: &egui::Context, st: &mut State) {
    let Some(e) = &mut st.field_edit else { return };
    let mut open = true;
    let mut save = false;
    egui::Window::new("Edit Display Field").id(egui::Id::unique("dfs_edit")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        egui::Grid::new("dfs_edit_g").num_columns(3).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
            if !e.pat_field {
                ui.label("Internal Name");
                ui.add_enabled(false, TextEdit::singleline(&mut e.internal).desired_width(340.0));
                ui.end_row();
            }
            ui.label("Description");
            ui.add_enabled(!e.pat_field, TextEdit::singleline(&mut e.description).desired_width(340.0));
            if !e.pat_field {
                ui.label("(optional)");
            }
            ui.end_row();
            if e.pat_field {
                ui.label("Description Override");
                ui.add(TextEdit::singleline(&mut e.over).desired_width(340.0));
                ui.label("(optional)");
                ui.end_row();
            }
            // FillWidth: the heading's width in a bold 8.5 point font, plus 5.
            let text = if !e.over.is_empty() { e.over.clone() } else if !e.description.is_empty() { e.description.clone() } else { e.internal.clone() };
            let font = egui::FontId::proportional(11.5);
            let min = ui.painter().layout_no_wrap(text, font, egui::Color32::BLACK).size().x as i32 + 5;
            ui.label("Minimum Width");
            let mut m = min.to_string();
            ui.add_enabled(false, TextEdit::singleline(&mut m).desired_width(70.0));
            ui.label("(based on text above)");
            ui.end_row();
            ui.label("Column Width");
            ui.add(TextEdit::singleline(&mut e.width).desired_width(70.0));
            ui.end_row();
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                save = true;
            }
        });
    });
    if save {
        let (row, d, o, w) = (e.row, e.description.clone(), e.over.clone(), e.width.clone());
        if let Some(f) = &mut st.fields {
            match f.w.edit(row, &d, &o, &w) {
                Ok(()) => {
                    st.field_edit = None;
                    f.sel.clear();
                }
                Err(err) => st.notice = Some(err.0),
            }
        }
        return;
    }
    if !open {
        st.field_edit = None;
    }
}

fn show_required(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let Some(r) = &mut st.required else { return Ok(()) };
    let mut open = true;
    let ctrl = ctx.input(|i| i.modifiers.command);
    let enabled = st.cond.is_none();
    let mut action: Option<&str> = None;
    let mut cond_dbl = None;
    egui::Window::new("Required Fields").id(egui::Id::unique("dfs_req")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label("Field Type");
                    let mut t = r.w.field_type;
                    egui::ComboBox::from_id_salt("dfs_type").width(120.0).selected_text(["PatientInfo", "InsPayEdit"][t]).show_ui(ui, |ui| {
                        ui.selectable_value(&mut t, 0, "PatientInfo");
                        ui.selectable_value(&mut t, 1, "InsPayEdit");
                    });
                    if t != r.w.field_type {
                        Session::required_fields_type(&mut r.w, t);
                        r.avail_sel.clear();
                    }
                    ui.add_space(6.0);
                    ui.label("Available Fields");
                    let items = r.w.available.clone();
                    list_box(ui, "dfs_ravail", &items, &mut r.avail_sel, vec2(160.0, 470.0), true);
                });
                ui.vertical(|ui| {
                    ui.add_space(170.0);
                    if btn(ui, ">", 35.0) {
                        action = Some("right");
                    }
                    ui.add_space(14.0);
                    if btn(ui, "<", 35.0) {
                        action = Some("left");
                    }
                });
                ui.vertical(|ui| {
                    let mut g = Grid::new("Required Fields", &[("Field Name", 150.0), ("Conditions", 80.0)]);
                    for row in r.w.rows() {
                        g.add(cells(row));
                    }
                    let sel = r.sel.clone();
                    let resp = grid_box(ui, "dfs_rgrid", &g, vec2(240.0, 480.0), |i| sel.contains(&i));
                    if let Some(i) = resp.clicked {
                        multi_click(&mut r.sel, i, ctrl);
                        r.w.select(&r.sel);
                        r.cond_sel.clear();
                    }
                    ui.label(&r.w.explanation);
                    if r.w.medicaid_visible {
                        ui.checkbox(&mut r.w.medicaid_length, "Validate the number of digits in MedicaidID to be correct for that state");
                    }
                });
                ui.vertical(|ui| {
                    ui.label("Limit Requirement to only apply if:");
                    let mut g = Grid::new("Conditions", &[("Type", 120.0), ("Operator", 80.0), ("Value", 150.0)]);
                    for row in r.w.condition_rows() {
                        g.add(cells(row.cells.iter().map(|c| c.replace("\r\n", "\n"))));
                    }
                    let sel = r.cond_sel.clone();
                    let resp = grid_box(ui, "dfs_cgrid", &g, vec2(400.0, 240.0), |i| sel.contains(&i));
                    if let Some(i) = resp.clicked {
                        multi_click(&mut r.cond_sel, i, ctrl);
                    }
                    if let Some(i) = resp.double_clicked {
                        cond_dbl = Some(i);
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(230.0);
                        if btn(ui, "Add", 75.0) {
                            action = Some("add");
                        }
                        if btn(ui, "Delete", 83.0) {
                            action = Some("delete");
                        }
                    });
                });
            });
        });
    });
    let res: cd_core::Result<()> = match action {
        Some("right") => {
            let sel = std::mem::take(&mut r.avail_sel);
            r.sel.clear();
            r.cond_sel.clear();
            s.required_fields_add(&mut r.w, &sel)
        }
        Some("left") => {
            if r.sel.is_empty() {
                Ok(())
            } else if Session::required_fields_remove_asks(&r.w, &r.sel) {
                st.ask_remove = true;
                Ok(())
            } else {
                let sel = std::mem::take(&mut r.sel);
                r.cond_sel.clear();
                s.required_fields_remove(&mut r.w, &sel)
            }
        }
        Some("add") => {
            if r.sel.len() != 1 {
                Err(cd_core::Error("Please select one required field first.".into()))
            } else {
                s.required_condition_open(&r.w, None).map(|e| st.cond = Some(e))
            }
        }
        Some("delete") => {
            let rows = std::mem::take(&mut r.cond_sel);
            s.required_conditions_delete(&mut r.w, &rows)
        }
        _ => Ok(()),
    };
    if let Err(e) = res {
        st.notice = Some(e.0);
    }
    if let Some(i) = cond_dbl {
        match s.required_condition_open(&r.w, Some(i)) {
            Ok(e) => st.cond = Some(e),
            Err(e) => st.notice = Some(e.0),
        }
    }
    if !open {
        s.required_fields_close(&r.w).map_err(|e| e.0)?;
        st.required = None;
        st.cond = None;
    }
    Ok(())
}

fn show_cond(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let Some(e) = &mut st.cond else { return Ok(()) };
    let mut open = true;
    let mut action: Option<&str> = None;
    let ctrl = ctx.input(|i| i.modifiers.command);
    // >= and <= stand for 24.3's single-character signs, which the default font lacks.
    const OPS: [&str; 4] = [">", "<", ">=", "<="];
    egui::Window::new("Edit Required Field Condition").id(egui::Id::unique("dfs_cond")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label("Condition Type");
                let mut chosen = None;
                egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(200))).corner_radius(6).inner_margin(4).show(ui, |ui| {
                    ui.set_min_size(vec2(120.0, 200.0));
                    egui::ScrollArea::vertical().id_salt("dfs_ctypes").max_height(200.0).show(ui, |ui| {
                        for (i, t) in e.types.iter().enumerate() {
                            if ui.selectable_label(e.type_sel == Some(i), &t.1).clicked() && e.type_sel != Some(i) {
                                chosen = Some(i);
                            }
                        }
                    });
                });
                if let Some(i) = chosen {
                    e.choose_type(i);
                }
            });
            ui.vertical(|ui| {
                ui.label("Operator");
                if e.type_sel.is_some() {
                    let cont = e.is_continuous();
                    if cont {
                        let mut o = e.op1;
                        egui::ComboBox::from_id_salt("dfs_op1").width(52.0).selected_text(o.map_or("", |i| OPS[i])).show_ui(ui, |ui| {
                            for (i, t) in OPS.iter().enumerate() {
                                ui.selectable_value(&mut o, Some(i), *t);
                            }
                        });
                        e.op1 = o;
                    }
                    for (i, t) in e.relationship_items().iter().enumerate() {
                        if ui.selectable_label(e.relationship == Some(i), *t).clicked() {
                            e.relationship = Some(i);
                        }
                    }
                    if cont {
                        let mut o = e.op2;
                        egui::ComboBox::from_id_salt("dfs_op2").width(52.0).selected_text(o.map_or("", |i| OPS[i])).show_ui(ui, |ui| {
                            for (i, t) in OPS.iter().enumerate() {
                                ui.selectable_value(&mut o, Some(i), *t);
                            }
                        });
                        e.op2 = o;
                    }
                }
            });
            ui.vertical(|ui| {
                ui.label("Condition Value");
                if e.type_sel.is_some() && e.is_continuous() {
                    ui.add(TextEdit::singleline(&mut e.text1).desired_width(160.0));
                    ui.add(TextEdit::singleline(&mut e.text2).desired_width(160.0));
                    if e.shows_date_format() {
                        ui.label("Format mm/dd/yyyy");
                    }
                } else if e.type_sel.is_some() {
                    egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(200))).corner_radius(6).inner_margin(4).show(ui, |ui| {
                        ui.set_min_size(vec2(200.0, 200.0));
                        egui::ScrollArea::vertical().id_salt("dfs_cvals").max_height(200.0).show(ui, |ui| {
                            for (i, t) in e.values.iter().enumerate() {
                                if ui.selectable_label(e.value_sel.contains(&i), t).clicked() {
                                    multi_click(&mut e.value_sel, i, ctrl);
                                }
                            }
                        });
                    });
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if btn(ui, "Delete", 83.0) {
                action = Some("delete");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 26.0))).clicked() {
                    action = Some("save");
                }
            });
        });
    });
    let done = match action {
        Some("save") => match s.required_condition_save(e) {
            Ok(()) => Some(true),
            Err(err) => {
                st.notice = Some(err.0);
                None
            }
        },
        Some("delete") => Some(s.required_condition_delete(e).map_err(|x| x.0)?),
        _ => None,
    };
    if let Some(ok) = done {
        st.cond = None;
        if ok {
            if let Some(r) = &mut st.required {
                s.required_fields_refresh(&mut r.w).map_err(|x| x.0)?;
                let sel = r.sel.clone();
                r.w.select(&sel);
                r.cond_sel.clear();
            }
        }
        return Ok(());
    }
    if !open {
        st.cond = None;
    }
    Ok(())
}
