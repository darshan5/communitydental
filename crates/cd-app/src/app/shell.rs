//! The main window: menu, patient toolbar, module bar, and the module shown (the main window of 24.3).
use super::appts::Schedule;
use super::chart::Chart;
use super::widgets::{self, ACCENT, BORDER};
use super::{entered, Outcome, FINISH_FIRST};
use cd_core::chart::MAX_FOUND;
use cd_core::family::FamilyModule;
use cd_core::format::{age_string, patient_lf, short_date};
use cd_core::grid::Grid;
use cd_core::Session;
use cd_db::Settings;
use cd_model::table::MIN_DATE;
use cd_model::{CommItemMode, CommSentOrReceived, Def, EnumPermType, Patient};
use chrono::{Datelike, Local};
use eframe::egui::{self, Align, Button, Color32, ComboBox, Id, Layout, RichText, TextEdit};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Module {
    Appointments,
    Family,
    Account,
    TreatPlan,
    Chart,
    Images,
    Manage,
}

impl Module {
    pub const ALL: [Module; 7] = [Module::Appointments, Module::Family, Module::Account, Module::TreatPlan, Module::Chart, Module::Images, Module::Manage];
    pub fn label(self) -> &'static str {
        match self {
            Module::Appointments => "Appts",
            Module::Family => "Family",
            Module::Account => "Account",
            Module::TreatPlan => "Tx Plan",
            Module::Chart => "Chart",
            Module::Images => "Images",
            Module::Manage => "Manage",
        }
    }
    fn permission(self) -> EnumPermType {
        match self {
            Module::Appointments => EnumPermType::AppointmentsModule,
            Module::Family => EnumPermType::FamilyModule,
            Module::Account => EnumPermType::AccountModule,
            Module::TreatPlan => EnumPermType::TPModule,
            Module::Chart => EnumPermType::ChartModule,
            Module::Images => EnumPermType::ImagingModule,
            Module::Manage => EnumPermType::ManageModule,
        }
    }
}

pub(super) struct Main {
    pub session: Session,
    pub settings: Settings,
    /// The patient every module shows, as the original's current patient.
    pub patient: Option<Patient>,
    pub module: Module,
    pub find: Option<Find>,
    pub schedule: Schedule,
    pub chart: Option<Box<Chart>>,
    pub family: Option<FamilyModule>,
    pub treat_plan: Option<Box<super::treat_plan::TreatPlanView>>,
    pub account: Option<Box<super::account::AccountView>>,
    pub commlog: Option<CommlogForm>,
    pub appt_edit: Option<Box<super::appt_edit::ApptEditForm>>,
    pub others: Option<Box<super::appts_other::OthersForm>>,
    /// The steps after breaking an appointment with a charted procedure.
    pub break_flow: Option<super::appt_break::BreakFlow>,
    /// The Payment button's amount box, and the Payment window.
    pub pay_amount: Option<super::payment::PayAmountBox>,
    pub payment: Option<Box<super::payment::PaymentWindow>>,
    pub proc_edit: Option<Box<super::proc_edit::ProcEditWindow>>,
    pub group_note: Option<Box<super::group_note::GroupNoteWindow>>,
    pub pay_plan: Option<Box<super::pay_plan::PayPlanWindow>>,
    pub dyn_plan: Option<Box<super::dyn_plan::DynPlanWindow>>,
    pub batch_ins: Option<Box<super::manage::BatchState>>,
    pub deposits: Option<Box<super::deposit::DepositsState>>,
    pub manage_ui: super::manage::ManageUi,
    pub time_card: Option<Box<super::time_card::TimeCardWindow>>,
    pub supplies: Option<Box<super::supplies::SupplyState>>,
    pub tasks: Option<Box<super::tasks::TasksState>>,
    pub billing: Option<Box<super::billing::BillingState>>,
    pub claims_send: Option<Box<super::claims_send::SendState>>,
    pub email: Option<Box<super::email::EmailState>>,
    pub eras: Option<Box<super::eras::ErasState>>,
    pub rx: Option<Box<super::rx::RxState>>,
    pub perio: Option<Box<super::perio::PerioState>>,
    pub reports: Option<Box<super::reports::ReportsState>>,
    pub images: Option<Box<super::images::ImagesState>>,
    pub setup_core: super::setup_core::State,
    pub setup_ins: super::setup_ins::State,
    pub setup_provs: super::setup_provs::State,
    pub setup_appts: super::setup_appts::State,
    pub setup_fees: super::setup_fees::State,
    pub setup_security: super::setup_security::State,
    pub setup_clinical: super::setup_clinical::State,
    pub setup_prefs: super::setup_prefs::State,
    pub setup_display: super::setup_display::State,
    pub setup_sheets: super::setup_sheets::State,
    pub setup_misc: super::setup_misc::State,
    pub recall: Option<Box<super::recall::RecallState>>,
    pub recall_list: Option<Box<super::recall_list::RecallListState>>,
    pub rx_setup: Option<Box<super::rx::RxSetupState>>,
    pub spell_setup: Option<Box<super::spell::SpellSetupState>>,
    pub time_manage: Option<Box<super::time_card::TimeManageWindow>>,
    pub sched_win: Option<Box<super::schedule::ScheduleState>>,
    pub accounting: Option<Box<super::accounting::AcctState>>,
    pub backup: Option<Box<super::backup::BackupState>>,
    pub claim: Option<Box<super::claim::ClaimWindow>>,
    /// The next appointment saved in Edit Appointment goes to the pinboard (Make Appt, Create New Appt without a slot).
    pub pin_next_saved: bool,
    /// An appointment dropped in the book, waiting on its questions.
    pub move_flow: Option<super::appt_toolbar::MoveFlow>,
    /// The Edit Adjustment window.
    pub adjust: Option<Box<super::adjust::AdjustForm>>,
    /// A message box from the Appointments toolbar.
    pub book_question: Option<super::appt_toolbar::BookQuestion>,
    /// FormApptBreak opened from the Appointments toolbar.
    pub book_break: Option<super::appt_toolbar::BookBreakDialog>,
    /// A slot double-clicked on the book, waiting for the patient to be chosen.
    pub pending_slot: Option<(i64, chrono::NaiveDateTime)>,
    pub ask: Option<Ask>,
    /// A message to read and close, as the original's message boxes.
    pub info: Option<String>,
    pub about: bool,
    pub log_off_after: Option<Duration>,
    pub last_input: Instant,
    /// The newest signal from other workstations already acted on, and when they were last read.
    pub last_signal: i64,
    pub signals_read: Instant,
    title: String,
    allowed: Vec<Module>,
}

