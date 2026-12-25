//! Setup windows: Patient Field Defs, Questionnaire, Computers, Claim Forms and Pay Plan Templates (Clearinghouses,
//! Letters and Program Links in misc2).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_misc::patfields::{is_care_credit, type_description, DefEdit, DefsWindow, PickEdit, FIELD_TYPES};
use cd_core::setup_misc::claimforms::{internal_claim_forms, ClaimFormEdit, FormDef};
use cd_core::setup_misc::{template_rows, ClaimFormsWindow, ComputersWindow, QuestionEdit, TemplateEdit};
use cd_core::Session;
use cd_model::{DynamicPayPlanTPOptions, PayPlanFrequency, PayPlanTemplate, QuestionDef, QuestionType};
use eframe::egui::{self, vec2, Button, TextEdit};

#[cfg(test)]
#[path = "setup_misc/misc_test.rs"]
mod misc_test;

#[cfg(test)]
#[path = "setup_misc/misc2_test.rs"]
mod misc2_test;

#[path = "setup_misc/misc2.rs"]
pub(super) mod misc2;

#[path = "setup_misc/claimform_edit.rs"]
pub(super) mod claimform_edit;

#[cfg(test)]
#[path = "setup_misc/claimform_test.rs"]
mod claimform_test;

pub(super) struct DefsWin {
    pub(super) w: DefsWindow,
    pub(super) sel: Option<usize>,
}

pub(super) struct DefEditWin {
    pub(super) e: DefEdit,
    pub(super) sel: Vec<usize>,
}

pub(super) struct QuestWin {
    pub(super) list: Vec<QuestionDef>,
    pub(super) sel: Option<usize>,
}

pub(super) struct CompWin {
    pub(super) w: ComputersWindow,
    pub(super) sel: Option<usize>,
}

pub(super) struct CfWin {
    pub(super) w: ClaimFormsWindow,
    pub(super) sel: Option<usize>,
    pub(super) reassign: Option<usize>,
    /// The internal forms (24.3's own) and the internal grid's selection.
    pub(super) internal: Vec<FormDef>,
    pub(super) isel: Option<usize>,
    pub(super) edit: Option<claimform_edit::EditWin>,
    /// Tests: the file Import reads or Export writes, in place of the file windows.
    pub(super) test_path: Option<std::path::PathBuf>,
}

impl CfWin {
    pub(super) fn new(w: ClaimFormsWindow) -> CfWin {
        CfWin { w, sel: None, reassign: None, internal: internal_claim_forms(), isel: None, edit: None, test_path: None }
    }
}

pub(super) struct TplWin {
    pub(super) list: Vec<PayPlanTemplate>,
    pub(super) show_hidden: bool,
    pub(super) sel: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ask {
    DeleteDef,
    DeletePick,
    Merge,
    DeleteClaimForm,
}

impl Ask {
    fn text(self) -> &'static str {
        match self {
            Ask::DeleteDef => "Delete this item?",
            Ask::DeletePick => "This item is not currently associated with any patients. Delete this item?",
            Ask::Merge => "Once items have been merged, it is not possible to unmerge them.  Continue?",
            Ask::DeleteClaimForm => "Delete custom claim form?",
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) defs: Option<DefsWin>,
    pub(super) def_edit: Option<DefEditWin>,
    pub(super) pick: Option<PickEdit>,
    pub(super) questions: Option<QuestWin>,
    pub(super) quest_edit: Option<QuestionEdit>,
    pub(super) computers: Option<CompWin>,
    pub(super) claim_forms: Option<CfWin>,
    pub(super) templates: Option<TplWin>,
    pub(super) tpl_edit: Option<TemplateEdit>,
    pub(super) notice: Option<String>,
    pub(super) ask: Option<Ask>,
    /// Clearinghouses, Letters and Program Links.
    pub(super) more: misc2::State,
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

/// A result's message goes to the notice box.
fn note<T>(st: &mut State, r: cd_core::Result<T>) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            st.notice = Some(e.0);
            None
        }
    }
}

