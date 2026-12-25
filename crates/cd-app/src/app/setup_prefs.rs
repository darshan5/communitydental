//! Setup > Preferences (FormPreferences): the page tree on the left, the selected page on the right, Save and Cancel.
//! `setup_prefs_menu` adds the item to the Setup menu; `setup_prefs_show` draws the window. Boxes that act at once in
//! 24.3 (lock every appointment's time, the phone number sync, changing every insurance plan, clearing the aging lock)
//! ask the same questions and act at once here.
use super::shell::Main;
use super::Outcome;
use cd_core::setup_prefs::main_misc::{self, NumBox};
use cd_core::setup_prefs::tp_chart::{self, PickKind};
use cd_core::setup_prefs::{account, account2, appts, family, replacements, Ask3, Choice, KeyPick, PrefsWindow, TimeBox, PAGES};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

#[cfg(test)]
#[path = "setup_prefs/prefs_test.rs"]
pub(crate) mod prefs_test;
#[path = "setup_prefs/pages3.rs"]
mod pages3;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    LockTimes,
    PhoneSync,
    AssignBen(bool),
    Ucr,
    Cob(i64),
    ClearAging,
    Locking,
}

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {
    pub(super) win: Option<PrefsWindow>,
    /// The selected page (an index into PAGES).
    pub(super) page: usize,
    pub(super) notice: Option<String>,
    ask: Option<Ask>,
    /// The window closed by Save: the current module is refreshed.
    saved: bool,
    /// The bad debt Edit picker.
    bad_debt: Option<BadDebtPicker>,
    /// The replacement fields window and what it inserts into.
    repl: Option<(Repl, Option<usize>)>,
    /// The Payment Plan Terms and Conditions editor's text.
    terms: Option<String>,
    /// A question was answered: the save runs again.
    resave: bool,
    /// Where the cursor last was in the claim prefix box and the terms editor (characters).
    prefix_cursor: usize,
    terms_cursor: usize,
    /// The indicator / ICD code picker: what it lists, the search text, its rows and the selected row.
    picker: Option<(PickKind, String, Vec<(i64, String, String)>, Option<usize>)>,
    /// The password box for backdated estimates (its text).
    password: Option<String>,
    /// The later pages' pickers and questions.
    p3: pages3::State3,
}

/// The Definition Picker for bad debt adjustment types.
struct BadDebtPicker {
    rows: Vec<account2::DefRow>,
    selected: Vec<i64>,
    show_hidden: bool,
}

/// Who opened the replacement fields window.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Repl {
    ClaimIdPrefix,
    Terms,
}

impl Repl {
    /// The field types the caller supports, and whether it allows protected health information.
    fn kinds(self) -> (&'static [&'static str], bool) {
        match self {
            Repl::ClaimIdPrefix => (&["Patient"], true),
            Repl::Terms => (&["PaymentPlan"], false),
        }
    }
}

/// Inserts text at a character position (clamped to the end).
fn insert_at(text: &mut String, at: usize, ins: &str) -> usize {
    let byte = text.char_indices().nth(at).map_or(text.len(), |(b, _)| b);
    text.insert_str(byte, ins);
    at + ins.chars().count()
}

/// Something a page asked for.
enum Act {
    Ask(Ask),
    Notice(&'static str),
    PhoneSyncNow,
    BadDebt,
    Repl(Repl),
    Terms,
    Pick(PickKind),
    Password,
}

const PHONE_SYNC_QUESTION: &str = "When enabling the use of the phonenumber table a one-time sync of patient phone numbers needs to take place.  This could take a couple minutes.  Continue?";

fn group(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.0);
    egui::Frame::group(ui.style()).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong());
        ui.add_space(2.0);
        add(ui);
    });
}

fn chk(ui: &mut egui::Ui, v: &mut bool, label: &str) -> bool {
    ui.checkbox(v, label).clicked()
}

/// A list chosen by index (-1: nothing selected). Returns true when the user picked an item.
fn pick(ui: &mut egui::Ui, id: &str, label: &str, v: &mut i64, items: &[&str]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let text = usize::try_from(*v).ok().and_then(|i| items.get(i)).copied().unwrap_or("");
        ComboBox::from_id_salt(id).width(220.0).selected_text(text).show_ui(ui, |ui| {
            for (i, it) in items.iter().enumerate() {
                if ui.selectable_label(*v == i as i64, *it).clicked() {
                    *v = i as i64;
                    changed = true;
                }
            }
        });
    });
    changed
}

/// A list of definitions or values; None shows `other` (a value the list doesn't hold). `none_row` adds a "None" first
/// row with the value 0.
fn pick_choice(ui: &mut egui::Ui, id: &str, label: &str, v: &mut Option<i64>, items: &[Choice], other: &str, none_row: bool) {
    ui.horizontal(|ui| {
        ui.label(label);
        let text = match v {
            Some(0) if none_row => "None".to_string(),
            Some(n) => items.iter().find(|c| c.0 == *n).map(|c| c.1.clone()).unwrap_or_default(),
            None => other.to_string(),
        };
        ComboBox::from_id_salt(id).width(220.0).selected_text(text).show_ui(ui, |ui| {
            if none_row && ui.selectable_label(*v == Some(0), "None").clicked() {
                *v = Some(0);
            }
            for c in items {
                if ui.selectable_label(*v == Some(c.0), &c.1).clicked() {
                    *v = Some(c.0);
                }
            }
        });
    });
}

fn text_row(ui: &mut egui::Ui, label: &str, v: &mut String, width: f32) -> egui::Response {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(v).desired_width(width))
    })
    .inner
}

fn color_row(ui: &mut egui::Ui, label: &str, argb: &mut i32) {
    ui.horizontal(|ui| {
        ui.label(label);
        let u = *argb as u32;
        let mut c = [(u >> 16) as u8, (u >> 8) as u8, u as u8];
        if ui.color_edit_button_srgb(&mut c).changed() {
            // The color dialog gives an opaque color (Color.ToArgb).
            *argb = (0xFF00_0000u32 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32) as i32;
        }
    });
}

fn page_appt_general(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let clinics = w.clinics;
    let require = w.sync_bool("ApptsRequireProc");
    let mut req = require;
    let a = &mut w.appt;
    group(ui, "Appointment Behavior", |ui| {
        pick(ui, "pf_prov_prompt", "Appointment provider change behavior", &mut a.prov_prompt, appts::PROV_PROMPT);
        let was = a.time_locked;
        if chk(ui, &mut a.time_locked, "Appointment time locked by default") && !was && a.time_locked {
            act = Some(Act::Ask(Ask::LockTimes));
        }
        chk(ui, &mut req, "Appointments require procedures");
        ui.add_enabled_ui(!req, |ui| {
            text_row(ui, "Appointment without procedures default length in minutes", &mut a.no_procs_length, 60.0);
        });
        chk(ui, &mut a.future_complete, "Allow setting future appointments complete");
        chk(ui, &mut a.empty_complete, "Allow setting appointments without procedures complete");
        chk(ui, &mut a.unsched_no_recalls, "Do not allow recall appointments on the Unscheduled List");
        chk(ui, &mut a.allow_overlap, "Appointments allow overlap");
        chk(ui, &mut a.prevent_changes, "Prevent changes to completed appointments with completed procedures");
    });
    group(ui, "Calendar Behavior", |ui| {
        text_row(ui, "Number of days out to automatically refresh Appointments Module", &mut a.auto_refresh, 60.0);
        pick(ui, "pf_search", "Search Behavior", &mut a.search, appts::SEARCH_BEHAVIOR);
        if clinics {
            chk(ui, &mut a.time_reset, "Reset calendar to today on Clinic select");
        }
    });
    group(ui, "Production", |ui| {
        chk(ui, &mut a.adj_in_prod, "Add daily adjustments to net production");
        chk(ui, &mut a.prod_uses_ops, "Appointments Module production uses operatories");
    });
    group(ui, "Broken Appointment Automation", |ui| {
        ui.add_enabled_ui(a.broken_procs.len() > 1, |ui| {
            let procs = a.broken_procs.clone();
            pick_choice(ui, "pf_broken_proc", "Broken appointment procedure type", &mut a.broken_proc, &procs, "", false);
        });
        chk(ui, &mut a.broken_adjustment, "Make broken appointment adjustment");
        let types = a.adj_types.clone();
        let other = a.adj_type_text.clone();
        pick_choice(ui, "pf_adj_type", "Broken appt default adj type", &mut a.adj_type, &types, &other, false);
        chk(ui, &mut a.broken_commlog, "Make broken appointment commlog");
        chk(ui, &mut a.broken_required_on_move, "Force users to break scheduled appointments before rescheduling");
    });
    if req != require {
        w.set_sync_bool("ApptsRequireProc", req);
    }
    act
}

