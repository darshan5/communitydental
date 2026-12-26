//! Tools > Certifications, Tools > Evaluations, Tools > Setup Wizard and Misc Tools > Database Maintenance Pat.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::dbm::{DbmLists, DbmMethod, DbmMode};
use cd_core::grid::{cells, Grid};
use cd_core::school_tools::*;
use cd_core::setup_wizard::Wizard;
use cd_core::Session;
use cd_model::*;
use eframe::egui::{self, Button, ComboBox, Id, TextEdit};
use std::collections::VecDeque;

#[cfg(test)]
#[path = "school_tools_test.rs"]
mod school_tools_test;

// ------------------------------------------------------------------------------------------------ state

pub(super) struct CertSetupWin {
    pub defs: Vec<Def>,
    pub cat: Option<usize>,
    pub list: Vec<Cert>,
    pub grid: Grid,
    pub sel: Option<usize>,
    pub edit: Option<CertEditWin>,
    pub ask_delete: bool,
}

pub(super) struct CertWin {
    pub data: CertData,
    pub by_cert: bool,
    /// 0 = Any.
    pub sup: usize,
    pub emps: Vec<i64>,
    pub emp: Option<i64>,
    pub search: String,
    pub cats_all: bool,
    pub cats_sel: Vec<i64>,
    pub cats2_all: bool,
    pub cats2_sel: Vec<i64>,
    pub certs: Vec<Cert>,
    pub cert: Option<usize>,
    pub incomplete: bool,
    pub sort_date: bool,
    pub sort_date2: bool,
    pub grid: Grid,
    pub emp_edit: Option<CertEmpWin>,
    pub ask_delete: bool,
    pub setup: Option<CertSetupWin>,
}

impl CertWin {
    fn emps_from(list: Vec<&Employee>) -> Vec<i64> {
        list.into_iter().map(|e| e.employee_num).collect()
    }

    fn emp_name(&self, n: i64) -> String {
        self.data.employees.iter().find(|e| e.employee_num == n).map_or(String::new(), |e| format!("{} {}", e.f_name, e.l_name))
    }

    /// FillGrid.
    pub fn fill(&mut self, s: &mut Session) -> cd_core::Result<()> {
        if self.by_cert {
            let cert = self.cert.and_then(|i| self.certs.get(i)).cloned();
            let ces = match &cert {
                Some(c) => s.cert_emps_for_cert(c.cert_num)?,
                None => vec![],
            };
            self.grid = self.data.grid_by_cert(cert.as_ref(), &ces, self.sort_date2);
        } else {
            let ces = match self.emp {
                Some(e) => s.cert_emps_for_employee(e)?,
                None => vec![],
            };
            self.grid = self.data.grid_by_category(&ces, self.cats_all, &self.cats_sel, self.incomplete, self.sort_date);
        }
        Ok(())
    }

    /// listBoxCategories2_SelectionChangeCommitted: the cert list refilled, its first item selected.
    fn refill_certs(&mut self) {
        self.certs = self.data.certs_for_categories(self.cats2_all, &self.cats2_sel);
        self.cert = if self.certs.is_empty() { None } else { Some(0) };
    }
}

pub(super) enum ScaleFor {
    Def,
    Crit,
}

pub(super) struct EvalsWin {
    pub data: EvalsData,
    pub course: usize,
    pub instructor: usize,
    pub start: String,
    pub end: String,
    pub last: String,
    pub first: String,
    pub prov: String,
    pub rows: Vec<EvalRow>,
    pub sel: Option<usize>,
    pub defs: Option<DefsWin>,
    pub edit: Option<EditWin>,
    pub def_edit: Option<DefEditWin>,
    pub crit: Option<(CritDefEdit, bool)>,
    pub scale_pick: Option<(ScaleFor, Vec<GradingScale>, Option<usize>)>,
    pub course_pick: Option<(Vec<SchoolCourse>, Option<usize>)>,
}

pub(super) struct DefsWin {
    pub selection: bool,
    pub course: usize,
    pub rows: Vec<EvalDefRow>,
    pub sel: Option<usize>,
}

pub(super) struct EditWin {
    pub e: EvalEdit,
    pub crit: Option<usize>,
    pub ask_delete: bool,
    pub students: Option<(Vec<Provider>, Option<usize>)>,
}

pub(super) struct DefEditWin {
    pub d: EvalDefEdit,
    pub sel: Vec<usize>,
    pub ask_delete: bool,
    pub ask_title: bool,
}

pub(super) struct WizWin {
    pub wiz: Wizard,
    pub sel: Vec<usize>,
}

pub(super) struct PatDbmWin {
    pub lists: DbmLists,
    pub pat_num: i64,
    pub patient: String,
    pub tab: usize,
    pub verbose: bool,
    pub show_hidden: bool,
    pub sel_checks: Vec<usize>,
    pub sel_old: Vec<usize>,
    pub res_checks: Vec<String>,
    pub res_old: Vec<String>,
    pub run: Option<(bool, DbmMode, VecDeque<usize>, String)>,
    pub breakdown: Option<String>,
}

#[derive(Default)]
pub struct State {
    pub(super) msgs: VecDeque<String>,
    pub(super) certs: Option<CertWin>,
    pub(super) evals: Option<EvalsWin>,
    pub(super) wizard: Option<WizWin>,
    pub(super) pat_dbm: Option<PatDbmWin>,
    /// Setup items the wizard asked to open, done by the main window.
    pub(super) wiz_open: Vec<&'static str>,
    pub(super) pick_pat: bool,
}

fn date_or(text: &str) -> Option<chrono::NaiveDate> {
    cd_core::format::parse_short_date(text)
}

fn modal_ok(ctx: &egui::Context, id: &str, text: &str) -> bool {
    let mut ok = false;
    egui::Modal::new(Id::unique(id)).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.label(text.replace("\r\n", "\n"));
        if ui.button("OK").clicked() {
            ok = true;
        }
    });
    ok
}

/// A Yes/No (or OK/Cancel) question: Some(answer) once answered.
fn modal_ask(ctx: &egui::Context, id: &str, text: &str, yes: &str, no: &str) -> Option<bool> {
    let mut r = None;
    egui::Modal::new(Id::unique(id)).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.label(text.replace("\r\n", "\n"));
        ui.horizontal(|ui| {
            if ui.button(yes).clicked() {
                r = Some(true);
            }
            if ui.button(no).clicked() {
                r = Some(false);
            }
        });
    });
    r
}

fn multi_click(selected: &mut Vec<usize>, i: usize, ctrl: bool) {
    if ctrl {
        if let Some(k) = selected.iter().position(|x| *x == i) {
            selected.remove(k);
        } else {
            selected.push(i);
            selected.sort();
        }
    } else {
        *selected = vec![i];
    }
}

/// A category list box with "All" first (multi-select; All ignores the rest).
fn cat_list(ui: &mut egui::Ui, id: &str, defs: &[Def], all: &mut bool, sel: &mut Vec<i64>) -> bool {
    let mut changed = false;
    let ctrl = ui.input(|i| i.modifiers.command);
    egui::ScrollArea::vertical().id_salt(id).max_height(140.0).show(ui, |ui| {
        if ui.selectable_label(*all, "All").clicked() {
            if ctrl {
                *all = !*all;
            } else {
                *all = true;
                sel.clear();
            }
            changed = true;
        }
        for d in defs {
            let on = sel.contains(&d.def_num);
            if ui.selectable_label(on, &d.item_name).clicked() {
                if ctrl {
                    if on {
                        sel.retain(|x| *x != d.def_num);
                    } else {
                        sel.push(d.def_num);
                    }
                } else {
                    *all = false;
                    *sel = vec![d.def_num];
                }
                changed = true;
            }
        }
    });
    changed
}

// ------------------------------------------------------------------------------------------------ menus

