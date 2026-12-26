//! Lists > Sites (FrmSites / FrmSiteEdit), Pharmacies (FormPharmacies / FormPharmacyEdit) and Lab Cases
//! (FormLabCases, with FormLabCaseEdit from Edit Appointment), and File > User Password (FormUserPassword) and User
//! Settings (FrmUserSetting).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::appt_edit::LabCaseEdit;
use cd_core::lists_more2::{LabCaseFilter, LabCaseRow, UserSettings};
use cd_core::Session;
use cd_model::{Clinic, Pharmacy, PlaceOfService, Provider, Site, ZipCode};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

#[cfg(test)]
#[path = "lists_user_test.rs"]
mod lists_user_test;

pub(super) struct SitesWin {
    pub list: Vec<Site>,
    pub sel: Option<usize>,
    pub changed: bool,
}

pub(super) struct SiteEdit {
    pub site: Site,
    pub provs: Vec<Provider>,
    pub zips: Vec<ZipCode>,
}

pub(super) struct PharmWin {
    pub list: Vec<Pharmacy>,
    pub grid: cd_core::grid::Grid,
    pub sel: Option<usize>,
    pub changed: bool,
}

pub(super) struct PharmEdit {
    pub p: Pharmacy,
    /// The clinics the box shows (the user's), and those picked.
    pub clinics: Vec<Clinic>,
    pub picked: Vec<i64>,
    pub clinics_on: bool,
}

pub(super) struct LabWin {
    pub f: LabCaseFilter,
    pub rows: Vec<LabCaseRow>,
    pub sel: Option<usize>,
    pub clinics: Vec<Clinic>,
    pub clinics_on: bool,
    pub edit: Option<(Box<LabCaseEdit>, bool)>,
}

pub(super) struct PasswordWin {
    pub user_name: String,
    pub current: String,
    pub new: String,
    pub show: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Ask {
    SiteDelete,
    PharmDelete,
}

#[derive(Default)]
pub(super) struct State {
    pub sites: Option<SitesWin>,
    pub site_edit: Option<SiteEdit>,
    pub pharms: Option<PharmWin>,
    pub pharm_edit: Option<PharmEdit>,
    pub labs: Option<LabWin>,
    pub password: Option<PasswordWin>,
    pub settings: Option<UserSettings>,
    pub ask: Option<(Ask, String)>,
    pub notice: Option<String>,
}

fn buttons(ui: &mut egui::Ui, names: &[&str]) -> Option<usize> {
    let mut out = None;
    ui.horizontal(|ui| {
        for (i, n) in names.iter().enumerate() {
            if ui.add(Button::new(*n).min_size(vec2(75.0, 24.0))).clicked() {
                out = Some(i);
            }
        }
    });
    out
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &cd_core::grid::Grid, size: egui::Vec2, sel: Option<usize>) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid(&mut child, id, g, sel)
}

fn field(ui: &mut egui::Ui, label: &str, text: &mut String, width: f32) -> egui::Response {
    ui.label(label);
    let r = ui.add(TextEdit::singleline(text).desired_width(width));
    ui.end_row();
    r
}

/// The PlaceOfService values in order (comboPlaceService.Items.AddEnums).
fn places() -> Vec<PlaceOfService> {
    (0..).map(PlaceOfService).take_while(|p| !p.name().is_empty()).collect()
}

fn refill_pharms(s: &mut Session, w: &mut PharmWin) -> Result<(), String> {
    w.list = s.pharmacies().map_err(|e| e.0)?;
    w.grid = s.pharmacies_grid(&w.list).map_err(|e| e.0)?;
    w.sel = None;
    Ok(())
}

impl Main {
    pub(super) fn lists_sites_open(&mut self) {
        let s = &mut self.session;
        match s.sites_open_check().and_then(|_| s.sites()) {
            Ok(list) => self.lists_more2.sites = Some(SitesWin { list, sel: None, changed: false }),
            Err(e) => self.lists_more2.notice = Some(e.0),
        }
    }

    pub(super) fn lists_pharmacies_open(&mut self) {
        let mut w = PharmWin { list: vec![], grid: cd_core::grid::Grid::new("Pharmacies", &[]), sel: None, changed: false };
        match refill_pharms(&mut self.session, &mut w) {
            Ok(()) => self.lists_more2.pharms = Some(w),
            Err(e) => self.lists_more2.notice = Some(e),
        }
    }

