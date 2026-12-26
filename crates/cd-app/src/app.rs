//! The program's screens: connect, log on, and the main window.
mod account;
mod statement_options;
mod limited_custom;
mod adjust;
mod adj_multi;
mod income_transfer;
#[cfg(test)]
mod income_transfer_test;
mod appt_break;
mod appt_edit;
mod appt_toolbar;
mod appt_print;
mod appts;
mod appts_other;
mod chart;
mod chart_tabs;
mod family;
mod family_tools;
mod payment;
mod pay_plan_pick;
mod proc_edit;
mod group_note;
mod sig_box;
mod tp_sign;
#[cfg(test)]
mod signatures_test;
mod claim;
mod claims_more2;
#[cfg(test)]
mod claims_more2_test;
mod pay_plan;
mod pay_plan_more;
mod dyn_plan;
mod manage;
#[cfg(test)]
mod manage_more_test;
mod deposit;
mod time_card;
mod supplies;
mod tasks;
mod billing;
mod billing_setup;
mod claims_send;
mod etrans_view;
#[cfg(test)]
mod etrans_view_test;
mod claim_print;
#[cfg(test)]
mod claim_print_test;
mod email;
mod email_tools;
mod letter_merge;
mod eras;
mod rx;
mod rx_manage;
mod perio;
mod reports;
mod report_preview;
mod images;
mod mount_layout;
mod mounts;
mod setup_core;
mod setup_ins;
mod setup_provs;
mod setup_appts;
mod setup_fees;
mod fee_groups;
mod setup_security;
mod setup_clinical;
mod setup_prefs;
mod setup_display;
mod setup_automation;
mod msg_buttons;
mod appt_task;
mod main_window;
#[cfg(test)]
mod msg_print_test;
#[cfg(test)]
mod tasks_more_test;
#[cfg(test)]
mod leftovers3_test;
#[cfg(test)]
mod health_test;
mod setup_sheets;
mod setup_misc;
mod clinics;
mod bluebook;
mod referrals;
mod lists_more;
mod acct_ins;
mod appt_lists;
mod appt_lists2;
mod lists_more2;
mod setup_more2;
mod tools;
mod tools_more;
mod account_more2;
mod discount_plans;
mod medical;
mod ortho_chart;
mod ortho_case;
#[cfg(test)]
mod ortho_case_test;
#[cfg(test)]
mod ortho_chart_test;
mod sheets_fill;
mod screening;
mod auto_note_compose;
mod printing;
mod patient_add;
mod reports_daily;
mod reports_routing;
mod reports_monthly;
mod reports_more;
mod reports_more2;
mod blockouts;
mod reports_raw;
mod user_query;
#[cfg(test)]
mod user_query_test;
mod reports_lists;
mod recall;
mod commlog_edit;
mod recall_react;
mod recall_list;
mod spell;
mod note_box;
mod note_tools;
mod tools_more2;
mod school_tools;
mod schedule;
mod accounting;
mod accounting_reports;
mod backup;
mod ins_import834;
mod tooth_draw;
mod treat_plan;
mod shell;
mod widgets;

pub use widgets::apply_style;

use chart::{stop_recording, Chart, Visit};
use shell::Main;

use cd_core::{auth, config, open, recordings};
use cd_db::{Db, Settings};
use eframe::egui::{self, Align, ComboBox, Key, Layout, RichText, TextEdit};
use std::path::{Path, PathBuf};
use std::time::Instant;

const RED: egui::Color32 = egui::Color32::from_rgb(176, 32, 32);
const FINISH_FIRST: &str = "Save or discard the note first.";

type Outcome<T> = Result<T, String>;

pub struct App {
    screen: Screen,
    message: Option<(String, bool)>,
    /// A note that was open when the user was logged off for inactivity.
    kept: Option<(i64, Box<Chart>)>,
    folder: PathBuf,
}

enum Screen {
    Connect { settings: Settings },
    LogOn(LogOn),
    Main(Box<Main>),
}

struct LogOn {
    db: Option<Db>,
    settings: Settings,
    names: Vec<String>,
    name: String,
    password: String,
}

