//! More DatabaseMaintenances methods ported from 24.3 by hand (the rest of checks2.rs's list).
use super::checks::{count, dbm_logs, exec, join, longs, signal};
use super::checks2::{date_of, dbm_log_sec, line};
use super::DbmMode;
use crate::format::{currency, short_date_raw};
use crate::user_query::net_date_time;
use crate::{Result, Session};
use cd_model::*;

pub fn run(s: &mut Session, name: &str, verbose: bool, mode: DbmMode) -> Result<String> {
    let mut log = String::new();
    match name {
        "TablesWithClinicNumNegative" => {
            let tables = ["appointment", "claim", "claimpayment", "claimproc", "histappointment", "patient", "procedurelog", "smstomobile"];
            let sql = format!(
                "SELECT CountInvalid,TableName FROM (\r\n{}\r\n) invalid WHERE CountInvalid > 0",
                tables.iter().map(|t| format!("SELECT COUNT(*) CountInvalid,'{t}' TableName FROM {t} WHERE ClinicNum < 0")).collect::<Vec<_>>().join("\r\nUNION ALL\r\n")
            );
            let rows = s.db.rows_text(&sql)?;
            let total: i64 = rows.iter().map(|r| r[0].as_i64()).sum();
            let detail = rows.iter().map(|r| format!("{}: {}", r[1].as_str(), r[0].as_str())).collect::<Vec<_>>().join("\r\n  ");
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &format!("Total rows found with invalid ClinicNums: {total}\r\n  {detail}");
                    }
                }
                DbmMode::Fix => {
                    if !rows.is_empty() {
                        for t in tables {
                            exec(s, &format!("UPDATE {t} SET ClinicNum=0 WHERE ClinicNum < 0"))?;
                        }
                    }
                    if !rows.is_empty() || verbose {
                        log += &format!("Total rows fixed with invalid ClinicNums: {total}\r\n  {detail}");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ComputerPrefDuplicates" => {
            let rows = s.db.rows_text("SELECT MIN(ComputerPrefNum) ComputerPrefNum, ComputerName FROM computerpref GROUP BY ComputerName HAVING COUNT(*)>1 ")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("ComputerPref duplicate computer name entries found: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut n = 0;
                    if !rows.is_empty() {
                        let keep = rows.iter().map(|r| r[0].as_i64().to_string()).collect::<Vec<_>>().join(",");
                        let names = rows.iter().map(|r| format!("'{}'", r[1].as_str().replace('\\', "\\\\").replace('\'', "\\'"))).collect::<Vec<_>>().join(",");
                        n = exec(s, &format!("DELETE FROM computerpref WHERE ComputerPrefNum NOT IN ({keep}) AND ComputerName IN ({names})"))?;
                    }
                    if n > 0 || verbose {
                        log += &line("ComputerPref duplicate computer name entries deleted: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "DiscountPlanSubWithInvalidDiscountPlanNum" => {
            let sql = "SELECT DiscountSubNum FROM discountplansub WHERE DiscountPlanNum NOT IN (SELECT DiscountPlanNum FROM discountplan)";
            match mode {
                DbmMode::Check => {
                    let n = longs(s, sql)?.len();
                    if n > 0 || verbose {
                        log += &format!("DiscountPlanSubs with invalid discount plan found: {n}");
                    }
                }
                DbmMode::Fix => {
                    let subs = longs(s, sql)?;
                    if !subs.is_empty() {
                        let n = exec(s, &format!("DELETE FROM discountplansub WHERE DiscountSubNum IN ({})", join(&subs)))?;
                        if n > 0 || verbose {
                            dbm_logs(s, name, &subs, DbmLogFKeyType::DiscountPlanSub, DbmLogActionType::Delete, |_| "Deleted DiscountPlanSub from DiscountPlanSubWithInvalidDiscountPlanNum".into())?;
                            log += &format!("DiscountPlanSubs with invalid discount plan deleted: {n}");
                        }
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "FeeScheduleHiddenWithPatient" => {
            let pat_scheds = longs(s, "SELECT DISTINCT(FeeSched) FROM patient WHERE PatStatus!=4")?;
            let scheds = if pat_scheds.is_empty() { vec![] } else { longs(s, &format!("SELECT DISTINCT(FeeSchedNum) FROM feesched WHERE IsHidden=1 AND FeeSchedNum IN ({});", join(&pat_scheds)))? };
            match mode {
                DbmMode::Check => {
                    if !scheds.is_empty() || verbose {
                        log += &line("Hidden Fee Schedules associated to patients: ", scheds.len());
                    }
                }
                DbmMode::Fix => {
                    let mut n = 0;
                    if !scheds.is_empty() {
                        n = exec(s, &format!("UPDATE feesched SET IsHidden=0 WHERE FeeSchedNum IN ({});", join(&scheds)))?;
                    }
                    if n > 0 || verbose {
                        log += &line("Hidden Fee Schedules associated to patients unhidden: ", n);
                        dbm_logs(s, name, &scheds, DbmLogFKeyType::FeeSched, DbmLogActionType::Update, |_| "Updated IsHidden from 1 to 0 from FeeScheduleHiddenWithPatient.".into())?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PaySplitAttachedToDeletedProc" => {
            let splits = longs(s, "SELECT paysplit.SplitNum FROM paysplit INNER JOIN procedurelog ON paysplit.ProcNum=procedurelog.ProcNum AND procedurelog.ProcStatus=6 ")?;
            if splits.is_empty() && !verbose {
                return Ok(log);
            }
            match mode {
                DbmMode::Check => log += &format!("Payment splits attached to deleted procedures: {}", splits.len()),
                DbmMode::Fix => {
                    if !splits.is_empty() {
                        exec(s, &format!("UPDATE paysplit SET paysplit.ProcNum=0 WHERE paysplit.SplitNum IN({})", join(&splits)))?;
                    }
                    log += &format!("Payment splits with deleted procedures detached: {}", splits.len());
                    dbm_logs(s, name, &splits, DbmLogFKeyType::PaySplit, DbmLogActionType::Update, |_| format!("Updated ProcNum to 0 from {name}."))?;
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProcedurecodeCategoryNotSet" => {
            // Defs.GetDefsForCategory(ProcCodeCats, true): the visible categories in order.
            let cats = longs(s, "SELECT DefNum FROM definition WHERE Category=11 AND IsHidden=0 ORDER BY ItemOrder")?;
            match mode {
                DbmMode::Check => {
                    let n = count(s, "SELECT COUNT(*) FROM procedurecode WHERE procedurecode.ProcCat=0")?;
                    if n > 0 || verbose {
                        if cats.is_empty() {
                            log += "Procedure codes with no categories found but cannot be fixed because there are no visible proc code categories.\r\n";
                        }
                        log += &line("Procedure codes with no category found: ", n);
                    }
                }
                DbmMode::Fix => {
                    let Some(cat) = cats.first() else {
                        // 24.3 writes this line and then fails on the missing category.
                        log += "Procedure codes with no categories cannot be fixed because there are no visible proc code categories.\r\n";
                        return Ok(log);
                    };
                    let n = exec(s, &format!("UPDATE procedurecode SET procedurecode.ProcCat={cat} WHERE procedurecode.ProcCat=0"))?;
                    if n > 0 {
                        signal(s, InvalidType::ProcCodes)?;
                    }
                    if n > 0 || verbose {
                        log += &line("Procedure codes with no category fixed: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "RecallsWithInvalidRecallType" => {
            let types = longs(s, "SELECT recall.RecallTypeNum FROM recall LEFT JOIN recalltype ON recalltype.RecallTypeNum=recall.RecallTypeNum WHERE recalltype.RecallTypeNum IS NULL")?;
            match mode {
                DbmMode::Check => {
                    if !types.is_empty() || verbose {
                        log += &line("Recalls found with invalid recall types: ", types.len());
                    }
                }
                DbmMode::Fix => {
                    let n = types.len();
                    let mut distinct = types.clone();
                    let mut seen = std::collections::HashSet::new();
                    distinct.retain(|t| seen.insert(*t));
                    for (i, t) in distinct.iter().enumerate() {
                        exec(s, &format!("INSERT INTO recalltype (RecallTypeNum,Description,DefaultInterval,TimePattern,Procedures) VALUES ({t},'Temporary Recall {}',0,'','')", i + 1))?;
                    }
                    if !distinct.is_empty() {
                        signal(s, InvalidType::RecallTypes)?;
                    }
                    if n > 0 || verbose {
                        log += &format!(
                            "Recalls fixed with invalid recall types: {n}. Temporary recall types added: {}. Go to Setup | Appointments | Recall Types to either rename them or remove all recalls from these recall types.\r\n",
                            distinct.len()
                        );
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PayPlanChargeProvNum" | "ProcedurelogProvNumMissing" => {
            let pp = name == "PayPlanChargeProvNum";
            let rows = s.db.rows_text(if pp {
                "SELECT pat.PatNum AS 'PatNum',pat.LName AS 'PatLName',pat.FName AS 'PatFName',guar.PatNum AS 'GuarNum',guar.LName AS 'GuarLName',guar.FName AS 'GuarFName',payplan.PayPlanDate FROM payplancharge LEFT JOIN payplan ON payplancharge.PayPlanNum=payplan.PayPlanNum LEFT JOIN patient pat ON payplan.PatNum=pat.PatNum LEFT JOIN patient guar ON payplan.Guarantor=guar.PatNum WHERE payplancharge.ProvNum=0 GROUP BY payplancharge.PayPlanNum"
            } else {
                "SELECT patient.PatNum,patient.LName,patient.FName,procedurelog.ProcDate,procedurecode.ProcCode,procedurelog.ToothNum FROM procedurelog INNER JOIN patient ON patient.PatNum=procedurelog.PatNum INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum WHERE ProvNum=0 AND ProcStatus!=6 ORDER BY patient.LName,patient.FName,procedurelog.ProcDate,procedurecode.ProcCode"
            })?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            let manual = "Manual fix needed.  Double click to see a break down.";
            log = format!("{}{}", if pp { "Pay plans with charges that have providers missing: " } else { "Procedures with missing provnums found: " }, rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    if pp {
                        log += "\r\n";
                        if !rows.is_empty() {
                            log += &format!("   {manual}\r\n");
                        }
                    } else {
                        log += &format!("\r\n   {manual}\r\n");
                    }
                }
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += ", including:\r\n";
                        for r in &rows {
                            if pp {
                                log += &format!(
                                    "   Pay Plan Date: {}\r\n      Guarantor: #{} - {} {}\r\n      For Patient: #{} - {} {}\r\n",
                                    short_date_raw(date_of(&r[6])),
                                    r[0].as_str(), r[2].as_str(), r[1].as_str(), r[3].as_str(), r[5].as_str(), r[4].as_str()
                                );
                            } else {
                                log += &format!("\r\n   {}-{}, {}, {}, {}", r[0].as_str(), r[1].as_str(), r[2].as_str(), short_date_raw(date_of(&r[3])), r[4].as_str());
                                if !r[5].as_str().is_empty() {
                                    log += &format!(", ToothNum: {}", r[5].as_str());
                                }
                            }
                        }
                        if pp {
                            log += "   They need to be fixed manually.\r\n";
                        }
                    }
                }
            }
        }
        "ClaimWithInvalidPatNum" => {
            let rows = s.db.rows_text("SELECT claim.ClaimNum, procedurelog.PatNum patNumCorrect FROM claim, claimproc, procedurelog WHERE claim.PatNum NOT IN (SELECT PatNum FROM patient) AND claim.ClaimNum=claimproc.ClaimNum AND claimproc.ProcNum=procedurelog.ProcNum AND procedurelog.PatNum!=0 GROUP BY claim.ClaimNum, procedurelog.PatNum")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Claims found with invalid patients attached: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    let mut logs = vec![];
                    for r in &rows {
                        let (claim, pat) = (r[0].as_i64(), r[1].as_i64());
                        let old = longs(s, &format!("SELECT PatNum FROM claim WHERE ClaimNum={claim}"))?;
                        exec(s, &format!("UPDATE claim SET PatNum='{pat}' WHERE ClaimNum={claim}"))?;
                        for o in old {
                            logs.push((claim, format!("Updated PatNum from {o} to {pat}")));
                        }
                    }
                    if !rows.is_empty() || verbose {
                        let keys: Vec<i64> = logs.iter().map(|l| l.0).collect();
                        dbm_logs(s, name, &keys, DbmLogFKeyType::Claim, DbmLogActionType::Update, |i| logs[i].1.clone())?;
                        log += &line("Claim with invalid PatNums fixed: ", rows.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimProcDeleteMismatchPatNum" => {
            let keys = longs(s, "SELECT ClaimProcNum FROM claimproc INNER JOIN procedurelog ON procedurelog.ProcNum=claimproc.ProcNum WHERE claimproc.ProcNum>0 AND claimproc.PatNum!=procedurelog.PatNum AND claimproc.InsPayAmt=0 AND(claimproc.WriteOff=0 OR(claimproc.Status=8 AND claimproc.WriteOff=procedurelog.ProcFee AND procedurelog.ProcStatus IN(1,8)))")?;
            match mode {
                DbmMode::Check => {
                    if !keys.is_empty() || verbose {
                        log += &line("Claimprocs found with PatNum that doesn't match the procedure PatNum: ", keys.len());
                    }
                }
                DbmMode::Fix => {
                    if !keys.is_empty() {
                        let n = exec(s, &format!("DELETE FROM claimproc WHERE ClaimProcNum IN({})", join(&keys)))?;
                        if n > 0 || verbose {
                            log += &line("Claimprocs deleted due to PatNum not matching the procedure PatNum: ", n);
                            dbm_logs(s, name, &keys, DbmLogFKeyType::ClaimProc, DbmLogActionType::Delete, |_| "Deleted ClaimProc from ClaimProcDeleteMismatchPatNum.".into())?;
                        }
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimProcWriteOffNegative" => {
            // ClaimProcStatus.Supplemental is 4.
            let rows = s.db.rows_text("SELECT patient.LName,patient.FName,patient.MiddleI,claimproc.CodeSent,procedurelog.ProcFee,procedurelog.ProcDate,claimproc.WriteOff FROM claimproc LEFT JOIN patient ON claimproc.PatNum=patient.PatNum LEFT JOIN procedurelog ON claimproc.ProcNum=procedurelog.ProcNum WHERE claimproc.WriteOff<0 AND claimproc.IsTransfer=0 AND claimproc.Status!=4")?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("Negative writeoffs found: {}\r\n", rows.len());
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    log += "\r\n";
                    if !rows.is_empty() {
                        log += "   Manual fix needed.  Double click to see a break down.\r\n";
                    }
                }
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += "List of patients with procedures that have negative writeoffs:\r\n";
                        for r in &rows {
                            log += &format!(
                                "{}, {} {} {} fee:{} date:{} writeoff:{}\r\n",
                                r[0].as_str(), r[1].as_str(), r[2].as_str(), r[3].as_str(),
                                currency(r[4].as_str().parse().unwrap_or(0.0)),
                                short_date_raw(date_of(&r[5])),
                                currency(r[6].as_str().parse().unwrap_or(0.0))
                            );
                        }
                        log += "Go to the patients listed above and manually correct the writeoffs.\r\n";
                    }
                }
            }
        }
        "DiseaseWithInvalidDiseaseDef" => {
            let diseases = longs(s, "SELECT DiseaseNum,DiseaseDefNum FROM disease WHERE DiseaseDefNum NOT IN(SELECT DiseaseDefNum FROM diseasedef)")?;
            let n = diseases.len();
            match mode {
                DbmMode::Check => {
                    if n > 0 || verbose {
                        log += &line("Problems with invalid references found: ", n);
                    }
                }
                DbmMode::Fix => {
                    if n > 0 || verbose {
                        log += &line("Problems with invalid references found: ", n);
                    }
                    if n > 0 {
                        let mut def = count(s, "SELECT DiseaseDefNum FROM diseasedef WHERE DiseaseName='UNKNOWN PROBLEM'")?;
                        if def == 0 {
                            let mut d = DiseaseDef { disease_name: "UNKNOWN PROBLEM".into(), ..Default::default() };
                            def = s.db.insert(&mut d)?;
                        }
                        exec(s, &format!("UPDATE disease SET DiseaseDefNum={def} WHERE DiseaseNum IN({})", join(&diseases)))?;
                        log += "All invalid references have been attached to the problem called UNKNOWN PROBLEM.\r\n";
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "MedicationPatWithInvalidMedNum" => match mode {
            DbmMode::Check => {
                let n = count(s, "SELECT COUNT(DISTINCT MedicationNum) FROM medicationpat WHERE (medicationpat.MedicationNum<>0 AND NOT EXISTS(SELECT * FROM medication WHERE medication.MedicationNum=medicationpat.MedicationNum))")?;
                if n > 0 || verbose {
                    log += &line("Medications found where no definition exists for them: ", n);
                }
            }
            DbmMode::Fix => {
                let rows = s.db.rows_text("SELECT MedicationNum,MedDescript,RxCui FROM medicationpat WHERE (medicationpat.MedicationNum<>0 AND NOT EXISTS(SELECT * FROM medication WHERE medication.MedicationNum=medicationpat.MedicationNum)) GROUP BY MedicationNum")?;
                for r in &rows {
                    let num = r[0].as_i64();
                    let mut m = Medication {
                        medication_num: num,
                        generic_num: num,
                        med_name: r[1].as_str(),
                        rx_cui: r[2].as_i64(),
                        notes: "This medication was automatically created via Database Maintenance.".into(),
                        ..Default::default()
                    };
                    s.db.insert_keep_key(&mut m)?;
                }
                if !rows.is_empty() || verbose {
                    log += &line("Medications recreated because no definition existed for them: ", rows.len());
                }
            }
            DbmMode::Breakdown => {}
        },
        "MessageButtonDuplicateButtonIndex" => {
            let q = "SELECT COUNT(*) NumFound,SigButDefNum,ButtonIndex,ComputerName FROM sigbutdef GROUP BY ComputerName,ButtonIndex HAVING COUNT(*) > 1";
            let mut rows = s.db.rows_text(q)?;
            let n: i64 = rows.iter().map(|r| r[0].as_i64() - 1).sum();
            match mode {
                DbmMode::Check => {
                    if n > 0 || verbose {
                        log += &line("Messaging buttons found with invalid button orders: ", n);
                    }
                }
                DbmMode::Fix => {
                    loop {
                        for r in &rows {
                            let comp = r[3].as_str();
                            let idx = count(s, &format!("SELECT MAX(ButtonIndex) FROM sigbutdef WHERE ComputerName='{comp}'"))? + 1;
                            exec(s, &format!("UPDATE sigbutdef SET ButtonIndex={idx} WHERE SigButDefNum={}", r[1].as_i64()))?;
                        }
                        rows = s.db.rows_text(q)?;
                        if rows.is_empty() {
                            break;
                        }
                    }
                    if n > 0 || verbose {
                        log += &line("Messaging buttons with invalid button orders fixed: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ClaimProcTotalPaymentWithInvalidDate" => {
            let rows = s.db.rows_text("SELECT claimproc.ClaimProcNum,claimproc.ProcDate,claim.DateService FROM claimproc,claim WHERE claimproc.ProcNum=0 AND claimproc.ProcDate < '1880-01-01' AND claimproc.ClaimNum=claim.ClaimNum AND claim.DateService > '1880-01-01'")?;
            match mode {
                DbmMode::Check => {
                    if !rows.is_empty() || verbose {
                        log += &line("Total claim payments with invalid date found: ", rows.len());
                    }
                }
                DbmMode::Fix => {
                    if !rows.is_empty() {
                        exec(s, "UPDATE claimproc,claim SET claimproc.ProcDate=claim.DateService WHERE claimproc.ProcNum=0 AND claimproc.ProcDate < '1880-01-01' AND claimproc.ClaimNum=claim.ClaimNum AND claim.DateService > '1880-01-01'")?;
                    }
                    if !rows.is_empty() || verbose {
                        log += &line("Total claim payments with invalid date fixed: ", rows.len());
                        let keys: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
                        // DataRow dates print as DateTime.ToString().
                        let dt = |v: &cd_model::table::Val| net_date_time(date_of(v).and_hms_opt(0, 0, 0).unwrap());
                        dbm_logs(s, name, &keys, DbmLogFKeyType::ClaimProc, DbmLogActionType::Update, |i| format!("Updated ProcDate from {} to {} from ClaimProcTotalPaymentWithInvalidDate.", dt(&rows[i][1]), dt(&rows[i][2])))?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "InsSubInvalidSubscriber" => {
            let subs = longs(s, "SELECT inssub.Subscriber FROM inssub INNER JOIN patient ON patient.PatNum=inssub.Subscriber WHERE patient.PatStatus=4 AND inssub.Subscriber != 0 GROUP BY inssub.Subscriber")?;
            match mode {
                DbmMode::Check => {
                    if !subs.is_empty() || verbose {
                        log += &line("InsSub subscribers that are deleted: ", subs.len());
                    }
                }
                DbmMode::Fix => {
                    let mut keys = vec![];
                    for p in &subs {
                        let Some(old) = s.db.select_one::<Patient>(*p)? else { continue };
                        let mut pat = old.clone();
                        pat.pat_status = PatientStatus::Archived;
                        s.db.update(&pat, &old)?;
                        keys.push((*p, old.pat_status));
                        dbm_log_sec(s, EnumPermType::PatientEdit, *p, "Patient status changed from 'Deleted' to 'Archived' from DBM fix for InsSubInvalidSubscriber.")?;
                    }
                    if !subs.is_empty() || verbose {
                        log += &line("InsSub subscribers status changed: ", subs.len());
                        let nums: Vec<i64> = keys.iter().map(|k| k.0).collect();
                        dbm_logs(s, name, &nums, DbmLogFKeyType::Patient, DbmLogActionType::Update, |i| format!("Updated PatStatus from {} to Archived.", keys[i].1.name()))?;
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PayPlanChargeWithInvalidPayPlanNum" => {
            let n = count(s, "SELECT COUNT(DISTINCT PayPlanNum) FROM (SELECT PayPlanNum FROM payplancharge WHERE PayPlanNum NOT IN(SELECT PayPlanNum FROM payplan) UNION SELECT PayPlanNum FROM creditcard WHERE PayPlanNum>0 AND PayPlanNum NOT IN(SELECT PayPlanNum FROM payplan)) A")?;
            match mode {
                DbmMode::Check => {
                    if n != 0 || verbose {
                        log += &line("PayPlan charges or credit cards with an invalid PayPlanNum found: ", n);
                    }
                }
                DbmMode::Fix => {
                    if n != 0 || verbose {
                        let where_ = "WHERE PayPlanNum NOT IN(SELECT PayPlanNum FROM payplan)";
                        let charges = longs(s, &format!("SELECT PayPlanChargeNum FROM payplancharge {where_}"))?;
                        exec(s, &format!("DELETE FROM payplancharge {where_}"))?;
                        dbm_logs(s, name, &charges, DbmLogFKeyType::PayPlanCharge, DbmLogActionType::Delete, |_| "Deleted paysplancharge from PayPlanChargeWithInvalidPayPlanNum.".into())?;
                        let cards = longs(s, &format!("SELECT CreditCardNum FROM creditcard {where_}"))?;
                        exec(s, &format!("UPDATE creditcard SET PayPlanNum=0 {where_}"))?;
                        dbm_logs(s, name, &cards, DbmLogFKeyType::CreditCard, DbmLogActionType::Update, |_| "Set creditcard.PayPlanNum to 0 from PayPlanChargeWithInvalidPayPlanNum.".into())?;
                        log += &line("PayPlan charges or credit cards with an invalid PayPlanNum fixed: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "PaymentAmtNotMatchPaySplitTotal" | "ProcedurelogMultipleClaimProcForInsSub" => {
            let pay = name == "PaymentAmtNotMatchPaySplitTotal";
            let rows = s.db.rows_text(if pay {
                "SELECT patient.PatNum, patient.LName, patient.FName, payment.PayDate FROM payment INNER JOIN ( SELECT paysplit.PayNum, SUM(paysplit.SplitAmt) totSplitAmt, MIN(paysplit.PatNum) PatNum FROM paysplit GROUP BY paysplit.PayNum ) pstotals ON pstotals.PayNum=payment.PayNum INNER JOIN patient ON patient.PatNum=pstotals.PatNum WHERE payment.PayAmt!=0 AND ROUND(payment.PayAmt,2)!=ROUND(pstotals.totSplitAmt,2) ORDER BY patient.LName, patient.FName, payment.PayDate"
            } else {
                "SELECT patient.PatNum,patient.LName,patient.FName,procedurelog.ProcDate,procedurecode.ProcCode FROM claimproc INNER JOIN procedurelog ON procedurelog.ProcNum=claimproc.ProcNum INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum INNER JOIN patient ON patient.PatNum=claimproc.PatNum WHERE (claimproc.Status=0 OR claimproc.Status=1 OR claimproc.Status=6) AND procedurelog.ProcStatus!=6 AND claimproc.IsOverpay=0 GROUP BY claimproc.ProcNum, claimproc.InsSubNum, claimproc.PlanNum , patient.PatNum, patient.LName, patient.FName, procedurelog.ProcDate, procedurecode.ProcCode HAVING COUNT(*)>1 ORDER BY patient.LName, patient.FName, procedurelog.ProcDate, procedurecode.ProcCode"
            })?;
            if rows.is_empty() && !verbose {
                return Ok(log);
            }
            log = format!("{}: {}", if pay { "Payments with amounts that do not match the total split(s) amounts" } else { "Procedures with multiple claimprocs for the same insurance plan" }, rows.len());
            let manual = "Manual fix needed.  Double click to see a break down.";
            match mode {
                DbmMode::Check | DbmMode::Fix => {
                    if pay {
                        log += "\r\n";
                        if !rows.is_empty() {
                            log += &format!("   {manual}\r\n");
                        }
                    } else if !rows.is_empty() {
                        log += &format!("\r\n   {manual}\r\n");
                    }
                }
                DbmMode::Breakdown => {
                    if !rows.is_empty() {
                        log += ", including:\r\n";
                        for r in &rows {
                            if pay {
                                log += &format!("   {}  {}, {}  {}\r\n", r[0].as_str(), r[1].as_str(), r[2].as_str(), short_date_raw(date_of(&r[3])));
                            } else {
                                log += &format!("   {}-{}, {}  Procedure Date: {}  {}\r\n", r[0].as_str(), r[1].as_str(), r[2].as_str(), short_date_raw(date_of(&r[3])), r[4].as_str());
                            }
                        }
                        log += "   They need to be fixed manually.\r\n";
                    }
                }
            }
        }
        "AutoCodeItemsWithNoAutoCode" => {
            let codes = longs(s, "SELECT DISTINCT AutoCodeNum FROM autocodeitem WHERE NOT EXISTS(SELECT * FROM autocode WHERE autocodeitem.AutoCodeNum=autocode.AutoCodeNum)")?;
            match mode {
                DbmMode::Check => {
                    if !codes.is_empty() || verbose {
                        log += &line("Auto codes missing due to invalid auto code items: ", codes.len());
                    }
                }
                DbmMode::Fix => {
                    for c in &codes {
                        let mut a = AutoCode { auto_code_num: *c, description: "UNKNOWN".into(), ..Default::default() };
                        s.db.insert_keep_key(&mut a)?;
                    }
                    if !codes.is_empty() {
                        signal(s, InvalidType::AutoCodes)?;
                    }
                    if !codes.is_empty() || verbose {
                        dbm_logs(s, name, &codes, DbmLogFKeyType::AutoCode, DbmLogActionType::Insert, |_| "Added a new AutoCode from AutoCodeItemsWithNoAutoCode".into())?;
                        log += &line("Auto codes created due to invalid auto code items: ", codes.len());
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        "ProcedurelogWithInvalidAptNum" => {
            let sql = "SELECT ProcNum FROM procedurelog WHERE ( AptNum !=0 AND AptNum NOT IN (SELECT AptNum FROM appointment) ) OR ( PlannedAptNum !=0 AND ( PlannedAptNum NOT IN(SELECT AptNum FROM appointment) OR PlannedAptNum IN(SELECT AptNum FROM appointment WHERE AptStatus!=6) ) )";
            match mode {
                DbmMode::Check => {
                    let n = longs(s, sql)?.len();
                    if n > 0 || verbose {
                        log += &line("Procedures attached to invalid appointments: ", n);
                    }
                }
                DbmMode::Fix => {
                    let procs = longs(s, sql)?;
                    let mut n = exec(s, "UPDATE procedurelog SET AptNum=0 WHERE AptNum NOT IN(SELECT AptNum FROM appointment) AND AptNum!=0")?;
                    n += exec(s, "UPDATE procedurelog SET PlannedAptNum=0 WHERE PlannedAptNum NOT IN(SELECT AptNum FROM appointment) AND PlannedAptNum!=0")?;
                    let rows = s.db.rows_text("SELECT ProcNum,PlannedAptNum,AptNum FROM procedurelog WHERE PlannedAptNum!=0 AND (PlannedAptNum IN(SELECT AptNum FROM appointment WHERE AptStatus!=6)) ORDER BY ProcNum")?;
                    for r in &rows {
                        let set_apt = if r[2].as_i64() == 0 { format!("AptNum={},", r[1].as_i64()) } else { String::new() };
                        n += exec(s, &format!("UPDATE procedurelog SET {set_apt}PlannedAptNum=0 WHERE ProcNum={}", r[0].as_i64()))?;
                    }
                    if n > 0 || verbose {
                        dbm_logs(s, name, &procs, DbmLogFKeyType::Procedure, DbmLogActionType::Update, |_| "Set AptNum from ProcedurelogWithInvalidAptNum.".into())?;
                        log += &line("Procedures with invalid appointments fixed: ", n);
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        _ => return super::checks4::run(s, name, verbose, mode),
    }
    Ok(log)
}