    pub(super) fn lists_lab_cases_open(&mut self) {
        let s = &mut self.session;
        let r = (|| -> cd_core::Result<LabWin> {
            let clinics_on = cd_core::clinics::enabled(&mut s.db)?;
            let user = s.user.clone();
            let clinics = cd_core::clinics::for_user(&mut s.db, &user, false)?;
            let current = cd_core::clinics::current();
            let f = LabCaseFilter { date_from: String::new(), date_to: String::new(), show_completed: false, show_unattached: false, clinic_all: current == 0, clinic_num: current };
            let rows = s.lab_cases_rows(&f)?.unwrap_or_default();
            Ok(LabWin { f, rows, sel: None, clinics, clinics_on, edit: None })
        })();
        match r {
            Ok(w) => self.lists_more2.labs = Some(w),
            Err(e) => self.lists_more2.notice = Some(e.0),
        }
    }

    pub(super) fn user_password_open(&mut self) {
        match self.session.user_password_open_check() {
            Ok(()) => self.lists_more2.password = Some(PasswordWin { user_name: self.session.user.user_name.clone(), current: String::new(), new: String::new(), show: false }),
            Err(e) => self.lists_more2.notice = Some(e.0),
        }
    }

    pub(super) fn user_settings_open(&mut self) {
        match self.session.user_settings_open() {
            Ok(w) => self.lists_more2.settings = Some(w),
            Err(e) => self.lists_more2.notice = Some(e.0),
        }
    }

    /// File > User Password and User Settings.
    pub(super) fn file_user_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("User Password").clicked() {
            self.user_password_open();
            ui.close();
        }
        if ui.button("User Settings").clicked() {
            self.user_settings_open();
            ui.close();
        }
    }

    pub(super) fn lists_more2_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.lists_more2;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("lm2_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                ok = ui.button("OK").clicked();
            });
            if ok {
                st.notice = None;
            }
            return Ok(());
        }
        if let Some((a, q)) = st.ask.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("lm2_ask")).show(ctx, |ui| {
                ui.label(&q);
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                st.ask = None;
                if yes {
                    answer_ask(st, s, a);
                }
            }
            return Ok(());
        }
        show_sites(ctx, st, s);
        show_pharms(ctx, st, s);
        let goto = show_labs(ctx, st, s);
        show_password(ctx, st, s);
        show_settings(ctx, st, s);
        if let Some(apt) = goto {
            // GoToAptNum: the appointment's patient selected and the Appointments module on its day.
            let a = self.session.db.select_one::<cd_model::Appointment>(apt).map_err(|e| e.to_string())?.unwrap_or_default();
            self.select_patient_num(a.pat_num)?;
            self.schedule.date = a.apt_date_time.date();
            self.schedule.selected_apt = a.apt_num;
            self.switch_module(super::shell::Module::Appointments)?;
        }
        Ok(())
    }
}

fn answer_ask(st: &mut State, s: &mut Session, a: Ask) {
    let r = match a {
        Ask::SiteDelete => {
            let Some(e) = st.site_edit.as_ref() else { return };
            let num = e.site.site_num;
            s.site_delete(num).map(|_| {
                st.site_edit = None;
                if let Some(w) = st.sites.as_mut() {
                    w.changed = true;
                    if let Ok(l) = s.sites() {
                        w.list = l;
                    }
                }
            })
        }
        Ask::PharmDelete => {
            let Some(e) = st.pharm_edit.as_ref() else { return };
            let num = e.p.pharmacy_num;
            s.pharmacy_delete(num).map(|_| {
                st.pharm_edit = None;
                if let Some(w) = st.pharms.as_mut() {
                    w.changed = true;
                    if let Err(x) = refill_pharms(s, w) {
                        st.notice = Some(x);
                    }
                }
            })
        }
    };
    if let Err(e) = r {
        st.notice = Some(e.0);
    }
}

fn site_edit_open(s: &mut Session, site: Site) -> Result<SiteEdit, String> {
    let provs = s.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())?;
    let zips = s.db.select::<ZipCode>("WHERE IsFrequent = 1 ORDER BY ZipCodeDigits", ()).map_err(|e| e.to_string())?;
    Ok(SiteEdit { site, provs, zips })
}

