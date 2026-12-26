//! Claims: creating them from the Account (ClaimL.GetCreateClaimDataWrapper, CreateClaimFromWrapper and CreateClaim,
//! AccountModules.CreateClaim and Claims.CalculateAndUpdate in 24.3). Medical, Canadian, multi-visit and ortho claims
//! are not built yet and are refused before anything is written.
use crate::estimates::InsData;
use crate::ins_hist::{hist_for_proc, ClaimProcHist, History};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use std::collections::HashMap;

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this claim."))
}

/// What making claims came to: the claims made (none when the primary's question was answered Cancel), or the next
/// question to ask; with 24.3's notices (procedures left off as NoBillIns) to show either way.
#[derive(Debug, Clone)]
pub enum ClaimsCreated {
    Made { made: Vec<i64>, chosen: Vec<i64>, notices: Vec<String> },
    Ask { question: String, notices: Vec<String> },
    /// Refused after the notices were due (24.3 shows the notices, then the message).
    Failed { error: String, notices: Vec<String> },
}

struct Precheck {
    notices: Vec<String>,
    ask: Option<String>,
    allowed: Vec<ClaimKind>,
}

/// Which plan of the patient's a claim is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimKind {
    Primary,
    Secondary,
    Tertiary,
    /// The patient's first medical plan (ClaimL.CreateClaim's "Med").
    Medical,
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
            ClaimKind::Medical => return medical_ordinal(data),
        };
        if n == want {
            return pp.ordinal as i64;
        }
    }
    0
}

/// PatPlans.GetOrdinal(PriSecMed.Medical): the ordinal of the patient's first medical plan (0 when none).
pub fn medical_ordinal(data: &InsData) -> i64 {
    let mut pps: Vec<&PatPlan> = data.pat_plans.iter().collect();
    pps.sort_by_key(|p| p.ordinal);
    for pp in pps {
        let sub = data.sub(pp.ins_sub_num);
        if data.plan(sub.plan_num).is_some_and(|p| p.is_medical) {
            return pp.ordinal as i64;
        }
    }
    0
}

/// The plan and description ClaimL.CreateClaim picks for a claim kind.
fn kind_ordinal(kind: ClaimKind, data: &InsData) -> (i64, &'static str) {
    match kind {
        ClaimKind::Primary => (dental_ordinal(ClaimKind::Primary, data), "primary"),
        ClaimKind::Secondary => (dental_ordinal(ClaimKind::Secondary, data), "secondary"),
        ClaimKind::Tertiary => (dental_ordinal(ClaimKind::Tertiary, data), "tertiary"),
        ClaimKind::Medical => (medical_ordinal(data), "medical"),
    }
}

fn sub_for_ordinal(data: &InsData, ordinal: i64) -> i64 {
    data.pat_plans.iter().find(|p| p.ordinal as i64 == ordinal).map_or(0, |p| p.ins_sub_num)
}

fn relat_for_ordinal(data: &InsData, ordinal: i64) -> Relat {
    data.pat_plans.iter().find(|p| p.ordinal as i64 == ordinal).map_or(Relat::Self_, |p| p.relationship)
}

/// Patients.ReplacePatient for the claim identifier prefix (the tags 24.3's default prefixes use).
pub(crate) fn replace_patient(template: &str, p: &Patient) -> String {
    template.replace("[PatNum]", &p.pat_num.to_string()).replace("[FName]", &p.f_name).replace("[LName]", &p.l_name)
}

impl Session {
    /// The Account's Insurance button: the primary claim for the chosen procedures (all completed ones that still need
    /// sending when none are chosen), then the secondary and tertiary ones held. Returns the claims made, primary first.
    /// `verbose` as 24.3's screen: only the primary claim is made, for the Edit Claim window. Returns the claims made
    /// and the procedures chosen. A $0 procedure question (ClaimZeroDollarProcBehavior Warn) is an error here: use
    /// claims_create_answered to ask it.
    pub fn claims_create(&mut self, pat_num: i64, selected: &[i64], verbose: bool) -> Result<(Vec<i64>, Vec<i64>)> {
        match self.claims_create_answered(pat_num, selected, verbose, &[])? {
            ClaimsCreated::Made { made, chosen, .. } => Ok((made, chosen)),
            ClaimsCreated::Ask { question, .. } => fail(question),
            ClaimsCreated::Failed { error, .. } => fail(error),
        }
    }

