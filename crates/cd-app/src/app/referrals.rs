//! The patient's referrals (FrmReferralsPatient) with the attachment window, the referral picker, the referral
//! window and its commlogs. Opened from the Family module's referral rows.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::referrals::{AttachEdit, CommEdit, ReferralEdit, ReferralSelect, ReferralsWindow, COMM_MODES, COMM_SENT, REF_TO_STATUS};
use cd_core::Session;
use cd_model::{CommItemMode, CommSentOrReceived, Referral, ReferralType};
use eframe::egui::{self, vec2, Button, TextEdit};

#[cfg(test)]
#[path = "referrals_test.rs"]
mod referrals_test;

pub struct ListWin {
    pub w: ReferralsWindow,
    pub sel: Option<usize>,
}

/// What the picker was opened for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PickFor {
    Add(ReferralType),
    /// Change (referral) in the attachment window.
    Change,
    /// Lists > Referrals: the picker not in selection mode (OK only closes; a referral added stays in the list).
    List,
}

pub struct SelectWin {
    pub s: ReferralSelect,
    pub sel: Option<usize>,
    pub purpose: PickFor,
}

pub struct EditWin {
    pub e: ReferralEdit,
    /// Opened by the picker's Add (selection mode: a saved referral is the one picked).
    pub from_add: bool,
    pub comm_sel: Option<usize>,
}

/// The patient chooser after "Is the referral source an existing patient?".
pub struct PatPick {
    pub search: String,
    pub rows: Vec<(i64, String)>,
    pub sel: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Detach,
    PatientSource,
    SameName,
    DeleteReferral,
    /// The EHR warning before saving an attachment.
    EhrSave,
}

#[derive(Default)]
pub struct State {
    pub list: Option<ListWin>,
    pub attach: Option<AttachEdit>,
    pub select: Option<SelectWin>,
    pub edit: Option<EditWin>,
    pub comm: Option<CommEdit>,
    pub pat_pick: Option<PatPick>,
    pub notice: Option<String>,
    pub ask: Option<(Ask, String)>,
}

fn win(title: &str, id: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).id(egui::Id::unique(id)).collapsible(false).resizable(false)
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, sel: Option<usize>) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid(&mut child, id, g, sel)
}

fn btn(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(Button::new(text).min_size(vec2(78.0, 26.0))).clicked()
}

fn field(ui: &mut egui::Ui, label: &str, text: &mut String, width: f32, enabled: bool) {
    ui.horizontal(|ui| {
        ui.add_sized([110.0, 20.0], egui::Label::new(label));
        ui.add_enabled(enabled, TextEdit::singleline(text).desired_width(width));
    });
}

fn refill(st: &mut State, s: &mut Session) {
    if let Some(l) = st.list.as_mut() {
        let key = l.sel.and_then(|i| l.w.grid.rows.get(i)).map(|r| r.key);
        if let Err(e) = s.referrals_fill(&mut l.w) {
            st.notice = Some(e.0);
            return;
        }
        l.sel = key.and_then(|k| l.w.grid.rows.iter().position(|r| r.key == k));
    }
}

fn select_key(st: &mut State, key: i64) {
    if let Some(l) = st.list.as_mut() {
        l.sel = l.w.grid.rows.iter().position(|r| r.key == key);
    }
}

impl Main {
    /// FrmReferralsPatient for the patient (the Family module's referral rows, Ctrl+X).
    pub(super) fn referrals_open(&mut self, pat_num: i64) {
        match self.session.referrals_open(pat_num) {
            Ok(w) => {
                let sel = (!w.grid.rows.is_empty()).then_some(0);
                self.referrals.notice = w.warning.clone();
                self.referrals.list = Some(ListWin { w, sel });
            }
            Err(e) => self.referrals.notice = Some(e.0),
        }
    }

    /// Lists > Referrals (menuItemReferrals_Click): the referral list, not in selection mode.
    pub(super) fn referrals_list_open(&mut self) {
        open_select(&mut self.referrals, &mut self.session, PickFor::List);
    }