fn show_sites(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = st.site_edit.as_mut() {
        let mut act = None;
        let title = "Edit Site";
        egui::Window::new(title).id(egui::Id::unique("lm2_site_edit")).resizable(false).collapsible(false).show(ctx, |ui| {
            egui::Grid::new("lm2_site_g").num_columns(2).show(ui, |ui| {
                field(ui, "Description", &mut e.site.description, 260.0);
                ui.label("Place of Service");
                egui::ComboBox::from_id_salt("lm2_site_pos").selected_text(e.site.place_service.name()).width(260.0).show_ui(ui, |ui| {
                    for p in places() {
                        ui.selectable_value(&mut e.site.place_service, p, p.name());
                    }
                });
                ui.end_row();
                ui.label("Provider");
                let cur = e.provs.iter().find(|p| p.prov_num == e.site.prov_num).map(|p| p.abbr.clone()).unwrap_or_else(|| "None".into());
                egui::ComboBox::from_id_salt("lm2_site_prov").selected_text(cur).show_ui(ui, |ui| {
                    ui.selectable_value(&mut e.site.prov_num, 0, "None");
                    for p in &e.provs {
                        ui.selectable_value(&mut e.site.prov_num, p.prov_num, &p.abbr);
                    }
                });
                ui.end_row();
                field(ui, "Address", &mut e.site.address, 260.0);
                field(ui, "Address2", &mut e.site.address2, 260.0);
                field(ui, "City", &mut e.site.city, 200.0);
                field(ui, "ST", &mut e.site.state, 60.0);
                ui.label("Zip");
                ui.horizontal(|ui| {
                    let r = ui.add(TextEdit::singleline(&mut e.site.zip).desired_width(100.0));
                    // textZip_Validating: five or more digits typed with City and ST blank fill them from the one
                    // zip code that matches.
                    if r.lost_focus() && e.site.zip.chars().count() >= 5 && e.site.city.is_empty() && e.site.state.is_empty() {
                        if let Ok(m) = s.db.select::<ZipCode>("WHERE ZipCodeDigits = ?", (e.site.zip.clone(),)) {
                            if m.len() == 1 {
                                e.site.city = m[0].city.clone();
                                e.site.state = m[0].state.clone();
                            }
                        }
                    }
                    egui::ComboBox::from_id_salt("lm2_site_zip").selected_text("").width(24.0).show_ui(ui, |ui| {
                        for z in &e.zips {
                            if ui.selectable_label(false, format!("{} ({})", z.zip_code_digits, z.city)).clicked() {
                                e.site.city = z.city.clone();
                                e.site.state = z.state.clone();
                                e.site.zip = z.zip_code_digits.clone();
                            }
                        }
                    });
                });
                ui.end_row();
                ui.label("Note");
                ui.add(TextEdit::multiline(&mut e.site.note).desired_width(260.0).desired_rows(3));
                ui.end_row();
            });
            act = buttons(ui, &["Delete", "Save", "Cancel"]);
        });
        match act {
            Some(0) => {
                if e.site.site_num == 0 {
                    st.site_edit = None;
                } else {
                    st.ask = Some((Ask::SiteDelete, "Delete Site?".into()));
                }
            }
            Some(1) => match s.site_save(&mut e.site) {
                Ok(()) => {
                    st.site_edit = None;
                    if let Some(w) = st.sites.as_mut() {
                        w.changed = true;
                        match s.sites() {
                            Ok(l) => w.list = l,
                            Err(x) => st.notice = Some(x.0),
                        }
                    }
                }
                Err(x) => st.notice = Some(x.0),
            },
            Some(_) => {
                st.site_edit = None;
                // Closed without saving: FillGrid and _isChanged as 24.3 does after any edit window.
                if let Some(w) = st.sites.as_mut() {
                    w.changed = true;
                }
            }
            None => {}
        }
        return;
    }
    let Some(w) = st.sites.as_mut() else { return };
    let mut act = None;
    let mut dbl = None;
    let mut open = true;
    egui::Window::new("Sites").id(egui::Id::unique("lm2_sites")).resizable(false).open(&mut open).show(ctx, |ui| {
        let g = Session::sites_grid(&w.list);
        let r = grid_box(ui, "lm2_sites_grid", &g, vec2(560.0, 400.0), w.sel);
        if let Some(i) = r.clicked {
            w.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
        }
        act = buttons(ui, &["Add", "Close"]);
    });
    let open_edit = match (dbl, act) {
        (Some(i), _) => Some(w.list[i].clone()),
        (None, Some(0)) => Some(Site::default()),
        _ => None,
    };
    if let Some(site) = open_edit {
        match site_edit_open(s, site) {
            Ok(e) => st.site_edit = Some(e),
            Err(x) => st.notice = Some(x),
        }
        return;
    }
    if act == Some(1) || !open {
        let changed = w.changed;
        st.sites = None;
        if let Err(e) = s.sites_close(changed) {
            st.notice = Some(e.0);
        }
    }
}

