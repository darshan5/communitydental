//! Tools > Audit Trail (FormAudit), Billing/Finance Charges (FormFinanceCharges), Late Charges (FormLateCharges) and
//! Repeating Charges (FormRepeatChargesUpdate); the Account module's Edit Repeat Charge window (FormRepeatChargeEdit)
//! with its code picker.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::audit_trail::{AuditFilter, AuditRow, AUDIT_COLUMNS};
use cd_core::grid::{cells, Grid};
use cd_core::repeat_charges::{RepeatAsk, RepeatEdit, RepeatFields, RunCheck};
use cd_core::tools_charges::{ChargeAsk, ChargeOutcome, FinanceForm, LateForm};
use cd_core::Session;
use cd_model::EnumRepeatChargeFrequency;
use eframe::egui::{self, vec2, Button, TextEdit};
use std::collections::VecDeque;

#[cfg(test)]
#[path = "tools_test.rs"]
mod tools_test;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Which {
    Finance,
    Late,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Op {
    Run,
    Undo,
}

/// An OK/Cancel question.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ask {
    RepeatStartAfterStop { manual: bool },
    RepeatRestart,
    Charge(Which, Op, ChargeAsk),
}

/// The message boxes still to show, in order.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Msg {
    Notice(String),
    /// Yes/No: see the patients whose charges could not be deleted (the charge type, the list).
    Skipped(String, String),
    /// A copy-paste box.
    Text(String),
}

pub(super) struct CodePick {
    pub pat_num: i64,
    pub search: String,
    pub rows: Vec<cd_core::proc_edit::CodeRow>,
    pub sel: Option<usize>,
}

pub(super) struct RepeatWin {
    pub e: RepeatEdit,
    pub f: RepeatFields,
}

pub(super) struct RepeatTool {
    pub run_aging: bool,
}

pub(super) struct FinanceWin {
    pub f: FinanceForm,
    pub answered: Vec<ChargeAsk>,
}

pub(super) struct LateWin {
    pub f: LateForm,
    pub answered: Vec<ChargeAsk>,
}

pub(super) struct AuditWin {
    pub f: AuditFilter,
    pub cur_pat: i64,
    pub patient: String,
    pub users: Vec<cd_model::Userod>,
    pub perms: Vec<(String, i64)>,
    pub rows: Vec<AuditRow>,
    pub sel: Option<usize>,
}

#[derive(Default)]
pub(super) struct State {
    pub msgs: VecDeque<Msg>,
    pub ask: Option<(Ask, String)>,
    pub code_pick: Option<CodePick>,
    pub repeat: Option<RepeatWin>,
    pub repeat_tool: Option<RepeatTool>,
    pub finance: Option<FinanceWin>,
    pub late: Option<LateWin>,
    pub audit: Option<AuditWin>,
    /// The Account module is filled again (a repeating charge was saved, deleted or posted).
    pub account_dirty: bool,
}

fn big(t: &str) -> Button<'_> {
    Button::new(t).min_size(vec2(75.0, 24.0))
}

fn field(ui: &mut egui::Ui, label: &str, text: &mut String, width: f32) {
    ui.label(label);
    ui.add(TextEdit::singleline(text).desired_width(width));
    ui.end_row();
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, sel: Option<usize>) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid(&mut child, id, g, sel)
}

fn push_outcome(st: &mut State, o: ChargeOutcome, which: Which, op: Op) -> bool {
    match o {
        ChargeOutcome::Ask(a, q) => {
            st.ask = Some((Ask::Charge(which, op, a), q));
            false
        }
        ChargeOutcome::Done { messages, skipped, close } => {
            let mut it = messages.into_iter();
            if let Some(m) = it.next() {
                st.msgs.push_back(Msg::Notice(m));
            }
            if let Some(list) = skipped {
                let kind = match (which, st.finance.as_ref().map(|w| w.f.finance)) {
                    (Which::Late, _) => "late",
                    (Which::Finance, Some(false)) => "billing",
                    _ => "finance",
                };
                st.msgs.push_back(Msg::Skipped(kind.to_string(), list));
            }
            for m in it {
                st.msgs.push_back(Msg::Notice(m));
            }
            close
        }
    }
}

impl Main {
    /// The Tools menu items built here, at their places in 24.3's menu: Audit Trail and Billing/Finance Charges (or
    /// Late Charges with ShowFeatureLateCharges) before the kiosk items, Repeating Charges after them unless hidden.
    pub(super) fn tools_menu_top(&mut self, ui: &mut egui::Ui, busy: bool) {
        if ui.add_enabled(!busy, Button::new("Audit Trail")).clicked() {
            self.tools_audit_open();
            ui.close();
        }
        let late = self.session.db.pref("ShowFeatureLateCharges").ok().flatten().is_some_and(|v| v == "1");
        if !late && ui.add_enabled(!busy, Button::new("Billing/Finance Charges")).clicked() {
            self.tools_finance_open();
            ui.close();
        }
    }

