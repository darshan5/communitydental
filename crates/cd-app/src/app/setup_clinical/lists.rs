//! Setup > Lists: Medications (with the medication window and a selection mode for the allergy window), Allergies
//! (with Merge), Laboratories (with turnarounds) and Employers (with Combine).
use super::super::shell::Main;
use super::super::widgets;
use super::super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_clinical::{MedEdit, SNOMED_ALLERGY};
use cd_core::Session;
use cd_model::{AllergyDef, EnumPermType, LabTurnaround, Laboratory, Employer};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

#[derive(Clone, PartialEq)]
enum Ask {
    MedRxNorm,
    MedDelete,
    AllergyMerge,
    AllergyDelete,
    LabDelete,
    EmpDelete,
    EmpCombine,
}

struct MedsWin {
    search: String,
    rows: Vec<(i64, Vec<String>, bool)>,
    sel: Option<usize>,
    /// Opened from the allergy window's Select: OK hands back the medication.
    select_mode: bool,
}

struct AllergyWin {
    show_hidden: bool,
    defs: Vec<AllergyDef>,
    sel: Vec<usize>,
}

struct AllergyEdit {
    def: AllergyDef,
    description: String,
    unii: String,
    med_text: String,
    can_edit: bool,
}

struct LabsWin {
    labs: Vec<Laboratory>,
    sel: Option<usize>,
}

struct LabEdit {
    lab: Laboratory,
    turns: Vec<LabTurnaround>,
    sel: Option<usize>,
    slips: Vec<(i64, String)>,
}

struct TurnEdit {
    row: Option<usize>,
    description: String,
    published: String,
    actual: String,
}

struct EmpWin {
    emps: Vec<Employer>,
    sel: Vec<usize>,
}

struct EmpEdit {
    emp: Employer,
    name: String,
}

#[derive(Default)]
pub(in super::super) struct State {
    meds: Option<MedsWin>,
    med_edit: Option<MedEdit>,
    allergies: Option<AllergyWin>,
    allergy_edit: Option<AllergyEdit>,
    labs: Option<LabsWin>,
    lab_edit: Option<LabEdit>,
    turn_edit: Option<TurnEdit>,
    emps: Option<EmpWin>,
    emp_edit: Option<EmpEdit>,
    ask: Option<Ask>,
    notice: Option<String>,
}

fn ok_cancel(ui: &mut egui::Ui, ok: &str) -> (bool, bool) {
    let mut r = (false, false);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        r.1 = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
        r.0 = ui.add(Button::new(RichText::new(ok).strong()).min_size(vec2(80.0, 26.0))).clicked();
    });
    r
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, h: f32, is_sel: impl Fn(usize) -> bool) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid_with(&mut child, id, g, is_sel)
}

/// Click selection for the multi-select lists: Ctrl adds or removes, a plain click selects one.
fn multi_click(sel: &mut Vec<usize>, i: usize, ctrl: bool) {
    if ctrl {
        if let Some(p) = sel.iter().position(|x| *x == i) {
            sel.remove(p);
        } else {
            sel.push(i);
        }
    } else {
        *sel = vec![i];
    }
}

fn names_box(ui: &mut egui::Ui, id: &str, label: &str, names: &[String]) {
    ui.label(label);
    egui::ScrollArea::vertical().id_salt(id).max_height(60.0).show(ui, |ui| {
        if names.is_empty() {
            ui.weak("(none)");
        }
        for n in names {
            ui.label(n);
        }
    });
}

fn refresh_meds(s: &mut Session, w: &mut MedsWin) -> Outcome<()> {
    let key = w.sel.and_then(|i| w.rows.get(i)).map(|r| r.0);
    w.rows = s.medications_rows(&w.search).map_err(|e| e.0)?;
    w.sel = key.and_then(|k| w.rows.iter().position(|r| r.0 == k));
    Ok(())
}

