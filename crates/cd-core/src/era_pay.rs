//! Entering payments from an ERA: the claim double-click (FormEtrans835Edit.gridClaimDetails_CellDoubleClick,
//! EtransL.ImportEraClaimData), the payment window (FormEtrans835ClaimPay), Auto Process (Etranss.TryAutoProcessEraEob
//! and EraAutomationResult), Batch (EtransL.FinalizeBatchPayment, Etranss.TryFinalizeBatchPayment) and the fully
//! automatic processing on import (Etranss.TryAutoProcessEras).
use crate::security_log;
use crate::x835::{dec_from_f64, Attach, Era, EraProc, EraView, ShortClaimProc};
use crate::{fail, Result, Session};
use cd_model::*;
use rust_decimal::prelude::*;

/// Hx835_ShortClaimProc from a claimproc.
fn short(c: &ClaimProc) -> ShortClaimProc {
    ShortClaimProc {
        claim_proc_num: c.claim_proc_num,
        proc_num: c.proc_num,
        claim_num: c.claim_num,
        fee_billed: c.fee_billed,
        ins_pay_est: c.ins_pay_est,
        ded_applied: c.ded_applied,
        status: c.status,
        ins_pay_amt: c.ins_pay_amt,
        write_off: c.write_off,
        write_off_est: c.write_off_est,
        write_off_est_override: c.write_off_est_override,
        code_sent: c.code_sent.clone(),
        allowed_override: c.allowed_override,
        sec_date_entry: c.sec_date_entry,
    }
}

fn to_f64(d: Decimal) -> f64 {
    d.to_f64().unwrap_or(0.0)
}

/// Math.Round(x, 2, MidpointRounding.AwayFromZero) == 0.
fn rounds_to_zero(x: f64) -> bool {
    let d = dec_from_f64(x).round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    d.is_zero()
}

/// Hx835_Claim.GetPaymentsForClaimProcs: for each claimproc, the ERA procedures paying it (by ProcNum, then by
/// fee and code), taken out of `unassigned`.
pub(crate) fn payments_for_claim_procs(cps: &[ClaimProc], unassigned: &mut Vec<EraProc>) -> Vec<Vec<EraProc>> {
    let mut out: Vec<Vec<EraProc>> = vec![];
    for c in cps {
        let mut m = vec![];
        let mut j = unassigned.len();
        while j > 0 {
            j -= 1;
            if unassigned[j].proc_num != c.proc_num {
                continue;
            }
            m.push(unassigned.remove(j));
        }
        out.push(m);
    }
    for (i, c) in cps.iter().enumerate() {
        if !out[i].is_empty() {
            continue;
        }
        if let Some(j) = unassigned.iter().position(|p| p.proc_fee == dec_from_f64(c.fee_billed) && p.proc_code_billed == c.code_sent) {
            out[i].push(unassigned.remove(j));
        }
    }
    out
}

/// EraAutomationResult: what automatic processing of one EOB did.
#[derive(Clone, Debug, Default)]
pub struct AutoResult {
    pub payer_name: String,
    pub date_time_trans: chrono::NaiveDateTime,
    pub ins_paid: Decimal,
    pub transaction_number: usize,
    pub transaction_count: usize,
    pub count_claims_processed: usize,
    pub count_claims_already_processed: usize,
    pub pat_names_without_claim_match: Vec<String>,
    pub claim_errors: Vec<String>,
    pub is_payment_finalized: bool,
    pub payment_finalization_error: String,
    pub did_era_start_as_finalized: bool,
    pub count_processed_claims_with_name_mismatch: usize,
}

impl AutoResult {
    pub fn are_all_claims_received(&self) -> bool {
        self.pat_names_without_claim_match.is_empty() && self.claim_errors.is_empty()
    }

    pub fn status(&self) -> X835Status {
        if self.count_claims_processed + self.count_claims_already_processed > 0 && !self.are_all_claims_received() {
            X835Status::Partial
        } else if self.are_all_claims_received() && !self.is_payment_finalized {
            X835Status::NotFinalized
        } else if self.are_all_claims_received() && self.is_payment_finalized {
            X835Status::Finalized
        } else {
            X835Status::Unprocessed
        }
    }

    fn add_claim_error(&mut self, pat: &Patient, msg: &str) {
        let name = crate::format::name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i);
        self.claim_errors.push(format!("{name}\r\nErrors For Claim:\r\n{msg}"));
    }

    fn claim_errors_message(&self, single: bool) -> String {
        let mut s = String::new();
        if single {
            if !self.pat_names_without_claim_match.is_empty() {
                s += "Claims could not be matched to payments for these patients:\r\n";
                for n in &self.pat_names_without_claim_match {
                    s += &format!("{n}\r\n");
                }
                s += "\r\n";
            }
            if !self.claim_errors.is_empty() {
                s += "Claims were matched to payments for these patients but could not be processed:\r\n";
                for e in &self.claim_errors {
                    s += &format!("{e}\r\n");
                }
            }
        } else {
            if !self.claim_errors.is_empty() {
                s += &format!("Claims that could not be processed: {}\r\n", self.claim_errors.len());
            }
            if !self.pat_names_without_claim_match.is_empty() {
                s += &format!("Payments that we could not match to a claim: {}\r\n", self.pat_names_without_claim_match.len());
            }
        }
        s
    }

    /// EraAutomationResult.CreateMessage.
    pub fn message(list: &[AutoResult], single: bool) -> String {
        let mut s = String::new();
        let processed: usize = list.iter().map(|x| x.count_claims_processed).sum();
        s += &format!("Claims Processed Successfully: {processed}\r\n");
        let finalized = list.iter().filter(|x| x.is_payment_finalized).count();
        if single && finalized == 1 {
            s += "Payment Finalized Successfully.\r\n";
        } else if !single {
            s += &format!("Payments Finalized: {finalized}\r\n");
        }
        for r in list {
            if r.status() == X835Status::Finalized {
                continue;
            }
            if !single {
                s += "\r\n";
                s += &format!("ERA Carrier Name: {}\r\n", r.payer_name);
                s += &format!("ERA Date: {}\r\n", r.date_time_trans.format("%-m/%-d/%Y %-I:%M:%S %p"));
                s += &format!("ERA Amount: {}\r\n", r.ins_paid);
                if r.transaction_count > 1 {
                    s += &format!("ERA Transaction {} of {}\r\n", r.transaction_number, r.transaction_count);
                }
            }
            if r.did_era_start_as_finalized {
                s += "The ERA does not have an Unprocessed, Partial, or NotFinalized Status so it could not be processed.\r\n";
                continue;
            }
            if r.claim_errors.is_empty() && r.pat_names_without_claim_match.is_empty() && !r.is_payment_finalized {
                s += &format!("{}\r\n", r.payment_finalization_error);
            } else {
                s += &r.claim_errors_message(single);
            }
        }
        s
    }

    /// EraAutomationResult.CreateEtransNote.
    pub fn etrans_note(status: X835Status, note: &str, mismatches: usize, today: chrono::NaiveDate) -> String {
        let note = if note.trim().is_empty() { String::new() } else { format!("\r\n{note}") };
        let mut a = if status == X835Status::Finalized { "Automatically received on".to_string() } else { "Automatic processing attempted on".to_string() };
        a += &format!(" {}", crate::format::short_date_raw(today));
        let mm = match mismatches {
            0 => String::new(),
            1 => "\r\n1 claim was processed with a mismatched name.".to_string(),
            n => format!("\r\n{n} claims were processed with mismatched names."),
        };
        a + &mm + &note
    }
}

/// One line of the ERA payment window: the claimproc and whether it was made or changed for this payment
/// (ClaimProc.IsNew in 24.3).
#[derive(Clone, Debug, Default)]
pub struct PayLine {
    pub cp: ClaimProc,
    pub is_new: bool,
}

/// FormEtrans835ClaimPay: the claim's lines as TryImportEraClaimData filled them.
#[derive(Clone, Debug)]
pub struct EraPay {
    /// The ERA claim (index in the ERA) and the other not detached claims of its split.
    pub index: usize,
    pub split_indexes: Vec<usize>,
    pub claim: Claim,
    pub patient: Patient,
    pub plan: InsPlan,
    pub is_supplemental: bool,
    pub is_reversal: bool,
    pub is_preauth: bool,
    pub is_split: bool,
    /// ListClaimProcs.
    pub lines: Vec<PayLine>,
    /// The claim's lines before the payment (listClaimProcsForClaim): Cancel deletes what was inserted since.
    pub before: Vec<ClaimProc>,
    /// _listClaimProcsOld: the lines as the window opened.
    pub olds: Vec<ClaimProc>,
    /// The EOB totals boxes.
    pub eob_claim_fee: String,
    pub eob_ded: String,
    pub eob_allowed: String,
    pub eob_ins_pay: String,
    /// checkIncludeWOPercCoPay and whether it shows.
    pub include_wo: bool,
    pub show_include_wo: bool,
    /// What the editable cells hold, by line: deduct, allowed, ins pay (estimate for preauths), write-off, remarks.
    pub cells: Vec<[String; 5]>,
}

impl EraPay {
    /// The lines the grid shows (FillGridProcedures' skips for supplemental payments).
    pub fn shown(&self) -> Vec<usize> {
        (0..self.lines.len())
            .filter(|&i| {
                let l = &self.lines[i];
                let c = &l.cp;
                !(self.is_supplemental
                    && ((c.status == ClaimProcStatus::Received && c.proc_num != 0)
                        || (c.status == ClaimProcStatus::Received && c.proc_num == 0 && !l.is_new)
                        || (c.status == ClaimProcStatus::Supplemental && !l.is_new)))
            })
            .collect()
    }

    /// Rows shown in bold (the procedures of this split claim).
    pub fn bold(&self, i: usize) -> bool {
        self.is_split && matches!(self.lines[i].cp.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental) && self.lines[i].is_new
    }

    /// Fills the editable cells from the lines (FillGridProcedures).
    pub fn fill_cells(&mut self) {
        let wo = self.include_wo;
        self.cells = self
            .lines
            .iter()
            .map(|l| {
                let c = &l.cp;
                [
                    format!("{:.2}", c.ded_applied),
                    if c.allowed_override == -1.0 { String::new() } else { format!("{:.2}", c.allowed_override) },
                    format!("{:.2}", if c.status == ClaimProcStatus::Preauth { c.ins_pay_est } else { c.ins_pay_amt }),
                    format!("{:.2}", if wo { c.write_off } else { 0.0 }),
                    c.remarks.clone(),
                ]
            })
            .collect();
    }

    /// FillTotals: claim fee, deductible, allowed, ins pay, write-off over the shown rows.
    pub fn totals(&self) -> [String; 5] {
        let p = |t: &str| t.trim().parse::<f64>().unwrap_or(0.0);
        let (mut fee, mut ded, mut allowed, mut ins, mut wo) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in self.shown() {
            fee += self.lines[i].cp.fee_billed;
            ded += p(&self.cells[i][0]);
            allowed += p(&self.cells[i][1]);
            ins += p(&self.cells[i][2]);
            wo += p(&self.cells[i][3]);
        }
        [format!("{fee:.2}"), format!("{ded:.2}"), format!("{allowed:.2}"), format!("{ins:.2}"), format!("{wo:.2}")]
    }
}

