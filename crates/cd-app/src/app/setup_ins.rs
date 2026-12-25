//! Insurance and fee setup windows: Setup > Family / Insurance > Insurance Categories (with the category and span
//! windows) and Insurance Filing Codes (with the code window and its subtypes).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_ins::{CatEdit, CatRow, FilingCodeEdit, FilingCodes, InsCats, EBENEFIT_CATS};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[path = "setup_ins_car.rs"]
pub(crate) mod car;
#[path = "setup_ins_plan.rs"]
pub(crate) mod plan;

/// The span window: the span, its From and To boxes, and whether the ADA question is open.
struct SpanEdit {
    span: cd_model::CovSpan,
    from: String,
    to: String,
    ask_ada: bool,
}

#[derive(Default)]
struct CatsWin {
    v: InsCats,
    selected: Option<usize>,
    cat: Option<CatEdit>,
    span: Option<SpanEdit>,
}

#[derive(Default)]
struct CodesWin {
    v: FilingCodes,
    selected: Option<usize>,
    edit: Option<FilingCodeEdit>,
    /// The subtype window: the subtype and its description.
    sub: Option<(cd_model::InsFilingCodeSubtype, String)>,
    ask_delete: bool,
}

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {
    cats: Option<CatsWin>,
    codes: Option<CodesWin>,
    pub(super) carriers: Option<car::CarriersWin>,
    pub(super) plans: Option<car::PlansWin>,
    pub(super) notice: Option<String>,
}

impl State {
    pub(super) fn cats_open(&self) -> bool {
        self.cats.is_some()
    }
    pub(super) fn codes_open(&self) -> bool {
        self.codes.is_some()
    }
    /// The filing code window open, for tests: its description and claim code set.
    pub(super) fn code_edit_fields(&mut self, descript: &str, eclaim: &str) -> bool {
        match self.codes.as_mut().and_then(|w| w.edit.as_mut()) {
            Some(e) => {
                e.descript = descript.into();
                e.eclaim = eclaim.into();
                true
            }
            None => false,
        }
    }
    pub(super) fn code_edit_is_open(&self) -> bool {
        self.codes.as_ref().is_some_and(|w| w.edit.is_some())
    }
}

impl Main {
    /// This group's entries in the Setup menu (or the Lists menu where 24.3 has them there): `lists` is true when called
    /// for the Lists menu.
    pub(super) fn setup_ins_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            if ui.button("Insurance Carriers").clicked() {
                self.open_carriers();
                ui.close();
            }
            if ui.button("Insurance Plans").clicked() {
                self.open_plans();
                ui.close();
            }
            return;
        }
        ui.menu_button("Family / Insurance", |ui| {
            if ui.button("Insurance Categories").clicked() {
                self.open_ins_cats();
                ui.close();
            }
            if ui.button("Insurance Filing Codes").clicked() {
                self.open_filing_codes();
                ui.close();
            }
            if ui.button("Insurance Blue Book").clicked() {
                self.bluebook_open();
                ui.close();
            }
        });
    }

    pub(super) fn open_carriers(&mut self) {
        match car::carriers_open(&mut self.session) {
            Ok(w) => self.setup_ins.carriers = Some(w),
            Err(e) => self.setup_ins.notice = Some(e),
        }
    }

    pub(super) fn open_plans(&mut self) {
        match car::plans_open(&mut self.session) {
            Ok(w) => self.setup_ins.plans = Some(w),
            Err(e) => self.setup_ins.notice = Some(e),
        }
    }

    pub(super) fn open_ins_cats(&mut self) {
        match self.session.ins_cats_open() {
            Ok(v) => self.setup_ins.cats = Some(CatsWin { v, ..Default::default() }),
            Err(e) => self.setup_ins.notice = Some(e.0),
        }
    }

    pub(super) fn open_filing_codes(&mut self) {
        match self.session.filing_codes_open() {
            Ok(v) => self.setup_ins.codes = Some(CodesWin { v, ..Default::default() }),
            Err(e) => self.setup_ins.notice = Some(e.0),
        }
    }

    /// Draws this group's open windows each frame.
    pub(super) fn setup_ins_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.setup_ins;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("setup_ins_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(w) = &mut st.cats {
            let mut closed = false;
            if let Some(m) = show_cats(ctx, s, w, &mut closed) {
                st.notice = Some(m);
            }
            if closed {
                st.cats = None;
            }
        }
        if let Some(w) = &mut st.codes {
            let mut closed = false;
            if let Some(m) = show_codes(ctx, s, w, &mut closed) {
                st.notice = Some(m);
            }
            if closed {
                st.codes = None;
            }
        }
        if let Some(w) = &mut st.carriers {
            let mut closed = false;
            if let Some(m) = car::show_carriers(ctx, s, w, &mut closed) {
                st.notice = Some(m);
            }
            if closed {
                st.carriers = None;
            }
        }
        if let Some(w) = &mut st.plans {
            let mut closed = false;
            if let Some(m) = car::show_plans(ctx, s, w, &mut closed) {
                st.notice = Some(m);
            }
            if closed {
                st.plans = None;
            }
        }
        Ok(())
    }
}

