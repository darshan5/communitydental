//! The Preferences pages after Chart: Imaging - General, Manage - General, Billing Statements, Ortho, the Enterprise
//! pages, Server Connections - General and Experimental, with their pickers and questions.
use super::{chk, group, key_pick, num_box, pick, text_row, time_box};
use cd_core::proc_edit::CodeRow;
use cd_core::setup_prefs::enterprise::{self, RIGOROUS_ACCOUNTING, RIGOROUS_ADJUSTMENTS};
use cd_core::setup_prefs::imaging_manage::{self as im, EnumPick, Tri, ACCOUNT_NUMBERS, DAYS_OF_WEEK};
use cd_core::setup_prefs::{account2, family, PrefsWindow};
use cd_core::Session;
use eframe::egui::{self, Button, Color32, ComboBox, RichText, TextEdit};

/// What a page asked for.
pub(super) enum Act3 {
    Notice(String),
    /// The image category picker (true: the video capture one).
    ImageCat(bool),
    /// The procedure code picker (true: add a placement procedure; false: the ortho auto procedure).
    ProcPick(bool),
    OrthoDelete,
    /// "Store patient phone numbers in a separate table" checked for the first time: the sync question.
    PhoneAsk,
    PhoneSync,
    /// Ortho Chart Display Fields: the ortho display fields window opens (the Preferences window waits).
    OrthoDisplayFields,
}

/// The pages' open pickers and questions.
#[derive(Default)]
pub(super) struct State3 {
    /// The image category picker: for video, its rows, the selected row's DefNum, and whether hidden rows show.
    cat: Option<(bool, Vec<account2::DefRow>, Option<i64>, bool)>,
    /// The procedure code picker: for placement, the search, rows and selected row.
    proc: Option<(bool, String, Vec<CodeRow>, Option<usize>)>,
    ortho_delete: bool,
    phone_ask: bool,
    /// The ortho placement list's selected rows.
    placement_sel: Vec<usize>,
    /// The ortho display fields window was asked for.
    pub(super) open_ortho_fields: bool,
}

fn enum_pick(ui: &mut egui::Ui, id: &str, label: &str, p: &mut EnumPick) -> Option<usize> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(label);
        ComboBox::from_id_salt(id).width(220.0).selected_text(p.text()).show_ui(ui, |ui| {
            for (i, c) in p.items.iter().enumerate() {
                if ui.selectable_label(p.sel == Some(i), &c.1).clicked() {
                    picked = Some(i);
                }
            }
        });
    });
    if let Some(i) = picked {
        p.sel = Some(i);
    }
    picked
}

/// A three-state box: a click cycles checked, unchecked, middle, as a WinForms three-state box does.
fn tri(ui: &mut egui::Ui, v: &mut Tri, label: &str) {
    let mut on = *v == Some(true);
    let r = ui.add(egui::Checkbox::new(&mut on, label).indeterminate(v.is_none()));
    if r.clicked() {
        *v = match *v {
            None => Some(false),
            Some(false) => Some(true),
            Some(true) => None,
        };
    }
}

/// A read-only box for a preference the database may not have (hidden when it doesn't).
fn read_only(ui: &mut egui::Ui, v: Option<bool>, label: &str) {
    if let Some(mut on) = v {
        ui.add_enabled(false, egui::Checkbox::new(&mut on, label));
    }
}

fn folder_row(ui: &mut egui::Ui, label: &str, v: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(v).desired_width(260.0));
        if ui.button("...").clicked() {
            if let Some(d) = rfd::FileDialog::new().set_directory(if v.is_empty() { "." } else { v.as_str() }).pick_folder() {
                // ODFileUtils.CombinePaths(path, ""): a trailing slash.
                let mut p = d.display().to_string();
                if !p.ends_with('\\') {
                    p.push('\\');
                }
                *v = p;
            }
        }
    });
}

