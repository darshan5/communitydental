//! A statement's data set (AccountModules.GetAccount with a statement): the family's ledger with 24.3's statement
//! flags (the procedure breakdown, payment and adjustment notes by the Statement preferences, the statement itself
//! left out), sorted by patient unless intermingled, each patient's rows in a table of their own with its balance
//! and balance forward (the non-patients with no balance left out), the patient balances, the payment plan
//! tables, the future appointments (GetApptTable) and the misc values (GetMisc).
use crate::account::{self, AccountRow, Opts, PatientBalance};
use crate::format::currency;
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{NaiveDateTime, NaiveTime};

#[derive(Clone, Debug, Default)]
pub struct StmtData {
    /// The family as loaded before aging (24.3 keeps those objects).
    pub family: Vec<Patient>,
    /// The account tables in order: "account" (None) or "account{PatNum}".
    pub accounts: Vec<(Option<i64>, Vec<AccountRow>)>,
    pub patients: Vec<PatientBalance>,
    pub pay_plans: Vec<AccountRow>,
    pub dyn_pay_plans: Vec<AccountRow>,
    /// (descript, PatNum).
    pub appts: Vec<(String, i64)>,
    /// (descript, value).
    pub misc: Vec<(String, String)>,
    /// Made by GetSuperFamAccount, which removes the account and payment plan tables and adds them again last.
    pub super_order: bool,
}

impl StmtData {
    pub fn misc_value(&self, name: &str) -> String {
        self.misc.iter().find(|(d, _)| d == name).map(|(_, v)| v.clone()).unwrap_or_default()
    }
}

/// SortRowsForStatmentPrinting: by patient first (a row of no patient sorts by the rest), then as the module sorts.
fn statement_compare(x: &AccountRow, y: &AccountRow) -> std::cmp::Ordering {
    if x.pat_num != y.pat_num && x.pat_num != 0 && y.pat_num != 0 {
        return x.pat_num.cmp(&y.pat_num);
    }
    account::compare_rows(x, y)
}

/// Removes the rows outside the dates (going backwards) and puts the balance forward first; returns the forward
/// balance found, with the patient of the row it came from.
fn range(rows: &mut Vec<AccountRow>, from: NaiveDateTime, to: NaiveDateTime) -> Option<(f64, i64)> {
    let mut forward = None;
    let mut i = rows.len();
    while i > 0 {
        i -= 1;
        if rows[i].date_time > to {
            rows.remove(i);
        } else if rows[i].date_time < from {
            if forward.is_none() {
                forward = Some((rows[i].balance_d, rows[i].pat_num));
            }
            rows.remove(i);
        }
    }
    forward
}

fn forward_row(amt: f64, pat_num: i64) -> AccountRow {
    AccountRow { balance: account::n2(amt), balance_d: amt, color: -16777216, description: "Balance Forward".into(), pat_num, date_time: cd_model::table::MIN_DATETIME, proc_num: 0, ..Default::default() }
}

impl Session {
    /// AccountModules.GetAccount(patNum, statement): ordinary statements (not invoices, receipts, limited or super
    /// family statements). Runs aging first when asked, as 24.3 does.
    pub fn statement_data(&mut self, st: &Statement, compute_aging: bool) -> Result<StmtData> {
        // GetStatementDataSet: super family and Limited (Custom) statements go through GetSuperFamAccount.
        if st.super_family != 0 || st.limited_custom_family.0 != 0 {
            return self.statement_super_data(st, compute_aging, false, None);
        }
        self.statement_data_one(st, compute_aging, false)
    }

