//! Tools > Database Maintenance (FormDatabaseMaintenance): the Checks, Hidden, Old and Tools tabs, the CHECK TABLE
//! pass run first (DatabaseMaintenances.MySQLTables), each check in Check, Fix or Break Down mode with 24.3's text and
//! fixes, the databasemaintenance rows (hidden, old, last run) and the day's log in the A to Z DBMLogs folder.
//! The checks not ported yet answer with a "not built" line and change nothing.
mod checks;
mod check_tables;
mod checks2;
mod checks3;
mod checks4;
mod checks5;
mod checks6;
pub mod list;

use crate::grid::{cells, Grid};
use crate::images::Storage;
use crate::{Result, Session};
use cd_model::*;

/// One DBM method and its DbmMethodAttr flags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DbmMethod {
    pub name: &'static str,
    pub break_down: bool,
    pub explain: bool,
    pub has_pat_num: bool,
    pub one_off: bool,
    pub replication_unsafe: bool,
    pub warning: bool,
}

/// DbmMode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbmMode {
    Check,
    Fix,
    Breakdown,
}

/// The Results text of a check that isn't ported yet.
pub const NOT_BUILT: &str = "This check is not built yet in this program.\r\n";

thread_local! {
    /// The patient a patient-specific run is for (Database Maintenance Pat); 0 for all patients.
    static PAT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// The patient of the current patient-specific run, or 0.
pub(crate) fn pat() -> i64 {
    PAT.with(|p| p.get())
}

/// The query limited to the run's patient (`AND col=pat`), put before a top-level GROUP BY / ORDER BY / HAVING;
/// unchanged when the run is for all patients.
pub(crate) fn pat_sql(sql: &str, col: &str) -> String {
    let p = pat();
    if p <= 0 {
        return sql.to_string();
    }
    let clause = format!(" AND {col}={p} ");
    let up = sql.to_uppercase();
    let b = up.as_bytes();
    let mut depth = 0i32;
    for i in 0..b.len() {
        match b[i] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ if depth == 0 => {
                for kw in ["GROUP BY", "ORDER BY", "HAVING"] {
                    if up[i..].starts_with(kw) && (i == 0 || b[i - 1].is_ascii_whitespace()) {
                        return format!("{}{}{}", &sql[..i], clause.trim_start(), &sql[i..]);
                    }
                }
            }
            _ => {}
        }
    }
    format!("{}{}", sql.trim_end(), clause.trim_end())
}

/// The checks a patient-specific run supports (the rest answer NOT_BUILT there).
pub const PAT_BUILT: &[&str] = &[
    "ClaimDeleteWithNoClaimProcs",
    "ClaimProcDeleteWithInvalidClaimNum",
    "ClaimProcStatusNotMatchClaim",
    "ClaimProcWithInvalidClaimNum",
    "ClaimProcWithInvalidClaimPaymentNum",
    "PaySplitUnearnedAttachedToCompletedProcedures",
    "PaySplitWithInvalidPayNum",
    "ProcedurelogCodeNumInvalid",
    "ProcedurelogFixInvalidToothranges",
    "ToothChartInvalidDrawingSegments",
];

