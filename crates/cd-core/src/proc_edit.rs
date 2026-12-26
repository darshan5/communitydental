//! The Edit Procedure window (FormProcEdit in 24.3): opening a procedure, the status box, Set Complete, Save
//! (Procedures.EntriesAreValid, the save helpers, FormProcEditUpdate, Procedures.Update and the estimates as it closes),
//! Delete (Procedures.DeleteProcedure) and Cancel for a new one. What the window does that is not ported yet
//! (claims, locking, signatures, ortho cases, discount plans, sales tax, payment plans, multi-visit groups, auto codes,
//! medical fields, Canada) is refused before anything is written.
use crate::chart_entry::{is_valid_tooth, surf_to_db};
use crate::format::{currency, parse_short_date, short_date};
use crate::ins_hist::History;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate, TimeDelta};

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program for this procedure."))
}

/// The window as it opens.
#[derive(Clone, Debug)]
pub struct ProcEdit {
    pub proc: Procedure,
    /// The procedure as loaded (a new one counts as deleted, as 24.3's window treats it).
    pub old: Procedure,
    /// The status it had when the window opened (the ProcedureComplete automation compares with it for a new one).
    pub opened_status: ProcStat,
    pub is_new: bool,
    pub code: ProcedureCode,
    pub patient: Patient,
    /// The newest note and who wrote it.
    pub note: String,
    pub note_user: i64,
    pub signed: bool,
    /// The newest note's stored signature, how the box shows it (checked against the note and its user, as
    /// FillSignature does), the note user's name (textUser) and whether this user may sign (CanUserSignNote).
    pub signature: String,
    pub sig_shown: crate::signatures::SigShown,
    pub note_user_name: String,
    pub can_sign: bool,
    pub statuses: Vec<(ProcStat, &'static str)>,
    pub providers: Vec<Provider>,
    pub diagnoses: Vec<Def>,
    pub prognoses: Vec<Def>,
    pub priorities: Vec<Def>,
    pub billing_types: Vec<Def>,
    pub claim_procs: Vec<ClaimProc>,
    pub adjustments: Vec<Adjustment>,
    pub splits: Vec<PaySplit>,
    /// Insurance estimate rows: plan, status, estimate, paid, write-off (FillIns, simplified).
    pub ins_rows: Vec<[String; 5]>,
    pub pay_rows: Vec<[String; 3]>,
    pub adj_rows: Vec<[String; 3]>,
    pub can_edit_note: bool,
    /// The auto code question's text, when Save asks it (ProcQuestion::AutoCode).
    pub auto_text: String,
    /// Attached to a claim or preauthorization when the window opened (_startedAttachedToClaim): most fields are
    /// locked until Edit Anyway (SetControlsAttachedToClaim).
    pub started_attached: bool,
    /// Attached to a claim that isn't a preauthorization: Delete and Add Estimate stay off, and the warning shows.
    pub attached_claim: bool,
    /// Edit Anyway was pressed (the locked fields opened, tooth and surfaces still read-only).
    pub edit_anyway: bool,
    /// Linked to an ortho case when the window opened: fee, Change, Do Not Bill To Ins, discount and the adjustment
    /// buttons are disabled, and Edit Anyway refuses.
    pub ortho_linked: bool,
    /// Set Complete's OK to go on when the procedure's appointment was deleted by another user.
    pub apt_deleted_ok: bool,
    /// Tooth range codes: the permanent tooth numbers shown (and stored) as primary teeth (_listPriTeeths).
    pub pri_teeth: Vec<String>,
    /// ShowFeatureMedicalInsurance: the Medical tab shows (and Save writes its boxes).
    pub medical: bool,
}

/// The Medical tab's boxes (shown when ShowFeatureMedicalInsurance is on).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcMedFields {
    pub medical_code: String,
    /// checkIcdVersion: ICD-10 when checked (loaded checked unless the procedure is ICD-9).
    pub icd10: bool,
    pub diag: [String; 4],
    pub princ_diag: bool,
    pub code_mod: [String; 4],
    pub unit_qty: String,
    /// ProcUnitQtyType.
    pub unit_type: i64,
    pub rev_code: String,
    /// EnumProcDrugUnit.
    pub drug_unit: i64,
    pub drug_qty: String,
    /// The ordering provider override (_provNumSelectedOrder) or the ordering referral (_referralOrdering); at most
    /// one is set.
    pub prov_order: i64,
    pub referral_order: i64,
    /// checkIsEmergency (ProcUrgency.Emergency).
    pub emergency: bool,
}

/// Set Complete's OK/Cancel question when the appointment is gone (the window asks it, then calls Set Complete again).
pub const APT_DELETED: &str = "Appointment has been deleted by another user. Continue with setting this procedure complete?";

/// Procedures.IsAttachedToClaim with the procedure's claimprocs.
pub(crate) fn is_attached_to_claim(proc_num: i64, cps: &[ClaimProc], preauth: bool) -> bool {
    cps.iter().any(|c| {
        c.proc_num == proc_num
            && c.claim_num > 0
            && (matches!(c.status, ClaimProcStatus::CapClaim | ClaimProcStatus::NotReceived | ClaimProcStatus::Received | ClaimProcStatus::Supplemental)
                || (c.status == ClaimProcStatus::Preauth && preauth))
    })
}

/// The message ProcedureL.IsProcCompleteAttachedToClaim shows.
pub const COMPLETE_ON_CLAIM: &str = "This is a completed procedure that is attached to a claim.  You must remove the procedure from the claim or delete the claim before editing the status.";

/// What the user typed or picked.
#[derive(Clone, Debug, Default)]
pub struct ProcFields {
    pub date: String,
    pub date_tp: String,
    pub tooth: String,
    pub surf: String,
    /// Quadrant (UR, UL, LR, LL), sextant (1 to 6) or arch (U, L), as 24.3 keeps it in Surf.
    pub area: String,
    /// The tooth range, as picked.
    pub range: Vec<String>,
    pub fee: String,
    pub discount: String,
    pub status: ProcStat,
    pub prov_num: i64,
    pub clinic_num: i64,
    pub dx: i64,
    pub prognosis: i64,
    pub priority: i64,
    pub place: i64,
    pub billing_type_one: i64,
    pub billing_type_two: i64,
    pub note: String,
    /// The signature box: None while the stored signature still shows; Some(points) once it was cleared or drawn
    /// ("" when blank).
    pub sig: Option<String>,
    pub claim_note: String,
    pub billing_note: String,
    pub hide_graphics: bool,
    /// Prosthesis: 0 no, 1 initial, 2 replacement; and the original date.
    pub prosth: usize,
    pub date_original_prosth: String,
    pub is_date_prosth_est: bool,
    /// textTimeStart, and textTimeEnd (shown with ShowFeatureMedicalInsurance).
    pub time_start: String,
    pub time_end: String,
    /// The Medical tab's boxes, when it shows.
    pub med: Option<ProcMedFields>,
}

/// The questions Save may ask (yes or no).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcQuestion {
    ProsthDate,
    AdjustmentsGo,
    SplitProv,
    AdjProv,
    /// FrmAutoCodeLessIntrusive (the text is in ProcEdit::auto_text): Yes changes the code and fee.
    AutoCode,
    /// No to the auto code question: Save goes on with the code as it is.
    AutoCodeNo,
    /// TryValidateProcFee's Yes/No (ProcFeeUpdatePrompt 2): the new provider changes the patient portion. Yes updates
    /// the fee.
    FeePatPortion,
    /// The same for ProcFeeUpdatePrompt 3: the new provider's fee differs.
    FeeAmount,
    /// No to either: the fee stays.
    FeeNo,
    /// EntriesAreValid's Yes/No when the code has a drug NDC and the unit or quantity is blank.
    DrugQty,
    /// Another user changed a signed note and left the box blank: OK removes the previous signature.
    NotResigned,
}

impl ProcQuestion {
    pub fn text(self) -> &'static str {
        match self {
            ProcQuestion::ProsthDate => "Prosthesis date not entered. Continue anyway?",
            ProcQuestion::AdjustmentsGo => "This procedure has adjustments attached to it. Changing the status from completed will delete any adjustments for the procedure. Continue?",
            ProcQuestion::SplitProv => "The provider for the associated payment splits will be changed to match the provider on the procedure. Continue?",
            ProcQuestion::AdjProv => "The provider for the associated adjustments will be changed to match the provider on the procedure. Continue?",
            ProcQuestion::AutoCode | ProcQuestion::AutoCodeNo => "Change procedure code and fee?",
            ProcQuestion::DrugQty => "Drug quantity and unit are not entered.  Continue anyway?",
            ProcQuestion::NotResigned => "The signature box has not been re-signed.  Continuing will remove the previous signature from this procedure.  Exit anyway?",
            ProcQuestion::FeePatPortion | ProcQuestion::FeeNo => "The procedure's newly selected provider will change the fee.  Would you like to update the procedure's fee to the newly selected provider's fee?",
            ProcQuestion::FeeAmount => "Would you like to update procedure fee amounts to the newly selected provider's fees?",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcSave {
    Done,
    Ask(ProcQuestion),
}

/// Procedures.GetDateForPermCheck.
fn perm_date(p: &Procedure, date: Option<NaiveDate>) -> NaiveDate {
    if matches!(p.proc_status, ProcStat::EO | ProcStat::EC | ProcStat::TP | ProcStat::TPi) {
        return p.date_entry_c;
    }
    date.unwrap_or(p.proc_date)
}

/// GroupPermissions.SwitchExistingPermissionIfNeeded.
fn existing(perm: EnumPermType, p: &Procedure) -> EnumPermType {
    if matches!(p.proc_status, ProcStat::EO | ProcStat::EC) {
        EnumPermType::ProcExistingEdit
    } else {
        perm
    }
}

fn is_done(s: ProcStat) -> bool {
    matches!(s, ProcStat::C | ProcStat::EO | ProcStat::EC)
}

/// Removes [[auto note]] prompts.
fn strip_prompts(note: &str) -> String {
    let mut out = String::new();
    let mut rest = note;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        match after.char_indices().skip(1).find(|(i, _)| after[*i..].starts_with("]]")) {
            Some((end, _)) => {
                out += &rest[..start];
                rest = &after[end + 2..];
            }
            None => break,
        }
    }
    out + rest
}

impl Session {
    /// FormProcEdit's load. `is_new` for a procedure charted a moment ago that the window fills in.
    pub fn proc_edit_open(&mut self, proc_num: i64, is_new: bool) -> Result<ProcEdit> {
        self.proc_edit_open_as(proc_num, is_new, None)
    }

