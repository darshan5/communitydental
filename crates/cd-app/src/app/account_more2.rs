//! More of the Account module: the Payment Plans grid, the Installment Plan window (FormInstallmentPlanEdit), Quick
//! Procs and Allocate Unearned (FormProcSelect, then the payment window as an income transfer).
use super::proc_edit::ProcEditWindow;
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::account_entries::CreditCalc;
use cd_core::account_more2::{AllocPick, InstallmentEdit, PayPlanGrid, QuickAdd};
use cd_core::grid::{Cell, Grid};
use cd_core::income_transfer::AllocTarget;
use cd_core::Session;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

#[cfg(test)]
#[path = "account_more2_test.rs"]
mod account_more2_test;

/// The windows and boxes this part of the module has open.
#[derive(Default)]
pub(super) struct State {
    /// FormInstallmentPlanEdit, its delete question and its message.
    pub installment: Option<InstallmentEdit>,
    pub inst_confirm_delete: bool,
    pub inst_error: Option<String>,
    /// The typed Quick Procs box (textQuickProcs) over the button.
    pub quick_text: Option<String>,
    /// Quick procedures still to charge (one item's codes), the patient, and the codes charged so far.
    pub quick_queue: Vec<String>,
    pub quick_pat: i64,
    pub quick_added: Vec<String>,
    /// A quick procedure whose Edit Procedure window is open (its code).
    pub quick_window: Option<(i64, String)>,
    /// Allocate Unearned's FormProcSelect.
    pub alloc: Option<AllocPicker>,
    pub message: Option<String>,
}

pub(super) struct AllocPicker {
    pub pat_num: i64,
    pub calc: CreditCalc,
    pub columns: Vec<(String, f32)>,
    pub rows: Vec<AllocPick>,
    pub selected: Vec<usize>,
}

/// The Payment Plans grid as 24.3 draws it.
pub(super) fn pay_plan_grid(g: &PayPlanGrid) -> Grid {
    let cols: Vec<(&str, f32)> = g.columns.iter().map(|(h, w, _, _)| (h.as_str(), *w)).collect();
    let mut grid = Grid::new("Payment Plans", &cols);
    for r in &g.rows {
        let mut cells: Vec<Cell> = r.cells.iter().map(|c| Cell::from(c.as_str())).collect();
        if r.invalid_guarantor {
            cells[1].bold = true;
            cells[1].color = Some(0xFF0000);
        }
        if r.due_red {
            if let Some(c) = cells.get_mut(10) {
                c.bold = true;
                c.color = Some(0xFF0000);
            }
        }
        let row = grid.add(cells);
        if r.closed {
            row.text_color = Some(0x808080);
        }
        if r.overcharged {
            row.back_color = Some(0xFFFF80);
        }
    }
    grid
}

impl Main {
    /// The Installment Plan button.
    pub(super) fn installment_new(&mut self, pat_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let e = self.session.installment_plan_new(pat_num).map_err(|e| e.0)?;
        self.acct_more.installment = Some(e);
        Ok(())
    }

    /// A double click on the Payment Plans grid: the installment plan's window or the payment plan's.
    pub(super) fn pay_plan_grid_open(&mut self, pay_plan_num: i64, installment_plan_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        if installment_plan_num != 0 {
            let e = self.session.installment_plan_open(installment_plan_num).map_err(|e| e.0)?;
            self.acct_more.installment = Some(e);
            return Ok(());
        }
        self.edit_pay_plan(pay_plan_num)
    }