    pub(super) fn tools_menu_mid(&mut self, ui: &mut egui::Ui, busy: bool) {
        let late = self.session.db.pref("ShowFeatureLateCharges").ok().flatten().is_some_and(|v| v == "1");
        if late && ui.add_enabled(!busy, Button::new("Late Charges")).clicked() {
            self.tools_late_open();
            ui.close();
        }
    }

    pub(super) fn tools_menu_bottom(&mut self, ui: &mut egui::Ui, busy: bool) {
        let hide = self.session.db.pref("EasyHideRepeatCharges").ok().flatten().is_some_and(|v| v == "1");
        if !hide && ui.add_enabled(!busy, Button::new("Repeating Charges")).clicked() {
            self.tools_repeat_tool_open();
            ui.close();
        }
    }

    pub(super) fn tools_audit_open(&mut self) {
        let s = &mut self.session;
        if let Err(e) = s.require(cd_model::EnumPermType::AuditTrail) {
            self.tools.msgs.push_back(Msg::Notice(e.0));
            return;
        }
        let cur = self.patient.as_ref().map_or(0, |p| p.pat_num);
        let r = (|| -> cd_core::Result<AuditWin> {
            let f = s.audit_open(cur)?;
            let patient = s.audit_patient_text(cur)?;
            let users = s.audit_users()?;
            let mut w = AuditWin { f, cur_pat: cur, patient, users, perms: cd_core::audit_trail::audit_perms(), rows: vec![], sel: None };
            w.rows = s.audit_rows(&w.f)?;
            Ok(w)
        })();
        match r {
            Ok(w) => self.tools.audit = Some(w),
            Err(e) => self.tools.msgs.push_back(Msg::Notice(e.0)),
        }
    }

    /// The Select Patient window's pick for the audit trail's Find.
    pub(super) fn tools_audit_pat_picked(&mut self, pat_num: i64) -> Outcome<()> {
        let s = &mut self.session;
        if let Some(w) = self.tools.audit.as_mut() {
            w.f.pat_num = pat_num;
            w.patient = s.audit_patient_text(pat_num).map_err(|e| e.0)?;
            match s.audit_rows(&w.f) {
                Ok(r) => w.rows = r,
                Err(e) => self.tools.msgs.push_back(Msg::Notice(e.0)),
            }
        }
        Ok(())
    }

    pub(super) fn tools_finance_open(&mut self) {
        let s = &mut self.session;
        if let Err(e) = s.require(cd_model::EnumPermType::Setup) {
            self.tools.msgs.push_back(Msg::Notice(e.0));
            return;
        }
        match s.finance_open() {
            Ok(f) => self.tools.finance = Some(FinanceWin { f, answered: vec![] }),
            Err(e) => {
                if !e.0.is_empty() {
                    self.tools.msgs.push_back(Msg::Notice(e.0));
                }
                self.tools_log_setup("Run Finance Charges");
            }
        }
    }

    pub(super) fn tools_late_open(&mut self) {
        let s = &mut self.session;
        if let Err(e) = s.require(cd_model::EnumPermType::Setup) {
            self.tools.msgs.push_back(Msg::Notice(e.0));
            return;
        }
        match s.late_open() {
            Ok(f) => self.tools.late = Some(LateWin { f, answered: vec![] }),
            Err(e) => {
                for m in e.0.split("\r\n\r\n") {
                    self.tools.msgs.push_back(Msg::Notice(m.to_string()));
                }
                self.tools_log_setup("Late Charges window");
            }
        }
    }

    fn tools_log_setup(&mut self, text: &str) {
        let user = self.session.user.clone();
        if let Err(e) = cd_core::security_log::write(&mut self.session.db, &user, cd_model::EnumPermType::Setup, 0, text, 0) {
            self.tools.msgs.push_back(Msg::Notice(e.0));
        }
    }

    pub(super) fn tools_repeat_tool_open(&mut self) {
        let s = &mut self.session;
        if let Err(e) = s.require(cd_model::EnumPermType::RepeatChargeTool) {
            self.tools.msgs.push_back(Msg::Notice(e.0));
            return;
        }
        let run_aging = s.db.pref("RepeatingChargesRunAging").ok().flatten().is_some_and(|v| v == "1");
        self.tools.repeat_tool = Some(RepeatTool { run_aging });
    }

    /// The Account's Repeating Charge button: the code picker first.
    pub(super) fn tools_repeat_new(&mut self, pat_num: i64) {
        match self.session.code_picker("") {
            Ok(rows) => self.tools.code_pick = Some(CodePick { pat_num, search: String::new(), rows, sel: None }),
            Err(e) => self.tools.msgs.push_back(Msg::Notice(e.0)),
        }
    }

