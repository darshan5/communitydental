//! Setup > Fee Schedules (FormFeeScheds, FrmFeeSchedEdit) and Lists > Procedure Codes (FormProcCodes: the codes by
//! category with the fees of up to three fee schedules, edited in the grid and saved when the window closes or the
//! fee schedules change, with 24.3's audit entries).
use crate::format::{compare_codes, currency};
use crate::{fail, security_log, Result, Session};
use cd_model::*;

pub const FEE_SCHED_TYPES: [&str; 5] = ["Normal", "CoPay", "Out of Network", "FixedBenefit", "ManualBlueBook"];

fn type_name(t: FeeScheduleType) -> &'static str {
    t.name()
}

/// .NET's ToString("n"): 1,234.50.
pub fn fmt_n(x: f64) -> String {
    let neg = x < 0.0;
    let s = format!("{:.2}", x.abs());
    let (int, frac) = s.split_once('.').unwrap();
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}.{frac}", if neg { "-" } else { "" })
}

/// The Fee Schedules window.
#[derive(Clone, Debug, Default)]
pub struct FeeSchedList {
    pub all: Vec<FeeSched>,
    /// The type list's selections, in FeeScheduleType order.
    pub types: [bool; 5],
    pub show_hidden: bool,
    pub can_clean_up: bool,
    pub changed: bool,
}

impl FeeSchedList {
    /// FillGrid: Description, Type, Hidden for the chosen types, by item order.
    pub fn rows(&self) -> Vec<(i64, Vec<String>)> {
        let mut list: Vec<&FeeSched> = vec![];
        for (i, on) in self.types.iter().enumerate() {
            if *on {
                list.extend(self.all.iter().filter(|f| f.fee_sched_type.0 == i as i64));
            }
        }
        let mut list: Vec<&FeeSched> = list.into_iter().collect();
        crate::dotnet_sort::sort_by(&mut list, |a, b| a.item_order.cmp(&b.item_order));
        list.into_iter()
            .filter(|f| !f.is_hidden || self.show_hidden)
            .map(|f| (f.fee_sched_num, vec![f.description.clone(), type_name(f.fee_sched_type).into(), if f.is_hidden { "X".into() } else { String::new() }]))
            .collect()
    }

    /// Sort is only offered with every type shown.
    pub fn can_sort(&self) -> bool {
        self.types.iter().all(|x| *x)
    }
}

/// The fee schedule window.
#[derive(Clone, Debug, Default)]
pub struct FeeSchedEdit {
    pub sched: FeeSched,
    pub is_new: bool,
    pub description: String,
    pub type_index: usize,
    pub hidden: bool,
    pub global: bool,
}

impl Session {
    fn signal(&mut self, t: InvalidType) -> Result<()> {
        let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    pub(crate) fn fee_scheds_all(&mut self) -> Result<Vec<FeeSched>> {
        Ok(self.db.select::<FeeSched>("ORDER BY ItemOrder", ())?)
    }

    /// Setup > Fee Schedules: FeeSchedEdit permission, the item orders made sequential when they are not (and the
    /// window then counts as changed), every type chosen but Manual Blue Book unless that feature is on.
    pub fn fee_scheds_open(&mut self) -> Result<FeeSchedList> {
        self.require(EnumPermType::FeeSchedEdit)?;
        let mut all = self.fee_scheds_all()?;
        let mut changed = false;
        crate::dotnet_sort::sort_by(&mut all, |a, b| a.item_order.cmp(&b.item_order));
        if all.iter().enumerate().any(|(i, f)| f.item_order != i as i32) {
            changed = true;
            self.fee_sched_correct_order()?;
            all = self.fee_scheds_all()?;
        }
        let blue_book = self.db.pref("AllowedFeeSchedsAutomate")?.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0) == 1;
        let can_clean_up = self.has_permission(EnumPermType::SecurityAdmin)?;
        Ok(FeeSchedList { all, types: [true, true, true, true, blue_book], show_hidden: false, can_clean_up, changed })
    }

    /// FeeScheds.CorrectFeeSchedOrder.
    fn fee_sched_correct_order(&mut self) -> Result<()> {
        self.db.execute(
            "UPDATE feesched,(SELECT @neworder:=-1) a,(SELECT FeeSchedNum,(@neworder := @neworder+1) AS NewOrderCol FROM feesched ORDER BY ItemOrder) AS feesched2 SET feesched.ItemOrder=feesched2.NewOrderCol WHERE feesched.FeeSchedNum=feesched2.FeeSchedNum",
            (),
        )?;
        Ok(())
    }