fn show_pharms(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = st.pharm_edit.as_mut() {
        let mut act = None;
        egui::Window::new("Pharmacy").id(egui::Id::unique("lm2_pharm_edit")).resizable(false).collapsible(false).show(ctx, |ui| {
            egui::Grid::new("lm2_pharm_g").num_columns(2).show(ui, |ui| {
                field(ui, "Store Name", &mut e.p.store_name, 260.0);
                field(ui, "Phone", &mut e.p.phone, 140.0);
                field(ui, "Fax", &mut e.p.fax, 140.0);
                field(ui, "Address", &mut e.p.address, 260.0);
                field(ui, "Address2", &mut e.p.address2, 260.0);
                ui.label("City, ST, Zip");
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut e.p.city).desired_width(140.0));
                    ui.add(TextEdit::singleline(&mut e.p.state).desired_width(40.0));
                    ui.add(TextEdit::singleline(&mut e.p.zip).desired_width(80.0));
                });
                ui.end_row();
                if e.clinics_on {
                    ui.label("Clinics");
                    ui.vertical(|ui| {
                        for c in &e.clinics {
                            let mut on = e.picked.contains(&c.clinic_num);
                            if ui.checkbox(&mut on, &c.abbr).changed() {
                                if on {
                                    e.picked.push(c.clinic_num);
                                } else {
                                    e.picked.retain(|x| *x != c.clinic_num);
                                }
                            }
                        }
                    });
                    ui.end_row();
                }
                ui.label("Note");
                ui.add(TextEdit::multiline(&mut e.p.note).desired_width(260.0).desired_rows(3));
                ui.end_row();
            });
            act = buttons(ui, &["Delete", "Save", "Cancel"]);
        });
        match act {
            Some(0) => {
                if e.p.pharmacy_num == 0 {
                    st.pharm_edit = None;
                } else {
                    st.ask = Some((Ask::PharmDelete, "Delete this Pharmacy?".into()));
                }
            }
            Some(1) => {
                // The clinics shown, in the clinic list's order, as the box would list the picked ones.
                let shown: Vec<i64> = e.clinics.iter().map(|c| c.clinic_num).collect();
                let picked: Vec<i64> = shown.iter().copied().filter(|c| e.picked.contains(c)).collect();
                match s.pharmacy_save(&mut e.p, &picked, &shown) {
                    Ok(()) => {
                        st.pharm_edit = None;
                        if let Some(w) = st.pharms.as_mut() {
                            w.changed = true;
                            if let Err(x) = refill_pharms(s, w) {
                                st.notice = Some(x);
                            }
                        }
                    }
                    Err(x) => st.notice = Some(x.0),
                }
            }
            Some(_) => {
                st.pharm_edit = None;
                if let Some(w) = st.pharms.as_mut() {
                    w.changed = true;
                }
            }
            None => {}
        }
        return;
    }
    let Some(w) = st.pharms.as_mut() else { return };
    let mut act = None;
    let mut dbl = None;
    let mut open = true;
    egui::Window::new("Pharmacies").id(egui::Id::unique("lm2_pharms")).resizable(false).open(&mut open).show(ctx, |ui| {
        let r = grid_box(ui, "lm2_pharms_grid", &w.grid, vec2(720.0, 400.0), w.sel);
        if let Some(i) = r.clicked {
            w.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
        }
        act = buttons(ui, &["Add", "Close"]);
    });
    let open_edit = match (dbl, act) {
        (Some(i), _) => Some(w.list[i].clone()),
        (None, Some(0)) => Some(Pharmacy::default()),
        _ => None,
    };
    if let Some(p) = open_edit {
        let r = (|| -> cd_core::Result<PharmEdit> {
            let clinics_on = cd_core::clinics::enabled(&mut s.db)?;
            let user = s.user.clone();
            let clinics = if clinics_on { cd_core::clinics::for_user(&mut s.db, &user, false)? } else { vec![] };
            let links = s.pharmacy_clinics(p.pharmacy_num)?;
            let picked = links.iter().map(|l| l.clinic_num).filter(|c| clinics.iter().any(|x| x.clinic_num == *c)).collect();
            Ok(PharmEdit { p, clinics, picked, clinics_on })
        })();
        match r {
            Ok(e) => st.pharm_edit = Some(e),
            Err(x) => st.notice = Some(x.0),
        }
        return;
    }
    if act == Some(1) || !open {
        let changed = w.changed;
        st.pharms = None;
        if let Err(e) = s.pharmacies_close(changed) {
            st.notice = Some(e.0);
        }
    }
}

