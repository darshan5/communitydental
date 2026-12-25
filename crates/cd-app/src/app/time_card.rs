//! The time card window (View Time Card, View Breaks, or double-click an employee in the Manage module).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::time_card::{ClockEventFields, ClockEventView, TimeAdjustFields, TimeAdjustView, TimeCardItem, TimeCardView};
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) struct TimeCardWindow {
    pub view: TimeCardView,
    pub selected: Option<usize>,
    pub error: Option<String>,
    /// The clock event window (FormClockEventEdit) or the adjustment window (FormTimeAdjustEdit), over the time card.
    pub clock: Option<(ClockEventView, ClockEventFields)>,
    pub adjust: Option<(TimeAdjustView, TimeAdjustFields)>,
    pub sub_error: Option<String>,
    pub confirm_delete: bool,
    /// The employees the previous/next buttons step through (the list the window was opened from), sorted by last
    /// name (from the time card Manage window) or first name; shown with TimecardsEditAll.
    pub browse: Vec<cd_model::Employee>,
    pub by_last: bool,
    pub can_browse: bool,
}

impl Main {
    pub(super) fn open_time_card(&mut self, employee_num: i64, breaks: bool) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match self.session.time_card_open(employee_num, breaks) {
            Ok(view) => {
                let browse = self.manage_ui.emps.iter().map(|e| e.0.clone()).collect();
                let can_browse = self.session.time_card_can_browse();
                self.time_card = Some(Box::new(TimeCardWindow { view, selected: None, error: None, clock: None, adjust: None, sub_error: None, confirm_delete: false, browse, by_last: false, can_browse }));
            }
            Err(e) => self.manage_ui.message = Some(e.0),
        }
        Ok(())
    }

    pub(super) fn show_time_card(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = &mut self.time_card else { return Ok(()) };
        let s = &mut self.session;
        if w.clock.is_some() {
            show_clock_event(s, w, ctx);
            return Ok(());
        }
        if w.adjust.is_some() {
            show_adjust(s, w, ctx);
            return Ok(());
        }
        let (mut add_adj, mut calc_daily, mut calc_week) = (false, false, false);
        let mut edit_row: Option<usize> = None;
        let v = &mut w.view;
        let (mut close, mut left, mut right, mut save_note) = (false, false, false, false);
        let mut breaks: Option<bool> = None;
        let (mut print, mut browse_prev, mut browse_next) = (false, false, false);
        let can_browse = w.can_browse && !w.browse.is_empty();
        if v.breaks {
            // timerUpdateBreak: a break still going counts up.
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            let _ = s.time_card_fill_main(v, false);
        }
        egui::Modal::new(egui::Id::unique("time_card")).show(ctx, |ui| {
            ui.set_min_width(1000.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&v.title).strong().size(15.0));
                if can_browse {
                    ui.separator();
                    ui.label("Employee");
                    browse_prev = ui.button("<").on_hover_text("Previous employee").clicked();
                    browse_next = ui.button(">").on_hover_text("Next employee").clicked();
                }
            });
            ui.horizontal(|ui| {
                left = ui.button("<").on_hover_text("Previous pay period").clicked();
                let p = &v.periods[v.period];
                ui.label(format!("Pay Period  {}  to  {}", cd_core::format::short_date_raw(p.date_start), cd_core::format::short_date_raw(p.date_stop)));
                if chrono::Datelike::year(&p.date_paycheck) > 1880 {
                    ui.label(format!("   Paycheck Date  {}", cd_core::format::short_date_raw(p.date_paycheck)));
                }
                right = ui.button(">").on_hover_text("Next pay period").clicked();
                if v.allow_break {
                    ui.separator();
                    if ui.radio(!v.breaks, "Time Card").clicked() {
                        breaks = Some(false);
                    }
                    if ui.radio(v.breaks, "Breaks").clicked() {
                        breaks = Some(true);
                    }
                }
            });
            let mut g = cd_core::grid::Grid::new(if v.breaks { "Breaks" } else { "Time Card" }, &v.columns);
            for r in &v.rows {
                let row = g.add(cd_core::grid::cells(r.cells.clone()));
                for &k in &r.red {
                    if let Some(c) = row.cells.get_mut(k) {
                        c.color = Some(0xFF0000);
                    }
                }
            }
            let (rect, _) = ui.allocate_exact_size(vec2(980.0, 420.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "time_card_rows", &g, w.selected);
            if let Some(i) = r.clicked {
                w.selected = Some(i);
            }
            if let Some(i) = r.double_clicked {
                edit_row = Some(i);
            }
            if !v.breaks {
                egui::Grid::new("time_card_totals").num_columns(3).spacing([12.0, 3.0]).show(ui, |ui| {
                    for (label, (a, b)) in ["Regular Time", "Overtime", "Rate 2", "Rate 3", "PTO", "Unpaid Protected Leave"].iter().zip(&v.totals) {
                        ui.label(*label);
                        ui.label(RichText::new(a).monospace());
                        ui.label(RichText::new(b).monospace());
                        ui.end_row();
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label("Note");
                ui.add(TextEdit::multiline(&mut v.note_text).desired_width(500.0).desired_rows(2));
            });
            if let Some(e) = &w.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                if !v.breaks {
                    add_adj = ui.button("Add Adjustment").clicked();
                }
                if !v.breaks {
                    calc_daily = ui.button("Calc Daily").on_hover_text("Daily overtime, rate 2 and 3 hours and overbreaks from the time card rules").clicked();
                    calc_week = ui.button("Calc Week OT").on_hover_text("Weekly overtime past 40 hours").clicked();
                }
                print = ui.button("Print").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    save_note = ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).on_hover_text("Save the pay period note").clicked();
                });
            });
        });
        w.error = w.error.take().filter(|_| !(left || right || breaks.is_some() || browse_prev || browse_next));
        if browse_prev || browse_next {
            let list = w.browse.clone();
            if let Err(e) = s.time_card_browse(&mut w.view, &list, w.by_last, browse_prev) {
                w.error = Some(e.0);
            }
            return Ok(());
        }
        if print {
            // butPrint_Click: the note is saved, then the time card printed ("Time card for ... printed").
            let r = s.time_card_save_note(&mut w.view).map_err(|e| e.0).and_then(|_| print_time_card(s, &w.view));
            if let Err(e) = r {
                w.error = Some(e);
            }
            return Ok(());
        }
        let r = if left || right {
            s.time_card_move(v, right)
        } else if let Some(b) = breaks {
            s.time_card_show_breaks(v, b)
        } else if save_note {
            s.time_card_save_note(v)
        } else {
            Ok(())
        };
        if let Err(e) = r {
            w.error = Some(e.0);
        }
        if calc_daily || calc_week {
            w.error = None;
            let r = if calc_daily { s.time_card_calc_daily(&mut w.view) } else { s.time_card_calc_week_ot(&mut w.view) };
            if let Err(e) = r {
                w.error = Some(e.0);
            }
        }
        if add_adj {
            w.error = None;
            match s.time_adjust_new(&w.view) {
                Ok(a) => w.adjust = Some(a),
                Err(e) => w.error = Some(e.0),
            }
        }
        if let Some(i) = edit_row {
            w.error = None;
            let item = w.view.rows.get(i).map(|r| r.item);
            let r = s.time_card_may_edit(&w.view).and_then(|_| match item {
                Some(TimeCardItem::Clock(n)) => s.clock_event_open(n).map(|c| w.clock = Some(c)),
                Some(TimeCardItem::Adjust(n)) => s.time_adjust_open(&w.view, n).map(|a| w.adjust = Some(a)),
                None => Ok(()),
            });
            if let Err(e) = r {
                w.error = Some(e.0);
            }
        }
        if close {
            // 24.3 saves the note only with Save or the arrows; closing refreshes the module.
            self.time_card = None;
            self.manage_ui.loaded = false;
            if let Some(m) = &mut self.time_manage {
                let p = m.periods[m.period].clone();
                if let Ok(r) = self.session.time_manage_rows_for(&p, m.clinic_sel) {
                    m.rows = r;
                }
            }
        }
        Ok(())
    }
}