impl Main {
    pub(super) fn setup_misc_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            return;
        }
        // Setup > Email (menuItemEmail_Click): the email addresses window, logged "Email" when it closes.
        if ui.button("Email").clicked() {
            ui.close();
            if let Err(e) = self.open_email_addresses(true) {
                self.bill_setup_notice(e);
            }
        }
        let st = &mut self.setup_misc;
        let s = &mut self.session;
        let mut err = None;
        if ui.button("Patient Field Defs").clicked() {
            ui.close();
            match s.pat_field_defs_open() {
                Ok(w) => st.defs = Some(DefsWin { w, sel: None }),
                Err(e) => err = Some(e.0),
            }
        }
        if ui.button("Questionnaire").clicked() {
            ui.close();
            match s.question_defs_open() {
                Ok(list) => st.questions = Some(QuestWin { list, sel: None }),
                Err(e) => err = Some(e.0),
            }
        }
        if ui.button("Computers").clicked() {
            ui.close();
            match s.computers_open() {
                Ok(w) => st.computers = Some(CompWin { w, sel: None }),
                Err(e) => err = Some(e.0),
            }
        }
        if ui.button("Claim Forms").clicked() {
            ui.close();
            match s.claim_forms_open() {
                Ok(w) => st.claim_forms = Some(CfWin::new(w)),
                Err(e) => err = Some(e.0),
            }
        }
        if ui.button("Pay Plan Templates").clicked() {
            ui.close();
            match s.pay_plan_templates_open() {
                Ok(list) => st.templates = Some(TplWin { list, show_hidden: false, sel: None }),
                Err(e) => err = Some(e.0),
            }
        }
        misc2::menu(ui, &mut st.more, s, &mut err);
        if err.is_some() {
            self.info = err;
        }
    }

    pub(super) fn setup_misc_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.setup_misc;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("sm_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("sm_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(a.text());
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
                st.ask = None;
                if yes {
                    answered(st, s, a);
                }
            }
            return Ok(());
        }
        misc2::show(ctx, &mut st.more, s);
        let mut refresh = false;
        show_defs(ctx, st, s, &mut refresh);
        show_def_edit(ctx, st, s);
        show_pick(ctx, st, s);
        show_questions(ctx, st, s);
        show_comp(ctx, st, s);
        show_claim_forms(ctx, st, s);
        show_templates(ctx, st, s);
        if refresh {
            return self.after_change();
        }
        Ok(())
    }
}

/// The work after a question was answered OK.
fn answered(st: &mut State, s: &mut Session, a: Ask) {
    match a {
        Ask::DeleteDef => {
            let Some(ew) = &mut st.def_edit else { return };
            let r = s.pat_field_def_delete(&mut ew.e);
            if note(st, r).is_some() {
                let ew = st.def_edit.take().unwrap();
                if let Some(d) = &mut st.defs {
                    let r = s.pat_field_def_edit_done(&mut d.w, &ew.e);
                    note(st, r);
                }
            }
        }
        Ask::DeletePick => {
            let Some(p) = st.pick.clone() else { return };
            let r = s.pat_field_pick_delete(&p);
            if note(st, r).is_some() {
                st.pick = None;
                if let Some(ew) = &mut st.def_edit {
                    let r = s.pat_field_pick_done(&mut ew.e);
                    note(st, r);
                }
            }
        }
        Ask::Merge => {
            let Some(ew) = &mut st.def_edit else { return };
            let sel = ew.sel.clone();
            let r = s.pat_field_picks_merge(&mut ew.e, &sel);
            ew.sel.clear();
            note(st, r);
        }
        Ask::DeleteClaimForm => {
            let Some(c) = &mut st.claim_forms else { return };
            let r = s.claim_forms_delete(&mut c.w, c.sel);
            note(st, r);
        }
    }
}

