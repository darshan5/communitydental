//! The Edit Claim window (FormClaimEdit): the claim's lines, status, dates, providers and notes; Save, Delete, Cancel.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::claims::{ClaimFields, ClaimQuestion, ClaimSave, ClaimView, ClaimsCreated, CLAIM_STATUSES};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

pub(super) struct ClaimWindow {
    /// An insurance payment was just entered (OK with status Received, or Finalize Payment): the provider income
    /// transfer window follows when the window closes (ShowProviderTransferWindow).
    pub provider_transfer: bool,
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
    /// FormPayPlanSelect while it shows: the plans, the selected row, and the payment it was asked for (None: By
    /// Procedure, Some(amount): By Total).
    pub plan_pick: Option<(Vec<cd_core::claims::InsPayPlanRow>, usize, PlanPickFor)>,
    /// PayAsTotal's edit window (FormClaimProc) for the total payment line just inserted.
    pub total_line: Option<(cd_model::ClaimProc, cd_core::claims::TotalLineEdit)>,
    /// Opened for an ERA's Batch (FormFinalizePaymentHelper): only the check and batch windows show, and the claim
    /// window closes with them.
    pub close_after_check: bool,
    /// The custom tracking status history grid and its status window.
    pub ext: super::etrans_view::ClaimExtra,
    /// The insurance payments grid (gridPay), read again when None.
    pub checks: Option<Vec<cd_core::claims_more2::ClaimCheckRow>>,
    /// The EOB window of the check being finalized (Scan EOB / View EOB in the batch window).
    pub eob: Option<super::claims_more2::EobWin>,
}

/// What FormPayPlanSelect was asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanPickFor {
    ByProc,
    ByTotal(String),
    TotalLine,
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
    /// Insurance > Medical rather than New Claim.
    pub medical: bool,
}

