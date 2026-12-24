//! Manage > Send Claims (FormClaimsSend): the claims waiting to be sent with their clearinghouse, the filters, and
//! the history of claims sent and printed with Undo.
use crate::format::short_date_raw;
use crate::{fail, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{NaiveDate, NaiveDateTime};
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
            .filter(|q| custom <= 0 || q.custom_tracking == custom)
            .filter(|q| has(&self.carrier_filter, &q.carrier))
            .filter(|q| has(&self.prov_filter, self.provs.get(&q.prov_treat).map_or("", |s| s.as_str())))
            .filter(|q| has(&self.proc_filter, &q.proc_code_string))
            .collect()
    }

    pub fn clearinghouse_descript(&self, num: i64) -> String {
        if num == 0 {
            return String::new();
        }
        self.clearinghouses.iter().find(|c| c.clearinghouse_num == num).map_or(String::new(), |c| c.description.clone())
    }

    /// The grid's text (FillGrid): DateService, Patient Name, Carrier Name, Provider, M/D, Clearinghouse, Warnings,
    /// Missing Info, Ordinal, ProcCodes. A claim with no procedures gets " and delete this one" added once.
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
                self.provs.get(&q.prov_treat).cloned().unwrap_or_default(),
                match q.med_type.0 {
                    0 => "Dent",
                    1 => "Med",
                    2 => "Inst",
                    _ => "",
                }
                .into(),
            ];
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
        if self.db.pref("EasyNoClinics")?.as_deref() == Some("0") {
            return fail("Send Claims with clinics is not built yet in this program.");
        }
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