impl Main {
    /// Tools > Certifications (after Billing/Finance Charges in 24.3's menu).
    pub(super) fn school_cert_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        if ui.add_enabled(!busy, Button::new("Certifications")).clicked() {
            self.certs_open();
            ui.close();
        }
    }

    /// Tools > Evaluations (after Database Maintenance), hidden with EasyHideDentalSchools.
    pub(super) fn school_eval_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        let hide = self.session.db.pref("EasyHideDentalSchools").ok().flatten().is_some_and(|v| v == "1");
        if !hide && ui.add_enabled(!busy, Button::new("Evaluations")).clicked() {
            self.evals_open();
            ui.close();
        }
    }

    /// Tools > Setup Wizard (after Repeating Charges).
    pub(super) fn school_wizard_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        if ui.add_enabled(!busy, Button::new("Setup Wizard")).clicked() {
            self.wizard_open();
            ui.close();
        }
    }

    pub(super) fn certs_open(&mut self) {
        let st = &mut self.school;
        if st.certs.is_some() {
            return;
        }
        let s = &mut self.session;
        let r = (|| -> cd_core::Result<CertWin> {
            let data = s.cert_load()?;
            let emps = CertWin::emps_from(data.employees_shown());
            let mut w = CertWin {
                data,
                by_cert: false,
                sup: 0,
                emps,
                emp: None,
                search: String::new(),
                cats_all: true,
                cats_sel: vec![],
                cats2_all: true,
                cats2_sel: vec![],
                certs: vec![],
                cert: None,
                incomplete: false,
                sort_date: false,
                sort_date2: false,
                grid: Grid::default(),
                emp_edit: None,
                ask_delete: false,
                setup: None,
            };
            w.certs = w.data.certs_for_categories(true, &[]);
            w.fill(s)?;
            Ok(w)
        })();
        match r {
            Ok(w) => st.certs = Some(w),
            Err(e) => st.msgs.push_back(e.0),
        }
    }

    pub(super) fn evals_open(&mut self) {
        let st = &mut self.school;
        let s = &mut self.session;
        let r = (|| -> cd_core::Result<EvalsWin> {
            let data = s.evals_open()?;
            let today = cd_core::format::short_date_raw(s.today());
            let instructor = data.instructor_index();
            let mut w = EvalsWin {
                data,
                course: 0,
                instructor,
                start: today.clone(),
                end: today,
                last: String::new(),
                first: String::new(),
                prov: String::new(),
                rows: vec![],
                sel: None,
                defs: None,
                edit: None,
                def_edit: None,
                crit: None,
                scale_pick: None,
                course_pick: None,
            };
            evals_fill(s, &mut w)?;
            Ok(w)
        })();
        match r {
            Ok(w) => st.evals = Some(w),
            Err(e) => st.msgs.push_back(e.0),
        }
    }

    pub(super) fn wizard_open(&mut self) {
        let st = &mut self.school;
        let s = &mut self.session;
        if let Err(e) = s.require(EnumPermType::SetupWizard) {
            st.msgs.push_back(e.0);
            return;
        }
        match s.setup_wizard() {
            Ok(wiz) => st.wizard = Some(WizWin { wiz, sel: vec![] }),
            Err(e) => st.msgs.push_back(e.0),
        }
    }

    /// Misc Tools > Database Maintenance Pat (no permission check, as 24.3), for the current patient.
    pub(super) fn pat_dbm_open(&mut self) {
        let pat = self.patient.as_ref().map_or(0, |p| p.pat_num);
        let st = &mut self.school;
        let s = &mut self.session;
        let clinic = 0;
        match s.dbm_pat_open(clinic) {
            Ok(lists) => {
                let patient = pat_name(s, pat);
                let n = lists.checks.len();
                let o = lists.old_rows(false).len();
                st.pat_dbm = Some(PatDbmWin {
                    lists,
                    pat_num: pat,
                    patient,
                    tab: 0,
                    verbose: false,
                    show_hidden: false,
                    sel_checks: vec![],
                    sel_old: vec![],
                    res_checks: vec![String::new(); n],
                    res_old: vec![String::new(); o],
                    run: None,
                    breakdown: None,
                })
            }
            Err(e) => st.msgs.push_back(e.0),
        }
    }

    /// The Select Patient window's pick for Database Maintenance Pat.
    pub(super) fn pat_dbm_picked(&mut self, pat_num: i64) -> Outcome<()> {
        let name = pat_name(&mut self.session, pat_num);
        if let Some(w) = self.school.pat_dbm.as_mut() {
            w.pat_num = pat_num;
            w.patient = name;
        }
        Ok(())
    }

    pub(super) fn school_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        {
            let st = &mut self.school;
            if let Some(m) = st.msgs.front().cloned() {
                if modal_ok(ctx, "sc_msg", &m) {
                    st.msgs.pop_front();
                }
                return Ok(());
            }
            let s = &mut self.session;
            certs_window(ctx, st, s);
            evals_window(ctx, st, s);
            wizard_window(ctx, st, s);
            pat_dbm_window(ctx, st, s);
        }
        if std::mem::take(&mut self.school.pick_pat) {
            self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
            self.pick_for = Some(super::shell::PickFor::DbmPat);
        }
        let opens = std::mem::take(&mut self.school.wiz_open);
        for name in opens {
            self.wizard_item_open(name);
        }
        Ok(())
    }

    /// Opens the setup window 24.3's wizard step edits.
    fn wizard_item_open(&mut self, name: &str) {
        match name {
            "Basic Features" => match self.session.show_features_open() {
                Ok(f) => self.clinics.features = Some(super::clinics::FeaturesWin { f, password: None, ask_econnector: false }),
                Err(e) => self.school.msgs.push_back(e.0),
            },
            "Providers" => self.open_providers(),
            "Employees" => match self.session.employees_open() {
                Ok(v) => self.setup_provs.employees = Some(v),
                Err(e) => self.school.msgs.push_back(e.0),
            },
            "Fee Schedules" => match self.session.fee_scheds_open() {
                Ok(v) => self.setup_fees.scheds = Some(v),
                Err(e) => self.school.msgs.push_back(e.0),
            },
            "Clinics" => self.clinics_open(),
            "Operatories" => match self.session.ops_setup_open() {
                Ok(v) => self.setup_appts.ops = Some(v),
                Err(e) => self.school.msgs.push_back(e.0),
            },
            "Practice Info" => match self.session.practice_open() {
                Ok(v) => self.setup_provs.practice = Some(v),
                Err(e) => self.school.msgs.push_back(e.0),
            },
            "Printer/Scanner" => match self.session.printers_open() {
                Ok(v) => self.setup_more2.printers = Some((v, None)),
                Err(e) => self.school.msgs.push_back(e.0),
            },
            "Definitions" => self.setup_core_defs_open(),
            _ => self.school.msgs.push_back("Entering the Registration Key is not built yet in this program.".into()),
        }
    }
}

fn pat_name(s: &mut Session, pat: i64) -> String {
    if pat == 0 {
        return String::new();
    }
    s.db.select_one::<Patient>(pat).ok().flatten().map_or(String::new(), |p| {
        let mut n = p.f_name.clone();
        if !p.preferred.is_empty() {
            n += &format!(" '{}'", p.preferred);
        }
        if !p.middle_i.is_empty() {
            n += &format!(" {}", p.middle_i);
        }
        format!("{n} {}", p.l_name)
    })
}

// ------------------------------------------------------------------------------------------------ certifications

