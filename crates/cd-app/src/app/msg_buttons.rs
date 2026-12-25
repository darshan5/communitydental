//! The message buttons under the module bar (24.3's light signal grid) and Setup > Messaging / Messaging Buttons.
use super::shell::Main;
use super::Outcome;
use cd_core::msg_buttons::{self as mb, LightGrid, MAX_BUTTONS};
use cd_model::{SigButDef, SigElementDef, SignalElementType};
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

/// Message elements setup (FormMessagingSetup): the three lists and which one has the selection.
pub(super) struct ElemSetup {
    lists: [Vec<SigElementDef>; 3],
    /// (list, row)
    sel: Option<(usize, usize)>,
    notice: Option<String>,
}

/// FormSigElementDefEdit.
pub(super) struct ElemEdit {
    def: SigElementDef,
    is_new: bool,
    pub(super) text: String,
    pub(super) row: String,
    color: [u8; 3],
    confirm_delete: bool,
    error: Option<String>,
}

/// FormMessagingButSetup.
pub(super) struct ButSetup {
    computers: Vec<String>,
    comp: usize,
    defs: Vec<SigButDef>,
    rows: Vec<String>,
    sel: Option<usize>,
    notice: Option<String>,
}

/// FormSigButDefEdit.
pub(super) struct ButEdit {
    def: SigButDef,
    is_new: bool,
    text: String,
    synch: String,
    elements: [Vec<SigElementDef>; 3],
    picks: [usize; 3],
    confirm_delete: bool,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) grid: Option<LightGrid>,
    /// When this computer last read signals (Signalods.DateTRegularPrioritySignalLastRefreshed).
    pub(super) last_refreshed: Option<chrono::NaiveDateTime>,
    pub(super) elems: Option<ElemSetup>,
    pub(super) elem_edit: Option<ElemEdit>,
    pub(super) buts: Option<ButSetup>,
    pub(super) but_edit: Option<ButEdit>,
}

fn computer() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

fn argb(c: i32) -> Color32 {
    let u = c as u32;
    Color32::from_rgb((u >> 16) as u8, (u >> 8) as u8, u as u8)
}

const TYPES: [SignalElementType; 3] = [SignalElementType::User, SignalElementType::Extra, SignalElementType::Message];

impl Main {
    /// FillSignalButtons(): the grid read again (at log on and when the button setup changed).
    pub(super) fn light_grid_refresh(&mut self) {
        let old = self.msg_buttons.grid.take();
        self.msg_buttons.grid = self.session.light_grid_load(&computer(), old.as_ref()).ok();
        self.msg_buttons.last_refreshed = Some(chrono::Local::now().naive_local());
    }

    /// The signals read: messages light or clear their buttons; a setup change (no key) reads the grid again.
    pub(super) fn light_grid_signals(&mut self, list: &[cd_model::Signalod]) {
        self.msg_buttons.last_refreshed = Some(chrono::Local::now().naive_local());
        let sig: Vec<&cd_model::Signalod> = list.iter().filter(|s| s.i_type == cd_model::InvalidType::SigMessages).collect();
        if sig.iter().any(|s| s.f_key == 0) {
            self.light_grid_refresh();
            return;
        }
        let nums: Vec<i64> = sig.iter().filter(|s| s.f_key_type == "SigMessage").map(|s| s.f_key).collect();
        if nums.is_empty() {
            return;
        }
        if let (Ok(msgs), Some(g)) = (self.session.sig_messages_by_num(&nums), self.msg_buttons.grid.as_mut()) {
            let _ = self.session.light_grid_apply(g, &msgs);
        }
    }

