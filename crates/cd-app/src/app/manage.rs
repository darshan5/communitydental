//! The Manage module (ControlManage): its buttons, with Batch Ins built — the list of insurance checks
//! (FormClaimPayList), the check window (FormClaimPayEdit) and the batch window (FormClaimPayBatch).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::claims::{BatchClaim, CheckFields, CheckMode, CheckRow, CheckView};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

/// Batch Insurance's windows, as they stack.
#[derive(Default)]
pub(super) struct BatchState {
    pub from: String,
    pub to: String,
    pub pay_group: i64,
    /// comboClinic (clinics on): All (0) and the user's clinics; None hides it. The check window shows the same
    /// clinics for the check's own clinic.
    pub clinics: Option<Vec<(i64, String)>>,
    pub clinic: i64,
    pub rows: Vec<CheckRow>,
    pub selected: Option<usize>,
    /// The check window open over the list or the batch window.
    pub check: Option<(CheckView, CheckFields)>,
    pub check_question: Option<String>,
    /// The batch window: its check, the attached and outstanding claims, the filters and selections.
    pub batch: Option<BatchWin>,
    pub error: Option<String>,
}

pub(super) struct BatchWin {
    pub check: cd_model::ClaimPayment,
    pub attached: Vec<BatchClaim>,
    pub outstanding: Vec<BatchClaim>,
    pub carrier: String,
    pub name: String,
    pub claim_id: String,
    pub sel_attached: Vec<usize>,
    pub sel_out: Vec<usize>,
    pub confirm: Option<&'static str>,
    pub secondary: Option<String>,
    /// Opened from a claim's insurance payments grid (IsFromClaim, not new): no Go to Account, no claim windows from
    /// the grids, and View ERA shows.
    pub from_claim: bool,
    /// The outstanding claim whose window opened from a double-click; once it closes, OK attaches it.
    pub pending_edit: Option<i64>,
    pub pending_claim: Option<i64>,
    pub edit_ok: bool,
    pub edit_done: bool,
    /// The EOB window and the carrier picker over this window.
    pub eob: Option<super::claims_more2::EobWin>,
    pub carrier_pick: Option<super::claims_more2::CarrierPick>,
    /// EobAttaches.Exists: the EOB Scanned box and the View EOB / Scan EOB button.
    pub eob_scanned: bool,
}

/// The rest of 24.3's Daily group (Import Ins Plans shows only with public health on, Collections only while the
/// Transworld program is offered; Daily Graph is for 24.3's own office and isn't shown).
const BUTTONS: [&str; 1] = ["Collections"];