    /// claims_create with the answers to the $0 procedure questions so far (asked before anything is written, primary
    /// first), and 24.3's notices (procedures left off as NoBillIns) to show.
    pub fn claims_create_answered(&mut self, pat_num: i64, selected: &[i64], verbose: bool, answers: &[bool]) -> Result<ClaimsCreated> {
        self.require(EnumPermType::ClaimView)?;
        self.clearinghouse_defaults_check()?;
        let data = self.ins_data(pat_num)?;
        if data.pat_plans.is_empty() {
            return fail("Patient does not have insurance.");
        }
        // Medical insurance and no dental: the claim is a medical one (avoids several medical plans and no dental).
        let lead = if medical_ordinal(&data) > 0 && dental_ordinal(ClaimKind::Primary, &data) == 0 && dental_ordinal(ClaimKind::Secondary, &data) == 0 {
            ClaimKind::Medical
        } else {
            ClaimKind::Primary
        };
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
        }
        // The questions 24.3 asks for each claim, asked before anything is written.
        let mut kinds = vec![lead];
        if !verbose {
            for k in [ClaimKind::Secondary, ClaimKind::Tertiary] {
                if dental_ordinal(k, &data) > 0 {
                    kinds.push(k);
                }
            }
        }
        let pre = self.claims_precheck(&data, &kinds, &claim_procs, &procs, &chosen, answers)?;
        if let Some(question) = pre.ask {
            return Ok(ClaimsCreated::Ask { question, notices: pre.notices });
        }
        if !pre.allowed.contains(&lead) {
            return Ok(ClaimsCreated::Made { made: vec![], chosen, notices: pre.notices });
        }
        let pat = data.patient.clone();
        // The primary claim.
        let claim = Claim { claim_status: "W".into(), date_sent: self.today(), date_sent_orig: cd_model::table::MIN_DATE, ..Default::default() };
        let n = match self.create_claim(claim, lead, &data, &mut claim_procs, &procs, &chosen) {
            Ok(n) => n,
            Err(e) => return Ok(ClaimsCreated::Failed { error: e.0, notices: pre.notices }),
        };
        if verbose {
            // The Edit Claim window opens for it; the others follow its Save (claims_create_rest).
            return Ok(ClaimsCreated::Made { made: vec![n], chosen, notices: pre.notices });
        }
        let user = self.user.clone();
        let text = format!("New claim created for {},{}", pat.l_name, pat.f_name);
        let stamp = self.db.select_one::<Claim>(n)?.map(|c| c.sec_date_t_edit).unwrap_or_default();
        security_log::write_full(&mut self.db, &user, EnumPermType::ClaimEdit, pat.pat_num, &text, n, stamp)?;
        let mut made = vec![n];
        let more: Vec<ClaimKind> = pre.allowed.iter().copied().filter(|k| *k != lead).collect();
        match self.create_more_claims(pat_num, &chosen, &more) {
            Ok(m) => made.extend(m),
            Err(e) => return Ok(ClaimsCreated::Failed { error: e.0, notices: pre.notices }),
        }
        Ok(ClaimsCreated::Made { made, chosen, notices: pre.notices })
    }

    /// The Account's Insurance > Medical (menuInsMedical_Click): a medical claim for the chosen procedures, or (none
    /// chosen) the completed ones with a fee and a medical code that still need sending to the first medical plan. The
    /// claim's window opens as new, as for a verbose primary claim. `answers` as claims_create_answered.
    pub fn claims_create_medical(&mut self, pat_num: i64, selected: &[i64], answers: &[bool]) -> Result<ClaimsCreated> {
        self.require(EnumPermType::ClaimView)?;
        self.clearinghouse_defaults_check()?;
        let data = self.ins_data(pat_num)?;
        let med_sub = data.pat_plans.iter().map(|pp| data.sub(pp.ins_sub_num)).find(|s| data.plan(s.plan_num).is_some_and(|p| p.is_medical)).map_or(0, |s| s.ins_sub_num);
        if med_sub == 0 {
            return fail("Patient does not have medical insurance.");
        }
        let mut claim_procs = self.db.select::<ClaimProc>("WHERE PatNum = ?", (pat_num,))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6 ORDER BY ProcDate", (pat_num,))?;
        let mut chosen: Vec<i64> = selected.to_vec();
        if chosen.is_empty() {
            for p in procs.iter().filter(|p| p.proc_status == ProcStat::C) {
                if p.proc_fee == 0.0 || p.medical_code.is_empty() {
                    continue;
                }
                if claim_procs.iter().any(|c| c.proc_num == p.proc_num && !c.no_bill_ins && c.ins_sub_num == med_sub && c.status == ClaimProcStatus::Estimate) {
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
        }
        let pre = self.claims_precheck(&data, &[ClaimKind::Medical], &claim_procs, &procs, &chosen, answers)?;
        if let Some(question) = pre.ask {
            return Ok(ClaimsCreated::Ask { question, notices: pre.notices });
        }
        if !pre.allowed.contains(&ClaimKind::Medical) {
            return Ok(ClaimsCreated::Made { made: vec![], chosen, notices: pre.notices });
        }
        let claim = Claim { claim_status: "W".into(), date_sent: self.today(), date_sent_orig: cd_model::table::MIN_DATE, ..Default::default() };
        match self.create_claim(claim, ClaimKind::Medical, &data, &mut claim_procs, &procs, &chosen) {
            Ok(n) => Ok(ClaimsCreated::Made { made: vec![n], chosen, notices: pre.notices }),
            Err(e) => Ok(ClaimsCreated::Failed { error: e.0, notices: pre.notices }),
        }
    }

    /// Clearinghouses.CheckClearinghouseDefaults.
    fn clearinghouse_defaults_check(&mut self) -> Result<()> {
        if self.db.pref("ClearinghouseDefaultDent")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) == 0 {
            return fail("No default dental clearinghouse defined.");
        }
        if self.db.pref("ShowFeatureMedicalInsurance")?.as_deref() == Some("1") && self.db.pref("ClearinghouseDefaultMed")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) == 0 {
            return fail("No default medical clearinghouse defined.");
        }
        Ok(())
    }

    /// The notices and the next unanswered question for the claims to make, and which of them will be made (up to one
    /// whose question was answered Cancel; a later claim 24.3 refuses is still tried, so its message shows).
    fn claims_precheck(&mut self, data: &InsData, kinds: &[ClaimKind], claim_procs: &[ClaimProc], procs: &[Procedure], chosen: &[i64], answers: &[bool]) -> Result<Precheck> {
        let mut pre = Precheck { notices: vec![], ask: None, allowed: vec![] };
        let mut asked = 0;
        for (i, k) in kinds.iter().enumerate() {
            let (notice, question) = match self.claim_bill_check(*k, data, claim_procs, procs, chosen) {
                Ok((_, n, q)) => (n, q),
                Err(e) if i == 0 => return Err(e),
                Err(_) => {
                    pre.allowed.push(*k);
                    break;
                }
            };
            if let Some(n) = notice {
                pre.notices.push(n);
            }
            if let Some(q) = question {
                match answers.get(asked) {
                    None => {
                        pre.ask = Some(q);
                        return Ok(pre);
                    }
                    Some(false) => break,
                    Some(true) => {}
                }
                asked += 1;
            }
            pre.allowed.push(*k);
        }
        Ok(pre)
    }

    /// After the primary claim's window was saved: the unearned allocation check, then the secondary (held) and
    /// tertiary (unsent) claims for the same procedures.
    pub fn claims_create_rest(&mut self, pat_num: i64, chosen: &[i64]) -> Result<Vec<i64>> {
        match self.claims_create_rest_answered(pat_num, chosen, &[])? {
            ClaimsCreated::Made { made, .. } => Ok(made),
            ClaimsCreated::Ask { question, .. } => fail(question),
            ClaimsCreated::Failed { error, .. } => fail(error),
        }
    }

    /// claims_create_rest with the answers to its $0 procedure questions and the notices to show.
    pub fn claims_create_rest_answered(&mut self, pat_num: i64, chosen: &[i64], answers: &[bool]) -> Result<ClaimsCreated> {
        let data = self.ins_data(pat_num)?;
        let kinds: Vec<ClaimKind> = [ClaimKind::Secondary, ClaimKind::Tertiary].into_iter().filter(|k| dental_ordinal(*k, &data) > 0).collect();
        let claim_procs = self.db.select::<ClaimProc>("WHERE PatNum = ?", (pat_num,))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6 ORDER BY ProcDate", (pat_num,))?;
        let pre = self.claims_precheck(&data, &kinds, &claim_procs, &procs, chosen, answers)?;
        if let Some(question) = pre.ask {
            return Ok(ClaimsCreated::Ask { question, notices: pre.notices });
        }
        let made = match self.create_more_claims(pat_num, chosen, &pre.allowed) {
            Ok(m) => m,
            Err(e) => return Ok(ClaimsCreated::Failed { error: e.0, notices: pre.notices }),
        };
        Ok(ClaimsCreated::Made { made, chosen: chosen.to_vec(), notices: pre.notices })
    }

    /// The secondary (held) and tertiary (unsent) claims for the procedures, with their entries.
    fn create_more_claims(&mut self, pat_num: i64, chosen: &[i64], kinds: &[ClaimKind]) -> Result<Vec<i64>> {
        let data = self.ins_data(pat_num)?;
        let pat = data.patient.clone();
        let user = self.user.clone();
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6 ORDER BY ProcDate", (pat_num,))?;
        let mut claim_procs;
        let mut made = vec![];
        for (kind, status, tag) in [(ClaimKind::Secondary, "H", "New claim created for "), (ClaimKind::Tertiary, "U", "New tertiary claim created for ")] {
            if dental_ordinal(kind, &data) == 0 || !kinds.contains(&kind) {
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

    /// ClaimL.CreateClaim's checks before the claim is made, for one plan: the procedures it bills (those marked NoBillIns
    /// for the plan left off, with 24.3's notice listing them), and the $0 procedure question when ClaimZeroDollarProcBehavior
    /// is Warn. Refuses as 24.3 does when every procedure is NoBillIns or a $0 procedure is blocked.
    fn claim_bill_check(&mut self, kind: ClaimKind, data: &InsData, claim_procs: &[ClaimProc], procs: &[Procedure], chosen: &[i64]) -> Result<(Vec<Procedure>, Option<String>, Option<String>)> {
        let (ord, desc) = kind_ordinal(kind, data);
        let sub = data.sub(sub_for_ordinal(data, ord));
        let plan = data.plan(sub.plan_num).cloned().unwrap_or_default();
        let selected: Vec<Procedure> = procs.iter().filter(|p| chosen.contains(&p.proc_num)).cloned().collect();
        // Procedures.NoBillIns.
        let no_bill = |p: &Procedure| claim_procs.iter().any(|c| c.proc_num == p.proc_num && c.plan_num == plan.plan_num && c.no_bill_ins);
        let bill: Vec<Procedure> = selected.iter().filter(|p| !no_bill(p)).cloned().collect();
        if !selected.is_empty() && bill.is_empty() {
            return fail(format!("No {desc} claim will be created due to all procedures being marked as NoBillIns."));
        }
        let mut notice = None;
        let left: Vec<&Procedure> = selected.iter().filter(|p| no_bill(p)).collect();
        if !left.is_empty() {
            let mut m = format!("The following procedures were marked as NoBillIns. They will be excluded from the {desc} claim.\r\n");
            for p in left {
                let code = data.codes.get(&p.code_num).cloned().unwrap_or_default();
                let tooth = if p.tooth_num.is_empty() { String::new() } else { format!("Tth {} ", p.tooth_num) };
                m += &format!("{} {} - {}\r\n", code.proc_code, tooth, code.descript);
            }
            notice = Some(m);
        }
        let zero = bill.iter().any(|p| p.proc_fee.abs() < 0.0000001);
        let mut question = None;
        match self.db.pref("ClaimZeroDollarProcBehavior")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) {
            1 if zero => question = Some(format!("You are about to make a {desc} claim that will include a $0 procedure.  Continue?")),
            2 if zero => return fail("You can't make a claim for a $0 procedure."),
            _ => {}
        }
        Ok((bill, notice, question))
    }

    /// ClaimL.CreateClaim and AccountModules.CreateClaim for one plan.
    fn create_claim(&mut self, mut claim: Claim, kind: ClaimKind, data: &InsData, claim_procs: &mut Vec<ClaimProc>, procs: &[Procedure], chosen: &[i64]) -> Result<i64> {
        let (ord, desc) = kind_ordinal(kind, data);
        let sub = data.sub(sub_for_ordinal(data, ord));
        let plan = data.plan(sub.plan_num).cloned().unwrap_or_default();
        let _ = desc;
        let (bill, _, _) = self.claim_bill_check(kind, data, &claim_procs[..], procs, chosen)?;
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
        if kind != ClaimKind::Medical && diag(&list) > 4 {
            return fail("Claim has more than 4 unique diagnosis codes.  Create multiple claims instead.");
        }
        if diag(&list) > 12 {
            return fail("Claim has more than 12 unique diagnosis codes.  Create multiple claims instead.");
        }
        for p in &list {
            if claim_procs.iter().any(|c| c.proc_num == p.proc_num && c.ins_sub_num == sub.ins_sub_num && c.claim_num > 0 && c.status != ClaimProcStatus::Preauth) {
                return fail("Not allowed to send a procedure to the same insurance company twice.");
            }
        }
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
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
            ClaimKind::Medical => {
                claim.pat_relat = data.pat_plans.iter().find(|p| p.ins_sub_num == sub.ins_sub_num).map_or(Relat::Self_, |p| p.relationship);
                claim.claim_type = "Other".into();
                claim.med_type = if self.db.pref("ClaimMedTypeIsInstWhenInsPlanIsMedical")?.as_deref() == Some("1") { EnumClaimMedType::Institutional } else { EnumClaimMedType::Medical };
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
                ClaimKind::Medical => "Med",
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
        // ProcMultiVisits.UpdateGroupForProc(listProcs[0]): a multi-visit group's claims take In Process or Waiting, with
        // the group's dates (nothing for a procedure in no group).
        if let Some(first) = list.first() {
            self.update_group_for_proc(first.proc_num, first.proc_status)?;
        }
        // ClaimEditRequireNoMissingData: the new claim checked as the send queue checks it (Eclaims.GetMissingData with
        // the claim's clearinghouse, UB04 skipped); a claim with missing data is deleted again (not preauthorizations).
        if self.db.pref("ClaimEditRequireNoMissingData")?.as_deref() == Some("1") {
            let missing = self.claim_missing_data_new(claim.claim_num)?;
            if !missing.is_empty() && claim.claim_type != "PreAuth" {
                self.delete_claim_helper(claim.claim_num)?;
                return fail(format!("Cannot create claim due to missing data. The claim has the following errors: {missing}"));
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
    /// ClaimEditShowPayTracking: the claim payment tracking definitions (all, hidden ones too, in order), else None.
    /// The payment window offers the visible ones; the claim's grid names any.
    pub pay_tracking: Option<Vec<Def>>,
    /// FormPayPlanSelect's answer when the patient has several insurance payment plans: Some(plan), Some(0) for
    /// Cancel (no plan); None when not asked (By Procedure and By Total then stop with INS_PAY_PLAN_PICK).
    pub ins_pay_plan_pick: Option<i64>,
    /// The claim's condition codes (ClaimCondCodeLogs.GetByClaimNum) and value codes (ClaimValCodeLogs.GetForClaim).
    pub cond_codes: Option<ClaimCondCodeLog>,
    pub val_codes: Vec<ClaimValCodeLog>,
}

/// The claim window's medical and institutional boxes (the UB04 tab and the Misc tab's MedType and dates).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClaimMedFields {
    /// EnumClaimMedType: 0 Dental, 1 Medical, 2 Institutional.
    pub med_type: i64,
    pub uniform_bill_type: String,
    pub admission_type: String,
    pub admission_source: String,
    pub patient_status: String,
    /// Condition codes 18-28 (Code0-Code10).
    pub cond: [String; 11],
    /// Value codes 39a-41d, in 24.3's box order (39a, 40a, 41a, 39b, ...): code and amount text.
    pub vals: [(String, String); 12],
    pub date_illness: String,
    pub date_illness_qualifier: i64,
    pub date_other: String,
    pub date_other_qualifier: i64,
    pub is_outside_lab: bool,
}

/// FormClaimProc's boxes for a total payment line.
#[derive(Clone, Debug, Default)]
pub struct TotalLineEdit {
    pub date_cp: String,
    pub prov: i64,
    pub ded: String,
    pub ins_pay: String,
    pub write_off: String,
    pub remarks: String,
    pub tracking: i64,
}

/// Refusal used when several insurance payment plans fit and the window hasn't asked which one yet.
pub const INS_PAY_PLAN_PICK: &str = "Choose the insurance payment plan first.";

/// A row of FormPayPlanSelect: the plan and its cells (date, patient, category, total cost, balance, due now, active).
#[derive(Clone, Debug, Default)]
pub struct InsPayPlanRow {
    pub pay_plan_num: i64,
    pub cells: Vec<String>,
}

impl ClaimView {
    /// The Pay Tracking cell of a claim line (24.3's Defs.GetDef name, blank for none).
    pub fn pay_tracking_name(&self, def_num: i64) -> String {
        match &self.pay_tracking {
            Some(defs) if def_num != 0 => defs.iter().find(|d| d.def_num == def_num).map(|d| d.item_name.clone()).unwrap_or_default(),
            _ => String::new(),
        }
    }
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
    /// The Place of Service box (PlaceOfService).
    pub place_service: i64,
    pub note: String,
    pub claim_identifier: String,
    pub prior_auth: String,
    pub ref_num: String,
    pub med: ClaimMedFields,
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
    /// FormClaimEdit_Shown: the ClaimCreate (new) or ClaimOpen automation with the claim's procedures.
    pub fn claim_shown_automation(&mut self, v: &ClaimView) -> Result<()> {
        let t = if v.is_new { EnumAutomationTrigger::ClaimCreate } else { EnumAutomationTrigger::ClaimOpen };
        let obj = crate::automation::TriggerObj::ClaimProcs(v.claim_procs.iter().filter(|c| c.claim_num == v.claim.claim_num).cloned().collect());
        self.automation_trigger(t, None, v.claim.pat_num, 0, &obj)?;
        Ok(())
    }

    pub fn claim_open(&mut self, claim_num: i64, is_new: bool) -> Result<ClaimView> {
        self.require(EnumPermType::ClaimView)?;
        let Some(claim) = self.db.select_one::<Claim>(claim_num)? else { return fail("This claim has been deleted.") };
        let patient = self.db.select_one::<Patient>(claim.pat_num)?.unwrap_or_default();
        let claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (claim_num,))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? ORDER BY ProcDate", (claim.pat_num,))?;
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let all_provs: HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let plan = self.db.select_one::<InsPlan>(claim.plan_num)?.unwrap_or_default();
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
        let pay_tracking = if self.db.pref("ClaimEditShowPayTracking")?.as_deref() == Some("1") {
            Some(self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ClaimPaymentTracking.0,))?)
        } else {
            None
        };
        let cond_codes = self.db.select::<ClaimCondCodeLog>("WHERE ClaimNum = ?", (claim_num,))?.into_iter().next();
        let val_codes = self.db.select::<ClaimValCodeLog>("WHERE ClaimNum = ?", (claim_num,))?;
        let mut v = ClaimView { old: claim.clone(), claim, is_new, patient, claim_procs, procs, rows: vec![], carrier, providers, pay_tracking, ins_pay_plan_pick: None, cond_codes, val_codes };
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
            place_service: c.place_service.0,
            note: c.claim_note.clone(),
            claim_identifier: c.claim_identifier.clone(),
            prior_auth: c.prior_authorization_number.clone(),
            ref_num: c.ref_num_string.clone(),
            med: {
                let mut m = ClaimMedFields {
                    med_type: c.med_type.0,
                    uniform_bill_type: c.uniform_bill_type.clone(),
                    admission_type: c.admission_type_code.clone(),
                    admission_source: c.admission_source_code.clone(),
                    patient_status: c.patient_status_code.clone(),
                    date_illness: sd(c.date_illness_injury_preg),
                    date_illness_qualifier: c.date_illness_injury_preg_qualifier.0,
                    date_other: sd(c.date_other),
                    date_other_qualifier: c.date_other_qualifier as i64,
                    is_outside_lab: c.is_outside_lab,
                    ..Default::default()
                };
                if let Some(cc) = &v.cond_codes {
                    m.cond = [cc.code0.clone(), cc.code1.clone(), cc.code2.clone(), cc.code3.clone(), cc.code4.clone(), cc.code5.clone(), cc.code6.clone(), cc.code7.clone(), cc.code8.clone(), cc.code9.clone(), cc.code10.clone()];
                }
                // FillValCode: the value codes in the order they were read.
                for (i, vc) in v.val_codes.iter().take(12).enumerate() {
                    m.vals[i] = (vc.val_code.clone(), crate::x837::net_g(vc.val_amount));
                }
                m
            },
        }
    }

    /// Save (butSave_Click): ClaimIsValid, the status rules and questions, UpdateClaim, SaveCleanup.
    pub fn claim_save(&mut self, v: &mut ClaimView, f: &ClaimFields, answered: &[ClaimQuestion]) -> Result<ClaimSave> {
        self.claim_save_as(v, f, answered, false)
    }

    /// As `claim_save`; `payment_entered` after By Procedure in this window (24.3's _isPaymentEntered), so a received
    /// claim then offers its unsent secondary claims (`claim_secondaries_waiting`) and figures them again.
    pub fn claim_save_as(&mut self, v: &mut ClaimView, f: &ClaimFields, answered: &[ClaimQuestion], payment_entered: bool) -> Result<ClaimSave> {
        let parse = |t: &str| -> Result<Option<chrono::NaiveDate>> {
            if t.trim().is_empty() {
                return Ok(None);
            }
            crate::format::parse_short_date(t).map(Some).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))
        };
        let ds = parse(&f.date_service)?;
        let dsent = parse(&f.date_sent)?;
        let drec = parse(&f.date_received)?;
        let preauth = v.claim.claim_type == "PreAuth";
        if ds.is_none() && !preauth {
            return fail("Please enter a date of service");
        }
        if preauth && f.status == "R" && v.old.claim_status != "R" && !payment_entered {
            return fail("Claim Status can only be marked as 'Received' by using the 'By Procedure' button.");
        }
        if preauth {
            self.preauth_lines_back(v)?;
        }
        let sent_or_rec = f.status == "S" || f.status == "R";
        if sent_or_rec && dsent.is_none() {
            return fail("Please enter date sent.");
        }
        self.claim_acn_check(v.claim.plan_num, &f.note)?;
        if f.status == "I" && v.old.claim_status != "I" {
            return fail("Cannot change status to Hold for In Process.");
        }
        if v.old.claim_status == "I" && f.status != "I" {
            return fail("A Claim Status of 'Hold for In Process' cannot be changed here.");
        }
        let mut drec = drec;
        if f.status == "R" {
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
            if self.db.pref("ClaimFinalizeWarning")?.as_deref() == Some("1") && !preauth && !paid && !answered.contains(&ClaimQuestion::NotFinalized) {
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
        let c = self.claim_update_from_fields(v, f, ds, dsent, drec)?;
        let user = self.user.clone();
        let pat = v.patient.clone();
        // SaveCleanup.
        self.blue_book_sync(&[c.claim_num])?;
        let text = if v.is_new { format!("New claim created for {},{}", pat.l_name, pat.f_name) } else { format!("Claim saved for {},{}", pat.l_name, pat.f_name) };
        // PermissionClaimEdit: the claim's status when the window opened.
        let perm = if v.old.claim_status == "S" || v.old.claim_status == "R" { EnumPermType::ClaimSentEdit } else { EnumPermType::ClaimEdit };
        security_log::write_full(&mut self.db, &user, perm, pat.pat_num, &text, c.claim_num, stamp)?;
        // Claims.ReceiveAsNoPaymentIfNeeded, when the claim just became Sent.
        let _ = payment_entered;
        if v.old.claim_status != "S" && c.claim_status == "S" {
            if self.receive_as_no_payment_if_needed(c.claim_num)? {
                v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (c.claim_num,))?;
            }
        }
        v.claim = self.db.select_one::<Claim>(c.claim_num)?.unwrap_or(c);
        Ok(ClaimSave::Done)
    }

    /// UpdateClaim: the window's boxes into the claim (status, dates, providers, note, identifiers), its attachments
    /// cleared, the sent-or-received log entry, the claim's clinic on its lines.
    fn claim_update_from_fields(&mut self, v: &mut ClaimView, f: &ClaimFields, ds: Option<chrono::NaiveDate>, dsent: Option<chrono::NaiveDate>, drec: Option<chrono::NaiveDate>) -> Result<Claim> {
        let sent_or_rec = f.status == "S" || f.status == "R";
        let mut c = self.db.select_one::<Claim>(v.claim.claim_num)?.unwrap_or_else(|| v.claim.clone());
        let before = c.clone();
        c.date_service = ds.unwrap_or(cd_model::table::MIN_DATE);
        c.date_sent = dsent.unwrap_or(cd_model::table::MIN_DATE);
        c.claim_status = f.status.clone();
        if sent_or_rec && chrono::Datelike::year(&c.date_sent_orig) < 1880 {
            c.date_sent_orig = self.today();
        }
        c.date_received = drec.unwrap_or(cd_model::table::MIN_DATE);
        c.pat_relat = Relat(f.pat_relat);
        c.place_service = PlaceOfService(f.place_service);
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
        // The medical and institutional boxes (UpdateClaim's MedType, UB04 codes and the Misc dates).
        let m = &f.med;
        c.med_type = EnumClaimMedType(m.med_type);
        c.uniform_bill_type = m.uniform_bill_type.clone();
        c.admission_type_code = m.admission_type.clone();
        c.admission_source_code = m.admission_source.clone();
        c.patient_status_code = m.patient_status.clone();
        c.date_illness_injury_preg = crate::format::parse_short_date(&m.date_illness).unwrap_or(cd_model::table::MIN_DATE);
        c.date_illness_injury_preg_qualifier = DateIllnessInjuryPregQualifier(m.date_illness_qualifier);
        c.date_other = crate::format::parse_short_date(&m.date_other).unwrap_or(cd_model::table::MIN_DATE);
        c.date_other_qualifier = m.date_other_qualifier as i32;
        c.is_outside_lab = m.is_outside_lab;
        self.db.update(&c, &before)?;
        // ClaimEdit.UpdateClaim: ClaimValCodeLogs.UpdateList (GetValCodes per box: an existing log is updated, a box with
        // a code or a positive amount past the end of the list is added), then the condition codes.
        let pin = |t: &str| t.trim().parse::<f64>().unwrap_or(0.0);
        let mut vals = v.val_codes.clone();
        for (i, (code, amt)) in m.vals.iter().enumerate() {
            if i < vals.len() {
                vals[i].val_code = code.clone();
                vals[i].val_amount = pin(amt);
            } else if pin(amt) > 0.0 || !code.is_empty() {
                vals.push(ClaimValCodeLog { claim_num: c.claim_num, val_code: code.clone(), val_amount: pin(amt), ..Default::default() });
            }
        }
        for vc in vals.iter_mut() {
            if vc.claim_val_code_log_num == 0 {
                self.db.insert(vc)?;
            } else if let Some(old) = self.db.select_one::<ClaimValCodeLog>(vc.claim_val_code_log_num)? {
                self.db.update(vc, &old)?;
            }
        }
        v.val_codes = vals;
        if v.cond_codes.is_some() || m.cond.iter().any(|x| !x.is_empty()) {
            let mut cc = v.cond_codes.clone().unwrap_or(ClaimCondCodeLog { claim_num: c.claim_num, ..Default::default() });
            let k = &m.cond;
            cc.code0 = k[0].clone(); cc.code1 = k[1].clone(); cc.code2 = k[2].clone(); cc.code3 = k[3].clone(); cc.code4 = k[4].clone(); cc.code5 = k[5].clone();
            cc.code6 = k[6].clone(); cc.code7 = k[7].clone(); cc.code8 = k[8].clone(); cc.code9 = k[9].clone(); cc.code10 = k[10].clone();
            if cc.claim_cond_code_log_num == 0 {
                self.db.insert(&mut cc)?;
            } else if let Some(old) = self.db.select_one::<ClaimCondCodeLog>(cc.claim_cond_code_log_num)? {
                self.db.update(&cc, &old)?;
            }
            v.cond_codes = Some(cc);
        }
        self.db.execute("DELETE FROM claimattach WHERE ClaimNum = ?", (c.claim_num,))?;
        // ClaimEdit.UpdateClaim: the procedures take the claim's place of service (Procedures.Update, changed columns).
        for cp in &v.claim_procs {
            if cp.proc_num == 0 {
                continue;
            }
            if let Some(p) = self.db.select_one::<Procedure>(cp.proc_num)? {
                if p.place_service != c.place_service {
                    let mut n = p.clone();
                    n.place_service = c.place_service;
                    self.db.update(&n, &p)?;
                }
            }
        }
        let user = self.user.clone();
        let pat = v.patient.clone();
        if sent_or_rec {
            let text = format!("{}, Date of service: {}", crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i), crate::format::short_date_raw(c.date_service));
            // PermissionClaimEdit: the claim's status when the window opened.
            let perm = if v.old.claim_status == "S" || v.old.claim_status == "R" { EnumPermType::ClaimSentEdit } else { EnumPermType::ClaimEdit };
            security_log::write(&mut self.db, &user, perm, c.pat_num, &text, 0)?;
        }
        if v.claim_procs.iter().any(|x| x.clinic_num != c.clinic_num) {
            self.db.execute("UPDATE claimproc SET ClinicNum = ? WHERE ClaimNum = ?", (c.clinic_num, c.claim_num))?;
        }
        Ok(c)
    }

    /// The Claim Edit window's Print up to printing (ButPrint_Click): ClaimIsValid, then UpdateClaim with the date sent
    /// (today when blank). Gives the claim's SecDateTEdit before the update, for the log entries after printing.
    pub fn claim_print_save(&mut self, v: &mut ClaimView, f: &mut ClaimFields, fill_date_sent: bool) -> Result<chrono::NaiveDateTime> {
        let parse = |t: &str| -> Result<Option<chrono::NaiveDate>> {
            if t.trim().is_empty() {
                return Ok(None);
            }
            crate::format::parse_short_date(t).map(Some).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))
        };
        parse(&f.date_service)?;
        parse(&f.date_sent)?;
        parse(&f.date_received)?;
        if fill_date_sent && f.date_sent.trim().is_empty() {
            f.date_sent = crate::format::short_date_raw(self.today());
        }
        let ds = parse(&f.date_service)?;
        if (f.status == "S" || f.status == "R") && f.date_sent.trim().is_empty() {
            return fail("Please enter date sent.");
        }
        let dsent = parse(&f.date_sent)?;
        let drec = parse(&f.date_received)?;
        let preauth = v.claim.claim_type == "PreAuth";
        if ds.is_none() && !preauth {
            return fail("Please enter a date of service");
        }
        if preauth {
            self.preauth_lines_back(v)?;
        }
        self.claim_acn_check(v.claim.plan_num, &f.note)?;
        let stamp = v.claim.sec_date_t_edit;
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
        let c = self.claim_update_from_fields(v, f, ds, dsent, drec)?;
        v.claim = c;
        Ok(stamp)
    }

    /// Whether the Claim Edit window opened read-only for this sent or received claim (24.3's _isNotAuthorized): the
    /// user may not edit sent claims (preauthorizations) dated as this one was sent.
    pub fn claim_sent_edit_refused(&mut self, v: &ClaimView) -> bool {
        if v.is_new || !(v.old.claim_status == "S" || v.old.claim_status == "R") {
            return false;
        }
        let perm = if v.old.claim_type == "PreAuth" { EnumPermType::PreAuthSentEdit } else { EnumPermType::ClaimSentEdit };
        self.require_for_date(perm, v.old.date_sent).is_err()
    }

    /// SaveCleanup after the Claim Edit window printed: "Claim saved for" (or "New claim created for") with the claim's
    /// SecDateTEdit from before the window saved it, and the claim received as no payment when it now needs that.
    pub fn claim_print_cleanup(&mut self, v: &mut ClaimView, stamp: chrono::NaiveDateTime) -> Result<()> {
        let user = self.user.clone();
        let pat = v.patient.clone();
        let text = if v.is_new { format!("New claim created for {},{}", pat.l_name, pat.f_name) } else { format!("Claim saved for {},{}", pat.l_name, pat.f_name) };
        let c = self.db.select_one::<Claim>(v.claim.claim_num)?.unwrap_or_else(|| v.claim.clone());
        self.blue_book_sync(&[c.claim_num])?;
        let perm = if v.old.claim_status == "S" || v.old.claim_status == "R" { EnumPermType::ClaimSentEdit } else { EnumPermType::ClaimEdit };
        security_log::write_full(&mut self.db, &user, perm, pat.pat_num, &text, c.claim_num, stamp)?;
        if v.old.claim_status != "S" && c.claim_status == "S" {
            self.receive_as_no_payment_if_needed(c.claim_num)?;
        }
        v.claim = self.db.select_one::<Claim>(c.claim_num)?.unwrap_or(c);
        Ok(())
    }

    /// Whether the claim is attached to an ERA (Etrans835Attaches.GetForClaimNums), for Delete's question.
    pub fn claim_era_attached(&mut self, claim_num: i64) -> Result<bool> {
        Ok(!self.db.select::<Etrans835Attach>("WHERE ClaimNum = ?", (claim_num,))?.is_empty())
    }

    /// Delete (butDelete_Click), for a claim that is not new.
    pub fn claim_delete(&mut self, v: &mut ClaimView, f: &ClaimFields) -> Result<()> {
        if f.date_service.trim().is_empty() && v.claim.claim_type != "PreAuth" {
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
        // The claim's ERA attachments go with it (Claims.Delete); the question said so.
        let attaches: Vec<i64> = self.db.select::<Etrans835Attach>("WHERE ClaimNum = ?", (v.claim.claim_num,))?.iter().map(|a| a.etrans835_attach_num).collect();
        self.delete_claim_helper(v.claim.claim_num)?;
        if !attaches.is_empty() {
            let list = attaches.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM etrans835attach WHERE Etrans835AttachNum IN ({list})"), ())?;
        }
        let pat = v.patient.clone();
        let text = format!(
            "{}, Date Entry: {}, Date of Service: {}",
            crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
            crate::format::short_date_raw(v.claim.sec_date_entry),
            crate::format::short_date_raw(v.claim.date_service)
        );
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, EnumPermType::ClaimDelete, v.claim.pat_num, &text, v.claim.claim_num, stamp)?;
        // SaveCleanup while deleting.
        self.blue_book_delete_claims(&[v.claim.claim_num])
    }

    /// Cancel on a new claim (FormClosing): it is deleted again, with 24.3's entry and its snapshots.
    pub fn claim_cancel_new(&mut self, v: &ClaimView) -> Result<()> {
        if !v.is_new {
            // FormClosing for a claim that isn't new: its blue book rows are brought up to date.
            return self.blue_book_sync(&[v.claim.claim_num]);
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
        self.blue_book_delete_claims(&[v.claim.claim_num])?;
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
        // ClaimCrud.ClearFkey.
        self.db.execute("UPDATE securitylog SET FKey=0 WHERE FKey=? AND PermType IN (95)", (claim_num,))?;
        self.db.execute("DELETE FROM claim WHERE ClaimNum = ?", (claim_num,))?;
        Ok(())
    }

    fn ordinal_of_sub(data: &InsData, sub: i64) -> i64 {
        data.pat_plans.iter().find(|p| p.ins_sub_num == sub).map_or(0, |p| p.ordinal as i64)
    }

    /// ClaimProcs.GetPaidOtherInsTotal.
    pub(crate) fn paid_other_ins_total(&mut self, cp: &ClaimProc, data: &InsData) -> Result<f64> {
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
    pub(crate) fn write_off_other_ins(&mut self, cp: &ClaimProc, data: &InsData) -> Result<f64> {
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
    pub(crate) fn receive_as_no_payment_if_needed(&mut self, claim_num: i64) -> Result<bool> {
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
        self.recalc_secondaries_from(&[claim_num])
    }

    /// Claims.CalculateAndUpdateSecondariesFromPrimaries for several primary claims at once (Zero Claims).
    pub(crate) fn recalc_secondaries_from(&mut self, claim_nums: &[i64]) -> Result<()> {
        if claim_nums.is_empty() {
            return Ok(());
        }
        let in_list = claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let cps = self.db.select::<ClaimProc>(&format!("WHERE ClaimNum IN ({in_list})"), ())?;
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

/// One line of the insurance payment window (FormClaimPayTotal) as the user fills it.
#[derive(Clone, Debug, Default)]
pub struct PayLine {
    pub cp: ClaimProc,
    pub old: ClaimProc,
    pub fee_total: f64,
    pub code: String,
    pub tooth: String,
    pub descript: String,
    /// What the boxes hold.
    pub ded: String,
    pub allowed: String,
    pub ins_pay: String,
    pub write_off: String,
    pub remarks: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaySave {
    /// Saved; whether some lines are still not received (24.3 asks to mark them all).
    Done { not_all_received: bool },
    /// "Remaining amount is negative for the following procedures ... Continue?" (OK/Cancel).
    AskCredits(String),
    /// FeeL.SaveAllowedFeesFromClaimPayment's "Save the allowed amounts to the allowed fee schedule?" (Yes/No).
    AskAllowed(String),
}

impl Session {
    /// By Procedure (butPayProc_Click): the lines to receive, each set received with its estimate as the payment.
    pub fn claim_pay_by_proc(&mut self, v: &ClaimView, selected: &[usize]) -> Result<Vec<PayLine>> {
        if v.claim.claim_type != "PreAuth" {
            self.require(EnumPermType::InsPayCreate)?;
        }
        if v.claim.claim_status == "I" {
            return fail("Cannot receive a claim with a status of 'Hold for In Process'.");
        }
        let cps = &v.claim_procs;
        let mut sel: Vec<usize> = selected.to_vec();
        if sel.is_empty() {
            sel = (0..cps.len()).filter(|i| cps[*i].status == ClaimProcStatus::NotReceived && cps[*i].proc_num > 0).collect();
        }
        if sel.is_empty() {
            sel = (0..cps.len()).filter(|i| cps[*i].claim_payment_num == 0 && cps[*i].proc_num > 0).collect();
        }
        sel.retain(|i| !cps[*i].is_overpay);
        if sel.is_empty() {
            return fail("All procedures in the list have already been paid.");
        }
        if sel.iter().any(|i| cps[*i].proc_num == 0) {
            return fail("You can only select procedures.");
        }
        if sel.iter().any(|i| cps[*i].claim_payment_num != 0) {
            return fail("Procedures that are attached to checks cannot be included.");
        }
        if sel.iter().any(|i| matches!(cps[*i].status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete)) {
            return fail("Procedures that are already received cannot be included.");
        }
        // OrthoInsPayConsolidated: payments for ortho auto procedures belong on the banding claim; 24.3 offers to open
        // that claim's window and then zeroes these lines.
        if self.consolidate_ortho(v.claim.plan_num)? {
            let auto = self.ortho_auto_code(v.claim.plan_num)?;
            for i in &sel {
                if self.db.select_one::<Procedure>(cps[*i].proc_num)?.is_some_and(|p| p.code_num == auto) {
                    return not_built("Receiving an ortho auto procedure with consolidated ortho insurance payments");
                }
            }
        }
        let now = self.db.now()?;
        let today = self.today();
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let mut out = vec![];
        for (k, i) in sel.iter().enumerate() {
            let old = cps[*i].clone();
            let mut c = old.clone();
            if v.claim.claim_type == "PreAuth" {
                c.status = ClaimProcStatus::Preauth;
            } else if v.claim.claim_type != "Cap" {
                c.status = ClaimProcStatus::Received;
                c.date_entry = now.date();
                c.ins_pay_amt = c.ins_pay_est;
                c.pay_plan_num = 0;
                if k == 0 {
                    c.pay_plan_num = self.ins_pay_plan_for(c.pat_num, c.plan_num, c.ins_sub_num, c.claim_num, v.ins_pay_plan_pick)?;
                } else {
                    c.pay_plan_num = out.first().map_or(0, |l: &PayLine| l.cp.pay_plan_num);
                }
            }
            c.date_cp = today;
            let p = v.procs.iter().find(|p| p.proc_num == c.proc_num).cloned().unwrap_or_default();
            let code = codes.get(&p.code_num).cloned().unwrap_or_default();
            out.push(PayLine {
                ded: format!("{:.2}", c.ded_applied),
                allowed: if c.allowed_override == -1.0 { String::new() } else { format!("{:.2}", c.allowed_override) },
                ins_pay: format!("{:.2}", if v.claim.claim_type == "PreAuth" { c.ins_pay_est } else { c.ins_pay_amt }),
                write_off: format!("{:.2}", c.write_off),
                remarks: c.remarks.clone(),
                fee_total: if v.claim.claim_type == "PreAuth" { c.fee_billed } else { p.proc_fee * (p.base_units + p.unit_qty).max(1) as f64 },
                code: code.proc_code.clone(),
                tooth: p.tooth_num.clone(),
                descript: code.descript.clone(),
                old: c.clone(),
                cp: c,
            });
            let _ = old;
        }
        Ok(out)
    }

    /// Which By Total 24.3 runs: true for the amount spread over the lines (ClaimPayByTotalSplitsAuto, no
    /// capitation lines), false for one total payment line (PayAsTotal).
    pub fn claim_pay_total_splits(&mut self, v: &ClaimView) -> Result<bool> {
        let has_cap = v.claim_procs.iter().any(|c| c.status == ClaimProcStatus::CapClaim);
        Ok(self.db.pref("ClaimPayByTotalSplitsAuto")?.as_deref() == Some("1") && !has_cap)
    }

    /// PayAsTotal's start: butPayTotal_Click's checks, then the total payment line (ProcNum 0) inserted with the
    /// deductibles and estimates of the lines not received, for the edit window (FormClaimProc) that opens next.
    pub fn claim_pay_as_total_start(&mut self, v: &ClaimView) -> Result<ClaimProc> {
        self.require(EnumPermType::InsPayCreate)?;
        if v.claim.claim_type == "PreAuth" {
            return fail("PreAuthorizations can only be entered by procedure.");
        }
        if v.claim.claim_status == "I" {
            return fail("Cannot receive a claim with a status of 'Hold for In Process'.");
        }
        // OrthoInsPayConsolidated (Carriers.DoConsolidateOrthoPayments): no payments on a claim of only ortho auto procedures.
        if self.consolidate_ortho(v.claim.plan_num)? && self.claim_all_ortho_auto(v)? {
            return fail("You may not attach payments to this claim. Please attach this payment to the claim with the original banding procedure.");
        }
        let mut ded = 0.0;
        let mut pay = 0.0;
        for c in v.claim_procs.iter().filter(|c| c.status == ClaimProcStatus::NotReceived && !c.is_overpay && c.proc_num != 0) {
            ded += c.ded_applied;
            pay += c.ins_pay_est;
        }
        let now = self.db.now()?;
        let mut c = ClaimProc {
            claim_num: v.claim.claim_num,
            pat_num: v.claim.pat_num,
            prov_num: v.claim.prov_treat,
            ded_applied: ded,
            status: ClaimProcStatus::Received,
            ins_pay_amt: pay,
            plan_num: v.claim.plan_num,
            ins_sub_num: v.claim.ins_sub_num,
            date_cp: self.today(),
            proc_date: v.claim.date_service,
            date_entry: now.date(),
            clinic_num: v.claim.clinic_num,
            sec_date_entry: v.claim.sec_date_entry,
            ..Default::default()
        };
        c.pay_plan_num = self.ins_pay_plan_for(c.pat_num, c.plan_num, c.ins_sub_num, c.claim_num, v.ins_pay_plan_pick)?;
        self.cp_insert(&mut c)?;
        Ok(self.db.select_one::<ClaimProc>(c.claim_proc_num)?.unwrap_or(c))
    }

    /// FormClaimProc's Cancel on the new total payment line: it is deleted again.
    pub fn claim_pay_as_total_cancel(&mut self, c: &ClaimProc) -> Result<()> {
        self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (c.claim_proc_num,))?;
        Ok(())
    }

    /// FormClaimProc's Save for the total payment line, then the rest of PayAsTotal: the lines not received are
    /// marked received (deductibles folded into their estimates).
    pub fn claim_pay_as_total_save(&mut self, v: &mut ClaimView, line: &ClaimProc, e: &TotalLineEdit) -> Result<()> {
        let num = |t: &str| -> Option<f64> { if t.trim().is_empty() { Some(0.0) } else { t.trim().parse().ok() } };
        let (Some(ded), Some(pay), Some(wo)) = (num(&e.ded), num(&e.ins_pay), num(&e.write_off)) else { return fail("Please fix data entry errors first.") };
        let Some(date_cp) = crate::format::parse_short_date(&e.date_cp) else { return fail("Please fix data entry errors first.") };
        let future = self.db.pref("FutureTransDatesAllowed")?.as_deref() == Some("1") || self.db.pref("AllowFutureInsPayments")?.as_deref() == Some("1");
        if date_cp > self.today() && !future {
            return fail("Payment date cannot be for the future.");
        }
        let old = self.db.select_one::<ClaimProc>(line.claim_proc_num)?.unwrap_or_else(|| line.clone());
        let mut c = old.clone();
        c.ded_applied = ded;
        c.ins_pay_amt = pay;
        c.write_off = wo;
        if c.write_off < 0.0 && c.status != ClaimProcStatus::Supplemental {
            return fail("Only supplemental payments may have a negative write-off amount.");
        }
        let others: f64 = self
            .db
            .select::<ClaimProc>("WHERE ClaimNum = ? AND ProcNum = 0 AND Status IN (?, ?)", (c.claim_num, ClaimProcStatus::Received.0, ClaimProcStatus::Supplemental.0))?
            .iter()
            .filter(|x| x.claim_proc_num != c.claim_proc_num)
            .map(|x| x.write_off)
            .sum();
        if others + c.write_off < 0.0 {
            return fail(format!("The current write-off value will cause the procedure's total write-off to be negative.  Please change it to at least {} to continue.", c.write_off - (others + c.write_off)));
        }
        self.require_dated(EnumPermType::InsPayEdit, date_cp, 0, -1.0)?;
        if e.prov != 0 {
            c.prov_num = e.prov;
        }
        c.date_cp = date_cp;
        c.remarks = e.remarks.clone();
        c.claim_payment_tracking = e.tracking;
        self.cp_update(&mut c, &old, true)?;
        if c != old {
            self.db.execute("DELETE FROM claimproc WHERE ClaimNum = ? AND IsTransfer != 0", (c.claim_num,))?;
        }
        let user = self.user.clone();
        let plan_text = self.ins_plan_descript(c.plan_num, c.ins_sub_num, c.pat_num)?;
        if c.prov_num != old.prov_num {
            let abbr = |n: i64, s: &mut Session| s.db.select_one::<Provider>(n).ok().flatten().map(|p| p.abbr).unwrap_or_default();
            let text = format!("Total Payment for {plan_text}. Provider changed from {} to {}", abbr(old.prov_num, self), abbr(c.prov_num, self));
            security_log::write(&mut self.db, &user, EnumPermType::ClaimProcClaimAttachedProvEdit, c.pat_num, &text, 0)?;
        }
        // MakeAuditTrailEntries (no procedure on a total line; called from the claim window).
        let mut wo_log = String::new();
        if old.write_off != c.write_off {
            wo_log += &format!("Write-off amount changed from {} to {}. ", crate::format::currency(old.write_off), crate::format::currency(c.write_off));
        }
        if !wo_log.is_empty() {
            security_log::write(&mut self.db, &user, EnumPermType::InsWriteOffEdit, c.pat_num, &wo_log, 0)?;
        }
        let mut pay_log = String::new();
        if old.ins_pay_amt != c.ins_pay_amt {
            pay_log += &format!("Insurance payment amount changed from {} to {}. ", crate::format::currency(old.ins_pay_amt), crate::format::currency(c.ins_pay_amt));
        }
        if old.ins_pay_est != c.ins_pay_est {
            pay_log += &format!("Insurance payment estimate amount changed from {} to {}. ", crate::format::currency(old.ins_pay_est), crate::format::currency(c.ins_pay_est));
        }
        let text = if pay_log.is_empty() { format!("Insurance payment amount {}. Insurance estimate amount {}. ", crate::format::currency(c.ins_pay_amt), crate::format::currency(c.ins_pay_est)) } else { pay_log };
        security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, c.pat_num, &text, 0)?;
        // PayAsTotal's end: the lines not received become received.
        let now = self.db.now()?;
        for cp in v.claim_procs.clone().iter().filter(|x| x.status == ClaimProcStatus::NotReceived && !x.is_overpay) {
            let o = self.db.select_one::<ClaimProc>(cp.claim_proc_num)?.unwrap_or_else(|| cp.clone());
            let mut n = cp.clone();
            n.status = ClaimProcStatus::Received;
            if n.ded_applied > 0.0 {
                n.ins_pay_est += n.ded_applied;
                n.ded_applied = 0.0;
            }
            n.date_entry = now.date();
            self.cp_update(&mut n, &o, false)?;
        }
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
        self.refresh_claim_rows(v)
    }

    /// By Total (butPayTotal_Click with ClaimPayByTotalSplitsAuto): the amount typed is spread over the lines
    /// expecting payment (ClaimProcs.ApplyAsTotalPayment), then the same payment window as By Procedure.
    pub fn claim_pay_by_total(&mut self, v: &ClaimView, amount: &str) -> Result<Vec<PayLine>> {
        self.require(EnumPermType::InsPayCreate)?;
        if v.claim.claim_type == "PreAuth" {
            return fail("PreAuthorizations can only be entered by procedure.");
        }
        if v.claim.claim_status == "I" {
            return fail("Cannot receive a claim with a status of 'Hold for In Process'.");
        }
        // OrthoInsPayConsolidated (Carriers.DoConsolidateOrthoPayments): no payments on a claim of only ortho auto procedures.
        if self.consolidate_ortho(v.claim.plan_num)? && self.claim_all_ortho_auto(v)? {
            return fail("You may not attach payments to this claim. Please attach this payment to the claim with the original banding procedure.");
        }
        let cps = &v.claim_procs;
        if !self.claim_pay_total_splits(v)? {
            return fail("Use the total payment line for this claim (ClaimPayByTotalSplitsAuto is off or the claim has capitation lines).");
        }
        if cps.iter().any(|c| c.status == ClaimProcStatus::Received) {
            return fail("As Total payments cannot be made on received claims. Use Supplemental payments instead.");
        }
        let total: f64 = if amount.trim().is_empty() { 0.0 } else { amount.trim().parse().map_err(|_| crate::Error("Please fix data entry errors first.".into()))? };
        if total < 0.0 {
            return fail("Please enter a value greater than or equal to 0.");
        }
        let today = self.today();
        let mut arr: Vec<ClaimProc> = cps.iter().filter(|c| matches!(c.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Supplemental)).cloned().collect();
        let plan_for_all = if arr.is_empty() { 0 } else { self.ins_pay_plan_for(v.claim.pat_num, v.claim.plan_num, v.claim.ins_sub_num, v.claim.claim_num, v.ins_pay_plan_pick)? };
        for c in arr.iter_mut() {
            c.pay_plan_num = plan_for_all;
            c.date_cp = today;
        }
        if arr.is_empty() {
            return fail("There are no procedures to be paid on this claim.");
        }
        let olds = arr.clone();
        let procs = self.db.select::<Procedure>("WHERE PatNum = ?", (v.claim.pat_num,))?;
        apply_as_total_payment(&mut arr, total, &procs);
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let mut out = vec![];
        for (c, old) in arr.into_iter().zip(olds) {
            let p = procs.iter().find(|p| p.proc_num == c.proc_num).cloned().unwrap_or_default();
            let code = codes.get(&p.code_num).cloned().unwrap_or_default();
            out.push(PayLine {
                ded: format!("{:.2}", c.ded_applied),
                allowed: if c.allowed_override == -1.0 { String::new() } else { format!("{:.2}", c.allowed_override) },
                ins_pay: format!("{:.2}", c.ins_pay_amt),
                write_off: format!("{:.2}", c.write_off),
                remarks: c.remarks.clone(),
                fee_total: p.proc_fee * (p.base_units + p.unit_qty).max(1) as f64,
                code: code.proc_code.clone(),
                tooth: p.tooth_num.clone(),
                descript: code.descript.clone(),
                old,
                cp: c,
            });
        }
        Ok(out)
    }

    /// Supplemental (MakeSuppPayment): a new supplemental line inserted for each selected received procedure
    /// (ClaimProcs.CreateSuppClaimProcs), then the payment window. Cancel deletes them (claim_pay_supp_cancel).
    pub fn claim_pay_supp(&mut self, v: &ClaimView, selected: &[usize]) -> Result<Vec<PayLine>> {
        // OrthoInsPayConsolidated (Carriers.DoConsolidateOrthoPayments): no payments on a claim of only ortho auto procedures.
        if self.consolidate_ortho(v.claim.plan_num)? && self.claim_all_ortho_auto(v)? {
            return fail("You may not attach supplemental payments to this claim. Please attach this payment to the claim with the original banding procedure.");
        }
        self.require(EnumPermType::InsPayCreate)?;
        if selected.is_empty() {
            return fail("This is only for additional payments on procedures already marked received.  Please highlight procedures first.");
        }
        let cps = &v.claim_procs;
        if selected.iter().any(|i| cps[*i].status != ClaimProcStatus::Received) {
            return fail("All selected procedures must be status received.");
        }
        if selected.iter().any(|i| cps[*i].proc_num == 0) {
            return fail("Select the procedures that you want to enter a supplemental payment for.  If you want to make a supplemental payment on a payment previously entered as total, click 'As Total' again.");
        }
        let today = self.today();
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let mut out = vec![];
        for i in selected {
            let mut c = cps[*i].clone();
            c.fee_billed = 0.0;
            if c.pay_plan_num != 0 {
                let closed = self.db.select_one::<PayPlan>(c.pay_plan_num)?.is_some_and(|p| p.is_closed);
                if closed {
                    c.pay_plan_num = 0;
                }
            }
            c.claim_payment_num = 0;
            c.ded_applied = 0.0;
            c.ins_pay_amt = 0.0;
            c.ins_pay_est = 0.0;
            c.remarks = String::new();
            c.status = ClaimProcStatus::Supplemental;
            c.write_off = 0.0;
            c.date_cp = today;
            c.date_entry = today;
            c.date_ins_finalized = cd_model::table::MIN_DATE;
            self.cp_insert(&mut c)?;
            let p = v.procs.iter().find(|p| p.proc_num == c.proc_num).cloned().unwrap_or_default();
            let code = codes.get(&p.code_num).cloned().unwrap_or_default();
            out.push(PayLine {
                ded: format!("{:.2}", c.ded_applied),
                allowed: if c.allowed_override == -1.0 { String::new() } else { format!("{:.2}", c.allowed_override) },
                ins_pay: format!("{:.2}", c.ins_pay_amt),
                write_off: format!("{:.2}", c.write_off),
                remarks: String::new(),
                fee_total: p.proc_fee * (p.base_units + p.unit_qty).max(1) as f64,
                code: code.proc_code.clone(),
                tooth: p.tooth_num.clone(),
                descript: code.descript.clone(),
                old: c.clone(),
                cp: c,
            });
        }
        Ok(out)
    }

    /// Cancel in the supplemental payment window: its new lines are deleted.
    pub fn claim_pay_supp_cancel(&mut self, v: &mut ClaimView, lines: &[PayLine]) -> Result<()> {
        for l in lines {
            self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (l.cp.claim_proc_num,))?;
        }
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
        self.refresh_claim_rows(v)
    }

    /// By Procedure on a preauthorization (FormClaimPayPreAuth's Save): each line's estimate and remarks saved, and
    /// the estimate carried to the procedure's estimate for this plan (ClaimProcs.SetInsEstTotalOverride).
    /// PayLine.ins_pay holds the estimate here.
    pub fn claim_pay_preauth_save(&mut self, v: &mut ClaimView, lines: &mut [PayLine]) -> Result<()> {
        for l in lines.iter() {
            if !l.ins_pay.trim().is_empty() && l.ins_pay.trim().parse::<f64>().is_err() {
                return fail(format!("Amount not valid: {}", l.ins_pay));
            }
        }
        let all = self.db.select::<ClaimProc>("WHERE PatNum = ?", (v.claim.pat_num,))?;
        for l in lines.iter_mut() {
            l.cp.ins_pay_est = l.ins_pay.trim().parse().unwrap_or(0.0);
            l.cp.remarks = l.remarks.clone();
            let db_old = self.db.select_one::<ClaimProc>(l.cp.claim_proc_num)?.unwrap_or_else(|| l.old.clone());
            self.cp_update(&mut l.cp, &db_old, false)?;
            for e in all.iter().filter(|c| c.proc_num == l.cp.proc_num && c.plan_num == l.cp.plan_num && c.ins_sub_num == l.cp.ins_sub_num && c.status == ClaimProcStatus::Estimate) {
                let mut n = self.db.select_one::<ClaimProc>(e.claim_proc_num)?.unwrap_or_else(|| e.clone());
                let o = n.clone();
                n.ins_est_total_override = l.cp.ins_pay_est;
                self.cp_update(&mut n, &o, false)?;
            }
        }
        self.db.execute("DELETE FROM claimproc WHERE ClaimNum = ? AND IsTransfer != 0", (v.claim.claim_num,))?;
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
        self.refresh_claim_rows(v)
    }

    /// PayPlans.GetValidInsPayPlans: the patient's insurance payment plans for this plan and subscriber not yet paid
    /// in full, with no lines from other claims. One is used without asking; 24.3 asks when there are several.
    fn ins_pay_plan_for(&mut self, pat_num: i64, plan_num: i64, ins_sub_num: i64, claim_num: i64, pick: Option<i64>) -> Result<i64> {
        let nums = self.valid_ins_pay_plans(pat_num, plan_num, ins_sub_num, claim_num)?;
        match nums.len() {
            0 => Ok(0),
            1 => Ok(nums[0]),
            // FormPayPlanSelect: the plan chosen, or none on Cancel.
            _ => match pick {
                Some(n) if n == 0 || nums.contains(&n) => Ok(n),
                _ => fail(INS_PAY_PLAN_PICK),
            },
        }
    }

    /// How many insurance payment plans fit this claim (PayPlans.GetValidInsPayPlans).
    pub fn claim_ins_pay_plan_count(&mut self, v: &ClaimView) -> Result<usize> {
        Ok(self.valid_ins_pay_plans(v.claim.pat_num, v.claim.plan_num, v.claim.ins_sub_num, v.claim.claim_num)?.len())
    }

    /// The plans FormPayPlanSelect lists for this claim (several valid insurance payment plans), else empty.
    pub fn claim_ins_pay_plans(&mut self, v: &ClaimView) -> Result<Vec<InsPayPlanRow>> {
        self.ins_pay_plan_rows(v.claim.pat_num, v.claim.plan_num, v.claim.ins_sub_num, v.claim.claim_num)
    }

    /// FormPayPlanSelect's rows for a claim's plan and subscriber (several valid insurance payment plans), else empty.
    pub(crate) fn ins_pay_plan_rows(&mut self, pat_num: i64, plan_num: i64, ins_sub_num: i64, claim_num: i64) -> Result<Vec<InsPayPlanRow>> {
        let nums = self.valid_ins_pay_plans(pat_num, plan_num, ins_sub_num, claim_num)?;
        if nums.len() < 2 {
            return Ok(vec![]);
        }
        let today = self.today();
        let mut out = vec![];
        for n in nums {
            let Some(pp) = self.db.select_one::<PayPlan>(n)? else { continue };
            let pat = self.db.select_one::<Patient>(pp.pat_num)?.unwrap_or_default();
            // GetValidInsPayPlans fills only some columns: the category and IsClosed read as unset (None, active).
            let cat = "None".to_string();
            let charges = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (n,))?;
            let splits: f64 = self.db.select::<PaySplit>("WHERE PayPlanNum = ?", (n,))?.iter().map(|x| x.split_amt).sum();
            let debit = |c: &&PayPlanCharge| c.charge_type == PayPlanChargeType::Debit;
            let total: f64 = charges.iter().filter(debit).map(|c| c.principal + c.interest).sum();
            let balance: f64 = charges.iter().filter(debit).map(|c| c.principal + if c.charge_date <= today { c.interest } else { 0.0 }).sum::<f64>() - splits;
            let due: f64 = charges.iter().filter(debit).filter(|c| c.charge_date <= today).map(|c| c.principal + c.interest).sum::<f64>() - splits;
            out.push(InsPayPlanRow {
                pay_plan_num: n,
                cells: vec![
                    crate::format::short_date_raw(pp.pay_plan_date),
                    format!("{}, {}", pat.l_name, pat.f_name),
                    cat,
                    format!("{total:.2}"),
                    format!("{balance:.2}"),
                    format!("{due:.2}"),
                    "X".into(),
                ],
            });
        }
        Ok(out)
    }

    pub(crate) fn valid_ins_pay_plans(&mut self, pat_num: i64, plan_num: i64, ins_sub_num: i64, claim_num: i64) -> Result<Vec<i64>> {
        let mut sql = String::from(
            "SELECT payplan.PayPlanNum,payplan.CompletedAmt,MAX(claimproc.ClaimNum) ClaimNum FROM payplan LEFT JOIN claimproc ON claimproc.PayPlanNum=payplan.PayPlanNum \
             WHERE payplan.PatNum = ? AND payplan.PlanNum = ? AND payplan.InsSubNum = ?",
        );
        if claim_num > 0 {
            sql += &format!(" AND (claimproc.ClaimNum IS NULL OR claimproc.ClaimNum={claim_num})");
        }
        sql += " GROUP BY payplan.PayPlanNum HAVING payplan.CompletedAmt>SUM(COALESCE(claimproc.InsPayAmt,0))";
        if claim_num == 0 {
            sql += " AND (MAX(claimproc.ClaimNum) IS NULL OR MAX(claimproc.ClaimNum)=0)";
        }
        sql += " ORDER BY payplan.PayPlanDate";
        let rows = self.db.rows(&sql, (pat_num, plan_num, ins_sub_num))?;
        // A plan that already holds lines of this claim is the only one returned.
        if claim_num > 0 {
            if let Some(r) = rows.iter().find(|r| r[2].as_i64() == claim_num) {
                return Ok(vec![r[0].as_i64()]);
            }
        }
        Ok(rows.iter().map(|r| r[0].as_i64()).collect())
    }

    /// FeeL.SaveAllowedFeesFromClaimPayment after Yes for a claim's lines with the allowed amounts given (procedure,
    /// amount): for comparing with 24.3; the payment window's Save calls the same code.
    pub fn claim_allowed_fees_save(&mut self, claim_num: i64, amounts: &[(i64, f64)]) -> Result<()> {
        // ClaimProcs.RefreshForClaim: as the table returns them, then a stable sort by line number.
        let mut cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (claim_num,))?;
        cps.sort_by_key(|c| c.line_number);
        let Some(first) = cps.first() else { return Ok(()) };
        let plan = self.db.select_one::<InsPlan>(first.plan_num)?.unwrap_or_default();
        let lines: Vec<PayLine> = cps
            .iter()
            .map(|c| {
                let mut cp = c.clone();
                if let Some((_, a)) = amounts.iter().find(|(p, _)| *p == c.proc_num) {
                    cp.allowed_override = *a;
                }
                PayLine { old: c.clone(), cp, ..Default::default() }
            })
            .collect();
        if plan.allowed_fee_sched == 0 || !lines.iter().any(|l| l.cp.allowed_override != -1.0) {
            return Ok(());
        }
        self.save_allowed_fees(&plan, &lines)
    }

    /// The rest of FeeL.SaveAllowedFeesFromClaimPayment after Yes: each allowed amount entered saved as the procedure
    /// code's fee in the plan's allowed schedule (the fee Fees.GetFee finds, else a new one), with both entries.
    pub(crate) fn save_allowed_fees(&mut self, plan: &InsPlan, lines: &[PayLine]) -> Result<()> {
        let sched_num = plan.allowed_fee_sched;
        let Some(sched) = self.db.select_one::<FeeSched>(sched_num)? else { return Ok(()) };
        if sched.is_hidden {
            return fail("Allowed fee schedule is hidden, so no changes can be made.");
        }
        let user = self.user.clone();
        for l in lines.iter().filter(|l| l.cp.allowed_override != -1.0) {
            let Some(p) = self.db.select_one::<Procedure>(l.cp.proc_num)? else { continue };
            if p.code_num == 0 {
                continue;
            }
            let (clinic, prov) = if sched.is_global { (0, 0) } else { (p.clinic_num, p.prov_num) };
            let found = self
                .db
                .query::<Fee>(
                    "SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = ? AND ProvNum = ? \
                     UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = 0 AND ProvNum = ? \
                     UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = ? AND ProvNum = 0 \
                     UNION ALL SELECT * FROM fee WHERE CodeNum = ? AND FeeSched = ? AND ClinicNum = 0 AND ProvNum = 0",
                    (p.code_num, sched_num, clinic, prov, p.code_num, sched_num, prov, p.code_num, sched_num, clinic, p.code_num, sched_num),
                )?
                .into_iter()
                .next();
            let (fee, previous) = match found {
                Some(old) => {
                    let mut f = old.clone();
                    f.amount = l.cp.allowed_override;
                    crate::fee_groups::update(&mut self.db, user.user_num, &f, &old, true)?;
                    (f, old.sec_date_t_edit)
                }
                None => {
                    let mut f = Fee {
                        fee_sched: sched_num,
                        code_num: p.code_num,
                        clinic_num: if sched.is_global { 0 } else { p.clinic_num },
                        prov_num: if sched.is_global { 0 } else { p.prov_num },
                        amount: l.cp.allowed_override,
                        sec_user_num_entry: user.user_num,
                        ..Default::default()
                    };
                    crate::fee_groups::insert(&mut self.db, user.user_num, &mut f, true)?;
                    (f, cd_model::table::MIN_DATETIME)
                }
            };
            let code = self.db.select_one::<ProcedureCode>(fee.code_num)?.map(|c| c.proc_code).unwrap_or_default();
            let text = format!(
                "Procedure: {code}, Fee: {}, Fee Schedule {}. Automatic change to allowed fee in Enter Payment window.  Confirmed by user.",
                crate::format::currency(fee.amount),
                sched.description
            );
            security_log::write(&mut self.db, &user, EnumPermType::ProcFeeEdit, 0, &text, fee.code_num)?;
            security_log::write_full(&mut self.db, &user, EnumPermType::LogFeeEdit, 0, "Fee Updated", fee.fee_num, previous)?;
        }
        Ok(())
    }

    /// FormClaimPayTotal's Save, then the rest of By Procedure: the lines saved, supplemental transfers removed.
    /// `credits_ok`: the user answered OK to the negative remaining warning.
    pub fn claim_pay_save(&mut self, v: &mut ClaimView, lines: &mut [PayLine], credits_ok: bool) -> Result<PaySave> {
        self.claim_pay_save_as(v, lines, credits_ok, None, false)
    }

    /// The payment window's Save with the answer to the allowed fee question (None: not answered yet), for By Procedure
    /// (`by_total` false) or By Total and supplemental payments.
    pub fn claim_pay_save_answered(&mut self, v: &mut ClaimView, lines: &mut [PayLine], credits_ok: bool, allowed_save: Option<bool>, by_total: bool) -> Result<PaySave> {
        match self.claim_pay_save_as(v, lines, credits_ok, allowed_save, by_total)? {
            PaySave::Done { .. } if by_total => Ok(PaySave::Done { not_all_received: false }),
            m => Ok(m),
        }
    }

    /// The same for By Total: 24.3 opens that payment window without the from-claim flag, so its entries are
    /// insurance payment edits, and nothing asks to mark the other lines received.
    pub fn claim_pay_total_save(&mut self, v: &mut ClaimView, lines: &mut [PayLine], credits_ok: bool) -> Result<PaySave> {
        match self.claim_pay_save_as(v, lines, credits_ok, None, true)? {
            PaySave::Done { .. } => Ok(PaySave::Done { not_all_received: false }),
            m => Ok(m),
        }
    }

    /// The supplemental payment window's Save (MakeSuppPayment's end): as By Total's.
    pub fn claim_pay_supp_save(&mut self, v: &mut ClaimView, lines: &mut [PayLine], credits_ok: bool) -> Result<PaySave> {
        self.claim_pay_total_save(v, lines, credits_ok)
    }

    fn claim_pay_save_as(&mut self, v: &mut ClaimView, lines: &mut [PayLine], credits_ok: bool, allowed_save: Option<bool>, by_total: bool) -> Result<PaySave> {
        // SaveGridChanges.
        let num = |t: &str| -> Option<f64> { if t.trim().is_empty() { Some(0.0) } else { t.trim().parse().ok() } };
        for (i, l) in lines.iter().enumerate() {
            if num(&l.ded).is_none() || num(&l.allowed).is_none() || num(&l.ins_pay).is_none() || num(&l.write_off).is_none() {
                return fail("Invalid number.  It needs to be in 0.00 form.");
            }
            let wo = num(&l.write_off).unwrap();
            if !l.write_off.trim().is_empty() {
                if wo < 0.0 && l.cp.status != ClaimProcStatus::Supplemental {
                    return fail("Only supplemental payments can have a negative write-off.");
                }
                let others: f64 = self
                    .db
                    .select::<ClaimProc>("WHERE ClaimNum = ? AND ProcNum = ? AND Status IN (?, ?)", (l.cp.claim_num, l.cp.proc_num, ClaimProcStatus::Received.0, ClaimProcStatus::Supplemental.0))?
                    .iter()
                    .filter(|c| !lines.iter().any(|x| x.cp.claim_proc_num == c.claim_proc_num))
                    .map(|c| c.write_off)
                    .sum();
                if others + wo < 0.0 {
                    return fail(format!("The current write-off value for supplemental payment {} will cause the procedure's total write-off to be negative.  Please change it to be at least {} to continue.", i + 1, wo - (others + wo)));
                }
            }
        }
        // AreCreditsGreaterThanProcFee with the amounts typed.
        let hypo: Vec<ClaimProc> = lines
            .iter()
            .map(|l| {
                let mut c = l.cp.clone();
                c.ins_pay_amt = num(&l.ins_pay).unwrap();
                c.write_off = num(&l.write_off).unwrap();
                c
            })
            .collect();
        if let Some(m) = self.credits_check(&hypo, credits_ok)? {
            return Ok(m);
        }
        for l in lines.iter_mut() {
            l.cp.ded_applied = num(&l.ded).unwrap();
            l.cp.allowed_override = if l.allowed.trim().is_empty() { -1.0 } else { num(&l.allowed).unwrap() };
            l.cp.ins_pay_amt = num(&l.ins_pay).unwrap();
            l.cp.write_off = num(&l.write_off).unwrap();
            l.cp.remarks = l.remarks.clone();
        }
        // ClaimEditShowPayTracking: each line's Pay Tracking choice is already on its claimproc (cp.claim_payment_tracking).
        // FeeL.SaveAllowedFeesFromClaimPayment asks to save allowed amounts to the plan's allowed fee schedule.
        let plan = self.db.select_one::<InsPlan>(lines[0].cp.plan_num)?.unwrap_or_default();
        let may_edit_fees = self.has_permission(EnumPermType::FeeSchedEdit)? || self.has_permission(EnumPermType::AllowFeeEditWhileReceivingClaim)?;
        let mut save_allowed = false;
        if may_edit_fees && plan.allowed_fee_sched != 0 && lines.iter().any(|l| l.cp.allowed_override != -1.0) {
            match allowed_save {
                None => return Ok(PaySave::AskAllowed("Save the allowed amounts to the allowed fee schedule?".into())),
                Some(yes) => save_allowed = yes,
            }
        }
        if save_allowed {
            self.save_allowed_fees(&plan, lines)?;
        }
        // ClaimSnapshots.CreateClaimSnapshot(_listClaimProcsOld, InsPayment, claim.ClaimType): the lines as they were
        // before this payment, for claims (not preauthorizations).
        if self.db.pref("ClaimSnapshotEnabled")?.as_deref() == Some("1") && self.db.pref("ClaimSnapshotTriggerType")?.as_deref() == Some("InsPayment") {
            let claim_type = self.db.select_one::<Claim>(lines[0].old.claim_num)?.map(|c| c.claim_type).unwrap_or_default();
            if claim_type != "PreAuth" {
                let olds: Vec<ClaimProc> = lines.iter().map(|l| l.old.clone()).collect();
                self.claim_snapshots_write(&olds, ClaimSnapshotTrigger::InsPayment, &claim_type)?;
            }
        }
        // ClaimTrackings.InsertClaimProcReceived.
        let user = self.user.clone();
        let claim_num = lines[0].cp.claim_num;
        let exists = self.db.rows("SELECT COUNT(*) FROM claimtracking WHERE TrackingType = 'ClaimProcReceived' AND ClaimNum = ? AND UserNum = ?", (claim_num, user.user_num))?;
        if exists.first().map_or(0, |r| r[0].as_i64()) == 0 {
            let mut t = ClaimTracking { tracking_type: "ClaimProcReceived".into(), claim_num, user_num: user.user_num, ..Default::default() };
            self.db.insert(&mut t)?;
        }
        for l in lines.iter() {
            self.audit_ins_pay(&l.cp, &l.old, !by_total)?;
        }
        // butPayProc_Click: each line saved.
        for l in lines.iter_mut() {
            let db_old = self.db.select_one::<ClaimProc>(l.cp.claim_proc_num)?.unwrap_or_else(|| l.old.clone());
            self.cp_update(&mut l.cp, &db_old, false)?;
        }
        self.db.execute("DELETE FROM claimproc WHERE ClaimNum = ? AND IsTransfer != 0", (claim_num,))?;
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (claim_num,))?;
        let not_all = v.claim_procs.iter().any(|c| c.status == ClaimProcStatus::NotReceived && !c.is_overpay);
        self.refresh_claim_rows(v)?;
        Ok(PaySave::Done { not_all_received: not_all })
    }

    /// "Not all claim procedures on the claim are marked received..." answered Yes (MarkAllReceived).
    pub fn claim_mark_all_received(&mut self, v: &mut ClaimView) -> Result<()> {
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
        self.refresh_claim_rows(v)
    }

    fn refresh_claim_rows(&mut self, v: &mut ClaimView) -> Result<()> {
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let provs: HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        v.rows = claim_rows(v, &codes, &provs);
        Ok(())
    }

    /// PrefC.MakeIncomeTransferOnClaimReceived.
    pub(crate) fn income_transfer_on_receive(&mut self) -> Result<bool> {
        let v: i64 = self.db.pref("IncomeTransfersMadeUponClaimReceived")?.and_then(|x| x.parse().ok()).unwrap_or(0);
        if v == 0 {
            return Ok(self.db.pref("RigorousAccounting")?.and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) == 0);
        }
        Ok(v == 1)
    }

    /// ClaimL.AreCreditsGreaterThanProcFee: Some(answer) when 24.3 stops or asks.
    pub(crate) fn credits_check(&mut self, hypo: &[ClaimProc], credits_ok: bool) -> Result<Option<PaySave>> {
        let mut initial = vec![];
        let mut wos = vec![];
        let mut all = vec![];
        for c in hypo {
            let Some(p) = self.db.select_one::<Procedure>(c.proc_num)? else { continue };
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|x| x.proc_code).unwrap_or_default();
            let fee = p.proc_fee * (p.base_units + p.unit_qty).max(1) as f64;
            let others = self.db.select::<ClaimProc>("WHERE ProcNum = ? AND ClaimProcNum != ?", (p.proc_num, c.claim_proc_num))?;
            let counts = |x: &ClaimProc| !matches!(x.status, ClaimProcStatus::Preauth | ClaimProcStatus::CapEstimate | ClaimProcStatus::CapComplete | ClaimProcStatus::Estimate | ClaimProcStatus::InsHist);
            let ins: f64 = others.iter().filter(|x| counts(x)).map(|x| x.ins_pay_amt).sum::<f64>() + c.ins_pay_amt;
            let wo: f64 = others.iter().filter(|x| counts(x)).map(|x| x.write_off).sum::<f64>() + c.write_off;
            let adj: f64 = self.db.select::<Adjustment>("WHERE ProcNum = ?", (p.proc_num,))?.iter().map(|a| a.adj_amt).sum::<f64>() + 0.0;
            let adj = if adj == 0.0 { 0.0 } else { adj };
            let pat: f64 = self.db.select::<PaySplit>("WHERE ProcNum = ?", (p.proc_num,))?.iter().map(|s| s.split_amt).sum();
            let claim_is_primary = self.db.select_one::<Claim>(c.claim_num)?.is_some_and(|x| x.claim_type == "P");
            if claim_is_primary && c.status == ClaimProcStatus::Received {
                let init = c.write_off + c.ins_pay_amt;
                let rem = fee - init + adj;
                if rem < -0.0000001 && init > 0.0000001 {
                    initial.push(format!("{code}\tFee: {fee:.2}\tAdjustments: {adj:.2}\tInitial Primary Ins Credits: {:.2}\tRemaining: ({:.2})", init.abs(), rem.abs()));
                }
            }
            let rem_wo = fee - wo + adj;
            if rem_wo < -0.0000001 && wo > 0.0000001 {
                wos.push(format!("{code}\tFee: {fee:.2}\tAdjustments: {adj:.2}\tWrite-off: {:.2}\tRemaining: ({:.2})", wo.abs(), rem_wo.abs()));
            }
            let rem = fee - pat - ins - wo + adj;
            if rem < -0.0000001 {
                all.push(format!("{code}\tFee: {fee:.2}\tCredits: {:.2}\tRemaining: ({:.2})", (-pat - ins - wo + adj).abs(), rem.abs()));
            }
        }
        if self.db.pref("InsPayNoInitialPrimaryMoreThanProc")?.as_deref() == Some("1") && !initial.is_empty() {
            return fail(format!("The sum of the initial primary insurance payment and write-off is greater than the adjusted procedure fee for the following procedure(s):\r\n{}\r\nNot allowed to continue.", initial.join("\r\n")));
        }
        if self.db.pref("InsPayNoWriteoffMoreThanProc")?.as_deref() == Some("1") && !wos.is_empty() {
            return fail(format!("Write-off amount is greater than the adjusted procedure fee for the following procedure(s):\r\n{}\r\nNot allowed to continue.", wos.join("\r\n")));
        }
        match self.db.pref("ClaimProcAllowCreditsGreaterThanProcFee")?.and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) {
            0 => Ok(None),
            _ if all.is_empty() => Ok(None),
            2 => fail(format!("Remaining amount is negative for the following procedures:\r\n{}\r\nNot allowed to continue.", all.join("\r\n"))),
            _ if credits_ok => Ok(None),
            _ => {
                let more = if all.len() > 10 { "...\r\n" } else { "" };
                Ok(Some(PaySave::AskCredits(format!("Remaining amount is negative for the following procedures:\r\n{}\r\n{more}Continue?", all.iter().take(10).cloned().collect::<Vec<_>>().join("\r\n")))))
            }
        }
    }

    /// ClaimProcs.CreateAuditTrailEntryForClaimProcPayment.
    pub(crate) fn audit_ins_pay(&mut self, n: &ClaimProc, o: &ClaimProc, is_create: bool) -> Result<()> {
        self.audit_ins_pay_era(n, o, is_create, false)
    }

    /// CreateAuditTrailEntryForClaimProcPayment with isPaymentFromERA (" (Payment from ERA)" after the texts).
    pub(crate) fn audit_ins_pay_era(&mut self, n: &ClaimProc, o: &ClaimProc, is_create: bool, era: bool) -> Result<()> {
        let era_text = if era { " (Payment from ERA)" } else { "" };
        let user = self.user.clone();
        let code = match self.db.select_one::<Procedure>(n.proc_num)? {
            Some(p) => self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default(),
            None => String::new(),
        };
        let mut proc_log = if code.is_empty() { String::new() } else { format!("amount for procedure {code}, ") };
        let perm = if is_create { EnumPermType::InsPayCreate } else { EnumPermType::InsPayEdit };
        if n.write_off != o.write_off {
            let text = format!("Write-off {proc_log}changed from {} to {}{era_text}", crate::format::currency(o.write_off), crate::format::currency(n.write_off));
            security_log::write(&mut self.db, &user, EnumPermType::InsWriteOffEdit, n.pat_num, &text, 0)?;
        }
        if n.ins_pay_amt == o.ins_pay_amt && is_create {
            if !proc_log.is_empty() {
                proc_log = format!("Insurance payment {proc_log}{era_text}");
            }
            let text = format!("{proc_log}Insurance payment amount {}{era_text}", crate::format::currency(n.ins_pay_amt));
            security_log::write(&mut self.db, &user, perm, n.pat_num, &text, 0)?;
        } else if n.ins_pay_amt != o.ins_pay_amt {
            let text = format!("Insurance payment {proc_log}changed from {} to {}{era_text}", crate::format::currency(o.ins_pay_amt), crate::format::currency(n.ins_pay_amt));
            security_log::write(&mut self.db, &user, perm, n.pat_num, &text, 0)?;
        }
        Ok(())
    }
}

