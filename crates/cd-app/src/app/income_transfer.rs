//! The Income Transfer Manager (FormIncomeTransferManage in 24.3), from the Account module's Payment drop-down: the
//! family's transfer payments, the pat/prov/clinic groups that don't balance (with Show Breakdown), the "as of" date,
//! and Transfer (rigorous) and FIFO, which make one transfer payment each.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::Grid;
use cd_core::income_transfer::TransferManager;
use cd_core::Session;
use eframe::egui::{self, Button, RichText, TextEdit};

pub(super) struct TransferWindow {
    pub m: TransferManager,
    pub date_text: String,
    pub messages: Vec<String>,
    /// A transfer double-clicked: the payment window opens on it, then the window refreshes.
    pub open_pay: Option<i64>,
    pub waiting: bool,
}

pub(super) enum Closed {
    Open,
    Closed,
}

impl TransferWindow {
    fn open(s: &mut Session, pat_num: i64) -> cd_core::Result<TransferWindow> {
        let m = s.transfer_manager_open(pat_num)?;
        let date_text = cd_core::format::short_date(m.as_of);
        Ok(TransferWindow { m, date_text, messages: vec![], open_pay: None, waiting: false })
    }

    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) -> Closed {
        let mut result = Closed::Open;
        let mut open = true;
        let (mut transfer, mut fifo, mut close, mut refill) = (false, false, false, false);
        let modal = !self.messages.is_empty();
        egui::Window::new("Income Transfer Manager")
            .id(egui::Id::unique("income_transfer"))
            .default_size([1000.0, 560.0])
            .max_height(ctx.content_rect().height() - 40.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!modal, |ui| {
                    ui.horizontal_top(|ui| {
                        // Transfers.
                        ui.vertical(|ui| {
                            ui.set_width(260.0);
                            ui.set_height(470.0);
                            let mut cols: Vec<(&str, f32)> = vec![("Date", 65.0)];
                            if self.m.clinics_on {
                                cols.push(("Clinic", 80.0));
                            }
                            cols.push(("Paid By", 80.0));
                            let mut g = Grid::new("Transfers", &cols);
                            for t in &self.m.transfers {
                                let mut cells = vec![cd_core::format::short_date(t.date).into()];
                                if self.m.clinics_on {
                                    cells.push(t.clinic.as_str().into());
                                }
                                cells.push(t.paid_by.as_str().into());
                                g.add(cells);
                            }
                            let resp = widgets::grid(ui, "it_transfers", &g, None);
                            if let Some(i) = resp.double_clicked {
                                self.open_pay = self.m.transfers.get(i).map(|t| t.pay_num);
                            }
                        });
                        // Imbalances.
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label("As Of");
                                let r = ui.add(TextEdit::singleline(&mut self.date_text).desired_width(90.0));
                                if r.lost_focus() || (r.changed() && cd_core::format::parse_short_date(&self.date_text).is_some()) {
                                    if let Some(d) = cd_core::format::parse_short_date(&self.date_text) {
                                        if d != self.m.as_of {
                                            self.m.as_of = d;
                                            refill = true;
                                        }
                                    }
                                }
                                if ui.checkbox(&mut self.m.show_breakdown, "Show Breakdown").changed() {
                                    // Only redraws (doRefreshData false).
                                }
                            });
                            ui.set_height(440.0);
                            let mut cols: Vec<(&str, f32)> = vec![("Prov", 80.0), ("Patient", 120.0)];
                            if self.m.clinics_on {
                                cols.push(("Clinic", 80.0));
                            }
                            if self.m.show_breakdown {
                                cols.push(("Type", 160.0));
                            }
                            cols.extend([("Charges", 80.0), ("Credits", 80.0), ("Balance", 80.0)]);
                            let mut g = Grid::new("Imbalances", &cols);
                            match s.transfer_manager_rows(&self.m) {
                                Ok(rows) => {
                                    for r in rows {
                                        let mut cells = vec![r.prov.as_str().into(), r.patient.as_str().into()];
                                        if self.m.clinics_on {
                                            cells.push(r.clinic.as_str().into());
                                        }
                                        if self.m.show_breakdown {
                                            cells.push(r.kind.replace("\r\n", " ").into());
                                        }
                                        cells.push(cd_core::format::currency(r.charges).into());
                                        cells.push(cd_core::format::currency(r.credits).into());
                                        cells.push(cd_core::format::currency(r.balance).into());
                                        let row = g.add(cells);
                                        row.bold = r.is_group && self.m.show_breakdown;
                                    }
                                }
                                Err(e) => self.messages.push(e.0),
                            }
                            widgets::grid(ui, "it_imbalances", &g, None);
                        });
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        transfer = ui.add_enabled(self.m.can_transfer, Button::new("Transfer")).on_hover_text("Rigorous income transfer").clicked();
                        fifo = ui.add_enabled(self.m.can_fifo, Button::new("FIFO")).on_hover_text("First in, first out income transfer").clicked();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = ui.button("Close").clicked();
                        });
                    });
                });
            });
        if modal {
            let mut ok = false;
            egui::Window::new("Income Transfer Manager ")
                .id(egui::Id::unique("income_transfer_msg"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        ui.label(RichText::new(self.messages[0].as_str()));
                    });
                    ok = ui.button("OK").clicked();
                });
            if ok {
                self.messages.remove(0);
            }
        }
        if refill {
            if let Err(e) = s.transfer_manager_refresh(&mut self.m) {
                self.messages.push(e.0);
            }
        }
        if transfer || fifo {
            match s.transfer_manager_run(&mut self.m, transfer) {
                Ok(msgs) => self.messages.extend(msgs),
                Err(e) => self.messages.push(e.0),
            }
        }
        if close || !open {
            result = Closed::Closed;
        }
        result
    }
}

impl Main {
    /// The Payment drop-down's "Income Transfer".
    pub(super) fn start_income_transfer(&mut self, pat_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let w = TransferWindow::open(&mut self.session, pat_num).map_err(|e| e.to_string())?;
        self.income_transfer = Some(Box::new(w));
        Ok(())
    }

    pub(super) fn show_income_transfer(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = &mut self.income_transfer else { return Ok(()) };
        if w.waiting {
            if self.payment.is_some() {
                return Ok(());
            }
            // RefreshWindow after the payment window closes.
            w.waiting = false;
            if let Err(e) = self.session.transfer_manager_refresh(&mut w.m) {
                w.messages.push(e.0);
            }
        }
        if let Some(pay_num) = w.open_pay.take() {
            let pat = w.m.pat_num;
            w.waiting = true;
            if let Err(e) = self.edit_payment(pay_num, pat) {
                if let Some(w) = &mut self.income_transfer {
                    w.waiting = false;
                    w.messages.push(e);
                }
            }
            return Ok(());
        }
        let Some(w) = &mut self.income_transfer else { return Ok(()) };
        if let Closed::Closed = w.show(ctx, &mut self.session) {
            self.income_transfer = None;
            // ModuleSelected after the window closes.
            self.account = None;
        }
        Ok(())
    }
}
