//! The insurance Blue Book, as 24.3 runs it (InsBlueBooks, InsBlueBookRules, InsBlueBookLogs, BlueBookEstimateData,
//! FormInsBlueBookRules and FormInsBlueBookRuleEdit).
//!
//! 24.3 keeps a row per procedure of each received primary or secondary claim on a category percentage plan with "Use
//! Blue Book" (insbluebook), whatever the office's setting, every time such a claim is saved. With Setup > Family /
//! Insurance > Insurance Blue Book set to Blue Book, the primary plan's allowed amount in estimates comes from those rows
//! through an ordered list of rules (insbluebookrule), and every changed estimate gets a log row (insbluebooklog).
use crate::estimates::InsData;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Months, NaiveDate};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// AllowedFeeSchedsAutomate's choices, in 24.3's order (the setting's value is the index).
pub const FEATURE_CHOICES: [&str; 3] = ["None", "Legacy Blue Book (Ver. 20.2 and earlier)", "Blue Book"];
/// InsBlueBookAllowedFeeMethod's choices, in 24.3's order.
pub const METHOD_CHOICES: [&str; 3] = ["Median", "Average", "Most Recent"];
/// InsBlueBookRuleLimitType's choices (descriptions), in 24.3's order.
pub const LIMIT_TYPES: [&str; 5] = ["None", "Years", "Months", "Weeks", "Days"];

/// InsBlueBookRuleType's descriptions.
pub fn rule_type_description(t: InsBlueBookRuleType) -> &'static str {
    match t.0 {
        0 => "Insurance Plan",
        1 => "Group Number",
        2 => "Insurance Carrier",
        3 => "Insurance Carrier Group",
        4 => "Manual Blue Book Fee Schedule",
        5 => "UCR Fee",
        _ => "",
    }
}

/// InsBlueBookRules.IsDateLimitedType: the four rules that read received claims.
pub fn is_date_limited(r: &InsBlueBookRule) -> bool {
    (0..=3).contains(&r.rule_type.0)
}

/// The InsBlueBookRuleLimitType enum's own names (LimitType.ToString() in the grid).
fn limit_type_name(t: i64) -> &'static str {
    LIMIT_TYPES.get(t as usize).copied().unwrap_or("")
}

/// Setup > Family / Insurance > Insurance Blue Book (FormInsBlueBookRules).
#[derive(Clone)]
pub struct RulesWindow {
    /// The rules as loaded, by ItemOrder (the comparison for saving).
    pub old: Vec<InsBlueBookRule>,
    /// The grid's rules, in the grid's order (Up/Down swap them).
    pub rules: Vec<InsBlueBookRule>,
    pub ucr_percent: String,
    pub anon_share: bool,
    pub use_plan_num: bool,
    pub method: usize,
    pub feature: usize,
    /// The share setting as loaded (InsBlueBookAnonShareEnable: 0 Off, 1 OffNoPrompt, 2 On).
    pub anon_pref: i64,
}

impl RulesWindow {
    /// The grid's rows (RuleType, Matching, LimitType, LimitValue), as FillRuleGridRow writes them.
    pub fn rows(&self) -> Vec<[String; 4]> {
        self.rules
            .iter()
            .map(|r| {
                let (a, b) = if is_date_limited(r) {
                    let a = if !self.use_plan_num && r.rule_type == InsBlueBookRuleType::InsurancePlan { "Disabled" } else { "*Allowed fees from received claims" };
                    (a.to_string(), rule_type_description(r.rule_type).to_string())
                } else if r.rule_type == InsBlueBookRuleType::ManualBlueBookSchedule {
                    ("Manual blue book fee schedule".into(), "Insurance Plan".into())
                } else {
                    ("UCR fee".into(), "All".into())
                };
                [a, b, limit_type_name(r.limit_type.0).to_string(), r.limit_value.to_string()]
            })
            .collect()
    }

    /// Whether the settings group is enabled (Blue Book chosen); choosing anything else also clears the share box.
    pub fn feature_changed(&mut self) -> bool {
        if self.feature == 2 {
            return true;
        }
        self.anon_share = false;
        false
    }

