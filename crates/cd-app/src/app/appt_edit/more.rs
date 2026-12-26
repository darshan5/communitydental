//! Edit Appointment's procedure tools and pickers (FormApptEdit in 24.3): the quick-add list, Add (FormProcCodes then
//! FormProcEdit), Delete, the appointment type's procedures, the provider pickers (FrmProviderPick), the InsPlan
//! pickers (FormInsPlanSelectFam) and Lab (FormLabCaseSelect, FormLabCaseEdit).
use super::{ApptEditForm, Question};
use crate::app::proc_edit::{ProcEditDone, ProcEditWindow};
use crate::app::widgets;
use cd_core::appt_edit::{LabCaseEdit, PlanPickRow};
use cd_core::grid::{cells, Grid};
use cd_core::Session;
use cd_model::{ApptStatus, LabCase, ProcStat, Provider};
use eframe::egui::{self, vec2, RichText, TextEdit};

/// A window over Edit Appointment.
pub(super) enum Sub {
    /// FrmProviderPick for the Provider (false) or Hygienist (true) box.
    Prov { hyg: bool, rows: Vec<Provider>, sel: Option<i64>, filter: String },
    /// FormInsPlanSelectFam for InsPlan 1 (false) or 2 (true).
    Plan { second: bool, rows: Vec<PlanPickRow>, sel: Option<usize>, show_all: bool },
    /// FormProcCodes in selection mode, for Add.
    Codes { view: Box<cd_core::setup_fees::ProcCodesView>, sel: Option<i64> },
    /// FormProcEdit for the procedure Add inserted.
    ProcEdit(Box<ProcEditWindow>),
    /// FormLabCaseSelect: picking one not yet attached, or the appointment's own.
    LabSelect { unattached: bool, rows: Vec<(LabCase, Vec<String>)>, sel: Option<usize> },
    /// FormLabCaseEdit, with "Delete Lab Case?" asked.
    LabEdit { e: Box<LabCaseEdit>, ask_delete: bool },
    /// FormApptTypes in selection mode (None allowed), asked when a new appointment opens.
    TypePick { rows: Vec<cd_model::AppointmentType>, sel: Option<usize> },
}

impl ApptEditForm {
    /// CalculatePatternFromProcs: the length from the chosen procedures (unchanged when the time is locked).
    pub(super) fn recalc_pattern(&mut self, s: &mut Session, ignore_locked: bool) -> Result<(), String> {
        if let Some(p) = s.appt_edit_pattern(&self.edit, &self.changes, ignore_locked).map_err(|e| e.to_string())? {
            self.changes.pattern = p;
        }
        Ok(())
    }

    /// The procedures read again after they changed; the chosen ones that are gone drop out, `add` are chosen.
    fn refill_procs(&mut self, s: &mut Session, add: &[i64]) -> Result<(), String> {
        s.appt_edit_refresh_procs(&mut self.edit).map_err(|e| e.to_string())?;
        let mut keep: Vec<i64> = self.changes.attached.iter().copied().filter(|n| self.edit.procs.iter().any(|p| p.proc_num == *n)).collect();
        for n in add {
            if !keep.contains(n) {
                keep.push(*n);
            }
        }
        self.changes.attached = keep;
        Ok(())
    }

    /// listQuickAdd_MouseDown.
    pub(super) fn quick_add(&mut self, s: &mut Session, index: usize) -> Result<(), String> {
        let added = s.appt_quick_add(&self.edit, &self.changes, index).map_err(|e| e.to_string())?;
        self.refill_procs(s, &added)?;
        self.recalc_pattern(s, false)
    }

    /// butAdd_Click: the provider is needed first, then the code picker.
    pub(super) fn add_proc(&mut self, s: &mut Session) -> Result<(), String> {
        if self.changes.prov_num == 0 {
            return Err("Please select a provider.".into());
        }
        let view = s.proc_codes_open().map_err(|e| e.to_string())?;
        self.subs.push(Sub::Codes { view: Box::new(view), sel: None });
        Ok(())
    }

