//! The Recall list's Reactivations tab (ShowFeatureReactivations): the filters, the grid with Do Not Contact rows in
//! orange and family members in red, Set Status, Comm, Go to Family / Account, Sched Patient, and Edit Reactivation on a
//! double-click. Labels, postcards, the printed list and Sched Family for reactivations, and e-mailing, are greyed.
use super::shell::Module;
use super::widgets;
use cd_core::grid::{cells, Grid};
use cd_core::reactivations::{ReactEdit, ReactSaved, ReactView, REACT_SORTS};
use cd_core::recall_list::CommlogDraft;
use cd_core::Session;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

pub(super) struct ReactTab {
    pub(super) v: ReactView,
    pub(super) selected: Vec<usize>,
    pub(super) edit: Option<ReactEdit>,
    ask_delete: bool,
}

/// What the tab asks the recall list window to do.
pub(super) enum ReactOut {
    None,
    /// The commlog window for this draft (the reactivation grid is read again after it).
    Commlog(CommlogDraft),
    GoTo(i64, Module),
    /// Sched Patient: a new appointment for the patient, to the pinboard.
    Sched(i64),
    Notice(String),
}

impl ReactTab {
    /// The tab chosen: its boxes, then FillReactivationGrid.
    pub(super) fn open(s: &mut Session) -> Result<(Self, Option<String>), String> {
        let mut v = s.react_open().map_err(|e| e.0)?;
        let msg = s.react_fill(&mut v).err().map(|e| e.0);
        Ok((ReactTab { v, selected: vec![], edit: None, ask_delete: false }, msg))
    }

    pub(super) fn fill(&mut self, s: &mut Session) -> Option<String> {
        let keep: Vec<i64> = self.selected.iter().filter_map(|i| self.v.rows.get(*i)).map(|r| r.pat_num).collect();
        let r = s.react_fill(&mut self.v).err().map(|e| e.0);
        self.selected = self.v.rows.iter().enumerate().filter(|(_, r)| keep.contains(&r.pat_num)).map(|(i, _)| i).collect();
        r
    }

    fn pats(&self) -> Vec<i64> {
        self.selected.iter().filter_map(|i| self.v.rows.get(*i)).map(|r| r.pat_num).collect()
    }

    fn one(&self) -> Result<i64, String> {
        if self.selected.is_empty() {
            return Err(if self.v.rows.is_empty() { "There are no Patients in the table.  Must have at least one." } else { "Please select a patient first." }.into());
        }
        if self.selected.len() > 1 {
            return Err("Please select only one patient first.".into());
        }
        Ok(self.v.rows[self.selected[0]].pat_num)
    }
}

