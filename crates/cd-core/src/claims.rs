//! Claims: creating them from the Account (ClaimL.GetCreateClaimDataWrapper, CreateClaimFromWrapper and CreateClaim,
//! AccountModules.CreateClaim and Claims.CalculateAndUpdate in 24.3). Medical, Canadian, multi-visit, ortho and
//! "missing data" checks are not built yet and are refused before anything is written.
use crate::estimates::InsData;
use crate::ins_hist::{hist_for_proc, ClaimProcHist, History};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use std::collections::HashMap;

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this claim."))
}

/// Which plan of the patient's a claim is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimKind {
    Primary,
    Secondary,
    Tertiary,
}

/// PatPlans.GetOrdinal: the ordinal of the patient's first, second or third dental plan (0 when none).
pub fn dental_ordinal(kind: ClaimKind, data: &InsData) -> i64 {
    let mut pps: Vec<&PatPlan> = data.pat_plans.iter().collect();
    pps.sort_by_key(|p| p.ordinal);
    let mut n = 0;
    for pp in pps {
        let sub = data.sub(pp.ins_sub_num);
        let Some(plan) = data.plan(sub.plan_num) else { continue };
        if plan.is_medical {
            continue;
        }
        n += 1;
        let want = match kind {
            ClaimKind::Primary => 1,
            ClaimKind::Secondary => 2,
            ClaimKind::Tertiary => 3,
        };
        if n == want {
            return pp.ordinal as i64;
        }
    }
    0
}

fn sub_for_ordinal(data: &InsData, ordinal: i64) -> i64 {
    data.pat_plans.iter().find(|p| p.ordinal as i64 == ordinal).map_or(0, |p| p.ins_sub_num)
}

fn relat_for_ordinal(data: &InsData, ordinal: i64) -> Relat {
    data.pat_plans.iter().find(|p| p.ordinal as i64 == ordinal).map_or(Relat::Self_, |p| p.relationship)
}

/// Patients.ReplacePatient for the claim identifier prefix (the tags 24.3's default prefixes use).
fn replace_patient(template: &str, p: &Patient) -> String {
    template.replace("[PatNum]", &p.pat_num.to_string()).replace("[FName]", &p.f_name).replace("[LName]", &p.l_name)
}

