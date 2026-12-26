//! The main window: menu, patient toolbar, module bar, and the module shown (the main window of 24.3).
use super::appts::Schedule;
use super::chart::Chart;
use super::widgets::{self, ACCENT, BORDER};
use super::{Outcome, FINISH_FIRST};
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
    /// Select Patient opened to pick a patient for another window (FrmPatientSelect returning PatNumSelected).
    pub pick_for: Option<PickFor>,
    pub schedule: Schedule,
    pub chart: Option<Box<Chart>>,
    pub family: Option<FamilyModule>,
    pub fam_tools: super::family_tools::State,
    pub treat_plan: Option<Box<super::treat_plan::TreatPlanView>>,
    pub account: Option<Box<super::account::AccountView>>,
    pub commlog: Option<CommlogForm>,
    /// The Communication Item window drawn for `commlog` (its signature box and checks).
    pub commlog_win: Option<Box<super::commlog_edit::CommWin>>,
    /// FrmCommItem on a saved commlog (double-clicked in the progress notes).
    pub comm_saved_win: Option<Box<super::commlog_edit::CommWin>>,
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
    pub bill_setup: super::billing_setup::BillSetupState,
    pub claims_send: Option<Box<super::claims_send::SendState>>,
    pub email: Option<Box<super::email::EmailState>>,
    pub letter_merges: Option<Box<super::letter_merge::LetterMergesState>>,
    pub eras: Option<Box<super::eras::ErasState>>,
    pub rx: Option<Box<super::rx::RxState>>,
    pub rx_manage: Option<Box<super::rx_manage::RxManageState>>,
    pub perio: Option<Box<super::perio::PerioState>>,
    pub reports: Option<Box<super::reports::ReportsState>>,
    pub images: Option<Box<super::images::ImagesState>>,
    pub setup_core: super::setup_core::State,
    pub setup_ins: super::setup_ins::State,
    pub setup_provs: super::setup_provs::State,
    pub setup_appts: super::setup_appts::State,
    pub setup_fees: super::setup_fees::State,
    pub fee_groups: super::fee_groups::State,
    pub setup_security: super::setup_security::State,
    pub setup_clinical: super::setup_clinical::State,
    pub setup_prefs: super::setup_prefs::State,
    pub setup_display: super::setup_display::State,
    pub setup_automation: super::setup_automation::State,
    pub msg_buttons: super::msg_buttons::State,
    pub appt_task: super::appt_task::State,
    pub setup_sheets: super::setup_sheets::State,
    pub setup_misc: super::setup_misc::State,
    pub clinics: super::clinics::State,
    pub bluebook: super::bluebook::State,
    pub screening: super::screening::State,
    pub mounts: super::mounts::State,
    pub sheets_fill: super::sheets_fill::State,
    pub referrals: super::referrals::State,
    pub lists_more: super::lists_more::State,
    pub lists_more2: super::lists_more2::State,
    pub setup_more2: super::setup_more2::State,
    pub appt_lists: super::appt_lists::State,
    pub tools: super::tools::State,
    pub tools_more: super::tools_more::State,
    pub note_tools: super::note_tools::State,
    pub tools_more2: super::tools_more2::State,
    pub school: super::school_tools::State,
    pub acct_more: super::account_more2::State,
    pub discount_plans: super::discount_plans::State,
    pub medical: super::medical::State,
    pub ortho_chart: super::ortho_chart::State,
    pub user_query: super::user_query::State,
    pub patient_add: super::patient_add::State,
    pub recall: Option<Box<super::recall::RecallState>>,
    pub recall_list: Option<Box<super::recall_list::RecallListState>>,
    pub rx_setup: Option<Box<super::rx::RxSetupState>>,
    pub spell_setup: Option<Box<super::spell::SpellSetupState>>,
    pub time_manage: Option<Box<super::time_card::TimeManageWindow>>,
    pub sched_win: Option<Box<super::schedule::ScheduleState>>,
    pub accounting: Option<Box<super::accounting::AcctState>>,
    pub backup: Option<Box<super::backup::BackupState>>,
    pub ins834: Option<Box<super::ins_import834::Ins834State>>,
    pub claim: Option<Box<super::claim::ClaimWindow>>,
    /// Making claims: the $0 procedure question and the NoBillIns notices before anything is written.
    pub claim_create: Option<super::claim::CreatePending>,
    /// The next appointment saved in Edit Appointment goes to the pinboard (Make Appt, Create New Appt without a slot).
    pub pin_next_saved: bool,
    /// Plan Appt's planned appointment in Edit Appointment, and its patient.
    pub tp_planned: Option<(i64, i64)>,
    /// A planned appointment's new appointment opened from the pinboard drop (new one, the pinned planned one).
    pub planned_after: Option<(i64, i64)>,
    /// An appointment dropped in the book, waiting on its questions.
    pub move_flow: Option<super::appt_toolbar::MoveFlow>,
    /// The Edit Adjustment window.
    pub adjust: Option<Box<super::adjust::AdjustForm>>,
    pub adj_multi: Option<Box<super::adj_multi::AdjMultiForm>>,
    pub income_transfer: Option<Box<super::income_transfer::TransferWindow>>,
    /// A message box from the Appointments toolbar.
    pub book_question: Option<super::appt_toolbar::BookQuestion>,
    /// FormApptBreak opened from the Appointments toolbar.
    pub book_break: Option<super::appt_toolbar::BookBreakDialog>,
    /// A slot double-clicked on the book, waiting for the patient to be chosen.
    pub pending_slot: Option<(i64, chrono::NaiveDateTime)>,
    pub ask: Option<Ask>,
    pub unsched_pick: Option<UnschedPick>,
    /// A message to read and close, as the original's message boxes.
    pub info: Option<String>,
    pub about: bool,
    pub log_off_after: Option<Duration>,
    pub last_input: Instant,
    /// The newest signal from other workstations already acted on, and when they were last read.
    pub last_signal: i64,
    pub signals_read: Instant,
    /// Reminder popups when due: the reminders tracked, and when the last signal interval ran.
    pub reminders: cd_core::task_reminders::ReminderTracker,
    /// The main window's patient drop-down, popups, Alerts and the Tasks button's counts.
    pub main_win: super::main_window::State,
    pub reminders_read: Option<Instant>,
    title: String,
    allowed: Vec<Module>,
}

/// The Select Patient window (FrmPatientSelect): its search boxes, check boxes and lists, the patients found and
/// the search-while-typing timer.
#[derive(Default)]
pub(super) struct Find {
    pub setup: Option<cd_core::patient_select::PatSelSetup>,
    pub l_name: String,
    pub f_name: String,
    pub phone: String,
    pub address: String,
    pub city: String,
    pub state: String,
    pub ssn: String,
    pub pat_num: String,
    pub chart: String,
    pub birthdate: String,
    pub sub_id: String,
    pub email: String,
    pub invoice: String,
    pub country: String,
    pub reg_key: String,
    /// 0 is All; else the list's item.
    pub billing: usize,
    pub site: usize,
    /// None is All.
    pub clinic: Option<i64>,
    pub guar_only: bool,
    pub show_inactive: bool,
    pub show_archived: bool,
    pub show_merged: bool,
    pub refresh: bool,
    pub page: i32,
    /// The next search is limited to a page (Get All clears it for one search).
    pub do_limit: bool,
    /// The patient chosen before (the appointment book's double click): searched by last name, shown first.
    pub initial_pat_num: i64,
    pub found: Vec<Patient>,
    pub selected: Option<usize>,
    pub is_new: bool,
    /// The grid for `found`, with the office's Patient Select display fields; made again after each search.
    pub grid: Option<cd_core::patient_select::PatSelGrid>,
    /// "n Records Displayed", with " Out of Many" for a limited search.
    pub label: String,
    pub next_enabled: bool,
    /// When the typing timer started (the window's time), while it runs.
    pub timer: Option<f64>,
    /// Enter picks the selected patient once the grid shows a search's result, else searches.
    pub is_grid_refreshed: bool,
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
    /// Several unscheduled appointments: FormUnschedListPatient picks one (patient, op, time).
    Choose(i64, i64, chrono::NaiveDateTime),
}