fn certs_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.certs.as_mut() else { return };
    let mut msgs: Vec<String> = vec![];
    // The completion window.
    if let Some(ew) = w.emp_edit.as_mut() {
        if w.ask_delete {
            if let Some(a) = modal_ask(ctx, "sc_ce_del", "Delete Certification Completion?", "OK", "Cancel") {
                w.ask_delete = false;
                if a {
                    let num = ew.ce.cert_employee_num;
                    match s.cert_emp_delete(num) {
                        Ok(()) => {
                            w.emp_edit = None;
                            if let Err(e) = w.fill(s) {
                                msgs.push(e.0);
                            }
                        }
                        Err(e) => msgs.push(e.0),
                    }
                }
            }
        } else {
            let mut open = true;
            let mut close = false;
            let mut saved = false;
            egui::Window::new("Employee Certification").id(Id::unique("sc_ce")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sc_ce_g").num_columns(2).show(ui, |ui| {
                    ui.label("Employee");
                    ui.add_enabled(false, TextEdit::singleline(&mut ew.employee.clone()));
                    ui.end_row();
                    ui.label("Certification");
                    ui.add_enabled(false, TextEdit::singleline(&mut ew.cert.clone()));
                    ui.end_row();
                    ui.label("Category");
                    ui.add_enabled(false, TextEdit::singleline(&mut ew.category.clone()));
                    ui.end_row();
                    ui.label("Date Completed");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut ew.date).desired_width(90.0));
                        if ui.button("Today").clicked() {
                            ew.date = cd_core::format::short_date_raw(s.today());
                        }
                    });
                    ui.end_row();
                    ui.label("Note");
                    ui.add(TextEdit::multiline(&mut ew.note).desired_rows(3));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        if ew.is_new {
                            close = true;
                        } else {
                            w.ask_delete = true;
                        }
                    }
                    if ui.button("Save").clicked() {
                        match s.cert_emp_save(ew) {
                            Ok(_) => saved = true,
                            Err(e) => msgs.push(e.0),
                        }
                    }
                });
            });
            if !open || close || saved {
                w.emp_edit = None;
            }
            if saved {
                if let Err(e) = w.fill(s) {
                    msgs.push(e.0);
                }
            }
        }
    }
    cert_setup_window(ctx, w, s, &mut msgs);
    let mut open = true;
    let mut refill = false;
    let mut dbl: Option<usize> = None;
    let mut setup = false;
    egui::Window::new("Certifications").id(Id::unique("sc_certs")).collapsible(false).resizable(true).default_size([1020.0, 620.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Order By");
            if ui.radio(!w.by_cert, "Category").clicked() {
                w.by_cert = false;
                refill = true;
            }
            if ui.radio(w.by_cert, "Certification").clicked() {
                w.by_cert = true;
                refill = true;
            }
            ui.separator();
            if ui.button("Setup").clicked() {
                setup = true;
            }
        });
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(230.0);
                if !w.by_cert {
                    ui.horizontal(|ui| {
                        ui.label("Search First Name");
                        if ui.add(TextEdit::singleline(&mut w.search).desired_width(110.0)).changed() {
                            w.sup = 0;
                            let list = w.data.employees_search(&w.search);
                            w.emps = CertWin::emps_from(list);
                            if w.emps.len() == 1 {
                                w.emp = Some(w.emps[0]);
                                refill = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Reports To");
                        let sup_text = if w.sup == 0 { "Any".to_string() } else { w.data.supervisors.get(w.sup - 1).map_or(String::new(), |e| e.f_name.clone()) };
                        let mut pick = None;
                        ComboBox::from_id_salt("sc_sup").selected_text(sup_text).show_ui(ui, |ui| {
                            if ui.selectable_label(w.sup == 0, "Any").clicked() {
                                pick = Some(0);
                            }
                            for (i, e) in w.data.supervisors.iter().enumerate() {
                                if ui.selectable_label(w.sup == i + 1, &e.f_name).clicked() {
                                    pick = Some(i + 1);
                                }
                            }
                        });
                        if let Some(p) = pick {
                            w.sup = p;
                            if p == 0 {
                                w.emps = CertWin::emps_from(w.data.employees_shown());
                                refill = true;
                            } else if let Some(sup) = w.data.supervisors.get(p - 1).map(|e| e.employee_num) {
                                w.emps = CertWin::emps_from(w.data.employees_for_supervisor(sup));
                            }
                        }
                    });
                    ui.label("Employee");
                    egui::ScrollArea::vertical().id_salt("sc_emps").max_height(260.0).show(ui, |ui| {
                        for n in w.emps.clone() {
                            if ui.selectable_label(w.emp == Some(n), w.emp_name(n)).clicked() {
                                w.emp = Some(n);
                                refill = true;
                            }
                        }
                    });
                    ui.label("Categories");
                    refill |= cat_list(ui, "sc_cats", &w.data.defs, &mut w.cats_all, &mut w.cats_sel);
                    refill |= ui.checkbox(&mut w.incomplete, "Only show incomplete").changed();
                    refill |= ui.checkbox(&mut w.sort_date, "Sort by completion date").changed();
                } else {
                    ui.label("Categories");
                    if cat_list(ui, "sc_cats2", &w.data.defs, &mut w.cats2_all, &mut w.cats2_sel) {
                        w.refill_certs();
                        refill = true;
                    }
                    ui.label("Certification");
                    egui::ScrollArea::vertical().id_salt("sc_certlist").max_height(260.0).show(ui, |ui| {
                        for (i, c) in w.certs.iter().enumerate() {
                            if ui.selectable_label(w.cert == Some(i), &c.description).clicked() {
                                w.cert = Some(i);
                                refill = true;
                            }
                        }
                    });
                    refill |= ui.checkbox(&mut w.sort_date2, "Sort by completion date").changed();
                }
            });
            ui.vertical(|ui| {
                let r = widgets::grid(ui, "sc_cert_grid", &w.grid, None);
                if let Some(i) = r.double_clicked {
                    dbl = Some(i);
                }
            });
        });
    });
    if refill {
        if let Err(e) = w.fill(s) {
            msgs.push(e.0);
        }
    }
    if setup {
        match s.require(EnumPermType::CertificationSetup) {
            Ok(()) => {
                let defs = w.data.defs.clone();
                w.setup = Some(CertSetupWin { defs, cat: None, list: vec![], grid: Grid::default(), sel: None, edit: None, ask_delete: false });
            }
            Err(e) => msgs.push(e.0),
        }
    }
    if let Some(i) = dbl {
        if !w.by_cert {
            if let Some(cert) = w.grid.rows.get(i).map(|r| r.key) {
                match s.cert_emp_open(cert, w.emp) {
                    Ok(e) => w.emp_edit = Some(e),
                    Err(e) => msgs.push(e.0),
                }
            }
        }
    }
    if !open {
        st.certs = None;
    }
    st.msgs.extend(msgs);
}

