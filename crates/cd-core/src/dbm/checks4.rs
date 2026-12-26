//! More DatabaseMaintenances methods ported from 24.3 by hand: appointments, autocodes, automation, benefits, billing
//! types, claims, claim payments, clinics and the notes checks.
use super::checks::{count, exec, join, longs, pref_long, signal};
use super::checks2::{date_of, fixed2, line};
use super::DbmMode;
use crate::format::{currency, name_fl, short_date_raw};
use crate::user_query::net_date_time;
use crate::{Result, Session};
use cd_model::*;

/// The methods ported here.
pub const BUILT: &[&str] = &[
    "AppointmentPlannedDuplicateItemOrderPlanned",
    "AppointmentScheduledWithCompletedProcs",
    "AppointmentsNoDateOrProcs",
    "AppointmentsNoPattern",
    "AutoCodesDeleteWithNoItems",
    "AutomationTriggersWithNoSheetDefs",
    "BenefitsWithExactDuplicatesForInsPlan",
    "BenefitsWithPartialDuplicatesForInsPlan",
    "BillingTypesInvalid",
    "ClaimDeleteWithNoClaimProcs",
    "ClaimMissingProcedures",
    "ClaimPaymentCheckAmt",
    "ClaimPaymentsNotPartialWithNoClaimProcs",
    "ClaimProcDateNotMatchPayment",
    "ClaimProcUpdateStatusWithInvalidClaim",
    "ClaimProcWithInvalidClaimNum",
    "ClaimWithInvalidInsSub",
    "ClaimWriteoffSum",
    "ClinicNumMissingInvalid",
    "DatesNoZeros",
    "NotesWithTooMuchWhiteSpace",
    "SpecialCharactersInNotes",
    "TransactionsWithFutureDates",
];

/// The appointment table's audit permissions (CrudAuditPerm for Appointment).
const APPT_PERMS: &str = "96,25,27,26,237,238";

/// One DbmLog row waiting for DbmLogs.InsertMany.
pub(super) struct Log {
    pub key: i64,
    pub t: DbmLogFKeyType,
    pub a: DbmLogActionType,
    pub text: String,
}

pub(super) fn log(key: i64, t: DbmLogFKeyType, a: DbmLogActionType, text: impl Into<String>) -> Log {
    Log { key, t, a, text: text.into() }
}

/// DbmLogs.InsertMany.
pub(super) fn insert_logs(s: &mut Session, method: &str, logs: &[Log]) -> Result<()> {
    for l in logs {
        let mut row = DbmLog { user_num: s.user.user_num, f_key: l.key, f_key_type: l.t, action_type: l.a, method_name: method.into(), log_text: l.text.clone(), ..Default::default() };
        s.db.insert(&mut row)?;
    }
    Ok(())
}

/// SecurityLogs.GetFromFKeysAndType (key and FKey of each), then the table's ClearFkey.
pub(super) fn clear_fkeys(s: &mut Session, keys: &[i64], perms: &str) -> Result<Vec<(i64, i64)>> {
    let nonzero: Vec<i64> = keys.iter().copied().filter(|k| *k != 0).collect();
    if nonzero.is_empty() {
        return Ok(vec![]);
    }
    let found: Vec<(i64, i64)> = s.db.rows_text(&format!("SELECT SecurityLogNum,FKey FROM securitylog WHERE FKey IN({}) AND PermType IN({perms})", join(&nonzero)))?.iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect();
    exec(s, &format!("UPDATE securitylog SET FKey=0 WHERE FKey IN ({}) AND PermType IN ({perms})", join(keys)))?;
    Ok(found)
}

/// "Manual fix needed" / break down rows for the checks whose Check and Fix only report.
fn manual(log: &mut String, n: usize) {
    *log += "\r\n";
    if n != 0 {
        *log += "   Manual fix needed.  Double click to see a break down.\r\n";
    }
}

/// Patients.GetNameFirstOrPrefL.
fn first_or_pref_l(last: &str, first: &str, preferred: &str) -> String {
    let mut out = if preferred.is_empty() { first.to_string() } else { preferred.to_string() };
    if !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
    out + last
}

/// The DataTable double text (.NET's shortest round trip) of a value the server sent as text.
fn dbl(v: &cd_model::table::Val) -> String {
    let x = v.as_f64();
    let t = format!("{x}");
    if t == "-0" { "0".into() } else { t }
}

