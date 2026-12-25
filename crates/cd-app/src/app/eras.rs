//! Manage > ERAs: the ERA list (FormEtrans835s: dates, carrier, check/trace number, amounts, statuses, Refresh,
//! importing the report files in a clearinghouse's report folder), the ERA window (FormEtrans835Edit: payer, payee
//! and payment, the claims paid with their Recd status, provider adjustments, totals, note, Claim Details, Detach,
//! Find Claim Match, Raw Message, Delete, Save), a claim's explanation of benefits (FormEtrans835ClaimEdit), entering a
//! claim's payment from the ERA (EtransL.ImportEraClaimData, FormEtrans835ClaimPay), Auto Process, Batch
//! (EtransL.FinalizeBatchPayment) and the EOB picker for an 835 holding several (FormEtrans835PickEob).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::era_pay::{ClaimSelect, ClaimSelectOk, EraBatch, EraClaimOpen, EraPay, EraPayAnswers, EraPaySave};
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
    /// Double-clicking a claim: the supplemental question and the insurance payment plan pick before the payment window.
    pub(super) claim_ask: Option<ClaimAsk>,
    /// FormEtrans835ClaimPay while it shows.
    pub(super) pay: Option<PayWin>,
    /// After the payment was saved: the unsent secondary claims prompt.
    pub(super) secondaries: Vec<i64>,
    /// "There are preauths that have not been attached to an internal claim..." (Yes/No) for Batch.
    pub(super) preauth_ask: bool,
    /// FormEtrans835ClaimSelect when the ERA's claim was not found.
    pub(super) claim_select: Option<ClaimSelWin>,
    /// Add Tracking Status: the claim picker was opened for it (not for a payment).
    track_select: bool,
    /// Add Tracking Status's window and the ERA claim row it is for.
    tracking: Option<(super::etrans_view::TrackWin, usize)>,
}

/// FormEtrans835ClaimSelect while it shows: the question asked by OK, the answers given, and a patient pick asked for.
pub(super) struct ClaimSelWin {
    pub(super) cs: ClaimSelect,
    ask: Option<ClaimSelectOk>,
    fee_ok: bool,
    date_ok: bool,
    pick_requested: bool,
}

/// What is asked between double-clicking a claim and the payment window.
#[derive(Clone)]
pub(super) enum ClaimAsk {
    /// "You are about to post supplemental payments to this claim.\r\nContinue?" (Yes/No).
    Supplemental { row: usize, claim_num: i64, pay_plans: Vec<cd_core::claims::InsPayPlanRow>, single: i64 },
    /// FormPayPlanSelect: the plans and the row selected.
    PayPlan { row: usize, claim_num: i64, pay_plans: Vec<cd_core::claims::InsPayPlanRow>, selected: Option<usize> },
}

/// FormEtrans835ClaimPay: the payment, its rows, the row selected (a shown row), the answers given to Save's
/// questions, the question showing and the error.
pub(super) struct PayWin {
    pub(super) p: EraPay,
    rows: Vec<Vec<String>>,
    pub(super) selected: Option<usize>,
    ans: EraPayAnswers,
    pub(super) ask: Option<PayAsk>,
    pub(super) error: Option<String>,
}

#[derive(Clone, PartialEq)]
pub(super) enum PayAsk {
    /// Save's remaining-amount-negative question (OK/Cancel).
    Credits(String),
    /// Deductible's remaining-amount-negative question (OK/Cancel).
    DeductCredits(String),
    /// "Some of the EOB totals do not match the totals entered.  Continue?" (Yes/No).
    Totals,
    /// The allowed fee schedule question (Yes/No).
    Allowed(String),
    /// "Write off unpaid amount on each procedure?" (OK/Cancel).
    WriteOff,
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
    /// FormEtrans835PickEob: the 835's etrans, its EOBs (transaction set ids) and the one selected.
    pub(super) pick_eob: Option<(i64, Vec<String>, Option<usize>)>,
}

const STATUSES: [X835Status; 4] = [X835Status::Unprocessed, X835Status::Partial, X835Status::NotFinalized, X835Status::Finalized];

impl EraViewState {
    #[cfg(test)]
    pub(super) fn for_test(v: EraView, selected: Vec<usize>) -> Self {
        EraViewState::new(v, selected)
    }