    pub fn fee_scheds_refresh(&mut self, v: &mut FeeSchedList) -> Result<()> {
        v.all = self.fee_scheds_all()?;
        Ok(())
    }

    /// Up (-1) or Down (+1): the two rows' item orders swapped. Returns the row to select.
    pub fn fee_sched_move(&mut self, v: &mut FeeSchedList, row: Option<usize>, dir: i32) -> Result<usize> {
        let Some(i) = row else { return fail("Please select a fee schedule first.") };
        let rows = v.rows();
        let j = i as i32 + dir;
        if j < 0 || j as usize >= rows.len() {
            return Ok(i);
        }
        let (a, b) = (rows[i].0, rows[j as usize].0);
        let fa = v.all.iter().find(|f| f.fee_sched_num == a).cloned().unwrap();
        let fb = v.all.iter().find(|f| f.fee_sched_num == b).cloned().unwrap();
        let mut na = fa.clone();
        na.item_order = fb.item_order;
        self.db.update(&na, &fa)?;
        let mut nb = fb.clone();
        nb.item_order = fa.item_order;
        self.db.update(&nb, &fb)?;
        v.changed = true;
        self.fee_scheds_refresh(v)?;
        Ok(j as usize)
    }

    /// Set Order then a click on another row: FeeScheds.RepositionFeeSched.
    pub fn fee_sched_reposition(&mut self, v: &mut FeeSchedList, moving: i64, to_row: usize) -> Result<()> {
        let Some(f) = v.all.iter().find(|f| f.fee_sched_num == moving).cloned() else { return Ok(()) };
        let rows = v.rows();
        let Some(target) = rows.get(to_row).and_then(|r| v.all.iter().find(|x| x.fee_sched_num == r.0)) else { return Ok(()) };
        let new_order = target.item_order;
        self.db.execute(&format!("UPDATE feesched SET ItemOrder={new_order} WHERE FeeSchedNum=?"), (f.fee_sched_num,))?;
        self.db.execute(&format!("UPDATE feesched SET ItemOrder=ItemOrder-1 WHERE ItemOrder >{} AND FeeSchedNum !=?", f.item_order), (f.fee_sched_num,))?;
        self.db.execute(&format!("UPDATE feesched SET ItemOrder=ItemOrder+1 WHERE ItemOrder >= {new_order} AND FeeSchedNum !=?"), (f.fee_sched_num,))?;
        v.changed = true;
        self.fee_scheds_refresh(v)
    }

    /// Sort (every type shown): by type then description (FeeScheds.SortFeeSched). 24.3 does not mark the window changed.
    pub fn fee_scheds_sort(&mut self, v: &mut FeeSchedList) -> Result<()> {
        self.db.execute(
            "UPDATE feesched,(SELECT @neworder:=-1) a,(SELECT FeeSchedNum,(@neworder := @neworder+1) AS NewOrderCol FROM feesched ORDER BY FeeSchedType,Description) AS feesched2 SET feesched.ItemOrder=feesched2.NewOrderCol WHERE feesched.FeeSchedNum=feesched2.FeeSchedNum",
            (),
        )?;
        self.fee_scheds_refresh(v)
    }

    /// Closing: the FeeScheds signal when anything changed.
    pub fn fee_scheds_close(&mut self, v: &FeeSchedList) -> Result<()> {
        if v.changed {
            self.signal(InvalidType::FeeScheds)?;
        }
        Ok(())
    }

    /// Add (with the one type chosen, if only one) or double-click.
    pub fn fee_sched_edit_open(&mut self, v: &FeeSchedList, num: Option<i64>) -> FeeSchedEdit {
        match num.and_then(|n| v.all.iter().find(|f| f.fee_sched_num == n)) {
            Some(f) => FeeSchedEdit { sched: f.clone(), is_new: false, description: f.description.clone(), type_index: f.fee_sched_type.0 as usize, hidden: f.is_hidden, global: f.is_global },
            None => {
                let chosen: Vec<usize> = v.types.iter().enumerate().filter(|(_, x)| **x).map(|(i, _)| i).collect();
                let t = if chosen.len() == 1 { chosen[0] } else { 0 };
                let sched = FeeSched { item_order: v.all.len() as i32, fee_sched_type: FeeScheduleType(t as i64), ..Default::default() };
                FeeSchedEdit { sched, is_new: true, description: String::new(), type_index: t, hidden: false, global: true }
            }
        }
    }

