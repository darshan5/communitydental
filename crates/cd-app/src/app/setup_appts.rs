//! Setup > Appointments: Operatories, Appointment Types and Recall Types. `setup_appts_menu` adds the submenu to the
//! Setup menu; `setup_appts_show` draws the open windows.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_appts::appt_types::{ApptTypeEdit, ApptTypesSetup};
use cd_core::setup_appts::recall_types::{RecallTypeEdit, RecallTypesSetup, SPECIALS};
use cd_core::setup_appts::{OpEdit, OpsSetup};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    DeleteType,
    Recolor,
    DeleteRecalls,
    ResetIntervals,
    SyncRecalls,
}

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {
    pub(super) ops: Option<OpsSetup>,
    pub(super) op_sel: Option<usize>,
    pub(super) op_edit: Option<OpEdit>,
    op_provs: Vec<(i64, String)>,
    pub(super) types: Option<ApptTypesSetup>,
    pub(super) type_sel: Option<usize>,
    pub(super) type_edit: Option<ApptTypeEdit>,
    type_code: String,
    type_req: String,
    pub(super) recalls: Option<RecallTypesSetup>,
    pub(super) recall_edit: Option<RecallTypeEdit>,
    recall_code: String,
    recall_proc: String,
    trig_sel: Option<usize>,
    proc_sel: Option<usize>,
    ask: Option<Ask>,
    pub(super) notice: Option<String>,
}

fn argb(c: i32) -> Color32 {
    let u = c as u32;
    Color32::from_rgb((u >> 16) as u8, (u >> 8) as u8, u as u8)
}

fn ok_cancel(ui: &mut egui::Ui, ok: &str) -> (bool, bool) {
    let (mut a, mut b) = (false, false);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            b = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
            a = ui.add(Button::new(RichText::new(ok).strong()).min_size(vec2(90.0, 26.0))).clicked();
        });
    });
    (a, b)
}

impl Main {
    pub(super) fn setup_appts_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            return;
        }
        ui.menu_button("Appointments", |ui| {
            let st = &mut self.setup_appts;
            let s = &mut self.session;
            if ui.button("Operatories").clicked() {
                match s.ops_setup_open() {
                    Ok(v) => st.ops = Some(v),
                    Err(e) => st.notice = Some(e.0),
                }
                ui.close();
            }
            if ui.button("Appointment Types").clicked() {
                match s.appt_types_open() {
                    Ok(v) => st.types = Some(v),
                    Err(e) => st.notice = Some(e.0),
                }
                ui.close();
            }
            if ui.button("Recall Types").clicked() {
                match s.recall_types_open() {
                    Ok(v) => st.recalls = Some(v),
                    Err(e) => st.notice = Some(e.0),
                }
                ui.close();
            }
        });
    }

    pub(super) fn setup_appts_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.setup_appts;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("sa_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let text = match a {
                Ask::DeleteType => "Delete Appointment Type?",
                Ask::Recolor => "Would you like to update all future appointments of this type to the new color?",
                Ask::DeleteRecalls => "Are you absolutely sure you want to delete all recalls of this type?",
                Ask::ResetIntervals => "Default interval has been changed.  Please note that this change will not affect patients with intervals that were set manually.\nReset all other current patient intervals of this type?",
                Ask::SyncRecalls => "Recalls for all patients should be synchronized.  Synchronize now?",
            };
            let yes_no = matches!(a, Ask::Recolor | Ask::ResetIntervals | Ask::SyncRecalls);
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("sa_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text);
                ui.horizontal(|ui| {
                    if ui.button(if yes_no { "Yes" } else { "OK" }).clicked() {
                        ans = Some(true);
                    }
                    if ui.button(if yes_no { "No" } else { "Cancel" }).clicked() {
                        ans = Some(false);
                    }
                });
            });
            let Some(yes) = ans else { return Ok(()) };
            st.ask = None;
            match a {
                Ask::DeleteType => {
                    if yes {
                        if let (Some(v), Some(e)) = (&mut st.types, st.type_edit.take()) {
                            Session::appt_type_remove(v, &e);
                        }
                    }
                }
                Ask::Recolor => {
                    if let (Some(v), Some(mut e)) = (&mut st.types, st.type_edit.take()) {
                        if let Err(err) = s.appt_type_save(v, &mut e, yes) {
                            st.notice = Some(err.0);
                            st.type_edit = Some(e);
                        }
                    }
                }
                Ask::DeleteRecalls => {
                    if yes {
                        if let Some(e) = &mut st.recall_edit {
                            match s.recall_type_delete_recalls(e) {
                                Ok(()) => st.notice = Some("Done.".into()),
                                Err(err) => st.notice = Some(err.0),
                            }
                        }
                    }
                }
                Ask::ResetIntervals => {
                    if let Some(e) = st.recall_edit.take() {
                        if yes {
                            if let Err(err) = s.recall_type_reset_intervals(&e) {
                                st.notice = Some(err.0);
                            }
                        }
                        if let Err(err) = s.recall_type_save_blockouts(&e) {
                            st.notice = Some(err.0);
                        }
                        if let Some(v) = &mut st.recalls {
                            let _ = s.recall_types_fill(v);
                            v.changed = true;
                        }
                    }
                }
                Ask::SyncRecalls => {
                    st.recalls = None;
                    if yes {
                        st.notice = Some("Synchronizing the recalls of every patient is not built yet in this program.  Each patient's recalls are synchronized when their recall window opens.".into());
                    }
                }
            }
            return Ok(());
        }
        show_ops(ctx, st, s);
        show_types(ctx, st, s);
        show_recalls(ctx, st, s);
        Ok(())
    }
}

