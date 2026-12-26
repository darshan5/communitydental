//! Manage > Billing: the billing options window (filters, dunning messages, Save As Default, Create List), the billing
//! list (unsent or sent statements, All, None, Edit, Go To, Refresh, the delete-unsent question on close) and the
//! statement window.
use super::shell::Main;
use super::widgets;
use super::printing;
use super::Outcome;
use cd_core::billing::{mode_name, modes, BillRow, BillingLists, BillingOptions, BillingStart, FilingChoice, StatementEdit};
use cd_core::grid::{cells, Grid};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

pub(super) struct BillListState {
    pub(super) sent: bool,
    by_name: bool,
    from: String,
    to: String,
    pub(super) rows: Vec<BillRow>,
    pub(super) selected: Vec<usize>,
    /// The clinic picker (clinics on): All, then the user's clinics; the clinics picked, or All.
    pub(super) clinic_choices: Vec<(i64, String)>,
    pub(super) clinics: Vec<i64>,
    pub(super) all_clinics: bool,
}

/// A multi-select clinic picker (ComboBoxClinicPicker with IsMultiSelect): All (-2) or any of the clinics.
/// True when the choice changed.
fn clinic_multi(ui: &mut egui::Ui, id: &str, choices: &[(i64, String)], sel: &mut Vec<i64>, all: &mut bool) -> bool {
    let text = if *all {
        "All".to_string()
    } else {
        let names: Vec<String> = choices.iter().filter(|c| sel.contains(&c.0)).map(|c| c.1.clone()).collect();
        if names.is_empty() { String::new() } else if names.join(",").len() > 30 { "Multiple".into() } else { names.join(",") }
    };
    let mut changed = false;
    ComboBox::from_id_salt(id).selected_text(text).width(220.0).show_ui(ui, |ui| {
        for (n, name) in choices {
            if *n == cd_core::clinics_setup::ALL {
                if ui.selectable_label(*all, name).clicked() {
                    *all = true;
                    sel.clear();
                    changed = true;
                }
                continue;
            }
            let on = !*all && sel.contains(n);
            if ui.selectable_label(on, name).clicked() {
                if *all {
                    *all = false;
                    sel.clear();
                }
                if on {
                    sel.retain(|x| x != n);
                } else {
                    sel.push(*n);
                }
                changed = true;
            }
        }
    });
    changed
}

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    DeleteUnsent,
    DeleteStatement,
    Unsend,
}

#[derive(Default)]
pub(super) struct BillingState {
    pub(super) options: Option<(BillingOptions, BillingLists)>,
    pub(super) list: Option<BillListState>,
    pub(super) stmt: Option<StatementEdit>,
    /// The one-statement window (FormStatementOptions with StatementCur) for an invoice, limited or super statement.
    pub(super) one: Option<super::statement_options::StmtWindow>,
    ask: Option<Ask>,
    pub(super) error: Option<String>,
    pub(crate) notice: Option<String>,
    show_since_zero: bool,
    /// Send's questions still to answer (the history answer recorded when that one is asked), then the send.
    send: Option<SendFlow>,
    /// Send's closing message with skipped patients: Yes shows the list.
    send_skipped: Option<(String, String)>,
    /// The Printed= / E-mailed= / SentElect= / Texted= counts of the last Send.
    pub(super) send_counts: (usize, usize, usize, usize),
}

struct SendFlow {
    nums: Vec<i64>,
    questions: Vec<String>,
    history_asked: bool,
}

fn buttons(ui: &mut egui::Ui, save: &str) -> (bool, bool) {
    let (mut ok, mut cancel) = (false, false);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
            ok = ui.add(Button::new(RichText::new(save).strong()).min_size(vec2(100.0, 26.0))).clicked();
        });
    });
    (ok, cancel)
}

fn tri(ui: &mut egui::Ui, v: &mut Option<bool>, label: &str, enabled: bool) {
    let mut b = v.unwrap_or(false);
    let text = if v.is_none() { format!("{label} (varies)") } else { label.to_string() };
    if ui.add_enabled(enabled, egui::Checkbox::new(&mut b, text)).changed() {
        *v = Some(b);
    }
}

impl BillListState {
    fn new() -> Self {
        BillListState { sent: false, by_name: false, from: String::new(), to: String::new(), rows: vec![], selected: vec![], clinic_choices: vec![], clinics: vec![], all_clinics: true }
    }