pub(super) fn page_imaging(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let mut act = None;
    group(ui, "Imports", |ui| {
        folder_row(ui, "Default import folder", &mut w.imaging.import_folder);
        folder_row(ui, "Default folder for automatic import", &mut w.imaging.auto_import_folder);
        for (label, video) in [("Default Image Category", false), ("Default Image Category for video capture", true)] {
            ui.horizontal(|ui| {
                ui.label(label);
                let mut t = if video { w.imaging.video_category_text.clone() } else { w.imaging.image_category_text.clone() };
                ui.add_enabled(false, TextEdit::singleline(&mut t).desired_width(180.0));
                if ui.button("...").clicked() {
                    act = Some(Act3::ImageCat(video));
                }
            });
        }
    });
    group(ui, "Functionality", |ui| {
        let old = w.imaging.uses_old_2020;
        chk(ui, &mut w.imaging.uses_old_2020, "Use old Imaging module interface, pre 2020");
        if old != w.imaging.uses_old_2020 {
            if let Some(m) = im::imaging_old_clicked(w) {
                act = Some(Act3::Notice(m.into()));
            }
        }
        chk(ui, &mut w.imaging.pdf_launch_window, "PDF files always launch in a separate window");
        chk(ui, &mut w.imaging.order_descending, "Sort images by date descending");
    });
    group(ui, "Default Measurement Scale", |ui| {
        ui.horizontal(|ui| {
            ui.label("Scale, pixels per unit");
            ui.add(TextEdit::singleline(&mut w.imaging.scale.text).desired_width(120.0));
            let e = w.imaging.scale.error();
            if !e.is_empty() {
                ui.label(RichText::new("!").color(Color32::RED).strong()).on_hover_text(e);
            }
        });
        num_box(ui, "Decimal Places", &mut w.imaging.decimals);
        text_row(ui, "Optional Units (mm)", &mut w.imaging.units, 80.0);
    });
    act
}

pub(super) fn page_manage(ui: &mut egui::Ui, s: &mut Session, w: &mut PrefsWindow) -> Option<Act3> {
    let mut act = None;
    let m = &mut w.manage;
    chk(ui, &mut m.rx_hide_no_dea, "Hide providers without DEA number from making (non-electronic) prescriptions");
    chk(ui, &mut m.schedule_select_all, "Automatically select all providers/employees when loading schedules");
    chk(ui, &mut m.invoice_attachments_in_db, "Save accounting invoice attachments in database");
    group(ui, "Time Cards", |ui| {
        pick(ui, "pf3_dow", "Time Card first day of week for overtime", &mut m.overtime_first_day, &DAYS_OF_WEEK);
        chk(ui, &mut m.time_card_local, "Time Cards use local time");
        chk(ui, &mut m.adp_includes_name, "ADP export includes employee name");
        chk(ui, &mut m.allow_break, "Allow paid 30 minute breaks");
    });
    let mut picked = None;
    group(ui, "Deposits", |ui| {
        chk(ui, &mut m.show_auto_deposit, "Insurance payments create auto deposit");
        picked = enum_pick(ui, "pf3_dep", "Deposit Software", &mut m.deposit_software);
    });
    group(ui, "Claims", |ui| {
        chk(ui, &mut m.claims_send_validate, "Claims Send window validate on load (can cause slowness)");
        num_box(ui, "Show $0 claim payments in Batch Ins for number days", &mut m.claims_received_days);
        chk(ui, &mut m.claim_payment_batch_only, "Finalize claim payments in Batch Insurance window only");
    });
    group(ui, "ERA", |ui| {
        chk(ui, &mut m.era_allow_total, "ERA allow total payments");
        chk(ui, &mut m.era_wo_perc_copay, "ERA posts write-offs for Category Percentage and Medicaid/Flat Copay");
        chk(ui, &mut m.era_one_claim_per_page, "ERA prints one page per claim");
        enum_pick(ui, "pf3_eraauto", "ERA Automation", &mut m.era_automation);
        enum_pick(ui, "pf3_erawo", "Auto-processing posts write-offs on non-primary claims", &mut m.era_writeoff);
        key_pick(ui, "pf3_chk", "CHK payment type", &mut m.era_chk);
        key_pick(ui, "pf3_ach", "ACH payment type", &mut m.era_ach);
        key_pick(ui, "pf3_fwt", "FWT payment type", &mut m.era_fwt);
        key_pick(ui, "pf3_eradef", "Default payment type", &mut m.era_default);
        text_row(ui, "Don't auto-process claims w/ these CARCs", &mut m.carc_codes, 220.0);
    });
    if let Some(i) = picked {
        match s.prefs_deposit_software_picked(w, i) {
            Ok(Some(msg)) => act = Some(Act3::Notice(msg.into())),
            Ok(None) => {}
            Err(e) => act = Some(Act3::Notice(e.0)),
        }
    }
    act
}

