//! More report windows: Provider Payroll Summary and Detailed, Net Production Detail Daily, Monthly Production Goal and
//! Referred Proc Tracking. Production by Procedure and Insurance Pending Supplementals are report rows 24.3 itself does
//! not know ("Error finding the report").
use super::reports::{ReportDialog, ReportNav};
use super::reports_daily::providers;
use cd_core::format::{parse_short_date, short_date_raw};
use cd_core::report::ReportOutput;
use cd_core::report_more::net_prod::NetProdOpts;
use cd_core::report_more::payroll::PayrollOpts;
use cd_core::report_more::prod_goal::ProdGoalOpts;
use cd_core::report_more::referred::{ReferredGrid, ReferredOpts};
use cd_core::Session;
use eframe::egui::{self, Button, RichText, TextEdit};

/// The window for the report with this internal name, if it belongs to this group.
pub(super) fn open(name: &str, s: &mut Session) -> Option<Result<Box<dyn ReportDialog>, String>> {
    let r: Result<Box<dyn ReportDialog>, String> = match name {
        "ODProviderPayrollSummary" | "ODProviderPayrollDetailed" => (|| {
            let detailed = name == "ODProviderPayrollDetailed";
            s.report_log(if detailed { "Provider Payroll Detailed report run." } else { "Provider Payroll Summary report run." }).map_err(|e| e.0)?;
            let o = s.payroll_open(detailed).map_err(|e| e.0)?;
            let (from, to) = (short_date_raw(o.from), short_date_raw(o.to));
            Ok(Box::new(PayrollDialog { o, from, to, notice: None }) as Box<dyn ReportDialog>)
        })(),
        "ODNetProdDetailDaily" => (|| {
            s.report_log("Daily Net Prod report run.").map_err(|e| e.0)?;
            let o = s.net_prod_open(true).map_err(|e| e.0)?;
            let (from, to) = (short_date_raw(o.from), short_date_raw(o.to));
            Ok(Box::new(NetProdDialog { o, from, to, notice: None }) as Box<dyn ReportDialog>)
        })(),
        "ODMonthlyProductionGoal" => (|| {
            s.report_log("Monthly Production Goal report run.").map_err(|e| e.0)?;
            let o = s.prod_goal_open().map_err(|e| e.0)?;
            Ok(Box::new(ProdGoalDialog { o, notice: None }) as Box<dyn ReportDialog>)
        })(),
        "ODReferredProcTracking" => (|| {
            s.report_log("ReferredProcTracking report run.").map_err(|e| e.0)?;
            let o = s.referred_open();
            let grid = s.referred_fill(&o).map_err(|e| e.0)?;
            Ok(Box::new(ReferredDialog { o, grid, notice: None, nav: None }) as Box<dyn ReportDialog>)
        })(),
        // Rows of the newer layout that 24.3's report list falls through on.
        "ODProductionByProcedure" | "ODPendingSupplementals" => Err("Error finding the report".into()),
        _ => return None,
    };
    Some(r)
}

fn notice(ui: &mut egui::Ui, n: &mut Option<String>) {
    if let Some(m) = n.clone() {
        ui.horizontal(|ui| {
            ui.colored_label(egui::Color32::DARK_RED, m);
            if ui.small_button("OK").clicked() {
                *n = None;
            }
        });
    }
}

fn ok_close(ui: &mut egui::Ui, close: &mut bool) -> bool {
    let mut ok = false;
    ui.separator();
    ui.horizontal(|ui| {
        ok = ui.add(Button::new("OK").min_size(egui::vec2(80.0, 26.0))).clicked();
        if ui.add(Button::new("Close").min_size(egui::vec2(80.0, 26.0))).clicked() {
            *close = true;
        }
    });
    ok
}

struct PayrollDialog {
    o: PayrollOpts,
    from: String,
    to: String,
    notice: Option<String>,
}