fn show_defs(ctx: &egui::Context, st: &mut State, s: &mut Session, refresh: &mut bool) {
    let Some(d) = &mut st.defs else { return };
    let busy = st.def_edit.is_some();
    let mut close = false;
    let mut open = true;
    let mut err = None;
    let mut edit = None;
    window("Patient Field Defs", "sm_defs").open(&mut open).show(ctx, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            let mut g = Grid::new("Patient Field Defs", &[("Field Name", 200.0), ("Field Type", 140.0), ("Hidden", 60.0)]);
            for f in &d.w.defs {
                g.add(cells([f.field_name.clone(), type_description(f.field_type), if f.is_hidden { "X" } else { "" }.into()]));
            }
            let r = grid_box(ui, "sm_defs_g", &g, vec2(460.0, 300.0), |i| d.sel == Some(i));
            if let Some(i) = r.clicked {
                d.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                edit = Some(s.pat_field_def_edit_open(d.w.defs[i].clone(), false));
            }
            ui.checkbox(&mut d.w.display_renamed, "Display renamed fields in patient information");
            ui.horizontal(|ui| {
                if btn(ui, "Up", 70.0) {
                    match s.pat_field_defs_move(&mut d.w, d.sel, true) {
                        Ok(x) => d.sel = x,
                        Err(e) => err = Some(e.0),
                    }
                }
                if btn(ui, "Down", 70.0) {
                    match s.pat_field_defs_move(&mut d.w, d.sel, false) {
                        Ok(x) => d.sel = x,
                        Err(e) => err = Some(e.0),
                    }
                }
                if btn(ui, "Add", 70.0) {
                    match s.pat_field_def_add(&d.w) {
                        Ok(e) => edit = Some(e),
                        Err(e) => err = Some(e.0),
                    }
                }
                ui.add_space(80.0);
                if btn(ui, "Close", 80.0) {
                    close = true;
                }
            });
        });
    });
    if let Some(e) = edit {
        st.def_edit = Some(DefEditWin { e, sel: vec![] });
    }
    if !open || close {
        let mut d = st.defs.take().unwrap();
        let r = s.pat_field_defs_close(&mut d.w);
        if note(st, r).is_some() {
            *refresh = true;
        }
    }
    if err.is_some() {
        st.notice = err;
    }
}

