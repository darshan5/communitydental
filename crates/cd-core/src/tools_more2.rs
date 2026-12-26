//! Tools > Ortho Auto Claims (FormOrthoAutoClaims, PatPlans.GetOutstandingOrtho, Claims.CreateClaimForOrthoProc) and
//! the Misc Tools Move Subscribers (FormSubscriberMove, InsSubs.MoveSubscribers), Patient Status Setter
//! (FormPatientStatusTool, Patients.GetPatsToChangeStatus) and Telephone Numbers (FormTelephone,
//! Patients.ReformatAllPhoneNumbers).
use crate::claims::{dental_ordinal, ClaimKind};
use crate::format::short_date;
use crate::{fail, security_log, Result, Session};
use cd_model::table::MIN_DATE;
use cd_model::*;
use chrono::{Datelike, NaiveDate};
use std::collections::HashMap;

/// The patient statuses the Patient Status Setter offers (its _listPatientStatuses).
pub const STATUS_TOOL_STATUSES: [PatientStatus; 4] = [PatientStatus::Patient, PatientStatus::Inactive, PatientStatus::Archived, PatientStatus::Deleted];

/// PatientStatus.GetDescription.
pub fn status_text(s: PatientStatus) -> &'static str {
    crate::automation::pat_status_description(s)
}

/// One row of the Patient Status Setter's grid.
#[derive(Clone, Debug, Default)]
pub struct StatusRow {
    pub pat_num: i64,
    pub pat_status: PatientStatus,
    pub f_name: String,
    pub l_name: String,
    pub middle_i: String,
    pub birthdate: NaiveDate,
    pub clinic_num: i64,
}

impl StatusRow {
    /// The grid's cells (PatNum, PatStatusCur, Last, First, Middle, Birthdate, and Clinic when clinics are on).
    pub fn cells(&self, clinic_abbr: Option<&str>) -> Vec<String> {
        let mut v = vec![
            self.pat_num.to_string(),
            status_text(self.pat_status).to_string(),
            self.l_name.clone(),
            self.f_name.clone(),
            self.middle_i.clone(),
            short_date(self.birthdate),
        ];
        if let Some(a) = clinic_abbr {
            v.push(a.to_string());
        }
        v
    }
}

/// One row of PatPlans.GetOutstandingOrtho.
#[derive(Clone, Debug, Default)]
pub struct OrthoRow {
    pub patient: String,
    pub pat_num: i64,
    pub carrier_name: String,
    pub next_claim: NaiveDate,
    pub months_treat: i32,
    pub last_sent: NaiveDate,
    pub num_sent: String,
    pub auto_code_num: i64,
    pub date_banding: NaiveDate,
    pub prov_num: i64,
    pub clinic_num: i64,
    pub pat_plan_num: i64,
    pub ins_sub_num: i64,
    pub plan_num: i64,
}

/// DateSpan's whole months between the two dates (years times twelve plus months) and its days.
fn months_days(a: NaiveDate, b: NaiveDate) -> (i32, i32) {
    let (y, m, d) = crate::appt_complete::date_span(a, b);
    (y * 12 + m, d)
}

/// DateTime.AddMonths.
fn add_months(d: NaiveDate, m: i32) -> NaiveDate {
    if m >= 0 {
        d.checked_add_months(chrono::Months::new(m as u32)).unwrap_or(d)
    } else {
        d.checked_sub_months(chrono::Months::new((-m) as u32)).unwrap_or(d)
    }
}

impl OrthoRow {
    /// The grid's cells: Patient, Carrier, TxMonths, Banding, MonthsRem, #Sent, LastSent, NextClaim (and Clinic).
    pub fn cells(&self, today: NaiveDate, clinic_abbr: Option<&str>) -> Vec<String> {
        let rem = if self.date_banding.year() < 1880 {
            String::new()
        } else {
            let (m, d) = months_days(add_months(self.date_banding, self.months_treat), today);
            format!("{m} months, {d} days")
        };
        let mut v = vec![
            self.patient.clone(),
            self.carrier_name.clone(),
            self.months_treat.to_string(),
            short_date(self.date_banding),
            rem,
            self.num_sent.clone(),
            short_date(self.last_sent),
            short_date(self.next_claim),
        ];
        if let Some(a) = clinic_abbr {
            v.push(a.to_string());
        }
        v
    }
}

/// What Generate Claims did: the rows that succeeded and the message 24.3 shows.
#[derive(Clone, Debug, Default)]
pub struct OrthoGenerated {
    pub succeeded: Vec<i64>,
    pub message: String,
}

fn date_of(v: String) -> NaiveDate {
    let t = v.as_str().trim();
    NaiveDate::parse_from_str(t.get(0..10).unwrap_or(""), "%Y-%m-%d").unwrap_or(MIN_DATE)
}

