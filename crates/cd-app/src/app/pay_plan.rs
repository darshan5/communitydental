//! The Edit Payment Plan window for insurance plans (FormPayPlan): terms, Create Schedule, the amortization
//! grid with its totals, the charge window, Change plan, Save, Delete, Close Plan and Cancel.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::pay_plans::{PayPlanFields, PayPlanQuestion, PayPlanTotals, PayPlanView, RowTag};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

pub(super) struct PayPlanWindow {
    pub view: PayPlanView,
    pub fields: PayPlanFields,
    pub totals: PayPlanTotals,
    pub error: Option<String>,
    pub question: Option<PayPlanQuestion>,
    /// Delete, Clear or Close Plan waiting for its answer.
    pub confirm: Option<&'static str>,
    /// The insurance plan picker (FormInsPlanSelectFam): the family's plans and the row picked.
    pub picker: Option<(Vec<(cd_model::InsSub, String, String, String, String)>, Option<usize>)>,
    /// The charge window: the grid's charge index (None for Add), the charge, and its boxes.
    pub charge: Option<ChargeEdit>,
    pub selected: Option<usize>,
    /// A patient plan's Close Plan question (its text depends on the credits).
    pub close_pat: Option<String>,
    /// Change guarantor pressed: Select Patient opens next frame.
    pub pick_requested: bool,
    /// The guarantor's name as the window shows it.
    pub guar_name: String,
    /// View Tx Credits, Recalculate and Add Adjustment (pay_plan_more.rs).
    pub credits: Option<super::pay_plan_more::CreditsUi>,
    pub recalc: Option<cd_core::pay_plans::more::RecalcChoice>,
    pub adj: Option<super::pay_plan_more::AdjUi>,
    /// "Change term Total Amount to match Total Tx Amount?" after the credits are saved.
    pub ask_amount: bool,
    /// A payment opened from a payment row: its splits are read again when it closes.
    pub awaiting_payment: bool,
    /// The plan's signature, shown read only (signing is Sign & Print's payment plan sheet).
    pub sig: Option<super::sig_box::SigBox>,
    /// The signature box shows (the plan has been signed, or was signed when it opened).
    pub sig_visible: bool,
    /// The window was opened for a new plan (its IsNew, kept for the sheet's PDF rule).
    pub opened_new: bool,
    /// Sign & Print shows in place of Print (PayPlansUseSheets with a signature box on the sheet).
    pub use_sig: bool,
    /// Sign & Print's sheet is open in the fill window.
    pub sheet_wait: bool,
    /// The classic Payment Plan Terms printout's preview (FormReportComplex), open over the window.
    pub terms: Option<TermsPreview>,
}

/// FormReportComplex for the Payment Plan Terms printout: the pages shown one at a time, Print and Close.
pub(super) struct TermsPreview {
    pub doc: cd_core::sheets_print::Doc,
    pub page: usize,
    pub error: Option<String>,
    texture: Option<(usize, egui::TextureHandle)>,
}

impl TermsPreview {
    pub fn new(doc: cd_core::sheets_print::Doc) -> TermsPreview {
        TermsPreview { doc, page: 0, error: None, texture: None }
    }

    /// The preview window; false once it is closed. Print sends the pages to the printer with the Printing log
    /// entry ("Report printed ", the report having no name).
    pub fn show(&mut self, ctx: &egui::Context, s: &mut cd_core::Session) -> bool {
        let mut open = true;
        let mut close = false;
        let pages = self.doc.pages.len().max(1);
        if self.texture.as_ref().map(|t| t.0) != Some(self.page) {
            if let Some(pg) = self.doc.pages.get(self.page) {
                let img = cd_core::raster::render(pg, 1.0, pg.width.ceil() as u32, pg.height.ceil() as u32);
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                self.texture = Some((self.page, ctx.load_texture("pp_terms_page", ci, egui::TextureOptions::LINEAR)));
            }
        }
        egui::Window::new("Report").id(egui::Id::unique("pp_terms_preview")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Print").clicked() {
                    self.error = super::printing::print_logged(s, &self.doc, "Report printed ", false, 0).err();
                }
                if ui.add_enabled(self.page > 0, Button::new("<")).clicked() {
                    self.page -= 1;
                }
                ui.label(format!("{} / {}", self.page + 1, pages));
                if ui.add_enabled(self.page + 1 < pages, Button::new(">")).clicked() {
                    self.page += 1;
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
            if let Some(e) = &self.error {
                ui.colored_label(Color32::from_rgb(200, 40, 40), e);
            }
            if let Some((_, t)) = &self.texture {
                egui::ScrollArea::vertical().max_height(760.0).show(ui, |ui| {
                    ui.add(egui::Image::new(t).fit_to_exact_size(vec2(612.0, 792.0)));
                });
            }
        });
        open && !close
    }
}