fn show_def_edit(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(ew) = &mut st.def_edit else { return };
    let busy = st.pick.is_some();
    let mut open = true;
    let mut result: Option<bool> = None; // Some(true) OK, Some(false) Cancel
    let mut err = None;
    let mut ask = None;
    let mut pick = None;
    window("Edit Patient Field Def", "sm_def_edit").open(&mut open).show(ctx, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            let e = &mut ew.e;
            egui::Grid::new("sm_def_edit_g").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Field Name");
                ui.add(TextEdit::singleline(&mut e.name).desired_width(260.0));
                ui.end_row();
                ui.label(e.type_label());
                let enabled = e.type_enabled() && !is_care_credit(e.def.field_type);
                ui.add_enabled_ui(enabled, |ui| {
                    egui::ComboBox::from_id_salt("sm_def_type").width(260.0).selected_text(type_description(e.field_type)).show_ui(ui, |ui| {
                        for (t, d) in FIELD_TYPES {
                            ui.selectable_value(&mut e.field_type, t, d);
                        }
                    });
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut e.hidden, "Hidden");
                ui.end_row();
            });
            if e.is_pick_list() {
                let mut g = Grid::new("Pick List", &[("Hidden", 50.0), ("Item Name", 200.0), ("Abbr", 50.0)]);
                for p in &e.picks {
                    g.add(cells([if p.is_hidden { "X" } else { "" }.to_string(), p.name.clone(), p.abbreviation.clone()]));
                }
                let ctrl = ui.input(|i| i.modifiers.command);
                let r = grid_box(ui, "sm_picks_g", &g, vec2(380.0, 200.0), |i| ew.sel.contains(&i));
                if let Some(i) = r.clicked {
                    if ctrl {
                        if let Some(p) = ew.sel.iter().position(|x| *x == i) {
                            ew.sel.remove(p);
                        } else {
                            ew.sel.push(i);
                        }
                    } else {
                        ew.sel = vec![i];
                    }
                }
                if let Some(i) = r.double_clicked {
                    pick = Some(s.pat_field_pick_open(e, Some(i)));
                }
                ui.horizontal(|ui| {
                    if btn(ui, "Add", 60.0) {
                        pick = Some(s.pat_field_pick_open(e, None));
                    }
                    if btn(ui, "Up", 60.0) {
                        match s.pat_field_picks_move(e, &ew.sel, true) {
                            Ok(x) => ew.sel = x,
                            Err(x) => err = Some(x.0),
                        }
                    }
                    if btn(ui, "Down", 60.0) {
                        match s.pat_field_picks_move(e, &ew.sel, false) {
                            Ok(x) => ew.sel = x,
                            Err(x) => err = Some(x.0),
                        }
                    }
                    if btn(ui, "Merge", 60.0) {
                        match s.pat_field_picks_merge_check(&ew.sel) {
                            Ok(()) => ask = Some(Ask::Merge),
                            Err(x) => err = Some(x.0),
                        }
                    }
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                if btn(ui, "Delete", 80.0) {
                    match s.pat_field_def_delete_check(e) {
                        Ok(true) => ask = Some(Ask::DeleteDef),
                        Ok(false) => result = Some(false),
                        Err(x) => err = Some(x.0),
                    }
                }
                ui.add_space(120.0);
                if btn(ui, "Save", 80.0) {
                    match s.pat_field_def_save(e) {
                        Ok(()) => result = Some(true),
                        Err(x) => err = Some(x.0),
                    }
                }
            });
        });
    });
    if !open {
        result = Some(false);
    }
    if pick.is_some() {
        st.pick = pick;
    }
    if ask.is_some() {
        st.ask = ask;
    }
    if err.is_some() {
        st.notice = err;
    }
    if let Some(ok) = result {
        let ew = st.def_edit.take().unwrap();
        let r = if ok {
            match &mut st.defs {
                Some(d) => s.pat_field_def_edit_done(&mut d.w, &ew.e),
                None => Ok(()),
            }
        } else {
            s.pat_field_def_edit_cancel(&ew.e)
        };
        note(st, r);
    }
}

fn show_pick(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(p) = &mut st.pick else { return };
    let mut open = true;
    let mut result: Option<bool> = None;
    let mut err = None;
    let mut ask = None;
    window("Pick List Item", "sm_pick").open(&mut open).show(ctx, |ui| {
        egui::Grid::new("sm_pick_g").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
            ui.label("Name");
            ui.add(TextEdit::singleline(&mut p.name).desired_width(220.0));
            ui.end_row();
            ui.label("Abbreviation");
            ui.add(TextEdit::singleline(&mut p.abbreviation).desired_width(80.0));
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut p.hidden, "Hidden");
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if btn(ui, "Delete", 70.0) {
                match s.pat_field_pick_delete_check(p) {
                    Ok(true) => ask = Some(Ask::DeletePick),
                    Ok(false) => result = Some(false),
                    Err(e) => err = Some(e.0),
                }
            }
            ui.add_space(60.0);
            if btn(ui, "Save", 70.0) {
                match s.pat_field_pick_save(p) {
                    Ok(changed) => result = Some(changed),
                    Err(e) => err = Some(e.0),
                }
            }
        });
    });
    if !open {
        result = Some(false);
    }
    if ask.is_some() {
        st.ask = ask;
    }
    if err.is_some() {
        st.notice = err;
    }
    if let Some(ok) = result {
        st.pick = None;
        if ok {
            if let Some(ew) = &mut st.def_edit {
                let r = s.pat_field_pick_done(&mut ew.e);
                note(st, r);
            }
        }
    }
}