    /// AccountModules.GetSuperFamAccount: GetAccount for each patient (Limited (Custom): the statement's linked
    /// patients, each alone; else the super family's guarantors that allow super billing, intermingled), every row
    /// given that patient's number, all the rows sorted together by patient and date with the balances run again.
    pub(crate) fn statement_super_data(&mut self, st: &Statement, compute_aging: bool, lname: bool, list: Option<Vec<Patient>>) -> Result<StmtData> {
        let custom = st.limited_custom_family.0 != 0;
        let mut include_family_appts = false;
        let pats: Vec<Patient> = match list {
            Some(l) => l,
            None if st.statement_num > 0 && custom => {
                let nums: Vec<String> = self.db.rows(&format!("SELECT FKey FROM stmtlink WHERE StatementNum={} AND StmtLinkType=5", st.statement_num), ())?.iter().map(|r| r[0].as_i64().to_string()).collect();
                if nums.is_empty() { vec![] } else { self.db.query::<Patient>(&format!("SELECT * FROM patient WHERE PatNum IN ({}) ", nums.join(",")), ())? }
            }
            None => {
                include_family_appts = true;
                let mut l = if st.is_invoice {
                    self.db.select_one::<Patient>(st.super_family)?.into_iter().collect::<Vec<_>>()
                } else if st.super_family == 0 {
                    vec![]
                } else {
                    self.db.query::<Patient>(&format!("SELECT DISTINCT * FROM patient WHERE SuperFamily={} AND PatStatus!=4 AND PatNum=Guarantor", st.super_family), ())?
                };
                l.retain(|p| p.has_super_billing);
                l
            }
        };
        let mut out = StmtData::default();
        let mut rows: Vec<AccountRow> = vec![];
        for p in &pats {
            let mut one = st.clone();
            one.pat_num = p.pat_num;
            one.super_family = 0;
            one.limited_custom_family = cd_model::EnumLimitedCustomFamily(0);
            if !custom {
                one.intermingled = true;
                one.single_patient = false;
            } else {
                one.intermingled = false;
                one.single_patient = true;
                one.is_invoice = false;
            }
            let _ = include_family_appts;
            let d = self.statement_data_one(&one, compute_aging, lname)?;
            for (_, rs) in d.accounts {
                for mut r in rs {
                    r.pat_num = p.pat_num;
                    rows.push(r);
                }
            }
            if out.family.is_empty() {
                out.family = d.family;
            }
            out.patients.extend(d.patients);
            out.pay_plans.extend(d.pay_plans);
            out.dyn_pay_plans.extend(d.dyn_pay_plans);
            out.appts.extend(d.appts);
            out.misc.extend(d.misc);
        }
        crate::dotnet_sort::sort_by(&mut rows, statement_compare);
        let mut bal = 0.0;
        let mut prev = 0i64;
        for r in rows.iter_mut() {
            if r.pat_num != prev {
                bal = 0.0;
                prev = r.pat_num;
                if r.description == "Balance Forward" {
                    bal = r.balance_d;
                }
            }
            bal += r.charges_d;
            bal -= r.credits_d;
            r.balance_d = bal;
            if !r.claim_payment && r.claim_num != 0 {
                r.balance = String::new();
            } else if r.statement_num == 0 {
                r.balance = account::n2(bal);
            }
        }
        // The payment plan rows: by patient (as text) then date, the balance run over them all.
        let mut idx: Vec<usize> = (0..out.pay_plans.len()).collect();
        idx.sort_by(|a, b| {
            let (x, y) = (&out.pay_plans[*a], &out.pay_plans[*b]);
            x.pat_num.to_string().cmp(&y.pat_num.to_string()).then(x.date_time.cmp(&y.date_time))
        });
        let mut plans: Vec<AccountRow> = idx.into_iter().map(|i| out.pay_plans[i].clone()).collect();
        let mut plan_bal = 0.0;
        for r in plans.iter_mut() {
            plan_bal += r.charges_d;
            plan_bal -= r.credits_d;
            if r.pay_num == 0 && r.pay_plan_charge_num == 0 {
                r.balance_d = 0.0;
                r.balance = String::new();
            } else {
                r.balance_d = plan_bal;
                r.balance = account::n2(plan_bal);
            }
        }
        out.pay_plans = plans;
        out.accounts = vec![(None, rows)];
        out.super_order = true;
        Ok(out)
    }