    /// Checking Hidden on an existing schedule: the plans question first (returned to ask), and refusals when providers
    /// or non-deleted patients use it.
    pub fn fee_sched_hide_check(&mut self, e: &FeeSchedEdit) -> Result<Option<String>> {
        if e.sched.fee_sched_num == 0 {
            return Ok(None);
        }
        let plans = self.db.rows("SELECT COUNT(*) FROM insplan WHERE FeeSched=?", (e.sched.fee_sched_num,))?[0][0].as_i64();
        Ok((plans > 0).then(|| format!("This fee schedule is tied to {plans} insurance plans. Continue?")))
    }

    /// After the plans question (or with no plans): providers and patients using it refuse.
    pub fn fee_sched_hide_refusal(&mut self, e: &FeeSchedEdit) -> Result<Option<String>> {
        let provs: Vec<String> = self.db.select::<Provider>("WHERE IsHidden = 0 AND FeeSched = ? ORDER BY ItemOrder", (e.sched.fee_sched_num,))?.into_iter().map(|p| p.abbr).collect();
        if !provs.is_empty() {
            return Ok(Some(format!("Cannot hide. Fee schedule is currently in use by the following providers:\r\n{}", provs.join(", "))));
        }
        let pats: Vec<String> = self
            .db
            .select::<Patient>("WHERE FeeSched = ? AND PatStatus != 4", (e.sched.fee_sched_num,))?
            .into_iter()
            .map(|p| format!("{}, {}", p.l_name, p.f_name))
            .collect();
        if !pats.is_empty() {
            return Ok(Some(format!("Cannot hide. Fee schedule currently in use by the following non-deleted patients:\r\n{}", pats.join("\r\n"))));
        }
        Ok(None)
    }

    /// Save, with 24.3's NEW / EDIT Fee Schedule audit entry.
    pub fn fee_sched_save(&mut self, v: &mut FeeSchedList, e: &mut FeeSchedEdit) -> Result<()> {
        if e.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        if self.db.pref("ShowFeeSchedGroups")?.as_deref() == Some("1") && e.global && e.sched.fee_sched_num > 0 {
            if !self.db.rows("SELECT 1 FROM feeschedgroup WHERE FeeSchedNum=? LIMIT 1", (e.sched.fee_sched_num,))?.is_empty() {
                return fail("Not allowed to make Fee Schedule global, a Fee Schedule Group exists for this Fee Schedule.");
            }
        }
        let blue_book = self.db.pref("AllowedFeeSchedsAutomate")?.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0) == 1;
        if e.is_new && e.type_index == 4 && !blue_book {
            return fail("Manual Blue Book fee schedules can only be created when the Blue Book feature is on.");
        }
        let old = e.sched.clone();
        e.sched.description = e.description.clone();
        e.sched.fee_sched_type = FeeScheduleType(e.type_index as i64);
        e.sched.is_hidden = e.hidden;
        e.sched.is_global = e.global;
        let f = &mut e.sched;
        let tf = |b: bool| if b { "True" } else { "False" };
        let log = if e.is_new {
            f.sec_user_num_entry = self.user.user_num;
            self.db.insert(f)?;
            format!("NEW Fee Schedule: \"{}\", Num:{}, Type:{}, Global:{}, Hidden:{}", f.description, f.fee_sched_num, type_name(f.fee_sched_type), tf(f.is_global), tf(f.is_hidden))
        } else {
            self.db.update(&*f, &old)?;
            let mut l = format!("EDIT Fee Schedule: \"{}\"", old.description);
            if f.description != old.description {
                l += &format!(" to \"{}\"", f.description);
            }
            if f.fee_sched_type != old.fee_sched_type {
                l += &format!(", from Type:{} to Type:{}", type_name(old.fee_sched_type), type_name(f.fee_sched_type));
            }
            if f.is_global != old.is_global {
                l += &format!(", Global:{}", tf(f.is_global));
            }
            if f.is_hidden != old.is_hidden {
                l += &format!(", Hidden:{}", tf(f.is_hidden));
            }
            l
        };
        let now = self.db.now()?;
        let user = self.user.clone();
        let num = e.sched.fee_sched_num;
        security_log::write_full(&mut self.db, &user, EnumPermType::FeeSchedEdit, 0, &log, num, now)?;
        e.is_new = false;
        v.changed = true;
        self.fee_scheds_refresh(v)
    }
}