fn page_appt_appearance(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let clinics = w.clinics;
    let sec = w.sync_bool("ApptSecondaryProviderConsiderOpOnly");
    let mut sec2 = sec;
    let a = &mut w.appear;
    group(ui, "Functionality", |ui| {
        chk(ui, &mut a.exclamation, "Show ! on appts for ins not sent, if added to Appt View (might cause slowdown)");
        chk(ui, &mut a.default_to_week, "Appointments Module defaults to week view");
        chk(ui, &mut sec2, "Force op's hygiene provider as secondary provider");
        chk(ui, &mut a.refresh_every_minute, "Refresh every 60 seconds");
        let delays = appts::delays();
        ui.horizontal(|ui| {
            ui.label("Click delay after opening Appt Edit");
            let text = a.delay.map(|i| delays[i].1.clone()).unwrap_or_default();
            ComboBox::from_id_salt("pf_delay").width(140.0).selected_text(text).show_ui(ui, |ui| {
                for (i, d) in delays.iter().enumerate() {
                    if ui.selectable_label(a.delay == Some(i), &d.1).clicked() {
                        a.delay = Some(i);
                    }
                }
            });
        });
        let mut ws = a.week_start.map_or(-1, |i| i as i64);
        if pick(ui, "pf_week_start", "Week View start day", &mut ws, appts::WEEK_START) {
            a.week_start = Some(ws as usize);
        }
        if clinics {
            pick(ui, "pf_specialty", "Enforce clinic specialties", &mut a.enforce_specialty, appts::ENFORCE_SPECIALTY);
        }
    });
    group(ui, "Appearance", |ui| {
        text_row(ui, "Appointment font size", &mut a.font_size, 60.0);
        text_row(ui, "Width of provider time bar on left of each appointment", &mut a.provbar_width, 60.0);
        color_row(ui, "Appointment time line color", &mut a.time_line_color);
        ui.weak("Also, see Appt View Edit for more settings");
    });
    group(ui, "Appointment Bubble", |ui| {
        chk(ui, &mut a.bubble_delay, "Appointment bubble popup delay");
        chk(ui, &mut a.bubbles_disabled, "Default appointment bubble to 'disabled' for new appointment views");
        text_row(ui, "Appointment bubble max note length", &mut a.bubble_note_length, 60.0);
    });
    group(ui, "Blockouts", |ui| {
        chk(ui, &mut a.solid_blockouts, "Use solid blockouts instead of outlines on the Appointments Module");
        chk(ui, &mut a.replace_blockouts, "Allow 'Block appointment scheduling' blockouts to replace conflicting blockouts");
    });
    group(ui, "Waiting Room", |ui| {
        let defs = a.confirm_defs.clone();
        let (t1, t2, t3) = (a.arrived_text.clone(), a.seated_text.clone(), a.dismissed_text.clone());
        pick_choice(ui, "pf_arrived", "Time Arrived trigger", &mut a.arrived, &defs, &t1, true);
        pick_choice(ui, "pf_seated", "Time Seated (in op) trigger", &mut a.seated, &defs, &t2, true);
        pick_choice(ui, "pf_dismissed", "Time Dismissed trigger", &mut a.dismissed, &defs, &t3, true);
        text_row(ui, "Waiting room alert time", &mut a.wait_warn, 60.0);
        color_row(ui, "Waiting room alert color", &mut a.waiting_color);
        chk(ui, &mut a.filter_by_view, "Filter the waiting room based on the selected appointment view");
    });
    if sec2 != sec {
        w.set_sync_bool("ApptSecondaryProviderConsiderOpOnly", sec2);
    }
    None
}

fn page_family_general(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let clinics = w.clinics;
    let super_vis = family::FamilyGeneral::super_visible(w);
    let phone = w.sync_bool("PatientPhoneUsePhonenumberTable");
    let clone_super = w.sync_bool("CloneCreateSuperFamily");
    let trig = family::snapshot_trigger(w);
    let (mut phone2, mut clone2, mut trig2) = (phone, clone_super, trig as i64);
    let mut snap_lost = false;
    let f = &mut w.fam;
    group(ui, "Patient Edit", |ui| {
        chk(ui, &mut f.text_ok_treat_as_no, "Text Msg OK, assume default is 'No' for patients with no selection");
        chk(ui, &mut f.send_opt_out_text, "Send opt-out msg when changing 'Text OK' status from 'Yes' to 'No'");
        chk(ui, &mut f.autofill_email, "Autofill patient's email with the guarantor's when adding many new patients");
        chk(ui, &mut f.pronouns, "Show Preferred Pronouns for Patients");
        chk(ui, &mut f.same_for_family, "In Patient Edit window, checks for \"Same for Entire Family\" default to unchecked");
        ui.horizontal(|ui| {
            if chk(ui, &mut phone2, "Store patient phone numbers in a separate table for patient search") && phone2 && !f.phone_table_synced {
                act = Some(Act::Ask(Ask::PhoneSync));
            }
            if ui.button("Sync").clicked() {
                act = Some(Act::PhoneSyncNow);
            }
        });
        chk(ui, &mut f.preferred_referrals, "In Select Referral window, only show preferred referrals by default");
        if clinics {
            chk(ui, &mut f.allow_pats_at_hq, "Allow new patients to be added with an unassigned clinic");
        }
        chk(ui, &mut f.select_prov, "Pri Prov defaults to 'Select Provider' in Patient Edit and Add Family windows");
        chk(ui, &mut f.google_maps, "Show Google Maps in Patient Edit window");
        chk(ui, &mut f.usps, "Verify Addresses with USPS");
    });
    group(ui, "HIPAA", |ui| {
        chk(ui, &mut f.fam_phi_access, "Allow guarantor access to family health information in the Patient Portal");
        chk(ui, &mut f.ssn_masked, "Mask patient Social Security Numbers");
        chk(ui, &mut f.dob_masked, "Mask patient date of birth");
    });
    if f.snapshot_visible {
        group(ui, "Claim Snapshot", |ui| {
            let names: Vec<&str> = family::SNAPSHOT_TRIGGERS.iter().map(|t| t.1).collect();
            pick(ui, "pf_snap_trig", "Claim Snapshot Trigger", &mut trig2, &names);
            let r = text_row(ui, "Service Run Time", &mut f.snapshot_time, 90.0);
            if r.changed() {
                f.snapshot_dirty = true;
            }
            snap_lost = r.lost_focus();
        });
    }
    if super_vis {
        group(ui, "Super Family", |ui| {
            pick(ui, "pf_super_sort", "Super family sorting strategy", &mut f.super_sort, family::SUPER_FAM_SORT);
            chk(ui, &mut f.super_sync, "Allow syncing patient information to all super family members");
            chk(ui, &mut f.super_add_ins, "Copy super guarantor's primary insurance to all new super family members");
            chk(ui, &mut clone2, "New patient clones use super family instead of regular family");
        });
    }
    if phone2 != phone {
        w.set_sync_bool("PatientPhoneUsePhonenumberTable", phone2);
    }
    if clone2 != clone_super {
        w.set_sync_bool("CloneCreateSuperFamily", clone2);
    }
    if trig2 != trig as i64 {
        w.synced.insert("ClaimSnapshotTriggerType".into(), family::SNAPSHOT_TRIGGERS[trig2 as usize].0.into());
    }
    if snap_lost && w.fam.snapshot_dirty {
        if let Some(m) = family::claim_snapshot_validating(w) {
            act = Some(Act::Notice(m));
        }
    }
    act
}

