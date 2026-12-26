//! Fee schedule groups (FeeSchedGroups, FormFeeSchedGroups, FormFeeSchedGroupEdit): clinics that share one set of fees
//! for a fee schedule. With ShowFeeSchedGroups on, every fee written for one clinic of a group is copied to the
//! group's other clinics (Fees.Insert/InsertMany/Update/Delete/DeleteMany/SynchList), as 24.3 does, and
//! FeeScheds.CopyFeeSchedule, which a group's initial fees use.
use crate::{fail, security_log, Result, Session};
use cd_db::Db;
use cd_model::*;

/// FeeSchedGroup.ListClinicNumsAll: the comma list, each clinic once, in its order.
pub fn clinic_nums(g: &FeeSchedGroup) -> Vec<i64> {
    let mut out = Vec::new();
    if g.clinic_nums.is_empty() {
        return out;
    }
    for s in g.clinic_nums.split(',') {
        let n: i64 = s.trim().parse().unwrap_or(0);
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

pub fn set_clinic_nums(g: &mut FeeSchedGroup, nums: &[i64]) {
    g.clinic_nums = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
}

/// PrefC.GetBool(ShowFeeSchedGroups).
pub fn on(db: &mut Db) -> Result<bool> {
    Ok(db.pref("ShowFeeSchedGroups")?.as_deref() == Some("1"))
}

/// GetOneForFeeSchedAndClinic: the first group of the schedule holding the clinic (FIND_IN_SET).
pub fn one_for_sched_and_clinic(db: &mut Db, sched: i64, clinic: i64) -> Result<Option<FeeSchedGroup>> {
    Ok(db.select::<FeeSchedGroup>(&format!("WHERE FeeSchedNum={sched} AND FIND_IN_SET('{clinic}',ClinicNums) LIMIT 1"), ())?.into_iter().next())
}

pub fn all(db: &mut Db) -> Result<Vec<FeeSchedGroup>> {
    Ok(db.select::<FeeSchedGroup>("", ())?)
}

/// GetAllForFeeSched: every group when the schedule is 0.
pub fn all_for_sched(db: &mut Db, sched: i64) -> Result<Vec<FeeSchedGroup>> {
    if sched > 0 {
        Ok(db.select::<FeeSchedGroup>(&format!("WHERE FeeSchedNum={sched}"), ())?)
    } else {
        all(db)
    }
}

/// GetListFeeSchedGroups.
pub fn for_scheds(db: &mut Db, scheds: &[i64]) -> Result<Vec<FeeSchedGroup>> {
    if scheds.is_empty() {
        return Ok(vec![]);
    }
    let mut d: Vec<i64> = vec![];
    for s in scheds {
        if !d.contains(s) {
            d.push(*s);
        }
    }
    let list = d.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    Ok(db.select::<FeeSchedGroup>(&format!("WHERE FeeSchedNum IN ({list})"), ())?)
}

/// Fees.GetListExactForClinicsFromDb.
fn exact_for_clinics(db: &mut Db, code: i64, sched: i64, prov: i64, clinics: &[i64]) -> Result<Vec<Fee>> {
    let mut sql = format!("WHERE fee.CodeNum={code} AND fee.FeeSched={sched} AND fee.ProvNum={prov}");
    if !clinics.is_empty() {
        sql += &format!(" AND fee.ClinicNum IN({})", clinics.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
    }
    Ok(db.select::<Fee>(&sql, ())?)
}

/// The group (of the schedule's groups) holding the fee's clinic and at least one other clinic.
fn group_for<'a>(groups: &'a [FeeSchedGroup], fee: &Fee) -> Option<&'a FeeSchedGroup> {
    groups.iter().filter(|g| g.fee_sched_num == fee.fee_sched).find(|g| {
        let c = clinic_nums(g);
        c.contains(&fee.clinic_num) && c.iter().any(|x| *x != fee.clinic_num)
    })
}

/// UpsertGroupFees: each fee's amount copied to the other clinics of its group (inserted where missing, updated where
/// different). As in 24.3 the list of fees already written starts empty and, once a fee has been inserted, later
/// fees are looked for only in it.
pub fn upsert_group_fees(db: &mut Db, user_num: i64, fees: &[Fee]) -> Result<()> {
    if fees.is_empty() {
        return Ok(());
    }
    let mut written: Vec<Fee> = vec![];
    let groups = for_scheds(db, &fees.iter().map(|f| f.fee_sched).collect::<Vec<_>>())?;
    for f in fees {
        let Some(g) = group_for(&groups, f) else { continue };
        let clinics: Vec<i64> = clinic_nums(g)
            .into_iter()
            .filter(|x| !fees.iter().any(|y| y.code_num == f.code_num && y.fee_sched == f.fee_sched && y.prov_num == f.prov_num && y.clinic_num == *x && y.amount == f.amount))
            .collect();
        if clinics.is_empty() {
            continue;
        }
        let for_clinics: Vec<Fee> = if written.is_empty() {
            exact_for_clinics(db, f.code_num, f.fee_sched, f.prov_num, &clinics)?
        } else {
            written.iter().filter(|x| x.code_num == f.code_num && x.fee_sched == f.fee_sched && x.prov_num == f.prov_num && clinics.contains(&x.clinic_num)).cloned().collect()
        };
        let to_insert: Vec<Fee> = clinics
            .iter()
            .filter(|x| for_clinics.iter().all(|y| y.clinic_num != **x))
            .map(|x| Fee { amount: f.amount, fee_sched: f.fee_sched, code_num: f.code_num, clinic_num: *x, prov_num: f.prov_num, ..Default::default() })
            .collect();
        let to_update: Vec<i64> = for_clinics.iter().filter(|x| (x.amount - f.amount).abs() >= 1e-6).map(|x| x.fee_num).collect();
        if !to_insert.is_empty() {
            let mut ins = to_insert.clone();
            insert_many(db, user_num, &mut ins, false)?;
            written.extend(to_insert);
        }
        if !to_update.is_empty() {
            update_amounts(db, &to_update, f.amount)?;
        }
    }
    Ok(())
}

/// UpdateFeeAmounts (POut.Double: two decimals).
fn update_amounts(db: &mut Db, nums: &[i64], amount: f64) -> Result<()> {
    if nums.is_empty() {
        return Ok(());
    }
    let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    db.execute(&format!("UPDATE fee SET Amount={} WHERE fee.FeeNum IN({list})", crate::report_daily::round_half_away_15(amount, 2)), ())?;
    Ok(())
}

/// DeleteGroupFees(feeNums).
pub fn delete_group_fee_nums(db: &mut Db, nums: &[i64]) -> Result<()> {
    if nums.is_empty() {
        return Ok(());
    }
    let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let fees = db.select::<Fee>(&format!("WHERE FeeNum IN ({list})"), ())?;
    delete_group_fees(db, &fees)
}

/// DeleteGroupFees: the same fee at the group's other clinics deleted.
pub fn delete_group_fees(db: &mut Db, fees: &[Fee]) -> Result<()> {
    if fees.is_empty() {
        return Ok(());
    }
    let groups = for_scheds(db, &fees.iter().map(|f| f.fee_sched).collect::<Vec<_>>())?;
    let mut del: Vec<i64> = vec![];
    for f in fees {
        if del.contains(&f.fee_num) {
            continue;
        }
        let Some(g) = group_for(&groups, f) else { continue };
        let c = clinic_nums(g);
        del.extend(exact_for_clinics(db, f.code_num, f.fee_sched, f.prov_num, &c)?.into_iter().map(|x| x.fee_num));
    }
    del.retain(|x| !fees.iter().any(|y| *x == y.fee_num));
    if del.is_empty() {
        return Ok(());
    }
    let mut d: Vec<i64> = vec![];
    for n in del {
        if !d.contains(&n) {
            d.push(n);
        }
    }
    delete_many(db, &d, false)
}

/// FeeCrud.UpdateComparison.
fn changed(a: &Fee, b: &Fee) -> bool {
    a.amount != b.amount
        || a.old_code != b.old_code
        || a.fee_sched != b.fee_sched
        || a.use_default_fee != b.use_default_fee
        || a.use_default_cov != b.use_default_cov
        || a.code_num != b.code_num
        || a.clinic_num != b.clinic_num
        || a.prov_num != b.prov_num
}

/// SyncGroupFees: the new and changed fees of a synch copied to their groups, the removed ones deleted from them.
pub fn sync_group_fees(db: &mut Db, user_num: i64, new: &[Fee], old: &[Fee]) -> Result<()> {
    let mut new: Vec<Fee> = new.to_vec();
    let mut old: Vec<Fee> = old.to_vec();
    crate::dotnet_sort::sort_by(&mut new, |a, b| a.fee_num.cmp(&b.fee_num));
    crate::dotnet_sort::sort_by(&mut old, |a, b| a.fee_num.cmp(&b.fee_num));
    let (mut ups, mut dels) = (vec![], vec![]);
    let (mut i, mut j) = (0, 0);
    loop {
        match (new.get(i), old.get(j)) {
            (None, None) => break,
            (Some(n), d) if d.is_none_or(|d| n.fee_num < d.fee_num) => {
                ups.push(n.clone());
                i += 1;
            }
            (n, Some(d)) if n.is_none_or(|n| d.fee_num < n.fee_num) => {
                dels.push(d.clone());
                j += 1;
            }
            (Some(n), Some(d)) => {
                if changed(n, d) {
                    ups.push(n.clone());
                }
                i += 1;
                j += 1;
            }
            _ => unreachable!(),
        }
    }
    upsert_group_fees(db, user_num, &ups)?;
    delete_group_fees(db, &dels)
}

/// Fees.ClearFkey(list): audit entries about the fees lose their key.
fn clear_fkey(db: &mut Db, nums: &[i64]) -> Result<()> {
    if nums.is_empty() {
        return Ok(());
    }
    let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    db.execute(&format!("UPDATE securitylog SET FKey=0 WHERE FKey IN ({list}) AND PermType IN (154)"), ())?;
    Ok(())
}

/// Fees.Insert: the group's other clinics first (when asked and groups are on), then the fee.
pub fn insert(db: &mut Db, user_num: i64, fee: &mut Fee, check_groups: bool) -> Result<i64> {
    fee.sec_user_num_entry = user_num;
    if check_groups && on(db)? {
        upsert_group_fees(db, user_num, std::slice::from_ref(fee))?;
    }
    Ok(db.insert(fee)?)
}

/// Fees.InsertMany.
pub fn insert_many(db: &mut Db, user_num: i64, fees: &mut [Fee], check_groups: bool) -> Result<()> {
    for f in fees.iter_mut() {
        f.sec_user_num_entry = user_num;
    }
    if check_groups && on(db)? {
        upsert_group_fees(db, user_num, fees)?;
    }
    for f in fees.iter_mut() {
        db.insert(f)?;
    }
    Ok(())
}

/// Fees.Update.
pub fn update(db: &mut Db, user_num: i64, fee: &Fee, old: &Fee, check_groups: bool) -> Result<()> {
    if check_groups && on(db)? {
        upsert_group_fees(db, user_num, std::slice::from_ref(fee))?;
    }
    db.update(fee, old)?;
    Ok(())
}

/// Fees.Delete(fee).
pub fn delete(db: &mut Db, fee: &Fee, check_groups: bool) -> Result<()> {
    if check_groups && on(db)? && one_for_sched_and_clinic(db, fee.fee_sched, fee.clinic_num)?.is_some() {
        delete_group_fee_nums(db, &[fee.fee_num])?;
    }
    clear_fkey(db, &[fee.fee_num])?;
    db.execute("DELETE FROM fee WHERE FeeNum=?", (fee.fee_num,))?;
    Ok(())
}

/// Fees.DeleteMany.
pub fn delete_many(db: &mut Db, nums: &[i64], check_groups: bool) -> Result<()> {
    if nums.is_empty() {
        return Ok(());
    }
    if check_groups && on(db)? {
        delete_group_fee_nums(db, nums)?;
    }
    clear_fkey(db, nums)?;
    let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    db.execute(&format!("DELETE FROM fee WHERE FeeNum IN ({list})"), ())?;
    Ok(())
}

/// FeeScheds.CopyFeeSchedule: the "to" fees of each clinic replaced by the "from" fees, one audit entry per fee.
pub fn copy_fee_schedule(db: &mut Db, user: &Userod, from: &FeeSched, clinic_from: i64, prov_from: i64, to: &FeeSched, clinics_to: &[i64], prov_to: i64) -> Result<()> {
    let mut clinics_to: Vec<i64> = clinics_to.to_vec();
    if clinics_to.is_empty() {
        clinics_to.push(0);
    }
    let list = clinics_to.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let local = db.select::<Fee>(&format!("WHERE FeeSched={} AND ClinicNum IN ({list}) AND ProvNum={prov_to}", to.fee_sched_num), ())?;
    for c in &clinics_to {
        db.execute(&format!("DELETE FROM fee WHERE FeeSched={} AND ClinicNum={c} AND ProvNum={prov_to}", to.fee_sched_num), ())?;
    }
    let src = db.select::<Fee>(&format!("WHERE FeeSched={} AND ClinicNum={clinic_from} AND ProvNum={prov_from} GROUP BY CodeNum", from.fee_sched_num), ())?;
    for c in &clinics_to {
        if src.is_empty() {
            let text = format!(
                "Fee Schedule \"{}\" copied to Fee Schedule \"{}\".\r\n  Note: Fee Schedule \"{}\" was empty and has overwritten Fee Schedule \"{}\".",
                from.description, to.description, from.description, to.description
            );
            security_log::write(db, user, EnumPermType::FeeSchedEdit, 0, &text, 0)?;
        }
        for s in &src {
            let mut f = s.clone();
            f.fee_num = 0;
            f.prov_num = prov_to;
            f.clinic_num = *c;
            f.fee_sched = to.fee_sched_num;
            insert(db, user.user_num, &mut f, true)?;
            let old = local.iter().find(|x| x.prov_num == f.prov_num && x.clinic_num == f.clinic_num && x.code_num == f.code_num && x.fee_sched == f.fee_sched);
            let code = db.select_one::<ProcedureCode>(s.code_num)?.map(|p| p.proc_code).unwrap_or_default();
            let mut text = format!("Fee Schedule \"{}\" copied to Fee Schedule \"{}\", ", from.description, to.description);
            if *c != 0 {
                text += &format!("To Clinic \"{}\", ", crate::clinics::desc(db, *c)?);
            }
            text += &format!("Proc Code \"{code}\", Fee \"{}\", ", crate::report_daily::dotnet_double(s.amount));
            if let Some(o) = old {
                text += &format!("Replacing Previous Fee \"{}\"", crate::report_daily::dotnet_double(o.amount));
            }
            security_log::write(db, user, EnumPermType::FeeSchedEdit, 0, &text, 0)?;
        }
    }
    Ok(())
}

/// String OrderBy (culture order: case-insensitive first).
fn cmp_text(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

// ---------------------------------------------------------------- the windows

/// Setup > Fee Schedule Groups (FormFeeSchedGroups).
#[derive(Clone, Debug, Default)]
pub struct GroupsView {
    /// All groups, by description (the grid shows them all: 24.3's filters only change the clinics grid's source).
    pub groups: Vec<FeeSchedGroup>,
    /// The visible clinics by abbreviation (the clinic filter's choices after "All").
    pub clinics: Vec<Clinic>,
    pub filter_text: String,
    /// 0 = All, else the index into `clinics` plus one.
    pub filter_clinic: usize,
    pub selected: Option<usize>,
    pub scheds: Vec<FeeSched>,
}

impl GroupsView {
    /// FillGridGroups: Group Name, Fee Schedule.
    pub fn rows(&self) -> Vec<[String; 2]> {
        self.groups
            .iter()
            .map(|g| [g.description.clone(), self.scheds.iter().find(|s| s.fee_sched_num == g.fee_sched_num).map(|s| s.description.clone()).unwrap_or_default()])
            .collect()
    }

    /// FilterFeeSchedGroups' filtered list (kept as 24.3 computes it; its grid still shows every group).
    pub fn filtered(&self) -> Vec<i64> {
        let text = self.filter_text.to_lowercase();
        let scheds: Vec<i64> = self.scheds.iter().filter(|s| s.description.to_lowercase().contains(&text)).map(|s| s.fee_sched_num).collect();
        let clinics: Vec<i64> = if self.filter_clinic == 0 { self.clinics.iter().map(|c| c.clinic_num).collect() } else { vec![self.clinics[self.filter_clinic - 1].clinic_num] };
        self.groups.iter().filter(|g| scheds.contains(&g.fee_sched_num) && clinic_nums(g).iter().any(|c| clinics.contains(c))).map(|g| g.fee_sched_group_num).collect()
    }
}

/// Edit Fee Schedule Group (FormFeeSchedGroupEdit).
#[derive(Clone, Debug, Default)]
pub struct GroupEdit {
    pub group: FeeSchedGroup,
    pub is_new: bool,
    pub description: String,
    /// The visible non-global fee schedules (FeeScheds.GetDeepCopy(true)).
    pub scheds: Vec<FeeSched>,
    pub fee_sched: Option<i64>,
    pub in_group: Vec<Clinic>,
    /// The other groups of the chosen schedule.
    pub others: Vec<FeeSchedGroup>,
    /// The user's clinics (Clinics.GetForUserod).
    pub user_clinics: Vec<Clinic>,
}

impl GroupEdit {
    /// GetAvailableClinics: the user's clinics not in this group or another group of the same schedule.
    pub fn available(&self) -> Vec<Clinic> {
        let mut used: Vec<i64> = self.in_group.iter().map(|c| c.clinic_num).collect();
        for o in &self.others {
            if o.fee_sched_group_num == self.group.fee_sched_group_num {
                continue;
            }
            used.extend(clinic_nums(o));
        }
        self.user_clinics.iter().filter(|c| !used.contains(&c.clinic_num)).cloned().collect()
    }

    pub fn clinic_row(c: &Clinic) -> [String; 2] {
        [c.abbr.clone(), format!("{}{}", c.description, if c.is_hidden { " (Hidden)" } else { "" })]
    }

    /// ValidateUserInput: the joined errors, then the no-clinics message.
    pub fn validate(&self) -> Option<String> {
        let mut err = String::new();
        if self.description.trim().is_empty() {
            err += "Please enter a description.\r\n";
        }
        if self.fee_sched.is_none() {
            err += "Please select a fee schedule.\r\n";
        }
        let mut bad = String::new();
        for c in &self.in_group {
            if self.others.iter().any(|o| clinic_nums(o).contains(&c.clinic_num)) {
                bad += &format!("\r\n {}", c.abbr);
            }
        }
        if !bad.is_empty() {
            err += &format!("The following clinic(s) already exist in a fee schedule group for the selected fee schedule:{bad}");
        }
        if !err.is_empty() {
            return Some(err);
        }
        if self.in_group.is_empty() {
            return Some("This group contains no clinics.  Clinics are required to make Fee Schedule Groups.".into());
        }
        None
    }

    /// Save's first question: a new group, one without clinics, or a changed schedule sets its initial fees.
    pub fn needs_initial_fees(&self) -> bool {
        self.is_new || clinic_nums(&self.group).is_empty() || Some(self.group.fee_sched_num) != self.fee_sched
    }

    /// An existing group whose clinics changed asks before updating the added clinics' fees.
    pub fn clinics_changed(&self) -> bool {
        let new: Vec<i64> = self.in_group.iter().map(|c| c.clinic_num).collect();
        let old = clinic_nums(&self.group);
        new.iter().any(|x| !old.contains(x)) || old.iter().any(|x| !new.contains(x))
    }
}

/// How Save sets a new group's fees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InitialFees {
    /// "Yes" and a clinic picked: that clinic's fees.
    FromClinic(i64),
    /// "No": the schedule's default fees.
    Default,
}

impl Session {
    /// Setup > Fee Schedule Groups: FeeSchedEdit, no clinic restriction, then FormFeeSchedGroups_Load.
    pub fn fee_groups_open(&mut self) -> Result<GroupsView> {
        self.require(EnumPermType::FeeSchedEdit)?;
        if self.user.clinic_is_restricted {
            return fail("You are restricted from accessing certain clinics.  Only user without clinic restrictions can edit Fee Schedule Groups.");
        }
        let mut groups = all(&mut self.db)?;
        crate::dotnet_sort::sort_by(&mut groups, |a, b| cmp_text(&a.description, &b.description));
        let mut clinics = self.db.select::<Clinic>("WHERE IsHidden=0", ())?;
        crate::dotnet_sort::sort_by(&mut clinics, |a, b| cmp_text(&a.abbr, &b.abbr));
        let scheds = self.fee_scheds_all()?;
        Ok(GroupsView { groups, clinics, scheds, ..Default::default() })
    }

    /// Closing the window: its audit entry.
    pub fn fee_groups_close(&mut self) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::FeeSchedEdit, 0, "Fee Schedule Groups", 0)
    }

    /// The groups read again after an edit (by description).
    pub fn fee_groups_refresh(&mut self, v: &mut GroupsView) -> Result<()> {
        let mut groups = all(&mut self.db)?;
        crate::dotnet_sort::sort_by(&mut groups, |a, b| cmp_text(&a.description, &b.description));
        v.groups = groups;
        if v.selected.is_some_and(|i| i >= v.groups.len()) {
            v.selected = None;
        }
        Ok(())
    }

    /// FillGridClinics: the selected group's clinics by abbreviation.
    pub fn fee_groups_clinics(&mut self, v: &GroupsView) -> Result<Vec<[String; 2]>> {
        let Some(g) = v.selected.and_then(|i| v.groups.get(i)) else { return Ok(vec![]) };
        let nums = clinic_nums(g);
        let mut cl: Vec<Clinic> = self.db.select::<Clinic>("", ())?.into_iter().filter(|c| nums.contains(&c.clinic_num)).collect();
        crate::dotnet_sort::sort_by(&mut cl, |a, b| cmp_text(&a.abbr, &b.abbr));
        Ok(cl.iter().map(GroupEdit::clinic_row).collect())
    }

    /// The edit window for a group (None: Add).
    pub fn fee_group_edit_open(&mut self, group: Option<FeeSchedGroup>) -> Result<GroupEdit> {
        let is_new = group.is_none();
        let group = group.unwrap_or_default();
        let nums = clinic_nums(&group);
        // Clinics.GetClinics: in the group's order, clinic 0 skipped.
        let mut in_group: Vec<Clinic> = vec![];
        for n in &nums {
            if *n != 0 {
                in_group.push(self.db.select_one::<Clinic>(*n)?.unwrap_or_default());
            }
        }
        let others = if group.fee_sched_num > 0 {
            all_for_sched(&mut self.db, group.fee_sched_num)?.into_iter().filter(|x| x.fee_sched_group_num != group.fee_sched_group_num).collect()
        } else {
            vec![]
        };
        let scheds: Vec<FeeSched> = self.fee_scheds_all()?.into_iter().filter(|s| !s.is_global && !s.is_hidden).collect();
        let fee_sched = scheds.iter().find(|s| s.fee_sched_num == group.fee_sched_num).map(|s| s.fee_sched_num);
        let user = self.user.clone();
        let user_clinics = crate::clinics::for_user(&mut self.db, &user, false)?;
        Ok(GroupEdit { description: group.description.clone(), group, is_new, scheds, fee_sched, in_group, others, user_clinics })
    }

    /// comboFeeSched_SelectedIndexChanged.
    pub fn fee_group_edit_sched(&mut self, e: &mut GroupEdit, sched: i64) -> Result<()> {
        e.fee_sched = Some(sched);
        e.others = all_for_sched(&mut self.db, sched)?.into_iter().filter(|x| x.fee_sched_group_num != e.group.fee_sched_group_num).collect();
        Ok(())
    }

    /// butRight / butLeft (both refuse without a schedule).
    pub fn fee_group_edit_move(&mut self, e: &mut GroupEdit, add: &[i64], remove: &[i64]) -> Result<()> {
        if e.fee_sched.is_none() {
            return fail("Please select a fee schedule before selecting clinics.");
        }
        let avail = e.available();
        for n in add {
            if let Some(c) = avail.iter().find(|c| c.clinic_num == *n) {
                e.in_group.push(c.clone());
            }
        }
        e.in_group.retain(|c| !remove.contains(&c.clinic_num));
        Ok(())
    }

    /// Delete (after Yes).
    pub fn fee_group_delete(&mut self, e: &GroupEdit) -> Result<()> {
        self.db.execute("DELETE FROM feeschedgroup WHERE FeeSchedGroupNum=?", (e.group.fee_sched_group_num,))?;
        Ok(())
    }

    /// Save after its questions: `initial` for a group that sets its initial fees (None for an existing group, whose
    /// added clinics take the group's fees). Then the parent inserts or updates the row.
    pub fn fee_group_save(&mut self, e: &mut GroupEdit, initial: Option<InitialFees>) -> Result<FeeSchedGroup> {
        let sched_num = e.fee_sched.unwrap_or(0);
        let sched = self.db.select_one::<FeeSched>(sched_num)?.unwrap_or_default();
        let mut new: Vec<i64> = e.in_group.iter().map(|c| c.clinic_num).collect();
        let user = self.user.clone();
        if e.needs_initial_fees() {
            match initial {
                Some(InitialFees::FromClinic(master)) => {
                    new.retain(|x| *x != master);
                    copy_fee_schedule(&mut self.db, &user, &sched, master, 0, &sched, &new, 0)?;
                    new.push(master);
                }
                _ => copy_fee_schedule(&mut self.db, &user, &sched, 0, 0, &sched, &new, 0)?,
            }
        } else if e.clinics_changed() {
            let old = clinic_nums(&e.group);
            let sync: Vec<i64> = new.iter().filter(|x| !old.contains(x)).copied().collect();
            if !sync.is_empty() {
                copy_fee_schedule(&mut self.db, &user, &sched, old[0], 0, &sched, &sync, 0)?;
            }
        }
        e.group.description = e.description.clone();
        e.group.fee_sched_num = sched_num;
        set_clinic_nums(&mut e.group, &new);
        let mut g = e.group.clone();
        if e.is_new {
            self.db.insert(&mut g)?;
        } else {
            let old = self.db.select_one::<FeeSchedGroup>(g.fee_sched_group_num)?.unwrap_or_default();
            self.db.update(&g, &old)?;
        }
        Ok(g)
    }
}