/// One of the three fee columns' choices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeeColumn {
    /// 0: none (columns 2 and 3 only).
    pub fee_sched: i64,
    pub prov: i64,
    /// The column's clinic (0 Default; always 0 without clinics or for a global schedule).
    pub clinic: i64,
    /// Fee schedule groups on: the column's Groups box, and the group chosen in place of a clinic.
    pub groups: bool,
    pub group: Option<FeeSchedGroup>,
}

/// Lists > Procedure Codes.
#[derive(Clone, Debug, Default)]
pub struct ProcCodesView {
    pub cats: Vec<Def>,
    pub cats_chosen: Vec<i64>,
    pub show_hidden: bool,
    pub can_show_hidden: bool,
    pub abbr: String,
    pub descript: String,
    pub code: String,
    /// 0 Category, 1 ProcCode.
    pub sort: usize,
    pub scheds: Vec<FeeSched>,
    pub provs: Vec<Provider>,
    pub cols: [FeeColumn; 3],
    pub codes: Vec<ProcedureCode>,
    /// The fees shown, and as last read (saved by difference).
    pub fees: Vec<Fee>,
    pub fees_db: Vec<Fee>,
    /// Audit entries made by edits, written when the fees are saved: (perm, text, fkey, previous).
    pub logs: Vec<(EnumPermType, String, i64, chrono::NaiveDateTime)>,
    pub needs_synch: bool,
    pub can_edit_codes: bool,
    pub codes_changed: bool,
    /// Clinics on: each column's clinic box offers Default and the user's clinics.
    pub clinics_on: bool,
    pub clinic_choices: Vec<(i64, String)>,
    /// ShowFeeSchedGroups: each column has a Groups box; checked, the column shows a group's fees.
    pub groups_on: bool,
    pub group_choices: [Vec<FeeSchedGroup>; 3],
    /// The user's clinics (Clinics.GetForUserod).
    pub user_clinics: Vec<i64>,
}

/// A grid row: the code and its cells (Category, Description, Abbr, Code, Fee 1, Fee 2, Fee 3), with each fee's
/// color kind (0 default, 1 provider).
#[derive(Clone, Debug)]
pub struct ProcCodeRow {
    pub code_num: i64,
    pub cells: Vec<String>,
    pub fee_prov: [bool; 3],
    /// The fee is a clinic override (24.3's Clinic, or Provider and Clinic, color).
    pub fee_clinic: [bool; 3],
}

/// Fees.GetFeeFromList: the exact clinic and provider, then the provider override, then the clinic override, then the
/// default; global schedules only have the default.
impl ProcCodesView {
    /// The column's group when its Groups box is checked and a group is chosen (clinics and groups on).
    pub fn col_group(&self, i: usize) -> Option<&FeeSchedGroup> {
        if self.clinics_on && self.groups_on && self.cols[i].groups && !self.group_choices[i].is_empty() {
            self.cols[i].group.as_ref()
        } else {
            None
        }
    }

    /// The clinic the column's fees are shown and edited for: the group's first clinic, else the clinic box.
    pub fn col_clinic(&self, i: usize) -> i64 {
        if !self.clinics_on {
            return 0;
        }
        match self.col_group(i) {
            Some(g) => crate::fee_groups::clinic_nums(g).first().copied().unwrap_or(0),
            None => self.cols[i].clinic,
        }
    }

    /// The clinics whose fees are read for the column.
    fn col_clinics(&self, i: usize) -> Vec<i64> {
        if !self.clinics_on {
            return vec![0];
        }
        match self.col_group(i) {
            Some(g) => crate::fee_groups::clinic_nums(g),
            None => vec![self.cols[i].clinic],
        }
    }
}

fn fee_index(fees: &[Fee], code: i64, sched: i64, clinic: i64, prov: i64, global: bool) -> Option<usize> {
    let (clinic, prov) = if global { (0, 0) } else { (clinic, prov) };
    let find = |c: i64, p: i64| fees.iter().position(|f| f.code_num == code && f.fee_sched == sched && f.clinic_num == c && f.prov_num == p);
    if let Some(i) = find(clinic, prov) {
        return Some(i);
    }
    if global {
        return None;
    }
    find(0, prov).or_else(|| find(clinic, 0)).or_else(|| find(0, 0))
}

fn fee_from_list(fees: &[Fee], code: i64, sched: i64, clinic: i64, prov: i64, global: bool) -> Option<&Fee> {
    fee_index(fees, code, sched, clinic, prov, global).map(|i| &fees[i])
}

impl ProcCodesView {
    fn sched(&self, i: usize) -> Option<&FeeSched> {
        let n = self.cols[i].fee_sched;
        if n == 0 {
            None
        } else {
            self.scheds.iter().find(|s| s.fee_sched_num == n)
        }
    }