fn cert_setup_window(ctx: &egui::Context, w: &mut CertWin, s: &mut Session, msgs: &mut Vec<String>) {
    let Some(sw) = w.setup.as_mut() else { return };
    let mut refresh = false;
    if let Some(ed) = sw.edit.as_mut() {
        if sw.ask_delete {
            if let Some(a) = modal_ask(ctx, "sc_cert_del", "Are you sure you want to delete this certification?", "OK", "Cancel") {
                sw.ask_delete = false;
                if a {
                    match s.cert_delete(ed.cert.cert_num) {
                        Ok(()) => {
                            sw.edit = None;
                            refresh = true;
                        }
                        Err(e) => msgs.push(e.0),
                    }
                }
            }
        } else {
            let mut open = true;
            let mut done = false;
            egui::Window::new("Certification Edit").id(Id::unique("sc_cert_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sc_cert_edit_g").num_columns(2).show(ui, |ui| {
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut ed.description).desired_width(260.0));
                    ui.end_row();
                    ui.label("Wiki Page");
                    ui.add(TextEdit::singleline(&mut ed.wiki).desired_width(260.0));
                    ui.end_row();
                    ui.label("Category");
                    egui::ScrollArea::vertical().id_salt("sc_cert_edit_cats").max_height(120.0).show(ui, |ui| {
                        for (i, d) in ed.defs.iter().enumerate() {
                            if ui.selectable_label(ed.sel == i as i32, &d.item_name).clicked() {
                                ed.sel = i as i32;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut ed.hidden, "Is Hidden");
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        if ed.is_new {
                            done = true;
                        } else {
                            match s.cert_edit_delete_check(ed.cert.cert_num) {
                                Ok(()) => sw.ask_delete = true,
                                Err(e) => msgs.push(e.0),
                            }
                        }
                    }
                    if ui.button("Save").clicked() {
                        match s.cert_edit_save(ed) {
                            Ok(_) => {
                                done = true;
                                refresh = true;
                            }
                            Err(e) => msgs.push(e.0),
                        }
                    }
                });
            });
            if !open || done {
                sw.edit = None;
            }
        }
    }
    let mut open = true;
    let mut fill = false;
    let mut mv: Option<bool> = None;
    let mut add = false;
    let mut dbl = None;
    egui::Window::new("Certification Setup").id(Id::unique("sc_cert_setup")).collapsible(false).resizable(true).default_size([820.0, 480.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(180.0);
                ui.label("Categories");
                for (i, d) in sw.defs.iter().enumerate() {
                    if ui.selectable_label(sw.cat == Some(i), &d.item_name).clicked() {
                        sw.cat = Some(i);
                        fill = true;
                    }
                }
            });
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if ui.button("Up").clicked() {
                        mv = Some(true);
                    }
                    if ui.button("Down").clicked() {
                        mv = Some(false);
                    }
                    if ui.button("Add").clicked() {
                        add = true;
                    }
                });
                let r = widgets::grid(ui, "sc_cert_setup_g", &sw.grid, sw.sel);
                if let Some(i) = r.clicked {
                    sw.sel = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    dbl = Some(i);
                }
            });
        });
    });
    if let Some(up) = mv {
        match s.cert_setup_move(&sw.list, sw.sel, up) {
            Ok(Some(j)) => {
                sw.sel = Some(j);
                fill = true;
            }
            Ok(None) => {}
            Err(e) => msgs.push(e.0),
        }
    }
    if add {
        match sw.cat.and_then(|i| sw.defs.get(i)).map(|d| d.def_num) {
            None => msgs.push("Please select a category first.".into()),
            Some(cat) => match s.cert_edit_open(None, cat, sw.list.len() as i32) {
                Ok(e) => sw.edit = Some(e),
                Err(e) => msgs.push(e.0),
            },
        }
    }
    if let Some(i) = dbl {
        if let Some(c) = sw.list.get(i) {
            match s.cert_edit_open(Some(c.cert_num), 0, 0) {
                Ok(e) => sw.edit = Some(e),
                Err(e) => msgs.push(e.0),
            }
        }
    }
    if fill || refresh {
        if let Some(cat) = sw.cat.and_then(|i| sw.defs.get(i)).map(|d| d.def_num) {
            match s.cert_setup_fill(cat) {
                Ok((l, g)) => {
                    sw.list = l;
                    sw.grid = g;
                }
                Err(e) => msgs.push(e.0),
            }
        }
    }
    if !open {
        w.setup = None;
        // Certs need a refresh after setup; the cert list only a reorder.
        match s.cert_all() {
            Ok(c) => w.data.certs = c,
            Err(e) => msgs.push(e.0),
        }
        w.refill_certs();
        if let Err(e) = w.fill(s) {
            msgs.push(e.0);
        }
    }
}

// ------------------------------------------------------------------------------------------------ evaluations

fn evals_fill(s: &mut Session, w: &mut EvalsWin) -> cd_core::Result<()> {
    let start = date_or(&w.start).unwrap_or_default();
    let end = date_or(&w.end).unwrap_or_default();
    let f = EvalFilter {
        start,
        end,
        last: w.last.clone(),
        first: w.first.clone(),
        prov_num: w.prov.trim().parse().unwrap_or(0),
        course: if w.course == 0 { 0 } else { w.data.courses.get(w.course - 1).map_or(0, |c| c.school_course_num) },
        instructor: if w.instructor == 0 { 0 } else { w.data.instructors.get(w.instructor - 1).map_or(0, |p| p.prov_num) },
    };
    w.rows = s.evals_list(&f)?;
    Ok(())
}

fn course_combo(ui: &mut egui::Ui, id: &str, courses: &[SchoolCourse], idx: &mut usize) -> bool {
    let text = if *idx == 0 { "All".to_string() } else { courses.get(*idx - 1).map_or(String::new(), |c| c.course_id.clone()) };
    let mut changed = false;
    ComboBox::from_id_salt(id).selected_text(text).show_ui(ui, |ui| {
        if ui.selectable_label(*idx == 0, "All").clicked() {
            *idx = 0;
            changed = true;
        }
        for (i, c) in courses.iter().enumerate() {
            if ui.selectable_label(*idx == i + 1, &c.course_id).clicked() {
                *idx = i + 1;
                changed = true;
            }
        }
    });
    changed
}

