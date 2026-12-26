//! The Payment window (FormPayment in 24.3): the payment's fields, the family's Outstanding Charges, the Current
//! Payment Splits, Pay and Add Partial, deleting splits, Save, Delete and Cancel. Credit cards, income transfers,
//! manual splits, grouping and the filters are not built yet and say so.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::format::short_date;
use cd_core::payment::{PayInput, PayQuestion, PaySave, PaymentForm};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

const NOT_BUILT: &str = "Not built yet in this program.";

/// The Payment button's "Please enter an amount" box.
pub(super) struct PayAmountBox {
    pub pat_num: i64,
    pub amount: String,
    pub prefer: bool,
    pub family_size: usize,
    pub pay_first: Vec<cd_core::payment::PayFirst>,
    pub error: Option<String>,
}

pub(super) struct PaymentWindow {
    pub form: PaymentForm,
    pub input: PayInput,
    pub show_all: bool,
    pub charge_rows: Vec<(usize, Vec<String>)>,
    /// The Treat Plan tab (PrePayAllowedForTpProcs): shown, chosen, and its rows.
    pub tp_allowed: bool,
    pub tp_tab: bool,
    pub tp_rows: Vec<(usize, Vec<String>)>,
    pub split_rows: Vec<(usize, Vec<String>, bool)>,
    pub sel_charges: Vec<usize>,
    pub sel_splits: Vec<usize>,
    pub question: Option<PayQuestion>,
    pub answered: Vec<PayQuestion>,
    pub confirm_delete: bool,
    /// Add Partial's amount box: (charges, amount text).
    pub partial: Option<(Vec<usize>, String)>,
    /// "One or more Outstanding Charges will be negative.  Continue?"
    pub partial_over: Option<(Vec<usize>, f64)>,
    pub error: Option<String>,
    /// The Pay Split window, and which split it edits (None for Add Manual).
    pub split: Option<(SplitWindow, Option<usize>)>,
    /// FormPayPlanSelect with None, asked by Save (PayQuestion::ChoosePlan).
    pub plan_pick: Option<super::pay_plan_pick::PlanPick>,
    /// Transfer mode's Outstanding Charges rows (grouped by patient and provider).
    pub transfer_rows: Vec<(Vec<usize>, Vec<String>)>,
    /// comboGroupBy: 0 None, 1 Provider, 2 Clinic and Provider; and the grouped rows (entry indices, cells).
    pub group_by: usize,
    pub group_rows: Vec<(Vec<usize>, Vec<String>)>,
    /// "Performing a transfer will overwrite all Current Payment Splits.  Continue?"
    pub confirm_transfer: bool,
    /// The transfer's errors and warnings (MsgBoxCopyPaste), one at a time.
    pub notices: Vec<String>,
    /// "Change clinic for all splits?" after comboClinic changed (the clinic chosen).
    pub clinic_q: Option<i64>,
}

/// FormPaySplitEdit.
pub(super) struct SplitWindow {
    pub edit: cd_core::paysplit_edit::SplitEdit,
    pub amount: String,
    pub date: String,
    pub question: Option<cd_core::paysplit_edit::SplitQuestion>,
    pub answered: Vec<cd_core::paysplit_edit::SplitQuestion>,
    pub confirm_delete: bool,
    pub picker: Option<(cd_core::adjust::ProcPicker, Option<usize>)>,
    pub error: Option<String>,
    /// FormPayPlanSelect for "Attached to Payment Plan" with several plans.
    pub plan_pick: Option<super::pay_plan_pick::PlanPick>,
    /// "Is from another family" was checked: Select Patient picks the patient (the payment window waits).
    pub pick_requested: bool,
    /// FormAdjustSelect for the adjustment's Attach: (adjustment, Amt Orig, Amt Avail) rows and the selected one.
    pub adj_pick: Option<(Vec<(cd_model::Adjustment, f64, f64)>, Option<usize>)>,
}

impl PaymentWindow {
    pub fn new(s: &mut Session, form: PaymentForm) -> cd_core::Result<PaymentWindow> {
        let input = PayInput {
            date: short_date(form.payment.pay_date),
            amount: cd_core::account::f2(form.payment.pay_amt),
            check_num: form.payment.check_num.clone(),
            bank_branch: form.payment.bank_branch.clone(),
            note: form.payment.pay_note.replace("\r\n", "\n"),
            pay_type: form.pay_type,
        };
        let mut w = PaymentWindow {
            form,
            input,
            show_all: false,
            charge_rows: vec![],
            split_rows: vec![],
            sel_charges: vec![],
            sel_splits: vec![],
            question: None,
            answered: vec![],
            confirm_delete: false,
            partial: None,
            partial_over: None,
            error: None,
            split: None,
            plan_pick: None,
            transfer_rows: vec![],
            group_by: 0,
            group_rows: vec![],
            confirm_transfer: false,
            clinic_q: None,
            notices: vec![],
            tp_allowed: false,
            tp_tab: false,
            tp_rows: vec![],
        };
        w.tp_allowed = s.prepay_tp_allowed()?;
        w.fill(s)?;
        Ok(w)
    }

    fn fill(&mut self, s: &mut Session) -> cd_core::Result<()> {
        self.charge_rows = s.payment_charge_rows(&self.form, self.show_all)?;
        self.tp_rows = if self.tp_allowed { s.payment_tp_rows(&self.form)? } else { vec![] };
        self.transfer_rows = if self.form.transfer { s.payment_transfer_rows(&self.form, self.show_all)? } else { vec![] };
        self.group_rows = if self.grouped() { s.payment_group_rows(&self.form, self.show_all, self.group_by == 2, self.form.transfer)? } else { vec![] };
        self.split_rows = s.payment_split_rows(&self.form)?;
        self.sel_charges.clear();
        self.sel_splits.clear();
        Ok(())
    }