/// The categories window and its two edit windows. Returns a message to show.
fn show_cats(ctx: &egui::Context, s: &mut Session, w: &mut CatsWin, closed: &mut bool) -> Option<String> {
    // The span window.
    if let Some(sp) = &mut w.span {
        if sp.ask_ada {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("ins_span_ada")).show(ctx, |ui| {
                ui.label("One of the codes is not a standard ADA code.  Use anyway?");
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
                    sp.ask_ada = false;
                    let (span, from, to) = (sp.span.clone(), sp.from.clone(), sp.to.clone());
                    return match s.ins_span_save(&mut w.v, &span, &from, &to) {
                        Ok(()) => {
                            w.span = None;
                            None
                        }
                        Err(e) => Some(e.0),
                    };
                }
                Some(false) => sp.ask_ada = false,
                None => {}
            }
            return None;
        }
        let mut act = 0u8;
        egui::Modal::new(egui::Id::unique("ins_span_edit")).show(ctx, |ui| {
            ui.label(RichText::new("Edit Coverage Span").strong());
            egui::Grid::new("ins_span_fields").num_columns(2).show(ui, |ui| {
                ui.label("From Code");
                ui.add(TextEdit::singleline(&mut sp.from).desired_width(100.0));
                ui.end_row();
                ui.label("To Code");
                ui.add(TextEdit::singleline(&mut sp.to).desired_width(100.0));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button("Delete").clicked() {
                    act = 3;
                }
                if ui.button("Save").clicked() {
                    act = 1;
                }
                if ui.button("Cancel").clicked() {
                    act = 2;
                }
            });
        });
        match act {
            1 => {
                if Session::ins_span_needs_question(&sp.from, &sp.to) {
                    sp.ask_ada = true;
                    return None;
                }
                let (span, from, to) = (sp.span.clone(), sp.from.clone(), sp.to.clone());
                return match s.ins_span_save(&mut w.v, &span, &from, &to) {
                    Ok(()) => {
                        w.span = None;
                        None
                    }
                    Err(e) => Some(e.0),
                };
            }
            2 => w.span = None,
            3 => {
                let span = sp.span.clone();
                w.span = None;
                if span.cov_span_num != 0 {
                    if let Err(e) = s.ins_span_delete(&mut w.v, &span) {
                        return Some(e.0);
                    }
                }
            }
            _ => {}
        }
        return None;
    }
    // The category window.
    if let Some(e) = &mut w.cat {
        let mut act = 0u8;
        egui::Modal::new(egui::Id::unique("ins_cat_edit")).show(ctx, |ui| {
            ui.label(RichText::new("Edit Insurance Category").strong());
            egui::Grid::new("ins_cat_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut e.description).desired_width(200.0));
                ui.end_row();
                ui.label("Default Percent");
                ui.add(TextEdit::singleline(&mut e.percent).desired_width(50.0));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut e.hidden, "Hidden");
                ui.end_row();
                ui.label("Electronic Benefit Category");
                ComboBox::from_id_salt("ins_cat_eben").selected_text(EBENEFIT_CATS.get(e.ebenefit).copied().unwrap_or("")).show_ui(ui, |ui| {
                    for (i, n) in EBENEFIT_CATS.iter().enumerate() {
                        ui.selectable_value(&mut e.ebenefit, i, *n);
                    }
                });
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    act = 1;
                }
                if ui.button("Cancel").clicked() {
                    act = 2;
                }
            });
        });
        match act {
            1 => {
                return match s.ins_cat_save(&mut w.v, e) {
                    Ok(()) => {
                        w.cat = None;
                        None
                    }
                    Err(err) => Some(err.0),
                };
            }
            2 => w.cat = None,
            _ => {}
        }
        return None;
    }
    let mut open = true;
    let (mut add_cat, mut add_span, mut up, mut down, mut close) = (false, false, false, false, false);
    let mut dbl: Option<usize> = None;
    egui::Window::new("Insurance Categories").id(egui::Id::unique("ins_cats")).default_size([520.0, 520.0]).open(&mut open).show(ctx, |ui| {
        let mut g = Grid::new("", &[("Category", 110.0), ("From Code", 70.0), ("To Code", 70.0), ("Hidden", 45.0), ("E-Benefit Category", 120.0)]);
        for r in &w.v.rows {
            let row = g.add(cells(r.cells()));
            if matches!(r, CatRow::Cat(_)) {
                row.back_color = Some(0xE1E1E1);
            }
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height() - 40.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "ins_cat_rows", &g, w.selected);
        if let Some(i) = r.clicked {
            w.selected = Some(i);
        }
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
        }
        ui.horizontal(|ui| {
            add_cat = ui.button("Add Category").clicked();
            add_span = ui.button("Add Span").clicked();
            up = ui.button("Up").clicked();
            down = ui.button("Down").clicked();
            ui.add_enabled(false, Button::new("Set to Defaults")).on_disabled_hover_text("Resetting the orders and spans to defaults is not built yet in this program.");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
    });
    let selected_cat = w.selected.and_then(|i| w.v.rows.get(i)).and_then(|r| if let CatRow::Cat(c) = r { Some(c.cov_cat_num) } else { None });
    if let Some(i) = dbl {
        match w.v.rows.get(i).cloned() {
            Some(CatRow::Cat(c)) => match s.ins_cat_edit(&w.v, Some(c.cov_cat_num)) {
                Ok(e) => w.cat = Some(e),
                Err(e) => return Some(e.0),
            },
            Some(CatRow::Span(sp)) => w.span = Some(SpanEdit { from: sp.from_code.clone(), to: sp.to_code.clone(), span: sp, ask_ada: false }),
            None => {}
        }
    }
    if add_cat {
        match s.ins_cat_edit(&w.v, None) {
            Ok(e) => w.cat = Some(e),
            Err(e) => return Some(e.0),
        }
    }
    if add_span || up || down {
        let Some(cat) = selected_cat else { return Some("Please select a category first.".into()) };
        if add_span {
            w.span = Some(SpanEdit { span: cd_model::CovSpan { cov_cat_num: cat, ..Default::default() }, from: String::new(), to: String::new(), ask_ada: false });
        } else {
            if let Err(e) = s.ins_cat_move(&mut w.v, cat, up) {
                return Some(e.0);
            }
            w.selected = w.v.rows.iter().position(|r| matches!(r, CatRow::Cat(c) if c.cov_cat_num == cat));
        }
    }
    if !open || close {
        *closed = true;
        return s.ins_cats_close(&w.v).err().map(|e| e.0);
    }
    None
}

