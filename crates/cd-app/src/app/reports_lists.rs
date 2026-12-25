//! Options windows for the Lists reports (Insurance Plans, Prescriptions, Discount Plans, Birthdays, Procedure Codes,
//! New Patients, Active Patients, Appointments, Broken Appointments, Referral Analysis, Hidden Payment Splits).
use super::reports::ReportDialog;
use cd_core::report::ReportOutput;
use cd_core::report_lists::{BrokenBy, PATIENT_STATUSES};
use cd_core::Session;
use cd_model::{Def, FeeSched, Provider};
use chrono::{Datelike, NaiveDate};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

/// A list with an "All" box (checked: everything) or chosen rows.
#[derive(Default)]
struct Pick {
    all: bool,
    chosen: Vec<usize>,
}

impl Pick {
    fn new_all() -> Pick {
        Pick { all: true, chosen: vec![] }
    }
    fn value(&self) -> Option<Vec<usize>> {
        if self.all { None } else { Some(self.chosen.clone()) }
    }
    fn show(&mut self, ui: &mut egui::Ui, label: &str, items: &[String]) {
        ui.vertical(|ui| {
            ui.label(RichText::new(label).strong());
            if ui.checkbox(&mut self.all, "All").changed() && self.all {
                self.chosen.clear();
            }
            egui::ScrollArea::vertical().id_salt(label).max_height(150.0).show(ui, |ui| {
                for (i, t) in items.iter().enumerate() {
                    let on = self.chosen.contains(&i);
                    if ui.selectable_label(on, t).clicked() {
                        if on {
                            self.chosen.retain(|x| *x != i);
                        } else {
                            self.chosen.push(i);
                            self.chosen.sort();
                        }
                        self.all = self.chosen.is_empty() && self.all;
                        if !self.chosen.is_empty() {
                            self.all = false;
                        }
                    }
                }
            });
        });
    }
}

enum Form {
    InsCo { carrier: String },
    Rx { by_patient: bool, text: String },
    Discount { text: String },
    Birthdays { from: String, to: String },
    ProcCodes { scheds: Vec<FeeSched>, provs: Vec<Provider>, sched: usize, prov: usize, by_cat: bool, blanks: bool },
    NewPatients { from: String, to: String, provs: Vec<String>, pick: Pick, address: bool, prod: bool },
    Active { start: String, end: String, types: Vec<Def>, provs: Vec<String>, bill: Pick, prov: Pick, status: Pick, clinics: cd_core::clinics_reports::ClinicPick },
    Appts { from: String, to: String, provs: Vec<String>, prov: Pick, created: bool, notes: bool, ws: [bool; 4], clinics: cd_core::clinics_reports::ClinicPick },
    Broken { start: String, end: String, provs: Vec<String>, prov: Pick, by: u8, proc_opt: i64, proc_choice: usize, types: Vec<Def>, adj: Vec<usize>, clinics: cd_core::clinics_reports::ClinicPick },
    RefAnalysis { from: String, to: String, provs: Vec<String>, pick: Pick, address: bool, landscape: bool, new_pats: bool },
    Hidden { from: String, to: String, provs: Vec<Provider>, types: Vec<Def>, prov: Pick, typ: Pick, clinics: cd_core::clinics_reports::ClinicPick },
}

struct ListsDialog {
    title: String,
    form: Form,
}

fn month_range(t: NaiveDate) -> (String, String) {
    let first = NaiveDate::from_ymd_opt(t.year(), t.month(), 1).unwrap();
    let last = first.checked_add_months(chrono::Months::new(1)).unwrap() - chrono::Duration::days(1);
    (cd_core::format::short_date_raw(first), cd_core::format::short_date_raw(last))
}

fn date_or_err(t: &str) -> Result<NaiveDate, String> {
    cd_core::format::parse_short_date(t).ok_or_else(|| "Please fix data entry errors first.".to_string())
}

fn dates(ui: &mut egui::Ui, from: &mut String, to: &mut String) {
    ui.horizontal(|ui| {
        ui.label("From");
        ui.add(TextEdit::singleline(from).desired_width(90.0));
        ui.label("To");
        ui.add(TextEdit::singleline(to).desired_width(90.0));
    });
}