fn show_questions(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = &mut st.quest_edit {
        let mut open = true;
        let mut done = false;
        let mut err = None;
        window("Edit Question Def", "sm_qedit").open(&mut open).show(ctx, |ui| {
            ui.label("Type");
            for t in [QuestionType::FreeformText, QuestionType::YesNoUnknown] {
                ui.selectable_value(&mut e.quest_type, t, t.name());
            }
            ui.label("Question");
            ui.add(TextEdit::multiline(&mut e.text).desired_width(420.0).desired_rows(3));
            ui.horizontal(|ui| {
                if btn(ui, "Delete", 70.0) {
                    match s.question_def_delete(e) {
                        Ok(_) => done = true,
                        Err(x) => err = Some(x.0),
                    }
                }
                ui.add_space(220.0);
                if btn(ui, "Save", 70.0) {
                    match s.question_def_save(e) {
                        Ok(()) => done = true,
                        Err(x) => err = Some(x.0),
                    }
                }
            });
        });
        if err.is_some() {
            st.notice = err;
        }
        if done || !open {
            st.quest_edit = None;
            let r = s.question_defs();
            if let (Some(l), Some(q)) = (note(st, r), &mut st.questions) {
                q.list = l;
            }
        }
    }
    let Some(q) = &mut st.questions else { return };
    let busy = st.quest_edit.is_some();
    let mut open = true;
    let mut close = false;
    let mut err = None;
    let mut edit = None;
    window("Questionnaire Setup", "sm_quest").open(&mut open).show(ctx, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            let mut g = Grid::new("Questions", &[("Type", 110.0), ("Question", 420.0)]);
            for d in &q.list {
                g.add(cells([d.quest_type.name().to_string(), d.description.clone()]));
            }
            let r = grid_box(ui, "sm_quest_g", &g, vec2(560.0, 300.0), |i| q.sel == Some(i));
            if let Some(i) = r.clicked {
                q.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                edit = Some(s.question_def_edit(&q.list, Some(i)));
            }
            ui.horizontal(|ui| {
                for up in [true, false] {
                    if btn(ui, if up { "Up" } else { "Down" }, 70.0) {
                        match s.question_defs_move(&q.list, q.sel, up).and_then(|j| Ok((j, s.question_defs()?))) {
                            Ok((j, l)) => {
                                q.list = l;
                                q.sel = Some(j);
                            }
                            Err(e) => err = Some(e.0),
                        }
                    }
                }
                if btn(ui, "Add", 70.0) {
                    edit = Some(s.question_def_edit(&q.list, None));
                }
                ui.add_space(160.0);
                if btn(ui, "Close", 80.0) {
                    close = true;
                }
            });
        });
    });
    if edit.is_some() {
        st.quest_edit = edit;
    }
    if err.is_some() {
        st.notice = err;
    }
    if !open || close {
        st.questions = None;
        let r = s.question_defs_close();
        note(st, r);
    }
}