/// The tab's content inside the recall list window.
pub(super) fn show_tab(ui: &mut egui::Ui, s: &mut Session, t: &mut ReactTab) -> ReactOut {
    let mut out = ReactOut::None;
    let mut refresh = false;
    let f = &mut t.v.filter;
    ui.horizontal_wrapped(|ui| {
        ui.label("Last Seen");
        ui.add(TextEdit::singleline(&mut f.date_from).desired_width(85.0));
        ui.label("to");
        ui.add(TextEdit::singleline(&mut f.date_to).desired_width(85.0));
        ui.label("Provider");
        let pname = if f.prov_num == 0 { "All".to_string() } else { t.v.providers.iter().find(|p| p.0 == f.prov_num).map(|p| p.1.clone()).unwrap_or_default() };
        ComboBox::from_id_salt("rr_prov").width(160.0).selected_text(pname).show_ui(ui, |ui| {
            ui.selectable_value(&mut f.prov_num, 0, "All");
            for (n, d) in &t.v.providers {
                ui.selectable_value(&mut f.prov_num, *n, d);
            }
        });
        if let Some(list) = &t.v.clinics {
            ui.label("Clinic");
            let name = match f.clinic {
                None => "All".to_string(),
                Some(c) => list.iter().find(|x| x.0 == c).map(|x| x.1.clone()).unwrap_or_default(),
            };
            ComboBox::from_id_salt("rr_clinic").width(120.0).selected_text(name).show_ui(ui, |ui| {
                ui.selectable_value(&mut f.clinic, None, "All");
                for (n, d) in list {
                    ui.selectable_value(&mut f.clinic, Some(*n), d);
                }
            });
        }
        if t.v.show_sites {
            ui.label("Site");
            let name = if f.site_num == 0 { "All".to_string() } else { t.v.sites.iter().find(|x| x.0 == f.site_num).map(|x| x.1.clone()).unwrap_or_default() };
            ComboBox::from_id_salt("rr_site").width(120.0).selected_text(name).show_ui(ui, |ui| {
                ui.selectable_value(&mut f.site_num, 0, "All");
                for (n, d) in &t.v.sites {
                    ui.selectable_value(&mut f.site_num, *n, d);
                }
            });
        }
        ui.label("Billing Type");
        let bname = if f.billing_type == 0 { "All".to_string() } else { t.v.billing_types.iter().find(|x| x.0 == f.billing_type).map(|x| x.1.clone()).unwrap_or_default() };
        ComboBox::from_id_salt("rr_billing").width(120.0).selected_text(bname).show_ui(ui, |ui| {
            ui.selectable_value(&mut f.billing_type, 0, "All");
            for (n, d) in &t.v.billing_types {
                ui.selectable_value(&mut f.billing_type, *n, d);
            }
        });
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Sort");
        ComboBox::from_id_salt("rr_sort").width(110.0).selected_text(REACT_SORTS[f.sort.min(3)]).show_ui(ui, |ui| {
            for (i, n) in REACT_SORTS.iter().enumerate() {
                ui.selectable_value(&mut f.sort, i, *n);
            }
        });
        ui.label("Show Reactivate");
        let sname = if f.show == 0 { "All".to_string() } else { t.v.show_items.iter().find(|x| x.0 == f.show).map(|x| x.1.clone()).unwrap_or_default() };
        ComboBox::from_id_salt("rr_show").width(60.0).selected_text(sname).show_ui(ui, |ui| {
            ui.selectable_value(&mut f.show, 0, "All");
            for (n, d) in &t.v.show_items {
                ui.selectable_value(&mut f.show, *n, d);
            }
        });
        ui.checkbox(&mut f.group_families, "Group Families");
        ui.checkbox(&mut f.show_do_not_contact, "Show Do Not Contact");
        ui.checkbox(&mut f.exclude_inactive, "Exclude Inactive");
        if ui.button("Refresh List").clicked() {
            refresh = true;
        }
    });
    let heads: Vec<(&str, f32)> = t.v.headings.iter().map(|(h, w)| (h.as_str(), *w)).collect();
    let mut g = Grid::new("", &heads);
    let red = t.v.family_red(&t.selected);
    for (i, r) in t.v.rows.iter().enumerate() {
        let row = g.add(cells(r.cells.clone()));
        if r.do_not_contact {
            // Color.Orange.
            row.back_color = Some(0xFFA500);
        }
        if red[i] {
            row.text_color = Some(cd_core::grid::colors::RED);
        }
    }
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 200.0, 420.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let sel = t.selected.clone();
        let r = widgets::grid_with(&mut child, "rr_rows", &g, |i| sel.contains(&i));
        let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
        if let Some(i) = r.double_clicked {
            let row = t.v.rows[i].clone();
            t.selected = vec![i];
            match s.react_edit_open(row.pat_num, row.reactivation_num) {
                Ok(e) => t.edit = Some(e),
                Err(e) => out = ReactOut::Notice(e.0),
            }
        } else if let Some(i) = r.clicked {
            if ctrl {
                if let Some(k) = t.selected.iter().position(|x| *x == i) {
                    t.selected.remove(k);
                } else {
                    t.selected.push(i);
                }
            } else {
                t.selected = vec![i];
            }
        }
        ui.vertical(|ui| {
            ui.set_width(190.0);
            let off = |ui: &mut egui::Ui, label: &str, why: &str| {
                ui.add_enabled(false, Button::new(label).min_size(vec2(180.0, 24.0))).on_disabled_hover_text(why);
            };
            ui.label(RichText::new("Set Status").strong());
            let name = if t.v.set_status == 0 { "None".to_string() } else { t.v.statuses[t.v.set_status - 1].item_name.clone() };
            ComboBox::from_id_salt("rr_set_status").width(180.0).selected_text(name).show_ui(ui, |ui| {
                ui.selectable_value(&mut t.v.set_status, 0, "None");
                for (i, d) in t.v.statuses.iter().enumerate() {
                    ui.selectable_value(&mut t.v.set_status, i + 1, &d.item_name);
                }
            });
            if ui.add(Button::new("Set").min_size(vec2(180.0, 24.0))).clicked() {
                let rows = t.selected.clone();
                out = match s.react_set_status(&t.v, &rows) {
                    Ok(d) => ReactOut::Commlog(d),
                    Err(e) => ReactOut::Notice(e.0),
                };
            }
            if ui.add(Button::new("Comm").min_size(vec2(180.0, 24.0))).clicked() {
                out = match s.react_commlog(&t.v, &t.pats(), false, 0) {
                    Ok(d) => ReactOut::Commlog(d),
                    Err(e) => ReactOut::Notice(e.0),
                };
            }
            ui.add_space(6.0);
            for (label, m) in [("Go to Family", Module::Family), ("Go to Account", Module::Account)] {
                if ui.add(Button::new(label).min_size(vec2(180.0, 24.0))).clicked() {
                    out = match t.one() {
                        Ok(p) => ReactOut::GoTo(p, m),
                        Err(e) => ReactOut::Notice(e),
                    };
                }
            }
            ui.add_space(6.0);
            if ui.add(Button::new("Sched Patient").min_size(vec2(180.0, 24.0))).clicked() {
                out = match s.require(cd_model::EnumPermType::AppointmentCreate).map_err(|e| e.0).and_then(|_| t.one()) {
                    Ok(p) => ReactOut::Sched(p),
                    Err(e) => ReactOut::Notice(e),
                };
            }
            let nb = "Not built yet in this program for reactivations.";
            off(ui, "Sched Family", nb);
            ui.add_space(6.0);
            off(ui, "Print List", nb);
            off(ui, "Label Preview", nb);
            off(ui, "Single Labels", nb);
            off(ui, "Postcard Preview", nb);
            off(ui, "E-Mail", "Sending needs a live e-mail connection, which is not built in this program.");
        });
    });
    ui.label(format!("Patient Count: {}", t.v.rows.len()));
    if refresh {
        t.selected.clear();
        if let Some(m) = t.fill(s) {
            out = ReactOut::Notice(m);
        }
    }
    out
}

