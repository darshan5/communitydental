//! FrmAutoNoteCompose and its prompt windows (FrmAutoNotePromptText, FrmAutoNotePromptList, FrmAutoNotePromptPreview)
//! over the core's step machine (cd_core::auto_note_compose).
use cd_core::auto_note_compose::{Answer, Compose, Kind, Node};
use eframe::egui::{self, vec2};

/// The compose window with its prompt windows' state.
pub struct ComposeWin {
    pub c: Compose,
    /// Loaded from the database (the window's Load) yet.
    pub started: bool,
    /// The prompt window's text box (Text prompts) or preview text.
    prompt_text: String,
    /// The list's selection (One: at most one; Multi: the checked ones).
    sel: Vec<usize>,
    /// The prompt these boxes were filled for (refilled when the prompt changes).
    shown_for: Option<(String, bool, usize)>,
    /// FrmAutoNotePromptPreview: the selected items' text to edit before OK.
    preview: Option<String>,
    /// "Abort autonote entry?" waiting for OK/Cancel.
    ask_abort: bool,
    /// A message box (e.g. "One response must be selected").
    notice: Option<String>,
    /// The tree's selected auto note (by name).
    tree_sel: Option<String>,
    rows: u64,
}

/// What the compose window did this frame.
pub enum Closed {
    Open,
    /// Save: the completed note.
    Saved(String),
    /// Closed without saving.
    Cancelled,
}

impl ComposeWin {
    pub fn new(c: Compose) -> Self {
        ComposeWin { c, started: false, prompt_text: String::new(), sel: vec![], shown_for: None, preview: None, ask_abort: false, notice: None, tree_sel: None, rows: 0 }
    }
}

fn tree_ui(ui: &mut egui::Ui, nodes: &[Node], expanded: &mut Vec<i64>, sel: &mut Option<String>, insert: &mut Option<String>) {
    for n in nodes {
        match n {
            Node::Cat(d, kids) => {
                let open = expanded.contains(&d.def_num);
                let r = egui::CollapsingHeader::new(&d.item_name).id_salt(("anc_cat", d.def_num)).open(Some(open)).show(ui, |ui| {
                    tree_ui(ui, kids, expanded, sel, insert);
                });
                if r.header_response.clicked() {
                    if open {
                        expanded.retain(|x| *x != d.def_num);
                    } else {
                        expanded.push(d.def_num);
                    }
                }
            }
            Node::Note(a) => {
                let is_sel = sel.as_deref() == Some(a.auto_note_name.as_str());
                let r = ui.selectable_label(is_sel, &a.auto_note_name);
                if r.clicked() {
                    *sel = Some(a.auto_note_name.clone());
                }
                if r.double_clicked() {
                    *insert = Some(a.main_text.clone());
                }
            }
        }
    }
}