impl Session {
    /// Claims.GetPrimaryOrSecondaryClaimsNotReceived for the secondaries: unsent or held secondary claims with lines
    /// not received for this claim's procedures (24.3 offers to set them waiting to send).
    pub fn claim_secondaries_waiting(&mut self, claim_num: i64) -> Result<Vec<Claim>> {
        let cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (claim_num,))?;
        let procs: Vec<String> = cps.iter().filter(|c| c.proc_num > 0).map(|c| c.proc_num.to_string()).collect();
        if procs.is_empty() {
            return Ok(vec![]);
        }
        let others = self.db.select::<ClaimProc>(&format!("WHERE ProcNum IN ({}) AND Status = ? AND ClaimNum != 0", procs.join(",")), (ClaimProcStatus::NotReceived.0,))?;
        let mut nums: Vec<i64> = others.iter().map(|c| c.claim_num).collect();
        nums.sort();
        nums.dedup();
        let mut out = vec![];
        for n in nums {
            if let Some(c) = self.db.select_one::<Claim>(n)? {
                if (c.claim_status == "U" || c.claim_status == "H") && c.claim_type == "S" {
                    out.push(c);
                }
            }
        }
        Ok(out)
    }

    /// SaveCleanup after a received claim with a payment entered: the secondary claims set waiting to send when
    /// chosen (PromptForPrimaryOrSecondaryClaim), then those still unsent or held figured again
    /// (ClaimPrimaryReceivedRecalcSecondary).
    pub fn claim_received_followup(&mut self, v: &ClaimView, set_waiting: bool) -> Result<()> {
        if set_waiting {
            self.claim_secondaries_set_waiting(v)?;
        }
        self.claim_received_followup_rest(v)
    }

    /// The prompt's "Change the claim status" part (also done before "Print secondary claim(s) now"): each unsent
    /// secondary claim set Waiting to Send (recalculated when ClaimPrimaryReceivedRecalcSecondary). Returns them.
    pub fn claim_secondaries_set_waiting(&mut self, v: &ClaimView) -> Result<Vec<Claim>> {
        let recalc = self.db.pref("ClaimPrimaryReceivedRecalcSecondary")?.as_deref() == Some("1");
        let list = self.claim_secondaries_waiting(v.claim.claim_num)?;
        {
            for mut c in list.clone() {
                let old = c.clone();
                c.claim_status = "W".into();
                if !recalc {
                    self.db.update(&c, &old)?;
                    self.db.execute("DELETE FROM claimattach WHERE ClaimNum = ?", (c.claim_num,))?;
                } else {
                    // CalculateAndUpdateSecondaries saves the claim with its new status.
                    self.db.update(&c, &old)?;
                    self.db.execute("DELETE FROM claimattach WHERE ClaimNum = ?", (c.claim_num,))?;
                    let data = self.ins_data(c.pat_num)?;
                    self.claim_calculate_and_update(c.claim_num, &data)?;
                }
            }
        }
        Ok(list.into_iter().map(|mut c| { c.claim_status = "W".into(); c }).collect())
    }

    /// The rest of Save after the prompt: the income transfer and the secondaries' recalculation.
    pub fn claim_received_followup_rest(&mut self, v: &ClaimView) -> Result<()> {
        let recalc = self.db.pref("ClaimPrimaryReceivedRecalcSecondary")?.as_deref() == Some("1");
        // PaymentEdit.MakeIncomeTransferForClaimProcs, if the user may make payments today.
        if self.income_transfer_on_receive()? && self.has_permission(EnumPermType::PaymentCreate)? && self.global_date_lock(EnumPermType::PaymentCreate, self.today()).is_ok() {
            let procs: Vec<i64> = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (v.claim.claim_num,))?.iter().map(|c| c.proc_num).collect();
            self.income_transfer_for_claim_procs(v.claim.pat_num, &procs)?;
        }
        if recalc && v.claim.claim_type == "P" {
            self.recalc_secondaries_of(v.claim.claim_num)?;
        }
        Ok(())
    }
}

