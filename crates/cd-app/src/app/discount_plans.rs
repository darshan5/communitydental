//! Discount plans: the list (FormDiscountPlans, from Lists and as a picker), a plan's edit window
//! (FormDiscountPlanEdit) and the patient's subscription (FormDiscountPlanSubEdit), opened from the Family module.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::discount::{DpPlanEdit, DpRow, DpSubEdit, DP_FREQ_LABELS};
use cd_core::grid::{cells, Grid};
use cd_core::Session;
use cd_model::FeeSched;
use eframe::egui::{self, vec2, Button, TextEdit};

#[cfg(test)]
#[path = "discount_plan_test.rs"]
mod discount_plan_test;

/// What the list was opened for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    /// Lists > Discount Plans.
    Manage,
    /// Family's Discount Plan button, for this patient.
    AddFor(i64),
    /// The subscription window's Discount Plans button.
    Change,
}

pub struct ListWin {
    pub rows: Vec<DpRow>,
    pub show_hidden: bool,
    pub sel: Option<usize>,
    pub purpose: Purpose,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// "Drop Discount Plan?"
    Drop,
    /// "Save Subscriber Note to Commlog?" after the drop was confirmed.
    NoteToCommlog,
    /// The hidden box's warning in the plan window.
    Hide,
}

#[derive(Default)]
pub struct State {
    pub list: Option<ListWin>,
    pub sub: Option<DpSubEdit>,
    /// Whether the subscription window came from the insurance grid (only a drop updates the plan types then).
    pub sub_from_grid: bool,
    pub plan: Option<DpPlanEdit>,
    pub fee_pick: Option<(Vec<FeeSched>, Option<usize>)>,
    pub notice: Option<String>,
    pub ask: Option<(Ask, String)>,
}

fn list_grid(rows: &[DpRow], show_hidden: bool) -> Grid {
    let adj_w = if show_hidden { 150.0 } else { 170.0 };
    let mut cols = vec![("Description", 200.0), ("Fee Schedule", 170.0), ("Adjustment Type", adj_w), ("Pats", 40.0)];
    if show_hidden {
        cols.push(("Hidden", 20.0));
    }
    let mut g = Grid::new("Discount Plans", &cols);
    for r in rows {
        let mut c = vec![r.plan.description.clone(), r.fee_sched.clone(), r.adj_type.clone(), r.pats.to_string()];
        if show_hidden {
            c.push(if r.plan.is_hidden { "X".into() } else { String::new() });
        }
        g.add(cells(c));
    }
    g
}

impl Main {
    /// Lists > Discount Plans.
    pub fn discount_plans_open(&mut self) {
        self.discount_plans_list(Purpose::Manage, None);
    }

    fn discount_plans_list(&mut self, purpose: Purpose, selected: Option<i64>) {
        match self.session.dp_list(false) {
            Ok(rows) => {
                let sel = selected.and_then(|n| rows.iter().position(|r| r.plan.discount_plan_num == n));
                self.discount_plans.list = Some(ListWin { rows, show_hidden: false, sel, purpose });
            }
            Err(e) => self.discount_plans.notice = Some(e.0),
        }
    }

    /// The Family module's Discount Plan button (ToolButDiscount_Click).
    pub fn discount_plan_family_button(&mut self, pat_num: i64) {
        if let Err(e) = self.session.dp_family_add_check(pat_num) {
            self.discount_plans.notice = Some(e.0);
            return;
        }
        match self.session.dp_sub_for_pat(pat_num) {
            Ok(None) => self.discount_plans_list(Purpose::AddFor(pat_num), None),
            Ok(Some(sub)) => match self.session.dp_sub_open(sub) {
                Ok(e) => {
                    self.discount_plans.sub = Some(e);
                    self.discount_plans.sub_from_grid = false;
                }
                Err(e) => self.discount_plans.notice = Some(e.0),
            },
            Err(e) => self.discount_plans.notice = Some(e.0),
        }
    }

    /// The insurance grid's double click for a patient with a discount plan.
    pub fn discount_plan_family_grid(&mut self, pat_num: i64, shown_plan: i64) {
        match self.session.dp_family_open(pat_num, shown_plan) {
            Ok(e) => {
                self.discount_plans.sub = Some(e);
                self.discount_plans.sub_from_grid = true;
            }
            Err(e) => {
                self.discount_plans.notice = Some(e.0);
                self.family = None;
            }
        }
    }

    /// After the subscription window closes with OK: the treatment plans' type, and the Family module again.
    fn discount_plan_sub_done(&mut self, pat_num: i64, dropped: bool, from_grid: bool) {
        if !from_grid || dropped {
            if let Err(e) = self.session.dp_update_tp_type(pat_num) {
                self.discount_plans.notice = Some(e.0);
            }
        }
        self.family = None;
    }