impl ReportDialog for PayrollDialog {
    fn title(&self) -> String {
        "Provider Payroll".into()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let mut sync = false;
        ui.horizontal(|ui| {
            sync |= ui.radio_value(&mut self.o.detailed, false, "Summary").clicked();
            sync |= ui.radio_value(&mut self.o.detailed, true, "Detailed").clicked();
        });
        ui.horizontal(|ui| {
            ui.label("From");
            ui.add(TextEdit::singleline(&mut self.from).desired_width(90.0));
            ui.label("To");
            ui.add(TextEdit::singleline(&mut self.to).desired_width(90.0));
        });
        let mut step: Option<i8> = None;
        ui.horizontal(|ui| {
            if ui.button("<").clicked() {
                step = Some(-1);
            }
            if ui.button("This Period").clicked() {
                step = Some(0);
            }
            if ui.button(">").clicked() {
                step = Some(1);
            }
        });
        // The typed dates, then the rules the date pickers apply.
        if let Some(f) = parse_short_date(&self.from) {
            self.o.from = f;
        }
        if let Some(t) = parse_short_date(&self.to) {
            self.o.to = t;
        }
        match step {
            Some(0) => s.payroll_this_period(&mut self.o),
            Some(n) => s.payroll_step(&mut self.o, n > 0),
            None => {}
        }
        if sync || step.is_some() {
            s.payroll_set_dates(&mut self.o);
            self.from = short_date_raw(self.o.from);
            self.to = short_date_raw(self.o.to);
        }
        let enabled = self.o.all_provs_enabled;
        providers(ui, &mut self.o.all_provs, &mut self.o.prov_sel, &self.o.provs, enabled);
        notice(ui, &mut self.notice);
        if ok_close(ui, close) {
            if parse_short_date(&self.from).is_none() || parse_short_date(&self.to).is_none() {
                self.notice = Some("Please fix data entry errors first.".into());
                return None;
            }
            s.payroll_set_dates(&mut self.o);
            return Some(s.payroll_run(&self.o).map_err(|e| e.0));
        }
        None
    }
}

struct NetProdDialog {
    o: NetProdOpts,
    from: String,
    to: String,
    notice: Option<String>,
}

impl ReportDialog for NetProdDialog {
    fn title(&self) -> String {
        "Net Production Detail".into()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.o.today_only, true, "Transactional Today");
            ui.radio_value(&mut self.o.today_only, false, "Transactional Historical");
        });
        // The date range is disabled for Transactional Today (SetDates).
        let mut step: Option<i8> = None;
        ui.add_enabled_ui(!self.o.today_only, |ui| {
            ui.horizontal(|ui| {
                ui.label("From");
                ui.add(TextEdit::singleline(&mut self.from).desired_width(90.0));
                ui.label("To");
                ui.add(TextEdit::singleline(&mut self.to).desired_width(90.0));
            });
            ui.horizontal(|ui| {
                if ui.button("<").clicked() {
                    step = Some(-1);
                }
                if ui.button("This Period").clicked() {
                    step = Some(0);
                }
                if ui.button(">").clicked() {
                    step = Some(1);
                }
            });
        });
        if let Some(f) = parse_short_date(&self.from) {
            self.o.from = f;
        }
        if let Some(t) = parse_short_date(&self.to) {
            self.o.to = t;
        }
        if let Some(n) = step {
            if n == 0 {
                s.net_prod_this_period(&mut self.o);
            } else {
                s.net_prod_step(&mut self.o, n > 0);
            }
            self.from = short_date_raw(self.o.from);
            self.to = short_date_raw(self.o.to);
        }
        providers(ui, &mut self.o.all_provs, &mut self.o.prov_sel, &self.o.provs, true);
        notice(ui, &mut self.notice);
        if ok_close(ui, close) {
            return Some(s.net_prod_run(&self.o).map_err(|e| e.0));
        }
        None
    }
}

