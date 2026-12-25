//! Prescriptions: the Rx list from the Chart's Rx button (filters, Blank, the drug alerts) and the Rx window (new or
//! from the progress notes: date, drug, controlled, sig, disp, refills, provider, procedure when required, pharmacy,
//! send status, notes, patient instructions, Save, Delete, Print and Print Patient Instructions through the Rx sheets).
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
    /// View opened the prescription's sheet: the Rx window closes when the fill window closes with OK.
    viewing: bool,
}

impl Main {
    pub(super) fn open_rx_select(&mut self, pat_num: i64) -> Outcome<()> {
        let sel = self.session.rx_select_open().map_err(|e| e.0)?;
        self.rx = Some(Box::new(RxState { pat_num, select: Some(sel), selected: None, alerts: vec![], alert_def: None, edit: None, proc_index: 0, pharmacies: None, ask_delete: false, notice: None, viewing: false }));
        Ok(())
    }

    pub(super) fn open_rx_edit(&mut self, rx_num: i64) -> Outcome<()> {
        let e = self.session.rx_open(rx_num).map_err(|e| e.0)?;
        let pi = e.procs.iter().position(|p| p.0 == e.rx.proc_num).unwrap_or(0);
        self.rx = Some(Box::new(RxState { pat_num: e.rx.pat_num, select: None, selected: None, alerts: vec![], alert_def: None, edit: Some(e), proc_index: pi, pharmacies: None, ask_delete: false, notice: None, viewing: false }));
        Ok(())
    }