    /// As `proc_edit_open`; a new procedure from the Chart opens with the status picked there (AddProcedure).
    pub fn proc_edit_open_as(&mut self, proc_num: i64, is_new: bool, status: Option<ProcStat>) -> Result<ProcEdit> {
        let Some(mut proc) = self.db.select_one::<Procedure>(proc_num)? else { return fail("Procedure not found.") };
        if let Some(st) = status {
            proc.proc_status = st;
        }
        let code = self.db.select_one::<ProcedureCode>(proc.code_num)?.unwrap_or_default();
        let patient = self.db.select_one::<Patient>(proc.pat_num)?.unwrap_or_default();
        // What this window does not do yet.
        if proc.proc_num_lab != 0 {
            return not_built("Lab fee procedures");
        }
        let ortho_linked = !self.db.select::<OrthoProcLink>("WHERE ProcNum = ?", (proc_num,))?.is_empty();
        let medical = self.pref_is("ShowFeatureMedicalInsurance", "1")?;
        if code.is_canadian_lab {
            return not_built("Canadian lab fees");
        }
        let claim_procs = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (proc_num,))?;
        let started_attached = is_attached_to_claim(proc_num, &claim_procs, true);
        let attached_claim = is_attached_to_claim(proc_num, &claim_procs, false);
        if is_new && proc.proc_status == ProcStat::C {
            self.require_dated(EnumPermType::ProcComplCreate, proc.proc_date, 0, -1.0)?;
        }
        let note_row = self.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC, ProcNoteNum DESC LIMIT 1", (proc_num,))?.pop().unwrap_or_default();
        let signed = !note_row.signature.is_empty();
        let sig_shown = crate::signatures::fill_default(&crate::signatures::proc_note_key(&note_row.note, note_row.user_num), &note_row.signature);
        let note_user_name = if note_row.user_num == 0 { String::new() } else { self.db.select_one::<Userod>(note_row.user_num)?.map(|u| u.user_name).unwrap_or_default() };
        // Userods.CanUserSignNote: with NotesProviderSignatureOnly, only providers sign.
        let can_sign = !(self.pref_is("NotesProviderSignatureOnly", "1")? && self.user.prov_num == 0);
        let mut statuses = vec![(ProcStat::TP, "Treatment Planned"), (ProcStat::C, "Complete")];
        if !self.pref_is("EasyHideClinical", "1")? {
            statuses.extend([(ProcStat::EC, "Existing-Current Prov"), (ProcStat::EO, "Existing-Other Prov"), (ProcStat::R, "Referred Out"), (ProcStat::Cn, "Condition")]);
        }
        if proc.proc_status == ProcStat::TPi {
            statuses.push((ProcStat::TPi, "Treatment Planned Inactive"));
        }
        let defs = |s: &mut Session, cat: DefCat| s.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,));
        let diagnoses = defs(self, DefCat::Diagnosis)?;
        let prognoses = defs(self, DefCat::Prognosis)?;
        let priorities = defs(self, DefCat::TxPriorities)?;
        let billing_types = defs(self, DefCat::BillingTypes)?;
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let adjustments = self.db.select::<Adjustment>("WHERE ProcNum = ? ORDER BY AdjDate", (proc_num,))?;
        let splits = self.db.select::<PaySplit>("WHERE ProcNum = ? ORDER BY DatePay", (proc_num,))?;
        let can_edit_note = self.permissions(EnumPermType::ProcedureNoteFull).map(|r| !r.is_empty())?
            || (self.permissions(EnumPermType::ProcedureNoteUser).map(|r| !r.is_empty())? && (note_row.user_num == self.user.user_num || !signed));
        let mut old = proc.clone();
        if is_new {
            old.proc_status = ProcStat::D;
        }
        let mut v = ProcEdit {
            opened_status: proc.proc_status,
            proc,
            old,
            is_new,
            code,
            patient,
            note: note_row.note,
            note_user: note_row.user_num,
            signed,
            signature: note_row.signature.clone(),
            sig_shown,
            note_user_name,
            can_sign,
            statuses,
            providers,
            diagnoses,
            prognoses,
            priorities,
            billing_types,
            claim_procs,
            adjustments,
            splits,
            ins_rows: vec![],
            pay_rows: vec![],
            adj_rows: vec![],
            can_edit_note,
            auto_text: String::new(),
            started_attached,
            attached_claim,
            edit_anyway: false,
            ortho_linked,
            apt_deleted_ok: false,
            pri_teeth: vec![],
            medical,
        };
        if area_range(&v.code) {
            // ToothInitials.GetPriTeeth, then the range's own teeth: primary ones count as primary, permanent ones not.
            for t in self.db.select::<ToothInitial>("WHERE PatNum = ? AND InitialType = ?", (v.proc.pat_num, ToothInitialType::Primary.0))? {
                if t.tooth_num.parse::<i64>().is_ok_and(|n| (1..=32).contains(&n)) {
                    v.pri_teeth.push(t.tooth_num.clone());
                }
            }
            for t in v.proc.tooth_range.split(',').filter(|t| !t.is_empty()) {
                if crate::tooth_chart::is_primary(t) {
                    v.pri_teeth.push(crate::tooth_chart::to_int(t).to_string());
                } else if let Some(i) = v.pri_teeth.iter().position(|x| x == t) {
                    v.pri_teeth.remove(i);
                }
            }
        }
        self.proc_edit_rows(&mut v)?;
        Ok(v)
    }

    /// Edit Anyway (butEditAnyway_Click): HasPermissionsToEditProcWithClaim, then the locked fields open.
    pub fn proc_edit_anyway(&mut self, v: &mut ProcEdit) -> Result<()> {
        let claim_nums: Vec<i64> = v.claim_procs.iter().map(|c| c.claim_num).filter(|n| *n != 0).collect();
        let mut sent_preauth = false;
        let mut sent_claim = false;
        for n in &claim_nums {
            if let Some(c) = self.db.select_one::<Claim>(*n)? {
                if c.claim_status == "R" || c.claim_status == "S" {
                    sent_preauth |= c.claim_type == "PreAuth";
                    sent_claim |= c.claim_type != "PreAuth";
                }
            }
        }
        // GetOldestClaimDate (without preauths) and GetOldestPreAuth: the oldest date sent, or today.
        let today = self.today();
        let mut oldest_claim = today;
        let mut oldest_preauth = today;
        for cp in &v.claim_procs {
            if cp.claim_num == 0 {
                continue;
            }
            let Some(c) = self.db.select_one::<Claim>(cp.claim_num)? else { continue };
            if matches!(cp.status, ClaimProcStatus::CapClaim | ClaimProcStatus::NotReceived | ClaimProcStatus::Received | ClaimProcStatus::Supplemental) && c.date_sent < oldest_claim {
                oldest_claim = c.date_sent;
            }
            if cp.status == ClaimProcStatus::Preauth && c.date_sent < oldest_preauth {
                oldest_preauth = c.date_sent;
            }
        }
        if sent_preauth {
            self.require_dated(EnumPermType::PreAuthSentEdit, oldest_preauth, 0, -1.0)?;
        }
        if sent_claim {
            self.require_dated(EnumPermType::ClaimSentEdit, oldest_claim, 0, -1.0)?;
        }
        if v.ortho_linked {
            return fail(crate::ortho_case::ORTHO_EDIT_ANYWAY);
        }
        v.edit_anyway = true;
        Ok(())
    }

    pub(crate) fn proc_edit_rows(&mut self, v: &mut ProcEdit) -> Result<()> {
        v.ins_rows.clear();
        for c in &v.claim_procs {
            let carrier = match self.db.select_one::<InsPlan>(c.plan_num)? {
                Some(p) => self.db.select_one::<Carrier>(p.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default(),
                None => String::new(),
            };
            let est = if c.ins_est_total_override != -1.0 { c.ins_est_total_override } else { c.ins_est_total };
            v.ins_rows.push([carrier, format!("{:?}", c.status), format!("{est:.2}"), format!("{:.2}", c.ins_pay_amt), format!("{:.2}", c.write_off)]);
        }
        v.pay_rows = v.splits.iter().map(|s| [short_date(s.date_pay), format!("{:.2}", s.split_amt), String::new()]).collect();
        v.adj_rows.clear();
        for a in &v.adjustments {
            let name = self.db.select_one::<Def>(a.adj_type)?.map(|d| d.item_name).unwrap_or_default();
            v.adj_rows.push([short_date(a.adj_date), format!("{:.2}", a.adj_amt), name]);
        }
        Ok(())
    }

    /// The fields as the window fills them.
    pub fn proc_edit_fields(&self, v: &ProcEdit) -> ProcFields {
        let p = &v.proc;
        let d = |x: NaiveDate| if x.year() < 1880 { String::new() } else { short_date(x) };
        let area = match v.code.treat_area {
            TreatmentArea::Quad | TreatmentArea::Sextant | TreatmentArea::Arch => p.surf.clone(),
            _ => String::new(),
        };
        ProcFields {
            date: d(p.proc_date),
            date_tp: d(p.date_tp),
            tooth: if matches!(v.code.treat_area, TreatmentArea::Surf | TreatmentArea::Tooth) { p.tooth_num.clone() } else { String::new() },
            surf: if v.code.treat_area == TreatmentArea::Surf { surf_to_db(&p.surf, &p.tooth_num) } else { String::new() },
            area,
            range: if p.tooth_range.is_empty() { vec![] } else { p.tooth_range.split(',').map(|t| if crate::tooth_chart::is_primary(t) { crate::tooth_chart::to_int(t).to_string() } else { t.to_string() }).collect() },
            fee: format!("{:.2}", p.proc_fee),
            discount: format!("{:.2}", p.discount),
            status: p.proc_status,
            prov_num: p.prov_num,
            clinic_num: p.clinic_num,
            dx: p.dx,
            prognosis: p.prognosis,
            priority: p.priority,
            place: p.place_service.0,
            billing_type_one: p.billing_type_one,
            billing_type_two: p.billing_type_two,
            note: v.note.clone(),
            sig: None,
            claim_note: p.claim_note.clone(),
            billing_note: p.billing_note.clone(),
            hide_graphics: p.hide_graphics,
            prosth: match p.prosthesis.as_str() {
                "I" => 1,
                "R" => 2,
                _ => 0,
            },
            date_original_prosth: d(p.date_original_prosth),
            is_date_prosth_est: p.is_date_prosth_est,
            time_start: short_time_of(p.proc_time),
            time_end: if v.medical { short_time_of(p.proc_time_end) } else { String::new() },
            med: v.medical.then(|| med_from(p)),
        }
    }

    /// comboProcStatus_SelectionChangeCommitted. Returns the message 24.3 shows, if any; the fields follow the choice.
    pub fn proc_edit_status(&mut self, v: &mut ProcEdit, f: &mut ProcFields, status: ProcStat) -> Result<Option<String>> {
        let today = self.db.now()?.date();
        match status {
            ProcStat::TP => {
                v.proc.proc_status = ProcStat::TP;
                if v.proc.proc_fee == 0.0 {
                    let data = self.ins_data(v.patient.pat_num)?;
                    let pat = v.patient.clone();
                    v.proc.proc_fee = self.proc_fee(&data, &pat, &v.proc)?;
                    f.fee = format!("{:.2}", v.proc.proc_fee);
                }
            }
            ProcStat::C => {
                let refused = if !self.pref_is("AllowSettingProcsComplete", "1")? {
                    Some("Set the procedure complete by setting the appointment complete. If you want to be able to set procedures complete, you must turn on that option in Setup | Preferences | Chart - Procedures.".to_string())
                } else {
                    let date = parse_short_date(&f.date).unwrap_or(cd_model::table::MIN_DATE);
                    self.require_dated(EnumPermType::ProcComplCreate, date, v.proc.code_num, f.fee.trim().parse().unwrap_or(0.0)).err().map(|e| e.0)
                };
                if let Some(m) = refused {
                    f.status = v.proc.proc_status;
                    return Ok(Some(m));
                }
                if v.proc.apt_num != 0 {
                    let a = self.db.select_one::<Appointment>(v.proc.apt_num)?.unwrap_or_default();
                    if a.apt_date_time.date() > today {
                        f.status = v.proc.proc_status;
                        return Ok(Some(format!("Not allowed because procedure is attached to a future appointment with a date of {}", short_date(a.apt_date_time.date()))));
                    }
                    f.date = short_date(if a.apt_date_time.year() < 1880 { today } else { a.apt_date_time.date() });
                } else {
                    f.date = short_date(today);
                }
                if v.code.proc_code != "D9986" && v.code.proc_code != "D9987" {
                    self.first_visit_situation2(v.patient.pat_num)?;
                }
                v.proc.proc_status = ProcStat::C;
            }
            ProcStat::EC | ProcStat::EO | ProcStat::R | ProcStat::Cn => v.proc.proc_status = status,
            _ => {}
        }
        f.status = status;
        Ok(None)
    }

    /// Procedures.SetDateFirstVisit, situation 2.
    fn first_visit_situation2(&mut self, pat_num: i64) -> Result<()> {
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let now = self.db.now()?;
        if pat.date_first_visit.year() > 1880 && pat.date_first_visit.and_hms_opt(0, 0, 0).unwrap() < now - chrono::Duration::days(7) {
            return Ok(());
        }
        let done = self.db.rows(
            "SELECT COUNT(*) from procedurelog INNER JOIN procedurecode on procedurecode.CodeNum = procedurelog.CodeNum AND procedurecode.ProcCode NOT IN ('D9986','D9987') WHERE PatNum = ? AND ProcStatus = '2'",
            (pat_num,),
        )?;
        if done.first().map_or(0, |r| r[0].as_i64()) > 0 {
            return Ok(());
        }
        self.db.execute("UPDATE patient SET DateFirstVisit = ? WHERE PatNum = ?", (self.today().format("%Y-%m-%d").to_string(), pat_num))?;
        Ok(())
    }

    /// butSetComplete_Click, up to the save it ends with. Returns 24.3's message when it stops.
    pub fn proc_edit_set_complete(&mut self, v: &mut ProcEdit, f: &mut ProcFields) -> Result<Option<String>> {
        if v.old.proc_status == ProcStat::C {
            return Ok(Some("Procedure was already set complete.".into()));
        }
        if !self.pref_is("AllowSettingProcsComplete", "1")? {
            return Ok(Some("Set the procedure complete by setting the appointment complete. If you want to be able to set procedures complete, you must turn on that option in Setup | Preferences | Chart - Procedures.".into()));
        }
        if self.db.select_one::<Def>(v.code.proc_cat)?.is_some_and(|d| d.is_hidden) {
            return Ok(Some(format!("Procedure cannot be set complete because it is in a hidden category: {}", v.code.proc_code)));
        }
        let now = self.db.now()?;
        let date = if v.proc.apt_num != 0 {
            match self.db.select_one::<Appointment>(v.proc.apt_num)? {
                None => {
                    if !v.apt_deleted_ok {
                        return Ok(Some(APT_DELETED.into()));
                    }
                    // The appointment is detached and the procedure dated now.
                    v.proc.apt_num = 0;
                    now.date()
                }
                Some(a) => {
                    if a.apt_date_time.date() > now.date() {
                        return Ok(Some(format!("Not allowed because procedure is attached to a future appointment with a date of {}", short_date(a.apt_date_time.date()))));
                    }
                    if a.apt_date_time.year() < 1880 { now.date() } else { a.apt_date_time.date() }
                }
            }
        } else {
            now.date()
        };
        if let Err(e) = self.require_dated(EnumPermType::ProcComplCreate, date, v.proc.code_num, f.fee.trim().parse().unwrap_or(0.0)) {
            return Ok(Some(e.0));
        }
        if v.code.proc_code != "D9986" && v.code.proc_code != "D9987" {
            self.first_visit_situation2(v.patient.pat_num)?;
        }
        f.date = short_date(date);
        if v.code.paint_type == ToothPaintingType::Extraction {
            let (pat, tooth) = (v.proc.pat_num, v.proc.tooth_num.clone());
            self.db.execute("DELETE FROM toothinitial WHERE PatNum = ? AND ToothNum = ? AND InitialType = ?", (pat, tooth.clone(), ToothInitialType::Missing.0))?;
            self.db.insert(&mut ToothInitial { pat_num: pat, tooth_num: tooth, initial_type: ToothInitialType::Missing, ..Default::default() })?;
        }
        v.proc.proc_status = ProcStat::C;
        v.proc.site_num = v.patient.site_num;
        f.status = ProcStat::C;
        f.note = self.complete_note_helper(v, f.prov_num, &f.note)?;
        f.place = self.db.pref("DefaultProcedurePlaceService")?.and_then(|x| x.parse().ok()).unwrap_or(0);
        Ok(None)
    }

    /// ProcNotes.SetProcCompleteNoteHelper (not quick add).
    fn complete_note_helper(&mut self, v: &ProcEdit, prov_num: i64, current: &str) -> Result<String> {
        let mut note = current.to_string();
        let mut default = String::new();
        let get = |s: &mut Session, status: ProcStat| -> Result<String> {
            let rows = s.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ?", (prov_num, v.proc.code_num))?;
            Ok(rows.iter().find(|n| n.proc_status == status).map(|n| n.note.clone()).unwrap_or_else(|| if status == ProcStat::TP { v.code.default_tp_note.clone() } else { v.code.default_note.clone() }))
        };
        if v.old.proc_status != ProcStat::C && v.proc.proc_status == ProcStat::C {
            default += &get(self, ProcStat::C)?;
            if !note.is_empty() && !default.is_empty() {
                note += "\r\n";
            }
            note += &default;
        }
        if v.proc.proc_status == ProcStat::TP && v.old.proc_status == ProcStat::D {
            default += &get(self, ProcStat::TP)?;
            if !note.is_empty() && !default.is_empty() {
                note += "\r\n";
            }
            note += &default;
        }
        if !self.pref_is("ProcPromptForAutoNote", "1")? {
            note = strip_prompts(&note);
        }
        Ok(note)
    }

    /// Save (butSave_Click): EntriesAreValid, the note helper, SaveAndClose, then the estimates as the window closes.
    /// `answered`: the questions answered yes so far.
    pub fn proc_edit_save(&mut self, v: &mut ProcEdit, f: &mut ProcFields, answered: &[ProcQuestion], from_set_complete: bool) -> Result<ProcSave> {
        let yes = |q: ProcQuestion| answered.contains(&q);
        let today = self.today();
        let now = self.db.now()?.date();
        // EntriesAreValid ------------------------------------------------------------------------------------------
        let date_ok = f.date.trim().is_empty() || parse_short_date(&f.date).is_some();
        let fee: Option<f64> = if f.fee.trim().is_empty() { Some(0.0) } else { f.fee.trim().parse().ok() };
        let discount: Option<f64> = if f.discount.trim().is_empty() { Some(0.0) } else { f.discount.trim().parse().ok() };
        if !date_ok || (!f.date_tp.trim().is_empty() && parse_short_date(&f.date_tp).is_none()) || fee.is_none() || discount.is_none() || (!f.date_original_prosth.trim().is_empty() && parse_short_date(&f.date_original_prosth).is_none()) {
            return fail("Please fix data entry errors first.");
        }
        let fee = fee.unwrap();
        // ProcNoteSigsBlockedAutoNoteIncomplete: a changed, signed note can't keep auto note prompts.
        if f.sig.as_ref().is_some_and(|x| !x.trim().is_empty()) && crate::signatures::has_auto_note_prompt(&f.note) && self.pref_is("ProcNoteSigsBlockedAutoNoteIncomplete", "1")? {
            return fail("Remaining auto note prompts must be completed to sign this note. Use Edit Auto Note to resume.");
        }
        if v.proc.proc_status != ProcStat::EO && f.date.trim().is_empty() {
            return fail("Please enter a date first.");
        }
        let mut date = parse_short_date(&f.date).unwrap_or(cd_model::table::MIN_DATE);
        if f.note.contains(&"\r\n".repeat(50)) || f.note.contains(&"\n".repeat(50)) {
            return fail("The notes contain 50 or more consecutive blank lines. Probably unintentional and must be fixed.");
        }
        // Procedures.AreTimesValid.
        if v.medical {
            if !validate_time(&f.time_start) {
                return fail("Start time is invalid.");
            }
            if !validate_time(&f.time_end) {
                return fail("End time is invalid.");
            }
        } else if !f.time_start.is_empty() && dt_parse_time(&f.time_start).is_none() {
            return fail("Start time is invalid.");
        }
        // The Medical tab's boxes hold the procedure's values when the tab is not shown (24.3 checks them all the same).
        let shown = f.med.clone().unwrap_or_else(|| med_from(&v.proc));
        // IsQuantityValid (PIn.Int: unreadable is 0).
        if shown.unit_qty.trim().parse::<i32>().unwrap_or(0) < 1 {
            return fail("Qty not valid.  Typical value is 1.");
        }
        if f.prov_num == 0 {
            return fail("You must select a provider first.");
        }
        if v.ortho_linked && v.old.proc_status == ProcStat::C && v.proc.proc_status != ProcStat::C {
            return fail("The status of a completed procedure that is attached to an ortho case cannot be changed. Detach the procedure from the ortho case or delete the ortho case first.");
        }
        let area = v.code.treat_area;
        if area == TreatmentArea::Surf {
            let tooth = f.tooth.trim();
            let tidy = surf_to_db(&f.surf, if tooth.is_empty() || !is_valid_tooth(tooth) { "" } else { tooth });
            if f.surf.is_empty() || (!tooth.is_empty() && !is_valid_tooth(tooth)) || tidy.is_empty() {
                return fail("Please fix tooth number or surfaces first.");
            }
        }
        if area == TreatmentArea::Sextant && !matches!(f.area.as_str(), "1" | "2" | "3" | "4" | "5" | "6") {
            return fail("Please fix sextant first.");
        }
        if area == TreatmentArea::Arch && !matches!(f.area.as_str(), "U" | "L") {
            return fail("Please fix arch first.");
        }
        if area == TreatmentArea::Tooth && !is_valid_tooth(f.tooth.trim()) {
            return fail("Please fix tooth number first.");
        }
        {
            let m = &shown;
            if !m.medical_code.is_empty() && self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (m.medical_code.clone(),))?.is_empty() {
                return fail("Invalid medical code.  It must refer to an existing procedure code.");
            }
            if !v.code.drug_ndc.is_empty() && (m.drug_unit == 0 || m.drug_qty.is_empty()) && !yes(ProcQuestion::DrugQty) {
                return Ok(ProcSave::Ask(ProcQuestion::DrugQty));
            }
            if !m.drug_qty.is_empty() && m.drug_qty.trim().parse::<f32>().is_err() {
                return fail("Please fix drug qty first.");
            }
        }
        let status = v.proc.proc_status;
        if status == ProcStat::C && date > now && !self.pref_is("FutureTransDatesAllowed", "1")? {
            return fail("Completed procedures cannot have future dates.");
        }
        if v.old.proc_status != ProcStat::C && status == ProcStat::C {
            if v.proc.apt_num != 0 {
                let a = self.db.select_one::<Appointment>(v.proc.apt_num)?.unwrap_or_default();
                if a.apt_date_time.date() > now {
                    return fail(format!("Not allowed because procedure is attached to a future appointment with a date of {}", short_date(a.apt_date_time.date())));
                }
                if a.apt_date_time.year() >= 1880 {
                    date = a.apt_date_time.date();
                }
            }
            self.require_dated(EnumPermType::ProcComplCreate, date, 0, -1.0)?;
        } else if !v.is_new && is_done(v.old.proc_status) {
            self.check_perms_and_lock(v, date, fee)?;
        }
        if v.code.is_prosth && (f.prosth == 0 || (f.prosth == 2 && f.date_original_prosth.trim().is_empty())) && !yes(ProcQuestion::ProsthDate) {
            return Ok(ProcSave::Ask(ProcQuestion::ProsthDate));
        }
        if area == TreatmentArea::Quad && !matches!(f.area.as_str(), "UR" | "UL" | "LR" | "LL") {
            return fail("Please select a quadrant.");
        }
        // butSave_Click after EntriesAreValid: a completed procedure on a claim keeps its status (the window puts Complete back).
        if v.proc.proc_status != ProcStat::C && v.old.proc_status == ProcStat::C && is_attached_to_claim(v.old.proc_num, &v.claim_procs, false) {
            v.proc.proc_status = ProcStat::C;
            f.status = ProcStat::C;
            v.edit_anyway = false;
            return fail(COMPLETE_ON_CLAIM);
        }
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
        if v.old.prov_num != f.prov_num && self.pref_is("ProcProvChangesClaimProcWithClaim", "1")? && v.claim_procs.iter().any(|c| matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::Supplemental | ClaimProcStatus::CapClaim)) {
            return fail("The provider cannot be changed when this procedure is attached to a claim.");
        }
        f.date = short_date(date);
        // What this program does not do yet, before anything is written.
        self.refuse_proc_save(v, f)?;
        // butSave_Click: another user changed the signed note (_hasUserChanged): asked to re-sign when the box is blank,
        // and the note's author gets the SignatureCleared alert when subscribed.
        let sig_changed = f.sig.is_some() || f.note != v.note;
        let user_changed = sig_changed && v.note_user != 0 && !v.note_user_name.is_empty() && v.note_user_name != self.user.user_name;
        if user_changed && !v.signature.is_empty() {
            let blank = f.sig.as_ref().is_none_or(|x| x.trim().is_empty());
            if blank && !yes(ProcQuestion::NotResigned) {
                return Ok(ProcSave::Ask(ProcQuestion::NotResigned));
            }
            let text = format!("Procedure Note Changed for PatNum: {} Date: {} Procedure Code: {}", v.old.pat_num, crate::format::short_date_raw(v.old.proc_date), v.code.proc_code);
            self.signature_cleared_alert(v.note_user, v.old.clinic_num, text)?;
        }
        // butSave_Click: the default note when completing (or a TP with no note).
        if !from_set_complete && (status == ProcStat::C || (status == ProcStat::TP && f.note.is_empty())) {
            f.note = self.complete_note_helper(v, f.prov_num, &f.note)?;
        }
        // SaveAndClose -------------------------------------------------------------------------------------------
        let mut p = v.proc.clone();
        p.pat_num = v.patient.pat_num;
        p.discount = discount.unwrap();
        p.prov_num = f.prov_num;
        p.clinic_num = f.clinic_num;
        // Procedures.UpdateProcedureFields: the Medical tab's boxes (as loaded when the tab is not shown).
        let loaded = med_from(&v.proc);
        {
            let m = f.med.as_ref().unwrap_or(&loaded);
            p.medical_code = m.medical_code.clone();
            p.icd_version = if m.icd10 { 10 } else { 9 };
            let codes: Vec<String> = m.diag.iter().filter(|x| !x.is_empty()).cloned().collect();
            p.diagnostic_code = codes.first().cloned().unwrap_or_default();
            p.diagnostic_code2 = codes.get(1).cloned().unwrap_or_default();
            p.diagnostic_code3 = codes.get(2).cloned().unwrap_or_default();
            p.diagnostic_code4 = codes.get(3).cloned().unwrap_or_default();
            p.is_princ_diag = m.princ_diag;
            p.code_mod1 = m.code_mod[0].clone();
            p.code_mod2 = m.code_mod[1].clone();
            p.code_mod3 = m.code_mod[2].clone();
            p.code_mod4 = m.code_mod[3].clone();
            p.unit_qty = m.unit_qty.trim().parse().unwrap_or(0);
            p.unit_qty_type = ProcUnitQtyType(m.unit_type);
            p.rev_code = m.rev_code.clone();
            p.drug_unit = EnumProcDrugUnit(m.drug_unit);
            p.drug_qty = m.drug_qty.trim().parse().unwrap_or(0.0);
            p.prov_order_override = m.prov_order;
            // SetOrderingReferral(null) when the referral could not be read: neither is kept.
            p.ordering_referral_num = if m.prov_order == 0 && m.referral_order != 0 && self.db.select_one::<Referral>(m.referral_order)?.is_some() { m.referral_order } else { 0 };
            p.urgency = if m.emergency { ProcUrgency::Emergency } else { ProcUrgency::Normal };
        }
        // ClaimProcs.TrySetProvFromProc: estimates follow the procedure's provider unless set apart.
        let all = self.pref_is("ProcProvChangesClaimProcWithClaim", "1")?;
        let mut prov_synced: Vec<i64> = vec![];
        for c in v.claim_procs.iter_mut() {
            if (all || !matches!(c.status, ClaimProcStatus::Received | ClaimProcStatus::NotReceived | ClaimProcStatus::CapClaim)) && c.prov_num != p.prov_num {
                // 24.3 saves the whole estimate row as the window closes; the estimate pass here writes only what
                // it changes, so the provider is written with the rest of the save below.
                c.prov_num = p.prov_num;
                prov_synced.push(c.claim_proc_num);
            }
        }
        // VerifyProviderChange.
        let mut split_prov = false;
        let mut adj_prov = false;
        if p.prov_num != v.old.prov_num {
            let splits = self.db.select::<PaySplit>("WHERE ProcNum = ?", (p.proc_num,))?;
            for s in &splits {
                let pay_date = self.db.select_one::<Payment>(s.pay_num)?.map_or(today, |x| x.pay_date);
                self.require_dated(EnumPermType::PaymentEdit, pay_date, 0, -1.0)?;
                if p.prov_num != s.prov_num {
                    split_prov = true;
                }
            }
            if split_prov && !yes(ProcQuestion::SplitProv) {
                return Ok(ProcSave::Ask(ProcQuestion::SplitProv));
            }
            let rigorous = self.db.pref("RigorousAdjustments")?.and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) == 0;
            for a in &v.adjustments {
                self.require_dated(EnumPermType::AdjustmentEdit, a.adj_date, 0, -1.0)?;
                if p.prov_num != a.prov_num && rigorous {
                    adj_prov = true;
                }
            }
            if adj_prov && !yes(ProcQuestion::AdjProv) {
                return Ok(ProcSave::Ask(ProcQuestion::AdjProv));
            }
        }
        // VerifyCompletedProcStatusChange.
        if v.old.proc_status == ProcStat::C && p.proc_status != ProcStat::C {
            if !self.db.select::<Adjustment>("WHERE ProcNum = ?", (p.proc_num,))?.is_empty() && !yes(ProcQuestion::AdjustmentsGo) {
                return Ok(ProcSave::Ask(ProcQuestion::AdjustmentsGo));
            }
            let sum: f64 = v.splits.iter().map(|s| s.split_amt).sum();
            if sum != 0.0 {
                return fail("Not allowed to modify the status of a procedure that has payments attached to it. Detach payments from the procedure first.");
            }
        } else if v.old.proc_status != ProcStat::C && p.proc_status == ProcStat::C {
            if self.db.select_one::<Def>(v.code.proc_cat)?.is_some_and(|d| d.is_hidden) {
                return fail(format!("Procedure cannot be set complete because it is in a hidden category: {}", v.code.proc_code));
            }
            p.date_entry_c = now;
            if p.diagnostic_code.is_empty() {
                if v.code.diagnostic_codes.is_empty() {
                    p.diagnostic_code = self.db.pref("ICD9DefaultForNewProcs")?.unwrap_or_default();
                } else {
                    let list: Vec<&str> = v.code.diagnostic_codes.split(',').collect();
                    p.diagnostic_code = list[0].to_string();
                    p.diagnostic_code2 = list.get(1).map_or(String::new(), |x| x.to_string());
                    p.diagnostic_code3 = list.get(2).map_or(String::new(), |x| x.to_string());
                    p.diagnostic_code4 = list.get(3).map_or(String::new(), |x| x.to_string());
                }
                p.icd_version = self.db.pref("DxIcdVersion")?.and_then(|x| x.parse().ok()).unwrap_or(0);
            }
        }
        // SetMiscDateAndTimeEditFields.
        if p.date_tp.year() > 1880 || !f.date_tp.trim().is_empty() {
            p.date_tp = parse_short_date(&f.date_tp).unwrap_or(cd_model::table::MIN_DATE);
        }
        p.proc_date = date;
        // PIn.DateT of the start box; with medical insurance, ParseTime of both boxes.
        let hm = |t: TimeDelta| TimeDelta::minutes(t.num_minutes());
        p.proc_time = hm(dt_parse_time(&f.time_start).unwrap_or_default());
        if v.medical {
            p.proc_time = hm(parse_time_mil(&f.time_start));
            p.proc_time_end = hm(parse_time_mil(&f.time_end));
        }
        for c in v.claim_procs.iter_mut() {
            if c.date_cp != date && date.year() > 1880 {
                let before = c.clone();
                c.proc_date = date;
                self.db.update(&*c, &before)?;
            }
        }
        p.proc_fee = fee;
        // SetAndValidateToothData.
        match area {
            TreatmentArea::None | TreatmentArea::Mouth => {
                p.surf = String::new();
                p.tooth_num = String::new();
            }
            TreatmentArea::Surf => {
                p.tooth_num = f.tooth.trim().to_uppercase();
                p.surf = surf_to_db(&f.surf, &p.tooth_num);
            }
            TreatmentArea::Tooth => {
                p.surf = String::new();
                p.tooth_num = f.tooth.trim().to_uppercase();
            }
            TreatmentArea::Quad | TreatmentArea::Sextant | TreatmentArea::Arch => {
                p.surf = f.area.clone();
                p.tooth_num = String::new();
            }
            _ => {}
        }
        if area == TreatmentArea::ToothRange || v.code.area_also_tooth_range {
            if f.range.is_empty() {
                return fail("Must pick at least 1 tooth");
            }
            // ClearAdultToothSelections: a tooth flagged primary that has no primary tooth shows blank and is dropped.
            let shown = |t: &String| !v.pri_teeth.contains(t) || !crate::tooth_chart::perm_to_pri(t).is_empty();
            // Upper teeth in order, then lower from 32 down, as the two lists give them.
            let mut upper: Vec<i64> = f.range.iter().filter(|t| shown(t)).filter_map(|t| t.parse().ok()).filter(|n| (1..=16).contains(n)).collect();
            let mut lower: Vec<i64> = f.range.iter().filter(|t| shown(t)).filter_map(|t| t.parse().ok()).filter(|n| (17..=32).contains(n)).collect();
            upper.sort();
            lower.sort_by(|a, b| b.cmp(a));
            if upper.is_empty() && lower.is_empty() {
                return fail("Must pick at least 1 tooth");
            }
            // Teeth flagged primary are stored as primary teeth.
            p.tooth_range = upper
                .iter()
                .chain(lower.iter())
                .map(|n| {
                    let t = n.to_string();
                    if v.pri_teeth.contains(&t) { crate::tooth_chart::perm_to_pri(&t) } else { t }
                })
                .collect::<Vec<_>>()
                .join(",");
            p.tooth_num = String::new();
            if !v.code.area_also_tooth_range {
                p.surf = String::new();
            }
        }
        // Procedures.TryValidateProcFee (before the auto codes): a provider change with the fee untouched, with
        // ProcFeeUpdatePrompt's question when it asks one.
        let mut fee_update = false;
        if p.prov_num != v.old.prov_num && p.proc_fee == v.old.proc_fee {
            let (change, ask) = self.fees_change_pairs(p.pat_num, &[(p.clone(), v.old.clone())])?;
            fee_update = change;
            if change {
                if let Some(ask) = ask {
                    let q = if ask == crate::appt_edit::SaveAsk::FeesAmount { ProcQuestion::FeeAmount } else { ProcQuestion::FeePatPortion };
                    if answered.contains(&ProcQuestion::FeeNo) {
                        fee_update = false;
                    } else if !answered.contains(&q) {
                        return Ok(ProcSave::Ask(q));
                    }
                }
            }
        }
        // Procedures.TryAutoCodesPrompt: a different suggested code would open the auto code window.
        let may = !is_done(v.old.proc_status) || self.require_dated(existing(EnumPermType::ProcCompleteEdit, &p), perm_date(&p, None), 0, -1.0).is_ok();
        let mut auto_code = None;
        if may {
            // 24.3 passes "no tooth selected in the upper range list" as isMandibular.
            let mandibular = !f.range.iter().any(|t| t.parse::<i64>().is_ok_and(|n| (1..=16).contains(&n)));
            let code = v.code.clone();
            let attached = v.claim_procs.iter().any(|c| c.claim_num != 0 && c.proc_num == p.proc_num);
            let recommended = self.recommended_code_num(&p, &code, mandibular, attached)?;
            if recommended != p.code_num {
                if answered.contains(&ProcQuestion::AutoCode) {
                    auto_code = Some(recommended);
                } else if !answered.contains(&ProcQuestion::AutoCodeNo) {
                    let c = self.db.select_one::<ProcedureCode>(recommended)?.unwrap_or_default();
                    v.auto_text = format!("{} ({}) is the recommended procedure code for this procedure.  Change procedure code and fee?", c.proc_code, c.descript);
                    return Ok(ProcSave::Ask(ProcQuestion::AutoCode));
                } else if self.db.pref("ProcEditRequireAutoCodes")?.as_deref() == Some("1") {
                    // The window stays open for the treatment area to be fixed.
                    return fail("Change the treatment area to fit the code, or use the recommended code (Setup, Preferences, ProcEditRequireAutoCodes).");
                } else if matches!(p.proc_status, ProcStat::EC | ProcStat::EO) {
                    p.date_entry_c = self.today();
                }
            }
        }
        // Point of no return.
        for n in &prov_synced {
            self.db.execute("UPDATE claimproc SET ProvNum = ? WHERE ClaimProcNum = ?", (p.prov_num, *n))?;
        }
        if split_prov {
            self.db.execute("UPDATE paysplit SET ProvNum = ?, ClinicNum = ? WHERE ProcNum = ?", (p.prov_num, p.clinic_num, p.proc_num))?;
        }
        if adj_prov {
            for a in v.adjustments.clone() {
                let mut n = a.clone();
                n.prov_num = p.prov_num;
                self.db.update(&n, &a)?;
            }
        }
        // SetNote, and the signature box cleared when the note changed (the user becomes the note's author).
        // SaveSignature: a cleared or drawn box (or a changed note, which clears it) signs the final note as this user.
        let note_changed = f.note != v.note;
        let (new_note_user, new_sig) = if f.sig.is_some() || note_changed {
            let me = self.user.user_num;
            let points = f.sig.clone().unwrap_or_default();
            (me, crate::signatures::sign_default(&crate::signatures::proc_note_key(&f.note, me), &points))
        } else {
            (v.note_user, v.signature.clone())
        };
        // Procedures.SetNote with ProcNoteConcurrencyMerge: when someone saved another note for this procedure while the
        // window was open, both notes are kept, the newest from the database below this one.
        if v.proc.proc_num > 0 && self.pref_is("ProcNoteConcurrencyMerge", "1")? {
            let mut notes = self.db.select::<ProcNote>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
            notes.sort_by(|a, b| b.entry_date_time.cmp(&a.entry_date_time).then(a.proc_note_num.cmp(&b.proc_note_num)));
            if let Some(latest) = notes.first() {
                if latest.note != v.note {
                    let name = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Userod>(n)?.map(|u| u.user_name).unwrap_or_default()) };
                    let now = crate::format::date_time(chrono::Local::now().naive_local());
                    let me = name(self, new_note_user)?;
                    let them = name(self, latest.user_num)?;
                    f.note = format!(
                        "{now}  {me}\r\n{}\r\n------------------------------------------------------\r\n{}  {them}\r\n{}",
                        f.note,
                        crate::format::date_time(latest.entry_date_time),
                        latest.note
                    );
                }
            }
        }
        p.hide_graphics = f.hide_graphics;
        p.dx = f.dx;
        p.prognosis = f.prognosis;
        p.priority = f.priority;
        p.place_service = PlaceOfService(f.place);
        p.billing_type_one = f.billing_type_one;
        p.billing_type_two = f.billing_type_two;
        p.billing_note = f.billing_note.clone();
        // SetProsthEditFields.
        if v.code.is_prosth {
            p.prosthesis = ["", "I", "R"][f.prosth.min(2)].to_string();
            p.date_original_prosth = parse_short_date(&f.date_original_prosth).unwrap_or(cd_model::table::MIN_DATE);
            p.is_date_prosth_est = f.is_date_prosth_est;
        } else {
            p.prosthesis = String::new();
            p.date_original_prosth = cd_model::table::MIN_DATE;
            p.is_date_prosth_est = false;
        }
        p.claim_note = f.claim_note.clone();
        // TryValidateProcFee: a provider change with the fee untouched.
        if fee_update {
            let data = self.ins_data(p.pat_num)?;
            let pat = v.patient.clone();
            p.proc_fee = self.proc_fee(&data, &pat, &p)?;
        }
        // TryAutoCodesPrompt, Yes (asked before anything was written): ApplyAutoCodeToProcedure on the procedure as the
        // window holds it, just before the update.
        if let Some(rec) = auto_code {
            let code = v.code.clone();
            // listBoxTeeth.Text: the first upper tooth selected in the range list.
            let teeth = f.range.iter().filter_map(|t| t.parse::<i64>().ok()).filter(|n| (1..=16).contains(n)).min().map(|n| n.to_string()).unwrap_or_default();
            self.apply_auto_code(&mut p, rec, &code, Some(&teeth))?;
            // The prompt may have added claimprocs (ClaimProcs.RefreshForProc).
            v.claim_procs = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (p.proc_num,))?;
        }
        // OrthoCaseProcedureLinker.CreateOrUpdateOrthoProcLink: a procedure just completed may link to the active
        // ortho case (taking the case's fee); a linked one moves the case's dates with its own.
        let old = v.old.clone();
        let linked = self.ortho_create_or_update_link(&old, &mut p)?.is_some();
        // FormProcEditUpdate.
        self.proc_update_linked(&mut p, &old, (&f.note, new_note_user, &new_sig, &v.note, v.note_user, &v.signature), linked)?;
        self.after_proc_edit_update(&p, &old, &v.code, v.is_new)?;
        for c in v.claim_procs.iter_mut() {
            c.clinic_num = f.clinic_num;
        }
        self.recall_synch(p.pat_num)?;
        // A procedure just completed (not from Quick Add): the ProcedureComplete automation with its code.
        // A new procedure charted hidden (status D) is the charting's to report.
        let opened = if v.is_new { v.opened_status } else { old.proc_status };
        if opened != ProcStat::C && opened != ProcStat::D && p.proc_status == ProcStat::C {
            let codes = self.automation_codes_of(&[p.code_num])?;
            self.automation_trigger(EnumAutomationTrigger::ProcedureComplete, Some(&codes), p.pat_num, 0, &crate::automation::TriggerObj::None)?;
        }
        // Procedures.AfterProcsSetComplete when the window set it complete (not Quick Add).
        if old.proc_status != ProcStat::C && p.proc_status == ProcStat::C {
            self.after_procs_set_complete(std::slice::from_ref(&p))?;
        }
        v.proc = p;
        // FormClosing with OK: the estimates again, without this procedure's own history; not when the procedure was
        // attached to a claim (or moved to another one) while the window was open.
        let fresh = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
        let now_attached = fresh.iter().any(|c| c.claim_num > 0);
        let moved = v.claim_procs.iter().any(|c| fresh.iter().any(|d| d.claim_proc_num == c.claim_proc_num && d.claim_num != c.claim_num));
        if v.started_attached != now_attached || moved {
            return Ok(ProcSave::Done);
        }
        let data = self.ins_data(v.proc.pat_num)?;
        let mut hist = self.hist_list(&data, v.proc.pat_num, today, -1)?;
        hist.retain(|h| h.proc_num != v.proc.proc_num);
        let mut cps = std::mem::take(&mut v.claim_procs);
        let saved = v.proc.clone();
        self.compute_estimates(&saved, &mut cps, false, &data, Some(History { hist: &hist, looped: &[] }), true)?;
        v.claim_procs = cps;
        Ok(ProcSave::Done)
    }

    /// Procedures.CheckPermissionsAndGlobalLockDate for a procedure that was complete or existing.
    fn check_perms_and_lock(&mut self, v: &ProcEdit, date: NaiveDate, fee: f64) -> Result<()> {
        let (old, new) = (v.old.clone(), v.proc.clone());
        self.check_perms_and_lock_for(&old, &new, date, fee)
    }

    /// Procedures.CheckPermissionsAndGlobalLockDate.
    fn check_perms_and_lock_for(&mut self, old: &Procedure, new: &Procedure, date: NaiveDate, fee: f64) -> Result<()> {
        let perm = existing(EnumPermType::ProcCompleteStatusEdit, old);
        if old.proc_status != new.proc_status {
            self.require_dated(perm, perm_date(old, None), 0, -1.0)?;
        }
        if is_done(new.proc_status) {
            let d = perm_date(new, Some(date));
            if old.proc_status != new.proc_status {
                let perm = if old.proc_status == ProcStat::C {
                    EnumPermType::ProcCompleteStatusEdit
                } else if new.proc_status == ProcStat::C {
                    EnumPermType::ProcComplCreate
                } else {
                    EnumPermType::ProcExistingEdit
                };
                self.require_dated(perm, d, 0, -1.0)?;
            }
            if old.proc_date != date || (old.proc_fee - fee).abs() > 0.0000001 || old.code_num != new.code_num {
                self.require_dated(existing(EnumPermType::ProcCompleteEdit, new), d, new.code_num, fee)?;
            }
        }
        Ok(())
    }

    /// What Save would need that is not ported.
    fn refuse_proc_save(&mut self, v: &ProcEdit, _f: &ProcFields) -> Result<()> {

        let status = v.proc.proc_status;
        if status == ProcStat::C {
            self.refuse_sales_tax_transworld()?;
        }
        Ok(())
    }

    /// Procedures.Update for this window, with the note row it adds when the note changed.
    /// `note`: (new note, its user, its signature, old note, old user, old signature): a note row is added when any of
    /// them changed (Procedures.Update).
    /// `ortho_linked` (isProcLinkedToOrthoCase) skips the discount adjustments of a procedure being
    /// completed.
    fn proc_update_linked(&mut self, p: &mut Procedure, old: &Procedure, note: (&str, i64, &str, &str, i64, &str), ortho_linked: bool) -> Result<()> {
        let today = self.today();
        if p.proc_status == ProcStat::TP && p.proc_status != old.proc_status && p.apt_num != 0 {
            if let Some(a) = self.db.select_one::<Appointment>(p.apt_num)? {
                if a.apt_status == ApptStatus::Complete {
                    p.apt_num = 0;
                }
            }
        }
        if old.proc_status != ProcStat::C && p.proc_status == ProcStat::C && !ortho_linked {
            p.discount_plan_amt = self.dp_create_adjustment(p)?;
            let adj_type: i64 = self.db.pref("TreatPlanDiscountAdjustmentType")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            let has = self.db.select::<Adjustment>("WHERE ProcNum = ?", (p.proc_num,))?.iter().any(|a| a.adj_type == adj_type && (a.adj_amt + p.discount).abs() < 0.0000001);
            if p.discount.abs() >= 0.0000001 && !has {
                let mut adj = Adjustment {
                    date_entry: today,
                    adj_date: today,
                    proc_date: p.proc_date,
                    prov_num: p.prov_num,
                    pat_num: p.pat_num,
                    adj_type,
                    clinic_num: p.clinic_num,
                    adj_amt: -p.discount,
                    proc_num: p.proc_num,
                    sec_user_num_entry: self.user.user_num,
                    ..Default::default()
                };
                self.db.insert(&mut adj)?;
            }
        }
        if old.proc_status == ProcStat::C && p.proc_status != ProcStat::C {
            // Adjustments.DeleteForProcedure, with an entry for each.
            for a in self.db.select::<Adjustment>("WHERE ProcNum = ?", (p.proc_num,))? {
                let pat = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
                let text = format!("Delete adjustment for patient: {}, {}", crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i), currency(a.adj_amt));
                let user = self.user.clone();
                security_log::write_full(&mut self.db, &user, EnumPermType::AdjustmentEdit, a.pat_num, &text, 0, a.sec_date_t_edit)?;
            }
            self.db.execute("DELETE FROM adjustment WHERE ProcNum = ?", (p.proc_num,))?;
        }
        if p.proc_status == ProcStat::C && p.date_complete.year() < 1880 && old.proc_status != ProcStat::C {
            p.date_complete = today;
        } else if p.proc_status != ProcStat::C && p.date_complete == today {
            p.date_complete = cd_model::table::MIN_DATE;
        }
        let changed = self.db.update(&*p, old)?;
        // Procedures.Update after the row: payment plan charges, prepayments and the multi-visit group follow the status.
        self.proc_status_followups(p, old, changed)?;
        let (text, user, signature, old_text, old_user, old_signature) = note;
        if text != old_text || user != old_user || signature != old_signature {
            let mut n = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: user, note: text.to_string(), signature: signature.to_string(), ..Default::default() };
            self.db.insert(&mut n)?;
        }
        Ok(())
    }

    /// The rest of Procedures.FormProcEditUpdate after the row: the appointment's description, the discount entry,
    /// the plan priority, the completion entries and the missing tooth for an extraction.
    fn after_proc_edit_update(&mut self, p: &Procedure, old: &Procedure, code: &ProcedureCode, is_new: bool) -> Result<()> {
        self.after_proc_edit_update_as(p, old, code, is_new, false)
    }

    /// As `after_proc_edit_update`; `time_differs` when 24.3's procedure date carries a time (an appointment's), so it
    /// counts as changed even on the same day.
    fn after_proc_edit_update_as(&mut self, p: &Procedure, old: &Procedure, code: &ProcedureCode, is_new: bool, time_differs: bool) -> Result<()> {
        let user = self.user.clone();
        // Appointments.UpdateProcDescriptionForAppt.
        if !(p.apt_num == 0 && p.planned_apt_num == 0 && old.apt_num == 0 && old.planned_apt_num == 0) {
            let mut apt_num = if p.apt_num > 0 { p.apt_num } else { p.planned_apt_num };
            if p.apt_num == 0 && old.apt_num > 0 {
                apt_num = old.apt_num;
            } else if p.planned_apt_num == 0 && old.planned_apt_num > 0 {
                apt_num = old.planned_apt_num;
            }
            if let Some(a) = self.db.select_one::<Appointment>(apt_num)? {
                let planned = a.apt_status == ApptStatus::Planned;
                let procs = self.db.select::<Procedure>(if planned { "WHERE PlannedAptNum = ?" } else { "WHERE AptNum = ?" }, (a.apt_num,))?;
                let mut n = a.clone();
                self.set_proc_descript(&mut n, &procs)?;
                self.appt_update(&n, &a)?;
            }
        }
        if p.discount != old.discount {
            let text = format!(
                "Discount created or changed from Proc Edit window for procedure: {}  Dated: {}  With a Fee of: {}.  Changed the discount value from {} to {}",
                code.proc_code,
                short_date(p.proc_date),
                currency(p.proc_fee),
                currency(old.discount),
                currency(p.discount)
            );
            security_log::write(&mut self.db, &user, EnumPermType::TreatPlanDiscountEdit, p.pat_num, &text, 0)?;
        }
        // UpdateTpProcPriority.
        if p.proc_status == ProcStat::TP {
            if let Some(tp) = self.db.select::<TreatPlan>("WHERE PatNum = ? AND TPStatus = ?", (p.pat_num, TreatPlanStatus::Active.0))?.first() {
                self.db.execute("UPDATE treatplanattach SET Priority = ? WHERE TreatPlanNum = ? AND ProcNum = ?", (p.priority, tp.treat_plan_num, p.proc_num))?;
            }
        }
        let log_create = |s: &mut Session| -> Result<()> {
            let mut text = format!("{}, ", code.proc_code);
            if !p.tooth_num.trim().is_empty() {
                text += &format!("Teeth: {}, ", p.tooth_num);
            }
            text += &format!("Fee: {:.2}, {}", p.proc_fee, code.descript);
            security_log::write(&mut s.db, &user, EnumPermType::ProcComplCreate, p.pat_num, &text, 0)
        };
        if old.proc_status != ProcStat::C && p.proc_status == ProcStat::C {
            // ProcWasSetComplete.
            let system = self.db.pref("CQMDefaultEncounterCodeSystem")?.unwrap_or_default();
            let value = self.db.pref("CQMDefaultEncounterCodeValue")?.unwrap_or_default();
            if !system.is_empty() && value != "none" {
                let exists = !self.db.select::<Encounter>("WHERE PatNum = ? AND DateEncounter = ? AND ProvNum = ?", (p.pat_num, p.proc_date.format("%Y-%m-%d").to_string(), p.prov_num))?.is_empty();
                if !exists {
                    self.db.insert(&mut Encounter { pat_num: p.pat_num, prov_num: p.prov_num, date_encounter: p.proc_date, code_system: system, code_value: value, ..Default::default() })?;
                }
            }
            log_create(self)?;
        } else if p.proc_status == ProcStat::C && is_new {
            log_create(self)?;
        } else if is_done(old.proc_status) && !is_new {
            let mut text = format!("{} ({}), ", code.proc_code, old.proc_status.name());
            if old.proc_status != p.proc_status {
                let st = format!("{text} changed from {} to {}", old.proc_status.name(), p.proc_status.name());
                security_log::write(&mut self.db, &user, EnumPermType::ProcCompleteStatusEdit, p.pat_num, &st, 0)?;
            }
            text += &format!("Fee: {:.2}, {}. ", p.proc_fee, code.descript);
            if p.prov_num != old.prov_num && old.proc_status == ProcStat::C {
                let abbr = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Provider>(n)?.map(|x| x.abbr).unwrap_or_default()) };
                text += &format!("Provider was changed from {} to {}.", abbr(self, old.prov_num)?, abbr(self, p.prov_num)?);
            }
            if matches!(old.proc_status, ProcStat::EO | ProcStat::EC) {
                security_log::write(&mut self.db, &user, EnumPermType::ProcExistingEdit, p.pat_num, &text, 0)?;
            } else {
                // SecurityLogs.AppendProcCompleteEditSecurityLog.
                if p.code_num != old.code_num {
                    let old_code = self.db.select_one::<ProcedureCode>(old.code_num)?.map(|c| c.proc_code).unwrap_or_default();
                    let new_code = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default();
                    text += &format!("\nCode {old_code} with fee of {:.2} changed to code {new_code} with fee of {:.2}", old.proc_fee, p.proc_fee);
                }
                if p.proc_date != old.proc_date || time_differs {
                    text += &format!("\nProcDate changed from {} to {}", short_date(old.proc_date), short_date(p.proc_date));
                }
                if p.surf != old.surf {
                    text += &format!("\nSurf changed from {} to {}", old.surf, p.surf);
                }
                if p.tooth_num != old.tooth_num {
                    text += &format!("\nToothNum changed from {} to {}", old.tooth_num, p.tooth_num);
                }
                if p.tooth_range != old.tooth_range {
                    text += &format!("\nToothRange changed from {} to {}", old.tooth_range, p.tooth_range);
                }
                security_log::write(&mut self.db, &user, EnumPermType::ProcCompleteEdit, p.pat_num, &text, 0)?;
            }
        }
        // SetToothInitialForCompExtraction.
        if is_done(p.proc_status) && code.paint_type == ToothPaintingType::Extraction {
            self.db.execute("DELETE FROM toothinitial WHERE PatNum = ? AND ToothNum = ? AND InitialType = ?", (p.pat_num, p.tooth_num.clone(), ToothInitialType::Missing.0))?;
            self.db.insert(&mut ToothInitial { pat_num: p.pat_num, tooth_num: p.tooth_num.clone(), initial_type: ToothInitialType::Missing, ..Default::default() })?;
        }
        Ok(())
    }

    /// Delete (butDelete_Click). A new procedure is cancelled instead (the caller then deletes it as 24.3 does).
    pub fn proc_edit_delete(&mut self, v: &ProcEdit) -> Result<()> {
        let old = &v.old;
        if !is_done(old.proc_status) {
            self.require_dated(EnumPermType::ProcDelete, perm_date(&v.proc, None), 0, -1.0)?;
        }
        if is_done(old.proc_status) {
            self.require_dated(existing(EnumPermType::ProcCompleteEdit, old), perm_date(old, None), old.code_num, old.proc_fee)?;
        }
        // Procedures.DeleteProcedure.
        if !self.db.select::<OrthoProcLink>("WHERE ProcNum = ?", (old.proc_num,))?.is_empty() {
            return fail("Not allowed to delete a procedure that is linked to an ortho case. Detach the procedure from the ortho case or delete the ortho case first.");
        }
        if self.pref_is("ApptsRequireProc", "1")? && v.proc.apt_num != 0 {
            let others = self.db.select::<Procedure>("WHERE AptNum = ? AND ProcNum != ?", (v.proc.apt_num, v.proc.proc_num))?;
            if others.is_empty() {
                return fail("Not allowed to delete the last procedure from an appointment.");
            }
        }
        self.refuse_required_procs(&[v.proc.clone()])?;
        self.proc_delete(v.proc.proc_num)?;
        self.recall_synch(old.pat_num)?;
        let (perm, tag) = match old.proc_status {
            ProcStat::C => (EnumPermType::ProcCompleteStatusEdit, ", Deleted"),
            ProcStat::EO | ProcStat::EC => (EnumPermType::ProcExistingEdit, ", Deleted"),
            _ => (EnumPermType::ProcDelete, ""),
        };
        let text = format!("{} ({}), {}{}", v.code.proc_code, old.proc_status.name(), currency(old.proc_fee), tag);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, perm, old.pat_num, &text, 0)
    }

    /// Do Not Bill To Ins as the window shows it (FillIns): checked when every insurance row is marked, indeterminate
    /// (None) when only some are, unchecked otherwise.
    pub fn proc_edit_no_bill_state(v: &ProcEdit) -> Option<bool> {
        if v.claim_procs.is_empty() {
            return Some(false);
        }
        let marked = v.claim_procs.iter().filter(|c| c.no_bill_ins).count();
        if marked == v.claim_procs.len() {
            Some(true)
        } else if marked > 0 {
            None
        } else {
            Some(false)
        }
    }

    /// Do Not Bill To Ins clicked (checkNoBillIns_Click): written at once to the estimate rows, then the estimates are
    /// computed again (which clears or restores their amounts).
    pub fn proc_edit_no_bill_ins(&mut self, v: &mut ProcEdit, checked: bool) -> Result<()> {
        self.require_dated(EnumPermType::InsWriteOffEdit, v.proc.date_entry_c, 0, -1.0)?;
        for c in v.claim_procs.clone() {
            if !matches!(c.status, ClaimProcStatus::Estimate | ClaimProcStatus::CapClaim | ClaimProcStatus::CapEstimate) {
                continue;
            }
            let mut n = c.clone();
            n.no_bill_ins = checked;
            self.cp_update(&mut n, &c, false)?;
        }
        let data = self.ins_data(v.proc.pat_num)?;
        let mut cps = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
        let proc = v.proc.clone();
        self.compute_estimates(&proc, &mut cps, false, &data, None, true)?;
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
        self.proc_edit_rows(v)?;
        Ok(())
    }

    /// Lock (butLock_Click): shown for a complete procedure when ProcLockingIsAllowed is on and it isn't locked; the
    /// procedure is saved locked with the window's other changes.
    pub fn proc_edit_lock(&mut self, v: &mut ProcEdit, f: &mut ProcFields, answered: &[ProcQuestion]) -> Result<ProcSave> {
        v.proc.is_locked = true;
        let r = self.proc_edit_save(v, f, answered, false);
        if !matches!(r, Ok(ProcSave::Done)) {
            v.proc.is_locked = false;
        }
        r
    }

    /// Invalidate (butInvalidate_Click), shown for a locked procedure: it is deleted (graphics hidden) with 24.3's
    /// entry.
    pub fn proc_edit_invalidate(&mut self, v: &ProcEdit) -> Result<()> {
        let perm = existing(EnumPermType::ProcCompleteStatusEdit, &v.proc);
        self.require_dated(perm, perm_date(&v.proc, None), 0, -1.0)?;
        if is_attached_to_claim(v.proc.proc_num, &v.claim_procs, false) {
            return fail("This procedure is attached to a claim and cannot be invalidated without first deleting the claim.");
        }
        self.proc_delete_as(v.proc.proc_num, true)?;
        let text = format!(
            "Invalidated: {} ({}), {}, {}, Deleted",
            v.code.proc_code,
            v.proc.proc_status.name(),
            crate::format::short_date(v.proc.proc_date),
            currency(v.proc.proc_fee)
        );
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, perm, v.patient.pat_num, &text, 0)
    }

    /// Append (FormProcNoteAppend's Save) for a locked procedure: the note gets a dated line with the appended text
    /// under the user's name, unsigned. 24.3's SignatureCleared alert goes to the note's last author when they
    /// subscribe to it and a signed note changes hands.
    pub fn proc_edit_append(&mut self, v: &ProcEdit, appended: &str) -> Result<()> {
        self.proc_edit_append_signed(v, appended, "")
    }

    /// Append with the signature box's points ("" when blank, which saves the note unsigned).
    pub fn proc_edit_append_signed(&mut self, v: &ProcEdit, appended: &str, points: &str) -> Result<()> {
        let code = v.code.proc_code.clone();
        self.proc_note_append(&v.proc, &code, &v.note, v.note_user, v.signed, appended, points)
    }

    /// The SignatureCleared alert, for a user who subscribes to it (AlertSubs.GetAllAlertTypesForUser).
    pub(crate) fn signature_cleared_alert(&mut self, user_num: i64, clinic_num: i64, description: String) -> Result<()> {
        let subscribed = self.db.rows("SELECT COUNT(*) FROM alertsub WHERE UserNum = ? AND Type = ?", (user_num, AlertType::SignatureCleared.0))?;
        if subscribed.first().is_some_and(|r| r[0].as_i64() > 0) {
            let mut a = AlertItem {
                actions: ActionType(ActionType::MarkAsRead.0 | ActionType::Delete.0),
                description,
                severity: SeverityType::Low,
                type_: AlertType::SignatureCleared,
                user_num,
                clinic_num,
                ..Default::default()
            };
            self.db.insert(&mut a)?;
        }
        Ok(())
    }

    /// FormProcNoteAppend's Save, shared by procedures and group notes.
    pub(crate) fn proc_note_append(&mut self, proc: &Procedure, proc_code: &str, old_note: &str, note_user: i64, signed: bool, appended: &str, points: &str) -> Result<()> {
        let now = chrono::Local::now().naive_local();
        let user = self.user.clone();
        let note = format!(
            "{}\r\n{} {} {}:  {}",
            old_note,
            crate::format::short_date(now.date()),
            now.format("%-I:%M %p"),
            user.user_name,
            appended
        );
        if note_user != user.user_num && signed {
            let subscribed = self.db.rows(
                "SELECT COUNT(*) FROM alertsub WHERE UserNum = ? AND Type = ?",
                (note_user, AlertType::SignatureCleared.0),
            )?;
            if subscribed.first().is_some_and(|r| r[0].as_i64() > 0) {
                let kind = if proc_code == "~GRP~" { "Group" } else { "Procedure" };
                let description = format!(
                    "Locked {kind} Note Changed for PatNum: {} Date: {} Procedure Code: {}",
                    proc.pat_num,
                    crate::format::short_date(proc.proc_date),
                    proc_code
                );
                let mut a = AlertItem {
                    actions: ActionType(ActionType::MarkAsRead.0 | ActionType::Delete.0),
                    description,
                    severity: SeverityType::Low,
                    type_: AlertType::SignatureCleared,
                    user_num: note_user,
                    clinic_num: proc.clinic_num,
                    ..Default::default()
                };
                self.db.insert(&mut a)?;
            }
        }
        // SaveSignature: the appended note signed as this user, keyed as a group note for ~GRP~, else as a procedure note.
        let key = if proc_code == "~GRP~" {
            let items: Vec<i64> = self.db.select::<ProcGroupItem>("WHERE GroupNum = ? ORDER BY ProcNum", (proc.proc_num,))?.iter().map(|i| i.proc_group_item_num).collect();
            crate::signatures::group_note_key(proc.proc_date, proc.date_entry_c, user.user_num, &note, &items)
        } else {
            crate::signatures::proc_note_key(&note, user.user_num)
        };
        let signature = crate::signatures::sign_default(&key, points);
        let mut n = ProcNote { pat_num: proc.pat_num, proc_num: proc.proc_num, user_num: user.user_num, note, signature, ..Default::default() };
        self.db.insert(&mut n)?;
        Ok(())
    }

    /// Procedures.Delete (ValidateDelete first).
    pub fn proc_delete(&mut self, proc_num: i64) -> Result<()> {
        self.proc_delete_as(proc_num, false)
    }

    /// Procedures.Delete with `hide_graphics` (HideGraphics set on the deleted row).
    pub fn proc_delete_as(&mut self, proc_num: i64, hide_graphics: bool) -> Result<()> {
        // Procedures.ValidateDelete.
        let count = |s: &mut Session, sql: &str| -> Result<i64> { Ok(s.db.rows(sql, (proc_num,))?.first().map_or(0, |r| r[0].as_i64())) };
        if count(self, &format!("SELECT COUNT(*) FROM claimproc WHERE ProcNum = ? AND ClaimNum > 0 AND Status != {}", ClaimProcStatus::Preauth.0))? != 0 {
            return fail("Not allowed to delete a procedure that is attached to a claim.");
        }
        if count(
            self,
            &format!(
                "SELECT COUNT(*) FROM claimproc WHERE ProcNum = ? AND InsPayAmt > 0 AND Status IN ({},{},{},{})",
                ClaimProcStatus::Received.0,
                ClaimProcStatus::Supplemental.0,
                ClaimProcStatus::CapClaim.0,
                ClaimProcStatus::CapComplete.0
            ),
        )? != 0
        {
            return fail("Not allowed to delete a procedure that is attached to an insurance payment.");
        }
        if count(self, "SELECT COUNT(*) FROM refattach WHERE ProcNum = ?")? != 0 {
            return fail("Not allowed to delete a procedure with referrals attached.");
        }
        if count(self, "SELECT COUNT(*) FROM paysplit WHERE ProcNum = ?")? != 0 {
            return fail("Not allowed to delete a procedure that is attached to a patient payment.");
        }
        if count(self, "SELECT COUNT(*) FROM adjustment WHERE ProcNum = ?")? != 0 {
            return fail("Not allowed to delete a procedure that is attached to an adjustment.");
        }
        if count(self, "SELECT COUNT(*) FROM rxpat WHERE ProcNum = ?")? != 0 {
            return fail("Not allowed to delete a procedure that is attached to a prescription.");
        }
        if count(self, "SELECT COUNT(*) FROM payplancharge WHERE ProcNum = ?")? != 0 || count(self, &format!("SELECT COUNT(*) FROM payplanlink WHERE FKey = ? AND LinkType = {}", PayPlanLinkType::Procedure.0))? != 0 {
            return fail("Not allowed to delete a procedure that is attached to a payment plan.");
        }
        for a in self.db.select::<Adjustment>("WHERE ProcNum = ?", (proc_num,))? {
            let pat = self.db.select_one::<Patient>(a.pat_num)?.unwrap_or_default();
            let text = format!("Delete adjustment for patient: {}, {}", crate::format::name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i), currency(a.adj_amt));
            let user = self.user.clone();
            security_log::write_full(&mut self.db, &user, EnumPermType::AdjustmentEdit, a.pat_num, &text, 0, a.sec_date_t_edit)?;
        }
        self.db.execute("DELETE FROM adjustment WHERE ProcNum = ?", (proc_num,))?;
        self.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (proc_num,))?;
        self.db.execute("UPDATE procedurelog SET ProcNumLab = 0 WHERE ProcNumLab = ?", (proc_num,))?;
        // ProcMultiVisits.UpdateGroupForProc with Deleted: the procedure leaves its group.
        self.update_group_for_proc(proc_num, ProcStat::D)?;
        let Some(p) = self.db.select_one::<Procedure>(proc_num)? else { return Ok(()) };
        let reset = if p.date_complete == self.today() { ", DateComplete = '0001-01-01'" } else { "" };
        let hide = if hide_graphics { ", HideGraphics = 1" } else { "" };
        self.db.execute(&format!("UPDATE procedurelog SET ProcStatus = ?, AptNum = 0, PlannedAptNum = 0{reset}{hide} WHERE ProcNum = ?"), (ProcStat::D.0, proc_num))?;
        for apt_num in [p.apt_num, p.planned_apt_num] {
            if apt_num == 0 {
                continue;
            }
            if let Some(a) = self.db.select_one::<Appointment>(apt_num)? {
                let planned = a.apt_status == ApptStatus::Planned;
                let procs = self.db.select::<Procedure>(if planned { "WHERE PlannedAptNum = ?" } else { "WHERE AptNum = ?" }, (a.apt_num,))?;
                let mut n = a.clone();
                self.set_proc_descript(&mut n, &procs)?;
                self.appt_update(&n, &a)?;
            }
        }
        Ok(())
    }

    /// Cancel on a new procedure: its estimates and adjustments go (FormClosing), then the caller's delete.
    pub fn proc_edit_cancel(&mut self, v: &ProcEdit) -> Result<()> {
        if !v.is_new {
            return Ok(());
        }
        self.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (v.proc.proc_num,))?;
        self.db.execute("DELETE FROM adjustment WHERE ProcNum = ?", (v.proc.proc_num,))?;
        self.proc_delete(v.proc.proc_num)
    }
}

