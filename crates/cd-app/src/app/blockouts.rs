//! The appointment book's Blockout menu (right-click on an empty slot) and FormScheduleBlockEdit, on
//! cd_core::blockouts. Edit Blockout Types opens Definitions on Blockout Types; Blockout Cut-Copy-Paste is
//! FormBlockoutCutCopyPaste with its static clipboard.
use super::shell::Main;
use super::Outcome;
use cd_core::blockouts::{Blockout, BlockoutEdit, BlockoutSave};
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

/// A choice from the Blockout menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockAct {
    Add,
    Edit,
    Cut,
    Copy,
    Paste,
    Delete,
    ClearOp,
    ClearDay,
    /// Clear All Blockouts for Day, Clinic only (clinics on).
    ClearClinic,
    /// Blockout Cut-Copy-Paste.
    CutCopyPaste,
    Types,
}

/// FormBlockoutCutCopyPaste's static clipboard (kept between openings, emptied when the view changes).
static CCP_CLIP: std::sync::Mutex<cd_core::blockouts::BlockoutClip> = std::sync::Mutex::new(cd_core::blockouts::BlockoutClip { start: None, end: None, view_num: 0 });

/// FormBlockoutCutCopyPaste's window state.
pub(super) struct CcpWin {
    pub date: chrono::NaiveDate,
    pub view_num: i64,
    pub weekend: bool,
    pub replace: bool,
    pub repeat: String,
    /// Clear Day's question.
    pub ask_clear: Option<String>,
    pub message: Option<String>,
}

/// The blockout window or question showing over the book.
pub(super) enum BlockoutUi {
    /// The edit window, its replace question and its message.
    Edit { e: BlockoutEdit, ask: Option<String>, ask_delete: bool, error: Option<String> },
    /// A clear question (OK clears): the operatory (0 for the whole day, -1 for the clicked operatory's clinic) and the date.
    Clear { op: i64, date: chrono::NaiveDate },
    /// Blockout Cut-Copy-Paste.
    Ccp(CcpWin),
    /// Paste's replace question: where it goes.
    PasteAsk { op: i64, at: chrono::NaiveDateTime, text: String },
    Notice(String),
}