impl Main {
    pub(super) fn show_manage(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        let (mut open_batch, mut open_deposits, mut open_supply, mut open_acct, mut open_backup, mut open_tasks) = (false, false, false, false, false, false);
        let mut open_bill = false;
        let mut open_send = false;
        let mut open_email = false;
        let mut open_eras = false;
        let mut open_ins834 = false;
        if !self.manage_ui.loaded {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            self.manage_ui.reload(&mut self.session, true);
        }
        let mut clock: Option<bool> = None;
        let mut card: Option<bool> = None;
        let mut open_manage = false;
        let mut open_sched = false;
        let mut pick: Option<usize> = None;
        let mut refilter = false;
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            // Left: the buttons, as 24.3's Manage module lays them out.
            ui.vertical(|ui| {
                ui.set_width(560.0);
                ui.label(RichText::new("Daily").strong().size(16.0));
                ui.add_space(4.0);
                egui::Grid::new("manage_buttons").num_columns(4).spacing([8.0, 8.0]).show(ui, |ui| {
                    open_batch = ui.add(Button::new("Batch Ins").min_size(vec2(130.0, 28.0))).on_hover_text("Insurance checks: attach received claims to them").clicked();
                    open_deposits = ui.add(Button::new("Deposits").min_size(vec2(130.0, 28.0))).on_hover_text("Deposit slips").clicked();
                    open_supply = ui.add(Button::new("Supply Inventory").min_size(vec2(130.0, 28.0))).clicked();
                    ui.end_row();
                    open_acct = ui.add(Button::new("Accounting").min_size(vec2(130.0, 28.0))).clicked();
                    open_backup = ui.add(Button::new("Backup").min_size(vec2(130.0, 28.0))).on_hover_text("Export the database").clicked();
                    open_tasks = ui.add(Button::new("Tasks").min_size(vec2(130.0, 28.0))).clicked();
                    open_bill = ui.add(Button::new("Billing").min_size(vec2(130.0, 28.0))).on_hover_text("Billing list and statements").clicked();
                    ui.end_row();
                    open_send = ui.add(Button::new("Send Claims").min_size(vec2(130.0, 28.0))).on_hover_text("Claims waiting to be sent, and the history of claims sent").clicked();
                    open_email = ui.add(Button::new("Emails").min_size(vec2(130.0, 28.0))).on_hover_text("The email inbox and sent messages").clicked();
                    open_eras = ui.add(Button::new("ERAs").min_size(vec2(130.0, 28.0))).on_hover_text("Electronic EOBs (835s): import, view, detach, find claim matches").clicked();
                    // Import Ins Plans shows only with public health on (EasyHidePublicHealth off).
                    if self.session.db.pref("EasyHidePublicHealth").ok().flatten().as_deref() != Some("1") && ui.add(Button::new("Import Ins Plans").min_size(vec2(130.0, 28.0))).clicked() {
                        open_ins834 = true;
                    }
                    for (i, b) in BUTTONS.iter().enumerate() {
                        ui.add_enabled(false, Button::new(*b).min_size(vec2(130.0, 28.0))).on_disabled_hover_text("Not built yet.");
                        if i % 4 == 0 {
                            ui.end_row();
                        }
                    }
                });
                ui.add_space(10.0);
                show_messaging(ui, &mut self.session, &mut self.manage_ui.msg);
            });
            ui.separator();
            // Right: the time clock.
            let m = &mut self.manage_ui;
            ui.vertical(|ui| {
                ui.set_width(520.0);
                ui.label(RichText::new("Time Clock").strong().size(16.0));
                ui.horizontal(|ui| {
                    ui.label(m.clock_label);
                    let now = chrono::Local::now().naive_local() + m.clock_offset;
                    ui.label(RichText::new(now.format("%-I:%M:%S %p").to_string()).strong().size(15.0));
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
                });
                ui.horizontal(|ui| {
                    ui.label("Filter by Name");
                    refilter = ui.add(TextEdit::singleline(&mut m.filter).desired_width(140.0)).changed();
                });
                ui.horizontal_top(|ui| {
                    let mut g = cd_core::grid::Grid::new("Employee", &[("Employee", 180.0), ("Status", 104.0)]);
                    for (_, cells) in &m.emps {
                        g.add(cd_core::grid::cells(cells.to_vec()));
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(300.0, 360.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let r = widgets::grid(&mut child, "manage_emps", &g, m.selected);
                    if let Some(i) = r.clicked {
                        pick = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        pick = Some(i);
                        card = Some(false);
                    }
                    ui.vertical(|ui| {
                        let b = m.buttons;
                        let sel = m.selected.is_some();
                        if ui.add_enabled(sel && b.clock_in, Button::new("Clock In").min_size(vec2(130.0, 26.0))).clicked() {
                            clock = Some(true);
                        }
                        if ui.add_enabled(sel && b.clock_out, Button::new("Clock Out For:").min_size(vec2(130.0, 26.0))).clicked() {
                            clock = Some(false);
                        }
                        ui.add_enabled_ui(sel && b.status_enabled, |ui| {
                            for (i, (_, name)) in m.statuses.iter().enumerate() {
                                if ui.selectable_label(m.status == Some(i), name).clicked() {
                                    m.status = Some(i);
                                }
                            }
                        });
                        ui.add_space(6.0);
                        if ui.add_enabled(sel && b.time_card, Button::new("View Time Card").min_size(vec2(130.0, 26.0))).clicked() {
                            card = Some(false);
                        }
                        if m.allow_break && ui.add_enabled(sel && b.breaks, Button::new("View Breaks").min_size(vec2(130.0, 26.0))).clicked() {
                            card = Some(true);
                        }
                        if ui.add(Button::new("View Schedule").min_size(vec2(130.0, 26.0))).clicked() {
                            open_sched = true;
                        }
                        // RefreshModuleScreen: Manage is enabled for users with TimecardsEditAll.
                        if ui.add_enabled(m.can_manage, Button::new("Manage").min_size(vec2(130.0, 26.0))).clicked() {
                            open_manage = true;
                        }
                    });
                });
                if let Some(msg) = &m.message {
                    ui.colored_label(Color32::DARK_RED, msg);
                }
            });
        });
        let s = &mut self.session;
        let m = &mut self.manage_ui;
        if refilter {
            m.reload(s, false);
        }
        if let Some(i) = pick {
            m.message = None;
            m.select(s, Some(i));
        }
        if let Some(clock_in) = clock {
            m.message = None;
            if let Some(emp) = m.selected.and_then(|i| m.emps.get(i)).map(|e| e.0.employee_num) {
                let r = if clock_in {
                    s.clock_in(emp).map(|note| m.message = note)
                } else {
                    let st = m.status.and_then(|i| m.statuses.get(i)).map(|x| x.0);
                    s.clock_out(emp, st)
                };
                if let Err(e) = r {
                    m.message = Some(e.0);
                }
                // ModuleSelected: filled again, the user's own employee selected.
                let keep = m.message.clone();
                m.reload(s, true);
                m.message = keep;
            }
        }
        if open_manage {
            self.open_time_manage()?;
        }
        if open_sched {
            // The employee selected in the time clock comes in selected.
            let picked: Vec<i64> = self.manage_ui.selected.and_then(|i| self.manage_ui.emps.get(i)).map(|e| e.0.employee_num).into_iter().collect();
            self.open_schedule(picked)?;
        }
        if let Some(breaks) = card {
            // A double-click opens it only when View Time Card is enabled (time card security).
            if let Some(emp) = self.manage_ui.selected.and_then(|i| self.manage_ui.emps.get(i)).map(|e| e.0.employee_num) {
                if self.manage_ui.buttons.time_card {
                    self.open_time_card(emp, breaks)?;
                }
            }
        }
        if open_deposits {
            self.open_deposits()?;
        }
        if open_supply {
            self.open_supplies()?;
        }
        if open_acct {
            self.open_accounting()?;
        }
        if open_backup {
            self.open_backup()?;
        }
        if open_tasks {
            self.open_tasks()?;
        }
        if open_bill {
            self.open_billing()?;
        }
        if open_send {
            self.open_claims_send()?;
        }
        if open_email {
            self.open_email()?;
        }
        if open_eras {
            self.open_eras()?;
        }
        if open_ins834 {
            self.open_ins834()?;
        }
        if open_batch {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            let today = self.session.today();
            let mut b = BatchState { from: cd_core::format::short_date(today - chrono::Duration::days(10)), to: cd_core::format::short_date(today), ..Default::default() };
            if cd_core::clinics_more::on(&mut self.session.db).map_err(|e| e.0)? {
                let user = self.session.user.clone();
                let mut list = vec![(0, "All".to_string())];
                for c in cd_core::clinics::for_user(&mut self.session.db, &user, false).map_err(|e| e.0)? {
                    list.push((c.clinic_num, c.abbr.clone()));
                }
                b.clinics = Some(list);
            }
            b.rows = self.session.check_list(&b.from, &b.to, 0).map_err(|e| e.0)?;
            self.batch_ins = Some(Box::new(b));
        }
        Ok(())
    }