#[derive(Default)]
pub(super) struct Find {
    pub text: String,
    pub found: Vec<Patient>,
    pub selected: Option<usize>,
    pub is_new: bool,
    /// The grid for `found`, with the office's Patient Select display fields; made again after each search.
    pub grid: Option<cd_core::patient_select::PatSelGrid>,
}

/// A yes or no question, and what each answer does.
pub(super) struct Ask {
    pub text: String,
    pub yes: AskAction,
    pub no: AskAction,
}

#[derive(Clone, Copy)]
pub(super) enum AskAction {
    /// Schedule this unscheduled appointment at the slot.
    UseUnscheduled(i64, i64, chrono::NaiveDateTime),
    /// Make a new appointment for the patient at the slot.
    MakeNew(i64, i64, chrono::NaiveDateTime),
    Nothing,
}

pub(super) struct CommlogForm {
    pub types: Vec<Def>,
    pub comm_type: i64,
    pub mode: CommItemMode,
    pub sent: CommSentOrReceived,
    pub note: String,
    /// The patient it is for, when not the current patient (the commlog after breaking an appointment).
    pub patient: Option<Patient>,
}

impl Main {
    pub fn new(mut session: Session, settings: Settings, kept: Option<Box<Chart>>) -> Main {
        super::spell::set_speller(session.speller().ok());
        let minutes = session.db.pref("SecurityLogOffAfterMinutes").ok().flatten().and_then(|x| x.parse().ok()).unwrap_or(0u64);
        let allowed = Module::ALL.into_iter().filter(|m| session.has_permission(m.permission()).unwrap_or(false)).collect();
        Main {
            patient: kept.as_ref().map(|c| c.patient.clone()),
            module: if kept.is_some() { Module::Chart } else { Module::Appointments },
            chart: kept,
            session,
            settings,
            find: None,
            schedule: Schedule::new(),
            family: None,
            treat_plan: None,
            account: None,
            commlog: None,
            appt_edit: None,
            others: None,
            break_flow: None,
            adjust: None,
            move_flow: None,
            pin_next_saved: false,
            pay_amount: None,
            payment: None,
            proc_edit: None,
            group_note: None,
            pay_plan: None,
            dyn_plan: None,
            batch_ins: None,
            deposits: None,
            manage_ui: Default::default(),
            time_card: None,
            supplies: None,
            tasks: None,
            billing: None,
            claims_send: None,
            email: None,
            eras: None,
            rx: None,
            perio: None,
            reports: None,
            images: None,
            setup_core: Default::default(),
            setup_ins: Default::default(),
            setup_provs: Default::default(),
            setup_appts: Default::default(),
            setup_fees: Default::default(),
            setup_security: Default::default(),
            setup_clinical: Default::default(),
            setup_prefs: Default::default(),
            setup_display: Default::default(),
            setup_sheets: Default::default(),
            setup_misc: Default::default(),
            recall: None,
            recall_list: None,
            rx_setup: None,
            spell_setup: None,
            time_manage: None,
            sched_win: None,
            accounting: None,
            backup: None,
            claim: None,
            book_question: None,
            book_break: None,
            pending_slot: None,
            ask: None,
            info: None,
            about: false,
            log_off_after: (minutes > 0).then(|| Duration::from_secs(minutes * 60)),
            last_input: Instant::now(),
            last_signal: 0,
            signals_read: Instant::now(),
            title: String::new(),
            allowed,
        }
    }

    pub fn busy(&self) -> bool {
        self.chart.as_ref().is_some_and(|c| c.is_busy())
    }

    /// Makes `patient` the current patient. Refused while a note for another patient is unsaved.
    pub fn select_patient(&mut self, patient: Patient) -> Outcome<()> {
        if self.chart.as_ref().is_some_and(|c| c.is_busy() && c.patient.pat_num != patient.pat_num) {
            return Err(FINISH_FIRST.into());
        }
        if self.chart.as_ref().is_some_and(|c| c.patient.pat_num != patient.pat_num) {
            self.chart = None;
        }
        self.family = None;
        if let Some(mut t) = self.treat_plan.take() {
            // A note typed and not yet saved is kept, as leaving the box would.
            let _ = t.save_note(&mut self.session);
        }
        if let Some(mut a) = self.account.take() {
            let _ = a.save_notes(&mut self.session);
        }
        self.patient = Some(patient);
        Ok(())
    }

