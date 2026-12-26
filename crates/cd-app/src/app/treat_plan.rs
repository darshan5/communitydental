//! The Treatment Plan module: the patient's plans, the selected plan's procedures with estimates, the Show options,
//! Set Priority and the plan's note. Laid out as 24.3's module: plans top left, options beside them, the procedure grid
//! below with priorities on its right, the note under it.
use super::shell::Main;
use super::widgets::{grid, grid_with};
use super::Outcome;
use cd_core::treat_plan::{note_read_only, plans_grid, rows_grid, TpModule, TpRow, TpShow};
use cd_core::Session;
use cd_model::*;
use chrono::NaiveDate;
use eframe::egui::{self, vec2, RichText};
use std::collections::{BTreeSet, HashMap};

#[path = "treat_plan_more.rs"]
mod more;
#[cfg(test)]
#[path = "treat_plan_more_test.rs"]
mod more_test;

pub(super) struct TreatPlanView {
    pub pat_num: i64,
    pub module: TpModule,
    pub selected_plan: usize,
    pub rows: Vec<TpRow>,
    pub selected_rows: BTreeSet<usize>,
    pub show: TpShow,
    pub show_fees: bool,
    pub show_ins: bool,
    /// "Estimates as of": the date frequency limits are checked on.
    pub date_tp: NaiveDate,
    pub date_text: String,
    pub note: String,
    pub note_changed: bool,
    pub party_names: HashMap<i64, String>,
    /// "Save Treatment Plan as": the heading being typed.
    pub save_as: Option<String>,
    /// The plan edit window, when open.
    pub edit: Option<Box<EditWindow>>,
    /// The preauthorizations grid: claim number, date sent, carrier, status.
    pub preauths: Vec<(i64, String, String, String)>,
    /// PreAuth with more than one plan: the choices (FormInsPlanSelectFam), the procedures, the picked row and relationship.
    pub preauth_pick: Option<PreauthPick>,
    /// FillSummary: the family and individual insurance benefits (rows of name, primary, secondary), or None when the
    /// patient has a discount plan (24.3 shows the discount plan box instead).
    pub benefits: Option<(Vec<[String; 3]>, Vec<[String; 3]>)>,
    /// Sign TP's window, when open.
    pub sign: Option<Box<super::tp_sign::TpSignWindow>>,
    /// The Discount window, when open.
    pub discount: Option<Box<more::DiscountWin>>,
    /// The saved plan edit window, when open.
    pub saved_edit: Option<Box<more::SavedEditWin>>,
    /// Update Fees' question is open.
    pub ask_update: bool,
    /// The saved plan edit window's Pick wants the patient picker.
    pub pick_party: bool,
    /// Plan Appt inserted this planned appointment: Edit Appointment opens on it.
    pub plan_appt_open: Option<(i64, Vec<i64>)>,
}

pub(super) struct PreauthPick {
    pub choices: Vec<(cd_model::InsSub, String, String, String, String)>,
    pub procs: Vec<i64>,
    pub row: Option<usize>,
    pub relat: Option<i64>,
}

/// The plan edit window (FormTreatPlanCurEdit) and what is typed in it.
pub(super) struct EditWindow {
    pub data: cd_core::treat_plan::TpEdit,
    pub heading: String,
    pub note: String,
    pub tp_type: TreatPlanType,
    pub on_selected: BTreeSet<usize>,
    pub avail_selected: BTreeSet<usize>,
}

enum EditClosed {
    Saved(i64),
    Deleted,
}

/// Relat in 24.3's order.
const RELATS: [&str; 9] = ["Self", "Spouse", "Child", "Employee", "HandicapDep", "SignifOther", "InjuredPlaintiff", "LifePartner", "Dependent"];

/// Hover text for what this program doesn't do yet.
const NOT_BUILT: &str = "Not built yet in this program.";

impl TreatPlanView {
    pub fn open(s: &mut Session, pat_num: i64) -> cd_core::Result<TreatPlanView> {
        let module = s.tp_module(pat_num)?;
        let today = s.today();
        let mut party_names = HashMap::new();
        for p in module.plans.iter().filter(|p| p.respons_party != 0) {
            if let Some(pat) = s.db.select_one::<Patient>(p.respons_party)? {
                party_names.insert(p.respons_party, cd_core::format::patient_lf(&pat));
            }
        }
        let has_ins = !module.ins.pat_plans.is_empty();
        let mut v = TreatPlanView {
            pat_num,
            module,
            selected_plan: 0,
            rows: vec![],
            selected_rows: BTreeSet::new(),
            show: TpShow::default(),
            show_fees: true,
            show_ins: has_ins,
            date_tp: today,
            date_text: cd_core::format::short_date(today),
            note: String::new(),
            note_changed: false,
            party_names,
            save_as: None,
            edit: None,
            preauths: vec![],
            preauth_pick: None,
            benefits: None,
            sign: None,
            discount: None,
            saved_edit: None,
            ask_update: false,
            pick_party: false,
            plan_appt_open: None,
        };
        v.preauths = s.preauth_list(pat_num)?;
        let discount = !s.db.select::<cd_model::DiscountPlanSub>("WHERE PatNum = ?", (pat_num,))?.is_empty();
        if !discount {
            v.benefits = Some((s.tp_benefits_table(pat_num, true)?, s.tp_benefits_table(pat_num, false)?));
        }
        v.fill(s)?;
        Ok(v)
    }