    /// FillGrid.
    pub fn rows(&self) -> Vec<ProcCodeRow> {
        let chosen: Vec<&Def> = self.cats.iter().filter(|d| self.cats_chosen.contains(&d.def_num)).collect();
        let mut list: Vec<&ProcedureCode> = vec![];
        for d in &chosen {
            let mut in_cat: Vec<&ProcedureCode> = self.codes.iter().filter(|c| c.proc_cat == d.def_num).collect();
            if self.sort == 0 {
                in_cat.sort_by(|a, b| compare_codes(&a.proc_code, &b.proc_code));
            }
            list.extend(in_cat);
        }
        if self.sort == 1 {
            list.sort_by(|a, b| compare_codes(&a.proc_code, &b.proc_code));
        }
        let (a, d, c) = (self.abbr.to_lowercase(), self.descript.to_lowercase(), self.code.to_lowercase());
        list.retain(|x| x.abbr_desc.to_lowercase().contains(&a) && x.descript.to_lowercase().contains(&d) && x.proc_code.to_lowercase().contains(&c));
        let mut last = String::new();
        let mut out = vec![];
        for p in list {
            let cat = self.cats.iter().find(|d| d.def_num == p.proc_cat).map(|d| d.item_name.clone()).unwrap_or_default();
            let cat_cell = if self.sort == 0 && cat != last {
                last = cat.clone();
                cat
            } else {
                String::new()
            };
            let mut cells = vec![cat_cell, p.descript.clone(), p.abbr_desc.clone(), p.proc_code.clone()];
            let mut fee_prov = [false; 3];
            let mut fee_clinic = [false; 3];
            for i in 0..3 {
                let fee = self.sched(i).and_then(|s| fee_from_list(&self.fees, p.code_num, s.fee_sched_num, self.col_clinic(i), self.cols[i].prov, s.is_global));
                match fee {
                    Some(f) if f.amount != -1.0 => {
                        cells.push(fmt_n(f.amount));
                        fee_prov[i] = f.prov_num != 0;
                        fee_clinic[i] = f.clinic_num != 0;
                    }
                    _ => cells.push(String::new()),
                }
            }
            out.push(ProcCodeRow { code_num: p.code_num, cells, fee_prov, fee_clinic });
        }
        out
    }
}

impl Session {
    /// Lists > Procedure Codes (shown with the Hidden box): the visible schedules, the categories (all chosen), the
    /// first schedule in column 1, the sort and show-hidden preferences.
    pub fn proc_codes_open(&mut self) -> Result<ProcCodesView> {
        let mut v = ProcCodesView {
            can_show_hidden: true,
            show_hidden: self.db.pref("ProcCodeListShowHidden")?.as_deref() == Some("1"),
            sort: self.db.pref("ProcCodeListSortOrder")?.and_then(|s| s.parse().ok()).unwrap_or(0),
            scheds: self.db.select::<FeeSched>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?,
            provs: self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?,
            can_edit_codes: self.has_permission(EnumPermType::ProcCodeEdit)?,
            ..Default::default()
        };
        self.proc_codes_fill_cats(&mut v, true)?;
        v.cols[0].fee_sched = v.scheds.first().map_or(0, |s| s.fee_sched_num);
        v.clinics_on = crate::clinics::enabled(&mut self.db)?;
        v.groups_on = crate::fee_groups::on(&mut self.db)?;
        let user = self.user.clone();
        v.user_clinics = crate::clinics::for_user(&mut self.db, &user, false)?.iter().map(|c| c.clinic_num).collect();
        if v.clinics_on {
            let user = self.user.clone();
            v.clinic_choices = crate::clinics_setup::picker(&mut self.db, &user, false, true, "Default")?.0;
            // FillFeeSchedules: a non-global schedule newly chosen takes the current clinic.
            let cur = crate::clinics::current();
            if v.sched(0).is_some_and(|s| !s.is_global) {
                v.cols[0].clinic = cur;
            }
        }
        v.codes = self.db.select::<ProcedureCode>("ORDER BY ProcCat,ProcCode", ())?;
        self.proc_codes_fees(&mut v, false)?;
        Ok(v)
    }

