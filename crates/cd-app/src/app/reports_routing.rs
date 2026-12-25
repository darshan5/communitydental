//! Reports > Routing Slips (FormRpRouting): the date (Today, Displayed), providers and clinics, then one routing slip
//! per appointment of that day printed as one batch on the first custom routing slip (or the internal one).
use super::reports::ReportDialog;
use cd_core::format::{parse_short_date, short_date_raw};
use cd_core::report::ReportOutput;
use cd_core::Session;
use chrono::NaiveDate;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

pub(super) struct RoutingDialog {
    date: String,
    shown: NaiveDate,
    provs: Vec<(i64, String)>,
    prov_all: bool,
    prov_sel: Vec<bool>,
    /// None when clinics are off.
    clinics: Option<Vec<(i64, String)>>,
    clin_all: bool,
    clin_sel: Vec<bool>,
}

/// FormRpRouting_Load as the report list opens it; the "Routing Slips report run." entry 24.3 writes once the
/// window closes is written here as it opens (the same entry, whether or not anything prints).
pub(super) fn open(s: &mut Session, shown: NaiveDate) -> Result<Box<dyn ReportDialog>, String> {
    let mut provs = vec![];
    for p in s.daily_providers().map_err(|e| e.0)? {
        let d = s.daily_prov_long_desc(&p).map_err(|e| e.0)?;
        provs.push((p.prov_num, d));
    }
    let clinics_on = s.db.pref("EasyNoClinics").map_err(|e| e.to_string())?.as_deref() != Some("1");
    let clinics = if clinics_on {
        // Clinics.GetForUserod with "Unassigned" first.
        let mut v = vec![(0, "Unassigned".to_string())];
        for c in s.db.select::<cd_model::Clinic>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())? {
            v.push((c.clinic_num, c.abbr));
        }
        Some(v)
    } else {
        None
    };
    let user = s.user.clone();
    cd_core::security_log::write(&mut s.db, &user, cd_model::EnumPermType::Reports, 0, "Routing Slips report run.", 0).map_err(|e| e.to_string())?;
    let today = chrono::Local::now().date_naive();
    let n = provs.len();
    let cn = clinics.as_ref().map_or(0, |c| c.len());
    Ok(Box::new(RoutingDialog { date: short_date_raw(today), shown, provs, prov_all: true, prov_sel: vec![false; n], clinics, clin_all: true, clin_sel: vec![false; cn] }))
}

impl RoutingDialog {
    /// butOK_Click: Err for the checks that keep the window open; Ok with the printing's own problem, if any, once
    /// it has tried (the window closes then, as 24.3's does).
    fn run(&self, s: &mut Session) -> Result<Option<String>, String> {
        let date = if self.date.trim().is_empty() {
            return Err("Date is required.".into());
        } else {
            parse_short_date(&self.date).ok_or("Please fix data entry errors first.")?
        };
        if !self.prov_all && !self.prov_sel.iter().any(|x| *x) {
            return Err("You must select at least one provider.".into());
        }
        let provs: Vec<i64> = if self.prov_all { vec![] } else { self.provs.iter().zip(&self.prov_sel).filter(|(_, s)| **s).map(|(p, _)| p.0).collect() };
        let mut clinics: Vec<i64> = vec![];
        if let Some(list) = &self.clinics {
            if !self.clin_all && !self.clin_sel.iter().any(|x| *x) {
                return Err("You must select at least one clinic.".into());
            }
            clinics = if self.clin_all { list.iter().map(|c| c.0).collect() } else { list.iter().zip(&self.clin_sel).filter(|(_, s)| **s).map(|(c, _)| c.0).collect() };
        }
        let printed = (|| {
            let apts = s.routing_apts(date, &provs, &clinics).map_err(|e| e.0)?;
            let def = s.routing_slip_menu_def().map_err(|e| e.0)?;
            super::sheets_fill::print_routing_slips(s, &apts, def)
        })();
        Ok(printed.err())
    }
}

impl ReportDialog for RoutingDialog {
    fn title(&self) -> String {
        "Routing Slips".into()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        let mut result = None;
        ui.set_min_width(420.0);
        ui.horizontal(|ui| {
            ui.label("Date");
            ui.add(TextEdit::singleline(&mut self.date).desired_width(100.0));
            if ui.button("Today").clicked() {
                self.date = short_date_raw(chrono::Local::now().date_naive());
            }
            if ui.button("Displayed").on_hover_text("The day shown in the appointment book").clicked() {
                self.date = short_date_raw(self.shown);
            }
        });
        ui.add_space(6.0);
        ui.columns(if self.clinics.is_some() { 2 } else { 1 }, |cols| {
            let ui = &mut cols[0];
            ui.label(RichText::new("Providers").strong());
            if ui.checkbox(&mut self.prov_all, "All").clicked() && self.prov_all {
                self.prov_sel.iter_mut().for_each(|x| *x = false);
            }
            egui::ScrollArea::vertical().id_salt("routing_provs").max_height(220.0).show(ui, |ui| {
                for (i, (_, d)) in self.provs.iter().enumerate() {
                    if ui.selectable_label(self.prov_sel[i], d).clicked() {
                        self.prov_sel[i] = !self.prov_sel[i];
                        if self.prov_sel.iter().any(|x| *x) {
                            self.prov_all = false;
                        }
                    }
                }
            });
            if let Some(list) = &self.clinics {
                let ui = &mut cols[1];
                ui.label(RichText::new("Clinics").strong());
                if ui.checkbox(&mut self.clin_all, "All").clicked() && self.clin_all {
                    self.clin_sel.iter_mut().for_each(|x| *x = false);
                }
                egui::ScrollArea::vertical().id_salt("routing_clinics").max_height(220.0).show(ui, |ui| {
                    for (i, (_, d)) in list.iter().enumerate() {
                        if ui.selectable_label(self.clin_sel[i], d).clicked() {
                            self.clin_sel[i] = !self.clin_sel[i];
                            if self.clin_sel.iter().any(|x| *x) {
                                self.clin_all = false;
                            }
                        }
                    }
                });
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked() {
                    *close = true;
                }
                if ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                    match self.run(s) {
                        Ok(problem) => {
                            *close = true;
                            result = problem.map(Err);
                        }
                        Err(e) => result = Some(Err(e)),
                    }
                }
            });
        });
        result
    }
}
