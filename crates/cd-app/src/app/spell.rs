//! Note boxes with 24.3's spell check: misspelled words underlined in red, and a right-click menu with up to five
//! suggestions (or "No Spelling Suggestions"), Add to Dictionary and Disable Spell Check.
use super::shell::Main;
use cd_core::spell::Speller;
use eframe::egui::{self, text::LayoutJob, Color32, FontSelection, Stroke, TextEdit, TextFormat};
use std::sync::Mutex;

/// The session's checker, shared by every note box.
static SPELLER: Mutex<Option<Speller>> = Mutex::new(None);

/// What a note box's menu asked for that needs the database.
#[derive(Clone, Debug, PartialEq)]
pub enum SpellAct {
    Add(String),
    Disable,
}
static ACTIONS: Mutex<Vec<SpellAct>> = Mutex::new(Vec::new());

pub fn set_speller(s: Option<Speller>) {
    *SPELLER.lock().unwrap() = s;
}

fn misspelled(text: &str) -> Vec<(usize, usize)> {
    let mut g = SPELLER.lock().unwrap();
    match g.as_mut() {
        Some(sp) => sp.misspelled(text).into_iter().map(|w| (w.start, w.start + w.text.len())).collect(),
        None => vec![],
    }
}

/// A multiline note box with spell check. `build` sets its size and the rest.
pub fn note(ui: &mut egui::Ui, text: &mut String, build: impl FnOnce(TextEdit) -> TextEdit) -> egui::Response {
    note_colored(ui, text, None, build)
}

/// As [`note`], greyed out (read only) unless `enabled`.
pub fn note_enabled(ui: &mut egui::Ui, enabled: bool, text: &mut String, build: impl FnOnce(TextEdit) -> TextEdit) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| note(ui, text, build)).inner
}

/// As [`note`], filling a rectangle (for windows laid out as 24.3's).
pub fn note_at(ui: &mut egui::Ui, rect: egui::Rect, text: &mut String, build: impl FnOnce(TextEdit) -> TextEdit) -> egui::Response {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| note(ui, text, |t| build(t).desired_width(rect.width()))).inner
}

/// As [`note`], with a text color.
pub fn note_colored(ui: &mut egui::Ui, text: &mut String, color: Option<Color32>, build: impl FnOnce(TextEdit) -> TextEdit) -> egui::Response {
    note_full(ui, text, color, super::note_box::NoteOpts::default(), build)
}

/// As [`note`], for a box with its own quick paste type and (when 24.3's box has HasAutoNotes) Insert Auto Note.
pub fn note_qp(ui: &mut egui::Ui, text: &mut String, opts: super::note_box::NoteOpts, build: impl FnOnce(TextEdit) -> TextEdit) -> egui::Response {
    note_full(ui, text, None, opts, build)
}

/// As [`note_qp`], greyed out (read only) unless `enabled`.
pub fn note_qp_enabled(ui: &mut egui::Ui, enabled: bool, text: &mut String, opts: super::note_box::NoteOpts, build: impl FnOnce(TextEdit) -> TextEdit) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| note_qp(ui, text, opts, build)).inner
}

/// As [`note_qp`], filling a rectangle.
pub fn note_qp_at(ui: &mut egui::Ui, rect: egui::Rect, text: &mut String, opts: super::note_box::NoteOpts, build: impl FnOnce(TextEdit) -> TextEdit) -> egui::Response {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| note_qp(ui, text, opts, |t| build(t).desired_width(rect.width()))).inner
}