    /// FillCats: the categories (hidden ones too when Show Hidden), keeping the choices.
    pub fn proc_codes_fill_cats(&mut self, v: &mut ProcCodesView, all: bool) -> Result<()> {
        let sql = if v.show_hidden { "WHERE Category = ? ORDER BY ItemOrder" } else { "WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder" };
        v.cats = self.db.select::<Def>(sql, (DefCat::ProcCodeCats.0,))?;
        if all {
            v.cats_chosen = v.cats.iter().map(|d| d.def_num).collect();
        } else {
            let keep = v.cats_chosen.clone();
            v.cats_chosen = v.cats.iter().filter(|d| keep.contains(&d.def_num)).map(|d| d.def_num).collect();
        }
        Ok(())
    }

    /// SynchAndFillListFees: the edits saved first when asked, then the fees of the three schedules read again and the
    /// edits' audit entries written.
    pub fn proc_codes_fees(&mut self, v: &mut ProcCodesView, synch: bool) -> Result<()> {
        if synch {
            self.fees_sync(&v.fees, &v.fees_db)?;
            v.needs_synch = false;
        }
        // Fees.GetListForSchedsAndClinics: each column's schedule for the default and its clinic (or its group's clinics).
        let clinics = |i: usize| format!("0,{}", v.col_clinics(i).iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
        let mut sql = format!("WHERE (FeeSched={} AND ClinicNum IN({}) AND ProvNum IN(0,{}))", v.cols[0].fee_sched, clinics(0), v.cols[0].prov);
        for i in 1..3 {
            if v.cols[i].fee_sched != 0 {
                sql += &format!(" OR (FeeSched={} AND ClinicNum IN({}) AND ProvNum IN(0,{}))", v.cols[i].fee_sched, clinics(i), v.cols[i].prov);
            }
        }
        v.fees = self.db.select::<Fee>(&sql, ())?;
        v.fees_db = v.fees.clone();
        let user = self.user.clone();
        for (perm, text, fkey, prev) in std::mem::take(&mut v.logs) {
            security_log::write_full(&mut self.db, &user, perm, 0, &text, fkey, prev)?;
        }
        Ok(())
    }

    /// Fees.SynchList: the groups' fees, then the fees themselves.
    pub fn fees_synch_list(&mut self, new: &[Fee], db: &[Fee]) -> Result<()> {
        self.fees_sync(new, db)
    }

    /// FeeCrud.Sync: inserts (in 24.3's sorted order), updates of changed rows, deletes (with ClearFkey).
    fn fees_sync(&mut self, new: &[Fee], db: &[Fee]) -> Result<()> {
        // Fees.SynchList: the groups' other clinics first.
        if crate::fee_groups::on(&mut self.db)? {
            crate::fee_groups::sync_group_fees(&mut self.db, self.user.user_num, new, db)?;
        }
        let mut new: Vec<Fee> = new.to_vec();
        let mut db: Vec<Fee> = db.to_vec();
        crate::dotnet_sort::sort_by(&mut new, |a, b| a.fee_num.cmp(&b.fee_num));
        crate::dotnet_sort::sort_by(&mut db, |a, b| a.fee_num.cmp(&b.fee_num));
        let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
        let (mut i, mut j) = (0, 0);
        while i < new.len() || j < db.len() {
            match (new.get(i), db.get(j)) {
                (Some(n), None) => {
                    ins.push(n.clone());
                    i += 1;
                }
                (None, Some(d)) => {
                    del.push(d.fee_num);
                    j += 1;
                }
                (Some(n), Some(d)) if n.fee_num < d.fee_num => {
                    ins.push(n.clone());
                    i += 1;
                }
                (Some(n), Some(d)) if n.fee_num > d.fee_num => {
                    del.push(d.fee_num);
                    j += 1;
                }
                (Some(n), Some(d)) => {
                    upd.push((n.clone(), d.clone()));
                    i += 1;
                    j += 1;
                }
                (None, None) => break,
            }
        }
        for mut f in ins {
            f.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut f)?;
        }
        for (n, d) in upd {
            self.db.update(&n, &d)?;
        }
        for n in del {
            self.db.execute("UPDATE securitylog SET FKey=0 WHERE FKey=? AND PermType IN (154)", (n,))?;
            self.db.execute("DELETE FROM fee WHERE FeeNum=?", (n,))?;
        }
        Ok(())
    }