    fn statement_data_one(&mut self, st: &Statement, compute_aging: bool, lname: bool) -> Result<StmtData> {
        let limited = st.statement_type == "LimitedStatement";
        // Statement.ListProcNums and the other lists (from the statement's links).
        let lim = if limited && st.statement_num > 0 {
            let links = |s: &mut Session, t: i64| -> Result<Vec<i64>> {
                Ok(s.db.rows(&format!("SELECT FKey FROM stmtlink WHERE StatementNum={} AND StmtLinkType={t}", st.statement_num), ())?.iter().map(|r| r[0].as_i64()).collect())
            };
            let procs = links(self, 0)?;
            let splits = links(self, 1)?;
            let adjs = links(self, 2)?;
            let claims = links(self, 3)?;
            let charges = links(self, 4)?;
            account::Limited::of(&procs, &adjs, &splits, &claims, &charges)
        } else {
            account::Limited::default()
        };
        let pat_num = if !st.single_patient && st.intermingled { self.db.select_one::<Patient>(st.pat_num)?.map_or(st.pat_num, |p| p.guarantor) } else { st.pat_num };
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let mut family = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY CASE WHEN PatNum = Guarantor THEN 0 ELSE 1 END, Birthdate", (pat.guarantor,))?;
        if family.is_empty() {
            family.push(pat.clone());
        }
        let loaded = family.clone();
        let pref = |s: &mut Session, n: &str| -> Result<bool> { Ok(s.db.pref(n)?.as_deref() == Some("1")) };
        let breakdown = !st.is_invoice && pref(self, "StatementShowProcBreakdown")?;
        let opts = Opts {
            statement: true,
            proc_breakdown: breakdown,
            adj_pat_paid: breakdown,
            adj_notes: pref(self, "StatementShowAdjNotes")?,
            pay_notes: pref(self, "StatementShowNotes")?,
            exclude_statement: st.statement_num,
            show_hidden_splits: st.is_receipt,
            invoice: st.is_invoice,
            limited,
            statement_num: st.statement_num,
            lname,
        };
        let (family, mut rows, labs) = self.account_rows(&pat, family, opts, compute_aging, pat.pat_num, &lim)?;
        // Invoices and limited statements have no payment plan tables (24.3 gives GetPayPlansForStatement no plans).
        let (pay_plans, pay_plan_due, dyn_pay_plans, dyn_due) = if st.is_invoice || limited { (vec![], 0.0, vec![], 0.0) } else { self.statement_pay_plans(st, &pat, &family)? };
        if !st.intermingled {
            crate::dotnet_sort::sort_by(&mut rows, statement_compare);
        } else {
            crate::dotnet_sort::sort_by(&mut rows, account::compare_rows);
        }
        for lab in labs {
            if let Some(i) = rows.iter().position(|r| r.proc_num == lab.proc_num_lab) {
                rows.insert(i + 1, lab);
            }
        }
        // Invoices and limited statements don't have all the rows, so the balances aren't saved.
        let patients = self.patient_balances(&family, &rows, !st.is_invoice && !limited)?;
        let from = st.date_range_from.and_time(NaiveTime::MIN);
        let to = st.date_range_to.and_time(NaiveTime::MIN);
        let mut accounts = vec![];
        let mut balance_forward = 0.0;
        if st.single_patient || st.intermingled {
            if st.single_patient {
                let has_super_billing = loaded[0].has_super_billing;
                rows.retain(|r| !(r.super_family != 0 && !has_super_billing));
                rows.retain(|r| !(r.super_family == 0 && r.pat_num != pat_num));
            }
            account::running_balances(&mut rows);
            // Limited statements have no balance forward (nor any rows dropped by date).
            if limited {
            } else if let Some((f, _)) = range(&mut rows, from, to) {
                balance_forward = f;
                if !rows.is_empty() || crate::format::round_money(f) != 0.0 {
                    rows.insert(0, forward_row(f, pat.guarantor));
                }
            }
            accounts.push((None, rows));
        } else {
            for (p, member) in loaded.iter().enumerate() {
                let mut mine: Vec<AccountRow> = rows.iter().filter(|r| r.pat_num == member.pat_num).cloned().collect();
                account::running_balances(&mut mine);
                if limited {
                } else if let Some((f, pnum)) = range(&mut mine, from, to) {
                    balance_forward = f;
                    if !mine.is_empty() || crate::format::round_money(f) != 0.0 {
                        mine.insert(0, forward_row(f, pnum));
                    }
                }
                if p > 0 && st.statement_num > 0 && member.pat_status != PatientStatus::Patient && member.est_balance == 0.0 {
                    continue;
                }
                accounts.push((Some(member.pat_num), mine));
            }
        }
        let appts = self.statement_appts(&loaded, st.single_patient, pat_num)?;
        let limited_procs: Option<String> = if limited {
            Some(accounts.iter().flat_map(|(_, rs)| rs.iter()).map(|r| r.proc_num).filter(|n| *n != 0).map(|n| n.to_string()).collect::<Vec<_>>().join(","))
        } else {
            None
        };
        let misc = self.statement_misc(&loaded, pat_num, pay_plan_due, dyn_due, balance_forward, limited_procs)?;
        Ok(StmtData { family: loaded, accounts, patients, pay_plans, dyn_pay_plans, appts, misc, super_order: false })
    }