/// Cache.GetAllCachedInvalidTypes: every cached table's signal type, in the enum's order.
const CACHED_TYPES: &[InvalidType] = &[
    InvalidType::ProcCodes,
    InvalidType::Prefs,
    InvalidType::Views,
    InvalidType::AutoCodes,
    InvalidType::Carriers,
    InvalidType::ClearHouses,
    InvalidType::Computers,
    InvalidType::InsCats,
    InvalidType::Employees,
    InvalidType::Defs,
    InvalidType::Email,
    InvalidType::Letters,
    InvalidType::QuickPaste,
    InvalidType::Security,
    InvalidType::Programs,
    InvalidType::ToolButsAndMounts,
    InvalidType::Providers,
    InvalidType::ClaimForms,
    InvalidType::ZipCodes,
    InvalidType::LetterMerge,
    InvalidType::DentalSchools,
    InvalidType::Operatories,
    InvalidType::Sites,
    InvalidType::Pharmacies,
    InvalidType::Sheets,
    InvalidType::RecallTypes,
    InvalidType::FeeScheds,
    InvalidType::DisplayFields,
    InvalidType::PatFields,
    InvalidType::AccountingAutoPays,
    InvalidType::ProcButtons,
    InvalidType::Diseases,
    InvalidType::Languages,
    InvalidType::AutoNotes,
    InvalidType::ElectIDs,
    InvalidType::Employers,
    InvalidType::ProviderIdents,
    InvalidType::InsFilingCodes,
    InvalidType::ReplicationServers,
    InvalidType::Automation,
    InvalidType::TimeCardRules,
    InvalidType::Vaccines,
    InvalidType::HL7Defs,
    InvalidType::DictCustoms,
    InvalidType::Wiki,
    InvalidType::Sops,
    InvalidType::EhrCodes,
    InvalidType::AppointmentTypes,
    InvalidType::Medications,
    InvalidType::ProviderErxs,
    InvalidType::StateAbbrs,
    InvalidType::RequiredFields,
    InvalidType::Ebills,
    InvalidType::UserClinics,
    InvalidType::OrthoChartTabs,
    InvalidType::SigMessages,
    InvalidType::ClinicPrefs,
    InvalidType::SmsBlockPhones,
    InvalidType::ClinicErxs,
    InvalidType::DisplayReports,
    InvalidType::UserQueries,
    InvalidType::SmsPhones,
    InvalidType::Referral,
    InvalidType::ProcMultiVisits,
    InvalidType::ProviderClinicLink,
    InvalidType::PhoneEmpDefaults,
    InvalidType::UserOdPrefs,
    InvalidType::JobTeams,
    InvalidType::LimitedBetaFeature,
    InvalidType::ERoutingDef,
    InvalidType::FlowActionDef,
    InvalidType::FlowDefLink,
    InvalidType::CodeGroups,
    InvalidType::WebChatAiAssistants,
];

/// Whether the method's Check / Fix / Break Down is ported.
pub fn is_built(name: &str) -> bool {
    checks::BUILT.contains(&name) || checks2::BUILT.contains(&name) || checks4::BUILT.contains(&name) || checks5::BUILT.contains(&name) || checks6::BUILT.contains(&name)
}

/// The method by name.
pub fn method(name: &str) -> Option<&'static DbmMethod> {
    list::METHODS.iter().find(|m| m.name == name)
}

/// butExplain_Click's text for a method with an explanation.
pub fn explain_text(name: &str) -> Option<String> {
    let (_, ex, fix, why) = list::EXPLAIN.iter().find(|e| e.0.contains(name))?;
    let mut s = format!("Explanation:\r\n{ex}\r\n\r\nManual Fix:\r\n{fix}");
    if !why.is_empty() {
        s += &format!("\r\n\r\nWhy It Happens:\r\n{why}");
    }
    Some(s)
}

/// The window's three method lists, as FillGrid, FillGridHidden and FillGridOld make them.
#[derive(Clone, Debug, Default)]
pub struct DbmLists {
    pub rows: Vec<DatabaseMaintenance>,
    pub checks: Vec<&'static DbmMethod>,
    pub hidden: Vec<&'static DbmMethod>,
    /// The Old tab's methods (old and not hidden, then old and hidden, sorted by name), each with its hidden flag.
    pub old: Vec<(&'static DbmMethod, bool)>,
}

impl DbmLists {
    /// gridMain: Name 300, Break Down 40, Explain 45, Results.
    pub fn checks_grid(&self, results: &[String]) -> Grid {
        let mut g = Grid::new("", &[("Name", 300.0), ("Break\r\nDown", 40.0), ("Explain", 45.0), ("Results", 300.0)]);
        for (i, m) in self.checks.iter().enumerate() {
            g.add(cells([m.name, x(m.break_down), x(m.explain), results.get(i).map_or("", |s| s.as_str())]));
        }
        g
    }