    pub(super) fn show_rx(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // FormSheetFillEdit_FormClosing: the sheet opened by View closed; with OK the Rx window closes too.
        if self.rx.as_ref().is_some_and(|r| r.viewing) && self.sheets_fill.fill.is_none() {
            if let Some(r) = self.rx.as_mut() {
                r.viewing = false;
            }
            if std::mem::take(&mut self.sheets_fill.closed_ok) {
                self.rx = None;
                self.chart = None;
                return Ok(());
            }
        }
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
            let mut print: Option<bool> = None;
            let mut view = false;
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
                    if e.has_sheet {
                        // Not disabled without RxEdit in 24.3 (only the edit controls are).
                        view = ui.add(Button::new("View")).clicked();
                    } else if ui.add_enabled(enabled, Button::new("Print")).clicked() {
                        print = Some(false);
                    }
                    if ui.add_enabled(enabled, Button::new("Print Patient Instructions")).clicked() {
                        print = Some(true);
                    }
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
            if let Some(instructions) = print {
                // FormRxEdit.butPrint_Click / butPrintPatInstructions_Click. 24.3 goes on as printed even when the
                // printer reports a problem (PrintRx ignores the print's result), so a printer error is shown and
                // the log entry and close still follow.
                match s.rx_print_prepare(e, st.proc_index, instructions) {
                    Ok(f) => {
                        let sit = cd_core::sheets_print::print_situation(f.sheet.sheet_type, e.rx.is_controlled);
                        let title = cd_core::Session::sheet_print_text(&f.sheet);
                        if let Err(m) = super::sheets_fill::print_sheets(s, std::slice::from_ref(&f), sit, &title, f.sheet.pat_num) {
                            st.notice = Some(m);
                        }
                        if !instructions {
                            if let Err(err) = s.rx_printed_log(&e.rx).and_then(|_| s.rx_created_automation(e)) {
                                st.notice = Some(err.0);
                            }
                            done = true;
                        }
                    }
                    Err(err) => st.notice = Some(err.0),
                }
            }
            if view {
                // butView_Click: SaveRx, then the saved sheet in the fill window (the Rx window stays open).
                match s.rx_save(e, st.proc_index) {
                    Ok(()) => {
                        let num = e.sheet_num;
                        st.viewing = true;
                        if let Err(m) = self.sheets_fill_view(num) {
                            if let Some(r) = self.rx.as_mut() {
                                r.viewing = false;
                                r.notice = Some(m);
                            }
                        }
                        return Ok(());
                    }
                    Err(err) => st.notice = Some(err.0),
                }
            }
            if save {
                match s.rx_save(e, st.proc_index).and_then(|_| s.rx_created_automation(e)) {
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
                // A printer problem reported on the way out stays on screen after the window closes.
                let left = st.notice.take();
                self.rx = None;
                self.chart = None;
                if left.is_some() {
                    self.info = left;
                }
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

#[derive(Clone, Copy, PartialEq)]
enum SetupAsk {
    Combine,
    Mismatch,
    RxNorm,
    DeleteDef,
}

/// Setup > Prescriptions.
pub(super) struct RxSetupState {
    pub(super) v: cd_core::rx::RxSetup,
    pub(super) selected: Vec<i64>,
    pub(super) edit: Option<cd_core::rx::RxDefEdit>,
    /// The alert being edited.
    alert: Option<cd_model::RxAlert>,
    /// Picking an alert: kind and the choices.
    picking: Option<(u8, Vec<(i64, String)>)>,
    /// Combine: picking the one to keep, then the questions.
    combine_pick: Option<Option<i64>>,
    ask: Option<SetupAsk>,
    notice: Option<String>,
    /// The RxNorm list for the template being edited.
    norm: Option<super::rx_manage::RxNormPick>,
}

impl Main {
    pub(super) fn open_rx_setup(&mut self) -> Outcome<()> {
        let v = self.session.rx_setup_open().map_err(|e| e.0)?;
        self.rx_setup = Some(Box::new(RxSetupState { v, selected: vec![], edit: None, alert: None, picking: None, combine_pick: None, ask: None, notice: None, norm: None }));
        Ok(())
    }

    pub(super) fn show_rx_setup(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.rx_setup else { return Ok(()) };
        let s = &mut self.session;
        if let Some(p) = st.norm.as_mut() {
            if let Some(done) = p.show(ctx, s) {
                st.norm = None;
                if let (super::rx_manage::RxNormDone::Picked(n), Some(e)) = (done, st.edit.as_mut()) {
                    if let Err(err) = s.rx_def_set_norm(e, &n) {
                        st.notice = Some(err.0);
                    }
                }
            }
            return Ok(());
        }
        let mut norm_open = false;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("rxs_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let keep = st.combine_pick.flatten();
            let text = match a {
                SetupAsk::Combine => "Combine all these prescriptions into a single prescription? This will remove all other prescriptions leaving you with one selection. The next window will let you select which prescription to keep when combining.".to_string(),
                SetupAsk::Mismatch => keep.and_then(|k| s.rx_combine_warning(&st.v, &st.selected, k)).unwrap_or_default(),
                SetupAsk::RxNorm => "Warning: RxNorm was not picked.  RxNorm uniquely identifies drugs in the United States and helps you keep your medications organized.  RxNorm is used to send information to and from eRx if you are using or plan to use eRx.\r\nClick OK to continue without an RxNorm, or click Cancel to stay in this window.".to_string(),
                SetupAsk::DeleteDef => "Delete this prescription template?".to_string(),
            };
            let (yes, no) = if a == SetupAsk::Mismatch { ("Yes", "No") } else { ("OK", "Cancel") };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("rxs_ask")).show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.label(text.replace("\r\n", "\n"));
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(ok) = answer else { return Ok(()) };
            st.ask = None;
            let combine = |s: &mut cd_core::Session, st: &mut RxSetupState, keep: i64| {
                let sel = st.selected.clone();
                match s.rx_combine(&mut st.v, &sel, keep) {
                    Ok(()) => {
                        st.selected.clear();
                        st.notice = Some("Merge complete.".into());
                    }
                    Err(e) => st.notice = Some(e.0),
                }
                st.combine_pick = None;
            };
            match (a, ok) {
                (SetupAsk::Combine, true) => st.combine_pick = Some(None),
                (SetupAsk::Mismatch, true) => combine(s, st, keep.unwrap_or(0)),
                (SetupAsk::Mismatch, false) => st.combine_pick = None,
                (SetupAsk::RxNorm, true) => {
                    if let Some(e) = &mut st.edit {
                        match s.rx_def_save(e) {
                            Ok(()) => st.edit = None,
                            Err(err) => st.notice = Some(err.0),
                        }
                    }
                    let _ = s.rx_setup_refresh(&mut st.v);
                }
                (SetupAsk::DeleteDef, true) => {
                    if let Some(e) = st.edit.take() {
                        if let Err(err) = s.rx_def_delete(e.def.rx_def_num) {
                            st.notice = Some(err.0);
                        }
                    }
                    let _ = s.rx_setup_refresh(&mut st.v);
                }
                _ => {}
            }
            return Ok(());
        }
        // Combine: which one to keep.
        if let Some(pick) = st.combine_pick {
            if st.ask.is_none() && pick.is_none() || pick.is_some() {
                let mut chosen: Option<Option<i64>> = None;
                egui::Modal::new(egui::Id::unique("rxs_combine")).show(ctx, |ui| {
                    ui.label(RichText::new("Combine Prescriptions").strong());
                    ui.label("Pick the prescription to keep.");
                    for d in st.v.defs.iter().filter(|d| st.selected.contains(&d.rx_def_num)) {
                        if ui.selectable_label(pick == Some(d.rx_def_num), format!("{}  {}  {}", d.drug, d.sig, d.disp)).clicked() {
                            st.combine_pick = Some(Some(d.rx_def_num));
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(st.combine_pick.flatten().is_some(), Button::new("OK")).clicked() {
                            chosen = Some(st.combine_pick.flatten());
                        }
                        if ui.button("Cancel").clicked() {
                            chosen = Some(None);
                        }
                    });
                });
                match chosen {
                    Some(Some(k)) => {
                        if s.rx_combine_warning(&st.v, &st.selected, k).is_some() {
                            st.ask = Some(SetupAsk::Mismatch);
                        } else {
                            let sel = st.selected.clone();
                            match s.rx_combine(&mut st.v, &sel, k) {
                                Ok(()) => {
                                    st.selected.clear();
                                    st.notice = Some("Merge complete.".into());
                                }
                                Err(e) => st.notice = Some(e.0),
                            }
                            st.combine_pick = None;
                        }
                    }
                    Some(None) => st.combine_pick = None,
                    None => {}
                }
                return Ok(());
            }
        }
        if let Some(e) = &mut st.edit {
            // Picking an alert.
            if let Some((kind, list)) = &st.picking {
                let mut chosen: Option<Option<i64>> = None;
                egui::Modal::new(egui::Id::unique("rxs_pick")).show(ctx, |ui| {
                    ui.label(RichText::new(["Problems", "Allergies", "Medications"][*kind as usize]).strong());
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for (n, name) in list {
                            if ui.selectable_label(false, name).double_clicked() {
                                chosen = Some(Some(*n));
                            }
                        }
                    });
                    if ui.button("Cancel").clicked() {
                        chosen = Some(None);
                    }
                });
                if let Some(c) = chosen {
                    let kind = *kind;
                    st.picking = None;
                    if let Some(n) = c {
                        if let Err(err) = s.rx_alert_add(e, kind, n) {
                            st.notice = Some(err.0);
                        }
                    }
                }
                return Ok(());
            }
            if let Some(a) = &mut st.alert {
                let mut act: Option<Option<bool>> = None;
                egui::Modal::new(egui::Id::unique("rxs_alert")).show(ctx, |ui| {
                    ui.label(RichText::new("Rx Alert").strong());
                    ui.label(format!("Prescription: {}", e.def.drug));
                    ui.label("Notification Message");
                    ui.add(TextEdit::multiline(&mut a.notification_msg).desired_width(320.0).desired_rows(3));
                    ui.checkbox(&mut a.is_high_significance, "Is High Significance");
                    ui.horizontal(|ui| {
                        if ui.button("Delete").clicked() {
                            act = Some(Some(true));
                        }
                        if ui.button("Save").clicked() {
                            act = Some(Some(false));
                        }
                        if ui.button("Cancel").clicked() {
                            act = Some(None);
                        }
                    });
                });
                match act {
                    Some(Some(del)) => {
                        let al = a.clone();
                        st.alert = None;
                        if let Err(err) = s.rx_alert_save(e, &al, del) {
                            st.notice = Some(err.0);
                        }
                    }
                    Some(None) => st.alert = None,
                    None => {}
                }
                return Ok(());
            }
            let mut open = true;
            let (mut save, mut cancel, mut delete) = (false, false, false);
            let mut pick: Option<u8> = None;
            let mut alert_dbl: Option<usize> = None;
            egui::Window::new("Rx Template").id(egui::Id::unique("rxs_edit")).default_size([520.0, 560.0]).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("rxs_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Drug");
                    ui.add(TextEdit::singleline(&mut e.def.drug).desired_width(300.0));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.def.is_controlled, "Is Controlled Substance");
                    ui.end_row();
                    ui.label("");
                    ui.add_enabled(e.has_proc, egui::Checkbox::new(&mut e.def.is_proc_required, "Is Proc Required"));
                    ui.end_row();
                    ui.label("Sig");
                    super::spell::note(ui, &mut e.def.sig, |t| t.desired_width(300.0).desired_rows(2));
                    ui.end_row();
                    ui.label("Disp");
                    ui.add(TextEdit::singleline(&mut e.def.disp).desired_width(120.0));
                    ui.end_row();
                    ui.label("Refills");
                    ui.add(TextEdit::singleline(&mut e.def.refills).desired_width(60.0));
                    ui.end_row();
                    ui.label("Patient Instructions");
                    super::spell::note(ui, &mut e.def.patient_instruction, |t| t.desired_width(300.0).desired_rows(2));
                    ui.end_row();
                    ui.label("Notes");
                    super::spell::note(ui, &mut e.def.notes, |t| t.desired_width(300.0).desired_rows(2));
                    ui.end_row();
                    ui.label("RxNorm");
                    ui.horizontal(|ui| {
                        ui.label(&e.rx_norm);
                        if ui.button("Select").clicked() {
                            norm_open = true;
                        }
                    });
                    ui.end_row();
                });
                ui.label(RichText::new("Alerts").strong());
                for (i, (_, name)) in e.alerts.iter().enumerate() {
                    if ui.selectable_label(false, name).double_clicked() {
                        alert_dbl = Some(i);
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button("Add Problem").clicked() {
                        pick = Some(0);
                    }
                    if ui.button("Add Allergy").clicked() {
                        pick = Some(1);
                    }
                    if ui.button("Add Medication").clicked() {
                        pick = Some(2);
                    }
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
            if let Some(k) = pick {
                match s.rx_alert_choices() {
                    Ok((d, a, m)) => st.picking = Some((k, [d, a, m].into_iter().nth(k as usize).unwrap())),
                    Err(err) => st.notice = Some(err.0),
                }
            }
            if let Some(i) = alert_dbl {
                st.alert = e.alerts.get(i).map(|x| x.0.clone());
            }
            if norm_open {
                // butRxNormSelect_Click: the list in selection mode, searching the drug's name first.
                let drug = e.def.drug.clone();
                st.norm = Some(super::rx_manage::RxNormPick::new(s, &drug));
                return Ok(());
            }
            if delete {
                st.ask = Some(SetupAsk::DeleteDef);
            }
            if save {
                if e.def.rx_cui == 0 {
                    st.ask = Some(SetupAsk::RxNorm);
                } else {
                    let r = s.rx_def_save(e);
                    match r {
                        Ok(()) => {
                            st.edit = None;
                            let _ = s.rx_setup_refresh(&mut st.v);
                        }
                        Err(err) => st.notice = Some(err.0),
                    }
                    return Ok(());
                }
            }
            if !open || cancel {
                if e.is_new {
                    let _ = s.rx_def_delete(e.def.rx_def_num);
                }
                st.edit = None;
                let _ = s.rx_setup_refresh(&mut st.v);
            }
            return Ok(());
        }
        let mut open = true;
        let (mut add, mut add2, mut combine, mut close) = (false, false, false, false);
        let mut has_proc = st.v.has_proc;
        let mut dbl: Option<i64> = None;
        let rows = st.v.rows();
        egui::Window::new("Prescriptions").id(egui::Id::unique("rx_setup")).default_size([1000.0, 560.0]).open(&mut open).show(ctx, |ui| {
            let changed = ui.checkbox(&mut has_proc, "Procedure code required on some prescriptions").changed();
            if changed {
                if let Err(e) = s.rx_setup_set_has_proc(&mut st.v, has_proc) {
                    st.notice = Some(e.0);
                }
            }
            let mut g = Grid::new("", &[("Drug", 140.0), ("Controlled", 70.0), ("Sig", 320.0), ("Disp", 70.0), ("Refills", 70.0), ("Notes", 300.0)]);
            for (_, c) in &rows {
                g.add(cells(c.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height() - 40.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let sel = st.selected.clone();
            let r = widgets::grid_with(&mut child, "rxs_rows", &g, |i| rows.get(i).is_some_and(|x| sel.contains(&x.0)));
            let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
            if let Some(i) = r.double_clicked {
                dbl = rows.get(i).map(|x| x.0);
            } else if let Some(i) = r.clicked {
                if let Some(n) = rows.get(i).map(|x| x.0) {
                    if ctrl {
                        if let Some(k) = st.selected.iter().position(|x| *x == n) {
                            st.selected.remove(k);
                        } else {
                            st.selected.push(n);
                        }
                    } else {
                        st.selected = vec![n];
                    }
                }
            }
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                add2 = ui.button("Add Copy").on_hover_text("A new template copied from the one selected").clicked();
                combine = ui.button("Combine").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if let Some(n) = dbl {
            match s.rx_def_open(Some(n), None) {
                Ok(e) => st.edit = Some(e),
                Err(err) => st.notice = Some(err.0),
            }
        }
        if add {
            match s.rx_def_open(None, None) {
                Ok(e) => st.edit = Some(e),
                Err(err) => st.notice = Some(err.0),
            }
        }
        if add2 {
            if st.selected.len() != 1 {
                st.notice = Some("Must select one and only one item.".into());
            } else {
                match s.rx_def_open(None, Some(st.selected[0])) {
                    Ok(e) => st.edit = Some(e),
                    Err(err) => st.notice = Some(err.0),
                }
            }
        }
        if combine {
            if !s.has_permission(cd_model::EnumPermType::RxMerge).unwrap_or(false) {
                st.notice = Some("Not authorized for\r\nRxMerge".into());
            } else if st.selected.len() < 2 {
                st.notice = Some("Please select multiple items first while holding down the control key.".into());
            } else {
                st.ask = Some(SetupAsk::Combine);
            }
        }
        if !open || close {
            self.rx_setup = None;
        }
        Ok(())
    }
}