    pub fn select_patient_num(&mut self, pat_num: i64) -> Outcome<()> {
        if self.patient.as_ref().is_some_and(|p| p.pat_num == pat_num) {
            return Ok(());
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match self.session.db.select_one::<Patient>(pat_num).map_err(|e| e.to_string())? {
            Some(p) => self.select_patient(p),
            None => Err("The patient no longer exists.".into()),
        }
    }

    pub fn switch_module(&mut self, module: Module) -> Outcome<()> {
        if !self.allowed.contains(&module) {
            return Err(format!("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\n{}", module.permission().name()));
        }
        if module == Module::Manage {
            // ModuleSelected fills the time clock again.
            self.manage_ui.loaded = false;
        }
        self.module = module;
        Ok(())
    }

    /// True to log off.
    pub fn show(&mut self, ui: &mut egui::Ui, folder: &Path) -> Outcome<bool> {
        let mut result = Ok(());
        self.poll_signals(ui.ctx());
        let log_off = self.show_menu(ui);
        if let Err(e) = self.show_toolbar(ui) {
            result = Err(e);
        }
        self.show_module_bar(ui, &mut result);
        let shown = egui::CentralPanel::default().show(ui, |ui| self.show_module(ui, folder)).inner;
        result = result.and(shown);
        result = result.and(self.show_find(ui.ctx()));
        result = result.and(self.show_others(ui.ctx()));
        result = result.and(self.show_appt_edit(ui.ctx()));
        result = result.and(self.show_book_dialogs(ui.ctx()));
        result = result.and(self.show_move_flow(ui.ctx()));
        result = result.and(self.show_break_flow(ui.ctx()));
        result = result.and(self.show_adjust(ui.ctx()));
        result = result.and(self.show_payment(ui.ctx()));
        result = result.and(self.show_proc_edit(ui.ctx()));
        result = result.and(self.show_group_note(ui.ctx()));
        result = result.and(self.show_claim(ui.ctx()));
        result = result.and(self.show_pay_plan(ui.ctx()));
        result = result.and(self.show_dyn_plan(ui.ctx()));
        result = result.and(self.show_batch_ins(ui.ctx()));
        result = result.and(self.show_deposits(ui.ctx()));
        result = result.and(self.show_sched_win(ui.ctx()));
        result = result.and(self.show_accounting(ui.ctx()));
        result = result.and(self.show_backup(ui.ctx()));
        result = result.and(self.show_time_manage(ui.ctx()));
        result = result.and(self.show_time_card(ui.ctx()));
        result = result.and(self.show_supplies(ui.ctx()));
        result = result.and(self.show_tasks(ui.ctx()));
        result = result.and(self.show_billing(ui.ctx()));
        result = result.and(self.show_claims_send(ui.ctx()));
        result = result.and(self.show_email(ui.ctx()));
        result = result.and(self.show_eras(ui.ctx()));
        result = result.and(self.show_rx(ui.ctx()));
        result = result.and(self.show_perio(ui.ctx()));
        result = result.and(self.show_reports(ui.ctx()));
        result = result.and(self.setup_core_show(ui.ctx()));
        result = result.and(self.setup_ins_show(ui.ctx()));
        result = result.and(self.setup_provs_show(ui.ctx()));
        result = result.and(self.setup_appts_show(ui.ctx()));
        result = result.and(self.setup_fees_show(ui.ctx()));
        result = result.and(self.setup_security_show(ui.ctx()));
        result = result.and(self.setup_clinical_show(ui.ctx()));
        result = result.and(self.setup_prefs_show(ui.ctx()));
        result = result.and(self.setup_display_show(ui.ctx()));
        result = result.and(self.setup_sheets_show(ui.ctx()));
        result = result.and(self.setup_misc_show(ui.ctx()));
        result = result.and(self.show_recalls(ui.ctx()));
        result = result.and(self.show_recall_list(ui.ctx()));
        result = result.and(self.show_rx_setup(ui.ctx()));
        self.show_spell(ui.ctx());
        self.show_spell_setup(ui.ctx());
        result = result.and(self.show_commlog(ui.ctx()));
        result = result.and(self.show_ask(ui.ctx()));
        self.show_info(ui.ctx());
        self.show_about(ui.ctx());
        let title = match &self.patient {
            Some(p) => format!("Community Dental - {} - {}", patient_lf(p), p.pat_num),
            None => "Community Dental".into(),
        };
        if title != self.title {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        result.map(|_| log_off)
    }

    fn show_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let busy = self.busy();
        let mut log_off = false;
        let mut open_spell = false;
        let mut open_recall_list = false;
        let mut open_reports = false;
        let mut open_rx_setup = false;
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                log_off = ui.add_enabled(!busy, Button::new("Log Off")).on_disabled_hover_text(FINISH_FIRST).clicked();
                ui.menu_button("File", |ui| {
                    if ui.add_enabled(!busy, Button::new("Exit")).on_disabled_hover_text(FINISH_FIRST).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Lists", |ui| {
                    if ui.add_enabled(!busy, Button::new("Recall")).clicked() {
                        open_recall_list = true;
                        ui.close();
                    }
                    if !busy {
                        self.setup_core_menu(ui, true);
                        self.setup_ins_menu(ui, true);
                        self.setup_provs_menu(ui, true);
                        self.setup_appts_menu(ui, true);
                        self.setup_fees_menu(ui, true);
                        self.setup_security_menu(ui, true);
                        self.setup_clinical_menu(ui, true);
                        self.setup_prefs_menu(ui, true);
                    }
                });
                ui.menu_button("Reports", |ui| {
                    if ui.add_enabled(!busy, Button::new("Standard")).clicked() {
                        open_reports = true;
                        ui.close();
                    }
                });
                ui.menu_button("Setup", |ui| {
                    if !busy {
                        self.setup_core_menu(ui, false);
                        self.setup_ins_menu(ui, false);
                        self.setup_provs_menu(ui, false);
                        self.setup_appts_menu(ui, false);
                        self.setup_fees_menu(ui, false);
                        self.setup_security_menu(ui, false);
                        self.setup_clinical_menu(ui, false);
                        self.setup_prefs_menu(ui, false);
                        self.setup_display_menu(ui, false);
                        self.setup_sheets_menu(ui, false);
                        self.setup_misc_menu(ui, false);
                        ui.separator();
                    }
                    if ui.add_enabled(!busy, Button::new("Prescriptions")).clicked() {
                        open_rx_setup = true;
                        ui.close();
                    }
                    if ui.add_enabled(!busy, Button::new("Spell Check")).clicked() {
                        open_spell = true;
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("About").clicked() {
                        self.about = true;
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.weak(format!("{} @ {}", self.session.user.user_name, self.settings.database));
                });
            });
        });
        if open_reports {
            if let Err(e) = self.open_reports() {
                self.info = Some(e);
            }
        }
        if open_recall_list {
            if let Err(e) = self.open_recall_list() {
                self.info = Some(e);
            }
        }
        if open_rx_setup {
            if let Err(e) = self.open_rx_setup() {
                self.info = Some(e);
            }
        }
        if open_spell {
            if let Err(e) = self.open_spell_setup() {
                self.info = Some(e);
            }
        }
        log_off
    }

    fn show_toolbar(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        let busy = self.busy();
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, Button::new("Select Patient")).on_disabled_hover_text(FINISH_FIRST).clicked() {
                    self.find = Some(Find { is_new: true, ..Default::default() });
                }
                let can_commlog = self.patient.is_some();
                if ui.add_enabled(can_commlog, Button::new("Commlog")).on_hover_text("New Commlog Entry").clicked() {
                    self.open_commlog();
                }
                if self.module == Module::Chart {
                    if let Some(p) = self.patient.as_ref().map(|p| p.pat_num) {
                        if ui.add_enabled(!busy, Button::new("Rx")).on_hover_text("New Prescription").clicked() {
                            if let Err(e) = self.open_rx_select(p) {
                                self.info = Some(e);
                            }
                        }
                        if ui.add_enabled(!busy, Button::new("Perio Chart")).clicked() {
                            if let Err(e) = self.open_perio(p) {
                                self.info = Some(e);
                            }
                        }
                    }
                }
                ui.separator();
                if let Some(p) = &self.patient {
                    ui.label(RichText::new(patient_lf(p)).strong().size(16.0));
                    if p.birthdate.year() > 1880 {
                        ui.label(format!("{}  ({})", short_date(p.birthdate), age_string(p.birthdate, MIN_DATE, Local::now().date_naive())));
                    }
                    ui.weak(format!("#{}", p.pat_num));
                    if !p.med_urg_note.trim().is_empty() {
                        ui.colored_label(super::RED, format!("Med: {}", p.med_urg_note.trim()));
                    }
                } else {
                    ui.weak("No patient selected");
                }
            });
            ui.add_space(2.0);
        });
        Ok(())
    }

    fn show_module_bar(&mut self, ui: &mut egui::Ui, result: &mut Outcome<()>) {
        egui::Panel::left("modules").resizable(false).exact_size(92.0).show(ui, |ui| {
            ui.add_space(6.0);
            for module in Module::ALL {
                let selected = self.module == module;
                let allowed = self.allowed.contains(&module);
                let text = RichText::new(module.label()).size(14.0).color(if selected { Color32::WHITE } else { Color32::from_gray(50) });
                let button = Button::new(text).min_size(egui::vec2(80.0, 44.0)).fill(if selected { ACCENT } else { Color32::TRANSPARENT }).stroke(egui::Stroke::NONE);
                let response = ui.add_enabled(allowed, button).on_disabled_hover_text("Not authorized for this module.");
                if response.clicked() {
                    *result = self.switch_module(module);
                }
            }
        });
    }

    fn show_module(&mut self, ui: &mut egui::Ui, folder: &Path) -> Outcome<()> {
        match self.module {
            Module::Appointments => self.show_schedule(ui),
            Module::Family => self.show_family(ui),
            Module::TreatPlan => self.show_treat_plan(ui),
            Module::Account => self.show_account(ui),
            Module::Chart => {
                let Some(patient) = self.patient.clone() else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(120.0);
                        ui.label("Select a patient to see their chart.");
                    });
                    return Ok(());
                };
                if self.chart.as_ref().is_none_or(|c| c.patient.pat_num != patient.pat_num) {
                    match Chart::open(&mut self.session, patient) {
                        Ok(c) => self.chart = Some(Box::new(c)),
                        Err(e) => {
                            self.module = Module::Appointments;
                            return Err(e.to_string());
                        }
                    }
                }
                let Some(chart) = &mut self.chart else { return Ok(()) };
                let r = chart.show(ui, &mut self.session, folder);
                if let Some(m) = self.chart.as_mut().and_then(|c| c.not_built_note.take()) {
                    self.info = Some(m);
                }
                if let Some(n) = self.chart.as_mut().and_then(|c| c.open_rx.take()) {
                    if let Err(e) = self.open_rx_edit(n) {
                        self.info = Some(e);
                    }
                }
                if let Some(n) = self.chart.as_mut().and_then(|c| c.open_proc.take()) {
                    // A group note opens its own window.
                    let is_group = self.chart.as_ref().is_some_and(|c| c.rows.iter().any(|r| r.proc_num == n && r.proc_code == "~GRP~"));
                    if is_group {
                        match self.session.group_note_open(n) {
                            Ok(v) => self.open_group_note(v),
                            Err(e) => self.info = Some(e.0),
                        }
                    } else {
                        self.edit_procedure(n)?;
                    }
                }
                if let Some(procs) = self.chart.as_mut().and_then(|c| c.group_request.take()) {
                    let pat = self.chart.as_ref().map_or(0, |c| c.patient.pat_num);
                    match self.session.group_note_create(pat, &procs) {
                        Ok(v) => self.open_group_note(v),
                        Err(e) => self.info = Some(e.0),
                    }
                }
                // A procedure button click in progress: on to its next procedure that needs the window, or its end.
                if self.proc_edit.is_none() {
                    if let Some(mut run) = self.chart.as_mut().and_then(|c| c.button_run.take()) {
                        let pat = self.chart.as_ref().map_or(0, |c| c.patient.pat_num);
                        match self.session.button_run_next(&mut run) {
                            Ok(cd_core::proc_buttons::RunStep::Window(p)) => {
                                let tx = run.tx.clone();
                                match self.session.chart_pending(pat, p, &tx).and_then(|n| super::proc_edit::ProcEditWindow::open_new(&mut self.session, n, tx)) {
                                    Ok(w) => self.proc_edit = Some(Box::new(w)),
                                    Err(e) => run.messages.push(e.0),
                                }
                                if let Some(c) = &mut self.chart {
                                    c.button_run = Some(run);
                                }
                            }
                            Ok(cd_core::proc_buttons::RunStep::Done) => {
                                if let Some(c) = &mut self.chart {
                                    // ClearButtons, and the chart fills again without the selection.
                                    c.entry = super::chart::Entry { status: c.entry.status, ..Default::default() };
                                    c.refresh(&mut self.session).map_err(|e| e.to_string())?;
                                }
                                if !run.messages.is_empty() {
                                    self.info = Some(run.messages.join("\n"));
                                }
                            }
                            Err(e) => {
                                self.info = Some(e.0);
                                if let Some(c) = &mut self.chart {
                                    c.refresh(&mut self.session).map_err(|e| e.to_string())?;
                                }
                            }
                        }
                    }
                }
                // The next procedure waiting for the Edit Procedure window, charted only now (AddProcedure).
                if self.proc_edit.is_none() {
                    if let Some((p, tx, pat)) = self.chart.as_mut().and_then(|c| Some((c.pending.pop_front()?, c.pending_tx.clone()?, c.patient.pat_num))) {
                        match self.session.chart_pending(pat, p, &tx).and_then(|n| super::proc_edit::ProcEditWindow::open_new(&mut self.session, n, tx)) {
                            Ok(w) => self.proc_edit = Some(Box::new(w)),
                            Err(e) => {
                                self.info = Some(e.0);
                                if let Some(c) = &mut self.chart {
                                    c.pending.clear();
                                }
                            }
                        }
                    }
                }
                r
            }
            Module::Manage => self.show_manage(ui),
            Module::Images => self.show_images_module(ui),
        }
    }

    /// The Select Patient window.
    fn show_find(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(find) = &mut self.find else { return Ok(()) };
        if find.grid.is_none() {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            find.grid = Some(self.session.patient_select_grid(&find.found).map_err(|e| e.to_string())?);
        }
        let mut search = find.is_new;
        // FrmPatientSelect's grid takes the columns' widths; the window grows with them, to the screen's width.
        let cols_width: f32 = find.grid.as_ref().map_or(0.0, |g| g.columns.iter().map(|c| c.width as f32).sum());
        let width = (cols_width + 24.0).clamp(720.0, (ctx.content_rect().width() - 60.0).max(720.0));
        let mut chosen: Option<usize> = None;
        let mut close = false;
        let modal = egui::Modal::new(Id::unique("select_patient")).show(ctx, |ui| {
            ui.set_width(width);
            ui.heading("Select Patient");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let label = ui.label("Last name, first name or patient number");
                let r = ui.add(TextEdit::singleline(&mut find.text).desired_width(300.0)).labelled_by(label.id);
                if std::mem::take(&mut find.is_new) {
                    r.request_focus();
                }
                search |= r.changed();
                if entered(ui, &r) && !find.found.is_empty() {
                    chosen = Some(find.selected.unwrap_or(0));
                }
            });
            ui.weak(match find.found.len() {
                0 => "No patients found.".into(),
                MAX_FOUND => format!("The first {MAX_FOUND} are shown. Type more of the name."),
                n => format!("{n} found"),
            });
            let mut grid = Grid::default();
            if let Some(g) = &find.grid {
                grid.columns = g.columns.iter().map(|c| cd_core::grid::GridColumn { heading: c.heading.clone(), width: c.width as f32 }).collect();
                for r in &g.rows {
                    grid.add(r.iter().map(|t| t.clone().into()).collect());
                }
            }
            ui.allocate_ui(egui::vec2(width, 360.0), |ui| {
                let r = widgets::grid(ui, "found", &grid, find.selected);
                if let Some(i) = r.double_clicked {
                    chosen = Some(i);
                } else if let Some(i) = r.clicked {
                    find.selected = Some(i);
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(find.selected.is_some(), Button::new("OK")).clicked() {
                    chosen = find.selected;
                }
                close = ui.button("Cancel").clicked();
            });
        });
        if search {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            let text = find.text.clone();
            find.found = self.session.find_patients(&text).map_err(|e| e.to_string())?;
            find.grid = Some(self.session.patient_select_grid(&find.found).map_err(|e| e.to_string())?);
            find.selected = (!find.found.is_empty()).then_some(0);
        }
        if close || modal.should_close() {
            self.find = None;
            self.pending_slot = None;
            return Ok(());
        }
        let Some(i) = chosen else { return Ok(()) };
        let Some(patient) = find.found.get(i).cloned() else { return Ok(()) };
        self.find = None;
        let pat_num = patient.pat_num;
        self.select_patient(patient)?;
        match self.pending_slot.take() {
            Some((op, at)) => self.continue_appointment(pat_num, op, at),
            None => Ok(()),
        }
    }

    /// The Commlog window (FrmCommItem), for a new entry.
    fn show_commlog(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(form) = &mut self.commlog else { return Ok(()) };
        let Some(patient) = form.patient.as_ref().or(self.patient.as_ref()) else { return Ok(()) };
        let patient = patient.clone();
        let patient = &patient;
        let mut save = false;
        let mut close = false;
        let modal = egui::Modal::new(Id::unique("commlog")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.heading("Communication Item");
            ui.label(format!("{}    {}", patient_lf(patient), Local::now().format("%-m/%-d/%Y %-I:%M %p")));
            ui.add_space(4.0);
            egui::Grid::new("commlog_fields").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Type");
                let name = form.types.iter().find(|d| d.def_num == form.comm_type).map_or("", |d| d.item_name.as_str()).to_string();
                ComboBox::from_id_salt("commlog_type").width(220.0).selected_text(name).show_ui(ui, |ui| {
                    for d in &form.types {
                        ui.selectable_value(&mut form.comm_type, d.def_num, &d.item_name);
                    }
                });
                ui.end_row();
                ui.label("Mode");
                ComboBox::from_id_salt("commlog_mode").width(220.0).selected_text(form.mode.name()).show_ui(ui, |ui| {
                    for m in [CommItemMode::None, CommItemMode::Email, CommItemMode::Mail, CommItemMode::Phone, CommItemMode::InPerson, CommItemMode::Text, CommItemMode::EmailAndText, CommItemMode::PhoneAndText, CommItemMode::Fax] {
                        ui.selectable_value(&mut form.mode, m, m.name());
                    }
                });
                ui.end_row();
                ui.label("Sent or Received");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut form.sent, CommSentOrReceived::Neither, "Neither");
                    ui.radio_value(&mut form.sent, CommSentOrReceived::Sent, "Sent");
                    ui.radio_value(&mut form.sent, CommSentOrReceived::Received, "Received");
                });
                ui.end_row();
            });
            let label = ui.label("Note");
            super::spell::note(ui, &mut form.note, |t| t.desired_rows(8).desired_width(f32::INFINITY)).labelled_by(label.id);
            ui.horizontal(|ui| {
                save = ui.add_enabled(!form.note.trim().is_empty(), Button::new("Save")).clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if save {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            let pat_num = patient.pat_num;
            self.session.save_commlog_as(pat_num, form.comm_type, form.mode, form.sent, form.note.trim()).map_err(|e| e.to_string())?;
            self.commlog = None;
            if let Some(chart) = self.chart.as_mut().filter(|c| c.patient.pat_num == pat_num) {
                chart.refresh(&mut self.session).map_err(|e| e.to_string())?;
            }
            // An open Edit Appointment window lists the new commlog.
            if let Some(form) = &mut self.appt_edit {
                let appt = form.edit.appt.clone();
                form.edit.comm_grid = self.session.appt_comm_grid(&appt, true).map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        // A note is not thrown away by a click beside the window, only by Cancel.
        if close || (modal.should_close() && form.note.trim().is_empty()) {
            self.commlog = None;
        }
        Ok(())
    }

    /// The Edit Appointment window, over the module.
    fn show_appt_edit(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(form) = &mut self.appt_edit else { return Ok(()) };
        let (closed, result) = form.show(ctx, &mut self.session);
        let wants_commlog = std::mem::take(&mut form.wants_commlog);
        let placed = form.edit.is_new || form.schedule_into.is_some();
        let into = form.schedule_into;
        if wants_commlog && self.patient.is_some() {
            self.open_commlog();
        }
        match closed {
            Some(super::appt_edit::Closed::Saved(num)) if self.pin_next_saved => {
                self.appt_edit = None;
                self.pin_next_saved = false;
                self.module = Module::Appointments;
                self.add_to_pinboard(num)?;
                self.after_change()?;
            }
            Some(super::appt_edit::Closed::Saved(num)) => {
                self.appt_edit = None;
                if let Some((op, at)) = into {
                    self.session.move_appt_to_slot(num, op, at).map_err(|e| e.to_string())?;
                }
                if placed {
                    self.place_appointment(num)?;
                }
                if let Some(others) = &mut self.others {
                    others.refresh(&mut self.session).map_err(|e| e.to_string())?;
                }
                self.after_change()?;
            }
            Some(super::appt_edit::Closed::Broken { apt_num, pat_num, proc, to, previous }) => {
                self.appt_edit = None;
                self.start_break_flow(apt_num, pat_num, proc, to, previous)?;
            }
            Some(super::appt_edit::Closed::Cancelled) => {
                self.appt_edit = None;
                self.pin_next_saved = false;
            }
            Some(super::appt_edit::Closed::Deleted) => {
                self.appt_edit = None;
                if let Some(others) = &mut self.others {
                    others.refresh(&mut self.session).map_err(|e| e.to_string())?;
                }
                self.after_change()?;
            }
            None => {}
        }
        result
    }

    /// A double click on an empty slot (ControlApptPanel.OnDoubleClick and ControlAppt's handler): permission, NS blockouts,
    /// then Select Patient with the current patient chosen.
    pub fn start_appointment_at(&mut self, op_num: i64, at: chrono::NaiveDateTime) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        self.session.require(EnumPermType::AppointmentCreate).map_err(|e| e.to_string())?;
        if self.session.no_schedule_blockout(at, op_num, 5, 0).map_err(|e| e.to_string())? {
            return Err("Appointment cannot be created on a blockout marked as 'Block appointment scheduling'".into());
        }
        self.pending_slot = Some((op_num, at));
        let mut find = Find { is_new: true, ..Default::default() };
        if let Some(p) = &self.patient {
            find.found = vec![p.clone()];
            find.selected = Some(0);
        }
        self.find = Some(find);
        Ok(())
    }

    /// The patient is chosen: their other appointments first if they have outstanding ones, else straight to making it.
    fn continue_appointment(&mut self, pat_num: i64, op_num: i64, at: chrono::NaiveDateTime) -> Outcome<()> {
        if self.session.has_outstanding_appts(pat_num).map_err(|e| e.to_string())? {
            let form = super::appts_other::OthersForm::open(&mut self.session, pat_num, Some((op_num, at))).map_err(|e| e.to_string())?;
            if let Some(w) = &form.data.warning {
                self.info = Some(w.clone());
            }
            self.others = Some(Box::new(form));
            return Ok(());
        }
        self.make_appointment(pat_num, op_num, at)
    }

    /// FormApptsOther.MakeAppointment: offers an unscheduled appointment, else a new one.
    pub(super) fn make_appointment(&mut self, pat_num: i64, op_num: i64, at: chrono::NaiveDateTime) -> Outcome<()> {
        let mut unsched = self.session.unsched_appts(pat_num).map_err(|e| e.to_string())?;
        // Pinboard appointments don't count as unscheduled here.
        unsched.retain(|a| !self.schedule.pinboard.iter().any(|p| p.apt_num == a.apt_num));
        if !unsched.is_empty() {
            let yes = if unsched.len() == 1 { AskAction::UseUnscheduled(unsched[0].apt_num, op_num, at) } else { AskAction::Nothing };
            self.ask = Some(Ask {
                text: "This patient has an unscheduled appointment, would you like to use an existing unscheduled appointment?".into(),
                yes,
                no: AskAction::MakeNew(pat_num, op_num, at),
            });
            return Ok(());
        }
        self.new_appointment(pat_num, op_num, at)
    }

    fn new_appointment(&mut self, pat_num: i64, op_num: i64, at: chrono::NaiveDateTime) -> Outcome<()> {
        self.pin_next_saved = op_num == 0;
        let form = super::appt_edit::ApptEditForm::open_new(&mut self.session, pat_num, op_num, at).map_err(|e| e.to_string())?;
        if let Some(n) = &form.edit.notice {
            self.info = Some(n.clone());
        }
        self.appt_edit = Some(Box::new(form));
        Ok(())
    }

    /// ControlAppt's checks after an appointment is placed: a start inside another appointment sends it off the book;
    /// one that runs into the next is shortened.
    fn place_appointment(&mut self, apt_num: i64) -> Outcome<()> {
        let a = self.session.db.select_one::<cd_model::Appointment>(apt_num).map_err(|e| e.to_string())?;
        let Some(a) = a else { return Ok(()) };
        self.schedule.selected_apt = apt_num;
        if !self.session.appt_start_is_free(&a).map_err(|e| e.to_string())? {
            self.session.send_to_unscheduled(apt_num).map_err(|e| e.to_string())?;
            self.info = Some("Appointment start time would overlap another appointment.  Moving appointment to the unscheduled list (the pinboard is not built yet).".into());
            return Ok(());
        }
        if self.session.fit_appt(apt_num).map_err(|e| e.to_string())? {
            self.info = Some("Appointment is too long and would overlap another appointment or blockout.  Automatically shortened to fit.".into());
        }
        Ok(())
    }

    fn show_others(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.appt_edit.is_some() {
            // The Edit Appointment window it opened is on top; this one waits under it.
        }
        let Some(form) = &mut self.others else { return Ok(()) };
        let (action, result) = form.show(ctx, &mut self.session);
        match action {
            Some(super::appts_other::OthersAction::Close) => {
                self.others = None;
            }
            Some(super::appts_other::OthersAction::MakeNew) => {
                let (pat, slot) = (form.data.patient.pat_num, form.slot);
                self.others = None;
                self.session.require(EnumPermType::AppointmentCreate).map_err(|e| e.to_string())?;
                let (op, at) = slot.unwrap_or((0, cd_model::table::MIN_DATETIME));
                return result.and(self.make_appointment(pat, op, at));
            }
            Some(super::appts_other::OthersAction::GoTo(apt_num)) => {
                self.others = None;
                if let Some(a) = self.session.db.select_one::<cd_model::Appointment>(apt_num).map_err(|e| e.to_string())? {
                    if a.apt_date_time.year() < 1880 {
                        return Err("Unable to go to unscheduled appointment.".into());
                    }
                    self.schedule.date = a.apt_date_time.date();
                    self.schedule.selected_apt = apt_num;
                    self.module = Module::Appointments;
                }
            }
            Some(super::appts_other::OthersAction::Pin(apt_num)) => {
                self.others = None;
                self.module = Module::Appointments;
                return result.and(self.add_to_pinboard(apt_num));
            }
            Some(super::appts_other::OthersAction::Recall(pat_num)) => {
                return result.and(self.open_recalls(pat_num));
            }
            Some(super::appts_other::OthersAction::Edit(apt_num)) => {
                let form = super::appt_edit::ApptEditForm::open(&mut self.session, apt_num).map_err(|e| e.to_string())?;
                self.appt_edit = Some(Box::new(form));
            }
            None => {}
        }
        result
    }

    fn show_ask(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(ask) = &self.ask else { return Ok(()) };
        let mut answer = None;
        egui::Modal::new(Id::unique("ask")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(&ask.text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Yes").clicked() {
                    answer = Some(ask.yes);
                }
                if ui.button("No").clicked() {
                    answer = Some(ask.no);
                }
            });
        });
        let Some(action) = answer else { return Ok(()) };
        self.ask = None;
        match action {
            AskAction::UseUnscheduled(apt_num, 0, _) => {
                self.pin_next_saved = true;
                let form = super::appt_edit::ApptEditForm::open(&mut self.session, apt_num).map_err(|e| e.to_string())?;
                self.appt_edit = Some(Box::new(form));
                Ok(())
            }
            AskAction::UseUnscheduled(apt_num, op, at) => {
                let form = super::appt_edit::ApptEditForm::open_unscheduled(&mut self.session, apt_num, op, at).map_err(|e| e.to_string())?;
                self.appt_edit = Some(Box::new(form));
                Ok(())
            }
            AskAction::MakeNew(pat, op, at) => self.new_appointment(pat, op, at),
            AskAction::Nothing => Err("Choosing among several unscheduled appointments is not built yet in this program.".into()),
        }
    }

    fn show_info(&mut self, ctx: &egui::Context) {
        let Some(text) = &self.info else { return };
        let mut ok = false;
        egui::Modal::new(Id::unique("info")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(text);
            ui.add_space(8.0);
            ok = ui.button("OK").clicked();
        });
        if ok {
            self.info = None;
        }
    }

    /// Every two seconds: the signals other workstations wrote, acted on as 24.3's ProcessSignals does for what this
    /// program shows (the appointment book, the selected patient's modules, the spell checker).
    fn poll_signals(&mut self, ctx: &egui::Context) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(2);
        ctx.request_repaint_after(EVERY);
        if self.signals_read.elapsed() < EVERY {
            return;
        }
        self.signals_read = Instant::now();
        if self.last_signal == 0 {
            self.last_signal = self.session.signal_last().unwrap_or(0);
            return;
        }
        let Ok(list) = self.session.signals_since(self.last_signal) else { return };
        let Some(last) = list.last() else { return };
        self.last_signal = last.signal_num;
        use cd_model::InvalidType as T;
        let pat = self.patient.as_ref().map_or(0, |p| p.pat_num);
        let (mut book, mut patient, mut speller) = (false, false, false);
        for s in &list {
            let t = s.i_type;
            if [T::Appointment, T::Schedules, T::Operatories, T::Providers, T::AppointmentTypes, T::Views, T::Defs, T::AllLocal].contains(&t)
                && (s.date_viewing.year() < 1880 || s.date_viewing == self.schedule.date || (t == T::Appointment && s.f_key_type == "PatNum"))
            {
                book = true;
            }
            if pat != 0 && s.f_key == pat && s.f_key_type == "PatNum" {
                patient = true;
            }
            if [T::AccModule, T::TPModule, T::AllLocal].contains(&t) && (s.f_key == 0 || s.f_key == pat) {
                patient = true;
            }
            if t == T::DictCustoms || t == T::Prefs {
                speller = true;
            }
        }
        if book {
            self.schedule.day = None;
        }
        if patient && !self.busy() {
            let _ = self.after_change();
        }
        if speller {
            super::spell::set_speller(self.session.speller().ok());
        }
    }

    /// After a save: the book, the family and the chart show it.
    pub fn after_change(&mut self) -> Outcome<()> {
        self.schedule.day = None;
        self.family = None;
        self.treat_plan = None;
        self.account = None;
        if let Some(chart) = &mut self.chart {
            chart.refresh(&mut self.session).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn open_commlog(&mut self) {
        let types = self.session.comm_types(false).unwrap_or_default();
        let comm_type = self.session.default_comm_type().unwrap_or(0);
        self.commlog = Some(CommlogForm { types, comm_type, mode: CommItemMode::None, sent: CommSentOrReceived::Neither, note: String::new(), patient: None });
    }

    fn show_about(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let modal = egui::Modal::new(Id::unique("about")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("Community Dental");
            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(6.0);
            ui.label("Free software under the GNU Affero General Public License, version 3 or later. See the NOTICE file for the works it is based on and their authors.");
            ui.add_space(6.0);
            ui.button("Close").clicked()
        });
        if modal.inner || modal.should_close() {
            self.about = false;
        }
    }
}

#[allow(dead_code)]
const _: Color32 = BORDER;
