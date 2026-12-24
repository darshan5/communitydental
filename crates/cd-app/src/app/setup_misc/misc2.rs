//! Setup windows: Clearinghouses, Letters and Program Links.
use super::super::widgets;
use cd_core::grid::{cells, Grid};
use cd_core::setup_misc::clearinghouses::{create_folder, ChEdit, ClearinghousesWindow, CloseAsk, BRIDGES, FORMATS};
use cd_core::setup_misc::links::{LinkEdit, LinksWindow, PropEdit, TOOLBARS};
use cd_core::Session;
use cd_model::Letter;
use eframe::egui::{self, vec2, Button, TextEdit};

pub(crate) struct ChWin {
    pub(crate) w: ClearinghousesWindow,
    pub(crate) sel: Option<usize>,
}

pub(crate) struct ChEditWin {
    pub(crate) e: ChEdit,
    /// Folders still to ask about before the save goes on.
    pub(crate) folders: Vec<(&'static str, String)>,
}

pub(crate) struct LetWin {
    pub(crate) list: Vec<Letter>,
    pub(crate) sel: Option<usize>,
    pub(crate) preview: String,
}

pub(crate) struct LetEdit {
    pub(crate) letter: Letter,
    pub(crate) description: String,
    pub(crate) body: String,
}

pub(crate) struct LinksWin {
    pub(crate) w: LinksWindow,
    pub(crate) sel: Option<usize>,
}

pub(crate) struct LinkEditWin {
    pub(crate) e: LinkEdit,
    pub(crate) has_advertising: bool,
    pub(crate) prop_sel: Option<usize>,
}

/// A question with OK/Cancel (or Yes/No) and what OK does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ask {
    /// The list window's closing question; OK goes on from the step.
    ChClosing(CloseAsk),
    ChDelete,
    /// "… path does not exist. Attempt to create?" (Yes/No).
    ChCreate,
    /// "Not able to create folder ….  Continue anyway?"
    ChContinue(String),
    LetDelete,
    LinkDelete,
    LinkPathAndPlugin,
}

impl Ask {
    fn text(&self, st: &State) -> String {
        match self {
            Ask::ChClosing(a) => a.text.to_string(),
            Ask::ChDelete => "This clearinghouse will be deleted for all clinics.  Continue?".into(),
            Ask::ChCreate => {
                let name = st.ch_edit.as_ref().and_then(|e| e.folders.first()).map(|f| f.0).unwrap_or("");
                format!("{name} path does not exist. Attempt to create?")
            }
            Ask::ChContinue(t) => t.clone(),
            Ask::LetDelete => "Delete letter permanently for all patients?".into(),
            Ask::LinkDelete => "Delete this program link?".into(),
            Ask::LinkPathAndPlugin => "If both a path and a plug-in are specified, the path will be ignored.  Continue anyway?".into(),
        }
    }

    fn yes_no(&self) -> bool {
        matches!(self, Ask::ChCreate)
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) ch: Option<ChWin>,
    pub(crate) ch_edit: Option<ChEditWin>,
    pub(crate) letters: Option<LetWin>,
    pub(crate) let_edit: Option<LetEdit>,
    pub(crate) links: Option<LinksWin>,
    pub(crate) link_edit: Option<LinkEditWin>,
    pub(crate) prop_edit: Option<PropEdit>,
    pub(crate) notice: Option<String>,
    pub(crate) ask: Option<Ask>,
}

fn btn(ui: &mut egui::Ui, text: &str, w: f32) -> bool {
    ui.add(Button::new(text).min_size(vec2(w, 26.0))).clicked()
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, is_sel: impl Fn(usize) -> bool) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid_with(&mut child, id, g, is_sel)
}

fn window(title: &str, id: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).id(egui::Id::unique(id)).collapsible(false).resizable(false)
}

fn field(ui: &mut egui::Ui, label: &str, text: &mut String, enabled: bool, width: f32) {
    ui.label(label);
    ui.add_enabled(enabled, TextEdit::singleline(text).desired_width(width));
    ui.end_row();
}