    /// butPay_Click in transfer mode (after the overwrite question).
    fn transfer(&mut self, s: &mut Session) -> Result<(), String> {
        let msgs = s.payment_transfer(&mut self.form).map_err(|e| e.to_string())?;
        self.notices.extend(msgs);
        self.fill(s).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The selected charges, or all shown when none are (GetAccountEntriesFromGrid).
    /// The rows of the charges tab showing: Outstanding Charges or Treat Plan.
    fn rows(&self) -> &Vec<(usize, Vec<String>)> {
        if self.tp_tab { &self.tp_rows } else { &self.charge_rows }
    }

    /// Grouping applies to the Outstanding Charges tab only.
    fn grouped(&self) -> bool {
        self.group_by > 0 && !self.tp_tab && !self.form.transfer
    }

    fn charges_for_pay(&self) -> Vec<usize> {
        if self.grouped() {
            let rows: Vec<&(Vec<usize>, Vec<String>)> = if self.sel_charges.is_empty() { self.group_rows.iter().collect() } else { self.sel_charges.iter().map(|&i| &self.group_rows[i]).collect() };
            return rows.into_iter().flat_map(|r| r.0.iter().copied()).collect();
        }
        if self.sel_charges.is_empty() {
            self.rows().iter().map(|r| r.0).collect()
        } else {
            self.sel_charges.iter().map(|&i| self.rows()[i].0).collect()
        }
    }

    /// True when the window closed.
    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) -> Result<bool, String> {
        if self.split.is_some() {
            return self.show_split(ctx, s).map(|_| false);
        }
        if let Some(pick) = &mut self.plan_pick {
            // FormPayPlanSelect with None: the plan (or none) for the one split; Cancel stops the save.
            match pick.show(ctx) {
                None => return Ok(false),
                Some(super::pay_plan_pick::PlanPickAnswer::Cancel) => {
                    self.plan_pick = None;
                    self.answered.clear();
                    return Ok(false);
                }
                Some(super::pay_plan_pick::PlanPickAnswer::Picked(n)) => {
                    self.plan_pick = None;
                    self.answered.push(PayQuestion::PlanPicked(n));
                    return self.save(s);
                }
            }
        }
        if !self.notices.is_empty() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("pay_notice")).show(ctx, |ui| {
                ui.set_width(460.0);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    ui.label(&self.notices[0]);
                });
                ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
            });
            if ok {
                self.notices.remove(0);
            }
            return Ok(false);
        }
        if self.confirm_transfer {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("pay_transfer_q")).show(ctx, |ui| {
                ui.label("Performing a transfer will overwrite all Current Payment Splits.  Continue?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                self.confirm_transfer = false;
                if yes {
                    self.transfer(s)?;
                }
            }
            return Ok(false);
        }
        if let Some(clinic) = self.clinic_q {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("pay_clinic_q")).show(ctx, |ui| {
                ui.label("Change clinic for all splits?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                self.clinic_q = None;
                if yes {
                    s.payment_clinic_change(&mut self.form, clinic, Some(true)).map_err(|e| e.to_string())?;
                    self.fill(s).map_err(|e| e.to_string())?;
                }
            }
            return Ok(false);
        }
        if let Some(q) = self.question {
            let mut answer = None;
            let mut cancel = false;
            let three = q == PayQuestion::DynamicOverpaid;
            egui::Modal::new(egui::Id::unique("pay_question")).show(ctx, |ui| {
                ui.set_width(380.0);
                if three {
                    ui.strong("Payment Plan Overpayment Detected");
                }
                ui.label(q.text().replace("\r\n", "\n"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Yes").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                    if ui.add(Button::new("No").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(false);
                    }
                    if three && ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        cancel = true;
                    }
                });
            });
            if cancel {
                // Cancel returns to the Payment window.
                self.question = None;
                self.answered.clear();
                return Ok(false);
            }
            return match answer {
                None => Ok(false),
                Some(false) if q == PayQuestion::DynamicOverpaid => {
                    // No makes a prepayment.
                    self.question = None;
                    self.answered.push(PayQuestion::DynamicOverpaidPrepay);
                    self.save(s)
                }
                Some(false) if q == PayQuestion::AllocateFamily => {
                    // No: one split for the patient.
                    self.question = None;
                    self.answered.push(PayQuestion::AllocateFamilyDeclined);
                    self.save(s)
                }
                Some(false) => {
                    self.question = None;
                    self.answered.clear();
                    Ok(false)
                }
                Some(true) => {
                    self.question = None;
                    self.answered.push(q);
                    self.save(s)
                }
            };
        }
        if self.confirm_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("pay_delete")).show(ctx, |ui| {
                ui.label("This will delete the entire payment and all splits.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(false);
                    }
                });
            });
            return match answer {
                None => Ok(false),
                Some(false) => {
                    self.confirm_delete = false;
                    Ok(false)
                }
                Some(true) => {
                    self.confirm_delete = false;
                    match s.payment_delete(&self.form) {
                        Ok(()) => Ok(true),
                        Err(e) => {
                            self.error = Some(e.0);
                            Ok(false)
                        }
                    }
                }
            };
        }
        if let Some((charges, text)) = &mut self.partial {
            let mut ok = false;
            let mut cancel = false;
            egui::Modal::new(egui::Id::unique("pay_partial")).show(ctx, |ui| {
                ui.label("Amount");
                ui.add(TextEdit::singleline(text).desired_width(100.0));
                ui.horizontal(|ui| {
                    ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
            if cancel {
                self.partial = None;
            } else if ok {
                let Ok(amount) = text.trim().replace(',', "").parse::<f64>() else {
                    self.error = Some("Please fix data entry errors first.".into());
                    return Ok(false);
                };
                let charges = charges.clone();
                self.partial = None;
                let total: f64 = charges.iter().map(|&i| self.form.entries[i].amount_end).sum();
                if total < amount {
                    self.partial_over = Some((charges, amount));
                } else {
                    s.payment_partial(&mut self.form, &charges, amount).map_err(|e| e.to_string())?;
                    self.fill(s).map_err(|e| e.to_string())?;
                }
            }
            return Ok(false);
        }
        if let Some((charges, amount)) = self.partial_over.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("pay_partial_over")).show(ctx, |ui| {
                ui.label(RichText::new("Overpaid Charge Warning").strong());
                ui.label("One or more Outstanding Charges will be negative.  Continue?");
                ui.horizontal(|ui| {
                    if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                self.partial_over = None;
                if yes {
                    s.payment_partial(&mut self.form, &charges, amount).map_err(|e| e.to_string())?;
                    self.fill(s).map_err(|e| e.to_string())?;
                }
            }
            return Ok(false);
        }
        let mut save = false;
        let mut cancel = false;
        let mut delete_payment = false;
        let mut pay = false;
        let mut partial = false;
        let mut delete_splits = false;
        let mut delete_all = false;
        let mut refill = false;
        let mut open_split: Option<Option<usize>> = None;
        let mut toggle_transfer: Option<bool> = None;
        let mut clinic_changed: Option<i64> = None;
        let mut type_clicked = false;
        let editable = self.form.can_edit;
        egui::Modal::new(egui::Id::unique("payment")).show(ctx, |ui| {
            ui.set_width(1100.0);
            ui.label(RichText::new("Payment").strong().size(15.0));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    egui::Grid::new("pay_fields").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Paid By");
                        ui.label(&self.form.paid_by);
                        ui.end_row();
                        ui.label("Entry Date");
                        ui.label(&self.form.date_entry);
                        ui.end_row();
                        ui.label("Payment Date");
                        ui.add_enabled(editable, TextEdit::singleline(&mut self.input.date).desired_width(90.0));
                        ui.end_row();
                        ui.label("Amount");
                        ui.add_enabled(editable && self.form.deposit.is_none(), TextEdit::singleline(&mut self.input.amount).desired_width(90.0));
                        ui.end_row();
                        ui.label("Check #");
                        ui.add_enabled(editable, TextEdit::singleline(&mut self.input.check_num).desired_width(140.0));
                        ui.end_row();
                        ui.label("Bank-Branch");
                        ui.add_enabled(editable, TextEdit::singleline(&mut self.input.bank_branch).desired_width(140.0));
                        ui.end_row();
                        if let Some(d) = &self.form.deposit {
                            ui.label("Deposit");
                            ui.label(d);
                            ui.end_row();
                        }
                        // The linked accounting entry (Setup > Accounting > Automatic Payment Entries).
                        if let Some(t) = &self.form.deposit_text {
                            ui.label("Pay into Account");
                            ui.label(t);
                            ui.end_row();
                        } else if let Some(list) = &self.form.deposit_accounts {
                            ui.label("Pay into Account");
                            let cur = self.form.deposit_sel.and_then(|i| list.get(i)).map(|x| x.1.clone()).unwrap_or_default();
                            let mut sel = self.form.deposit_sel;
                            egui::ComboBox::from_id_salt("pay_deposit_acct").selected_text(cur).show_ui(ui, |ui| {
                                for (i, (_, d)) in list.iter().enumerate() {
                                    ui.selectable_value(&mut sel, Some(i), d);
                                }
                            });
                            self.form.deposit_sel = sel;
                            ui.end_row();
                        }
                        // comboClinic (clinics on).
                        if let Some(list) = self.form.clinics.clone() {
                            ui.label("Clinic");
                            let cur = list.iter().find(|c| c.0 == self.form.payment.clinic_num).map(|c| c.1.clone()).unwrap_or_default();
                            let mut sel = self.form.payment.clinic_num;
                            ui.add_enabled_ui(editable, |ui| {
                                egui::ComboBox::from_id_salt("pay_clinic").selected_text(cur).show_ui(ui, |ui| {
                                    for (n, a) in &list {
                                        ui.selectable_value(&mut sel, *n, a);
                                    }
                                });
                            });
                            if sel != self.form.payment.clinic_num {
                                clinic_changed = Some(sel);
                            }
                            ui.end_row();
                        }
                    });
                    let mut none = self.form.transfer;
                    if ui.add_enabled(editable && self.form.transfer_enabled, egui::Checkbox::new(&mut none, "None")).on_hover_text("An income transfer: no payment type").changed() {
                        toggle_transfer = Some(none);
                    }
                    if !self.form.transfer {
                        ui.label(RichText::new("Payment Type").strong());
                        egui::ScrollArea::vertical().id_salt("pay_types").max_height(140.0).show(ui, |ui| {
                            for (i, d) in self.form.pay_types.iter().enumerate() {
                                if ui.add_enabled(editable, egui::Button::selectable(self.input.pay_type == Some(i), &d.item_name)).clicked() {
                                    self.input.pay_type = Some(i);
                                    type_clicked = true;
                                }
                            }
                        });
                    }
                    let l = ui.label("Note");
                    super::spell::note_qp_enabled(ui, editable, &mut self.input.note, super::note_box::NoteOpts::qp(15), |t| t.desired_rows(4).desired_width(320.0)).labelled_by(l.id);
                    ui.horizontal(|ui| {
                        for b in ["Add Card", "X-Charge", "PayConnect", "PaySimple", "Recurring", "Print Receipt"] {
                            ui.add_enabled(false, Button::new(b).small()).on_disabled_hover_text(NOT_BUILT);
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        if self.tp_allowed && !self.form.transfer {
                            // tabControlCharges: Outstanding Charges and Treat Plan.
                            if ui.selectable_label(!self.tp_tab, RichText::new("Outstanding Charges").strong()).clicked() && self.tp_tab {
                                self.tp_tab = false;
                                self.sel_charges.clear();
                            }
                            if ui.selectable_label(self.tp_tab, RichText::new("Treat Plan").strong()).clicked() && !self.tp_tab {
                                self.tp_tab = true;
                                self.sel_charges.clear();
                            }
                        } else {
                            ui.label(RichText::new("Outstanding Charges").strong());
                        }
                        if ui.checkbox(&mut self.show_all, "Show All").changed() {
                            refill = true;
                        }
                        if self.form.transfer {
                            ui.label("Grouped by Provider");
                        } else {
                            let clinics = cd_core::clinics::enabled(&mut s.db).unwrap_or(false);
                            let names = ["None", "Provider", "Clinic and Provider"];
                            let before = self.group_by;
                            ui.add_enabled_ui(!self.tp_tab, |ui| {
                                egui::ComboBox::from_id_salt("pay_group_by").selected_text(names[self.group_by]).width(130.0).show_ui(ui, |ui| {
                                    for (i, n) in names.iter().enumerate().take(if clinics { 3 } else { 2 }) {
                                        ui.selectable_value(&mut self.group_by, i, *n);
                                    }
                                });
                            });
                            if self.group_by != before {
                                refill = true;
                            }
                        }
                    });
                    if self.form.transfer {
                        // Transfer mode: grouped by patient and provider, no selection.
                        let clinic = self.transfer_rows.first().is_some_and(|r| r.1.len() == 5);
                        let cols: Vec<(&str, f32)> = if clinic { vec![("Prov", 70.0), ("Patient", 100.0), ("Clinic", 60.0), ("Codes", 260.0), ("Amt End", 70.0)] } else { vec![("Prov", 70.0), ("Patient", 119.0), ("Codes", 300.0), ("Amt End", 70.0)] };
                        let mut g = cd_core::grid::Grid::new("", &cols);
                        for (_, cells) in &self.transfer_rows {
                            g.add(cd_core::grid::cells(cells.clone()));
                        }
                        ui.allocate_ui(vec2(740.0, 260.0), |ui| {
                            widgets::grid_with(ui, "pay_transfer_charges", &g, |_| false);
                        });
                        let total: f64 = self.transfer_rows.iter().flat_map(|r| r.0.iter()).map(|&i| self.form.transfer_entries[i].amount_end).sum();
                        ui.horizontal(|ui| {
                            pay = ui.add_enabled(editable, Button::new("Transfer").min_size(vec2(75.0, 24.0))).clicked();
                            ui.label(format!("Total: {}", cd_core::account::f2(total)));
                        });
                    }
                    let grouped = self.grouped();
                    let mut g = if grouped {
                        let mut cols: Vec<(&str, f32)> = vec![("Prov", 110.0)];
                        if self.group_by == 2 {
                            cols = vec![("Prov", 100.0), ("Clinic", 60.0)];
                        }
                        cols.push(("Codes", 400.0));
                        cols.push(("Amt End", 70.0));
                        let mut g = cd_core::grid::Grid::new("", &cols);
                        for (_, cells) in &self.group_rows {
                            g.add(cd_core::grid::cells(cells.clone()));
                        }
                        g
                    } else {
                        cd_core::grid::Grid::new("", &[("Date", 65.0), ("Patient", 140.0), ("Prov", 45.0), ("Code", 55.0), ("Tth", 30.0), ("Type", 170.0), ("AmtOrig", 65.0), ("AmtEnd", 65.0)])
                    };
                    if !grouped {
                        for (_, cells) in self.rows() {
                            g.add(cd_core::grid::cells(cells.clone()));
                        }
                    }
                    if !self.form.transfer {
                    ui.allocate_ui(vec2(740.0, 260.0), |ui| {
                        let r = widgets::grid_with(ui, "pay_charges", &g, |i| self.sel_charges.contains(&i));
                        if let Some(i) = r.clicked {
                            if ui.input(|x| x.modifiers.command) {
                                match self.sel_charges.iter().position(|x| *x == i) {
                                    Some(k) => {
                                        self.sel_charges.remove(k);
                                    }
                                    None => self.sel_charges.push(i),
                                }
                            } else {
                                self.sel_charges = vec![i];
                            }
                        }
                    });
                    let total: f64 = if grouped {
                        self.charges_for_pay().iter().map(|&i| self.form.entries[i].amount_end).sum()
                    } else if self.sel_charges.is_empty() {
                        self.rows().iter().map(|r| self.form.entries[r.0].amount_end).sum()
                    } else {
                        self.sel_charges.iter().map(|&i| self.form.entries[self.rows()[i].0].amount_end).sum()
                    };
                    ui.horizontal(|ui| {
                        pay = ui.add_enabled(editable, Button::new("Pay").min_size(vec2(75.0, 24.0))).on_hover_text("Splits for the selected charges, or all when none are selected").clicked();
                        partial = ui.add_enabled(editable && !self.sel_charges.is_empty() && !grouped, Button::new("Add Partial").min_size(vec2(85.0, 24.0))).clicked();
                        ui.label(format!("Total: {}", cd_core::account::f2(total)));
                    });
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("Current Payment Splits").strong());
                    let mut g = cd_core::grid::Grid::new("", &[("Prov", 60.0), ("Patient", 160.0), ("Code", 60.0), ("Type", 300.0), ("Amount", 70.0)]);
                    for (_, cells, red) in &self.split_rows {
                        let row = g.add(cd_core::grid::cells(cells.clone()));
                        if *red {
                            row.cells[3].color = Some(0xFF0000);
                        }
                    }
                    ui.allocate_ui(vec2(740.0, 180.0), |ui| {
                        let r = widgets::grid_with(ui, "pay_splits", &g, |i| self.sel_splits.contains(&i));
                        if let Some(i) = r.clicked {
                            if ui.input(|x| x.modifiers.command) {
                                match self.sel_splits.iter().position(|x| *x == i) {
                                    Some(k) => {
                                        self.sel_splits.remove(k);
                                    }
                                    None => self.sel_splits.push(i),
                                }
                            } else {
                                self.sel_splits = vec![i];
                            }
                        }
                        if let Some(i) = r.double_clicked {
                            open_split = Some(Some(self.split_rows[i].0));
                        }
                    });
                    let split_total: f64 = self.form.splits.iter().map(|s| s.split_amt).sum();
                    ui.horizontal(|ui| {
                        if ui.add_enabled(editable, Button::new("Add Manual").min_size(vec2(85.0, 24.0))).clicked() {
                            open_split = Some(None);
                        }
                        delete_splits = ui.add_enabled(editable && !self.sel_splits.is_empty(), Button::new("Delete Splits").min_size(vec2(90.0, 24.0))).clicked();
                        delete_all = ui.add_enabled(editable && !self.split_rows.is_empty(), Button::new("Delete All").min_size(vec2(80.0, 24.0))).clicked();
                        ui.label(format!("Split Total: {}", cd_core::account::f2(split_total)));
                    });
                });
            });
            if let Some(e) = &self.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                delete_payment = ui.add_enabled(editable && !self.form.is_new, Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add_enabled(editable, Button::new(RichText::new("Save").strong()).fill(widgets::ACCENT.gamma_multiply(0.25)).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        s.db.ensure_connected().map_err(|e| e.to_string())?;
        if let Some(which) = open_split {
            let split = match which {
                Some(i) => {
                    let sp = self.form.splits[i].clone();
                    if sp.date_entry.format("%Y").to_string() != "0001" {
                        if let Err(e) = s.require_dated(cd_model::EnumPermType::PaymentEdit, sp.date_pay, 0, -1.0) {
                            self.error = Some(e.0);
                            return Ok(false);
                        }
                    }
                    sp
                }
                None => cd_model::PaySplit {
                    date_pay: self.form.payment.pay_date,
                    pay_num: self.form.payment.pay_num,
                    prov_num: s.pat_prov_num(self.form.patient.pat_num).map_err(|e| e.to_string())?,
                    clinic_num: self.form.payment.clinic_num,
                    ..Default::default()
                },
            };
            match s.split_edit_open(&self.form, split, which.is_none()) {
                Ok(edit) => {
                    self.split = Some((
                        SplitWindow {
                            amount: cd_core::account::f2(edit.split.split_amt),
                            date: short_date(edit.split.date_pay),
                            edit,
                            question: None,
                            answered: vec![],
                            confirm_delete: false,
                            picker: None,
                            plan_pick: None,
                            pick_requested: false,
                            adj_pick: None,
                            error: None,
                        },
                        which,
                    ));
                }
                Err(e) => self.error = Some(e.0),
            }
            return Ok(false);
        }
        if refill {
            self.fill(s).map_err(|e| e.to_string())?;
        }
        if type_clicked {
            // listPayType_Click: the deposit accounts follow the payment type.
            let t = self.input.pay_type;
            s.payment_deposit_accounts(&mut self.form, t).map_err(|e| e.to_string())?;
        }
        if let Some(c) = clinic_changed {
            if s.payment_clinic_change(&mut self.form, c, None).map_err(|e| e.to_string())?.is_some() {
                self.clinic_q = Some(c);
            }
        }
        if let Some(on) = toggle_transfer {
            s.payment_set_transfer(&mut self.form, on).map_err(|e| e.to_string())?;
            self.fill(s).map_err(|e| e.to_string())?;
        }
        if pay && self.form.transfer {
            if !self.split_rows.is_empty() {
                self.confirm_transfer = true;
            } else {
                self.transfer(s)?;
            }
            return Ok(false);
        }
        if pay {
            let charges = self.charges_for_pay();
            s.payment_pay(&mut self.form, &charges, &self.input.amount).map_err(|e| e.to_string())?;
            self.fill(s).map_err(|e| e.to_string())?;
        }
        if partial {
            let charges: Vec<usize> = self.sel_charges.iter().map(|&i| self.rows()[i].0).collect();
            let total: f64 = charges.iter().map(|&i| self.form.entries[i].amount_end).sum();
            self.partial = Some((charges, cd_core::account::f2(total)));
        }
        if delete_splits || delete_all {
            let which: Vec<usize> = if delete_all { self.split_rows.iter().map(|r| r.0).collect() } else { self.sel_splits.iter().map(|&i| self.split_rows[i].0).collect() };
            if let Some(m) = s.payment_delete_splits(&mut self.form, &which).map_err(|e| e.to_string())? {
                self.error = Some(m);
            }
            self.fill(s).map_err(|e| e.to_string())?;
        }
        if delete_payment {
            if self.form.deposit.is_some() {
                self.error = Some("This payment is attached to a deposit.  Not allowed to delete.".into());
            } else {
                self.confirm_delete = true;
            }
        }
        if cancel {
            s.payment_cancel(&self.form).map_err(|e| e.to_string())?;
            return Ok(true);
        }
        if save {
            self.answered.clear();
            return self.save(s);
        }
        Ok(false)
    }

    fn save(&mut self, s: &mut Session) -> Result<bool, String> {
        match s.payment_save(&mut self.form, &self.input, &self.answered) {
            Ok(PaySave::Saved) => Ok(true),
            Ok(PaySave::Ask(PayQuestion::ChoosePlan)) => match s.payment_plan_choices(&self.form) {
                Ok(rows) => {
                    self.plan_pick = Some(super::pay_plan_pick::PlanPick::new(rows, true));
                    Ok(false)
                }
                Err(e) => {
                    self.error = Some(e.0);
                    Ok(false)
                }
            },
            Ok(PaySave::Ask(q)) => {
                self.question = Some(q);
                Ok(false)
            }
            Err(e) => {
                self.error = Some(e.0);
                Ok(false)
            }
        }
    }
}

impl Main {
    /// The Account module's Payment button: the amount box first.
    pub(super) fn start_payment(&mut self, pat_num: i64, selected_rows: Vec<(i64, i64)>) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let family_size = self.session.family_of(pat_num).map_err(|e| e.to_string())?.len();
        // Selected procedures, and unattached positive adjustments, are paid first (ListAccountEntriesPayFirst).
        let mut pay_first = vec![];
        for (proc, adj) in selected_rows {
            if proc > 0 {
                pay_first.push(cd_core::payment::PayFirst::Proc(proc));
            }
            if adj > 0 {
                let a = self.session.db.select_one::<cd_model::Adjustment>(adj).map_err(|e| e.to_string())?;
                if a.is_some_and(|a| a.adj_amt > 0.0 && a.proc_num == 0) {
                    pay_first.push(cd_core::payment::PayFirst::Adj(adj));
                }
            }
        }
        self.pay_amount = Some(PayAmountBox { pat_num, amount: String::new(), prefer: false, family_size, pay_first, error: None });
        Ok(())
    }

    pub(super) fn edit_payment(&mut self, pay_num: i64, current_pat: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let form = self.session.open_payment(pay_num, current_pat).map_err(|e| e.to_string())?;
        let w = PaymentWindow::new(&mut self.session, form).map_err(|e| e.to_string())?;
        self.payment = Some(Box::new(w));
        Ok(())
    }

    pub(super) fn show_payment(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if let Some(b) = &mut self.pay_amount {
            let mut ok = false;
            let mut cancel = false;
            egui::Modal::new(egui::Id::unique("pay_amount")).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.label("Please enter an amount: ");
                ui.add(TextEdit::singleline(&mut b.amount).desired_width(120.0));
                if b.family_size > 1 {
                    ui.checkbox(&mut b.prefer, " - Prefer this patient");
                }
                if let Some(e) = &b.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
            if cancel {
                self.pay_amount = None;
                return Ok(());
            }
            if !ok {
                return Ok(());
            }
            if b.amount.trim().is_empty() {
                b.error = Some("Please enter a value.".into());
                return Ok(());
            }
            let Ok(amount) = b.amount.trim().replace(',', "").parse::<f64>() else {
                b.error = Some("Please fix data entry errors first.".into());
                return Ok(());
            };
            if b.prefer {
                b.error = Some(format!("Preferring this patient. {NOT_BUILT}"));
                return Ok(());
            }
            let pat = b.pat_num;
            let first = std::mem::take(&mut b.pay_first);
            self.pay_amount = None;
            let form = self.session.new_payment(pat, amount, first).map_err(|e| e.to_string())?;
            let w = PaymentWindow::new(&mut self.session, form).map_err(|e| e.to_string())?;
            self.payment = Some(Box::new(w));
            return Ok(());
        }
        // Hidden while Select Patient picks the split's patient from another family.
        if self.pick_for == Some(super::shell::PickFor::SplitOtherFam) && self.find.is_some() {
            return Ok(());
        }
        if let Some((sw, _)) = self.payment.as_mut().and_then(|w| w.split.as_mut()) {
            if sw.pick_requested {
                sw.pick_requested = false;
                self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
                self.pick_for = Some(super::shell::PickFor::SplitOtherFam);
                return Ok(());
            }
        }
        let Some(w) = &mut self.payment else { return Ok(()) };
        let closed = w.show(ctx, &mut self.session);
        if matches!(closed, Ok(true)) || closed.is_err() {
            if matches!(closed, Ok(true)) {
                self.payment = None;
            }
            self.account = None;
        }
        closed.map(|_| ())
    }
}

impl Main {
    /// Select Patient's pick for "Is from another family" (checkPatOtherFam_Click).
    pub(super) fn split_other_fam_picked(&mut self, pat_num: i64) -> Outcome<()> {
        let Some(w) = &mut self.payment else { return Ok(()) };
        let Some((sw, _)) = &mut w.split else { return Ok(()) };
        self.session.split_other_family(&mut sw.edit, &w.form, Some(pat_num)).map_err(|e| e.to_string())
    }
}

impl PaymentWindow {
    /// The Pay Split window, then the payment window takes the split back (gridSplits_CellDoubleClick, butAddManualSplit_Click).
    fn show_split(&mut self, ctx: &egui::Context, s: &mut Session) -> Result<(), String> {
        let Some((w, which)) = &mut self.split else { return Ok(()) };
        let which = *which;
        let mut outcome: Option<Option<cd_model::PaySplit>> = None;
        let mut cancel = false;
        if let Some((rows, sel)) = &mut w.adj_pick {
            // FormAdjustSelect: the current split's amount, each adjustment's original and available amounts.
            let (mut ok, mut close, mut dbl) = (false, false, false);
            let split_amt = -w.amount.trim().replace(['$', ','], "").parse::<f64>().unwrap_or(0.0);
            egui::Modal::new(egui::Id::unique("split_adj_select")).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new("Select Adjustment").strong().size(15.0));
                ui.label(format!("Current Split: {}", cd_core::format::currency(split_amt)));
                let mut g = cd_core::grid::Grid::new("Adjustments", &[("Date", 70.0), ("Prov", 80.0), ("Amt Orig", 70.0), ("Amt Avail", 70.0)]);
                for (a, orig, avail) in rows.iter() {
                    let prov = s.db.select_one::<cd_model::Provider>(a.prov_num).ok().flatten().map(|p| p.abbr).unwrap_or_default();
                    g.add(cd_core::grid::cells([cd_core::format::short_date(a.adj_date), prov, cd_core::account::f2(*orig), cd_core::account::f2(*avail)]));
                }
                let r = widgets::grid_with_room(ui, "split_adj_grid", &g, 90.0, 420.0, |i| *sel == Some(i));
                if let Some(i) = r.clicked {
                    *sel = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    *sel = Some(i);
                    dbl = true;
                }
                if let Some(i) = *sel {
                    let (_, orig, avail) = &rows[i];
                    ui.label(format!(
                        "Original: {}   Used: {}   Available: {}   End: {}",
                        cd_core::format::currency(*orig),
                        cd_core::format::currency(-(orig - avail)),
                        cd_core::format::currency(*avail),
                        cd_core::format::currency(avail + split_amt)
                    ));
                }
                ui.horizontal(|ui| {
                    ok = ui.button("OK").clicked();
                    close = ui.button("Cancel").clicked();
                });
            });
            if ok && sel.is_none() {
                w.error = Some("Please select an adjustment first or close this window.".into());
            } else if ok || dbl {
                let adj = rows[sel.unwrap()].0.clone();
                w.adj_pick = None;
                s.split_attach_adjust(&mut w.edit, adj, &self.form.splits).map_err(|e| e.to_string())?;
            } else if close {
                w.adj_pick = None;
            }
            return Ok(());
        }
        if let Some((picker, sel)) = &mut w.picker {
            let mut ok = false;
            let mut close = false;
            egui::Modal::new(egui::Id::unique("split_proc_select")).show(ctx, |ui| {
                ui.set_width(640.0);
                ui.label(RichText::new("Select Procedure").strong().size(15.0));
                let mut g = cd_core::grid::Grid::new("Procedures", &picker.columns.iter().map(|(n, w)| (n.as_str(), *w)).collect::<Vec<_>>());
                for r in &picker.rows {
                    g.add(cd_core::grid::cells(r.cells.clone()));
                }
                ui.allocate_ui(vec2(640.0, 340.0), |ui| {
                    let r = widgets::grid(ui, "split_proc_grid", &g, *sel);
                    if let Some(i) = r.clicked {
                        *sel = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        *sel = Some(i);
                        ok = true;
                    }
                });
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    close = ui.button("Cancel").clicked();
                });
            });
            if close {
                w.picker = None;
            } else if ok {
                match *sel {
                    None => w.error = Some("Please select an item first.".into()),
                    Some(i) => {
                        let proc = picker.rows[i].proc.clone();
                        w.picker = None;
                        s.split_attach_proc(&mut w.edit, proc, &self.form.splits).map_err(|e| e.to_string())?;
                    }
                }
            }
            return Ok(());
        }
        if let Some(pick) = &mut w.plan_pick {
            // FormPayPlanSelect: OK attaches that plan; Cancel leaves the box off.
            match pick.show(ctx) {
                None => {}
                Some(super::pay_plan_pick::PlanPickAnswer::Cancel) => w.plan_pick = None,
                Some(super::pay_plan_pick::PlanPickAnswer::Picked(n)) => {
                    w.plan_pick = None;
                    s.split_attach_plan_pick(&mut w.edit, n).map_err(|e| e.to_string())?;
                }
            }
            return Ok(());
        }
        if let Some(q) = w.question {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("split_question")).show(ctx, |ui| {
                ui.label(q.text());
                ui.horizontal(|ui| {
                    let (y, n) = if q == cd_core::paysplit_edit::SplitQuestion::NegativeRemaining { ("OK", "Cancel") } else { ("Yes", "No") };
                    if ui.button(y).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(n).clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => return Ok(()),
                Some(false) => {
                    w.question = None;
                    w.answered.clear();
                    return Ok(());
                }
                Some(true) => {
                    w.question = None;
                    w.answered.push(q);
                    match s.split_save(&mut w.edit, &w.amount, &w.date, &w.answered) {
                        Ok(cd_core::paysplit_edit::SplitSave::Done(x)) => outcome = Some(x),
                        Ok(cd_core::paysplit_edit::SplitSave::Ask(q2)) => w.question = Some(q2),
                        Err(e) => w.error = Some(e.0),
                    }
                }
            }
        } else if w.confirm_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("split_delete")).show(ctx, |ui| {
                ui.label("Delete Item?");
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
                None => return Ok(()),
                Some(false) => w.confirm_delete = false,
                Some(true) => {
                    w.confirm_delete = false;
                    if w.edit.is_new {
                        cancel = true;
                    } else {
                        let desc = s.db.select_one::<cd_model::Def>(self.form.payment.pay_type).map_err(|e| e.to_string())?.map(|d| d.item_name).unwrap_or_else(|| "Income Transfer".into());
                        s.split_delete(&w.edit, &desc).map_err(|e| e.to_string())?;
                        outcome = Some(None);
                    }
                }
            }
        } else {
            let info = s.split_info(&w.edit, &w.amount).map_err(|e| e.to_string())?;
            let mut save = false;
            let mut delete = false;
            let mut attach = false;
            let mut attach_adj = false;
            let mut detach = false;
            let mut plan_click = None;
            let mut other_fam_click: Option<bool> = None;
            let locked = w.edit.locked();
            let e = &mut w.edit;
            egui::Modal::new(egui::Id::unique("split_edit")).show(ctx, |ui| {
                ui.set_width(760.0);
                ui.label(RichText::new("Edit Payment Split").strong().size(15.0));
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(330.0);
                        egui::Grid::new("split_fields").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                            ui.label("Entry Date");
                            ui.label(if e.split.date_entry.format("%Y").to_string() == "0001" { String::new() } else { short_date(e.split.date_entry) });
                            ui.end_row();
                            ui.label("Date");
                            ui.add(TextEdit::singleline(&mut w.date).desired_width(90.0));
                            ui.end_row();
                            ui.label("Amount");
                            ui.add(TextEdit::singleline(&mut w.amount).desired_width(90.0));
                            ui.end_row();
                            ui.label("Provider");
                            let name = if e.split.prov_num == 0 { "None".to_string() } else { e.providers.iter().find(|p| p.prov_num == e.split.prov_num).map_or(String::new(), |p| p.abbr.clone()) };
                            ui.add_enabled_ui(!locked, |ui| {
                                egui::ComboBox::from_id_salt("split_prov").width(140.0).selected_text(name).show_ui(ui, |ui| {
                                    let mut pick = None;
                                    if ui.selectable_label(e.split.prov_num == 0, "None").clicked() {
                                        pick = Some(0);
                                    }
                                    for p in &e.providers {
                                        if ui.selectable_label(e.split.prov_num == p.prov_num, &p.abbr).clicked() {
                                            pick = Some(p.prov_num);
                                        }
                                    }
                                    if let Some(n) = pick {
                                        e.set_provider(n);
                                    }
                                });
                            });
                            ui.end_row();
                            ui.label("Unearned Type");
                            let name = if e.split.unearned_type == 0 { "None".to_string() } else { e.unearned_types.iter().find(|d| d.def_num == e.split.unearned_type).map_or(String::new(), |d| d.item_name.clone()) };
                            let completed = e.proc.as_ref().is_some_and(|p| p.proc_status == cd_model::ProcStat::C) || e.adj.is_some();
                            ui.add_enabled_ui(!completed, |ui| {
                                egui::ComboBox::from_id_salt("split_unearned").width(140.0).selected_text(name).show_ui(ui, |ui| {
                                    let mut pick = None;
                                    if ui.selectable_label(e.split.unearned_type == 0, "None").clicked() {
                                        pick = Some(0);
                                    }
                                    for d in &e.unearned_types {
                                        if ui.selectable_label(e.split.unearned_type == d.def_num, &d.item_name).clicked() {
                                            pick = Some(d.def_num);
                                        }
                                    }
                                    if let Some(n) = pick {
                                        e.set_unearned(n);
                                    }
                                });
                            });
                            ui.end_row();
                        });
                        ui.label(RichText::new("Patient").strong());
                        if e.other_fam {
                            ui.add_enabled(!locked && e.proc.is_none() && e.adj.is_none(), egui::Label::new(&e.other_fam_name));
                        } else {
                            ui.add_enabled_ui(!locked && e.proc.is_none() && e.adj.is_none(), |ui| {
                                for (n, name) in &e.family {
                                    if ui.selectable_label(e.split.pat_num == *n, name).clicked() {
                                        e.split.pat_num = *n;
                                    }
                                }
                            });
                        }
                        let mut other = e.other_fam;
                        if ui.add_enabled(e.proc.is_none() && e.adj.is_none(), egui::Checkbox::new(&mut other, "Is from another family")).changed() {
                            other_fam_click = Some(other);
                        }
                        let mut on_plan = e.split.pay_plan_num != 0;
                        if ui.checkbox(&mut on_plan, "Attached to Payment Plan").changed() {
                            plan_click = Some(on_plan);
                        }
                        if locked && !e.edit_anyway {
                            if ui.button("Edit Anyway").clicked() {
                                e.edit_anyway = true;
                            }
                        }
                    });
                    ui.vertical(|ui| {
                        ui.group(|ui| {
                            ui.set_width(380.0);
                            ui.label(RichText::new("Procedure").strong());
                            ui.horizontal(|ui| {
                                attach = ui.add_enabled(e.proc.is_none() && e.adj.is_none(), Button::new("Attach")).clicked();
                                detach = ui.add_enabled(e.proc.is_some(), Button::new("Detach")).clicked();
                            });
                            egui::Grid::new("split_proc").num_columns(2).show(ui, |ui| {
                                for (l, v) in [("Date", &info.proc_date), ("Provider", &info.proc_prov), ("Tooth", &info.proc_tooth), ("Description", &info.proc_descript), ("Fee", &info.proc_fee), ("Write-off", &info.proc_writeoff), ("Ins Paid", &info.proc_ins_paid), ("Ins Est", &info.proc_ins_est), ("Adjustments", &info.proc_adj), ("Prev Paid", &info.proc_prev_paid), ("Paid Here", &info.proc_paid_here)] {
                                    ui.label(l);
                                    ui.label(v.as_str());
                                    ui.end_row();
                                }
                                ui.label(RichText::new("Remaining").strong());
                                ui.label(RichText::new(&info.proc_remain).strong());
                                ui.end_row();
                            });
                        });
                        ui.group(|ui| {
                            ui.set_width(380.0);
                            ui.label(RichText::new("Adjustment").strong());
                            ui.horizontal(|ui| {
                                attach_adj = ui.add_enabled(e.adj.is_none() && e.proc.is_none(), Button::new("Attach")).clicked();
                                if ui.add_enabled(e.adj.is_some(), Button::new("Detach")).clicked() {
                                    e.adj = None;
                                    e.split.pay_plan_num = 0;
                                    e.split.pay_plan_charge_num = 0;
                                }
                            });
                            if e.adj.is_some() {
                                ui.label(format!("{}  {}  {}  used {}  remaining {}", info.adj_date, info.adj_prov, info.adj_amt, info.adj_prev_used, info.adj_remain));
                            }
                        });
                    });
                });
                if let Some(err) = &w.error {
                    ui.colored_label(Color32::DARK_RED, err);
                }
                ui.horizontal(|ui| {
                    delete = ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).fill(widgets::ACCENT.gamma_multiply(0.25)).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if attach {
                let pat = w.edit.split.pat_num;
                match s.proc_picker_cur(pat, None, &self.form.splits) {
                    Ok(p) => w.picker = Some((p, None)),
                    Err(e) => w.error = Some(e.0),
                }
            }
            if attach_adj {
                match s.split_adjust_choices(&w.edit, &self.form.splits) {
                    Ok(rows) => w.adj_pick = Some((rows, None)),
                    Err(e) => w.error = Some(e.0),
                }
            }
            if detach {
                w.edit.proc = None;
                w.edit.split.pay_plan_num = 0;
                w.edit.split.pay_plan_charge_num = 0;
                s.split_refresh(&mut w.edit, &self.form.splits).map_err(|e| e.to_string())?;
            }
            match other_fam_click {
                // Checked: Select Patient picks the patient; unchecked: back to the family.
                Some(true) => w.pick_requested = true,
                Some(false) => s.split_other_family(&mut w.edit, &self.form, None).map_err(|e| e.to_string())?,
                None => {}
            }
            if let Some(on) = plan_click {
                if on {
                    match s.split_attach_plan(&mut w.edit) {
                        Ok(cd_core::paysplit_edit::AttachPlan::Choose(rows)) => w.plan_pick = Some(super::pay_plan_pick::PlanPick::new(rows, false)),
                        Ok(_) => {}
                        Err(e) => w.error = Some(e.0),
                    }
                } else {
                    w.edit.split.pay_plan_num = 0;
                    w.edit.split.pay_plan_charge_num = 0;
                }
            }
            if delete {
                w.confirm_delete = true;
            }
            if save {
                w.answered.clear();
                match s.split_save(&mut w.edit, &w.amount, &w.date, &w.answered) {
                    Ok(cd_core::paysplit_edit::SplitSave::Done(x)) => outcome = Some(x),
                    Ok(cd_core::paysplit_edit::SplitSave::Ask(q)) => w.question = Some(q),
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        if cancel {
            self.split = None;
            return Ok(());
        }
        let Some(result) = outcome else { return Ok(()) };
        self.split = None;
        match which {
            None => {
                // Add Manual: the new split joins the payment.
                if let Some(sp) = result {
                    self.form.splits.push(sp);
                    s.payment_reinit(&mut self.form, false).map_err(|e| e.to_string())?;
                }
            }
            Some(i) => {
                // The old split goes (without its own deleted entry); the edited one takes its place.
                let old = self.form.splits.remove(i);
                let _ = old;
                s.payment_reinit(&mut self.form, true).map_err(|e| e.to_string())?;
                if let Some(sp) = result {
                    self.form.splits.push(sp);
                    s.payment_reinit(&mut self.form, false).map_err(|e| e.to_string())?;
                }
            }
        }
        self.fill(s).map_err(|e| e.to_string())
    }
}
