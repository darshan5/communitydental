//! The Account module's data (AccountModules.GetAll and GetAccount for the module, not statements): the family's aging,
//! the ledger rows (insurance payments, procedures, adjustments, patient payments, claims, statements, payment plans)
//! sorted as 24.3 sorts them, running balances, the balance forward for a date range, and each patient's balance.
use crate::format::{compare_codes, currency, round_money, short_date};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use std::cmp::Ordering;
use std::collections::HashMap;

/// One ledger row (a row of 24.3's "account" table).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountRow {
    pub adj_num: i64,
    pub abbr_desc: String,
    pub balance: String,
    pub balance_d: f64,
    pub charges: String,
    pub charges_d: f64,
    pub claim_num: i64,
    /// "1" for an insurance payment row (24.3's ClaimPaymentNum column is used as a flag).
    pub claim_payment: bool,
    pub clinic: String,
    pub clinic_num: i64,
    pub color: i32,
    pub credits: String,
    pub credits_d: f64,
    pub date: String,
    pub date_time: NaiveDateTime,
    pub description: String,
    pub invoice_num: String,
    pub is_transfer: bool,
    pub patient: String,
    pub pat_num: i64,
    pub payments_on_obj: String,
    pub pay_num: i64,
    pub pay_plan_num: i64,
    pub pay_plan_charge_num: i64,
    pub proc_code: String,
    pub proc_num: i64,
    pub proc_num_lab: i64,
    pub procs_on_obj: String,
    pub adjusts_on_obj: String,
    pub prov: String,
    pub signed: String,
    pub statement_num: i64,
    pub tooth_num: String,
    pub tooth_range: String,
    pub tth: String,
    pub super_family: i64,
}

/// A row of the family balances grid (the "patient" table).
#[derive(Clone, Debug, PartialEq)]
pub struct PatientBalance {
    pub name: String,
    pub balance: f64,
    pub pat_num: i64,
}

#[derive(Clone, Debug)]
pub struct AccountData {
    pub family: Vec<Patient>,
    pub rows: Vec<AccountRow>,
    pub patients: Vec<PatientBalance>,
}

/// ToString("n"): 1,234.56, negative -1,234.56.
pub fn n2(x: f64) -> String {
    let c = currency(x.abs());
    let body = c.trim_start_matches('$');
    if round_money(x) < 0.0 && round_money(x) != 0.0 { format!("-{body}") } else { body.to_string() }
}

/// ToString("f"): 1234.56.
pub fn f2(x: f64) -> String {
    let v = round_money(x);
    if v == 0.0 {
        return "0.00".into();
    }
    format!("{v:.2}")
}

fn midnight(d: NaiveDate) -> NaiveDateTime {
    d.and_time(NaiveTime::MIN)
}

/// The account date format (Lans.GetShortDateTimeFormat for en-US): MM/dd/yyyy.
pub(crate) fn date_text(d: NaiveDateTime) -> String {
    d.format("%m/%d/%Y").to_string()
}

/// What differs between the module's ledger and a statement's (GetAccount's flags).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Opts {
    /// isForStatementPrinting / isStatement.
    pub statement: bool,
    /// showProcBreakdown: the procedure's insurance and patient portion lines.
    pub proc_breakdown: bool,
    /// An adjustment's "Pat Paid" line (the module's detail box; StatementShowProcBreakdown for statements).
    pub adj_pat_paid: bool,
    pub adj_notes: bool,
    pub pay_notes: bool,
    /// The statement being made, left out of the ledger's statement rows.
    pub exclude_statement: i64,
    /// doShowHiddenPaySplits (receipts): splits of hidden unearned types are shown too.
    pub show_hidden_splits: bool,
    /// isInvoice: only the procedures, adjustments and payment plan charges attached to the statement (StatementNum).
    pub invoice: bool,
    /// StatementType LimitedStatement: only the rows in the statement's links (Ctx.lim).
    pub limited: bool,
    /// The statement's number (statementNum), for invoices.
    pub statement_num: i64,
    /// doIncludePatLName: procedure, adjustment and insurance rows name the patient last name first.
    pub lname: bool,
}

/// A limited statement's links (Statement.ListProcNums and the others), as comma lists for the queries.
#[derive(Clone, Debug, Default)]
pub(crate) struct Limited {
    pub procs: String,
    pub adjs: String,
    pub splits: String,
    pub claims: String,
    /// The payment plan charges: 24.3 limits its version-2 query to them, but skips every charge row of a limited
    /// statement anyway, so nothing reads them.
    #[allow(dead_code)]
    pub charges: String,
}

impl Limited {
    pub(crate) fn of(procs: &[i64], adjs: &[i64], splits: &[i64], claims: &[i64], charges: &[i64]) -> Limited {
        let j = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        Limited { procs: j(procs), adjs: j(adjs), splits: j(splits), claims: j(claims), charges: j(charges) }
    }
}

pub(crate) struct Ctx<'a> {
    opts: Opts,
    lim: &'a Limited,
    family: &'a [Patient],
    providers: HashMap<i64, String>,
    clinics: HashMap<i64, String>,
    colors: Vec<i32>,
    color_by_name: HashMap<String, i32>,
    defs: HashMap<i64, String>,
}

impl Ctx<'_> {
    fn prov(&self, n: i64) -> String {
        self.providers.get(&n).cloned().unwrap_or_default()
    }
    fn clinic(&self, n: i64) -> String {
        self.clinics.get(&n).cloned().unwrap_or_default()
    }
    fn color(&self, i: usize) -> i32 {
        self.colors.get(i).copied().unwrap_or(0)
    }
    fn def(&self, n: i64) -> String {
        self.defs.get(&n).cloned().unwrap_or_default()
    }
    /// Family.GetNameInFamFirst: the first (or preferred) name.
    fn name_first(&self, pat_num: i64) -> String {
        self.family.iter().find(|p| p.pat_num == pat_num).map_or(String::new(), |p| crate::format::name_first(&p.f_name, &p.preferred))
    }
    /// GetPatName: Family.GetNameInFamLF when doIncludePatLName, else the first name.
    fn pat_name(&self, pat_num: i64) -> String {
        if !self.opts.lname {
            return self.name_first(pat_num);
        }
        self.family.iter().find(|p| p.pat_num == pat_num).map_or(String::new(), crate::format::patient_lf)
    }
    /// Family.GetNameInFamFirstOrPreferredOrLast.
    fn name_first_or_last(&self, pat_num: i64) -> String {
        match self.family.iter().find(|p| p.pat_num == pat_num) {
            Some(p) if !p.preferred.is_empty() => p.preferred.clone(),
            Some(p) if !p.f_name.is_empty() => p.f_name.clone(),
            Some(p) => p.l_name.clone(),
            None => String::new(),
        }
    }
}

/// AccountLineComparer: by date, then procedures, adjustments, payments, claims (before their payments), payment plans,
/// statements.
pub(crate) fn compare_rows(x: &AccountRow, y: &AccountRow) -> Ordering {
    if x.date_time.date() != y.date_time.date() {
        return x.date_time.date().cmp(&y.date_time.date());
    }
    match (x.proc_num != 0, y.proc_num != 0) {
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (true, true) => {
            if x.tooth_range != y.tooth_range {
                return compare_codes(&x.tooth_range, &y.tooth_range);
            }
            if x.tooth_num != y.tooth_num {
                return crate::appt_edit::tooth_int(&x.tooth_num).cmp(&crate::appt_edit::tooth_int(&y.tooth_num));
            }
            if x.proc_code != y.proc_code {
                return compare_codes(&x.proc_code, &y.proc_code);
            }
            return compare_codes(&x.proc_num.to_string(), &y.proc_num.to_string());
        }
        _ => {}
    }
    match (x.adj_num != 0, y.adj_num != 0) {
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (true, true) => return x.adj_num.cmp(&y.adj_num),
        _ => {}
    }
    match (x.pay_num != 0, y.pay_num != 0) {
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (true, true) => return x.pay_num.cmp(&y.pay_num),
        _ => {}
    }
    match (x.claim_num != 0, y.claim_num != 0) {
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (true, true) => {
            if x.claim_payment && !y.claim_payment {
                return Ordering::Greater;
            }
            if !x.claim_payment && y.claim_payment {
                return Ordering::Less;
            }
            if !x.claim_payment && !y.claim_payment {
                return x.claim_num.cmp(&y.claim_num);
            }
        }
        _ => {}
    }
    match (x.pay_plan_num != 0, y.pay_plan_num != 0) {
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (true, true) => return x.pay_plan_num.cmp(&y.pay_plan_num),
        _ => {}
    }
    match (x.statement_num != 0, y.statement_num != 0) {
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (true, true) => return x.statement_num.cmp(&y.statement_num),
        _ => {}
    }
    Ordering::Equal
}