/// The Setup menu's items.
pub(crate) fn menu(ui: &mut egui::Ui, st: &mut State, s: &mut Session, err: &mut Option<String>) {
    if ui.button("Clearinghouses").clicked() {
        ui.close();
        match s.clearinghouses_open() {
            Ok(w) => st.ch = Some(ChWin { w, sel: None }),
            Err(e) => *err = Some(e.0),
        }
    }
    if ui.button("Letters").clicked() {
        ui.close();
        match s.letters() {
            Ok(list) => st.letters = Some(LetWin { list, sel: None, preview: String::new() }),
            Err(e) => *err = Some(e.0),
        }
    }
    if ui.button("Program Links").clicked() {
        ui.close();
        match s.links_open() {
            Ok(w) => st.links = Some(LinksWin { w, sel: None }),
            Err(e) => *err = Some(e.0),
        }
    }
}

/// The windows, each frame.
pub(crate) fn show(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(m) = st.notice.clone() {
        egui::Modal::new(egui::Id::unique("sm2_notice")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(&m);
            if ui.button("OK").clicked() {
                st.notice = None;
            }
        });
        return;
    }
    if let Some(a) = st.ask.clone() {
        let mut answer = None;
        let text = a.text(st);
        egui::Modal::new(egui::Id::unique("sm2_ask")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(&text);
            ui.horizontal(|ui| {
                if ui.button(if a.yes_no() { "Yes" } else { "OK" }).clicked() {
                    answer = Some(true);
                }
                if ui.button(if a.yes_no() { "No" } else { "Cancel" }).clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            st.ask = None;
            answered(st, s, a, yes);
        }
        return;
    }
    show_ch(ctx, st, s);
    show_ch_edit(ctx, st, s);
    show_letters(ctx, st, s);
    show_let_edit(ctx, st, s);
    show_links(ctx, st, s);
    show_link_edit(ctx, st, s);
    show_prop_edit(ctx, st, s);
}

fn note<T>(st: &mut State, r: cd_core::Result<T>) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            st.notice = Some(e.0);
            None
        }
    }
}

fn answered(st: &mut State, s: &mut Session, a: Ask, yes: bool) {
    match a {
        Ask::ChClosing(c) => {
            if yes {
                ch_close_from(st, s, c.next);
            }
        }
        Ask::ChDelete => {
            if yes {
                if let (Some(w), Some(e)) = (&mut st.ch, &st.ch_edit) {
                    let r = s.clearinghouse_delete(&mut w.w, &e.e);
                    w.sel = None;
                    if note(st, r).is_some() {
                        st.ch_edit = None;
                    }
                }
            }
        }
        Ask::ChCreate => {
            let Some(e) = &mut st.ch_edit else { return };
            let (_, path) = e.folders.remove(0);
            if yes {
                match create_folder(&path) {
                    Ok(m) => st.notice = Some(m.into()),
                    Err(q) => {
                        st.ask = Some(Ask::ChContinue(q));
                        return;
                    }
                }
            }
            ch_save_go_on(st, s);
        }
        Ask::ChContinue(_) => {
            if yes {
                ch_save_go_on(st, s);
            }
        }
        Ask::LetDelete => {
            if yes {
                if let Some(w) = &mut st.letters {
                    if let Some(l) = w.sel.and_then(|i| w.list.get(i)).cloned() {
                        let r = s.letter_delete(&l);
                        note(st, r);
                        let r = s.letters();
                        if let (Some(list), Some(w)) = (note(st, r), &mut st.letters) {
                            w.list = list;
                            w.sel = None;
                        }
                    }
                }
            }
        }
        Ask::LinkDelete => {
            if yes {
                if let (Some(w), Some(e)) = (&mut st.links, &st.link_edit) {
                    let r = s.link_delete(&mut w.w, &e.e);
                    if note(st, r).is_some() {
                        st.link_edit = None;
                    }
                }
            }
        }
        Ask::LinkPathAndPlugin => {
            if yes {
                link_save(st, s);
            }
        }
    }
}

// ---------- Clearinghouses ----------

fn ch_close_from(st: &mut State, s: &mut Session, step: u8) {
    let Some(w) = &mut st.ch else { return };
    match s.clearinghouses_closing(&mut w.w, step) {
        Ok(Some(a)) => st.ask = Some(Ask::ChClosing(a)),
        Ok(None) => {
            st.ch = None;
            st.ch_edit = None;
            let r = s.clearinghouses_closed();
            note(st, r);
        }
        Err(e) => st.notice = Some(e.0),
    }
}

