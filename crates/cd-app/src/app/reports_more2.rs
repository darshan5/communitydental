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
use cd_core::report_more::era_auto::{EraAutoClaims, EraAutoOpts, EraAutoRow, AUTO_STATUSES};
use cd_core::report_more::referred::{ReferredGrid, ReferredOpts};
use cd_core::Session;
use eframe::egui::{self, Button, RichText, TextEdit};

/// The window for the report with this internal name, if it belongs to this group.
pub(super) fn open(name: &str, s: &mut Session) -> Option<Result<Box<dyn ReportDialog>, String>> {
    open_with(name, s, true)
}

/// The same window opened from elsewhere (the ERA list's Auto Processed ERAs button), without the report-run entry
/// the Standard Reports list writes.
pub(super) fn open_with(name: &str, s: &mut Session, log_run: bool) -> Option<Result<Box<dyn ReportDialog>, String>> {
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
        "ODEraAutoProcessed" => (|| {
            // FormReportsMore logs the run, then FormRpEraAutoProcessed's Shown its own entry.
            if log_run {
                s.report_log("ERAs Automatically Processed report run.").map_err(|e| e.0)?;
            }
            let o = s.era_auto_open().map_err(|e| e.0)?;
            let rows = s.era_auto_fill(&o).map_err(|e| e.0)?;
            Ok(Box::new(EraAutoDialog { o, rows, sel: vec![], claims: None, claim_sel: None, notice: None, nav: None }) as Box<dyn ReportDialog>)
        })(),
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
        super::reports_daily::clinics(ui, &mut self.o.clinics);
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
        super::reports_daily::clinics(ui, &mut self.o.clinics);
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
        if self.o.clinics.enabled {
            super::reports_daily::clinics(ui, &mut self.o.clinics);
            ui.checkbox(&mut self.o.clinic_breakdown, "Show Clinic Breakdown");
        }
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
            if ui.button("Print").clicked() {
                // butPrint_Click: the grid under the window's heading.
                let doc = Session::referred_print(&self.o, &self.grid).doc();
                if let Err(e) = super::printing::print_logged(s, &doc, "Referred procedure tracking list printed", false, 0) {
                    self.notice = Some(e);
                }
            }
            if ui.button("Close").clicked() {
                *close = true;
            }
        });
        None
    }
}

/// FormRpEraAutoProcessed: the ERA grid with its filters, the selected ERA's claims and the selected claim's
/// procedure adjustments.
pub(super) struct EraAutoDialog {
    pub(super) o: EraAutoOpts,
    pub(super) rows: Vec<EraAutoRow>,
    pub(super) sel: Vec<usize>,
    /// The claims of the ERA shown (the first selected row's).
    pub(super) claims: Option<(i64, EraAutoClaims)>,
    pub(super) claim_sel: Option<usize>,
    pub(super) notice: Option<String>,
    nav: Option<ReportNav>,
}

impl EraAutoDialog {
    fn refill(&mut self, s: &mut Session) {
        // RefreshGridEras: selection and the claim grids cleared, then the ERAs again.
        self.sel.clear();
        self.claims = None;
        self.claim_sel = None;
        match s.era_auto_fill(&self.o) {
            Ok(r) => self.rows = r,
            Err(e) => self.notice = Some(e.0),
        }
    }

    /// RefreshGridClaims: only when the first selected ERA changed.
    fn refresh_claims(&mut self, s: &mut Session) {
        let Some(&i) = self.sel.iter().min() else {
            self.claims = None;
            self.claim_sel = None;
            return;
        };
        let Some(r) = self.rows.get(i) else { return };
        if self.claims.as_ref().is_some_and(|(n, _)| *n == r.etrans.etrans_num) {
            return;
        }
        self.claim_sel = None;
        match s.era_auto_claims(r, self.o.clinics_on) {
            Ok(c) => self.claims = Some((r.etrans.etrans_num, c)),
            Err(e) => {
                self.claims = None;
                self.notice = Some(e.0);
            }
        }
    }

    pub(super) fn acknowledge(&mut self, s: &mut Session) {
        let sel = self.sel.clone();
        let r = s.era_auto_acknowledge(&mut self.rows, &sel, self.o.show_acknowledged);
        if !self.o.show_acknowledged {
            self.sel.clear();
        }
        self.claims = None;
        self.claim_sel = None;
        if let Err(e) = r {
            self.notice = Some(e.0);
        }
    }
}

fn era_grid(ui: &mut egui::Ui, id: &str, cols: &[(String, i32)], rows: &[Vec<String>], is_sel: impl Fn(usize) -> bool, height: f32) -> (Option<usize>, Option<usize>, Option<usize>) {
    let (mut click, mut dbl, mut right) = (None, None, None);
    egui::ScrollArea::both().id_salt(id).max_height(height).max_width(1060.0).show(ui, |ui| {
        egui::Grid::new(id).striped(true).show(ui, |ui| {
            for c in cols {
                ui.add_sized([c.1 as f32 * 0.8, 18.0], egui::Label::new(RichText::new(&c.0).strong()));
            }
            ui.end_row();
            for (i, r) in rows.iter().enumerate() {
                for c in r {
                    let resp = ui.add(Button::selectable(is_sel(i), c.as_str()));
                    if resp.double_clicked() {
                        dbl = Some(i);
                    } else if resp.clicked() {
                        click = Some(i);
                    }
                    if resp.secondary_clicked() {
                        right = Some(i);
                    }
                }
                ui.end_row();
            }
        });
    });
    (click, dbl, right)
}