fn page_family_insurance(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let i = &mut w.ins;
    group(ui, "Insurance General", |ui| {
        chk(ui, &mut i.plans_shared, "InsPlan option at bottom, 'Change Plan for all subscribers', is default");
        chk(ui, &mut i.ppo_percent, "Default new insurance plans to PPO Percentage plan type");
        chk(ui, &mut i.copay_blank_zero, "Copay fee schedules treat blank entries as zero");
        chk(ui, &mut i.fixed_blank_zero, "Fixed benefit fee schedules treat blank entries as zero");
        chk(ui, &mut i.out_of_network_blank_zero, "Out of network fee schedules treat blank entries as zero");
        if chk(ui, &mut i.assign_ben, "Insurance plans default to assignment of benefits") {
            act = Some(Act::Ask(Ask::AssignBen(i.assign_ben)));
        }
        chk(ui, &mut i.ppo_sec_writeoffs, "Calculate secondary insurance PPO write-offs");
        chk(ui, &mut i.billing_type_from_plan, "Adding new primary insurance plan to patient sets billing type");
    });
    group(ui, "Write-Offs for Non-Covered Services", |ui| {
        if chk(ui, &mut i.show_ucr, "Insurance plans default to show UCR fee on claims") && i.show_ucr {
            act = Some(Act::Ask(Ask::Ucr));
        }
        chk(ui, &mut i.exclusions_ucr, "Ins plans with exclusions use UCR fee (zero out write-offs)");
        chk(ui, &mut i.exclusions_do_not_bill, "Ins plans with exclusions mark as Do Not Bill Ins");
        chk(ui, &mut i.zero_wo_annual_max, "Ins plans use UCR fee (zero out write-offs) when annual max is met");
        chk(ui, &mut i.zero_wo_freq, "Ins plans use UCR fee (zero out write-offs) when frequency or age limits are met");
    });
    group(ui, "Claims", |ui| {
        chk(ui, &mut i.charted_desc, "Use the description for the charted procedure code on printed claims");
        chk(ui, &mut i.tracking_requires_error, "Require error code when adding claim custom tracking status");
    });
    group(ui, "Coordination of Benefits (COB)", |ui| {
        if pick(ui, "pf_cob", "Coordination of Benefits (COB) rule", &mut i.cob_rule, family::COB_RULES) {
            act = Some(Act::Ask(Ask::Cob(i.cob_rule)));
        }
        let paid: Vec<Choice> = family::COB_PAID.iter().map(|c| (c.0, c.1.to_string())).collect();
        pick_choice(ui, "pf_cob_paid", "Send Paid By Other Insurance At", &mut i.cob_paid, &paid, "", false);
    });
    group(ui, "Per Visit", |ui| {
        text_row(ui, "Patient copay procedure code", &mut i.per_visit_pat_code, 90.0);
        text_row(ui, "Insurance procedure code", &mut i.per_visit_ins_code, 90.0);
    });
    act
}

fn page_account_general(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let mut aging_lost = false;
    let a = &mut w.acct;
    group(ui, "Functionality", |ui| {
        chk(ui, &mut a.balances_dont_subtract_ins, "Balances don't subtract insurance estimates");
        chk(ui, &mut a.show_payment_nums, "Show payment numbers in Account Module");
        chk(ui, &mut a.invoice_show_writeoffs, "Invoice payments grid shows write-offs");
        ui.horizontal(|ui| {
            ui.label("DateTime the currently running aging started (usually blank)");
            ui.add_enabled(false, TextEdit::singleline(&mut a.aging_begin.clone()).desired_width(170.0));
            if ui.button("Clear").clicked() {
                act = Some(Act::Ask(Ask::ClearAging));
            }
        });
        let r = text_row(ui, "Automated aging run time, Leave blank to disable", &mut a.aging_time, 90.0);
        if r.changed() {
            a.aging_dirty = true;
        }
        aging_lost = r.lost_focus();
        ui.weak("Allocation options for Line Item Accounting have been moved to a different window");
    });
    group(ui, "Commlogs", |ui| {
        chk(ui, &mut a.commlog_auto_save, "Commlogs auto save");
        if chk(ui, &mut a.show_family_comm, "Show family commlog entries by default") {
            act = Some(Act::Notice(account::RESTART_NOTICE));
        }
    });
    group(ui, "Future Dated Transactions", |ui| {
        chk(ui, &mut a.allow_future_trans, "Allow future dated transactions");
        ui.weak("(or enable one of the two options below)");
        chk(ui, &mut a.allow_future_debits, "Allow future dated patient payments");
        chk(ui, &mut a.allow_future_payments, "Allow future dated insurance payments");
    });
    if aging_lost && w.acct.aging_dirty {
        if let Some(m) = account::aging_time_validating(w) {
            act = Some(Act::Notice(m));
        }
    }
    act
}

/// A keyed list (24.3's UI.ComboBox): a remembered key the list doesn't hold shows its text. True when picked.
fn key_pick(ui: &mut egui::Ui, id: &str, label: &str, p: &mut KeyPick) -> bool {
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
        p.select(i);
    }
    picked.is_some()
}

/// A ValidTime box: checks its text as focus leaves it, with 24.3's error mark. Returns true when focus left it.
fn time_box(ui: &mut egui::Ui, label: &str, b: &mut TimeBox, today: chrono::NaiveDate, label_grey: bool) -> bool {
    ui.horizontal(|ui| {
        if label_grey {
            ui.label(RichText::new(label).color(Color32::GRAY));
        } else {
            ui.label(label);
        }
        let r = ui.add_enabled(b.enabled, TextEdit::singleline(&mut b.text).desired_width(90.0));
        if r.changed() {
            b.dirty = true;
        }
        let left = r.lost_focus();
        if left {
            b.validate(today);
        }
        if b.error {
            ui.label(RichText::new("!").color(Color32::RED).strong()).on_hover_text("Invalid time");
        }
        left
    })
    .inner
}

fn page_account_adjustments(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let a = &mut w.adj;
    group(ui, "Adjustments", |ui| {
        pick(ui, "pf_negadj", "Negative Adjustments", &mut a.negative_adj, &account2::NEGATIVE_ADJ);
        key_pick(ui, "pf_finadj", "Finance charge adj type", &mut a.finance_charge);
        key_pick(ui, "pf_billadj", "Billing charge adj type", &mut a.billing_charge);
        key_pick(ui, "pf_lateadj", "Late charge adj type", &mut a.late_charge);
        key_pick(ui, "pf_ppadj", "Payment Plan adj type", &mut a.pay_plan_adj);
    });
    group(ui, "Bad Debt Adjustments", |ui| {
        ui.horizontal_top(|ui| {
            ui.label("Current Bad Debt adj types:");
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_size(vec2(200.0, 60.0));
                for c in &a.bad_debt {
                    ui.label(&c.1);
                }
            });
            if ui.button("Edit").clicked() {
                act = Some(Act::BadDebt);
            }
        });
    });
    group(ui, "Sales Tax", |ui| {
        key_pick(ui, "pf_taxadj", "Sales Tax adj type", &mut a.sales_tax_adj);
        text_row(ui, "Sales Tax percentage", &mut a.tax_percent, 80.0);
        key_pick(ui, "pf_taxprov", "Sales Tax default provider", &mut a.sales_tax_prov);
        chk(ui, &mut a.automate_sales_tax, "Automate Sales Tax");
    });
    act
}