    /// FormBilling with its clinic picker (All plus the user's clinics, no Unassigned): the clinics passed in that it
    /// lists, else All.
    fn with_clinics(s: &mut cd_core::Session, clinics: &[i64], all: bool) -> Result<Self, String> {
        let mut l = Self::new();
        if cd_core::clinics::enabled(&mut s.db).map_err(|e| e.0)? {
            let user = s.user.clone();
            let (choices, _) = cd_core::clinics_setup::picker(&mut s.db, &user, true, false, "Unassigned").map_err(|e| e.0)?;
            l.clinic_choices = choices;
            let kept: Vec<i64> = clinics.iter().copied().filter(|c| l.clinic_choices.iter().any(|x| x.0 == *c && *c != cd_core::clinics_setup::ALL)).collect();
            l.all_clinics = all || kept.is_empty();
            l.clinics = if l.all_clinics { vec![] } else { kept };
        }
        Ok(l)
    }

    fn fill(&mut self, s: &mut cd_core::Session, initial: bool) -> Result<(), String> {
        let keep: Vec<i64> = self.selected.iter().filter_map(|i| self.rows.get(*i)).map(|r| r.statement_num).collect();
        // ListClinicNumsSelected: every clinic listed for All.
        let clinics: Vec<i64> = if self.clinic_choices.is_empty() {
            vec![]
        } else if self.all_clinics {
            self.clinic_choices.iter().map(|c| c.0).filter(|c| *c != cd_core::clinics_setup::ALL).collect()
        } else {
            self.clinics.clone()
        };
        self.rows = s.billing_list_clinics(self.sent, self.by_name, &self.from, &self.to, &clinics).map_err(|e| e.0)?;
        self.selected = if initial { (0..self.rows.len()).collect() } else { self.rows.iter().enumerate().filter(|(_, r)| keep.contains(&r.statement_num)).map(|(i, _)| i).collect() };
        Ok(())
    }
}

