//! Manage > Send Claims: the claims waiting to be sent (filters, Validate Claims, Send E-Claims to the clearinghouse's
//! export folder, Refresh, Go To Account) and the history of claims sent and printed (date range, types, Refresh,
//! Undo, Go To Account).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::claims_send::{history_dates_ok, SendAnswers, SendAsk, SendOutcome, SendView};
use cd_core::grid::{cells, Grid};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Undo,
    ValidateAll,
    /// Print with no claims chosen: the paper claims were chosen; print them?
    PrintAll,
}

/// A Send E-Claims under way: from the window (with the clearinghouse chosen, 0 for the button) or the secondary
/// claims sent at once.
#[derive(Clone)]
enum Sending {
    Window(i64),
    Direct(Vec<i64>),
}

pub(super) struct SendState {
    pub(super) v: SendView,
    /// Claim numbers chosen in the queue.
    pub(super) selected: Vec<i64>,
    /// History rows chosen.
    pub(super) hist_selected: Vec<usize>,
    ask: Option<Ask>,
    pub(super) notice: Option<String>,
    /// Messages still to show after this one.
    queued: Vec<String>,
    sending: Option<(Sending, SendAnswers, SendAsk)>,
    /// PromptForPrimaryOrSecondaryClaim after claims were received at no payment.
    secondaries: Vec<cd_model::Claim>,
    /// The claim preview (Preview or a double-click on a claim).
    preview: Option<super::claim_print::Preview>,
    /// A history row opened: FormEtransEdit, or FormEtrans277Edit for a 277.
    pub(super) etrans: Option<super::etrans_view::EtransWin>,
    pub(super) w277: Option<super::etrans_view::Win277>,
}

/// gridHistory_CellDoubleClick: a 277 opens FormEtrans277Edit, an ERA its window (the number is returned), anything
/// else FormEtransEdit.
pub(super) fn history_open(st: &mut SendState, s: &mut cd_core::Session, i: usize) -> Option<i64> {
    let h = st.v.history.get(i)?;
    if h.etype == cd_model::EtransType::StatusNotify_277 {
        match s.etrans_277_open(h.etrans_num) {
            Ok(v) => st.w277 = Some(super::etrans_view::Win277 { v, raw: false }),
            Err(e) => st.notice = Some(e.0),
        }
    } else if h.etype == cd_model::EtransType::ERA_835 {
        return Some(h.etrans_num);
    } else {
        match s.etrans_view_open(h.etrans_num) {
            Ok(v) => st.etrans = Some(super::etrans_view::EtransWin { v, notice: None }),
            Err(e) => st.notice = Some(e.0),
        }
    }
    None
}