    /// MoveSelectedRuleInGrid: the new selection, or 24.3's message when nothing is selected.
    pub fn move_rule(&mut self, sel: Option<usize>, up: bool) -> std::result::Result<Option<usize>, String> {
        let Some(i) = sel else { return Err("Please select a rule first.".into()) };
        let j = if up { i.wrapping_sub(1) } else { i + 1 };
        if j >= self.rules.len() {
            return Ok(Some(i));
        }
        self.rules.swap(i, j);
        Ok(Some(j))
    }

    /// Double-click: the edit window for a rule that can be edited, else 24.3's message.
    pub fn edit_open(&self, i: usize) -> std::result::Result<RuleEdit, String> {
        let r = &self.rules[i];
        if !is_date_limited(r) {
            return Err("The rules Manual Blue Book Fee Schedule and UCR Fee cannot be edited.".into());
        }
        Ok(RuleEdit { rule: r.clone(), limit_type: r.limit_type.0 as usize, limit_value: r.limit_value.to_string() })
    }

    /// The rule edit window's Save (FormInsBlueBookRuleEdit.ButSave_Click): the rule takes the new limits.
    pub fn edit_save(&mut self, i: usize, e: &RuleEdit) -> std::result::Result<(), String> {
        let read_only = e.limit_type == 0;
        let value = if read_only { 0 } else {
            match e.limit_value.trim().parse::<i32>() {
                Ok(v) if v >= 0 => v,
                _ => return Err("Limit value is invalid.".into()),
            }
        };
        self.rules[i].limit_type = InsBlueBookRuleLimitType(e.limit_type as i64);
        self.rules[i].limit_value = value;
        Ok(())
    }
}

/// FormInsBlueBookRuleEdit's boxes.
#[derive(Clone)]
pub struct RuleEdit {
    pub rule: InsBlueBookRule,
    pub limit_type: usize,
    pub limit_value: String,
}

impl RuleEdit {
    /// listLimitType_SelectedIndexChanged: None empties the value to 0 and makes it read only.
    pub fn limit_type_changed(&mut self) {
        if self.limit_type == 0 {
            self.limit_value = "0".into();
        }
    }
}

/// The rules window's Save: the questions 24.3 asks on the way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RulesAsk {
    /// LegacyBlueBook: "Allowed fee schedules will now be set up ... Continue?" (OK/Cancel).
    GenerateLegacy,
    /// "Would you like to anonymously share insurance payment data ...?" (Yes/No).
    AnonShare,
}

/// What Save did.
#[derive(Debug, PartialEq)]
pub enum RulesSaved {
    Ask(RulesAsk, &'static str),
    /// Saved; with the legacy schedules' "Done.  Allowed fee schedules added: n" when they were generated.
    Done(Option<String>),
}

impl Session {
    /// Setup > Insurance Blue Book (menuItemInsBlueBook_Click and FormInsBlueBookRules_Load).
    pub fn blue_book_rules_open(&mut self) -> Result<RulesWindow> {
        self.require(EnumPermType::Setup)?;
        // OrderBy is stable: the list keeps the table's order for ties.
        let mut rules = self.db.select::<InsBlueBookRule>("", ())?;
        rules.sort_by_key(|r| r.item_order);
        let int = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        let anon_pref = int(self, "InsBlueBookAnonShareEnable")?;
        Ok(RulesWindow {
            old: rules.clone(),
            rules,
            ucr_percent: int(self, "InsBlueBookUcrFeePercent")?.to_string(),
            anon_share: anon_pref == 2,
            use_plan_num: self.db.pref("InsBlueBookUsePlanNumOverride")?.as_deref() == Some("1"),
            method: int(self, "InsBlueBookAllowedFeeMethod")?.clamp(0, 2) as usize,
            feature: int(self, "AllowedFeeSchedsAutomate")?.clamp(0, 2) as usize,
            anon_pref,
        })
    }

