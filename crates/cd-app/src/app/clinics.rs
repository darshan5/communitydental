//! Clinics: Setup > Clinics (FormClinics, FormClinicEdit), Setup > Show Features (FormShowFeatures) and the main
//! window's Clinics menu (RefreshMenuClinics, RefreshCurrentClinic).
use super::shell::Main;
use super::widgets;
use cd_core::clinics::{ClinicEdit, ClinicsView, ShowFeatures, SHOW_FEATURES};
use cd_core::grid::{cells, Grid};
use cd_model::{DefCat, DefLink, DefLinkType, PlaceOfService};
use eframe::egui::{self, vec2, Button, ComboBox, TextEdit};

#[cfg(test)]
#[path = "clinics_test.rs"]
mod clinics_test;

pub(super) struct ListWin {
    pub(super) v: ClinicsView,
    pub(super) sel: Vec<usize>,
    pub(super) move_to: Option<i64>,
    /// The Move Patients question showing.
    pub(super) ask_move: Option<String>,
}

pub(super) struct EditWin {
    pub(super) e: ClinicEdit,
    pub(super) provs: Vec<(i64, String)>,
    pub(super) regions: Vec<(i64, String)>,
    pub(super) bill_types: Vec<(i64, String)>,
    pub(super) specialty_names: Vec<(i64, String)>,
    pub(super) spec_sel: Option<usize>,
    pub(super) picking_specialty: bool,
}

pub(in crate::app) struct FeaturesWin {
    pub(super) f: ShowFeatures,
    /// The clinic box's password prompt and its text.
    pub(super) password: Option<String>,
    /// The eConnector question after the password.
    pub(super) ask_econnector: bool,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) list: Option<ListWin>,
    pub(super) edit: Option<EditWin>,
    pub(super) features: Option<FeaturesWin>,
    /// The clinic picker (more than 29 clinics, or Move Patients' "To" box): its clinics and the target.
    pub(super) picker: Option<(Vec<(i64, String, String)>, PickFor)>,
    pub(super) notice: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum PickFor {
    Current,
    MoveTo,
}

fn window(title: &str, id: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).id(egui::Id::unique(id)).collapsible(false).resizable(false)
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, is_sel: impl Fn(usize) -> bool) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid_with(&mut child, id, g, is_sel)
}

impl Main {
    /// Setup menu items: Clinics (only with clinics on, as 24.3 shows it) and Show Features.
    pub(super) fn clinics_setup_menu(&mut self, ui: &mut egui::Ui) {
        // 24.3 hides these menu items by the setting alone (PrefC.GetBool(EasyNoClinics)), so the first clinic can be added.
        let on = cd_core::clinics::setting_on(&mut self.session.db).unwrap_or(false);
        if on && ui.button("Clinics").clicked() {
            ui.close();
            self.clinics_open();
        }
        if ui.button("Show Features").clicked() {
            ui.close();
            match self.session.show_features_open() {
                Ok(f) => self.clinics.features = Some(FeaturesWin { f, password: None, ask_econnector: false }),
                Err(e) => self.clinics.notice = Some(e.0),
            }
        }
    }

    pub(super) fn clinics_open(&mut self) {
        match self.session.clinics_open() {
            Ok(v) => self.clinics.list = Some(ListWin { v, sel: vec![], move_to: None, ask_move: None }),
            Err(e) => self.clinics.notice = Some(e.0),
        }
    }

    /// The main window's Clinics menu (clinics on): Headquarters and the user's clinics, the current one checked; a
    /// picker when there are 30 or more.
    pub(super) fn clinics_main_menu(&mut self, ui: &mut egui::Ui) {
        if !cd_core::clinics::setting_on(&mut self.session.db).unwrap_or(false) {
            return;
        }
        let Ok(menu) = self.session.clinic_menu() else { return };
        let title = if menu.current == 0 {
            "Clinics".to_string()
        } else {
            format!("Clinic: {}", menu.items.iter().find(|i| i.0 == menu.current).map(|i| i.1.clone()).unwrap_or_default())
        };
        ui.menu_button(title, |ui| {
            if menu.picker {
                if ui.button("Choose clinic...").clicked() {
                    ui.close();
                    let user = self.session.user.clone();
                    if let Ok(list) = cd_core::clinics::for_user(&mut self.session.db, &user, false) {
                        let mut rows: Vec<(i64, String, String)> = list.into_iter().map(|c| (c.clinic_num, c.abbr, c.description)).collect();
                        if !user.clinic_is_restricted {
                            rows.insert(0, (0, String::new(), "Headquarters".into()));
                        }
                        self.clinics.picker = Some((rows, PickFor::Current));
                    }
                }
                return;
            }
            for (i, (num, name)) in menu.items.iter().enumerate() {
                if ui.add(Button::new(name).selected(*num == menu.current)).clicked() {
                    ui.close();
                    self.clinic_choose(*num);
                }
                if i == 0 && *num == 0 {
                    ui.separator();
                }
            }
        });
    }