impl Session {
    // -----------------------------------------------------------------------------------------------------------
    // Telephone Numbers

    /// Reformat (Patients.ReformatAllPhoneNumbers): every patient's home, work and wireless numbers, every carrier's
    /// phone and every patient note's ICE phone through TelephoneNumbers.ReFormat; then the Carriers signal and the
    /// "Telephone" entry. 24.3 asks "Are you sure?" first outside en-US; this program is en-US.
    pub fn telephone_reformat(&mut self) -> Result<()> {
        self.telephone_reformat_in(None)
    }

    /// The same, limited to these patients and carriers (the tests use it on their own rows only).
    pub fn telephone_reformat_in(&mut self, only: Option<(&[i64], &[i64])>) -> Result<()> {
        let list = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let (pat_where, car_where) = match only {
            None => (String::new(), String::new()),
            Some((p, c)) => (
                format!(" WHERE PatNum IN ({})", if p.is_empty() { "0".into() } else { list(p) }),
                format!(" WHERE CarrierNum IN ({})", if c.is_empty() { "0".into() } else { list(c) }),
            ),
        };
        let reformat = crate::setup_provs::phone_reformat;
        let sync = self.db.pref("PatientPhoneUsePhonenumberTable")?.is_some_and(|v| v == "1");
        let mut to_sync: Vec<i64> = vec![];
        for r in self.db.rows_text(&format!("SELECT PatNum,HmPhone,WkPhone,WirelessPhone FROM patient{pat_where}"))? {
            let pat_num = r[0].as_i64();
            for (i, col) in [(1, "hmphone"), (2, "wkphone"), (3, "wirelessphone")] {
                let old = r[i].as_str().to_string();
                let new = reformat(&old);
                if old != new {
                    self.db.execute(&format!("UPDATE patient SET {col} = ? WHERE patNum = ?"), (new, pat_num))?;
                    if sync {
                        to_sync.push(pat_num);
                    }
                }
            }
        }
        if sync && !to_sync.is_empty() {
            let mut seen = vec![];
            to_sync.retain(|x| if seen.contains(x) { false } else { seen.push(*x); true });
            let pats: Vec<Patient> = to_sync.iter().filter_map(|n| self.db.select_one::<Patient>(*n).ok().flatten()).collect();
            self.phone_sync_pats(&pats)?;
        }
        for r in self.db.rows_text(&format!("SELECT CarrierNum,Phone FROM carrier{car_where}"))? {
            let old = r[1].as_str().to_string();
            let new = reformat(&old);
            if old != new {
                self.db.execute("UPDATE carrier SET Phone = ? WHERE CarrierNum = ?", (new, r[0].as_i64()))?;
            }
        }
        for r in self.db.rows_text(&format!("SELECT PatNum,ICEPhone FROM patientnote{pat_where}"))? {
            let old = r[1].as_str().to_string();
            let new = reformat(&old);
            if old != new {
                self.db.execute("UPDATE patientnote SET ICEPhone=? WHERE PatNum=?", (new, r[0].as_i64()))?;
            }
        }
        self.db.insert(&mut Signalod { i_type: InvalidType::Carriers, f_key_type: "Undefined".into(), ..Default::default() })?;
        security_log::write(&mut self.db, &self.user, EnumPermType::Setup, 0, "Telephone", 0)?;
        Ok(())
    }

    // -----------------------------------------------------------------------------------------------------------
    // Patient Status Setter

