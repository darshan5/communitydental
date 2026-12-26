//! Manage > Billing: the billing options (FormBillingOptions: the filters, defaults, dunning messages, Create List
//! with 24.3's aging run, aging list and statements), the billing list (FormBilling: unsent or sent statements, the
//! unsent ones deleted on close when asked) and the statement window (FormStatementOptions: one statement or several).
use crate::account::f2;
use crate::format::{name_lf, parse_date_time, parse_short_date, short_date_raw};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::HashMap;

/// The options window's boxes.
#[derive(Clone, Debug)]
pub struct BillingOptions {
    pub last_statement: String,
    pub include_changed: bool,
    /// Billing types chosen (empty: all).
    pub bill_types: Vec<i64>,
    /// 0 None, 1 (all), or filing code numbers.
    pub filing_codes: FilingChoice,
    /// 0 any balance, 1 over 30, 2 over 60, 3 over 90.
    pub age: usize,
    pub bad_address: bool,
    pub exclude_inactive: bool,
    pub show_negative: bool,
    pub exclude_ins_pending: bool,
    pub days_ins_pending: String,
    pub exclude_if_procs: bool,
    pub exclude_less_than: String,
    pub ignore_in_person: bool,
    pub show_since_zero: bool,
    pub date_start: String,
    pub date_end: String,
    pub intermingled: bool,
    pub single_patient: bool,
    pub super_fam: bool,
    pub note: String,
    /// The clinic picker's choice (ListClinicNumsSelected: every listed clinic when All is picked; empty with
    /// clinics off) and whether All is picked.
    pub clinics: Vec<i64>,
    pub all_clinics: bool,
    /// "Use clinic default filters" (several clinics picked).
    pub use_clinic_defaults: bool,
    /// The results message built up over Create List runs for several clinics (_popUpMessage, kept for the window).
    pub popup: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FilingChoice {
    None,
    All,
    Some(Vec<i64>),
}

/// What the options window shows besides the boxes.
#[derive(Clone, Debug, Default)]
pub struct BillingLists {
    pub bill_types: Vec<Def>,
    pub filing_codes: Vec<(i64, String)>,
    pub dunnings: Vec<Dunning>,
    pub dunning_rows: Vec<Vec<String>>,
    pub show_super_fam: bool,
    /// The clinic picker (All -2, Unassigned 0, the user's clinics); empty with clinics off.
    pub clinic_choices: Vec<(i64, String)>,
}

/// What Manage > Billing opens: the billing list for these clinics (empty: all), or the options window.
#[derive(Clone, Debug, PartialEq)]
pub enum BillingStart {
    List(Vec<i64>),
    Options,
}

/// What Create List made: how many statements, and (several clinics) the results message to show.
#[derive(Clone, Debug, PartialEq)]
pub struct BillingCreated {
    pub count: usize,
    pub message: Option<String>,
}

/// A guarantor (or patient) the list found (PatAging).
/// What butEdit_Click opens.
#[derive(Clone, Debug)]
pub enum BillingEditPick {
    /// One statement selected: the one-statement window.
    One(Statement),
    /// One left after Limited (Custom) statements were skipped (the warning shown first).
    OneAfter(Statement, Option<String>),
    /// Several: the list window, with a warning to show first.
    Many(Vec<i64>, Option<String>),
}

#[derive(Clone, Debug, Default)]
struct PatAging {
    pat_num: i64,
    clinic_num: i64,
    billing_type: i64,
    bal_total: f64,
    ins_est: f64,
    super_family: i64,
    has_super_billing: bool,
}

#[derive(Clone, Debug, Default)]
struct AgingInfo {
    /// PatAgingData.ClinicNum: the clinic of the row that first added this guarantor (or patient).
    clinic_num: i64,
    date_bal_began: Option<NaiveDate>,
    date_bal_zero: Option<NaiveDate>,
    max_proc: Option<NaiveDate>,
    max_claim: Option<NaiveDate>,
    max_ppc: Option<NaiveDate>,
    max_ppc_entry: Option<NaiveDate>,
    has_unsent_procs: bool,
    has_pending_ins: bool,
}

/// A row of the billing list.
#[derive(Clone, Debug)]
pub struct BillRow {
    pub statement_num: i64,
    pub pat_num: i64,
    pub is_sent: bool,
    pub cells: Vec<String>,
}

/// The statement window: one statement, or several edited together (a box left at "?" or undecided keeps each one's).
#[derive(Clone, Debug)]
pub struct StatementEdit {
    pub statements: Vec<Statement>,
    pub was_sent: bool,
    pub date: String,
    /// None: the statements differ.
    pub is_sent: Option<bool>,
    pub mode: Option<StatementMode>,
    pub hide_payment: Option<bool>,
    pub single_patient: Option<bool>,
    pub intermingled: Option<bool>,
    pub is_receipt: Option<bool>,
    pub date_start: String,
    pub date_end: String,
    pub note: String,
    pub note_bold: String,
    pub show_since_zero: bool,
    pub from_billing: bool,
}

const MODES: [StatementMode; 5] = [StatementMode::Mail, StatementMode::InPerson, StatementMode::Email, StatementMode::Electronic, StatementMode::API];

pub fn mode_name(m: StatementMode) -> &'static str {
    match m.0 {
        0 => "Mail",
        1 => "InPerson",
        2 => "Email",
        3 => "Electronic",
        _ => "API",
    }
}

pub fn modes() -> &'static [StatementMode] {
    &MODES
}

fn d(x: NaiveDate) -> String {
    x.format("'%Y-%m-%d'").to_string()
}

fn min_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(1, 1, 1).unwrap()
}

/// A date column (or a date the query turned into text); none for 0001-01-01.
fn dv(v: &cd_model::table::Val) -> Option<NaiveDate> {
    let x = v.as_date();
    let x = if x > min_date() { x } else { NaiveDate::parse_from_str(v.as_str().get(..10).unwrap_or(""), "%Y-%m-%d").unwrap_or_else(|_| min_date()) };
    (x > min_date()).then_some(x)
}

fn valid_double(s: &str) -> bool {
    s.trim().is_empty() || s.trim().parse::<f64>().is_ok()
}

fn valid_date(s: &str) -> bool {
    s.trim().is_empty() || parse_short_date(s).is_some()
}

impl Session {
    fn pref_bool(&mut self, p: &str) -> Result<bool> {
        Ok(self.db.pref(p)?.as_deref() == Some("1"))
    }

    fn pref_str(&mut self, p: &str) -> Result<String> {
        Ok(self.db.pref(p)?.unwrap_or_default())
    }

    fn billing_checks(&mut self) -> Result<()> {
        Ok(())
    }

    /// The filter boxes from a set of saved values (the preferences, or one clinic's saved filters): SetFiltersForClinicNums.
    fn billing_apply_filters(&mut self, o: &mut BillingOptions, lists: &BillingLists, clinic: Option<i64>, note_excluded: bool) -> Result<()> {
        let mut vals: HashMap<&'static str, String> = HashMap::new();
        let map = match clinic {
            Some(_) => Some(crate::clinics_billing::billing_clinic_prefs(&mut self.db)?.1),
            None => None,
        };
        for n in crate::clinics_billing::billing_pref_names() {
            let v = match (&map, clinic) {
                (Some(m), Some(c)) => crate::clinics_billing::clinic_value(m, c, n).unwrap_or_default(),
                _ => self.pref_str(n)?,
            };
            vals.insert(n, v);
        }
        let b = |n: &str| matches!(vals[n].trim(), "1" | "true" | "True");
        o.include_changed = b("BillingIncludeChanged");
        o.bill_types = vals["BillingSelectBillingTypes"]
            .split(',')
            .filter(|x| !x.is_empty())
            .filter_map(|x| x.trim().parse::<i64>().ok())
            .filter(|n| lists.bill_types.iter().any(|d| d.def_num == *n))
            .collect();
        let codes: Vec<&str> = vals["BillingSelectInsFilingCodes"].split(',').filter(|x| !x.is_empty()).collect();
        o.filing_codes = if codes.is_empty() {
            FilingChoice::None
        } else if codes.contains(&"-1") {
            FilingChoice::All
        } else {
            FilingChoice::Some(codes.iter().filter_map(|x| x.parse().ok()).filter(|n| lists.filing_codes.iter().any(|c| c.0 == *n)).collect())
        };
        o.age = match vals["BillingAgeOfAccount"].as_str() {
            "30" => 1,
            "60" => 2,
            "90" => 3,
            _ => 0,
        };
        o.bad_address = b("BillingExcludeBadAddresses");
        o.exclude_inactive = b("BillingExcludeInactive");
        o.show_negative = !b("BillingExcludeNegative");
        o.exclude_ins_pending = b("BillingExcludeInsPending");
        o.exclude_if_procs = b("BillingExcludeIfUnsentProcs");
        o.exclude_less_than = vals["BillingExcludeLessThan"].clone();
        o.ignore_in_person = b("BillingIgnoreInPerson");
        o.show_since_zero = b("BillingShowTransSinceBalZero");
        if !note_excluded {
            o.note = vals["BillingDefaultsNote"].clone();
        }
        o.days_ins_pending = if o.exclude_ins_pending { vals["BillingDaysExcludeInsPending"].trim().parse::<i32>().unwrap_or(0).to_string() } else { "0".into() };
        Ok(())
    }

