//! The Perio Chart window: the exam list with Add, Copy Previous, Default, Delete and the exam window; notes; the
//! grid painted as 24.3's (teeth 1-16 above, 32-17 below, facial and lingual rows, previous exams greyed, red values,
//! the bleeding/suppuration/plaque/calculus marks, skipped teeth shaded); entry by keyboard or the keypad with
//! auto-advance; the indexes, counts and red thresholds; Print, Save to Images, Setup (the default probing depths)
//! and the four flag colors. Graphical and voice entry are greyed out.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::perio::{self, Advance, Chart, Direction, Key, PerioView};
use eframe::egui::{self, pos2, vec2, Button, Color32, FontId, Rect, RichText, Sense, Stroke, TextEdit};

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Copy,
    Delete,
}

pub(super) struct PerioState {
    pub(super) v: PerioView,
    ask: Option<Ask>,
    notice: Option<String>,
    /// The exam window: date, provider index, note.
    edit: Option<(String, usize, String)>,
    notes_focused: bool,
    /// Bleeding, suppuration, plaque, calculus colors (MiscColors definitions).
    colors: [Color32; 4],
    drag: bool,
    /// FormPerioSetup's four rows while it is open.
    setup: Option<[String; 4]>,
    /// Save to Images finished ("Saved.").
    saved: bool,
}

const W_LEFT: f32 = 72.0;
const W_TOOTH: f32 = 33.0;
const H_PROB: f32 = 15.0;
const H_SHORT: f32 = 12.0;
const H_TOOTH: f32 = 16.0;

/// FillPosArrays: the top of each row and the left of each column.
fn positions() -> (Vec<f32>, Vec<f32>, f32, f32) {
    let mut rows = vec![0f32; perio::ROWS];
    let mut y = 0.0;
    let h = |row: usize| if Chart::row_seq(row as i32) == Some(perio::PROB) { H_PROB + 1.0 } else { H_SHORT + 1.0 };
    // Upper facial (rows 0-10 drawn from the bottom row up), the maxillary teeth, upper lingual, lower lingual
    // (bottom up), the mandibular teeth, lower facial.
    for r in 0..11usize {
        rows[r] = y;
        y += h(r);
    }
    rows[perio::ROW_TEETH_MAX] = y;
    y += H_TOOTH + 1.0;
    for r in 12..21usize {
        rows[r] = y;
        y += h(r);
    }
    y += 1.0;
    for r in 21..31usize {
        rows[r] = y;
        y += h(r);
    }
    rows[perio::ROW_TEETH_MAND] = y;
    y += H_TOOTH + 1.0;
    for r in 32..43usize {
        rows[r] = y;
        y += h(r);
    }
    let mut cols = vec![0f32; perio::COLS];
    let mut x = 1.0 + W_LEFT + 1.0;
    for i in 0..16 {
        cols[i * 3 + 1] = x;
        cols[i * 3 + 2] = x + W_TOOTH / 3.0;
        cols[i * 3 + 3] = x + W_TOOTH * 2.0 / 3.0;
        x += W_TOOTH;
    }
    (rows, cols, x - 1.0, y)
}

fn row_height(row: usize) -> f32 {
    match Chart::row_seq(row as i32) {
        None => H_TOOTH,
        Some(perio::PROB) => H_PROB,
        _ => H_SHORT + 1.0,
    }
}

impl Main {
    pub(super) fn open_perio(&mut self, pat_num: i64) -> Outcome<()> {
        let v = self.session.perio_open(pat_num).map_err(|e| e.0)?;
        let defs = self
            .session
            .db
            .select::<cd_model::Def>("WHERE Category = ? ORDER BY ItemOrder", (cd_model::DefCat::MiscColors.0,))
            .map_err(|e| e.to_string())?;
        let color = |i: usize, d: Color32| defs.get(i).map_or(d, |x| widgets::rgb(x.item_color as u32 & 0xFFFFFF));
        let colors = [color(1, Color32::from_rgb(240, 20, 20)), color(2, Color32::from_rgb(255, 160, 0)), color(4, Color32::from_rgb(240, 20, 20)), color(5, Color32::from_rgb(255, 160, 0))];
        self.perio = Some(Box::new(PerioState { v, ask: None, notice: None, edit: None, notes_focused: false, colors, drag: false, setup: None, saved: false }));
        Ok(())
    }

