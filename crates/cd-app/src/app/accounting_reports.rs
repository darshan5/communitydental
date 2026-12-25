//! Manage > Accounting > Reports: Balance Sheet (FormRpAccountingBalanceSheet: one date) and Profit and Loss
//! (FormRpAccountingProfitLoss: a date range) and General Ledger Detail (FormRpAccountingGenLedg: a date range), shown in
//! the report viewer.
use super::reports::ReportDialog;
use cd_core::report::ReportOutput;
use cd_core::Session;
use eframe::egui::{self, TextEdit};

fn date_box(ui: &mut egui::Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(text).desired_width(90.0));
    });
}

/// The Balance Sheet window: a date (24.3's calendar, today to start).
pub(super) struct BalanceSheetDialog {
    pub date: String,
}

impl ReportDialog for BalanceSheetDialog {
    fn title(&self) -> String {
        "Balance Sheet Report".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        date_box(ui, "Date", &mut self.date);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                out = Some(match cd_core::format::parse_short_date(&self.date) {
                    Some(d) => s.report_balance_sheet(d).map_err(|e| e.0),
                    None => Err("Please fix data entry errors first.".into()),
                });
            }
            if ui.button("Cancel").clicked() {
                *close = true;
            }
        });
        out
    }
}

/// The Profit and Loss window: start and end dates (the first of the year to today to start).
pub(super) struct ProfitLossDialog {
    pub from: String,
    pub to: String,
}

impl ReportDialog for ProfitLossDialog {
    fn title(&self) -> String {
        "Profit and Loss Report".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        date_box(ui, "Start Date", &mut self.from);
        date_box(ui, "End Date", &mut self.to);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                out = Some(match (cd_core::format::parse_short_date(&self.from), cd_core::format::parse_short_date(&self.to)) {
                    (Some(a), Some(b)) => s.report_profit_loss(a, b).map_err(|e| e.0),
                    _ => Err("Please fix data entry errors first.".into()),
                });
            }
            if ui.button("Cancel").clicked() {
                *close = true;
            }
        });
        out
    }
}

/// The General Ledger Detail window: start and end dates (this year, or last year before July).
pub(super) struct GeneralLedgerDialog {
    pub from: String,
    pub to: String,
}

impl ReportDialog for GeneralLedgerDialog {
    fn title(&self) -> String {
        "General Ledger Report".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        date_box(ui, "Start Date", &mut self.from);
        date_box(ui, "End Date", &mut self.to);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                out = Some(match (cd_core::format::parse_short_date(&self.from), cd_core::format::parse_short_date(&self.to)) {
                    (Some(a), Some(b)) => s.report_general_ledger(a, b).map_err(|e| e.0),
                    _ => Err("Please fix data entry errors first.".into()),
                });
            }
            if ui.button("Cancel").clicked() {
                *close = true;
            }
        });
        out
    }
}