    pub(super) fn discount_plans_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.discount_plans;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("dp_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(m.replace("\r\n", "\n"));
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        let mut sub_done: Option<(i64, bool, bool)> = None;
        if let Some((a, text)) = st.ask.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("dp_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text.replace("\r\n", "\n"));
                ui.horizontal(|ui| {
                    let (y, n) = if a == Ask::NoteToCommlog { ("Yes", "No") } else { ("OK", "Cancel") };
                    if ui.button(y).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(n).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                st.ask = None;
                match a {
                    Ask::Drop if yes => {
                        let has_note = st.sub.as_ref().is_some_and(|e| !e.sub_note.trim().is_empty());
                        if has_note {
                            st.ask = Some((Ask::NoteToCommlog, "Save Subscriber Note to Commlog?".into()));
                        } else {
                            sub_done = drop_sub(st, &mut self.session, false);
                        }
                    }
                    Ask::NoteToCommlog => sub_done = drop_sub(st, &mut self.session, yes),
                    Ask::Hide if !yes => {
                        if let Some(p) = st.plan.as_mut() {
                            p.hidden = false;
                        }
                    }
                    _ => {}
                }
            }
            if let Some((pat, dropped, grid)) = sub_done {
                self.discount_plan_sub_done(pat, dropped, grid);
            }
            return Ok(());
        }
        let s = &mut self.session;
        if st.fee_pick.is_some() {
            show_fee_pick(ctx, st);
            return Ok(());
        }
        if st.plan.is_some() {
            show_plan(ctx, st, s);
            return Ok(());
        }
        if st.list.is_some() {
            show_list(ctx, st, s);
            return Ok(());
        }
        if st.sub.is_some() {
            sub_done = show_sub(ctx, st, s);
        }
        if let Some((pat, dropped, grid)) = sub_done {
            self.discount_plan_sub_done(pat, dropped, grid);
        }
        Ok(())
    }
}

fn drop_sub(st: &mut State, s: &mut Session, save_note: bool) -> Option<(i64, bool, bool)> {
    let e = st.sub.take()?;
    match s.dp_sub_drop(&e, save_note) {
        Ok(()) => Some((e.pat_num, true, st.sub_from_grid)),
        Err(x) => {
            st.notice = Some(x.0);
            st.sub = Some(e);
            None
        }
    }
}

fn show_list(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.list.as_mut() else { return };
    let selection = w.purpose != Purpose::Manage;
    let mut open = true;
    let (mut ok, mut add, mut refill, mut dbl) = (false, false, false, None);
    egui::Window::new("Discount Plans").id(egui::Id::unique("dp_list")).collapsible(false).default_size([640.0, 420.0]).open(&mut open).show(ctx, |ui| {
        let g = list_grid(&w.rows, w.show_hidden);
        egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
            let r = widgets::grid(ui, "dp_list_grid", &g, w.sel);
            if let Some(i) = r.clicked {
                w.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                w.sel = Some(i);
                dbl = Some(i);
            }
        });
        ui.horizontal(|ui| {
            if !selection {
                if ui.checkbox(&mut w.show_hidden, "Show Hidden").changed() {
                    refill = true;
                }
                ui.add_enabled(false, Button::new("Merge")).on_disabled_hover_text("Not built yet in this program");
            }
            if ui.button("Add").clicked() {
                add = true;
            }
            if ui.button(if selection { "OK" } else { "Close" }).clicked() {
                ok = true;
            }
        });
    });
    if refill {
        let keep = w.sel.and_then(|i| w.rows.get(i)).map(|r| r.plan.discount_plan_num);
        match s.dp_list(w.show_hidden) {
            Ok(rows) => {
                w.sel = keep.and_then(|n| rows.iter().position(|r| r.plan.discount_plan_num == n));
                w.rows = rows;
            }
            Err(e) => st.notice = Some(e.0),
        }
        return;
    }
    let pick = |st: &mut State, s: &mut Session, i: usize| {
        let Some(w) = st.list.take() else { return };
        let plan = w.rows[i].plan.clone();
        match w.purpose {
            Purpose::AddFor(pat) => match s.dp_sub_new(plan, pat) {
                Ok(e) => {
                    st.sub = Some(e);
                    st.sub_from_grid = false;
                }
                Err(x) => st.notice = Some(x.0),
            },
            Purpose::Change => {
                if let Some(e) = st.sub.as_mut() {
                    if let Err(x) = s.dp_sub_change_plan(e, plan) {
                        st.notice = Some(x.0);
                    }
                }
            }
            Purpose::Manage => {}
        }
    };
    if let Some(i) = dbl {
        if selection {
            pick(st, s, i);
        } else {
            let plan = w.rows[i].plan.clone();
            match s.dp_plan_edit_open(Some(plan)) {
                Ok(p) => st.plan = Some(p),
                Err(e) => st.notice = Some(e.0),
            }
        }
        return;
    }
    if add {
        if !s.has_permission(cd_model::EnumPermType::InsPlanEdit).unwrap_or(false) {
            st.notice = Some("Not authorized for\r\nInsPlanEdit".into());
            return;
        }
        match s.dp_plan_edit_open(None) {
            Ok(p) => st.plan = Some(p),
            Err(e) => st.notice = Some(e.0),
        }
        return;
    }
    if ok {
        if !selection {
            st.list = None;
            return;
        }
        match w.sel {
            None => st.notice = Some("Please select an entry.".into()),
            Some(i) => pick(st, s, i),
        }
        return;
    }
    if !open {
        st.list = None;
    }
}