    /// A referral attachment's edit window, with the patient's referrals behind it (Referred Proc Tracking).
    pub(super) fn referral_attach_open(&mut self, pat_num: i64, ref_attach_num: i64) {
        self.referrals_open(pat_num);
        if self.referrals.list.is_some() {
            match self.session.ref_attach_open(ref_attach_num) {
                Ok(Some(a)) => self.referrals.attach = Some(a),
                Ok(None) => {}
                Err(e) => self.referrals.notice = Some(e.0),
            }
        }
    }

    pub(super) fn referrals_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.referrals.list.is_none() && self.referrals.edit.is_none() && self.referrals.select.is_none() {
            return Ok(());
        }
        let mut slip = None;
        {
            let st = &mut self.referrals;
            let s = &mut self.session;
            if let Some(m) = st.notice.clone() {
                egui::Modal::new(egui::Id::unique("ref_notice")).show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(m.replace("\r\n", "\n"));
                    if ui.button("OK").clicked() {
                        st.notice = None;
                    }
                });
                return Ok(());
            }
            if let Some((a, text)) = st.ask.clone() {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("ref_ask")).show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(text.replace("\r\n", "\n"));
                    ui.horizontal(|ui| {
                        let (y, n) = if matches!(a, Ask::PatientSource | Ask::SameName) { ("Yes", "No") } else { ("OK", "Cancel") };
                        if ui.button(y).clicked() {
                            answer = Some(true);
                        }
                        if ui.button(n).clicked() {
                            answer = Some(false);
                        }
                    });
                });
                if let Some(yes) = answer {
                    st.ask = None;
                    answer_ask(st, s, a, yes);
                }
                return Ok(());
            }
            if st.comm.is_some() {
                show_comm(ctx, st, s);
                return Ok(());
            }
            if st.pat_pick.is_some() {
                show_pat_pick(ctx, st, s);
                return Ok(());
            }
            if st.edit.is_some() {
                show_edit(ctx, st, s);
                return Ok(());
            }
            if st.select.is_some() {
                show_select(ctx, st, s);
                return Ok(());
            }
            if st.attach.is_some() {
                show_attach(ctx, st, s, &mut slip);
            } else {
                show_list(ctx, st, s, &mut slip);
            }
        }
        // Slip: the referral slip opens in the fill window.
        if let Some(f) = slip {
            self.sheets_fill.fill = Some(super::sheets_fill::FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
        }
        Ok(())
    }
}

fn answer_ask(st: &mut State, s: &mut Session, a: Ask, yes: bool) {
    match a {
        Ask::Detach if yes => {
            if let Some(e) = st.attach.take() {
                if let Err(x) = s.ref_attach_detach(&e) {
                    st.notice = Some(x.0);
                    st.attach = Some(e);
                    return;
                }
                refill(st, s);
            }
        }
        Ask::PatientSource => {
            if yes {
                st.pat_pick = Some(PatPick { search: String::new(), rows: vec![], sel: None });
            } else {
                match s.referral_new(None) {
                    Ok(e) => st.edit = Some(EditWin { e, from_add: true, comm_sel: None }),
                    Err(x) => st.notice = Some(x.0),
                }
            }
        }
        Ask::SameName => {
            if yes {
                save_referral(st, s, true);
            } else if let Some(w) = st.edit.take() {
                // "No" cancels the save and closes the window (its new commlogs stay, as in the original).
                let _ = w;
            }
        }
        Ask::DeleteReferral if yes => {
            if let Some(w) = st.edit.take() {
                match s.referral_delete(&w.e) {
                    Ok(()) => refresh_select(st, s),
                    Err(x) => {
                        st.notice = Some(x.0);
                        st.edit = Some(w);
                    }
                }
            }
        }
        Ask::EhrSave if yes => save_attach(st, s),
        _ => {}
    }
}

fn refresh_select(st: &mut State, s: &mut Session) {
    if let Some(w) = st.select.as_mut() {
        let key = w.sel.and_then(|i| w.s.grid.rows.get(i)).map(|r| r.key);
        if let Err(e) = s.referral_select_fill(&mut w.s) {
            st.notice = Some(e.0);
            return;
        }
        w.sel = key.and_then(|k| w.s.grid.rows.iter().position(|r| r.key == k));
    }
}

