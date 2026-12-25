//! The statement window (FormStatementOptions for one statement), opened from the Statement button's More Options
//! and by double-clicking a statement in the account: the boxes, Print, Save, Delete and Cancel as 24.3 has them.
use super::account::print_statement;
use cd_core::statements::options::StmtOptions;
use cd_core::Session;
use cd_model::*;
use eframe::egui::{self, vec2, RichText, TextEdit};

pub(super) struct StmtWindow {
    pub o: StmtOptions,
    /// Opened as a new statement (More Options).
    was_new: bool,
    /// Whether the boxes may be changed (SetEnabled: off while the statement is sent).
    enabled: bool,
    ask: Option<Ask>,
    error: Option<String>,
    /// Opened by the Invoice or Limited item, which made the statement: it is deleted unless saved or printed.
    pub from_menu: Option<Statement>,
    /// Closed by Save or Print (DialogResult.OK).
    pub ok: bool,
}

enum Ask {
    /// "Warning.  This will immediately delete the archived copy of the statement.  Continue anyway?"
    Unsend,
    Delete,
}

/// What the window asks of the module when it closes.
pub(super) enum Closed {
    Open,
    /// Closed; the module is filled again (ModuleSelected), with a message to show if any.
    Done(Option<String>),
}

impl StmtWindow {
    pub fn new(o: StmtOptions) -> StmtWindow {
        let enabled = !o.was_sent;
        StmtWindow { was_new: o.is_new, enabled, o, ask: None, error: None, from_menu: None, ok: false }
    }