/// What double-clicking a claim of the ERA leads to.
#[derive(Clone, Debug)]
pub enum EraClaimOpen {
    /// The claim is not found: the claim picker (FormEtrans835ClaimSelect) opens.
    NoClaim,
    /// Already processed: the claim window opens (when the user may view claims).
    Claim(i64),
    /// The payment can be entered: first "You are about to post supplemental payments..." when `supplemental`, then a
    /// pick among `pay_plans` when there are several.
    Pay { claim_num: i64, supplemental: bool, pay_plans: Vec<crate::claims::InsPayPlanRow>, single_pay_plan: i64 },
    /// The EOB only (no permission to create insurance payments).
    Eob,
}

/// FormEtrans835ClaimSelect.
#[derive(Clone, Debug, Default)]
pub struct ClaimSelect {
    pub era_index: usize,
    pub pat_num: i64,
    /// The patient box (blank with a "Patient not found" error when none was found).
    pub patient: String,
    /// The title's " - Pick Original Claim for this Claim Reversal" / "...Split Claim" and the split claims label.
    pub reversal: bool,
    pub split: bool,
    pub fee: String,
    pub from: String,
    pub to: String,
    pub clinics_on: bool,
    pub claims: Vec<Claim>,
    /// Date Service, Carrier, Status, [Clinic], ClaimFee.
    pub rows: Vec<Vec<String>>,
    /// Red and bold.
    pub highlighted: Vec<bool>,
    pub selected: Option<usize>,
    /// ProcCode, ProcFee, ProcStatus, IsMatch, EraCode, EraFee; colour 0 black, 1 red (bold), 2 green (bold).
    pub details: Vec<(Vec<String>, u8)>,
    matched: Vec<f64>,
    unmatched_era: usize,
}

/// butOK_Click's outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimSelectOk {
    /// "Claim fee on claim does not match ERA. Continue anyway?" (OK/Cancel).
    AskFee,
    /// "Date of service on claim does not match service date range on ERA. Continue anyway?" (OK/Cancel).
    AskDate,
    Picked(i64),
}

/// ClaimStatus's description (Claims.GetClaimStatusEnumFromCurClaim; anything else is Unsent).
pub fn claim_status_description(status: &str) -> &'static str {
    match status {
        "H" => "Hold Until Pri Received",
        "W" => "Waiting to Send",
        "P" => "Probably Sent",
        "S" => "Sent - Verified",
        "R" => "Received",
        "I" => "Hold for In Process",
        _ => "Unsent",
    }
}

/// The payment window's Save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EraPaySave {
    /// Saved: the unsent secondary claims 24.3 offers to set waiting to send (when that prompt applies).
    Done { secondaries: Vec<i64> },
    /// "Remaining amount is negative..." (OK/Cancel).
    AskCredits(String),
    /// "Some of the EOB totals do not match the totals entered.  Continue?" (Yes/No).
    AskTotals,
    /// "Save the allowed amounts to the allowed fee schedule?" (Yes/No).
    AskAllowed(String),
}

/// The answers given so far to the payment window's Save questions.
#[derive(Clone, Copy, Debug, Default)]
pub struct EraPayAnswers {
    pub credits_ok: bool,
    pub totals_ok: bool,
    pub allowed: Option<bool>,
}

/// Batch's question when preauths of the ERA are neither attached nor detached.
pub const PREAUTH_QUESTION: &str = "There are preauths that have not been attached to an internal claim or have not been detached from the ERA.  Would you like to automatically detach and ignore these preauths?";

/// EtransL.FinalizeBatchPayment's stops and questions.
#[derive(Clone, Debug)]
pub enum EraBatch {
    /// "There are preauths that have not been attached..." (Yes/No).
    AskPreauths,
    /// A message (OK); nothing finalized.
    Message(String),
    /// The insurance check inserted: the check window opens (then batch insurance).
    Check(crate::claims::CheckView),
}

