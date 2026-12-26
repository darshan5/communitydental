//! The tools every note box shares (24.3's ODtextBox): the right-click menu's Insert Date (Ctrl+D), Insert Quick
//! Paste Note (Ctrl+Q), Insert Auto Note (boxes with HasAutoNotes), Cut, Copy, Paste and Edit Auto Note (when the
//! text holds an auto note prompt), and the inline quick paste: "?abbr" typed alone becomes its note.
//! The quick paste and auto note windows are shown by the main window ([`super::note_tools`]), which hands the
//! chosen text back to the box it came from.
use cd_model::{QuickPasteCat, QuickPasteNote};
use eframe::egui::{self, text::CCursor, text_selection::CCursorRange, Id, Key, Modifiers};
use std::sync::Mutex;

/// A note box's own settings: its EnumQuickPasteType (which category Ctrl+Q opens on and which notes inline
/// abbreviations use) and whether Insert Auto Note is offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoteOpts {
    pub qp_type: i32,
    pub auto_notes: bool,
}

impl NoteOpts {
    pub const fn qp(qp_type: i32) -> Self {
        NoteOpts { qp_type, auto_notes: false }
    }
    pub const fn qp_auto(qp_type: i32) -> Self {
        NoteOpts { qp_type, auto_notes: true }
    }
}

/// What a box asked the main window to open.
#[derive(Clone, Debug, PartialEq)]
pub enum NoteReq {
    QuickPaste(i32),
    AutoNote,
    /// Edit Auto Note on the selected text, or the whole text.
    EditAutoNote(String),
    /// A message box.
    Msg(String),
}

/// Text handed back to a box.
#[derive(Clone, Debug, PartialEq)]
pub enum NoteIns {
    /// Replaces the selection (or goes in at the cursor).
    Selection(String),
    /// Edit Auto Note's result: replaces the selection, or the whole text when nothing was selected.
    Edited(String),
}

/// The quick paste categories and notes, as the main window last read them.
static QP_CACHE: Mutex<Option<(Vec<QuickPasteCat>, Vec<QuickPasteNote>)>> = Mutex::new(None);
static REQUEST: Mutex<Option<(Id, NoteReq)>> = Mutex::new(None);
static INSERTS: Mutex<Vec<(Id, NoteIns)>> = Mutex::new(Vec::new());

pub fn set_quick_paste_cache(cats: Vec<QuickPasteCat>, notes: Vec<QuickPasteNote>) {
    *QP_CACHE.lock().unwrap() = Some((cats, notes));
}

/// The open request, taken by the main window.
pub fn take_request() -> Option<(Id, NoteReq)> {
    REQUEST.lock().unwrap().take()
}

pub(super) fn request(id: Id, r: NoteReq) {
    *REQUEST.lock().unwrap() = Some((id, r));
}

/// Hands text back to the box with this id (applied when it is next drawn).
pub fn give(id: Id, ins: NoteIns) {
    INSERTS.lock().unwrap().push((id, ins));
}

/// Text handed back to an id that is not a note box (a window's own text box).
pub fn take_given(id: Id, mut f: impl FnMut(NoteIns)) {
    let mine: Vec<NoteIns> = {
        let mut g = INSERTS.lock().unwrap();
        let (m, rest): (Vec<_>, Vec<_>) = g.drain(..).partition(|(i, _)| *i == id);
        *g = rest;
        m.into_iter().map(|x| x.1).collect()
    };
    for i in mine {
        f(i);
    }
}

/// The box's selection as characters (start, end), from the last frame it was focused.
fn selection(ctx: &egui::Context, id: Id, text: &str) -> (usize, usize) {
    let n = text.chars().count();
    let (a, b): (usize, usize) = ctx.data(|d| d.get_temp(id.with("nb_sel"))).unwrap_or((n, n));
    (a.min(b).min(n), a.max(b).min(n))
}

fn byte_at(text: &str, ch: usize) -> usize {
    text.char_indices().nth(ch).map_or(text.len(), |x| x.0)
}

fn set_cursor(ctx: &egui::Context, id: Id, at: usize) {
    if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
        st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
        st.store(ctx, id);
    }
    ctx.data_mut(|d| d.insert_temp(id.with("nb_sel"), (at, at)));
}

/// SelectedText=value: the selection replaced, the cursor after it.
fn replace_selection(ctx: &egui::Context, id: Id, text: &mut String, value: &str) {
    let (a, b) = selection(ctx, id, text);
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    text.replace_range(ba..bb, value);
    set_cursor(ctx, id, a + value.chars().count());
}

fn selected_text(ctx: &egui::Context, id: Id, text: &str) -> String {
    let (a, b) = selection(ctx, id, text);
    text[byte_at(text, a)..byte_at(text, b)].to_string()
}

/// DateTime.Today.ToShortDateString().
fn today_text() -> String {
    cd_core::format::short_date_raw(chrono::Local::now().date_naive())
}

