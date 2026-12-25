//! Manage > Send Claims (FormClaimsSend): the claims waiting to be sent with their clearinghouse, the filters, and
//! the history of claims sent and printed with Undo.
use crate::format::short_date_raw;
use crate::{fail, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use std::collections::HashMap;

pub const NO_PROCS_MESSAGE: &str = "No procedures attached please recreate claim";
pub const NOT_VALIDATED: &str = "(validated when sending)";

/// A claim in the queue (ClaimSendQueueItem).
#[derive(Clone, Debug, Default)]
pub struct QueueItem {
    pub claim_num: i64,
    pub no_send_elect: NoSendElectType,
    pub pat_name: String,
    pub claim_status: String,
    pub carrier: String,
    pub pat_num: i64,
    /// The HQ clearinghouse the claim goes to.
    pub clearinghouse_num: i64,
    pub clinic_num: i64,
    pub med_type: EnumClaimMedType,
    pub missing_data: String,
    pub warnings: String,
    pub date_service: NaiveDate,
    pub is_valid: bool,
    pub custom_tracking: i64,
    pub has_icd9: bool,
    pub ordinal: i64,
    pub errors_preventing_save: String,
    pub prov_treat: i64,
    pub proc_code_string: String,
    pub sec_date_t_edit: NaiveDateTime,
}

impl QueueItem {
    pub fn can_send_elect(&self) -> bool {
        self.no_send_elect == NoSendElectType::SendElect || (self.no_send_elect == NoSendElectType::NoSendSecondaryElect && self.ordinal == 1)
    }
}

/// A row of the history grid (Etranss.RefreshHistory).
#[derive(Clone, Debug, Default)]
pub struct HistRow {
    pub etrans_num: i64,
    pub etype: EtransType,
    pub claim_num: i64,
    pub pat_num: i64,
    /// Patient Name, Carrier Name, Clearinghouse, Date, Type, AckCode, User, Note.
    pub cells: Vec<String>,
}

/// The window.
#[derive(Clone, Debug, Default)]
pub struct SendView {
    pub all: Vec<QueueItem>,
    /// Custom tracking definitions (the filter shows "all" first, then these).
    pub custom_defs: Vec<Def>,
    pub custom_index: usize,
    pub carrier_filter: String,
    pub prov_filter: String,
    pub proc_filter: String,
    /// HQ clearinghouses for the Send E-Claims drop-down, by description.
    pub clearinghouses: Vec<Clearinghouse>,
    pub provs: HashMap<i64, String>,
    pub hist_from: String,
    pub hist_to: String,
    /// History types offered, and which are chosen (none chosen: all).
    pub hist_types: Vec<EtransType>,
    pub hist_chosen: Vec<bool>,
    pub history: Vec<HistRow>,
    /// comboClinic (clinics on): "Unassigned/Default" (0, unless the user is restricted) and the user's clinics; the
    /// ones chosen filter the queue. None without clinics.
    pub clinics: Option<Vec<(i64, String)>>,
    pub clinic_sel: Vec<i64>,
}

pub const HIST_TYPES: [EtransType; 7] = [
    EtransType::ClaimSent,
    EtransType::ClaimPrinted,
    EtransType::Claim_Ren,
    EtransType::StatusNotify_277,
    EtransType::TextReport,
    EtransType::ERA_835,
    EtransType::Ack_Interchange,
];

impl SendView {
    /// The queue after the filters (GetListQueueFiltered).
    pub fn filtered(&self) -> Vec<&QueueItem> {
        let custom = if self.custom_index == 0 { 0 } else { self.custom_defs.get(self.custom_index - 1).map_or(0, |d| d.def_num) };
        let has = |filter: &str, text: &str| filter.trim().is_empty() || text.to_lowercase().trim().contains(&filter.to_lowercase().trim().to_string());
        self.all
            .iter()
            .filter(|q| self.clinics.is_none() || self.clinic_sel.contains(&q.clinic_num))
            .filter(|q| custom <= 0 || q.custom_tracking == custom)
            .filter(|q| has(&self.carrier_filter, &q.carrier))
            .filter(|q| has(&self.prov_filter, self.provs.get(&q.prov_treat).map_or("", |s| s.as_str())))
            .filter(|q| has(&self.proc_filter, &q.proc_code_string))
            .collect()
    }

    /// Whether Delete Claim shows on the right-click menu: one claim chosen, with the no-procedures message.
    pub fn delete_claim_offered(&self, chosen: &[i64]) -> bool {
        chosen.len() == 1 && self.all.iter().any(|q| q.claim_num == chosen[0] && q.missing_data.contains(NO_PROCS_MESSAGE))
    }

    /// Next Unsent (butNextUnsent_Click, clinics on): the next clinic after the last chosen one that has unsent
    /// claims, or else the first such clinic that isn't chosen; it becomes the only one chosen. Unassigned is skipped.
    /// Returns whether the choice changed.
    pub fn next_unsent(&mut self) -> bool {
        let Some(list) = &self.clinics else { return false };
        let custom = if self.custom_index == 0 { 0 } else { self.custom_defs.get(self.custom_index - 1).map_or(0, |d| d.def_num) };
        let offset = usize::from(list.iter().any(|(n, _)| *n == 0));
        let clinics: Vec<i64> = list.iter().map(|(n, _)| *n).filter(|n| *n != 0).collect();
        let selected: Vec<usize> = list.iter().enumerate().filter(|(_, (n, _))| self.clinic_sel.contains(n)).map(|(i, _)| i).collect();
        let max = selected.iter().copied().max().map_or(-1, |m| m as i64);
        let mut next: Option<usize> = None;
        for (i, c) in clinics.iter().enumerate() {
            let index = i + offset;
            if selected.contains(&index) {
                continue;
            }
            let count = self.all.iter().filter(|q| q.clinic_num == *c && (custom == 0 || q.custom_tracking == custom)).count();
            if count > 0 && next.is_none() {
                next = Some(index);
            }
            if (index as i64) <= max {
                continue;
            }
            if count > 0 {
                next = Some(index);
                break;
            }
        }
        match next {
            Some(i) => {
                self.clinic_sel = vec![list[i].0];
                true
            }
            None => false,
        }
    }

    pub fn clearinghouse_descript(&self, num: i64) -> String {
        if num == 0 {
            return String::new();
        }
        self.clearinghouses.iter().find(|c| c.clearinghouse_num == num).map_or(String::new(), |c| c.description.clone())
    }

    /// The grid's text (FillGrid): DateService, Patient Name, Carrier Name, Provider, M/D, Clearinghouse, Warnings,
    /// Missing Info, Ordinal, ProcCodes. A claim with no procedures gets " and delete this one" added once.
    /// The clinic drop-down's items with their unsent claim counts ("Abbr  (n)"), counting the custom tracking chosen.
    pub fn clinic_labels(&self) -> Vec<(i64, String)> {
        let custom = if self.custom_index == 0 { 0 } else { self.custom_defs.get(self.custom_index - 1).map_or(0, |d| d.def_num) };
        let Some(list) = &self.clinics else { return vec![] };
        list.iter()
            .map(|(n, a)| {
                if *n == 0 {
                    return (0, a.clone());
                }
                let count = self.all.iter().filter(|q| q.clinic_num == *n && (custom == 0 || q.custom_tracking == custom)).count();
                (*n, format!("{a}  ({count})"))
            })
            .collect()
    }

    pub fn rows(&mut self) -> Vec<(i64, Vec<String>)> {
        let nums: Vec<i64> = self.filtered().iter().map(|q| q.claim_num).collect();
        let mut out = vec![];
        for n in nums {
            let i = self.all.iter().position(|q| q.claim_num == n).unwrap();
            if self.all[i].can_send_elect() && self.all[i].missing_data.contains(NO_PROCS_MESSAGE) && !self.all[i].missing_data.contains("and delete this one") {
                let at = self.all[i].missing_data.find(NO_PROCS_MESSAGE).unwrap() + NO_PROCS_MESSAGE.len();
                self.all[i].missing_data.insert_str(at, " and delete this one");
            }
            let q = &self.all[i];
            let mut cells = vec![
                short_date_raw(q.date_service),
                q.pat_name.clone(),
                q.carrier.clone(),
            ];
            if let Some(list) = &self.clinics {
                // The Clinic column (Clinics.GetAbbr: blank for unassigned).
                cells.push(list.iter().find(|c| c.0 == q.clinic_num && c.0 != 0).map(|c| c.1.clone()).unwrap_or_default());
            }
            cells.extend([
                self.provs.get(&q.prov_treat).cloned().unwrap_or_default(),
                match q.med_type.0 {
                    0 => "Dent",
                    1 => "Med",
                    2 => "Inst",
                    _ => "",
                }
                .into(),
            ]);
            if !q.can_send_elect() {
                cells.extend(["Paper".into(), String::new(), String::new()]);
            } else {
                cells.extend([self.clearinghouse_descript(q.clearinghouse_num), q.warnings.clone(), q.missing_data.clone()]);
            }
            cells.push(q.ordinal.to_string());
            cells.push(q.proc_code_string.clone());
            out.push((q.claim_num, cells));
        }
        out
    }
}

/// Clearinghouses.AutomateClearinghouseHqSelection, with the HQ clearinghouses (ordered by description) and the two
/// default preferences.
fn clearinghouse_for(payor_id: &str, med_type: EnumClaimMedType, chs: &[Clearinghouse], default_dent: i64, default_med: i64) -> i64 {
    let find = |n: i64| chs.iter().find(|c| c.clearinghouse_num == n);
    let mut hq = None;
    if med_type == EnumClaimMedType::Dental {
        if default_dent == 0 {
            return 0;
        }
        hq = find(default_dent);
    }
    if med_type == EnumClaimMedType::Medical || med_type == EnumClaimMedType::Institutional {
        if default_med == 0 {
            let found = chs
                .iter()
                .find(|x| x.comm_bridge == EclaimsCommBridge::EmdeonMedical && x.hq_clearinghouse_num == x.clearinghouse_num)
                .or_else(|| chs.iter().find(|x| x.eformat == ElectronicClaimFormat::x837_5010_med_inst && x.hq_clearinghouse_num == x.clearinghouse_num));
            return found.map_or(0, |c| c.clearinghouse_num);
        }
        hq = find(default_med);
    }
    let Some(hq) = hq else { return 0 };
    let over = if payor_id.is_empty() { None } else { chs.iter().find(|c| c.payors.split(',').any(|p| p == payor_id)) };
    let Some(over) = over else { return hq.clearinghouse_num };
    let f = over.eformat;
    if (f == ElectronicClaimFormat::x837D_4010 || f == ElectronicClaimFormat::x837D_5010_dental || f == ElectronicClaimFormat::Canadian || f == ElectronicClaimFormat::Ramq)
        && med_type == EnumClaimMedType::Dental
    {
        return over.clearinghouse_num;
    }
    if f != ElectronicClaimFormat::x837_5010_med_inst {
        return hq.clearinghouse_num;
    }
    if med_type == EnumClaimMedType::Medical || med_type == EnumClaimMedType::Institutional {
        return over.clearinghouse_num;
    }
    hq.clearinghouse_num
}

impl Session {
    fn hq_clearinghouses(&mut self) -> Result<Vec<Clearinghouse>> {
        Ok(self.db.select::<Clearinghouse>("WHERE ClinicNum = 0 ORDER BY Description", ())?)
    }

    fn pref_long(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|s| s.trim().parse().ok()).unwrap_or(0))
    }

    /// Claims.GetQueueList: the claims waiting (W or P), or the claims given, in date of service and name order.
    pub fn queue_list(&mut self, claim_nums: &[i64]) -> Result<Vec<QueueItem>> {
        let filter = if claim_nums.is_empty() {
            "claim.ClaimStatus IN ('W','P') ".to_string()
        } else {
            format!("claim.ClaimNum IN ({}) ", claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","))
        };
        let sql = format!(
            "SELECT claim.ClaimNum,carrier.NoSendElect,claim.ClaimStatus,carrier.CarrierName,patient.PatNum,carrier.ElectID,claim.MedType,
				claim.DateService,claim.ClinicNum,claim.CustomTracking,claim.ProvTreat,claim.SecDateTEdit,
				CONCAT(patient.LName,', ',patient.FName,IF(patient.MiddleI='','',CONCAT(' ',patient.MiddleI))) patName,
				(SELECT MIN(patplan.Ordinal) FROM patplan WHERE patplan.PatNum=claim.PatNum AND patplan.InsSubNum=claim.InsSubNum) Ordinal
				FROM claim
				LEFT JOIN patient ON patient.PatNum=claim.PatNum
				LEFT JOIN insplan ON claim.PlanNum=insplan.PlanNum
				LEFT JOIN carrier ON insplan.CarrierNum=carrier.CarrierNum
				WHERE {filter}
				ORDER BY claim.DateService,patient.LName,patient.FName"
        );
        let rows = self.db.rows(&sql, ())?;
        let mut seen = std::collections::HashSet::new();
        let rows: Vec<Vec<Val>> = rows.into_iter().filter(|r| seen.insert(r[0].as_i64())).collect();
        let nums: Vec<i64> = rows.iter().map(|r| r[0].as_i64()).collect();
        // Procedure codes per claim, and which claims have ICD-9 diagnoses.
        let mut cps: Vec<(i64, i64)> = vec![];
        if !nums.is_empty() {
            let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            for r in self.db.rows(&format!("SELECT ClaimProcNum,ProcNum,ClaimNum FROM claimproc WHERE ClaimNum IN ({list})"), ())? {
                cps.push((r[1].as_i64(), r[2].as_i64()));
            }
        }
        let mut proc_code: HashMap<i64, String> = HashMap::new();
        let mut icd9: Vec<i64> = vec![];
        if !cps.is_empty() {
            let list = cps.iter().map(|c| c.0.to_string()).collect::<Vec<_>>().join(",");
            let codes: HashMap<i64, String> = self.db.rows("SELECT CodeNum,ProcCode FROM procedurecode", ())?.into_iter().map(|r| (r[0].as_i64(), r[1].as_str())).collect();
            let sql = format!("SELECT ProcNum,CodeNum,IcdVersion,DiagnosticCode,DiagnosticCode2,DiagnosticCode3,DiagnosticCode4 FROM procedurelog WHERE ProcNum IN ({list})");
            for r in self.db.rows(&sql, ())? {
                let code = r[1].as_i64();
                proc_code.insert(r[0].as_i64(), if code == 0 { String::new() } else { codes.get(&code).cloned().unwrap_or_default() });
                let diag = format!("{}{}{}{}", r[3].as_str(), r[4].as_str(), r[5].as_str(), r[6].as_str());
                if r[2].as_i64() == 9 && !diag.trim().is_empty() {
                    icd9.push(r[0].as_i64());
                }
            }
        }
        let mut codes_per_claim: HashMap<i64, Vec<String>> = HashMap::new();
        let mut claims_icd9 = std::collections::HashSet::new();
        for (proc, claim) in &cps {
            if let Some(c) = proc_code.get(proc).filter(|c| !c.is_empty()) {
                codes_per_claim.entry(*claim).or_default().push(c.clone());
            }
            if icd9.contains(proc) {
                claims_icd9.insert(*claim);
            }
        }
        let chs = self.hq_clearinghouses()?;
        let dent = self.pref_long("ClearinghouseDefaultDent")?;
        let med = self.pref_long("ClearinghouseDefaultMed")?;
        Ok(rows
            .iter()
            .map(|r| {
                let num = r[0].as_i64();
                let med_type = EnumClaimMedType(r[6].as_i64());
                QueueItem {
                    claim_num: num,
                    no_send_elect: NoSendElectType(r[1].as_i64()),
                    ordinal: r[13].as_i64(),
                    pat_name: r[12].as_str(),
                    claim_status: r[2].as_str(),
                    carrier: r[3].as_str(),
                    pat_num: r[4].as_i64(),
                    med_type,
                    clearinghouse_num: clearinghouse_for(&r[5].as_str(), med_type, &chs, dent, med),
                    date_service: r[7].as_date(),
                    clinic_num: r[8].as_i64(),
                    custom_tracking: r[9].as_i64(),
                    has_icd9: claims_icd9.contains(&num),
                    prov_treat: r[10].as_i64(),
                    proc_code_string: codes_per_claim.get(&num).map(|v| v.join(", ")).unwrap_or_default(),
                    sec_date_t_edit: r[11].as_date_time(),
                    ..Default::default()
                }
            })
            .collect())
    }

    /// butSendClaims_Click and FormClaimsSend_Load: ClaimSend permission, the queue (not validated yet), the filters
    /// and the history of the last week.
    pub fn claims_send_open(&mut self) -> Result<SendView> {
        self.require(EnumPermType::ClaimSend)?;
        let mut all = self.queue_list(&[])?;
        for q in &mut all {
            q.missing_data = NOT_VALIDATED.into();
        }
        let today = self.today();
        let mut v = SendView {
            all,
            custom_defs: self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ClaimCustomTracking.0,))?,
            clearinghouses: self.hq_clearinghouses()?,
            provs: self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect(),
            hist_from: short_date_raw(today - chrono::Duration::days(7)),
            hist_to: short_date_raw(today),
            hist_types: HIST_TYPES.to_vec(),
            hist_chosen: vec![true; HIST_TYPES.len()],
            ..Default::default()
        };
        if crate::clinics_more::on(&mut self.db)? {
            // FillClinicsList: Unassigned/Default first unless the user is restricted, then the user's clinics; the
            // current clinic is selected (Unassigned at headquarters).
            let user = self.user.clone();
            let mut list = vec![];
            if !user.clinic_is_restricted {
                list.push((0, "Unassigned/Default".to_string()));
            }
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            let cur = crate::clinics::current();
            v.clinic_sel = if list.iter().any(|c| c.0 == cur) { vec![cur] } else { vec![] };
            v.clinics = Some(list);
        }
        if self.db.pref("ClaimsSendWindowValidatesOnLoad")?.as_deref() == Some("1") {
            let nums: Vec<i64> = v.all.iter().map(|q| q.claim_num).collect();
            self.validate_items(&mut v, &nums)?;
        }
        self.claims_send_history(&mut v)?;
        Ok(v)
    }

    /// FillGrid with a refresh: the queue read again, keeping what was learned about claims already shown.
    pub fn claims_send_refresh(&mut self, v: &mut SendView) -> Result<()> {
        let mut fresh = self.queue_list(&[])?;
        for f in &mut fresh {
            match v.all.iter().find(|o| o.claim_num == f.claim_num) {
                Some(old) => *f = old.clone(),
                None => f.missing_data = NOT_VALIDATED.into(),
            }
        }
        v.all = fresh;
        Ok(())
    }

    /// FillHistory: claims sent and printed (and reports) in the date range, of the types chosen.
    pub fn claims_send_history(&mut self, v: &mut SendView) -> Result<()> {
        let from = crate::format::parse_short_date(&v.hist_from);
        let to = if v.hist_to.trim().is_empty() { None } else { crate::format::parse_short_date(&v.hist_to) };
        if from.is_none() && !v.hist_from.trim().is_empty() || to.is_none() && !v.hist_to.trim().is_empty() {
            return Ok(());
        }
        let from = from.unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let mut types: Vec<i64> = v.hist_types.iter().zip(&v.hist_chosen).filter(|(_, c)| **c).map(|(t, _)| t.0).collect();
        if types.is_empty() {
            types = v.hist_types.iter().map(|t| t.0).collect();
        }
        let to_sql = match to {
            Some(d) => format!("DateTimeTrans<={}", d.format("'%Y-%m-%d 23:59:59'")),
            None => "DateTimeTrans<='9999-12-31 23:59:59'".into(),
        };
        let sql = format!(
            "SELECT (CASE WHEN etrans.PatNum=0 THEN etrans.PatientNameRaw ELSE CONCAT(CONCAT(patient.LName,', '),patient.FName) END) AS PatName,\
            (CASE WHEN etrans.carrierNum=0 THEN etrans.CarrierNameRaw ELSE carrier.CarrierName END) AS CarrierName,\
            clearinghouse.Description AS Clearinghouse,DateTimeTrans,etrans.OfficeSequenceNumber,\
            etrans.CarrierTransCounter,Etype,etrans.ClaimNum,etrans.EtransNum,etrans.AckCode,etrans.Note,etrans.EtransMessageTextNum,etrans.TranSetId835,\
            etrans.UserNum,etrans.PatNum \
            FROM etrans \
            LEFT JOIN carrier ON etrans.CarrierNum=carrier.CarrierNum \
            LEFT JOIN patient ON patient.PatNum=etrans.PatNum \
            LEFT JOIN clearinghouse ON clearinghouse.ClearinghouseNum=etrans.ClearinghouseNum \
            WHERE DateTimeTrans>={} AND {to_sql} \
            AND Etype IN ({}) \
            AND (ClaimNum<>0 OR Etype NOT IN (2,13,9,8)) \
            ORDER BY DateTimeTrans",
            from.format("'%Y-%m-%d 00:00:00'"),
            types.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(", ")
        );
        let users: HashMap<i64, String> = self.db.rows("SELECT UserNum,UserName FROM userod", ())?.into_iter().map(|r| (r[0].as_i64(), r[1].as_str())).collect();
        v.history = self
            .db
            .rows(&sql, ())?
            .into_iter()
            .map(|r| {
                let etype = EtransType(r[6].as_i64());
                let mut name = etype.name().to_string();
                if name.ends_with("_CA") {
                    name.truncate(name.len() - 3);
                }
                let ack = match r[9].as_str().as_str() {
                    "A" => "Accepted",
                    "R" => "Rejected",
                    "Recd" => "Received",
                    _ => "",
                };
                HistRow {
                    etrans_num: r[8].as_i64(),
                    etype,
                    claim_num: r[7].as_i64(),
                    pat_num: r[14].as_i64(),
                    cells: vec![
                        r[0].as_str(),
                        r[1].as_str(),
                        r[2].as_str(),
                        short_date_raw(r[3].as_date()),
                        name,
                        ack.into(),
                        users.get(&r[13].as_i64()).cloned().unwrap_or_default(),
                        r[10].as_str(),
                    ],
                }
            })
            .collect();
        Ok(())
    }

    /// Undo_Click's checks: something chosen, and several only when all are claims sent or printed.
    pub fn claims_send_undo_check(&self, v: &SendView, rows: &[usize]) -> Result<()> {
        if rows.is_empty() {
            return fail("Please select at least one item first.");
        }
        if rows.len() > 1 {
            for &i in rows {
                let t = v.history[i].etype;
                if t != EtransType::Claim_Ren && t != EtransType::ClaimSent && t != EtransType::ClaimPrinted {
                    return fail("That type of transaction cannot be undone as a group.  Please undo one at a time.");
                }
            }
        }
        Ok(())
    }

    /// Undo after Yes (Etranss.Undo for each): the claim goes back to waiting; the history entry stays.
    pub fn claims_send_undo(&mut self, v: &mut SendView, rows: &[usize]) -> Result<()> {
        for &i in rows {
            let num = v.history[i].etrans_num;
            let claim = self.db.rows("SELECT ClaimNum FROM etrans WHERE EtransNum=?", (num,))?.first().map_or(0, |r| r[0].as_i64());
            if claim == 0 {
                continue;
            }
            self.db.execute("UPDATE claim SET ClaimStatus='W' WHERE ClaimNum=?", (claim,))?;
        }
        self.claims_send_refresh(v)?;
        self.claims_send_history(v)
    }

    /// The queue's right-click Delete Claim (menuItemDeleteClaim_Click), offered when exactly one claim is chosen and
    /// its missing data says it has no procedures. A claim with procedure codes, or with paid claim procedures,
    /// refuses; otherwise its claim procedures, its ERA attachments and the claim are deleted, with the log entry.
    pub fn claims_send_delete_claim(&mut self, v: &mut SendView, claim_num: i64) -> Result<()> {
        let Some(q) = v.all.iter().find(|q| q.claim_num == claim_num).cloned() else { return Ok(()) };
        if !q.proc_code_string.is_empty() {
            return fail("Cannot delete, there are procedures attached to this claim.");
        }
        let Some(claim) = self.db.select_one::<Claim>(claim_num)? else { return Ok(()) };
        let cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (claim_num,))?;
        let paid = [ClaimProcStatus::Received, ClaimProcStatus::Supplemental, ClaimProcStatus::CapComplete, ClaimProcStatus::CapClaim];
        if cps.iter().any(|c| paid.contains(&c.status)) {
            return fail("Cannot delete, there are claim procedures attached to this claim.");
        }
        for c in &cps {
            self.db.execute("DELETE FROM claimproc WHERE ClaimProcNum = ?", (c.claim_proc_num,))?;
        }
        self.db.execute("DELETE FROM etrans835attach WHERE ClaimNum = ?", (claim_num,))?;
        self.db.execute("DELETE FROM claim WHERE ClaimNum = ?", (claim_num,))?;
        let text = format!("{}, Date Entry: {}, Date of Service: {}", q.pat_name, short_date_raw(claim.sec_date_entry), short_date_raw(claim.date_service));
        let user = self.user.clone();
        crate::security_log::write_full(&mut self.db, &user, EnumPermType::ClaimDelete, claim.pat_num, &text, claim_num, claim.sec_date_t_edit)?;
        self.claims_send_refresh(v)
    }

    /// Go to Account from the queue or the history: exactly one, with a patient.
    pub fn claims_send_goto_check(&self, count: usize) -> Result<()> {
        if count != 1 {
            return fail("Please select exactly one item first.");
        }
        Ok(())
    }
}