    /// gridHidden: Name 740, Explain 45.
    pub fn hidden_grid(&self) -> Grid {
        let mut g = Grid::new("", &[("Name", 740.0), ("Explain", 45.0)]);
        for m in &self.hidden {
            g.add(cells([m.name, x(m.explain)]));
        }
        g
    }

    /// gridOld: Name 300, (Hidden 45 when shown), Break Down 40, Explain 45, Results; hidden rows only when shown.
    pub fn old_rows(&self, show_hidden: bool) -> Vec<&'static DbmMethod> {
        self.old.iter().filter(|(_, h)| show_hidden || !h).map(|(m, _)| *m).collect()
    }

    pub fn old_grid(&self, show_hidden: bool, results: &[String]) -> Grid {
        let mut cols = vec![("Name", 300.0)];
        if show_hidden {
            cols.push(("Hidden", 45.0));
        }
        cols.extend([("Break\r\nDown", 40.0), ("Explain", 45.0), ("Results", 300.0)]);
        let mut g = Grid::new("", &cols);
        let mut i = 0;
        for (m, h) in &self.old {
            if !show_hidden && *h {
                continue;
            }
            let mut c = vec![m.name.to_string()];
            if show_hidden {
                c.push(x(*h).into());
            }
            c.extend([x(m.break_down).to_string(), x(m.explain).to_string(), results.get(i).cloned().unwrap_or_default()]);
            g.add(cells(c));
            i += 1;
        }
        g
    }

    pub fn is_hidden(&self, name: &str) -> bool {
        self.rows.iter().any(|r| r.method_name == name && r.is_hidden)
    }
}

fn x(b: bool) -> &'static str {
    if b { "X" } else { "" }
}

/// The Tools tab's rows (name, description) as FillGridTools lists them for this user.
pub fn tools_rows(medical: bool, security_admin: bool, optimize_disabled: bool, repeat_charge_tool: bool) -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("Active TP's", "Creates an active treatment plan for all pats with treatment planned procs.")];
    if !medical {
        v.push(("Appt Procs", "Fixes procs in the Appt module that aren't correctly showing tooth nums."));
    }
    v.push(("Balance Families", "Launches the Family Balancer window for all familes."));
    v.push(("Balance Family", "Launches the Family Balancer window for the family of the currently selected patient."));
    v.push(("Clean Attachments", "Deletes all attachments not linked to an email message."));
    v.push(("Email Attaches", "Moves email attachment files into the correct In or Out folders."));
    v.push(("Email Duplicates", "Deletes all duplicated email messages."));
    if security_admin {
        v.push(("Etrans", "Clear out etrans entries older than a year old."));
    }
    v.push(("InnoDB", "Converts database storage engine to/from InnoDb."));
    v.push(("Ins Pay Fix", "Creates checks for insurance payments that are not attached to a check."));
    if security_admin {
        v.push(("Insurance Plan Type Category Percentage", "Changes all PPO Percentage plans to Category Percentage plans."));
        v.push(("Insurance Plan Type PPO Percentage", "Changes all Category Percentage plans to PPO Percentage plans."));
    }
    if !optimize_disabled {
        v.push(("Optimize", "Back up, optimize, and repair tables."));
    }
    v.push(("Ortho Duplicates", "Removes all duplicate ortho chart entries."));
    v.push(("Patient Missing", "Helps to fix database corruption with loss of patients."));
    v.push(("Pay Plan Payments", "Detaches patient payments attached to insurance payment plans and insurance payments attached to patient payment plans."));
    v.push(("Raw Emails", "Fixes emails which are encoded in the Chart progress notes.  Also clears unused attachments."));
    v.push(("Recalc Estimates", "Recalc estimates that are associated to non active coverage for the patient."));
    v.push(("Redundant Indexes", "Removes redundant/unnecessary indexes from all tables in the database."));
    v.push(("Remove Nulls", "Replace all null strings with empty strings."));
    if repeat_charge_tool {
        v.push(("Repeat Charge", "Update multiple repeat charge amounts."));
    }
    v.push(("Spec Char", "Removes special characters from appt notes and appt proc descriptions."));
    v.push(("Tokens", "Validates tokens on file with the X-Charge server."));
    v.push(("Wiki Search", "Fixes wiki pages that don't show up when their terms are searched for."));
    v
}