    /// A row of the Account's Repeat Charges grid double-clicked.
    pub(super) fn tools_repeat_open(&mut self, num: i64) {
        let s = &mut self.session;
        match s.repeat_charge_open(num).and_then(|e| s.repeat_charge_fields(&e).map(|f| (e, f))) {
            Ok((e, f)) => self.tools.repeat = Some(RepeatWin { e, f }),
            Err(e) => self.tools.msgs.push_back(Msg::Notice(e.0)),
        }
    }

    pub(super) fn tools_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let r = self.tools_show_inner(ctx);
        if self.tools.account_dirty {
            self.tools.account_dirty = false;
            if let Some(v) = self.account.as_mut() {
                if let Err(e) = v.fill(&mut self.session) {
                    self.tools.msgs.push_back(Msg::Notice(e.0));
                }
            }
        }
        r
    }

    fn tools_show_inner(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.tools;
        let s = &mut self.session;
        if let Some(m) = st.msgs.front().cloned() {
            let mut done = None;
            egui::Modal::new(egui::Id::unique("tl_msg")).show(ctx, |ui| {
                ui.set_max_width(560.0);
                match &m {
                    Msg::Notice(t) => {
                        ui.label(t);
                        if ui.button("OK").clicked() {
                            done = Some(false);
                        }
                    }
                    Msg::Skipped(kind, _) => {
                        ui.label(format!(
                            "Some {kind} charges could not be deleted because they have pay splits or a payment plans attached. Would you like to see a list of the patients for whom we could not delete {kind} charges?"
                        ));
                        ui.horizontal(|ui| {
                            if ui.button("Yes").clicked() {
                                done = Some(true);
                            }
                            if ui.button("No").clicked() {
                                done = Some(false);
                            }
                        });
                    }
                    Msg::Text(t) => {
                        let mut t = t.clone();
                        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| ui.add(TextEdit::multiline(&mut t).desired_width(500.0)));
                        if ui.button("OK").clicked() {
                            done = Some(false);
                        }
                    }
                }
            });
            if let Some(yes) = done {
                st.msgs.pop_front();
                if let (true, Msg::Skipped(_, list)) = (yes, m) {
                    st.msgs.push_front(Msg::Text(list));
                }
            }
            return Ok(());
        }
        if let Some((a, q)) = st.ask.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("tl_ask")).show(ctx, |ui| {
                ui.set_max_width(520.0);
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
            if let Some(yes) = answer {
                st.ask = None;
                if yes {
                    answer_ask(st, s, a);
                }
            }
            return Ok(());
        }
        show_code_pick(ctx, st, s);
        show_repeat(ctx, st, s);
        show_repeat_tool(ctx, st, s);
        show_finance(ctx, st, s);
        show_late(ctx, st, s);
        let find = show_audit(ctx, st, s);
        if find {
            self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
            self.pick_for = Some(super::shell::PickFor::AuditPat);
        }
        Ok(())
    }
}

fn answer_ask(st: &mut State, s: &mut Session, a: Ask) {
    match a {
        Ask::RepeatStartAfterStop { manual } => {
            if manual {
                repeat_manual(st, s, true);
            } else {
                repeat_save(st, s, true);
            }
        }
        Ask::RepeatRestart => {
            if let Err(e) = s.repeat_run_restart_logged() {
                st.msgs.push_back(Msg::Notice(e.0));
                return;
            }
            repeat_tool_ok(st, s);
        }
        Ask::Charge(which, op, q) => {
            match which {
                Which::Finance => {
                    if let Some(w) = st.finance.as_mut() {
                        w.answered.push(q);
                    }
                }
                Which::Late => {
                    if let Some(w) = st.late.as_mut() {
                        w.answered.push(q);
                    }
                }
            }
            charge_go(st, s, which, op);
        }
    }
}

fn charge_go(st: &mut State, s: &mut Session, which: Which, op: Op) {
    let r = match which {
        Which::Finance => {
            let Some(w) = st.finance.as_mut() else { return };
            let ans = w.answered.clone();
            match op {
                Op::Run => s.finance_run(&mut w.f, &ans),
                Op::Undo => s.finance_undo(&w.f, &ans),
            }
        }
        Which::Late => {
            let Some(w) = st.late.as_mut() else { return };
            let ans = w.answered.clone();
            match op {
                Op::Run => s.late_run(&mut w.f, &ans),
                Op::Undo => s.late_undo(&w.f, &ans),
            }
        }
    };
    match r {
        Ok(o) => {
            let done = matches!(o, ChargeOutcome::Done { .. });
            let close = push_outcome(st, o, which, op);
            if done {
                match which {
                    Which::Finance => {
                        if let Some(w) = st.finance.as_mut() {
                            w.answered.clear();
                        }
                    }
                    Which::Late => {
                        if let Some(w) = st.late.as_mut() {
                            w.answered.clear();
                        }
                    }
                }
            }
            if close {
                close_charge(st, s, which);
            }
        }
        Err(e) => {
            match which {
                Which::Finance => {
                    if let Some(w) = st.finance.as_mut() {
                        w.answered.clear();
                    }
                }
                Which::Late => {
                    if let Some(w) = st.late.as_mut() {
                        w.answered.clear();
                    }
                }
            }
            st.msgs.push_back(Msg::Notice(e.0));
        }
    }
}

