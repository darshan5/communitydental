//! The Edit Claim window (FormClaimEdit): the claim's lines, status, dates, providers and notes; Save, Delete, Cancel.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::claims::{ClaimFields, ClaimQuestion, ClaimSave, ClaimView, CLAIM_STATUSES};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

pub(super) struct ClaimWindow {
    pub view: ClaimView,
    pub fields: ClaimFields,
    pub question: Option<ClaimQuestion>,
    pub answered: Vec<ClaimQuestion>,
    pub confirm: Option<&'static str>,
    pub error: Option<String>,
    /// The procedures of a claim just made, for the secondary claims after Save.
    pub chosen: Vec<i64>,
}

impl Main {
    /// New Claim: the primary claim for the selected procedures (or those needing to be sent), then its window.
    pub(super) fn new_claim(&mut self, pat_num: i64, selected_procs: Vec<i64>) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let (made, chosen) = self.session.claims_create(pat_num, &selected_procs, true).map_err(|e| e.0)?;
        self.account = None;
        let view = self.session.claim_open(made[0], true).map_err(|e| e.0)?;
        let fields = self.session.claim_fields(&view);
        self.claim = Some(Box::new(ClaimWindow { view, fields, question: None, answered: vec![], confirm: None, error: None, chosen }));
        Ok(())
    }

    pub(super) fn edit_claim(&mut self, claim_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let view = self.session.claim_open(claim_num, false).map_err(|e| e.0)?;
        let fields = self.session.claim_fields(&view);
        self.claim = Some(Box::new(ClaimWindow { view, fields, question: None, answered: vec![], confirm: None, error: None, chosen: vec![] }));
        Ok(())
    }

    pub(super) fn show_claim(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = &mut self.claim else { return Ok(()) };
        let s = &mut self.session;
        let mut closed = false;
        let mut saved_new = false;
        if let Some(q) = w.question {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("claim_q")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(q.text());
                ui.horizontal(|ui| {
                    let (y, n) = if q == ClaimQuestion::NotFinalized { ("Yes", "No") } else { ("OK", "Cancel") };
                    if ui.button(y).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(n).clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => return Ok(()),
                Some(false) => {
                    w.question = None;
                    w.answered.clear();
                    return Ok(());
                }
                Some(true) => {
                    w.question = None;
                    w.answered.push(q);
                    s.db.ensure_connected().map_err(|e| e.to_string())?;
                    match s.claim_save(&mut w.view, &w.fields, &w.answered) {
                        Ok(ClaimSave::Done) => {
                            closed = true;
                            saved_new = w.view.is_new;
                        }
                        Ok(ClaimSave::Ask(q2)) => w.question = Some(q2),
                        Err(e) => w.error = Some(e.0),
                    }
                }
            }
        } else if let Some(text) = w.confirm {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("claim_confirm")).show(ctx, |ui| {
                ui.label(text);
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => return Ok(()),
                Some(false) => w.confirm = None,
                Some(true) => {
                    w.confirm = None;
                    s.db.ensure_connected().map_err(|e| e.to_string())?;
                    let r = if text == "Delete Claim?" { s.claim_delete(&mut w.view, &w.fields) } else { s.claim_cancel_new(&w.view) };
                    match r {
                        Ok(()) => closed = true,
                        Err(e) => w.error = Some(e.0),
                    }
                }
            }
        } else {
            let (mut save, mut delete, mut cancel) = (false, false, false);
            let v = &w.view;
            let f = &mut w.fields;
            egui::Modal::new(egui::Id::unique("claim_edit")).show(ctx, |ui| {
                ui.set_min_width(980.0);
                ui.set_max_width(980.0);
                let name = cd_core::format::name_lf(&v.patient.l_name, &v.patient.f_name, &v.patient.preferred, &v.patient.middle_i);
                ui.label(RichText::new(format!("Edit Claim - {name}")).strong().size(15.0));
                ui.horizontal_top(|ui| {
                    egui::Grid::new("claim_left").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Claim Status");
                        let name = CLAIM_STATUSES.iter().find(|(c, _)| *c == f.status).map_or("", |(_, n)| *n);
                        ComboBox::from_id_salt("claim_status").width(180.0).selected_text(name).show_ui(ui, |ui| {
                            for (c, n) in CLAIM_STATUSES {
                                if c == "I" && v.old.claim_status != "I" {
                                    continue;
                                }
                                ui.selectable_value(&mut f.status, c.to_string(), n);
                            }
                        });
                        ui.end_row();
                        for (label, value) in [("Date of Service", &mut f.date_service), ("Date Sent", &mut f.date_sent), ("Date Received", &mut f.date_received)] {
                            ui.label(label);
                            ui.add(TextEdit::singleline(value).desired_width(100.0));
                            ui.end_row();
                        }
                        let prov = |ui: &mut egui::Ui, id: &str, value: &mut i64| {
                            let name = v.providers.iter().find(|p| p.prov_num == *value).map_or(String::new(), |p| p.abbr.clone());
                            ComboBox::from_id_salt(id).width(180.0).selected_text(name).show_ui(ui, |ui| {
                                for p in &v.providers {
                                    ui.selectable_value(value, p.prov_num, &p.abbr);
                                }
                            });
                        };
                        ui.label("Treating Provider");
                        prov(ui, "claim_pt", &mut f.prov_treat);
                        ui.end_row();
                        ui.label("Billing Provider");
                        prov(ui, "claim_pb", &mut f.prov_bill);
                        ui.end_row();
                    });
                    egui::Grid::new("claim_right").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Carrier");
                        ui.label(&v.carrier);
                        ui.end_row();
                        ui.label("Type");
                        ui.label(match v.claim.claim_type.as_str() {
                            "P" => "Primary",
                            "S" => "Secondary",
                            "Cap" => "Capitation",
                            t => t,
                        });
                        ui.end_row();
                        ui.label("Relationship");
                        let rel = ["Self", "Spouse", "Child", "Employee", "HandicapDep", "SignifOther", "InjuredPlaintiff", "LifePartner", "Dependent"];
                        ComboBox::from_id_salt("claim_rel").width(160.0).selected_text(rel.get(f.pat_relat as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                            for (i, r) in rel.iter().enumerate() {
                                ui.selectable_value(&mut f.pat_relat, i as i64, *r);
                            }
                        });
                        ui.end_row();
                        for (label, value) in [("Claim Identifier", &mut f.claim_identifier), ("Prior Auth", &mut f.prior_auth), ("Ref Num", &mut f.ref_num)] {
                            ui.label(label);
                            ui.add(TextEdit::singleline(value).desired_width(180.0));
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(4.0);
                let mut g = cd_core::grid::Grid::new(
                    "Procedures",
                    &[("Date", 75.0), ("Prov", 45.0), ("Code", 55.0), ("Tth", 30.0), ("Surf", 40.0), ("Description", 210.0), ("Fee", 60.0), ("Ins Est", 60.0), ("Ded", 50.0), ("Ins Pay", 60.0), ("Writeoff", 60.0), ("Status", 45.0)],
                );
                for r in &v.rows {
                    g.add(cd_core::grid::cells(r.clone()));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(960.0, 230.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                widgets::grid(&mut child, "claim_procs", &g, None);
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "Totals:  Fee {:.2}   Est {:.2}   Ded {:.2}   Paid {:.2}   Writeoff {:.2}",
                        v.claim.claim_fee, v.claim.ins_pay_est, v.claim.ded_applied, v.claim.ins_pay_amt, v.claim.write_off
                    ));
                });
                ui.label("Claim Note");
                ui.add(TextEdit::multiline(&mut f.note).desired_width(960.0).desired_rows(3));
                ui.weak("Receiving payments (By Procedure, By Total), insurance checks, sending, printing, attachments and the other tabs are not built yet. Electronic claim data checks are not run.");
                if let Some(e) = &w.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    delete = ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if delete {
                w.confirm = Some(if w.view.is_new { "Changes will be lost.  Continue anyway?" } else { "Delete Claim?" });
            }
            if cancel {
                if w.view.is_new {
                    w.confirm = Some("Changes will be lost.  Continue anyway?");
                } else {
                    closed = true;
                }
            }
            if save {
                w.error = None;
                w.answered.clear();
                s.db.ensure_connected().map_err(|e| e.to_string())?;
                match s.claim_save(&mut w.view, &w.fields, &w.answered) {
                    Ok(ClaimSave::Done) => {
                        closed = true;
                        saved_new = w.view.is_new;
                    }
                    Ok(ClaimSave::Ask(q)) => w.question = Some(q),
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        if closed {
            let w = self.claim.take().unwrap();
            if saved_new {
                // The secondary and tertiary claims follow the primary's Save.
                if let Err(e) = self.session.claims_create_rest(w.view.claim.pat_num, &w.chosen) {
                    self.info = Some(e.0);
                }
            }
            self.account = None;
        }
        Ok(())
    }
}
