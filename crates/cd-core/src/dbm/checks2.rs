//! More DatabaseMaintenances methods, ported from 24.3 one by one: the simple counts and fixes as tables, the rest by
//! hand.
use super::checks::{count, dbm_logs, exec, join, longs, pref_long, signal};
use super::check_tables::{Rep, KEYED, PLAIN};
use super::DbmMode;
use crate::format::{currency, short_date_raw};
use crate::user_query::net_date_time;
use crate::{Result, Session};
use cd_model::*;

/// The methods ported here.
pub const BUILT: &[&str] = &[
    "AppointmentCompleteWithTpAttached",
    "AppointmentsEndingOnDifferentDay",
    "AutoCodeItemsWithNoAutoCode",
    "ClaimPaymentDetachMissingDeposit",
    "ClaimProcAttachedToPatientPaymentPlans",
    "ClaimProcDateNotMatchCapComplete",
    "ClaimProcDeleteCapEstimateWithProcComplete",
    "ClaimProcDeleteDroppedInsPlanEstimates",
    "ClaimProcDeleteDuplicateEstimateForSameInsPlan",
    "ClaimProcDeleteEstimateWithInvalidProcNum",
    "ClaimProcDeleteInvalidAdjustments",
    "ClaimProcDeleteMismatchPatNum",
    "ClaimProcEstNoBillIns",
    "ClaimProcEstWithInsPaidAmt",
    "ClaimProcEstimateAttachedToGroupNote",
    "ClaimProcPatNumMissing",
    "ClaimProcPreauthNotMatchClaim",
    "ClaimProcProvNumMissing",
    "ClaimProcStatusNotMatchClaim",
    "ClaimProcTotalPaymentWithInvalidDate",
    "ClaimProcWithInvalidClaimPaymentNum",
    "ClaimProcWithInvalidPayPlanNum",
    "ClaimProcWriteOffNegative",
    "ClaimWithInvalidPatNum",
    "ClaimWithInvalidProvTreat",
    "ClearinghouseInvalidCommBridge",
    "ClearinghouseInvalidFormat",
    "ComputerPrefDuplicates",
    "DiscountPlanSubWithInvalidDiscountPlanNum",
    "DiseaseWithInvalidDiseaseDef",
    "EClipboardOrphanedSheetDefRow",
    "EbillDuplicates",
    "EbillMissingDefaultEntry",
    "EduResourceInvalidDiseaseDefNum",
    "EmailAttachWithTemplateNumAndMessageNum",
    "Etrans835AttachWithInvalidClaimNum",
    "FeeScheduleHiddenWithPatient",
    "GroupNoteWithInvalidAptNum",
    "GroupNoteWithInvalidProcStatus",
    "GroupPermissionInvalidNewerDays",
    "Icd9InvalidCodes",
    "InsPayPlanWithNonZeroGuarantor",
    "InsPayPlanWithPatientPayments",
    "InsPlanNoClaimForm",
    "InsSubInvalidSubscriber",
    "JournalEntryInvalidAccountNum",
    "JournalEntryInvalidTransactionNum",
    "LabCaseWithInvalidLaboratory",
    "LaboratoryWithInvalidSlip",
    "MedicationPatWithInvalidMedNum",
    "MedicationWithInvalidGenericNum",
    "MessageButtonDuplicateButtonIndex",
    "OperatoryInvalidReference",
    "OrthoChartFieldsWithoutValues",
    "PatPlanOrdinalDuplicates",
    "PatPlanOrdinalTwoToOne",
    "PatientBadGuarantorWithAnotherGuarantor",
    "PatientDeletedWithClinicNumSet",
    "PatientInvalidGradeLevel",
    "PatientNoClinicSet",
    "PatientPriProvHidden",
    "PatientPriProvMissing",
    "PayPlanChargeProvNum",
    "PayPlanChargeWithInvalidPayPlanNum",
    "PaySplitAttachedToDeletedProc",
    "PaySplitAttachedToInsurancePaymentPlan",
    "PaySplitAttachedToItself",
    "PaySplitWithInvalidPayPlanChargeNum",
    "PaySplitWithInvalidPayPlanNum",
    "PaySplitWithInvalidPrePayNum",
    "PaymentAmtNotMatchPaySplitTotal",
    "PaymentDetachMissingDeposit",
    "PerioMeasureDuplicateMissingTeeth",
    "PerioMeasureWithInvalidIntTooth",
    "PhoneNumbersWithEmptyDigits",
    "ProcButtonItemsDeleteWithInvalidAutoCode",
    "ProcedurecodeCategoryNotSet",
    "ProcedurecodeInvalidPaintType",
    "ProcedurecodeInvalidProvNum",
    "ProcedurelogAttachedToApptWithProcStatusDeleted",
    "ProcedurelogAttachedToWrongApptDate",
    "ProcedurelogAttachedToWrongAppts",
    "ProcedurelogMultipleClaimProcForInsSub",
    "ProcedurelogProvNumMissing",
    "ProcedurelogWithInvalidAptNum",
    "ProcedurelogWithInvalidClinicNum",
    "ProcedurelogWithInvalidProvNum",
    "ProgramPropertiesDuplicateLocalPath",
    "ProgramPropertiesDuplicatesForHQ",
    "ProviderHiddenWithClaimPayments",
    "ProviderWithInvalidFeeSched",
    "RecallsWithInvalidRecallType",
    "RxAlertBadAllergyDefNum",
    "SchedulesDeleteHiddenProviders",
    "SheetDepositSlips",
    "SheetFieldsWithEmptyItemColor",
    "TablesWithClinicNumNegative",
    "TaskListsAbandonedRepeating",
    "TasksCompletedWithInvalidFinishDateTime",
    "TreatPlanAttachDuplicateProc",
    "TreatPlanOrphanedProcTps",
    "TreatPlansInvalid",
    "UnscheduledApptsWithInvalidOpNum",
    "UserodDuplicateUser",
];


/// "{pdp}" and "{pref:Name}" replaced with the preference's number.
pub(super) fn prefs_in(s: &mut Session, text: &str) -> Result<String> {
    let mut out = text.replace("{pdp}", "{pref:PracticeDefaultProv}");
    while let Some(i) = out.find("{pref:") {
        let j = i + out[i..].find('}').unwrap();
        let v = pref_long(s, &out[i + 6..j])?;
        out.replace_range(i..=j, &v.to_string());
    }
    Ok(out)
}

