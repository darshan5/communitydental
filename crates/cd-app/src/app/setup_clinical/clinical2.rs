//! Setup > Auto Codes (list, auto code window, item window), Setup > Procedure Buttons (categories, buttons,
//! button window with a procedure code picker) and Setup > Auto Notes (the tree with drag to move, the note window,
//! the prompt window and its response picker).
use super::super::shell::Main;
use super::super::widgets;
use super::super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_clinical::{
    button_image_bytes, button_image_text, insert_note_response, move_option_line, AutoCodeEdit, AutoCodeList, AutoItemEdit, AutoNoteControlEdit, AutoNoteEdit,
    AutoNotesWin, NoteKey, NoteNode, ProcButtonEdit, ProcButtonsWin, AUTO_CONDITIONS, AUTO_NOTE_CONTROL_TYPES,
};
use cd_core::Session;
use cd_model::AutoNote;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    NoteDelete,
    ControlDelete,
    Move(NoteKey, Option<NoteKey>),
}

/// Who the procedure code picker is for.
#[derive(Clone, Copy, PartialEq)]
enum PickFor {
    AutoItem,
    Button,
}

struct Picker {
    search: String,
    rows: Vec<cd_core::proc_edit::CodeRow>,
    sel: Option<usize>,
    for_: PickFor,
}

struct AcList {
    v: AutoCodeList,
    sel: Option<usize>,
}

struct AcEdit {
    e: AutoCodeEdit,
    rows: Vec<Vec<String>>,
    sel: Option<usize>,
}

struct PbWin {
    w: ProcButtonsWin,
    sel: Option<usize>,
}

struct PbEdit {
    e: ProcButtonEdit,
    code_sel: Option<usize>,
    texture: Option<egui::TextureHandle>,
}

struct AnWin {
    w: AutoNotesWin,
    sel: Option<NoteKey>,
    collapse: bool,
}

struct AnEdit {
    e: AutoNoteEdit,
    prompt_sel: Option<usize>,
    cursor: usize,
}

struct CtrlEdit {
    c: AutoNoteControlEdit,
    cursor: usize,
    select: Option<(usize, usize)>,
}

struct RespPicker {
    text: String,
    notes: Vec<AutoNote>,
    sel: Option<usize>,
}

#[derive(Default)]
pub(in super::super) struct State {
    ac_list: Option<AcList>,
    ac_edit: Option<AcEdit>,
    ac_item: Option<AutoItemEdit>,
    pb: Option<PbWin>,
    pb_edit: Option<PbEdit>,
    picker: Option<Picker>,
    an: Option<AnWin>,
    an_edit: Option<AnEdit>,
    ctrl: Option<CtrlEdit>,
    resp: Option<RespPicker>,
    ask: Option<Ask>,
    notice: Option<String>,
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, sel: Option<usize>) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid(&mut child, id, g, sel)
}

fn big(text: &str) -> Button<'_> {
    Button::new(text).min_size(vec2(80.0, 26.0))
}

/// A plain list box: returns (clicked, double-clicked) rows.
fn list_box(ui: &mut egui::Ui, id: &str, items: &[String], size: egui::Vec2, is_sel: impl Fn(usize) -> bool) -> (Option<usize>, Option<usize>) {
    let mut out = (None, None);
    egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::GRAY)).inner_margin(4).show(ui, |ui| {
        ui.set_min_size(size);
        ui.set_max_size(size);
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            for (i, t) in items.iter().enumerate() {
                let r = ui.add_sized([size.x - 16.0, 18.0], Button::selectable(is_sel(i), t.as_str()));
                if r.double_clicked() {
                    out.1 = Some(i);
                } else if r.clicked() {
                    out.0 = Some(i);
                }
            }
        });
    });
    out
}

fn ac_refresh(s: &mut Session, e: &mut AcEdit) -> Outcome<()> {
    e.rows = s.autocode_rows(&e.e).map_err(|x| x.0)?;
    if e.sel.is_some_and(|i| i >= e.rows.len()) {
        e.sel = None;
    }
    Ok(())
}

impl Main {
    pub(in super::super) fn setup_clinical2_menu(&mut self, ui: &mut egui::Ui) {
        let st = &mut self.setup_clinical.clinical2;
        let s = &mut self.session;
        if ui.button("Auto Codes").clicked() {
            ui.close();
            match s.autocodes_open() {
                Ok(v) => st.ac_list = Some(AcList { v, sel: None }),
                Err(e) => self.info = Some(e.0),
            }
        }
        if ui.button("Auto Notes").clicked() {
            ui.close();
            match s.autonotes_open() {
                Ok(w) => st.an = Some(AnWin { w, sel: None, collapse: false }),
                Err(e) => self.info = Some(e.0),
            }
        }
        if ui.button("Procedure Buttons").clicked() {
            ui.close();
            match s.procbuttons_open() {
                Ok(w) => st.pb = Some(PbWin { w, sel: None }),
                Err(e) => self.info = Some(e.0),
            }
        }
    }