    /// A fee schedule or provider choice changed: edits saved, fees read again.
    pub fn proc_codes_set_column(&mut self, v: &mut ProcCodesView, i: usize, mut col: FeeColumn) -> Result<()> {
        // FillFeeSchedules' clinic rules: a global schedule has no clinic; a non-global schedule chosen after a
        // global one (or none, for column 1) takes the current clinic.
        if v.clinics_on {
            let new_global = v.scheds.iter().find(|s| s.fee_sched_num == col.fee_sched).is_some_and(|s| s.is_global);
            let old_global_or_none = v.cols[i].fee_sched == 0 && i == 0 || v.sched(i).is_none_or(|s| s.is_global);
            if col.fee_sched == 0 || new_global {
                col.clinic = 0;
            } else if col.fee_sched != v.cols[i].fee_sched && old_global_or_none {
                col.clinic = crate::clinics::current();
            }
        } else {
            col.clinic = 0;
        }
        v.cols[i] = col;
        self.proc_codes_fill_groups(v)?;
        let synch = v.needs_synch;
        self.proc_codes_fees(v, synch)
    }

    /// FillComboBoxes' group boxes (clinics and groups on, some Groups box checked): for each checked column with a
    /// schedule, the schedule's groups holding one of the user's clinics (by the user's clinic order, empty groups
    /// left out), keeping the chosen group or else taking the first.
    pub fn proc_codes_fill_groups(&mut self, v: &mut ProcCodesView) -> Result<()> {
        let prev: Vec<i64> = (0..3).map(|i| v.cols[i].group.as_ref().map_or(0, |g| g.fee_sched_group_num)).collect();
        v.group_choices = Default::default();
        for i in 0..3 {
            v.cols[i].group = None;
        }
        if !(v.clinics_on && v.groups_on && v.cols.iter().any(|c| c.groups)) {
            return Ok(());
        }
        let scheds: Vec<i64> = v.cols.iter().map(|c| c.fee_sched).filter(|n| *n > 0).collect();
        let groups = crate::fee_groups::for_scheds(&mut self.db, &scheds)?;
        for i in 0..3 {
            let sched = v.cols[i].fee_sched;
            let mine: Vec<&FeeSchedGroup> = groups.iter().filter(|g| g.fee_sched_num == sched).collect();
            if sched <= 0 || !v.cols[i].groups || mine.is_empty() {
                continue;
            }
            for c in &v.user_clinics {
                for g in mine.iter().filter(|g| crate::fee_groups::clinic_nums(g).contains(c)) {
                    let nums = crate::fee_groups::clinic_nums(g);
                    if nums.is_empty() || !nums.iter().any(|x| v.user_clinics.contains(x)) || v.group_choices[i].iter().any(|x| x.fee_sched_group_num == g.fee_sched_group_num) {
                        continue;
                    }
                    v.group_choices[i].push((*g).clone());
                    if g.fee_sched_group_num == prev[i] {
                        v.cols[i].group = Some((*g).clone());
                    }
                }
                if v.cols[i].group.is_none() {
                    v.cols[i].group = v.group_choices[i].first().cloned();
                }
            }
        }
        Ok(())
    }

    /// A Groups box checked or cleared: checking clears the clinic box; the edits are saved and the fees read again.
    pub fn proc_codes_set_groups(&mut self, v: &mut ProcCodesView, i: usize, checked: bool) -> Result<()> {
        v.cols[i].groups = checked;
        if checked {
            v.cols[i].clinic = 0;
        }
        self.proc_codes_fill_groups(v)?;
        let synch = v.needs_synch;
        self.proc_codes_fees(v, synch)
    }

    /// A group chosen in a column's group box.
    pub fn proc_codes_set_group(&mut self, v: &mut ProcCodesView, i: usize, group_num: i64) -> Result<()> {
        v.cols[i].group = v.group_choices[i].iter().find(|g| g.fee_sched_group_num == group_num).cloned();
        let synch = v.needs_synch;
        self.proc_codes_fees(v, synch)
    }

