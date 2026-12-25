//! The patient's medical window (FormMedical) with its medication, problem and allergy windows and pickers. Opened
//! from the Chart module's patient information rows (Med Urgent, Medical Summary, Premedicate, Problems, Medications,
//! Allergies, Tobacco Use).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::medical::{AllergyEdit, DiseaseEdit, DiseasePick, MedPatEdit, Medical, FUNCTIONAL_STATUS, PROBLEM_STATUS, SNOMED_PROBLEM_TYPES, TABS};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, TextEdit};

#[cfg(test)]
#[path = "medical/medical_test.rs"]
mod medical_test;

pub struct Win {
    pub m: Medical,
    pub sel_problem: Option<usize>,
    pub sel_med: Option<usize>,
    pub sel_allergy: Option<usize>,
}

/// The medication list in selection mode (FormMedications, IsSelectionMode).
pub struct MedPick {
    pub search: String,
    pub rows: Vec<(i64, Vec<String>, bool)>,
    pub grid: Grid,
    pub sel: Option<usize>,
}

/// The problem list in multi-selection mode (FormDiseaseDefs).
pub struct DisPick {
    pub p: DiseasePick,
    pub sel: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    RemoveMed,
    DeleteProblem,
    DeleteAllergy,
    DeleteVital,
}

#[derive(Default)]
pub struct State {
    pub win: Option<Win>,
    pub med_pick: Option<MedPick>,
    pub dis_pick: Option<DisPick>,
    pub medpat: Option<MedPatEdit>,
    pub disease: Option<DiseaseEdit>,
    pub allergy: Option<AllergyEdit>,
    pub notice: Option<String>,
    pub ask: Option<Ask>,
    /// The vital sign window (FormVitalsignEdit2014).
    pub vital: Option<cd_core::vitals::VitalEdit>,
}

fn win(title: &str, id: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).id(egui::Id::unique(id)).collapsible(false).resizable(false)
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, is_sel: impl Fn(usize) -> bool) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid_with(&mut child, id, g, is_sel)
}

fn btn(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(Button::new(text).min_size(vec2(78.0, 26.0))).clicked()
}

fn labeled(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized([130.0, 20.0], egui::Label::new(label));
        add(ui);
    });
}

fn combo(ui: &mut egui::Ui, id: &str, items: &[String], index: &mut usize, enabled: bool, width: f32) {
    let cur = items.get(*index).cloned().unwrap_or_default();
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(id).selected_text(cur).width(width).show_ui(ui, |ui| {
            for (i, t) in items.iter().enumerate() {
                ui.selectable_value(index, i, t);
            }
        });
    });
}

fn med_pick_fill(p: &mut MedPick, s: &mut Session) -> Result<(), String> {
    p.rows = s.medications_rows(&p.search).map_err(|e| e.0)?;
    let mut g = Grid::new("All Medications", &[("Drug Name", 120.0), ("Generic Name", 120.0), ("InUse", 55.0), ("RxNorm", 70.0), ("Notes for Generic", 250.0)]);
    for r in &p.rows {
        g.add(cells(r.1.clone())).key = r.0;
    }
    p.grid = g;
    p.sel = None;
    Ok(())
}

impl Main {
    /// FormMedical for the patient, on the tab the row named ("tabMedical", "tabProblems" and so on).
    pub(super) fn medical_open(&mut self, pat_num: i64, tab: &str) {
        match self.session.medical_open(pat_num, tab) {
            Ok(m) => self.medical.win = Some(Win { m, sel_problem: None, sel_med: None, sel_allergy: None }),
            Err(e) => self.medical.notice = Some(e.0),
        }
    }