/// A date column read over the text protocol (it comes back as text).
pub(super) fn date_of(v: &cd_model::table::Val) -> chrono::NaiveDate {
    let t = v.as_str();
    chrono::NaiveDate::parse_from_str(t.get(..10).unwrap_or(&t), "%Y-%m-%d").unwrap_or_else(|_| v.as_date())
}

/// SecurityLogs.MakeLogEntry(perm, patNum, text, LogSources.DBM), with its hash row.
pub(super) fn dbm_log_sec(s: &mut Session, perm: EnumPermType, pat_num: i64, text: &str) -> Result<()> {
    let mut log = SecurityLog {
        perm_type: perm,
        user_num: s.user.user_num,
        log_text: text.into(),
        comp_name: std::env::var("COMPUTERNAME").unwrap_or_default(),
        pat_num,
        log_source: LogSources::DBM,
        ..Default::default()
    };
    let num = s.db.insert(&mut log)?;
    if s.db.has_table("securityloghash") {
        if let Some(saved) = s.db.select_one::<SecurityLog>(num)? {
            s.db.insert(&mut SecurityLogHash { security_log_num: num, log_hash: crate::security_log::hash(&saved), ..Default::default() })?;
        }
    }
    Ok(())
}

/// double.ToString("F"): two decimals, halves away from zero.
pub(super) fn fixed2(x: f64) -> String {
    let t = (x.abs() * 100.0 + 1e-9).round() / 100.0;
    format!("{}{t:.2}", if x < 0.0 && t != 0.0 { "-" } else { "" })
}

pub(super) fn line(text: &str, n: impl std::fmt::Display) -> String {
    format!("{text}{n}\r\n")
}

