//! The largest DatabaseMaintenances methods ported from 24.3 by hand: the insurance plan and subscriber checks and the
//! server options check.
use super::checks::{count, exec, join, longs};
use super::checks2::{date_of, line};
use super::checks4::{clear_fkeys, insert_logs, log as dlog};
use super::DbmMode;
use crate::format::{name_fl, name_lf, short_date_raw};
use crate::{Error, Result, Session};
use cd_model::*;

/// The methods ported here.
pub const BUILT: &[&str] = &["Etrans835MultipleForEtrans", "InsPlanInvalidNum", "InsSubNumMismatchPlanNum", "MySQLServerOptionsValidate"];

/// The inssub table's audit permission (LogSubscriberEdit).
const SUB_PERMS: &str = "155";

/// GlobalVariableH: one server variable and whether it holds an allowed value.
struct GlobalVar {
    name: &'static str,
    value: String,
    valid: bool,
    no_permission: bool,
    version_checked: bool,
    version: String,
    desired: &'static str,
}

impl GlobalVar {
    fn read(s: &mut Session, name: &'static str, desired: &'static str, min_version: Option<&str>) -> Result<GlobalVar> {
        let mut g = GlobalVar { name, value: String::new(), valid: false, no_permission: false, version_checked: false, version: String::new(), desired };
        let t = s.db.rows_text(&format!("SHOW GLOBAL VARIABLES LIKE '{name}'"))?;
        let Some(r) = t.first().filter(|r| r.len() >= 2) else {
            g.no_permission = true;
            return Ok(g);
        };
        g.value = r[1].as_str().to_lowercase().trim().to_string();
        g.valid = g.value.contains(desired) || g.value.trim().is_empty();
        let Some(min) = min_version else { return Ok(g) };
        let t = s.db.rows_text("SHOW GLOBAL VARIABLES LIKE 'version'")?;
        let Some(r) = t.first().filter(|r| r.len() >= 2) else {
            g.no_permission = true;
            return Ok(g);
        };
        g.version = r[1].as_str().trim().to_string();
        g.valid = g.valid || !meets_min(&g.version, min);
        g.version_checked = true;
        Ok(g)
    }

    fn message(&self) -> String {
        let mut m = String::new();
        if self.version_checked && !self.valid {
            m += &format!("For your DBMS version ({}), ", self.version);
        }
        m += &format!("The MySQL server variable '{}' ", self.name);
        if !self.valid {
            m += &format!("should be blank or '{}', but ", self.desired);
        }
        let v = if self.value.trim().is_empty() { "blank".to_string() } else { self.value.clone() };
        m + &format!("is currently set to '{v}'.\r\n")
    }
}

/// CurVerMeetsMinReq: compares dotted versions segment by segment (digits only).
fn meets_min(version: &str, min: &str) -> bool {
    let a: Vec<&str> = version.split('.').collect();
    let b: Vec<&str> = min.split('.').collect();
    for i in 0..a.len().min(b.len()) {
        let d: String = a[i].chars().filter(|c| c.is_ascii_digit()).collect();
        let (x, y) = (d.parse::<i64>().unwrap_or(0), b[i].parse::<i64>().unwrap_or(0));
        if x > y {
            return true;
        }
        if x < y {
            return false;
        }
    }
    true
}

/// Patients.GetLimForPats with GetNameLF (PatNum, name).
fn lim_names(s: &mut Session, pats: &[i64]) -> Result<Vec<(i64, String)>> {
    if pats.is_empty() {
        return Ok(vec![]);
    }
    Ok(s.db.rows_text(&format!("SELECT PatNum,LName,FName,MiddleI,Preferred FROM patient WHERE PatNum IN ({})", join(pats)))?.iter().map(|r| (r[0].as_i64(), name_lf(&r[1].as_str(), &r[2].as_str(), &r[4].as_str(), &r[3].as_str()))).collect())
}

fn union_push(list: &mut Vec<i64>, items: impl IntoIterator<Item = i64>) {
    for i in items {
        if !list.contains(&i) {
            list.push(i);
        }
    }
}

impl Session {
    /// The "UNKNOWN CARRIER" Carriers.GetByNameAndPhone(..., true): its signal when it was added.
    fn dbm_unknown_carrier(&mut self) -> Result<i64> {
        let before = count(self, "SELECT COUNT(*) FROM carrier WHERE CarrierName='UNKNOWN CARRIER' AND Phone=''")?;
        let c = self.carrier_by_name_and_phone("UNKNOWN CARRIER", "")?.carrier_num;
        if before == 0 {
            super::checks::signal(self, InvalidType::Carriers)?;
        }
        Ok(c)
    }