fn evals_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.evals.as_mut() else { return };
    let mut msgs: Vec<String> = vec![];
    let mut refill = false;
    picker_windows(ctx, w, s, &mut msgs);
    crit_def_window(ctx, w, s, &mut msgs);
    refill |= def_edit_window(ctx, w, s, &mut msgs);
    refill |= defs_window(ctx, w, s, &mut msgs);
    refill |= edit_window(ctx, w, s, &mut msgs);
    let mut open = true;
    let mut dbl = None;
    let mut add = false;
    let mut setup = false;
    egui::Window::new("Evaluations").id(Id::unique("sc_evals")).collapsible(false).resizable(true).default_size([960.0, 560.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Course");
            refill |= course_combo(ui, "sc_ev_course", &w.data.courses, &mut w.course);
            ui.label("Instructor");
            let text = if w.instructor == 0 { "All".to_string() } else { w.data.instructors.get(w.instructor - 1).map_or(String::new(), |p| prov_long_desc(p, w.data.hide_schools)) };
            ComboBox::from_id_salt("sc_ev_ins").selected_text(text).show_ui(ui, |ui| {
                if ui.selectable_label(w.instructor == 0, "All").clicked() {
                    w.instructor = 0;
                }
                for (i, p) in w.data.instructors.iter().enumerate() {
                    if ui.selectable_label(w.instructor == i + 1, prov_long_desc(p, w.data.hide_schools)).clicked() {
                        w.instructor = i + 1;
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Date Start");
            ui.add(TextEdit::singleline(&mut w.start).desired_width(80.0));
            ui.label("Date End");
            ui.add(TextEdit::singleline(&mut w.end).desired_width(80.0));
            ui.label("Last Name");
            ui.add(TextEdit::singleline(&mut w.last).desired_width(90.0));
            ui.label("First Name");
            ui.add(TextEdit::singleline(&mut w.first).desired_width(90.0));
            ui.label("ProvNum");
            ui.add(TextEdit::singleline(&mut w.prov).desired_width(60.0));
            if ui.button("Refresh").clicked() {
                let bad = |t: &str| !t.trim().is_empty() && date_or(t).is_none();
                if bad(&w.start) || bad(&w.end) {
                    msgs.push("Please fix data entry errors first.".into());
                } else if w.start.trim().is_empty() || w.end.trim().is_empty() {
                    msgs.push("Please enter a date.".into());
                } else {
                    refill = true;
                }
            }
        });
        ui.horizontal(|ui| {
            if w.data.can_add() && ui.button("Add").clicked() {
                add = true;
            }
            if w.data.is_admin && ui.button("Evaluation Setup").clicked() {
                setup = true;
            }
            ui.add_enabled(false, Button::new("Report")).on_disabled_hover_text("Not built yet in this program.");
        });
        let g = evals_grid(&w.rows);
        let r = widgets::grid(ui, "sc_ev_grid", &g, w.sel);
        if let Some(i) = r.clicked {
            w.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
        }
    });
    if add {
        w.defs = defs_open(s, true, w.course, &mut msgs);
    }
    if setup {
        w.defs = defs_open(s, false, 0, &mut msgs);
    }
    if let Some(i) = dbl {
        if let Some(n) = w.rows.get(i).map(|r| r.evaluation_num) {
            match s.eval_edit_open(n, false) {
                Ok(e) => w.edit = Some(EditWin { e, crit: None, ask_delete: false, students: None }),
                Err(e) => msgs.push(e.0),
            }
        }
    }
    if refill {
        if let Err(e) = evals_fill(s, w) {
            msgs.push(e.0);
        }
    }
    if !open {
        st.evals = None;
    }
    st.msgs.extend(msgs);
}

fn defs_open(s: &mut Session, selection: bool, course: usize, msgs: &mut Vec<String>) -> Option<DefsWin> {
    let courses = s.school_courses().unwrap_or_default();
    let num = if course == 0 { 0 } else { courses.get(course - 1).map_or(0, |c| c.school_course_num) };
    match s.eval_defs_list(num) {
        Ok(rows) => Some(DefsWin { selection, course, rows, sel: None }),
        Err(e) => {
            msgs.push(e.0);
            None
        }
    }
}

fn defs_window(ctx: &egui::Context, w: &mut EvalsWin, s: &mut Session, msgs: &mut Vec<String>) -> bool {
    let Some(d) = w.defs.as_mut() else { return false };
    if w.def_edit.is_some() || w.edit.is_some() {
        return false;
    }
    let mut open = true;
    let mut refill = false;
    let mut dbl = None;
    let mut dup = false;
    let mut add = false;
    let mut changed = false;
    let title = if d.selection { "Select Evaluation" } else { "Evaluation Setup" };
    egui::Window::new(title).id(Id::unique("sc_ev_defs")).collapsible(false).resizable(true).default_size([420.0, 460.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Course");
            refill |= course_combo(ui, "sc_evd_course", &w.data.courses, &mut d.course);
            if !d.selection {
                if ui.button("Duplicate").clicked() {
                    dup = true;
                }
                if ui.button("Add").clicked() {
                    add = true;
                }
            }
        });
        let g = eval_defs_grid(&d.rows);
        let r = widgets::grid(ui, "sc_evd_grid", &g, d.sel);
        if let Some(i) = r.clicked {
            d.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            d.sel = Some(i);
            dbl = Some(i);
        }
    });
    let mut close = !open;
    if dup {
        match s.eval_def_duplicate(d.sel.and_then(|i| d.rows.get(i)).map(|r| r.evaluation_def_num)) {
            Ok(_) => refill = true,
            Err(e) => msgs.push(e.0),
        }
    }
    if add {
        match s.eval_def_add().and_then(|n| s.eval_def_open(n, true)) {
            Ok(de) => w.def_edit = Some(DefEditWin { d: de, sel: vec![], ask_delete: false, ask_title: false }),
            Err(e) => msgs.push(e.0),
        }
    }
    if let Some(i) = dbl {
        if let Some(n) = d.rows.get(i).map(|r| r.evaluation_def_num) {
            if d.selection {
                match s.eval_from_def(n).and_then(|e| s.eval_edit_open(e, true)) {
                    Ok(e) => {
                        w.edit = Some(EditWin { e, crit: None, ask_delete: false, students: None });
                        close = true;
                        changed = true;
                    }
                    Err(e) => msgs.push(e.0),
                }
            } else {
                match s.eval_def_open(n, false) {
                    Ok(de) => w.def_edit = Some(DefEditWin { d: de, sel: vec![], ask_delete: false, ask_title: false }),
                    Err(e) => msgs.push(e.0),
                }
            }
        }
    }
    if refill {
        let num = if d.course == 0 { 0 } else { w.data.courses.get(d.course - 1).map_or(0, |c| c.school_course_num) };
        match s.eval_defs_list(num) {
            Ok(r) => d.rows = r,
            Err(e) => msgs.push(e.0),
        }
    }
    if close {
        w.defs = None;
    }
    changed
}