/// The insurance check being finalized from a claim.
#[derive(Clone, Debug)]
pub struct CheckView {
    pub payment: ClaimPayment,
    pub old: ClaimPayment,
    pub pay_types: Vec<Def>,
    pub pay_groups: Vec<Def>,
    /// The claims attached: claim num, patient, date of service, carrier, fee, paid.
    pub attached: Vec<(i64, String, String, String, f64, f64)>,
    /// How the check window was opened.
    pub mode: CheckMode,
    /// Finalizing from a claim: that claim for This Claim Only, 0 for Batch.
    pub only_claim: i64,
    /// RequiredFields of type InsPayEdit with their conditions (in 24.3's cache order).
    pub required: Vec<(RequiredField, Vec<RequiredFieldCondition>)>,
    /// ShowAutoDeposit when the window opened (_hasAutoDeposit), the deposit already attached (_depositOld), and
    /// the AutoDeposit account definitions for its drop-down.
    pub auto_deposit: bool,
    pub deposit_old: Option<Deposit>,
    pub deposit_accounts: Vec<Def>,
    /// Set by the window when the user answers OK to "Required fields are missing..." for this Save click.
    pub required_ok: bool,
    /// This Save click already wrote the RequiredFields entry, or inserted the auto deposit (asked partial-amount
    /// question in between): a new click clears both, as 24.3's next click starts over.
    pub required_logged: bool,
    pub deposit_made: Option<i64>,
    /// The deposit was deleted through the deposit window opened by Edit (_isAutoDepositDeleted): the box hides and
    /// no new auto deposit is made.
    pub deposit_deleted: bool,
}