/// The filing codes window and its edit windows. Returns a message to show.
fn show_codes(ctx: &egui::Context, s: &mut Session, w: &mut CodesWin, closed: &mut bool) -> Option<String> {
    if let Some(e) = &mut w.edit {
        if w.ask_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("ins_code_del")).show(ctx, |ui| {
                ui.label("Delete this code?");
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                w.ask_delete = false;
                if a {
                    let r = s.filing_edit_delete(&mut w.v, e);
                    w.edit = None;
                    if let Err(err) = r {
                        return Some(err.0);
                    }
                }
            }
            return None;
        }
        if let Some((sub, text)) = &mut w.sub {
            let mut act = 0u8;
            egui::Modal::new(egui::Id::unique("ins_code_sub")).show(ctx, |ui| {
                ui.label(RichText::new("Insurance Filing Code Subtype").strong());
                ui.add(TextEdit::singleline(text).desired_width(220.0));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        act = 1;
                    }
                    if ui.button("Cancel").clicked() {
                        act = 2;
                    }
                });
            });
            match act {
                1 => {
                    let (sub, text) = (sub.clone(), text.clone());
                    w.sub = None;
                    if let Err(err) = s.filing_subtype_save(e, &sub, &text) {
                        return Some(err.0);
                    }
                }
                2 => w.sub = None,
                _ => {}
            }
            return None;
        }
        let mut act = 0u8;
        let mut sub_dbl: Option<usize> = None;
        egui::Modal::new(egui::Id::unique("ins_code_edit")).show(ctx, |ui| {
            ui.label(RichText::new("Edit Insurance Filing Code").strong());
            egui::Grid::new("ins_code_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut e.descript).desired_width(220.0));
                ui.end_row();
                ui.label("Electronic Claim Code");
                ui.add(TextEdit::singleline(&mut e.eclaim).desired_width(60.0));
                ui.end_row();
                ui.label("Group");
                let name = e.groups.iter().find(|d| d.def_num == e.group).map(|d| d.item_name.clone()).unwrap_or_else(|| "None".into());
                ComboBox::from_id_salt("ins_code_group").selected_text(name).show_ui(ui, |ui| {
                    ui.selectable_value(&mut e.group, 0, "None");
                    for d in &e.groups {
                        ui.selectable_value(&mut e.group, d.def_num, &d.item_name);
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut e.exclude_other, "Exclude other coverage on primary claims");
                ui.end_row();
            });
            ui.label("Subtypes");
            for (i, sub) in e.subtypes.iter().enumerate() {
                if ui.selectable_label(false, &sub.descript).double_clicked() {
                    sub_dbl = Some(i);
                }
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!e.descript.is_empty() && !e.eclaim.is_empty(), Button::new("Add Subtype")).clicked() {
                    act = 4;
                }
                if ui.button("Delete").clicked() {
                    act = 3;
                }
                if ui.button("Save").clicked() {
                    act = 1;
                }
                if ui.button("Cancel").clicked() {
                    act = 2;
                }
            });
        });
        if let Some(i) = sub_dbl {
            let sub = e.subtypes[i].clone();
            let text = sub.descript.clone();
            w.sub = Some((sub, text));
        }
        match act {
            1 => {
                return match s.filing_edit_save(&mut w.v, e) {
                    Ok(()) => {
                        w.edit = None;
                        None
                    }
                    Err(err) => Some(err.0),
                };
            }
            2 => {
                // Cancel on a new code that was saved for its subtypes deletes it again.
                if e.is_new && e.code.ins_filing_code_num > 0 {
                    let _ = s.filing_edit_delete(&mut w.v, e);
                }
                w.edit = None;
            }
            3 => {
                if e.code.ins_filing_code_num <= 0 {
                    w.edit = None;
                } else {
                    w.ask_delete = true;
                }
            }
            4 => w.sub = Some((cd_model::InsFilingCodeSubtype::default(), String::new())),
            _ => {}
        }
        return None;
    }
    let mut open = true;
    let (mut add, mut up, mut down, mut close) = (false, false, false, false);
    let mut dbl: Option<usize> = None;
    let rows = w.v.rows();
    egui::Window::new("Insurance Filing Codes").id(egui::Id::unique("ins_codes")).default_size([520.0, 560.0]).open(&mut open).show(ctx, |ui| {
        let mut g = Grid::new("", &[("Description", 250.0), ("Group", 100.0), ("EclaimCode", 100.0)]);
        for r in &rows {
            g.add(cells(r.clone()));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height() - 40.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "ins_code_rows", &g, w.selected);
        if let Some(i) = r.clicked {
            w.selected = Some(i);
        }
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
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
    if let Some(i) = dbl {
        let num = w.v.codes.get(i).map(|c| c.ins_filing_code_num);
        match s.filing_edit_open(&w.v, num) {
            Ok(e) => w.edit = Some(e),
            Err(e) => return Some(e.0),
        }
    }
    if add {
        match s.filing_edit_open(&w.v, None) {
            Ok(e) => w.edit = Some(e),
            Err(e) => return Some(e.0),
        }
    }
    if up || down {
        match s.filing_move(&mut w.v, w.selected, up) {
            Ok(sel) => w.selected = sel,
            Err(e) => return Some(e.0),
        }
    }
    if !open || close {
        *closed = true;
        return s.filing_codes_close(&w.v).err().map(|e| e.0);
    }
    None
}