impl Session {
    fn pref_i(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0))
    }

    fn pref_b(&mut self, name: &str) -> Result<bool> {
        Ok(self.db.pref(name)?.as_deref() == Some("1"))
    }

    /// Carrier.GetEraAutomationMode.
    fn carrier_era_mode(&mut self, carrier_num: i64) -> Result<i64> {
        let o = self.db.select_one::<Carrier>(carrier_num)?.map(|c| c.era_automation_override.0).unwrap_or(0);
        if o == 0 {
            return self.pref_i("EraAutomationBehavior");
        }
        Ok(o)
    }

    /// X835.GetInsurancePaymentTypeDefNum.
    pub(crate) fn era_payment_type(&mut self, code: &str) -> Result<i64> {
        let default = self.pref_i("EraDefaultPaymentType")?;
        let (pref, name) = match code {
            "CHK" => ("EraChkPaymentType", "Check"),
            "ACH" => ("EraAchPaymentType", "EFT"),
            "FWT" => ("EraFwtPaymentType", "Wired"),
            _ => return Ok(default),
        };
        let n = self.pref_i(pref)?;
        if n != 0 {
            return Ok(n);
        }
        if default != 0 {
            return Ok(default);
        }
        // Defs.GetByExactName(InsurancePaymentType, name, isShort): the first visible definition with that name.
        Ok(self
            .db
            .rows("SELECT DefNum FROM definition WHERE Category=? AND ItemName=? AND IsHidden=0 ORDER BY ItemOrder", (DefCat::InsurancePaymentType.0, name.to_string()))?
            .first()
            .map_or(0, |r| r[0].as_i64()))
    }

    /// The claims attached or matched to the ERA (X835.RefreshClaims).
    fn era_db_claims(&mut self, era: &Era) -> Result<Vec<Claim>> {
        let nums: Vec<String> = era.claims.iter().filter(|c| c.claim_num != 0).map(|c| c.claim_num.to_string()).collect();
        if nums.is_empty() {
            return Ok(vec![]);
        }
        Ok(self.db.select::<Claim>(&format!("WHERE ClaimNum IN ({})", nums.join(",")), ())?)
    }

    /// ClaimProcs.CreateSuppClaimProcs(list, isReversal, isOriginalClaim: false): a supplemental copy of each received
    /// procedure line, inserted.
    fn era_create_supp(&mut self, list: &[ClaimProc], reversal: bool) -> Result<Vec<ClaimProc>> {
        let today = self.today();
        let mut out = vec![];
        for o in list {
            if o.status != ClaimProcStatus::Received || o.proc_num == 0 {
                continue;
            }
            let mut c = o.clone();
            c.fee_billed = if reversal { -o.fee_billed } else { o.fee_billed };
            if c.pay_plan_num != 0 && self.db.select_one::<PayPlan>(c.pay_plan_num)?.is_some_and(|p| p.is_closed) {
                c.pay_plan_num = 0;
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
            c.claim_proc_num = 0;
            self.cp_insert(&mut c)?;
            out.push(c);
        }
        Ok(out)
    }

    /// Etranss.TryImportEraClaimData: the payment lines for one ERA claim (supplemental lines inserted, a "by total"
    /// line added to the front when needed). Returns false when automatic processing can't go on.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn era_import_claim_data(&mut self, era: &Era, i: usize, claim: &Claim, pat: &Patient, automatic: bool, lines: &mut Vec<PayLine>, pay_plan: i64, mut result: Option<&mut AutoResult>) -> Result<bool> {
        let olds: Vec<ClaimProc> = lines.iter().map(|l| l.cp.clone()).collect();
        let is_supp = claim.claim_status == "R" || lines.iter().all(|l| matches!(l.cp.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental));
        let cp = &era.claims[i];
        let mut paid: Vec<usize> = vec![i];
        if cp.is_split_claim {
            paid.extend(era.other_not_detached_split(i));
        }
        let sum = |f: &dyn Fn(&crate::x835::EraClaim) -> Decimal| to_f64(paid.iter().map(|&k| f(&era.claims[k])).sum::<Decimal>());
        let mut by_total = ClaimProc { fee_billed: 0.0, ..Default::default() };
        by_total.ded_applied = sum(&|c| c.patient_deduct_amt);
        by_total.allowed_override = sum(&|c| c.allowed_amt);
        by_total.ins_pay_amt = sum(&|c| c.ins_paid);
        by_total.write_off = 0.0;
        let wo_pref = self.pref_i("EraAutoPostWriteOff")?;
        let is_for_primary = match wo_pref {
            0 => cp.code_clp02 == "1" || cp.code_clp02 == "19",
            2 => claim.claim_type == "P",
            _ => false,
        };
        let can_write_off = !is_supp && (is_for_primary || wo_pref == 1);
        if can_write_off {
            by_total.write_off = sum(&|c| c.writeoff_amt);
        }
        // The lines to edit, as indexes into `lines`.
        let mut edit: Vec<usize> = vec![];
        if is_supp {
            let mut copies: Vec<(ClaimProc, bool)> = lines.iter().map(|l| (l.cp.clone(), false)).collect();
            if cp.is_split_claim {
                for &k in &paid {
                    for p in &era.claims[k].procs {
                        let found = copies.iter().position(|(x, tag)| {
                            x.proc_num != 0
                                && (x.proc_num == p.proc_num || (x.code_sent == p.proc_code_billed && dec_from_f64(x.fee_billed) == p.proc_fee && x.status == ClaimProcStatus::Received && !*tag))
                        });
                        if let Some(f) = found {
                            copies[f].1 = true;
                        }
                    }
                }
                copies.retain(|(_, t)| *t);
            }
            let list: Vec<ClaimProc> = copies.into_iter().map(|(c, _)| c).collect();
            let new = self.era_create_supp(&list, cp.is_reversal)?;
            for c in new {
                lines.push(PayLine { cp: c, is_new: false });
                edit.push(lines.len() - 1);
            }
        } else if cp.is_split_claim {
            let mut tags = vec![false; lines.len()];
            for &k in &paid {
                for p in &era.claims[k].procs {
                    let found = (0..lines.len()).find(|&j| {
                        let x = &lines[j].cp;
                        x.proc_num != 0
                            && (x.proc_num == p.proc_num || (x.code_sent == p.proc_code_billed && dec_from_f64(x.fee_billed) == p.proc_fee && x.status == ClaimProcStatus::NotReceived && !tags[j]))
                    });
                    let Some(f) = found else { continue };
                    tags[f] = true;
                    edit.push(f);
                }
            }
        } else {
            for (j, l) in lines.iter().enumerate() {
                if l.cp.proc_num == 0 || l.cp.status != ClaimProcStatus::NotReceived {
                    continue;
                }
                edit.push(j);
            }
            if edit.is_empty() {
                for (j, l) in lines.iter().enumerate() {
                    if l.cp.proc_num == 0 || l.cp.claim_payment_num != 0 {
                        continue;
                    }
                    edit.push(j);
                }
            }
        }
        let mut unassigned: Vec<EraProc> = paid.iter().flat_map(|&k| era.claims[k].procs.clone()).collect();
        let edit_cps: Vec<ClaimProc> = edit.iter().map(|&j| lines[j].cp.clone()).collect();
        let pays = payments_for_claim_procs(&edit_cps, &mut unassigned);
        let delete_supp = |s: &mut Session, lines: &Vec<PayLine>, edit: &[usize]| -> Result<()> {
            for &j in edit {
                s.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (lines[j].cp.claim_proc_num,))?;
            }
            Ok(())
        };
        if automatic && !unassigned.is_empty() {
            if is_supp {
                delete_supp(self, lines, &edit)?;
            }
            if let Some(r) = result.as_deref_mut() {
                r.add_claim_error(pat, "One or more payments from the ERA could not be matched to a procedure on the claim.");
            }
            return Ok(false);
        }
        let now = self.db.now()?.date();
        let today = self.today();
        for (k, &j) in edit.iter().enumerate() {
            let parts = &pays[k];
            if automatic && parts.is_empty() {
                if is_supp {
                    delete_supp(self, lines, &edit)?;
                }
                if let Some(r) = result.as_deref_mut() {
                    r.add_claim_error(pat, "Payment information for one or more procedures on the claim were not found on the ERA.");
                }
                return Ok(false);
            }
            let l = &mut lines[j];
            let c = &mut l.cp;
            c.ded_applied = 0.0;
            c.allowed_override = 0.0;
            c.ins_pay_amt = 0.0;
            c.claim_adj_reason_codes = String::new();
            if c.status == ClaimProcStatus::Preauth {
                c.ins_pay_est = 0.0;
            }
            c.write_off = 0.0;
            if is_supp {
                c.fee_billed = 0.0;
            }
            let mut remarks: Vec<String> = vec![];
            let mut codes: Vec<String> = vec![];
            for p in parts {
                c.ded_applied += to_f64(p.deductible_amt);
                if cp.is_reversal {
                    c.allowed_override += to_f64(p.allowed_amt - p.patient_portion_amt);
                } else {
                    c.allowed_override += to_f64(p.allowed_amt);
                }
                if c.status == ClaimProcStatus::Preauth {
                    c.ins_pay_est += to_f64(p.pre_auth_ins_est);
                } else {
                    c.ins_pay_amt += to_f64(p.ins_paid);
                }
                if can_write_off {
                    c.write_off += to_f64(p.writeoff_amt);
                }
                remarks.push(p.get_remarks());
                for a in &p.adjustments {
                    if !codes.contains(&a.reason_code) {
                        codes.push(a.reason_code.clone());
                    }
                }
            }
            c.claim_adj_reason_codes = codes.join(",");
            c.remarks = remarks.join("\r\n");
            if claim.claim_type == "PreAuth" {
                c.status = ClaimProcStatus::Preauth;
            } else if claim.claim_type == "Cap" {
            } else {
                if is_supp {
                    c.status = ClaimProcStatus::Supplemental;
                    l.is_new = true;
                } else {
                    c.status = ClaimProcStatus::Received;
                    c.pay_plan_num = pay_plan;
                    if cp.is_split_claim {
                        l.is_new = true;
                    }
                }
                l.cp.date_entry = now;
            }
            l.cp.date_cp = today;
        }
        for &j in &edit {
            let c = &mut lines[j].cp;
            by_total.ded_applied -= c.ded_applied;
            by_total.allowed_override -= c.allowed_override;
            by_total.ins_pay_amt -= c.ins_pay_amt;
            if can_write_off {
                by_total.write_off -= c.write_off;
            }
            if automatic {
                c.allowed_override = -1.0;
            }
        }
        if !cp.is_reversal && by_total.write_off < 0.0 {
            by_total.write_off = 0.0;
        }
        let mut include_total =
            !(rounds_to_zero(by_total.ded_applied) && rounds_to_zero(by_total.allowed_override) && rounds_to_zero(by_total.ins_pay_amt) && rounds_to_zero(by_total.write_off));
        if claim.claim_type == "PreAuth" || claim.claim_type == "Cap" {
            include_total = false;
        }
        if include_total {
            if automatic {
                if is_supp {
                    delete_supp(self, lines, &edit)?;
                }
                if let Some(r) = result.as_deref_mut() {
                    r.add_claim_error(pat, "Automatic processing would have resulted in an As Total payment.");
                }
                return Ok(false);
            }
            by_total.status = if is_supp { ClaimProcStatus::Supplemental } else { ClaimProcStatus::Received };
            by_total.claim_num = claim.claim_num;
            by_total.pat_num = claim.pat_num;
            by_total.prov_num = claim.prov_treat;
            by_total.plan_num = claim.plan_num;
            by_total.ins_sub_num = claim.ins_sub_num;
            by_total.date_cp = today;
            by_total.proc_date = claim.date_service;
            by_total.date_entry = now;
            by_total.clinic_num = claim.clinic_num;
            by_total.remarks = paid.iter().map(|&k| era.claims[k].get_remarks()).collect::<Vec<_>>().join("\r\n");
            by_total.pay_plan_num = pay_plan;
            lines.insert(0, PayLine { cp: by_total, is_new: true });
        }
        if automatic {
            let include_wo = self.pref_b("EraIncludeWOPercCoPay")?;
            self.era_receive_payment(claim, &era.claims[i], lines, include_wo, is_supp, None, true)?;
            if let Some(r) = result.as_deref_mut() {
                r.count_claims_processed += 1;
            }
            if self.pref_b("ClaimSnapshotEnabled")? && self.db.pref("ClaimSnapshotTriggerType")?.as_deref() == Some("InsPayment") {
                if let Some(c) = olds.first() {
                    let claim_type = self.db.select_one::<Claim>(c.claim_num)?.map(|c| c.claim_type).unwrap_or_default();
                    if claim_type != "PreAuth" {
                        self.claim_snapshots_write(&olds, ClaimSnapshotTrigger::InsPayment, &claim_type)?;
                    }
                }
            }
        }
        Ok(true)
    }

    /// Etranss.ReceiveEraPayment: the claim's totals from its lines, the lines saved, the claim received when all are,
    /// the log entry, blue book rows, secondaries recalculated, the income transfer.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn era_receive_payment(&mut self, claim: &Claim, era_claim: &crate::x835::EraClaim, lines: &mut [PayLine], include_wo: bool, is_supp: bool, plan: Option<&InsPlan>, automatic: bool) -> Result<()> {
        let old = self.db.select_one::<Claim>(claim.claim_num)?.unwrap_or_else(|| claim.clone());
        let mut c = old.clone();
        c.ins_pay_amt = 0.0;
        c.ded_applied = 0.0;
        c.write_off = 0.0;
        let plan_cur: Option<InsPlan> = match plan {
            Some(p) => Some(p.clone()),
            None if !include_wo => self.db.select_one::<InsPlan>(claim.plan_num)?,
            None => None,
        };
        for l in lines.iter_mut() {
            let cp = &mut l.cp;
            if cp.status == ClaimProcStatus::Preauth {
                // ClaimProcs.SetInsEstTotalOverride: the estimate carried to the procedure's estimate for this plan.
                let ests = self.db.select::<ClaimProc>("WHERE ProcNum = ? AND PlanNum = ? AND InsSubNum = ? AND Status = ?", (cp.proc_num, cp.plan_num, cp.ins_sub_num, ClaimProcStatus::Estimate.0))?;
                for e in ests {
                    let mut n = e.clone();
                    n.ins_est_total_override = cp.ins_pay_est;
                    self.cp_update(&mut n, &e, false)?;
                }
                let db_old = self.db.select_one::<ClaimProc>(cp.claim_proc_num)?.unwrap_or_else(|| cp.clone());
                self.cp_update(cp, &db_old, false)?;
                continue;
            }
            c.ins_pay_amt += cp.ins_pay_amt;
            c.ded_applied += cp.ded_applied;
            if !include_wo && plan_cur.as_ref().is_some_and(|p| p.plan_type.is_empty() || p.plan_type == "f") {
                cp.write_off = 0.0;
            }
            c.write_off += cp.write_off;
            if cp.claim_proc_num == 0 {
                self.cp_insert(cp)?;
            } else {
                let db_old = self.db.select_one::<ClaimProc>(cp.claim_proc_num)?.unwrap_or_else(|| cp.clone());
                self.cp_update(cp, &db_old, false)?;
            }
        }
        if !is_supp && lines.iter().all(|l| matches!(l.cp.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapClaim | ClaimProcStatus::Preauth)) {
            c.claim_status = "R".into();
            c.date_received = era_claim.date_received;
        }
        let user = self.user.clone();
        if automatic {
            let mut t = "Claim payment received during automatic processing of ERA.".to_string();
            let cur = crate::format::currency;
            if c.ins_pay_amt != old.ins_pay_amt {
                t += &format!(" Old insurance payment: {}, new insurance payment: {}.", cur(old.ins_pay_amt), cur(c.ins_pay_amt));
            }
            if c.ded_applied != old.ded_applied {
                t += &format!(" Old deductable applied: {}, new deductable applied: {}.", cur(old.ded_applied), cur(c.ded_applied));
            }
            if c.write_off != old.write_off {
                t += &format!(" Old writeoff: {}, new writeoff: {}.", cur(old.write_off), cur(c.write_off));
            }
            security_log::write_full(&mut self.db, &user, EnumPermType::InsPayCreate, c.pat_num, &t, c.claim_num, c.sec_date_t_edit)?;
        } else {
            security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, 0, "ERA claim payment received", 0)?;
        }
        self.db.update(&c, &old)?;
        self.db.execute("DELETE FROM claimproc WHERE ClaimNum = ? AND IsTransfer!=0", (c.claim_num,))?;
        self.blue_book_sync(&[c.claim_num])?;
        if self.pref_b("ClaimPrimaryReceivedRecalcSecondary")? && c.claim_status == "R" && old.claim_status != "R" && c.claim_type == "P" {
            self.recalc_secondaries_from(&[c.claim_num])?;
        }
        let may_pay = automatic || (self.has_permission(EnumPermType::PaymentCreate)? && self.global_date_lock(EnumPermType::PaymentCreate, self.today()).is_ok());
        if may_pay && !lines.is_empty() && self.income_transfer_on_receive()? {
            let procs: Vec<i64> = lines.iter().map(|l| l.cp.proc_num).collect();
            self.income_transfer_for_claim_procs(c.pat_num, &procs)?;
        }
        Ok(())
    }

    // ===================================== Opening a claim from the ERA =====================================

    /// gridClaimDetails_CellDoubleClick up to the payment window: the attach made (with the split's other claims),
    /// then what opens. `notice` carries the name mismatch message.
    pub fn era_claim_open(&mut self, v: &mut EraView, i: usize) -> Result<(EraClaimOpen, Option<String>)> {
        let cl = v.era.claims[i].clone();
        let claim = if cl.claim_num == 0 { None } else { self.db.select_one::<Claim>(cl.claim_num)? };
        let Some(claim) = claim else { return Ok((EraClaimOpen::NoClaim, None)) };
        let attach_needed = !cl.is_attached_to_claim;
        self.era_claim_open_claim(v, i, claim, attach_needed)
    }

    /// The rest of gridClaimDetails_CellDoubleClick once a claim is known (found, or picked by hand with
    /// `attach_needed`).
    fn era_claim_open_claim(&mut self, v: &mut EraView, i: usize, claim: Claim, attach_needed: bool) -> Result<(EraClaimOpen, Option<String>)> {
        let cl = v.era.claims[i].clone();
        let pat = self.db.select_one::<Patient>(claim.pat_num)?.unwrap_or_default();
        let notice = if cl.does_patient_name_match(&pat.f_name, &pat.l_name) {
            None
        } else {
            Some("A matching claim was found, but the patient name the carrier sent does not match the patient on the claim.".to_string())
        };
        self.era_attach(v, i, claim.claim_num, attach_needed)?;
        if cl.is_split_claim {
            for k in v.era.other_not_detached_split(i) {
                self.era_attach(v, k, claim.claim_num, attach_needed)?;
            }
        }
        // 24.3 asks IsProcessed with the window's attach list as it was (the attach just made is not in it).
        let processed = v.era.is_processed(i, &v.cps, &v.attaches);
        let (a, c) = self.era_refresh(&v.era)?;
        v.attaches = a;
        v.cps = c;
        if processed {
            return Ok((EraClaimOpen::Claim(claim.claim_num), notice));
        }
        if !self.has_permission(EnumPermType::InsPayCreate)? {
            return Ok((EraClaimOpen::Eob, notice));
        }
        let cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (claim.claim_num,))?;
        let supplemental = claim.claim_status == "R" || cps.iter().all(|c| matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental));
        let mut pay_plans = vec![];
        let mut single = 0;
        if claim.claim_type != "PreAuth" && claim.claim_type != "Cap" {
            let nums = self.valid_ins_pay_plans(claim.pat_num, claim.plan_num, claim.ins_sub_num, claim.claim_num)?;
            if nums.len() == 1 {
                single = nums[0];
            } else if nums.len() > 1 {
                pay_plans = self.ins_pay_plan_rows(claim.pat_num, claim.plan_num, claim.ins_sub_num, claim.claim_num)?;
            }
        }
        Ok((EraClaimOpen::Pay { claim_num: claim.claim_num, supplemental, pay_plans, single_pay_plan: single }, notice))
    }

    /// The ERA list's Auto Processed ERAs button (butAutoProcessedEras_Click): the report must exist and the user
    /// may run it (Security.IsAuthorized with its message), then the report window opens without the report-run entry.
    pub fn era_auto_processed_button(&mut self) -> Result<()> {
        let r = self.db.select::<DisplayReport>("WHERE InternalName = 'ODEraAutoProcessed'", ())?;
        let Some(r) = r.first() else { return fail("The ODEraAutoProcessed report could not be found.") };
        if !self.has_report_permission(r.display_report_num)? {
            return Err(crate::perm::not_authorized(EnumPermType::Reports));
        }
        Ok(())
    }

    // ===================================== Picking the claim by hand =====================================

    /// ClaimSelectionHelper and FormEtrans835ClaimSelect's load: the patient found when the carrier's name gives
    /// exactly one (GetPtDataTable without a limit), the claim fee, the service dates, the patient's claims and the
    /// matches highlighted (one match is chosen with its details).
    pub fn era_claim_select_open(&mut self, v: &EraView, i: usize) -> Result<ClaimSelect> {
        let c = &v.era.claims[i];
        let search = crate::patient_select::PatSearch { do_limit: false, l_name: c.patient_name.lname.clone(), f_name: c.patient_name.fname.clone(), hide_inactive: false, ..Default::default() };
        let found = self.patient_search(&search)?;
        let pat_num = if found.patients.len() == 1 { found.patients[0].pat_num } else { 0 };
        let fee = if c.is_reversal { c.claim_fee.abs() } else { c.claim_fee };
        let mut cs = ClaimSelect {
            era_index: i,
            pat_num: 0,
            patient: String::new(),
            reversal: c.is_reversal,
            split: c.is_split_claim,
            fee: String::new(),
            from: crate::format::short_date_raw(c.date_service_start),
            to: crate::format::short_date_raw(c.date_service_end),
            ..Default::default()
        };
        // Decimal.ToString keeps the 835's scale.
        cs.fee = fee.to_string();
        self.era_claim_select_patient(v, &mut cs, pat_num)?;
        Ok(cs)
    }

    /// A patient picked (butPatFind) or found: the claims refilled and highlighted.
    pub fn era_claim_select_patient(&mut self, v: &EraView, cs: &mut ClaimSelect, pat_num: i64) -> Result<()> {
        cs.pat_num = pat_num;
        cs.patient = match self.db.select_one::<Patient>(pat_num)? {
            Some(p) if pat_num != 0 => crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i),
            _ => String::new(),
        };
        cs.clinics_on = self.clinics_on()?;
        let mut claims = if pat_num == 0 { vec![] } else { self.db.select::<Claim>("WHERE PatNum = ? ORDER BY DateService", (pat_num,))? };
        // SortForced on Date Service, descending (DateParse; List.Sort).
        crate::dotnet_sort::sort_by(&mut claims, |a, b| b.date_service.cmp(&a.date_service));
        cs.rows.clear();
        for cl in &claims {
            let carrier = self.db.rows("SELECT carrier.CarrierName FROM insplan JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum WHERE insplan.PlanNum=?", (cl.plan_num,))?.first().map_or(String::new(), |r| r[0].as_str());
            let mut row = vec![crate::format::short_date_raw(cl.date_service), carrier, claim_status_description(&cl.claim_status).to_string()];
            if cs.clinics_on {
                let clinic = self.db.rows("SELECT Description FROM clinic WHERE ClinicNum=?", (cl.clinic_num,))?.first().map_or(String::new(), |r| r[0].as_str());
                row.push(clinic);
            }
            row.push(format!("{:.2}", cl.claim_fee));
            cs.rows.push(row);
        }
        cs.claims = claims;
        cs.selected = None;
        cs.details.clear();
        self.era_claim_select_highlight(v, cs)
    }

    /// HighlightRows (also the Refresh button): a claim matches when its fee text contains the fee box's text or its
    /// date of service is within the date boxes (a blank box matches anything; a box that doesn't match rules the
    /// claim out), and its plan and ordinal match the 835's first procedure when it carries them. One match is chosen.
    pub fn era_claim_select_highlight(&mut self, v: &EraView, cs: &mut ClaimSelect) -> Result<()> {
        let from = crate::format::parse_short_date(&cs.from);
        let to = crate::format::parse_short_date(&cs.to);
        let first = v.era.claims[cs.era_index].procs.first().cloned();
        let pat_plans = self.db.select::<PatPlan>("WHERE PatNum = ?", (cs.pat_num,))?;
        cs.highlighted = vec![false; cs.claims.len()];
        let mut count = 0;
        let mut last = 0;
        for (k, claim) in cs.claims.iter().enumerate() {
            // YN: Yes 1, No 2, Unknown 0.
            let fee_match = if cs.fee.is_empty() { 0 } else if format!("{:.2}", claim.claim_fee).contains(&cs.fee) { 1 } else { 2 };
            let date_match = if from.is_none() && to.is_none() {
                0
            } else if from.is_none_or(|f| f <= claim.date_service) && to.is_none_or(|t| t >= claim.date_service) {
                1
            } else {
                2
            };
            let basic = (fee_match == 1 || date_match == 1) && fee_match != 2 && date_match != 2;
            let mut plan_match = true;
            if let Some(p) = &first {
                if basic && p.plan_num != 0 {
                    let ordinal = pat_plans.iter().find(|pp| pp.ins_sub_num == claim.ins_sub_num).map_or(0, |pp| pp.ordinal);
                    if p.plan_num != claim.plan_num || ordinal as i64 != p.plan_ordinal {
                        plan_match = false;
                    }
                }
            }
            if basic && plan_match {
                cs.highlighted[k] = true;
                count += 1;
                last = k;
            }
        }
        if count == 1 {
            self.era_claim_select_row(v, cs, last)?;
        }
        Ok(())
    }

    /// FillClaimDetails for the chosen claim: the 835's procedures not matched (red), the ones matched with their
    /// claim procedure (green), then the claim's procedures not matched.
    pub fn era_claim_select_row(&mut self, v: &EraView, cs: &mut ClaimSelect, k: usize) -> Result<()> {
        cs.selected = Some(k);
        let claim = &cs.claims[k];
        let supplemental = claim.claim_status == "R";
        let mut cps: Vec<ClaimProc> = self
            .db
            .select::<ClaimProc>("WHERE ClaimNum = ?", (claim.claim_num,))?
            .into_iter()
            .filter(|c| c.proc_num != 0 && matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::NotReceived | ClaimProcStatus::Preauth))
            .collect();
        let mut used = vec![false; cps.len()];
        let mut unmatched: Vec<EraProc> = vec![];
        let mut matched: Vec<(EraProc, usize)> = vec![];
        for p in &v.era.claims[cs.era_index].procs {
            let fee = crate::x835::dec_from_f64;
            let hit = cps.iter().enumerate().position(|(j, c)| {
                c.proc_num != 0
                    && (c.proc_num == p.proc_num
                        || (c.code_sent == p.proc_code_billed
                            && fee(c.fee_billed) == p.proc_fee
                            && (supplemental && c.status == ClaimProcStatus::Received || !supplemental && c.status == ClaimProcStatus::NotReceived)
                            && !used[j]))
            });
            match hit {
                None => unmatched.push(p.clone()),
                Some(j) => {
                    used[j] = true;
                    matched.push((p.clone(), j));
                }
            }
        }
        let status = |c: &ClaimProc| match c.status {
            ClaimProcStatus::Received => "Recd".to_string(),
            _ => String::new(),
        };
        cs.details.clear();
        for p in &unmatched {
            cs.details.push((vec![String::new(), String::new(), String::new(), "N".into(), p.proc_code_billed.clone(), crate::x835::f2(p.proc_fee)], 1));
        }
        for (p, j) in &matched {
            let c = &cps[*j];
            cs.details.push((vec![c.code_sent.clone(), crate::x835::f2_double(c.fee_billed), status(c), "Y".into(), p.proc_code_billed.clone(), crate::x835::f2(p.proc_fee)], 2));
        }
        for (j, c) in cps.iter_mut().enumerate() {
            if used[j] {
                continue;
            }
            cs.details.push((vec![c.code_sent.clone(), crate::x835::f2_double(c.fee_billed), status(c), "N".into(), String::new(), String::new()], 0));
        }
        cs.matched = matched.iter().map(|(_, j)| cps[*j].fee_billed).collect();
        cs.unmatched_era = unmatched.len();
        Ok(())
    }

    /// butOK_Click's checks: a claim chosen, then "Claim fee on claim does not match ERA. Continue anyway?" (split
    /// claims: the matched procedures' fees must add up to the 835's claim fee), then the date of service within the
    /// 835's range (a preauthorization with no 835 date passes). Answers come back in `fee_ok` / `date_ok`.
    pub fn era_claim_select_ok(&mut self, v: &EraView, cs: &ClaimSelect, fee_ok: bool, date_ok: bool) -> Result<ClaimSelectOk> {
        let Some(k) = cs.selected else { return fail("You must select a claim.") };
        let claim = &cs.claims[k];
        let c = &v.era.claims[cs.era_index];
        let fee = if c.is_reversal { c.claim_fee.abs() } else { c.claim_fee };
        let valid_fee = if c.is_split_claim {
            cs.unmatched_era == 0 && cs.matched.iter().map(|f| crate::x835::dec_from_f64(*f)).sum::<Decimal>() == c.claim_fee
        } else {
            (claim.claim_fee - fee.to_f64().unwrap_or(0.0)).abs() < 0.0000001
        };
        if !valid_fee && !fee_ok {
            return Ok(ClaimSelectOk::AskFee);
        }
        let preauth_no_date = claim.claim_type == "PreAuth" && chrono::Datelike::year(&c.date_service_start) <= 1900;
        if !preauth_no_date && (claim.date_service < c.date_service_start || claim.date_service > c.date_service_end) && !date_ok {
            return Ok(ClaimSelectOk::AskDate);
        }
        Ok(ClaimSelectOk::Picked(claim.claim_num))
    }

    /// The picked claim: its claim identifier set to the 835's tracking number (an e-claim), then hard attached and
    /// opened as a found claim would be.
    pub fn era_claim_picked(&mut self, v: &mut EraView, i: usize, claim_num: i64) -> Result<(EraClaimOpen, Option<String>)> {
        let tracking = v.era.claims[i].claim_tracking_number.clone();
        if !tracking.is_empty() && tracking != "0" {
            self.db.execute("UPDATE claim SET ClaimIdentifier=? WHERE ClaimNum=?", (tracking, claim_num))?;
        }
        let Some(claim) = self.db.select_one::<Claim>(claim_num)? else { return Ok((EraClaimOpen::NoClaim, None)) };
        self.era_claim_open_claim(v, i, claim, true)
    }

    /// The rest of ImportEraClaimData: the payment lines made (supplemental lines inserted) and the window's data.
    pub fn era_pay_start(&mut self, v: &EraView, i: usize, claim_num: i64, pay_plan: i64) -> Result<EraPay> {
        let claim = self.db.select_one::<Claim>(claim_num)?.ok_or_else(|| crate::Error("Claim not found.".into()))?;
        let patient = self.db.select_one::<Patient>(claim.pat_num)?.unwrap_or_default();
        let mut before = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (claim.claim_num,))?;
        before.sort_by_key(|c| c.line_number);
        let is_supp = claim.claim_status == "R" || before.iter().all(|c| matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental));
        let mut lines: Vec<PayLine> = before.iter().map(|c| PayLine { cp: c.clone(), is_new: false }).collect();
        self.era_import_claim_data(&v.era, i, &claim, &patient, false, &mut lines, pay_plan, None)?;
        let ec = &v.era.claims[i];
        let mut split = vec![];
        if ec.is_split_claim {
            split = v.era.other_not_detached_split(i);
        }
        let all: Vec<usize> = std::iter::once(i).chain(split.iter().copied()).collect();
        let s = |f: &dyn Fn(&crate::x835::EraClaim) -> Decimal| all.iter().map(|&k| f(&v.era.claims[k])).sum::<Decimal>();
        let fee = if is_supp { Decimal::ZERO } else { s(&|c| c.claim_fee) };
        let plan = self.db.select_one::<InsPlan>(claim.plan_num)?.unwrap_or_default();
        let (include_wo, show_wo) = if plan.plan_type.is_empty() || plan.plan_type == "f" { (self.pref_b("EraIncludeWOPercCoPay")?, true) } else { (true, false) };
        let mut p = EraPay {
            index: i,
            split_indexes: split,
            is_supplemental: is_supp,
            is_reversal: ec.is_reversal,
            is_preauth: ec.is_preauth,
            is_split: ec.is_split_claim,
            olds: lines.iter().map(|l| l.cp.clone()).collect(),
            lines,
            before,
            eob_claim_fee: format!("{:.2}", fee),
            eob_ded: format!("{:.2}", s(&|c| c.patient_deduct_amt)),
            eob_allowed: format!("{:.2}", s(&|c| c.allowed_amt)),
            eob_ins_pay: format!("{:.2}", if ec.is_preauth { s(&|c| c.pre_auth_ins_est) } else { s(&|c| c.ins_paid) }),
            include_wo,
            show_include_wo: show_wo,
            cells: vec![],
            claim,
            patient,
            plan,
        };
        p.fill_cells();
        Ok(p)
    }

    /// The window's grid rows: date, prov, code, tooth, description, fee billed, status, pmt (the editable cells are
    /// in EraPay.cells).
    pub fn era_pay_rows(&mut self, p: &EraPay) -> Result<Vec<Vec<String>>> {
        let nom: i64 = self.pref_i("UseInternationalToothNumbers")?;
        let mut out = vec![];
        for i in p.shown() {
            let c = &p.lines[i].cp;
            let prov = self.db.select_one::<Provider>(c.prov_num)?.map(|x| x.abbr).unwrap_or_default();
            let (code, tooth, descript) = if c.proc_num == 0 {
                (String::new(), String::new(), "Total Payment".to_string())
            } else {
                let pr = self.db.select_one::<Procedure>(c.proc_num)?.unwrap_or_default();
                let pc = self.db.select_one::<ProcedureCode>(pr.code_num)?.unwrap_or_default();
                (pc.proc_code, crate::tooth_chart::display_graphic(&pr.tooth_num, nom), pc.descript)
            };
            let date = if c.proc_num == 0 { c.date_cp } else { c.proc_date };
            let status = match c.status {
                ClaimProcStatus::Received => "Recd",
                ClaimProcStatus::Preauth => "PreA",
                ClaimProcStatus::Supplemental => "Supp",
                ClaimProcStatus::CapClaim => "Cap",
                _ => "",
            };
            out.push(vec![
                crate::format::short_date_raw(date),
                prov,
                code,
                tooth,
                descript,
                format!("{:.2}", c.fee_billed),
                status.to_string(),
                if c.claim_payment_num > 0 { "X".into() } else { String::new() },
            ]);
        }
        Ok(out)
    }

    /// Cancel: the supplemental lines TryImportEraClaimData inserted are deleted.
    pub fn era_pay_cancel(&mut self, p: &EraPay) -> Result<()> {
        let before: Vec<i64> = p.before.iter().map(|c| c.claim_proc_num).collect();
        for l in &p.lines {
            if l.cp.claim_proc_num != 0 && !before.contains(&l.cp.claim_proc_num) {
                self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (l.cp.claim_proc_num,))?;
            }
        }
        Ok(())
    }

    fn era_pay_grid_save(&mut self, p: &mut EraPay) -> Result<()> {
        let names = ["Deductible not valid: ", "Allowed amt not valid: ", "Ins Pay not valid: ", "Writeoff not valid: "];
        for i in p.shown() {
            for (k, n) in names.iter().enumerate() {
                let t = &p.cells[i][k];
                if t.is_empty() {
                    continue;
                }
                let Ok(v) = t.trim().parse::<f64>() else { return fail(format!("{n}{t}")) };
                if k == 3 && v < 0.0 && !p.is_reversal {
                    return fail(format!("Writeoff cannot be negative: {t}"));
                }
            }
        }
        let num = |t: &str| t.trim().parse::<f64>().unwrap_or(0.0);
        for i in p.shown() {
            let cells = p.cells[i].clone();
            let c = &mut p.lines[i].cp;
            c.ded_applied = num(&cells[0]);
            c.allowed_override = if cells[1].is_empty() { -1.0 } else { num(&cells[1]) };
            if c.status == ClaimProcStatus::Preauth {
                c.ins_pay_est = num(&cells[2]);
            } else {
                c.ins_pay_amt = num(&cells[2]);
            }
            c.write_off = num(&cells[3]);
            c.remarks = cells[4].clone();
        }
        Ok(())
    }

    fn era_pay_hypo(p: &EraPay) -> Vec<ClaimProc> {
        let num = |t: &str| t.trim().parse::<f64>().unwrap_or(0.0);
        p.shown()
            .into_iter()
            .map(|i| {
                let mut c = p.lines[i].cp.clone();
                c.ins_pay_amt = num(&p.cells[i][2]);
                c.write_off = num(&p.cells[i][3]);
                c
            })
            .collect()
    }

    /// Deductible: the deductible moved to the selected row (a shown row index).
    pub fn era_pay_deductible(&mut self, p: &mut EraPay, selected: Option<usize>, credits_ok: bool) -> Result<Option<String>> {
        let Some(sel) = selected else { return fail("Please select one payment line.  Then click this button to assign the deductible to that line.") };
        if let Some(crate::claims::PaySave::AskCredits(m)) = self.credits_check(&Self::era_pay_hypo(p), credits_ok)? {
            return Ok(Some(m));
        }
        self.era_pay_grid_save(p)?;
        let mut ded = 0.0;
        for i in p.shown() {
            let c = &mut p.lines[i].cp;
            if c.ded_applied > 0.0 {
                ded += c.ded_applied;
                c.ins_pay_est += c.ded_applied;
                c.ins_pay_amt += c.ded_applied;
                c.ded_applied = 0.0;
            }
        }
        if ded == 0.0 {
            return fail("There does not seem to be a deductible to apply.  You can still apply a deductible manually by double clicking on a payment line.");
        }
        let c = &mut p.lines[sel].cp;
        c.ded_applied = ded;
        c.ins_pay_est -= ded;
        c.ins_pay_amt -= ded;
        p.fill_cells();
        Ok(None)
    }

    /// Write Off (after "Write off unpaid amount on each procedure?" OK).
    pub fn era_pay_write_off(&mut self, p: &mut EraPay) -> Result<()> {
        self.era_pay_grid_save(p)?;
        for i in p.shown() {
            let c = &p.lines[i].cp;
            if c.proc_num == 0 {
                continue;
            }
            let fee = self.db.select_one::<Procedure>(c.proc_num)?.map(|x| x.proc_fee).unwrap_or(0.0);
            let unpaid = fee - c.ded_applied - c.ins_pay_amt;
            if unpaid > 0.0 {
                p.lines[i].cp.write_off = unpaid;
            }
        }
        p.fill_cells();
        Ok(())
    }

    /// checkIncludeWOPercCoPay changed.
    pub fn era_pay_include_wo(&mut self, p: &mut EraPay, on: bool) {
        p.include_wo = on;
        if on {
            for l in p.lines.iter_mut() {
                if let Some(o) = p.olds.iter().find(|o| o.claim_proc_num == l.cp.claim_proc_num) {
                    if l.cp.write_off != o.write_off {
                        l.cp.write_off = o.write_off;
                    }
                }
            }
        }
        p.fill_cells();
    }

    /// Save (butSave_Click).
    pub fn era_pay_save(&mut self, v: &EraView, p: &mut EraPay, ans: EraPayAnswers) -> Result<EraPaySave> {
        if let Some(crate::claims::PaySave::AskCredits(m)) = self.credits_check(&Self::era_pay_hypo(p), ans.credits_ok)? {
            return Ok(EraPaySave::AskCredits(m));
        }
        self.era_pay_grid_save(p)?;
        let shown = p.shown();
        if !self.pref_b("EraAllowTotalPayments")? {
            let zero = |x: f64| x.abs() < 0.0000001;
            if shown.iter().any(|&i| {
                let c = &p.lines[i].cp;
                c.proc_num == 0 && (!zero(c.ins_pay_amt) || !zero(c.ded_applied) || !zero(c.write_off))
            }) {
                return fail("Please allocate all InsPay, Deductible, and Writeoff amounts from Total Payment rows to a procedure before continuing.");
            }
        }
        let t = p.totals();
        let prompt = if p.is_split {
            let num = |s: &str| s.trim().parse::<f64>().unwrap_or(0.0);
            let (mut fee, mut ded, mut allowed, mut ins) = (0.0, 0.0, 0.0, 0.0);
            for &i in &shown {
                let l = &p.lines[i];
                let ok = if p.is_supplemental { l.cp.status == ClaimProcStatus::Supplemental } else { l.cp.status == ClaimProcStatus::Received };
                if !ok || !l.is_new {
                    continue;
                }
                fee += l.cp.fee_billed;
                ded += num(&p.cells[i][0]);
                allowed += num(&p.cells[i][1]);
                ins += num(&p.cells[i][2]);
            }
            p.eob_claim_fee != format!("{fee:.2}") || p.eob_ded != format!("{ded:.2}") || p.eob_allowed != format!("{allowed:.2}") || p.eob_ins_pay != format!("{ins:.2}")
        } else {
            p.eob_claim_fee != t[0] || p.eob_ded != t[1] || p.eob_allowed != t[2] || p.eob_ins_pay != t[3]
        };
        if prompt && !ans.totals_ok {
            return Ok(EraPaySave::AskTotals);
        }
        // FeeL.SaveAllowedFeesFromClaimPayment for the grid's lines.
        let grid: Vec<crate::claims::PayLine> = shown.iter().map(|&i| crate::claims::PayLine { cp: p.lines[i].cp.clone(), old: p.lines[i].cp.clone(), ..Default::default() }).collect();
        let may_edit_fees = self.has_permission(EnumPermType::FeeSchedEdit)? || self.has_permission(EnumPermType::AllowFeeEditWhileReceivingClaim)?;
        if may_edit_fees && p.plan.allowed_fee_sched != 0 && grid.iter().any(|l| l.cp.allowed_override != -1.0) {
            match ans.allowed {
                None => return Ok(EraPaySave::AskAllowed("Save the allowed amounts to the allowed fee schedule?".into())),
                Some(true) => self.save_allowed_fees(&p.plan, &grid)?,
                Some(false) => {}
            }
        }
        let plan = p.plan.clone();
        let claim = p.claim.clone();
        self.era_receive_payment(&claim, &v.era.claims[p.index], &mut p.lines, p.include_wo, p.is_supplemental, Some(&plan), false)?;
        let mut secondaries = vec![];
        if self.has_permission(EnumPermType::ClaimSend)? && self.pref_b("PromptForSecondaryClaim")? {
            let cps: Vec<ClaimProc> = p.lines.iter().map(|l| l.cp.clone()).collect();
            secondaries = self.era_secondaries_not_received(&cps)?.into_iter().map(|c| c.claim_num).collect();
        }
        if self.pref_b("ClaimSnapshotEnabled")? && self.db.pref("ClaimSnapshotTriggerType")?.as_deref() == Some("InsPayment") {
            if let Some(o) = p.olds.first() {
                let claim_type = self.db.select_one::<Claim>(o.claim_num)?.map(|c| c.claim_type).unwrap_or_default();
                if claim_type != "PreAuth" {
                    let olds = p.olds.clone();
                    self.claim_snapshots_write(&olds, ClaimSnapshotTrigger::InsPayment, &claim_type)?;
                }
            }
        }
        for &i in &shown {
            let n = p.lines[i].cp.clone();
            if let Some(o) = p.olds.iter().find(|o| o.claim_proc_num == n.claim_proc_num).cloned() {
                self.audit_ins_pay_era(&n, &o, true, true)?;
            }
        }
        Ok(EraPaySave::Done { secondaries })
    }

    /// Claims.GetPrimaryOrSecondaryClaimsNotReceived (the secondaries).
    fn era_secondaries_not_received(&mut self, cps: &[ClaimProc]) -> Result<Vec<Claim>> {
        let procs: Vec<String> = cps.iter().filter(|c| c.proc_num > 0).map(|c| c.proc_num.to_string()).collect();
        if procs.is_empty() {
            return Ok(vec![]);
        }
        let others = self.db.select::<ClaimProc>(&format!("WHERE ProcNum IN ({})", procs.join(",")), ())?;
        let nums: Vec<String> = others.iter().filter(|c| c.status == ClaimProcStatus::NotReceived && c.claim_num != 0).map(|c| c.claim_num.to_string()).collect();
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let claims = self.db.select::<Claim>(&format!("WHERE ClaimNum IN ({})", nums.join(",")), ())?;
        Ok(claims.into_iter().filter(|c| (c.claim_status == "U" || c.claim_status == "H") && c.claim_type == "S").collect())
    }

    /// The secondary prompt answered Yes: those claims set waiting to send (recalculated when that setting is on).
    pub fn era_secondaries_set_waiting(&mut self, claim_nums: &[i64]) -> Result<()> {
        let claims: Vec<Claim> = claim_nums.iter().filter_map(|n| self.db.select_one::<Claim>(*n).ok().flatten()).collect();
        self.era_set_waiting(claims)
    }

    fn era_set_waiting(&mut self, claims: Vec<Claim>) -> Result<()> {
        let recalc = self.pref_b("ClaimPrimaryReceivedRecalcSecondary")?;
        for mut c in claims.clone() {
            let old = c.clone();
            c.claim_status = "W".into();
            if !recalc {
                self.db.update(&c, &old)?;
            }
        }
        if recalc {
            for c in claims {
                let mut n = self.db.select_one::<Claim>(c.claim_num)?.unwrap_or(c);
                let old = n.clone();
                n.claim_status = "W".into();
                self.db.update(&n, &old)?;
                let data = self.ins_data(n.pat_num)?;
                self.claim_calculate_and_update(n.claim_num, &data)?;
            }
        }
        Ok(())
    }

    // ============================================ Automatic processing ============================================

    /// Etranss.TryAutoProcessEraEob for the ERA shown.
    pub fn era_auto_process_eob(&mut self, era: &mut Era, fully: bool) -> Result<AutoResult> {
        let mut r = AutoResult { payer_name: era.payer_name.clone(), date_time_trans: era.etrans_date_time, ins_paid: era.ins_paid, ..Default::default() };
        let matched = self.era_db_claims(era)?;
        let mut skip: Vec<usize> = vec![];
        let mut to_process: Vec<(usize, Claim)> = vec![];
        let mut attaches: Vec<Attach> = self.era_refresh(era)?.0;
        for i in 0..era.claims.len() {
            if era.claims[i].claim_num == 0 && era.claims[i].is_attached_to_claim {
                continue;
            }
            if skip.iter().any(|&k| era.claims[k].clp_segment_index == era.claims[i].clp_segment_index) {
                continue;
            }
            let Some(claim) = matched.iter().find(|c| c.claim_num == era.claims[i].claim_num).cloned() else {
                r.pat_names_without_claim_match.push(era.claims[i].patient_name.to_string());
                continue;
            };
            let needed = !era.claims[i].is_attached_to_claim;
            self.era_attach_list(era, i, claim.claim_num, needed, &mut attaches)?;
            if era.claims[i].is_split_claim {
                let others = era.other_not_detached_split(i);
                for &k in &others {
                    self.era_attach_list(era, k, claim.claim_num, needed, &mut attaches)?;
                }
                skip.extend(others);
            }
            to_process.push((i, claim));
        }
        let claim_nums: Vec<String> = matched.iter().map(|c| c.claim_num.to_string()).collect();
        let mut all: Vec<ClaimProc> = if claim_nums.is_empty() { vec![] } else { self.db.select::<ClaimProc>(&format!("WHERE ClaimNum IN ({})", claim_nums.join(",")), ())? };
        let status = self.era_status(era)?;
        if !matches!(status, X835Status::Unprocessed | X835Status::Partial | X835Status::NotFinalized) {
            r.did_era_start_as_finalized = true;
            return Ok(r);
        }
        let pats: Vec<Patient> = {
            let nums: Vec<String> = matched.iter().map(|c| c.pat_num.to_string()).collect();
            if nums.is_empty() { vec![] } else { self.db.select::<Patient>(&format!("WHERE PatNum IN ({})", nums.join(",")), ())? }
        };
        let mut received: Vec<ClaimProc> = vec![];
        for (i, claim) in &to_process {
            let shorts: Vec<ShortClaimProc> = all.iter().map(short).collect();
            if era.is_processed(*i, &shorts, &attaches) {
                r.count_claims_already_processed += 1;
                continue;
            }
            let pat = pats.iter().find(|p| p.pat_num == claim.pat_num).cloned().unwrap_or_default();
            let plan = self.db.select_one::<InsPlan>(claim.plan_num)?.unwrap_or_default();
            let mut lines: Vec<PayLine> = all.iter().filter(|c| c.claim_num == claim.claim_num).map(|c| PayLine { cp: c.clone(), is_new: false }).collect();
            let pay_plans = self.valid_ins_pay_plans(claim.pat_num, claim.plan_num, claim.ins_sub_num, claim.claim_num)?;
            let mine: Vec<ShortClaimProc> = lines.iter().map(|l| short(&l.cp)).collect();
            if !self.era_can_auto_process(&mut r, fully, &pat, &plan, era, *i, &pay_plans, &shorts, &mine, &attaches)? {
                continue;
            }
            let pay_plan = if pay_plans.len() == 1 { pay_plans[0] } else { 0 };
            let ok = self.era_import_claim_data(era, *i, claim, &pat, true, &mut lines, pay_plan, Some(&mut r))?;
            if ok {
                all.retain(|c| c.claim_num != claim.claim_num);
                let cps: Vec<ClaimProc> = lines.iter().map(|l| l.cp.clone()).collect();
                all.extend(cps.clone());
                received.extend(cps);
                if !era.claims[*i].does_patient_name_match(&pat.f_name, &pat.l_name) {
                    r.count_processed_claims_with_name_mismatch += 1;
                }
            }
        }
        if !received.is_empty() {
            let sec = self.era_secondaries_not_received(&received)?;
            self.era_set_waiting(sec)?;
        }
        if r.are_all_claims_received() {
            // 24.3's claim objects were updated in memory as each was received.
            let matched = self.era_db_claims(era)?;
            let claims = self.era_claims_for_finalization(era, &matched)?;
            let nums: Vec<i64> = claims.iter().map(|c| c.claim_num).collect();
            let cps: Vec<ClaimProc> = all.iter().filter(|c| nums.contains(&c.claim_num)).cloned().collect();
            let clinic = pats.first().map_or(0, |p| p.clinic_num);
            r.is_payment_finalized = self.era_try_finalize(era, &claims, &cps, clinic, true, Some(&mut r))?.is_some();
        } else {
            r.payment_finalization_error = "Payment could not be finalized because one or more claims could not be processed.".into();
            r.is_payment_finalized = false;
        }
        Ok(r)
    }

    /// Etrans835Attaches.CreateForClaim with the list kept (canModifyList).
    fn era_attach_list(&mut self, era: &mut Era, i: usize, claim_num: i64, needed: bool, attaches: &mut Vec<Attach>) -> Result<()> {
        let seg = era.claims[i].clp_segment_index as i32;
        if !needed && attaches.iter().any(|a| a.a.claim_num == claim_num && a.a.etrans_num == era.etrans_num && a.a.clp_segment_index == seg) {
            return Ok(());
        }
        self.db.execute(&format!("DELETE FROM etrans835attach WHERE EtransNum IN ({}) AND ClpSegmentIndex={seg}", era.etrans_num), ())?;
        attaches.retain(|a| !(a.a.etrans_num == era.etrans_num && a.a.clp_segment_index == seg));
        let mut a = Etrans835Attach { etrans_num: era.etrans_num, claim_num, clp_segment_index: seg, ..Default::default() };
        self.db.insert(&mut a)?;
        let saved = self.db.select_one::<Etrans835Attach>(a.etrans835_attach_num)?.unwrap_or(a);
        attaches.push(Attach { date_time_trans: era.etrans_date_time, a: saved, ..Default::default() });
        era.claims[i].claim_num = claim_num;
        era.claims[i].is_attached_to_claim = true;
        Ok(())
    }

    /// EraAutomationResult.CanClaimBeAutoProcessed.
    #[allow(clippy::too_many_arguments)]
    fn era_can_auto_process(&mut self, r: &mut AutoResult, fully: bool, pat: &Patient, plan: &InsPlan, era: &Era, i: usize, pay_plans: &[i64], all: &[ShortClaimProc], mine: &[ShortClaimProc], attaches: &[Attach]) -> Result<bool> {
        let mut e = String::new();
        let carc_pref = self.db.pref("EraNoAutoProcessCarcCodes")?.unwrap_or_default();
        let mut carc: Vec<String> = vec![];
        for c in carc_pref.split(',').filter(|s| !s.is_empty()) {
            if !carc.contains(&c.to_string()) {
                carc.push(c.to_string());
            }
        }
        let c = &era.claims[i];
        let claim_codes: Vec<&String> = c.claim_adjustments.iter().map(|a| &a.reason_code).collect();
        let proc_codes: Vec<&String> = c.procs.iter().flat_map(|p| p.adjustments.iter().map(|a| &a.reason_code)).collect();
        let hits: Vec<String> = carc.into_iter().filter(|x| claim_codes.contains(&x) || proc_codes.contains(&x)).collect();
        if !hits.is_empty() {
            e += &format!(
                "Payment information included the following Claim Adjustment Reason Codes: {}. Claim wasn't processed per the codes set in your 'Don't auto-process claims with CARC codes' preference.\r\n",
                hits.join(", ")
            );
        }
        if pay_plans.len() > 1 {
            e += "There are multiple insurance payment plans that this payment could be associated to. The claim must be processed manually so that an insurance payment plan can be chosen.\r\n";
        }
        let mode = self.carrier_era_mode(plan.carrier_num)?;
        if fully && mode != 3 {
            e += "The carrier is not set to allow fully automated ERA processing.\r\n";
        } else if mode == 1 {
            e += "The carrier is not set to allow automated ERA processing.\r\n";
        }
        if era.is_processed(i, all, attaches) {
            e += "The claim is already processed.\r\n";
        }
        let supp = era.is_supplemental(i, attaches, all);
        let any_received = mine.iter().any(|x| matches!(x.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapComplete | ClaimProcStatus::CapClaim));
        if !supp && any_received {
            e += "The ERA should be providing the initial payment, but some claim procedures are already marked received.\r\n";
        }
        let any_unreceived = mine.iter().any(|x| matches!(x.status, ClaimProcStatus::NotReceived | ClaimProcStatus::Estimate | ClaimProcStatus::CapEstimate | ClaimProcStatus::InsHist));
        if supp && any_unreceived {
            if c.is_reversal {
                e += "The ERA should be providing a reversal, but some claim procedures have not received an initial payment yet.\r\n";
            } else {
                e += "The ERA should be providing a supplemental payment, but some claim procedures have not received an initial payment yet.\r\n";
            }
        }
        if e.is_empty() {
            return Ok(true);
        }
        r.add_claim_error(pat, &e);
        Ok(false)
    }

    /// X835.GetClaimsForFinalization: skipped preauths detached; the claims for each ERA claim not detached and not a
    /// preauth (a claim with number 0 when not found).
    fn era_claims_for_finalization(&mut self, era: &mut Era, matched: &[Claim]) -> Result<Vec<Claim>> {
        for i in 0..era.claims.len() {
            if era.claims[i].is_preauth && !era.claims[i].is_attached_to_claim {
                let seg = era.claims[i].clp_segment_index as i32;
                self.db.execute(&format!("DELETE FROM etrans835attach WHERE EtransNum IN ({}) AND ClpSegmentIndex={seg}", era.etrans_num), ())?;
                let mut a = Etrans835Attach { etrans_num: era.etrans_num, claim_num: 0, clp_segment_index: seg, ..Default::default() };
                self.db.insert(&mut a)?;
                era.claims[i].is_attached_to_claim = true;
                era.claims[i].claim_num = 0;
            }
        }
        let mut out = vec![];
        for c in &era.claims {
            if (c.is_attached_to_claim && c.claim_num == 0) || c.is_preauth {
                continue;
            }
            out.push(matched.iter().find(|m| m.claim_num == c.claim_num).cloned().unwrap_or_default());
        }
        Ok(out)
    }

    /// Etranss.TryFinalizeBatchPayment: the insurance check made (finished at once when automatic, with the auto
    /// deposit and log entries). Returns the check, or None when it can't be made.
    fn era_try_finalize(&mut self, era: &Era, claims: &[Claim], cps: &[ClaimProc], clinic: i64, automatic: bool, mut r: Option<&mut AutoResult>) -> Result<Option<ClaimPayment>> {
        let err = |r: &mut Option<&mut AutoResult>, m: &str| {
            if let Some(r) = r.as_deref_mut() {
                r.payment_finalization_error = m.to_string();
            }
        };
        if !automatic && !self.has_permission(EnumPermType::InsPayCreate)? {
            return fail("Not authorized for\r\nInsPayCreate");
        }
        if claims.is_empty() {
            err(&mut r, "Payment could not be finalized because all claims have been detached from this ERA or are preauths (there is no payment).");
            return Ok(None);
        }
        if claims.iter().any(|c| c.claim_num == 0 || c.claim_status != "R") {
            err(&mut r, "Payment could not be finalized because one or more claims are not marked received.");
            return Ok(None);
        }
        if cps.iter().any(|c| !matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapClaim)) {
            err(&mut r, "Payment could not be finalized because not all claim procedures have a status of Received, Supplemental, or CapClaim.");
            return Ok(None);
        }
        let mut cp = ClaimPayment {
            check_date: self.db.now()?.date(),
            clinic_num: clinic,
            carrier_name: era.payer_name.clone(),
            check_amt: cps.iter().filter(|c| c.claim_payment_num == 0).map(|c| c.ins_pay_amt).sum(),
            check_num: era.trans_ref_num.clone(),
            pay_type: self.era_payment_type(&era.payment_method_code)?,
            is_partial: true,
            sec_user_num_entry: self.user.user_num,
            ..Default::default()
        };
        let user = self.user.clone();
        if automatic {
            if dec_from_f64(cp.check_amt) != era.ins_paid {
                err(&mut r, "Payment could not be finalized because the amount paid for claim procedures does not match the total payment from the ERA.");
                return Ok(None);
            }
            cp.is_partial = false;
            if self.pref_b("ShowAutoDeposit")? {
                let mut d = Deposit { amount: cp.check_amt, date_deposit: cp.check_date, ..Default::default() };
                self.db.insert(&mut d)?;
                cp.deposit_num = d.deposit_num;
                let text = format!("Auto Deposit created during automatic processing of ERA: {} New {}", crate::format::short_date_raw(d.date_deposit), crate::format::currency(d.amount));
                security_log::write(&mut self.db, &user, EnumPermType::DepositSlips, 0, &text, 0)?;
            }
            self.db.insert(&mut cp)?;
            let text = format!(
                "Insurance Payment created during automatic processing of ERA. Carrier Name: {}, Total Amount: {}, Check Date: {}, ClaimPaymentNum: {}",
                cp.carrier_name,
                crate::format::currency(cp.check_amt),
                crate::format::short_date_raw(cp.check_date),
                cp.claim_payment_num
            );
            security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, 0, &text, 0)?;
            let nums: Vec<String> = cps.iter().filter(|c| c.claim_payment_num == 0 && !c.is_transfer).map(|c| c.claim_proc_num.to_string()).collect();
            if !nums.is_empty() {
                self.db.execute(
                    &format!("UPDATE claimproc SET DateCP='{}',ClaimPaymentNum={} WHERE ClaimProcNum IN ({})", cp.check_date.format("%Y-%m-%d"), cp.claim_payment_num, nums.join(",")),
                    (),
                )?;
            }
            self.db.execute(
                "UPDATE claimproc SET DateInsFinalized = (CASE DateInsFinalized WHEN '0001-01-01' THEN NOW() ELSE DateInsFinalized END) WHERE ClaimPaymentNum=? AND (claimproc.Status = '1' OR claimproc.Status = '4' OR claimproc.Status='5') AND (InsPayAmt != 0 ) ",
                (cp.claim_payment_num,),
            )?;
        } else {
            self.db.insert(&mut cp)?;
            for c in cps.iter().filter(|c| c.claim_payment_num == 0 && !c.is_transfer) {
                let old = self.db.select_one::<ClaimProc>(c.claim_proc_num)?.unwrap_or_else(|| c.clone());
                let mut n = c.clone();
                n.claim_payment_num = cp.claim_payment_num;
                self.cp_update(&mut n, &old, false)?;
            }
        }
        Ok(Some(cp))
    }

    /// The Auto Process button: the checks, the log entry, TryAutoProcessEraEob, the note and list row. Returns the
    /// message and the result's status (Finalized: the window closes).
    pub fn era_auto_process_button(&mut self, v: &mut EraView) -> Result<(String, X835Status)> {
        let today = self.db.now()?.date();
        self.require(EnumPermType::InsPayCreate)?;
        self.global_date_lock(EnumPermType::InsPayCreate, today)?;
        if self.pref_b("ShowAutoDeposit")? {
            self.require(EnumPermType::DepositSlips)?;
            self.global_date_lock(EnumPermType::DepositSlips, today)?;
        }
        let st = self.era_status(&v.era)?;
        if !matches!(st, X835Status::Unprocessed | X835Status::Partial | X835Status::NotFinalized) {
            return fail("Only ERAs with a status of Unprocessed, Partial, or NotFinalized can be processed automatically.");
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, 0, "ERA auto-process button clicked.", 0)?;
        let r = self.era_auto_process_eob(&mut v.era, false)?;
        let (a, c) = self.era_refresh(&v.era)?;
        v.attaches = a;
        v.cps = c;
        let msg = AutoResult::message(std::slice::from_ref(&r), true);
        v.note = AutoResult::etrans_note(r.status(), &v.note, r.count_processed_claims_with_name_mismatch, self.today());
        v.etrans.note = v.note.clone();
        let finalized = r.status() == X835Status::Finalized;
        let auto = if finalized { X835AutoProcessed::SemiAutoComplete } else { X835AutoProcessed::SemiAutoIncomplete };
        self.era_upsert_etrans835(v.etrans.etrans_num, &v.era, Some(auto))?;
        if !finalized {
            let old = self.db.select_one::<Etrans>(v.etrans.etrans_num)?.unwrap_or_else(|| v.etrans.clone());
            self.db.update(&v.etrans, &old)?;
        }
        Ok((msg, r.status()))
    }

    /// The Batch button (EtransL.FinalizeBatchPayment): `detach_preauths` answers the preauth question.
    pub fn era_batch(&mut self, v: &mut EraView, detach_preauths: Option<bool>) -> Result<EraBatch> {
        if v.era.claims.is_empty() {
            return Ok(EraBatch::Message(String::new()));
        }
        let skipped = v.era.claims.iter().any(|c| c.is_preauth && !c.is_attached_to_claim);
        if skipped && detach_preauths != Some(true) {
            if detach_preauths.is_none() {
                return Ok(EraBatch::AskPreauths);
            }
            return Ok(EraBatch::Message(String::new()));
        }
        let matched = self.era_db_claims(&v.era)?;
        let claims = self.era_claims_for_finalization(&mut v.era, &matched)?;
        if claims.is_empty() {
            return Ok(EraBatch::Message("All claims have been detached from this ERA or are preauths (there is no payment).  Click OK to close the ERA instead.".into()));
        }
        if claims.iter().any(|c| c.claim_num == 0 || c.claim_status != "R") {
            return Ok(EraBatch::Message(self.era_not_received_message(&v.era, &claims)?));
        }
        let nums: Vec<String> = claims.iter().map(|c| c.claim_num.to_string()).collect();
        let cps = self.db.select::<ClaimProc>(&format!("WHERE ClaimNum IN ({})", nums.join(",")), ())?;
        if cps.iter().any(|c| !matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapClaim)) {
            return Ok(EraBatch::Message(self.era_wrong_status_message(&claims, &cps)?));
        }
        let clinic = self.db.select_one::<Patient>(claims[0].pat_num)?.map_or(0, |p| p.clinic_num);
        match self.era_try_finalize(&v.era, &claims, &cps, clinic, false, None)? {
            None => Ok(EraBatch::Message(String::new())),
            Some(cp) => {
                v.etrans.note = v.note.clone();
                Ok(EraBatch::Check(self.check_view(cp)?))
            }
        }
    }

    fn era_not_received_message(&mut self, era: &Era, claims: &[Claim]) -> Result<String> {
        let mut w_pat = 6usize;
        if claims.iter().any(|c| c.claim_num != 0) {
            w_pat = 8.min(w_pat.max(claims.iter().map(|c| c.pat_num.to_string().len()).max().unwrap_or(0)));
        }
        let mut pats = vec![];
        for c in claims {
            if c.claim_num != 0 && !pats.iter().any(|p: &Patient| p.pat_num == c.pat_num) {
                if let Some(p) = self.db.select_one::<Patient>(c.pat_num)? {
                    pats.push(p);
                }
            }
        }
        let lf = |p: &Patient| crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
        let max_len = pats.iter().map(|p| lf(p).chars().count()).max().unwrap_or(0);
        let names = 7usize.max(max_len);
        let mut x_len = 0;
        // The ERA claims behind claims not found (number 0), in order.
        let mut unfound = vec![];
        let mut k = 0;
        for c in &era.claims {
            if (c.is_attached_to_claim && c.claim_num == 0) || c.is_preauth {
                continue;
            }
            if claims[k].claim_num == 0 {
                unfound.push(c.clone());
                x_len = x_len.max(c.patient_name.to_string().chars().count());
            }
            k += 1;
        }
        let w = names.max(x_len);
        let pad = |s: &str, n: usize| format!("{s:<n$}");
        let mut m = String::from("One or more claims are not received.\r\nYou must receive all of the following claims before finializing payment:\r\n");
        m += "-------------------------------------------------------------------\r\n";
        m += &format!("{}\t{}\tDOS       \tTotal Fee\r\n", pad("PatNum", w_pat), pad("Patient", w));
        m += "-------------------------------------------------------------------\r\n";
        let mut u = unfound.into_iter();
        for c in claims {
            if c.claim_num == 0 {
                let e = u.next().unwrap_or_default();
                m += &format!("{}\t{}\t{}\t{}\r\n", pad("", w_pat), pad(&e.patient_name.to_string(), w), crate::format::short_date_raw(e.date_service_start), e.claim_fee.round_dp(2));
                continue;
            }
            if c.claim_status == "R" {
                continue;
            }
            let p = pats.iter().find(|p| p.pat_num == c.pat_num).cloned().unwrap_or_default();
            let name: String = pad(&lf(&p), w).chars().take(w).collect();
            let pn: String = pad(&c.pat_num.to_string(), w_pat).chars().take(w_pat).collect();
            m += &format!("{pn}\t{name}\t{}\t{:.2}\r\n", crate::format::short_date_raw(c.date_service), c.claim_fee);
        }
        Ok(m)
    }

    fn era_wrong_status_message(&mut self, claims: &[Claim], cps: &[ClaimProc]) -> Result<String> {
        let w_pat = 6usize.max(cps.iter().map(|c| c.pat_num.to_string().len()).max().unwrap_or(0));
        let mut pats = vec![];
        for c in claims {
            if !pats.iter().any(|p: &Patient| p.pat_num == c.pat_num) {
                if let Some(p) = self.db.select_one::<Patient>(c.pat_num)? {
                    pats.push(p);
                }
            }
        }
        let lf = |p: &Patient| crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
        let w = pats.iter().map(|p| lf(p).chars().count()).max().unwrap_or(0);
        let pad = |s: &str, n: usize| format!("{s:<n$}");
        let mut m = String::from("One or more claim procedures are set to the wrong status and are not ready to be finalized.\r\nThe acceptable claim procedure statuses are Received, Supplemental and CapClaim.\r\nThe following claims have claim procedures which need to be modified before finalizing:\r\n");
        m += "-------------------------------------------------------------------\r\n";
        m += &format!("{}\t{}\tDOS       \tTotal Fee\r\n", pad("PatNum", w_pat), pad("Patient", w));
        m += "-------------------------------------------------------------------\r\n";
        for c in claims {
            let mine: Vec<&ClaimProc> = cps.iter().filter(|x| x.claim_num == c.claim_num).collect();
            if mine.iter().all(|x| matches!(x.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapClaim)) {
                continue;
            }
            let p = pats.iter().find(|p| p.pat_num == c.pat_num).cloned().unwrap_or_default();
            let name: String = pad(&lf(&p), w).chars().take(w).collect();
            let pn: String = pad(&c.pat_num.to_string(), w_pat).chars().take(w_pat).collect();
            m += &format!("{pn}\t{name}\t{}\t{:.2}\r\n", crate::format::short_date_raw(c.date_service), c.claim_fee);
        }
        Ok(m)
    }

    /// Etranss.TryAutoProcessEras for ERAs just imported (fully automatic): each EOB processed, its list row's
    /// auto-processed status, the note and AckCode.
    pub(crate) fn era_auto_process_imported(&mut self, etrans_nums: &[i64]) -> Result<Vec<AutoResult>> {
        let mut out = vec![];
        for &n in etrans_nums {
            let Some(mut et) = self.db.select_one::<Etrans>(n)? else { continue };
            let text = self.etrans_message(et.etrans_message_text_num)?;
            let Ok(x) = crate::x835::X12::parse(&text) else { continue };
            let attaches: Vec<Etrans835Attach> = self.era_attaches_for_etrans(true, &[n])?.into_iter().map(|a| a.a).collect();
            let mut era = self.era_load(&x, &et.tran_set_id835, &et, Some(&attaches))?;
            let r = self.era_auto_process_eob(&mut era, true)?;
            let overall = r.status();
            let mismatch = r.count_processed_claims_with_name_mismatch;
            let auto = if overall != X835Status::Finalized { X835AutoProcessed::FullAutoIncomplete } else { X835AutoProcessed::FullAutoComplete };
            self.era_upsert_etrans835(n, &era, Some(auto))?;
            let old = et.clone();
            et.note = AutoResult::etrans_note(overall, &et.note, mismatch, self.today());
            et.ack_code = if overall == X835Status::Finalized { "Recd".into() } else { String::new() };
            self.db.update(&et, &old)?;
            out.push(r);
        }
        Ok(out)
    }

    /// FormEtrans835PickEob: the EOBs (transaction set ids) to choose from when an 835 holds several and none was saved.
    pub fn era_eob_choices(&mut self, etrans_num: i64) -> Result<Option<Vec<String>>> {
        let Some(etrans) = self.db.select_one::<Etrans>(etrans_num)? else { return fail("ERA could not be found, it was most likely deleted.") };
        let text = self.etrans_message(etrans.etrans_message_text_num)?;
        let x = crate::x835::X12::parse(&text).map_err(crate::Error)?;
        let ids = x.tran_set_ids();
        if ids.len() >= 2 && etrans.tran_set_id835.is_empty() {
            return Ok(Some(ids));
        }
        Ok(None)
    }
}
