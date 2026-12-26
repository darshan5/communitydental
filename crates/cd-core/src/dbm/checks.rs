//! The ported DatabaseMaintenances methods: each one's query, Check text, Fix and DbmLog rows as 24.3 has them.
use super::DbmMode;
use crate::{Result, Session};
use cd_model::*;

/// The methods ported so far.
pub const BUILT: &[&str] = &[
    "AuditTrailDeleteDuplicateApptCreate",
    "ClaimProcDeleteWithInvalidClaimNum",
    "ClaimProcWithInvalidProvNum",
    "ClaimProcWithInvalidSubNum",
    "ClockEventInFuture",
    "DocumentWithInvalidDate",
    "DocumentWithNoCategory",
    "PatPlanDeleteWithInvalidInsSubNum",
    "PatPlanDeleteWithInvalidPatNum",
    "PatPlanOrdinalZeroToOne",
    "PatientBadGuarantor",
    "PaymentMissingPaySplit",
    "PreferenceAllergiesIndicateNone",
    "PreferenceDateDepositsStarted",
    "PreferenceInsBillingProv",
    "PreferenceMedicationsIndicateNone",
    "PreferencePracticeProv",
    "PreferenceProblemsIndicateNone",
    "PreferenceTimeCardOvertimeFirstDayOfWeek",
    "ProcedurelogUnitQtyZero",
    "QuickPasteNoteWithInvalidCatNum",
    "RecallTriggerDeleteBadCodeNum",
    "RefAttachDeleteWithInvalidReferral",
    "ScheduleOpsInvalidScheduleNum",
    "SchedulesBlockoutStopBeforeStart",
    "SchedulesDeleteProvClosed",
    "SchedulesDeleteShort",
    "SheetsWithNoSheetFields",
    "SigMessageInFuture",
    "SignalInFuture",
    "StatementDateRangeMax",
    "StatementsWithInvalidDocNum",
    "TaskSubscriptionsInvalid",
    "TaskUnreadsWithoutTasksAttached",
    "UserodInvalidClinicNum",
    "UserodInvalidRestrictedClinic",
];

/// A check that counts with one query and fixes with one statement (no DbmLog rows).
struct Simple {
    name: &'static str,
    count: &'static str,
    found: &'static str,
    fix: &'static str,
    fixed: &'static str,
    /// A signal sent when rows were fixed.
    signal: Option<InvalidType>,
}

