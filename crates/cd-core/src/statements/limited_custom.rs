//! Limited (Custom) statements (ControlAccount menuItemLimitedCustom_Click and FormLimitedStatementSelect): the
//! account rows of the patient, family or super family to pick from, the picker's filters and its rule for selecting
//! the transactions that go with a picked one, then the limited statement made from the picked rows.
use super::options::StmtOptions;
use crate::account::AccountRow;
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{NaiveDate, NaiveDateTime};

/// AccountEntryType, as the picker uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Adjustment,
    ClaimPayment,
    Payment,
    Procedure,
    /// A claim (not its payment): never listed in the grid's types, but its procedures go with its payments.
    Claim,
}

/// LimitedRow: one account row the picker can show.
#[derive(Clone, Debug)]
pub struct PickRow {
    pub key: i64,
    pub kind: EntryKind,
    pub procs_on_obj: Vec<i64>,
    pub payments_on_obj: Vec<i64>,
    pub adjusts_on_obj: Vec<i64>,
    pub date_time: NaiveDateTime,
    pub description: String,
    pub charges: String,
    pub credits: String,
    pub patient: String,
    pub pat_num: i64,
    pub proc_code: String,
    pub tooth: String,
    pub prov: String,
    pub abbr: String,
    pub signed: String,
    pub clinic_num: i64,
    pub color: i32,
    pub proc_num_lab: i64,
    /// Patients.GetGuarForPat(PatNum).GetNameLF().
    pub guarantor: String,
}

/// The picker (FormLimitedStatementSelect) with what ControlAccount gave it.
#[derive(Clone, Debug)]
pub struct LimitedPick {
    pub pat: Patient,
    pub rows: Vec<PickRow>,
    /// The grid's columns (LimitedCustomStatement display fields, without clinics when they are off, nor Balance).
    pub columns: Vec<(String, String, i32)>,
    /// The "show" list: Patient, then Family and Super Family when the patient has them.
    pub shows: Vec<EnumLimitedCustomFamily>,
    pub show: EnumLimitedCustomFamily,
    /// Adjustment, Claim Payment, Payment, Procedure.
    pub types: [bool; 4],
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub fam_pats: Vec<i64>,
    pub super_pats: Vec<i64>,
    /// _lookupSelectedRows.
    pub chosen: Vec<(EntryKind, i64)>,
    clinic_abbrs: Vec<(i64, String, String)>,
}

fn nums(s: &str) -> Vec<i64> {
    s.split(',').filter(|x| !x.is_empty()).map(|x| x.trim().parse::<i64>().unwrap_or(0)).collect()
}

impl LimitedPick {
    fn kind_shown(&self, k: EntryKind) -> bool {
        match k {
            EntryKind::Adjustment => self.types[0],
            EntryKind::ClaimPayment => self.types[1],
            EntryKind::Payment => self.types[2],
            EntryKind::Procedure => self.types[3],
            EntryKind::Claim => false,
        }
    }

    /// FillGrid's filters: the rows shown, as indexes into `rows`.
    pub fn visible(&self) -> Vec<usize> {
        let mut out = vec![];
        for (i, r) in self.rows.iter().enumerate() {
            if !self.kind_shown(r.kind) {
                continue;
            }
            if self.show == EnumLimitedCustomFamily::Family && !self.fam_pats.contains(&r.pat_num) {
                continue;
            }
            if self.show == EnumLimitedCustomFamily::SuperFamily && !self.super_pats.contains(&r.pat_num) {
                continue;
            }
            if self.show == EnumLimitedCustomFamily::Patient && r.pat_num != self.pat.pat_num {
                continue;
            }
            let d = r.date_time.date();
            if d < self.from || d > self.to {
                continue;
            }
            out.push(i);
        }
        out
    }