    /// GetApptTable: the future appointments (not broken, notes or unscheduled), by patient and time.
    fn statement_appts(&mut self, family: &[Patient], single: bool, pat_num: i64) -> Result<Vec<(String, i64)>> {
        let now = chrono::Local::now().naive_local().format("%Y-%m-%d %H:%M:%S").to_string();
        let who = if single { format!("PatNum ={pat_num}") } else { family.iter().map(|p| format!("PatNum ={} ", p.pat_num)).collect::<Vec<_>>().join("OR ") };
        let sql = format!("SELECT AptDateTime,PatNum,ProcDescript FROM appointment WHERE AptDateTime > '{now}' AND AptStatus !=5 AND AptStatus !=7 AND AptStatus !=8 AND AptStatus !=3 AND ({who}) ORDER BY PatNum,AptDateTime");
        let mut out = vec![];
        for r in self.db.rows(&sql, ())? {
            let pat = r[1].as_i64();
            let t = r[0].as_date_time();
            let name = match family.iter().find(|p| p.pat_num == pat) {
                Some(p) => crate::format::patient_fl(p),
                None => self.db.select_one::<Patient>(pat)?.map(|p| crate::format::patient_fl(&p)).unwrap_or_default(),
            };
            out.push((format!("{}:  {},  {},  {},  {}", name, t.format("%A"), crate::format::short_date_raw(t.date()), crate::format::short_time(t), r[2].as_str()), pat));
        }
        Ok(out)
    }

    /// GetMisc.
    fn statement_misc(&mut self, family: &[Patient], pat_num: i64, pay_plan_due: f64, dyn_due: f64, forward: f64, limited_procs: Option<String>) -> Result<Vec<(String, String)>> {
        let fam_fin = self.db.rows("SELECT FamFinancial FROM patientnote WHERE patnum = ?", (family[0].pat_num,))?;
        let fam_fin = if fam_fin.len() == 1 { fam_fin[0][0].as_str() } else { String::new() };
        // patInsEst: the patient's, or a limited statement's procedures' (a row with no name when it has none).
        let (ins_name, ins) = match &limited_procs {
            Some(p) if p.is_empty() => (String::new(), String::new()),
            Some(p) => {
                let r = self.db.rows_text(&format!("SELECT COALESCE(SUM(inspayest+writeoff),0) FROM claimproc WHERE status = 0 AND ProcNum IN ({p})"))?;
                ("patInsEst".to_string(), r.first().map(|r| r[0].as_str()).unwrap_or_default())
            }
            None => {
                let r = self.db.rows_text(&format!("SELECT COALESCE(SUM(inspayest+writeoff),0) FROM claimproc WHERE status = 0 AND PatNum={pat_num}"))?;
                ("patInsEst".to_string(), r.first().map(|r| r[0].as_str()).unwrap_or_default())
            }
        };
        let who = family.iter().map(|p| format!("PatNum= {}", p.pat_num)).collect::<Vec<_>>().join(" OR ");
        let unearned = self.db.rows(&format!("SELECT SUM(SplitAmt) FROM paysplit WHERE UnearnedType>0 AND ({who})"), ())?;
        let unearned = unearned.first().map(|r| r[0].as_f64()).unwrap_or(0.0);
        Ok(vec![
            ("FamFinancial".into(), fam_fin),
            ("patientPayPlanDue".into(), account::f2(pay_plan_due)),
            ("dynamicPayPlanDue".into(), account::f2(dyn_due)),
            ("payPlanDue".into(), account::f2(dyn_due + pay_plan_due)),
            ("balanceForward".into(), account::f2(forward)),
            (ins_name, ins),
            ("unearnedIncome".into(), dotnet_double(unearned)),
        ])
    }