impl Session {
    /// Appointments.CheckRequiredProcForApptType: deleting these procedures would leave an appointment without the
    /// codes its type requires; refused with 24.3's message.
    pub(crate) fn refuse_required_procs(&mut self, procs: &[Procedure]) -> Result<()> {
        let msg = self.check_required_proc_for_appt_type(procs)?;
        if msg.is_empty() { Ok(()) } else { fail(msg) }
    }

    /// The message of Appointments.CheckRequiredProcForApptType, or empty.
    pub(crate) fn check_required_proc_for_appt_type(&mut self, procs: &[Procedure]) -> Result<String> {
        let mut nums: Vec<i64> = procs.iter().map(|p| p.apt_num).collect();
        nums.dedup();
        let mut planned: Vec<i64> = procs.iter().map(|p| p.planned_apt_num).collect();
        planned.dedup();
        nums.extend(planned);
        nums.retain(|n| *n > 0);
        if nums.is_empty() {
            return Ok(String::new());
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let apts = self.db.select::<Appointment>(&format!("WHERE AptNum IN ({list})"), ())?;
        let cond = nums.iter().map(|n| format!("(AptNum={n} OR PlannedAptNum={n})")).collect::<Vec<_>>().join(" OR ");
        let procs_mult = self.db.select::<Procedure>(&format!("WHERE {cond}"), ())?;
        let types = self.db.select::<AppointmentType>("", ())?;
        let mut names: Vec<String> = vec![];
        let mut required: Vec<String> = vec![];
        let mut all_or_some = "";
        for a in &apts {
            let Some(t) = types.iter().find(|t| t.appointment_type_num == a.appointment_type_num) else { continue };
            if t.required_proc_codes_needed == EnumRequiredProcCodesNeeded::None {
                continue;
            }
            let deleting: Vec<i64> = procs.iter().filter(|p| p.apt_num == a.apt_num || p.planned_apt_num == a.apt_num).map(|p| p.proc_num).collect();
            // GetProcsOneApt: the appointment's own procedures (not by planned number), less those being deleted.
            let mut remaining: Vec<String> = vec![];
            for p in procs_mult.iter().filter(|p| p.apt_num == a.apt_num && !deleting.contains(&p.proc_num)) {
                remaining.push(self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default());
            }
            let req: Vec<String> = t.code_str_required.split(',').filter(|x| !x.is_empty()).map(String::from).collect();
            let mut attached = 0;
            for r in &req {
                if let Some(i) = remaining.iter().position(|x| x == r) {
                    attached += 1;
                    remaining.remove(i);
                }
            }
            let missing = (t.required_proc_codes_needed == EnumRequiredProcCodesNeeded::All && attached != req.len())
                || (t.required_proc_codes_needed == EnumRequiredProcCodesNeeded::AtLeastOne && attached == 0);
            if missing && !names.contains(&t.appointment_type_name) {
                names.push(t.appointment_type_name.clone());
                required.extend(req.iter().cloned());
                all_or_some = if t.required_proc_codes_needed == EnumRequiredProcCodesNeeded::All { "all" } else { "at least one" };
            }
        }
        if names.is_empty() {
            return Ok(String::new());
        }
        if names.len() > 1 {
            all_or_some = "all or some";
        }
        Ok(format!(
            "Appointment Type(s) \"{}\" requires {} of the following procedures:\r\n{}\r\n\nTo delete these procedures change the Appointment Type to None.",
            names.join("\", \""),
            all_or_some,
            required.join(", ")
        ))
    }

    /// Appointments.Update: the row, a history entry when something changed, and callback alerts cleared.
    pub(crate) fn appt_update(&mut self, n: &Appointment, old: &Appointment) -> Result<bool> {
        let changed = self.db.update(n, old)?;
        if changed {
            self.history_entry_for(n.apt_num, HistAppointmentAction::Changed)?;
        }
        let declined: i64 = self.db.pref("ApptEConfirmStatusDeclined")?.and_then(|x| x.parse().ok()).unwrap_or(0);
        if (old.confirmed == declined && n.confirmed != declined) || n.apt_status != ApptStatus::Scheduled {
            self.delete_callback_alerts(n.apt_num)?;
        }
        Ok(changed)
    }
}

fn area_range(code: &ProcedureCode) -> bool {
    code.treat_area == TreatmentArea::ToothRange || code.area_also_tooth_range
}

impl Session {
    /// The progress notes' Delete for the selected procedures (ControlChart.DeleteRows). Returns the messages 24.3
    /// shows after (skipped items and delete errors).
    pub fn chart_delete_procs(&mut self, pat_num: i64, proc_nums: &[i64]) -> Result<Vec<String>> {
        let procs: Vec<Procedure> = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6", (pat_num,))?.into_iter().filter(|p| proc_nums.contains(&p.proc_num)).collect();
        self.refuse_required_procs(&procs)?;
        if self.pref_is("ApptsRequireProc", "1")? {
            let all = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6", (pat_num,))?;
            let mut apts: Vec<i64> = procs.iter().flat_map(|p| [p.planned_apt_num, p.apt_num]).filter(|n| *n > 0).collect();
            apts.dedup();
            for a in apts {
                let mine = procs.iter().filter(|p| p.apt_num == a).count();
                let total = all.iter().filter(|p| p.apt_num == a).count();
                if mine >= total && mine != 0 {
                    return fail("At least one procedure must be attached to the appointment.");
                }
            }
        }
        let (mut skip_sec, mut skip_c, mut skip_attached, mut skip_ortho) = (0, 0, 0, 0);
        let mut messages = vec![];
        for n in proc_nums {
            let Some(p) = procs.iter().find(|p| p.proc_num == *n).cloned() else { continue };
            // CanDeleteRow.
            if is_done(p.proc_status) || p.is_locked {
                skip_c += 1;
                continue;
            }
            if !self.db.select::<OrthoProcLink>("WHERE ProcNum = ?", (p.proc_num,))?.is_empty() {
                skip_ortho += 1;
                continue;
            }
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            if code.proc_code == "~GRP~" {
                let items = self.db.select::<ProcGroupItem>("WHERE GroupNum = ?", (p.proc_num,))?;
                let done = self.db.select::<Procedure>("WHERE PatNum = ?", (pat_num,))?.iter().any(|x| is_done(x.proc_status) && items.iter().any(|i| i.proc_num == x.proc_num));
                if done {
                    skip_c += 1;
                    continue;
                }
            }
            let date = if matches!(p.proc_status, ProcStat::TP | ProcStat::TPi) { p.date_entry_c } else { p.proc_date };
            if self.require_dated(EnumPermType::ProcDelete, date, 0, -1.0).is_err() {
                skip_sec += 1;
                continue;
            }
            if !self.db.select::<PaySplit>("WHERE ProcNum = ?", (p.proc_num,))?.is_empty() {
                skip_attached += 1;
                continue;
            }
            if let Err(e) = self.proc_delete(p.proc_num) {
                messages.push(e.0);
                continue;
            }
            let qty = p.unit_qty + p.base_units;
            let fee = if qty > 0 { p.proc_fee * qty as f64 } else { p.proc_fee };
            let text = format!("{} ({}), {}", code.proc_code, p.proc_status.name(), currency(fee));
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::ProcDelete, pat_num, &text, 0)?;
        }
        self.recall_synch(pat_num)?;
        if skip_c > 0 {
            messages.push(format!("Not allowed to delete completed procedures from here.\r{skip_c} item(s) skipped."));
        }
        if skip_ortho > 0 {
            messages.push(format!("Not allowed to delete procedures that are linked to ortho cases. Detach the procedure or delete the ortho case first.\r{skip_ortho} item(s) skipped."));
        }
        if skip_sec > 0 {
            messages.push(format!("Not allowed to delete procedures due to security.\r{skip_sec} item(s) skipped."));
        }
        if skip_attached > 0 {
            messages.push(format!("Not allowed to delete TP procedures with payments attached.\r{skip_attached} item(s) skipped. "));
        }
        Ok(messages)
    }
}