/// A referral was picked (OK in the picker, or Save of a referral added from it).
fn picked(st: &mut State, s: &mut Session, purpose: PickFor, r: &Referral) {
    match purpose {
        PickFor::Add(kind) => {
            let Some(l) = st.list.as_mut() else { return };
            match s.referral_attach(&mut l.w, r, kind) {
                Ok(num) => {
                    if kind == ReferralType::RefTo {
                        // Add To reselects the last row for that referral.
                        let rows = &l.w.grid.rows;
                        let att = &l.w.attaches;
                        l.sel = rows.iter().rposition(|row| att.iter().any(|a| a.ref_attach_num == row.key && a.referral_num == r.referral_num));
                    } else {
                        select_key(st, num);
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        PickFor::List => {}
        PickFor::Change => {
            if let Some(e) = st.attach.as_mut() {
                if let Err(x) = s.ref_attach_change(e, r.referral_num) {
                    st.notice = Some(x.0);
                }
            }
        }
    }
}

fn open_select(st: &mut State, s: &mut Session, purpose: PickFor) {
    let perm = match purpose {
        PickFor::Add(_) => s.require(cd_model::EnumPermType::RefAttachAdd),
        PickFor::Change => s.require(cd_model::EnumPermType::RefAttachAdd),
        PickFor::List => Ok(()),
    };
    if let Err(e) = perm {
        st.notice = Some(e.0);
        return;
    }
    match s.referral_select_open() {
        Ok(r) => st.select = Some(SelectWin { s: r, sel: None, purpose }),
        Err(e) => st.notice = Some(e.0),
    }
}

fn show_list(ctx: &egui::Context, st: &mut State, s: &mut Session, slip: &mut Option<cd_core::sheets_fill::Filled>) {
    let mut close = false;
    let mut open_row = None;
    let mut action = None;
    if let Some(l) = st.list.as_mut() {
        win("Referrals for Patient", "ref_list").max_size(vec2(1000.0, 560.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if btn(ui, "Add From") {
                    action = Some(1);
                }
                if btn(ui, "Add To") {
                    action = Some(2);
                }
                if btn(ui, "Add") {
                    action = Some(3);
                }
                ui.separator();
                if btn(ui, "Up") {
                    action = Some(4);
                }
                if btn(ui, "Down") {
                    action = Some(5);
                }
                ui.separator();
                if btn(ui, "Slip") {
                    action = Some(6);
                }
            });
            ui.label("Double click a row to edit the attachment. \"Referral\" rows are neither To nor From: they don't show on referral reports.");
            let r = grid_box(ui, "ref_list_grid", &l.w.grid, vec2(830.0, 360.0), l.sel);
            if let Some(i) = r.clicked {
                l.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                l.sel = Some(i);
                open_row = Some(l.w.grid.rows[i].key);
            }
            ui.horizontal(|ui| {
                if btn(ui, "Close") {
                    close = true;
                }
            });
        });
    }
    if close {
        st.list = None;
        return;
    }
    if let Some(num) = open_row {
        match s.ref_attach_open(num) {
            Ok(Some(e)) => st.attach = Some(e),
            Ok(None) => refill(st, s),
            Err(e) => st.notice = Some(e.0),
        }
        return;
    }
    let Some(a) = action else { return };
    match a {
        1 => open_select(st, s, PickFor::Add(ReferralType::RefFrom)),
        2 => open_select(st, s, PickFor::Add(ReferralType::RefTo)),
        3 => open_select(st, s, PickFor::Add(ReferralType::RefCustom)),
        4 | 5 => {
            let Some(l) = st.list.as_mut() else { return };
            let Some(i) = l.sel else {
                st.notice = Some("Please select exactly one referral first.".into());
                return;
            };
            match s.referral_move(&mut l.w, i, a == 4) {
                Ok(n) => l.sel = Some(n),
                Err(e) => st.notice = Some(e.0),
            }
        }
        6 => {
            let Some(l) = st.list.as_ref() else { return };
            let Some(i) = l.sel else {
                st.notice = Some("Please select a referral first".into());
                return;
            };
            let key = l.w.grid.rows[i].key;
            let Some(at) = l.w.attaches.iter().find(|x| x.ref_attach_num == key).cloned() else { return };
            let made = (|| -> cd_core::Result<Option<cd_core::sheets_fill::Filled>> {
                let Some(r) = s.db.select_one::<Referral>(at.referral_num)? else { return Ok(None) };
                Ok(Some(s.sheet_create_referral_slip(at.pat_num, &r, at.prov_num)?))
            })();
            match made {
                Ok(f) => *slip = f,
                Err(e) => st.notice = Some(e.0),
            }
        }
        _ => {}
    }
}

fn save_attach(st: &mut State, s: &mut Session) {
    let Some(mut e) = st.attach.take() else { return };
    match s.ref_attach_save(&mut e) {
        Ok(()) => {
            let key = e.cur.ref_attach_num;
            refill(st, s);
            select_key(st, key);
        }
        Err(x) => {
            st.notice = Some(x.0);
            st.attach = Some(e);
        }
    }
}

fn show_attach(ctx: &egui::Context, st: &mut State, s: &mut Session, slip: &mut Option<cd_core::sheets_fill::Filled>) {
    let mut act = None;
    let mut open_slip = None;
    if let Some(e) = st.attach.as_mut() {
        let title = if e.is_new { "Add Referral Attachment" } else { "Edit Referral Attachment" };
        win(title, "ref_attach").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::Label::new("Name"));
                ui.add_enabled(false, TextEdit::singleline(&mut e.name.clone()).desired_width(260.0));
                if btn(ui, "Edit Referral") {
                    act = Some("edit");
                }
                if btn(ui, "Change") {
                    act = Some("change");
                }
            });
            if e.is_patient {
                ui.label("(a patient)");
            }
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::Label::new("Referral Notes"));
                ui.add_enabled(false, TextEdit::multiline(&mut e.referral_note.clone()).desired_width(360.0).desired_rows(2));
            });
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::Label::new("Type"));
                for (i, t) in e.types.clone().iter().enumerate() {
                    ui.radio_value(&mut e.ref_type, i, t);
                }
            });
            field(ui, "Date", &mut e.date, 100.0, true);
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::Label::new("Order"));
                ui.add_enabled(false, TextEdit::singleline(&mut e.order.clone()).desired_width(40.0));
            });
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::Label::new("Status"));
                egui::ComboBox::from_id_salt("ref_status").selected_text(REF_TO_STATUS[e.status.min(5)]).show_ui(ui, |ui| {
                    for (i, n) in REF_TO_STATUS.iter().enumerate() {
                        ui.selectable_value(&mut e.status, i, *n);
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::Label::new("Procedure"));
                ui.add_enabled(false, TextEdit::singleline(&mut e.proc_text.clone()).desired_width(220.0));
            });
            field(ui, "Date Completed", &mut e.date_complete, 100.0, true);
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::Label::new("Note"));
                ui.add(TextEdit::multiline(&mut e.note).desired_width(360.0).desired_rows(3));
            });
            ui.checkbox(&mut e.transition, "Is Transition of Care");
            if e.ref_type == 0 {
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 20.0], egui::Label::new("Referring Provider"));
                    let text = e.prov.and_then(|p| e.provs.iter().find(|x| x.prov_num == p)).map(|p| p.abbr.clone()).or(e.prov.map(|p| format!("({p})"))).unwrap_or_default();
                    egui::ComboBox::from_id_salt("ref_prov").selected_text(text).show_ui(ui, |ui| {
                        for p in e.provs.clone() {
                            ui.selectable_value(&mut e.prov, Some(p.prov_num), format!("{} - {} {}", p.abbr, p.f_name, p.l_name));
                        }
                    });
                    if ui.button("None").clicked() {
                        e.prov = None;
                    }
                });
            }
            ui.label("Referral slips (double click to open)");
            egui::ScrollArea::vertical().id_salt("ref_slips").max_height(70.0).show(ui, |ui| {
                for (num, d) in &e.slips {
                    if ui.add(egui::Label::new(d).sense(egui::Sense::click())).double_clicked() {
                        open_slip = Some(*num);
                    }
                }
            });
            ui.horizontal(|ui| {
                if btn(ui, "Detach") {
                    act = Some("detach");
                }
                if btn(ui, "Save") {
                    act = Some("save");
                }
                if btn(ui, "Cancel") {
                    act = Some("cancel");
                }
            });
        });
    }
    if let Some(num) = open_slip {
        // listSheets_DoubleClick: the saved slip in the fill window (the list is read again after).
        match s.sheet_open(num) {
            Ok(f) => *slip = f,
            Err(x) => st.notice = Some(x.0),
        }
        if let Some(e) = st.attach.as_mut() {
            let _ = s.ref_attach_slips_refresh(e);
        }
    }
    match act {
        Some("cancel") => st.attach = None,
        Some("change") => open_select(st, s, PickFor::Change),
        Some("edit") => {
            let Some(e) = st.attach.as_ref() else { return };
            match s.referral_edit_open(e.cur.referral_num) {
                Ok(Some(r)) => st.edit = Some(EditWin { e: r, from_add: false, comm_sel: None }),
                Ok(None) => {}
                Err(x) => st.notice = Some(x.0),
            }
        }
        Some("detach") => match s.require(cd_model::EnumPermType::RefAttachDelete) {
            Ok(()) => st.ask = Some((Ask::Detach, "Detach Referral?".into())),
            Err(x) => st.notice = Some(x.0),
        },
        Some("save") => {
            let Some(e) = st.attach.as_ref() else { return };
            match s.ref_attach_ehr_warning(e) {
                Ok(Some(w)) => st.ask = Some((Ask::EhrSave, w)),
                Ok(None) => save_attach(st, s),
                Err(x) => st.notice = Some(x.0),
            }
        }
        _ => {}
    }
}

