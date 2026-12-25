//! Setup > Automation (the list, the automation window and the condition window), and what automation triggers leave
//! for the screen: popups, a new commlog, a sheet to fill, the Deceased question.
use super::shell::{CommlogForm, Main};
use super::widgets;
use super::Outcome;
use cd_core::automation::{self, AutoEdit, AutoRow, AutoUi, CondEdit, ACTIONS, COMPARISONS, FIELDS, TRIGGERS};
use cd_core::grid::{cells, Grid, GridColumn, GridRow};
use cd_core::Session;
use cd_model::{CommItemMode, CommSentOrReceived};
use eframe::egui::{self, vec2, Button, ComboBox, TextEdit};
use std::collections::VecDeque;

#[cfg(test)]
#[path = "automation_test.rs"]
mod automation_test;

#[derive(Default)]
pub(super) struct State {
    pub(super) list: Option<Vec<AutoRow>>,
    pub(super) list_sel: Option<usize>,
    /// Something was edited while the list was open (the Automation signal on close).
    pub(super) changed: bool,
    pub(super) edit: Option<AutoEdit>,
    pub(super) cond_sel: Option<usize>,
    pub(super) cond: Option<CondEdit>,
    pub(super) ask_delete_cond: bool,
    pub(super) notice: Option<String>,
    /// What triggers left for the screen, oldest first.
    pub(super) queue: VecDeque<AutoUi>,
}

fn grid_of(heads: &[(&str, f32)], rows: Vec<Vec<String>>) -> Grid {
    Grid {
        title: String::new(),
        columns: heads.iter().map(|(h, w)| GridColumn { heading: h.to_string(), width: *w }).collect(),
        rows: rows.into_iter().map(|r| GridRow { cells: cells(r), ..Default::default() }).collect(),
    }
}

fn win(title: &str, id: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).id(egui::Id::unique(id)).collapsible(false).resizable(false)
}