impl Main {
    /// Runs a Blockout menu choice for the clicked operatory and time.
    pub(super) fn blockout_action(&mut self, op: i64, at: chrono::NaiveDateTime, act: BlockAct) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        self.schedule.block_menu = None;
        let incr = self.schedule.day.as_ref().map_or(10, |d| d.increment);
        let clicked = self.session.blockout_at(at, op).map_err(|e| e.0)?;
        let notice = |m: &mut Main, text: String| m.schedule.blockout = Some(BlockoutUi::Notice(text));
        match act {
            BlockAct::Add => match self.session.blockout_new(at, op, incr) {
                Ok(e) => self.schedule.blockout = Some(BlockoutUi::Edit { e, ask: None, ask_delete: false, error: None }),
                Err(e) => notice(self, e.0),
            },
            BlockAct::Edit => match clicked {
                Some(b) => match self.session.blockout_open(&b) {
                    Ok(e) => self.schedule.blockout = Some(BlockoutUi::Edit { e, ask: None, ask_delete: false, error: None }),
                    Err(e) => notice(self, e.0),
                },
                None => notice(self, "Blockout not found.".into()),
            },
            BlockAct::Cut | BlockAct::Copy => match clicked {
                Some(b) => {
                    let r = if act == BlockAct::Cut { self.session.blockout_cut(&b) } else { self.session.blockout_copy(&b) };
                    match r {
                        Ok(clip) => self.schedule.blockout_clip = Some(clip),
                        Err(e) => notice(self, e.0),
                    }
                }
                None => notice(self, "Blockout not found.".into()),
            },
            BlockAct::Paste => {
                if let Some(clip) = self.schedule.blockout_clip.clone() {
                    self.blockout_paste(&clip, op, at, None);
                }
            }
            BlockAct::Delete => match clicked {
                Some(b) => {
                    if let Err(e) = self.session.blockout_delete(&b) {
                        notice(self, e.0);
                    }
                }
                None => notice(self, "Blockout not found.".into()),
            },
            BlockAct::ClearOp => {
                if self.session.has_permission(cd_model::EnumPermType::Blockouts).unwrap_or(false) {
                    self.schedule.blockout = Some(BlockoutUi::Clear { op, date: at.date() });
                } else {
                    notice(self, "Not authorized.".into());
                }
            }
            BlockAct::ClearDay => {
                if self.session.has_permission(cd_model::EnumPermType::Blockouts).unwrap_or(false) {
                    self.schedule.blockout = Some(BlockoutUi::Clear { op: 0, date: at.date() });
                } else {
                    notice(self, "Not authorized.".into());
                }
            }
            BlockAct::ClearClinic => {
                if self.session.has_permission(cd_model::EnumPermType::Blockouts).unwrap_or(false) {
                    self.schedule.blockout = Some(BlockoutUi::Clear { op: -op.max(1), date: at.date() });
                } else {
                    notice(self, "Not authorized.".into());
                }
            }
            BlockAct::CutCopyPaste => {
                if self.session.has_permission(cd_model::EnumPermType::Blockouts).unwrap_or(false) {
                    let view_num = self.schedule.view.unwrap_or(0);
                    CCP_CLIP.lock().unwrap_or_else(|e| e.into_inner()).open_for_view(view_num);
                    let date = at.date();
                    self.schedule.blockout = Some(BlockoutUi::Ccp(CcpWin { date, view_num, weekend: cd_core::blockouts::is_weekend(date), replace: true, repeat: "1".into(), ask_clear: None, message: None }));
                } else {
                    notice(self, "Not authorized.".into());
                }
            }
            BlockAct::Types => self.open_defs_at(cd_model::DefCat::BlockoutTypes),
        }
        self.after_change()
    }

    fn blockout_paste(&mut self, clip: &Blockout, op: i64, at: chrono::NaiveDateTime, replace: Option<bool>) {
        let incr = self.schedule.day.as_ref().map_or(10, |d| d.increment);
        match self.session.blockout_paste(clip, at, op, incr, replace) {
            Ok(BlockoutSave::Done) => {}
            Ok(BlockoutSave::Ask(text)) => self.schedule.blockout = Some(BlockoutUi::PasteAsk { op, at, text }),
            Err(e) => self.schedule.blockout = Some(BlockoutUi::Notice(e.0)),
        }
    }

    /// The blockout window or question, if one is showing.
    pub(super) fn show_blockout(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(ui_state) = self.schedule.blockout.as_mut() else { return Ok(()) };
        let mut close = false;
        let mut changed = false;
        let mut paste_again: Option<(i64, chrono::NaiveDateTime, bool)> = None;
        let mut new_notice: Option<String> = None;
        match ui_state {
            BlockoutUi::Notice(text) => {
                egui::Modal::new(egui::Id::unique("blockout_notice")).show(ctx, |ui| {
                    ui.label(text.as_str());
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                });
            }
            BlockoutUi::Clear { op, date } => {
                let text = if *op == 0 {
                    "Clear all blockouts for day? (This may include blockouts not shown in the current appointment view)"
                } else if *op < 0 {
                    "Clear all blockouts for day for this clinic?"
                } else {
                    "Clear all blockouts for day in this operatory?"
                };
                let (op, date) = (*op, *date);
                egui::Modal::new(egui::Id::unique("blockout_clear")).show(ctx, |ui| {
                    ui.label(text);
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            let r = if op == 0 {
                                self.session.blockout_clear_day(date)
                            } else if op < 0 {
                                let clinic = self.session.db.select_one::<cd_model::Operatory>(-op).ok().flatten().map(|o| o.clinic_num).unwrap_or(0);
                                self.session.blockout_clear_clinic(clinic, date)
                            } else {
                                self.session.blockout_clear_op(op, date)
                            };
                            if let Err(e) = r {
                                new_notice = Some(e.0);
                            }
                            changed = true;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            BlockoutUi::Ccp(w) => {
                let mut clip = CCP_CLIP.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let mut clip_changed = false;
                egui::Modal::new(egui::Id::unique("blockout_ccp")).show(ctx, |ui| {
                    ui.set_width(300.0);
                    ui.label(RichText::new("Blockout Cut-Copy-Paste").strong().size(15.0));
                    if let Some(q) = w.ask_clear.clone() {
                        ui.label(q);
                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() {
                                if let Err(e) = self.session.blockout_clear_day_window(w.date) {
                                    new_notice = Some(e.0);
                                }
                                changed = true;
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                w.ask_clear = None;
                            }
                        });
                        return;
                    }
                    if let Some(m) = w.message.clone() {
                        ui.label(m);
                        if ui.button("OK").clicked() {
                            w.message = None;
                        }
                        return;
                    }
                    if ui.button("Clear Day").clicked() {
                        match self.session.blockout_clear_day_question() {
                            Ok(q) => w.ask_clear = Some(q),
                            Err(e) => w.message = Some(e.0),
                        }
                    }
                    ui.group(|ui| {
                        ui.set_width(270.0);
                        ui.label(RichText::new("Copy").strong());
                        ui.label("Copying only applies to the visible operatories for the current appointment view. It also does not copy to a different operatory.");
                        ui.label("Clipboard Contents");
                        let mut text = clip.text();
                        ui.add_enabled(false, TextEdit::singleline(&mut text).desired_width(180.0));
                        if ui.add(Button::new("Copy Day").min_size(vec2(75.0, 24.0))).clicked() {
                            clip.copy_day(w.date);
                            clip_changed = true;
                            close = true;
                        }
                        if ui.add(Button::new("Copy Week").min_size(vec2(75.0, 24.0))).clicked() {
                            clip.copy_week(w.date, w.weekend);
                            clip_changed = true;
                            close = true;
                        }
                    });
                    ui.checkbox(&mut w.weekend, "Include Weekends");
                    ui.group(|ui| {
                        ui.set_width(270.0);
                        ui.label(RichText::new("Paste").strong());
                        ui.checkbox(&mut w.replace, "Replace Existing");
                        let mut run: Option<Option<String>> = None;
                        if ui.add(Button::new("Paste").min_size(vec2(75.0, 24.0))).clicked() {
                            run = Some(None);
                        }
                        ui.horizontal(|ui| {
                            if ui.add(Button::new("Repeat").min_size(vec2(75.0, 24.0))).clicked() {
                                run = Some(Some(w.repeat.clone()));
                            }
                            ui.label("#");
                            ui.add(TextEdit::singleline(&mut w.repeat).desired_width(40.0));
                        });
                        if let Some(rep) = run {
                            match self.session.blockout_ccp_paste(&clip, w.date, w.weekend, w.replace, rep.as_deref()) {
                                Ok(None) => {
                                    changed = true;
                                    close = true;
                                }
                                Ok(Some(msg)) => {
                                    changed = true;
                                    w.message = Some(msg);
                                }
                                Err(e) => w.message = Some(e.0),
                            }
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked() {
                            close = true;
                        }
                    });
                });
                if clip_changed {
                    *CCP_CLIP.lock().unwrap_or_else(|e| e.into_inner()) = clip;
                }
                if changed && !close {
                    // The overlap message: the window stays; refresh the book underneath.
                    self.schedule.block_menu = None;
                    let _ = self.after_change();
                    return Ok(());
                }
            }
            BlockoutUi::PasteAsk { op, at, text } => {
                let (op, at) = (*op, *at);
                egui::Modal::new(egui::Id::unique("blockout_paste_ask")).show(ctx, |ui| {
                    ui.label(text.as_str());
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            paste_again = Some((op, at, true));
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            BlockoutUi::Edit { e, ask, ask_delete, error } => {
                let (mut save, mut cancel, mut delete) = (false, false, false);
                let mut answer: Option<bool> = None;
                let mut del_answer: Option<bool> = None;
                egui::Modal::new(egui::Id::unique("blockout_edit")).show(ctx, |ui| {
                    ui.set_min_width(420.0);
                    ui.label(RichText::new("Edit Blockout").strong().size(15.0));
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.label("Type");
                            egui::ScrollArea::vertical().id_salt("bo_types").max_height(160.0).show(ui, |ui| {
                                for (i, d) in e.types.iter().enumerate() {
                                    if ui.selectable_label(e.type_index == i, &d.item_name).clicked() {
                                        e.type_index = i;
                                    }
                                }
                            });
                        });
                        ui.vertical(|ui| {
                            ui.label("Operatories");
                            egui::ScrollArea::vertical().id_salt("bo_ops").max_height(160.0).show(ui, |ui| {
                                for (i, o) in e.op_list.iter().enumerate() {
                                    ui.checkbox(&mut e.op_selected[i], &o.op_name);
                                }
                            });
                        });
                    });
                    egui::Grid::new("bo_times").num_columns(2).show(ui, |ui| {
                        for (label, text) in [("Start Time", &mut e.start), ("Stop Time", &mut e.stop)] {
                            ui.label(label);
                            ui.horizontal(|ui| {
                                ui.add(TextEdit::singleline(text).desired_width(80.0));
                                egui::ComboBox::from_id_salt(label).selected_text("").width(20.0).show_ui(ui, |ui| {
                                    for t in &e.times {
                                        if ui.selectable_label(false, t).clicked() {
                                            *text = t.clone();
                                        }
                                    }
                                });
                            });
                            ui.end_row();
                        }
                        ui.label("Note");
                        ui.add(TextEdit::multiline(&mut e.note).desired_width(280.0).desired_rows(3));
                        ui.end_row();
                    });
                    if let Some(err) = error.as_ref() {
                        ui.colored_label(Color32::DARK_RED, err);
                    }
                    if let Some(q) = ask.as_ref() {
                        ui.label(q);
                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() {
                                answer = Some(true);
                            }
                            if ui.button("Cancel").clicked() {
                                answer = Some(false);
                            }
                        });
                    } else if *ask_delete {
                        ui.label("Delete Blockout?");
                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() {
                                del_answer = Some(true);
                            }
                            if ui.button("Cancel").clicked() {
                                del_answer = Some(false);
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            delete = ui.button("Delete").clicked();
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                            });
                        });
                    }
                });
                let run = |s: &mut cd_core::Session, e: &mut BlockoutEdit, replace: Option<bool>, ask: &mut Option<String>, error: &mut Option<String>, close: &mut bool, changed: &mut bool| match s.blockout_save(e, replace) {
                    Ok(BlockoutSave::Done) => {
                        *close = true;
                        *changed = true;
                    }
                    Ok(BlockoutSave::Ask(q)) => *ask = Some(q),
                    Err(err) => *error = Some(err.0),
                };
                if save {
                    *error = None;
                    run(&mut self.session, e, None, ask, error, &mut close, &mut changed);
                }
                if let Some(a) = answer {
                    *ask = None;
                    if a {
                        run(&mut self.session, e, Some(true), ask, error, &mut close, &mut changed);
                    }
                }
                if delete {
                    *ask_delete = true;
                }
                if let Some(a) = del_answer {
                    *ask_delete = false;
                    if a {
                        if let Err(err) = self.session.blockout_delete_edit(e) {
                            *error = Some(err.0);
                        } else {
                            close = true;
                            changed = true;
                        }
                    }
                }
                if cancel {
                    close = true;
                }
            }
        }
        if let Some((op, at, yes)) = paste_again {
            self.schedule.blockout = None;
            if let Some(clip) = self.schedule.blockout_clip.clone() {
                self.blockout_paste(&clip, op, at, Some(yes));
            }
            return self.after_change();
        }
        if close {
            self.schedule.blockout = new_notice.map(BlockoutUi::Notice);
        }
        if changed {
            self.schedule.block_menu = None;
            return self.after_change();
        }
        Ok(())
    }
}
