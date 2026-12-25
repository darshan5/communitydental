//! The Edit Claim window (FormClaimEdit): the claim's lines, status, dates, providers and notes; Save, Delete, Cancel.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::claims::{ClaimFields, ClaimQuestion, ClaimSave, ClaimView, ClaimsCreated, CLAIM_STATUSES};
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
    /// The insurance payment window (By Procedure), and whether its overpaid warning was answered OK.
    pub pay: Option<(Vec<cd_core::claims::PayLine>, bool)>,
    pub pay_question: Option<String>,
    /// The allowed fee question while saving a payment, and its answer once given.
    pub allowed_question: Option<String>,
    pub allowed_answer: Option<bool>,
    pub mark_all_question: bool,
    /// A payment was entered in this window (24.3's _isPaymentEntered).
    pub payment_entered: bool,
    /// After Save of a received claim: the unsent secondary claims prompt.
    pub secondary_prompt: bool,
    /// Finalize Payment: the check, its boxes, and which window shows (false: the check, true: the batch).
    pub check: Option<(cd_core::claims::CheckView, cd_core::claims::CheckFields, bool)>,
    pub check_question: Option<String>,
    pub batch_cancel_question: bool,
    pub stamp: chrono::NaiveDateTime,
    /// By Total: the amount box (InputBox) while it shows, and whether the payment window came from By Total.
    pub total_input: Option<String>,
    pub pay_total: bool,
    /// The payment window holds new supplemental lines (Cancel deletes them).
    pub pay_supp: bool,
    /// The procedure rows selected (Ctrl+click adds), as 24.3's gridProc selection.
    pub picked: Vec<usize>,
    /// The claim preview (Preview).
    pub preview: Option<super::claim_print::Preview>,
}

/// Making claims while 24.3's $0 procedure question is open: what was asked for and the answers so far.
pub struct CreatePending {
    pub pat_num: i64,
    pub selected: Vec<i64>,
    /// The secondary and tertiary claims after the primary's window (claims_create_rest).
    pub rest: bool,
    pub answers: Vec<bool>,
    pub question: String,
    pub notices: Vec<String>,
    /// How many notices were shown already (with an earlier question).
    pub shown: usize,
}