/// Closing either charge window: its Setup entry (written by the menu item after the window closes).
fn close_charge(st: &mut State, s: &mut Session, which: Which) {
    let text = match which {
        Which::Finance => {
            st.finance = None;
            "Run Finance Charges"
        }
        Which::Late => {
            st.late = None;
            "Late Charges window"
        }
    };
    st.account_dirty = true;
    let user = s.user.clone();
    if let Err(e) = cd_core::security_log::write(&mut s.db, &user, cd_model::EnumPermType::Setup, 0, text, 0) {
        st.msgs.push_back(Msg::Notice(e.0));
    }
}

fn show_code_pick(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(p) = st.code_pick.as_mut() else { return };
    let (mut ok, mut cancel, mut refill) = (false, false, false);
    let mut open = true;
    egui::Window::new("Procedure Codes").id(egui::Id::unique("tl_codes")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Search");
            refill = ui.add(TextEdit::singleline(&mut p.search).desired_width(220.0)).changed();
        });
        let mut g = Grid::new("", &[("Category", 110.0), ("Description", 250.0), ("Abbr", 90.0), ("Code", 70.0), ("Fee", 60.0)]);
        for r in &p.rows {
            g.add(cells([r.category.clone(), r.descript.clone(), r.abbr.clone(), r.proc_code.clone(), r.fee.clone()]));
        }
        let r = grid_box(ui, "tl_codes_g", &g, vec2(700.0, 420.0), p.sel);
        if let Some(i) = r.clicked {
            p.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            p.sel = Some(i);
            ok = true;
        }
        ui.horizontal(|ui| {
            ok |= ui.add(big("OK")).clicked();
            cancel = ui.add(big("Cancel")).clicked();
        });
    });
    if refill {
        match s.code_picker(&p.search.clone()) {
            Ok(r) => p.rows = r,
            Err(e) => st.msgs.push_back(Msg::Notice(e.0)),
        }
        p.sel = None;
        return;
    }
    if cancel || !open {
        st.code_pick = None;
        return;
    }
    if !ok {
        return;
    }
    let Some(code) = p.sel.and_then(|i| p.rows.get(i)).map(|r| r.code_num) else { return };
    let pat = p.pat_num;
    st.code_pick = None;
    match s.repeat_charge_new(pat, code).and_then(|e| s.repeat_charge_fields(&e).map(|f| (e, f))) {
        Ok((e, f)) => st.repeat = Some(RepeatWin { e, f }),
        Err(e) => st.msgs.push_back(Msg::Notice(e.0)),
    }
}

fn repeat_save(st: &mut State, s: &mut Session, confirmed: bool) {
    let Some(w) = st.repeat.as_mut() else { return };
    let f = w.f.clone();
    match s.repeat_charge_save(&mut w.e, &f, confirmed) {
        Ok(Some(RepeatAsk::StartAfterStop)) => st.ask = Some((Ask::RepeatStartAfterStop { manual: false }, "The start date is after the stop date.  Continue?".into())),
        Ok(None) => {
            st.repeat = None;
            st.account_dirty = true;
        }
        Err(e) => st.msgs.push_back(Msg::Notice(e.0)),
    }
}

fn repeat_manual(st: &mut State, s: &mut Session, confirmed: bool) {
    let Some(w) = st.repeat.as_mut() else { return };
    let e = w.e.clone();
    match s.repeat_charge_manual(&e, &mut w.f, confirmed) {
        Ok(Some(RepeatAsk::StartAfterStop)) => st.ask = Some((Ask::RepeatStartAfterStop { manual: true }, "The start date is after the stop date.  Continue?".into())),
        Ok(None) => {
            st.msgs.push_back(Msg::Notice("Procedure added.".into()));
            st.account_dirty = true;
        }
        Err(e) => st.msgs.push_back(Msg::Notice(e.0)),
    }
}