    /// ButSave_Click, with the questions answered so far (`legacy`: the generate question, `share`: the share question).
    pub fn blue_book_rules_save(&mut self, w: &mut RulesWindow, legacy: Option<bool>, share: Option<bool>) -> Result<RulesSaved> {
        let pct = w.ucr_percent.trim();
        if pct.is_empty() || !pct.parse::<i64>().is_ok_and(|v| (0..=100).contains(&v)) {
            return fail("Please enter a UCR Fee Percent between 0 and 100.");
        }
        let mut done = None;
        if w.feature == 1 {
            match legacy {
                None => return Ok(RulesSaved::Ask(RulesAsk::GenerateLegacy, "Allowed fee schedules will now be set up for all insurance plans that do not already have one.\r\nThe name of each fee schedule will exactly match the name of the carrier.\r\nOnce created, allowed fee schedules can be easily managed from the fee schedules window.\r\nContinue?")),
                Some(true) => {
                    let n = self.generate_allowed_fee_schedules()?;
                    self.bb_signal(InvalidType::FeeScheds)?;
                    done = Some(format!("Done.  Allowed fee schedules added: {n}"));
                }
                Some(false) => {}
            }
        }
        if w.feature == 2 && !w.anon_share && w.anon_pref == 0 {
            match share {
                None => return Ok(RulesSaved::Ask(RulesAsk::AnonShare, "Would you like to anonymously share insurance payment data to help us improve the Blue Book feature?")),
                Some(yes) => w.anon_share = yes,
            }
        }
        // UpdatePrefs.
        let anon = if w.anon_share { 2 } else if w.feature == 2 { 1 } else { 0 };
        let mut changed = false;
        changed |= self.set_pref_if_changed("InsBlueBookAnonShareEnable", &anon.to_string())?;
        changed |= self.set_pref_if_changed("InsBlueBookUsePlanNumOverride", if w.use_plan_num { "1" } else { "0" })?;
        changed |= self.set_pref_if_changed("InsBlueBookAllowedFeeMethod", &w.method.to_string())?;
        changed |= self.set_pref_if_changed("AllowedFeeSchedsAutomate", &w.feature.to_string())?;
        changed |= self.set_pref_if_changed("InsBlueBookUcrFeePercent", &pct.parse::<i64>().unwrap_or(0).to_string())?;
        if changed {
            self.bb_signal(InvalidType::Prefs)?;
        }
        // UpdateRules.
        for (i, r) in w.rules.iter_mut().enumerate() {
            r.item_order = i as i32;
            if let Some(old) = w.old.iter().find(|o| o.ins_blue_book_rule_num == r.ins_blue_book_rule_num) {
                self.db.update(&*r, old)?;
            }
        }
        Ok(RulesSaved::Done(done))
    }

    /// The window closed (either way): 24.3's Setup log entry.
    pub fn blue_book_rules_closed(&mut self) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Insurance Blue Book", 0)
    }