    /// InsPlans.Insert for a hidden plan on the unknown carrier (its NEW edit log and verify row).
    fn dbm_hidden_plan(&mut self, carrier: i64) -> Result<i64> {
        let mut plan = InsPlan { is_hidden: true, carrier_num: carrier, sec_user_num_entry: self.user.user_num, has_ppo_subst_writeoffs: true, is_blue_book_enabled: true, ..Default::default() };
        self.db.insert(&mut plan)?;
        let descript = format!("{} - {}", plan.group_num, plan.group_name);
        self.ins_edit_log_pub("PlanNum", "NEW", &plan.plan_num.to_string(), InsEditLogType::InsPlan, plan.plan_num, 0, &descript)?;
        self.dbm_verify_upsert(plan.plan_num)?;
        Ok(plan.plan_num)
    }

    fn dbm_verify_upsert(&mut self, plan_num: i64) -> Result<()> {
        if self.db.select::<InsVerify>("WHERE FKey = ? AND VerifyType = ?", (plan_num, VerifyTypes::InsuranceBenefit.0))?.is_empty() {
            self.db.insert(&mut InsVerify { verify_type: VerifyTypes::InsuranceBenefit, f_key: plan_num, ..Default::default() })?;
        }
        Ok(())
    }

    /// InsSubs.Insert(sub, true): an "unknown" subscription with a given key, and its NEW edit log.
    fn dbm_sub_keep_key(&mut self, ins_sub_num: i64, plan_num: i64, subscriber: i64) -> Result<()> {
        let mut sub = InsSub { ins_sub_num, plan_num, subscriber, subscriber_id: "unknown".into(), sec_user_num_entry: self.user.user_num, ..Default::default() };
        self.db.insert_keep_key(&mut sub)?;
        self.db.insert(&mut InsEditPatLog { field_name: "InsSubNum".into(), user_num: self.user.user_num, old_value: "NEW".into(), new_value: ins_sub_num.to_string(), log_type: InsEditPatLogType::Subscriber, f_key: ins_sub_num, ..Default::default() })?;
        Ok(())
    }
}