pub fn run(s: &mut Session, name: &str, verbose: bool, mode: DbmMode) -> Result<String> {
    let mut log = String::new();
    match name {
        "AppointmentsNoPattern" => {
            let n = s.db.rows_text("SELECT AptNum FROM appointment WHERE Pattern=''")?.len();
            match mode {
                DbmMode::Check => {
                    if n > 0 || verbose {
                        log += &line("Appointments found with zero length: ", n);
                    }
                }
                DbmMode::Fix => {
                    if n > 0 {
                        let mut logs = vec![];
                        let w = "WHERE P.AptNum=A.AptNum AND A.Pattern=''";
                        let procs = s.db.rows_text(&format!("SELECT P.ProcNum,P.AptNum FROM procedurelog P,appointment A {w}"))?;
                        exec(s, &format!("UPDATE procedurelog P, appointment A SET P.AptNum=0 {w}"))?;
                        for r in &procs {
                            logs.push(self::log(r[0].as_i64(), DbmLogFKeyType::Procedure, DbmLogActionType::Update, format!("Updated AptNum from {} to 0 from AppointmentsNoPattern", r[1].as_i64())));
                        }
                        let w = "WHERE P.PlannedAptNum=A.AptNum AND A.Pattern=''";
                        let procs = s.db.rows_text(&format!("SELECT P.ProcNum,P.PlannedAptNum FROM procedurelog P,appointment A {w}"))?;
                        exec(s, &format!("UPDATE procedurelog P, appointment A SET P.PlannedAptNum=0 {w}"))?;
                        for r in &procs {
                            logs.push(self::log(r[0].as_i64(), DbmLogFKeyType::Procedure, DbmLogActionType::Update, format!("Updated PlannedAptNum from {} to 0 from AppointmentsNoPattern", r[1].as_i64())));
                        }
                        let apts = longs(s, "SELECT appointment.AptNum FROM appointment WHERE Pattern=''")?;
                        if !apts.is_empty() {
                            for (num, fkey) in clear_fkeys(s, &apts, APPT_PERMS)? {
                                logs.push(self::log(num, DbmLogFKeyType::Securitylog, DbmLogActionType::Delete, format!("Updated FKey from {fkey} to 0.")));
                            }
                            for a in &apts {
                                logs.push(self::log(*a, DbmLogFKeyType::Appointment, DbmLogActionType::Delete, "Deleted appointment with no pattern"));
                            }
                            let list: Vec<Appointment> = s.db.query_text(&format!("SELECT * FROM appointment WHERE AptNum IN({})", join(&apts)))?;
                            for a in &list {
                                let h = s.history_entry_num(a, HistAppointmentAction::Deleted)?;
                                logs.push(self::log(h, DbmLogFKeyType::HistAppointment, DbmLogActionType::Insert, "Inserted hist appointment."));
                            }
                        }
                        exec(s, "DELETE FROM appointment WHERE Pattern=''")?;
                        insert_logs(s, name, &logs)?;
                    }
                    if n != 0 || verbose {
                        log += &format!("Appointments deleted with zero length: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "AppointmentsNoDateOrProcs" => {
            let w = "WHERE AptStatus=1 AND YEAR(AptDateTime)<1880 AND NOT EXISTS(SELECT * FROM procedurelog WHERE procedurelog.AptNum=appointment.AptNum)";
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) FROM appointment {w}"))?;
                    if n != 0 || verbose {
                        log += &format!("Appointments found with no date and no procs: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let mut logs = vec![];
                    let apts = longs(s, &format!("SELECT appointment.AptNum FROM appointment {w}"))?;
                    if !apts.is_empty() {
                        let secs = clear_fkeys(s, &apts, APPT_PERMS)?;
                        for a in &apts {
                            logs.push(self::log(*a, DbmLogFKeyType::Appointment, DbmLogActionType::Delete, "Deleted appointment from AppointmentsNoDateOrProcs."));
                        }
                        for (num, _) in secs {
                            logs.push(self::log(num, DbmLogFKeyType::Securitylog, DbmLogActionType::Update, "Cleared securitylog FKey column."));
                        }
                        let list: Vec<Appointment> = s.db.query_text(&format!("SELECT * FROM appointment WHERE AptNum IN({})", join(&apts)))?;
                        for a in &list {
                            let h = s.history_entry_num(a, HistAppointmentAction::Deleted)?;
                            logs.push(self::log(h, DbmLogFKeyType::HistAppointment, DbmLogActionType::Insert, "Inserted hist appointment."));
                        }
                    }
                    let n = exec(s, &format!("DELETE FROM appointment {w}"))?;
                    if n != 0 || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &format!("Appointments deleted due to no date and no procs: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "AppointmentPlannedDuplicateItemOrderPlanned" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(DISTINCT a.PatNum) AS COUNT FROM (SELECT PatNum, COUNT(*) FROM appointment WHERE AptStatus=6 GROUP BY PatNum, ItemOrderPlanned HAVING COUNT(*)>1) a")?;
                if n != 0 || verbose {
                    log += &line("Appointments with status set to planned without Planned Appointment: ", n);
                }
            }
            DbmMode::Fix => {
                let pats = longs(s, "SELECT PatNum FROM appointment WHERE AptStatus=6 GROUP BY PatNum, ItemOrderPlanned HAVING COUNT(*)>1")?;
                if !pats.is_empty() || verbose {
                    let mut logs = vec![];
                    for p in &pats {
                        let list: Vec<Appointment> = s.db.query_text(&format!("SELECT * FROM appointment WHERE appointment.AptStatus=6 AND appointment.PatNum={p}"))?;
                        for (j, a) in list.iter().enumerate() {
                            let want = j as i64 + 1;
                            if want != a.item_order_planned as i64 {
                                exec(s, &format!("UPDATE appointment SET ItemOrderPlanned={want} WHERE AptNum={}", a.apt_num))?;
                                logs.push(self::log(a.apt_num, DbmLogFKeyType::Appointment, DbmLogActionType::Insert, format!("Updated Appointment.ItemOrderPlanned from{} to {want}", a.item_order_planned)));
                            }
                        }
                    }
                    insert_logs(s, name, &logs)?;
                    log += &line("Appointments updated with duplicate ItemOrderPlanned values: ", pats.len());
                }
            }
            DbmMode::Breakdown => {}
        },
        "AppointmentScheduledWithCompletedProcs" => {
            let rows = s.db.rows_text(
                "SELECT DISTINCT appointment.PatNum, CONCAT(LName,', ',FName) AS PatName, appointment.AptDateTime FROM appointment INNER JOIN patient ON patient.PatNum=appointment.PatNum \
                 INNER JOIN procedurelog ON procedurelog.AptNum=appointment.AptNum WHERE AptStatus = 1 AND procedurelog.ProcStatus=2 ORDER BY PatName",
            )?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("Scheduled appointments with completed procedures attached: {}", rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => manual(&mut log, rows.len()),
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += ", including:\r\n";
                        for r in &rows {
                            log += &format!("   {}-{}  Appt Date:{}\r\n", r[0].as_str(), r[1].as_str(), short_date_raw(date_of(&r[2])));
                        }
                        log += "   They need to be fixed manually.\r\n";
                    }
                }
            }
        }
        "AutoCodesDeleteWithNoItems" => {
            let w = "WHERE NOT EXISTS(\r\n\t\t\t\t\t\tSELECT * FROM autocodeitem WHERE autocodeitem.AutoCodeNum=autocode.AutoCodeNum)";
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) FROM autocode {w}"))?;
                    if n != 0 || verbose {
                        log += &line("Autocodes found with no items: ", n);
                    }
                }
                DbmMode::Fix => {
                    let list = s.db.rows_text("SELECT AutoCodeNum,Description FROM autocode WHERE NOT EXISTS(SELECT * FROM autocodeitem WHERE autocodeitem.AutoCodeNum=autocode.AutoCodeNum)")?;
                    let n = exec(s, &format!("DELETE FROM autocode {w}"))?;
                    let logs: Vec<Log> = list.iter().map(|r| self::log(r[0].as_i64(), DbmLogFKeyType::AutoCode, DbmLogActionType::Delete, format!("Deleted AutoCode:{} from AutoCodesDeleteWithNoItems", r[1].as_str()))).collect();
                    if n > 0 {
                        signal(s, InvalidType::AutoCodes)?;
                    }
                    if n != 0 || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &line("Autocodes deleted due to no items: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "AutomationTriggersWithNoSheetDefs" => {
            let w = "WHERE automation.SheetDefNum!=0 AND NOT EXISTS(\r\n\t\t\t\t\tSELECT SheetDefNum FROM sheetdef WHERE automation.SheetDefNum=sheetdef.SheetDefNum)";
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) FROM automation {w}"))?;
                    if n != 0 || verbose {
                        log += &line("Automation triggers found with no sheet defs: ", n);
                    }
                }
                DbmMode::Fix => {
                    let list = longs(s, &format!("SELECT AutomationNum FROM automation {w}"))?;
                    let n = exec(s, &format!("DELETE FROM automation {w}"))?;
                    let logs: Vec<Log> = list.iter().map(|k| self::log(*k, DbmLogFKeyType::Automation, DbmLogActionType::Delete, "Deleted automation from AutomationTriggersWithNoSheetDefs.")).collect();
                    if n != 0 || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &line("Automation triggers deleted due to no sheet defs: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "BenefitsWithExactDuplicatesForInsPlan" => {
            const COLS: &str = "BenefitNum, PlanNum, PatPlanNum, CovCatNum, BenefitType, Percent, MonetaryAmt, TimePeriod, QuantityQualifier, Quantity, CodeNum, CoverageLevel, CodeGroupNum, TreatArea";
            let on = ["PlanNum", "PatPlanNum", "CovCatNum", "BenefitType", "Percent", "MonetaryAmt", "TimePeriod", "QuantityQualifier", "Quantity", "CodeNum", "CoverageLevel", "CodeGroupNum", "TreatArea"]
                .iter()
                .map(|c| format!("AND ben.{c}=ben2.{c} "))
                .collect::<String>();
            let group = "GROUP BY PlanNum, PatPlanNum, CovCatNum, BenefitType, Percent, MonetaryAmt, TimePeriod, QuantityQualifier, Quantity, CodeNum, CoverageLevel, CodeGroupNum, TreatArea ";
            let inner = format!(
                "SELECT DISTINCT ben2.BenefitNum FROM (SELECT {COLS}, COUNT(*) FROM (SELECT {COLS} FROM benefit ORDER BY BenefitNum ASC) ben3 {group}HAVING COUNT(*) > 1) ben \
                 INNER JOIN (SELECT {COLS} FROM benefit) ben2 ON ben.PlanNum=ben2.PlanNum {}AND ben.BenefitNum!=ben2.BenefitNum",
                on.trim_start_matches("AND ben.PlanNum=ben2.PlanNum ")
            );
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) DuplicateCount FROM ({inner}) ben4"))?;
                    if n > 0 || verbose {
                        log += &format!("Duplicate benefits found: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let keys = longs(s, &inner)?;
                    if !keys.is_empty() || verbose {
                        let logs: Vec<Log> = keys.iter().map(|k| self::log(*k, DbmLogFKeyType::Benefit, DbmLogActionType::Delete, "Deleted duplicate benefit.")).collect();
                        let mut n = 0;
                        if !keys.is_empty() {
                            n = exec(s, &format!("DELETE FROM benefit WHERE BenefitNum IN ({})", join(&keys)))?;
                            insert_logs(s, name, &logs)?;
                        }
                        log += &format!("Duplicate benefits deleted: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "BenefitsWithPartialDuplicatesForInsPlan" => {
            let rows = s.db.rows_text(
                "SELECT DISTINCT employer.EmpName,carrier.CarrierName,carrier.Phone,carrier.Address,carrier.City,carrier.State,carrier.Zip, insplan.GroupNum,insplan.GroupName, carrier.NoSendElect,carrier.ElectID, \
                 (SELECT COUNT(DISTINCT Subscriber) FROM inssub WHERE insplan.PlanNum=inssub.PlanNum) subscribers, insplan.PlanNum FROM benefit ben INNER JOIN benefit ben2 ON ben.PlanNum=ben2.PlanNum \
                 AND ben.PatPlanNum=ben2.PatPlanNum AND ben.CovCatNum=ben2.CovCatNum AND ben.BenefitType=ben2.BenefitType AND (ben.Percent!=ben2.Percent OR ben.MonetaryAmt!=ben2.MonetaryAmt) \
                 AND ben.TimePeriod=ben2.TimePeriod AND ben.QuantityQualifier=ben2.QuantityQualifier AND ben.Quantity=ben2.Quantity AND ben.CodeNum=ben2.CodeNum AND ben.CodeGroupNum=ben2.CodeGroupNum \
                 AND ben.CoverageLevel=ben2.CoverageLevel AND ben.BenefitNum<ben2.BenefitNum INNER JOIN insplan ON insplan.PlanNum=ben.PlanNum LEFT JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum \
                 LEFT JOIN employer ON employer.EmployerNum=insplan.EmployerNum",
            )?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("Insurance plans with partial duplicate benefits found: {}", rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => manual(&mut log, rows.len()),
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += ", including:\r\n";
                        for r in &rows {
                            let c = |i: usize| r[i].as_str();
                            log += &format!(
                                "   Employer: {},  Carrier: {},  Phone: {},  Address: {},  City: {},  ST: {},  Zip: {},  Group#: {},  GroupName: {},  NoE: {},  ElectID: {},  Subs: {}\r\n",
                                c(0),
                                c(1),
                                c(2),
                                c(3),
                                c(4),
                                c(5),
                                c(6),
                                c(7),
                                c(8),
                                if c(9) == "1" { "X" } else { " " },
                                c(10),
                                c(11)
                            );
                        }
                        log += "   They need to be fixed manually.\r\n";
                    }
                }
            }
        }
        "BillingTypesInvalid" => {
            let bt: i64 = s.db.rows_text("SELECT ValueString FROM preference WHERE PrefName='PracticeDefaultBillType'")?.first().map_or(0, |r| r[0].as_str().trim().parse().unwrap_or(0));
            let exists = count(s, &format!("SELECT COUNT(*) FROM definition WHERE Category=4 AND definition.DefNum={bt}"))?;
            match mode {
                DbmMode::Check => {
                    if exists != 1 {
                        log += "No default billing type set.\r\n";
                    } else if verbose {
                        log += "Default practice billing type verified.\r\n";
                    }
                    let n = count(s, "SELECT COUNT(*) FROM patient WHERE NOT EXISTS(SELECT * FROM definition WHERE Category=4 AND patient.BillingType=definition.DefNum)")?;
                    if n != 0 || verbose {
                        log += &line("Patients with invalid billing type: ", n);
                    }
                }
                DbmMode::Fix => {
                    if exists != 1 {
                        let mut t = longs(s, "SELECT DefNum FROM definition WHERE Category=4 AND IsHidden=0 ORDER BY ItemOrder")?;
                        if t.is_empty() {
                            t = longs(s, "SELECT DefNum FROM definition WHERE Category=4 ORDER BY ItemOrder")?;
                        }
                        let first = t.first().copied().unwrap_or(0);
                        exec(s, &format!("UPDATE preference SET ValueString='{first}' WHERE PrefName='PracticeDefaultBillType'"))?;
                        log += "Default billing type preference was set due to being invalid.\r\n";
                    }
                    let def = pref_long(s, "PracticeDefaultBillType")?;
                    let n = exec(s, &format!("UPDATE patient SET patient.BillingType={def} WHERE NOT EXISTS(SELECT * FROM definition WHERE Category=4 AND patient.BillingType=definition.DefNum)"))?;
                    if n != 0 || verbose {
                        log += &line("Patients billing type set to default due to being invalid: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimDeleteWithNoClaimProcs" => {
            let w = &super::pat_sql("WHERE NOT EXISTS(SELECT * FROM claimproc WHERE claim.ClaimNum=claimproc.ClaimNum AND IsOverPay=0)", "PatNum");
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) FROM claim {w}"))?;
                    if n != 0 || verbose {
                        log += &format!("Claims found with no claimprocs: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let mut logs = vec![];
                    let claims = longs(s, &format!("SELECT claim.ClaimNum FROM claim {w}"))?;
                    if !claims.is_empty() {
                        for (num, fkey) in clear_fkeys(s, &claims, "95")? {
                            logs.push(self::log(num, DbmLogFKeyType::Securitylog, DbmLogActionType::Update, format!("Updated FKey from {fkey} to 0 from ClaimDeleteWithNoClaimProcs.")));
                        }
                    }
                    let n = exec(s, &format!("DELETE FROM claim {w}"))?;
                    for c in &claims {
                        logs.push(self::log(*c, DbmLogFKeyType::Claim, DbmLogActionType::Delete, "Deleted claim from ClaimDeleteWithNoClaimProcs"));
                    }
                    if n != 0 || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &format!("Claims deleted due to no claimprocs: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimWriteoffSum" => {
            let rows = s.db.rows_text(
                "SELECT claim.ClaimNum,SUM(claimproc.WriteOff) sumwo,claim.WriteOff FROM claim,claimproc WHERE claim.ClaimNum=claimproc.ClaimNum GROUP BY claim.ClaimNum,claim.WriteOff \
                 HAVING sumwo-claim.WriteOff > .01 OR sumwo-claim.WriteOff < -.01",
            )?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Claim writeoff sums found incorrect: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut logs = vec![];
                    for r in &rows {
                        let claim = r[0].as_i64();
                        let exists = !longs(s, &format!("SELECT ClaimNum FROM claim WHERE ClaimNum={claim}"))?.is_empty();
                        exec(s, &format!("UPDATE claim SET WriteOff='{}' WHERE ClaimNum={claim}", r[1].as_f64()))?;
                        if exists {
                            logs.push(self::log(claim, DbmLogFKeyType::Claim, DbmLogActionType::Update, format!("Updated the WriteOff from {} to {} from ClaimWriteoffSum", dbl(&r[2]), dbl(&r[1]))));
                        }
                    }
                    if !rows.is_empty() || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &line("Claim writeoff sums fixed: ", rows.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimMissingProcedures" => {
            let rows = s.db.rows_text(
                "SELECT patient.Lname 'Last Name',patient.FName 'First Name',DATE(claim.DateService) 'Claim Date',claim.ClaimType 'Claim Type',claim.ClaimFee 'Claim Fee',GROUP_CONCAT(claimproc.CodeSent) AS 'Codes Sent' \
                 FROM claimproc INNER JOIN claim ON claimproc.ClaimNum=claim.ClaimNum INNER JOIN patient ON patient.PatNum=claim.PatNum WHERE claimproc.ProcNum=0 AND claimproc.CodeSent!='' \
                 GROUP BY claim.ClaimNum ORDER BY patient.PatNum,claim.DateService,claim.ClaimNum",
            )?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log += &format!("Claims with missing procedures: {}", rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    if !rows.is_empty() {
                        log += "\r\nManual fix needed. Double click to see a break down.";
                    }
                }
                DbmMode::Breakdown => {
                    if rows.is_empty() {
                        return Ok(log);
                    }
                    log += ", including:\r\n";
                    let heads = ["Last Name", "First Name", "Claim Date", "Claim Type", "Claim Fee", "Codes Sent"];
                    let raw = |r: &Vec<cd_model::table::Val>, j: usize| -> String {
                        match j {
                            2 => short_date_raw(date_of(&r[j])),
                            4 => dbl(&r[j]),
                            _ => r[j].as_str(),
                        }
                    };
                    let mut cols = vec![];
                    for (j, h) in heads.iter().enumerate() {
                        // OrderByDescending(Length).FirstOrDefault(): the first of the longest.
                        let mut longest: Option<String> = None;
                        for r in &rows {
                            let v = raw(r, j);
                            if longest.as_ref().is_none_or(|l| v.chars().count() > l.chars().count()) {
                                longest = Some(v);
                            }
                        }
                        let width = match longest {
                            Some(v) if !v.is_empty() => v.chars().count(),
                            _ => 100,
                        };
                        let mut t = h.to_string();
                        if t.len() < width {
                            t += &" ".repeat(width - t.len());
                        }
                        cols.push(t);
                    }
                    log += &format!("{}\r\n{}\r\n", cols.join(" | "), "-".repeat(93));
                    for r in &rows {
                        let mut vals = vec![];
                        for (j, h) in heads.iter().enumerate() {
                            let mut v = match j {
                                3 => match r[j].as_str().as_str() {
                                    "P" => "Primary".into(),
                                    "S" => "Secondary".into(),
                                    "PreAuth" => "PreAuth".into(),
                                    "Other" => "Other".into(),
                                    "Cap" => "Capitation".into(),
                                    t => t.to_string(),
                                },
                                4 => match r[j].as_str().trim().parse::<f64>() {
                                    Ok(x) => currency(x),
                                    Err(_) => r[j].as_str(),
                                },
                                _ => raw(r, j),
                            };
                            let n = v.chars().count();
                            if n < h.len() {
                                v += &" ".repeat(h.len() - n);
                            }
                            vals.push(v);
                        }
                        log += &format!("{}\r\n", vals.join(" | "));
                    }
                    log += "\r\nThey need to be fixed manually.";
                }
            }
        }
        "ClaimPaymentCheckAmt" => {
            let rows = s.db.rows_text(
                "SELECT claimproc.ClaimPaymentNum,ROUND(SUM(InsPayAmt),2) _sumpay,ROUND(CheckAmt,2) _checkamt,claimproc.PatNum FROM claimpayment,claimproc \
                 WHERE claimpayment.ClaimPaymentNum=claimproc.ClaimPaymentNum GROUP BY claimproc.ClaimPaymentNum,CheckAmt HAVING _sumpay!=_checkamt",
            )?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("Claim payment sums found incorrect: {}", rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => manual(&mut log, rows.len()),
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        let mut logs = vec![];
                        log += ", including:\r\n";
                        for r in &rows {
                            let (cpn, pat_num) = (r[0].as_i64(), r[3].as_i64());
                            let mut pat = s.db.select_one::<Patient>(pat_num)?;
                            let cp = s.db.rows_text(&format!("SELECT CheckDate,CheckAmt,IsPartial FROM claimpayment WHERE ClaimPaymentNum={cpn}"))?;
                            if pat.is_none() {
                                let mut dummy = Patient {
                                    pat_num,
                                    guarantor: pat_num,
                                    f_name: "MISSING".into(),
                                    l_name: "PATIENT".into(),
                                    addr_note: format!("This patient was inserted due to claimprocs with invalid PatNum on {} while doing database maintenance.", short_date_raw(chrono::Local::now().date_naive())),
                                    billing_type: pref_long(s, "PracticeDefaultBillType")?,
                                    pat_status: PatientStatus::Archived,
                                    pri_prov: pref_long(s, "PracticeDefaultProv")?,
                                    sec_user_num_entry: s.user.user_num,
                                    ..Default::default()
                                };
                                s.db.insert_keep_key(&mut dummy)?;
                                logs.push(self::log(pat_num, DbmLogFKeyType::Patient, DbmLogActionType::Insert, "Inserted new patient from ClaimPaymentCheckAmt."));
                                super::checks2::dbm_log_sec(s, EnumPermType::PatientCreate, pat_num, "Recreated from DBM fix for ClaimPaymentCheckAmt.")?;
                                pat = s.db.select_one::<Patient>(pat_num)?;
                            }
                            let p = pat.unwrap_or_default();
                            let (date, amt, partial) = cp.first().map_or((cd_model::table::MIN_DATE, 0.0, false), |c| (date_of(&c[0]), c[1].as_f64(), c[2].as_i64() != 0));
                            log += &format!("   Patient: #{}:{} Date: {} Amount: {}", r[3].as_str(), first_or_pref_l(&p.l_name, &p.f_name, &p.preferred), short_date_raw(date), fixed2(amt));
                            if !partial {
                                let had = s.db.rows_text(&format!("SELECT ClaimPaymentNum,IsPartial from claimpayment WHERE ClaimPaymentNum={cpn}"))?;
                                exec(s, &format!("UPDATE claimpayment SET IsPartial=1 WHERE ClaimPaymentNum={cpn}"))?;
                                for h in &had {
                                    logs.push(self::log(h[0].as_i64(), DbmLogFKeyType::ClaimPayment, DbmLogActionType::Update, format!("Updated ClaimPaymentNum from {} to True from ClaimPaymentCheckAmt.", if h[1].as_i64() != 0 { "True" } else { "False" })));
                                }
                                log += " (row has been unlocked and marked as partial)";
                            }
                            log += "\r\n";
                        }
                        if !logs.is_empty() {
                            insert_logs(s, name, &logs)?;
                        }
                        log += "   They need to be fixed manually.\r\n";
                    }
                }
            }
        }
        "ClaimPaymentsNotPartialWithNoClaimProcs" => {
            let rows = s.db.rows_text(
                "SELECT claimpayment.CheckDate, definition.ItemName, claimpayment.CheckAmt, claimpayment.CarrierName, clinic.Description, claimpayment.Note FROM claimpayment \
                 INNER JOIN definition ON definition.DefNum=claimpayment.PayType LEFT JOIN clinic ON clinic.ClinicNum=claimpayment.ClinicNum WHERE claimpayment.IsPartial=0 \
                 AND NOT EXISTS( SELECT ClaimProcNum FROM claimproc WHERE claimproc.ClaimPaymentNum=claimpayment.ClaimPaymentNum ) ",
            )?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("Insurance payments with no claims attached that are not marked as partial: {}", rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => manual(&mut log, rows.len()),
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += ", including:\r\n";
                        for r in &rows {
                            let note = r[5].as_str();
                            let note = if note.chars().count() > 15 { format!("{}...", note.chars().take(15).collect::<String>()) } else { note };
                            log += &format!(
                                "   Date: {}, Type: {}, Amount: {}, Carrier: {}, Clinic: {}, Note: {note}\r\n",
                                short_date_raw(date_of(&r[0])),
                                r[1].as_str(),
                                currency(r[2].as_f64()),
                                r[3].as_str(),
                                r[4].as_str()
                            );
                        }
                        log += "   They need to be fixed manually.\r\n";
                    }
                }
            }
        }
        "ClaimProcDateNotMatchPayment" => match mode {
            DbmMode::Check => {
                let n = s.db.rows_text("SELECT claimproc.ClaimProcNum,claimpayment.CheckDate FROM claimproc,claimpayment WHERE claimproc.ClaimPaymentNum=claimpayment.ClaimPaymentNum AND claimproc.DateCP!=claimpayment.CheckDate")?.len();
                if n > 0 || verbose {
                    log += &format!("Claim payments with mismatched dates found: {n}\r\n   Double click to see a break down.\r\n");
                }
            }
            DbmMode::Fix | DbmMode::Breakdown => {
                let rows = s.db.rows_text(
                    "SELECT patient.LName,patient.FName,patient.MiddleI,claimproc.CodeSent,claim.DateService,claimproc.DateCP,claimpayment.CheckDate,claimproc.ClaimProcNum FROM claimproc,patient,claim,claimpayment \
                     WHERE claimproc.PatNum=patient.PatNum AND claimproc.ClaimNum=claim.ClaimNum AND claimproc.ClaimPaymentNum=claimpayment.ClaimPaymentNum AND claimproc.DateCP!=claimpayment.CheckDate",
                )?;
                let mut logs = vec![];
                let mut sb = String::new();
                if !rows.is_empty() || verbose {
                    sb += "Claim payments with mismatched dates (Patient Name, Code Sent, Date of Service, Old Date, New Date):\r\n";
                }
                for r in &rows {
                    let pat = format!("{}, {} {}", r[0].as_str(), r[1].as_str(), r[2].as_str()).trim().to_string();
                    let (svc, old, new, cp) = (date_of(&r[4]), date_of(&r[5]), date_of(&r[6]), r[7].as_i64());
                    let found = longs(s, &format!("SELECT ClaimProcNum FROM claimproc WHERE ClaimProcNum={cp}"))?;
                    if mode == DbmMode::Fix {
                        exec(s, &format!("UPDATE claimproc SET DateCP={} WHERE ClaimProcNum={cp}", new.format("'%Y-%m-%d'")))?;
                        let t = |d: chrono::NaiveDate| net_date_time(d.and_hms_opt(0, 0, 0).unwrap());
                        for k in found {
                            logs.push(self::log(k, DbmLogFKeyType::ClaimProc, DbmLogActionType::Update, format!("Updated DateCP from {} to {}.", t(old), t(new))));
                        }
                    } else {
                        sb += &format!("{pat}, {}, {}, {}, {}\r\n", r[3].as_str(), short_date_raw(svc), short_date_raw(old), short_date_raw(new));
                    }
                }
                if !rows.is_empty() || verbose {
                    insert_logs(s, name, &logs)?;
                    if mode == DbmMode::Fix {
                        log = format!("Claim payments with mismatched dates fixed: {}\r\n", rows.len());
                    } else {
                        sb += &format!("Claim payments with mismatched dates found: {}\r\n", rows.len());
                        log = sb;
                    }
                }
            }
        },
        "ClaimProcUpdateStatusWithInvalidClaim" => {
            let list = longs(s, "SELECT ClaimProcNum FROM claimproc WHERE Status=0 AND ClaimNum=0 AND InsPayAmt=0 AND WriteOff=0")?;
            if list.is_empty() && !verbose {
                return Ok(log);
            }
            match mode {
                DbmMode::Check => log += &format!("ClaimProcs with status 'NotReceived' found where no claim is attached: {}\r\n", list.len()),
                DbmMode::Fix => {
                    let mut logs = vec![];
                    if !list.is_empty() {
                        exec(s, &format!("UPDATE claimproc SET Status=6 WHERE ClaimProcNum IN({})", join(&list)))?;
                        // Row hashes are dropped, so the claimprocs are not rehashed.
                        for k in &list {
                            logs.push(self::log(*k, DbmLogFKeyType::ClaimProc, DbmLogActionType::Update, "Updated status of ClaimProc from 'NotReceived' to 'Estimate' because no claim was attached."));
                        }
                    }
                    insert_logs(s, name, &logs)?;
                    log += &format!("ClaimProcs with invalid claims set to Estimate: {}\r\n", list.len());
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimProcWithInvalidClaimNum" => {
            let w = &super::pat_sql("WHERE claimproc.ClaimNum!=0 AND NOT EXISTS(SELECT * FROM claim WHERE claim.ClaimNum=claimproc.ClaimNum) AND (claimproc.InsPayAmt!=0 OR claimproc.WriteOff!=0)", "claimproc.PatNum");
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) FROM claimproc {w}"))?;
                    if n > 0 || verbose {
                        log += &format!("Claimprocs found with invalid ClaimNum: {n}\r\n   Double click to see a break down.\r\n");
                    }
                }
                DbmMode::Fix | DbmMode::Breakdown => {
                    let cps: Vec<ClaimProc> = s.db.query_text(&format!("SELECT * FROM claimproc {w} GROUP BY claimproc.ClaimNum"))?;
                    let pats: Vec<i64> = cps.iter().map(|c| c.pat_num).collect();
                    let lims = if pats.is_empty() { vec![] } else { s.db.rows_text(&format!("SELECT PatNum,LName,FName,MiddleI,Preferred FROM patient WHERE PatNum IN ({})", join(&pats)))? };
                    let fl = |r: &Vec<cd_model::table::Val>| name_fl(&r[1].as_str(), &r[2].as_str(), &r[4].as_str(), &r[3].as_str());
                    if mode == DbmMode::Fix {
                        let mut logs = vec![];
                        for c in &cps {
                            let mut claim = Claim {
                                claim_num: c.claim_num,
                                pat_num: c.pat_num,
                                clinic_num: c.clinic_num,
                                claim_status: if c.status == ClaimProcStatus::Received { "R".into() } else { "W".into() },
                                plan_num: c.plan_num,
                                ins_sub_num: c.ins_sub_num,
                                prov_treat: c.prov_num,
                                sec_user_num_entry: s.user.user_num,
                                ..Default::default()
                            };
                            s.db.insert_keep_key(&mut claim)?;
                            let name_text = lims.iter().find(|r| r[0].as_i64() == c.pat_num).map_or_else(|| name_fl("", "", "", ""), fl);
                            logs.push(self::log(claim.claim_num, DbmLogFKeyType::Claim, DbmLogActionType::Insert, format!("Added new claim from ClaimProcWithInvalidClaimNum. {} - {name_text}", c.pat_num)));
                        }
                        insert_logs(s, name, &logs)?;
                        if !cps.is_empty() || verbose {
                            log += &format!("Claimprocs with invalid ClaimNums fixed: {}\r\n", cps.len());
                        }
                    } else {
                        let recent = s.db.rows_text(&format!("SELECT LogText FROM dbmlog WHERE MethodName='{name}' AND DATE(DateTimeEntry)=CURDATE()"))?;
                        if !cps.is_empty() {
                            log += "Claims will be created due to claimprocs with invalid ClaimNums for patients:\r\n";
                            for r in &lims {
                                log += &format!("{} - {}\r\n", r[0].as_i64(), fl(r));
                            }
                            log += "\r\n";
                        }
                        for r in &recent {
                            log += &format!("{}\r\n", r[0].as_str());
                        }
                    }
                }
            }
        }
        "ClaimWithInvalidInsSub" => {
            let from = "FROM claim LEFT JOIN inssub ON claim.InsSubNum=inssub.InsSubNum WHERE claim.PlanNum=0 AND ( inssub.PlanNum=0 OR inssub.PlanNum IS NULL )";
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) {from}"))?;
                    if n != 0 || verbose {
                        log += &format!("Claims with inssub with invalid PlanNum: {n}\r\n   Double click to see a break down.\r\n");
                    }
                }
                DbmMode::Breakdown => {
                    let claims: Vec<Claim> = s.db.query_text(&format!("SELECT claim.* {from}"))?;
                    if !claims.is_empty() || verbose {
                        let mut pats: Vec<i64> = vec![];
                        for c in &claims {
                            if !pats.contains(&c.pat_num) {
                                pats.push(c.pat_num);
                            }
                        }
                        let lims = if pats.is_empty() { vec![] } else { s.db.rows_text(&format!("SELECT PatNum,LName,FName,MiddleI,Preferred FROM patient WHERE PatNum IN ({})", join(&pats)))? };
                        log += &format!("Claims with inssub with invalid PlanNum: {}\r\nPatients Affected: {}\r\n\r\n", claims.len(), pats.len());
                        for r in &lims {
                            let p = r[0].as_i64();
                            log += &format!("{} (PatNum:{p})\r\n", crate::format::name_lf(&r[1].as_str(), &r[2].as_str(), &r[4].as_str(), &r[3].as_str()));
                            for c in claims.iter().filter(|c| c.pat_num == p) {
                                log += &format!("    ClaimNum:{} DateService:{}\r\n", c.claim_num, short_date_raw(c.date_service));
                            }
                            log += "\r\n";
                        }
                    }
                }
                DbmMode::Fix => {
                    let rows = s.db.rows_text(&format!("SELECT claim.ClaimNum, claim.PatNum {from}"))?;
                    let n = rows.len();
                    let mut logs = vec![];
                    if n > 0 {
                        log += "Reenter insurance information for patients associated to UNKNOWN CARRIER.\r\n";
                    }
                    let before = count(s, "SELECT COUNT(*) FROM carrier WHERE CarrierName='UNKNOWN CARRIER' AND Phone=''")?;
                    let unknown = s.carrier_by_name_and_phone("UNKNOWN CARRIER", "")?.carrier_num;
                    if before == 0 {
                        signal(s, InvalidType::Carriers)?;
                    }
                    for r in &rows {
                        let mut plan = InsPlan { is_hidden: true, carrier_num: unknown, sec_user_num_entry: s.user.user_num, has_ppo_subst_writeoffs: true, is_blue_book_enabled: true, ..Default::default() };
                        s.db.insert(&mut plan)?;
                        let descript = format!("{} - {}", plan.group_num, plan.group_name);
                        s.ins_edit_log_pub("PlanNum", "NEW", &plan.plan_num.to_string(), InsEditLogType::InsPlan, plan.plan_num, 0, &descript)?;
                        if s.db.select::<InsVerify>("WHERE FKey = ? AND VerifyType = ?", (plan.plan_num, VerifyTypes::InsuranceBenefit.0))?.is_empty() {
                            s.db.insert(&mut InsVerify { verify_type: VerifyTypes::InsuranceBenefit, f_key: plan.plan_num, ..Default::default() })?;
                        }
                        let claim_num = r[0].as_i64();
                        let mut sub = InsSub { plan_num: plan.plan_num, subscriber: r[1].as_i64(), subscriber_id: "unknown".into(), sec_user_num_entry: s.user.user_num, ..Default::default() };
                        s.db.insert(&mut sub)?;
                        s.db.insert(&mut InsEditPatLog { field_name: "InsSubNum".into(), user_num: s.user.user_num, old_value: "NEW".into(), new_value: sub.ins_sub_num.to_string(), log_type: InsEditPatLogType::Subscriber, f_key: sub.ins_sub_num, ..Default::default() })?;
                        logs.push(self::log(sub.ins_sub_num, DbmLogFKeyType::InsSub, DbmLogActionType::Insert, "Added new InsSub from ClaimWithInvalidInsSub."));
                        let old = s.db.rows_text(&format!("SELECT ClaimNum,PlanNum,InsSubNum FROM claim WHERE ClaimNum={claim_num}"))?;
                        exec(s, &format!("UPDATE claim SET PlanNum={},InsSubNum={} WHERE ClaimNum={claim_num}", plan.plan_num, sub.ins_sub_num))?;
                        for o in &old {
                            logs.push(self::log(
                                o[0].as_i64(),
                                DbmLogFKeyType::Claim,
                                DbmLogActionType::Update,
                                format!("Updated PlanNum from {} to {} and InsSubNum from {} to {} from ClaimWithInvalidInsSub", o[1].as_i64(), plan.plan_num, o[2].as_i64(), sub.ins_sub_num),
                            ));
                        }
                        let cps = s.db.rows_text(&format!("SELECT ClaimProcNum,PlanNum,InsSubNum FROM claimproc WHERE ClaimNum={claim_num}"))?;
                        exec(s, &format!("UPDATE claimproc SET PlanNum={},InsSubNum={} WHERE ClaimNum={claim_num}", plan.plan_num, sub.ins_sub_num))?;
                        for o in &cps {
                            logs.push(self::log(
                                o[0].as_i64(),
                                DbmLogFKeyType::ClaimProc,
                                DbmLogActionType::Update,
                                format!("Updated PlanNum from {} to {} and InsSubNum from {} to {} from ClaimWithInvalidInsSub", o[1].as_i64(), plan.plan_num, o[2].as_i64(), sub.ins_sub_num),
                            ));
                        }
                    }
                    if n > 0 || verbose {
                        insert_logs(s, name, &logs)?;
                        log += &format!("Claims with invalid InsSubNum fixed: {n}\r\n");
                    }
                }
            }
        }
        "ClinicNumMissingInvalid" => {
            let nums = longs(
                s,
                "\r\n\t\t\t\tSELECT procedurelog.ClinicNum \r\n\t\t\t\tFROM procedurelog \r\n\t\t\t\tWHERE procedurelog.ClinicNum > 0 \r\n\t\t\t\tAND procedurelog.ClinicNum NOT IN (SELECT ClinicNum FROM clinic) \r\n\t\t\t\tUNION \r\n\t\t\t\tSELECT patient.ClinicNum \r\n\t\t\t\tFROM patient\r\n\t\t\t\tWHERE patient.ClinicNum > 0 \r\n\t\t\t\tAND patient.ClinicNum NOT IN (SELECT ClinicNum FROM clinic) ",
            )?;
            match mode {
                DbmMode::Check => {
                    if !nums.is_empty() || verbose {
                        log += &format!("Clinics missing: {}\r\n", nums.len());
                    }
                }
                DbmMode::Fix => {
                    if !nums.is_empty() {
                        let mut logs = vec![];
                        for n in &nums {
                            let order = count(s, "SELECT MAX(ItemOrder) FROM clinic")? + 1;
                            let mut c = Clinic { clinic_num: *n, description: format!("INVALID CLINIC #{n}"), abbr: format!("INVALID #{n}"), item_order: order as i32, ..Default::default() };
                            s.db.insert_keep_key(&mut c)?;
                            logs.push(self::log(*n, DbmLogFKeyType::Clinic, DbmLogActionType::Insert, "Inserted clinic from ClinicNumMissingInvalid."));
                        }
                        log += &format!("Missing clinics added: {}\r\n", nums.len());
                        insert_logs(s, name, &logs)?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "DatesNoZeros" => {
            let db_name = s.db.rows_text("SELECT DATABASE()")?.first().map(|r| r[0].as_str()).unwrap_or_default();
            let cols = s.db.rows_text(&format!(
                "\r\n\t\t\t\tSELECT cols.TABLE_NAME, cols.COLUMN_NAME, cols.COLUMN_DEFAULT\r\n\t\t\t\tFROM information_schema.COLUMNS cols\r\n\t\t\t\tWHERE cols.DATA_TYPE IN ('datetime','date','timestamp')\r\n\t\t\t\tAND TABLE_SCHEMA = '{db_name}'"
            ))?;
            let mut total = 0usize;
            let (mut invalid, mut errors, mut cmds) = (vec![], vec![], vec![]);
            for c in &cols {
                let (t, col) = (c[0].as_str(), c[1].as_str());
                let res: Result<()> = (|| {
                    let pks = s.db.rows_text(&format!("SHOW KEYS FROM {t} WHERE Key_name='PRIMARY'"))?;
                    let Some(pk) = pks.first().map(|r| r[4].as_str()) else { return Ok(()) };
                    let bad = longs(s, &format!("SELECT {pk} FROM {t} WHERE {col} = '0000-00-00'"))?;
                    total += bad.len();
                    if !bad.is_empty() {
                        invalid.push(format!("{t}.{col}: Keys ({})", join(&bad)));
                        cmds.push(format!("UPDATE {t} SET {col} = DEFAULT WHERE {pk} IN ({})", join(&bad)));
                    }
                    Ok(())
                })();
                if let Err(e) = res {
                    errors.push(format!("{t}.{col}: {e}"));
                }
            }
            if !errors.is_empty() {
                log += &format!("Unable to check the following columns:\r\n{}\r\n", errors.join("\r\n"));
            }
            match mode {
                DbmMode::Check => {
                    if total > 0 || verbose {
                        log += &format!("Number of rows with invalid dates found: {total}\r\n   Double click to see a break down.\r\n");
                    }
                }
                DbmMode::Breakdown => {
                    if total > 0 || verbose {
                        log += &format!("Number of rows with invalid dates found: {total}\r\nThe following table.Column(s) have rows with invalid dates:\r\n{}", invalid.join("\r\n"));
                    }
                }
                DbmMode::Fix => {
                    if total > 0 || verbose {
                        for c in &cmds {
                            exec(s, c)?;
                        }
                        log += &format!("Number of rows with invalid dates fixed: {total}\r\n");
                    }
                }
            }
        }
        "NotesWithTooMuchWhiteSpace" => {
            let tables = [
                ("appointment", "Note", "AptNum"),
                ("commlog", "Note", "CommlogNum"),
                ("procnote", "Note", "ProcNoteNum"),
                ("patient", "FamFinUrgNote", "PatNum"),
                ("patient", "AddrNote", "PatNum"),
                ("patfield", "FieldValue", "PatFieldNum"),
                ("insplan", "PlanNote", "PlanNum"),
                ("inssub", "SubscNote", "InsSubNum"),
            ];
            // POut.String: backslashes doubled, so the tab, CR and LF stay as \t, \r and \n escapes in the query text.
            let t30 = "\\t".repeat(30);
            let sp300 = " ".repeat(300);
            let rn30 = "\\r\\n".repeat(30);
            let n30 = "\\n".repeat(30);
            let mut total = 0i64;
            let mut breakdown = String::new();
            let re_t = regex::Regex::new(&format!("{}\t*", "\t".repeat(30))).unwrap();
            let re_rn = regex::Regex::new(&format!("(?:\r\n){{30}}[\r\n]*")).unwrap();
            let re_n = regex::Regex::new("\n{30}\n*").unwrap();
            let re_sp = regex::Regex::new(&format!("{} *", " ".repeat(300))).unwrap();
            let re_mixed = regex::Regex::new(r"\s{150,}").unwrap();
            for (t, col, pk) in tables {
                let passes: [(String, &str); 4] = [
                    (format!("{col} LIKE '%{t30}%'"), "rows with too many tabs found:"),
                    (format!("{col} LIKE '%{rn30}%' OR {col} LIKE '%{n30}%'"), "rows with too many newlines found:"),
                    (format!("{col} LIKE '%{sp300}%' "), "rows with too many trailing white spaces found:"),
                    (format!("{col} REGEXP '[[:space:]]{{150,}}'"), "rows with too many consecutive white spaces found:"),
                ];
                for (i, (w, label)) in passes.iter().enumerate() {
                    match mode {
                        DbmMode::Check | DbmMode::Breakdown => {
                            let n = count(s, &format!("SELECT COUNT(*) FROM {t} WHERE {w}"))?;
                            total += n;
                            if mode == DbmMode::Breakdown {
                                breakdown += &format!("{t}.{col} {label} {n}\r\n");
                            }
                        }
                        DbmMode::Fix => {
                            let rows = s.db.rows_text(&format!("SELECT {pk},{col} FROM {t} WHERE {w}"))?;
                            for r in &rows {
                                let id = r[0].as_i64();
                                let old = r[1].as_str();
                                let new = match i {
                                    0 => re_t.replace_all(&old, "").into_owned(),
                                    1 => {
                                        let a = re_rn.replace_all(&old, "\r\n").into_owned();
                                        re_n.replace_all(&a, "\r\n").into_owned()
                                    }
                                    2 => re_sp.replace_all(&old, "").into_owned(),
                                    _ => re_mixed.replace_all(&old, " ").into_owned(),
                                };
                                s.db.execute(&format!("UPDATE {t} SET {col}=? WHERE {pk}=?"), (new, id))?;
                                total += 1;
                            }
                        }
                    }
                }
            }
            if total > 0 || verbose {
                log = match mode {
                    DbmMode::Breakdown => breakdown,
                    DbmMode::Check => format!("Notes with too much white space found: {total}\r\n   Double click to see a break down.\r\n"),
                    DbmMode::Fix => format!("Notes with too much white space fixed: {total}\r\n"),
                };
            }
        }
        "SpecialCharactersInNotes" => {
            let mut special: Vec<char> = vec![];
            let mut n = 0i64;
            let scan = |text: &str, special: &mut Vec<char>, n: &mut i64| {
                // A .NET string is UTF-16: characters beyond the BMP count as two units.
                for u in text.encode_utf16() {
                    let c = u as u32;
                    if (c < 126 && c > 31) || c == 9 || c == 10 || c == 13 {
                        continue;
                    }
                    *n += 1;
                    let ch = char::from_u32(c).unwrap_or('\u{FFFD}');
                    if !special.contains(&ch) {
                        special.push(ch);
                    }
                }
            };
            for r in s.db.rows_text("SELECT Note,ProcDescript FROM appointment WHERE (ProcDescript REGEXP '[^[:alnum:]^[:space:]^[:punct:]]+') OR (Note REGEXP '[^[:alnum:]^[:space:]^[:punct:]]+')")? {
                scan(&r[0].as_str(), &mut special, &mut n);
                scan(&r[1].as_str(), &mut special, &mut n);
            }
            for r in s.db.rows_text("SELECT AddrNote FROM patient WHERE AddrNote REGEXP '[^[:alnum:]^[:space:]]+'")? {
                scan(&r[0].as_str(), &mut special, &mut n);
            }
            for c in &special {
                log += &format!("{c} doesn't work.\r\n");
            }
            let tc = [
                ("adjustment", "AdjNote"),
                ("appointment", "Note"),
                ("commlog", "Note"),
                ("definition", "ItemName"),
                ("diseasedef", "DiseaseName"),
                ("patient", "Address"),
                ("patient", "Address2"),
                ("patient", "AddrNote"),
                ("patient", "MedUrgNote"),
                ("patient", "WirelessPhone"),
                ("patientnote", "FamFinancial"),
                ("patientnote", "Medical"),
                ("patientnote", "MedicalComp"),
                ("patientnote", "Service"),
                ("patientnote", "Treatment"),
                ("payment", "PayNote"),
                ("popup", "Description"),
                ("procnote", "Note"),
                ("securitylog", "LogText"),
            ];
            for (t, c) in tc {
                // POut.String("\0") escapes the null as \0.
                n += count(s, &format!("SELECT COUNT(*) FROM {t} WHERE {c} LIKE '%\\0%'"))?;
            }
            if n != 0 || verbose {
                log += &format!("{n} total special characters found.  The Spec Char tool will remove these characters.\r\n");
            }
        }
        "TransactionsWithFutureDates" => {
            if s.db.pref("FutureTransDatesAllowed")?.as_deref() == Some("1") {
                return Ok(log);
            }
            let payments_ok = s.db.pref("AccountAllowFutureDebits")?.as_deref() == Some("1");
            let today = chrono::Local::now().date_naive();
            let sql = s.trans_query_for(today, "")?;
            let rows = s.db.rows_text(&sql)?;
            // TranType, PriKey, PatNum, TranDate, TranAmount, ...
            let (ti, di, pi, ai) = (0, 3, 2, 4);
            let flagged: Vec<&Vec<cd_model::table::Val>> = rows
                .iter()
                .filter(|r| {
                    let t = r[ti].as_str();
                    if t == "PPCharge" || t == "PPCComplete" || date_of(&r[di]) <= today {
                        return false;
                    }
                    !(t == "PatPay" && payments_ok)
                })
                .collect();
            log += &format!("Future dated transactions found: {}", flagged.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    if !flagged.is_empty() || verbose {
                        log += "\r\nManual fix needed. Double click to see a break down.";
                    }
                }
                DbmMode::Breakdown => {
                    if !flagged.is_empty() {
                        log += ", including:\r\n";
                        for r in &flagged {
                            let t = match r[ti].as_str().as_str() {
                                "Adj" => "Adjustment",
                                "Claimproc" => "Claim procedure",
                                "PatPay" => "Patient payment",
                                "Proc" => "Procedure",
                                _ => "",
                            };
                            log += &format!("\r\n   {t} found for patient #{} dated {} amounting to {}", r[pi].as_i64(), short_date_raw(date_of(&r[di])), currency(r[ai].as_f64()));
                        }
                        log += "\r\nGo to patient accounts to find and manually correct future dates.";
                    }
                }
            }
        }
        _ => return super::checks5::run(s, name, verbose, mode),
    }
    Ok(log)
}