const SIMPLE: &[Simple] = &[
    Simple {
        name: "RefAttachDeleteWithInvalidReferral",
        count: "SELECT COUNT(*) FROM refattach WHERE ReferralNum NOT IN (SELECT ReferralNum FROM referral)",
        found: "Ref attachments found with invalid referrals: ",
        fix: "DELETE FROM refattach WHERE ReferralNum NOT IN (SELECT ReferralNum FROM referral)",
        fixed: "Ref attachments with invalid referrals deleted: ",
        signal: None,
    },
    Simple {
        name: "SchedulesBlockoutStopBeforeStart",
        count: "SELECT COUNT(*) FROM schedule WHERE StopTime<StartTime",
        found: "Schedules and blockouts having stop time before start time: ",
        fix: "DELETE FROM schedule WHERE StopTime<StartTime",
        fixed: "Schedules and blockouts having stop time before start time fixed: ",
        signal: None,
    },
    Simple {
        name: "SignalInFuture",
        count: "SELECT COUNT(*) FROM signalod WHERE SigDateTime > NOW()",
        found: "Signalod entries with future time: ",
        fix: "DELETE FROM signalod WHERE SigDateTime > NOW()",
        fixed: "Signalod entries with future times deleted: ",
        signal: None,
    },
    Simple {
        name: "SigMessageInFuture",
        count: "SELECT COUNT(*) FROM sigmessage WHERE MessageDateTime > NOW() OR AckDateTime > NOW()",
        found: "Sigmessage entries with future time: ",
        fix: "DELETE FROM sigmessage WHERE MessageDateTime > NOW() OR AckDateTime > NOW()",
        fixed: "Sigmessage entries with future times deleted: ",
        signal: None,
    },
    Simple {
        name: "StatementDateRangeMax",
        count: "SELECT COUNT(*) FROM statement WHERE DateRangeTo='9999-12-31'",
        found: "Statement DateRangeTo max found: ",
        fix: "UPDATE statement SET DateRangeTo='2200-01-01' WHERE DateRangeTo='9999-12-31'",
        fixed: "Statement DateRangeTo max fixed: ",
        signal: None,
    },
    Simple {
        name: "TaskUnreadsWithoutTasksAttached",
        count: "SELECT COUNT(*) FROM taskunread WHERE taskunread.TaskNum NOT IN(SELECT TaskNum FROM task)",
        found: "Unread task notifications for deleted tasks: ",
        fix: "DELETE FROM taskunread WHERE taskunread.TaskNum NOT IN(SELECT TaskNum FROM task)",
        fixed: "Unread task notifications for deleted tasks removed: ",
        signal: None,
    },
    Simple {
        name: "TaskSubscriptionsInvalid",
        count: "SELECT COUNT(*) FROM tasksubscription WHERE NOT EXISTS(SELECT * FROM tasklist WHERE tasksubscription.TaskListNum=tasklist.TaskListNum)",
        found: "Task subscriptions invalid: ",
        fix: "DELETE FROM tasksubscription WHERE NOT EXISTS(SELECT * FROM tasklist WHERE tasksubscription.TaskListNum=tasklist.TaskListNum)",
        fixed: "Task subscriptions deleted: ",
        signal: None,
    },
    Simple {
        name: "ScheduleOpsInvalidScheduleNum",
        count: "SELECT COUNT(*) FROM scheduleop WHERE NOT EXISTS(SELECT * FROM schedule WHERE scheduleop.ScheduleNum=schedule.ScheduleNum)",
        found: "Scheduleops with invalid ScheduleNums found: ",
        fix: "DELETE FROM scheduleop WHERE NOT EXISTS(SELECT * FROM schedule WHERE scheduleop.ScheduleNum=schedule.ScheduleNum)",
        fixed: "Scheduleops with invalid ScheduleNums deleted: ",
        signal: None,
    },
    Simple {
        name: "SchedulesDeleteProvClosed",
        count: "SELECT COUNT(*) FROM schedule WHERE SchedType=1 AND Status=1",
        found: "Schedules found which are causing printing issues: ",
        fix: "DELETE FROM schedule WHERE SchedType=1 AND Status=1",
        fixed: "Schedules deleted that were causing printing issues: ",
        signal: None,
    },
    Simple {
        name: "UserodInvalidClinicNum",
        count: "SELECT Count(*) FROM userod WHERE ClinicNum<>0 AND ClinicNum NOT IN (SELECT ClinicNum FROM clinic)",
        found: "Users found with invalid ClinicNum: ",
        fix: "UPDATE userod SET ClinicNum=0 WHERE ClinicNum<>0 AND ClinicNum NOT IN (SELECT ClinicNum FROM clinic)",
        fixed: "Users fixed with invalid ClinicNum: ",
        signal: None,
    },
    Simple {
        name: "UserodInvalidRestrictedClinic",
        count: "SELECT COUNT(*) FROM userod WHERE ClinicNum=0 AND ClinicIsRestricted=1",
        found: "Users found restricted to an invalid clinic: ",
        fix: "UPDATE userod SET ClinicIsRestricted=0 WHERE ClinicNum=0 AND ClinicIsRestricted=1",
        fixed: "Users fixed with restriction to an invalid clinic: ",
        signal: None,
    },
    Simple {
        name: "StatementsWithInvalidDocNum",
        count: "SELECT COUNT(*) FROM statement WHERE DocNum>0 AND DocNum NOT IN (SELECT DocNum FROM document)",
        found: "Statements with invalid DocNum found: ",
        fix: "UPDATE statement SET DocNum=0 WHERE DocNum>0 AND DocNum NOT IN (SELECT DocNum FROM document)",
        fixed: "Statements with invalid DocNum fixed: ",
        signal: None,
    },
    Simple {
        name: "RecallTriggerDeleteBadCodeNum",
        count: "SELECT COUNT(*) FROM recalltrigger WHERE NOT EXISTS (SELECT * FROM procedurecode WHERE procedurecode.CodeNum=recalltrigger.CodeNum)",
        found: "Recall triggers found with bad codenum: ",
        fix: "DELETE FROM recalltrigger\r\n\t\t\t\t\t\tWHERE NOT EXISTS (SELECT * FROM procedurecode WHERE procedurecode.CodeNum=recalltrigger.CodeNum)",
        fixed: "Recall triggers deleted due to bad codenum: ",
        signal: Some(InvalidType::RecallTypes),
    },
];

