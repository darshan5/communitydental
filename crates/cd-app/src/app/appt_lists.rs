//! The appointment toolbar's Lists window (FrmApptLists) and the lists it opens here: Recall (the recall list), the
//! Confirmation List (FormConfirmList) and the ASAP List (FormASAP); plus Setup > Appointments > Appointment Field Defs
//! (FormApptFieldDefs, FrmApptFieldDefEdit). The other lists are in appt_lists2.
use super::shell::{Main, Module};
use super::widgets;
use super::Outcome;
use cd_core::appt_fields::ApptFieldDefsView;
use cd_core::appt_lists::{AsapView, ConfirmAddr, ConfirmView, ASAP_COLUMNS, ASAP_SHOW, ASAP_STATUSES, CONFIRM_COLUMNS, LIST_CHOICES, SHOW_RECALL};
use cd_core::grid::{cells, colors, Grid};
use cd_core::Session;
use cd_model::{ApptFieldDef, ApptFieldType};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

const NOT_BUILT: &str = "Not built yet in this program.";

#[derive(Default)]
pub(super) struct State {
    /// FrmApptLists is open.
    pub(super) chooser: bool,
    pub(super) confirm: Option<Box<ConfirmState>>,
    pub(super) asap: Option<Box<AsapState>>,
    pub(super) field_defs: Option<Box<FieldDefsState>>,
    pub(super) notice: Option<String>,
    /// The Planned Tracker, Unscheduled, Radiology and Ins Verify lists and the lists' Setup windows.
    pub(super) more: super::appt_lists2::State,
}

pub(super) struct ConfirmState {
    pub(super) v: ConfirmView,
    pub(super) selected: Vec<usize>,
    /// The Set Status box's choice (index into v.statuses).
    pub(super) set_status: Option<usize>,
    /// Edit Appointment is open from the list: the list fills again when it closes.
    editing: Option<i64>,
    report: Option<RpConfirm>,
    /// Postcards printed: the address rows waiting for their commlogs.
    notice: Option<String>,
}

struct RpConfirm {
    apt_nums: Vec<i64>,
    sel1: Vec<bool>,
    sel2: Vec<bool>,
    result: Option<super::reports_raw::OldWindow>,
}

pub(super) struct AsapState {
    pub(super) v: AsapView,
    /// 0 Appointments, 1 Recalls.
    pub(super) tab: usize,
    pub(super) selected: Vec<usize>,
    pub(super) selected_recalls: Vec<usize>,
    editing: Option<i64>,
    ask_remove: bool,
    notice: Option<String>,
}

pub(super) struct FieldDefsState {
    pub(super) v: ApptFieldDefsView,
    pub(super) sel: Option<usize>,
    pub(super) edit: Option<FieldDefEdit>,
}

pub(super) struct FieldDefEdit {
    /// Index into the list (None: Add).
    pub(super) index: Option<usize>,
    pub(super) def: ApptFieldDef,
    pub(super) name: String,
    pub(super) field_type: ApptFieldType,
    pub(super) pick_list: String,
    pub(super) notice: Option<String>,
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

/// The rows of the same family as the one selected show in red (SetFamilyColors), only when one row is selected and the
/// family has others.
fn family_red(guarantors: &[i64], selected: &[usize]) -> Vec<bool> {
    let mut red = vec![false; guarantors.len()];
    if selected.len() != 1 {
        return red;
    }
    let g = guarantors[selected[0]];
    let count = guarantors.iter().filter(|x| **x == g).count();
    if count > 1 {
        for (i, x) in guarantors.iter().enumerate() {
            red[i] = *x == g;
        }
    }
    red
}

fn print_doc(s: &mut Session, doc: &cd_core::sheets_print::Doc, situation: i32, title: &str, paper: super::printing::Paper) -> Result<super::printing::Outcome, String> {
    super::printing::check()?;
    let target = s.print_target(situation, &super::printing::installed()).map_err(|e| e.0)?;
    let mut log = || s.print_log(0, title).map_err(|e| e.0);
    super::printing::print(doc, title, 1, &target, paper, &mut log)
}

impl Main {
    /// The toolbar's Lists button (toolBarLists_Click).
    pub(super) fn appt_lists_open(&mut self) {
        self.appt_lists.chooser = true;
    }

    /// Setup > Appointments > Appointment Field Defs.
    pub(super) fn appt_field_defs_open(&mut self) {
        match self.session.appt_field_defs_open() {
            Ok(v) => self.appt_lists.field_defs = Some(Box::new(FieldDefsState { v, sel: None, edit: None })),
            Err(e) => self.appt_lists.notice = Some(e.0),
        }
    }