    /// A row's cells for the grid's columns.
    pub fn cells(&self, i: usize) -> Vec<String> {
        let r = &self.rows[i];
        self.columns
            .iter()
            .map(|(internal, _, _)| match internal.as_str() {
                "Date" => crate::format::short_date_raw(r.date_time.date()),
                "Patient" => r.patient.clone(),
                "Guarantor" => r.guarantor.clone(),
                "Prov" => r.prov.clone(),
                "Clinic" => self.clinic_abbrs.iter().find(|c| c.0 == r.clinic_num).map(|c| c.1.clone()).unwrap_or_default(),
                "ClinicDesc" => self.clinic_abbrs.iter().find(|c| c.0 == r.clinic_num).map(|c| c.2.clone()).unwrap_or_default(),
                "Code" => r.proc_code.clone(),
                "Tth" => r.tooth.clone(),
                "Description" => r.description.clone(),
                "Charges" => r.charges.clone(),
                "Credits" => r.credits.clone(),
                "Abbr" => r.abbr.clone(),
                "Signed" => r.signed.clone(),
                _ => String::new(),
            })
            .collect()
    }

    /// FillGrid's end: the shown rows that are in the lookup are selected, then SelectAssociatedTrans. Gives the
    /// selected positions in `visible`.
    pub fn fill_selection(&mut self, visible: &[usize]) -> Vec<usize> {
        let sel: Vec<usize> = (0..visible.len()).filter(|&j| self.chosen.contains(&(self.rows[visible[j]].kind, self.rows[visible[j]].key))).collect();
        self.select_associated(visible, sel)
    }