fn show_select(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let mut act = None;
    let mut refill_needed = false;
    let mut edit_row = None;
    if let Some(w) = st.select.as_mut() {
        win("Select Referral", "ref_select").max_size(vec2(1000.0, 600.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Search");
                refill_needed |= ui.add(TextEdit::singleline(&mut w.s.filter.search).desired_width(180.0)).changed();
                refill_needed |= ui.checkbox(&mut w.s.filter.hidden, "Show Hidden").changed();
                refill_needed |= ui.checkbox(&mut w.s.filter.patients, "Patients").changed();
                refill_needed |= ui.checkbox(&mut w.s.filter.doctors, "Doctors").changed();
                refill_needed |= ui.checkbox(&mut w.s.filter.other, "Other").changed();
                refill_needed |= ui.checkbox(&mut w.s.filter.preferred, "Preferred Only").changed();
            });
            let r = grid_box(ui, "ref_select_grid", &w.s.grid, vec2(900.0, 400.0), w.sel);
            if let Some(i) = r.clicked {
                w.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                w.sel = Some(i);
                edit_row = Some(w.s.grid.rows[i].key);
            }
            ui.label(&w.s.count_text);
            ui.horizontal(|ui| {
                if btn(ui, "Add") {
                    act = Some("add");
                }
                if btn(ui, "OK") {
                    act = Some("ok");
                }
                if btn(ui, "Cancel") {
                    act = Some("cancel");
                }
            });
        });
    }
    if refill_needed {
        refresh_select(st, s);
    }
    if let Some(num) = edit_row {
        match s.referral_edit_open(num) {
            Ok(Some(e)) => st.edit = Some(EditWin { e, from_add: false, comm_sel: None }),
            Ok(None) => refresh_select(st, s),
            Err(x) => st.notice = Some(x.0),
        }
        return;
    }
    match act {
        Some("cancel") => st.select = None,
        Some("add") => match s.require(cd_model::EnumPermType::ReferralAdd) {
            Ok(()) => st.ask = Some((Ask::PatientSource, "Is the referral source an existing patient?".into())),
            Err(x) => st.notice = Some(x.0),
        },
        Some("ok") if st.select.as_ref().is_some_and(|w| w.purpose == PickFor::List) => st.select = None,
        Some("ok") => {
            let Some(w) = st.select.as_ref() else { return };
            let Some(i) = w.sel else {
                st.notice = Some("Please select a referral first".into());
                return;
            };
            let key = w.s.grid.rows[i].key;
            let purpose = w.purpose;
            let Some(r) = w.s.list.iter().find(|r| r.referral_num == key).cloned() else { return };
            st.select = None;
            picked(st, s, purpose, &r);
        }
        _ => {}
    }
}