/// The "Required fields are missing..." question of the check window (FormClaimPayEdit).
pub const CHECK_REQUIRED_QUESTION: &str = "Required fields are missing or incorrect.  Click OK to save anyway or Cancel to return and finish payment information.";

impl CheckView {
    /// groupBoxDeposit.Visible: the auto deposit setting is on, or a deposit is attached.
    pub fn deposit_visible(&self) -> bool {
        !self.deposit_deleted && (self.auto_deposit || self.deposit_old.is_some())
    }
    /// Starts a Save click: the answers and the deposit of an earlier click don't carry over.
    pub fn new_save_click(&mut self) {
        self.required_ok = false;
        self.required_logged = false;
        self.deposit_made = None;
    }
}

/// FormClaimPayEdit's uses: finalizing from a claim (IsFinalizePayment, the check inserted already), a new check
/// from Batch Insurance (IsNew), or editing a check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckMode {
    #[default]
    Finalize,
    New,
    Edit,
}

/// FormClaimPayEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct CheckFields {
    pub date: String,
    pub date_issued: String,
    pub amount: String,
    pub check_num: String,
    pub bank_branch: String,
    pub carrier: String,
    pub pay_type: i64,
    pub pay_group: i64,
    pub note: String,
    /// The Auto Deposit Details boxes.
    pub deposit_date: String,
    pub deposit_amount: String,
    pub deposit_batch: String,
    pub deposit_account: i64,
    /// comboClinic (clinics on): the check's clinic.
    pub clinic_num: i64,
}

impl Session {
    /// Finalize Payment, This Claim Only (FinalizePayment(true)) up to the check window: the claim updated, an
    /// insurance check for today inserted, and the claim's paid lines attached to it.
    /// Finalize Payment: `this_only` for This Claim Only; Batch attaches every claim's unattached paid lines.
    pub fn claim_finalize_start(&mut self, v: &mut ClaimView, f: &ClaimFields, this_only: bool) -> Result<CheckView> {
        self.require(EnumPermType::InsPayCreate)?;
        if f.status == "I" {
            return fail("Cannot Finalize Payment with status Hold for In Process.");
        }
        if self.db.pref("ClaimPaymentBatchOnly")?.as_deref() == Some("1") {
            return fail("Please use Batch Insurance in Manage Module to Finalize Payments.");
        }
        self.claim_update_only(v, f)?;
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
        let paid = |s: ClaimProcStatus| matches!(s, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim);
        if !v.claim_procs.iter().any(|c| paid(c.status)) {
            return fail("There are no valid received payments for this claim.");
        }
        let plan = self.db.select_one::<InsPlan>(v.claim.plan_num)?.unwrap_or_default();
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
        let mut cp = ClaimPayment { check_date: self.db.now()?.date(), is_partial: true, clinic_num: v.claim.clinic_num, carrier_name: carrier, sec_user_num_entry: self.user.user_num, ..Default::default() };
        self.db.insert(&mut cp)?;
        // ClaimProcs.AttachAllOutstandingToPayment: $0 lines on or after the rolling date only for one claim.
        let days: i64 = self.db.pref("ClaimPaymentNoShowZeroDate")?.and_then(|x| x.parse().ok()).unwrap_or(-1);
        let after = if days >= 0 && this_only { Some(self.today() - chrono::Duration::days(days)) } else { None };
        let zero = match after {
            Some(d) => format!("OR DateCP >= '{}'", d.format("%Y-%m-%d")),
            None => String::new(),
        };
        let only = if this_only { v.claim.claim_num } else { 0 };
        self.db.execute(
            &format!(
                "UPDATE claimproc SET ClaimPaymentNum = ? WHERE ClaimPaymentNum = 0 AND IsTransfer = 0 AND Status IN ({},{},{},{}) AND (InsPayAmt != 0 {zero}) AND (? = 0 OR ClaimNum = ?)",
                ClaimProcStatus::Received.0,
                ClaimProcStatus::Supplemental.0,
                ClaimProcStatus::CapComplete.0,
                ClaimProcStatus::CapClaim.0
            ),
            (cp.claim_payment_num, only, only),
        )?;
        let attached = self.db.select::<ClaimProc>("WHERE ClaimPaymentNum = ?", (cp.claim_payment_num,))?;
        if attached.is_empty() {
            self.claim_payment_delete(cp.claim_payment_num)?;
            return fail("There are no insurance payments to attach. Older insurance payments may be filtered out due to the Preference\r\n'Show $0 claim payments in batch ins for number days'.");
        }
        let old = cp.clone();
        cp.check_amt = attached.iter().map(|c| c.ins_pay_amt).sum();
        self.db.update(&cp, &old)?;
        let mut c = self.check_view(cp)?;
        c.only_claim = only;
        Ok(c)
    }