fn show_comp(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(c) = &mut st.computers else { return };
    let mut open = true;
    let mut close = false;
    let mut msg = None;
    window("Computers", "sm_comp").open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label("Computers");
                egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(200))).corner_radius(6).inner_margin(4).show(ui, |ui| {
                    ui.set_min_size(vec2(220.0, 240.0));
                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                        for (i, comp) in c.w.computers.iter().enumerate() {
                            let r = ui.selectable_label(c.sel == Some(i), &comp.comp_name);
                            if r.clicked() {
                                c.sel = Some(i);
                            }
                            if r.double_clicked() {
                                msg = Some(match s.require(cd_model::EnumPermType::GraphicsEdit) {
                                    Ok(()) => "The graphics settings window is not built yet in this program.".to_string(),
                                    Err(e) => e.0,
                                });
                            }
                        }
                    });
                });
            });
            ui.vertical(|ui| {
                egui::Grid::new("sm_comp_info").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    for (l, v) in [
                        ("Server Name", &c.w.server),
                        ("Service Name", &c.w.service),
                        ("Service Version", &c.w.version),
                        ("Service Comment", &c.w.service_comment),
                        ("Current Computer", &c.w.this_computer),
                    ] {
                        ui.label(l);
                        let mut t = v.clone();
                        ui.add_enabled(false, TextEdit::singleline(&mut t).desired_width(200.0));
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
                if ui.add_enabled(c.w.can_graphics, Button::new("Set Simple Graphics").min_size(vec2(160.0, 26.0))).clicked() {
                    msg = Some(s.computers_simple_graphics(&c.w, c.sel).unwrap_or_else(|e| e.0));
                }
                if btn(ui, "Reset Zoom", 160.0) {
                    msg = Some(s.computers_reset_zoom(&c.w, c.sel).unwrap_or_else(|e| e.0));
                }
            });
        });
        ui.horizontal(|ui| {
            if btn(ui, "Delete", 80.0) {
                if let Err(e) = s.computers_delete(&mut c.w, c.sel) {
                    msg = Some(e.0);
                }
                c.sel = None;
            }
            ui.add_space(300.0);
            if btn(ui, "Close", 80.0) {
                close = true;
            }
        });
    });
    if msg.is_some() {
        st.notice = msg;
    }
    if !open || close {
        let c = st.computers.take().unwrap();
        let r = s.computers_close(&c.w);
        note(st, r);
    }
}