fn show_repeat(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.repeat.as_mut() else { return };
    let mut act = None;
    let mut open = true;
    let title = w.e.title.clone();
    egui::Window::new(title).id(egui::Id::unique("tl_repeat")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Code");
            ui.add_enabled(false, TextEdit::singleline(&mut w.f.code.clone()).desired_width(100.0));
            ui.label("Procedure Description:");
            ui.add_enabled(false, TextEdit::singleline(&mut w.e.descript.clone()).desired_width(240.0));
        });
        ui.group(|ui| {
            ui.label("Calculate Charge Amount (optional)");
            egui::Grid::new("tl_rc_calc").num_columns(3).show(ui, |ui| {
                ui.label("Total Amount");
                ui.add(TextEdit::singleline(&mut w.f.total_amount).desired_width(100.0));
                ui.end_row();
                ui.label("Number of Charges");
                ui.add(TextEdit::singleline(&mut w.f.num_charges).desired_width(100.0));
                if ui.add(big("Calculate")).clicked() {
                    act = Some("calc");
                }
                ui.end_row();
            });
        });
        egui::Grid::new("tl_rc_g").num_columns(2).show(ui, |ui| {
            if w.e.billing_day_visible {
                field(ui, "Billing Cycle Day", &mut w.f.billing_day, 75.0);
            }
            field(ui, "Charge Amount", &mut w.f.charge_amt, 100.0);
            ui.label("Frequency");
            egui::ComboBox::from_id_salt("tl_rc_freq").selected_text(w.f.frequency.name()).show_ui(ui, |ui| {
                for fr in [EnumRepeatChargeFrequency::Monthly, EnumRepeatChargeFrequency::Quarterly, EnumRepeatChargeFrequency::Annually] {
                    ui.selectable_value(&mut w.f.frequency, fr, fr.name());
                }
            });
            ui.end_row();
            field(ui, "Date Start", &mut w.f.date_start, 100.0);
            field(ui, "Date Stop", &mut w.f.date_stop, 100.0);
            ui.label("");
            ui.checkbox(&mut w.f.creates_claim, "Creates Claim");
            ui.end_row();
            ui.label("");
            ui.horizontal(|ui| {
                ui.checkbox(&mut w.f.use_unearned, "Use Unearned");
                ui.add_enabled_ui(w.f.use_unearned, |ui| {
                    let text = if w.f.unearned_all { "All".to_string() } else { w.e.unearned_defs.iter().filter(|d| w.f.unearned_types.contains(&d.def_num)).map(|d| d.item_name.clone()).collect::<Vec<_>>().join(", ") };
                    ui.menu_button(text, |ui| {
                        if ui.checkbox(&mut w.f.unearned_all, "All").changed() && w.f.unearned_all {
                            w.f.unearned_types.clear();
                        }
                        for d in &w.e.unearned_defs {
                            let mut on = w.f.unearned_types.contains(&d.def_num);
                            if ui.checkbox(&mut on, &d.item_name).changed() {
                                if on {
                                    w.f.unearned_types.push(d.def_num);
                                    w.f.unearned_all = false;
                                } else {
                                    w.f.unearned_types.retain(|x| *x != d.def_num);
                                }
                            }
                        }
                    });
                });
            });
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut w.f.is_enabled, "Enabled");
            ui.end_row();
            ui.label("Note");
            ui.add(TextEdit::multiline(&mut w.f.note).desired_width(424.0).desired_rows(6));
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut w.f.copy_note, "Copy note to procedure billing note.");
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.add(big("Manual")).clicked() {
                act = Some("manual");
            }
            ui.label("This will add a completed procedure of the code listed above to this patient's account.");
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add(big("Delete")).clicked() {
                act = Some("delete");
            }
            ui.label("It's OK to delete an obsolete repeating charge.   It does not affect any charges already billed.");
            if ui.add(big("Save")).clicked() {
                act = Some("save");
            }
        });
    });
    if !open {
        st.repeat = None;
        return;
    }
    match act {
        Some("calc") => Session::repeat_charge_calculate(&w.e, &mut w.f),
        Some("manual") => repeat_manual(st, s, false),
        Some("save") => repeat_save(st, s, false),
        Some("delete") => {
            let e = w.e.clone();
            match s.repeat_charge_delete(&e) {
                Ok(()) => {
                    st.repeat = None;
                    st.account_dirty = true;
                }
                Err(x) => st.msgs.push_back(Msg::Notice(x.0)),
            }
        }
        _ => {}
    }
}

fn repeat_tool_ok(st: &mut State, s: &mut Session) {
    let Some(t) = st.repeat_tool.as_ref() else { return };
    match s.repeat_run_ok(t.run_aging) {
        Ok(msgs) => {
            for m in msgs {
                st.msgs.push_back(Msg::Notice(m));
            }
            st.repeat_tool = None;
            st.account_dirty = true;
        }
        Err(e) => st.msgs.push_back(Msg::Notice(e.0)),
    }
}

fn show_repeat_tool(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(t) = st.repeat_tool.as_mut() else { return };
    let mut ok = false;
    let mut open = true;
    egui::Window::new("Update Repeating Charges").id(egui::Id::unique("tl_rtool")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(cd_core::repeat_charges::run_description(t.run_aging));
        ui.checkbox(&mut t.run_aging, "Run aging on accounts after posting charges.");
        ok = ui.add(big("OK")).clicked();
    });
    if !open {
        st.repeat_tool = None;
        return;
    }
    if !ok {
        return;
    }
    match s.repeat_run_check() {
        Ok(RunCheck::Go) => repeat_tool_ok(st, s),
        Ok(RunCheck::AskRestart(q)) => st.ask = Some((Ask::RepeatRestart, q)),
        Err(e) => st.msgs.push_back(Msg::Notice(e.0)),
    }
}