    fn plan(&self) -> Option<&TreatPlan> {
        self.module.plans.get(self.selected_plan)
    }

    /// The selected plan as the module prints it, and the print choices.
    fn print_parts(&self, s: &mut Session) -> Result<(cd_core::treat_plan_print::TpSheetPlan, cd_core::treat_plan_print::TpPrintOpts), String> {
        use cd_core::treat_plan_print::{TpPrintOpts, TpSheetPlan};
        let Some(plan) = self.plan().cloned() else { return Err("Select a Treatment Plan to print.".into()) };
        let lines = s.tp_print_lines(&self.module, &plan, &self.rows).map_err(|e| e.0)?;
        let show_completed = s.db.pref("TreatPlanShowCompleted").map_err(|e| e.to_string())?.as_deref() != Some("0");
        let opts = TpPrintOpts {
            show_discount: self.show.discount,
            show_max_ded: self.show.max_deductions,
            show_subtotals: self.show.subtotals,
            show_totals: self.show.totals,
            show_completed,
            show_fees: self.show_fees,
            show_ins: self.show_ins,
        };
        Ok((TpSheetPlan { plan, lines }, opts))
    }

    /// ToolBarMainSign_Click: the signing window for the selected saved plan.
    fn start_sign(&mut self, s: &mut Session) -> Result<(), String> {
        let (tp, opts) = self.print_parts(s)?;
        self.sign = Some(Box::new(super::tp_sign::TpSignWindow::open(s, &tp, opts).map_err(|e| e.0)?));
        Ok(())
    }

    /// FillMain: the selected plan's rows and note.
    pub fn fill(&mut self, s: &mut Session) -> cd_core::Result<()> {
        self.rows.clear();
        self.selected_rows.clear();
        let Some(plan) = self.plan().cloned() else {
            self.note.clear();
            return Ok(());
        };
        self.rows = if plan.tp_status == TreatPlanStatus::Saved {
            s.saved_plan_rows(&self.module, &plan, self.show)
        } else {
            s.current_plan_rows(&self.module, &plan, self.date_tp, self.show)?
        };
        // As 24.3 does, the Discount box clears itself when the plan has no discount.
        if self.show.discount && self.rows.iter().map(|r| r.discount).sum::<f64>().abs() < 0.000_001 {
            self.show.discount = false;
        }
        self.note = plan.note.clone();
        self.note_changed = false;
        Ok(())
    }

    /// Reloads everything (ModuleSelected), keeping the selected plan.
    fn reload(&mut self, s: &mut Session) -> cd_core::Result<()> {
        let keep = self.plan().map(|p| p.treat_plan_num);
        self.module = s.tp_module(self.pat_num)?;
        self.selected_plan = keep.and_then(|n| self.module.plans.iter().position(|p| p.treat_plan_num == n)).unwrap_or(0);
        self.fill(s)
    }

    /// Saves the note when it changed (on leaving the box, changing plans or leaving the module).
    pub fn save_note(&mut self, s: &mut Session) -> cd_core::Result<()> {
        if !self.note_changed {
            return Ok(());
        }
        self.note_changed = false;
        let Some(plan) = self.plan().cloned() else { return Ok(()) };
        if note_read_only(&plan) {
            return Ok(());
        }
        let saved = s.save_tp_note(&plan, &self.note)?;
        self.module.plans[self.selected_plan] = saved;
        Ok(())
    }

    /// Save TP: asks for the heading when the practice wants it (TreatPlanPromptSave), else saves at once.
    fn start_save(&mut self, s: &mut Session) -> cd_core::Result<()> {
        let Some(plan) = self.plan().cloned() else { return Ok(()) };
        if !matches!(plan.tp_status, TreatPlanStatus::Active | TreatPlanStatus::Inactive) {
            return Err(cd_core::Error("An Active or Inactive TP must be selected before saving a TP.  You can highlight some procedures in the TP to save a TP with only those procedures in it.".into()));
        }
        if s.db.pref("TreatPlanPromptSave")?.as_deref() == Some("1") {
            self.save_as = Some(cd_core::treat_plan::unique_saved_heading(&self.module.plans, &plan.heading));
            return Ok(());
        }
        self.finish_save(s, &plan.heading)
    }

    /// Saves the selected procedure rows (all of them when none is selected) as a dated plan and shows it.
    fn finish_save(&mut self, s: &mut Session, heading: &str) -> cd_core::Result<()> {
        let Some(plan) = self.plan().cloned() else { return Ok(()) };
        let rows: Vec<&TpRow> = if self.selected_rows.is_empty() { self.rows.iter().collect() } else { self.selected_rows.iter().filter_map(|i| self.rows.get(*i)).collect() };
        let num = s.save_tp(&self.module, &plan, &rows, heading)?;
        self.module = s.tp_module(self.pat_num)?;
        self.selected_plan = self.module.plans.iter().position(|p| p.treat_plan_num == num).unwrap_or(0);
        self.fill(s)
    }

