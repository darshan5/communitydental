//! The dynamic payment plan window (FormPayPlanDynamic): terms, the Charges and Attached Production tabs, the
//! production picker, Create Schedule, Save, Delete and Cancel.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::dyn_plans::{DynFields, DynTotals, DynView, ProdChoice};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

pub(super) struct DynPlanWindow {
    pub view: DynView,
    pub fields: DynFields,
    pub totals: DynTotals,
    pub prod_rows: Vec<Vec<String>>,
    pub error: Option<String>,
    /// 0 Charges, 1 Attached Production.
    pub tab: usize,
    pub picker: Option<(Vec<ProdChoice>, Vec<usize>)>,
    pub prod_selected: Vec<usize>,
    /// The override box being typed: production index and text.
    pub override_edit: Option<(usize, String)>,
    pub confirm: Option<&'static str>,
    /// The guarantor's "..." passed its checks: Select Patient opens next frame.
    pub pick_requested: bool,
    /// The plan's signature, shown read only (signing is Sign & Print's payment plan sheet).
    pub sig: Option<super::sig_box::SigBox>,
    pub sig_visible: bool,
    /// Sign & Print shows in place of Print (PayPlansUseSheets with a signature box on the sheet).
    pub use_sig: bool,
    /// Sign & Print's sheet is open in the fill window.
    pub sheet_wait: bool,
    /// The terms-changed question was asked for Sign & Print (Yes saves, then the sheet opens).
    pub sign_after: bool,
    /// The classic Payment Plan Terms printout's preview, open over the window.
    pub terms: Option<super::pay_plan::TermsPreview>,
}

const FREQUENCIES: [&str; 5] = ["Weekly", "Every Other Week", "Specific Day of Month", "Monthly", "Quarterly"];
const CONFIRM_CLOSE: &str = "Closing out this payment plan will remove interest from all future charges and make them due immediately.  Do you want to continue?";
const CONFIRM_DELETE: &str = "Delete payment plan? All debits and credits will also be deleted, and all recurring charges associated to the payment plan will stop and their settings will be cleared.";
const CONFIRM_REMOVE: &str = "The selected item will be permanently deleted from the Payment Plan.\r\nThis cannot be undone. Continue?";
const CONFIRM_CHANGED: &str = "The payment plan terms have been changed. You should use the Create Schedule button before saving. Continue anyway?";

impl Main {
    /// The patient picked in Select Patient as the plan's guarantor: FillCharges(isSilent) after.
    pub(super) fn dyn_guarantor_picked(&mut self, pat_num: i64) -> Outcome<()> {
        let Some(w) = &mut self.dyn_plan else { return Ok(()) };
        let s = &mut self.session;
        s.dyn_guarantor_set(&mut w.view, pat_num).map_err(|e| e.0)?;
        if let Ok(t) = s.dyn_fill(&mut w.view, &w.fields) {
            w.totals = t;
        }
        Ok(())
    }

    /// Payment Plan > Dynamic Payment Plan in the Account.
    pub(super) fn new_dyn_plan(&mut self, pat_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let (view, fields) = self.session.dyn_plan_new(pat_num).map_err(|e| e.0)?;
        self.open_dyn_plan(view, fields, 1)
    }

    pub(super) fn edit_dyn_plan(&mut self, pay_plan_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let (view, fields) = self.session.dyn_plan_open(pay_plan_num).map_err(|e| e.0)?;
        self.open_dyn_plan(view, fields, 0)
    }

    fn open_dyn_plan(&mut self, mut view: DynView, fields: DynFields, tab: usize) -> Outcome<()> {
        let totals = self.session.dyn_fill(&mut view, &fields).unwrap_or_default();
        let prod_rows = self.session.dyn_prod_rows(&view).map_err(|e| e.0)?;
        self.dyn_plan = Some(Box::new(DynPlanWindow { view, fields, totals, prod_rows, error: None, tab, picker: None, prod_selected: vec![], override_edit: None, confirm: None, pick_requested: false, sig: None, sig_visible: false, use_sig: false, sheet_wait: false, sign_after: false, terms: None }));
        let use_sig = self.session.pay_plan_sheet_has_sig().map_err(|e| e.0)?;
        if let Some(w) = &mut self.dyn_plan {
            w.use_sig = use_sig;
            w.sig_visible = !w.view.plan.signature.is_empty();
            w.sync_sig();
        }
        Ok(())
    }