fn s(v: &cd_model::table::Val) -> String {
    v.as_str()
}

impl Session {
    /// The Account module's data for a patient (AccountModules.GetAll): aging first, as 24.3 runs it on every load.
    /// `intermingled` shows the whole family in one ledger. `from`/`to` limit the dates, with a balance forward.
    pub fn account(&mut self, pat_num: i64, intermingled: bool, show_detail: bool, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Result<AccountData> {
        let Some(p0) = self.db.select_one::<Patient>(pat_num)? else { return fail("Patient not found.") };
        let mut family = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY CASE WHEN PatNum = Guarantor THEN 0 ELSE 1 END, Birthdate", (p0.guarantor,))?;
        if family.is_empty() {
            family.push(p0.clone());
        }
        let pat_num = if intermingled { family[0].pat_num } else { pat_num };
        let opts = Opts { statement: false, proc_breakdown: show_detail, adj_pat_paid: show_detail, adj_notes: true, pay_notes: true, exclude_statement: 0, show_hidden_splits: false, ..Default::default() };
        let notes_pat = if intermingled { family[0].pat_num } else { p0.pat_num };
        let (family, mut rows, labs) = self.account_rows(&p0, family, opts, true, notes_pat, &Limited::default())?;
        crate::dotnet_sort::sort_by(&mut rows, compare_rows);
        for lab in labs {
            if let Some(i) = rows.iter().position(|r| r.proc_num == lab.proc_num_lab) {
                rows.insert(i + 1, lab);
            }
        }
        let patients = self.patient_balances(&family, &rows, true)?;
        // One patient's rows, or the whole family's.
        let single = !intermingled;
        if single {
            let has_super_billing = family[0].has_super_billing;
            rows.retain(|r| !(r.super_family != 0 && !has_super_billing));
            rows.retain(|r| !(r.super_family == 0 && r.pat_num != pat_num));
        }
        running_balances(&mut rows);
        // The date range, with a balance forward.
        let from_dt = from.map_or(NaiveDateTime::MIN, midnight);
        let to_dt = to.map_or(NaiveDateTime::MAX, midnight);
        range_with_forward(&mut rows, from_dt, to_dt, p0.guarantor);
        Ok(AccountData { family, rows, patients })
    }

    /// The family's ledger rows, unsorted, and Canadian lab rows to place after their procedures (GetAccount up to the
    /// sorting). Runs aging first when asked; the module also makes the patient note rows.
    pub(crate) fn account_rows(&mut self, p0: &Patient, family: Vec<Patient>, opts: Opts, compute_aging: bool, pat_for_notes: i64, lim: &Limited) -> Result<(Vec<Patient>, Vec<AccountRow>, Vec<AccountRow>)> {
        let fam_nums: Vec<String> = family.iter().map(|p| p.pat_num.to_string()).collect();
        let fam = fam_nums.join(",");
        let pay_plan_version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.parse().ok()).unwrap_or(1);
        if compute_aging {
            self.compute_aging(p0.guarantor)?;
        }
        if !opts.statement {
            self.patient_note_rows(pat_for_notes, p0.guarantor)?;
        }
        // Aging changed the family's rows.
        let family = {
            let mut f = self.db.select::<Patient>(&format!("WHERE PatNum IN ({fam})"), ())?;
            f.sort_by_key(|p| fam_nums.iter().position(|n| *n == p.pat_num.to_string()));
            f
        };
        let account_colors: Vec<Def> = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::AccountColors.0,))?;
        let mut defs = HashMap::new();
        for d in self.db.select::<Def>("", ())? {
            defs.insert(d.def_num, d.item_name);
        }
        let ctx = Ctx {
            opts,
            lim,
            family: &family,
            providers: self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect(),
            clinics: self.db.select::<Clinic>("", ())?.into_iter().map(|c| (c.clinic_num, c.description)).collect(),
            colors: account_colors.iter().map(|d| d.item_color).collect(),
            color_by_name: account_colors.iter().map(|d| (d.item_name.clone(), d.item_color)).collect(),
            defs,
        };
        let wo_descript = self.db.pref("InsWriteoffDescript")?.filter(|v| !v.is_empty()).unwrap_or_else(|| "Writeoff".into());
        let mut rows: Vec<AccountRow> = vec![];
        self.claim_pay_rows(&ctx, &fam, &wo_descript, &mut rows)?;
        let labs = self.proc_rows(&ctx, &fam, opts.proc_breakdown, &wo_descript, &mut rows)?;
        self.adj_rows(&ctx, &fam, opts.adj_pat_paid, &mut rows)?;
        self.pay_rows(&ctx, &fam, &family, p0.pat_num, pay_plan_version, &mut rows)?;
        self.claim_rows(&ctx, &fam, &wo_descript, &mut rows)?;
        self.statement_rows(&ctx, &family, &mut rows)?;
        self.pay_plan_rows(&ctx, &fam, &family, pay_plan_version, &mut rows)?;
        Ok((family, rows, labs))
    }

    /// GetPatientTable: each patient's balance from all the family's rows, then the family's; EstBalance kept up to date
    /// (not for invoices and limited statements, which don't have all the rows).
    pub(crate) fn patient_balances(&mut self, family: &[Patient], rows: &[AccountRow], update_est: bool) -> Result<Vec<PatientBalance>> {
        let mut out = vec![];
        let mut fam_bal = 0.0;
        for p in family {
            let bal = round_money(rows.iter().filter(|r| r.pat_num == p.pat_num).map(|r| r.charges_d - r.credits_d).sum::<f64>());
            fam_bal += bal;
            out.push(PatientBalance { name: crate::format::patient_lf(p), balance: bal, pat_num: p.pat_num });
            if update_est && bal != p.est_balance {
                let mut new = p.clone();
                new.est_balance = bal;
                self.db.update(&new, p)?;
            }
        }
        out.push(PatientBalance { name: "Entire Family".into(), balance: round_money(fam_bal), pat_num: family[0].pat_num });
        Ok(out)
    }

    fn claim_pay_rows(&mut self, ctx: &Ctx, fam: &str, wo: &str, rows: &mut Vec<AccountRow>) -> Result<()> {
        // Not for invoices, nor limited statements with no procedures.
        if ctx.opts.invoice || (ctx.opts.limited && ctx.lim.procs.is_empty()) {
            return Ok(());
        }
        let mut wheres = vec![];
        if ctx.opts.limited {
            if !ctx.lim.procs.is_empty() {
                wheres.push(format!("claimproc.ProcNum IN ({})", ctx.lim.procs));
            }
            if !ctx.lim.claims.is_empty() {
                wheres.push(format!("claimproc.ClaimNum IN ({})", ctx.lim.claims));
            }
        }
        let limited = if wheres.is_empty() { String::new() } else { format!("AND ({}) ", wheres.join(" OR ")) };
        let sql = format!(
            "SELECT ClaimNum,MAX(ClaimPaymentNum) ClaimPaymentNum,MAX(claimproc.ClinicNum) ClinicNum,DateCP,\
             SUM(CASE WHEN claimproc.PayPlanNum=0 THEN InsPayAmt ELSE 0 END) InsPayAmt_,\
             SUM(CASE WHEN claimproc.PayPlanNum!=0 THEN InsPayAmt ELSE 0 END) InsPayAmtPayPlan,\
             MAX(claimproc.PatNum) PatNum,MAX(claimproc.ProcDate) ProcDate,SUM(WriteOff) WriteOff_,IsTransfer,\
             (SELECT ProvTreat FROM claim WHERE claimproc.ClaimNum=claim.ClaimNum) provNum_,MAX(claimproc.PayPlanNum) PayPlanNum,\
             MAX(claimproc.SecDateTEdit) SecDateTEdit,MAX(claimproc.ProcNum) HasProc,IsOverpay,SUM(InsEstTotalOverride) InsEstTotalOverride_ \
             FROM claimproc WHERE (claimproc.IsOverpay=1 OR (Status IN (1,4,5)) AND (WriteOff!=0 OR InsPayAmt!=0)) AND PatNum IN ({fam}) {limited}\
             GROUP BY claimproc.ClaimNum,claimproc.DateCP,claimproc.Status,claimproc.IsOverpay,CASE WHEN claimproc.Status=4 THEN claimproc.ClaimPaymentNum ELSE 0 END"
        );
        let has_overpay = self.db.has_column("claimproc", "IsOverpay");
        let sql = if has_overpay { sql } else { sql.replace("claimproc.IsOverpay=1 OR ", "0=1 OR ").replace(",claimproc.IsOverpay,", ",").replace("IsOverpay,SUM", "0 IsOverpay,SUM") };
        for r in self.db.rows(&sql, ())? {
            let is_transfer = r[9].as_i64() != 0;
            if is_transfer && r[13].as_i64() != 0 {
                continue;
            }
            let amt = r[4].as_f64();
            let wo_amt = r[8].as_f64();
            let pay_plan = r[11].as_i64();
            if pay_plan != 0 && round_money(amt + wo_amt) == 0.0 {
                continue;
            }
            let date = r[3].as_date_time();
            let proc_date = r[7].as_date();
            let mut descript;
            if r[14].as_i64() != 0 {
                let over = r[15].as_f64();
                descript = if over < 0.0 { format!("Insurance Overpayment: {}", f2(over)) } else { format!("Insurance Underpayment: {}", f2(over)) };
            } else {
                descript = format!("Insurance Payment for Claim {}", short_date(proc_date));
                if pay_plan != 0 {
                    descript += "\r\n(Payments Tracked in Payment Plan)";
                }
                if pay_plan != 0 || wo_amt != 0.0 {
                    descript += &format!("\r\nPayment: {}", currency(amt));
                }
                if wo_amt != 0.0 {
                    descript += &format!("\r\n{wo}: {}", currency(wo_amt));
                }
            }
            if !ctx.opts.statement && amt != 0.0 && r[1].as_i64() == 0 {
                descript += "\r\nPAYMENT NEEDS TO BE FINALIZED";
            }
            let pat = r[6].as_i64();
            let clinic = r[2].as_i64();
            rows.push(AccountRow {
                claim_num: r[0].as_i64(),
                claim_payment: true,
                clinic: ctx.clinic(clinic),
                clinic_num: clinic,
                color: ctx.color(7),
                credits_d: round_money(amt + wo_amt),
                credits: n2(amt + wo_amt),
                date_time: date,
                date: date_text(date),
                description: descript,
                is_transfer,
                patient: ctx.pat_name(pat),
                pat_num: pat,
                proc_code: "InsPay".into(),
                prov: ctx.prov(r[10].as_i64()),
                ..Default::default()
            });
        }
        Ok(())
    }

    /// Procedure rows; Canadian lab rows are returned to be placed after their procedures.
    fn proc_rows(&mut self, ctx: &Ctx, fam: &str, show_detail: bool, wo: &str, rows: &mut Vec<AccountRow>) -> Result<Vec<AccountRow>> {
        // Tooth.Display / DisplayRange / GetSextant: tooth numbers in the office's numbering (UseInternationalToothNumbers).
        let nom: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let sql = format!(
            "SELECT (SELECT SUM(AdjAmt) FROM adjustment WHERE procedurelog.ProcNum=adjustment.ProcNum AND adjustment.ProcNum!=0) adj_,\
             procedurelog.BaseUnits,procedurelog.BillingNote,procedurelog.ClinicNum,procedurecode.CodeNum,procedurecode.AbbrDesc,Descript,\
             SUM(CASE WHEN claimproc.Status IN (1,4,5,7) THEN claimproc.InsPayAmt END) insPayAmt_,\
             SUM(CASE WHEN claimproc.Status=0 THEN claimproc.InsPayEst END) insPayEst_,\
             LaymanTerm,procedurelog.MedicalCode,MAX(claimproc.NoBillIns) noBillIns_,procedurelog.PatNum,\
             (SELECT SUM(paysplit.SplitAmt) FROM paysplit WHERE procedurelog.ProcNum=paysplit.ProcNum AND paysplit.ProcNum!=0) patPay_,\
             ProcCode,procedurelog.ProcDate procDate_,ProcFee,procedurelog.ProcNum,procedurelog.ProcNumLab,procedurelog.ProvNum,procedurelog.Surf,\
             ToothNum,ToothRange,UnitQty,\
             SUM(CASE WHEN claimproc.Status IN(0,1,4,5) THEN claimproc.WriteOff END) writeOff_,\
             MIN(CASE WHEN claimproc.Status!=7 AND insplan.IsMedical=(CASE WHEN procedurelog.MedicalCode!='' THEN 1 ELSE 0 END) \
             THEN (CASE WHEN claimproc.Status IN (6,8,9) THEN 0 ELSE 1 END) END) unsent_,\
             SUM(CASE WHEN claimproc.Status=7 THEN claimproc.WriteOff END) writeOffCap_,\
             procedurelog.StatementNum,procedurecode.TreatArea \
             FROM procedurelog INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum \
             LEFT JOIN claimproc ON procedurelog.ProcNum=claimproc.ProcNum LEFT JOIN insplan ON insplan.PlanNum=claimproc.PlanNum \
             WHERE ProcStatus=2 AND procedurelog.PatNum IN ({fam}) {limited}GROUP BY procedurelog.ProcNum",
            limited = if ctx.opts.limited && !ctx.lim.procs.is_empty() { format!("AND procedurelog.ProcNum IN ({}) ", ctx.lim.procs) } else { String::new() }
        );
        // Invoices: the procedures attached to the statement, whatever their status, without the insurance and payment columns.
        let sql = if ctx.opts.invoice {
            format!(
                "SELECT '' AS adj_,procedurelog.BaseUnits,procedurelog.BillingNote,procedurelog.ClinicNum,procedurecode.CodeNum,procedurecode.AbbrDesc,procedurecode.Descript,\
                 '' AS insPayAmt_,'' AS insPayEst_,procedurecode.LaymanTerm,procedurelog.MedicalCode,'' AS noBillIns_,procedurelog.PatNum,\
                 '' AS patPay_,procedurecode.ProcCode,DATE(procedurelog.ProcDate) procDate_,procedurelog.ProcFee,procedurelog.ProcNum,procedurelog.ProcNumLab,\
                 procedurelog.ProvNum,procedurelog.Surf,procedurelog.ToothNum,procedurelog.ToothRange,procedurelog.UnitQty,\
                 '' AS writeOff_,'' AS unsent_,'' AS writeOffCap_,procedurelog.StatementNum,procedurecode.TreatArea \
                 FROM procedurelog LEFT JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum WHERE StatementNum={}",
                ctx.opts.statement_num
            )
        } else {
            sql
        };
        // A limited statement with no procedures has none.
        let raw = if ctx.opts.limited && ctx.lim.procs.is_empty() { vec![] } else { self.db.rows(&sql, ())? };
        let in_process: Vec<i64> = self.db.select::<ProcMultiVisit>(&format!("WHERE IsInProcess = 1 AND PatNum IN ({fam})"), ())?.into_iter().map(|m| m.proc_num).collect();
        let show_signed = (!ctx.opts.statement && !self.db.select::<DisplayField>("WHERE Category = ? AND InternalName = 'Signed'", (DisplayFieldCategory::AccountModule.0,))?.is_empty())
            || !self.db.select::<DisplayField>("WHERE Category = ? AND InternalName = 'Signed'", (DisplayFieldCategory::LimitedCustomStatement.0,))?.is_empty();
        let mut labs = vec![];
        for r in &raw {
            let qty = (r[23].as_i64() + r[1].as_i64()).max(1) as f64;
            let cap = r[26].as_f64();
            let amt = round_money(r[16].as_f64() * qty - cap);
            let clinic = r[3].as_i64();
            let proc_code = s(&r[14]);
            let color = match proc_code.as_str() {
                "D9986" => ctx.color_by_name.get("Broken Appointment Procedure").copied().unwrap_or(0),
                "D9987" => ctx.color_by_name.get("Canceled Appointment Procedure").copied().unwrap_or(0),
                _ => ctx.color_by_name.get("Default").copied().unwrap_or(0),
            };
            let date = r[15].as_date_time();
            let surf = s(&r[20]);
            let tooth = s(&r[21]);
            let treat_area = TreatmentArea(r[28].as_i64());
            // Procedures.ConvertProcToString for the account: tooth and surface without the number, then the layman term or description.
            let mut line = match treat_area {
                TreatmentArea::Surf => surf.clone(),
                TreatmentArea::Quad | TreatmentArea::Arch => format!("{surf}-"),
                TreatmentArea::Sextant => format!("S{}-", crate::tooth_chart::sextant(&surf, nom)),
                _ => String::new(),
            };
            let layman = s(&r[9]);
            line += &format!(" {}", if layman.is_empty() { s(&r[6]) } else { layman });
            let mut descript = format!("{line} ");
            if !s(&r[10]).is_empty() {
                descript += "(medical) ";
            }
            let range = s(&r[22]);
            if !range.is_empty() {
                descript += &format!(" #{}", crate::treat_plan::display_range_nom(&range, nom));
            }
            let no_bill_raw = s(&r[11]);
            let is_no_bill = !no_bill_raw.is_empty() && no_bill_raw != "0";
            if is_no_bill {
                descript += " (No Bill Ins)";
            }
            let show_unsent = !is_no_bill && s(&r[25]) == "0";
            let proc_num = r[17].as_i64();
            if in_process.contains(&proc_num) {
                descript += " (In Process)";
            } else if show_unsent {
                descript += " (unsent)";
            }
            let ins_paid = r[7].as_f64();
            let ins_est = r[8].as_f64();
            let wo_amt = r[24].as_f64();
            let mut pat_port = amt - ins_paid - ins_est - wo_amt;
            let pat_pay = r[13].as_f64();
            let adj = r[0].as_f64();
            let mut extra = String::new();
            let add = |extra: &mut String, t: String| {
                if !extra.is_empty() {
                    *extra += ", ";
                }
                *extra += &t;
            };
            if pat_pay > 0.0 {
                add(&mut extra, format!("Pat Paid: {}", currency(pat_pay)));
            }
            if adj != 0.0 {
                pat_port += adj;
                add(&mut extra, format!("Adj: {}", currency(adj)));
            }
            if ins_paid > 0.0 || wo_amt > 0.0 {
                let mut t = format!("Ins Paid: {}", currency(ins_paid));
                if wo_amt > 0.0 {
                    t += &format!(", {wo}: {}", currency(wo_amt));
                }
                add(&mut extra, t);
            }
            if ins_est > 0.0 {
                add(&mut extra, format!("Ins Est: {}", currency(ins_est)));
            }
            if round_money(pat_port) > 0.0 && cap == 0.0 {
                add(&mut extra, format!("Pat Port: {}", currency(pat_port)));
            }
            if show_detail && !extra.is_empty() {
                descript += &format!("\r\n{extra}");
            }
            let billing = s(&r[2]);
            if !billing.is_empty() {
                descript += &format!("\r\n{billing}");
            }
            let pat = r[12].as_i64();
            let stmt = r[27].as_i64();
            let lab = r[18].as_i64();
            let signed = if show_signed && self.is_proc_note_signed(proc_num)? { "Signed" } else { "" };
            let mut row = AccountRow {
                abbr_desc: s(&r[5]),
                charges_d: amt,
                charges: n2(amt),
                clinic: ctx.clinic(clinic),
                clinic_num: clinic,
                color,
                date_time: date,
                date: date_text(date),
                description: descript,
                invoice_num: if stmt == 0 { String::new() } else { stmt.to_string() },
                patient: ctx.pat_name(pat),
                pat_num: pat,
                proc_code,
                proc_num,
                proc_num_lab: lab,
                prov: ctx.prov(r[19].as_i64()),
                signed: signed.into(),
                tooth_num: tooth.clone(),
                tooth_range: range,
                tth: crate::tooth_chart::display(&tooth, nom),
                ..Default::default()
            };
            if lab == 0 {
                rows.push(row);
            } else {
                row.description = format!("^ ^ {}", row.description);
                labs.push(row);
            }
        }
        Ok(labs)
    }

    /// ProcNotes.GetIsProcNoteSigned: the newest note is signed.
    fn is_proc_note_signed(&mut self, proc_num: i64) -> Result<bool> {
        Ok(self.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC, ProcNoteNum DESC LIMIT 1", (proc_num,))?.first().is_some_and(|n| !n.signature.is_empty()))
    }

    fn adj_rows(&mut self, ctx: &Ctx, fam: &str, show_detail: bool, rows: &mut Vec<AccountRow>) -> Result<()> {
        let sql = format!(
            "SELECT adjustment.AdjAmt,adjustment.AdjDate,adjustment.AdjNum,adjustment.AdjType,adjustment.ClinicNum,adjustment.PatNum,\
             adjustment.ProcNum,adjustment.ProvNum,adjustment.AdjNote,adjustment.SecDateTEdit,\
             SUM(IF(paysplit.PatNum IN ({fam}),paysplit.SplitAmt,0)) SumAmt \
             FROM adjustment LEFT JOIN paysplit ON paysplit.AdjNum>0 AND adjustment.AdjNum=paysplit.AdjNum \
             {where_}GROUP BY adjustment.AdjNum",
            where_ = if ctx.opts.invoice {
                format!("WHERE adjustment.StatementNum={} ", ctx.opts.statement_num)
            } else if ctx.opts.limited {
                let mut ors = vec![];
                if !ctx.lim.adjs.is_empty() {
                    ors.push(format!("adjustment.AdjNum IN ({})", ctx.lim.adjs));
                }
                if !ctx.lim.procs.is_empty() {
                    ors.push(format!("adjustment.ProcNum IN ({})", ctx.lim.procs));
                }
                if ors.is_empty() { String::new() } else { format!("WHERE ({}) ", ors.join(" OR ")) }
            } else {
                format!("WHERE adjustment.PatNum IN ({fam}) ")
            }
        );
        let raw = if ctx.opts.limited && ctx.lim.adjs.is_empty() && ctx.lim.procs.is_empty() { vec![] } else { self.db.rows(&sql, ())? };
        for r in raw {
            let amt = r[0].as_f64();
            let date = r[1].as_date_time();
            let clinic = r[4].as_i64();
            let mut descript = ctx.def(r[3].as_i64());
            let sum = r[10].as_f64();
            let proc_num = r[6].as_i64();
            if sum != 0.0 && proc_num == 0 && show_detail {
                descript += &format!("\r\nPat Paid: {}", currency(sum));
            }
            let note = s(&r[8]);
            if !note.is_empty() && ctx.opts.adj_notes {
                descript += &format!("\r\n{note}");
            }
            let pat = r[5].as_i64();
            let (charges_d, credits_d) = if amt < 0.0 { (0.0, -amt) } else { (amt, 0.0) };
            rows.push(AccountRow {
                adj_num: r[2].as_i64(),
                charges_d,
                charges: if amt < 0.0 { String::new() } else { n2(amt) },
                credits_d,
                credits: if amt < 0.0 { n2(-amt) } else { String::new() },
                clinic: ctx.clinic(clinic),
                clinic_num: clinic,
                color: ctx.color(1),
                date_time: date,
                date: date_text(date),
                description: descript,
                patient: ctx.pat_name(pat),
                pat_num: pat,
                proc_code: "Adjust".into(),
                procs_on_obj: proc_num.to_string(),
                prov: ctx.prov(r[7].as_i64()),
                ..Default::default()
            });
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn pay_rows(&mut self, ctx: &Ctx, fam: &str, family: &[Patient], pat_num: i64, pay_plan_version: i64, rows: &mut Vec<AccountRow>) -> Result<()> {
        let hidden: Vec<i64> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|d| !d.item_value.is_empty()).map(|d| d.def_num).collect();
        // PayPlans.GetForPats: the family's plans (as patient or guarantor).
        let plan_nums: Vec<String> = self
            .db
            .rows(&format!("SELECT PayPlanNum FROM payplan WHERE PatNum IN ({fam}) OR Guarantor IN ({fam}) OR PatNum = {pat_num} OR Guarantor = {pat_num}"), ())?
            .iter()
            .map(|r| r[0].as_i64().to_string())
            .collect();
        let plans = plan_nums.join(",");
        let mut wheres = vec![];
        let mut fam_where = format!("(paysplit.PatNum IN ({fam})");
        if !plans.is_empty() {
            fam_where += &format!("OR paysplit.PayPlanNum IN ({plans})");
        }
        fam_where += ")";
        wheres.push(fam_where);
        if ctx.opts.limited {
            let mut ors = vec![];
            if !ctx.lim.splits.is_empty() {
                ors.push(format!("paysplit.SplitNum IN ({})", ctx.lim.splits));
            }
            if !ctx.lim.procs.is_empty() {
                ors.push(format!("paysplit.ProcNum IN ({})", ctx.lim.procs));
            }
            if !ors.is_empty() {
                wheres.push(format!("({})", ors.join(" OR ")));
            }
        }
        if !hidden.is_empty() && !ctx.opts.show_hidden_splits {
            let list: Vec<String> = hidden.iter().map(|x| x.to_string()).collect();
            wheres.push(format!("paysplit.UnearnedType NOT IN ({}) ", list.join(",")));
        }
        let where_clause = format!("WHERE {}", wheres.join(" AND "));
        let mut sql = format!(
            "SELECT MAX(CheckNum) CheckNum,paysplit.ClinicNum,MAX(DatePay) DatePay,paysplit.PatNum,MAX(payment.PatNum) patNumPayment_,\
             MAX(PayAmt) PayAmt,paysplit.PayNum,paysplit.PayPlanNum,MAX(PayType) PayType,MAX(ProcDate) ProcDate,MAX(ProvNum) ProvNum,\
             SUM(SplitAmt) splitAmt_,MAX(payment.PayNote) PayNote,MAX(paysplit.UnearnedType) UnearnedType,MAX(paysplit.SecDateTEdit) SecDateTEdit,\
             0 isOutOfFamily_ FROM paysplit LEFT JOIN payment ON paysplit.PayNum=payment.PayNum {where_clause} \
             GROUP BY paysplit.DatePay,paysplit.PayPlanNum,paysplit.PayNum,paysplit.PatNum,paysplit.ClinicNum "
        );
        // Payments split outside the family: not on limited statements.
        if !ctx.opts.limited {
        sql += &format!(
            "UNION ALL SELECT MAX(CheckNum) CheckNum,paysplit.ClinicNum,MAX(DatePay) DatePay,payment.PatNum,MAX(payment.PatNum) patNumPayment_,\
             MAX(payment.PayAmt) PayAmt,paysplit.PayNum,MAX(paysplit.PayPlanNum),MAX(PayType) PayType,MAX(paysplit.ProcDate) ProcDate,MAX(paysplit.ProvNum) ProvNum,\
             0 AS splitAmt_,MAX(payment.PayNote) PayNote,MAX(paysplit.UnearnedType) UnearnedType,MAX(paysplit.SecDateTEdit) SecDateTEdit,\
             1 isOutOfFamily_ FROM payment INNER JOIN paysplit ON payment.PayNum=paysplit.PayNum AND paysplit.PatNum NOT IN ({fam}) \
             WHERE payment.PatNum={pat_num} {}GROUP BY payment.PayNum ",
            if plans.is_empty() { String::new() } else { format!("AND paysplit.PayPlanNum NOT IN ({plans}) ") }
        );
        }
        // None for invoices, nor for limited statements with no splits or procedures.
        let skip = ctx.opts.invoice || (ctx.opts.limited && ctx.lim.splits.is_empty() && ctx.lim.procs.is_empty());
        let raw = if skip { vec![] } else { self.db.rows(&sql, ())? };
        let splits = if skip { vec![] } else { self.db.select::<PaySplit>(&where_clause, ())? };
        let super_nums: Vec<i64> = if raw.is_empty() || family[0].super_family == 0 {
            vec![]
        } else {
            self.db.rows("SELECT PatNum FROM patient WHERE SuperFamily = ?", (family[0].super_family,))?.iter().map(|r| r[0].as_i64()).collect()
        };
        let show_nums = self.db.pref("AccountShowPaymentNums")?.as_deref() == Some("1");
        for r in &raw {
            let row_pat = r[3].as_i64();
            if !family.iter().any(|p| p.pat_num == row_pat) && !super_nums.contains(&row_pat) {
                continue;
            }
            let out_of_family = r[15].as_i64() != 0;
            let pay_num = r[6].as_i64();
            if out_of_family && splits.iter().any(|x| x.pay_num == pay_num) {
                continue;
            }
            let pay_plan = r[7].as_i64();
            let mut plan_text = "";
            if pay_plan != 0 && !out_of_family {
                if pay_plan_version == 1 || pay_plan_version == 3 {
                    continue;
                }
                plan_text = " (Attached to payment plan)";
            }
            let date_pay = r[2].as_date();
            let clinic = r[1].as_i64();
            let (procs, adjs) = {
                let same = |x: &&PaySplit| x.date_pay == date_pay && x.pay_plan_num == pay_plan && x.pay_num == pay_num && x.pat_num == row_pat && x.clinic_num == clinic;
                let procs: Vec<String> = splits.iter().filter(same).filter(|x| x.proc_num > 0).map(|x| x.proc_num.to_string()).collect();
                let adjs: Vec<String> = splits.iter().filter(same).filter(|x| x.adj_num > 0).map(|x| x.adj_num.to_string()).collect();
                (procs.join(","), adjs.join(","))
            };
            let hidden_total: f64 = splits.iter().filter(|x| hidden.contains(&x.unearned_type) && x.pay_num == pay_num).map(|x| x.split_amt).sum();
            let amt = r[11].as_f64();
            let pay_type = r[8].as_i64();
            let mut descript = ctx.def(pay_type);
            let check = s(&r[0]);
            if !check.is_empty() {
                descript += &format!(" #{check}");
            }
            let pay_amt = r[5].as_f64();
            descript += &format!(" {}", currency(pay_amt));
            let payer = r[4].as_i64();
            if row_pat != payer {
                descript += &format!(" (Paid by {})", ctx.name_first_or_last(payer));
            }
            if round_money(pay_amt) != round_money(amt) {
                if splits.iter().any(|x| x.pay_num == pay_num) {
                    descript += " (split)";
                } else {
                    descript += " (split to another family)";
                }
            }
            let unearned = r[13].as_i64();
            if unearned != 0 {
                descript += &format!(" - {}", ctx.def(unearned));
            }
            if pay_type == 0 {
                descript.clear();
            }
            let note = s(&r[12]);
            if !note.is_empty() && ctx.opts.pay_notes {
                if pay_type != 0 {
                    descript += "\r\n";
                }
                descript += &note;
            }
            if show_nums {
                descript += &format!("\r\nPayment Number: {pay_num}");
            }
            descript += plan_text;
            let date = r[2].as_date_time();
            let credits = round_money(amt - hidden_total);
            rows.push(AccountRow {
                clinic: ctx.clinic(clinic),
                clinic_num: clinic,
                color: ctx.color(3),
                credits_d: credits,
                credits: n2(credits),
                date_time: date,
                date: date_text(date),
                description: descript,
                patient: ctx.name_first(row_pat),
                pat_num: row_pat,
                payments_on_obj: pay_num.to_string(),
                pay_num,
                proc_code: if pay_type == 0 { "Txfr".into() } else { "Pay".into() },
                procs_on_obj: procs,
                adjusts_on_obj: adjs,
                prov: ctx.prov(r[10].as_i64()),
                ..Default::default()
            });
        }
        Ok(())
    }

    fn claim_rows(&mut self, ctx: &Ctx, fam: &str, wo: &str, rows: &mut Vec<AccountRow>) -> Result<()> {
        if ctx.opts.invoice || ctx.opts.limited {
            return Ok(());
        }
        let sql = format!(
            "SELECT CarrierName,ClaimFee,claim.ClaimNum,ClaimStatus,ClaimType,claim.ClinicNum,DateReceived,DateService,\
             claim.DedApplied,claim.InsPayEst,claim.InsPayAmt,claim.PatNum,ProvTreat,claim.ReasonUnderPaid,claim.WriteOff,\
             GROUP_CONCAT(DISTINCT claimproc.ProcNum) ProcNums_,MAX(claim.SecDateTEdit) SecDateTEdit \
             FROM claim LEFT JOIN insplan ON claim.PlanNum=insplan.PlanNum LEFT JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum \
             INNER JOIN claimproc ON claimproc.ClaimNum=claim.ClaimNum WHERE ClaimType != 'PreAuth' AND claim.PatNum IN ({fam}) \
             GROUP BY carrier.CarrierName,claim.ClaimNum,claim.ClaimFee,claim.ClaimStatus,claim.ClaimType,claim.ClinicNum,claim.DateReceived,\
             claim.DateService,claim.DedApplied,claim.InsPayEst,claim.InsPayAmt,claim.PatNum,claim.ProvTreat,claim.ReasonUnderPaid,claim.WriteOff"
        );
        let raw = self.db.rows(&sql, ())?;
        let proc_rows = self.db.rows(
            &format!(
                "SELECT claim.ClaimNum,claimproc.ProcNum,ProcFee*(BaseUnits+UnitQty) procAmt_ FROM claim \
                 INNER JOIN claimproc ON claimproc.ClaimNum=claim.ClaimNum AND claimproc.ProcNum>0 LEFT JOIN procedurelog ON procedurelog.ProcNum=claimproc.ProcNum \
                 WHERE claim.ClaimType!='PreAuth' AND claim.PatNum IN ({fam}) "
            ),
            (),
        )?;
        let dont_subtract = self.db.pref("BalancesDontSubtractIns")?.as_deref() == Some("1");
        for r in &raw {
            let claim_num = r[2].as_i64();
            let mut procs_on = s(&r[15]);
            let mut proc_amt = 0.0;
            let mut adj_amt = 0.0;
            if !proc_rows.is_empty() {
                // Each procedure once, in first-seen order.
                let mut seen: Vec<i64> = vec![];
                for pr in proc_rows.iter().filter(|x| x[0].as_i64() == claim_num) {
                    let n = pr[1].as_i64();
                    if !seen.contains(&n) {
                        seen.push(n);
                        proc_amt += pr[2].as_f64();
                    }
                }
                if !seen.is_empty() {
                    procs_on = seen.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                    let list = procs_on.clone();
                    adj_amt = self.db.rows(&format!("SELECT SUM(AdjAmt) FROM adjustment WHERE ProcNum IN ({list})"), ())?.first().map_or(0.0, |x| x[0].as_f64());
                }
            }
            let clinic = r[5].as_i64();
            let date = r[7].as_date_time();
            let claim_type = s(&r[4]);
            let mut descript = match claim_type.as_str() {
                "P" => "Pri ".to_string(),
                "S" => "Sec ".to_string(),
                "Cap" => "Cap ".to_string(),
                _ => String::new(),
            };
            let fee = r[1].as_f64();
            descript += &format!("Claim {} {}", currency(fee), s(&r[0]));
            let received = r[6].as_date();
            let status = s(&r[3]);
            let mut color = ctx.color(4);
            match status.as_str() {
                "R" => {
                    descript += "\r\nReceived ";
                    descript += &if received.year() < 1880 { "(no date)".to_string() } else { short_date(received) };
                    color = ctx.color(8);
                }
                "U" => descript += "\r\nUnsent",
                "H" => descript += "\r\nHold until Pri received",
                "W" => descript += "\r\nWaiting to Send",
                "S" => descript += "\r\nSent",
                "I" => descript += "\r\nHold for In Process",
                _ => {}
            }
            let ins_est = r[9].as_f64();
            let paid = r[10].as_f64();
            let wo_amt = r[14].as_f64();
            let ded = r[8].as_f64();
            let pending = !dont_subtract && (status == "W" || status == "S") && claim_type != "Cap";
            if pending {
                if paid != 0.0 && ins_est - paid >= 0.0 {
                    descript += &format!("\r\nRemaining Est. Payment Pending: {}", currency(ins_est - paid));
                } else {
                    descript += &format!("\r\nEstimated Payment Pending: {}", currency(ins_est));
                }
            }
            if claim_type != "Cap" {
                if paid != 0.0 {
                    descript += &format!("\r\nPayment: {}", currency(paid));
                } else if status == "R" {
                    descript += "\r\nNO PAYMENT";
                }
            }
            if wo_amt != 0.0 {
                descript += &format!("\r\n{wo}: {}", currency(wo_amt));
            }
            if ded != 0.0 {
                descript += &format!("\r\nDeductible Applied: {}", currency(ded));
            }
            if pending {
                let port = (proc_amt - ins_est - wo_amt + adj_amt).max(0.0);
                descript += &format!("\r\nEst. Patient Portion: {}", currency(port));
            }
            let reason = s(&r[13]);
            if !reason.is_empty() {
                descript += &format!("\r\n{reason}");
            }
            let pat = r[11].as_i64();
            rows.push(AccountRow {
                claim_num,
                clinic: ctx.clinic(clinic),
                clinic_num: clinic,
                color,
                date_time: date,
                date: date_text(date),
                description: descript,
                patient: ctx.name_first(pat),
                pat_num: pat,
                proc_code: "Claim".into(),
                procs_on_obj: procs_on,
                prov: ctx.prov(r[12].as_i64()),
                ..Default::default()
            });
        }
        Ok(())
    }

    fn statement_rows(&mut self, ctx: &Ctx, family: &[Patient], rows: &mut Vec<AccountRow>) -> Result<()> {
        if ctx.opts.invoice || ctx.opts.limited {
            return Ok(());
        }
        let nums: Vec<String> = family.iter().map(|p| p.pat_num.to_string()).collect();
        let mut sql = format!("SELECT DateSent,IsSent,Mode_,StatementNum,PatNum,Note,NoteBold,IsInvoice,SuperFamily,DateTStamp FROM statement WHERE (PatNum IN ({}) ", nums.join(","));
        if family[0].super_family > 0 {
            sql += &format!("OR SuperFamily ={}", family[0].super_family);
        }
        sql += ") ";
        if ctx.opts.exclude_statement > 0 {
            sql += &format!("AND StatementNum != {}", ctx.opts.exclude_statement);
        }
        for r in self.db.rows(&sql, ())? {
            let date = r[0].as_date_time();
            let mut descript = if r[7].as_i64() == 0 { "Statement".to_string() } else { format!("Invoice #{}", r[3].as_i64()) };
            descript += &format!("-{}", StatementMode(r[2].as_i64()).name());
            if r[1].as_i64() == 0 {
                descript += " (unsent)";
            }
            let pat = r[4].as_i64();
            rows.push(AccountRow {
                color: ctx.color(5),
                date_time: date,
                date: date_text(date),
                description: descript,
                patient: ctx.name_first(pat),
                pat_num: pat,
                proc_code: "Stmt".into(),
                statement_num: r[3].as_i64(),
                super_family: r[8].as_i64(),
                ..Default::default()
            });
        }
        Ok(())
    }

    fn pay_plan_rows(&mut self, ctx: &Ctx, fam: &str, family: &[Patient], v: i64, rows: &mut Vec<AccountRow>) -> Result<()> {
        // Limited statements show no payment plan rows (their debits and credits are both skipped); invoices only the
        // charges attached to them (version 2).
        if ctx.opts.limited || (ctx.opts.invoice && v != 2) {
            return Ok(());
        }
        if v == 1 || v == 4 {
            let sql = format!(
                "SELECT payplan.CompletedAmt,payplan.PatNum,payplan.PayPlanDate,payplan.PayPlanNum,payplan.PlanNum,MAX(carrier.CarrierName) CarrierName,\
                 COALESCE(MAX(payplancharge.ClinicNum),0) ClinicNum FROM payplan \
                 LEFT JOIN payplancharge ON payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=0 \
                 LEFT JOIN insplan ON insplan.PlanNum=payplan.PlanNum LEFT JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum \
                 WHERE payplan.PatNum IN ({fam}) OR payplan.Guarantor IN ({fam}) GROUP BY payplan.PayPlanNum"
            );
            for r in self.db.rows(&sql, ())? {
                let pat = r[1].as_i64();
                if !family.iter().any(|p| p.pat_num == pat) {
                    continue;
                }
                let plan_num = r[4].as_i64();
                if plan_num == 0 && v == 4 {
                    continue;
                }
                let amt = r[0].as_f64();
                let date = r[2].as_date_time();
                let clinic = r[6].as_i64();
                rows.push(AccountRow {
                    clinic: ctx.clinic(clinic),
                    clinic_num: clinic,
                    color: ctx.color(6),
                    credits_d: amt,
                    credits: n2(amt),
                    date_time: date,
                    date: date_text(date),
                    description: if plan_num == 0 { "Payment Plan".into() } else { format!("Expected payments from {}", s(&r[5])) },
                    patient: ctx.name_first(pat),
                    pat_num: pat,
                    pay_plan_num: r[3].as_i64(),
                    proc_code: "PayPln".into(),
                    ..Default::default()
                });
            }
            return Ok(());
        }
        let credits_only = v == 3;
        let sql = format!(
            "SELECT payplancharge.ChargeDate,payplancharge.PatNum,payplancharge.Guarantor,payplancharge.ProvNum,payplancharge.ClinicNum,\
             payplancharge.Note,payplancharge.Principal,payplancharge.ChargeType,payplancharge.Interest,payplancharge.PayPlanNum,\
             payplancharge.PayPlanChargeNum,payplancharge.ProcNum,payplan.PlanNum,carrier.CarrierName FROM payplancharge \
             INNER JOIN payplan ON payplan.PayPlanNum = payplancharge.PayPlanNum LEFT JOIN insplan ON insplan.PlanNum = payplan.PlanNum \
             LEFT JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum \
             WHERE (payplancharge.Guarantor IN ({fam}) OR payplancharge.PatNum IN ({fam})) {}{}",
            if credits_only { "AND payplancharge.ChargeType = 1 " } else { "" },
            if ctx.opts.invoice {
                format!("AND payplancharge.ChargeDate<=DATE_ADD(CURDATE(),INTERVAL 3 MONTH) AND payplancharge.StatementNum={} ", ctx.opts.statement_num)
            } else {
                "AND payplancharge.ChargeDate<=CURDATE()".to_string()
            }
        );
        for r in self.db.rows(&sql, ())? {
            let credit = r[7].as_i64() == 1;
            let plan_num = r[12].as_i64();
            let guar = r[2].as_i64();
            if !credits_only {
                if plan_num != 0 && !credit {
                    continue;
                }
                if !credit && !family.iter().any(|p| p.pat_num == guar) {
                    continue;
                }
            }
            let mut amt = r[6].as_f64();
            let (charges_d, credits_d) = if credit {
                (0.0, amt)
            } else {
                amt += r[8].as_f64();
                (amt, 0.0)
            };
            let date = r[0].as_date_time();
            let clinic = r[4].as_i64();
            let pat = r[1].as_i64();
            rows.push(AccountRow {
                charges_d,
                charges: if credit { String::new() } else { n2(charges_d) },
                credits_d,
                credits: if credit { n2(credits_d) } else { String::new() },
                clinic: ctx.clinic(clinic),
                clinic_num: clinic,
                color: ctx.color(6),
                date_time: date,
                date: date_text(date),
                description: if plan_num == 0 { s(&r[5]) } else { format!("Expected payments from {}", s(&r[13])) },
                patient: ctx.pat_name(pat),
                pat_num: if plan_num == 0 { guar } else { pat },
                pay_plan_num: r[9].as_i64(),
                pay_plan_charge_num: r[10].as_i64(),
                // PayPlanChargeType's descriptions.
                proc_code: format!("PayPln: {}", if credit { "Production" } else { "Charge Due" }),
                procs_on_obj: r[11].as_i64().to_string(),
                prov: ctx.prov(r[3].as_i64()),
                ..Default::default()
            });
        }
        // Dynamic payment plans (credits): versions 2 and 3 show each linked production as a credit, since dynamic
        // plans make no credit charges. Not on invoices or limited statements.
        if (v == 2 || v == 3) && !ctx.opts.invoice {
            let show_proc_date = self.db.pref("PayPlanItemDateShowProc")?.as_deref() == Some("1");
            for r in self.db.rows_text(&dpp_credits_sql(Some(fam)))? {
                let link_type = r[2].as_i64();
                // Treatment planned procedure credits are never shown.
                if link_type == 2 && r[11].as_i64() != 2 {
                    continue;
                }
                let num = r[8].as_i64();
                let mut amt = r[0].as_f64();
                if amt == 0.0 {
                    amt = r[7].as_f64();
                }
                let (adj, proc_) = if link_type == 1 { (num.to_string(), String::new()) } else { (String::new(), num.to_string()) };
                // The text protocol gives dates as text.
                let dt = |v: &cd_model::table::Val| {
                    let t = v.as_str();
                    chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%d %H:%M:%S")
                        .or_else(|_| chrono::NaiveDate::parse_from_str(&t, "%Y-%m-%d").map(|d| d.and_time(chrono::NaiveTime::MIN)))
                        .unwrap_or(cd_model::table::MIN_DATETIME)
                };
                let date = if show_proc_date { dt(&r[14]) } else { dt(&r[3]) };
                let clinic = r[9].as_i64();
                let pat = r[4].as_i64();
                rows.push(AccountRow {
                    credits_d: amt,
                    credits: n2(amt),
                    clinic: ctx.clinic(clinic),
                    clinic_num: clinic,
                    color: ctx.color(6),
                    date_time: date.date().and_time(chrono::NaiveTime::MIN),
                    date: date_text(date),
                    patient: ctx.pat_name(pat),
                    pat_num: pat,
                    pay_plan_num: r[6].as_i64(),
                    // PayPlanChargeType.Credit's description.
                    proc_code: "PayPln: Production".into(),
                    procs_on_obj: proc_,
                    adjusts_on_obj: adj,
                    prov: ctx.prov(r[10].as_i64()),
                    ..Default::default()
                });
            }
        }
        Ok(())
    }
}

/// AccountModules.GetDynamicPayPlanCreditsString: each dynamic plan link with its production's fee net of
/// adjustments, insurance and splits; for one family, or every patient when none is given.
pub(crate) fn dpp_credits_sql(fam: Option<&str>) -> String {
    let f = |w: &str| fam.map(|f| format!("{w} {f}) ")).unwrap_or_default();
    format!(
        "SELECT payplanlink.AmountOverride,payplanlink.FKey,payplanlink.LinkType,payplanlink.SecDateTEntry,\
         payplan.PatNum,payplan.dynamicPayPlanTPOption,payplan.PayPlanNum,\
         prodlink.Fee,prodlink.Num,prodlink.ClinicNum,prodlink.ProvNum,prodlink.ProcStatus,prodlink.DiscountPlanAmt,prodlink.Discount,prodlink.ProdDate \
         FROM payplanlink INNER JOIN payplan ON payplan.PayPlanNum = payplanlink.PayPlanNum LEFT JOIN ( \
         SELECT procedurelog.PatNum,(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)\
         +COALESCE(procAdj.AdjAmt,0)+COALESCE(procClaimProc.InsPay,0)+COALESCE(procClaimProc.WriteOff,0)+COALESCE(procSplit.SplitAmt,0)) Fee,\
         procedurelog.ProcNum Num,payplanlink.LinkType,payplanlink.PayPlanLinkNum,procedurelog.ClinicNum,procedurelog.ProvNum,\
         procedurelog.ProcStatus,procedurelog.DiscountPlanAmt,procedurelog.Discount,procedurelog.ProcDate AS ProdDate \
         FROM payplanlink INNER JOIN procedurelog ON procedurelog.ProcNum=payplanlink.FKey AND payplanlink.LinkType=2 \
         LEFT JOIN (SELECT SUM(adjustment.AdjAmt) AdjAmt,adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum FROM adjustment {}\
         GROUP BY adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum)procAdj ON procAdj.ProcNum=procedurelog.ProcNum \
         AND procAdj.PatNum=procedurelog.PatNum AND procAdj.ProvNum=procedurelog.ProvNum AND procAdj.ClinicNum=procedurelog.ClinicNum \
         LEFT JOIN (SELECT SUM(COALESCE((CASE WHEN claimproc.Status IN (1,4,7) THEN claimproc.InsPayAmt WHEN claimproc.InsEstTotalOverride!=-1 \
         THEN claimproc.InsEstTotalOverride ELSE claimproc.InsPayEst END),0)*-1) InsPay,SUM(COALESCE((CASE WHEN claimproc.Status IN (1,4,7) \
         THEN claimproc.WriteOff WHEN claimproc.WriteOffEstOverride!=-1 THEN claimproc.WriteOffEstOverride WHEN claimproc.WriteOffEst!=-1 \
         THEN claimproc.WriteOffEst ELSE 0 END),0)*-1) WriteOff,claimproc.ProcNum FROM claimproc WHERE claimproc.Status!=2 {}\
         GROUP BY claimproc.ProcNum)procClaimProc ON procClaimProc.ProcNum=procedurelog.ProcNum \
         LEFT JOIN (SELECT SUM(paysplit.SplitAmt)*-1 SplitAmt,paysplit.ProcNum FROM paysplit WHERE paysplit.PayPlanNum=0 {}\
         GROUP BY paysplit.ProcNum)procSplit ON procSplit.ProcNum=procedurelog.ProcNum \
         UNION ALL SELECT adjustment.PatNum,adjustment.AdjAmt + COALESCE(adjSplit.SplitAmt,0) Fee,adjustment.AdjNum Num,payplanlink.LinkType,\
         payplanlink.PayPlanLinkNum,adjustment.ClinicNum,adjustment.ProvNum,'0','0','0',adjustment.AdjDate AS ProdDate FROM payplanlink \
         INNER JOIN adjustment ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType=1 \
         LEFT JOIN (SELECT SUM(COALESCE(paysplit.SplitAmt,0))*-1 SplitAmt,paysplit.AdjNum FROM paysplit WHERE paysplit.PayPlanNum=0 {}\
         GROUP BY paysplit.AdjNum)adjSplit ON adjSplit.AdjNum=adjustment.AdjNum) prodlink ON prodlink.PayPlanLinkNum=payplanlink.PayPlanLinkNum {}",
        fam.map(|f| format!("WHERE adjustment.PatNum IN ({f}) ")).unwrap_or_default(),
        f("AND claimproc.PatNum IN ("),
        f("AND paysplit.PatNum IN ("),
        f("AND paysplit.PatNum IN ("),
        fam.map(|f| format!("WHERE (payplan.Guarantor IN ({f}) OR payplan.PatNum IN ({f}))")).unwrap_or_default(),
    )
}

/// The aging panel at the top of the module (FillAging), from the guarantor's row after aging.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgingPanel {
    pub over90: f64,
    pub b61_90: f64,
    pub b31_60: f64,
    pub b0_30: f64,
    pub total: f64,
    pub ins_est: f64,
    pub balance: f64,
    /// The patient's estimated balance after insurance; none when the whole family is shown.
    pub pat_est_bal: Option<f64>,
    pub unearned: f64,
    /// BalancesDontSubtractIns: the labels read Balance, Ins Pending, After Ins.
    pub dont_subtract_ins: bool,
}