    pub(super) fn medical_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.medical;
        let s = &mut self.session;
        if st.win.is_none() && st.notice.is_none() {
            return Ok(());
        }
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("md_notice")).show(ctx, |ui| {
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
                Ask::RemoveMed => "Remove this medication from this patient?  Patient notes will be lost.",
                Ask::DeleteProblem | Ask::DeleteAllergy | Ask::DeleteVital => "Delete?",
            };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("md_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text);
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
                    answer_ask(st, s, a);
                }
            }
            return Ok(());
        }
        if st.med_pick.is_some() {
            show_med_pick(ctx, st, s);
        } else if st.dis_pick.is_some() {
            show_dis_pick(ctx, st, s);
        } else if st.medpat.is_some() {
            show_medpat(ctx, st, s);
        } else if st.disease.is_some() {
            show_disease(ctx, st, s);
        } else if st.allergy.is_some() {
            show_allergy(ctx, st, s);
        } else if st.vital.is_some() {
            show_vital(ctx, st, s);
        } else {
            show_main(ctx, st, s);
        }
        Ok(())
    }
}

fn refill(st: &mut State, s: &mut Session) {
    let Some(w) = st.win.as_mut() else { return };
    let r = s
        .medical_fill_meds(&mut w.m)
        .and_then(|_| s.medical_fill_problems(&mut w.m))
        .and_then(|_| s.medical_fill_allergies(&mut w.m))
        .and_then(|_| s.medical_fill_vitals(&mut w.m));
    if let Err(e) = r {
        st.notice = Some(e.0);
    }
    w.sel_med = None;
    w.sel_problem = None;
    w.sel_allergy = None;
}