/// What Set Complete, Set EC or Set EO needs answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusAsk {
    /// "This procedure has adjustments attached..." for this procedure.
    AdjustmentsGo(i64),
}

impl Session {
    /// The right-click menu's Set Complete, Set EC and Set EO for the selected procedures
    /// (ControlChart.MenuItemSetSelectedProcsStatus). `date_text` is the Enter Treatment date box. `answered`: the
    /// procedures whose adjustments may go.
    pub fn chart_set_status(&mut self, pat_num: i64, proc_nums: &[i64], status: ProcStat, date_text: &str, answered: &[i64]) -> Result<Option<StatusAsk>> {
        if proc_nums.is_empty() {
            return fail("Please select an item first.");
        }
        let now = self.db.now()?;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let typed_date = crate::format::parse_short_date(date_text);
        // CanChangeProcsStatus for every row first.
        let mut olds = vec![];
        for n in proc_nums {
            if status == ProcStat::C && !self.pref_is("AllowSettingProcsComplete", "1")? {
                return fail("Only single appointments and tasks may be set complete. If you want to be able to set procedures complete, you must turn on that option in Setup | Preferences | Chart - Procedures.");
            }
            let Some(old) = self.db.select_one::<Procedure>(*n)?.filter(|p| p.proc_status != ProcStat::D) else { return fail("Procedure has been deleted.") };
            let code = self.db.select_one::<ProcedureCode>(old.code_num)?.unwrap_or_default();
            if code.proc_code == "~GRP~" {
                return fail("Only procedures, single appointments, or single tasks may be set complete.");
            }
            if status == ProcStat::C && self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
                return fail(format!("Procedure is in a hidden category: {}", code.proc_code));
            }
            if old.is_locked {
                return fail("Locked procedures cannot be edited.");
            }
            if old.proc_status == status {
                return fail(format!("Procedure's status already is {}", status.name()));
            }
            let mut new = old.clone();
            new.proc_status = status;
            let mut date = typed_date.unwrap_or(cd_model::table::MIN_DATE);
            let mut appt = None;
            if new.apt_num != 0 {
                let a = self.db.select_one::<Appointment>(new.apt_num)?.unwrap_or_default();
                if a.apt_date_time.date() > now.date() {
                    return fail(format!("Not allowed because a procedure is attached to a future appointment with a date of {}", short_date(a.apt_date_time.date())));
                }
                date = a.apt_date_time.date();
                appt = Some(a);
            }
            if date.year() < 1880 {
                date = now.date();
            }
            if is_done(old.proc_status) {
                self.check_perms_and_lock_for(&old, &new, date, old.proc_fee)?;
            }
            let cps = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (old.proc_num,))?;
            let on_claim = |p: &Procedure| p.proc_status == ProcStat::C && cps.iter().any(|c| c.claim_num != 0 && c.status != ClaimProcStatus::Preauth);
            if old.proc_status == ProcStat::C {
                if !self.db.select::<Adjustment>("WHERE ProcNum = ?", (old.proc_num,))?.is_empty() && !answered.contains(&old.proc_num) {
                    return Ok(Some(StatusAsk::AdjustmentsGo(old.proc_num)));
                }
                let sum: f64 = self.db.select::<PaySplit>("WHERE ProcNum = ?", (old.proc_num,))?.iter().map(|s| s.split_amt).sum();
                if sum != 0.0 {
                    return fail("Not allowed to modify the status of a procedure that has payments attached to it. Detach payments from the procedure first.");
                }
                if on_claim(&old) {
                    return fail("This is a completed procedure that is attached to a claim.  You must remove the procedure from the claim or delete the claim before editing the status.");
                }
                if !self.db.select::<OrthoProcLink>("WHERE ProcNum = ?", (old.proc_num,))?.is_empty() {
                    return fail("Cannot change the status of completed procedures that are linked to an ortho cases. Detach the procedure from the ortho case first.");
                }
            }
            if status == ProcStat::C {
                if on_claim(&new) {
                    return fail("This is a completed procedure that is attached to a claim.  You must remove the procedure from the claim or delete the claim before editing the status.");
                }
                let d = appt.as_ref().map_or(date, |a| a.apt_date_time.date());
                self.require_dated(EnumPermType::ProcComplCreate, d, new.code_num, new.proc_fee)?;
                if date > now.date() && !self.pref_is("FutureTransDatesAllowed", "1")? {
                    return fail("Completed procedures cannot be set for future dates.");
                }
            }
            olds.push(old);
        }
        if status == ProcStat::C {
            if self.pref_is("SalesTaxDoAutomate", "1")? {
                return not_built("Completed procedures with automatic sales tax");
            }
        }
        let cpoe = self.user_cpoe()?;
        let data = self.ins_data(pat_num)?;
        let today = self.today();
        let hist = self.hist_list(&data, pat_num, today, -1)?;
        // GetManyProc order: by ProcNum.
        olds.sort_by_key(|p| p.proc_num);
        // The codes of the procedures being completed (the ProcedureComplete automation after Recalls.Synch).
        let completing: Vec<i64> = if status == ProcStat::C { olds.iter().filter(|p| p.proc_status != ProcStat::C).map(|p| p.code_num).collect() } else { vec![] };
        let mut ortho = self.ortho_linker(pat_num)?;
        for old in olds {
            let note_row = self.db.select::<ProcNote>("WHERE ProcNum = ? ORDER BY EntryDateTime DESC, ProcNoteNum DESC LIMIT 1", (old.proc_num,))?.pop().unwrap_or_default();
            let mut new = old.clone();
            new.proc_status = status;
            let code = self.db.select_one::<ProcedureCode>(new.code_num)?.unwrap_or_default();
            let mut note = note_row.note.clone();
            if status == ProcStat::C {
                let rows = self.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ?", (new.prov_num, new.code_num))?;
                let default = rows.iter().find(|n| n.proc_status == ProcStat::C).map(|n| n.note.clone()).unwrap_or_else(|| code.default_note.clone());
                if !note.is_empty() && !default.is_empty() {
                    note += "\r\n";
                }
                note += &default;
                if !self.pref_is("ProcPromptForAutoNote", "1")? {
                    note = strip_prompts(&note);
                }
                new.date_entry_c = now.date();
                if new.diagnostic_code.is_empty() {
                    if code.diagnostic_codes.is_empty() {
                        new.diagnostic_code = self.db.pref("ICD9DefaultForNewProcs")?.unwrap_or_default();
                    } else {
                        let list: Vec<&str> = code.diagnostic_codes.split(',').collect();
                        new.diagnostic_code = list[0].to_string();
                        new.diagnostic_code2 = list.get(1).map_or(String::new(), |x| x.to_string());
                        new.diagnostic_code3 = list.get(2).map_or(String::new(), |x| x.to_string());
                        new.diagnostic_code4 = list.get(3).map_or(String::new(), |x| x.to_string());
                    }
                    new.icd_version = self.db.pref("DxIcdVersion")?.and_then(|x| x.parse().ok()).unwrap_or(0);
                }
                // 24.3 sets the first visit here only for the broken-appointment codes.
                if code.proc_code == "D9986" || code.proc_code == "D9987" {
                    self.first_visit_situation2(pat_num)?;
                }
            }
            let mut time_differs = false;
            let place = |s: &mut Session, clinic: i64| -> Result<PlaceOfService> {
                Ok(match s.db.select_one::<Clinic>(clinic)? {
                    Some(c) if clinic != 0 => c.default_place_service,
                    _ => PlaceOfService(s.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.parse().ok()).unwrap_or(0)),
                })
            };
            if new.apt_num != 0 {
                let a = self.db.select_one::<Appointment>(new.apt_num)?.unwrap_or_default();
                new.clinic_num = a.clinic_num;
                new.proc_date = a.apt_date_time.date();
                time_differs = a.apt_date_time.time() != chrono::NaiveTime::MIN;
                new.place_service = place(self, a.clinic_num)?;
            } else {
                new.proc_date = typed_date.unwrap_or(cd_model::table::MIN_DATE);
                new.place_service = place(self, pat.clinic_num)?;
            }
            if new.proc_date.year() < 1880 {
                new.proc_date = now.date();
            }
            new.site_num = pat.site_num;
            if matches!(new.proc_status, ProcStat::EC | ProcStat::EO) {
                new.diagnostic_code = String::new();
            }
            if cpoe {
                new.is_cpoe = true;
            }
            // LinkProcedureToActiveOrthoCaseIfNeeded: a completed ortho code takes the case's fee and skips the discounts.
            let linked = self.ortho_link_if_needed(&mut ortho, &mut new, false)?.is_some();
            // The note row keeps its signature (24.3 carries it with the changed note, which leaves it invalid).
            self.proc_update_linked(&mut new, &old, (&note, note_row.user_num, &note_row.signature, &note_row.note, note_row.user_num, &note_row.signature), linked)?;
            self.after_proc_edit_update_as(&new, &old, &code, false, time_differs)?;
            // The estimates, with the claim history of the treatment-planned procedures before this one.
            let tp_cps = self.db.select::<ClaimProc>("WHERE PatNum = ? AND Status IN (?, ?)", (pat_num, ClaimProcStatus::Estimate.0, ClaimProcStatus::CapEstimate.0))?;
            // Procedures.GetTpForPats: by date, then sorted with ProcedureLogic.CompareProcedures.
            let mut tps = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus = ? ORDER BY ProcDate", (pat_num, ProcStat::TP.0))?;
            let prio: std::collections::HashMap<i64, i32> =
                self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::TxPriorities.0,))?.iter().enumerate().map(|(i, d)| (d.def_num, i as i32)).collect();
            let codes: std::collections::HashMap<i64, String> = self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, c.proc_code)).collect();
            crate::dotnet_sort::sort_by(&mut tps, |a, b| crate::treat_plan::compare_procedures(a, b, &prio, &codes));
            let mut looped = vec![];
            for x in &tps {
                if x.proc_num == new.proc_num {
                    break;
                }
                looped.extend(crate::ins_hist::hist_for_proc(&tp_cps, x, x.code_num, &data, today));
            }
            let mut cps = tp_cps.clone();
            let saved = self.db.select_one::<Procedure>(new.proc_num)?.unwrap_or(new.clone());
            self.compute_estimates(&saved, &mut cps, false, &data, Some(History { hist: &hist, looped: &looped }), true)?;
        }
        self.recall_synch(pat_num)?;
        if !completing.is_empty() {
            let codes = self.automation_codes_of(&completing)?;
            self.automation_trigger(EnumAutomationTrigger::ProcedureComplete, Some(&codes), pat_num, 0, &crate::automation::TriggerObj::None)?;
        }
        Ok(None)
    }

    /// Userods.IsUserCpoe.
    fn user_cpoe(&mut self) -> Result<bool> {
        if self.user.prov_num == 0 {
            return Ok(false);
        }
        let Some(prov) = self.db.select_one::<Provider>(self.user.prov_num)? else { return Ok(false) };
        Ok(!self.db.select::<EhrProvKey>("WHERE LName = ? AND FName = ?", (prov.l_name, prov.f_name))?.is_empty())
    }
}