/// The options window for a Lists report.
pub(super) fn open(name: &str, s: &mut Session) -> Option<Result<Box<dyn ReportDialog>, String>> {
    cd_core::report_lists::log_text(name)?;
    let r = (|| -> Result<Box<dyn ReportDialog>, String> {
        let today = s.today();
        let e = |x: cd_core::Error| x.0;
        let long = |s: &mut Session, p: &[Provider]| -> Result<Vec<String>, String> { p.iter().map(|x| s.rl_prov_long_desc(x).map_err(|e| e.0)).collect() };
        let (title, form) = match name {
            "ODInsurancePlans" => ("Insurance Plans", Form::InsCo { carrier: String::new() }),
            "ODPrescriptions" => ("Prescriptions", Form::Rx { by_patient: true, text: String::new() }),
            "ODDiscountPlan" => ("Discount Plans", Form::Discount { text: String::new() }),
            "ODBirthdays" => {
                let (from, to) = s.rpt_birthday_defaults();
                ("Birthdays", Form::Birthdays { from, to })
            }
            "ODProcedureCodes" => {
                let (scheds, provs) = s.rpt_proc_codes_lists().map_err(e)?;
                ("Procedure Codes - Fee Schedules", Form::ProcCodes { scheds, provs, sched: 0, prov: 0, by_cat: false, blanks: false })
            }
            "ODNewPatients" => {
                let (from, to) = month_range(today);
                let p = s.rl_providers().map_err(e)?;
                ("New Patients", Form::NewPatients { from, to, provs: long(s, &p)?, pick: Pick::new_all(), address: false, prod: false })
            }
            "ODActivePatients" => {
                let (types, p) = s.rpt_active_lists().map_err(e)?;
                let t = cd_core::format::short_date_raw(today);
                {
                    let user = s.user.clone();
                    let clinics = cd_core::clinics_reports::ClinicPick::load(&mut s.db, &user).map_err(e)?;
                    ("Active Patients", Form::Active { start: t.clone(), end: t, types, provs: long(s, &p)?, bill: Pick::new_all(), prov: Pick::new_all(), status: Pick::new_all(), clinics })
                }
            }
            "ODAppointments" => {
                let t = cd_core::format::short_date_raw(today + chrono::Duration::days(1));
                let p = s.rl_providers().map_err(e)?;
                {
                    let user = s.user.clone();
                    let clinics = cd_core::clinics_reports::ClinicPick::load_no_all(&mut s.db, &user).map_err(e)?;
                    ("Appointments", Form::Appts { from: t.clone(), to: t, provs: long(s, &p)?, prov: Pick::new_all(), created: false, notes: false, ws: [false; 4], clinics })
                }
            }
            "ODBrokenAppointments" => {
                let (by, proc_opt, types, sel) = s.rpt_broken_defaults().map_err(e)?;
                let p = s.rl_providers().map_err(e)?;
                let t = cd_core::format::short_date_raw(today);
                let by = match by {
                    BrokenBy::Procs(_) => 0,
                    BrokenBy::Adjustments => 1,
                    BrokenBy::AptStatus => 2,
                };
                let choices = if proc_opt == 3 { 3 } else { 1 };
                let user = s.user.clone();
                let clinics = cd_core::clinics_reports::ClinicPick::load(&mut s.db, &user).map_err(e)?;
                (
                    "Broken Appointments",
                    Form::Broken { start: t.clone(), end: t, provs: long(s, &p)?, prov: Pick::new_all(), by, proc_opt, proc_choice: choices - 1, types, adj: sel.into_iter().collect(), clinics },
                )
            }
            "ODReferralAnalysis" => {
                let (from, to) = month_range(today);
                let p = s.rl_providers().map_err(e)?;
                ("Referral Analysis", Form::RefAnalysis { from, to, provs: long(s, &p)?, pick: Pick::new_all(), address: false, landscape: false, new_pats: false })
            }
            "ODHiddenPaySplits" => {
                let (provs, types) = s.rpt_hidden_lists().map_err(e)?;
                let from = cd_core::format::short_date_raw(today.checked_sub_months(chrono::Months::new(1)).unwrap());
                {
                    let user = s.user.clone();
                    let clinics = cd_core::clinics_reports::ClinicPick::load_all_checked(&mut s.db, &user).map_err(e)?;
                    ("Hidden Payment Splits", Form::Hidden { from, to: cd_core::format::short_date_raw(today), provs, types, prov: Pick::new_all(), typ: Pick::new_all(), clinics })
                }
            }
            _ => return Err("not built".into()),
        };
        s.report_list_log(name).map_err(e)?;
        Ok(Box::new(ListsDialog { title: title.into(), form }))
    })();
    Some(r)
}