pub(super) fn count(s: &mut Session, sql: &str) -> Result<i64> {
    Ok(s.db.rows_text(sql)?.first().map_or(0, |r| r[0].as_i64()))
}

/// Db.GetListLong (text protocol, so ties come back in 24.3's order).
pub(super) fn longs(s: &mut Session, sql: &str) -> Result<Vec<i64>> {
    Ok(s.db.rows_text(sql)?.iter().map(|r| r[0].as_i64()).collect())
}

/// Db.NonQ: the rows the statement matched (24.3's connector reports found rows, not changed rows).
pub(super) fn exec(s: &mut Session, sql: &str) -> Result<i64> {
    Ok(s.db.execute_matched(sql)? as i64)
}

pub(super) fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
    s.db.insert(&mut sig)?;
    Ok(())
}

/// DbmLog rows for each key with one text.
pub(super) fn dbm_logs(s: &mut Session, method: &str, keys: &[i64], t: DbmLogFKeyType, a: DbmLogActionType, text: impl Fn(usize) -> String) -> Result<()> {
    for (i, k) in keys.iter().enumerate() {
        let mut l = DbmLog { user_num: s.user.user_num, f_key: *k, f_key_type: t, action_type: a, method_name: method.into(), log_text: text(i), ..Default::default() };
        s.db.insert(&mut l)?;
    }
    Ok(())
}

pub(super) fn pref_long(s: &mut Session, name: &str) -> Result<i64> {
    Ok(s.db.pref(name)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

/// Prefs.Update*: the value written when it changed.
pub(super) fn pref_set(s: &mut Session, name: &str, value: &str) -> Result<()> {
    if s.db.pref(name)?.unwrap_or_default() != value {
        s.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value.to_string(), name.to_string()))?;
    }
    Ok(())
}

