//! Manage > Accounting: the chart of accounts, an account's window, its register and transactions.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::accounting::{ChartRow, RecView, RegisterRow, TransView};
use cd_model::{Account, AccountType};
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) enum AcctWin {
    AccountEdit { item: Account, edit: Account, ask_rename: bool },
    Register { account: Account, from: String, to: String, amt_from: String, amt_to: String, find: String, rows: Vec<RegisterRow>, selected: Option<usize> },
    Trans { view: TransView, ask: Option<(String, u8)>, selected: Option<usize> },
    /// A split: its index (None for new), the account, debit, credit, memo, check number.
    Split { index: Option<usize>, account: Option<Account>, debit: String, credit: String, memo: String, check: String },
    /// The account picker and where the account goes.
    Pick { list: Vec<Account>, target: PickTarget },
    /// FormAccountingSetup, FormAccountingAutoPayEdit (its index, None for new) and FrmAccountingLock.
    Setup { setup: cd_core::accounting::AcctSetup, sel_dep: Option<usize> },
    AutoPay { index: Option<usize>, pay_type: i64, accounts: Vec<i64>, sel: Option<usize> },
    Lock { text: String },
    /// FormReconciles and FormReconcileEdit.
    Reconciles { account: Account, list: Vec<cd_model::Reconcile>, selected: Option<usize> },
    Rec { view: RecView, ask: bool },
    /// FormDeposits in selection mode: the unattached deposits.
    DepPick { list: Vec<cd_model::Deposit>, selected: Option<usize> },
}

pub(super) struct AcctState {
    pub date: String,
    pub inactive: bool,
    pub rows: Vec<ChartRow>,
    pub selected: Option<usize>,
    pub stack: Vec<AcctWin>,
    pub error: Option<String>,
    /// A report opened from the Reports menu is showing (this window waits behind it).
    pub in_report: bool,
    /// Where Export writes instead of asking (tests).
    pub export_to: Option<std::path::PathBuf>,
    /// The last file Export wrote.
    pub exported: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PickTarget {
    Split,
    Simple,
    DepositAccount,
    Income,
    CashIncome,
    AutoPay,
}

const TYPES: [&str; 5] = ["Asset", "Liability", "Equity", "Income", "Expense"];

impl Main {
    pub(super) fn open_accounting(&mut self) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        if let Err(e) = self.session.accounting_open() {
            self.manage_ui.message = Some(e.0);
            return Ok(());
        }
        let today = self.session.today();
        let rows = self.session.accounting_chart(today, false).map_err(|e| e.0)?;
        self.accounting = Some(Box::new(AcctState { date: cd_core::format::short_date_raw(today), inactive: false, rows, selected: None, stack: vec![], error: None, in_report: false, export_to: None, exported: None }));
        Ok(())
    }