fn page_account_claim_send(ui: &mut egui::Ui, w: &mut PrefsWindow, cursor: &mut usize) -> Option<Act> {
    let mut act = None;
    let mut prefix_left = false;
    let a = &mut w.claim_send;
    group(ui, "Claims Send", |ui| {
        chk(ui, &mut a.ppo_use_ucr, "Use UCR fee for billed fee even if PPO fee is higher");
        chk(ui, &mut a.sig_on_file, "Claim form treating provider shows 'Signature On File' rather than name");
        chk(ui, &mut a.separate_treat_prov, "On e-claims, send treating provider info for each separate procedure");
        chk(ui, &mut a.subsc_id_uses_pat_id, "On e-claims, use Optional Patient ID instead of Subscriber ID");
        chk(ui, &mut a.validate_acn, "Require ACN# in remarks on claims with ADDP group name");
        chk(ui, &mut a.pri_hold, "Allow primary claim status to be 'Hold Until Pri Received'");
        chk(ui, &mut a.require_no_missing, "Require claims to have no missing data");
        text_row(ui, "Claim attachment export path", &mut a.attach_path, 260.0);
        pick(ui, "pf_zero", "Creating claims with $0 procedures", &mut a.zero_dollar, &account2::ZERO_DOLLAR);
        text_row(ui, "PPO write-off description (blank for \"Write-off\")", &mut a.writeoff_descript, 160.0);
    });
    group(ui, "Claims Medical", |ui| {
        chk(ui, &mut a.med_type_inst, "Set medical claims to institutional when using medical insurance");
        chk(ui, &mut a.med_prov_as_ordering, "On medical e-claims, send treating provider as ordering provider by default");
    });
    group(ui, "Claim Identification Prefix", |ui| {
        ui.horizontal(|ui| {
            let out = TextEdit::singleline(&mut a.claim_id_prefix).desired_width(220.0).show(ui);
            if let Some(c) = out.cursor_range {
                *cursor = c.primary.index.into();
            }
            prefix_left = out.response.lost_focus();
            if ui.button("Replacements").clicked() {
                act = Some(Act::Repl(Repl::ClaimIdPrefix));
            }
        });
    });
    if prefix_left {
        account2::claim_id_prefix_validating(w);
    }
    act
}

fn page_account_claim_receive(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let a = &mut w.claim_recv;
    group(ui, "Claims Receive", |ui| {
        chk(ui, &mut a.provider_income_shows, "Show provider income transfer window after entering insurance payment");
        chk(ui, &mut a.tracking_exclude_none, "Exclude 'None' as an option on Custom Tracking Status");
        chk(ui, &mut a.est_recalc_received, "Recalculate estimates for received claim procedures");
        chk(ui, &mut a.show_pay_tracking, "Show Payment Tracking column in the Edit Claim/Payment windows");
        chk(ui, &mut a.show_pat_resp, "Show Patient Responsibility column in the Edit Claim/Payment windows");
        chk(ui, &mut a.prompt_secondary, "Prompt for secondary claims");
        chk(ui, &mut a.force_secondary_status, "Remove 'Do Nothing' for secondary claims with 'Hold until Pri received'");
        chk(ui, &mut a.recalc_secondary, "Auto update secondary claim estimates when primary is received");
        chk(ui, &mut a.auto_receive_no_assign, "Auto receive claims with no assignment of benefits");
        chk(ui, &mut a.finalize_warning, "Warn users to finalize payments for received claims");
    });
    group(ui, "Claims Payments", |ui| {
        chk(ui, &mut a.allow_proc_adj, "Allow procedure adjustments from Edit Claim window");
        chk(ui, &mut a.no_writeoff_more_than_proc, "Disallow write-offs greater than the adjusted procedure fee");
        chk(ui, &mut a.no_initial_primary_more_than_proc, "Initial primary insurance payment and write-off cannot exceed adjusted proc fee");
        chk(ui, &mut a.pick_statement_type, "Claim payments prompt for Payment Type");
        pick(ui, "pf_claimcredit", "Payment exceeds procedure balance", &mut a.claim_credit, &account2::CLAIM_CREDIT);
    });
    group(ui, "Claims Medical", |ui| {
        chk(ui, &mut a.med_prompt_primary, "Prompt for primary claims");
        chk(ui, &mut a.med_force_primary, "Remove 'Do Nothing' for primary claims with 'Hold Until Pri Received' or 'Unsent'");
    });
    None
}

fn page_account_payments(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let today = w.today;
    let (mut clinic, mut prompt, mut version) = (None, None, None);
    let p = &mut w.pay;
    group(ui, "Payments", |ui| {
        let mut c = p.pay_clinic;
        if pick(ui, "pf_payclinic", "Default Clinic for patient payments", &mut c, &account2::PAY_CLINIC) {
            clinic = Some(c);
        }
        let mut on = p.prompt_pay_type;
        if chk(ui, &mut on, "Payments prompt for Payment Type") {
            prompt = Some(on);
        }
        chk(ui, &mut p.store_cc_tokens, "Automatically store credit card tokens");
        chk(ui, &mut p.email_cc_receipt, "Allow emailing credit card receipts");
        chk(ui, &mut p.neg_prod_as_income, "Income transfers treat negative production as income");
        chk(ui, &mut p.disable_merchant_buttons, "Disable merchant buttons for completed payments");
        chk(ui, &mut p.online_mark_processed, "Mark online payments as processed");
    });
    group(ui, "Unearned Income", |ui| {
        key_pick(ui, "pf_unalloc", "Default unearned type for unallocated paysplits", &mut p.unallocated);
        chk(ui, &mut p.prepay_provider, "Allow assigning unearned income to providers");
        chk(ui, &mut p.allocate_unearned_prompt, "Prompt user to allocate unearned income after creating a claim");
    });
    group(ui, "Pay Plans", |ui| {
        let mut v = p.version;
        if pick(ui, "pf_ppver", "Pay Plan charge logic", &mut v, &account2::PAY_PLAN_VERSIONS) {
            version = Some(v);
        }
        if p.hide_due_now_visible {
            chk(ui, &mut p.hide_due_now, "Hide \"Due Now\" in Payment Plans Grid");
        }
        key_pick(ui, "pf_dpp", "Payment plan unearned type", &mut p.dpp_unearned);
        time_box(ui, "Pay Plan run time", &mut p.run_time, today, false);
        chk(ui, &mut p.use_sheets, "Pay Plans use Sheets for printing");
        chk(ui, &mut p.exclude_past_activity, "Payment Plans exclude past activity by default");
        chk(ui, &mut p.save_signed_pdf, "In eClipboard and ODTouch, save signed Payment Plans as PDF");
        chk(ui, &mut p.require_lock_apr, "Require permanent lock to save a Payment Plan if there is an APR entered");
        chk(ui, &mut p.item_date_show_proc, "Use date of production as date showing");
        ui.horizontal(|ui| {
            ui.label("Payment Plan Terms and Conditions");
            if ui.button("Edit").clicked() {
                act = Some(Act::Terms);
            }
        });
    });
    if let Some(c) = clinic {
        account2::pay_clinic_changed(w, c);
    }
    if let Some(on) = prompt {
        account2::prompt_pay_type_clicked(w, on);
    }
    if let Some(v) = version {
        account2::pay_plans_version_changed(w, v);
    }
    act
}