    /// GetPayPlansForStatement for the patient plans and the dynamic ones: (rows, amount due) of each.
    fn statement_pay_plans(&mut self, st: &Statement, pat: &Patient, family: &[Patient]) -> Result<(Vec<AccountRow>, f64, Vec<AccountRow>, f64)> {
        let fam = family.iter().map(|p| p.pat_num.to_string()).collect::<Vec<_>>().join(",");
        let plans = self.db.rows(
            &format!(
                "SELECT SUM(COALESCE(payplancharge.Principal,0)) principal_,SUM(COALESCE(payplancharge.Interest,0)) interest_,\
                 payplan.Guarantor,payplan.PatNum,payplan.PayPlanNum,payplan.PlanNum,payplan.IsClosed,payplan.IsDynamic \
                 FROM payplan LEFT JOIN payplancharge ON payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=0 \
                 WHERE payplan.PatNum IN ({fam}) OR payplan.Guarantor IN ({fam}) GROUP BY payplan.PayPlanNum"
            ),
            (),
        )?;
        let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.trim().parse().ok()).unwrap_or(1);
        let advance: i64 = self.db.pref("PayPlansBillInAdvanceDays")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let from = st.date_range_from.and_time(NaiveTime::MIN);
        let to = st.date_range_to.and_time(NaiveTime::MIN);
        // The patient plans' table, then the dynamic plans' (isForDynamic), each with its amount due.
        let mut tables: Vec<(Vec<AccountRow>, f64)> = vec![];
        for dynamic in [false, true] {
        let mut out = vec![];
        let mut due = 0.0;
        for r in &plans {
            if (r[7].as_i64() != 0) != dynamic {
                continue;
            }
            let num = r[4].as_i64();
            // SetPrincipalAndInterestForDynamicPayPlans: a dynamic plan's principal and interest include what is
            // still expected.
            let (princ, interest) = if dynamic {
                match self.db.select_one::<PayPlan>(num)? {
                    Some(plan) => self.dyn_principal_interest(&plan)?,
                    None => (r[0].as_f64(), r[1].as_f64()),
                }
            } else {
                (r[0].as_f64(), r[1].as_f64())
            };
            let mut bal = princ + interest;
            bal -= self.db.rows("SELECT COALESCE(SUM(SplitAmt),0) FROM paysplit WHERE PayPlanNum = ?", (num,))?[0][0].as_f64();
            bal -= self.db.rows(&format!("SELECT COALESCE(SUM(InsPayAmt),0) FROM claimproc WHERE PayPlanNum = {num} AND PatNum IN ({fam}) AND Status IN (1,4,5) AND (WriteOff!=0 OR InsPayAmt!=0)"), ())?[0][0].as_f64();
            let bal = crate::format::round_money(bal);
            if r[6].as_i64() == 1 && (version == 2 || bal == 0.0) {
                continue;
            }
            if r[5].as_i64() != 0 {
                continue;
            }
            let plan_pat = r[3].as_i64();
            let guar = r[2].as_i64();
            if st.single_patient && guar != pat.pat_num && plan_pat != pat.pat_num {
                continue;
            }
            let mut d = format!("Payment Plan.\r\n{} {}\r\n", if dynamic { "Total Estimated Principal:" } else { "Original Loan Principal:" }, currency(princ));
            if interest != 0.0 {
                d += &format!("{} {}\r\n", if dynamic { "Total Estimated Interest:" } else { "Total Interest:" }, currency(interest));
            }
            d += &format!("Amount Remaining: {}", currency(bal));
            let name = match family.iter().find(|p| p.pat_num == plan_pat) {
                Some(p) => crate::format::patient_lf(p),
                None => self.db.select_one::<Patient>(plan_pat)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default(),
            };
            d += &format!("\r\nPatient: {name}");
            if !family.iter().any(|p| p.pat_num == guar) {
                d += &format!("\r\nGuarantor: {}", self.db.select_one::<Patient>(guar)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default());
            }
            out.push(AccountRow { color: -16777216, description: d, pat_num: plan_pat, pay_plan_num: num, date_time: cd_model::table::MIN_DATETIME, ..Default::default() });
            let mut amort = self.pay_plan_amort(num)?;
            // PayPlansBillInAdvanceDays can't be used with dynamic plans.
            let until = if dynamic { to } else { to + chrono::Duration::days(advance) };
            amort.retain(|a| a.date_time <= until);
            if let Some(last) = amort.last() {
                due += last.balance_d;
            }
            amort.retain(|a| a.date_time >= from);
            for mut a in amort {
                a.pay_plan_num = num;
                a.proc_code = String::new();
                a.color = -16777216;
                out.push(a);
            }
        }
        tables.push((out, due));
        }
        let (dyn_rows, dyn_due) = tables.pop().unwrap_or_default();
        let (out, due) = tables.pop().unwrap_or_default();
        Ok((out, due, dyn_rows, dyn_due))
    }

    /// GetPayPlanAmortTable for a patient payment plan: its charges due (numbered #1, #2...) and the payments on it,
    /// sorted as the ledger, with the running balance.
    fn pay_plan_amort(&mut self, num: i64) -> Result<Vec<AccountRow>> {
        let provs: std::collections::HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let prov = |n: i64| provs.get(&n).cloned().unwrap_or_default();
        let mut rows = vec![];
        for r in self.db.rows("SELECT ChargeDate,Interest,Note,PayPlanChargeNum,Principal,ProvNum,PatNum FROM payplancharge WHERE PayPlanNum = ? AND ChargeType = 0", (num,))? {
            let interest = r[1].as_f64();
            let total = r[4].as_f64() + interest;
            let date = r[0].as_date_time();
            let mut d = String::new();
            if interest != 0.0 {
                d += &format!("Interest: {}", account::n2(interest));
            }
            let note = r[2].as_str();
            if !note.is_empty() {
                if !d.is_empty() {
                    d += "  ";
                }
                d += &note;
            }
            rows.push(AccountRow {
                charges_d: total,
                charges: account::n2(total),
                date_time: date,
                date: crate::format::short_date_raw(date.date()),
                description: d,
                pat_num: r[6].as_i64(),
                pay_plan_charge_num: r[3].as_i64(),
                proc_code: "PPcharge".into(),
                prov: prov(r[5].as_i64()),
                ..Default::default()
            });
        }
        let defs: std::collections::HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::PaymentTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        for r in self.db.rows("SELECT CheckNum,DatePay,paysplit.PatNum,PayAmt,paysplit.PayNum,PayType,ProvNum,SplitAmt FROM paysplit LEFT JOIN payment ON paysplit.PayNum=payment.PayNum WHERE paysplit.PayPlanNum = ?", (num,))? {
            let amt = r[7].as_f64();
            let date = r[1].as_date_time();
            let mut d = defs.get(&r[5].as_i64()).cloned().unwrap_or_default();
            let check = r[0].as_str();
            if !check.is_empty() {
                d += &format!(" #{check}");
            }
            let pay_amt = r[3].as_f64();
            d += &format!(" {}", currency(pay_amt));
            if crate::format::round_money(pay_amt) != crate::format::round_money(amt) {
                d += " (split)";
            }
            rows.push(AccountRow {
                credits_d: amt,
                credits: account::n2(amt),
                date_time: date,
                date: crate::format::short_date_raw(date.date()),
                description: d,
                pat_num: r[2].as_i64(),
                pay_num: r[4].as_i64(),
                proc_code: "Pay".into(),
                prov: prov(r[6].as_i64()),
                ..Default::default()
            });
        }
        crate::dotnet_sort::sort_by(&mut rows, account::compare_rows);
        let mut n = 1;
        for r in rows.iter_mut().filter(|r| r.pay_plan_charge_num != 0) {
            r.description = format!("#{n} {}", r.description);
            n += 1;
        }
        let mut bal = 0.0;
        for r in rows.iter_mut() {
            bal = crate::format::round_money(bal + r.charges_d - r.credits_d);
            r.balance_d = bal;
            r.balance = account::n2(bal);
        }
        Ok(rows)
    }
}