    pub(super) fn show_perio(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.perio else { return Ok(()) };
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("perio_notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(rows) = &mut st.setup {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("perio_setup")).show(ctx, |ui| {
                ui.label(RichText::new("Perio Setup").strong());
                ui.label("Default probing depths, 3 values per tooth:");
                egui::Grid::new("perio_setup_g").num_columns(2).show(ui, |ui| {
                    for (i, l) in ["Facial 1-16", "Lingual 1-16", "Lingual 32-17", "Facial 32-17"].iter().enumerate() {
                        ui.label(*l);
                        let r = ui.add(TextEdit::singleline(&mut rows[i]).desired_width(470.0).font(egui::TextStyle::Monospace));
                        // OnKeyUp: a comma after every third digit typed at the end.
                        if r.changed() {
                            let t = &mut rows[i];
                            if t.chars().last().is_some_and(|c| c.is_ascii_digit()) && t.chars().count() % 4 == 3 && t.chars().count() != 63 {
                                t.push(',');
                            }
                        }
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("All 323").clicked() {
                        for r in rows.iter_mut() {
                            *r = "323,323,323,323,323,323,323,323,323,323,323,323,323,323,323,323".into();
                        }
                    }
                    if ui.button("Save").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                Some(true) => {
                    let r = rows.clone();
                    match s.perio_setup_save(&r) {
                        Ok(()) => st.setup = None,
                        Err(e) => st.notice = Some(e.0),
                    }
                }
                Some(false) => st.setup = None,
                None => {}
            }
            return Ok(());
        }
        if st.saved {
            egui::Modal::new(egui::Id::unique("perio_saved")).show(ctx, |ui| {
                ui.label("Saved.");
                if ui.button("OK").clicked() {
                    st.saved = false;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("perio_ask")).show(ctx, |ui| {
                ui.label(match a {
                    Ask::Copy => "A copy will be made of the previous exam.  Continue?",
                    Ask::Delete => "Delete Exam?",
                });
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
                    let r = match a {
                        Ask::Copy => s.perio_copy_previous(&mut st.v).map(|m| m.map(|x| st.notice = Some(x))).map(|_| ()),
                        Ask::Delete => s.perio_delete(&mut st.v),
                    };
                    if let Err(e) = r {
                        st.notice = Some(e.0);
                    }
                }
            }
            return Ok(());
        }
        if let Some((date, prov, note)) = &mut st.edit {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("perio_edit")).show(ctx, |ui| {
                ui.label(RichText::new("Perio Exam").strong());
                egui::Grid::new("perio_edit_g").num_columns(2).show(ui, |ui| {
                    ui.label("Exam Date");
                    ui.add(TextEdit::singleline(date).desired_width(100.0));
                    ui.end_row();
                    ui.label("Provider");
                    egui::ComboBox::from_id_salt("perio_edit_prov").selected_text(st.v.provs.get(*prov).map(|p| p.1.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                        for (i, p) in st.v.provs.iter().enumerate() {
                            ui.selectable_value(prov, i, &p.1);
                        }
                    });
                    ui.end_row();
                    ui.label("Notes");
                    ui.add(TextEdit::multiline(note).desired_width(260.0).desired_rows(4));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                let (d, p, n) = (date.clone(), *prov, note.clone());
                if yes {
                    match s.perio_exam_edit_save(&mut st.v, &d, p, &n) {
                        Ok(()) => st.edit = None,
                        Err(e) => st.notice = Some(e.0),
                    }
                } else {
                    st.edit = None;
                }
            }
            return Ok(());
        }
        let mut open = true;
        let mut close = false;
        let mut result: Result<Option<String>, cd_core::Error> = Ok(None);
        let mut action: Option<&'static str> = None;
        let mut select: Option<i32> = None;
        let mut dbl = false;
        let mut red: Option<(i64, bool)> = None;
        let mut keypad: Option<i32> = None;
        let mut letter: Option<char> = None;
        let mut color_set: Option<(usize, [u8; 3])> = None;
        let title = format!("Perio Chart - {}", cd_core::format::name_lf(&st.v.patient.l_name, &st.v.patient.f_name, &st.v.patient.preferred, &st.v.patient.middle_i));
        egui::Window::new(title).id(egui::Id::unique("perio_win")).default_size([1060.0, 780.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let off = "Not built yet in this program.";
                if ui.button("Print").clicked() {
                    action = Some("print");
                }
                ui.add_enabled(false, Button::new("Graphical")).on_disabled_hover_text(off);
                if ui.button("Save to Images").clicked() {
                    action = Some("save_image");
                }
                ui.add_enabled(false, Button::new("Listen")).on_disabled_hover_text(off);
                if ui.button("Setup").clicked() {
                    action = Some("setup");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(Button::new("Close").min_size(vec2(80.0, 24.0))).clicked() {
                        close = true;
                    }
                });
            });
            ui.separator();
            ui.horizontal_top(|ui| {
                // Left: exams, notes, options, keypad, indexes and counts.
                egui::ScrollArea::vertical().id_salt("perio_left").max_width(310.0).show(ui, |ui| {
                    ui.set_width(300.0);
                    let mut g = Grid::new("", &[("Exam Date", 75.0), ("Provider", 75.0), ("Exam Notes", 150.0)]);
                    for r in &st.v.exam_rows {
                        g.add(cells(r.clone()));
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(300.0, 150.0), Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let sel = st.v.selected();
                    let r = widgets::grid_with(&mut child, "perio_exams", &g, |i| i as i32 == sel);
                    if let Some(i) = r.double_clicked {
                        select = Some(i as i32);
                        dbl = true;
                    } else if let Some(i) = r.clicked {
                        select = Some(i as i32);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Add").clicked() {
                            action = Some("add");
                        }
                        if st.v.can_copy && ui.button("Copy Previous").clicked() {
                            action = Some("copy");
                        }
                        if ui.button("Default").clicked() {
                            action = Some("default");
                        }
                        if ui.button("Delete").clicked() {
                            action = Some("delete");
                        }
                    });
                    ui.label("Exam Notes");
                    let resp = ui.add(TextEdit::multiline(&mut st.v.notes).desired_width(290.0).desired_rows(3));
                    if resp.lost_focus() {
                        action = Some("notes");
                    }
                    st.notes_focused = resp.has_focus();
                    if ui.button("Copy Note").clicked() && st.v.selected() != -1 {
                        ui.ctx().copy_text(st.v.notes.clone());
                    }
                    let mut show = st.v.chart.show_current_only;
                    if ui.checkbox(&mut show, "Show Current Exam Only").clicked() {
                        action = Some(if show { "show_on" } else { "show_off" });
                    }
                    ui.checkbox(&mut st.v.chart.three_at_a_time, "Three at a time");
                    ui.checkbox(&mut st.v.chart.ging_marg_plus, "Ging Marg \"+\"");
                    ui.horizontal(|ui| {
                        ui.label("Auto Advance:");
                        if ui.radio(st.v.chart.advance == Advance::MaxFirst, "Max first").clicked() {
                            st.v.chart.advance = Advance::MaxFirst;
                            st.v.update_fwd();
                        }
                        if ui.radio(st.v.chart.advance == Advance::FacialsFirst, "Facials first").clicked() {
                            st.v.chart.advance = Advance::FacialsFirst;
                            st.v.update_fwd();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Direction:");
                        if ui.radio(st.v.chart.direction == Direction::Left, "Left").clicked() {
                            st.v.chart.direction = Direction::Left;
                            st.v.update_fwd();
                        }
                        if ui.radio(st.v.chart.direction == Direction::Right, "Right").clicked() {
                            st.v.chart.direction = Direction::Right;
                            st.v.update_fwd();
                        }
                        ui.label(RichText::new(&st.v.fwd_label).strong());
                    });
                    // Keypad.
                    egui::Grid::new("perio_keys").num_columns(5).spacing([4.0, 4.0]).show(ui, |ui| {
                        for (i, n) in [7, 8, 9, 4, 5, 6, 1, 2, 3, 0].iter().enumerate() {
                            if ui.add(Button::new(n.to_string()).min_size(vec2(36.0, 26.0))).clicked() {
                                keypad = Some(*n);
                            }
                            if i % 3 == 2 {
                                ui.end_row();
                            }
                        }
                        if ui.add(Button::new(if st.v.ten_down { RichText::new("10").strong() } else { RichText::new("10") }).min_size(vec2(36.0, 26.0))).clicked() {
                            st.v.ten_down = true;
                        }
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        for (i, (l, name, c)) in [('b', "Bleed", st.colors[0]), ('s', "Pus", st.colors[1]), ('p', "Plaque", st.colors[2]), ('c', "Calculus", st.colors[3])].into_iter().enumerate() {
                            if ui.add(Button::new(RichText::new(name).color(c)).min_size(vec2(60.0, 24.0))).clicked() {
                                letter = Some(l);
                            }
                            // The color button beside it (butColorBleed and the others).
                            let mut rgb = [c.r(), c.g(), c.b()];
                            if ui.color_edit_button_srgb(&mut rgb).on_hover_text("Color").changed() {
                                color_set = Some((i, rgb));
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Skip Teeth").on_hover_text("Click the tooth numbers first").clicked() {
                            action = Some("skip");
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Indexes").strong());
                        if ui.small_button("Calc Index").clicked() {
                            st.v.fill_indexes();
                        }
                    });
                    for (i, n) in ["Plaque", "Calculus", "Bleeding", "Suppuration"].iter().enumerate() {
                        ui.label(format!("{n}: {}%", st.v.index_text[i]));
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Red values / teeth").strong());
                        if ui.small_button("Count").clicked() {
                            st.v.fill_counts();
                        }
                    });
                    let thresholds = st.v.chart.red.clone();
                    egui::Grid::new("perio_red").num_columns(4).show(ui, |ui| {
                        for (i, (name, seq)) in [("Probing", perio::PROB), ("MGJ", perio::MGJ), ("Ging Marg", perio::GING), ("CAL", perio::CAL), ("Furc", perio::FURC), ("Mobility", perio::MOB)].iter().enumerate() {
                            ui.label(*name);
                            ui.label(format!("{}{}", if *seq == perio::MGJ { "<=" } else { ">=" }, thresholds.for_seq(*seq)));
                            ui.horizontal(|ui| {
                                if ui.small_button("+").clicked() {
                                    red = Some((*seq, true));
                                }
                                if ui.small_button("-").clicked() {
                                    red = Some((*seq, false));
                                }
                            });
                            ui.label(&st.v.count_text[i]);
                            ui.end_row();
                        }
                    });
                });
                // Right: the grid.
                paint_grid(ui, st);
            });
        });
        // Keyboard entry while the notes box doesn't have focus.
        if !st.notes_focused && st.edit.is_none() {
            let events = ctx.input(|i| i.events.clone());
            for e in events {
                match e {
                    egui::Event::Text(t) => {
                        for ch in t.to_lowercase().chars() {
                            if ch.is_ascii_digit() && !ctx.input(|i| i.modifiers.ctrl) {
                                if let Err(err) = st.v.digit(ch as i32 - 48) {
                                    st.notice = Some(err.0);
                                }
                            } else if matches!(ch, 'b' | 'c' | 's' | 'p' | 'j' | 'g' | 'f' | 'm' | '.') {
                                st.v.chart.letter(ch);
                            } else if ch == ' ' {
                                st.v.chart.letter('b');
                            }
                        }
                    }
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        let k = match key {
                            egui::Key::ArrowLeft => Some(Key::Left),
                            egui::Key::ArrowRight => Some(Key::Right),
                            egui::Key::ArrowUp => Some(Key::Up),
                            egui::Key::ArrowDown => Some(Key::Down),
                            egui::Key::Backspace => Some(Key::Back),
                            egui::Key::Delete => Some(Key::Delete),
                            _ => None,
                        };
                        if let Some(k) = k {
                            st.v.chart.key(k);
                        } else if modifiers.ctrl {
                            let digit = [egui::Key::Num0, egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9].iter().position(|x| *x == key);
                            if let Some(n) = digit {
                                if let Err(err) = st.v.ctrl_digit(n as i32) {
                                    st.notice = Some(err.0);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(n) = keypad {
            if let Err(e) = st.v.digit(n) {
                st.notice = Some(e.0);
            }
        }
        if let Some(l) = letter {
            st.v.ten_down = false;
            st.v.chart.letter(l);
        }
        if let Some((i, rgb)) = color_set {
            match s.perio_flag_color_set(&mut st.v, i, rgb) {
                Ok(()) => st.colors[i] = Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if let Some((seq, up)) = red {
            if let Err(e) = s.perio_red_step(&mut st.v, seq, up) {
                st.notice = Some(e.0);
            }
        }
        if let Some(i) = select {
            result = s.perio_select(&mut st.v, i);
            if dbl && result.is_ok() {
                match s.perio_exam_edit_check(&mut st.v) {
                    Ok(_) => {
                        let e = st.v.exam.clone().unwrap_or_default();
                        let prov = st.v.provs.iter().position(|p| p.0 == e.prov_num).unwrap_or(0);
                        st.edit = Some((cd_core::format::short_date_raw(e.exam_date), prov, e.note));
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            }
        }
        match action {
            Some("add") => result = s.perio_add(&mut st.v),
            Some("default") => result = s.perio_default(&mut st.v),
            Some("copy") => match s.perio_copy_check(&st.v) {
                Ok(()) => st.ask = Some(Ask::Copy),
                Err(e) => result = Err(e),
            },
            Some("delete") => match s.perio_delete_check(&st.v) {
                Ok(()) => st.ask = Some(Ask::Delete),
                Err(e) => result = Err(e),
            },
            Some("notes") => result = s.perio_notes_leave(&mut st.v).map(|_| None),
            Some("skip") => result = s.perio_skip(&mut st.v).map(|_| None),
            Some("show_on") => result = s.perio_show_current(&mut st.v, true),
            Some("show_off") => result = s.perio_show_current(&mut st.v, false),
            Some("setup") => match s.perio_setup_open() {
                Ok(rows) => st.setup = Some(rows),
                Err(e) => result = Err(e),
            },
            Some("save_image") => match s.perio_save_image(&mut st.v) {
                Ok(_) => st.saved = true,
                Err(e) => result = Err(e),
            },
            Some("print") => match s.perio_print_check(&st.v) {
                Ok(title) => {
                    // butPrint_Click: the grid at its printing size, on the Treatment Plans and Perio printer.
                    let colors = st.colors.map(|c| [c.r(), c.g(), c.b()]);
                    match s.perio_heading(&st.v) {
                        Ok(h) => {
                            let doc = cd_core::perio_more::print_doc(&st.v.chart, &colors, &h);
                            let pat = st.v.pat_num;
                            if let Err(m) = print_perio(s, &doc, &title, pat) {
                                st.notice = Some(m);
                            }
                        }
                        Err(e) => result = Err(e),
                    }
                }
                Err(e) => result = Err(e),
            },
            _ => {}
        }
        match result {
            Ok(Some(m)) => st.notice = Some(m),
            Err(e) => st.notice = Some(e.0),
            Ok(None) => {}
        }
        if !open || close {
            let r = s.perio_close(&mut st.v);
            self.perio = None;
            if let Err(e) = r {
                self.info = Some(e.0);
            }
        }
        Ok(())
    }
}

/// PrinterL.TryPrint for the perio chart: the TPPerio printer, no margins, its log entry for the patient.
fn print_perio(s: &mut cd_core::Session, doc: &cd_core::sheets_print::Doc, title: &str, pat: i64) -> Result<(), String> {
    super::printing::check()?;
    let target = s.print_target(4, &super::printing::installed()).map_err(|e| e.0)?;
    let t = title.to_string();
    let mut log = || s.print_log(pat, &t).map_err(|e| e.0);
    super::printing::print(doc, title, 1, &target, super::printing::Paper { size: None, landscape: false }, &mut log)?;
    Ok(())
}

/// The grid, drawn as ContrPerio draws it, with clicks and drags.
fn paint_grid(ui: &mut egui::Ui, st: &mut PerioState) {
    let (rows, cols, width, height) = positions();
    let (rect, resp) = ui.allocate_exact_size(vec2(width + 2.0, height + 2.0), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    let o = rect.min;
    let c = &st.v.chart;
    let back_short = Color32::from_rgb(225, 225, 225);
    p.rect_filled(Rect::from_min_size(o, vec2(width, height)), 0.0, Color32::WHITE);
    // Shaded non-probing rows.
    for (r, top) in rows.iter().enumerate() {
        if matches!(Chart::row_seq(r as i32), Some(s) if s != perio::PROB) {
            p.rect_filled(Rect::from_min_size(o + vec2(0.0, *top), vec2(width, H_SHORT + 1.0)), 0.0, back_short);
        }
    }
    // Skipped and selected teeth.
    let tooth_x = |t: i32| -> f32 { if t <= 16 { cols[(t * 3 - 2) as usize] } else { cols[((33 - t) * 3 - 2) as usize] } };
    for t in &c.skipped {
        let (y0, y1) = if *t <= 16 { (0.0, rows[21]) } else { (rows[21], height) };
        p.rect_filled(Rect::from_min_max(o + vec2(tooth_x(*t), y0), o + vec2(tooth_x(*t) + W_TOOTH, y1)), 0.0, Color32::LIGHT_GRAY);
    }
    for t in &c.selected_teeth {
        let r = if *t <= 16 { perio::ROW_TEETH_MAX } else { perio::ROW_TEETH_MAND };
        p.rect_filled(Rect::from_min_size(o + vec2(tooth_x(*t), rows[r]), vec2(W_TOOTH, H_TOOTH)), 0.0, Color32::from_rgb(158, 146, 142));
    }
    for (col, row) in &c.sel {
        let (col, row) = (*col as usize, *row as usize);
        if col < perio::COLS && row < perio::ROWS {
            p.rect_filled(Rect::from_min_size(o + vec2(cols[col], rows[row]), vec2(W_TOOTH / 3.0 - 1.0, row_height(row))), 0.0, Color32::from_rgb(158, 146, 142));
        }
    }
    // Lines.
    let minor = Stroke::new(1.0, Color32::from_gray(192));
    let main = Stroke::new(1.0, Color32::BLACK);
    for top in &rows {
        p.line_segment([o + vec2(0.0, *top), o + vec2(width, *top)], minor);
    }
    for (i, x) in cols.iter().enumerate() {
        if i == 0 {
            continue;
        }
        p.line_segment([o + vec2(*x, 0.0), o + vec2(*x, height)], if (i - 1) % 3 == 0 { main } else { minor });
    }
    p.rect_stroke(Rect::from_min_size(o, vec2(width, height)), 0.0, main, egui::StrokeKind::Inside);
    p.line_segment([o + vec2(0.0, rows[21] - 1.0), o + vec2(width, rows[21] - 1.0)], Stroke::new(2.0, Color32::BLACK));
    for r in [perio::ROW_TEETH_MAX, perio::ROW_TEETH_MAND] {
        p.line_segment([o + vec2(0.0, rows[r]), o + vec2(width, rows[r])], main);
        p.line_segment([o + vec2(0.0, rows[r] + H_TOOTH + 1.0), o + vec2(width, rows[r] + H_TOOTH + 1.0)], main);
    }
    // Text.
    let font = FontId::proportional(11.0);
    let small = FontId::proportional(9.0);
    for row in 0..perio::ROWS {
        let y = rows[row];
        // Labels and dates.
        let label = &c.cells[0][row].text;
        if !label.is_empty() {
            p.text(o + vec2(W_LEFT, y + row_height(row) / 2.0), egui::Align2::RIGHT_CENTER, label, small.clone(), Color32::BLACK);
        }
        if Chart::row_seq(row as i32).is_none() {
            for col in 1..perio::COLS {
                let t = &c.cells[col][row].text;
                if !t.is_empty() {
                    p.text(o + vec2(cols[col], y + H_TOOTH / 2.0 + 1.0), egui::Align2::CENTER_CENTER, t, FontId::proportional(11.5), Color32::BLACK);
                }
            }
            continue;
        }
        for col in 1..perio::COLS {
            let x = cols[col];
            if Chart::row_seq(row as i32) == Some(perio::PROB) {
                let b = c.cells[col][row].bleeding;
                for (i, (flag, color)) in [(perio::PLAQUE, st.colors[2]), (perio::CALC, st.colors[3]), (perio::BLOOD, st.colors[0]), (perio::SUPP, st.colors[1])].iter().enumerate() {
                    if b & flag > 0 {
                        p.rect_filled(Rect::from_min_size(pos2(o.x + x + 2.5 * i as f32, o.y + y), vec2(2.5, 3.5)), 0.0, *color);
                    }
                }
            }
            if let Some((text, red, old)) = c.display(col as i32, row as i32) {
                let mut color = if old { Color32::GRAY } else if c.allow_edit { Color32::BLACK } else { Color32::GRAY };
                if red {
                    color = if old || !c.allow_edit { Color32::from_rgb(200, 80, 80) } else { Color32::RED };
                }
                let f = if text.len() > 1 { small.clone() } else { font.clone() };
                let ty = if Chart::row_seq(row as i32) == Some(perio::PROB) { y + 4.0 + (H_PROB - 4.0) / 2.0 } else { y + row_height(row) / 2.0 };
                p.text(pos2(o.x + x + W_TOOTH / 6.0, o.y + ty), egui::Align2::CENTER_CENTER, text, f, color);
            }
        }
    }
    // Clicks and drags (OnMouseDown/Move/Up).
    let hit = |pos: egui::Pos2| -> (i32, i32) {
        let (x, y) = ((pos.x - o.x).max(0.0), (pos.y - o.y).max(0.0));
        let mut row = rows.len() as i32 - 1;
        for (i, t) in rows.iter().enumerate() {
            if y < *t {
                row = i as i32 - 1;
                break;
            }
        }
        let mut col = cols.len() as i32 - 1;
        for (i, t) in cols.iter().enumerate() {
            if x < *t {
                col = i as i32 - 1;
                break;
            }
        }
        (col.clamp(0, 48), row.max(0))
    };
    if resp.drag_started() {
        st.v.chart.drag_start();
        st.drag = true;
    }
    if st.drag && resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let (col, row) = hit(pos);
            st.v.chart.drag_add(col, row);
        }
    }
    if resp.drag_stopped() {
        st.drag = false;
        if st.v.chart.sel.is_empty() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let (col, row) = hit(pos);
                st.v.chart.click(col, row);
                st.v.update_fwd();
            }
        }
    } else if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let (col, row) = hit(pos);
            st.v.chart.click(col, row);
            st.v.update_fwd();
        }
    }
}