impl ReportDialog for ListsDialog {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let mut run = false;
        match &mut self.form {
            Form::InsCo { carrier } => {
                ui.label("Enter the first few letters of the carrier name, or leave blank for all");
                ui.add(TextEdit::singleline(carrier).desired_width(240.0));
            }
            Form::Rx { by_patient, text } => {
                ui.radio_value(by_patient, true, "By Patient (enter the first few letters of the last name)");
                ui.radio_value(by_patient, false, "By Drug (enter the first few letters of the drug)");
                ui.add(TextEdit::singleline(text).desired_width(240.0));
            }
            Form::Discount { text } => {
                ui.label("Discount plan description contains");
                ui.add(TextEdit::singleline(text).desired_width(240.0));
            }
            Form::Birthdays { from, to } => dates(ui, from, to),
            Form::ProcCodes { scheds, provs, sched, prov, by_cat, blanks } => {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Fee Schedule").strong());
                        egui::ScrollArea::vertical().id_salt("rl_sched").max_height(180.0).show(ui, |ui| {
                            for (i, f) in scheds.iter().enumerate() {
                                ui.selectable_value(sched, i, &f.description);
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Provider").strong());
                        egui::ScrollArea::vertical().id_salt("rl_prov").max_height(180.0).show(ui, |ui| {
                            ui.selectable_value(prov, 0, "Default");
                            for (i, p) in provs.iter().enumerate() {
                                ui.selectable_value(prov, i + 1, &p.abbr);
                            }
                        });
                    });
                });
                ui.radio_value(by_cat, false, "By Code");
                ui.radio_value(by_cat, true, "By Category");
                ui.checkbox(blanks, "Show blank fees");
            }
            Form::NewPatients { from, to, provs, pick, address, prod } => {
                dates(ui, from, to);
                pick.show(ui, "Providers", provs);
                ui.checkbox(address, "Include address");
                ui.checkbox(prod, "Exclude patients with no production");
            }
            Form::Active { start, end, types, provs, bill, prov, status, clinics } => {
                dates(ui, start, end);
                ui.horizontal_top(|ui| {
                    prov.show(ui, "Providers", provs);
                    bill.show(ui, "Billing Types", &types.iter().map(|d| d.item_name.clone()).collect::<Vec<_>>());
                    status.show(ui, "Patient Status", &PATIENT_STATUSES.iter().map(|x| x.1.to_string()).collect::<Vec<_>>());
                });
                super::reports_daily::clinics(ui, clinics);
            }
            Form::Appts { from, to, provs, prov, created, notes, ws, clinics } => {
                dates(ui, from, to);
                prov.show(ui, "Providers", provs);
                super::reports_daily::clinics(ui, clinics);
                ui.radio_value(created, false, "Appointment date");
                ui.radio_value(created, true, "Date appointment created");
                ui.checkbox(notes, "Show note appointments");
                ui.label("Web Sched appointments only:");
                ui.horizontal(|ui| {
                    for (i, l) in ["Recall", "New Patient", "ASAP", "Existing Patient"].iter().enumerate() {
                        if ui.checkbox(&mut ws[i], *l).changed() && ws[i] {
                            *created = true;
                        }
                    }
                });
            }
            Form::Broken { start, end, provs, prov, by, proc_opt, proc_choice, types, adj, clinics } => {
                dates(ui, start, end);
                prov.show(ui, "Providers", provs);
                super::reports_daily::clinics(ui, clinics);
                ui.horizontal(|ui| {
                    if *proc_opt != 0 {
                        ui.radio_value(by, 0, "By ADA procedure code");
                    }
                    ui.radio_value(by, 1, "By adjustment");
                    ui.radio_value(by, 2, "By appointment status");
                });
                if *by == 0 {
                    let opts: Vec<&str> = match *proc_opt {
                        3 => vec!["Missed: (D9986)", "Cancelled: (D9987)", "Both"],
                        2 => vec!["Cancelled: (D9987)"],
                        _ => vec!["Missed: (D9986)"],
                    };
                    for (i, o) in opts.iter().enumerate() {
                        ui.radio_value(proc_choice, i, *o);
                    }
                } else if *by == 1 {
                    for (i, d) in types.iter().enumerate() {
                        let on = adj.contains(&i);
                        if ui.selectable_label(on, &d.item_name).clicked() {
                            if on {
                                adj.retain(|x| *x != i);
                            } else {
                                adj.push(i);
                            }
                        }
                    }
                }
            }
            Form::RefAnalysis { from, to, provs, pick, address, landscape, new_pats } => {
                dates(ui, from, to);
                pick.show(ui, "Providers", provs);
                ui.checkbox(address, "Include address");
                if *address {
                    ui.checkbox(landscape, "Landscape");
                }
                ui.checkbox(new_pats, "New patients only");
            }
            Form::Hidden { from, to, provs, types, prov, typ, clinics } => {
                dates(ui, from, to);
                ui.horizontal_top(|ui| {
                    prov.show(ui, "Providers", &provs.iter().map(|p| p.abbr.clone()).collect::<Vec<_>>());
                    typ.show(ui, "Unearned Types", &types.iter().map(|d| d.item_name.clone()).collect::<Vec<_>>());
                });
                super::reports_daily::clinics(ui, clinics);
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                *close = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                run = ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(80.0, 26.0))).clicked();
            });
        });
        if !run {
            return None;
        }
        let e = |x: cd_core::Error| x.0;
        let r: Result<ReportOutput, String> = match &self.form {
            Form::InsCo { carrier } => s.rpt_ins_co(carrier).map_err(e),
            Form::Rx { by_patient, text } => s.rpt_prescriptions(*by_patient, text).map_err(e),
            Form::Discount { text } => s.rpt_discount_plans(text).map_err(e),
            Form::Birthdays { from, to } => s.rpt_birthdays(from, to).map_err(e),
            Form::ProcCodes { scheds, provs, sched, prov, by_cat, blanks } => match scheds.get(*sched) {
                None => Err("Please select a fee schedule.".into()),
                Some(f) => s.rpt_proc_codes(f, if *prov == 0 { None } else { provs.get(prov - 1) }, *by_cat, *blanks).map_err(e),
            },
            Form::NewPatients { from, to, pick, address, prod, .. } => s.rpt_new_patients(from, to, pick.value().as_deref(), *address, *prod).map_err(e),
            Form::Active { start, end, bill, prov, status, clinics, .. } => (|| {
                let st: Option<Vec<i64>> = status.value().map(|v| v.iter().map(|i| PATIENT_STATUSES[*i].0).collect());
                s.rpt_active_patients(date_or_err(start)?, date_or_err(end)?, prov.value().as_deref(), bill.value().as_deref(), st.as_deref(), clinics).map_err(e)
            })(),
            Form::Appts { from, to, prov, created, notes, ws, clinics, .. } => s.rpt_appointments(from, to, prov.value().as_deref(), *created, *notes, *ws, clinics).map_err(e),
            Form::Broken { start, end, prov, by, proc_opt, proc_choice, types, adj, clinics, .. } => (|| {
                let basis = match by {
                    0 => BrokenBy::Procs(if *proc_opt == 3 { [1, 2, 3][*proc_choice] } else { *proc_opt }),
                    1 => BrokenBy::Adjustments,
                    _ => BrokenBy::AptStatus,
                };
                let adj: Vec<i64> = adj.iter().map(|i| types[*i].def_num).collect();
                s.rpt_broken(date_or_err(start)?, date_or_err(end)?, prov.value().as_deref(), basis, &adj, clinics).map_err(e)
            })(),
            Form::RefAnalysis { from, to, pick, address, landscape, new_pats, .. } => s.rpt_referral_analysis(from, to, pick.value().as_deref(), *address, *landscape, *new_pats).map_err(e),
            Form::Hidden { from, to, prov, typ, clinics, .. } => (|| s.rpt_hidden_splits(date_or_err(from)?, date_or_err(to)?, prov.value().as_deref(), typ.value().as_deref(), clinics).map_err(e))(),
        };
        Some(r)
    }
}