impl Session {
    /// GetMethodsForDisplay for the clinic: a medical practice or clinic drops the tooth checks.
    pub fn dbm_methods(&mut self, clinic_num: i64) -> Result<Vec<&'static DbmMethod>> {
        let medical = crate::clinics_reports::is_medical(&mut self.db, clinic_num)?;
        Ok(list::METHODS.iter().filter(|m| !(medical && m.name.to_lowercase().contains("tooth"))).collect())
    }

    /// FormDatabaseMaintenance_Load: the missing databasemaintenance rows added, then the lists filled.
    pub fn dbm_open(&mut self, clinic_num: i64) -> Result<DbmLists> {
        let methods = self.dbm_methods(clinic_num)?;
        let have: Vec<String> = self.db.select::<DatabaseMaintenance>("", ())?.into_iter().map(|r| r.method_name).collect();
        for m in &methods {
            if !have.iter().any(|h| h == m.name) {
                let mut r = DatabaseMaintenance { method_name: m.name.into(), ..Default::default() };
                self.db.insert(&mut r)?;
            }
        }
        self.dbm_lists(&methods)
    }

    /// The lists from the rows (after a hide or unhide too).
    pub fn dbm_lists(&mut self, methods: &[&'static DbmMethod]) -> Result<DbmLists> {
        let rows = self.db.select::<DatabaseMaintenance>("", ())?;
        let pick = |hidden: bool, old: bool| -> Vec<&'static DbmMethod> {
            methods.iter().filter(|m| rows.iter().any(|r| r.method_name == m.name && r.is_hidden == hidden && r.is_old == old)).cloned().collect()
        };
        let checks = pick(false, false);
        let hidden = pick(true, false);
        let mut old: Vec<&'static DbmMethod> = pick(false, true);
        old.extend(pick(true, true));
        old.sort_by(|a, b| culture_cmp(a.name, b.name));
        let old = old.into_iter().map(|m| (m, rows.iter().any(|r| r.method_name == m.name && r.is_hidden))).collect();
        Ok(DbmLists { rows, checks, hidden, old })
    }

    /// UpdateDbmIsHiddenForGrid: each selected method's row hidden or shown.
    pub fn dbm_set_hidden(&mut self, names: &[&str], hidden: bool) -> Result<()> {
        for n in names {
            if let Some(r) = self.db.select::<DatabaseMaintenance>("WHERE MethodName = ?", (n.to_string(),))?.into_iter().next() {
                let mut u = r.clone();
                u.is_hidden = hidden;
                self.db.execute(
                    "UPDATE databasemaintenance SET MethodName=?,IsHidden=?,IsOld=?,DateLastRun=? WHERE DatabaseMaintenanceNum=?",
                    (u.method_name.clone(), u.is_hidden, u.is_old, u.date_last_run.format("%Y-%m-%d %H:%M:%S").to_string(), u.database_maintenance_num),
                )?;
            }
        }
        Ok(())
    }

    /// MiscData.GetDatabaseSize in bytes (for the long CHECK TABLE warning).
    pub fn dbm_database_size(&mut self) -> Result<i64> {
        let r = self.db.rows("SELECT SUM(data_length + index_length) FROM information_schema.TABLES WHERE table_schema = DATABASE()", ())?;
        Ok(r.first().map_or(0, |r| r[0].as_f64() as i64))
    }

    /// Run's warning before CHECK TABLE: the skip notice (OK/Cancel) or, when the estimate is over four minutes, the
    /// Yes/No warning; None when nothing is asked.
    pub fn dbm_run_question(&mut self) -> Result<Option<(bool, String)>> {
        if self.dbm_pref_bool("DatabaseMaintenanceSkipCheckTable")? {
            return Ok(Some((true, "Table checks will not be run because the 'DBM Skip Check Table' preference is enabled.".into())));
        }
        let secs = 0.00000008f64 * self.dbm_database_size()? as f64;
        if secs / 60.0 > 4.0 {
            let t = format!("{:.0} minutes", secs / 60.0);
            return Ok(Some((false, format!("CHECK TABLES will be run first.  This will take an estimated {t} and may limit users from accessing the program while this action runs. Would you like to continue?"))));
        }
        Ok(None)
    }

    fn dbm_pref_bool(&mut self, name: &str) -> Result<bool> {
        Ok(matches!(self.db.pref(name)?.unwrap_or_default().trim(), "1" | "true" | "True"))
    }

    /// DatabaseMaintenances.MySQLTables: (success, log).
    pub fn dbm_tables(&mut self, verbose: bool) -> Result<(bool, String)> {
        if self.dbm_pref_bool("DatabaseMaintenanceSkipCheckTable")? {
            return Ok((true, String::new()));
        }
        self.db.execute("DROP TABLE IF EXISTS `signal`", ())?;
        let tables: Vec<String> = self.db.rows_text("SHOW FULL TABLES WHERE Table_type='BASE TABLE'")?.iter().map(|r| r[0].as_str().to_string()).collect();
        let mut log = String::new();
        let (mut corrupt, mut unvalidated) = (false, false);
        for t in &tables {
            match self.db.rows_text(&format!("CHECK TABLE `{t}`")) {
                Ok(r) => {
                    let status = r.last().map(|row| row[3].as_str().to_string()).unwrap_or_default();
                    if status != "OK" {
                        log += &format!("Corrupt file found for table {t}\r\n");
                        corrupt = true;
                    }
                }
                Err(e) => {
                    log += &format!("Unable to validate table {t}\r\n{e}\r\n");
                    unvalidated = true;
                }
            }
        }
        let mut ok = true;
        if unvalidated {
            ok = false;
            log += "Tables found that could not be validated.\r\nDone.";
        }
        if corrupt {
            ok = false;
            log += "Corrupted database files found, please call support immediately or see manual for more details.\r\nDone.";
        }
        if ok && verbose {
            log += "Tables validated successfully.  No corrupted tables.\r\n";
        }
        Ok((ok, log))
    }

    /// RunMethod: the method in the mode (patient methods for all patients), then for Fix the row's last run date
    /// and, for a one-off method, its move to Old. A check not ported yet answers NOT_BUILT and changes nothing.
    pub fn dbm_run(&mut self, name: &str, verbose: bool, mode: DbmMode) -> Result<String> {
        if !is_built(name) {
            return Ok(NOT_BUILT.into());
        }
        let r = checks::run(self, name, verbose, mode)?;
        if mode == DbmMode::Fix {
            let row = self.db.select::<DatabaseMaintenance>("WHERE MethodName = ?", (name.to_string(),))?.into_iter().next();
            if method(name).is_some_and(|m| m.one_off) && row.is_some_and(|r| !r.is_old) {
                self.db.execute("UPDATE databasemaintenance SET IsOld=1 WHERE MethodName=?", (name.to_string(),))?;
            }
            self.db.execute("UPDATE databasemaintenance SET DateLastRun=NOW() WHERE MethodName=?", (name.to_string(),))?;
        }
        Ok(r)
    }

    /// FormDatabaseMaintenancePat's run of one method for the patient (patient methods only); for Fix the row's
    /// last run date too.
    pub fn dbm_run_pat(&mut self, name: &str, verbose: bool, mode: DbmMode, pat_num: i64) -> Result<String> {
        if !is_built(name) || !PAT_BUILT.contains(&name) {
            return Ok(NOT_BUILT.into());
        }
        PAT.with(|p| p.set(pat_num));
        let r = checks::run(self, name, verbose, mode);
        PAT.with(|p| p.set(0));
        let r = r?;
        if mode == DbmMode::Fix {
            self.db.execute("UPDATE databasemaintenance SET DateLastRun=NOW() WHERE MethodName=?", (name.to_string(),))?;
        }
        Ok(r)
    }

    /// FormDatabaseMaintenancePat_Load: the patient methods (GetMethodsForDisplay with only patient methods), their
    /// missing rows added, and the lists.
    pub fn dbm_pat_open(&mut self, clinic_num: i64) -> Result<DbmLists> {
        let methods: Vec<&'static DbmMethod> = self.dbm_methods(clinic_num)?.into_iter().filter(|m| m.has_pat_num).collect();
        let have: Vec<String> = self.db.select::<DatabaseMaintenance>("", ())?.into_iter().map(|r| r.method_name).collect();
        for m in &methods {
            if !have.iter().any(|h| h == m.name) {
                let mut r = DatabaseMaintenance { method_name: m.name.into(), ..Default::default() };
                self.db.insert(&mut r)?;
            }
        }
        self.dbm_lists(&methods)
    }

    /// FormDatabaseMaintenancePat's SaveLogToFile.
    pub fn dbm_pat_save_log(&mut self, text: &str) -> Result<()> {
        self.dbm_save_log_titled("Database Maintenance for Patient - Results: \r\n", text)
    }

    /// FormDatabaseMaintenance_FormClosing after a Fix: a refresh signal for every cached table (DataValid.SetInvalid).
    pub fn dbm_close_signals(&mut self) -> Result<()> {
        for t in CACHED_TYPES {
            let mut sig = Signalod { i_type: *t, ..Default::default() };
            if *t == InvalidType::UserOdPrefs {
                sig.f_key = self.user.user_num;
                sig.f_key_type = "UserOd".into();
            } else {
                sig.f_key_type = "Undefined".into();
            }
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// SaveLogToFile: the run's log appended to today's file in the A to Z DBMLogs folder (only for A to Z storage).
    pub fn dbm_save_log(&mut self, text: &str) -> Result<()> {
        self.dbm_save_log_titled("Database Maintenance - Results: \r\n", text)
    }

    fn dbm_save_log_titled(&mut self, title: &str, text: &str) -> Result<()> {
        let Storage::LocalAtoZ(Some(path)) = self.image_storage()? else { return Ok(()) };
        let text = format!("{title}{text}");
        let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "~INVALID~".into());
        let now = chrono::Local::now().naive_local();
        let mut s = format!("{} - Computer Name: {host}{}\r\n", now.format("%-m/%-d/%Y %-I:%M:%S %p"), "-".repeat(45));
        s += &format!("{}\r\nDone\r\n", text.trim());
        let dir = std::path::Path::new(&path).join("DBMLogs");
        let _ = std::fs::create_dir_all(&dir);
        use chrono::Datelike;
        let file = dir.join(format!("{}_{}_{}.txt", now.month(), now.day(), now.year()));
        use std::io::Write;
        match std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            Ok(mut f) => {
                let _ = f.write_all(s.as_bytes());
                Ok(())
            }
            Err(_) => crate::fail("Log not saved to DBM Logs folder because user does not have permission to access that file."),
        }
    }
}

/// String.CompareTo (culture) for the method names: letters compared ignoring case first.
fn culture_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}