/// double.ToString(): no decimals for a whole number.
fn dotnet_double(x: f64) -> String {
    if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{x}") }
}

/// The data set as the reference program prints it (each table's rows, the columns that matter, by name).
pub fn dump(d: &StmtData) -> String {
    let mut out = String::new();
    let esc = |s: &str| s.replace('\r', "\\r").replace('\n', "\\n");
    let dec = |x: f64| format!("{:.2}", x);
    let row_line = |r: &AccountRow| {
        let cols = [
            ("AdjNum", r.adj_num.to_string()),
            ("ClaimNum", r.claim_num.to_string()),
            ("ClaimPaymentNum", if r.claim_payment { "1".into() } else { "0".into() }),
            ("DateTime", r.date_time.format("%Y-%m-%d %H:%M:%S").to_string()),
            ("PatNum", r.pat_num.to_string()),
            ("PayNum", r.pay_num.to_string()),
            ("PayPlanChargeNum", r.pay_plan_charge_num.to_string()),
            ("PayPlanNum", r.pay_plan_num.to_string()),
            ("ProcCode", r.proc_code.clone()),
            ("ProcNum", r.proc_num.to_string()),
            ("StatementNum", r.statement_num.to_string()),
            ("balance", r.balance.clone()),
            ("balanceDouble", dec(r.balance_d)),
            ("charges", r.charges.clone()),
            ("chargesDouble", dec(r.charges_d)),
            ("colorText", r.color.to_string()),
            ("credits", r.credits.clone()),
            ("creditsDouble", dec(r.credits_d)),
            ("date", r.date.clone()),
            ("description", esc(&r.description)),
            ("patient", r.patient.clone()),
            ("prov", r.prov.clone()),
            ("tth", r.tth.clone()),
        ];
        cols.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("|")
    };
    let mut plans = format!("== payplan ({})\n", d.pay_plans.len());
    for r in &d.pay_plans {
        plans += &format!("{}\n", row_line(r));
    }
    let mut accounts = String::new();
    for (pat, rows) in &d.accounts {
        accounts += &format!("== account{} ({})\n", pat.map(|n| n.to_string()).unwrap_or_default(), rows.len());
        for r in rows {
            accounts += &format!("{}\n", row_line(r));
        }
    }
    if !d.super_order {
        out += &plans;
    }
    out += &format!("== dynamicPayPlan ({})\n", d.dyn_pay_plans.len());
    for r in &d.dyn_pay_plans {
        out += &format!("{}\n", row_line(r));
    }
    out += &format!("== patient ({})\n", d.patients.len());
    for p in &d.patients {
        out += &format!("PatNum={}|balance={}|balanceDouble={}|name={}\n", p.pat_num, account::f2(p.balance), dec(p.balance), p.name);
    }
    if !d.super_order {
        out += &accounts;
    }
    out += &format!("== appts ({})\n", d.appts.len());
    for (a, p) in &d.appts {
        out += &format!("PatNum={p}|descript={a}\n");
    }
    out += &format!("== misc ({})\n", d.misc.len());
    for (a, v) in &d.misc {
        out += &format!("descript={a}|value={}\n", esc(v));
    }
    if d.super_order {
        out += &accounts;
        out += &plans;
    }
    out
}
