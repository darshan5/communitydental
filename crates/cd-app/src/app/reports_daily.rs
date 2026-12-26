//! Options windows for the Production and Income and Daily reports (see reports.rs for how they plug in): Production
//! and Income (daily), Adjustments, Write-offs, Procedures, Payments, Incomplete Procedure Notes, Patient Portion
//! Uncollected and Unfinalized Insurance Payments (Routing Slips: reports_routing.rs); the other P&I reports are not built yet.
use super::reports::ReportDialog;
use cd_core::report::ReportOutput;
use cd_core::report_daily::grids::{DateRangeOpts, ProcNoteOpts, UnfinalizedOpts};
use cd_core::report_daily::prod_inc::{ProdIncMode, ProdIncOpts};
use cd_core::report_daily::{AdjOpts, DailyOpts, PaySheetOpts, ProcSheetOpts, WriteoffOpts};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

/// The options window for the report with this internal name, if it belongs to this group and is built.
pub(super) fn open(name: &str, s: &mut Session) -> Option<Result<Box<dyn ReportDialog>, String>> {
    let r: Result<Box<dyn ReportDialog>, String> = match name {
        "ODToday" | "ODYesterday" | "ODThisMonth" | "ODLastMonth" | "ODThisYear" => {
            // 24.3 runs these straight away with the dates set.
            let o = match s.prod_inc_preset(name) {
                Ok(o) => o,
                Err(e) => return Some(Err(e.0)),
            };
            Ok(Box::new(ProdIncDialog { o, preset: Some(name.to_string()), ran: false }))
        }
        "ODMoreOptions" => s.prod_inc_open(ProdIncMode::Daily).map(|o| Box::new(ProdIncDialog { o, preset: None, ran: false }) as Box<dyn ReportDialog>).map_err(|e| e.0),
        "ODAdjustments" => s.adj_sheet_open().map(|o| Box::new(AdjDialog(o)) as Box<dyn ReportDialog>).map_err(|e| e.0),
        "ODWriteoffs" => s.writeoff_sheet_open().map(|o| Box::new(WriteoffDialog(o)) as Box<dyn ReportDialog>).map_err(|e| e.0),
        "ODProceduresIndividual" | "ODProcedures" => s.proc_sheet_open().map(|o| Box::new(ProcSheetDialog(o)) as Box<dyn ReportDialog>).map_err(|e| e.0),
        "ODPayments" => s.pay_sheet_open().map(|o| Box::new(PaySheetDialog(o)) as Box<dyn ReportDialog>).map_err(|e| e.0),
        "ODIncompleteProcNotes" => {
            let _ = log(s, "Daily Procedure Notes report run.");
            s.proc_note_open().map(|o| Box::new(ProcNoteDialog(o)) as Box<dyn ReportDialog>).map_err(|e| e.0)
        }
        "ODPatPortionUncollected" => {
            let _ = log(s, "Patient Portion Uncollected report run.");
            s.pat_portion_open().map(|o| Box::new(PatPortionDialog(o)) as Box<dyn ReportDialog>).map_err(|e| e.0)
        }
        "ODUnfinalizedInsPay" => {
            let _ = log(s, "Unfinalized Insurance Payment report run.");
            s.unfinalized_open().map(|o| Box::new(UnfinalizedDialog(o)) as Box<dyn ReportDialog>).map_err(|e| e.0)
        }
        "ODMonthlyProductionGoal" | "ODNetProdDetailDaily" | "ODProviderPayrollSummary" | "ODProviderPayrollDetailed" | "ODProductionByProcedure" => {
            Err("This report is not built yet in this program.".into())
        }
        _ => return None,
    };
    Some(r)
}

fn log(s: &mut Session, text: &str) -> cd_core::Result<()> {
    let user = s.user.clone();
    cd_core::security_log::write(&mut s.db, &user, cd_model::EnumPermType::Reports, 0, text, 0)
}

/// Run and Cancel at the bottom; true when Run was clicked.
fn buttons(ui: &mut egui::Ui, close: &mut bool) -> bool {
    let mut run = false;
    ui.separator();
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked() {
                *close = true;
            }
            run = ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(80.0, 26.0))).clicked();
        });
    });
    run
}

fn dates(ui: &mut egui::Ui, from: &mut String, to: &mut String) {
    ui.horizontal(|ui| {
        ui.label("From");
        ui.add(TextEdit::singleline(from).desired_width(95.0));
        ui.label("To");
        ui.add(TextEdit::singleline(to).desired_width(95.0));
    });
}

