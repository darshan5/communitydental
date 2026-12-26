//! Setup > Appointments > Appointment Rules (FormApptRules / FrmApptRuleEdit) and the double-booking check the book
//! makes before a move or a pinboard drop (ControlApptPanel.IsDoubleBooked with Appointments.GetDoubleBookedCodes and
//! AppointmentRules.IsBlocked / GetBlockedDescription).
use crate::format::compare_codes;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use std::cmp::Ordering;

/// The Appointment Rules window: the rules in the table's order (24.3 reads them with no ORDER BY).
#[derive(Clone, Debug, Default)]
pub struct ApptRulesSetup {
    pub rules: Vec<AppointmentRule>,
    /// Set by a double-click (even when the edit window is cancelled) or an Add that was saved, as 24.3 does.
    pub changed: bool,
}

impl ApptRulesSetup {
    /// FillGrid: Description, Start Code, End Code, Enabled.
    pub fn rows(&self) -> Vec<Vec<String>> {
        self.rules.iter().map(|r| vec![r.rule_desc.clone(), r.code_start.clone(), r.code_end.clone(), if r.is_enabled { "X".into() } else { String::new() }]).collect()
    }
}

/// Whether a code falls in a rule's range (String.Compare, culture-aware).
fn in_range(code: &str, r: &AppointmentRule) -> bool {
    compare_codes(code, &r.code_start) != Ordering::Less && compare_codes(code, &r.code_end) != Ordering::Greater
}

impl Session {
    /// menuItemApptRules_Click: the Setup permission, then the list.
    pub fn appt_rules_open(&mut self) -> Result<ApptRulesSetup> {
        self.require(EnumPermType::Setup)?;
        Ok(ApptRulesSetup { rules: self.db.query::<AppointmentRule>("SELECT * FROM appointmentrule", ())?, changed: false })
    }

    pub fn appt_rules_refill(&mut self, v: &mut ApptRulesSetup) -> Result<()> {
        v.rules = self.db.query::<AppointmentRule>("SELECT * FROM appointmentrule", ())?;
        Ok(())
    }

    /// ProcedureCodes.IsValidCode: the code is in the code list (its cache keys are case-sensitive).
    fn proc_code_valid(&mut self, code: &str) -> Result<bool> {
        Ok(!self.db.rows("SELECT CodeNum FROM procedurecode WHERE BINARY ProcCode = ?", (code,))?.is_empty())
    }

    /// FrmApptRuleEdit's Save, with its two checks. Inserts when the rule is new.
    pub fn appt_rule_save(&mut self, rule: &mut AppointmentRule, is_new: bool) -> Result<()> {
        if rule.rule_desc.is_empty() {
            return fail("Description not allowed to be blank.");
        }
        if !self.proc_code_valid(&rule.code_start.clone())? || !self.proc_code_valid(&rule.code_end.clone())? {
            return fail("Start and end codes must be valid procedure codes.");
        }
        if is_new {
            self.db.insert(rule)?;
        } else {
            let old = self.db.select_one::<AppointmentRule>(rule.appointment_rule_num)?.unwrap_or_default();
            // Crud Update writes every column; the unchanged ones are rewritten with the same values.
            self.db.update(rule, &old)?;
        }
        Ok(())
    }

    /// FrmApptRuleEdit's Delete (no question; a new rule is just closed).
    pub fn appt_rule_delete(&mut self, rule: &AppointmentRule) -> Result<()> {
        self.db.execute("DELETE FROM appointmentrule WHERE AppointmentRuleNum = ?", (rule.appointment_rule_num,))?;
        Ok(())
    }