fn page_account_rec_rep(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let today = w.today;
    let mut left = false;
    let r = &mut w.recrep;
    group(ui, "Recurring Charges (payments)", |ui| {
        key_pick(ui, "pf_cctype", "Pay type for CC", &mut r.pay_type);
        chk(ui, &mut r.use_pri_prov, "Recurring charges use primary provider instead of FIFO");
        ui.weak("only used when Paysplit allocations is set to 'Rigorous'");
        chk(ui, &mut r.use_trans_date, "Recurring charges use transaction date");
        ui.weak("otherwise, use the date the charge is scheduled to process");
        chk(ui, &mut r.show_inactive, "Recurring charges show inactive charges by default");
        chk(ui, &mut r.allow_no_pat_bal, "Allow recurring charges to run even if no family balance present");
        chk(ui, &mut r.inactivate_declined, "Automatically inactivate declined cards");
        ui.weak("recommend checked");
        if chk(ui, &mut r.recurring_automated, "Recurring charges run automatically") {
            account2::recurring_automated_clicked(r);
        }
        let grey = !r.recurring_time.enabled;
        left |= time_box(ui, "Recurring charges run time", &mut r.recurring_time, today, grey);
        ui.weak("this should be set to run after Repeating charges");
    });
    group(ui, "Repeating Charges (procedures)", |ui| {
        ui.add_enabled_ui(!r.repeat_hidden, |ui| {
            chk(ui, &mut r.repeating_run_aging, "Run aging after posting charges");
            if chk(ui, &mut r.repeating_automated, "Repeating charges run automatically") {
                account2::repeating_automated_clicked(r);
            }
        });
        let grey = !r.repeating_time.enabled;
        left |= time_box(ui, "Repeating charges run time", &mut r.repeating_time, today, grey);
        ui.weak("this should be set to run before Recurring charges");
    });
    // The Leave event runs before the box checks its text; the check above already rewrote it, which compares the same.
    if left {
        if let Some(m) = account2::rec_rep_times_leave(&w.recrep, today) {
            return Some(Act::Notice(m));
        }
    }
    None
}

/// A ValidNum box with its error mark. Returns true when focus left it.
fn num_box(ui: &mut egui::Ui, label: &str, b: &mut NumBox) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        let r = ui.add(TextEdit::singleline(&mut b.text).desired_width(80.0));
        if r.changed() {
            b.dirty = true;
        }
        let e = b.error();
        if !e.is_empty() {
            ui.label(RichText::new("!").color(Color32::RED).strong()).on_hover_text(e);
        }
        r.lost_focus()
    })
    .inner
}

fn page_main_window(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let (mut filter, mut refresh_typing) = (None, None);
    let m = &mut w.main_win;
    group(ui, "Main Window Title", |ui| {
        text_row(ui, "Title Text", &mut m.title, 260.0);
        pick(ui, "pf_showid", "Show ID in title bar", &mut m.show_id, &main_misc::SHOW_ID);
        chk(ui, &mut m.show_specialty, "Show patient specialty in main title bar and Account, Select Patient area");
        chk(ui, &mut m.show_site, "Show Site (public health must also be turned on)");
        if m.clinics {
            chk(ui, &mut m.clinic_abbr, "Use clinic abbreviation in main title bar (clinics must be turned on)");
        }
    });
    group(ui, "Select Patient Window", |ui| {
        chk(ui, &mut m.refresh, "New computers default to \u{2018}Refresh while typing\u{2019} in Select Patient window");
        let mut on = m.allow_refresh_typing;
        if chk(ui, &mut on, "Allow \u{2018}Refresh while typing\u{2019} in Select Patient window") {
            refresh_typing = Some(on);
        }
        chk(ui, &mut m.pref_fname, "Search for preferred name in first name field in Select Patient window");
        chk(ui, &mut m.show_inactive, "Show Inactive patients by default");
        chk(ui, &mut m.show_get_all, "Show Get All button in Select Patient window");
        if m.clinics {
            let mut on = m.filter_restricted;
            if chk(ui, &mut on, "Hide patients from restricted clinics when viewing \"All\" clinics") {
                filter = Some(on);
            }
        }
    });
    group(ui, "Popups Disable Timespan", |ui| {
        text_row(ui, "Default number of days until disabled", &mut m.popup_days, 60.0);
        text_row(ui, "Default timespan (hh:mm:ss) until disabled", &mut m.popup_time, 90.0);
    });
    if let Some(on) = refresh_typing {
        main_misc::allow_refresh_typing_clicked(w, on);
    }
    if let Some(on) = filter {
        main_misc::filter_restricted_clicked(w, on);
    }
    None
}

fn page_misc(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let (mut sigs_left, mut inactive_left) = (false, false);
    let m = &mut w.misc;
    group(ui, "Signal Interval", |ui| {
        sigs_left = num_box(ui, "Process signal interval in seconds.  Leave blank to disable", &mut m.process_sigs);
        inactive_left = num_box(ui, "Disable signal interval after this many minutes of user inactivity", &mut m.signal_inactive);
        num_box(ui, "Check alert interval in seconds", &mut m.alert_interval);
        num_box(ui, "Disable alert interval after this many minutes of user inactivity", &mut m.inactive_alert);
    });
    group(ui, "Language", |ui| {
        ui.horizontal(|ui| {
            ui.label("Languages used by patients");
            ui.add_enabled(false, Button::new("Edit Languages")).on_disabled_hover_text("Not built yet in this program");
        });
        ui.horizontal(|ui| {
            ui.label("Language and region used by program");
            ui.add_enabled(false, TextEdit::singleline(&mut m.language_region.clone()).desired_width(200.0));
            ui.add_enabled(false, Button::new("...")).on_disabled_hover_text("Not built yet in this program");
        });
        chk(ui, &mut m.ime, "Text boxes use foreign language Input Method Editor (IME) composition");
    });
    ui.horizontal(|ui| {
        ui.label("Currency number of digits after decimal");
        ui.add_enabled(false, TextEdit::singleline(&mut m.num_decimals.clone()).desired_width(40.0));
        ui.add_enabled(false, Button::new("...")).on_disabled_hover_text("Not built yet in this program");
    });
    ui.horizontal(|ui| {
        ui.label("Sync code for CEMT");
        ui.add(TextEdit::singleline(&mut m.sync_code).desired_width(160.0));
        if ui.button("Clear").clicked() {
            m.sync_code.clear();
        }
    });
    text_row(ui, "Update Server", &mut m.web_service_server, 200.0);
    num_box(ui, "Alert when within this value of the maximum allowed Cloud Sessions", &mut m.cloud_sessions);
    if m.clinics {
        pick(ui, "pf_trackclinic", "Track Last Clinic By", &mut m.track_clinic, &main_misc::TRACK_CLINIC);
    }
    chk(ui, &mut m.submit_exceptions, "Automatically submit unhandled exceptions");
    num_box(ui, "Number of Audit Trail entries displayed", &mut m.audit_entries);
    if m.audit_reporting_visible {
        chk(ui, &mut m.audit_reporting_server, "Audit Trail uses Reporting Server");
    }
    chk(ui, &mut m.backup_indexes_disabled, "Disable indexes to speed up automatic backups");
    let mut msg = None;
    if sigs_left {
        msg = main_misc::process_sigs_validating(w);
    }
    if inactive_left {
        msg = msg.or(main_misc::signal_inactive_validating(w));
    }
    msg.map(Act::Notice)
}

fn page_treat_plan(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let mut sort = None;
    let t = &mut w.tp;
    group(ui, "Treatment Plan", |ui| {
        ui.label("Default Note");
        ui.add(TextEdit::multiline(&mut t.note).desired_rows(4).desired_width(520.0));
        if t.show_completed_visible {
            chk(ui, &mut t.show_completed, "Show completed work on graphical tooth chart");
        }
        chk(ui, &mut t.itemized, "Show itemized fees");
        chk(ui, &mut t.save_signed, "Save signed Treatment Plans to PDF");
        chk(ui, &mut t.prompt_save, "When saving Treatment Plans, prompt for name change");
    });
    if !t.random_keys {
        group(ui, "Sort procedures by", |ui| {
            ui.horizontal(|ui| {
                if ui.radio(t.sort_tooth, "Tooth").clicked() {
                    sort = Some(true);
                }
                if ui.radio(!t.sort_tooth, "Order Entered").clicked() {
                    sort = Some(false);
                }
            });
        });
    }
    group(ui, "Discounts", |ui| {
        key_pick(ui, "pf_tpdisc", "Procedure discount adj type", &mut t.discount_type);
        text_row(ui, "Default Procedure discount percentage", &mut t.discount_percent, 80.0);
    });
    group(ui, "Insurance History", |ui| {
        egui::Grid::new("pf_inshist").num_columns(2).show(ui, |ui| {
            for ((_, label), text) in tp_chart::INS_HIST.iter().zip(t.ins_hist.iter_mut()) {
                ui.label(*label);
                ui.add(TextEdit::singleline(text).desired_width(160.0));
                ui.end_row();
            }
        });
    });
    if let Some(tooth) = sort {
        if let Some(m) = tp_chart::tp_sort_clicked(w, tooth) {
            act = Some(Act::Notice(m));
        }
    }
    act
}

