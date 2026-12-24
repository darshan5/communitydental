//! Prescriptions: the Rx list from the Chart's Rx button (filters, Blank, the drug alerts) and the Rx window (new or
//! from the progress notes: date, drug, controlled, sig, disp, refills, provider, procedure when required, pharmacy,
//! send status, notes, patient instructions, Save, Delete). Printing needs sheets and is greyed out.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::rx::{RxEdit, RxSelect, SEND_STATUSES};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

pub(super) struct RxState {
    pub(super) pat_num: i64,
    pub(super) select: Option<RxSelect>,
    selected: Option<i64>,
    /// Drug alerts still to confirm, and the prescription they are for.
    alerts: Vec<String>,
    alert_def: Option<i64>,
    pub(super) edit: Option<RxEdit>,
    proc_index: usize,
    pharmacies: Option<Vec<cd_model::Pharmacy>>,
    ask_delete: bool,
    notice: Option<String>,
}

impl Main {
    pub(super) fn open_rx_select(&mut self, pat_num: i64) -> Outcome<()> {
        let sel = self.session.rx_select_open().map_err(|e| e.0)?;
        self.rx = Some(Box::new(RxState { pat_num, select: Some(sel), selected: None, alerts: vec![], alert_def: None, edit: None, proc_index: 0, pharmacies: None, ask_delete: false, notice: None }));
        Ok(())
    }

    pub(super) fn open_rx_edit(&mut self, rx_num: i64) -> Outcome<()> {
        let e = self.session.rx_open(rx_num).map_err(|e| e.0)?;
        let pi = e.procs.iter().position(|p| p.0 == e.rx.proc_num).unwrap_or(0);
        self.rx = Some(Box::new(RxState { pat_num: e.rx.pat_num, select: None, selected: None, alerts: vec![], alert_def: None, edit: Some(e), proc_index: pi, pharmacies: None, ask_delete: false, notice: None }));
        Ok(())
    }