fn show_ch(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(c) = &mut st.ch else { return };
    let mut open = true;
    let mut close = false;
    let mut msg = None;
    let mut edit = None;
    let today = s.today();
    window("Clearinghouses", "sm2_ch").open(&mut open).show(ctx, |ui| {
        ui.label("(Clearinghouses get saved as they are changed)");
        let mut g = Grid::new("", &[("Description", 150.0), ("Export Path", 230.0), ("Format", 110.0), ("Is Default", 60.0), ("Payors", 80.0)]);
        for r in c.w.rows() {
            g.add(cells(r));
        }
        let r = grid_box(ui, "sm2_ch_g", &g, vec2(720.0, 300.0), |i| c.sel == Some(i));
        if let Some(i) = r.clicked {
            c.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            edit = Some(Some(i));
        }
        ui.horizontal(|ui| {
            if btn(ui, "Add", 80.0) {
                edit = Some(None);
            }
            ui.add_space(40.0);
            ui.label("Set Default:");
            let mut set = |ui: &mut egui::Ui, text: &str, which: u8| {
                if btn(ui, text, 80.0) {
                    let r = match which {
                        0 => s.clearinghouses_default_dental(&mut c.w, c.sel),
                        1 => s.clearinghouses_default_medical(&mut c.w, c.sel),
                        _ => s.clearinghouses_default_eligibility(&mut c.w, c.sel),
                    };
                    match r {
                        Ok(()) => c.sel = None, // the grid refills without a selection
                        Err(e) => msg = Some(e.0),
                    }
                }
            };
            set(ui, "Dental", 0);
            set(ui, "Medical", 1);
            set(ui, "Eligibility", 2);
        });
        ui.add_space(6.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label("Automatic Report Settings");
            ui.horizontal(|ui| {
                ui.label("Computer To Receive Reports Automatically");
                ui.add_enabled(!c.w.by_service, TextEdit::singleline(&mut c.w.report_computer).desired_width(180.0));
                if ui.add_enabled(!c.w.by_service, Button::new("This Computer")).clicked() {
                    c.w.report_computer = std::env::var("COMPUTERNAME").unwrap_or_default();
                }
            });
            ui.checkbox(&mut c.w.by_service, "Receive Reports by Service");
            ui.horizontal(|ui| {
                if ui.radio(!c.w.radio_time, "Receive at an interval").clicked() {
                    c.w.set_radio_time(false);
                }
                ui.add_enabled(!c.w.radio_time, TextEdit::singleline(&mut c.w.interval).desired_width(50.0));
                ui.add_enabled(!c.w.radio_time, egui::Label::new("minutes (5 to 60)"));
            });
            ui.horizontal(|ui| {
                if ui.radio(c.w.radio_time, "Receive at a set time").clicked() {
                    c.w.set_radio_time(true);
                }
                let r = ui.add_enabled(c.w.time.enabled, TextEdit::singleline(&mut c.w.time.text).desired_width(90.0));
                if r.changed() {
                    c.w.time.dirty = true;
                }
                if r.lost_focus() && c.w.time.dirty {
                    c.w.time.validate(today);
                }
                if c.w.time.error {
                    ui.colored_label(egui::Color32::RED, "!");
                }
            });
        });
        ui.horizontal(|ui| {
            ui.add_space(560.0);
            if btn(ui, "Save", 80.0) {
                if c.w.time.dirty {
                    c.w.time.validate(today);
                }
                match s.clearinghouses_save(&mut c.w, today) {
                    Ok(m) => {
                        msg = m;
                        close = true;
                    }
                    Err(e) => msg = Some(e.0),
                }
            }
        });
    });
    if msg.is_some() {
        st.notice = msg;
    }
    if let Some(row) = edit {
        let r = s.clearinghouse_edit(&c.w, row);
        if let Some(e) = note(st, r) {
            st.ch_edit = Some(ChEditWin { e, folders: vec![] });
        }
    }
    if (!open || close) && st.ch_edit.is_none() {
        ch_close_from(st, s, 0);
    }
}

/// After the folder questions: the save itself.
fn ch_save_go_on(st: &mut State, s: &mut Session) {
    let Some(ew) = &mut st.ch_edit else { return };
    if !ew.folders.is_empty() {
        st.ask = Some(Ask::ChCreate);
        return;
    }
    let Some(w) = &mut st.ch else { return };
    match s.clearinghouse_save(&mut w.w, &mut ew.e) {
        Ok(m) => {
            if m.is_some() {
                st.notice = m;
            }
            st.ch_edit = None;
        }
        Err(e) => st.notice = Some(e.0),
    }
}