    /// The payment window for the claim of row `row` (TryImportEraClaimData, then FormEtrans835ClaimPay).
    pub(super) fn start_pay(&mut self, s: &mut cd_core::Session, row: usize, claim_num: i64, pay_plan: i64) -> Result<(), String> {
        let p = s.era_pay_start(&self.v, row, claim_num, pay_plan).map_err(|e| e.0)?;
        let rows = s.era_pay_rows(&p).map_err(|e| e.0)?;
        self.pay = Some(PayWin { p, rows, selected: None, ans: EraPayAnswers::default(), ask: None, error: None });
        Ok(())
    }

    fn pay_refresh(&mut self, s: &mut cd_core::Session) {
        let _ = s.era_refresh(&self.v.era).map(|(a, c)| {
            self.v.attaches = a;
            self.v.cps = c;
        });
    }

    /// FormEtrans835ClaimPay.
    fn show_pay(&mut self, ctx: &egui::Context, s: &mut cd_core::Session) {
        let Some(w) = self.pay.as_mut() else { return };
        if let Some(a) = w.ask.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("era_pay_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                let (text, yes, no) = match &a {
                    PayAsk::Credits(m) | PayAsk::DeductCredits(m) => (m.clone(), "OK", "Cancel"),
                    PayAsk::Totals => ("Some of the EOB totals do not match the totals entered.  Continue?".to_string(), "Yes", "No"),
                    PayAsk::Allowed(m) => (m.clone(), "Yes", "No"),
                    PayAsk::WriteOff => ("Write off unpaid amount on each procedure?".to_string(), "OK", "Cancel"),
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
            let Some(yes) = answer else { return };
            w.ask = None;
            match a {
                PayAsk::WriteOff => {
                    if yes {
                        if let Err(e) = s.era_pay_write_off(&mut w.p) {
                            w.error = Some(e.0);
                        }
                    }
                }
                PayAsk::DeductCredits(_) => {
                    if yes {
                        let sel = w.selected;
                        match s.era_pay_deductible(&mut w.p, sel, true) {
                            Ok(_) => {}
                            Err(e) => w.error = Some(e.0),
                        }
                    }
                }
                PayAsk::Credits(_) | PayAsk::Totals | PayAsk::Allowed(_) => {
                    if !yes && !matches!(a, PayAsk::Allowed(_)) {
                        w.ans = EraPayAnswers::default();
                        return;
                    }
                    match a {
                        PayAsk::Credits(_) => w.ans.credits_ok = true,
                        PayAsk::Totals => w.ans.totals_ok = true,
                        _ => w.ans.allowed = Some(yes),
                    }
                    self.pay_save(s);
                }
            }
            return;
        }
        let (mut save, mut cancel, mut deduct, mut write_off) = (false, false, false, false);
        let mut include = w.p.include_wo;
        let shown = w.p.shown();
        let totals = w.p.totals();
        let title = format!("Enter Payment - {}", w.p.patient.l_name.clone() + ", " + &w.p.patient.f_name);
        let mut open = true;
        egui::Window::new(title).id(egui::Id::unique("era_pay")).default_size([1050.0, 520.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                deduct = ui.button("Deductible").on_hover_text("Move the deductible to the selected line").clicked();
                write_off = ui.button("Write Off").on_hover_text("Write off the unpaid amount of each procedure").clicked();
                if w.p.show_include_wo {
                    ui.checkbox(&mut include, "Include WO Percentage/CoPay");
                }
            });
            egui::Grid::new("era_pay_lines").num_columns(13).striped(true).spacing([6.0, 4.0]).show(ui, |ui| {
                for h in ["", "Date", "Prov", "Code", "Tth", "Description", "Fee Billed", "Deduct", "Allowed", if w.p.is_preauth { "Ins Est" } else { "Ins Pay" }, "Write-off", "Status", "Pmt"] {
                    ui.strong(h);
                }
                ui.strong("Remarks");
                ui.end_row();
                for (k, &i) in shown.iter().enumerate() {
                    let r = &w.rows[k];
                    if ui.radio(w.selected == Some(i), "").clicked() {
                        w.selected = Some(i);
                    }
                    let bold = w.p.bold(i);
                    for c in &r[..6] {
                        if bold {
                            ui.strong(c);
                        } else {
                            ui.label(c);
                        }
                    }
                    let cells = &mut w.p.cells[i];
                    for c in cells.iter_mut().take(4) {
                        ui.add(TextEdit::singleline(c).desired_width(62.0));
                    }
                    ui.label(&r[6]);
                    ui.label(&r[7]);
                    ui.add(TextEdit::singleline(&mut cells[4]).desired_width(200.0));
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            egui::Grid::new("era_pay_totals").num_columns(6).spacing([10.0, 4.0]).show(ui, |ui| {
                for h in ["", "Claim Fee", "Deduct", "Allowed", "Ins Pay", "Write-off"] {
                    ui.strong(h);
                }
                ui.end_row();
                ui.label("Totals");
                for t in &totals {
                    ui.label(t);
                }
                ui.end_row();
                ui.label("EOB");
                ui.label(&w.p.eob_claim_fee);
                ui.label(&w.p.eob_ded);
                ui.label(&w.p.eob_allowed);
                ui.label(&w.p.eob_ins_pay);
                ui.end_row();
            });
            if let Some(e) = &w.error {
                ui.colored_label(egui::Color32::DARK_RED, e);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
        if include != w.p.include_wo {
            s.era_pay_include_wo(&mut w.p, include);
        }
        if deduct {
            w.error = None;
            let sel = w.selected;
            match s.era_pay_deductible(&mut w.p, sel, false) {
                Ok(Some(m)) => w.ask = Some(PayAsk::DeductCredits(m)),
                Ok(None) => {}
                Err(e) => w.error = Some(e.0),
            }
        }
        if write_off {
            w.error = None;
            w.ask = Some(PayAsk::WriteOff);
        }
        if cancel || !open {
            let p = self.pay.take().unwrap();
            if let Err(e) = s.era_pay_cancel(&p.p) {
                self.pay = Some(PayWin { error: Some(e.0), ..p });
                return;
            }
            self.pay_refresh(s);
            return;
        }
        if save {
            w.ans = EraPayAnswers::default();
            self.pay_save(s);
        }
    }

    fn pay_save(&mut self, s: &mut cd_core::Session) {
        let Some(w) = self.pay.as_mut() else { return };
        w.error = None;
        match s.era_pay_save(&self.v, &mut w.p, w.ans) {
            Err(e) => w.error = Some(e.0),
            Ok(EraPaySave::AskCredits(m)) => w.ask = Some(PayAsk::Credits(m)),
            Ok(EraPaySave::AskTotals) => w.ask = Some(PayAsk::Totals),
            Ok(EraPaySave::AskAllowed(m)) => w.ask = Some(PayAsk::Allowed(m)),
            Ok(EraPaySave::Done { secondaries }) => {
                self.pay = None;
                self.secondaries = secondaries;
                self.pay_refresh(s);
            }
        }
    }

    pub(super) fn new(v: EraView, selected: Vec<usize>) -> Self {
        EraViewState { v, selected, eob: None, raw: false, claim_ask: None, pay: None, secondaries: vec![], preauth_ask: false, claim_select: None, track_select: false, tracking: None }
    }
}

impl EraViewState {
    /// Add Tracking Status once the claim is known: attached to the ERA claim (hard when needed), then the tracking
    /// window with the ERA claim's remarks as its note.
    fn track_start(&mut self, s: &mut cd_core::Session, i: usize, claim_num: i64, needed: bool, set_identifier: bool) -> Result<(), String> {
        let note = s.era_track_attach(&mut self.v, i, claim_num, needed, set_identifier).map_err(|e| e.0)?;
        let v = s.claim_track_open(vec![claim_num], &note, None).map_err(|e| e.0)?;
        self.tracking = Some((super::etrans_view::TrackWin { v, ask_none: false, notice: None }, i));
        Ok(())
    }

    /// What follows gridClaimDetails_CellDoubleClick once the claim is known.
    fn after_claim_open(&mut self, s: &mut cd_core::Session, notice: &mut Option<String>, open_claim: &mut Option<i64>, i: usize, o: EraClaimOpen) {
        match o {
            EraClaimOpen::NoClaim => {}
            EraClaimOpen::Claim(n) => *open_claim = Some(n),
            EraClaimOpen::Eob => match s.era_claim_eob(&self.v, i) {
                Ok(eob) => self.eob = Some(eob),
                Err(e) => *notice = Some(e.0),
            },
            EraClaimOpen::Pay { claim_num, supplemental, pay_plans, single_pay_plan } => {
                if supplemental {
                    self.claim_ask = Some(ClaimAsk::Supplemental { row: i, claim_num, pay_plans, single: single_pay_plan });
                } else if pay_plans.len() > 1 {
                    self.claim_ask = Some(ClaimAsk::PayPlan { row: i, claim_num, pay_plans, selected: None });
                } else if let Err(e) = self.start_pay(s, i, claim_num, single_pay_plan) {
                    *notice = Some(e);
                }
            }
        }
    }
}

impl ErasState {
    fn open_view(&mut self, s: &mut cd_core::Session, etrans_num: i64, tran_set_id: Option<&str>) {
        match s.era_view_open_eob(etrans_num, tran_set_id) {
            Ok(v) => self.view = Some(EraViewState::new(v, vec![])),
            Err(e) => {
                self.notice = Some(e.0);
                let _ = self.fill(s);
            }
        }
    }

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
            pick_eob: None,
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
        // An 835 holding several EOBs with none saved asks which to open first (FormEtrans835PickEob).
        let choices = self.session.era_eob_choices(etrans_num).map_err(|e| e.0)?;
        let v = if choices.is_some() { None } else { Some(self.session.era_view_open(etrans_num).map_err(|e| e.0)?) };
        if self.eras.is_none() {
            self.open_eras()?;
        }
        if let Some(st) = self.eras.as_mut() {
            match (v, choices) {
                (Some(v), _) => st.view = Some(EraViewState::new(v, vec![])),
                (None, Some(ids)) => st.pick_eob = Some((etrans_num, ids, None)),
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn show_eras(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // Hidden while Select Patient picks the patient for the claim picker (butPatFind).
        if self.pick_for == Some(super::shell::PickFor::EraClaimPatient) && self.find.is_some() {
            return Ok(());
        }
        let mut pick_patient: Option<(String, String)> = None;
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
        if let Some((n, ids, sel)) = st.pick_eob.clone() {
            // FormEtrans835PickEob: double-click an EOB to open it.
            let mut pick = sel;
            let (mut open_it, mut close) = (false, false);
            egui::Modal::new(egui::Id::unique("era_pick_eob")).show(ctx, |ui| {
                ui.set_min_width(300.0);
                ui.label(RichText::new("Pick EOB").strong());
                let mut g = Grid::new("", &[("Transaction Set Id", 260.0)]);
                for id in &ids {
                    g.add(cells(vec![id.clone()]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(300.0, 220.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "era_eobs", &g, pick);
                if let Some(i) = r.clicked {
                    pick = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    pick = Some(i);
                    open_it = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button("Close").clicked();
                });
            });
            st.pick_eob = Some((n, ids.clone(), pick));
            if close {
                st.pick_eob = None;
            } else if open_it {
                if let Some(id) = pick.and_then(|i| ids.get(i)) {
                    st.pick_eob = None;
                    st.open_view(s, n, Some(id.as_str()));
                }
            }
            return Ok(());
        }
        // The ERA window.
        let mut batch_result: Option<cd_core::Result<EraBatch>> = None;
        let mut batch_check: Option<cd_core::claims::CheckView> = None;
        let mut open_claim: Option<i64> = None;
        if let Some(vs) = &mut st.view {
            // Add Tracking Status's window: an error code chosen detaches the claim from the ERA for convenience.
            if let Some((w, i)) = &mut vs.tracking {
                let i = *i;
                if let Some(done) = super::etrans_view::show_track(ctx, s, w) {
                    vs.tracking = None;
                    if let Some(saved) = done {
                        if saved.first().is_some_and(|t| t.tracking_error_def_num != 0) {
                            if let Err(e) = s.era_detach_rows(&mut vs.v, &[i]) {
                                st.notice = Some(e.0);
                            }
                        }
                    }
                }
                return Ok(());
            }
            if !vs.secondaries.is_empty() {
                // ClaimL.PromptForPrimaryOrSecondaryClaim after the ERA payment was saved.
                let mut choice: Option<bool> = None;
                let mut print = false;
                let force = s.db.pref("ClaimPrimaryRecievedForceSecondaryStatus").ok().flatten().as_deref() == Some("1");
                egui::Modal::new(egui::Id::unique("era_sec_prompt")).show(ctx, |ui| {
                    ui.label(RichText::new("Outstanding secondary claims").strong());
                    ui.label("There is at least one unsent secondary claim for the received procedures.\r\nWould you like to:");
                    if ui.button("Change the claim status to 'Waiting to send'").clicked() {
                        choice = Some(true);
                    }
                    ui.add_enabled(false, Button::new("Send secondary claim(s) now")).on_disabled_hover_text("Sending claims from here is not built yet in this program.");
                    if ui.button("Print secondary claim(s) now").clicked() {
                        print = true;
                    }
                    if !force && ui.button("Do nothing").clicked() {
                        choice = Some(false);
                    }
                });
                if print {
                    // The print choice: the claims set Waiting to Send, then each printed ("Claim from <date>") and
                    // marked printed, received at no payment when needed; stops at the first that doesn't print.
                    let list = std::mem::take(&mut vs.secondaries);
                    let r = (|| -> Result<(), String> {
                        s.era_secondaries_set_waiting(&list).map_err(|e| e.0)?;
                        for n in &list {
                            let Some(c) = s.db.select_one::<cd_model::Claim>(*n).map_err(|e| e.to_string())? else { continue };
                            let p = s.claim_print_prepare(c.claim_num, None).map_err(|e| e.0)?;
                            let title = format!("Claim from {}", cd_core::format::short_date(c.date_service));
                            if !super::claim_print::print_claim(s, &p, &title, 0)? {
                                return Err("Check the printer.".into());
                            }
                            s.claim_printed_from_queue(c.claim_num, &c.claim_status, c.pat_num).map_err(|e| e.0)?;
                        }
                        Ok(())
                    })();
                    if let Err(e) = r {
                        st.notice = Some(e);
                    }
                    return Ok(());
                }
                if let Some(c) = choice {
                    let list = std::mem::take(&mut vs.secondaries);
                    if c {
                        if let Err(e) = s.era_secondaries_set_waiting(&list) {
                            st.notice = Some(e.0);
                        }
                    }
                }
                return Ok(());
            }
            if let Some(w) = &mut vs.claim_select {
                let i = w.cs.era_index;
                let (lname, fname) = (vs.v.era.claims[i].patient_name.lname.clone(), vs.v.era.claims[i].patient_name.fname.clone());
                if let Some(q) = w.ask.clone() {
                    let text = match q {
                        ClaimSelectOk::AskFee => "Claim fee on claim does not match ERA. Continue anyway?",
                        _ => "Date of service on claim does not match service date range on ERA. Continue anyway?",
                    };
                    let mut answer = None;
                    egui::Modal::new(egui::Id::unique("era_cs_q")).show(ctx, |ui| {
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
                        Some(false) => {
                            w.ask = None;
                            w.fee_ok = false;
                            w.date_ok = false;
                            return Ok(());
                        }
                        Some(true) => {
                            if q == ClaimSelectOk::AskFee {
                                w.fee_ok = true;
                            } else {
                                w.date_ok = true;
                            }
                            w.ask = None;
                        }
                    }
                }
                let mut title = "Select Claim".to_string();
                if w.cs.reversal {
                    title += " - Pick Original Claim for this Claim Reversal";
                } else if w.cs.split {
                    title += " - Pick Original Claim for this Split Claim";
                }
                let (mut ok, mut cancel, mut refresh, mut row_clicked, mut row_double) = (w.fee_ok || w.date_ok, false, false, None, None);
                let retry_ok = ok;
                ok = false;
                egui::Window::new(title).id(egui::Id::unique("era_claim_select")).default_size([760.0, 560.0]).collapsible(false).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Patient");
                        let mut p = w.cs.patient.clone();
                        ui.add_enabled(false, TextEdit::singleline(&mut p).desired_width(220.0));
                        if ui.button("...").clicked() {
                            w.pick_requested = true;
                        }
                        if w.cs.pat_num == 0 {
                            ui.colored_label(egui::Color32::RED, "Patient not found");
                        }
                    });
                    if w.cs.split {
                        ui.label("Split claims: pick the original claim; its procedures must add up to this split claim's fee.");
                    }
                    ui.horizontal(|ui| {
                        ui.label("Claim Fee");
                        ui.add(TextEdit::singleline(&mut w.cs.fee).desired_width(80.0));
                        ui.label("Date From");
                        ui.add(TextEdit::singleline(&mut w.cs.from).desired_width(85.0));
                        ui.label("Date To");
                        ui.add(TextEdit::singleline(&mut w.cs.to).desired_width(85.0));
                        refresh = ui.button("Refresh").clicked();
                    });
                    let mut cols: Vec<(&str, f32)> = vec![("Date Service", 100.0), ("Carrier", 240.0), ("Status", 120.0)];
                    if w.cs.clinics_on {
                        cols.push(("Clinic", 190.0));
                    }
                    cols.push(("ClaimFee", 70.0));
                    let mut g = Grid::new("Claims", &cols);
                    for (k, r) in w.cs.rows.iter().enumerate() {
                        let row = g.add(cells(r.clone()));
                        if w.cs.highlighted.get(k).copied().unwrap_or(false) {
                            row.bold = true;
                            row.text_color = Some(cd_core::grid::colors::RED);
                        }
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let r = widgets::grid(&mut child, "era_cs_claims", &g, w.cs.selected);
                    row_clicked = r.clicked;
                    row_double = r.double_clicked;
                    let mut d = Grid::new("Claim Details", &[("ProcCode", 100.0), ("ProcFee", 100.0), ("ProcStatus", 70.0), ("IsMatch", 50.0), ("EraCode", 100.0), ("EraFee", 100.0)]);
                    for (r, color) in &w.cs.details {
                        let row = d.add(cells(r.clone()));
                        match color {
                            1 => {
                                row.bold = true;
                                row.text_color = Some(cd_core::grid::colors::RED);
                            }
                            2 => {
                                row.bold = true;
                                row.text_color = Some(0x008000);
                            }
                            _ => {}
                        }
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 180.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    widgets::grid(&mut child, "era_cs_details", &d, None);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            cancel = ui.button("Cancel").clicked();
                            ok = ui.button("OK").clicked();
                        });
                    });
                });
                if w.pick_requested {
                    w.pick_requested = false;
                    pick_patient = Some((lname, fname));
                }
                if refresh {
                    if let Err(e) = s.era_claim_select_highlight(&vs.v, &mut w.cs) {
                        st.notice = Some(e.0);
                    }
                }
                if let Some(k) = row_clicked {
                    if let Err(e) = s.era_claim_select_row(&vs.v, &mut w.cs, k) {
                        st.notice = Some(e.0);
                    }
                }
                if let Some(k) = row_double {
                    // gridClaims_CellDoubleClick: the claim window (ClaimView); it stays open behind.
                    if let Some(c) = w.cs.claims.get(k) {
                        open_claim = Some(c.claim_num);
                    }
                }
                if cancel {
                    vs.claim_select = None;
                    vs.track_select = false;
                } else if ok || retry_ok {
                    match s.era_claim_select_ok(&vs.v, &w.cs, w.fee_ok, w.date_ok) {
                        Err(e) => st.notice = Some(e.0),
                        Ok(ClaimSelectOk::Picked(n)) if vs.track_select => {
                            // ClaimSelectionHelper for Add Tracking Status: the picked claim, its identifier set to an
                            // e-claim's tracking number, hard attached, then the tracking window.
                            vs.claim_select = None;
                            vs.track_select = false;
                            if let Err(e) = vs.track_start(s, i, n, true, true) {
                                st.notice = Some(e);
                            }
                        }
                        Ok(ClaimSelectOk::Picked(n)) => {
                            vs.claim_select = None;
                            match s.era_claim_picked(&mut vs.v, i, n) {
                                Err(e) => st.notice = Some(e.0),
                                Ok((o, notice)) => {
                                    st.notice = notice;
                                    vs.after_claim_open(s, &mut st.notice, &mut open_claim, i, o);
                                }
                            }
                        }
                        Ok(q) => w.ask = Some(q),
                    }
                }
                if let Some(p) = pick_patient.take() {
                    self.find = Some(super::shell::Find { is_new: true, l_name: p.0, f_name: p.1, ..Default::default() });
                    self.pick_for = Some(super::shell::PickFor::EraClaimPatient);
                }
                if let Some(n) = open_claim {
                    if self.session.has_permission(cd_model::EnumPermType::ClaimView).unwrap_or(false) {
                        self.open_claim_window(n, false)?;
                    }
                }
                return Ok(());
            }
            if let Some(a) = vs.claim_ask.clone() {
                match a {
                    ClaimAsk::Supplemental { row, claim_num, pay_plans, single } => {
                        let mut answer = None;
                        egui::Modal::new(egui::Id::unique("era_supp_q")).show(ctx, |ui| {
                            ui.label("You are about to post supplemental payments to this claim.\r\nContinue?");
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
                            Some(false) => vs.claim_ask = None,
                            Some(true) => {
                                vs.claim_ask = None;
                                if pay_plans.len() > 1 {
                                    vs.claim_ask = Some(ClaimAsk::PayPlan { row, claim_num, pay_plans, selected: None });
                                } else if let Err(e) = vs.start_pay(s, row, claim_num, single) {
                                    st.notice = Some(e);
                                }
                            }
                        }
                    }
                    ClaimAsk::PayPlan { row, claim_num, pay_plans, selected } => {
                        // FormPayPlanSelect: OK (or double-click) uses the selected plan; Cancel attaches none.
                        let mut answer: Option<i64> = None;
                        let mut pick = selected.unwrap_or(0);
                        egui::Modal::new(egui::Id::unique("era_payplan_pick")).show(ctx, |ui| {
                            ui.set_min_width(600.0);
                            ui.label(RichText::new("Select Payment Plan").strong().size(15.0));
                            let mut g = Grid::new("Payment Plans", &[("Date", 70.0), ("Patient", 100.0), ("Category", 80.0), ("Total Cost", 80.0), ("Balance", 80.0), ("Due Now", 80.0), ("Active", 80.0)]);
                            for r in &pay_plans {
                                g.add(cells(r.cells.clone()));
                            }
                            let current = pick;
                            let (rect, _) = ui.allocate_exact_size(vec2(600.0, 140.0), egui::Sense::hover());
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                            let r = widgets::grid_with(&mut child, "era_payplans", &g, |i| i == current);
                            if let Some(i) = r.clicked {
                                pick = i;
                            }
                            if let Some(i) = r.double_clicked {
                                answer = pay_plans.get(i).map(|x| x.pay_plan_num);
                            }
                            ui.horizontal(|ui| {
                                if ui.button("OK").clicked() {
                                    answer = pay_plans.get(pick).map(|x| x.pay_plan_num);
                                }
                                if ui.button("Cancel").clicked() {
                                    answer = Some(0);
                                }
                            });
                        });
                        if let Some(ClaimAsk::PayPlan { selected, .. }) = &mut vs.claim_ask {
                            *selected = Some(pick);
                        }
                        if let Some(plan) = answer {
                            vs.claim_ask = None;
                            if let Err(e) = vs.start_pay(s, row, claim_num, plan) {
                                st.notice = Some(e);
                            }
                        }
                    }
                }
                return Ok(());
            }
            if vs.pay.is_some() {
                vs.show_pay(ctx, s);
                return Ok(());
            }
            if vs.preauth_ask {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("era_preauth_q")).show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(cd_core::era_pay::PREAUTH_QUESTION);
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
                    vs.preauth_ask = false;
                    batch_result = Some(s.era_batch(&mut vs.v, Some(a)));
                }
            }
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
            let mut add_tracking = false;
            let (mut auto, mut batch) = (false, false);
            let (mut print_era, mut preview_era) = (false, false);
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
                    add_tracking = ui.add_enabled(vs.selected.len() == 1, Button::new("Add Tracking Status")).on_disabled_hover_text("Select one claim.").clicked();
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
                    print_era = ui.button("Print").clicked();
                    preview_era = ui.button("Preview").clicked();
                    auto = ui.button("Auto Process").on_hover_text("Process every claim of the ERA and finalize the payment").clicked();
                    batch = ui.button("Batch").on_hover_text("Finalize the payment for the claims received").clicked();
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
                match s.era_claim_open(&mut vs.v, i) {
                    Err(e) => st.notice = Some(e.0),
                    Ok((EraClaimOpen::NoClaim, _)) => match s.era_claim_select_open(&vs.v, i) {
                        // ClaimSelectionHelper: the claim picker.
                        Ok(cs) => vs.claim_select = Some(ClaimSelWin { cs, ask: None, fee_ok: false, date_ok: false, pick_requested: false }),
                        Err(e) => st.notice = Some(e.0),
                    },
                    Ok((o, notice)) => {
                        st.notice = notice;
                        vs.after_claim_open(s, &mut st.notice, &mut open_claim, i, o);
                    }
                }
            }
            let mut close_view = false;
            if print_era || preview_era {
                // PrintClickHelper: the ERA sheet filled and printed, or (Preview) opened as a PDF.
                if let Err(e) = era_print(s, &vs.v.era, print_era) {
                    st.notice = Some(e);
                }
            }
            if auto {
                match s.era_auto_process_button(&mut vs.v) {
                    Err(e) => st.notice = Some(e.0),
                    Ok((msg, status)) => {
                        st.notice = Some(msg.trim_end().to_string());
                        close_view = status == X835Status::Finalized;
                    }
                }
            }
            if batch && !vs.v.era.claims.is_empty() {
                batch_result = Some(s.era_batch(&mut vs.v, None));
            }
            match batch_result.take() {
                None => {}
                Some(Err(e)) => st.notice = Some(e.0),
                Some(Ok(EraBatch::AskPreauths)) => vs.preauth_ask = true,
                Some(Ok(EraBatch::Message(m))) => {
                    if !m.is_empty() {
                        st.notice = Some(m);
                    }
                }
                Some(Ok(EraBatch::Check(c))) => {
                    batch_check = Some(c);
                    close_view = true;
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
            if add_tracking {
                // gridClaimDetails' Add Tracking Status: the claim from the database, else picked by hand.
                if let Some(&i) = vs.selected.first() {
                    let c = &vs.v.era.claims[i];
                    let (claim_num, needed) = (c.claim_num, !c.is_attached_to_claim);
                    let found = if claim_num == 0 { None } else { s.db.select_one::<cd_model::Claim>(claim_num).ok().flatten() };
                    match found {
                        Some(c) => {
                            if let Err(e) = vs.track_start(s, i, c.claim_num, needed, false) {
                                st.notice = Some(e);
                            }
                        }
                        None => match s.era_claim_select_open(&vs.v, i) {
                            Ok(cs) => {
                                vs.claim_select = Some(ClaimSelWin { cs, ask: None, fee_ok: false, date_ok: false, pick_requested: false });
                                vs.track_select = true;
                            }
                            Err(e) => st.notice = Some(e.0),
                        },
                    }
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
            if save || !open || close_view {
                let r = if save || close_view { s.era_view_close(&mut vs.v) } else { s.era_view_closing(&mut vs.v) };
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
            if let Some(n) = open_claim {
                // The claim already processed: the claim window (when the user may view claims).
                if self.session.has_permission(cd_model::EnumPermType::ClaimView).unwrap_or(false) {
                    self.open_claim_window(n, false)?;
                }
            }
            if let Some(c) = batch_check {
                // FormClaimEdit.FormFinalizePaymentHelper: the check window, then batch insurance; the claim window
                // behind it is not shown.
                if let Some(&(n, ..)) = c.attached.first() {
                    self.open_claim_window(n, false)?;
                    let f = self.session.check_fields(&c);
                    if let Some(w) = self.claim.as_mut() {
                        w.check = Some((c, f, false));
                        w.close_after_check = true;
                    }
                }
            }
            return Ok(());
        }
        // The list.
        let mut open = true;
        let (mut refresh, mut close, mut import, mut auto_processed) = (false, false, false, false);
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
                auto_processed = ui.button("Auto Processed ERAs").clicked();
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
                let n = r.etrans.etrans_num;
                match s.era_eob_choices(n) {
                    Ok(Some(ids)) => st.pick_eob = Some((n, ids, None)),
                    Ok(None) => st.open_view(s, n, None),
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
        if auto_processed {
            // butAutoProcessedEras_Click: the report's permission, then FormRpEraAutoProcessed on its own.
            let r = self.session.era_auto_processed_button().map_err(|e| e.0).and_then(|_| self.open_report_standalone("ODEraAutoProcessed"));
            if let Err(e) = r {
                if let Some(st) = &mut self.eras {
                    st.notice = Some(e);
                }
            }
        }
        Ok(())
    }

    /// Select Patient's pick for the claim picker (butPatFind_Click): the claims refilled for that patient.
    pub(super) fn era_claim_patient_picked(&mut self, pat_num: i64) -> Outcome<()> {
        let Some(st) = &mut self.eras else { return Ok(()) };
        let Some(vs) = &mut st.view else { return Ok(()) };
        let Some(w) = &mut vs.claim_select else { return Ok(()) };
        self.session.era_claim_select_patient(&vs.v, &mut w.cs, pat_num).map_err(|e| e.0)
    }
}

/// FormEtrans835Edit's Print and Preview: the ERA sheet (SheetPrinting.Print, "... sheet from ... printed"), or
/// for Preview a PDF opened with the computer's PDF program (24.3 shows its print preview there).
pub(super) fn era_print(s: &mut cd_core::Session, era: &cd_core::x835::Era, print: bool) -> Result<(), String> {
    let ep = s.era_print(era).map_err(|e| e.0)?;
    if print {
        let doc = s.era_layout(&ep, cd_core::sheets_print::Mode::Print);
        let title = format!("{} sheet from {} printed", ep.sheet.sheet.description, cd_core::format::short_date_raw(ep.sheet.sheet.date_time_sheet.date()));
        let situation = cd_core::sheets_print::print_situation(cd_model::SheetTypeEnum::ERA, false);
        return super::printing::print_logged(s, &doc, &title, ep.sheet.sheet.is_landscape, situation);
    }
    let doc = s.era_layout(&ep, cd_core::sheets_print::Mode::Pdf);
    let bytes = cd_core::sheets_print::pdf::write(&doc, &ep.sheet.sheet.description);
    let dir = std::env::temp_dir().join("communitydental");
    let _ = std::fs::create_dir_all(&dir);
    let name = format!("era{:08x}", (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64) & 0xffff_ffff);
    let path = dir.join(format!("{name}.pdf"));
    std::fs::write(&path, bytes).map_err(|e| format!("An error has occurred while trying to create this document\r\n{e}"))?;
    super::printing::open_file(&path.to_string_lossy())
}