impl SendState {
    fn tell(&mut self, mut messages: Vec<String>) {
        if self.notice.is_none() && !messages.is_empty() {
            self.notice = Some(messages.remove(0));
        }
        self.queued.extend(messages);
    }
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
        self.claims_send = Some(Box::new(SendState { v, selected: vec![], hist_selected: vec![], ask: None, notice: None, queued: vec![], sending: None, secondaries: vec![], preview: None, etrans: None, w277: None }));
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
                    st.notice = if st.queued.is_empty() { None } else { Some(st.queued.remove(0)) };
                }
            });
            return Ok(());
        }
        // The history row's window (read only for a 277; the history refills after Save or a print).
        if let Some(w) = &mut st.w277 {
            if super::etrans_view::show_277(ctx, w) {
                st.w277 = None;
            }
            return Ok(());
        }
        if let Some(w) = &mut st.etrans {
            if let Some(ok) = super::etrans_view::show_etrans(ctx, s, w) {
                let num = w.v.etrans.etrans_num;
                st.etrans = None;
                if ok {
                    let _ = s.claims_send_history(&mut st.v);
                    st.hist_selected = st.v.history.iter().position(|h| h.etrans_num == num).into_iter().collect();
                }
            }
            return Ok(());
        }
        // A question from Send E-Claims.
        if let Some((how, answers, q)) = st.sending.clone() {
            let mut answer: Option<bool> = None;
            egui::Modal::new(egui::Id::unique("send_q")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                let (text, yes, no) = match &q {
                    SendAsk::SendAllSelected => ("Send all selected e-claims?".to_string(), "OK", "Cancel"),
                    SendAsk::Icd9 => ("There are ICD-9 codes attached to a procedure.  Would you like to send the claim without the ICD-9 codes? ".to_string(), "Yes", "No"),
                    SendAsk::CreateFolder(t) => (t.clone(), "Yes", "No"),
                };
                ui.label(text);
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(a) = answer else { return Ok(()) };
            let mut answers = answers;
            match q {
                SendAsk::SendAllSelected => answers.send_all = Some(a),
                SendAsk::Icd9 => answers.icd9 = Some(a),
                SendAsk::CreateFolder(_) => answers.create_folder = Some(a),
            }
            st.sending = None;
            run_send(s, st, how, answers);
            return Ok(());
        }
        // Secondary claims of claims received at no payment.
        if !st.secondaries.is_empty() {
            let mut choice: Option<u8> = None;
            let force = s.db.pref("ClaimPrimaryRecievedForceSecondaryStatus").ok().flatten().as_deref() == Some("1");
            egui::Modal::new(egui::Id::unique("send_sec_prompt")).show(ctx, |ui| {
                ui.label(RichText::new("Outstanding secondary claims").strong());
                ui.label("There is at least one unsent secondary claim for the received procedures.\r\nWould you like to:");
                if ui.button("Change the claim status to 'Waiting to send'").clicked() {
                    choice = Some(1);
                }
                if ui.button("Send secondary claim(s) now").clicked() {
                    choice = Some(2);
                }
                if ui.button("Print secondary claim(s) now").clicked() {
                    choice = Some(3);
                }
                if !force && ui.button("Do nothing").clicked() {
                    choice = Some(0);
                }
            });
            if let Some(c) = choice {
                let list = std::mem::take(&mut st.secondaries);
                if c > 0 {
                    match s.claims_send_set_waiting(&list) {
                        Err(e) => st.tell(vec![e.0]),
                        Ok(()) if c == 2 => run_send(s, st, Sending::Direct(list.iter().map(|x| x.claim_num).collect()), SendAnswers::default()),
                        Ok(()) if c == 3 => {
                            // The print choice: each claim printed ("Claim from <date>"), marked printed and received at
                            // no payment when needed; stops at the first that doesn't print.
                            for q in &list {
                                let r = (|| -> Result<bool, String> {
                                    let Some(c) = s.db.select_one::<cd_model::Claim>(q.claim_num).map_err(|e| e.to_string())? else { return Ok(true) };
                                    let p = s.claim_print_prepare(c.claim_num, None).map_err(|e| e.0)?;
                                    let title = format!("Claim from {}", cd_core::format::short_date(c.date_service));
                                    if !super::claim_print::print_claim(s, &p, &title, 0)? {
                                        return Ok(false);
                                    }
                                    s.claim_printed_from_queue(c.claim_num, &c.claim_status, c.pat_num).map_err(|e| e.0)?;
                                    Ok(true)
                                })();
                                match r {
                                    Ok(true) => {}
                                    Ok(false) => break,
                                    Err(e) => {
                                        st.tell(vec![e]);
                                        break;
                                    }
                                }
                            }
                        }
                        Ok(()) => {}
                    }
                }
                let _ = s.claims_send_refresh(&mut st.v);
            }
            return Ok(());
        }
        // The claim preview, with its Print.
        if let Some(pv) = st.preview.as_mut() {
            if super::claim_print::show_preview(ctx, s, pv) == super::claim_print::PreviewDone::Closed {
                let pv = st.preview.take().unwrap();
                if pv.was_sent {
                    match s.claim_print_receive_if_needed(pv.claim_num) {
                        Ok(true) => match s.claims_send_secondaries(&[pv.claim_num]) {
                            Ok(list) => st.secondaries = list,
                            Err(e) => st.tell(vec![e.0]),
                        },
                        Ok(false) => {}
                        Err(e) => st.tell(vec![e.0]),
                    }
                }
                let _ = s.claims_send_refresh(&mut st.v);
                let _ = s.claims_send_history(&mut st.v);
            }
            return Ok(());
        }
        if let Some(a) = st.ask {
            let mut answer: Option<bool> = None;
            egui::Modal::new(egui::Id::unique("send_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(match a {
                    Ask::Undo => "Remove the selected claims from the history list, and change the claim status from 'Sent' back to 'Waiting to Send'?",
                    Ask::ValidateAll => "Validate all claims?",
                    Ask::PrintAll => "No claims were selected.  Print all selected paper claims?",
                });
                let (yes, no) = if a == Ask::Undo { ("Yes", "No") } else { ("OK", "Cancel") };
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(yes) = answer else { return Ok(()) };
            st.ask = None;
            if yes && a == Ask::Undo {
                let rows = st.hist_selected.clone();
                match s.claims_send_undo(&mut st.v, &rows) {
                    Ok(()) => st.hist_selected.clear(),
                    Err(e) => st.notice = Some(e.0),
                }
            }
            if yes && a == Ask::PrintAll {
                print_selected(s, st);
            }
            if yes && a == Ask::ValidateAll {
                st.selected = st.v.filtered().iter().map(|q| q.claim_num).collect();
                validate(s, st);
            }
            return Ok(());
        }
        let mut open = true;
        let (mut refresh, mut close, mut hist_refresh, mut undo, mut goto_queue, mut goto_hist) = (false, false, false, false, false, false);
        let (mut validate_btn, mut send_to): (bool, Option<i64>) = (false, None);
        let (mut preview_btn, mut blank_btn, mut print_btn, mut labels_btn) = (false, false, false, false);
        let (mut procs_not_billed, mut outstanding, mut print_list, mut next_unsent, mut delete_claim) = (false, false, false, false, false);
        let mut hist_double: Option<usize> = None;
        let can_delete = s.has_permission(cd_model::EnumPermType::ClaimDelete).unwrap_or(false);
        let mut double: Option<i64> = None;
        let mut clicked: Option<(i64, bool)> = None;
        let mut hist_clicked: Option<(usize, bool)> = None;
        let rows = st.v.rows();
        egui::Window::new("Send Claims").id(egui::Id::unique("claims_send")).default_size([1100.0, 720.0]).open(&mut open).show(ctx, |ui| {
            // Toolbar.
            ui.horizontal(|ui| {
                let off = |ui: &mut egui::Ui, label: &str, why: &str| {
                    ui.add_enabled(false, Button::new(label)).on_disabled_hover_text(why);
                };
                preview_btn = ui.button("Preview").on_hover_text("Preview the Selected Claim").clicked();
                blank_btn = ui.button("Blank").on_hover_text("Print a Blank Claim Form").clicked();
                print_btn = ui.button("Print").on_hover_text("Print Selected Claims").clicked();
                labels_btn = ui.button("Labels").on_hover_text("Print Single Labels").clicked();
                ui.separator();
                if ui.button("Send E-Claims").on_hover_text("Send claims Electronically").clicked() {
                    send_to = Some(0);
                }
                ui.menu_button("v", |ui| {
                    for c in &st.v.clearinghouses {
                        if ui.button(&c.description).clicked() {
                            send_to = Some(c.clearinghouse_num);
                            ui.close();
                        }
                    }
                });
                validate_btn = ui.button("Validate Claims").on_hover_text("Refresh and Validate Selected Claims").clicked();
                off(ui, "Get Reports", "Getting reports from clearinghouses needs a live connection, which is not built.");
                ui.separator();
                refresh = ui.button("Refresh").on_hover_text("Refresh the Grid").clicked();
                ui.separator();
                procs_not_billed = ui.button("Procs Not Billed").clicked();
                close = ui.button("Close").clicked();
            });
            ui.horizontal(|ui| {
                // comboClinic (clinics on, multi-select) with each clinic's unsent count.
                if st.v.clinics.is_some() {
                    ui.label("Clinic");
                    let labels = st.v.clinic_labels();
                    let text = labels.iter().filter(|c| st.v.clinic_sel.contains(&c.0)).map(|c| c.1.clone()).collect::<Vec<_>>().join(", ");
                    ComboBox::from_id_salt("send_clinic").width(160.0).selected_text(text).show_ui(ui, |ui| {
                        let mut all = st.v.clinic_sel.len() == labels.len();
                        if ui.checkbox(&mut all, "All").changed() {
                            st.v.clinic_sel = if all { labels.iter().map(|c| c.0).collect() } else { vec![] };
                        }
                        for (n, a) in &labels {
                            let mut on = st.v.clinic_sel.contains(n);
                            if ui.checkbox(&mut on, a).changed() {
                                if on {
                                    st.v.clinic_sel.push(*n);
                                } else {
                                    st.v.clinic_sel.retain(|x| x != n);
                                }
                            }
                        }
                    });
                    // butNextUnsent: the next clinic with unsent claims.
                    next_unsent = ui.button("Next Unsent").clicked();
                    ui.separator();
                }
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
                // The right-click menu's Delete Claim (shown for one claim whose missing data says it has no
                // procedures; enabled with the ClaimDelete permission).
                let chosen: Vec<i64> = rows.iter().map(|(n, _)| *n).filter(|n| st.selected.contains(n)).collect();
                if st.v.delete_claim_offered(&chosen) {
                    delete_claim = ui.add_enabled(can_delete, Button::new("Delete Claim")).clicked();
                }
            });
            let mut cols: Vec<(&str, f32)> = vec![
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
            if st.v.clinics.is_some() {
                cols.insert(3, ("Clinic", 80.0));
            }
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
            if let Some(i) = r.double_clicked {
                double = rows.get(i).map(|(n, _)| *n);
            }
            ui.add_space(6.0);
            // History.
            ui.horizontal(|ui| {
                ui.label(RichText::new("History").strong());
                hist_refresh = ui.button("Refresh").on_hover_text("Refresh this list.").clicked();
                undo = ui.button("Undo").on_hover_text("Change the status of claims back to 'Waiting'.").clicked();
                print_list = ui.button("Print List").on_hover_text("Print history list.").clicked();
                outstanding = ui.button("Outstanding Claims").clicked();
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
            if let Some(i) = r.double_clicked {
                hist_double = Some(i);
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
        // gridMain_CellDoubleClick and Preview: the claim's preview.
        let shown: Vec<i64> = rows.iter().map(|(n, _)| *n).filter(|n| st.selected.contains(n)).collect();
        let preview_of = if preview_btn {
            match shown.len() {
                0 => {
                    st.notice = Some("Please select a claim first.".into());
                    None
                }
                1 => Some(shown[0]),
                _ => {
                    st.notice = Some("Please select only one claim.".into());
                    None
                }
            }
        } else {
            double
        };
        if let Some(n) = preview_of {
            match super::claim_print::open_preview(s, n) {
                Ok(pv) => st.preview = Some(pv),
                Err(e) => st.notice = Some(e),
            }
        }
        if blank_btn {
            let r = s.claim_print_blank().map_err(|e| e.0).and_then(|p| super::claim_print::print_claim(s, &p, "Blank claim printed", 0));
            if let Err(e) = r {
                st.notice = Some(e);
            }
        }
        if labels_btn {
            // toolBarButLabels_Click: the selected rows' carriers, in grid order, as one batch of carrier labels.
            let nums: Vec<i64> = st.v.rows().iter().map(|q| q.0).filter(|n| st.selected.contains(n)).collect();
            let r = (|| -> Result<(), String> {
                let sheets = s.carrier_label_sheets(&nums).map_err(|e| e.0)?;
                let title = format!("Batch of {} printed", sheets.first().map(|f| f.sheet.description.clone()).unwrap_or_default());
                super::sheets_fill::print_sheets(s, &sheets, 2, &title, 0)?;
                Ok(())
            })();
            if let Err(e) = r {
                st.tell(vec![e]);
            }
        }
        if print_btn {
            if shown.is_empty() {
                st.selected = st.v.filtered().iter().filter(|q| (q.claim_status == "W" || q.claim_status == "P") && !q.can_send_elect()).map(|q| q.claim_num).collect();
                st.ask = Some(Ask::PrintAll);
            } else {
                st.selected = shown.clone();
                print_selected(s, st);
            }
        }
        if validate_btn && !rows.is_empty() {
            if rows.iter().any(|(n, _)| st.selected.contains(n)) {
                validate(s, st);
            } else {
                st.ask = Some(Ask::ValidateAll);
            }
        }
        if let Some(hq) = send_to {
            st.selected.retain(|n| rows.iter().any(|(m, _)| m == n));
            run_send(s, st, Sending::Window(hq), SendAnswers::default());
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
        if next_unsent && st.v.next_unsent() {
            st.selected.clear();
        }
        if delete_claim {
            let chosen: Vec<i64> = rows.iter().map(|(n, _)| *n).filter(|n| st.selected.contains(n)).collect();
            if let Some(&n) = chosen.first() {
                if let Err(e) = s.claims_send_delete_claim(&mut st.v, n) {
                    st.notice = Some(e.0);
                }
                st.selected.retain(|x| *x != n);
            }
        }
        if print_list {
            let doc = cd_core::print_more::claim_history_doc(&st.v.hist_from, &st.v.hist_to, st.v.history.iter().map(|h| h.cells.clone()).collect());
            if let Err(e) = super::printing::print_logged(s, &doc, "Claim history list printed", true, 0) {
                st.notice = Some(e);
            }
        }
        // gridHistory_CellDoubleClick: an ERA opens its window; the others open FormEtransEdit / FormEtrans277Edit.
        let mut era: Option<i64> = None;
        if let Some(i) = hist_double {
            era = history_open(st, s, i);
        }
        if !open || close {
            self.claims_send = None;
        }
        if procs_not_billed {
            if let Err(e) = self.open_report_standalone("ODProcsNotBilled") {
                if let Some(st) = &mut self.claims_send {
                    st.notice = Some(e);
                }
            }
        }
        if outstanding {
            if let Err(e) = self.open_report_standalone("ODOutstandingInsClaims") {
                if let Some(st) = &mut self.claims_send {
                    st.notice = Some(e);
                }
            }
        }
        if let Some(n) = era {
            self.era_view_from(n)?;
        }
        if let Some(p) = goto {
            self.select_patient_num(p)?;
            self.switch_module(super::shell::Module::Account)?;
        }
        Ok(())
    }
}

/// Send Claims' Print (toolBarButPrint_Click): each claim chosen printed as "Multiple claims printed", then marked
/// sent or printed and received at no payment when it needs that; stops at the first that doesn't print.
fn print_selected(s: &mut cd_core::Session, st: &mut SendState) {
    let shown: Vec<cd_core::claims_send::QueueItem> = st.v.filtered().into_iter().filter(|q| st.selected.contains(&q.claim_num)).cloned().collect();
    let mut received = vec![];
    for q in &shown {
        let r = (|| -> Result<bool, String> {
            let p = s.claim_print_prepare(q.claim_num, None).map_err(|e| e.0)?;
            if !super::claim_print::print_claim(s, &p, "Multiple claims printed", 0)? {
                return Ok(false);
            }
            if s.claim_printed_from_queue(q.claim_num, &q.claim_status, q.pat_num).map_err(|e| e.0)? {
                received.push(q.claim_num);
            }
            Ok(true)
        })();
        match r {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                st.tell(vec![e]);
                break;
            }
        }
    }
    if !received.is_empty() {
        match s.claims_send_secondaries(&received) {
            Ok(list) => st.secondaries = list,
            Err(e) => st.tell(vec![e.0]),
        }
    }
    let _ = s.claims_send_refresh(&mut st.v);
    let _ = s.claims_send_history(&mut st.v);
    let all: Vec<i64> = st.v.all.iter().map(|q| q.claim_num).collect();
    st.selected.retain(|n| all.contains(n));
}

/// Refresh and validate the claims chosen.
fn validate(s: &mut cd_core::Session, st: &mut SendState) {
    let sel = st.selected.clone();
    match s.claims_send_validate(&mut st.v, &sel) {
        Ok(m) => st.tell(m),
        Err(e) => st.tell(vec![e.0]),
    }
    let all: Vec<i64> = st.v.all.iter().map(|q| q.claim_num).collect();
    st.selected.retain(|n| all.contains(n));
}

/// One step of Send E-Claims: a question to ask, or the messages and what follows a send.
fn run_send(s: &mut cd_core::Session, st: &mut SendState, how: Sending, answers: SendAnswers) {
    let r = match &how {
        Sending::Window(hq) => s.claims_send_eclaims(&mut st.v, &mut st.selected, *hq, &answers),
        Sending::Direct(nums) => s.claims_send_direct(nums, &answers),
    };
    match r {
        Err(e) => st.tell(vec![e.0]),
        Ok(SendOutcome::Ask(q)) => st.sending = Some((how, answers, q)),
        Ok(SendOutcome::Done { messages, auto_received, .. }) => {
            st.tell(messages);
            if matches!(how, Sending::Window(_)) && !auto_received.is_empty() {
                match s.claims_send_secondaries(&auto_received) {
                    Ok(list) => st.secondaries = list,
                    Err(e) => st.tell(vec![e.0]),
                }
            }
            if matches!(how, Sending::Direct(_)) {
                let _ = s.claims_send_refresh(&mut st.v);
                let _ = s.claims_send_history(&mut st.v);
            }
        }
    }
}
