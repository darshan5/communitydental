//! Repeating charges: the Account module's list (gridRepeat), the Edit Repeat Charge window (FormRepeatChargeEdit:
//! new, edit, delete, Manual, Calculate, with its audit trail entries) and Tools > Repeating Charges
//! (FormRepeatChargesUpdate, RepeatCharges.RunRepeatingCharges: the procedures posted, the claims made when asked, the
//! aging afterwards). Allocating unearned money to a posted charge (Use Unearned with unearned money in the family) is
//! refused before anything is written, as it is not built yet.
use crate::format::{currency, short_date, short_date_raw};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, Duration, Months, NaiveDate, NaiveDateTime};
use std::collections::HashMap;

const EPS: f64 = 0.0000001;

/// The Account module's Repeat Charges grid: its title and rows (FillRepeatCharges). Empty rows: the grid is hidden.
#[derive(Clone, Debug, Default)]
pub struct RepeatGrid {
    pub title: String,
    pub charges: Vec<RepeatCharge>,
    pub rows: Vec<Vec<String>>,
}

/// The Edit Repeat Charge window.
#[derive(Clone, Debug)]
pub struct RepeatEdit {
    pub charge: RepeatCharge,
    pub old: RepeatCharge,
    pub is_new: bool,
    /// "Edit Repeat Charge - Last, First".
    pub title: String,
    pub descript: String,
    /// BillingUseBillingCycleDay: the Billing Cycle Day box shows.
    pub billing_day_visible: bool,
    /// The unearned types picker (Defs.GetUnearnedDefs(isShort)).
    pub unearned_defs: Vec<Def>,
}

/// The window's boxes.
#[derive(Clone, Debug, PartialEq)]
pub struct RepeatFields {
    pub code: String,
    pub charge_amt: String,
    pub date_start: String,
    pub date_stop: String,
    pub note: String,
    pub copy_note: bool,
    pub creates_claim: bool,
    pub is_enabled: bool,
    pub use_unearned: bool,
    /// The unearned types picker: All, or the chosen types.
    pub unearned_all: bool,
    pub unearned_types: Vec<i64>,
    pub frequency: EnumRepeatChargeFrequency,
    pub billing_day: String,
    pub total_amount: String,
    pub num_charges: String,
}

/// What Save, Manual or a check asks before going on.
#[derive(Clone, Debug, PartialEq)]
pub enum RepeatAsk {
    /// "The start date is after the stop date.  Continue?"
    StartAfterStop,
}

/// Tools > Repeating Charges' check of a run already going (CheckBeginDateTime).
#[derive(Clone, Debug, PartialEq)]
pub enum RunCheck {
    Go,
    /// A security admin may restart a run started more than a day ago: the question.
    AskRestart(String),
}

/// What a run did (RepeatChargeResult).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RepeatResult {
    pub procedures_added: usize,
    pub claims_added: usize,
    pub error: String,
}

/// FormRepeatChargesUpdate's description, with the aging line when aging is not run.
pub fn run_description(run_aging: bool) -> String {
    let mut s = "This will add completed procedures to each account that has a repeating charge set up.   The date of the procedure will be based on the settings in the repeating charge.\r\n\r\nThis tool must be run at least every month for the repeating charges to be added.  The procedure will be backdated up to one month and 20 days.\r\n\r\nIf the repeating charge 'Creates Claim' check box is selected, and the patient has insurance, and the procedure added is not marked as 'Do not usually bill to Ins', then a claim will be created for the procedure. If the patient has a secondary insurance plan, a secondary claim will be created with a hold status.".to_string();
    if !run_aging {
        s += "\r\n\r\nYou should run aging when you are done.";
    }
    s
}

/// DateTime.AddMonths: the day kept, or the month's last day.
pub(crate) fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    if n >= 0 {
        d.checked_add_months(Months::new(n as u32)).unwrap_or(d)
    } else {
        d.checked_sub_months(Months::new((-n) as u32)).unwrap_or(d)
    }
}

fn add_months_dt(d: NaiveDateTime, n: i32) -> NaiveDateTime {
    add_months(d.date(), n).and_time(d.time())
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
    (add_months(first, 1) - first).num_days() as u32
}

/// DateSpan's MonthsDiff.
fn months_diff(a: NaiveDate, b: NaiveDate) -> i32 {
    let (before, after) = if a <= b { (a, b) } else { (b, a) };
    let mut years = 0;
    while after >= before.with_year(before.year() + years).unwrap_or_else(|| add_months(before, 12 * years)) {
        years += 1;
    }
    let years = years - 1;
    let start = add_months(before, 12 * years);
    let mut months = 0;
    while after >= add_months(start, months) {
        months += 1;
    }
    months - 1
}

fn is_min(d: NaiveDate) -> bool {
    d.year() < 1880
}

fn valid_double(s: &str, min: f64, max: f64) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return 0.0 >= min && 0.0 <= max;
    }
    t.parse::<f64>().is_ok_and(|v| v >= min && v <= max)
}

fn valid_date(s: &str) -> bool {
    s.trim().is_empty() || crate::format::parse_short_date(s).is_some()
}

fn pin_double(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(0.0)
}

fn pin_date(s: &str) -> NaiveDate {
    crate::format::parse_short_date(s).unwrap_or(table::MIN_DATE)
}