    pub(super) fn show_dyn_plan(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // Hidden while Select Patient picks the new guarantor.
        if self.pick_for == Some(super::shell::PickFor::DynGuarantor) && self.find.is_some() {
            return Ok(());
        }
        if self.dyn_plan.as_ref().is_some_and(|w| w.pick_requested) {
            if let Some(w) = &mut self.dyn_plan {
                w.pick_requested = false;
            }
            self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
            self.pick_for = Some(super::shell::PickFor::DynGuarantor);
            return Ok(());
        }
        // The Payment Plan Terms preview (FormReportComplex.ShowDialog): the window waits while it is open.
        if let Some(w) = &mut self.dyn_plan {
            if let Some(pv) = &mut w.terms {
                if !pv.show(ctx, &mut self.session) {
                    w.terms = None;
                }
                return Ok(());
            }
        }
        // Sign & Print's sheet: waiting while it's open; afterwards the signature is checked whatever the sheet's
        // result (a blank one clears the box), as butSignPrint_Click does.
        if self.dyn_plan.as_ref().is_some_and(|w| w.sheet_wait) {
            if self.sheets_fill_is_open() {
                return Ok(());
            }
            let saved = self.sheets_fill.pp_saved.take();
            if let Some(w) = &mut self.dyn_plan {
                w.sheet_wait = false;
                if let Some(p) = saved {
                    w.view.plan.signature = p.signature;
                    w.view.plan.sig_is_topaz = p.sig_is_topaz;
                }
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
        let Some(w) = &mut self.dyn_plan else { return Ok(()) };
        let s = &mut self.session;
        let mut closed = false;
        let mut sheet_to_open = None;
        if let Some(text) = w.confirm {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("dyn_confirm")).show(ctx, |ui| {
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
                Some(false) => {
                    w.confirm = None;
                    w.sign_after = false;
                }
                Some(true) => {
                    w.confirm = None;
                    w.error = None;
                    if text == CONFIRM_CLOSE {
                        match s.dyn_close_out(&mut w.view, &mut w.fields) {
                            Ok(()) => closed = true,
                            Err(e) => w.error = Some(e.0),
                        }
                    } else if text == CONFIRM_DELETE {
                        match s.dyn_delete(&w.view, &w.fields) {
                            Ok(()) => closed = true,
                            Err(e) => w.error = Some(e.0),
                        }
                    } else if text == CONFIRM_REMOVE {
                        let which = w.prod_selected.clone();
                        match s.dyn_remove_production(&mut w.view, &mut w.fields, &which) {
                            Ok(true) => w.error = Some("Some production was not able to be removed due to having patient payments attached. Remove those first.".into()),
                            Ok(false) => {}
                            Err(e) => w.error = Some(e.0),
                        }
                        w.prod_selected.clear();
                        w.refill(s);
                    } else if w.sign_after {
                        w.sign_after = false;
                        match s.dyn_save(&mut w.view, &mut w.fields, true).and_then(|_| s.pay_plan_sheet_dyn(&w.view, false)) {
                            Ok(f) => {
                                w.refill(s);
                                w.refill_sig(s);
                                w.sheet_wait = true;
                                sheet_to_open = Some(f);
                            }
                            Err(e) => w.error = Some(e.0),
                        }
                    } else {
                        match s.dyn_save(&mut w.view, &mut w.fields, true) {
                            Ok(_) => closed = true,
                            Err(e) => w.error = Some(e.0),
                        }
                    }
                }
            }
            if closed {
                self.dyn_plan = None;
                self.account = None;
            }
            if let Some(f) = sheet_to_open {
                self.sheets_fill.pp_saved = None;
                self.sheets_fill_show_new(f);
            }
            return Ok(());
        }
        // FormProdSelect.
        if let Some((choices, picked)) = &mut w.picker {
            let (mut ok, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("dyn_prod_pick")).show(ctx, |ui| {
                ui.set_width(720.0);
                ui.label(RichText::new(format!("Production for {}", cd_core::format::patient_fl(&w.view.patient))).strong().size(15.0));
                let mut g = cd_core::grid::Grid::new("Production", &[("Date", 70.0), ("Prov", 80.0), ("Status", 110.0), ("Type", 260.0), ("Amount Original", 90.0), ("Amount End", 80.0)]);
                for c in choices.iter() {
                    g.add(cd_core::grid::cells(vec![
                        cd_core::format::short_date(c.date),
                        c.prov_abbr.clone(),
                        c.status.clone(),
                        c.description.clone(),
                        cd_core::format::currency(c.amount_original),
                        cd_core::format::currency(c.amount_end),
                    ]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(700.0, 260.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = picked.clone();
                let r = widgets::grid_with(&mut child, "dyn_prod_choices", &g, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    if ui.input(|x| x.modifiers.command) {
                        if let Some(k) = picked.iter().position(|x| *x == i) {
                            picked.remove(k);
                        } else {
                            picked.push(i);
                        }
                    } else {
                        *picked = vec![i];
                    }
                }
                if let Some(i) = r.double_clicked {
                    *picked = vec![i];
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
                if picked.is_empty() {
                    w.error = Some("Please select an item first.".into());
                } else {
                    let chosen: Vec<ProdChoice> = picked.iter().filter_map(|i| choices.get(*i).cloned()).collect();
                    w.picker = None;
                    if let Err(e) = s.dyn_add_production(&mut w.view, &mut w.fields, &chosen) {
                        w.error = Some(e.0);
                    }
                    w.view.created_schedule = false;
                    w.refill(s);
                }
            }
            return Ok(());
        }
        let (mut create, mut save, mut cancel, mut delete, mut add, mut remove) = (false, false, false, false, false, false);
        let (mut print, mut sign_print) = (false, false);
        let mut close_plan = false;
        let mut change_guar = false;
        let guar_name = s.db.select_one::<cd_model::Patient>(w.view.plan.guarantor).ok().flatten().map(|p| cd_core::format::patient_lf(&p)).unwrap_or_default();
        let mut commit_override: Option<(usize, String)> = None;
        let terms_before = w.terms_key();
        let lock_before = w.view.lock_checked;
        let f = &mut w.fields;
        let v = &mut w.view;
        let t = &w.totals;
        egui::Modal::new(egui::Id::unique("dyn_plan_edit")).show(ctx, |ui| {
            ui.set_min_width(1000.0);
            ui.set_max_width(1000.0);
            ui.label(RichText::new("Dynamic Payment Plan").strong().size(15.0));
            if v.plan.is_closed {
                ui.colored_label(Color32::DARK_RED, "Closed");
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    egui::Grid::new("dyn_top").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Patient");
                        ui.label(cd_core::format::patient_lf(&v.patient));
                        ui.end_row();
                        ui.label("Guarantor");
                        ui.horizontal(|ui| {
                            ui.label(&guar_name);
                            change_guar = ui.add(Button::new("...").small()).on_hover_text("Change the guarantor").clicked();
                        });
                        ui.end_row();
                        ui.label("Date of Agreement");
                        ui.add(TextEdit::singleline(&mut f.date).desired_width(100.0));
                        ui.end_row();
                        ui.label("Category");
                        let name = v.categories.iter().find(|d| d.def_num == f.category).map_or("None".to_string(), |d| d.item_name.clone());
                        ComboBox::from_id_salt("dyn_cat").width(180.0).selected_text(name).show_ui(ui, |ui| {
                            ui.selectable_value(&mut f.category, 0, "None");
                            for d in &v.categories {
                                ui.selectable_value(&mut f.category, d.def_num, &d.item_name);
                            }
                        });
                        ui.end_row();
                        ui.label("Tx Completed Amt");
                        ui.label(&f.completed_amt);
                        ui.end_row();
                        ui.label("Total Principal");
                        ui.label(&f.total_principal);
                        ui.end_row();
                    });
                    ui.add_enabled(!v.plan.is_locked, egui::Checkbox::new(&mut v.lock_checked, "Permanent Lock"));
                });
                let editable = v.is_new;
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    ui.label(RichText::new("Terms").strong());
                    ui.add_enabled_ui(editable, |ui| {
                        egui::Grid::new("dyn_terms").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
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
                            ui.label("Frequency");
                            ComboBox::from_id_salt("dyn_freq").width(160.0).selected_text(FREQUENCIES[f.frequency.clamp(0, 4) as usize]).show_ui(ui, |ui| {
                                for (i, n) in FREQUENCIES.iter().enumerate() {
                                    ui.selectable_value(&mut f.frequency, i as i64, *n);
                                }
                            });
                            ui.end_row();
                            ui.label("Treatment planned");
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut f.tp_option, 1, "Await Complete");
                                ui.radio_value(&mut f.tp_option, 2, "Treat as Complete");
                            });
                            ui.end_row();
                        });
                    });
                    create = ui.add_enabled(editable, Button::new("Create Schedule")).clicked();
                });
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    egui::Grid::new("dyn_sums").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                        for (l, x) in [("Total Cost of Loan", &t.total_cost), ("Amount Paid", &format!("{:.2}", v.amount_paid)), ("Principal Paid", &t.princ_paid), ("Accumulated Due", &t.accumulated_due)] {
                            ui.label(l);
                            ui.label(x);
                            ui.end_row();
                        }
                    });
                    ui.label("Note");
                    super::spell::note(ui, &mut f.note, |t| t.desired_width(290.0).desired_rows(5));
                    if let Some(b) = &mut w.sig {
                        ui.label("Signature");
                        super::sig_box::show(ui, b, false, vec2(362.0, 79.0));
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut w.tab, 0, "Charges");
                ui.selectable_value(&mut w.tab, 1, "Attached Production");
            });
            if w.tab == 0 {
                let mut g = cd_core::grid::Grid::new("Amortization Schedule", &[("Date", 74.0), ("Description", 240.0), ("Principal", 90.0), ("Interest", 80.0), ("Due", 90.0), ("Payment", 90.0), ("Balance", 90.0)]);
                for r in &t.rows {
                    g.add(cd_core::grid::cells(r.cells.clone()));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(980.0, 260.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                widgets::grid(&mut child, "dyn_rows", &g, None);
                ui.label(format!("Current Totals:  Principal {}   Interest {}   Due {}   Payment {}   Balance {}", t.principal, t.interest, t.due, t.payment, t.balance));
                ui.checkbox(&mut f.exclude_past, "Exclude past activity");
            } else {
                let mut g = cd_core::grid::Grid::new("Attached Production", &[("Date Showing", 80.0), ("Date Production", 90.0), ("Provider", 70.0), ("Description", 420.0), ("Amount", 80.0), ("Amount Override", 100.0)]);
                for r in &w.prod_rows {
                    g.add(cd_core::grid::cells(r.clone()));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(980.0, 230.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = w.prod_selected.clone();
                let r = widgets::grid_with(&mut child, "dyn_prod", &g, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    w.prod_selected = vec![i];
                    let cur = v.prod.get(i).map_or(String::new(), |p| if p.amount_override == 0.0 { String::new() } else { format!("{:.2}", p.amount_override) });
                    w.override_edit = Some((i, cur));
                }
                ui.horizontal(|ui| {
                    let unlocked = !v.lock_checked;
                    add = ui.add_enabled(unlocked, Button::new("Add")).clicked();
                    remove = ui.add_enabled(unlocked, Button::new("Delete")).clicked();
                    if let Some((i, text)) = &mut w.override_edit {
                        ui.label("Amount Override");
                        let resp = ui.add_enabled(unlocked, TextEdit::singleline(text).desired_width(90.0));
                        if resp.lost_focus() {
                            commit_override = Some((*i, text.clone()));
                        }
                    }
                });
            }
            if let Some(e) = &w.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                if !v.is_new {
                    delete = ui.add_enabled(!v.plan.is_closed, Button::new("Delete")).clicked();
                    close_plan = ui.add_enabled(!v.plan.is_closed, Button::new("Close Plan")).clicked();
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
        if w.terms_key() != terms_before {
            w.view.created_schedule = false;
        }
        if w.view.lock_checked != lock_before && w.view.lock_checked {
            // CheckProductionLock: checking it creates the schedule.
            w.error = None;
            match s.dyn_create_schedule(&mut w.view, &mut w.fields) {
                Ok(t) => w.totals = t,
                Err(e) => {
                    w.view.lock_checked = false;
                    w.error = Some(e.0);
                }
            }
        }
        if let Some((i, text)) = commit_override {
            s.dyn_set_override(&mut w.view, &mut w.fields, i, &text);
            w.view.created_schedule = false;
            w.refill(s);
        }
        if change_guar {
            match s.dyn_guarantor_check(&w.view) {
                Ok(()) => w.pick_requested = true,
                Err(e) => w.error = Some(e.0),
            }
        }
        if create {
            w.error = None;
            match s.dyn_create_schedule(&mut w.view, &mut w.fields) {
                Ok(t) => {
                    w.totals = t;
                    w.tab = 0;
                }
                Err(e) => w.error = Some(e.0),
            }
            if let Ok(r) = s.dyn_prod_rows(&w.view) {
                w.prod_rows = r;
            }
            w.refill_sig(s);
        }
        if print {
            // butPrint_Click: the sheet printed (PayPlansUseSheets) or the classic report, after the terms are checked.
            w.error = None;
            if s.db.pref("PayPlansUseSheets").ok().flatten().as_deref() == Some("1") {
                let r = s.dyn_terms_from_ui(&w.view, &w.fields, true, true).map_err(|e| e.0).and_then(|_| s.pay_plan_sheet_dyn(&w.view, false).map_err(|e| e.0)).and_then(|f| super::sheets_fill::print_sheet_pub(s, &cd_core::pay_plans::sheet::pay_plan_print_copy(&f)));
                if let Err(e) = r {
                    w.error = Some(e);
                }
            } else {
                // ValidateTerms and TryGetTermsFromUI, then the classic report (ReportComplex) in its preview window.
                let rows = w.totals.rows.clone();
                let r = s
                    .dyn_terms_from_ui(&w.view, &w.fields, true, true)
                    .and_then(|t| s.pay_plan_terms_dyn(&w.view, &w.fields, &t, &rows))
                    .and_then(|r| Ok((r, s.report_wrap_columns()?)));
                match r {
                    Ok((r, wrap)) => w.terms = Some(super::pay_plan::TermsPreview::new(r, wrap)),
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        if sign_print {
            // butSignPrint_Click: SaveData (the terms-changed question first), then the plan's sheet.
            w.error = None;
            match s.dyn_save(&mut w.view, &mut w.fields, false) {
                Ok(true) => match s.pay_plan_sheet_dyn(&w.view, false) {
                    Ok(f) => {
                        w.refill(s);
                        w.refill_sig(s);
                        w.sheet_wait = true;
                        sheet_to_open = Some(f);
                    }
                    Err(e) => w.error = Some(e.0),
                },
                Ok(false) => {
                    w.sign_after = true;
                    w.confirm = Some(CONFIRM_CHANGED);
                }
                Err(e) => w.error = Some(e.0),
            }
        }
        if add {
            match s.dyn_prod_choices(&w.view) {
                Ok(c) => w.picker = Some((c, vec![])),
                Err(e) => w.error = Some(e.0),
            }
        }
        if remove {
            if w.prod_selected.is_empty() {
                w.error = Some("Please select an item from the grid to remove.".into());
            } else {
                w.confirm = Some(CONFIRM_REMOVE);
            }
        }
        if delete {
            w.confirm = Some(CONFIRM_DELETE);
        }
        if close_plan {
            w.confirm = Some(CONFIRM_CLOSE);
        }
        if save {
            w.error = None;
            s.db.ensure_connected().map_err(|e| e.to_string())?;
            if w.view.plan.is_closed {
                w.view.plan.is_closed = false;
            } else {
                match s.dyn_save(&mut w.view, &mut w.fields, false) {
                    Ok(true) => closed = true,
                    Ok(false) => w.confirm = Some(CONFIRM_CHANGED),
                    Err(e) => w.error = Some(e.0),
                }
            }
        }
        if cancel {
            match s.dyn_cancel_new(&w.view) {
                Ok(()) => closed = true,
                Err(e) => w.error = Some(e.0),
            }
        }
        if closed {
            self.dyn_plan = None;
            self.account = None;
        }
        if let Some(f) = sheet_to_open {
            self.sheets_fill.pp_saved = None;
            self.sheets_fill_show_new(f);
        }
        Ok(())
    }
}

impl DynPlanWindow {
    /// signatureBoxWrapper.FillSignature with the plan's key as it stands.
    fn refill_sig(&mut self, s: &mut cd_core::Session) {
        if let Err(e) = s.pay_plan_box_refill(&self.view.plan, &mut self.view.sig_box) {
            self.error = Some(e.0);
        }
        self.sync_sig();
    }

    fn sync_sig(&mut self) {
        let b = &self.view.sig_box;
        self.sig = self.sig_visible.then(|| super::sig_box::SigBox::shown(&cd_core::signatures::SigShown { points: b.points.clone(), invalid: b.invalid }));
    }

    fn refill(&mut self, s: &mut cd_core::Session) {
        match s.dyn_fill(&mut self.view, &self.fields) {
            Ok(t) => self.totals = t,
            Err(e) => self.error = Some(e.0),
        }
        if let Ok(r) = s.dyn_prod_rows(&self.view) {
            self.prod_rows = r;
        }
    }

    /// The terms as typed, to notice changes after Create Schedule.
    fn terms_key(&self) -> String {
        let f = &self.fields;
        format!("{}|{}|{}|{}|{}|{}|{}|{}|{}", f.date_first_pay, f.down_payment, f.apr, f.interest_delay, f.date_interest_start, f.pay_count, f.period_payment, f.frequency, f.tp_option)
    }
}