    pub(crate) fn check_view(&mut self, cp: ClaimPayment) -> Result<CheckView> {
        let pay_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::InsurancePaymentType.0,))?;
        let pay_groups = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ClaimPaymentGroups.0,))?;
        let cps = self.db.select::<ClaimProc>("WHERE ClaimPaymentNum = ?", (cp.claim_payment_num,))?;
        let mut nums: Vec<i64> = cps.iter().map(|c| c.claim_num).collect();
        nums.sort();
        nums.dedup();
        let mut attached = vec![];
        for n in nums {
            let Some(c) = self.db.select_one::<Claim>(n)? else { continue };
            let pat = self.db.select_one::<Patient>(c.pat_num)?.unwrap_or_default();
            let fee: f64 = cps.iter().filter(|x| x.claim_num == n).map(|x| x.fee_billed).sum();
            let paid: f64 = cps.iter().filter(|x| x.claim_num == n).map(|x| x.ins_pay_amt).sum();
            attached.push((n, crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i), sd(c.date_service), cp.carrier_name.clone(), fee, paid));
        }
        let fields = self.db.select::<RequiredField>("WHERE FieldType = ? ORDER BY RequiredFieldNum", (RequiredFieldType::InsPayEdit.0,))?;
        let conds = self.db.select::<RequiredFieldCondition>("ORDER BY ConditionType, RequiredFieldConditionNum", ())?;
        let required = fields.into_iter().map(|f| { let c = conds.iter().filter(|c| c.required_field_num == f.required_field_num).cloned().collect(); (f, c) }).collect();
        let auto_deposit = self.db.pref("ShowAutoDeposit")?.as_deref() == Some("1");
        let deposit_old = if cp.deposit_num == 0 { None } else { self.db.select_one::<Deposit>(cp.deposit_num)? };
        let deposit_accounts = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::AutoDeposit.0,))?;
        Ok(CheckView { old: cp.clone(), payment: cp, pay_types, pay_groups, attached, mode: CheckMode::Finalize, only_claim: 0, required, auto_deposit, deposit_old, deposit_accounts, required_ok: false, required_logged: false, deposit_made: None, deposit_deleted: false })
    }

    pub fn check_fields(&mut self, c: &CheckView) -> CheckFields {
        let pick = self.db.pref("ClaimPaymentPickStatementType").ok().flatten();
        let p = &c.payment;
        let pay_type = if p.pay_type == 0 && pick.as_deref() != Some("1") { c.pay_types.first().map_or(0, |d| d.def_num) } else { p.pay_type };
        CheckFields {
            date: sd(p.check_date),
            date_issued: sd(p.date_issued),
            amount: format!("{:.2}", p.check_amt),
            check_num: p.check_num.clone(),
            bank_branch: p.bank_branch.clone(),
            carrier: p.carrier_name.clone(),
            pay_type,
            pay_group: p.pay_group,
            note: p.note.clone(),
            // FillAutoDepositDetails: an attached deposit's values, else (auto deposits on) today and the amount.
            deposit_date: match &c.deposit_old {
                Some(d) => sd(d.date_deposit),
                None if c.auto_deposit => crate::format::short_date_raw(self.today()),
                None => String::new(),
            },
            deposit_amount: match &c.deposit_old {
                Some(d) => crate::report_daily::dotnet_double(d.amount),
                None if c.auto_deposit => format!("{:.2}", p.check_amt),
                None => String::new(),
            },
            deposit_batch: c.deposit_old.as_ref().map(|d| d.batch.clone()).unwrap_or_default(),
            deposit_account: c.deposit_old.as_ref().map_or(0, |d| d.deposit_account_num),
            clinic_num: p.clinic_num,
        }
    }

    /// SetRequiredFields: whether a required field (its conditions met) is blank or unchosen.
    fn check_missing_required(&mut self, c: &CheckView, f: &CheckFields) -> Result<bool> {
        let clinics = crate::clinics::enabled(&mut self.db)?;
        let shown = c.deposit_visible();
        let mut missing = false;
        for (field, conds) in &c.required {
            // ConditionsAreMet.
            let met = if conds.is_empty() {
                true
            } else {
                let mut met = false;
                let mut prev: Option<&str> = None;
                let mut stop = false;
                for cond in conds {
                    let t = cond.condition_type.as_str();
                    if met && prev == Some(t) {
                        continue;
                    }
                    if !met && prev.is_some() && prev != Some(t) {
                        stop = true;
                        break;
                    }
                    met = match t {
                        "InsPayEditClinic" => !clinics,
                        "DepositDate" | "BatchNumber" | "DepositAccountNumber" => shown,
                        _ => true,
                    };
                    prev = Some(t);
                }
                met && !stop
            };
            if !met {
                continue;
            }
            let blank = match field.field_name.as_str() {
                // The clinic picker never reports -1 (Unassigned is 0).
                "InsPayEditClinic" => false,
                "PaymentType" => f.pay_type == 0,
                "CheckDate" => f.date_issued.is_empty(),
                "PaymentAmount" => f.amount.is_empty(),
                "CheckNumber" => f.check_num.is_empty(),
                "DepositDate" => shown && f.deposit_date.is_empty(),
                "BatchNumber" => shown && f.deposit_batch.is_empty(),
                "DepositAccountNumber" => shown && f.deposit_account == 0,
                _ => false,
            };
            missing |= blank;
        }
        Ok(missing)
    }

    /// FormClaimPayEdit's Save while finalizing. `partial_ok`: OK to "Amount entered does not match Total Payments".
    /// Ok(Some(question)) when 24.3 asks.
    pub fn check_save(&mut self, c: &mut CheckView, f: &CheckFields, partial_ok: bool) -> Result<Option<String>> {
        if f.date.trim().is_empty() {
            return fail("Please enter a date.");
        }
        let date = crate::format::parse_short_date(&f.date).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        let now = self.db.now()?.date();
        let future_ok = self.db.pref("FutureTransDatesAllowed")?.as_deref() == Some("1");
        let future_ins = self.db.pref("AllowFutureInsPayments")?.as_deref() == Some("1");
        if date > self.today() && !future_ok && !future_ins {
            return fail("Payment date cannot be in the future.");
        }
        if f.carrier.trim().is_empty() {
            return fail("Please enter a carrier.");
        }
        let issued = if f.date_issued.trim().is_empty() { cd_model::table::MIN_DATE } else { crate::format::parse_short_date(&f.date_issued).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))? };
        let amt: f64 = if f.amount.trim().is_empty() { 0.0 } else { f.amount.trim().parse().map_err(|_| crate::Error("Please fix data entry errors first.".into()))? };
        if !future_ins && date > now {
            return fail("Insurance Payment Date must not be a future date.");
        }
        let user = self.user.clone();
        if self.check_missing_required(c, f)? && !c.required_logged {
            if !c.required_ok {
                return Ok(Some(CHECK_REQUIRED_QUESTION.into()));
            }
            security_log::write(&mut self.db, &user, EnumPermType::RequiredFields, 0, "Saved claim payment with required fields missing.", c.payment.claim_payment_num)?;
            c.required_logged = true;
        }
        if f.pay_type == 0 {
            return fail("Payment type is required.");
        }
        let mut deposit_num = c.payment.deposit_num;
        // Automatic Deposit: a new deposit when there is none, unless the payment type is marked 'N'.
        let type_value = self.db.select_one::<Def>(f.pay_type)?.map(|d| d.item_value).unwrap_or_default();
        if let Some(n) = c.deposit_made {
            deposit_num = n;
        } else if c.auto_deposit && !c.deposit_deleted && c.deposit_old.is_none() && type_value.to_lowercase() != "n" {
            let dd = crate::format::parse_short_date(&f.deposit_date).unwrap_or(cd_model::table::MIN_DATE);
            if chrono::Datelike::year(&dd) < 1880 {
                return fail("Please enter a valid Auto Deposit Date.");
            }
            self.require_dated(EnumPermType::DepositSlips, dd, 0, -1.0)?;
            let mut d = Deposit { date_deposit: dd, amount: f.deposit_amount.trim().parse().unwrap_or(0.0), batch: f.deposit_batch.clone(), deposit_account_num: f.deposit_account, ..Default::default() };
            self.db.insert(&mut d)?;
            deposit_num = d.deposit_num;
            c.deposit_made = Some(d.deposit_num);
            let text = format!("Auto Deposit created via the Edit Insurance Payment window: {} New {}", crate::format::short_date_raw(dd), crate::format::currency(d.amount));
            security_log::write(&mut self.db, &user, EnumPermType::DepositSlips, 0, &text, 0)?;
        }
        let perm = if c.mode == CheckMode::Edit { EnumPermType::InsPayEdit } else { EnumPermType::InsPayCreate };
        self.require_dated(perm, date, 0, -1.0)?;
        let attached_total: f64 = self.attached_rows(c.payment.claim_payment_num)?.iter().map(|x| x.ins_pay_amt).sum();
        let mut p = c.payment.clone();
        p.deposit_num = deposit_num;
        if c.mode != CheckMode::New && (attached_total - amt).abs() > 0.0000001 {
            if !partial_ok {
                return Ok(Some("Amount entered does not match Total Payments attached.\r\nIf you choose to continue, this insurance payment will be flagged as a partial payment, which will affect reports.\r\nClick OK to continue, or click Cancel to edit Amount.".into()));
            }
            p.is_partial = true;
        }
        // The attached auto deposit's amount follows the box when it was changed (ClaimPayments.HasAutoDeposit: the
        // setting on and this the deposit's only check).
        if let Some(d) = c.deposit_old.clone() {
            let amount: f64 = f.deposit_amount.trim().parse().unwrap_or(0.0);
            if !c.deposit_deleted && (amount - d.amount).abs() > 0.0000001 && c.auto_deposit && p.deposit_num != 0 {
                let only = self.db.rows("SELECT COUNT(*) FROM claimpayment WHERE DepositNum = ?", (p.deposit_num,))?.first().map_or(0, |r| r[0].as_i64()) == 1;
                if only {
                    // GetDepositCur: the boxes over the deposit's other values.
                    let mut cur = d.clone();
                    cur.amount = amount;
                    cur.date_deposit = crate::format::parse_short_date(&f.deposit_date).unwrap_or(cd_model::table::MIN_DATE);
                    cur.batch = f.deposit_batch.clone();
                    cur.deposit_account_num = f.deposit_account;
                    self.db.update(&cur, &d)?;
                }
            }
        }
        if crate::clinics::enabled(&mut self.db)? {
            p.clinic_num = f.clinic_num;
        }
        p.pay_type = f.pay_type;
        if f.pay_group != 0 {
            p.pay_group = f.pay_group;
        }
        p.check_date = date;
        p.date_issued = issued;
        p.check_amt = amt;
        p.check_num = f.check_num.clone();
        p.bank_branch = f.bank_branch.clone();
        p.carrier_name = f.carrier.clone();
        p.note = f.note.clone();
        if c.mode == CheckMode::New {
            // ClaimPayments.Insert.
            p.sec_user_num_entry = user.user_num;
            self.db.insert(&mut p)?;
        } else {
            // ClaimPayments.Update: the amount of a check on a deposit can't change; with auto deposits on, the
            // deposit's amount must equal its other payments plus this check.
            let db = self.db.select_one::<ClaimPayment>(p.claim_payment_num)?.unwrap_or_default();
            if p.deposit_num != 0 && c.auto_deposit {
                let r = self.db.rows(
                    "SELECT deposit.Amount, SUM(COALESCE(claimpayment.CheckAmt,0))+SUM(COALESCE(payment.PayAmt,0)) FROM deposit LEFT JOIN payment ON payment.DepositNum=deposit.DepositNum LEFT JOIN claimpayment ON claimpayment.DepositNum=deposit.DepositNum AND claimpayment.ClaimPaymentNum!=? WHERE deposit.DepositNum=?",
                    (p.claim_payment_num, p.deposit_num),
                )?;
                // An aggregate always returns its one row (a missing deposit reads as amount 0).
                match r.first() {
                    Some(row) => {
                        if row[1].as_f64() + p.check_amt != row[0].as_f64() {
                            return fail("Not allowed to change the amount on checks attached to deposits.");
                        }
                    }
                    None => p.deposit_num = 0,
                }
            } else if db.deposit_num != 0 && db.check_amt != p.check_amt {
                return fail("Not allowed to change the amount on checks attached to deposits.");
            }
            self.db.update(&p, &db)?;
        }
        let text = if c.mode == CheckMode::Edit {
            format!(
                "Carrier Name: {}, Previous Amount: {}, New Amount: {}, Check Date: {}, ClaimPaymentNum: {}",
                p.carrier_name,
                crate::format::currency(c.old.check_amt),
                crate::format::currency(p.check_amt),
                crate::format::short_date_raw(p.check_date),
                p.claim_payment_num
            )
        } else {
            format!("Carrier Name: {}, Total Amount: {}, Check Date: {}, ClaimPaymentNum: {}", p.carrier_name, crate::format::currency(p.check_amt), crate::format::short_date_raw(p.check_date), p.claim_payment_num)
        };
        security_log::write(&mut self.db, &user, perm, 0, &text, 0)?;
        self.db.execute("UPDATE claimproc SET DateCP = ? WHERE ClaimPaymentNum = ? AND IsTransfer = 0", (p.check_date.format("%Y-%m-%d").to_string(), p.claim_payment_num))?;
        if c.mode == CheckMode::Finalize {
            // The batch window opens next and numbers the attached claims (FillGrids on load).
            self.batch_attached(p.claim_payment_num)?;
        }
        c.payment = p;
        Ok(None)
    }

    /// The batch window's Save (FormClaimPayBatch from a claim): the amounts must match; the check stops being
    /// partial, with the entries; then the lines are dated finalized.
    /// Returns ShowSecondaryClaims' list to show (when PromptForSecondaryClaim is off), as 24.3 shows it before closing.
    pub fn check_batch_save(&mut self, c: &mut CheckView, claim_num: i64) -> Result<Option<String>> {
        let p = self.db.select_one::<ClaimPayment>(c.payment.claim_payment_num)?.ok_or_else(|| crate::Error("Payment has been deleted in another instance of the program, please close and re-open.".into()))?;
        let total: f64 = self.attached_rows(p.claim_payment_num)?.iter().map(|x| x.ins_pay_amt).sum();
        let r = |x: f64| (x * 100.0).round() / 100.0;
        if (r(p.check_amt) - r(total)).abs() > 0.0000001 {
            return fail("Amounts do not match.");
        }
        if c.attached.is_empty() {
            return fail("At least one claim must be attached to this insurance payment.");
        }
        let future = self.db.pref("AllowFutureInsPayments")?.as_deref() == Some("1") || self.db.pref("FutureTransDatesAllowed")?.as_deref() == Some("1");
        if !future && p.check_date > self.db.now()?.date() {
            return fail("Insurance Payment Date must not be a future date.");
        }
        // FormClosing with OK.
        let user = self.user.clone();
        let attached = self.batch_attached(p.claim_payment_num)?;
        let mut secondary = None;
        if p.is_partial {
            if !attached.is_empty() && self.db.pref("PromptForSecondaryClaim")?.as_deref() != Some("1") {
                secondary = self.batch_secondary_message(&attached)?;
            }
            let mut n = p.clone();
            n.is_partial = false;
            self.db.update(&n, &p)?;
        }
        // RunAgingForClaims: each guarantor of the attached claims, one at a time.
        if self.db.pref("AgingCalculateOnBatchClaimReceipt")?.as_deref() == Some("1") {
            let mut guars: Vec<i64> = vec![];
            for c in &attached {
                let g = self.db.select_one::<Patient>(c.pat_num)?.map_or(0, |x| x.guarantor);
                if !guars.contains(&g) {
                    guars.push(g);
                }
            }
            for g in guars {
                self.compute_aging(g)?;
            }
        }
        security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, 0, &format!("Claim Payment: {}", p.claim_payment_num), 0)?;
        // ClaimProcs.DateInsFinalizedHelper for this claim (claim_num 0: Batch, every claim on the check).
        let days: i64 = self.db.pref("ClaimPaymentNoShowZeroDate")?.and_then(|x| x.parse().ok()).unwrap_or(-1);
        let zero = if days >= 0 && claim_num != 0 { format!("OR DateCP >= '{}'", (self.today() - chrono::Duration::days(days)).format("%Y-%m-%d")) } else { String::new() };
        self.db.execute(
            &format!("UPDATE claimproc SET DateInsFinalized = (CASE DateInsFinalized WHEN '0001-01-01' THEN NOW() ELSE DateInsFinalized END) WHERE ClaimPaymentNum = ? AND (Status = '1' OR Status = '4' OR Status = '5') AND (InsPayAmt != 0 {zero}) AND (? = 0 OR ClaimNum = ?)"),
            (p.claim_payment_num, claim_num, claim_num),
        )?;
        Ok(secondary)
    }

    /// Cancel in the check or batch window: the check is deleted (with the batch window's entry when `logged`).
    pub fn check_cancel(&mut self, c: &CheckView, logged: bool) -> Result<()> {
        if logged {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::InsPayEdit, 0, &format!("Claim Payment Deleted: {}", c.payment.claim_payment_num), 0)?;
            self.db.execute("DELETE FROM eobattach WHERE ClaimPaymentNum = ?", (c.payment.claim_payment_num,))?;
        }
        self.claim_payment_delete(c.payment.claim_payment_num)
    }

    /// ClaimPayments.Delete.
    fn claim_payment_delete(&mut self, num: i64) -> Result<()> {
        let Some(p) = self.db.select_one::<ClaimPayment>(num)? else { return Ok(()) };
        if p.deposit_num != 0 {
            return fail("Not allowed to delete a payment attached to a deposit.");
        }
        if !self.db.select::<EobAttach>("WHERE ClaimPaymentNum = ?", (num,))?.is_empty() {
            return fail("Not allowed to delete this payment because EOBs are attached.");
        }
        self.db.execute("UPDATE claimproc SET DateInsFinalized = '0001-01-01' WHERE ClaimPaymentNum = ? AND (SELECT DATE(SecDateEntry) FROM claimpayment WHERE ClaimPaymentNum = ?) = CURDATE()", (num, num))?;
        self.db.execute("UPDATE claimproc SET ClaimPaymentNum = 0 WHERE ClaimPaymentNum = ?", (num,))?;
        self.db.execute("DELETE FROM claimpayment WHERE ClaimPaymentNum = ?", (num,))?;
        Ok(())
    }

    /// Split (butSplit_Click): the claim updated, then the selected lines moved to a new claim
    /// (Claims.InsertSplitClaim) with its own totals and a copy of the tracking. Returns the new claim's number.
    pub fn claim_split(&mut self, v: &mut ClaimView, f: &ClaimFields, selected: &[usize]) -> Result<i64> {
        self.claim_update_only(v, f)?;
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
        if selected.is_empty() {
            return fail("Please highlight procedures first.");
        }
        let cps = v.claim_procs.clone();
        let sel: Vec<ClaimProc> = selected.iter().filter_map(|i| cps.get(*i).cloned()).collect();
        if sel.iter().any(|c| c.proc_num == 0) {
            return fail("Only procedures can be selected.");
        }
        if sel.iter().any(|c| c.ins_pay_amt != 0.0) {
            return fail("All selected procedures must have zero insurance payment amounts.");
        }
        let nums: Vec<i64> = sel.iter().map(|c| c.proc_num).collect();
        if cps.iter().all(|c| nums.contains(&c.proc_num)) {
            return fail("At least one procedure needs to remain on this claim in order to split it.");
        }
        // Claims.InsertSplitClaim.
        let orig = self.db.select_one::<Claim>(v.claim.claim_num)?.unwrap_or_else(|| v.claim.clone());
        let mut n = orig.clone();
        n.claim_num = 0;
        n.claim_fee = 0.0;
        n.ded_applied = 0.0;
        n.ins_pay_est = 0.0;
        n.ins_pay_amt = 0.0;
        n.write_off = 0.0;
        n.custom_tracking = 0;
        n.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut n)?;
        let after_insert = self.db.select_one::<Claim>(n.claim_num)?.unwrap_or_else(|| n.clone());
        let mut n = after_insert.clone();
        n.claim_identifier = format!("{}{}", replace_patient(&self.db.pref("ClaimIdPrefix")?.unwrap_or_default(), &v.patient), n.claim_num);
        for c in &sel {
            let mut m = c.clone();
            m.claim_num = n.claim_num;
            m.pay_plan_num = 0;
            self.cp_update(&mut m, c, true)?;
            n.claim_fee += m.fee_billed;
            n.ded_applied += m.ded_applied;
            n.ins_pay_est += m.ins_pay_est;
            n.ins_pay_amt += m.ins_pay_amt;
            n.write_off += m.write_off;
        }
        self.db.update(&n, &after_insert)?;
        // ClaimTrackings.CopyToClaim, newest first.
        let mut tracks = self.db.select::<ClaimTracking>("WHERE ClaimNum = ?", (orig.claim_num,))?;
        tracks.sort_by(|a, b| b.date_time_entry.cmp(&a.date_time_entry));
        for t in tracks {
            let mut c = t.clone();
            c.claim_tracking_num = 0;
            c.claim_num = n.claim_num;
            c.note = format!("Split claim original entry timestamp: {}\r\n{}", crate::format::date_time(t.date_time_entry), t.note);
            self.db.insert(&mut c)?;
        }
        let mut o = orig.clone();
        o.claim_fee -= n.claim_fee;
        o.ded_applied -= n.ded_applied;
        o.ins_pay_est -= n.ins_pay_est;
        o.ins_pay_amt -= n.ins_pay_amt;
        o.write_off -= n.write_off;
        self.db.update(&o, &orig)?;
        self.db.execute("DELETE FROM claimproc WHERE ClaimNum = ? AND IsTransfer != 0", (o.claim_num,))?;
        self.blue_book_sync(&[o.claim_num, n.claim_num])?;
        // The multi-visit groups: UpdateGroupForProc for every line of the patient's claims, then each claim goes back to
        // Waiting when none of its lines is in process. The window keeps its own claim (only the status may change); the
        // split claim is written whole from the copy made by InsertSplitClaim (Claims.Update).
        let win_status = v.claim.claim_status.clone();
        let all = self.db.select::<ClaimProc>("WHERE PatNum = ?", (v.patient.pat_num,))?;
        for c in all.iter().filter(|c| c.proc_num != 0) {
            if let Some(p) = self.db.select_one::<Procedure>(c.proc_num)? {
                self.update_group_for_proc(p.proc_num, p.proc_status)?;
            }
        }
        let mut orig_in_process = false;
        for c in all.iter().filter(|c| c.claim_num == o.claim_num) {
            orig_in_process |= self.pmv_proc_in_process(c.proc_num)?;
        }
        let mut split_in_process = false;
        for c in &sel {
            split_in_process |= self.pmv_proc_in_process(c.proc_num)?;
        }
        if !split_in_process && n.claim_status == "I" {
            n.claim_status = "W".into();
        }
        if let Some(db_now) = self.db.select_one::<Claim>(n.claim_num)? {
            self.db.update(&n, &db_now)?;
        }
        v.claim = self.db.select_one::<Claim>(o.claim_num)?.unwrap_or(o);
        v.claim.claim_status = if !orig_in_process && win_status == "I" { "W".into() } else { win_status };
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
        self.refresh_claim_rows(v)?;
        Ok(n.claim_num)
    }

    /// ClaimIsValid for a preauthorization: lines not in preauth status are set back, and Save stops.
    fn preauth_lines_back(&mut self, v: &mut ClaimView) -> Result<()> {
        let cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
        let mut changed = false;
        for c in cps {
            if c.status != ClaimProcStatus::Preauth {
                let mut n = c.clone();
                n.status = ClaimProcStatus::Preauth;
                self.cp_update(&mut n, &c, false)?;
                changed = true;
            }
        }
        if changed {
            // 24.3 keeps no blue book rows for preauthorizations.
            self.blue_book_delete_claims(&[v.claim.claim_num])?;
            v.claim_procs = self.db.select::<ClaimProc>("WHERE ClaimNum = ? ORDER BY LineNumber", (v.claim.claim_num,))?;
            self.refresh_claim_rows(v)?;
            return fail("Status of procedures was changed back to preauth to match status of claim.");
        }
        Ok(())
    }

    /// The family's plans for the patient (FormInsPlanSelectFam): sub, subscriber, carrier, effective, term.
    pub fn preauth_plan_choices(&mut self, pat_num: i64) -> Result<Vec<(InsSub, String, String, String, String)>> {
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let fam = self.db.select::<Patient>("WHERE Guarantor = ?", (pat.guarantor,))?;
        let pps = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,))?;
        let mut out = vec![];
        let subs = self.db.select::<InsSub>(&format!("WHERE Subscriber IN ({})", fam.iter().map(|p| p.pat_num.to_string()).collect::<Vec<_>>().join(",")), ())?;
        for sub in subs {
            if !pps.iter().any(|pp| pp.ins_sub_num == sub.ins_sub_num) {
                continue;
            }
            let who = fam.iter().find(|p| p.pat_num == sub.subscriber).map(|p| crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).unwrap_or_default();
            let plan = self.db.select_one::<InsPlan>(sub.plan_num)?.unwrap_or_default();
            let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
            let d = |x: chrono::NaiveDate| if chrono::Datelike::year(&x) < 1880 { String::new() } else { crate::format::short_date(x) };
            out.push((sub.clone(), who, carrier, d(sub.date_effective), d(sub.date_term)));
        }
        Ok(out)
    }

    /// The Treatment Plan module's preauthorizations (FillPreAuth): claim number, date sent, carrier, status.
    pub fn preauth_list(&mut self, pat_num: i64) -> Result<Vec<(i64, String, String, String)>> {
        let mut claims = self.db.select::<Claim>("WHERE PatNum = ? AND ClaimType = 'PreAuth' ORDER BY DateService, ClaimNum", (pat_num,))?;
        claims.sort_by(|a, b| a.date_sent.cmp(&b.date_sent));
        let mut out = vec![];
        for c in claims {
            let carrier = match self.db.select_one::<InsPlan>(c.plan_num)? {
                Some(p) => self.db.select_one::<Carrier>(p.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default(),
                None => "Unknown".into(),
            };
            out.push((c.claim_num, crate::format::short_date(c.date_sent), carrier, c.claim_status.clone()));
        }
        Ok(out)
    }

    /// PreAuth in the Treatment Plan module (ToolBarMainPreAuth_Click) for the selected procedures. `choice`: the
    /// plan and relationship picked when the patient has more than one plan (`preauth_plan_choices`); Ok(None)
    /// asks for it. Returns the new preauthorization's claim number; its window opens as new.
    pub fn preauth_create(&mut self, pat_num: i64, tp_status: TreatPlanStatus, procs_selected: &[i64], choice: Option<(i64, Relat)>) -> Result<Option<i64>> {
        self.require(EnumPermType::ClaimView)?;
        if self.db.pref("ClearinghouseDefaultDent")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) == 0 {
            return fail("No default dental clearinghouse defined.");
        }
        if self.db.pref("ShowFeatureMedicalInsurance")?.as_deref() == Some("1") && self.db.pref("ClearinghouseDefaultMed")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) == 0 {
            return fail("No default medical clearinghouse defined.");
        }
        if !matches!(tp_status, TreatPlanStatus::Active | TreatPlanStatus::Inactive) {
            return fail("You can only send a preauth from a current TP, not a saved TP.");
        }
        if procs_selected.is_empty() {
            return fail("Please select procedures first.");
        }
        let pps = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,))?;
        let (sub_num, relat) = match choice {
            Some(c) => c,
            None if pps.len() == 1 => (pps[0].ins_sub_num, pps[0].relationship),
            None => return Ok(None),
        };
        let Some(sub) = self.db.select_one::<InsSub>(sub_num)? else { return fail("Please select a plan first.") };
        let Some(plan) = self.db.select_one::<InsPlan>(sub.plan_num)? else { return fail("Please select a plan first.") };
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let all_cps = self.db.select::<ClaimProc>("WHERE PatNum = ?", (pat_num,))?;
        let codes: HashMap<i64, ProcedureCode> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c)).collect();
        let provs: HashMap<i64, Provider> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p)).collect();
        let is_sec = |n: i64| provs.get(&n).is_some_and(|p| p.is_secondary);
        let mut claim = Claim { pat_num, claim_status: "W".into(), date_sent: self.today(), plan_num: plan.plan_num, ins_sub_num: sub.ins_sub_num, claim_form: plan.claim_form_num, ..Default::default() };
        if plan.is_medical {
            claim.med_type = if self.db.pref("ClaimMedTypeIsInstWhenInsPlanIsMedical")?.as_deref() == Some("1") { EnumClaimMedType::Institutional } else { EnumClaimMedType::Medical };
        }
        let mut list: Vec<Procedure> = vec![];
        for n in procs_selected {
            let Some(p) = self.db.select_one::<Procedure>(*n)? else { continue };
            // Procedures.NoBillIns: the procedure's estimate for this plan.
            if all_cps.iter().any(|c| c.proc_num == p.proc_num && c.plan_num == plan.plan_num && c.no_bill_ins && matches!(c.status, ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate)) {
                return fail("Not allowed to send procedures to insurance that are marked 'Do not bill to ins'.");
            }
            if p.proc_num_lab != 0 {
                continue;
            }
            if claim.prov_treat == 0 {
                claim.prov_treat = p.prov_num;
            }
            if !is_sec(p.prov_num) {
                claim.prov_treat = p.prov_num;
            }
            // OrthoClaimMarkAsOrtho: a procedure whose code is in the first visible Orthodontics category's spans marks
            // the preauthorization as ortho.
            if !claim.is_ortho && self.db.pref("OrthoClaimMarkAsOrtho")?.as_deref() == Some("1") {
                let cat = self.db.select::<CovCat>("WHERE EbenefitCat = ? AND IsHidden = 0 ORDER BY CovOrder", (EbenefitCategory::Orthodontics.0,))?.into_iter().next();
                if let Some(cat) = cat {
                    let code = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default();
                    let spans = self.db.select::<CovSpan>("WHERE CovCatNum = ?", (cat.cov_cat_num,))?;
                    if spans.iter().any(|s| crate::format::compare_codes(&code, &s.from_code) != std::cmp::Ordering::Less && crate::format::compare_codes(&code, &s.to_code) != std::cmp::Ordering::Greater) {
                        claim.is_ortho = true;
                    }
                }
            }
            list.push(p);
        }
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let hide_public = self.db.pref("EasyHidePublicHealth")?.as_deref() == Some("1");
        let mut clinic = -1;
        let mut place = PlaceOfService::Office;
        for (i, p) in list.iter().enumerate() {
            if i == 0 {
                clinic = p.clinic_num;
                place = p.place_service;
                continue;
            }
            if clinics_on && clinic != p.clinic_num {
                return fail("All procedures do not have the same clinic.");
            }
            if !hide_public && p.place_service != place {
                return fail("All procedures do not have the same place of service.");
            }
        }
        match self.db.pref("ClaimZeroDollarProcBehavior")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) {
            1 if list.iter().any(|p| p.proc_fee == 0.0) => return not_built("The $0 procedure warning when making a preauthorization"),
            2 if list.iter().any(|p| p.proc_fee == 0.0) => return fail("You can't make a claim for a $0 procedure."),
            _ => {}
        }
        claim.clinic_num = if clinic > -1 { clinic } else { pat.clinic_num };
        if is_sec(claim.prov_treat) {
            claim.prov_treat = pat.pri_prov;
        }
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
        claim.claim_type = "PreAuth".into();
        claim.attached_flags = "Mail".into();
        claim.pat_relat = relat;
        claim.place_service = place;
        claim.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut claim)?;
        let mut claim = self.db.select_one::<Claim>(claim.claim_num)?.unwrap_or(claim);
        let before = claim.clone();
        let mut lines: Vec<ClaimProc> = vec![];
        let mut noted: Vec<i64> = vec![];
        for p in &list {
            let existing = all_cps.iter().find(|c| c.proc_num == p.proc_num && c.plan_num == plan.plan_num && c.ins_sub_num == sub.ins_sub_num && matches!(c.status, ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate));
            let code = codes.get(&p.code_num).cloned().unwrap_or_default();
            // ClaimProcs.CreateEst for a preauth (no insert yet).
            let mut c = ClaimProc {
                proc_num: p.proc_num,
                pat_num: p.pat_num,
                prov_num: p.prov_num,
                status: ClaimProcStatus::Preauth,
                plan_num: plan.plan_num,
                ins_sub_num: sub.ins_sub_num,
                allowed_override: -1.0,
                percentage: -1,
                percent_override: -1,
                copay_amt: -1.0,
                paid_other_ins: -1.0,
                ded_est: -1.0,
                ded_est_override: -1.0,
                ins_est_total: existing.map_or(0.0, |e| e.ins_pay_est),
                ins_est_total_override: -1.0,
                copay_override: -1.0,
                paid_other_ins_override: -1.0,
                write_off_est: -1.0,
                write_off_est_override: -1.0,
                clinic_num: p.clinic_num,
                claim_num: claim.claim_num,
                no_bill_ins: existing.is_some_and(|e| e.no_bill_ins),
                fee_billed: p.proc_fee,
                ..Default::default()
            };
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
            lines.push(c);
            if !noted.contains(&code.code_num) {
                if !claim.claim_note.is_empty() && !code.default_claim_note.is_empty() {
                    claim.claim_note += "\n";
                }
                claim.claim_note += &code.default_claim_note;
                noted.push(code.code_num);
            }
        }
        for (i, c) in lines.iter_mut().enumerate() {
            c.line_number = (i + 1) as u8;
            self.cp_insert(c)?;
        }
        // The note is kept on the claim object 24.3 passes to CalculateAndUpdate, which saves it.
        self.db.update(&claim, &before)?;
        let data = self.ins_data(pat_num)?;
        self.claim_calculate_and_update(claim.claim_num, &data)?;
        Ok(Some(claim.claim_num))
    }

    /// UpdateClaim alone (as Finalize Payment runs it before attaching), with its entry for sent or received claims.
    /// ClaimSnapshots.CreateClaimSnapshot (not the Service trigger): a snapshot per claim line (preauths, adjustments and
    /// estimates skipped) with its procedure's fee; one already made today for the same line and claim type is updated.
    pub(crate) fn claim_snapshots_write(&mut self, cps: &[ClaimProc], trigger: ClaimSnapshotTrigger, claim_type: &str) -> Result<()> {
        let today = self.today();
        for c in cps {
            if matches!(c.status, ClaimProcStatus::Preauth | ClaimProcStatus::Adjustment | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate) {
                continue;
            }
            let fee = if c.proc_num == 0 { 0.0 } else { self.db.select_one::<Procedure>(c.proc_num)?.map_or(0.0, |p| p.proc_fee) };
            let existing = self.db.select::<ClaimSnapshot>("WHERE ClaimProcNum = ? AND ProcNum = ? AND ClaimType = ? AND SnapshotTrigger != ?", (c.claim_proc_num, c.proc_num, claim_type, ClaimSnapshotTrigger::Service.0))?;
            let mut snap = existing.into_iter().find(|s| s.date_t_entry.date() == today).unwrap_or_default();
            let old = snap.clone();
            snap.proc_num = c.proc_num;
            snap.writeoff = c.write_off;
            snap.ins_pay_est = c.ins_est_total;
            snap.fee = fee;
            snap.claim_proc_num = c.claim_proc_num;
            snap.snapshot_trigger = trigger;
            snap.claim_type = claim_type.into();
            if old.claim_snapshot_num == 0 {
                self.db.insert(&mut snap)?;
            } else {
                self.db.update(&snap, &old)?;
            }
        }
        Ok(())
    }

    /// Carriers.DoConsolidateOrthoPayments: the carrier's setting, or the global OrthoInsPayConsolidated when it uses Global.
    fn consolidate_ortho(&mut self, plan_num: i64) -> Result<bool> {
        let Some(plan) = self.db.select_one::<InsPlan>(plan_num)? else { return Ok(false) };
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.unwrap_or_default();
        match carrier.ortho_ins_pay_consolidate.0 {
            0 => Ok(self.db.pref("OrthoInsPayConsolidated")?.as_deref() == Some("1")),
            v => Ok(v == 1),
        }
    }

    /// InsPlans.GetOrthoAutoProc: the plan's override, else OrthoAutoProcCodeNum.
    fn ortho_auto_code(&mut self, plan_num: i64) -> Result<i64> {
        let plan = self.db.select_one::<InsPlan>(plan_num)?.unwrap_or_default();
        if plan.ortho_auto_proc_code_num_override != 0 {
            return Ok(plan.ortho_auto_proc_code_num_override);
        }
        Ok(self.db.pref("OrthoAutoProcCodeNum")?.and_then(|x| x.parse().ok()).unwrap_or(0))
    }

    /// Every line of the claim is an ortho auto procedure (lines without a procedure count as code 0).
    fn claim_all_ortho_auto(&mut self, v: &ClaimView) -> Result<bool> {
        let auto = self.ortho_auto_code(v.claim.plan_num)?;
        for c in &v.claim_procs {
            let code = if c.proc_num == 0 { 0 } else { self.db.select_one::<Procedure>(c.proc_num)?.map_or(0, |p| p.code_num) };
            if code != auto {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// ClaimL.ClaimIsValid's ADDP check: with ClaimsValidateACN on, a claim on a plan whose group name contains "ADDP" must
    /// have an ACN number (ACN and at least five digits) in the window's note.
    fn claim_acn_check(&mut self, plan_num: i64, note: &str) -> Result<()> {
        if self.db.pref("ClaimsValidateACN")?.as_deref() != Some("1") {
            return Ok(());
        }
        if let Some(plan) = self.db.select_one::<InsPlan>(plan_num)? {
            if plan.group_name.contains("ADDP") && !regex::Regex::new("ACN[0-9]{5,}").unwrap().is_match(note) {
                return fail("For an ADDP claim, there must be an ACN number in the note.  Example format: ACN12345");
            }
        }
        Ok(())
    }

    fn claim_update_only(&mut self, v: &mut ClaimView, f: &ClaimFields) -> Result<()> {
        let parse = |t: &str| -> Result<Option<chrono::NaiveDate>> {
            if t.trim().is_empty() {
                return Ok(None);
            }
            crate::format::parse_short_date(t).map(Some).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))
        };
        let ds = match parse(&f.date_service)? {
            Some(d) => d,
            None if v.claim.claim_type == "PreAuth" => cd_model::table::MIN_DATE,
            None => return fail("Please enter a date of service"),
        };
        let dsent = parse(&f.date_sent)?;
        let sent_or_rec = f.status == "S" || f.status == "R";
        if sent_or_rec && dsent.is_none() {
            return fail("Please enter date sent.");
        }
        let drec = parse(&f.date_received)?;
        self.claim_acn_check(v.claim.plan_num, &f.note)?;
        let mut c = self.db.select_one::<Claim>(v.claim.claim_num)?.unwrap_or_else(|| v.claim.clone());
        let before = c.clone();
        c.date_service = ds;
        c.date_sent = dsent.unwrap_or(cd_model::table::MIN_DATE);
        c.claim_status = f.status.clone();
        if sent_or_rec && chrono::Datelike::year(&c.date_sent_orig) < 1880 {
            c.date_sent_orig = self.today();
        }
        c.date_received = drec.unwrap_or(cd_model::table::MIN_DATE);
        c.pat_relat = Relat(f.pat_relat);
        c.place_service = PlaceOfService(f.place_service);
        c.prov_treat = f.prov_treat;
        c.prov_bill = f.prov_bill;
        c.prior_authorization_number = f.prior_auth.clone();
        c.claim_note = f.note.clone();
        c.ref_num_string = f.ref_num.clone();
        if f.claim_identifier.trim().is_empty() {
            c.claim_identifier = format!("{}{}", replace_patient(&self.db.pref("ClaimIdPrefix")?.unwrap_or_default(), &v.patient), c.claim_num);
        } else {
            c.claim_identifier = f.claim_identifier.clone();
        }
        self.db.update(&c, &before)?;
        self.db.execute("DELETE FROM claimattach WHERE ClaimNum = ?", (c.claim_num,))?;
        // ClaimEdit.UpdateClaim: the procedures take the claim's place of service.
        let lines = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (c.claim_num,))?;
        for cp in &lines {
            if cp.proc_num == 0 {
                continue;
            }
            if let Some(p) = self.db.select_one::<Procedure>(cp.proc_num)? {
                if p.place_service != c.place_service {
                    let mut n = p.clone();
                    n.place_service = c.place_service;
                    self.db.update(&n, &p)?;
                }
            }
        }
        if sent_or_rec {
            let pat = v.patient.clone();
            let user = self.user.clone();
            let text = format!("{}, Date of service: {}", crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i), crate::format::short_date_raw(c.date_service));
            let perm = if v.old.claim_status == "S" || v.old.claim_status == "R" { EnumPermType::ClaimSentEdit } else { EnumPermType::ClaimEdit };
            security_log::write(&mut self.db, &user, perm, c.pat_num, &text, 0)?;
        }
        v.claim = c;
        Ok(())
    }

    /// The end of Finalize Payment: SaveCleanup (the claim's saved entry, and the received follow-ups).
    pub fn claim_finalize_done(&mut self, v: &mut ClaimView, stamp: chrono::NaiveDateTime) -> Result<()> {
        let pat = v.patient.clone();
        let user = self.user.clone();
        let text = if v.is_new { format!("New claim created for {},{}", pat.l_name, pat.f_name) } else { format!("Claim saved for {},{}", pat.l_name, pat.f_name) };
        self.blue_book_sync(&[v.claim.claim_num])?;
        let perm = if v.old.claim_status == "S" || v.old.claim_status == "R" { EnumPermType::ClaimSentEdit } else { EnumPermType::ClaimEdit };
        security_log::write_full(&mut self.db, &user, perm, pat.pat_num, &text, v.claim.claim_num, stamp)?;
        if v.old.claim_status != "S" && v.claim.claim_status == "S" {
            self.receive_as_no_payment_if_needed(v.claim.claim_num)?;
        }
        Ok(())
    }
}