impl Session {
    /// The Account's Insurance button: the primary claim for the chosen procedures (all completed ones that still need
    /// sending when none are chosen), then the secondary and tertiary ones held. Returns the claims made, primary first.
    /// `verbose` as 24.3's screen: only the primary claim is made, for the Edit Claim window. Returns the claims made
    /// and the procedures chosen.
    pub fn claims_create(&mut self, pat_num: i64, selected: &[i64], verbose: bool) -> Result<(Vec<i64>, Vec<i64>)> {
        self.require(EnumPermType::ClaimView)?;
        if self.db.pref("ClearinghouseDefaultDent")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) == 0 {
            return fail("No default dental clearinghouse defined.");
        }
        let data = self.ins_data(pat_num)?;
        if data.pat_plans.is_empty() {
            return fail("Patient does not have insurance.");
        }
        // What this program does not do yet.
        if data.pat_plans.iter().any(|pp| data.plan(data.sub(pp.ins_sub_num).plan_num).is_some_and(|p| p.is_medical)) {
            return not_built("Claims for patients with medical insurance");
        }
        if self.db.pref("ClaimEditRequireNoMissingData")?.as_deref() == Some("1") {
            return not_built("Checking claims for missing data when they are made");
        }
        if self.db.pref("OrthoClaimMarkAsOrtho")?.as_deref() == Some("1") {
            return not_built("Marking ortho claims automatically");
        }
        let mut claim_procs = self.db.select::<ClaimProc>("WHERE PatNum = ?", (pat_num,))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6 ORDER BY ProcDate", (pat_num,))?;
        // The procedures picked, or (none picked) those of the ledger with a charge that still need sending.
        let mut chosen: Vec<i64> = selected.to_vec();
        if chosen.is_empty() {
            let ord = dental_ordinal(ClaimKind::Primary, &data).max(1);
            let ord2 = dental_ordinal(ClaimKind::Secondary, &data);
            let sub = sub_for_ordinal(&data, ord);
            let sub2 = if ord2 > 0 { sub_for_ordinal(&data, ord2) } else { -1 };
            let needs = |n: i64, s: i64| claim_procs.iter().any(|c| c.proc_num == n && !c.no_bill_ins && c.ins_sub_num == s && c.status == ClaimProcStatus::Estimate);
            for p in procs.iter().filter(|p| p.proc_status == ProcStat::C) {
                let total = p.proc_fee * (p.base_units + p.unit_qty).max(1) as f64;
                if total == 0.0 {
                    continue;
                }
                if needs(p.proc_num, sub) || (sub2 >= 0 && needs(p.proc_num, sub2)) {
                    chosen.push(p.proc_num);
                }
            }
            if chosen.is_empty() {
                return fail("Please select procedures first.");
            }
        }
        for n in &chosen {
            if !procs.iter().any(|p| p.proc_num == *n) {
                return fail("You can only select procedures.");
            }
            let mut by_sub: HashMap<i64, usize> = HashMap::new();
            for c in claim_procs.iter().filter(|c| c.proc_num == *n && c.status != ClaimProcStatus::Preauth && c.status != ClaimProcStatus::Supplemental && !c.is_overpay) {
                *by_sub.entry(c.ins_sub_num).or_default() += 1;
            }
            if by_sub.values().any(|v| *v > 1) {
                return fail("The selected procedures have more than one estimate for the same insurance. Delete the duplicates before creating a claim.");
            }
            if !self.db.select::<ProcMultiVisit>("WHERE ProcNum = ?", (*n,))?.is_empty() {
                return not_built("Claims for procedures in a multi-visit group");
            }
        }
        let pat = data.patient.clone();
        // The primary claim.
        let claim = Claim { claim_status: "W".into(), date_sent: self.today(), date_sent_orig: cd_model::table::MIN_DATE, ..Default::default() };
        let n = self.create_claim(claim, ClaimKind::Primary, &data, &mut claim_procs, &procs, &chosen)?;
        if verbose {
            // The Edit Claim window opens for it; the others follow its Save (claims_create_rest).
            return Ok((vec![n], chosen));
        }
        let user = self.user.clone();
        let text = format!("New claim created for {},{}", pat.l_name, pat.f_name);
        let stamp = self.db.select_one::<Claim>(n)?.map(|c| c.sec_date_t_edit).unwrap_or_default();
        security_log::write_full(&mut self.db, &user, EnumPermType::ClaimEdit, pat.pat_num, &text, n, stamp)?;
        let mut made = vec![n];
        made.extend(self.claims_create_rest(pat_num, &chosen)?);
        Ok((made, chosen))
    }

    /// After the primary claim's window was saved: the unearned allocation check, then the secondary (held) and
    /// tertiary (unsent) claims for the same procedures.
    pub fn claims_create_rest(&mut self, pat_num: i64, chosen: &[i64]) -> Result<Vec<i64>> {
        let data = self.ins_data(pat_num)?;
        let pat = data.patient.clone();
        let user = self.user.clone();
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6 ORDER BY ProcDate", (pat_num,))?;
        let mut claim_procs;
        let mut made = vec![];
        for (kind, status, tag) in [(ClaimKind::Secondary, "H", "New claim created for "), (ClaimKind::Tertiary, "U", "New tertiary claim created for ")] {
            if dental_ordinal(kind, &data) == 0 {
                continue;
            }
            claim_procs = self.db.select::<ClaimProc>("WHERE PatNum = ?", (pat_num,))?;
            let claim = Claim { claim_status: status.into(), ..Default::default() };
            let n = self.create_claim(claim, kind, &data, &mut claim_procs, &procs, chosen)?;
            made.push(n);
            let stamp = self.db.select_one::<Claim>(n)?.map(|c| c.sec_date_t_edit).unwrap_or_default();
            let text = format!("{tag}{},{}", pat.l_name, pat.f_name);
            security_log::write_full(&mut self.db, &user, EnumPermType::ClaimEdit, pat.pat_num, &text, n, stamp)?;
        }
        Ok(made)
    }

    /// ClaimL.CreateClaim and AccountModules.CreateClaim for one plan.
    fn create_claim(&mut self, mut claim: Claim, kind: ClaimKind, data: &InsData, claim_procs: &mut Vec<ClaimProc>, procs: &[Procedure], chosen: &[i64]) -> Result<i64> {
        let (ord, desc) = match kind {
            ClaimKind::Primary => (dental_ordinal(ClaimKind::Primary, data), "primary"),
            ClaimKind::Secondary => (dental_ordinal(ClaimKind::Secondary, data), "secondary"),
            ClaimKind::Tertiary => (dental_ordinal(ClaimKind::Tertiary, data), "tertiary"),
        };
        let sub = data.sub(sub_for_ordinal(data, ord));
        let plan = data.plan(sub.plan_num).cloned().unwrap_or_default();
        let selected: Vec<Procedure> = procs.iter().filter(|p| chosen.contains(&p.proc_num)).cloned().collect();
        let no_bill = |p: &Procedure, cps: &[ClaimProc]| cps.iter().any(|c| c.proc_num == p.proc_num && c.plan_num == plan.plan_num && c.no_bill_ins);
        let bill: Vec<Procedure> = selected.iter().filter(|p| !no_bill(p, claim_procs)).cloned().collect();
        if !selected.is_empty() && bill.is_empty() {
            return fail(format!("No {desc} claim will be created due to all procedures being marked as NoBillIns."));
        }
        if bill.len() < selected.len() {
            return not_built("Leaving procedures marked NoBillIns off a claim");
        }
        match self.db.pref("ClaimZeroDollarProcBehavior")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) {
            1 if bill.iter().any(|p| p.proc_fee == 0.0) => return not_built("The $0 procedure warning when making a claim"),
            2 if bill.iter().any(|p| p.proc_fee == 0.0) => return fail("You can't make a claim for a $0 procedure."),
            _ => {}
        }
        // Procedures.SortListByTreatPlanPriority.
        let prio: HashMap<i64, i32> = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::TxPriorities.0,))?.iter().enumerate().map(|(i, d)| (d.def_num, i as i32)).collect();
        let by_tooth = self.db.pref("TreatPlanSortByTooth")?.as_deref() == Some("1");
        let order = |p: &Procedure| if p.priority == 0 { -1 } else { *prio.get(&p.priority).unwrap_or(&-1) };
        let mut list = bill.clone();
        list.sort_by(|a, b| {
            (order(a) < 0)
                .cmp(&(order(b) < 0))
                .then(order(a).cmp(&order(b)))
                .then(if by_tooth { crate::chart_entry::tooth_to_int(&a.tooth_num).cmp(&crate::chart_entry::tooth_to_int(&b.tooth_num)) } else { std::cmp::Ordering::Equal })
                .then(a.proc_date.cmp(&b.proc_date))
                .then(a.proc_num.cmp(&b.proc_num))
        });
        if list.is_empty() {
            return fail("Not allowed to create a claim with no procedures.");
        }
        let diag = |l: &[Procedure]| {
            let mut v: Vec<(String, u8)> = vec![];
            for p in l.iter().filter(|p| p.icd_version != 9) {
                for d in [&p.diagnostic_code, &p.diagnostic_code2, &p.diagnostic_code3, &p.diagnostic_code4] {
                    if !d.is_empty() && !v.iter().any(|(c, ver)| c == d && *ver == p.icd_version) {
                        v.push((d.clone(), p.icd_version));
                    }
                }
            }
            v.len()
        };
        if diag(&list) > 4 {
            return fail("Claim has more than 4 unique diagnosis codes.  Create multiple claims instead.");
        }
        for p in &list {
            if claim_procs.iter().any(|c| c.proc_num == p.proc_num && c.ins_sub_num == sub.ins_sub_num && c.claim_num > 0 && c.status != ClaimProcStatus::Preauth) {
                return fail("Not allowed to send a procedure to the same insurance company twice.");
            }
        }
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let hide_public = self.db.pref("EasyHidePublicHealth")?.as_deref() == Some("1");
        let first = list[0].clone();
        for p in &list[1..] {
            if clinics_on && p.clinic_num != first.clinic_num {
                return fail("All procedures do not have the same clinic.");
            }
            if !hide_public && p.place_service != first.place_service {
                return fail("All procedures do not have the same place of service.");
            }
        }
        claim.date_service = list.last().unwrap().proc_date;
        // The estimates to send: each procedure's estimate for this plan, made when missing.
        let cap = plan.plan_type == "c";
        let mut picks: Vec<ClaimProc> = vec![];
        for p in &list {
            let found = claim_procs.iter().find(|c| c.proc_num == p.proc_num && !c.no_bill_ins && c.plan_num == plan.plan_num && c.ins_sub_num == sub.ins_sub_num && c.status == if cap { ClaimProcStatus::CapComplete } else { ClaimProcStatus::Estimate });
            match found {
                Some(c) => picks.push(c.clone()),
                None => {
                    // ClaimProcs.CreateEst.
                    let code = data.codes.get(&p.code_num).cloned().unwrap_or_default();
                    let mut c = ClaimProc {
                        proc_num: p.proc_num,
                        pat_num: p.pat_num,
                        prov_num: p.prov_num,
                        status: if cap { if p.proc_status == ProcStat::C { ClaimProcStatus::CapComplete } else { ClaimProcStatus::CapEstimate } } else { ClaimProcStatus::Estimate },
                        plan_num: plan.plan_num,
                        ins_sub_num: sub.ins_sub_num,
                        allowed_override: -1.0,
                        percentage: -1,
                        percent_override: -1,
                        copay_amt: -1.0,
                        no_bill_ins: data.no_bill_ins(&code, Some(&plan)),
                        paid_other_ins: -1.0,
                        ded_est: -1.0,
                        ded_est_override: -1.0,
                        ins_est_total_override: -1.0,
                        copay_override: -1.0,
                        paid_other_ins_override: -1.0,
                        write_off_est: -1.0,
                        write_off_est_override: -1.0,
                        clinic_num: p.clinic_num,
                        date_cp: p.proc_date,
                        proc_date: p.proc_date,
                        ..Default::default()
                    };
                    if c.no_bill_ins {
                        return fail("Not allowed to send procedures to insurance that are marked 'Do not bill to ins'.");
                    }
                    self.cp_insert(&mut c)?;
                    claim_procs.push(c.clone());
                    picks.push(c);
                }
            }
        }
        // Claims.Insert, then the identifier.
        claim.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut claim)?;
        let mut claim = self.db.select_one::<Claim>(claim.claim_num)?.unwrap_or(claim);
        for c in picks.iter_mut().filter(|c| c.status == ClaimProcStatus::CapComplete) {
            // A copy goes on the claim; the completed capitation estimate stays.
            let mut copy = c.clone();
            copy.claim_num = claim.claim_num;
            copy.write_off = 0.0;
            copy.copay_amt = -1.0;
            copy.copay_override = -1.0;
            copy.claim_proc_num = 0;
            self.cp_insert(&mut copy)?;
            *c = copy;
        }
        let pat = data.patient.clone();
        claim.pat_num = pat.pat_num;
        claim.clinic_num = first.clinic_num;
        claim.place_service = list.last().unwrap().place_service;
        claim.attached_flags = "Mail".into();
        if claim.claim_identifier.trim().is_empty() {
            claim.claim_identifier = format!("{}{}", replace_patient(&self.db.pref("ClaimIdPrefix")?.unwrap_or_default(), &pat), claim.claim_num);
        }
        claim.plan_num = plan.plan_num;
        claim.ins_sub_num = sub.ins_sub_num;
        let (ord_pri, ord_sec) = (dental_ordinal(ClaimKind::Primary, data), dental_ordinal(ClaimKind::Secondary, data));
        match kind {
            ClaimKind::Primary => {
                claim.pat_relat = relat_for_ordinal(data, ord_pri);
                claim.claim_type = "P".into();
                claim.ins_sub_num2 = sub_for_ordinal(data, ord_sec);
                let sub2 = data.sub(claim.ins_sub_num2);
                let plan2 = self.db.select_one::<InsPlan>(sub2.plan_num)?;
                let exclude = match &plan2 {
                    Some(p2) => self.db.select_one::<InsFilingCode>(p2.filing_code)?.is_some_and(|f| f.exclude_other_coverage_on_pri_claims),
                    None => false,
                };
                if sub2.plan_num > 0 && plan2.as_ref().is_some_and(|p| p.is_medical) {
                    claim.plan_num2 = 0;
                    claim.pat_relat2 = Relat::Self_;
                } else if exclude {
                    claim.plan_num2 = 0;
                    claim.ins_sub_num2 = 0;
                    claim.pat_relat2 = Relat::Self_;
                } else {
                    claim.plan_num2 = sub2.plan_num;
                    claim.pat_relat2 = relat_for_ordinal(data, ord_sec);
                }
            }
            ClaimKind::Secondary => {
                claim.pat_relat = relat_for_ordinal(data, ord_sec);
                claim.claim_type = "S".into();
                claim.ins_sub_num2 = sub_for_ordinal(data, ord_pri);
                claim.plan_num2 = data.sub(claim.ins_sub_num2).plan_num;
                claim.pat_relat2 = relat_for_ordinal(data, ord_pri);
            }
            ClaimKind::Tertiary => {
                claim.pat_relat = relat_for_ordinal(data, dental_ordinal(ClaimKind::Tertiary, data));
                claim.claim_type = "Other".into();
                claim.ins_sub_num2 = sub_for_ordinal(data, ord_sec);
                claim.plan_num2 = data.sub(claim.ins_sub_num2).plan_num;
                claim.pat_relat2 = relat_for_ordinal(data, ord_sec);
            }
        }
        if cap {
            claim.claim_type = "Cap".into();
        }
        let provs: HashMap<i64, Provider> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p)).collect();
        let is_sec = |n: i64| provs.get(&n).is_some_and(|p| p.is_secondary);
        claim.prov_treat = list[0].prov_num;
        for p in &list {
            if !is_sec(p.prov_num) {
                claim.prov_treat = p.prov_num;
            }
        }
        if is_sec(claim.prov_treat) {
            claim.prov_treat = pat.pri_prov;
        }
        claim.is_prosthesis = "N".into();
        // Providers.GetBillingProvNum.
        let default_prov: i64 = self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        claim.prov_bill = if claim.clinic_num == 0 || !clinics_on {
            match self.db.pref("InsBillingProv")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) {
                0 => default_prov,
                -1 => claim.prov_treat,
                n => n,
            }
        } else {
            match self.db.select_one::<Clinic>(claim.clinic_num)?.map_or(0, |c| c.ins_billing_prov) {
                0 => default_prov,
                -1 => claim.prov_treat,
                n => n,
            }
        };
        if let Some(p) = provs.get(&claim.prov_treat) {
            if p.prov_num_billing_override != 0 {
                claim.prov_bill = p.prov_num_billing_override;
            }
        }
        claim.employ_related = YN::No;
        claim.claim_form = plan.claim_form_num;
        let mut noted: Vec<i64> = vec![];
        for (c, p) in picks.iter_mut().zip(list.iter()) {
            c.prov_num = p.prov_num;
            c.claim_num = claim.claim_num;
            c.status = if cap { ClaimProcStatus::CapClaim } else { ClaimProcStatus::NotReceived };
            let code = data.codes.get(&p.code_num).cloned().unwrap_or_default();
            c.code_sent = if plan.use_alt_code && !code.alternate_code1.is_empty() {
                code.alternate_code1.clone()
            } else if plan.is_medical && !p.medical_code.is_empty() {
                p.medical_code.clone()
            } else {
                let mut s = code.proc_code.clone();
                if s.len() > 5 && s.starts_with('D') {
                    s.truncate(5);
                }
                s
            };
            if !noted.contains(&code.code_num) {
                if !claim.claim_note.is_empty() && !code.default_claim_note.is_empty() {
                    claim.claim_note += "\n";
                }
                claim.claim_note += &code.default_claim_note;
                noted.push(code.code_num);
            }
        }
        for (i, c) in picks.iter_mut().enumerate() {
            c.line_number = (i + 1) as u8;
            let old = self.db.select_one::<ClaimProc>(c.claim_proc_num)?.unwrap_or_default();
            self.cp_update(c, &old, false)?;
        }
        let old_claim = self.db.select_one::<Claim>(claim.claim_num)?.unwrap_or_default();
        self.db.update(&claim, &old_claim)?;
        self.claim_calculate_and_update(claim.claim_num, data)?;
        // ClaimSnapshots.CreateClaimSnapshot on claim creation.
        if self.db.pref("ClaimSnapshotEnabled")?.as_deref() == Some("1") && self.db.pref("ClaimSnapshotTriggerType")?.as_deref() == Some("ClaimCreate") {
            let snap_type = match kind {
                ClaimKind::Primary => "P",
                ClaimKind::Secondary => "S",
                ClaimKind::Tertiary => "Other",
            };
            let cps = self.db.select::<ClaimProc>("WHERE PatNum = ? AND ClaimNum = ?", (pat.pat_num, claim.claim_num))?;
            let today = self.today();
            for c in cps {
                if matches!(c.status, ClaimProcStatus::Preauth | ClaimProcStatus::Adjustment | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate) {
                    continue;
                }
                let fee = procs.iter().find(|p| p.proc_num == c.proc_num).map_or(0.0, |p| p.proc_fee);
                let existing = self.db.select::<ClaimSnapshot>("WHERE ClaimProcNum = ? AND ProcNum = ? AND ClaimType = ? AND SnapshotTrigger != ?", (c.claim_proc_num, c.proc_num, snap_type, ClaimSnapshotTrigger::Service.0))?;
                let mut snap = existing.into_iter().find(|s| s.date_t_entry.date() == today).unwrap_or_default();
                let old = snap.clone();
                snap.proc_num = c.proc_num;
                snap.writeoff = c.write_off;
                snap.ins_pay_est = c.ins_est_total;
                snap.fee = fee;
                snap.claim_proc_num = c.claim_proc_num;
                snap.snapshot_trigger = ClaimSnapshotTrigger::ClaimCreate;
                snap.claim_type = snap_type.into();
                if old.claim_snapshot_num == 0 {
                    self.db.insert(&mut snap)?;
                } else {
                    self.db.update(&snap, &old)?;
                }
            }
        }
        Ok(claim.claim_num)
    }

    /// Claims.CalculateAndUpdate: the estimates of the claim's procedures again (with claim history up to its date of
    /// service, without its own), the fee billed, deductible, estimate and write-off of each line, and the totals.
    pub fn claim_calculate_and_update(&mut self, claim_num: i64, data: &InsData) -> Result<()> {
        let Some(mut claim) = self.db.select_one::<Claim>(claim_num)? else { return Ok(()) };
        let pat_num = claim.pat_num;
        let mut all = self.db.select::<ClaimProc>("WHERE PatNum = ?", (pat_num,))?;
        let for_claim = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (claim_num,))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6 ORDER BY ProcDate", (pat_num,))?;
        let update_fee = !matches!(claim.claim_status.as_str(), "R" | "S");
        let (mut claim_fee, mut ded, mut est, mut paid, mut wo) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let Some(plan) = data.plan(claim.plan_num).cloned() else { return Ok(()) };
        for c in for_claim.iter().filter(|c| c.status == ClaimProcStatus::Received) {
            claim_fee += c.fee_billed;
            ded += c.ded_applied;
            est += c.ins_pay_est;
            paid += c.ins_pay_amt;
            wo += c.write_off;
        }
        let mut hist: Vec<ClaimProcHist> = self.hist_list(data, pat_num, claim.date_service, claim_num)?;
        let old: Vec<ClaimProc> = all.clone();
        let mut looped: Vec<ClaimProcHist> = vec![];
        let today = self.today();
        for c in &for_claim {
            let Some(p) = procs.iter().find(|p| p.proc_num == c.proc_num).cloned() else { continue };
            if c.status == ClaimProcStatus::NotReceived {
                if let Some(a) = all.iter_mut().find(|a| a.claim_proc_num == c.claim_proc_num) {
                    a.ins_pay_est = if a.ins_est_total_override != -1.0 { a.ins_est_total_override } else { a.ins_est_total };
                }
            }
            hist.retain(|h| !(h.proc_num == p.proc_num && h.status == ClaimProcStatus::NotReceived));
            self.compute_estimates(&p, &mut all, false, data, Some(History { hist: &hist, looped: &looped }), false)?;
            let these: Vec<ClaimProc> = all.iter().filter(|x| x.proc_num == p.proc_num && x.status != ClaimProcStatus::Preauth).cloned().collect();
            looped.extend(hist_for_proc(&these, &p, p.code_num, data, today));
        }
        // ClaimProcs.Synch.
        for c in all.iter_mut() {
            if c.claim_proc_num == 0 {
                self.cp_insert(c)?;
            } else if let Some(o) = old.iter().find(|o| o.claim_proc_num == c.claim_proc_num).cloned() {
                if format!("{c:?}") != format!("{o:?}") {
                    self.cp_update(c, &o, false)?;
                }
            }
        }
        for o in &old {
            if !all.iter().any(|c| c.claim_proc_num == o.claim_proc_num) {
                self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (o.claim_proc_num,))?;
            }
        }
        let for_claim = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (claim_num,))?;
        let default_prov: i64 = self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        for c0 in for_claim {
            if !matches!(c0.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Preauth | ClaimProcStatus::CapClaim) {
                continue;
            }
            let Some(p) = procs.iter().find(|p| p.proc_num == c0.proc_num).cloned() else { continue };
            let mut c = c0.clone();
            let qty = (p.base_units + p.unit_qty).max(1) as f64;
            if !c.is_overpay && update_fee && plan.claims_use_ucr {
                let prov_num = if p.prov_num == 0 { default_prov } else { p.prov_num };
                let prov = data.providers.iter().find(|x| x.prov_num == prov_num).or(data.providers.first()).cloned().unwrap_or_default();
                let ppo = self.fee_amount0(data, p.code_num, prov.fee_sched, p.clinic_num, prov_num)?;
                c.fee_billed = qty * if p.proc_fee > ppo { p.proc_fee } else { ppo };
            } else if !c.is_overpay && update_fee {
                c.fee_billed = p.proc_fee * qty;
            }
            if !c.is_overpay {
                claim_fee += c.fee_billed;
            }
            if claim.claim_type == "PreAuth" || claim.claim_type == "Cap" || (claim.claim_type == "Other" && !plan.is_medical) {
                self.cp_update(&mut c, &c0, false)?;
                continue;
            }
            c.ins_pay_est = if c.ins_est_total_override != -1.0 { c.ins_est_total_override } else { c.ins_est_total };
            c.ded_applied = if c.ded_est_override != -1.0 { c.ded_est_override } else if c.ded_est != -1.0 { c.ded_est } else { 0.0 };
            if c.status == ClaimProcStatus::NotReceived {
                c.write_off = crate::estimates::write_off_estimate(&c);
                wo += c.write_off;
            }
            ded += c.ded_applied;
            est += c.ins_pay_est;
            self.cp_update(&mut c, &c0, false)?;
        }
        let old_claim = claim.clone();
        if update_fee {
            claim.claim_fee = claim_fee;
        }
        claim.ded_applied = ded;
        claim.ins_pay_est = est;
        claim.ins_pay_amt = paid;
        claim.write_off = wo;
        self.db.update(&claim, &old_claim)?;
        self.db.execute("DELETE FROM claimattach WHERE ClaimNum = ?", (claim_num,))?;
        Ok(())
    }
}