fn show_ch_edit(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(ew) = &mut st.ch_edit else { return };
    let e = &mut ew.e;
    let mut open = true;
    let (mut save, mut cancel, mut delete) = (false, false, false);
    window("Edit Clearinghouse or Direct Carrier", "sm2_che").open(&mut open).max_height(ctx.content_rect().height() - 60.0).show(ctx, |ui| {
        ui.weak("Not all values are required by each clearinghouse / carrier.");
        egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 170.0).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    egui::Grid::new("sm2_che_a").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
                        field(ui, "Description", &mut e.description, true, 220.0);
                        ui.label("Format");
                        let ftext = FORMATS.get(e.format.max(0) as usize).filter(|_| e.format >= 0).copied().unwrap_or("");
                        egui::ComboBox::from_id_salt("sm2_che_fmt").selected_text(ftext).width(220.0).show_ui(ui, |ui| {
                            for (i, f) in FORMATS.iter().enumerate() {
                                ui.selectable_value(&mut e.format, i as i64, *f);
                            }
                        });
                        ui.end_row();
                        ui.label("Comm Bridge");
                        let btext = BRIDGES.get(e.bridge.max(0) as usize).filter(|_| e.bridge >= 0).copied().unwrap_or("");
                        let mut pick = None;
                        egui::ComboBox::from_id_salt("sm2_che_br").selected_text(btext).width(220.0).show_ui(ui, |ui| {
                            for (i, b) in BRIDGES.iter().enumerate() {
                                if ui.selectable_label(e.bridge == i as i64, *b).clicked() {
                                    pick = Some(i as i64);
                                }
                            }
                        });
                        if let Some(b) = pick {
                            e.set_bridge(b);
                        }
                        ui.end_row();
                        field(ui, "Claim Export Path", &mut e.export_path, true, 220.0);
                        ui.label("");
                        ui.add_enabled(e.claim_export_enabled, egui::Checkbox::new(&mut e.claim_export, "Use Claim Export Path"));
                        ui.end_row();
                        field(ui, "Report Path", &mut e.response_path, true, 220.0);
                        ui.label("ERAs");
                        ui.add_enabled_ui(e.era_enabled, |ui| {
                            ui.vertical(|ui| {
                                for i in 0..e.era_items.len() {
                                    let t = e.era_items[i].1.clone();
                                    if ui.selectable_label(e.era_sel == Some(i), t).clicked() {
                                        e.era_sel = Some(i);
                                    }
                                }
                            });
                        });
                        ui.end_row();
                        ui.label("");
                        let mut att = e.attach_send;
                        if ui.add_enabled(e.attach_send_enabled, egui::Checkbox::new(&mut att, "Allow sending attachments")).changed() {
                            e.set_attach_send(att);
                        }
                        ui.end_row();
                        if e.save_attachments_visible {
                            ui.label("");
                            ui.checkbox(&mut e.save_attachments, "Save Attachments to Imaging Module");
                            ui.end_row();
                        }
                        if e.save_dxc_soap_visible {
                            ui.label("");
                            ui.checkbox(&mut e.save_dxc_soap, "Save DXC Transmissions (Troubleshooting Only)");
                            ui.end_row();
                        }
                        ui.label("Payors");
                        ui.add(TextEdit::multiline(&mut e.payors).desired_width(220.0).desired_rows(3));
                        ui.end_row();
                        field(ui, "Login ID", &mut e.login_id, true, 220.0);
                        ui.label("Password");
                        let mut p = if e.hq.password.is_empty() { String::new() } else { "********".into() };
                        ui.add_enabled(false, TextEdit::singleline(&mut p).desired_width(220.0))
                            .on_disabled_hover_text("Stored encrypted by the other program; it can't be changed here.");
                        ui.end_row();
                        field(ui, "Location ID", &mut e.location_id, true, 220.0);
                        let label = e.client_program_label();
                        field(ui, label, &mut e.client_program, true, 220.0);
                    });
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    egui::Grid::new("sm2_che_b").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
                        field(ui, "Authorization Information (ISA02)", &mut e.isa02, true, 120.0);
                        field(ui, "Security Information (ISA04)", &mut e.isa04, true, 120.0);
                        field(ui, "Sender ID Qualifier (ISA05)", &mut e.isa05, true, 120.0);
                        field(ui, "Receiver ID Qualifier (ISA07)", &mut e.isa07, true, 120.0);
                        field(ui, "Clearinghouse ID (ISA08)", &mut e.isa08, true, 120.0);
                        field(ui, "Test or Production (ISA15)", &mut e.isa15, true, 120.0);
                        field(ui, "GS03", &mut e.gs03, true, 120.0);
                        field(ui, "Data Element Separator", &mut e.separator_data, true, 120.0);
                        field(ui, "Component Element Separator (ISA16)", &mut e.isa16, true, 120.0);
                        field(ui, "Segment Terminator", &mut e.separator_segment, true, 120.0);
                    });
                    ui.add_space(6.0);
                    if ui.radio(!e.sender_below, "This software is the \"sender\" (use this for Emdeon)").clicked() {
                        e.set_sender_below(false);
                    }
                    if ui.radio(e.sender_below, "The information below identifies the sender (much more common)").clicked() {
                        e.set_sender_below(true);
                    }
                    egui::Grid::new("sm2_che_c").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
                        field(ui, "Tax ID Number", &mut e.sender_tin, true, 160.0);
                        field(ui, "Name", &mut e.sender_name, true, 160.0);
                        field(ui, "Telephone Number", &mut e.sender_telephone, true, 160.0);
                    });
                });
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            if btn(ui, "Delete", 80.0) {
                delete = true;
            }
            ui.add_space(420.0);
            if btn(ui, "Save", 80.0) {
                save = true;
            }
            if btn(ui, "Cancel", 80.0) {
                cancel = true;
            }
        });
    });
    if delete {
        st.ask = Some(Ask::ChDelete);
    } else if save {
        match ew.e.validate() {
            Err(x) => st.notice = Some(x.0),
            Ok(()) => {
                ew.folders = ew.e.missing_folders();
                ch_save_go_on(st, s);
            }
        }
    } else if cancel || !open {
        st.ch_edit = None;
    }
}