    /// SetFiltersForClinicNums: the dunning messages for the clinics picked in the picker, then one clinic's saved filters when
    /// exactly one clinic (not Unassigned) is picked and it has saved them, else the preferences.
    fn billing_filters_for_clinics(&mut self, o: &mut BillingOptions, lists: &mut BillingLists, clinics: &[i64], note_excluded: bool) -> Result<()> {
        // FillDunning reads the clinic picker, whatever clinics the filters are for.
        let dun_clinics: Option<Vec<i64>> = if o.all_clinics || o.clinics.is_empty() { None } else { Some(o.clinics.clone()) };
        self.billing_fill_dunning(lists, dun_clinics.as_deref())?;
        let saved = crate::clinics_billing::billing_clinic_prefs(&mut self.db)?.1;
        let one = if clinics.len() == 1 && clinics[0] != -1 && clinics[0] != 0 && saved.contains_key(&clinics[0]) { Some(clinics[0]) } else { None };
        self.billing_apply_filters(o, lists, one, note_excluded)
    }

    /// The clinic picker changed (ComboClinic_SelectionChangeCommitted / SetClinicFilters). `chosen` are the clinics
    /// picked; with `all`, every clinic listed.
    pub fn billing_clinics_set(&mut self, o: &mut BillingOptions, lists: &mut BillingLists, chosen: &[i64], all: bool) -> Result<()> {
        o.all_clinics = all;
        o.clinics = if all { lists.clinic_choices.iter().map(|c| c.0).filter(|c| *c != crate::clinics_setup::ALL).collect() } else { chosen.to_vec() };
        let clinics = o.clinics.clone();
        self.billing_filters_for_clinics(o, lists, &clinics, false)
    }

    /// The General Message box shows unless clinic defaults are used for several clinics (UpdateGenMsgUI).
    pub fn billing_note_visible(o: &BillingOptions) -> bool {
        !(o.use_clinic_defaults && o.clinics.len() > 1)
    }

    /// FillDunning: Dunnings.Refresh for the clinics picked (all of them for All or with clinics off).
    fn billing_fill_dunning(&mut self, lists: &mut BillingLists, clinics: Option<&[i64]>) -> Result<()> {
        let (d, rows) = self.billing_dunnings(clinics)?;
        lists.dunnings = d;
        lists.dunning_rows = rows;
        Ok(())
    }

    /// Setup Dunning Messages closed: FillDunning for the clinics picked.
    pub fn billing_refill_dunning(&mut self, o: &BillingOptions, lists: &mut BillingLists) -> Result<()> {
        let dun_clinics: Option<Vec<i64>> = if o.all_clinics || o.clinics.is_empty() { None } else { Some(o.clinics.clone()) };
        self.billing_fill_dunning(lists, dun_clinics.as_deref())
    }

    /// Billing Defaults closed with OK: SetDefaults.
    pub fn billing_set_defaults(&mut self, o: &mut BillingOptions) -> Result<()> {
        let today = self.today();
        o.date_start = short_date_raw(today - Duration::days(self.pref_str("BillingDefaultsLastDays")?.trim().parse::<i64>().unwrap_or(0)));
        o.date_end = short_date_raw(today);
        o.intermingled = self.pref_bool("BillingDefaultsIntermingle")?;
        o.single_patient = self.pref_bool("BillingDefaultsSinglePatient")?;
        o.show_since_zero = self.pref_bool("BillingShowTransSinceBalZero")?;
        o.note = self.pref_str("BillingDefaultsNote")?;
        Ok(())
    }

    /// FormBillingOptions_Load: the lists, the saved filters (SetFiltersForClinicNums), then SetDefaults.
    pub fn billing_options_open(&mut self) -> Result<(BillingOptions, BillingLists)> {
        self.billing_checks()?;
        let today = self.today();
        let mut lists = self.billing_lists()?;
        let mut o = BillingOptions {
            last_statement: short_date_raw(crate::pay_plans::add_months_pub(today, -1)),
            include_changed: false,
            bill_types: vec![],
            filing_codes: FilingChoice::None,
            age: 0,
            bad_address: false,
            exclude_inactive: false,
            show_negative: true,
            exclude_ins_pending: false,
            days_ins_pending: "0".into(),
            exclude_if_procs: false,
            exclude_less_than: String::new(),
            ignore_in_person: false,
            show_since_zero: false,
            date_start: String::new(),
            date_end: String::new(),
            intermingled: false,
            single_patient: false,
            super_fam: false,
            note: String::new(),
            clinics: vec![],
            all_clinics: false,
            use_clinic_defaults: false,
            popup: String::new(),
        };
        if crate::clinics::enabled(&mut self.db)? {
            let user = self.user.clone();
            let (choices, sel) = crate::clinics_setup::picker(&mut self.db, &user, true, true, "Unassigned")?;
            lists.clinic_choices = choices;
            // An Unassigned start becomes All (FormBillingOptions_Load).
            if sel == 0 || sel == crate::clinics_setup::ALL {
                o.all_clinics = true;
                o.clinics = lists.clinic_choices.iter().map(|c| c.0).filter(|c| *c != crate::clinics_setup::ALL).collect();
            } else if sel > 0 {
                o.clinics = vec![sel];
            }
        }
        let clinics = o.clinics.clone();
        self.billing_filters_for_clinics(&mut o, &mut lists, &clinics, false)?;
        // SetDefaults.
        o.date_start = short_date_raw(today - Duration::days(self.pref_str("BillingDefaultsLastDays")?.trim().parse::<i64>().unwrap_or(0)));
        o.date_end = short_date_raw(today);
        o.intermingled = self.pref_bool("BillingDefaultsIntermingle")?;
        o.single_patient = self.pref_bool("BillingDefaultsSinglePatient")?;
        o.show_since_zero = self.pref_bool("BillingShowTransSinceBalZero")?;
        o.note = self.pref_str("BillingDefaultsNote")?;
        Ok((o, lists))
    }

    fn billing_lists(&mut self) -> Result<BillingLists> {
        let bill_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?;
        let filing_codes = self.db.rows("SELECT InsFilingCodeNum,Descript FROM insfilingcode ORDER BY ItemOrder", ())?.iter().map(|r| (r[0].as_i64(), r[1].as_str())).collect();
        let (dunnings, dunning_rows) = self.billing_dunnings(None)?;
        Ok(BillingLists { bill_types, filing_codes, dunnings, dunning_rows, show_super_fam: self.pref_bool("ShowFeatureSuperfamilies")?, clinic_choices: vec![] })
    }

    /// Dunnings.Refresh (for the clinics given, else all) in its order, with the grid rows.
    fn billing_dunnings(&mut self, clinics: Option<&[i64]>) -> Result<(Vec<Dunning>, Vec<Vec<String>>)> {
        let mut dunnings = match clinics {
            Some(c) if !c.is_empty() => self.db.select::<Dunning>(&format!("WHERE ClinicNum IN ({})", c.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")), ())?,
            _ => self.db.select::<Dunning>("", ())?,
        };
        dunnings.sort_by(|a, b| {
            a.clinic_num
                .cmp(&b.clinic_num)
                .then(a.billing_type.cmp(&b.billing_type))
                .then((a.age_account as i32 - a.days_in_advance).cmp(&(b.age_account as i32 - b.days_in_advance)))
                .then(a.ins_is_pending.0.cmp(&b.ins_is_pending.0))
                .then(a.dunning_num.cmp(&b.dunning_num))
        });
        let all_types = self.db.select::<Def>("WHERE Category = ?", (DefCat::BillingTypes.0,))?;
        let dunning_rows = dunnings
            .iter()
            .map(|x| {
                vec![
                    if x.billing_type == 0 { "all".into() } else { all_types.iter().find(|d| d.def_num == x.billing_type).map_or(String::new(), |d| d.item_name.clone()) },
                    if x.age_account == 0 { "any".into() } else { format!("Over {}", x.age_account) },
                    match x.ins_is_pending.0 {
                        1 => "Y".into(),
                        2 => "N".into(),
                        _ => "any".into(),
                    },
                    x.dun_message.clone(),
                    x.message_bold.clone(),
                    if !x.email_body.is_empty() || !x.email_subject.is_empty() { "X".into() } else { String::new() },
                ]
            })
            .collect();
        Ok((dunnings, dunning_rows))
    }

    fn set_pref(&mut self, name: &str, value: &str) -> Result<()> {
        self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value.to_string(), name.to_string()))?;
        Ok(())
    }