fn bill_type_list(ui: &mut egui::Ui, id: &str, types: &[cd_model::Def], sel: &mut [bool]) {
    egui::ScrollArea::vertical().id_salt(id).max_height(150.0).show(ui, |ui| {
        ui.set_min_width(160.0);
        for (i, d) in types.iter().enumerate() {
            if ui.selectable_label(sel[i], &d.item_name).clicked() {
                let ctrl = ui.input(|x| x.modifiers.command);
                if ctrl {
                    sel[i] = !sel[i];
                } else {
                    for (j, x) in sel.iter_mut().enumerate() {
                        *x = j == i;
                    }
                }
            }
        }
    });
}

fn prov_combo(ui: &mut egui::Ui, id: &str, provs: &[cd_model::Provider], sel: &mut usize, enabled: bool) {
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(id).selected_text(provs.get(*sel).map_or(String::new(), |p| p.abbr.clone())).show_ui(ui, |ui| {
            for (i, p) in provs.iter().enumerate() {
                ui.selectable_value(sel, i, &p.abbr);
            }
        });
    });
}

fn show_finance(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.finance.as_mut() else { return };
    let mut act = None;
    let mut open = true;
    egui::Window::new("Billing/Finance Charges").id(egui::Id::unique("tl_fin")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        let f = &mut w.f;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if ui.radio(f.finance, "Finance Charge").clicked() && !f.finance {
                        act = Some("fin");
                    }
                    if ui.radio(!f.finance, "Billing Charge").clicked() && f.finance {
                        act = Some("bill");
                    }
                });
                egui::Grid::new("tl_fin_g").num_columns(2).show(ui, |ui| {
                    field(ui, "Date of new charges", &mut f.date, 100.0);
                    ui.label("APR");
                    ui.add_enabled(f.finance, TextEdit::singleline(&mut f.apr).desired_width(50.0));
                    ui.end_row();
                    ui.label("Charge at least $");
                    ui.add_enabled(f.finance, TextEdit::singleline(&mut f.at_least).desired_width(70.0));
                    ui.end_row();
                    ui.label("Only if over $");
                    ui.add_enabled(f.finance, TextEdit::singleline(&mut f.over).desired_width(70.0));
                    ui.end_row();
                    ui.label("Billing Charge $");
                    ui.add_enabled(!f.finance, TextEdit::singleline(&mut f.billing_charge).desired_width(70.0));
                    ui.end_row();
                    ui.label("Date last run");
                    ui.add_enabled(false, TextEdit::singleline(&mut f.date_last_run.clone()).desired_width(100.0));
                    ui.end_row();
                });
                ui.group(|ui| {
                    ui.label("Calculate on balances aged");
                    ui.radio_value(&mut f.age, 30, "Over 30 Days");
                    ui.radio_value(&mut f.age, 60, "Over 60 Days");
                    ui.radio_value(&mut f.age, 90, "Over 90 Days");
                });
                ui.checkbox(&mut f.compound, "Compound interest");
                ui.group(|ui| {
                    ui.label("Assign charges to:");
                    if ui.radio(!f.specific_prov, "Patient's Primary Provider").clicked() {
                        f.specific_prov = false;
                    }
                    ui.horizontal(|ui| {
                        if ui.radio(f.specific_prov, "Specific Provider").clicked() {
                            f.specific_prov = true;
                        }
                        prov_combo(ui, "tl_fin_prov", &f.provs, &mut f.prov_sel, f.specific_prov);
                    });
                });
            });
            ui.vertical(|ui| {
                ui.label("Only apply to these Billing Types");
                bill_type_list(ui, "tl_fin_bt", &f.bill_types, &mut f.bill_types_sel);
                ui.group(|ui| {
                    ui.label("Billing/Finance Filters");
                    ui.checkbox(&mut f.bad_address, "Exclude bad addresses (no zip code)");
                    ui.checkbox(&mut f.exclude_inactive, "Exclude inactive families");
                    ui.checkbox(&mut f.exclude_ins_pending, "Exclude if insurance pending");
                    egui::Grid::new("tl_fin_f").num_columns(2).show(ui, |ui| {
                        field(ui, "Exclude if insurance pending _ days or less", &mut f.days_ins_pending, 60.0);
                        field(ui, "Exclude if balance is less than", &mut f.exclude_less_than, 70.0);
                        field(ui, "Exclude accounts not billed since", &mut f.exclude_not_billed_since, 100.0);
                    });
                    ui.checkbox(&mut f.ignore_in_person, "Ignore walkout (In person) Statements");
                    ui.checkbox(&mut f.exclude_no_til, "Exclude accounts (guarantor) without Truth in Lending");
                });
                ui.group(|ui| {
                    ui.label("Undo billing/finance charges");
                    ui.horizontal(|ui| {
                        ui.label("Date to undo");
                        ui.add(TextEdit::singleline(&mut f.date_undo).desired_width(100.0));
                        if ui.add(big("Undo")).clicked() {
                            act = Some("undo");
                        }
                    });
                });
            });
        });
        if ui.add(big("Run")).clicked() {
            act = Some("run");
        }
    });
    if !open {
        close_charge(st, s, Which::Finance);
        return;
    }
    match act {
        Some("fin") | Some("bill") => {
            if let Err(e) = s.finance_radio(&mut w.f, act == Some("fin")) {
                st.msgs.push_back(Msg::Notice(e.0));
            }
        }
        Some("run") => charge_go(st, s, Which::Finance, Op::Run),
        Some("undo") => charge_go(st, s, Which::Finance, Op::Undo),
        _ => {}
    }
}