    /// A fee typed into the grid (GridCellUpdateAndSecurityCheck, no clinics or groups): returns the text the cell
    /// shows afterwards.
    pub fn proc_codes_edit_fee(&mut self, v: &mut ProcCodesView, code_num: i64, col: usize, text: &str) -> Result<String> {
        let Some(sched) = (if col == 0 || v.cols[col].fee_sched != 0 { v.sched(col).cloned() } else { None }) else { return Ok(String::new()) };
        let prov = v.cols[col].prov;
        let clinic = v.col_clinic(col);
        let editing_group = v.col_group(col).is_some();
        let idx = fee_index(&v.fees, code_num, sched.fee_sched_num, clinic, prov, sched.is_global);
        let shown = |f: Option<&Fee>| match f {
            Some(f) if f.amount != -1.0 => fmt_n(f.amount),
            _ => String::new(),
        };
        if !self.has_permission(EnumPermType::FeeSchedEdit)? {
            return Ok(shown(idx.map(|i| &v.fees[i])));
        }
        let mut amount = 0.0;
        if !text.is_empty() {
            match text.trim().replace(',', "").parse::<f64>() {
                Ok(a) => amount = a,
                Err(_) => return fail("Please fix data entry error first."),
            }
        }
        let cur = idx.map(|i| v.fees[i].clone());
        let equal = match &cur {
            None => text.is_empty(),
            Some(f) => (!text.is_empty() && f.amount == amount) || (f.amount == -1.0 && text.is_empty()),
        };
        if equal {
            return Ok(shown(cur.as_ref()));
        }
        if prov != 0 && !self.has_permission(EnumPermType::ProviderFeeEdit)? {
            return Ok(shown(cur.as_ref()));
        }
        // FeeL.CanEditFee: a restricted user edits only the current clinic's fees (or a global schedule's default).
        if self.user.clinic_is_restricted && clinic != crate::clinics::current() && !(clinic == 0 && sched.is_global) {
            return fail(format!("User is clinic restricted and {} is not global.", sched.description));
        }
        // A clinic in a group is edited only through its group (provider fees aside).
        if v.groups_on && prov == 0 && !editing_group {
            if let Some(g) = crate::fee_groups::one_for_sched_and_clinic(&mut self.db, sched.fee_sched_num, clinic)? {
                let abbr = if v.user_clinics.contains(&clinic) { crate::clinics::abbr(&mut self.db, clinic)? } else { String::new() };
                return fail(format!(
                    "Fee Schedule: {} for Clinic: {abbr} is part of Fee Schedule Group: {}. The fees must be edited at the group level.",
                    sched.description, g.description
                ));
            }
        }
        let new_fee = |amount: f64, prov: i64| Fee { fee_sched: sched.fee_sched_num, code_num, amount, clinic_num: clinic, prov_num: prov, ..Default::default() };
        let logged: Fee;
        if sched.is_global {
            match idx {
                None => {
                    let mut f = new_fee(amount, 0);
                    f.clinic_num = 0;
                    logged = f.clone();
                    v.fees.push(f);
                }
                Some(i) if text.is_empty() => {
                    logged = v.fees.remove(i);
                }
                Some(i) => {
                    v.fees[i].amount = amount;
                    logged = v.fees[i].clone();
                }
            }
        } else if text.is_empty() {
            let i = idx.unwrap();
            if v.fees[i].prov_num == 0 && v.fees[i].clinic_num == 0 && (prov != 0 || clinic != 0) {
                let f = new_fee(-1.0, prov);
                logged = f.clone();
                v.fees.push(f);
            } else {
                logged = v.fees.remove(i);
            }
        } else if cur.as_ref().is_none_or(|f| f.prov_num != prov || f.clinic_num != clinic) {
            let f = new_fee(amount, prov);
            logged = f.clone();
            v.fees.push(f);
        } else {
            let i = idx.unwrap();
            v.fees[i].amount = amount;
            logged = v.fees[i].clone();
        }
        let code = v.codes.iter().find(|c| c.code_num == code_num).map(|c| c.proc_code.clone()).unwrap_or_default();
        let desc = sched.description.clone();
        v.logs.push((
            EnumPermType::ProcFeeEdit,
            format!("Procedure: {code}, Fee: {}, Fee Schedule: {desc}. Manual edit in grid from Procedure Codes list.", currency(logged.amount)),
            logged.code_num,
            cd_model::table::MIN_DATETIME,
        ));
        v.logs.push((EnumPermType::LogFeeEdit, "Fee changed".into(), logged.fee_num, logged.sec_date_t_edit));
        v.needs_synch = true;
        Ok(if text.is_empty() { String::new() } else { fmt_n(amount) })
    }

    /// Closing: edits saved, and the ProcCodes signal when a code was edited.
    pub fn proc_codes_close(&mut self, v: &mut ProcCodesView) -> Result<()> {
        if v.needs_synch {
            self.proc_codes_fees(v, true)?;
        }
        if v.codes_changed {
            self.signal(InvalidType::ProcCodes)?;
        }
        Ok(())
    }

    /// Show Hidden's "default" button (after OK): the preference set to the box.
    pub fn proc_codes_set_hidden_default(&mut self, v: &ProcCodesView) -> Result<()> {
        self.db.execute(&format!("UPDATE preference SET ValueString='{}' WHERE PrefName='ProcCodeListShowHidden'", if v.show_hidden { 1 } else { 0 }), ())?;
        Ok(())
    }
}