impl Main {
    /// New Claim: the primary claim for the selected procedures (or those needing to be sent), then its window.
    pub(super) fn new_claim(&mut self, pat_num: i64, selected_procs: Vec<i64>) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        self.claim_create_step(CreatePending { pat_num, selected: selected_procs, rest: false, answers: vec![], question: String::new(), notices: vec![], shown: 0, medical: false })
    }

    /// Insurance > Medical (menuInsMedical_Click): a medical claim for the selected procedures, then its window.
    pub(super) fn new_medical_claim(&mut self, pat_num: i64, selected_procs: Vec<i64>) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        self.claim_create_step(CreatePending { pat_num, selected: selected_procs, rest: false, answers: vec![], question: String::new(), notices: vec![], shown: 0, medical: true })
    }

    /// Making claims with the answers so far: the next question, or the claims made (the primary's window opens; after
    /// it, the secondary and tertiary claims are made with their own questions).
    fn claim_create_step(&mut self, mut p: CreatePending) -> Outcome<()> {
        let r = if p.rest {
            self.session.claims_create_rest_answered(p.pat_num, &p.selected, &p.answers)
        } else if p.medical {
            self.session.claims_create_medical(p.pat_num, &p.selected, &p.answers)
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
        self.claim = Some(Box::new(ClaimWindow { provider_transfer: false, view, fields, question: None, answered: vec![], confirm: None, error: None, chosen, pay: None, pay_question: None, allowed_question: None, allowed_answer: None, mark_all_question: false, payment_entered: false, secondary_prompt: false, check: None, check_question: None, batch_cancel_question: false, stamp: Default::default(), total_input: None, pay_total: false, pay_supp: false, picked: vec![], preview: None, plan_pick: None, total_line: None, close_after_check: false, ext: Default::default(), checks: None, eob: None }));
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
        self.claim = Some(Box::new(ClaimWindow { provider_transfer: false, view, fields, question: None, answered: vec![], confirm: None, error: None, chosen: vec![], pay: None, pay_question: None, allowed_question: None, allowed_answer: None, mark_all_question: false, payment_entered: false, secondary_prompt: false, check: None, check_question: None, batch_cancel_question: false, stamp: Default::default(), total_input: None, pay_total: false, pay_supp: false, picked: vec![], preview: None, plan_pick: None, total_line: None, close_after_check: false, ext: Default::default(), checks: None, eob: None }));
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
        let mut ok_close = false;
        // The secondary claims prompt after saving a received claim (PromptForPrimaryOrSecondaryClaim).
        if w.secondary_prompt {
            let mut choice: Option<bool> = None;
            let mut print = false;
            let force = s.db.pref("ClaimPrimaryRecievedForceSecondaryStatus").ok().flatten().as_deref() == Some("1");
            egui::Modal::new(egui::Id::unique("claim_sec_prompt")).show(ctx, |ui| {
                ui.label(RichText::new("Outstanding secondary claims").strong());
                ui.label("There is at least one unsent secondary claim for the received procedures.\r\nWould you like to:");
                if ui.button("Change the claim status to 'Waiting to send'").clicked() {
                    choice = Some(true);
                }
                ui.add_enabled(false, Button::new("Send secondary claim(s) now")).on_disabled_hover_text("Sending claims is not built yet in this program.");
                if ui.button("Print secondary claim(s) now").clicked() {
                    print = true;
                }
                if !force && ui.button("Do nothing").clicked() {
                    choice = Some(false);
                }
            });
            if print {
                // ClaimL.PromptForPrimaryOrSecondaryClaim's print choice: the claims set Waiting to Send, each printed
                // ("Claim from <date>") and marked printed, received at no payment when needed; then the rest of Save.
                let v = w.view.clone();
                let r = (|| -> Result<(), String> {
                    let list = s.claim_secondaries_set_waiting(&v).map_err(|e| e.0)?;
                    for c in &list {
                        let p = s.claim_print_prepare(c.claim_num, None).map_err(|e| e.0)?;
                        let title = format!("Claim from {}", cd_core::format::short_date(c.date_service));
                        if !super::claim_print::print_claim(s, &p, &title, 0)? {
                            return Err("Check the printer.".into());
                        }
                        s.claim_printed_from_queue(c.claim_num, &c.claim_status, c.pat_num).map_err(|e| e.0)?;
                    }
                    s.claim_received_followup_rest(&v).map_err(|e| e.0)
                })();
                if let Err(e) = r {
                    self.info = Some(e);
                }
                let after = (w.provider_transfer, w.view.claim.claim_type.clone(), w.view.claim.pat_num);
                self.claim = None;
                self.account = None;
                self.provider_transfer_after(after);
                return Ok(());
            }
            if let Some(c) = choice {
                let v = w.view.clone();
                if let Err(e) = s.claim_received_followup(&v, c) {
                    self.info = Some(e.0);
                }
                let after = (w.provider_transfer, w.view.claim.claim_type.clone(), w.view.claim.pat_num);
                self.claim = None;
                self.account = None;
                self.provider_transfer_after(after);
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
        if w.close_after_check && w.check.is_none() {
            self.claim = None;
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
                w.view.ins_pay_plan_pick = None;
                match s.claim_pay_by_total(&w.view, &amount) {
                    Ok(lines) => {
                        w.error = None;
                        w.total_input = None;
                        w.pay_total = true;
                        w.pay_supp = false;
                        w.pay = Some((lines, false));
                    }
                    Err(e) if e.0 == cd_core::claims::INS_PAY_PLAN_PICK => {
                        w.total_input = None;
                        match s.claim_ins_pay_plans(&w.view) {
                            Ok(rows) => w.plan_pick = Some((rows, 0, PlanPickFor::ByTotal(amount))),
                            Err(e) => w.error = Some(e.0),
                        }
                    }
                    Err(e) => w.error = Some(e.0),
                }
            }
            return Ok(());
        }
        if let Some((line, e)) = &mut w.total_line {
            // FormClaimProc for the total payment line.
            let (mut save, mut cancel) = (false, false);
            let tracking: Option<Vec<(i64, String)>> = w.view.pay_tracking.as_ref().map(|d| d.iter().filter(|d| !d.is_hidden).map(|d| (d.def_num, d.item_name.clone())).collect());
            egui::Modal::new(egui::Id::unique("claim_total_line")).show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.label(RichText::new("Edit Claim Procedure - Total Payment").strong().size(15.0));
                egui::Grid::new("total_line_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Provider");
                    let name = w.view.providers.iter().find(|p| p.prov_num == e.prov).map_or(String::new(), |p| p.abbr.clone());
                    ComboBox::from_id_salt("total_line_prov").width(160.0).selected_text(name).show_ui(ui, |ui| {
                        for p in &w.view.providers {
                            ui.selectable_value(&mut e.prov, p.prov_num, &p.abbr);
                        }
                    });
                    ui.end_row();
                    for (l, v) in [("Payment Date", &mut e.date_cp), ("Deductible", &mut e.ded), ("Insurance Paid", &mut e.ins_pay), ("Write Off", &mut e.write_off)] {
                        ui.label(l);
                        ui.add(TextEdit::singleline(v).desired_width(160.0));
                        ui.end_row();
                    }
                    if let Some(t) = &tracking {
                        ui.label("Pay Tracking");
                        let shown = t.iter().find(|(n, _)| *n == e.tracking).map(|(_, x)| x.clone()).unwrap_or_default();
                        ComboBox::from_id_salt("total_line_tracking").width(160.0).selected_text(shown).show_ui(ui, |ui| {
                            ui.selectable_value(&mut e.tracking, 0, "");
                            for (n, name) in t {
                                ui.selectable_value(&mut e.tracking, *n, name);
                            }
                        });
                        ui.end_row();
                    }
                    ui.label("Remarks");
                    ui.add(TextEdit::multiline(&mut e.remarks).desired_width(240.0).desired_rows(3));
                    ui.end_row();
                });
                if let Some(err) = &w.error {
                    ui.colored_label(Color32::DARK_RED, err);
                }
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if cancel {
                let line = line.clone();
                w.total_line = None;
                w.error = None;
                if let Err(err) = s.claim_pay_as_total_cancel(&line) {
                    w.error = Some(err.0);
                }
            } else if save {
                let (line, e) = (line.clone(), e.clone());
                match s.claim_pay_as_total_save(&mut w.view, &line, &e) {
                    Ok(()) => {
                        w.total_line = None;
                        w.error = None;
                        // butPayTotal_Click after a payment: entered, Received, today's received date.
                        w.payment_entered = true;
                        w.fields.status = "R".into();
                        if w.fields.date_received.trim().is_empty() {
                            w.fields.date_received = cd_core::format::short_date(s.today());
                        }
                    }
                    Err(err) => w.error = Some(err.0),
                }
            }
            return Ok(());
        }
        if let Some((rows, sel, for_total)) = &mut w.plan_pick {
            // FormPayPlanSelect: OK (or double-click) uses the selected plan; Cancel attaches none.
            let mut answer: Option<i64> = None;
            egui::Modal::new(egui::Id::unique("ins_pay_plan_select")).show(ctx, |ui| {
                ui.set_min_width(600.0);
                ui.label(RichText::new("Select Payment Plan").strong().size(15.0));
                let mut g = cd_core::grid::Grid::new("Payment Plans", &[("Date", 70.0), ("Patient", 100.0), ("Category", 80.0), ("Total Cost", 80.0), ("Balance", 80.0), ("Due Now", 80.0), ("Active", 80.0)]);
                for r in rows.iter() {
                    g.add(cd_core::grid::cells(r.cells.clone()));
                }
                let current = *sel;
                let (rect, _) = ui.allocate_exact_size(vec2(600.0, 140.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid_with(&mut child, "ins_pay_plans", &g, |i| i == current);
                if let Some(i) = r.clicked {
                    *sel = i;
                }
                if let Some(i) = r.double_clicked {
                    answer = rows.get(i).map(|x| x.pay_plan_num);
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = rows.get(*sel).map(|x| x.pay_plan_num);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(0);
                    }
                });
            });
            if let Some(n) = answer {
                let for_what = for_total.clone();
                w.plan_pick = None;
                w.view.ins_pay_plan_pick = Some(n);
                if for_what == PlanPickFor::TotalLine {
                    w.start_total_line(s);
                    return Ok(());
                }
                let r = match &for_what {
                    PlanPickFor::ByTotal(amount) => s.claim_pay_by_total(&w.view, amount),
                    _ => s.claim_pay_by_proc(&w.view, &w.picked.clone()),
                };
                match r {
                    Ok(lines) => {
                        w.error = None;
                        w.pay_total = matches!(for_what, PlanPickFor::ByTotal(_));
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
                // ClaimEditShowPayTracking: the Pay Tracking column offers the visible definitions (blank first).
                let tracking: Option<Vec<(i64, String)>> = w.view.pay_tracking.as_ref().map(|d| d.iter().filter(|d| !d.is_hidden).map(|d| (d.def_num, d.item_name.clone())).collect());
                egui::Modal::new(egui::Id::unique("claim_pay_total")).show(ctx, |ui| {
                    ui.set_min_width(900.0);
                    ui.set_max_width(1000.0);
                    ui.label(RichText::new("Enter Payment").strong().size(15.0));
                    let cols = if tracking.is_some() { 10 } else { 9 };
                    egui::Grid::new("pay_lines").num_columns(cols).striped(true).spacing([6.0, 4.0]).show(ui, |ui| {
                        for h in ["Code", "Tth", "Description", "Fee", "Deduct", "Allowed", "Ins Pay", "Write-off"] {
                            ui.strong(h);
                        }
                        if tracking.is_some() {
                            ui.strong("Pay Tracking");
                        }
                        ui.strong("Remarks");
                        ui.end_row();
                        for (row, l) in lines.iter_mut().enumerate() {
                            ui.label(&l.code);
                            ui.label(&l.tooth);
                            ui.label(&l.descript);
                            ui.label(format!("{:.2}", l.fee_total));
                            ui.add(TextEdit::singleline(&mut l.ded).desired_width(60.0));
                            ui.add(TextEdit::singleline(&mut l.allowed).desired_width(60.0));
                            ui.add(TextEdit::singleline(&mut l.ins_pay).desired_width(60.0));
                            ui.add(TextEdit::singleline(&mut l.write_off).desired_width(60.0));
                            if let Some(t) = &tracking {
                                // A hidden (or missing) definition shows blank, as 24.3's combo does.
                                let shown = t.iter().find(|(n, _)| *n == l.cp.claim_payment_tracking).map(|(_, x)| x.clone()).unwrap_or_default();
                                ComboBox::from_id_salt(("pay_tracking", row)).width(90.0).selected_text(shown).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut l.cp.claim_payment_tracking, 0, "");
                                    for (n, name) in t {
                                        ui.selectable_value(&mut l.cp.claim_payment_tracking, *n, name);
                                    }
                                });
                            }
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
                            ok_close = true;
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
            let mut open_check: Option<i64> = None;
            let mut status_refused = false;
            let mut track_set: Option<i64> = None;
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
                        ui.label("Place of Service");
                        ComboBox::from_id_salt("claim_pos").width(160.0).selected_text(cd_model::PlaceOfService(f.place_service).name()).show_ui(ui, |ui| {
                            for i in 0..18 {
                                ui.selectable_value(&mut f.place_service, i, cd_model::PlaceOfService(i).name());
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
                // The Misc tab's MedType and dates, and the UB04 tab (medical and institutional claims).
                egui::CollapsingHeader::new("Medical / UB04").id_salt("claim_med").default_open(false).show(ui, |ui| {
                    let m = &mut f.med;
                    egui::Grid::new("claim_med_grid").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                        ui.label("MedType");
                        let names = ["Dental", "Medical", "Institutional"];
                        ComboBox::from_id_salt("claim_medtype").width(120.0).selected_text(names.get(m.med_type as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                            for (i, n) in names.iter().enumerate() {
                                ui.selectable_value(&mut m.med_type, i as i64, *n);
                            }
                        });
                        ui.label("Bill Type");
                        ui.add(TextEdit::singleline(&mut m.uniform_bill_type).desired_width(60.0));
                        ui.end_row();
                        ui.label("Admission Type");
                        ui.add(TextEdit::singleline(&mut m.admission_type).desired_width(60.0));
                        ui.label("Admission Source");
                        ui.add(TextEdit::singleline(&mut m.admission_source).desired_width(60.0));
                        ui.end_row();
                        ui.label("Patient Status");
                        ui.add(TextEdit::singleline(&mut m.patient_status).desired_width(60.0));
                        ui.label("Outside Lab");
                        ui.checkbox(&mut m.is_outside_lab, "");
                        ui.end_row();
                        ui.label("Date Illness");
                        ui.add(TextEdit::singleline(&mut m.date_illness).desired_width(90.0));
                        ui.label("Qualifier");
                        ComboBox::from_id_salt("claim_dq").width(150.0).selected_text(match m.date_illness_qualifier { 431 => "OnsetCurSymptoms", 484 => "LastMenstrualPeriod", _ => "None" }).show_ui(ui, |ui| {
                            for (v, n) in [(0, "None"), (431, "OnsetCurSymptoms"), (484, "LastMenstrualPeriod")] {
                                ui.selectable_value(&mut m.date_illness_qualifier, v, n);
                            }
                        });
                        ui.end_row();
                        ui.label("Date Other");
                        ui.add(TextEdit::singleline(&mut m.date_other).desired_width(90.0));
                        ui.label("Qualifier");
                        ui.add(egui::DragValue::new(&mut m.date_other_qualifier));
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Condition Codes (18-28)");
                        for (i, c) in m.cond.iter_mut().enumerate() {
                            ui.add(TextEdit::singleline(c).desired_width(28.0).id_salt(("claim_cc", i)));
                        }
                    });
                    ui.label("Value Codes (39a-41d: code, amount)");
                    egui::Grid::new("claim_vc").num_columns(6).show(ui, |ui| {
                        for (i, (code, amt)) in m.vals.iter_mut().enumerate() {
                            ui.add(TextEdit::singleline(code).desired_width(30.0).id_salt(("claim_vcc", i)));
                            ui.add(TextEdit::singleline(amt).desired_width(60.0).id_salt(("claim_vca", i)));
                            if i % 3 == 2 {
                                ui.end_row();
                            }
                        }
                    });
                });
                ui.add_space(4.0);
                let mut g = cd_core::grid::Grid::new(
                    "Procedures",
                    &[("Date", 75.0), ("Prov", 45.0), ("Code", 55.0), ("Tth", 30.0), ("Surf", 40.0), ("Description", 210.0), ("Fee", 60.0), ("Ins Est", 60.0), ("Ded", 50.0), ("Ins Pay", 60.0), ("Writeoff", 60.0), ("Status", 45.0)],
                );
                if v.pay_tracking.is_some() {
                    g.columns.push(cd_core::grid::GridColumn { heading: "Pay Tracking".into(), width: 90.0 });
                }
                for (i, r) in v.rows.iter().enumerate() {
                    let mut r = r.clone();
                    if v.pay_tracking.is_some() {
                        r.push(v.claim_procs.get(i).map(|c| v.pay_tracking_name(c.claim_payment_tracking)).unwrap_or_default());
                    }
                    g.add(cd_core::grid::cells(r));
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
                super::spell::note_qp(ui, &mut f.note, super::note_box::NoteOpts::qp(5), |t| t.desired_width(960.0).desired_rows(3));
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
                if w.checks.is_none() {
                    w.checks = Some(s.claim_checks(v.claim.claim_num).unwrap_or_default());
                }
                if let Some(n) = super::claims_more2::claim_checks_grid(ui, w.checks.as_deref().unwrap_or(&[])) {
                    open_check = Some(n);
                }
                track_set = super::etrans_view::claim_tracking_section(ui, s, v.claim.claim_num, v.is_new, &mut w.ext, &mut w.error);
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
            if let Some(n) = open_check {
                // gridPay_CellDoubleClick: the batch window from the claim (not new); the grids refill after it.
                w.checks = None;
                if let Ok(Some(cp)) = s.db.select_one::<cd_model::ClaimPayment>(n) {
                    let mut b = super::manage::BatchState::default();
                    b.open_batch_from_claim(s, cp);
                    self.batch_ins = Some(Box::new(b));
                }
                return Ok(());
            }
            if let Some(t) = track_set {
                // 24.3's tracking window sets the shared claim object's custom tracking.
                w.view.claim.custom_tracking = t;
            }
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
                // ClaimPayByTotalSplitsAuto (no capitation lines): the amount box; otherwise one total payment line.
                match s.claim_pay_total_splits(&w.view) {
                    Ok(true) => w.total_input = Some(String::new()),
                    Ok(false) => {
                        w.view.ins_pay_plan_pick = None;
                        w.start_total_line(s);
                    }
                    Err(e) => w.error = Some(e.0),
                }
            }
            if by_proc {
                w.error = None;
                let picked = w.picked.clone();
                w.view.ins_pay_plan_pick = None;
                match s.claim_pay_by_proc(&w.view, &picked) {
                    Ok(lines) => {
                        w.pay_total = false;
                        w.pay_supp = false;
                        w.pay = Some((lines, false));
                    }
                    Err(e) if e.0 == cd_core::claims::INS_PAY_PLAN_PICK => match s.claim_ins_pay_plans(&w.view) {
                        Ok(rows) => w.plan_pick = Some((rows, 0, PlanPickFor::ByProc)),
                        Err(e) => w.error = Some(e.0),
                    },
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
                        ok_close = true;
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
                // FormClosing asks for every claim; one that isn't new then has its blue book rows brought up to date.
                w.confirm = Some("Changes will be lost.  Continue anyway?");
            }
            if save {
                w.error = None;
                w.answered.clear();
                s.db.ensure_connected().map_err(|e| e.to_string())?;
                match s.claim_save_as(&mut w.view, &w.fields, &w.answered, w.payment_entered) {
                    Ok(ClaimSave::Done) => {
                        closed = true;
                        ok_close = true;
                        saved_new = w.view.is_new;
                    }
                    Ok(ClaimSave::Ask(q)) => w.question = Some(q),
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        if closed && w.fields.status == "R" {
            w.provider_transfer = true;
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
            // Opened by the batch window's double-click on an outstanding claim: OK attaches it to the check.
            if let Some(bw) = self.batch_ins.as_mut().and_then(|b| b.batch.as_mut()) {
                if bw.pending_edit == Some(w.view.claim.claim_num) {
                    bw.pending_edit = None;
                    bw.edit_ok = ok_close;
                    bw.edit_done = true;
                }
            }
            let after = (w.provider_transfer, w.view.claim.claim_type.clone(), w.view.claim.pat_num);
            // A medical claim (made from Insurance > Medical or as the lead claim with no dental plan) makes no others.
            if saved_new && w.view.claim.claim_type != "PreAuth" && w.view.old.med_type.0 == 0 {
                // The secondary and tertiary claims follow the primary's Save.
                let p = CreatePending { pat_num: w.view.claim.pat_num, selected: w.chosen.clone(), rest: true, answers: vec![], question: String::new(), notices: vec![], shown: 0, medical: false };
                if let Err(e) = self.claim_create_step(p) {
                    self.info = Some(e);
                }
            }
            self.account = None;
            // ModuleSelected: the Treatment Plan module reloads (its preauthorizations and estimates).
            self.treat_plan = None;
            self.provider_transfer_after(after);
        }
        Ok(())
    }

    /// ShowProviderTransferWindow: the $0 transfer payment and its window, when the setting asks for it.
    fn provider_transfer_after(&mut self, after: (bool, String, i64)) {
        if !after.0 {
            return;
        }
        match self.session.provider_transfer_payment(&after.1, after.2) {
            Ok(Some(form)) => match super::payment::PaymentWindow::new(&mut self.session, form) {
                Ok(w) => self.payment = Some(Box::new(w)),
                Err(e) => self.info = Some(e.0),
            },
            Ok(None) => {}
            Err(e) => self.info = Some(e.0),
        }
    }
}

impl ClaimWindow {
    /// PayAsTotal: the total payment line inserted (asking for the insurance payment plan first when several fit),
    /// then its edit window.
    fn start_total_line(&mut self, s: &mut cd_core::Session) {
        match s.claim_pay_as_total_start(&self.view) {
            Ok(c) => {
                let e = cd_core::claims::TotalLineEdit {
                    date_cp: cd_core::format::short_date(c.date_cp),
                    prov: c.prov_num,
                    ded: format!("{:.2}", c.ded_applied),
                    ins_pay: format!("{:.2}", c.ins_pay_amt),
                    write_off: format!("{:.2}", c.write_off),
                    remarks: c.remarks.clone(),
                    tracking: c.claim_payment_tracking,
                };
                self.total_line = Some((c, e));
            }
            Err(e) if e.0 == cd_core::claims::INS_PAY_PLAN_PICK => match s.claim_ins_pay_plans(&self.view) {
                Ok(rows) => self.plan_pick = Some((rows, 0, PlanPickFor::TotalLine)),
                Err(e) => self.error = Some(e.0),
            },
            Err(e) => self.error = Some(e.0),
        }
    }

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
        let deposit_done = self.check_deposit_edit_done();
        let deposit_editing = self.check_deposit_editing();
        let clinics = super::claims_more2::check_clinics(&mut self.session);
        let Some(w) = &mut self.claim else { return Ok(()) };
        let s = &mut self.session;
        if deposit_done {
            if let Some((c, f, _)) = &mut w.check {
                if let Err(e) = s.check_deposit_reload(c, f) {
                    w.error = Some(e.0);
                }
            }
        }
        if deposit_editing {
            return Ok(());
        }
        if let Some(e) = &mut w.eob {
            if super::claims_more2::show_eob(ctx, s, e) {
                w.eob = None;
            }
            return Ok(());
        }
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
                        // OK to the required fields question saves anyway (and may still ask about the amount);
                        // OK to the amount question flags the payment partial.
                        let required = q == cd_core::claims::CHECK_REQUIRED_QUESTION;
                        if required {
                            c.required_ok = true;
                        }
                        match s.check_save(c, f, !required) {
                            Ok(Some(q2)) => w.check_question = Some(q2),
                            Ok(None) => *batch = true,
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
        let (mut save, mut cancel, mut edit_deposit, mut eob) = (false, false, false, false);
        let scanned = s.eob_exists(c.payment.claim_payment_num).unwrap_or(false);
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
                super::claims_more2::check_group_clinic(ui, "claim_check", c, f, &clinics);
                if check_deposit_box(ui, c, f) {
                    edit_deposit = true;
                }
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
            if edit_deposit {
                let n = c.payment.deposit_num;
                self.check_deposit_edit_open(n);
                return Ok(());
            }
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
                c.new_save_click();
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
            ui.horizontal(|ui| {
                ui.label(format!("EOB Scanned: {}", if scanned { "Yes" } else { "No" }));
                eob = ui.button(if scanned { "View EOB" } else { "Scan EOB" }).clicked();
            });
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
        if eob {
            match super::claims_more2::EobWin::open(s, c.payment.claim_payment_num) {
                Ok(e) => w.eob = Some(e),
                Err(e) => w.error = Some(e),
            }
            return Ok(());
        }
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
                    w.provider_transfer = true;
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
                    let after = (w.provider_transfer, w.view.claim.claim_type.clone(), w.view.claim.pat_num);
                    self.claim = None;
                    self.account = None;
                    self.provider_transfer_after(after);
                }
                Err(e) => w.error = Some(e.0),
            }
        }
        Ok(())
    }
}

/// FormClaimPayEdit's Auto Deposit Details: shown when auto deposits are on or a deposit is attached; an attached
/// deposit's boxes are read-only (24.3 edits it in the deposit window).
/// Returns true when its Edit button (shown for an attached deposit) is clicked.
pub(super) fn check_deposit_box(ui: &mut egui::Ui, c: &cd_core::claims::CheckView, f: &mut cd_core::claims::CheckFields) -> bool {
    if !c.deposit_visible() {
        return false;
    }
    let mut edit = false;
    let title = if c.deposit_old.as_ref().is_some_and(|d| d.deposit_account_num == 0) { "Deposit Details" } else { "Auto Deposit Details" };
    let editable = c.deposit_old.is_none();
    ui.group(|ui| {
        ui.strong(title);
        ui.add_enabled_ui(editable, |ui| {
            egui::Grid::new("check_deposit").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                for (l, v) in [("Deposit Date", &mut f.deposit_date), ("Amount", &mut f.deposit_amount), ("Batch #", &mut f.deposit_batch)] {
                    ui.label(l);
                    ui.add(TextEdit::singleline(v).desired_width(160.0));
                    ui.end_row();
                }
                ui.label("Deposit Account");
                let name = c.deposit_accounts.iter().find(|d| d.def_num == f.deposit_account).map_or(String::new(), |d| d.item_name.clone());
                ComboBox::from_id_salt("check_deposit_account").width(160.0).selected_text(name).show_ui(ui, |ui| {
                    for d in &c.deposit_accounts {
                        ui.selectable_value(&mut f.deposit_account, d.def_num, &d.item_name);
                    }
                });
                ui.end_row();
            });
        });
        if c.deposit_old.is_some() {
            edit = ui.button("Edit").on_hover_text("Edit the deposit in the deposit window").clicked();
        }
    });
    edit
}
