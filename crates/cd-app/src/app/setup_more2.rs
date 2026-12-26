//! Setup > Alert Categories, Code Groups, Data Paths, Scheduled Processes, Security > Add User and Badges; File >
//! User Email Address, Printers and Choose Database. Rules in cd_core::setup_more2.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_more2::{
    code_group_fixed_desc, AddUserStart, AlertCategories, AlertCategoryEdit, CodeGroupEdit, CodeGroups, DataPaths, PrinterEdit, PrinterSetup, SchedProcEdit,
    SchedProcs, SCHED_ACTIONS, SCHED_FREQS,
};
use cd_model::Userod;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[cfg(test)]
#[path = "setup_more2_test.rs"]
mod setup_more2_test;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Ask {
    AlertDelete,
    PrinterSimple,
    LeaveDb,
    AddUserGlobal,
    SchedDelete,
}

pub(super) struct AlertWin {
    pub v: AlertCategories,
    pub sel_internal: Option<usize>,
    pub sel_custom: Option<usize>,
}

pub(super) struct CodeWin {
    pub v: CodeGroups,
    /// The grid row selected.
    pub sel: Option<usize>,
}

pub(super) struct BadgePick {
    pub users: Vec<Userod>,
    pub sel: Option<usize>,
}

pub(super) struct ChooseDb {
    pub server: String,
    pub database: String,
    pub user: String,
}

#[derive(Default)]
pub(super) struct State {
    pub alerts: Option<AlertWin>,
    pub alert_edit: Option<AlertCategoryEdit>,
    pub codes: Option<CodeWin>,
    pub code_edit: Option<CodeGroupEdit>,
    pub scheds: Option<(SchedProcs, Option<usize>)>,
    pub sched_edit: Option<SchedProcEdit>,
    pub printers: Option<(PrinterSetup, Option<usize>)>,
    pub printer_edit: Option<PrinterEdit>,
    pub badge_pick: Option<BadgePick>,
    /// The badge window: user number, name, badge.
    pub badge_edit: Option<(i64, String, String)>,
    pub paths: Option<DataPaths>,
    pub choose_db: Option<ChooseDb>,
    pub ask: Option<(Ask, String)>,
    pub notice: Option<String>,
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, sel: Option<usize>) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid(&mut child, id, g, sel)
}

fn save_cancel(ui: &mut egui::Ui, save_enabled: bool) -> (bool, bool) {
    let (mut save, mut cancel) = (false, false);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
        save = ui.add_enabled(save_enabled, Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
    });
    (save, cancel)
}