fn save_referral(st: &mut State, s: &mut Session, add_anyway: bool) {
    let Some(mut w) = st.edit.take() else { return };
    match s.referral_save(&mut w.e, add_anyway) {
        Ok(Some(q)) => {
            st.ask = Some((Ask::SameName, q.into()));
            st.edit = Some(w);
        }
        Ok(None) => {
            if w.from_add && st.select.as_ref().is_some_and(|x| x.purpose == PickFor::List) {
                // Not in selection mode (FrmReferralSelect line 193): the list refills.
                refresh_select(st, s);
            } else if w.from_add {
                // Selection mode: the saved referral is the one picked.
                if let Some(sel) = st.select.take() {
                    picked(st, s, sel.purpose, &w.e.cur);
                }
            } else {
                refresh_select(st, s);
                if let Some(a) = st.attach.as_mut() {
                    if let Err(x) = s.ref_attach_after_referral_edit(a) {
                        st.notice = Some(x.0);
                    }
                }
            }
        }
        Err(x) => {
            st.notice = Some(x.0);
            st.edit = Some(w);
        }
    }
}

fn show_edit(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let mut act = None;
    let mut open_comm = None;
    let comm_rows = st.edit.as_ref().map(|w| s.referral_comm_rows(&w.e).unwrap_or_default()).unwrap_or_default();
    if let Some(w) = st.edit.as_mut() {
        let e = &mut w.e;
        let ro = !e.is_patient;
        win(&e.title.clone(), "ref_edit").max_size(vec2(900.0, 640.0)).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 40.0)).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                if e.is_patient {
                    ui.label("This referral source is a patient. Its name and address come from the patient.");
                }
                let c = &mut e.cur;
                field(ui, "Last Name", &mut c.l_name, 220.0, ro);
                field(ui, "First Name", &mut c.f_name, 220.0, ro);
                field(ui, "Middle Name", &mut c.m_name, 220.0, ro);
                field(ui, "Title (DDS)", &mut c.title, 120.0, ro);
                field(ui, "Address", &mut c.address, 260.0, ro);
                field(ui, "Address2", &mut c.address2, 260.0, ro);
                field(ui, "City", &mut c.city, 160.0, ro);
                field(ui, "ST", &mut c.st, 40.0, ro);
                field(ui, "Zip", &mut c.zip, 80.0, ro);
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 20.0], egui::Label::new("Phone"));
                    ui.add_enabled(ro, TextEdit::singleline(&mut e.phone1).desired_width(36.0));
                    ui.add_enabled(ro, TextEdit::singleline(&mut e.phone2).desired_width(36.0));
                    ui.add_enabled(ro, TextEdit::singleline(&mut e.phone3).desired_width(48.0));
                });
                let c = &mut e.cur;
                field(ui, "Other Phone", &mut c.phone2, 160.0, true);
                field(ui, "Email", &mut c.e_mail, 260.0, ro);
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 20.0], egui::Label::new("SSN or TIN"));
                    ui.add_enabled(ro, TextEdit::singleline(&mut c.ssn).desired_width(120.0));
                    ui.add_enabled_ui(ro, |ui| {
                        ui.radio_value(&mut c.using_tin, false, "SSN");
                        ui.radio_value(&mut c.using_tin, true, "TIN");
                    });
                });
                field(ui, "National Prov ID", &mut c.national_prov_id, 120.0, true);
                field(ui, "Business Name", &mut c.business_name, 260.0, ro);
                ui.horizontal(|ui| {
                    ui.add_enabled(ro, egui::Checkbox::new(&mut c.is_doctor, "Is Doctor"));
                    ui.add_enabled(ro, egui::Checkbox::new(&mut c.not_person, "Not Person"));
                    ui.checkbox(&mut c.is_hidden, "Hidden");
                    ui.checkbox(&mut c.is_preferred, "Preferred");
                    ui.add_enabled(false, egui::Checkbox::new(&mut c.is_trusted_direct, "E-mail Trust for Direct"));
                });
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 20.0], egui::Label::new("Specialty"));
                    let text = e.specialty.and_then(|i| e.specialties.get(i)).map(|x| x.1.clone()).unwrap_or_default();
                    ui.add_enabled_ui(ro, |ui| {
                        egui::ComboBox::from_id_salt("ref_spec").selected_text(text).show_ui(ui, |ui| {
                            for (i, (_, n)) in e.specialties.iter().enumerate() {
                                ui.selectable_value(&mut e.specialty, Some(i), n);
                            }
                        });
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 20.0], egui::Label::new("Referral Slip"));
                    egui::ComboBox::from_id_salt("ref_slip").selected_text(e.slips[e.slip].1.clone()).show_ui(ui, |ui| {
                        for (i, (_, n)) in e.slips.iter().enumerate() {
                            ui.selectable_value(&mut e.slip, i, n);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 20.0], egui::Label::new("Notes"));
                    ui.add(TextEdit::multiline(&mut e.cur.note).desired_width(360.0).desired_rows(3));
                });
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 20.0], egui::Label::new("Display Note"));
                    ui.add(TextEdit::singleline(&mut e.cur.display_note).desired_width(360.0));
                });
                ui.label(format!("Patients referred to: {}   {}", e.pats_to.len(), e.pats_to.join(", ")));
                ui.label(format!("Patients referred from: {}   {}", e.pats_from.len(), e.pats_from.join(", ")));
                ui.horizontal(|ui| {
                    ui.label("Commlogs");
                    ui.checkbox(&mut e.show_hidden_comms, "Show Hidden");
                    if ui.button("Add").clicked() {
                        act = Some("addcomm");
                    }
                });
                let mut g = Grid::new("", &[("Date", 65.0), ("Hidden", 50.0), ("Description", 335.0)]);
                for r in &comm_rows {
                    g.add(cells(r.clone()));
                }
                let r = grid_box(ui, "ref_comms", &g, vec2(480.0, 120.0), w.comm_sel);
                if let Some(i) = r.clicked {
                    w.comm_sel = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    open_comm = Some(i);
                }
            });
            ui.horizontal(|ui| {
                if btn(ui, "Delete") {
                    act = Some("delete");
                }
                if btn(ui, "Save") {
                    act = Some("save");
                }
                if btn(ui, "Cancel") {
                    act = Some("cancel");
                }
            });
        });
    }
    if let Some(i) = open_comm {
        if let Some(w) = st.edit.as_ref() {
            if let Some((c, _)) = s.referral_comms(&w.e).ok().and_then(|v| v.get(i).cloned()) {
                match s.referral_comm_open(c) {
                    Ok(c) => st.comm = Some(c),
                    Err(x) => st.notice = Some(x.0),
                }
            }
        }
        return;
    }
    match act {
        Some("cancel") => {
            if let Some(w) = st.edit.take() {
                let _ = s.referral_cancel(&w.e);
            }
        }
        Some("save") => save_referral(st, s, false),
        Some("delete") => {
            let Some(w) = st.edit.as_ref() else { return };
            if w.e.is_new {
                if let Some(w) = st.edit.take() {
                    let _ = s.referral_cancel(&w.e);
                }
                return;
            }
            match s.require(cd_model::EnumPermType::ReferralEdit) {
                Ok(()) => st.ask = Some((Ask::DeleteReferral, "Delete?".into())),
                Err(x) => st.notice = Some(x.0),
            }
        }
        Some("addcomm") => {
            let Some(w) = st.edit.as_ref() else { return };
            match s.referral_comm_new(&w.e) {
                Ok(c) => st.comm = Some(c),
                Err(x) => st.notice = Some(x.0),
            }
        }
        _ => {}
    }
}