    /// The module's Print (ToolBarMainPrint_Click with "Treatment Plans use sheets"): the plan's sheet printed on the
    /// treatment plan printer, then kept as a PDF in the patient's images (SaveTPAsDocument). Preview opens the PDF
    /// instead and keeps nothing.
    fn print(&mut self, s: &mut Session, preview: bool) -> Result<(), String> {
        use cd_core::sheets_print::{self, Mode};
        let Some(plan) = self.plan().cloned() else { return Err("Select a Treatment Plan to print.".into()) };
        // A signed plan kept as a PDF opens that PDF (Documents.OpenDoc).
        if !preview && plan.tp_status == TreatPlanStatus::Saved && !plan.signature.is_empty() && s.db.pref("TreatPlanSaveSignedToPdf").map_err(|e| e.to_string())?.as_deref() == Some("1") && plan.doc_num != 0 {
            if let Some((name, bytes)) = s.tp_signed_pdf(&plan).map_err(|e| e.0)? {
                let path = std::env::temp_dir().join(format!("{}_{}", chrono::Local::now().format("%Y%m%d%H%M%S%3f"), name));
                std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                return super::printing::open_file(&path.to_string_lossy());
            }
        }
        let (tp, opts) = self.print_parts(s)?;
        let f = s.tp_sheet(&tp).map_err(|e| e.0)?;
        let pdf = s.tp_pdf(&self.module, &tp, &f, opts).map_err(|e| e.0)?;
        if preview {
            let path = std::env::temp_dir().join(format!("tp_{}_{}.pdf", tp.plan.pat_num, chrono::Local::now().format("%Y%m%d%H%M%S%3f")));
            std::fs::write(&path, &pdf).map_err(|e| e.to_string())?;
            return super::printing::open_file(&path.to_string_lossy());
        }
        super::printing::check()?;
        let doc = s.tp_layout(&self.module, &tp, &f, opts, Mode::Print).map_err(|e| e.0)?;
        let target = s.print_target(sheets_print::print_situation(f.sheet.sheet_type, false), &super::printing::installed()).map_err(|e| e.0)?;
        let paper = super::printing::Paper { size: sheets_print::paper_size(&f.sheet), landscape: f.sheet.is_landscape };
        let title = Session::sheet_print_text(&f.sheet);
        let text = title.clone();
        let pat = f.sheet.pat_num;
        let mut log = || s.print_log(pat, &text).map_err(|e| e.0);
        super::printing::print(&doc, &title, 1, &target, paper, &mut log)?;
        s.tp_save_document(tp.plan.pat_num, &pdf).map_err(|e| e.0)?;
        Ok(())
    }

    fn open_edit(&mut self, s: &mut Session, plan: TreatPlan) -> cd_core::Result<()> {
        let data = s.tp_edit(plan)?;
        self.edit = Some(Box::new(EditWindow { heading: data.plan.heading.clone(), note: data.plan.note.clone(), tp_type: data.plan.tp_type, data, on_selected: BTreeSet::new(), avail_selected: BTreeSet::new() }));
        Ok(())
    }