impl ReportDialog for EraAutoDialog {
    fn title(&self) -> String {
        "ERAs Automatically Processed".into()
    }

    fn take_nav(&mut self) -> Option<ReportNav> {
        self.nav.take()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let mut refill = false;
        let mut ack = false;
        ui.horizontal(|ui| {
            ui.label("From");
            ui.add(TextEdit::singleline(&mut self.o.from).desired_width(80.0));
            ui.label("To");
            ui.add(TextEdit::singleline(&mut self.o.to).desired_width(80.0));
            ui.label("Carrier");
            ui.add(TextEdit::singleline(&mut self.o.carrier).desired_width(110.0));
            ui.label("Check/Trace");
            ui.add(TextEdit::singleline(&mut self.o.check_trace).desired_width(90.0));
            refill |= ui.checkbox(&mut self.o.show_acknowledged, "Show Acknowledged").clicked();
            refill |= ui.button("Refresh").clicked();
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Automation Status");
            for (i, (_, label)) in AUTO_STATUSES.iter().enumerate() {
                refill |= ui.checkbox(&mut self.o.auto[i], *label).clicked();
            }
        });
        if refill {
            self.refill(s);
        }
        let cols = Session::era_auto_columns(&self.o);
        let cells: Vec<Vec<String>> = self.rows.iter().map(|r| r.cells.clone()).collect();
        let sel = self.sel.clone();
        let (click, dbl, right) = era_grid(ui, "era_auto_eras", &cols, &cells, |i| sel.contains(&i), 200.0);
        if let Some(i) = click {
            if ui.input(|i| i.modifiers.ctrl) {
                if let Some(p) = self.sel.iter().position(|x| *x == i) {
                    self.sel.remove(p);
                } else {
                    self.sel.push(i);
                }
            } else {
                self.sel = vec![i];
            }
            self.refresh_claims(s);
        }
        if let Some(i) = right {
            if !self.sel.contains(&i) {
                self.sel = vec![i];
                self.refresh_claims(s);
            }
        }
        // gridEras_CellDoubleClick: EtransL.ViewFormForEra.
        if let Some(i) = dbl {
            self.sel = vec![i];
            if let Some(r) = self.rows.get(i) {
                self.nav = Some(ReportNav::Era(r.etrans.etrans_num));
            }
        }
        ui.horizontal(|ui| {
            ack = ui.button("Acknowledge").clicked();
        });
        if ack {
            self.acknowledge(s);
        }
        ui.separator();
        ui.label(RichText::new("Claims").strong());
        let mut go_account = false;
        let mut claim_dbl: Option<usize> = None;
        if let Some((_, c)) = &self.claims {
            let csel = self.claim_sel;
            let (click, dbl, right) = era_grid(ui, "era_auto_claims", &c.columns, &c.rows, |i| csel == Some(i), 160.0);
            if let Some(i) = click.or(right) {
                self.claim_sel = Some(i);
            }
            claim_dbl = dbl;
            if dbl.is_some() {
                self.claim_sel = dbl;
            }
        }
        ui.horizontal(|ui| {
            go_account = ui.button("Go to Account").clicked();
            ui.add_enabled(false, Button::new("Process Unsent Secondary Claims")).on_disabled_hover_text("Not built yet in this program.");
        });
        if let Some(i) = claim_dbl {
            // gridClaims_CellDoubleClick: the attached claim's edit window.
            let num = self.claims.as_ref().and_then(|(_, c)| c.claim_num.get(i).copied()).unwrap_or(0);
            let exists = num != 0 && s.db.select_one::<cd_model::Claim>(num).ok().flatten().is_some();
            if !exists {
                self.notice = Some("The selected claim payment is not attached to a claim.".into());
            } else if s.has_permission(cd_model::EnumPermType::ClaimView).unwrap_or(false) {
                self.nav = Some(ReportNav::Claim(num));
            }
        }
        if go_account {
            match (self.claim_sel, &self.claims) {
                (Some(i), Some((_, c))) => match s.era_auto_account_patient(&c.era, c.claim_index[i]) {
                    Ok(pat) => self.nav = Some(ReportNav::Module(super::shell::Module::Account, pat)),
                    Err(e) => self.notice = Some(e.0),
                },
                _ => self.notice = Some("No claim is selected.".into()),
            }
        }
        ui.label(RichText::new("Claim Procedure Adjustments").strong());
        let adj: Vec<Vec<String>> = match (self.claim_sel, &self.claims) {
            (Some(i), Some((_, c))) => Session::era_auto_adjustments(&c.era, c.claim_index[i]),
            _ => vec![],
        };
        let adj_cols: Vec<(String, i32)> = vec![("Proc".into(), 35), ("ProcCode".into(), 70), ("Description".into(), 200), ("Reason".into(), 300), ("AdjAmt".into(), 65)];
        era_grid(ui, "era_auto_adj", &adj_cols, &adj, |_| false, 120.0);
        notice(ui, &mut self.notice);
        if ui.button("Close").clicked() {
            *close = true;
        }
        None
    }
}