/// .NET's ARGB color as 0xRRGGBB.
pub fn rgb(argb: i32) -> u32 {
    (argb as u32) & 0xFF_FFFF
}

impl Session {
    pub fn aging_panel(&mut self, data: &AccountData, pat_num: i64, intermingled: bool) -> Result<AgingPanel> {
        let g = &data.family[0];
        let mut p = AgingPanel {
            over90: g.bal_over90,
            b61_90: g.bal_61_90,
            b31_60: g.bal_31_60,
            b0_30: g.bal_0_30,
            total: g.bal_total,
            ins_est: g.ins_est,
            balance: round_money(g.bal_total - g.ins_est),
            dont_subtract_ins: self.db.pref("BalancesDontSubtractIns")?.as_deref() == Some("1"),
            ..Default::default()
        };
        if !intermingled {
            let est: f64 = self.db.rows("SELECT COALESCE(SUM(inspayest+writeoff),0) FROM claimproc WHERE status = 0 AND PatNum=?", (pat_num,))?.first().map_or(0.0, |r| r[0].as_f64());
            let pat = data.family.iter().find(|x| x.pat_num == pat_num).map_or(0.0, |x| x.est_balance);
            p.pat_est_bal = Some(round_money(pat - est));
        }
        // Unearned money shown on the account: not the hidden kinds, only this family's splits.
        let hidden: Vec<i64> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|d| !d.item_value.is_empty()).map(|d| d.def_num).collect();
        let nums: Vec<String> = data.family.iter().map(|x| x.pat_num.to_string()).collect();
        let splits = self.db.select::<PaySplit>(&format!("WHERE PatNum IN ({}) AND UnearnedType != 0", nums.join(",")), ())?;
        p.unearned = round_money(splits.iter().filter(|x| !hidden.contains(&x.unearned_type)).map(|x| x.split_amt).sum());
        Ok(p)
    }

    /// DisplayFields.GetForCategory(AccountModule): the office's columns, or 24.3's defaults. Clinic columns only with
    /// clinics turned on.
    pub fn account_columns(&mut self) -> Result<Vec<(String, String, f32)>> {
        let mut fields: Vec<(String, String, f32)> = self
            .db
            .select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (DisplayFieldCategory::AccountModule.0,))?
            .into_iter()
            .map(|f| (f.internal_name.clone(), if f.description.is_empty() { f.internal_name } else { f.description }, f.column_width as f32))
            .collect();
        if fields.is_empty() {
            for (n, w) in [("Date", 65.0), ("Patient", 100.0), ("Prov", 40.0), ("Code", 46.0), ("Tth", 26.0), ("Description", 270.0), ("Charges", 60.0), ("Credits", 60.0), ("Balance", 60.0)] {
                fields.push((n.to_string(), n.to_string(), w));
            }
        }
        if self.db.pref("EasyNoClinics")?.as_deref() != Some("0") {
            fields.retain(|f| !f.0.to_lowercase().contains("clinic"));
        }
        Ok(fields)
    }

    /// The guarantor's urgent financial note (patient.FamFinUrgNote) and financial note (patientnote.FamFinancial).
    pub fn fin_notes(&mut self, guarantor: i64) -> Result<(String, String)> {
        let urgent = self.db.select_one::<Patient>(guarantor)?.map(|p| p.fam_fin_urg_note).unwrap_or_default();
        let fin = self.db.select::<PatientNote>("WHERE PatNum = ?", (guarantor,))?.pop().map(|n| n.fam_financial).unwrap_or_default();
        Ok((urgent, fin))
    }

    /// UpdateUrgFinNote: the guarantor's row.
    pub fn save_urgent_fin_note(&mut self, guarantor: i64, text: &str) -> Result<()> {
        let Some(old) = self.db.select_one::<Patient>(guarantor)? else { return Ok(()) };
        let new = Patient { fam_fin_urg_note: text.replace("\r\n", "\n").replace('\n', "\r\n"), ..old.clone() };
        self.db.update(&new, &old)?;
        Ok(())
    }

    /// UpdateFinNote (PatientNotes.Update): the family's financial note is kept on the guarantor's patient note.
    pub fn save_fin_note(&mut self, guarantor: i64, text: &str) -> Result<()> {
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        self.patient_note_rows(guarantor, guarantor)?;
        self.db.execute("UPDATE patientnote SET FamFinancial = ? WHERE patnum = ?", (text, guarantor))?;
        Ok(())
    }

    /// PatientNotes.Refresh's lazy inserts: the patient's and the guarantor's note rows.
    pub fn patient_note_rows(&mut self, pat_num: i64, guarantor: i64) -> Result<()> {
        for n in if pat_num == guarantor { vec![pat_num] } else { vec![pat_num, guarantor] } {
            if self.db.select::<PatientNote>("WHERE PatNum = ?", (n,))?.is_empty() {
                self.db.execute("INSERT INTO patientnote (PatNum,SecDateTEntry) VALUES(?,NOW()) ON DUPLICATE KEY UPDATE PatNum=?", (n, n))?;
            }
        }
        Ok(())
    }
}