pub(super) fn page_billing(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let mut msg = None;
    let b = &mut w.billing;
    group(ui, "Billing", |ui| {
        if b.alphabetically_visible {
            chk(ui, &mut b.alphabetically, "Print statements alphabetically");
        }
    });
    let left = num_box(ui, "Max number of statements per batch", &mut b.batch_max);
    group(ui, "Statements", |ui| {
        chk(ui, &mut b.return_address, "Show return address");
        chk(ui, &mut b.show_notes, "Show notes for payments");
        chk(ui, &mut b.show_adj_notes, "Show notes for adjustments");
        chk(ui, &mut b.proc_breakdown, "Show procedure breakdown");
        pick(ui, "pf3_acctnum", "Account Numbers use", &mut b.use_chart_num, &ACCOUNT_NUMBERS);
        num_box(ui, "Days to calculate due date", &mut b.calc_due_date);
        num_box(ui, "Days in advance to bill payment plan amounts due", &mut b.bill_in_advance);
        chk(ui, &mut b.intermingle, "Account Module statements default to intermingled mode");
    });
    if left && w.billing.batch_max.dirty {
        w.billing.batch_max.dirty = false;
        let bx = w.billing.batch_max.clone();
        msg = im::batch_max_validating(w, bx);
    }
    msg.map(|m| Act3::Notice(m.into()))
}

pub(super) fn page_ortho(ui: &mut egui::Ui, w: &mut PrefsWindow, st: &mut State3) -> Option<Act3> {
    let mut act = None;
    let mut clone = w.sync_bool("ShowFeaturePatientClone");
    let o = &mut w.ortho;
    chk(ui, &mut o.show_in_chart, "Show Ortho button and tab in Chart Module");
    chk(ui, &mut o.enabled, "Show Auto Ortho in Account Module");
    chk(ui, &mut o.case_info_in_chart, "Show Auto Ortho information in the Ortho Chart");
    chk(ui, &mut o.claim_mark_as_ortho, "Mark claims as Ortho if they have Ortho procedures");
    chk(ui, &mut o.claim_use_date_placement, "Use the first ortho procedure date as Date of Placement");
    chk(ui, &mut o.debond_sets_months, "Completing Debond procedure overrides months treatment");
    chk(ui, &mut o.appt_show_ortho_chart, "Show Ortho Chart in appointment options");
    chk(ui, &mut o.consolidate_ins_pay, "Consolidate Ortho Insurance Payments");
    chk(ui, &mut o.chart_logging, "Turn on Logging (only use if instructed)");
    let clone_clicked = chk(ui, &mut clone, "Patient Clone");
    num_box(ui, "Default months treatment", &mut o.months_treat);
    ui.horizontal(|ui| {
        ui.label("Default Ortho Auto Proc");
        ui.add_enabled(false, TextEdit::singleline(&mut o.auto_proc_text.clone()).desired_width(100.0));
        if ui.button("...").clicked() {
            act = Some(Act3::ProcPick(false));
        }
    });
    ui.horizontal(|ui| {
        ui.label("Ortho Chart Display Fields");
        if ui.button("Setup").clicked() {
            act = Some(Act3::OrthoDisplayFields);
        }
    });
    for label in ["Ortho Hardware Specs", "Ortho Prescriptions"] {
        ui.horizontal(|ui| {
            ui.label(label);
            ui.add_enabled(false, Button::new("Setup")).on_disabled_hover_text("Not built yet in this program");
        });
    }
    group(ui, "Ortho Placement Procedures", |ui| {
        ui.label("Current Procedures to Consider for Patients' Date Placement");
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_size(egui::vec2(160.0, 80.0));
            for (i, p) in o.placement.iter().enumerate() {
                let on = st.placement_sel.contains(&i);
                if ui.add(Button::selectable(on, if p.1.is_empty() { " " } else { p.1.as_str() })).clicked() {
                    if on {
                        st.placement_sel.retain(|x| *x != i);
                    } else {
                        st.placement_sel.push(i);
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Add").clicked() {
                act = Some(Act3::ProcPick(true));
            }
            if ui.button("Delete").clicked() {
                act = Some(if st.placement_sel.is_empty() { Act3::Notice(im::ORTHO_SELECT_FIRST.into()) } else { Act3::OrthoDelete });
            }
        });
    });
    group(ui, "Ortho Case Procedures", |ui| {
        ui.label("(all codes should be separated by a comma)");
        text_row(ui, "Banding Codes", &mut o.banding_codes, 240.0);
        text_row(ui, "Visit Codes", &mut o.visit_codes, 240.0);
        text_row(ui, "Debond Codes", &mut o.debond_codes, 240.0);
    });
    if clone_clicked {
        im::ortho_pat_clone_clicked(w, clone);
    }
    act
}