fn show_ops(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = &mut st.op_edit {
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        egui::Window::new("Edit Operatory").id(egui::Id::unique("sa_op_edit")).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("sa_op_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let o = &mut e.row.op;
                ui.label("Op Name");
                ui.add(TextEdit::singleline(&mut o.op_name).desired_width(220.0));
                ui.end_row();
                ui.label("Abbrev (max 5 char)");
                ui.add(TextEdit::singleline(&mut o.abbrev).desired_width(80.0).char_limit(5));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut o.is_hidden, "Is Hidden");
                ui.end_row();
                for (label, val) in [("Provider", &mut o.prov_dentist), ("Hygienist", &mut o.prov_hygienist)] {
                    ui.label(label);
                    let name = st.op_provs.iter().find(|p| p.0 == *val).map(|p| p.1.clone()).unwrap_or_default();
                    ComboBox::from_id_salt(label).selected_text(name).show_ui(ui, |ui| {
                        for (n, a) in &st.op_provs {
                            ui.selectable_value(val, *n, a);
                        }
                    });
                    ui.end_row();
                }
                ui.label("");
                ui.checkbox(&mut o.is_hygiene, "Is Hygiene Operatory");
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut o.set_prospective, "Set patients to prospective");
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut o.is_web_sched, "Is Web Sched");
                ui.end_row();
                ui.label("Operatory Type");
                let tname = e.types.iter().find(|d| d.def_num == o.operatory_type).map(|d| d.item_name.clone()).unwrap_or_else(|| "None".into());
                ComboBox::from_id_salt("sa_optype").selected_text(tname).show_ui(ui, |ui| {
                    ui.selectable_value(&mut o.operatory_type, 0, "None");
                    for d in &e.types {
                        ui.selectable_value(&mut o.operatory_type, d.def_num, &d.item_name);
                    }
                });
                ui.end_row();
                let ws = "Picking Web Sched appointment types needs Web Sched, which is not built yet in this program.";
                ui.label("Web Sched New Pat Appt Types");
                ui.horizontal(|ui| {
                    ui.label(&e.wsnpa_names);
                    ui.add_enabled(false, Button::new("...")).on_disabled_hover_text(ws);
                });
                ui.end_row();
                ui.label("Web Sched Existing Pat Appt Types");
                ui.horizontal(|ui| {
                    ui.label(&e.wsep_names);
                    ui.add_enabled(false, Button::new("...")).on_disabled_hover_text(ws);
                });
                ui.end_row();
            });
            ui.add_enabled(false, Button::new("Update Provs on Future Appts")).on_disabled_hover_text("Opened from the appointment book's operatory header in 24.3; not built yet in this program.");
            ui.separator();
            (save, cancel) = ok_cancel(ui, "Save");
        });
        if save {
            if let Some(v) = &mut st.ops {
                match s.op_edit_save(v, e) {
                    Ok(()) => st.op_edit = None,
                    Err(err) => st.notice = Some(err.0),
                }
            }
        } else if !open || cancel {
            st.op_edit = None;
        }
        return;
    }
    let Some(v) = &mut st.ops else { return };
    let mut open = true;
    let (mut add, mut up, mut down, mut close) = (false, false, false, false);
    let mut dbl = None;
    let rows = v.rows();
    egui::Window::new("Operatories").id(egui::Id::unique("sa_ops")).default_size([860.0, 480.0]).max_size([1100.0, 640.0]).open(&mut open).show(ctx, |ui| {
        let mut g = Grid::new("", &[("Op Name", 265.0), ("Abbrev", 70.0), ("IsHidden", 64.0), ("Provider", 70.0), ("Hygienist", 70.0), ("IsHygiene", 64.0), ("IsWebSched", 74.0), ("IsNewPat", 75.0), ("IsExistPat", 75.0)]);
        for r in &rows {
            g.add(cells(r.clone()));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 130.0, ui.available_height()), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "sa_ops_rows", &g, st.op_sel);
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
        } else if let Some(i) = r.clicked {
            st.op_sel = Some(i);
        }
        ui.vertical(|ui| {
            add = ui.add(Button::new("Add").min_size(vec2(110.0, 26.0))).clicked();
            ui.add_enabled(false, Button::new("Combine").min_size(vec2(110.0, 26.0))).on_disabled_hover_text("Combining operatories (moving their appointments) is not built yet in this program.");
            up = ui.add(Button::new("Up").min_size(vec2(110.0, 26.0))).clicked();
            down = ui.add(Button::new("Down").min_size(vec2(110.0, 26.0))).clicked();
            ui.add_space(12.0);
            close = ui.add(Button::new("Close").min_size(vec2(110.0, 26.0))).clicked();
        });
    });
    if up || down {
        match st.op_sel {
            None => st.notice = Some("You must first select a row.".into()),
            Some(i) => match v.move_row(i, up) {
                Ok(n) => st.op_sel = n,
                Err(e) => st.notice = Some(e.0),
            },
        }
    }
    if add || dbl.is_some() {
        st.op_provs = s.op_edit_provs().unwrap_or_default();
        match s.op_edit_open(v, dbl, if add { st.op_sel } else { None }) {
            Ok(e) => st.op_edit = Some(e),
            Err(e) => st.notice = Some(e.0),
        }
    }
    if !open || close {
        if let Err(e) = s.ops_setup_close(v) {
            st.notice = Some(e.0);
        }
        st.ops = None;
    }
}