/// Lab Cases; Some(appointment) when Go To Appointment closes it.
fn show_labs(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Option<i64> {
    let w = st.labs.as_mut()?;
    if let Some((e, ask)) = w.edit.as_mut() {
        match super::appt_edit::more::lab_case_edit_window(ctx, s, e, ask) {
            Ok(Some(ok)) => {
                let num = e.case.lab_case_num;
                w.edit = None;
                // Cancel leaves the grid as it is (its sort kept); Save and Delete fill it again.
                if ok {
                    match s.lab_cases_rows(&w.f) {
                        Ok(Some(rows)) => {
                            w.rows = rows;
                            w.sel = w.rows.iter().position(|r| r.lab_case_num == num);
                        }
                        Ok(None) => {}
                        Err(x) => st.notice = Some(x.0),
                    }
                }
            }
            Ok(None) => {}
            Err(x) => st.notice = Some(x),
        }
        return None;
    }
    let mut refill = false;
    let mut refresh = false;
    let mut act = None;
    let mut dbl = None;
    let mut open = true;
    let mut goto_click = false;
    egui::Window::new("Lab Cases").id(egui::Id::unique("lm2_labs")).resizable(true).open(&mut open).default_size([940.0, 560.0]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            egui::Grid::new("lm2_labs_dates").num_columns(2).show(ui, |ui| {
                ui.label("From Date");
                ui.add(TextEdit::singleline(&mut w.f.date_from).desired_width(90.0));
                ui.end_row();
                ui.label("To Date");
                ui.add(TextEdit::singleline(&mut w.f.date_to).desired_width(90.0));
                ui.end_row();
            });
            ui.vertical(|ui| {
                ui.checkbox(&mut w.f.show_unattached, "Show Unattached");
                ui.checkbox(&mut w.f.show_completed, "Show Completed");
            });
            if w.clinics_on {
                ui.label("Clinic");
                let cur = if w.f.clinic_all { "All".to_string() } else { w.clinics.iter().find(|c| c.clinic_num == w.f.clinic_num).map(|c| c.abbr.clone()).unwrap_or_else(|| "Unassigned".into()) };
                egui::ComboBox::from_id_salt("lm2_labs_clinic").selected_text(cur).show_ui(ui, |ui| {
                    if ui.selectable_label(w.f.clinic_all, "All").clicked() {
                        w.f.clinic_all = true;
                        refill = true;
                    }
                    for c in &w.clinics {
                        if ui.selectable_label(!w.f.clinic_all && w.f.clinic_num == c.clinic_num, &c.abbr).clicked() {
                            w.f.clinic_all = false;
                            w.f.clinic_num = c.clinic_num;
                            refill = true;
                        }
                    }
                });
            }
            if ui.add(Button::new("Refresh").min_size(vec2(75.0, 24.0))).clicked() {
                refresh = true;
            }
        });
        let g = Session::lab_cases_grid(&w.rows);
        let r = grid_box(ui, "lm2_labs_grid", &g, vec2(ui.available_width().max(600.0), 420.0), w.sel);
        if let Some(i) = r.clicked {
            w.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
        }
        ui.horizontal(|ui| {
            if ui.add(Button::new("Go To Appointment").min_size(vec2(130.0, 24.0))).clicked() {
                goto_click = true;
            }
            act = buttons(ui, &["Print", "Close"]);
        });
    });
    if refresh {
        let valid = w.f.date_from.trim().is_empty() || cd_core::format::parse_short_date(&w.f.date_from).is_some();
        if !valid {
            st.notice = Some("Please fix errors first.".into());
        } else {
            refill = true;
        }
    }
    if refill {
        match s.lab_cases_rows(&w.f) {
            Ok(Some(rows)) => {
                w.rows = rows;
                w.sel = None;
            }
            Ok(None) => {}
            Err(x) => st.notice = Some(x.0),
        }
    }
    if let Some(i) = dbl {
        let num = w.rows[i].lab_case_num;
        match s.lab_case_edit(num) {
            Ok(e) => w.edit = Some((Box::new(e), false)),
            Err(_) => {
                // Abort: the case is gone; the grid fills again.
                if let Ok(Some(rows)) = s.lab_cases_rows(&w.f) {
                    w.rows = rows;
                }
            }
        }
        return None;
    }
    if goto_click {
        match s.lab_case_go_to(w.sel.and_then(|i| w.rows.get(i))) {
            Ok(apt) => {
                st.labs = None;
                return Some(apt);
            }
            Err(x) => st.notice = Some(x.0),
        }
        return None;
    }
    match act {
        Some(0) => {
            if w.rows.is_empty() {
                st.notice = Some("Nothing to print.".into());
            } else {
                let doc = cd_core::lists_more2::lab_cases_doc(&w.rows);
                if let Err(e) = super::printing::print_logged(s, &doc, "Lab case list printed", true, 0) {
                    st.notice = Some(e);
                }
            }
        }
        Some(1) => st.labs = None,
        _ if !open => st.labs = None,
        _ => {}
    }
    None
}

