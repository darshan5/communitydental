//! Manage > ERAs: the ERA list (FormEtrans835s: dates, carrier, check/trace number, amounts, statuses, Refresh,
//! importing the report files in a clearinghouse's report folder), the ERA window (FormEtrans835Edit: payer, payee
//! and payment, the claims paid with their Recd status, provider adjustments, totals, note, Claim Details, Detach,
//! Find Claim Match, Raw Message, Delete, Save) and a claim's explanation of benefits (FormEtrans835ClaimEdit).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::x835::{ClaimEob, EraFilter, EraRow, EraView};
use cd_model::X835Status;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[derive(Clone, PartialEq)]
enum Ask {
    /// Detach's warning (OK/Cancel).
    Detach(String),
    Delete,
}

pub(super) struct EraViewState {
    pub(super) v: EraView,
    pub(super) selected: Vec<usize>,
    eob: Option<ClaimEob>,
    raw: bool,
}

pub(super) struct ErasState {
    pub(super) filter: EraFilter,
    /// Unprocessed, Partial, NotFinalized, Finalized.
    pub(super) status_on: [bool; 4],
    /// When EraShowStatusAndClinic is off: the Show Finalized Only box instead of the statuses.
    show_statuses: bool,
    finalized_only: bool,
    pub(super) rows: Vec<EraRow>,
    pub(super) selected: Option<usize>,
    pub(super) view: Option<EraViewState>,
    clearinghouses: Vec<cd_model::Clearinghouse>,
    import_from: i64,
    ask: Option<Ask>,
    pub(super) notice: Option<String>,
}

const STATUSES: [X835Status; 4] = [X835Status::Unprocessed, X835Status::Partial, X835Status::NotFinalized, X835Status::Finalized];

impl EraViewState {
    #[cfg(test)]
    pub(super) fn for_test(v: EraView, selected: Vec<usize>) -> Self {
        EraViewState { v, selected, eob: None, raw: false }
    }
}

impl ErasState {
    fn fill(&mut self, s: &mut cd_core::Session) -> Result<(), String> {
        let mut f = self.filter.clone();
        f.statuses = if self.show_statuses {
            STATUSES.iter().zip(self.status_on).filter(|(_, on)| *on).map(|(st, _)| *st).collect()
        } else if self.finalized_only {
            vec![X835Status::Finalized]
        } else {
            vec![X835Status::NotFinalized, X835Status::Partial, X835Status::Unprocessed]
        };
        self.rows = s.era_list(&f).map_err(|e| e.0)?;
        self.selected = None;
        Ok(())
    }
}

