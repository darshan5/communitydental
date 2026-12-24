//! Setup > Preferences (FormPreferences): the page tree on the left, the selected page on the right, Save and Cancel.
//! `setup_prefs_menu` adds the item to the Setup menu; `setup_prefs_show` draws the window. Boxes that act at once in
//! 24.3 (lock every appointment's time, the phone number sync, changing every insurance plan, clearing the aging lock)
//! ask the same questions and act at once here.
use super::shell::Main;
use super::Outcome;
use cd_core::setup_prefs::{account, appts, family, Choice, PrefsWindow, PAGES};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

#[cfg(test)]
#[path = "setup_prefs/prefs_test.rs"]
mod prefs_test;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    LockTimes,
    PhoneSync,
    AssignBen(bool),
    Ucr,
    Cob(i64),
    ClearAging,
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
}

/// Something a page asked for.
enum Act {
    Ask(Ask),
    Notice(&'static str),
    PhoneSyncNow,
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

/// The answer to a question: runs the action. Returns a message to show.
fn answer(s: &mut Session, w: &mut PrefsWindow, a: Ask, yes: bool) -> Option<String> {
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
                    st.page = 2;
                }
                Err(e) => st.notice = Some(e.0),
            }
            ui.close();
        }
    }

    pub(super) fn setup_prefs_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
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
        egui::Window::new("Preferences").id(egui::Id::unique("pf_win")).default_size([1000.0, 640.0]).max_size([1200.0, 760.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(230.0);
                    egui::ScrollArea::vertical().id_salt("pf_tree").max_height(560.0).show(ui, |ui| {
                        for (i, (name, child, built)) in PAGES.iter().enumerate() {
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
                            "Appointment - General" => page_appt_general(ui, w),
                            "Appearance" => page_appt_appearance(ui, w),
                            "Family - General" => page_family_general(ui, w),
                            "Insurance" => page_family_insurance(ui, w),
                            "Account - General" => page_account_general(ui, w),
                            _ => None,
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
            Some(Act::PhoneSyncNow) => {
                st.notice = Some(match s.prefs_sync_phone_numbers(w) {
                    Ok(()) => "Done".into(),
                    Err(e) => format!("The patient phone number sync failed with the message:\n{}\nPlease try again.", e.0),
                })
            }
            None => {}
        }
        if save {
            match s.prefs_save(w) {
                Ok(()) => {
                    let r = s.prefs_close(w);
                    st.win = None;
                    st.saved = true;
                    r.map_err(|e| e.0)?;
                }
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            let r = s.prefs_close(w);
            st.win = None;
            r.map_err(|e| e.0)?;
        }
        Ok(())
    }
}
