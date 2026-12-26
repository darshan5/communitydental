//! Windows the main window shows for others: the note boxes' Quick Paste (FrmQuickPaste in selection mode) and Auto
//! Note windows, the patient field edit windows (PatFieldL.OpenPatField), and Tools > Misc Tools' Close Payment
//! Plans, Clear Duplicate Blockouts, Create A to Z Folders and Procedure Lock Tool.
use super::auto_note_compose::{self, ComposeWin};
use super::note_box::{self, NoteIns, NoteReq};
use super::shell::Main;
use super::Outcome;
use cd_core::pat_field_edit::{PatFieldEdit, PatFieldKind, PatFieldSaved};
use cd_core::setup_clinical::QuickPasteView;
use eframe::egui::{self, Button, Id, TextEdit};
use std::collections::VecDeque;

#[cfg(test)]
#[path = "note_tools_test.rs"]
mod note_tools_test;

/// The auto note window and what it is for: the box, and Edit Auto Note (true) or Insert Auto Note.
pub(super) struct Compose {
    id: Id,
    edit: bool,
    before: String,
    w: ComposeWin,
}

/// One of the misc tools' windows.
pub(super) enum Misc {
    ClosePlans { old: bool, ins: bool },
    Duplicates { count: usize, ask: bool },
    AtoZ { location: String, name: String },
    ProcLock { date1: String, date2: String },
}

#[derive(Default)]
pub struct State {
    pub(super) qp: Option<(Id, QuickPasteView)>,
    pub(super) compose: Option<Compose>,
    pub(super) msgs: VecDeque<String>,
    /// The quick paste cache's last read.
    cache_at: Option<std::time::Instant>,
    pub(super) pat_field: Option<PatFieldEdit>,
    /// The pick list's hidden-value question is open.
    pat_field_ask: bool,
    pub(super) misc: Option<Misc>,
}

/// The tools this module builds, by their Misc Tools names.
pub(super) const MISC_BUILT: [&str; 4] = ["Close Payment Plans", "Clear Duplicate Blockouts", "Create A to Z Folders", "Procedure Lock Tool"];

impl Main {
    /// A patient grid's double-click on a patient field row: `tag` is the row's tag (PatFieldDef or PatField) and
    /// `key` the definition's or field's key.
    pub(super) fn note_tools_open_pat_field(&mut self, tag: &str, key: i64, pat_num: i64, from_ortho: bool) {
        let r = if tag == cd_core::pt_info::tag::PAT_FIELD {
            self.session.pat_field_open_field(key, from_ortho).map(Some)
        } else {
            self.session.pat_field_open_def(key, pat_num, from_ortho)
        };
        match r {
            Ok(e) => self.note_tools.pat_field = e,
            Err(e) => self.note_tools.msgs.push_back(e.0),
        }
    }

    /// Tools > Misc Tools for the tools built here (24.3's permission checks first).
    pub(super) fn note_tools_misc_open(&mut self, name: &str) {
        let st = &mut self.note_tools;
        let s = &mut self.session;
        if name != "Procedure Lock Tool" {
            if let Err(e) = s.require(cd_model::EnumPermType::Setup) {
                st.msgs.push_back(e.0);
                return;
            }
        }
        let today = s.today();
        st.misc = match name {
            "Close Payment Plans" => Some(Misc::ClosePlans { old: false, ins: false }),
            "Clear Duplicate Blockouts" => match s.duplicate_blockout_count() {
                Ok(count) => Some(Misc::Duplicates { count, ask: false }),
                Err(e) => {
                    st.msgs.push_back(e.0);
                    None
                }
            },
            "Create A to Z Folders" => Some(Misc::AtoZ { location: "C:\\".into(), name: cd_core::misc_tools::ATOZ_SHARE.into() }),
            "Procedure Lock Tool" => Some(Misc::ProcLock {
                date1: cd_core::format::short_date_raw(today - chrono::Duration::days(3)),
                date2: cd_core::format::short_date_raw(today - chrono::Duration::days(1)),
            }),
            _ => None,
        };
    }