    /// Quick Procs clicked: the typed box (ProcComplCreate) or the drop-down only.
    pub(super) fn quick_procs_clicked(&mut self) -> Outcome<bool> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let typed = self.session.quick_proc_start().map_err(|e| e.0)?;
        if typed {
            self.acct_more.quick_text = Some(String::new());
        }
        Ok(typed)
    }

    /// A quick charge item picked, or a code typed (Enter): the codes charged one by one.
    pub(super) fn quick_procs_run(&mut self, pat_num: i64, codes: &str, typed: bool) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        if typed {
            self.acct_more.quick_queue = vec![codes.to_string()];
        } else {
            // Refused as a whole when a code is in a hidden category.
            self.session.require(cd_model::EnumPermType::AccountProcsQuickAdd).map_err(|e| e.0)?;
            let list: Vec<&str> = codes.split(',').collect();
            let mut hidden = vec![];
            for c in &list {
                if let Some(code) = self.session.db.select::<cd_model::ProcedureCode>("WHERE ProcCode = ?", (c.to_string(),)).map_err(|e| e.to_string())?.into_iter().next() {
                    if self.session.db.select_one::<cd_model::Def>(code.proc_cat).map_err(|e| e.to_string())?.is_some_and(|d| d.is_hidden) {
                        hidden.push(code.proc_code);
                    }
                }
            }
            if !hidden.is_empty() {
                return Err(format!("Cannot add the following procedures because they are in a hidden category: {}", hidden.join(",")));
            }
            self.acct_more.quick_queue = list.iter().map(|c| c.to_string()).collect();
        }
        self.acct_more.quick_pat = pat_num;
        self.acct_more.quick_added.clear();
        self.quick_procs_next()
    }

    /// The next queued quick procedure; an Edit Procedure window that must show stops the queue until it closes.
    fn quick_procs_next(&mut self) -> Outcome<()> {
        let pat = self.acct_more.quick_pat;
        while !self.acct_more.quick_queue.is_empty() {
            let code = self.acct_more.quick_queue.remove(0);
            match self.session.quick_proc_add(pat, &code).map_err(|e| e.0)? {
                Err(msg) => self.acct_more.message = Some(msg),
                Ok(QuickAdd::Done(_)) => self.acct_more.quick_added.push(code),
                Ok(QuickAdd::Window(proc_num, msg)) => {
                    let s = &mut self.session;
                    let view = s.proc_edit_open_as(proc_num, true, Some(cd_model::ProcStat::C)).map_err(|e| e.0)?;
                    let fields = s.proc_edit_fields(&view);
                    let locking_allowed = s.db.pref("ProcLockingIsAllowed").map_err(|e| e.to_string())?.as_deref() == Some("1");
                    let sig = super::sig_box::SigBox::shown(&view.sig_shown);
                    let w = ProcEditWindow {
                        view,
                        fields,
                        question: None,
                        answered: vec![],
                        from_set_complete: false,
                        confirm_delete: false,
                        message: Some(msg),
                        error: None,
                        new_from: None,
                        reload_adjustments: false,
                        picker: None,
                        overpaid: None,
                        append: None,
                        locking_allowed,
                        est_pick: None,
                        est: None,
                        sig,
                        append_sig: Default::default(),
                        auto_no: None,
                        med_pick: None,
                        order_text: None,
                    };
                    self.proc_edit = Some(Box::new(w));
                    self.acct_more.quick_window = Some((proc_num, code));
                    return Ok(());
                }
            }
        }
        // All charged: the entry, then ModuleSelected.
        let added = std::mem::take(&mut self.acct_more.quick_added);
        if !added.is_empty() {
            self.session.quick_proc_log(pat, &added).map_err(|e| e.0)?;
        }
        if let Some(v) = self.account.as_mut() {
            v.fill(&mut self.session).map_err(|e| e.to_string())?;
        }
        if let Some(m) = self.acct_more.message.take() {
            return Err(m);
        }
        Ok(())
    }

    /// Allocate Unearned: with unearned money and nothing selected, FormProcSelect opens first.
    pub(super) fn allocate_unearned(&mut self, pat_num: i64, selected: Vec<(i64, i64, i64)>) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let s = &mut self.session;
        // The selected ledger rows: procedures, positive plan debits, unattached positive adjustments.
        let mut targets = vec![];
        for (proc, charge, adj) in selected {
            if proc > 0 {
                targets.push(AllocTarget::Proc(proc));
            }
            if charge > 0 {
                if let Some(c) = s.db.select_one::<cd_model::PayPlanCharge>(charge).map_err(|e| e.to_string())? {
                    if c.charge_type == cd_model::PayPlanChargeType::Debit && c.principal + c.interest > 0.0000001 {
                        targets.push(AllocTarget::PayPlanCharge(charge));
                    }
                }
            }
            if adj > 0 {
                let a = s.db.select_one::<cd_model::Adjustment>(adj).map_err(|e| e.to_string())?;
                if a.is_some_and(|a| a.adj_amt > 0.0 && a.proc_num == 0) {
                    targets.push(AllocTarget::Adj(adj));
                }
            }
        }
        let unearned = s.account_unearned(pat_num).map_err(|e| e.0)?;
        if unearned > 0.0000001 && targets.is_empty() {
            let calc = CreditCalc::AllocatedOnly;
            let rigorous: i64 = s.db.pref("RigorousAdjustments").map_err(|e| e.to_string())?.and_then(|v| v.parse().ok()).unwrap_or(0);
            let calc = if rigorous == cd_core::adjust::RIGOROUS_DONT_ENFORCE { CreditCalc::IncludeAll } else { calc };
            let (columns, rows) = s.allocate_picker(pat_num, calc).map_err(|e| e.0)?;
            self.acct_more.alloc = Some(AllocPicker { pat_num, calc, columns, rows, selected: vec![] });
            return Ok(());
        }
        self.allocate_open_payment(pat_num, &targets)
    }

    fn allocate_open_payment(&mut self, pat_num: i64, targets: &[AllocTarget]) -> Outcome<()> {
        let form = self.session.allocate_unearned_payment(pat_num, targets).map_err(|e| e.0)?;
        let w = super::payment::PaymentWindow::new(&mut self.session, form).map_err(|e| e.to_string())?;
        self.payment = Some(Box::new(w));
        Ok(())
    }

    /// The windows of this part of the module, each frame.
    pub(super) fn show_acct_more(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // A quick procedure's Edit Procedure window closed: Cancel deletes it, then the queue goes on.
        if self.proc_edit.is_none() {
            if let Some((proc_num, code)) = self.acct_more.quick_window.take() {
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                if self.session.quick_proc_closed(proc_num).map_err(|e| e.0)? {
                    self.acct_more.quick_added.push(code);
                }
                self.quick_procs_next()?;
            }
        }
        self.show_installment(ctx)?;
        self.show_alloc_picker(ctx)?;
        Ok(())
    }

    fn show_installment(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(e) = &mut self.acct_more.installment else { return Ok(()) };
        let mut save = false;
        let mut delete = false;
        let mut cancel = false;
        let mut confirm_yes = false;
        let mut confirm_no = false;
        egui::Modal::new(egui::Id::unique("installment_plan")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new("Installment Plan").strong().size(15.0));
            egui::Grid::new("inst_grid").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Date of Agreement");
                ui.add(TextEdit::singleline(&mut e.date_agreement).desired_width(90.0));
                ui.end_row();
                ui.label("Date of First Payment");
                ui.add(TextEdit::singleline(&mut e.date_first_pay).desired_width(90.0));
                ui.end_row();
                ui.label("Monthly Payment");
                ui.add(TextEdit::singleline(&mut e.monthly_payment).desired_width(90.0));
                ui.end_row();
                ui.label("APR");
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut e.apr).desired_width(47.0));
                    ui.label("(for example 0 or 18)");
                });
                ui.end_row();
                ui.label("Note");
                ui.add(TextEdit::multiline(&mut e.note).desired_rows(4).desired_width(220.0));
                ui.end_row();
            });
            if let Some(m) = &self.acct_more.inst_error {
                ui.colored_label(Color32::DARK_RED, m);
            }
            if self.acct_more.inst_confirm_delete {
                ui.label("Are you sure you would like to delete this installment plan?");
                ui.horizontal(|ui| {
                    confirm_yes = ui.button("Yes").clicked();
                    confirm_no = ui.button("No").clicked();
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                delete = ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        let e = e.clone();
        let mut close = cancel;
        if confirm_no {
            self.acct_more.inst_confirm_delete = false;
        }
        if delete {
            if e.is_new {
                close = true;
            } else {
                self.acct_more.inst_confirm_delete = true;
            }
        }
        if confirm_yes {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            self.session.installment_plan_delete(&e).map_err(|e| e.0)?;
            close = true;
        }
        if save {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            match self.session.installment_plan_save(&e) {
                Ok(()) => close = true,
                Err(m) => self.acct_more.inst_error = Some(m.0),
            }
        }
        if close {
            self.acct_more.installment = None;
            self.acct_more.inst_confirm_delete = false;
            self.acct_more.inst_error = None;
            // ModuleSelected.
            if let Some(v) = self.account.as_mut() {
                v.fill(&mut self.session).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    fn show_alloc_picker(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(p) = &mut self.acct_more.alloc else { return Ok(()) };
        let mut ok = false;
        let mut cancel = false;
        let mut calc = p.calc;
        let mut error = None;
        egui::Modal::new(egui::Id::unique("alloc_proc_select")).show(ctx, |ui| {
            ui.set_width(660.0);
            ui.label(RichText::new("Select Procedure").strong().size(15.0));
            ui.horizontal(|ui| {
                ui.label("Credit filter");
                ui.radio_value(&mut calc, CreditCalc::IncludeAll, "Include all credits");
                ui.radio_value(&mut calc, CreditCalc::AllocatedOnly, "Only allocated credits");
                ui.radio_value(&mut calc, CreditCalc::ExcludeAll, "Exclude all credits");
            });
            let cols: Vec<(&str, f32)> = p.columns.iter().map(|(n, w)| (n.as_str(), *w)).collect();
            let mut g = Grid::new("Procedures", &cols);
            for r in &p.rows {
                g.add(cd_core::grid::cells(r.cells.clone()));
            }
            ui.allocate_ui(vec2(660.0, 360.0), |ui| {
                let sel = p.selected.clone();
                let r = widgets::grid_with(ui, "alloc_select_grid", &g, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    if ui.input(|x| x.modifiers.command) {
                        match p.selected.iter().position(|x| *x == i) {
                            Some(k) => {
                                p.selected.remove(k);
                            }
                            None => p.selected.push(i),
                        }
                    } else {
                        p.selected = vec![i];
                    }
                }
                if let Some(i) = r.double_clicked {
                    p.selected = vec![i];
                    ok = true;
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    ok |= ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if calc != p.calc {
            match self.session.allocate_picker(p.pat_num, calc) {
                Ok((columns, rows)) => {
                    p.calc = calc;
                    p.columns = columns;
                    p.rows = rows;
                    p.selected.clear();
                }
                Err(e) => error = Some(e.0),
            }
        }
        if let Some(e) = error {
            return Err(e);
        }
        if cancel {
            self.acct_more.alloc = None;
            return Ok(());
        }
        if !ok {
            return Ok(());
        }
        if p.selected.is_empty() {
            return Err("Please select an item first.".into());
        }
        let mut sel = p.selected.clone();
        sel.sort_unstable();
        let targets: Vec<AllocTarget> = sel.iter().map(|&i| p.rows[i].target).collect();
        let pat_num = p.pat_num;
        self.acct_more.alloc = None;
        self.allocate_open_payment(pat_num, &targets)
    }
}

/// The Quick Procs toolbar part: the button (or the typed box) and its drop-down of quick charge items. Returns
/// (clicked, item codes picked, typed codes entered).
pub(super) fn quick_procs_toolbar(ui: &mut egui::Ui, s: &mut Session, text: &mut Option<String>) -> (bool, Option<String>, Option<String>) {
    let mut clicked = false;
    let mut picked = None;
    let mut typed = None;
    match text {
        Some(t) => {
            let r = ui.add(TextEdit::singleline(t).desired_width(70.0).hint_text("code"));
            r.request_focus();
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if !t.trim().is_empty() {
                    typed = Some(t.trim().to_string());
                }
                *text = None;
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) || r.clicked_elsewhere() {
                *text = None;
            }
        }
        None => {
            clicked = ui.add(Button::new("Quick Procs").small()).clicked();
        }
    }
    ui.menu_button(RichText::new("v").small(), |ui| {
        let items = s.quick_proc_items().unwrap_or_default();
        if items.is_empty() {
            let _ = ui.button("No quick charge procedures defined. Go to Setup | Definitions to add.");
        }
        for (name, codes) in items {
            if ui.button(name).clicked() {
                picked = Some(codes);
                ui.close();
            }
        }
    });
    (clicked, picked, typed)
}