    pub(super) fn show_batch_ins(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.batch_ins.is_none() {
            return Ok(());
        }
        let deposit_done = self.check_deposit_edit_done();
        let deposit_editing = self.check_deposit_editing();
        let Some(b) = &mut self.batch_ins else { return Ok(()) };
        let s = &mut self.session;
        // The check window first, over everything.
        if let Some(q) = b.check_question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("bi_check_q")).show(ctx, |ui| {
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
                None => return Ok(()),
                Some(false) => b.check_question = None,
                Some(true) => {
                    b.check_question = None;
                    if let Some((c, f)) = &mut b.check {
                        let required = q == cd_core::claims::CHECK_REQUIRED_QUESTION;
                        if required {
                            c.required_ok = true;
                        }
                        match s.check_save(c, f, !required) {
                            Ok(Some(q2)) => b.check_question = Some(q2),
                            Ok(None) => b.check_saved(s),
                            Err(e) => b.error = Some(e.0),
                        }
                    }
                }
            }
            return Ok(());
        }
        let clinics = b.clinics.clone();
        if let Some((c, f)) = &mut b.check {
            if deposit_done {
                if let Err(e) = s.check_deposit_reload(c, f) {
                    b.error = Some(e.0);
                }
            }
            if deposit_editing {
                return Ok(());
            }
            let (mut save, mut cancel, mut edit_deposit) = (false, false, false);
            egui::Modal::new(egui::Id::unique("bi_check")).show(ctx, |ui| {
                ui.set_min_width(460.0);
                ui.label(RichText::new("Edit Insurance Payment").strong().size(15.0));
                egui::Grid::new("bi_check_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    for (l, v) in [("Payment Date", &mut f.date), ("Date Issued", &mut f.date_issued), ("Amount", &mut f.amount), ("Check #", &mut f.check_num), ("Bank-Branch", &mut f.bank_branch), ("Carrier Name", &mut f.carrier)] {
                        ui.label(l);
                        ui.add(TextEdit::singleline(v).desired_width(220.0));
                        ui.end_row();
                    }
                    ui.label("Payment Type");
                    let name = c.pay_types.iter().find(|d| d.def_num == f.pay_type).map_or(String::new(), |d| d.item_name.clone());
                    ComboBox::from_id_salt("bi_check_type").width(220.0).selected_text(name).show_ui(ui, |ui| {
                        for d in &c.pay_types {
                            ui.selectable_value(&mut f.pay_type, d.def_num, &d.item_name);
                        }
                    });
                    ui.end_row();
                    ui.label("Payment Group");
                    let name = c.pay_groups.iter().find(|d| d.def_num == f.pay_group).map_or(String::new(), |d| d.item_name.clone());
                    ComboBox::from_id_salt("bi_check_group").width(220.0).selected_text(name).show_ui(ui, |ui| {
                        for d in &c.pay_groups {
                            ui.selectable_value(&mut f.pay_group, d.def_num, &d.item_name);
                        }
                    });
                    ui.end_row();
                    ui.label("Note");
                    super::spell::note(ui, &mut f.note, |t| t.desired_width(220.0).desired_rows(3));
                    ui.end_row();
                    // comboClinic (clinics on): saved to the check's ClinicNum.
                    if let Some(list) = &clinics {
                        ui.label("Clinic");
                        let name = list.iter().find(|x| x.0 == f.clinic_num && x.0 != 0).map(|x| x.1.clone()).unwrap_or_else(|| "None".into());
                        ComboBox::from_id_salt("bi_check_clinic").width(220.0).selected_text(name).show_ui(ui, |ui| {
                            ui.selectable_value(&mut f.clinic_num, 0, "None");
                            for (n, a) in list.iter().filter(|x| x.0 != 0) {
                                ui.selectable_value(&mut f.clinic_num, *n, a);
                            }
                        });
                        ui.end_row();
                    }
                });
                if super::claim::check_deposit_box(ui, c, f) {
                    edit_deposit = true;
                }
                if let Some(e) = &b.error {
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
                b.check = None;
                b.error = None;
            } else if save {
                b.error = None;
                c.new_save_click();
                match s.check_save(c, f, false) {
                    Ok(Some(q)) => b.check_question = Some(q),
                    Ok(None) => b.check_saved(s),
                    Err(e) => b.error = Some(e.0),
                }
            }
            return Ok(());
        }
        if b.batch.is_some() {
            return self.show_batch_window(ctx);
        }
        // FormClaimPayList.
        let (mut close, mut refresh, mut add) = (false, false, false);
        let mut open: Option<usize> = None;
        let groups = s.db.select::<cd_model::Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cd_model::DefCat::ClaimPaymentGroups.0,)).map_err(|e| e.to_string())?;
        egui::Modal::new(egui::Id::unique("bi_list")).show(ctx, |ui| {
            ui.set_min_width(900.0);
            ui.label(RichText::new("Insurance Payments").strong().size(15.0));
            ui.horizontal(|ui| {
                ui.label("From");
                ui.add(TextEdit::singleline(&mut b.from).desired_width(90.0));
                ui.label("To");
                ui.add(TextEdit::singleline(&mut b.to).desired_width(90.0));
                ui.label("Payment Group");
                let name = groups.iter().find(|d| d.def_num == b.pay_group).map_or("All".to_string(), |d| d.item_name.clone());
                ComboBox::from_id_salt("bi_group").width(140.0).selected_text(name).show_ui(ui, |ui| {
                    ui.selectable_value(&mut b.pay_group, 0, "All");
                    for d in &groups {
                        ui.selectable_value(&mut b.pay_group, d.def_num, &d.item_name);
                    }
                });
                if let Some(list) = &b.clinics {
                    ui.label("Clinic");
                    let name = list.iter().find(|c| c.0 == b.clinic).map(|c| c.1.clone()).unwrap_or_default();
                    ComboBox::from_id_salt("bi_clinic").width(120.0).selected_text(name).show_ui(ui, |ui| {
                        for (n, a) in list {
                            ui.selectable_value(&mut b.clinic, *n, a);
                        }
                    });
                }
                refresh = ui.button("Refresh").clicked();
            });
            let mut cols = vec![("Date", 75.0), ("Type", 90.0), ("Amount", 85.0), ("Partial", 50.0), ("Carrier", 220.0), ("PayGroup", 90.0), ("Note", 200.0), ("Scanned", 55.0)];
            if b.clinics.is_some() {
                cols.insert(6, ("Clinic", 80.0));
            }
            let mut g = cd_core::grid::Grid::new("Insurance Payments", &cols);
            for r in &b.rows {
                g.add(cd_core::grid::cells(r.cells.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(880.0, 360.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "bi_rows", &g, b.selected);
            if let Some(i) = r.clicked {
                b.selected = Some(i);
            }
            if let Some(i) = r.double_clicked {
                open = Some(i);
            }
            if let Some(e) = &b.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if refresh {
            b.error = None;
            match s.check_list_clinic(&b.from, &b.to, b.pay_group, b.clinic) {
                Ok(r) => b.rows = r,
                Err(e) => b.error = Some(e.0),
            }
        }
        if add {
            b.error = None;
            match s.check_new() {
                Ok(c) => {
                    let f = s.check_fields(&c);
                    b.check = Some((c, f));
                }
                Err(e) => b.error = Some(e.0),
            }
        }
        if let Some(i) = open {
            if let Err(e) = s.require(cd_model::EnumPermType::InsPayCreate) {
                b.error = Some(e.0);
            } else if let Some(r) = b.rows.get(i) {
                let cp = r.payment.clone();
                b.open_batch(s, cp);
            }
        }
        if close {
            self.batch_ins = None;
        }
        Ok(())
    }

    /// FormClaimPayBatch from Batch Insurance.
    fn show_batch_window(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(b) = &mut self.batch_ins else { return Ok(()) };
        let s = &mut self.session;
        let Some(w) = &mut b.batch else { return Ok(()) };
        if let Some(e) = &mut w.eob {
            if super::claims_more2::show_eob(ctx, s, e) {
                // butView_Click: the box, the button and the grids again.
                w.eob = None;
                w.reload(s, true);
            }
            return Ok(());
        }
        if let Some(p) = &mut w.carrier_pick {
            if let Some(pick) = super::claims_more2::show_carrier_pick(ctx, p) {
                w.carrier_pick = None;
                if let Some(name) = pick {
                    w.carrier = name;
                    w.reload(s, true);
                }
            }
            return Ok(());
        }
        if w.edit_done {
            // gridOut_CellDoubleClick after the claim window: OK attaches the claim's received lines.
            w.edit_done = false;
            if std::mem::take(&mut w.edit_ok) {
                if let Some(n) = w.pending_claim.take() {
                    if let Err(e) = s.batch_attach_after_edit(&w.check, n, w.attached.len()) {
                        b.error = Some(e.0);
                    }
                }
                w.reload(s, false);
            }
            w.pending_claim = None;
        }
        if !w.from_claim && self.claim.is_some() {
            // The claim window opened from this window shows over it.
            return Ok(());
        }
        if let Some(m) = w.secondary.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("bi_secondary")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(&m);
                ok = ui.button("OK").clicked();
            });
            if ok {
                w.secondary = None;
                b.batch = None;
                b.refresh_list(s);
            }
            return Ok(());
        }
        if let Some(text) = w.confirm {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("bi_confirm")).show(ctx, |ui| {
                ui.set_max_width(440.0);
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
                    b.error = None;
                    match text {
                        "Remove selected claims from this check?" => {
                            let claims: Vec<i64> = w.sel_attached.iter().filter_map(|i| w.attached.get(*i)).map(|c| c.claim_num).collect();
                            if let Err(e) = s.batch_detach(&w.check, &claims) {
                                b.error = Some(e.0);
                            }
                            w.sel_attached.clear();
                            w.reload(s, false);
                        }
                        "Delete this insurance check?" => match s.batch_delete(&w.check) {
                            Ok(()) => {
                                b.batch = None;
                                b.refresh_list(s);
                            }
                            Err(e) => b.error = Some(e.0),
                        },
                        _ => {
                            // "Amounts do not match.  Continue anyway?"
                            match s.batch_close(w.check.claim_payment_num, false, true) {
                                Ok(_) => {
                                    b.batch = None;
                                    b.refresh_list(s);
                                }
                                Err(e) => b.error = Some(e.0),
                            }
                        }
                    }
                }
            }
            return Ok(());
        }
        let (save, mut close, mut delete, mut attach, mut detach, mut up, mut down, mut edit, mut refresh) = (false, false, false, false, false, false, false, false, false);
        let mut open_claim: Option<i64> = None;
        let (mut eob, mut pick_carrier, mut goto_top, mut goto_out, mut view_era) = (false, false, false, false, false);
        let mut open_out: Option<i64> = None;
        let from_claim = w.from_claim;
        let scanned = w.eob_scanned;
        let partial = w.check.is_partial;
        egui::Modal::new(egui::Id::unique("bi_batch")).show(ctx, |ui| {
            ui.set_min_width(900.0);
            ui.label(RichText::new("Insurance Payment (EOB)").strong().size(15.0));
            let c = &w.check;
            ui.horizontal(|ui| {
                ui.label(format!("{}   Check # {}   Date {}   Amount {:.2}", c.carrier_name, c.check_num, cd_core::format::short_date(c.check_date), c.check_amt));
                edit = ui.small_button("Edit").clicked();
                ui.separator();
                ui.label(format!("EOB Scanned: {}", if scanned { "Yes" } else { "No" }));
                eob = ui.button(if scanned { "View EOB" } else { "Scan EOB" }).clicked();
                if from_claim {
                    // butViewEra: shown from a claim's window (not a new check).
                    view_era = ui.button("View ERA").clicked();
                }
            });
            let cols = [("#", 25.0), ("Service Date", 80.0), ("Clinic", 70.0), ("Claim Status", 80.0), ("Carrier", 186.0), ("Patient", 160.0), ("Fee", 70.0), ("Payment", 70.0)];
            let mut g = cd_core::grid::Grid::new("Attached to this Payment", &cols);
            for r in &w.attached {
                g.add(cd_core::grid::cells(r.cells(true)));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(880.0, 170.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let sel = w.sel_attached.clone();
            let r = widgets::grid_with(&mut child, "bi_attached", &g, |i| sel.contains(&i));
            if let Some(i) = r.clicked {
                toggle(&mut w.sel_attached, i, ui.input(|x| x.modifiers.command));
            }
            if let Some(i) = r.double_clicked {
                // From a claim, the claim window is already open beneath (24.3 opens a second one).
                if !from_claim {
                    open_claim = w.attached.get(i).map(|c| c.claim_num);
                }
            }
            let total: f64 = w.attached.iter().map(|c| c.ins_pay_amt).sum();
            ui.horizontal(|ui| {
                up = ui.button("Up").clicked();
                down = ui.button("Down").clicked();
                if partial {
                    detach = ui.button("Detach").clicked();
                }
                if !from_claim {
                    // menuItemGotoAccount (the grid's right-click menu).
                    goto_top = ui.button("Go to Account").clicked();
                }
                ui.label(format!("Total: {total:.2}"));
            });
            if partial {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Carrier");
                    let (changed, pick) = super::claims_more2::carrier_box(ui, &mut w.carrier);
                    refresh |= changed;
                    pick_carrier = pick;
                    ui.label("Patient");
                    ui.add(TextEdit::singleline(&mut w.name).desired_width(120.0));
                    ui.label("Claim ID");
                    ui.add(TextEdit::singleline(&mut w.claim_id).desired_width(100.0));
                    refresh |= ui.button("Refresh").clicked();
                });
                let mut g = cd_core::grid::Grid::new("All Outstanding Claims", &cols);
                let shown: Vec<usize> = (0..w.outstanding.len())
                    .filter(|&i| {
                        let c = &w.outstanding[i];
                        (w.claim_id.is_empty() || c.claim_identifier.contains(w.claim_id.trim())) && (w.name.is_empty() || c.pat_name.to_lowercase().contains(&w.name.to_lowercase().trim().to_string()))
                    })
                    .collect();
                for &i in &shown {
                    g.add(cd_core::grid::cells(w.outstanding[i].cells(false)));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(880.0, 200.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel: Vec<usize> = w.sel_out.iter().filter_map(|x| shown.iter().position(|s| s == x)).collect();
                let r = widgets::grid_with(&mut child, "bi_out", &g, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    toggle(&mut w.sel_out, shown[i], ui.input(|x| x.modifiers.command));
                }
                if let Some(i) = r.double_clicked {
                    if !from_claim {
                        open_out = w.outstanding.get(shown[i]).map(|c| c.claim_num);
                    }
                }
                ui.horizontal(|ui| {
                    attach = ui.button("Attach").clicked();
                    if !from_claim {
                        goto_out = ui.button("Go to Account").clicked();
                    }
                });
            }
            if let Some(e) = &b.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                delete = ui.button("Delete").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Opened from Batch Insurance, 24.3 shows Close only.
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if refresh {
            w.reload(s, true);
        }
        if eob {
            match super::claims_more2::EobWin::open(s, w.check.claim_payment_num) {
                Ok(e) => w.eob = Some(e),
                Err(e) => b.error = Some(e),
            }
            return Ok(());
        }
        if pick_carrier {
            match super::claims_more2::CarrierPick::open(s) {
                Ok(p) => w.carrier_pick = Some(p),
                Err(e) => b.error = Some(e),
            }
            return Ok(());
        }
        if view_era {
            // EtransL.ViewEra for the attached claims.
            let claims: Vec<i64> = w.attached.iter().map(|c| c.claim_num).collect();
            match s.db.rows(
                &format!(
                    "SELECT DISTINCT EtransNum FROM etrans835attach WHERE ClaimNum IN ({}) ORDER BY EtransNum",
                    if claims.is_empty() { "0".to_string() } else { claims.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",") }
                ),
                (),
            ) {
                Ok(rows) if rows.is_empty() => b.error = Some("No ERAs are attached to the claims on this payment.".into()),
                Ok(rows) => {
                    let n = rows[0][0].as_i64();
                    return self.era_view_from(n);
                }
                Err(e) => b.error = Some(e.to_string()),
            }
        }
        if goto_top || goto_out {
            // menuItemGotoAccount / menuItemGotoOut: one row selected and the Account module allowed.
            let list = if goto_top { &w.sel_attached } else { &w.sel_out };
            let rows = if goto_top { &w.attached } else { &w.outstanding };
            if list.len() == 1 && s.require(cd_model::EnumPermType::AccountModule).is_ok() {
                if let Some(c) = rows.get(list[0]) {
                    let pat = c.pat_num;
                    self.batch_ins = None;
                    self.select_patient_num(pat)?;
                    self.switch_module(super::shell::Module::Account)?;
                    return Ok(());
                }
            }
        }
        if let Some(n) = open_out {
            if s.require(cd_model::EnumPermType::ClaimView).is_ok() {
                w.pending_edit = Some(n);
                w.pending_claim = Some(n);
                return self.edit_claim(n);
            }
        }
        if attach {
            b.error = None;
            let claims: Vec<i64> = w.sel_out.iter().filter_map(|i| w.outstanding.get(*i)).map(|c| c.claim_num).collect();
            match s.batch_attach(&w.check, &claims, w.attached.len()) {
                Ok(true) => b.error = Some("There was at least one outstanding claim selected with no valid received payments.".into()),
                Ok(false) => {}
                Err(e) => b.error = Some(e.0),
            }
            w.sel_out.clear();
            w.reload(s, true);
        }
        if detach {
            if w.sel_attached.is_empty() {
                b.error = Some("Please select a claim from the attached claims grid above.".into());
            } else {
                w.confirm = Some("Remove selected claims from this check?");
            }
        }
        if up || down {
            if w.sel_attached.len() == 1 {
                let i = w.sel_attached[0];
                let list = w.attached.clone();
                if let Err(e) = s.batch_move(&w.check, &list, i, up) {
                    b.error = Some(e.0);
                }
                let j = if up { i.saturating_sub(1) } else { (i + 1).min(list.len().saturating_sub(1)) };
                w.sel_attached = vec![j];
                w.reload(s, false);
            } else {
                b.error = Some("Please select an item in the grid first.".into());
            }
        }
        if edit {
            match s.check_open(w.check.claim_payment_num, CheckMode::Edit) {
                Ok(c) => {
                    let f = s.check_fields(&c);
                    b.check = Some((c, f));
                }
                Err(e) => b.error = Some(e.0),
            }
        }
        if delete {
            w.confirm = Some("Delete this insurance check?");
        }
        if save || close {
            b.error = None;
            match s.batch_close(w.check.claim_payment_num, save, false) {
                Ok((Some(_), _)) => w.confirm = Some("Amounts do not match.  Continue anyway?"),
                Ok((None, Some(m))) => w.secondary = Some(m),
                Ok((None, None)) => {
                    b.batch = None;
                    b.refresh_list(s);
                }
                Err(e) => b.error = Some(e.0),
            }
        }
        if let Some(n) = open_claim {
            return self.edit_claim(n);
        }
        Ok(())
    }
}

fn toggle(list: &mut Vec<usize>, i: usize, add: bool) {
    if add {
        if let Some(k) = list.iter().position(|x| *x == i) {
            list.remove(k);
        } else {
            list.push(i);
        }
    } else {
        *list = vec![i];
    }
}

impl BatchState {
    /// After the check window's Save: a new check opens its batch window; an edited one shows again.
    fn check_saved(&mut self, s: &mut cd_core::Session) {
        let Some((c, _)) = self.check.take() else { return };
        self.error = None;
        let cp = c.payment.clone();
        if c.mode == CheckMode::New || self.batch.is_none() {
            self.open_batch(s, cp);
        } else if let Some(w) = &mut self.batch {
            w.check = cp;
            w.reload(s, true);
        }
        self.refresh_list(s);
    }

    /// gridPay_CellDoubleClick in the claim window: the batch window for that check, IsFromClaim but not new.
    pub(super) fn open_batch_from_claim(&mut self, s: &mut cd_core::Session, check: cd_model::ClaimPayment) {
        self.open_batch(s, check);
        if let Some(w) = &mut self.batch {
            w.from_claim = true;
        }
    }

    fn open_batch(&mut self, s: &mut cd_core::Session, check: cd_model::ClaimPayment) {
        let mut w = BatchWin { check, attached: vec![], outstanding: vec![], carrier: String::new(), name: String::new(), claim_id: String::new(), sel_attached: vec![], sel_out: vec![], confirm: None, secondary: None, from_claim: false, pending_edit: None, pending_claim: None, edit_ok: false, edit_done: false, eob: None, carrier_pick: None, eob_scanned: false };
        w.carrier = w.check.carrier_name.clone();
        w.reload(s, true);
        self.batch = Some(w);
    }

    fn refresh_list(&mut self, s: &mut cd_core::Session) {
        match s.check_list_clinic(&self.from, &self.to, self.pay_group, self.clinic) {
            Ok(r) => self.rows = r,
            Err(e) => self.error = Some(e.0),
        }
    }
}

impl BatchWin {
    fn reload(&mut self, s: &mut cd_core::Session, outstanding: bool) {
        if let Ok(Some(c)) = s.db.select_one::<cd_model::ClaimPayment>(self.check.claim_payment_num) {
            self.check = c;
        }
        self.attached = s.batch_attached(self.check.claim_payment_num).unwrap_or_default();
        self.eob_scanned = s.eob_exists(self.check.claim_payment_num).unwrap_or(false);
        if outstanding && self.check.is_partial {
            self.outstanding = s.batch_outstanding(&self.carrier).unwrap_or_default();
        }
        let attached: Vec<i64> = self.attached.iter().map(|c| c.claim_num).collect();
        self.outstanding.retain(|c| !attached.contains(&c.claim_num));
    }
}

#[cfg(test)]
impl BatchWin {
    pub(super) fn for_test(check: cd_model::ClaimPayment) -> BatchWin {
        BatchWin { check, attached: vec![], outstanding: vec![], carrier: String::new(), name: String::new(), claim_id: String::new(), sel_attached: vec![], sel_out: vec![], confirm: None, secondary: None, from_claim: false, pending_edit: None, pending_claim: None, edit_ok: false, edit_done: false, eob: None, carrier_pick: None, eob_scanned: false }
    }
    pub(super) fn reload_for_test(&mut self, s: &mut cd_core::Session) {
        self.reload(s, true);
    }
}

/// The Manage screen's time clock.
#[derive(Default)]
pub(super) struct ManageUi {
    pub loaded: bool,
    pub filter: String,
    pub emps: Vec<(cd_model::Employee, [String; 2])>,
    pub statuses: Vec<(cd_model::TimeClockStatus, String)>,
    pub selected: Option<usize>,
    pub buttons: cd_core::time_clock::ClockButtons,
    pub status: Option<usize>,
    pub allow_break: bool,
    pub clock_label: &'static str,
    pub clock_offset: chrono::Duration,
    pub message: Option<String>,
    pub msg: MessagingUi,
    pub can_manage: bool,
}

/// The messaging panel.
#[derive(Default)]
pub(super) struct MessagingUi {
    pub defs: cd_core::messaging::MessageDefs,
    pub compose: cd_core::messaging::MessageCompose,
    pub filter: cd_core::messaging::MessageFilter,
    pub rows: Vec<cd_core::messaging::MessageRow>,
    pub selected: Vec<usize>,
    pub error: Option<String>,
    pub sending_until: Option<std::time::Instant>,
    pub refreshed: Option<std::time::Instant>,
}

impl MessagingUi {
    /// FillMessages, keeping the selection by message.
    pub(super) fn refill(&mut self, s: &mut cd_core::Session) {
        let keep: Vec<i64> = self.selected.iter().filter_map(|i| self.rows.get(*i)).map(|r| r.message.sig_message_num).collect();
        match s.message_rows(&self.filter, &self.defs) {
            Ok(r) => {
                self.rows = r;
                self.error = None;
            }
            Err(e) => self.error = Some(e.0),
        }
        self.selected = self.rows.iter().enumerate().filter(|(_, r)| keep.contains(&r.message.sig_message_num)).map(|(i, _)| i).collect();
        self.refreshed = Some(std::time::Instant::now());
    }
}

fn show_messaging(ui: &mut egui::Ui, s: &mut cd_core::Session, m: &mut MessagingUi) {
    // Other computers' messages show within a few seconds (24.3 refreshes on their signals).
    if m.refreshed.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(5)) {
        m.refill(s);
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(5));
    let (mut send, mut ack, mut refill) = (false, false, false);
    let mut canned: Option<usize> = None;
    ui.label(RichText::new("Messaging").strong().size(16.0));
    ui.horizontal_top(|ui| {
        let lists: [(&str, &Vec<cd_model::SigElementDef>, u8); 3] = [("To", &m.defs.users, 0), ("From", &m.defs.users, 1), ("Extras", &m.defs.extras, 2)];
        for (title, list, k) in lists {
            ui.vertical(|ui| {
                ui.set_width(90.0);
                ui.label(title);
                egui::ScrollArea::vertical().id_salt(title).max_height(140.0).show(ui, |ui| {
                    for (i, d) in list.iter().enumerate() {
                        let slot = match k {
                            0 => &mut m.compose.to,
                            1 => &mut m.compose.from,
                            _ => &mut m.compose.extra,
                        };
                        if ui.selectable_label(*slot == Some(i), &d.sig_text).clicked() {
                            *slot = if *slot == Some(i) { None } else { Some(i) };
                        }
                    }
                });
            });
        }
        ui.vertical(|ui| {
            ui.set_width(120.0);
            ui.label("Message (& Send)");
            egui::ScrollArea::vertical().id_salt("msg_canned").max_height(140.0).show(ui, |ui| {
                for (i, d) in m.defs.messages.iter().enumerate() {
                    if ui.selectable_label(false, &d.sig_text).clicked() {
                        canned = Some(i);
                    }
                }
            });
        });
    });
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut m.compose.text).desired_width(330.0).hint_text("Type a message"));
        send = ui.button("Send Message").clicked();
        if m.sending_until.is_some_and(|t| std::time::Instant::now() < t) {
            ui.label(RichText::new("Sending").color(Color32::DARK_GREEN));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    });
    ui.horizontal(|ui| {
        refill |= ui.checkbox(&mut m.filter.include_acked, "Include Acknowledged").clicked();
        if m.filter.include_acked {
            ui.label("Days");
            refill |= ui.add(TextEdit::singleline(&mut m.filter.days).desired_width(30.0)).changed();
        }
        ui.label("To User");
        let name = m.filter.view_user.and_then(|i| m.defs.users.get(i)).map_or("all".to_string(), |d| d.sig_text.clone());
        egui::ComboBox::from_id_salt("msg_view_user").width(100.0).selected_text(name).show_ui(ui, |ui| {
            refill |= ui.selectable_value(&mut m.filter.view_user, None, "all").clicked();
            for (i, d) in m.defs.users.iter().enumerate() {
                refill |= ui.selectable_value(&mut m.filter.view_user, Some(i), &d.sig_text).clicked();
            }
        });
        ack = ui.button("Ack").clicked();
    });
    let mut g = cd_core::grid::Grid::new("Messages", &[("To", 60.0), ("From", 60.0), ("Sent", 63.0), ("Ack'd", 63.0), ("Text", 274.0)]);
    for r in &m.rows {
        g.add(cd_core::grid::cells(r.cells.to_vec()));
    }
    let (rect, _) = ui.allocate_exact_size(vec2(540.0, 200.0), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    let sel = m.selected.clone();
    let r = widgets::grid_with(&mut child, "msg_grid", &g, |i| sel.contains(&i));
    if let Some(i) = r.clicked {
        let add = ui.input(|x| x.modifiers.command || x.modifiers.shift);
        if add {
            if let Some(k) = m.selected.iter().position(|x| *x == i) {
                m.selected.remove(k);
            } else {
                m.selected.push(i);
            }
        } else {
            m.selected = vec![i];
        }
    }
    if let Some(e) = &m.error {
        ui.colored_label(Color32::DARK_RED, e);
    }
    if refill {
        if m.filter.include_acked && m.filter.days.is_empty() {
            m.filter.days = "1".into();
        }
        m.refill(s);
    }
    if send || canned.is_some() {
        match s.message_send(&m.compose, &m.defs, canned) {
            Ok(()) => {
                m.compose = Default::default();
                m.sending_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
                m.refill(s);
            }
            Err(e) => m.error = Some(e.0),
        }
    }
    if ack {
        let picked: Vec<cd_model::SigMessage> = m.selected.iter().filter_map(|i| m.rows.get(*i)).map(|r| r.message.clone()).collect();
        match s.message_ack(&picked) {
            Ok(()) => {
                m.selected.clear();
                m.refill(s);
            }
            Err(e) => m.error = Some(e.0),
        }
    }
}