impl Main {
    pub(super) fn open_billing(&mut self) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let start = self.session.billing_open_start().map_err(|e| e.0)?;
        let mut st = BillingState::default();
        match start {
            BillingStart::List(clinics) => {
                let mut l = BillListState::with_clinics(&mut self.session, &clinics, false)?;
                l.fill(&mut self.session, true)?;
                st.list = Some(l);
            }
            BillingStart::Options => st.options = Some(self.session.billing_options_open().map_err(|e| e.0)?),
        }
        self.billing = Some(Box::new(st));
        Ok(())
    }

    pub(super) fn show_billing(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(b) = &mut self.billing else { return Ok(()) };
        let s = &mut self.session;
        let mut goto: Option<i64> = None;
        if let Some(msg) = b.notice.clone() {
            egui::Modal::new(egui::Id::unique("billing_notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&msg);
                if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                    b.notice = None;
                }
            });
            return Ok(());
        }
        if let Some((msg, list)) = b.send_skipped.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("billing_send_skipped")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&msg);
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
                b.send_skipped = None;
                if a {
                    b.notice = Some(list);
                }
            }
            return Ok(());
        }
        if let Some(f) = &mut b.send {
            if let Some(q) = f.questions.first().cloned() {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("billing_send_ask")).show(ctx, |ui| {
                    ui.set_max_width(460.0);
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
                    Some(true) => {
                        if q == cd_core::billing_send::HISTORY_QUESTION {
                            f.history_asked = true;
                        }
                        f.questions.remove(0);
                    }
                    Some(false) => b.send = None,
                    None => {}
                }
                return Ok(());
            }
            let f = b.send.take().unwrap();
            match s.billing_send(&f.nums, f.history_asked) {
                Ok(r) => {
                    b.send_counts = (r.printed, r.emailed, r.sent_elect, r.texted);
                    if let Some(p) = &r.stopped {
                        b.notice = Some(p.clone());
                    } else if r.skipped.is_empty() {
                        b.notice = Some(r.message.clone());
                    } else {
                        b.send_skipped = Some((r.message.clone(), r.skipped_list.clone()));
                    }
                    // The master document (the mailed and in-person statements) saved to a temporary file and opened
                    // for printing from the PDF program, as 24.3 does.
                    if let Some(pdf) = &r.master_pdf {
                        let path = std::env::temp_dir().join(format!("{}.pdf", cd_core::tasks_edit::client_now().format("%Y%m%d%H%M%S%f")));
                        let opened = std::fs::write(&path, pdf).map_err(|e| e.to_string()).and_then(|_| printing::open_file(&path.to_string_lossy()));
                        if let Err(e) = opened {
                            b.error = Some(format!("Error: Please make sure Adobe Reader is installed.{e}"));
                        }
                    }
                }
                Err(e) => b.error = Some(e.0),
            }
            if let Some(l) = &mut b.list {
                if let Err(e) = l.fill(s, false) {
                    b.error = Some(e);
                }
            }
            return Ok(());
        }
        if let Some(a) = b.ask {
            let mut answer: Option<Option<bool>> = None;
            egui::Modal::new(egui::Id::unique("billing_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(match a {
                    Ask::DeleteUnsent => "You may leave this window open while you work.  If you do close it, do you want to delete all unsent bills?",
                    Ask::DeleteStatement => "Delete?",
                    Ask::Unsend => "Warning.  This will immediately delete the archived copy of the statement.  Continue anyway?",
                });
                ui.horizontal(|ui| {
                    if a == Ask::DeleteUnsent {
                        if ui.button("Yes").clicked() {
                            answer = Some(Some(true));
                        }
                        if ui.button("No").clicked() {
                            answer = Some(Some(false));
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(None);
                        }
                    } else {
                        if ui.button("OK").clicked() {
                            answer = Some(Some(true));
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(Some(false));
                        }
                    }
                });
            });
            let Some(ans) = answer else { return Ok(()) };
            b.ask = None;
            match (a, ans) {
                (Ask::DeleteUnsent, Some(true)) => {
                    let rows = b.list.as_ref().map(|l| l.rows.clone()).unwrap_or_default();
                    match s.billing_delete_unsent(&rows) {
                        Ok(n) => {
                            b.list = None;
                            b.notice = Some(format!("Unsent statements deleted: {n}"));
                        }
                        Err(e) => b.error = Some(e.0),
                    }
                }
                (Ask::DeleteUnsent, Some(false)) => b.list = None,
                (Ask::DeleteStatement, Some(true)) => {
                    if let Some(e) = b.stmt.take() {
                        if let Err(err) = s.statement_delete(&e) {
                            b.error = Some(err.0);
                            b.stmt = Some(e);
                        } else if let Some(l) = &mut b.list {
                            if let Err(err) = l.fill(s, false) {
                                b.error = Some(err);
                            }
                        }
                    }
                }
                (Ask::Unsend, Some(true)) => {
                    if let Some(e) = &mut b.stmt {
                        if let Err(err) = s.statement_unsend(e) {
                            b.error = Some(err.0);
                        }
                    }
                }
                _ => {}
            }
            if b.list.is_none() && b.options.is_none() && b.notice.is_none() {
                self.billing = None;
            }
            return Ok(());
        }
        // The one-statement window, over the list: the list fills again when it closes.
        if let Some(w) = &mut b.one {
            if let super::statement_options::Closed::Done(msg) = w.show(ctx, s) {
                b.one = None;
                if let Some(l) = &mut b.list {
                    if let Err(e) = l.fill(s, false) {
                        b.error = Some(e);
                    }
                }
                if let Some(m) = msg {
                    b.notice = Some(m);
                }
            }
            return Ok(());
        }
        // The statement window, over the list.
        if let Some(e) = &mut b.stmt {
            let (mut save, mut cancel, mut delete, mut unsend) = (false, false, false, false);
            let locked = e.is_sent == Some(true) && e.was_sent;
            egui::Modal::new(egui::Id::unique("billing_stmt")).show(ctx, |ui| {
                ui.set_min_width(520.0);
                let title = if e.statements.len() == 1 { "Statement".to_string() } else { format!("Statements ({})", e.statements.len()) };
                ui.label(RichText::new(title).strong().size(15.0));
                egui::Grid::new("stmt_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Date");
                    ui.add_enabled(!locked, TextEdit::singleline(&mut e.date).desired_width(110.0));
                    ui.end_row();
                    ui.label("Mode");
                    let name = e.mode.map_or("(varies)", mode_name);
                    ui.add_enabled_ui(!locked, |ui| {
                        ComboBox::from_id_salt("stmt_mode").selected_text(name).show_ui(ui, |ui| {
                            for m in modes() {
                                if ui.selectable_label(e.mode == Some(*m), mode_name(*m)).clicked() {
                                    e.mode = Some(*m);
                                    // listMode_Click: electronic is intermingled; from billing, never single patient.
                                    if *m == cd_model::StatementMode::Electronic {
                                        e.intermingled = Some(true);
                                    }
                                    if e.from_billing {
                                        e.single_patient = Some(false);
                                    }
                                }
                            }
                        });
                    });
                    ui.end_row();
                    ui.label("Date Range");
                    ui.horizontal(|ui| {
                        ui.add_enabled(!locked && !e.show_since_zero, TextEdit::singleline(&mut e.date_start).desired_width(100.0));
                        ui.label("to");
                        ui.add_enabled(!locked && !e.show_since_zero, TextEdit::singleline(&mut e.date_end).desired_width(100.0));
                    });
                    ui.end_row();
                });
                ui.horizontal_wrapped(|ui| {
                    let mut sent = e.is_sent.unwrap_or(false);
                    let label = if e.is_sent.is_none() { "Sent (varies)" } else { "Sent" };
                    if ui.checkbox(&mut sent, label).changed() {
                        if e.was_sent && !sent {
                            unsend = true;
                        } else {
                            e.is_sent = Some(sent);
                        }
                    }
                    tri(ui, &mut e.hide_payment, "Hide payment options", !locked);
                    let before_single = e.single_patient;
                    tri(ui, &mut e.single_patient, "Single patient only", !locked && e.mode != Some(cd_model::StatementMode::Electronic) && !e.from_billing);
                    if e.single_patient == Some(true) && before_single != Some(true) {
                        e.intermingled = Some(false);
                    }
                    let before_inter = e.intermingled;
                    tri(ui, &mut e.intermingled, "Intermingle family members", !locked && e.mode != Some(cd_model::StatementMode::Electronic));
                    if e.intermingled == Some(true) && before_inter != Some(true) {
                        e.single_patient = Some(false);
                    }
                    tri(ui, &mut e.is_receipt, "Receipt", !locked);
                    ui.add_enabled(!locked, egui::Checkbox::new(&mut e.show_since_zero, "Show transactions since balance was zero"));
                });
                ui.label("Note");
                ui.add_enabled(!locked, TextEdit::multiline(&mut e.note).desired_width(500.0).desired_rows(4));
                ui.label("Bold Note");
                ui.add_enabled(!locked, TextEdit::multiline(&mut e.note_bold).desired_width(500.0).desired_rows(2));
                ui.horizontal(|ui| {
                    delete = ui.button("Delete").clicked();
                    ui.add_enabled(false, Button::new("Print")).on_disabled_hover_text("Not built yet.");
                    ui.add_enabled(false, Button::new("Email")).on_disabled_hover_text("Not built yet.");
                    ui.add_enabled(false, Button::new("Preview")).on_disabled_hover_text("Not built yet.");
                });
                let (ok, c) = buttons(ui, "Save");
                save = ok;
                cancel = c;
            });
            if unsend {
                b.ask = Some(Ask::Unsend);
            } else if delete {
                b.ask = Some(Ask::DeleteStatement);
            } else if save {
                match s.statement_save(e) {
                    Ok(()) => {
                        b.stmt = None;
                        if let Some(l) = &mut b.list {
                            if let Err(err) = l.fill(s, false) {
                                b.error = Some(err);
                            }
                        }
                    }
                    Err(err) => b.error = Some(err.0),
                }
            } else if cancel {
                let _ = s.statement_cancel();
                b.stmt = None;
                if let Some(l) = &mut b.list {
                    let _ = l.fill(s, false);
                }
            }
            if let Some(err) = b.error.take() {
                b.notice = Some(err);
            }
            return Ok(());
        }
        // The options window.
        if let Some((o, lists)) = &mut b.options {
            let (mut create, mut cancel, mut save_default, mut show_list) = (false, false, false, false);
            let mut clinics_changed: Option<(Vec<i64>, bool)> = None;
            let (mut open_dun, mut open_defaults) = (false, false);
            egui::Modal::new(egui::Id::unique("billing_options")).show(ctx, |ui| {
                ui.set_min_width(900.0);
                ui.label(RichText::new("Billing Options").strong().size(16.0));
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(430.0);
                        ui.group(|ui| {
                            ui.label(RichText::new("Filter").strong());
                            egui::Grid::new("bill_filter").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                                ui.label("Include anyone not billed since");
                                ui.add(TextEdit::singleline(&mut o.last_statement).desired_width(100.0));
                                ui.end_row();
                                ui.label("Age of Account");
                                let ages = ["Any Balance", "Over 30 Days", "Over 60 Days", "Over 90 Days"];
                                ComboBox::from_id_salt("bill_age").selected_text(ages[o.age]).show_ui(ui, |ui| {
                                    for (i, a) in ages.iter().enumerate() {
                                        ui.selectable_value(&mut o.age, i, *a);
                                    }
                                });
                                ui.end_row();
                                ui.label("Exclude if Balance is less than");
                                ui.add(TextEdit::singleline(&mut o.exclude_less_than).desired_width(80.0));
                                ui.end_row();
                                ui.label("Billing Types");
                                ui.vertical(|ui| {
                                    if ui.selectable_label(o.bill_types.is_empty(), "(all)").clicked() {
                                        o.bill_types.clear();
                                    }
                                    for d in &lists.bill_types {
                                        let on = o.bill_types.contains(&d.def_num);
                                        if ui.selectable_label(on, &d.item_name).clicked() {
                                            if on {
                                                o.bill_types.retain(|x| *x != d.def_num);
                                            } else {
                                                o.bill_types.push(d.def_num);
                                            }
                                        }
                                    }
                                });
                                ui.end_row();
                                ui.label("Exclude Ins Filing Codes");
                                let name = match &o.filing_codes {
                                    FilingChoice::None => "None".to_string(),
                                    FilingChoice::All => "(all)".to_string(),
                                    FilingChoice::Some(v) => format!("{} chosen", v.len()),
                                };
                                ComboBox::from_id_salt("bill_codes").selected_text(name).show_ui(ui, |ui| {
                                    if ui.selectable_label(o.filing_codes == FilingChoice::None, "None").clicked() {
                                        o.filing_codes = FilingChoice::None;
                                    }
                                    if !lists.filing_codes.is_empty() && ui.selectable_label(o.filing_codes == FilingChoice::All, "(all)").clicked() {
                                        o.filing_codes = FilingChoice::All;
                                    }
                                    for (n, desc) in &lists.filing_codes {
                                        let on = matches!(&o.filing_codes, FilingChoice::Some(v) if v.contains(n));
                                        if ui.selectable_label(on, desc).clicked() {
                                            let mut v = match &o.filing_codes {
                                                FilingChoice::Some(v) => v.clone(),
                                                _ => vec![],
                                            };
                                            if on {
                                                v.retain(|x| x != n);
                                            } else {
                                                v.push(*n);
                                            }
                                            o.filing_codes = if v.is_empty() { FilingChoice::None } else { FilingChoice::Some(v) };
                                        }
                                    }
                                });
                                ui.end_row();
                            });
                            ui.checkbox(&mut o.include_changed, "Include any accounts with insurance payments, procedures, or payplan charges since the last bill");
                            ui.checkbox(&mut o.show_negative, "Show negative balances (credits)");
                            ui.checkbox(&mut o.bad_address, "Exclude bad addresses (no zipcode)");
                            ui.checkbox(&mut o.exclude_inactive, "Exclude inactive families");
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut o.exclude_ins_pending, "Exclude if insurance pending").changed() && !o.exclude_ins_pending {
                                    o.days_ins_pending = "0".into();
                                }
                                ui.label("days");
                                ui.add_enabled(o.exclude_ins_pending, TextEdit::singleline(&mut o.days_ins_pending).desired_width(40.0));
                            });
                            ui.checkbox(&mut o.exclude_if_procs, "Exclude if unsent procedures");
                            ui.checkbox(&mut o.ignore_in_person, "Ignore walkout (InPerson) statements");
                            if lists.show_super_fam {
                                ui.checkbox(&mut o.super_fam, "Group by super family");
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        ui.group(|ui| {
                            ui.label(RichText::new("Account History").strong());
                            if ui.checkbox(&mut o.show_since_zero, "Show transactions since balance was zero").changed() {}
                            ui.horizontal(|ui| {
                                ui.label("From");
                                ui.add_enabled(!o.show_since_zero, TextEdit::singleline(&mut o.date_start).desired_width(100.0));
                                ui.label("To");
                                ui.add_enabled(!o.show_since_zero, TextEdit::singleline(&mut o.date_end).desired_width(100.0));
                            });
                            ui.horizontal(|ui| {
                                let today = s.today();
                                for (label, days) in [("Last 30 Days", Some(30)), ("Last 45 Days", Some(45)), ("Last 90 Days", Some(90)), ("All Dates", None)] {
                                    if ui.button(label).clicked() {
                                        o.show_since_zero = false;
                                        o.date_start = days.map_or(String::new(), |d| cd_core::format::short_date_raw(today - chrono::Duration::days(d)));
                                        o.date_end = cd_core::format::short_date_raw(today);
                                    }
                                }
                            });
                            if ui.checkbox(&mut o.intermingled, "Intermingle family members").changed() && o.intermingled {
                                o.single_patient = false;
                            }
                            if ui.checkbox(&mut o.single_patient, "Single patient only").changed() && o.single_patient {
                                o.intermingled = false;
                            }
                        });
                        ui.label("General Message (in addition to any dunning messages below)");
                        if cd_core::Session::billing_note_visible(o) {
                            super::spell::note(ui, &mut o.note, |t| t.desired_width(440.0).desired_rows(3));
                        } else {
                            ui.label("Practice General Message or Clinic General message(s) will be used, filter for only one clinic to see message");
                        }
                        ui.label(RichText::new("Dunning Messages").strong());
                        let mut g = Grid::new("", &[("Billing Type", 80.0), ("Aging", 70.0), ("Ins", 40.0), ("Message", 120.0), ("Bold Message", 100.0), ("Email", 40.0)]);
                        for r in &lists.dunning_rows {
                            g.add(cells(r.clone()));
                        }
                        let (rect, _) = ui.allocate_exact_size(vec2(440.0, 170.0), egui::Sense::hover());
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                        widgets::grid(&mut child, "bill_dunning", &g, None);
                        ui.horizontal(|ui| {
                            open_dun = ui.button("Setup Dunning Messages").clicked();
                            open_defaults = ui.button("Defaults").clicked();
                        });
                    });
                });
                if !lists.clinic_choices.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label("Clinics");
                        let (mut sel, mut all) = (if o.all_clinics { vec![] } else { o.clinics.clone() }, o.all_clinics);
                        if clinic_multi(ui, "bill_clinics", &lists.clinic_choices, &mut sel, &mut all) {
                            clinics_changed = Some((sel, all));
                        }
                        if o.clinics.len() > 1 {
                            ui.checkbox(&mut o.use_clinic_defaults, "Use clinic default billing options");
                        }
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let save_hint = if lists.clinic_choices.is_empty() { "(except the date at the top)" } else { "(except the date at the top and clinic at the bottom)" };
                    save_default = ui.add_enabled(o.clinics.len() <= 1, Button::new("Save As Default")).on_hover_text(save_hint).clicked();
                    show_list = ui.button("Undo Billing / Show List").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        create = ui.add(Button::new(RichText::new("Create List").strong()).min_size(vec2(110.0, 26.0))).clicked();
                    });
                });
            });
            if open_dun {
                return self.open_dunning_setup();
            }
            if open_defaults {
                return self.open_billing_defaults(false, true);
            }
            if let Some((sel, all)) = clinics_changed {
                if let Err(e) = s.billing_clinics_set(o, lists, &sel, all) {
                    b.notice = Some(e.0);
                }
                return Ok(());
            }
            if save_default {
                match s.billing_save_defaults(o) {
                    Ok(()) => b.notice = Some("Settings saved.".into()),
                    Err(e) => b.notice = Some(e.0),
                }
            } else if show_list {
                b.notice = Some("When the billing list comes up, use the radio button at the top to show the 'Sent' bills.\r\nThen, change their status back to unsent.\r\nYou can edit them as a group using the button at the right.".into());
                b.show_since_zero = o.show_since_zero;
                // ShowBilling with what ShowBillingOptions passed in: the current clinic (Create List hasn't set the choice).
                b.options = None;
                let mut l = BillListState::with_clinics(s, &[cd_core::clinics::current()], false)?;
                l.fill(s, true)?;
                b.list = Some(l);
            } else if create {
                match s.billing_create_clinics(o, lists) {
                    Ok(r) if r.count == 0 => {
                        if let Some(m) = r.message {
                            b.notice = Some(m);
                        }
                    }
                    Ok(r) => {
                        b.show_since_zero = o.show_since_zero;
                        let (clinics, all) = (o.clinics.clone(), o.all_clinics);
                        b.options = None;
                        let mut l = BillListState::with_clinics(s, &clinics, all)?;
                        l.fill(s, true)?;
                        b.list = Some(l);
                        // Several clinics: the Billing List Results message.
                        if let Some(m) = r.message {
                            b.notice = Some(m);
                        }
                    }
                    Err(e) => b.notice = Some(e.0),
                }
            } else if cancel {
                self.billing = None;
            }
            return Ok(());
        }
        // The billing list.
        let Some(l) = &mut b.list else {
            self.billing = None;
            return Ok(());
        };
        let mut open = true;
        let (mut refill, mut edit, mut close_btn) = (false, false, false);
        let mut send_btn = false;
        let mut defaults_btn = false;
        let send_counts = b.send_counts;
        let mut toggled: Option<(usize, bool)> = None;
        let mut dbl: Option<usize> = None;
        let mut sel_all: Option<bool> = None;
        let mut goto_sel = false;
        let dont_subtract = s.db.pref("BalancesDontSubtractIns").ok().flatten().as_deref() == Some("1");
        egui::Window::new("Billing").id(egui::Id::unique("billing_list")).default_size([860.0, 600.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.radio(!l.sent, "Unsent").clicked() && l.sent {
                    l.sent = false;
                    refill = true;
                }
                if ui.radio(l.sent, "Sent").clicked() && !l.sent {
                    l.sent = true;
                    let today = cd_core::format::short_date_raw(s.today());
                    l.from = today.clone();
                    l.to = today;
                    refill = true;
                }
                ui.separator();
                ui.label("Order by");
                ComboBox::from_id_salt("bill_order").selected_text(if l.by_name { "PatientName" } else { "BillingType" }).show_ui(ui, |ui| {
                    refill |= ui.selectable_value(&mut l.by_name, false, "BillingType").clicked();
                    refill |= ui.selectable_value(&mut l.by_name, true, "PatientName").clicked();
                });
                ui.separator();
                if !l.clinic_choices.is_empty() {
                    ui.separator();
                    ui.label("Clinics");
                    let choices = l.clinic_choices.clone();
                    if clinic_multi(ui, "bill_list_clinics", &choices, &mut l.clinics, &mut l.all_clinics) {
                        refill = true;
                    }
                }
                ui.separator();
                ui.label("Statement dates");
                ui.add(TextEdit::singleline(&mut l.from).desired_width(90.0));
                ui.label("to");
                ui.add(TextEdit::singleline(&mut l.to).desired_width(90.0));
                if ui.button("Refresh").clicked() {
                    refill = true;
                }
            });
            let cols: Vec<(&str, f32)> = vec![("Name", 180.0), ("BillType", 110.0), ("Mode", 80.0), ("LastStatement", 100.0), ("BalTot", 70.0), ("-InsEst", 70.0), ("=AmtDue", 70.0), ("PayPlanDue", 70.0)];
            let mut g = Grid::new("", &cols);
            for r in &l.rows {
                let mut c = r.cells.clone();
                if dont_subtract {
                    c[6] = String::new();
                }
                g.add(cells(c));
            }
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 150.0, ui.available_height() - 30.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = l.selected.clone();
                let r = widgets::grid_with(&mut child, "bill_rows", &g, |i| sel.contains(&i));
                let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                if let Some(i) = r.double_clicked {
                    dbl = Some(i);
                } else if let Some(i) = r.clicked {
                    toggled = Some((i, ctrl));
                }
                ui.vertical(|ui| {
                    if ui.add(Button::new("All").min_size(vec2(130.0, 26.0))).clicked() {
                        sel_all = Some(true);
                    }
                    if ui.add(Button::new("None").min_size(vec2(130.0, 26.0))).clicked() {
                        sel_all = Some(false);
                    }
                    ui.add_space(8.0);
                    edit = ui.add(Button::new("Edit Selected").min_size(vec2(130.0, 26.0))).clicked();
                    goto_sel = ui.add(Button::new("Go To Account").min_size(vec2(130.0, 26.0))).clicked();
                    ui.add_space(8.0);
                    ui.add_enabled(false, Button::new("Print List").min_size(vec2(130.0, 26.0))).on_disabled_hover_text("Not built yet.");
                    send_btn = ui.add(Button::new("Send").min_size(vec2(130.0, 26.0))).clicked();
                    ui.add_space(8.0);
                    defaults_btn = ui.add(Button::new("Defaults").min_size(vec2(130.0, 26.0))).clicked();
                    ui.add_space(8.0);
                    close_btn = ui.add(Button::new("Close").min_size(vec2(130.0, 26.0))).clicked();
                });
            });
            ui.horizontal(|ui| {
                ui.label(format!("Total={}", l.rows.len()));
                ui.label(format!("Selected={}", l.selected.len()));
                let (p, e, el, t) = send_counts;
                ui.label(format!("Printed={p}  E-mailed={e}  SentElect={el}  Texted={t}"));
            });
        });
        if let Some(all) = sel_all {
            l.selected = if all { (0..l.rows.len()).collect() } else { vec![] };
        }
        if let Some((i, add)) = toggled {
            if add {
                if let Some(k) = l.selected.iter().position(|x| *x == i) {
                    l.selected.remove(k);
                } else {
                    l.selected.push(i);
                }
            } else {
                l.selected = vec![i];
            }
        }
        if refill {
            let valid = |t: &str| t.trim().is_empty() || cd_core::format::parse_short_date(t).is_some();
            if !valid(&l.from) || !valid(&l.to) {
                b.notice = Some("Please fix data entry errors first.".into());
            } else if let Err(e) = l.fill(s, false) {
                b.notice = Some(e);
            }
        }
        if let Some(i) = dbl {
            if let Some(r) = l.rows.get(i) {
                let num = r.statement_num;
                if let Err(e) = open_picked(b_one(&mut b.one, &mut b.stmt), s, &[num], b.show_since_zero) {
                    b.notice = Some(e);
                    let _ = l.fill(s, false);
                }
            }
        }
        if defaults_btn {
            return self.open_billing_defaults(true, false);
        }
        if send_btn {
            // butSend_Click: the selected rows in grid order.
            let mut idx = l.selected.clone();
            idx.sort();
            let nums: Vec<i64> = idx.iter().filter_map(|i| l.rows.get(*i)).map(|r| r.statement_num).collect();
            match s.billing_send_check(&nums) {
                Ok(cd_core::billing_send::SendCheck::NothingSelected) => b.notice = Some("Please select items first.".into()),
                Ok(cd_core::billing_send::SendCheck::NotBuilt(m)) => b.notice = Some(m),
                Ok(cd_core::billing_send::SendCheck::Ask(mut qs)) => {
                    b.send_counts = (0, 0, 0, 0);
                    match s.billing_send_history_question(&nums, false) {
                        Ok(true) => qs.push(cd_core::billing_send::HISTORY_QUESTION.to_string()),
                        Ok(false) => {}
                        Err(e) => b.error = Some(e.0),
                    }
                    b.send = Some(SendFlow { nums, questions: qs, history_asked: false });
                }
                Err(e) => b.error = Some(e.0),
            }
            return Ok(());
        }
        if edit {
            if l.selected.is_empty() {
                b.notice = Some("Please select one or more bills first.".into());
            } else {
                let nums: Vec<i64> = l.selected.iter().filter_map(|i| l.rows.get(*i)).map(|r| r.statement_num).collect();
                match open_picked(b_one(&mut b.one, &mut b.stmt), s, &nums, b.show_since_zero) {
                    Ok(Some(w)) => b.notice = Some(w),
                    Ok(None) => {}
                    Err(e) => b.notice = Some(e),
                }
            }
        }
        if goto_sel {
            match l.selected.first().and_then(|i| l.rows.get(*i)) {
                Some(r) => goto = Some(r.pat_num),
                None => b.notice = Some("Please select one bill first.".into()),
            }
        }
        if !open || close_btn {
            if l.sent || l.rows.is_empty() {
                self.billing = None;
            } else {
                b.ask = Some(Ask::DeleteUnsent);
            }
        }
        if let Some(p) = goto {
            self.select_patient_num(p)?;
            self.switch_module(super::shell::Module::Account)?;
        }
        let _ = Color32::DARK_RED;
        Ok(())
    }
}