fn show_late(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.late.as_mut() else { return };
    let mut act = None;
    let mut open = true;
    egui::Window::new("Late Charges").id(egui::Id::unique("tl_late")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        let f = &mut w.f;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                egui::Grid::new("tl_late_d").num_columns(2).show(ui, |ui| {
                    ui.label("Date last run");
                    ui.add_enabled(false, TextEdit::singleline(&mut f.date_last_run.clone()).desired_width(100.0));
                    ui.end_row();
                    field(ui, "Date of new charges", &mut f.date_new, 100.0);
                });
                ui.label("Only apply to these Billing Types");
                bill_type_list(ui, "tl_late_bt", &f.bill_types, &mut f.bill_types_sel);
                ui.checkbox(&mut f.exclude_no_til, "Exclude accounts (guarantor) without Truth in Lending");
                ui.checkbox(&mut f.exclude_existing, "Exclude existing late charges");
                ui.group(|ui| {
                    ui.label("Assign charges to");
                    if ui.radio(!f.specific_prov, "Guarantor's Primary Provider").clicked() {
                        f.specific_prov = false;
                    }
                    ui.horizontal(|ui| {
                        if ui.radio(f.specific_prov, "Specific Provider").clicked() {
                            f.specific_prov = true;
                        }
                        prov_combo(ui, "tl_late_prov", &f.provs, &mut f.prov_sel, f.specific_prov);
                    });
                });
            });
            ui.vertical(|ui| {
                ui.group(|ui| {
                    ui.label("Late charge settings");
                    egui::Grid::new("tl_late_s").num_columns(2).show(ui, |ui| {
                        field(ui, "Exclude if balance is less than", &mut f.exclude_less_than, 70.0);
                        field(ui, "Percentage (% fee on amt due)", &mut f.percent, 70.0);
                        field(ui, "Minimum charge", &mut f.min_charge, 70.0);
                        field(ui, "Maximum charge", &mut f.max_charge, 70.0);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Apply to statements sent between");
                        ui.add(TextEdit::singleline(&mut f.range_start).desired_width(50.0));
                        ui.label("and");
                        ui.add(TextEdit::singleline(&mut f.range_end).desired_width(50.0));
                        ui.label("days ago");
                    });
                    if ui.add(Button::new("Save As Default").min_size(vec2(110.0, 24.0))).clicked() {
                        act = Some("defaults");
                    }
                });
                ui.group(|ui| {
                    ui.label("Undo late charges");
                    ui.horizontal(|ui| {
                        ui.label("Date to undo");
                        ui.add(TextEdit::singleline(&mut f.date_undo).desired_width(100.0));
                        if ui.add(big("Undo")).clicked() {
                            act = Some("undo");
                        }
                    });
                });
            });
        });
        if ui.add(big("Run")).clicked() {
            act = Some("run");
        }
    });
    if !open {
        close_charge(st, s, Which::Late);
        return;
    }
    match act {
        Some("defaults") => {
            if let Err(e) = s.late_save_defaults(&mut w.f) {
                st.msgs.push_back(Msg::Notice(e.0));
            }
        }
        Some("run") => charge_go(st, s, Which::Late, Op::Run),
        Some("undo") => charge_go(st, s, Which::Late, Op::Undo),
        _ => {}
    }
}