    pub(super) fn note_tools_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // The quick paste cache for the boxes' inline abbreviations, read every few seconds.
        if self.note_tools.cache_at.is_none_or(|t| t.elapsed().as_secs() >= 5) {
            self.note_tools.cache_at = Some(std::time::Instant::now());
            let cats = self.session.db.select::<cd_model::QuickPasteCat>("ORDER BY ItemOrder", ()).unwrap_or_default();
            let notes = self.session.db.select::<cd_model::QuickPasteNote>("ORDER BY ItemOrder", ()).unwrap_or_default();
            note_box::set_quick_paste_cache(cats, notes);
        }
        if let Some((id, req)) = note_box::take_request() {
            let st = &mut self.note_tools;
            match req {
                NoteReq::QuickPaste(t) => match self.session.quick_paste_open_select(t) {
                    Ok(v) => st.qp = Some((id, v)),
                    Err(e) => st.msgs.push_back(e.0),
                },
                NoteReq::AutoNote => st.compose = Some(Compose { id, edit: false, before: String::new(), w: ComposeWin::new(Default::default()) }),
                NoteReq::EditAutoNote(t) => st.compose = Some(Compose { id, edit: true, before: t, w: ComposeWin::new(Default::default()) }),
                NoteReq::Msg(m) => st.msgs.push_back(m),
            }
        }
        let mut refresh = false;
        {
            let st = &mut self.note_tools;
            let s = &mut self.session;
            if let Some(m) = st.msgs.front().cloned() {
                egui::Modal::new(Id::new("nt_msg")).show(ctx, |ui| {
                    ui.set_max_width(480.0);
                    ui.label(&m);
                    if ui.button("OK").clicked() {
                        st.msgs.pop_front();
                    }
                });
                return Ok(());
            }
            show_quick_paste(ctx, st, s);
            show_compose(ctx, st, s);
            refresh |= show_pat_field(ctx, st, s);
            show_misc(ctx, st, s);
        }
        if refresh {
            // FormOrthoChart's FillGridPat after the window closes.
            if let Some(wn) = self.ortho_chart.win.as_mut() {
                let pat = wn.w.pat.pat_num;
                if let Ok(g) = self.session.ortho_pat_fields(pat) {
                    wn.w.pat_fields = g;
                }
            }
            return self.after_change();
        }
        Ok(())
    }
}

/// FrmQuickPaste in selection mode: categories, notes, View, Date, OK and Cancel.
fn show_quick_paste(ctx: &egui::Context, st: &mut State, s: &mut cd_core::Session) {
    let Some((id, v)) = st.qp.as_mut() else { return };
    let id = *id;
    let mut done: Option<Option<String>> = None;
    let mut open = true;
    egui::Window::new("Quick Paste Notes").id(Id::new("nt_qp")).open(&mut open).collapsible(false).default_size([760.0, 520.0]).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(200.0);
                ui.label("Category");
                egui::ScrollArea::vertical().id_salt("nt_qp_cats").max_height(420.0).show(ui, |ui| {
                    for i in 0..v.cats.len() {
                        if ui.selectable_label(v.cat_index == Some(i), &v.cats[i].description).clicked() {
                            v.select_cat(i);
                        }
                    }
                });
            });
            ui.vertical(|ui| {
                let rows = v.rows();
                let mut g = cd_core::grid::Grid::new("", &[("Abbr", 75.0), ("Note", 600.0)]);
                for r in &rows {
                    g.add(vec![r[0].clone().into(), r[1].clone().into()]);
                }
                ui.allocate_ui(egui::vec2(520.0, 420.0), |ui| {
                    let r = super::widgets::grid(ui, "nt_qp_notes", &g, v.note_sel);
                    if let Some(i) = r.clicked {
                        v.note_sel = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        let idx = v.row_notes()[i];
                        done = Some(Some(v.notes[idx].note.clone()));
                    }
                });
            });
        });
        ui.horizontal(|ui| {
            if ui.button("Date").clicked() {
                done = Some(Some(cd_core::format::short_date_raw(s.today())));
            }
            ui.add_enabled(false, Button::new("View"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    done = Some(None);
                }
                if ui.button("OK").clicked() {
                    match v.note_sel.and_then(|i| v.row_notes().get(i).copied()) {
                        Some(idx) => done = Some(Some(v.notes[idx].note.clone())),
                        None => st.msgs.push_back("Please select a note first.".into()),
                    }
                }
            });
        });
    });
    if !open {
        done = Some(None);
    }
    if let Some(r) = done {
        // FormClosing: item orders fixed (and saved) as in setup mode.
        if let Err(e) = s.quick_paste_close(v) {
            st.msgs.push_back(e.0);
        }
        if let Some(t) = r {
            note_box::give(id, NoteIns::Selection(t));
        }
        st.qp = None;
    }
}