    /// The buttons drawn under the module bar; a click sends the button's message or acks its light.
    pub(super) fn light_grid_show(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        if self.msg_buttons.grid.is_none() {
            self.light_grid_refresh();
        }
        let Some(g) = &self.msg_buttons.grid else { return Ok(()) };
        if g.buttons.is_empty() {
            return Ok(());
        }
        let mut clicked = None;
        ui.add_space(8.0);
        for (i, b) in g.buttons.iter().enumerate() {
            let fill = argb(b.color);
            let text = RichText::new(&b.text).size(11.0).color(Color32::BLACK);
            if ui.add(Button::new(text).min_size(vec2(84.0, 24.0)).fill(fill).stroke(egui::Stroke::new(1.0, Color32::from_gray(170)))).clicked() {
                clicked = Some(i);
            }
        }
        if let Some(i) = clicked {
            let since = self.msg_buttons.last_refreshed.unwrap_or_else(|| chrono::Local::now().naive_local());
            let st = &mut self.msg_buttons;
            if let Some(g) = st.grid.as_mut() {
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                self.session.light_click(g, i, since).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    /// The Setup menu's two items (the Setup permission).
    pub(super) fn msg_setup_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Messaging").clicked() {
            ui.close();
            if self.session.has_permission(cd_model::EnumPermType::Setup).unwrap_or(false) {
                self.msg_elems_open();
            } else {
                self.info = Some("Not authorized for\r\nSetup".into());
            }
        }
        if ui.button("Messaging Buttons").clicked() {
            ui.close();
            if self.session.has_permission(cd_model::EnumPermType::Setup).unwrap_or(false) {
                self.msg_buts_open();
            } else {
                self.info = Some("Not authorized for\r\nSetup".into());
            }
        }
    }

    pub(super) fn msg_elems_open(&mut self) {
        let mut st = ElemSetup { lists: Default::default(), sel: None, notice: None };
        if self.msg_elems_fill(&mut st).is_ok() {
            self.msg_buttons.elems = Some(st);
        }
    }

    fn msg_elems_fill(&mut self, st: &mut ElemSetup) -> cd_core::Result<()> {
        for (i, t) in TYPES.iter().enumerate() {
            st.lists[i] = self.session.sig_element_sub_list(*t)?;
        }
        Ok(())
    }

    pub(super) fn msg_buts_open(&mut self) {
        let computers = self.session.messaging_computers().unwrap_or_default();
        let defs = self.session.sig_but_defs_by_computer("").unwrap_or_default();
        let rows = self.session.messaging_button_rows(&defs, true).unwrap_or_default();
        self.msg_buttons.buts = Some(ButSetup { computers, comp: 0, defs, rows, sel: None, notice: None });
    }

    pub(super) fn msg_buttons_windows(&mut self, ctx: &egui::Context) -> Outcome<()> {
        self.msg_elem_edit_show(ctx)?;
        self.msg_elems_show(ctx)?;
        self.msg_but_edit_show(ctx)?;
        self.msg_buts_show(ctx)
    }

    fn msg_elems_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.msg_buttons.elem_edit.is_some() {
            return Ok(());
        }
        let Some(st) = &mut self.msg_buttons.elems else { return Ok(()) };
        let mut open = true;
        let (mut add, mut up, mut down, mut close) = (false, false, false, false);
        let mut dbl = None;
        egui::Window::new("Messaging Setup").id(egui::Id::unique("msg_elems")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                for (li, title) in ["To/From", "Extras", "Messages"].iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.strong(*title);
                        egui::ScrollArea::vertical().id_salt(("msg_el", li)).max_height(300.0).min_scrolled_height(300.0).show(ui, |ui| {
                            ui.set_width(160.0);
                            for (ri, d) in st.lists[li].iter().enumerate() {
                                let r = ui.selectable_label(st.sel == Some((li, ri)), &d.sig_text);
                                if r.clicked() {
                                    st.sel = Some((li, ri));
                                }
                                if r.double_clicked() {
                                    dbl = Some((li, ri));
                                }
                            }
                        });
                    });
                }
            });
            if let Some(n) = &st.notice {
                ui.colored_label(Color32::DARK_RED, n);
            }
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                up = ui.button("Up").clicked();
                down = ui.button("Down").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if add {
            // The type follows the list with the selection (none or To/From: User).
            let t = match st.sel.map(|s| s.0) {
                Some(1) => SignalElementType::Extra,
                Some(2) => SignalElementType::Message,
                _ => SignalElementType::User,
            };
            let def = SigElementDef { light_color: mb::WHITE, sig_element_type: t, ..Default::default() };
            self.msg_buttons.elem_edit = Some(ElemEdit { text: String::new(), row: "0".into(), color: [255, 255, 255], def, is_new: true, confirm_delete: false, error: None });
            return Ok(());
        }
        if let Some((li, ri)) = dbl {
            if let Some(d) = st.lists[li].get(ri).cloned() {
                let u = d.light_color as u32;
                self.msg_buttons.elem_edit = Some(ElemEdit { text: d.sig_text.clone(), row: d.light_row.to_string(), color: [(u >> 16) as u8, (u >> 8) as u8, u as u8], def: d, is_new: false, confirm_delete: false, error: None });
            }
            return Ok(());
        }
        if up || down {
            match st.sel {
                None => st.notice = Some("Please select an item first.".into()),
                Some((li, ri)) => {
                    let len = st.lists[li].len();
                    if (up && ri > 0) || (down && ri + 1 < len) {
                        let list = st.lists[li].clone();
                        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                        self.session.sig_element_move(&list, ri, up).map_err(|e| e.to_string())?;
                        let mut st2 = self.msg_buttons.elems.take().unwrap();
                        self.msg_elems_fill(&mut st2).map_err(|e| e.to_string())?;
                        st2.sel = Some((li, if up { ri - 1 } else { ri + 1 }));
                        st2.notice = None;
                        self.msg_buttons.elems = Some(st2);
                    }
                }
            }
        }
        if close || !open {
            self.msg_buttons.elems = None;
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            self.session.messaging_setup_closed().map_err(|e| e.to_string())?;
            self.light_grid_refresh();
        }
        Ok(())
    }

    fn msg_elem_edit_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(e) = &mut self.msg_buttons.elem_edit else { return Ok(()) };
        let mut open = true;
        let (mut save, mut delete, mut cancel, mut yes, mut no) = (false, false, false, false, false);
        egui::Window::new("Edit Message Element").id(egui::Id::unique("msg_elem_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("msg_elem_fields").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Type");
                ui.horizontal(|ui| {
                    for t in TYPES {
                        let name = match t.0 { 0 => "User", 1 => "Extra", _ => "Message" };
                        ui.radio_value(&mut e.def.sig_element_type, t, name);
                    }
                });
                ui.end_row();
                ui.label("Text");
                ui.add(TextEdit::singleline(&mut e.text).desired_width(220.0));
                ui.end_row();
                ui.label("Light Row");
                ui.add(TextEdit::singleline(&mut e.row).desired_width(50.0));
                ui.end_row();
                ui.label("Light Color");
                ui.color_edit_button_srgb(&mut e.color);
                ui.end_row();
                ui.label("Sound");
                ui.weak(if e.def.sound.is_empty() { "none" } else { "a sound is saved (playing it is not built yet)" });
                ui.end_row();
            });
            if let Some(err) = &e.error {
                ui.colored_label(Color32::DARK_RED, err);
            }
            if e.confirm_delete {
                ui.horizontal(|ui| {
                    ui.label("Delete?");
                    yes = ui.button("OK").clicked();
                    no = ui.button("Cancel").clicked();
                });
            }
            ui.horizontal(|ui| {
                delete = ui.add(Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        let mut done = false;
        if no {
            e.confirm_delete = false;
        }
        if delete {
            if e.is_new {
                done = true;
            } else {
                e.confirm_delete = true;
            }
        }
        if yes {
            let d = e.def.clone();
            self.session.db.ensure_connected().map_err(|x| x.to_string())?;
            self.session.sig_element_delete(&d).map_err(|x| x.to_string())?;
            done = true;
        }
        if save {
            let mut d = e.def.clone();
            d.light_color = (0xFF00_0000u32 | (e.color[0] as u32) << 16 | (e.color[1] as u32) << 8 | e.color[2] as u32) as i32;
            self.session.db.ensure_connected().map_err(|x| x.to_string())?;
            match self.session.sig_element_save(&d, e.is_new, &e.row.clone(), &e.text.clone()) {
                Ok(_) => done = true,
                Err(x) => e.error = Some(x.0),
            }
        }
        if done || cancel || !open {
            self.msg_buttons.elem_edit = None;
            if let Some(mut st) = self.msg_buttons.elems.take() {
                self.msg_elems_fill(&mut st).map_err(|x| x.to_string())?;
                self.msg_buttons.elems = Some(st);
            }
        }
        Ok(())
    }

    fn msg_buts_fill(&mut self, st: &mut ButSetup) -> cd_core::Result<()> {
        let comp = if st.comp == 0 { String::new() } else { st.computers[st.comp - 1].clone() };
        st.defs = self.session.sig_but_defs_by_computer(&comp)?;
        st.rows = self.session.messaging_button_rows(&st.defs, st.comp == 0)?;
        Ok(())
    }

    fn msg_buts_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.msg_buttons.but_edit.is_some() {
            return Ok(());
        }
        let Some(st) = &mut self.msg_buttons.buts else { return Ok(()) };
        let mut open = true;
        let (mut up, mut down, mut close) = (false, false, false);
        let mut comp_click = None;
        let mut dbl = None;
        let this = computer();
        egui::Window::new("Messaging Buttons").id(egui::Id::unique("msg_buts")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.strong("Computers");
                    egui::ScrollArea::vertical().id_salt("msg_comps").max_height(360.0).show(ui, |ui| {
                        ui.set_width(170.0);
                        let mut names = vec!["All".to_string()];
                        names.extend(st.computers.iter().map(|c| if *c == this { format!("{c} (this computer)") } else { c.clone() }));
                        for (i, n) in names.iter().enumerate() {
                            if ui.selectable_label(st.comp == i, n).clicked() {
                                comp_click = Some(i);
                            }
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.strong("Buttons");
                    egui::ScrollArea::vertical().id_salt("msg_buts_rows").max_height(360.0).show(ui, |ui| {
                        ui.set_width(260.0);
                        for (i, r) in st.rows.iter().enumerate() {
                            let resp = ui.selectable_label(st.sel == Some(i), r);
                            if resp.clicked() {
                                st.sel = Some(i);
                            }
                            if resp.double_clicked() {
                                dbl = Some(i);
                            }
                        }
                    });
                });
            });
            if let Some(n) = &st.notice {
                ui.colored_label(Color32::DARK_RED, n);
            }
            ui.horizontal(|ui| {
                up = ui.button("Up").clicked();
                down = ui.button("Down").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        let mut st = self.msg_buttons.buts.take().unwrap();
        let s = &mut self.session;
        if comp_click.is_some() || dbl.is_some() || close || !open {
            s.db.ensure_connected().map_err(|e| e.to_string())?;
            if s.sig_but_update_indexes(&st.defs).map_err(|e| e.to_string())? && !(close || !open) {
                s.sig_messages_invalid().map_err(|e| e.to_string())?;
            }
        }
        if let Some(i) = comp_click {
            st.comp = i;
            self.msg_buts_fill(&mut st).map_err(|e| e.to_string())?;
        }
        if let Some(i) = dbl {
            let comp = if st.comp == 0 { String::new() } else { st.computers[st.comp - 1].clone() };
            let existing = mb::by_index(i as i32, &st.defs);
            let (def, is_new) = match existing {
                None => (SigButDef { button_index: i as i32, computer_name: comp, ..Default::default() }, true),
                Some(mut d) if d.computer_name.is_empty() && st.comp != 0 => {
                    d.computer_name = comp;
                    (d, true)
                }
                Some(d) => (d, false),
            };
            let mut elements: [Vec<SigElementDef>; 3] = Default::default();
            let mut picks = [0usize; 3];
            for (k, t) in TYPES.iter().enumerate() {
                elements[k] = self.session.sig_element_sub_list(*t).map_err(|e| e.to_string())?;
                let num = [def.sig_element_def_num_user, def.sig_element_def_num_extra, def.sig_element_def_num_msg][k];
                picks[k] = elements[k].iter().position(|e| e.sig_element_def_num == num).map_or(0, |p| p + 1);
            }
            self.msg_buttons.but_edit = Some(ButEdit { text: def.button_text.clone(), synch: def.synch_icon.to_string(), def, is_new, elements, picks, confirm_delete: false, error: None });
            self.msg_buttons.buts = Some(st);
            return Ok(());
        }
        if up || down {
            match st.sel {
                None => st.notice = Some("Please select an item first.".into()),
                Some(sel) => {
                    if let Some(b) = mb::by_index(sel as i32, &st.defs) {
                        if up && sel > 0 {
                            st.defs = mb::sig_but_move_up(&b, &st.defs);
                            st.sel = Some(sel - 1);
                        } else if down && sel + 1 < MAX_BUTTONS {
                            if b.button_index == MAX_BUTTONS as i32 - 1 {
                                st.notice = Some(format!("No more than {MAX_BUTTONS} buttons are allowed."));
                            } else {
                                st.defs = mb::sig_but_move_down(&b, &st.defs);
                                st.sel = Some(sel + 1);
                            }
                        }
                        st.rows = self.session.messaging_button_rows(&st.defs, st.comp == 0).map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        if close || !open {
            self.session.messaging_setup_closed().map_err(|e| e.to_string())?;
            self.light_grid_refresh();
            return Ok(());
        }
        self.msg_buttons.buts = Some(st);
        Ok(())
    }

    fn msg_but_edit_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(e) = &mut self.msg_buttons.but_edit else { return Ok(()) };
        let mut open = true;
        let (mut save, mut delete, mut cancel, mut yes, mut no) = (false, false, false, false, false);
        egui::Window::new("Edit Button").id(egui::Id::unique("msg_but_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("msg_but_fields").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Computer");
                ui.label(if e.def.computer_name.is_empty() { "All".to_string() } else { e.def.computer_name.clone() });
                ui.end_row();
                ui.label("Button Text");
                ui.add(TextEdit::singleline(&mut e.text).desired_width(200.0));
                ui.end_row();
                ui.label("Synch Icon (0-9)");
                ui.add(TextEdit::singleline(&mut e.synch).desired_width(40.0));
                ui.end_row();
                for (k, title) in ["To", "Extras", "Message"].iter().enumerate() {
                    ui.label(*title);
                    let label = if e.picks[k] == 0 { "none".to_string() } else { e.elements[k][e.picks[k] - 1].sig_text.clone() };
                    egui::ComboBox::from_id_salt(("msg_but_combo", k)).selected_text(label).width(200.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.picks[k], 0, "none");
                        for (i, d) in e.elements[k].iter().enumerate() {
                            ui.selectable_value(&mut e.picks[k], i + 1, &d.sig_text);
                        }
                    });
                    ui.end_row();
                }
            });
            if let Some(err) = &e.error {
                ui.colored_label(Color32::DARK_RED, err);
            }
            if e.confirm_delete {
                ui.horizontal(|ui| {
                    ui.label("Delete?");
                    yes = ui.button("OK").clicked();
                    no = ui.button("Cancel").clicked();
                });
            }
            ui.horizontal(|ui| {
                delete = ui.add(Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        let mut done = false;
        if no {
            e.confirm_delete = false;
        }
        if delete {
            if e.is_new {
                done = true;
            } else {
                e.confirm_delete = true;
            }
        }
        let s = &mut self.session;
        if yes {
            s.db.ensure_connected().map_err(|x| x.to_string())?;
            s.sig_but_delete(&e.def.clone()).map_err(|x| x.to_string())?;
            done = true;
        }
        if save {
            let pick = |k: usize| if e.picks[k] == 0 { 0 } else { e.elements[k][e.picks[k] - 1].sig_element_def_num };
            let (u, x, m) = (pick(0), pick(1), pick(2));
            s.db.ensure_connected().map_err(|x| x.to_string())?;
            match s.sig_but_save(&e.def.clone(), e.is_new, &e.text.clone(), &e.synch.clone(), u, x, m) {
                Ok(()) => done = true,
                Err(x) => e.error = Some(x.0),
            }
        }
        if done || cancel || !open {
            if !done {
                // FormSigButDefEdit's FormClosing signals however it closes.
                s.db.ensure_connected().map_err(|x| x.to_string())?;
                s.sig_messages_invalid().map_err(|x| x.to_string())?;
            }
            self.msg_buttons.but_edit = None;
            if let Some(mut st) = self.msg_buttons.buts.take() {
                self.msg_buts_fill(&mut st).map_err(|x| x.to_string())?;
                self.msg_buttons.buts = Some(st);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
impl ButSetup {
    pub(super) fn test_rows(&self) -> Vec<String> {
        self.rows.clone()
    }
}

#[cfg(test)]
impl Main {
    /// Opens the button window as a double-click on an empty slot does.
    pub(super) fn msg_buttons_test_edit(&mut self, def: SigButDef, is_new: bool) {
        let mut elements: [Vec<SigElementDef>; 3] = Default::default();
        for (k, t) in TYPES.iter().enumerate() {
            elements[k] = self.session.sig_element_sub_list(*t).unwrap();
        }
        self.msg_buttons.but_edit = Some(ButEdit { text: def.button_text.clone(), synch: def.synch_icon.to_string(), def, is_new, elements, picks: [0; 3], confirm_delete: false, error: None });
    }

    pub(super) fn msg_buttons_test_set_text(&mut self, text: &str) {
        if let Some(e) = &mut self.msg_buttons.but_edit {
            e.text = text.into();
        }
    }
}