    /// Prefs.UpdateInt/UpdateBool: writes the value when it differs, and says whether it did.
    fn set_pref_if_changed(&mut self, name: &str, value: &str) -> Result<bool> {
        let cur = self.db.pref(name)?.unwrap_or_default();
        if cur == value {
            return Ok(false);
        }
        self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value, name))?;
        Ok(true)
    }

    fn bb_signal(&mut self, t: InvalidType) -> Result<()> {
        let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// InsPlans.GenerateAllowedFeeSchedules (the Legacy Blue Book choice): an out of network schedule named after each
    /// carrier, attached to every visible category percentage plan of that carrier name that has no allowed schedule.
    pub fn generate_allowed_fee_schedules(&mut self) -> Result<i64> {
        let names = self.db.rows_text(
            "SELECT carrier.CarrierName FROM insplan,carrier WHERE carrier.CarrierNum=insplan.CarrierNum AND insplan.AllowedFeeSched=0 AND insplan.PlanType='' AND insplan.IsHidden='0' GROUP BY carrier.CarrierName",
        )?;
        let mut scheds = self.db.select::<FeeSched>("ORDER BY ItemOrder", ())?;
        let mut item_order = scheds.len() as i32;
        let mut total = 0i64;
        let user = self.user.user_num;
        for row in names {
            let name = row[0].as_str().to_string();
            if name.is_empty() || name == " " {
                continue;
            }
            let num = match scheds.iter().find(|f| f.fee_sched_type == FeeScheduleType::OutNetwork && f.description == name) {
                Some(f) => f.fee_sched_num,
                None => {
                    let mut f = FeeSched { description: name.clone(), fee_sched_type: FeeScheduleType::OutNetwork, is_global: true, item_order, sec_user_num_entry: user, ..Default::default() };
                    self.db.insert(&mut f)?;
                    item_order += 1;
                    let n = f.fee_sched_num;
                    scheds.push(f);
                    n
                }
            };
            let carriers: Vec<String> = self.db.rows("SELECT CarrierNum FROM carrier WHERE CarrierName = ?", (name.as_str(),))?.iter().map(|r| r[0].as_i64().to_string()).collect();
            if carriers.is_empty() {
                continue;
            }
            let plans = self.db.select::<InsPlan>(&format!("WHERE AllowedFeeSched = 0 AND PlanType='' AND IsHidden=0 AND CarrierNum IN ({})", carriers.join(",")), ())?;
            if plans.is_empty() {
                continue;
            }
            let list = plans.iter().map(|p| p.plan_num.to_string()).collect::<Vec<_>>().join(",");
            total += self.db.execute(&format!("UPDATE insplan SET AllowedFeeSched={num} WHERE PlanNum IN ({list})"), ())? as i64;
            for p in &plans {
                self.ins_edit_log_pub("AllowedFeeSched", "0", &num.to_string(), InsEditLogType::InsPlan, p.plan_num, 0, &format!("{} - {}", p.group_num, p.group_name))?;
            }
        }
        Ok(total)
    }

    /// InsBlueBooks.SynchForClaimNums: the rows each received primary or secondary claim of a category percentage plan
    /// with the Blue Book on should have (one per procedure whose insurance paid between 0 and its fee), inserted,
    /// updated or deleted to match.
    pub fn blue_book_sync(&mut self, claim_nums: &[i64]) -> Result<()> {
        let mut nums: Vec<i64> = vec![];
        for n in claim_nums {
            if *n != 0 && !nums.contains(n) {
                nums.push(*n);
            }
        }
        if nums.is_empty() || !self.db.has_table("insbluebook") {
            return Ok(());
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT COALESCE(insbluebook.InsBlueBookNum,0) 'InsBlueBookNum',_result.CodeNum 'ProcCodeNum',_result.CarrierNum,_result.PlanNum,\
             _result.GroupNum,_result.InsPayAmt,\
             CASE WHEN _result.AllowedOverride=-1 THEN -1 ELSE ROUND(_result.AllowedOverride/(_result.UnitQty+_result.BaseUnits),2) END 'AllowedOverride',\
             COALESCE(insbluebook.DateTEntry,NOW()) 'DateTEntry',_result.ProcNum,_result.ProcDate,_result.ClaimType,_result.ClaimNum \
             FROM (\
             SELECT procedurelog.CodeNum,insplan.CarrierNum,insplan.PlanNum,insplan.GroupNum,SUM(claimproc1.InsPayAmt) 'InsPayAmt',\
             MAX(claimproc2.AllowedOverride) 'AllowedOverride',procedurelog.ProcNum,MAX(claimproc2.ProcDate) 'ProcDate',\
             claim.ClaimType,claim.ClaimNum,procedurelog.ProcFee,procedurelog.UnitQty,procedurelog.BaseUnits \
             FROM claim \
             INNER JOIN insplan ON claim.PlanNum=insplan.PlanNum AND insplan.PlanType='' AND insplan.IsBlueBookEnabled \
             INNER JOIN claimproc claimproc1 ON claim.ClaimNum=claimproc1.ClaimNum AND claimproc1.Status IN (1,7) AND claimproc1.ProcNum!=0 \
             INNER JOIN procedurelog ON claimproc1.ProcNum=procedurelog.ProcNum \
             LEFT JOIN claimproc claimproc2 ON claimproc1.ClaimProcNum=claimproc2.ClaimProcNum AND claimproc1.Status=1 \
             WHERE claim.ClaimNum IN ({list}) AND claim.ClaimType IN ('P','S') \
             GROUP BY claim.ClaimNum,procedurelog.ProcNum\
             ) _result \
             LEFT JOIN insbluebook ON _result.ClaimNum=insbluebook.CLaimNum AND _result.ProcNum=insbluebook.ProcNum \
             WHERE _result.ProcFee*(_result.UnitQty+_result.BaseUnits) >= _result.InsPayAmt AND _result.InsPayAmt >= 0"
        );
        let mut new = self.db.query_text::<InsBlueBook>(&sql)?;
        let mut old = self.db.query_text::<InsBlueBook>(&format!("SELECT insbluebook.* FROM insbluebook WHERE insbluebook.ClaimNum IN ({list})"))?;
        // InsBlueBookCrud.Sync: both lists sorted by key (List.Sort), walked together; inserts, then updates, then deletes.
        crate::dotnet_sort::sort_by(&mut new, |a, b| a.ins_blue_book_num.cmp(&b.ins_blue_book_num));
        crate::dotnet_sort::sort_by(&mut old, |a, b| a.ins_blue_book_num.cmp(&b.ins_blue_book_num));
        let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
        let (mut i, mut j) = (0, 0);
        while i < new.len() || j < old.len() {
            match (new.get(i), old.get(j)) {
                (Some(n), None) => {
                    ins.push(n.clone());
                    i += 1;
                }
                (None, Some(o)) => {
                    del.push(o.ins_blue_book_num);
                    j += 1;
                }
                (Some(n), Some(o)) if n.ins_blue_book_num < o.ins_blue_book_num => {
                    ins.push(n.clone());
                    i += 1;
                }
                (Some(n), Some(o)) if n.ins_blue_book_num > o.ins_blue_book_num => {
                    del.push(o.ins_blue_book_num);
                    j += 1;
                }
                (Some(n), Some(o)) => {
                    upd.push((n.clone(), o.clone()));
                    i += 1;
                    j += 1;
                }
                (None, None) => break,
            }
        }
        for mut n in ins {
            n.ins_blue_book_num = 0;
            self.db.insert(&mut n)?;
        }
        for (n, o) in upd {
            self.db.update(&n, &o)?;
        }
        if !del.is_empty() {
            let l = del.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM insbluebook WHERE InsBlueBookNum IN ({l})"), ())?;
        }
        Ok(())
    }

    /// InsBlueBooks.DeleteByClaimNums.
    pub fn blue_book_delete_claims(&mut self, claim_nums: &[i64]) -> Result<()> {
        let nums: Vec<String> = claim_nums.iter().filter(|n| **n != 0).map(|n| n.to_string()).collect();
        if nums.is_empty() || !self.db.has_table("insbluebook") {
            return Ok(());
        }
        self.db.execute(&format!("DELETE FROM insbluebook WHERE insbluebook.ClaimNum IN ({})", nums.join(",")), ())?;
        Ok(())
    }

    /// The blue book data an estimate needs (BlueBookEstimateData for the procedures), or None when the patient's
    /// primary dental plan isn't a category percentage plan using the Blue Book, or the feature is off.
    pub(crate) fn blue_book_data(&mut self, data: &InsData, procs: &[Procedure]) -> Result<Option<BlueBook>> {
        // PatPlans.GetOrdinal(Primary): the first dental plan by ordinal.
        let mut pps = data.pat_plans.clone();
        pps.sort_by_key(|p| p.ordinal);
        let mut primary = None;
        for pp in &pps {
            let sub = data.sub(pp.ins_sub_num);
            let plan = data.plan(sub.plan_num).cloned().unwrap_or_default();
            if !plan.is_medical {
                primary = Some(pp.ordinal as i64);
                break;
            }
        }
        let Some(ordinal) = primary else { return Ok(None) };
        let Some(pp) = data.pat_plans.iter().find(|p| p.ordinal as i64 == ordinal) else { return Ok(None) };
        let Some(plan) = data.plan(data.sub(pp.ins_sub_num).plan_num).cloned() else { return Ok(None) };
        if plan.plan_type != "" || !plan.is_blue_book_enabled || self.db.pref("AllowedFeeSchedsAutomate")?.as_deref() != Some("2") {
            return Ok(None);
        }
        let mut codes: Vec<i64> = vec![];
        for p in procs {
            if !codes.contains(&p.code_num) {
                codes.push(p.code_num);
            }
            let s = data.substitute_code_num(&data.code(p.code_num).proc_code, &p.tooth_num, plan.plan_num);
            if s != 0 && s != p.code_num && !codes.contains(&s) {
                codes.push(s);
            }
        }
        let mut rules = self.db.select::<InsBlueBookRule>("", ())?;
        rules.sort_by_key(|r| r.item_order);
        // FillDictRuleLimits.
        let today = self.today();
        let mut limits = HashMap::new();
        let mut oldest = today;
        for r in &rules {
            let limit = match r.limit_type.0 {
                1 => end_of_month_offset(today, r.limit_value as i64 * 12),
                2 => end_of_month_offset(today, r.limit_value as i64),
                4 => today - chrono::Duration::days(r.limit_value as i64),
                _ => NaiveDate::from_ymd_opt(1, 1, 1).unwrap(),
            };
            limits.insert(r.ins_blue_book_rule_num, limit);
            if !(r.rule_type == InsBlueBookRuleType::ManualBlueBookSchedule || r.rule_type == InsBlueBookRuleType::UcrFee) && oldest > limit {
                oldest = limit;
            }
        }
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.unwrap_or_default();
        let books = if codes.is_empty() {
            vec![]
        } else {
            let codes_sql = codes.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(",");
            let date = oldest.format("%Y-%m-%d");
            if carrier.carrier_group_name == 0 {
                self.db.query_text::<InsBlueBook>(&format!(
                    "SELECT insbluebook.* FROM insbluebook INNER JOIN procedurecode ON insbluebook.ProcCodeNum=procedurecode.CodeNum AND procedurecode.CodeNum IN({codes_sql}) \
                     WHERE insbluebook.CarrierNum={} AND insbluebook.ProcDate >= '{date}' AND insbluebook.ClaimType='P' AND insbluebook.AllowedOverride!=-1",
                    carrier.carrier_num
                ))?
            } else {
                self.db.query_text::<InsBlueBook>(&format!(
                    "SELECT insbluebook.* FROM carrier INNER JOIN insbluebook ON carrier.CarrierNum=insbluebook.CarrierNum AND insbluebook.ProcDate >= '{date}' \
                     AND insbluebook.ClaimType='P' AND insbluebook.AllowedOverride!=-1 INNER JOIN procedurecode ON insbluebook.ProcCodeNum=procedurecode.CodeNum \
                     AND procedurecode.CodeNum IN({codes_sql}) WHERE carrier.CarrierGroupName={}",
                    carrier.carrier_group_name
                ))?
            }
        };
        let int = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        Ok(Some(BlueBook {
            plan,
            rules,
            carrier,
            books,
            limits,
            method: int(self, "InsBlueBookAllowedFeeMethod")?,
            use_plan_num: self.db.pref("InsBlueBookUsePlanNumOverride")?.as_deref() == Some("1"),
            ucr_percent: int(self, "InsBlueBookUcrFeePercent")?,
            log: RefCell::new(String::new()),
            used: Cell::new(false),
        }))
    }

    /// BlueBookEstimateData.GetAllowed: the first rule that gives an allowed amount, or -1; the log text says how.
    pub(crate) fn blue_book_allowed(&mut self, bb: &BlueBook, data: &InsData, proc: &Procedure, subst_none: bool) -> Result<f64> {
        let mut code_num = proc.code_num;
        if !subst_none {
            code_num = data.substitute_code_num(&data.code(code_num).proc_code, &proc.tooth_num, bb.plan.plan_num);
        }
        let mut log = String::new();
        let mut allowed = -1.0;
        let mut last: Option<&InsBlueBookRule> = None;
        for r in &bb.rules {
            last = Some(r);
            if is_date_limited(r) {
                if r.rule_type == InsBlueBookRuleType::InsuranceCarrierGroup && bb.carrier.carrier_group_name == 0 {
                    continue;
                }
                if r.rule_type == InsBlueBookRuleType::InsurancePlan && !bb.use_plan_num {
                    continue;
                }
                let limit = bb.limits.get(&r.ins_blue_book_rule_num).copied().unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
                let (text, list): (&str, Vec<&InsBlueBook>) = match r.rule_type.0 {
                    3 => ("Rule Type: Allowed fees from received claims with matching Insurance Carrier Group.", bb.books.iter().filter(|x| x.proc_date >= limit && x.proc_code_num == code_num).collect()),
                    2 => ("Rule Type: Allowed fees from received claims with matching Insurance Carrier.", bb.books.iter().filter(|x| x.proc_date >= limit && x.proc_code_num == code_num && x.carrier_num == bb.carrier.carrier_num).collect()),
                    1 => (
                        "Rule Type: Allowed fees from received claims with matching Insurance Group Number.",
                        bb.books.iter().filter(|x| x.proc_date >= limit && x.proc_code_num == code_num && x.carrier_num == bb.carrier.carrier_num && x.group_num == bb.plan.group_num).collect(),
                    ),
                    _ => ("Rule Type: Allowed fees from received claims with matching Insurance Plan.", bb.books.iter().filter(|x| x.proc_date >= limit && x.proc_code_num == code_num && x.plan_num == bb.plan.plan_num).collect()),
                };
                log = text.to_string();
                if list.is_empty() {
                    log += " Not enough blue book data.";
                    continue;
                }
                // CalcAllowedByInsBlueBookAllowedFeeMethod.
                allowed = match bb.method {
                    1 => {
                        log += " Method: Average.";
                        list.iter().map(|x| x.allowed_override).sum::<f64>() / list.len() as f64
                    }
                    0 => {
                        log += " Method: Median.";
                        let mut v: Vec<f64> = list.iter().map(|x| x.allowed_override).collect();
                        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                        v[(v.len() - 1) / 2]
                    }
                    _ => {
                        log += " Method: Most Recent.";
                        let mut best: Option<&InsBlueBook> = None;
                        for x in &list {
                            if best.map_or(true, |b| x.proc_date > b.proc_date) {
                                best = Some(x);
                            }
                        }
                        best.map_or(-1.0, |b| b.allowed_override)
                    }
                };
            } else if r.rule_type == InsBlueBookRuleType::ManualBlueBookSchedule {
                if bb.plan.manual_fee_sched_num == 0 {
                    continue;
                }
                log = "Rule Type: Manual Blue Book Fee Schedule.".into();
                allowed = self.fee_amount(data, code_num, bb.plan.manual_fee_sched_num, proc.clinic_num, proc.prov_num)?;
            } else {
                log = "Rule Type: UCR Fee".into();
                let sched = if proc.prov_num == 0 {
                    log += " (Practice Default Provider).";
                    let p = self.db.pref("PracticeDefaultProv")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                    data.prov_fee_sched(p)
                } else {
                    log += ".";
                    data.prov_fee_sched(proc.prov_num)
                };
                allowed = self.fee_amount(data, code_num, sched, proc.clinic_num, proc.prov_num)?;
                if allowed != -1.0 {
                    allowed = allowed * bb.ucr_percent as f64 / 100.0;
                }
            }
            if allowed != -1.0 {
                break;
            }
        }
        bb.used.set(true);
        allowed = crate::dyn_plans::math_round2(allowed);
        let qty = crate::appt_edit::quantity(proc);
        let fee_total = proc.proc_fee * qty;
        if allowed == -1.0 {
            log = format!("No rule applied. Last attempted {log}");
            if last.is_some_and(|r| r.rule_type == InsBlueBookRuleType::UcrFee || r.rule_type == InsBlueBookRuleType::ManualBlueBookSchedule) {
                log += " No fee for code in fee schedule.";
            }
        } else if allowed * qty > fee_total {
            log += " Allowed amount was greater than procedure's fee.";
        }
        if allowed == -1.0 || allowed * qty > fee_total {
            log += &format!(" Procedure's fee used as allowed amount: {:.2}.", crate::dyn_plans::math_round2(fee_total));
        } else {
            log += &format!(" Allowed amount: {:.2}", crate::dyn_plans::math_round2(allowed * qty));
            if last.is_some_and(|r| r.rule_type == InsBlueBookRuleType::UcrFee) {
                log += &format!(" ({}% of UCR fee)", bb.ucr_percent);
            }
            log += ".";
        }
        *bb.log.borrow_mut() = log;
        Ok(allowed)
    }

    /// CreateInsBlueBookLog plus InsBlueBookLogs.Insert: a log row when the Blue Book made this estimate and its total
    /// changed since the last log. Clears the used flag either way.
    pub(crate) fn blue_book_log(&mut self, bb: &BlueBook, cp: &ClaimProc) -> Result<()> {
        if bb.used.get() && self.db.has_table("insbluebooklog") {
            let last = self.db.query_text::<InsBlueBookLog>(&format!(
                "SELECT * FROM insbluebooklog WHERE ClaimProcNum={} ORDER BY insbluebooklog.DateTEntry DESC LIMIT 1",
                cp.claim_proc_num
            ))?;
            if last.first().map_or(true, |l| (l.allowed_fee - cp.ins_est_total).abs() > 0.0000001) {
                let mut l = InsBlueBookLog { claim_proc_num: cp.claim_proc_num, allowed_fee: cp.ins_est_total, description: bb.log.borrow().clone(), ..Default::default() };
                self.db.insert(&mut l)?;
            }
        }
        bb.used.set(false);
        Ok(())
    }

    /// FormClaimProcBlueBookLog: an estimate's log rows, newest first (date, allowed fee, description).
    pub fn blue_book_logs_for(&mut self, claim_proc_num: i64) -> Result<Vec<InsBlueBookLog>> {
        let mut v = self.db.query_text::<InsBlueBookLog>(&format!("SELECT * FROM insbluebooklog WHERE ClaimProcNum = {claim_proc_num}"))?;
        v.sort_by(|a, b| b.date_t_entry.cmp(&a.date_t_entry));
        Ok(v)
    }
}