// ---------- Letters ----------

fn show_letters(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = &mut st.letters else { return };
    let mut open = true;
    let mut close = false;
    let mut msg = None;
    let mut ask = None;
    let mut edit = None;
    let today = s.today();
    window("Letters", "sm2_let").open(&mut open).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label("Letters");
                egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(200))).corner_radius(6).inner_margin(4).show(ui, |ui| {
                    ui.set_min_size(vec2(200.0, 380.0));
                    egui::ScrollArea::vertical().id_salt("sm2_let_l").max_height(380.0).show(ui, |ui| {
                        for i in 0..w.list.len() {
                            if ui.selectable_label(w.sel == Some(i), &w.list[i].description).clicked() {
                                w.sel = Some(i);
                                let l = w.list[i].clone();
                                match s.letter_preview(&l, today) {
                                    Ok(p) => w.preview = p,
                                    Err(e) => msg = Some(e.0),
                                }
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if btn(ui, "Add", 60.0) {
                        edit = Some(Letter::default());
                    }
                    if btn(ui, "Edit", 60.0) {
                        match w.sel.and_then(|i| w.list.get(i)) {
                            Some(l) => edit = Some(l.clone()),
                            None => msg = Some("Please select an item first.".into()),
                        }
                    }
                    if btn(ui, "Delete", 60.0) {
                        if w.sel.is_none() {
                            msg = Some("Please select an item first.".into());
                        } else {
                            ask = Some(Ask::LetDelete);
                        }
                    }
                });
            });
            egui::ScrollArea::vertical().id_salt("sm2_let_p").max_height(420.0).show(ui, |ui| {
                let mut p = w.preview.replace("\r\n", "\n");
                ui.add(TextEdit::multiline(&mut p).desired_width(460.0).desired_rows(24).interactive(false));
            });
        });
        ui.horizontal(|ui| {
            ui.add_space(600.0);
            if btn(ui, "Close", 80.0) {
                close = true;
            }
        });
    });
    if msg.is_some() {
        st.notice = msg;
    }
    if ask.is_some() {
        st.ask = ask;
    }
    if let Some(l) = edit {
        st.let_edit = Some(LetEdit { description: l.description.clone(), body: l.body_text.replace("\r\n", "\n"), letter: l });
    }
    if !open || close {
        st.letters = None;
    }
}