    /// RefreshCurrentClinic: the clinic saved (SetClinicNum) and the module reloaded.
    pub(super) fn clinic_choose(&mut self, num: i64) {
        if let Err(e) = self.session.clinic_set(num) {
            self.clinics.notice = Some(e.0);
            return;
        }
        // The appointment book reloads its views and operatories for the clinic.
        self.schedule.day = None;
        self.schedule.view = None;
    }

    pub(super) fn clinics_show(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.clinics_list_show(ctx);
        self.clinics_edit_show(ctx);
        self.clinics_features_show(ctx);
        self.clinics_picker_show(ctx);
        if let Some(n) = self.clinics.notice.clone() {
            let mut close = false;
            window("Clinics", "cl_notice").show(ctx, |ui| {
                ui.label(&n);
                if ui.button("OK").clicked() {
                    close = true;
                }
            });
            if close {
                self.clinics.notice = None;
            }
        }
        Ok(())
    }

    fn clinics_list_show(&mut self, ctx: &egui::Context) {
        let Some(w) = self.clinics.list.as_mut() else { return };
        let names = self.session.clinic_specialty_names().unwrap_or_default();
        let rows = w.v.rows(&names);
        let shown: Vec<i64> = rows.iter().map(|r| r.0).collect();
        let mut g = Grid::new("Clinics", &[("Abbr", 120.0), ("Description", 200.0), ("Specialty", 150.0), ("Pat Count", 80.0), ("Hidden", 40.0)]);
        for (_, c) in &rows {
            g.add(cells(c.iter().cloned()));
        }
        let (mut add, mut edit, mut up, mut down, mut close, mut move_pats, mut pick_to) = (None, None, false, false, false, false, false);
        let mut alpha_clicked = false;
        window("Clinics", "cl_list").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let r = grid_box(ui, "cl_grid", &g, vec2(620.0, 420.0), |i| w.sel.contains(&i));
                if let Some(i) = r.clicked {
                    if ui.input(|i| i.modifiers.ctrl) {
                        if let Some(p) = w.sel.iter().position(|x| *x == i) {
                            w.sel.remove(p);
                        } else {
                            w.sel.push(i);
                        }
                    } else {
                        w.sel = vec![i];
                    }
                }
                if let Some(i) = r.double_clicked {
                    edit = Some(i);
                }
                ui.vertical(|ui| {
                    ui.group(|ui| {
                        ui.label("Order");
                        if ui.checkbox(&mut w.v.alphabetical, "Order Alphabetical").clicked() {
                            alpha_clicked = true;
                        }
                        ui.add_enabled_ui(!w.v.alphabetical, |ui| {
                            up = ui.button("Up").clicked();
                            down = ui.button("Down").clicked();
                        });
                    });
                    ui.group(|ui| {
                        ui.label("Move Patients");
                        ui.horizontal(|ui| {
                            ui.label("To");
                            let to = w.move_to.and_then(|n| w.v.list.iter().find(|c| c.clinic_num == n)).map(|c| c.abbr.clone()).unwrap_or_default();
                            ui.add_enabled(false, TextEdit::singleline(&mut to.clone()).desired_width(80.0));
                            pick_to = ui.button("...").clicked();
                        });
                        move_pats = ui.button("Move").clicked();
                    });
                    if ui.checkbox(&mut w.v.show_hidden, "Show Hidden").clicked() {
                        w.sel.clear();
                    }
                    if ui.button("Add").clicked() {
                        add = Some(());
                    }
                    ui.add_space(20.0);
                    close = ui.button("Close").clicked();
                });
            });
        });
        let s = &mut self.session;
        if alpha_clicked {
            w.v.sort();
        }
        let sel = w.sel.first().copied();
        if up {
            match sel {
                None => self.clinics.notice = Some("Please select a clinic first.".into()),
                Some(i) => {
                    w.v.up(&shown, i);
                    let n = shown[i];
                    w.sel = w.v.rows(&names).iter().position(|r| r.0 == n).into_iter().collect();
                }
            }
        }
        if down {
            match sel {
                None => self.clinics.notice = Some("Please select a clinic first.".into()),
                Some(i) => {
                    w.v.down(&shown, i);
                    let n = shown[i];
                    w.sel = w.v.rows(&names).iter().position(|r| r.0 == n).into_iter().collect();
                }
            }
        }
        if pick_to {
            let rows = w.v.list.iter().filter(|c| shown.contains(&c.clinic_num)).map(|c| (c.clinic_num, c.abbr.clone(), c.description.clone())).collect();
            self.clinics.picker = Some((rows, PickFor::MoveTo));
        }
        if move_pats {
            let from: Vec<i64> = w.sel.iter().filter_map(|i| shown.get(*i).copied()).collect();
            match s.clinic_move_patients(&mut w.v, &from, w.move_to, false) {
                Ok(Some(q)) => w.ask_move = Some(q),
                Ok(None) => {}
                Err(e) => self.clinics.notice = Some(e.0),
            }
        }
        if let Some(q) = w.ask_move.clone() {
            let (mut yes, mut no) = (false, false);
            window("Move Patients", "cl_ask_move").show(ctx, |ui| {
                ui.label(&q);
                ui.horizontal(|ui| {
                    yes = ui.button("Yes").clicked();
                    no = ui.button("No").clicked();
                });
            });
            if yes || no {
                w.ask_move = None;
            }
            if yes {
                let from: Vec<i64> = w.sel.iter().filter_map(|i| shown.get(*i).copied()).collect();
                match s.clinic_move_patients(&mut w.v, &from, w.move_to, true) {
                    Ok(_) => self.clinics.notice = Some("Done".into()),
                    Err(e) => self.clinics.notice = Some(e.0),
                }
            }
        }
        if add.is_some() {
            match s.clinic_edit_open(&w.v, None) {
                Ok(e) => self.clinics.edit = Some(edit_win(s, e)),
                Err(e) => self.clinics.notice = Some(e.0),
            }
        }
        if let Some(i) = edit {
            let n = shown[i];
            if n != 0 {
                match s.require(cd_model::EnumPermType::ClinicEdit).and_then(|_| s.clinic_edit_open(&w.v, Some(n))) {
                    Ok(e) => self.clinics.edit = Some(edit_win(s, e)),
                    Err(e) => self.clinics.notice = Some(e.0),
                }
            }
        }
        if close {
            let v = self.clinics.list.take().unwrap().v;
            if let Err(e) = self.session.clinics_close(&v) {
                self.clinics.notice = Some(e.0);
            }
        }
    }

    fn clinics_edit_show(&mut self, ctx: &egui::Context) {
        let Some(w) = self.clinics.edit.as_mut() else { return };
        let (mut save, mut cancel, mut hide_clicked) = (false, false, false);
        let mut add_spec: Option<i64> = None;
        let mut remove_spec = false;
        window("Clinic", "cl_edit").default_width(720.0).show(ctx, |ui| {
            let c = &mut w.e.clinic;
            egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| {
                egui::Grid::new("cl_edit_g").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                    ui.label("Clinic Num");
                    ui.label(if c.clinic_num == 0 { String::new() } else { c.clinic_num.to_string() });
                    ui.label("External ID");
                    ui.add(TextEdit::singleline(&mut w.e.external_id).desired_width(120.0));
                    ui.end_row();
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut c.description).desired_width(220.0));
                    ui.label("Abbreviation");
                    ui.add(TextEdit::singleline(&mut c.abbr).desired_width(120.0));
                    ui.end_row();
                    ui.label("Phone");
                    ui.add(TextEdit::singleline(&mut w.e.phone).desired_width(150.0));
                    ui.label("Fax");
                    ui.add(TextEdit::singleline(&mut w.e.fax).desired_width(150.0));
                    ui.end_row();
                    for (label, a, a2, city, st, zip) in [
                        ("Address", &mut c.address, &mut c.address2, &mut c.city, &mut c.state, &mut c.zip),
                        ("Billing Address", &mut c.billing_address, &mut c.billing_address2, &mut c.billing_city, &mut c.billing_state, &mut c.billing_zip),
                        ("Pay To Address", &mut c.pay_to_address, &mut c.pay_to_address2, &mut c.pay_to_city, &mut c.pay_to_state, &mut c.pay_to_zip),
                    ] {
                        ui.label(label);
                        ui.add(TextEdit::singleline(a).desired_width(220.0));
                        ui.label("Address 2");
                        ui.add(TextEdit::singleline(a2).desired_width(220.0));
                        ui.end_row();
                        ui.label("City, ST, Zip");
                        ui.horizontal(|ui| {
                            ui.add(TextEdit::singleline(city).desired_width(120.0));
                            ui.add(TextEdit::singleline(st).desired_width(40.0));
                            ui.add(TextEdit::singleline(zip).desired_width(70.0));
                        });
                        ui.end_row();
                    }
                    ui.label("Bank Number");
                    ui.add(TextEdit::singleline(&mut c.bank_number).desired_width(150.0));
                    ui.label("Place of Service");
                    let names: Vec<String> = (0..=20).map(|i| PlaceOfService(i).name().to_string()).filter(|n| !n.is_empty() && n != "?").collect();
                    ComboBox::from_id_salt("cl_pos").selected_text(PlaceOfService(c.default_place_service.0).name()).show_ui(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            ui.selectable_value(&mut c.default_place_service, PlaceOfService(i as i64), n);
                        }
                    });
                    ui.end_row();
                    ui.label("Ins Billing Prov");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut w.e.ins_billing_mode, 0, "Default Practice");
                        ui.radio_value(&mut w.e.ins_billing_mode, 1, "Treating");
                        ui.radio_value(&mut w.e.ins_billing_mode, 2, "Specific");
                    });
                    let sel = w.provs.iter().find(|p| p.0 == w.e.ins_billing_prov).map(|p| p.1.clone()).unwrap_or_default();
                    ui.add_enabled_ui(w.e.ins_billing_mode == 2, |ui| {
                        ComboBox::from_id_salt("cl_insprov").selected_text(sel).show_ui(ui, |ui| {
                            for p in &w.provs {
                                ui.selectable_value(&mut w.e.ins_billing_prov, p.0, &p.1);
                            }
                        });
                    });
                    ui.end_row();
                    ui.label("Default Provider");
                    let sel = w.provs.iter().find(|p| p.0 == w.e.default_prov).map(|p| p.1.clone()).unwrap_or_default();
                    ui.horizontal(|ui| {
                        ComboBox::from_id_salt("cl_defprov").selected_text(sel).show_ui(ui, |ui| {
                            for p in &w.provs {
                                ui.selectable_value(&mut w.e.default_prov, p.0, &p.1);
                            }
                        });
                        if ui.button("None").clicked() {
                            w.e.default_prov = 0;
                        }
                    });
                    ui.label("Region");
                    let sel = w.regions.iter().find(|r| r.0 == c.region).map(|r| r.1.clone()).unwrap_or_else(|| "None".into());
                    ComboBox::from_id_salt("cl_region").selected_text(sel).show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.region, 0, "None");
                        for r in &w.regions {
                            ui.selectable_value(&mut c.region, r.0, &r.1);
                        }
                    });
                    ui.end_row();
                    ui.label("Default Billing Type");
                    let sel = w.bill_types.iter().find(|b| b.0 == w.e.billing_type).map(|b| b.1.clone()).unwrap_or_else(|| "Use Global Preference".into());
                    ComboBox::from_id_salt("cl_billtype").selected_text(sel).show_ui(ui, |ui| {
                        ui.selectable_value(&mut w.e.billing_type, 0, "Use Global Preference");
                        for b in &w.bill_types {
                            ui.selectable_value(&mut w.e.billing_type, b.0, &b.1);
                        }
                    });
                    ui.label("Auto Receive No Assignment");
                    let names = ["Off", "On", "Use Global Preference"];
                    ComboBox::from_id_salt("cl_autorec").selected_text(names[w.e.auto_receive.min(2)]).show_ui(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            ui.selectable_value(&mut w.e.auto_receive, i, *n);
                        }
                    });
                    ui.end_row();
                    ui.label("Email Alias Override");
                    ui.add(TextEdit::singleline(&mut c.email_alias_override).desired_width(220.0));
                    ui.label("Scheduling Note");
                    ui.add(TextEdit::multiline(&mut c.sched_note).desired_width(220.0).desired_rows(2));
                    ui.end_row();
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut c.is_medical_only, "Is Medical");
                    ui.checkbox(&mut c.use_bill_addr_on_claims, "Use Billing Address on Claims");
                    ui.checkbox(&mut c.is_ins_verify_excluded, "Exclude From Insurance Verification List");
                    ui.checkbox(&mut c.has_proc_on_rx, "Procedure Code Required on Rx");
                    ui.checkbox(&mut w.e.always_assign_ben, "Always Assign Benefits to the Patient");
                    if ui.checkbox(&mut c.is_hidden, "Hidden").clicked() {
                        hide_clicked = true;
                    }
                });
                ui.label("Specialties");
                let mut g = Grid::new("", &[("Specialty", 200.0)]);
                for l in &w.e.specialties {
                    let n = w.specialty_names.iter().find(|s| s.0 == l.def_num).map(|s| s.1.clone()).unwrap_or_default();
                    g.add(cells([n]));
                }
                ui.horizontal(|ui| {
                    let r = grid_box(ui, "cl_spec", &g, vec2(240.0, 110.0), |i| w.spec_sel == Some(i));
                    if r.clicked.is_some() {
                        w.spec_sel = r.clicked;
                    }
                    ui.vertical(|ui| {
                        if ui.button("Add").clicked() {
                            w.picking_specialty = true;
                        }
                        remove_spec = ui.button("Remove").clicked();
                    });
                    if w.picking_specialty {
                        ui.vertical(|ui| {
                            for (num, name) in &w.specialty_names {
                                if ui.button(name).clicked() {
                                    add_spec = Some(*num);
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                w.picking_specialty = false;
                            }
                        });
                    }
                });
            });
            ui.horizontal(|ui| {
                save = ui.button("Save").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if let Some(d) = add_spec {
            if !w.e.specialties.iter().any(|l| l.def_num == d) {
                w.e.specialties.push(DefLink { def_num: d, f_key: w.e.clinic.clinic_num, link_type: DefLinkType::ClinicSpecialty, ..Default::default() });
            }
            w.picking_specialty = false;
        }
        if remove_spec {
            match w.spec_sel.take() {
                Some(i) if i < w.e.specialties.len() => {
                    w.e.specialties.remove(i);
                }
                _ => self.clinics.notice = Some("Please select a specialty first.".into()),
            }
        }
        let s = &mut self.session;
        if hide_clicked && w.e.clinic.is_hidden {
            if let Err(e) = s.clinic_hide_check(w.e.clinic.clinic_num) {
                w.e.clinic.is_hidden = false;
                self.clinics.notice = Some(e.0);
            }
        }
        if cancel {
            self.clinics.edit = None;
            return;
        }
        if save {
            match s.clinic_edit_save(&w.e) {
                Ok(c) => {
                    let e = self.clinics.edit.take().unwrap().e;
                    if let Some(l) = self.clinics.list.as_mut() {
                        if let Err(err) = self.session.clinic_edit_done(&mut l.v, &e, c) {
                            self.clinics.notice = Some(err.0);
                        }
                    }
                }
                Err(e) => self.clinics.notice = Some(e.0),
            }
        }
    }

    fn clinics_features_show(&mut self, ctx: &egui::Context) {
        let Some(w) = self.clinics.features.as_mut() else { return };
        let (mut save, mut cancel, mut clinic_clicked) = (false, false, false);
        window("Show Features", "cl_features").show(ctx, |ui| {
            for (i, (label, _, _)) in SHOW_FEATURES.iter().take(17).enumerate() {
                ui.checkbox(&mut w.f.checks[i], *label);
            }
            if ui.checkbox(&mut w.f.clinics, "Clinics (multiple office locations)").clicked() {
                clinic_clicked = true;
            }
            ui.horizontal(|ui| {
                save = ui.button("Save").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if clinic_clicked {
            w.password = Some(String::new());
        }
        if let Some(pw) = w.password.as_mut() {
            let (mut ok, mut no) = (false, false);
            window("Password", "cl_pw").show(ctx, |ui| {
                ui.label("To prevent accidental changes, please enter password.  It can be found in our manual.");
                ui.add(TextEdit::singleline(pw).password(true));
                ui.horizontal(|ui| {
                    ok = ui.button("OK").clicked();
                    no = ui.button("Cancel").clicked();
                });
            });
            if no {
                w.password = None;
                w.f.clinics = w.f.clinics_in_db;
            } else if ok {
                let typed = w.password.take().unwrap();
                match self.session.show_features_password(&typed) {
                    Ok(()) => w.ask_econnector = true,
                    Err(e) => {
                        w.f.clinics = w.f.clinics_in_db;
                        self.clinics.notice = Some(e.0);
                    }
                }
            }
        }
        if w.ask_econnector {
            let (mut yes, mut no) = (false, false);
            window("Show Features", "cl_econ").show(ctx, |ui| {
                ui.label("If you are subscribed to eServices, you may need to restart the eConnector when you turn clinics on or off. Continue?");
                ui.horizontal(|ui| {
                    yes = ui.button("Yes").clicked();
                    no = ui.button("No").clicked();
                });
            });
            if yes || no {
                w.ask_econnector = false;
            }
            if no {
                w.f.clinics = w.f.clinics_in_db;
            }
        }
        if cancel {
            self.clinics.features = None;
            if let Err(e) = self.session.show_features_cancel() {
                self.clinics.notice = Some(e.0);
            }
        }
        if save {
            let f = self.clinics.features.take().unwrap().f;
            match self.session.show_features_save(&f) {
                Ok(Some(n)) => self.clinics.notice = Some(n),
                Ok(None) => {}
                Err(e) => self.clinics.notice = Some(e.0),
            }
        }
    }

    fn clinics_picker_show(&mut self, ctx: &egui::Context) {
        let Some((rows, for_)) = self.clinics.picker.clone() else { return };
        let mut g = Grid::new("Clinics", &[("Abbr", 120.0), ("Description", 200.0)]);
        for r in &rows {
            g.add(cells([r.1.clone(), r.2.clone()]));
        }
        let (mut picked, mut cancel) = (None, false);
        window("Clinics", "cl_picker").show(ctx, |ui| {
            let r = grid_box(ui, "cl_pick_grid", &g, vec2(340.0, 360.0), |_| false);
            picked = r.double_clicked;
            cancel = ui.button("Cancel").clicked();
        });
        if cancel {
            self.clinics.picker = None;
        }
        if let Some(i) = picked {
            self.clinics.picker = None;
            let n = rows[i].0;
            match for_ {
                PickFor::Current => self.clinic_choose(n),
                PickFor::MoveTo => {
                    if let Some(l) = self.clinics.list.as_mut() {
                        l.move_to = Some(n);
                    }
                }
            }
        }
    }
}

fn edit_win(s: &mut cd_core::Session, e: ClinicEdit) -> EditWin {
    let on = cd_core::clinics::enabled(&mut s.db).unwrap_or(false);
    let provs = s.providers_for_clinic(e.clinic.clinic_num, on).unwrap_or_default().into_iter().map(|p| (p.prov_num, p.abbr)).collect();
    let defs = |s: &mut cd_core::Session, cat: DefCat| -> Vec<(i64, String)> {
        s.db.select::<cd_model::Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,)).unwrap_or_default().into_iter().map(|d| (d.def_num, d.item_name)).collect()
    };
    let regions = defs(s, DefCat::Regions);
    let bill_types = defs(s, DefCat::BillingTypes);
    let specialty_names = s.clinic_specialty_names().unwrap_or_default();
    EditWin { e, provs, regions, bill_types, specialty_names, spec_sel: None, picking_specialty: false }
}