/// History Refresh: the date boxes must be valid.
pub fn history_dates_ok(v: &SendView) -> bool {
    (v.hist_from.trim().is_empty() || crate::format::parse_short_date(&v.hist_from).is_some())
        && (v.hist_to.trim().is_empty() || crate::format::parse_short_date(&v.hist_to).is_some())
}

/// A question Send E-Claims asks before going on; the caller shows it and calls again with the answer.
#[derive(Clone, Debug, PartialEq)]
pub enum SendAsk {
    /// Nothing was selected, so the e-claims were: "Send all selected e-claims?" (OK/Cancel).
    SendAllSelected,
    /// "There are ICD-9 codes attached to a procedure.  Would you like to send the claim without the ICD-9 codes? " (Yes/No).
    Icd9,
    /// "<folder> not found. Attempt to create?" (Yes/No).
    CreateFolder(String),
}

/// The answers given so far.
#[derive(Clone, Debug, Default)]
pub struct SendAnswers {
    pub send_all: Option<bool>,
    pub icd9: Option<bool>,
    pub create_folder: Option<bool>,
}

/// Where Send E-Claims stands.
#[derive(Clone, Debug, PartialEq)]
pub enum SendOutcome {
    Ask(SendAsk),
    /// Finished (or stopped): the messages to show in order, and the claims sent.
    Done { messages: Vec<String>, sent: Vec<i64>, auto_received: Vec<i64> },
}