fn show_types(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = &mut st.type_edit {
        let mut open = true;
        let (mut save, mut cancel, mut delete, mut add_code, mut add_req) = (false, false, false, false, false);
        egui::Window::new("Edit Appointment Type").id(egui::Id::unique("sa_type_edit")).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("sa_type_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Name");
                ui.add(TextEdit::singleline(&mut e.t.appointment_type_name).desired_width(240.0));
                ui.end_row();
                ui.label("Color");
                ui.horizontal(|ui| {
                    let mut c = argb(e.color);
                    if ui.color_edit_button_srgba(&mut c).changed() {
                        e.color = (0xFF00_0000u32 | (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32) as i32;
                    }
                    if ui.button("None").clicked() {
                        e.color = 0;
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut e.t.is_hidden, "Hidden");
                ui.end_row();
                ui.label("Time Pattern");
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut e.time).desired_width(160.0)).on_hover_text("X for provider time, / for assistant time; each character is one time increment");
                    ui.label(e.time_text());
                });
                ui.end_row();
                ui.label("Procedures");
                ui.vertical(|ui| {
                    ui.label(e.codes.join(", "));
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut st.type_code).hint_text("codes").desired_width(120.0));
                        add_code = ui.button("Add").clicked();
                        if ui.button("Clear").clicked() {
                            e.codes.clear();
                        }
                    });
                });
                ui.end_row();
                ui.label("Required Procedures");
                ui.vertical(|ui| {
                    ui.label(e.required.join(", "));
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut st.type_req).hint_text("codes").desired_width(120.0));
                        add_req = ui.button("Add").clicked();
                        if ui.button("Clear").clicked() {
                            e.required.clear();
                            e.needed = 0;
                        }
                    });
                    ui.add_enabled_ui(!e.required.is_empty(), |ui| {
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut e.needed, 1, "At least one");
                            ui.radio_value(&mut e.needed, 2, "All");
                        });
                    });
                });
                ui.end_row();
                ui.label("Blockout Types");
                ui.vertical(|ui| {
                    for (d, on) in &mut e.blockouts {
                        ui.checkbox(on, &d.item_name);
                    }
                });
                ui.end_row();
            });
            ui.separator();
            ui.horizontal(|ui| {
                delete = ui.button("Delete").clicked();
            });
            (save, cancel) = ok_cancel(ui, "Save");
        });
        if add_code || add_req {
            let text = if add_code { std::mem::take(&mut st.type_code) } else { std::mem::take(&mut st.type_req) };
            if let Err(err) = s.appt_type_add_codes(e, &text, add_req) {
                st.notice = Some(err.0);
            }
        }
        if delete {
            if e.is_new {
                st.type_edit = None;
            } else {
                match s.appt_type_delete_check(e) {
                    Ok(()) => st.ask = Some(Ask::DeleteType),
                    Err(err) => st.notice = Some(err.0),
                }
            }
            return;
        }
        if save {
            if Session::appt_type_asks_color(e) {
                st.ask = Some(Ask::Recolor);
            } else if let Some(v) = &mut st.types {
                match s.appt_type_save(v, e, false) {
                    Ok(()) => st.type_edit = None,
                    Err(err) => st.notice = Some(err.0),
                }
            }
        } else if !open || cancel {
            st.type_edit = None;
        }
        return;
    }
    let Some(v) = &mut st.types else { return };
    let mut open = true;
    let (mut add, mut up, mut down, mut close) = (false, false, false, false);
    let mut dbl = None;
    let rows = v.rows();
    egui::Window::new("Appointment Types").id(egui::Id::unique("sa_types")).default_size([520.0, 480.0]).max_size([900.0, 640.0]).open(&mut open).show(ctx, |ui| {
        let mut g = Grid::new("", &[("Name", 200.0), ("Color", 50.0), ("Hidden", 60.0)]);
        for (r, c) in &rows {
            let row = g.add(cells(r.clone()));
            row.cells[1].text = "######".into();
            row.cells[1].bold = true;
            row.cells[1].color = Some((*c as u32) & 0xFFFFFF);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 130.0, ui.available_height() - 60.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "sa_types_rows", &g, st.type_sel);
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
        } else if let Some(i) = r.clicked {
            st.type_sel = Some(i);
        }
        ui.vertical(|ui| {
            add = ui.add(Button::new("Add").min_size(vec2(110.0, 26.0))).clicked();
            up = ui.add(Button::new("Up").min_size(vec2(110.0, 26.0))).clicked();
            down = ui.add(Button::new("Down").min_size(vec2(110.0, 26.0))).clicked();
            ui.add_space(12.0);
            close = ui.add(Button::new("Close").min_size(vec2(110.0, 26.0))).clicked();
        });
        if ui.checkbox(&mut v.prompt, "New appointments prompt for appointment type").changed() {
            v.changed = true;
        }
        if ui.checkbox(&mut v.warn, "Warn users if appointment type procedures are removed").changed() {
            v.changed = true;
        }
    });
    if up || down {
        match v.move_row(st.type_sel, up) {
            Ok(n) => st.type_sel = Some(n),
            Err(e) => st.notice = Some(e.0),
        }
    }
    if add || dbl.is_some() {
        match s.appt_type_open(v, dbl) {
            Ok(e) => st.type_edit = Some(e),
            Err(e) => st.notice = Some(e.0),
        }
    }
    if !open || close {
        if let Err(e) = s.appt_types_close(v) {
            st.notice = Some(e.0);
        }
        st.types = None;
    }
}