/// The Blue Book's data for one estimate run (BlueBookEstimateData).
pub struct BlueBook {
    pub(crate) plan: InsPlan,
    rules: Vec<InsBlueBookRule>,
    carrier: Carrier,
    books: Vec<InsBlueBook>,
    limits: HashMap<i64, NaiveDate>,
    method: i64,
    use_plan_num: bool,
    ucr_percent: i64,
    log: RefCell<String>,
    used: Cell<bool>,
}

impl BlueBook {
    /// IsValidForEstimate: an estimate on the primary plan (the other conditions held when the data was made). Clears the
    /// used flag, as 24.3's does.
    pub(crate) fn valid_for(&self, cp: &ClaimProc) -> bool {
        self.used.set(false);
        cp.plan_num == self.plan.plan_num
    }
}

/// DateTimeOD.CalculateForEndOfMonthOffset: the date that many months back, moved forward until adding the months
/// back reaches the date again (so the 31st of a month lands on the 1st after a shorter month).
fn end_of_month_offset(date: NaiveDate, months: i64) -> NaiveDate {
    let add = |d: NaiveDate, m: i64| -> NaiveDate {
        if m >= 0 { d.checked_add_months(Months::new(m as u32)).unwrap_or(d) } else { d.checked_sub_months(Months::new((-m) as u32)).unwrap_or(d) }
    };
    let mut d = add(date, -months);
    while add(d, months) < date {
        d = d.succ_opt().unwrap_or(d);
    }
    d
}