fn done(messages: Vec<String>) -> Result<SendOutcome> {
    Ok(SendOutcome::Done { messages, sent: vec![], auto_received: vec![] })
}

impl Session {
    fn clearinghouse_hq(&mut self, num: i64) -> Result<Option<Clearinghouse>> {
        Ok(self.hq_clearinghouses()?.into_iter().find(|c| c.clearinghouse_num == num))
    }

    /// ClaimL.CreateClaim's missing data check for a new claim: its send-queue row (Claims.GetQueueList), checked against
    /// the row's clearinghouse (Clearinghouses.GetClearinghouse) with the UB04 fields skipped.
    pub(crate) fn claim_missing_data_new(&mut self, claim_num: i64) -> Result<String> {
        let Some(mut q) = self.queue_list(&[claim_num])?.into_iter().next() else {
            return Ok("Unable to fill claim data. Please recreate claim.".into());
        };
        let ch = self.clearinghouse_hq(q.clearinghouse_num)?;
        self.missing_data_ex(ch.as_ref(), &mut q, true)?;
        Ok(q.missing_data)
    }

    /// Eclaims.GetMissingData: the claim's missing data and warnings for the clearinghouse (clinic level).
    fn missing_data(&mut self, ch: Option<&Clearinghouse>, q: &mut QueueItem) -> Result<()> {
        self.missing_data_ex(ch, q, false)
    }