/// A shared check box on an enterprise page: shows the shared value; a click copies the box to it.
fn sync_chk(ui: &mut egui::Ui, w: &mut PrefsWindow, name: &str, label: &str) -> bool {
    let mut on = w.sync_bool(name);
    let clicked = ui.checkbox(&mut on, label).clicked();
    if clicked {
        enterprise::ent_sync_clicked(w, name, on);
    }
    clicked
}

pub(super) fn page_ent_general(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let mut act = None;
    let mut msg = None;
    {
        let e = &w.ent;
        read_only(ui, e.dbm_disable_optimize, "DBM Disable Optimize");
        read_only(ui, e.dbm_skip_check_table, "DBM Skip Check Table");
        read_only(ui, e.update_streamline, "Update Streamline Password");
        read_only(ui, e.update_alter_large, "Update alter large tables directly");
        ui.add_enabled(false, egui::Checkbox::new(&mut e.clinics.clone(), "Clinics (multiple office locations)"));
    }
    let e = &mut w.ent;
    chk(ui, &mut e.passwords_strong, "Passwords must be strong");
    chk(ui, &mut e.passwords_special, "Strong passwords require special character");
    chk(ui, &mut e.passwords_weak_change, "Force password change if not strong");
    text_row(ui, "Automatic logoff time in minutes (0 to disable)", &mut e.log_off_minutes, 60.0);
    chk(ui, &mut e.user_name_manual, "Manually enter log on credentials");
    group(ui, "Global Lock", |ui| {
        chk(ui, &mut e.lock_includes_admin, "Lock includes administrators");
        ui.horizontal(|ui| {
            ui.label("Lock Date");
            ui.add_enabled(false, TextEdit::singleline(&mut e.lock_date.clone()).desired_width(90.0));
            ui.label("Lock Days");
            ui.add_enabled(false, TextEdit::singleline(&mut e.lock_days.clone()).desired_width(50.0));
            ui.add_enabled(false, Button::new("Change")).on_disabled_hover_text("Change the lock in Setup > Security > Global Security Settings");
        });
    });
    if num_box(ui, "Process signal interval in seconds.  Leave blank to disable autorefresh", &mut e.process_sigs) && e.process_sigs.dirty {
        msg = enterprise::ent_process_sigs_validating(w);
    }
    let e = &mut w.ent;
    if num_box(ui, "Disable signal interval after this many minutes of user inactivity", &mut e.signal_inactive) && e.signal_inactive.dirty {
        msg = enterprise::ent_signal_inactive_validating(w);
    }
    let mut phone = w.sync_bool("PatientPhoneUsePhonenumberTable");
    group(ui, "Patient Select", |ui| {
        let e = &mut w.ent;
        num_box(ui, "The number of characters entered into the search fields before filling the grid", &mut e.min_chars);
        num_box(ui, "Wait time in milliseconds after a character is entered before grid is filled", &mut e.pause_ms);
        let mut v = e.search_empty;
        tri(ui, &mut v, "Search and fill grid with all empty search fields");
        e.search_empty = v;
        ui.horizontal(|ui| {
            if ui.checkbox(&mut phone, "Store patient phone numbers in a separate table for patient search").clicked() {
                if enterprise::ent_phone_table_needs_sync(w, phone) {
                    act = Some(Act3::PhoneAsk);
                } else {
                    enterprise::ent_phone_table_set(w, phone);
                }
            }
            if ui.button("Sync").clicked() {
                act = Some(Act3::PhoneSync);
            }
        });
        sync_chk(ui, w, "PatientSelectFilterRestrictedClinics", "Hide patients from restricted clinics when viewing \"All\" clinics");
        let e = &mut w.ent;
        chk(ui, &mut e.exact_phone, "Only match patients by exact phone number");
        ui.add_enabled_ui(e.exact_phone, |ui| num_box(ui, "# of digits", &mut e.exact_digits));
        sync_chk(ui, w, "EnterpriseAllowRefreshWhileTyping", "Allow Refresh While Typing in Select Patient Window");
    });
    let e = &mut w.ent;
    chk(ui, &mut e.email_autocomplete, "Enable email address auto-complete");
    chk(ui, &mut e.commlog_omit_defaults, "Commlog fields blank by default");
    chk(ui, &mut e.db_globals_dont_set, "Disable setting SQL global variables (Used for hosted databases)");
    act.or(msg.map(|m| Act3::Notice(m.into())))
}