impl ManageUi {
    /// FillEmps (and RefreshModuleScreen when `select_user`: the filter cleared and the user's employee selected).
    pub(super) fn reload(&mut self, s: &mut cd_core::Session, select_user: bool) {
        self.loaded = true;
        if select_user {
            self.filter.clear();
            if let Ok((l, o)) = s.clock_label() {
                self.clock_label = l;
                self.clock_offset = o;
            }
        }
        self.allow_break = s.db.pref("ClockEventAllowBreak").ok().flatten().as_deref() == Some("1");
        if select_user {
            self.can_manage = s.has_permission(cd_model::EnumPermType::TimecardsEditAll).unwrap_or(false);
            // FillMessageDefs and the messages since midnight.
            self.msg.defs = s.message_defs().unwrap_or_default();
            self.msg.filter = Default::default();
            self.msg.refill(s);
        }
        match s.clock_employees(&self.filter) {
            Ok(e) => self.emps = e,
            Err(e) => self.message = Some(e.0),
        }
        self.statuses = s.clock_statuses().unwrap_or_default();
        let user_emp = s.user.employee_num;
        let index = if select_user { self.emps.iter().position(|e| e.0.employee_num == user_emp && user_emp != 0) } else { None };
        self.select(s, index);
    }

    /// SelectEmpI (with gridEmp_CellClick's time card security).
    pub(super) fn select(&mut self, s: &mut cd_core::Session, index: Option<usize>) {
        let emp = index.and_then(|i| self.emps.get(i)).map(|e| e.0.employee_num);
        let Some(emp) = emp else {
            self.selected = None;
            self.buttons = Default::default();
            return;
        };
        if !s.clock_may_select(emp).unwrap_or(false) {
            self.selected = None;
            self.buttons = Default::default();
            return;
        }
        self.selected = index;
        match s.clock_buttons(emp) {
            Ok(b) => {
                self.buttons = b;
                self.status = b.status;
            }
            Err(e) => self.message = Some(e.0),
        }
    }
}

#[cfg(test)]
impl Main {
    /// The time clock filled again with a first-name filter (as typing in Filter by Name does).
    pub(super) fn manage_filter(&mut self, filter: &str) {
        self.manage_ui.filter = filter.into();
        self.manage_ui.reload(&mut self.session, false);
    }

    /// An employee row clicked.
    pub(super) fn manage_select(&mut self, index: usize) {
        self.manage_ui.select(&mut self.session, Some(index));
    }
}
