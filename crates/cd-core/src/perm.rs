//! What the user may do (Security.IsAuthorized, GroupPermissions).
use crate::{Error, Result, Session};
use cd_model::{table::MIN_DATE, EnumPermType, GroupPermission};
use chrono::{Datelike, NaiveDate, TimeDelta};

impl Session {
    pub fn has_permission(&mut self, perm: EnumPermType) -> Result<bool> {
        Ok(!self.permissions(perm)?.is_empty())
    }

    /// Fails with the message to show. For permissions without a date limit.
    pub fn require(&mut self, perm: EnumPermType) -> Result<()> {
        if self.has_permission(perm)? {
            return Ok(());
        }
        Err(not_authorized(perm))
    }

    /// For ProcCompleteNote and ProcExistingEdit, which a group may have only for recent dates. The global
    /// lock date does not apply to these two; a permission it does apply to must not be checked here.
    pub fn require_for_date(&mut self, perm: EnumPermType, date: NaiveDate) -> Result<()> {
        assert!(perm == EnumPermType::ProcCompleteNote || perm == EnumPermType::ProcExistingEdit);
        let rows = self.permissions(perm)?;
        if rows.is_empty() {
            return Err(not_authorized(perm));
        }
        let today = self.db.now()?.date();
        let limit = date_limit(&rows, today);
        if date > limit || (date.year() < 1880 && limit.year() < 1880) {
            return Ok(());
        }
        Err(Error(format!("Not authorized for\n{}\nDate limitation", perm.name())))
    }

    /// Security.IsAuthorized with a date (ProcComplCreate and the other completed-procedure permissions): the permission,
    /// the global lock date, then the group's own date limit. `code_num` and `fee` let a code marked BypassIfZero past
    /// the global lock when its fee is zero (0 and -1 for none).
    pub fn require_dated(&mut self, perm: EnumPermType, date: NaiveDate, code_num: i64, fee: f64) -> Result<()> {
        let rows = self.permissions(perm)?;
        if rows.is_empty() {
            return Err(not_authorized(perm));
        }
        // Accounting transactions on or before the accounting lock date (Manage > Accounting > Lock).
        if perm == EnumPermType::AccountingCreate || perm == EnumPermType::AccountingEdit {
            let lock = self.db.pref("AccountingLockDate")?.and_then(|x| chrono::NaiveDate::parse_from_str(&x, "%Y-%m-%d").ok()).unwrap_or(cd_model::table::MIN_DATE);
            if date <= lock {
                return Err(Error("Locked by Administrator.".into()));
            }
        }
        self.global_date_lock_with(perm, date, code_num, fee)?;
        let today = self.db.now()?.date();
        let limit = date_limit(&rows, today);
        if date > limit || (date.year() < 1880 && limit.year() < 1880) {
            return Ok(());
        }
        Err(Error(format!("Not authorized for\n{}\nDate limitation", perm.name())))
    }

    /// Security.IsGlobalDateLock.
    pub fn global_date_lock(&mut self, perm: EnumPermType, date: NaiveDate) -> Result<()> {
        self.global_date_lock_with(perm, date, 0, -1.0)
    }

    pub(crate) fn global_date_lock_with(&mut self, perm: EnumPermType, date: NaiveDate, code_num: i64, fee: f64) -> Result<()> {
        use EnumPermType as P;
        let global = [P::AdjustmentCreate, P::AdjustmentEdit, P::PaymentCreate, P::PaymentEdit, P::ProcComplCreate, P::ProcCompleteEdit, P::ProcCompleteStatusEdit, P::InsPayCreate, P::InsPayEdit, P::SheetEdit, P::SheetDelete, P::CommlogEdit, P::PayPlanEdit];
        if global.contains(&perm) && date.year() != 1 {
            let admin_exempt = self.db.pref("SecurityLockIncludesAdmin")?.as_deref() != Some("1") && self.has_permission(P::SecurityAdmin)?;
            let bypass = [P::ProcCompleteEdit, P::ProcCompleteAddAdj, P::ProcCompleteEditMisc, P::ProcCompleteStatusEdit, P::ProcCompleteNote, P::ProcComplCreate, P::ProcExistingEdit].contains(&perm)
                && fee.abs() < 0.0000001
                && self.db.select_one::<cd_model::ProcedureCode>(code_num)?.is_some_and(|c| c.bypass_global_lock == cd_model::BypassLockStatus::BypassIfZero);
            if !admin_exempt && !bypass {
                let lock_date = self.db.pref("SecurityLockDate")?.and_then(|v| crate::format::parse_db_date(&v)).unwrap_or(MIN_DATE);
                if date <= lock_date {
                    return Err(Error(format!("Locked by Administrator before {}", crate::format::short_date(lock_date))));
                }
                let days: i64 = self.db.pref("SecurityLockDays")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                if days > 0 && date <= self.today() - TimeDelta::days(days) {
                    return Err(Error(format!("Locked by Administrator before {days} days.")));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn permissions(&mut self, perm: EnumPermType) -> Result<Vec<GroupPermission>> {
        let rows = self.db.select::<GroupPermission>("WHERE PermType = ? AND FKey = 0", (perm.0,))?;
        Ok(rows.into_iter().filter(|x| self.groups.contains(&x.user_group_num)).collect())
    }
}

pub(crate) fn not_authorized(perm: EnumPermType) -> Error {
    Error(format!("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\n{}", perm.name()))
}

/// Dates up to and including this one are locked. The most generous group counts.
pub(crate) fn date_limit(rows: &[GroupPermission], today: NaiveDate) -> NaiveDate {
    rows.iter()
        .map(|x| if x.newer_days != 0 { today - TimeDelta::days(x.newer_days as i64) } else { x.newer_date })
        .zip(rows)
        .min_by_key(|(sort, _)| *sort)
        .map_or(MIN_DATE, |(_, x)| if x.newer_date.year() > 1880 { x.newer_date } else if x.newer_days != 0 { today - TimeDelta::days(x.newer_days as i64) } else { MIN_DATE })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn date_limits() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let days = |n| GroupPermission { newer_days: n, ..Default::default() };
        let date = |x| GroupPermission { newer_date: x, ..Default::default() };
        let today = d(2026, 12, 22);
        assert_eq!(date_limit(&[days(0)], today), MIN_DATE);
        assert_eq!(date_limit(&[days(1)], today), d(2026, 12, 21));
        assert_eq!(date_limit(&[date(d(2026, 1, 1))], today), d(2026, 1, 1));
        assert_eq!(date_limit(&[days(1), date(d(2026, 1, 1))], today), d(2026, 1, 1));
        assert_eq!(date_limit(&[days(1), days(0)], today), MIN_DATE);
    }
}