impl Session {
    /// Add Adjustment (butAddAdjust_Click): a new adjustment for this completed procedure, for the adjustment window.
    pub fn proc_edit_new_adjustment(&mut self, v: &ProcEdit, prov_num: i64) -> Result<Adjustment> {
        self.require_dated(EnumPermType::ProcCompleteAddAdj, perm_date(&v.proc, None), 0, -1.0)?;
        if v.proc.proc_status != ProcStat::C {
            return fail("Adjustments may only be added to completed procedures.");
        }
        let today = self.today();
        Ok(Adjustment { pat_num: v.patient.pat_num, prov_num, date_entry: today, adj_date: today, proc_date: v.proc.proc_date, proc_num: v.proc.proc_num, clinic_num: v.proc.clinic_num, ..Default::default() })
    }

    /// FillAdj after the adjustment window: the procedure's adjustments again, and the discount box for a completed one.
    pub fn proc_edit_reload_adjustments(&mut self, v: &mut ProcEdit, f: &mut ProcFields) -> Result<()> {
        v.adjustments = self.db.select::<Adjustment>("WHERE ProcNum = ? ORDER BY AdjDate", (v.proc.proc_num,))?;
        self.proc_edit_rows(v)?;
        if v.proc.proc_status == ProcStat::C {
            let disc_type: i64 = self.db.pref("TreatPlanDiscountAdjustmentType")?.and_then(|x| x.parse().ok()).unwrap_or(0);
            let amt: f64 = v.adjustments.iter().filter(|a| a.adj_type == disc_type).map(|a| -a.adj_amt).sum();
            f.discount = format!("{amt:.2}");
        }
        Ok(())
    }
}