fn show_sub(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Option<(i64, bool, bool)> {
    let e = st.sub.as_mut()?;
    let mut open = true;
    let mut cancel = false;
    let (mut save, mut drop, mut change) = (false, false, false);
    egui::Window::new("Discount Plan").id(egui::Id::unique("dp_sub")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        egui::Grid::new("dp_sub_fields").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            ui.label("Discount Plan");
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut e.plan.description.clone()).interactive(false).desired_width(220.0));
                if ui.button("Discount Plans").clicked() {
                    change = true;
                }
            });
            ui.end_row();
            ui.label("Fee Schedule");
            ui.add(TextEdit::singleline(&mut e.fee_sched.clone()).interactive(false).desired_width(220.0));
            ui.end_row();
            ui.label("Adjustment Type");
            ui.add(TextEdit::singleline(&mut e.adj_type.clone()).interactive(false).desired_width(220.0));
            ui.end_row();
            ui.label("Plan Num");
            ui.label(e.plan.discount_plan_num.to_string());
            ui.end_row();
            ui.label("Plan Note");
            ui.add_enabled(e.plan_note_enabled, TextEdit::multiline(&mut e.plan_note).desired_rows(2).desired_width(300.0));
            ui.end_row();
            ui.label("Subscriber");
            ui.label(&e.name);
            ui.end_row();
            ui.label("Date Effective");
            ui.add(TextEdit::singleline(&mut e.date_effective).desired_width(100.0));
            ui.end_row();
            ui.label("Date Term");
            ui.add(TextEdit::singleline(&mut e.date_term).desired_width(100.0));
            ui.end_row();
            ui.label("Subscriber Note");
            ui.add(TextEdit::multiline(&mut e.sub_note).desired_rows(3).desired_width(300.0));
            ui.end_row();
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Drop").clicked() {
                drop = true;
            }
            if ui.button("Save").clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        open = false;
    }
    if change {
        let cur = e.plan.discount_plan_num;
        match s.dp_list(false) {
            Ok(rows) => {
                let sel = rows.iter().position(|r| r.plan.discount_plan_num == cur);
                st.list = Some(ListWin { rows, show_hidden: false, sel, purpose: Purpose::Change });
            }
            Err(x) => st.notice = Some(x.0),
        }
        return None;
    }
    if drop {
        if e.is_new {
            st.sub = None;
            return None;
        }
        st.ask = Some((Ask::Drop, "Drop Discount Plan?".into()));
        return None;
    }
    if save {
        let mut ed = e.clone();
        match s.dp_sub_save(&mut ed) {
            Ok(()) => {
                st.sub = None;
                return Some((ed.pat_num, false, st.sub_from_grid));
            }
            Err(x) => st.notice = Some(x.0),
        }
        return None;
    }
    if !open {
        st.sub = None;
    }
    None
}