/// FrmAutoNoteCompose for Insert Auto Note (the note goes in at the cursor) or Edit Auto Note.
fn show_compose(ctx: &egui::Context, st: &mut State, s: &mut cd_core::Session) {
    let Some(c) = st.compose.as_mut() else { return };
    if !c.w.started {
        c.w.started = true;
        match s.auto_note_compose_open(&c.before) {
            Ok(x) => c.w.c = x,
            Err(e) => {
                st.msgs.push_back(e.0);
                st.compose = None;
                return;
            }
        }
    }
    let done = match auto_note_compose::show(ctx, &mut c.w) {
        auto_note_compose::Closed::Open => None,
        auto_note_compose::Closed::Saved(t) => Some(Some(t)),
        auto_note_compose::Closed::Cancelled => Some(None),
    };
    if let Some(r) = done {
        if let Err(e) = s.auto_note_compose_close(&c.w.c) {
            st.msgs.push_back(e.0);
        }
        if let Some(t) = r {
            note_box::give(c.id, if c.edit { NoteIns::Edited(t) } else { NoteIns::Selection(t) });
        }
        st.compose = None;
    }
}

/// The patient field windows. Returns true when the module is to be filled again.
fn show_pat_field(ctx: &egui::Context, st: &mut State, s: &mut cd_core::Session) -> bool {
    let Some(e) = st.pat_field.as_mut() else { return false };
    let mut save = false;
    let mut close = false;
    let mut open = true;
    let mut auto_note = false;
    egui::Window::new(e.title()).id(Id::new("nt_patfield")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.label(&e.field.field_name);
        match e.kind {
            PatFieldKind::Text => {
                ui.add(TextEdit::multiline(&mut e.text).desired_width(340.0).desired_rows(4));
                if e.from_ortho && ui.button("Auto Note").clicked() {
                    auto_note = true;
                }
            }
            PatFieldKind::Date | PatFieldKind::Currency => {
                ui.add(TextEdit::singleline(&mut e.text).desired_width(100.0));
            }
            PatFieldKind::Check => {
                ui.checkbox(&mut e.checked, "");
            }
            PatFieldKind::Pick => {
                egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                    ui.set_width(300.0);
                    for i in 0..e.picks.len() {
                        if ui.selectable_label(e.pick_sel == Some(i), &e.picks[i].0).clicked() {
                            e.pick_sel = Some(i);
                        }
                    }
                });
                if ui.button("Clear").clicked() {
                    e.pick_sel = None;
                }
            }
        }
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    if auto_note {
        // butUseAutoNote: the composed note is appended to the text box.
        st.compose = Some(Compose { id: Id::new("nt_patfield_text"), edit: false, before: String::new(), w: ComposeWin::new(Default::default()) });
    }
    if let Some(ins) = take_patfield_ins() {
        e.text.push_str(&ins);
    }
    if st.pat_field_ask {
        let mut answer = None;
        egui::Modal::new(Id::new("nt_patfield_ask")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.label("You will not be able to revert this change because the previous value is hidden.  Continue?");
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                st.pat_field_ask = false;
                return finish_pat_field(st, s, true);
            }
            Some(false) => st.pat_field_ask = false,
            None => {}
        }
        return false;
    }
    if !open || close {
        st.pat_field = None;
        return true;
    }
    if save {
        return finish_pat_field(st, s, false);
    }
    false
}

/// The pat field text box's appended auto note, handed back through the note box channel.
fn take_patfield_ins() -> Option<String> {
    let mut out = None;
    note_box::take_given(Id::new("nt_patfield_text"), |ins| {
        out = Some(match ins {
            NoteIns::Selection(t) | NoteIns::Edited(t) => t,
        })
    });
    out
}