    /// Eclaims.GetMissingData with skipUB04.
    fn missing_data_ex(&mut self, ch: Option<&Clearinghouse>, q: &mut QueueItem, skip_ub04: bool) -> Result<()> {
        q.warnings.clear();
        q.missing_data.clear();
        q.errors_preventing_save.clear();
        let Some(ch) = ch else {
            q.missing_data = if q.med_type == EnumClaimMedType::Dental { "No default dental clearinghouse set." } else { "No default medical/institutional clearinghouse set." }.into();
            return Ok(());
        };
        let Some(claim) = self.db.select_one::<Claim>(q.claim_num)? else {
            q.missing_data = "Unable to validate claim data: Object reference not set to an instance of an object. Please recreate claim.".into();
            return Ok(());
        };
        if self.db.select_one::<InsPlan>(claim.plan_num)?.is_none() {
            q.errors_preventing_save = "Claim insurance plan record missing.  Please recreate claim.".into();
            q.missing_data = q.errors_preventing_save.clone();
            return Ok(());
        }
        if claim.ins_sub_num2 != 0 && self.db.select_one::<InsPlan>(claim.plan_num2)?.is_none() {
            q.missing_data = "Claim other insurance plan record missing.  Please recreate claim.".into();
            return Ok(());
        }
        if claim.prov_treat == 0 {
            q.missing_data = "No treating provider set.".into();
            return Ok(());
        }
        let f = ch.eformat;
        if f == ElectronicClaimFormat::x837D_5010_dental || f == ElectronicClaimFormat::x837_5010_med_inst {
            match self.x837_validate(ch, q.claim_num, skip_ub04) {
                Ok((missing, warnings, errors)) => {
                    q.missing_data = missing;
                    q.warnings = warnings;
                    q.errors_preventing_save = errors;
                }
                Err(e) if e.0.contains("not built") => return Err(e),
                Err(e) => q.missing_data = format!("Unable to validate claim data: {} Please recreate claim.", e.0),
            }
        } else if f == ElectronicClaimFormat::x837D_4010 || f == ElectronicClaimFormat::Renaissance || f == ElectronicClaimFormat::Canadian || f == ElectronicClaimFormat::Dutch || f == ElectronicClaimFormat::Ramq {
            return fail(format!("Claims in the {} format are not built yet in this program.", f.name()));
        }
        Ok(())
    }