pub fn run(s: &mut Session, name: &str, verbose: bool, mode: DbmMode) -> Result<String> {
    if let Some(m) = SIMPLE.iter().find(|m| m.name == name) {
        let mut log = String::new();
        match mode {
            DbmMode::Check => {
                let n = count(s, m.count)?;
                if n > 0 || verbose {
                    log += &format!("{}{n}\r\n", m.found);
                }
            }
            DbmMode::Fix => {
                let n = exec(s, m.fix)?;
                if n > 0 {
                    if let Some(t) = m.signal {
                        signal(s, t)?;
                    }
                }
                if n > 0 || verbose {
                    log += &format!("{}{n}\r\n", m.fixed);
                }
            }
            DbmMode::Breakdown => {}
        }
        return Ok(log);
    }
    let mut log = String::new();
    match name {
        "PreferenceInsBillingProv" => {
            if mode == DbmMode::Breakdown {
                return Ok(log);
            }
            let prov = pref_long(s, "InsBillingProv")?;
            if prov == 0 || prov == -1 || s.db.select_one::<Provider>(prov)?.is_some() {
                if verbose {
                    log += "Default insurance billing provider verified.\r\n";
                }
                return Ok(log);
            }
            log += "Invalid default insurance billing provider set.\r\n";
            if mode != DbmMode::Check {
                pref_set(s, "InsBillingProv", "0")?;
                log += "  Fixed.\r\n";
            }
        }
        "PreferencePracticeProv" => {
            if mode == DbmMode::Breakdown {
                return Ok(log);
            }
            let v = s.db.rows_text("SELECT valuestring FROM preference WHERE prefname='PracticeDefaultProv'")?.first().map(|r| r[0].as_str()).unwrap_or_default();
            if !v.is_empty() {
                if verbose {
                    log += "Default practice provider verified.\r\n";
                }
                return Ok(log);
            }
            log += "No default provider set.\r\n";
            if mode == DbmMode::Check {
                return Ok(log);
            }
            let p = s.db.rows_text("SELECT provnum FROM provider WHERE IsHidden=0 ORDER BY itemorder LIMIT 1")?.first().map(|r| r[0].as_str()).unwrap_or_default();
            s.db.execute(&format!("UPDATE preference SET valuestring='{p}' WHERE prefname='PracticeDefaultProv'"), ())?;
            log += "  Fixed.\r\n";
        }
        "PreferenceDateDepositsStarted" => {
            let date = s.db.pref("DateDepositsStarted")?.and_then(|v| chrono::NaiveDate::parse_from_str(v.trim().get(..10).unwrap_or(""), "%Y-%m-%d").ok()).unwrap_or(cd_model::table::MIN_DATE);
            let now = s.db.now()?;
            let month_ago = now.checked_sub_months(chrono::Months::new(1)).unwrap_or(now);
            let stale = date.and_hms_opt(0, 0, 0).unwrap() < month_ago;
            match mode {
                DbmMode::Check => {
                    if stale {
                        log += "Deposit start date needs to be reset.\r\n";
                    } else if verbose {
                        log += "Deposit start date checked.\r\n";
                    }
                }
                DbmMode::Fix => {
                    if stale {
                        let d = now.date() - chrono::Duration::days(21);
                        s.db.execute(&format!("UPDATE preference SET ValueString={} WHERE PrefName='DateDepositsStarted'", d.format("'%Y-%m-%d'")), ())?;
                        signal(s, InvalidType::Prefs)?;
                        log += "Deposit start date reset.\r\n";
                    } else if verbose {
                        log += "Deposit start date checked.\r\n";
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PreferenceTimeCardOvertimeFirstDayOfWeek" => {
            let v = pref_long(s, "TimeCardOvertimeFirstDayOfWeek")?;
            let bad = !(0..=6).contains(&v);
            let p = "Preference \"TimeCardOvertimeFirstDayOfWeek\"";
            match mode {
                DbmMode::Check => {
                    if bad {
                        log += &format!("{p} is an invalid value.\r\n");
                    } else if verbose {
                        log += &format!("{p} checked.\r\n");
                    }
                }
                DbmMode::Fix => {
                    if bad {
                        pref_set(s, "TimeCardOvertimeFirstDayOfWeek", "0")?;
                        signal(s, InvalidType::Prefs)?;
                        log += &format!("{p} set to Sunday due to an invalid value.\r\n");
                    } else if verbose {
                        log += &format!("{p} checked.\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PreferenceAllergiesIndicateNone" | "PreferenceMedicationsIndicateNone" | "PreferenceProblemsIndicateNone" => {
            let (pref, label, table, key) = match name {
                "PreferenceAllergiesIndicateNone" => ("AllergiesIndicateNone", "AllergyIndicatesNone", "allergydef", "AllergyDefNum"),
                "PreferenceMedicationsIndicateNone" => ("MedicationsIndicateNone", "MedicationsIndicateNone", "medication", "MedicationNum"),
                _ => ("ProblemsIndicateNone", "ProblemsIndicateNone", "diseasedef", "DiseaseDefNum"),
            };
            let p = format!("Preference \"{label}\"");
            if mode == DbmMode::Breakdown {
                return Ok(log);
            }
            let v = pref_long(s, pref)?;
            let raw = s.db.pref(pref)?.unwrap_or_default();
            let bad = count(s, &format!("SELECT COUNT(*) FROM {table} where {key}={v}"))? == 0 && !raw.is_empty();
            if bad {
                if mode == DbmMode::Check {
                    log += &format!("{p} is an invalid value.\r\n");
                } else {
                    pref_set(s, pref, "")?;
                    signal(s, InvalidType::Prefs)?;
                    log += &format!("{p} set to blank due to an invalid value.\r\n");
                }
            } else if verbose {
                log += &format!("{p} checked.\r\n");
            }
        }
        "DocumentWithInvalidDate" => {
            let n = count(s, "SELECT COUNT(*) FROM document WHERE DateCreated='0001-01-01'")?;
            match mode {
                DbmMode::Check => {
                    if n > 0 || verbose {
                        log += &format!("Documents with invalid dates found: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    if n > 0 {
                        exec(s, "UPDATE document SET DateCreated='0001-01-02' WHERE DateCreated='0001-01-01'")?;
                    }
                    if n > 0 || verbose {
                        log += &format!("Documents with invalid dates fixed: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "DocumentWithNoCategory" => {
            let docs = longs(s, "SELECT DocNum FROM document WHERE DocCategory=0")?;
            match mode {
                DbmMode::Check => {
                    if !docs.is_empty() || verbose {
                        log += &format!("Images with no category found: {}\r\n", docs.len());
                    }
                }
                DbmMode::Fix => {
                    if !docs.is_empty() {
                        let cat = s.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ImageCats.0,))?.first().map(|d| d.def_num);
                        let Some(cat) = cat else { return crate::fail("Index was out of range. Must be non-negative and less than the size of the collection.") };
                        for d in &docs {
                            exec(s, &format!("UPDATE document SET DocCategory={cat} WHERE DocNum={d}"))?;
                        }
                    }
                    if !docs.is_empty() || verbose {
                        log += &format!("Images with no category fixed: {}\r\n", docs.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClockEventInFuture" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(*) FROM clockevent WHERE TimeDisplayed1 > NOW()+INTERVAL 15 MINUTE")? + count(s, "SELECT COUNT(*) FROM clockevent WHERE TimeDisplayed2 > NOW()+INTERVAL 15 MINUTE")?;
                if n > 0 || verbose {
                    log += &format!("Time card entries invalid: {n}\r\n");
                }
            }
            DbmMode::Fix => {
                let n = exec(s, "UPDATE clockevent SET TimeDisplayed1=NOW() WHERE TimeDisplayed1 > NOW()+INTERVAL 15 MINUTE")? + exec(s, "UPDATE clockevent SET TimeDisplayed2=NOW() WHERE TimeDisplayed2 > NOW()+INTERVAL 15 MINUTE")?;
                if n > 0 || verbose {
                    log += &format!("Future timecard entry times fixed: {n}\r\n");
                }
            }
            DbmMode::Breakdown => {}
        },
        "SchedulesDeleteShort" => {
            let nums = longs(
                s,
                &format!(
                    "SELECT schedule.ScheduleNum FROM schedule WHERE schedule.Status={} AND TIMEDIFF(schedule.StopTime,schedule.StartTime)<'00:05:00' AND (schedule.Note='' OR schedule.SchedType={})",
                    SchedStatus::Open.0,
                    ScheduleType::WebSchedASAP.0
                ),
            )?;
            match mode {
                DbmMode::Check => {
                    if !nums.is_empty() || verbose {
                        log += &format!("Schedule blocks invalid: {}\r\n", nums.len());
                    }
                }
                DbmMode::Fix => {
                    if !nums.is_empty() {
                        exec(s, &format!("DELETE FROM schedule WHERE ScheduleNum IN({})", join(&nums)))?;
                    }
                    if !nums.is_empty() || verbose {
                        log += &format!("Schedule blocks fixed: {}\r\n", nums.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimProcWithInvalidProvNum" => {
            let where_ = "WHERE ProvNum > 0 AND ProvNum NOT IN (SELECT ProvNum FROM provider)";
            let rows = s.db.rows_text(&format!("SELECT ClaimProcNum,ProvNum FROM claimproc {where_}"))?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &format!("Claimprocs with invalid ProvNum found: {}\r\n", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let def = pref_long(s, "PracticeDefaultProv")?;
                    let n = exec(s, &format!("UPDATE claimproc SET ProvNum={def} {where_}"))?;
                    if n > 0 || verbose {
                        let keys: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
                        dbm_logs(s, name, &keys, DbmLogFKeyType::ClaimProc, DbmLogActionType::Update, |i| format!("Updated ProvNum from {} to {def}", rows[i][1].as_i64()))?;
                        log += &format!("Claimprocs with invalid ProvNum fixed: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PatPlanDeleteWithInvalidInsSubNum" | "PatPlanDeleteWithInvalidPatNum" => {
            let (where_, what) = if name == "PatPlanDeleteWithInvalidInsSubNum" {
                ("WHERE InsSubNum NOT IN (SELECT InsSubNum FROM inssub)", "InsSubNums")
            } else {
                ("WHERE PatNum NOT IN (SELECT PatNum FROM patient)", "PatNums")
            };
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) FROM patplan {where_}"))?;
                    if n != 0 || verbose {
                        log += &format!("Pat plans found with invalid {what}: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let keys = longs(s, &format!("SELECT PatPlanNum FROM patplan {where_}"))?;
                    let n = exec(s, &format!("DELETE FROM patplan {where_}"))?;
                    if n > 0 || verbose {
                        log += &format!("Pat plans with invalid {what} deleted: {n}\r\n");
                        dbm_logs(s, name, &keys, DbmLogFKeyType::PatPlan, DbmLogActionType::Delete, |_| format!("Deleted patplan from {name}."))?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProcedurelogUnitQtyZero" => match mode {
            DbmMode::Check => {
                let n = longs(s, "SELECT ProcNum FROM procedurelog WHERE UnitQty=0")?.len();
                if n > 0 || verbose {
                    log += &format!("Procedures with UnitQty=0 found: {n}\r\n");
                }
            }
            DbmMode::Fix => {
                let keys = longs(s, "SELECT ProcNum FROM procedurelog WHERE UnitQty=0")?;
                let n = exec(s, "UPDATE procedurelog        \r\n\t\t\t\t\t\t\tSET UnitQty=1\r\n\t\t\t\t\t\t\tWHERE UnitQty=0")?;
                if n > 0 || verbose {
                    dbm_logs(s, name, &keys, DbmLogFKeyType::Procedure, DbmLogActionType::Update, |_| "Procedure changed from UnitQty=0 to UnitQty=1.".into())?;
                    log += &format!("Procedures changed from UnitQty=0 to UnitQty=1: {n}\r\n");
                }
            }
            DbmMode::Breakdown => {}
        },
        "ClaimProcWithInvalidSubNum" => {
            let where_ = format!("WHERE claimproc.InsSubNum > 0 AND claimproc.Status={} AND claimproc.InsSubNum NOT IN (SELECT inssub.InsSubNum FROM inssub)", ClaimProcStatus::Estimate.0);
            match mode {
                DbmMode::Check => {
                    let n = longs(s, &format!("SELECT ClaimProcNum FROM claimproc {where_}"))?.len();
                    if n > 0 || verbose {
                        log += &format!("Claimprocs with invalid InsSubNum found: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let keys = longs(s, &format!("SELECT ClaimProcNum FROM claimproc {where_}"))?;
                    let n = exec(s, &format!("DELETE FROM claimproc {where_}"))?;
                    if n > 0 || verbose {
                        dbm_logs(s, name, &keys, DbmLogFKeyType::ClaimProc, DbmLogActionType::Delete, |_| "Deleted ClaimProc from ClaimProcWithInvalidSubNum.".into())?;
                        log += &format!("Claimprocs with invalid InsSubNum fixed: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PaymentMissingPaySplit" => {
            let where_ = "WHERE PayNum NOT IN (SELECT PayNum FROM paysplit) AND ((DepositNum=0) OR (DepositNum!=0 AND PayAmt=0))";
            match mode {
                DbmMode::Check => {
                    let n = count(s, &format!("SELECT COUNT(*) FROM payment {where_}"))?;
                    if n > 0 || verbose {
                        log += &format!("Payments with no attached paysplit: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let keys = longs(s, &format!("SELECT PayNum FROM payment {where_}"))?;
                    let n = exec(s, &format!("DELETE FROM payment {where_}"))?;
                    if n > 0 || verbose {
                        log += &format!("Payments with no attached paysplit fixed: {n}\r\n");
                        dbm_logs(s, name, &keys, DbmLogFKeyType::Payment, DbmLogActionType::Delete, |_| "Deleted payment from PaymentMissingPaySplit.".into())?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimProcDeleteWithInvalidClaimNum" => {
            let where_ = &super::pat_sql("WHERE claimproc.ClaimNum!=0 AND NOT EXISTS(SELECT * FROM claim WHERE claim.ClaimNum=claimproc.ClaimNum) AND claimproc.InsPayAmt=0 AND claimproc.WriteOff=0", "claimproc.PatNum");
            match mode {
                DbmMode::Check => {
                    let n = longs(s, &format!("SELECT ClaimProcNum FROM claimproc {where_}"))?.len();
                    if n > 0 || verbose {
                        log += &format!("Claimprocs found with invalid ClaimNum: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let keys = longs(s, &format!("SELECT ClaimProcNum FROM claimproc {where_}"))?;
                    let n = exec(s, &format!("DELETE FROM claimproc {where_}"))?;
                    if n > 0 || verbose {
                        dbm_logs(s, name, &keys, DbmLogFKeyType::ClaimProc, DbmLogActionType::Delete, |_| "Deleted ClaimProc from ClaimProcDeleteWithInvalidClaimNum.".into())?;
                        log += &format!("Claimprocs deleted due to invalid ClaimNum: {n}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "AuditTrailDeleteDuplicateApptCreate" => {
            let p = EnumPermType::AppointmentCreate.0;
            let keys = longs(
                s,
                &format!(
                    "SELECT securitylog.SecurityLogNum FROM securitylog INNER JOIN (SELECT PatNum,FKey,MAX(LogDateTime) LogDateTime FROM securitylog WHERE PermType={p} AND FKey>0 GROUP BY PatNum,FKey HAVING COUNT(*)>1) sl ON sl.PatNum=securitylog.PatNum AND sl.FKey=securitylog.FKey AND sl.LogDateTime!=securitylog.LogDateTime AND securitylog.PermType={p} GROUP BY securitylog.PatNum,securitylog.FKey"
                ),
            )?;
            match mode {
                DbmMode::Check => {
                    if !keys.is_empty() || verbose {
                        log += &format!("Appointments found with duplicate Appt Create audit trail entries: {}\r\n", keys.len());
                    }
                }
                DbmMode::Fix => {
                    if !keys.is_empty() {
                        let n = exec(s, &format!("DELETE FROM securitylog WHERE SecurityLogNum IN({})", join(&keys)))?;
                        if n > 0 || verbose {
                            dbm_logs(s, name, &keys, DbmLogFKeyType::Securitylog, DbmLogActionType::Delete, |_| "Audit trail entry deleted from AuditTrailDeleteDuplicateApptCreate.".into())?;
                            log += &format!("Audit trail entries deleted due to duplicate Appt Create entries: {n}\r\n");
                        }
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "QuickPasteNoteWithInvalidCatNum" => {
            let n = count(s, "SELECT COUNT(*) FROM quickpastenote WHERE QuickPasteCatNum=0")?;
            match mode {
                DbmMode::Check => {
                    if n > 0 || verbose {
                        log += &format!("Quick Paste Notes with an invalid category num: {n}\r\n");
                    }
                }
                DbmMode::Fix => {
                    let mut fixed = 0;
                    if n > 0 {
                        let mut cat = QuickPasteCat { description: "DBM GENERATED".into(), ..Default::default() };
                        s.db.insert(&mut cat)?;
                        fixed = exec(s, &format!("UPDATE quickpastenote SET QuickPasteCatNum={} WHERE QuickPasteCatNum=0", cat.quick_paste_cat_num))?;
                    }
                    if fixed > 0 || verbose {
                        log += &format!("Quick Paste Notes with an invalid category num fixed: {fixed}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "SheetsWithNoSheetFields" => {
            let nums = longs(s, "SELECT sheet.SheetNum FROM sheet LEFT JOIN sheetfield ON sheetfield.SheetNum=sheet.SheetNum WHERE sheet.IsWebForm=1 AND sheetfield.SheetNum IS NULL")?;
            match mode {
                DbmMode::Check => {
                    if !nums.is_empty() || verbose {
                        log += &format!("Blank Web Forms sheets found: {}\r\n", nums.len());
                    }
                }
                DbmMode::Fix => {
                    if !nums.is_empty() {
                        exec(s, &format!("DELETE FROM sheet WHERE SheetNum IN({})", join(&nums)))?;
                    }
                    if !nums.is_empty() || verbose {
                        log += &format!("Blank Web Forms sheets deleted: {}\r\n", nums.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PatientBadGuarantor" => {
            let rows = s.db.rows_text(&format!(
                "SELECT p.PatNum,p.Guarantor FROM patient p LEFT JOIN patient p2 ON p.Guarantor=p2.PatNum WHERE (p2.PatNum IS NULL) OR (p.Guarantor != p.PatNum AND p.patstatus={})",
                PatientStatus::Deleted.0
            ))?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &format!("Patients with invalid Guarantors found: {}\r\n", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut keys = vec![];
                    for r in &rows {
                        let pat_num = r[0].as_i64();
                        if let Some(old) = s.db.select_one::<Patient>(pat_num)? {
                            let mut p = old.clone();
                            p.guarantor = p.pat_num;
                            s.db.update(&p, &old)?;
                        }
                        keys.push(pat_num);
                    }
                    if !rows.is_empty() || verbose {
                        log += &format!("Patients with invalid Guarantors fixed: {}\r\n", rows.len());
                        dbm_logs(s, name, &keys, DbmLogFKeyType::Patient, DbmLogActionType::Update, |i| format!("Updated Guarantor from {} to {} from PatientBadGuarantor.", rows[i][1].as_i64(), keys[i]))?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PatPlanOrdinalZeroToOne" => {
            let rows = s.db.rows_text("SELECT PatPlanNum,PatNum FROM patplan WHERE Ordinal=0")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &format!("PatPlan ordinals currently zero: {}\r\n", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut keys = vec![];
                    for r in &rows {
                        // PatPlans.GetPatPlan(patNum,0): the patient's plan with ordinal 0.
                        let Some(pp) = s.db.select::<PatPlan>("WHERE PatNum = ? AND Ordinal = 0", (r[1].as_i64(),))?.into_iter().next() else { continue };
                        s.pat_plan_set_ordinal(pp.pat_plan_num, 1)?;
                        keys.push(pp.pat_plan_num);
                    }
                    if !keys.is_empty() || verbose {
                        log += &format!("PatPlan ordinals changed from 0 to 1: {}\r\n", keys.len());
                        dbm_logs(s, name, &keys, DbmLogFKeyType::PatPlan, DbmLogActionType::Update, |_| "PatPlan ordinal changed from 0 to 1 from PatPlanOrdinalZeroToOne.".into())?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        _ => return super::checks2::run(s, name, verbose, mode),
    }
    Ok(log)
}

pub(super) fn join(v: &[i64]) -> String {
    v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
}