    /// butDeleteProc_Click up to its question.
    pub(super) fn delete_procs(&mut self, s: &mut Session) -> Result<(), String> {
        let ask = s.appt_delete_procs_ask(&self.edit, &self.changes).map_err(|e| e.to_string())?;
        self.del_ask = Some(ask);
        self.question = Some(Question::DeleteProcs);
        Ok(())
    }

    /// The delete after OK.
    pub(super) fn delete_procs_go(&mut self, s: &mut Session) -> Result<(), String> {
        let Some(ask) = self.del_ask.take() else { return Ok(()) };
        let msgs = s.appt_delete_procs(&self.edit, &self.changes, &ask).map_err(|e| e.to_string())?;
        self.refill_procs(s, &[])?;
        self.recalc_pattern(s, false)?;
        self.queue_info(msgs);
        Ok(())
    }

    fn queue_info(&mut self, msgs: Vec<String>) {
        for m in msgs {
            if self.info.is_none() {
                self.info = Some(m);
            } else {
                self.more_info.push(m);
            }
        }
    }

    /// comboApptType_SelectionChangeCommitted: AptTypeHelper, with its question first.
    pub(super) fn appt_type_chosen(&mut self, s: &mut Session, num: i64) -> Result<(), String> {
        if num == 0 {
            self.changes.appt_type = 0;
            return Ok(());
        }
        match s.appt_type_warning(&self.edit, &self.changes, num).map_err(|e| e.to_string())? {
            Some(_) => {
                self.question = Some(Question::TypeWarning(num));
                Ok(())
            }
            None => self.appt_type_go(s, num),
        }
    }

    pub(super) fn appt_type_go(&mut self, s: &mut Session, num: i64) -> Result<(), String> {
        self.changes.appt_type = num;
        s.appt_type_apply(&mut self.edit, &mut self.changes, num).map_err(|e| e.to_string())
    }