/// The provider list with its All box (selecting a provider unchecks All; All clears the list).
pub(super) fn providers(ui: &mut egui::Ui, all: &mut bool, sel: &mut Vec<usize>, provs: &[cd_model::Provider], enabled: bool) {
    ui.label(RichText::new("Providers").strong());
    if ui.add_enabled(enabled, egui::Checkbox::new(all, "All")).changed() && *all {
        sel.clear();
    }
    egui::ScrollArea::vertical().id_salt("rd_provs").max_height(160.0).show(ui, |ui| {
        for (i, p) in provs.iter().enumerate() {
            let on = sel.contains(&i);
            let text = if p.prov_num == 0 { p.abbr.clone() } else { format!("{}- {}, {}", p.abbr, p.l_name, p.f_name) };
            if ui.selectable_label(on, text).clicked() {
                if on {
                    sel.retain(|x| *x != i);
                } else {
                    sel.push(i);
                    sel.sort();
                }
                if !sel.is_empty() {
                    *all = false;
                }
            }
        }
    });
}

fn daily(ui: &mut egui::Ui, d: &mut DailyOpts) {
    dates(ui, &mut d.from, &mut d.to);
    let enabled = d.all_allowed;
    providers(ui, &mut d.all_provs, &mut d.prov_sel, &d.provs, enabled);
    clinics(ui, &mut d.clinics);
}

/// The clinic list with its All box, shown only with clinics on (checking All selects every row, unchecking clears the
/// list; picking a row unchecks All).
pub(super) fn clinics(ui: &mut egui::Ui, c: &mut cd_core::clinics_reports::ClinicPick) {
    if !c.enabled {
        return;
    }
    ui.label(RichText::new("Clinics").strong());
    let mut all = c.all;
    if ui.checkbox(&mut all, "All (Includes hidden)").changed() {
        c.set_all(all);
    }
    egui::ScrollArea::vertical().id_salt("rd_clinics").max_height(120.0).show(ui, |ui| {
        for i in 0..c.items.len() {
            let on = c.sel.contains(&i);
            if ui.selectable_label(on, c.items[i].clone()).clicked() {
                c.toggle(i);
            }
        }
    });
}

/// The FormRpAging kind of clinic list: All hides the list (checkAllClin_Click), a row click unchecks All.
pub(super) fn clinic_list(ui: &mut egui::Ui, c: &mut cd_core::clinics_reports::ClinicList) {
    if !c.enabled {
        return;
    }
    ui.label(RichText::new("Clinics").strong());
    ui.checkbox(&mut c.all, "All (includes hidden)");
    if !c.all {
        egui::ScrollArea::vertical().id_salt("rd_clinic_list").max_height(120.0).show(ui, |ui| {
            for i in 0..c.items.len() {
                let on = c.sel.contains(&i);
                if ui.selectable_label(on, c.items[i].clone()).clicked() {
                    c.toggle(i);
                }
            }
        });
    }
}

/// ComboBoxClinicPicker (multi-select): picking All clears the others, picking a clinic drops All. Returns true when
/// the selection changed.
pub(super) fn clinic_combo(ui: &mut egui::Ui, id: &str, c: &mut cd_core::clinics_reports::ClinicCombo) -> bool {
    let all_row = c.include_all;
    let text = if all_row && c.sel.contains(&0) {
        c.clinics[0].abbr.clone()
    } else {
        c.sel.iter().filter_map(|i| c.clinics.get(*i)).map(|x| x.abbr.clone()).collect::<Vec<_>>().join(",")
    };
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).selected_text(text).show_ui(ui, |ui| {
        for i in 0..c.clinics.len() {
            let on = c.sel.contains(&i);
            if ui.selectable_label(on, c.clinics[i].abbr.clone()).clicked() {
                changed = true;
                if all_row && i == 0 {
                    c.sel = vec![0];
                } else {
                    c.sel.retain(|x| !(all_row && *x == 0));
                    if on {
                        c.sel.retain(|x| *x != i);
                    } else {
                        c.sel.push(i);
                        c.sel.sort();
                    }
                }
            }
        }
    });
    changed
}

fn multi(ui: &mut egui::Ui, label: &str, all: &mut bool, sel: &mut Vec<usize>, names: &[String]) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).strong());
        if ui.checkbox(all, "All").changed() && *all {
            sel.clear();
        }
    });
    if !*all {
        for (i, n) in names.iter().enumerate() {
            let on = sel.contains(&i);
            if ui.selectable_label(on, n).clicked() {
                if on {
                    sel.retain(|x| *x != i);
                } else {
                    sel.push(i);
                    sel.sort();
                }
            }
        }
    }
}