    /// FormClaimsSend.ValidateProvidersTerms: providers whose term date is before the date of service.
    fn provider_terms(&mut self, q: &mut QueueItem) -> Result<()> {
        let Some(claim) = self.db.select_one::<Claim>(q.claim_num)? else { return Ok(()) };
        let provs = self.db.select::<Provider>("", ())?;
        let invalid = |n: i64| provs.iter().any(|p| p.prov_num == n && p.date_term.year() > 1880 && p.date_term < q.date_service);
        for (n, text) in [(claim.prov_bill, "Billing Provider invalid Term Date"), (claim.prov_treat, "Treating Provider invalid Term Date"), (claim.prov_order_override, "Ordering Provider Override invalid Term Date")] {
            if invalid(n) {
                if !q.missing_data.is_empty() {
                    q.missing_data += ", ";
                }
                q.missing_data += text;
            }
        }
        Ok(())
    }

    /// ValidateClaims: the e-claims not validated yet among those given, with the first one's clearinghouse.
    fn validate_items(&mut self, v: &mut SendView, nums: &[i64]) -> Result<()> {
        let todo: Vec<usize> = v.all.iter().enumerate().filter(|(_, q)| nums.contains(&q.claim_num) && !q.is_valid && q.can_send_elect()).map(|(i, _)| i).collect();
        let Some(&first) = todo.first() else { return Ok(()) };
        let hq = self.clearinghouse_hq(v.all[first].clearinghouse_num)?;
        // OverrideFields(clearinghouseHq, Clinics.ClinicNum) (clinic 0 without clinics).
        let cur = if crate::clinics_more::on(&mut self.db)? { crate::clinics::current() } else { 0 };
        let clin = match &hq {
            Some(h) => Some(self.clearinghouse_override(h, cur)?),
            None => None,
        };
        for i in todo {
            let mut q = v.all[i].clone();
            self.missing_data(clin.as_ref(), &mut q)?;
            self.provider_terms(&mut q)?;
            if q.missing_data.is_empty() {
                q.is_valid = true;
            }
            v.all[i] = q;
        }
        self.claims_send_refresh(v)
    }

    /// RefreshAndValidateSelections: the chosen claims read again and validated. Returns the warnings to show.
    pub fn claims_send_validate(&mut self, v: &mut SendView, selected: &[i64]) -> Result<Vec<String>> {
        let fresh = self.queue_list(selected)?;
        let mut messages = vec![];
        let mut sent_count = 0;
        let mut redo = vec![];
        for f in &fresh {
            if let Some(i) = v.all.iter().position(|q| q.claim_num == f.claim_num) {
                if v.all[i].claim_status == "S" || v.all[i].claim_status == "R" {
                    sent_count += 1;
                } else {
                    v.all[i] = f.clone();
                    redo.push(f.claim_num);
                }
            }
        }
        if sent_count > 0 {
            messages.push("WARNING: Some of the selected claims have already been sent or received.  They will be removed from the grid.".to_string());
        }
        if fresh.len() != selected.len() {
            messages.push("WARNING: One or more claims were deleted from outside this window.  They will be removed from the grid.".to_string());
        }
        if redo.is_empty() {
            self.claims_send_refresh(v)?;
        } else {
            self.validate_items(v, &redo)?;
        }
        Ok(messages)
    }

    /// Validate Claims (toolbar): with nothing selected, all shown after "Validate all claims?" (the caller asks).
    pub fn claims_send_validate_button(&mut self, v: &mut SendView, selected: &[i64]) -> Result<Vec<String>> {
        self.claims_send_validate(v, selected)
    }

    /// Which claims Send E-Claims would choose when none are selected (all e-claims shown; with a clearinghouse from the
    /// drop-down, those for it, else all e-claims shown).
    pub fn claims_send_autoselect(&self, v: &SendView, hq: i64) -> Vec<i64> {
        let shown = v.filtered();
        let mut sel: Vec<i64> = shown.iter().filter(|q| q.can_send_elect() && (hq == 0 || q.clearinghouse_num == hq)).map(|q| q.claim_num).collect();
        if hq != 0 && sel.is_empty() {
            sel = shown.iter().filter(|q| q.can_send_elect()).map(|q| q.claim_num).collect();
        }
        sel
    }