fn show_claim_forms(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(c) = &mut st.claim_forms else { return };
    let mut msg = None;
    // The editor, when open, is the window in front.
    if let Some(ew) = &mut c.edit {
        if let Some(closed) = claimform_edit::show(ctx, ew, s, &mut msg) {
            let ew = c.edit.take().unwrap();
            let r = match closed {
                claimform_edit::Closed::Saved => s.claim_forms_edit_done(&mut c.w),
                claimform_edit::Closed::Cancelled => s.claim_form_edit_cancel(&ew.e),
            };
            if let Err(e) = r {
                msg = Some(e.0);
            }
        }
        if msg.is_some() {
            st.notice = msg;
        }
        return;
    }
    let mut open = true;
    let mut close = false;
    let mut ask = None;
    let mut edit = None;
    window("Claim Forms", "sm_cf").open(&mut open).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                let mut g = Grid::new("Internal", &[("ClaimForm", 180.0)]);
                for d in &c.internal {
                    g.add(cells([d.form.description.clone()]));
                }
                let r = grid_box(ui, "sm_cf_gi", &g, vec2(220.0, 300.0), |i| c.isel == Some(i));
                if let Some(i) = r.clicked {
                    c.isel = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    edit = Some(ClaimFormEdit::open(&c.internal[i], false));
                }
                if btn(ui, "Copy", 90.0) {
                    if let Err(e) = s.claim_forms_copy_internal(&mut c.w, &c.internal, c.isel) {
                        msg = Some(e.0);
                    }
                }
            });
            ui.vertical(|ui| {
                let mut g = Grid::new("Custom", &[("ClaimForm", 200.0), ("Default", 60.0), ("Hidden", 60.0)]);
                for r in c.w.rows() {
                    g.add(cells(r));
                }
                let r = grid_box(ui, "sm_cf_g", &g, vec2(360.0, 300.0), |i| c.sel == Some(i));
                if let Some(i) = r.clicked {
                    c.sel = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    match s.claim_form_def(&c.w, i) {
                        Ok(Some(d)) => edit = Some(ClaimFormEdit::open(&d, false)),
                        Ok(None) => {}
                        Err(e) => msg = Some(e.0),
                    }
                }
                ui.horizontal(|ui| {
                    if btn(ui, "Add", 70.0) {
                        match s.claim_forms_add() {
                            Ok(e) => edit = Some(e),
                            Err(e) => msg = Some(e.0),
                        }
                    }
                    if btn(ui, "Duplicate", 90.0) {
                        if let Err(e) = s.claim_forms_duplicate(&mut c.w, c.sel) {
                            msg = Some(e.0);
                        }
                    }
                    if btn(ui, "Delete", 80.0) {
                        match s.claim_forms_delete_check(&c.w, c.sel) {
                            Ok(()) => ask = Some(Ask::DeleteClaimForm),
                            Err(e) => msg = Some(e.0),
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if btn(ui, "Import", 70.0) {
                        let path = match c.test_path.clone() {
                            Some(p) => Some(p),
                            None => {
                                let folder = s.db.pref("ExportPath").ok().flatten().unwrap_or_default();
                                let mut d = rfd::FileDialog::new();
                                if !folder.is_empty() {
                                    d = d.set_directory(&folder);
                                }
                                d.pick_file()
                            }
                        };
                        if let Some(p) = path {
                            msg = Some(s.claim_forms_import(&mut c.w, &p).unwrap_or_else(|e| e.0));
                        }
                    }
                    if btn(ui, "Export", 70.0) {
                        match s.claim_forms_export_name(&c.w, c.sel) {
                            Err(e) => msg = Some(e.0),
                            Ok((folder, name)) => {
                                let path = match c.test_path.clone() {
                                    Some(p) => Some(p),
                                    None => {
                                        let mut d = rfd::FileDialog::new().set_file_name(&name);
                                        if !folder.is_empty() {
                                            d = d.set_directory(&folder);
                                        }
                                        d.save_file()
                                    }
                                };
                                if let Some(p) = path {
                                    msg = Some(s.claim_forms_export(&c.w, c.sel, &p).unwrap_or_else(|e| e.0));
                                }
                            }
                        }
                    }
                    if btn(ui, "Set Default", 100.0) {
                        if let Err(e) = s.claim_forms_set_default(&mut c.w, c.sel) {
                            msg = Some(e.0);
                        }
                    }
                });
            });
        });
        ui.separator();
        ui.label("Reassign all plans using the selected claim form to:");
        let texts = c.w.combo_texts();
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("sm_cf_re").width(220.0).selected_text(c.reassign.and_then(|i| texts.get(i).cloned()).unwrap_or_default()).show_ui(ui, |ui| {
                for (i, t) in texts.iter().enumerate() {
                    ui.selectable_value(&mut c.reassign, Some(i), t);
                }
            });
            if btn(ui, "Reassign", 80.0) {
                msg = Some(s.claim_forms_reassign(&c.w, c.sel, c.reassign).unwrap_or_else(|e| e.0));
            }
        });
        ui.horizontal(|ui| {
            ui.add_space(500.0);
            if btn(ui, "Close", 80.0) {
                close = true;
            }
        });
    });
    if let Some(e) = edit {
        c.edit = Some(claimform_edit::EditWin::new(e));
    }
    if msg.is_some() {
        st.notice = msg;
    }
    if ask.is_some() {
        st.ask = ask;
    }
    if !open || close {
        let c = st.claim_forms.take().unwrap();
        let r = s.claim_forms_close(&c.w);
        note(st, r);
    }
}