fn show_comm(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let mut act = None;
    if let Some(c) = st.comm.as_mut() {
        win("Referral Commlog", "ref_comm").show(ctx, |ui| {
            ui.label(format!("User: {}", c.user));
            if !c.created.is_empty() {
                ui.label(format!("Created: {}", c.created));
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.anchored, "Anchored to top");
                ui.checkbox(&mut c.hidden, "Hidden");
            });
            ui.horizontal(|ui| {
                ui.label("Mode");
                let mut m = c.cur.mode.0 as usize;
                for (i, n) in COMM_MODES.iter().enumerate() {
                    ui.radio_value(&mut m, i, *n);
                }
                c.cur.mode = CommItemMode(m as i64);
            });
            ui.horizontal(|ui| {
                ui.label("Sent or Received");
                let mut v = c.cur.sent_or_received.0 as usize;
                for (i, n) in COMM_SENT.iter().enumerate() {
                    ui.radio_value(&mut v, i, *n);
                }
                c.cur.sent_or_received = CommSentOrReceived(v as i64);
            });
            ui.add(TextEdit::multiline(&mut c.cur.note).desired_width(420.0).desired_rows(5));
            ui.horizontal(|ui| {
                if btn(ui, "Save") {
                    act = Some(true);
                }
                if btn(ui, "Cancel") {
                    act = Some(false);
                }
            });
        });
    }
    match act {
        Some(true) => {
            let Some(mut c) = st.comm.take() else { return };
            match s.referral_comm_save(&mut c) {
                Ok(saved) => {
                    if saved && c.is_new {
                        if let Some(w) = st.edit.as_mut() {
                            if w.e.is_new {
                                w.e.new_comms.push(c.cur.clone());
                            }
                        }
                    }
                }
                Err(x) => {
                    st.notice = Some(x.0);
                    st.comm = Some(c);
                }
            }
        }
        Some(false) => st.comm = None,
        None => {}
    }
}

