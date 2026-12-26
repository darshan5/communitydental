//! The patient's recalls (from the Other Appointments window's family list) and the Edit Recall window.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::recall_edit::{RecallEdit, RecallsPat};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Delete,
    Duplicates,
}

pub(super) struct RecallState {
    pub(super) v: RecallsPat,
    pub(super) edit: Option<RecallEdit>,
    ask: Option<Ask>,
    notice: Option<String>,
}

impl Main {
    pub(super) fn open_recalls(&mut self, pat_num: i64) -> Outcome<()> {
        let v = self.session.recalls_pat_open(pat_num).map_err(|e| e.0)?;
        self.recall = Some(Box::new(RecallState { v, edit: None, ask: None, notice: None }));
        Ok(())
    }

    pub(super) fn show_recalls(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.recall else { return Ok(()) };
        let s = &mut self.session;
        let mut closed = false;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("recall_notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("recall_ask")).show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.label(match a {
                    Ask::Delete => st.edit.as_ref().map_or("", Session::recall_delete_question),
                    Ask::Duplicates => "Multiple prophy and/or perio recalls detected.  A patient should have only one prophy or perio recall, and the calculations will not work correctly otherwise.  Continue anyway?",
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(yes) = answer else { return Ok(()) };
            st.ask = None;
            match (a, yes) {
                (Ask::Delete, true) => {
                    if let Some(e) = st.edit.take() {
                        if let Err(err) = s.recall_delete(&e) {
                            st.notice = Some(err.0);
                        }
                    }
                    if let Err(err) = s.recalls_pat_fill(&mut st.v) {
                        st.notice = Some(err.0);
                    }
                }
                (Ask::Duplicates, true) => closed = true,
                _ => {}
            }
            if closed {
                self.recall = None;
                self.refresh_others();
            }
            return Ok(());
        }
        if let Some(e) = &mut st.edit {
            let mut open = true;
            let (mut save, mut cancel, mut delete) = (false, false, false);
            let mut new_type: Option<usize> = None;
            let mut dis_changed = false;
            egui::Window::new("Edit Recall").id(egui::Id::unique("recall_edit")).default_size([460.0, 560.0]).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("recall_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Type");
                    let name = e.type_index.and_then(|i| e.types.get(i)).map(|t| t.description.clone()).unwrap_or_default();
                    ui.add_enabled_ui(e.is_new, |ui| {
                        ComboBox::from_id_salt("recall_type").selected_text(name).show_ui(ui, |ui| {
                            for (i, t) in e.types.iter().enumerate() {
                                if ui.selectable_label(e.type_index == Some(i), &t.description).clicked() {
                                    new_type = Some(i);
                                }
                            }
                        });
                    });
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
                    ui.add_enabled(false, TextEdit::singleline(&mut e.date_previous.clone()).desired_width(100.0));
                    ui.end_row();
                    ui.label("Calculated Due Date");
                    ui.add_enabled(false, TextEdit::singleline(&mut e.date_due_calc.clone()).desired_width(100.0));
                    ui.end_row();
                    ui.label("Actual Due Date");
                    ui.add_enabled(!e.disabled, TextEdit::singleline(&mut e.date_due).desired_width(100.0));
                    ui.end_row();
                    ui.label("Scheduled Date");
                    ui.add_enabled(false, TextEdit::singleline(&mut e.date_scheduled.clone()).desired_width(100.0));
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
                    let st_name = if e.status_index == 0 { "None".to_string() } else { e.statuses[e.status_index - 1].item_name.clone() };
                    ComboBox::from_id_salt("recall_status").selected_text(st_name).show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.status_index, 0, "None");
                        for (i, d) in e.statuses.iter().enumerate() {
                            ui.selectable_value(&mut e.status_index, i + 1, &d.item_name);
                        }
                    });
                    ui.end_row();
                    ui.label("Note");
                    super::spell::note_qp(ui, &mut e.note, super::note_box::NoteOpts::qp(24), |t| t.desired_width(280.0).desired_rows(3));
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
            if let Some(i) = new_type {
                if let Err(err) = s.recall_edit_type(e, i) {
                    st.notice = Some(err.0);
                }
            }
            if dis_changed {
                Session::recall_edit_disabled(e);
            }
            if save {
                match s.recall_edit_save(e) {
                    Ok(()) => {
                        st.edit = None;
                        if let Err(err) = s.recalls_pat_fill(&mut st.v) {
                            st.notice = Some(err.0);
                        }
                    }
                    Err(err) => st.notice = Some(err.0),
                }
                return Ok(());
            }
            if delete {
                if e.is_new {
                    st.edit = None;
                } else {
                    st.ask = Some(Ask::Delete);
                }
                return Ok(());
            }
            if !open || cancel {
                st.edit = None;
                if let Err(err) = s.recalls_pat_fill(&mut st.v) {
                    st.notice = Some(err.0);
                }
            }
            return Ok(());
        }
        let mut open = true;
        let (mut perio, mut add, mut close) = (false, false, false);
        let mut dbl: Option<usize> = None;
        let title = format!("Recalls for Patient #{}", st.v.pat_num);
        egui::Window::new(title).id(egui::Id::unique("recalls_pat")).default_size([760.0, 320.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("", &[("Type", 90.0), ("PreviousDate", 80.0), ("Due Date", 80.0), ("Sched Date", 80.0), ("Interval", 70.0), ("Status", 80.0), ("Time Override", 90.0), ("Note", 140.0)]);
            for r in &st.v.rows {
                let mut c = cells(r.cells.clone());
                if r.overdue {
                    c[2].bold = true;
                    c[2].color = Some(cd_core::grid::colors::FIREBRICK);
                }
                g.add(c);
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height() - 40.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "recalls_rows", &g, None);
            dbl = r.double_clicked;
            ui.horizontal(|ui| {
                perio = ui.button(if st.v.is_perio { "Set Prophy" } else { "Set Perio" }).clicked();
                add = ui.button("Add").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if let Some(i) = dbl {
            if let Some(r) = st.v.rows.get(i) {
                match s.recall_edit_open(st.v.pat_num, Some(r.recall_num)) {
                    Ok(e) => st.edit = Some(e),
                    Err(err) => st.notice = Some(err.0),
                }
            }
        }
        if perio {
            if let Err(err) = s.recalls_pat_toggle_perio(&mut st.v) {
                st.notice = Some(err.0);
            }
        }
        if add {
            match s.recall_edit_open(st.v.pat_num, None) {
                Ok(e) => st.edit = Some(e),
                Err(err) => st.notice = Some(err.0),
            }
        }
        if !open || close {
            match s.recalls_pat_has_duplicates(&st.v) {
                Ok(true) => st.ask = Some(Ask::Duplicates),
                _ => closed = true,
            }
        }
        if closed {
            self.recall = None;
            self.refresh_others();
        }
        Ok(())
    }

    /// The Other Appointments window under it shows the recalls again.
    fn refresh_others(&mut self) {
        if let Some(f) = &mut self.others {
            let _ = f.refresh(&mut self.session);
        }
    }
}
