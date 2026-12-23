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
        };
        w.fill(s)?;
        Ok(w)
    }

    fn fill(&mut self, s: &mut Session) -> cd_core::Result<()> {
        self.charge_rows = s.payment_charge_rows(&self.form, self.show_all)?;
        self.split_rows = s.payment_split_rows(&self.form)?;
        self.sel_charges.clear();
        self.sel_splits.clear();
        Ok(())
    }

    /// The selected charges, or all shown when none are (GetAccountEntriesFromGrid).
    fn charges_for_pay(&self) -> Vec<usize> {
        if self.sel_charges.is_empty() {
            self.charge_rows.iter().map(|r| r.0).collect()
        } else {
            self.sel_charges.iter().map(|&i| self.charge_rows[i].0).collect()
        }
    }

    /// True when the window closed.
    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) -> Result<bool, String> {
        if let Some(q) = self.question {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("pay_question")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(q.text());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Yes").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                    if ui.add(Button::new("No").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(false);
                    }
                });
            });
            return match answer {
                None => Ok(false),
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
                    });
                    ui.add_enabled(false, egui::Checkbox::new(&mut false, "None")).on_disabled_hover_text(format!("Income transfers. {NOT_BUILT}"));
                    ui.label(RichText::new("Payment Type").strong());
                    egui::ScrollArea::vertical().id_salt("pay_types").max_height(140.0).show(ui, |ui| {
                        for (i, d) in self.form.pay_types.iter().enumerate() {
                            if ui.add_enabled(editable, egui::Button::selectable(self.input.pay_type == Some(i), &d.item_name)).clicked() {
                                self.input.pay_type = Some(i);
                            }
                        }
                    });
                    let l = ui.label("Note");
                    ui.add_enabled(editable, TextEdit::multiline(&mut self.input.note).desired_rows(4).desired_width(320.0)).labelled_by(l.id);
                    ui.horizontal(|ui| {
                        for b in ["Add Card", "X-Charge", "PayConnect", "PaySimple", "Recurring", "Print Receipt"] {
                            ui.add_enabled(false, Button::new(b).small()).on_disabled_hover_text(NOT_BUILT);
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Outstanding Charges").strong());
                        if ui.checkbox(&mut self.show_all, "Show All").changed() {
                            refill = true;
                        }
                        ui.add_enabled(false, Button::new("Group By").small()).on_disabled_hover_text(NOT_BUILT);
                    });
                    let mut g = cd_core::grid::Grid::new("", &[("Date", 65.0), ("Patient", 140.0), ("Prov", 45.0), ("Code", 55.0), ("Tth", 30.0), ("Type", 170.0), ("AmtOrig", 65.0), ("AmtEnd", 65.0)]);
                    for (_, cells) in &self.charge_rows {
                        g.add(cd_core::grid::cells(cells.clone()));
                    }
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
                    let total: f64 = if self.sel_charges.is_empty() { self.charge_rows.iter().map(|r| self.form.entries[r.0].amount_end).sum() } else { self.sel_charges.iter().map(|&i| self.form.entries[self.charge_rows[i].0].amount_end).sum() };
                    ui.horizontal(|ui| {
                        pay = ui.add_enabled(editable, Button::new("Pay").min_size(vec2(75.0, 24.0))).on_hover_text("Splits for the selected charges, or all when none are selected").clicked();
                        partial = ui.add_enabled(editable && !self.sel_charges.is_empty(), Button::new("Add Partial").min_size(vec2(85.0, 24.0))).clicked();
                        ui.label(format!("Total: {}", cd_core::account::f2(total)));
                    });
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
                        if r.double_clicked.is_some() {
                            self.error = Some(format!("Editing a split (Pay Split window). {NOT_BUILT}"));
                        }
                    });
                    let split_total: f64 = self.form.splits.iter().map(|s| s.split_amt).sum();
                    ui.horizontal(|ui| {
                        ui.add_enabled(false, Button::new("Add Manual").min_size(vec2(85.0, 24.0))).on_disabled_hover_text(NOT_BUILT);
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
        if refill {
            self.fill(s).map_err(|e| e.to_string())?;
        }
        if pay {
            let charges = self.charges_for_pay();
            s.payment_pay(&mut self.form, &charges, &self.input.amount).map_err(|e| e.to_string())?;
            self.fill(s).map_err(|e| e.to_string())?;
        }
        if partial {
            let charges: Vec<usize> = self.sel_charges.iter().map(|&i| self.charge_rows[i].0).collect();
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