    /// For a statement the Invoice or Limited item just inserted (StatementCur.IsNew for an invoice).
    pub fn from_menu(o: StmtOptions) -> StmtWindow {
        let st = o.st.clone();
        let mut w = StmtWindow::new(o);
        w.was_new = st.is_invoice;
        w.from_menu = Some(st);
        w
    }

    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) -> Closed {
        let mut closed = Closed::Open;
        let title = if self.o.is_invoice { "Invoice" } else { "Statement" };
        let mut open = true;
        egui::Window::new(title).id(egui::Id::unique("stmt_options")).collapsible(false).resizable(false).open(&mut open).max_size(vec2(560.0, 640.0)).show(ctx, |ui| {
            let en = self.enabled && self.ask.is_none();
            egui::Grid::new("stmt_opts_grid").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                ui.label("Date");
                ui.add_enabled(en, TextEdit::singleline(&mut self.o.date).desired_width(100.0));
                ui.end_row();
                ui.label("Mode");
                ui.add_enabled_ui(en, |ui| {
                    egui::ComboBox::from_id_salt("stmt_mode").selected_text(self.o.mode.name()).show_ui(ui, |ui| {
                        for m in [StatementMode::Mail, StatementMode::InPerson, StatementMode::Email, StatementMode::Electronic] {
                            if ui.selectable_value(&mut self.o.mode, m, m.name()).clicked() {
                                // listMode_Click: electronic statements are always intermingled.
                                if m == StatementMode::Electronic {
                                    self.o.single_patient = false;
                                    self.o.intermingled = true;
                                }
                            }
                        }
                    });
                });
                ui.end_row();
            });
            ui.add_space(4.0);
            let electronic = self.o.mode == StatementMode::Electronic;
            // checkIsSent stays enabled while the statement is sent: unchecking it is how a sent statement is edited.
            if ui.add_enabled(self.ask.is_none(), egui::Checkbox::new(&mut self.o.is_sent.clone(), "Sent")).clicked() {
                if self.o.was_sent && self.o.is_sent {
                    self.ask = Some(Ask::Unsend);
                } else {
                    self.o.is_sent = !self.o.is_sent;
                    Session::stmt_options_sent_checked(&mut self.o);
                }
            }
            ui.add_enabled(en, egui::Checkbox::new(&mut self.o.hide_payment, "Hide payment options"));
            let single_enabled = en && !electronic && !self.o.limited && !self.o.is_super;
            if ui.add_enabled(single_enabled, egui::Checkbox::new(&mut self.o.single_patient, "Single patient only")).clicked() {
                // checkSinglePatient_Click.
                if self.o.single_patient {
                    self.o.intermingled = false;
                } else if self.o.is_invoice {
                    self.o.single_patient = true;
                }
            }
            if !self.o.is_invoice && ui.add_enabled(en && !electronic && !self.o.is_super, egui::Checkbox::new(&mut self.o.intermingled, "Intermingle family members")).clicked() && self.o.intermingled {
                self.o.single_patient = false;
            }
            if self.o.super_visible && ui.add_enabled(en && self.o.super_enabled, egui::Checkbox::new(&mut self.o.is_super, "Send to super family")).clicked() {
                Session::stmt_options_super_checked(&mut self.o);
            }
            if self.o.csv_visible {
                ui.checkbox(&mut self.o.export_csv, "Export as CSV");
            }
            if !self.o.is_invoice && !self.o.limited {
                ui.add_enabled(en, egui::Checkbox::new(&mut self.o.is_receipt, "Receipt"));
            }
            if self.o.limited {
                ui.add_enabled(false, egui::Checkbox::new(&mut true.clone(), "Limited"));
            }
            if self.o.is_invoice {
                ui.label(format!("Invoice number: {}", self.o.st.statement_num));
            }
            if !self.o.is_invoice && !self.o.limited {
                ui.add_space(4.0);
                ui.group(|ui| {
                    ui.label(RichText::new("Date Range").strong());
                    ui.add_enabled(en, egui::Checkbox::new(&mut self.o.since_zero, "Show transactions since the last zero balance"));
                    let dates = en && !self.o.since_zero;
                    ui.horizontal(|ui| {
                        ui.label("From");
                        ui.add_enabled(dates, TextEdit::singleline(&mut self.o.date_start).desired_width(90.0));
                        ui.label("To");
                        ui.add_enabled(dates, TextEdit::singleline(&mut self.o.date_end).desired_width(90.0));
                    });
                    ui.horizontal(|ui| {
                        let today = cd_core::format::short_date(s.today());
                        // butToday / but45days / but90days / butDatesAll.
                        if ui.add_enabled(dates, egui::Button::new("Today")).clicked() {
                            self.o.date_start = today.clone();
                            self.o.date_end = today.clone();
                        }
                        for days in [45, 90] {
                            if ui.add_enabled(dates, egui::Button::new(format!("Last {days} Days"))).clicked() {
                                self.o.date_start = cd_core::format::short_date(s.today() - chrono::Duration::days(days));
                                self.o.date_end = today.clone();
                            }
                        }
                        if ui.add_enabled(dates, egui::Button::new("All")).clicked() {
                            self.o.date_start.clear();
                            self.o.date_end.clear();
                        }
                    });
                });
            }
            ui.add_space(4.0);
            ui.label("Note");
            ui.add(TextEdit::multiline(&mut self.o.note).desired_rows(3).desired_width(500.0).interactive(en));
            ui.label("Bold Note");
            ui.add(TextEdit::multiline(&mut self.o.note_bold).desired_rows(2).desired_width(500.0).interactive(en));
            if let Some(e) = &self.error {
                ui.colored_label(egui::Color32::from_rgb(0xB2, 0x22, 0x22), e);
            }
            ui.add_space(6.0);
            match self.ask {
                Some(Ask::Unsend) => {
                    ui.label("Warning.  This will immediately delete the archived copy of the statement.  Continue anyway?");
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            self.ask = None;
                            match unsend(s, &mut self.o) {
                                Ok(()) => {
                                    self.o.is_sent = false;
                                    self.enabled = true;
                                }
                                Err(e) => self.error = Some(e),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            self.ask = None;
                        }
                    });
                }
                Some(Ask::Delete) => {
                    ui.label("Delete?");
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            self.ask = None;
                            match s.statement_options_delete(&self.o) {
                                Ok(()) => closed = Closed::Done(None),
                                Err(e) => self.error = Some(format!("Error deleting statements.\n{}", e.0)),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            self.ask = None;
                        }
                    });
                }
                None => {
                    ui.horizontal(|ui| {
                        if ui.button("Delete").clicked() {
                            if self.o.is_new {
                                // A statement not saved yet: just closed.
                                closed = self.cancel(s);
                            } else {
                                self.ask = Some(Ask::Delete);
                            }
                        }
                        ui.add_enabled(false, egui::Button::new("Email")).on_disabled_hover_text("Emailing statements is not built yet in this program.");
                        if ui.button("Print").clicked() {
                            match print(s, &mut self.o) {
                                Ok(notice) => {
                                    self.ok = true;
                                    closed = Closed::Done(notice);
                                }
                                Err(e) => self.error = Some(e),
                            }
                        }
                        if ui.button("Save").clicked() {
                            match s.statement_options_save(&mut self.o) {
                                Ok(()) => {
                                    self.ok = true;
                                    closed = Closed::Done(None);
                                }
                                Err(e) => self.error = Some(e.0),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            closed = self.cancel(s);
                        }
                        ui.add_enabled(false, egui::Button::new("Patient Portal")).on_disabled_hover_text("Sending statements to the patient portal is not built yet in this program.");
                    });
                }
            }
        });
        if !open {
            closed = self.cancel(s);
        }
        closed
    }

    fn cancel(&mut self, s: &mut Session) -> Closed {
        if let Err(e) = s.statement_options_cancel(&self.o, self.was_new) {
            self.error = Some(e.0);
            return Closed::Open;
        }
        Closed::Done(None)
    }
}

/// checkIsSent_Click after OK: the archived PDF deleted and detached.
fn unsend(s: &mut Session, o: &mut StmtOptions) -> Result<(), String> {
    if o.st.doc_num != 0 {
        s.stmt_options_unsend(o).map_err(|e| e.0)?;
    }
    Ok(())
}

/// butPrint_Click: the archived PDF opened when the statement is sent and has one; else saved and printed. The
/// message 24.3 shows for a sent statement with no archive comes back.
fn print(s: &mut Session, o: &mut StmtOptions) -> Result<Option<String>, String> {
    let (printed, archived, notice) = s.statement_options_print(o).map_err(|e| e.0)?;
    if let Some(d) = archived {
        // LaunchArchivedPdf: the file written to the temp folder and opened.
        let pat = s.db.select_one::<Patient>(o.st.pat_num).map_err(|e| e.to_string())?.unwrap_or_default();
        let v = s.images_view_for(&pat).map_err(|e| e.0)?;
        let bytes = s.image_bytes(&v, &d).map_err(|_| format!("File not found: {}", d.file_name))?;
        let path = std::env::temp_dir().join(&d.file_name);
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        super::printing::open_file(&path.to_string_lossy())?;
        return Ok(None);
    }
    if let Some(p) = printed {
        print_statement(s, &p.st, &p.sheet, &p.data)?;
    }
    Ok(notice.map(|n| n.to_string()))
}