/// The claim statuses of the status box: (code, name).
pub const CLAIM_STATUSES: [(&str, &str); 7] =
    [("U", "Unsent"), ("H", "Hold Until Pri Received"), ("W", "Waiting to Send"), ("P", "Probably Sent"), ("S", "Sent - Verified"), ("R", "Received"), ("I", "Hold for In Process")];

/// The Edit Claim window as it opens.
#[derive(Clone, Debug)]
pub struct ClaimView {
    pub claim: Claim,
    pub old: Claim,
    pub is_new: bool,
    pub patient: Patient,
    pub claim_procs: Vec<ClaimProc>,
    pub procs: Vec<Procedure>,
    /// Lines: date, prov, code, tooth, surf, description, fee, estimate, deductible, ins paid, write-off, status.
    pub rows: Vec<Vec<String>>,
    pub carrier: String,
    pub providers: Vec<Provider>,
}

/// What the user can change (a subset of 24.3's window).
#[derive(Clone, Debug, Default)]
pub struct ClaimFields {
    pub status: String,
    pub date_service: String,
    pub date_sent: String,
    pub date_received: String,
    pub prov_treat: i64,
    pub prov_bill: i64,
    pub pat_relat: i64,
    pub note: String,
    pub claim_identifier: String,
    pub prior_auth: String,
    pub ref_num: String,
}