    /// SendEclaimsToClearinghouse with the clearinghouse from the drop-down (0: the button itself). `selected` is
    /// updated as the grid's selection would be.
    pub fn claims_send_eclaims(&mut self, v: &mut SendView, selected: &mut Vec<i64>, hq_num: i64, answers: &SendAnswers) -> Result<SendOutcome> {
        if hq_num == 0 && crate::clinics_more::on(&mut self.db)? {
            return done(vec!["When the Clinics option is enabled, you must use the dropdown list to select the clearinghouse to send to.".into()]);
        }
        let default = if hq_num == 0 { self.pref_long("ClearinghouseDefaultDent")? } else { hq_num };
        let ch_default = self.clearinghouse_hq(default)?;
        if hq_num != 0 && ch_default.is_none() {
            return done(vec!["Error. Could not locate Clearinghouse.".into()]);
        }
        if let Some(c) = &ch_default {
            if c.isa08 == "113504607" && !tesia_running() {
                return done(vec!["Please start TesiaLink first.".into()]);
            }
        }
        let format_check = |this: &mut Session, sel: &[i64], v: &SendView| -> Result<Option<String>> {
            if hq_num == 0 {
                return Ok(None);
            }
            for n in sel {
                let q = v.all.iter().find(|q| q.claim_num == *n).unwrap();
                let row = this.clearinghouse_hq(q.clearinghouse_num)?;
                if ch_default.as_ref().map(|c| c.eformat) != row.map(|c| c.eformat) {
                    return Ok(Some("The default clearinghouse format does not match the format of the selected clearinghouse.  You may need to change the clearinghouse format.  Or, you may need to add a Payor ID into a clearinghouse.".into()));
                }
            }
            Ok(None)
        };
        if selected.is_empty() || answers.send_all.is_some() {
            if selected.is_empty() {
                *selected = self.claims_send_autoselect(v, hq_num);
            }
            if selected.is_empty() {
                return done(vec!["No claims to send.".into()]);
            }
            if let Some(m) = format_check(self, selected, v)? {
                return done(vec![m]);
            }
            match answers.send_all {
                None => return Ok(SendOutcome::Ask(SendAsk::SendAllSelected)),
                Some(false) => {
                    selected.clear();
                    return done(vec![]);
                }
                Some(true) => {}
            }
        } else if let Some(m) = format_check(self, selected, v)? {
            return done(vec![m]);
        }
        let mut messages = self.claims_send_validate(v, selected)?;
        selected.retain(|n| v.all.iter().any(|q| q.claim_num == *n));
        if selected.is_empty() {
            messages.push("No claims to send.".into());
            return done(messages);
        }
        // The grid's order.
        let items: Vec<QueueItem> = v.filtered().into_iter().filter(|q| selected.contains(&q.claim_num)).cloned().collect();
        let outcome = self.send_queue_items(items, hq_num, answers, &mut messages)?;
        let (sent, auto) = match outcome {
            Some(x) => x,
            None => return Ok(SendOutcome::Ask(pending_ask(answers, &messages))),
        };
        let sent_nums: Vec<i64> = sent.iter().map(|q| q.claim_num).collect();
        for q in &sent {
            let user = self.user.clone();
            crate::security_log::write_full(&mut self.db, &user, EnumPermType::ClaimSend, q.pat_num, "Claim sent from Claims Send Window.", q.claim_num, q.sec_date_t_edit)?;
        }
        v.all.retain(|q| !sent_nums.contains(&q.claim_num));
        selected.clear();
        self.claims_send_refresh(v)?;
        self.claims_send_history(v)?;
        Ok(SendOutcome::Done { messages, sent: sent_nums, auto_received: auto })
    }

    /// ClaimL.SendClaimSendQueueItems and Eclaims.SendBatch for files saved to disk. None: a question is waiting
    /// (its text is the last of `messages` for the folder question). Returns the items sent and those received at
    /// once because benefits are not assigned.
    fn send_queue_items(&mut self, mut items: Vec<QueueItem>, hq_num: i64, answers: &SendAnswers, messages: &mut Vec<String>) -> Result<Option<(Vec<QueueItem>, Vec<i64>)>> {
        if items.is_empty() {
            return Ok(Some((vec![], vec![])));
        }
        // SendClaimSendQueueItems: with clinics on, all claims for the same clinic.
        let clinics_on = crate::clinics_more::on(&mut self.db)?;
        let claim_clinic = self.db.select_one::<Claim>(items[0].claim_num)?.map_or(0, |c| c.clinic_num);
        if clinics_on {
            for q in items.iter().skip(1) {
                if self.db.select_one::<Claim>(q.claim_num)?.map_or(0, |c| c.clinic_num) != claim_clinic {
                    messages.push("All claims must be for the same clinic.  You can use the combobox at the top to filter.".into());
                    return Ok(Some((vec![], vec![])));
                }
            }
        }
        let claim_clinic = if clinics_on { claim_clinic } else { 0 };
        let ch0 = items[0].clearinghouse_num;
        let med0 = self.db.select_one::<Claim>(items[0].claim_num)?.map_or(EnumClaimMedType::Dental, |c| c.med_type);
        for i in 0..items.len() {
            if items[i].clearinghouse_num != ch0 {
                messages.push("All claims must be for the same clearinghouse.".into());
                return Ok(Some((vec![], vec![])));
            }
            let med = self.db.select_one::<Claim>(items[i].claim_num)?.map_or(EnumClaimMedType::Dental, |c| c.med_type);
            if med != med0 {
                messages.push("All claims must have the same MedType.".into());
                return Ok(Some((vec![], vec![])));
            }
            let Some(ch) = self.clearinghouse_hq(items[i].clearinghouse_num)? else {
                messages.push("Error. Could not locate Clearinghouse.".into());
                return Ok(Some((vec![], vec![])));
            };
            let f = ch.eformat;
            if (f == ElectronicClaimFormat::x837D_4010 || f == ElectronicClaimFormat::x837D_5010_dental) && med != EnumClaimMedType::Dental
                || f == ElectronicClaimFormat::x837_5010_med_inst && med != EnumClaimMedType::Medical && med != EnumClaimMedType::Institutional
            {
                messages.push(format!("On claim {i}, the MedType does not match the clearinghouse e-format."));
                return Ok(Some((vec![], vec![])));
            }
            if items[i].has_icd9 {
                match answers.icd9 {
                    None => return Ok(None),
                    Some(false) => return Ok(Some((vec![], vec![]))),
                    Some(true) => {}
                }
            }
            if !items[i].is_valid {
                let clin = self.clearinghouse_override(&ch, 0)?;
                let mut q = items[i].clone();
                self.missing_data(Some(&clin), &mut q)?;
                if q.missing_data.is_empty() {
                    q.is_valid = true;
                }
                items[i] = q;
            }
            if !items[i].is_valid && items[i].can_send_elect() {
                messages.push("Not allowed to send e-claims with missing information.".into());
                return Ok(Some((vec![], vec![])));
            }
            if items[i].no_send_elect == NoSendElectType::NoSendElect {
                messages.push("Not allowed to send e-claims.".into());
                return Ok(Some((vec![], vec![])));
            }
            if items[i].no_send_elect == NoSendElectType::NoSendSecondaryElect && items[i].ordinal != 1 {
                messages.push("Only allowed to send primary insurance e-claims.".into());
                return Ok(Some((vec![], vec![])));
            }
        }
        if hq_num != 0 {
            for q in &mut items {
                q.clearinghouse_num = hq_num;
            }
        }
        let Some(hq) = self.clearinghouse_hq(items[0].clearinghouse_num)? else {
            messages.push("Error. Could not locate Clearinghouse.".into());
            return Ok(Some((vec![], vec![])));
        };
        let ch = self.clearinghouse_override(&hq, claim_clinic)?;
        self.send_batch(&ch, &mut items, med0, answers, messages)
    }