/// Returns true when Find was pressed (the Select Patient window opens).
fn show_audit(ctx: &egui::Context, st: &mut State, s: &mut Session) -> bool {
    let Some(w) = st.audit.as_mut() else { return false };
    let mut act = None;
    let mut open = true;
    let mut refill = false;
    let mut dbl = None;
    egui::Window::new("Audit Trail").id(egui::Id::unique("tl_audit")).collapsible(false).resizable(true).default_size([1150.0, 680.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            egui::Grid::new("tl_aud_d").num_columns(4).show(ui, |ui| {
                ui.label("From Date");
                ui.add(TextEdit::singleline(&mut w.f.date_from).desired_width(90.0));
                ui.label("Previous From Date");
                ui.add(TextEdit::singleline(&mut w.f.edited_from).desired_width(90.0));
                ui.end_row();
                ui.label("To Date");
                ui.add(TextEdit::singleline(&mut w.f.date_to).desired_width(90.0));
                ui.label("To Date");
                ui.add(TextEdit::singleline(&mut w.f.edited_to).desired_width(90.0));
                ui.end_row();
            });
            egui::Grid::new("tl_aud_f").num_columns(2).show(ui, |ui| {
                ui.label("Permission");
                let cur = w.perms.iter().find(|p| p.1 == w.f.perm).map_or("All".to_string(), |p| p.0.clone());
                egui::ComboBox::from_id_salt("tl_aud_perm").selected_text(cur).width(200.0).height(500.0).show_ui(ui, |ui| {
                    for (t, v) in &w.perms {
                        if ui.selectable_value(&mut w.f.perm, *v, t).clicked() {
                            refill = true;
                        }
                    }
                });
                ui.end_row();
                ui.label("User");
                let cur = match w.f.user_num {
                    -1 => "All".to_string(),
                    0 => "None".to_string(),
                    n => w.users.iter().find(|u| u.user_num == n).map_or(String::new(), |u| u.user_name.clone()),
                };
                egui::ComboBox::from_id_salt("tl_aud_user").selected_text(cur).width(200.0).show_ui(ui, |ui| {
                    refill |= ui.selectable_value(&mut w.f.user_num, -1, "All").clicked();
                    refill |= ui.selectable_value(&mut w.f.user_num, 0, "None").clicked();
                    for u in &w.users {
                        refill |= ui.selectable_value(&mut w.f.user_num, u.user_num, &u.user_name).clicked();
                    }
                });
                ui.end_row();
                ui.label("LogSource");
                let cur = if w.f.log_source < 0 { "All".to_string() } else { cd_core::audit_trail::LOG_SOURCES.iter().find(|x| x.0 == w.f.log_source).map_or(String::new(), |x| x.1.to_string()) };
                egui::ComboBox::from_id_salt("tl_aud_src").selected_text(cur).width(200.0).show_ui(ui, |ui| {
                    refill |= ui.selectable_value(&mut w.f.log_source, -1, "All").clicked();
                    for (v, t) in cd_core::audit_trail::LOG_SOURCES {
                        refill |= ui.selectable_value(&mut w.f.log_source, *v, *t).clicked();
                    }
                });
                ui.end_row();
            });
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Patient");
                    ui.add_enabled(false, TextEdit::singleline(&mut w.patient.clone()).desired_width(180.0));
                });
                ui.horizontal(|ui| {
                    if ui.button("Current").clicked() {
                        act = Some("current");
                    }
                    if ui.button("Find").clicked() {
                        act = Some("find");
                    }
                    if ui.button("All").clicked() {
                        act = Some("all");
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Limit Rows:");
                    ui.add(TextEdit::singleline(&mut w.f.rows).desired_width(60.0));
                });
            });
            ui.vertical(|ui| {
                if ui.add(big("Refresh")).clicked() {
                    act = Some("refresh");
                }
                if ui.add(big("Print")).clicked() {
                    act = Some("print");
                }
            });
        });
        let mut g = Grid::new("", &AUDIT_COLUMNS.iter().map(|(h, w)| (*h, *w as f32)).collect::<Vec<_>>());
        for r in &w.rows {
            let row = g.add(cells(r.cells.iter().cloned()));
            if r.red {
                row.text_color = Some(cd_core::grid::colors::RED);
            }
        }
        let size = ui.available_size();
        let r = grid_box(ui, "tl_aud_grid", &g, vec2(size.x.max(900.0), size.y.max(300.0)), w.sel);
        if let Some(i) = r.clicked {
            w.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            dbl = Some(i);
        }
    });
    if !open {
        st.audit = None;
        if let Err(e) = s.audit_closed() {
            st.msgs.push_back(Msg::Notice(e.0));
        }
        return false;
    }
    if let Some(t) = dbl.and_then(|i| w.rows.get(i)).and_then(|r| r.full_text.clone()) {
        st.msgs.push_back(Msg::Text(t));
    }
    match act {
        Some("current") => {
            w.f.pat_num = w.cur_pat;
            w.patient = s.audit_patient_text(w.cur_pat).unwrap_or_default();
            refill = true;
        }
        Some("all") => {
            w.f.pat_num = 0;
            w.patient.clear();
            refill = true;
        }
        Some("find") => return true,
        Some("refresh") => {
            if let Err(e) = Session::audit_refresh_check(&w.f) {
                st.msgs.push_back(Msg::Notice(e.0));
                return false;
            }
            refill = true;
        }
        Some("print") => {
            let doc = cd_core::audit_trail::audit_doc(&w.f.date_from, &w.f.date_to, &w.rows);
            if let Err(e) = super::printing::print_logged(s, &doc, "Audit trail printed", true, 0) {
                st.msgs.push_back(Msg::Notice(e));
            }
        }
        _ => {}
    }
    if refill {
        match s.audit_rows(&w.f) {
            Ok(r) => {
                w.rows = r;
                w.sel = None;
            }
            Err(e) => st.msgs.push_back(Msg::Notice(e.0)),
        }
    }
    false
}