/// One row of the procedure code picker.
#[derive(Clone, Debug)]
pub struct CodeRow {
    pub code_num: i64,
    pub category: String,
    pub descript: String,
    pub abbr: String,
    pub proc_code: String,
    pub fee: String,
}

impl Session {
    /// The procedure codes to pick from (FormProcCodes in selection mode, simpler: visible categories, a search on
    /// code, abbreviation and description, the first fee schedule's fee).
    pub fn code_picker(&mut self, search: &str) -> Result<Vec<CodeRow>> {
        let cats = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ProcCodeCats.0,))?;
        let codes = self.db.select::<ProcedureCode>("ORDER BY ProcCode", ())?;
        let sched = self.db.select::<FeeSched>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.pop();
        let fees: std::collections::HashMap<i64, f64> = match &sched {
            Some(fs) => self.db.select::<Fee>("WHERE FeeSched = ? AND ClinicNum = 0 AND ProvNum = 0", (fs.fee_sched_num,))?.into_iter().map(|f| (f.code_num, f.amount)).collect(),
            None => Default::default(),
        };
        let q = search.trim().to_lowercase();
        let mut out = vec![];
        for c in &cats {
            for p in codes.iter().filter(|p| p.proc_cat == c.def_num) {
                if !q.is_empty() && !(p.proc_code.to_lowercase().contains(&q) || p.abbr_desc.to_lowercase().contains(&q) || p.descript.to_lowercase().contains(&q)) {
                    continue;
                }
                out.push(CodeRow {
                    code_num: p.code_num,
                    category: c.item_name.clone(),
                    descript: p.descript.clone(),
                    abbr: p.abbr_desc.clone(),
                    proc_code: p.proc_code.clone(),
                    fee: fees.get(&p.code_num).map_or(String::new(), |f| format!("{f:.2}")),
                });
            }
        }
        Ok(out)
    }

    /// Change (butChange_Click): the new code if its treatment area matches, its fee, the default quadrant, sextant or
    /// arch, and the estimates made again.
    pub fn proc_edit_change_code(&mut self, v: &mut ProcEdit, f: &mut ProcFields, code_num: i64) -> Result<()> {
        self.proc_edit_change_code_with(v, f, code_num, true).map(|_| ())
    }

    /// As `proc_edit_change_code`; with payments or adjustments on the procedure, a new fee below their total asks
    /// 24.3's Overpaid Procedure Warning: without `overpaid_ok` the old code is put back and the question returned
    /// (Yes calls this again with `overpaid_ok`).
    pub fn proc_edit_change_code_with(&mut self, v: &mut ProcEdit, f: &mut ProcFields, code_num: i64, overpaid_ok: bool) -> Result<Option<String>> {
        let new_code = self.db.select_one::<ProcedureCode>(code_num)?.unwrap_or_default();
        if v.code.treat_area != new_code.treat_area || v.code.area_also_tooth_range != new_code.area_also_tooth_range {
            return fail("Not allowed due to treatment area mismatch.");
        }
        let proc_old = v.proc.clone();
        v.proc.code_num = code_num;
        let data = self.ins_data(v.patient.pat_num)?;
        let pat = v.patient.clone();
        v.proc.proc_fee = self.proc_fee(&data, &pat, &v.proc)?;
        match new_code.treat_area {
            TreatmentArea::Quad => v.proc.surf = "UR".into(),
            TreatmentArea::Sextant => v.proc.surf = "1".into(),
            TreatmentArea::Arch => v.proc.surf = "U".into(),
            _ => {}
        }
        // ClearClaimProcs: every estimate not on an insurance payment goes, so new ones are made.
        for c in v.claim_procs.iter().filter(|c| c.claim_payment_num == 0) {
            self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (c.claim_proc_num,))?;
        }
        let mut cps = vec![];
        let proc = v.proc.clone();
        self.compute_estimates(&proc, &mut cps, true, &data, None, true)?;
        v.claim_procs = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
        // New Procedure Code Overallocated.
        if (!v.splits.is_empty() || !v.adjustments.is_empty()) && !overpaid_ok {
            let n = v.proc.proc_num;
            let qty = |p: &Procedure| (p.base_units + p.unit_qty).max(1) as f64;
            let fee_old = proc_old.proc_fee * qty(&proc_old);
            let fee_new = v.proc.proc_fee * qty(&v.proc);
            let counted = |c: &&ClaimProc| c.proc_num == n && !matches!(c.status, ClaimProcStatus::Preauth | ClaimProcStatus::CapEstimate | ClaimProcStatus::CapComplete | ClaimProcStatus::Estimate | ClaimProcStatus::InsHist);
            let writeoff: f64 = v.claim_procs.iter().filter(counted).map(|c| c.write_off).sum();
            let ins_paid: f64 = v.claim_procs.iter().filter(counted).map(|c| c.ins_pay_amt).sum();
            let not_received: f64 = v.claim_procs.iter().filter(|c| c.proc_num == n && c.status == ClaimProcStatus::NotReceived).map(|c| c.ins_pay_est).sum();
            let adjs: f64 = v.adjustments.iter().filter(|a| a.proc_num == n).map(|a| a.adj_amt).sum();
            let splits: f64 = v.splits.iter().filter(|s| s.proc_num == n).map(|s| s.split_amt).sum();
            let credits = writeoff + ins_paid + not_received - adjs + splits;
            if credits > fee_new {
                let msg = format!(
                    "The fee will be changed from {} to {}, and the procedure has credits attached in the amount of {}.  This will result in an overallocated procedure.\r\nContinue?",
                    currency(fee_old),
                    currency(fee_new),
                    currency(credits)
                );
                // No (asked first here): the old code back, its estimates made again.
                v.proc = proc_old;
                for c in v.claim_procs.iter().filter(|c| c.claim_payment_num == 0) {
                    self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (c.claim_proc_num,))?;
                }
                let mut cps = vec![];
                let proc = v.proc.clone();
                self.compute_estimates(&proc, &mut cps, false, &data, None, true)?;
                v.claim_procs = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (v.proc.proc_num,))?;
                self.proc_edit_rows(v)?;
                return Ok(Some(msg));
            }
        }
        v.code = new_code;
        f.fee = format!("{:.2}", v.proc.proc_fee);
        if matches!(v.code.treat_area, TreatmentArea::Quad | TreatmentArea::Sextant | TreatmentArea::Arch) {
            f.area = v.proc.surf.clone();
        }
        self.proc_edit_rows(v)?;
        Ok(None)
    }
}