impl Main {
    /// The Setup menu's items.
    pub(super) fn setup_more2_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Alert Categories").clicked() {
            ui.close();
            match self.session.alert_categories_open() {
                Ok(v) => self.setup_more2.alerts = Some(AlertWin { v, sel_internal: None, sel_custom: None }),
                Err(e) => self.setup_more2.notice = Some(e.0),
            }
        }
        if ui.button("Code Groups").clicked() {
            ui.close();
            match self.session.code_groups_open() {
                Ok(v) => self.setup_more2.codes = Some(CodeWin { v, sel: None }),
                Err(e) => self.setup_more2.notice = Some(e.0),
            }
        }
        if ui.button("Data Paths").clicked() {
            ui.close();
            match self.session.data_paths_open() {
                Ok(v) => self.setup_more2.paths = Some(v),
                Err(e) => self.setup_more2.notice = Some(e.0),
            }
        }
        if ui.button("Scheduled Processes").clicked() {
            ui.close();
            match self.session.sched_procs_open() {
                Ok(v) => self.setup_more2.scheds = Some((v, None)),
                Err(e) => self.setup_more2.notice = Some(e.0),
            }
        }
        // 24.3's Setup > Security submenu items next to Security Settings (the Security button here).
        if ui.button("Add User").clicked() {
            ui.close();
            self.setup_add_user();
        }
        if ui.button("Badges").clicked() {
            ui.close();
            match self.session.badge_users() {
                Ok(users) => self.setup_more2.badge_pick = Some(BadgePick { users, sel: None }),
                Err(e) => self.setup_more2.notice = Some(e.0),
            }
        }
    }

    /// The File menu's items.
    pub(super) fn file_more2_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("User Email Address").clicked() {
            ui.close();
            match self.session.user_email_address_open() {
                Ok(e) => self.bill_setup.email_edit = Some(e),
                Err(e) => self.setup_more2.notice = Some(e.0),
            }
        }
        if ui.button("Printers").clicked() {
            ui.close();
            match self.session.printers_open() {
                Ok(v) => self.setup_more2.printers = Some((v, None)),
                Err(e) => self.setup_more2.notice = Some(e.0),
            }
        }
        if ui.button("Choose Database").clicked() {
            ui.close();
            match self.session.choose_database_open() {
                Ok(()) => {
                    self.setup_more2.choose_db = Some(ChooseDb { server: self.settings.server.clone(), database: self.settings.database.clone(), user: self.settings.user.clone() })
                }
                Err(e) => self.setup_more2.notice = Some(e.0),
            }
        }
    }

    pub(super) fn setup_add_user(&mut self) {
        match self.session.security_add_user_open() {
            Ok(AddUserStart::Edit(e)) => self.setup_security.user = Some(*e),
            Ok(AddUserStart::AskGlobal) => {
                self.setup_more2.ask = Some((Ask::AddUserGlobal, "Default user group is not set.  Would you like to set the default user group now?".into()))
            }
            Ok(AddUserStart::Notice(m)) => self.setup_more2.notice = Some(m),
            Err(e) => self.setup_more2.notice = Some(e.0),
        }
    }

    pub(super) fn setup_more2_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if let Some(m) = self.setup_more2.notice.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::new("sm2_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                ok = ui.button("OK").clicked();
            });
            if ok {
                self.setup_more2.notice = None;
            }
            return Ok(());
        }
        if let Some((a, q)) = self.setup_more2.ask.clone() {
            let yes_no = matches!(a, Ask::AlertDelete | Ask::PrinterSimple | Ask::AddUserGlobal);
            let mut answer = None;
            egui::Modal::new(egui::Id::new("sm2_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&q);
                ui.horizontal(|ui| {
                    if ui.button(if yes_no { "Yes" } else { "OK" }).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(if yes_no { "No" } else { "Cancel" }).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                self.setup_more2.ask = None;
                self.answer(a, yes);
            }
            return Ok(());
        }
        self.show_alerts(ctx);
        self.show_codes(ctx);
        self.show_scheds(ctx);
        self.show_printers(ctx);
        self.show_badges(ctx);
        self.show_paths(ctx);
        self.show_choose_db(ctx);
        Ok(())
    }

    fn answer(&mut self, a: Ask, yes: bool) {
        let st = &mut self.setup_more2;
        let s = &mut self.session;
        let r = match a {
            Ask::AlertDelete => {
                if !yes {
                    return;
                }
                let Some(e) = st.alert_edit.take() else { return };
                s.alert_category_delete(e.cat.alert_category_num).and_then(|_| {
                    if let Some(w) = st.alerts.as_mut() {
                        w.v = s.alert_categories_fill()?;
                    }
                    Ok(())
                })
            }
            Ask::PrinterSimple => {
                if !yes {
                    return;
                }
                let Some((v, _)) = st.printers.take() else { return };
                s.printers_save(&v).and_then(|_| s.printers_closed())
            }
            Ask::LeaveDb => {
                if let Some(p) = st.paths.as_mut() {
                    if yes {
                        p.verified_leave_db = true;
                        p.storage = 1;
                    }
                }
                Ok(())
            }
            Ask::AddUserGlobal => {
                if yes {
                    match s.global_security_open() {
                        Ok(g) => self.setup_security.global = Some(g),
                        Err(e) => st.notice = Some(e.0),
                    }
                }
                Ok(())
            }
            Ask::SchedDelete => {
                let Some(e) = st.sched_edit.take() else { return };
                let r = if yes { s.sched_proc_delete(&e) } else { Ok(()) };
                r.and_then(|_| {
                    if let Some((v, _)) = st.scheds.as_mut() {
                        s.sched_procs_refresh(v)?;
                    }
                    Ok(())
                })
            }
        };
        if let Err(e) = r {
            self.setup_more2.notice = Some(e.0);
        }
    }

    fn show_alerts(&mut self, ctx: &egui::Context) {
        let st = &mut self.setup_more2;
        let s = &mut self.session;
        if let Some(e) = st.alert_edit.as_mut() {
            let (mut save, mut cancel, mut delete, mut locked_click) = (false, false, false, false);
            let mut open = true;
            egui::Window::new("Alert Category Edit").id(egui::Id::new("sm2_alert_edit")).collapsible(false).default_size([440.0, 520.0]).open(&mut open).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Description");
                    ui.add_enabled(!e.read_only, TextEdit::singleline(&mut e.description).desired_width(300.0));
                });
                ui.label("Alert Types");
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for (i, (_, d)) in e.types.iter().enumerate() {
                        let r = ui.selectable_label(e.picked[i], *d);
                        if r.clicked() {
                            if e.read_only {
                                locked_click = true;
                            } else {
                                e.picked[i] = !e.picked[i];
                            }
                        }
                    }
                });
                ui.horizontal(|ui| {
                    delete = ui.add_enabled(!e.read_only, Button::new("Delete")).clicked();
                    (save, cancel) = save_cancel(ui, !e.read_only);
                });
            });
            if locked_click {
                e.reset_picks();
                st.notice = Some("You can only edit custom alert categories.".into());
            } else if delete {
                st.ask = Some((Ask::AlertDelete, "Are you sure you would like to delete this?".into()));
            } else if save {
                match s.alert_category_save(e) {
                    Ok(()) => {
                        st.alert_edit = None;
                        if let Some(w) = st.alerts.as_mut() {
                            match s.alert_categories_fill() {
                                Ok(v) => w.v = v,
                                Err(x) => st.notice = Some(x.0),
                            }
                        }
                    }
                    Err(x) => st.notice = Some(x.0),
                }
            } else if cancel || !open {
                st.alert_edit = None;
            }
            return;
        }
        let Some(w) = st.alerts.as_mut() else { return };
        let mut open = true;
        let (mut copy, mut dup, mut close) = (false, false, false);
        let (mut edit_int, mut edit_cus) = (None, None);
        egui::Window::new("Alert Categories").id(egui::Id::new("sm2_alerts")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    let mut g = Grid::new("Internal", &[("Description", 220.0)]);
                    for c in &w.v.internal {
                        g.add(cells([c.description.clone()]));
                    }
                    let r = grid_box(ui, "sm2_alert_int", &g, vec2(240.0, 320.0), w.sel_internal);
                    if let Some(i) = r.clicked {
                        w.sel_internal = Some(i);
                    }
                    edit_int = r.double_clicked;
                    copy = ui.button("Copy").clicked();
                });
                ui.vertical(|ui| {
                    let mut g = Grid::new("Custom", &[("Description", 220.0)]);
                    for c in &w.v.custom {
                        g.add(cells([c.description.clone()]));
                    }
                    let r = grid_box(ui, "sm2_alert_cus", &g, vec2(240.0, 320.0), w.sel_custom);
                    if let Some(i) = r.clicked {
                        w.sel_custom = Some(i);
                    }
                    edit_cus = r.double_clicked;
                    dup = ui.button("Duplicate").clicked();
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
        let pick = edit_int.and_then(|i| w.v.internal.get(i).cloned()).or_else(|| edit_cus.and_then(|i| w.v.custom.get(i).cloned()));
        if let Some(c) = pick {
            match s.alert_category_edit_open(&c) {
                Ok(e) => st.alert_edit = Some(e),
                Err(x) => st.notice = Some(x.0),
            }
        } else if copy || dup {
            let from = if copy { w.sel_internal.and_then(|i| w.v.internal.get(i).cloned()) } else { w.sel_custom.and_then(|i| w.v.custom.get(i).cloned()) };
            match from {
                None => {
                    st.notice = Some(if copy { "Please select an internal alert category from the list first." } else { "Please select a custom alert category from the list first." }.into())
                }
                Some(c) => match s.alert_category_copy(&c).and_then(|_| s.alert_categories_fill()) {
                    Ok(v) => w.v = v,
                    Err(x) => st.notice = Some(x.0),
                },
            }
        } else if close || !open {
            st.alerts = None;
            if let Err(x) = s.alert_categories_closed() {
                st.notice = Some(x.0);
            }
        }
    }

    fn show_codes(&mut self, ctx: &egui::Context) {
        let st = &mut self.setup_more2;
        let s = &mut self.session;
        if let Some(e) = st.code_edit.as_mut() {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Code Group Edit").id(egui::Id::new("sm2_code_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sm2_code_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Group Name");
                    ui.add(TextEdit::singleline(&mut e.name).desired_width(260.0));
                    ui.end_row();
                    ui.label("Proc Codes");
                    ui.add(TextEdit::multiline(&mut e.codes).desired_width(260.0).desired_rows(3));
                    ui.end_row();
                    ui.label("Fixed Group");
                    let cur = if e.fixed.0 == 0 { "None" } else { code_group_fixed_desc(e.fixed) };
                    ComboBox::from_id_salt("sm2_code_fixed").selected_text(cur).width(200.0).show_ui(ui, |ui| {
                        for f in e.fixed_choices.clone() {
                            let d = if f.0 == 0 { "None" } else { code_group_fixed_desc(f) };
                            ui.selectable_value(&mut e.fixed, f, d);
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.show_freq, "Show in Frequency Limitations");
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.show_age, "Show in Age Limitations");
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    (save, cancel) = save_cancel(ui, true);
                });
            });
            if save {
                if let Some(w) = st.codes.as_mut() {
                    match s.code_group_edit_save(&mut w.v, e) {
                        Ok(()) => st.code_edit = None,
                        Err(x) => st.notice = Some(x.0),
                    }
                }
            } else if cancel || !open {
                st.code_edit = None;
            }
            return;
        }
        let Some(w) = st.codes.as_mut() else { return };
        let mut open = true;
        let (mut add, mut up, mut down, mut save, mut cancel) = (false, false, false, false, false);
        let mut edit = None;
        egui::Window::new("Code Groups").id(egui::Id::new("sm2_codes")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("Code Groups", &[("Group Name", 170.0), ("Fixed Group", 110.0), ("Proc Codes", 300.0), ("Freq", 35.0), ("Age", 35.0)]);
            for i in &w.v.shown {
                g.add(cells(w.v.cells(*i)));
            }
            ui.horizontal_top(|ui| {
                let r = grid_box(ui, "sm2_codes_grid", &g, vec2(680.0, 380.0), w.sel);
                if let Some(i) = r.clicked {
                    w.sel = Some(i);
                }
                edit = r.double_clicked;
                ui.vertical(|ui| {
                    add = ui.add(Button::new("Add").min_size(vec2(75.0, 24.0))).clicked();
                    ui.add_space(20.0);
                    up = ui.add(Button::new("Up").min_size(vec2(75.0, 24.0))).clicked();
                    down = ui.add(Button::new("Down").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
            ui.horizontal(|ui| {
                if ui.checkbox(&mut w.v.show_hidden, "Show Hidden").changed() {
                    w.v.fill();
                    w.sel = None;
                }
                (save, cancel) = save_cancel(ui, true);
            });
        });
        if let Some(r) = edit {
            let idx = w.v.shown.get(r).copied();
            if idx.is_some() {
                st.code_edit = Some(s.code_group_edit_open(&w.v, idx));
            }
        } else if add {
            st.code_edit = Some(s.code_group_edit_open(&w.v, None));
        } else if up || down {
            if let Some(r) = w.sel {
                match w.v.move_row(r, up) {
                    Ok(n) => w.sel = Some(n),
                    Err(m) => st.notice = Some(m),
                }
            }
        } else if save {
            let r = s.code_groups_save(&w.v).and_then(|_| s.code_groups_closed());
            st.codes = None;
            if let Err(x) = r {
                st.notice = Some(x.0);
            }
        } else if cancel || !open {
            st.codes = None;
            if let Err(x) = s.code_groups_closed() {
                st.notice = Some(x.0);
            }
        }
    }

    fn show_scheds(&mut self, ctx: &egui::Context) {
        let st = &mut self.setup_more2;
        let s = &mut self.session;
        if let Some(e) = st.sched_edit.as_mut() {
            let mut open = true;
            let (mut save, mut cancel, mut delete) = (false, false, false);
            egui::Window::new("Scheduled Process Edit").id(egui::Id::new("sm2_sched_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sm2_sched_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Scheduled Action");
                    ComboBox::from_id_salt("sm2_sched_act").selected_text(e.action.map_or("", |i| SCHED_ACTIONS[i].1)).width(180.0).show_ui(ui, |ui| {
                        for (i, a) in SCHED_ACTIONS.iter().enumerate() {
                            ui.selectable_value(&mut e.action, Some(i), a.1);
                        }
                    });
                    ui.end_row();
                    ui.label("Frequency to Run");
                    ComboBox::from_id_salt("sm2_sched_freq").selected_text(e.freq.map_or("", |i| SCHED_FREQS[i].1)).width(180.0).show_ui(ui, |ui| {
                        for (i, f) in SCHED_FREQS.iter().enumerate() {
                            ui.selectable_value(&mut e.freq, Some(i), f.1);
                        }
                    });
                    ui.end_row();
                    ui.label("Time to Run");
                    ui.add(TextEdit::singleline(&mut e.time).desired_width(100.0));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    delete = ui.button("Delete").clicked();
                    (save, cancel) = save_cancel(ui, true);
                });
            });
            if delete {
                if e.is_new {
                    st.sched_edit = None;
                } else {
                    st.ask = Some((Ask::SchedDelete, "This will delete the currently selected Scheduled Process. Continue?".into()));
                }
            } else if save {
                match s.sched_proc_save(e) {
                    Ok(()) => {
                        st.sched_edit = None;
                        if let Some((v, _)) = st.scheds.as_mut() {
                            if let Err(x) = s.sched_procs_refresh(v) {
                                st.notice = Some(x.0);
                            }
                        }
                    }
                    Err(x) => st.notice = Some(x.0),
                }
            } else if cancel || !open {
                st.sched_edit = None;
            }
            return;
        }
        let Some((v, sel)) = st.scheds.as_mut() else { return };
        let mut open = true;
        let (mut add, mut close) = (false, false);
        let mut edit = None;
        egui::Window::new("Scheduled Processes").id(egui::Id::new("sm2_scheds")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("Scheduled Processes", &[("Scheduled Action", 120.0), ("Frequency to Run", 150.0), ("Time To Run", 75.0), ("Time of Last Run", 155.0)]);
            for i in 0..v.list.len() {
                g.add(cells(v.cells(i)));
            }
            let r = grid_box(ui, "sm2_sched_grid", &g, vec2(520.0, 240.0), *sel);
            if let Some(i) = r.clicked {
                *sel = Some(i);
            }
            edit = r.double_clicked;
            add = ui.button("Add").clicked();
            ui.group(|ui| {
                ui.label("Insurance Batch Verification");
                ui.checkbox(&mut v.prefs[0], "Check Annual Max");
                ui.checkbox(&mut v.prefs[1], "Check Deductible");
                ui.checkbox(&mut v.prefs[2], "Create Adjustments");
                ui.checkbox(&mut v.prefs[3], "Change Ins Hist");
                ui.checkbox(&mut v.prefs[4], "Change Effective Dates");
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
        if let Some(i) = edit {
            if let Some(p) = v.list.get(i).cloned() {
                st.sched_edit = Some(s.sched_proc_edit_open(Some(&p)));
            }
        } else if add {
            st.sched_edit = Some(s.sched_proc_edit_open(None));
        } else if close || !open {
            if let Some((v, _)) = st.scheds.take() {
                if let Err(x) = s.sched_procs_closed(&v) {
                    st.notice = Some(x.0);
                }
            }
        }
    }

    fn show_printers(&mut self, ctx: &egui::Context) {
        let st = &mut self.setup_more2;
        let s = &mut self.session;
        if let Some(e) = st.printer_edit.as_mut() {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Printer Edit").id(egui::Id::new("sm2_printer_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sm2_pr_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Situation");
                    ui.label(cd_core::setup_more2::print_sit_desc(e.sit));
                    ui.end_row();
                    ui.label("Printer");
                    ComboBox::from_id_salt("sm2_pr_combo").selected_text(e.choices[e.picked].clone()).width(260.0).show_ui(ui, |ui| {
                        for (i, c) in e.choices.iter().enumerate() {
                            ui.selectable_value(&mut e.picked, i, c);
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.prompt, "Prompt");
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.is_virtual, "Virtual Printer");
                    ui.end_row();
                    ui.label("File Extension");
                    ui.add(TextEdit::singleline(&mut e.extension).desired_width(60.0));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    (save, cancel) = save_cancel(ui, true);
                });
            });
            if save {
                match s.printer_edit_save(e) {
                    Ok(()) => {
                        st.printer_edit = None;
                        if let Some((v, _)) = st.printers.as_mut() {
                            if let Err(x) = s.printers_fill(v) {
                                st.notice = Some(x.0);
                            }
                        }
                    }
                    Err(x) => st.notice = Some(x.0),
                }
            } else if cancel || !open {
                st.printer_edit = None;
            }
            return;
        }
        let Some((v, sel)) = st.printers.as_mut() else { return };
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        let mut edit = None;
        egui::Window::new("Printer Setup").id(egui::Id::new("sm2_printers")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            if ui.checkbox(&mut v.simple, "Simple (only one printer for all situations)").clicked() {
                if let Err(x) = s.printers_fill(v) {
                    st.notice = Some(x.0);
                }
            }
            let mut g = Grid::new("Printers", &[("Situation", 150.0), ("Printer", 260.0), ("Prompt", 50.0), ("Virtual", 50.0), ("File Extension", 50.0)]);
            for i in 0..v.rows.len() {
                g.add(cells(v.cells(i)));
            }
            let r = grid_box(ui, "sm2_pr_grid", &g, vec2(580.0, 300.0), *sel);
            if let Some(i) = r.clicked {
                *sel = Some(i);
            }
            edit = r.double_clicked;
            ui.horizontal(|ui| {
                (save, cancel) = save_cancel(ui, true);
            });
        });
        if let Some(i) = edit {
            if let Some(p) = v.rows.get(i).cloned() {
                let installed = super::printing::installed();
                st.printer_edit = Some(s.printer_edit_open(&p, &installed));
            }
        } else if save {
            if v.needs_confirm() {
                st.ask = Some((
                    Ask::PrinterSimple,
                    "Warning!  You have selected the simple interface option.  This will force all computers to use the simple mode.  This will also clear all printing preferences for all other computers and set them back to default.  Are you sure you wish to continue?".into(),
                ));
            } else {
                let r = s.printers_save(v).and_then(|_| s.printers_closed());
                st.printers = None;
                if let Err(x) = r {
                    st.notice = Some(x.0);
                }
            }
        } else if cancel || !open {
            st.printers = None;
            if let Err(x) = s.printers_closed() {
                st.notice = Some(x.0);
            }
        }
    }

    fn show_badges(&mut self, ctx: &egui::Context) {
        let st = &mut self.setup_more2;
        let s = &mut self.session;
        if let Some((num, name, badge)) = st.badge_edit.as_mut() {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Badge Edit").id(egui::Id::new("sm2_badge_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sm2_badge_g").num_columns(2).show(ui, |ui| {
                    ui.label("User Name");
                    ui.add_enabled(false, TextEdit::singleline(name).desired_width(200.0));
                    ui.end_row();
                    ui.label("Badge ID");
                    ui.add(TextEdit::singleline(badge).desired_width(200.0));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    (save, cancel) = save_cancel(ui, true);
                });
            });
            if save {
                let (n, b) = (*num, badge.clone());
                match s.badge_save(n, &b) {
                    Ok(()) => st.badge_edit = None,
                    Err(x) => st.notice = Some(x.0),
                }
            } else if cancel || !open {
                st.badge_edit = None;
            }
            return;
        }
        let Some(p) = st.badge_pick.as_mut() else { return };
        let (mut ok, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::new("sm2_badge_pick")).show(ctx, |ui| {
            ui.label("Select a user.");
            let cur = p.sel.and_then(|i| p.users.get(i)).map(|u| u.user_name.clone()).unwrap_or_default();
            ComboBox::from_id_salt("sm2_badge_user").selected_text(cur).width(200.0).show_ui(ui, |ui| {
                for (i, u) in p.users.iter().enumerate() {
                    ui.selectable_value(&mut p.sel, Some(i), &u.user_name);
                }
            });
            ui.horizontal(|ui| {
                ok = ui.button("OK").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if ok {
            if let Some(u) = p.sel.and_then(|i| p.users.get(i)).cloned() {
                st.badge_pick = None;
                st.badge_edit = Some((u.user_num, u.user_name.clone(), u.badge_id.clone()));
            }
        } else if cancel {
            st.badge_pick = None;
        }
    }

    fn show_paths(&mut self, ctx: &egui::Context) {
        let st = &mut self.setup_more2;
        let s = &mut self.session;
        let Some(v) = st.paths.as_mut() else { return };
        let mut open = true;
        let (mut save, mut cancel, mut to_folder, mut to_db) = (false, false, false, false);
        egui::Window::new("Data Paths").id(egui::Id::new("sm2_paths")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.radio(v.storage == 1, "Store images in a folder").clicked() && v.storage != 1 {
                    to_folder = true;
                }
                if v.show_db_radio() && ui.radio(v.storage == 0, "Store images directly in database").clicked() {
                    to_db = true;
                }
                ui.add_enabled(false, egui::RadioButton::new(v.storage == 2, "Dropbox")).on_disabled_hover_text("Dropbox storage needs a live connection, which is not built in this program.");
                ui.add_enabled(false, egui::RadioButton::new(v.storage == 3, "SFTP")).on_disabled_hover_text("SFTP storage needs a live connection, which is not built in this program.");
            });
            ui.separator();
            ui.add_enabled_ui(v.storage == 1, |ui| {
                ui.label("Path to A-Z folder, the same for all computers (separate several paths with ';')");
                ui.add(TextEdit::singleline(&mut v.doc_path).desired_width(520.0));
                ui.checkbox(&mut v.multiple, "Multiple paths");
                if let Some((label, path)) = v.server.as_mut() {
                    ui.label(label.as_str());
                    ui.add(TextEdit::singleline(path).desired_width(520.0));
                }
                ui.label("Path override for this computer.  Usually leave blank.");
                ui.add(TextEdit::singleline(&mut v.local_path).desired_width(520.0));
            });
            ui.separator();
            ui.label("Export Path (for exported reports and files)");
            ui.add(TextEdit::singleline(&mut v.export_path).desired_width(520.0));
            ui.label("Letter Merge Path");
            ui.add(TextEdit::singleline(&mut v.letter_path).desired_width(520.0));
            ui.horizontal(|ui| {
                (save, cancel) = save_cancel(ui, v.can_save);
            });
        });
        if to_folder {
            if v.needs_leave_db_question() {
                st.ask = Some((
                    Ask::LeaveDb,
                    "You have chosen to switch away from storing images in the database. If you continue, you will not be able to switch back and you will lose access to your existing Imaging Module data currently stored in the database. Continue anyway?".into(),
                ));
            } else {
                v.storage = 1;
            }
        } else if to_db {
            // Only shown while images are in the database, so no password is asked.
            v.storage = 0;
        } else if save {
            match s.data_paths_save(v) {
                Ok(()) => st.paths = None,
                Err(x) => st.notice = Some(x.0),
            }
        } else if cancel || !open {
            st.paths = None;
        }
    }

    fn show_choose_db(&mut self, ctx: &egui::Context) {
        let st = &mut self.setup_more2;
        let Some(c) = st.choose_db.as_mut() else { return };
        let mut open = true;
        let (mut ok, mut cancel) = (false, false);
        egui::Window::new("Choose Database").id(egui::Id::new("sm2_choose_db")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.label("Connect directly to the database (the connection in use; change it in the settings file before log on).");
            egui::Grid::new("sm2_cdb_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Server Name");
                ui.add_enabled(false, TextEdit::singleline(&mut c.server).desired_width(240.0));
                ui.end_row();
                ui.label("Database");
                ui.add_enabled(false, TextEdit::singleline(&mut c.database).desired_width(240.0));
                ui.end_row();
                ui.label("User");
                ui.add_enabled(false, TextEdit::singleline(&mut c.user).desired_width(240.0));
                ui.end_row();
                ui.label("Password");
                ui.add_enabled(false, TextEdit::singleline(&mut String::from("********")).desired_width(240.0));
                ui.end_row();
                ui.label("Database Type");
                ui.label("MySql");
                ui.end_row();
            });
            ui.add_enabled(false, egui::Checkbox::new(&mut false, "Connect to Middle Tier instead")).on_disabled_hover_text("The middle tier server is not built in this program.");
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    ok = ui.add(Button::new("OK").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if ok || cancel || !open {
            st.choose_db = None;
        }
    }
}