/// The ledger grid (FillMain): the columns chosen, each row in its color, a line under the last row of each day.
pub fn account_grid(rows: &[AccountRow], columns: &[(String, String, f32)]) -> crate::grid::Grid {
    let cols: Vec<(&str, f32)> = columns.iter().map(|c| (c.1.as_str(), c.2)).collect();
    let mut g = crate::grid::Grid::new("", &cols);
    for (i, r) in rows.iter().enumerate() {
        let cells: Vec<crate::grid::Cell> = columns
            .iter()
            .map(|c| match c.0.as_str() {
                "Date" => r.date.clone(),
                "Patient" => r.patient.clone(),
                "Prov" => r.prov.clone(),
                "Clinic" | "ClinicDesc" => r.clinic.clone(),
                "Code" => r.proc_code.clone(),
                "Tth" => r.tth.clone(),
                "Description" => r.description.clone(),
                "Charges" => r.charges.clone(),
                "Credits" => r.credits.clone(),
                "Balance" => r.balance.clone(),
                "Signed" => r.signed.clone(),
                "Abbr" => r.abbr_desc.clone(),
                _ => String::new(),
            })
            .map(Into::into)
            .collect();
        let line = i == rows.len() - 1 || rows[i].date_time != rows[i + 1].date_time;
        let row = g.add(cells);
        row.text_color = Some(rgb(r.color));
        row.line_below = line;
        row.key = i as i64;
    }
    g
}