    /// The type question's text.
    pub(super) fn type_warning_text() -> &'static str {
        "Selecting this appointment type will dissociate the current procedures from this appointment and attach the procedures defined for this appointment type.  Do you want to continue?"
    }

    /// butPickDentist_Click / butPickHyg_Click.
    pub(super) fn pick_provider(&mut self, hyg: bool) {
        let rows = self.edit.providers.clone();
        let current = if hyg { self.changes.prov_hyg } else { self.changes.prov_num };
        let sel = rows.iter().any(|p| p.prov_num == current).then_some(current);
        self.subs.push(Sub::Prov { hyg, rows, sel, filter: String::new() });
    }

    /// butInsPlan1_Click / butInsPlan2_Click.
    pub(super) fn pick_plan(&mut self, s: &mut Session, second: bool) -> Result<(), String> {
        let rows = s.appt_plan_pick_rows(self.edit.appt.pat_num, false).map_err(|e| e.to_string())?;
        self.subs.push(Sub::Plan { second, rows, sel: None, show_all: false });
        Ok(())
    }

    /// butLab_Click: a new appointment is saved first; no lab case yet picks one to attach, else the appointment's list.
    pub(super) fn open_lab(&mut self, s: &mut Session) -> Result<(), String> {
        if self.edit.appt.apt_num == 0 {
            // UpdateListAndDB(isClosing: false): the appointment is written, and the window goes on as the saved one.
            let mut c = self.changes.clone();
            c.frequency_ok = true;
            let out = s.save_appt_full(&self.edit, &c).map_err(|e| e.to_string())?;
            if let Some(ask) = out.ask {
                self.question = Some(Question::Save(ask));
                return Ok(());
            }
            let changes = self.changes.clone();
            self.edit = s.appt_edit(out.apt_num).map_err(|e| e.to_string())?;
            self.changes = cd_core::appt_edit::ApptChanges { status: self.edit.appt.apt_status, ..changes };
            self.saved_new = Some(out.apt_num);
        }
        let unattached = self.edit.lab.is_empty();
        let rows = s.lab_case_select_rows(&self.edit.appt, unattached).map_err(|e| e.to_string())?;
        let sel = if rows.is_empty() { None } else { Some(0) };
        self.subs.push(Sub::LabSelect { unattached, rows, sel });
        Ok(())
    }

    /// The windows over Edit Appointment; true while one shows.
    pub(super) fn show_subs(&mut self, ctx: &egui::Context, s: &mut Session) -> Result<bool, String> {
        let Some(top) = self.subs.last_mut() else { return Ok(false) };
        // What the window on top asks for, done after it is drawn.
        enum Act {
            None,
            Close,
            Prov(bool, i64),
            Plan(bool, Option<(i64, String)>),
            PlanRefill(bool),
            Code(i64),
            ProcDone(bool, i64),
            LabAttach(Vec<i64>),
            LabAdd,
            LabEditOpen(i64),
            LabEditDone(bool),
            /// The type prompt's answer: Some(type) to apply, None to keep the appointment's own.
            TypePicked(Option<i64>),
        }
        let mut act = Act::None;
        let mut err: Option<String> = None;
        match top {
            Sub::Prov { hyg, rows, sel, filter } => {
                let hide_ds = self.edit.hide_dental_schools;
                egui::Modal::new(egui::Id::unique("ae_prov_pick")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.horizontal(|ui| {
                        ui.label("Search");
                        ui.add(TextEdit::singleline(filter).desired_width(200.0));
                    });
                    // GetFilteredProviderList: first, last or abbreviation containing the text, starting matches first.
                    let f = filter.trim().to_uppercase();
                    let mut list: Vec<&Provider> = rows.iter().filter(|p| f.is_empty() || p.f_name.to_uppercase().trim().contains(&f) || p.l_name.to_uppercase().trim().contains(&f) || p.abbr.to_uppercase().trim().contains(&f)).collect();
                    if !f.is_empty() {
                        list.sort_by_key(|p| (!p.f_name.to_uppercase().trim().starts_with(&f), !p.l_name.to_uppercase().trim().starts_with(&f), !p.abbr.to_uppercase().trim().starts_with(&f)));
                    }
                    let mut cols: Vec<(&str, f32)> = vec![];
                    if !hide_ds {
                        cols.push(("ProvNum", 60.0));
                    }
                    cols.extend([("Abbrev", 80.0), ("LName", 100.0), ("FName", 100.0)]);
                    let mut g = Grid::new("Providers", &cols);
                    for p in &list {
                        let mut c = vec![];
                        if !hide_ds {
                            c.push(p.prov_num.to_string());
                        }
                        c.extend([p.abbr.clone(), p.l_name.clone(), p.f_name.clone()]);
                        g.add(cells(c));
                    }
                    ui.allocate_ui(vec2(360.0, 320.0), |ui| {
                        let r = widgets::grid_with(ui, "ae_prov_grid", &g, |i| list.get(i).map(|p| p.prov_num) == *sel);
                        if let Some(i) = r.clicked {
                            *sel = Some(list[i].prov_num);
                        }
                        if let Some(i) = r.double_clicked {
                            act = Act::Prov(*hyg, list[i].prov_num);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            match sel {
                                Some(n) => act = Act::Prov(*hyg, *n),
                                None => err = Some("Please select a provider first.".into()),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            act = Act::Close;
                        }
                    });
                });
            }
            Sub::TypePick { rows, sel } => {
                egui::Modal::new(egui::Id::unique("ae_type_pick")).show(ctx, |ui| {
                    ui.set_width(340.0);
                    ui.label(RichText::new("Select Appointment Type").strong());
                    let mut g = Grid::new("Appointment Types", &[("Name", 200.0), ("Color", 50.0), ("Hidden", 60.0)]);
                    for t in rows.iter() {
                        g.add(cells(vec![t.appointment_type_name.clone(), String::new(), if t.is_hidden { "X".into() } else { String::new() }]));
                    }
                    // The None row, always last.
                    g.add(cells(vec!["None".to_string(), String::new(), String::new()]));
                    ui.allocate_ui(vec2(320.0, 360.0), |ui| {
                        let r = widgets::grid(ui, "ae_type_grid", &g, *sel);
                        if let Some(i) = r.clicked {
                            *sel = Some(i);
                        }
                        if let Some(i) = r.double_clicked {
                            act = Act::TypePicked(rows.get(i).map(|t| t.appointment_type_num));
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            act = Act::TypePicked(sel.and_then(|i| rows.get(i)).map(|t| t.appointment_type_num));
                        }
                        if ui.button("Cancel").clicked() {
                            act = Act::TypePicked(None);
                        }
                    });
                });
            }
            Sub::Plan { second, rows, sel, show_all } => {
                egui::Modal::new(egui::Id::unique("ae_plan_pick")).show(ctx, |ui| {
                    ui.set_width(540.0);
                    ui.label(RichText::new("Select Insurance Plan").strong());
                    let mut g = Grid::new("Insurance Plans", &[("Subscriber", 140.0), ("Ins Carrier", 100.0), ("Date Effect.", 90.0), ("Date Term.", 90.0), ("Used By", 90.0)]);
                    for r in rows.iter() {
                        g.add(cells(r.cells.clone()));
                    }
                    ui.allocate_ui(vec2(520.0, 220.0), |ui| {
                        let r = widgets::grid(ui, "ae_plan_grid", &g, *sel);
                        if let Some(i) = r.clicked {
                            *sel = Some(i);
                        }
                        if let Some(i) = r.double_clicked {
                            act = Act::Plan(*second, Some((rows[i].plan_num, rows[i].carrier.clone())));
                        }
                    });
                    if ui.checkbox(show_all, "Show plans not in use").changed() {
                        act = Act::PlanRefill(*show_all);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("None").clicked() {
                            act = Act::Plan(*second, None);
                        }
                        if ui.button("OK").clicked() {
                            match sel {
                                Some(i) => act = Act::Plan(*second, Some((rows[*i].plan_num, rows[*i].carrier.clone()))),
                                None => err = Some("Please select a plan first.".into()),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            act = Act::Close;
                        }
                    });
                });
            }
            Sub::Codes { view, sel } => {
                egui::Modal::new(egui::Id::unique("ae_codes")).show(ctx, |ui| {
                    ui.set_width(760.0);
                    ui.label(RichText::new("Procedure Codes").strong());
                    ui.horizontal(|ui| {
                        for (label, f) in [("By Descript", &mut view.descript), ("By Abbreviation", &mut view.abbr), ("By Code", &mut view.code)] {
                            ui.label(label);
                            ui.add(TextEdit::singleline(f).desired_width(120.0));
                        }
                    });
                    let rows = view.rows();
                    let mut g = Grid::new("Procedures", &[("Category", 90.0), ("Description", 280.0), ("Abbr", 80.0), ("Code", 80.0), ("Fee", 70.0)]);
                    for r in &rows {
                        g.add(cells(r.cells.iter().take(5).cloned().collect::<Vec<_>>()));
                    }
                    ui.allocate_ui(vec2(740.0, 420.0), |ui| {
                        let r = widgets::grid_with(ui, "ae_codes_grid", &g, |i| rows.get(i).map(|x| x.code_num) == *sel);
                        if let Some(i) = r.clicked {
                            *sel = Some(rows[i].code_num);
                        }
                        if let Some(i) = r.double_clicked {
                            act = Act::Code(rows[i].code_num);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            match sel {
                                Some(n) => act = Act::Code(*n),
                                None => err = Some("Please select a procedure code first.".into()),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            act = Act::Close;
                        }
                    });
                });
            }
            Sub::ProcEdit(w) => match w.show(ctx, s) {
                Ok(ProcEditDone::Open) => {}
                Ok(ProcEditDone::AddAdjustment(_)) => err = Some("Not built yet in this program.".into()),
                Ok(ProcEditDone::Closed { changed }) => act = Act::ProcDone(changed, w.view.proc.proc_num),
                Err(e) => err = Some(e),
            },
            Sub::LabSelect { unattached, rows, sel } => {
                let title = if *unattached { "Select Lab Case" } else { "Lab Cases for Appointment" };
                egui::Modal::new(egui::Id::unique("ae_lab_select")).show(ctx, |ui| {
                    ui.set_width(520.0);
                    ui.label(RichText::new(title).strong());
                    if *unattached {
                        ui.label("Select a lab case from the list below or create a new one.  This list will not show lab cases that are already attached to other appointments.");
                    }
                    let mut g = Grid::new("Lab Cases", &[("Date Created", 80.0), ("Lab", 100.0), ("Phone", 100.0), ("Instructions", 200.0)]);
                    for (_, c) in rows.iter() {
                        g.add(cells(c.clone()));
                    }
                    ui.allocate_ui(vec2(500.0, 220.0), |ui| {
                        let r = widgets::grid(ui, "ae_lab_grid", &g, *sel);
                        if let Some(i) = r.clicked {
                            *sel = Some(i);
                        }
                        if let Some(i) = r.double_clicked {
                            *sel = Some(i);
                            act = if *unattached { Act::LabAttach(vec![rows[i].0.lab_case_num]) } else { Act::LabEditOpen(rows[i].0.lab_case_num) };
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Add").clicked() {
                            act = Act::LabAdd;
                        }
                        if ui.button("OK").clicked() {
                            if *unattached {
                                match sel {
                                    Some(i) => act = Act::LabAttach(vec![rows[*i].0.lab_case_num]),
                                    None => err = Some("Please select an item first.".into()),
                                }
                            } else {
                                act = Act::Close;
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            act = Act::Close;
                        }
                    });
                });
            }
            Sub::LabEdit { e, ask_delete } => match lab_case_edit_window(ctx, s, e, ask_delete) {
                Ok(Some(ok)) => act = Act::LabEditDone(ok),
                Ok(None) => {}
                Err(x) => err = Some(x),
            },
        }
        if let Some(e) = err {
            return Err(e);
        }
        let r = (|| -> Result<(), String> {
            match act {
                Act::None => {}
                Act::Close => {
                    let closed = self.subs.pop();
                    if matches!(closed, Some(Sub::LabSelect { .. })) {
                        self.lab_closed(s)?;
                    }
                }
                Act::TypePicked(t) => {
                    self.subs.pop();
                    // IsNew with a type chosen: the box takes it and AptTypeHelper runs.
                    if let Some(num) = t {
                        self.appt_type_chosen(s, num)?;
                    }
                }
                Act::Prov(hyg, n) => {
                    self.subs.pop();
                    if hyg {
                        self.changes.prov_hyg = n;
                    } else {
                        self.changes.prov_num = n;
                    }
                }
                Act::Plan(second, plan) => {
                    self.subs.pop();
                    let (num, name) = plan.unwrap_or_default();
                    if second {
                        self.edit.appt.ins_plan2 = num;
                        self.edit.ins_plan2 = name;
                    } else {
                        self.edit.appt.ins_plan1 = num;
                        self.edit.ins_plan1 = name;
                    }
                }
                Act::PlanRefill(all) => {
                    let rows = s.appt_plan_pick_rows(self.edit.appt.pat_num, all).map_err(|e| e.to_string())?;
                    if let Some(Sub::Plan { rows: r, sel, .. }) = self.subs.last_mut() {
                        *r = rows;
                        *sel = None;
                    }
                }
                Act::Code(code) => {
                    self.subs.pop();
                    let num = s.appt_add_proc(&self.edit, &self.changes, code).map_err(|e| e.to_string())?;
                    let w = ProcEditWindow::open_new_with_status(s, num, ProcStat::TP).map_err(|e| e.to_string())?;
                    self.subs.push(Sub::ProcEdit(Box::new(w)));
                }
                Act::ProcDone(saved, num) => {
                    let Some(Sub::ProcEdit(w)) = self.subs.pop() else { return Ok(()) };
                    if !saved {
                        // Cancel: its estimates go, then the procedure (Procedures.Delete).
                        s.proc_edit_cancel(&w.view).map_err(|e| e.to_string())?;
                        return Ok(());
                    }
                    self.refill_procs(s, &[num])?;
                    self.recalc_pattern(s, false)?;
                }
                Act::LabAttach(nums) => {
                    self.subs.pop();
                    s.lab_cases_attach(&nums, &self.edit.appt).map_err(|e| e.to_string())?;
                    // From the appointment's own list, its Add picked one: that list fills again.
                    if let Some(Sub::LabSelect { unattached: false, rows, .. }) = self.subs.last_mut() {
                        *rows = s.lab_case_select_rows(&self.edit.appt, false).map_err(|e| e.to_string())?;
                    } else {
                        self.lab_closed(s)?;
                    }
                }
                Act::LabAdd => {
                    let unattached = matches!(self.subs.last(), Some(Sub::LabSelect { unattached: true, .. }));
                    if unattached {
                        let e = s.lab_case_new(self.edit.appt.pat_num).map_err(|e| e.to_string())?;
                        self.subs.push(Sub::LabEdit { e: Box::new(e), ask_delete: false });
                    } else {
                        let rows = s.lab_case_select_rows(&self.edit.appt, true).map_err(|e| e.to_string())?;
                        let sel = if rows.is_empty() { None } else { Some(0) };
                        self.subs.push(Sub::LabSelect { unattached: true, rows, sel });
                    }
                }
                Act::LabEditOpen(num) => {
                    let e = s.lab_case_edit(num).map_err(|e| e.to_string())?;
                    self.subs.push(Sub::LabEdit { e: Box::new(e), ask_delete: false });
                }
                Act::LabEditDone(ok) => {
                    let Some(Sub::LabEdit { e, .. }) = self.subs.pop() else { return Ok(()) };
                    match self.subs.last_mut() {
                        // A new one from the picker: chosen, the picker closes with it attached.
                        Some(Sub::LabSelect { unattached: true, .. }) if e.is_new => {
                            if ok {
                                self.subs.pop();
                                s.lab_cases_attach(&[e.case.lab_case_num], &self.edit.appt).map_err(|e| e.to_string())?;
                                if let Some(Sub::LabSelect { unattached: false, rows, .. }) = self.subs.last_mut() {
                                    *rows = s.lab_case_select_rows(&self.edit.appt, false).map_err(|e| e.to_string())?;
                                } else {
                                    self.lab_closed(s)?;
                                }
                            }
                        }
                        Some(Sub::LabSelect { unattached, rows, sel }) => {
                            if ok {
                                *rows = s.lab_case_select_rows(&self.edit.appt, *unattached).map_err(|e| e.to_string())?;
                                *sel = if rows.is_empty() { None } else { Some(0) };
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(())
        })();
        r?;
        Ok(true)
    }

    /// After the lab windows: the box shows the appointment's lab cases again.
    fn lab_closed(&mut self, s: &mut Session) -> Result<(), String> {
        self.edit.lab = s.appt_lab_text(&self.edit.appt).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The InsPlan pickers work for finished visits and notes only (the others take the patient's current plans).
    pub(super) fn plans_pickable(&self) -> bool {
        self.edit.can_edit && matches!(self.edit.appt.apt_status, ApptStatus::Complete | ApptStatus::Broken | ApptStatus::PtNote | ApptStatus::PtNoteCompleted)
    }
}

/// FormLabCaseEdit, shared by Edit Appointment and Lists > Lab Cases: Some(true) when saved or deleted, Some(false)
/// when cancelled.
pub(crate) fn lab_case_edit_window(ctx: &egui::Context, s: &mut Session, e: &mut LabCaseEdit, ask_delete: &mut bool) -> Result<Option<bool>, String> {
    let mut done = None;
    let mut err: Option<String> = None;
    if *ask_delete {
        egui::Modal::new(egui::Id::unique("ae_lab_del")).show(ctx, |ui| {
            ui.label("Delete Lab Case?");
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    *ask_delete = false;
                    match s.lab_case_delete(e.case.lab_case_num) {
                        Ok(()) => done = Some(true),
                        Err(x) => err = Some(x.0),
                    }
                }
                if ui.button("Cancel").clicked() {
                    *ask_delete = false;
                }
            });
        });
    } else {
        egui::Modal::new(egui::Id::unique("ae_lab_edit")).show(ctx, |ui| {
            ui.set_width(640.0);
            ui.label(RichText::new("Edit Lab Case").strong());
            egui::Grid::new("ae_lab_fields").num_columns(3).show(ui, |ui| {
                ui.label("Patient");
                ui.label(&e.patient);
                ui.end_row();
                ui.label("Lab");
                let mut picked = None;
                ui.vertical(|ui| {
                    for (i, l) in e.labs.iter().enumerate() {
                        if ui.selectable_label(e.lab == Some(i), format!("{} {}", l.description, l.phone)).clicked() {
                            picked = Some(i);
                        }
                    }
                });
                ui.end_row();
                if let Some(i) = picked {
                    if let Err(x) = s.lab_case_pick_lab(e, i) {
                        err = Some(x.0);
                    }
                }
                ui.label("Turnaround");
                let mut turn = None;
                ui.vertical(|ui| {
                    for (i, t) in e.turnarounds.iter().enumerate() {
                        if ui.selectable_label(false, format!("{}, {}", t.description, t.days_actual)).clicked() {
                            turn = Some(i);
                        }
                    }
                });
                ui.end_row();
                if let Some(i) = turn {
                    if let Err(x) = s.lab_case_turnaround(e, i) {
                        err = Some(x.0);
                    }
                }
                ui.label("Provider");
                let current = e.prov.and_then(|i| e.provs.get(i)).map(|p| p.abbr.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("ae_lab_prov").selected_text(current).show_ui(ui, |ui| {
                    for (i, p) in e.provs.iter().enumerate() {
                        if ui.selectable_label(e.prov == Some(i), &p.abbr).clicked() {
                            e.prov = Some(i);
                        }
                    }
                });
                ui.end_row();
                ui.label("Appointment");
                ui.label(&e.appointment);
                if ui.button("Detach").clicked() {
                    e.case.apt_num = 0;
                    e.appointment.clear();
                }
                ui.end_row();
                ui.label("Planned Appt");
                ui.label(&e.planned);
                if ui.button("Detach").clicked() {
                    e.case.planned_apt_num = 0;
                    e.planned.clear();
                }
                ui.end_row();
                for (label, which) in [("Date Time Created", 0), ("Date Time Sent", 1), ("Date Time Received", 2), ("Quality Checked", 3)] {
                    ui.label(label);
                    let f = match which {
                        0 => &mut e.created,
                        1 => &mut e.sent,
                        2 => &mut e.recd,
                        _ => &mut e.checked,
                    };
                    ui.add(TextEdit::singleline(f).desired_width(180.0));
                    if ui.button("Now").clicked() {
                        match s.lab_case_now() {
                            Ok(t) => *f = t,
                            Err(x) => err = Some(x.0),
                        }
                    }
                    ui.end_row();
                }
                ui.label("Date Time Due");
                ui.add(TextEdit::singleline(&mut e.due).desired_width(180.0));
                ui.label(cd_core::format::parse_date_time(&e.due).map(|d| d.format("%a").to_string()).unwrap_or_default());
                ui.end_row();
                ui.label("Lab Fee");
                ui.add(TextEdit::singleline(&mut e.fee).desired_width(100.0));
                ui.end_row();
                ui.label("Invoice Number");
                ui.add(TextEdit::singleline(&mut e.invoice).desired_width(180.0));
                ui.end_row();
                ui.label("Instructions");
                ui.add(TextEdit::multiline(&mut e.instructions).desired_width(360.0).desired_rows(4));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.add_enabled(false, egui::Button::new(if e.has_slip { "Edit Slip" } else { "New Slip" })).on_disabled_hover_text(super::NOT_BUILT);
                if ui.button("Delete").clicked() {
                    *ask_delete = true;
                }
                if ui.button("Save").clicked() {
                    match s.lab_case_save(e) {
                        Ok(()) => done = Some(true),
                        Err(x) => err = Some(x.0),
                    }
                }
                if ui.button("Cancel").clicked() {
                    if let Err(x) = s.lab_case_cancel(e) {
                        err = Some(x.0);
                    }
                    done = Some(false);
                }
            });
        });
    }
    match err {
        Some(x) => Err(x),
        None => Ok(done),
    }
}