/// Questions Save may ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimQuestion {
    /// "All items will be marked received.  Continue?" (OK/Cancel)
    MarkAllReceived,
    /// "The received claim has not been finalized. Are you sure you want to continue?" (Yes/No)
    NotFinalized,
    /// "Some of the items are marked received..." (OK/Cancel)
    SomeReceived,
}

impl ClaimQuestion {
    pub fn text(self) -> &'static str {
        match self {
            ClaimQuestion::MarkAllReceived => "All items will be marked received.  Continue?",
            ClaimQuestion::NotFinalized => "The received claim has not been finalized. Are you sure you want to continue?",
            ClaimQuestion::SomeReceived => "Some of the items are marked received.  This is not a good idea since it will cause them to show in the Account as a 'payment'.  Continue anyway?",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimSave {
    Done,
    Ask(ClaimQuestion),
}

fn sd(d: chrono::NaiveDate) -> String {
    if chrono::Datelike::year(&d) < 1880 { String::new() } else { crate::format::short_date(d) }
}

impl Session {
    /// FormClaimEdit's load (the parts this program shows).
    pub fn claim_open(&mut self, claim_num: i64, is_new: bool) -> Result<ClaimView> {
        self.require(EnumPermType::ClaimView)?;
        let Some(claim) = self.db.select_one::<Claim>(claim_num)? else { return fail("This claim has been deleted.") };
        if claim.claim_type == "PreAuth" {
            return not_built("Preauthorizations");
        }
        if claim.med_type.0 != 0 {
            return not_built("Medical and institutional claims");
        }
        let patient = self.db.select_one::<Patient>(claim.pat_num)?.unwrap_or_default();
        let claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (claim_num,))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? ORDER BY ProcDate", (claim.pat_num,))?;
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let all_provs: HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let plan = self.db.select_one::<InsPlan>(claim.plan_num)?.unwrap_or_default();
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
        let mut v = ClaimView { old: claim.clone(), claim, is_new, patient, claim_procs, procs, rows: vec![], carrier, providers };
        v.rows = claim_rows(&v, &codes, &all_provs);
        Ok(v)
    }

    pub fn claim_fields(&self, v: &ClaimView) -> ClaimFields {
        let c = &v.claim;
        ClaimFields {
            status: c.claim_status.clone(),
            date_service: sd(c.date_service),
            date_sent: sd(c.date_sent),
            date_received: sd(c.date_received),
            prov_treat: c.prov_treat,
            prov_bill: c.prov_bill,
            pat_relat: c.pat_relat.0,
            note: c.claim_note.clone(),
            claim_identifier: c.claim_identifier.clone(),
            prior_auth: c.prior_authorization_number.clone(),
            ref_num: c.ref_num_string.clone(),
        }
    }

    /// Save (butSave_Click): ClaimIsValid, the status rules and questions, UpdateClaim, SaveCleanup.
    pub fn claim_save(&mut self, v: &mut ClaimView, f: &ClaimFields, answered: &[ClaimQuestion]) -> Result<ClaimSave> {
        let parse = |t: &str| -> Result<Option<chrono::NaiveDate>> {
            if t.trim().is_empty() {
                return Ok(None);
            }
            crate::format::parse_short_date(t).map(Some).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))
        };
        let ds = parse(&f.date_service)?;
        let dsent = parse(&f.date_sent)?;
        let drec = parse(&f.date_received)?;
        if ds.is_none() {
            return fail("Please enter a date of service");
        }
        let sent_or_rec = f.status == "S" || f.status == "R";
        if sent_or_rec && dsent.is_none() {
            return fail("Please enter date sent.");
        }
        if self.db.pref("ClaimsValidateACN")?.as_deref() == Some("1") {
            return not_built("Checking ADDP claims for an ACN number");
        }
        if f.status == "I" && v.old.claim_status != "I" {
            return fail("Cannot change status to Hold for In Process.");
        }
        if v.old.claim_status == "I" && f.status != "I" {
            return fail("A Claim Status of 'Hold for In Process' cannot be changed here.");
        }
        if self.db.pref("AllowedFeeSchedsAutomate")?.as_deref() == Some("2") {
            return not_built("Saving claims with the blue book turned on");
        }
        let mut drec = drec;
        if f.status == "R" {
            if f.status == "R" && self.db.pref("ProviderIncomeTransferShows")?.as_deref() == Some("1") {
                return not_built("The provider income transfer window after receiving a claim");
            }
            v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
            let all_rec = !v.claim_procs.iter().any(|c| c.status == ClaimProcStatus::NotReceived && !c.is_overpay);
            if !all_rec {
                if !answered.contains(&ClaimQuestion::MarkAllReceived) {
                    return Ok(ClaimSave::Ask(ClaimQuestion::MarkAllReceived));
                }
                let now = self.db.now()?;
                for c in v.claim_procs.clone() {
                    if c.is_overpay || c.status != ClaimProcStatus::NotReceived {
                        continue;
                    }
                    let mut n = c.clone();
                    n.status = ClaimProcStatus::Received;
                    n.date_cp = self.today();
                    n.date_entry = now.date();
                    self.cp_update(&mut n, &c, false)?;
                }
                v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
            }
            let paid = !self.db.select::<ClaimPayment>("WHERE ClaimPaymentNum IN (SELECT ClaimPaymentNum FROM claimproc WHERE ClaimNum = ? AND ClaimPaymentNum != 0)", (v.claim.claim_num,))?.is_empty();
            if self.db.pref("ClaimFinalizeWarning")?.as_deref() == Some("1") && !paid && !answered.contains(&ClaimQuestion::NotFinalized) {
                return Ok(ClaimSave::Ask(ClaimQuestion::NotFinalized));
            }
            if drec.is_none() {
                drec = Some(self.today());
            }
        } else if v.claim_procs.iter().any(|c| c.status == ClaimProcStatus::Received) && !answered.contains(&ClaimQuestion::SomeReceived) {
            return Ok(ClaimSave::Ask(ClaimQuestion::SomeReceived));
        }
        // UpdateClaim.
        let stamp = v.claim.sec_date_t_edit;
        let mut c = self.db.select_one::<Claim>(v.claim.claim_num)?.unwrap_or_else(|| v.claim.clone());
        let before = c.clone();
        c.date_service = ds.unwrap();
        c.date_sent = dsent.unwrap_or(cd_model::table::MIN_DATE);
        c.claim_status = f.status.clone();
        if sent_or_rec && chrono::Datelike::year(&c.date_sent_orig) < 1880 {
            c.date_sent_orig = self.today();
        }
        c.date_received = drec.unwrap_or(cd_model::table::MIN_DATE);
        c.pat_relat = Relat(f.pat_relat);
        c.prov_treat = f.prov_treat;
        c.prov_bill = f.prov_bill;
        c.prior_authorization_number = f.prior_auth.clone();
        c.claim_note = f.note.clone();
        c.ref_num_string = f.ref_num.clone();
        c.claim_identifier = if f.claim_identifier.trim().is_empty() {
            format!("{}{}", replace_patient(&self.db.pref("ClaimIdPrefix")?.unwrap_or_default(), &v.patient), c.claim_num)
        } else {
            f.claim_identifier.clone()
        };
        self.db.update(&c, &before)?;
        self.db.execute("DELETE FROM claimattach WHERE ClaimNum = ?", (c.claim_num,))?;
        // Procedures take the claim's place of service.
        for cp in &v.claim_procs {
            if cp.proc_num == 0 {
                continue;
            }
            if let Some(p) = self.db.select_one::<Procedure>(cp.proc_num)? {
                if p.place_service != c.place_service {
                    return not_built("Changing the procedures' place of service from the claim");
                }
            }
        }
        let user = self.user.clone();
        let pat = v.patient.clone();
        if sent_or_rec {
            let text = format!("{}, Date of service: {}", crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i), crate::format::short_date(c.date_service));
            security_log::write(&mut self.db, &user, EnumPermType::ClaimEdit, c.pat_num, &text, 0)?;
        }
        if v.claim_procs.iter().any(|x| x.clinic_num != c.clinic_num) {
            self.db.execute("UPDATE claimproc SET ClinicNum = ? WHERE ClaimNum = ?", (c.clinic_num, c.claim_num))?;
        }
        // SaveCleanup.
        let text = if v.is_new { format!("New claim created for {},{}", pat.l_name, pat.f_name) } else { format!("Claim saved for {},{}", pat.l_name, pat.f_name) };
        security_log::write_full(&mut self.db, &user, EnumPermType::ClaimEdit, pat.pat_num, &text, c.claim_num, stamp)?;
        // Claims.ReceiveAsNoPaymentIfNeeded, when the claim just became Sent.
        if v.old.claim_status != "S" && c.claim_status == "S" {
            if self.receive_as_no_payment_if_needed(c.claim_num)? {
                v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (c.claim_num,))?;
            }
        }
        v.claim = self.db.select_one::<Claim>(c.claim_num)?.unwrap_or(c);
        Ok(ClaimSave::Done)
    }

    /// Delete (butDelete_Click), for a claim that is not new.
    pub fn claim_delete(&mut self, v: &mut ClaimView, f: &ClaimFields) -> Result<()> {
        if f.date_service.trim().is_empty() {
            return fail("Please enter a date of service");
        }
        let stamp = v.claim.sec_date_t_edit;
        // UpdateClaim runs first in 24.3; the claim is deleted right after, so only its checks matter here.
        if v.claim_procs.iter().any(|c| c.claim_payment_num > 0) {
            return fail("You cannot delete this claim while any insurance checks are attached.  You will have to detach all insurance checks first.");
        }
        if v.claim_procs.iter().any(|c| c.ins_pay_amt > 0.0) {
            return fail("You cannot delete this claim while there are insurance payments.  Set all Insurance Paid amounts to zero first.");
        }
        if f.status == "R" {
            return fail("You cannot delete this claim while status is Received.  You will have to change the status first.");
        }
        if !self.db.select::<Etrans835Attach>("WHERE ClaimNum = ?", (v.claim.claim_num,))?.is_empty() {
            return not_built("Deleting a claim attached to an ERA");
        }
        self.delete_claim_helper(v.claim.claim_num)?;
        let pat = v.patient.clone();
        let text = format!(
            "{}, Date Entry: {}, Date of Service: {}",
            crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
            crate::format::short_date(v.claim.sec_date_entry),
            crate::format::short_date(v.claim.date_service)
        );
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, EnumPermType::ClaimDelete, v.claim.pat_num, &text, v.claim.claim_num, stamp)
    }

    /// Cancel on a new claim (FormClosing): it is deleted again, with 24.3's entry and its snapshots.
    pub fn claim_cancel_new(&mut self, v: &ClaimView) -> Result<()> {
        if !v.is_new {
            return Ok(());
        }
        if v.claim.ins_pay_amt > 0.0 {
            return fail("Not allowed to cancel because an insurance payment was entered.  Either click OK, or zero out the insurance payments.");
        }
        let stamp = v.claim.sec_date_t_edit;
        let pat = v.patient.clone();
        let user = self.user.clone();
        let text = format!("New claim cancelled for {},{}", pat.l_name, pat.f_name);
        security_log::write_full(&mut self.db, &user, EnumPermType::ClaimEdit, pat.pat_num, &text, v.claim.claim_num, stamp)?;
        let cps: Vec<i64> = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (v.claim.claim_num,))?.iter().map(|c| c.claim_proc_num).collect();
        self.delete_claim_helper(v.claim.claim_num)?;
        if self.db.pref("ClaimSnapshotEnabled")?.as_deref() == Some("1") && self.db.pref("ClaimSnapshotTriggerType")?.as_deref() != Some("Service") {
            for n in cps {
                self.db.execute("DELETE FROM claimsnapshot WHERE ClaimProcNum = ?", (n,))?;
            }
        }
        Ok(())
    }

    /// ClaimL.DeleteClaimHelper: the claim's lines go back to estimates (with their base estimates again), payments by
    /// total and supplementals go, then the claim.
    pub fn delete_claim_helper(&mut self, claim_num: i64) -> Result<()> {
        let Some(claim) = self.db.select_one::<Claim>(claim_num)? else { return Ok(()) };
        let data = self.ins_data(claim.pat_num)?;
        let cps = self.db.select::<ClaimProc>("WHERE PatNum = ? AND ClaimNum = ?", (claim.pat_num, claim_num))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6", (claim.pat_num,))?;
        if claim.claim_type == "PreAuth" || claim.claim_type == "Cap" {
            for c in &cps {
                self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (c.claim_proc_num,))?;
            }
        } else {
            let plan = data.plan(claim.plan_num).cloned().unwrap_or_default();
            for c in &cps {
                if c.status == ClaimProcStatus::Supplemental || c.proc_num == 0 || c.is_overpay {
                    self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (c.claim_proc_num,))?;
                    continue;
                }
                let mut n = c.clone();
                n.status = ClaimProcStatus::Estimate;
                n.claim_num = 0;
                let p = procs.iter().find(|p| p.proc_num == c.proc_num).cloned().unwrap_or_default();
                if p.proc_num_lab == 0 {
                    if let Some(pp) = data.pat_plans.iter().find(|x| x.ins_sub_num == c.ins_sub_num).cloned() {
                        let (tot, wo) = if pp.ordinal == 1 { (0.0, 0.0) } else { (self.paid_other_ins_total(&n, &data)?, self.write_off_other_ins(&n, &data)?) };
                        self.compute_base_est_pub(&mut n, &p, &plan, pp.pat_plan_num, &data, tot, tot, wo)?;
                    }
                }
                self.cp_update(&mut n, c, false)?;
            }
        }
        // ClaimProcs.DeleteEstimatesForDroppedPatPlan.
        for c in &cps {
            let Some(now) = self.db.select_one::<ClaimProc>(c.claim_proc_num)? else { continue };
            let open = matches!(now.status, ClaimProcStatus::NotReceived | ClaimProcStatus::CapClaim | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate) || (now.status == ClaimProcStatus::Received && now.ins_pay_amt == 0.0);
            if open && !data.pat_plans.iter().any(|pp| pp.ins_sub_num == now.ins_sub_num) {
                self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (now.claim_proc_num,))?;
            }
        }
        self.db.execute("DELETE FROM claim WHERE ClaimNum = ?", (claim_num,))?;
        Ok(())
    }

    fn ordinal_of_sub(data: &InsData, sub: i64) -> i64 {
        data.pat_plans.iter().find(|p| p.ins_sub_num == sub).map_or(0, |p| p.ordinal as i64)
    }

    /// ClaimProcs.GetPaidOtherInsTotal.
    fn paid_other_ins_total(&mut self, cp: &ClaimProc, data: &InsData) -> Result<f64> {
        if cp.proc_num == 0 {
            return Ok(0.0);
        }
        let mine = Self::ordinal_of_sub(data, cp.ins_sub_num);
        if mine == 1 {
            return Ok(0.0);
        }
        let mut t = 0.0;
        for c in self.db.select::<ClaimProc>("WHERE ProcNum = ?", (cp.proc_num,))? {
            if Self::ordinal_of_sub(data, c.ins_sub_num) >= mine {
                continue;
            }
            if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental) {
                t += c.ins_pay_amt;
            }
            if !matches!(c.status, ClaimProcStatus::Estimate | ClaimProcStatus::NotReceived) {
                continue;
            }
            t += if c.ins_est_total_override != -1.0 { c.ins_est_total_override } else { c.ins_est_total };
        }
        Ok(t)
    }

    /// ClaimProcs.GetWriteOffOtherIns.
    fn write_off_other_ins(&mut self, cp: &ClaimProc, data: &InsData) -> Result<f64> {
        if cp.proc_num == 0 {
            return Ok(0.0);
        }
        let mine = Self::ordinal_of_sub(data, cp.ins_sub_num);
        if mine == 1 {
            return Ok(0.0);
        }
        let mut t = 0.0;
        for c in self.db.select::<ClaimProc>("WHERE ProcNum = ?", (cp.proc_num,))? {
            if Self::ordinal_of_sub(data, c.ins_sub_num) >= mine {
                continue;
            }
            if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental) {
                t += c.write_off;
            }
            if !matches!(c.status, ClaimProcStatus::Estimate | ClaimProcStatus::NotReceived) {
                continue;
            }
            if c.write_off_est_override != -1.0 {
                t += c.write_off_est_override;
            } else if c.write_off_est != -1.0 {
                t += c.write_off_est;
            }
        }
        Ok(t)
    }

    /// Claims.ReceiveAsNoPaymentIfNeeded: a claim sent without assignment of benefits is received at no payment.
    fn receive_as_no_payment_if_needed(&mut self, claim_num: i64) -> Result<bool> {
        let Some(mut claim) = self.db.select_one::<Claim>(claim_num)? else { return Ok(false) };
        let clinic_pref = |s: &mut Session, name: &str, clinic: i64| -> Result<Option<String>> {
            Ok(s.db.select::<ClinicPref>("WHERE PrefName = ? AND ClinicNum = ?", (name.to_string(), clinic))?.pop().map(|p| p.value_string))
        };
        let auto = match clinic_pref(self, "InsAutoReceiveNoAssign", claim.clinic_num)? {
            Some(v) if claim.clinic_num != 0 => v == "1",
            _ => self.db.pref("InsAutoReceiveNoAssign")?.as_deref() == Some("1"),
        };
        if claim.claim_type == "PreAuth" || !auto {
            return Ok(false);
        }
        let sub = self.db.select_one::<InsSub>(claim.ins_sub_num)?.unwrap_or_default();
        let assign = if self.db.select::<ClinicPref>("WHERE PrefName = 'InsDefaultAssignBen' AND ClinicNum = ?", (claim.clinic_num,))?.is_empty() { sub.assign_ben } else { false };
        if assign {
            return Ok(false);
        }
        let cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (claim_num,))?;
        if cps.iter().any(|c| c.status == ClaimProcStatus::Received || c.ins_pay_amt != 0.0) {
            return Ok(false);
        }
        let now = self.db.now()?;
        let user = self.user.clone();
        for c in cps {
            let mut n = c.clone();
            if n.status != ClaimProcStatus::CapClaim && !n.is_overpay {
                n.status = ClaimProcStatus::Received;
                n.date_entry = now.date();
                n.date_cp = self.today();
            }
            n.ins_pay_est = 0.0;
            n.ins_pay_amt = 0.0;
            n.ded_applied = 0.0;
            n.pay_plan_num = 0;
            // ClaimProcs.CreateAuditTrailEntryForClaimProcPayment (a new insurance payment).
            let code = match self.db.select_one::<Procedure>(n.proc_num)? {
                Some(p) => self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default(),
                None => String::new(),
            };
            let mut proc_log = if code.is_empty() { String::new() } else { format!("amount for procedure {code}, ") };
            if n.write_off != c.write_off {
                let text = format!("Write-off {proc_log}changed from {} to {}", crate::format::currency(c.write_off), crate::format::currency(n.write_off));
                security_log::write(&mut self.db, &user, EnumPermType::InsWriteOffEdit, n.pat_num, &text, 0)?;
            }
            if n.ins_pay_amt == c.ins_pay_amt {
                if !proc_log.is_empty() {
                    proc_log = format!("Insurance payment {proc_log}");
                }
                let text = format!("{proc_log}Insurance payment amount {}", crate::format::currency(n.ins_pay_amt));
                security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, n.pat_num, &text, 0)?;
            }
            self.cp_update(&mut n, &c, true)?;
        }
        // The automatic entry: no user, from the automatic claim receive.
        let mut log = SecurityLog {
            date_t_previous: claim.sec_date_t_edit,
            perm_type: EnumPermType::ClaimSentEdit,
            user_num: 0,
            log_text: "A claim was automatically received by the 'Auto receive claims with no assignment of benefits' preference.".into(),
            comp_name: std::env::var("COMPUTERNAME").unwrap_or_default(),
            pat_num: claim.pat_num,
            f_key: claim.claim_num,
            log_source: LogSources::ClaimReceiveAutomatic,
            ..Default::default()
        };
        let num = self.db.insert(&mut log)?;
        if self.db.has_table("securityloghash") {
            if let Some(saved) = self.db.select_one::<SecurityLog>(num)? {
                self.db.insert(&mut SecurityLogHash { security_log_num: num, log_hash: security_log::hash(&saved), ..Default::default() })?;
            }
        }
        let old = claim.clone();
        claim.ins_pay_est = 0.0;
        claim.ins_pay_amt = 0.0;
        claim.ded_applied = 0.0;
        claim.date_received = self.today();
        claim.claim_status = "R".into();
        self.db.update(&claim, &old)?;
        self.db.execute("DELETE FROM claimattach WHERE ClaimNum = ?", (claim_num,))?;
        if self.db.pref("ClaimPrimaryReceivedRecalcSecondary")?.as_deref() == Some("1") && claim.claim_type == "P" {
            self.recalc_secondaries_of(claim_num)?;
        }
        Ok(true)
    }

    /// Claims.CalculateAndUpdateSecondariesFromPrimaries: the secondary claims not yet received for the same procedures.
    fn recalc_secondaries_of(&mut self, claim_num: i64) -> Result<()> {
        let cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (claim_num,))?;
        let procs: Vec<i64> = cps.iter().map(|c| c.proc_num).filter(|n| *n != 0).collect();
        if procs.is_empty() {
            return Ok(());
        }
        let list = procs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let others = self.db.select::<ClaimProc>(&format!("WHERE ProcNum IN ({list}) AND ClaimNum != 0 AND Status = ?"), (ClaimProcStatus::NotReceived.0,))?;
        let mut claims: Vec<i64> = others.iter().map(|c| c.claim_num).collect();
        claims.sort();
        claims.dedup();
        for n in claims {
            let Some(c) = self.db.select_one::<Claim>(n)? else { continue };
            if c.claim_type != "S" || !(c.claim_status == "U" || c.claim_status == "H") {
                continue;
            }
            let data = self.ins_data(c.pat_num)?;
            self.claim_calculate_and_update(n, &data)?;
        }
        Ok(())
    }
}

