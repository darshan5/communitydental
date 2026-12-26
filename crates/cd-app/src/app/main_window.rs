//! The main window's everyday pieces: the Select Patient drop-down, the E-mail, Tasks, Label and Popups toolbar
//! buttons, the popups shown when a patient is selected (FormPopupDisplay), the Popups window (FormPopupsForFam,
//! FrmPopupEdit, FrmPopupAudit) and the Alerts menu with its window (FormAlerts).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{Cell, Grid};
use cd_core::main_window::*;
use cd_model::*;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};
use std::collections::VecDeque;
use std::time::Instant;

/// FormPopupDisplay: the popup, the text as typed, and "Save changes to note?" being asked.
pub(super) struct DisplayWin {
    pub(super) show: PopupShow,
    pub(super) text: String,
    pub(super) ask: bool,
}

/// FrmPopupEdit.
pub(super) struct EditWin {
    pub(super) e: PopupEdit,
    pub(super) error: Option<String>,
    /// Opened from the audit trail (an archive: read only).
    pub(super) from_audit: bool,
}

/// FrmPopupAudit.
pub(super) struct AuditWin {
    pub(super) popup: Popup,
    pub(super) rows: Vec<AuditRow>,
    pub(super) sel: Option<usize>,
}

/// FormPopupsForFam.
pub(super) struct FamWin {
    pub(super) pat: Patient,
    pub(super) deleted: bool,
    pub(super) rows: Vec<PopupRow>,
    pub(super) sel: Option<usize>,
    pub(super) edit: Option<EditWin>,
    pub(super) audit: Option<AuditWin>,
    pub(super) notice: Option<String>,
}

/// FormAlerts.
#[derive(Default)]
pub(super) struct AlertsWin {
    pub(super) sel: Vec<usize>,
    pub(super) ask_delete: Option<String>,
    pub(super) details: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) history: PatHistory,
    pub(super) events: PopupEvents,
    /// The popups still to show for the patient just selected, and the one showing.
    pub(super) queue: VecDeque<PopupShow>,
    pub(super) display: Option<DisplayWin>,
    pub(super) fam: Option<FamWin>,
    pub(super) alerts: Alerts,
    alerts_read: Option<Instant>,
    pub(super) alerts_win: Option<AlertsWin>,
    pub(super) counts: TaskCounts,
    counts_read: Option<Instant>,
    /// The tick looks at its timers once a second (the settings are read from the database each time).
    ticked: Option<Instant>,
    /// The drop-down's items, read when the menu opened.
    menu: Option<(i64, Vec<PatMenuItem>)>,
    email_menu: Option<(i64, Vec<(i64, String, String)>)>,
    label_menu: Option<(i64, Vec<LabelItem>)>,
    pub(super) compose: Option<Box<super::email::ComposeState>>,
    pub(super) notice: Option<String>,
}

const POPUP_COLUMNS: [(&str, f32); 5] = [("Patient", 120.0), ("Level", 80.0), ("Disabled", 60.0), ("Last Viewed", 80.0), ("Popup Message", 120.0)];
const POPUP_COLUMNS_DEL: [(&str, f32); 6] = [("Patient", 120.0), ("Level", 80.0), ("Disabled", 60.0), ("Last Viewed", 80.0), ("Deleted", 60.0), ("Popup Message", 120.0)];
const AUDIT_COLUMNS: [(&str, f32); 5] = [("Create Date", 140.0), ("Edit Date", 140.0), ("Level", 80.0), ("Disabled", 60.0), ("Popup Message", 100.0)];
const ALERT_COLUMNS: [(&str, f32); 3] = [("Alert #", 45.0), ("Read", 45.0), ("Description", 300.0)];

impl Main {
    /// FillPatientButton for a patient just selected: the drop-down's history, and the patient's popups not put off.
    pub(super) fn main_patient_selected(&mut self, p: &Patient) -> bool {
        let changed = self.main_win.history.add(p);
        if changed {
            let st = &mut self.main_win;
            if let Ok(list) = self.session.popups_to_show(&mut st.events, p) {
                st.queue = list.into();
            }
        }
        changed
    }