/// ClaimProcs.ApplyAsTotalPayment: lines received, then the total spread first up to each line's estimate (capped at
/// its billed fee), then up to its procedure fee, newest payment date first; the rest on the first line.
fn apply_as_total_payment(arr: &mut [ClaimProc], total: f64, procs: &[Procedure]) {
    let mut idx: Vec<usize> = (0..arr.len()).filter(|i| !matches!(arr[*i].status, ClaimProcStatus::Supplemental | ClaimProcStatus::Received | ClaimProcStatus::CapComplete)).collect();
    // OrderByDescending is stable.
    idx.sort_by(|a, b| arr[*b].date_cp.cmp(&arr[*a].date_cp));
    let existing: f64 = idx.iter().filter(|i| arr[**i].proc_num == 0).map(|i| arr[*i].ins_pay_amt).sum();
    idx.retain(|i| arr[*i].proc_num != 0);
    if idx.is_empty() || total <= existing {
        return;
    }
    let mut remaining = total - existing;
    let supp: Vec<f64> = idx.iter().map(|i| arr.iter().filter(|x| x.status == ClaimProcStatus::Supplemental && x.line_number == arr[*i].line_number).map(|x| x.ins_pay_amt).sum()).collect();
    for c in arr.iter_mut() {
        if c.status == ClaimProcStatus::NotReceived {
            c.status = ClaimProcStatus::Received;
        }
    }
    for (k, i) in idx.iter().enumerate() {
        let c = &mut arr[*i];
        let prev = supp[k];
        if c.ins_pay_amt + prev >= c.ins_pay_est || c.ins_pay_est == 0.0 || c.ins_pay_est <= prev {
            continue;
        }
        let est = c.fee_billed.min(c.ins_pay_est);
        if remaining - (est - prev) <= 0.0 {
            c.ins_pay_amt += remaining;
            return;
        }
        let alloc = est - c.ins_pay_amt - prev;
        remaining -= alloc;
        c.ins_pay_amt += alloc;
    }
    for (k, i) in idx.iter().enumerate() {
        let c = &mut arr[*i];
        let prev = supp[k];
        let fee = procs.iter().find(|p| p.proc_num == c.proc_num).map_or(0.0, |p| p.proc_fee);
        if fee == 0.0 || c.ins_pay_amt + prev >= fee {
            continue;
        }
        if remaining - (fee - c.ins_pay_amt - prev) <= 0.0 {
            c.ins_pay_amt += remaining;
            return;
        }
        remaining -= fee - c.ins_pay_amt - prev;
        c.ins_pay_amt += fee - c.ins_pay_amt - prev;
    }
    // Anything left goes on the first line.
    if remaining >= 0.0 {
        arr[idx[0]].ins_pay_amt += remaining;
    }
}