impl Session {
    /// ClaimProcs.Insert: the entry user, and the supplemental-received date for received lines.
    pub(crate) fn cp_insert(&mut self, c: &mut ClaimProc) -> Result<()> {
        c.sec_user_num_entry = self.user.user_num;
        c.date_supp_received = if matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental) { self.today() } else { cd_model::table::MIN_DATE };
        self.db.insert(c)?;
        Ok(())
    }

    /// ClaimProcs.Update: the supplemental-received date follows the status. `old_given` as 24.3's claimProcOld argument.
    pub(crate) fn cp_update(&mut self, c: &mut ClaimProc, old: &ClaimProc, old_given: bool) -> Result<()> {
        let today = self.today();
        let rec = matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental);
        if rec && chrono::Datelike::year(&c.date_supp_received) < 1880 && (!old_given || c.status != old.status) {
            c.date_supp_received = today;
        } else if !rec && c.date_supp_received == today {
            c.date_supp_received = cd_model::table::MIN_DATE;
        }
        self.db.update(&*c, old)?;
        Ok(())
    }
}

fn claim_rows(v: &ClaimView, codes: &HashMap<i64, ProcedureCode>, provs: &HashMap<i64, String>) -> Vec<Vec<String>> {
    let f2 = |x: f64| format!("{x:.2}");
    v.claim_procs
        .iter()
        .map(|c| {
            let p = v.procs.iter().find(|p| p.proc_num == c.proc_num).cloned().unwrap_or_default();
            let code = codes.get(&p.code_num).cloned().unwrap_or_default();
            let status = match c.status {
                ClaimProcStatus::NotReceived => "",
                ClaimProcStatus::Received => "Rec",
                ClaimProcStatus::Supplemental => "Supp",
                ClaimProcStatus::CapClaim => "Cap",
                _ => "",
            };
            vec![
                sd(c.proc_date),
                provs.get(&c.prov_num).cloned().unwrap_or_default(),
                if c.proc_num == 0 { String::new() } else { c.code_sent.clone() },
                p.tooth_num.clone(),
                p.surf.clone(),
                if c.proc_num == 0 { "Total Payment".into() } else { code.descript.clone() },
                f2(c.fee_billed),
                f2(c.ins_pay_est),
                f2(c.ded_applied),
                f2(c.ins_pay_amt),
                f2(c.write_off),
                status.into(),
            ]
        })
        .collect()
}