/// The family grid (FillGridAcctPat): each patient and balance, the guarantor and the family in bold.
pub fn family_grid(patients: &[PatientBalance]) -> crate::grid::Grid {
    let mut g = crate::grid::Grid::new("Patients", &[("Patient", 105.0), ("Bal", 49.0)]);
    let last = patients.len().saturating_sub(1);
    for (i, p) in patients.iter().enumerate() {
        let row = g.add(crate::grid::cells([p.name.clone(), f2(p.balance)]));
        row.bold = i == 0 || i == last;
        row.key = p.pat_num;
    }
    g
}

/// The running balance down the rows (claims show none, statements keep their blank).
pub(crate) fn running_balances(rows: &mut [AccountRow]) {
    let mut bal = 0.0;
    for r in rows.iter_mut() {
        bal = round_money(bal + r.charges_d - r.credits_d);
        r.balance_d = bal;
        if !r.claim_payment && r.claim_num != 0 {
            r.balance = String::new();
        } else if r.statement_num == 0 {
            r.balance = n2(bal);
        }
    }
}

/// Removes the rows outside the dates, going backwards; the last balance before the range becomes a Balance Forward
/// row (not when it would be the only row and is zero). Returns that balance (0 when none).
pub(crate) fn range_with_forward(rows: &mut Vec<AccountRow>, from_dt: NaiveDateTime, to_dt: NaiveDateTime, pat_num: i64) -> f64 {
    let mut forward: Option<(f64, i64)> = None;
    let mut i = rows.len();
    while i > 0 {
        i -= 1;
        if rows[i].date_time > to_dt {
            rows.remove(i);
        } else if rows[i].date_time < from_dt {
            if forward.is_none() {
                forward = Some((rows[i].balance_d, rows[i].pat_num));
            }
            rows.remove(i);
        }
    }
    if let Some((f, _)) = forward {
        if !rows.is_empty() || round_money(f) != 0.0 {
            rows.insert(0, AccountRow { balance: n2(f), balance_d: f, color: -16777216, description: "Balance Forward".into(), pat_num, date_time: cd_model::table::MIN_DATETIME, ..Default::default() });
        }
        return f;
    }
    0.0
}