pub(super) fn page_ent_account(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let mut msg = None;
    let today = w.today;
    let a = &mut w.ent_acct;
    read_only(ui, a.aging_payplan_payments, "Aging Report Show Age Pat Payplan Payments");
    chk(ui, &mut a.aging_on_batch, "Aging calculated on receipt of batch claim payments");
    chk(ui, &mut a.trans_since_zero, "Show all transactions since zero balance");
    chk(ui, &mut a.hide_splits, "Hide paysplits from payment window by default");
    ui.horizontal(|ui| {
        ui.label("Aging Service Time Due");
        ui.add_enabled(false, TextEdit::singleline(&mut a.aging_time.clone()).desired_width(90.0));
    });
    let mut pay_clinic = cd_core::setup_prefs::sel(cd_core::setup_prefs::pin_long(w.sync_raw("PaymentClinicSetting")), account2::PAY_CLINIC.len());
    let a = &mut w.ent_acct;
    group(ui, "Claim Reports", |ui| {
        chk(ui, &mut a.reports_by_service, "Receive Reports by Service");
        let mut at = a.at_interval;
        ui.horizontal(|ui| {
            if ui.radio_value(&mut at, true, "Receive at an interval").clicked() {
                enterprise::ent_interval_changed(a, true);
            }
            ui.add_enabled(a.interval_enabled, TextEdit::singleline(&mut a.interval).desired_width(40.0));
            ui.add_enabled(a.interval_enabled, egui::Label::new("minutes (5 to 60)"));
        });
        if ui.radio_value(&mut at, false, "Receive at a set time").clicked() {
            enterprise::ent_interval_changed(a, false);
        }
        time_box(ui, "", &mut a.receive_time, today, false);
    });
    group(ui, "Allocations", |ui| {
        pick(ui, "pf3_rigacct", "Paysplits Allocation", &mut a.rigorous_accounting, &RIGOROUS_ACCOUNTING);
        pick(ui, "pf3_rigadj", "Adjustments Allocation", &mut a.rigorous_adjustments, &RIGOROUS_ADJUSTMENTS);
    });
    let clinic_picked = pick(ui, "pf3_payclinic", "Patient Payments Use", &mut pay_clinic, &account2::PAY_CLINIC);
    let mut prompt = w.sync_bool("PaymentsPromptForPayType");
    let prompt_clicked = ui.checkbox(&mut prompt, "Payments prompt for Payment Type").clicked();
    let mut version = cd_core::setup_prefs::pin_long(w.sync_raw("PayPlansVersion")) - 1;
    let version_picked = pick(ui, "pf3_ppver", "Pay Plan charge logic", &mut version, &account2::PAY_PLAN_VERSIONS);
    let a = &mut w.ent_acct;
    let prefix_left = group_ret(ui, "Claim Identification Prefix", |ui| ui.add(TextEdit::singleline(&mut a.claim_prefix).desired_width(220.0)).lost_focus());
    let batch_left = num_box(ui, "Max number of statements per batch (0 for no limit)", &mut a.batch_max) && a.batch_max.dirty;
    if clinic_picked {
        enterprise::ent_pay_clinic_changed(w, pay_clinic);
    }
    if prompt_clicked {
        enterprise::ent_sync_clicked(w, "PaymentsPromptForPayType", prompt);
    }
    if version_picked {
        enterprise::ent_pay_plans_version_changed(w, version);
    }
    if prefix_left {
        enterprise::ent_claim_prefix_validating(w);
    }
    if batch_left {
        w.ent_acct.batch_max.dirty = false;
        let b = w.ent_acct.batch_max.clone();
        msg = im::batch_max_validating(w, b);
    }
    msg.map(|m| Act3::Notice(m.into()))
}

