//! Manage > Deposits: the deposit list (FormDeposits) and the deposit window (FormDepositEdit).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::deposits::{DepositFields, DepositView};
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

#[derive(Default)]
pub(super) struct DepositsState {
    pub rows: Vec<(cd_model::Deposit, Vec<String>)>,
    pub selected: Option<usize>,
    pub edit: Option<(DepositView, DepositFields)>,
    pub question: Option<String>,
    pub confirm_delete: bool,
    pub error: Option<String>,
    /// The amount and check number searches (rows that match show bold and red).
    pub search_amount: String,
    pub search_check: String,
}

impl Main {
    pub(super) fn open_deposits(&mut self) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match self.session.deposit_list() {
            Ok(rows) => self.deposits = Some(Box::new(DepositsState { rows, ..Default::default() })),
            Err(e) => self.info = Some(e.0),
        }
        Ok(())
    }

    pub(super) fn show_deposits(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(d) = &mut self.deposits else { return Ok(()) };
        let s = &mut self.session;
        if d.edit.is_some() {
            return show_edit(s, d, ctx);
        }
        let (mut close, mut add) = (false, false);
        let mut open: Option<usize> = None;
        egui::Modal::new(egui::Id::unique("deposits")).show(ctx, |ui| {
            ui.set_min_width(260.0);
            ui.label(RichText::new("Deposit Slips").strong().size(15.0));
            let mut g = cd_core::grid::Grid::new("Deposit Slips", &[("Date", 80.0), ("Amount", 90.0)]);
            for (_, cells) in &d.rows {
                g.add(cd_core::grid::cells(cells.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(240.0, 380.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "deposit_rows", &g, d.selected);
            if let Some(i) = r.clicked {
                d.selected = Some(i);
            }
            if let Some(i) = r.double_clicked {
                open = Some(i);
            }
            if let Some(e) = &d.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if add {
            d.error = None;
            match s.deposit_new() {
                Ok(e) => d.edit = Some(e),
                Err(e) => d.error = Some(e.0),
            }
        }
        if let Some(i) = open {
            d.error = None;
            let num = d.rows[i].0.deposit_num;
            match s.deposit_open(num) {
                Ok(e) => d.edit = Some(e),
                Err(e) => d.error = Some(e.0),
            }
        }
        if close {
            self.deposits = None;
        }
        Ok(())
    }
}

fn show_edit(s: &mut cd_core::Session, d: &mut DepositsState, ctx: &egui::Context) -> Outcome<()> {
    let Some((v, f)) = &mut d.edit else { return Ok(()) };
    let mut done = false;
    if let Some(q) = d.question.clone() {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("deposit_q")).show(ctx, |ui| {
            ui.label(&q);
            ui.horizontal(|ui| {
                if ui.button("Yes").clicked() {
                    answer = Some(true);
                }
                if ui.button("No").clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            None => {}
            Some(false) => d.question = None,
            Some(true) => {
                d.question = None;
                match s.deposit_save(v, f, true) {
                    Ok(_) => done = true,
                    Err(e) => d.error = Some(e.0),
                }
            }
        }
        if done {
            d.edit = None;
            d.rows = s.deposit_list().unwrap_or_default();
        }
        return Ok(());
    }
    if d.confirm_delete {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("deposit_del")).show(ctx, |ui| {
            ui.label("Delete?");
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
            None => {}
            Some(false) => d.confirm_delete = false,
            Some(true) => {
                d.confirm_delete = false;
                match s.deposit_delete(v) {
                    Ok(()) => {
                        d.edit = None;
                        d.rows = s.deposit_list().unwrap_or_default();
                    }
                    Err(e) => d.error = Some(e.0),
                }
            }
        }
        return Ok(());
    }
    let (mut save, mut cancel, mut delete, mut refresh) = (false, false, false, false);
    egui::Modal::new(egui::Id::unique("deposit_edit")).show(ctx, |ui| {
        ui.set_min_width(1000.0);
        ui.label(RichText::new("Edit Deposit Slip").strong().size(15.0));
        ui.horizontal_top(|ui| {
            // Left: the deposit's boxes, and for a new deposit what to look for.
            ui.vertical(|ui| {
                ui.set_width(300.0);
                egui::Grid::new("deposit_fields").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Date");
                    ui.add(TextEdit::singleline(&mut f.date).desired_width(100.0));
                    ui.end_row();
                    ui.label("Bank Account Info");
                    ui.add(TextEdit::multiline(&mut f.bank).desired_width(180.0).desired_rows(2));
                    ui.end_row();
                    ui.label("Memo");
                    ui.add(TextEdit::multiline(&mut f.memo).desired_width(180.0).desired_rows(2));
                    ui.end_row();
                    ui.label("Batch #");
                    ui.add(TextEdit::singleline(&mut f.batch).desired_width(120.0));
                    ui.end_row();
                    // Linked to accounting: the account a new deposit goes into, or where an existing one went.
                    if v.is_new && !v.deposit_accounts.is_empty() {
                        ui.label("Deposit into Account");
                        let name = v.deposit_accounts.get(v.deposit_account).map(|x| x.1.clone()).unwrap_or_default();
                        egui::ComboBox::from_id_salt("dep_acct").width(180.0).selected_text(name).show_ui(ui, |ui| {
                            for (i, (_, d)) in v.deposit_accounts.iter().enumerate() {
                                ui.selectable_value(&mut v.deposit_account, i, d);
                            }
                        });
                        ui.end_row();
                    }
                    if let Some(t) = &v.deposited_into {
                        ui.label("Deposited into Account");
                        ui.label(t);
                        ui.end_row();
                    }
                    let (n, amt) = v.totals();
                    ui.label("Item Count");
                    ui.label(n.to_string());
                    ui.end_row();
                    ui.label("Amount");
                    ui.label(RichText::new(format!("{amt:.2}")).strong());
                    ui.end_row();
                });
                if v.is_new {
                    ui.add_space(8.0);
                    ui.group(|ui| {
                        ui.label(RichText::new("Show").strong());
                        ui.horizontal(|ui| {
                            ui.label("Start Date");
                            ui.add(TextEdit::singleline(&mut f.date_start).desired_width(90.0));
                        });
                        ui.label("Patient Payment Types");
                        for (t, on) in &mut v.pay_types {
                            ui.checkbox(on, &t.item_name);
                        }
                        ui.label("Insurance Payment Types");
                        for (t, on) in &mut v.ins_types {
                            ui.checkbox(on, &t.item_name);
                        }
                        refresh = ui.button("Refresh").clicked();
                    });
                }
                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label(RichText::new("Search").strong());
                    ui.horizontal(|ui| {
                        ui.label("Amount");
                        ui.add(TextEdit::singleline(&mut d.search_amount).desired_width(80.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Check #");
                        ui.add(TextEdit::singleline(&mut d.search_check).desired_width(80.0));
                    });
                });
            });
            // Right: the two grids.
            ui.vertical(|ui| {
                let cols = [("Date", 80.0), ("Patient", 150.0), ("Type", 70.0), ("Check Number", 95.0), ("Bank-Branch", 80.0), ("Amount", 80.0)];
                let (sa, sc) = (d.search_amount.to_uppercase(), d.search_check.to_uppercase());
                let hit = |r: &Vec<String>| (!sa.is_empty() && r[5].to_uppercase().contains(&sa)) || (!sc.is_empty() && r[3].to_uppercase().contains(&sc));
                for (title, rows, sel, id) in [("Patient Payments", &v.pat_rows, &mut v.sel_pats, "dep_pat"), ("Insurance Payments", &v.ins_rows, &mut v.sel_ins, "dep_ins")] {
                    let mut c = cols;
                    if id == "dep_ins" {
                        c[1].0 = "Carrier";
                    }
                    let mut g = cd_core::grid::Grid::new(title, &c);
                    for r in rows.iter() {
                        let row = g.add(cd_core::grid::cells(r.clone()));
                        if hit(r) {
                            row.bold = true;
                            row.text_color = Some(0xFF0000);
                        }
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(600.0, 230.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let snapshot = sel.clone();
                    let r = widgets::grid_with(&mut child, id, &g, |i| snapshot.get(i).copied().unwrap_or(false));
                    // A new deposit's rows toggle on click (24.3's multi-select grid); an existing one's don't select.
                    if let (Some(i), true) = (r.clicked, v.is_new) {
                        if let Some(x) = sel.get_mut(i) {
                            *x = !*x;
                        }
                    }
                }
            });
        });
        if let Some(e) = &d.error {
            ui.colored_label(Color32::DARK_RED, e);
        }
        ui.horizontal(|ui| {
            delete = ui.add_enabled(v.can_edit, Button::new("Delete")).clicked();
            ui.add_enabled(false, Button::new("Print")).on_disabled_hover_text("Printing deposit slips is not built yet in this program.");
            ui.add_enabled(false, Button::new("PDF")).on_disabled_hover_text("Deposit slip PDFs are not built yet in this program.");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add_enabled(v.can_edit, Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    if refresh {
        d.error = None;
        if let Err(e) = s.deposit_refresh(v, f) {
            d.error = Some(e.0);
        }
    }
    if save {
        d.error = None;
        match s.deposit_save(v, f, false) {
            Ok(Some(q)) => d.question = Some(q),
            Ok(None) => done = true,
            Err(e) => d.error = Some(e.0),
        }
    }
    if delete {
        if v.is_new && !v.saved {
            d.edit = None;
            return Ok(());
        }
        d.confirm_delete = true;
    }
    if cancel {
        d.edit = None;
        d.error = None;
    }
    if done {
        d.edit = None;
        d.rows = s.deposit_list().unwrap_or_default();
    }
    Ok(())
}
