//! The last DatabaseMaintenances methods ported from 24.3 by hand: deposits, fees, insurance plans, patient fields,
//! patients, payment splits, procedures, program properties, providers, recalls, referrals, tasks, time cards and
//! the tooth chart.
use super::checks::{count, exec, join, longs, pref_long};
use super::checks2::{date_of, line};
use super::checks4::{insert_logs, log as dlog, Log};
use super::DbmMode;
use crate::format::{currency, name_fl, short_date_raw};
use crate::{Error, Result, Session};
use cd_model::*;

/// The methods ported here.
pub const BUILT: &[&str] = &[
    "DepositsWithIncorrectAmount",
    "FeeDeleteDuplicates",
    "FeeDeleteForInvalidProc",
    "InsPlanInvalidCarrier",
    "PatFieldsDeleteDuplicates",
    "PatientInvalidSuperFamilyHead",
    "PatientUnDeleteWithBalance",
    "PaySplitTransfersWithNoUnearnedType",
    "PaySplitUnearnedAttachedToCompletedProcedures",
    "PaySplitWithInvalidPayNum",
    "ProcedurecodeFixDuplicateProcedureCodes",
    "ProcedurelogBaseUnitsZero",
    "ProcedurelogCodeNumInvalid",
    "ProcedurelogFixInvalidToothranges",
    "ProcedurelogNotCompletedAttachedToReceivedClaimprocOrPaySplitOrAdj",
    "ProcedurelogToothNums",
    "ProcedurelogTpAttachedToClaim",
    "ProgramPropertiesMissingForClinic",
    "ProviderHiddenOnAppointmentView",
    "ProviderMissingFromDB",
    "RecallDuplicatesWarn",
    "RefAttachesWithDuplicateOrder",
    "SmsFromMobilesInvalidClinicNum",
    "SummaryOfCaresWithoutReferralsAttached",
    "TaskListsWithCircularParentChild",
    "TimeCardRuleEmployeeNumInvalid",
    "ToothChartInvalidDrawingSegments",
    "ToothChartInvalidInitialTypes",
];

type Row = Vec<cd_model::table::Val>;

/// Double.ToString("n"): grouped, two decimals.
fn n2(x: f64) -> String {
    currency(x).replace('$', "").replace('(', "-").replace(')', "")
}

/// Patients.GetNameFLnoPref.
fn name_fl_no_pref(last: &str, first: &str, middle: &str) -> String {
    let mut s = first.to_string();
    let space = |s: &mut String| {
        if !s.is_empty() && !s.ends_with(' ') {
            s.push(' ');
        }
    };
    if !middle.trim().is_empty() {
        space(&mut s);
        s += middle;
    }
    space(&mut s);
    s + last
}

/// One procedure line of the "not complete" break downs (ProcedureLite.ToString).
fn proc_line(r: &Row, cols: &[&str], lab: bool) -> String {
    let c = |n: &str| cols.iter().position(|x| x.eq_ignore_ascii_case(n)).map(|i| r[i].clone()).unwrap_or(cd_model::table::Val::Str(String::new()));
    let status = ProcStat(c("ProcStatus").as_i64());
    format!(
        "{} {} on {} (ProcNum:{}) has a status of '{}'",
        if lab { "      ^^Lab Fee" } else { "    Procedure" },
        c("ProcCode").as_str(),
        short_date_raw(date_of(&c("ProcDate"))),
        c("ProcNum").as_i64(),
        if status.0 == 0 { "0".to_string() } else { status.name().to_string() }
    )
}

