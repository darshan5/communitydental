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

    fn permissions(&mut self, perm: EnumPermType) -> Result<Vec<GroupPermission>> {
        let rows = self.db.select::<GroupPermission>("WHERE PermType = ? AND FKey = 0", (perm.0,))?;
        Ok(rows.into_iter().filter(|x| self.groups.contains(&x.user_group_num)).collect())
    }
}

fn not_authorized(perm: EnumPermType) -> Error {
    Error(format!("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\n{}", perm.name()))
}

/// Dates up to and including this one are locked. The most generous group counts.
fn date_limit(rows: &[GroupPermission], today: NaiveDate) -> NaiveDate {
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