/// Edit Reactivation, over the list. Returns the commlog to show when the status changed.
pub(super) fn show_edit(ctx: &egui::Context, s: &mut Session, t: &mut ReactTab) -> ReactOut {
    let Some(e) = &mut t.edit else { return ReactOut::None };
    if t.ask_delete {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("rr_del")).show(ctx, |ui| {
            ui.label("Delete this Reactivation?");
            ui.horizontal(|ui| {
                if ui.button("Yes").clicked() {
                    answer = Some(true);
                }
                if ui.button("No").clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                t.ask_delete = false;
                let r = s.react_edit_delete(e);
                t.edit = None;
                if let Err(err) = r {
                    return ReactOut::Notice(err.0);
                }
                return t.fill(s).map_or(ReactOut::None, ReactOut::Notice);
            }
            Some(false) => t.ask_delete = false,
            None => {}
        }
        return ReactOut::None;
    }
    let (mut save, mut delete, mut cancel) = (false, false, false);
    egui::Modal::new(egui::Id::unique("rr_edit")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.label(RichText::new("Edit Reactivation").strong());
        egui::Grid::new("rr_edit_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Patient Name");
            ui.add_enabled(false, TextEdit::singleline(&mut e.pat_name.clone()).desired_width(260.0));
            ui.end_row();
            ui.label("Date Last Contacted");
            ui.add_enabled(false, TextEdit::singleline(&mut e.date_last_contacted.clone()).desired_width(260.0));
            ui.end_row();
            ui.label("Status");
            let name = if e.status == 0 { "None".to_string() } else { e.statuses[e.status - 1].item_name.clone() };
            ComboBox::from_id_salt("rr_edit_status").width(260.0).selected_text(name).show_ui(ui, |ui| {
                ui.selectable_value(&mut e.status, 0, "None");
                for (i, d) in e.statuses.iter().enumerate() {
                    ui.selectable_value(&mut e.status, i + 1, &d.item_name);
                }
            });
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut e.do_not_contact, "Do Not Contact");
            ui.end_row();
        });
        ui.label("Administrative Note");
        super::spell::note(ui, &mut e.note, |x| x.desired_rows(4).desired_width(400.0));
        ui.horizontal(|ui| {
            delete = ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    if delete {
        t.ask_delete = true;
        return ReactOut::None;
    }
    if cancel {
        t.edit = None;
        return ReactOut::None;
    }
    if save {
        let mut e = t.edit.take().unwrap();
        return match s.react_edit_save(&mut e) {
            Ok(ReactSaved::StatusChanged) => {
                let pats = t.pats();
                match s.react_commlog(&t.v, &pats, true, e.reactivation.reactivation_status) {
                    Ok(d) => ReactOut::Commlog(d),
                    Err(err) => ReactOut::Notice(err.0),
                }
            }
            Ok(_) => t.fill(s).map_or(ReactOut::None, ReactOut::Notice),
            Err(err) => ReactOut::Notice(err.0),
        };
    }
    ReactOut::None
}

#[cfg(test)]
#[path = "recall_more_test.rs"]
mod recall_more_test;