fn show_let_edit(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(e) = &mut st.let_edit else { return };
    let mut open = true;
    let (mut save, mut cancel) = (false, false);
    window("Edit Letter", "sm2_lete").open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Description");
            ui.add(TextEdit::singleline(&mut e.description).desired_width(300.0));
        });
        ui.label("Body of Letter (do not include the address, greeting, or closing)");
        ui.add(TextEdit::multiline(&mut e.body).desired_width(520.0).desired_rows(16));
        ui.horizontal(|ui| {
            ui.add_space(340.0);
            save = btn(ui, "Save", 80.0);
            cancel = btn(ui, "Cancel", 80.0);
        });
    });
    if save {
        let body = e.body.replace("\r\n", "\n").replace('\n', "\r\n");
        let (d, mut l) = (e.description.clone(), e.letter.clone());
        let r = s.letter_save(&mut l, &d, &body);
        if note(st, r).is_some() {
            st.let_edit = None;
            let r = s.letters();
            if let (Some(list), Some(w)) = (note(st, r), &mut st.letters) {
                w.list = list;
                w.sel = None;
            }
        }
    } else if cancel || !open {
        st.let_edit = None;
    }
}

// ---------- Program Links ----------

fn show_links(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = &mut st.links else { return };
    let mut open = true;
    let mut close = false;
    let mut edit = None;
    window("Program Links", "sm2_pl").open(&mut open).show(ctx, |ui| {
        let mut g = Grid::new("", &[("Enabled", 55.0), ("Description", 260.0)]);
        for (i, r) in w.w.rows().into_iter().enumerate() {
            let row = g.add(cells(r));
            if w.w.programs[i].enabled {
                row.back_color = Some(0xE6FFEE);
            }
        }
        let h = (ctx.content_rect().height() - 180.0).clamp(200.0, 520.0);
        let r = grid_box(ui, "sm2_pl_g", &g, vec2(360.0, h), |i| w.sel == Some(i));
        if let Some(i) = r.clicked {
            w.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            edit = Some(Some(i));
        }
        ui.horizontal(|ui| {
            if btn(ui, "Add", 80.0) {
                edit = Some(None);
            }
            ui.add_space(180.0);
            if btn(ui, "Close", 80.0) {
                close = true;
            }
        });
    });
    if let Some(row) = edit {
        let r = s.link_edit(&w.w, row);
        if let Some(e) = note(st, r) {
            let r = s.link_has_advertising(&e);
            let has_advertising = note(st, r).unwrap_or(false);
            st.link_edit = Some(LinkEditWin { e, has_advertising, prop_sel: None });
        }
    }
    if (!open || close) && st.link_edit.is_none() {
        let w = st.links.take().unwrap();
        let r = s.links_close(&w.w);
        note(st, r);
    }
}

fn link_save(st: &mut State, s: &mut Session) {
    let (Some(w), Some(ew)) = (&mut st.links, &mut st.link_edit) else { return };
    match s.link_save(&mut w.w, &mut ew.e) {
        Ok(()) => st.link_edit = None,
        Err(e) => st.notice = Some(e.0),
    }
}