    /// Eclaims.SendBatch with x837Controller.SendBatch: the next batch number, the file in the export folder (and
    /// its archive copy), the client program started, then the claims marked sent with one message text.
    fn send_batch(&mut self, ch: &Clearinghouse, items: &mut [QueueItem], med: EnumClaimMedType, answers: &SendAnswers, messages: &mut Vec<String>) -> Result<Option<(Vec<QueueItem>, Vec<i64>)>> {
        let f = ch.eformat;
        if f == ElectronicClaimFormat::Canadian {
            messages.push("Cannot send Canadian claims as part of Eclaims.SendBatch.".into());
            return Ok(Some((vec![], vec![])));
        }
        if f != ElectronicClaimFormat::x837D_5010_dental && f != ElectronicClaimFormat::x837_5010_med_inst {
            return fail(format!("Sending claims in the {} format is not built yet in this program.", f.name()));
        }
        let bridge = ch.comm_bridge;
        let local = [
            EclaimsCommBridge::None,
            EclaimsCommBridge::Renaissance,
            EclaimsCommBridge::PostnTrack,
            EclaimsCommBridge::RECS,
            EclaimsCommBridge::Inmediata,
            EclaimsCommBridge::AOS,
            EclaimsCommBridge::ClaimX,
        ];
        if !local.contains(&bridge) {
            return fail(format!(
                "Sending through {} needs a live connection to the clearinghouse, which is not built in this program. Set the clearinghouse's comm bridge to None to save the claim file to its export folder.",
                ch.description
            ));
        }
        if ch.sender_tin.trim().is_empty() {
            // 24.3 would send under its own vendor's submitter ID; here the office's own is required.
            return fail("Enter the sender TIN, name and telephone for this clearinghouse in its setup before sending claims.");
        }
        // The folder question comes after the batch number in 24.3; it is asked first here and the number taken after.
        let folder = ch.export_path.clone();
        let mut folder_missing = false;
        if ch.is_claim_export_allowed && !std::path::Path::new(&folder).is_dir() {
            folder_missing = true;
            if answers.create_folder.is_none() {
                messages.push(format!("{folder} not found. Attempt to create?"));
                return Ok(None);
            }
        }
        let batch = self.next_batch_number(ch)?;
        let mut save_file = String::new();
        if ch.is_claim_export_allowed {
            if folder_missing {
                if answers.create_folder == Some(true) {
                    if std::fs::create_dir_all(&folder).is_ok() {
                        messages.push("Folder created.".into());
                    } else {
                        messages.push(format!("Could not create directory {folder}\r\nGo to Setup, Family/Insurance, Clearinghouses, and double-click the desired clearinghouse to update the path."));
                        return Ok(Some((vec![], vec![])));
                    }
                } else {
                    messages.push(format!("{folder} not created. \r\nGo to Setup, Family/Insurance, Clearinghouses, and double-click the desired clearinghouse to update the path."));
                    return Ok(Some((vec![], vec![])));
                }
            }
            if bridge == EclaimsCommBridge::RECS {
                let p = combine(&folder, "ecs.txt");
                if std::path::Path::new(&p).exists() {
                    messages.push("You must send your existing claims from the RECS program before you can create another batch.".into());
                    return Ok(Some((vec![], vec![])));
                }
                save_file = p;
            } else {
                save_file = combine(&folder, &format!("claims{batch}.txt"));
            }
        }
        let nums: Vec<i64> = items.iter().map(|q| q.claim_num).collect();
        let mut text = match self.x837_generate(ch, batch, &nums, med) {
            Ok(t) => t,
            Err(e) if e.0.contains("not built") => return Err(e),
            Err(e) => {
                messages.push(e.0);
                return Ok(Some((vec![], vec![])));
            }
        };
        if ch.is_claim_export_allowed {
            if bridge == EclaimsCommBridge::PostnTrack {
                text = text.replace(['\r', '\n'], "");
            }
            if let Err(e) = std::fs::write(&save_file, text.as_bytes()) {
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    messages.push(format!("{e}  Permissions for that folder need to be changed."));
                } else {
                    messages.push(e.to_string());
                }
                return Ok(Some((vec![], vec![])));
            }
            copy_to_archive(&save_file, messages);
        }
        if text.is_empty() {
            return Ok(Some((vec![], vec![])));
        }
        // The client program.
        if !ch.client_program.is_empty() || matches!(bridge, EclaimsCommBridge::RECS | EclaimsCommBridge::Inmediata | EclaimsCommBridge::AOS | EclaimsCommBridge::ClaimX) {
            let started = if ch.client_program.is_empty() { Err("The system cannot find the file specified".to_string()) } else { start_program(&ch.client_program) };
            match bridge {
                EclaimsCommBridge::None | EclaimsCommBridge::Renaissance | EclaimsCommBridge::PostnTrack => {
                    if !std::path::Path::new(&ch.client_program).exists() {
                        messages.push(format!("{} does not exist.", ch.client_program));
                    } else if started.is_err() {
                        messages.push("Client program could not be started.  It may already be running. You must open your client program to finish sending claims.".into());
                    }
                }
                EclaimsCommBridge::RECS => {
                    if let Err(e) = started {
                        messages.push(format!("Claim file created, but could not launch RECS client.\r\n{e}"));
                    }
                }
                EclaimsCommBridge::Inmediata => {
                    if let Err(e) = started {
                        messages.push(format!("Claim file created, but could not launch Inmediata client.\r\n{e}"));
                    }
                }
                EclaimsCommBridge::AOS => {
                    if let Err(e) = started {
                        messages.push(format!("Claim file created, but could not launch AOS Communicator.\r\n{e}"));
                    }
                }
                _ => {
                    if let Err(e) = started {
                        messages.push(format!("Claim file created, but encountered an error while launching ClaimX Client.:\r\n{e}"));
                    }
                }
            }
        }
        // Marked sent, all pointing at one message text.
        let etype = if f == ElectronicClaimFormat::Renaissance { EtransType::Claim_Ren } else { EtransType::ClaimSent };
        let mut mt = EtransMessageText { message_text: text, ..Default::default() };
        self.db.insert(&mut mt)?;
        let mut auto = vec![];
        for q in items.iter_mut() {
            let num = self.set_claim_sent_or_printed(q.claim_num, &q.claim_status, q.pat_num, ch.hq_clearinghouse_num, etype, batch)?;
            let mut e = self.db.select_one::<Etrans>(num)?.unwrap_or_default();
            e.etrans_message_text_num = mt.etrans_message_text_num;
            let old = self.db.select_one::<Etrans>(num)?.unwrap_or_default();
            self.db.update(&e, &old)?;
            q.claim_status = "S".into();
        }
        for q in items.iter() {
            if self.receive_as_no_payment_if_needed(q.claim_num)? {
                auto.push(q.claim_num);
            }
        }
        Ok(Some((items.to_vec(), auto)))
    }

    /// Clearinghouses.GetNextBatchNumber: 1 to 999 (999999 for Canadian), saved at once.
    fn next_batch_number(&mut self, ch: &Clearinghouse) -> Result<i32> {
        let last = self.db.rows("SELECT LastBatchNumber FROM clearinghouse WHERE ClearinghouseNum = ?", (ch.hq_clearinghouse_num,))?.first().map_or(0, |r| r[0].as_i64()) as i32;
        let max = if ch.eformat == ElectronicClaimFormat::Canadian { 999999 } else { 999 };
        let batch = if last == max { 1 } else { last + 1 };
        self.db.execute(&format!("UPDATE clearinghouse SET LastBatchNumber={batch} WHERE ClearinghouseNum = ?"), (ch.hq_clearinghouse_num,))?;
        Ok(batch)
    }

    /// Etranss.SetClaimSentOrPrinted (not Canadian): the history entry with the claim's carriers, and the claim sent
    /// unless received or in process. Returns the new entry's number.
    pub fn set_claim_sent_or_printed(&mut self, claim_num: i64, claim_status: &str, pat_num: i64, clearinghouse_num: i64, etype: EtransType, batch: i32) -> Result<i64> {
        let mut e = Etrans { clearing_house_num: clearinghouse_num, etype, claim_num, pat_num, user_num: self.user.user_num, ..Default::default() };
        let rows = self.db.rows(
            "SELECT carrier1.CarrierNum,carrier2.CarrierNum AS CarrierNum2 FROM claim \
            LEFT JOIN insplan insplan1 ON insplan1.PlanNum=claim.PlanNum \
            LEFT JOIN carrier carrier1 ON carrier1.CarrierNum=insplan1.CarrierNum \
            LEFT JOIN insplan insplan2 ON insplan2.PlanNum=claim.PlanNum2 \
            LEFT JOIN carrier carrier2 ON carrier2.CarrierNum=insplan2.CarrierNum \
            WHERE claim.ClaimNum=?",
            (claim_num,),
        )?;
        match rows.first() {
            Some(r) => {
                e.carrier_num = r[0].as_i64();
                e.carrier_num2 = r[1].as_i64();
            }
            None => e.note = "Primry carrier and secondary carrier are unknown due to missing claim.  Invalid ClaimNum.  Claim may have been deleted during sending.".into(),
        }
        e.batch_number = batch;
        if claim_status != "R" && claim_status != "I" {
            let today = self.db.now()?.date().format("'%Y-%m-%d'").to_string();
            self.db.execute(
                &format!("UPDATE claim SET ClaimStatus = 'S',DateSent={today}, DateSentOrig=(CASE WHEN DateSentOrig='0001-01-01' THEN {today} ELSE DateSentOrig END) WHERE ClaimNum = ?"),
                (claim_num,),
            )?;
        }
        self.db.insert(&mut e)?;
        Ok(e.etrans_num)
    }
}