impl App {
    pub fn new(path: Option<&Path>) -> App {
        let mut app = App { screen: Screen::Connect { settings: Settings::default() }, message: None, kept: None, folder: recordings::folder() };
        recordings::delete_old(&app.folder, std::time::SystemTime::now());
        let Some(path) = path else { return app };
        match config::read(path) {
            Ok(c) if c.has_encrypted_password => {
                app.message = Some(("The database password in the settings file is encrypted. Type it to connect.".into(), false));
                app.screen = Screen::Connect { settings: c.settings };
            }
            Ok(c) => app.connect(c.settings),
            Err(e) => app.fail(e),
        }
        app
    }

    fn fail(&mut self, e: impl ToString) {
        self.message = Some((e.to_string(), true));
    }

    fn connect(&mut self, settings: Settings) {
        self.message = None;
        let result = open(&settings).and_then(|mut db| Ok((auth::user_names(&mut db)?, manual_names(&mut db)?, db)));
        self.screen = match result {
            Ok((names, manual, db)) => {
                let name = if manual { String::new() } else { names.first().cloned().unwrap_or_default() };
                Screen::LogOn(LogOn { db: Some(db), settings, names: if manual { vec![] } else { names }, name, password: String::new() })
            }
            Err(e) => {
                self.fail(e);
                Screen::Connect { settings }
            }
        };
    }

    fn log_on(&mut self) {
        let Screen::LogOn(form) = &mut self.screen else { return };
        let Some(mut db) = form.db.take() else { return };
        self.message = None;
        if let Err(e) = db.ensure_connected() {
            form.db = Some(db);
            return self.fail(e);
        }
        let password = std::mem::take(&mut form.password);
        match auth::log_on(db, form.name.trim(), &password) {
            Ok(session) => {
                // Only the same user gets the kept note back; for anyone else it is dropped.
                let kept = self.kept.take().filter(|(user, _)| *user == session.user.user_num).map(|x| x.1);
                self.screen = Screen::Main(Box::new(Main::new(session, form.settings.clone(), kept)));
            }
            Err((db, e)) => {
                form.db = Some(db);
                self.fail(e);
            }
        }
    }

    fn log_off(&mut self) {
        let old = std::mem::replace(&mut self.screen, Screen::Connect { settings: Settings::default() });
        let Screen::Main(main) = old else { return };
        let main = *main;
        if let Some(mut chart) = main.chart.filter(|c| c.is_busy()) {
            if let Visit::Recording(_) = chart.visit {
                self.message = stop_recording(&mut chart).err().map(|e| (e, true));
            }
            self.kept = Some((main.session.user.user_num, chart));
        }
        let settings = main.settings;
        if let Err(e) = main.session.log_off() {
            self.fail(e);
        }
        let message = self.message.take();
        self.connect(settings);
        self.message = self.message.take().or(message);
    }
}

fn manual_names(db: &mut Db) -> cd_core::Result<bool> {
    Ok(db.pref("UserNameManualEntry")?.as_deref() == Some("1"))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
}

impl App {
    fn show(&mut self, ui: &mut egui::Ui) {
        #[cfg(test)]
        window_growth_test::watch(ui.ctx());
        let busy = matches!(&self.screen, Screen::Main(m) if m.busy());
        if busy && ui.input(|i| i.viewport().close_requested()) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.fail(FINISH_FIRST);
        }
        if let Some((text, is_error)) = self.message.clone() {
            egui::Panel::top("message").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Close").clicked() {
                        self.message = None;
                    }
                    ui.label(if is_error { RichText::new(text).color(RED) } else { RichText::new(text) });
                });
            });
        }
        let folder = self.folder.clone();
        match &mut self.screen {
            Screen::Connect { settings } => {
                let mut go = false;
                form(ui, "Connect to the database", |ui| {
                    field(ui, "Server", &mut settings.server, false);
                    field(ui, "Database", &mut settings.database, false);
                    field(ui, "User", &mut settings.user, false);
                    let last = field(ui, "Password", &mut settings.password, true);
                    go = ui.button("Connect").clicked() || entered(ui, &last);
                });
                if go {
                    let settings = settings.clone();
                    self.connect(settings);
                }
            }
            Screen::LogOn(f) => {
                let mut go = false;
                form(ui, "Log on", |ui| {
                    if f.names.is_empty() {
                        field(ui, "User", &mut f.name, false);
                    } else {
                        let label = ui.label("User");
                        ComboBox::from_id_salt("user")
                            .width(280.0)
                            .selected_text(&f.name)
                            .show_ui(ui, |ui| {
                                for n in &f.names {
                                    ui.selectable_value(&mut f.name, n.clone(), n);
                                }
                            })
                            .response
                            .labelled_by(label.id);
                    }
                    let last = field(ui, "Password", &mut f.password, true);
                    go = ui.button("Log on").clicked() || entered(ui, &last);
                    ui.add_space(12.0);
                    ui.weak(format!("Database {} on {}", f.settings.database, f.settings.server));
                });
                if go {
                    self.log_on();
                }
            }
            Screen::Main(main) => {
                if ui.input(|i| !i.events.is_empty()) {
                    main.last_input = Instant::now();
                }
                let mut log_off = false;
                if let Some(limit) = main.log_off_after {
                    log_off = main.last_input.elapsed() >= limit;
                    ui.ctx().request_repaint_after(limit.saturating_sub(main.last_input.elapsed()));
                }
                match main.show(ui, &folder) {
                    Ok(x) => log_off |= x,
                    Err(e) => self.message = Some((e, true)),
                }
                if log_off {
                    self.log_off();
                }
            }
        }
    }
}