fn page_freq_limit(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let f = &mut w.freq;
    chk(ui, &mut f.check_frequency, "Enable Insurance Frequency Checking");
    group(ui, "Discount Plan Frequency Limitations", |ui| {
        ui.weak("(all codes should be comma separated)");
        egui::Grid::new("pf_freq").num_columns(2).show(ui, |ui| {
            for ((_, label), text) in tp_chart::FREQ_CODES.iter().zip(f.codes.iter_mut()) {
                ui.label(*label);
                ui.add(TextEdit::singleline(text).desired_width(200.0));
                ui.end_row();
            }
        });
    });
    None
}

/// A read-only box with a "..." button.
fn pick_row(ui: &mut egui::Ui, label: &str, text: &str, kind: PickKind, act: &mut Option<Act>) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add_enabled(false, TextEdit::singleline(&mut text.to_string()).desired_width(180.0));
        if ui.button("...").on_hover_text(label).clicked() {
            *act = Some(Act::Pick(kind));
        }
    });
}

fn page_chart_general(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let c = &mut w.chart;
    group(ui, "Functionality", |ui| {
        if !c.medical {
            pick(ui, "pf_tooth", "Tooth Nomenclature", &mut c.tooth_nomenclature, &tp_chart::TOOTH_NOMENCLATURE);
        }
        chk(ui, &mut c.auto_clear_entry, "Reset entry status to 'TreatPlan' when switching patients");
        chk(ui, &mut c.prov_color, "Use provider color in chart");
        pick(ui, "pf_codesort", "Procedure Code List sort", &mut c.proc_code_sort, &tp_chart::PROC_CODE_SORT);
        text_row(ui, "Medication Order default days until stop date", &mut c.med_stop_days, 60.0);
        chk(ui, &mut c.screenings_sheets, "Screenings use Sheets");
        if c.clinics {
            chk(ui, &mut c.rx_clinic_selected, "Rx use selected clinic from Clinics menu instead of selected patient's default clinic");
        }
        chk(ui, &mut c.alert_radiology, "OpenDentalService alerts for scheduled non-CPOE radiology procedures");
        chk(ui, &mut c.ortho_checkboxes, "Automatically check and uncheck ortho mode and show grid checkboxes based on selection of Ortho tab ");
    });
    group(ui, "Perio", |ui| {
        chk(ui, &mut c.perio_skip_missing, "Perio exams always skip missing teeth");
        chk(ui, &mut c.perio_implants, "Perio exams treat implants as not missing");
    });
    group(ui, "Appointments", |ui| {
        chk(ui, &mut c.non_patient_warn, "Non-Patient warning");
        chk(ui, &mut c.planned_prompt, "Prompt for Planned Appointment");
    });
    group(ui, "EHR Medical History", |ui| {
        pick_row(ui, "Indicator patient has no problems", &c.problems_text, PickKind::Problems, &mut act);
        pick_row(ui, "Indicator patient has no medications", &c.meds_text, PickKind::Medications, &mut act);
        pick_row(ui, "Indicator patient has no allergies", &c.allergies_text, PickKind::Allergies, &mut act);
    });
    group(ui, "Medical Codes", |ui| {
        chk(ui, &mut c.medical_fee, "Use medical fee for new procedures");
        chk(ui, &mut c.icd10, "Use ICD-10 Diagnosis Codes");
        let kind = if c.icd10 { PickKind::Icd10 } else { PickKind::Icd9 };
        let label = c.icd_label();
        ui.horizontal(|ui| {
            ui.label(label);
            ui.add(TextEdit::singleline(&mut c.icd_default).desired_width(90.0));
            if ui.button("...").on_hover_text("Diagnosis code").clicked() {
                act = Some(Act::Pick(kind));
            }
        });
    });
    act
}

fn page_chart_procedures(ui: &mut egui::Ui, w: &mut PrefsWindow) -> Option<Act> {
    let mut act = None;
    let p = &mut w.procs;
    group(ui, "Procedures", |ui| {
        chk(ui, &mut p.prov_changes_cp, "Changing treating provider updates Claim Proc provider");
        chk(ui, &mut p.allow_complete, "Allow setting procedures complete");
        chk(ui, &mut p.require_auto_codes, "Require use of suggested auto codes");
        if chk(ui, &mut p.backdate_estimates, "Allow estimates to be created for backdated completed procedures") && p.backdate_estimates {
            act = Some(Act::Password);
        }
        pick(ui, "pf_feeupd", "Procedure fee update behavior", &mut p.fee_update_prompt, &tp_chart::FEE_UPDATE_PROMPT);
        if chk(ui, &mut p.locking_allowed, "Procedure locking is allowed") {
            act = Some(if p.locking_allowed { Act::Ask(Ask::Locking) } else { Act::Notice(tp_chart::LOCKING_OFF_NOTICE) });
        }
    });
    group(ui, "Procedure Notes", |ui| {
        chk(ui, &mut p.sigs_blocked, "Block procedure note signatures when there are uncompleted auto note prompts");
        chk(ui, &mut p.prompt_auto_note, "Procedures Prompt For Auto Note");
        chk(ui, &mut p.signature_digital, "Allow digital signatures");
        chk(ui, &mut p.group_note_aggregate, "When creating a Group Note, aggregate procedure notes");
        chk(ui, &mut p.provider_sig_only, "Notes can only be signed by providers");
        chk(ui, &mut p.note_concurrency_merge, "Procedure notes merge together when concurrency issues occur");
    });
    act
}

/// The answer to a question: runs the action. Returns a message to show.
fn answer(s: &mut Session, w: &mut PrefsWindow, a: Ask, yes: bool) -> Option<String> {
    if a == Ask::Locking {
        // OK keeps the box checked; Cancel unchecks it.
        w.procs.locking_allowed = yes;
        return None;
    }
    if !yes {
        return None;
    }
    let r = match a {
        Ask::LockTimes => s.prefs_lock_all_appt_times().map(|_| None),
        Ask::PhoneSync => s.prefs_sync_phone_numbers(w).map(|_| Some("Done".to_string())),
        Ask::AssignBen(on) => s.prefs_set_all_assign_ben(on).map(|n| n.map(|n| format!("Plans affected: {n}"))),
        Ask::Ucr => s.prefs_set_all_plans_ucr().map(|n| Some(format!("Plans affected: {n}"))),
        Ask::Cob(rule) => s.prefs_set_all_cob_rule(rule).map(|_| None),
        Ask::ClearAging => s.prefs_clear_aging_begin(w).map(|_| None),
        Ask::Locking => Ok(None),
    };
    match r {
        Ok(m) => m,
        Err(e) if e.0.is_empty() => None,
        Err(e) => Some(e.0),
    }
}

fn question(a: Ask) -> (&'static str, bool) {
    match a {
        Ask::LockTimes => ("Would you like to lock appointment times for all existing appointments?", true),
        Ask::PhoneSync => (PHONE_SYNC_QUESTION, false),
        Ask::AssignBen(on) => (Session::prefs_assign_ben_question(on), true),
        Ask::Ucr => ("Would you like to immediately change all plans to show office UCR fees on claims?", true),
        Ask::Cob(_) => ("Would you like to change the COB rule for all existing insurance plans?", true),
        Ask::ClearAging => (account::CLEAR_AGING_QUESTION, true),
        Ask::Locking => (tp_chart::LOCKING_QUESTION, false),
    }
}