fn res(r: cd_core::Result<ReportOutput>) -> Option<Result<ReportOutput, String>> {
    Some(r.map_err(|e| e.0))
}

struct ProdIncDialog {
    o: ProdIncOpts,
    preset: Option<String>,
    ran: bool,
}

impl ReportDialog for ProdIncDialog {
    fn title(&self) -> String {
        "Production and Income Report".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        if let Some(p) = self.preset.clone() {
            // Load runs the report at once and closes.
            if !self.ran {
                self.ran = true;
                let _ = s.prod_inc_log(&p);
                *close = true;
                return res(s.prod_inc_run(&self.o));
            }
        }
        let mut picked = None;
        ui.horizontal(|ui| {
            for (m, label) in [(ProdIncMode::Daily, "Daily"), (ProdIncMode::Monthly, "Monthly"), (ProdIncMode::Annual, "Annual"), (ProdIncMode::Provider, "Provider")] {
                if ui.radio(self.o.mode == m, label).clicked() {
                    picked = Some(m);
                }
            }
        });
        if let Some(m) = picked {
            s.prod_inc_set_mode(&mut self.o, m);
        }
        let o = &mut self.o;
        dates(ui, &mut o.from, &mut o.to);
        let enabled = o.provs.len() > 1 || o.all_provs;
        providers(ui, &mut o.all_provs, &mut o.prov_sel, &o.provs, enabled);
        ui.label(RichText::new("Show Insurance Write-offs").strong());
        ui.radio_value(&mut o.writeoff, 0, "Using insurance payment date");
        ui.radio_value(&mut o.writeoff, 1, "Using procedure date");
        ui.radio_value(&mut o.writeoff, 2, "Using claim payment date (write-off estimates and adjustments)");
        ui.checkbox(&mut o.unearned, "Include Unearned");
        if o.clinics.enabled {
            clinics(ui, &mut o.clinics);
            // SetDates / checkClinicInfo_CheckedChanged: clinic info only for the daily report; there the breakdown shows
            // only with clinic info and is unchecked without it.
            if o.mode == ProdIncMode::Daily {
                if ui.checkbox(&mut o.clinic_info, "Show Clinic Info").changed() && !o.clinic_info {
                    o.clinic_breakdown = false;
                }
            }
            if o.mode != ProdIncMode::Daily || o.clinic_info {
                ui.checkbox(&mut o.clinic_breakdown, "Show Clinic Breakdown");
            }
        }
        if buttons(ui, close) {
            if self.preset.is_none() && !self.ran {
                self.ran = true;
                let _ = s.prod_inc_log("ODMoreOptions");
            }
            return res(s.prod_inc_run(&self.o));
        }
        None
    }
}

struct AdjDialog(AdjOpts);
impl ReportDialog for AdjDialog {
    fn title(&self) -> String {
        "Daily Adjustments".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.0;
        daily(ui, &mut o.daily);
        let names: Vec<String> = o.types.iter().map(|d| d.item_name.clone()).collect();
        multi(ui, "Adjustment Types", &mut o.all_types, &mut o.type_sel, &names);
        if buttons(ui, close) {
            return res(s.adj_sheet_run(&self.0));
        }
        None
    }
}

struct WriteoffDialog(WriteoffOpts);
impl ReportDialog for WriteoffDialog {
    fn title(&self) -> String {
        "Daily Write-offs".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.0;
        daily(ui, &mut o.daily);
        ui.label(RichText::new("Insurance Write-offs").strong());
        ui.radio_value(&mut o.by, 0, "Using insurance payment date");
        ui.radio_value(&mut o.by, 1, "Using procedure date");
        ui.radio_value(&mut o.by, 2, "Using claim payment date (estimates and adjustments)");
        if buttons(ui, close) {
            return res(s.writeoff_sheet_run(&self.0));
        }
        None
    }
}

struct ProcSheetDialog(ProcSheetOpts);
impl ReportDialog for ProcSheetDialog {
    fn title(&self) -> String {
        "Daily Procedures".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.0;
        daily(ui, &mut o.daily);
        ui.horizontal(|ui| {
            ui.label("Only for procedure codes similar to");
            ui.add(TextEdit::singleline(&mut o.code).desired_width(100.0));
        });
        ui.radio_value(&mut o.individual, true, "Individual procedures");
        ui.radio_value(&mut o.individual, false, "Grouped by procedure code");
        if buttons(ui, close) {
            return res(s.proc_sheet_run(&self.0));
        }
        None
    }
}