fn note_full(ui: &mut egui::Ui, text: &mut String, color: Option<Color32>, opts: super::note_box::NoteOpts, build: impl FnOnce(TextEdit) -> TextEdit) -> egui::Response {
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let s = buf.as_str();
        let font = FontSelection::default().resolve(ui.style());
        let color = color.unwrap_or_else(|| ui.visuals().text_color());
        let plain = TextFormat::simple(font.clone(), color);
        let mut bad = plain.clone();
        bad.underline = Stroke::new(1.5, Color32::from_rgb(220, 38, 38));
        let mut job = LayoutJob::default();
        let mut at = 0;
        for (a, b) in misspelled(s) {
            job.append(&s[at..a], 0.0, plain.clone());
            job.append(&s[a..b], 0.0, bad.clone());
            at = b;
        }
        job.append(&s[at..], 0.0, plain);
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let out = build(TextEdit::multiline(text)).layouter(&mut layouter).show(ui);
    let resp = out.response.response.clone();
    let id = resp.id.with("spell_word");
    // Where the right click was: the misspelled word under it, if any.
    if resp.secondary_clicked() {
        let word = ui.ctx().pointer_interact_pos().and_then(|p| {
            let c = out.galley.cursor_from_pos(p - out.galley_pos).index.0;
            let s = text.as_str();
            let byte = s.char_indices().nth(c).map_or(s.len(), |x| x.0);
            misspelled(s).into_iter().find(|(a, b)| *a <= byte && byte < *b)
        });
        ui.ctx().data_mut(|d| d.insert_temp(id, word));
    }
    super::note_box::after_show(ui, text, &out, opts);
    let word: Option<(usize, usize)> = ui.ctx().data(|d| d.get_temp(id)).flatten();
    let word = word.filter(|(a, b)| *b <= text.len() && text.is_char_boundary(*a) && text.is_char_boundary(*b));
    let mut replace: Option<String> = None;
    let enabled = ui.is_enabled();
    resp.context_menu(|ui| {
        if let Some((a, b)) = word {
            let w = text[a..b].to_string();
            let sugg = SPELLER.lock().unwrap().as_ref().map(|s| s.suggest(&w)).unwrap_or_default();
            if sugg.is_empty() {
                ui.add_enabled(false, egui::Button::new("No Spelling Suggestions"));
            }
            for s in sugg {
                if ui.button(&s).clicked() {
                    replace = Some(s);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Add to Dictionary").clicked() {
                ACTIONS.lock().unwrap().push(SpellAct::Add(w.clone()));
                ui.close();
            }
            if ui.button("Disable Spell Check").clicked() {
                ACTIONS.lock().unwrap().push(SpellAct::Disable);
                ui.close();
            }
            ui.separator();
        }
        super::note_box::menu(ui, resp.id, text, opts, enabled);
    });
    if let (Some(r), Some((a, b))) = (replace, word) {
        text.replace_range(a..b, &r);
        ui.ctx().data_mut(|d| d.remove::<Option<(usize, usize)>>(id));
    }
    resp
}

/// The disable question, open while it is asked.
static ASK_DISABLE: Mutex<bool> = Mutex::new(false);

impl Main {
    /// Carries out what note boxes asked: Add to Dictionary, and Disable Spell Check after OK.
    pub(super) fn show_spell(&mut self, ctx: &egui::Context) {
        let acts: Vec<SpellAct> = std::mem::take(&mut *ACTIONS.lock().unwrap());
        for a in acts {
            match a {
                SpellAct::Add(w) => {
                    let mut g = SPELLER.lock().unwrap();
                    if let Some(sp) = g.as_mut() {
                        if let Err(e) = self.session.spell_add_word(sp, &w) {
                            self.info = Some(e.0);
                        }
                    }
                }
                SpellAct::Disable => *ASK_DISABLE.lock().unwrap() = true,
            }
        }
        if *ASK_DISABLE.lock().unwrap() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("spell_disable")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label("This will disable spell checking.  To re-enable, go to Setup | Spell Check and check the \"Spell Check Enabled\" box.");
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
                *ASK_DISABLE.lock().unwrap() = false;
                if yes {
                    let mut g = SPELLER.lock().unwrap();
                    if let Some(sp) = g.as_mut() {
                        if let Err(e) = self.session.spell_disable(sp) {
                            self.info = Some(e.0);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub fn speller_for_test(sp: Speller) {
    set_speller(Some(sp));
}

/// Setup > Spell Check.
#[derive(Default)]
pub(super) struct SpellSetupState {
    pub(super) v: cd_core::spell::SpellSetup,
    selected: Option<usize>,
    editing: Option<(usize, String)>,
    notice: Option<String>,
}

impl Main {
    pub(super) fn open_spell_setup(&mut self) -> super::Outcome<()> {
        let v = self.session.spell_setup_open().map_err(|e| e.0)?;
        self.spell_setup = Some(Box::new(SpellSetupState { v, ..Default::default() }));
        Ok(())
    }

    pub(super) fn show_spell_setup(&mut self, ctx: &egui::Context) {
        let Some(st) = &mut self.spell_setup else { return };
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("spell_setup_notice")).show(ctx, |ui| {
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return;
        }
        if let Some((i, text)) = &mut st.editing {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("spell_setup_edit")).show(ctx, |ui| {
                ui.label("Edit word");
                ui.add(TextEdit::singleline(text).desired_width(240.0));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(ok) = answer {
                let (i, text) = (*i, text.clone());
                st.editing = None;
                if ok {
                    if let Err(e) = s.spell_setup_edit(&mut st.v, i, &text) {
                        st.notice = Some(e.0);
                    }
                }
            }
            return;
        }
        let mut open = true;
        let (mut add, mut delete, mut close) = (false, false, false);
        let mut dbl: Option<usize> = None;
        egui::Window::new("Spell Check").id(egui::Id::unique("spell_setup")).default_size([360.0, 480.0]).open(&mut open).show(ctx, |ui| {
            ui.add_enabled(!st.v.locked, egui::Checkbox::new(&mut st.v.enabled, "Spell Check Enabled"));
            if st.v.locked {
                ui.label(egui::RichText::new("Spell check is disabled while the foreign language input method editor compatibility is on.").color(Color32::DARK_RED));
            }
            ui.label("Custom Words");
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for (i, w) in st.v.words.iter().enumerate() {
                    let r = ui.selectable_label(st.selected == Some(i), &w.word_text);
                    if r.clicked() {
                        st.selected = Some(i);
                    }
                    if r.double_clicked() {
                        dbl = Some(i);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut st.v.new_word).desired_width(180.0));
                add = ui.button("Add").clicked();
            });
            ui.horizontal(|ui| {
                delete = ui.button("Delete").clicked();
                close = ui.button("Close").clicked();
            });
        });
        if add {
            if let Err(e) = s.spell_setup_add(&mut st.v) {
                st.notice = Some(e.0);
            }
        }
        if delete {
            match s.spell_setup_delete(&mut st.v, st.selected) {
                Ok(()) => st.selected = None,
                Err(e) => st.notice = Some(e.0),
            }
        }
        if let Some(i) = dbl {
            st.editing = Some((i, st.v.words[i].word_text.clone()));
        }
        if !open || close {
            if let Err(e) = s.spell_setup_close(&st.v) {
                self.info = Some(e.0);
            }
            self.spell_setup = None;
            set_speller(self.session.speller().ok());
        }
    }
}