    /// Save As Default: the filters become the office's defaults, or with one clinic picked, that clinic's.
    pub fn billing_save_defaults(&mut self, o: &BillingOptions) -> Result<()> {
        if !valid_double(&o.exclude_less_than) || !valid_date(&o.last_statement) {
            return fail("Please fix data entry errors first.");
        }
        let b = |x: bool| if x { "1" } else { "0" };
        let types = o.bill_types.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let codes = match &o.filing_codes {
            FilingChoice::None => String::new(),
            FilingChoice::All => "-1".into(),
            FilingChoice::Some(v) => v.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","),
        };
        let age = if (1..=3).contains(&o.age) { (30 * o.age).to_string() } else { String::new() };
        let days = o.days_ins_pending.trim().parse::<i32>().unwrap_or(0).to_string();
        let mut pairs: Vec<(&str, String)> = vec![];
        for (n, v) in [
            ("BillingIncludeChanged", b(o.include_changed).to_string()),
            ("BillingSelectBillingTypes", types),
            ("BillingAgeOfAccount", age),
            ("BillingDaysExcludeInsPending", days),
            ("BillingExcludeBadAddresses", b(o.bad_address).into()),
            ("BillingExcludeInactive", b(o.exclude_inactive).into()),
            ("BillingExcludeNegative", b(!o.show_negative).into()),
            ("BillingExcludeInsPending", b(o.exclude_ins_pending).into()),
            ("BillingExcludeIfUnsentProcs", b(o.exclude_if_procs).into()),
            ("BillingExcludeLessThan", o.exclude_less_than.clone()),
            ("BillingIgnoreInPerson", b(o.ignore_in_person).into()),
            ("BillingDefaultsNote", o.note.clone()),
            ("BillingSelectInsFilingCodes", codes.clone()),
        ] {
            pairs.push((n, v));
        }
        // Clinics off (none picked), several picked or Unassigned: the office's preferences.
        if o.clinics.len() != 1 || o.clinics.contains(&0) {
            for (n, v) in &pairs {
                self.set_pref(n, v)?;
            }
            return Ok(());
        }
        // One clinic: its saved filters, then ClinicPrefs.Sync over every clinic's (missing ones filled in).
        let clinic = o.clinics[0];
        let (old, mut new) = crate::clinics_billing::billing_clinic_prefs(&mut self.db)?;
        let since = b(o.show_since_zero).to_string();
        let order: [(&str, String); 14] = [
            ("BillingIncludeChanged", b(o.include_changed).into()),
            ("BillingSelectBillingTypes", pairs[1].1.clone()),
            ("BillingAgeOfAccount", pairs[2].1.clone()),
            ("BillingExcludeBadAddresses", b(o.bad_address).into()),
            ("BillingExcludeInactive", b(o.exclude_inactive).into()),
            ("BillingExcludeNegative", b(!o.show_negative).into()),
            ("BillingExcludeInsPending", b(o.exclude_ins_pending).into()),
            ("BillingDaysExcludeInsPending", pairs[3].1.clone()),
            ("BillingExcludeIfUnsentProcs", b(o.exclude_if_procs).into()),
            ("BillingExcludeLessThan", o.exclude_less_than.clone()),
            ("BillingIgnoreInPerson", b(o.ignore_in_person).into()),
            ("BillingShowTransSinceBalZero", since),
            ("BillingDefaultsNote", o.note.clone()),
            ("BillingSelectInsFilingCodes", codes),
        ];
        match new.get_mut(&clinic) {
            Some(list) => {
                for (n, v) in &order {
                    if let Some(p) = list.iter_mut().find(|p| p.pref_name == *n) {
                        p.value_string = v.clone();
                    }
                }
            }
            None => {
                new.insert(clinic, order.iter().map(|(n, v)| ClinicPref { clinic_pref_num: 0, clinic_num: clinic, pref_name: n.to_string(), value_string: v.clone() }).collect());
            }
        }
        let all_new: Vec<ClinicPref> = new.into_values().flatten().collect();
        let all_old: Vec<ClinicPref> = old.into_values().flatten().collect();
        if crate::clinics_billing::sync_clinic_prefs(&mut self.db, &all_new, &all_old)? {
            let mut sig = Signalod { i_type: InvalidType::ClinicPrefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// BillingL.RunAgingEnterprise: aging for every family once a day, with the lock preference and the entries.
    pub(crate) fn run_aging_enterprise(&mut self, source: &str) -> Result<()> {
        let now = self.db.now()?;
        let today = now.date();
        if parse_short_date(&self.pref_str("DateLastAging")?).or_else(|| crate::format::parse_db_date(&self.pref_str("DateLastAging").unwrap_or_default())) == Some(today) {
            return Ok(());
        }
        let begin = self.pref_str("AgingBeginDateTime")?;
        if let Some(b) = crate::format::parse_date_time(&begin).or_else(|| chrono::NaiveDateTime::parse_from_str(&begin, "%Y-%m-%d %H:%M:%S").ok()) {
            if b.date().year() > 1 && now < b + Duration::hours(24) {
                return fail(format!(
                    "In order to print or send statments, aging must be re-calculated, but you cannot run aging until it has finished the current calculations which began on {}.\r\nIf you believe the current aging process has finished, a user with SecurityAdmin permission can manually clear the date and time by going to Setup | Preferences | Account - General and pressing the 'Clear' button.",
                    crate::format::date_time(b)
                ));
            }
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::AgingRan, 0, &format!("Starting Aging - {source}"), 0)?;
        self.set_pref("AgingBeginDateTime", &now.format("%Y-%m-%d %H:%M:%S").to_string())?;
        self.prefs_signal()?;
        let r = self.compute_aging_all(today);
        self.set_pref("AgingBeginDateTime", "")?;
        if r.is_ok() {
            self.set_pref("DateLastAging", &today.format("%Y-%m-%d").to_string())?;
            security_log::write(&mut self.db, &user, EnumPermType::AgingRan, 0, &format!("Aging complete - {source}"), 0)?;
        }
        self.prefs_signal()?;
        r
    }

    fn prefs_signal(&mut self) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Ledgers.ComputeAging(0, today): every family's aging through the famaging table.
    pub(crate) fn compute_aging_all(&mut self, as_of: NaiveDate) -> Result<()> {
        let sql = self.aging_query_all(as_of)?;
        let rows = self.db.rows(&sql, ())?;
        self.db.execute("TRUNCATE TABLE famaging", ())?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::FamAgingTruncate, 0, "Family aging table truncated", 0)?;
        // FamAgings.InsertMany: the guarantor's number kept, doubles written as 24.3 writes them.
        let v = |x: f64| format!("{}", cd_db::dotnet_round(x, 2));
        for chunk in rows.chunks(2000) {
            let vals: Vec<String> = chunk.iter().map(|r| format!("({},{},{},{},{},{},{},{})", r[0].as_i64(), v(r[4].as_f64()), v(r[3].as_f64()), v(r[2].as_f64()), v(r[1].as_f64()), v(r[6].as_f64()), v(r[5].as_f64()), v(r[7].as_f64()))).collect();
            self.db.execute(&format!("INSERT INTO famaging (PatNum,Bal_0_30,Bal_31_60,Bal_61_90,BalOver90,InsEst,BalTotal,PayPlanDue) VALUES {}", vals.join(",")), ())?;
        }
        self.db.execute(
            "UPDATE patient p LEFT JOIN famaging f ON p.PatNum=f.PatNum SET p.BalOver90 = COALESCE(f.BalOver90,0),p.Bal_61_90 = COALESCE(f.Bal_61_90,0),\
             p.Bal_31_60 = COALESCE(f.Bal_31_60,0),p.Bal_0_30 = COALESCE(f.Bal_0_30,0),p.BalTotal = COALESCE(f.BalTotal,0),p.InsEst = COALESCE(f.InsEst,0),p.PayPlanDue = COALESCE(f.PayPlanDue,0)",
            (),
        )?;
        self.db.execute("TRUNCATE TABLE famaging", ())?;
        Ok(())
    }

    /// AgingData.GetAgingData: what the filters and the dunning messages need per guarantor (or patient), for the
    /// clinics given (all when empty).
    fn aging_data(&mut self, o: &BillingOptions, clinics: &[i64]) -> Result<HashMap<i64, AgingInfo>> {
        let mut m: HashMap<i64, AgingInfo> = HashMap::new();
        let gp = if o.single_patient { "patient" } else { "guar" };
        let days = o.days_ins_pending.trim().parse::<i64>().unwrap_or(0);
        let cl = if clinics.is_empty() { String::new() } else { format!("AND {gp}.ClinicNum IN ({}) ", clinics.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")) };
        fn ent(m: &mut HashMap<i64, AgingInfo>, pat: i64, clinic: i64) -> &mut AgingInfo {
            m.entry(pat).or_insert_with(|| AgingInfo { clinic_num: clinic, ..Default::default() })
        }
        if o.include_changed || o.exclude_if_procs {
            let mut c = format!("SELECT {gp}.PatNum,{gp}.ClinicNum,MAX(procedurelog.ProcDate) MaxProcDate");
            if o.exclude_if_procs {
                c += ",MAX(CASE WHEN insplan.IsMedical=1 THEN 0 ELSE COALESCE(claimproc.ProcNum,0) END)>0 HasUnsentProcs";
            }
            c += " FROM patient INNER JOIN patient guar ON guar.PatNum=patient.Guarantor INNER JOIN procedurelog ON procedurelog.PatNum = patient.PatNum ";
            if o.exclude_if_procs {
                c += "LEFT JOIN claimproc ON claimproc.ProcNum = procedurelog.ProcNum AND claimproc.NoBillIns=0 AND claimproc.Status = 6 AND procedurelog.ProcDate > CURDATE()-INTERVAL 6 MONTH LEFT JOIN insplan ON insplan.PlanNum=claimproc.PlanNum ";
            }
            c += &format!("WHERE procedurelog.ProcFee > 0 AND procedurelog.ProcStatus = 2 {cl}GROUP BY {gp}.PatNum ORDER BY NULL");
            for r in self.db.rows(&c, ())? {
                let e = ent(&mut m, r[0].as_i64(), r[1].as_i64());
                if o.include_changed {
                    e.max_proc = dv(&r[2]);
                }
                if o.exclude_if_procs {
                    e.has_unsent_procs = r[3].as_i64() != 0;
                }
            }
        }
        if o.include_changed {
            for r in self.db.rows(
                &format!("SELECT {gp}.PatNum,{gp}.ClinicNum,MAX(claimproc.DateCP) FROM claimproc INNER JOIN patient ON patient.PatNum = claimproc.PatNum INNER JOIN patient guar ON guar.PatNum=patient.Guarantor WHERE claimproc.InsPayAmt > 0 {cl}GROUP BY {gp}.PatNum"),
                (),
            )? {
                ent(&mut m, r[0].as_i64(), r[1].as_i64()).max_claim = dv(&r[2]);
            }
            let adv = self.pref_str("PayPlansBillInAdvanceDays")?.trim().parse::<f64>().unwrap_or(0.0) as i64;
            let until = self.today() + Duration::days(adv);
            for r in self.db.rows(
                &format!(
                    "SELECT {gp}.PatNum,{gp}.ClinicNum,MAX(payplancharge.ChargeDate),MAX(payplancharge.SecDateTEntry) FROM payplancharge INNER JOIN patient ON patient.PatNum = payplancharge.PatNum \
                     INNER JOIN patient guar ON guar.PatNum=patient.Guarantor INNER JOIN payplan ON payplan.PayPlanNum = payplancharge.PayPlanNum AND payplan.PlanNum = 0 \
                     WHERE payplancharge.Principal + payplancharge.Interest>0 AND payplancharge.ChargeType = 0 AND payplancharge.ChargeDate <= {} {cl}GROUP BY {gp}.PatNum",
                    d(until)
                ),
                (),
            )? {
                let e = ent(&mut m, r[0].as_i64(), r[1].as_i64());
                e.max_ppc = dv(&r[2]);
                e.max_ppc_entry = dv(&r[3]);
            }
        }
        if o.exclude_ins_pending {
            let sent = if days > 0 { format!("AND claim.DateSent>CURDATE() - INTERVAL {days} DAY") } else { String::new() };
            for r in self.db.rows(
                &format!(
                    "SELECT {gp}.PatNum,{gp}.ClinicNum FROM claim INNER JOIN patient ON patient.PatNum=claim.PatNum INNER JOIN patient guar ON guar.PatNum=patient.Guarantor \
                     WHERE claim.ClaimStatus IN ('U','H','W','S','I') AND claim.ClaimType IN ('P','S','Other') {cl}{sent} GROUP BY {gp}.PatNum"
                ),
                (),
            )? {
                ent(&mut m, r[0].as_i64(), r[1].as_i64()).has_pending_ins = true;
            }
        }
        for (pat, clinic, began, zero) in self.date_balance_began_clinics(None, clinics)? {
            let e = ent(&mut m, pat, clinic);
            e.date_bal_began = began;
            e.date_bal_zero = zero;
        }
        Ok(m)
    }

    /// Ledgers.GetDateBalanceBegan (not super bills, no clinics): for each guarantor with a balance (or the ones given),
    /// the first date of the current balance and the first date after it was last zero.
    pub(crate) fn date_balance_began(&mut self, guarantors: Option<Vec<i64>>) -> Result<Vec<(i64, Option<NaiveDate>, Option<NaiveDate>)>> {
        Ok(self.date_balance_began_clinics(guarantors, &[])?.into_iter().map(|(g, _, a, b)| (g, a, b)).collect())
    }

    /// As date_balance_began, for the guarantors of the clinics given (all when empty), with each guarantor's clinic.
    fn date_balance_began_clinics(&mut self, guarantors: Option<Vec<i64>>, clinics: &[i64]) -> Result<Vec<(i64, i64, Option<NaiveDate>, Option<NaiveDate>)>> {
        let in_clinics = clinics.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let (guars, pat_str) = match guarantors {
            None => (
                self.db
                    .rows(
                        &format!(
                            "SELECT PatNum FROM patient WHERE (Bal_0_30 + Bal_31_60 + Bal_61_90 + BalOver90 - InsEst > '0.005' {}AND PatNum=Guarantor) ORDER BY LName,FName",
                            if clinics.is_empty() { String::new() } else { format!("AND ClinicNum IN ({in_clinics}) ") }
                        ),
                        (),
                    )?
                    .iter()
                    .map(|r| r[0].as_i64())
                    .collect::<Vec<_>>(),
                String::new(),
            ),
            Some(g) => {
                if g.is_empty() {
                    return Ok(vec![]);
                }
                let list = g.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
                let pats: Vec<String> = self.db.rows(&format!("SELECT PatNum FROM patient WHERE Guarantor IN ({list})"), ())?.iter().map(|r| r[0].as_i64().to_string()).collect();
                if pats.is_empty() {
                    return Ok(vec![]);
                }
                (g, pats.join(","))
            }
        };
        let today = self.today();
        let trans = self.trans_query_for(today, &pat_str)?;
        let rows = self.db.rows(
            &format!(
                "SELECT patient.Guarantor PatNum,RawPatTrans.TranDate,SUM(CASE WHEN RawPatTrans.TranAmount>0 THEN RawPatTrans.TranAmount ELSE 0 END) AS ChargeForDate,\
                 SUM(CASE WHEN RawPatTrans.TranAmount<0 THEN RawPatTrans.TranAmount ELSE 0 END) AS PayForDate FROM ({trans}) RawPatTrans \
                 INNER JOIN patient ON patient.PatNum=RawPatTrans.PatNum {}GROUP BY patient.Guarantor,RawPatTrans.TranDate ORDER BY patient.Guarantor,RawPatTrans.TranDate",
                if clinics.is_empty() { String::new() } else { format!("INNER JOIN patient guar ON patient.Guarantor=guar.PatNum AND guar.ClinicNum IN ({in_clinics}) ") }
            ),
            (),
        )?;
        let guar_clinic: HashMap<i64, i64> = if guars.is_empty() {
            HashMap::new()
        } else {
            self.db
                .rows(&format!("SELECT PatNum,ClinicNum FROM patient WHERE PatNum IN ({})", guars.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")), ())?
                .iter()
                .map(|r| (r[0].as_i64(), r[1].as_i64()))
                .collect()
        };
        let mut credits: HashMap<i64, f64> = HashMap::new();
        for r in &rows {
            *credits.entry(r[0].as_i64()).or_default() += r[3].as_f64();
        }
        // Per guarantor: (date, balance against all credits, running balance).
        let mut bals: HashMap<i64, Vec<(NaiveDate, f64, f64)>> = HashMap::new();
        let (mut charges, mut pays, mut cur) = (0.0, 0.0, -1i64);
        for r in &rows {
            let g = r[0].as_i64();
            if g != cur {
                cur = g;
                charges = 0.0;
                pays = 0.0;
            }
            charges += r[2].as_f64();
            pays += r[3].as_f64();
            bals.entry(g).or_default().push((dv(&r[1]).unwrap_or_else(min_date), charges + credits[&g], charges + pays));
        }
        let mut out = vec![];
        for g in guars {
            let c = guar_clinic.get(&g).copied().unwrap_or(0);
            let Some(v) = bals.get(&g) else {
                out.push((g, c, None, None));
                continue;
            };
            let began = v.iter().filter(|x| x.1 > 0.005).map(|x| x.0).min();
            let last_zero = v.iter().filter(|x| x.2 <= 0.005).map(|x| x.0).max().unwrap_or_else(min_date);
            let zero = v.iter().filter(|x| x.0 > last_zero).map(|x| x.0).min();
            let keep = |x: Option<NaiveDate>| x.filter(|d| *d > min_date());
            out.push((g, c, keep(began), keep(zero)));
        }
        Ok(out)
    }

    /// Patients.GetAgingList (no clinics, not super statements, not finance billing).
    fn aging_list(&mut self, o: &BillingOptions, data: &HashMap<i64, AgingInfo>, last_statement: NaiveDate, clinics: &[i64]) -> Result<Vec<PatAging>> {
        let gp = if o.single_patient { "pat" } else { "guar" };
        let minus = if self.pref_bool("BalancesDontSubtractIns")? { "" } else { "-guar.InsEst" };
        let less = o.exclude_less_than.trim().parse::<f64>().unwrap_or(0.0);
        let mut wh: Vec<String> = vec![];
        let mut bal = format!("(ROUND(guar.BalTotal{minus},3) >= ROUND({less},3) OR (guar.PayPlanDue > 0 AND guar.PayPlanDue >= ROUND({less},3))");
        if o.show_negative {
            bal += &format!(" OR ROUND(guar.BalTotal{minus},3) < 0");
        }
        bal += ")";
        wh.push(bal);
        match o.age {
            1 => wh.push("(guar.Bal_31_60>0 OR guar.Bal_61_90>0 OR guar.BalOver90>0 OR guar.PayPlanDue>0)".into()),
            2 => wh.push("(guar.Bal_61_90>0 OR guar.BalOver90>0 OR guar.PayPlanDue>0)".into()),
            3 => wh.push("(guar.BalOver90>0 OR guar.PayPlanDue>0)".into()),
            _ => {}
        }
        if !o.bill_types.is_empty() {
            wh.push(format!("guar.BillingType IN ({})", o.bill_types.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")));
        }
        if o.bad_address {
            wh.push("guar.Zip!=''".into());
        }
        wh.push(format!("(guar.PatStatus!={} OR ROUND(guar.BalTotal,3) != 0)", PatientStatus::Archived.0));
        if !clinics.is_empty() {
            wh.push(format!("guar.ClinicNum IN ({})", clinics.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")));
        }
        let codes: Vec<i64> = match &o.filing_codes {
            FilingChoice::None => vec![],
            FilingChoice::All => self.db.rows("SELECT InsFilingCodeNum FROM insfilingcode", ())?.iter().map(|r| r[0].as_i64()).collect(),
            FilingChoice::Some(v) => v.clone(),
        };
        if !codes.is_empty() {
            let pats: Vec<String> = self
                .db
                .rows(
                    &format!(
                        "SELECT PatNum FROM patplan INNER JOIN inssub ON inssub.InsSubNum=patplan.InsSubNum INNER JOIN insplan ON insplan.PlanNum=inssub.PlanNum WHERE insplan.FilingCode IN ({})",
                        codes.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
                    ),
                    (),
                )?
                .iter()
                .map(|r| r[0].as_i64().to_string())
                .collect();
            if !pats.is_empty() {
                wh.push(format!("pat.PatNum NOT IN ({})", pats.join(",")));
            }
        }
        let mut excl = vec![PatientStatus::Deleted.0];
        if o.exclude_inactive {
            excl.push(PatientStatus::Inactive.0);
        }
        let in_person = if o.ignore_in_person { format!("AND statement.Mode_!={} ", StatementMode::InPerson.0) } else { String::new() };
        let sql = format!(
            "SELECT {gp}.PatNum,{gp}.FName,{gp}.MiddleI,{gp}.Preferred,{gp}.LName,{gp}.ClinicNum,guar.SuperFamily,guar.HasSuperBilling,guar.BillingType,\
             guar.Bal_0_30,guar.Bal_31_60,guar.Bal_61_90,guar.BalOver90,guar.BalTotal,guar.InsEst,guar.PayPlanDue,COALESCE(MAX(statement.DateSent),'0001-01-01') AS lastStatement \
             FROM patient guar INNER JOIN patient pat ON guar.PatNum=pat.Guarantor AND pat.PatStatus NOT IN ({}) LEFT JOIN statement ON {gp}.PatNum=statement.PatNum {in_person}\
             WHERE {} GROUP BY {gp}.PatNum ORDER BY {gp}.LName,{gp}.FName ",
            excl.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","),
            wh.join(" AND ")
        );
        let adv = self.pref_str("PayPlansBillInAdvanceDays")?.trim().parse::<i64>().unwrap_or(0);
        let mut table = self.db.rows(&sql, ())?;
        let original_rows = table.clone();
        let is_super = o.super_fam;
        if is_super && !table.is_empty() {
            // The super family heads without balances whose members have them.
            let mut supers: Vec<i64> = vec![];
            for r in &table {
                if r[7].as_i64() == 1 && r[6].as_i64() != 0 && !supers.contains(&r[6].as_i64()) {
                    supers.push(r[6].as_i64());
                }
            }
            let pats: Vec<i64> = table.iter().map(|r| r[0].as_i64()).collect();
            let needed: Vec<String> = supers.iter().filter(|x| !pats.contains(x)).map(|x| x.to_string()).collect();
            if !needed.is_empty() {
                let heads = self.db.rows(
                    &format!(
                        "SELECT {gp}.PatNum,{gp}.FName,{gp}.MiddleI,{gp}.Preferred,{gp}.LName,{gp}.ClinicNum,guar.SuperFamily,guar.HasSuperBilling,guar.BillingType,\
                         guar.Bal_0_30,guar.Bal_31_60,guar.Bal_61_90,guar.BalOver90,guar.BalTotal,guar.InsEst,guar.PayPlanDue,COALESCE(MAX(statement.DateSent),'0001-01-01') AS lastStatement \
                         FROM patient guar LEFT JOIN statement ON {gp}.PatNum=statement.PatNum WHERE {gp}.PatNum IN({}) GROUP BY {gp}.PatNum ORDER BY {gp}.LName,{gp}.FName ",
                        needed.join(",")
                    ),
                    (),
                )?;
                if !heads.is_empty() {
                    // DataTable.Merge, then the view sorted by LName,FName (case ignored).
                    table.extend(heads);
                    table.sort_by(|a, b| (a[4].as_str().to_lowercase(), a[1].as_str().to_lowercase()).cmp(&(b[4].as_str().to_lowercase(), b[1].as_str().to_lowercase())));
                }
            }
        }
        // Each super family head with super billing (of the families listed), standing for its whole super family.
        struct SuperHead {
            pat_num: i64,
            last: NaiveDate,
            billing_type: i64,
            clinic_num: i64,
            bal_total: f64,
            ins_est: f64,
        }
        let mut super_nums: Vec<i64> = vec![];
        for r in &original_rows {
            if r[6].as_i64() != 0 && !super_nums.contains(&r[6].as_i64()) {
                super_nums.push(r[6].as_i64());
            }
        }
        let mut heads: HashMap<i64, SuperHead> = HashMap::new();
        if !super_nums.is_empty() {
            let in_person = if o.ignore_in_person { format!("AND statement.Mode_!={} ", StatementMode::InPerson.0) } else { String::new() };
            for r in self.db.rows(
                &format!(
                    "SELECT supe.PatNum,supe.LName,supe.FName,supe.MiddleI,supe.Preferred,supe.SuperFamily,supe.BillingType,supe.ClinicNum,\
                     COALESCE(MAX(statement.DateSent),'0001-01-01') lastSuperStatement FROM patient supe LEFT JOIN statement ON supe.PatNum=statement.SuperFamily {in_person}\
                     WHERE supe.PatNum=supe.SuperFamily AND supe.HasSuperBilling=1 GROUP BY supe.PatNum ORDER BY NULL"
                ),
                (),
            )? {
                if super_nums.contains(&r[0].as_i64()) {
                    heads.insert(r[0].as_i64(), SuperHead { pat_num: r[0].as_i64(), last: dv(&r[8]).unwrap_or_else(min_date), billing_type: r[6].as_i64(), clinic_num: r[7].as_i64(), bal_total: 0.0, ins_est: 0.0 });
                }
            }
        }
        if !heads.is_empty() && is_super {
            for r in &table {
                if r[7].as_i64() != 1 || r[6].as_i64() == 0 {
                    continue;
                }
                if let Some(h) = heads.get_mut(&r[6].as_i64()) {
                    h.bal_total += r[13].as_f64();
                    h.ins_est += r[14].as_f64();
                }
            }
        }
        let mut out = vec![];
        for r in table {
            let pat = r[0].as_i64();
            let (super_family, has_super) = (r[6].as_i64(), r[7].as_i64() == 1);
            let mut last = min_date();
            if has_super {
                if let Some(h) = heads.get(&super_family) {
                    last = h.last;
                }
            }
            last = last.max(dv(&r[16]).unwrap_or_else(min_date));
            // CreateHelper only passes on the aging data of the clinics being billed.
            let info = data.get(&pat).filter(|i| clinics.is_empty() || clinics.contains(&i.clinic_num));
            // AgingData.GetDateLastTrans.
            let mut max_date = min_date();
            if o.include_changed {
                if let Some(i) = info {
                    max_date = i.max_proc.unwrap_or_else(min_date).max(i.max_claim.unwrap_or_else(min_date));
                    let ppc = i.max_ppc.unwrap_or_else(min_date);
                    if ppc > max_date {
                        let created = i.max_ppc_entry.unwrap_or_else(min_date);
                        if ppc > last + Duration::days(adv) || created > last {
                            max_date = ppc;
                        }
                    }
                }
            }
            let pending = o.exclude_ins_pending && info.is_some_and(|i| i.has_pending_ins);
            let unsent = o.exclude_if_procs && info.is_some_and(|i| i.has_unsent_procs);
            if last >= (last_statement + Duration::days(1)).max(max_date) || pending || unsent || (is_super && has_super && pat != super_family) {
                continue;
            }
            // A super family head: the super family's sums under the head.
            if is_super && has_super {
                if let Some(h) = heads.get(&super_family) {
                    out.push(PatAging { pat_num: h.pat_num, clinic_num: h.clinic_num, billing_type: h.billing_type, bal_total: h.bal_total, ins_est: h.ins_est, super_family, has_super_billing: true });
                    continue;
                }
            }
            out.push(PatAging { pat_num: pat, clinic_num: r[5].as_i64(), billing_type: r[8].as_i64(), bal_total: r[13].as_f64(), ins_est: r[14].as_f64(), super_family, has_super_billing: has_super });
        }
        Ok(out)
    }

    /// Create List (no clinic picker): as Create List with the window's dunning messages for its clinics. Returns how
    /// many were made (0: "List of created bills is empty." and the window stays open).
    pub fn billing_create(&mut self, o: &BillingOptions) -> Result<usize> {
        let mut o = o.clone();
        let mut lists = self.billing_lists()?;
        if !o.all_clinics && !o.clinics.is_empty() {
            let c = o.clinics.clone();
            self.billing_fill_dunning(&mut lists, Some(&c))?;
        }
        Ok(self.billing_create_clinics(&mut o, &mut lists)?.count)
    }

    /// butCreate_Click: the checks, the aging run, then one clinic (or clinics off) through CreateHelper, or several
    /// through CreateManyHelper with its results message.
    pub fn billing_create_clinics(&mut self, o: &mut BillingOptions, lists: &mut BillingLists) -> Result<BillingCreated> {
        self.billing_checks()?;
        if !valid_double(&o.exclude_less_than) || !valid_date(&o.last_statement) || !valid_date(&o.date_start) || !valid_date(&o.date_end) {
            return fail("Please fix data entry errors first.");
        }
        let body = self.pref_str("BillingEmailBodyText")?.to_lowercase();
        if ["[statementurl]", "[statementshorturl]", "[msgtopay]"].iter().any(|t| body.contains(t)) {
            return fail("Statement links for the patient portal are not built yet in this program (the billing e-mail text uses one).");
        }
        self.run_aging_enterprise("FormBillingOptions")?;
        let clinics = o.clinics.clone();
        if clinics.len() > 1 {
            // CreateManyHelper: the aging data once, grouped by clinic.
            let all = self.aging_data(o, &clinics)?;
            let mut by_clinic: HashMap<i64, HashMap<i64, AgingInfo>> = HashMap::new();
            for (k, v) in all {
                by_clinic.entry(v.clinic_num).or_default().insert(k, v);
            }
            let mut total = 0;
            for c in &clinics {
                let data = by_clinic.remove(c).unwrap_or_default();
                let use_prefs = o.use_clinic_defaults;
                let (n, m) = self.billing_create_helper(o, lists, *c, use_prefs, true, Some(data))?;
                o.popup += &m;
                total += n;
            }
            if o.popup.is_empty() {
                return Ok(BillingCreated { count: 0, message: None });
            }
            if total == 0 {
                return Ok(BillingCreated { count: 0, message: Some("List of created bills is empty for the specified filters.".into()) });
            }
            return Ok(BillingCreated { count: total, message: Some(o.popup.clone()) });
        }
        let clinic = if clinics.len() == 1 { clinics[0] } else { -2 };
        let (n, m) = self.billing_create_helper(o, lists, clinic, false, false, None)?;
        o.popup += &m;
        Ok(BillingCreated { count: n, message: if n == 0 { Some("List of created bills is empty.".into()) } else { None } })
    }

    /// CreateHelper: one clinic's statements (-2: clinics off). With `use_prefs` the clinic's saved filters replace
    /// the window's (the General Message kept while it shows).
    fn billing_create_helper(&mut self, o: &mut BillingOptions, lists: &mut BillingLists, clinic: i64, use_prefs: bool, suppress: bool, data: Option<HashMap<i64, AgingInfo>>) -> Result<(usize, String)> {
        if use_prefs {
            let note_excluded = Self::billing_note_visible(o);
            self.billing_filters_for_clinics(o, lists, &[clinic], note_excluded)?;
        }
        let on = crate::clinics::enabled(&mut self.db)?;
        let clinic_list: Vec<i64> = if on && clinic >= 0 { vec![clinic] } else { vec![] };
        let o: &BillingOptions = o;
        let data = match data {
            Some(d) => d,
            None => self.aging_data(o, &clinic_list)?,
        };
        let today = self.today();
        let last_statement = if o.last_statement.trim().is_empty() { today } else { parse_short_date(&o.last_statement).unwrap() };
        let mut list = self.aging_list(o, &data, last_statement, &clinic_list)?;
        if o.super_fam {
            // The super heads move to the end, last first (the form's backwards merge loop), each with the head's
            // billing type; a guarantor whose head has no super billing gets a family statement.
            let mut merged: Vec<PatAging> = vec![];
            let mut i = list.len();
            while i > 0 {
                i -= 1;
                if list[i].super_family == 0 || !list[i].has_super_billing {
                    continue;
                }
                let head = self.db.select_one::<Patient>(list[i].super_family)?.unwrap_or_default();
                if !head.has_super_billing {
                    list[i].has_super_billing = false;
                    continue;
                }
                let p = list.remove(i);
                match merged.iter_mut().find(|m| m.pat_num == head.pat_num) {
                    Some(m) => {
                        m.bal_total += p.bal_total;
                        m.ins_est += p.ins_est;
                    }
                    None => merged.push(PatAging { pat_num: head.pat_num, billing_type: head.billing_type, ..p }),
                }
            }
            list.extend(merged);
        }
        let mut msg = String::new();
        if on {
            let abbr = match clinic {
                -1 | -2 => "All".to_string(),
                0 => "Unassigned".to_string(),
                c => crate::clinics::abbr(&mut self.db, c)?,
            };
            msg += &format!("{abbr} - ");
        }
        msg += &if list.is_empty() {
            if suppress { "List of created bills is empty.\r\n".to_string() } else { String::new() }
        } else {
            format!("Statements created: {}\r\n", list.len())
        };
        if list.is_empty() {
            return Ok((0, msg));
        }
        let from = parse_short_date(&o.date_start).unwrap_or_else(min_date);
        let to = if o.date_end.trim().is_empty() { today } else { parse_short_date(&o.date_end).unwrap() };
        let electronic = self.pref_str("BillingUseElectronic")?.trim() != "0" && !self.pref_str("BillingUseElectronic")?.trim().is_empty();
        let types = self.db.select::<Def>("WHERE Category = ?", (DefCat::BillingTypes.0,))?;
        let dunnings = lists.dunnings.clone();
        let guars: Vec<String> = list.iter().map(|p| p.pat_num.to_string()).collect();
        let plans = self.db.select::<InstallmentPlan>(&format!("WHERE PatNum IN ({}) ORDER BY InstallmentPlanNum", guars.join(",")), ())?;
        let mut made = 0;
        for p in &list {
            let mut s = Statement {
                date_range_from: from,
                date_range_to: to,
                date_sent: today,
                intermingled: o.intermingled || electronic,
                mode: if types.iter().any(|t| t.def_num == p.billing_type && t.item_value == "E") {
                    StatementMode::Email
                } else if electronic {
                    StatementMode::Electronic
                } else {
                    StatementMode::Mail
                },
                sms_send_status: AutoCommStatus::DoNotSend,
                statement_type: "NotSet".into(),
                ..Default::default()
            };
            s.note = match plans.iter().find(|x| x.pat_num == p.pat_num) {
                Some(ip) => o.note.replace(
                    "[InstallmentPlanTerms]",
                    &format!(
                        "Installment Plan\r\nDate First Payment: {}\r\nMonthly Payment: {}\r\nAPR: {:.2} %\r\nNote: {}",
                        short_date_raw(ip.date_first_payment),
                        crate::format::currency(ip.monthly_payment),
                        ip.apr as f64,
                        ip.note
                    ),
                ),
                None => o.note.replace("[InstallmentPlanTerms]", ""),
            };
            let info = data.get(&p.pat_num);
            if o.show_since_zero {
                if let Some(z) = info.and_then(|i| i.date_bal_zero) {
                    s.date_range_from = z;
                }
            }
            let age = info.and_then(|i| i.date_bal_began).map_or(0, |b| (today - b).num_days());
            let ins = if p.ins_est > 0.0 { YN::Yes } else { YN::No };
            let dunning = dunnings
                .iter()
                .filter(|x| {
                    (x.billing_type == 0 || x.billing_type == p.billing_type)
                        && (x.clinic_num == p.clinic_num || x.clinic_num == -2)
                        && age >= x.age_account as i64 - x.days_in_advance as i64
                        && (x.ins_is_pending == YN::Unknown || x.ins_is_pending == ins)
                })
                .filter(|x| !x.is_super_family)
                .next_back();
            let dunning = if p.has_super_billing && p.pat_num == p.super_family && o.super_fam {
                s.super_family = p.super_family;
                dunnings
                    .iter()
                    .filter(|x| {
                        (x.billing_type == 0 || x.billing_type == p.billing_type)
                            && (x.clinic_num == p.clinic_num || x.clinic_num == -2)
                            && age >= x.age_account as i64 - x.days_in_advance as i64
                            && (x.ins_is_pending == YN::Unknown || x.ins_is_pending == ins)
                    })
                    .filter(|x| x.is_super_family)
                    .next_back()
            } else {
                dunning
            };
            if let Some(dn) = dunning {
                if !s.note.is_empty() {
                    s.note += "\r\n\r\n";
                }
                s.note += &dn.dun_message;
                s.note_bold = dn.message_bold.clone();
                s.email_subject = dn.email_subject.clone();
                s.email_body = dn.email_body.clone();
            }
            s.pat_num = p.pat_num;
            s.single_patient = o.single_patient;
            s.is_bal_valid = true;
            s.bal_total = p.bal_total;
            s.ins_est = p.ins_est;
            self.db.insert(&mut s)?;
            made += 1;
        }
        Ok((made, msg))
    }

    /// Statements.GetBilling: the billing list (unsent or sent, by billing type or name, statement dates).
    pub fn billing_list(&mut self, sent: bool, by_name: bool, from: &str, to: &str) -> Result<Vec<BillRow>> {
        self.billing_list_clinics(sent, by_name, from, to, &[])
    }

    /// As billing_list, for the patients of the clinics given (all when empty).
    pub fn billing_list_clinics(&mut self, sent: bool, by_name: bool, from: &str, to: &str, clinics: &[i64]) -> Result<Vec<BillRow>> {
        let from = parse_short_date(from).unwrap_or_else(min_date);
        let to = if to.trim().is_empty() { NaiveDate::from_ymd_opt(2200, 1, 1).unwrap() } else { parse_short_date(to).unwrap_or_else(|| NaiveDate::from_ymd_opt(2200, 1, 1).unwrap()) };
        let mut c = "SELECT guar.BalTotal,patient.BillingType,patient.FName,guar.InsEst,statement.IsSent,IFNULL(MAX(s2.DateSent),'0001-01-01') LastStatement,\
                     patient.LName,patient.MiddleI,statement.Mode_,guar.PayPlanDue,patient.Preferred,statement.PatNum,statement.StatementNum,statement.SuperFamily,patient.ClinicNum \
                     FROM statement LEFT JOIN patient ON statement.PatNum=patient.PatNum LEFT JOIN patient guar ON guar.PatNum=patient.Guarantor \
                     LEFT JOIN statement s2 ON s2.PatNum=patient.PatNum AND s2.IsSent=1 "
            .to_string();
        if self.pref_bool("BillingIgnoreInPerson")? {
            c += "AND s2.Mode_ !=1 ";
        }
        if !by_name {
            c += "LEFT JOIN definition ON patient.BillingType=definition.DefNum ";
        }
        c += &format!("WHERE statement.IsSent={} AND statement.DateSent>={} AND statement.DateSent<{} ", if sent { 1 } else { 0 }, d(from), d(to + Duration::days(1)));
        if !clinics.is_empty() && crate::clinics::enabled(&mut self.db)? {
            c += &format!("AND patient.ClinicNum IN ({}) ", clinics.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        c += "GROUP BY guar.BalTotal,patient.BillingType,patient.FName,guar.InsEst,statement.IsSent,patient.LName,patient.MiddleI,statement.Mode_,guar.PayPlanDue,patient.Preferred,statement.PatNum,statement.StatementNum,statement.SuperFamily ";
        c += if by_name { "ORDER BY patient.LName,patient.FName,statement.StatementNum" } else { "ORDER BY definition.ItemOrder,patient.LName,patient.FName,patient.MiddleI,guar.PayPlanDue,statement.StatementNum" };
        let types = self.db.select::<Def>("WHERE Category = ?", (DefCat::BillingTypes.0,))?;
        let dont_subtract = self.pref_bool("BalancesDontSubtractIns")?;
        let mut out = vec![];
        for r in self.db.rows(&c, ())? {
            let (bal, ins, pp) = if r[13].as_i64() == 0 {
                (r[0].as_f64(), r[3].as_f64(), r[9].as_f64())
            } else {
                // A super statement: the positive balances of the super family's guarantors with super billing.
                let guars: Vec<Patient> = self
                    .db
                    .query::<Patient>(&format!("SELECT DISTINCT * FROM patient WHERE SuperFamily={} AND PatStatus!={} AND PatNum=Guarantor", r[13].as_i64(), PatientStatus::Deleted.0), ())?
                    .into_iter()
                    .filter(|g| g.has_super_billing)
                    .collect();
                let (guars, ins): (Vec<Patient>, f64) = if dont_subtract {
                    (guars.into_iter().filter(|g| g.bal_total > 0.0).collect(), 0.0)
                } else {
                    let g: Vec<Patient> = guars.into_iter().filter(|g| g.bal_total - g.ins_est > 0.0).collect();
                    let ins = g.iter().map(|x| x.ins_est).sum();
                    (g, ins)
                };
                (guars.iter().map(|x| x.bal_total).sum(), ins, guars.iter().map(|x| x.pay_plan_due).sum())
            };
            let last = dv(&r[5]).filter(|x| x.year() >= 1880);
            out.push(BillRow {
                statement_num: r[12].as_i64(),
                pat_num: r[11].as_i64(),
                is_sent: r[4].as_i64() != 0,
                cells: vec![
                    name_lf(&r[6].as_str(), &r[2].as_str(), &r[10].as_str(), &r[7].as_str()),
                    types.iter().find(|t| t.def_num == r[1].as_i64()).map_or(String::new(), |t| t.item_name.clone()),
                    mode_name(StatementMode(r[8].as_i64())).into(),
                    last.map_or(String::new(), short_date_raw),
                    f2(bal),
                    if ins == 0.0 { String::new() } else { f2(ins) },
                    if dont_subtract { String::new() } else { f2(bal - ins) },
                    if pp == 0.0 { String::new() } else { f2(pp) },
                ],
            });
        }
        Ok(out)
    }

    /// Statements.DeleteAll: links let go, then the statements.
    fn delete_statements(&mut self, nums: &[i64]) -> Result<()> {
        if nums.is_empty() {
            return Ok(());
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("DELETE FROM stmtlink WHERE StatementNum IN ({list})"), ())?;
        for t in ["procedurelog", "adjustment", "payplancharge"] {
            self.db.execute(&format!("UPDATE {t} SET StatementNum=0 WHERE StatementNum IN ({list})"), ())?;
        }
        self.db.execute(&format!("DELETE FROM statement WHERE StatementNum IN ({list})"), ())?;
        Ok(())
    }

    /// The billing window closed with "delete all unsent bills?" answered Yes: the unsent ones listed are deleted.
    pub fn billing_delete_unsent(&mut self, rows: &[BillRow]) -> Result<usize> {
        let nums: Vec<i64> = rows.iter().filter(|r| !r.is_sent).map(|r| r.statement_num).collect();
        self.delete_statements(&nums)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Accounting, 0, "Billing: Unsent statements were deleted.", 0)?;
        Ok(nums.len())
    }

    fn billing_signal(&mut self) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::BillingList, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// The statement window for the statements chosen (FormStatementOptions from the billing list).
    pub fn statement_open(&mut self, nums: &[i64], show_since_zero: bool) -> Result<StatementEdit> {
        let mut st = vec![];
        for n in nums {
            match self.db.select_one::<Statement>(*n)? {
                Some(s) => st.push(s),
                None => return fail("The statement has been deleted."),
            }
        }
        if st.is_empty() {
            return fail("Please select one or more bills first.");
        }
        if st.len() == 1 && (st[0].is_invoice || st[0].statement_type == "LimitedStatement" || st[0].super_family != 0) {
            return fail("Open this statement with billing_edit_pick: it uses the one-statement window.");
        }
        let same = |f: &dyn Fn(&Statement) -> String| -> bool { st.iter().all(|s| f(s) == f(&st[0])) };
        let one = st.len() == 1;
        let pick_b = |f: &dyn Fn(&Statement) -> bool| -> Option<bool> { if st.iter().all(|s| f(s) == f(&st[0])) { Some(f(&st[0])) } else { None } };
        let date = if same(&|s| s.date_sent.to_string()) { short_date_raw(st[0].date_sent) } else { "?".into() };
        let start = if !same(&|s| s.date_range_from.to_string()) {
            "?".into()
        } else if st[0].date_range_from.year() < 1880 {
            String::new()
        } else {
            short_date_raw(st[0].date_range_from)
        };
        let end = if !same(&|s| s.date_range_to.to_string()) {
            "?".into()
        } else if st[0].date_range_to.year() >= 2100 {
            String::new()
        } else {
            short_date_raw(st[0].date_range_to)
        };
        let note = if same(&|s| s.note.clone()) { st[0].note.clone() } else { "?".into() };
        let note_bold = if same(&|s| s.note_bold.clone()) { st[0].note_bold.clone() } else { "?".into() };
        let mode = if same(&|s| s.mode.0.to_string()) { Some(st[0].mode) } else { None };
        let mut e = StatementEdit {
            was_sent: one && st[0].is_sent,
            date,
            is_sent: pick_b(&|s| s.is_sent),
            mode,
            hide_payment: pick_b(&|s| s.hide_payment),
            single_patient: pick_b(&|s| s.single_patient),
            intermingled: pick_b(&|s| s.intermingled),
            is_receipt: pick_b(&|s| s.is_receipt),
            date_start: start,
            date_end: end,
            note,
            note_bold,
            show_since_zero: if one { show_since_zero } else { false },
            from_billing: true,
            statements: st,
        };
        if e.statements[0].mode == StatementMode::Electronic {
            e.single_patient = Some(false);
            e.intermingled = Some(true);
        }
        if one {
            e.single_patient = Some(e.statements[0].single_patient);
            e.intermingled = Some(e.statements[0].intermingled);
        }
        Ok(e)
    }

    /// butEdit_Click / a double-click: one statement opens the one-statement window (the Account's); several open
    /// the list window, Limited (Custom) statements left out with 24.3's warning.
    pub fn billing_edit_pick(&mut self, nums: &[i64]) -> Result<BillingEditPick> {
        if nums.is_empty() {
            return fail("Please select one or more bills first.");
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let mut st = self.db.select::<Statement>(&format!("WHERE StatementNum IN ({list})"), ())?;
        if st.len() == 1 {
            return Ok(BillingEditPick::One(st.remove(0)));
        }
        if st.is_empty() {
            return fail("The statement has been deleted.");
        }
        let before = st.len();
        st.retain(|s| s.limited_custom_family.0 == 0);
        let skipped = before - st.len();
        let mut warning = "Limited (Custom) Statements must be edited individually.".to_string();
        if st.is_empty() {
            return fail(warning);
        }
        let warning = if skipped > 0 {
            warning += &format!("\r\n{skipped} item(s) skipped.");
            Some(warning)
        } else {
            None
        };
        if st.len() == 1 {
            return Ok(BillingEditPick::OneAfter(st.remove(0), warning));
        }
        Ok(BillingEditPick::Many(st.iter().map(|s| s.statement_num).collect(), warning))
    }

    /// Whether billing opens this statement in the one-statement window: invoices, limited and super statements.
    pub fn billing_uses_one_window(st: &Statement) -> bool {
        st.is_invoice || st.statement_type == "LimitedStatement" || st.limited_custom_family.0 != 0 || st.super_family != 0
    }

    /// Sent unchecked on a sent statement (after "Warning.  This will immediately delete the archived copy of the
    /// statement.  Continue anyway?"): one statement's archived PDF is deleted at once and detached.
    pub fn statement_unsend(&mut self, e: &mut StatementEdit) -> Result<()> {
        if e.statements.len() == 1 && e.statements[0].doc_num != 0 {
            let st = e.statements[0].clone();
            if let Some(d) = self.db.select_one::<Document>(st.doc_num)? {
                let pat = self.db.select_one::<Patient>(st.pat_num)?.unwrap_or_default();
                let v = self.images_view_for(&pat)?;
                self.delete_documents(&v, std::slice::from_ref(&d))?;
            }
            self.db.execute("UPDATE statement SET DocNum=0 WHERE DocNum=?", (st.doc_num,))?;
            e.statements[0].doc_num = 0;
        }
        e.is_sent = Some(false);
        Ok(())
    }

    /// Save in the statement window.
    pub fn statement_save(&mut self, e: &mut StatementEdit) -> Result<()> {
        let one = e.statements.len() == 1;
        if e.date.is_empty() {
            if one {
                return fail("Please enter a Date.");
            }
        } else if (e.date == "?" && one) || (e.date != "?" && parse_date_time(&e.date).is_none()) {
            return fail("Please fix Date.");
        }
        let bad = |t: &str| !t.is_empty() && ((t == "?" && one) || (t != "?" && parse_date_time(t).is_none()));
        if bad(&e.date_start) {
            return fail("Please fix Start Date.");
        }
        if bad(&e.date_end) {
            return fail("Please fix End Date.");
        }
        let pdate = |t: &str| parse_date_time(t).map_or_else(min_date, |x| x.date());
        let zero_dates: HashMap<i64, Option<NaiveDate>> = if e.show_since_zero {
            let guars: Vec<i64> = e.statements.iter().filter_map(|s| self.db.select_one::<Patient>(s.pat_num).ok().flatten().map(|p| p.guarantor)).collect();
            let guar_of: HashMap<i64, i64> = e.statements.iter().filter_map(|s| self.db.select_one::<Patient>(s.pat_num).ok().flatten().map(|p| (s.pat_num, p.guarantor))).collect();
            let dates: HashMap<i64, Option<NaiveDate>> = self.date_balance_began(Some(guars))?.into_iter().map(|(g, _, z)| (g, z)).collect();
            if one {
                e.statements.iter().map(|s| (s.pat_num, guar_of.get(&s.pat_num).and_then(|g| dates.get(g).cloned()).flatten())).collect()
            } else {
                // 24.3 looks the statement's patient up among the guarantors here.
                e.statements.iter().map(|s| (s.pat_num, dates.get(&s.pat_num).cloned().flatten())).collect()
            }
        } else {
            HashMap::new()
        };
        let today = self.today();
        for s in e.statements.iter_mut() {
            let old = s.clone();
            if e.date != "?" && !e.date.is_empty() {
                s.date_sent = pdate(&e.date);
            }
            if let Some(x) = e.is_sent {
                s.is_sent = x;
            }
            if let Some(m) = e.mode {
                s.mode = m;
            }
            if let Some(x) = e.hide_payment {
                s.hide_payment = x;
            }
            if let Some(x) = e.single_patient {
                s.single_patient = x;
            }
            if let Some(x) = e.intermingled {
                s.intermingled = x;
            }
            if let Some(x) = e.is_receipt {
                s.is_receipt = x;
            }
            if e.date_start != "?" {
                s.date_range_from = pdate(&e.date_start);
                s.date_range_to = if e.date_end.is_empty() { NaiveDate::from_ymd_opt(2200, 1, 1).unwrap() } else { pdate(&e.date_end) };
            }
            if e.note != "?" {
                s.note = e.note.clone();
            }
            if e.note_bold != "?" {
                s.note_bold = e.note_bold.clone();
            }
            if e.show_since_zero {
                s.date_range_from = match zero_dates.get(&s.pat_num).cloned().flatten() {
                    Some(z) => z,
                    None => today,
                };
            }
            if one {
                s.sms_send_status = AutoCommStatus::DoNotSend;
                s.is_invoice_copy = false;
            } else if s.sms_send_status.0 == 0 {
                s.sms_send_status = AutoCommStatus::DoNotSend;
            }
            let db_old = self.db.select_one::<Statement>(s.statement_num)?.unwrap_or(old);
            self.db.update(s, &db_old)?;
        }
        self.billing_signal()
    }

    /// Delete in the statement window (after "Delete?").
    pub fn statement_delete(&mut self, e: &StatementEdit) -> Result<()> {
        if e.statements.iter().any(|s| s.doc_num != 0) {
            // Statements.DeleteStatements: each archived PDF deleted when the user may delete images of that date.
            self.statements_delete(&e.statements, false)?;
        } else {
            let nums: Vec<i64> = e.statements.iter().map(|s| s.statement_num).collect();
            self.delete_statements(&nums)?;
        }
        self.billing_signal()
    }

    /// Closed without saving: the others are told to refresh.
    pub fn statement_cancel(&mut self) -> Result<()> {
        self.billing_signal()
    }

    /// The Manage Billing button: Billing permission; true when unsent statements exist (the list opens straight
    /// away), false for the options window. Its audit entry either way.
    pub fn billing_open(&mut self) -> Result<bool> {
        Ok(matches!(self.billing_open_start()?, BillingStart::List(_)))
    }

    /// butBilling_Click: with unsent statements, the billing list (with clinics on, the current clinic's when it has
    /// unsent ones, else the options window); otherwise the options window. The Billing entry either way.
    pub fn billing_open_start(&mut self) -> Result<BillingStart> {
        self.require(EnumPermType::Billing)?;
        self.billing_checks()?;
        let unsent = self.db.rows("SELECT COUNT(*) FROM statement WHERE IsSent=0", ())?[0][0].as_i64() != 0;
        let start = if !unsent {
            BillingStart::Options
        } else if crate::clinics::enabled(&mut self.db)? {
            let cur = crate::clinics::current();
            let has = cur == 0
                || self.db.rows("SELECT COUNT(*) FROM statement LEFT JOIN patient ON statement.PatNum=patient.PatNum WHERE statement.IsSent=0 AND patient.ClinicNum=?", (cur,))?[0][0].as_i64() != 0;
            if has { BillingStart::List(vec![cur]) } else { BillingStart::Options }
        } else {
            BillingStart::List(vec![0])
        };
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Billing, 0, "", 0)?;
        Ok(start)
    }
}