pub fn run(s: &mut Session, name: &str, verbose: bool, mode: DbmMode) -> Result<String> {
    let mut log = String::new();
    match name {
        "DepositsWithIncorrectAmount" => {
            let rows = s.db.rows_text(
                "SELECT deposit.DepositNum,deposit.Amount,deposit.DateDeposit,SUM(payments.amt) _sum\r\n\t\t\t\tFROM deposit\r\n\t\t\t\tINNER JOIN (\r\n\t\t\t\t\tSELECT payment.DepositNum,payment.PayAmt amt\r\n\t\t\t\t\tFROM payment\r\n\t\t\t\t\tUNION ALL\r\n\t\t\t\t\tSELECT claimpayment.DepositNum,claimpayment.CheckAmt amt\r\n\t\t\t\t\tFROM claimpayment\r\n\t\t\t\t) payments ON payments.DepositNum=deposit.DepositNum\r\n\t\t\t\tGROUP BY deposit.DepositNum\r\n\t\t\t\tHAVING ROUND(_sum,2) != ROUND(deposit.Amount,2)\r\n\t\t\t\tORDER BY deposit.DateDeposit,deposit.DepositNum",
            )?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("Deposit sums found incorrect: {}", rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    log += "\r\n";
                    if !rows.is_empty() {
                        log += "   Manual fix needed.  Double click to see a break down.\r\n";
                    }
                }
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += ", including:\r\n";
                        for r in &rows {
                            log += &format!("   Deposit Date: {}, Current Sum: {}, Expected Sum:{}\r\n", short_date_raw(date_of(&r[2])), currency(r[1].as_f64()), currency(r[3].as_f64()));
                        }
                        log += "   They need to be fixed manually.\r\n";
                    }
                }
            }
        }
        "FeeDeleteDuplicates" => {
            let rows = s.db.rows_text("SELECT FeeNum,FeeSched,CodeNum,Amount,ClinicNum,ProvNum FROM fee GROUP BY FeeSched,CodeNum,ClinicNum,ProvNum HAVING COUNT(CodeNum)>1")?;
            let n = rows.len();
            match mode {
                DbmMode::Check => {
                    if n > 0 || verbose {
                        log += &format!("Procedure codes with duplicate fee entries: {n}\r\n   Double click to see a break down.\r\n");
                    }
                }
                DbmMode::Breakdown => {
                    let mut sb = "The following procedure codes have duplicate fee entries.  Verify that the following amounts are correct:\r\n".to_string();
                    for r in &rows {
                        let desc = s.db.rows_text(&format!("SELECT Description,IsHidden FROM feesched WHERE FeeSchedNum={}", r[1].as_i64()))?.first().map_or(String::new(), |f| format!("{}{}", f[0].as_str(), if f[1].as_i64() != 0 { " (hidden)" } else { "" }));
                        let code = if r[2].as_i64() == 0 {
                            String::new()
                        } else {
                            match s.db.rows_text(&format!("SELECT ProcCode FROM procedurecode WHERE CodeNum={}", r[2].as_i64()))?.first() {
                                Some(c) => c[0].as_str(),
                                None => return Err(Error("Missing codenum".into())),
                            }
                        };
                        sb += &format!("Fee Schedule: {desc} - Code: {code} - Amount: {}\r\n", n2(r[3].as_f64()));
                    }
                    if n > 0 || verbose {
                        log += &sb;
                    }
                }
                DbmMode::Fix => {
                    let mut fixed = 0;
                    let mut logs = vec![];
                    for r in &rows {
                        let nums = longs(s, &format!("SELECT FeeNum FROM fee WHERE FeeSched={} AND CodeNum={} AND ClinicNum={} AND ProvNum={} AND FeeNum!={}", r[1].as_str(), r[2].as_str(), r[4].as_str(), r[5].as_str(), r[0].as_str()))?;
                        crate::fee_groups::delete_many(&mut s.db, &nums, true)?;
                        logs.extend(nums.iter().map(|k| dlog(*k, DbmLogFKeyType::Fee, DbmLogActionType::Delete, "Deleted fee from FeeDeleteDuplicates.")));
                        fixed += nums.len();
                    }
                    if fixed > 0 || verbose {
                        log += &format!("Duplicate fees deleted: {fixed}\r\n");
                        insert_logs(s, name, &logs)?;
                    }
                }
            }
        }
        "FeeDeleteForInvalidProc" => {
            let rows = s.db.rows_text("SELECT FeeNum,FeeSched,fee.CodeNum AS 'CodeNum' FROM fee \r\n\t\t\t\t\t\t\t\t\tLEFT JOIN procedurecode ON fee.CodeNum=procedurecode.CodeNum \r\n\t\t\t\t\t\t\t\t\tWHERE procedurecode.CodeNum IS NULL")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Procedure codes with invalid procedure codes: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut fixed = 0;
                    let mut logs = vec![];
                    for r in &rows {
                        let nums = longs(s, &format!("SELECT FeeNum FROM fee WHERE FeeNum={}", r[0].as_str()))?;
                        crate::fee_groups::delete_many(&mut s.db, &nums, true)?;
                        logs.extend(nums.iter().map(|k| dlog(*k, DbmLogFKeyType::Fee, DbmLogActionType::Delete, "Deleted fee from FeeDeleteForInvalidProc.")));
                        fixed += nums.len();
                    }
                    if fixed > 0 || verbose {
                        log += &format!("Fees with invalid procedure codes deleted: {fixed}\r\n");
                        insert_logs(s, name, &logs)?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "InsPlanInvalidCarrier" => match mode {
            DbmMode::Check => {
                let n = s.db.rows_text("SELECT PlanNum FROM insplan WHERE CarrierNum NOT IN (SELECT CarrierNum FROM carrier)")?.len();
                if n > 0 || verbose {
                    log += &line("Ins plans with carrier missing found: ", n);
                }
            }
            DbmMode::Breakdown => {
                let rows = s.db.rows_text("SELECT PlanNum, CarrierNum FROM insplan WHERE CarrierNum NOT IN (SELECT CarrierNum FROM carrier)")?;
                let mut carriers: Vec<i64> = vec![];
                for r in &rows {
                    if !carriers.contains(&r[1].as_i64()) {
                        carriers.push(r[1].as_i64());
                    }
                }
                if !rows.is_empty() || verbose {
                    log += &format!("Invalid Carriers Referenced: {}\r\nIns Plans Affected: {}\r\n\r\n", carriers.len(), rows.len());
                    for c in &carriers {
                        log += &format!("   CarrierNum: {c}\r\n");
                        for r in rows.iter().filter(|r| r[1].as_i64() == *c) {
                            log += &format!("    PlanNum:{}\r\n", r[0].as_i64());
                        }
                        log += "\r\n";
                    }
                }
            }
            DbmMode::Fix => {
                let rows = s.db.rows_text("SELECT PlanNum,CarrierNum FROM insplan WHERE CarrierNum NOT IN (SELECT CarrierNum FROM carrier)")?;
                let mut logs = vec![];
                if !rows.is_empty() {
                    let mut carrier0 = 0i64;
                    let mut nums: Vec<i64> = vec![];
                    for r in &rows {
                        if !nums.contains(&r[1].as_i64()) {
                            nums.push(r[1].as_i64());
                        }
                    }
                    for cn in nums {
                        if cn <= 0 && carrier0 != 0 {
                            continue;
                        }
                        let mut c = Carrier { carrier_name: format!("UNKNOWN CARRIER {}", cn.max(0)), carrier_num: cn, sec_user_num_entry: s.user.user_num, ..Default::default() };
                        if cn > 0 {
                            s.db.insert_keep_key(&mut c)?;
                        } else {
                            c.carrier_num = 0;
                            s.db.insert(&mut c)?;
                        }
                        let descript = format!("{} - {}", c.carrier_num, c.carrier_name);
                        s.ins_edit_log_pub("CarrierNum", "NEW", &c.carrier_num.to_string(), InsEditLogType::Carrier, c.carrier_num, 0, &descript)?;
                        if cn <= 0 {
                            carrier0 = c.carrier_num;
                        }
                        logs.push(dlog(cn, DbmLogFKeyType::Carrier, DbmLogActionType::Insert, format!("Created new carrier '{}' from InsPlanInvalidCarrier.", c.carrier_name)));
                    }
                    if carrier0 != 0 {
                        exec(s, &format!("UPDATE insplan SET CarrierNum={carrier0} WHERE CarrierNum<=0"))?;
                        for r in rows.iter().filter(|r| r[1].as_i64() <= 0) {
                            logs.push(dlog(r[0].as_i64(), DbmLogFKeyType::InsPlan, DbmLogActionType::Update, format!("Updated CarrierNum from {} to {carrier0} from InsPlanInvalidCarrier.", r[1].as_str())));
                        }
                    }
                }
                if !rows.is_empty() || verbose {
                    insert_logs(s, name, &logs)?;
                    log += &line("Ins plans with carrier missing fixed: ", rows.len());
                }
            }
        },
        "PatFieldsDeleteDuplicates" => {
            exec(s, "DROP TABLE IF EXISTS tempduplicatepatfields")?;
            let dups = s.db.rows_text("SELECT PatFieldNum,PatNum,FieldName FROM patfield GROUP BY PatNum,FieldName HAVING COUNT(*)>1")?;
            let pats = if dups.is_empty() {
                vec![]
            } else {
                s.db.rows_text(&format!("SELECT PatNum,LName,FName FROM patient WHERE PatNum IN ({}) GROUP BY PatNum", dups.iter().map(|r| r[1].as_i64().to_string()).collect::<Vec<_>>().join(",")))?
            };
            match mode {
                DbmMode::Check => {
                    if !pats.is_empty() || verbose {
                        log += &format!("Patients with duplicate field entries found: {}.\r\n   Double click to see a break down.\r\n", pats.len());
                    }
                }
                DbmMode::Breakdown => {
                    if !pats.is_empty() || verbose {
                        log += "The following patients had corrupt Patient Fields.  Please verify the Patient Fields of these patients:\r\n";
                        for p in &pats {
                            log += &format!("#{} {}, {}\r\n", p[0].as_str(), p[1].as_str(), p[2].as_str());
                        }
                        log += &format!("Patients with duplicate field entries found: {}\r\n", pats.len());
                    }
                }
                DbmMode::Fix => {
                    if !pats.is_empty() {
                        for d in &dups {
                            s.db.execute("DELETE FROM patfield WHERE PatNum=? AND FieldName=? AND PatFieldNum!=?", (d[1].as_i64(), d[2].as_str(), d[0].as_i64()))?;
                        }
                    }
                    if !pats.is_empty() || verbose {
                        log += &format!("Patients with duplicate field entries removed: {}\r\n", pats.len());
                    }
                }
            }
        }
        "PatientInvalidSuperFamilyHead" => {
            let rows = s.db.rows_text("SELECT p1.PatNum, p2.PatNum AS OldHead, IF(p2.SuperFamily=0,p2.Guarantor,p2.SuperFamily) AS NewHead FROM patient p1 INNER JOIN patient p2 on p1.SuperFamily=p2.PatNum AND p2.PatNum!=p2.SuperFamily")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &format!("Patients in a SuperFamily with invalid super head: {}\r\n", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut logs = vec![];
                    let mut done: Vec<String> = vec![];
                    let (mut fixed, mut moved) = (0i64, 0i64);
                    for r in &rows {
                        let (pat, old, new) = (r[0].as_str(), r[1].as_str(), r[2].as_str());
                        if !done.contains(&old) {
                            done.push(old.clone());
                            let w = format!("(patient.PatNum={new} AND patient.SuperFamily!={new}) OR (patient.Guarantor={new} AND patient.SuperFamily!={new})");
                            let moving = s.db.rows_text(&format!("SELECT patient.PatNum, patient.SuperFamily FROM patient WHERE {w}"))?;
                            fixed += exec(s, &format!("UPDATE patient SET patient.SuperFamily={new} WHERE patient.SuperFamily={old} OR {w}"))? - moving.len() as i64;
                            moved += moving.len() as i64;
                            for m in &moving {
                                logs.push(dlog(m[0].as_i64(), DbmLogFKeyType::Patient, DbmLogActionType::Update, format!("Updated SuperFamily from {} to {new}.", m[1].as_i64())));
                            }
                        }
                        logs.push(dlog(pat.trim().parse().unwrap_or(0), DbmLogFKeyType::Patient, DbmLogActionType::Update, format!("Updated SuperFamily from {old} to {new}.")));
                    }
                    if fixed > 0 || verbose {
                        log += &format!("Patients in a SuperFamily with invalid super head fixed: {fixed}\r\nPreviously valid Patients incorporated into a new SuperFamily: {moved}\r\n");
                        insert_logs(s, name, &logs)?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PatientUnDeleteWithBalance" => {
            let nums = longs(s, "SELECT PatNum FROM patient WHERE PatStatus=4 AND (Bal_0_30 !=0 OR Bal_31_60 !=0 OR Bal_61_90 !=0 OR BalOver90 !=0 OR InsEst !=0 OR BalTotal !=0)")?;
            match mode {
                DbmMode::Check => {
                    if !nums.is_empty() || verbose {
                        log += &format!("Patients found who are marked deleted with non-zero balances: {}\r\n   Double click to see a break down.\r\n", nums.len());
                    }
                }
                DbmMode::Fix | DbmMode::Breakdown => {
                    let pats: Vec<Patient> = if nums.is_empty() { vec![] } else { s.db.query_text(&format!("SELECT * FROM patient WHERE PatNum IN ({})", join(&nums)))? };
                    if !nums.is_empty() || verbose {
                        if mode == DbmMode::Fix {
                            let mut logs = vec![];
                            for old in &pats {
                                let mut p = old.clone();
                                p.l_name += "DELETED";
                                p.pat_status = PatientStatus::Archived;
                                s.db.update(&p, old)?;
                                logs.push(dlog(p.pat_num, DbmLogFKeyType::Patient, DbmLogActionType::Update, "Updated the PatStatus from Deleted to Archived from PatientUnDeleteWithBalance"));
                            }
                            insert_logs(s, name, &logs)?;
                            log += &format!("Patients with non-zero balances that have been undeleted: {}\r\n", pats.len());
                        } else {
                            log += "The following patients are marked as Deleted but have a balance.  They will have 'DELETED' appended to their last name and their status will be changed to Archive.  This will allow the account to be accessed so that it can be manually cleared and then deleted again.\r\n\r\n";
                            for p in &pats {
                                log += &format!("#{} - {}\r\n", p.pat_num, name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i));
                            }
                        }
                    }
                }
            }
        }
        "PaySplitTransfersWithNoUnearnedType" => {
            let rows = s.db.rows_text(
                "SELECT pschild.SplitNum,psparent.UnearnedType FROM paysplit pschild INNER JOIN paysplit psparent ON pschild.FSplitNum=psparent.SplitNum WHERE pschild.SplitAmt < 0 AND pschild.FSplitNum!=0 \
                 AND pschild.UnearnedType=0 AND pschild.AdjNum=0 AND pschild.ProcNum=0 AND pschild.PayPlanNum=0 AND psparent.UnearnedType!=0 AND psparent.UnearnedType!=pschild.UnearnedType",
            )?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &format!("Paysplit transfers with no UnearnedType: {}", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut logs = vec![];
                    for r in &rows {
                        let (split, t) = (r[0].as_i64(), r[1].as_i64());
                        logs.push(dlog(split, DbmLogFKeyType::PaySplit, DbmLogActionType::Update, format!("Updated unearned type from 0 to {t}")));
                        exec(s, &format!("UPDATE paysplit SET UnearnedType = {t} WHERE SplitNum = {split}"))?;
                    }
                    insert_logs(s, name, &logs)?;
                    if !rows.is_empty() || verbose {
                        log += &format!("Paysplit transfers with no UnearnedType fixed: {}", rows.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PaySplitUnearnedAttachedToCompletedProcedures" => {
            let procs = longs(s, &super::pat_sql("SELECT paysplit.ProcNum,SUM(paysplit.SplitAmt) SumUnearned FROM paysplit INNER JOIN procedurelog ON paysplit.ProcNum=procedurelog.ProcNum WHERE paysplit.UnearnedType > 0 AND paysplit.ProcNum > 0 AND procedurelog.ProcStatus=2 GROUP BY paysplit.ProcNum HAVING SumUnearned > 0", "paysplit.PatNum"))?;
            let splits = if procs.is_empty() { vec![] } else { longs(s, &format!("SELECT SplitNum FROM paysplit WHERE paysplit.UnearnedType > 0 AND paysplit.ProcNum IN({})", join(&procs)))? };
            match mode {
                DbmMode::Check => {
                    if !splits.is_empty() || verbose {
                        log += &format!("Unearned payment splits attached to a completed procedure found: {}\r\n", splits.len());
                    }
                }
                DbmMode::Fix => {
                    if !splits.is_empty() {
                        exec(s, &format!("UPDATE paysplit SET UnearnedType=0 WHERE SplitNum IN ({})", join(&splits)))?;
                        let logs: Vec<Log> = splits.iter().map(|k| dlog(*k, DbmLogFKeyType::PaySplit, DbmLogActionType::Update, "Removed the UnearnedType from this payment split since it is attached to a completed procedure.")).collect();
                        insert_logs(s, name, &logs)?;
                    }
                    if !splits.is_empty() || verbose {
                        log += &format!("Unearned payment splits attached to a completed procedure fixed: {}\r\n", splits.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PaySplitWithInvalidPayNum" => {
            let pays = longs(s, &super::pat_sql("SELECT paysplit.PayNum FROM paysplit WHERE NOT EXISTS(SELECT * FROM payment WHERE paysplit.PayNum=payment.PayNum) GROUP BY paysplit.PayNum", "paysplit.PatNum"))?;
            let rows = if pays.is_empty() { vec![] } else { s.db.rows_text(&format!("SELECT PayNum,PatNum,DatePay,DateEntry,SUM(SplitAmt) SplitAmt_,COUNT(*) Count_ FROM paysplit WHERE PayNum IN({}) GROUP BY PayNum", join(&pays)))? };
            let found: i64 = rows.iter().map(|r| r[5].as_i64()).sum();
            match mode {
                DbmMode::Check => {
                    if found > 0 || verbose {
                        log += &format!("Paysplits found with invalid PayNum: {found}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let mut logs = vec![];
                    let mut fixed = 0i64;
                    let mut zero = false;
                    let types = longs(s, "SELECT DefNum FROM definition WHERE Category=10 AND IsHidden=0 ORDER BY ItemOrder")?;
                    let first_type = |types: &[i64]| types.first().copied().ok_or_else(|| Error("Index was out of range. Must be non-negative and less than the size of the collection.".into()));
                    for r in &rows {
                        let pay_num = r[0].as_i64();
                        if pay_num == 0 {
                            zero = true;
                            continue;
                        }
                        let mut p = Payment {
                            pay_type: first_type(&types)?,
                            date_entry: date_of(&r[3]),
                            pat_num: r[1].as_i64(),
                            pay_date: date_of(&r[2]),
                            pay_amt: r[4].as_f64(),
                            pay_note: "Dummy payment. Original payment entry missing from the database.".into(),
                            pay_num,
                            sec_user_num_entry: s.user.user_num,
                            payment_source: CreditCardSource::None,
                            process_status: ProcessStat::OfficeProcessed,
                            is_cc_completed: true,
                            ..Default::default()
                        };
                        s.db.insert_keep_key(&mut p)?;
                        logs.push(dlog(pay_num, DbmLogFKeyType::Payment, DbmLogActionType::Insert, "Inserted payment from PaySplitWithInvalidPayNum."));
                        fixed += r[5].as_i64();
                    }
                    if zero {
                        let t = s.db.rows_text(&super::pat_sql("SELECT PatNum,DatePay,DateEntry,SUM(SplitAmt) SplitAmt_,COUNT(*) Count_ FROM paysplit WHERE PayNum=0 GROUP BY PatNum,DatePay", "PatNum"))?;
                        for r in &t {
                            let mut p = Payment {
                                pay_type: first_type(&types)?,
                                date_entry: date_of(&r[2]),
                                pat_num: r[0].as_i64(),
                                pay_date: date_of(&r[1]),
                                pay_amt: r[3].as_f64(),
                                pay_note: "Dummy payment. Original payment entry number was 0.".into(),
                                sec_user_num_entry: s.user.user_num,
                                payment_source: CreditCardSource::None,
                                process_status: ProcessStat::OfficeProcessed,
                                is_cc_completed: true,
                                ..Default::default()
                            };
                            s.db.insert(&mut p)?;
                            logs.push(dlog(p.pay_num, DbmLogFKeyType::Payment, DbmLogActionType::Insert, "Inserted payment from PaySplitWithInvalidPayNum."));
                            let splits = longs(s, &format!("SELECT SplitNum FROM paysplit WHERE PayNum=0 AND PatNum={} AND DatePay={}", p.pat_num, p.pay_date.format("'%Y-%m-%d'")))?;
                            exec(s, &format!("UPDATE paysplit SET PayNum={} WHERE SplitNum IN({})", p.pay_num, join(&splits)))?;
                            for k in &splits {
                                logs.push(dlog(*k, DbmLogFKeyType::PaySplit, DbmLogActionType::Update, format!("Updated PayNum from 0 to {}.", p.pay_num)));
                            }
                            fixed += splits.len() as i64;
                        }
                    }
                    if fixed > 0 || verbose {
                        log += &format!("Paysplits found with invalid PayNum fixed: {fixed}\r\n");
                        insert_logs(s, name, &logs)?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProcedurecodeFixDuplicateProcedureCodes" => {
            let codes = s.db.rows_text("SELECT CodeNum,ProcCode from procedurecode ORDER BY ProcCode")?;
            // GroupBy(ProcCode.Trim()), in order of first appearance, groups of more than one.
            let mut groups: Vec<(String, Vec<i64>)> = vec![];
            for c in &codes {
                let key = c[1].as_str().trim_matches(|ch: char| ch.is_whitespace()).to_string();
                match groups.iter_mut().find(|g| g.0 == key) {
                    Some(g) => g.1.push(c[0].as_i64()),
                    None => groups.push((key, vec![c[0].as_i64()])),
                }
            }
            groups.retain(|g| g.1.len() > 1);
            match mode {
                DbmMode::Check => {
                    if !groups.is_empty() || verbose {
                        log += &format!("Procedures found using the same Proc Code: {}\r\n", groups.len());
                    }
                }
                DbmMode::Fix => {
                    let mut logs = vec![];
                    let mut fixed = 0;
                    for (code, nums) in &groups {
                        for (j, num) in nums.iter().enumerate().skip(1) {
                            let fix = format!("{code}-{j}");
                            s.db.execute("UPDATE procedurecode SET ProcCode=? WHERE CodeNum=?", (fix.clone(), *num))?;
                            logs.push(dlog(*num, DbmLogFKeyType::ProcedureCode, DbmLogActionType::Update, format!("Duplicate procedure code found, ProcCode Changed from '{}' to '{}'", pout(code), pout(&fix))));
                        }
                        fixed += 1;
                    }
                    if fixed > 0 || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &format!("Procedures fixed that had a duplicate Proc Code: {fixed}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProcedurelogBaseUnitsZero" => {
            let w = "WHERE BaseUnits!=0 \r\n\t\t\t\t\t\tAND (SELECT procedurecode.BaseUnits FROM procedurecode WHERE procedurecode.CodeNum=procedurelog.CodeNum)=0";
            match mode {
                DbmMode::Check => {
                    let n = count(s, "SELECT COUNT(*) FROM procedurelog \r\n\t\t\t\t\t\tWHERE baseunits != (SELECT procedurecode.BaseUnits FROM procedurecode WHERE procedurecode.CodeNum=procedurelog.CodeNum)\r\n\t\t\t\t\t\tAND baseunits=0")?;
                    if n > 0 || verbose {
                        log += &line("Procedure BaseUnits are zero and are not matching procedurecode BaseUnits: ", n);
                    }
                    let n = count(s, "SELECT COUNT(*)\r\n\t\t\t\t\t\tFROM procedurelog\r\n\t\t\t\t\t\tWHERE BaseUnits!=0\r\n\t\t\t\t\t\tAND (SELECT procedurecode.BaseUnits FROM procedurecode WHERE procedurecode.CodeNum=procedurelog.CodeNum)=0")?;
                    if n > 0 || verbose {
                        log += &line("Procedure BaseUnits not zero, but procedurecode BaseUnits are zero: ", n);
                    }
                }
                DbmMode::Fix => {
                    let procs = longs(s, &format!("SELECT ProcNum FROM procedurelog\r\n\t\t\t\t\t\t{w}"))?;
                    let n = exec(s, &format!("UPDATE procedurelog\r\n\t\t\t\t\t\tSET BaseUnits=0\r\n\t\t\t\t\t\t{w}"))?;
                    let logs: Vec<Log> = procs.iter().map(|k| dlog(*k, DbmLogFKeyType::Procedure, DbmLogActionType::Update, "Procedure BaseUnit set to zero from ProcedurelogBaseUnitsZero.")).collect();
                    if n > 0 || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &line("Procedure BaseUnits set to zero because procedurecode BaseUnits are zero: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProcedurelogCodeNumInvalid" => {
            let sel = &super::pat_sql("SELECT ProcNum FROM procedurelog WHERE NOT EXISTS(SELECT * FROM procedurecode WHERE procedurecode.CodeNum=procedurelog.CodeNum)", "patNum");
            match mode {
                DbmMode::Check => {
                    let n = longs(s, sel)?.len();
                    if n > 0 || verbose {
                        log += &format!("Procedures found with invalid CodeNum: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let procs = longs(s, sel)?;
                    let bad = match longs(s, "SELECT CodeNum FROM procedurecode WHERE ProcCode='~BAD~'")?.first() {
                        Some(c) => *c,
                        None => {
                            let cat = never_zero_def(s, 11, "Never Used")?;
                            let mut c = ProcedureCode { proc_code: "~BAD~".into(), descript: "Invalid procedure".into(), abbr_desc: "Invalid procedure".into(), proc_cat: cat, ..Default::default() };
                            s.db.insert(&mut c)?;
                            c.code_num
                        }
                    };
                    let n = exec(s, &super::pat_sql(&format!("UPDATE procedurelog SET CodeNum={bad} WHERE NOT EXISTS (SELECT * FROM procedurecode WHERE procedurecode.CodeNum=procedurelog.CodeNum)"), "patNum"))?;
                    let logs: Vec<Log> = procs.iter().map(|k| dlog(*k, DbmLogFKeyType::Procedure, DbmLogActionType::Update, "Procedure fixed with invalid CodeNum from ProcedurelogCodeNumInvalid.")).collect();
                    if n > 0 || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &format!("Procedures fixed with invalid CodeNum: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProcedurelogFixInvalidToothranges" => match mode {
            DbmMode::Check => {
                let n = count(s, &super::pat_sql("SELECT COUNT(*) FROM procedurelog WHERE ToothRange REGEXP '[A-Z]{2}|[0-9]{3}'", "PatNum"))?;
                if n > 0 || verbose {
                    log += &format!("Procedures found with invalid ToothRange: {n}\r\n");
                }
            }
            DbmMode::Fix => {
                let rows = s.db.rows_text(&super::pat_sql("SELECT PatNum,ProcNum,ToothRange FROM procedurelog WHERE ToothRange REGEXP '[A-Z]{2}|[0-9]{3}'", "PatNum"))?;
                let mut logs = vec![];
                let mut fixed = 0;
                for r in &rows {
                    let proc = r[1].as_i64();
                    let range = r[2].as_str();
                    let mut upd = String::new();
                    for t in range.split(',') {
                        let ch: Vec<char> = t.chars().collect();
                        upd += &match ch.len() {
                            4 => format!("{},{},", ch[..2].iter().collect::<String>(), ch[2..].iter().collect::<String>()),
                            3 => format!("{},{},", ch[0], ch[1..].iter().collect::<String>()),
                            2 if ch[0].is_alphabetic() && ch[1].is_alphabetic() => format!("{},{},", ch[0], ch[1]),
                            _ => format!("{t},"),
                        };
                    }
                    let mut upd = upd.trim_end_matches(',').to_string();
                    match range.to_uppercase().as_str() {
                        "FM" => upd = "1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32".into(),
                        "LA" => upd = "17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32".into(),
                        "UA" => upd = "1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16".into(),
                        "UR" => upd = "1,2,3,4,5,6,7,8".into(),
                        "UL" => upd = "9,10,11,12,13,14,15,16".into(),
                        "LL" => upd = "17,18,19,20,21,22,23,24".into(),
                        "LR" => upd = "25,26,27,28,29,30,31,32".into(),
                        _ => {}
                    }
                    if upd != range {
                        s.db.execute("UPDATE procedurelog SET ToothRange=? WHERE ProcNum=?", (upd.clone(), proc))?;
                        fixed += 1;
                        logs.push(dlog(proc, DbmLogFKeyType::Procedure, DbmLogActionType::Update, format!("Invalid ToothRange of '{}' changed to '{}'", pout(&range), pout(&upd))));
                    }
                }
                if fixed > 0 || verbose {
                    insert_logs(s, name, &logs)?;
                    log += &format!("Procedures fixed with invalid ToothRange: {fixed}\r\n");
                }
            }
            DbmMode::Breakdown => {}
        },
        "ProcedurelogNotCompletedAttachedToReceivedClaimprocOrPaySplitOrAdj" => {
            let cmds = [
                ("Claim", "SELECT procedurelog.ProcNum, patient.PatNum, patient.Fname, patient.Lname, procedurecode.ProcCode, claimproc.ClaimNum,claimproc.ProcDate AS ProcDate, procedurelog.ProcStatus\r\n\t\t\t\t\tFROM procedurelog\r\n\t\t\t\t\tINNER JOIN claimproc ON claimproc.ProcNum=procedurelog.ProcNum\r\n\t\t\t\t\tINNER JOIN patient ON patient.Patnum=procedurelog.PatNum\r\n\t\t\t\t\tINNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum\r\n\t\t\t\t\tWHERE claimproc.Status IN (0,\r\n\t\t\t\t\t\t1,\r\n\t\t\t\t\t\t4,\r\n\t\t\t\t\t\t8)\r\n\t\t\t\t\tAND procedurelog.ProcStatus <> 2\r\n\t\t\t\t\tAND claimproc.claimnum > 0 ", ["ProcNum", "PatNum", "Fname", "Lname", "ProcCode", "ClaimNum", "ProcDate", "ProcStatus", ""]),
                ("Adjustment", "SELECT procedurelog.ProcNum, patient.PatNum, patient.Fname, patient.Lname, procedurecode.ProcCode,adjustment.AdjNum,\r\n\t\t\t\t\tadjustment.AdjAmt AS Amount, adjustment.AdjDate AS ProcDate, procedurelog.ProcStatus\r\n\t\t\t\tFROM procedurelog \r\n\t\t\t\tINNER JOIN patient ON procedurelog.PatNum=patient.PatNum\r\n\t\t\t\tINNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum \r\n\t\t\t\tINNER JOIN adjustment ON procedurelog.ProcNum=adjustment.ProcNum\r\n\t\t\t\tWHERE procedurelog.ProcStatus <> 2 ", ["ProcNum", "PatNum", "Fname", "Lname", "ProcCode", "AdjNum", "Amount", "ProcDate", "ProcStatus"]),
                ("PaySplit", "SELECT procedurelog.ProcNum, patient.PatNum, patient.Fname, patient.Lname, procedurecode.ProcCode,paysplit.SplitNum,\r\n\t\t\t\t\tpaysplit.SplitAmt AS Amount, paysplit.DatePay AS ProcDate, procedurelog.ProcStatus\r\n\t\t\t\tFROM procedurelog\r\n\t\t\t\tINNER JOIN patient ON procedurelog.PatNum=patient.PatNum\r\n\t\t\t\tINNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum \r\n\t\t\t\tINNER JOIN paysplit ON procedurelog.ProcNum = paysplit.ProcNum\r\n\t\t\t\tWHERE procedurelog.ProcStatus <> 2 AND paysplit.UnearnedType=0 AND paysplit.PayPlanNum=0 ", ["ProcNum", "PatNum", "Fname", "Lname", "ProcCode", "SplitNum", "Amount", "ProcDate", "ProcStatus"]),
            ];
            let mut tables: Vec<Vec<Row>> = vec![];
            for (_, sql, _) in &cmds {
                tables.push(s.db.rows_text(sql)?);
            }
            if tables.iter().all(|t| t.is_empty()) && !verbose {
                return Ok(log);
            }
            let mut procs: Vec<i64> = vec![];
            for t in &tables {
                for r in t {
                    if !procs.contains(&r[0].as_i64()) {
                        procs.push(r[0].as_i64());
                    }
                }
            }
            let labs = if procs.is_empty() {
                vec![]
            } else {
                s.db.rows_text(&format!("SELECT procedurelog.ProcNum, procedurelog.ProcStatus, procedurelog.ProcDate, procedurelog.ProcNumLab, procedurecode.ProcCode FROM procedurelog INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum WHERE procedurelog.ProcNumLab IN ({})", join(&procs)))?
            };
            log += &format!("Procedures attached to claims that are not complete: {}\r\n", tables[0].len());
            log += &format!("Adjustments attached to procedures that are not complete: {}\r\n", tables[1].len());
            log += &format!("Payments attached to procedures that are not complete: {}\r\n", tables[2].len());
            let any = tables.iter().any(|t| !t.is_empty());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    if any {
                        log += "Manual fix needed.  Double click to see a break down.\r\n";
                    }
                }
                DbmMode::Breakdown => {
                    if any {
                        let mut pats: Vec<i64> = vec![];
                        for t in &tables {
                            for r in t {
                                if !pats.contains(&r[1].as_i64()) {
                                    pats.push(r[1].as_i64());
                                }
                            }
                        }
                        let lab_cols = ["ProcNum", "ProcStatus", "ProcDate", "ProcNumLab", "ProcCode"];
                        for p in &pats {
                            let Some(first) = tables.iter().flat_map(|t| t.iter()).find(|r| r[1].as_i64() == *p) else { continue };
                            let mut text = format!("{} (PatNum:{p})\r\n", name_fl_no_pref(&first[3].as_str(), &first[2].as_str(), ""));
                            for (ti, (table, _, cols)) in cmds.iter().enumerate() {
                                let (label, pk_col, date_word, amount) = match *table {
                                    "Claim" => ("Claim", "ClaimNum", "service", false),
                                    "Adjustment" => ("Adjustment", "AdjNum", "", true),
                                    _ => ("Payment", "PayNum", "", true),
                                };
                                // GroupBy the table's key, in order of first appearance.
                                let mut groups: Vec<(i64, Vec<&Row>)> = vec![];
                                for r in tables[ti].iter().filter(|r| r[5].as_i64() > 0 && r[1].as_i64() == *p) {
                                    match groups.iter_mut().find(|g| g.0 == r[5].as_i64()) {
                                        Some(g) => g.1.push(r),
                                        None => groups.push((r[5].as_i64(), vec![r])),
                                    }
                                }
                                if groups.is_empty() {
                                    continue;
                                }
                                let mut parts = vec![];
                                for (key, rows) in &groups {
                                    let c = |r: &Row, n: &str| cols.iter().position(|x| *x == n).map(|i| r[i].clone()).unwrap_or(cd_model::table::Val::Str(String::new()));
                                    let amt = if amount { c(rows[0], "Amount").as_f64() } else { 0.0 };
                                    let date = date_of(&c(rows[0], "ProcDate"));
                                    let mut lines = vec![];
                                    for (i, r) in rows.iter().enumerate() {
                                        let mut l = proc_line(r, cols, false);
                                        let mine: Vec<&Row> = labs.iter().filter(|lr| lr[3].as_i64() == r[0].as_i64()).collect();
                                        for _ in &mine {
                                            // 24.3 reads the lab list at the procedure's index, not the lab's.
                                            let Some(lr) = mine.get(i) else { return Err(Error("Index was out of range. Must be non-negative and less than the size of the collection.".into())) };
                                            l += &format!("\r\n{}", proc_line(lr, &lab_cols, true));
                                        }
                                        lines.push(l);
                                    }
                                    let mut g = format!("  {label} ({pk_col}: {key}) ");
                                    if amt != 0.0 {
                                        g += &format!("for {} ", currency(amt));
                                    }
                                    g += &format!("with {} date of {}\r\n{}", if date_word.is_empty() { label.to_lowercase() } else { date_word.to_string() }, short_date_raw(date), lines.join("\r\n"));
                                    parts.push(g);
                                }
                                text += &format!("{}\r\n", parts.join("\r\n"));
                            }
                            log += &format!("{text}\r\n");
                        }
                        log += "They need to be fixed manually.\r\n";
                    }
                }
            }
        }
        "ProcedurelogToothNums" => {
            if mode == DbmMode::Breakdown {
                return Ok(log);
            }
            let rows = s.db.rows_text(
                "SELECT ProcNum,ToothNum,PatNum FROM procedurelog WHERE ToothNum!='' AND ToothNum NOT REGEXP '^[A-T]S?$' AND (ToothNum NOT REGEXP '^[1-9][0-9]?$' \
                 OR (CAST(ToothNum AS UNSIGNED)>32 AND CAST(ToothNum AS UNSIGNED)<51) OR CAST(ToothNum AS UNSIGNED)>82) ",
            )?;
            let mut fixed = 0;
            let mut logs = vec![];
            for r in &rows {
                let tooth = r[1].as_str();
                let pat_name = if verbose {
                    let p = s.db.rows_text(&format!("SELECT LName,FName,MiddleI,Preferred FROM patient WHERE PatNum={}", r[2].as_i64()))?;
                    p.first().map(|p| crate::format::name_lf(&p[0].as_str(), &p[1].as_str(), &p[3].as_str(), &p[2].as_str())).unwrap_or_default()
                } else {
                    String::new()
                };
                if tooth.as_str() >= "a" && tooth.as_str() <= "t" {
                    if mode != DbmMode::Check {
                        exec(s, &format!("UPDATE procedurelog SET ToothNum='{}' WHERE ProcNum={}", tooth.to_uppercase(), r[0].as_str()))?;
                    }
                    if verbose {
                        log += &format!("{pat_name} {tooth} - {}\r\n", tooth.to_uppercase());
                    }
                    fixed += 1;
                    continue;
                }
                if mode != DbmMode::Check {
                    exec(s, &format!("UPDATE procedurelog SET ToothNum='1' WHERE ProcNum={}", r[0].as_str()))?;
                }
                if verbose {
                    log += &format!("{pat_name} {tooth} - 1\r\n");
                }
                fixed += 1;
            }
            for r in &rows {
                logs.push(dlog(r[0].as_i64(), DbmLogFKeyType::Procedure, DbmLogActionType::Update, "Fixed invalid tooth number from ProcedurelogToothNums."));
            }
            if fixed != 0 || verbose {
                insert_logs(s, name, &logs)?;
                let total = count(s, "SELECT COUNT(*) FROM procedurelog")?;
                log += &format!("Check for invalid tooth numbers complete.  Records checked: {total}. Records invalid: {fixed}\r\n");
            }
        }
        "ProcedurelogTpAttachedToClaim" => {
            // 24.3's query is missing a comma after ProcDateLab, so the server refuses it and the run stops with that error.
            s.db.rows_text(
                "SELECT patient.PatNum,patient.LName,patient.FName,claim.ClaimNum,claim.DateService,\r\n\t\t\t\t\tprocedurelog.ProcNum,procedurecode.ProcCode,procedurelog.ProcStatus,procedurelog.ProcDate,\r\n\t\t\t\t\tprocedurelog.ProcNumLab,procedurecodelab.ProcCode ProcCodeLab,procedureloglab.ProcStatus ProcStatusLab,procedureloglab.ProcDate ProcDateLab\r\n\t\t\t\t\tprocedurelog.ProcNumLab,claim.ClaimNum\r\n\t\t\t\tFROM procedurelog\r\n\t\t\t\tINNER JOIN claimproc ON procedurelog.ProcNum=claimproc.ProcNum\r\n\t\t\t\tINNER JOIN claim ON claimproc.ClaimNum=claim.ClaimNum\r\n\t\t\t\tINNER JOIN patient ON claim.PatNum=patient.PatNum\r\n\t\t\t\tINNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum\r\n\t\t\t\tLEFT JOIN procedurelog procedureloglab ON procedurelog.ProcNumLab=procedureloglab.ProcNum\r\n\t\t\t\tLEFT JOIN procedurecode procedurecodelab ON procedureloglab.CodeNum=procedurecodelab.CodeNum\r\n\t\t\t\tWHERE procedurelog.ProcStatus!=2\r\n\t\t\t\tAND claim.ClaimStatus IN ('W','S','R')\r\n\t\t\t\tAND claim.ClaimType IN ('P','S','Other')",
            )?;
        }
        "ProgramPropertiesMissingForClinic" => {
            let progs: Vec<i64> = ["Xcharge", "PayConnect"].iter().map(|n| s.db.rows_text(&format!("SELECT ProgramNum FROM program WHERE ProgName='{n}'")).map(|r| r.first().map_or(0, |r| r[0].as_i64())).map_err(Into::into)).collect::<Result<_>>()?;
            let sql = format!(
                "SELECT DISTINCT pphq.*,clinic.ClinicNum missingClinicNum FROM programproperty pphq INNER JOIN clinic ON TRUE LEFT JOIN programproperty ppcl ON ppcl.ProgramNum=pphq.ProgramNum \
                 AND ppcl.PropertyDesc=pphq.PropertyDesc AND ppcl.ClinicNum=clinic.ClinicNum WHERE pphq.ProgramNum IN ({}) AND pphq.ClinicNum=0 AND pphq.PropertyDesc!='' AND ppcl.ClinicNum IS NULL ",
                join(&progs)
            );
            match mode {
                DbmMode::Check => {
                    let n = s.db.rows_text(&sql)?.len();
                    if n > 0 || verbose {
                        log += &line("X-Charge and/or PayConnect missing program property entries found: ", n);
                    }
                }
                DbmMode::Fix => {
                    let props: Vec<ProgramProperty> = s.db.query_text(&sql)?;
                    let missing = s.db.rows_text(&sql)?;
                    let ncols = missing.first().map_or(0, |r| r.len());
                    for (i, p) in props.iter().enumerate() {
                        let mut p = p.clone();
                        p.clinic_num = missing[i][ncols - 1].as_i64();
                        p.program_property_num = 0;
                        s.db.insert(&mut p)?;
                    }
                    if !props.is_empty() || verbose {
                        log += &line("X-Charge and/or PayConnect missing program property entries inserted: ", props.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProviderHiddenOnAppointmentView" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(DISTINCT provider.ProvNum) FROM apptview\r\n\t\t\t\t\t\tINNER JOIN apptviewitem ON apptview.ApptViewNum=apptviewitem.ApptViewNum\r\n\t\t\t\t\t\tINNER JOIN provider ON provider.ProvNum=apptviewitem.ProvNum\r\n\t\t\t\t\t\tWHERE provider.IsHidden=1")?;
                if n > 0 || verbose {
                    log += &format!("Hidden Providers found on Appointment Views: {n}\r\n");
                }
            }
            DbmMode::Fix => {
                let rows = s.db.rows_text("SELECT apptview.ApptViewNum, apptviewitem.ApptViewItemNum, apptviewitem.ProvNum FROM apptview INNER JOIN apptviewitem ON apptview.ApptViewNum=apptviewitem.ApptViewNum INNER JOIN provider ON provider.ProvNum=apptviewitem.ProvNum WHERE provider.IsHidden=1")?;
                let mut items: Vec<i64> = vec![];
                for r in &rows {
                    if !items.contains(&r[1].as_i64()) {
                        items.push(r[1].as_i64());
                    }
                }
                if items.is_empty() {
                    return Ok(log);
                }
                exec(s, &format!("DELETE FROM apptviewitem WHERE apptviewitem.ApptViewItemNum IN ({})", items.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(", ")))?;
                let view_desc = |s: &mut Session, v: i64| -> Result<String> { Ok(s.db.rows_text(&format!("SELECT Description FROM apptview WHERE ApptViewNum={v}"))?.first().map(|r| r[0].as_str()).unwrap_or_default()) };
                for r in &rows {
                    let prov = r[2].as_i64();
                    let formal = s.db.rows_text(&format!("SELECT FName,LName,Suffix FROM provider WHERE ProvNum={prov}"))?.first().map(|p| {
                        let mut t = format!("{} {}", p[0].as_str(), p[1].as_str());
                        if !p[2].as_str().is_empty() {
                            t += &format!(", {}", p[2].as_str());
                        }
                        t
                    });
                    let mut views: Vec<String> = vec![];
                    for o in rows.iter().filter(|o| o[2].as_i64() == prov) {
                        let d = view_desc(s, o[0].as_i64())?;
                        if !views.contains(&d) {
                            views.push(d);
                        }
                    }
                    log += &format!("Removed '{}' from Appointment Views: {}\r\n", formal.unwrap_or_default(), views.join(", "));
                }
                let mut view_nums: Vec<i64> = vec![];
                for r in &rows {
                    if !view_nums.contains(&r[0].as_i64()) {
                        view_nums.push(r[0].as_i64());
                    }
                }
                let sel = format!("SELECT apptview.ApptViewNum FROM apptview \r\n\t\t\t\t\t\tINNER JOIN apptviewitem ON apptview.ApptViewNum=apptviewitem.ApptViewNum\r\n\t\t\t\t\t\tWHERE apptview.ApptViewNum IN({})\r\n\t\t\t\t\t\tGROUP BY apptview.ApptViewNum", join(&view_nums));
                let exists = longs(s, &sel)?;
                let orphaned: Vec<i64> = view_nums.iter().copied().filter(|v| !exists.contains(v)).collect();
                if !orphaned.is_empty() {
                    // 24.3 appends the delete to the select above, so the server refuses the combined text.
                    exec(s, &format!("{sel}DELETE FROM apptview WHERE ApptViewNum IN({})", orphaned.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(", ")))?;
                }
            }
            DbmMode::Breakdown => {}
        },
        "ProviderMissingFromDB" => {
            let mut found: Vec<i64> = vec![];
            for sql in ["SELECT DISTINCT PriProv FROM patient", "SELECT DISTINCT SecProv FROM patient", "SELECT DISTINCT ProvNum FROM procedurelog"] {
                let list = longs(s, sql)?;
                let add: Vec<i64> = list.into_iter().filter(|x| *x != 0 && !found.contains(x)).collect();
                found.extend(add);
            }
            let provs = longs(s, "SELECT ProvNum FROM provider")?;
            let mut missing: Vec<i64> = vec![];
            for f in found {
                if !provs.contains(&f) && !missing.contains(&f) {
                    missing.push(f);
                }
            }
            match mode {
                DbmMode::Check => {
                    if !missing.is_empty() || verbose {
                        log = format!("Providers missing from the provider table: {}\r\n", missing.len());
                    }
                }
                DbmMode::Fix => {
                    if missing.is_empty() && !verbose {
                        return Ok(log);
                    }
                    let mut order = count(s, "SELECT MAX(ItemOrder) FROM provider")?;
                    let mut logs = vec![];
                    for m in &missing {
                        order += 1;
                        let mut p = Provider { prov_num: *m, abbr: format!("MissingProvAbbr_{m}"), item_order: order as i32, l_name: format!("MissingProvLName_{m}"), f_name: format!("MissingProvFName_{m}"), ..Default::default() };
                        s.db.insert_keep_key(&mut p)?;
                        logs.push(dlog(*m, DbmLogFKeyType::Provider, DbmLogActionType::Insert, "Inserted missing provider due to orphaned entries."));
                    }
                    log = format!("Missing providers added into provider table: {}\r\n", missing.len());
                    insert_logs(s, name, &logs)?;
                }
                DbmMode::Breakdown => {}
            }
        }
        "RecallDuplicatesWarn" => {
            let (perio, prophy) = (pref_long(s, "RecallTypeSpecialPerio")?, pref_long(s, "RecallTypeSpecialProphy")?);
            if perio < 1 || prophy < 1 {
                return Ok("Warning!  Recall types not set up properly.  There must be at least one of each type: perio and prophy.\r\n".into());
            }
            let rows = s.db.rows_text(&format!(
                "SELECT FName,LName,COUNT(*) countDups FROM patient LEFT JOIN recall ON recall.PatNum=patient.PatNum AND (recall.RecallTypeNum={perio} OR recall.RecallTypeNum={prophy}) GROUP BY FName,LName,patient.PatNum HAVING countDups>1"
            ))?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("Number of patients with duplicate recalls: {}", rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    log += "\r\n";
                    if !rows.is_empty() {
                        log += "   Manual fix needed.  Double click to see a break down.\r\n";
                    }
                }
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += ", including:\r\n";
                        for (i, r) in rows.iter().enumerate() {
                            if i % 3 == 0 {
                                log += "\r\n   ";
                            }
                            log += &format!("{} {}; ", r[0].as_str(), r[1].as_str());
                        }
                        log += "   They need to be fixed manually.\r\n";
                    }
                }
            }
        }
        "RefAttachesWithDuplicateOrder" => match mode {
            DbmMode::Check => {
                let n = longs(s, "SELECT DISTINCT PatNum \r\n\t\t\t\t\t\tFROM refattach \r\n\t\t\t\t\t\tGROUP BY PatNum,ItemOrder\r\n\t\t\t\t\t\tHAVING COUNT(*) > 1")?.len();
                if n > 0 || verbose {
                    log += &format!("Patients found with multiple referral attachments of the same order: {n}\r\n");
                }
            }
            DbmMode::Fix => {
                let list: Vec<RefAttach> = s.db.query_text("SELECT refattach.*\r\n\t\t\t\t\t\tFROM (\r\n\t\t\t\t\t\t\tSELECT DISTINCT PatNum\r\n\t\t\t\t\t\t\tFROM refattach\r\n\t\t\t\t\t\t\tGROUP BY PatNum,ItemOrder\r\n\t\t\t\t\t\t\tHAVING COUNT(*) > 1\r\n\t\t\t\t\t\t) multattach\r\n\t\t\t\t\t\tINNER JOIN refattach ON refattach.PatNum=multattach.PatNum")?;
                let mut pats: Vec<i64> = vec![];
                for r in &list {
                    if !pats.contains(&r.pat_num) {
                        pats.push(r.pat_num);
                    }
                }
                for p in &pats {
                    let mut mine: Vec<&RefAttach> = list.iter().filter(|r| r.pat_num == *p).collect();
                    mine.sort_by(|a, b| a.item_order.cmp(&b.item_order).then(a.ref_date.cmp(&b.ref_date)).then(a.ref_attach_num.cmp(&b.ref_attach_num)));
                    for (j, old) in mine.iter().enumerate() {
                        let mut r = (*old).clone();
                        r.item_order = j as i32 + 1;
                        s.db.update(&r, old)?;
                    }
                }
                if !pats.is_empty() || verbose {
                    log += &format!("Patients fixed with multiple referral attachments of the same order: {}\r\n", pats.len());
                }
            }
            DbmMode::Breakdown => {}
        },
        "SmsFromMobilesInvalidClinicNum" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(*) FROM smsfrommobile WHERE ClinicNum=-1")?;
                if n > 0 || verbose {
                    log += &format!("Messages found with invalid ClinicNum(s): {n}\r\n");
                }
            }
            DbmMode::Fix => {
                let rows = s.db.rows_text("SELECT s.SmsFromMobileNum,p.ClinicNum FROM smsfrommobile s INNER JOIN smsphone p ON s.SmsPhoneNumber=p.PhoneNumber WHERE s.ClinicNum=-1 AND p.ClinicNum<>-1")?;
                for r in &rows {
                    exec(s, &format!("UPDATE smsfrommobile SET ClinicNum={} WHERE SmsFromMobileNum={}", r[1].as_i64(), r[0].as_i64()))?;
                }
                if !rows.is_empty() || verbose {
                    log += &format!("Messages with invalid ClinicNum(s) fixed: {}\r\n", rows.len());
                }
            }
            DbmMode::Breakdown => {}
        },
        "SummaryOfCaresWithoutReferralsAttached" => {
            if mode == DbmMode::Breakdown {
                return Ok(log);
            }
            let refs: Vec<RefAttach> = s.db.query_text("SELECT * FROM refattach WHERE RefAttachNum NOT IN (SELECT FKey FROM ehrmeasureevent WHERE EventType=7 OR EventType=14) AND RefType=0 AND IsTransitionOfCare=1 ")?;
            let mut events: Vec<EhrMeasureEvent> = s.db.query_text("SELECT * FROM ehrmeasureevent WHERE FKey NOT IN (SELECT RefAttachNum FROM refattach WHERE RefType=0 AND IsTransitionOfCare=1) AND EventType=7 OR EventType=14 ORDER BY DateTEvent")?;
            let mut fixed = 0;
            for r in &refs {
                let start = r.ref_date.and_hms_opt(0, 0, 0).unwrap() - chrono::TimeDelta::days(3);
                let end = r.ref_date.and_hms_opt(0, 0, 0).unwrap() + chrono::TimeDelta::days(1);
                if let Some(j) = events.iter().position(|e| e.pat_num == r.pat_num && e.f_key == 0 && e.date_t_event >= start && e.date_t_event <= end) {
                    if mode != DbmMode::Check {
                        let old = events[j].clone();
                        let mut e = old.clone();
                        e.f_key = r.ref_attach_num;
                        s.db.update(&e, &old)?;
                    }
                    events.remove(j);
                    fixed += 1;
                }
            }
            if fixed == 0 && !verbose {
                return Ok(log);
            }
            if mode == DbmMode::Check {
                log += &format!("Summary of cares with no referrals attached: {fixed}\r\n");
                return Ok(log);
            }
            log += &format!("Summary of cares that had a referral attached: {fixed}\r\n");
        }
        "TaskListsWithCircularParentChild" => {
            let all = s.db.rows_text("SELECT TaskListNum,Parent FROM tasklist")?;
            let trunk: Vec<i64> = all.iter().filter(|r| r[1].as_i64() == 0).map(|r| r[0].as_i64()).collect();
            let mut rest: Vec<(i64, i64)> = all.iter().filter(|r| r[1].as_i64() != 0).map(|r| (r[0].as_i64(), r[1].as_i64())).collect();
            fn remove_descendants(rest: &mut Vec<(i64, i64)>, num: i64) {
                let children: Vec<(i64, i64)> = rest.iter().copied().filter(|x| x.1 == num).collect();
                for c in children {
                    remove_descendants(rest, c.0);
                    if let Some(i) = rest.iter().position(|x| *x == c) {
                        rest.remove(i);
                    }
                }
            }
            for t in trunk {
                remove_descendants(&mut rest, t);
            }
            match mode {
                DbmMode::Check => {
                    if !rest.is_empty() || verbose {
                        log += &format!("Task Lists with circular parent-child relationship: {}\r\n", rest.len());
                    }
                }
                DbmMode::Fix => {
                    let mut num = 0i64;
                    if !rest.is_empty() {
                        exec(s, "INSERT INTO tasklist (Descript,Parent,DateTL,IsRepeating,DateType,FromNum,ObjectType,DateTimeEntry) VALUES('FIX TASKLISTS',0,'0001-01-01',0,0,0,0,CURDATE())")?;
                        num = count(s, "SELECT LAST_INSERT_ID()")?;
                    }
                    for (t, _) in &rest {
                        exec(s, &format!("UPDATE tasklist SET Parent={num} WHERE TaskListNum={t}"))?;
                    }
                    if !rest.is_empty() || verbose {
                        log += &format!("Task Lists with circular parent-child relationship corrected: {}\r\n", rest.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "TimeCardRuleEmployeeNumInvalid" => {
            let w = "WHERE timecardrule.EmployeeNum!=0 AND timecardrule.EmployeeNum NOT IN(SELECT employee.EmployeeNum FROM employee)";
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) FROM timecardrule {w}"))?;
                    if n > 0 || verbose {
                        log += &line("Time card rules found with invalid employee number: ", n);
                    }
                }
                DbmMode::Fix => {
                    let n = exec(s, &format!("UPDATE timecardrule SET timecardrule.EmployeeNum=0 {w}"))?;
                    if n > 0 || verbose {
                        log += &line("Time card rules applied to All Employees due to invalid employee number: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ToothChartInvalidDrawingSegments" => {
            let nums = longs(s, &super::pat_sql("SELECT ToothInitialNum FROM toothinitial WHERE (DrawingSegment LIKE '%,;%' OR DrawingSegment LIKE '%;,%' OR DrawingSegment LIKE ',%' OR DrawingSegment LIKE '%,') ", "PatNum"))?;
            match mode {
                DbmMode::Check => {
                    if !nums.is_empty() || verbose {
                        log += &format!("Invalid tooth chart drawing segments found: {}\r\n", nums.len());
                    }
                }
                DbmMode::Fix => {
                    let mut n = 0;
                    if !nums.is_empty() {
                        n = exec(s, &format!("DELETE FROM toothinitial WHERE ToothInitialNum IN ({})", join(&nums)))?;
                    }
                    if n > 0 || verbose {
                        log += &format!("Number of invalid tooth chart drawing segments removed: {n}\r\n");
                    }
                    let logs: Vec<Log> = nums.iter().map(|k| dlog(*k, DbmLogFKeyType::ToothInitial, DbmLogActionType::Delete, "Removed row with invalid drawing segment from toothintial.")).collect();
                    insert_logs(s, name, &logs)?;
                }
                DbmMode::Breakdown => {}
            }
        }
        "ToothChartInvalidInitialTypes" => {
            let nums = longs(s, "SELECT ToothInitialNum FROM toothinitial WHERE InitialType > 10")?;
            match mode {
                DbmMode::Check => {
                    if !nums.is_empty() || verbose {
                        log += &format!("Invalid tooth chart annotations found: {}\r\n", nums.len());
                    }
                }
                DbmMode::Fix => {
                    let mut n = 0;
                    if !nums.is_empty() {
                        n = exec(s, &format!("DELETE FROM toothinitial WHERE ToothInitialNum IN ({})", join(&nums)))?;
                    }
                    log += &format!("Number of invalid tooth chart annotations removed: {n}\r\n");
                }
                DbmMode::Breakdown => {}
            }
        }
        _ => return super::checks6::run(s, name, verbose, mode),
    }
    Ok(log)
}

/// POut.String: backslashes and quotes escaped (as they appear in 24.3's log text).
fn pout(t: &str) -> String {
    t.replace('\\', "\\\\").replace('\'', "\\'").replace('"', "\\\"")
}

/// Defs.GetByExactNameNeverZero: the category's definition with this name, else its first, else a new one.
fn never_zero_def(s: &mut Session, cat: i64, item: &str) -> Result<i64> {
    let defs = s.db.rows_text(&format!("SELECT DefNum,ItemName FROM definition WHERE Category={cat} ORDER BY ItemOrder"))?;
    if defs.is_empty() {
        let mut d = Def { category: DefCat(cat), item_order: 0, item_name: item.into(), ..Default::default() };
        s.db.insert(&mut d)?;
        crate::security_log::write(&mut s.db, &s.user, EnumPermType::DefEdit, 0, &format!("Definition created: {item} with category: Proc Code Cats"), 0)?;
        return Ok(d.def_num);
    }
    Ok(defs.iter().find(|d| d[1].as_str() == item).unwrap_or(&defs[0])[0].as_i64())
}