impl Main {
    pub(super) fn setup_automation_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            return;
        }
        if ui.button("Automation").clicked() {
            ui.close();
            self.setup_automation_menu_open();
        }
    }

    /// The menu item: the list (needs Setup).
    pub(super) fn setup_automation_menu_open(&mut self) {
        match self.session.automation_open() {
            Ok(rows) => {
                self.setup_automation.list = Some(rows);
                self.setup_automation.list_sel = None;
                self.setup_automation.changed = false;
            }
            Err(e) => self.info = Some(e.0),
        }
    }

    pub(super) fn setup_automation_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        self.setup_automation.queue.extend(automation::take_pending());
        self.automation_queue_show(ctx)?;
        let st = &mut self.setup_automation;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("auto_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if st.cond.is_some() {
            cond_window(ctx, st, s);
            return Ok(());
        }
        if st.edit.is_some() {
            edit_window(ctx, st, s);
            return Ok(());
        }
        if st.list.is_some() {
            list_window(ctx, st, s);
        }
        Ok(())
    }

    /// The trigger's windows, one at a time, while nothing else of theirs is open.
    fn automation_queue_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.commlog.is_some() || self.sheets_fill_is_open() {
            return Ok(());
        }
        let Some(front) = self.setup_automation.queue.front().cloned() else { return Ok(()) };
        match front {
            AutoUi::Message(m) => {
                let mut ok = false;
                egui::Modal::new(egui::Id::unique("auto_popup")).show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(&m);
                    ok = ui.button("OK").clicked();
                });
                if ok {
                    self.setup_automation.queue.pop_front();
                }
            }
            AutoUi::Commlog(c) => {
                self.setup_automation.queue.pop_front();
                let patient = self.session.db.select_one::<cd_model::Patient>(c.pat_num).map_err(|e| e.to_string())?;
                let types = self.session.comm_types(false).unwrap_or_default();
                self.commlog = Some(CommlogForm { types, comm_type: c.comm_type, mode: CommItemMode::None, sent: CommSentOrReceived::Neither, note: c.note, patient });
            }
            AutoUi::Sheet(f) => {
                self.setup_automation.queue.pop_front();
                self.sheets_fill_show_new(*f);
            }
            AutoUi::Deceased { pat_num, status, text, appts } => {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("auto_deceased")).show(ctx, |ui| {
                    ui.set_max_width(480.0);
                    ui.heading("Delete future appointments?");
                    ui.label(&text);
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
                    self.setup_automation.queue.pop_front();
                    if yes {
                        self.session.automation_deceased_yes(pat_num, status, &appts).map_err(|e| e.0)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn list_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let mut open = true;
    let (mut add, mut close, mut dbl) = (false, false, None);
    let rows = st.list.clone().unwrap_or_default();
    win("Automation", "auto_list").open(&mut open).show(ctx, |ui| {
        let g = grid_of(&[("Description", 200.0), ("Trigger", 150.0), ("Action", 150.0), ("Details", 200.0)], rows.iter().map(|r| r.cells.to_vec()).collect());
        let (rect, _) = ui.allocate_exact_size(vec2(720.0, 360.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "auto_grid", &g, st.list_sel);
        if let Some(i) = r.clicked {
            st.list_sel = Some(i);
        }
        dbl = r.double_clicked;
        ui.horizontal(|ui| {
            add = ui.add(Button::new("Add").min_size(vec2(80.0, 26.0))).clicked();
            close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
        });
    });
    if let Some(i) = dbl {
        if let Some(row) = rows.get(i) {
            match s.automation_edit(row.automation_num) {
                Ok(e) => {
                    st.edit = Some(e);
                    st.cond_sel = None;
                    // 24.3 marks the list changed after any double-click.
                    st.changed = true;
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
    }
    if add {
        match s.automation_add() {
            Ok(e) => {
                st.edit = Some(e);
                st.cond_sel = None;
            }
            Err(e) => st.notice = Some(e.0),
        }
    }
    if close || !open {
        if let Err(e) = s.automation_close(st.changed) {
            st.notice = Some(e.0);
        }
        st.list = None;
    }
}

fn refill(st: &mut State, s: &mut Session) {
    match s.automation_rows() {
        Ok(rows) => st.list = Some(rows),
        Err(e) => st.notice = Some(e.0),
    }
}

fn edit_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(e) = st.edit.as_mut() else { return };
    let mut open = true;
    let (mut save, mut cancel, mut delete, mut add_cond, mut dbl) = (false, false, false, false, None);
    let mut new_trigger = None;
    let mut new_action = None;
    win("Edit Automation", "auto_edit").open(&mut open).show(ctx, |ui| {
        ui.set_width(560.0);
        egui::Grid::new("auto_edit_fields").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            ui.label("Description");
            ui.add(TextEdit::singleline(&mut e.description).desired_width(360.0));
            ui.end_row();
            ui.label("Trigger");
            ComboBox::from_id_salt("auto_trigger").width(240.0).selected_text(TRIGGERS.get(e.trigger).copied().unwrap_or("")).show_ui(ui, |ui| {
                for (i, t) in TRIGGERS.iter().enumerate() {
                    if ui.selectable_label(e.trigger == i, *t).clicked() {
                        new_trigger = Some(i);
                    }
                }
            });
            ui.end_row();
            if e.show_codes {
                ui.label("Procedure Code(s)");
                ui.add(TextEdit::singleline(&mut e.proc_codes).desired_width(240.0));
                ui.end_row();
            }
            ui.label("Action");
            let text = e.action.and_then(|i| e.actions.get(i)).map_or("", |a| ACTIONS[a.0 as usize].1);
            ComboBox::from_id_salt("auto_action").width(240.0).selected_text(text).show_ui(ui, |ui| {
                for (i, a) in e.actions.iter().enumerate() {
                    if ui.selectable_label(e.action == Some(i), ACTIONS[a.0 as usize].1).clicked() {
                        new_action = Some(i);
                    }
                }
            });
            ui.end_row();
            if e.show_object {
                ui.label(&e.object_label);
                let text = e.object.and_then(|i| e.objects.get(i)).map_or(String::new(), |o| o.0.clone());
                ComboBox::from_id_salt("auto_object").width(240.0).selected_text(text).show_ui(ui, |ui| {
                    for (i, o) in e.objects.iter().enumerate() {
                        ui.selectable_value(&mut e.object, Some(i), &o.0);
                    }
                });
                ui.end_row();
            }
            if e.show_message {
                ui.label("Message");
                ui.add(TextEdit::multiline(&mut e.message).desired_rows(3).desired_width(360.0));
                ui.end_row();
            }
        });
        ui.add_space(4.0);
        ui.label("Conditions");
        let g = grid_of(&[("Field", 200.0), ("Comparison", 75.0), ("Text", 100.0)], Session::automation_cond_rows(e).into_iter().map(|r| r.to_vec()).collect());
        let (rect, _) = ui.allocate_exact_size(vec2(540.0, 140.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "auto_conds", &g, st.cond_sel);
        if let Some(i) = r.clicked {
            st.cond_sel = Some(i);
        }
        dbl = r.double_clicked;
        ui.horizontal(|ui| {
            add_cond = ui.button("Add").clicked();
        });
        ui.separator();
        ui.horizontal(|ui| {
            delete = ui.button("Delete").clicked();
            ui.add_space(260.0);
            save = ui.add(Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
            cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
        });
    });
    if let Some(t) = new_trigger {
        e.set_trigger(t);
    }
    if let Some(a) = new_action {
        e.set_action(Some(a));
    }
    if let Some(i) = dbl {
        if let Some(c) = e.conds.get(i) {
            st.cond = Some(Session::automation_cond_open(c));
        }
        return;
    }
    if add_cond {
        st.cond = Some(Session::automation_cond_new(e.saved.automation_num));
        return;
    }
    if save {
        match s.automation_save(e) {
            Ok(()) => {
                st.edit = None;
                st.changed = true;
                refill(st, s);
            }
            Err(err) => st.notice = Some(err.0),
        }
        return;
    }
    if delete || cancel || !open {
        let (num, is_new) = (e.saved.automation_num, e.is_new);
        // Delete of an existing one deletes it and closes with OK; Cancel or Delete of a new one removes it on closing.
        if delete || is_new {
            if let Err(err) = s.automation_delete(num) {
                st.notice = Some(err.0);
            }
        }
        if delete && !is_new {
            st.changed = true;
        }
        st.edit = None;
        refill(st, s);
    }
}

fn cond_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(c) = st.cond.as_mut() else { return };
    if st.ask_delete_cond {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("auto_cond_del")).show(ctx, |ui| {
            ui.label("Delete this condition?");
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            st.ask_delete_cond = false;
            if yes {
                let num = c.cond.automation_condition_num;
                match s.automation_cond_delete(num) {
                    Ok(()) => {
                        st.cond = None;
                        reload_conds(st, s);
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            }
        }
        return;
    }
    let mut open = true;
    let (mut save, mut cancel, mut delete) = (false, false, false);
    let mut picked: Option<String> = None;
    let billing = if c.layout().0 && c.field == 8 { s.automation_billing_types().unwrap_or_default() } else { vec![] };
    win("Edit Automation Condition", "auto_cond").open(&mut open).show(ctx, |ui| {
        ui.set_width(480.0);
        let (pick, label, warning, show_cmp, show_text) = c.layout();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label("Field");
                egui::ScrollArea::vertical().id_salt("auto_fields").max_height(240.0).show(ui, |ui| {
                    for (i, f) in FIELDS.iter().enumerate() {
                        ui.selectable_value(&mut c.field, i, f.1);
                    }
                });
            });
            if show_cmp {
                ui.vertical(|ui| {
                    ui.label("Comparison");
                    for (i, n) in COMPARISONS.iter().enumerate() {
                        ui.selectable_value(&mut c.comparison, i, *n);
                    }
                });
            }
        });
        if let Some(w) = warning {
            ui.add(egui::Label::new(w).wrap());
        }
        if show_text {
            ui.label(label);
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut c.text).desired_width(300.0));
                if pick && !billing.is_empty() {
                    ui.menu_button("...", |ui| {
                        for b in &billing {
                            if ui.button(b).clicked() {
                                picked = Some(b.clone());
                                ui.close();
                            }
                        }
                    });
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            delete = ui.button("Delete").clicked();
            ui.add_space(200.0);
            save = ui.add(Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
            cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
        });
    });
    if let Some(p) = picked {
        c.text = p;
    }
    if delete {
        if c.is_new {
            st.cond = None;
        } else {
            st.ask_delete_cond = true;
        }
        return;
    }
    if save {
        match s.automation_cond_save(c) {
            Ok(()) => {
                st.cond = None;
                reload_conds(st, s);
            }
            Err(e) => st.notice = Some(e.0),
        }
        return;
    }
    if cancel || !open {
        st.cond = None;
    }
}

fn reload_conds(st: &mut State, s: &mut Session) {
    if let Some(e) = st.edit.as_mut() {
        match s.automation_conds(e.saved.automation_num) {
            Ok(c) => e.conds = c,
            Err(err) => st.notice = Some(err.0),
        }
    }
}