    pub(super) fn show_accounting(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let reports_open = self.reports.is_some();
        let Some(st) = &mut self.accounting else { return Ok(()) };
        if st.in_report {
            if reports_open {
                return Ok(());
            }
            st.in_report = false;
        }
        let s = &mut self.session;
        if !st.stack.is_empty() {
            show_top(s, st, ctx);
            return Ok(());
        }
        let (mut close, mut add, mut edit, mut refill, mut setup, mut lock) = (false, false, false, false, false, false);
        let mut report: Option<u8> = None;
        let mut export: Option<&'static str> = None;
        let mut open: Option<usize> = None;
        egui::Modal::new(egui::Id::unique("accounting")).show(ctx, |ui| {
            ui.set_min_width(620.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Chart of Accounts").strong().size(15.0));
                ui.separator();
                add = ui.button("Add").clicked();
                edit = ui.button("Edit").clicked();
                setup = ui.button("Setup").clicked();
                lock = ui.button("Lock").clicked();
                if ui.button("Export .txt").clicked() {
                    export = Some("\t");
                }
                if ui.button("Export .csv").clicked() {
                    export = Some(",");
                }
                ui.menu_button("Reports", |ui| {
                    if ui.button("General Ledger Detail").clicked() {
                        report = Some(2);
                        ui.close();
                    }
                    if ui.button("Balance Sheet").clicked() {
                        report = Some(0);
                        ui.close();
                    }
                    if ui.button("Profit and Loss").clicked() {
                        report = Some(1);
                        ui.close();
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("As of");
                refill |= ui.add(TextEdit::singleline(&mut st.date).desired_width(90.0)).lost_focus();
                refill |= ui.button("Refresh").clicked();
                refill |= ui.checkbox(&mut st.inactive, "Include Inactive").clicked();
            });
            let mut g = cd_core::grid::Grid::new("Chart of Accounts", &[("Type", 70.0), ("Description", 220.0), ("Balance", 90.0), ("Bank Number", 110.0), ("Inactive", 70.0)]);
            for r in &st.rows {
                let row = g.add(cd_core::grid::cells(r.cells.to_vec()));
                row.line_below = r.line_below;
                // AccountColor is stored as ARGB; white is the default.
                let rgb = r.color & 0xFF_FFFF;
                if rgb != 0xFF_FFFF && rgb != 0 {
                    row.back_color = Some(rgb);
                }
            }
            let (rect, _) = ui.allocate_exact_size(vec2(600.0, 480.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "acct_chart", &g, st.selected);
            if let Some(i) = r.clicked {
                st.selected = Some(i);
            }
            open = r.double_clicked;
            if let Some(e) = &st.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        st.error = None;
        if refill {
            st.refill(s);
        }
        if add {
            let a = Account { acct_type: AccountType::Asset, account_color: 0xFFFF_FFFFu32 as i32, ..Default::default() };
            st.stack.push(AcctWin::AccountEdit { edit: a.clone(), item: a, ask_rename: false });
        }
        if edit {
            match st.selected.and_then(|i| st.rows.get(i)).map(|r| r.account_num) {
                None => st.error = Some("Please pick an account first.".into()),
                Some(0) => st.error = Some("This account is generated automatically, and cannot be edited.".into()),
                Some(n) => {
                    if let Ok(Some(a)) = s.db.select_one::<Account>(n) {
                        st.stack.push(AcctWin::AccountEdit { edit: a.clone(), item: a, ask_rename: false });
                    }
                }
            }
        }
        if setup {
            match s.accounting_setup() {
                Ok(setup) => st.stack.push(AcctWin::Setup { setup, sel_dep: None }),
                Err(e) => st.error = Some(e.0),
            }
        }
        if lock {
            match s.accounting_lock_date() {
                Ok(text) => st.stack.push(AcctWin::Lock { text }),
                Err(e) => st.error = Some(e.0),
            }
        }
        if let Some(i) = open {
            let n = st.rows[i].account_num;
            if let Ok(Some(account)) = s.db.select_one::<Account>(n) {
                let as_of = cd_core::format::parse_short_date(&st.date).unwrap_or(s.today());
                let (from, to) = s.register_dates(&account, as_of);
                let rows = s.register_rows(&account, &from, &to, "", "", "").unwrap_or_default();
                st.stack.push(AcctWin::Register { account, from, to, amt_from: String::new(), amt_to: String::new(), find: String::new(), rows, selected: None });
            }
        }
        if close {
            self.accounting = None;
        }
        if let Some(delim) = export {
            // FormAccounting.Export_Click: the grid as shown, to a file the user names (the ExportPath folder first).
            if let Some(st) = &mut self.accounting {
                if st.rows.is_empty() {
                    st.error = Some("Nothing to export".into());
                } else {
                    let ext = if delim == "\t" { "txt" } else { "csv" };
                    let path = match st.export_to.clone() {
                        Some(p) => Some(p),
                        None => {
                            let folder = self.session.db.pref("ExportPath").ok().flatten().unwrap_or_default();
                            if !folder.is_empty() {
                                let _ = std::fs::create_dir_all(&folder);
                            }
                            let mut dlg = rfd::FileDialog::new().set_file_name(format!("Chart of Accounts.{ext}")).add_filter(if ext == "txt" { "Text files" } else { "CSV files" }, &[ext]);
                            if std::path::Path::new(&folder).is_dir() {
                                dlg = dlg.set_directory(&folder);
                            }
                            dlg.save_file()
                        }
                    };
                    if let Some(p) = path {
                        match std::fs::write(&p, cd_core::accounting::accounting_export_text(&st.rows, delim)) {
                            Ok(()) => st.exported = Some(p),
                            Err(_) => st.error = Some("File in use by another program.  Close and try again.".into()),
                        }
                    }
                }
            }
        }
        if let Some(r) = report {
            // The report windows default to this year's end (after June) or last year's.
            let today = chrono::Local::now().date_naive();
            let year = if chrono::Datelike::month(&today) > 6 { chrono::Datelike::year(&today) } else { chrono::Datelike::year(&today) - 1 };
            let d = |m: u32, day: u32| cd_core::format::short_date_raw(chrono::NaiveDate::from_ymd_opt(year, m, day).unwrap());
            let dialog: Box<dyn super::reports::ReportDialog> = match r {
                0 => Box::new(super::accounting_reports::BalanceSheetDialog { date: d(12, 31) }),
                1 => Box::new(super::accounting_reports::ProfitLossDialog { from: d(1, 1), to: d(12, 31) }),
                _ => Box::new(super::accounting_reports::GeneralLedgerDialog { from: d(1, 1), to: d(12, 31) }),
            };
            self.reports = Some(Box::new(super::reports::ReportsState { list: Default::default(), dialog: Some(dialog), output: None, preview: None, notice: None, standalone: true, favorites: None }));
            if let Some(st) = &mut self.accounting {
                st.in_report = true;
            }
        }
        Ok(())
    }
}

impl AcctState {
    fn refill(&mut self, s: &mut cd_core::Session) {
        let d = cd_core::format::parse_short_date(&self.date).unwrap_or(s.today());
        match s.accounting_chart(d, self.inactive) {
            Ok(r) => self.rows = r,
            Err(e) => self.error = Some(e.0),
        }
    }
}

fn buttons(ui: &mut egui::Ui, delete: bool) -> (bool, bool, bool) {
    let (mut save, mut cancel, mut del) = (false, false, false);
    ui.horizontal(|ui| {
        if delete {
            del = ui.button("Delete").clicked();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
            save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
        });
    });
    (save, cancel, del)
}

fn refresh_below(s: &mut cd_core::Session, st: &mut AcctState) {
    match st.stack.last_mut() {
        None => st.refill(s),
        Some(AcctWin::Register { account, from, to, amt_from, amt_to, find, rows, .. }) => {
            if let Ok(r) = s.register_rows(account, from, to, amt_from, amt_to, find) {
                *rows = r;
            }
        }
        Some(AcctWin::Reconciles { account, list, .. }) => {
            if let Ok(l) = s.reconcile_list(account.account_num) {
                *list = l;
            }
        }
        _ => {}
    }
}

fn show_top(s: &mut cd_core::Session, st: &mut AcctState, ctx: &egui::Context) {
    let err = st.error.clone();
    let mut done = false;
    let mut push: Option<AcctWin> = None;
    let mut new_err: Option<String> = None;
    // A picked account or a finished split goes to the window below.
    let mut picked: Option<(Account, PickTarget)> = None;
    let mut split_done: Option<(Option<usize>, Option<Account>, String, String, String, String)> = None;
    let Some(top) = st.stack.last_mut() else { return };
    match top {
        AcctWin::AccountEdit { item, edit, ask_rename } => {
            if *ask_rename {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("acct_rename")).show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label("This will update the Splits column for all Transactions attached to this account that have a date after the Accounting Lock Date. Are you sure you want to continue?");
                    ui.horizontal(|ui| {
                        if ui.button("Yes").clicked() {
                            answer = Some(true);
                        }
                        if ui.button("No").clicked() {
                            answer = Some(false);
                        }
                    });
                });
                if let Some(a) = answer {
                    *ask_rename = false;
                    if a {
                        let e = edit.clone();
                        match s.account_save(item, &e, true) {
                            Ok(_) => done = true,
                            Err(x) => new_err = Some(x.0),
                        }
                    }
                }
            } else {
                let mut r = (false, false, false);
                egui::Modal::new(egui::Id::unique("acct_edit")).show(ctx, |ui| {
                    ui.set_min_width(380.0);
                    ui.label(RichText::new("Edit Account").strong().size(15.0));
                    egui::Grid::new("acct_edit_g").num_columns(2).show(ui, |ui| {
                        ui.label("Description");
                        ui.add(TextEdit::singleline(&mut edit.description).desired_width(220.0));
                        ui.end_row();
                        ui.label("Type");
                        ui.add_enabled_ui(!item.is_retained_earnings, |ui| {
                            egui::ComboBox::from_id_salt("acct_type").selected_text(TYPES[edit.acct_type.0.clamp(0, 4) as usize]).show_ui(ui, |ui| {
                                for (i, t) in TYPES.iter().enumerate() {
                                    ui.selectable_value(&mut edit.acct_type, AccountType(i as i64), *t);
                                }
                            });
                        });
                        ui.end_row();
                        ui.label("Bank Number");
                        ui.add(TextEdit::singleline(&mut edit.bank_number).desired_width(220.0));
                        ui.end_row();
                        ui.label("");
                        ui.add_enabled(!item.is_retained_earnings, egui::Checkbox::new(&mut edit.inactive, "Inactive"));
                        ui.end_row();
                        ui.label("Color");
                        let c = edit.account_color as u32;
                        let mut col = [((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8];
                        if ui.color_edit_button_srgb(&mut col).changed() {
                            edit.account_color = (0xFF00_0000u32 | (col[0] as u32) << 16 | (col[1] as u32) << 8 | col[2] as u32) as i32;
                        }
                        ui.end_row();
                    });
                    if item.is_retained_earnings {
                        ui.weak("This is the retained earnings account; its type can't change.");
                    }
                    if let Some(e) = &err {
                        ui.colored_label(Color32::DARK_RED, e);
                    }
                    r = buttons(ui, !item.is_retained_earnings);
                });
                let (save, cancel, del) = r;
                if save {
                    let e = edit.clone();
                    match s.account_save(item, &e, false) {
                        Ok(Some(_)) => *ask_rename = true,
                        Ok(None) => done = true,
                        Err(x) => new_err = Some(x.0),
                    }
                } else if del {
                    if item.account_num == 0 {
                        done = true;
                    } else {
                        match s.account_delete(item) {
                            Ok(()) => done = true,
                            Err(x) => new_err = Some(x.0),
                        }
                    }
                } else if cancel {
                    done = true;
                }
            }
        }
        AcctWin::Register { account, from, to, amt_from, amt_to, find, rows, selected } => {
            let (mut close, mut add, mut refresh, mut reconcile) = (false, false, false, false);
            let mut print = false;
            let mut open: Option<usize> = None;
            let pos = !matches!(account.acct_type, AccountType::Liability | AccountType::Equity | AccountType::Income);
            egui::Modal::new(egui::Id::unique("acct_register")).show(ctx, |ui| {
                ui.set_min_width(1060.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} ({})", account.description, TYPES[account.acct_type.0.clamp(0, 4) as usize])).strong().size(15.0));
                    ui.separator();
                    add = ui.button("Add Entry").clicked();
                    if account.acct_type == AccountType::Asset && ui.button("Reconcile").clicked() {
                        reconcile = true;
                    }
                    print = ui.button("Print").clicked();
                    ui.add_enabled(false, Button::new("Export")).on_disabled_hover_text("Not built yet in this program.");
                });
                ui.horizontal(|ui| {
                    ui.label("From");
                    ui.add(TextEdit::singleline(from).desired_width(90.0));
                    ui.label("To");
                    ui.add(TextEdit::singleline(to).desired_width(90.0));
                    ui.label("Amount");
                    ui.add(TextEdit::singleline(amt_from).desired_width(70.0));
                    ui.label("to");
                    ui.add(TextEdit::singleline(amt_to).desired_width(70.0));
                    ui.label("Find Text");
                    ui.add(TextEdit::singleline(find).desired_width(120.0));
                    refresh = ui.button("Refresh").clicked();
                });
                let (d, c) = if pos { ("Debit(+)", "Credit(-)") } else { ("Debit(-)", "Credit(+)") };
                let cols = [("Chk #", 60.0), ("Date", 70.0), ("Memo", 220.0), ("Splits", 220.0), (d, 80.0), (c, 80.0), ("Balance", 83.0), ("Created By", 95.0), ("Last Edited By", 95.0), ("Clear", 40.0)];
                let mut g = cd_core::grid::Grid::new("Register", &cols);
                for r in rows.iter() {
                    g.add(cd_core::grid::cells(r.cells.to_vec()));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(1040.0, 480.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "acct_reg", &g, *selected);
                if let Some(i) = r.clicked {
                    *selected = Some(i);
                }
                open = r.double_clicked;
                if let Some(e) = &err {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if refresh {
                match s.register_rows(account, from, to, amt_from, amt_to, find) {
                    Ok(r) => *rows = r,
                    Err(e) => new_err = Some(e.0),
                }
            }
            if print {
                // FormJournal.butPrint_Click: the register under the account's name and type and today's date.
                let (d, c) = if pos { ("Debit(+)", "Credit(-)") } else { ("Debit(-)", "Credit(+)") };
                let cols = [("Chk #", 60), ("Date", 70), ("Memo", 220), ("Splits", 220), (d, 80), (c, 80), ("Balance", 83), ("Created By", 95), ("Last Edited By", 95), ("Clear", 40)];
                let printed: Vec<Vec<String>> = rows.iter().map(|r| r.cells.to_vec()).collect();
                let ty = TYPES[account.acct_type.0.clamp(0, 4) as usize];
                let doc = cd_core::print_more::register_doc(&account.description, ty, s.today(), &cols, printed);
                let landscape = doc.pages.first().is_some_and(|p| p.width > p.height);
                if let Err(e) = super::printing::print_logged(s, &doc, &cd_core::print_more::register_title(&account.description), landscape, 0) {
                    new_err = Some(e);
                }
            }
            if reconcile {
                push = Some(AcctWin::Reconciles { account: account.clone(), list: s.reconcile_list(account.account_num).unwrap_or_default(), selected: None });
            }
            if add {
                match s.transaction_new(account) {
                    Ok(view) => push = Some(AcctWin::Trans { view, ask: None, selected: None }),
                    Err(e) => new_err = Some(e.0),
                }
            }
            if let Some(i) = open {
                match s.transaction_open(rows[i].transaction_num, account) {
                    Ok(view) => push = Some(AcctWin::Trans { view, ask: None, selected: None }),
                    Err(e) => new_err = Some(e.0),
                }
            }
            if close {
                done = true;
            }
        }
        AcctWin::Trans { view, ask, selected } => {
            if let Some((q, what)) = ask.clone() {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("trans_q")).show(ctx, |ui| {
                    ui.label(&q);
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            answer = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(false);
                        }
                    });
                });
                if let Some(a) = answer {
                    *ask = None;
                    if a {
                        let r = if what == 0 { s.transaction_set_simple(view, true, true).map(|_| false) } else { s.transaction_delete(view).map(|_| true) };
                        match r {
                            Ok(true) => done = true,
                            Ok(false) => {}
                            Err(e) => new_err = Some(e.0),
                        }
                    }
                }
            } else {
                let (mut save, mut cancel, mut del, mut pick, mut add_split, mut toggle) = (false, false, false, false, false, false);
                let (mut attach_dep, mut detach_pay) = (false, false);
                let mut open_split: Option<usize> = None;
                let descs: std::collections::HashMap<i64, String> = s.db.select::<Account>("", ()).unwrap_or_default().into_iter().map(|a| (a.account_num, a.description)).collect();
                egui::Modal::new(egui::Id::unique("trans_edit")).show(ctx, |ui| {
                    ui.set_min_width(620.0);
                    ui.label(RichText::new("Edit Transaction").strong().size(15.0));
                    ui.horizontal(|ui| {
                        ui.label("Date");
                        ui.add(TextEdit::singleline(&mut view.date).desired_width(90.0));
                        let mut simple = view.simple;
                        if !view.reconciled && ui.checkbox(&mut simple, "Simple View").clicked() {
                            toggle = true;
                        }
                    });
                    if view.simple {
                        egui::Grid::new("trans_simple").num_columns(2).show(ui, |ui| {
                            ui.label("Amount");
                            ui.add(TextEdit::singleline(&mut view.amount).desired_width(100.0));
                            ui.end_row();
                            ui.label("Account");
                            ui.horizontal(|ui| {
                                ui.label(view.picked.as_ref().map(|a| a.description.clone()).unwrap_or_default());
                                pick = ui.small_button(if view.picked.is_some() { "Change" } else { "Pick" }).clicked();
                            });
                            ui.end_row();
                            ui.label("Check #");
                            ui.add(TextEdit::singleline(&mut view.check_number).desired_width(100.0));
                            ui.end_row();
                            ui.label("Memo");
                            ui.add(TextEdit::multiline(&mut view.memo).desired_width(300.0).desired_rows(2));
                            ui.end_row();
                        });
                    } else {
                        let mut g = cd_core::grid::Grid::new("Splits", &[("Account", 180.0), ("Debit", 80.0), ("Credit", 80.0), ("Memo", 240.0)]);
                        for j in &view.entries {
                            g.add(cd_core::grid::cells([
                                descs.get(&j.account_num).cloned().unwrap_or_default(),
                                if j.debit_amt == 0.0 { String::new() } else { cd_core::supplies::n2(j.debit_amt) },
                                if j.credit_amt == 0.0 { String::new() } else { cd_core::supplies::n2(j.credit_amt) },
                                j.memo.clone(),
                            ]));
                        }
                        let (rect, _) = ui.allocate_exact_size(vec2(600.0, 200.0), egui::Sense::hover());
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                        let r = widgets::grid(&mut child, "trans_splits", &g, *selected);
                        if let Some(i) = r.clicked {
                            *selected = Some(i);
                        }
                        open_split = r.double_clicked;
                        let (d, c) = cd_core::Session::transaction_totals(view);
                        ui.horizontal(|ui| {
                            add_split = ui.button("Add").clicked();
                            ui.checkbox(&mut view.memo_same, "Memo Same for All");
                            ui.label(format!("Debits {d}   Credits {c}"));
                        });
                    }
                    // Source documents: the attached deposit (Attach / Detach) and payment (Detach only).
                    let (dep_text, pay_text) = s.transaction_sources(view).unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.label("Source Deposit");
                        ui.add_enabled(false, TextEdit::singleline(&mut dep_text.clone()).desired_width(200.0));
                        if ui.button(if view.transaction.deposit_num == 0 { "Attach" } else { "Detach" }).clicked() {
                            attach_dep = true;
                        }
                    });
                    if view.transaction.pay_num != 0 {
                        ui.horizontal(|ui| {
                            ui.label("Source Payment");
                            ui.add_enabled(false, TextEdit::singleline(&mut pay_text.clone()).desired_width(200.0));
                            if ui.button("Detach").clicked() {
                                detach_pay = true;
                            }
                        });
                    }
                    if let Some(e) = &err {
                        ui.colored_label(Color32::DARK_RED, e);
                    }
                    // Save and Delete need AccountingEdit for the date; Cancel always works.
                    ui.horizontal(|ui| {
                        del = ui.add_enabled(view.can_save, Button::new("Delete")).clicked();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                            save = ui.add_enabled(view.can_save, Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                        });
                    });
                });
                if toggle {
                    match s.transaction_set_simple(view, !view.simple, false) {
                        Ok(Some(q)) => *ask = Some((q, 0)),
                        Ok(None) => {}
                        Err(e) => new_err = Some(e.0),
                    }
                }
                if pick {
                    push = Some(AcctWin::Pick { list: s.account_pick_list().unwrap_or_default(), target: PickTarget::Simple });
                }
                if attach_dep {
                    if view.transaction.deposit_num == 0 {
                        match s.deposits_unattached() {
                            Ok(list) => push = Some(AcctWin::DepPick { list, selected: None }),
                            Err(e) => new_err = Some(e.0),
                        }
                    } else {
                        cd_core::Session::transaction_attach_deposit(view, 0);
                    }
                }
                if detach_pay {
                    cd_core::Session::transaction_detach_payment(view);
                }
                if add_split {
                    let memo = if view.memo_same { view.entries.first().map(|j| j.memo.clone()).unwrap_or_default() } else { String::new() };
                    push = Some(AcctWin::Split { index: None, account: None, debit: String::new(), credit: String::new(), memo, check: String::new() });
                }
                if let Some(i) = open_split {
                    let j = view.entries[i].clone();
                    let account = s.db.select_one::<Account>(j.account_num).ok().flatten();
                    push = Some(AcctWin::Split {
                        index: Some(i),
                        account,
                        debit: if j.debit_amt > 0.0 { cd_core::supplies::n2(j.debit_amt) } else { String::new() },
                        credit: if j.credit_amt > 0.0 { cd_core::supplies::n2(j.credit_amt) } else { String::new() },
                        memo: j.memo,
                        check: j.check_number,
                    });
                }
                if save {
                    match s.transaction_save(view) {
                        Ok(()) => done = true,
                        Err(e) => new_err = Some(e.0),
                    }
                }
                if del {
                    *ask = Some(("Delete this entire transaction?".into(), 1));
                }
                if cancel {
                    if let Err(e) = s.transaction_cancel(view) {
                        new_err = Some(e.0);
                    }
                    done = true;
                }
            }
        }
        AcctWin::Split { index, account, debit, credit, memo, check } => {
            let mut r = (false, false, false);
            let mut pick = false;
            egui::Modal::new(egui::Id::unique("split_edit")).show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(RichText::new("Edit Journal Entry").strong().size(15.0));
                egui::Grid::new("split_g").num_columns(2).show(ui, |ui| {
                    ui.label("Account");
                    ui.horizontal(|ui| {
                        ui.label(account.as_ref().map(|a| a.description.clone()).unwrap_or_default());
                        pick = ui.small_button(if account.is_some() { "Change" } else { "Pick" }).clicked();
                    });
                    ui.end_row();
                    ui.label("Debit");
                    ui.add(TextEdit::singleline(debit).desired_width(100.0));
                    ui.end_row();
                    ui.label("Credit");
                    ui.add(TextEdit::singleline(credit).desired_width(100.0));
                    ui.end_row();
                    ui.label("Check #");
                    ui.add(TextEdit::singleline(check).desired_width(100.0));
                    ui.end_row();
                    ui.label("Memo");
                    ui.add(TextEdit::multiline(memo).desired_width(240.0).desired_rows(2));
                    ui.end_row();
                });
                if let Some(e) = &err {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                r = buttons(ui, true);
            });
            if pick {
                push = Some(AcctWin::Pick { list: s.account_pick_list().unwrap_or_default(), target: PickTarget::Split });
            }
            let (save, cancel, del) = r;
            if save {
                split_done = Some((*index, account.clone(), debit.clone(), credit.clone(), memo.clone(), check.clone()));
            } else if del {
                split_done = Some((*index, None, "DELETE".into(), String::new(), String::new(), String::new()));
            } else if cancel {
                done = true;
            }
        }
        AcctWin::Reconciles { account, list, selected } => {
            let (mut close, mut add) = (false, false);
            let mut open: Option<usize> = None;
            egui::Modal::new(egui::Id::unique("reconciles")).show(ctx, |ui| {
                ui.set_min_width(260.0);
                ui.label(RichText::new(format!("Reconciles - {}", account.description)).strong().size(15.0));
                let mut g = cd_core::grid::Grid::new("Reconciles", &[("Date", 80.0), ("Ending Bal", 100.0)]);
                for r in list.iter() {
                    g.add(cd_core::grid::cells([cd_core::format::short_date_raw(r.date_reconcile), format!("{:.2}", r.ending_bal)]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(240.0, 300.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "rec_list", &g, *selected);
                if let Some(i) = r.clicked {
                    *selected = Some(i);
                }
                open = r.double_clicked;
                ui.horizontal(|ui| {
                    add = ui.button("Add").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if add {
                match s.reconcile_new(account.account_num) {
                    Ok(view) => push = Some(AcctWin::Rec { view, ask: false }),
                    Err(e) => new_err = Some(e.0),
                }
            }
            if let Some(i) = open {
                match s.reconcile_open(list[i].clone()) {
                    Ok(view) => push = Some(AcctWin::Rec { view, ask: false }),
                    Err(e) => new_err = Some(e.0),
                }
            }
            if close {
                done = true;
            }
        }
        AcctWin::Rec { view, ask } => {
            if *ask {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("rec_del_q")).show(ctx, |ui| {
                    ui.label("This entire Reconcile will be deleted.  Are you sure you want to delete?");
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            answer = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(false);
                        }
                    });
                });
                if let Some(a) = answer {
                    *ask = false;
                    if a {
                        match s.reconcile_delete(view, true) {
                            Ok(_) => done = true,
                            Err(e) => new_err = Some(e.0),
                        }
                    }
                }
            } else {
                let (mut save, mut cancel, mut del, mut lock) = (false, false, false, false);
                let mut print_rec = false;
                let mut toggle: Option<usize> = None;
                let (rows, sum, target) = cd_core::Session::reconcile_rows(view);
                egui::Modal::new(egui::Id::unique("rec_edit")).show(ctx, |ui| {
                    ui.set_min_width(520.0);
                    ui.label(RichText::new("Reconcile").strong().size(15.0));
                    egui::Grid::new("rec_g").num_columns(4).show(ui, |ui| {
                        ui.label("Date");
                        ui.add(TextEdit::singleline(&mut view.date).desired_width(90.0));
                        let mut locked = view.locked;
                        if ui.checkbox(&mut locked, "Locked").clicked() {
                            lock = true;
                        }
                        ui.label("");
                        ui.end_row();
                        ui.label("Starting Balance");
                        ui.add_enabled(!view.locked, TextEdit::singleline(&mut view.start).desired_width(90.0));
                        ui.label("Ending Balance");
                        ui.add_enabled(!view.locked, TextEdit::singleline(&mut view.end).desired_width(90.0));
                        ui.end_row();
                        ui.label("Target Change");
                        ui.label(&target);
                        ui.label("Sum of Transactions");
                        ui.label(&sum);
                        ui.end_row();
                        ui.label("Find Amount");
                        ui.add(TextEdit::singleline(&mut view.find_amount).desired_width(90.0));
                        ui.end_row();
                    });
                    let mut g = cd_core::grid::Grid::new("Transactions", &[("Chk #", 60.0), ("Date", 80.0), ("Deposits", 90.0), ("Withdrawals", 90.0), ("X", 30.0)]);
                    for (cells, hit) in &rows {
                        let row = g.add(cd_core::grid::cells(cells.to_vec()));
                        if *hit {
                            row.back_color = Some(0xFFFF00);
                        }
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(500.0, 360.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let r = widgets::grid(&mut child, "rec_rows", &g, None);
                    // A click clears or uncleares the entry (24.3 uses the X column).
                    toggle = r.clicked;
                    if let Some(e) = &err {
                        ui.colored_label(Color32::DARK_RED, e);
                    }
                    print_rec = ui.button("Print").clicked();
                    let b = buttons(ui, true);
                    save = b.0;
                    cancel = b.1;
                    del = b.2;
                });
                if print_rec {
                    // FormReconcileEdit.butPrint_Click ("Reconcile list printed").
                    let account = s.db.select_one::<cd_model::Account>(view.reconcile.account_num).ok().flatten().map(|a| a.description).unwrap_or_default();
                    let practice = s.db.pref("PracticeTitle").ok().flatten().unwrap_or_default();
                    let phone = s.db.pref("PracticePhone").ok().flatten().unwrap_or_default();
                    let date = cd_core::format::parse_short_date(&view.date).unwrap_or_default();
                    let num = |t: &str| t.trim().replace(',', "").parse::<f64>().unwrap_or(0.0);
                    let printed: Vec<Vec<String>> = rows.iter().map(|(c, _)| c.to_vec()).collect();
                    let doc = cd_core::print_more::reconcile_doc(&account, &practice, &phone, s.today(), date, num(&view.start), num(&view.end), &[("Chk #", 60), ("Date", 80), ("Deposits", 90), ("Withdrawals", 90), ("X", 30)], printed);
                    if let Err(e) = super::printing::print_logged(s, &doc, "Reconcile list printed", false, 0) {
                        new_err = Some(e);
                    }
                }
                if let Some(i) = toggle {
                    cd_core::Session::reconcile_toggle(view, i);
                }
                if lock {
                    if let Err(e) = s.reconcile_set_locked(view, !view.locked) {
                        new_err = Some(e.0);
                    }
                }
                if save {
                    match s.reconcile_save(view) {
                        Ok(()) => done = true,
                        Err(e) => new_err = Some(e.0),
                    }
                }
                if del {
                    match s.reconcile_delete(view, false) {
                        Ok(Some(_)) => *ask = true,
                        Ok(None) => done = true,
                        Err(e) => new_err = Some(e.0),
                    }
                }
                if cancel {
                    if let Err(e) = s.reconcile_cancel(view) {
                        new_err = Some(e.0);
                    }
                    done = true;
                }
            }
        }
        AcctWin::Setup { setup, sel_dep } => {
            let (mut save, mut cancel, mut add_dep, mut remove_dep, mut change_inc, mut change_cash, mut add_pay) = (false, false, false, false, false, false, false);
            let mut open_pay: Option<usize> = None;
            let names: std::collections::HashMap<i64, String> = s.db.select::<Account>("", ()).unwrap_or_default().into_iter().map(|a| (a.account_num, a.description)).collect();
            let pay_names: std::collections::HashMap<i64, String> = s.db.select::<cd_model::Def>("WHERE Category = ?", (cd_model::DefCat::PaymentTypes.0,)).unwrap_or_default().into_iter().map(|d| (d.def_num, d.item_name)).collect();
            let descs: Vec<String> = setup.auto_pays.clone().iter().map(|a| s.auto_pay_desc(a).unwrap_or_default()).collect();
            egui::Modal::new(egui::Id::unique("acct_setup")).show(ctx, |ui| {
                ui.set_min_width(560.0);
                ui.label(RichText::new("Accounting Setup").strong().size(15.0));
                ui.label(RichText::new("Automatic deposit entries").strong());
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.label("Deposit accounts (pick list)");
                        egui::ScrollArea::vertical().id_salt("setup_deps").max_height(100.0).show(ui, |ui| {
                            for (i, n) in setup.deposit_accounts.iter().enumerate() {
                                if ui.selectable_label(*sel_dep == Some(i), names.get(n).cloned().unwrap_or_default()).clicked() {
                                    *sel_dep = Some(i);
                                }
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        add_dep = ui.button("Add").clicked();
                        remove_dep = ui.button("Remove").clicked();
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Income account");
                    ui.label(names.get(&setup.income_account).cloned().unwrap_or_default());
                    change_inc = ui.small_button("Change").clicked();
                });
                ui.separator();
                ui.label(RichText::new("Automatic payment entries").strong());
                let mut g = cd_core::grid::Grid::new("Auto Payment Entries", &[("Payment Type", 200.0), ("Pick List", 250.0)]);
                for (a, d) in setup.auto_pays.iter().zip(&descs) {
                    g.add(cd_core::grid::cells([pay_names.get(&a.pay_type).cloned().unwrap_or_default(), d.clone()]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(520.0, 140.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                open_pay = widgets::grid(&mut child, "setup_pays", &g, None).double_clicked;
                add_pay = ui.button("Add").clicked();
                ui.horizontal(|ui| {
                    ui.label("Cash income account");
                    ui.label(names.get(&setup.cash_income_account).cloned().unwrap_or_default());
                    change_cash = ui.small_button("Change").clicked();
                });
                ui.weak("Payments don't make accounting entries in this program yet.");
                if let Some(e) = &err {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                let b = buttons(ui, false);
                save = b.0;
                cancel = b.1;
            });
            let mut pick = |t| AcctWin::Pick { list: s.account_pick_list().unwrap_or_default(), target: t };
            if add_dep {
                push = Some(pick(PickTarget::DepositAccount));
            } else if change_inc {
                push = Some(pick(PickTarget::Income));
            } else if change_cash {
                push = Some(pick(PickTarget::CashIncome));
            }
            if remove_dep {
                match sel_dep.take() {
                    Some(i) if i < setup.deposit_accounts.len() => {
                        setup.deposit_accounts.remove(i);
                    }
                    _ => new_err = Some("Please select an item first.".into()),
                }
            }
            if add_pay {
                push = Some(AcctWin::AutoPay { index: None, pay_type: 0, accounts: vec![], sel: None });
            }
            if let Some(i) = open_pay {
                let a = &setup.auto_pays[i];
                push = Some(AcctWin::AutoPay { index: Some(i), pay_type: a.pay_type, accounts: a.pick_list.split(',').filter_map(|x| x.parse().ok()).collect(), sel: None });
            }
            if save {
                match s.accounting_setup_save(setup) {
                    Ok(()) => done = true,
                    Err(e) => new_err = Some(e.0),
                }
            }
            if cancel {
                done = true;
            }
        }
        AcctWin::AutoPay { index, pay_type, accounts, sel } => {
            let (mut ok, mut cancel, mut del, mut add, mut remove) = (false, false, false, false, false);
            let types = s.db.select::<cd_model::Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cd_model::DefCat::PaymentTypes.0,)).unwrap_or_default();
            let names: std::collections::HashMap<i64, String> = s.db.select::<Account>("", ()).unwrap_or_default().into_iter().map(|a| (a.account_num, a.description)).collect();
            egui::Modal::new(egui::Id::unique("auto_pay")).show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(RichText::new("Edit Auto Pay Entry").strong().size(15.0));
                ui.horizontal(|ui| {
                    ui.label("Payment Type");
                    let name = types.iter().find(|d| d.def_num == *pay_type).map(|d| d.item_name.clone()).unwrap_or_default();
                    egui::ComboBox::from_id_salt("ap_type").width(180.0).selected_text(name).show_ui(ui, |ui| {
                        for d in &types {
                            ui.selectable_value(pay_type, d.def_num, &d.item_name);
                        }
                    });
                });
                ui.label("Pick List");
                ui.horizontal_top(|ui| {
                    egui::ScrollArea::vertical().id_salt("ap_list").max_height(120.0).show(ui, |ui| {
                        for (i, n) in accounts.iter().enumerate() {
                            if ui.selectable_label(*sel == Some(i), names.get(n).cloned().unwrap_or_default()).clicked() {
                                *sel = Some(i);
                            }
                        }
                    });
                    ui.vertical(|ui| {
                        add = ui.button("Add").clicked();
                        remove = ui.button("Remove").clicked();
                    });
                });
                if let Some(e) = &err {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                let b = buttons(ui, true);
                ok = b.0;
                cancel = b.1;
                del = b.2;
            });
            if add {
                push = Some(AcctWin::Pick { list: s.account_pick_list().unwrap_or_default(), target: PickTarget::AutoPay });
            }
            if remove {
                match sel.take() {
                    Some(i) if i < accounts.len() => {
                        accounts.remove(i);
                    }
                    _ => new_err = Some("Please select an item first.".into()),
                }
            }
            let (idx, pt, accts) = (*index, *pay_type, accounts.clone());
            if ok || del || cancel {
                if ok {
                    if let Err(e) = cd_core::Session::auto_pay_check(pt, &accts) {
                        new_err = Some(e.0);
                    }
                }
                if new_err.is_none() {
                    st.stack.pop();
                    if let Some(AcctWin::Setup { setup, .. }) = st.stack.last_mut() {
                        let entry = cd_model::AccountingAutoPay { pay_type: pt, pick_list: accts.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","), ..Default::default() };
                        match (ok, del, idx) {
                            (true, _, Some(i)) => setup.auto_pays[i] = entry,
                            (true, _, None) => setup.auto_pays.push(entry),
                            (_, true, Some(i)) => {
                                setup.auto_pays.remove(i);
                            }
                            _ => {}
                        }
                    }
                    st.error = None;
                    return;
                }
            }
        }
        AcctWin::Lock { text } => {
            let mut r = (false, false, false);
            egui::Modal::new(egui::Id::unique("acct_lock")).show(ctx, |ui| {
                ui.set_min_width(320.0);
                ui.label(RichText::new("Lock Accounting").strong().size(15.0));
                ui.label("Transactions on or before this date can't be added or changed.");
                ui.horizontal(|ui| {
                    ui.label("Lock Date");
                    ui.add(TextEdit::singleline(text).desired_width(100.0));
                });
                if let Some(e) = &err {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                r = buttons(ui, false);
            });
            if r.0 {
                let t = text.clone();
                match s.accounting_lock_save(&t) {
                    Ok(()) => done = true,
                    Err(e) => new_err = Some(e.0),
                }
            } else if r.1 {
                done = true;
            }
        }
        AcctWin::Pick { list, target } => {
            let mut chosen: Option<usize> = None;
            let mut cancel = false;
            egui::Modal::new(egui::Id::unique("acct_pick")).show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.label(RichText::new("Select Account").strong().size(15.0));
                let mut g = cd_core::grid::Grid::new("Accounts", &[("Type", 80.0), ("Description", 280.0)]);
                for a in list.iter() {
                    g.add(cd_core::grid::cells([TYPES[a.acct_type.0.clamp(0, 4) as usize].to_string(), a.description.clone()]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(400.0, 360.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "acct_pick_g", &g, None);
                chosen = r.double_clicked.or(r.clicked);
                cancel = ui.button("Cancel").clicked();
            });
            if let Some(i) = chosen {
                picked = Some((list[i].clone(), *target));
            }
            if cancel {
                done = true;
            }
        }
        AcctWin::DepPick { list, selected } => {
            // FormDeposits in selection mode: double-click (or OK) picks; Cancel leaves the transaction alone.
            let mut chosen: Option<usize> = None;
            let mut cancel = false;
            egui::Modal::new(egui::Id::unique("dep_pick")).show(ctx, |ui| {
                ui.set_min_width(300.0);
                ui.label(RichText::new("Deposit Slips").strong().size(15.0));
                // The Clinic column (clinics on) is not built.
                let mut g = cd_core::grid::Grid::new("Deposit Slips", &[("Date", 80.0), ("Amount", 90.0)]);
                for d in list.iter() {
                    g.add(cd_core::grid::cells([cd_core::format::short_date_raw(d.date_deposit), format!("{:.2}", d.amount)]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(320.0, 260.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "dep_pick_grid", &g, *selected);
                if let Some(i) = r.clicked {
                    *selected = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    chosen = Some(i);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(selected.is_some(), Button::new("OK")).clicked() {
                        chosen = *selected;
                    }
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if let Some(i) = chosen {
                let num = list[i].deposit_num;
                st.stack.pop();
                if let Some(AcctWin::Trans { view, .. }) = st.stack.last_mut() {
                    cd_core::Session::transaction_attach_deposit(view, num);
                }
                return;
            }
            if cancel {
                st.stack.pop();
                return;
            }
        }
    }
    if let Some((a, target)) = picked {
        st.stack.pop();
        match (st.stack.last_mut(), target) {
            (Some(AcctWin::Split { account, .. }), PickTarget::Split) => *account = Some(a),
            (Some(AcctWin::Trans { view, .. }), PickTarget::Simple) => view.picked = Some(a),
            (Some(AcctWin::Setup { setup, .. }), PickTarget::DepositAccount) => setup.deposit_accounts.push(a.account_num),
            (Some(AcctWin::Setup { setup, .. }), PickTarget::Income) => setup.income_account = a.account_num,
            (Some(AcctWin::Setup { setup, .. }), PickTarget::CashIncome) => setup.cash_income_account = a.account_num,
            (Some(AcctWin::AutoPay { accounts, .. }), PickTarget::AutoPay) => accounts.push(a.account_num),
            _ => {}
        }
        return;
    }
    if let Some((index, account, debit, credit, memo, check)) = split_done {
        st.stack.pop();
        if let Some(AcctWin::Trans { view, .. }) = st.stack.last_mut() {
            if debit == "DELETE" {
                if let Some(i) = index {
                    view.entries.remove(i);
                }
            } else if let Err(e) = s.journal_entry_set(view, index, account.as_ref(), &debit, &credit, &memo, &check) {
                // Back to the split with the message.
                st.stack.push(AcctWin::Split { index, account, debit, credit, memo, check });
                st.error = Some(e.0);
                return;
            }
        }
        st.error = None;
        return;
    }
    if new_err.is_some() {
        st.error = new_err;
    }
    if let Some(w) = push {
        st.error = None;
        st.stack.push(w);
        return;
    }
    if done {
        st.stack.pop();
        st.error = None;
        refresh_below(s, st);
    }
}