impl Main {
    /// New Claim: the primary claim for the selected procedures (or those needing to be sent), then its window.
    pub(super) fn new_claim(&mut self, pat_num: i64, selected_procs: Vec<i64>) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        self.claim_create_step(CreatePending { pat_num, selected: selected_procs, rest: false, answers: vec![], question: String::new(), notices: vec![], shown: 0 })
    }

    /// Making claims with the answers so far: the next question, or the claims made (the primary's window opens; after
    /// it, the secondary and tertiary claims are made with their own questions).
    fn claim_create_step(&mut self, mut p: CreatePending) -> Outcome<()> {
        let r = if p.rest {
            self.session.claims_create_rest_answered(p.pat_num, &p.selected, &p.answers)
        } else {
            self.session.claims_create_answered(p.pat_num, &p.selected, true, &p.answers)
        };
        match r.map_err(|e| e.0)? {
            ClaimsCreated::Ask { question, notices } => {
                // The notices not shown yet go with this question.
                p.question = question;
                p.notices = notices.into_iter().skip(p.shown).collect();
                self.claim_create = Some(p);
                Ok(())
            }
            ClaimsCreated::Failed { error, notices } => {
                let mut all: Vec<String> = notices.into_iter().skip(p.shown).collect();
                all.push(error);
                Err(all.join("\r\n"))
            }
            ClaimsCreated::Made { made, chosen, notices } => {
                let fresh: Vec<String> = notices.into_iter().skip(p.shown).collect();
                if !fresh.is_empty() {
                    self.info = Some(fresh.join("\r\n"));
                }
                if p.rest {
                    return Ok(());
                }
                self.account = None;
                if made.is_empty() {
                    return Ok(());
                }
                self.claim_window_new(made[0], chosen)
            }
        }
    }

    /// The question for making claims (OK/Cancel, as 24.3's message box), with the notices shown before it.
    pub(super) fn show_claim_create(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(p) = &self.claim_create else { return Ok(()) };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("claim_create_q")).show(ctx, |ui| {
            ui.set_width(460.0);
            for n in &p.notices {
                ui.label(n.trim_end());
                ui.add_space(6.0);
            }
            ui.label(&p.question);
            ui.add_space(8.0);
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
        let mut p = self.claim_create.take().unwrap();
        p.answers.push(yes);
        // The notices were shown with the question.
        p.shown += p.notices.len();
        p.notices.clear();
        p.question.clear();
        self.claim_create_step(p)
    }

    fn claim_window_new(&mut self, claim_num: i64, chosen: Vec<i64>) -> Outcome<()> {
        let made = [claim_num];
        let view = self.session.claim_open(made[0], true).map_err(|e| e.0)?;
        self.session.claim_shown_automation(&view).map_err(|e| e.0)?;
        let fields = self.session.claim_fields(&view);
        self.claim = Some(Box::new(ClaimWindow { view, fields, question: None, answered: vec![], confirm: None, error: None, chosen, pay: None, pay_question: None, allowed_question: None, allowed_answer: None, mark_all_question: false, payment_entered: false, secondary_prompt: false, check: None, check_question: None, batch_cancel_question: false, stamp: Default::default(), total_input: None, pay_total: false, pay_supp: false, picked: vec![], preview: None }));
        Ok(())
    }

    pub(super) fn edit_claim(&mut self, claim_num: i64) -> Outcome<()> {
        self.open_claim_window(claim_num, false)
    }

    /// The Edit Claim window for a claim; `is_new` for one just made (Cancel deletes it).
    pub(super) fn open_claim_window(&mut self, claim_num: i64, is_new: bool) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let view = self.session.claim_open(claim_num, is_new).map_err(|e| e.0)?;
        self.session.claim_shown_automation(&view).map_err(|e| e.0)?;
        let fields = self.session.claim_fields(&view);
        self.claim = Some(Box::new(ClaimWindow { view, fields, question: None, answered: vec![], confirm: None, error: None, chosen: vec![], pay: None, pay_question: None, allowed_question: None, allowed_answer: None, mark_all_question: false, payment_entered: false, secondary_prompt: false, check: None, check_question: None, batch_cancel_question: false, stamp: Default::default(), total_input: None, pay_total: false, pay_supp: false, picked: vec![], preview: None }));
        Ok(())
    }

    pub(super) fn show_claim(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.claim_create.is_some() {
            return self.show_claim_create(ctx);
        }
        let Some(w) = &mut self.claim else { return Ok(()) };
        let s = &mut self.session;
        let mut closed = false;
        let mut saved_new = false;
        // The secondary claims prompt after saving a received claim (PromptForPrimaryOrSecondaryClaim).
        if w.secondary_prompt {
            let mut choice: Option<bool> = None;
            let force = s.db.pref("ClaimPrimaryRecievedForceSecondaryStatus").ok().flatten().as_deref() == Some("1");
            egui::Modal::new(egui::Id::unique("claim_sec_prompt")).show(ctx, |ui| {
                ui.label(RichText::new("Outstanding secondary claims").strong());
                ui.label("There is at least one unsent secondary claim for the received procedures.\r\nWould you like to:");
                if ui.button("Change the claim status to 'Waiting to send'").clicked() {
                    choice = Some(true);
                }
                ui.add_enabled(false, Button::new("Send secondary claim(s) now")).on_disabled_hover_text("Sending claims is not built yet in this program.");
                ui.add_enabled(false, Button::new("Print secondary claim(s) now")).on_disabled_hover_text("Printing claims is not built yet in this program.");
                if !force && ui.button("Do nothing").clicked() {
                    choice = Some(false);
                }
            });
            if let Some(c) = choice {
                let v = w.view.clone();
                if let Err(e) = s.claim_received_followup(&v, c) {
                    self.info = Some(e.0);
                }
                self.claim = None;
                self.account = None;
            }
            return Ok(());
        }
        // The claim preview: after it closes the claim is read again (its status will have changed to sent).
        if let Some(pv) = w.preview.as_mut() {
            if super::claim_print::show_preview(ctx, s, pv) == super::claim_print::PreviewDone::Closed {
                w.preview = None;
                match s.claim_open(w.view.claim.claim_num, w.view.is_new) {
                    Ok(v) => {
                        w.fields = s.claim_fields(&v);
                        w.view = v;
                    }
                    Err(_) => {
                        self.info = Some("Claim has been deleted by another user.".into());
                        self.claim = None;
                    }
                }
            }
            return Ok(());
        }
        if let Some(text) = w.pay_question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("claim_pay_q")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(RichText::new("Overpaid Procedure Warning").strong());
                ui.label(&text);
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
                Some(false) => w.pay_question = None,
                Some(true) => {
                    w.pay_question = None;
                    if let Some((_, ok)) = &mut w.pay {
                        *ok = true;
                    }
                    w.pay_save_requested(s);
                }
            }
            return Ok(());
        }
        if let Some(text) = w.allowed_question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("claim_allowed_q")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(&text);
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
            w.allowed_question = None;
            w.allowed_answer = Some(yes);
            w.pay_save_requested(s);
            return Ok(());
        }
        if w.mark_all_question {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("claim_markall_q")).show(ctx, |ui| {
                ui.label("Not all claim procedures on the claim are marked received. Would you like to mark them all as received?");
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                w.mark_all_question = false;
                if a {
                    if let Err(e) = s.claim_mark_all_received(&mut w.view) {
                        w.error = Some(e.0);
                    }
                }
            }
            return Ok(());
        }
        if w.check.is_some() {
            return self.show_check(ctx);
        }
        if let Some(t) = &mut w.total_input {
            let (mut ok, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("claim_total_amt")).show(ctx, |ui| {
                ui.label("Please enter an amount: ");
                let r = ui.add(TextEdit::singleline(t).desired_width(160.0));
                r.request_focus();
                ok = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if let Some(e) = &w.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if cancel {
                w.total_input = None;
                w.error = None;
            } else if ok {
                let amount = t.clone();
                match s.claim_pay_by_total(&w.view, &amount) {
                    Ok(lines) => {
                        w.error = None;
                        w.total_input = None;
                        w.pay_total = true;
                        w.pay_supp = false;
                        w.pay = Some((lines, false));
                    }
                    Err(e) => w.error = Some(e.0),
                }
            }
            return Ok(());
        }
        if w.pay.is_some() {
            let mut save = false;
            let mut cancel = false;
            let preauth = w.view.claim.claim_type == "PreAuth";
            if let (true, Some((lines, _))) = (preauth, &mut w.pay) {
                // FormClaimPayPreAuth: the estimate and remarks of each line.
                egui::Modal::new(egui::Id::unique("claim_pay_preauth")).show(ctx, |ui| {
                    ui.set_min_width(640.0);
                    ui.label(RichText::new("Enter Estimate").strong().size(15.0));
                    egui::Grid::new("preauth_lines").num_columns(6).striped(true).spacing([6.0, 4.0]).show(ui, |ui| {
                        for h in ["Code", "Tth", "Description", "Fee", "Estimate", "Remarks"] {
                            ui.strong(h);
                        }
                        ui.end_row();
                        for l in lines.iter_mut() {
                            ui.label(&l.code);
                            ui.label(&l.tooth);
                            ui.label(&l.descript);
                            ui.label(format!("{:.2}", l.fee_total));
                            ui.add(TextEdit::singleline(&mut l.ins_pay).desired_width(60.0));
                            ui.add(TextEdit::singleline(&mut l.remarks).desired_width(170.0));
                            ui.end_row();
                        }
                    });
                    let total: f64 = lines.iter().map(|l| l.ins_pay.trim().parse::<f64>().unwrap_or(0.0)).sum();
                    ui.label(format!("Total  {total:.2}"));
                    if let Some(e) = &w.error {
                        ui.colored_label(Color32::DARK_RED, e);
                    }
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                            save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                        });
                    });
                });
            } else if let Some((lines, _)) = &mut w.pay {
                egui::Modal::new(egui::Id::unique("claim_pay_total")).show(ctx, |ui| {
                    ui.set_min_width(900.0);
                    ui.set_max_width(900.0);
                    ui.label(RichText::new("Enter Payment").strong().size(15.0));
                    egui::Grid::new("pay_lines").num_columns(9).striped(true).spacing([6.0, 4.0]).show(ui, |ui| {
                        for h in ["Code", "Tth", "Description", "Fee", "Deduct", "Allowed", "Ins Pay", "Write-off", "Remarks"] {
                            ui.strong(h);
                        }
                        ui.end_row();
                        for l in lines.iter_mut() {
                            ui.label(&l.code);
                            ui.label(&l.tooth);
                            ui.label(&l.descript);
                            ui.label(format!("{:.2}", l.fee_total));
                            ui.add(TextEdit::singleline(&mut l.ded).desired_width(60.0));
                            ui.add(TextEdit::singleline(&mut l.allowed).desired_width(60.0));
                            ui.add(TextEdit::singleline(&mut l.ins_pay).desired_width(60.0));
                            ui.add(TextEdit::singleline(&mut l.write_off).desired_width(60.0));
                            ui.add(TextEdit::singleline(&mut l.remarks).desired_width(150.0));
                            ui.end_row();
                        }
                    });
                    let tot = |f: &dyn Fn(&cd_core::claims::PayLine) -> &str| lines.iter().map(|l| f(l).trim().parse::<f64>().unwrap_or(0.0)).sum::<f64>();
                    ui.label(format!("Totals:  Deduct {:.2}   Ins Pay {:.2}   Write-off {:.2}", tot(&|l| &l.ded), tot(&|l| &l.ins_pay), tot(&|l| &l.write_off)));
                    if let Some(e) = &w.error {
                        ui.colored_label(Color32::DARK_RED, e);
                    }
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                            save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                        });
                    });
                });
            }
            if cancel {
                let lines = w.pay.take().map(|p| p.0).unwrap_or_default();
                w.error = None;
                if w.pay_supp {
                    w.pay_supp = false;
                    if let Err(e) = s.claim_pay_supp_cancel(&mut w.view, &lines) {
                        w.error = Some(e.0);
                    }
                }
            }
            if save {
                w.error = None;
                w.pay_save_requested(s);
            }
            return Ok(());
        }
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
                    match s.claim_save_as(&mut w.view, &w.fields, &w.answered, w.payment_entered) {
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
                    let r = if text != "Changes will be lost.  Continue anyway?" { s.claim_delete(&mut w.view, &w.fields) } else { s.claim_cancel_new(&w.view) };
                    match r {
                        Ok(()) => closed = true,
                        Err(e) => w.error = Some(e.0),
                    }
                }
            }
        } else {
            let (mut save, mut delete, mut cancel, mut by_proc, mut finalize, mut by_total, mut supp, mut split, mut batch) = (false, false, false, false, false, false, false, false, false);
            let (mut print, mut preview) = (false, false);
            let mut status_refused = false;
            let v = &w.view;
            let f = &mut w.fields;
            egui::Modal::new(egui::Id::unique("claim_edit")).show(ctx, |ui| {
                ui.set_min_width(980.0);
                ui.set_max_width(980.0);
                let name = cd_core::format::name_lf(&v.patient.l_name, &v.patient.f_name, &v.patient.preferred, &v.patient.middle_i);
                let preauth = v.claim.claim_type == "PreAuth";
                let title = if preauth { "Edit Preauthorization" } else { "Edit Claim" };
                ui.label(RichText::new(format!("{title} - {name}")).strong().size(15.0));
                ui.horizontal_top(|ui| {
                    egui::Grid::new("claim_left").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Claim Status");
                        let name = CLAIM_STATUSES.iter().find(|(c, _)| *c == f.status).map_or("", |(_, n)| *n);
                        let before = f.status.clone();
                        ComboBox::from_id_salt("claim_status").width(180.0).selected_text(name).show_ui(ui, |ui| {
                            for (c, n) in CLAIM_STATUSES {
                                if c == "I" && v.old.claim_status != "I" {
                                    continue;
                                }
                                ui.selectable_value(&mut f.status, c.to_string(), n);
                            }
                        });
                        if preauth && f.status == "R" && before != "R" {
                            // comboClaimStatus_SelectionChangeCommitted on a preauthorization.
                            f.status = before;
                            status_refused = true;
                        }
                        ui.end_row();
                        for (label, value) in [("Date of Service", &mut f.date_service), ("Date Sent", &mut f.date_sent), ("Date Received", &mut f.date_received)] {
                            if preauth && label == "Date of Service" {
                                continue;
                            }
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
                let picked = w.picked.clone();
                let r = widgets::grid_with(&mut child, "claim_procs", &g, |i| picked.contains(&i));
                if let Some(i) = r.clicked {
                    if ui.input(|x| x.modifiers.command) {
                        if let Some(k) = w.picked.iter().position(|x| *x == i) {
                            w.picked.remove(k);
                        } else {
                            w.picked.push(i);
                            w.picked.sort();
                        }
                    } else {
                        w.picked = vec![i];
                    }
                }
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "Totals:  Fee {:.2}   Est {:.2}   Ded {:.2}   Paid {:.2}   Writeoff {:.2}",
                        v.claim.claim_fee, v.claim.ins_pay_est, v.claim.ded_applied, v.claim.ins_pay_amt, v.claim.write_off
                    ));
                });
                ui.label(if preauth { "Preauth Note (this will show on the preauth when submitted)" } else { "Claim Note" });
                super::spell::note(ui, &mut f.note, |t| t.desired_width(960.0).desired_rows(3));
                ui.horizontal(|ui| {
                    // groupEnterPayment is off on a new claim.
                    ui.label(if preauth { "Enter Estimate" } else { "Enter Payment" });
                    let hover = if preauth { "Enter the estimate line by line" } else { "Receive the payment line by line" };
                    by_proc = ui.add_enabled(!v.is_new, Button::new("By Procedure").min_size(vec2(95.0, 22.0))).on_hover_text(hover).on_disabled_hover_text("Save the claim first.").clicked();
                    if !preauth {
                        by_total = ui.add_enabled(!v.is_new, Button::new("By Total").min_size(vec2(95.0, 22.0))).on_hover_text("Receive one amount, spread over the procedures").clicked();
                        split = ui.add(Button::new("Split Claim").min_size(vec2(95.0, 22.0))).on_hover_text("Move the selected procedures to a new claim").clicked();
                        supp = ui.add_enabled(!v.is_new, Button::new("Supplemental").min_size(vec2(95.0, 22.0))).on_hover_text("An additional payment on the selected received procedures").clicked();
                        ui.separator();
                        finalize = ui.add(Button::new("Finalize Payment - This Claim Only")).clicked();
                        batch = ui.add(Button::new("Batch")).on_hover_text("Finalize every received claim's unattached payments on one check").clicked();
                    }
                });
                ui.weak("Sending, attachments and the other tabs are not built yet. Electronic claim data checks are not run.");
                if let Some(e) = &w.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    delete = ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                    ui.separator();
                    preview = ui.add(Button::new("Preview").min_size(vec2(75.0, 24.0))).on_hover_text("Preview the claim on its claim form").clicked();
                    print = ui.add(Button::new("Print").min_size(vec2(75.0, 24.0))).on_hover_text("Print the claim on its claim form, and mark it sent").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if finalize || batch {
                w.error = None;
                w.stamp = w.view.claim.sec_date_t_edit;
                s.db.ensure_connected().map_err(|e| e.to_string())?;
                match s.claim_finalize_start(&mut w.view, &w.fields, !batch) {
                    Ok(c) => {
                        let f = s.check_fields(&c);
                        w.check = Some((c, f, false));
                    }
                    Err(e) => w.error = Some(e.0),
                }
            }
            if status_refused {
                w.error = Some("Claim Status can only be marked as 'Received' by using the 'By Procedure' button.".into());
            }
            if split {
                w.error = None;
                s.db.ensure_connected().map_err(|e| e.to_string())?;
                let picked = w.picked.clone();
                match s.claim_split(&mut w.view, &w.fields, &picked) {
                    Ok(_) => {
                        w.picked.clear();
                        w.fields = s.claim_fields(&w.view);
                    }
                    Err(e) => w.error = Some(e.0),
                }
            }
            if supp {
                w.error = None;
                match s.claim_pay_supp(&w.view, &w.picked) {
                    Ok(lines) => {
                        w.pay_total = false;
                        w.pay_supp = true;
                        w.pay = Some((lines, false));
                    }
                    Err(e) => w.error = Some(e.0),
                }
            }
            if by_total {
                w.error = None;
                w.total_input = Some(String::new());
            }
            if by_proc {
                w.error = None;
                let picked = w.picked.clone();
                match s.claim_pay_by_proc(&w.view, &picked) {
                    Ok(lines) => {
                        w.pay_total = false;
                        w.pay_supp = false;
                        w.pay = Some((lines, false));
                    }
                    Err(e) => w.error = Some(e.0),
                }
            }
            if print || preview {
                w.error = None;
                s.db.ensure_connected().map_err(|e| e.to_string())?;
                let r = (|| -> Result<bool, String> {
                    s.require(cd_model::EnumPermType::ClaimSend).map_err(|e| e.0)?;
                    if preview {
                        // butPreview_Click: the log entry, UpdateClaim, then the preview.
                        s.claim_preview_log(w.view.claim.claim_num, &w.view.old.claim_status).map_err(|e| e.0)?;
                        s.claim_print_save(&mut w.view, &mut w.fields, false).map_err(|e| e.0)?;
                        w.preview = Some(super::claim_print::open_preview(s, w.view.claim.claim_num)?);
                        return Ok(false);
                    }
                    // ButPrint_Click: the date sent today when blank, UpdateClaim, print, sent or printed unless the
                    // user may not change this sent claim, the log entry, SaveCleanup.
                    let refused = s.claim_sent_edit_refused(&w.view);
                    let stamp = s.claim_print_save(&mut w.view, &mut w.fields, true).map_err(|e| e.0)?;
                    let p = s.claim_print_prepare(w.view.claim.claim_num, None).map_err(|e| e.0)?;
                    let title = cd_core::Session::claim_print_text(&p);
                    if !super::claim_print::print_claim(s, &p, &title, w.view.patient.pat_num)? {
                        return Ok(false);
                    }
                    s.claim_printed_from_edit(w.view.claim.claim_num, !refused, stamp).map_err(|e| e.0)?;
                    s.claim_print_cleanup(&mut w.view, stamp).map_err(|e| e.0)?;
                    Ok(true)
                })();
                match r {
                    Ok(true) => {
                        closed = true;
                        saved_new = w.view.is_new;
                    }
                    Ok(false) => {}
                    Err(e) => w.error = Some(e),
                }
            }
            if delete {
                let era = !w.view.is_new && s.claim_era_attached(w.view.claim.claim_num).unwrap_or(false);
                w.confirm = Some(if w.view.is_new {
                    "Changes will be lost.  Continue anyway?"
                } else if w.view.claim.claim_type == "PreAuth" {
                    if era {
                        "This claim is attached to at least one ERA.\r\nDeleting the claim will unassociate this claim from the ERA.\r\nDelete PreAuthorization?"
                    } else {
                        "Delete PreAuthorization?"
                    }
                } else if era {
                    "This claim is attached to at least one ERA.\r\nDeleting the claim will unassociate this claim from the ERA\r\nand the associated ERA will need to be edited before it can be Finalized.\r\nDelete Claim?"
                } else {
                    "Delete Claim?"
                });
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
                match s.claim_save_as(&mut w.view, &w.fields, &w.answered, w.payment_entered) {
                    Ok(ClaimSave::Done) => {
                        closed = true;
                        saved_new = w.view.is_new;
                    }
                    Ok(ClaimSave::Ask(q)) => w.question = Some(q),
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        // A received claim with a payment entered: the secondary claims prompt first.
        if closed && w.payment_entered && w.fields.status == "R" && w.view.claim.claim_type != "PreAuth" {
            let prompt = s.db.pref("PromptForSecondaryClaim").ok().flatten().as_deref() == Some("1") && !s.claim_secondaries_waiting(w.view.claim.claim_num).map_err(|e| e.0)?.is_empty();
            if prompt {
                w.secondary_prompt = true;
                return Ok(());
            }
            let v = w.view.clone();
            if let Err(e) = s.claim_received_followup(&v, false) {
                self.info = Some(e.0);
            }
        }
        if closed {
            let w = self.claim.take().unwrap();
            if saved_new && w.view.claim.claim_type != "PreAuth" {
                // The secondary and tertiary claims follow the primary's Save.
                let p = CreatePending { pat_num: w.view.claim.pat_num, selected: w.chosen.clone(), rest: true, answers: vec![], question: String::new(), notices: vec![], shown: 0 };
                if let Err(e) = self.claim_create_step(p) {
                    self.info = Some(e);
                }
            }
            self.account = None;
            // ModuleSelected: the Treatment Plan module reloads (its preauthorizations and estimates).
            self.treat_plan = None;
        }
        Ok(())
    }
}

impl ClaimWindow {
    /// FormClaimPayTotal's Save, then By Procedure's end: the claim shows Received with today's date.
    fn pay_save_requested(&mut self, s: &mut cd_core::Session) {
        let Some((mut lines, ok)) = self.pay.take() else { return };
        if s.db.ensure_connected().is_err() {
            self.pay = Some((lines, ok));
            return;
        }
        if self.view.claim.claim_type == "PreAuth" {
            match s.claim_pay_preauth_save(&mut self.view, &mut lines) {
                Ok(()) => {
                    self.payment_entered = true;
                    self.picked.clear();
                    self.fields.status = "R".into();
                    if self.fields.date_received.trim().is_empty() {
                        self.fields.date_received = cd_core::format::short_date(s.today());
                    }
                    self.mark_all_question = self.view.claim_procs.iter().any(|c| c.status == cd_model::ClaimProcStatus::NotReceived && !c.is_overpay);
                }
                Err(e) => {
                    self.error = Some(e.0);
                    self.pay = Some((lines, ok));
                }
            }
            return;
        }
        let allowed = self.allowed_answer;
        let r = s.claim_pay_save_answered(&mut self.view, &mut lines, ok, allowed, self.pay_supp || self.pay_total);
        if !matches!(r, Ok(cd_core::claims::PaySave::AskAllowed(_))) {
            self.allowed_answer = None;
        }
        match r {
            Ok(cd_core::claims::PaySave::AskCredits(t)) => {
                self.pay_question = Some(t);
                self.pay = Some((lines, ok));
            }
            Ok(cd_core::claims::PaySave::AskAllowed(t)) => {
                self.allowed_question = Some(t);
                self.pay = Some((lines, ok));
            }
            Ok(cd_core::claims::PaySave::Done { .. }) if self.pay_supp => {
                // MakeSuppPayment: the payment is entered; the status stays.
                self.pay_supp = false;
                self.payment_entered = true;
                self.picked.clear();
            }
            Ok(cd_core::claims::PaySave::Done { not_all_received }) => {
                self.payment_entered = true;
                self.picked.clear();
                self.fields.status = "R".into();
                if self.fields.date_received.trim().is_empty() {
                    self.fields.date_received = cd_core::format::short_date(s.today());
                }
                self.mark_all_question = not_all_received;
            }
            Err(e) => {
                self.error = Some(e.0);
                self.pay = Some((lines, ok));
            }
        }
    }
}

impl Main {
    /// The insurance check (FormClaimPayEdit) and then the batch window (FormClaimPayBatch) while finalizing.
    fn show_check(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = &mut self.claim else { return Ok(()) };
        let s = &mut self.session;
        if let Some(q) = w.check_question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("check_q")).show(ctx, |ui| {
                ui.set_max_width(460.0);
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
            match answer {
                None => {}
                Some(false) => w.check_question = None,
                Some(true) => {
                    w.check_question = None;
                    if let Some((c, f, batch)) = &mut w.check {
                        match s.check_save(c, f, true) {
                            Ok(_) => *batch = true,
                            Err(e) => w.error = Some(e.0),
                        }
                    }
                }
            }
            return Ok(());
        }
        if w.batch_cancel_question {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("batch_cancel_q")).show(ctx, |ui| {
                ui.label("Delete this payment?");
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => {}
                Some(false) => w.batch_cancel_question = false,
                Some(true) => {
                    w.batch_cancel_question = false;
                    if let Some((c, _, _)) = w.check.take() {
                        if let Err(e) = s.check_cancel(&c, true) {
                            w.error = Some(e.0);
                        }
                    }
                }
            }
            return Ok(());
        }
        let Some((c, f, batch)) = &mut w.check else { return Ok(()) };
        let (mut save, mut cancel) = (false, false);
        if !*batch {
            egui::Modal::new(egui::Id::unique("check_edit")).show(ctx, |ui| {
                ui.set_min_width(460.0);
                ui.label(RichText::new("Edit Insurance Payment").strong().size(15.0));
                egui::Grid::new("check_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    for (l, v) in [("Payment Date", &mut f.date), ("Date Issued", &mut f.date_issued), ("Amount", &mut f.amount), ("Check #", &mut f.check_num), ("Bank-Branch", &mut f.bank_branch), ("Carrier Name", &mut f.carrier)] {
                        ui.label(l);
                        ui.add(TextEdit::singleline(v).desired_width(220.0));
                        ui.end_row();
                    }
                    ui.label("Payment Type");
                    let name = c.pay_types.iter().find(|d| d.def_num == f.pay_type).map_or(String::new(), |d| d.item_name.clone());
                    ComboBox::from_id_salt("check_type").width(220.0).selected_text(name).show_ui(ui, |ui| {
                        for d in &c.pay_types {
                            ui.selectable_value(&mut f.pay_type, d.def_num, &d.item_name);
                        }
                    });
                    ui.end_row();
                    ui.label("Note");
                    super::spell::note(ui, &mut f.note, |t| t.desired_width(220.0).desired_rows(3));
                    ui.end_row();
                });
                if let Some(e) = &w.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if cancel {
                if let Some((c, _, _)) = w.check.take() {
                    if let Err(e) = s.check_cancel(&c, false) {
                        w.error = Some(e.0);
                    }
                }
                return Ok(());
            }
            if save {
                w.error = None;
                match s.check_save(c, f, false) {
                    Ok(Some(q)) => w.check_question = Some(q),
                    Ok(None) => *batch = true,
                    Err(e) => w.error = Some(e.0),
                }
            }
            return Ok(());
        }
        egui::Modal::new(egui::Id::unique("check_batch")).show(ctx, |ui| {
            ui.set_min_width(640.0);
            ui.label(RichText::new("Insurance Payment (EOB)").strong().size(15.0));
            ui.label(format!("{}   Check # {}   Amount {:.2}", c.payment.carrier_name, c.payment.check_num, c.payment.check_amt));
            egui::Grid::new("batch_grid").num_columns(5).striped(true).show(ui, |ui| {
                for h in ["Patient", "Date of Service", "Carrier", "Fee", "Paid"] {
                    ui.strong(h);
                }
                ui.end_row();
                for (_, pat, dos, car, fee, paid) in &c.attached {
                    ui.label(pat);
                    ui.label(dos);
                    ui.label(car);
                    ui.label(format!("{fee:.2}"));
                    ui.label(format!("{paid:.2}"));
                }
                ui.end_row();
            });
            ui.weak("Attaching other claims, EOB scans and ERAs are not built yet.");
            if let Some(e) = &w.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if cancel {
            w.batch_cancel_question = true;
        }
        if save {
            w.error = None;
            let claim_num = c.only_claim;
            match s.check_batch_save(c, claim_num) {
                Ok(secondary) => {
                    if let Some(m) = secondary {
                        // ShowSecondaryClaims (MsgBoxCopyPaste), before the window closes.
                        self.info = Some(m);
                    }
                    w.check = None;
                    let stamp = w.stamp;
                    s.claim_finalize_done(&mut w.view, stamp).map_err(|e| e.0)?;
                    // FinalizePayment ends with SaveCleanup: the received follow-ups, then the window closes.
                    let prompt = w.payment_entered
                        && w.fields.status == "R"
                        && s.db.pref("PromptForSecondaryClaim").ok().flatten().as_deref() == Some("1")
                        && !s.claim_secondaries_waiting(claim_num).map_err(|e| e.0)?.is_empty();
                    if prompt {
                        w.secondary_prompt = true;
                        return Ok(());
                    }
                    if w.payment_entered && w.fields.status == "R" {
                        let v = w.view.clone();
                        if let Err(e) = s.claim_received_followup(&v, false) {
                            self.info = Some(e.0);
                        }
                    }
                    self.claim = None;
                    self.account = None;
                }
                Err(e) => w.error = Some(e.0),
            }
        }
        Ok(())
    }
}