pub fn run(s: &mut Session, name: &str, verbose: bool, mode: DbmMode) -> Result<String> {
    let mut log = String::new();
    if let Some(m) = PLAIN.iter().find(|m| m.name == name) {
        match mode {
            DbmMode::Check => {
                let n = count(s, m.count)?;
                if n > 0 || verbose {
                    log += &line(m.found, n);
                }
            }
            DbmMode::Fix => {
                let found = if m.rep == Rep::Found { count(s, m.count)? } else { 0 };
                let affected = exec(s, m.fix)?;
                let n = if m.rep == Rep::Found { found } else { affected };
                if affected > 0 {
                    if let Some(t) = m.signal {
                        signal(s, t)?;
                    }
                }
                if n > 0 || verbose {
                    log += &line(m.fixed, n);
                }
            }
            DbmMode::Breakdown => {}
        }
        return Ok(log);
    }
    if let Some(m) = KEYED.iter().find(|m| m.name == name) {
        // ClaimProcWithInvalidClaimPaymentNum takes the patient of a patient-specific run.
        let pat_col = if name == "ClaimProcWithInvalidClaimPaymentNum" { "claimproc.PatNum" } else { "" };
        let sel = if pat_col.is_empty() { m.select.to_string() } else { super::pat_sql(m.select, pat_col) };
        let rows = s.db.rows_text(&sel)?;
        if m.early_empty && rows.is_empty() && !verbose {
            return Ok(log);
        }
        match mode {
            DbmMode::Check => {
                if m.early_empty || !rows.is_empty() || verbose {
                    log += &line(m.found, rows.len());
                }
            }
            DbmMode::Fix => {
                let fix = prefs_in(s, m.fix)?;
                let fix = if pat_col.is_empty() { fix } else { super::pat_sql(&fix, pat_col) };
                let text = prefs_in(s, m.log.2)?;
                let keys_in = rows.iter().map(|r| r[0].as_i64().to_string()).collect::<Vec<_>>().join(",");
                let affected = if !fix.contains("{keys}") {
                    exec(s, &fix)?
                } else if keys_in.is_empty() {
                    0
                } else {
                    exec(s, &fix.replace("{keys}", &keys_in))?
                };
                let n = if m.rep == Rep::Found { rows.len() as i64 } else { affected };
                if n > 0 || verbose {
                    let keys: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
                    let (t, a, _) = m.log;
                    dbm_logs(s, name, &keys, t, a, |i| {
                        let col = |c: usize| rows[i].get(c).map(|v| v.as_str()).unwrap_or_default();
                        text.replace("{1}", &col(1)).replace("{2}", &col(2))
                    })?;
                    log += &line(m.fixed, n);
                }
            }
            DbmMode::Breakdown => {}
        }
        return Ok(log);
    }
    match name {
        "AppointmentsEndingOnDifferentDay" => {
            let apts = longs(s, "SELECT AptNum FROM appointment WHERE DATE(AptDateTime) != DATE(AptDateTime + INTERVAL (CHAR_LENGTH(Pattern)-1)*5 MINUTE)")?;
            match mode {
                DbmMode::Check => {
                    if !apts.is_empty() || verbose {
                        log += &line("Appointments found that span over multiple days: ", apts.len());
                    }
                }
                DbmMode::Fix => {
                    if !apts.is_empty() {
                        exec(s, &format!("UPDATE appointment SET Pattern = SUBSTRING(Pattern,1,TIMESTAMPDIFF(MINUTE,AptDateTime,DATE(AptDateTime) + INTERVAL 1 DAY)/5) WHERE AptNum IN({})", join(&apts)))?;
                    }
                    if !apts.is_empty() || verbose {
                        log += &line("Appointments shortened: ", apts.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimProcAttachedToPatientPaymentPlans" | "PaySplitAttachedToInsurancePaymentPlan" => {
            let claim = name == "ClaimProcAttachedToPatientPaymentPlans";
            let rows = s.db.rows_text(if claim {
                "SELECT claimproc.ClaimProcNum,claimproc.PatNum,claimproc.InsPayAmt,claimproc.DateCP,claimproc.PayPlanNum FROM claimproc INNER JOIN payplan ON payplan.PayPlanNum=claimproc.PayPlanNum WHERE claimproc.PayPlanNum!=0 AND payplan.PlanNum=0 "
            } else {
                "SELECT paysplit.SplitNum,paysplit.PatNum,paysplit.SplitAmt,paysplit.DatePay,paysplit.PayPlanNum FROM paysplit INNER JOIN payplan ON payplan.PayPlanNum=paysplit.PayPlanNum WHERE paysplit.PayPlanNum!=0 AND payplan.PlanNum!=0 "
            })?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("{}: {}", if claim { "ClaimProcs attached to insurance payment plans" } else { "Paysplits attached to insurance payment plans" }, rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    log += "\r\n";
                    if !rows.is_empty() {
                        log += "Manual fix needed. Double click to see a break down.\r\n";
                    }
                }
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += ", including:\r\n";
                        for r in &rows {
                            let (pat, amt, date, plan) = (r[1].as_i64(), currency(r[2].as_f64()), short_date_raw(date_of(&r[3])), r[4].as_i64());
                            log += &if claim {
                                format!("\r\n   Patient #{pat} has a payment amount for {amt} on date {date} attached to patient payment plan #{plan}")
                            } else {
                                format!("\r\n   Patient # {pat} Amount: {amt} Date: {date} Insurance payment plan #{plan}")
                            };
                        }
                        log += "\r\nRun 'Pay Plan Payments' in the Tools tab to fix these payments.";
                    }
                }
            }
        }
        "ClaimProcDateNotMatchCapComplete" => {
            let rows = s.db.rows_text("SELECT ClaimProcNum,DateCP,ProcDate FROM claimproc WHERE Status=7 AND DateCP != ProcDate")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Capitation procs with mismatched dates found: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let n = exec(s, "UPDATE claimproc SET DateCP=ProcDate WHERE Status=7 AND DateCP != ProcDate")?;
                    if n > 0 || verbose {
                        let keys: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
                        let dt = |v: &cd_model::table::Val| net_date_time(date_of(v).and_hms_opt(0, 0, 0).unwrap());
                        dbm_logs(s, name, &keys, DbmLogFKeyType::ClaimProc, DbmLogActionType::Update, |i| format!("Updated the DateCp from {} to {}.", dt(&rows[i][1]), dt(&rows[i][2])))?;
                        log += &line("Capitation procs with mismatched dates fixed: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "EbillMissingDefaultEntry" => {
            let n = count(s, "SELECT COUNT(*) FROM ebill WHERE ClinicNum=0")?;
            match mode {
                DbmMode::Check => {
                    if n == 0 {
                        log += "Missing default ebill entry.";
                    }
                }
                DbmMode::Fix => {
                    if n == 0 {
                        // EbillAddress.PracticePhysical=0, PracticeBilling=1.
                        let mut e = Ebill { remit_address: EbillAddress(1), ..Default::default() };
                        s.db.insert(&mut e)?;
                        if e.ebill_num > 0 {
                            log += "Default ebill entry inserted.";
                        }
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "EduResourceInvalidDiseaseDefNum" => {
            let keys = longs(s, "SELECT EduResourceNum FROM eduresource WHERE DiseaseDefNum != 0 AND DiseaseDefNum NOT IN (SELECT DiseaseDefNum FROM diseasedef)")?;
            match mode {
                DbmMode::Check => {
                    if !keys.is_empty() || verbose {
                        log += &line("EHR Educational Resources with invalid problem found: ", keys.len());
                    }
                }
                DbmMode::Fix => {
                    let def = count(s, "SELECT DiseaseDefNum FROM diseasedef WHERE ItemOrder=(SELECT MIN(ItemOrder) FROM diseasedef WHERE IsHidden=0)")?;
                    for k in &keys {
                        exec(s, &format!("UPDATE eduresource SET DiseaseDefNum='{def}' WHERE EduResourceNum='{k}'"))?;
                    }
                    if !keys.is_empty() || verbose {
                        log += &line("EHR Educational Resources with invalid problem fixed: ", keys.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "JournalEntryInvalidTransactionNum" => {
            let n = count(s, "SELECT COUNT(*) FROM journalentry WHERE TransactionNum NOT IN(SELECT TransactionNum FROM transaction)")?;
            match mode {
                DbmMode::Check => {
                    if n > 0 || verbose {
                        log += &line("Transactions found with an invalid transaction number: ", n);
                    }
                }
                DbmMode::Fix => {
                    if n > 0 || verbose {
                        log += &line("Transactions found with an invalid transaction number: ", n);
                    }
                    if n > 0 {
                        exec(s, "DELETE FROM journalentry WHERE TransactionNum NOT IN(SELECT TransactionNum FROM transaction)")?;
                        log += "All invalid transactions have been deleted from transaction history.\r\n";
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "MedicationWithInvalidGenericNum" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(*) FROM medication WHERE GenericNum NOT IN (SELECT MedicationNum FROM medication)")?;
                if n > 0 || verbose {
                    log += &line("Medications with missing generic brand found: ", n);
                }
            }
            DbmMode::Fix => {
                let meds = s.db.select::<Medication>("WHERE GenericNum NOT IN (SELECT MedicationNum FROM medication)", ())?;
                for old in &meds {
                    let mut m = old.clone();
                    m.generic_num = m.medication_num;
                    s.db.update(&m, old)?;
                }
                if !meds.is_empty() || verbose {
                    log += &line("Medications with missing generic brand fixed: ", meds.len());
                }
            }
            DbmMode::Breakdown => {}
        },
        "ProviderWithInvalidFeeSched" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(*) FROM provider WHERE FeeSched NOT IN (SELECT FeeSchedNum FROM feesched)")?;
                if n > 0 || verbose {
                    log += &line("Providers found with invalid FeeSched: ", n);
                }
            }
            DbmMode::Fix => {
                // FeeScheds.GetFirst(true): the first fee schedule that isn't hidden, in the cache's ItemOrder.
                let first = count(s, "SELECT FeeSchedNum FROM feesched WHERE IsHidden=0 ORDER BY ItemOrder LIMIT 1")?;
                let n = exec(s, &format!("UPDATE provider SET FeeSched={first} WHERE FeeSched NOT IN (SELECT FeeSchedNum FROM feesched)"))?;
                if n > 0 || verbose {
                    log += &line("Providers whose FeeSched has been changed: ", n);
                }
            }
            DbmMode::Breakdown => {}
        },
        "SchedulesDeleteHiddenProviders" => {
            let sql = "SELECT ProvNum FROM provider WHERE IsHidden=1 AND ProvNum IN (SELECT ProvNum FROM schedule WHERE SchedDate > NOW() GROUP BY ProvNum)";
            match mode {
                DbmMode::Check => {
                    let n = longs(s, sql)?.len();
                    if n > 0 || verbose {
                        log += &line("Hidden providers found on future schedules: ", n);
                    }
                }
                DbmMode::Fix => {
                    let provs = longs(s, sql)?;
                    // Providers.RemoveProvsFromFutureSchedule.
                    let valid: Vec<i64> = provs.iter().copied().filter(|p| *p >= 1).collect();
                    if !valid.is_empty() {
                        let list = join(&valid);
                        let scheds = longs(s, &format!("SELECT ScheduleNum FROM schedule WHERE ProvNum IN ({list}) AND SchedDate > NOW()"))?;
                        if !scheds.is_empty() {
                            exec(s, &format!("DELETE FROM scheduleop WHERE ScheduleNum IN({})", join(&scheds)))?;
                        }
                        exec(s, &format!("DELETE FROM schedule WHERE ProvNum IN ({list}) AND SchedDate > NOW()"))?;
                    }
                    if !provs.is_empty() || verbose {
                        log += &line("Hidden providers found on future schedules fixed: ", provs.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "SheetDepositSlips" => {
            let sheets = longs(s, &format!("SELECT SheetNum FROM sheet WHERE SheetType={}", SheetTypeEnum::DepositSlip.0))?;
            match mode {
                DbmMode::Check => {
                    if !sheets.is_empty() || verbose {
                        log += &line("Deposit slip sheets: ", sheets.len());
                    }
                }
                DbmMode::Fix => {
                    for n in &sheets {
                        exec(s, &format!("DELETE FROM sheetfield WHERE SheetNum={n}"))?;
                        exec(s, &format!("DELETE FROM sheet WHERE SheetNum={n}"))?;
                    }
                    if !sheets.is_empty() || verbose {
                        log += &line("Deposit slip sheets deleted: ", sheets.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "SheetFieldsWithEmptyItemColor" => {
            // Color.Empty.ToArgb() is 0; Color.Black.ToArgb() is -16777216.
            let n = count(s, "SELECT SUM(c) FROM (SELECT COUNT(*) c FROM sheetfield WHERE ItemColor=0 UNION ALL SELECT COUNT(*) FROM sheetfielddef  WHERE ItemColor=0) a")?;
            match mode {
                DbmMode::Check => {
                    if n != 0 || verbose {
                        log += &line("SheetFields found with invalid color: ", n);
                    }
                }
                DbmMode::Fix => {
                    if n != 0 {
                        exec(s, "UPDATE sheetfield SET ItemColor=-16777216 WHERE ItemColor=0")?;
                        exec(s, "UPDATE sheetfielddef SET ItemColor=-16777216 WHERE ItemColor=0")?;
                    }
                    if n != 0 || verbose {
                        log += &line("SheetFields fixed with invalid color: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "EbillDuplicates" | "ProgramPropertiesDuplicatesForHQ" => {
            let ebill = name == "EbillDuplicates";
            let progs = if ebill {
                String::new()
            } else {
                // Programs.GetProgramNum: the program's number, 0 when it isn't in the table.
                let n = |s: &mut Session, p: &str| -> Result<i64> { count(s, &format!("SELECT ProgramNum FROM program WHERE ProgName='{p}'")) };
                format!("{},{}", n(s, "Xcharge")?, n(s, "PayConnect")?)
            };
            let rows = s.db.rows_text(&if ebill {
                "SELECT MIN(EbillNum) EbillNum,COUNT(*) Count FROM ebill GROUP BY ClinicNum ".to_string()
            } else {
                format!("SELECT MIN(ProgramPropertyNum) ProgramPropertyNum,COUNT(*) Count FROM programproperty WHERE ClinicNum=0 AND ProgramNum IN ({progs}) GROUP BY ProgramNum,PropertyDesc")
            })?;
            let (found, fixed) = if ebill {
                ("Ebill duplicate clinic entries found: ", "Ebill duplicate clinic entries deleted: ")
            } else {
                ("X-Charge and/or PayConnect duplicate program property entries found: ", "X-Charge and/or PayConnect duplicate program property entries deleted: ")
            };
            let keep: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
            match mode {
                DbmMode::Check => {
                    let n: i64 = rows.iter().map(|r| r[1].as_i64() - 1).sum();
                    if n > 0 || verbose {
                        log += &line(found, n);
                    }
                }
                DbmMode::Fix => {
                    let n = if ebill {
                        if keep.is_empty() { 0 } else { exec(s, &format!("DELETE FROM ebill WHERE EbillNum NOT IN ({})", join(&keep)))? }
                    } else {
                        exec(s, &format!("DELETE FROM programproperty WHERE ClinicNum=0 AND ProgramNum IN ({progs}) AND ProgramPropertyNum NOT IN ({})", join(&keep)))?
                    };
                    if n > 0 || verbose {
                        log += &line(fixed, n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PerioMeasureDuplicateMissingTeeth" => {
            // PerioSequenceType.SkipTooth is 5.
            let allowed = longs(s, "SELECT PerioMeasureNum FROM periomeasure WHERE SequenceType=5 GROUP BY PerioExamNum,IntTooth")?;
            if allowed.is_empty() {
                if verbose {
                    log += "PerioMeasures that are duplicates of missing teeth: 0\r\n";
                }
                return Ok(log);
            }
            let list = join(&allowed);
            let n = count(s, &format!("SELECT COUNT(*) FROM periomeasure WHERE SequenceType=5 AND PerioMeasureNum NOT IN ({list})"))?;
            match mode {
                DbmMode::Check | DbmMode::Breakdown => {
                    if n > 0 || verbose {
                        log += &line("PerioMeasures found that are duplicates of missing teeth: ", n);
                    }
                }
                DbmMode::Fix => {
                    if n > 0 {
                        exec(s, &format!("DELETE FROM periomeasure WHERE SequenceType=5 AND PerioMeasureNum NOT IN ({list})"))?;
                    }
                    if n > 0 || verbose {
                        log += &line("PerioMeasures that were duplicates of missing teeth deleted: ", n);
                    }
                }
            }
        }
        "TreatPlanAttachDuplicateProc" => {
            let rows = s.db.rows_text("SELECT treatplanattach.TreatPlanNum, MIN(treatplanattach.TreatPlanAttachNum) AS OriginalTPANum,  ProcNum,  COUNT(ProcNum) NumDupes  FROM treatplanattach  GROUP BY treatplanattach.treatplannum, treatplanattach.ProcNum  HAVING NumDupes > 1 ")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("TreatPlanAttaches with duplicate ProcNums and TreatPlanNums found: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    for r in &rows {
                        exec(s, &format!("DELETE FROM treatplanattach WHERE treatplanattach.TreatPlanNum={} AND treatplanattach.ProcNum={} AND treatplanattach.TreatPlanAttachNum != {}", r[0].as_i64(), r[2].as_i64(), r[1].as_i64()))?;
                    }
                    if !rows.is_empty() || verbose {
                        log += &line("TreatPlanAttaches with duplicate ProcNums and TreatPlanNums deleted: ", rows.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "TreatPlansInvalid" => {
            let mut pats = longs(s, "SELECT treatplan.PatNum FROM procedurelog\tINNER JOIN treatplanattach ON treatplanattach.ProcNum=procedurelog.ProcNum INNER JOIN treatplan ON treatplan.TreatPlanNum=treatplanattach.TreatPlanNum AND procedurelog.PatNum!=treatplan.PatNum UNION SELECT PatNum FROM treatplan WHERE TPStatus=1 GROUP BY PatNum HAVING COUNT(DISTINCT TreatPlanNum)>1")?;
            let mut seen = std::collections::HashSet::new();
            pats.retain(|p| seen.insert(*p));
            match mode {
                DbmMode::Check => {
                    if !pats.is_empty() || verbose {
                        log += &line("Patients found with one or more invalid treatment plans: ", pats.len());
                    }
                }
                DbmMode::Fix => {
                    for p in &pats {
                        // audit_plans picks Discount or Insurance by the patient's discount plan, as the callers do.
                        s.audit_plans(*p)?;
                    }
                    // TreatPlanAttaches.DeleteOrphaned.
                    exec(s, "DELETE FROM treatplanattach WHERE TreatPlanNum NOT IN (SELECT TreatPlanNum FROM treatplan)")?;
                    exec(s, "DELETE FROM treatplanattach WHERE ProcNum NOT IN (SELECT ProcNum FROM procedurelog WHERE ProcStatus IN (1,8))")?;
                    if !pats.is_empty() || verbose {
                        log += &line("Patients with one or more invalid treatment plans fixed: ", pats.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "UserodDuplicateUser" => {
            let users = s.db.rows_text("SELECT UserName FROM userod WHERE IsHidden=0 GROUP BY UserName HAVING Count(*)>1;")?;
            if users.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("Users with duplicates: {}", users.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    log += "\r\n";
                    if !users.is_empty() {
                        log += "   Manual fix needed.  Double click to see a break down.\r\n";
                    }
                }
                DbmMode::Breakdown => {
                    if !users.is_empty() {
                        log += ", including:\r\n";
                        for u in &users {
                            log += &format!("User - {}\r\n", u[0].as_str());
                        }
                        log += "   They need to be fixed manually.  Please go to Setup | Security and hide all but one of each unique user.\r\n";
                    }
                }
            }
        }
        "EClipboardOrphanedSheetDefRow" => {
            let nums = longs(s, "SELECT EClipboardSheetDefNum FROM eclipboardsheetdef LEFT JOIN sheetdef ON sheetdef.SheetDefNum=eclipboardsheetdef.SheetDefNum WHERE sheetdef.SheetDefNum IS NULL OR sheetdef.HasMobileLayout=0;")?;
            match mode {
                DbmMode::Check => {
                    if !nums.is_empty() || verbose {
                        log += &line("Invalid eClipboard sheets found: ", nums.len());
                    }
                }
                DbmMode::Fix => {
                    if !nums.is_empty() {
                        exec(s, &format!("DELETE FROM eclipboardsheetdef WHERE EClipboardSheetDefNum IN({})", join(&nums)))?;
                    }
                    if !nums.is_empty() || verbose {
                        log += &line("Invalid eClipbaord sheets removed: ", nums.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "OperatoryInvalidReference" => {
            let ops = longs(s, "SELECT appointment.Op AS OpNum FROM appointment WHERE appointment.Op!=0 AND NOT EXISTS(SELECT * FROM operatory WHERE operatory.OperatoryNum=appointment.Op) UNION SELECT scheduleop.OperatoryNum AS OpNum FROM scheduleop WHERE scheduleop.OperatoryNum!=0 AND NOT EXISTS(SELECT * FROM operatory WHERE operatory.OperatoryNum=scheduleop.OperatoryNum) UNION SELECT apptviewitem.OpNum AS OpNum FROM apptviewitem WHERE apptviewitem.OpNum!=0 AND NOT EXISTS(SELECT * FROM operatory WHERE operatory.OperatoryNum=apptviewitem.OpNum)")?;
            match mode {
                DbmMode::Check => {
                    if !ops.is_empty() || verbose {
                        log += &line("Operatory references that are invalid: ", ops.len());
                    }
                }
                DbmMode::Fix => {
                    for op in &ops {
                        if *op != 0 {
                            let mut o = Operatory { operatory_num: *op, op_name: format!("UNKNOWN-{op}"), abbrev: "UNKN".into(), ..Default::default() };
                            s.db.insert_keep_key(&mut o)?;
                        }
                    }
                    if !ops.is_empty() || verbose {
                        log += &line("Operatories created from an invalid operatory reference: ", ops.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PatientBadGuarantorWithAnotherGuarantor" => {
            let rows = s.db.rows_text("SELECT p.PatNum,p2.Guarantor FROM patient p LEFT JOIN patient p2 ON p.Guarantor=p2.PatNum WHERE p2.PatNum!=p2.Guarantor")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Patients with a guarantor who has another guarantor found: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut keys = vec![];
                    for r in &rows {
                        let (pat_num, guar) = (r[0].as_i64(), r[1].as_i64());
                        if let Some(old) = s.db.select_one::<Patient>(pat_num)? {
                            let mut p = old.clone();
                            p.guarantor = guar;
                            s.db.update(&p, &old)?;
                        }
                        keys.push(pat_num);
                    }
                    if !rows.is_empty() || verbose {
                        log += &line("Patients with a guarantor who has another guarantor fixed: ", rows.len());
                        dbm_logs(s, name, &keys, DbmLogFKeyType::Patient, DbmLogActionType::Update, |i| format!("Updated Guarantor to {} from PatientBadGuarantorWithAnotherGuarantor.", rows[i][1].as_i64()))?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PaySplitWithInvalidPrePayNum" | "ProviderHiddenWithClaimPayments" => {
            let split = name == "PaySplitWithInvalidPrePayNum";
            let rows = s.db.rows_text(if split {
                "SELECT ps1.PatNum,ps1.DatePay,ps1.SplitAmt FROM paysplit ps1 LEFT JOIN paysplit ps2 ON ps1.FSplitNum=ps2.SplitNum WHERE ps1.FSplitNum!=0 AND ps2.SplitNum IS NULL"
            } else {
                "SELECT MAX(claimproc.ProcDate) ProcDate,provider.ProvNum FROM claimproc,provider WHERE claimproc.ProvNum=provider.ProvNum AND provider.IsHidden=1 AND claimproc.InsPayAmt>0 GROUP BY provider.ProvNum"
            })?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("{}: {}", if split { "Paysplits attached to deleted prepayments" } else { "Hidden providers with claim payments" }, rows.len());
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
                            if split {
                                log += &format!("   PatNum: #{} {} {}\r\n", r[0].as_i64(), short_date_raw(date_of(&r[1])), currency(r[2].as_f64()));
                            } else {
                                let abbr = s.db.select_one::<Provider>(r[1].as_i64())?.map(|p| p.abbr).unwrap_or_default();
                                log += &format!("{abbr} has claim payments entered as recently as {}\r\n", short_date_raw(date_of(&r[0])));
                            }
                        }
                        log += if split { "   They need to be fixed manually.\r\n" } else { "   This data will be missing on income reports.\r\n" };
                    }
                }
            }
        }
        "PhoneNumbersWithEmptyDigits" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(*) FROM phonenumber WHERE phonenumber.PhoneNumberDigits='' AND phonenumber.PhoneType=0")?;
                if n > 0 || verbose {
                    log += &line("Unsearchable Other Numbers found: ", n);
                }
            }
            DbmMode::Fix => {
                let phones = s.db.select::<PhoneNumber>("WHERE phonenumber.PhoneNumberDigits='' AND phonenumber.PhoneType=0", ())?;
                if phones.is_empty() && !verbose {
                    return Ok(log);
                }
                let mut fixed = 0;
                for old in &phones {
                    // PhoneNumbers.RemoveNonDigitsAndTrimStart.
                    let digits: String = old.phone_number_val.chars().filter(|c| c.is_ascii_digit()).collect::<String>().trim_start_matches(['0', '1']).to_string();
                    if digits == old.phone_number_digits {
                        continue;
                    }
                    let mut p = old.clone();
                    p.phone_number_digits = digits;
                    s.db.update(&p, old)?;
                    fixed += 1;
                }
                log += &line("Unsearchable Other Numbers fixed: ", fixed);
            }
            DbmMode::Breakdown => {}
        },
        "ProcedurecodeInvalidPaintType" => {
            // Every ToothPaintingType value (None 0 through TextBelow 18).
            let valid = (0..=18).map(|i: i64| i.to_string()).collect::<Vec<_>>().join(",");
            let codes = longs(s, &format!("SELECT CodeNum FROM procedurecode WHERE PaintType NOT IN ({valid})"))?;
            match mode {
                DbmMode::Check => {
                    if !codes.is_empty() || verbose {
                        log += &line("Procedure codes with invalid Paint Type found: ", codes.len());
                    }
                }
                DbmMode::Fix => {
                    if !codes.is_empty() {
                        exec(s, &format!("UPDATE procedurecode SET PaintType = 0 WHERE CodeNum IN ({}) AND PaintType NOT IN ({valid})", join(&codes)))?;
                        dbm_logs(s, name, &codes, DbmLogFKeyType::ProcedureCode, DbmLogActionType::Update, |_| "Invalid Paint Type detected and updated to None".into())?;
                    }
                    if !codes.is_empty() || verbose {
                        log += &line("Procedure codes with invalid Paint Type fixed: ", codes.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProgramPropertiesDuplicateLocalPath" => {
            let rows = s.db.rows_text("SELECT MIN(ProgramPropertyNum) ProgramPropertyNum,COUNT(*) CountDup FROM programproperty WHERE PropertyDesc='' GROUP BY ProgramNum,ComputerName,ClinicNum")?;
            match mode {
                DbmMode::Check => {
                    let n: i64 = rows.iter().map(|r| r[1].as_i64() - 1).sum();
                    if n > 0 || verbose {
                        log += &line("Duplicate local path program properties entries found: ", n);
                    }
                }
                DbmMode::Fix => {
                    let keep: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
                    let n = if keep.is_empty() { 0 } else { exec(s, &format!("DELETE FROM programproperty WHERE PropertyDesc='' AND ProgramPropertyNum NOT IN ({})", join(&keep)))? };
                    if n > 0 || verbose {
                        log += &line("Duplicate local path program properties entries found: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "TaskListsAbandonedRepeating" => {
            let all = join(&longs(s, "SELECT TaskListNum FROM tasklist")?);
            let where_ = format!("WHERE Parent=0 AND FromNum!=0 AND FromNum NOT IN ({all})");
            match mode {
                DbmMode::Check => {
                    let n = if all.is_empty() { 0 } else { count(s, &format!("SELECT COUNT(*) FROM tasklist {where_}"))? };
                    if n > 0 || verbose {
                        log += &line("Abandoned repeating tasklist(s) found: ", n);
                    }
                }
                DbmMode::Fix => {
                    let n = if all.is_empty() { 0 } else { exec(s, &format!("UPDATE tasklist SET Parent=0,FromNum=0,DateTL=DATE('0001-01-01') {where_}"))? };
                    if n > 0 || verbose {
                        log += &line("Abandoned repeating tasklist(s) moved to the 'Main' task tab: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "GroupNoteWithInvalidProcStatus" => {
            let rows = s.db.rows_text("SELECT procedurelog.ProcNum,procedurelog.ProcStatus FROM procedurelog INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum WHERE procedurelog.ProcStatus NOT IN(6,3) AND procedurecode.ProcCode='~GRP~'")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Group notes with invalid status: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let n = exec(s, "UPDATE procedurelog SET ProcStatus=3 WHERE ProcStatus NOT IN(6,3) AND CodeNum IN(SELECT CodeNum FROM procedurecode WHERE procedurecode.ProcCode='~GRP~')")?;
                    if n > 0 || verbose {
                        let keys: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
                        dbm_logs(s, name, &keys, DbmLogFKeyType::Procedure, DbmLogActionType::Update, |i| format!("Updated ProcStatus from {} to EC from GroupNoteWithInvalidProcStatus.", ProcStat(rows[i][1].as_i64()).name()))?;
                        log += &line("Group notes statuses fixed: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "JournalEntryInvalidAccountNum" => {
            let n = count(s, "SELECT COUNT(*) FROM journalentry WHERE AccountNum NOT IN(SELECT AccountNum FROM account)")?;
            match mode {
                DbmMode::Check => {
                    if n > 0 || verbose {
                        log += &line("Transactions found attached to an invalid account: ", n);
                    }
                }
                DbmMode::Fix => {
                    if n > 0 || verbose {
                        log += &line("Transactions found attached to an invalid account: ", n);
                    }
                    if n > 0 {
                        let mut acct = count(s, "SELECT AccountNum FROM account WHERE Description='UNKNOWN' AND Inactive=0")?;
                        if acct == 0 {
                            // AccountType.Asset is 0.
                            let mut a = Account { description: "UNKNOWN".into(), ..Default::default() };
                            acct = s.db.insert(&mut a)?;
                        }
                        exec(s, &format!("UPDATE journalentry SET AccountNum={acct} WHERE AccountNum NOT IN(SELECT AccountNum FROM account)"))?;
                        log += "   All invalid transactions have been attached to the account called UNKNOWN.\r\n";
                        log += "   They need to be fixed manually.\r\n";
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "LabCaseWithInvalidLaboratory" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(*) FROM labcase WHERE laboratoryNum NOT IN(SELECT laboratoryNum FROM laboratory)")?;
                if n > 0 || verbose {
                    log += &line("Lab cases found with invalid laboratories: ", n);
                }
            }
            DbmMode::Fix => {
                let n = count(s, "SELECT COUNT(*) FROM labcase WHERE laboratoryNum NOT IN(SELECT laboratoryNum FROM laboratory)")?;
                let labs = longs(s, "SELECT LaboratoryNum FROM labcase WHERE laboratoryNum NOT IN(SELECT laboratoryNum FROM laboratory) GROUP BY LaboratoryNum")?;
                for old in &labs {
                    // Crud Insert without the existing key: the lab gets a new number and the lab cases move to it.
                    let mut l = Laboratory { description: format!("Laboratory {old}"), ..Default::default() };
                    let new = s.db.insert(&mut l)?;
                    exec(s, &format!("UPDATE labcase SET LaboratoryNum={new} WHERE LaboratoryNum={old}"))?;
                }
                if n > 0 || verbose {
                    log += &line("Lab cases fixed with invalid laboratories: ", n);
                }
            }
            DbmMode::Breakdown => {}
        },
        "PatPlanOrdinalTwoToOne" => {
            let rows = s.db.rows_text("SELECT PatPlanNum,PatNum FROM patplan patplan1 WHERE Ordinal=2 AND NOT EXISTS(SELECT * FROM patplan patplan2 WHERE patplan1.PatNum=patplan2.PatNum AND patplan2.Ordinal=1)")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("PatPlans for secondary found where no primary ins: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut keys = vec![];
                    for r in &rows {
                        // PatPlans.GetPatPlan(patNum,2).
                        let Some(pp) = s.db.select::<PatPlan>("WHERE PatNum = ? AND Ordinal = 2", (r[1].as_i64(),))?.into_iter().next() else { continue };
                        s.pat_plan_set_ordinal(pp.pat_plan_num, 1)?;
                        keys.push(pp.pat_plan_num);
                    }
                    if !keys.is_empty() || verbose {
                        dbm_logs(s, name, &keys, DbmLogFKeyType::PatPlan, DbmLogActionType::Update, |_| "PatPlan ordinal changed from 2 to 1 from PatPlanOrdinalTwoToOne.".into())?;
                        log += &line("PatPlan ordinals changed from 2 to 1 if no primary ins: ", keys.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "TasksCompletedWithInvalidFinishDateTime" => {
            let rows = s.db.rows_text("SELECT task.TaskNum,IFNULL(MAX(tasknote.DateTimeNote),task.DateTimeEntry) AS DateTimeNoteMax FROM task LEFT JOIN tasknote ON task.TaskNum=tasknote.TaskNum WHERE task.TaskStatus=2 AND task.DateTimeFinished='0001-01-01 00:00:00' GROUP BY task.TaskNum")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Tasks completed with invalid Finished Date/Time: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    for r in &rows {
                        let t = r[1].as_str();
                        let when = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%d %H:%M:%S").map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_else(|_| "0001-01-01 00:00:00".into());
                        exec(s, &format!("UPDATE task SET DateTimeFinished='{when}' WHERE TaskNum={}", r[0].as_i64()))?;
                    }
                    if !rows.is_empty() || verbose {
                        log += &line("Tasks completed with invalid Finished Date/Times corrected: ", rows.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "TreatPlanOrphanedProcTps" => {
            let rows = s.db.rows_text("SELECT proctp.PatNum,proctp.TreatPlanNum FROM proctp LEFT JOIN treatplan ON treatplan.TreatPlanNum = proctp.TreatPlanNum WHERE treatplan.TreatPlanNum IS NULL GROUP BY proctp.TreatPlanNum")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Treatment Plans with orphaned proctps: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    for r in &rows {
                        let mut tp = TreatPlan {
                            treat_plan_num: r[1].as_i64(),
                            pat_num: r[0].as_i64(),
                            heading: "MISSING TREATMENT PLAN".into(),
                            note: "This treatment plan was created by Database Maintenence because of orphaned proctps.".into(),
                            sec_user_num_entry: s.user.user_num,
                            tp_status: TreatPlanStatus::Saved,
                            ..Default::default()
                        };
                        s.db.insert_keep_key(&mut tp)?;
                    }
                    if !rows.is_empty() || verbose {
                        log += &line("Treatment Plans with orphaned proctps fixed: ", rows.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimProcPreauthNotMatchClaim" | "ClaimProcStatusNotMatchClaim" | "PatientPriProvHidden" | "ClearinghouseInvalidFormat" | "ClearinghouseInvalidCommBridge" | "PatientNoClinicSet" | "PatPlanOrdinalDuplicates" | "AppointmentCompleteWithTpAttached" => {
            if name == "PatientNoClinicSet" && !crate::clinics::enabled(&mut s.db)? {
                return Ok(log);
            }
            let sql = match name {
                "ClaimProcStatusNotMatchClaim" => "SELECT claim.PatNum,claim.DateService,claimproc.ProcDate,claimproc.CodeSent,claimproc.FeeBilled FROM claimproc,claim WHERE claimproc.ClaimNum=claim.ClaimNum AND claim.ClaimStatus='R' AND IsOverpay=0 AND claimproc.Status=0 ",
                "PatientPriProvHidden" => "SELECT provider.ProvNum,provider.Abbr FROM provider INNER JOIN patient ON patient.PriProv=provider.ProvNum WHERE provider.IsHidden=1 GROUP BY provider.ProvNum",
                "ClaimProcPreauthNotMatchClaim" => "SELECT claim.PatNum,claim.DateService,claimproc.ProcDate,claimproc.CodeSent,claimproc.FeeBilled FROM claimproc,claim WHERE claimproc.ClaimNum=claim.ClaimNum AND claim.ClaimType='PreAuth' AND claimproc.Status!=2",
                "ClearinghouseInvalidFormat" => "SELECT clearinghouse.Description,COALESCE(clinic.Abbr,'Unassigned') Abbr FROM clearinghouse LEFT JOIN clinic on clinic.ClinicNum=clearinghouse.ClinicNum WHERE EFormat>7",
                // EclaimsCommBridge has 23 values.
                "ClearinghouseInvalidCommBridge" => "SELECT clearinghouse.Description,COALESCE(clinic.Abbr,'Unassigned') Abbr FROM clearinghouse LEFT JOIN clinic on clinic.ClinicNum=clearinghouse.ClinicNum WHERE CommBridge>22",
                "AppointmentCompleteWithTpAttached" => "SELECT DISTINCT appointment.PatNum, CONCAT(LName,', ',FName) AS PatName, AptDateTime FROM appointment INNER JOIN patient ON patient.PatNum=appointment.PatNum INNER JOIN procedurelog ON procedurelog.AptNum=appointment.AptNum WHERE AptStatus=2 AND procedurelog.ProcStatus=1 ORDER BY PatName",
                "PatientNoClinicSet" => "SELECT PatNum,LName,FName FROM patient WHERE ClinicNum=0 AND PatStatus!=4",
                _ => "SELECT patient.PatNum,patient.LName,patient.FName,COUNT(*) FROM patplan INNER JOIN patient ON patient.PatNum=patplan.PatNum GROUP BY patplan.PatNum,patplan.Ordinal HAVING COUNT(*)>1",
            };
            let sql = if name == "ClaimProcStatusNotMatchClaim" { super::pat_sql(sql, "claimproc.PatNum") } else { sql.to_string() };
            let rows = s.db.rows_text(&sql)?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            let n = rows.len();
            log = match name {
                "ClaimProcPreauthNotMatchClaim" => format!("ClaimProcs for preauths with status not preauth: {n}"),
                "ClaimProcStatusNotMatchClaim" => format!("ClaimProcs with status not matching claim found: {n}"),
                "PatientPriProvHidden" => format!("Hidden providers with patients: {n}"),
                "ClearinghouseInvalidFormat" => format!("Clearinghouses with invalid Format found: {n}"),
                "ClearinghouseInvalidCommBridge" => format!("Clearinghouses with invalid CommBridge found: {n}"),
                "AppointmentCompleteWithTpAttached" => format!("Completed appointments with treatment planned procedures attached: {n}"),
                "PatientNoClinicSet" => format!("Patients with no Clinic assigned: {n}"),
                _ => format!("PatPlan duplicate ordinals: {n}"),
            };
            let manual = "Manual fix needed.  Double click to see a break down.";
            match mode {
                DbmMode::Check | DbmMode::Fix => match name {
                    "PatientNoClinicSet" => {
                        if n != 0 {
                            log += &format!("\r\n   {manual}\r\n");
                        }
                    }
                    "ClearinghouseInvalidFormat" | "ClearinghouseInvalidCommBridge" => {
                        log += "\r\n";
                        if n > 0 {
                            log += &format!("   {manual}");
                        }
                    }
                    _ => {
                        log += "\r\n";
                        if n != 0 {
                            log += &format!("   {manual}\r\n");
                        }
                    }
                },
                DbmMode::Breakdown => {
                    if n > 0 {
                        log += ", including:\r\n";
                        match name {
                            "PatientPriProvHidden" => {
                                for r in &rows {
                                    log += &format!("     {}: ", r[1].as_str());
                                    let pats = s.db.rows_text(&format!("SELECT PatNum,LName,FName FROM patient WHERE PriProv=(SELECT ProvNum FROM provider WHERE ProvNum={} AND IsHidden=1) LIMIT 10", r[0].as_i64()))?;
                                    log += &pats.iter().map(|p| format!("{}-{} {}", p[0].as_str(), p[2].as_str(), p[1].as_str())).collect::<Vec<_>>().join(", ");
                                    log += "\r\n";
                                }
                                log += "   Go to Lists | Providers to move all patients from the hidden provider to another provider.\r\n";
                            }
                            "ClaimProcStatusNotMatchClaim" => {
                                for r in &rows {
                                    let pat = s.db.select_one::<Patient>(r[0].as_i64())?.unwrap_or_default();
                                    log += &format!(
                                        "   Patient: #{}:{} ClaimDate: {} ProcDate: {} Code: {} FeeBilled: {}\r\n",
                                        pat.pat_num,
                                        crate::signatures::name_first_or_pref_l(&pat.l_name, &pat.f_name, &pat.preferred),
                                        short_date_raw(date_of(&r[1])),
                                        short_date_raw(date_of(&r[2])),
                                        r[3].as_str(),
                                        fixed2(r[4].as_str().parse().unwrap_or(0.0))
                                    );
                                }
                                log += "   They need to be fixed manually.\r\n";
                            }
                            "ClaimProcPreauthNotMatchClaim" => {
                                for r in &rows {
                                    let pat = s.db.select_one::<Patient>(r[0].as_i64())?.unwrap_or_default();
                                    log += &format!(
                                        "   Patient: #{}:{} ClaimDate: {} ProcDate: {} Code: {}\r\n",
                                        pat.pat_num,
                                        crate::signatures::name_first_or_pref_l(&pat.l_name, &pat.f_name, &pat.preferred),
                                        short_date_raw(date_of(&r[1])),
                                        short_date_raw(date_of(&r[2])),
                                        r[3].as_str()
                                    );
                                }
                                log += "   They need to be fixed manually.\r\n";
                            }
                            "AppointmentCompleteWithTpAttached" => {
                                for r in &rows {
                                    log += &format!("   {}-{}  Appt Date:{}\r\n", r[0].as_str(), r[1].as_str(), short_date_raw(date_of(&r[2])));
                                }
                                log += "   They need to be fixed manually.\r\n";
                            }
                            "ClearinghouseInvalidFormat" | "ClearinghouseInvalidCommBridge" => {
                                let clinics = crate::clinics::enabled(&mut s.db)?;
                                for r in &rows {
                                    log += &format!("\t{}", r[0].as_str());
                                    if clinics {
                                        log += &format!(" for Clinic: {}", r[1].as_str());
                                    }
                                    log += "\r\n";
                                }
                                log += "They need to be fixed manually.";
                            }
                            "PatientNoClinicSet" => {
                                for (i, r) in rows.iter().enumerate() {
                                    if i % 3 == 0 {
                                        log += "\r\n   ";
                                    }
                                    log += &format!("{}-{}, {}; ", r[0].as_i64(), r[1].as_str(), r[2].as_str());
                                }
                                log += "\r\n";
                            }
                            _ => {
                                for r in &rows {
                                    log += &format!("   #{} - {} {}\r\n", r[0].as_i64(), r[2].as_str(), r[1].as_str());
                                }
                                log += "   They need to be fixed manually.\r\n";
                            }
                        }
                    }
                }
            }
        }
        _ => return super::checks3::run(s, name, verbose, mode),
    }
    Ok(log)
}