impl Main {
    pub(super) fn open_eras(&mut self) -> Outcome<()> {
        if self.eras.is_some() {
            return Ok(());
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let s = &mut self.session;
        s.era_window_open().map_err(|e| e.0)?;
        let today = s.today();
        let show_statuses = s.db.pref("EraShowStatusAndClinic").ok().flatten().as_deref() == Some("1");
        let clearinghouses = s.db.select::<cd_model::Clearinghouse>("WHERE ClinicNum = 0 ORDER BY Description", ()).map_err(|e| e.to_string())?;
        let import_from = s.db.pref("ClearinghouseDefaultDent").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut st = ErasState {
            filter: EraFilter {
                from: cd_core::format::short_date_raw(today - chrono::Duration::days(7)),
                to: cd_core::format::short_date_raw(today),
                ..Default::default()
            },
            status_on: [true, true, true, false],
            show_statuses,
            finalized_only: false,
            rows: vec![],
            selected: None,
            view: None,
            clearinghouses,
            import_from,
            ask: None,
            notice: None,
        };
        if s.era_list_open().map_err(|e| e.0)? {
            st.fill(s)?;
        }
        self.eras = Some(Box::new(st));
        Ok(())
    }

    /// EtransL.ViewFormForEra from another window (ERAs Automatically Processed): the ERA's window. It is shown from
    /// the ERAs window here, which opens behind it when it was not open.
    pub(super) fn era_view_from(&mut self, etrans_num: i64) -> Outcome<()> {
        let v = self.session.era_view_open(etrans_num).map_err(|e| e.0)?;
        if self.eras.is_none() {
            self.open_eras()?;
        }
        if let Some(st) = self.eras.as_mut() {
            st.view = Some(EraViewState { v, selected: vec![], eob: None, raw: false });
        }
        Ok(())
    }

    pub(super) fn show_eras(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.eras else { return Ok(()) };
        let s = &mut self.session;
        let mut goto: Option<i64> = None;
        if let Some(msg) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("eras_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&msg);
                if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask.clone() {
            let mut answer: Option<bool> = None;
            egui::Modal::new(egui::Id::unique("eras_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                let (text, yes, no) = match &a {
                    Ask::Detach(t) => (t.clone(), "OK", "Cancel"),
                    Ask::Delete => ("You are about to delete this ERA.\r\nContinue?".to_string(), "Yes", "No"),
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
            let Some(yes) = answer else { return Ok(()) };
            st.ask = None;
            if yes {
                if let Some(vs) = &mut st.view {
                    match a {
                        Ask::Detach(_) => {
                            let rows = vs.selected.clone();
                            if let Err(e) = s.era_detach_rows(&mut vs.v, &rows) {
                                st.notice = Some(e.0);
                            }
                        }
                        Ask::Delete => match s.era_delete(&vs.v) {
                            Ok(()) => {
                                st.view = None;
                                if let Err(e) = st.fill(s) {
                                    st.notice = Some(e);
                                }
                            }
                            Err(e) => st.notice = Some(e.0),
                        },
                    }
                }
            }
            return Ok(());
        }
        // The ERA window.
        if let Some(vs) = &mut st.view {
            if let Some(eob) = vs.eob.clone() {
                let mut open = true;
                egui::Window::new(&eob.title).id(egui::Id::unique("era_eob")).default_size([900.0, 620.0]).open(&mut open).show(ctx, |ui| {
                    egui::Grid::new("eob_head").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                        ui.label("Subscriber");
                        ui.label(&eob.subscriber);
                        ui.label("Patient");
                        ui.label(&eob.patient);
                        ui.end_row();
                        ui.label("Date of Service");
                        ui.label(&eob.date_service);
                        ui.label("Claim Identifier");
                        ui.label(&eob.claim_identifier);
                        ui.end_row();
                        ui.label("Payor Control #");
                        ui.label(&eob.payor_control_num);
                        ui.label("Status");
                        ui.label(&eob.status);
                        ui.end_row();
                        ui.label("Claim Fee");
                        ui.label(&eob.claim_fee);
                        ui.label("Patient Resp");
                        ui.label(&eob.pat_resp);
                        ui.end_row();
                        ui.label("Ins Paid");
                        ui.label(&eob.ins_paid);
                        ui.label("Ins Paid Calc");
                        ui.label(&eob.ins_paid_calc);
                        ui.end_row();
                        ui.label("Date Payer Received");
                        ui.label(&eob.date_payer_received);
                        ui.end_row();
                    });
                    let section = |ui: &mut egui::Ui, title: &str, none: bool, id: &str, cols: &[(&str, f32)], rows: &[Vec<String>], h: f32| {
                        ui.label(RichText::new(if none { format!("{title} (None Reported)") } else { title.to_string() }).strong());
                        let mut g = Grid::new("", cols);
                        for r in rows {
                            g.add(cells(r.clone()));
                        }
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                        widgets::grid(&mut child, id, &g, None);
                    };
                    section(ui, "EOB Claim Adjustments", eob.adjustments.is_empty(), "eob_adj", &[("Reason", 507.0), ("AdjAmt", 62.0), ("Remarks", 200.0)], &eob.adjustments, 110.0);
                    ui.label(format!("Total: {}", eob.adj_sum));
                    section(
                        ui,
                        "EOB Procedure Breakdown",
                        eob.procs.is_empty(),
                        "eob_procs",
                        &[("ProcNum", 80.0), ("ProcCode", 80.0), ("ProcDescript", 160.0), ("FeeBilled", 70.0), ("InsPaid", 70.0), ("PatPort", 70.0), ("Deduct", 70.0), ("Writeoff", 70.0)],
                        &eob.procs,
                        130.0,
                    );
                    ui.label(format!("Procedure adjustments total: {}", eob.proc_adj_sum));
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(420.0);
                            section(ui, "EOB Claim Adjudication Info", eob.adjudication.is_empty(), "eob_adjud", &[("Description", 210.0), ("Value", 200.0)], &eob.adjudication, 110.0);
                        });
                        ui.vertical(|ui| {
                            section(ui, "EOB Supplemental Info", eob.supplemental.is_empty(), "eob_supp", &[("Description", 280.0), ("Amt", 80.0)], &eob.supplemental, 110.0);
                        });
                    });
                });
                if !open {
                    vs.eob = None;
                }
                return Ok(());
            }
            if vs.raw {
                let mut open = true;
                let mut text = vs.v.message_text.clone();
                egui::Window::new("Raw Message").id(egui::Id::unique("era_raw")).default_size([700.0, 500.0]).open(&mut open).show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add(TextEdit::multiline(&mut text).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                    });
                });
                if !open {
                    vs.raw = false;
                }
                return Ok(());
            }
            let mut open = true;
            let (mut save, mut details, mut detach, mut find, mut delete, mut raw, mut goto_acct) = (false, false, false, false, false, false, false);
            let mut dbl: Option<usize> = None;
            let mut clicked: Option<(usize, bool)> = None;
            let rows = vs.v.claim_rows();
            let h = vs.v.header();
            let (sum_paid, sum_adj, calc) = vs.v.footer();
            let e = vs.v.era.clone();
            egui::Window::new("Electronic EOB - ERA 835").id(egui::Id::unique("era_view")).default_size([1100.0, 720.0]).max_width(1250.0).open(&mut open).show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.group(|ui| {
                        ui.set_width(300.0);
                        ui.label(RichText::new("Payer").strong());
                        ui.label(format!("{}   ID: {}", e.payer_name, e.payer_id));
                        ui.label(&e.payer_address);
                        ui.label(format!("{}, {} {}", e.payer_city, e.payer_state, e.payer_zip));
                        ui.label(format!("Contact: {}", e.payer_contact_info()));
                    });
                    ui.group(|ui| {
                        ui.set_width(250.0);
                        ui.label(RichText::new("Payee").strong());
                        ui.label(&e.payee_name);
                        ui.label(format!("Payee {}: {}", e.payee_id_type, e.payee_id));
                    });
                    ui.group(|ui| {
                        ui.set_width(360.0);
                        ui.label(RichText::new("Payment").strong());
                        ui.label(format!("Transaction: {}", e.transaction_handling_descript));
                        ui.label(format!("Method: {}", e.pay_method_descript));
                        ui.label(format!("Amount: {}    Acct ending in: {}", h.payment_amount, e.account_num_receiving));
                        ui.label(format!("Date effective: {}    Check# or Ref#: {}", h.date_effective, e.trans_ref_num));
                    });
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Claims Paid").strong());
                let cols: Vec<(&str, f32)> = vec![
                    ("Recd", 36.0),
                    ("Patient", 200.0),
                    ("DateService", 90.0),
                    ("Claim Identifier", 90.0),
                    ("Payor Control#", 90.0),
                    ("Status", 170.0),
                    ("ClaimFee", 70.0),
                    ("InsPaid", 70.0),
                    ("PatPort", 70.0),
                    ("Deduct", 70.0),
                    ("Writeoff", 70.0),
                ];
                let mut g = Grid::new("", &cols);
                for r in &rows {
                    g.add(cells(r.clone()));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 260.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = vs.selected.clone();
                let r = widgets::grid_with(&mut child, "era_claims", &g, |i| sel.contains(&i));
                let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                if let Some(i) = r.double_clicked {
                    dbl = Some(i);
                } else if let Some(i) = r.clicked {
                    clicked = Some((i, ctrl));
                }
                ui.horizontal(|ui| {
                    details = ui.button("Claim Details").clicked();
                    detach = ui.button("Detach").clicked();
                    find = ui.button("Find Claim Match").clicked();
                    goto_acct = ui.button("Go to Account").clicked();
                    ui.add_enabled(false, Button::new("Add Tracking Status")).on_disabled_hover_text("Not built yet.");
                    ui.separator();
                    ui.label(format!("Claims InsPaid: {sum_paid}   Provider Adjustments: {sum_adj}   Payment: {calc}"));
                });
                let none = e.prov_adjs.is_empty();
                ui.label(RichText::new(if none { "Provider Adjustments (None Reported)" } else { "Provider Adjustments" }).strong());
                let mut g = Grid::new("", &[("NPI", 88.0), ("FiscalPeriod", 80.0), ("Reason", 300.0), ("ReasonCode", 90.0), ("RefIdent", 80.0), ("AdjAmt", 80.0)]);
                for r in vs.v.prov_adj_rows() {
                    g.add(cells(r));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                widgets::grid(&mut child, "era_plb", &g, None);
                ui.horizontal(|ui| {
                    ui.label("Note");
                    ui.add(TextEdit::singleline(&mut vs.v.note).desired_width(500.0));
                });
                ui.horizontal(|ui| {
                    raw = ui.button("Raw Message").clicked();
                    ui.add_enabled(false, Button::new("Print")).on_disabled_hover_text("ERA sheets are not built yet.");
                    ui.add_enabled(false, Button::new("Preview")).on_disabled_hover_text("ERA sheets are not built yet.");
                    ui.add_enabled(false, Button::new("Auto Process")).on_disabled_hover_text("Processing ERA payments is not built yet.");
                    ui.add_enabled(false, Button::new("Batch")).on_disabled_hover_text("Finalizing ERA payments is not built yet.");
                    delete = ui.button("Delete").clicked();
                    ui.separator();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                });
            });
            if let Some((i, add)) = clicked {
                if add {
                    if let Some(k) = vs.selected.iter().position(|x| *x == i) {
                        vs.selected.remove(k);
                    } else {
                        vs.selected.push(i);
                    }
                } else {
                    vs.selected = vec![i];
                }
            }
            if let Some(i) = dbl {
                // Entering payments from the ERA is not built: the claim's EOB is shown read-only.
                match s.era_claim_eob(&vs.v, i) {
                    Ok(eob) => vs.eob = Some(eob),
                    Err(e) => st.notice = Some(e.0),
                }
            }
            if details {
                match vs.selected.first() {
                    None => st.notice = Some("Choose a claim paid before viewing details.".into()),
                    Some(&i) => match s.era_claim_eob(&vs.v, i) {
                        Ok(eob) => vs.eob = Some(eob),
                        Err(e) => st.notice = Some(e.0),
                    },
                }
            }
            if detach {
                let rows = vs.selected.clone();
                match s.era_detach_warning(&vs.v, &rows) {
                    Err(e) => st.notice = Some(e.0),
                    Ok(Some(w)) => st.ask = Some(Ask::Detach(w)),
                    Ok(None) => {
                        if let Err(e) = s.era_detach_rows(&mut vs.v, &rows) {
                            st.notice = Some(e.0);
                        }
                    }
                }
            }
            if find {
                let rows = vs.selected.clone();
                match s.era_find_claim_match(&mut vs.v, &rows) {
                    Ok(()) => st.notice = Some("Done".into()),
                    Err(e) => st.notice = Some(e.0),
                }
            }
            if goto_acct {
                match vs.selected.first().map(|&i| vs.v.era.claims[i].claim_num) {
                    None => {}
                    Some(n) if n != 0 => match s.db.select_one::<cd_model::Claim>(n) {
                        Ok(Some(c)) => goto = Some(c.pat_num),
                        _ => st.notice = Some("Patient could not be found.  Please manually attach to a claim and try again.".into()),
                    },
                    Some(_) => st.notice = Some("Patient could not be found.  Please manually attach to a claim and try again.".into()),
                }
            }
            if raw {
                vs.raw = true;
            }
            if delete {
                match s.era_delete_check(&vs.v) {
                    Ok(()) => st.ask = Some(Ask::Delete),
                    Err(e) => st.notice = Some(e.0),
                }
            }
            if save || !open {
                let r = if save { s.era_view_close(&mut vs.v) } else { s.era_view_closing(&mut vs.v) };
                match r {
                    Ok(()) => {
                        st.view = None;
                        if let Err(e) = st.fill(s) {
                            st.notice = Some(e);
                        }
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            }
            if let Some(p) = goto {
                self.select_patient_num(p)?;
                self.switch_module(super::shell::Module::Account)?;
            }
            return Ok(());
        }
        // The list.
        let mut open = true;
        let (mut refresh, mut close, mut import) = (false, false, false);
        let mut dbl: Option<usize> = None;
        let mut clicked: Option<usize> = None;
        egui::Window::new("Electronic EOBs - ERA 835s").id(egui::Id::unique("eras_list")).default_size([1000.0, 640.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Dates");
                ui.add(TextEdit::singleline(&mut st.filter.from).desired_width(85.0));
                ui.label("to");
                ui.add(TextEdit::singleline(&mut st.filter.to).desired_width(85.0));
                ui.separator();
                ui.label("Carrier");
                ui.add(TextEdit::singleline(&mut st.filter.carrier).desired_width(120.0));
                ui.label("Check/Trace #");
                ui.add(TextEdit::singleline(&mut st.filter.check_trace).desired_width(90.0));
                ui.label("Amount");
                ui.add(TextEdit::singleline(&mut st.filter.amount_min).desired_width(60.0));
                ui.label("to");
                ui.add(TextEdit::singleline(&mut st.filter.amount_max).desired_width(60.0));
                refresh = ui.button("Refresh").clicked();
            });
            ui.horizontal(|ui| {
                if st.show_statuses {
                    ui.label("Status");
                    for (i, stt) in STATUSES.iter().enumerate() {
                        if ui.checkbox(&mut st.status_on[i], stt.name()).changed() {
                            refresh = true;
                        }
                    }
                } else if ui.checkbox(&mut st.finalized_only, "Show Finalized Only").changed() {
                    refresh = true;
                }
                ui.separator();
                let name = st.clearinghouses.iter().find(|c| c.clearinghouse_num == st.import_from).map_or("(choose)".to_string(), |c| c.description.clone());
                ComboBox::from_id_salt("eras_ch").selected_text(name).show_ui(ui, |ui| {
                    for c in &st.clearinghouses {
                        ui.selectable_value(&mut st.import_from, c.clearinghouse_num, &c.description);
                    }
                });
                import = ui.button("Import Reports").on_hover_text("Import the report files in the clearinghouse's report folder").clicked();
                ui.add_enabled(false, Button::new("Auto Processed ERAs")).on_disabled_hover_text("The ERA auto processed report is not built yet.");
            });
            let mut cols: Vec<(&str, f32)> = vec![("Patient Name", 250.0), ("Carrier Name", 190.0), ("Status", 80.0), ("Date", 80.0), ("Amount", 80.0), ("Code", 40.0), ("Note", 250.0)];
            if !st.show_statuses {
                cols.remove(2);
            }
            let mut g = Grid::new("", &cols);
            for r in &st.rows {
                let mut c = r.cells();
                if !st.show_statuses {
                    c.remove(2);
                }
                g.add(cells(c));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height() - 34.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "eras_rows", &g, st.selected);
            if let Some(i) = r.double_clicked {
                dbl = Some(i);
            } else if let Some(i) = r.clicked {
                clicked = Some(i);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
        if let Some(i) = clicked {
            st.selected = Some(i);
        }
        if refresh {
            if let Err(e) = st.fill(s) {
                st.notice = Some(e);
            }
        }
        if import {
            match s.era_import_report_files(st.import_from) {
                Ok(msg) => {
                    if !msg.trim().is_empty() {
                        st.notice = Some(msg.trim().to_string());
                    }
                    if let Err(e) = st.fill(s) {
                        st.notice = Some(e);
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        if let Some(i) = dbl {
            if let Some(r) = st.rows.get(i) {
                match s.era_view_open(r.etrans.etrans_num) {
                    Ok(v) => st.view = Some(EraViewState { v, selected: vec![], eob: None, raw: false }),
                    Err(e) => {
                        st.notice = Some(e.0);
                        let _ = st.fill(s);
                    }
                }
            }
        }
        if !open || close {
            self.eras = None;
        }
        Ok(())
    }
}