/// GetRepeatChargeChangeString.
fn change_line(name: &str, old: &str, new: &str, perm: EnumPermType, changed: &mut bool, is_note: bool) -> String {
    let mut s = format!("{name} '{old}'");
    if perm == EnumPermType::RepeatChargeUpdate {
        if new != old {
            *changed = true;
            if is_note {
                s = "Note Edited".into();
            } else {
                s += &format!(" changed to '{new}'");
            }
        } else if name != "RepeatChargeNum" {
            return String::new();
        }
    }
    s + "\r\n"
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

impl Session {
    fn rc_pref(&mut self, name: &str) -> Result<String> {
        Ok(self.db.pref(name)?.unwrap_or_default())
    }

    fn rc_set_pref(&mut self, name: &str, value: &str) -> Result<()> {
        self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value.to_string(), name.to_string()))?;
        Ok(())
    }

    fn rc_signal(&mut self, t: InvalidType) -> Result<()> {
        let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    fn rc_code(&mut self, proc_code: &str) -> Result<Option<ProcedureCode>> {
        Ok(self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (proc_code.to_string(),))?.into_iter().find(|c| c.proc_code == proc_code))
    }

    /// RepeatCharges.InsertRepeatChargeChangeSecurityLogEntry, with the patient as both old and new.
    pub fn repeat_charge_log(&mut self, old: &RepeatCharge, perm: EnumPermType, new: Option<&RepeatCharge>) -> Result<()> {
        let pat = self.db.select_one::<Patient>(old.pat_num)?;
        self.rc_log(old, perm, pat.as_ref(), new, pat.as_ref())
    }

    /// RepeatCharges.InsertRepeatChargeChangeSecurityLogEntry.
    fn rc_log(&mut self, old: &RepeatCharge, perm: EnumPermType, old_pat: Option<&Patient>, new: Option<&RepeatCharge>, new_pat: Option<&Patient>) -> Result<()> {
        let mut changed = false;
        let mut text = String::new();
        let n = |f: &dyn Fn(&RepeatCharge) -> String| new.map(f).unwrap_or_default();
        text += &change_line("RepeatChargeNum", &old.repeat_charge_num.to_string(), &n(&|c| c.repeat_charge_num.to_string()), perm, &mut changed, false);
        text += &change_line("Frequency", old.frequency.name(), &n(&|c| c.frequency.name().to_string()), perm, &mut changed, false);
        text += &change_line("DateStart", &short_date_raw(old.date_start), &n(&|c| short_date_raw(c.date_start)), perm, &mut changed, false);
        text += &change_line("DateStop", &short_date_raw(old.date_stop), &n(&|c| short_date_raw(c.date_stop)), perm, &mut changed, false);
        if self.rc_pref("BillingUseBillingCycleDay")? == "1" {
            if let Some(op) = old_pat {
                let old_v = op.billing_cycle_day.to_string();
                let new_v = match (new_pat, new) {
                    (Some(np), Some(_)) => np.billing_cycle_day.to_string(),
                    _ => op.billing_cycle_day.to_string(),
                };
                text += &change_line("BillingCycleDay", &old_v, &new_v, perm, &mut changed, false);
            }
        }
        text += &change_line("ChargeAmt", &currency(old.charge_amt), &n(&|c| currency(c.charge_amt)), perm, &mut changed, false);
        text += &change_line("Note", &old.note, &n(&|c| c.note.clone()), perm, &mut changed, true);
        text += &change_line("IsEnabled", yes_no(old.is_enabled), &n(&|c| yes_no(c.is_enabled).to_string()), perm, &mut changed, false);
        if changed || perm == EnumPermType::RepeatChargeCreate || perm == EnumPermType::RepeatChargeDelete {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, perm, old.pat_num, &text, 0)?;
        }
        Ok(())
    }

    /// RepeatCharges.ActiveRepeatChargeExists.
    pub fn repeat_charge_active_exists(&mut self, pat_num: i64) -> Result<bool> {
        let n = self.db.rows(
            "SELECT COUNT(*) FROM repeatcharge WHERE PatNum=? AND DateStart BETWEEN '1880-01-01' AND CURDATE() AND (DateStop='0001-01-01' OR DateStop>=CURDATE())",
            (pat_num,),
        )?;
        Ok(n.first().is_some_and(|r| r[0].as_i64() != 0))
    }

    /// FillRepeatCharges: the patient's repeating charges by start date, with the billing day in the title when
    /// BillingUseBillingCycleDay is on.
    pub fn repeat_grid(&mut self, pat_num: i64) -> Result<RepeatGrid> {
        let charges = self.db.select::<RepeatCharge>("WHERE PatNum = ? ORDER BY DateStart", (pat_num,))?;
        if charges.is_empty() {
            return Ok(RepeatGrid::default());
        }
        let title = if self.rc_pref("BillingUseBillingCycleDay")? == "1" {
            let day = self.db.select_one::<Patient>(pat_num)?.map_or(0, |p| p.billing_cycle_day);
            format!("Repeat Charges - Billing Day {day}")
        } else {
            "Repeat Charges".into()
        };
        let mut rows = vec![];
        for c in &charges {
            let descript = self.rc_code(&c.proc_code)?.map(|x| x.descript).unwrap_or_default();
            let mut note = String::new();
            if !c.npi.is_empty() {
                note += &format!("NPI={} ", c.npi);
            }
            if !c.erx_account_id.is_empty() {
                note += &format!("ErxAccountId={} ", c.erx_account_id);
            }
            if !c.provider_name.is_empty() {
                note += &format!("{} ", c.provider_name);
            }
            note += &c.note;
            rows.push(vec![descript, format!("{:.2}", c.charge_amt), short_date(c.date_start), short_date(c.date_stop), if c.is_enabled { "X".into() } else { String::new() }, note]);
        }
        Ok(RepeatGrid { title, charges, rows })
    }

    fn rc_edit(&mut self, charge: RepeatCharge, is_new: bool) -> Result<RepeatEdit> {
        let pat = self.db.select_one::<Patient>(charge.pat_num)?.unwrap_or_default();
        let title = format!("Edit Repeat Charge - {}", crate::format::patient_lf(&pat));
        let descript = self.rc_code(&charge.proc_code)?.map(|x| x.descript).unwrap_or_default();
        let billing_day_visible = self.rc_pref("BillingUseBillingCycleDay")? == "1";
        // Defs.GetUnearnedDefs(isShort): the visible unearned types.
        let unearned_defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::PaySplitUnearnedType.0,))?;
        Ok(RepeatEdit { old: charge.clone(), charge, is_new, title, descript, billing_day_visible, unearned_defs })
    }

    /// The Repeating Charge button with a code picked (toolBarButRepeatCharge_Click, then the window's load): a code
    /// that needs a tooth is refused.
    pub fn repeat_charge_new(&mut self, pat_num: i64, code_num: i64) -> Result<RepeatEdit> {
        let code = self.db.select_one::<ProcedureCode>(code_num)?.unwrap_or_default();
        if code.treat_area != TreatmentArea::Mouth && code.treat_area != TreatmentArea::None {
            return fail("Procedure codes that require tooth numbers are not allowed.");
        }
        let charge = RepeatCharge { pat_num, date_start: self.today(), proc_code: code.proc_code.clone(), is_enabled: true, creates_claim: false, ..Default::default() };
        self.rc_edit(charge, true)
    }

    /// Double-clicking a row of the grid.
    pub fn repeat_charge_open(&mut self, repeat_charge_num: i64) -> Result<RepeatEdit> {
        let Some(c) = self.db.select_one::<RepeatCharge>(repeat_charge_num)? else { return fail("The repeating charge no longer exists.") };
        self.rc_edit(c, false)
    }

    /// The boxes as the window opens.
    pub fn repeat_charge_fields(&mut self, e: &RepeatEdit) -> Result<RepeatFields> {
        let c = &e.charge;
        let billing_day = if e.is_new && !self.repeat_charge_active_exists(c.pat_num)? {
            self.today().day().to_string()
        } else {
            self.db.select_one::<Patient>(c.pat_num)?.map_or(0, |p| p.billing_cycle_day).to_string()
        };
        let types: Vec<i64> = c.unearned_types.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().parse::<i64>().unwrap_or(0)).collect();
        Ok(RepeatFields {
            code: c.proc_code.clone(),
            charge_amt: format!("{:.2}", c.charge_amt),
            date_start: short_date(c.date_start),
            date_stop: short_date(c.date_stop),
            note: c.note.clone(),
            copy_note: c.copy_note_to_proc,
            creates_claim: c.creates_claim,
            is_enabled: c.is_enabled,
            use_unearned: c.use_prepay,
            unearned_all: c.unearned_types.is_empty(),
            unearned_types: types.into_iter().filter(|t| e.unearned_defs.iter().any(|d| d.def_num == *t)).collect(),
            frequency: c.frequency,
            billing_day,
            total_amount: String::new(),
            num_charges: String::new(),
        })
    }

    /// Calculate: the total over the number of charges, or the saved amount back when either is zero.
    pub fn repeat_charge_calculate(e: &RepeatEdit, f: &mut RepeatFields) {
        let (total, n) = (pin_double(&f.total_amount), pin_double(&f.num_charges));
        if total.abs() <= EPS || n.abs() <= EPS {
            f.charge_amt = format!("{:.2}", e.charge.charge_amt);
            return;
        }
        f.charge_amt = format!("{:.2}", total / n);
    }

    /// UpdateRepeatCharge: the boxes checked and put into `into`. Ok(Some(ask)) when a question must be answered first
    /// (`start_after_stop_ok` answers it).
    fn rc_apply(&mut self, e: &RepeatEdit, f: &RepeatFields, into: &mut RepeatCharge, start_after_stop_ok: bool) -> Result<Option<RepeatAsk>> {
        let day_ok = f.billing_day.trim().is_empty() || f.billing_day.trim().parse::<i64>().is_ok_and(|d| (1..=31).contains(&d));
        if !valid_double(&f.charge_amt, -100000000.0, 100000000.0) || !valid_date(&f.date_start) || !valid_date(&f.date_stop) || !day_ok {
            return fail("Please fix data entry errors first.");
        }
        if pin_double(&f.charge_amt) < 0.0 && f.creates_claim {
            return fail("Creates Claim cannot be checked while Charge Amout is less than zero.");
        }
        if f.date_start.trim().is_empty() {
            return fail("Start date cannot be left blank.");
        }
        let start = pin_date(&f.date_start);
        if start != e.charge.date_start && start < self.today() - Duration::days(3) {
            return fail("Start date cannot be more than three days in the past.  You should enter previous charges manually in the account.");
        }
        if !f.date_stop.trim().is_empty() && start > pin_date(&f.date_stop) && !start_after_stop_ok {
            return Ok(Some(RepeatAsk::StartAfterStop));
        }
        into.proc_code = f.code.clone();
        into.charge_amt = pin_double(&f.charge_amt);
        into.frequency = f.frequency;
        into.date_start = start;
        into.date_stop = pin_date(&f.date_stop);
        // The eRx boxes only show at the distributor; elsewhere they are blank and clear what was there.
        into.npi = String::new();
        into.erx_account_id = String::new();
        into.note = f.note.clone();
        into.provider_name = String::new();
        into.copy_note_to_proc = f.copy_note;
        into.is_enabled = f.is_enabled;
        into.creates_claim = f.creates_claim;
        into.use_prepay = f.use_unearned;
        into.unearned_types = if f.unearned_all { String::new() } else { f.unearned_types.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",") };
        Ok(None)
    }

    /// Save. Ok(Some(ask)): answer the question and call again.
    pub fn repeat_charge_save(&mut self, e: &mut RepeatEdit, f: &RepeatFields, start_after_stop_ok: bool) -> Result<Option<RepeatAsk>> {
        let mut c = e.charge.clone();
        if let Some(a) = self.rc_apply(e, f, &mut c, start_after_stop_ok)? {
            return Ok(Some(a));
        }
        e.charge = c;
        let pat_old = self.db.select_one::<Patient>(e.charge.pat_num)?.unwrap_or_default();
        let mut pat_new = pat_old.clone();
        if pat_new.pat_status == PatientStatus::Deleted {
            return fail("Patient has been deleted by another user.");
        }
        let use_day = self.rc_pref("BillingUseBillingCycleDay")? == "1";
        if use_day && !f.billing_day.trim().is_empty() {
            pat_new.billing_cycle_day = f.billing_day.trim().parse().unwrap_or(0);
            if pat_new.billing_cycle_day != pat_old.billing_cycle_day {
                self.db.update(&pat_new, &pat_old)?;
            }
        }
        if e.is_new {
            if !self.repeat_charge_active_exists(e.charge.pat_num)? && (f.billing_day.trim().is_empty() || f.billing_day.trim() == "0") {
                let before = self.db.select_one::<Patient>(e.charge.pat_num)?.unwrap_or_default();
                pat_new.billing_cycle_day = pin_date(&f.date_start).day() as i32;
                let mut after = before.clone();
                after.billing_cycle_day = pat_new.billing_cycle_day;
                self.db.update(&after, &before)?;
            }
            self.db.insert(&mut e.charge)?;
            let c = e.charge.clone();
            self.rc_log(&c, EnumPermType::RepeatChargeCreate, Some(&pat_old), None, None)?;
        } else {
            let (old, new) = (e.old.clone(), e.charge.clone());
            self.rc_log(&old, EnumPermType::RepeatChargeUpdate, Some(&pat_old), Some(&new), Some(&pat_new))?;
            self.db.update(&new, &old)?;
        }
        Ok(None)
    }

    /// Delete (no question, as 24.3).
    pub fn repeat_charge_delete(&mut self, e: &RepeatEdit) -> Result<()> {
        let pat = self.db.select_one::<Patient>(e.charge.pat_num)?;
        self.rc_log(&e.charge, EnumPermType::RepeatChargeDelete, pat.as_ref(), None, None)?;
        self.db.execute("DELETE FROM repeatcharge WHERE RepeatChargeNum = ?", (e.charge.repeat_charge_num,))?;
        Ok(())
    }

    /// Manual: a completed procedure for today from the boxes (not saved to the repeating charge). Returns the note
    /// the window shows afterwards. Ok(Err(ask)): answer and call again.
    pub fn repeat_charge_manual(&mut self, e: &RepeatEdit, f: &mut RepeatFields, start_after_stop_ok: bool) -> Result<Option<RepeatAsk>> {
        if !self.rc_pref("RepeatingChargesBeginDateTime")?.is_empty() {
            return fail("Repeating charges already running on another workstation, you must wait for them to finish before continuing.");
        }
        if e.charge.repeat_charge_num == 0 {
            return fail("Please click 'OK' to save the repeat charge before adding a manual charge.");
        }
        let Ok(fee) = f.charge_amt.trim().parse::<f64>() else { return fail("Invalid charge amount.") };
        let code_num = self.rc_code(&f.code)?.map_or(0, |c| c.code_num);
        let today = self.today();
        self.require_dated(EnumPermType::ProcComplCreate, today, code_num, fee)?;
        let mut manual = e.charge.clone();
        if let Some(a) = self.rc_apply(e, f, &mut manual, start_after_stop_ok)? {
            return Ok(Some(a));
        }
        self.rc_refuse_unearned(&manual)?;
        // Procedures.SetDateFirstVisit(today, 1, patient).
        let pat = self.db.select_one::<Patient>(manual.pat_num)?.unwrap_or_default();
        if pat.date_first_visit.year() <= 1880 {
            let done = self.db.rows(
                "SELECT COUNT(*) from procedurelog INNER JOIN procedurecode on procedurecode.CodeNum = procedurelog.CodeNum AND procedurecode.ProcCode NOT IN ('D9986','D9987') WHERE PatNum = ? AND ProcStatus = '2'",
                (manual.pat_num,),
            )?;
            if done.first().map_or(0, |r| r[0].as_i64()) == 0 {
                self.db.execute("UPDATE patient SET DateFirstVisit = ? WHERE PatNum = ?", (today.format("%Y-%m-%d").to_string(), manual.pat_num))?;
            }
        }
        let mut linker = self.ortho_linker(manual.pat_num)?;
        let now = today.and_hms_opt(0, 0, 0).unwrap();
        let p = self.rc_add_proc(&manual, today, now, &mut linker)?;
        if !manual.note.is_empty() {
            f.note = manual.note.clone();
        }
        // AllocateUnearned: refused above when it would allocate anything.
        let _ = p;
        self.recall_synch(manual.pat_num)?;
        self.rc_signal(InvalidType::BillingList)?;
        Ok(None)
    }

    /// The unearned money a posted charge would allocate (RepeatCharges.AllocateUnearned up to its early returns):
    /// refused, as allocating it is not built yet.
    fn rc_refuse_unearned(&mut self, c: &RepeatCharge) -> Result<()> {
        if !c.use_prepay {
            return Ok(());
        }
        let Some(pat) = self.db.select_one::<Patient>(c.pat_num)? else { return Ok(()) };
        let fam: Vec<String> = self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = ?", (pat.guarantor,))?.iter().map(|r| r[0].as_i64().to_string()).collect();
        if fam.is_empty() {
            return Ok(());
        }
        // PaySplits.GetUnearnedForPats.
        let hidden: Vec<String> = self
            .db
            .select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?
            .into_iter()
            .filter(|d| !d.item_value.is_empty())
            .map(|d| d.def_num.to_string())
            .collect();
        let hide = if hidden.is_empty() { String::new() } else { format!("AND UnearnedType NOT IN({})", hidden.join(",")) };
        let mut splits = self.db.select::<PaySplit>(&format!("WHERE PatNum IN ({}) AND UnearnedType!=0 AND ProcNum=0 {hide} ORDER BY DatePay", fam.join(",")), ())?;
        if !c.unearned_types.is_empty() {
            let types: Vec<i64> = c.unearned_types.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().parse::<i64>().unwrap_or(0)).collect();
            splits.retain(|s| types.contains(&s.unearned_type));
        }
        let total: f64 = splits.iter().map(|s| s.split_amt).sum();
        if splits.is_empty() || total <= EPS {
            return Ok(());
        }
        fail(format!(
            "The repeating charge for {} uses unearned money, and the family has unearned money to allocate. Allocating it to repeating charges is not built yet in this program; uncheck Use Unearned or allocate the money in the main dental program.",
            crate::format::patient_fl(&pat)
        ))
    }

    /// RepeatCharges.AddProcForRepeatCharge (not NewCrop): the completed procedure, inserted as Procedures.Insert does.
    fn rc_add_proc(&mut self, c: &RepeatCharge, billing_date: NaiveDate, now: NaiveDateTime, linker: &mut crate::ortho_case::OrthoLinker) -> Result<Procedure> {
        let code = self.rc_code(&c.proc_code)?.unwrap_or_default();
        let pat = self.db.select_one::<Patient>(c.pat_num)?.unwrap_or_default();
        let hidden = self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden && d.category == DefCat::ProcCodeCats) && code.code_num != 0;
        if hidden && !code.proc_code.to_lowercase().starts_with('z') {
            return fail(format!("Cannot add procedure for the current repeat charge because procedure is in a hidden category: {}", code.proc_code));
        }
        let mut p = Procedure {
            unit_qty: 1,
            icd_version: self.rc_pref("DxIcdVersion")?.trim().parse().unwrap_or(0),
            code_num: code.code_num,
            clinic_num: pat.clinic_num,
            date_entry_c: now.date(),
            pat_num: c.pat_num,
            proc_date: billing_date,
            date_tp: billing_date,
            proc_fee: c.charge_amt,
            proc_status: ProcStat::C,
            prov_num: if code.prov_num_default == 0 { pat.pri_prov } else { code.prov_num_default },
            medical_code: code.medical_code.clone(),
            base_units: code.base_units,
            repeat_charge_num: c.repeat_charge_num,
            ..Default::default()
        };
        // Procedures.SetDiagnosticCodesToDefault.
        if code.diagnostic_codes.is_empty() {
            p.diagnostic_code = self.rc_pref("ICD9DefaultForNewProcs")?;
        } else {
            let list: Vec<&str> = code.diagnostic_codes.split(',').collect();
            p.diagnostic_code = list[0].to_string();
            p.diagnostic_code2 = list.get(1).map_or(String::new(), |x| x.to_string());
            p.diagnostic_code3 = list.get(2).map_or(String::new(), |x| x.to_string());
            p.diagnostic_code4 = list.get(3).map_or(String::new(), |x| x.to_string());
        }
        // Clinics.GetPlaceService.
        p.place_service = match self.db.select_one::<Clinic>(p.clinic_num)? {
            Some(cl) => cl.default_place_service,
            None => PlaceOfService(self.rc_pref("DefaultProcedurePlaceService")?.trim().parse().unwrap_or(0)),
        };
        if c.copy_note_to_proc {
            p.billing_note = c.note.clone();
            if !c.erx_account_id.is_empty() {
                p.billing_note = format!("NPI={}  ErxAccountId={}", c.npi, c.erx_account_id);
                if !c.provider_name.is_empty() {
                    p.billing_note += &format!("\r\nProviderName={}", c.provider_name);
                }
                if !c.note.is_empty() {
                    p.billing_note += &format!("\r\n{}", c.note);
                }
            }
        }
        if self.rc_pref("EasyHidePublicHealth")? != "1" {
            p.site_num = pat.site_num;
        }
        // Procedures.Insert(isRepeatCharge, skipDiscountPlanAdjustment when it links to the ortho case).
        let skip_discount = self.ortho_should_link(linker, &p, &c.proc_code)?;
        p.sec_user_num_entry = self.user.user_num;
        self.dp_before_insert(&mut p)?;
        p.date_complete = self.today();
        self.db.insert(&mut p)?;
        if !skip_discount {
            self.dp_after_insert(&p)?;
        }
        Ok(p)
    }

    /// GetBillingDatesHelper: one to three dates a charge may post on, filtered by date only.
    pub fn rc_billing_dates(c: &RepeatCharge, date_run: NaiveDateTime, billing_cycle_day: i32, use_cycle_day: bool) -> Result<Vec<NaiveDate>> {
        let inc = match c.frequency {
            EnumRepeatChargeFrequency::Quarterly => 4,
            EnumRepeatChargeFrequency::Annually => 12,
            _ => 1,
        };
        let mut out = vec![];
        let mut d = NaiveDate::from_ymd_opt(c.date_start.year(), c.date_start.month(), 1).unwrap();
        let stop = add_months(NaiveDate::from_ymd_opt(date_run.year(), date_run.month(), 1).unwrap(), 1);
        while d < stop {
            out.push(d);
            d = add_months(d, inc);
        }
        if out.len() > 3 {
            out = out.split_off(out.len() - 3);
        }
        if out.is_empty() {
            return Ok(out);
        }
        let bcd = if use_cycle_day { billing_cycle_day } else { c.date_start.day() as i32 };
        for x in out.iter_mut() {
            let day = (days_in_month(x.year(), x.month()) as i32).min(bcd);
            if day < 1 {
                return fail("Year, Month, and Day parameters describe an un-representable DateTime.");
            }
            *x = NaiveDate::from_ymd_opt(x.year(), x.month(), day as u32).unwrap();
        }
        out.retain(|x| *x >= c.date_start);
        let floor = add_months_dt(date_run, -1) - Duration::days(20);
        out.retain(|x| x.and_hms_opt(0, 0, 0).unwrap() >= floor);
        out.retain(|x| x.and_hms_opt(0, 0, 0).unwrap() <= date_run);
        if c.frequency == EnumRepeatChargeFrequency::Monthly {
            let mut month_add = 0;
            if use_cycle_day {
                let (sd, ed) = (c.date_start.day() as i32, c.date_stop.day() as i32);
                if sd < bcd {
                    if (ed < bcd && sd < ed) || sd == ed {
                        month_add = 1;
                    }
                } else if sd > bcd && (sd <= ed || ed < bcd) {
                    month_add = 1;
                }
            }
            if !is_min(c.date_stop) {
                let last = add_months(c.date_stop, month_add);
                out.retain(|x| *x <= last);
            }
        }
        out.sort();
        Ok(out)
    }

    /// IsRepeatDateHelper: whether an existing procedure was for the possible billing date.
    pub fn rc_is_repeat_date(c: &RepeatCharge, possible: NaiveDate, existing: NaiveDate, use_cycle_day: bool, pat_cycle_day: i32) -> bool {
        if use_cycle_day {
            let prev = add_months(possible, -1);
            if pat_cycle_day != existing.day() as i32 && prev.month() == existing.month() && prev.year() == existing.year() && existing >= c.date_start {
                return months_diff(possible, existing) <= 0;
            }
            return possible.month() == existing.month() && possible.year() == existing.year();
        }
        if possible.month() != existing.month() || possible.year() != existing.year() {
            return false;
        }
        let mut new_months = 0;
        let mut d_new = c.date_start;
        let mut d_old = c.date_start;
        loop {
            if existing == d_new || existing == d_old {
                return true;
            }
            new_months += 1;
            d_new = add_months(c.date_start, new_months);
            d_old = add_months(d_old, 1);
            if d_new > existing {
                return false;
            }
        }
    }

    /// Tools > Repeating Charges' check of a run already going (CheckBeginDateTime).
    pub fn repeat_run_check(&mut self) -> Result<RunCheck> {
        let begin = self.rc_pref("RepeatingChargesBeginDateTime")?;
        if begin.is_empty() {
            return Ok(RunCheck::Go);
        }
        let started = NaiveDateTime::parse_from_str(begin.trim(), "%Y-%m-%d %H:%M:%S").ok().or_else(|| crate::format::parse_date_time(&begin)).unwrap_or(table::MIN_DATETIME);
        let now = self.db.now()?;
        if now - started < Duration::hours(24) {
            return fail("Repeating charges already running on another workstation, you must wait for them to finish before continuing.");
        }
        if self.has_permission(EnumPermType::SecurityAdmin)? {
            return Ok(RunCheck::AskRestart(format!("Repeating Charges last started on {}.  Restart repeating charges?", crate::format::date_time(started))));
        }
        fail(format!("Repeating Charges last started on {}.  Contact a user with SecurityAdmin permission to restart repeating charges.", crate::format::date_time(started)))
    }

    /// The restart answered yes: its audit entry.
    pub fn repeat_run_restart_logged(&mut self) -> Result<()> {
        let begin = self.rc_pref("RepeatingChargesBeginDateTime")?;
        let started = NaiveDateTime::parse_from_str(begin.trim(), "%Y-%m-%d %H:%M:%S").unwrap_or(table::MIN_DATETIME);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::SecurityAdmin, 0, &format!("Restarted repeating charges. Previous Repeating Charges Begin DateTime was {}.", crate::format::date_time(started)), 0)?;
        Ok(())
    }

    /// OK (after the check): aging must not be running, then the run with its audit entries. Returns the message box
    /// texts: the counts, then any error.
    pub fn repeat_run_ok(&mut self, run_aging: bool) -> Result<Vec<String>> {
        if !self.aging_allowed_to_start()? {
            return fail("Aging is currently running. The Repeating Charges tool cannot be run until Aging has finished.\r\nIf you believe Aging has finished, go to Setup, Preferences and clear the \"DateTime the currently running aging started\".");
        }
        let now = self.db.now()?;
        let r = self.repeat_charges_run(now, run_aging)?;
        let metrics = format!("{} procedures added.\r\n{} claims added.", r.procedures_added, r.claims_added);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::RepeatChargeTool, 0, &format!("Repeat Charge Tool ran.\r\n{metrics}"), 0)?;
        let mut out = vec![metrics];
        if !r.error.is_empty() {
            security_log::write(&mut self.db, &user, EnumPermType::RepeatChargeTool, 0, &format!("Repeat Charge Tool Error: {}", r.error), 0)?;
            out.push(r.error.clone());
        }
        self.rc_signal(InvalidType::BillingList)?;
        Ok(out)
    }

    /// PrefC.IsAgingAllowedToStart.
    pub(crate) fn aging_allowed_to_start(&mut self) -> Result<bool> {
        let v = self.rc_pref("AgingBeginDateTime")?;
        let Some(t) = NaiveDateTime::parse_from_str(v.trim(), "%Y-%m-%d %H:%M:%S").ok().or_else(|| crate::format::parse_date_time(&v)) else { return Ok(true) };
        if t.year() < 2 {
            return Ok(true);
        }
        Ok(chrono::Local::now().naive_local() >= t + Duration::hours(24))
    }

    /// RepeatCharges.RunRepeatingCharges (not at the distributor). The charges that would allocate unearned money are
    /// refused before anything is written.
    pub fn repeat_charges_run(&mut self, date_run: NaiveDateTime, do_aging: bool) -> Result<RepeatResult> {
        let charges = self.db.select::<RepeatCharge>("ORDER BY DateStart", ())?;
        let use_day = self.rc_pref("BillingUseBillingCycleDay")? == "1";
        // What would post, worked out first so the refusals come before anything is written.
        let plan = self.rc_plan(&charges, date_run, use_day);
        if let Ok((posts, _)) = &plan {
            for (i, dates) in posts {
                if !dates.is_empty() {
                    self.rc_refuse_unearned(&charges[*i])?;
                }
            }
        }
        self.rc_set_pref("RepeatingChargesBeginDateTime", &date_run.format("%Y-%m-%d %H:%M:%S").to_string())?;
        let mut result = RepeatResult::default();
        let r = self.rc_run_inner(&charges, plan, date_run, do_aging, &mut result);
        if let Err(e) = r {
            result.error += &format!("{}\r\n", e.0);
        }
        self.rc_set_pref("RepeatingChargesBeginDateTime", "")?;
        self.rc_set_pref("RepeatingChargesLastDateTime", &date_run.format("%Y-%m-%d %H:%M:%S").to_string())?;
        Ok(result)
    }

    /// The billing dates still to post for each charge, after the existing procedures are matched (the loop's first
    /// half), and the existing procedures left.
    #[allow(clippy::type_complexity)]
    fn rc_plan(&mut self, charges: &[RepeatCharge], date_run: NaiveDateTime, use_day: bool) -> Result<(Vec<(usize, Vec<NaiveDate>)>, ())> {
        if charges.is_empty() {
            return Ok((vec![], ()));
        }
        let mut pat_nums: Vec<i64> = vec![];
        for c in charges {
            if !pat_nums.contains(&c.pat_num) {
                pat_nums.push(c.pat_num);
            }
        }
        let largest = charges.iter().map(|c| c.frequency.0).max().unwrap_or(0);
        let from = if largest == EnumRepeatChargeFrequency::Annually.0 {
            add_months_dt(date_run, -12)
        } else if largest == EnumRepeatChargeFrequency::Quarterly.0 {
            add_months_dt(date_run, -5)
        } else {
            add_months_dt(date_run, -3)
        };
        let mut code_nums: Vec<i64> = vec![];
        let mut codes: Vec<String> = vec![];
        for c in charges {
            if !codes.contains(&c.proc_code) {
                codes.push(c.proc_code.clone());
                code_nums.push(self.rc_code(&c.proc_code)?.map_or(0, |x| x.code_num));
            }
        }
        // Procedures.GetCompletedForDateRange.
        let mut existing = self.db.select::<Procedure>(
            &format!(
                "WHERE procedurelog.ProcStatus IN({}) AND procedurelog.ProcDate>='{}' AND procedurelog.ProcDate<='{}' AND procedurelog.CodeNum IN ({}) AND procedurelog.PatNum IN ({})",
                ProcStat::C.0,
                from.format("%Y-%m-%d"),
                (date_run + Duration::days(1)).format("%Y-%m-%d"),
                code_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","),
                pat_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
            ),
            (),
        )?;
        // UpdateHistories.GetDateForVersion(16.1): when procedures started keeping their repeating charge.
        let mut started_fks = table::MIN_DATETIME;
        for r in self.db.rows("SELECT ProgramVersion,DateTimeUpdated FROM updatehistory ORDER BY DateTimeUpdated", ())? {
            let v: Vec<i64> = r[0].as_str().split('.').map(|x| x.trim().parse().unwrap_or(-1)).collect();
            let key = (v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0));
            if key >= (16, 1) {
                started_fks = r[1].as_date_time();
                break;
            }
        }
        let pats: HashMap<i64, Patient> = self.db.select::<Patient>(&format!("WHERE PatNum IN ({})", pat_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")), ())?.into_iter().map(|p| (p.pat_num, p)).collect();
        let mut out = vec![];
        for (ci, c) in charges.iter().enumerate() {
            if !c.is_enabled || (!is_min(c.date_stop) && add_months(c.date_stop, 3).and_hms_opt(0, 0, 0).unwrap() < date_run) {
                continue;
            }
            let pat_day = pats.get(&c.pat_num).map_or(0, |p| p.billing_cycle_day);
            let mut dates = Self::rc_billing_dates(c, date_run, pat_day, use_day)?;
            let code_num = self.rc_code(&c.proc_code)?.map_or(0, |x| x.code_num);
            let mut i = dates.len();
            while i > 0 {
                i -= 1;
                let bd = dates[i];
                let mut j = existing.len();
                while j > 0 {
                    j -= 1;
                    let p = &existing[j];
                    let old_logic = (p.proc_date.and_hms_opt(0, 0, 0).unwrap() < started_fks || started_fks.year() < 1880)
                        && p.pat_num == c.pat_num
                        && p.code_num == code_num
                        && Self::rc_is_repeat_date(c, bd, p.proc_date, use_day, pat_day)
                        && (p.proc_fee - c.charge_amt).abs() <= EPS;
                    if (p.repeat_charge_num == c.repeat_charge_num && Self::rc_is_repeat_date(c, bd, p.proc_date, use_day, pat_day)) || old_logic {
                        dates.remove(i);
                        existing.remove(j);
                        break;
                    }
                }
            }
            out.push((ci, dates));
        }
        Ok((out, ()))
    }

    #[allow(clippy::type_complexity)]
    fn rc_run_inner(&mut self, charges: &[RepeatCharge], plan: Result<(Vec<(usize, Vec<NaiveDate>)>, ())>, date_run: NaiveDateTime, do_aging: bool, result: &mut RepeatResult) -> Result<()> {
        if charges.is_empty() {
            return Ok(());
        }
        let (posts, _) = plan?;
        let mut invalid_codes: Vec<String> = vec![];
        let mut added_pats: Vec<i64> = vec![];
        let mut linkers: HashMap<i64, crate::ortho_case::OrthoLinker> = HashMap::new();
        for (ci, dates) in posts {
            let c = charges[ci].clone();
            if !linkers.contains_key(&c.pat_num) {
                let l = self.ortho_linker(c.pat_num)?;
                linkers.insert(c.pat_num, l);
            }
            for bd in dates {
                let mut linker = linkers.remove(&c.pat_num).unwrap_or_default();
                let added = self.rc_add_proc(&c, bd, date_run, &mut linker);
                let mut p = match added {
                    Ok(p) => p,
                    Err(_) => {
                        linkers.insert(c.pat_num, linker);
                        if !invalid_codes.contains(&c.proc_code) {
                            invalid_codes.push(c.proc_code.clone());
                        }
                        continue;
                    }
                };
                self.ortho_link_if_needed(&mut linker, &mut p, true)?;
                linkers.insert(c.pat_num, linker);
                let claims = self.rc_claims(&c, &p)?;
                result.procedures_added += 1;
                result.claims_added += claims;
                if !added_pats.contains(&p.pat_num) {
                    added_pats.push(p.pat_num);
                }
            }
        }
        if !invalid_codes.is_empty() {
            result.error += &format!("One or more procedures were skipped due to the procedures being in a hidden category: {}\r\n", invalid_codes.join(", "));
        }
        if do_aging && !added_pats.is_empty() {
            // Patients.GetGuarantorsForPatNums.
            let guars: Vec<i64> = self
                .db
                .rows(&format!("SELECT DISTINCT Guarantor FROM patient WHERE PatNum IN ({})", added_pats.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")), ())?
                .iter()
                .map(|r| r[0].as_i64())
                .collect();
            if guars.len() > 1 {
                if !self.aging_allowed_to_start()? {
                    let began = self.rc_pref("AgingBeginDateTime")?;
                    let began = NaiveDateTime::parse_from_str(began.trim(), "%Y-%m-%d %H:%M:%S").map(crate::format::date_time).unwrap_or(began);
                    result.error += &format!("Aging failed to run for patients who had repeat charges added to their account. This is due to the currently running aging calculations which began on {began}.  If you believe the current aging process has finished, a user with SecurityAdmin permission can manually clear the date and time by going to Setup | Preferences | Account - General and pressing the 'Clear' button.  You will need to run aging manually once the current aging process has finished or date and time is cleared.\r\n");
                } else {
                    let now = self.db.now()?;
                    self.rc_set_pref("AgingBeginDateTime", &now.format("%Y-%m-%d %H:%M:%S").to_string())?;
                    self.rc_signal(InvalidType::Prefs)?;
                    let r = self.compute_aging_guars(&guars, date_run.date());
                    self.rc_set_pref("AgingBeginDateTime", "")?;
                    self.rc_signal(InvalidType::Prefs)?;
                    r?;
                }
            } else {
                self.compute_aging_guars(&guars, date_run.date())?;
            }
        }
        Ok(())
    }

    /// The claims part of the loop: the plan whose "do not bill" setting decides, then AddClaimsHelper. Returns how
    /// many claims were made.
    fn rc_claims(&mut self, c: &RepeatCharge, p: &Procedure) -> Result<usize> {
        if !c.creates_claim {
            return Ok(0);
        }
        let data = self.ins_data(c.pat_num)?;
        let code = self.rc_code(&c.proc_code)?.unwrap_or_default();
        let med = crate::claims::medical_ordinal(&data);
        let ordinal = if data.pat_plans.len() == 1 && med > 0 { med } else { crate::claims::dental_ordinal(crate::claims::ClaimKind::Primary, &data) };
        let sub_num = data.pat_plans.iter().find(|x| x.ordinal as i64 == ordinal).map_or(0, |x| x.ins_sub_num);
        let plan_num = data.subs.iter().find(|s| s.ins_sub_num == sub_num).map_or(0, |s| s.plan_num);
        let plan = data.plans.iter().find(|x| x.plan_num == plan_num).cloned();
        if data.no_bill_ins(&code, plan.as_ref()) {
            return Ok(0);
        }
        self.rc_add_claims(p, &data)
    }

    /// AddClaimsHelper: the estimates, the primary (or medical) claim, then a held secondary claim.
    fn rc_add_claims(&mut self, p: &Procedure, data: &crate::estimates::InsData) -> Result<usize> {
        if data.pat_plans.is_empty() {
            return Ok(0);
        }
        let saved = self.db.select_one::<Procedure>(p.proc_num)?.unwrap_or_else(|| p.clone());
        let mut cps = vec![];
        self.compute_estimates(&saved, &mut cps, true, data, None, true)?;
        let med = crate::claims::medical_ordinal(data);
        let kind = if data.pat_plans.len() == 1 && med > 0 { "Med" } else { "P" };
        let mut made = 0;
        let Some(claim_num) = self.rc_create_claim(kind, &saved, data)? else { return Ok(0) };
        made += 1;
        let fresh = self.ins_data(p.pat_num)?;
        self.claim_calculate_and_update(claim_num, &fresh)?;
        if crate::claims::dental_ordinal(crate::claims::ClaimKind::Secondary, data) > 0 {
            let Some(sec) = self.rc_create_claim("S", &saved, data)? else { return Ok(made) };
            made += 1;
            self.db.execute("UPDATE claim SET ClaimStatus='H' WHERE ClaimNum=?", (sec,))?;
            let fresh = self.ins_data(p.pat_num)?;
            self.claim_calculate_and_update(sec, &fresh)?;
        }
        Ok(made)
    }

    /// Claims.CreateClaimForRepeatCharge: the claim for one procedure on the plan of the kind given.
    fn rc_create_claim(&mut self, kind: &str, p: &Procedure, data: &crate::estimates::InsData) -> Result<Option<i64>> {
        use crate::claims::{dental_ordinal, medical_ordinal, ClaimKind};
        let ord_pri = dental_ordinal(ClaimKind::Primary, data);
        let ord_sec = dental_ordinal(ClaimKind::Secondary, data);
        let ordinal = match kind {
            "P" => ord_pri,
            "S" => ord_sec,
            _ => medical_ordinal(data),
        };
        let sub_of = |ord: i64| data.pat_plans.iter().find(|x| x.ordinal as i64 == ord).map_or(0, |x| x.ins_sub_num);
        let relat_of = |ord: i64| data.pat_plans.iter().find(|x| x.ordinal as i64 == ord).map_or(Relat::Self_, |x| x.relationship);
        let sub = data.subs.iter().find(|s| s.ins_sub_num == sub_of(ordinal)).cloned().unwrap_or_default();
        let plan = data.plans.iter().find(|x| x.plan_num == sub.plan_num).cloned().unwrap_or_default();
        let cap = plan.plan_type == "c";
        let all = self.db.select::<ClaimProc>("WHERE PatNum = ?", (p.pat_num,))?;
        // Procedures.GetClaimProcEstimate, else ClaimProcs.CreateEst.
        let found = all.iter().find(|x| {
            x.proc_num == p.proc_num && !x.no_bill_ins && x.plan_num == plan.plan_num && x.ins_sub_num == sub.ins_sub_num && x.status == if cap { ClaimProcStatus::CapComplete } else { ClaimProcStatus::Estimate }
        });
        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
        let mut cp = match found {
            Some(x) => x.clone(),
            None => {
                let mut x = ClaimProc {
                    proc_num: p.proc_num,
                    pat_num: p.pat_num,
                    prov_num: p.prov_num,
                    status: if cap { if p.proc_status == ProcStat::C { ClaimProcStatus::CapComplete } else { ClaimProcStatus::CapEstimate } } else { ClaimProcStatus::Estimate },
                    plan_num: plan.plan_num,
                    ins_sub_num: sub.ins_sub_num,
                    allowed_override: -1.0,
                    percentage: -1,
                    percent_override: -1,
                    copay_amt: -1.0,
                    no_bill_ins: data.no_bill_ins(&code, Some(&plan)),
                    paid_other_ins: -1.0,
                    ded_est: -1.0,
                    ded_est_override: -1.0,
                    ins_est_total_override: -1.0,
                    copay_override: -1.0,
                    paid_other_ins_override: -1.0,
                    write_off_est: -1.0,
                    write_off_est_override: -1.0,
                    clinic_num: p.clinic_num,
                    date_cp: p.proc_date,
                    proc_date: p.proc_date,
                    ..Default::default()
                };
                self.cp_insert(&mut x)?;
                x
            }
        };
        let today = self.today();
        let mut claim = Claim {
            pat_num: p.pat_num,
            date_service: p.proc_date,
            clinic_num: p.clinic_num,
            place_service: p.place_service,
            claim_status: "W".into(),
            date_sent: today,
            date_sent_orig: table::MIN_DATE,
            plan_num: plan.plan_num,
            ins_sub_num: sub.ins_sub_num,
            ..Default::default()
        };
        match kind {
            "P" => {
                claim.pat_relat = relat_of(ord_pri);
                claim.claim_type = "P".into();
                claim.ins_sub_num2 = sub_of(ord_sec);
                let sub2 = data.subs.iter().find(|s| s.ins_sub_num == claim.ins_sub_num2).cloned().unwrap_or_default();
                let plan2_medical = sub2.plan_num > 0 && self.db.select_one::<InsPlan>(sub2.plan_num)?.is_some_and(|x| x.is_medical);
                if plan2_medical {
                    claim.plan_num2 = 0;
                    claim.pat_relat2 = Relat::Self_;
                } else {
                    claim.plan_num2 = sub2.plan_num;
                    claim.pat_relat2 = relat_of(ord_sec);
                }
            }
            "S" => {
                claim.pat_relat = relat_of(ord_sec);
                claim.claim_type = "S".into();
                claim.ins_sub_num2 = sub_of(ord_pri);
                claim.plan_num2 = data.subs.iter().find(|s| s.ins_sub_num == claim.ins_sub_num2).map_or(0, |s| s.plan_num);
                claim.pat_relat2 = relat_of(ord_pri);
            }
            _ => {
                claim.pat_relat = data.pat_plans.iter().find(|x| x.ins_sub_num == sub.ins_sub_num).map_or(Relat::Self_, |x| x.relationship);
                claim.claim_type = "Other".into();
                claim.med_type = if self.rc_pref("ClaimMedTypeIsInstWhenInsPlanIsMedical")? == "1" { EnumClaimMedType::Institutional } else { EnumClaimMedType::Medical };
            }
        }
        if cap {
            claim.claim_type = "Cap".into();
        }
        let pat = data.patient.clone();
        let provs: HashMap<i64, Provider> = self.db.select::<Provider>("", ())?.into_iter().map(|x| (x.prov_num, x)).collect();
        claim.prov_treat = p.prov_num;
        if provs.get(&p.prov_num).is_some_and(|x| x.is_secondary) {
            claim.prov_treat = pat.pri_prov;
        }
        claim.is_prosthesis = "N".into();
        // Providers.GetBillingProvNum.
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let default_prov: i64 = self.rc_pref("PracticeDefaultProv")?.trim().parse().unwrap_or(0);
        claim.prov_bill = if claim.clinic_num == 0 || !clinics_on {
            match self.rc_pref("InsBillingProv")?.trim().parse::<i64>().unwrap_or(0) {
                0 => default_prov,
                -1 => claim.prov_treat,
                n => n,
            }
        } else {
            match self.db.select_one::<Clinic>(claim.clinic_num)?.map_or(0, |x| x.ins_billing_prov) {
                0 => default_prov,
                -1 => claim.prov_treat,
                n => n,
            }
        };
        if let Some(x) = provs.get(&claim.prov_treat) {
            if x.prov_num_billing_override != 0 {
                claim.prov_bill = x.prov_num_billing_override;
            }
        }
        claim.employ_related = YN::No;
        claim.claim_form = plan.claim_form_num;
        claim.attached_flags = "Mail".into();
        claim.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut claim)?;
        let old = self.db.select_one::<Claim>(claim.claim_num)?.unwrap_or_default();
        let mut claim = old.clone();
        claim.claim_identifier = format!("{}{}", crate::claims::replace_patient(&self.rc_pref("ClaimIdPrefix")?, &pat), claim.claim_num);
        self.db.update(&claim, &old)?;
        let old_cp = cp.clone();
        cp.claim_num = claim.claim_num;
        cp.status = if cap { ClaimProcStatus::CapClaim } else { ClaimProcStatus::NotReceived };
        cp.code_sent = if plan.use_alt_code && !code.alternate_code1.is_empty() {
            code.alternate_code1.clone()
        } else if plan.is_medical && !p.medical_code.is_empty() {
            p.medical_code.clone()
        } else {
            let mut s = code.proc_code.clone();
            if s.len() > 5 && s.starts_with('D') {
                s.truncate(5);
            }
            s
        };
        cp.line_number = 1;
        self.cp_update(&mut cp, &old_cp, false)?;
        Ok(Some(claim.claim_num))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(start: &str, stop: &str, f: EnumRepeatChargeFrequency) -> RepeatCharge {
        let d = |s: &str| if s.is_empty() { table::MIN_DATE } else { NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap() };
        RepeatCharge { date_start: d(start), date_stop: d(stop), frequency: f, ..Default::default() }
    }

    #[test]
    fn billing_dates() {
        let run = NaiveDateTime::parse_from_str("2026-12-26 10:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
        let v = Session::rc_billing_dates(&rc("2026-10-31", "", EnumRepeatChargeFrequency::Monthly), run, 0, false).unwrap();
        let s: Vec<String> = v.iter().map(|d| d.to_string()).collect();
        // 11/30 and 12/26 is not reached for 12/31; 10/31 is older than a month and 20 days.
        assert_eq!(s, vec!["2026-11-30"]);
        let v = Session::rc_billing_dates(&rc("2026-11-06", "", EnumRepeatChargeFrequency::Monthly), run, 0, false).unwrap();
        // 11/6 at midnight is before 11/6 at the run's time, so only 12/6 is left.
        assert_eq!(v.iter().map(|d| d.to_string()).collect::<Vec<_>>(), vec!["2026-12-06"]);
        assert_eq!(months_diff(NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(), NaiveDate::from_ymd_opt(2026, 11, 20).unwrap()), 0);
        assert_eq!(months_diff(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(), NaiveDate::from_ymd_opt(2026, 11, 20).unwrap()), 1);
    }
}
