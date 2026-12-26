//! The rest of the appointment Lists: the Planned Tracker (FormTrackNext), the Unscheduled List (FormUnsched) with
//! their Setup windows, the Radiology list (FormRadOrderList), the Insurance Verification list
//! (FormInsVerificationList), and Setup > Appointments > Confirmations, ASAP and Insurance Verification.
use super::shell::{Main, Module};
use super::widgets;
use super::Outcome;
use cd_core::appt_lists2::{AsapSetup, ConfirmSetup, ListView, RadView, RAD_COLUMNS, TRACK_COLUMNS, TRACK_ORDER, UNSCHED_COLUMNS, UNSCHED_ORDER};
use cd_core::grid::{cells, Grid};
use cd_core::ins_verify::{IvDetail, IvSetup, IvView, PlanToVerify};
use cd_core::Session;
use eframe::egui::{self, Button, ComboBox, RichText, TextEdit};

#[derive(Default)]
pub(super) struct State {
    pub(super) track: Option<Box<ListState>>,
    pub(super) unsched: Option<Box<ListState>>,
    pub(super) rad: Option<RadState>,
    pub(super) ins: Option<Box<IvState>>,
    pub(super) confirm_setup: Option<Box<ConfirmSetupState>>,
    pub(super) asap_setup: Option<Box<AsapSetupState>>,
    pub(super) iv_setup: Option<Box<IvSetupState>>,
    pub(super) notice: Option<String>,
}

pub(super) struct ListState {
    pub(super) v: ListView,
    pub(super) selected: Vec<usize>,
    editing: Option<i64>,
    /// The Setup window: days past, days future.
    setup: Option<(String, String)>,
    /// Delete's questions: (text, yes/no/cancel).
    ask: Option<(String, bool)>,
    notice: Option<String>,
}

pub(super) struct RadState {
    pub(super) v: RadView,
    pub(super) selected: Vec<usize>,
    ask_all: bool,
    notice: Option<String>,
}

pub(super) struct IvState {
    pub(super) v: IvView,
    pub(super) selected: Vec<usize>,
    detail: IvDetail,
    ask: Option<IvAsk>,
    note: Option<(i64, String)>,
    plan: Option<super::setup_ins::plan::PlanWin>,
    notice: Option<String>,
}

enum IvAsk {
    Verify(PlanToVerify),
    Unassign,
}

pub(super) struct ConfirmSetupState {
    pub(super) v: ConfirmSetup,
    edit: Option<(String, String)>,
}

pub(super) struct AsapSetupState {
    pub(super) v: AsapSetup,
    edit: Option<(String, String, bool)>,
    ask_defaults: bool,
    notice: Option<String>,
}

pub(super) struct IvSetupState {
    pub(super) v: IvSetup,
    notice: Option<String>,
}

fn multi_click(selected: &mut Vec<usize>, i: usize, ctrl: bool) {
    if ctrl {
        if let Some(k) = selected.iter().position(|x| *x == i) {
            selected.remove(k);
        } else {
            selected.push(i);
        }
    } else {
        *selected = vec![i];
    }
}

fn notice_modal(ctx: &egui::Context, id: &str, slot: &mut Option<String>) -> bool {
    let Some(m) = slot.clone() else { return false };
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(m.replace("\r\n", "\n"));
        if ui.button("OK").clicked() {
            *slot = None;
        }
    });
    true
}

fn day_boxes(ui: &mut egui::Ui, past: &mut String, future: &mut String, past_label: &str, future_label: &str) {
    egui::Grid::new(ui.next_auto_id()).show(ui, |ui| {
        ui.label(past_label);
        ui.add(TextEdit::singleline(past).desired_width(53.0));
        ui.end_row();
        ui.label(future_label);
        ui.add(TextEdit::singleline(future).desired_width(53.0));
        ui.end_row();
    });
}

impl Main {
    pub(super) fn open_track_next(&mut self) -> Outcome<()> {
        if self.appt_lists.more.track.is_none() {
            let v = self.session.track_next_open().map_err(|e| e.0)?;
            self.appt_lists.more.track = Some(Box::new(ListState { v, selected: vec![], editing: None, setup: None, ask: None, notice: None }));
        }
        Ok(())
    }

    pub(super) fn open_unsched_list(&mut self) -> Outcome<()> {
        if self.appt_lists.more.unsched.is_none() {
            let v = self.session.unsched_open().map_err(|e| e.0)?;
            self.appt_lists.more.unsched = Some(Box::new(ListState { v, selected: vec![], editing: None, setup: None, ask: None, notice: None }));
        }
        Ok(())
    }

    pub(super) fn open_rad_list(&mut self) -> Outcome<()> {
        let v = self.session.rad_orders().map_err(|e| e.0)?;
        self.appt_lists.more.rad = Some(RadState { v, selected: vec![], ask_all: false, notice: None });
        Ok(())
    }

    pub(super) fn open_ins_verify(&mut self) -> Outcome<()> {
        if let Some(st) = &mut self.appt_lists.more.ins {
            return self.session.ins_verify_fill(&mut st.v).map_err(|e| e.0);
        }
        let v = self.session.ins_verify_open().map_err(|e| e.0)?;
        self.appt_lists.more.ins = Some(Box::new(IvState { v, selected: vec![], detail: IvDetail::default(), ask: None, note: None, plan: None, notice: None }));
        Ok(())
    }

    /// Setup > Appointments > Confirmations and ASAP opened as their menu items do, for tests.
    #[cfg(test)]
    pub(super) fn open_appt_list_setups_for_test(&mut self) {
        let v = self.session.confirm_setup_open().unwrap();
        self.appt_lists.more.confirm_setup = Some(Box::new(ConfirmSetupState { v, edit: None }));
        let v = self.session.asap_setup_open().unwrap();
        self.appt_lists.more.asap_setup = Some(Box::new(AsapSetupState { v, edit: None, ask_defaults: false, notice: None }));
    }