pub(super) struct ChargeEdit {
    pub index: Option<usize>,
    pub charge: cd_model::PayPlanCharge,
    pub date: String,
    pub principal: String,
    pub interest: String,
    pub note: String,
}

const FREQUENCIES: [&str; 5] = ["Weekly", "Every Other Week", "Specific Day of Month", "Monthly", "Quarterly"];
const CONFIRM_DELETE: &str = "Delete payment plan? All debits and credits will also be deleted, and all recurring charges associated to the payment plan will stop and their settings will be cleared.";
const CONFIRM_CLEAR: &str = "Clear all charges and adjustments from amortization schedule?  Credits will not be cleared.";
const CONFIRM_CLOSE: &str = "Closing out an insurance payment plan will change the Tx Completed Amt to match the amount insurance actually paid.  Do you want to continue?";

impl Main {
    /// Payment Plan > Insurance Payment Plan in the Account.
    pub(super) fn new_ins_pay_plan(&mut self, pat_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let (view, fields) = self.session.pay_plan_new_ins(pat_num).map_err(|e| e.0)?;
        self.open_pay_plan(view, fields)
    }

    pub(super) fn edit_pay_plan(&mut self, pay_plan_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let dynamic = self.session.db.select_one::<cd_model::PayPlan>(pay_plan_num).map_err(|e| e.to_string())?.is_some_and(|p| p.is_dynamic);
        if dynamic {
            return self.edit_dyn_plan(pay_plan_num);
        }
        let (view, fields) = self.session.pay_plan_open(pay_plan_num).map_err(|e| e.0)?;
        self.open_pay_plan(view, fields)
    }

    fn open_pay_plan(&mut self, view: PayPlanView, mut fields: PayPlanFields) -> Outcome<()> {
        let totals = self.session.pay_plan_fill(&view, &mut fields).map_err(|e| e.0)?;
        let guar_name = self.session.pay_plan_guar_name(&view).unwrap_or_default();
        self.pay_plan = Some(Box::new(PayPlanWindow { view, fields, totals, error: None, question: None, confirm: None, picker: None, charge: None, selected: None, close_pat: None, pick_requested: false, guar_name, credits: None, recalc: None, adj: None, ask_amount: false, awaiting_payment: false, sig: None, sig_visible: false, opened_new: false, use_sig: false, sheet_wait: false, terms: None }));
        let use_sig = self.session.pay_plan_sheet_has_sig().map_err(|e| e.0)?;
        if let Some(w) = &mut self.pay_plan {
            w.opened_new = w.view.is_new;
            w.use_sig = use_sig;
            w.sig_visible = !w.view.plan.signature.is_empty();
            w.sync_sig();
        }
        Ok(())
    }

    /// Select Patient's pick for the plan's guarantor.
    pub(super) fn pay_plan_guarantor_picked(&mut self, pat_num: i64) -> Outcome<()> {
        if let Some(w) = &mut self.pay_plan {
            self.session.pay_plan_set_guar(&mut w.view, pat_num);
            w.guar_name = self.session.pay_plan_guar_name(&w.view).unwrap_or_default();
        }
        Ok(())
    }

