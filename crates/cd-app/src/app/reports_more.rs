//! More report windows: Outstanding Insurance Claims (a grid window, not a printed report), and the reports added in
//! report_more.
use super::reports::{ReportDialog, ReportNav};
use cd_core::report::ReportOutput;
use cd_core::report_more::outstanding::{OutInsGrid, OutInsOpts};
use cd_core::Session;
use eframe::egui::{self, Button, RichText, TextEdit};

/// The window for the report with this internal name, if it belongs to this group.
pub(super) fn open(name: &str, s: &mut Session) -> Option<Result<Box<dyn ReportDialog>, String>> {
    open_with(name, s, true)
}

/// The same window opened from elsewhere (Send Claims' Outstanding Claims): 24.3 logs the report run only when it
/// is chosen in the Standard Reports list.
pub(super) fn open_with(name: &str, s: &mut Session, log_run: bool) -> Option<Result<Box<dyn ReportDialog>, String>> {
    let r: Result<Box<dyn ReportDialog>, String> = match name {
        "ODOutstandingInsClaims" => (|| {
            if log_run {
                s.report_log("Outstanding Insurance Claims report run.").map_err(|e| e.0)?;
            }
            let mut o = s.out_ins_open().map_err(|e| e.0)?;
            let grid = s.out_ins_fill(&mut o, true).map_err(|e| e.0)?;
            Ok(Box::new(OutInsDialog { o, grid, selected: vec![], notice: None, confirm_zero: false, assign: 0, nav: None }) as Box<dyn ReportDialog>)
        })(),
        "ODCustomAging" => (|| {
            s.report_log("Custom Aging report run").map_err(|e| e.0)?;
            let o = s.custom_aging_open().map_err(|e| e.0)?;
            Ok(Box::new(CustomAgingDialog { o, rows: vec![], notice: None }) as Box<dyn ReportDialog>)
        })(),
        "ODTreatmentFinder" => (|| {
            s.report_log("Treatment Finder report run.").map_err(|e| e.0)?;
            let o = s.treat_finder_open().map_err(|e| e.0)?;
            let rows = s.treat_finder_run(&o).map_err(|e| e.0)?;
            let from = cd_core::report_more::treatment_finder::treat_finder_date(o.date_from);
            let to = cd_core::report_more::treatment_finder::treat_finder_date(o.date_to);
            Ok(Box::new(TreatFinderDialog { o, rows, from, to, notice: None, nav: None }) as Box<dyn ReportDialog>)
        })(),
        _ => return None,
    };
    Some(r)
}

struct TreatFinderDialog {
    o: cd_core::report_more::treatment_finder::TreatFinderOpts,
    rows: Vec<cd_core::report_more::treatment_finder::TreatFinderRow>,
    from: String,
    to: String,
    notice: Option<String>,
    nav: Option<ReportNav>,
}

impl ReportDialog for TreatFinderDialog {
    fn title(&self) -> String {
        "Treatment Finder".into()
    }