impl Main {
    pub(super) fn setup_prefs_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            return;
        }
        if ui.button("Preferences").clicked() {
            let st = &mut self.setup_prefs;
            match self.session.prefs_open() {
                Ok(w) => {
                    st.win = Some(w);
                    st.page = 0;
                }
                Err(e) => st.notice = Some(e.0),
            }
            ui.close();
        }
    }

    pub(super) fn setup_prefs_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // Ortho Chart Display Fields (ShowDialog): the Preferences window waits while it is open.
        if self.ortho_chart.setup.as_ref().is_some_and(|w| w.from_prefs) {
            return Ok(());
        }
        if std::mem::take(&mut self.setup_prefs.p3.open_ortho_fields) {
            self.ortho_setup_open_from_prefs();
            return Ok(());
        }
        let st = &mut self.setup_prefs;
        let s = &mut self.session;
        if st.saved {
            st.saved = false;
            return self.after_change();
        }
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("pf_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(m.replace("\r\n", "\n"));
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        let Some(w) = st.win.as_mut() else { return Ok(()) };
        if let Some(m) = pages3::modals(ctx, s, w, &mut st.p3) {
            st.notice = m;
            return Ok(());
        }
        if let Some(q) = w.question.clone() {
            let (text, cancel) = q.text();
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("pf_saveq")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(text.replace("\r\n", "\n"));
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        ans = Some(Ask3::Yes);
                    }
                    if ui.button("No").clicked() {
                        ans = Some(Ask3::No);
                    }
                    if cancel && ui.button("Cancel").clicked() {
                        ans = Some(Ask3::Cancel);
                    }
                });
            });
            if let Some(a) = ans {
                w.answer(a);
                st.resave = true;
            }
            return Ok(());
        }
        if let Some((kind, search, rows, row)) = st.picker.as_mut() {
            let kind = *kind;
            let (mut ok, mut cancel, mut refresh) = (false, false, false);
            egui::Modal::new(egui::Id::unique("pf_picker")).show(ctx, |ui| {
                ui.set_width(560.0);
                ui.heading(match kind {
                    PickKind::Problems => "Problems",
                    PickKind::Medications => "Medications",
                    PickKind::Allergies => "Allergies",
                    PickKind::Icd9 => "ICD9s",
                    PickKind::Icd10 => "ICD10s",
                });
                if matches!(kind, PickKind::Icd9 | PickKind::Icd10) {
                    ui.horizontal(|ui| {
                        ui.label("Code or description");
                        ui.add(TextEdit::singleline(search).desired_width(200.0));
                        refresh = ui.button("Search").clicked();
                    });
                }
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    egui::Grid::new("pf_pick_grid").striped(true).num_columns(2).show(ui, |ui| {
                        for (i, r) in rows.iter().enumerate() {
                            let b = ui.add(Button::selectable(*row == Some(i), &r.1));
                            if b.clicked() {
                                *row = Some(i);
                            }
                            if b.double_clicked() {
                                *row = Some(i);
                                ok = true;
                            }
                            ui.label(&r.2);
                            ui.end_row();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ok |= ui.add_enabled(row.is_some(), Button::new("OK")).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if refresh {
                match s.prefs_pick_rows(kind, search) {
                    Ok(r) => {
                        *rows = r;
                        *row = None;
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            } else if ok {
                if let Some(r) = row.and_then(|i| rows.get(i)).cloned() {
                    if let Err(e) = s.prefs_picked(w, kind, &r) {
                        st.notice = Some(e.0);
                    }
                }
                st.picker = None;
            } else if cancel {
                st.picker = None;
            }
            return Ok(());
        }
        if let Some(pw) = st.password.as_mut() {
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("pf_password")).show(ctx, |ui| {
                ui.label("Please enter password");
                ui.add(TextEdit::singleline(pw).password(true).desired_width(220.0));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ans = Some(Some(pw.clone()));
                    }
                    if ui.button("Cancel").clicked() {
                        ans = Some(None);
                    }
                });
            });
            if let Some(a) = ans {
                st.password = None;
                if let Some(m) = tp_chart::backdate_password(w, a.as_deref()) {
                    st.notice = Some(m.into());
                }
            }
            return Ok(());
        }
        if let Some((target, row)) = st.repl.as_mut() {
            let (kinds, allow_phi) = target.kinds();
            let target = *target;
            let (mut ok, mut close, mut picked) = (false, false, None);
            egui::Modal::new(egui::Id::unique("pf_repl")).show(ctx, |ui| {
                ui.set_width(640.0);
                ui.heading("Replacement Fields");
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    egui::Grid::new("pf_repl_grid").striped(true).num_columns(3).show(ui, |ui| {
                        ui.strong("Type");
                        ui.strong("Replacement");
                        ui.strong("Description");
                        ui.end_row();
                        for (i, (t, f, d)) in replacements::FIELDS.iter().enumerate() {
                            let color = if !kinds.contains(t) {
                                Color32::RED
                            } else if !allow_phi && replacements::is_phi(f) {
                                Color32::from_rgb(47, 79, 79)
                            } else {
                                ui.visuals().text_color()
                            };
                            let r = ui.add(Button::selectable(*row == Some(i), RichText::new(*t).color(color)));
                            if r.clicked() {
                                *row = Some(i);
                            }
                            if r.double_clicked() {
                                picked = Some(i);
                            }
                            ui.label(RichText::new(*f).color(color));
                            ui.label(RichText::new(*d).color(color));
                            ui.end_row();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    // OK shows only in selection mode (the claim prefix); the terms editor picks by double-click.
                    if target == Repl::ClaimIdPrefix && ui.button("OK").clicked() {
                        ok = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
            let choice = if ok { Some(*row) } else { picked.map(Some) };
            if let Some(r) = choice {
                match replacements::pick(r, kinds, allow_phi) {
                    Ok(field) => {
                        match target {
                            Repl::ClaimIdPrefix => {
                                st.prefix_cursor = insert_at(&mut w.claim_send.claim_id_prefix, st.prefix_cursor, field);
                            }
                            Repl::Terms => {
                                if let Some(t) = st.terms.as_mut() {
                                    st.terms_cursor = insert_at(t, st.terms_cursor, field);
                                }
                            }
                        }
                        st.repl = None;
                    }
                    Err(m) => st.notice = Some(m.into()),
                }
            } else if close {
                st.repl = None;
            }
            return Ok(());
        }
        if let Some(t) = st.terms.as_mut() {
            let (mut save, mut cancel, mut repl) = (false, false, false);
            egui::Modal::new(egui::Id::unique("pf_terms")).show(ctx, |ui| {
                ui.set_width(560.0);
                ui.heading("Payment Plan Terms and Conditions");
                let out = TextEdit::multiline(t).desired_rows(12).desired_width(540.0).show(ui);
                if let Some(c) = out.cursor_range {
                    st.terms_cursor = c.primary.index.into();
                }
                ui.horizontal(|ui| {
                    repl = ui.button("Replacements").clicked();
                    save = ui.button("Save").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if repl {
                st.repl = Some((Repl::Terms, None));
            } else if save {
                w.pay.terms = st.terms.take().unwrap_or_default();
            } else if cancel {
                st.terms = None;
            }
            return Ok(());
        }
        if let Some(bp) = st.bad_debt.as_mut() {
            let (mut ok, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("pf_baddebt")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.heading("Definition Picker");
                ui.label("AdjTypes");
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    egui::Grid::new("pf_bd_grid").striped(true).num_columns(3).show(ui, |ui| {
                        ui.strong("Definition");
                        ui.strong("ItemValue");
                        ui.strong("Hidden");
                        ui.end_row();
                        for r in bp.rows.iter().filter(|r| bp.show_hidden || !r.3) {
                            let on = bp.selected.contains(&r.0);
                            if ui.add(Button::selectable(on, &r.1)).clicked() {
                                if on {
                                    bp.selected.retain(|x| *x != r.0);
                                } else {
                                    bp.selected.push(r.0);
                                }
                            }
                            ui.label(&r.2);
                            ui.label(if r.3 { "X" } else { "" });
                            ui.end_row();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut bp.show_hidden, "Show hidden").clicked() && !bp.show_hidden {
                        // Rows that stop showing lose their selection, as the grid refills.
                        let hidden: Vec<i64> = bp.rows.iter().filter(|r| r.3).map(|r| r.0).collect();
                        bp.selected.retain(|x| !hidden.contains(x));
                    }
                    if ui.button("None").clicked() {
                        bp.selected.clear();
                    }
                    ok = ui.button("OK").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if ok {
                w.adj.bad_debt = account2::bad_debt_picked(&bp.rows, &bp.selected, bp.show_hidden);
                st.bad_debt = None;
            } else if cancel {
                st.bad_debt = None;
            }
            return Ok(());
        }
        if let Some(a) = st.ask {
            let (text, yes_no) = question(a);
            let mut ans = None;
            egui::Modal::new(egui::Id::unique("pf_ask")).show(ctx, |ui| {
                ui.set_max_width(480.0);
                if matches!(a, Ask::AssignBen(_)) {
                    ui.label(RichText::new("Change all plans?").strong());
                }
                ui.label(text.replace("\r\n", "\n"));
                ui.horizontal(|ui| {
                    if ui.button(if yes_no { "Yes" } else { "OK" }).clicked() {
                        ans = Some(true);
                    }
                    if ui.button(if yes_no { "No" } else { "Cancel" }).clicked() {
                        ans = Some(false);
                    }
                });
            });
            if let Some(yes) = ans {
                st.ask = None;
                st.notice = answer(s, w, a, yes);
            }
            return Ok(());
        }
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        let mut act = None;
        let mut act3 = None;
        egui::Window::new("Preferences").id(egui::Id::unique("pf_win")).default_size([1000.0, 640.0]).max_size([1200.0, 760.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(230.0);
                    egui::ScrollArea::vertical().id_salt("pf_tree").max_height(560.0).show(ui, |ui| {
                        for (i, (name, child, built)) in PAGES.iter().enumerate() {
                            if !cd_core::setup_prefs::page_visible(w, name) {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                if *child {
                                    ui.add_space(16.0);
                                }
                                let text = if *built { RichText::new(*name) } else { RichText::new(*name).color(Color32::GRAY) };
                                let r = ui.add_enabled(*built, Button::selectable(st.page == i, text));
                                if r.clicked() {
                                    st.page = i;
                                }
                                r.on_disabled_hover_text("Not built yet in this program");
                            });
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("pf_page").max_height(560.0).auto_shrink([false, false]).show(ui, |ui| {
                        ui.heading(PAGES[st.page].0);
                        act = match PAGES[st.page].0 {
                            "Main Window - General" => page_main_window(ui, w),
                            "Miscellaneous" => page_misc(ui, w),
                            "Appointment - General" => page_appt_general(ui, w),
                            "Appearance" => page_appt_appearance(ui, w),
                            "Family - General" => page_family_general(ui, w),
                            "Insurance" => page_family_insurance(ui, w),
                            "Account - General" => page_account_general(ui, w),
                            "Adjustments" => page_account_adjustments(ui, w),
                            "Claim - Send" => page_account_claim_send(ui, w, &mut st.prefix_cursor),
                            "Claim - Receive" => page_account_claim_receive(ui, w),
                            "Payments" => page_account_payments(ui, w),
                            "Recurring and Repeating Charges" => page_account_rec_rep(ui, w),
                            "Treat' Plan - General" => page_treat_plan(ui, w),
                            "Frequency Limitations" => page_freq_limit(ui, w),
                            "Chart - General" => page_chart_general(ui, w),
                            "Procedures" => page_chart_procedures(ui, w),
                            _ => {
                                act3 = match PAGES[st.page].0 {
                                    "Imaging - General" => pages3::page_imaging(ui, w),
                                    "Manage - General" => pages3::page_manage(ui, s, w),
                                    "Billing Statements" => pages3::page_billing(ui, w),
                                    "Ortho" => pages3::page_ortho(ui, w, &mut st.p3),
                                    "Enterprise - General" => pages3::page_ent_general(ui, w),
                                    "Account" => pages3::page_ent_account(ui, w),
                                    "Appts" => pages3::page_ent_appts(ui, w),
                                    "Family" => pages3::page_ent_family(ui, w),
                                    "Manage" => pages3::page_ent_manage(ui, w),
                                    "Reports" => pages3::page_ent_reports(ui, w),
                                    "Server Connections - General" => pages3::page_servers(ui, w),
                                    "Experimental" => pages3::page_experimental(ui, w),
                                    _ => None,
                                };
                                None
                            }
                        };
                    });
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                });
            });
        });
        match act {
            Some(Act::Ask(Ask::AssignBen(on))) => {
                // 24.3 checks InsPlanChangeAssign without a message and stops when it's missing.
                if s.has_permission(cd_model::EnumPermType::InsPlanChangeAssign).unwrap_or(false) {
                    st.ask = Some(Ask::AssignBen(on));
                }
            }
            Some(Act::Ask(Ask::ClearAging)) => match s.prefs_clear_aging_begin_allowed(w) {
                Ok(true) => st.ask = Some(Ask::ClearAging),
                Ok(false) => {}
                Err(e) => st.notice = Some(e.0),
            },
            Some(Act::Ask(a)) => st.ask = Some(a),
            Some(Act::Notice(m)) => st.notice = Some(m.into()),
            Some(Act::BadDebt) => match s.prefs_bad_debt_picker() {
                Ok(rows) => {
                    let show_hidden = account2::bad_debt_show_hidden(&rows, &w.adj.bad_debt);
                    let selected = w.adj.bad_debt.iter().map(|c| c.0).collect();
                    st.bad_debt = Some(BadDebtPicker { rows, selected, show_hidden });
                }
                Err(e) => st.notice = Some(e.0),
            },
            Some(Act::Repl(r)) => st.repl = Some((r, None)),
            Some(Act::Pick(kind)) => match s.prefs_pick_rows(kind, "") {
                Ok(rows) => st.picker = Some((kind, String::new(), rows, None)),
                Err(e) => st.notice = Some(e.0),
            },
            Some(Act::Password) => st.password = Some(String::new()),
            Some(Act::Terms) => {
                st.terms_cursor = w.pay.terms.chars().count();
                st.terms = Some(w.pay.terms.clone());
            }
            Some(Act::PhoneSyncNow) => {
                st.notice = Some(match s.prefs_sync_phone_numbers(w) {
                    Ok(()) => "Done".into(),
                    Err(e) => format!("The patient phone number sync failed with the message:\n{}\nPlease try again.", e.0),
                })
            }
            None => {}
        }
        if let Some(a) = act3 {
            if let Some(m) = pages3::act(s, w, &mut st.p3, a) {
                st.notice = Some(m);
            }
        }
        if save || std::mem::take(&mut st.resave) {
            let r = s.prefs_save(w);
            // The notices a save showed on its way (Ortho's restart notice).
            let shown = std::mem::take(&mut w.notices).join("\n");
            match r {
                Ok(()) => {
                    let close_program = w.close_program;
                    let r = s.prefs_close(w);
                    st.win = None;
                    st.saved = true;
                    if !shown.is_empty() {
                        st.notice = Some(shown);
                    }
                    r.map_err(|e| e.0)?;
                    if close_program {
                        // 24.3 closes the program so the imaging module can switch.
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                // An empty message: a question is waiting, or the user stopped the save.
                Err(e) if e.0.is_empty() => {}
                Err(e) => st.notice = Some(if shown.is_empty() { e.0 } else { format!("{shown}\n{}", e.0) }),
            }
        } else if cancel || !open {
            let r = s.prefs_close(w);
            st.win = None;
            r.map_err(|e| e.0)?;
        }
        Ok(())
    }
}