    pub(in super::super) fn setup_clinical2_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.setup_clinical.clinical2;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("c2_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(m.replace("\r\n", "\n"));
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let text = match a {
                Ask::NoteDelete => match st.an_edit.as_ref() {
                    Some(e) => s.autonote_delete_question(&e.e).map_err(|x| x.0)?.to_string(),
                    None => String::new(),
                },
                Ask::ControlDelete => "Completely delete this prompt?  It will not be available from any AutoNote.".into(),
                Ask::Move(src, dest) => match st.an.as_ref() {
                    Some(w) => s.autonotes_drop_question(&w.w, src, dest).map_err(|x| x.0)?.unwrap_or_default(),
                    None => String::new(),
                },
            };
            let (yes, no) = if matches!(a, Ask::Move(..)) { ("Yes", "No") } else { ("OK", "Cancel") };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("c2_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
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
            if let Some(y) = answer {
                st.ask = None;
                if y {
                    if let Err(e) = Self::c2_answer(s, st, a) {
                        st.notice = Some(e);
                    }
                }
            }
            return Ok(());
        }
        if st.picker.is_some() {
            return Self::picker_show(s, st, ctx);
        }
        if st.resp.is_some() {
            return Self::resp_show(st, ctx);
        }
        if st.ctrl.is_some() {
            return Self::ctrl_show(s, st, ctx);
        }
        if st.an_edit.is_some() {
            return Self::an_edit_show(s, st, ctx);
        }
        if st.ac_item.is_some() {
            return Self::ac_item_show(s, st, ctx);
        }
        if st.ac_edit.is_some() {
            return Self::ac_edit_show(s, st, ctx);
        }
        if st.pb_edit.is_some() {
            return Self::pb_edit_show(s, st, ctx);
        }
        if st.ac_list.is_some() {
            Self::ac_list_show(s, st, ctx)?;
        }
        if st.pb.is_some() {
            Self::pb_show(s, st, ctx)?;
        }
        if st.an.is_some() {
            Self::an_show(s, st, ctx)?;
        }
        Ok(())
    }

    fn c2_answer(s: &mut Session, st: &mut State, a: Ask) -> Outcome<()> {
        match a {
            Ask::NoteDelete => {
                let e = st.an_edit.take().unwrap();
                if s.autonote_delete(&e.e).map_err(|x| x.0)? {
                    if let Some(w) = &mut st.an {
                        s.autonotes_fill(&mut w.w).map_err(|x| x.0)?;
                    }
                }
            }
            Ask::ControlDelete => {
                let c = st.ctrl.take().unwrap();
                s.autonote_control_delete(&c.c).map_err(|x| x.0)?;
                if !c.c.is_new {
                    if let Some(e) = &mut st.an_edit {
                        s.autonote_fill(&mut e.e).map_err(|x| x.0)?;
                    }
                }
            }
            Ask::Move(src, dest) => {
                if let Some(w) = &mut st.an {
                    s.autonotes_drop(&mut w.w, src, dest).map_err(|x| x.0)?;
                }
            }
        }
        Ok(())
    }

