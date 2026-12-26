//! The Edit Procedure window (double-click a procedure in the Chart's progress notes or a treatment plan).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::proc_edit::{ProcEdit, ProcFields, ProcQuestion, ProcSave};
use cd_core::Session;
use cd_model::{ProcStat, TreatmentArea};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

pub(super) struct ProcEditWindow {
    pub view: ProcEdit,
    pub fields: ProcFields,
    pub question: Option<ProcQuestion>,
    pub answered: Vec<ProcQuestion>,
    pub from_set_complete: bool,
    pub confirm_delete: bool,
    pub message: Option<String>,
    pub error: Option<String>,
    /// A new procedure from the Chart's Enter Treatment panel (AddProcedure), with the panel's choices.
    pub new_from: Option<cd_core::chart_entry::EnterTx>,
    /// The adjustment window opened from here has closed: fill the adjustments again.
    pub reload_adjustments: bool,
    /// The code picker (Change): the search, its rows, the row picked.
    pub picker: Option<(String, Vec<cd_core::proc_edit::CodeRow>, Option<usize>)>,
    /// Change's Overpaid Procedure Warning: the code picked and the question (Yes changes the code after all).
    pub overpaid: Option<(i64, String)>,
    /// Append (a locked procedure): the text being appended.
    pub append: Option<String>,
    /// ProcLockingIsAllowed, for the Lock button.
    pub locking_allowed: bool,
    /// Add Estimate: the family's plans to pick from, then the estimate window (FormClaimProc).
    pub est_pick: Option<(Vec<cd_core::add_estimate::PlanChoice>, Option<usize>)>,
    pub est: Option<cd_core::add_estimate::EstEdit>,
    /// The note's signature box, and the append window's own box.
    pub sig: super::sig_box::SigBox,
    pub append_sig: super::sig_box::SigBox,
    /// ProcEditRequireAutoCodes: opened for a procedure charted with a No (Cancel deletes it).
    pub auto_no: Option<AutoNoNext>,
    /// The Medical tab's pickers (ICD codes, ordering provider, ordering referral), over the window.
    pub med_pick: Option<MedPick>,
    /// textOrderingProviderOverride (None: to be read again).
    pub order_text: Option<String>,
}

/// The Medical tab's pick windows.
pub(super) enum MedPick {
    /// FormIcd9s / FormIcd10s in selection mode, for diagnosis box `slot`.
    Icd { slot: usize, ten: bool, search: String, rows: Vec<(String, String)>, sel: Option<usize> },
    /// FrmProviderPick with the window's providers.
    Prov { rows: Vec<(i64, String)>, sel: Option<usize> },
    /// FrmReferralSelect in doctor selection mode (doctors shown; patients and others not).
    Referral { s: cd_core::referrals::ReferralSelect, sel: Option<usize>, msg: Option<String> },
}

/// What follows the Edit Procedure window of a No (ControlChart.ShowFormAutoCodeLessIntrusive).
pub(super) enum AutoNoNext {
    /// AddQuick: OK goes on with the set-complete helper; a typed code or button then charts the next one.
    Quick(cd_core::chart_entry::EnterTx),
    /// AddProcedure: OK opens the new procedure's own Edit Procedure window.
    Pending(cd_core::chart_entry::EnterTx),
}

pub(super) enum ProcEditDone {
    Open,
    /// Add Adjustment: the adjustment window opens over this one.
    AddAdjustment(cd_model::Adjustment),
    Closed { changed: bool },
}

impl ProcEditWindow {
    pub fn open(s: &mut Session, proc_num: i64) -> cd_core::Result<ProcEditWindow> {
        s.db.ensure_connected()?;
        let view = s.proc_edit_open(proc_num, false)?;
        let fields = s.proc_edit_fields(&view);
        let locking_allowed = s.db.pref("ProcLockingIsAllowed")?.as_deref() == Some("1");
        let sig = super::sig_box::SigBox::shown(&view.sig_shown);
        Ok(ProcEditWindow { view, fields, question: None, answered: vec![], from_set_complete: false, confirm_delete: false, message: None, error: None, new_from: None, reload_adjustments: false, picker: None, overpaid: None, append: None, locking_allowed, est_pick: None, est: None, sig, append_sig: Default::default(), auto_no: None, med_pick: None, order_text: None })
    }

    /// A procedure just charted from the Enter Treatment panel, opened as a new one.
    pub fn open_new(s: &mut Session, proc_num: i64, tx: cd_core::chart_entry::EnterTx) -> cd_core::Result<ProcEditWindow> {
        let view = s.proc_edit_open_as(proc_num, true, Some(tx.status))?;
        let fields = s.proc_edit_fields(&view);
        let locking_allowed = s.db.pref("ProcLockingIsAllowed")?.as_deref() == Some("1");
        let sig = super::sig_box::SigBox::shown(&view.sig_shown);
        Ok(ProcEditWindow { view, fields, question: None, answered: vec![], from_set_complete: false, confirm_delete: false, message: None, error: None, new_from: Some(tx), reload_adjustments: false, picker: None, overpaid: None, append: None, locking_allowed, est_pick: None, est: None, sig, append_sig: Default::default(), auto_no: None, med_pick: None, order_text: None })
    }

    /// A procedure Edit Appointment's Add just inserted (still deleted in the database), opened as new with the status
    /// Save gives it.
    pub fn open_new_with_status(s: &mut Session, proc_num: i64, status: cd_model::ProcStat) -> cd_core::Result<ProcEditWindow> {
        let view = s.proc_edit_open_as(proc_num, true, Some(status))?;
        let fields = s.proc_edit_fields(&view);
        let locking_allowed = s.db.pref("ProcLockingIsAllowed")?.as_deref() == Some("1");
        let sig = super::sig_box::SigBox::shown(&view.sig_shown);
        Ok(ProcEditWindow { view, fields, question: None, answered: vec![], from_set_complete: false, confirm_delete: false, message: None, error: None, new_from: None, reload_adjustments: false, picker: None, overpaid: None, append: None, locking_allowed, est_pick: None, est: None, sig, append_sig: Default::default(), auto_no: None, med_pick: None, order_text: None })
    }