fn show_recalls(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = &mut st.recall_edit {
        let mut open = true;
        let (mut save, mut cancel, mut delete, mut add_trig, mut add_proc, mut rem_trig, mut rem_proc) = (false, false, false, false, false, false, false);
        let mut special: Option<usize> = None;
        let trig_lines = s.recall_type_trigger_lines(e).unwrap_or_default();
        let proc_lines = s.recall_type_proc_lines(e).unwrap_or_default();
        let choices = s.recall_type_blockout_choices().unwrap_or_default();
        egui::Window::new("Edit Recall Type").id(egui::Id::unique("sa_recall_edit")).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("sa_recall_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut e.t.description).desired_width(220.0));
                ui.end_row();
                ui.label("Special Type");
                ComboBox::from_id_salt("sa_special").selected_text(SPECIALS[e.special]).show_ui(ui, |ui| {
                    for (i, n) in SPECIALS.iter().enumerate() {
                        if ui.selectable_label(e.special == i, *n).clicked() {
                            special = Some(i);
                        }
                    }
                });
                ui.end_row();
                if e.special == 1 {
                    ui.label("");
                    ui.label("Should include triggers for ChildProphy.");
                    ui.end_row();
                } else if e.special == 3 {
                    ui.label("");
                    ui.label("Should include triggers.");
                    ui.end_row();
                }
                if e.special == 2 {
                    ui.label("Adult age");
                    ui.add(TextEdit::singleline(&mut e.age_adult).desired_width(50.0)).on_hover_text("Patients this age or older use the Prophy recall type instead.");
                    ui.end_row();
                } else {
                    ui.label("Triggers");
                    ui.vertical(|ui| {
                        for (i, l) in trig_lines.iter().enumerate() {
                            if ui.selectable_label(st.trig_sel == Some(i), l).clicked() {
                                st.trig_sel = Some(i);
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.add(TextEdit::singleline(&mut st.recall_code).hint_text("code").desired_width(80.0));
                            add_trig = ui.button("Add").clicked();
                            rem_trig = ui.button("Remove").clicked();
                        });
                    });
                    ui.end_row();
                    ui.label("Default Interval");
                    ui.horizontal(|ui| {
                        for (label, f) in [("Years", &mut e.years), ("Months", &mut e.months), ("Weeks", &mut e.weeks), ("Days", &mut e.days)] {
                            ui.add(TextEdit::singleline(f).desired_width(32.0));
                            ui.label(label);
                        }
                    });
                    ui.end_row();
                }
                ui.label("Time Pattern");
                ui.add(TextEdit::singleline(&mut e.t.time_pattern).desired_width(160.0));
                ui.end_row();
                ui.label("Procedures");
                ui.vertical(|ui| {
                    for (i, l) in proc_lines.iter().enumerate() {
                        if ui.selectable_label(st.proc_sel == Some(i), l).clicked() {
                            st.proc_sel = Some(i);
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut st.recall_proc).hint_text("code").desired_width(80.0));
                        add_proc = ui.button("Add").clicked();
                        rem_proc = ui.button("Remove").clicked();
                    });
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut e.t.append_to_special, "Append to special type");
                ui.end_row();
                ui.label("Restrict to Blockouts");
                ui.vertical(|ui| {
                    for d in &choices {
                        let mut on = e.blockouts.iter().any(|b| b.def_num == d.def_num);
                        if ui.checkbox(&mut on, &d.item_name).changed() {
                            if on {
                                e.blockouts.push(d.clone());
                                e.blockouts.sort_by_key(|b| b.item_order);
                            } else {
                                e.blockouts.retain(|b| b.def_num != d.def_num);
                            }
                        }
                    }
                });
                ui.end_row();
            });
            ui.separator();
            ui.horizontal(|ui| {
                delete = ui.add_enabled(!e.is_new, Button::new("Delete All Recalls of this Type")).clicked();
            });
            (save, cancel) = ok_cancel(ui, "Save");
        });
        if let Some(i) = special {
            if let Err(err) = s.recall_type_set_special(e, i) {
                st.notice = Some(err.0);
            }
        }
        if add_trig || add_proc {
            let code = if add_trig { std::mem::take(&mut st.recall_code) } else { std::mem::take(&mut st.recall_proc) };
            if let Err(err) = s.recall_type_add_code(e, &code, add_trig) {
                st.notice = Some(err.0);
            }
        }
        if rem_trig {
            match st.trig_sel.take() {
                Some(i) if i < e.triggers.len() => {
                    e.triggers.remove(i);
                }
                _ => st.notice = Some("Please select a trigger code first.".into()),
            }
        }
        if rem_proc {
            match st.proc_sel.take() {
                Some(i) => Session::recall_type_remove_proc(e, i),
                None => st.notice = Some("Please select a procedure first.".into()),
            }
        }
        if delete {
            match s.recall_type_delete_check(e) {
                Ok(()) => st.ask = Some(Ask::DeleteRecalls),
                Err(err) => st.notice = Some(err.0),
            }
            return;
        }
        if save {
            match s.recall_type_save(e) {
                Err(err) => st.notice = Some(err.0),
                Ok(()) => {
                    if Session::recall_type_interval_changed(e) {
                        st.ask = Some(Ask::ResetIntervals);
                    } else {
                        if let Err(err) = s.recall_type_save_blockouts(e) {
                            st.notice = Some(err.0);
                        }
                        st.recall_edit = None;
                        if let Some(v) = &mut st.recalls {
                            let _ = s.recall_types_fill(v);
                            v.changed = true;
                        }
                    }
                }
            }
        } else if !open || cancel {
            st.recall_edit = None;
            if let Some(v) = &mut st.recalls {
                let _ = s.recall_types_fill(v);
                v.changed = true;
            }
        }
        return;
    }
    let Some(v) = &mut st.recalls else { return };
    let mut open = true;
    let (mut add, mut sync, mut close) = (false, false, false);
    let mut dbl = None;
    egui::Window::new("Recall Types").id(egui::Id::unique("sa_recalls")).default_size([820.0, 420.0]).max_size([1100.0, 640.0]).open(&mut open).show(ctx, |ui| {
        let mut g = Grid::new("", &[("Description", 110.0), ("Special Type", 110.0), ("Triggers", 190.0), ("Interval", 60.0), ("Time Pattern", 90.0), ("Procedures", 190.0)]);
        for r in &v.rows {
            g.add(cells(r.clone()));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height() - 40.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "sa_recalls_rows", &g, None);
        dbl = r.double_clicked;
        ui.horizontal(|ui| {
            add = ui.button("Add").clicked();
            sync = ui.button("Synch Patient Recalls").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
    });
    if let Some(i) = dbl {
        let num = v.types.get(i).map(|t| t.recall_type_num);
        match s.recall_type_open(num) {
            Ok(e) => st.recall_edit = Some(e),
            Err(e) => st.notice = Some(e.0),
        }
    }
    if add {
        match s.recall_type_open(None) {
            Ok(e) => st.recall_edit = Some(e),
            Err(e) => st.notice = Some(e.0),
        }
    }
    if sync {
        st.notice = Some("Synchronizing the recalls of every patient is not built yet in this program.  Each patient's recalls are synchronized when their recall window opens.".into());
    }
    if !open || close {
        if v.changed {
            st.ask = Some(Ask::SyncRecalls);
        } else {
            st.recalls = None;
        }
    }
}