    fn picker_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let p = st.picker.as_mut().unwrap();
        let (mut ok, mut cancel, mut refill) = (false, false, false);
        let mut open = true;
        egui::Window::new("Procedure Codes").id(egui::Id::unique("c2_picker")).collapsible(false).max_size([760.0, 600.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Search");
                refill = ui.add(TextEdit::singleline(&mut p.search).desired_width(220.0)).changed();
            });
            let mut g = Grid::new("", &[("Category", 110.0), ("Description", 250.0), ("Abbr", 90.0), ("Code", 70.0), ("Fee", 60.0)]);
            for r in &p.rows {
                g.add(cells([r.category.clone(), r.descript.clone(), r.abbr.clone(), r.proc_code.clone(), r.fee.clone()]));
            }
            let r = grid_box(ui, "c2_picker_g", &g, vec2(700.0, 420.0), p.sel);
            if let Some(i) = r.clicked {
                p.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                p.sel = Some(i);
                ok = true;
            }
            ui.horizontal(|ui| {
                ok |= ui.add(big("OK")).clicked();
                cancel = ui.add(big("Cancel")).clicked();
            });
        });
        if refill {
            p.rows = s.code_picker(&p.search.clone()).map_err(|e| e.0)?;
            p.sel = None;
        }
        let picked = if ok { p.sel.and_then(|i| p.rows.get(i)).map(|r| r.code_num) } else { None };
        if ok && picked.is_none() {
            return Ok(());
        }
        if !(ok || cancel || !open) {
            return Ok(());
        }
        let for_ = p.for_;
        st.picker = None;
        match for_ {
            PickFor::AutoItem => {
                if let Some(it) = &mut st.ac_item {
                    if let Err(e) = s.autoitem_change(it, picked) {
                        st.notice = Some(e.0);
                    }
                }
            }
            PickFor::Button => {
                if let (Some(n), Some(e)) = (picked, &mut st.pb_edit) {
                    s.procbutton_add_code(&mut e.e, n).map_err(|e| e.0)?;
                }
            }
        }
        Ok(())
    }

    fn open_picker(s: &mut Session, st: &mut State, for_: PickFor) -> Outcome<()> {
        let rows = s.code_picker("").map_err(|e| e.0)?;
        st.picker = Some(Picker { search: String::new(), rows, sel: None, for_ });
        Ok(())
    }

    // ------------------------------------------------------------ Auto Codes

    fn ac_list_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let l = st.ac_list.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut del, mut close) = (false, false, false);
        let mut dbl = None;
        egui::Window::new("Auto Codes").id(egui::Id::unique("c2_aclist")).collapsible(false).resizable(false).max_size([320.0, 560.0]).open(&mut open).show(ctx, |ui| {
            let rows = l.v.rows();
            let (c, d) = list_box(ui, "c2_aclist_l", &rows, vec2(200.0, 330.0), |i| l.sel == Some(i));
            if let Some(i) = c {
                l.sel = Some(i);
            }
            if let Some(i) = d {
                l.sel = Some(i);
                dbl = Some(i);
            }
            ui.horizontal(|ui| {
                add = ui.add(big("Add")).clicked();
                del = ui.add(big("Delete")).clicked();
            });
            ui.separator();
            close = ui.add(big("Close")).clicked();
        });
        if del {
            let sel = l.sel;
            if let Err(e) = s.autocodes_delete(&mut l.v, sel) {
                st.notice = Some(e.0);
            }
            l.sel = None;
        }
        if add || dbl.is_some() {
            let num = dbl.map(|i| l.v.codes[i].auto_code_num);
            l.v.changed = true;
            match s.autocode_open(num) {
                Ok(e) => {
                    let mut a = AcEdit { e, rows: vec![], sel: None };
                    ac_refresh(s, &mut a)?;
                    st.ac_edit = Some(a);
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        if close || !open {
            let l = st.ac_list.take().unwrap();
            s.autocodes_close(&l.v).map_err(|e| e.0)?;
        }
        Ok(())
    }

    fn ac_edit_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let a = st.ac_edit.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut del, mut save, mut cancel) = (false, false, false, false);
        let mut dbl = None;
        let title = if a.e.is_new { "Add Auto Code" } else { "Edit Auto Code" };
        egui::Window::new(title).id(egui::Id::unique("c2_acedit")).collapsible(false).resizable(false).max_size([820.0, 640.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut a.e.description).desired_width(240.0));
                ui.checkbox(&mut a.e.hidden, "Hidden");
            });
            ui.checkbox(&mut a.e.less_intrusive, "Do not check codes in the procedure edit window, but only use this auto code for procedure buttons.");
            ui.label("Items are saved as they are changed.\nThe Save button is for the 3 fields at the top.");
            ui.label("You may have duplicate codes  in the following list.");
            let mut g = Grid::new("", &[("Code", 100.0), ("Description", 200.0), ("Conditions", 400.0)]);
            for r in &a.rows {
                g.add(cells(r.clone()));
            }
            let r = grid_box(ui, "c2_acedit_g", &g, vec2(760.0, 330.0), a.sel);
            if let Some(i) = r.clicked {
                a.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                a.sel = Some(i);
                dbl = Some(i);
            }
            ui.horizontal(|ui| {
                add = ui.add(big("Add")).clicked();
                del = ui.add(big("Delete")).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(big("Cancel")).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if del {
            if let Err(e) = s.autocode_item_delete(&mut a.e, a.sel) {
                st.notice = Some(e.0);
            }
            ac_refresh(s, a)?;
            return Ok(());
        }
        if add || dbl.is_some() {
            match s.autoitem_open(&a.e, dbl) {
                Ok(it) => st.ac_item = Some(it),
                Err(e) => st.notice = Some(e.0),
            }
            return Ok(());
        }
        let mut closing = None;
        if save {
            match s.autocode_save(&mut a.e) {
                Ok(()) => closing = Some(true),
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            closing = Some(false);
        }
        if let Some(saved) = closing {
            match s.autocode_closing(&mut a.e, saved) {
                Ok(()) => {
                    st.ac_edit = None;
                    if let Some(l) = &mut st.ac_list {
                        s.autocodes_refill(&mut l.v).map_err(|e| e.0)?;
                    }
                }
                Err(e) => {
                    ac_refresh(s, a)?;
                    st.notice = Some(e.0);
                }
            }
        }
        Ok(())
    }

    fn ac_item_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let it = st.ac_item.as_mut().unwrap();
        let mut open = true;
        let (mut change, mut save, mut cancel) = (false, false, false);
        let title = if it.is_new { "Add Auto Code Item" } else { "Edit Auto Code Item" };
        egui::Window::new(title).id(egui::Id::unique("c2_acitem")).collapsible(false).resizable(false).max_size([460.0, 600.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Code");
                let mut c = it.code.clone();
                ui.add_enabled(false, TextEdit::singleline(&mut c).desired_width(100.0));
                change = ui.button("Change").clicked();
            });
            ui.label("Conditions");
            egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::GRAY)).inner_margin(4).show(ui, |ui| {
                ui.set_width(220.0);
                egui::ScrollArea::vertical().id_salt("c2_acitem_l").max_height(360.0).show(ui, |ui| {
                    for (i, n) in AUTO_CONDITIONS.iter().enumerate() {
                        let on = it.conds[i];
                        if ui.add_sized([200.0, 18.0], Button::selectable(on, *n)).clicked() {
                            it.conds[i] = !on;
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(big("Cancel")).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if change {
            return Self::open_picker(s, st, PickFor::AutoItem);
        }
        if save {
            let a = st.ac_edit.as_mut().unwrap();
            match s.autoitem_save(&mut a.e, it) {
                Ok(()) => {
                    st.ac_item = None;
                    ac_refresh(s, a)?;
                }
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            st.ac_item = None;
        }
        Ok(())
    }

    // ------------------------------------------------------------ Procedure Buttons

    fn pb_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let p = st.pb.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut del, mut up, mut down, mut close) = (false, false, false, false, false);
        let mut cat_click = None;
        let mut dbl = None;
        egui::Window::new("Setup Procedure Buttons").id(egui::Id::unique("c2_pb")).collapsible(false).resizable(false).max_size([640.0, 600.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label("Button Categories");
                    let (c, _) = list_box(ui, "c2_pb_cats", &p.w.categories, vec2(170.0, 300.0), |i| p.w.cat_index == i);
                    cat_click = c;
                    ui.add_enabled(false, Button::new("Edit Categories"))
                        .on_disabled_hover_text("Edit the categories in Setup > Definitions > Proc Button Categories.");
                });
                ui.vertical(|ui| {
                    if p.w.cat_index == 0 {
                        ui.label("Quick Buttons");
                        egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::GRAY)).inner_margin(4).show(ui, |ui| {
                            ui.set_min_size(vec2(330.0, 300.0));
                            ui.set_max_size(vec2(330.0, 300.0));
                            egui::ScrollArea::vertical().id_salt("c2_pb_quick").show(ui, |ui| {
                                let mut rows: Vec<i32> = p.w.quick.iter().map(|q| q.y_pos).collect();
                                rows.dedup();
                                for y in rows {
                                    ui.horizontal_wrapped(|ui| {
                                        for q in p.w.quick.iter().filter(|q| q.y_pos == y) {
                                            if q.is_label {
                                                ui.label(RichText::new(&q.description).strong());
                                            } else {
                                                ui.add_enabled(false, Button::new(&q.description));
                                            }
                                        }
                                    });
                                }
                            });
                        });
                        ui.label("The Quick Buttons category allows custom placement of buttons and labels.");
                        ui.weak("Editing quick buttons is not built yet.");
                    } else {
                        ui.label("Buttons for the selected category");
                        let names: Vec<String> = p.w.buttons.iter().map(|b| b.description.clone()).collect();
                        let (c, d) = list_box(ui, "c2_pb_btns", &names, vec2(330.0, 300.0), |i| p.sel == Some(i));
                        if let Some(i) = c {
                            p.sel = Some(i);
                        }
                        if let Some(i) = d {
                            p.sel = Some(i);
                            dbl = Some(i);
                        }
                        ui.horizontal(|ui| {
                            add = ui.add(big("Add")).clicked();
                            del = ui.add(big("Delete")).clicked();
                            up = ui.add(big("Up")).clicked();
                            down = ui.add(big("Down")).clicked();
                        });
                    }
                });
            });
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(big("Close")).clicked();
            });
        });
        if let Some(i) = cat_click {
            p.sel = None;
            s.procbuttons_select_cat(&mut p.w, i).map_err(|e| e.0)?;
        }
        if up || down {
            p.sel = s.procbuttons_move(&mut p.w, p.sel, up).map_err(|e| e.0)?;
        }
        if del {
            match s.procbuttons_delete(&mut p.w, p.sel) {
                Ok(()) => p.sel = None,
                Err(e) => st.notice = Some(e.0),
            }
        }
        if add || dbl.is_some() {
            match s.procbutton_open(&p.w, dbl) {
                Ok(e) => st.pb_edit = Some(PbEdit { e, code_sel: None, texture: None }),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if close || !open {
            let p = st.pb.take().unwrap();
            s.procbuttons_close(&p.w).map_err(|e| e.0)?;
        }
        Ok(())
    }

    fn pb_edit_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let pe = st.pb_edit.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut del, mut up, mut down, mut save, mut cancel, mut import, mut clear) = (false, false, false, false, false, false, false, false);
        if pe.texture.is_none() {
            if let Some(img) = button_image_bytes(&pe.e.image).and_then(|b| image::load_from_memory(&b).ok()) {
                let rgba = img.to_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
                pe.texture = Some(ctx.load_texture("c2_pb_img", ci, egui::TextureOptions::NEAREST));
            }
        }
        let title = if pe.e.is_new { "Add Procedure Button" } else { "Edit Procedure Button" };
        egui::Window::new(title).id(egui::Id::unique("c2_pbedit")).collapsible(false).resizable(false).max_size([820.0, 640.0]).open(&mut open).show(ctx, |ui| {
            let e = &mut pe.e;
            egui::Grid::new("c2_pbedit_top").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut e.description).desired_width(260.0));
                ui.end_row();
                ui.label("Category");
                let cur = e.categories.get(e.cat_index).cloned().unwrap_or_default();
                egui::ComboBox::from_id_salt("c2_pbedit_cat").selected_text(cur).width(260.0).show_ui(ui, |ui| {
                    for (i, c) in e.categories.iter().enumerate() {
                        ui.selectable_value(&mut e.cat_index, i, c);
                    }
                });
                ui.end_row();
                ui.label("Image (20x20)");
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
                    ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0, egui::Color32::GRAY), egui::StrokeKind::Inside);
                    if let Some(t) = &pe.texture {
                        ui.painter().image(t.id(), rect.shrink(2.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    import = ui.button("Import").clicked();
                    clear = ui.button("Clear").clicked();
                });
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut e.multi_visit, "Group for multiple visits");
                ui.label("(completed procs in the group will show as \"In Process\" until all complete)");
            });
            ui.label("Add any number of procedure codes and Auto Codes");
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label("Add Procedure Codes");
                    let (c, _) = list_box(ui, "c2_pbedit_codes", &e.codes, vec2(150.0, 260.0), |i| pe.code_sel == Some(i));
                    if let Some(i) = c {
                        pe.code_sel = Some(i);
                    }
                    ui.horizontal(|ui| {
                        add = ui.button("Add").clicked();
                        del = ui.button("Delete").clicked();
                        up = ui.button("Up").clicked();
                        down = ui.button("Down").clicked();
                    });
                });
                ui.vertical(|ui| {
                    ui.label("Highlight Auto Codes");
                    let names: Vec<String> = e.auto_codes.iter().map(|a| a.description.clone()).collect();
                    let sel = e.auto_sel.clone();
                    let (c, _) = list_box(ui, "c2_pbedit_autos", &names, vec2(200.0, 260.0), |i| sel[i]);
                    if let Some(i) = c {
                        e.auto_sel[i] = !e.auto_sel[i];
                    }
                });
            });
            ui.weak("The built-in image list is not available: import a 20x20 image instead.");
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(big("Cancel")).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        let e = &mut pe.e;
        if add {
            return Self::open_picker(s, st, PickFor::Button);
        }
        if del {
            match pe.code_sel {
                Some(i) if i < e.codes.len() => {
                    e.codes.remove(i);
                    pe.code_sel = None;
                }
                _ => st.notice = Some("Please select an item first.".into()),
            }
        }
        if up {
            if let Some(i) = pe.code_sel.filter(|i| *i >= 1 && *i < e.codes.len()) {
                e.codes.swap(i, i - 1);
                pe.code_sel = Some(i - 1);
            }
        }
        if down {
            if let Some(i) = pe.code_sel.filter(|i| i + 1 < e.codes.len()) {
                e.codes.swap(i, i + 1);
                pe.code_sel = Some(i + 1);
            }
        }
        if clear {
            e.image.clear();
            pe.texture = None;
        }
        if import {
            if let Some(path) = rfd::FileDialog::new().set_title("Import").pick_file() {
                match std::fs::read(&path).ok().and_then(|b| image::load_from_memory(&b).ok()) {
                    None => st.notice = Some("Error loading file.".into()),
                    Some(img) if img.width() != 20 || img.height() != 20 => {
                        st.notice = Some(format!("Image should be 20x20. Image selected was: {}x{}", img.width(), img.height()))
                    }
                    Some(img) => {
                        let mut png = vec![];
                        if img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok() {
                            e.image = button_image_text(&png);
                            pe.texture = None;
                        }
                    }
                }
            }
        }
        if save {
            let p = st.pb.as_mut().unwrap();
            match s.procbutton_save(&mut p.w, e) {
                Ok(()) => st.pb_edit = None,
                Err(x) => st.notice = Some(x.0),
            }
        } else if cancel || !open {
            st.pb_edit = None;
            if let Some(p) = &mut st.pb {
                s.procbutton_closed(&mut p.w).map_err(|e| e.0)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ Auto Notes

    fn an_tree(ui: &mut egui::Ui, nodes: &[NoteNode], w: &mut AnWin, dbl: &mut Option<NoteKey>, drop: &mut Option<(NoteKey, Option<NoteKey>)>) {
        for n in nodes {
            match n {
                NoteNode::Cat(d, kids) => {
                    let key = NoteKey::Cat(d.def_num);
                    let id = ui.make_persistent_id(("c2_an_cat", d.def_num));
                    let is_open = w.w.expanded.contains(&d.def_num);
                    let mut cs = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, is_open);
                    cs.set_open(is_open);
                    let (toggle, _, _) = cs
                        .show_header(ui, |ui| {
                            let r = ui.add(Button::selectable(w.sel == Some(key), RichText::new(&d.item_name).strong()).sense(egui::Sense::click_and_drag()));
                            Self::an_row_events(&r, key, w, dbl, drop);
                        })
                        .body(|ui| Self::an_tree(ui, kids, w, dbl, drop));
                    if toggle.clicked() {
                        if is_open {
                            w.w.expanded.retain(|x| *x != d.def_num);
                        } else {
                            w.w.expanded.push(d.def_num);
                        }
                    }
                }
                NoteNode::Note(a) => {
                    let key = NoteKey::Note(a.auto_note_num);
                    let r = ui.add(Button::selectable(w.sel == Some(key), &a.auto_note_name).sense(egui::Sense::click_and_drag()));
                    Self::an_row_events(&r, key, w, dbl, drop);
                }
            }
        }
    }

    fn an_row_events(r: &egui::Response, key: NoteKey, w: &mut AnWin, dbl: &mut Option<NoteKey>, drop: &mut Option<(NoteKey, Option<NoteKey>)>) {
        if r.drag_started() {
            r.dnd_set_drag_payload(key);
        }
        if let Some(src) = r.dnd_release_payload::<NoteKey>() {
            *drop = Some((*src, Some(key)));
        }
        if r.double_clicked() {
            *dbl = Some(key);
        }
        if r.clicked() {
            w.sel = Some(key);
        }
    }

    fn an_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let w = st.an.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut close, mut collapse_changed) = (false, false, false);
        let mut dbl = None;
        let mut drop = None;
        egui::Window::new("Auto Notes").id(egui::Id::unique("c2_an")).collapsible(false).resizable(false).max_size([460.0, 720.0]).open(&mut open).show(ctx, |ui| {
            egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::GRAY)).inner_margin(4).show(ui, |ui| {
                ui.set_min_size(vec2(380.0, 520.0));
                ui.set_max_size(vec2(380.0, 520.0));
                egui::ScrollArea::vertical().id_salt("c2_an_tree").auto_shrink([false, false]).show(ui, |ui| {
                    let tree = w.w.tree.clone();
                    Self::an_tree(ui, &tree, w, &mut dbl, &mut drop);
                    let rest = ui.available_size().max(vec2(10.0, 40.0));
                    let (_, r) = ui.allocate_exact_size(rest, egui::Sense::hover());
                    if let Some(src) = r.dnd_release_payload::<NoteKey>() {
                        drop = Some((*src, None));
                    }
                });
            });
            ui.horizontal(|ui| {
                collapse_changed = ui.checkbox(&mut w.collapse, "Collapse All").changed();
                add = ui.add(big("Add")).clicked();
                ui.add_enabled(false, Button::new("Import")).on_disabled_hover_text("Not built yet.");
                ui.add_enabled(false, Button::new("Export")).on_disabled_hover_text("Not built yet.");
            });
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(big("Close")).clicked();
            });
        });
        if collapse_changed {
            if w.collapse {
                w.w.expanded.clear();
            } else {
                fn all(nodes: &[NoteNode], out: &mut Vec<i64>) {
                    for n in nodes {
                        if let NoteNode::Cat(d, kids) = n {
                            out.push(d.def_num);
                            all(kids, out);
                        }
                    }
                }
                let mut v = vec![];
                all(&w.w.tree, &mut v);
                w.w.expanded = v;
            }
        }
        if let Some((src, dest)) = drop {
            match s.autonotes_drop_question(&w.w, src, dest) {
                Ok(Some(_)) => st.ask = Some(Ask::Move(src, dest)),
                Ok(None) => {}
                Err(e) => st.notice = Some(e.0),
            }
            return Ok(());
        }
        if let Some(k @ NoteKey::Note(_)) = dbl {
            match s.autonote_open(&w.w, Some(k), 0) {
                Ok(e) => st.an_edit = Some(AnEdit { e, prompt_sel: None, cursor: 0 }),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if add {
            let cat = s.autonotes_add_category(&w.w, w.sel);
            match s.autonote_open(&w.w, None, cat) {
                Ok(e) => {
                    if let Some(NoteKey::Cat(c)) = w.sel {
                        if !w.w.expanded.contains(&c) {
                            w.w.expanded.push(c);
                        }
                    }
                    st.an_edit = Some(AnEdit { e, prompt_sel: None, cursor: 0 })
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        if close || !open {
            let w = st.an.take().unwrap();
            s.autonotes_close(&w.w).map_err(|e| e.0)?;
        }
        Ok(())
    }

    fn an_edit_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let a = st.an_edit.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut del, mut insert, mut save, mut cancel) = (false, false, false, false, false);
        let mut dbl = None;
        let text_id = egui::Id::unique("c2_anedit_text");
        egui::Window::new("Auto Note Edit").id(egui::Id::unique("c2_anedit")).collapsible(false).resizable(false).max_size([880.0, 700.0]).open(&mut open).show(ctx, |ui| {
            let can = a.e.can_edit;
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.add_enabled(can, TextEdit::singleline(&mut a.e.name).desired_width(400.0));
            });
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label("Text");
                    let out = egui::ScrollArea::vertical()
                        .id_salt("c2_anedit_ts")
                        .max_height(480.0)
                        .show(ui, |ui| TextEdit::multiline(&mut a.e.text).id(text_id).interactive(can).desired_width(560.0).desired_rows(26).show(ui))
                        .inner;
                    if let Some(c) = out.cursor_range {
                        a.cursor = c.primary.index.into();
                    }
                });
                ui.vertical(|ui| {
                    let mut g = Grid::new("Available Prompts", &[("", 100.0)]);
                    for p in &a.e.prompts {
                        g.add(cells([p.descript.clone()]));
                    }
                    let r = grid_box(ui, "c2_anedit_g", &g, vec2(220.0, 440.0), a.prompt_sel);
                    if let Some(i) = r.clicked {
                        a.prompt_sel = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        a.prompt_sel = Some(i);
                        if can {
                            dbl = Some(i);
                        }
                    }
                    ui.horizontal(|ui| {
                        add = ui.add_enabled(can, Button::new("Add")).clicked();
                        insert = ui.button("Insert").clicked();
                    });
                });
            });
            ui.horizontal(|ui| {
                del = ui.add_enabled(can, big("Delete")).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(big("Cancel")).clicked();
                    save = ui.add_enabled(can, Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if insert {
            match Session::autonote_insert_prompt(&mut a.e, a.prompt_sel, a.cursor) {
                Ok(c) => {
                    a.cursor = c;
                    if let Some(mut ts) = TextEdit::load_state(ctx, text_id) {
                        ts.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(c))));
                        ts.store(ctx, text_id);
                    }
                    ctx.memory_mut(|m| m.request_focus(text_id));
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        if add || dbl.is_some() {
            let c = s.autonote_control_open(&a.e, dbl);
            st.ctrl = Some(CtrlEdit { c, cursor: 0, select: None });
            return Ok(());
        }
        if del {
            st.ask = Some(Ask::NoteDelete);
            return Ok(());
        }
        if save {
            match s.autonote_save(&mut a.e) {
                Ok(()) => {
                    let num = a.e.note.auto_note_num;
                    st.an_edit = None;
                    if let Some(w) = &mut st.an {
                        s.autonotes_fill(&mut w.w).map_err(|e| e.0)?;
                        w.sel = Some(NoteKey::Note(num));
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            st.an_edit = None;
        }
        Ok(())
    }

    fn ctrl_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let c = st.ctrl.as_mut().unwrap();
        let mut open = true;
        let (mut up, mut down, mut resp, mut del, mut save, mut cancel) = (false, false, false, false, false, false);
        let opt_id = egui::Id::unique("c2_ctrl_opts");
        if let Some((a, b)) = c.select.take() {
            if let Some(mut ts) = TextEdit::load_state(ctx, opt_id) {
                ts.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(a), egui::text::CCursor::new(a + b))));
                ts.store(ctx, opt_id);
            }
            ctx.memory_mut(|m| m.request_focus(opt_id));
        }
        egui::Window::new("Auto Note Prompt Edit").id(egui::Id::unique("c2_ctrl")).collapsible(false).resizable(false).max_size([720.0, 560.0]).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("c2_ctrl_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut c.c.descript).desired_width(300.0));
                ui.end_row();
                ui.label("Prompt text");
                ui.add(TextEdit::singleline(&mut c.c.label).desired_width(500.0));
                ui.end_row();
                ui.label("Type");
                let cur = c.c.type_index.map(|i| AUTO_NOTE_CONTROL_TYPES[i]).unwrap_or("");
                egui::ComboBox::from_id_salt("c2_ctrl_type").selected_text(cur).width(160.0).show_ui(ui, |ui| {
                    for (i, t) in AUTO_NOTE_CONTROL_TYPES.iter().enumerate() {
                        ui.selectable_value(&mut c.c.type_index, Some(i), *t);
                    }
                });
                ui.end_row();
                ui.label(c.c.options_label());
                ui.horizontal_top(|ui| {
                    let out = TextEdit::multiline(&mut c.c.options).id(opt_id).desired_width(460.0).desired_rows(14).show(ui);
                    if let Some(r) = out.cursor_range {
                        c.cursor = usize::from(r.primary.index).min(r.secondary.index.into());
                    }
                    ui.vertical(|ui| {
                        up = ui.button("Up").clicked();
                        down = ui.button("Down").clicked();
                        if c.c.type_index == Some(1) {
                            resp = ui.button("Auto Note Response").clicked();
                        }
                    });
                });
                ui.end_row();
            });
            ui.horizontal(|ui| {
                del = ui.add(big("Delete")).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(big("Cancel")).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if up || down {
            if let Some((t, a, b)) = move_option_line(&c.c.options, c.cursor, up) {
                c.c.options = t;
                c.cursor = a;
                c.select = Some((a, b));
            }
        }
        if resp {
            let notes = s.autonotes_all().map_err(|e| e.0)?;
            st.resp = Some(RespPicker { text: String::new(), notes, sel: None });
            return Ok(());
        }
        if del {
            if c.c.is_new {
                st.ctrl = None;
            } else {
                st.ask = Some(Ask::ControlDelete);
            }
            return Ok(());
        }
        if save {
            match s.autonote_control_save(&mut c.c) {
                Ok(()) => {
                    st.ctrl = None;
                    if let Some(e) = &mut st.an_edit {
                        s.autonote_fill(&mut e.e).map_err(|e| e.0)?;
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            st.ctrl = None;
        }
        Ok(())
    }

    fn resp_show(st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let r = st.resp.as_mut().unwrap();
        let mut open = true;
        let (mut ok, mut cancel) = (false, false);
        egui::Window::new("Auto Note Response Picker").id(egui::Id::unique("c2_resp")).collapsible(false).resizable(false).max_size([480.0, 560.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("ResponseText");
                ui.add(TextEdit::singleline(&mut r.text).desired_width(300.0));
            });
            let mut g = Grid::new("Available Auto Notes", &[("", 100.0)]);
            for n in &r.notes {
                g.add(cells([n.auto_note_name.clone()]));
            }
            let x = grid_box(ui, "c2_resp_g", &g, vec2(420.0, 380.0), r.sel);
            if let Some(i) = x.clicked.or(x.double_clicked) {
                r.sel = Some(i);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(big("Cancel")).clicked();
                    ok = ui.add(big("OK")).clicked();
                });
            });
        });
        if ok {
            let note = r.sel.and_then(|i| r.notes.get(i));
            let c = st.ctrl.as_mut().unwrap();
            match insert_note_response(&mut c.c.options, c.cursor, &r.text, note) {
                Ok(()) => st.resp = None,
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            st.resp = None;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "clinical2_test.rs"]
mod clinical2_test;