fn show_pat_pick(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let mut act = None;
    let mut search = false;
    if let Some(p) = st.pat_pick.as_mut() {
        win("Select Patient", "ref_pat_pick").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Last name");
                search |= ui.add(TextEdit::singleline(&mut p.search).desired_width(180.0)).changed();
            });
            egui::ScrollArea::vertical().id_salt("ref_pp").max_height(260.0).show(ui, |ui| {
                for (i, (_, name)) in p.rows.iter().enumerate() {
                    let r = ui.selectable_label(p.sel == Some(i), name);
                    if r.clicked() {
                        p.sel = Some(i);
                    }
                    if r.double_clicked() {
                        p.sel = Some(i);
                        act = Some(true);
                    }
                }
            });
            ui.horizontal(|ui| {
                if btn(ui, "OK") {
                    act = Some(true);
                }
                if btn(ui, "Cancel") {
                    act = Some(false);
                }
            });
        });
    }
    if search {
        if let Some(p) = st.pat_pick.as_mut() {
            p.rows = s
                .db
                .select::<cd_model::Patient>("WHERE LName LIKE ? AND PatStatus <> 4 ORDER BY LName, FName LIMIT 40", (format!("{}%", p.search),))
                .unwrap_or_default()
                .into_iter()
                .map(|x| (x.pat_num, format!("{}, {}", x.l_name, x.f_name)))
                .collect();
            p.sel = None;
        }
    }
    match act {
        Some(true) => {
            let Some(p) = st.pat_pick.as_ref() else { return };
            let Some(i) = p.sel else { return };
            let num = p.rows[i].0;
            st.pat_pick = None;
            match s.referral_new(Some(num)) {
                Ok(e) => st.edit = Some(EditWin { e, from_add: true, comm_sel: None }),
                Err(x) => st.notice = Some(x.0),
            }
        }
        Some(false) => st.pat_pick = None,
        None => {}
    }
}