/// After the box is drawn: the selection kept, text handed back put in, Ctrl+D and Ctrl+Q, and the inline quick paste.
pub fn after_show(ui: &egui::Ui, text: &mut String, out: &egui::text_edit::TextEditOutput, opts: NoteOpts) {
    let ctx = ui.ctx().clone();
    let id = out.response.response.id;
    if let Some(r) = out.cursor_range {
        ctx.data_mut(|d| d.insert_temp(id.with("nb_sel"), (r.primary.index.0, r.secondary.index.0)));
    }
    let mine: Vec<NoteIns> = {
        let mut g = INSERTS.lock().unwrap();
        let (m, rest): (Vec<_>, Vec<_>) = g.drain(..).partition(|(i, _)| *i == id);
        *g = rest;
        m.into_iter().map(|x| x.1).collect()
    };
    for ins in mine {
        match ins {
            NoteIns::Selection(v) => replace_selection(&ctx, id, text, &v),
            NoteIns::Edited(v) => {
                if selected_text(&ctx, id, text).is_empty() {
                    *text = v;
                    let n = text.chars().count();
                    set_cursor(&ctx, id, n);
                } else {
                    replace_selection(&ctx, id, text, &v);
                }
            }
        }
        ctx.request_repaint();
    }
    if !ui.is_enabled() {
        return;
    }
    if out.response.response.has_focus() {
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::D)) {
            replace_selection(&ctx, id, text, &today_text());
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Q)) {
            request(id, NoteReq::QuickPaste(opts.qp_type));
        }
    }
    // OnKeyUp's inline auto notes (HasInlineAutoNotesEnabled): QuickPasteNotes.Substitute.
    if out.response.response.changed() {
        let new = match QP_CACHE.lock().unwrap().as_ref() {
            Some((c, n)) => cd_core::setup_clinical::quick_paste_substitute_in(c, n, text, opts.qp_type),
            None => text.clone(),
        };
        if new != *text {
            let caret = out.cursor_range.map(|r| r.primary.index.0).unwrap_or(0);
            let (old_len, new_len) = (text.chars().count() as i64, new.chars().count() as i64);
            *text = new;
            set_cursor(&ctx, id, (caret as i64 + new_len - old_len).max(0) as usize);
        }
    }
}

/// The right-click menu's items after the spelling ones.
pub fn menu(ui: &mut egui::Ui, id: Id, text: &mut String, opts: NoteOpts, enabled: bool) {
    let ctx = ui.ctx().clone();
    let ro = |ui: &mut egui::Ui| {
        request(id, NoteReq::Msg("This feature is currently disabled due to this text box being read only.".into()));
        ui.close();
    };
    if ui.add(egui::Button::new("Insert Date").shortcut_text("Ctrl+D")).clicked() {
        if !enabled {
            return ro(ui);
        }
        replace_selection(&ctx, id, text, &today_text());
        ui.close();
    }
    if ui.add(egui::Button::new("Insert Quick Paste Note").shortcut_text("Ctrl+Q")).clicked() {
        if !enabled {
            return ro(ui);
        }
        request(id, NoteReq::QuickPaste(opts.qp_type));
        ui.close();
    }
    if opts.auto_notes && ui.button("Insert Auto Note").clicked() {
        if !enabled {
            return ro(ui);
        }
        request(id, NoteReq::AutoNote);
        ui.close();
    }
    ui.separator();
    let sel = selected_text(&ctx, id, text);
    if ui.add_enabled(!sel.is_empty(), egui::Button::new("Cut").shortcut_text("Ctrl+X")).clicked() {
        if !enabled {
            return ro(ui);
        }
        let _ = arboard::Clipboard::new().and_then(|mut c| c.set_text(sel.clone()));
        replace_selection(&ctx, id, text, "");
        ui.close();
    }
    if ui.add_enabled(!sel.is_empty(), egui::Button::new("Copy").shortcut_text("Ctrl+C")).clicked() {
        let _ = arboard::Clipboard::new().and_then(|mut c| c.set_text(sel.clone()));
        ui.close();
    }
    if ui.add(egui::Button::new("Paste").shortcut_text("Ctrl+V")).clicked() {
        if !enabled {
            return ro(ui);
        }
        if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            replace_selection(&ctx, id, text, &t);
        }
        ui.close();
    }
    // Edit Auto Note: the selection (or the text) holds [Prompt:"name"].
    let cur = if sel.is_empty() { text.clone() } else { sel };
    if has_prompt(&cur) && ui.button("Edit Auto Note").clicked() {
        if !enabled {
            return ro(ui);
        }
        request(id, NoteReq::EditAutoNote(cur));
        ui.close();
    }
}

/// Regex.IsMatch(text, @"\[Prompt:""[a-zA-Z_0-9 ]+""\]").
pub fn has_prompt(text: &str) -> bool {
    let mut rest = text;
    while let Some(i) = rest.find("[Prompt:\"") {
        let after = &rest[i + 9..];
        let n = after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ' ').count();
        if n > 0 && after[n..].starts_with("\"]") {
            return true;
        }
        rest = &rest[i + 1..];
    }
    false
}