    /// The Select Patient button with its drop-down of the last five patients and the family.
    pub(super) fn main_select_patient_button(&mut self, ui: &mut egui::Ui, busy: bool) {
        if ui.add_enabled(!busy, Button::new("Select Patient")).on_disabled_hover_text(super::FINISH_FIRST).clicked() {
            self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
        }
        let cur = self.patient.as_ref().map_or(0, |p| p.pat_num);
        let mut picked: Option<i64> = None;
        ui.add_enabled_ui(!busy, |ui| {
            let r = ui.menu_button("v", |ui| {
                // menuPatient_Popup: read again each time the menu opens.
                if self.main_win.menu.as_ref().is_none_or(|m| m.0 != cur) {
                    let fam = self.session.main_family(cur).unwrap_or_default();
                    self.main_win.menu = Some((cur, self.main_win.history.menu(cur, &fam)));
                }
                let items = self.main_win.menu.as_ref().map(|m| m.1.clone()).unwrap_or_default();
                if items.is_empty() {
                    ui.weak("(none)");
                }
                for it in items {
                    match it {
                        PatMenuItem::Pat(n, name) => {
                            if ui.button(name).clicked() {
                                picked = Some(n);
                                ui.close();
                            }
                        }
                        PatMenuItem::Separator => {
                            ui.separator();
                        }
                        PatMenuItem::Family => {
                            ui.label("FAMILY");
                        }
                    }
                }
            });
            if r.inner.is_none() {
                self.main_win.menu = None;
            }
        });
        if let Some(n) = picked {
            if let Err(e) = self.select_patient_num(n) {
                self.info = Some(e);
            }
        }
    }

    /// The E-mail button (toolButEmail_Click) with its menu of the patient's referrals (menuEmail_Popup).
    pub(super) fn main_email_button(&mut self, ui: &mut egui::Ui, busy: bool) {
        let cur = self.patient.as_ref().map_or(0, |p| p.pat_num);
        let enabled = !busy && cur != 0;
        if ui.add_enabled(enabled, Button::new("E-mail")).on_hover_text("Send E-mail").clicked() {
            match self.session.email_for_patient(cur) {
                Ok(c) => self.main_win.compose = Some(Box::new(super::email::ComposeState::open(c))),
                Err(e) => self.main_win.notice = Some(e.0),
            }
        }
        let mut picked: Option<i64> = None;
        ui.add_enabled_ui(enabled, |ui| {
            let r = ui.menu_button("v", |ui| {
                if self.main_win.email_menu.as_ref().is_none_or(|m| m.0 != cur) {
                    self.main_win.email_menu = Some((cur, self.session.email_referral_menu(cur).unwrap_or_default()));
                }
                ui.label("Referrals:");
                for (num, text, _) in self.main_win.email_menu.as_ref().map(|m| m.1.clone()).unwrap_or_default() {
                    if ui.button(text).clicked() {
                        picked = Some(num);
                        ui.close();
                    }
                }
            });
            if r.inner.is_none() {
                self.main_win.email_menu = None;
            }
        });
        if let Some(r) = picked {
            match self.session.email_for_referral(cur, r) {
                Ok(Some(c)) => self.main_win.compose = Some(Box::new(super::email::ComposeState::open(c))),
                Ok(None) => {}
                Err(e) => self.main_win.notice = Some(e.0),
            }
        }
    }