    pub(super) fn show_pay_plan(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // Hidden while Select Patient picks the new guarantor.
        if self.pick_for == Some(super::shell::PickFor::PayPlanGuarantor) && self.find.is_some() {
            return Ok(());
        }
        if self.pay_plan.as_ref().is_some_and(|w| w.pick_requested) {
            if let Some(w) = &mut self.pay_plan {
                w.pick_requested = false;
            }
            self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
            self.pick_for = Some(super::shell::PickFor::PayPlanGuarantor);
            return Ok(());
        }
        // The Payment Plan Terms preview (FormReportComplex.ShowDialog): the window waits while it is open.
        if let Some(w) = &mut self.pay_plan {
            if let Some(pv) = &mut w.terms {
                if !pv.show(ctx, &mut self.session) {
                    w.terms = None;
                }
                return Ok(());
            }
        }
        // Waiting while a payment opened from the plan is open; its splits are read again when it closes.
        if self.pay_plan.as_ref().is_some_and(|w| w.awaiting_payment) {
            if self.payment.is_some() {
                return Ok(());
            }
            if let Some(w) = &mut self.pay_plan {
                w.awaiting_payment = false;
                if let Err(e) = self.session.pay_plan_refresh_splits(&mut w.view) {
                    w.error = Some(e.0);
                }
                w.refill(&mut self.session);
            }
        }
        // Sign & Print's sheet: waiting while it's open, then its result (butSignPrint_Click after the dialog).
        if self.pay_plan.as_ref().is_some_and(|w| w.sheet_wait) {
            if self.sheets_fill_is_open() {
                return Ok(());
            }
            let saved = self.sheets_fill.pp_saved.take();
            let ok = self.sheets_fill.closed_ok;
            if let Some(w) = &mut self.pay_plan {
                w.sheet_wait = false;
                if let (true, Some(p)) = (ok, saved) {
                    w.view.plan.signature = p.signature;
                    w.view.plan.sig_is_topaz = p.sig_is_topaz;
                    if w.view.plan.signature.is_empty() {
                        w.view.sig_box.clear();
                        w.sig_visible = false;
                    } else {
                        w.sig_visible = true;
                        if let Err(e) = self.session.pay_plan_box_refill(&w.view.plan, &mut w.view.sig_box) {
                            w.error = Some(e.0);
                        }
                    }
                    w.sync_sig();
                }
            }
        }
        let Some(w) = &mut self.pay_plan else { return Ok(()) };
        let s = &mut self.session;
        if w.show_more(ctx, s) {
            return Ok(());
        }
        let mut closed = false;
        let mut open_claim: Option<i64> = None;
        // A payment row: its payment opens (FormPayment), the plan window closes as the claim path does.
        let mut open_split: Option<i64> = None;
        // Questions first.
        if let Some(q) = w.question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("payplan_q")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(q.text());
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
                Some(false) => w.question = None,
                Some(true) => {
                    w.question = None;
                    let r = match q {
                        PayPlanQuestion::ReplaceSchedule => s.pay_plan_create_schedule(&mut w.view, &mut w.fields, true),
                        PayPlanQuestion::CompletedMismatch | PayPlanQuestion::TxMismatch => s.pay_plan_save(&mut w.view, &mut w.fields, &[q.clone()]),
                    };
                    match r {
                        Ok(None) if q != PayPlanQuestion::ReplaceSchedule => closed = true,
                        Ok(Some(q2)) => w.question = Some(q2),
                        Ok(None) => {}
                        Err(e) => w.error = Some(e.0),
                    }
                    w.refill(s);
                }
            }
            if closed {
                self.pay_plan = None;
                self.account = None;
            }
            return Ok(());
        }
        if let Some(text) = w.confirm {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("payplan_confirm")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(text);
                ui.horizontal(|ui| {
                    let (yes, no) = if text == CONFIRM_DELETE { ("OK", "Cancel") } else { ("Yes", "No") };
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => return Ok(()),
                Some(false) => w.confirm = None,
                Some(true) => {
                    w.confirm = None;
                    if text == CONFIRM_DELETE {
                        match s.pay_plan_delete(&w.view, &w.fields) {
                            Ok(()) => closed = true,
                            Err(e) => w.error = Some(e.0),
                        }
                    } else if text == CONFIRM_CLEAR {
                        s.pay_plan_clear(&mut w.view, &mut w.fields);
                        w.refill(s);
                    } else {
                        match s.pay_plan_close_ins(&mut w.view, &mut w.fields) {
                            Ok(()) => closed = true,
                            Err(e) => w.error = Some(e.0),
                        }
                    }
                }
            }
            if closed {
                self.pay_plan = None;
                self.account = None;
            }
            return Ok(());
        }
        // A patient plan's Close Plan question.
        if let Some(text) = w.close_pat.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("payplan_close_pat")).show(ctx, |ui| {
                ui.set_max_width(440.0);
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
            match answer {
                None => return Ok(()),
                Some(false) => w.close_pat = None,
                Some(true) => {
                    w.close_pat = None;
                    match s.pay_plan_close_pat(&mut w.view, &mut w.fields) {
                        Ok(()) => {
                            self.pay_plan = None;
                            self.account = None;
                        }
                        Err(e) => w.error = Some(e.0),
                    }
                }
            }
            return Ok(());
        }
        // The insurance plan picker.
        if let Some((choices, row)) = &mut w.picker {
            let (mut ok, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("payplan_ins_pick")).show(ctx, |ui| {
                ui.set_width(560.0);
                ui.label(RichText::new("Select Insurance Plan").strong().size(15.0));
                let mut g = cd_core::grid::Grid::new("Insurance Plans", &[("Subscriber", 140.0), ("Ins Carrier", 100.0), ("Date Effect.", 90.0), ("Date Term.", 90.0)]);
                for (_, who, car, eff, term) in choices.iter() {
                    g.add(cd_core::grid::cells(vec![who.clone(), car.clone(), eff.clone(), term.clone()]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(540.0, 140.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "payplan_ins_plans", &g, *row);
                if let Some(i) = r.clicked {
                    *row = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    *row = Some(i);
                    ok = true;
                }
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if cancel {
                w.picker = None;
            } else if ok {
                match *row {
                    None => w.error = Some("Please select a plan first.".into()),
                    Some(i) => {
                        let sub = choices[i].0.ins_sub_num;
                        w.picker = None;
                        if let Err(e) = s.pay_plan_set_ins(&mut w.view, sub) {
                            w.error = Some(e.0);
                        }
                    }
                }
            }
            return Ok(());
        }
        // The charge window (FormPayPlanChargeEdit).
        if let Some(c) = &mut w.charge {
            let (mut save, mut delete, mut cancel) = (false, false, false);
            egui::Modal::new(egui::Id::unique("payplan_charge")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new("Payment Plan Charge").strong().size(15.0));
                let adjustment = c.charge.principal < 0.0;
                let rate_locked = w.view.plan.apr != 0.0;
                egui::Grid::new("payplan_charge_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Date");
                    ui.add(TextEdit::singleline(&mut c.date).desired_width(100.0));
                    ui.end_row();
                    ui.label("Principal");
                    ui.add_enabled(!rate_locked, TextEdit::singleline(&mut c.principal).desired_width(100.0));
                    ui.end_row();
                    if !adjustment {
                        ui.label("Interest");
                        ui.add_enabled(false, TextEdit::singleline(&mut c.interest).desired_width(100.0));
                        ui.end_row();
                    }
                    ui.label("Note");
                    super::spell::note(ui, &mut c.note, |t| t.desired_width(240.0).desired_rows(3));
                    ui.end_row();
                });
                if let Some(e) = &w.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                ui.horizontal(|ui| {
                    delete = ui.add_enabled(c.index.is_some(), Button::new("Delete")).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.button("Cancel").clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong())).clicked();
                    });
                });
            });
            if cancel {
                w.charge = None;
                w.error = None;
            } else if delete {
                let i = c.index.unwrap();
                match s.pay_plan_charge_delete(&mut w.view, &mut w.fields, i) {
                    Ok(()) => {
                        w.charge = None;
                        w.error = None;
                        w.refill(s);
                    }
                    Err(e) => w.error = Some(e.0),
                }
            } else if save {
                let c = w.charge.take().unwrap();
                match s.pay_plan_charge_save(&mut w.view, &mut w.fields, c.index, c.charge.clone(), &c.date, &c.principal, &c.interest, &c.note) {
                    Ok(()) => {
                        w.error = None;
                        w.refill(s);
                        if c.index.is_none() {
                            w.refill_sig(s);
                        }
                    }
                    Err(e) => {
                        w.error = Some(e.0);
                        w.charge = Some(c);
                    }
                }
            }
            return Ok(());
        }
        let (mut create, mut save, mut cancel, mut delete, mut close, mut add, mut clear, mut change) = (false, false, false, false, false, false, false, false);
        let (mut print, mut sign_print) = (false, false);
        let mut change_guar = false;
        let (mut recalc, mut adj, mut tx_credits) = (false, false, false);
        let guar_name = w.guar_name.clone();
        let mut edit_row: Option<usize> = None;
        let exclude_before = w.fields.exclude_past;
        let f = &mut w.fields;
        let v = &w.view;
        let t = &w.totals;
        egui::Modal::new(egui::Id::unique("payplan_edit")).show(ctx, |ui| {
            ui.set_min_width(1000.0);
            ui.set_max_width(1000.0);
            let title = if v.is_ins { "Insurance Payment Plan" } else { "Old Payment Plan" };
            ui.label(RichText::new(title).strong().size(15.0));
            if v.plan.is_closed {
                ui.colored_label(Color32::DARK_RED, "Closed");
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(380.0);
                    egui::Grid::new("payplan_top").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Patient");
                        ui.label(cd_core::format::patient_lf(&v.patient));
                        ui.end_row();
                        if v.is_ins {
                            ui.label("Insurance Plan");
                            ui.horizontal(|ui| {
                                ui.label(&v.ins_plan_text);
                                change = ui.small_button("Change").clicked();
                            });
                        } else {
                            ui.label("Guarantor");
                            ui.horizontal(|ui| {
                                ui.label(&guar_name);
                                change_guar = ui.small_button("Change").clicked();
                            });
                        }
                        ui.end_row();
                        ui.label("Date of Agreement");
                        ui.add(TextEdit::singleline(&mut f.date).desired_width(100.0));
                        ui.end_row();
                        ui.label("Category");
                        let name = v.categories.iter().find(|d| d.def_num == f.category).map_or("None".to_string(), |d| d.item_name.clone());
                        ComboBox::from_id_salt("payplan_cat").width(180.0).selected_text(name).show_ui(ui, |ui| {
                            ui.selectable_value(&mut f.category, 0, "None");
                            for d in &v.categories {
                                ui.selectable_value(&mut f.category, d.def_num, &d.item_name);
                            }
                        });
                        ui.end_row();
                        ui.label("Provider");
                        let name = v.providers.iter().find(|p| p.prov_num == f.prov_num).map_or(String::new(), |p| p.abbr.clone());
                        ComboBox::from_id_salt("payplan_prov").width(180.0).selected_text(name).show_ui(ui, |ui| {
                            for p in &v.providers {
                                ui.selectable_value(&mut f.prov_num, p.prov_num, &p.abbr);
                            }
                        });
                        ui.end_row();
                        ui.label("Tx Completed Amt");
                        // A patient plan's completed amount follows its treatment credits (read-only, as in 24.3).
                        ui.add_enabled(v.is_ins, TextEdit::singleline(&mut f.completed_amt).desired_width(100.0));
                        ui.end_row();
                        if !v.is_ins {
                            ui.label("Total Tx Amt");
                            ui.horizontal(|ui| {
                                ui.label(&t.total_tx);
                                tx_credits = ui.small_button("View Tx Credits").clicked();
                            });
                            ui.end_row();
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    ui.label(RichText::new("Terms").strong());
                    egui::Grid::new("payplan_terms").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Total Amount");
                        ui.add(TextEdit::singleline(&mut f.amount).desired_width(100.0));
                        ui.end_row();
                        ui.label("Date of First Payment");
                        ui.add(TextEdit::singleline(&mut f.date_first_pay).desired_width(100.0));
                        ui.end_row();
                        ui.label("Down Payment");
                        ui.add(TextEdit::singleline(&mut f.down_payment).desired_width(100.0));
                        ui.end_row();
                        ui.label("APR");
                        ui.add(TextEdit::singleline(&mut f.apr).desired_width(100.0));
                        ui.end_row();
                        if f.apr.trim().parse::<f64>().unwrap_or(0.0) != 0.0 {
                            ui.label("Interest starts after (periods)");
                            if ui.add(TextEdit::singleline(&mut f.interest_delay).desired_width(60.0)).changed() {
                                f.date_interest_start.clear();
                            }
                            ui.end_row();
                            ui.label("or on date");
                            if ui.add(TextEdit::singleline(&mut f.date_interest_start).desired_width(100.0)).changed() {
                                f.interest_delay.clear();
                            }
                            ui.end_row();
                        }
                        ui.label("Frequency");
                        ComboBox::from_id_salt("payplan_freq").width(160.0).selected_text(FREQUENCIES[f.frequency.clamp(0, 4) as usize]).show_ui(ui, |ui| {
                            for (i, n) in FREQUENCIES.iter().enumerate() {
                                ui.selectable_value(&mut f.frequency, i as i64, *n);
                            }
                        });
                        ui.end_row();
                        ui.label("Number of Payments");
                        if ui.add(TextEdit::singleline(&mut f.pay_count).desired_width(60.0)).changed() {
                            f.period_payment.clear();
                        }
                        ui.end_row();
                        ui.label("or Payment Amt");
                        if ui.add(TextEdit::singleline(&mut f.period_payment).desired_width(100.0)).changed() {
                            f.pay_count.clear();
                        }
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        create = ui.add(Button::new("Create Schedule")).clicked();
                        if v.is_ins {
                            ui.add_enabled(false, Button::new("Recalculate")).on_disabled_hover_text("Insurance payment plans can't be recalculated.");
                        } else {
                            recalc = ui.button("Recalculate").clicked();
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.set_width(260.0);
                    egui::Grid::new("payplan_sums").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                        for (l, x) in [
                            ("Total Cost of Loan", &t.total_cost),
                            ("Amount Paid", &format!("{:.2}", v.amt_paid)),
                            ("Principal Paid", &t.princ_paid),
                            ("Accumulated Due", &t.accumulated_due),
                        ] {
                            ui.label(l);
                            ui.label(x);
                            ui.end_row();
                        }
                    });
                    ui.label("Note");
                    super::spell::note(ui, &mut f.note, |t| t.desired_width(250.0).desired_rows(5));
                    if let Some(b) = &mut w.sig {
                        ui.label("Signature");
                        super::sig_box::show(ui, b, false, vec2(362.0, 79.0));
                    }
                });
            });
            ui.add_space(4.0);
            let mut g = cd_core::grid::Grid::new(
                "Amortization Schedule",
                &[("Date", 74.0), ("Provider", 60.0), ("Description", 220.0), ("Principal", 75.0), ("Interest", 65.0), ("Due", 75.0), ("Payment", 75.0), ("Adjustment", 80.0), ("Balance", 80.0)],
            );
            for r in &t.rows {
                g.add(cd_core::grid::cells(r.cells.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(980.0, 260.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "payplan_rows", &g, w.selected);
            if let Some(i) = r.clicked {
                w.selected = Some(i);
            }
            if let Some(i) = r.double_clicked {
                edit_row = Some(i);
            }
            ui.horizontal(|ui| {
                ui.label(format!(
                    "Current Totals:  Principal {}   Interest {}   Due {}   Payment {}   Adjustment {}   Balance {}",
                    t.principal, t.interest, t.due, t.payment, t.adjustment, t.balance
                ));
            });
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                clear = ui.button("Clear Schedule").clicked();
                if !v.is_ins {
                    adj = ui.button("Add Adjustment").clicked();
                }
                ui.checkbox(&mut f.exclude_past, "Exclude past activity");
            });
            if let Some(e) = &w.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                if !v.is_new {
                    delete = ui.add_enabled(!v.plan.is_closed, Button::new("Delete")).clicked();
                    close = ui.add_enabled(!v.plan.is_closed, Button::new("Close Plan")).clicked();
                }
                if w.use_sig {
                    sign_print = ui.button(if w.sig_visible { "View & Print" } else { "Sign & Print" }).clicked();
                } else {
                    print = ui.button("Print").clicked();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    let label = if v.plan.is_closed { "Reopen" } else { "Save" };
                    save = ui.add(Button::new(RichText::new(label).strong()).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if w.fields.exclude_past != exclude_before {
            w.refill(s);
        }
        if let Some(i) = edit_row {
            match w.totals.rows.get(i).map(|r| r.tag.clone()) {
                Some(RowTag::Charge(k)) => {
                    let c = w.view.charges[k].clone();
                    w.charge = Some(ChargeEdit { index: Some(k), date: cd_core::format::short_date(c.charge_date), principal: format!("{:.2}", c.principal), interest: format!("{:.2}", c.interest), note: c.note.clone(), charge: c });
                }
                Some(RowTag::Claim(n)) => open_claim = Some(n),
                Some(RowTag::Split(n)) => open_split = Some(n),
                None => {}
            }
        }
        if tx_credits {
            w.open_credits(s);
        }
        if recalc {
            w.error = None;
            match s.pay_plan_recalc_check(&w.view, &mut w.fields) {
                Ok(()) => w.recalc = Some(Default::default()),
                Err(e) => w.error = Some(e.0),
            }
        }
        if adj {
            w.error = None;
            match s.pay_plan_adj_check(&w.view) {
                Ok(allowed) => w.adj = Some(super::pay_plan_more::AdjUi { amount: String::new(), line_item: false, line_enabled: allowed, error: None }),
                Err(e) => w.error = Some(e.0),
            }
        }
        if change {
            match s.preauth_plan_choices(w.view.plan.pat_num) {
                Ok(choices) => w.picker = Some((choices, None)),
                Err(e) => w.error = Some(e.0),
            }
        }
        if create {
            w.error = None;
            match s.pay_plan_create_schedule(&mut w.view, &mut w.fields, false) {
                Ok(Some(q)) => w.question = Some(q),
                Ok(None) => {}
                Err(e) => w.error = Some(e.0),
            }
            w.refill(s);
            w.refill_sig(s);
        }
        if print {
            // butPrint_Click: SaveData(isPrinting), then the sheet printed (PayPlansUseSheets) or the classic report.
            w.error = None;
            match s.pay_plan_save_for_sheet(&mut w.view, &mut w.fields, true) {
                Err(e) => w.error = Some(e.0),
                Ok(()) => {
                    w.refill(s);
                    if s.db.pref("PayPlansUseSheets").ok().flatten().as_deref() == Some("1") {
                        let r = s.pay_plan_sheet_pat(&w.view, w.opened_new).map_err(|e| e.0).and_then(|f| super::sheets_fill::print_sheet_pub(s, &cd_core::pay_plans::sheet::pay_plan_print_copy(&f)));
                        if let Err(e) = r {
                            w.error = Some(e);
                        }
                    } else {
                        // The classic report (ReportComplex) in its preview window.
                        let rows = w.totals.rows.clone();
                        let r = s.pay_plan_terms_pat(&w.view, &w.fields, &rows).and_then(|r| Ok(r.doc(s.report_wrap_columns()?)));
                        match r {
                            Ok(doc) => w.terms = Some(TermsPreview::new(doc)),
                            Err(e) => w.error = Some(e.0),
                        }
                    }
                }
            }
        }
        let mut sheet_to_open = None;
        if sign_print {
            // butSignPrint_Click: HasErrors and SaveData, then the plan's sheet in the fill window.
            w.error = None;
            match s.pay_plan_save_for_sheet(&mut w.view, &mut w.fields, false).and_then(|_| s.pay_plan_sheet_pat(&w.view, w.opened_new)) {
                Ok(f) => {
                    w.refill(s);
                    w.sheet_wait = true;
                    sheet_to_open = Some(f);
                }
                Err(e) => w.error = Some(e.0),
            }
        }
        if add {
            match s.pay_plan_new_charge(&w.view, &w.fields) {
                Ok(c) => w.charge = Some(ChargeEdit { index: None, date: cd_core::format::short_date(c.charge_date), principal: "0.00".into(), interest: "0.00".into(), note: String::new(), charge: c }),
                Err(e) => w.error = Some(e.0),
            }
        }
        if clear {
            w.confirm = Some(CONFIRM_CLEAR);
        }
        if delete {
            w.confirm = Some(CONFIRM_DELETE);
        }
        if close {
            if w.view.is_ins {
                w.confirm = Some(CONFIRM_CLOSE);
            } else {
                match s.pay_plan_close_pat_question(&w.view, &w.fields) {
                    Ok(q) => w.close_pat = Some(q),
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        if change_guar {
            match s.pay_plan_guar_check(&w.view, &w.fields) {
                Ok(()) => w.pick_requested = true,
                Err(e) => w.error = Some(e.0),
            }
        }
        if save {
            w.error = None;
            s.db.ensure_connected().map_err(|e| e.to_string())?;
            if w.view.plan.is_closed {
                // Reopen: the window's plan opens again; Save then saves it.
                w.view.plan.is_closed = false;
            } else {
                match s.pay_plan_save(&mut w.view, &mut w.fields, &[]) {
                    Ok(None) => closed = true,
                    Ok(Some(q)) => w.question = Some(q),
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        if cancel {
            if let Err(e) = s.pay_plan_cancel_new(&w.view) {
                w.error = Some(e.0);
            } else {
                closed = true;
            }
        }
        if closed {
            self.pay_plan = None;
            self.account = None;
            return Ok(());
        }
        if let Some(f) = sheet_to_open {
            self.sheets_fill.pp_saved = None;
            self.sheets_fill_show_new(f);
            return Ok(());
        }
        if let Some(n) = open_claim {
            return self.edit_claim(n);
        }
        if let Some(n) = open_split {
            let sp = self.session.db.select_one::<cd_model::PaySplit>(n).map_err(|e| e.to_string())?;
            match sp.and_then(|sp| (sp.pay_num != 0).then_some(sp)) {
                Some(sp) => {
                    let pat = self.pay_plan.as_ref().map_or(sp.pat_num, |w| w.view.plan.pat_num);
                    if let Some(w) = &mut self.pay_plan {
                        w.awaiting_payment = true;
                    }
                    return self.edit_payment(sp.pay_num, pat);
                }
                None => {
                    if let Some(w) = &mut self.pay_plan {
                        w.error = Some("No payment exists.  Please run database maintenance method PaySplitWithInvalidPayNum".into());
                    }
                }
            }
        }
        Ok(())
    }
}

impl PayPlanWindow {
    pub(super) fn refill_pub(&mut self, s: &mut cd_core::Session) {
        self.refill(s);
    }

    /// FillSignatureBox.
    pub(super) fn refill_sig(&mut self, s: &mut cd_core::Session) {
        if let Err(e) = s.pay_plan_sig_refill(&mut self.view) {
            self.error = Some(e.0);
        }
        self.sync_sig();
    }

    /// The box as drawn: the window's signature box state while it shows.
    pub(super) fn sync_sig(&mut self) {
        let b = &self.view.sig_box;
        self.sig = self.sig_visible.then(|| super::sig_box::SigBox::shown(&cd_core::signatures::SigShown { points: b.points.clone(), invalid: b.invalid }));
    }

    fn refill(&mut self, s: &mut cd_core::Session) {
        match s.pay_plan_fill(&self.view, &mut self.fields) {
            Ok(t) => self.totals = t,
            Err(e) => self.error = Some(e.0),
        }
    }
}