struct PaySheetDialog(PaySheetOpts);
impl ReportDialog for PaySheetDialog {
    fn title(&self) -> String {
        "Daily Payments".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.0;
        ui.columns(2, |cols| {
            daily(&mut cols[0], &mut o.daily);
            let ui = &mut cols[1];
            let names: Vec<String> = o.pat_types.iter().map(|d| d.item_name.clone()).collect();
            multi(ui, "Patient Payment Types", &mut o.all_pat_types, &mut o.pat_type_sel, &names);
            let names: Vec<String> = o.ins_types.iter().map(|d| d.item_name.clone()).collect();
            multi(ui, "Insurance Payment Types", &mut o.all_ins_types, &mut o.ins_type_sel, &names);
            let names: Vec<String> = o.pay_groups.iter().map(|d| d.item_name.clone()).collect();
            multi(ui, "Claim Payment Groups", &mut o.all_pay_groups, &mut o.pay_group_sel, &names);
        });
        ui.horizontal(|ui| {
            ui.radio_value(&mut o.by_patient, false, "Group by check");
            ui.radio_value(&mut o.by_patient, true, "Group by patient");
        });
        ui.checkbox(&mut o.prov_separate, "Show provider separately");
        ui.checkbox(&mut o.unearned, "Include unearned");
        ui.checkbox(&mut o.unearned_tp, "Show hidden treatment plan prepayments");
        ui.checkbox(&mut o.online_separate, "Show online patient payments separately");
        ui.checkbox(&mut o.carecredit_fees, "Show CareCredit fees");
        ui.checkbox(&mut o.payconnect_fees, "Show PayConnect fees");
        if buttons(ui, close) {
            return res(s.pay_sheet_run(&self.0));
        }
        None
    }
}

struct ProcNoteDialog(ProcNoteOpts);
impl ReportDialog for ProcNoteDialog {
    fn title(&self) -> String {
        "Incomplete Procedure Notes".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.0;
        dates(ui, &mut o.from, &mut o.to);
        ui.checkbox(&mut o.no_notes, "Include procedures with no notes on any procedure for the same day");
        ui.checkbox(&mut o.unsigned, "Include procedures with a note that is unsigned");
        ui.checkbox(&mut o.show_excluded, "Show excluded codes");
        ui.horizontal(|ui| {
            ui.radio_value(&mut o.group_by, 0, "Procedure");
            ui.radio_value(&mut o.group_by, 1, "Patient");
            ui.radio_value(&mut o.group_by, 2, "Date and patient");
        });
        if o.clinics.enabled {
            ui.horizontal(|ui| {
                ui.label("Clinics");
                clinic_combo(ui, "pn_clinics", &mut o.clinics);
            });
        }
        if buttons(ui, close) {
            return res(s.proc_note_run(&self.0));
        }
        None
    }
}

struct PatPortionDialog(DateRangeOpts);
impl ReportDialog for PatPortionDialog {
    fn title(&self) -> String {
        "Patient Portion Uncollected".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.0;
        dates(ui, &mut o.from, &mut o.to);
        if o.clinics.enabled {
            ui.horizontal(|ui| {
                ui.label("Clinics");
                clinic_combo(ui, "pp_clinics", &mut o.clinics);
            });
        }
        if buttons(ui, close) {
            return res(s.pat_portion_run(&self.0));
        }
        None
    }
}

struct UnfinalizedDialog(UnfinalizedOpts);

/// The Unfinalized Insurance Payments window for the Reports menu's own item.
pub(super) fn unfinalized_dialog(o: UnfinalizedOpts) -> Box<dyn ReportDialog> {
    Box::new(UnfinalizedDialog(o))
}
impl ReportDialog for UnfinalizedDialog {
    fn title(&self) -> String {
        "Unfinalized Insurance Payments".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let o = &mut self.0;
        ui.horizontal(|ui| {
            ui.label("Carrier");
            ui.add(TextEdit::singleline(&mut o.carrier).desired_width(160.0));
            if o.clinics.enabled {
                ui.label("Clinics");
                clinic_combo(ui, "uf_clinics", &mut o.clinics);
            }
        });
        let mut partial = o.types.as_ref().is_none_or(|t| t.contains(&0));
        let mut unfinal = o.types.as_ref().is_none_or(|t| t.contains(&1));
        let changed = ui.checkbox(&mut partial, "Partial Payment").changed() | ui.checkbox(&mut unfinal, "Unfinalized Payment").changed();
        if changed {
            o.types = if partial && unfinal { None } else { Some([(partial, 0u8), (unfinal, 1u8)].iter().filter(|x| x.0).map(|x| x.1).collect()) };
        }
        if buttons(ui, close) {
            return res(s.unfinalized_run(&self.0));
        }
        None
    }
}