    pub(super) fn open_confirm_list(&mut self) -> Outcome<()> {
        if self.appt_lists.confirm.is_some() {
            return Ok(());
        }
        let v = self.session.confirm_list_open().map_err(|e| e.0)?;
        self.appt_lists.confirm = Some(Box::new(ConfirmState { v, selected: vec![], set_status: None, editing: None, report: None, notice: None }));
        Ok(())
    }

    pub(super) fn open_asap_list(&mut self) -> Outcome<()> {
        if self.appt_lists.asap.is_some() {
            return Ok(());
        }
        let v = self.session.asap_open().map_err(|e| e.0)?;
        self.appt_lists.asap = Some(Box::new(AsapState { v, tab: 0, selected: vec![], selected_recalls: vec![], editing: None, ask_remove: false, notice: None }));
        Ok(())
    }

    pub(super) fn appt_lists_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if let Some(m) = self.appt_lists.notice.clone() {
            egui::Modal::new(egui::Id::unique("al_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    self.appt_lists.notice = None;
                }
            });
            return Ok(());
        }
        if self.appt_lists.chooser {
            let mut pick = None;
            let mut close = false;
            egui::Modal::new(egui::Id::unique("al_chooser")).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new("Appointment Lists").strong());
                ui.label("These lists may be used for calling patients, sending postcards, running reports, etc..  Make sure to make good Commlog entries for everything.");
                ui.add_space(4.0);
                for (i, (name, text)) in LIST_CHOICES.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let built = true;
                        let b = ui.add_enabled(built, Button::new(*name).min_size(vec2(110.0, 26.0)));
                        if built && b.clicked() {
                            pick = Some(i);
                        }
                        if !built {
                            b.on_disabled_hover_text(NOT_BUILT);
                        }
                        ui.add(egui::Label::new(RichText::new(*text).small()).wrap());
                    });
                }
                ui.add_space(4.0);
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
            if close || pick.is_some() {
                self.appt_lists.chooser = false;
            }
            match pick {
                Some(0) => self.open_recall_list()?,
                Some(1) => self.open_confirm_list()?,
                Some(2) => self.open_track_next()?,
                Some(3) => self.open_unsched_list()?,
                Some(4) => self.open_asap_list()?,
                Some(5) => self.open_rad_list()?,
                Some(6) => self.open_ins_verify()?,
                _ => {}
            }
        }
        self.confirm_list_show(ctx)?;
        self.asap_list_show(ctx)?;
        self.field_defs_show(ctx)?;
        self.appt_lists2_show(ctx)?;
        Ok(())
    }

    fn confirm_list_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // Edit Appointment opened from the list: when it closes, the list fills again and the row is selected again.
        if let Some(st) = &mut self.appt_lists.confirm {
            if let Some(apt) = st.editing {
                if self.appt_edit.is_some() {
                    return Ok(());
                }
                st.editing = None;
                if let Err(e) = self.session.confirm_list_fill(&mut st.v) {
                    st.notice = Some(e.0);
                }
                st.selected = st.v.rows.iter().position(|r| r.apt_num == apt).into_iter().collect();
            }
        }
        let Some(st) = &mut self.appt_lists.confirm else { return Ok(()) };
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("cl_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(r) = &mut st.report {
            if let Some(w) = &mut r.result {
                let mut notice = None;
                if w.show(ctx, s, &mut notice) {
                    st.report = None;
                }
                if notice.is_some() {
                    st.notice = notice;
                }
                return Ok(());
            }
            let (mut ok, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("cl_rp")).show(ctx, |ui| {
                ui.label(RichText::new("Confirmation Report").strong());
                ui.horizontal_top(|ui| {
                    for (list, names) in [(&mut r.sel1, &cd_core::appt_lists::RP_CONFIRM_FIELDS1[..]), (&mut r.sel2, &cd_core::appt_lists::RP_CONFIRM_FIELDS2[..25])] {
                        egui::ScrollArea::vertical().id_salt(names[0]).max_height(380.0).show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(160.0);
                                for (i, n) in names.iter().enumerate() {
                                    if ui.selectable_label(list[i], *n).clicked() {
                                        list[i] = !list[i];
                                    }
                                }
                            });
                        });
                    }
                });
                ui.horizontal(|ui| {
                    ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
            if cancel {
                st.report = None;
            } else if ok {
                match cd_core::appt_lists::rp_confirm_sql(&r.sel1, &r.sel2, &r.apt_nums) {
                    None => st.notice = Some("At least one field must be selected.".into()),
                    Some(sql) => match super::reports_raw::OldWindow::submit(s, &sql) {
                        Ok(w) => r.result = Some(w),
                        Err(e) => {
                            st.report = None;
                            st.notice = Some(e);
                        }
                    },
                }
            }
            return Ok(());
        }
        let mut open = true;
        let mut act = ConfirmAct::None;
        egui::Window::new("Confirmation List").id(egui::Id::unique("cl_window")).default_size([1100.0, 640.0]).open(&mut open).show(ctx, |ui| {
            let f = &mut st.v.filter;
            ui.horizontal_wrapped(|ui| {
                ui.label("From Date");
                ui.add(TextEdit::singleline(&mut f.date_from).desired_width(85.0));
                ui.label("To Date");
                ui.add(TextEdit::singleline(&mut f.date_to).desired_width(85.0));
                ui.label("Provider");
                let pname = if f.prov_num == 0 { "All".to_string() } else { st.v.providers.iter().find(|p| p.0 == f.prov_num).map(|p| p.1.clone()).unwrap_or_default() };
                ComboBox::from_id_salt("cl_prov").width(170.0).selected_text(pname).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.prov_num, 0, "All");
                    for (n, d) in &st.v.providers {
                        ui.selectable_value(&mut f.prov_num, *n, d);
                    }
                });
                if let Some(list) = &st.v.clinics {
                    ui.label("Clinic");
                    let cname = match f.clinic {
                        None => "All".to_string(),
                        Some(c) => list.iter().find(|x| x.0 == c).map(|x| x.1.clone()).unwrap_or_default(),
                    };
                    ComboBox::from_id_salt("cl_clinic").width(130.0).selected_text(cname).show_ui(ui, |ui| {
                        if st.v.clinic_all_allowed {
                            ui.selectable_value(&mut f.clinic, None, "All");
                        }
                        for (n, a) in list {
                            ui.selectable_value(&mut f.clinic, Some(*n), a);
                        }
                    });
                }
                ComboBox::from_id_salt("cl_recall").width(140.0).selected_text(SHOW_RECALL[f.show_recall]).show_ui(ui, |ui| {
                    for (i, n) in SHOW_RECALL.iter().enumerate() {
                        ui.selectable_value(&mut f.show_recall, i, *n);
                    }
                });
                ui.label("Status");
                let vname = if f.view_status == 0 { "None".to_string() } else { st.v.statuses.iter().find(|d| d.def_num == f.view_status).map(|d| d.item_name.clone()).unwrap_or_default() };
                ComboBox::from_id_salt("cl_view_status").width(120.0).selected_text(vname).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.view_status, 0, "None");
                    for d in &st.v.statuses {
                        ui.selectable_value(&mut f.view_status, d.def_num, &d.item_name);
                    }
                });
                ui.checkbox(&mut f.group_families, "Group Families");
                if ui.button("Refresh").clicked() {
                    act = ConfirmAct::Refresh;
                }
            });
            let mut g = Grid::new("Confirm List", &CONFIRM_COLUMNS.iter().map(|(h, w)| (*h, *w as f32)).collect::<Vec<_>>());
            let guarantors: Vec<i64> = st.v.rows.iter().map(|r| r.guarantor).collect();
            let red = family_red(&guarantors, &st.selected);
            for (i, r) in st.v.rows.iter().enumerate() {
                let row = g.add(cells(r.cells.clone()));
                if red[i] {
                    row.text_color = Some(colors::RED);
                }
            }
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 190.0, ui.available_height() - 8.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = st.selected.clone();
                let r = widgets::grid_with(&mut child, "cl_rows", &g, |i| sel.contains(&i));
                let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                if let Some(i) = r.double_clicked {
                    act = ConfirmAct::Edit(i);
                } else if let Some(i) = r.clicked {
                    multi_click(&mut st.selected, i, ctrl);
                    st.set_status = None;
                }
                ui.vertical(|ui| {
                    ui.set_width(180.0);
                    let b = |ui: &mut egui::Ui, t: &str| ui.add(Button::new(t).min_size(vec2(170.0, 24.0))).clicked();
                    ui.label(RichText::new("Set Status").strong());
                    let name = st.set_status.and_then(|i| st.v.statuses.get(i)).map(|d| d.item_name.clone()).unwrap_or_default();
                    ui.add_enabled_ui(st.v.can_set_status, |ui| {
                        ComboBox::from_id_salt("cl_set_status").width(170.0).selected_text(name).show_ui(ui, |ui| {
                            for (i, d) in st.v.statuses.iter().enumerate() {
                                if ui.selectable_label(st.set_status == Some(i), &d.item_name).clicked() {
                                    st.set_status = Some(i);
                                    act = ConfirmAct::SetStatus(i);
                                }
                            }
                        });
                    });
                    ui.add_space(8.0);
                    if b(ui, "Select Patient") {
                        act = ConfirmAct::Goto(None);
                    }
                    if b(ui, "See Chart") {
                        act = ConfirmAct::Goto(Some(Module::Chart));
                    }
                    if b(ui, "Send to Pinboard") {
                        act = ConfirmAct::Pinboard;
                    }
                    ui.add_space(8.0);
                    if b(ui, "Run Report") {
                        act = ConfirmAct::Report;
                    }
                    if b(ui, "Label Preview") {
                        act = ConfirmAct::Labels;
                    }
                    if b(ui, "Postcard Preview") {
                        act = ConfirmAct::Postcards;
                    }
                    if b(ui, "Print List") {
                        act = ConfirmAct::Print;
                    }
                    ui.add_space(8.0);
                    if b(ui, "E-Mail") {
                        act = ConfirmAct::Email;
                    }
                    ui.add_enabled(false, Button::new("Text").min_size(vec2(170.0, 24.0))).on_disabled_hover_text("Texting needs the online texting service, which is not built in this program.");
                });
            });
        });
        let mut goto: Option<(i64, Option<Module>)> = None;
        let mut pin: Vec<i64> = vec![];
        let mut edit: Option<(i64, i64)> = None;
        match act {
            ConfirmAct::None => {}
            ConfirmAct::Refresh => {
                st.selected.clear();
                if let Err(e) = s.confirm_list_fill(&mut st.v) {
                    st.notice = Some(e.0);
                }
            }
            ConfirmAct::Edit(i) => {
                if let Some(r) = st.v.rows.get(i) {
                    edit = Some((r.pat_num, r.apt_num));
                }
            }
            ConfirmAct::SetStatus(i) => {
                if !st.selected.is_empty() {
                    let nums: Vec<i64> = st.selected.iter().filter_map(|k| st.v.rows.get(*k)).map(|r| r.apt_num).collect();
                    let def = st.v.statuses[i].def_num;
                    let r = s.confirm_set_status(&nums, def).and_then(|_| s.confirm_list_fill(&mut st.v));
                    if let Err(e) = r {
                        st.notice = Some(e.0);
                    }
                    st.selected = st.v.rows.iter().enumerate().filter(|(_, r)| nums.contains(&r.apt_num)).map(|(k, _)| k).collect();
                }
                st.set_status = None;
            }
            ConfirmAct::Goto(m) => match st.selected.last().and_then(|i| st.v.rows.get(*i)) {
                None => st.notice = Some("Please select an appointment first.".into()),
                Some(r) => goto = Some((r.pat_num, m)),
            },
            ConfirmAct::Pinboard => {
                if st.selected.is_empty() {
                    st.notice = Some("Please select an appointment first.".into());
                } else {
                    pin = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.apt_num).collect();
                }
            }
            ConfirmAct::Report => {
                if let Err(e) = s.require(cd_model::EnumPermType::UserQuery) {
                    st.notice = Some(e.0);
                } else if st.v.rows.is_empty() {
                    st.notice = Some("There are no appointments in the list.  Must have at least one to run report.".into());
                } else {
                    let apt_nums: Vec<i64> = if st.selected.is_empty() {
                        st.v.rows.iter().map(|r| r.apt_num).collect()
                    } else {
                        st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.apt_num).collect()
                    };
                    st.report = Some(RpConfirm {
                        apt_nums,
                        sel1: vec![true; cd_core::appt_lists::RP_CONFIRM_FIELDS1.len()],
                        sel2: vec![false; cd_core::appt_lists::RP_CONFIRM_FIELDS2.len()],
                        result: None,
                    });
                }
            }
            ConfirmAct::Labels | ConfirmAct::Postcards => {
                let postcards = act == ConfirmAct::Postcards;
                if st.v.rows.is_empty() {
                    st.notice = Some("There are no appointments in the list.  Must have at least one to print.".into());
                } else {
                    if st.selected.is_empty() {
                        st.selected = if postcards { Session::confirm_postcard_pick(&st.v) } else { (0..st.v.rows.len()).collect() };
                    }
                    let nums: Vec<i64> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.apt_num).collect();
                    if nums.is_empty() {
                        st.notice = Some("No postcards necessary because contact method is not set to Mail for anyone in the list.".into());
                    } else {
                        let group = st.v.filter.group_families;
                        let r = (|| -> Result<(), String> {
                            let addr: Vec<ConfirmAddr> = s.confirm_addr_table(&nums, group).map_err(|e| e.0)?;
                            if postcards {
                                let (doc, paper, landscape) = s.confirm_postcards(&addr, group).map_err(|e| e.0)?;
                                let out = print_doc(s, &doc, 7, "Confirmation list postcards printed", super::printing::Paper { size: Some(paper), landscape })?;
                                if out == super::printing::Outcome::Printed {
                                    s.confirm_postcard_commlogs(&addr).map_err(|e| e.0)?;
                                }
                            } else {
                                let doc = Session::confirm_labels(&addr, group);
                                print_doc(s, &doc, 6, "Confirmation list labels printed", super::printing::Paper { size: Some((850, 1100)), landscape: false })?;
                            }
                            Ok(())
                        })();
                        if let Err(e) = r {
                            st.notice = Some(e);
                        }
                    }
                }
            }
            ConfirmAct::Print => {
                let doc = Session::confirm_list_print_doc(&st.v);
                if let Err(e) = print_doc(s, &doc, 0, "Confirmation list printed", super::printing::Paper { size: None, landscape: true }) {
                    st.notice = Some(e);
                }
            }
            ConfirmAct::Email => {
                if let Err(e) = s.confirm_email_check(&st.v, &st.selected) {
                    st.notice = Some(e.0);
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
            self.appt_lists.confirm = None;
        }
        if let Some((p, m)) = goto {
            self.select_patient_num(p)?;
            if let Some(m) = m {
                self.switch_module(m)?;
            }
        }
        if !pin.is_empty() {
            for n in pin {
                self.add_to_pinboard(n)?;
            }
            self.schedule.date = self.session.today();
            self.switch_module(Module::Appointments)?;
        }
        Ok(())
    }

    fn asap_list_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if let Some(st) = &mut self.appt_lists.asap {
            if st.editing.is_some() {
                if self.appt_edit.is_some() {
                    return Ok(());
                }
                st.editing = None;
                if let Err(e) = self.session.asap_fill(&mut st.v) {
                    st.notice = Some(e.0);
                }
            }
        }
        let Some(st) = &mut self.appt_lists.asap else { return Ok(()) };
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("asap_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if st.ask_remove {
            let mut ans = None;
            let text = if st.tab == 0 { "Change priority to normal for all selected appointments?" } else { "Change priority to normal for all selected recalls?" };
            egui::Modal::new(egui::Id::unique("asap_ask")).show(ctx, |ui| {
                ui.label(text);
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
            st.ask_remove = false;
            if yes {
                let r = if st.tab == 0 {
                    let nums: Vec<i64> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.appt.apt_num).collect();
                    s.asap_remove_appts(&nums).and_then(|_| s.asap_fill(&mut st.v))
                } else {
                    let nums: Vec<i64> = st.selected_recalls.iter().filter_map(|i| st.v.recalls.get(*i)).map(|r| r.0).collect();
                    s.asap_remove_recalls(&nums).and_then(|_| s.asap_fill_recalls(&mut st.v))
                };
                st.selected.clear();
                st.selected_recalls.clear();
                if let Err(e) = r {
                    st.notice = Some(e.0);
                }
            }
            return Ok(());
        }
        let mut open = true;
        let mut act = AsapAct::None;
        egui::Window::new("ASAP List").id(egui::Id::unique("asap_window")).default_size([980.0, 600.0]).open(&mut open).show(ctx, |ui| {
            let f = &mut st.v.filter;
            ui.horizontal_wrapped(|ui| {
                ui.label("Provider");
                let pname = if f.prov_num == 0 { "All".to_string() } else { st.v.providers.iter().find(|p| p.0 == f.prov_num).map(|p| p.1.clone()).unwrap_or_default() };
                ComboBox::from_id_salt("asap_prov").width(170.0).selected_text(pname).show_ui(ui, |ui| {
                    if ui.selectable_value(&mut f.prov_num, 0, "All").clicked() {
                        act = AsapAct::Fill;
                    }
                    for (n, d) in &st.v.providers {
                        if ui.selectable_value(&mut f.prov_num, *n, d).clicked() {
                            act = AsapAct::Fill;
                        }
                    }
                });
                if let Some(sites) = &st.v.sites {
                    ui.label("Site");
                    let sname = if f.site_num == 0 { "All".to_string() } else { sites.iter().find(|x| x.0 == f.site_num).map(|x| x.1.clone()).unwrap_or_default() };
                    ComboBox::from_id_salt("asap_site").selected_text(sname).show_ui(ui, |ui| {
                        if ui.selectable_value(&mut f.site_num, 0, "All").clicked() {
                            act = AsapAct::Fill;
                        }
                        for (n, d) in sites {
                            if ui.selectable_value(&mut f.site_num, *n, d).clicked() {
                                act = AsapAct::Fill;
                            }
                        }
                    });
                }
                if let Some(list) = &st.v.clinics {
                    ui.label("Clinic");
                    let cname = match f.clinic {
                        None => "All".to_string(),
                        Some(c) => list.iter().find(|x| x.0 == c).map(|x| x.1.clone()).unwrap_or_default(),
                    };
                    ComboBox::from_id_salt("asap_clinic").width(130.0).selected_text(cname).show_ui(ui, |ui| {
                        if st.v.clinic_all_allowed && ui.selectable_value(&mut f.clinic, None, "All").clicked() {
                            act = AsapAct::Fill;
                        }
                        for (n, a) in list {
                            if ui.selectable_value(&mut f.clinic, Some(*n), a).clicked() {
                                act = AsapAct::Fill;
                            }
                        }
                    });
                }
                ui.label("Code Range");
                ui.add(TextEdit::singleline(&mut f.code_start).desired_width(60.0));
                ui.label("to");
                ui.add(TextEdit::singleline(&mut f.code_end).desired_width(60.0));
                if ui.button("Refresh").clicked() {
                    act = AsapAct::Fill;
                }
            });
            ui.horizontal(|ui| {
                if ui.selectable_label(st.tab == 0, "Appointments").clicked() && st.tab != 0 {
                    st.tab = 0;
                    act = AsapAct::Fill;
                }
                if ui.selectable_label(st.tab == 1, "Recalls").clicked() && st.tab != 1 {
                    st.tab = 1;
                    act = AsapAct::Fill;
                }
            });
            let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
            if st.tab == 0 {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Apt Status");
                    let text = if f.statuses.is_empty() { "All".to_string() } else { f.statuses.iter().map(|x| ASAP_STATUSES.iter().find(|y| y.0 == *x).map_or("", |y| y.1)).collect::<Vec<_>>().join(", ") };
                    ComboBox::from_id_salt("asap_status").width(170.0).selected_text(text).show_ui(ui, |ui| {
                        if ui.selectable_label(f.statuses.is_empty(), "All").clicked() {
                            f.statuses.clear();
                            act = AsapAct::Fill;
                        }
                        for (st_, name) in ASAP_STATUSES {
                            let on = f.statuses.contains(&st_);
                            if ui.selectable_label(on, name).clicked() {
                                if on {
                                    f.statuses.retain(|x| *x != st_);
                                } else {
                                    f.statuses.push(st_);
                                }
                                act = AsapAct::Fill;
                            }
                        }
                    });
                    ui.label("Show");
                    ComboBox::from_id_salt("asap_show").selected_text(ASAP_SHOW[f.show]).show_ui(ui, |ui| {
                        for (i, n) in ASAP_SHOW.iter().enumerate() {
                            if ui.selectable_value(&mut f.show, i, *n).clicked() {
                                act = AsapAct::Fill;
                            }
                        }
                    });
                    if ui.button("Remove").on_hover_text("Change priority to normal").clicked() {
                        act = AsapAct::Remove;
                    }
                    if ui.button("Send to Pinboard").clicked() {
                        act = AsapAct::Pinboard;
                    }
                    ui.add_enabled(false, Button::new("Text")).on_disabled_hover_text("Texting needs the online texting service, which is not built in this program.");
                    ui.add_enabled(false, Button::new("Web Sched")).on_disabled_hover_text("Web Sched ASAP needs the online service, which is not built in this program.");
                });
                let mut g = Grid::new("ASAP List", &ASAP_COLUMNS);
                for r in &st.v.rows {
                    g.add(cells(r.cells.clone()));
                }
                let sel = st.selected.clone();
                let r = widgets::grid_with(ui, "asap_rows", &g, |i| sel.contains(&i));
                if let Some(i) = r.double_clicked {
                    act = AsapAct::Edit(i);
                } else if let Some(i) = r.clicked {
                    multi_click(&mut st.selected, i, ctrl);
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Date Due");
                    ui.add(TextEdit::singleline(&mut f.date_start).desired_width(85.0));
                    ui.label("to");
                    ui.add(TextEdit::singleline(&mut f.date_end).desired_width(85.0));
                    ui.label("Reminders");
                    let rn = ["All", "0", "1", "2", "3", "4", "5", "6+"];
                    ComboBox::from_id_salt("asap_rem").width(50.0).selected_text(rn[f.reminders]).show_ui(ui, |ui| {
                        for (i, n) in rn.iter().enumerate() {
                            if ui.selectable_value(&mut f.reminders, i, *n).clicked() {
                                act = AsapAct::Fill;
                            }
                        }
                    });
                    if ui.checkbox(&mut f.group_families, "Group Families").changed() {
                        act = AsapAct::Fill;
                    }
                    if ui.button("Remove").on_hover_text("Change priority to normal").clicked() {
                        act = AsapAct::Remove;
                    }
                    if ui.button("Make Appointment").clicked() {
                        act = AsapAct::MakeAppt;
                    }
                });
                let cols: Vec<(&str, f32)> = st.v.recall_fields.iter().map(|(_, h, w)| (h.as_str(), *w as f32)).collect();
                let mut g = Grid::new("", &cols);
                for r in &st.v.recalls {
                    g.add(cells(r.2.clone()));
                }
                let sel = st.selected_recalls.clone();
                let r = widgets::grid_with(ui, "asap_recalls", &g, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    multi_click(&mut st.selected_recalls, i, ctrl);
                }
            }
        });
        let mut edit: Option<(i64, i64)> = None;
        let mut pinned: Vec<(i64, i64)> = vec![];
        match act {
            AsapAct::None => {}
            AsapAct::Fill => {
                let r = if st.tab == 0 { s.asap_fill(&mut st.v) } else { s.asap_fill_recalls(&mut st.v) };
                if let Err(e) = r {
                    st.notice = Some(e.0);
                }
                st.selected.retain(|i| *i < st.v.rows.len());
                st.selected_recalls.retain(|i| *i < st.v.recalls.len());
            }
            AsapAct::Edit(i) => {
                if let Some(r) = st.v.rows.get(i) {
                    edit = Some((r.appt.pat_num, r.appt.apt_num));
                }
            }
            AsapAct::Remove => {
                if st.tab == 0 {
                    if let Err(e) = s.require(cd_model::EnumPermType::AppointmentEdit) {
                        st.notice = Some(e.0);
                    } else if !st.selected.is_empty() {
                        st.ask_remove = true;
                    } else {
                        let _ = s.asap_fill(&mut st.v);
                    }
                } else if !st.selected_recalls.is_empty() {
                    st.ask_remove = true;
                }
            }
            AsapAct::Pinboard => {
                let nums: Vec<i64> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.appt.apt_num).collect();
                match s.asap_pinboard(&nums) {
                    Err(e) => st.notice = Some(e.0),
                    Ok((list, msg)) => {
                        if let Some(m) = msg {
                            st.notice = Some(m);
                        }
                        pinned = list.into_iter().map(|n| (n, 0)).collect();
                    }
                }
            }
            AsapAct::MakeAppt => {
                let nums: Vec<i64> = st.selected_recalls.iter().filter_map(|i| st.v.recalls.get(*i)).map(|r| r.0).collect();
                match s.asap_make_appointments(&nums) {
                    Err(e) => st.notice = Some(e.0),
                    Ok(list) => {
                        pinned = list;
                        let _ = s.asap_fill_recalls(&mut st.v);
                        st.selected_recalls.clear();
                    }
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
            self.appt_lists.asap = None;
        }
        if !pinned.is_empty() {
            let pat = pinned.iter().map(|p| p.1).rfind(|p| *p != 0);
            for (n, _) in pinned {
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

    fn field_defs_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.appt_lists.field_defs else { return Ok(()) };
        let s = &mut self.session;
        if let Some(e) = &mut st.edit {
            if let Some(m) = e.notice.clone() {
                egui::Modal::new(egui::Id::unique("afd_notice")).show(ctx, |ui| {
                    ui.set_max_width(440.0);
                    ui.label(&m);
                    if ui.button("OK").clicked() {
                        e.notice = None;
                    }
                });
                return Ok(());
            }
            let mut done: Option<u8> = None;
            egui::Modal::new(egui::Id::unique("afd_edit")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new("Edit Appointment Field Def").strong());
                egui::Grid::new("afd_edit_fields").num_columns(2).show(ui, |ui| {
                    ui.label("Field Name");
                    ui.add(TextEdit::singleline(&mut e.name).desired_width(220.0));
                    ui.end_row();
                    ui.label("Field Type");
                    ComboBox::from_id_salt("afd_type").selected_text(if e.field_type == ApptFieldType::PickList { "PickList" } else { "Text" }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.field_type, ApptFieldType::Text, "Text");
                        ui.selectable_value(&mut e.field_type, ApptFieldType::PickList, "PickList");
                    });
                    ui.end_row();
                });
                if e.field_type == ApptFieldType::PickList {
                    ui.label("One Per Line");
                    ui.add(TextEdit::multiline(&mut e.pick_list).desired_width(360.0).desired_rows(6));
                }
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked() {
                        done = Some(2);
                    }
                    if ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked() {
                        done = Some(1);
                    }
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        done = Some(0);
                    }
                });
            });
            match done {
                Some(1) => {
                    let is_new = e.index.is_none();
                    let old = e.def.field_name.clone();
                    let (name, ty, pick) = (e.name.clone(), e.field_type, e.pick_list.replace("\r\n", "\n").replace('\n', "\r\n"));
                    match s.appt_field_def_save(&mut e.def, is_new, &old, &name, ty, &pick) {
                        Err(err) => e.notice = Some(err.0),
                        Ok(()) => {
                            let def = e.def.clone();
                            match e.index {
                                None => st.v.defs.push(def),
                                Some(i) => st.v.defs[i] = def,
                            }
                            st.edit = None;
                            if let Err(err) = s.appt_field_defs_fill(&mut st.v) {
                                self.appt_lists.notice = Some(err.0);
                            }
                        }
                    }
                }
                Some(2) => match e.index {
                    None => st.edit = None,
                    Some(i) => match s.appt_field_def_delete(&e.def) {
                        Err(err) => e.notice = Some(err.0),
                        Ok(()) => {
                            st.v.defs.remove(i);
                            st.edit = None;
                            st.sel = None;
                            if let Err(err) = s.appt_field_defs_fill(&mut st.v) {
                                self.appt_lists.notice = Some(err.0);
                            }
                        }
                    },
                },
                Some(_) => st.edit = None,
                None => {}
            }
            return Ok(());
        }
        let mut open = true;
        let mut act = 0u8;
        egui::Window::new("Appointment Field Defs").id(egui::Id::unique("afd_window")).default_size([360.0, 420.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                let mut g = Grid::new("", &[("", 220.0)]);
                for (i, d) in st.v.defs.iter().enumerate() {
                    g.add(cells([if st.v.hidden[i] { format!("{} (Hidden)", d.field_name) } else { d.field_name.clone() }]));
                }
                ui.vertical(|ui| {
                    ui.set_width(230.0);
                    let r = widgets::grid(ui, "afd_list", &g, st.sel);
                    if let Some(i) = r.double_clicked {
                        st.sel = Some(i);
                        act = 4;
                    } else if let Some(i) = r.clicked {
                        st.sel = Some(i);
                    }
                });
                ui.vertical(|ui| {
                    if ui.add(Button::new("Up").min_size(vec2(75.0, 24.0))).clicked() {
                        act = 1;
                    }
                    if ui.add(Button::new("Down").min_size(vec2(75.0, 24.0))).clicked() {
                        act = 2;
                    }
                    ui.add_space(20.0);
                    if ui.add(Button::new("Add").min_size(vec2(75.0, 24.0))).clicked() {
                        act = 3;
                    }
                    ui.add_enabled(false, Button::new("Setup").min_size(vec2(75.0, 24.0))).on_disabled_hover_text(format!("Hiding fields by location (FormFieldDefLink). {NOT_BUILT}"));
                });
            });
        });
        match act {
            1 | 2 => match s.appt_field_defs_move(&mut st.v, st.sel, act == 1) {
                Ok(i) => st.sel = i,
                Err(e) => self.appt_lists.notice = Some(e.0),
            },
            3 => {
                let def = ApptFieldDef { item_order: st.v.defs.len() as i32, ..Default::default() };
                st.edit = Some(FieldDefEdit { index: None, name: String::new(), field_type: ApptFieldType::Text, pick_list: String::new(), def, notice: None });
            }
            4 => {
                if let Some(i) = st.sel {
                    let def = st.v.defs[i].clone();
                    st.edit = Some(FieldDefEdit { index: Some(i), name: def.field_name.clone(), field_type: def.field_type, pick_list: def.pick_list.clone(), def, notice: None });
                }
            }
            _ => {}
        }
        if !open {
            let st = self.appt_lists.field_defs.take().unwrap();
            if let Err(e) = self.session.appt_field_defs_close(&st.v) {
                self.appt_lists.notice = Some(e.0);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ConfirmAct {
    None,
    Refresh,
    Edit(usize),
    SetStatus(usize),
    Goto(Option<Module>),
    Pinboard,
    Report,
    Labels,
    Postcards,
    Print,
    Email,
}

#[derive(Clone, Copy, PartialEq)]
enum AsapAct {
    None,
    Fill,
    Edit(usize),
    Remove,
    Pinboard,
    MakeAppt,
}

#[cfg(test)]
#[path = "appt_lists_test.rs"]
mod appt_lists_test;