fn group_ret<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let mut out = None;
    group(ui, title, |ui| out = Some(add(ui)));
    out.unwrap()
}

pub(super) fn page_ent_appts(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    sync_chk(ui, w, "ApptsRequireProc", "Appointments require procedures");
    sync_chk(ui, w, "ApptSecondaryProviderConsiderOpOnly", "Secondary provider considers operatory only");
    let a = &mut w.ent_appts;
    chk(ui, &mut a.appt_list, "Enterprise Appointment List");
    chk(ui, &mut a.none_view_disabled, "Disable 'none' appointment view as default");
    chk(ui, &mut a.hyg_uses_pri_prov_fee, "Hygiene procedures use the patient's primary provider fee");
    None
}

pub(super) fn page_ent_family(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let mut msg = None;
    sync_chk(ui, w, "ShowFeatureSuperfamilies", "Show Super Families");
    sync_chk(ui, w, "ShowFeaturePatientClone", "Show Patient Clone");
    sync_chk(ui, w, "CloneCreateSuperFamily", "New patient clones use super family instead of regular family");
    read_only(ui, w.ent_fam.snapshot_enabled, "Claim Snapshot Enabled");
    chk(ui, &mut w.ent_fam.fee_sched_groups, "Show Fee Schedule Groups");
    if w.ent_fam.snapshot_visible {
        let cur = family::SNAPSHOT_TRIGGERS.iter().position(|t| t.0 == w.sync_raw("ClaimSnapshotTriggerType"));
        let mut trig = None;
        let mut left = false;
        group(ui, "Claim Snapshot", |ui| {
            ui.horizontal(|ui| {
                ui.label("Snapshot Trigger");
                ComboBox::from_id_salt("pf3_snaptrig").width(220.0).selected_text(cur.map(|i| family::SNAPSHOT_TRIGGERS[i].1).unwrap_or("")).show_ui(ui, |ui| {
                    for (i, t) in family::SNAPSHOT_TRIGGERS.iter().enumerate() {
                        if ui.selectable_label(cur == Some(i), t.1).clicked() {
                            trig = Some(i);
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Service Run Time");
                let r = ui.add(TextEdit::singleline(&mut w.ent_fam.snapshot_time).desired_width(90.0));
                if r.changed() {
                    w.ent_fam.snapshot_dirty = true;
                }
                left = r.lost_focus();
            });
        });
        if let Some(i) = trig {
            enterprise::ent_snapshot_trigger_changed(w, i);
        }
        if left && w.ent_fam.snapshot_dirty {
            msg = enterprise::ent_snapshot_validating(w);
        }
    }
    msg.map(|m| Act3::Notice(m.into()))
}

pub(super) fn page_ent_manage(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let m = &mut w.ent_manage;
    chk(ui, &mut m.era_refresh_on_load, "Refresh ERAs on load");
    chk(ui, &mut m.era_strict_matching, "ERA strict claim matching");
    chk(ui, &mut m.era_status_clinic, "ERA show status and clinic");
    chk(ui, &mut m.manual_refresh_task_lists, "Manually refresh main task lists");
    None
}

pub(super) fn page_ent_reports(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let r = &mut w.ent_reports;
    chk(ui, &mut r.use_server, "Use a reporting server");
    let (mut server_left, mut uri_left) = (false, false);
    ui.add_enabled_ui(r.use_server, |ui| {
        ui.horizontal(|ui| {
            ui.radio_value(&mut r.direct, true, "Direct connection");
            ui.radio_value(&mut r.direct, false, "Middle Tier");
        });
        let direct = r.direct;
        ui.add_enabled_ui(direct, |ui| {
            group(ui, "Connection Settings", |ui| {
                server_left = text_row(ui, "Server Name", &mut r.server, 200.0).lost_focus();
                text_row(ui, "Database", &mut r.database, 200.0);
                text_row(ui, "MySQL User", &mut r.user, 200.0);
                ui.horizontal(|ui| {
                    ui.label("MySQL Password");
                    ui.add_enabled(false, TextEdit::singleline(&mut String::new()).password(true).desired_width(200.0))
                        .on_disabled_hover_text("The stored password is kept; changing it is not built yet in this program");
                });
            });
        });
        ui.add_enabled_ui(!direct, |ui| {
            group(ui, "Middle Tier", |ui| uri_left = text_row(ui, "URI", &mut r.uri, 300.0).lost_focus());
        });
    });
    if server_left {
        enterprise::ent_reporting_server_validating(w);
    }
    if uri_left {
        enterprise::ent_reporting_uri_validating(w);
    }
    None
}

pub(super) fn page_servers(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let m = &mut w.servers;
    chk(ui, &mut m.use_read_only, "Use read-only server");
    group(ui, "Read-Only Server Setup", |ui| {
        ui.add_enabled_ui(m.use_read_only, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut m.direct, true, "Direct connection");
                ui.radio_value(&mut m.direct, false, "Middle Tier");
            });
        });
        ui.add_enabled_ui(m.use_read_only && m.direct, |ui| {
            group(ui, "Connection Settings", |ui| {
                text_row(ui, "Server Name", &mut m.server, 200.0);
                text_row(ui, "Database", &mut m.database, 200.0);
                text_row(ui, "MySQL User", &mut m.user, 200.0);
                ui.horizontal(|ui| {
                    ui.label("MySQL Password");
                    ui.add_enabled(false, TextEdit::singleline(&mut String::new()).password(true).desired_width(200.0))
                        .on_disabled_hover_text("The stored password is kept; changing it is not built yet in this program");
                });
                text_row(ui, "SSL CA (SkySQL)", &mut m.ssl_ca, 200.0);
            });
        });
        ui.add_enabled_ui(m.use_read_only && !m.direct, |ui| {
            text_row(ui, "URI", &mut m.uri, 300.0);
        });
    });
    None
}