/// The compose window and, while a prompt is asked, its prompt window. Returns whether it closed and how.
pub fn show(ctx: &egui::Context, w: &mut ComposeWin) -> Closed {
    let mut result = Closed::Open;
    // The compose window.
    let mut open = true;
    let mut insert: Option<String> = None;
    let busy = w.c.ask.is_some();
    egui::Window::new("Compose Auto Note").id(egui::Id::unique("anc_compose")).open(&mut open).collapsible(false).resizable(false).default_pos(egui::pos2(120.0, 120.0)).show(ctx, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label("Auto Notes");
                    egui::ScrollArea::vertical().id_salt("anc_tree").max_height(320.0).show(ui, |ui| {
                        ui.set_min_width(200.0);
                        let tree = w.c.tree.clone();
                        tree_ui(ui, &tree, &mut w.c.expanded, &mut w.tree_sel, &mut insert);
                    });
                    if ui.button("Insert").clicked() {
                        if let Some(name) = &w.tree_sel {
                            insert = find_note(&w.c.tree, name);
                        }
                    }
                });
                ui.vertical(|ui| {
                    let mut text = w.c.text();
                    if ui.add(egui::TextEdit::multiline(&mut text).desired_width(420.0).desired_rows(16)).changed() {
                        w.c.set_text(&text);
                    }
                    ui.horizontal(|ui| {
                        if w.c.can_save() && ui.button("Save").clicked() {
                            result = Closed::Saved(w.c.text());
                        }
                        if ui.button("Cancel").clicked() {
                            result = Closed::Cancelled;
                        }
                    });
                });
            });
        });
        ui.allocate_space(vec2(0.0, 0.0));
    });
    // The prompt window, drawn after the compose window so it is on top (24.3 shows it modal over it).
    if let Some(ask) = w.c.ask.clone() {
        let key = (ask.descript.clone(), ask.can_back, ask.options.len());
        if w.shown_for.as_ref() != Some(&key) {
            w.prompt_text = ask.text.clone();
            w.sel = ask.selected.clone();
            w.shown_for = Some(key);
            w.preview = None;
        }
        let mut answer: Option<Answer> = None;
        let title = if ask.kind == Kind::Text { "Prompt Text" } else { "Prompt List" };
        egui::Window::new(title).id(egui::Id::unique("anc_prompt")).collapsible(false).resizable(false).default_pos(egui::pos2(200.0, 260.0)).show(ctx, |ui| {
            ui.label(&ask.label);
            match ask.kind {
                Kind::Text => {
                    ui.add(egui::TextEdit::multiline(&mut w.prompt_text).desired_width(380.0).desired_rows(4));
                }
                Kind::One | Kind::Multi => {
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        ui.set_min_width(380.0);
                        for (k, o) in ask.options.iter().enumerate() {
                            if ask.kind == Kind::Multi {
                                let mut on = w.sel.contains(&k);
                                if ui.checkbox(&mut on, o).changed() {
                                    if on {
                                        w.sel.push(k);
                                        w.sel.sort();
                                    } else {
                                        w.sel.retain(|x| *x != k);
                                    }
                                }
                            } else {
                                let r = ui.selectable_label(w.sel.contains(&k), o);
                                if r.clicked() {
                                    w.sel = vec![k];
                                }
                                if r.double_clicked() {
                                    answer = Some(Answer::Pick(vec![k]));
                                }
                            }
                        }
                    });
                    if ask.kind == Kind::Multi {
                        ui.horizontal(|ui| {
                            if ui.button("Select All").clicked() {
                                w.sel = (0..ask.options.len()).collect();
                            }
                            if ui.button("Select None").clicked() {
                                w.sel.clear();
                            }
                        });
                    }
                }
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(ask.can_remove, egui::Button::new("Remove Prompt")).clicked() {
                    answer = Some(Answer::Remove);
                }
                if ask.kind == Kind::Text && ui.button("Skip For Now").clicked() {
                    answer = Some(Answer::Skip);
                }
                if ask.kind != Kind::Text && ui.button("Preview").clicked() {
                    if ask.kind == Kind::One && w.sel.is_empty() {
                        w.notice = Some("One response must be selected".into());
                    } else {
                        w.preview = Some(w.sel.iter().filter_map(|&k| ask.options.get(k).cloned()).collect::<Vec<_>>().join(", "));
                    }
                }
                if ask.can_back && ui.button("Back").clicked() {
                    answer = Some(Answer::Back);
                }
                if ui.button("Next").clicked() {
                    answer = Some(match ask.kind {
                        Kind::Text => Answer::Text(w.prompt_text.clone()),
                        _ => Answer::Pick(w.sel.clone()),
                    });
                }
                if ask.kind == Kind::Text && ui.button("OK").clicked() {
                    answer = Some(Answer::Text(w.prompt_text.clone()));
                }
                if ui.button("Exit").clicked() {
                    w.ask_abort = true;
                }
            });
            // Enter in a list (FrmAutoNotePromptList_KeyDown).
            if ask.kind != Kind::Text && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if ask.kind == Kind::One && w.sel.is_empty() {
                    w.notice = Some("One response must be selected".into());
                } else {
                    answer = Some(Answer::Pick(w.sel.clone()));
                }
            }
        });
        if let Some(text) = w.preview.as_mut() {
            let mut done: Option<bool> = None;
            egui::Window::new("Prompt Preview").id(egui::Id::unique("anc_preview")).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.add(egui::TextEdit::multiline(text).desired_width(380.0).desired_rows(4));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
            match done {
                Some(true) => answer = Some(Answer::Text(w.preview.take().unwrap_or_default())),
                Some(false) => w.preview = None,
                None => {}
            }
        }
        if w.ask_abort {
            egui::Window::new("Abort").id(egui::Id::unique("anc_abort")).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label("Abort autonote entry?");
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(Answer::Exit);
                        w.ask_abort = false;
                    }
                    if ui.button("Cancel").clicked() {
                        w.ask_abort = false;
                    }
                });
            });
        }
        if let Some(m) = w.notice.clone() {
            egui::Window::new("Message").id(egui::Id::unique("anc_notice")).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(&m);
                if ui.button("OK").clicked() {
                    w.notice = None;
                }
            });
        }
        if let Some(a) = answer {
            w.shown_for = None;
            w.c.answer(a);
        }
    }
    w.rows += 1;
    if let Some(note) = insert {
        w.tree_sel = None;
        w.c.insert_note(&note);
    }
    if !open && matches!(result, Closed::Open) {
        result = Closed::Cancelled;
    }
    result
}

fn find_note(nodes: &[Node], name: &str) -> Option<String> {
    for n in nodes {
        match n {
            Node::Cat(_, kids) => {
                if let Some(t) = find_note(kids, name) {
                    return Some(t);
                }
            }
            Node::Note(a) if a.auto_note_name == name => return Some(a.main_text.clone()),
            _ => {}
        }
    }
    None
}