fn answer_ask(st: &mut State, s: &mut Session, a: Ask) {
    let r = match a {
        Ask::RemoveMed => st.medpat.take().map(|e| s.medpat_remove(&e)),
        Ask::DeleteProblem => st.disease.take().map(|e| s.disease_delete(&e)),
        Ask::DeleteAllergy => st.allergy.take().map(|e| s.allergy_delete(&e)),
        Ask::DeleteVital => st.vital.take().map(|e| s.vital_delete(&e)),
    };
    if let Some(Err(e)) = r {
        st.notice = Some(e.0);
    }
    refill(st, s);
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Save,
    Cancel,
    AddMed,
    AddProblem,
    AddAllergy,
    Refill,
    OpenMed(usize),
    OpenProblem(usize),
    OpenAllergy(usize),
    AddVital,
    OpenVital(usize),
    NotBuilt(&'static str),
}

fn show_main(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.win.as_mut() else { return };
    let mut act = None;
    let title = format!("Medical - {}", cd_core::format::patient_lf(&w.m.patient));
    win(&title, "md_main").max_size(vec2(880.0, 600.0)).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (i, t) in TABS.iter().enumerate() {
                if ui.add(Button::selectable(w.m.tab == i, t.1)).clicked() {
                    w.m.tab = i;
                }
            }
        });
        ui.separator();
        ui.set_min_size(vec2(820.0, 470.0));
        match TABS[w.m.tab].0 {
            "tabMedical" => {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut w.m.premed, "Premedicate (PAC or other)");
                    ui.add_space(250.0);
                    ui.group(|ui| {
                        ui.label("Current Meds Documented");
                        ui.horizontal(|ui| {
                            if ui.radio(w.m.docs_yes, "Yes").clicked() {
                                w.m.docs_yes = true;
                                w.m.docs_no = false;
                            }
                            if ui.radio(w.m.docs_no, "No").clicked() {
                                w.m.docs_no = true;
                                w.m.docs_yes = false;
                            }
                        });
                    });
                });
                labeled(ui, "Med Urgent", |ui| {
                    ui.add(TextEdit::multiline(&mut w.m.med_urg_note).desired_width(640.0).desired_rows(2));
                });
                labeled(ui, "Medical Summary", |ui| {
                    ui.add(TextEdit::multiline(&mut w.m.medical).desired_width(640.0).desired_rows(4));
                });
                labeled(ui, "Service Notes", |ui| {
                    ui.add(TextEdit::multiline(&mut w.m.service).desired_width(640.0).desired_rows(3));
                });
                ui.label("Medical History - Complete and Detailed (does not show in chart)");
                ui.add(TextEdit::multiline(&mut w.m.medical_comp).desired_width(780.0).desired_rows(6));
                ui.horizontal(|ui| {
                    ui.add_enabled(false, Button::new("Print Medical")).on_disabled_hover_text("Printing is not built yet in this program.");
                    ui.weak("To print medications, use button in Medications tab.");
                });
            }
            "tabProblems" => {
                ui.horizontal(|ui| {
                    if btn(ui, "Add Problem") {
                        act = Some(Act::AddProblem);
                    }
                    if ui.checkbox(&mut w.m.show_inactive_problems, "Show Inactive Problems").changed() {
                        act = Some(Act::Refill);
                    }
                });
                let sel = w.sel_problem;
                let r = grid_box(ui, "md_problems", &w.m.problems_grid, vec2(810.0, 400.0), |i| sel == Some(i));
                if let Some(i) = r.clicked {
                    w.sel_problem = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    act = Some(Act::OpenProblem(i));
                }
            }
            "tabMedications" => {
                ui.horizontal(|ui| {
                    if btn(ui, "Add Medication") {
                        act = Some(Act::AddMed);
                    }
                    if ui.checkbox(&mut w.m.show_discontinued, "Show Discontinued Medications").changed() {
                        act = Some(Act::Refill);
                    }
                    ui.add_enabled(false, Button::new("Print Medications")).on_disabled_hover_text("Printing is not built yet in this program.");
                });
                let sel = w.sel_med;
                let r = grid_box(ui, "md_meds", &w.m.meds_grid, vec2(810.0, 400.0), |i| sel == Some(i));
                if let Some(i) = r.clicked {
                    w.sel_med = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    act = Some(Act::OpenMed(i));
                }
            }
            "tabAllergies" => {
                ui.horizontal(|ui| {
                    if btn(ui, "Add Allergy") {
                        act = Some(Act::AddAllergy);
                    }
                    if ui.checkbox(&mut w.m.show_inactive_allergies, "Show Inactive Allergies").changed() {
                        act = Some(Act::Refill);
                    }
                });
                let sel = w.sel_allergy;
                let r = grid_box(ui, "md_allergies", &w.m.allergies_grid, vec2(810.0, 400.0), |i| sel == Some(i));
                if let Some(i) = r.clicked {
                    w.sel_allergy = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    act = Some(Act::OpenAllergy(i));
                }
            }
            _ => {
                ui.horizontal(|ui| {
                    if btn(ui, "Add Vital Sign") {
                        act = Some(Act::AddVital);
                    }
                    if btn(ui, "Growth Chart") {
                        act = Some(Act::NotBuilt("The growth chart is not built yet in this program."));
                    }
                });
                let r = grid_box(ui, "md_vitals", &w.m.vitals_grid, vec2(810.0, 400.0), |_| false);
                if let Some(i) = r.double_clicked {
                    act = Some(Act::OpenVital(i));
                }
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            if btn(ui, "Save") {
                act = Some(Act::Save);
            }
            if btn(ui, "Cancel") {
                act = Some(Act::Cancel);
            }
        });
    });
    let Some(a) = act else { return };
    match a {
        Act::Save => {
            let Some(mut w) = st.win.take() else { return };
            if let Err(e) = s.medical_save(&mut w.m) {
                st.notice = Some(e.0);
                st.win = Some(w);
            }
        }
        Act::Cancel => st.win = None,
        Act::Refill => refill(st, s),
        Act::NotBuilt(m) => st.notice = Some(m.into()),
        Act::AddMed => {
            if let Err(e) = s.require(cd_model::EnumPermType::PatMedicationListEdit) {
                st.notice = Some(e.0);
                return;
            }
            let mut p = MedPick { search: String::new(), rows: vec![], grid: Grid::default(), sel: None };
            match med_pick_fill(&mut p, s) {
                Ok(()) => st.med_pick = Some(p),
                Err(e) => st.notice = Some(e),
            }
        }
        Act::AddProblem => {
            let Some(w) = st.win.as_ref() else { return };
            match s.disease_pick_open(&w.m) {
                Ok(p) => st.dis_pick = Some(DisPick { p, sel: vec![] }),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Act::AddAllergy => {
            let pat = w_pat(st);
            match s.allergy_new(pat) {
                Ok(e) => st.allergy = Some(e),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Act::OpenMed(i) => {
            let Some(mp) = st.win.as_ref().and_then(|w| w.m.meds.get(i).cloned()) else { return };
            match s.medpat_open(&mp) {
                Ok(e) => st.medpat = Some(e),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Act::OpenProblem(i) => {
            let Some(d) = st.win.as_ref().and_then(|w| w.m.problems.get(i).cloned()) else { return };
            match s.disease_open(&d) {
                Ok(e) => st.disease = Some(e),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Act::AddVital => {
            let pat = w_pat(st);
            match s.vital_new(pat) {
                Ok(e) => {
                    st.notice = e.loinc_notice.clone();
                    st.vital = Some(e);
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        Act::OpenVital(i) => {
            let Some(num) = st.win.as_ref().and_then(|w| w.m.vitals.get(i)).map(|v| v.vitalsign_num) else { return };
            match s.vital_open(num) {
                Ok(Some(e)) => {
                    st.notice = e.loinc_notice.clone();
                    st.vital = Some(e);
                }
                Ok(None) => refill(st, s),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Act::OpenAllergy(i) => {
            let Some(a) = st.win.as_ref().and_then(|w| w.m.allergies.get(i).cloned()) else { return };
            match s.allergy_open(&a) {
                Ok(e) => st.allergy = Some(e),
                Err(e) => st.notice = Some(e.0),
            }
        }
    }
}

fn w_pat(st: &State) -> i64 {
    st.win.as_ref().map(|w| w.m.patient.pat_num).unwrap_or(0)
}

fn show_med_pick(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(p) = st.med_pick.as_mut() else { return };
    let (mut ok, mut cancel, mut search) = (false, false, false);
    win("Select Medication", "md_medpick").max_size(vec2(760.0, 560.0)).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Search");
            if ui.add(TextEdit::singleline(&mut p.search).desired_width(200.0)).changed() {
                search = true;
            }
            ui.weak("Medications are added and edited in Lists > Medications.");
        });
        let sel = p.sel;
        let r = grid_box(ui, "md_medpick_grid", &p.grid, vec2(720.0, 400.0), |i| sel == Some(i));
        if let Some(i) = r.clicked {
            p.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            p.sel = Some(i);
            ok = true;
        }
        ui.horizontal(|ui| {
            if btn(ui, "OK") {
                ok = true;
            }
            if btn(ui, "Cancel") {
                cancel = true;
            }
        });
    });
    if search {
        if let Err(e) = med_pick_fill(p, s) {
            st.notice = Some(e);
        }
        return;
    }
    if cancel {
        st.med_pick = None;
        return;
    }
    if ok {
        let Some(i) = p.sel else {
            st.notice = Some("Please select an item first.".into());
            return;
        };
        let num = p.grid.rows[i].key;
        st.med_pick = None;
        match s.medpat_new(w_pat(st), num) {
            Ok(e) => st.medpat = Some(e),
            Err(e) => st.notice = Some(e.0),
        }
    }
}

fn show_dis_pick(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(p) = st.dis_pick.as_mut() else { return };
    let (mut ok, mut cancel) = (false, false);
    win("Problems", "md_dispick").max_size(vec2(560.0, 560.0)).show(ctx, |ui| {
        ui.label("Hold Ctrl to select more than one. Problems the patient already has as active are shaded.");
        let sel = p.sel.clone();
        let r = grid_box(ui, "md_dispick_grid", &p.p.grid, vec2(500.0, 400.0), |i| sel.contains(&i));
        if let Some(i) = r.clicked {
            if ui.input(|x| x.modifiers.ctrl) {
                if let Some(k) = p.sel.iter().position(|x| *x == i) {
                    p.sel.remove(k);
                } else {
                    p.sel.push(i);
                }
            } else {
                p.sel = vec![i];
            }
        }
        if let Some(i) = r.double_clicked {
            p.sel = vec![i];
            ok = true;
        }
        ui.horizontal(|ui| {
            if btn(ui, "OK") {
                ok = true;
            }
            if btn(ui, "Cancel") {
                cancel = true;
            }
        });
    });
    if cancel {
        st.dis_pick = None;
        return;
    }
    if ok {
        if p.sel.is_empty() {
            st.notice = Some("Please select an item first.".into());
            return;
        }
        let mut idx = p.sel.clone();
        idx.sort();
        let defs: Vec<i64> = idx.iter().filter_map(|i| p.p.grid.rows.get(*i)).map(|r| r.key).collect();
        st.dis_pick = None;
        let Some(w) = st.win.as_mut() else { return };
        if let Err(e) = s.problems_add(&mut w.m, &defs) {
            st.notice = Some(e.0);
        }
    }
}

fn show_medpat(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(e) = st.medpat.as_mut() else { return };
    let (mut save, mut cancel, mut remove) = (false, false, false);
    win("Medication for Patient", "md_medpat").max_size(vec2(620.0, 520.0)).show(ctx, |ui| {
        labeled(ui, "Drug Name", |ui| {
            ui.add_enabled(false, TextEdit::singleline(&mut e.med_name.clone()).desired_width(360.0));
        });
        if e.has_medication {
            labeled(ui, "Generic Name", |ui| {
                ui.add_enabled(false, TextEdit::singleline(&mut e.generic_name.clone()).desired_width(360.0));
            });
            labeled(ui, "Notes for Generic", |ui| {
                ui.add_enabled(false, TextEdit::multiline(&mut e.generic_notes.clone()).desired_width(360.0).desired_rows(2));
            });
        }
        labeled(ui, "RxNorm", |ui| {
            ui.add_enabled(false, TextEdit::singleline(&mut e.rx_norm.clone()).desired_width(360.0));
        });
        ui.separator();
        let provs: Vec<String> = e.providers.iter().map(|p| p.1.clone()).collect();
        labeled(ui, "Prescribing Provider", |ui| combo(ui, "md_medpat_prov", &provs, &mut e.prov_index, e.prov_enabled, 240.0));
        let label = e.pat_note_label.clone();
        labeled(ui, &label, |ui| {
            ui.add(TextEdit::multiline(&mut e.pat_note).desired_width(360.0).desired_rows(4));
        });
        labeled(ui, "Date Start", |ui| {
            ui.add(TextEdit::singleline(&mut e.date_start).desired_width(100.0));
            if ui.button("Today").clicked() {
                e.date_start = cd_core::format::short_date(chrono::Local::now().date_naive());
            }
        });
        labeled(ui, "Date Stop", |ui| {
            ui.add(TextEdit::singleline(&mut e.date_stop).desired_width(100.0));
            if ui.button("Today").clicked() {
                e.date_stop = cd_core::format::short_date(chrono::Local::now().date_naive());
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(e.can_edit, Button::new("Remove").min_size(vec2(78.0, 26.0))).clicked() {
                remove = true;
            }
            ui.add_space(260.0);
            if ui.add_enabled(e.can_edit, Button::new("Save").min_size(vec2(78.0, 26.0))).clicked() {
                save = true;
            }
            if btn(ui, "Cancel") {
                cancel = true;
            }
        });
    });
    if cancel {
        st.medpat = None;
    } else if remove {
        if e.is_new {
            st.medpat = None;
        } else {
            st.ask = Some(Ask::RemoveMed);
        }
    } else if save {
        let Some(mut e) = st.medpat.take() else { return };
        match s.medpat_save(&mut e) {
            Ok(()) => refill(st, s),
            Err(x) => {
                st.notice = Some(x.0);
                st.medpat = Some(e);
            }
        }
    }
}

fn show_disease(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(e) = st.disease.as_mut() else { return };
    let (mut save, mut cancel, mut delete) = (false, false, false);
    win("Problem", "md_disease").max_size(vec2(620.0, 520.0)).show(ctx, |ui| {
        for (label, text) in [("Problem", &e.problem), ("SNOMED CT", &e.snomed), ("ICD-9", &e.icd9), ("ICD-10", &e.icd10)] {
            labeled(ui, label, |ui| {
                ui.add_enabled(false, TextEdit::singleline(&mut text.clone()).desired_width(380.0));
            });
        }
        let status: Vec<String> = PROBLEM_STATUS.iter().map(|x| x.to_string()).collect();
        labeled(ui, "Status", |ui| combo(ui, "md_dis_status", &status, &mut e.status, true, 160.0));
        labeled(ui, "Date Start", |ui| {
            ui.add(TextEdit::singleline(&mut e.date_start).desired_width(100.0));
            if ui.button("Today").clicked() {
                e.date_start = cd_core::format::short_date(chrono::Local::now().date_naive());
            }
        });
        labeled(ui, "Date Stop", |ui| {
            ui.add(TextEdit::singleline(&mut e.date_stop).desired_width(100.0));
            if ui.button("Today").clicked() {
                e.date_stop = cd_core::format::short_date(chrono::Local::now().date_naive());
            }
        });
        let types: Vec<String> = SNOMED_PROBLEM_TYPES.iter().map(|x| x.0.to_string()).collect();
        labeled(ui, "Problem Type", |ui| combo(ui, "md_dis_type", &types, &mut e.snomed_type, true, 200.0));
        let funcs: Vec<String> = FUNCTIONAL_STATUS.iter().map(|x| x.to_string()).collect();
        labeled(ui, "Functional Status", |ui| combo(ui, "md_dis_func", &funcs, &mut e.functional, true, 200.0));
        labeled(ui, "Note", |ui| {
            ui.add(TextEdit::multiline(&mut e.note).desired_width(380.0).desired_rows(4));
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(e.can_edit, Button::new("Delete").min_size(vec2(78.0, 26.0))).clicked() {
                delete = true;
            }
            ui.add_space(260.0);
            if ui.add_enabled(e.can_edit, Button::new("Save").min_size(vec2(78.0, 26.0))).clicked() {
                save = true;
            }
            if btn(ui, "Cancel") {
                cancel = true;
            }
        });
    });
    if cancel {
        st.disease = None;
    } else if delete {
        let r = s.disease_delete_check(e);
        match r {
            Ok(()) => st.ask = Some(Ask::DeleteProblem),
            Err(x) => st.notice = Some(x.0),
        }
    } else if save {
        let Some(mut e) = st.disease.take() else { return };
        match s.disease_save(&mut e) {
            Ok(()) => refill(st, s),
            Err(x) => {
                st.notice = Some(x.0);
                st.disease = Some(e);
            }
        }
    }
}

fn show_allergy(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(e) = st.allergy.as_mut() else { return };
    let (mut save, mut cancel, mut delete) = (false, false, false);
    win("Allergy", "md_allergy").max_size(vec2(560.0, 420.0)).show(ctx, |ui| {
        let defs: Vec<String> = e.defs.iter().map(|d| d.description.clone()).collect();
        labeled(ui, "Allergy", |ui| combo(ui, "md_alg_def", &defs, &mut e.def_index, true, 240.0));
        labeled(ui, "Reaction", |ui| {
            ui.add(TextEdit::singleline(&mut e.reaction).desired_width(300.0));
        });
        labeled(ui, "SNOMED CT Reaction", |ui| {
            let mut t = e.snomed_reaction.as_ref().map(|x| x.1.clone()).unwrap_or_default();
            ui.add_enabled(false, TextEdit::singleline(&mut t).desired_width(240.0));
            ui.add_enabled(false, Button::new("...")).on_disabled_hover_text("Not built yet: the SNOMED picker needs the SNOMED list.");
            if ui.button("None").clicked() {
                e.snomed_reaction = None;
            }
        });
        labeled(ui, "Date of Reaction", |ui| {
            ui.add(TextEdit::singleline(&mut e.date).desired_width(100.0));
        });
        ui.checkbox(&mut e.active, "Is Active");
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(e.can_edit, Button::new("Delete").min_size(vec2(78.0, 26.0))).clicked() {
                delete = true;
            }
            ui.add_space(200.0);
            if ui.add_enabled(e.can_edit, Button::new("Save").min_size(vec2(78.0, 26.0))).clicked() {
                save = true;
            }
            if btn(ui, "Cancel") {
                cancel = true;
            }
        });
    });
    if cancel {
        st.allergy = None;
    } else if delete {
        if e.is_new {
            st.allergy = None;
        } else {
            st.ask = Some(Ask::DeleteAllergy);
        }
    } else if save {
        let Some(mut e) = st.allergy.take() else { return };
        match s.allergy_save(&mut e) {
            Ok(()) => refill(st, s),
            Err(x) => {
                st.notice = Some(x.0);
                st.allergy = Some(e);
            }
        }
    }
}

/// FormVitalsignEdit2014: the exam's date, height, weight, BMI, blood pressure, pulse and the LOINC exam codes.
fn show_vital(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(e) = st.vital.as_mut() else { return };
    let (mut save, mut cancel, mut delete) = (false, false, false);
    let (mut calc, mut date_left) = (false, false);
    let bps_code = s.vital_bp_code(&e.bp_sys, "8480-6");
    let bpd_code = s.vital_bp_code(&e.bp_dia, "8462-4");
    win("Vital Sign", "md_vital").show(ctx, |ui| {
        ui.set_width(460.0);
        labeled(ui, "Date", |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut e.date).desired_width(90.0));
            date_left = r.lost_focus();
        });
        labeled(ui, "Height (inches)", |ui| {
            calc |= ui.add(egui::TextEdit::singleline(&mut e.height).desired_width(60.0)).changed();
        });
        let heights: Vec<String> = std::iter::once("none".to_string()).chain(e.height_codes.iter().map(Session::vital_code_text)).collect();
        labeled(ui, "Height Exam Code", |ui| combo(ui, "md_vital_hc", &heights, &mut e.height_sel, true, 240.0));
        labeled(ui, "Weight (lbs.)", |ui| {
            calc |= ui.add(egui::TextEdit::singleline(&mut e.weight).desired_width(60.0)).changed();
        });
        let weights: Vec<String> = std::iter::once("none".to_string()).chain(e.weight_codes.iter().map(Session::vital_code_text)).collect();
        labeled(ui, "Weight Exam Code", |ui| combo(ui, "md_vital_wc", &weights, &mut e.weight_sel, true, 240.0));
        labeled(ui, "BMI", |ui| {
            ui.add_enabled(false, egui::TextEdit::singleline(&mut e.bmi_text.clone()).desired_width(60.0));
            ui.label(&e.weight_label);
            ui.label(&e.bmi_exam_code_text);
        });
        if e.percentile_visible {
            labeled(ui, "BMI Percentile", |ui| {
                ui.add_enabled(false, egui::TextEdit::singleline(&mut e.percentile_text.clone()).desired_width(40.0));
                ui.label(&e.percentile_code_text);
            });
        }
        labeled(ui, "BP Systolic", |ui| {
            ui.add(egui::TextEdit::singleline(&mut e.bp_sys).desired_width(60.0));
            ui.label(&bps_code);
        });
        labeled(ui, "BP Diastolic", |ui| {
            ui.add(egui::TextEdit::singleline(&mut e.bp_dia).desired_width(60.0));
            ui.label(&bpd_code);
        });
        labeled(ui, "Pulse", |ui| {
            ui.add(egui::TextEdit::singleline(&mut e.pulse).desired_width(60.0));
        });
        ui.label(egui::RichText::new("Pregnancy, the \"not performed\" reason and interventions are not built yet; a vital sign keeps the ones it has.").small().weak());
        ui.separator();
        ui.horizontal(|ui| {
            if btn(ui, "Delete") {
                delete = true;
            }
            if btn(ui, "Save") {
                save = true;
            }
            if btn(ui, "Cancel") {
                cancel = true;
            }
        });
    });
    if date_left {
        s.vital_date_left(e);
    } else if calc {
        s.vital_calc(e);
    }
    if save {
        if let Err(x) = s.vital_save(e) {
            st.notice = Some(x.0);
            return;
        }
        st.vital = None;
        refill(st, s);
    } else if delete {
        if e.is_new {
            st.vital = None;
        } else {
            st.ask = Some(Ask::DeleteVital);
        }
    } else if cancel {
        st.vital = None;
    }
}