    /// SelectAssociatedTrans: with the user's selection (positions in `visible`), selects the rows that go with the
    /// picked ones (a claim payment's procedures, a payment's procedures, splits and adjustments, an adjustment's one
    /// procedure, a procedure's lab fees); the lookup becomes the selection. Gives the new selection.
    pub fn select_associated(&mut self, visible: &[usize], selected: Vec<usize>) -> Vec<usize> {
        let tag = |j: usize| &self.rows[visible[j]];
        let mut idx: Vec<usize> = selected.clone();
        let picked: Vec<&PickRow> = selected.iter().map(|&j| tag(j)).collect();
        let distinct = |k: EntryKind, picked: &[&PickRow]| -> Vec<i64> {
            let mut v = vec![];
            for r in picked.iter().filter(|r| r.kind == k) {
                if !v.contains(&r.key) {
                    v.push(r.key);
                }
            }
            v
        };
        let pay_claims = distinct(EntryKind::ClaimPayment, &picked);
        let mut procs = distinct(EntryKind::Procedure, &picked);
        let mut pays = distinct(EntryKind::Payment, &picked);
        let mut adjs = distinct(EntryKind::Adjustment, &picked);
        let add = |idx: &mut Vec<usize>, j: usize| {
            if !idx.contains(&j) {
                idx.push(j);
            }
        };
        let mut i = 0;
        // listSelectedIndices grows while it's walked, so rows selected on the way are walked too.
        while i < idx.len() {
            let sel = tag(idx[i]).clone();
            match sel.kind {
                EntryKind::ClaimPayment => {
                    for p in sel.procs_on_obj.iter().filter(|x| **x > 0) {
                        if !procs.contains(p) {
                            procs.push(*p);
                        }
                    }
                    let claim_procs: Vec<i64> = self.rows.iter().filter(|r| r.kind == EntryKind::Claim && pay_claims.contains(&r.key)).flat_map(|r| r.procs_on_obj.iter().copied().filter(|y| *y > 0)).collect();
                    let mut seen = vec![];
                    for p in claim_procs {
                        if !procs.contains(&p) && !seen.contains(&p) {
                            seen.push(p);
                        }
                    }
                    procs.extend(seen);
                    for j in 0..visible.len() {
                        let r = tag(j);
                        if r.kind == EntryKind::ClaimPayment && pay_claims.contains(&r.key) {
                            add(&mut idx, j);
                            let mut more = vec![];
                            for p in r.procs_on_obj.iter().filter(|x| **x > 0) {
                                if !procs.contains(p) && !more.contains(p) {
                                    more.push(*p);
                                }
                            }
                            procs.extend(more);
                        }
                    }
                    let mut d = vec![];
                    for p in procs.iter().filter(|x| **x > 0) {
                        if !d.contains(p) {
                            d.push(*p);
                        }
                    }
                    procs = d;
                    for j in 0..visible.len() {
                        let r = tag(j);
                        if r.kind == EntryKind::Procedure && procs.iter().any(|x| r.key == *x || r.proc_num_lab == *x) {
                            add(&mut idx, j);
                        }
                    }
                }
                EntryKind::Payment => {
                    let grow = |list: &mut Vec<i64>, from: &[i64]| {
                        for x in from.iter().filter(|x| **x > 0) {
                            if !list.contains(x) {
                                list.push(*x);
                            }
                        }
                    };
                    grow(&mut procs, &sel.procs_on_obj);
                    grow(&mut pays, &sel.payments_on_obj);
                    grow(&mut adjs, &sel.adjusts_on_obj);
                    for j in 0..visible.len() {
                        let r = tag(j).clone();
                        if r.kind == EntryKind::Payment && pays.contains(&r.key) {
                            add(&mut idx, j);
                            grow(&mut procs, &r.procs_on_obj);
                            grow(&mut pays, &r.payments_on_obj);
                            grow(&mut adjs, &r.adjusts_on_obj);
                        }
                    }
                    for j in 0..visible.len() {
                        let r = tag(j);
                        if (r.kind == EntryKind::Procedure && procs.contains(&r.key))
                            || (r.kind == EntryKind::Payment && pays.contains(&r.key))
                            || (r.kind == EntryKind::Adjustment && adjs.contains(&r.key))
                        {
                            add(&mut idx, j);
                        }
                    }
                }
                EntryKind::Adjustment if sel.procs_on_obj.len() == 1 => {
                    for j in 0..visible.len() {
                        let r = tag(j);
                        if r.kind == EntryKind::Procedure && r.key == sel.procs_on_obj[0] {
                            add(&mut idx, j);
                            break;
                        }
                    }
                }
                _ if sel.kind == EntryKind::Procedure || sel.proc_num_lab != 0 => {
                    for j in 0..visible.len() {
                        let r = tag(j);
                        if sel.proc_num_lab > 0 {
                            if r.key == sel.proc_num_lab || r.proc_num_lab == sel.proc_num_lab {
                                add(&mut idx, j);
                            }
                        } else if sel.key == r.proc_num_lab {
                            add(&mut idx, j);
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        idx.sort_unstable();
        let chosen: Vec<(EntryKind, i64)> = idx.iter().map(|&j| (tag(j).kind, tag(j).key)).collect();
        self.chosen = chosen;
        idx
    }

    /// butAll: every shown row.
    pub fn select_all(&mut self, visible: &[usize]) -> Vec<usize> {
        self.chosen = visible.iter().map(|&i| (self.rows[i].kind, self.rows[i].key)).collect();
        (0..visible.len()).collect()
    }

    /// butNone.
    pub fn select_none(&mut self) -> Vec<usize> {
        self.chosen.clear();
        vec![]
    }

    /// butToday: the shown rows dated today, with what goes with them; the message when there are none.
    pub fn select_today(&mut self, visible: &[usize], today: NaiveDate) -> (Vec<usize>, Option<&'static str>) {
        let sel: Vec<usize> = (0..visible.len()).filter(|&j| self.rows[visible[j]].date_time.date() == today).collect();
        let sel = self.select_associated(visible, sel);
        let msg = if sel.is_empty() { Some("There are no transactions with today's date.") } else { None };
        (sel, msg)
    }
}

impl Session {
    /// menuItemLimitedCustom_Click up to the picker: today's procedures picked when nothing is, the same refusals as
    /// Limited, then GetSuperFamAccount (no aging, last names) over the patient's family, plus the super family's
    /// families that allow super billing.
    pub fn statement_limited_custom_open(&mut self, pat_num: i64, rows: &[AccountRow], selected: &mut Vec<usize>) -> Result<LimitedPick> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let today = self.today();
        if selected.is_empty() {
            for (i, r) in rows.iter().enumerate() {
                if r.proc_num == 0 || r.date_time.date() != today || r.pat_num != pat_num {
                    continue;
                }
                selected.push(i);
            }
        }
        let (mut pats_sel, mut pay_claims, mut procs, mut adjs, mut pays) = (vec![], vec![], vec![], vec![], vec![]);
        if !selected.is_empty() {
            let version: i64 = self.db.pref("PayPlansVersion")?.and_then(|v| v.trim().parse().ok()).unwrap_or(1);
            let chosen: Vec<&AccountRow> = selected.iter().filter_map(|&i| rows.get(i)).collect();
            let statements = chosen.iter().any(|r| r.statement_num != 0);
            let plan_credits = match version {
                2 | 3 => chosen.iter().any(|r| r.pay_plan_charge_num != 0 && r.charges.is_empty()),
                1 => chosen.iter().any(|r| r.pay_plan_num != 0 && r.charges.is_empty()),
                _ => false,
            };
            if statements || plan_credits {
                selected.clear();
                return fail("You can only select procedures, adjustments, payments, or claims.");
            }
            procs = chosen.iter().filter(|r| r.proc_num != 0).map(|r| r.proc_num).collect();
            let proc_claims: Vec<i64> = if procs.is_empty() {
                vec![]
            } else {
                let list = procs.iter().map(|n: &i64| n.to_string()).collect::<Vec<_>>().join(",");
                self.db.rows(&format!("SELECT ClaimNum FROM claimproc WHERE ProcNum IN ({list})"), ())?.iter().map(|r| r[0].as_i64()).filter(|n| *n != 0).collect()
            };
            pay_claims = chosen.iter().filter(|r| r.claim_num != 0 && r.claim_payment).map(|r| r.claim_num).collect();
            if pay_claims.iter().any(|c| !proc_claims.contains(c)) {
                selected.clear();
                return fail("You can only select claim payments for the selected procedures.");
            }
            for r in &chosen {
                if !pats_sel.contains(&r.pat_num) {
                    pats_sel.push(r.pat_num);
                }
            }
            adjs = chosen.iter().filter(|r| r.adj_num != 0).map(|r| r.adj_num).collect();
            pays = chosen.iter().filter(|r| r.pay_num != 0).map(|r| r.pay_num).collect();
        }
        let family = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY CASE WHEN PatNum = Guarantor THEN 0 ELSE 1 END, Birthdate", (pat.guarantor,))?;
        let is_fam = family.len() > 1;
        let guar_super = self.db.select_one::<Patient>(pat.guarantor)?.is_some_and(|g| g.has_super_billing);
        let is_super = pat.super_family > 0 && guar_super;
        let mut st = Statement {
            statement_type: "NotSet".into(),
            pat_num: pat.pat_num,
            date_range_from: cd_model::table::MIN_DATE,
            date_range_to: today,
            limited_custom_family: EnumLimitedCustomFamily::Patient,
            ..Default::default()
        };
        let mut list: Vec<Patient> = family.clone();
        let mut super_pats = vec![];
        if is_super {
            st.limited_custom_family = EnumLimitedCustomFamily::SuperFamily;
            st.super_family = pat.super_family;
            let members = self.db.query::<Patient>(&format!("SELECT * FROM patient WHERE SuperFamily={} AND patient.PatStatus!=4", pat.super_family), ())?;
            // Only the families whose guarantor allows super billing (grouped by guarantor in first-seen order).
            let mut guars: Vec<i64> = vec![];
            for m in &members {
                if !guars.contains(&m.guarantor) {
                    guars.push(m.guarantor);
                }
            }
            let mut kept = vec![];
            for g in guars {
                let fam: Vec<&Patient> = members.iter().filter(|m| m.guarantor == g).collect();
                let Some(head) = fam.iter().find(|m| m.pat_num == g) else { continue };
                if head.has_super_billing {
                    kept.extend(fam.into_iter().cloned());
                }
            }
            super_pats = kept.iter().map(|p| p.pat_num).collect();
            list.extend(kept);
        } else if is_fam {
            st.limited_custom_family = EnumLimitedCustomFamily::Family;
        }
        let mut seen = vec![];
        list.retain(|p| {
            if seen.contains(&p.pat_num) {
                false
            } else {
                seen.push(p.pat_num);
                true
            }
        });
        let data = self.statement_super_data(&st, false, true, Some(list))?;
        let nom: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let mut guar_names: Vec<(i64, String)> = vec![];
        let mut picks = vec![];
        for r in data.accounts.iter().flat_map(|(_, rs)| rs.iter()) {
            let (key, kind) = if r.adj_num != 0 {
                (r.adj_num, EntryKind::Adjustment)
            } else if r.proc_num != 0 {
                (r.proc_num, EntryKind::Procedure)
            } else if r.pay_num != 0 {
                (r.pay_num, EntryKind::Payment)
            } else if r.claim_num != 0 {
                (r.claim_num, if r.claim_payment { EntryKind::ClaimPayment } else { EntryKind::Claim })
            } else {
                continue;
            };
            let guarantor = match guar_names.iter().find(|g| g.0 == r.pat_num) {
                Some(g) => g.1.clone(),
                None => {
                    let g = self.db.select_one::<Patient>(r.pat_num)?.map(|p| p.guarantor).unwrap_or(0);
                    let name = self.db.select_one::<Patient>(g)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default();
                    guar_names.push((r.pat_num, name.clone()));
                    name
                }
            };
            picks.push(PickRow {
                key,
                kind,
                procs_on_obj: nums(&r.procs_on_obj),
                payments_on_obj: nums(&r.payments_on_obj),
                adjusts_on_obj: nums(&r.adjusts_on_obj),
                date_time: r.date_time,
                description: r.description.clone(),
                charges: r.charges.clone(),
                credits: r.credits.clone(),
                patient: r.patient.clone(),
                pat_num: r.pat_num,
                proc_code: r.proc_code.clone(),
                tooth: crate::tooth_chart::display_graphic(&r.tooth_num, nom),
                prov: r.prov.clone(),
                abbr: r.abbr_desc.clone(),
                signed: r.signed.clone(),
                clinic_num: if clinics_on { r.clinic_num } else { 0 },
                color: r.color,
                proc_num_lab: r.proc_num_lab,
                guarantor,
            });
        }
        let ctx = self.display_fields_ctx()?;
        let mut fields = self.display_fields_for(DisplayFieldCategory::LimitedCustomStatement, &ctx)?;
        if !clinics_on {
            fields.retain(|f| !f.internal_name.to_lowercase().contains("clinic"));
        }
        fields.retain(|f| f.internal_name != "Balance");
        let columns = fields.iter().map(|f| (f.internal_name.clone(), if f.description.is_empty() { f.internal_name.clone() } else { f.description.clone() }, f.column_width)).collect();
        let clinic_abbrs = self.db.rows("SELECT ClinicNum,Abbr,Description FROM clinic", ())?.iter().map(|r| (r[0].as_i64(), r[1].as_str(), r[2].as_str())).collect();
        let fam_pats: Vec<i64> = if is_fam { family.iter().map(|p| p.pat_num).collect() } else { vec![] };
        // The "show" list loses Super Family when the super family has one patient or none, then Family likewise.
        let mut shows = vec![EnumLimitedCustomFamily::Patient, EnumLimitedCustomFamily::Family, EnumLimitedCustomFamily::SuperFamily];
        if super_pats.len() <= 1 {
            shows.retain(|s| *s != EnumLimitedCustomFamily::SuperFamily);
        }
        if fam_pats.len() <= 1 {
            shows.retain(|s| *s != EnumLimitedCustomFamily::Family);
        }
        let show = if pat.super_family == pat.pat_num && !super_pats.is_empty() {
            EnumLimitedCustomFamily::SuperFamily
        } else if pat.guarantor == pat.pat_num && !fam_pats.is_empty() {
            EnumLimitedCustomFamily::Family
        } else {
            EnumLimitedCustomFamily::Patient
        };
        let pre = |k: EntryKind, key: i64| match k {
            EntryKind::Adjustment => adjs.contains(&key),
            EntryKind::Procedure => procs.contains(&key),
            EntryKind::Payment => pays.contains(&key),
            EntryKind::ClaimPayment => pay_claims.contains(&key),
            EntryKind::Claim => false,
        };
        let month_ago = today.checked_sub_months(chrono::Months::new(1)).unwrap_or(today);
        let from = picks.iter().filter(|r| r.date_time != cd_model::table::MIN_DATETIME && pre(r.kind, r.key)).map(|r| r.date_time.date()).chain(std::iter::once(month_ago)).min().unwrap_or(month_ago);
        let chosen = picks.iter().filter(|r| pre(r.kind, r.key)).map(|r| (r.kind, r.key)).collect();
        let _ = pats_sel;
        Ok(LimitedPick { pat, rows: picks, columns, shows, show, types: [true; 4], from, to: today, fam_pats, super_pats, chosen, clinic_abbrs })
    }

    /// butOK and the rest of menuItemLimitedCustom_Click: the picked rows' lists (a picked claim payment brings its
    /// claim's procedures), whose statement it is (the super family's head when another family's rows are picked, else
    /// the guarantor, or the patient when only that patient's rows are), then the limited statement for the window.
    pub fn statement_limited_custom_ok(&mut self, pick: &LimitedPick, visible: &[usize], selected: &[usize]) -> Result<StmtOptions> {
        let picked: Vec<&PickRow> = selected.iter().filter_map(|&j| visible.get(j)).map(|&i| &pick.rows[i]).collect();
        if picked.is_empty() {
            return fail("Please select procedures, adjustments, payments, or claim payments first.");
        }
        let distinct = |v: Vec<i64>| {
            let mut out = vec![];
            for x in v {
                if !out.contains(&x) {
                    out.push(x);
                }
            }
            out
        };
        let pats = distinct(picked.iter().map(|r| r.pat_num).collect());
        let adjs = distinct(picked.iter().filter(|r| r.kind == EntryKind::Adjustment).map(|r| r.key).collect());
        let pays = distinct(picked.iter().filter(|r| r.kind == EntryKind::Payment).map(|r| r.key).collect());
        let pay_claims = distinct(picked.iter().filter(|r| r.kind == EntryKind::ClaimPayment).map(|r| r.key).collect());
        let procs = distinct(
            picked
                .iter()
                .filter(|r| r.kind == EntryKind::Procedure)
                .map(|r| r.key)
                .chain(pick.rows.iter().filter(|r| r.kind == EntryKind::Claim && pay_claims.contains(&r.key)).flat_map(|r| r.procs_on_obj.iter().copied()))
                .collect(),
        );
        let pat = &pick.pat;
        let family: Vec<i64> = self.db.select::<Patient>("WHERE Guarantor = ?", (pat.guarantor,))?.iter().map(|p| p.pat_num).collect();
        let guar_super = self.db.select_one::<Patient>(pat.guarantor)?.is_some_and(|g| g.has_super_billing);
        let is_super_member = pat.super_family > 0 && guar_super;
        let super_stmt = is_super_member && pats.iter().any(|p| !family.contains(p));
        let mut fam = EnumLimitedCustomFamily::Family;
        let mut stmt_pat = pat.guarantor;
        let mut super_num = 0;
        if super_stmt {
            fam = EnumLimitedCustomFamily::SuperFamily;
            stmt_pat = pat.super_family;
            super_num = pat.super_family;
        } else if pats.len() == 1 {
            if pats[0] == pat.guarantor {
                fam = EnumLimitedCustomFamily::Patient;
            } else if pats[0] == pat.pat_num {
                stmt_pat = pat.pat_num;
            }
        }
        let st = self.statement_limited_create(&pats, stmt_pat, &pay_claims, &adjs, &pays, &procs, super_num, fam)?;
        self.statement_options_open(st, false)
    }
}