    /// Edit Procedure for a procedure charted with a No to its auto code question, with the panel's status.
    pub fn open_auto_no(s: &mut Session, proc_num: i64, next: AutoNoNext) -> cd_core::Result<ProcEditWindow> {
        let status = match &next {
            AutoNoNext::Quick(tx) | AutoNoNext::Pending(tx) => tx.status,
        };
        s.db.ensure_connected()?;
        let view = s.proc_edit_open_as(proc_num, false, Some(status))?;
        let fields = s.proc_edit_fields(&view);
        let locking_allowed = s.db.pref("ProcLockingIsAllowed")?.as_deref() == Some("1");
        let sig = super::sig_box::SigBox::shown(&view.sig_shown);
        Ok(ProcEditWindow { view, fields, question: None, answered: vec![], from_set_complete: false, confirm_delete: false, message: None, error: None, new_from: None, reload_adjustments: false, picker: None, overpaid: None, append: None, locking_allowed, est_pick: None, est: None, sig, append_sig: Default::default(), auto_no: Some(next), med_pick: None, order_text: None })
    }

    /// FormInsPlanSelectFam and FormClaimProc for Add Estimate, over the window; true while one shows.
    fn show_estimate(&mut self, ctx: &egui::Context, s: &mut Session) -> Result<bool, String> {
        if let Some((choices, sel)) = &mut self.est_pick {
            let (mut ok, mut cancel) = (false, false);
            egui::Window::new("Select Insurance Plan").id(egui::Id::unique("pe_est_pick")).collapsible(false).resizable(false).show(ctx, |ui| {
                egui::Grid::new("pe_est_plans").striped(true).show(ui, |ui| {
                    ui.strong("Subscriber");
                    ui.strong("Carrier");
                    ui.end_row();
                    for (i, c) in choices.iter().enumerate() {
                        let r = ui.selectable_label(*sel == Some(i), &c.subscriber);
                        if r.clicked() {
                            *sel = Some(i);
                        }
                        if r.double_clicked() {
                            *sel = Some(i);
                            ok = true;
                        }
                        ui.label(&c.carrier);
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ok = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            if cancel {
                self.est_pick = None;
            } else if ok {
                match *sel {
                    None => self.message = Some("Please select a plan first.".into()),
                    Some(i) => {
                        let c = choices[i].clone();
                        self.est_pick = None;
                        match s.add_estimate_start(self.view.proc.proc_num, &c) {
                            Ok(e) => self.est = Some(e),
                            Err(e) => self.message = Some(e.0),
                        }
                    }
                }
            }
            return Ok(true);
        }
        let Some(e) = &mut self.est else { return Ok(false) };
        let (mut save, mut cancel, mut changed) = (false, false, false);
        let mut err = None;
        egui::Window::new("Edit Claim Procedure").id(egui::Id::unique("pe_est_edit")).collapsible(false).resizable(false).show(ctx, |ui| {
            let show = |v: f64| if v == -1.0 { String::new() } else { format!("{v:.2}") };
            egui::Grid::new("pe_est_grid").num_columns(3).spacing([10.0, 4.0]).show(ui, |ui| {
                ui.strong("");
                ui.strong("Calculated");
                ui.strong("Override");
                ui.end_row();
                let mut row = |ui: &mut egui::Ui, label: &str, calc: String, text: &mut String| {
                    ui.label(label);
                    ui.label(calc);
                    if ui.add(egui::TextEdit::singleline(text).desired_width(70.0)).changed() {
                        changed = true;
                    }
                    ui.end_row();
                };
                row(ui, "Allowed", String::new(), &mut e.allowed);
                row(ui, "Copay", show(e.cp.copay_amt), &mut e.copay);
                row(ui, "Deductible", show(e.cp.ded_est), &mut e.ded);
                row(ui, "Percentage", if e.cp.percentage == -1 { String::new() } else { e.cp.percentage.to_string() }, &mut e.percent);
                row(ui, "Paid Other Ins", show(e.cp.paid_other_ins), &mut e.paid_other);
                ui.label("Base Est");
                ui.label(format!("{:.2}", e.cp.base_est));
                ui.label("");
                ui.end_row();
                row(ui, "Ins Estimate", format!("{:.2}", e.cp.ins_est_total), &mut e.ins_est_total);
                row(ui, "Write-off Est", show(e.cp.write_off_est), &mut e.write_off_est);
            });
            if ui.checkbox(&mut e.no_bill, "Do Not Bill to This Ins").changed() {
                changed = true;
            }
            if !e.cp.estimate_note.is_empty() {
                ui.label(&e.cp.estimate_note);
            }
            ui.horizontal(|ui| {
                ui.label("Remarks");
                ui.add(egui::TextEdit::singleline(&mut e.remarks).desired_width(300.0));
            });
            if let Some(m) = &self.error {
                ui.colored_label(Color32::DARK_RED, m);
            }
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    save = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if changed {
            if let Err(x) = s.add_estimate_compute(e) {
                err = Some(x.0);
            }
        }
        if save {
            match s.add_estimate_save(e) {
                Ok(()) => {
                    self.est = None;
                    self.error = None;
                    s.proc_edit_fill_ins(&mut self.view).map_err(|x| x.0)?;
                }
                Err(x) => err = Some(x.0),
            }
        } else if cancel {
            s.add_estimate_cancel(e).map_err(|x| x.0)?;
            self.est = None;
            self.error = None;
            s.proc_edit_fill_ins(&mut self.view).map_err(|x| x.0)?;
        }
        if err.is_some() {
            self.error = err;
        }
        Ok(true)
    }

    fn save(&mut self, s: &mut Session) -> Result<bool, String> {
        // SaveSignature: the box's points once it was cleared or drawn.
        self.fields.sig = if self.sig.changed { Some(self.sig.points()) } else { None };
        match s.proc_edit_save(&mut self.view, &mut self.fields, &self.answered, self.from_set_complete) {
            Ok(ProcSave::Done) => Ok(true),
            Ok(ProcSave::Ask(q)) => {
                self.question = Some(q);
                Ok(false)
            }
            Err(e) => {
                self.error = Some(e.0);
                self.from_set_complete = false;
                Ok(false)
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) -> Result<ProcEditDone, String> {
        if self.show_estimate(ctx, s)? {
            return Ok(ProcEditDone::Open);
        }
        // Messages and questions first, over the window.
        if let Some(m) = self.message.clone() {
            let mut ok = false;
            let mut cancel = false;
            // The deleted appointment's question is OK/Cancel; OK sets the procedure complete after all.
            let asks = m == cd_core::proc_edit::APT_DELETED;
            egui::Modal::new(egui::Id::unique("proc_edit_msg")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&m);
                ui.horizontal(|ui| {
                    ok = ui.button("OK").clicked();
                    if asks {
                        cancel = ui.button("Cancel").clicked();
                    }
                });
            });
            if cancel {
                self.message = None;
            }
            if ok {
                self.message = None;
                if asks {
                    self.view.apt_deleted_ok = true;
                    s.db.ensure_connected().map_err(|e| e.to_string())?;
                    match s.proc_edit_set_complete(&mut self.view, &mut self.fields) {
                        Ok(Some(m)) => self.message = Some(m),
                        Ok(None) => {
                            self.from_set_complete = true;
                            self.answered.clear();
                            if self.save(s)? {
                                return Ok(ProcEditDone::Closed { changed: true });
                            }
                        }
                        Err(e) => self.error = Some(e.0),
                    }
                }
            }
            return Ok(ProcEditDone::Open);
        }
        if let Some((code_num, q)) = self.overpaid.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("proc_edit_overpaid")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(RichText::new("Overpaid Procedure Warning").strong());
                ui.label(&q);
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
                None => return Ok(ProcEditDone::Open),
                Some(yes) => {
                    self.overpaid = None;
                    if yes {
                        s.db.ensure_connected().map_err(|e| e.to_string())?;
                        if let Err(e) = s.proc_edit_change_code_with(&mut self.view, &mut self.fields, code_num, true) {
                            self.message = Some(e.0);
                        }
                    }
                    return Ok(ProcEditDone::Open);
                }
            }
        }
        if let Some(q) = self.question {
            let mut answer = None;
            let text = if q == ProcQuestion::AutoCode { self.view.auto_text.clone() } else { q.text().to_string() };
            egui::Modal::new(egui::Id::unique("proc_edit_q")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&text);
                let (yes, no) = if q == ProcQuestion::NotResigned { ("OK", "Cancel") } else { ("Yes", "No") };
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                None => return Ok(ProcEditDone::Open),
                // No to the auto code question keeps the code and saves.
                Some(false) if q == ProcQuestion::AutoCode => {
                    self.question = None;
                    self.answered.push(ProcQuestion::AutoCodeNo);
                    s.db.ensure_connected().map_err(|e| e.to_string())?;
                    return Ok(if self.save(s)? { ProcEditDone::Closed { changed: true } } else { ProcEditDone::Open });
                }
                // No to the fee question keeps the fee and saves (TryValidateProcFee).
                Some(false) if matches!(q, ProcQuestion::FeePatPortion | ProcQuestion::FeeAmount) => {
                    self.question = None;
                    self.answered.push(ProcQuestion::FeeNo);
                    s.db.ensure_connected().map_err(|e| e.to_string())?;
                    return Ok(if self.save(s)? { ProcEditDone::Closed { changed: true } } else { ProcEditDone::Open });
                }
                Some(false) => {
                    self.question = None;
                    self.answered.clear();
                    self.from_set_complete = false;
                    return Ok(ProcEditDone::Open);
                }
                Some(true) => {
                    self.question = None;
                    self.answered.push(q);
                    s.db.ensure_connected().map_err(|e| e.to_string())?;
                    return Ok(if self.save(s)? { ProcEditDone::Closed { changed: true } } else { ProcEditDone::Open });
                }
            }
        }
        if let Some((search, rows, sel)) = &mut self.picker {
            let mut ok = false;
            let mut cancel = false;
            let mut refill = false;
            egui::Modal::new(egui::Id::unique("proc_codes_pick")).show(ctx, |ui| {
                ui.set_min_width(720.0);
                ui.set_max_width(720.0);
                ui.label(RichText::new("Procedure Codes").strong().size(15.0));
                ui.horizontal(|ui| {
                    ui.label("Search");
                    refill = ui.add(TextEdit::singleline(search).desired_width(220.0)).changed();
                });
                let mut g = cd_core::grid::Grid::new("", &[("Category", 110.0), ("Description", 250.0), ("Abbr", 90.0), ("Code", 70.0), ("Fee", 60.0)]);
                for r in rows.iter() {
                    g.add(cd_core::grid::cells([r.category.clone(), r.descript.clone(), r.abbr.clone(), r.proc_code.clone(), r.fee.clone()]));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(700.0, 420.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "proc_codes_grid", &g, *sel);
                if let Some(i) = r.clicked {
                    *sel = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    *sel = Some(i);
                    ok = true;
                }
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if refill {
                let q = search.clone();
                *rows = s.code_picker(&q).map_err(|e| e.0)?;
                *sel = None;
            }
            if cancel {
                self.picker = None;
            } else if ok {
                if let Some(code_num) = sel.and_then(|i| rows.get(i)).map(|r| r.code_num) {
                    self.picker = None;
                    s.db.ensure_connected().map_err(|e| e.to_string())?;
                    match s.proc_edit_change_code_with(&mut self.view, &mut self.fields, code_num, false) {
                        Ok(Some(q)) => self.overpaid = Some((code_num, q)),
                        Ok(None) => {}
                        Err(e) => self.message = Some(e.0),
                    }
                }
            }
            return Ok(ProcEditDone::Open);
        }
        // Append (FormProcNoteAppend): the note so far, the text to add, Save.
        if let Some(text) = &mut self.append {
            let (mut ok, mut no) = (false, false);
            let note = self.view.note.clone();
            let can_sign = self.view.can_sign;
            let append_sig = &mut self.append_sig;
            egui::Modal::new(egui::Id::unique("proc_note_append")).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new("Append to Procedure Note").strong().size(15.0));
                ui.label("Note");
                let mut shown = note.clone();
                ui.add_enabled(false, TextEdit::multiline(&mut shown).desired_width(500.0).desired_rows(5));
                ui.label("Append");
                ui.add(TextEdit::multiline(text).desired_width(500.0).desired_rows(4));
                ui.label("Signature");
                super::sig_box::show(ui, append_sig, can_sign, vec2(362.0, 79.0));
                if !can_sign {
                    ui.weak("Notes can only be signed by providers.");
                }
                ui.horizontal(|ui| {
                    ok = ui.button("Save").clicked();
                    no = ui.button("Cancel").clicked();
                });
            });
            if no {
                self.append = None;
            } else if ok {
                let t = text.clone();
                s.db.ensure_connected().map_err(|e| e.to_string())?;
                let points = self.append_sig.points();
                match s.proc_edit_append_signed(&self.view, &t, &points) {
                    Ok(()) => return Ok(ProcEditDone::Closed { changed: true }),
                    Err(e) => {
                        self.error = Some(e.0);
                        self.append = None;
                    }
                }
            }
            return Ok(ProcEditDone::Open);
        }
        if self.confirm_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("proc_edit_del")).show(ctx, |ui| {
                ui.label("Delete Procedure?");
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
                None => return Ok(ProcEditDone::Open),
                Some(false) => self.confirm_delete = false,
                Some(true) => {
                    self.confirm_delete = false;
                    s.db.ensure_connected().map_err(|e| e.to_string())?;
                    match s.proc_edit_delete(&self.view) {
                        Ok(()) => return Ok(ProcEditDone::Closed { changed: true }),
                        Err(e) => self.error = Some(e.0),
                    }
                }
            }
            return Ok(ProcEditDone::Open);
        }
        if self.med_pick.is_some() {
            self.show_med_pick(ctx, s);
            return Ok(ProcEditDone::Open);
        }
        if self.order_text.is_none() {
            let (po, ro) = self.fields.med.as_ref().map_or((0, 0), |m| (m.prov_order, m.referral_order));
            self.order_text = Some(s.proc_order_text(po, ro).unwrap_or_default());
        }
        let order_text = self.order_text.clone().unwrap_or_default();
        let mut time_now = false;
        let mut med_open: Option<MedPick> = None;
        let mut order_none = false;
        let mut save = false;
        let mut cancel = false;
        let mut delete = false;
        let mut set_complete = false;
        let mut add_adjust = false;
        let mut add_est = false;
        let mut change = false;
        let mut new_status = None;
        let mut edit_anyway = false;
        let (mut append, mut invalidate, mut lock) = (false, false, false);
        let mut no_bill: Option<bool> = None;
        let v = &self.view;
        // SetControlsAttachedToClaim: attached to a claim, the procedure's own fields stay locked until Edit Anyway;
        // tooth, surfaces and area stay read-only even then.
        let locked = v.started_attached && !v.edit_anyway;
        let area_ro = v.started_attached;
        let f = &mut self.fields;
        let sig = &mut self.sig;
        let me = s.user.user_name.clone();
        let can_note = v.can_edit_note;
        egui::Modal::new(egui::Id::unique("proc_edit")).show(ctx, |ui| {
            ui.set_min_width(900.0);
            ui.set_max_width(900.0);
            let name = cd_core::format::name_lf(&v.patient.l_name, &v.patient.f_name, &v.patient.preferred, &v.patient.middle_i);
            ui.label(RichText::new(format!("Edit Procedure - {name}")).strong().size(15.0));
            ui.add_space(4.0);
            let body_h = (ctx.content_rect().height() - 170.0).max(200.0);
            egui::ScrollArea::vertical().max_height(body_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(420.0);
                    ui.set_max_width(420.0);
                    egui::Grid::new("pe_top").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Date TP");
                        ui.add_enabled(!locked, TextEdit::singleline(&mut f.date_tp).desired_width(90.0));
                        ui.end_row();
                        ui.label("Date");
                        // The date, then textTimeStart; with medical insurance textTimeEnd, Now and the minutes.
                        ui.horizontal(|ui| {
                            ui.add_enabled(!locked, TextEdit::singleline(&mut f.date).desired_width(90.0));
                            ui.label("Time");
                            ui.add(TextEdit::singleline(&mut f.time_start).desired_width(64.0).id_salt("pe_tstart"));
                            if v.medical {
                                ui.label("End");
                                ui.add(TextEdit::singleline(&mut f.time_end).desired_width(64.0).id_salt("pe_tend"));
                                time_now = ui.small_button("Now").clicked();
                                ui.label(cd_core::proc_edit::final_minutes(&f.time_start, &f.time_end).map_or(String::new(), |m| format!("{m} min")));
                            }
                        });
                        ui.end_row();
                        // textTimeStart; with medical insurance, textTimeEnd, Now and the minutes between them.
                        ui.label("Procedure");
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}  {}", v.code.proc_code, v.code.descript)).strong());
                            change = ui.add_enabled(!v.started_attached && !v.ortho_linked && v.claim_procs.iter().all(|c| c.claim_num == 0), Button::new("Change")).clicked();
                        });
                        ui.end_row();
                        match v.code.treat_area {
                            TreatmentArea::Surf => {
                                ui.label("Tooth");
                                ui.add_enabled(!area_ro, TextEdit::singleline(&mut f.tooth).desired_width(50.0));
                                ui.end_row();
                                ui.label("Surfaces");
                                ui.add_enabled(!area_ro, TextEdit::singleline(&mut f.surf).desired_width(80.0));
                                ui.end_row();
                            }
                            TreatmentArea::Tooth => {
                                ui.label("Tooth");
                                ui.add_enabled(!area_ro, TextEdit::singleline(&mut f.tooth).desired_width(50.0));
                                ui.end_row();
                            }
                            TreatmentArea::Quad => {
                                ui.label("Quadrant");
                                ui.horizontal(|ui| {
                                    if area_ro { ui.disable(); }
                                    for q in ["UR", "UL", "LR", "LL"] {
                                        ui.radio_value(&mut f.area, q.to_string(), q);
                                    }
                                });
                                ui.end_row();
                            }
                            TreatmentArea::Sextant => {
                                ui.label("Sextant");
                                ui.horizontal(|ui| {
                                    if area_ro { ui.disable(); }
                                    for q in ["1", "2", "3", "4", "5", "6"] {
                                        ui.radio_value(&mut f.area, q.to_string(), q);
                                    }
                                });
                                ui.end_row();
                            }
                            TreatmentArea::Arch => {
                                ui.label("Arch");
                                ui.horizontal(|ui| {
                                    if area_ro { ui.disable(); }
                                    ui.radio_value(&mut f.area, "U".to_string(), "Maxillary");
                                    ui.radio_value(&mut f.area, "L".to_string(), "Mandibular");
                                });
                                ui.end_row();
                            }
                            _ => {}
                        }
                        if v.code.treat_area == TreatmentArea::ToothRange || v.code.area_also_tooth_range {
                            ui.label("Tooth range");
                            ui.vertical(|ui| {
                                if locked { ui.disable(); }
                                ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
                                for row in [(1..=16).collect::<Vec<i32>>(), (17..=32).rev().collect::<Vec<i32>>()] {
                                    ui.horizontal(|ui| {
                                        for t in row {
                                            let id = t.to_string();
                                            let on = f.range.contains(&id);
                                            // Teeth flagged primary show their letter (blank when there is none).
                                            let label = if v.pri_teeth.contains(&id) { cd_core::tooth_chart::perm_to_pri(&id) } else { id.clone() };
                                            if ui.add(Button::new(RichText::new(&label).size(10.0)).min_size(vec2(18.0, 20.0)).selected(on)).clicked() {
                                                if on {
                                                    f.range.retain(|x| *x != id);
                                                } else {
                                                    f.range.push(id);
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                            ui.end_row();
                        }
                        ui.label("Amount");
                        // Linked to an ortho case: the fee and discount come from the case (24.3 disables them).
                        ui.add_enabled(!locked && !v.ortho_linked, TextEdit::singleline(&mut f.fee).desired_width(90.0));
                        ui.end_row();
                        ui.label("Discount");
                        ui.add_enabled(!v.ortho_linked, TextEdit::singleline(&mut f.discount).desired_width(90.0));
                        ui.end_row();
                        ui.label("Status");
                        ui.horizontal(|ui| {
                            let text = v.statuses.iter().find(|(s, _)| *s == f.status).map_or("", |(_, t)| *t);
                            ui.add_enabled_ui(f.status != ProcStat::TPi && !locked, |ui| {
                                ComboBox::from_id_salt("pe_status").width(170.0).selected_text(text).show_ui(ui, |ui| {
                                    for (st, t) in &v.statuses {
                                        if ui.selectable_label(f.status == *st, *t).clicked() && f.status != *st {
                                            new_status = Some(*st);
                                        }
                                    }
                                });
                            });
                            set_complete = ui.add_enabled(f.status != ProcStat::TPi && !locked, Button::new("Set Complete")).clicked();
                        });
                        ui.end_row();
                        ui.label("Provider");
                        let name = v.providers.iter().find(|p| p.prov_num == f.prov_num).map_or(String::new(), |p| p.abbr.clone());
                        ComboBox::from_id_salt("pe_prov").width(170.0).selected_text(name).show_ui(ui, |ui| {
                            for p in &v.providers {
                                ui.selectable_value(&mut f.prov_num, p.prov_num, &p.abbr);
                            }
                        });
                        ui.end_row();
                        let def_combo = |ui: &mut egui::Ui, id: &str, label: &str, none: Option<&str>, defs: &[cd_model::Def], value: &mut i64| {
                            ui.label(label);
                            let text = defs.iter().find(|d| d.def_num == *value).map_or(none.unwrap_or("").to_string(), |d| d.item_name.clone());
                            ComboBox::from_id_salt(id).width(170.0).selected_text(text).show_ui(ui, |ui| {
                                if let Some(n) = none {
                                    ui.selectable_value(value, 0, n);
                                }
                                for d in defs {
                                    ui.selectable_value(value, d.def_num, &d.item_name);
                                }
                            });
                            ui.end_row();
                        };
                        def_combo(ui, "pe_dx", "Diagnosis", None, &v.diagnoses, &mut f.dx);
                        def_combo(ui, "pe_prog", "Prognosis", Some("no prognosis"), &v.prognoses, &mut f.prognosis);
                        def_combo(ui, "pe_prio", "Priority", Some("no priority"), &v.priorities, &mut f.priority);
                        def_combo(ui, "pe_bt1", "Billing Type 1", Some("none"), &v.billing_types, &mut f.billing_type_one);
                        def_combo(ui, "pe_bt2", "Billing Type 2", Some("none"), &v.billing_types, &mut f.billing_type_two);
                        ui.label("Place of Service");
                        ComboBox::from_id_salt("pe_place").width(170.0).selected_text(cd_model::PlaceOfService(f.place).name()).show_ui(ui, |ui| {
                            for n in 0..=20 {
                                let name = cd_model::PlaceOfService(n).name();
                                if name.is_empty() || name.chars().all(|c| c.is_ascii_digit()) {
                                    continue;
                                }
                                ui.selectable_value(&mut f.place, n, name);
                            }
                        });
                        ui.end_row();
                    });
                    // The note's user and signature (beside the note in 24.3; here under the procedure's fields, where there is
                    // room).
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut f.hide_graphics, "Hide Graphics");
                        ui.add_space(40.0);
                        ui.label("Note User");
                        let name = if sig.changed { me.clone() } else { v.note_user_name.clone() };
                        ui.label(RichText::new(if name.is_empty() { " ".to_string() } else { name }).strong());
                    });
                    ui.horizontal(|ui| {
                        ui.label("Signature");
                        super::sig_box::show(ui, sig, can_note && v.can_sign, vec2(362.0, 79.0));
                    });
                    if v.code.is_prosth {
                        ui.group(|ui| {
                            ui.label("Crown, Bridge, or Denture");
                            ui.horizontal(|ui| {
                                for (i, t) in ["No", "Initial", "Replacement"].iter().enumerate() {
                                    ui.radio_value(&mut f.prosth, i, *t);
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Original Date");
                                ui.add(TextEdit::singleline(&mut f.date_original_prosth).desired_width(90.0));
                                ui.checkbox(&mut f.is_date_prosth_est, "Is Estimated");
                            });
                        });
                    }
                });
                ui.vertical(|ui| {
                    ui.set_min_width(450.0);
                    ui.set_max_width(450.0);
                    ui.label(RichText::new("Notes").strong());
                    let before = f.note.clone();
                    super::spell::note_qp_enabled(ui, can_note, &mut f.note, super::note_box::NoteOpts::qp_auto(1), |t| t.desired_width(440.0).desired_rows(7));
                    // textNotes_TextChanged: a change clears the original signature.
                    if f.note != before && !sig.changed {
                        sig.clear();
                    }
                    if !v.can_sign {
                        ui.weak("Notes can only be signed by providers.");
                    }
                    if !v.can_edit_note {
                        ui.colored_label(Color32::DARK_RED, "Notes can only be edited by users with permission.");
                    }
                    ui.horizontal(|ui| {
                        ui.label("Claim Note");
                        ui.add(TextEdit::singleline(&mut f.claim_note).desired_width(360.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Billing Note");
                        ui.add(TextEdit::singleline(&mut f.billing_note).desired_width(360.0));
                    });
                    // The Medical tab (ShowFeatureMedicalInsurance).
                    if let Some(m) = &mut f.med {
                        egui::CollapsingHeader::new("Medical").id_salt("pe_med").default_open(true).show(ui, |ui| {
                            egui::Grid::new("pe_med_grid").num_columns(4).spacing([8.0, 3.0]).show(ui, |ui| {
                                ui.label("Medical Code");
                                ui.add(TextEdit::singleline(&mut m.medical_code).desired_width(80.0));
                                ui.label("ICD-10");
                                ui.checkbox(&mut m.icd10, "");
                                ui.end_row();
                                let ver = if m.icd10 { 10 } else { 9 };
                                for i in 0..4 {
                                    ui.label(format!("ICD-{ver} Diagnosis Code {}", i + 1));
                                    ui.horizontal(|ui| {
                                        ui.add(TextEdit::singleline(&mut m.diag[i]).desired_width(80.0).id_salt(("pe_dx", i)));
                                        if ui.small_button("...").clicked() {
                                            med_open = Some(MedPick::Icd { slot: i, ten: m.icd10, search: String::new(), rows: vec![], sel: None });
                                        }
                                        if ui.small_button("X").clicked() {
                                            m.diag[i].clear();
                                        }
                                    });
                                    if i % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                                ui.label("Principal Diagnosis");
                                ui.checkbox(&mut m.princ_diag, "");
                                ui.label("Revenue Code");
                                ui.add(TextEdit::singleline(&mut m.rev_code).desired_width(80.0));
                                ui.end_row();
                                ui.label("Modifiers");
                                ui.horizontal(|ui| {
                                    for (i, c) in m.code_mod.iter_mut().enumerate() {
                                        ui.add(TextEdit::singleline(c).desired_width(28.0).id_salt(("pe_mod", i)));
                                    }
                                });
                                ui.label("Unit Qty");
                                ui.add(TextEdit::singleline(&mut m.unit_qty).desired_width(50.0));
                                ui.end_row();
                                ui.label("Unit Type");
                                let types = ["MultProcs", "MinutesAnesth", "ServiceUnits", "Days"];
                                ComboBox::from_id_salt("pe_unit_type").width(110.0).selected_text(types.get(m.unit_type as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                                    for (i, t) in types.iter().enumerate() {
                                        ui.selectable_value(&mut m.unit_type, i as i64, *t);
                                    }
                                });
                                ui.label("Drug Unit");
                                let units = ["None", "InternationalUnit", "Gram", "Milligram", "Milliliter", "Unit"];
                                ComboBox::from_id_salt("pe_drug_unit").width(110.0).selected_text(units.get(m.drug_unit as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                                    for (i, t) in units.iter().enumerate() {
                                        ui.selectable_value(&mut m.drug_unit, i as i64, *t);
                                    }
                                });
                                ui.end_row();
                                ui.label("Drug NDC");
                                ui.label(&v.code.drug_ndc);
                                ui.label("Drug Qty");
                                ui.add(TextEdit::singleline(&mut m.drug_qty).desired_width(60.0));
                                ui.end_row();
                                ui.label("");
                                ui.checkbox(&mut m.emergency, "Emergency");
                                ui.end_row();
                            });
                            // The ordering provider override: an internal provider or a doctor referral.
                            ui.group(|ui| {
                                ui.label("Ordering Provider Override");
                                ui.add(TextEdit::singleline(&mut order_text.as_str()).desired_width(380.0));
                                ui.horizontal(|ui| {
                                    if ui.button("Internal").clicked() {
                                        let rows: Vec<(i64, String)> = v.providers.iter().map(|p| (p.prov_num, format!("{} - {}", p.abbr, cd_core::proc_edit::provider_formal_name(p)))).collect();
                                        let sel = rows.iter().position(|r| r.0 == m.prov_order);
                                        med_open = Some(MedPick::Prov { rows, sel });
                                    }
                                    if ui.button("Referral").clicked() {
                                        med_open = Some(MedPick::Referral { s: cd_core::referrals::ReferralSelect { filter: cd_core::referrals::SelectFilter { hidden: false, patients: false, doctors: true, other: false, preferred: false, search: String::new() }, list: vec![], grid: cd_core::grid::Grid::new("", &[]), count_text: String::new() }, sel: None, msg: None });
                                    }
                                    if ui.button("None").clicked() {
                                        order_none = true;
                                    }
                                });
                            });
                        });
                    }
                    ui.add_space(6.0);
                    let mini = |ui: &mut egui::Ui, id: &str, title: &str, cols: &[(&str, f32)], rows: Vec<Vec<String>>| {
                        let mut g = cd_core::grid::Grid::new(title, cols);
                        for r in rows {
                            g.add(cd_core::grid::cells(r));
                        }
                        // A fixed place, so that the grid (which fills what it is given) cannot grow the window.
                        let (rect, _) = ui.allocate_exact_size(vec2(440.0, 96.0), egui::Sense::hover());
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                        widgets::grid(&mut child, id, &g, None);
                    };
                    mini(ui, "pe_ins", "Insurance Estimates and Payments", &[("Carrier", 130.0), ("Status", 80.0), ("Estimate", 70.0), ("Paid", 60.0), ("Write-off", 70.0)], v.ins_rows.iter().map(|r| r.to_vec()).collect());
                    // Do Not Bill To Ins (three states: some rows marked shows as a dash).
                    let state = cd_core::Session::proc_edit_no_bill_state(v);
                    let label = match state {
                        None => "Do Not Bill To Ins (some)",
                        _ => "Do Not Bill To Ins",
                    };
                    let mut on = state == Some(true);
                    if ui.add_enabled(!v.ortho_linked && !v.proc.is_locked, egui::Checkbox::new(&mut on, label)).clicked() {
                        // Indeterminate moves to unchecked, as 24.3 does.
                        no_bill = Some(if state.is_none() { false } else { on });
                    }
                    mini(ui, "pe_pay", "Patient Payments", &[("Date", 90.0), ("Amount", 80.0)], v.pay_rows.iter().map(|r| r[..2].to_vec()).collect());
                    mini(ui, "pe_adj", "Adjustments", &[("Date", 90.0), ("Amount", 80.0), ("Type", 180.0)], v.adj_rows.iter().map(|r| r.to_vec()).collect());
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!v.ortho_linked, Button::new("Add Adjustment")).clicked() {
                            add_adjust = true;
                        }
                        // butAddEstimate (disabled for a procedure linked to an ortho case, as its estimates come from the case).
                        if ui.add_enabled(!v.ortho_linked && !v.proc.is_locked, Button::new("Add Estimate")).clicked() {
                            add_est = true;
                        }
                    });
                    ui.weak("Topaz signature pads are not built yet.");
                });
            });
            });
            if v.attached_claim {
                ui.colored_label(Color32::DARK_RED, "This procedure is attached to a claim, so certain fields should not be edited.  You should reprint the claim if any significant changes are made.");
            }
            if let Some(e) = &self.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            // A locked (or invalidated) procedure: only Append and Invalidate (FormProcEdit's load).
            let proc_locked = v.proc.is_locked && matches!(v.old.proc_status, ProcStat::C | ProcStat::D);
            let invalidated = v.old.proc_status == ProcStat::D && v.proc.is_locked;
            if proc_locked {
                ui.colored_label(Color32::DARK_RED, if invalidated { "Invalidated" } else { "Locked" });
            }
            ui.horizontal(|ui| {
                delete = ui.add_enabled(!proc_locked && !(v.attached_claim && !v.edit_anyway), Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                if v.started_attached && !v.edit_anyway {
                    edit_anyway = ui.add_enabled(!proc_locked, Button::new("Edit Anyway").min_size(vec2(90.0, 24.0))).clicked();
                }
                if proc_locked && !invalidated {
                    append = ui.add(Button::new("Append").min_size(vec2(75.0, 24.0))).clicked();
                    invalidate = ui.add(Button::new("Invalidate").min_size(vec2(80.0, 24.0))).clicked();
                }
                if !v.is_new && v.old.proc_status == ProcStat::C && self.locking_allowed && !v.proc.is_locked {
                    lock = ui.add(Button::new("Lock").min_size(vec2(75.0, 24.0))).clicked();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add_enabled(!proc_locked, Button::new(RichText::new("Save").strong()).fill(widgets::ACCENT.gamma_multiply(0.25)).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if time_now {
            // butNow: the start box when blank, else the end box.
            let now = cd_core::proc_edit::short_time_of(s.db.now().map_err(|e| e.to_string())?.time().signed_duration_since(chrono::NaiveTime::MIN));
            if self.fields.time_start.trim().is_empty() {
                self.fields.time_start = now;
            } else {
                self.fields.time_end = now;
            }
        }
        if order_none {
            if let Some(m) = &mut self.fields.med {
                m.prov_order = 0;
                m.referral_order = 0;
            }
            self.order_text = None;
        }
        if let Some(mut p) = med_open {
            if let MedPick::Referral { s: rs, .. } = &mut p {
                // ShowPreferedReferrals sets the Preferred box on load.
                rs.filter.preferred = s.db.pref("ShowPreferedReferrals").ok().flatten().as_deref() == Some("1");
                if let Err(e) = s.referral_select_fill(rs) {
                    self.error = Some(e.0);
                }
            }
            self.med_pick = Some(p);
        }
        if cancel {
            return Ok(ProcEditDone::Closed { changed: false });
        }
        s.db.ensure_connected().map_err(|e| e.to_string())?;
        if append {
            self.append = Some(String::new());
        }
        if let Some(on) = no_bill {
            if let Err(e) = s.proc_edit_no_bill_ins(&mut self.view, on) {
                self.error = Some(e.0);
            }
        }
        if invalidate {
            match s.proc_edit_invalidate(&self.view) {
                Ok(()) => return Ok(ProcEditDone::Closed { changed: true }),
                Err(e) => self.error = Some(e.0),
            }
        }
        if lock {
            self.error = None;
            self.answered.clear();
            match s.proc_edit_lock(&mut self.view, &mut self.fields, &self.answered) {
                Ok(ProcSave::Done) => return Ok(ProcEditDone::Closed { changed: true }),
                Ok(ProcSave::Ask(q)) => self.question = Some(q),
                Err(e) => self.error = Some(e.0),
            }
        }
        if edit_anyway {
            self.error = s.proc_edit_anyway(&mut self.view).err().map(|e| e.0);
        }
        if let Some(st) = new_status {
            self.error = None;
            match s.proc_edit_status(&mut self.view, &mut self.fields, st) {
                Ok(Some(m)) => self.message = Some(m),
                Ok(None) => {}
                Err(e) => self.error = Some(e.0),
            }
        }
        if change {
            let rows = s.code_picker("").map_err(|e| e.0)?;
            self.picker = Some((String::new(), rows, None));
        }
        if add_est {
            self.error = None;
            match s.add_estimate_plans(self.view.proc.pat_num) {
                Ok((choices, Some(i))) => match s.add_estimate_start(self.view.proc.proc_num, &choices[i]) {
                    Ok(e) => self.est = Some(e),
                    Err(e) => self.message = Some(e.0),
                },
                Ok((choices, None)) => self.est_pick = Some((choices, None)),
                Err(e) => self.message = Some(e.0),
            }
        }
        if add_adjust {
            match s.proc_edit_new_adjustment(&self.view, self.fields.prov_num) {
                Ok(adj) => return Ok(ProcEditDone::AddAdjustment(adj)),
                Err(e) => self.message = Some(e.0),
            }
        }
        if delete {
            if self.view.is_new {
                // Delete on a new procedure is Cancel (it is deleted as the window closes).
                return Ok(ProcEditDone::Closed { changed: false });
            }
            self.confirm_delete = true;
        }
        if set_complete {
            self.error = None;
            match s.proc_edit_set_complete(&mut self.view, &mut self.fields) {
                Ok(Some(m)) => self.message = Some(m),
                Ok(None) => {
                    self.from_set_complete = true;
                    self.answered.clear();
                    if self.save(s)? {
                        return Ok(ProcEditDone::Closed { changed: true });
                    }
                }
                Err(e) => self.error = Some(e.0),
            }
        }
        if save {
            self.error = None;
            self.answered.clear();
            if self.save(s)? {
                return Ok(ProcEditDone::Closed { changed: true });
            }
        }
        Ok(ProcEditDone::Open)
    }
}

impl Main {
    pub(super) fn edit_procedure(&mut self, proc_num: i64) -> Outcome<()> {
        match ProcEditWindow::open(&mut self.session, proc_num) {
            Ok(w) => self.proc_edit = Some(Box::new(w)),
            Err(e) => self.info = Some(e.0),
        }
        Ok(())
    }

    pub(super) fn show_proc_edit(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // The adjustment window opened from here is shown alone, then the adjustments are filled again.
        if self.adjust.is_some() {
            return Ok(());
        }
        let Some(w) = &mut self.proc_edit else { return Ok(()) };
        if w.reload_adjustments {
            w.reload_adjustments = false;
            self.session.proc_edit_reload_adjustments(&mut w.view, &mut w.fields).map_err(|e| e.0)?;
        }
        match w.show(ctx, &mut self.session)? {
            ProcEditDone::Open => {}
            ProcEditDone::AddAdjustment(adj) => {
                let pat = adj.pat_num;
                let form = super::adjust::AdjustForm::open(&mut self.session, adj, true, pat).map_err(|e| e.to_string())?;
                self.adjust = Some(Box::new(form));
                w.reload_adjustments = true;
            }
            ProcEditDone::Closed { changed } => {
                let mut w = self.proc_edit.take().unwrap();
                if let Some(next) = w.auto_no.take() {
                    return self.auto_no_closed(w.view.proc.proc_num, next, changed);
                }
                if let Some(tx) = &w.new_from {
                    // AddProcedure: the plan and completion steps after Save, or the procedure deleted on Cancel.
                    let r = if changed { self.session.chart_pending_saved(w.view.proc.proc_num, tx) } else { self.session.proc_edit_cancel(&w.view) };
                    if let Err(e) = r {
                        self.info = Some(e.0);
                    }
                }
                let changed = changed || w.new_from.is_some();
                if changed {
                    // The modules showing procedures fill again.
                    if let Some(c) = &mut self.chart {
                        c.refresh(&mut self.session).map_err(|e| e.to_string())?;
                    }
                    self.treat_plan = None;
                    self.account = None;
                }
            }
        }
        Ok(())
    }
}

impl Main {
    /// The Edit Procedure window of a No has closed: Cancel deletes the procedure (Procedures.Delete with hidden
    /// graphics); OK goes on with what charting was doing.
    pub(super) fn auto_no_closed(&mut self, proc_num: i64, next: AutoNoNext, saved: bool) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let mut resume_typed = false;
        match next {
            AutoNoNext::Quick(tx) => {
                let r = if saved { self.session.chart_auto_no_saved(proc_num, &tx) } else { self.session.chart_auto_no_cancel(proc_num) };
                if let Err(e) = r {
                    self.info = Some(e.0);
                }
                resume_typed = true;
            }
            AutoNoNext::Pending(tx) => {
                let r = if saved {
                    ProcEditWindow::open_new(&mut self.session, proc_num, tx.answered(vec![])).map(|w| self.proc_edit = Some(Box::new(w)))
                } else {
                    self.session.chart_auto_no_cancel(proc_num)
                };
                if let Err(e) = r {
                    self.info = Some(e.0);
                }
            }
        }
        if let Some(c) = &mut self.chart {
            if resume_typed {
                // EnterTypedCode's loop goes on with the next procedure.
                if let Some((code, tx)) = c.typed_resume.take() {
                    let pat = c.patient.pat_num;
                    match self.session.enter_typed_code(pat, &code, &tx) {
                        Ok(r) => c.typed_done(&mut self.session, r, tx, &code)?,
                        Err(e) => self.info = Some(e.0),
                    }
                }
            }
            c.refresh(&mut self.session).map_err(|e| e.to_string())?;
        }
        self.treat_plan = None;
        self.account = None;
        Ok(())
    }
}

impl ProcEditWindow {
    /// The Medical tab's pick windows.
    fn show_med_pick(&mut self, ctx: &egui::Context, s: &mut Session) {
        let Some(pick) = &mut self.med_pick else { return };
        let (mut ok, mut cancel) = (false, false);
        match pick {
            MedPick::Icd { ten, search, rows, sel, .. } => {
                let title = if *ten { "ICD-10 Codes" } else { "ICD-9 Codes" };
                let mut find = false;
                egui::Modal::new(egui::Id::unique("pe_icd")).show(ctx, |ui| {
                    ui.set_min_width(620.0);
                    ui.label(RichText::new(title).strong());
                    ui.horizontal(|ui| {
                        ui.label("Code or Description");
                        let r = ui.add(TextEdit::singleline(search).desired_width(220.0));
                        find = ui.button("Search").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    });
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for (i, (code, desc)) in rows.iter().enumerate() {
                            let text = if *ten { format!("{code}    {desc}") } else { format!("{code} - {desc}") };
                            let r = ui.selectable_label(*sel == Some(i), text);
                            if r.clicked() {
                                *sel = Some(i);
                            }
                            if r.double_clicked() {
                                *sel = Some(i);
                                ok = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ok |= ui.add_enabled(sel.is_some(), Button::new("OK")).clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
                if find {
                    let r = if *ten { s.icd10_search(search) } else { s.icd9_search(search) };
                    match r {
                        Ok(r) => {
                            *rows = r;
                            *sel = None;
                        }
                        Err(e) => self.error = Some(e.0),
                    }
                }
            }
            MedPick::Prov { rows, sel } => {
                egui::Modal::new(egui::Id::unique("pe_ordprov")).show(ctx, |ui| {
                    ui.label(RichText::new("Select Provider").strong());
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for (i, (_, name)) in rows.iter().enumerate() {
                            let r = ui.selectable_label(*sel == Some(i), name);
                            if r.clicked() {
                                *sel = Some(i);
                            }
                            if r.double_clicked() {
                                *sel = Some(i);
                                ok = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ok |= ui.add_enabled(sel.is_some(), Button::new("OK")).clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
            }
            MedPick::Referral { s: rs, sel, msg } => {
                let mut refill = false;
                egui::Modal::new(egui::Id::unique("pe_ordref")).show(ctx, |ui| {
                    ui.set_min_width(700.0);
                    ui.label(RichText::new("Select Referral").strong());
                    ui.horizontal(|ui| {
                        ui.label("Search");
                        refill |= ui.add(TextEdit::singleline(&mut rs.filter.search).desired_width(180.0)).changed();
                        refill |= ui.checkbox(&mut rs.filter.hidden, "Show Hidden").changed();
                        refill |= ui.checkbox(&mut rs.filter.patients, "Patients").changed();
                        refill |= ui.checkbox(&mut rs.filter.doctors, "Doctors").changed();
                        refill |= ui.checkbox(&mut rs.filter.other, "Other").changed();
                        refill |= ui.checkbox(&mut rs.filter.preferred, "Preferred Only").changed();
                    });
                    let (rect, _) = ui.allocate_exact_size(vec2(680.0, 320.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let r = widgets::grid(&mut child, "pe_ordref_grid", &rs.grid, *sel);
                    if let Some(i) = r.clicked {
                        *sel = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        *sel = Some(i);
                        ok = true;
                    }
                    ui.label(&rs.count_text);
                    if let Some(m) = msg.as_ref() {
                        ui.colored_label(Color32::DARK_RED, m);
                    }
                    ui.horizontal(|ui| {
                        ok |= ui.add_enabled(sel.is_some(), Button::new("OK")).clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
                if refill {
                    if let Err(e) = s.referral_select_fill(rs) {
                        *msg = Some(e.0);
                    }
                    *sel = None;
                }
                if ok {
                    // FrmReferralSelect's OK in doctor selection mode.
                    if let Some(r) = sel.and_then(|i| rs.list.get(i)) {
                        if !r.is_doctor {
                            *msg = Some("Please select a doctor referral.".into());
                            ok = false;
                        }
                    }
                }
            }
        }
        if cancel {
            self.med_pick = None;
            return;
        }
        if !ok {
            return;
        }
        let pick = self.med_pick.take().unwrap();
        let Some(m) = &mut self.fields.med else { return };
        match pick {
            MedPick::Icd { slot, rows, sel, .. } => {
                if let Some((code, _)) = sel.and_then(|i| rows.get(i)) {
                    m.diag[slot] = code.clone();
                }
            }
            MedPick::Prov { rows, sel } => {
                if let Some((num, _)) = sel.and_then(|i| rows.get(i)) {
                    m.prov_order = *num;
                    m.referral_order = 0;
                }
            }
            MedPick::Referral { s: rs, sel, .. } => {
                if let Some(r) = sel.and_then(|i| rs.list.get(i)) {
                    m.referral_order = r.referral_num;
                    m.prov_order = 0;
                }
            }
        }
        self.order_text = None;
    }
}

#[cfg(test)]
#[path = "chart_more2_test.rs"]
mod chart_more2_test;
