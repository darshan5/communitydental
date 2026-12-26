//! Setup > Fee Schedule Groups (the groups list with its fee schedule and clinic filters, and the group window that
//! moves clinics in and out and sets the group's fees on Save).
use super::shell::Main;
use super::Outcome;
use cd_core::fee_groups::{GroupEdit, GroupsView, InitialFees};
use eframe::egui::{self, ComboBox, RichText, TextEdit};

/// A question or picker waiting in the group window.
#[derive(Clone, PartialEq)]
enum Ask {
    /// "Would you like to set the initial group fees to a specific clinic's fees?"
    Initial,
    /// The clinic picker after Yes.
    PickClinic(Option<i64>),
    /// "Fees are about to be updated.  Continue?" with the choice it would save with.
    Continue(InitialFees),
    /// An existing group's changed clinics.
    Changed,
    Delete,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) view: Option<GroupsView>,
    pub(super) edit: Option<GroupEdit>,
    ask: Option<Ask>,
    sel_avail: Vec<i64>,
    sel_group: Vec<i64>,
    notice: Option<String>,
}

fn yes_no(ctx: &egui::Context, id: &str, q: &str) -> Option<bool> {
    let mut a = None;
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(q);
        ui.horizontal(|ui| {
            if ui.button("Yes").clicked() {
                a = Some(true);
            }
            if ui.button("No").clicked() {
                a = Some(false);
            }
        });
    });
    a
}

impl Main {
    /// The Setup menu item, shown only with ShowFeeSchedGroups on.
    pub(super) fn fee_groups_menu(&mut self, ui: &mut egui::Ui) {
        if !cd_core::fee_groups::on(&mut self.session.db).unwrap_or(false) {
            return;
        }
        if ui.button("Fee Schedule Groups").clicked() {
            ui.close();
            match self.session.fee_groups_open() {
                Ok(v) => self.fee_groups.view = Some(v),
                Err(e) => self.info = Some(e.0),
            }
        }
    }