/// FormClockEventEdit.
fn show_clock_event(s: &mut cd_core::Session, w: &mut TimeCardWindow, ctx: &egui::Context) {
    let Some((v, f)) = &mut w.clock else { return };
    if w.confirm_delete {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("ce_del")).show(ctx, |ui| {
            ui.label("Delete this clock event?");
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
            Some(true) => {
                w.confirm_delete = false;
                match s.clock_event_delete(v) {
                    Ok(()) => {
                        w.clock = None;
                        let _ = s.time_card_fill_main(&mut w.view, true);
                    }
                    Err(e) => w.sub_error = Some(e.0),
                }
            }
            Some(false) => w.confirm_delete = false,
            None => {}
        }
        return;
    }
    let brk = v.event.clock_status == cd_model::TimeClockStatus::Break;
    let (mut save, mut cancel, mut delete, mut now1, mut now2, mut clear) = (false, false, false, false, false, false);
    let mut changed = false;
    let mut rate_changed: Option<bool> = None;
    egui::Modal::new(egui::Id::unique("clock_event_edit")).show(ctx, |ui| {
        ui.set_min_width(620.0);
        ui.label(RichText::new("Edit Clock Event").strong().size(15.0));
        ui.horizontal_top(|ui| {
            for (title, entered, displayed, first) in [
                (if brk { "Clock Out Date and Time" } else { "Clock In Date and Time" }, v.autos.entered1.clone(), &mut f.displayed1, true),
                (if brk { "Clock In Date and Time" } else { "Clock Out Date and Time" }, f.entered2.clone(), &mut f.displayed2, false),
            ] {
                ui.group(|ui| {
                    ui.set_width(290.0);
                    ui.label(RichText::new(title).strong());
                    egui::Grid::new(title).num_columns(2).show(ui, |ui| {
                        ui.label("Entered");
                        ui.label(entered);
                        ui.end_row();
                        ui.label("Displayed");
                        changed |= ui.add(TextEdit::singleline(displayed).desired_width(170.0)).changed();
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        if ui.add_enabled(v.can_delete, Button::new("Now")).clicked() {
                            if first {
                                now1 = true;
                            } else {
                                now2 = true;
                            }
                        }
                        if !first && ui.add_enabled(v.can_delete, Button::new("Clear")).clicked() {
                            clear = true;
                        }
                    });
                });
            }
        });
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label("Status");
                ui.add_enabled_ui(v.can_change_status, |ui| {
                    for (i, (_, name)) in v.statuses.iter().enumerate() {
                        if ui.selectable_label(f.status == i, name).clicked() {
                            f.status = i;
                        }
                    }
                });
            });
            if !brk {
                ui.group(|ui| {
                    egui::Grid::new("ce_spans").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new("Calculated").weak());
                        ui.label(RichText::new("Override").weak());
                        ui.end_row();
                        ui.label("Clocked Time");
                        ui.label(&v.autos.clocked);
                        ui.label("");
                        ui.end_row();
                        ui.label("Adjust");
                        ui.label(&v.autos.adjust_auto);
                        changed |= ui.add(TextEdit::singleline(&mut f.adjust).desired_width(60.0)).changed();
                        ui.end_row();
                        ui.label("Overtime");
                        ui.label(&v.autos.overtime_auto);
                        changed |= ui.add(TextEdit::singleline(&mut f.overtime).desired_width(60.0)).changed();
                        ui.end_row();
                        ui.label("Regular Time");
                        ui.label(&v.autos.regular);
                        ui.end_row();
                    });
                });
                ui.group(|ui| {
                    egui::Grid::new("ce_rates").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                        ui.label("Total Hours");
                        ui.label(&v.autos.total);
                        ui.end_row();
                        ui.label("Rate 1");
                        ui.label(&v.autos.rate1);
                        ui.end_row();
                        ui.label("Rate 2");
                        ui.label(&v.autos.rate2_auto);
                        if ui.add(TextEdit::singleline(&mut f.rate2).desired_width(60.0)).changed() {
                            rate_changed = Some(true);
                        }
                        ui.end_row();
                        ui.label("Rate 3");
                        ui.label(&v.autos.rate3_auto);
                        if ui.add(TextEdit::singleline(&mut f.rate3).desired_width(60.0)).changed() {
                            rate_changed = Some(false);
                        }
                        ui.end_row();
                    });
                });
            }
        });
        ui.horizontal(|ui| {
            ui.label("Note");
            ui.add(TextEdit::multiline(&mut f.note).desired_width(520.0).desired_rows(2));
        });
        if let Some(e) = &w.sub_error {
            ui.colored_label(Color32::DARK_RED, e);
        }
        ui.horizontal(|ui| {
            delete = ui.add_enabled(v.can_delete, Button::new("Delete")).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    let r = if now1 {
        s.clock_event_now1(v, f)
    } else if now2 {
        s.clock_event_now2(v, f)
    } else if clear {
        s.clock_event_clear(v, f)
    } else if let Some(r2) = rate_changed {
        s.clock_event_rate_typed(v, f, r2)
    } else if changed {
        s.clock_event_typed(v, f)
    } else {
        Ok(())
    };
    if let Err(e) = r {
        w.sub_error = Some(e.0);
    }
    if delete {
        w.confirm_delete = true;
    }
    if cancel {
        w.clock = None;
        w.sub_error = None;
    } else if save {
        w.sub_error = None;
        match s.clock_event_save(v, f) {
            Ok(()) => {
                w.clock = None;
                let _ = s.time_card_fill_main(&mut w.view, true);
            }
            Err(e) => w.sub_error = Some(e.0),
        }
    }
}

/// FormTimeAdjustEdit.
fn show_adjust(s: &mut cd_core::Session, w: &mut TimeCardWindow, ctx: &egui::Context) {
    let Some((v, f)) = &mut w.adjust else { return };
    let (mut save, mut cancel, mut delete) = (false, false, false);
    let mut leave_click = false;
    egui::Modal::new(egui::Id::unique("time_adjust_edit")).show(ctx, |ui| {
        ui.set_min_width(440.0);
        ui.label(RichText::new("Edit Time Adjustment").strong().size(15.0));
        egui::Grid::new("ta_fields").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
            ui.label("Date/Time Entry");
            ui.add(TextEdit::singleline(&mut f.time_entry).desired_width(170.0));
            ui.end_row();
            ui.label("Entered by");
            ui.label(&v.user);
            ui.end_row();
            ui.label("");
            ui.horizontal(|ui| {
                ui.radio_value(&mut f.auto, true, "Automatically entered");
                ui.radio_value(&mut f.auto, false, "Manually entered");
            });
            ui.end_row();
            ui.label("Hours");
            ui.add(TextEdit::singleline(&mut f.hours).desired_width(80.0));
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut f.overtime, "Overtime Adjustment");
            ui.end_row();
            ui.label("");
            let mut leave = f.unpaid_leave;
            if ui.checkbox(&mut leave, "Protected Leave").clicked() {
                leave_click = true;
            }
            ui.end_row();
            ui.label("PTO Type");
            let name = v.pto_types.iter().find(|x| x.0 == f.pto_def).map_or("None".to_string(), |x| x.1.clone());
            egui::ComboBox::from_id_salt("ta_pto").width(170.0).selected_text(name).show_ui(ui, |ui| {
                ui.selectable_value(&mut f.pto_def, 0, "None");
                for (n, label) in &v.pto_types {
                    ui.selectable_value(&mut f.pto_def, *n, label);
                }
            });
            ui.end_row();
            ui.label("Note");
            ui.add(TextEdit::multiline(&mut f.note).desired_width(260.0).desired_rows(3));
            ui.end_row();
        });
        if let Some(e) = &w.sub_error {
            ui.colored_label(Color32::DARK_RED, e);
        }
        ui.horizontal(|ui| {
            delete = ui.button("Delete").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    if leave_click {
        // checkUnpaidProtectedLeave_Click: the change sticks only for the employee or with permission.
        match s.time_adjust_may_toggle_leave(v) {
            Ok(true) => f.unpaid_leave = !f.unpaid_leave,
            Ok(false) => {}
            Err(e) => w.sub_error = Some(e.0),
        }
    }
    let done = if delete {
        // 24.3 deletes an adjustment without asking.
        Some(s.time_adjust_delete(v))
    } else if save {
        Some(s.time_adjust_save(v, f))
    } else {
        None
    };
    match done {
        Some(Ok(())) => {
            w.adjust = None;
            w.sub_error = None;
            let _ = s.time_card_fill_main(&mut w.view, true);
        }
        Some(Err(e)) => w.sub_error = Some(e.0),
        None => {}
    }
    if cancel {
        w.adjust = None;
        w.sub_error = None;
    }
}

/// The time card Manage window (FormTimeCardManage).
pub(super) struct TimeManageWindow {
    pub periods: Vec<cd_model::PayPeriod>,
    pub period: usize,
    pub rows: Vec<cd_core::time_card::ManageRow>,
    pub selected: Vec<usize>,
    pub error: Option<String>,
    /// A question and what OK does: 0 daily calcs, 1 weekly calcs (for everyone), 2 clear manual, 3 clear auto.
    pub question: Option<(String, u8)>,
    pub notice: Option<String>,
    /// The folder Export writes to instead of asking (tests), and the last file written.
    pub export_dir: Option<std::path::PathBuf>,
    pub exported: Option<std::path::PathBuf>,
    /// Clinics on: the clinic box's choices and pick.
    pub clinics: Vec<(i64, String)>,
    pub clinic_sel: i64,
}

impl Main {
    pub(super) fn open_time_manage(&mut self) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        if let Err(e) = self.session.require(cd_model::EnumPermType::TimecardsEditAll) {
            self.manage_ui.message = Some(e.0);
            return Ok(());
        }
        match self.session.time_manage_periods() {
            Ok((periods, period)) => {
                let (clinics, clinic_sel) = self.session.time_manage_clinics().map_err(|e| e.0)?;
                let rows = self.session.time_manage_rows_for(&periods[period], clinic_sel).map_err(|e| e.0)?;
                self.time_manage = Some(Box::new(TimeManageWindow { periods, period, rows, selected: vec![], error: None, question: None, notice: None, export_dir: None, exported: None, clinics, clinic_sel }));
            }
            Err(e) => self.manage_ui.message = Some(e.0),
        }
        Ok(())
    }

    pub(super) fn show_time_manage(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.time_card.is_some() {
            return Ok(());
        }
        let Some(w) = &mut self.time_manage else { return Ok(()) };
        let s = &mut self.session;
        if let Some(n) = w.notice.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("tm_notice")).show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.label(&n);
                ok = ui.button("OK").clicked();
            });
            if ok {
                w.notice = None;
            }
            return Ok(());
        }
        let p = w.periods[w.period].clone();
        let picked = |w: &TimeManageWindow| -> Vec<i64> { w.selected.iter().filter_map(|i| w.rows.get(*i)).map(|r| r.employee_num).collect() };
        if let Some((q, what)) = w.question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("tm_q")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&q);
                ui.horizontal(|ui| {
                    let (y, n) = if what == 2 { ("Yes", "No") } else { ("OK", "Cancel") };
                    if ui.button(y).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(n).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                w.question = None;
                if a {
                    if what <= 1 && w.selected.is_empty() {
                        w.selected = (0..w.rows.len()).collect();
                    }
                    let emps = picked(w);
                    let r = match what {
                        0 | 1 => s.time_manage_calc(&p, &emps, what == 1).map(Some),
                        2 => s.time_manage_clear_manual(&p, &emps).map(|_| None),
                        _ => s.time_manage_clear_auto(&p, &emps).map(|_| None),
                    };
                    match r {
                        Ok(n) => w.notice = n,
                        Err(e) => w.error = Some(e.0),
                    }
                    match s.time_manage_rows_for(&p, w.clinic_sel) {
                        Ok(r) => w.rows = r,
                        Err(e) => w.error = Some(e.0),
                    }
                }
            }
            return Ok(());
        }
        let (mut close, mut left, mut right, mut daily, mut weekly, mut clear_manual, mut clear_auto) = (false, false, false, false, false, false, false);
        let (mut print_sel, mut print_all) = (false, false);
        let mut export: Option<u8> = None;
        let mut open: Option<usize> = None;
        let mut clinic_changed = false;
        egui::Modal::new(egui::Id::unique("time_manage")).show(ctx, |ui| {
            ui.set_min_width(900.0);
            ui.label(RichText::new("Manage Time Cards").strong().size(15.0));
            ui.horizontal(|ui| {
                left = ui.button("<").clicked();
                ui.label(format!("Pay Period  {}  to  {}", cd_core::format::short_date_raw(p.date_start), cd_core::format::short_date_raw(p.date_stop)));
                if chrono::Datelike::year(&p.date_paycheck) > 1880 {
                    ui.label(format!("   Paycheck Date  {}", cd_core::format::short_date_raw(p.date_paycheck)));
                }
                right = ui.button(">").clicked();
                if !w.clinics.is_empty() {
                    ui.label("   Clinic");
                    let name = w.clinics.iter().find(|c| c.0 == w.clinic_sel).map(|c| c.1.clone()).unwrap_or_default();
                    let before = w.clinic_sel;
                    egui::ComboBox::from_id_salt("tm_clinic").selected_text(name).show_ui(ui, |ui| {
                        for (n, a) in w.clinics.clone() {
                            ui.selectable_value(&mut w.clinic_sel, n, a);
                        }
                    });
                    clinic_changed = w.clinic_sel != before;
                }
            });
            let cols = [("Employee", 140.0), ("Total Hrs", 65.0), ("Rate1", 60.0), ("Rate1 OT", 65.0), ("Rate2", 60.0), ("Rate2 OT", 65.0), ("Rate3", 60.0), ("Rate3 OT", 65.0), ("PTO", 55.0), ("PL Hrs", 60.0), ("Notes", 200.0)];
            let mut g = cd_core::grid::Grid::new("Employees", &cols);
            for r in &w.rows {
                g.add(cd_core::grid::cells(r.cells.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(880.0, 420.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let sel = w.selected.clone();
            let r = widgets::grid_with(&mut child, "tm_grid", &g, |i| sel.contains(&i));
            if let Some(i) = r.clicked {
                let add = ui.input(|x| x.modifiers.command || x.modifiers.shift);
                if add {
                    if let Some(k) = w.selected.iter().position(|x| *x == i) {
                        w.selected.remove(k);
                    } else {
                        w.selected.push(i);
                    }
                } else {
                    w.selected = vec![i];
                }
            }
            open = r.double_clicked;
            if let Some(e) = &w.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                daily = ui.button("Daily Calcs").clicked();
                weekly = ui.button("Weekly Calcs").clicked();
                clear_manual = ui.button("Clear Manual").clicked();
                clear_auto = ui.button("Clear Auto").clicked();
                print_sel = ui.button("Print Selected").clicked();
                print_all = ui.button("Print All").clicked();
                ui.menu_button("Export", |ui| {
                    if ui.button("Export Grid").clicked() {
                        export = Some(0);
                        ui.close();
                    }
                    if ui.button("Export ADP").clicked() {
                        export = Some(1);
                        ui.close();
                    }
                    ui.add_enabled(false, Button::new("Export ADP Run")).on_disabled_hover_text("Not built yet in this program.");
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        w.error = w.error.take().filter(|_| !(left || right));
        if clinic_changed {
            match s.time_manage_rows_for(&p, w.clinic_sel) {
                Ok(r) => w.rows = r,
                Err(e) => w.error = Some(e.0),
            }
            w.selected.clear();
        }
        if left || right {
            if left && w.period > 0 {
                w.period -= 1;
            }
            if right && w.period + 1 < w.periods.len() {
                w.period += 1;
            }
            let p = w.periods[w.period].clone();
            match s.time_manage_rows_for(&p, w.clinic_sel) {
                Ok(r) => w.rows = r,
                Err(e) => w.error = Some(e.0),
            }
            w.selected.clear();
        }
        if daily || weekly {
            if w.selected.is_empty() {
                w.question = Some(("No employees selected. Would you like to run calculations for all employees?".into(), if daily { 0 } else { 1 }));
            } else {
                let emps = picked(w);
                match s.time_manage_calc(&p, &emps, weekly) {
                    Ok(n) => w.notice = Some(n),
                    Err(e) => w.error = Some(e.0),
                }
                if let Ok(r) = s.time_manage_rows_for(&p, w.clinic_sel) {
                    w.rows = r;
                }
            }
        }
        if print_sel || print_all {
            // butPrintSelected_Click / butPrintAll_Click: one page per employee, "Employee time cards printed".
            let emps: Vec<i64> = if print_all { w.rows.iter().map(|r| r.employee_num).collect() } else { w.selected.iter().filter_map(|i| w.rows.get(*i)).map(|r| r.employee_num).collect() };
            if emps.is_empty() {
                w.notice = Some(if print_all { "No time cards to print.".into() } else { "No employees selected, please select one or more employees or click 'Print All' to print all employees.".into() });
            } else if let Err(e) = print_time_cards(s, &emps, w.period) {
                w.error = Some(e);
            }
        }
        if let Some(kind) = export {
            // butExportGrid_Click / butExportADP_Click: a folder, then the file and 24.3's messages.
            let folder = match w.export_dir.clone() {
                Some(d) => Some(d),
                None => rfd::FileDialog::new().pick_folder(),
            };
            if let Some(dir) = folder {
                let pref = |s: &mut cd_core::Session, n: &str| s.db.pref(n).ok().flatten().unwrap_or_default();
                let (name, text, mut msgs) = if kind == 0 {
                    let decimal = pref(s, "TimeCardsUseDecimalInsteadOfColon") == "1";
                    let seconds = pref(s, "TimeCardShowSeconds") == "1";
                    let name = format!("ODPayroll{}.TXT", chrono::Local::now().format("%Y%m%d_%I%M%S"));
                    (name, cd_core::time_card::time_manage_export_grid(&w.rows, decimal, seconds), vec![])
                } else {
                    let pto_visible = s.db.rows("SELECT COUNT(*) FROM definition WHERE Category = ? AND IsHidden = 0", (cd_model::DefCat::TimeCardAdjTypes.0,)).map(|r| r[0][0].as_i64() > 0).unwrap_or(false);
                    let co = pref(s, "ADPCompanyCode");
                    let include_name = pref(s, "TimeCardADPExportIncludesName") == "1";
                    let emps: std::collections::HashMap<i64, cd_model::Employee> = s.db.select::<cd_model::Employee>("", ()).unwrap_or_default().into_iter().map(|e| (e.employee_num, e)).collect();
                    let names = |n: i64| emps.get(&n).map(|e| format!("{} {} {}", e.f_name, e.middle_i, e.l_name)).unwrap_or_else(|| "  ".into());
                    let (text, errors, warnings) = cd_core::time_card::time_manage_export_adp(&w.rows, &co, p.date_stop, include_name, pto_visible, &names);
                    let co3 = format!("{co:_<3}");
                    let suffix = cd_core::time_card::adp_file_suffix(&dir, &format!("EPI{co3}"));
                    let mut msgs = vec![];
                    if !errors.is_empty() {
                        msgs.push(format!("The following errors will prevent ADP from properly processing this export:\r\n{errors}"));
                    }
                    if !warnings.is_empty() {
                        msgs.push(format!("The following warnings were detected:\r\n{warnings}"));
                    }
                    (format!("EPI{co3}{suffix}.CSV"), text, msgs)
                };
                let path = dir.join(&name);
                match std::fs::write(&path, text) {
                    Ok(()) => {
                        msgs.push(format!("File created : {}", path.display()));
                        w.exported = Some(path);
                    }
                    Err(e) => msgs = vec![format!("File not created:\r\n{e}")],
                }
                w.notice = Some(msgs.join("\r\n\r\n"));
            }
        }
        if clear_manual {
            w.question = Some(("This cannot be undone. Would you like to continue?".into(), 2));
        }
        if clear_auto {
            w.question = Some(("This cannot be undone, but you can run the Calc buttons again later.  Would you like to continue?".into(), 3));
        }
        let period = w.period;
        let open_emp = open.and_then(|i| w.rows.get(i)).map(|r| r.employee_num);
        let emp_nums: Vec<i64> = w.rows.iter().map(|r| r.employee_num).collect();
        if close {
            self.time_manage = None;
        }
        if let Some(emp) = open_emp {
            match self.session.time_card_open_at(emp, period) {
                Ok(view) => {
                    let browse: Vec<cd_model::Employee> = emp_nums.iter().filter_map(|n| self.session.db.select_one::<cd_model::Employee>(*n).ok().flatten()).collect();
                    let can_browse = self.session.time_card_can_browse();
                    self.time_card = Some(Box::new(TimeCardWindow { view, selected: None, error: None, clock: None, adjust: None, sub_error: None, confirm_delete: false, browse, by_last: true, can_browse }));
                }
                Err(e) => {
                    if let Some(w) = &mut self.time_manage {
                        w.error = Some(e.0);
                    }
                }
            }
        }
        Ok(())
    }
}

/// FormTimeCard's Print: the pages on the default printer, with the Printing log entry.
pub(super) fn print_time_card(s: &mut cd_core::Session, v: &TimeCardView) -> Result<(), String> {
    super::printing::check()?;
    let clinics = s.db.pref("EasyNoClinics").ok().flatten().as_deref() == Some("0");
    let doc = cd_core::time_card_print::time_card_print_doc(v, clinics);
    let title = cd_core::time_card_print::time_card_print_title(v);
    let target = s.print_target(0, &super::printing::installed()).map_err(|e| e.0)?;
    let paper = super::printing::Paper { size: None, landscape: false };
    let text = title.clone();
    let mut log = || s.print_log(0, &text).map_err(|e| e.0);
    super::printing::print(&doc, &title, 1, &target, paper, &mut log)?;
    Ok(())
}

/// The time card Manage window's Print Selected and Print All.
pub(super) fn print_time_cards(s: &mut cd_core::Session, emps: &[i64], period: usize) -> Result<(), String> {
    super::printing::check()?;
    let doc = s.time_cards_print_doc(emps, period).map_err(|e| e.0)?;
    let title = "Employee time cards printed".to_string();
    let target = s.print_target(0, &super::printing::installed()).map_err(|e| e.0)?;
    let paper = super::printing::Paper { size: None, landscape: false };
    let text = title.clone();
    let mut log = || s.print_log(0, &text).map_err(|e| e.0);
    super::printing::print(&doc, &title, 1, &target, paper, &mut log)?;
    Ok(())
}
