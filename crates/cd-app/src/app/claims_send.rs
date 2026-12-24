//! Manage > Send Claims: the claims waiting to be sent (filters, Refresh, Go To Account) and the history of claims
//! sent and printed (date range, types, Refresh, Undo, Go To Account).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::claims_send::{history_dates_ok, SendView};
use cd_core::grid::{cells, Grid};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Undo,
}

pub(super) struct SendState {
    pub(super) v: SendView,
    /// Claim numbers chosen in the queue.
    pub(super) selected: Vec<i64>,
    /// History rows chosen.
    pub(super) hist_selected: Vec<usize>,
    ask: Option<Ask>,
    pub(super) notice: Option<String>,
}

fn toggle<T: PartialEq + Copy>(list: &mut Vec<T>, x: T, add: bool) {
    if add {
        if let Some(k) = list.iter().position(|y| *y == x) {
            list.remove(k);
        } else {
            list.push(x);
        }
    } else {
        *list = vec![x];
    }
}

impl Main {
    pub(super) fn open_claims_send(&mut self) -> Outcome<()> {
        if let Some(st) = &mut self.claims_send {
            // Already open: it stays as it is.
            st.notice = None;
            return Ok(());
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let v = self.session.claims_send_open().map_err(|e| e.0)?;
        self.claims_send = Some(Box::new(SendState { v, selected: vec![], hist_selected: vec![], ask: None, notice: None }));
        Ok(())
    }

    pub(super) fn show_claims_send(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.claims_send else { return Ok(()) };
        let s = &mut self.session;
        let mut goto: Option<i64> = None;
        if let Some(msg) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("send_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&msg);
                if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let mut answer: Option<bool> = None;
            egui::Modal::new(egui::Id::unique("send_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(match a {
                    Ask::Undo => "Remove the selected claims from the history list, and change the claim status from 'Sent' back to 'Waiting to Send'?",
                });
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(yes) = answer else { return Ok(()) };
            st.ask = None;
            if yes {
                let rows = st.hist_selected.clone();
                match s.claims_send_undo(&mut st.v, &rows) {
                    Ok(()) => st.hist_selected.clear(),
                    Err(e) => st.notice = Some(e.0),
                }
            }
            return Ok(());
        }
        let mut open = true;
        let (mut refresh, mut close, mut hist_refresh, mut undo, mut goto_queue, mut goto_hist) = (false, false, false, false, false, false);
        let mut clicked: Option<(i64, bool)> = None;
        let mut hist_clicked: Option<(usize, bool)> = None;
        let rows = st.v.rows();
        egui::Window::new("Send Claims").id(egui::Id::unique("claims_send")).default_size([1100.0, 720.0]).open(&mut open).show(ctx, |ui| {
            // Toolbar.
            ui.horizontal(|ui| {
                let off = |ui: &mut egui::Ui, label: &str, why: &str| {
                    ui.add_enabled(false, Button::new(label)).on_disabled_hover_text(why);
                };
                off(ui, "Preview", "Claim forms are not built yet.");
                off(ui, "Blank", "Claim forms are not built yet.");
                off(ui, "Print", "Claim forms are not built yet.");
                off(ui, "Labels", "Label printing is not built yet.");
                ui.separator();
                off(ui, "Send E-Claims", "Being built.");
                off(ui, "Validate Claims", "Being built.");
                off(ui, "Get Reports", "Getting reports from clearinghouses needs a live connection, which is not built.");
                ui.separator();
                refresh = ui.button("Refresh").on_hover_text("Refresh the Grid").clicked();
                ui.separator();
                off(ui, "Procs Not Billed", "Not built yet.");
                close = ui.button("Close").clicked();
            });
            ui.horizontal(|ui| {
                if !st.v.custom_defs.is_empty() {
                    ui.label("Custom Tracking");
                    let name = if st.v.custom_index == 0 { "all".to_string() } else { st.v.custom_defs[st.v.custom_index - 1].item_name.clone() };
                    ComboBox::from_id_salt("send_custom").selected_text(name).show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.v.custom_index, 0, "all");
                        for (i, d) in st.v.custom_defs.iter().enumerate() {
                            ui.selectable_value(&mut st.v.custom_index, i + 1, &d.item_name);
                        }
                    });
                    ui.separator();
                }
                ui.label("Carrier");
                ui.add(TextEdit::singleline(&mut st.v.carrier_filter).desired_width(120.0));
                ui.label("Prov");
                ui.add(TextEdit::singleline(&mut st.v.prov_filter).desired_width(80.0));
                ui.label("Proc");
                ui.add(TextEdit::singleline(&mut st.v.proc_filter).desired_width(90.0));
                ui.separator();
                goto_queue = ui.button("Go to Account").clicked();
            });
            let cols: Vec<(&str, f32)> = vec![
                ("DateService", 75.0),
                ("Patient Name", 120.0),
                ("Carrier Name", 180.0),
                ("Provider", 55.0),
                ("M/D", 34.0),
                ("Clearinghouse", 110.0),
                ("Warnings", 120.0),
                ("Missing Info", 280.0),
                ("Ordinal", 50.0),
                ("ProcCodes", 120.0),
            ];
            let mut g = Grid::new("", &cols);
            for (_, c) in &rows {
                g.add(cells(c.clone()));
            }
            let total_h = ui.available_height();
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), total_h * 0.5), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let sel = st.selected.clone();
            let r = widgets::grid_with(&mut child, "send_queue", &g, |i| rows.get(i).is_some_and(|(n, _)| sel.contains(n)));
            let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
            if let Some(i) = r.clicked {
                clicked = rows.get(i).map(|(n, _)| (*n, ctrl));
            }
            ui.add_space(6.0);
            // History.
            ui.horizontal(|ui| {
                ui.label(RichText::new("History").strong());
                hist_refresh = ui.button("Refresh").on_hover_text("Refresh this list.").clicked();
                undo = ui.button("Undo").on_hover_text("Change the status of claims back to 'Waiting'.").clicked();
                ui.add_enabled(false, Button::new("Print List")).on_disabled_hover_text("Not built yet.");
                ui.add_enabled(false, Button::new("Outstanding Claims")).on_disabled_hover_text("Not built yet.");
                goto_hist = ui.button("Go to Account").clicked();
                ui.separator();
                ui.label("From");
                ui.add(TextEdit::singleline(&mut st.v.hist_from).desired_width(85.0));
                ui.label("To");
                ui.add(TextEdit::singleline(&mut st.v.hist_to).desired_width(85.0));
                let chosen = st.v.hist_chosen.iter().filter(|c| **c).count();
                let text = if chosen == st.v.hist_types.len() || chosen == 0 { "All types".to_string() } else { format!("{chosen} types") };
                ComboBox::from_id_salt("send_hist_types").selected_text(text).show_ui(ui, |ui| {
                    for (i, t) in st.v.hist_types.iter().enumerate() {
                        if ui.selectable_label(st.v.hist_chosen[i], t.name()).clicked() {
                            st.v.hist_chosen[i] = !st.v.hist_chosen[i];
                            hist_refresh = true;
                        }
                    }
                });
            });
            let cols: Vec<(&str, f32)> = vec![("Patient Name", 130.0), ("Carrier Name", 170.0), ("Clearinghouse", 90.0), ("Date", 70.0), ("Type", 100.0), ("AckCode", 100.0), ("User", 130.0), ("Note", 170.0)];
            let mut g = Grid::new("", &cols);
            for h in &st.v.history {
                g.add(cells(h.cells.clone()));
            }
            let hs = st.hist_selected.clone();
            let r = widgets::grid_with(ui, "send_hist", &g, |i| hs.contains(&i));
            if let Some(i) = r.clicked {
                hist_clicked = Some((i, ctrl));
            }
        });
        if let Some((n, add)) = clicked {
            toggle(&mut st.selected, n, add);
        }
        if let Some((i, add)) = hist_clicked {
            toggle(&mut st.hist_selected, i, add);
        }
        if refresh {
            if let Err(e) = s.claims_send_refresh(&mut st.v) {
                st.notice = Some(e.0);
            }
            let all = st.v.all.iter().map(|q| q.claim_num).collect::<Vec<_>>();
            st.selected.retain(|n| all.contains(n));
        }
        if hist_refresh {
            if !history_dates_ok(&st.v) {
                st.notice = Some("Please fix date entry errors first.".into());
            } else if let Err(e) = s.claims_send_history(&mut st.v) {
                st.notice = Some(e.0);
            } else {
                st.hist_selected.clear();
            }
        }
        if undo {
            match s.claims_send_undo_check(&st.v, &st.hist_selected) {
                Ok(()) => st.ask = Some(Ask::Undo),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if goto_queue {
            let shown: Vec<i64> = rows.iter().map(|(n, _)| *n).filter(|n| st.selected.contains(n)).collect();
            match s.claims_send_goto_check(shown.len()) {
                Ok(()) => goto = st.v.all.iter().find(|q| q.claim_num == shown[0]).map(|q| q.pat_num),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if goto_hist {
            match s.claims_send_goto_check(st.hist_selected.len()) {
                Ok(()) => match st.v.history.get(st.hist_selected[0]).map(|h| h.pat_num) {
                    Some(p) if p != 0 => goto = Some(p),
                    _ => st.notice = Some("Please select an item with a patient.".into()),
                },
                Err(e) => st.notice = Some(e.0),
            }
        }
        if !open || close {
            self.claims_send = None;
        }
        if let Some(p) = goto {
            self.select_patient_num(p)?;
            self.switch_module(super::shell::Module::Account)?;
        }
        Ok(())
    }
}