    /// Draws the plan edit window; returns what closed it.
    fn show_edit(&mut self, ui: &mut egui::Ui, s: &mut Session, info: &mut Option<String>) -> cd_core::Result<Option<EditClosed>> {
        let Some(mut w) = self.edit.take() else { return Ok(None) };
        let codes = self.module.ins.codes.clone();
        let mut closed: Option<EditClosed> = None;
        let mut cancel = false;
        let mut err: Option<cd_core::Error> = None;
        let unassigned = w.data.is_unassigned();
        egui::Modal::new(egui::Id::unique("tp_edit")).show(ui.ctx(), |ui| {
            ui.set_width(930.0);
            ui.heading(w.data.title());
            ui.add_space(4.0);
            if !unassigned {
                egui::Grid::new("tp_edit_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Heading");
                    ui.add(egui::TextEdit::singleline(&mut w.heading).desired_width(360.0));
                    ui.end_row();
                    ui.label("Plan Type");
                    egui::ComboBox::from_id_salt("tp_edit_type")
                        .selected_text(if w.tp_type == TreatPlanType::Discount { "Discount" } else { "Insurance" })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut w.tp_type, TreatPlanType::Insurance, "Insurance");
                            ui.selectable_value(&mut w.tp_type, TreatPlanType::Discount, "Discount");
                        });
                    ui.end_row();
                    ui.label("Note");
                    super::spell::note(ui, &mut w.note, |t| t.desired_rows(3).desired_width(800.0));
                    ui.end_row();
                });
            }
            ui.add_space(4.0);
            let h = 440.0;
            ui.horizontal(|ui| {
                let select = |set: &mut BTreeSet<usize>, i: usize, mods: egui::Modifiers| {
                    if mods.command || mods.ctrl {
                        if !set.remove(&i) {
                            set.insert(i);
                        }
                    } else {
                        *set = [i].into_iter().collect();
                    }
                };
                let mods = ui.input(|i| i.modifiers);
                let on_grid = w.data.grid(true, &codes);
                ui.allocate_ui(vec2(430.0, h), |ui| {
                    let sel = w.on_selected.clone();
                    if let Some(i) = grid_with(ui, "tp_edit_on", &on_grid, |i| sel.contains(&i)).clicked {
                        select(&mut w.on_selected, i, mods);
                    }
                });
                if !unassigned {
                    let avail_grid = w.data.grid(false, &codes);
                    ui.vertical(|ui| {
                        ui.add_space(90.0);
                        if ui.button("< Add").on_hover_text("Add the selected procedures to this plan").clicked() {
                            let procs: Vec<i64> = w.avail_selected.iter().filter_map(|i| avail_grid.rows.get(*i)).map(|r| r.key).collect();
                            w.data.add(&procs);
                            w.avail_selected.clear();
                        }
                        if ui.button("Remove >").on_hover_text("Take the selected procedures off this plan").clicked() {
                            let procs: Vec<i64> = w.on_selected.iter().filter_map(|i| on_grid.rows.get(*i)).map(|r| r.key).collect();
                            if let Some(m) = w.data.remove(&procs) {
                                *info = Some(m);
                            }
                            w.on_selected.clear();
                        }
                    });
                    ui.allocate_ui(vec2(430.0, h), |ui| {
                        let sel = w.avail_selected.clone();
                        if let Some(i) = grid_with(ui, "tp_edit_avail", &avail_grid, |i| sel.contains(&i)).clicked {
                            select(&mut w.avail_selected, i, mods);
                        }
                    });
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let active = w.data.plan.tp_status == TreatPlanStatus::Active;
                if !unassigned || w.data.make_active {
                    if ui.add_enabled(!active, egui::Button::new("Delete")).clicked() {
                        match s.delete_tp(&w.data.plan) {
                            Ok(()) => closed = Some(EditClosed::Deleted),
                            Err(e) => err = Some(e),
                        }
                    }
                }
                if ui.add_enabled(!active, egui::Button::new("Make Active Treatment Plan")).clicked() {
                    w.data.make_active();
                    w.heading = w.data.plan.heading.clone();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                    if ui.add_enabled(!unassigned || w.data.make_active, egui::Button::new("Save")).clicked() {
                        let (heading, note, tp_type) = (w.heading.clone(), w.note.clone(), w.tp_type);
                        match s.save_tp_edit(&mut w.data, &heading, &note, tp_type) {
                            Ok(n) => closed = Some(EditClosed::Saved(n)),
                            Err(e) => err = Some(e),
                        }
                    }
                });
            });
        });
        if let Some(e) = err {
            *info = Some(e.to_string());
        }
        if closed.is_none() && !cancel {
            self.edit = Some(w);
        }
        Ok(closed)
    }

    fn set_priority(&mut self, s: &mut Session, priority: i64) -> cd_core::Result<()> {
        let Some(plan) = self.plan().cloned() else { return Ok(()) };
        let procs: Vec<i64> = self.selected_rows.iter().filter_map(|i| self.rows.get(*i)).filter(|r| r.proc_num != 0).map(|r| r.proc_num).collect();
        s.set_tp_priority(&plan, priority, &procs, self.module.plans.len())?;
        self.reload(s)?;
        // Reselect the procedures.
        self.selected_rows = self.rows.iter().enumerate().filter(|(_, r)| r.proc_num != 0 && procs.contains(&r.proc_num)).map(|(i, _)| i).collect();
        Ok(())
    }
}