fn pending_ask(answers: &SendAnswers, messages: &[String]) -> SendAsk {
    if let Some(m) = messages.last().filter(|m| m.ends_with(" not found. Attempt to create?")) {
        if answers.create_folder.is_none() {
            return SendAsk::CreateFolder(m.clone());
        }
    }
    SendAsk::Icd9
}

/// ODFileUtils.CombinePaths for two parts.
fn combine(folder: &str, file: &str) -> String {
    let p = std::path::Path::new(folder).join(file);
    p.to_string_lossy().into_owned()
}

/// x837Controller.CopyToArchive: a copy in the export folder's archive subfolder.
fn copy_to_archive(file: &str, messages: &mut Vec<String>) {
    let path = std::path::Path::new(file);
    let dir = path.parent().map(|d| d.join("archive")).unwrap_or_default();
    let r = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(path, dir.join(path.file_name().unwrap_or_default())).map(|_| ()));
    if let Err(e) = r {
        messages.push(format!(
            "Unable to copy file to the archive directory. Check to make sure you have permission to modify the archive located at {}\r\n\r\nError message: {e}",
            dir.display()
        ));
    }
}

fn start_program(path: &str) -> std::result::Result<(), String> {
    std::process::Command::new(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Whether TesiaLink is running (Process.GetProcessesByName).
fn tesia_running() -> bool {
    std::process::Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq TesiaLink.exe", "/NH"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("tesialink"))
        .unwrap_or(false)
}

impl Session {
    /// Claims.GetPrimaryOrSecondaryClaimsNotReceived for the claims just received at no payment: their unsent or held
    /// secondary claims, for PromptForPrimaryOrSecondaryClaim.
    pub fn claims_send_secondaries(&mut self, received: &[i64]) -> Result<Vec<Claim>> {
        let mut out: Vec<Claim> = vec![];
        for n in received {
            for c in self.claim_secondaries_waiting(*n)? {
                if out.iter().all(|o| o.claim_num != c.claim_num) {
                    out.push(c);
                }
            }
        }
        Ok(out)
    }

    /// "Change the claim status to 'Waiting to send'" (and the first step of "Send secondary claim(s) now"): the
    /// claims set waiting, figured again when ClaimPrimaryReceivedRecalcSecondary is on.
    pub fn claims_send_set_waiting(&mut self, claims: &[Claim]) -> Result<()> {
        let recalc = self.db.pref("ClaimPrimaryReceivedRecalcSecondary")?.as_deref() == Some("1");
        for c in claims {
            let mut n = c.clone();
            n.claim_status = "W".into();
            self.db.update(&n, c)?;
            if recalc {
                let data = self.ins_data(n.pat_num)?;
                self.claim_calculate_and_update(n.claim_num, &data)?;
            }
        }
        Ok(())
    }

    /// "Send secondary claim(s) now": ClaimL.SendClaimSendQueueItems with the clearinghouse chosen for each claim.
    pub fn claims_send_direct(&mut self, claim_nums: &[i64], answers: &SendAnswers) -> Result<SendOutcome> {
        let items = self.queue_list(claim_nums)?;
        let mut messages = vec![];
        match self.send_queue_items(items, 0, answers, &mut messages)? {
            None => Ok(SendOutcome::Ask(pending_ask(answers, &messages))),
            Some((sent, auto)) => Ok(SendOutcome::Done { messages, sent: sent.iter().map(|q| q.claim_num).collect(), auto_received: auto }),
        }
    }
}
