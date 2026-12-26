//! Lists > Recall: the recall list (filters, sort, the display fields' grid with family members in red, Set Status,
//! Commlog, Go To Family / Account, editing a recall with its commlog), Recently Contacted and the undo tool.
//! Printing, e-mail, texting, Web Sched and scheduling the recall appointments are greyed out.
use super::shell::{Main, Module};
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, colors, Grid};
use cd_core::recall_edit::RecallEdit;
use cd_core::recall_list::{CommlogDraft, RecallListView, SHOW_REMINDERS, SORTS};
use cd_core::Session;
use cd_model::Recall;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};


#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Recalls,
    Recent,
    React,
}

/// The undo tool.
#[derive(Default)]
struct Undo {
    date: String,
    /// The questions after OK: 1 the week question, 2 "Delete all n commlog entries?".
    step: u8,
}

pub(super) struct RecallListState {
    pub(super) v: RecallListView,
    tab: Tab,
    /// Rows chosen (indexes into v.rows).
    pub(super) selected: Vec<usize>,
    /// The commlog window, and whether it follows an edit.
    pub(super) commlog: Option<CommlogDraft>,
    /// The Edit Recall window, with the recall as it was.
    edit: Option<(RecallEdit, Recall)>,
    undo: Option<Undo>,
    pub(super) notice: Option<String>,
    /// Postcards or labels: the question being asked (preview first, then whether they printed correctly).
    pub(super) mail: Option<Mail>,
    /// Run Report (FormRpRecall): the two field lists' selections, then its result in the older query window.
    pub(super) report: Option<RpRecall>,
    /// The Reactivations tab, once chosen.
    pub(super) react: Option<Box<super::recall_react::ReactTab>>,
    /// The Communication Item window for `commlog`, and whether the draft came from the Reactivations tab.
    pub(super) comm_win: Option<Box<super::commlog_edit::CommWin>>,
    pub(super) comm_react: bool,
}

/// FormRpRecall: the recalls it reports on, the two field lists' selections, and the result window once OK runs.
pub(super) struct RpRecall {
    recalls: Vec<i64>,
    pub(super) sel1: Vec<bool>,
    pub(super) sel2: Vec<bool>,
    result: Option<super::reports_raw::OldWindow>,
}

/// Postcards (true) or labels (false), and where in 24.3's two questions the flow is.
pub(super) struct Mail {
    pub(super) postcards: bool,
    /// 0: "Preview ... for all of the selected patients?" (OK/Cancel); 1: the after-print question (Yes/No).
    pub(super) step: u8,
    pub(super) question: String,
}