fn show_link_edit(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(ew) = &mut st.link_edit else { return };
    let e = &mut ew.e;
    let mut open = true;
    let (mut save, mut cancel, mut delete, mut prop) = (false, false, false, None);
    let (mut import, mut clear, mut hide) = (false, false, None);
    let mut msg = None;
    window("Program Link", "sm2_ple").open(&mut open).max_height(ctx.content_rect().height() - 60.0).show(ctx, |ui| {
        egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 170.0).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    egui::Grid::new("sm2_ple_a").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
                        let mut name = e.prog_name.clone();
                        field(ui, "Internal Name", &mut name, false, 240.0);
                        field(ui, "Description", &mut e.prog_desc, true, 240.0);
                        ui.label("");
                        let mut on = e.enabled;
                        if ui.checkbox(&mut on, "Enabled").changed() {
                            e.set_enabled(on, ew.has_advertising);
                        }
                        ui.end_row();
                        if e.hide_buttons_visible {
                            ui.label("");
                            let mut h = e.hide_buttons;
                            if ui.checkbox(&mut h, "Hide Unused Button").changed() {
                                hide = Some(h);
                            }
                            ui.end_row();
                        }
                        field(ui, "Path of file to open", &mut e.path, true, 240.0);
                        field(ui, "Local path override.  Usually left blank.", &mut e.path_override, true, 240.0);
                        field(ui, "Optional command line arguments", &mut e.command_line, true, 240.0);
                        field(ui, "Plug-in dll name", &mut e.plugin_dll, true, 240.0);
                        ui.label("Notes");
                        ui.add(TextEdit::multiline(&mut e.note).desired_width(240.0).desired_rows(4));
                        ui.end_row();
                    });
                    ui.add_space(4.0);
                    let mut g = Grid::new("", &[("Property", 260.0), ("Value", 130.0)]);
                    for r in e.prop_rows() {
                        g.add(cells(r));
                    }
                    let r = grid_box(ui, "sm2_ple_g", &g, vec2(420.0, 180.0), |i| ew.prop_sel == Some(i));
                    if let Some(i) = r.clicked {
                        ew.prop_sel = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        prop = Some(i);
                    }
                    ui.add_enabled(false, Button::new("Output File")).on_disabled_hover_text("Not built yet in this program.");
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.label("Button Settings");
                        ui.label("Add a button to these toolbars");
                        ui.add_enabled_ui(e.toolbars_enabled, |ui| {
                            for (i, t) in TOOLBARS.iter().enumerate() {
                                ui.checkbox(&mut e.toolbars[i], *t);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Text on button");
                            ui.add(TextEdit::singleline(&mut e.button_text).desired_width(120.0));
                        });
                        ui.label("Button Image (22x22)");
                        ui.horizontal(|ui| {
                            ui.label(if e.button_image.is_empty() { "(none)" } else { "(image set)" });
                            import = btn(ui, "Import", 60.0);
                            clear = btn(ui, "Clear", 60.0);
                        });
                    });
                });
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(e.delete_enabled, Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked() {
                delete = true;
            }
            ui.add_space(440.0);
            save = btn(ui, "Save", 80.0);
            cancel = btn(ui, "Cancel", 80.0);
        });
    });
    if let Some(h) = hide {
        if let Err(x) = s.link_set_hide_buttons(e, h) {
            msg = Some(x.0);
        }
    }
    if clear {
        e.button_image.clear();
    }
    if import {
        if let Some(path) = rfd::FileDialog::new().set_title("Import").pick_file() {
            match std::fs::read(&path).ok().and_then(|b| image::load_from_memory(&b).ok()) {
                None => msg = Some("Error loading file.".into()),
                Some(img) if img.width() != 22 || img.height() != 22 => {
                    msg = Some(format!("Required image dimensions are 22x22.\r\nSelected image dimensions are: {}x{}", img.width(), img.height()))
                }
                Some(img) => {
                    let mut png = vec![];
                    if img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok() {
                        e.button_image = cd_core::setup_misc::links::image_text(&png);
                    }
                }
            }
        }
    }
    if let Some(i) = prop {
        match s.link_prop_edit(e, i) {
            Ok(p) => st.prop_edit = Some(p),
            Err(x) => msg = Some(x.0),
        }
    }
    if msg.is_some() {
        st.notice = msg;
    }
    if delete {
        match s.link_delete_check(&ew.e) {
            Ok(()) => st.ask = Some(Ask::LinkDelete),
            Err(x) => st.notice = Some(x.0),
        }
    } else if save {
        match s.link_save_check(&ew.e) {
            Ok(true) => st.ask = Some(Ask::LinkPathAndPlugin),
            Ok(false) => link_save(st, s),
            Err(x) => st.notice = Some(x.0),
        }
    } else if cancel || !open {
        let ew = st.link_edit.take().unwrap();
        if let Some(w) = &mut st.links {
            let r = s.link_cancel(&mut w.w, &ew.e);
            note(st, r);
        }
    }
}

fn show_prop_edit(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(pe) = &mut st.prop_edit else { return };
    let mut open = true;
    let (mut save, mut cancel) = (false, false);
    window("Edit Program Property", "sm2_pp").open(&mut open).show(ctx, |ui| {
        egui::Grid::new("sm2_pp_g").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
            let mut d = pe.prop.property_desc.clone();
            field(ui, "Property", &mut d, false, 320.0);
            field(ui, "Value", &mut pe.value, true, 320.0);
        });
        ui.horizontal(|ui| {
            ui.add_space(230.0);
            save = btn(ui, "Save", 80.0);
            cancel = btn(ui, "Cancel", 80.0);
        });
    });
    if save {
        let pe = st.prop_edit.take().unwrap();
        if let Some(ew) = &mut st.link_edit {
            let r = s.link_prop_save(&mut ew.e, &pe);
            note(st, r);
        }
    } else if cancel || !open {
        st.prop_edit = None;
    }
}