pub fn run(s: &mut Session, name: &str, verbose: bool, mode: DbmMode) -> Result<String> {
    let mut log = String::new();
    match name {
        "MySQLServerOptionsValidate" => {
            if s.db.pref("DatabaseGlobalVariablesDontSet")?.as_deref() == Some("1") {
                return Ok(log);
            }
            let vars = vec![
                GlobalVar::read(s, "sql_mode", "no_auto_create_user", None)?,
                GlobalVar::read(s, "myisam_recover_options", "off", None)?,
                GlobalVar::read(s, "slave_skip_errors", "off", None)?,
                GlobalVar::read(s, "optimizer_switch", "split_materialized=off", Some("10.5.9"))?,
            ];
            if vars.iter().any(|v| v.no_permission) {
                return Ok("Unable to access MySQL server global variables to validate server options, probably due to permissions.\r\n".into());
            }
            if vars.iter().all(|v| v.valid) {
                if verbose {
                    log += "Done.  No maintenance needed.\r\n\r\n";
                    for v in &vars {
                        log += &v.message();
                    }
                }
                return Ok(log);
            }
            // 24.3 links to its vendor's web manual page (myini.html) here; the link is left out.
            let warning = "There are some global MySQL variables that are not set correctly. A manual fix is required to prevent data loss. For more information please check the web manual ";
            match mode {
                DbmMode::Breakdown => {
                    for v in vars.iter().filter(|v| !v.valid) {
                        log += &v.message();
                    }
                }
                DbmMode::Check | DbmMode::Fix => log += &format!("{warning}Double click to see a break down.\r\n"),
            }
        }
        "InsPlanInvalidNum" => match mode {
            DbmMode::Check => {
                for (sql, label) in [
                    ("SELECT COUNT(*) FROM appointment WHERE appointment.InsPlan1 != 0 AND NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=appointment.InsPlan1)", "Invalid appointment InsPlan1 values: "),
                    ("SELECT COUNT(*) FROM appointment WHERE appointment.InsPlan2 != 0 AND NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=appointment.InsPlan2)", "Invalid appointment InsPlan2 values: "),
                    ("SELECT COUNT(*) FROM benefit WHERE PlanNum !=0 AND NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=benefit.PlanNum)", "Invalid benefit PlanNums: "),
                    ("SELECT COUNT(*) FROM inssub WHERE NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=inssub.PlanNum)", "Invalid inssub PlanNums: "),
                ] {
                    let n = count(s, sql)?;
                    if n > 0 || verbose {
                        log += &line(label, n);
                    }
                }
            }
            DbmMode::Breakdown => {
                let a1 = s.db.rows_text("SELECT PatNum, AptNum, InsPlan1 FROM appointment WHERE appointment.InsPlan1 != 0 AND NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=appointment.InsPlan1)")?;
                let a2 = s.db.rows_text("SELECT PatNum, AptNum, InsPlan2 FROM appointment WHERE appointment.InsPlan2 != 0 AND NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=appointment.InsPlan2)")?;
                let bens = s.db.rows_text("SELECT BenefitNum, PlanNum FROM benefit WHERE PlanNum !=0 AND NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=benefit.PlanNum)")?;
                let subs = s.db.rows_text("SELECT Subscriber, InsSubNum, PlanNum FROM inssub WHERE NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=inssub.PlanNum)")?;
                let mut pats = vec![];
                union_push(&mut pats, a1.iter().map(|r| r[0].as_i64()));
                union_push(&mut pats, a2.iter().map(|r| r[0].as_i64()));
                union_push(&mut pats, subs.iter().map(|r| r[0].as_i64()));
                let lims = lim_names(s, &pats)?;
                let n = a1.len() + a2.len() + subs.len() + bens.len();
                if n > 0 || verbose {
                    log += &format!("Invalid PlanNum references found : {n}\r\nPatients Affected : {}{}\r\n", pats.len(), if bens.is_empty() { "" } else { "+" });
                    for (p, nm) in &lims {
                        let mut li = format!("   Patient with invalid PlanNums:{nm} (PatNum:{p})\r\n");
                        for r in a1.iter().filter(|r| r[0].as_i64() == *p) {
                            li += &format!("    AptNum:{} InsPlan1:{}\r\n", r[1].as_i64(), r[2].as_i64());
                        }
                        for r in a2.iter().filter(|r| r[0].as_i64() == *p) {
                            li += &format!("    AptNum:{} InsPlan2:{}\r\n", r[1].as_i64(), r[2].as_i64());
                        }
                        for r in subs.iter().filter(|r| r[0].as_i64() == *p) {
                            li += &format!("    InsSubNum:{} PlanNum:{}\r\n", r[1].as_i64(), r[2].as_i64());
                        }
                        log += &(li + "\r\n");
                    }
                    let mut plans = vec![];
                    union_push(&mut plans, bens.iter().map(|r| r[1].as_i64()));
                    for p in &plans {
                        let b: Vec<String> = bens.iter().filter(|r| r[1].as_i64() == *p).map(|r| r[0].as_i64().to_string()).collect();
                        log += &format!("   Invalid plan with attached benefits: PlanNum:{p}\r\n    BenefitNums:{}\r\n\r\n", b.join(", "));
                    }
                }
            }
            DbmMode::Fix => {
                let mut logs = vec![];
                for (col, label) in [("InsPlan1", "Invalid appointment InsPlan1 values fixed: "), ("InsPlan2", "Invalid appointment InsPlan2 values fixed: ")] {
                    let w = format!("WHERE {col} != 0 AND NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=appointment.{col})");
                    let apts: Vec<Appointment> = s.db.query_text(&format!("SELECT * FROM appointment {w}"))?;
                    let n = exec(s, &format!("UPDATE appointment SET {col}=0 {w}"))?;
                    for a in &apts {
                        let old = if col == "InsPlan1" { a.ins_plan1 } else { a.ins_plan2 };
                        logs.push(dlog(a.apt_num, DbmLogFKeyType::Appointment, DbmLogActionType::Update, format!("Updated {col} from {old} to 0 from InsPlanInvalidNum.")));
                    }
                    if n > 0 || verbose {
                        log += &line(label, n);
                    }
                }
                let w = "WHERE PlanNum !=0 AND NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=benefit.PlanNum)";
                let bens = longs(s, &format!("SELECT BenefitNum FROM benefit {w}"))?;
                let n = exec(s, &format!("DELETE FROM benefit {w}"))?;
                logs.extend(bens.iter().map(|k| dlog(*k, DbmLogFKeyType::Benefit, DbmLogActionType::Delete, "Deleted benefit from InsPlanInvalidNum.")));
                if n > 0 || verbose {
                    log += &line("Invalid benefit PlanNums fixed: ", n);
                }
                let mut fixed = 0;
                for sub in longs(s, "SELECT InsSubNum FROM inssub WHERE PlanNum=0 ")? {
                    let used = count(s, &format!("SELECT COUNT(*) FROM claim WHERE InsSubNum={sub}"))?
                        + count(s, &format!("SELECT COUNT(*) FROM claimproc WHERE InsSubNum={sub} AND (ClaimNum<>0 OR (Status<>6 AND Status<>3))"))?
                        + count(s, &format!("SELECT COUNT(*) FROM etrans WHERE InsSubNum={sub}"))?
                        + count(s, &format!("SELECT COUNT(*) FROM payplan WHERE InsSubNum={sub}"))?;
                    if used == 0 {
                        let w = format!("WHERE InsSubNum={sub} AND ClaimNum=0 AND (Status=6 OR Status=3)");
                        let cps = longs(s, &format!("SELECT ClaimProcNum FROM claimproc {w}"))?;
                        exec(s, &format!("DELETE FROM claimproc {w}"))?;
                        logs.extend(cps.iter().map(|k| dlog(*k, DbmLogFKeyType::ClaimProc, DbmLogActionType::Delete, "Deleted claimproc from InsPlanInvalidNum.")));
                        for (num, _) in clear_fkeys(s, &[sub], SUB_PERMS)? {
                            logs.push(dlog(num, DbmLogFKeyType::Securitylog, DbmLogActionType::Update, "Updated securitylog by setting FKey to 0 from InsPlanInvalidNum."));
                        }
                        let had = longs(s, &format!("SELECT InsSubNum FROM inssub WHERE InsSubNum={sub}"))?;
                        exec(s, &format!("DELETE FROM inssub WHERE InsSubNum={sub}"))?;
                        logs.extend(had.iter().map(|k| dlog(*k, DbmLogFKeyType::InsSub, DbmLogActionType::Delete, "Deleted inssub from InsPlanInvalidNum.")));
                        let pps = longs(s, &format!("SELECT PatPlanNum FROM patplan WHERE InsSubNum={sub}"))?;
                        exec(s, &format!("DELETE FROM patplan WHERE InsSubNum={sub}"))?;
                        logs.extend(pps.iter().map(|k| dlog(*k, DbmLogFKeyType::PatPlan, DbmLogActionType::Delete, "Deleted patplan from InsPlanInvalidNum.")));
                        fixed += 1;
                    }
                }
                for r in s.db.rows_text("SELECT InsSubNum,PlanNum FROM inssub WHERE NOT EXISTS(SELECT * FROM insplan WHERE insplan.PlanNum=inssub.PlanNum)")? {
                    let (sub, plan) = (r[0].as_i64(), r[1].as_i64());
                    let used = count(s, &format!("SELECT COUNT(*) FROM claim WHERE InsSubNum={sub}"))?
                        + count(s, &format!("SELECT COUNT(*) FROM claimproc WHERE InsSubNum={sub} AND Status NOT IN (6,3)"))?
                        + count(s, &format!("SELECT COUNT(*) FROM etrans WHERE InsSubNum={sub}"))?
                        + count(s, &format!("SELECT COUNT(*) FROM patplan WHERE InsSubNum={sub}"))?
                        + count(s, &format!("SELECT COUNT(*) FROM payplan WHERE InsSubNum={sub}"))?
                        + count(s, &format!("SELECT COUNT(*) FROM benefit WHERE PlanNum={plan}"))?
                        + count(s, &format!("SELECT COUNT(*) FROM claim WHERE PlanNum={plan}"))?
                        + count(s, &format!("SELECT COUNT(*) FROM claimproc WHERE PlanNum={plan} AND Status NOT IN (6,3)"))?;
                    if used == 0 {
                        for (num, _) in clear_fkeys(s, &[sub], SUB_PERMS)? {
                            logs.push(dlog(num, DbmLogFKeyType::Securitylog, DbmLogActionType::Update, "Updated securitylog by setting FKey to 0 from InsPlanInvalidNum."));
                        }
                        let had = longs(s, &format!("SELECT InsSubNum FROM inssub WHERE InsSubNum={sub}"))?;
                        exec(s, &format!("DELETE FROM inssub WHERE InsSubNum={sub}"))?;
                        exec(s, &format!("DELETE FROM claimproc WHERE PlanNum={plan} AND Status IN (6,3)"))?;
                        exec(s, &format!("DELETE FROM claimproc WHERE InsSubNum={sub} AND Status IN (6,3)"))?;
                        logs.extend(had.iter().map(|k| dlog(*k, DbmLogFKeyType::InsSub, DbmLogActionType::Delete, "Deleted inssub from InsPlanInvalidNum.")));
                    } else {
                        let carrier = s.dbm_unknown_carrier()?;
                        let new_plan = s.dbm_hidden_plan(carrier)?;
                        logs.push(dlog(new_plan, DbmLogFKeyType::InsPlan, DbmLogActionType::Insert, "Inserted a new insplan from InsPlanInvalidNum"));
                        let had = s.db.rows_text(&format!("SELECT InsSubNum,PlanNum FROM inssub WHERE InsSubNum={sub}"))?;
                        exec(s, &format!("UPDATE inssub SET PlanNum={new_plan} WHERE InsSubNum={sub}"))?;
                        for h in &had {
                            logs.push(dlog(h[0].as_i64(), DbmLogFKeyType::InsSub, DbmLogActionType::Update, format!("Updated PlanNum from {} to {new_plan} InsPlanInvalidNum.", h[1].as_i64())));
                        }
                    }
                    fixed += 1;
                }
                if fixed > 0 || verbose {
                    insert_logs(s, name, &logs)?;
                    log += &line("Invalid inssub PlanNums fixed: ", fixed);
                }
            }
        },
        "InsSubNumMismatchPlanNum" => match mode {
            DbmMode::Check => {
                let mut has = false;
                for (sql, label) in [
                    ("SELECT COUNT(*) FROM claim WHERE PlanNum NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum) ", "Mismatched claim InsSubNum/PlanNum values"),
                    ("SELECT COUNT(*) FROM claim WHERE PlanNum2 != 0 AND PlanNum2 NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum2)", "Mismatched claim InsSubNum2/PlanNum2 values"),
                    ("SELECT COUNT(*) FROM claimproc WHERE PlanNum NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claimproc.InsSubNum)", "Mismatched claimproc InsSubNum/PlanNum values"),
                    ("SELECT COUNT(*) FROM etrans WHERE PlanNum!=0 AND InsSubNum!=0 AND PlanNum NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=etrans.InsSubNum)", "Mismatched etrans InsSubNum/PlanNum values"),
                    ("SELECT COUNT(*) FROM payplan WHERE EXISTS (SELECT PlanNum FROM inssub WHERE inssub.InsSubNum=payplan.InsSubNum AND inssub.PlanNum!=payplan.PlanNum)", "Mismatched payplan InsSubNum/PlanNum values"),
                ] {
                    let n = count(s, sql)?;
                    if n > 0 || verbose {
                        log += &format!("{label}: {n}\r\n");
                        has |= n > 0;
                    }
                }
                if has {
                    log += "   Run Fix or double click to see a break down.";
                }
            }
            DbmMode::Breakdown => {
                let c1 = s.db.rows_text("SELECT claim.PatNum,claim.PlanNum,claim.ClaimNum,claim.DateService FROM claim WHERE PlanNum NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum) ")?;
                let c2 = s.db.rows_text("SELECT claim.PatNum,claim.PlanNum2,claim.ClaimNum,claim.DateService FROM claim WHERE PlanNum2 != 0 AND PlanNum2 NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum2)")?;
                let cps = s.db.rows_text("SELECT claimproc.PatNum,claimproc.ClaimProcNum,claimproc.InsSubNum,claimproc.ProcNum,claimproc.ClaimNum FROM claimproc WHERE PlanNum NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claimproc.InsSubNum)")?;
                let ets = s.db.rows_text("SELECT etrans.PatNum,etrans.PlanNum,etrans.EtransNum,etrans.DateTimeTrans FROM etrans WHERE PlanNum!=0 AND InsSubNum!=0 AND PlanNum NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=etrans.InsSubNum)")?;
                let pps = s.db.rows_text("SELECT payplan.PatNum,payplan.PlanNum,payplan.PayPlanNum FROM payplan WHERE EXISTS (SELECT PlanNum FROM inssub WHERE inssub.InsSubNum=payplan.InsSubNum AND inssub.PlanNum!=payplan.PlanNum)")?;
                let mut pats = vec![];
                for t in [&c1, &c2, &cps, &ets, &pps] {
                    union_push(&mut pats, t.iter().map(|r| r[0].as_i64()));
                }
                let lims = lim_names(s, &pats)?;
                let n = c1.len() + c2.len() + cps.len() + ets.len() + pps.len();
                if n > 0 || verbose {
                    log += &format!("Mismatched InsSubNum/PlanNum values: {n}\r\nPatients affected: {}\r\n", pats.len());
                    for (p, nm) in &lims {
                        let mut li = format!("   Patient with associated invalid PlanNums:{nm} (PatNum:{p})\r\n");
                        for r in c1.iter().filter(|r| r[0].as_i64() == *p) {
                            li += &format!("    ClaimNum:{} PlanNum:{} DateService:{}\r\n", r[2].as_i64(), r[1].as_i64(), short_date_raw(date_of(&r[3])));
                        }
                        for r in c2.iter().filter(|r| r[0].as_i64() == *p) {
                            li += &format!("    ClaimNum:{} PlanNum2:{} DateService:{}\r\n", r[2].as_i64(), r[1].as_i64(), short_date_raw(date_of(&r[3])));
                        }
                        for r in cps.iter().filter(|r| r[0].as_i64() == *p) {
                            li += &format!("    ClaimProcNum:{} InsSubNum:{} ClaimNum:{} ProcNum:{}\r\n", r[1].as_i64(), r[2].as_i64(), r[4].as_i64(), r[3].as_i64());
                        }
                        for r in ets.iter().filter(|r| r[0].as_i64() == *p) {
                            li += &format!("    EtransNum:{} PlanNum:{} DateTimeTrans:{}\r\n", r[2].as_i64(), r[1].as_i64(), short_date_raw(date_of(&r[3])));
                        }
                        for r in pps.iter().filter(|r| r[0].as_i64() == *p) {
                            li += &format!("    PayPlanNum:{} PlanNum:{}\r\n", r[2].as_i64(), r[1].as_i64());
                        }
                        log += &(li + "\r\n");
                    }
                }
            }
            DbmMode::Fix => {
                let mut logs = vec![];
                // claim.PlanNum (1/4) mismatch.
                let w = "WHERE PlanNum != (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum)";
                let claims = longs(s, &format!("SELECT ClaimNum FROM claim {w}"))?;
                let n = exec(s, &format!("UPDATE claim SET PlanNum=(SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum) {w}"))?;
                logs.extend(claims.iter().map(|k| dlog(*k, DbmLogFKeyType::Claim, DbmLogActionType::Update, "Updated PlanNum from InsSubNumMismatchPlanNum.")));
                if n > 0 || verbose {
                    log += &format!("Mismatched claim InsSubNum/PlanNum fixed: {n}\r\n");
                }
                // (2/4) PlanNum zero, invalid InsSubNum.
                let claims = longs(s, "SELECT claim.ClaimNum FROM claim WHERE PlanNum=0 AND ClaimStatus IN ('PreAuth','W','U','H','I') AND NOT EXISTS(SELECT * FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum)")?;
                if !claims.is_empty() {
                    for (num, _) in clear_fkeys(s, &claims, "95")? {
                        logs.push(dlog(num, DbmLogFKeyType::Securitylog, DbmLogActionType::Update, "Set FKey to 0 from InsSubNumMismatchPlanNum."));
                    }
                }
                let w = "WHERE PlanNum=0 AND ClaimStatus IN('PreAuth','W','U','H','I') AND NOT EXISTS(SELECT * FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum)";
                let claims = longs(s, &format!("SELECT ClaimNum FROM claim {w}"))?;
                let n = exec(s, &format!("DELETE FROM claim {w}"))?;
                logs.extend(claims.iter().map(|k| dlog(*k, DbmLogFKeyType::Claim, DbmLogActionType::Delete, "Claim deleted with invalid InsSubNum and PlanNum=0 .")));
                if n > 0 || verbose {
                    log += &format!("Claims deleted with invalid InsSubNum and PlanNum=0: {n}\r\n");
                }
                // (3/4) PlanNum invalid and InsSubNum invalid.
                let rows = s.db.rows_text("SELECT claim.PatNum,claim.PlanNum,claim.InsSubNum FROM claim WHERE PlanNum NOT IN (SELECT insplan.PlanNum FROM insplan) AND InsSubNum NOT IN (SELECT inssub.InsSubNum FROM inssub) ")?;
                if !rows.is_empty() {
                    log += "List of patients who will need insurance information reentered:\r\n";
                }
                for r in &rows {
                    let (pat, plan, sub) = (r[0].as_i64(), r[1].as_i64(), r[2].as_i64());
                    if count(s, &format!("SELECT COUNT(*) FROM insplan WHERE PlanNum={plan}"))? == 0 {
                        let carrier = s.dbm_unknown_carrier()?;
                        let mut p = InsPlan { plan_num: plan, is_hidden: true, carrier_num: carrier, sec_user_num_entry: s.user.user_num, has_ppo_subst_writeoffs: true, is_blue_book_enabled: true, ..Default::default() };
                        s.db.insert_keep_key(&mut p)?;
                        s.dbm_verify_upsert(plan)?;
                        logs.push(dlog(plan, DbmLogFKeyType::InsPlan, DbmLogActionType::Insert, "Inserted new insplan from InsSubNumMismatchPlanNum."));
                    }
                    if count(s, &format!("SELECT COUNT(*) FROM inssub WHERE InsSubNum={sub}"))? == 0 {
                        s.dbm_sub_keep_key(sub, plan, pat)?;
                        logs.push(dlog(sub, DbmLogFKeyType::InsSub, DbmLogActionType::Insert, "Inserted new inssub from InsSubNumMismatchPlanNum."));
                    }
                    let p = s.db.rows_text(&format!("SELECT PatNum,LName,FName,MiddleI,Preferred FROM patient WHERE PatNum={pat}"))?;
                    let Some(p) = p.first() else { return Err(Error("Object reference not set to an instance of an object.".into())) };
                    log += &format!("PatNum: {} - {}\r\n", p[0].as_i64(), name_fl(&p[1].as_str(), &p[2].as_str(), &p[4].as_str(), &p[3].as_str()));
                }
                if !rows.is_empty() || verbose {
                    log += &line("Claims with invalid PlanNums and invalid InsSubNums fixed: ", rows.len());
                }
                // (4/4) PlanNum valid, InsSubNum invalid; then the same for claimprocs.
                for (sql, label) in [
                    ("SELECT PatNum,PlanNum,InsSubNum FROM claim WHERE PlanNum IN (SELECT insplan.PlanNum FROM insplan) AND InsSubNum NOT IN (SELECT inssub.InsSubNum FROM inssub) GROUP BY InsSubNum", "Claims with invalid InsSubNums and invalid PlanNums fixed: "),
                    ("", ""),
                ] {
                    if sql.is_empty() {
                        break;
                    }
                    let rows = s.db.rows_text(sql)?;
                    for r in &rows {
                        s.dbm_sub_keep_key(r[2].as_i64(), r[1].as_i64(), r[0].as_i64())?;
                        logs.push(dlog(r[2].as_i64(), DbmLogFKeyType::InsSub, DbmLogActionType::Insert, "Inserted new inssub from InsSubNumMismatchPlanNum."));
                    }
                    if !rows.is_empty() || verbose {
                        log += &line(label, rows.len());
                    }
                }
                // Claim PlanNum2.
                let w = "WHERE PlanNum2 != 0 AND PlanNum2 NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum2)";
                let claims = longs(s, &format!("SELECT ClaimNum FROM claim {w}"))?;
                let n = exec(s, &format!("UPDATE claim SET PlanNum2=(SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claim.InsSubNum2) {w}"))?;
                logs.extend(claims.iter().map(|k| dlog(*k, DbmLogFKeyType::Claim, DbmLogActionType::Update, "Updated PlanNum2 from InsSubNumMismatchPlanNum.")));
                if n > 0 || verbose {
                    log += &line("Mismatched claim InsSubNum2/PlanNum2 fixed: ", n);
                }
                // ClaimProcs.
                let rows = s.db.rows_text("SELECT PatNum,PlanNum,InsSubNum FROM claimproc WHERE PlanNum IN (SELECT insplan.PlanNum FROM insplan) AND InsSubNum NOT IN (SELECT inssub.InsSubNum FROM inssub) GROUP BY InsSubNum")?;
                for r in &rows {
                    s.dbm_sub_keep_key(r[2].as_i64(), r[1].as_i64(), r[0].as_i64())?;
                    logs.push(dlog(r[2].as_i64(), DbmLogFKeyType::InsSub, DbmLogActionType::Insert, "Inserted new inssub from InsSubNumMismatchPlanNum."));
                }
                if !rows.is_empty() || verbose {
                    log += &line("Claims with valid PlanNums and invalid InsSubNums fixed: ", rows.len());
                }
                let w = "WHERE PlanNum != (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claimproc.InsSubNum)";
                let cps = longs(s, &format!("SELECT ClaimProcNum FROM claimproc {w}"))?;
                let n = exec(s, &format!("UPDATE claimproc SET PlanNum=(SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=claimproc.InsSubNum) {w}"))?;
                logs.extend(cps.iter().map(|k| dlog(*k, DbmLogFKeyType::ClaimProc, DbmLogActionType::Update, "Updated PlanNum from InsSubNumMismatchPlanNum.")));
                if n > 0 || verbose {
                    log += &line("Mismatched claimproc InsSubNum/PlanNum fixed: ", n);
                }
                let w = "WHERE PlanNum=0 AND NOT EXISTS(SELECT * FROM inssub WHERE inssub.InsSubNum=claimproc.InsSubNum) AND InsPayAmt=0 AND WriteOff=0 AND Status IN (6,2)";
                let cps = longs(s, &format!("SELECT ClaimProcNum FROM claimproc {w}"))?;
                let n = exec(s, &format!("DELETE FROM claimproc {w}"))?;
                logs.extend(cps.iter().map(|k| dlog(*k, DbmLogFKeyType::ClaimProc, DbmLogActionType::Delete, "Deleted claimproc from InsSubNumMismatchPlanNum.")));
                if n > 0 || verbose {
                    log += &line("Claimprocs deleted with invalid InsSubNum and PlanNum=0: ", n);
                }
                // Etrans and payment plans.
                for (t, key, ft, w, set, label) in [
                    ("etrans", "EtransNum", DbmLogFKeyType::Etrans, "WHERE PlanNum!=0 AND InsSubNum!=0 AND PlanNum NOT IN (SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=etrans.InsSubNum)", "(SELECT inssub.PlanNum FROM inssub WHERE inssub.InsSubNum=etrans.InsSubNum)", "Mismatched etrans InsSubNum/PlanNum fixed: "),
                    ("payplan", "PayPlanNum", DbmLogFKeyType::PayPlan, "WHERE EXISTS (SELECT PlanNum FROM inssub WHERE inssub.InsSubNum=payplan.InsSubNum AND inssub.PlanNum!=payplan.PlanNum)", "(SELECT PlanNum FROM inssub WHERE inssub.InsSubNum=payplan.InsSubNum)", "Mismatched payplan InsSubNum/PlanNum fixed: "),
                ] {
                    let keys = longs(s, &format!("SELECT {key} FROM {t} {w}"))?;
                    let n = exec(s, &format!("UPDATE {t} SET PlanNum={set} {w}"))?;
                    logs.extend(keys.iter().map(|k| dlog(*k, ft, DbmLogActionType::Update, "Updated PlanNum from InsSubNumMismatchPlanNum.")));
                    if n > 0 || verbose {
                        log += &line(label, n);
                    }
                }
                insert_logs(s, name, &logs)?;
            }
        },
        "Etrans835MultipleForEtrans" => {
            let list: Vec<Etrans> = s.db.query_text("SELECT * FROM etrans WHERE etrans.EtransNum IN (SELECT etrans835.EtransNum FROM etrans835 GROUP BY etrans835.EtransNum HAVING Count(*) > 1)")?;
            match mode {
                DbmMode::Check => {
                    if !list.is_empty() || verbose {
                        log = format!("Etrans with multiple Etrans835s: {}\r\n", list.len());
                    }
                }
                DbmMode::Fix => {
                    if !list.is_empty() || verbose {
                        let mut deleted = 0;
                        for e in &list {
                            let text = s.etrans_message(e.etrans_message_text_num)?;
                            let x = crate::x835::X12::parse(&text).map_err(Error)?;
                            let era = s.era_load(&x, &e.tran_set_id835, e, None)?;
                            let mut names: Vec<String> = vec![];
                            for c in &era.claims {
                                let n = c.patient_name.to_string();
                                if !names.contains(&n) {
                                    names.push(n);
                                }
                            }
                            let mut pat = names.first().cloned().unwrap_or_default();
                            if names.len() > 1 {
                                pat = format!("({})", names.len());
                            }
                            let ins_paid: f64 = era.ins_paid.try_into().unwrap_or(0.0);
                            let mut rows = s.db.select::<Etrans835>("WHERE EtransNum = ?", (e.etrans_num,))?;
                            // The last matching row is kept.
                            if let Some(j) = rows.iter().rposition(|r| r.payer_name == era.payer_name && r.trans_ref_num == era.trans_ref_num && r.ins_paid == ins_paid && r.control_id == era.control_id && r.payment_method_code == era.payment_method_code && r.patient_name == pat) {
                                rows.remove(j);
                            }
                            let nums: Vec<i64> = rows.iter().map(|r| r.etrans835_num).collect();
                            if !nums.is_empty() {
                                exec(s, &format!("DELETE FROM etrans835 WHERE Etrans835Num IN ({})", join(&nums)))?;
                            }
                            deleted += nums.len();
                        }
                        log = format!("Invalid Etrans835s deleted: {deleted}\r\n");
                    }
                }
                DbmMode::Breakdown => {}
            }
        }
        _ => return Ok(super::NOT_BUILT.into()),
    }
    Ok(log)
}