/// TimeSpan to the start/end boxes: ToShortTimeString, blank for midnight ("12:00 AM").
pub fn short_time_of(t: TimeDelta) -> String {
    let m = t.num_minutes().rem_euclid(24 * 60);
    if m == 0 {
        return String::new();
    }
    let (h, mm) = (m / 60, m % 60);
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    format!("{h12}:{mm:02} {}", if h < 12 { "AM" } else { "PM" })
}

/// DateTime.Parse of a typed time (PIn.DateT): the time of day, None when it does not parse.
pub fn dt_parse_time(t: &str) -> Option<TimeDelta> {
    crate::setup_appts::views::parse_time(t)
}

/// int.Parse of exactly these characters (leading/trailing white space allowed, as NumberStyles.Integer).
fn int_parse(s: &str) -> Option<i64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    if body.is_empty() || !body.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    t.parse().ok()
}

/// The military-time reading ValidateTime and ParseTime share: the first four characters (padded to four) as HHMM.
fn military(time: &str) -> Option<(i64, i64)> {
    let m: String = if time.chars().count() < 4 { format!("{time:0>4}") } else { time.to_string() };
    let ch: Vec<char> = m.chars().collect();
    let hour = int_parse(&ch[0..2].iter().collect::<String>())?;
    let minute = int_parse(&ch[2..4].iter().collect::<String>())?;
    Some((hour, minute))
}