    /// Setup > Appointments > Confirmations / ASAP / Insurance Verification.
    pub(super) fn setup_appt_lists_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("ASAP").clicked() {
            match self.session.asap_setup_open() {
                Ok(v) => self.appt_lists.more.asap_setup = Some(Box::new(AsapSetupState { v, edit: None, ask_defaults: false, notice: None })),
                Err(e) => self.appt_lists.more.notice = Some(e.0),
            }
            ui.close();
        }
        if ui.button("Confirmations").clicked() {
            match self.session.confirm_setup_open() {
                Ok(v) => self.appt_lists.more.confirm_setup = Some(Box::new(ConfirmSetupState { v, edit: None })),
                Err(e) => self.appt_lists.more.notice = Some(e.0),
            }
            ui.close();
        }
        if ui.button("Insurance Verification").clicked() {
            match self.session.ins_verify_setup_open() {
                Ok(v) => self.appt_lists.more.iv_setup = Some(Box::new(IvSetupState { v, notice: None })),
                Err(e) => self.appt_lists.more.notice = Some(e.0),
            }
            ui.close();
        }
    }

    pub(super) fn appt_lists2_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if notice_modal(ctx, "al2_notice", &mut self.appt_lists.more.notice) {
            return Ok(());
        }
        self.list_show(ctx, false)?;
        self.list_show(ctx, true)?;
        self.rad_show(ctx)?;
        self.ins_show(ctx)?;
        self.confirm_setup_show(ctx);
        self.asap_setup_show(ctx);
        self.iv_setup_show(ctx);
        Ok(())
    }

    fn list_show(&mut self, ctx: &egui::Context, unsched: bool) -> Outcome<()> {
        let slot = if unsched { &mut self.appt_lists.more.unsched } else { &mut self.appt_lists.more.track };
        if let Some(st) = slot {
            if st.editing.is_some() {
                if self.appt_edit.is_some() {
                    return Ok(());
                }
                st.editing = None;
                let r = if unsched { self.session.unsched_fill(&mut st.v) } else { self.session.track_next_fill(&mut st.v) };
                if let Err(e) = r {
                    st.notice = Some(e.0);
                }
            }
        }
        let slot = if unsched { &mut self.appt_lists.more.unsched } else { &mut self.appt_lists.more.track };
        let Some(st) = slot else { return Ok(()) };
        let s = &mut self.session;
        if notice_modal(ctx, if unsched { "un_notice" } else { "tn_notice" }, &mut st.notice) {
            return Ok(());
        }
        if let Some((past, future)) = &mut st.setup {
            let mut done = None;
            let title = if unsched { "Unscheduled List Setup" } else { "Planned Tracker Setup" };
            egui::Modal::new(egui::Id::unique(("al2_setup", unsched))).show(ctx, |ui| {
                ui.label(RichText::new(title).strong());
                day_boxes(ui, past, future, "Days Past (e.g. 365, blank, etc)", "Days Future (e.g. 7, blank, etc)");
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
            match done {
                Some(true) => match s.list_setup_save(unsched, past, future) {
                    Ok(()) => {
                        st.setup = None;
                        let r = if unsched { s.unsched_reset_dates(&mut st.v) } else { s.track_next_reset_dates(&mut st.v) };
                        if let Err(e) = r {
                            st.notice = Some(e.0);
                        }
                    }
                    Err(e) => st.notice = Some(e.0),
                },
                Some(false) => st.setup = None,
                None => {}
            }
            return Ok(());
        }
        if let Some((text, yes_no)) = st.ask.clone() {
            let mut ans: Option<Option<bool>> = None;
            egui::Modal::new(egui::Id::unique("un_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text.replace("\r\n", "\n"));
                ui.horizontal(|ui| {
                    if yes_no {
                        if ui.button("Yes").clicked() {
                            ans = Some(Some(true));
                        }
                        if ui.button("No").clicked() {
                            ans = Some(Some(false));
                        }
                    } else if ui.button("OK").clicked() {
                        ans = Some(Some(false));
                    }
                    if ui.button("Cancel").clicked() {
                        ans = Some(None);
                    }
                });
            });
            let Some(a) = ans else { return Ok(()) };
            st.ask = None;
            let Some(keep) = a else { return Ok(()) };
            let appts: Vec<cd_model::Appointment> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.0.clone()).collect();
            if !yes_no {
                // "Delete all selected appointments permanently?" answered OK: the note question next.
                if let Some(q) = s.unsched_delete_question(&appts) {
                    st.ask = Some((q, true));
                    return Ok(());
                }
            }
            let r = s.unsched_delete(&appts, keep && yes_no).and_then(|_| s.unsched_fill(&mut st.v));
            st.selected.clear();
            if let Err(e) = r {
                st.notice = Some(e.0);
            }
            return Ok(());
        }
        let mut open = true;
        let mut act = Act::None;
        let title = if unsched { "Unscheduled List" } else { "Planned Appointment Tracker" };
        egui::Window::new(title).id(egui::Id::unique(("al2_list", unsched))).default_size([900.0, 600.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Setup").clicked() {
                    act = Act::Setup;
                }
            });
            let f = &mut st.v.filter;
            ui.horizontal_wrapped(|ui| {
                ui.label("Order by");
                let orders = if unsched { UNSCHED_ORDER } else { TRACK_ORDER };
                ComboBox::from_id_salt(("al2_order", unsched)).selected_text(orders[f.order]).show_ui(ui, |ui| {
                    for (i, o) in orders.iter().enumerate() {
                        ui.selectable_value(&mut f.order, i, *o);
                    }
                });
                ui.label("Provider");
                let pname = if f.prov_num == 0 { "All".to_string() } else { st.v.providers.iter().find(|p| p.0 == f.prov_num).map(|p| p.1.clone()).unwrap_or_default() };
                ComboBox::from_id_salt(("al2_prov", unsched)).width(170.0).selected_text(pname).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.prov_num, 0, "All");
                    for (n, d) in &st.v.providers {
                        ui.selectable_value(&mut f.prov_num, *n, d);
                    }
                });
                if let Some(sites) = &st.v.sites {
                    ui.label("Site");
                    let sname = if f.site_num == 0 { "All".to_string() } else { sites.iter().find(|x| x.0 == f.site_num).map(|x| x.1.clone()).unwrap_or_default() };
                    ComboBox::from_id_salt(("al2_site", unsched)).selected_text(sname).show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.site_num, 0, "All");
                        for (n, d) in sites {
                            ui.selectable_value(&mut f.site_num, *n, d);
                        }
                    });
                }
                if let Some(list) = &st.v.clinics {
                    ui.label("Clinic");
                    let cname = match f.clinic {
                        None => "All".to_string(),
                        Some(c) => list.iter().find(|x| x.0 == c).map(|x| x.1.clone()).unwrap_or_default(),
                    };
                    ComboBox::from_id_salt(("al2_clinic", unsched)).width(130.0).selected_text(cname).show_ui(ui, |ui| {
                        if st.v.clinic_all_allowed {
                            ui.selectable_value(&mut f.clinic, None, "All");
                        }
                        for (n, a) in list {
                            ui.selectable_value(&mut f.clinic, Some(*n), a);
                        }
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Code Range");
                ui.add(TextEdit::singleline(&mut f.codes).desired_width(110.0)).on_hover_text("Ex: D1050-D1060");
                ui.label("Date From");
                ui.add(TextEdit::singleline(&mut f.date_from).desired_width(85.0));
                ui.label("To");
                ui.add(TextEdit::singleline(&mut f.date_to).desired_width(85.0));
                if !unsched && ui.button("All Dates").clicked() {
                    f.date_from.clear();
                    f.date_to.clear();
                }
                if unsched {
                    ui.checkbox(&mut f.show_broken, "Show Broken Appointments");
                }
                if ui.button("Refresh").clicked() {
                    act = Act::Fill;
                }
                if ui.button("Print").clicked() {
                    act = Act::Print;
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Select Patient").clicked() {
                    act = Act::SelectPat;
                }
                if ui.button("See Chart").clicked() {
                    act = Act::Chart;
                }
                if ui.button("Send to Pinboard").clicked() {
                    act = Act::Pin;
                }
                if unsched && ui.button("Delete").clicked() {
                    act = Act::Delete;
                }
            });
            let cols: &[(&str, f32)] = if unsched { &UNSCHED_COLUMNS } else { &TRACK_COLUMNS };
            let mut g = Grid::new(if unsched { "Unscheduled List" } else { "Planned Appointments" }, cols);
            for r in &st.v.rows {
                g.add(cells(r.1.clone()));
            }
            let sel = st.selected.clone();
            let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
            let r = widgets::grid_with(ui, if unsched { "un_rows" } else { "tn_rows" }, &g, |i| sel.contains(&i));
            if let Some(i) = r.double_clicked {
                act = Act::Edit(i);
            } else if let Some(i) = r.clicked {
                // The Unscheduled List allows several; the tracker one at a time.
                multi_click(&mut st.selected, i, ctrl && unsched);
            }
        });
        let last = st.selected.last().and_then(|i| st.v.rows.get(*i)).map(|r| r.0.clone());
        let mut edit = None;
        let mut goto: Option<(i64, Option<Module>)> = None;
        let mut pinned: Vec<i64> = vec![];
        match act {
            Act::None => {}
            Act::Setup => match s.list_setup_open(unsched) {
                Ok(x) => st.setup = Some(x),
                Err(e) => st.notice = Some(e.0),
            },
            Act::Fill => {
                let r = if unsched { s.unsched_fill(&mut st.v) } else { s.track_next_fill(&mut st.v) };
                if let Err(e) = r {
                    st.notice = Some(e.0);
                }
                st.selected.retain(|i| *i < st.v.rows.len());
            }
            Act::Print => {
                let title = if unsched { "Unscheduled List" } else { "Planned Appointment Tracker" };
                let cols: &[(&str, f32)] = if unsched { &UNSCHED_COLUMNS } else { &TRACK_COLUMNS };
                let rows = st.v.rows.iter().map(|r| r.1.clone()).collect();
                let log = if unsched { "Unscheduled appointment list printed" } else { "Planned appointment tracker list printed" };
                st.notice = print_grid(s, cols, rows, title, log).err();
            }
            Act::SelectPat | Act::Chart => match &last {
                None if matches!(act, Act::Chart) => st.notice = Some("Please select an appointment first.".into()),
                None => {}
                Some(a) => goto = Some((a.pat_num, if matches!(act, Act::Chart) { Some(Module::Chart) } else { None })),
            },
            Act::Pin => {
                if st.selected.is_empty() {
                    st.notice = Some("Please select an appointment first.".into());
                } else if unsched {
                    let appts: Vec<cd_model::Appointment> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.0.clone()).collect();
                    match s.unsched_pinboard(&appts) {
                        Err(e) => st.notice = Some(e.0),
                        Ok((list, msg)) => {
                            st.notice = msg;
                            pinned = list;
                        }
                    }
                } else {
                    // FormTrackNext.SendPinboard_Click: the rows leave the grid.
                    let mut sel = st.selected.clone();
                    sel.sort_unstable_by(|a, b| b.cmp(a));
                    for i in sel {
                        if i < st.v.rows.len() {
                            pinned.push(st.v.rows.remove(i).0.apt_num);
                        }
                    }
                    pinned.reverse();
                    st.selected.clear();
                }
            }
            Act::Delete => {
                if let Err(e) = s.require(cd_model::EnumPermType::AppointmentEdit) {
                    st.notice = Some(e.0);
                } else if !st.selected.is_empty() {
                    let appts: Vec<cd_model::Appointment> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.0.clone()).collect();
                    if appts.len() > 1 {
                        st.ask = Some(("Delete all selected appointments permanently?".into(), false));
                    } else if let Some(q) = s.unsched_delete_question(&appts) {
                        st.ask = Some((q, true));
                    } else {
                        let r = s.unsched_delete(&appts, false).and_then(|_| s.unsched_fill(&mut st.v));
                        st.selected.clear();
                        if let Err(e) = r {
                            st.notice = Some(e.0);
                        }
                    }
                }
            }
            Act::Edit(i) => {
                if let Some(r) = st.v.rows.get(i) {
                    st.selected = vec![i];
                    edit = Some((r.0.pat_num, r.0.apt_num));
                }
            }
        }
        if let Some((pat, apt)) = edit {
            st.editing = Some(apt);
            self.select_patient_num(pat)?;
            let form = super::appt_edit::ApptEditForm::open(&mut self.session, apt).map_err(|e| e.to_string())?;
            self.appt_edit = Some(Box::new(form));
        }
        if !open {
            if unsched {
                self.appt_lists.more.unsched = None;
            } else {
                self.appt_lists.more.track = None;
            }
        }
        if let Some((pat, module)) = goto {
            self.select_patient_num(pat)?;
            if let Some(m) = module {
                self.switch_module(m)?;
            }
        }
        if !pinned.is_empty() {
            let pat = last.map(|a| a.pat_num);
            for n in pinned {
                self.add_to_pinboard(n)?;
            }
            if let Some(p) = pat {
                self.select_patient_num(p)?;
            }
            self.schedule.date = self.session.today();
            self.switch_module(Module::Appointments)?;
        }
        Ok(())
    }

    fn rad_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.appt_lists.more.rad else { return Ok(()) };
        let s = &mut self.session;
        if notice_modal(ctx, "rad_notice", &mut st.notice) {
            return Ok(());
        }
        if st.ask_all {
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("rad_ask")).show(ctx, |ui| {
                ui.label("Approve all radiology orders?");
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ans = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        ans = Some(false);
                    }
                });
            });
            let Some(yes) = ans else { return Ok(()) };
            st.ask_all = false;
            if yes {
                let all: Vec<i64> = st.v.rows.iter().map(|r| r.0).collect();
                if let Err(e) = s.rad_approve(&all) {
                    st.notice = Some(e.0);
                    return Ok(());
                }
                self.appt_lists.more.rad = None;
            }
            return Ok(());
        }
        let mut open = true;
        let mut goto: Option<(i64, Module)> = None;
        egui::Window::new("Radiology Orders").id(egui::Id::unique("rad_window")).default_size([700.0, 500.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("Radiology Orders", &RAD_COLUMNS);
            for r in &st.v.rows {
                g.add(cells(r.2.clone()));
            }
            let sel = st.selected.clone();
            let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
            // The grid fills the space it is given: leave the button row its room, or the window grows every frame.
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), (ui.available_height() - 36.0).max(120.0)), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid_with(&mut child, "rad_rows", &g, |i| sel.contains(&i));
            if let Some(i) = r.clicked {
                multi_click(&mut st.selected, i, ctrl);
            }
            ui.horizontal(|ui| {
                let first = st.selected.first().and_then(|i| st.v.rows.get(*i)).map(|r| r.1);
                if ui.button("Go to Family").clicked() {
                    match s.require(cd_model::EnumPermType::FamilyModule) {
                        Err(e) => st.notice = Some(e.0),
                        Ok(()) => match first {
                            None => st.notice = Some("Please select a radiology order first.".into()),
                            Some(p) => goto = Some((p, Module::Family)),
                        },
                    }
                }
                if ui.button("Go to Chart").clicked() {
                    match s.require(cd_model::EnumPermType::ChartModule) {
                        Err(e) => st.notice = Some(e.0),
                        Ok(()) => match first {
                            None => st.notice = Some("Please select a radiology order first.".into()),
                            Some(p) => goto = Some((p, Module::Chart)),
                        },
                    }
                }
                if ui.button("Approve Selected").clicked() {
                    if st.selected.is_empty() {
                        st.notice = Some("Please select at least one radiology order to approve.".into());
                    } else {
                        let nums: Vec<i64> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.0).collect();
                        if let Err(e) = s.rad_approve(&nums) {
                            st.notice = Some(e.0);
                        }
                        st.v.rows.retain(|r| !nums.contains(&r.0));
                        st.selected.clear();
                    }
                }
                if ui.button("Approve All").clicked() {
                    st.ask_all = true;
                }
            });
        });
        if !open {
            self.appt_lists.more.rad = None;
        }
        if let Some((p, m)) = goto {
            self.select_patient_num(p)?;
            self.switch_module(m)?;
        }
        Ok(())
    }

    fn ins_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.appt_lists.more.ins else { return Ok(()) };
        let s = &mut self.session;
        if notice_modal(ctx, "iv_notice", &mut st.notice) {
            return Ok(());
        }
        if let Some(w) = &mut st.plan {
            let (mut closed, mut saved) = (false, false);
            if let Some(m) = super::setup_ins::plan::show(ctx, s, w, &mut closed, &mut saved) {
                st.notice = Some(m);
            }
            if closed {
                st.plan = None;
                if saved {
                    if let Err(e) = s.ins_verify_fill(&mut st.v) {
                        st.notice = Some(e.0);
                    }
                }
            }
            return Ok(());
        }
        if let Some(ask) = &st.ask {
            let (text, yes_no) = match ask {
                IvAsk::Verify(w) => (Session::ins_verify_question(*w), false),
                IvAsk::Unassign => ("Are you sure you want to unassign the selected plan?".to_string(), true),
            };
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("iv_ask")).show(ctx, |ui| {
                ui.label(&text);
                ui.horizontal(|ui| {
                    if ui.button(if yes_no { "Yes" } else { "OK" }).clicked() {
                        ans = Some(true);
                    }
                    if ui.button(if yes_no { "No" } else { "Cancel" }).clicked() {
                        ans = Some(false);
                    }
                });
            });
            let Some(yes) = ans else { return Ok(()) };
            let ask = st.ask.take().unwrap();
            if yes {
                let r = match ask {
                    IvAsk::Verify(w) => match st.selected.first().and_then(|i| st.v.rows.get(*i)).map(|r| r.obj.clone()) {
                        Some(o) => {
                            st.detail = IvDetail::default();
                            s.ins_verify_verify(&mut st.v, &o, w)
                        }
                        None => Ok(()),
                    },
                    IvAsk::Unassign => s.ins_verify_assign(&mut st.v, &st.selected.clone()),
                };
                if let Err(e) = r {
                    st.notice = Some(e.0);
                }
            }
            return Ok(());
        }
        if let Some((def, text)) = &mut st.note {
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("iv_note")).show(ctx, |ui| {
                ui.label(RichText::new("Add Status Note").strong());
                ui.label("Add a status note:");
                ui.add(TextEdit::multiline(text).desired_rows(4).desired_width(360.0));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ans = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        ans = Some(false);
                    }
                });
            });
            let Some(ok) = ans else { return Ok(()) };
            let (def, text) = (*def, text.clone());
            st.note = None;
            let note = if ok { Some(text) } else { None };
            if let Err(e) = s.ins_verify_set_status(&mut st.v, &st.selected.clone(), def, note) {
                st.notice = Some(e.0);
            }
            return Ok(());
        }
        let mut open = true;
        let mut act = IvAct::None;
        egui::Window::new("Insurance Verification List").id(egui::Id::unique("iv_window")).default_size([1100.0, 700.0]).open(&mut open).show(ctx, |ui| {
            let v = &mut st.v;
            ui.horizontal(|ui| {
                for (i, name) in ["Verification List", "Assign Standard", "Assign Medicaid"].iter().enumerate() {
                    if ui.selectable_label(v.filter.tab == i, *name).clicked() && v.filter.tab != i {
                        act = IvAct::Tab(i);
                    }
                }
                if ui.button("Refresh").clicked() {
                    act = IvAct::Fill;
                }
            });
            ui.horizontal_wrapped(|ui| {
                let labels = ["Standard: Appt days", "Pat enrollment days", "Benefit days", "Medicaid: Appt days", "Pat enrollment days", "Benefit days"];
                for (i, l) in labels.iter().enumerate() {
                    ui.label(*l);
                    if ui.add(TextEdit::singleline(&mut v.filter.days[i]).desired_width(45.0)).lost_focus() {
                        act = IvAct::Fill;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Carrier");
                if ui.add(TextEdit::singleline(&mut v.filter.carrier).desired_width(140.0)).lost_focus() {
                    act = IvAct::Fill;
                }
                ui.label("Verify Status");
                let shown = v.statuses.iter().find(|x| x.0 == v.filter.status_filter).map_or("All".to_string(), |x| x.1.clone());
                ComboBox::from_id_salt("iv_status_filter").selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_value(&mut v.filter.status_filter, 0, "All").clicked() {
                        act = IvAct::Fill;
                    }
                    for (n, name) in v.statuses.clone() {
                        if ui.selectable_value(&mut v.filter.status_filter, n, name).clicked() {
                            act = IvAct::Fill;
                        }
                    }
                });
                ui.label("Verify User");
                let shown = match v.filter.user_verify {
                    -1 => "All Users".to_string(),
                    0 => "Unassigned".to_string(),
                    n => v.users_assigned.iter().find(|u| u.user_num == n).map(|u| u.user_name.clone()).unwrap_or_default(),
                };
                ComboBox::from_id_salt("iv_user").selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_value(&mut v.filter.user_verify, -1, "All Users").clicked() {
                        act = IvAct::Fill;
                    }
                    if ui.selectable_value(&mut v.filter.user_verify, 0, "Unassigned").clicked() {
                        act = IvAct::Fill;
                    }
                    for u in v.users_assigned.clone().iter().filter(|u| !u.is_hidden) {
                        if ui.selectable_value(&mut v.filter.user_verify, u.user_num, &u.user_name).clicked() {
                            act = IvAct::Fill;
                        }
                    }
                });
                if v.clinics_on {
                    ui.label("Clinics");
                    for (n, a) in v.clinic_list.clone() {
                        let on = v.filter.clinics.contains(&n);
                        if ui.selectable_label(on, a).clicked() {
                            if on {
                                v.filter.clinics.retain(|x| *x != n);
                            } else {
                                v.filter.clinics.push(n);
                            }
                            act = IvAct::Clinics;
                        }
                    }
                }
            });
            if v.filter.tab == 0 {
                ui.horizontal(|ui| {
                    if ui.selectable_label(v.filter.sub == 0, "Current").clicked() && v.filter.sub != 0 {
                        v.filter.sub = 0;
                        act = IvAct::Sub;
                    }
                    if ui.selectable_label(v.filter.sub == 1, "Past Due").clicked() && v.filter.sub != 1 {
                        v.filter.sub = 1;
                        act = IvAct::Sub;
                    }
                });
            }
            let cols = v.columns();
            let mut g = Grid::new("", &cols);
            for r in &v.rows {
                g.add(cells(r.cells.clone()));
            }
            let sel = st.selected.clone();
            let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
            let r = widgets::grid_with_room(ui, "iv_rows", &g, 90.0, f32::INFINITY, |i| sel.contains(&i));
            if let Some(i) = r.double_clicked {
                st.selected = vec![i];
                act = IvAct::Plan;
            } else if let Some(i) = r.clicked {
                multi_click(&mut st.selected, i, ctrl && v.filter.tab != 0);
                act = IvAct::Row;
            }
            let row = st.selected.first().and_then(|i| v.rows.get(*i)).map(|r| r.obj.clone());
            ui.horizontal_wrapped(|ui| {
                if v.filter.tab == 0 {
                    let (pat_ok, plan_ok) = match &row {
                        Some(o) => (o.pat.is_some(), o.plan.is_some()),
                        None => (true, true),
                    };
                    if ui.add_enabled(plan_ok, Button::new("Verify Insurance Benefits")).clicked() {
                        act = IvAct::Verify(PlanToVerify::InsuranceBenefits);
                    }
                    if ui.add_enabled(pat_ok, Button::new("Verify Patient Eligibility")).clicked() {
                        act = IvAct::Verify(PlanToVerify::PatientEligibility);
                    }
                    if row.as_ref().is_some_and(|o| o.both()) && ui.button("Verify Both").clicked() {
                        act = IvAct::Verify(PlanToVerify::Both);
                    }
                    if ui.button("Go to Patient").clicked() {
                        act = IvAct::GoPat;
                    }
                    let plan_text = if row.as_ref().is_some_and(|o| o.pat.is_some()) { "Go to Patient Plan" } else { "Go to Insurance Plan" };
                    if ui.button(plan_text).clicked() {
                        act = IvAct::Plan;
                    }
                } else {
                    ui.label("Assign to");
                    ui.label(RichText::new(v.assign_text()).monospace());
                    let shown = v.assign_text();
                    ComboBox::from_id_salt("iv_assign_pick").selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut v.filter.user_assign, 0, "Unassign");
                        for u in v.users_region.iter().filter(|u| !u.is_hidden) {
                            ui.selectable_value(&mut v.filter.user_assign, u.user_num, &u.user_name);
                        }
                    });
                    ui.label("Note");
                    let note = if v.filter.tab == 1 { &mut v.filter.note_standard } else { &mut v.filter.note_medicaid };
                    ui.add(TextEdit::singleline(note).desired_width(200.0));
                    if ui.button("Assign User").clicked() {
                        act = IvAct::Assign;
                    }
                }
                ui.label("Set Verify Status");
                let shown = v.statuses.iter().find(|x| x.0 == v.filter.status_assign).map_or("none".to_string(), |x| x.1.clone());
                ComboBox::from_id_salt("iv_status_set").selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_value(&mut v.filter.status_assign, 0, "none").clicked() {
                        act = IvAct::Status(0);
                    }
                    for (n, name) in v.statuses.clone() {
                        if ui.selectable_value(&mut v.filter.status_assign, n, name).clicked() {
                            act = IvAct::Status(n);
                        }
                    }
                });
                ui.menu_button("Assign to User", |ui| {
                    for u in v.users_region.clone().iter().filter(|u| !u.is_hidden) {
                        if ui.button(&u.user_name).clicked() {
                            act = IvAct::AssignTo(u.user_num);
                            ui.close();
                        }
                    }
                });
            });
            if v.filter.tab == 0 {
                let d = &st.detail;
                egui::Grid::new("iv_detail").num_columns(4).show(ui, |ui| {
                    for (a, b, c, e) in [
                        ("Subscriber", &d.subscriber, "Carrier", &d.carrier),
                        ("Birthdate", &d.subscriber_birthdate, "Phone", &d.carrier_phone),
                        ("SSN", &d.subscriber_ssn, "Group Name", &d.group_name),
                        ("Subscriber ID", &d.subscriber_id, "Group Number", &d.group_num),
                        ("Patient Birthdate", &d.pat_birthdate, "Employer", &d.employer),
                        ("Plan Note", &d.plan_note, "Verify Note", &d.note),
                    ] {
                        ui.label(a);
                        ui.label(b.as_str());
                        ui.label(c);
                        ui.label(e.as_str());
                        ui.end_row();
                    }
                });
            }
        });
        let row = st.selected.first().and_then(|i| st.v.rows.get(*i)).map(|r| r.obj.clone());
        let mut goto = None;
        let r: cd_core::Result<()> = match act {
            IvAct::None => Ok(()),
            IvAct::Fill => s.ins_verify_fill(&mut st.v),
            IvAct::Tab(i) => {
                st.selected.clear();
                s.ins_verify_tab(&mut st.v, i)
            }
            IvAct::Sub => {
                st.selected.clear();
                st.detail = IvDetail::default();
                s.ins_verify_fill(&mut st.v)
            }
            IvAct::Clinics => {
                s.ins_verify_clinics_chosen(&mut st.v);
                st.detail = IvDetail::default();
                s.ins_verify_fill(&mut st.v)
            }
            IvAct::Row => match &row {
                Some(o) if st.v.filter.tab == 0 => s.ins_verify_detail(o).map(|d| st.detail = d),
                _ => Ok(()),
            },
            IvAct::Verify(w) => {
                if row.is_none() {
                    st.notice = Some("Please select an insurance to verify.".into());
                } else {
                    st.ask = Some(IvAsk::Verify(w));
                }
                Ok(())
            }
            IvAct::GoPat => {
                if let Some(o) = &row {
                    goto = Some(o.pat_num());
                }
                Ok(())
            }
            IvAct::Plan => {
                if let Some(o) = &row {
                    let plan = o.pat.as_ref().or(o.plan.as_ref()).map_or(0, |r| r.plan_num);
                    if o.pat_plan_num() != 0 {
                        match super::setup_ins::plan::open(s, plan) {
                            Ok(w) => st.plan = Some(w),
                            Err(_) => st.notice = Some("The selected insurance plan cannot be found.".into()),
                        }
                    }
                }
                Ok(())
            }
            IvAct::Assign => {
                if st.selected.is_empty() {
                    st.notice = Some("Please select an insurance to assign.".into());
                    Ok(())
                } else if st.v.filter.user_assign == 0 {
                    st.ask = Some(IvAsk::Unassign);
                    Ok(())
                } else {
                    s.ins_verify_assign(&mut st.v, &st.selected.clone())
                }
            }
            IvAct::Status(def) => {
                if st.v.filter.tab != 0 || !st.selected.is_empty() {
                    let text = if st.v.filter.tab == 1 {
                        st.v.filter.note_standard.clone()
                    } else if st.v.filter.tab == 2 {
                        st.v.filter.note_medicaid.clone()
                    } else {
                        String::new()
                    };
                    if !st.selected.is_empty() {
                        st.note = Some((def, text));
                    }
                }
                s.ins_verify_fill(&mut st.v)
            }
            IvAct::AssignTo(u) => {
                if st.selected.is_empty() {
                    Ok(())
                } else {
                    s.ins_verify_assign_to(&mut st.v, &st.selected.clone(), u)
                }
            }
        };
        if let Err(e) = r {
            st.notice = Some(e.0);
        }
        if !open {
            self.appt_lists.more.ins = None;
        }
        if let Some(p) = goto {
            self.select_patient_num(p)?;
            self.switch_module(Module::Family)?;
        }
        Ok(())
    }

    fn confirm_setup_show(&mut self, ctx: &egui::Context) {
        let Some(st) = &mut self.appt_lists.more.confirm_setup else { return };
        let s = &mut self.session;
        if let Some((pref, text)) = &mut st.edit {
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("cs_edit")).show(ctx, |ui| {
                ui.label(RichText::new("Edit Message").strong());
                ui.add(TextEdit::multiline(text).desired_rows(8).desired_width(480.0));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ans = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        ans = Some(false);
                    }
                });
            });
            match ans {
                Some(true) => {
                    let (p, t) = (pref.clone(), text.clone());
                    st.edit = None;
                    let _ = s.confirm_setup_message(&mut st.v, &p, &t);
                }
                Some(false) => st.edit = None,
                None => {}
            }
            return;
        }
        let mut open = true;
        let mut close = false;
        egui::Window::new("Setup Confirmations").id(egui::Id::unique("cs_window")).default_size([900.0, 420.0]).open(&mut open).show(ctx, |ui| {
            let v = &mut st.v;
            let name = |n: i64| v.statuses.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label("Status for e-mailed confirmation");
                ComboBox::from_id_salt("cs_emailed").selected_text(name(v.emailed)).show_ui(ui, |ui| {
                    for (n, d) in &v.statuses {
                        ui.selectable_value(&mut v.emailed, *n, d);
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Status for text messaged confirmation");
                ComboBox::from_id_salt("cs_texted").selected_text(name(v.texted)).show_ui(ui, |ui| {
                    for (n, d) in &v.statuses {
                        ui.selectable_value(&mut v.texted, *n, d);
                    }
                });
            });
            ui.checkbox(&mut v.group_families, "Group Families");
            let mut g = Grid::new("Messages", &[("Mode", 61.0), ("", 300.0), ("Message", 500.0)]);
            for r in &v.rows {
                g.add(cells(vec![r.0.clone(), r.1.clone(), r.3.clone()]));
            }
            let r = widgets::grid_with_room(ui, "cs_rows", &g, 76.0, f32::INFINITY, |_| false);
            if let Some(i) = r.double_clicked {
                if let Some(row) = v.rows.get(i) {
                    st.edit = Some((row.2.clone(), row.3.clone()));
                }
            }
            ui.add_enabled(false, Button::new("Automated Messaging Setup")).on_disabled_hover_text("Automated messaging needs the online eServices, which are not built in this program.");
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    let _ = s.confirm_setup_save(v);
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if !open || close {
            self.appt_lists.more.confirm_setup = None;
        }
    }

    fn asap_setup_show(&mut self, ctx: &egui::Context) {
        let Some(st) = &mut self.appt_lists.more.asap_setup else { return };
        let s = &mut self.session;
        if notice_modal(ctx, "as_notice", &mut st.notice) {
            return;
        }
        if st.ask_defaults {
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("as_defaults")).show(ctx, |ui| {
                ui.label("Delete custom templates for this clinic and switch to using defaults? This cannot be undone.");
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        ans = Some(true);
                    }
                    if ui.button("No").clicked() {
                        ans = Some(false);
                    }
                });
            });
            if let Some(yes) = ans {
                st.ask_defaults = false;
                let r = if yes { s.asap_setup_use_defaults(&mut st.v, true) } else { s.asap_setup_fill(&mut st.v) };
                if let Err(e) = r {
                    st.notice = Some(e.0);
                }
            }
            return;
        }
        if let Some((pref, text, raw)) = &mut st.edit {
            let html = pref == "WebSchedAsapEmailTemplate";
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("as_edit")).show(ctx, |ui| {
                ui.label(RichText::new(if html { "Edit Email" } else { "Edit Message" }).strong());
                ui.add(TextEdit::multiline(text).desired_rows(8).desired_width(480.0));
                if html {
                    ui.checkbox(raw, "Raw HTML");
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ans = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        ans = Some(false);
                    }
                });
            });
            match ans {
                Some(true) => {
                    let (p, t, r) = (pref.clone(), text.clone(), *raw);
                    st.edit = None;
                    if let Err(e) = s.asap_setup_template(&mut st.v, &p, &t, r) {
                        st.notice = Some(e.0);
                    }
                }
                Some(false) => st.edit = None,
                None => {}
            }
            return;
        }
        let mut open = true;
        let mut act = 0;
        egui::Window::new("ASAP Setup").id(egui::Id::unique("as_window")).default_size([900.0, 360.0]).open(&mut open).show(ctx, |ui| {
            let v = &mut st.v;
            if let Some(list) = v.clinics.clone() {
                ui.horizontal(|ui| {
                    ui.label("Clinic");
                    let shown = list.iter().find(|x| x.0 == v.clinic).map(|x| x.1.clone()).unwrap_or_default();
                    ComboBox::from_id_salt("as_clinic").selected_text(shown).show_ui(ui, |ui| {
                        for (n, a) in &list {
                            if ui.selectable_value(&mut v.clinic, *n, a).clicked() {
                                act = 1;
                            }
                        }
                    });
                    if v.clinic != 0 {
                        let mut d = v.use_defaults;
                        if ui.checkbox(&mut d, "Use Defaults").clicked() {
                            act = if d { 2 } else { 3 };
                        }
                    }
                });
            }
            let mut g = Grid::new("Templates", &[("Type", 100.0), ("", 250.0), ("Template", 500.0)]);
            for r in &v.rows {
                g.add(cells(vec![r.0.clone(), r.1.clone(), r.3.clone()]));
            }
            let r = widgets::grid_with_room(ui, "as_rows", &g, 80.0, f32::INFINITY, |_| false);
            if let Some(i) = r.double_clicked {
                act = 10 + i as i32;
            }
            ui.horizontal(|ui| {
                ui.label("Web Sched texts per day");
                if ui.add(TextEdit::singleline(&mut v.per_day).desired_width(60.0)).lost_focus() {
                    act = 4;
                }
            });
            if ui.checkbox(&mut v.prompt_enabled, "Prompt to add patients to the ASAP list when breaking or deleting an appointment").clicked() {
                act = 5;
            }
        });
        let v = &mut st.v;
        let r = match act {
            1 => s.asap_setup_fill(v),
            2 => {
                st.ask_defaults = true;
                Ok(())
            }
            3 => s.asap_setup_use_defaults(v, false),
            4 => s.asap_setup_per_day(v),
            5 => s.asap_setup_prompt(v),
            i if i >= 10 => {
                if let Some(row) = v.rows.get((i - 10) as usize).cloned() {
                    let cur = s.asap_setup_value(v, &row.2).unwrap_or_default();
                    let raw = s.asap_setup_value(v, "WebSchedAsapEmailTemplateType").unwrap_or_default() == "2";
                    st.edit = Some((row.2, cur, raw));
                }
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = r {
            st.notice = Some(e.0);
        }
        if !open {
            // FormClosing saves the texts-per-day box.
            let _ = s.asap_setup_per_day(&st.v);
            self.appt_lists.more.asap_setup = None;
        }
    }

    fn iv_setup_show(&mut self, ctx: &egui::Context) {
        let Some(st) = &mut self.appt_lists.more.iv_setup else { return };
        let s = &mut self.session;
        if notice_modal(ctx, "ivs_notice", &mut st.notice) {
            return;
        }
        let mut open = true;
        let mut close = false;
        egui::Window::new("Insurance Verification Setup").id(egui::Id::unique("ivs_window")).default_size([640.0, 520.0]).open(&mut open).show(ctx, |ui| {
            let v = &mut st.v;
            let labels = ["Insurance benefit eligibility days", "Patient enrollment days", "Scheduled appointment days", "Appointment days past due"];
            ui.columns(2, |cols| {
                for (c, title, base) in [(0usize, "Standard", 0usize), (1, "Medicaid", 4)] {
                    cols[c].label(RichText::new(title).strong());
                    egui::Grid::new(("ivs_days", c)).show(&mut cols[c], |ui| {
                        for (i, l) in labels.iter().enumerate() {
                            ui.label(*l);
                            ui.add(TextEdit::singleline(&mut v.days[base + i]).desired_width(60.0));
                            ui.end_row();
                        }
                    });
                }
            });
            ui.checkbox(&mut v.current_user, "Default to current user on the verification list");
            ui.checkbox(&mut v.exclude_pat_verify, "Exclude patient verification when the plan is hidden from the list");
            ui.checkbox(&mut v.future_benefit_year, "Future date benefit year");
            ui.checkbox(&mut v.future_enrollment_year, "Future date patient enrollment year");
            if let Some(c) = &mut v.clones {
                ui.checkbox(c, "Exclude patient clones");
            }
            ui.label("Medicaid filing codes");
            egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                for fc in v.filing_codes.iter_mut() {
                    let on = fc.2;
                    if ui.selectable_label(on, &fc.1).clicked() {
                        fc.2 = !on;
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    match s.ins_verify_setup_save(v) {
                        Ok(()) => close = true,
                        Err(e) => st.notice = Some(e.0),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if !open || close {
            self.appt_lists.more.iv_setup = None;
        }
    }
}

enum Act {
    None,
    Setup,
    Fill,
    Print,
    SelectPat,
    Chart,
    Pin,
    Delete,
    Edit(usize),
}

enum IvAct {
    None,
    Fill,
    Tab(usize),
    Sub,
    Clinics,
    Row,
    Verify(PlanToVerify),
    GoPat,
    Plan,
    Assign,
    Status(i64),
    AssignTo(i64),
}

/// The lists' Print: the grid printed with its title heading, and the log entry.
fn print_grid(s: &mut Session, cols: &[(&str, f32)], rows: Vec<Vec<String>>, title: &str, log: &str) -> Result<(), String> {
    let doc = cd_core::grid_print::GridPrint {
        headings: vec![(title.to_string(), 13.0, true)],
        steps: vec![25],
        columns: cols.iter().map(|(h, w)| (h.to_string(), *w as i32, cd_core::grid_print::ColAlign::Left)).collect(),
        rows,
        ..Default::default()
    }
    .doc();
    super::printing::check()?;
    let target = s.print_target(0, &super::printing::installed()).map_err(|e| e.0)?;
    let mut write_log = || s.print_log(0, log).map_err(|e| e.0);
    super::printing::print(&doc, title, 1, &target, super::printing::Paper::default(), &mut write_log).map(|_| ())
}