fn form(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    egui::CentralPanel::default().show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(80.0);
            ui.set_max_width(300.0);
            egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, widgets::BORDER)).corner_radius(10).inner_margin(20).show(ui, |ui| {
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.heading(title);
                    content(ui);
                    ui.add_space(12.0);
                    ui.label("Early test version. Use it with a copy of the database, not with a working practice.");
                });
            });
        })
    });
}
fn field(ui: &mut egui::Ui, label: &str, text: &mut String, is_password: bool) -> egui::Response {
    let label = ui.label(label);
    ui.add(TextEdit::singleline(text).password(is_password).desired_width(280.0)).labelled_by(label.id)
}
fn entered(ui: &egui::Ui, r: &egui::Response) -> bool {
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod window_growth_test;
#[cfg(test)]
mod display_grids_test;
#[cfg(test)]
mod patsel_display_test;
#[cfg(test)]
mod pt_info_test;
#[cfg(test)]
mod reports_more_test;
#[cfg(test)]
mod add_patient_test;
#[cfg(test)]
mod patient_edit_test;
#[cfg(test)]
mod billing_send_test;
#[cfg(test)]
mod billing_setup_test;
#[cfg(test)]
mod statement_test;
#[cfg(test)]
mod tp_print_test;
#[cfg(test)]
mod book_print_test;
#[cfg(test)]
mod chart_more_test;
#[cfg(test)]
mod chart_tabs_test;
#[cfg(test)]
mod clinics_setup_test;
#[cfg(test)]
mod patsel_search_test;
#[cfg(test)]
mod clinics_manage_test;
#[cfg(test)]
mod clinics_billing_test;
#[cfg(test)]
mod recall_sched_test;
#[cfg(test)]
mod small_gaps_test;
#[cfg(test)]
mod perio_rx_test;
#[cfg(test)]
mod small_refusals_test;
#[cfg(test)]
mod claim_more_test;
#[cfg(test)]
mod proc_more_test;
#[cfg(test)]
mod claim_pay_more_test;
#[cfg(test)]
mod appt_more_test;
#[cfg(test)]
mod appt_edit_more_test;
#[cfg(test)]
mod appt_more3_test;
#[cfg(test)]
mod appt_week_test;
#[cfg(test)]
mod appt_panel_test;
#[cfg(test)]
mod appt_search_test;
#[cfg(test)]
mod appt_complete_more_test;
#[cfg(test)]
mod appt_rules_test;
#[cfg(test)]
mod reports_raw_test;
#[cfg(test)]
mod reports_clinics_test;
#[cfg(test)]
mod clinics_zero_test;
#[cfg(test)]
mod acct_more_test;
#[cfg(test)]
mod pay_more_test;
#[cfg(test)]
mod plan_more_test;
#[cfg(test)]
mod dyn_plan_more_test;
#[cfg(test)]
mod era_pay_test;
#[cfg(test)]
mod controls_test;
#[cfg(test)]
mod print_more_test;
#[cfg(test)]
mod pp_terms_test;
#[cfg(test)]
mod era_print_email_test;
#[cfg(test)]
mod medical_claims_test;
#[cfg(test)]
mod report_print_test;
#[cfg(test)]
mod email_html_merge_test;
#[cfg(test)]
mod email_html_tools_test;
#[cfg(test)]
mod public_health_test;