pub(super) fn page_experimental(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act3> {
    let mut v = w.experimental.aging_proc_lifo;
    tri(ui, &mut v, "Aging applies credits to the most recent procedures first (LIFO)");
    w.experimental.aging_proc_lifo = v;
    None
}

/// What a page asked for, run after the window drew. Returns a message to show.
pub(super) fn act(s: &mut Session, w: &mut PrefsWindow, st: &mut State3, a: Act3) -> Option<String> {
    match a {
        Act3::Notice(m) => Some(m),
        Act3::ImageCat(video) => match s.prefs_image_cat_rows() {
            Ok(rows) => {
                let cur = if video { w.imaging.video_category } else { w.imaging.image_category };
                let hidden = rows.iter().any(|r| r.0 == cur && r.3);
                let sel = rows.iter().any(|r| r.0 == cur).then_some(cur);
                st.cat = Some((video, rows, sel, hidden));
                None
            }
            Err(e) => Some(e.0),
        },
        Act3::ProcPick(placement) => match s.code_picker("") {
            Ok(rows) => {
                st.proc = Some((placement, String::new(), rows, None));
                None
            }
            Err(e) => Some(e.0),
        },
        Act3::OrthoDelete => {
            st.ortho_delete = true;
            None
        }
        Act3::PhoneAsk => {
            st.phone_ask = true;
            None
        }
        Act3::PhoneSync => Some(phone_sync(s, w)),
        Act3::OrthoDisplayFields => {
            st.open_ortho_fields = true;
            None
        }
    }
}

fn phone_sync(s: &mut Session, w: &mut PrefsWindow) -> String {
    match s.prefs_ent_sync_phones(w) {
        Ok(()) => "Done".into(),
        Err(e) => format!("The patient phone number sync failed with the message:\n{}\nPlease try again.", e.0),
    }
}

/// The pages' pickers and questions. Returns Some(message or empty) when one is open (the window waits).
pub(super) fn modals(ctx: &egui::Context, s: &mut Session, w: &mut PrefsWindow, st: &mut State3) -> Option<Option<String>> {
    if let Some((video, rows, sel, show_hidden)) = st.cat.as_mut() {
        let (mut ok, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("pf3_cat")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Definition Picker");
            ui.label("ImageCats");
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for r in rows.iter().filter(|r| *show_hidden || !r.3) {
                    let b = ui.add(Button::selectable(*sel == Some(r.0), if r.3 { format!("{} (hidden)", r.1) } else { r.1.clone() }));
                    if b.clicked() {
                        *sel = if *sel == Some(r.0) { None } else { Some(r.0) };
                    }
                    if b.double_clicked() {
                        *sel = Some(r.0);
                        ok = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if ok {
            let picked = sel.and_then(|n| rows.iter().find(|r| r.0 == n)).map(|r| (r.0, r.1.clone())).unwrap_or((0, String::new()));
            if *video {
                w.imaging.video_category = picked.0;
                w.imaging.video_category_text = picked.1;
            } else {
                w.imaging.image_category = picked.0;
                w.imaging.image_category_text = picked.1;
            }
            st.cat = None;
        } else if cancel {
            st.cat = None;
        }
        return Some(None);
    }
    if let Some((placement, search, rows, sel)) = st.proc.as_mut() {
        let (mut ok, mut cancel, mut refill) = (false, false, false);
        egui::Modal::new(egui::Id::unique("pf3_proc")).show(ctx, |ui| {
            ui.set_width(620.0);
            ui.heading("Procedure Codes");
            ui.horizontal(|ui| {
                ui.label("Search");
                refill = ui.add(TextEdit::singleline(search).desired_width(220.0)).changed();
            });
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                egui::Grid::new("pf3_proc_grid").striped(true).num_columns(4).show(ui, |ui| {
                    for (i, r) in rows.iter().enumerate() {
                        let b = ui.add(Button::selectable(*sel == Some(i), &r.proc_code));
                        if b.clicked() {
                            *sel = Some(i);
                        }
                        if b.double_clicked() {
                            *sel = Some(i);
                            ok = true;
                        }
                        ui.label(&r.category);
                        ui.label(&r.descript);
                        ui.label(&r.abbr);
                        ui.end_row();
                    }
                });
            });
            ui.horizontal(|ui| {
                ok |= ui.add_enabled(sel.is_some(), Button::new("OK")).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        let mut msg = None;
        if refill {
            match s.code_picker(&search.clone()) {
                Ok(r) => {
                    *rows = r;
                    *sel = None;
                }
                Err(e) => msg = Some(e.0),
            }
        } else if ok {
            if let Some(code) = sel.and_then(|i| rows.get(i)).map(|r| r.code_num) {
                let r = if *placement { s.prefs_ortho_add_placement(w, code) } else { s.prefs_ortho_auto_proc(w, code) };
                if let Err(e) = r {
                    msg = Some(e.0);
                }
            }
            st.proc = None;
        } else if cancel {
            st.proc = None;
        }
        return Some(msg);
    }
    if st.ortho_delete || st.phone_ask {
        let text = if st.ortho_delete { im::ORTHO_DELETE_QUESTION } else { super::PHONE_SYNC_QUESTION };
        let mut ans = None;
        egui::Modal::new(egui::Id::unique("pf3_ask")).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.label(text);
            ui.horizontal(|ui| {
                if ui.button(if st.ortho_delete { "Yes" } else { "OK" }).clicked() {
                    ans = Some(true);
                }
                if ui.button(if st.ortho_delete { "No" } else { "Cancel" }).clicked() {
                    ans = Some(false);
                }
            });
        });
        let mut msg = None;
        if let Some(yes) = ans {
            if st.ortho_delete {
                st.ortho_delete = false;
                if yes {
                    let sel = std::mem::take(&mut st.placement_sel);
                    im::ortho_delete_placement(&mut w.ortho, &sel);
                }
            } else {
                st.phone_ask = false;
                if yes {
                    msg = Some(phone_sync(s, w));
                }
                // The box's value goes to the shared preference either way.
                enterprise::ent_phone_table_set(w, true);
            }
        }
        return Some(msg);
    }
    None
}