    fn take_nav(&mut self) -> Option<ReportNav> {
        self.nav.take()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.o;
        ui.horizontal(|ui| {
            ui.checkbox(&mut o.include_no_ins, "Include patients without insurance");
            ui.checkbox(&mut o.include_with_appts, "Include patients with upcoming appointments");
            ui.checkbox(&mut o.assume_general, "Assume procedures are General");
            ui.checkbox(&mut o.treating_prov, "Filter by treating provider");
        });
        ui.horizontal(|ui| {
            ui.label("TP date from");
            ui.add(TextEdit::singleline(&mut self.from).desired_width(80.0));
            ui.label("to");
            ui.add(TextEdit::singleline(&mut self.to).desired_width(80.0));
            ui.label("Ins month start");
            let months = ["Calendar Year", "01 - January", "02 - February", "03 - March", "04 - April", "05 - May", "06 - June", "07 - July", "08 - August", "09 - September", "10 - October", "11 - November", "12 - December"];
            egui::ComboBox::from_id_salt("tf_month").selected_text(months[o.month_start as usize]).show_ui(ui, |ui| {
                for (i, m) in months.iter().enumerate() {
                    ui.selectable_value(&mut o.month_start, i as u32, *m);
                }
            });
            ui.label("Amount remaining over");
            ui.add(TextEdit::singleline(&mut o.over_amount).desired_width(70.0));
        });
        ui.horizontal(|ui| {
            ui.label("Code range");
            ui.add(TextEdit::singleline(&mut o.code_from).desired_width(70.0));
            ui.add(TextEdit::singleline(&mut o.code_to).desired_width(70.0));
            ui.label("Provider");
            let names: Vec<String> = o.provs.iter().map(|p| p.1.clone()).collect();
            let t = if o.prov_all { "All".to_string() } else { o.prov_sel.iter().map(|i| names[*i].clone()).collect::<Vec<_>>().join(", ") };
            egui::ComboBox::from_id_salt("tf_prov").selected_text(t).show_ui(ui, |ui| {
                if ui.selectable_label(o.prov_all, "All").clicked() {
                    o.prov_all = true;
                    o.prov_sel.clear();
                }
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(!o.prov_all && o.prov_sel.contains(&i), n).clicked() {
                        o.prov_all = false;
                        if let Some(p) = o.prov_sel.iter().position(|x| *x == i) {
                            o.prov_sel.remove(p);
                        } else {
                            o.prov_sel.push(i);
                        }
                        if o.prov_sel.is_empty() {
                            o.prov_all = true;
                        }
                    }
                }
            });
            ui.label("Billing type");
            let names: Vec<String> = o.bills.iter().map(|d| d.item_name.clone()).collect();
            let t = if o.bill_all { "All".to_string() } else { o.bill_sel.iter().map(|i| names[*i].clone()).collect::<Vec<_>>().join(", ") };
            egui::ComboBox::from_id_salt("tf_bill").selected_text(t).show_ui(ui, |ui| {
                if ui.selectable_label(o.bill_all, "All").clicked() {
                    o.bill_all = true;
                    o.bill_sel.clear();
                }
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(!o.bill_all && o.bill_sel.contains(&i), n).clicked() {
                        o.bill_all = false;
                        if let Some(p) = o.bill_sel.iter().position(|x| *x == i) {
                            o.bill_sel.remove(p);
                        } else {
                            o.bill_sel.push(i);
                        }
                        if o.bill_sel.is_empty() {
                            o.bill_all = true;
                        }
                    }
                }
            });
        });
        if self.o.clinics.enabled {
            ui.horizontal(|ui| {
                ui.label("Clinics");
                super::reports_daily::clinic_combo(ui, "tf_clinics", &mut self.o.clinics);
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() {
                if !self.o.over_amount.trim().is_empty() && self.o.over_amount.trim().parse::<f64>().is_err() {
                    self.notice = Some("Please fix data entry errors first.".into());
                } else {
                    self.o.date_from = cd_core::format::parse_short_date(&self.from);
                    self.o.date_to = cd_core::format::parse_short_date(&self.to);
                    match s.treat_finder_run(&self.o) {
                        Ok(r) => self.rows = r,
                        Err(e) => self.notice = Some(e.0),
                    }
                }
            }
            if ui.button("Print").clicked() {
                // butPrint_Click: the grid under the window's heading, landscape.
                let doc = Session::treat_finder_print(&self.o, &self.rows).doc();
                if let Err(e) = super::printing::print_logged(s, &doc, "Treatment finder list printed", true, 0) {
                    self.notice = Some(e);
                }
            }
            if ui.button("Export").clicked() {
                let text = Session::treat_finder_export(&self.rows);
                let dir = std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Documents")).unwrap_or_else(std::env::temp_dir);
                self.notice = Some(match std::fs::write(dir.join("TreatmentFinder.txt"), text) {
                    Ok(()) => "File created successfully".into(),
                    Err(_) => "File in use by another program.  Close and try again.".into(),
                });
            }
            if ui.button("Close").clicked() {
                *close = true;
            }
        });
        ui.separator();
        egui::ScrollArea::both().max_height(360.0).max_width(1050.0).show(ui, |ui| {
            egui::Grid::new("tf_grid").striped(true).show(ui, |ui| {
                for h in ["LName", "FName", "Contact", "Annual Max", "Amt Used", "Amt Pend", "Amt Rem", "Treat Plan", "Insurance Carrier"] {
                    ui.label(RichText::new(h).strong());
                }
                if self.o.clinics.enabled {
                    ui.label(RichText::new("Clinic").strong());
                }
                ui.end_row();
                // gridMain_CellClick: a click on a row goes to that patient's Chart.
                let mut clicked: Option<i64> = None;
                for r in &self.rows {
                    for c in &r.cells {
                        if ui.add(egui::Label::new(c).sense(egui::Sense::click())).clicked() {
                            clicked = Some(r.pat_num);
                        }
                    }
                    ui.end_row();
                }
                if let Some(p) = clicked {
                    self.nav = Some(ReportNav::Module(super::shell::Module::Chart, p));
                }
            });
        });
        if let Some(n) = self.notice.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::DARK_RED, n);
                if ui.small_button("OK").clicked() {
                    self.notice = None;
                }
            });
        }
        None
    }
}