    /// The Tasks button: FormTaskListSelect for a new task on the patient; its menu opens the Tasks window on the
    /// "for [User]" or Reminders tab; the number of new tasks shows beside it (RefreshTasksNotification).
    pub(super) fn main_tasks_button(&mut self, ui: &mut egui::Ui, busy: bool) {
        if ui.add_enabled(!busy, Button::new("Tasks")).on_hover_text("Open Tasks").clicked() {
            let cur = self.patient.as_ref().map_or(0, |p| p.pat_num);
            if let Err(e) = self.appt_task_start_patient(cur) {
                self.info = Some(e);
            }
        }
        let note = self.main_win.counts.notification();
        if !note.is_empty() {
            ui.label(RichText::new(note).color(Color32::WHITE).background_color(super::RED).strong());
        }
        let mut tab: Option<cd_core::tasks::TaskTab> = None;
        ui.add_enabled_ui(!busy, |ui| {
            ui.menu_button("v", |ui| {
                let c = self.main_win.counts.clone();
                let mut for_user = format!("for {}", self.session.user.user_name);
                if c.normal > 0 {
                    for_user += &format!(" ({})", c.normal);
                }
                if ui.button(for_user).clicked() {
                    tab = Some(cd_core::tasks::TaskTab::ForUser);
                    ui.close();
                }
                if !c.repeating {
                    let mut rem = "Reminders".to_string();
                    if c.reminders > 0 {
                        rem += &format!(" ({})", c.reminders);
                    }
                    if ui.button(rem).clicked() {
                        tab = Some(cd_core::tasks::TaskTab::Reminders);
                        ui.close();
                    }
                }
            });
        });
        if let Some(t) = tab {
            let r = self.open_tasks().and_then(|()| {
                let st = self.tasks.as_mut().ok_or_else(|| String::from("The Tasks window didn't open."))?;
                self.session.tasks_tab(&mut st.view, t).map_err(|e| e.0)
            });
            if let Err(e) = r {
                self.info = Some(e);
            }
        }
    }

    /// The Label button (LabelSingle.PrintPat) and its menu (menuLabel_Popup / menuLabel_Click).
    pub(super) fn main_label_button(&mut self, ui: &mut egui::Ui, busy: bool) {
        let cur = self.patient.as_ref().map_or(0, |p| p.pat_num);
        let enabled = !busy && cur != 0;
        let mut print: Option<Option<LabelItem>> = None;
        if ui.add_enabled(enabled, Button::new("Label")).on_hover_text("Print Label").clicked() {
            print = Some(None);
        }
        ui.add_enabled_ui(enabled, |ui| {
            let r = ui.menu_button("v", |ui| {
                if self.main_win.label_menu.as_ref().is_none_or(|m| m.0 != cur) {
                    self.main_win.label_menu = Some((cur, self.session.label_menu(cur).unwrap_or_default()));
                }
                for it in self.main_win.label_menu.as_ref().map(|m| m.1.clone()).unwrap_or_default() {
                    let text = match &it {
                        LabelItem::Internal(_, t) => t.to_string(),
                        LabelItem::Custom(_, t) | LabelItem::Carrier(_, t) | LabelItem::Referral(_, t) => t.clone(),
                        LabelItem::Separator => {
                            ui.separator();
                            continue;
                        }
                        LabelItem::ReferralsHeading => {
                            ui.label("Referrals:");
                            continue;
                        }
                    };
                    if ui.button(text).clicked() {
                        print = Some(Some(it.clone()));
                        ui.close();
                    }
                }
            });
            if r.inner.is_none() {
                self.main_win.label_menu = None;
            }
        });
        if let Some(choice) = print {
            let s = &mut self.session;
            let filled = match &choice {
                None => s.label_default(cur).map(Some),
                Some(it) => s.label_sheet(it, cur),
            };
            match filled {
                Ok(Some(f)) => {
                    let sit = cd_core::sheets_print::print_situation(f.sheet.sheet_type, false);
                    let title = cd_core::Session::sheet_print_text(&f.sheet);
                    if let Err(e) = super::sheets_fill::print_sheets(s, std::slice::from_ref(&f), sit, &title, f.sheet.pat_num) {
                        self.main_win.notice = Some(e);
                    }
                }
                Ok(None) => {}
                Err(e) => self.main_win.notice = Some(e.0),
            }
        }
    }

