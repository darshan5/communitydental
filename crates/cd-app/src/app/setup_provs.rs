//! Lists > Employees (the list with its filters, Add, double-click to edit, Delete, the Employee window),
//! Setup > Practice and Lists > Providers (in providers.rs).
#[path = "setup_provs/providers.rs"]
mod providers;
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_provs::{EmployeeEdit, EmployeeList, PracticeEdit, PLACES_OF_SERVICE};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {
    pub(super) employees: Option<EmployeeList>,
    pub(super) employee: Option<EmployeeEdit>,
    pub(super) practice: Option<PracticeEdit>,
    ask_delete_all: bool,
    notice: Option<String>,
    pub(super) providers: providers::ProvState,
}

impl Main {
    pub(super) fn setup_provs_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            if ui.button("Providers").clicked() {
                ui.close();
                self.open_providers();
            }
            if ui.button("Employees").clicked() {
                ui.close();
                match self.session.employees_open() {
                    Ok(v) => self.setup_provs.employees = Some(v),
                    Err(e) => self.info = Some(e.0),
                }
            }
        } else if ui.button("Practice").clicked() {
            ui.close();
            match self.session.practice_open() {
                Ok(v) => self.setup_provs.practice = Some(v),
                Err(e) => self.info = Some(e.0),
            }
        }
    }

    pub(super) fn setup_provs_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        self.providers_show(ctx)?;
        let st = &mut self.setup_provs;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("sp_notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if st.ask_delete_all {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("sp_delall")).show(ctx, |ui| {
                ui.label("Schedules may be lost.  Continue?");
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                st.ask_delete_all = false;
                if a {
                    if let Some(v) = &mut st.employees {
                        if let Err(e) = s.employees_delete_shown(v) {
                            st.notice = Some(e.0);
                        }
                    }
                }
            }
            return Ok(());
        }
        // The Employee window.
        if let (Some(e), Some(v)) = (&mut st.employee, &mut st.employees) {
            let mut open = true;
            let (mut save, mut cancel, mut delete) = (false, false, false);
            egui::Window::new("Employee").id(egui::Id::unique("sp_emp")).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sp_emp_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    let em = &mut e.emp;
                    for (label, f) in [("Last Name", &mut em.l_name), ("First Name", &mut em.f_name), ("MI", &mut em.middle_i), ("Payroll ID", &mut em.payroll_id)] {
                        ui.label(label);
                        ui.add(TextEdit::singleline(f).desired_width(200.0));
                        ui.end_row();
                    }
                    ui.label("Phone Ext");
                    ui.add(TextEdit::singleline(&mut e.phone_ext).desired_width(80.0));
                    ui.end_row();
                    for (label, f) in [("Wireless Phone", &mut em.wireless_phone), ("Email Work", &mut em.email_work), ("Email Personal", &mut em.email_personal)] {
                        ui.label(label);
                        ui.add(TextEdit::singleline(f).desired_width(240.0));
                        ui.end_row();
                    }
                    ui.label("Reports To");
                    let name = e.reports_to_choices.iter().find(|c| c.0 == em.reports_to).map(|c| c.1.clone()).unwrap_or_else(|| "None".into());
                    ComboBox::from_id_salt("sp_reports").selected_text(name).show_ui(ui, |ui| {
                        ui.selectable_value(&mut em.reports_to, 0, "None");
                        for (n, t) in &e.reports_to_choices {
                            ui.selectable_value(&mut em.reports_to, *n, t);
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut em.is_hidden, "Hidden");
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut em.is_furloughed, "Furloughed");
                    ui.end_row();
                });
                ui.separator();
                ui.horizontal(|ui| {
                    delete = ui.button("Delete").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                    });
                });
            });
            if save {
                match s.employee_save(v, e) {
                    Ok(()) => st.employee = None,
                    Err(err) => st.notice = Some(err.0),
                }
            } else if delete {
                match s.employee_edit_delete(v, e) {
                    Ok(()) => st.employee = None,
                    Err(err) => st.notice = Some(err.0),
                }
            } else if !open || cancel {
                st.employee = None;
            }
            return Ok(());
        }
        // The Employees list.
        if let Some(v) = &mut st.employees {
            let mut open = true;
            let (mut add, mut delete, mut close) = (false, false, false);
            let mut dbl: Option<i64> = None;
            let rows = v.rows();
            egui::Window::new("Employees").id(egui::Id::unique("sp_emps")).default_size([960.0, 560.0]).open(&mut open).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Search");
                    ui.add(TextEdit::singleline(&mut v.search).desired_width(160.0));
                    ui.checkbox(&mut v.show_hidden, "Show Hidden");
                    ui.checkbox(&mut v.show_furloughed, "Furloughed");
                    ui.checkbox(&mut v.show_non_furloughed, "Non-Furloughed");
                });
                let mut g = Grid::new("", &[("FName", 70.0), ("LName", 70.0), ("MI", 30.0), ("Hid", 30.0), ("Reports To", 70.0), ("Wireless", 120.0), ("Email Work", 220.0), ("Email Personal", 220.0), ("Furlo", 35.0)]);
                for (_, c) in &rows {
                    g.add(cells(c.clone()));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height() - 40.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "sp_emps_grid", &g, None);
                dbl = r.double_clicked.and_then(|i| rows.get(i).map(|x| x.0));
                ui.horizontal(|ui| {
                    add = ui.button("Add").clicked();
                    delete = ui.button("Delete All Shown").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                    });
                });
            });
            if add || dbl.is_some() {
                match s.employee_edit_open(v, dbl) {
                    Ok(e) => st.employee = Some(e),
                    Err(err) => st.notice = Some(err.0),
                }
            }
            if delete {
                st.ask_delete_all = true;
            }
            if !open || close {
                let r = s.employees_close(v);
                st.employees = None;
                if let Err(e) = r {
                    st.notice = Some(e.0);
                }
            }
            return Ok(());
        }
        // Practice.
        if let Some(p) = &mut st.practice {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Practice Info").id(egui::Id::unique("sp_practice")).default_size([760.0, 640.0]).open(&mut open).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(ui.available_height() - 40.0).show(ui, |ui| {
                    egui::Grid::new("sp_pr").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
                        ui.label("Practice Title");
                        ui.add(TextEdit::singleline(&mut p.title).desired_width(320.0));
                        ui.end_row();
                        for (label, f) in [("Address", &mut p.address), ("Address 2", &mut p.address2), ("City", &mut p.city), ("ST", &mut p.st), ("Zip", &mut p.zip), ("Phone", &mut p.phone), ("Fax", &mut p.fax)] {
                            ui.label(label);
                            ui.add(TextEdit::singleline(f).desired_width(240.0));
                            ui.end_row();
                        }
                        ui.label("");
                        ui.checkbox(&mut p.medical_only, "Medical only (no tooth chart)");
                        ui.end_row();
                        ui.label(RichText::new("Billing Address").strong());
                        ui.checkbox(&mut p.use_billing_on_claims, "Use billing address on claims");
                        ui.end_row();
                        for (label, f) in [("Address", &mut p.bill_address), ("Address 2", &mut p.bill_address2), ("City", &mut p.bill_city), ("ST", &mut p.bill_st), ("Zip", &mut p.bill_zip), ("Phone", &mut p.bill_phone)] {
                            ui.label(label);
                            ui.add(TextEdit::singleline(f).desired_width(240.0));
                            ui.end_row();
                        }
                        ui.label(RichText::new("Pay To Address").strong());
                        ui.label("");
                        ui.end_row();
                        for (label, f) in [("Address", &mut p.pay_address), ("Address 2", &mut p.pay_address2), ("City", &mut p.pay_city), ("ST", &mut p.pay_st), ("Zip", &mut p.pay_zip), ("Phone", &mut p.pay_phone)] {
                            ui.label(label);
                            ui.add(TextEdit::singleline(f).desired_width(240.0));
                            ui.end_row();
                        }
                        ui.label("Bank Deposit Number");
                        ui.add(TextEdit::singleline(&mut p.bank_number).desired_width(240.0));
                        ui.end_row();
                        ui.label("Default Provider");
                        let name = p.default_prov.and_then(|n| p.provs.iter().find(|x| x.0 == n)).map(|x| x.1.clone()).unwrap_or_default();
                        ComboBox::from_id_salt("sp_defprov").width(260.0).selected_text(name).show_ui(ui, |ui| {
                            for (n, t) in &p.provs {
                                ui.selectable_value(&mut p.default_prov, Some(*n), t);
                            }
                        });
                        ui.end_row();
                        ui.label("Default Billing Type");
                        let bt = p.bill_type.and_then(|i| p.bill_types.get(i)).map(|d| d.item_name.clone()).unwrap_or_default();
                        ComboBox::from_id_salt("sp_billtype").width(260.0).selected_text(bt).show_ui(ui, |ui| {
                            for (i, d) in p.bill_types.iter().enumerate() {
                                ui.selectable_value(&mut p.bill_type, Some(i), &d.item_name);
                            }
                        });
                        ui.end_row();
                        if p.show_place_service {
                            ui.label("Default Place of Service");
                            ComboBox::from_id_salt("sp_pos").width(260.0).selected_text(PLACES_OF_SERVICE.get(p.place_service).copied().unwrap_or("")).show_ui(ui, |ui| {
                                for (i, n) in PLACES_OF_SERVICE.iter().enumerate() {
                                    ui.selectable_value(&mut p.place_service, i, *n);
                                }
                            });
                            ui.end_row();
                        }
                        ui.label("Insurance Billing Provider");
                        ui.vertical(|ui| {
                            ui.radio_value(&mut p.ins_billing, 0, "Default practice provider");
                            ui.radio_value(&mut p.ins_billing, -1, "Treating provider");
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut p.ins_billing, 1, "Specific provider:");
                                let name = p.ins_billing_prov.and_then(|n| p.provs.iter().find(|x| x.0 == n)).map(|x| x.1.clone()).unwrap_or_default();
                                ComboBox::from_id_salt("sp_insprov").width(220.0).selected_text(name).show_ui(ui, |ui| {
                                    for (n, t) in &p.provs {
                                        ui.selectable_value(&mut p.ins_billing_prov, Some(*n), t);
                                    }
                                });
                            });
                        });
                        ui.end_row();
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                    });
                });
            });
            if save {
                match s.practice_save(p) {
                    Ok(()) => {
                        let _ = s.practice_close();
                        st.practice = None;
                    }
                    Err(err) => st.notice = Some(err.0),
                }
            } else if !open || cancel {
                let _ = s.practice_close();
                st.practice = None;
            }
        }
        Ok(())
    }
}