fn b_one<'a>(one: &'a mut Option<super::statement_options::StmtWindow>, stmt: &'a mut Option<StatementEdit>) -> (&'a mut Option<super::statement_options::StmtWindow>, &'a mut Option<StatementEdit>) {
    (one, stmt)
}

/// butEdit_Click / gridBill_CellDoubleClick: one statement opens FormStatementOptions with StatementCur (the
/// one-statement window for invoices, limited and super statements), several the list window. The warning about
/// skipped Limited (Custom) statements comes back to show.
fn open_picked(
    (one, stmt): (&mut Option<super::statement_options::StmtWindow>, &mut Option<StatementEdit>),
    s: &mut cd_core::Session,
    nums: &[i64],
    since_zero: bool,
) -> Result<Option<String>, String> {
    let (st, warning) = match s.billing_edit_pick(nums).map_err(|e| e.0)? {
        cd_core::billing::BillingEditPick::One(st) => (st, None),
        cd_core::billing::BillingEditPick::OneAfter(st, w) => (st, w),
        cd_core::billing::BillingEditPick::Many(list, w) => {
            *stmt = Some(s.statement_open(&list, since_zero).map_err(|e| e.0)?);
            return Ok(w);
        }
    };
    if cd_core::Session::billing_uses_one_window(&st) {
        let mut o = s.statement_options_open(st, false).map_err(|e| e.0)?;
        o.since_zero = since_zero;
        *one = Some(super::statement_options::StmtWindow::new(o));
    } else {
        *stmt = Some(s.statement_open(&[st.statement_num], since_zero).map_err(|e| e.0)?);
    }
    Ok(warning)
}