    /// The Popups button: FormPopupsForFam for the patient.
    pub(super) fn main_popups_button(&mut self, ui: &mut egui::Ui, busy: bool) {
        let enabled = !busy && self.patient.is_some();
        if ui.add_enabled(enabled, Button::new("Popups")).on_hover_text("Edit popups for this patient").clicked() {
            let pat_num = self.patient.as_ref().map_or(0, |p| p.pat_num);
            if let Err(e) = self.main_popups_open(pat_num) {
                self.info = Some(e);
            }
        }
    }

    pub(super) fn main_popups_open(&mut self, pat_num: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let pat = self.session.db.select_one::<Patient>(pat_num).map_err(|e| e.to_string())?.ok_or("The patient no longer exists.")?;
        let rows = self.session.popups_family_rows(&pat, false, &self.main_win.events).map_err(|e| e.0)?;
        self.main_win.fam = Some(FamWin { pat, deleted: false, rows, sel: None, edit: None, audit: None, notice: None });
        Ok(())
    }

    /// The Alerts menu item: "Alerts (n)", red while some are unread; clicking opens FormAlerts.
    pub(super) fn main_alerts_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        let (text, red) = self.main_win.alerts.menu_text();
        let label = if red { RichText::new(text).color(super::RED) } else { RichText::new(text) };
        if ui.add_enabled(!busy, Button::new(label).frame(false)).clicked() {
            self.main_alerts_check();
            self.main_win.alerts_win = Some(AlertsWin::default());
        }
    }

    /// CheckAlerts.
    pub(super) fn main_alerts_check(&mut self) {
        let clinic = cd_core::clinics::current();
        if let Ok(a) = self.session.alerts_for_user(clinic) {
            self.main_win.alerts = a;
        }
        self.main_win.alerts_read = Some(Instant::now());
    }

    /// Each frame: the alerts every AlertCheckFrequencySeconds (none when 0, after the first check) and the Tasks
    /// button's counts at the signal interval.
    pub(super) fn main_window_tick(&mut self) {
        if self.main_win.ticked.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1)) {
            return;
        }
        self.main_win.ticked = Some(Instant::now());
        let st = &self.main_win;
        let alert_secs = self.session.db.pref("AlertCheckFrequencySeconds").ok().flatten().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
        let due = match st.alerts_read {
            None => true,
            Some(t) => alert_secs != 0 && t.elapsed() >= std::time::Duration::from_secs(alert_secs),
        };
        if due {
            self.main_alerts_check();
        }
        let sig_secs = self.session.db.pref("ProcessSigsIntervalInSecs").ok().flatten().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0).max(1);
        if self.main_win.counts_read.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(sig_secs)) {
            if let Ok(c) = self.session.task_counts(&self.reminders) {
                self.main_win.counts = c;
            }
            self.main_win.counts_read = Some(Instant::now());
        }
    }

    /// The windows: the popup on show, the Popups window, Alerts, the e-mail being written, notices.
    pub(super) fn main_window_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        self.main_window_tick();
        if let Some(msg) = self.main_win.notice.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("main_win_notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&msg);
                ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
            });
            if ok {
                self.main_win.notice = None;
            }
            return Ok(());
        }
        if let Some(cs) = self.main_win.compose.as_mut() {
            if super::email::show_compose(ctx, &mut self.session, cs).is_some() {
                self.main_win.compose = None;
            }
        }
        self.main_popup_display_show(ctx);
        self.main_fam_show(ctx);
        self.main_alerts_show(ctx)?;
        Ok(())
    }

    /// FormPopupDisplay, one popup at a time.
    fn main_popup_display_show(&mut self, ctx: &egui::Context) {
        let st = &mut self.main_win;
        if st.display.is_none() {
            if let Some(show) = st.queue.pop_front() {
                st.display = Some(DisplayWin { text: show.text.clone(), show, ask: false });
            }
        }
        let Some(w) = st.display.as_mut() else { return };
        if w.ask {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("popup_display_ask")).show(ctx, |ui| {
                ui.label("Save changes to note?");
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                let (show, text) = (w.show.clone(), w.text.clone());
                st.display = None;
                match self.session.popup_display_save(&show, &text, a) {
                    Ok(m) if m > 0 => st.events.put_off(show.popup.popup_num, m),
                    Ok(_) => {}
                    Err(e) => st.notice = Some(e.0),
                }
            }
            return;
        }
        let mut open = true;
        let mut save = false;
        egui::Window::new("Popup").id(egui::Id::unique("popup_display")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.add_enabled_ui(true, |ui| {
                ui.add(TextEdit::multiline(&mut w.text).desired_rows(8).desired_width(410.0).interactive(w.show.editable));
            });
            egui::Grid::new("popup_display_info").num_columns(2).show(ui, |ui| {
                ui.label("User");
                ui.label(&w.show.user);
                ui.end_row();
                ui.label("Date Created");
                ui.label(&w.show.created);
                ui.end_row();
                ui.label("Last Edited");
                ui.label(&w.show.edited);
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if save {
            if w.show.popup.description.replace('\r', "") != w.text.replace('\r', "") {
                w.ask = true;
            } else {
                // Unchanged: put off for 10 minutes on this workstation.
                let num = w.show.popup.popup_num;
                st.display = None;
                st.events.put_off(num, 10);
            }
            return;
        }
        if !open {
            // Closed without Save: shows again next time the patient is selected.
            st.display = None;
        }
    }

    /// FormPopupsForFam with FrmPopupEdit and FrmPopupAudit over it.
    fn main_fam_show(&mut self, ctx: &egui::Context) {
        let Some(f) = self.main_win.fam.as_mut() else { return };
        let s = &mut self.session;
        if let Some(msg) = f.notice.clone() {
            egui::Modal::new(egui::Id::unique("popups_fam_notice")).show(ctx, |ui| {
                ui.label(&msg);
                if ui.button("OK").clicked() {
                    f.notice = None;
                }
            });
            return;
        }
        // FrmPopupEdit (over the audit trail when opened from it).
        if f.edit.is_some() {
            let w = f.edit.as_mut().unwrap();
            let mut open = true;
            let (mut ok, mut delete, mut audit, mut now) = (false, false, false, false);
            egui::Window::new("Edit Popup").id(egui::Id::unique("popup_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.set_width(460.0);
                let ed = w.e.editable;
                egui::Grid::new("popup_edit_grid").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    ui.label("Patient");
                    ui.label(&w.e.patient);
                    ui.end_row();
                    ui.label("Level");
                    ui.add_enabled_ui(ed, |ui| {
                        egui::ComboBox::from_id_salt("popup_level").selected_text(w.e.levels.get(w.e.level).copied().unwrap_or("")).show_ui(ui, |ui| {
                            for (i, l) in w.e.levels.clone().iter().enumerate() {
                                ui.selectable_value(&mut w.e.level, i, *l);
                            }
                        });
                    });
                    ui.end_row();
                    ui.label("User");
                    ui.label(&w.e.user);
                    ui.end_row();
                    ui.label("Date Created");
                    ui.label(&w.e.created);
                    ui.end_row();
                    ui.label("Date Edited");
                    ui.label(&w.e.edited);
                    ui.end_row();
                    ui.label("Date Time Disabled");
                    ui.horizontal(|ui| {
                        ui.add_enabled(ed, TextEdit::singleline(&mut w.e.disabled_text).desired_width(160.0));
                        now = ui.add_enabled(ed, Button::new("Now")).clicked();
                    });
                    ui.end_row();
                });
                ui.label("Popup Message");
                ui.add(TextEdit::multiline(&mut w.e.description).desired_rows(6).desired_width(450.0).interactive(ed));
                if w.e.no_perms {
                    ui.colored_label(super::RED, "Some fields disabled due to lack of Edit Popup permission.");
                }
                if let Some(e) = &w.error {
                    ui.colored_label(super::RED, e);
                }
                ui.horizontal(|ui| {
                    if w.e.audit_visible {
                        audit = ui.button("Audit Trail").clicked();
                    }
                    delete = ui.add_enabled(ed, Button::new("Delete")).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ok = ui.add_enabled(ed, Button::new(RichText::new("OK").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if now {
                w.e.disabled_text = chrono::Local::now().naive_local().format("%m/%d/%Y %H:%M:%S").to_string();
            }
            let mut done = false;
            if ok {
                match s.popup_edit_save(&w.e) {
                    Ok(()) => done = true,
                    Err(e) => w.error = Some(e.0),
                }
            }
            if delete {
                match s.popup_edit_delete(&w.e) {
                    Ok(()) => done = true,
                    Err(e) => w.error = Some(e.0),
                }
            }
            if audit {
                let popup = w.e.popup.clone();
                match s.popup_audit_rows(&popup) {
                    Ok(rows) => f.audit = Some(AuditWin { popup, rows, sel: None }),
                    Err(e) => w.error = Some(e.0),
                }
            }
            let from_audit = f.edit.as_ref().is_some_and(|w| w.from_audit);
            if done || !open {
                f.edit = None;
                if done && !from_audit {
                    match s.popups_family_rows(&f.pat, f.deleted, &self.main_win.events) {
                        Ok(r) => f.rows = r,
                        Err(e) => f.notice = Some(e.0),
                    }
                }
            }
            if f.audit.is_none() || from_audit {
                return;
            }
        }
        if f.audit.is_some() && f.edit.as_ref().is_none_or(|w| !w.from_audit) {
            let a = f.audit.as_mut().unwrap();
            let mut open = true;
            let mut close = false;
            let mut opened: Option<usize> = None;
            egui::Window::new("Popup Audit").id(egui::Id::unique("popup_audit")).collapsible(false).default_size([560.0, 320.0]).open(&mut open).show(ctx, |ui| {
                let mut g = Grid::new("", &AUDIT_COLUMNS);
                for r in &a.rows {
                    g.add(r.cells.iter().cloned().map(Cell::from).collect());
                }
                let r = widgets::grid_with_room(ui, "popup_audit_grid", &g, 40.0, 320.0, |i| a.sel == Some(i));
                if let Some(i) = r.clicked {
                    a.sel = Some(i);
                }
                opened = r.double_clicked;
                close = ui.button("Close").clicked();
            });
            open &= !close;
            if let Some(i) = opened {
                let row = a.rows[i].clone();
                match s.popup_edit_open(row.popup.clone(), false, Some((&a.popup, row.last_edit))) {
                    Ok(e) => f.edit = Some(EditWin { e, error: None, from_audit: true }),
                    Err(e) => f.notice = Some(e.0),
                }
            }
            if !open {
                f.audit = None;
            }
            return;
        }
        let mut open = true;
        let (mut add, mut refill, mut close) = (false, false, false);
        let mut opened: Option<usize> = None;
        egui::Window::new("Popups").id(egui::Id::unique("popups_fam")).collapsible(false).default_size([620.0, 380.0]).open(&mut open).show(ctx, |ui| {
            let del = f.deleted;
            let mut g = if del { Grid::new("", &POPUP_COLUMNS_DEL) } else { Grid::new("", &POPUP_COLUMNS) };
            for r in &f.rows {
                let mut cells = vec![r.patient.clone(), r.level.clone(), r.disabled.clone(), r.last_viewed.clone()];
                if del {
                    cells.push(r.deleted.clone());
                }
                cells.push(r.message.clone());
                g.add(cells.into_iter().map(Cell::from).collect());
            }
            let r = widgets::grid_with_room(ui, "popups_fam_grid", &g, 44.0, 360.0, |i| f.sel == Some(i));
            if let Some(i) = r.clicked {
                f.sel = Some(i);
            }
            opened = r.double_clicked;
            ui.horizontal(|ui| {
                refill = ui.checkbox(&mut f.deleted, "Show Deleted").changed();
                add = ui.button("Add").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button("Close").clicked();
                });
            });
        });
        open &= !close;
        if refill {
            match s.popups_family_rows(&f.pat, f.deleted, &self.main_win.events) {
                Ok(r) => f.rows = r,
                Err(e) => f.notice = Some(e.0),
            }
            f.sel = None;
        }
        if let Some(i) = opened {
            let p = f.rows[i].popup.clone();
            if p.popup_level.0 == POPUP_LEVEL_AUTOMATION {
                f.notice = Some("To edit automations go to Setup | Automation".into());
            } else {
                match s.popup_edit_open(p, false, None) {
                    Ok(e) => f.edit = Some(EditWin { e, error: None, from_audit: false }),
                    Err(e) => f.notice = Some(e.0),
                }
            }
        }
        if add {
            let p = Popup { pat_num: f.pat.pat_num, popup_level: EnumPopupLevel::Patient, ..Default::default() };
            match s.popup_edit_open(p, true, None) {
                Ok(e) => f.edit = Some(EditWin { e, error: None, from_audit: false }),
                Err(e) => f.notice = Some(e.0),
            }
        }
        if !open {
            self.main_win.fam = None;
        }
    }

    /// FormAlerts: the grid; Mark Read, Open, View Details and Delete for one row, Acknowledge for several.
    fn main_alerts_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = self.main_win.alerts_win.as_mut() else { return Ok(()) };
        if let Some(d) = w.details.clone() {
            egui::Modal::new(egui::Id::unique("alert_details")).show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.add(TextEdit::multiline(&mut d.as_str()).desired_width(470.0).desired_rows(6));
                if ui.button("OK").clicked() {
                    w.details = None;
                }
            });
            return Ok(());
        }
        if let Some(q) = w.ask_delete.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("alert_delete_q")).show(ctx, |ui| {
                ui.set_max_width(420.0);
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
            if let Some(a) = answer {
                w.ask_delete = None;
                if a {
                    let sel = w.sel.clone();
                    w.sel.clear();
                    let alerts = self.main_win.alerts.clone();
                    // Delete the deletable ones, mark the others read (one row: Delete).
                    for i in sel {
                        let Some(it) = alerts.items.get(i) else { continue };
                        if it.item.actions.0 & ACTION_DELETE != 0 {
                            self.session.alerts_delete(&it.nums).map_err(|e| e.0)?;
                        } else {
                            self.session.alerts_mark_read(&alerts, &it.nums).map_err(|e| e.0)?;
                        }
                    }
                    self.main_alerts_check();
                }
            }
            return Ok(());
        }
        let alerts = self.main_win.alerts.clone();
        let one = if w.sel.len() == 1 { alerts.items.get(w.sel[0]).cloned() } else { None };
        let acts = one.as_ref().map_or(0, |a| a.item.actions.0);
        let mut open = true;
        let (mut mark, mut open_form, mut view, mut delete, mut ack) = (false, false, false, false, false);
        egui::Window::new("Alerts").id(egui::Id::unique("alerts_win")).collapsible(false).default_size([620.0, 380.0]).open(&mut open).show(ctx, |ui| {
            let mut g = Grid::new("", &ALERT_COLUMNS);
            for row in alerts.grid() {
                g.add(row.into_iter().map(Cell::from).collect());
            }
            let r = widgets::grid_with_room(ui, "alerts_grid", &g, 70.0, 360.0, |i| w.sel.contains(&i));
            if let Some(i) = r.clicked {
                if ui.input(|i| i.modifiers.command) {
                    if let Some(p) = w.sel.iter().position(|x| *x == i) {
                        w.sel.remove(p);
                    } else {
                        w.sel.push(i);
                    }
                } else {
                    w.sel = vec![i];
                }
            }
            let label = if acts & ACTION_OPEN_FORM != 0 { format!("Window to open: {}", form_type_name(one.as_ref().unwrap().item.form_to_open.0)) } else { String::new() };
            ui.label(label);
            ui.horizontal(|ui| {
                mark = ui.add_enabled(acts & ACTION_MARK_READ != 0, Button::new("Mark Read")).clicked();
                open_form = ui.add_enabled(acts & ACTION_OPEN_FORM != 0, Button::new("Open")).clicked();
                view = ui.add_enabled(acts & ACTION_SHOW_VALUE != 0, Button::new("View Details")).clicked();
                delete = ui.add_enabled(acts & ACTION_DELETE != 0, Button::new("Delete")).clicked();
                ack = ui.add_enabled(w.sel.len() > 1, Button::new("Acknowledge")).on_hover_text("(Delete or Mark Read)").clicked();
            });
        });
        if !open {
            self.main_win.alerts_win = None;
            return Ok(());
        }
        if let Some(a) = &one {
            if mark {
                self.session.alerts_mark_read(&alerts, &a.nums).map_err(|e| e.0)?;
                self.main_alerts_check();
            }
            if view {
                self.session.alerts_mark_read(&alerts, &a.nums).map_err(|e| e.0)?;
                self.main_alerts_check();
                if let Some(w) = self.main_win.alerts_win.as_mut() {
                    w.details = Some(format!("{}\r\n\r\n{}", a.item.description, a.item.item_value));
                }
            }
            if delete {
                if let Some(w) = self.main_win.alerts_win.as_mut() {
                    w.ask_delete = Some("This will delete the alert for all users. Are you sure you want to delete it?".into());
                }
            }
            if open_form {
                self.main_win.alerts_win = None;
                self.session.alerts_mark_read(&alerts, &a.nums).map_err(|e| e.0)?;
                self.main_alerts_check();
                self.main_alert_open_form(&a.item)?;
            }
        }
        if ack {
            if let Some(w) = self.main_win.alerts_win.as_mut() {
                let n = w.sel.iter().filter(|i| alerts.items.get(**i).is_some_and(|x| x.item.actions.0 & ACTION_DELETE != 0)).count();
                if n == 0 {
                    let sel = w.sel.clone();
                    for i in sel {
                        if let Some(it) = alerts.items.get(i) {
                            self.session.alerts_mark_read(&alerts, &it.nums).map_err(|e| e.0)?;
                        }
                    }
                    self.main_alerts_check();
                } else {
                    w.ask_delete = Some(if n > 1 {
                        format!("This will delete {n} alerts for all users. Are you sure you want to delete them?")
                    } else {
                        "This will delete the alert for all users. Are you sure you want to delete it?".into()
                    });
                }
            }
        }
        Ok(())
    }

    /// menuItemAlerts_Click's Open: the alert's window, where this program has it.
    fn main_alert_open_form(&mut self, a: &AlertItem) -> Outcome<()> {
        match a.form_to_open.0 {
            3 => self.open_rad_list(),
            5 => {
                let apt = self.session.db.select_one::<Appointment>(a.f_key).map_err(|e| e.to_string())?.ok_or("The appointment no longer exists.")?;
                self.select_patient_num(apt.pat_num)?;
                let form = super::appt_edit::ApptEditForm::open(&mut self.session, apt.apt_num).map_err(|e| e.to_string())?;
                self.appt_edit = Some(Box::new(form));
                Ok(())
            }
            8 => {
                self.session.require(EnumPermType::PatientEdit).map_err(|e| e.0)?;
                self.select_patient_num(a.f_key)?;
                self.patient_edit_existing(a.f_key, false)
            }
            12 => self.open_email(),
            17 => {
                match self.session.prefs_open() {
                    Ok(w) => {
                        self.setup_prefs.win = Some(w);
                        self.setup_prefs.page = 0;
                    }
                    Err(e) => self.setup_prefs.notice = Some(e.0),
                }
                Ok(())
            }
            f => Err(format!("The {} window is not built in this program (it needs online services).", form_type_name(f))),
        }
    }
}

#[cfg(test)]
#[path = "main_window_test.rs"]
mod main_window_test;