fn show_password(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.password.as_mut() else { return };
    let mut act = None;
    egui::Modal::new(egui::Id::unique("lm2_password")).show(ctx, |ui| {
        ui.label(RichText::new("Change Password").strong());
        egui::Grid::new("lm2_pw_g").num_columns(2).show(ui, |ui| {
            ui.label("User Name");
            ui.label(&w.user_name);
            ui.end_row();
            ui.label("Current Password");
            ui.add(TextEdit::singleline(&mut w.current).password(true).desired_width(200.0));
            ui.end_row();
            ui.label("New Password");
            ui.add(TextEdit::singleline(&mut w.new).password(!w.show).desired_width(200.0));
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut w.show, "Show");
            ui.end_row();
        });
        act = buttons(ui, &["Save", "Cancel"]);
    });
    match act {
        Some(0) => {
            let (cur, new) = (w.current.clone(), w.new.clone());
            match s.user_password_change(&cur, &new) {
                Ok(()) => st.password = None,
                Err(e) => st.notice = Some(e.0),
            }
        }
        Some(_) => st.password = None,
        None => {}
    }
}

fn show_settings(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.settings.as_mut() else { return };
    let mut act = None;
    let mut open = true;
    egui::Window::new("User Settings").id(egui::Id::unique("lm2_settings")).resizable(false).collapsible(false).open(&mut open).show(ctx, |ui| {
        ui.checkbox(&mut w.suppress_message, "Close/Log off message is suppressed");
        ui.checkbox(&mut w.diff_chart_color, "Chart graphics color distinguishes current provider");
        ui.horizontal(|ui| {
            ui.label("Automatic logoff time in minutes\n(Note: Edit in User Edit window inside Security Settings)");
            ui.add_enabled(false, TextEdit::singleline(&mut w.log_off_minutes).desired_width(30.0));
        });
        act = buttons(ui, &["Save"]);
    });
    if act == Some(0) {
        let w = w.clone();
        st.settings = None;
        if let Err(e) = s.user_settings_save(&w) {
            st.notice = Some(e.0);
        }
    } else if !open {
        st.settings = None;
    }
}