fn show_templates(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = &mut st.tpl_edit {
        let mut open = true;
        let mut done = false;
        let mut err = None;
        window("Pay Plan Template", "sm_tpl_edit").open(&mut open).show(ctx, |ui| {
            egui::Grid::new("sm_tpl_g").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Template Name");
                ui.add(TextEdit::singleline(&mut e.name).desired_width(220.0));
                ui.end_row();
                ui.label("Down Payment");
                ui.add(TextEdit::singleline(&mut e.down_payment).desired_width(90.0));
                ui.end_row();
                ui.label("APR");
                let mut apr = e.apr.clone();
                if ui.add(TextEdit::singleline(&mut apr).desired_width(60.0)).changed() {
                    e.set_apr(apr);
                }
                ui.end_row();
                if e.interest_visible() {
                    ui.label("Interest Delay");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut e.interest_delay).desired_width(60.0));
                        ui.label("payments");
                    });
                    ui.end_row();
                }
                ui.label("Payment Amount");
                ui.add(TextEdit::singleline(&mut e.period_payment).desired_width(90.0));
                ui.end_row();
                ui.label("Number of Payments");
                let mut count = e.payment_count.clone();
                if ui.add(TextEdit::singleline(&mut count).desired_width(60.0)).changed() {
                    e.set_payment_count(count);
                }
                ui.end_row();
            });
            ui.label("Charge Frequency");
            ui.horizontal_wrapped(|ui| {
                for (f, t) in [
                    (PayPlanFrequency::Weekly, "Weekly"),
                    (PayPlanFrequency::EveryOtherWeek, "Every other week"),
                    (PayPlanFrequency::OrdinalWeekday, "Specific day of month"),
                    (PayPlanFrequency::Monthly, "Monthly"),
                    (PayPlanFrequency::Quarterly, "Quarterly"),
                ] {
                    ui.radio_value(&mut e.frequency, f, t);
                }
            });
            ui.label("Treatment Planned Procedures");
            ui.horizontal(|ui| {
                ui.radio_value(&mut e.tp_option, DynamicPayPlanTPOptions::AwaitComplete, "Await complete");
                ui.radio_value(&mut e.tp_option, DynamicPayPlanTPOptions::TreatAsComplete, "Treat as complete");
            });
            ui.checkbox(&mut e.hidden, "Hidden");
            ui.horizontal(|ui| {
                ui.add_space(260.0);
                if btn(ui, "Save", 80.0) {
                    match s.pay_plan_template_save(e) {
                        Ok(()) => done = true,
                        Err(x) => err = Some(x.0),
                    }
                }
            });
        });
        if err.is_some() {
            st.notice = err;
        }
        if done || !open {
            st.tpl_edit = None;
            let r = s.pay_plan_templates();
            if let (Some(l), Some(t)) = (note(st, r), &mut st.templates) {
                t.list = l;
            }
        }
    }
    let Some(t) = &mut st.templates else { return };
    let busy = st.tpl_edit.is_some();
    let mut open = true;
    let mut close = false;
    let mut edit = None;
    window("Pay Plan Templates", "sm_tpl").open(&mut open).show(ctx, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            let rows = template_rows(&t.list, t.show_hidden);
            let mut g = Grid::new(
                "Templates",
                &[
                    ("Name", 120.0),
                    ("APR", 50.0),
                    ("Interest Delay", 90.0),
                    ("Payment Amount", 100.0),
                    ("Number of Payments", 120.0),
                    ("Down Payment", 90.0),
                    ("Frequency", 100.0),
                    ("Treatment Plan Option", 130.0),
                ],
            );
            for (_, r) in &rows {
                g.add(cells(r.clone()));
            }
            let r = grid_box(ui, "sm_tpl_g2", &g, vec2(840.0, 280.0), |i| t.sel == Some(i));
            if let Some(i) = r.clicked {
                t.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                edit = Some(TemplateEdit::new(Some(t.list[rows[i].0].clone())));
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut t.show_hidden, "Show Hidden");
                if btn(ui, "Add", 70.0) {
                    edit = Some(TemplateEdit::new(None));
                }
                ui.add_space(520.0);
                if btn(ui, "Close", 80.0) {
                    close = true;
                }
            });
        });
    });
    if edit.is_some() {
        st.tpl_edit = edit;
    }
    if !open || close {
        st.templates = None;
        let r = s.pay_plan_templates_close();
        note(st, r);
    }
}
