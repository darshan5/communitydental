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
    /// The question came from Print (true) or PDF (false), which go on after Yes.
    pub pending_print: Option<bool>,
    pub confirm_delete: bool,
    pub error: Option<String>,
    /// The amount and check number searches (rows that match show bold and red).
    pub search_amount: String,
    pub search_check: String,
    /// comboClinics (clinics on): the clinics offered (All first, Unassigned 0, then the user's clinics) and the ones
    /// chosen; None hides it.
    pub clinic_list: Option<Vec<(i64, String)>>,
    pub clinic_sel: Vec<i64>,
    /// Opened by the check window's Edit (butDepositEdit_Click): only the deposit window shows, and once it closes
    /// the check window reads the deposit again and drops this state.
    pub from_check: bool,
}

impl Main {
    pub(super) fn open_deposits(&mut self) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let mut st = DepositsState::default();
        if cd_core::clinics_more::on(&mut self.session.db).unwrap_or(false) {
            // ComboBoxClinicPicker with IncludeAll and IncludeUnassigned, the current clinic chosen.
            let user = self.session.user.clone();
            let mut list = vec![(0, "Unassigned".to_string())];
            for c in cd_core::clinics::for_user(&mut self.session.db, &user, false).unwrap_or_default() {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            st.clinic_list = Some(list);
            st.clinic_sel = vec![cd_core::clinics::current()];
        }
        match self.session.deposit_list() {
            Ok(rows) => {
                st.rows = rows;
                self.deposits = Some(Box::new(st));
            }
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
        if d.from_check {
            return Ok(());
        }
        let (mut close, mut add) = (false, false);
        let mut clinics_changed = false;
        let mut open: Option<usize> = None;
        egui::Modal::new(egui::Id::unique("deposits")).show(ctx, |ui| {
            ui.set_min_width(if d.clinic_list.is_some() { 410.0 } else { 260.0 });
            ui.label(RichText::new("Deposit Slips").strong().size(15.0));
            if let Some(list) = d.clinic_list.clone() {
                ui.horizontal(|ui| {
                    ui.label("Clinics");
                    let text = if d.clinic_sel.len() == list.len() { "All".to_string() } else { list.iter().filter(|c| d.clinic_sel.contains(&c.0)).map(|c| c.1.clone()).collect::<Vec<_>>().join(", ") };
                    egui::ComboBox::from_id_salt("dep_clinics").selected_text(text).show_ui(ui, |ui| {
                        let mut all = d.clinic_sel.len() == list.len();
                        if ui.checkbox(&mut all, "All").changed() {
                            d.clinic_sel = if all { list.iter().map(|c| c.0).collect() } else { vec![] };
                            clinics_changed = true;
                        }
                        for (n, a) in &list {
                            let mut on = d.clinic_sel.contains(n);
                            if ui.checkbox(&mut on, a).changed() {
                                if on {
                                    d.clinic_sel.push(*n);
                                } else {
                                    d.clinic_sel.retain(|x| x != n);
                                }
                                clinics_changed = true;
                            }
                        }
                    });
                });
            }
            let mut cols = vec![("Date", 80.0), ("Amount", 90.0)];
            if d.clinic_list.is_some() {
                cols.push(("Clinic", 150.0));
            }
            let mut g = cd_core::grid::Grid::new("Deposit Slips", &cols);
            for (_, cells) in &d.rows {
                g.add(cd_core::grid::cells(cells.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(if d.clinic_list.is_some() { 390.0 } else { 240.0 }, 380.0), egui::Sense::hover());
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
        if clinics_changed {
            d.rows = s.deposit_list_for(Some(&d.clinic_sel)).unwrap_or_default();
            d.selected = None;
        }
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
            Some(false) => {
                d.question = None;
                d.pending_print = None;
            }
            Some(true) => {
                d.question = None;
                if let Some(print) = d.pending_print.take() {
                    if let Err(e) = s.deposit_print_save(v, f, true).map_err(|e| e.0).and_then(|_| print_slip(s, v, print)) {
                        d.error = Some(e);
                    }
                    return Ok(());
                }
                match s.deposit_save(v, f, true) {
                    Ok(_) => done = true,
                    Err(e) => d.error = Some(e.0),
                }
            }
        }
        if done {
            d.edit = None;
            d.rows = if d.clinic_list.is_some() { s.deposit_list_for(Some(&d.clinic_sel)).unwrap_or_default() } else { s.deposit_list().unwrap_or_default() };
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
                        d.rows = if d.clinic_list.is_some() { s.deposit_list_for(Some(&d.clinic_sel)).unwrap_or_default() } else { s.deposit_list().unwrap_or_default() };
                    }
                    Err(e) => d.error = Some(e.0),
                }
            }
        }
        return Ok(());
    }
    let (mut save, mut cancel, mut delete, mut refresh) = (false, false, false, false);
    let mut print: Option<bool> = None;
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
                    // ShowAutoDeposit: the Auto Deposit account (Setup, Definitions, Auto Deposit Account).
                    if !v.auto_accounts.is_empty() {
                        ui.label("Auto Deposit Account");
                        let name = v.auto_account.and_then(|i| v.auto_accounts.get(i)).map(|x| x.1.clone()).unwrap_or_default();
                        egui::ComboBox::from_id_salt("dep_auto").width(180.0).selected_text(name).show_ui(ui, |ui| {
                            for (i, a) in v.auto_accounts.iter().enumerate() {
                                ui.selectable_value(&mut v.auto_account, Some(i), &a.1);
                            }
                        });
                        ui.end_row();
                    }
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
                        if let Some(list) = v.clinics.clone() {
                            ui.horizontal(|ui| {
                                ui.label("Clinic");
                                let cur = list.iter().find(|c| c.0 == v.clinic).map(|c| c.1.clone()).unwrap_or_default();
                                egui::ComboBox::from_id_salt("dep_clinic").selected_text(cur).show_ui(ui, |ui| {
                                    for (n, a) in &list {
                                        ui.selectable_value(&mut v.clinic, *n, a);
                                    }
                                });
                            });
                        }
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
            if ui.button("Print").clicked() {
                print = Some(true);
            }
            if ui.button("PDF").clicked() {
                print = Some(false);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add_enabled(v.can_edit, Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    if let Some(p) = print {
        d.error = None;
        match s.deposit_print_save(v, f, false) {
            Ok(Some(q)) => {
                d.question = Some(q);
                d.pending_print = Some(p);
            }
            Ok(None) => {
                if let Err(e) = print_slip(s, v, p) {
                    d.error = Some(e);
                }
            }
            Err(e) => d.error = Some(e.0),
        }
    }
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
        d.rows = if d.clinic_list.is_some() { s.deposit_list_for(Some(&d.clinic_sel)).unwrap_or_default() } else { s.deposit_list().unwrap_or_default() };
    }
    Ok(())
}

/// FormDepositEdit's Print and PDF after the save: the deposit slip sheet (CreateAndFillSheet), printed
/// (SheetPrinting.Print: "... sheet from ... printed") or made into a PDF opened with the computer's PDF program.
pub(super) fn print_slip(s: &mut cd_core::Session, v: &DepositView, print: bool) -> Result<(), String> {
    let f = s.deposit_slip(v.deposit.deposit_num).map_err(|e| e.0)?;
    if print {
        let title = format!("{} sheet from {} printed", f.sheet.description, cd_core::format::short_date_raw(f.sheet.date_time_sheet.date()));
        super::sheets_fill::print_sheets(s, std::slice::from_ref(&f), 0, &title, 0)?;
        return Ok(());
    }
    let bytes = s.sheet_pdf(&f);
    let dir = std::env::temp_dir().join("communitydental");
    let _ = std::fs::create_dir_all(&dir);
    let name = format!("{:08x}", (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64) & 0xffff_ffff);
    let path = dir.join(format!("{name}.pdf"));
    std::fs::write(&path, bytes).map_err(|e| format!("An error has occurred while trying to create this document\r\n{e}"))?;
    super::printing::open_file(&path.to_string_lossy())
}