fn finish_pat_field(st: &mut State, s: &mut cd_core::Session, hidden_ok: bool) -> bool {
    let Some(e) = st.pat_field.as_mut() else { return false };
    match s.pat_field_save(e, hidden_ok) {
        Ok(PatFieldSaved::AskHidden) => {
            st.pat_field_ask = true;
            false
        }
        Ok(_) => {
            st.pat_field = None;
            true
        }
        Err(err) => {
            st.msgs.push_back(err.0);
            false
        }
    }
}

fn show_misc(ctx: &egui::Context, st: &mut State, s: &mut cd_core::Session) {
    let Some(m) = st.misc.as_mut() else { return };
    let mut close = false;
    let mut open = true;
    let mut msgs: Vec<String> = vec![];
    match m {
        Misc::ClosePlans { old, ins } => {
            egui::Window::new("Close Payment Plans").id(Id::new("nt_closepp")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label("Running this tool will close all payment plans that have been paid off and have no future charges. ");
                ui.checkbox(old, "Include Old Payment Plans (Formerly \"Patient Payment Plans\". Replaced by Dynamic Payment Plans as of version 23.3)");
                ui.checkbox(ins, "Include Insurance Payment Plans");
                if ui.button("Save").clicked() {
                    match s.pay_plans_auto_close(*old, *ins, None) {
                        Ok(t) => msgs.push(t),
                        Err(e) => msgs.push(e.0),
                    }
                    close = true;
                }
            });
        }
        Misc::Duplicates { count, ask } => {
            egui::Window::new("Clear Duplicate Blockouts").id(Id::new("nt_dupblock")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.horizontal(|ui| {
                    ui.label("Duplicate blockouts:");
                    ui.strong(count.to_string());
                });
                if *count != 0 {
                    ui.label("Click the Clear button to fix the duplicates.");
                }
                ui.horizontal(|ui| {
                    if ui.button("Clear").clicked() {
                        if *count == 0 {
                            msgs.push("There are no duplicates to clear.".into());
                        } else {
                            *ask = true;
                        }
                    }
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
            if *ask {
                let mut answer = None;
                egui::Modal::new(Id::new("nt_dup_ask")).show(ctx, |ui| {
                    ui.label("Clear all duplicates?");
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
                    *ask = false;
                    if yes {
                        match s.duplicate_blockouts_clear(*count) {
                            Ok(()) => msgs.push("Done.".into()),
                            Err(e) => msgs.push(e.0),
                        }
                        *count = s.duplicate_blockout_count().unwrap_or(0);
                    }
                }
            }
        }
        Misc::AtoZ { location, name } => {
            egui::Window::new("Create AtoZ Folder").id(Id::new("nt_atoz")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.set_width(580.0);
                ui.label(
                    "This operation should only be performed directly from the main computer where the database is located. This operation should only be run one time, and will create an A to Z folder which will be automatically shared on the network and will be accessible to everyone. Please do not continue until you understand these conditions. You may want to contact us for assistance.",
                );
                egui::Grid::new("nt_atoz_g").num_columns(2).show(ui, |ui| {
                    ui.label("Location of new folder");
                    ui.add(TextEdit::singleline(location).desired_width(323.0));
                    ui.end_row();
                    ui.label("Folder name");
                    ui.add(TextEdit::singleline(name).desired_width(206.0));
                    ui.end_row();
                });
                if ui.button("Save").clicked() {
                    match s.atoz_folders_create(location, name, true) {
                        Ok(()) => close = true,
                        Err(e) => msgs.push(e.0),
                    }
                }
            });
        }
        Misc::ProcLock { date1, date2 } => {
            egui::Window::new("Procedure Lock Tool").id(Id::new("nt_proclock")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label("Lock all Complete, EC, and EO procedures between the two dates.");
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(date1).desired_width(90.0));
                    ui.label("through");
                    ui.add(TextEdit::singleline(date2).desired_width(90.0));
                });
                if ui.button("OK").clicked() {
                    match s.proc_lock_tool(date1, date2) {
                        Ok(()) => close = true,
                        Err(e) => msgs.push(e.0),
                    }
                }
            });
        }
    }
    st.msgs.extend(msgs);
    if close || !open {
        st.misc = None;
    }
}
