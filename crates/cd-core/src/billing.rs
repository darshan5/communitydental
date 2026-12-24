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
}

/// A guarantor (or patient) the list found (PatAging).
#[derive(Clone, Debug, Default)]
struct PatAging {
    pat_num: i64,
    clinic_num: i64,
    billing_type: i64,
    bal_total: f64,
    ins_est: f64,
}

#[derive(Clone, Debug, Default)]
struct AgingInfo {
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
        if self.db.pref("EasyNoClinics")?.as_deref() == Some("0") {
            return fail("Billing with clinics is not built yet in this program.");
        }
        Ok(())
    }

    /// FormBillingOptions_Load: the lists, the saved filters (SetFiltersForClinicNums), then SetDefaults.
    pub fn billing_options_open(&mut self) -> Result<(BillingOptions, BillingLists)> {
        self.billing_checks()?;
        let today = self.today();
        let lists = self.billing_lists()?;
        let types: Vec<i64> = self
            .pref_str("BillingSelectBillingTypes")?
            .split(',')
            .filter_map(|x| x.trim().parse::<i64>().ok())
            .filter(|n| lists.bill_types.iter().any(|d| d.def_num == *n))
            .collect();
        let codes = self.pref_str("BillingSelectInsFilingCodes")?;
        let codes: Vec<&str> = codes.split(',').filter(|x| !x.is_empty()).collect();
        let filing_codes = if codes.is_empty() {
            FilingChoice::None
        } else if codes.contains(&"-1") {
            FilingChoice::All
        } else {
            FilingChoice::Some(codes.iter().filter_map(|x| x.parse().ok()).filter(|n| lists.filing_codes.iter().any(|c| c.0 == *n)).collect())
        };
        let age = match self.pref_str("BillingAgeOfAccount")?.as_str() {
            "30" => 1,
            "60" => 2,
            "90" => 3,
            _ => 0,
        };
        let pending = self.pref_bool("BillingExcludeInsPending")?;
        let o = BillingOptions {
            last_statement: short_date_raw(crate::pay_plans::add_months_pub(today, -1)),
            include_changed: self.pref_bool("BillingIncludeChanged")?,
            bill_types: types,
            filing_codes,
            age,
            bad_address: self.pref_bool("BillingExcludeBadAddresses")?,
            exclude_inactive: self.pref_bool("BillingExcludeInactive")?,
            show_negative: !self.pref_bool("BillingExcludeNegative")?,
            exclude_ins_pending: pending,
            days_ins_pending: if pending { self.pref_str("BillingDaysExcludeInsPending")?.trim().parse::<i32>().unwrap_or(0).to_string() } else { "0".into() },
            exclude_if_procs: self.pref_bool("BillingExcludeIfUnsentProcs")?,
            exclude_less_than: self.pref_str("BillingExcludeLessThan")?,
            ignore_in_person: self.pref_bool("BillingIgnoreInPerson")?,
            show_since_zero: self.pref_bool("BillingShowTransSinceBalZero")?,
            date_start: short_date_raw(today - Duration::days(self.pref_str("BillingDefaultsLastDays")?.trim().parse::<i64>().unwrap_or(0))),
            date_end: short_date_raw(today),
            intermingled: self.pref_bool("BillingDefaultsIntermingle")?,
            single_patient: self.pref_bool("BillingDefaultsSinglePatient")?,
            super_fam: false,
            note: self.pref_str("BillingDefaultsNote")?,
        };
        Ok((o, lists))
    }

    fn billing_lists(&mut self) -> Result<BillingLists> {
        let bill_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?;
        let filing_codes = self.db.rows("SELECT InsFilingCodeNum,Descript FROM insfilingcode ORDER BY ItemOrder", ())?.iter().map(|r| (r[0].as_i64(), r[1].as_str())).collect();
        let mut dunnings = self.db.select::<Dunning>("", ())?;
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
        Ok(BillingLists { bill_types, filing_codes, dunnings, dunning_rows, show_super_fam: self.pref_bool("ShowFeatureSuperfamilies")? })
    }

    fn set_pref(&mut self, name: &str, value: &str) -> Result<()> {
        self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value.to_string(), name.to_string()))?;
        Ok(())
    }

    /// Save As Default (no clinics): the filters become the office's defaults.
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
            ("BillingSelectInsFilingCodes", codes),
        ] {
            self.set_pref(n, &v)?;
        }
        Ok(())
    }

    /// BillingL.RunAgingEnterprise: aging for every family once a day, with the lock preference and the entries.
    fn run_aging_enterprise(&mut self, source: &str) -> Result<()> {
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
    fn compute_aging_all(&mut self, as_of: NaiveDate) -> Result<()> {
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

    /// AgingData.GetAgingData (no clinics): what the filters and the dunning messages need per guarantor.
    fn aging_data(&mut self, o: &BillingOptions) -> Result<HashMap<i64, AgingInfo>> {
        let mut m: HashMap<i64, AgingInfo> = HashMap::new();
        let gp = if o.single_patient { "patient" } else { "guar" };
        let days = o.days_ins_pending.trim().parse::<i64>().unwrap_or(0);
        if o.include_changed || o.exclude_if_procs {
            let mut c = format!("SELECT {gp}.PatNum,MAX(procedurelog.ProcDate) MaxProcDate");
            if o.exclude_if_procs {
                c += ",MAX(CASE WHEN insplan.IsMedical=1 THEN 0 ELSE COALESCE(claimproc.ProcNum,0) END)>0 HasUnsentProcs";
            }
            c += " FROM patient INNER JOIN patient guar ON guar.PatNum=patient.Guarantor INNER JOIN procedurelog ON procedurelog.PatNum = patient.PatNum ";
            if o.exclude_if_procs {
                c += "LEFT JOIN claimproc ON claimproc.ProcNum = procedurelog.ProcNum AND claimproc.NoBillIns=0 AND claimproc.Status = 6 AND procedurelog.ProcDate > CURDATE()-INTERVAL 6 MONTH LEFT JOIN insplan ON insplan.PlanNum=claimproc.PlanNum ";
            }
            c += &format!("WHERE procedurelog.ProcFee > 0 AND procedurelog.ProcStatus = 2 GROUP BY {gp}.PatNum ORDER BY NULL");
            for r in self.db.rows(&c, ())? {
                let e = m.entry(r[0].as_i64()).or_default();
                if o.include_changed {
                    e.max_proc = dv(&r[1]);
                }
                if o.exclude_if_procs {
                    e.has_unsent_procs = r[2].as_i64() != 0;
                }
            }
        }
        if o.include_changed {
            for r in self.db.rows(
                &format!("SELECT {gp}.PatNum,MAX(claimproc.DateCP) FROM claimproc INNER JOIN patient ON patient.PatNum = claimproc.PatNum INNER JOIN patient guar ON guar.PatNum=patient.Guarantor WHERE claimproc.InsPayAmt > 0 GROUP BY {gp}.PatNum"),
                (),
            )? {
                m.entry(r[0].as_i64()).or_default().max_claim = dv(&r[1]);
            }
            let adv = self.pref_str("PayPlansBillInAdvanceDays")?.trim().parse::<f64>().unwrap_or(0.0) as i64;
            let until = self.today() + Duration::days(adv);
            for r in self.db.rows(
                &format!(
                    "SELECT {gp}.PatNum,MAX(payplancharge.ChargeDate),MAX(payplancharge.SecDateTEntry) FROM payplancharge INNER JOIN patient ON patient.PatNum = payplancharge.PatNum \
                     INNER JOIN patient guar ON guar.PatNum=patient.Guarantor INNER JOIN payplan ON payplan.PayPlanNum = payplancharge.PayPlanNum AND payplan.PlanNum = 0 \
                     WHERE payplancharge.Principal + payplancharge.Interest>0 AND payplancharge.ChargeType = 0 AND payplancharge.ChargeDate <= {} GROUP BY {gp}.PatNum",
                    d(until)
                ),
                (),
            )? {
                let e = m.entry(r[0].as_i64()).or_default();
                e.max_ppc = dv(&r[1]);
                e.max_ppc_entry = dv(&r[2]);
            }
        }
        if o.exclude_ins_pending {
            let sent = if days > 0 { format!("AND claim.DateSent>CURDATE() - INTERVAL {days} DAY") } else { String::new() };
            for r in self.db.rows(
                &format!(
                    "SELECT {gp}.PatNum FROM claim INNER JOIN patient ON patient.PatNum=claim.PatNum INNER JOIN patient guar ON guar.PatNum=patient.Guarantor \
                     WHERE claim.ClaimStatus IN ('U','H','W','S','I') AND claim.ClaimType IN ('P','S','Other') {sent} GROUP BY {gp}.PatNum"
                ),
                (),
            )? {
                m.entry(r[0].as_i64()).or_default().has_pending_ins = true;
            }
        }
        for (pat, began, zero) in self.date_balance_began(None)? {
            let e = m.entry(pat).or_default();
            e.date_bal_began = began;
            e.date_bal_zero = zero;
        }
        Ok(m)
    }

    /// Ledgers.GetDateBalanceBegan (not super bills, no clinics): for each guarantor with a balance (or the ones given),
    /// the first date of the current balance and the first date after it was last zero.
    pub(crate) fn date_balance_began(&mut self, guarantors: Option<Vec<i64>>) -> Result<Vec<(i64, Option<NaiveDate>, Option<NaiveDate>)>> {
        let (guars, pat_str) = match guarantors {
            None => (
                self.db.rows("SELECT PatNum FROM patient WHERE (Bal_0_30 + Bal_31_60 + Bal_61_90 + BalOver90 - InsEst > '0.005' AND PatNum=Guarantor) ORDER BY LName,FName", ())?.iter().map(|r| r[0].as_i64()).collect::<Vec<_>>(),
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
                 INNER JOIN patient ON patient.PatNum=RawPatTrans.PatNum GROUP BY patient.Guarantor,RawPatTrans.TranDate ORDER BY patient.Guarantor,RawPatTrans.TranDate"
            ),
            (),
        )?;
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
            let Some(v) = bals.get(&g) else {
                out.push((g, None, None));
                continue;
            };
            let began = v.iter().filter(|x| x.1 > 0.005).map(|x| x.0).min();
            let last_zero = v.iter().filter(|x| x.2 <= 0.005).map(|x| x.0).max().unwrap_or_else(min_date);
            let zero = v.iter().filter(|x| x.0 > last_zero).map(|x| x.0).min();
            let keep = |x: Option<NaiveDate>| x.filter(|d| *d > min_date());
            out.push((g, keep(began), keep(zero)));
        }
        Ok(out)
    }

    /// Patients.GetAgingList (no clinics, not super statements, not finance billing).
    fn aging_list(&mut self, o: &BillingOptions, data: &HashMap<i64, AgingInfo>, last_statement: NaiveDate) -> Result<Vec<PatAging>> {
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
        let mut out = vec![];
        for r in self.db.rows(&sql, ())? {
            let pat = r[0].as_i64();
            let last = dv(&r[16]).unwrap_or_else(min_date);
            let info = data.get(&pat);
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
            if last >= (last_statement + Duration::days(1)).max(max_date) || pending || unsent {
                continue;
            }
            out.push(PatAging { pat_num: pat, clinic_num: r[5].as_i64(), billing_type: r[8].as_i64(), bal_total: r[13].as_f64(), ins_est: r[14].as_f64() });
        }
        Ok(out)
    }

    /// Create List: aging run, the list, then a statement for each with its dunning message. Returns how many were
    /// made (0: "List of created bills is empty." and the window stays open).
    pub fn billing_create(&mut self, o: &BillingOptions) -> Result<usize> {
        self.billing_checks()?;
        if !valid_double(&o.exclude_less_than) || !valid_date(&o.last_statement) || !valid_date(&o.date_start) || !valid_date(&o.date_end) {
            return fail("Please fix data entry errors first.");
        }
        if o.super_fam {
            return fail("Super family statements are not built yet in this program.");
        }
        let body = self.pref_str("BillingEmailBodyText")?.to_lowercase();
        if ["[statementurl]", "[statementshorturl]", "[msgtopay]"].iter().any(|t| body.contains(t)) {
            return fail("Statement links for the patient portal are not built yet in this program (the billing e-mail text uses one).");
        }
        self.run_aging_enterprise("FormBillingOptions")?;
        let data = self.aging_data(o)?;
        let today = self.today();
        let last_statement = if o.last_statement.trim().is_empty() { today } else { parse_short_date(&o.last_statement).unwrap() };
        let list = self.aging_list(o, &data, last_statement)?;
        if list.is_empty() {
            return Ok(0);
        }
        let from = parse_short_date(&o.date_start).unwrap_or_else(min_date);
        let to = if o.date_end.trim().is_empty() { today } else { parse_short_date(&o.date_end).unwrap() };
        let electronic = self.pref_str("BillingUseElectronic")?.trim() != "0" && !self.pref_str("BillingUseElectronic")?.trim().is_empty();
        let types = self.db.select::<Def>("WHERE Category = ?", (DefCat::BillingTypes.0,))?;
        let dunnings = self.billing_lists()?.dunnings;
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
        Ok(made)
    }

    /// Statements.GetBilling: the billing list (unsent or sent, by billing type or name, statement dates).
    pub fn billing_list(&mut self, sent: bool, by_name: bool, from: &str, to: &str) -> Result<Vec<BillRow>> {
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
        c += "GROUP BY guar.BalTotal,patient.BillingType,patient.FName,guar.InsEst,statement.IsSent,patient.LName,patient.MiddleI,statement.Mode_,guar.PayPlanDue,patient.Preferred,statement.PatNum,statement.StatementNum,statement.SuperFamily ";
        c += if by_name { "ORDER BY patient.LName,patient.FName,statement.StatementNum" } else { "ORDER BY definition.ItemOrder,patient.LName,patient.FName,patient.MiddleI,guar.PayPlanDue,statement.StatementNum" };
        let types = self.db.select::<Def>("WHERE Category = ?", (DefCat::BillingTypes.0,))?;
        let dont_subtract = self.pref_bool("BalancesDontSubtractIns")?;
        let mut out = vec![];
        for r in self.db.rows(&c, ())? {
            if r[13].as_i64() != 0 {
                return fail("Super family statements are not built yet in this program.");
            }
            let (bal, ins, pp) = (r[0].as_f64(), r[3].as_f64(), r[9].as_f64());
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
        if st.iter().any(|s| s.is_invoice || s.statement_type == "LimitedStatement" || s.limited_custom_family.0 != 0 || s.super_family != 0) {
            return fail("Invoices, limited and super family statements are not built yet in this program.");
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

    /// Sent unchecked on a sent statement (after "Warning.  This will immediately delete the archived copy of the
    /// statement.  Continue anyway?").
    pub fn statement_unsend(&mut self, e: &mut StatementEdit) -> Result<()> {
        if e.statements.len() == 1 && e.statements[0].doc_num != 0 {
            return fail("Deleting a statement's archived copy is not built yet in this program.");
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
            return fail("Deleting a statement's archived copy is not built yet in this program.");
        }
        let nums: Vec<i64> = e.statements.iter().map(|s| s.statement_num).collect();
        self.delete_statements(&nums)?;
        self.billing_signal()
    }

    /// Closed without saving: the others are told to refresh.
    pub fn statement_cancel(&mut self) -> Result<()> {
        self.billing_signal()
    }

    /// The Manage Billing button: Billing permission; true when unsent statements exist (the list opens straight
    /// away), false for the options window. Its audit entry either way.
    pub fn billing_open(&mut self) -> Result<bool> {
        self.require(EnumPermType::Billing)?;
        self.billing_checks()?;
        let unsent = self.db.rows("SELECT COUNT(*) FROM statement WHERE IsSent=0", ())?[0][0].as_i64() != 0;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Billing, 0, "", 0)?;
        Ok(unsent)
    }
}