    pub(super) fn show_rx(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.rx else { return Ok(()) };
        let s = &mut self.session;
        let mut done = false;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("rx_notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        // The drug alerts, one at a time.
        if let Some(text) = st.alerts.first().cloned() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("rx_alert")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(RichText::new("Alert").strong());
                ui.label(text.replace("\r\n", "\n"));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                Some(true) => {
                    st.alerts.remove(0);
                    if st.alerts.is_empty() {
                        match s.rx_new(st.pat_num, st.alert_def.take()) {
                            Ok(e) => st.edit = Some(e),
                            Err(e) => st.notice = Some(e.0),
                        }
                    }
                }
                Some(false) => {
                    st.alerts.clear();
                    st.alert_def = None;
                }
                None => {}
            }
            return Ok(());
        }
        if st.ask_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("rx_del")).show(ctx, |ui| {
                ui.label("Delete Prescription?");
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
                st.ask_delete = false;
                if a {
                    if let Some(e) = &st.edit {
                        match s.rx_delete(e) {
                            Ok(()) => done = true,
                            Err(e) => st.notice = Some(e.0),
                        }
                    }
                }
            }
            if done {
                self.rx = None;
                self.chart = None;
            }
            return Ok(());
        }
        // The pharmacy pick window.
        if let (Some(list), Some(e)) = (&st.pharmacies, &mut st.edit) {
            let mut chosen: Option<Option<(i64, String)>> = None;
            egui::Modal::new(egui::Id::unique("rx_pharm")).show(ctx, |ui| {
                ui.label(RichText::new("Pharmacies").strong());
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    if list.is_empty() {
                        ui.weak("No pharmacies are set up.");
                    }
                    for p in list {
                        if ui.selectable_label(e.rx.pharmacy_num == p.pharmacy_num, format!("{}  {} {}", p.store_name, p.city, p.phone)).double_clicked() {
                            chosen = Some(Some((p.pharmacy_num, p.store_name.clone())));
                        }
                    }
                });
                if ui.button("Cancel").clicked() {
                    chosen = Some(None);
                }
            });
            if let Some(c) = chosen {
                if let Some((n, name)) = c {
                    e.rx.pharmacy_num = n;
                    e.pharmacy = name;
                }
                st.pharmacies = None;
            }
            return Ok(());
        }
        if let Some(e) = &mut st.edit {
            let mut open = true;
            let (mut save, mut cancel, mut delete, mut pick) = (false, false, false, false);
            let enabled = e.can_edit;
            egui::Window::new("Rx").id(egui::Id::unique("rx_edit")).default_size([560.0, 600.0]).open(&mut open).show(ctx, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    egui::Grid::new("rx_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label("Date");
                        ui.add(TextEdit::singleline(&mut e.date).desired_width(100.0));
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut e.rx.is_controlled, "Is Controlled Substance");
                        ui.end_row();
                        if e.has_proc {
                            ui.label("");
                            ui.checkbox(&mut e.rx.is_proc_required, "Is Proc Required");
                            ui.end_row();
                            ui.label("Procedure");
                            ComboBox::from_id_salt("rx_proc").width(300.0).selected_text(e.procs.get(st.proc_index).map(|p| p.1.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                                for (i, p) in e.procs.iter().enumerate() {
                                    ui.selectable_value(&mut st.proc_index, i, &p.1);
                                }
                            });
                            ui.end_row();
                            ui.label("Days of Supply");
                            ui.add(TextEdit::singleline(&mut e.days_of_supply).desired_width(60.0));
                            ui.end_row();
                        }
                        ui.label("Drug");
                        ui.add(TextEdit::singleline(&mut e.rx.drug).desired_width(300.0));
                        ui.end_row();
                        ui.label("Sig");
                        super::spell::note(ui, &mut e.rx.sig, |t| t.desired_width(300.0).desired_rows(2));
                        ui.end_row();
                        ui.label("Disp");
                        ui.add(TextEdit::singleline(&mut e.rx.disp).desired_width(120.0));
                        ui.end_row();
                        ui.label("Refills");
                        ui.add(TextEdit::singleline(&mut e.rx.refills).desired_width(60.0));
                        ui.end_row();
                        ui.label("Patient Instructions");
                        super::spell::note(ui, &mut e.rx.patient_instruction, |t| t.desired_width(300.0).desired_rows(2));
                        ui.end_row();
                        ui.label("Provider");
                        let name = e.provs.iter().find(|p| p.0 == e.prov_num).map(|p| p.1.clone()).unwrap_or_default();
                        ComboBox::from_id_salt("rx_prov").selected_text(name).show_ui(ui, |ui| {
                            for (n, a) in &e.provs {
                                ui.selectable_value(&mut e.prov_num, *n, a);
                            }
                        });
                        ui.end_row();
                        ui.label("Pharmacy");
                        ui.horizontal(|ui| {
                            ui.label(if e.pharmacy.is_empty() { "(none)" } else { e.pharmacy.as_str() });
                            pick = ui.button("Pick").clicked();
                        });
                        ui.end_row();
                        if !e.rx.erx_pharmacy_info.is_empty() {
                            ui.label("Pharmacy Info");
                            ui.label(&e.rx.erx_pharmacy_info);
                            ui.end_row();
                        }
                        ui.label("Send Status");
                        ComboBox::from_id_salt("rx_status").selected_text(SEND_STATUSES.get(e.rx.send_status.0 as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                            for (i, n) in SEND_STATUSES.iter().enumerate() {
                                ui.selectable_value(&mut e.rx.send_status.0, i as i64, *n);
                            }
                        });
                        ui.end_row();
                        ui.label("Notes");
                        super::spell::note(ui, &mut e.rx.notes, |t| t.desired_width(300.0).desired_rows(3));
                        ui.end_row();
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    delete = ui.add_enabled(enabled, Button::new("Delete")).clicked();
                    let why = "Printing prescriptions needs sheets, which are not built yet in this program.";
                    if e.has_sheet {
                        ui.add_enabled(false, Button::new("View")).on_disabled_hover_text(why);
                    } else {
                        ui.add_enabled(false, Button::new("Print")).on_disabled_hover_text(why);
                    }
                    ui.add_enabled(false, Button::new("Print Patient Instructions")).on_disabled_hover_text(why);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save = ui.add_enabled(enabled, Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                    });
                });
            });
            if pick {
                match s.rx_pharmacies() {
                    Ok(l) => st.pharmacies = Some(l),
                    Err(err) => st.notice = Some(err.0),
                }
            }
            if delete {
                if e.is_new {
                    st.edit = None;
                    if st.select.is_none() {
                        self.rx = None;
                    }
                    return Ok(());
                }
                st.ask_delete = true;
            }
            if save {
                match s.rx_save(e, st.proc_index) {
                    Ok(()) => done = true,
                    Err(err) => st.notice = Some(err.0),
                }
            }
            if !open || cancel {
                st.edit = None;
                if st.select.is_none() {
                    self.rx = None;
                }
                return Ok(());
            }
            if done {
                self.rx = None;
                self.chart = None;
            }
            return Ok(());
        }
        // The Rx list.
        let Some(sel) = &mut st.select else {
            self.rx = None;
            return Ok(());
        };
        let rows = sel.rows();
        let mut open = true;
        let (mut ok, mut blank, mut cancel, mut refresh) = (false, false, false, false);
        let mut dbl = false;
        egui::Window::new("Select Prescription").id(egui::Id::unique("rx_select")).default_size([900.0, 520.0]).open(&mut open).show(ctx, |ui| {
            ui.label("Please select a Prescription from the list or click Blank to start with a blank prescription.");
            ui.horizontal(|ui| {
                ui.label("Drug");
                ui.add(TextEdit::singleline(&mut sel.drug).desired_width(140.0));
                ui.label("Disp");
                ui.add(TextEdit::singleline(&mut sel.disp).desired_width(100.0));
                ui.checkbox(&mut sel.controlled_only, "Controlled Only");
                refresh = ui.button("Refresh").clicked();
            });
            let mut g = Grid::new("", &[("Drug", 140.0), ("Controlled", 70.0), ("Sig", 250.0), ("Disp", 70.0), ("Refills", 70.0), ("Notes", 300.0)]);
            for (_, c) in &rows {
                g.add(cells(c.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height() - 40.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let cur = st.selected;
            let r = widgets::grid_with(&mut child, "rx_rows", &g, |i| rows.get(i).map(|x| x.0) == cur);
            if let Some(i) = r.clicked {
                st.selected = rows.get(i).map(|x| x.0);
            }
            if let Some(i) = r.double_clicked {
                st.selected = rows.get(i).map(|x| x.0);
                dbl = true;
            }
            ui.horizontal(|ui| {
                blank = ui.button("Blank").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    ok = ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if refresh {
            if let Ok(fresh) = s.rx_select_open() {
                sel.defs = fresh.defs;
            }
        }
        if blank {
            match s.rx_new(st.pat_num, None) {
                Ok(e) => st.edit = Some(e),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if (ok || dbl) && st.selected.is_none() {
            if ok {
                st.notice = Some("Please select Rx first or click Blank".into());
            }
        } else if ok || dbl {
            let def = st.selected.unwrap();
            match s.rx_alerts(st.pat_num, def) {
                Ok(a) if a.is_empty() => match s.rx_new(st.pat_num, Some(def)) {
                    Ok(e) => st.edit = Some(e),
                    Err(e) => st.notice = Some(e.0),
                },
                Ok(a) => {
                    st.alerts = a;
                    st.alert_def = Some(def);
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        if !open || cancel {
            self.rx = None;
        }
        Ok(())
    }
}