    /// Create List (Patients.GetPatsToChangeStatus less merged patients). `clinics` is empty with clinics off.
    pub fn status_tool_list(&mut self, from: PatientStatus, since: NaiveDate, tp: bool, complete: bool, appts: bool, clinics: &[i64]) -> Result<Vec<StatusRow>> {
        if !tp && !complete && !appts {
            return fail("Please select an option from the list.");
        }
        let mut w = format!("WHERE PatStatus={} AND (", from.0);
        if !clinics.is_empty() {
            w += &format!("ClinicNum IN ({}) ) AND (", clinics.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        let since_s = format!("'{} 00:00:00'", since.format("%Y-%m-%d"));
        if tp || complete {
            let st = if tp && complete { "(1,2)" } else if tp { "(1)" } else { "(2)" };
            w += &format!("PatNum NOT IN (SELECT DISTINCT PatNum FROM procedurelog WHERE ProcStatus IN {st} AND ProcDate > {since_s}) ");
            if appts {
                w += "AND ";
            }
        }
        if appts {
            w += &format!("PatNum NOT IN (SELECT DISTINCT PatNum FROM appointment WHERE AptDateTime > {since_s} AND AptStatus IN (1,2,4))");
        }
        let cmd = format!("SELECT PatNum,PatStatus,FName,LName,MiddleI,BirthDate,ClinicNum FROM patient {w}) ORDER BY PatNum");
        let mut rows: Vec<StatusRow> = self
            .db
            .rows_text(&cmd)?
            .iter()
            .map(|r| StatusRow {
                pat_num: r[0].as_i64(),
                pat_status: PatientStatus(r[1].as_i64()),
                f_name: r[2].as_str().to_string(),
                l_name: r[3].as_str().to_string(),
                middle_i: r[4].as_str().to_string(),
                birthdate: date_of(r[5].as_str()),
                clinic_num: r[6].as_i64(),
            })
            .collect();
        if !rows.is_empty() {
            let nums = rows.iter().map(|x| x.pat_num.to_string()).collect::<Vec<_>>().join(",");
            let links: Vec<PatientLink> = self.db.select(&format!("WHERE (PatNumTo IN({nums}) OR PatNumFrom IN({nums})) AND LinkType=?"), (PatientLinkType::Merge.0,))?;
            rows.retain(|x| !was_merged(x.pat_num, &links));
        }
        Ok(rows)
    }

    /// The "This will change the status..." question.
    pub fn status_tool_question(from: PatientStatus, to: PatientStatus) -> String {
        format!("This will change the status for selected patients from {} to {}.\r\nDo you wish to continue?", status_text(from), status_text(to))
    }

    /// Run after Yes: each selected patient's status (Patients.UpdateRecalls with "Patient Status Tool", then the
    /// status itself), one entry per patient, and the Done text.
    pub fn status_tool_run(&mut self, selected: &[StatusRow], from: PatientStatus, to: PatientStatus) -> Result<String> {
        if selected.is_empty() {
            return fail("Please make a selection first");
        }
        let mut text = String::new();
        let mut nums = vec![];
        for old in selected {
            nums.push(old.pat_num);
            let o = Patient { pat_num: old.pat_num, pat_status: old.pat_status, f_name: old.f_name.clone(), l_name: old.l_name.clone(), middle_i: old.middle_i.clone(), birthdate: old.birthdate, clinic_num: old.clinic_num, ..Default::default() };
            let mut n = o.clone();
            n.pat_status = to;
            self.update_recalls_from(&n, &o, "Patient Status Tool")?;
            // Patients.Update with the grid's partial patient: only PatStatus differs.
            if n.pat_status != o.pat_status {
                self.db.execute("UPDATE patient SET PatStatus = ? WHERE PatNum = ?", (to.0, old.pat_num))?;
            }
            // Patient.GetNameLF (Preferred is blank in the grid's patient).
            let mut name = format!("{}, {}", o.l_name, o.f_name);
            if !o.middle_i.is_empty() {
                name += &format!(" {}", o.middle_i);
            }
            text += &format!("Patient {}: {} patient status changed from {} to {}\r\n", o.pat_num, name, status_text(from), status_text(to));
        }
        let log = format!("Patient status changed from {} to {} by the Patient Status Setter tool.", status_text(from), status_text(to));
        for n in nums {
            security_log::write(&mut self.db, &self.user, EnumPermType::SecurityAdmin, n, &log, 0)?;
        }
        Ok(text)
    }

    // -----------------------------------------------------------------------------------------------------------
    // Move Subscribers

    /// Save's checks before the question: both plans picked and valid, and not the same plan.
    pub fn subscriber_move_check(&mut self, from: Option<i64>, into: Option<i64>) -> Result<()> {
        let valid = |s: &mut Session, p: Option<i64>| -> Result<bool> { Ok(match p { Some(n) if n != 0 => s.db.select_one::<InsPlan>(n)?.is_some(), _ => false }) };
        if !valid(self, from)? {
            return fail("Please pick a valid plan to move subscribers from.");
        }
        if !valid(self, into)? {
            return fail("Please pick a valid plan to move subscribers to.");
        }
        if from == into {
            return fail("Can not move a plan into itself.");
        }
        Ok(())
    }

    /// The question Save asks.
    pub const SUBSCRIBER_MOVE_QUESTION: &'static str = "Moving subscribers is irreversible.  Always make a full backup before moving subscribers.  Patient specific benefits, subscriber notes, benefit notes, and effective dates will not be copied to the other plan.\r\n\r\nRunning this tool can take several minutes to run.  We recommend running it after business hours or when network usage is low.\r\n\r\nClick OK to continue, or click Cancel to abort.";

    /// After OK (InsSubs.MoveSubscribers and the entry): returns the count moved, or the blocking patients' message.
    pub fn subscriber_move(&mut self, from: i64, into: i64) -> Result<i64> {
        let subs: Vec<InsSub> = self.db.query_text(&format!("SELECT * FROM inssub WHERE PlanNum={from}"))?;
        let mut blocked: Vec<i64> = vec![];
        let today = self.today();
        for s in &subs {
            for pp in self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (s.subscriber,))? {
                for c in self.db.select::<Claim>("WHERE PatNum = ? ORDER BY DateService", (pp.pat_num,))? {
                    if c.plan_num != from || c.date_service != today {
                        continue;
                    }
                    if !blocked.contains(&pp.pat_num) {
                        blocked.push(pp.pat_num);
                    }
                }
            }
        }
        if !blocked.is_empty() {
            let mut m = String::from("Before changing the subscribers on the insurance plan being moved from, please delete all of today's claims related to the insurance plan being moved from for the following patients:");
            for n in &blocked {
                let p = self.db.select_one::<Patient>(*n)?.unwrap_or_default();
                m += &format!("\r\n#{} {}", n, crate::merge_tools::name_fl_formal(&p));
            }
            return fail(m);
        }
        let mut moved = 0;
        for s in &subs {
            let old_num = s.ins_sub_num;
            let mut n = s.clone();
            n.ins_sub_num = 0;
            n.plan_num = into;
            n.date_effective = MIN_DATE;
            n.benefit_notes = String::new();
            n.subsc_note = String::new();
            n.sec_user_num_entry = self.user.user_num;
            self.db.insert(&mut n)?;
            self.db.insert(&mut InsEditPatLog { field_name: "InsSubNum".into(), user_num: self.user.user_num, old_value: "NEW".into(), new_value: n.ins_sub_num.to_string(), log_type: InsEditPatLogType::Subscriber, f_key: n.ins_sub_num, ..Default::default() })?;
            let pats = self.db.rows_text(&format!("SELECT PatNum FROM patplan WHERE InsSubNum={old_num}"))?;
            if pats.is_empty() {
                continue;
            }
            moved += 1;
            for r in pats {
                let pat_num = r[0].as_i64();
                for pp in self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,))? {
                    if pp.ins_sub_num == old_num {
                        self.db.execute(&format!("DELETE FROM benefit WHERE PatPlanNum={}", pp.pat_plan_num), ())?;
                        let mut np = pp.clone();
                        np.ins_sub_num = n.ins_sub_num;
                        // PatPlans.Update: the whole row.
                        self.db.update(&np, &pp)?;
                    }
                }
                // Estimates with ClaimProcsAllowedToBackdate forced off, then set back.
                let changed = self.db.pref("ClaimProcsAllowedToBackdate")?.is_some_and(|v| v == "1");
                if changed {
                    self.db.execute("UPDATE preference SET ValueString='0' WHERE PrefName='ClaimProcsAllowedToBackdate'", ())?;
                }
                let r = self.estimates_for_all_tp(pat_num);
                if changed {
                    self.db.execute("UPDATE preference SET ValueString='1' WHERE PrefName='ClaimProcsAllowedToBackdate'", ())?;
                }
                r?;
            }
        }
        if let Some(old) = self.db.select_one::<InsPlan>(from)? {
            let mut n = old.clone();
            n.is_hidden = true;
            self.ins_plan_update_logged(&n, &old)?;
        }
        security_log::write(&mut self.db, &self.user, EnumPermType::InsPlanChangeSubsc, 0, &format!("Subscribers Moved from {from} to {into}"), 0)?;
        Ok(moved)
    }

    /// Cancel's entry ("probably don't need this log entry, but here to maintain old behavior").
    pub fn subscriber_move_cancel(&mut self) -> Result<()> {
        security_log::write(&mut self.db, &self.user, EnumPermType::InsPlanChangeSubsc, 0, "Subscriber Move Cancel", 0)
    }

    /// Procedures.ComputeEstimatesForAll for the patient's treatment-planned procedures (TP and TPi).
    fn estimates_for_all_tp(&mut self, pat_num: i64) -> Result<()> {
        let mut cps: Vec<ClaimProc> = self.db.query_text(&format!("SELECT * from claimproc WHERE PatNum = {pat_num} ORDER BY LineNumber"))?;
        let procs: Vec<Procedure> = self.db.query_text(&format!("SELECT * FROM procedurelog WHERE PatNum={pat_num} AND ProcStatus IN ({},{})", ProcStat::TP.0, ProcStat::TPi.0))?;
        let data = self.ins_data(pat_num)?;
        for p in &procs {
            if p.proc_num_lab != 0 {
                continue;
            }
            self.compute_estimates(p, &mut cps, false, &data, None, true)?;
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------------------------------------
    // Ortho Auto Claims

    /// PatPlans.GetOutstandingOrtho.
    pub fn ortho_outstanding(&mut self) -> Result<Vec<OrthoRow>> {
        let months: i64 = self.db.pref("OrthoDefaultMonthsTreat")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let code: i64 = self.db.pref("OrthoAutoProcCodeNum")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let banding = self.ortho_banding_code_nums_pub()?;
        let mut cmd = format!(
            "SELECT CONCAT(patient.LName,', ', patient.FName) Patient, patient.PatNum, carrier.CarrierName, patplan.OrthoAutoNextClaimDate, \
             IF(patientnote.OrthoMonthsTreatOverride=-1, {months}, patientnote.OrthoMonthsTreatOverride) MonthsTreat, \
             patclaims.LastSent, patclaims.NumSent, \
             IF(insplan.OrthoAutoProcCodeNumOverride = 0, {code}, insplan.OrthoAutoProcCodeNumOverride) AS AutoCodeNum, \
             banding.DateBanding, banding.ProvNum, banding.ClinicNum, patplan.PatPlanNum, inssub.InsSubNum, insplan.PlanNum \
             FROM patplan \
             INNER JOIN inssub ON inssub.InsSubNum = patplan.InsSubNum \
             INNER JOIN insplan ON insplan.PlanNum = inssub.PlanNum AND insplan.OrthoType = {} \
             INNER JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum \
             INNER JOIN patient ON patient.PatNum = patplan.PatNum \
             LEFT JOIN patientnote ON patientnote.PatNum = patient.PatNum \
             LEFT JOIN ( SELECT MAX(claim.DateSent) LastSent, COUNT(claim.ClaimNum) NumSent, claim.PatNum, claim.InsSubNum, procedurelog.CodeNum \
               FROM claim INNER JOIN claimproc ON claimproc.ClaimNum = claim.ClaimNum \
               INNER JOIN insplan ON claim.PlanNum = insplan.PlanNum \
               INNER JOIN procedurelog ON procedurelog.ProcNum = claimproc.ProcNum \
                 AND procedurelog.CodeNum = IF(insplan.OrthoAutoProcCodeNumOverride = 0, {code}, insplan.OrthoAutoProcCodeNumOverride) \
               WHERE claim.ClaimStatus IN ('S','R') GROUP BY claim.PatNum, claim.InsSubNum \
             )patclaims ON patclaims.PatNum = patplan.PatNum AND patclaims.InsSubNum = patplan.InsSubNum \
             LEFT JOIN ( SELECT procedurelog.PatNum, MIN(procedurelog.ProcDate) AS DateBanding, procedurelog.ProvNum, procedurelog.ClinicNum FROM procedurelog ",
            OrthoClaimType::InitialPlusPeriodic.0
        );
        if banding.is_empty() {
            cmd += "INNER JOIN procedurecode ON procedurecode.CodeNum = procedurelog.CodeNum AND(procedurecode.ProcCode LIKE 'D8080%' OR procedurecode.ProcCode LIKE 'D8090%') ";
        }
        cmd += &format!("WHERE procedurelog.ProcStatus = {} ", ProcStat::C.0);
        if !banding.is_empty() {
            cmd += &format!("AND procedurelog.CodeNum IN ( {}) ", banding.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        cmd += "GROUP BY procedurelog.PatNum )banding ON banding.PatNum = patplan.PatNum \
                WHERE (patplan.OrthoAutoNextClaimDate > '1880-01-01' AND patplan.OrthoAutoNextClaimDate <= CURDATE()) \
                AND patplan.Ordinal IN (1,2) ORDER BY patient.LName,patient.FName,patient.PatNum ";
        Ok(self
            .db
            .rows_text(&cmd)?
            .iter()
            .map(|r| OrthoRow {
                patient: r[0].as_str().to_string(),
                pat_num: r[1].as_i64(),
                carrier_name: r[2].as_str().to_string(),
                next_claim: date_of(r[3].as_str()),
                months_treat: r[4].as_str().trim().parse().unwrap_or(0),
                last_sent: date_of(r[5].as_str()),
                num_sent: r[6].as_str().to_string(),
                auto_code_num: r[7].as_i64(),
                date_banding: date_of(r[8].as_str()),
                prov_num: r[9].as_i64(),
                clinic_num: r[10].as_i64(),
                pat_plan_num: r[11].as_i64(),
                ins_sub_num: r[12].as_i64(),
                plan_num: r[13].as_i64(),
            })
            .collect())
    }

    /// The question Generate Claims asks after its selection check.
    pub const ORTHO_GENERATE_QUESTION: &'static str = "Are you sure you want to generate claims and procedures for all patients and insurance plans?";

    /// Generate Claims after Yes: for each selected row, the completed ortho auto procedure, its estimate for that
    /// plan, the claim, the plan's next claim date, and the entry; then 24.3's Done message.
    pub fn ortho_generate(&mut self, selected: &[OrthoRow]) -> Result<OrthoGenerated> {
        if selected.is_empty() {
            return fail("Please select the rows for which you would like to create procedures and claims.");
        }
        let today = self.today();
        let mut out = OrthoGenerated::default();
        let mut failed_hidden = 0;
        let mut failed_pats: Vec<Patient> = vec![];
        let mut hidden_codes: Vec<String> = vec![];
        for row in selected {
            let patient = self.db.select_one::<Patient>(row.pat_num)?.unwrap_or_default();
            let note = self.patient_note_refresh(row.pat_num)?;
            let code = self.db.select_one::<ProcedureCode>(row.auto_code_num)?.unwrap_or_default();
            let hidden = self.proc_code_hidden(row.auto_code_num)?;
            if hidden && !hidden_codes.contains(&code.proc_code) {
                hidden_codes.push(code.proc_code.clone());
            }
            if hidden {
                failed_hidden += 1;
                continue;
            }
            if row.prov_num == 0 {
                failed_pats.push(patient);
                continue;
            }
            // Procedures.CreateOrthoAutoProcsForPat.
            let place = match self.db.select_one::<Clinic>(row.clinic_num)? {
                Some(c) if row.clinic_num != 0 => c.default_place_service,
                _ => PlaceOfService(self.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.parse().ok()).unwrap_or(0)),
            };
            let mut proc = Procedure {
                pat_num: row.pat_num,
                code_num: row.auto_code_num,
                prov_num: row.prov_num,
                clinic_num: row.clinic_num,
                proc_status: ProcStat::C,
                proc_date: row.next_claim,
                date_entry_c: today,
                place_service: place,
                unit_qty: 1,
                icd_version: self.db.pref("DxIcdVersion")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0),
                ..Default::default()
            };
            self.proc_insert_plain(&mut proc, "")?;
            let proc = self.db.select_one::<Procedure>(proc.proc_num)?.unwrap_or(proc);
            // ComputeEstimates for this plan only, isForOrtho.
            let full = self.ins_data(row.pat_num)?;
            let pat_plan = self.db.select_one::<PatPlan>(row.pat_plan_num)?.unwrap_or_default();
            let sub = self.db.select_one::<InsSub>(row.ins_sub_num)?.unwrap_or_default();
            let plan = self.db.select_one::<InsPlan>(row.plan_num)?.unwrap_or_default();
            {
                let mut data = self.ins_data(row.pat_num)?;
                data.benefits.retain(|b| b.pat_plan_num == pat_plan.pat_plan_num || b.plan_num == sub.plan_num);
                data.pat_plans = vec![pat_plan.clone()];
                data.subs = vec![sub.clone()];
                data.plans = vec![plan.clone()];
                data.set_for_ortho();
                let mut cps: Vec<ClaimProc> = vec![];
                self.compute_estimates(&proc, &mut cps, true, &data, None, true)?;
            }
            let fee_billed = if pat_plan.ortho_auto_fee_billed_override == -1.0 { plan.ortho_auto_fee_billed } else { pat_plan.ortho_auto_fee_billed_override };
            let kind = match pat_plan.ordinal {
                1 => "P",
                2 => "S",
                _ => "",
            };
            let total = row.months_treat;
            let (rem, _) = months_days(add_months(row.date_banding, row.months_treat), today);
            let cp = self
                .db
                .query_text::<ClaimProc>(&format!(
                    "SELECT claimproc.* FROM claimproc INNER JOIN patplan ON patplan.InsSubNum=claimproc.InsSubNum AND patplan.PatNum=claimproc.PatNum AND patplan.Ordinal={} WHERE ProcNum = {}",
                    pat_plan.ordinal, proc.proc_num
                ))?
                .into_iter()
                .next();
            self.ortho_claim_create(kind, &pat_plan, &plan, &sub, cp, &proc, fee_billed, row.date_banding, total, rem, &full)?;
            // PatPlans.IncrementOrthoNextClaimDates.
            let first = if note.date_ortho_placement_override != MIN_DATE {
                note.date_ortho_placement_override
            } else {
                let banding = self.ortho_banding_code_nums_pub()?;
                let mut done: Vec<Procedure> = self.db.query_text(&format!("SELECT * FROM procedurelog WHERE PatNum={} AND ProcStatus IN ({})", row.pat_num, ProcStat::C.0))?;
                done.retain(|x| banding.contains(&x.code_num));
                done.sort_by_key(|x| x.proc_date);
                done.first().map_or(MIN_DATE, |x| x.proc_date)
            };
            let op = self.db.select_one::<PatPlan>(row.pat_plan_num)?.unwrap_or_default();
            let mut np = op.clone();
            np.ortho_auto_next_claim_date = next_claim_date(pat_plan.ortho_auto_next_claim_date, first, plan.ortho_auto_proc_freq, row.months_treat);
            self.db.update(&np, &op)?;
            out.succeeded.push(row.pat_plan_num);
            security_log::write(&mut self.db, &self.user, EnumPermType::ProcComplCreate, patient.pat_num, &format!("Automatic ortho procedure and claim generated for {}", crate::format::short_date_raw(row.next_claim)), 0)?;
        }
        let mut m = format!("Done. There were {} claim(s) generated and {} failures.", out.succeeded.len(), failed_hidden + failed_pats.len());
        if !hidden_codes.is_empty() {
            m += &format!("\r\nSome failed because the following procedures are in a hidden category: {}", hidden_codes.join(", "));
        }
        if !failed_pats.is_empty() {
            m += &format!("\r\nClaims could not be made for these patients because of deleted ortho procedures: {}", failed_pats.iter().map(|x| format!("{} {}", x.f_name, x.l_name)).collect::<Vec<_>>().join(", "));
        }
        out.message = m;
        Ok(out)
    }

    /// ProcedureCodes.AreAnyProcCodesHidden for one code: its category definition hidden.
    fn proc_code_hidden(&mut self, code_num: i64) -> Result<bool> {
        let r = self.db.rows("SELECT COUNT(*) FROM procedurecode INNER JOIN definition ON definition.DefNum=procedurecode.ProcCat WHERE definition.IsHidden=1 AND procedurecode.CodeNum=?", (code_num,))?;
        Ok(r.first().is_some_and(|x| x[0].as_i64() > 0))
    }

    /// Claims.CreateClaimForOrthoProc.
    #[allow(clippy::too_many_arguments)]
    fn ortho_claim_create(&mut self, kind: &str, pat_plan: &PatPlan, plan: &InsPlan, sub: &InsSub, cp: Option<ClaimProc>, proc: &Procedure, fee_billed: f64, banding: NaiveDate, total: i32, rem: i32, data: &crate::estimates::InsData) -> Result<i64> {
        let cap = plan.plan_type == "c";
        let code = self.db.select_one::<ProcedureCode>(proc.code_num)?.unwrap_or_default();
        let mut cp = match cp {
            Some(c) => c,
            None => {
                // ClaimProcs.CreateEst.
                let mut x = ClaimProc {
                    proc_num: proc.proc_num,
                    pat_num: proc.pat_num,
                    prov_num: proc.prov_num,
                    status: if cap { if proc.proc_status == ProcStat::C { ClaimProcStatus::CapComplete } else { ClaimProcStatus::CapEstimate } } else { ClaimProcStatus::Estimate },
                    plan_num: plan.plan_num,
                    ins_sub_num: sub.ins_sub_num,
                    allowed_override: -1.0,
                    percentage: -1,
                    percent_override: -1,
                    copay_amt: -1.0,
                    no_bill_ins: data.no_bill_ins(&code, Some(plan)),
                    paid_other_ins: -1.0,
                    ded_est: -1.0,
                    ded_est_override: -1.0,
                    ins_est_total_override: -1.0,
                    copay_override: -1.0,
                    paid_other_ins_override: -1.0,
                    write_off_est: -1.0,
                    write_off_est_override: -1.0,
                    clinic_num: proc.clinic_num,
                    date_cp: proc.proc_date,
                    proc_date: proc.proc_date,
                    ..Default::default()
                };
                self.cp_insert(&mut x)?;
                x
            }
        };
        let today = self.today();
        let mut claim = Claim {
            pat_num: proc.pat_num,
            date_service: proc.proc_date,
            clinic_num: proc.clinic_num,
            place_service: proc.place_service,
            claim_status: "W".into(),
            date_sent: today,
            date_sent_orig: MIN_DATE,
            plan_num: plan.plan_num,
            ins_sub_num: sub.ins_sub_num,
            claim_fee: fee_billed,
            ..Default::default()
        };
        if self.db.pref("OrthoClaimMarkAsOrtho")?.is_some_and(|v| v == "1") {
            claim.is_ortho = true;
        }
        if self.db.pref("OrthoClaimUseDatePlacement")?.is_some_and(|v| v == "1") {
            claim.ortho_date = banding;
            claim.ortho_total_m = if (0..=255).contains(&total) { total as _ } else { 0 };
            claim.ortho_remain_m = if (0..=255).contains(&rem) { rem as _ } else { 0 };
        }
        let other_kind = match kind {
            "P" => Some(ClaimKind::Secondary),
            "S" => Some(ClaimKind::Primary),
            _ => None,
        };
        if let Some(ok) = other_kind {
            claim.pat_relat = pat_plan.relationship;
            claim.claim_type = kind.into();
            let ord = dental_ordinal(ok, data);
            match data.pat_plans.iter().find(|x| x.ordinal as i64 == ord) {
                None => {
                    claim.ins_sub_num2 = 0;
                    claim.plan_num2 = 0;
                    claim.pat_relat2 = Relat::Self_;
                }
                Some(other) => {
                    let sub2 = self.db.select_one::<InsSub>(other.ins_sub_num)?.unwrap_or_default();
                    if sub2.plan_num > 0 && !self.db.select_one::<InsPlan>(sub2.plan_num)?.is_some_and(|x| x.is_medical) {
                        claim.plan_num2 = sub2.plan_num;
                        claim.pat_relat2 = other.relationship;
                        claim.ins_sub_num2 = sub2.ins_sub_num;
                    }
                }
            }
        }
        if cap {
            claim.claim_type = "Cap".into();
        }
        let provs: HashMap<i64, Provider> = self.db.select::<Provider>("", ())?.into_iter().map(|x| (x.prov_num, x)).collect();
        claim.prov_treat = proc.prov_num;
        if provs.get(&proc.prov_num).is_some_and(|x| x.is_secondary) {
            claim.prov_treat = self.db.select_one::<Patient>(proc.pat_num)?.map_or(0, |p| p.pri_prov);
        }
        claim.is_prosthesis = "N".into();
        // Providers.GetBillingProvNum.
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let default_prov: i64 = self.db.pref("PracticeDefaultProv")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        claim.prov_bill = if claim.clinic_num == 0 || !clinics_on {
            match self.db.pref("InsBillingProv")?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0) {
                0 => default_prov,
                -1 => claim.prov_treat,
                n => n,
            }
        } else {
            match self.db.select_one::<Clinic>(claim.clinic_num)?.map_or(0, |x| x.ins_billing_prov) {
                0 => default_prov,
                -1 => claim.prov_treat,
                n => n,
            }
        };
        if let Some(x) = provs.get(&claim.prov_treat) {
            if x.prov_num_billing_override != 0 {
                claim.prov_bill = x.prov_num_billing_override;
            }
        }
        claim.employ_related = YN::No;
        claim.claim_form = plan.claim_form_num;
        claim.attached_flags = "Mail".into();
        claim.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut claim)?;
        let old = self.db.select_one::<Claim>(claim.claim_num)?.unwrap_or_default();
        let mut claim = old.clone();
        let pat = self.db.select_one::<Patient>(claim.pat_num)?.unwrap_or_default();
        claim.claim_identifier = format!("{}{}", crate::claims::replace_patient(&self.db.pref("ClaimIdPrefix")?.unwrap_or_default(), &pat), claim.claim_num);
        self.db.update(&claim, &old)?;
        let old_cp = cp.clone();
        cp.claim_num = claim.claim_num;
        cp.status = if cap { ClaimProcStatus::CapClaim } else { ClaimProcStatus::NotReceived };
        cp.code_sent = if plan.use_alt_code && !code.alternate_code1.is_empty() {
            code.alternate_code1.clone()
        } else if plan.is_medical && !proc.medical_code.is_empty() {
            proc.medical_code.clone()
        } else {
            let mut s = code.proc_code.clone();
            if s.len() > 5 && s.starts_with('D') {
                s.truncate(5);
            }
            s
        };
        cp.line_number = 1;
        cp.fee_billed = fee_billed;
        self.cp_update(&mut cp, &old_cp, false)?;
        Ok(claim.claim_num)
    }
}

/// PatPlans.GetOrthoNextClaimDate.
pub fn next_claim_date(current: NaiveDate, first: NaiveDate, freq: OrthoAutoProcFrequency, months_treat: i32) -> NaiveDate {
    let d = match freq.0 {
        0 => add_months(current, 1),
        1 => add_months(current, 3),
        2 => add_months(current, 6),
        3 => add_months(current, 12),
        _ => current,
    };
    if d > add_months(first, months_treat) {
        return MIN_DATE;
    }
    d
}

/// PatientLinks.WasPatientMerged.
fn was_merged(pat_num: i64, links: &[PatientLink]) -> bool {
    let mut from: Vec<&PatientLink> = links.iter().filter(|l| l.pat_num_from == pat_num).collect();
    from.sort_by_key(|l| l.date_time_link);
    let Some(last) = from.last() else { return false };
    !links.iter().any(|l| l.pat_num_to == pat_num && l.date_time_link > last.date_time_link)
}