/// FormUnschedListPatient: the patient's unscheduled appointments to pick from, for the slot (op, time).
pub(super) struct UnschedPick {
    pub rows: Vec<cd_model::Appointment>,
    pub sel: Option<usize>,
    pub op: i64,
    pub at: chrono::NaiveDateTime,
    pub title: String,
}

pub(super) struct CommlogForm {
    /// (The Communication Item window reads the types itself.)
    #[allow(dead_code)]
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
            pick_for: None,
            schedule: Schedule::new(),
            family: None,
            fam_tools: Default::default(),
            treat_plan: None,
            account: None,
            commlog: None,
            commlog_win: None,
            comm_saved_win: None,
            appt_edit: None,
            others: None,
            break_flow: None,
            adjust: None,
            adj_multi: None,
            income_transfer: None,
            move_flow: None,
            pin_next_saved: false,
            tp_planned: None,
            planned_after: None,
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
            bill_setup: Default::default(),
            claims_send: None,
            email: None,
            letter_merges: None,
            eras: None,
            rx: None,
            rx_manage: None,
            perio: None,
            reports: None,
            images: None,
            setup_core: Default::default(),
            setup_ins: Default::default(),
            setup_provs: Default::default(),
            setup_appts: Default::default(),
            setup_fees: Default::default(),
            fee_groups: Default::default(),
            setup_security: Default::default(),
            setup_clinical: Default::default(),
            setup_prefs: Default::default(),
            setup_display: Default::default(),
            setup_automation: Default::default(),
            msg_buttons: Default::default(),
            appt_task: Default::default(),
            setup_sheets: Default::default(),
            setup_misc: Default::default(),
            clinics: Default::default(),
            bluebook: Default::default(),
            screening: Default::default(),
            mounts: Default::default(),
            sheets_fill: Default::default(),
            referrals: Default::default(),
            lists_more: Default::default(),
            lists_more2: Default::default(),
            setup_more2: Default::default(),
            appt_lists: Default::default(),
            tools: Default::default(),
            tools_more: Default::default(),
            note_tools: Default::default(),
            tools_more2: Default::default(),
            school: Default::default(),
            acct_more: Default::default(),
            discount_plans: Default::default(),
            medical: Default::default(),
            ortho_chart: Default::default(),
            user_query: Default::default(),
            patient_add: Default::default(),
            recall: None,
            recall_list: None,
            rx_setup: None,
            spell_setup: None,
            time_manage: None,
            sched_win: None,
            accounting: None,
            backup: None,
            ins834: None,
            claim: None,
            claim_create: None,
            book_question: None,
            book_break: None,
            pending_slot: None,
            ask: None,
            unsched_pick: None,
            info: None,
            about: false,
            log_off_after: (minutes > 0).then(|| Duration::from_secs(minutes * 60)),
            last_input: Instant::now(),
            last_signal: 0,
            signals_read: Instant::now(),
            reminders: Default::default(),
            main_win: Default::default(),
            reminders_read: None,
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
        let changed = self.patient.as_ref().map(|p| p.pat_num) != Some(patient.pat_num);
        let pat_num = patient.pat_num;
        // FillPatientButton: the drop-down's history and the patient's popups.
        self.main_patient_selected(&patient);
        self.patient = Some(patient);
        // FillPatientButton: the PatientOpen automation when the patient changed.
        if changed {
            self.session.automation_trigger(cd_model::EnumAutomationTrigger::PatientOpen, None, pat_num, 0, &cd_core::automation::TriggerObj::None).map_err(|e| e.0)?;
        }
        Ok(())
    }

    /// A patient added from Select Patient (Add Pt or Add Many) is picked, as if chosen in the list.
    fn patient_add_finish(&mut self, pat_num: i64) -> Outcome<()> {
        self.find = None;
        self.select_patient_num(pat_num)?;
        match self.pending_slot.take() {
            Some((op, at)) => self.continue_appointment(pat_num, op, at),
            None => Ok(()),
        }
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
        // The kiosk window takes the whole screen; nothing else of the program shows or answers while it's up.
        if self.sheets_fill.kiosk.terminal.is_some() {
            return self.sheets_fill_show(ui.ctx()).map(|()| false);
        }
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
        result = result.and(self.show_adj_multi(ui.ctx()));
        result = result.and(self.show_income_transfer(ui.ctx()));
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
        result = result.and(self.show_ins834(ui.ctx()));
        result = result.and(self.show_time_manage(ui.ctx()));
        result = result.and(self.show_time_card(ui.ctx()));
        result = result.and(self.show_supplies(ui.ctx()));
        result = result.and(self.show_tasks(ui.ctx()));
        result = result.and(self.show_billing(ui.ctx()));
        result = result.and(self.show_bill_setup(ui.ctx()));
        result = result.and(self.show_claims_send(ui.ctx()));
        result = result.and(self.show_email(ui.ctx()));
        result = result.and(self.show_letter_merges(ui.ctx()));
        result = result.and(self.show_eras(ui.ctx()));
        result = result.and(self.show_rx(ui.ctx()));
        result = result.and(self.show_rx_manage(ui.ctx()));
        result = result.and(self.show_perio(ui.ctx()));
        result = result.and(self.show_reports(ui.ctx()));
        result = result.and(self.setup_core_show(ui.ctx()));
        result = result.and(self.setup_ins_show(ui.ctx()));
        result = result.and(self.setup_provs_show(ui.ctx()));
        result = result.and(self.setup_appts_show(ui.ctx()));
        result = result.and(self.setup_fees_show(ui.ctx()));
        result = result.and(self.fee_groups_show(ui.ctx()));
        result = result.and(self.setup_security_show(ui.ctx()));
        result = result.and(self.setup_clinical_show(ui.ctx()));
        result = result.and(self.setup_prefs_show(ui.ctx()));
        result = result.and(self.setup_display_show(ui.ctx()));
        result = result.and(self.setup_automation_show(ui.ctx()));
        result = result.and(self.msg_buttons_windows(ui.ctx()));
        result = result.and(self.appt_task_show(ui.ctx()));
        result = result.and(self.main_window_show(ui.ctx()));
        result = result.and(self.setup_sheets_show(ui.ctx()));
        result = result.and(self.setup_misc_show(ui.ctx()));
        result = result.and(self.clinics_show(ui.ctx()));
        result = result.and(self.bluebook_show(ui.ctx()));
        result = result.and(self.mounts_show(ui.ctx()));
        result = result.and(self.referrals_show(ui.ctx()));
        result = result.and(self.lists_more_show(ui.ctx()));
        result = result.and(self.lists_more2_show(ui.ctx()));
        result = result.and(self.setup_more2_show(ui.ctx()));
        result = result.and(self.appt_lists_show(ui.ctx()));
        result = result.and(self.tools_show(ui.ctx()));
        result = result.and(self.tools_more_show(ui.ctx()));
        result = result.and(self.note_tools_show(ui.ctx()));
        result = result.and(self.tools_more2_show(ui.ctx()));
        result = result.and(self.school_show(ui.ctx()));
        result = result.and(self.show_acct_more(ui.ctx()));
        result = result.and(self.discount_plans_show(ui.ctx()));
        result = result.and(self.medical_show(ui.ctx()));
        result = result.and(self.ortho_chart_show(ui.ctx()));
        result = result.and(self.user_query_show(ui.ctx()));
        result = result.and(self.sheets_fill_show(ui.ctx()));
        result = result.and(self.screening_show(ui.ctx()));
        result = result.and(self.family_tools_show(ui.ctx()));
        match self.patient_add_show(ui.ctx()) {
            Ok(Some(n)) => result = result.and(self.patient_add_finish(n)),
            Ok(None) => {}
            Err(e) => result = result.and(Err(e)),
        }
        result = result.and(self.show_recalls(ui.ctx()));
        result = result.and(self.show_recall_list(ui.ctx()));
        result = result.and(self.show_rx_setup(ui.ctx()));
        self.show_spell(ui.ctx());
        self.show_spell_setup(ui.ctx());
        result = result.and(self.show_commlog(ui.ctx()));
        result = result.and(self.show_comm_saved(ui.ctx()));
        result = result.and(self.show_ask(ui.ctx()));
        result = result.and(self.show_unsched_pick(ui.ctx()));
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
                    if !busy {
                        self.file_user_menu(ui);
                        self.file_more2_menu(ui);
                    }
                    if ui.add_enabled(!busy, Button::new("Exit")).on_disabled_hover_text(FINISH_FIRST).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Lists", |ui| {
                    if ui.add_enabled(!busy, Button::new("Recall")).clicked() {
                        open_recall_list = true;
                        ui.close();
                    }
                    if ui.add_enabled(!busy, Button::new("Discount Plans")).clicked() {
                        self.discount_plans_open();
                        ui.close();
                    }
                    if !busy {
                        self.lists_more_menu(ui);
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
                    if ui.add_enabled(!busy, Button::new("Standard Favorites")).clicked() {
                        if let Err(e) = self.open_report_favorites() {
                            self.info = Some(e);
                        }
                        ui.close();
                    }
                    if ui.add_enabled(!busy, Button::new("User Query")).clicked() {
                        if let Err(e) = self.user_query_open() {
                            self.info = Some(e);
                        }
                        ui.close();
                    }
                    if ui.add_enabled(!busy, Button::new("Query Favorites")).clicked() {
                        if let Err(e) = self.user_query_favorites() {
                            self.info = Some(e);
                        }
                        ui.close();
                    }
                    ui.separator();
                    if ui.add_enabled(!busy, Button::new("Unfinalized Payments")).clicked() {
                        if let Err(e) = self.open_unfinalized_pay() {
                            self.info = Some(e);
                        }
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
                        self.fee_groups_menu(ui);
                        self.setup_security_menu(ui, false);
                        self.setup_clinical_menu(ui, false);
                        self.setup_prefs_menu(ui, false);
                        self.setup_display_menu(ui, false);
                        self.setup_automation_menu(ui, false);
                        self.msg_setup_menu(ui);
                        self.setup_sheets_menu(ui, false);
                        self.setup_misc_menu(ui, false);
                        self.setup_more2_menu(ui);
                        self.clinics_setup_menu(ui);
                        self.mounts_menu(ui);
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
                if !busy {
                    self.clinics_main_menu(ui);
                }
                ui.menu_button("Tools", |ui| {
                    self.tools_more_misc_menu(ui, busy);
                    ui.separator();
                    self.tools_menu_top(ui, busy);
                    self.school_cert_menu(ui, busy);
                    self.tools_more_dbm_menu(ui, busy);
                    self.school_eval_menu(ui, busy);
                    self.kiosk_menu(ui, busy);
                    self.tools_menu_mid(ui, busy);
                    self.tools_more2_ortho_menu(ui, busy);
                    // The public health items hide with EasyHidePublicHealth.
                    let hide = self.session.db.pref("EasyHidePublicHealth").ok().flatten().is_some_and(|v| v == "1");
                    if !hide && ui.add_enabled(!busy, Button::new("Public Health Screening")).clicked() {
                        self.screening_open();
                        ui.close();
                    }
                    self.tools_menu_bottom(ui, busy);
                    self.school_wizard_menu(ui, busy);
                });
                self.main_alerts_menu(ui, busy);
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
                self.main_select_patient_button(ui, busy);
                let can_commlog = self.patient.is_some();
                if ui.add_enabled(can_commlog, Button::new("Commlog")).on_hover_text("New Commlog Entry").clicked() {
                    self.open_commlog();
                }
                self.main_email_button(ui, busy);
                if let Some(p) = self.patient.as_ref().map(|p| p.pat_num) {
                    if ui.add_enabled(!busy, Button::new("Letter")).clicked() {
                        self.sheets_fill_letter(p);
                    }
                    // The Letter button's menu: the patient's referrals, each making a referral letter.
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.menu_button("v", |ui| {
                            if ui.button("Merge").clicked() {
                                if let Err(e) = self.open_letter_merges(p) {
                                    self.info = Some(e);
                                }
                                ui.close();
                            }
                            ui.separator();
                            ui.label("Referrals:");
                            for r in self.sheets_fill_letter_referrals(p) {
                                if ui.button(&r.text).clicked() {
                                    self.sheets_fill_referral_letter(p, r.referral_num);
                                    ui.close();
                                }
                            }
                        });
                    });
                    if ui.add_enabled(!busy, Button::new("Forms")).clicked() {
                        self.sheets_fill_open(p);
                    }
                }
                self.main_tasks_button(ui, busy);
                self.main_label_button(ui, busy);
                self.main_popups_button(ui, busy);
                if self.module == Module::Chart {
                    if let Some(p) = self.patient.as_ref().map(|p| p.pat_num) {
                        if ui.add_enabled(!busy, Button::new("Rx")).on_hover_text("New Prescription").clicked() {
                            if let Err(e) = self.open_rx_select(p) {
                                self.info = Some(e);
                            }
                        }
                        // The Rx button's menu: Rx Manage.
                        ui.add_enabled_ui(!busy, |ui| {
                            ui.menu_button("v", |ui| {
                                if ui.button("Rx Manage").clicked() {
                                    if let Err(e) = self.open_rx_manage(p) {
                                        self.info = Some(e);
                                    }
                                    ui.close();
                                }
                            });
                        });
                        if ui.add_enabled(!busy, Button::new("Exam Sheet")).clicked() {
                            self.sheets_fill_exams(p);
                        }
                        if ui.add_enabled(!busy, Button::new("Perio Chart")).clicked() {
                            if let Err(e) = self.open_perio(p) {
                                self.info = Some(e);
                            }
                        }
                        // The ortho chart button (OrthoShowInChart), named after the first tab, with the other tabs in its menu.
                        if let Some((caption, more)) = self.ortho_chart_button() {
                            if ui.add_enabled(!busy, Button::new(&caption)).clicked() {
                                self.ortho_chart_open(p, 0);
                            }
                            if !more.is_empty() {
                                ui.add_enabled_ui(!busy, |ui| {
                                    ui.menu_button("v", |ui| {
                                        for (i, t) in more.iter().enumerate() {
                                            if ui.button(t).clicked() {
                                                self.ortho_chart_open(p, i + 1);
                                                ui.close();
                                            }
                                        }
                                    });
                                });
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
            // The message buttons (24.3's light signal grid under the module bar).
            if let Err(e) = self.light_grid_show(ui) {
                *result = Err(e);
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
                if let Err(e) = self.chart_pt_info_after() {
                    self.info = Some(e);
                }
                if let Err(e) = self.chart_tabs_after() {
                    self.info = Some(e);
                }
                if let Some(m) = self.chart.as_mut().and_then(|c| c.not_built_note.take()) {
                    self.info = Some(m);
                }
                if let Some(n) = self.chart.as_mut().and_then(|c| c.open_rx.take()) {
                    if let Err(e) = self.open_rx_edit(n) {
                        self.info = Some(e);
                    }
                }
                if let Some(n) = self.chart.as_mut().and_then(|c| c.open_comm.take()) {
                    match self.session.db.select_one::<cd_model::Commlog>(n) {
                        Ok(Some(c)) => match super::commlog_edit::CommWin::open(&mut self.session, c, false) {
                            Ok(w) => self.comm_saved_win = Some(Box::new(w)),
                            Err(e) => self.info = Some(e),
                        },
                        _ => self.info = Some("This commlog has been deleted by another user.".into()),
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
                // ProcEditRequireAutoCodes: Edit Procedure for a typed code's procedure given a No, before the next one.
                if self.proc_edit.is_none() {
                    if let Some((n, tx)) = self.chart.as_mut().and_then(|c| c.edit_no_request.take()) {
                        match super::proc_edit::ProcEditWindow::open_auto_no(&mut self.session, n, super::proc_edit::AutoNoNext::Quick(tx)) {
                            Ok(w) => self.proc_edit = Some(Box::new(w)),
                            Err(e) => {
                                self.info = Some(e.0);
                                if let Some(c) = &mut self.chart {
                                    c.typed_resume = None;
                                }
                            }
                        }
                    }
                }
                // The auto code question of the procedure about to open in Edit Procedure, once answered.
                if self.proc_edit.is_none() {
                    if let Some(ans) = self.chart.as_mut().and_then(|c| c.auto_pending_answer.take()) {
                        if let Some((p, tx, _)) = self.chart.as_mut().and_then(|c| c.auto_pending.take()) {
                            let pat = self.chart.as_ref().map_or(0, |c| c.patient.pat_num);
                            let tx = tx.answered(vec![ans]);
                            let charted = self.session.chart_pending(pat, p, &tx);
                            if let (Ok(n), Some(run)) = (&charted, self.chart.as_mut().and_then(|c| c.button_run.as_mut())) {
                                run.charted_procs.push(*n);
                            }
                            // A No with ProcEditRequireAutoCodes: Edit Procedure with the panel's status first.
                            let no = !tx.auto_no.borrow().is_empty();
                            match charted.and_then(|n| if no { super::proc_edit::ProcEditWindow::open_auto_no(&mut self.session, n, super::proc_edit::AutoNoNext::Pending(tx.answered(vec![]))) } else { super::proc_edit::ProcEditWindow::open_new(&mut self.session, n, tx.answered(vec![])) }) {
                                Ok(w) => self.proc_edit = Some(Box::new(w)),
                                Err(e) => self.info = Some(e.0),
                            }
                        }
                    }
                }
                let asking = self.chart.as_ref().is_some_and(|c| c.auto_pending.is_some() || c.auto_ask.is_some());
                // A procedure button click in progress: on to its next procedure that needs the window, or its end.
                if self.proc_edit.is_none() && !asking {
                    if let Some(mut run) = self.chart.as_mut().and_then(|c| c.button_run.take()) {
                        let pat = self.chart.as_ref().map_or(0, |c| c.patient.pat_num);
                        match self.session.button_run_next(&mut run) {
                            Ok(cd_core::proc_buttons::RunStep::Window(p)) => {
                                let tx = run.tx.answered(vec![]);
                                match self.session.chart_pending_question(pat, &p, tx.status) {
                                    Ok(Some(q)) => {
                                        if let Some(c) = &mut self.chart {
                                            c.auto_pending = Some((p, tx, q));
                                        }
                                    }
                                    Ok(None) => match self.session.chart_pending(pat, p, &tx).and_then(|n| {
                                        run.charted_procs.push(n);
                                        super::proc_edit::ProcEditWindow::open_new(&mut self.session, n, tx)
                                    }) {
                                        Ok(w) => self.proc_edit = Some(Box::new(w)),
                                        Err(e) => run.messages.push(e.0),
                                    },
                                    Err(e) => run.messages.push(e.0),
                                }
                                if let Some(c) = &mut self.chart {
                                    c.button_run = Some(run);
                                }
                            }
                            Ok(cd_core::proc_buttons::RunStep::EditNo(n)) => {
                                let tx = run.tx.answered(vec![]);
                                match super::proc_edit::ProcEditWindow::open_auto_no(&mut self.session, n, super::proc_edit::AutoNoNext::Quick(tx)) {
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
                let asking = self.chart.as_ref().is_some_and(|c| c.auto_pending.is_some() || c.auto_ask.is_some());
                if self.proc_edit.is_none() && !asking {
                    if let Some((p, tx, pat)) = self.chart.as_mut().and_then(|c| Some((c.pending.pop_front()?, c.pending_tx.clone()?, c.patient.pat_num))) {
                        let tx = tx.answered(vec![]);
                        let opened = match self.session.chart_pending_question(pat, &p, tx.status) {
                            Ok(Some(q)) => {
                                if let Some(c) = &mut self.chart {
                                    c.auto_pending = Some((p, tx, q));
                                }
                                Ok(())
                            }
                            Ok(None) => self.session.chart_pending(pat, p, &tx).and_then(|n| super::proc_edit::ProcEditWindow::open_new(&mut self.session, n, tx)).map(|w| self.proc_edit = Some(Box::new(w))),
                            Err(e) => Err(e),
                        };
                        if let Err(e) = opened {
                            self.info = Some(e.0);
                            if let Some(c) = &mut self.chart {
                                c.pending.clear();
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

    /// The Select Patient window (FrmPatientSelect).
    fn show_find(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.patient_add.edit.is_some() || self.patient_add.family.is_some() {
            // Add Pt's edit window or Add Family is open over it; this window waits, hidden, until it closes.
            return Ok(());
        }
        let Some(find) = &mut self.find else { return Ok(()) };
        let now = ctx.input(|i| i.time);
        // What happens this frame: a search (ignoring the refresh box or not), the computer's search mode saved, a patient picked.
        let mut run: Option<bool> = None;
        let mut save_mode: Option<bool> = None;
        let mut chosen: Option<usize> = None;
        let mut ok_clicked = false;
        let mut close = false;
        // Add Pt (false) or Add Many (true), after the window is drawn.
        let mut add: Option<bool> = None;
        if find.setup.is_none() {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            let setup = self.session.patient_select_setup().map_err(|e| e.to_string())?;
            find.show_inactive = setup.show_inactive;
            find.refresh = setup.refresh_checked;
            // comboClinic: All at headquarters, else the clinic this workstation works in.
            if setup.clinics_enabled {
                let cur = cd_core::clinics::current();
                find.clinic = if cur == 0 { None } else { Some(cur) };
            }
            find.page = 1;
            find.do_limit = true;
            find.show_merged = false;
            find.label = "0 Records Displayed".into();
            find.grid = Some(self.session.patient_select_grid(&[]).map_err(|e| e.to_string())?);
            if find.initial_pat_num != 0 {
                if let Some(p) = self.session.db.select_one::<Patient>(find.initial_pat_num).map_err(|e| e.to_string())? {
                    find.l_name = p.l_name;
                }
                run = Some(true);
            } else if find.refresh && (setup.search_empty || find_char_count(find) > 0) {
                run = Some(true);
            }
            find.setup = Some(setup);
        }
        let setup = find.setup.clone().unwrap_or_default();
        // The typing timer (FilterControlsAndAction): it fires once the pause has passed since the last change.
        if let Some(t) = find.timer {
            let wait = setup.pause_ms as f64 / 1000.0;
            if now - t >= wait {
                find.timer = None;
                find.page = 1;
                run = run.or(Some(false));
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(wait - (now - t)));
            }
        }
        let cols_width: f32 = find.grid.as_ref().map_or(0.0, |g| g.columns.iter().map(|c| c.width as f32).sum());
        let width = (cols_width + 24.0 + 280.0).clamp(980.0, (ctx.content_rect().width() - 60.0).max(980.0));
        let height = (ctx.content_rect().height() - 120.0).clamp(420.0, 640.0);
        let mut text_changed = false;
        let mut immediate = false;
        let modal = egui::Modal::new(Id::unique("select_patient")).show(ctx, |ui| {
            ui.set_width(width);
            ui.heading("Select Patient");
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    let mut grid = Grid::default();
                    if let Some(g) = &find.grid {
                        grid.columns = g.columns.iter().map(|c| cd_core::grid::GridColumn { heading: c.heading.clone(), width: c.width as f32 }).collect();
                        for r in &g.rows {
                            grid.add(r.iter().map(|t| t.clone().into()).collect());
                        }
                    }
                    ui.allocate_ui(egui::vec2(width - 280.0, height - 60.0), |ui| {
                        let r = widgets::grid(ui, "found", &grid, find.selected);
                        if let Some(i) = r.double_clicked {
                            find.selected = Some(i);
                            chosen = Some(i);
                        } else if let Some(i) = r.clicked {
                            find.selected = Some(i);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(&find.label);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("OK").clicked() {
                                ok_clicked = true;
                            }
                            if ui.add_enabled(find.next_enabled, Button::new("Next 40")).clicked() {
                                find.page += 1;
                                run = Some(false);
                            }
                            if ui.add_enabled(find.page > 1, Button::new("Previous 40")).clicked() {
                                find.page -= 1;
                                run = Some(false);
                            }
                        });
                    });
                });
                ui.vertical(|ui| {
                    ui.set_width(262.0);
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(250.0);
                        ui.label(RichText::new("Search by:").strong());
                        ui.weak("Hint: enter values in multiple boxes.");
                        let field = |ui: &mut egui::Ui, label: &str, text: &mut String| -> bool {
                            ui.horizontal(|ui| {
                                let l = ui.add_sized([140.0, 18.0], egui::Label::new(label));
                                let r = ui.add(TextEdit::singleline(text).desired_width(96.0)).labelled_by(l.id);
                                r.changed()
                            })
                            .inner
                        };
                        let first = ui.horizontal(|ui| {
                            let l = ui.add_sized([140.0, 18.0], egui::Label::new("Last Name"));
                            ui.add(TextEdit::singleline(&mut find.l_name).desired_width(96.0)).labelled_by(l.id)
                        });
                        if std::mem::take(&mut find.is_new) {
                            first.inner.request_focus();
                        }
                        text_changed |= first.inner.changed();
                        text_changed |= field(ui, "First Name", &mut find.f_name);
                        if field(ui, "Phone (any)", &mut find.phone) {
                            // PatientL.ValidPhone_TextChanged: the phone is formatted as it is typed.
                            find.phone = cd_core::setup_ins::phone_auto_format(&find.phone);
                            text_changed = true;
                        }
                        text_changed |= field(ui, "Address", &mut find.address);
                        text_changed |= field(ui, "City", &mut find.city);
                        text_changed |= field(ui, "State", &mut find.state);
                        text_changed |= field(ui, "SSN", &mut find.ssn);
                        text_changed |= field(ui, "Patient Number", &mut find.pat_num);
                        text_changed |= field(ui, "Chart Number", &mut find.chart);
                        text_changed |= field(ui, "Birthdate", &mut find.birthdate);
                        text_changed |= field(ui, "Subscriber ID", &mut find.sub_id);
                        text_changed |= field(ui, "E-mail", &mut find.email);
                        text_changed |= field(ui, "Invoice Number", &mut find.invoice);
                        if setup.country_visible {
                            text_changed |= field(ui, "Country", &mut find.country);
                        }
                        if setup.reg_key_visible {
                            text_changed |= field(ui, "RegKey", &mut find.reg_key);
                        }
                        ui.horizontal(|ui| {
                            ui.add_sized([86.0, 18.0], egui::Label::new("Billing Type"));
                            let current = if find.billing == 0 { "All".to_string() } else { setup.billing_types.get(find.billing - 1).map(|b| b.1.clone()).unwrap_or_default() };
                            ComboBox::from_id_salt("ps_billing").width(150.0).selected_text(current).show_ui(ui, |ui| {
                                immediate |= ui.selectable_value(&mut find.billing, 0, "All").clicked();
                                for (i, b) in setup.billing_types.iter().enumerate() {
                                    immediate |= ui.selectable_value(&mut find.billing, i + 1, &b.1).clicked();
                                }
                            });
                        });
                        if setup.site_visible {
                            ui.horizontal(|ui| {
                                ui.add_sized([86.0, 18.0], egui::Label::new("Site"));
                                let current = if find.site == 0 { "All".to_string() } else { setup.sites.get(find.site - 1).map(|b| b.1.clone()).unwrap_or_default() };
                                ComboBox::from_id_salt("ps_site").width(150.0).selected_text(current).show_ui(ui, |ui| {
                                    immediate |= ui.selectable_value(&mut find.site, 0, "All").clicked();
                                    for (i, b) in setup.sites.iter().enumerate() {
                                        immediate |= ui.selectable_value(&mut find.site, i + 1, &b.1).clicked();
                                    }
                                });
                            });
                        }
                        if setup.clinics_enabled {
                            ui.horizontal(|ui| {
                                ui.add_sized([46.0, 18.0], egui::Label::new("Clinic"));
                                let current = match find.clinic {
                                    None => "All".to_string(),
                                    Some(n) => setup.clinics.iter().find(|c| c.0 == n).map(|c| c.1.clone()).unwrap_or_default(),
                                };
                                ComboBox::from_id_salt("ps_clinic").width(190.0).selected_text(current).show_ui(ui, |ui| {
                                    immediate |= ui.selectable_value(&mut find.clinic, None, "All").clicked();
                                    for c in setup.clinics.iter().filter(|c| !c.2) {
                                        immediate |= ui.selectable_value(&mut find.clinic, Some(c.0), &c.1).clicked();
                                    }
                                });
                            });
                        }
                        immediate |= ui.checkbox(&mut find.guar_only, "Guarantors Only").clicked();
                        immediate |= ui.checkbox(&mut find.show_inactive, "Show Inactive Patients").clicked();
                        if ui.checkbox(&mut find.show_archived, "Show Archived/Deceased/Hidden Clinics").clicked() {
                            // checkShowArchived_Click: Show Merged Patients is offered only with archived patients shown.
                            find.do_limit = true;
                            immediate = true;
                        }
                        if find.show_archived {
                            immediate |= ui.checkbox(&mut find.show_merged, "Show Merged Patients").clicked();
                        }
                    });
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(250.0);
                        ui.label(RichText::new("Search").strong());
                        ui.horizontal(|ui| {
                            if ui.button("Search").clicked() {
                                find.do_limit = true;
                                find.page = 1;
                                run = Some(true);
                            }
                            if setup.get_all_visible && ui.button("Get All").clicked() {
                                find.do_limit = false;
                                find.page = 1;
                                run = Some(true);
                            }
                        });
                        let r = ui.add_enabled(setup.refresh_enabled, egui::Checkbox::new(&mut find.refresh, "Refresh while typing"));
                        if r.clicked() {
                            save_mode = Some(find.refresh);
                        }
                    });
                    if setup.can_add_visible {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.set_width(250.0);
                            ui.label(RichText::new("Add New Family:").strong());
                            ui.horizontal(|ui| {
                                if ui.button("Add Pt").clicked() {
                                    add = Some(false);
                                }
                                if ui.button("Add Many").clicked() {
                                    add = Some(true);
                                }
                            });
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
            // FrmPatientSelect_KeyDown: Enter picks the patient once the grid shows a search's result, else searches.
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) && run.is_none() && chosen.is_none() {
                if find.is_grid_refreshed {
                    ok_clicked = true;
                } else {
                    find.do_limit = true;
                    find.page = 1;
                    run = Some(true);
                }
            }
        });
        if text_changed {
            // Control_Changed: with a minimum, the timer waits for enough characters in all the boxes.
            if setup.min_chars == 0 || find_char_count(find) >= setup.min_chars {
                find.timer = Some(now);
                ctx.request_repaint_after(Duration::from_millis(setup.pause_ms));
            }
        }
        if immediate {
            // Control_ChangedImmediate: no waiting, the first page.
            find.timer = None;
            find.page = 1;
            run = run.or(Some(false));
        }
        if let Some(refresh) = save_mode {
            self.session.patient_select_save_mode(refresh).map_err(|e| e.to_string())?;
            if refresh && (setup.search_empty || find_char_count(find) > 0) {
                find.do_limit = true;
                find.page = 1;
                run = Some(false);
            }
        }
        if let Some(ignore_refresh) = run {
            // RefreshFromDb: with the refresh box off, only Search and Get All search; the grid stays as it was.
            find.is_grid_refreshed = false;
            if find.refresh || ignore_refresh {
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                let columns = self.session.patient_select_columns().map_err(|e| e.to_string())?;
                let q = find_params(find, &setup, &columns);
                let mut found = self.session.patient_search(&q).map_err(|e| e.to_string())?;
                find.label = format!("{} Records Displayed{}", found.patients.len(), if find.do_limit { " Out of Many" } else { "" });
                if find.initial_pat_num != 0 && find.do_limit {
                    // The patient chosen before comes first from the query; the grid is sorted by name again.
                    found.patients.sort_by(|a, b| a.l_name.cmp(&b.l_name).then(a.f_name.cmp(&b.f_name)));
                }
                find.grid = Some(self.session.patient_select_grid_found(&found, find.do_limit).map_err(|e| e.to_string())?);
                find.found = found.patients;
                find.selected = (!find.found.is_empty()).then_some(0);
                if let Some(i) = find.found.iter().position(|p| p.pat_num == find.initial_pat_num) {
                    find.selected = Some(i);
                }
                find.next_enabled = find.found.len() >= 40 && find.do_limit;
                find.do_limit = true;
                find.is_grid_refreshed = true;
            }
        }
        if let Some(many) = add {
            return if many { self.add_many_click() } else { self.add_pt_click() };
        }
        if ok_clicked {
            if find.selected.is_none() {
                return Err("Please select a patient first.".into());
            }
            chosen = find.selected;
        }
        if close || modal.should_close() {
            self.find = None;
            self.pending_slot = None;
            self.pick_for = None;
            return Ok(());
        }
        let Some(i) = chosen else { return Ok(()) };
        let Some(patient) = find.found.get(i).cloned() else { return Ok(()) };
        if !self.session.patient_select_allowed(&patient).map_err(|e| e.to_string())? {
            return Err("This patient is assigned to a clinic that you are not authorized for. Contact an Administrator to grant you access or to create an appointment in your clinic to avoid patient duplication.".into());
        }
        self.find = None;
        let pat_num = patient.pat_num;
        if let Some(pick) = self.pick_for.take() {
            return self.patient_picked(pick, pat_num);
        }
        self.select_patient(patient)?;
        match self.pending_slot.take() {
            Some((op, at)) => self.continue_appointment(pat_num, op, at),
            None => Ok(()),
        }
    }

    /// The Commlog window (FrmCommItem), for a new entry: the form's type, mode, direction and note are what the window
    /// edits (copied in before it draws and back after).
    fn show_commlog(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(form) = &mut self.commlog else {
            self.commlog_win = None;
            return Ok(());
        };
        let Some(patient) = form.patient.as_ref().or(self.patient.as_ref()) else { return Ok(()) };
        let pat_num = patient.pat_num;
        if self.commlog_win.is_none() {
            let c = cd_model::Commlog {
                pat_num,
                comm_date_time: Local::now().naive_local(),
                comm_type: form.comm_type,
                mode: form.mode,
                sent_or_received: form.sent,
                note: form.note.clone(),
                user_num: self.session.user.user_num,
                ..Default::default()
            };
            match super::commlog_edit::CommWin::open(&mut self.session, c, true) {
                Ok(w) => self.commlog_win = Some(Box::new(w)),
                Err(e) => {
                    self.commlog = None;
                    return Err(e);
                }
            }
        }
        let w = self.commlog_win.as_mut().unwrap();
        w.edit.type_idx = w.edit.types.iter().position(|d| d.def_num == form.comm_type);
        w.edit.mode = form.mode.0 as usize;
        w.edit.sent = form.sent.0 as usize;
        w.edit.note = form.note.clone();
        let closed = super::commlog_edit::show(ctx, &mut self.session, w);
        form.comm_type = w.edit.type_idx.and_then(|i| w.edit.types.get(i)).map_or(0, |d| d.def_num);
        form.mode = CommItemMode(w.edit.mode as i64);
        form.sent = CommSentOrReceived(w.edit.sent as i64);
        form.note = w.edit.note.clone();
        let Some(closed) = closed else { return Ok(()) };
        self.commlog = None;
        self.commlog_win = None;
        if let super::commlog_edit::CommClosed::Saved(_) = closed {
            if let Some(chart) = self.chart.as_mut().filter(|c| c.patient.pat_num == pat_num) {
                chart.refresh(&mut self.session).map_err(|e| e.to_string())?;
            }
            if let Some(acct) = self.account.as_mut().filter(|a| a.data.family.iter().any(|p| p.pat_num == pat_num)) {
                acct.fill(&mut self.session).map_err(|e| e.to_string())?;
            }
            // An open Edit Appointment window lists the new commlog.
            if let Some(form) = &mut self.appt_edit {
                let appt = form.edit.appt.clone();
                form.edit.comm_grid = self.session.appt_comm_grid(&appt, true).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    /// FrmCommItem on a saved commlog; the Chart is read again after Save or Delete.
    fn show_comm_saved(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = &mut self.comm_saved_win else { return Ok(()) };
        let pat_num = w.edit.commlog.pat_num;
        let Some(closed) = super::commlog_edit::show(ctx, &mut self.session, w) else { return Ok(()) };
        self.comm_saved_win = None;
        if !matches!(closed, super::commlog_edit::CommClosed::Cancelled) {
            if let Some(chart) = self.chart.as_mut().filter(|c| c.patient.pat_num == pat_num) {
                chart.refresh(&mut self.session).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    /// The Edit Appointment window, over the module.
    fn show_appt_edit(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(form) = &mut self.appt_edit else { return Ok(()) };
        let (closed, result) = form.show(ctx, &mut self.session);
        let wants_commlog = std::mem::take(&mut form.wants_commlog);
        let wants_task = std::mem::take(&mut form.wants_task).then_some(form.edit.appt.apt_num);
        let placed = form.edit.is_new || form.schedule_into.is_some();
        let into = form.schedule_into;
        let pin_clicked = form.pin_clicked;
        if wants_commlog && self.patient.is_some() {
            self.open_commlog();
        }
        if let Some(apt) = wants_task {
            self.appt_task_start(apt)?;
        }
        if self.tp_planned.is_some() {
            match &closed {
                Some(super::appt_edit::Closed::Saved(num)) if self.tp_planned.is_some_and(|p| p.0 == *num) && !pin_clicked => {
                    let num = *num;
                    self.appt_edit = None;
                    self.tp_planned_closed(Some(num))?;
                    return self.after_change();
                }
                Some(_) => self.tp_planned_closed(None)?,
                None => {}
            }
        }
        match closed {
            Some(super::appt_edit::Closed::Saved(num)) if self.pin_next_saved || pin_clicked => {
                self.appt_edit = None;
                self.pin_next_saved = false;
                self.module = Module::Appointments;
                self.add_to_pinboard(num)?;
                self.after_change()?;
            }
            Some(super::appt_edit::Closed::Saved(num)) if self.planned_after.is_some_and(|p| p.0 == num) => {
                // The rest of the pinboard drop, then off the pinboard.
                self.appt_edit = None;
                let pinned = self.planned_after.take().map_or(0, |p| p.1);
                self.session.planned_after_edit(num).map_err(|e| e.to_string())?;
                self.schedule.pinboard.retain(|p| p.apt_num != pinned);
                self.schedule.pin_selected = self.schedule.pinboard.len().checked_sub(1);
                self.schedule.selected_apt = num;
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
                if self.planned_after.take().is_some() {
                    self.after_change()?;
                }
            }
            Some(super::appt_edit::Closed::Deleted) => {
                self.appt_edit = None;
                self.planned_after = None;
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
            // ControlAppt: FrmPatientSelect.PatNumInitial.
            find.initial_pat_num = p.pat_num;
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
            let yes = if unsched.len() == 1 { AskAction::UseUnscheduled(unsched[0].apt_num, op_num, at) } else { AskAction::Choose(pat_num, op_num, at) };
            self.ask = Some(Ask {
                text: "This patient has an unscheduled appointment, would you like to use an existing unscheduled appointment?".into(),
                yes,
                no: AskAction::MakeNew(pat_num, op_num, at),
            });
            return Ok(());
        }
        self.new_appointment(pat_num, op_num, at)
    }

    pub(super) fn new_appointment(&mut self, pat_num: i64, op_num: i64, at: chrono::NaiveDateTime) -> Outcome<()> {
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
            self.info = Some("Appointment start time would overlap another appointment.  Moving appointment to pinboard.".into());
            self.session.send_to_unscheduled(apt_num).map_err(|e| e.to_string())?;
            self.add_to_pinboard(apt_num)?;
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
            Some(super::appts_other::OthersAction::SchedRecall) | Some(super::appts_other::OthersAction::SchedFamily) => {
                let family = matches!(action, Some(super::appts_other::OthersAction::SchedFamily));
                let (pat, slot) = (form.data.patient.pat_num, form.slot);
                let made = if family { self.session.others_schedule_family(pat) } else { self.session.others_schedule_recall(pat, slot) };
                let made = made.map_err(|e| e.0)?;
                self.info = made.notice.clone();
                if made.apt_nums.is_empty() {
                    return result;
                }
                self.others = None;
                self.module = Module::Appointments;
                if made.scheduled {
                    // OtherResult.CreateNew: the appointment is on the clicked spot.
                    if let Some(a) = self.session.db.select_one::<cd_model::Appointment>(made.apt_nums[0]).map_err(|e| e.to_string())? {
                        self.schedule.date = a.apt_date_time.date();
                        self.schedule.selected_apt = a.apt_num;
                    }
                } else {
                    for n in &made.apt_nums {
                        self.add_to_pinboard(*n)?;
                    }
                    if let Some(d) = made.date {
                        self.schedule.date = d;
                    }
                }
                self.after_change()?;
            }
            Some(super::appts_other::OthersAction::Note) => {
                let (pat, slot) = (form.data.patient.pat_num, form.slot);
                let num = self.session.others_new_note(pat, slot).map_err(|e| e.0)?;
                self.others = None;
                self.module = Module::Appointments;
                // OK: to the pinboard (NewToPinBoard), or on the clicked spot (CreateNew).
                self.pin_next_saved = slot.is_none();
                let form = super::appt_edit::ApptEditForm::open_inserted_new(&mut self.session, num).map_err(|e| e.to_string())?;
                self.appt_edit = Some(Box::new(form));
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
            AskAction::Choose(pat, op, at) => {
                let rows = self.session.unsched_appts(pat).map_err(|e| e.to_string())?;
                let p = self.session.db.select_one::<cd_model::Patient>(pat).map_err(|e| e.to_string())?.unwrap_or_default();
                self.unsched_pick = Some(UnschedPick { rows, sel: None, op, at, title: format!(" {}", cd_core::format::patient_lf(&p)) });
                Ok(())
            }
        }
    }

    /// FormUnschedListPatient: pick the unscheduled appointment to use (OK or double-click); Cancel does nothing.
    fn show_unsched_pick(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(pick) = &mut self.unsched_pick else { return Ok(()) };
        let (mut ok, mut cancel, mut msg) = (false, false, None);
        egui::Modal::new(Id::unique("unsched_pick")).show(ctx, |ui| {
            ui.set_width(720.0);
            ui.label(RichText::new(&pick.title).strong());
            let mut g = cd_core::grid::Grid::new("", &[("Date", 65.0), ("AptStatus", 90.0), ("UnschedStatus", 110.0), ("Prov", 80.0), ("Procedures", 150.0), ("Notes", 200.0)]);
            for a in &pick.rows {
                let prov = self.session.db.select_one::<cd_model::Provider>(a.prov_num).ok().flatten().map(|p| p.abbr).unwrap_or_default();
                // UnschedStatus.ToString(): the definition's number, as 24.3 shows it.
                g.add(cd_core::grid::cells([cd_core::format::short_date(a.apt_date_time.date()), a.apt_status.name().to_string(), a.unsched_status.to_string(), prov, a.proc_descript.clone(), a.note.clone()]));
            }
            let r = super::widgets::grid_with_room(ui, "unsched_pick_grid", &g, 40.0, 420.0, |i| pick.sel == Some(i));
            if let Some(i) = r.clicked {
                pick.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                pick.sel = Some(i);
                ok = true;
            }
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    if pick.sel.is_none() {
                        msg = Some("Please select an unscheduled appointment to use.".to_string());
                    } else {
                        ok = true;
                    }
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        if let Some(m) = msg {
            self.info = Some(m);
            return Ok(());
        }
        if cancel {
            self.unsched_pick = None;
            return Ok(());
        }
        if ok {
            let pick = self.unsched_pick.take().unwrap();
            let apt_num = pick.rows[pick.sel.unwrap()].apt_num;
            if pick.op == 0 {
                self.pin_next_saved = true;
                let form = super::appt_edit::ApptEditForm::open(&mut self.session, apt_num).map_err(|e| e.to_string())?;
                self.appt_edit = Some(Box::new(form));
            } else {
                let form = super::appt_edit::ApptEditForm::open_unscheduled(&mut self.session, apt_num, pick.op, pick.at).map_err(|e| e.to_string())?;
                self.appt_edit = Some(Box::new(form));
            }
        }
        Ok(())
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

    /// The signal interval (ProcessSigsIntervalInSecs; 0 turns signal processing off in 24.3): reminders that fell
    /// due pop up, each in a task window (the Tasks window opens to hold them).
    pub(super) fn reminder_tick(&mut self) {
        let secs = self.session.db.pref("ProcessSigsIntervalInSecs").ok().flatten().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
        if secs == 0 || self.reminders_read.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(secs)) {
            return;
        }
        self.reminders_read = Some(Instant::now());
        let open_tasks: Vec<i64> = self.tasks.as_ref().map_or(vec![], |t| t.edits.iter().map(|w| w.e.task.task_num).collect());
        if let Ok(pops) = self.session.task_reminders_tick(&mut self.reminders, &open_tasks) {
            if !pops.is_empty() && (self.tasks.is_some() || self.open_tasks().is_ok()) {
                for e in pops {
                    let _ = self.tasks_push_edit(e);
                }
            }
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
        let _ = self.session.task_reminders_update(&mut self.reminders, &list);
        self.reminder_tick();
        let Some(last) = list.last() else { return };
        self.last_signal = last.signal_num;
        self.light_grid_signals(&list);
        // Task popups (TaskPopupHelper): the Tasks window opens to hold them.
        let open_tasks: Vec<i64> = self.tasks.as_ref().map_or(vec![], |t| t.edits.iter().map(|w| w.e.task.task_num).collect());
        if let Ok(pops) = self.session.task_popups(&list, &open_tasks) {
            if !pops.is_empty() && (self.tasks.is_some() || self.open_tasks().is_ok()) {
                for e in pops {
                    let _ = self.tasks_push_edit(e);
                }
            }
        }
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

/// FilterControlsAndAction.CountText: the characters in all the search boxes.
fn find_char_count(f: &Find) -> usize {
    [&f.l_name, &f.invoice, &f.reg_key, &f.country, &f.email, &f.sub_id, &f.birthdate, &f.chart, &f.ssn, &f.pat_num, &f.state, &f.city, &f.address, &f.phone, &f.f_name]
        .iter()
        .map(|t| t.chars().count())
        .sum()
}

/// RefreshFromDb's PtTableSearchParams.
fn find_params(f: &Find, setup: &cd_core::patient_select::PatSelSetup, columns: &[cd_core::patient_select::PatSelColumn]) -> cd_core::patient_select::PatSearch {
    let clinic_nums = if !setup.clinics_enabled {
        String::new()
    } else {
        match f.clinic {
            None => String::new(),
            Some(n) => {
                let mut s = n.to_string();
                if f.show_archived {
                    for c in setup.clinics.iter().filter(|c| c.2) {
                        s += &format!(",{}", c.0);
                    }
                }
                s
            }
        }
    };
    cd_core::patient_select::PatSearch {
        do_limit: f.do_limit,
        l_name: f.l_name.clone(),
        f_name: f.f_name.clone(),
        phone: f.phone.clone(),
        address: f.address.clone(),
        hide_inactive: !f.show_inactive,
        city: f.city.clone(),
        state: f.state.clone(),
        ssn: f.ssn.clone(),
        pat_num: f.pat_num.clone(),
        chart_number: f.chart.clone(),
        billing_type: if f.billing == 0 { 0 } else { setup.billing_types.get(f.billing - 1).map_or(0, |b| b.0) },
        guar_only: f.guar_only,
        show_archived: f.show_archived,
        birthdate: f.birthdate.clone(),
        site_num: if f.site == 0 || !setup.site_visible { 0 } else { setup.sites.get(f.site - 1).map_or(0, |b| b.0) },
        subscriber_id: f.sub_id.clone(),
        email: f.email.clone(),
        country: f.country.clone(),
        reg_key: f.reg_key.clone(),
        clinic_nums,
        invoice_number: f.invoice.clone(),
        initial_pat_num: f.initial_pat_num,
        // Merged patients show unless Show Archived is checked and Show Merged is not.
        show_merged: !f.show_archived || f.show_merged,
        has_specialty: columns.iter().any(|c| c.internal_name == "Specialty"),
        has_next_last_visit: columns.iter().any(|c| c.internal_name == "NextVisit" || c.internal_name == "LastVisit"),
        page_num: f.page,
    }
}

/// What a patient picked in Select Patient is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickFor {
    /// The dynamic payment plan's new guarantor.
    DynGuarantor,
    /// The Pay Split window's patient from another family.
    SplitOtherFam,
    /// A patient payment plan's new guarantor (FormPayPlan's Change).
    PayPlanGuarantor,
    /// The ERA claim picker's patient (FormEtrans835ClaimSelect's butPatFind).
    EraClaimPatient,
    /// The screening group's Add Pat.
    ScreenPat,
    /// The audit trail's Find.
    AuditPat,
    /// Merge Patients' patient to merge into.
    MergeInto,
    /// Merge Patients' patient to merge from.
    MergeFrom,
    /// Database Maintenance Pat's patient.
    DbmPat,
    /// The saved treatment plan's responsible party.
    TpRespParty,
    /// The Family module's Move: the family to move to.
    FamMove,
    /// The Family module's super family Add: the family to add.
    FamSuperAdd,
}

impl Main {
    fn patient_picked(&mut self, pick: PickFor, pat_num: i64) -> Outcome<()> {
        match pick {
            PickFor::DynGuarantor => self.dyn_guarantor_picked(pat_num),
            PickFor::SplitOtherFam => self.split_other_fam_picked(pat_num),
            PickFor::PayPlanGuarantor => self.pay_plan_guarantor_picked(pat_num),
            PickFor::EraClaimPatient => self.era_claim_patient_picked(pat_num),
            PickFor::ScreenPat => self.screening_pat_picked(pat_num),
            PickFor::AuditPat => self.tools_audit_pat_picked(pat_num),
            PickFor::MergeInto => self.tools_more_pat_picked(pat_num, true),
            PickFor::MergeFrom => self.tools_more_pat_picked(pat_num, false),
            PickFor::TpRespParty => self.tp_party_picked(pat_num),
            PickFor::DbmPat => self.pat_dbm_picked(pat_num),
            PickFor::FamMove => self.family_move_picked(pat_num),
            PickFor::FamSuperAdd => self.family_super_picked(pat_num),
        }
    }
}