struct ProdGoalDialog {
    o: ProdGoalOpts,
    notice: Option<String>,
}

impl ReportDialog for ProdGoalDialog {
    fn title(&self) -> String {
        "Monthly Production Goal".into()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        ui.horizontal(|ui| {
            ui.label("From");
            ui.add(TextEdit::singleline(&mut self.o.from).desired_width(90.0));
            ui.label("To");
            ui.add(TextEdit::singleline(&mut self.o.to).desired_width(90.0));
        });
        let mut shift: Option<i32> = None;
        ui.horizontal(|ui| {
            if ui.button("<").clicked() {
                shift = Some(-1);
            }
            if ui.button("This Month").clicked() {
                shift = Some(0);
            }
            if ui.button(">").clicked() {
                shift = Some(1);
            }
        });
        if let Some(m) = shift {
            if let Err(e) = s.prod_goal_shift(&mut self.o, m) {
                self.notice = Some(e.0);
            }
        }
        ui.label(RichText::new("Show Insurance Write-offs").strong());
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.o.writeoff, 0, "Using insurance payment date");
            ui.radio_value(&mut self.o.writeoff, 1, "Using procedure date");
            ui.radio_value(&mut self.o.writeoff, 2, "Using initial claim date / write-off adjustments");
        });
        let enabled = self.o.all_provs_enabled;
        providers(ui, &mut self.o.all_provs, &mut self.o.prov_sel, &self.o.provs, enabled);
        notice(ui, &mut self.notice);
        if ok_close(ui, close) {
            return Some(s.prod_goal_run(&self.o).map_err(|e| e.0));
        }
        None
    }
}

struct ReferredDialog {
    o: ReferredOpts,
    grid: ReferredGrid,
    notice: Option<String>,
    nav: Option<ReportNav>,
}

impl ReportDialog for ReferredDialog {
    fn title(&self) -> String {
        "Referred Procedure Tracking".into()
    }

    fn take_nav(&mut self) -> Option<ReportNav> {
        self.nav.take()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let mut refill = false;
        ui.horizontal(|ui| {
            ui.label("From");
            ui.add(TextEdit::singleline(&mut self.o.from).desired_width(90.0));
            ui.label("To");
            ui.add(TextEdit::singleline(&mut self.o.to).desired_width(90.0));
            refill |= ui.checkbox(&mut self.o.incomplete, "Include Incomplete Procedures").clicked();
            refill |= ui.button("Refresh").clicked();
        });
        if refill {
            match s.referred_fill(&self.o) {
                Ok(g) => self.grid = g,
                Err(e) => self.notice = Some(e.0),
            }
        }
        ui.separator();
        let mut dbl: Option<usize> = None;
        egui::ScrollArea::both().max_height(360.0).max_width(900.0).show(ui, |ui| {
            egui::Grid::new("rpt_grid").striped(true).show(ui, |ui| {
                for c in &self.grid.columns {
                    ui.label(RichText::new(&c.0).strong());
                }
                ui.end_row();
                for (i, r) in self.grid.rows.iter().enumerate() {
                    for c in r {
                        if ui.add(egui::Label::new(c).sense(egui::Sense::click())).double_clicked() {
                            dbl = Some(i);
                        }
                    }
                    ui.end_row();
                }
            });
        });
        // gridMain_CellDoubleClick: the referral attachment's edit window (the patient's referrals behind it here).
        if let Some(i) = dbl {
            if let Some(a) = self.grid.attaches.get(i) {
                self.nav = Some(ReportNav::RefAttach(a.pat_num, a.ref_attach_num));
            }
        }
        notice(ui, &mut self.notice);
        ui.horizontal(|ui| {
            ui.add_enabled(false, Button::new("Print")).on_disabled_hover_text("Printing this list is not built yet in this program.");
            if ui.button("Close").clicked() {
                *close = true;
            }
        });
        None
    }
}