/// A claim in the batch window's grids (ClaimPaySplit).
#[derive(Clone, Debug, Default)]
pub struct BatchClaim {
    pub claim_num: i64,
    pub pat_num: i64,
    pub date_claim: chrono::NaiveDate,
    pub clinic_desc: String,
    pub status: String,
    pub carrier: String,
    pub pat_name: String,
    pub fee_billed: f64,
    pub ins_pay_amt: f64,
    pub payment_row: i64,
    pub claim_identifier: String,
}

impl BatchClaim {
    /// The row as the grids show it.
    pub fn cells(&self, row_num: bool) -> Vec<String> {
        vec![
            if row_num { self.payment_row.to_string() } else { String::new() },
            crate::format::short_date_raw(self.date_claim),
            self.clinic_desc.clone(),
            match self.status.as_str() {
                "S" => "Sent".into(),
                "R" => "Received".into(),
                _ => "Unknown".into(),
            },
            self.carrier.clone(),
            self.pat_name.clone(),
            format!("{:.2}", self.fee_billed),
            format!("{:.2}", self.ins_pay_amt),
        ]
    }
}

/// The Batch Insurance list's rows (ClaimPayments.GetForDateRange).
#[derive(Clone, Debug)]
pub struct CheckRow {
    pub payment: ClaimPayment,
    pub cells: Vec<String>,
}

impl Session {
    /// Manage > Batch Insurance (FormClaimPayList): the checks dated in the range, with their pay group filter.
    pub fn check_list(&mut self, from: &str, to: &str, pay_group: i64) -> Result<Vec<CheckRow>> {
        self.check_list_clinic(from, to, pay_group, 0)
    }

    /// FormClaimPayList.FillGrid with comboClinic: 0 is All; with clinics on a Clinic column after PayGroup.
    pub fn check_list_clinic(&mut self, from: &str, to: &str, pay_group: i64, clinic_num: i64) -> Result<Vec<CheckRow>> {
        if !self.has_permission(EnumPermType::InsPayCreate)? && !self.has_permission(EnumPermType::InsPayEdit)? {
            return fail("Not authorized.\r\nA user with the SecurityAdmin permission must grant you access for:\r\nInsurance Payment Create or Insurance Payment Edit");
        }
        let d = |t: &str| crate::format::parse_short_date(t).unwrap_or(cd_model::table::MIN_DATE);
        let mut sql = String::from("WHERE CheckDate >= ? AND CheckDate <= ?");
        if clinic_num != 0 {
            sql += &format!(" AND ClinicNum = {clinic_num}");
        }
        if pay_group != 0 {
            sql += &format!(" AND PayGroup = {pay_group}");
        }
        sql += " ORDER BY CheckDate";
        let clinics_on = crate::clinics_more::on(&mut self.db)?;
        let checks = self.db.select::<ClaimPayment>(&sql, (d(from).format("%Y-%m-%d").to_string(), d(to).format("%Y-%m-%d").to_string()))?;
        let defs: HashMap<i64, String> = self.db.select::<Def>("", ())?.into_iter().map(|x| (x.def_num, x.item_name)).collect();
        let mut out = vec![];
        for c in checks {
            let scanned = !self.db.select::<EobAttach>("WHERE ClaimPaymentNum = ?", (c.claim_payment_num,))?.is_empty();
            let cells = vec![
                if chrono::Datelike::year(&c.check_date) < 1800 { String::new() } else { crate::format::short_date(c.check_date) },
                defs.get(&c.pay_type).cloned().unwrap_or_default(),
                crate::format::currency(c.check_amt),
                if c.is_partial { "X".into() } else { String::new() },
                c.carrier_name.clone(),
                defs.get(&c.pay_group).cloned().unwrap_or_default(),
                c.note.clone(),
                if scanned { "X".into() } else { String::new() },
            ];
            let mut cells = cells;
            if clinics_on {
                cells.insert(6, crate::clinics::abbr(&mut self.db, c.clinic_num)?);
            }
            out.push(CheckRow { payment: c, cells });
        }
        Ok(out)
    }

    /// Add in Batch Insurance: a new check (not saved until the check window's Save).
    pub fn check_new(&mut self) -> Result<CheckView> {
        self.require(EnumPermType::InsPayCreate)?;
        // FormClaimPayList's Add: the computer's date (DateTime.Now), not the server's.
        // ClinicNum = Clinics.ClinicNum (the current clinic; 0 without clinics).
        let clinic_num = if crate::clinics_more::on(&mut self.db)? { crate::clinics::current() } else { 0 };
        let cp = ClaimPayment { check_date: self.today(), is_partial: true, clinic_num, ..Default::default() };
        let mut v = self.check_view(cp)?;
        v.mode = CheckMode::New;
        Ok(v)
    }

    /// The check of a batch (its window opened from the list or the batch window's Edit).
    pub fn check_open(&mut self, claim_payment_num: i64, mode: CheckMode) -> Result<CheckView> {
        let Some(cp) = self.db.select_one::<ClaimPayment>(claim_payment_num)? else { return fail("Claim payment does not exist.") };
        let mut v = self.check_view(cp)?;
        v.mode = mode;
        Ok(v)
    }

    /// The batch window's attached claims (Claims.GetAttachedToPayment), their payment rows renumbered 1, 2, 3...
    pub fn batch_attached(&mut self, claim_payment_num: i64) -> Result<Vec<BatchClaim>> {
        let mut out = self.attached_rows(claim_payment_num)?;
        for (i, c) in out.iter_mut().enumerate() {
            if c.payment_row != i as i64 + 1 {
                c.payment_row = i as i64 + 1;
                self.db.execute("UPDATE claimproc SET PaymentRow = ? WHERE ClaimNum = ? AND ClaimPaymentNum = ?", (c.payment_row, c.claim_num, claim_payment_num))?;
            }
        }
        Ok(out)
    }

    /// Claims.GetAttachedToPayment: lines on a missing claim, patient or plan don't count.
    fn attached_rows(&mut self, claim_payment_num: i64) -> Result<Vec<BatchClaim>> {
        // 24.3's text exactly: the GROUP BY with a bare PaymentRow orders ties by MariaDB's plan for this query.
        let rows = self.db.rows(
            &format!(
                "SELECT claim.DateService,claim.ProvTreat,CONCAT(patient.LName,', ',patient.FName) patName_,carrier.CarrierName,ClaimFee feeBilled_,SUM(claimproc.InsPayAmt) insPayAmt_,claim.ClaimNum,claim.ClaimStatus,\
                 claimproc.ClaimPaymentNum,clinic.Description,claim.PatNum,claim.ClaimIdentifier,PaymentRow  FROM claim,patient,insplan,carrier,claimproc LEFT JOIN clinic ON clinic.ClinicNum = claimproc.ClinicNum \
                 WHERE claimproc.ClaimNum = claim.ClaimNum AND patient.PatNum = claim.PatNum AND insplan.PlanNum = claim.PlanNum \
                 AND insplan.CarrierNum = carrier.CarrierNum AND claimproc.ClaimPaymentNum = {claim_payment_num} GROUP BY claim.ClaimNum ORDER BY claimproc.PaymentRow"
            ),
            (),
        )?;
        // Columns in 24.3's order; batch_claim takes them in its own.
        Ok(rows
            .iter()
            .map(|r| {
                let v = vec![r[0].clone(), r[2].clone(), r[3].clone(), r[4].clone(), r[5].clone(), r[6].clone(), r[7].clone(), r[9].clone(), r[10].clone(), r[11].clone(), r[12].clone()];
                batch_claim(&v)
            })
            .collect())
    }

    /// The outstanding claims (Claims.GetOutstandingClaims) for a carrier name typed (part of the name).
    pub fn batch_outstanding(&mut self, carrier: &str) -> Result<Vec<BatchClaim>> {
        let days: i64 = self.db.pref("ClaimPaymentNoShowZeroDate")?.and_then(|x| x.parse().ok()).unwrap_or(-1);
        let after = if days >= 0 { Some(self.today() - chrono::Duration::days(days)) } else { None };
        let date_or = after.map_or(String::new(), |d| format!(" OR claimproc.DateCP>='{}'", d.format("%Y-%m-%d")));
        let carrier_where = if carrier.is_empty() { String::new() } else { format!("WHERE carrier.CarrierName LIKE '%{}%'", carrier.replace('\\', "\\\\").replace('\'', "\\'")) };
        let attached_cond = if after.is_some() { String::new() } else { " AND ClaimStatus='S'".into() };
        let sql = format!(
            "SELECT outstanding.DateService,CONCAT(patient.LName,', ',patient.FName) AS patName_,outstanding.CarrierName,outstanding.feeBilled_,outstanding.insPayAmt_,\
             outstanding.ClaimNum,outstanding.ClaimStatus,'' AS Description,outstanding.PatNum,outstanding.ClaimIdentifier,0 FROM (\
             SELECT * FROM (SELECT claim.DateService,claim.ProvTreat,carrierA.CarrierName,claim.ClaimFee feeBilled_,claim.ClaimStatus,\
             SUM(claimproc.InsPayAmt) insPayAmt_,claim.ClaimNum,claim.ClinicNum,claim.PatNum,\
             SUM(CASE WHEN claimproc.ClaimPaymentNum=0 THEN 0 ELSE 1 END) AttachedCount,\
             SUM(CASE WHEN claimproc.ClaimPaymentNum=0 AND claimproc.InsPayAmt!=0 THEN 1 ELSE 0 END) UnattachedPayCount,claim.ClaimIdentifier \
             FROM (SELECT insplan.PlanNum,carrier.CarrierName FROM carrier INNER JOIN insplan ON carrier.CarrierNum=insplan.CarrierNum {carrier_where}) carrierA \
             INNER JOIN claim ON carrierA.PlanNum=claim.PlanNum AND claim.ClaimType!='PreAuth' \
             INNER JOIN claimproc ON claimproc.ClaimNum=claim.ClaimNum \
             WHERE claimproc.IsTransfer=0 AND (claim.ClaimStatus='S' OR (claim.ClaimStatus='R' AND (claimproc.InsPayAmt!=0{date_or}))) GROUP BY claim.ClaimNum\
             ) outstanding WHERE UnattachedPayCount > 0 OR (AttachedCount=0{attached_cond})) outstanding \
             INNER JOIN patient ON patient.PatNum = outstanding.PatNum"
        );
        // With clinics on and any clinic, the clinic's description (IFNULL(clinic.Description,'')).
        let sql = if crate::clinics_more::on(&mut self.db)? && !crate::clinics::all(&mut self.db)?.is_empty() {
            sql.replacen("'' AS Description", "IFNULL(clinic.Description,'') AS Description", 1) + " LEFT JOIN clinic ON clinic.ClinicNum = outstanding.ClinicNum"
        } else {
            sql
        };
        let mut out: Vec<BatchClaim> = self.db.rows(&sql, ())?.iter().map(batch_claim).collect();
        // OrderByDescending(starts with the name typed).ThenBy(carrier).ThenBy(patient), stable.
        out.sort_by(|a, b| b.carrier.starts_with(carrier).cmp(&a.carrier.starts_with(carrier)).then(a.carrier.cmp(&b.carrier)).then(a.pat_name.cmp(&b.pat_name)));
        Ok(out)
    }

    /// Attach (butAttach_Click): each selected claim's paid lines go on the check, numbered after the attached ones.
    /// Ok(true) when some claim had no received payments to attach.
    pub fn batch_attach(&mut self, cp: &ClaimPayment, claims: &[i64], attached_count: usize) -> Result<bool> {
        if claims.is_empty() {
            return fail("Please select at least one paid claim from the Outstanding Claims grid below.");
        }
        let mut row = attached_count as i64;
        let mut none = false;
        for c in claims {
            // ClaimProcs.AttachToPayment (the row counts from the attached rows, 24.3 passes the count before adding).
            let n = self.db.execute(
                &format!(
                    "UPDATE claimproc SET ClaimPaymentNum = ?, DateCP = ?, PaymentRow = ?, DateInsFinalized = (CASE DateInsFinalized WHEN '0001-01-01' THEN NOW() ELSE DateInsFinalized END) \
                     WHERE ClaimNum = ? AND Status IN ({},{},{},{}) AND ClaimPaymentNum = 0 AND IsTransfer = 0",
                    ClaimProcStatus::Received.0,
                    ClaimProcStatus::Supplemental.0,
                    ClaimProcStatus::CapComplete.0,
                    ClaimProcStatus::CapClaim.0
                ),
                (cp.claim_payment_num, cp.check_date.format("%Y-%m-%d").to_string(), row, *c),
            )?;
            if n > 0 {
                row += 1;
            } else {
                none = true;
            }
        }
        Ok(none)
    }

    /// Detach (butDetach_Click) after "Remove selected claims from this check?" (OK).
    pub fn batch_detach(&mut self, cp: &ClaimPayment, claims: &[i64]) -> Result<()> {
        if claims.is_empty() {
            return fail("Please select a claim from the attached claims grid above.");
        }
        let list = claims.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(
            &format!("UPDATE claimproc SET DateInsFinalized='0001-01-01' WHERE ClaimPaymentNum = ? AND (SELECT DATE(SecDateEntry) FROM claimpayment WHERE ClaimPaymentNum = ?)=CURDATE() AND ClaimNum IN({list})"),
            (cp.claim_payment_num, cp.claim_payment_num),
        )?;
        self.db.execute(&format!("UPDATE claimproc SET ClaimPaymentNum=0, PaymentRow=0 WHERE ClaimNum IN ({list}) AND ClaimPaymentNum = ?"), (cp.claim_payment_num,))?;
        Ok(())
    }

    /// Up and Down: the attached claim at `index` swaps rows with its neighbor.
    pub fn batch_move(&mut self, cp: &ClaimPayment, attached: &[BatchClaim], index: usize, up: bool) -> Result<()> {
        let other = if up {
            if index == 0 {
                return Ok(());
            }
            index - 1
        } else {
            if index + 1 >= attached.len() {
                return Ok(());
            }
            index + 1
        };
        let set = |s: &mut Session, claim: i64, row: usize| s.db.execute("UPDATE claimproc SET PaymentRow = ? WHERE ClaimNum = ? AND ClaimPaymentNum = ?", (row as i64, claim, cp.claim_payment_num));
        set(self, attached[other].claim_num, index + 1)?;
        set(self, attached[index].claim_num, other + 1)?;
        Ok(())
    }

    /// Delete in the batch window after "Delete this insurance check?" (OK): ClaimPayments.Delete and its entry.
    pub fn batch_delete(&mut self, cp: &ClaimPayment) -> Result<()> {
        self.claim_payment_delete_pub(cp.claim_payment_num)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::InsPayEdit, 0, &format!("Claim Payment Deleted: {}", cp.claim_payment_num), 0)
    }

    /// Closing the batch window from Batch Insurance (Save or Close; FormClaimPayBatch_FormClosing): a partial check
    /// whose amount matches its claims stops being partial; a locked one that doesn't match asks first. `save`:
    /// Save was clicked (its checks first). Ok(Some(question)) to ask "Amounts do not match.  Continue anyway?";
    /// the second value is the secondary claims message 24.3 shows, if any.
    pub fn batch_close(&mut self, claim_payment_num: i64, save: bool, mismatch_ok: bool) -> Result<(Option<String>, Option<String>)> {
        let Some(p) = self.db.select_one::<ClaimPayment>(claim_payment_num)? else { return fail("Payment has been deleted in another instance of the program, please close and re-open.") };
        let attached = self.batch_attached(claim_payment_num)?;
        let total: f64 = attached.iter().map(|c| c.ins_pay_amt).sum();
        let r = |x: f64| (x * 100.0).round() / 100.0;
        let equal = (r(p.check_amt) - r(total)).abs() < 0.0000001;
        if save {
            if !equal {
                return fail("Amounts do not match.");
            }
            if attached.is_empty() {
                return fail("At least one claim must be attached to this insurance payment.");
            }
            let future = self.db.pref("AllowFutureInsPayments")?.as_deref() == Some("1") || self.db.pref("FutureTransDatesAllowed")?.as_deref() == Some("1");
            if !future && p.check_date > self.db.now()?.date() {
                return fail("Insurance Payment Date must not be a future date.");
            }
        }
        let mut secondary = None;
        if p.is_partial {
            if equal {
                if !attached.is_empty() && self.db.pref("PromptForSecondaryClaim")?.as_deref() != Some("1") {
                    secondary = self.batch_secondary_message(&attached)?;
                }
                let mut n = p.clone();
                n.is_partial = false;
                self.db.update(&n, &p)?;
            }
        } else if !equal && !mismatch_ok {
            return Ok((Some("Amounts do not match.  Continue anyway?".into()), None));
        }
        if self.db.pref("AgingCalculateOnBatchClaimReceipt")?.as_deref() == Some("1") {
            let mut guars: Vec<i64> = vec![];
            for c in &attached {
                let g = self.db.select_one::<Patient>(c.pat_num)?.map_or(0, |x| x.guarantor);
                if !guars.contains(&g) {
                    guars.push(g);
                }
            }
            for g in guars {
                self.compute_aging(g)?;
            }
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::InsPayEdit, 0, &format!("Claim Payment: {claim_payment_num}"), 0)?;
        Ok((None, secondary))
    }

    /// ShowSecondaryClaims: the patients of the check's claims with secondary claims (Claims.GetSecondaryClaims).
    fn batch_secondary_message(&mut self, attached: &[BatchClaim]) -> Result<Option<String>> {
        let nums = attached.iter().map(|c| c.claim_num.to_string()).collect::<Vec<_>>().join(",");
        let procs: Vec<String> = self.db.rows(&format!("SELECT DISTINCT ProcNum FROM claimproc WHERE ClaimNum IN ({nums}) AND ProcNum!=0"), ())?.iter().map(|r| r[0].as_i64().to_string()).collect();
        if procs.is_empty() {
            return Ok(None);
        }
        let rows = self.db.rows(
            &format!(
                "SELECT claimproc.PatNum,claimproc.ProcDate FROM claimproc JOIN claim ON claimproc.ClaimNum=claim.ClaimNum WHERE ProcNum IN ({}) AND claimproc.ClaimNum NOT IN ({nums}) AND ClaimType = 'S' GROUP BY claimproc.ClaimNum,claimproc.PatNum,claimproc.ProcDate",
                procs.join(",")
            ),
            (),
        )?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut msg = String::from("Some of the payments have secondary claims: \r\nDate of Service | PatNum | Patient Name");
        for r in rows {
            let pat = self.db.select_one::<Patient>(r[0].as_i64())?.unwrap_or_default();
            msg += &format!("\r\n{} | {} | {}", crate::format::short_date_raw(r[1].as_date()), pat.pat_num, crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i));
        }
        msg += "\r\n\r\nPrint this list, then use it to review and send secondary claims.";
        Ok(Some(msg))
    }

    pub(crate) fn claim_payment_delete_pub(&mut self, num: i64) -> Result<()> {
        self.claim_payment_delete(num)
    }
}

fn batch_claim(r: &Vec<cd_model::table::Val>) -> BatchClaim {
    BatchClaim {
        date_claim: r[0].as_date(),
        pat_name: r[1].as_str(),
        carrier: r[2].as_str(),
        fee_billed: r[3].as_f64(),
        ins_pay_amt: r[4].as_f64(),
        claim_num: r[5].as_i64(),
        status: r[6].as_str(),
        clinic_desc: r[7].as_str(),
        pat_num: r[8].as_i64(),
        claim_identifier: r[9].as_str(),
        payment_row: r[10].as_i64(),
    }
}