fn show_plan(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(p) = st.plan.as_mut() else { return };
    let mut open = true;
    let mut cancel = false;
    let (mut save, mut fee, mut hide_clicked) = (false, false, false);
    egui::Window::new("Discount Plan Edit").id(egui::Id::unique("dp_plan")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        egui::Grid::new("dp_plan_fields").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            ui.label("Description");
            ui.add_enabled(p.can_edit, TextEdit::singleline(&mut p.description).desired_width(240.0));
            ui.end_row();
            ui.label("Plan Num");
            ui.label(p.plan.discount_plan_num.to_string());
            ui.end_row();
            ui.label("Fee Schedule");
            ui.horizontal(|ui| {
                let mut t = p.fee_sched.as_ref().map(|f| f.description.clone()).unwrap_or_default();
                ui.add(TextEdit::singleline(&mut t).interactive(false).desired_width(200.0));
                if ui.add_enabled(p.can_edit, Button::new("...")).clicked() {
                    fee = true;
                }
            });
            ui.end_row();
            ui.label("Adjustment Type");
            let text = p.adj_index.and_then(|i| p.adj_types.get(i)).map(|d| d.item_name.clone()).unwrap_or_default();
            ui.add_enabled_ui(p.can_edit, |ui| {
                egui::ComboBox::from_id_salt("dp_adj").selected_text(text).width(200.0).show_ui(ui, |ui| {
                    for (i, d) in p.adj_types.iter().enumerate() {
                        ui.selectable_value(&mut p.adj_index, Some(i), &d.item_name);
                    }
                });
            });
            ui.end_row();
            ui.label("Annual Max");
            ui.add(TextEdit::singleline(&mut p.annual_max).desired_width(90.0));
            ui.end_row();
            for (i, l) in DP_FREQ_LABELS.iter().enumerate() {
                ui.label(format!("{l} frequency"));
                ui.add(TextEdit::singleline(&mut p.freq[i]).desired_width(60.0));
                ui.end_row();
            }
            ui.label("Patients");
            ui.horizontal(|ui| {
                ui.label(p.pat_count.to_string());
                if !p.pat_names.is_empty() {
                    egui::ComboBox::from_id_salt("dp_pats").selected_text(p.pat_names[0].clone()).width(200.0).show_ui(ui, |ui| {
                        for n in &p.pat_names {
                            ui.label(n);
                        }
                    });
                }
            });
            ui.end_row();
            ui.label("Plan Note");
            ui.add(TextEdit::multiline(&mut p.plan_note).desired_rows(3).desired_width(300.0));
            ui.end_row();
        });
        ui.add_enabled_ui(p.can_edit, |ui| {
            if ui.checkbox(&mut p.hidden, "Hidden").clicked() {
                hide_clicked = true;
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(p.can_edit, Button::new("Save")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        open = false;
    }
    if hide_clicked && p.hidden && p.pat_count != 0 {
        st.ask = Some((Ask::Hide, "Specified Discount Plan will be hidden.  It will no longer be available for assigning, but existing patients on plan will remain.".into()));
        return;
    }
    if fee {
        match s.db.select::<FeeSched>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()) {
            Ok(list) => {
                let cur = p.fee_sched.as_ref().map_or(0, |f| f.fee_sched_num);
                let sel = list.iter().position(|f| f.fee_sched_num == cur);
                st.fee_pick = Some((list, sel));
            }
            Err(e) => st.notice = Some(e.to_string()),
        }
        return;
    }
    if save {
        let mut ed = p.clone();
        match s.dp_plan_edit_save(&mut ed) {
            Ok(()) => {
                st.plan = None;
                if let Some(w) = st.list.as_mut() {
                    if let Ok(rows) = s.dp_list(w.show_hidden) {
                        w.sel = rows.iter().position(|r| r.plan.discount_plan_num == ed.plan.discount_plan_num);
                        w.rows = rows;
                    }
                }
            }
            Err(x) => st.notice = Some(x.0),
        }
        return;
    }
    if !open {
        st.plan = None;
    }
}

/// The fee schedule picker (FormFeeScheds in selection mode, not hidden).
fn show_fee_pick(ctx: &egui::Context, st: &mut State) {
    let Some((list, sel)) = st.fee_pick.as_mut() else { return };
    let mut open = true;
    let mut ok = false;
    egui::Window::new("Fee Schedules").id(egui::Id::unique("dp_fee")).collapsible(false).default_size([360.0, 380.0]).open(&mut open).show(ctx, |ui| {
        let mut g = Grid::new("Fee Schedules", &[("Description", 300.0)]);
        for f in list.iter() {
            g.add(cells([f.description.clone()]));
        }
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            let r = widgets::grid(ui, "dp_fee_grid", &g, *sel);
            if let Some(i) = r.clicked {
                *sel = Some(i);
            }
            if r.double_clicked.is_some() {
                *sel = r.double_clicked;
                ok = true;
            }
        });
        if ui.button("OK").clicked() {
            ok = true;
        }
    });
    if ok {
        let chosen = sel.and_then(|i| list.get(i)).cloned();
        st.fee_pick = None;
        if let (Some(f), Some(p)) = (chosen, st.plan.as_mut()) {
            p.fee_sched = Some(f);
        }
        return;
    }
    if !open {
        st.fee_pick = None;
    }
}