/// Procedures.ValidateTime: blank, HHMM (hours to 23, minutes to 59) or a time DateTime.Parse reads.
pub fn validate_time(time: &str) -> bool {
    if time.is_empty() {
        return true;
    }
    if let Some((h, m)) = military(time) {
        return h <= 23 && m <= 59;
    }
    dt_parse_time(time).is_some()
}

/// Procedures.ParseTime: HHMM, else DateTime.Parse; midnight (MinValue) when neither reads.
pub fn parse_time_mil(time: &str) -> TimeDelta {
    if time.is_empty() {
        return TimeDelta::zero();
    }
    if let Some((h, m)) = military(time) {
        // new DateTime(1,1,1,hour,minute,0) throws past 23:59 (then DateTime.Parse is tried).
        if (0..=23).contains(&h) && (0..=59).contains(&m) {
            return TimeDelta::minutes(h * 60 + m);
        }
    }
    dt_parse_time(time).unwrap_or_default()
}

/// UpdateFinalMin: the minutes from start to end (HHMM numbers or typed times), None when a box is blank or unreadable.
pub fn final_minutes(start: &str, end: &str) -> Option<i64> {
    if start.is_empty() || end.is_empty() {
        return None;
    }
    let read = |t: &str| -> Option<i64> {
        if let Some(n) = int_parse(t) {
            return Some(n);
        }
        let d = dt_parse_time(t)?;
        let m = d.num_minutes();
        Some((m / 60) * 100 + m % 60)
    };
    let (a, b) = (read(start)?, read(end)?);
    Some(((b / 100) * 60 + b % 100) - ((a / 100) * 60 + a % 100))
}

/// Provider.GetFormalName: "First M. Last, Suffix" (a one-letter middle initial gets a period).
pub fn provider_formal_name(p: &Provider) -> String {
    let mut s = format!("{} {}", p.f_name, p.mi);
    if p.mi.chars().count() == 1 {
        s.push('.');
    }
    if !p.mi.is_empty() {
        s.push(' ');
    }
    s += &p.l_name;
    if !p.suffix.is_empty() {
        s += &format!(", {}", p.suffix);
    }
    s
}

impl Session {
    /// textOrderingProviderOverride: the ordering provider (SetOrderingProvider) or referral (SetOrderingReferral) and
    /// its NPI ("Missing" when blank); blank for neither or a referral that cannot be read.
    pub fn proc_order_text(&mut self, prov_order: i64, referral_order: i64) -> Result<String> {
        let npi = |n: &str| if n.trim().is_empty() { "Missing".to_string() } else { n.to_string() };
        if prov_order != 0 {
            let p = self.db.select_one::<Provider>(prov_order)?.unwrap_or_default();
            return Ok(format!("{}  NPI: {}", provider_formal_name(&p), npi(&p.national_prov_id)));
        }
        if referral_order != 0 {
            if let Some(r) = self.db.select_one::<Referral>(referral_order)? {
                return Ok(format!("{}  NPI: {}", crate::referrals::referral_name_fl(&r), npi(&r.national_prov_id)));
            }
        }
        Ok(String::new())
    }

    /// FormIcd9s' list (ICD9s.GetByCodeOrDescription, codes left blank dropped): code and description.
    pub fn icd9_search(&mut self, text: &str) -> Result<Vec<(String, String)>> {
        let like = format!("%{text}%");
        let rows = self.db.rows("SELECT ICD9Code, Description FROM icd9 WHERE ICD9Code LIKE ? OR Description LIKE ?", (like.clone(), like))?;
        Ok(rows.iter().map(|r| (r[0].as_str().to_string(), r[1].as_str().to_string())).filter(|(c, _)| !c.is_empty()).collect())
    }

    /// FormIcd10s' grid (Icd10s.GetBySearchText): every space-separated word in the code or the description.
    pub fn icd10_search(&mut self, text: &str) -> Result<Vec<(String, String)>> {
        let mut sql = "SELECT Icd10Code, Description FROM icd10 ".to_string();
        for (i, w) in text.split(' ').enumerate() {
            let w = crate::appt_lists2::esc(w);
            sql += if i == 0 { "WHERE " } else { "AND " };
            sql += &format!("(Icd10Code LIKE '%{w}%' OR Description LIKE '%{w}%') ");
        }
        let rows = self.db.rows(&sql, ())?;
        Ok(rows.iter().map(|r| (r[0].as_str().to_string(), r[1].as_str().to_string())).collect())
    }
}

/// The Medical tab's boxes as FillControlsOnStartup loads them from the procedure.
fn med_from(p: &Procedure) -> ProcMedFields {
    ProcMedFields {
        medical_code: p.medical_code.clone(),
        icd10: p.icd_version != 9,
        diag: [p.diagnostic_code.clone(), p.diagnostic_code2.clone(), p.diagnostic_code3.clone(), p.diagnostic_code4.clone()],
        princ_diag: p.is_princ_diag,
        code_mod: [p.code_mod1.clone(), p.code_mod2.clone(), p.code_mod3.clone(), p.code_mod4.clone()],
        unit_qty: p.unit_qty.to_string(),
        unit_type: p.unit_qty_type.0,
        rev_code: p.rev_code.clone(),
        drug_unit: p.drug_unit.0,
        drug_qty: if p.drug_qty != 0.0 { crate::x837::net_g_f32(p.drug_qty) } else { String::new() },
        prov_order: p.prov_order_override,
        referral_order: if p.prov_order_override != 0 { 0 } else { p.ordering_referral_num },
        emergency: p.urgency == ProcUrgency::Emergency,
    }
}
