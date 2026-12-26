//! Lists > Procedure Codes (the codes by category with up to three fee schedules' fees, typed into the grid) and
//! Setup > Fee Schedules (the list with types, hidden, Up/Down, Set Order, Sort, and the fee schedule window).
use super::shell::Main;
use super::Outcome;
use cd_core::setup_fees::{FeeColumn, FeeSchedEdit, FeeSchedList, ProcCodesView, FEE_SCHED_TYPES};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

/// A question waiting in the fee schedule window.
#[derive(Clone)]
enum Ask {
    HidePlans(String),
    /// checkIsGlobal_Click's Yes/No question; the box's new value is kept until the answer.
    Global(bool),
}

#[derive(Default)]
pub(super) struct State {
    pub(super) scheds: Option<FeeSchedList>,
    pub(super) sched_sel: Option<usize>,
    pub(super) moving: Option<i64>,
    pub(super) sched_edit: Option<FeeSchedEdit>,
    ask: Option<Ask>,
    pub(super) codes: Option<ProcCodesView>,
    /// The fee cell being typed: (code, column 0-2, text).
    pub(super) editing: Option<(i64, usize, String)>,
    pub(super) notice: Option<String>,
}

const NOT_BUILT: &str = "Not built yet in this program.";

impl Main {
    pub(super) fn setup_fees_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            if ui.button("Procedure Codes").clicked() {
                ui.close();
                match self.session.proc_codes_open() {
                    Ok(v) => self.setup_fees.codes = Some(v),
                    Err(e) => self.info = Some(e.0),
                }
            }
        } else if ui.button("Fee Schedules").clicked() {
            ui.close();
            match self.session.fee_scheds_open() {
                Ok(v) => self.setup_fees.scheds = Some(v),
                Err(e) => self.info = Some(e.0),
            }
        }
    }

    pub(super) fn setup_fees_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.setup_fees;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("sf_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(m.replace("\r\n", "\n"));
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        // The fee schedule window, over the list.
        if let Some(e) = &mut st.sched_edit {
            if let Some(Ask::HidePlans(q)) = st.ask.clone() {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("sf_ask")).show(ctx, |ui| {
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
                if let Some(ok) = answer {
                    st.ask = None;
                    if !ok {
                        e.hidden = false;
                    } else if let Ok(Some(m)) = s.fee_sched_hide_refusal(e) {
                        e.hidden = false;
                        st.notice = Some(m);
                    }
                }
                return Ok(());
            }
            if let Some(Ask::Global(checked)) = st.ask.clone() {
                let q = if checked {
                    "Checking this option will use the global HQ fees and hide any clinic or provider specific fees.  Are you sure?".to_string()
                } else {
                    "Unchecking this option will allow:\r\nFees to be different for other clinics or other providers for this same fee schedule. Are you sure?".to_string()
                };
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("sf_ask_global")).show(ctx, |ui| {
                    ui.label(&q);
                    ui.horizontal(|ui| {
                        if ui.button("Yes").clicked() {
                            answer = Some(true);
                        }
                        if ui.button("No").clicked() {
                            answer = Some(false);
                        }
                    });
                });
                if let Some(yes) = answer {
                    st.ask = None;
                    if !yes {
                        e.global = !checked;
                    }
                }
                return Ok(());
            }
            let mut open = true;
            let (mut save, mut cancel, mut hide_clicked) = (false, false, false);
            egui::Window::new("Fee Schedule").id(egui::Id::unique("sf_edit")).resizable(false).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("sf_edit_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut e.description).desired_width(280.0));
                    ui.end_row();
                    ui.label("Type");
                    ui.add_enabled_ui(e.is_new, |ui| {
                        ui.vertical(|ui| {
                            for (i, t) in FEE_SCHED_TYPES.iter().enumerate() {
                                ui.radio_value(&mut e.type_index, i, *t);
                            }
                        });
                    });
                    ui.end_row();
                    ui.label("");
                    hide_clicked = ui.checkbox(&mut e.hidden, "Hidden").changed();
                    ui.end_row();
                    ui.label("");
                    // Enabled at headquarters only (Clinics.ClinicNum==0), as 24.3; each click asks first.
                    let hq = cd_core::clinics::current() == 0;
                    if ui.add_enabled(hq, egui::Checkbox::new(&mut e.global, "Use Global Fees")).changed() {
                        st.ask = Some(Ask::Global(e.global));
                    }
                    ui.end_row();
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                    });
                });
            });
            if hide_clicked && e.hidden {
                match s.fee_sched_hide_check(e) {
                    Ok(Some(q)) => st.ask = Some(Ask::HidePlans(q)),
                    Ok(None) => {
                        if e.sched.fee_sched_num != 0 {
                            if let Ok(Some(m)) = s.fee_sched_hide_refusal(e) {
                                e.hidden = false;
                                st.notice = Some(m);
                            }
                        }
                    }
                    Err(err) => st.notice = Some(err.0),
                }
            }
            if save {
                if let Some(v) = &mut st.scheds {
                    match s.fee_sched_save(v, e) {
                        Ok(()) => {
                            let n = e.sched.fee_sched_num;
                            st.sched_sel = v.rows().iter().position(|r| r.0 == n);
                            st.sched_edit = None;
                        }
                        Err(err) => st.notice = Some(err.0),
                    }
                }
            } else if !open || cancel {
                st.sched_edit = None;
            }
            return Ok(());
        }
        if let Some(v) = &mut st.scheds {
            let rows = v.rows();
            let mut open = true;
            let (mut add, mut up, mut down, mut set_order, mut sort, mut close) = (false, false, false, false, false, false);
            let mut clicked: Option<usize> = None;
            let mut dbl: Option<usize> = None;
            egui::Window::new("Fee Schedules").id(egui::Id::unique("sf_list")).default_size([620.0, 520.0]).open(&mut open).show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        egui::Grid::new("sf_rows").striped(true).num_columns(3).spacing([12.0, 3.0]).show(ui, |ui| {
                            ui.label(RichText::new("Description").strong());
                            ui.label(RichText::new("Type").strong());
                            ui.label(RichText::new("Hidden").strong());
                            ui.end_row();
                            for (i, (_, c)) in rows.iter().enumerate() {
                                let r = ui.selectable_label(st.sched_sel == Some(i), &c[0]);
                                if r.clicked() {
                                    clicked = Some(i);
                                }
                                if r.double_clicked() {
                                    dbl = Some(i);
                                }
                                ui.label(&c[1]);
                                ui.label(&c[2]);
                                ui.end_row();
                            }
                        });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.label("Types");
                        for (i, t) in FEE_SCHED_TYPES.iter().enumerate() {
                            ui.checkbox(&mut v.types[i], *t);
                        }
                        ui.checkbox(&mut v.show_hidden, "Show Hidden");
                        ui.add_space(8.0);
                        add = ui.button("Add").clicked();
                        up = ui.button("Up").clicked();
                        down = ui.button("Down").clicked();
                        let label = if st.moving.is_some() { RichText::new("Set Order").color(Color32::RED) } else { RichText::new("Set Order") };
                        set_order = ui.button(label).on_hover_text("Click a fee schedule, then this, then the row to move it to").clicked();
                        sort = ui.add_enabled(v.can_sort(), Button::new("Sort")).on_disabled_hover_text("Show every type to sort").clicked();
                        ui.add_enabled(false, Button::new("Ins Plan Fees")).on_disabled_hover_text(NOT_BUILT);
                        if v.can_clean_up {
                            ui.add_enabled(false, Button::new("Clean Up")).on_disabled_hover_text(NOT_BUILT);
                            ui.add_enabled(false, Button::new("Hide Unused")).on_disabled_hover_text("Hiding unused fee schedules makes a database backup first, which is not built yet in this program.");
                        }
                        ui.add_space(8.0);
                        close = ui.button("Close").clicked();
                    });
                });
            });
            let r: Result<(), cd_core::Error> = (|| {
                if let Some(i) = clicked {
                    if let Some(m) = st.moving.take() {
                        s.fee_sched_reposition(v, m, i)?;
                    }
                    st.sched_sel = Some(i);
                }
                if let Some(i) = dbl {
                    st.sched_edit = Some(s.fee_sched_edit_open(v, rows.get(i).map(|r| r.0)));
                }
                if add {
                    st.sched_edit = Some(s.fee_sched_edit_open(v, None));
                }
                if up || down {
                    st.sched_sel = Some(s.fee_sched_move(v, st.sched_sel, if up { -1 } else { 1 })?);
                }
                if set_order {
                    match st.sched_sel {
                        None => return Err(cd_core::Error("Please select a fee schedule first.".into())),
                        Some(i) => st.moving = rows.get(i).map(|r| r.0),
                    }
                }
                if sort {
                    s.fee_scheds_sort(v)?;
                }
                Ok(())
            })();
            if let Err(e) = r {
                st.notice = Some(e.0);
            }
            if !open || close {
                if let Err(e) = s.fee_scheds_close(v) {
                    st.notice = Some(e.0);
                }
                st.scheds = None;
                if let Some(c) = &mut st.codes {
                    // The procedure code list's schedules may have changed.
                    if let Ok(fresh) = s.proc_codes_open() {
                        c.scheds = fresh.scheds;
                    }
                }
            }
            return Ok(());
        }
        let Some(v) = &mut st.codes else { return Ok(()) };
        let rows = v.rows();
        let mut open = true;
        let mut close = false;
        let mut cols_changed: Option<(usize, FeeColumn)> = None;
        let mut groups_toggled: Option<(usize, bool)> = None;
        let mut group_picked: Option<(usize, i64)> = None;
        let mut hidden_changed = false;
        let mut commit: Option<(i64, usize, String)> = None;
        let mut start: Option<(i64, usize, String)> = None;
        let mut fee_scheds = false;
        let mut dbl_code = false;
        egui::Window::new("Procedure Codes").id(egui::Id::unique("sf_codes")).default_size([1100.0, 720.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(200.0);
                    ui.label(RichText::new("Search").strong());
                    for (label, f) in [("By Descript", &mut v.descript), ("By Abbreviation", &mut v.abbr), ("By Code", &mut v.code)] {
                        ui.label(label);
                        ui.add(TextEdit::singleline(f).desired_width(180.0));
                    }
                    ui.label(RichText::new("Categories").strong());
                    egui::ScrollArea::vertical().id_salt("sf_cats").max_height(260.0).show(ui, |ui| {
                        for d in &v.cats {
                            let on = v.cats_chosen.contains(&d.def_num);
                            if ui.selectable_label(on, &d.item_name).clicked() {
                                if on {
                                    v.cats_chosen.retain(|x| *x != d.def_num);
                                } else {
                                    v.cats_chosen.push(d.def_num);
                                }
                            }
                        }
                    });
                    if ui.button("All").clicked() {
                        v.cats_chosen = v.cats.iter().map(|d| d.def_num).collect();
                    }
                    if v.can_show_hidden {
                        hidden_changed = ui.checkbox(&mut v.show_hidden, "Show Hidden").changed();
                    }
                    ui.label("Sort Order");
                    ComboBox::from_id_salt("sf_sort").selected_text(["Category", "ProcCode"][v.sort.min(1)]).show_ui(ui, |ui| {
                        ui.selectable_value(&mut v.sort, 0, "Category");
                        ui.selectable_value(&mut v.sort, 1, "ProcCode");
                    });
                    ui.add_space(8.0);
                    for i in 0..3 {
                        ui.label(RichText::new(format!("Fee {}", i + 1)).strong());
                        let name = |n: i64| v.scheds.iter().find(|x| x.fee_sched_num == n).map_or("None".to_string(), |x| x.description.clone());
                        ComboBox::from_id_salt(("sf_sched", i)).width(180.0).selected_text(name(v.cols[i].fee_sched)).show_ui(ui, |ui| {
                            if i > 0 && ui.selectable_label(v.cols[i].fee_sched == 0, "None").clicked() {
                                cols_changed = Some((i, FeeColumn { fee_sched: 0, prov: v.cols[i].prov, clinic: v.cols[i].clinic, ..v.cols[i].clone() }));
                            }
                            for sc in &v.scheds {
                                let label = if sc.fee_sched_type.0 == 0 { sc.description.clone() } else { format!("{} ({})", sc.description, sc.fee_sched_type.name()) };
                                if ui.selectable_label(v.cols[i].fee_sched == sc.fee_sched_num, label).clicked() {
                                    cols_changed = Some((i, FeeColumn { fee_sched: sc.fee_sched_num, prov: v.cols[i].prov, clinic: v.cols[i].clinic, ..v.cols[i].clone() }));
                                }
                            }
                        });
                        if v.groups_on {
                            let mut g = v.cols[i].groups;
                            if ui.checkbox(&mut g, "Groups").changed() {
                                groups_toggled = Some((i, g));
                            }
                        }
                        if v.clinics_on && v.groups_on && v.cols[i].groups {
                            // Fee Schedule Group in place of the clinic box.
                            let global = v.scheds.iter().find(|x| x.fee_sched_num == v.cols[i].fee_sched).is_none_or(|x| x.is_global);
                            let gname = v.cols[i].group.as_ref().map_or(String::new(), |g| g.description.clone());
                            ui.add_enabled_ui(!global, |ui| {
                                ComboBox::from_id_salt(("sf_group", i)).width(180.0).selected_text(format!("Fee Schedule Group: {gname}")).show_ui(ui, |ui| {
                                    for g in &v.group_choices[i] {
                                        let on = v.cols[i].group.as_ref().is_some_and(|x| x.fee_sched_group_num == g.fee_sched_group_num);
                                        if ui.selectable_label(on, &g.description).clicked() {
                                            group_picked = Some((i, g.fee_sched_group_num));
                                        }
                                    }
                                });
                            });
                        } else if v.clinics_on {
                            // The column's clinic: off for a global schedule (or none).
                            let global = v.scheds.iter().find(|x| x.fee_sched_num == v.cols[i].fee_sched).is_none_or(|x| x.is_global);
                            let cname = v.clinic_choices.iter().find(|c| c.0 == v.cols[i].clinic).map_or(String::new(), |c| c.1.clone());
                            ui.add_enabled_ui(!global, |ui| {
                                ComboBox::from_id_salt(("sf_clinic", i)).width(180.0).selected_text(format!("Clinic: {cname}")).show_ui(ui, |ui| {
                                    for (n, a) in &v.clinic_choices {
                                        if ui.selectable_label(v.cols[i].clinic == *n, a).clicked() {
                                            cols_changed = Some((i, FeeColumn { fee_sched: v.cols[i].fee_sched, prov: v.cols[i].prov, clinic: *n, ..v.cols[i].clone() }));
                                        }
                                    }
                                });
                            });
                        }
                        let pname = v.provs.iter().find(|p| p.prov_num == v.cols[i].prov).map_or("None".to_string(), |p| p.abbr.clone());
                        ComboBox::from_id_salt(("sf_prov", i)).width(180.0).selected_text(format!("Provider: {pname}")).show_ui(ui, |ui| {
                            if ui.selectable_label(v.cols[i].prov == 0, "None").clicked() {
                                cols_changed = Some((i, FeeColumn { fee_sched: v.cols[i].fee_sched, prov: 0, clinic: v.cols[i].clinic, ..v.cols[i].clone() }));
                            }
                            for p in &v.provs {
                                if ui.selectable_label(v.cols[i].prov == p.prov_num, &p.abbr).clicked() {
                                    cols_changed = Some((i, FeeColumn { fee_sched: v.cols[i].fee_sched, prov: p.prov_num, clinic: v.cols[i].clinic, ..v.cols[i].clone() }));
                                }
                            }
                        });
                    }
                    ui.add_space(8.0);
                    fee_scheds = ui.button("Fee Schedules").clicked();
                    ui.add_enabled(false, Button::new("Fee Tools")).on_disabled_hover_text(NOT_BUILT);
                    ui.add_enabled(false, Button::new("New")).on_disabled_hover_text(NOT_BUILT);
                    ui.add_enabled(false, Button::new("Export")).on_disabled_hover_text(NOT_BUILT);
                    ui.add_enabled(false, Button::new("Import")).on_disabled_hover_text(NOT_BUILT);
                    close = ui.button("Close").clicked();
                });
                ui.separator();
                egui::ScrollArea::both().id_salt("sf_grid").show(ui, |ui| {
                    egui::Grid::new("sf_codes_g").striped(true).num_columns(7).spacing([10.0, 2.0]).show(ui, |ui| {
                        for h in ["Category", "Description", "Abbr", "Code", "Fee 1", "Fee 2", "Fee 3"] {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        for r in &rows {
                            for c in 0..4 {
                                if ui.selectable_label(false, &r.cells[c]).double_clicked() {
                                    dbl_code = true;
                                }
                            }
                            for i in 0..3 {
                                let editing = matches!(&st.editing, Some((code, col, _)) if *code == r.code_num && *col == i);
                                if editing {
                                    let (_, _, text) = st.editing.as_mut().unwrap();
                                    let resp = ui.add(TextEdit::singleline(text).desired_width(70.0));
                                    resp.request_focus();
                                    if resp.lost_focus() {
                                        commit = st.editing.clone();
                                    }
                                } else {
                                    // The fee colors: provider, clinic, and provider and clinic overrides.
                                    let color = match (r.fee_prov[i], r.fee_clinic[i]) {
                                        (true, true) => Color32::from_rgb(160, 0, 160),
                                        (false, true) => Color32::from_rgb(0, 130, 0),
                                        (true, false) => Color32::from_rgb(0, 0, 200),
                                        _ => ui.visuals().text_color(),
                                    };
                                    let resp = ui.add(egui::Label::new(RichText::new(&r.cells[4 + i]).color(color)).sense(egui::Sense::click()));
                                    let resp = resp.on_hover_text("Click to type a fee");
                                    if resp.clicked() && (i == 0 || v.cols[i].fee_sched != 0) {
                                        start = Some((r.code_num, i, r.cells[4 + i].clone()));
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        });
        let r: Result<(), cd_core::Error> = (|| {
            if let Some((code, col, text)) = commit {
                st.editing = None;
                if let Err(e) = s.proc_codes_edit_fee(v, code, col, text.trim()) {
                    return Err(e);
                }
            }
            if let Some(x) = start {
                st.editing = Some(x);
            }
            if hidden_changed {
                s.proc_codes_fill_cats(v, false)?;
            }
            if let Some((i, c)) = cols_changed {
                s.proc_codes_set_column(v, i, c)?;
            }
            if let Some((i, on)) = groups_toggled {
                s.proc_codes_set_groups(v, i, on)?;
            }
            if let Some((i, g)) = group_picked {
                s.proc_codes_set_group(v, i, g)?;
            }
            if dbl_code {
                return Err(cd_core::Error("The procedure code window is not built yet in this program.".into()));
            }
            Ok(())
        })();
        if let Err(e) = r {
            st.notice = Some(e.0);
        }
        if fee_scheds {
            if v.needs_synch {
                let _ = s.proc_codes_fees(v, true);
            }
            match s.fee_scheds_open() {
                Ok(l) => st.scheds = Some(l),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if !open || close {
            if let Err(e) = s.proc_codes_close(v) {
                st.notice = Some(e.0);
            }
            st.codes = None;
        }
        Ok(())
    }
}