impl Main {
    pub(in super::super) fn setup_lists_menu(&mut self, ui: &mut egui::Ui) {
        let st = &mut self.setup_clinical.lists;
        let s = &mut self.session;
        if ui.button("Allergies").clicked() {
            ui.close();
            match s.allergy_defs(false) {
                Ok(defs) => st.allergies = Some(AllergyWin { show_hidden: false, defs, sel: vec![] }),
                Err(e) => self.info = Some(e.0),
            }
        }
        if ui.button("Employers").clicked() {
            ui.close();
            match s.employers() {
                Ok(emps) => st.emps = Some(EmpWin { emps, sel: vec![] }),
                Err(e) => self.info = Some(e.0),
            }
        }
        if ui.button("Laboratories").clicked() {
            ui.close();
            match s.laboratories() {
                Ok(labs) => st.labs = Some(LabsWin { labs, sel: None }),
                Err(e) => self.info = Some(e.0),
            }
        }
        if ui.button("Medications").clicked() {
            ui.close();
            let mut w = MedsWin { search: String::new(), rows: vec![], sel: None, select_mode: false };
            match refresh_meds(s, &mut w) {
                Ok(()) => st.meds = Some(w),
                Err(e) => self.info = Some(e),
            }
        }
    }

    pub(in super::super) fn setup_lists_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.setup_clinical.lists;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("ml_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    ui.label(m.replace("\r\n", "\n").replace('\r', "\n"));
                });
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask.clone() {
            let text = match a {
                Ask::MedRxNorm => "Warning: RxNorm was not picked.  RxNorm uniquely identifies drugs in the United States and helps you keep your medications organized.  RxNorm is used to send information to and from eRx if you are using or plan to use eRx.\nClick OK to continue without an RxNorm, or click Cancel to stay in this window.",
                Ask::MedDelete => "Delete this medication?",
                Ask::AllergyMerge => "Combine the two selected allergies? This cannot be reversed.",
                Ask::AllergyDelete => "Delete Allergy?",
                Ask::LabDelete => "Delete this entire Laboratory?",
                Ask::EmpDelete => "Delete Employer?",
                Ask::EmpCombine => "Combine all these employers into a single employer? This will affect all patients using these employers.",
            };
            let (yes, no) = if a == Ask::MedDelete { ("Yes", "No") } else { ("OK", "Cancel") };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("ml_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text);
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                st.ask = None;
                if yes {
                    if let Err(e) = Self::lists_answer(s, st, a) {
                        st.notice = Some(e);
                    }
                }
            }
            return Ok(());
        }
        if st.turn_edit.is_some() {
            return Self::turn_edit_show(st, ctx);
        }
        if st.lab_edit.is_some() {
            return Self::lab_edit_show(s, st, ctx);
        }
        if st.emp_edit.is_some() {
            return Self::emp_edit_show(s, st, ctx);
        }
        if st.med_edit.is_some() {
            return Self::med_edit_show(s, st, ctx);
        }
        if st.meds.as_ref().is_some_and(|m| m.select_mode) {
            return Self::meds_show(s, st, ctx);
        }
        if st.allergy_edit.is_some() {
            return Self::allergy_edit_show(s, st, ctx);
        }
        if st.meds.is_some() {
            Self::meds_show(s, st, ctx)?;
        }
        if st.allergies.is_some() {
            Self::allergies_show(s, st, ctx)?;
        }
        if st.labs.is_some() {
            Self::labs_show(s, st, ctx)?;
        }
        if st.emps.is_some() {
            Self::emps_show(s, st, ctx)?;
        }
        Ok(())
    }

    /// What OK/Yes does for each question.
    fn lists_answer(s: &mut Session, st: &mut State, a: Ask) -> Outcome<()> {
        match a {
            Ask::MedRxNorm => Self::med_save(s, st)?,
            Ask::MedDelete => {
                let e = st.med_edit.as_ref().unwrap();
                s.medication_delete(e).map_err(|e| e.0)?;
                st.med_edit = None;
                if let Some(w) = &mut st.meds {
                    refresh_meds(s, w)?;
                }
            }
            Ask::AllergyMerge => {
                let w = st.allergies.as_mut().unwrap();
                let (keep, other) = (w.defs[w.sel[0]].clone(), w.defs[w.sel[1]].clone());
                s.allergy_defs_combine(&keep, &other).map_err(|e| e.0)?;
                w.defs = s.allergy_defs(w.show_hidden).map_err(|e| e.0)?;
                w.sel = w.defs.iter().position(|d| d.allergy_def_num == keep.allergy_def_num).into_iter().collect();
            }
            Ask::AllergyDelete => {
                let num = st.allergy_edit.as_ref().unwrap().def.allergy_def_num;
                s.allergy_def_delete(num).map_err(|e| e.0)?;
                st.allergy_edit = None;
                Self::refresh_allergies(s, st)?;
            }
            Ask::LabDelete => {
                let num = st.lab_edit.as_ref().unwrap().lab.laboratory_num;
                s.laboratory_delete(num).map_err(|e| e.0)?;
                st.lab_edit = None;
                if let Some(w) = &mut st.labs {
                    w.labs = s.laboratories().map_err(|e| e.0)?;
                }
            }
            Ask::EmpDelete => {
                let w = st.emps.as_mut().unwrap();
                let e = w.emps[w.sel[0]].clone();
                s.employer_delete(&e).map_err(|e| e.0)?;
                w.emps = s.employers().map_err(|e| e.0)?;
                w.sel.clear();
            }
            Ask::EmpCombine => {
                let w = st.emps.as_mut().unwrap();
                let nums: Vec<i64> = w.sel.iter().map(|i| w.emps[*i].employer_num).collect();
                s.employers_combine(&nums).map_err(|e| e.0)?;
                w.emps = s.employers().map_err(|e| e.0)?;
                w.sel.clear();
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ Medications

    fn meds_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let w = st.meds.as_mut().unwrap();
        let mut open = true;
        let (mut add_gen, mut add_brand, mut ok, mut cancel, mut search_changed) = (false, false, false, false, false);
        let mut dbl = None;
        let title = if w.select_mode { "Select Medication" } else { "Medications" };
        egui::Window::new(title).id(egui::Id::unique("ml_meds")).default_size([860.0, 560.0]).max_size([1000.0, 680.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled(false, Button::selectable(true, "All Medications"));
                ui.add_enabled(false, Button::selectable(false, "Missing Generic/Brand"))
                    .on_disabled_hover_text("Not built yet: it needs the RxNorm list.");
                ui.separator();
                ui.label("Search");
                search_changed = ui.add(TextEdit::singleline(&mut w.search).desired_width(200.0)).changed();
            });
            ui.horizontal(|ui| {
                add_gen = ui.button("Add Generic").clicked();
                add_brand = ui.button("Add Brand").clicked();
                ui.add_enabled(false, Button::new("Import")).on_disabled_hover_text("Not built yet.");
                ui.add_enabled(false, Button::new("Export")).on_disabled_hover_text("Not built yet.");
                ui.add_enabled(false, Button::new("Convert to Generic/Brand")).on_disabled_hover_text("Not built yet.");
            });
            let mut g = Grid::new("", &[("Drug Name", 120.0), ("Generic Name", 120.0), ("InUse", 55.0), ("RxNorm", 70.0), ("Notes for Generic", 250.0)]);
            for (_, c, bold) in &w.rows {
                let mut cs = cells(c.clone());
                cs[3].bold = *bold;
                g.add(cs);
            }
            let r = grid_box(ui, "ml_medgrid", &g, 400.0, |i| w.sel == Some(i));
            if let Some(i) = r.double_clicked {
                w.sel = Some(i);
                dbl = Some(i);
            } else if let Some(i) = r.clicked {
                w.sel = Some(i);
            }
            ui.weak("RxNorm picking is not built yet: RxNorm codes are shown, not chosen.");
            ui.separator();
            ui.horizontal(|ui| {
                if w.select_mode {
                    (ok, cancel) = ok_cancel(ui, "OK");
                } else {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                    });
                }
            });
        });
        if search_changed {
            w.sel = None;
            refresh_meds(s, w)?;
        }
        let sel_num = w.sel.and_then(|i| w.rows.get(i)).map(|r| r.0);
        if let Some(i) = dbl {
            if w.select_mode {
                ok = true;
            } else {
                match s.medication_open(w.rows[i].0) {
                    Ok(e) => {
                        st.notice = e.notice.clone();
                        st.med_edit = Some(e);
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            }
        }
        if add_gen || add_brand {
            let r = if add_brand {
                match sel_num {
                    None => Err("You must first highlight the generic medication from the list.  If it is not already on the list, then you must add it first.".to_string()),
                    Some(n) => s.medication_add(Some(n)).map_err(|e| e.0),
                }
            } else {
                s.medication_add(None).map_err(|e| e.0)
            };
            match r {
                Ok(e) => st.med_edit = Some(e),
                Err(e) => st.notice = Some(e),
            }
        }
        if ok {
            if let (Some(n), Some(a)) = (sel_num, st.allergy_edit.as_mut()) {
                a.def.medication_num = n;
                a.med_text = s.medication_description(n).map_err(|e| e.0)?;
            }
            st.meds = None;
            return Ok(());
        }
        if cancel || !open {
            st.meds = None;
        }
        Ok(())
    }

    fn med_save(s: &mut Session, st: &mut State) -> Outcome<()> {
        let e = st.med_edit.as_mut().unwrap();
        s.medication_save(e).map_err(|e| e.0)?;
        st.med_edit = None;
        if let Some(w) = &mut st.meds {
            refresh_meds(s, w)?;
        }
        Ok(())
    }

    fn med_edit_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let e = st.med_edit.as_mut().unwrap();
        let mut open = true;
        let (mut save, mut cancel, mut delete) = (false, false, false);
        egui::Window::new("Edit Medication").id(egui::Id::unique("ml_medit")).default_width(520.0).max_size([640.0, 680.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("ml_medit_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Drug Name");
                ui.add_enabled(e.is_new, TextEdit::singleline(&mut e.name).desired_width(320.0));
                ui.end_row();
                ui.label("Generic Name");
                let mut g = if e.is_generic { e.name.clone() } else { e.generic_name.clone() };
                ui.add_enabled(false, TextEdit::singleline(&mut g).desired_width(320.0));
                ui.end_row();
                ui.label("Notes for Generic");
                ui.add_enabled(e.is_generic, TextEdit::multiline(&mut e.notes).desired_width(320.0).desired_rows(3));
                ui.end_row();
                ui.label("RxNorm");
                ui.horizontal(|ui| {
                    ui.label(if e.med.rx_cui == 0 { String::new() } else { e.med.rx_cui.to_string() });
                    ui.label(&e.rx_norm);
                    ui.add_enabled(false, Button::new("Select")).on_disabled_hover_text("Not built yet: the RxNorm picker needs the RxNorm list.");
                });
                ui.end_row();
            });
            ui.separator();
            if e.is_generic {
                names_box(ui, "ml_brands", "Brands", &e.brands);
            }
            names_box(ui, "ml_pats", "Patients using this medication", &e.patients);
            names_box(ui, "ml_apats", "Patients allergic to this medication", &e.allergy_patients);
            ui.separator();
            ui.horizontal(|ui| {
                delete = ui.add_enabled(e.can_edit, Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add_enabled(e.can_edit, Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if delete {
            if e.is_new {
                cancel = true;
            } else {
                st.ask = Some(Ask::MedDelete);
            }
        }
        if save {
            if e.name.is_empty() {
                st.notice = Some("Not allowed to save a medication without a Drug Name.".into());
            } else if e.med.rx_cui == 0 {
                st.ask = Some(Ask::MedRxNorm);
            } else if let Err(x) = Self::med_save(s, st) {
                st.notice = Some(x);
            }
            return Ok(());
        }
        if cancel || !open {
            let e = st.med_edit.take().unwrap();
            if let Err(x) = s.medication_cancel(&e) {
                st.notice = Some(x.0);
            }
            if let Some(w) = &mut st.meds {
                refresh_meds(s, w)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ Allergies

    fn refresh_allergies(s: &mut Session, st: &mut State) -> Outcome<()> {
        if let Some(w) = &mut st.allergies {
            w.defs = s.allergy_defs(w.show_hidden).map_err(|e| e.0)?;
            w.sel.retain(|i| *i < w.defs.len());
        }
        Ok(())
    }

    fn allergies_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let w = st.allergies.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut merge, mut close, mut hidden_changed) = (false, false, false, false);
        let mut dbl = None;
        let ctrl = ctx.input(|i| i.modifiers.command);
        egui::Window::new("Allergy Setup").id(egui::Id::unique("ml_allergies")).default_size([380.0, 520.0]).max_size([520.0, 660.0]).open(&mut open).show(ctx, |ui| {
            hidden_changed = ui.checkbox(&mut w.show_hidden, "Show Hidden").changed();
            let mut g = Grid::new("", &[("Description", 160.0), ("Hidden", 60.0)]);
            for d in &w.defs {
                g.add(cells([d.description.clone(), if d.is_hidden { "X".into() } else { String::new() }]));
            }
            let r = grid_box(ui, "ml_algrid", &g, 380.0, |i| w.sel.contains(&i));
            if let Some(i) = r.double_clicked {
                dbl = Some(i);
            } else if let Some(i) = r.clicked {
                multi_click(&mut w.sel, i, ctrl);
            }
            ui.separator();
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                merge = ui.button("Merge").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if hidden_changed {
            w.sel.clear();
            Self::refresh_allergies(s, st)?;
        }
        let w = st.allergies.as_mut().unwrap();
        let mut open_def = None;
        if let Some(i) = dbl {
            open_def = Some(w.defs[i].clone());
        }
        if add {
            match s.allergy_def_new() {
                Ok(d) => open_def = Some(d),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if let Some(d) = open_def {
            let med_text = s.medication_description(d.medication_num).map_err(|e| e.0)?;
            let can_edit = s.has_permission(EnumPermType::AllergyDefEdit).map_err(|e| e.0)?;
            st.allergy_edit = Some(AllergyEdit { description: d.description.clone(), unii: d.unii_code.clone(), med_text, can_edit, def: d });
        }
        if merge {
            let w = st.allergies.as_ref().unwrap();
            if !s.has_permission(EnumPermType::AllergyMerge).map_err(|e| e.0)? {
                st.notice = Some("Not authorized for\nAllergy Merge".into());
            } else if w.sel.len() != 2 {
                st.notice = Some("Select two allergies.".into());
            } else {
                st.ask = Some(Ask::AllergyMerge);
            }
        }
        if close || !open {
            st.allergies = None;
        }
        Ok(())
    }

    fn allergy_edit_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let e = st.allergy_edit.as_mut().unwrap();
        let is_new = e.def.allergy_def_num == 0;
        let mut open = true;
        let (mut save, mut cancel, mut delete, mut select, mut none) = (false, false, false, false, false);
        egui::Window::new("Allergy Def Edit").id(egui::Id::unique("ml_aledit")).default_width(460.0).max_size([560.0, 420.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("ml_aledit_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut e.description).desired_width(280.0));
                ui.end_row();
                if !is_new {
                    ui.label("");
                    ui.checkbox(&mut e.def.is_hidden, "Is Hidden");
                    ui.end_row();
                }
                ui.label("Allergy Type");
                let cur = SNOMED_ALLERGY.get(e.def.snomed_type.0 as usize).copied().unwrap_or("");
                egui::ComboBox::from_id_salt("ml_snomed").selected_text(cur).width(280.0).show_ui(ui, |ui| {
                    for (i, n) in SNOMED_ALLERGY.iter().enumerate() {
                        ui.selectable_value(&mut e.def.snomed_type.0, i as i64, *n);
                    }
                });
                ui.end_row();
                ui.label("Medication");
                ui.horizontal(|ui| {
                    let mut t = e.med_text.clone();
                    ui.add_enabled(false, TextEdit::singleline(&mut t).desired_width(180.0));
                    select = ui.button("Select").clicked();
                    none = ui.button("None").clicked();
                });
                ui.end_row();
                ui.label("UNII");
                ui.add(TextEdit::singleline(&mut e.unii).desired_width(140.0));
                ui.end_row();
            });
            ui.separator();
            ui.horizontal(|ui| {
                delete = ui.add_enabled(e.can_edit, Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add_enabled(e.can_edit, Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if none {
            e.def.medication_num = 0;
            e.med_text.clear();
        }
        if select {
            let mut w = MedsWin { search: String::new(), rows: vec![], sel: None, select_mode: true };
            refresh_meds(s, &mut w)?;
            st.meds = Some(w);
            return Ok(());
        }
        if delete {
            if is_new {
                st.allergy_edit = None;
            } else {
                match s.allergy_def_delete_check(e.def.allergy_def_num) {
                    Ok(()) => st.ask = Some(Ask::AllergyDelete),
                    Err(x) => st.notice = Some(x.0),
                }
            }
            return Ok(());
        }
        if save {
            let (d, u, has) = (e.description.clone(), e.unii.clone(), !e.med_text.is_empty());
            match s.allergy_def_save(&mut e.def, &d, &u, has) {
                Ok(()) => {
                    st.allergy_edit = None;
                    Self::refresh_allergies(s, st)?;
                }
                Err(x) => st.notice = Some(x.0),
            }
            return Ok(());
        }
        if cancel || !open {
            st.allergy_edit = None;
        }
        Ok(())
    }

    // ------------------------------------------------------------ Laboratories

    fn labs_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let w = st.labs.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut close) = (false, false);
        let mut dbl = None;
        egui::Window::new("Laboratories").id(egui::Id::unique("ml_labs")).default_size([560.0, 440.0]).max_size([760.0, 600.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("", &[("Description", 100.0), ("Phone", 100.0), ("Hidden", 50.0), ("Notes", 200.0)]);
            for l in &w.labs {
                g.add(cells([l.description.clone(), l.phone.clone(), if l.is_hidden { "X".into() } else { String::new() }, l.notes.clone()]));
            }
            let r = grid_box(ui, "ml_labgrid", &g, 320.0, |i| w.sel == Some(i));
            if let Some(i) = r.double_clicked {
                dbl = Some(i);
            } else if let Some(i) = r.clicked {
                w.sel = Some(i);
            }
            ui.separator();
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        let lab = if add { Some(Laboratory::default()) } else { dbl.map(|i| w.labs[i].clone()) };
        if let Some(lab) = lab {
            let turns = s.lab_turnarounds(lab.laboratory_num).map_err(|e| e.0)?;
            let slips = s.lab_slips().map_err(|e| e.0)?;
            st.lab_edit = Some(LabEdit { lab, turns, sel: None, slips });
        }
        if close || !open {
            st.labs = None;
        }
        Ok(())
    }

    fn lab_edit_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let e = st.lab_edit.as_mut().unwrap();
        let is_new = e.lab.laboratory_num == 0;
        let mut open = true;
        let (mut save, mut cancel, mut delete, mut add_t, mut del_t) = (false, false, false, false, false);
        let mut dbl = None;
        egui::Window::new("Edit Laboratory").id(egui::Id::unique("ml_labedit")).default_width(620.0).max_size([760.0, 680.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("ml_labedit_g").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                let l = &mut e.lab;
                for (label, v) in [("Description", &mut l.description), ("Phone", &mut l.phone), ("Wireless Phone", &mut l.wireless_phone), ("Address", &mut l.address), ("City", &mut l.city), ("State", &mut l.state), ("Zip", &mut l.zip), ("Email", &mut l.email)] {
                    ui.label(label);
                    ui.add(TextEdit::singleline(v).desired_width(300.0));
                    ui.end_row();
                }
                ui.label("Notes");
                ui.add(TextEdit::multiline(&mut l.notes).desired_width(300.0).desired_rows(2));
                ui.end_row();
                ui.label("Lab Slip");
                let cur = e.slips.iter().find(|x| x.0 == l.slip).map_or("Default".to_string(), |x| x.1.clone());
                egui::ComboBox::from_id_salt("ml_slip").selected_text(cur).width(300.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut l.slip, 0, "Default");
                    for (n, d) in &e.slips {
                        ui.selectable_value(&mut l.slip, *n, d);
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut l.is_hidden, "Is Hidden");
                ui.end_row();
            });
            ui.label(RichText::new("Turnaround Times").strong());
            let mut g = Grid::new("", &[("Service Description", 300.0), ("Days Published", 120.0), ("Actual Days", 120.0)]);
            for t in &e.turns {
                g.add(cells([t.description.clone(), if t.days_published == 0 { String::new() } else { t.days_published.to_string() }, t.days_actual.to_string()]));
            }
            let r = grid_box(ui, "ml_turngrid", &g, 150.0, |i| e.sel == Some(i));
            if let Some(i) = r.double_clicked {
                dbl = Some(i);
            } else if let Some(i) = r.clicked {
                e.sel = Some(i);
            }
            ui.horizontal(|ui| {
                add_t = ui.button("Add").clicked();
                del_t = ui.button("Delete").clicked();
            });
            ui.separator();
            ui.horizontal(|ui| {
                delete = ui.add(Button::new("Delete").min_size(vec2(80.0, 26.0))).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if add_t {
            st.turn_edit = Some(TurnEdit { row: None, description: String::new(), published: String::new(), actual: "0".into() });
        }
        if let Some(i) = dbl {
            let t = &e.turns[i];
            st.turn_edit = Some(TurnEdit { row: Some(i), description: t.description.clone(), published: if t.days_published > 0 { t.days_published.to_string() } else { String::new() }, actual: t.days_actual.to_string() });
        }
        if del_t {
            match e.sel.take() {
                Some(i) if i < e.turns.len() => {
                    e.turns.remove(i);
                }
                _ => st.notice = Some("Please select an item first.".into()),
            }
        }
        if delete {
            if is_new {
                st.lab_edit = None;
            } else {
                st.ask = Some(Ask::LabDelete);
            }
            return Ok(());
        }
        if save {
            let mut turns = e.turns.clone();
            match s.laboratory_save(&mut e.lab, &mut turns) {
                Ok(()) => {
                    st.lab_edit = None;
                    if let Some(w) = &mut st.labs {
                        w.labs = s.laboratories().map_err(|e| e.0)?;
                    }
                }
                Err(x) => st.notice = Some(x.0),
            }
            return Ok(());
        }
        if cancel || !open {
            st.lab_edit = None;
        }
        Ok(())
    }

    fn turn_edit_show(st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let t = st.turn_edit.as_mut().unwrap();
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        egui::Window::new("Edit Lab Turnaround").id(egui::Id::unique("ml_turnedit")).default_width(420.0).max_size([520.0, 300.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("ml_turnedit_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Service Description");
                ui.add(TextEdit::singleline(&mut t.description).desired_width(240.0));
                ui.end_row();
                ui.label("Days Published");
                ui.add(TextEdit::singleline(&mut t.published).desired_width(60.0));
                ui.end_row();
                ui.label("Actual Days");
                ui.add(TextEdit::singleline(&mut t.actual).desired_width(60.0));
                ui.end_row();
            });
            ui.separator();
            ui.horizontal(|ui| {
                (save, cancel) = ok_cancel(ui, "Save");
            });
        });
        if save {
            match Session::lab_turnaround_check(&t.description, &t.published, &t.actual) {
                Ok((p, a)) => {
                    let e = st.lab_edit.as_mut().unwrap();
                    let row = t.row;
                    let mut lt = row.map_or_else(LabTurnaround::default, |i| e.turns[i].clone());
                    lt.description = t.description.clone();
                    lt.days_published = p;
                    lt.days_actual = a;
                    match row {
                        Some(i) => e.turns[i] = lt,
                        None => e.turns.push(lt),
                    }
                    st.turn_edit = None;
                }
                Err(x) => st.notice = Some(x.0),
            }
            return Ok(());
        }
        if cancel || !open {
            st.turn_edit = None;
        }
        Ok(())
    }

    // ------------------------------------------------------------ Employers

    fn emps_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let w = st.emps.as_mut().unwrap();
        let mut open = true;
        let (mut add, mut edit, mut delete, mut combine, mut close) = (false, false, false, false, false);
        let mut dbl = None;
        let ctrl = ctx.input(|i| i.modifiers.command);
        egui::Window::new("Employers").id(egui::Id::unique("ml_emps")).default_size([380.0, 520.0]).max_size([520.0, 660.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("", &[("Employer", 300.0)]);
            for e in &w.emps {
                g.add(cells([e.emp_name.clone()]));
            }
            let r = grid_box(ui, "ml_empgrid", &g, 380.0, |i| w.sel.contains(&i));
            if let Some(i) = r.double_clicked {
                dbl = Some(i);
            } else if let Some(i) = r.clicked {
                multi_click(&mut w.sel, i, ctrl);
            }
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                edit = ui.button("Edit").clicked();
                delete = ui.button("Delete").clicked();
                combine = ui.button("Combine").clicked();
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if add {
            st.emp_edit = Some(EmpEdit { emp: Employer::default(), name: String::new() });
        }
        let one = if w.sel.len() == 1 { Some(w.sel[0]) } else { None };
        if let Some(i) = dbl.or(if edit { one } else { None }) {
            let emp = w.emps[i].clone();
            st.emp_edit = Some(EmpEdit { name: emp.emp_name.clone(), emp });
        } else if edit {
            st.notice = Some("Please select one item first.".into());
        }
        if delete {
            match one {
                None => st.notice = Some("Please select one item first.".into()),
                Some(i) => match s.employer_delete_check(&w.emps[i].clone()) {
                    Ok(()) => st.ask = Some(Ask::EmpDelete),
                    Err(x) => st.notice = Some(x.0),
                },
            }
        }
        if combine {
            if w.sel.len() < 2 {
                st.notice = Some("Please select multiple items first while holding down the control key.".into());
            } else {
                st.ask = Some(Ask::EmpCombine);
            }
        }
        if close || !open {
            st.emps = None;
            s.employers_close().map_err(|e| e.0)?;
        }
        Ok(())
    }

    fn emp_edit_show(s: &mut Session, st: &mut State, ctx: &egui::Context) -> Outcome<()> {
        let e = st.emp_edit.as_mut().unwrap();
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        egui::Window::new("Employer").id(egui::Id::unique("ml_empedit")).default_width(380.0).max_size([480.0, 200.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.add(TextEdit::singleline(&mut e.name).desired_width(280.0));
            });
            ui.separator();
            ui.horizontal(|ui| {
                (save, cancel) = ok_cancel(ui, "Save");
            });
        });
        if save {
            let name = e.name.clone();
            match s.employer_save(&mut e.emp, &name) {
                Ok(()) => {
                    st.emp_edit = None;
                    if let Some(w) = &mut st.emps {
                        w.emps = s.employers().map_err(|e| e.0)?;
                        w.sel.clear();
                    }
                }
                Err(x) => st.notice = Some(x.0),
            }
            return Ok(());
        }
        if cancel || !open {
            st.emp_edit = None;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "lists_test.rs"]
mod lists_test;