impl Main {
    pub(super) fn open_recall_list(&mut self) -> Outcome<()> {
        if self.recall_list.is_some() {
            return Ok(());
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let v = self.session.recall_list_open().map_err(|e| e.0)?;
        self.recall_list = Some(Box::new(RecallListState { v, tab: Tab::Recalls, selected: vec![], commlog: None, edit: None, undo: None, notice: None, mail: None, report: None, react: None, comm_win: None, comm_react: false }));
        Ok(())
    }

    pub(super) fn show_recall_list(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.recall_list else { return Ok(()) };
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("rl_notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        // Run Report: the field lists, then the result.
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
            egui::Modal::new(egui::Id::unique("rl_rp_recall")).show(ctx, |ui| {
                ui.label(RichText::new("Recall Report").strong());
                ui.horizontal_top(|ui| {
                    for (list, names) in [(&mut r.sel1, cd_core::recall_print::RP_RECALL_FIELDS1), (&mut r.sel2, cd_core::recall_print::RP_RECALL_FIELDS2)] {
                        egui::ScrollArea::vertical().id_salt(names[0]).max_height(380.0).show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(160.0);
                                for (i, n) in names.iter().enumerate() {
                                    let mut on = list[i];
                                    if ui.selectable_label(on, *n).clicked() {
                                        on = !on;
                                        list[i] = on;
                                    }
                                }
                            });
                        });
                    }
                });
                let sql = cd_core::recall_print::rp_recall_sql(&r.sel1, &r.sel2, &r.recalls);
                ui.horizontal(|ui| {
                    ok = ui.add_enabled(sql.is_some(), Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
            if cancel {
                st.report = None;
            } else if ok {
                if let Some(sql) = cd_core::recall_print::rp_recall_sql(&r.sel1, &r.sel2, &r.recalls) {
                    match super::reports_raw::OldWindow::submit(s, &sql) {
                        Ok(w) => r.result = Some(w),
                        Err(e) => {
                            st.report = None;
                            st.notice = Some(e);
                        }
                    }
                }
            }
            return Ok(());
        }
        // Postcards and labels: 24.3's questions.
        if let Some(m) = &st.mail {
            let (q, step, postcards) = (m.question.clone(), m.step, m.postcards);
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("rl_mail")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&q);
                ui.horizontal(|ui| {
                    let (yes, no) = if step == 0 { ("OK", "Cancel") } else { ("Yes", "No") };
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(yes) = answer else { return Ok(()) };
            st.mail = None;
            if step == 0 {
                if yes {
                    mail_print(s, st, postcards);
                }
            } else {
                if yes {
                    let rows: Vec<cd_core::recall_list::RecallListRow> = st.selected.iter().filter_map(|i| st.v.rows.get(*i).cloned()).collect();
                    if let Err(e) = s.recall_process_comms(&rows) {
                        st.notice = Some(e.0);
                    }
                }
                if let Err(e) = s.recall_list_fill(&mut st.v) {
                    st.notice = Some(e.0);
                }
                st.selected.clear();
            }
            return Ok(());
        }
        // The commlog window (FrmCommItem for the commlog the list made), then CommCreate's copies for the other patients
        // chosen; the grid is read again whether saved or not.
        if let Some(d) = &mut st.commlog {
            if st.comm_win.is_none() {
                match super::commlog_edit::CommWin::open(s, d.commlog.clone(), true) {
                    Ok(w) => st.comm_win = Some(Box::new(w)),
                    Err(e) => {
                        st.commlog = None;
                        st.notice = Some(e);
                        return Ok(());
                    }
                }
            }
            let w = st.comm_win.as_mut().unwrap();
            let Some(closed) = super::commlog_edit::show(ctx, s, w) else { return Ok(()) };
            let mut d = st.commlog.take().unwrap();
            st.comm_win = None;
            let mut r = Ok(());
            if let super::commlog_edit::CommClosed::Saved(c) = closed {
                d.commlog = c;
                r = s.react_commlog_copies(&d);
            }
            if st.comm_react {
                st.comm_react = false;
                if let Some(t) = &mut st.react {
                    if let Some(m) = t.fill(s) {
                        st.notice = Some(m);
                    }
                }
            } else {
                r = r.and_then(|_| s.recall_list_fill(&mut st.v));
                st.selected.retain(|i| *i < st.v.rows.len());
            }
            if let Err(e) = r {
                st.notice = Some(e.0);
            }
            return Ok(());
        }
        // Edit Reactivation.
        if let Some(t) = &mut st.react {
            if t.edit.is_some() {
                match super::recall_react::show_edit(ctx, s, t) {
                    super::recall_react::ReactOut::Commlog(d) => {
                        st.commlog = Some(d);
                        st.comm_react = true;
                    }
                    super::recall_react::ReactOut::Notice(m) => st.notice = Some(m),
                    _ => {}
                }
                return Ok(());
            }
        }
        // The undo tool.
        if let Some(u) = &mut st.undo {
            let mut close = false;
            let mut run = false;
            egui::Modal::new(egui::Id::unique("rl_undo")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new("Recall List Undo").strong());
                ui.label("Deletes the recall commlog entries made on a day, for example by printing postcards by mistake.");
                ui.horizontal(|ui| {
                    ui.label("Date");
                    ui.add(TextEdit::singleline(&mut u.date).desired_width(100.0));
                });
                let count = cd_core::format::parse_short_date(&u.date).and_then(|d| s.recall_undo_count(d).ok());
                ui.label(format!("Commlog entries: {}", count.map_or(String::new(), |c| c.to_string())));
                match u.step {
                    1 => {
                        ui.colored_label(egui::Color32::DARK_RED, "Date is from more than one week ago.  Continue anyway?");
                    }
                    2 => {
                        ui.colored_label(egui::Color32::DARK_RED, format!("Delete all {} commlog entries?", count.unwrap_or(0)));
                    }
                    _ => {}
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        run = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
            if run {
                match s.recall_undo_check(&u.date.clone()) {
                    Err(e) => st.notice = Some(e.0),
                    Ok((d, old)) => {
                        if u.step == 0 && old {
                            u.step = 1;
                        } else if u.step < 2 {
                            u.step = 2;
                        } else {
                            match s.recall_undo(d) {
                                Ok(()) => {
                                    st.undo = None;
                                    st.notice = Some("Done".into());
                                    let _ = s.recall_list_fill(&mut st.v);
                                    st.selected.clear();
                                }
                                Err(e) => st.notice = Some(e.0),
                            }
                        }
                    }
                }
            } else if close {
                st.undo = None;
            }
            return Ok(());
        }
        // The Edit Recall window opened from the list.
        if let Some((e, old)) = &mut st.edit {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            let mut dis_changed = false;
            egui::Window::new("Edit Recall").id(egui::Id::unique("rl_recall_edit")).default_size([460.0, 520.0]).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("rl_recall_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Type");
                    ui.label(e.type_index.and_then(|i| e.types.get(i)).map(|t| t.description.clone()).unwrap_or_default());
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.asap, "ASAP");
                    ui.end_row();
                    ui.label("");
                    dis_changed = ui.checkbox(&mut e.disabled, "Disabled").changed();
                    ui.end_row();
                    ui.label("Disable Until Balance Below");
                    ui.add(TextEdit::singleline(&mut e.balance).desired_width(80.0));
                    ui.end_row();
                    ui.label("Disable Until Date");
                    ui.add(TextEdit::singleline(&mut e.disable_date).desired_width(100.0));
                    ui.end_row();
                    ui.label("Previous Date");
                    ui.label(&e.date_previous);
                    ui.end_row();
                    ui.label("Calculated Due Date");
                    ui.label(&e.date_due_calc);
                    ui.end_row();
                    ui.label("Actual Due Date");
                    ui.add_enabled(!e.disabled, TextEdit::singleline(&mut e.date_due).desired_width(100.0));
                    ui.end_row();
                    ui.label("Scheduled Date");
                    ui.label(&e.date_scheduled);
                    ui.end_row();
                    ui.label("Recall Interval");
                    ui.horizontal(|ui| {
                        for (label, f) in [("Years", &mut e.years), ("Months", &mut e.months), ("Weeks", &mut e.weeks), ("Days", &mut e.days)] {
                            ui.add(TextEdit::singleline(f).desired_width(32.0));
                            ui.label(label);
                        }
                    });
                    ui.end_row();
                    ui.label("Time Pattern Override");
                    ui.add(TextEdit::singleline(&mut e.pattern).desired_width(200.0));
                    ui.end_row();
                    ui.label("Status");
                    let name = if e.status_index == 0 { "None".to_string() } else { e.statuses[e.status_index - 1].item_name.clone() };
                    ComboBox::from_id_salt("rl_edit_status").selected_text(name).show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.status_index, 0, "None");
                        for (i, d) in e.statuses.iter().enumerate() {
                            ui.selectable_value(&mut e.status_index, i + 1, &d.item_name);
                        }
                    });
                    ui.end_row();
                    ui.label("Note");
                    super::spell::note(ui, &mut e.note, |t| t.desired_width(280.0).desired_rows(3));
                    ui.end_row();
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                    });
                });
            });
            if dis_changed {
                Session::recall_edit_disabled(e);
            }
            if save {
                match s.recall_edit_save(e) {
                    Ok(()) => {
                        let (old, new) = (old.clone(), e.recall.clone());
                        st.edit = None;
                        match s.recall_list_after_edit(&old, &new) {
                            Ok(Some(d)) => st.commlog = Some(d),
                            Ok(None) => {
                                let _ = s.recall_list_fill(&mut st.v);
                            }
                            Err(err) => st.notice = Some(err.0),
                        }
                        // The patient's rows chosen again.
                        st.selected = st.v.rows.iter().enumerate().filter(|(_, r)| r.pat_num == new.pat_num).map(|(i, _)| i).collect();
                    }
                    Err(err) => st.notice = Some(err.0),
                }
            } else if !open || cancel {
                st.edit = None;
            }
            return Ok(());
        }
        let mut open = true;
        let mut act = Act::None;
        let mut react_out = super::recall_react::ReactOut::None;
        egui::Window::new("Recall List").id(egui::Id::unique("recall_list")).default_size([1180.0, 700.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.selectable_label(st.tab == Tab::Recalls, RichText::new("Recalls").strong()).clicked() {
                    st.tab = Tab::Recalls;
                    st.selected.clear();
                }
                if ui.selectable_label(st.tab == Tab::Recent, RichText::new("Recently Contacted").strong()).clicked() && st.tab != Tab::Recent {
                    st.tab = Tab::Recent;
                    st.selected.clear();
                    act = Act::FillRecent;
                }
                if st.v.show_reactivations && ui.selectable_label(st.tab == Tab::React, RichText::new("Reactivations").strong()).clicked() && st.tab != Tab::React {
                    st.tab = Tab::React;
                    act = Act::OpenReact;
                }
            });
            ui.separator();
            if st.tab == Tab::React {
                if let Some(t) = &mut st.react {
                    react_out = super::recall_react::show_tab(ui, s, t);
                }
                return;
            }
            if st.tab == Tab::Recent {
                ui.horizontal(|ui| {
                    ui.label("Date Sent From");
                    ui.add(TextEdit::singleline(&mut st.v.remind_from).desired_width(90.0));
                    ui.label("To");
                    ui.add(TextEdit::singleline(&mut st.v.remind_to).desired_width(90.0));
                    if ui.button("Refresh").clicked() {
                        act = Act::FillRecent;
                    }
                });
                let mut g = Grid::new("", &[("Date Time Sent", 140.0), ("Patient", 200.0), ("Reminder Type", 180.0), ("Age", 50.0), ("Due Date", 100.0), ("Recall Type", 130.0), ("Recall Status", 130.0)]);
                for r in &st.v.recent {
                    g.add(cells(r.cells.clone()));
                }
                let sel = st.selected.clone();
                let r = widgets::grid_with(ui, "rl_recent", &g, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    st.selected = vec![i];
                }
                return;
            }
            // Filters.
            let f = &mut st.v.filter;
            ui.horizontal_wrapped(|ui| {
                ui.label("Due Dates");
                ui.add(TextEdit::singleline(&mut f.date_from).desired_width(85.0));
                ui.label("to");
                ui.add(TextEdit::singleline(&mut f.date_to).desired_width(85.0));
                ui.separator();
                ui.label("Provider");
                let pname = if f.prov_num == 0 { "All".to_string() } else { st.v.providers.iter().find(|p| p.0 == f.prov_num).map(|p| p.1.clone()).unwrap_or_default() };
                ComboBox::from_id_salt("rl_prov").width(170.0).selected_text(pname).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.prov_num, 0, "All");
                    for (n, d) in &st.v.providers {
                        ui.selectable_value(&mut f.prov_num, *n, d);
                    }
                });
                // comboClinicRecalls (clinics on).
                if let Some(list) = &st.v.clinics {
                    ui.label("Clinic");
                    let cname = match f.clinic {
                        None => "All".to_string(),
                        Some(c) => list.iter().find(|x| x.0 == c).map(|x| x.1.clone()).unwrap_or_default(),
                    };
                    ComboBox::from_id_salt("rl_clinic").width(130.0).selected_text(cname).show_ui(ui, |ui| {
                        if st.v.clinic_all_allowed {
                            ui.selectable_value(&mut f.clinic, None, "All");
                        }
                        for (n, a) in list {
                            ui.selectable_value(&mut f.clinic, Some(*n), a);
                        }
                    });
                }
                if st.v.show_sites {
                    ui.label("Site");
                    let sname = if f.site_num == 0 { "All".to_string() } else { st.v.sites.iter().find(|p| p.0 == f.site_num).map(|p| p.1.clone()).unwrap_or_default() };
                    ComboBox::from_id_salt("rl_site").selected_text(sname).show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.site_num, 0, "All");
                        for (n, d) in &st.v.sites {
                            ui.selectable_value(&mut f.site_num, *n, d);
                        }
                    });
                }
                ui.label("Sort");
                ComboBox::from_id_salt("rl_sort").selected_text(SORTS[f.sort]).show_ui(ui, |ui| {
                    for (i, n) in SORTS.iter().enumerate() {
                        ui.selectable_value(&mut f.sort, i, *n);
                    }
                });
                ui.label("Show Reminders");
                let shown = if f.show_reminders == 0 { "All" } else { SHOW_REMINDERS[f.show_reminders - 1] };
                ComboBox::from_id_salt("rl_show").width(50.0).selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.show_reminders, 0, "All");
                    for (i, n) in SHOW_REMINDERS.iter().enumerate() {
                        ui.selectable_value(&mut f.show_reminders, i + 1, *n);
                    }
                });
                ui.label("Recall Types");
                let tname = if f.recall_types.is_empty() { "All".to_string() } else { format!("{} chosen", f.recall_types.len()) };
                ComboBox::from_id_salt("rl_types").selected_text(tname).show_ui(ui, |ui| {
                    if ui.selectable_label(f.recall_types.is_empty(), "All").clicked() {
                        f.recall_types.clear();
                    }
                    for t in &st.v.recall_types {
                        let on = f.recall_types.contains(&t.recall_type_num);
                        if ui.selectable_label(on, &t.description).clicked() {
                            if on {
                                f.recall_types.retain(|x| *x != t.recall_type_num);
                            } else {
                                f.recall_types.push(t.recall_type_num);
                            }
                        }
                    }
                });
                if ui.checkbox(&mut f.group_families, "Group Families").changed() {
                    act = Act::Fill;
                }
                ui.checkbox(&mut f.include_reminded, "Include Reminded");
                if ui.checkbox(&mut f.show_conflicting, "Show Conflicting Types").changed() {
                    act = Act::Fill;
                }
                if ui.button("Refresh").clicked() {
                    act = Act::Refresh;
                }
            });
            let cols: Vec<(&str, f32)> = st.v.fields.iter().map(|(_, h, w)| (h.as_str(), *w as f32)).collect();
            let mut g = Grid::new("", &cols);
            let red = st.v.family_red(&st.selected);
            for (i, r) in st.v.rows.iter().enumerate() {
                let row = g.add(cells(r.cells.clone()));
                if red[i] {
                    row.text_color = Some(colors::RED);
                }
            }
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 200.0, ui.available_height() - 24.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = st.selected.clone();
                let r = widgets::grid_with(&mut child, "rl_rows", &g, |i| sel.contains(&i));
                let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                if let Some(i) = r.double_clicked {
                    act = Act::Edit(i);
                } else if let Some(i) = r.clicked {
                    if ctrl {
                        if let Some(k) = st.selected.iter().position(|x| *x == i) {
                            st.selected.remove(k);
                        } else {
                            st.selected.push(i);
                        }
                    } else {
                        st.selected = vec![i];
                    }
                }
                ui.vertical(|ui| {
                    ui.set_width(190.0);
                    let off = |ui: &mut egui::Ui, label: &str, why: &str| {
                        ui.add_enabled(false, Button::new(label).min_size(vec2(180.0, 24.0))).on_disabled_hover_text(why);
                    };
                    ui.label(RichText::new("Set Status").strong());
                    let name = if st.v.set_status == 0 { "None".to_string() } else { st.v.statuses[st.v.set_status - 1].item_name.clone() };
                    ComboBox::from_id_salt("rl_set_status").width(180.0).selected_text(name).show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.v.set_status, 0, "None");
                        for (i, d) in st.v.statuses.iter().enumerate() {
                            ui.selectable_value(&mut st.v.set_status, i + 1, &d.item_name);
                        }
                    });
                    if ui.add(Button::new("Set Status").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::SetStatus;
                    }
                    if ui.add(Button::new("Commlog").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::Commlog;
                    }
                    ui.add_space(6.0);
                    if ui.add(Button::new("Go To Family").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::GoTo(Module::Family);
                    }
                    if ui.add(Button::new("Go To Account").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::GoTo(Module::Account);
                    }
                    ui.add_space(6.0);
                    if ui.add(Button::new("Sched Patient").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::Sched(false);
                    }
                    if ui.add(Button::new("Sched Family").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::Sched(true);
                    }
                    ui.add_space(6.0);
                    if ui.add(Button::new("Print List").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::PrintList;
                    }
                    if ui.add(Button::new("Run Report").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::Report;
                    }
                    if ui.add(Button::new("Labels").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::Mail(false);
                    }
                    if ui.add(Button::new("Single Labels").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::SingleLabels;
                    }
                    if ui.add(Button::new("Postcards").min_size(vec2(180.0, 24.0))).clicked() {
                        act = Act::Mail(true);
                    }
                    let live = "Sending needs a live e-mail, text or Web Sched connection, which is not built in this program.";
                    off(ui, "E-Mail", live);
                    off(ui, "Text", live);
                    off(ui, "Web Sched", live);
                    ui.add_space(6.0);
                    if ui.add(Button::new("Undo").min_size(vec2(180.0, 24.0))).on_hover_text("Delete the recall commlog entries made on a day").clicked() {
                        act = Act::Undo;
                    }
                });
            });
            ui.label(format!("Patient Count: {}", st.v.rows.len()));
        });
        let chosen_pats: Vec<i64> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.pat_num).collect();
        let one = |st: &mut RecallListState| -> Option<i64> {
            if st.selected.is_empty() {
                st.notice = Some(if st.v.rows.is_empty() { "There are no Patients in the table.  Must have at least one." } else { "Please select a patient first." }.into());
                None
            } else if st.selected.len() > 1 {
                st.notice = Some("Please select only one patient first.".into());
                None
            } else {
                st.v.rows.get(st.selected[0]).map(|r| r.pat_num)
            }
        };
        let mut goto: Option<(i64, Module)> = None;
        let mut pinned: Option<(Vec<i64>, chrono::NaiveDate, i64)> = None;
        let mut sched_react: Option<i64> = None;
        match std::mem::replace(&mut react_out, super::recall_react::ReactOut::None) {
            super::recall_react::ReactOut::None => {}
            super::recall_react::ReactOut::Commlog(d) => {
                st.commlog = Some(d);
                st.comm_react = true;
            }
            super::recall_react::ReactOut::GoTo(p, m) => goto = Some((p, m)),
            super::recall_react::ReactOut::Sched(p) => sched_react = Some(p),
            super::recall_react::ReactOut::Notice(m) => st.notice = Some(m),
        }
        match act {
            Act::None => {}
            Act::OpenReact => {
                if st.react.is_none() {
                    match super::recall_react::ReactTab::open(s) {
                        Ok((t, msg)) => {
                            st.react = Some(Box::new(t));
                            st.notice = msg;
                        }
                        Err(e) => st.notice = Some(e),
                    }
                } else if let Some(m) = st.react.as_mut().unwrap().fill(s) {
                    st.notice = Some(m);
                }
            }
            Act::Fill | Act::Refresh => {
                if act == Act::Refresh {
                    st.selected.clear();
                }
                let keep: Vec<i64> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.recall_num).collect();
                match s.recall_list_fill(&mut st.v) {
                    Ok(()) => st.selected = st.v.rows.iter().enumerate().filter(|(_, r)| keep.contains(&r.recall_num)).map(|(i, _)| i).collect(),
                    Err(e) => st.notice = Some(e.0),
                }
            }
            Act::FillRecent => {
                if let Err(e) = s.recall_list_recent(&mut st.v) {
                    st.notice = Some(e.0);
                }
            }
            Act::SetStatus => {
                let nums: Vec<i64> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.recall_num).collect();
                match s.recall_list_set_status(&mut st.v, &nums) {
                    Ok(d) => st.commlog = Some(d),
                    Err(e) => st.notice = Some(e.0),
                }
            }
            Act::Commlog => match s.recall_list_commlog(&st.v, &chosen_pats, false) {
                Ok(d) => st.commlog = Some(d),
                Err(e) => st.notice = Some(e.0),
            },
            Act::GoTo(m) => {
                if let Some(p) = one(st) {
                    goto = Some((p, m));
                }
            }
            Act::Edit(i) => {
                if let Some(r) = st.v.rows.get(i).cloned() {
                    match s.db.select_one::<Recall>(r.recall_num) {
                        Ok(Some(old)) => match s.recall_edit_open(r.pat_num, Some(r.recall_num)) {
                            Ok(e) => st.edit = Some((e, old)),
                            Err(e) => st.notice = Some(e.0),
                        },
                        _ => {
                            st.notice = Some("Recall for this patient has been removed.".into());
                            let _ = s.recall_list_fill(&mut st.v);
                            st.selected.clear();
                        }
                    }
                }
            }
            Act::Undo => st.undo = Some(Undo { date: cd_core::format::short_date_raw(s.today()), step: 0 }),
            Act::PrintList => {
                // butPrint_Click: the grid as shown, landscape, "Recall list printed".
                let doc = cd_core::Session::recall_list_print_doc(&st.v);
                let r = super::printing::check().and_then(|_| {
                    let target = s.print_target(0, &super::printing::installed()).map_err(|e| e.0)?;
                    let mut log = || s.print_log(0, "Recall list printed").map_err(|e| e.0);
                    super::printing::print(&doc, "Recall list printed", 1, &target, super::printing::Paper { size: None, landscape: true }, &mut log)
                });
                if let Err(e) = r {
                    st.notice = Some(e);
                }
            }
            Act::Report => {
                // butReport_Click: UserQuery permission, at least one row, the selected recalls (or all shown).
                if let Err(e) = s.require(cd_model::EnumPermType::UserQuery) {
                    st.notice = Some(e.0);
                } else if st.v.rows.is_empty() {
                    st.notice = Some("There are no Patients in the Recall table.  Must have at least one to run report.".into());
                } else {
                    let recalls: Vec<i64> = if st.selected.is_empty() {
                        st.v.rows.iter().map(|r| r.recall_num).collect()
                    } else {
                        st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.recall_num).collect()
                    };
                    st.report = Some(RpRecall {
                        recalls,
                        sel1: vec![true; cd_core::recall_print::RP_RECALL_FIELDS1.len()],
                        sel2: vec![false; cd_core::recall_print::RP_RECALL_FIELDS2.len()],
                        result: None,
                    });
                }
            }
            Act::SingleLabels => {
                if st.selected.is_empty() {
                    if !st.v.rows.is_empty() {
                        st.notice = Some("Please select a patient first.".into());
                    }
                } else {
                    single_labels(s, st);
                }
            }
            Act::Mail(postcards) => {
                let mut sel = st.selected.clone();
                match s.recall_mail_pick(&st.v, &mut sel, if postcards { "postcards" } else { "labels" }) {
                    Err(e) => st.notice = Some(e.0),
                    Ok(q) => {
                        st.selected = sel;
                        match q {
                            Some(question) => st.mail = Some(Mail { postcards, step: 0, question }),
                            None => mail_print(s, st, postcards),
                        }
                    }
                }
            }
            Act::Sched(family) => {
                let pat = st.selected.first().and_then(|i| st.v.rows.get(*i)).map_or(0, |r| r.pat_num);
                match s.recall_sched(&st.v, &st.selected, family) {
                    Ok(r) => {
                        st.notice = r.notice.clone();
                        if !r.apt_nums.is_empty() {
                            // The appointments go to the pinboard and the book shows the recall's day (or today, when overdue).
                            pinned = Some((r.apt_nums.clone(), r.date.unwrap_or_else(|| s.today()), pat));
                            st.selected.clear();
                        }
                        if r.refill {
                            if let Err(e) = s.recall_list_fill(&mut st.v) {
                                st.notice = Some(e.0);
                            }
                            st.selected.clear();
                        }
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            }
        }
        if !open {
            self.recall_list = None;
        }
        if let Some((nums, date, pat)) = pinned {
            for n in nums {
                self.add_to_pinboard(n)?;
            }
            self.schedule.date = date;
            if pat != 0 {
                self.select_patient_num(pat)?;
            }
            self.switch_module(Module::Appointments)?;
        }
        if let Some((p, m)) = goto {
            self.select_patient_num(p)?;
            self.switch_module(m)?;
        }
        if let Some(p) = sched_react {
            // SchedPatReact: a new appointment for the patient (FormApptEdit(0, patNum)), pinned when saved, and the book
            // on today.
            self.select_patient_num(p)?;
            self.schedule.date = self.session.today();
            self.switch_module(Module::Appointments)?;
            self.new_appointment(p, 0, chrono::Local::now().naive_local())?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    None,
    OpenReact,
    Fill,
    Refresh,
    FillRecent,
    SetStatus,
    Commlog,
    GoTo(Module),
    Edit(usize),
    Undo,
    /// Sched Patient (false) or Sched Family (true).
    Sched(bool),
    /// Postcards (true) or Labels (false).
    Mail(bool),
    PrintList,
    Report,
    SingleLabels,
}

/// Prints the postcards or labels for the chosen rows (PrinterL.TryPreview with its "printed" log entry), then asks
/// 24.3's after-print question.
fn mail_print(s: &mut cd_core::Session, st: &mut RecallListState, postcards: bool) {
    let rows: Vec<cd_core::recall_list::RecallListRow> = st.selected.iter().filter_map(|i| st.v.rows.get(*i).cloned()).collect();
    let recalls: Vec<i64> = rows.iter().map(|r| r.recall_num).collect();
    let group = st.v.filter.group_families;
    let result = (|| -> Result<(), String> {
        super::printing::check()?;
        let addr = s.recall_addr_table(&recalls, group, st.v.filter.sort as i64).map_err(|e| e.0)?;
        let (doc, paper, landscape, situation, title) = if postcards {
            let (doc, paper, landscape) = s.recall_postcards(&addr, group).map_err(|e| e.0)?;
            (doc, paper, landscape, 7, "Recall list postcards printed")
        } else {
            (s.recall_labels(&addr, group), (850, 1100), false, 6, "Recall list labels printed")
        };
        let target = s.print_target(situation, &super::printing::installed()).map_err(|e| e.0)?;
        let mut log = || s.print_log(0, title).map_err(|e| e.0);
        super::printing::print(&doc, title, 1, &target, super::printing::Paper { size: Some(paper), landscape }, &mut log)?;
        Ok(())
    })();
    if let Err(e) = result {
        st.notice = Some(e);
        return;
    }
    let question = if postcards {
        "Did all the postcards finish printing correctly?  Statuses will be changed and commlog entries made for all of the selected patients.  Click Yes only if postcards printed successfully."
    } else {
        "Change statuses and make commlog entries for all of the selected patients?"
    };
    st.mail = Some(Mail { postcards, step: 1, question: question.into() });
}

/// butLabelOne_Click: one Label Text sheet per address row on the single-label printer, then 24.3's question.
fn single_labels(s: &mut cd_core::Session, st: &mut RecallListState) {
    let recalls: Vec<i64> = st.selected.iter().filter_map(|i| st.v.rows.get(*i)).map(|r| r.recall_num).collect();
    let group = st.v.filter.group_families;
    let r = (|| -> Result<(), String> {
        let addr = s.recall_addr_table(&recalls, group, st.v.filter.sort as i64).map_err(|e| e.0)?;
        for text in cd_core::Session::recall_single_label_texts(&addr, group) {
            let f = s.label_text_sheet(&text).map_err(|e| e.0)?;
            let title = format!("{} sheet from {} printed", f.sheet.description, cd_core::format::short_date_raw(f.sheet.date_time_sheet.date()));
            super::sheets_fill::print_sheets(s, &[f], 2, &title, 0)?;
        }
        Ok(())
    })();
    if let Err(e) = r {
        st.notice = Some(e);
        return;
    }
    st.mail = Some(Mail {
        postcards: false,
        step: 1,
        question: "Did all the labels finish printing correctly?  Statuses will be changed and commlog entries made for all of the selected patients.  Click Yes only if labels printed successfully.".into(),
    });
}