fn edit_window(ctx: &egui::Context, w: &mut EvalsWin, s: &mut Session, msgs: &mut Vec<String>) -> bool {
    let Some(ew) = w.edit.as_mut() else { return false };
    if ew.ask_delete {
        if let Some(a) = modal_ask(ctx, "sc_ev_del", "This will delete the evaluation.  Continue?", "Yes", "No") {
            ew.ask_delete = false;
            if a {
                if let Err(e) = s.eval_delete(ew.e.eval.evaluation_num) {
                    msgs.push(e.0);
                }
                w.edit = None;
                return true;
            }
        }
        return false;
    }
    if let Some((list, sel)) = ew.students.as_mut() {
        let mut open = true;
        let mut pick = None;
        egui::Window::new("Student Picker").id(Id::unique("sc_ev_stu")).collapsible(false).default_size([420.0, 400.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("Students", &[("ProvNum", 60.0), ("Abbr", 80.0), ("Last Name", 110.0), ("First Name", 110.0)]);
            for p in list.iter() {
                g.add(cells([p.prov_num.to_string(), p.abbr.clone(), p.l_name.clone(), p.f_name.clone()]));
            }
            let r = widgets::grid_with_room(ui, "sc_ev_stu_g", &g, 40.0, f32::INFINITY, |i| *sel == Some(i));
            if let Some(i) = r.clicked {
                *sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                pick = Some(i);
            }
            if ui.button("OK").clicked() {
                pick = *sel;
            }
        });
        if let Some(i) = pick {
            let n = list.get(i).map(|p| p.prov_num);
            ew.students = None;
            if let Some(n) = n {
                if let Err(e) = s.eval_set_student(&mut ew.e, n) {
                    msgs.push(e.0);
                }
            }
        } else if !open {
            ew.students = None;
        }
        return false;
    }
    let mut open = true;
    let mut done = false;
    let mut del = false;
    let mut pick_student = false;
    egui::Window::new("Evaluation Edit").id(Id::unique("sc_ev_edit")).collapsible(false).resizable(true).default_size([900.0, 560.0]).open(&mut open).show(ctx, |ui| {
        let e = &mut ew.e;
        egui::Grid::new("sc_ev_edit_top").num_columns(4).show(ui, |ui| {
            ui.label("Date");
            ui.add(TextEdit::singleline(&mut e.date).desired_width(90.0));
            ui.label("Title");
            ui.add_enabled(false, TextEdit::singleline(&mut e.title.clone()));
            ui.end_row();
            ui.label("Instructor");
            ui.add_enabled(false, TextEdit::singleline(&mut e.instructor.clone()));
            ui.label("Student");
            ui.horizontal(|ui| {
                ui.add_enabled(false, TextEdit::singleline(&mut e.student_text.clone()));
                if ui.button("...").clicked() {
                    pick_student = true;
                }
            });
            ui.end_row();
            ui.label("Course");
            ui.add_enabled(false, TextEdit::singleline(&mut e.course.clone()));
            ui.label("Grading Scale");
            ui.add_enabled(false, TextEdit::singleline(&mut e.scale.description.clone()));
            ui.end_row();
        });
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(560.0);
                ui.set_height(300.0);
                // The criteria with the Number and Note cells typed in place.
                egui::ScrollArea::vertical().id_salt("sc_ev_crit").show(ui, |ui| {
                    egui::Grid::new("sc_ev_crit_g").striped(true).num_columns(5).show(ui, |ui| {
                        for h in ["Description", "Grading Scale", "Showing", "Number", "Note"] {
                            ui.strong(h);
                        }
                        ui.end_row();
                        for i in 0..e.criteria.len() {
                            let c = e.criteria[i].clone();
                            let label = if c.is_category_name { egui::RichText::new(&c.criterion_descript).strong() } else { egui::RichText::new(&c.criterion_descript) };
                            if ui.selectable_label(ew.crit == Some(i), label).clicked() {
                                ew.crit = Some(i);
                            }
                            if c.is_category_name {
                                ui.label("");
                                ui.label("");
                                ui.label("");
                                ui.label("");
                            } else {
                                ui.label(e.scales.iter().find(|x| x.grading_scale_num == c.grading_scale_num).map_or(String::new(), |x| x.description.clone()));
                                ui.label(&c.grade_showing);
                                let r = ui.add(TextEdit::singleline(&mut e.number_text[i]).desired_width(50.0));
                                if r.gained_focus() {
                                    ew.crit = Some(i);
                                }
                                if r.lost_focus() {
                                    let t = e.number_text[i].clone();
                                    e.set_number(i, &t);
                                    e.number_text[i] = f32_text(e.criteria[i].grade_number);
                                }
                                let mut note = c.notes.clone();
                                if ui.add(TextEdit::singleline(&mut note).desired_width(140.0)).changed() {
                                    e.criteria[i].notes = note;
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
            });
            ui.vertical(|ui| {
                ui.set_width(280.0);
                ui.set_height(300.0);
                if let Some(i) = ew.crit {
                    let g = e.grading_grid(i);
                    let r = widgets::grid(ui, "sc_ev_grades", &g, None);
                    if let Some(k) = r.clicked {
                        e.pick_item(i, k);
                        e.number_text[i] = f32_text(e.criteria[i].grade_number);
                    }
                }
            });
        });
        egui::Grid::new("sc_ev_edit_grades").num_columns(4).show(ui, |ui| {
            ui.label("Overall Grade Showing");
            ui.add_enabled(false, TextEdit::singleline(&mut e.grade_showing.clone()).desired_width(80.0));
            ui.label("Override");
            ui.add(TextEdit::singleline(&mut e.showing_override).desired_width(80.0));
            ui.end_row();
            ui.label("Overall Grade Number");
            ui.add_enabled(false, TextEdit::singleline(&mut e.grade_number.clone()).desired_width(80.0));
            ui.label("Override");
            ui.add(TextEdit::singleline(&mut e.number_override).desired_width(80.0));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("Delete").clicked() {
                del = true;
            }
            if ui.button("Save").clicked() {
                match s.eval_edit_save(e) {
                    Ok(()) => done = true,
                    Err(er) => msgs.push(er.0),
                }
            }
        });
    });
    if pick_student {
        match s.eval_students() {
            Ok(l) => ew.students = Some((l, None)),
            Err(e) => msgs.push(e.0),
        }
    }
    if del {
        if ew.e.is_new {
            if let Err(e) = s.eval_delete(ew.e.eval.evaluation_num) {
                msgs.push(e.0);
            }
            w.edit = None;
            return true;
        }
        ew.ask_delete = true;
    }
    if done || !open {
        w.edit = None;
        return true;
    }
    false
}

fn def_edit_window(ctx: &egui::Context, w: &mut EvalsWin, s: &mut Session, msgs: &mut Vec<String>) -> bool {
    let Some(dw) = w.def_edit.as_mut() else { return false };
    if w.crit.is_some() || w.scale_pick.is_some() || w.course_pick.is_some() {
        return false;
    }
    if dw.ask_delete {
        if let Some(a) = modal_ask(ctx, "sc_evd_del", "This will delete the evaluation def.  Continue?", "Yes", "No") {
            dw.ask_delete = false;
            if a {
                if let Err(e) = s.eval_def_delete(dw.d.def.evaluation_def_num) {
                    msgs.push(e.0);
                }
                w.def_edit = None;
                refill_defs(w, s, msgs);
                return false;
            }
        }
        return false;
    }
    if dw.ask_title {
        if let Some(a) = modal_ask(ctx, "sc_evd_title", "Changing the EvaluationDef titles during a term could interfere with grading reports.  Continue?", "Yes", "No") {
            dw.ask_title = false;
            if a {
                match s.eval_def_save(&dw.d, Some(true)) {
                    Ok(_) => {
                        w.def_edit = None;
                        refill_defs(w, s, msgs);
                    }
                    Err(e) => msgs.push(e.0),
                }
            }
        }
        return false;
    }
    let mut open = true;
    let mut saved = false;
    let mut del = false;
    let mut add = false;
    let mut dbl = None;
    let mut mv = None;
    egui::Window::new("Evaluation Def Edit").id(Id::unique("sc_evd_edit")).collapsible(false).resizable(true).default_size([560.0, 520.0]).open(&mut open).show(ctx, |ui| {
        let d = &mut dw.d;
        egui::Grid::new("sc_evd_top").num_columns(2).show(ui, |ui| {
            ui.label("Title");
            ui.add(TextEdit::singleline(&mut d.title).desired_width(260.0));
            ui.end_row();
            ui.label("Course");
            ui.horizontal(|ui| {
                ui.add_enabled(false, TextEdit::singleline(&mut d.course.clone()));
                if ui.button("...").clicked() {
                    w.course_pick = Some((s.school_courses().unwrap_or_default(), None));
                }
            });
            ui.end_row();
            ui.label("Grading Scale");
            ui.horizontal(|ui| {
                ui.add_enabled(false, TextEdit::singleline(&mut d.scale_name.clone()));
                if ui.button("...").clicked() {
                    w.scale_pick = Some((ScaleFor::Def, s.grading_scales().unwrap_or_default(), None));
                }
            });
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("Up").clicked() {
                mv = Some(true);
            }
            if ui.button("Down").clicked() {
                mv = Some(false);
            }
            if ui.button("Add Criterion").clicked() {
                add = true;
            }
        });
        let (g, total) = d.grid();
        ui.allocate_ui(egui::vec2(ui.available_width(), 300.0), |ui| {
            let ctrl = ui.input(|i| i.modifiers.command);
            let r = widgets::grid_with(ui, "sc_evd_grid", &g, |i| dw.sel.contains(&i));
            if let Some(i) = r.clicked {
                multi_click(&mut dw.sel, i, ctrl);
            }
            if let Some(i) = r.double_clicked {
                dbl = Some(i);
            }
        });
        if d.shows_total() {
            ui.horizontal(|ui| {
                ui.label("Total Points");
                ui.add_enabled(false, TextEdit::singleline(&mut total.clone()).desired_width(60.0));
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Delete").clicked() {
                del = true;
            }
            if ui.button("Save").clicked() {
                saved = true;
            }
        });
    });
    if let Some(up) = mv {
        match dw.d.move_rows(&dw.sel, up) {
            Ok(v) => dw.sel = v,
            Err(e) => msgs.push(e.0),
        }
    }
    if add {
        match s.crit_def_open(&dw.d, None) {
            Ok(c) => w.crit = Some((c, false)),
            Err(e) => msgs.push(e.0),
        }
        return false;
    }
    if let Some(i) = dbl {
        if let Some(n) = dw.d.criteria.get(i).map(|c| c.evaluation_criterion_def_num) {
            dw.sel = vec![i];
            match s.crit_def_open(&dw.d, Some(n)) {
                Ok(c) => w.crit = Some((c, false)),
                Err(e) => msgs.push(e.0),
            }
        }
        return false;
    }
    if del {
        if dw.d.is_new {
            let _ = s.eval_def_delete(dw.d.def.evaluation_def_num);
            w.def_edit = None;
            refill_defs(w, s, msgs);
        } else {
            dw.ask_delete = true;
        }
        return false;
    }
    if saved {
        match s.eval_def_save(&dw.d, None) {
            Ok(_) => {
                w.def_edit = None;
                refill_defs(w, s, msgs);
            }
            Err(e) if e.0.starts_with("Changing the EvaluationDef titles") => dw.ask_title = true,
            Err(e) => msgs.push(e.0),
        }
        return false;
    }
    if !open {
        // Cancel: a new def is deleted again.
        if dw.d.is_new {
            let _ = s.eval_def_delete(dw.d.def.evaluation_def_num);
        }
        w.def_edit = None;
    }
    false
}

fn refill_defs(w: &mut EvalsWin, s: &mut Session, msgs: &mut Vec<String>) {
    if let Some(d) = w.defs.as_mut() {
        let num = if d.course == 0 { 0 } else { w.data.courses.get(d.course - 1).map_or(0, |c| c.school_course_num) };
        match s.eval_defs_list(num) {
            Ok(r) => d.rows = r,
            Err(e) => msgs.push(e.0),
        }
    }
}

fn crit_def_window(ctx: &egui::Context, w: &mut EvalsWin, s: &mut Session, msgs: &mut Vec<String>) {
    let Some((c, ask)) = w.crit.as_mut() else { return };
    if w.scale_pick.is_some() {
        return;
    }
    let mut finished: Option<(Option<i64>, Option<i64>)> = None;
    if *ask {
        if let Some(a) = modal_ask(ctx, "sc_crit_del", "This will delete the criterion def.  Continue?", "Yes", "No") {
            *ask = false;
            let num = c.crit.evaluation_criterion_def_num;
            if a {
                if let Err(e) = s.crit_def_delete(num) {
                    msgs.push(e.0);
                }
            }
            // DialogResult OK either way: the list is refreshed.
            finished = Some((Some(num), None));
        }
    } else {
        let mut open = true;
        egui::Window::new("Evaluation Criterion Def Edit").id(Id::unique("sc_crit_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("sc_crit_g").num_columns(2).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut c.descript).desired_width(260.0));
                ui.end_row();
                ui.label("Grading Scale");
                ui.horizontal(|ui| {
                    ui.add_enabled(false, TextEdit::singleline(&mut c.scale.description.clone()));
                    if ui.button("...").clicked() {
                        w.scale_pick = Some((ScaleFor::Crit, s.grading_scales().unwrap_or_default(), None));
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut c.is_category, "Is Category Name");
                ui.end_row();
                if c.shows_points() {
                    ui.label("Points");
                    ui.add(TextEdit::singleline(&mut c.points).desired_width(60.0));
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Delete").clicked() {
                    if c.is_new {
                        finished = Some((None, None));
                    } else {
                        *ask = true;
                    }
                }
                if ui.button("Save").clicked() {
                    match s.crit_def_save(c) {
                        Ok(n) => finished = Some((None, if c.is_new { Some(n) } else { Some(0) })),
                        Err(e) => msgs.push(e.0),
                    }
                }
            });
        });
        if !open && finished.is_none() {
            w.crit = None;
            return;
        }
    }
    if let Some((removed, added)) = finished {
        let is_new = w.crit.as_ref().is_some_and(|(c, _)| c.is_new);
        w.crit = None;
        if let Some(dw) = w.def_edit.as_mut() {
            if removed.is_none() && added.is_none() && is_new {
                return;
            }
            let added = added.filter(|n| *n != 0);
            if let Err(e) = s.eval_def_refresh(&mut dw.d, removed, added) {
                msgs.push(e.0);
            }
        }
    }
}

fn picker_windows(ctx: &egui::Context, w: &mut EvalsWin, s: &mut Session, msgs: &mut Vec<String>) {
    if let Some((target, list, sel)) = w.scale_pick.as_mut() {
        let mut open = true;
        let mut pick = None;
        egui::Window::new("Grading Scales").id(Id::unique("sc_scales")).collapsible(false).default_size([320.0, 360.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("", &[("Description", 200.0)]);
            for x in list.iter() {
                g.add(cells([x.description.clone()]));
            }
            let r = widgets::grid_with_room(ui, "sc_scales_g", &g, 40.0, f32::INFINITY, |i| *sel == Some(i));
            if let Some(i) = r.clicked {
                *sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                pick = Some(i);
            }
            if ui.button("OK").clicked() {
                pick = *sel;
            }
        });
        if let Some(i) = pick {
            if let Some(num) = list.get(i).map(|x| x.grading_scale_num) {
                let r = match target {
                    ScaleFor::Def => w.def_edit.as_mut().map(|d| s.eval_def_set_scale(&mut d.d, num)),
                    ScaleFor::Crit => w.crit.as_mut().map(|(c, _)| s.crit_def_set_scale(c, num)),
                };
                if let Some(Err(e)) = r {
                    msgs.push(e.0);
                }
            }
            w.scale_pick = None;
        } else if !open {
            w.scale_pick = None;
        }
    }
    if let Some((list, sel)) = w.course_pick.as_mut() {
        let mut open = true;
        let mut pick = None;
        egui::Window::new("School Courses").id(Id::unique("sc_courses")).collapsible(false).default_size([360.0, 360.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("", &[("Course ID", 100.0), ("Description", 200.0)]);
            for x in list.iter() {
                g.add(cells([x.course_id.clone(), x.descript.clone()]));
            }
            let r = widgets::grid_with_room(ui, "sc_courses_g", &g, 40.0, f32::INFINITY, |i| *sel == Some(i));
            if let Some(i) = r.clicked {
                *sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                pick = Some(i);
            }
            if ui.button("OK").clicked() {
                pick = *sel;
            }
        });
        if let Some(i) = pick {
            if let (Some(c), Some(d)) = (list.get(i).cloned(), w.def_edit.as_mut()) {
                d.d.def.school_course_num = c.school_course_num;
                d.d.course = c.course_id.clone();
            }
            w.course_pick = None;
        } else if !open {
            w.course_pick = None;
        }
    }
}

// ------------------------------------------------------------------------------------------------ setup wizard

fn wizard_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.wizard.as_mut() else { return };
    let mut open = true;
    let mut run: Option<Vec<usize>> = None;
    let mut desc = None;
    egui::Window::new("Setup Wizard").id(Id::unique("sc_wiz")).collapsible(false).resizable(true).default_size([460.0, 520.0]).open(&mut open).show(ctx, |ui| {
        let g = w.wiz.grid();
        ui.allocate_ui(egui::vec2(ui.available_width(), 400.0), |ui| {
            let ctrl = ui.input(|i| i.modifiers.command);
            let r = widgets::grid_with(ui, "sc_wiz_g", &g, |i| w.sel.contains(&i));
            if let Some(i) = r.clicked {
                let key = g.rows[i].key;
                if key < 0 {
                    // A category row selects its items.
                    let items = w.wiz.category_items(key);
                    for (ri, row) in g.rows.iter().enumerate() {
                        if row.key >= 0 && items.contains(&(row.key as usize)) && !w.sel.contains(&ri) {
                            w.sel.push(ri);
                        }
                    }
                } else {
                    multi_click(&mut w.sel, i, ctrl);
                    desc = Some(w.wiz.items[key as usize].descript.clone());
                }
            }
            if let Some(i) = r.double_clicked {
                let key = g.rows[i].key;
                run = Some(if key < 0 { w.wiz.category_items(key) } else { vec![key as usize] });
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Setup All").clicked() {
                run = Some((0..w.wiz.items.len()).collect());
            }
            if ui.button("Setup Selected").clicked() {
                run = Some(w.sel.iter().filter_map(|i| g.rows.get(*i)).filter(|r| r.key >= 0).map(|r| r.key as usize).collect());
            }
        });
        if let Some(d) = &desc {
            ui.label(d.replace("\r\n", "\n"));
        }
    });
    if let Some(items) = run {
        let names: Vec<&'static str> = items.iter().filter_map(|i| w.wiz.items.get(*i)).map(|i| i.name).collect();
        let (removed, msg) = s.setup_wizard_unauthorized(&names);
        if let Some(m) = msg {
            st.msgs.push_back(m);
        }
        st.wiz_open.extend(names.into_iter().filter(|n| !removed.contains(n)));
        if let Ok(wz) = s.setup_wizard() {
            w.wiz = wz;
        }
    }
    if !open {
        st.wizard = None;
    }
}

// ------------------------------------------------------------------------------------------------ patient DBM

fn pat_dbm_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.pat_dbm.as_mut() else { return };
    if let Some((old, mode, queue, log)) = w.run.as_mut() {
        if let Some(i) = queue.pop_front() {
            let rows: Vec<&'static DbmMethod> = if *old { w.lists.old_rows(w.show_hidden) } else { w.lists.checks.clone() };
            if let Some(m) = rows.get(i) {
                let r = match s.dbm_run_pat(m.name, w.verbose, *mode, w.pat_num) {
                    Ok(r) => r,
                    Err(e) => format!("ERROR: {}", e.0),
                };
                log.push_str(&r);
                let status = if r.is_empty() { "Done.  No maintenance needed." } else { "" };
                let res = if *old { &mut w.res_old } else { &mut w.res_checks };
                if let Some(c) = res.get_mut(i) {
                    *c = format!("{r}{status}");
                }
            }
            ctx.request_repaint();
        } else {
            let log = log.clone();
            w.run = None;
            if let Err(e) = s.dbm_pat_save_log(&log) {
                st.msgs.push_back(e.0);
            }
        }
    }
    if let Some(b) = w.breakdown.clone() {
        let mut open = true;
        egui::Window::new("Break Down").id(Id::unique("sc_pdbm_bd")).collapsible(false).default_size([600.0, 400.0]).open(&mut open).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(TextEdit::multiline(&mut b.replace("\r\n", "\n")).desired_width(f32::INFINITY));
            });
        });
        if !open {
            w.breakdown = None;
        }
    }
    let running = w.run.is_some();
    let mut open = true;
    let mut act: Option<(bool, DbmMode)> = None;
    let mut dbl: Option<(bool, usize)> = None;
    let mut pick = false;
    egui::Window::new("Database Maintenance Pat").id(Id::unique("sc_pdbm")).collapsible(false).resizable(true).default_size([860.0, 560.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Patient");
            ui.add_enabled(false, TextEdit::singleline(&mut w.patient.clone()).desired_width(220.0));
            if ui.add_enabled(!running, Button::new("Select Patient")).clicked() {
                pick = true;
            }
        });
        ui.horizontal(|ui| {
            for (i, t) in ["Checks", "Hidden", "Old"].iter().enumerate() {
                if ui.add_enabled(!running, Button::selectable(w.tab == i, *t)).clicked() {
                    w.tab = i;
                }
            }
        });
        ui.checkbox(&mut w.verbose, "Show me everything in the log  (only for advanced users)");
        let ctrl = ui.input(|i| i.modifiers.command);
        match w.tab {
            0 => {
                let mut g = Grid::new("", &[("Name", 300.0), ("Break\r\nDown", 40.0), ("Results", 300.0)]);
                for (i, m) in w.lists.checks.iter().enumerate() {
                    g.add(cells([m.name.to_string(), bd(m, w.res_checks.get(i)), w.res_checks.get(i).cloned().unwrap_or_default()]));
                }
                ui.allocate_ui(egui::vec2(ui.available_width(), ui.available_height() - 40.0), |ui| {
                    let r = widgets::grid_with(ui, "sc_pdbm_g", &g, |i| w.sel_checks.contains(&i));
                    if let Some(i) = r.clicked {
                        multi_click(&mut w.sel_checks, i, ctrl);
                    }
                    if let Some(i) = r.double_clicked {
                        dbl = Some((false, i));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!running, Button::new("None")).clicked() {
                        w.sel_checks.clear();
                    }
                    if ui.add_enabled(!running, Button::new("Check")).clicked() {
                        act = Some((false, DbmMode::Check));
                    }
                    if ui.add_enabled(!running, Button::new("Fix")).clicked() {
                        act = Some((false, DbmMode::Fix));
                    }
                });
            }
            1 => {
                let mut g = Grid::new("", &[("Name", 340.0)]);
                for m in &w.lists.hidden {
                    g.add(cells([m.name]));
                }
                widgets::grid(ui, "sc_pdbm_h", &g, None);
            }
            _ => {
                if ui.checkbox(&mut w.show_hidden, "Show Hidden").changed() {
                    w.res_old = vec![String::new(); w.lists.old_rows(w.show_hidden).len()];
                    w.sel_old.clear();
                }
                let rows = w.lists.old_rows(w.show_hidden);
                let mut g = Grid::new("", &[("Name", 300.0), ("Hidden", 45.0), ("Break\r\nDown", 40.0), ("Results", 300.0)]);
                for (i, m) in rows.iter().enumerate() {
                    let hidden = if w.lists.is_hidden(m.name) { "X" } else { "" };
                    g.add(cells([m.name.to_string(), hidden.to_string(), bd(m, w.res_old.get(i)), w.res_old.get(i).cloned().unwrap_or_default()]));
                }
                ui.allocate_ui(egui::vec2(ui.available_width(), ui.available_height() - 40.0), |ui| {
                    let r = widgets::grid_with(ui, "sc_pdbm_o", &g, |i| w.sel_old.contains(&i));
                    if let Some(i) = r.clicked {
                        multi_click(&mut w.sel_old, i, ctrl);
                    }
                    if let Some(i) = r.double_clicked {
                        dbl = Some((true, i));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!running, Button::new("None")).clicked() {
                        w.sel_old.clear();
                    }
                    if ui.add_enabled(!running, Button::new("Check")).clicked() {
                        act = Some((true, DbmMode::Check));
                    }
                    if ui.add_enabled(!running, Button::new("Fix")).clicked() {
                        act = Some((true, DbmMode::Fix));
                    }
                });
            }
        }
    });
    if pick {
        st.pick_pat = true;
    }
    if let Some((old, mode)) = act {
        if w.pat_num < 1 {
            st.msgs.push_back("Select a patient first.".into());
        } else {
            let n = if old { w.lists.old_rows(w.show_hidden).len() } else { w.lists.checks.len() };
            let sel = if old { &mut w.sel_old } else { &mut w.sel_checks };
            if sel.is_empty() {
                *sel = (0..n).collect();
            }
            let res = if old { &mut w.res_old } else { &mut w.res_checks };
            *res = vec![String::new(); n];
            for i in sel.iter() {
                if let Some(c) = res.get_mut(*i) {
                    *c = "Running...".into();
                }
            }
            w.run = Some((old, mode, sel.iter().copied().collect(), String::new()));
        }
    }
    if let Some((old, i)) = dbl {
        let rows: Vec<&'static DbmMethod> = if old { w.lists.old_rows(w.show_hidden) } else { w.lists.checks.clone() };
        if let Some(m) = rows.get(i) {
            if m.break_down {
                if w.pat_num < 1 {
                    st.msgs.push_back("Select a patient first.".into());
                } else {
                    let r = s.dbm_run_pat(m.name, w.verbose, DbmMode::Breakdown, w.pat_num).unwrap_or_else(|e| e.0);
                    let r = if r.is_empty() { "Done.  No maintenance needed.".to_string() } else { r };
                    if !old {
                        let _ = s.dbm_pat_save_log(&format!("{}:\r\n{r}", m.name));
                    }
                    w.breakdown = Some(r);
                }
            }
        }
    }
    if !open {
        st.pat_dbm = None;
    }
}

/// The Break Down column: X for a method with a break down, cleared once a run finds nothing.
fn bd(m: &DbmMethod, res: Option<&String>) -> String {
    if !m.break_down || res.is_some_and(|r| r == "Done.  No maintenance needed.") {
        String::new()
    } else {
        "X".into()
    }
}