impl Main {
    pub(super) fn show_treat_plan(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        let Some(patient) = self.patient.clone() else {
            ui.vertical_centered(|ui| {
                ui.add_space(120.0);
                ui.label("Select a patient to see their treatment plans.");
            });
            return Ok(());
        };
        if self.treat_plan.as_ref().is_none_or(|t| t.pat_num != patient.pat_num) {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            match TreatPlanView::open(&mut self.session, patient.pat_num) {
                Ok(v) => self.treat_plan = Some(Box::new(v)),
                Err(e) => {
                    self.module = super::shell::Module::Appointments;
                    return Err(e.to_string());
                }
            }
        }
        let session = &mut self.session;
        let Some(v) = self.treat_plan.as_mut() else { return Ok(()) };
        let mut result: Outcome<()> = Ok(());
        let mut refill = false;
        let mut info: Option<String> = None;
        let mut open_proc: Option<i64> = None;
        let mut save_clicked = false;
        let mut preauth_clicked = false;
        let mut print_clicked = false;
        let mut preview_clicked = false;
        let mut sign_clicked = false;
        let mut open_claim: Option<(i64, bool)> = None;
        let mut new_clicked = false;
        let mut edit_plan: Option<TreatPlan> = None;
        let mut discount_clicked = false;
        let mut update_clicked = false;
        let mut plan_appt_clicked = false;
        let has_plans = !v.module.plans.is_empty();
        let checks_frequency = session.db.pref("InsChecksFrequency").ok().flatten().as_deref() == Some("1");
        // Toolbar, as in 24.3; the buttons that aren't built say so.
        ui.horizontal(|ui| {
            for name in ["PreAuth", "Discount", "Update Fees", "Save TP", "Print TP", "Preview", "Email TP", "Sign TP"] {
                let built = name != "Email TP";
                let r = ui.add_enabled(has_plans && built, egui::Button::new(name).small());
                if name == "Print TP" {
                    if r.on_hover_text("Print the selected plan, and keep a copy in the patient's images").clicked() {
                        print_clicked = true;
                    }
                } else if name == "Preview" {
                    if r.on_hover_text("Open the selected plan as a PDF").clicked() {
                        preview_clicked = true;
                    }
                } else if name == "PreAuth" {
                    if r.on_hover_text("Make a preauthorization for the selected procedures").clicked() {
                        preauth_clicked = true;
                    }
                } else if name == "Sign TP" {
                    if r.on_hover_text("Sign the selected saved plan").clicked() {
                        sign_clicked = true;
                    }
                } else if name == "Save TP" {
                    if r.on_hover_text("Save the selected procedures, or all of them, as a dated plan").clicked() {
                        save_clicked = true;
                    }
                } else if name == "Discount" {
                    if r.on_hover_text("Discount the selected procedures, or all of them, by a percent").clicked() {
                        discount_clicked = true;
                    }
                } else if name == "Update Fees" {
                    if r.on_hover_text("Update the fees and estimates on this plan to the current fees").clicked() {
                        update_clicked = true;
                    }
                } else {
                    r.on_disabled_hover_text(NOT_BUILT);
                }
            }
        });
        ui.add_space(2.0);
        let top = 151.0;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), top), egui::Layout::left_to_right(egui::Align::Min), |ui| {
            // The plans.
            ui.allocate_ui(vec2(426.0, top), |ui| {
                let g = plans_grid(&v.module.plans, &v.party_names);
                let r = grid(ui, "tp_plans", &g, has_plans.then_some(v.selected_plan));
                if let Some(i) = r.clicked.or(r.double_clicked) {
                    if i != v.selected_plan {
                        if let Err(e) = v.save_note(session) {
                            result = Err(e.to_string());
                        }
                        v.selected_plan = i;
                        // As 24.3: a plan with amounts shows them.
                        refill = true;
                    }
                }
                if let Some(i) = r.double_clicked {
                    edit_plan = v.module.plans.get(i).cloned();
                }
            });
            // The buttons beside them.
            ui.allocate_ui(vec2(94.0, top), |ui| {
                ui.vertical(|ui| {
                    let b = |t: &str| egui::Button::new(t).min_size(vec2(90.0, 23.0));
                    if ui.add(b("New TP")).clicked() {
                        new_clicked = true;
                    }
                    if ui.add_enabled(has_plans, b("Save TP")).clicked() {
                        save_clicked = true;
                    }
                    ui.add_enabled(false, b("eClipboard")).on_disabled_hover_text(NOT_BUILT);
                    if checks_frequency && ui.add(b("Refresh")).on_hover_text("Estimate again as of the date on the right").clicked() {
                        match cd_core::format::parse_short_date(&v.date_text) {
                            Some(d) => {
                                v.date_tp = d;
                                refill = true;
                            }
                            None => info = Some("Please enter a valid date.".into()),
                        }
                    }
                    if ui.add(b("Plan Appt")).on_hover_text("Make a planned appointment from the selected procedures").clicked() {
                        plan_appt_clicked = true;
                    }
                });
            });
            // Show options.
            ui.allocate_ui(vec2(166.0, top), |ui| {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(150.0);
                    ui.vertical(|ui| ui.add_enabled_ui(has_plans, |ui| {
                        ui.label(RichText::new("Show").strong());
                        if !v.module.ins.pat_plans.is_empty() {
                            refill |= ui.checkbox(&mut v.show.max_deductions, "Use Ins Max and Deduct").changed();
                        }
                        if ui.checkbox(&mut v.show_fees, "Fees").changed() && !v.show_fees {
                            v.show_ins = false;
                            v.show.discount = false;
                        }
                        ui.indent("tp_show", |ui| {
                            ui.add_enabled_ui(v.show_fees, |ui| {
                                ui.checkbox(&mut v.show_ins, "Insurance Estimates");
                                refill |= ui.checkbox(&mut v.show.discount, "Discount").changed();
                                refill |= ui.checkbox(&mut v.show.subtotals, "Subtotals").changed();
                                refill |= ui.checkbox(&mut v.show.totals, "Totals").changed();
                            });
                        });
                    }));
                });
            });
            // Preauthorizations.
            ui.allocate_ui(vec2(ui.available_width().min(299.0), top), |ui| {
                let mut g = cd_core::grid::Grid::new("Pre Authorizations", &[("Date Sent", 70.0), ("Carrier", 100.0), ("Status", 53.0)]);
                for (_, d, c, st) in &v.preauths {
                    g.add(cd_core::grid::cells(vec![d.clone(), c.clone(), st.clone()]));
                }
                let r = grid(ui, "tp_preauth", &g, None);
                if let Some(i) = r.double_clicked {
                    if let Some(p) = v.preauths.get(i) {
                        open_claim = Some((p.0, false));
                    }
                }
            });
        });
        ui.add_space(4.0);
        let note_h = 56.0;
        let side = 200.0;
        let main_h = (ui.available_height() - note_h - 6.0).max(120.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), main_h), egui::Layout::left_to_right(egui::Align::Min), |ui| {
            let w = (ui.available_width() - side - 8.0).max(300.0);
            ui.allocate_ui(vec2(w, main_h), |ui| {
                let discount_plan = v.module.plans.get(v.selected_plan).is_some_and(|p| p.tp_type != cd_model::TreatPlanType::Insurance);
                let g = rows_grid(&v.module, &v.rows, discount_plan, v.show_fees, v.show_ins && v.show_fees, v.show.discount && v.show_fees);
                let sel = v.selected_rows.clone();
                let r = grid_with(ui, "tp_main", &g, |i| sel.contains(&i));
                let mods = ui.input(|i| i.modifiers);
                if let Some(i) = r.clicked {
                    if mods.command || mods.ctrl {
                        if !v.selected_rows.remove(&i) {
                            v.selected_rows.insert(i);
                        }
                    } else if mods.shift {
                        let from = v.selected_rows.iter().next().copied().unwrap_or(i);
                        let (a, b) = if from <= i { (from, i) } else { (i, from) };
                        v.selected_rows = (a..=b).collect();
                    } else {
                        v.selected_rows = [i].into_iter().collect();
                    }
                }
                if let Some(i) = r.double_clicked {
                    if let Some(r) = v.rows.get(i).filter(|r| r.proc_num != 0) {
                        open_proc = Some(r.proc_num);
                    }
                }
            });
            ui.allocate_ui(vec2(side, main_h), |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label("Set Priority");
                            let signed = v.plan().is_some_and(|p| !p.signature.is_empty());
                            let enabled = has_plans && !signed;
                            let mut list: Vec<(i64, String)> = vec![(0, "no priority".into())];
                            list.extend(v.module.priorities.iter().filter(|d| !d.is_hidden).map(|d| (d.def_num, d.item_name.clone())));
                            egui::Frame::new().stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(200))).corner_radius(4).inner_margin(2).show(ui, |ui| {
                                ui.set_width(92.0);
                                egui::ScrollArea::vertical().id_salt("tp_priorities").max_height(199.0).show(ui, |ui| {
                                    for (num, name) in &list {
                                        if ui.add_enabled(enabled, egui::Button::selectable(false, name.as_str()).min_size(vec2(86.0, 0.0))).clicked() {
                                            if let Err(e) = v.set_priority(session, *num) {
                                                result = Err(e.to_string());
                                            }
                                        }
                                    }
                                });
                            });
                        });
                        if checks_frequency {
                            ui.vertical(|ui| {
                                ui.label("Estimates as of:");
                                let r = ui.add(egui::TextEdit::singleline(&mut v.date_text).desired_width(81.0));
                                if r.lost_focus() {
                                    if let Some(d) = cd_core::format::parse_short_date(&v.date_text) {
                                        if d != v.date_tp {
                                            v.date_tp = d;
                                            refill = true;
                                        }
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(6.0);
                    // Ins Rem shows only in Canada in 24.3; the family and individual insurance boxes (FillSummary).
                    if let Some((fam, ind)) = &v.benefits {
                        for (title, rows) in [("Family Insurance", fam), ("Individual Insurance", ind)] {
                            ui.add_space(4.0);
                            ui.strong(title);
                            egui::Grid::new(("tp_ben", title)).striped(true).show(ui, |ui| {
                                ui.label("");
                                ui.label("Primary");
                                ui.label("Secondary");
                                ui.end_row();
                                for r in rows.iter() {
                                    ui.label(&r[0]);
                                    ui.label(&r[1]);
                                    ui.label(&r[2]);
                                    ui.end_row();
                                }
                            });
                        }
                    }
                });
            });
        });
        // The note.
        let read_only = v.plan().is_none_or(note_read_only);
        let w_note = ui.available_width() - side - 8.0;
        let r = super::spell::note_enabled(ui, !read_only, &mut v.note, |t| t.desired_rows(3).desired_width(w_note));
        if r.changed() {
            v.note_changed = true;
        }
        if r.lost_focus() {
            if let Err(e) = v.save_note(session) {
                result = Err(e.to_string());
            }
        }
        if new_clicked {
            let note = session.db.pref("TreatmentPlanNote").ok().flatten().unwrap_or_default();
            let plan = session.new_tp(v.pat_num, note);
            if let Err(e) = v.open_edit(session, plan) {
                info = Some(e.to_string());
            }
        }
        if let Some(plan) = edit_plan {
            if plan.tp_status == TreatPlanStatus::Saved {
                match more::SavedEditWin::open(session, plan) {
                    Ok(w) => v.saved_edit = Some(Box::new(w)),
                    Err(e) => info = Some(e.0),
                }
            } else if let Err(e) = v.open_edit(session, plan) {
                info = Some(e.to_string());
            }
        }
        match v.show_edit(ui, session, &mut info) {
            Ok(Some(closed)) => {
                let keep = match closed {
                    EditClosed::Saved(n) => Some(n),
                    EditClosed::Deleted => None,
                };
                match session.tp_module(v.pat_num) {
                    Ok(m) => {
                        v.module = m;
                        v.selected_plan = keep.and_then(|n| v.module.plans.iter().position(|p| p.treat_plan_num == n)).unwrap_or(0);
                        refill = true;
                    }
                    Err(e) => result = Err(e.to_string()),
                }
            }
            Ok(None) => {}
            Err(e) => result = Err(e.to_string()),
        }
        if preauth_clicked {
            let procs: Vec<i64> = v.selected_rows.iter().filter_map(|i| v.rows.get(*i)).filter(|r| r.proc_num != 0).map(|r| r.proc_num).collect();
            let status = v.plan().map_or(TreatPlanStatus::Saved, |p| p.tp_status);
            match session.preauth_create(v.pat_num, status, &procs, None) {
                Ok(Some(n)) => open_claim = Some((n, true)),
                Ok(None) => match session.preauth_plan_choices(v.pat_num) {
                    Ok(choices) => v.preauth_pick = Some(PreauthPick { choices, procs, row: None, relat: None }),
                    Err(e) => info = Some(e.0),
                },
                Err(e) => info = Some(e.0),
            }
        }
        // FormInsPlanSelectFam: the plan and relationship for the preauthorization.
        if let Some(pick) = &mut v.preauth_pick {
            let (mut ok, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("tp_preauth_plan")).show(ui.ctx(), |ui| {
                ui.set_width(560.0);
                ui.heading("Select Insurance Plan");
                let mut g = cd_core::grid::Grid::new("Insurance Plans", &[("Subscriber", 140.0), ("Ins Carrier", 100.0), ("Date Effect.", 90.0), ("Date Term.", 90.0)]);
                for (_, who, car, eff, term) in &pick.choices {
                    g.add(cd_core::grid::cells(vec![who.clone(), car.clone(), eff.clone(), term.clone()]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(540.0, 140.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = grid(&mut child, "tp_preauth_plans", &g, pick.row);
                if let Some(i) = r.clicked {
                    pick.row = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    pick.row = Some(i);
                    ok = true;
                }
                ui.label("Relationship");
                egui::ComboBox::from_id_salt("tp_preauth_relat").selected_text(pick.relat.map_or("", |r| RELATS.get(r as usize).copied().unwrap_or(""))).show_ui(ui, |ui| {
                    for (i, name) in RELATS.iter().enumerate() {
                        ui.selectable_value(&mut pick.relat, Some(i as i64), *name);
                    }
                });
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if cancel {
                v.preauth_pick = None;
            } else if ok {
                if pick.row.is_none() {
                    info = Some("Please select a plan first.".into());
                } else if pick.relat.is_none() {
                    info = Some("Please select a relationship first.".into());
                } else {
                    let sub = pick.choices[pick.row.unwrap()].0.ins_sub_num;
                    let relat = cd_model::Relat(pick.relat.unwrap());
                    let procs = pick.procs.clone();
                    v.preauth_pick = None;
                    let status = v.plan().map_or(TreatPlanStatus::Saved, |p| p.tp_status);
                    match session.preauth_create(v.pat_num, status, &procs, Some((sub, relat))) {
                        Ok(Some(n)) => open_claim = Some((n, true)),
                        Ok(None) => {}
                        Err(e) => info = Some(e.0),
                    }
                }
            }
        }
        if sign_clicked {
            if let Err(e) = v.start_sign(session) {
                info = Some(e);
            }
        }
        if let Some(w) = v.sign.as_mut() {
            if let super::tp_sign::TpSignDone::Closed { saved } = w.show(ui.ctx(), session) {
                let num = w.view.plan.treat_plan_num;
                v.sign = None;
                if saved {
                    // ModuleSelected, with the signed plan still selected.
                    match session.tp_module(v.pat_num) {
                        Ok(m) => {
                            v.module = m;
                            v.selected_plan = v.module.plans.iter().position(|p| p.treat_plan_num == num).unwrap_or(0);
                            refill = true;
                        }
                        Err(e) => info = Some(e.0),
                    }
                }
            }
        }
        if print_clicked || preview_clicked {
            if let Err(e) = v.print(session, preview_clicked) {
                info = Some(e);
            }
        }
        if save_clicked {
            if let Err(e) = v.start_save(session) {
                info = Some(e.to_string());
            }
        }
        // "Save Treatment Plan as".
        if let Some(mut text) = v.save_as.take() {
            let mut done: Option<bool> = None;
            egui::Modal::new(egui::Id::unique("tp_save_as")).show(ui.ctx(), |ui| {
                ui.set_width(360.0);
                ui.heading("Save Treatment Plan as");
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(340.0));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(true);
                }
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
                None => v.save_as = Some(text),
                Some(false) => {}
                Some(true) => {
                    if text.trim().is_empty() {
                        info = Some("Heading Name cannot be empty.".into());
                    } else if let Err(e) = v.finish_save(session, &text) {
                        result = Err(e.to_string());
                    }
                }
            }
        }
        // The selected procedure rows (all of them when none is selected, for Discount).
        let selected_procs = |v: &TreatPlanView, all_if_none: bool| -> Vec<i64> {
            let rows: Vec<&TpRow> = if v.selected_rows.is_empty() && all_if_none { v.rows.iter().collect() } else { v.selected_rows.iter().filter_map(|i| v.rows.get(*i)).collect() };
            rows.iter().filter(|r| r.proc_num != 0).map(|r| r.proc_num).collect()
        };
        if discount_clicked {
            if v.selected_rows.is_empty() {
                v.selected_rows = (0..v.rows.len()).collect();
            }
            let procs = selected_procs(v, true);
            let status = v.plan().map(|p| p.tp_status);
            match session.tp_discount_start(status, &procs).and_then(|procs| more::DiscountWin::open(session, procs)) {
                Ok(w) => v.discount = Some(Box::new(w)),
                Err(e) => info = Some(e.0),
            }
        }
        if let Some(w) = v.discount.as_mut() {
            match w.show(ui.ctx(), session, &mut info) {
                Some(more::WinClosed::Ok) => {
                    v.discount = None;
                    if let Err(e) = v.reload(session) {
                        result = Err(e.to_string());
                    }
                }
                Some(more::WinClosed::Cancel) => v.discount = None,
                None => {}
            }
        }
        if update_clicked {
            // Estimates of a future date aren't kept: back to today first.
            let today = session.today();
            if v.date_tp != today {
                v.date_tp = today;
                v.date_text = cd_core::format::short_date(today);
            }
            if !v.plan().is_some_and(|p| matches!(p.tp_status, TreatPlanStatus::Active | TreatPlanStatus::Inactive)) {
                info = Some("The update fee utility only works on current treatment plans, not any saved plans.".into());
            } else {
                v.ask_update = true;
            }
        }
        if v.ask_update {
            match more::ask_update(ui.ctx()) {
                Some(true) => {
                    v.ask_update = false;
                    match session.tp_update_fees(v.pat_num) {
                        Ok(()) => {
                            if let Err(e) = v.reload(session) {
                                result = Err(e.to_string());
                            }
                        }
                        Err(e) => info = Some(e.0),
                    }
                }
                Some(false) => v.ask_update = false,
                None => {}
            }
        }
        if plan_appt_clicked {
            let procs = selected_procs(v, false);
            let status = v.plan().map(|p| p.tp_status);
            match session.tp_plan_appt_start(v.pat_num, status, &procs) {
                Ok(apt) => v.plan_appt_open = Some((apt, procs)),
                Err(e) => info = Some(e.0),
            }
        }
        if let Some(w) = v.saved_edit.as_mut() {
            match w.show(ui.ctx(), session, &mut info, &mut v.pick_party) {
                Some(more::WinClosed::Ok) => {
                    v.saved_edit = None;
                    if let Err(e) = v.reload(session) {
                        result = Err(e.to_string());
                    }
                }
                Some(more::WinClosed::Cancel) => v.saved_edit = None,
                None => {}
            }
        }
        if refill {
            if let Err(e) = v.fill(session) {
                result = Err(e.to_string());
            }
        }
        if let Some(i) = info {
            self.info = Some(i);
        }
        if std::mem::take(&mut v.pick_party) {
            self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
            self.pick_for = Some(super::shell::PickFor::TpRespParty);
        }
        if let Some((apt, procs)) = v.plan_appt_open.take() {
            match super::appt_edit::ApptEditForm::open_inserted_new(&mut self.session, apt) {
                Ok(mut form) => {
                    // FormApptEdit's listProcNumsPreSelected: selected, not attached until OK.
                    let mut chosen: Vec<i64> = procs.into_iter().filter(|n| form.edit.procs.iter().any(|p| p.proc_num == *n)).collect();
                    let rest: Vec<i64> = form.changes.attached.iter().copied().filter(|n| !chosen.contains(n)).collect();
                    chosen.extend(rest);
                    form.changes.attached = chosen;
                    self.pin_next_saved = false;
                    self.tp_planned = Some((apt, self.treat_plan.as_ref().map_or(0, |t| t.pat_num)));
                    self.appt_edit = Some(Box::new(form));
                }
                Err(e) => result = Err(e.to_string()),
            }
        }
        if let Some(n) = open_proc {
            result = result.and(self.edit_procedure(n));
        }
        if let Some((n, is_new)) = open_claim {
            result = result.and(self.open_claim_window(n, is_new));
        }
        result
    }

    /// The saved plan edit window's responsible party, picked.
    pub(super) fn tp_party_picked(&mut self, pat_num: i64) -> Outcome<()> {
        if let Some(w) = self.treat_plan.as_mut().and_then(|t| t.saved_edit.as_mut()) {
            w.party_picked(&mut self.session, pat_num);
        }
        Ok(())
    }

    /// Edit Appointment closed on Plan Appt's planned appointment: CreatePlannedAppt's end when saved, and the module
    /// shows the change either way.
    pub(super) fn tp_planned_closed(&mut self, saved: Option<i64>) -> Outcome<()> {
        let Some((_, pat)) = self.tp_planned.take() else { return Ok(()) };
        if let Some(apt) = saved {
            self.session.tp_plan_appt_after_ok(apt, pat).map_err(|e| e.to_string())?;
        }
        if let Some(t) = self.treat_plan.as_mut() {
            t.reload(&mut self.session).map_err(|e| e.to_string())?;
        }
        // The Chart's Planned Appts tab's New goes through here too.
        if let Some(c) = self.chart.as_mut().filter(|c| c.patient.pat_num == pat) {
            c.refresh(&mut self.session).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