    /// Closing: the Views signal when something changed, then menuItemApptRules_Click's Setup entry.
    pub fn appt_rules_close(&mut self, v: &ApptRulesSetup) -> Result<()> {
        if v.changed {
            let mut sig = Signalod { i_type: InvalidType::Views, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Appointment Rules", 0)
    }

    /// ApptViewItems.GetOpsForView / GetProvsForView: the view's operatories and providers; for the none view (0), the
    /// visible operatories of the current clinic (all at headquarters or without clinics) and their dentists and
    /// hygienists.
    pub(crate) fn view_ops_provs(&mut self, view_num: i64) -> Result<(Vec<i64>, Vec<i64>)> {
        if view_num == 0 {
            let clinics_on = crate::clinics::enabled(&mut self.db)?;
            let cur = if clinics_on { crate::clinics::current() } else { 0 };
            let ops: Vec<Operatory> = self
                .db
                .select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?
                .into_iter()
                .filter(|o| !clinics_on || cur == 0 || o.clinic_num == cur)
                .collect();
            let mut provs: Vec<i64> = ops.iter().filter(|o| o.prov_dentist != 0).map(|o| o.prov_dentist).collect();
            provs.extend(ops.iter().filter(|o| o.prov_hygienist != 0).map(|o| o.prov_hygienist));
            let mut seen = std::collections::HashSet::new();
            provs.retain(|p| seen.insert(*p));
            return Ok((ops.iter().map(|o| o.operatory_num).collect(), provs));
        }
        let items = self.db.select::<ApptViewItem>("WHERE ApptViewNum = ?", (view_num,))?;
        Ok((items.iter().filter(|i| i.op_num != 0).map(|i| i.op_num).collect(), items.iter().filter(|i| i.prov_num != 0).map(|i| i.prov_num).collect()))
    }

    /// ControlApptPanel.IsDoubleBooked: with rules in the table, the codes this appointment would double book with the
    /// same provider's appointments that day, checked against the enabled rules. Some(message) when blocked.
    pub fn appt_double_booked(&mut self, a: &Appointment) -> Result<Option<String>> {
        let rules = self.db.query::<AppointmentRule>("SELECT * FROM appointmentrule", ())?;
        if rules.is_empty() {
            return Ok(None);
        }
        let inc: i64 = self.db.pref("AppointmentTimeIncrement")?.and_then(|v| v.parse().ok()).unwrap_or(10);
        let from5 = |p: &str| -> String {
            let step = match inc {
                10 => 2,
                15 => 3,
                _ => 1,
            };
            p.chars().step_by(step).collect()
        };
        let row = |t: chrono::NaiveDateTime| -> i64 {
            use chrono::Timelike;
            (t.hour() as f64 * 60.0 / inc as f64 + t.minute() as f64 / inc as f64) as i64
        };
        let prov = if a.is_hygiene { a.prov_hyg } else { a.prov_num };
        let start = row(a.apt_date_time);
        let busy: Vec<i64> = from5(&a.pattern).chars().enumerate().filter(|(_, c)| *c == 'X').map(|(k, _)| start + k as i64).collect();
        // The book's table for the day: GetPeriodApptsTable for the user's view (GetApptViewNumForUser), the day's
        // appointments in the view's operatories or for its providers; a view with no operatories shows none.
        let day = a.apt_date_time.date();
        let view_num = self.default_view()?;
        let (ops, provs) = self.view_ops_provs(view_num)?;
        let others = if ops.is_empty() {
            vec![]
        } else {
            let list = |v: &[i64]| v.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let scope = if provs.is_empty() {
                format!("Op IN ({})", list(&ops))
            } else {
                format!("(Op IN ({0}) OR (ProvNum IN ({1}) OR ProvHyg IN ({1})))", list(&ops), list(&provs))
            };
            self.db.select::<Appointment>(
                &format!("WHERE AptDateTime >= ? AND AptDateTime < ? AND AptStatus IN (1,2,5,7,8) AND {scope}"),
                (day.format("%Y-%m-%d").to_string(), (day + chrono::Days::new(1)).format("%Y-%m-%d").to_string()),
            )?
        };
        let code_of = |s: &mut Session, code_num: i64| -> Result<String> { Ok(s.db.select_one::<ProcedureCode>(code_num)?.map(|c| c.proc_code).unwrap_or_default()) };
        let mut codes: Vec<String> = vec![];
        let mut double = false;
        for o in &others {
            if o.apt_num == a.apt_num {
                continue;
            }
            if (o.is_hygiene && o.prov_hyg != prov) || (!o.is_hygiene && o.prov_num != prov) {
                continue;
            }
            if o.apt_status == ApptStatus::Broken {
                continue;
            }
            let s = row(o.apt_date_time);
            let overlaps = from5(&o.pattern).chars().enumerate().any(|(k, c)| c == 'X' && busy.contains(&(s + k as i64)));
            if overlaps {
                double = true;
                for p in self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (o.apt_num,))? {
                    codes.push(code_of(self, p.code_num)?);
                }
            }
        }
        if double {
            for p in self.db.select::<Procedure>("WHERE AptNum = ? ORDER BY ProcNum", (a.apt_num,))? {
                codes.push(code_of(self, p.code_num)?);
            }
        }
        if codes.is_empty() {
            return Ok(None);
        }
        for c in &codes {
            if let Some(r) = rules.iter().find(|r| r.is_enabled && in_range(c, r)) {
                return Ok(Some(format!("Not allowed to double book: {}", r.rule_desc)));
            }
        }
        Ok(None)
    }
}