struct CustomAgingDialog {
    o: cd_core::report_more::custom_aging::CustomAgingOpts,
    rows: Vec<cd_core::report_more::custom_aging::AgingPat>,
    notice: Option<String>,
}

/// A list box with an All box: clicking a row unchecks All (as 24.3's list boxes do).
fn pick_list(ui: &mut egui::Ui, id: &str, label: &str, all: &mut bool, sel: &mut Vec<usize>, items: &[String]) {
    ui.vertical(|ui| {
        ui.checkbox(all, format!("All {label}"));
        egui::ScrollArea::vertical().id_salt(id).max_height(110.0).show(ui, |ui| {
            for (i, t) in items.iter().enumerate() {
                let on = sel.contains(&i);
                if ui.selectable_label(on, t).clicked() {
                    *all = false;
                    if on {
                        sel.retain(|x| *x != i);
                    } else {
                        sel.push(i);
                        sel.sort();
                    }
                }
            }
        });
    });
}

impl ReportDialog for CustomAgingDialog {
    fn title(&self) -> String {
        "Custom Aging Report".into()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.o;
        ui.horizontal(|ui| {
            ui.label("Age as of");
            ui.add(TextEdit::singleline(&mut o.date).desired_width(90.0));
        });
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Include").strong());
                ui.checkbox(&mut o.procs, "Procedures");
                ui.checkbox(&mut o.adjustments, "Adjustments");
                ui.checkbox(&mut o.pp_charges, "Pay Plan Charges");
                ui.checkbox(&mut o.pp_production, "Pay Plan Production");
                ui.checkbox(&mut o.pat_payments, "Patient Payments");
                ui.checkbox(&mut o.ins_payments, "Insurance Payments");
                ui.checkbox(&mut o.ins_ests, "Insurance Estimates");
                ui.checkbox(&mut o.writeoffs, "Write-offs");
                ui.checkbox(&mut o.writeoff_ests, "Write-off Estimates");
                ui.checkbox(&mut o.age_credits, "Age Credits");
            });
            ui.vertical(|ui| {
                ui.label(RichText::new("Write-offs").strong());
                ui.radio_value(&mut o.writeoff, 0, "Insurance payment date");
                ui.radio_value(&mut o.writeoff, 1, "Procedure date");
                ui.radio_value(&mut o.writeoff, 2, "Claim payment date");
                ui.label(RichText::new("Group by").strong());
                ui.radio_value(&mut o.by_family, true, "Family");
                ui.radio_value(&mut o.by_family, false, "Individual");
                ui.label(RichText::new("Age of account").strong());
                ui.horizontal(|ui| {
                    for (v, t) in [(0u8, "Any"), (30, "Over 30"), (60, "Over 60"), (90, "Over 90")] {
                        ui.radio_value(&mut o.age, v, t);
                    }
                });
                ui.label(RichText::new("Negative balances").strong());
                ui.horizontal(|ui| {
                    ui.radio_value(&mut o.negative, 0, "Exclude");
                    ui.radio_value(&mut o.negative, 1, "Include");
                    ui.radio_value(&mut o.negative, 2, "Show only");
                });
                ui.checkbox(&mut o.exclude_inactive, "Exclude inactive patients");
                ui.checkbox(&mut o.exclude_archive, "Exclude archived patients");
                ui.checkbox(&mut o.exclude_bad_address, "Exclude bad addresses (no zip code)");
            });
            let provs = Session::custom_aging_prov_texts(o);
            pick_list(ui, "ca_prov", "Providers", &mut o.all_provs, &mut o.prov_sel, &provs);
            let bills: Vec<String> = o.bill_types.iter().map(|d| d.item_name.clone()).collect();
            pick_list(ui, "ca_bill", "Billing Types", &mut o.all_bill, &mut o.bill_sel, &bills);
            if o.clin_enabled {
                let clins: Vec<String> = o.clinics.iter().map(|c| c.abbr.clone()).collect();
                pick_list(ui, "ca_clin", "Clinics", &mut o.all_clin, &mut o.clin_sel, &clins);
            }
        });
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() {
                match s.custom_aging_run(&self.o) {
                    Ok(r) => self.rows = r,
                    Err(e) => self.notice = Some(e.0),
                }
            }
            if ui.button("Print").clicked() {
                match s.custom_aging_report(&self.o, &self.rows) {
                    Ok(r) => out = Some(Ok(r)),
                    Err(e) => self.notice = Some(e.0),
                }
            }
            if ui.button("Close").clicked() {
                *close = true;
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            egui::Grid::new("ca_grid").striped(true).min_col_width(90.0).show(ui, |ui| {
                for h in ["Patient", "0-30 Days", "31-60 Days", "61-90 Days", "> 90 Days", "Total"] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for r in &self.rows {
                    for c in r.cells() {
                        ui.label(c);
                    }
                    ui.end_row();
                }
                for c in Session::custom_aging_totals(&self.rows) {
                    ui.label(RichText::new(c).strong());
                }
                ui.end_row();
            });
        });
        if let Some(n) = self.notice.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::DARK_RED, n);
                if ui.small_button("OK").clicked() {
                    self.notice = None;
                }
            });
        }
        out
    }
}

