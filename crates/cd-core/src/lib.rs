//! The rules of the practice, on top of its tables. Where the code comes from: see NOTICE.
pub mod appt_edit;
pub mod appt_lists;
pub mod appt_panel;
pub mod appt_search;
pub mod main_window;
pub mod appt_lists2;
pub mod appt_more3;
pub mod ins_verify;
pub mod appt_fields;
pub mod automation;
pub mod appts_other;
pub mod auth;
pub mod chart;
pub mod chart_entry;
pub mod chart_tabs;
pub mod proc_edit;
pub mod proc_multi;
pub mod proc_buttons;
pub mod prog_notes;
pub mod group_note;
pub mod claims;
pub mod claims_more2;
pub mod clinics;
pub mod clinics_setup;
pub mod clinics_more;
pub mod clinics_reports;
pub mod clinics_billing;
pub mod pay_plans;
pub mod dyn_plans;
pub mod discount;
pub mod deposits;
pub mod deposit_slip;
pub mod time_clock;
pub mod time_card;
pub mod time_card_print;
pub mod supplies;
pub mod messaging;
pub mod msg_buttons;
pub mod schedule_setup;
pub mod blockouts;
pub mod accounting;
pub mod backup;
pub mod billing;
pub mod billing_setup;
pub mod billing_send;
pub mod claims_send;
pub mod claim_print;
pub mod email;
pub mod markup;
pub mod markup_table;
pub mod html_text;
pub mod letter_merge;
pub mod spell;
pub mod perio;
pub mod perio_more;
pub mod raster;
pub mod rx;
pub mod rx_manage;
pub mod recall_edit;
pub mod recall_list;
pub mod reactivations;
pub mod commlog_edit;
pub mod recall_sched;
pub mod recall_print;
pub mod signals;
pub mod report;
pub mod report_daily;
pub mod report_monthly;
pub mod report_lists;
pub mod report_more;
pub mod report_accounting;
pub mod report_complex;
pub mod report_print;
pub mod grid_print;
pub mod print_more;
pub mod report_raw;
pub mod user_query;
pub mod setup_core;
pub mod setup_ins;
pub mod setup_provs;
pub mod setup_appts;
pub mod setup_fees;
pub mod fee_groups;
pub mod setup_security;
pub mod setup_clinical;
pub mod setup_prefs;
pub mod setup_display;
pub mod patient_select;
pub mod pt_info;
pub mod public_health;
pub mod ins_import834;
pub mod acct_ins;
pub mod ortho_chart;
pub mod ortho_case;
pub mod medical;
pub mod vitals;
mod vitals_lms;
pub mod patient_add;
pub mod setup_misc;
pub mod setup_sheets;
pub mod sheets_fill;
pub mod screening;
pub mod signatures;
pub mod tp_sign;
pub mod auto_note_compose;
pub mod statements;
pub mod sheets_print;
pub mod referrals;
pub mod lists_more;
pub mod lists_more2;
pub mod pat_field_edit;
pub mod misc_tools;
pub mod repeat_charges;
pub mod tools_charges;
pub mod audit_trail;
pub mod images;
pub mod dicom;
pub mod mounts;
pub mod tasks;
pub mod tasks_edit;
pub mod task_search;
pub mod task_attach;
pub mod task_blocks;
pub mod task_reminders;
pub mod tooth_chart;
pub mod tooth_lines;
pub mod tooth_render;
pub mod config;
pub mod estimates;
pub mod bluebook;
pub mod ins_hist;
pub mod treat_plan;
pub mod treat_plan_print;
pub mod treat_plan_more;
pub mod family;
pub mod family_tools;
pub mod format;
pub mod grid;
pub mod notes;
pub mod perm;
pub mod recall;
pub mod appt_complete;
pub mod appt_break;
pub mod appt_toolbar;
pub mod appt_print;
pub mod add_estimate;
pub mod appt_move;
pub mod aging;
pub mod account;
pub mod account_entries;
pub mod adjust;
pub mod adj_multi;
pub mod payment;
pub mod income_transfer;
pub mod pay_plan_select;
pub mod paysplit_edit;
pub mod dotnet_sort;
pub mod recordings;
pub mod schedule;
pub mod security_log;
pub mod wave;
pub mod x837;
pub mod x835;
pub mod x277;
mod x277_codes;
pub mod etrans_view;
pub mod era_pay;
pub mod era_print;

use cd_db::{Db, DbError, Settings};
use cd_model::Userod;
use std::fmt;

/// A failure with a message that can be shown to the user as it is.
#[derive(Debug)]
pub struct Error(pub String);
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl From<DbError> for Error {
    fn from(e: DbError) -> Self {
        Error(e.to_string())
    }
}
pub type Result<T> = std::result::Result<T, Error>;
pub(crate) fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(Error(message.into()))
}

/// The database and who is logged on to it.
pub struct Session {
    pub db: Db,
    pub user: Userod,
    pub groups: Vec<i64>,
    /// Today's date for insurance estimates, fixed by tests that compare with results saved on another day.
    pub today_override: Option<chrono::NaiveDate>,
}

impl Session {
    /// Today, or the date a test fixed.
    pub fn today(&self) -> chrono::NaiveDate {
        self.today_override.unwrap_or_else(|| chrono::Local::now().date_naive())
    }
}

const OLDEST: (u32, u32) = (24, 3);
const NEWEST: (u32, u32) = (26, 2);

/// Connects, and refuses a database this program could harm or misread.
pub fn open(settings: &Settings) -> Result<Db> {
    let mut db = Db::connect(settings)?;
    if !db.has_table("preference") || !db.has_table("userod") {
        return fail("This is not a dental practice database.");
    }
    let version = db.pref("DataBaseVersion")?.unwrap_or_default();
    let mut parts = version.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
    let found = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    if found < OLDEST || found > NEWEST {
        return fail(format!("The database is version {version}. This program works with 24.3 to 26.2."));
    }
    if db.pref("CorruptedDatabase")?.as_deref() == Some("1") {
        return fail("The database is marked as corrupted, because an update failed. It has to be repaired with your main dental program first.");
    }
    if let Some(computer) = db.pref("UpdateInProgressOnComputerName")?.filter(|x| !x.is_empty()) {
        return fail(format!("A database update is in progress on {computer}. Try again when it has finished."));
    }
    let ecw = db.select::<cd_model::Program>("WHERE ProgName = 'eClinicalWorks' AND Enabled = 1", ())?;
    if !ecw.is_empty() {
        return fail("This office logs on through eClinicalWorks, which this program does not support.");
    }
    Ok(db)
}

/// Removes [[auto note]] prompts (Regex \[\[.+?\]\]).
pub(crate) fn proc_edit_strip(note: &str) -> String {
    let mut out = String::new();
    let mut rest = note;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        match after.char_indices().skip(1).find(|(i, _)| after[*i..].starts_with("]]")) {
            Some((end, _)) => {
                out += &rest[..start];
                rest = &after[end + 2..];
            }
            None => break,
        }
    }
    out + rest
}
pub mod account_more2;
pub mod merge_tools;
pub mod dbm;
pub mod setup_more2;
pub mod tools_more2;
pub mod school_tools;
pub mod setup_wizard;