    pub(super) fn fee_groups_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.fee_groups;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("fg_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(m.replace("\r\n", "\n"));
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        let Some(v) = &mut st.view else { return Ok(()) };
        if let Some(e) = &mut st.edit {
            // Save's and Delete's questions.
            let mut finish: Option<Option<InitialFees>> = None;
            match st.ask.clone() {
                Some(Ask::Initial) => {
                    if let Some(yes) = yes_no(
                        ctx,
                        "fg_initial",
                        "Would you like to set the initial group fees to a specific clinic's fees?  Answering no will result in the default fees for the fee schedule being used.",
                    ) {
                        st.ask = Some(if yes { Ask::PickClinic(None) } else { Ask::Continue(InitialFees::Default) });
                    }
                }
                Some(Ask::PickClinic(sel)) => {
                    let mut ask = Some(Ask::PickClinic(sel));
                    egui::Modal::new(egui::Id::unique("fg_pick")).show(ctx, |ui| {
                        ui.label(RichText::new("Clinic Picker").strong());
                        egui::Grid::new("fg_pick_g").striped(true).num_columns(2).show(ui, |ui| {
                            ui.label(RichText::new("Abbr").strong());
                            ui.label(RichText::new("Description").strong());
                            ui.end_row();
                            for c in &e.in_group {
                                let on = sel == Some(c.clinic_num);
                                let r1 = ui.selectable_label(on, &c.abbr);
                                let r2 = ui.selectable_label(on, &c.description);
                                if r1.clicked() || r2.clicked() {
                                    ask = Some(Ask::PickClinic(Some(c.clinic_num)));
                                }
                                if r1.double_clicked() || r2.double_clicked() {
                                    ask = Some(Ask::Continue(InitialFees::FromClinic(c.clinic_num)));
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() {
                                ask = match sel {
                                    Some(n) => Some(Ask::Continue(InitialFees::FromClinic(n))),
                                    None => None,
                                };
                                if sel.is_none() {
                                    st.notice = Some("A default clinic was not selected.".into());
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                ask = None;
                                st.notice = Some("A default clinic was not selected.".into());
                            }
                        });
                    });
                    st.ask = ask;
                }
                Some(Ask::Continue(choice)) => {
                    if let Some(yes) = yes_no(ctx, "fg_continue", "Fees are about to be updated.  Continue?") {
                        st.ask = None;
                        if yes {
                            finish = Some(Some(choice));
                        }
                    }
                }
                Some(Ask::Changed) => {
                    if let Some(yes) = yes_no(
                        ctx,
                        "fg_changed",
                        "Clinics added to the group will have their fees updated to match the group.  Clinics removed from the group will not have their fees changed.  Continue?",
                    ) {
                        st.ask = None;
                        if yes {
                            finish = Some(None);
                        }
                    }
                }
                Some(Ask::Delete) => {
                    if let Some(yes) = yes_no(ctx, "fg_delete", "Are you sure you want to delete this Fee Schedule Group?") {
                        st.ask = None;
                        if yes {
                            if let Err(err) = s.fee_group_delete(e) {
                                st.notice = Some(err.0);
                            }
                        }
                        // Delete closes the window either way (Cancel: the list is not re-read, as in 24.3).
                        st.edit = None;
                        st.sel_avail.clear();
                        st.sel_group.clear();
                        return Ok(());
                    }
                }
                None => {}
            }
            if let Some(initial) = finish {
                match s.fee_group_save(e, initial) {
                    Ok(g) => {
                        if e.is_new {
                            v.groups.push(g);
                            let mut groups = std::mem::take(&mut v.groups);
                            groups.sort_by(|a, b| a.description.to_lowercase().cmp(&b.description.to_lowercase()));
                            v.groups = groups;
                        } else if let Some(x) = v.groups.iter_mut().find(|x| x.fee_sched_group_num == g.fee_sched_group_num) {
                            *x = g;
                        }
                        st.edit = None;
                        st.sel_avail.clear();
                        st.sel_group.clear();
                    }
                    Err(err) => st.notice = Some(err.0),
                }
                return Ok(());
            }
            if st.ask.is_some() {
                return Ok(());
            }
            let mut open = true;
            let (mut save, mut delete, mut right, mut left) = (false, false, false, false);
            let mut sched_changed: Option<i64> = None;
            let avail = e.available();
            egui::Window::new("Fee Schedule Group Edit").id(egui::Id::unique("fg_edit")).default_size([640.0, 460.0]).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("fg_edit_top").num_columns(2).show(ui, |ui| {
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut e.description).desired_width(300.0));
                    ui.end_row();
                    ui.label("Fee Schedule");
                    let name = e.fee_sched.and_then(|n| e.scheds.iter().find(|x| x.fee_sched_num == n)).map_or(String::new(), |x| x.description.clone());
                    ComboBox::from_id_salt("fg_sched").width(300.0).selected_text(name).show_ui(ui, |ui| {
                        for sc in &e.scheds {
                            let label = format!("{}{}", sc.description, if sc.is_hidden { " (Hidden)" } else { "" });
                            if ui.selectable_label(e.fee_sched == Some(sc.fee_sched_num), label).clicked() {
                                sched_changed = Some(sc.fee_sched_num);
                            }
                        }
                    });
                    ui.end_row();
                });
                ui.columns(3, |cols| {
                    cols[0].label(RichText::new("Available Clinics").strong());
                    egui::ScrollArea::vertical().id_salt("fg_avail").max_height(300.0).show(&mut cols[0], |ui| {
                        for c in &avail {
                            let on = st.sel_avail.contains(&c.clinic_num);
                            let [a, d] = GroupEdit::clinic_row(c);
                            if ui.selectable_label(on, format!("{a}  {d}")).clicked() {
                                if on {
                                    st.sel_avail.retain(|x| *x != c.clinic_num);
                                } else {
                                    st.sel_avail.push(c.clinic_num);
                                }
                            }
                        }
                    });
                    cols[1].add_space(80.0);
                    right = cols[1].button("Add >").clicked();
                    left = cols[1].button("< Remove").clicked();
                    cols[2].label(RichText::new("Clinics in Group").strong());
                    egui::ScrollArea::vertical().id_salt("fg_ingroup").max_height(300.0).show(&mut cols[2], |ui| {
                        for c in &e.in_group {
                            let on = st.sel_group.contains(&c.clinic_num);
                            let [a, d] = GroupEdit::clinic_row(c);
                            if ui.selectable_label(on, format!("{a}  {d}")).clicked() {
                                if on {
                                    st.sel_group.retain(|x| *x != c.clinic_num);
                                } else {
                                    st.sel_group.push(c.clinic_num);
                                }
                            }
                        }
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if !e.is_new {
                        delete = ui.button("Delete").clicked();
                    }
                    save = ui.button("Save").clicked();
                });
            });
            if let Some(n) = sched_changed {
                if let Err(err) = s.fee_group_edit_sched(e, n) {
                    st.notice = Some(err.0);
                }
            }
            if right || left {
                let (add, rem) = if right { (std::mem::take(&mut st.sel_avail), vec![]) } else { (vec![], std::mem::take(&mut st.sel_group)) };
                if let Err(err) = s.fee_group_edit_move(e, &add, &rem) {
                    st.notice = Some(err.0);
                }
            }
            if delete {
                st.ask = Some(Ask::Delete);
            }
            if save {
                if let Some(m) = e.validate() {
                    st.notice = Some(m);
                } else if e.needs_initial_fees() {
                    st.ask = Some(Ask::Initial);
                } else if e.clinics_changed() {
                    st.ask = Some(Ask::Changed);
                } else {
                    match s.fee_group_save(e, None) {
                        Ok(g) => {
                            if let Some(x) = v.groups.iter_mut().find(|x| x.fee_sched_group_num == g.fee_sched_group_num) {
                                *x = g;
                            }
                            st.edit = None;
                        }
                        Err(err) => st.notice = Some(err.0),
                    }
                }
            }
            if !open {
                st.edit = None;
                st.sel_avail.clear();
                st.sel_group.clear();
            }
            return Ok(());
        }
        // The list.
        let mut open = true;
        let (mut add, mut close) = (false, false);
        let mut edit: Option<usize> = None;
        let rows = v.rows();
        let clinics = s.fee_groups_clinics(v).unwrap_or_default();
        egui::Window::new("Fee Schedule Groups").id(egui::Id::unique("fg_list")).default_size([700.0, 480.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Fee Schedule");
                ui.add(TextEdit::singleline(&mut v.filter_text).desired_width(160.0));
                ui.label("Clinic");
                let cname = if v.filter_clinic == 0 { "All".to_string() } else { v.clinics[v.filter_clinic - 1].abbr.clone() };
                ComboBox::from_id_salt("fg_clinic").selected_text(cname).show_ui(ui, |ui| {
                    ui.selectable_value(&mut v.filter_clinic, 0, "All");
                    for (i, c) in v.clinics.iter().enumerate() {
                        ui.selectable_value(&mut v.filter_clinic, i + 1, &c.abbr);
                    }
                });
            });
            ui.columns(2, |cols| {
                egui::Grid::new("fg_groups").striped(true).num_columns(2).show(&mut cols[0], |ui| {
                    ui.label(RichText::new("Group Name").strong());
                    ui.label(RichText::new("Fee Schedule").strong());
                    ui.end_row();
                    for (i, r) in rows.iter().enumerate() {
                        let on = v.selected == Some(i);
                        let a = ui.selectable_label(on, &r[0]);
                        let b = ui.selectable_label(on, &r[1]);
                        if a.clicked() || b.clicked() {
                            v.selected = Some(i);
                        }
                        if a.double_clicked() || b.double_clicked() {
                            edit = Some(i);
                        }
                        ui.end_row();
                    }
                });
                egui::Grid::new("fg_clinics").striped(true).num_columns(2).show(&mut cols[1], |ui| {
                    ui.label(RichText::new("Abbr").strong());
                    ui.label(RichText::new("Description").strong());
                    ui.end_row();
                    for r in &clinics {
                        ui.label(&r[0]);
                        ui.label(&r[1]);
                        ui.end_row();
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                close = ui.button("Close").clicked();
            });
        });
        if add {
            match s.fee_group_edit_open(None) {
                Ok(e) => st.edit = Some(e),
                Err(err) => st.notice = Some(err.0),
            }
        }
        if let Some(i) = edit {
            let g = v.groups[i].clone();
            match s.fee_group_edit_open(Some(g)) {
                Ok(e) => st.edit = Some(e),
                Err(err) => st.notice = Some(err.0),
            }
        }
        if !open || close {
            if let Err(err) = s.fee_groups_close() {
                st.notice = Some(err.0);
            }
            st.view = None;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "fee_groups_test.rs"]
mod fee_groups_test;