struct OutInsDialog {
    o: OutInsOpts,
    grid: OutInsGrid,
    selected: Vec<bool>,
    notice: Option<String>,
    confirm_zero: bool,
    /// The Assign User choice: 0 Unassigned, i users[i-1].
    assign: usize,
    nav: Option<ReportNav>,
}

impl OutInsDialog {
    fn refill(&mut self, s: &mut Session) {
        match s.out_ins_fill(&mut self.o, false) {
            Ok(g) => {
                self.selected = vec![false; g.rows.len()];
                self.grid = g;
            }
            Err(e) => self.notice = Some(e.0),
        }
    }

    fn chosen(&self) -> Vec<i64> {
        self.grid.claims.iter().zip(&self.selected).filter(|(_, s)| **s).map(|(c, _)| c.claim_num).collect()
    }
}

impl ReportDialog for OutInsDialog {
    fn title(&self) -> String {
        "Outstanding Insurance Claims".into()
    }

    fn take_nav(&mut self) -> Option<ReportNav> {
        self.nav.take()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        if self.selected.len() != self.grid.rows.len() {
            self.selected = vec![false; self.grid.rows.len()];
        }
        let mut refill = false;
        let o = &mut self.o;
        ui.horizontal(|ui| {
            if ui.selectable_label(o.days_tab, "Days Old").clicked() && !o.days_tab {
                s.out_ins_switch_tab(o, true);
            }
            if ui.selectable_label(!o.days_tab, "Date Range").clicked() && o.days_tab {
                s.out_ins_switch_tab(o, false);
            }
        });
        ui.horizontal(|ui| {
            if o.days_tab {
                ui.label("Min");
                refill |= ui.add(TextEdit::singleline(&mut o.days_min).desired_width(50.0)).changed();
                ui.label("Max");
                refill |= ui.add(TextEdit::singleline(&mut o.days_max).desired_width(50.0)).changed();
            } else {
                let mut from = o.date_from.map(cd_core::format::short_date_raw).unwrap_or_default();
                let mut to = o.date_to.map(cd_core::format::short_date_raw).unwrap_or_default();
                ui.label("From");
                if ui.add(TextEdit::singleline(&mut from).desired_width(80.0)).changed() {
                    o.date_from = cd_core::report_more::outstanding::out_ins_parse(&from);
                    refill = true;
                }
                ui.label("To");
                if ui.add(TextEdit::singleline(&mut to).desired_width(80.0)).changed() {
                    o.date_to = cd_core::report_more::outstanding::out_ins_parse(&to);
                    refill = true;
                }
            }
            ui.separator();
            ui.label("Filter by");
            egui::ComboBox::from_id_salt("oi_by").selected_text(["Date Sent", "Date Sent Orig", "Date of Service"][o.filter_by as usize]).show_ui(ui, |ui| {
                for (i, t) in ["Date Sent", "Date Sent Orig", "Date of Service"].iter().enumerate() {
                    refill |= ui.selectable_value(&mut o.filter_by, i as u8, *t).clicked();
                }
            });
            egui::ComboBox::from_id_salt("oi_pre").selected_text(["Including Preauths", "Excluding Preauths", "Only Show Preauths"][o.preauth as usize]).show_ui(ui, |ui| {
                for (i, t) in ["Including Preauths", "Excluding Preauths", "Only Show Preauths"].iter().enumerate() {
                    refill |= ui.selectable_value(&mut o.preauth, i as u8, *t).clicked();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Carrier");
            ui.add(TextEdit::singleline(&mut o.carrier).desired_width(140.0));
            ui.label("Provider");
            let prov_text = if o.prov_all { "All".to_string() } else { o.prov_sel.iter().map(|i| o.provs[*i].1.clone()).collect::<Vec<_>>().join(", ") };
            egui::ComboBox::from_id_salt("oi_prov").selected_text(prov_text).show_ui(ui, |ui| {
                if ui.selectable_label(o.prov_all, "All").clicked() {
                    o.prov_all = true;
                    o.prov_sel.clear();
                }
                for i in 0..o.provs.len() {
                    if ui.selectable_label(!o.prov_all && o.prov_sel.contains(&i), &o.provs[i].1).clicked() {
                        o.prov_all = false;
                        if let Some(p) = o.prov_sel.iter().position(|x| *x == i) {
                            o.prov_sel.remove(p);
                        } else {
                            o.prov_sel.push(i);
                        }
                        if o.prov_sel.is_empty() {
                            o.prov_all = true;
                        }
                    }
                }
            });
            if o.clinics.enabled {
                ui.label("Clinics");
                refill |= super::reports_daily::clinic_combo(ui, "oi_clinics", &mut o.clinics);
            }
            ui.label("User");
            let names: Vec<String> = std::iter::once("Unassigned".to_string()).chain(o.users.iter().map(|u| u.user_name.clone())).collect();
            let user_text = if o.user_all { "All".to_string() } else { o.user_sel.iter().map(|i| names[*i].clone()).collect::<Vec<_>>().join(", ") };
            egui::ComboBox::from_id_salt("oi_user").selected_text(user_text).show_ui(ui, |ui| {
                if ui.selectable_label(o.user_all, "All").clicked() {
                    o.user_all = true;
                    o.user_sel.clear();
                }
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(!o.user_all && o.user_sel.contains(&i), n).clicked() {
                        o.user_all = false;
                        if let Some(p) = o.user_sel.iter().position(|x| *x == i) {
                            o.user_sel.remove(p);
                        } else {
                            o.user_sel.push(i);
                        }
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Last custom tracking");
            let t = o.track_sel.map_or("All".to_string(), |i| o.tracks[i].item_name.clone());
            egui::ComboBox::from_id_salt("oi_track").selected_text(t).show_ui(ui, |ui| {
                refill |= ui.selectable_value(&mut o.track_sel, None, "All").clicked();
                for i in 0..o.tracks.len() {
                    refill |= ui.selectable_value(&mut o.track_sel, Some(i), &o.tracks[i].item_name).clicked();
                }
            });
            ui.label("Error code");
            let t = if o.error_sel == 0 { "None".to_string() } else { o.errors[o.error_sel - 1].item_name.clone() };
            egui::ComboBox::from_id_salt("oi_err").selected_text(t).show_ui(ui, |ui| {
                refill |= ui.selectable_value(&mut o.error_sel, 0, "None").clicked();
                for i in 0..o.errors.len() {
                    refill |= ui.selectable_value(&mut o.error_sel, i + 1, &o.errors[i].item_name).clicked();
                }
            });
            refill |= ui.checkbox(&mut o.ignore_custom, "Ignore custom tracking").clicked();
            if ui.button("Refresh").clicked() {
                refill = true;
            }
        });
        if refill {
            self.refill(s);
        }
        ui.separator();
        let mut refill_after = false;
        egui::ScrollArea::both().max_height(380.0).max_width(1100.0).show(ui, |ui| {
            egui::Grid::new("oi_grid").striped(true).show(ui, |ui| {
                ui.label("");
                for c in &self.grid.columns {
                    ui.label(RichText::new(&c.0).strong());
                }
                ui.end_row();
                let mut dbl: Option<usize> = None;
                let mut account: Option<usize> = None;
                for (i, r) in self.grid.rows.iter().enumerate() {
                    ui.checkbox(&mut self.selected[i], "");
                    for (j, cell) in r.iter().enumerate() {
                        let label = egui::Label::new(cell).sense(egui::Sense::click());
                        let resp = if self.grid.columns[j].2 {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.add(label)).inner
                        } else {
                            ui.add(label)
                        };
                        if resp.double_clicked() {
                            dbl = Some(i);
                        }
                        // The right-click menu's Go to Account (shown for one row).
                        resp.context_menu(|ui| {
                            if ui.button("Go to Account").clicked() {
                                account = Some(i);
                                ui.close();
                            }
                        });
                    }
                    ui.end_row();
                }
                if let Some(i) = account {
                    self.nav = Some(ReportNav::Module(super::shell::Module::Account, self.grid.claims[i].pat_num));
                }
                // gridMain_CellDoubleClick: the claim's edit window, after ClaimView; a deleted claim refills the grid.
                if let Some(i) = dbl {
                    let n = self.grid.claims[i].claim_num;
                    match s.db.select_one::<cd_model::Claim>(n) {
                        Ok(Some(_)) => self.nav = Some(ReportNav::Claim(n)),
                        Ok(None) => {
                            self.notice = Some("The claim has been deleted.".into());
                            refill_after = true;
                        }
                        Err(e) => self.notice = Some(e.to_string()),
                    }
                }
            });
        });
        if refill_after {
            self.refill(s);
        }
        ui.horizontal(|ui| {
            ui.label(&self.grid.count);
            ui.label(format!("Total: {}", self.grid.total));
        });
        ui.horizontal(|ui| {
            let names: Vec<String> = std::iter::once("Unassigned".to_string()).chain(self.o.users.iter().map(|u| u.user_name.clone())).collect();
            egui::ComboBox::from_id_salt("oi_assign").selected_text(names[self.assign].clone()).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut self.assign, i, n);
                }
            });
            if ui.button("Assign User").clicked() {
                let user = if self.assign == 0 { 0 } else { self.o.users[self.assign - 1].user_num };
                match s.out_ins_assign(&self.chosen(), user) {
                    Ok(()) => self.refill(s),
                    Err(e) => self.notice = Some(e.0),
                }
            }
            if ui.button("Assign to Me").clicked() {
                let me = s.user.user_num;
                match s.out_ins_assign(&self.chosen(), me) {
                    Ok(()) => self.refill(s),
                    Err(e) => self.notice = Some(e.0),
                }
            }
            if ui.button("Zero Claims").clicked() {
                if self.chosen().is_empty() {
                    self.selected.iter_mut().for_each(|x| *x = true);
                }
                match s.out_ins_zero_check(&self.chosen()) {
                    Ok(()) => self.confirm_zero = true,
                    Err(e) => self.notice = Some(e.0),
                }
            }
            if ui.button("Print").clicked() {
                // butPrint_Click: the grid under the window's heading, landscape.
                let r = s.out_ins_print(&self.o, &self.grid).map_err(|e| e.0).and_then(|g| super::printing::print_logged(s, &g.doc(), "Outstanding insurance report printed", true, 0));
                if let Err(e) = r {
                    self.notice = Some(e);
                }
            }
            if ui.button("Export").clicked() {
                let text = s.out_ins_export(&self.grid);
                let dir = std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Documents")).unwrap_or_else(std::env::temp_dir);
                let path = dir.join("Outstanding Insurance Claims.txt");
                self.notice = Some(match std::fs::write(&path, text) {
                    Ok(()) => "File created successfully".into(),
                    Err(_) => "File in use by another program.  Close and try again.".into(),
                });
            }
            if ui.add(Button::new("Close")).clicked() {
                *close = true;
            }
        });
        if self.confirm_zero {
            ui.label("This clears out the selected claims with zero dollar payments. Changes can only be reverted manually. Continue?");
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    self.confirm_zero = false;
                    match s.out_ins_zero(&self.chosen()) {
                        Ok(()) => self.refill(s),
                        Err(e) => self.notice = Some(e.0),
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_zero = false;
                }
            });
        }
        if let Some(n) = self.notice.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::DARK_RED, n);
                if ui.small_button("OK").clicked() {
                    self.notice = None;
                }
            });
        }
        None
    }
}
