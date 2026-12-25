//! Charting procedures from the Chart module's Enter Treatment panel: a typed code on the teeth and surfaces
//! selected (ControlChart.EnterTypedCode, AddQuick, AddProcHelper and ChartModules.AddProcHelper in 24.3). The cases
//! where 24.3 opens the Edit Procedure window to fill in what is missing are refused for now, before anything is
//! written.
use crate::ins_hist::{hist_for_proc, ClaimProcHist, History};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

fn not_built<T>(what: &str) -> Result<T> {
    fail(format!("{what} is not built yet in this program. Use the original program to chart this procedure."))
}

/// What the Enter Treatment panel holds when a code is entered.
#[derive(Clone, Debug)]
pub struct EnterTx {
    pub status: ProcStat,
    /// The date box (empty for today).
    pub date: String,
    pub priority: i64,
    pub dx: i64,
    pub prognosis: i64,
    /// The teeth selected on the tooth chart, in the order picked (database numbering).
    pub teeth: Vec<String>,
    /// The surfaces box.
    pub surf: String,
}

/// What a typed code charted: procedures done, and those 24.3 opens the Edit Procedure window for (in order, each
/// charted only when the one before it is done).
#[derive(Clone, Debug, Default)]
pub struct EnterResult {
    pub added: Vec<i64>,
    pub pending: Vec<Procedure>,
}

/// Tooth.ToInt: permanent teeth by number, primary teeth by the permanent tooth they sit over.
pub fn tooth_to_int(t: &str) -> i64 {
    if let Ok(n) = t.parse::<i64>() {
        return if n > 50 { n - 50 } else { n };
    }
    match t.chars().next() {
        Some(c @ 'A'..='J') => (c as i64 - 'A' as i64) + 4,
        Some(c @ 'K'..='T') => (c as i64 - 'K' as i64) + 20,
        _ => 0,
    }
}

/// Tooth.IsValidDB (and IsValidEntry for Universal numbering).
pub fn is_valid_tooth(t: &str) -> bool {
    let b = t.as_bytes();
    match b.len() {
        1 if (b'A'..=b'T').contains(&b[0]) => return true,
        2 if (b'A'..=b'T').contains(&b[0]) && b[1] == b'S' => return true,
        _ => {}
    }
    if b.is_empty() || b.len() > 2 || !(b'1'..=b'9').contains(&b[0]) || !b.iter().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let n: i64 = t.parse().unwrap_or(0);
    n <= 32 || (51..=82).contains(&n)
}

pub fn is_anterior(t: &str) -> bool {
    if !is_valid_tooth(t) {
        return false;
    }
    let n = tooth_to_int(t);
    (6..=11).contains(&n) || (22..=27).contains(&n)
}

pub fn is_posterior(t: &str) -> bool {
    if !is_valid_tooth(t) {
        return false;
    }
    let n = tooth_to_int(t);
    (1..=5).contains(&n) || (12..=21).contains(&n) || (28..=32).contains(&n)
}

/// Tooth.SurfTidyFromDisplayToDb (US).
pub fn surf_to_db(surf: &str, tooth: &str) -> String {
    let s: Vec<String> = surf.chars().map(|c| c.to_uppercase().to_string()).collect();
    let has = |x: &str| s.iter().any(|c| c == x);
    let mut out = String::new();
    if has("M") {
        out += "M";
    }
    if (tooth.is_empty() || is_posterior(tooth)) && has("O") {
        out += "O";
    }
    if (tooth.is_empty() || is_anterior(tooth)) && has("I") {
        out += "I";
    }
    if has("D") {
        out += "D";
    }
    if (tooth.is_empty() || is_posterior(tooth)) && has("B") {
        out += "B";
    }
    if (tooth.is_empty() || is_anterior(tooth)) && has("F") {
        out += "F";
    }
    if has("V") {
        out += "V";
    }
    if has("L") {
        out += "L";
    }
    out
}

impl Session {
    /// EnterTypedCode: the checks, then one procedure per selected tooth (or one for the mouth, quadrant or arch).
    /// Returns the procedures charted.
    pub fn enter_typed_code(&mut self, pat_num: i64, code_text: &str, tx: &EnterTx) -> Result<EnterResult> {
        let date_tp = if tx.date.trim().is_empty() { self.today() } else { crate::format::parse_short_date(&tx.date).unwrap_or(self.today()) };
        let mut text = code_text.trim().to_string();
        if tx.status == ProcStat::C {
            if self.db.pref("AllowSettingProcsComplete")?.as_deref() != Some("1") {
                return fail("Set the procedure complete by setting the appointment complete. If you want to be able to set procedures complete, you must turn on that option in Setup | Preferences | Chart - Procedures.");
            }
            let code_num = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (text.clone(),))?.first().map_or(0, |c| c.code_num);
            self.require_dated(EnumPermType::ProcComplCreate, date_tp, code_num, 0.0)?;
        }
        if text.len() == 4 && text.chars().all(|c| c.is_ascii_digit()) {
            match self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (text.clone(),))?.pop() {
                None => text = format!("D{text}"),
                Some(c) => {
                    if self.db.select_one::<Def>(c.proc_cat)?.is_some_and(|d| d.is_hidden) {
                        text = format!("D{text}");
                    }
                }
            }
        }
        let Some(code) = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (text.clone(),))?.pop() else { return fail("Invalid code.") };
        if self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
            return fail(format!("Code is in a hidden category and cannot be added from here: {text}"));
        }
        // What the procedures would need that is not ported, before anything is written.
        self.refuse_chart_entry(pat_num, &code, tx)?;
        if text != "D9986" && text != "D9987" {
            // Procedures.SetDateFirstVisit, situation 1.
            let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
            if chrono::Datelike::year(&pat.date_first_visit) <= 1880 {
                let done = self.db.rows(
                    "SELECT COUNT(*) from procedurelog INNER JOIN procedurecode on procedurecode.CodeNum = procedurelog.CodeNum AND procedurecode.ProcCode NOT IN ('D9986','D9987') WHERE PatNum = ? AND ProcStatus = '2'",
                    (pat_num,),
                )?;
                if done.first().map_or(0, |r| r[0].as_i64()) == 0 {
                    self.db.execute("UPDATE patient SET DateFirstVisit = ? WHERE PatNum = ?", (self.today().format("%Y-%m-%d").to_string(), pat_num))?;
                }
            }
        }
        let mut added = vec![];
        let mut pending = vec![];
        let none = tx.teeth.is_empty();
        let n_loops = tx.teeth.len().max(1);
        for n in 0..n_loops {
            let area = code.treat_area;
            if matches!(area, TreatmentArea::None | TreatmentArea::Arch | TreatmentArea::Mouth | TreatmentArea::Quad | TreatmentArea::Sextant | TreatmentArea::ToothRange) && n > 0 {
                continue;
            }
            let mut p = Procedure { proc_status: ProcStat::D, code_num: code.code_num, ..Default::default() };
            if code.area_also_tooth_range {
                if none {
                    pending.push(p);
                    continue;
                }
                return not_built("Charting a quadrant or arch code that also takes a tooth range");
            }
            match area {
                TreatmentArea::Quad => {
                    if none {
                        pending.push(p.clone());
                    }
                    for q in quads_for_teeth(&tx.teeth) {
                        let mut c = p.clone();
                        c.surf = q;
                        added.extend(self.add_quick(pat_num, c, tx, date_tp)?);
                    }
                }
                TreatmentArea::Surf => {
                    let mut valid = true;
                    if none {
                        valid = false;
                    } else {
                        p.tooth_num = tx.teeth[n].clone();
                    }
                    if tx.surf.is_empty() {
                        valid = false;
                    } else {
                        p.surf = surf_to_db(&tx.surf, &p.tooth_num);
                    }
                    if valid {
                        added.extend(self.add_quick(pat_num, p, tx, date_tp)?);
                    } else {
                        pending.push(p);
                    }
                }
                TreatmentArea::Tooth => {
                    if none {
                        pending.push(p);
                    } else {
                        p.tooth_num = tx.teeth[n].clone();
                        added.extend(self.add_quick(pat_num, p, tx, date_tp)?);
                    }
                }
                TreatmentArea::ToothRange => {
                    if none {
                        pending.push(p);
                    } else {
                        p.tooth_range = tx.teeth.join(",");
                        added.extend(self.add_quick(pat_num, p, tx, date_tp)?);
                    }
                }
                TreatmentArea::Arch => {
                    if none {
                        return not_built("Charting an arch code without teeth (the arch it suggests)");
                    }
                    for a in arches_for_teeth(&tx.teeth) {
                        let mut c = p.clone();
                        c.surf = a;
                        added.extend(self.add_quick(pat_num, c, tx, date_tp)?);
                    }
                }
                TreatmentArea::Sextant => pending.push(p),
                _ => added.extend(self.add_quick(pat_num, p, tx, date_tp)?),
            }
        }
        // EnterTypedCode's end: the ProcedureComplete automation with every procedure charted (those still to open in
        // Edit Procedure included).
        if tx.status == ProcStat::C {
            let mut nums = vec![];
            for n in &added {
                nums.push(self.db.select_one::<Procedure>(*n)?.map_or(0, |p| p.code_num));
            }
            nums.extend(pending.iter().map(|p| p.code_num));
            let codes = self.automation_codes_of(&nums)?;
            self.automation_trigger(EnumAutomationTrigger::ProcedureComplete, Some(&codes), pat_num, 0, &crate::automation::TriggerObj::None)?;
        }
        Ok(EnterResult { added, pending })
    }

    /// AddProcedure up to the window: the procedure charted (hidden as deleted while the window is open, unless it
    /// already has what it needs), for the Edit Procedure window to open as a new one with `tx.status`.
    pub fn chart_pending(&mut self, pat_num: i64, mut p: Procedure, tx: &EnterTx) -> Result<i64> {
        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
        if self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
            return fail(format!("Cannot add procedure because it is in a hidden category: {}", code.proc_code));
        }
        p.date_tp = if tx.date.trim().is_empty() { self.today() } else { crate::format::parse_short_date(&tx.date).unwrap_or(self.today()) };
        if tx.status == ProcStat::C && p.date_tp > self.today() && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
            return fail("Completed procedures cannot be set for future dates.");
        }
        let valid = match code.treat_area {
            TreatmentArea::None | TreatmentArea::Mouth => true,
            TreatmentArea::Surf => !(p.surf.is_empty() || p.tooth_num.is_empty()),
            TreatmentArea::Tooth => !p.tooth_num.is_empty(),
            TreatmentArea::Quad | TreatmentArea::Sextant | TreatmentArea::Arch => !p.surf.is_empty(),
            TreatmentArea::ToothRange => !p.tooth_range.is_empty(),
            _ => false,
        };
        let status = if valid || !matches!(tx.status, ProcStat::TP | ProcStat::C) { tx.status } else { ProcStat::D };
        let mut probe = p.clone();
        probe.pat_num = pat_num;
        let mandibular = !p.tooth_range.is_empty() && p.tooth_range.split(',').any(|t| !is_maxillary(t));
        if self.recommended_code_num(&probe, &code, mandibular, false)? != p.code_num {
            return not_built("The auto code suggestion (a different code fits this tooth and surfaces)");
        }
        let as_tx = EnterTx { status, ..tx.clone() };
        self.add_proc_helper(pat_num, &mut p, &code, &as_tx)?;
        Ok(p.proc_num)
    }

    /// AddProcedure after the window's Save: the treatment plan, the set-complete helper and the completed entry.
    pub fn chart_pending_saved(&mut self, proc_num: i64, tx: &EnterTx) -> Result<()> {
        let Some(mut p) = self.db.select_one::<Procedure>(proc_num)? else { return Ok(()) };
        if matches!(p.proc_status, ProcStat::TP | ProcStat::TPi) {
            self.attach_proc_to_tps(&mut p, tx.priority)?;
        }
        if p.proc_status == ProcStat::C {
            let system = self.db.pref("CQMDefaultEncounterCodeSystem")?.unwrap_or_default();
            let value = self.db.pref("CQMDefaultEncounterCodeValue")?.unwrap_or_default();
            if !system.is_empty() && value != "none" {
                let exists = !self.db.select::<Encounter>("WHERE PatNum = ? AND DateEncounter = ? AND ProvNum = ?", (p.pat_num, p.proc_date.format("%Y-%m-%d").to_string(), p.prov_num))?.is_empty();
                if !exists {
                    self.db.insert(&mut Encounter { pat_num: p.pat_num, prov_num: p.prov_num, date_encounter: p.proc_date, code_system: system, code_value: value, ..Default::default() })?;
                }
            }
        }
        if matches!(p.proc_status, ProcStat::C | ProcStat::EC | ProcStat::EO) {
            self.recall_synch(p.pat_num)?;
        }
        if tx.status == ProcStat::C {
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            let mut text = format!("{}, ", code.proc_code);
            let teeth = tx.teeth.join(", ");
            if !teeth.trim().is_empty() {
                text += &format!("Teeth: {teeth}, ");
            }
            text += &format!("Fee: {:.2}, {}", p.proc_fee, code.descript);
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::ProcComplCreate, p.pat_num, &text, 0)?;
        }
        Ok(())
    }

    /// The cases where 24.3 would open the Edit Procedure window or another window, and data not ported.
    pub(crate) fn refuse_chart_entry(&mut self, pat_num: i64, code: &ProcedureCode, tx: &EnterTx) -> Result<()> {
        if code.paint_type == ToothPaintingType::Extraction && !self.db.select::<AutoCodeItem>("WHERE CodeNum = ?", (code.code_num,))?.is_empty() {
            return not_built("Charting an extraction code that has auto codes (Setup, Auto Codes)");
        }
        if !self.db.select::<DiscountPlanSub>("WHERE PatNum = ?", (pat_num,))?.is_empty() {
            return not_built("Charting for a patient with a discount plan");
        }
        if !self.db.select::<OrthoCase>("WHERE PatNum = ? AND IsActive = 1", (pat_num,))?.is_empty() {
            return not_built("Charting for a patient with an active ortho case");
        }
        if tx.status == ProcStat::C {
            if self.db.pref("SalesTaxDoAutomate")?.as_deref() == Some("1") {
                return not_built("Charting completed procedures with automatic sales tax");
            }
        }
        if self.db.pref("MedicalFeeUsedForNewProcs")?.as_deref() == Some("1") && !code.medical_code.is_empty() {
            return not_built("Fees from medical codes (MedicalFeeUsedForNewProcs)");
        }
        Ok(())
    }

    /// AddQuick: AddProcHelper, then the set-complete helper and the entry for a completed procedure.
    fn add_quick(&mut self, pat_num: i64, p: Procedure, tx: &EnterTx, date_tp: NaiveDate) -> Result<Vec<i64>> {
        self.add_quick_as(pat_num, p, tx, date_tp, false)
    }

    /// AddQuick for a procedure charted as an additional one.
    pub(crate) fn add_quick_as(&mut self, pat_num: i64, mut p: Procedure, tx: &EnterTx, date_tp: NaiveDate, additional: bool) -> Result<Vec<i64>> {
        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
        if self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
            return fail(format!("Cannot add procedure because it is in a hidden category: {}", code.proc_code));
        }
        p.date_tp = date_tp;
        if tx.status == ProcStat::C && p.date_tp > self.today() && self.db.pref("FutureTransDatesAllowed")?.as_deref() != Some("1") {
            return fail("Completed procedures cannot be set for future dates.");
        }
        // AutoCodeItems.GetRecommendedCodeNum: a different suggested code would open the auto code window.
        let mut probe = p.clone();
        probe.pat_num = pat_num;
        let mandibular = !p.tooth_range.is_empty() && p.tooth_range.split(',').any(|t| !is_maxillary(t));
        if self.recommended_code_num_as(&probe, &code, mandibular, false, additional)? != p.code_num {
            return not_built("The auto code suggestion (a different code fits this tooth and surfaces)");
        }
        self.add_proc_helper(pat_num, &mut p, &code, tx)?;
        // ChartModules.AddProcSetCompleteHelper.
        if p.proc_status == ProcStat::C {
            let system = self.db.pref("CQMDefaultEncounterCodeSystem")?.unwrap_or_default();
            let value = self.db.pref("CQMDefaultEncounterCodeValue")?.unwrap_or_default();
            if !system.is_empty() && value != "none" {
                let exists = !self.db.select::<Encounter>("WHERE PatNum = ? AND DateEncounter = ? AND ProvNum = ?", (pat_num, p.proc_date.format("%Y-%m-%d").to_string(), p.prov_num))?.is_empty();
                if !exists {
                    self.db.insert(&mut Encounter { pat_num, prov_num: p.prov_num, date_encounter: p.proc_date, code_system: system, code_value: value, ..Default::default() })?;
                }
            }
        }
        if matches!(p.proc_status, ProcStat::C | ProcStat::EC | ProcStat::EO) {
            self.recall_synch(pat_num)?;
        }
        if tx.status == ProcStat::C {
            // Procedures.LogProcComplCreate with the selected teeth.
            let mut text = format!("{}, ", code.proc_code);
            let teeth = tx.teeth.join(", ");
            if !teeth.trim().is_empty() {
                text += &format!("Teeth: {teeth}, ");
            }
            text += &format!("Fee: {:.2}, {}", p.proc_fee, code.descript);
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::ProcComplCreate, pat_num, &text, 0)?;
        }
        Ok(vec![p.proc_num])
    }

    /// ChartModules.AddProcHelper.
    fn add_proc_helper(&mut self, pat_num: i64, p: &mut Procedure, code: &ProcedureCode, tx: &EnterTx) -> Result<()> {
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let status = tx.status;
        p.pat_num = pat_num;
        if status != ProcStat::EO {
            p.proc_date = p.date_tp;
        }
        p.priority = tx.priority;
        p.dx = tx.dx;
        p.prognosis = tx.prognosis;
        p.prov_num = code.prov_num_default;
        p.clinic_num = pat.clinic_num;
        if p.prov_num == 0 {
            let mut prov_pri = pat.pri_prov;
            let mut prov_sec = pat.sec_prov;
            let today = self.today();
            let appts = self.db.select::<Appointment>("WHERE PatNum = ? ORDER BY AptDateTime", (pat_num,))?;
            if let Some(a) = appts.iter().find(|a| a.apt_date_time.date() == today && a.apt_status != ApptStatus::Planned) {
                prov_pri = a.prov_num;
                prov_sec = a.prov_hyg;
            }
            if self.db.select_one::<Provider>(prov_pri)?.is_none_or(|x| x.is_hidden) {
                prov_pri = self.default_provider()?;
            }
            let sec_ok = prov_sec != 0 && self.db.select_one::<Provider>(prov_sec)?.is_some_and(|x| !x.is_hidden);
            p.prov_num = if code.is_hygiene && sec_ok { prov_sec } else { prov_pri };
        }
        // Procedure.Note is not a column: it becomes the first procnote row.
        let mut note = String::new();
        if matches!(status, ProcStat::C | ProcStat::TP) {
            let notes = self.db.select::<ProcCodeNote>("WHERE ProvNum = ? AND CodeNum = ?", (p.prov_num, p.code_num))?;
            let default = notes.iter().find(|n| n.proc_status == status).map(|n| n.note.clone()).unwrap_or_else(|| if status == ProcStat::TP { code.default_tp_note.clone() } else { code.default_note.clone() });
            if !note.is_empty() && !default.is_empty() {
                note += "\r\n";
            }
            note += &default;
            if self.db.pref("ProcPromptForAutoNote")?.as_deref() != Some("1") {
                note = remove_auto_notes(&note);
            }
        }
        let data = self.ins_data(pat_num)?;
        if matches!(status, ProcStat::R | ProcStat::EO | ProcStat::EC) {
            p.proc_fee = 0.0;
        } else {
            p.medical_code = code.medical_code.clone();
            p.proc_fee = self.proc_fee(&data, &pat, p)?;
        }
        if status == ProcStat::C {
            self.require_dated(EnumPermType::ProcComplCreate, p.proc_date, p.code_num, p.proc_fee)?;
        }
        p.proc_status = status;
        p.base_units = code.base_units;
        p.site_num = pat.site_num;
        p.rev_code = code.revenue_code_default.clone();
        // Procedures.SetDiagnosticCodesToDefault.
        if code.diagnostic_codes.is_empty() {
            p.diagnostic_code = self.db.pref("ICD9DefaultForNewProcs")?.unwrap_or_default();
        } else {
            let list: Vec<&str> = code.diagnostic_codes.split(',').collect();
            p.diagnostic_code = list[0].to_string();
            p.diagnostic_code2 = list.get(1).map_or(String::new(), |x| x.to_string());
            p.diagnostic_code3 = list.get(2).map_or(String::new(), |x| x.to_string());
            p.diagnostic_code4 = list.get(3).map_or(String::new(), |x| x.to_string());
        }
        p.place_service = match self.db.select_one::<Clinic>(p.clinic_num)? {
            Some(c) if p.clinic_num != 0 => c.default_place_service,
            _ => PlaceOfService(self.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.parse().ok()).unwrap_or(0)),
        };
        if self.user_is_cpoe()? {
            p.is_cpoe = true;
        }
        // Every new procedure gets the ICD version (the Procedure constructor).
        p.icd_version = self.db.pref("DxIcdVersion")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if p.unit_qty == 0 {
            p.unit_qty = 1;
        }
        let tooth_keep = p.tooth_num.clone();
        if matches!(code.treat_area, TreatmentArea::None | TreatmentArea::Mouth | TreatmentArea::Quad | TreatmentArea::Sextant | TreatmentArea::Arch | TreatmentArea::ToothRange) {
            p.tooth_num = String::new();
        }
        // Procedures.Insert.
        p.sec_user_num_entry = self.user.user_num;
        p.date_complete = if p.proc_status == ProcStat::C { self.today() } else { cd_model::table::MIN_DATE };
        p.date_entry_c = self.today();
        self.db.insert(p)?;
        if !note.is_empty() {
            let mut n = ProcNote { pat_num: p.pat_num, proc_num: p.proc_num, user_num: 0, note: note.clone(), ..Default::default() };
            self.db.insert(&mut n)?;
        }
        p.tooth_num = tooth_keep;
        if status == ProcStat::TP {
            self.attach_proc_to_tps(p, tx.priority)?;
        }
        if matches!(p.proc_status, ProcStat::C | ProcStat::EC | ProcStat::EO) && code.paint_type == ToothPaintingType::Extraction {
            self.db.execute("DELETE FROM toothinitial WHERE PatNum = ? AND ToothNum = ? AND InitialType = ?", (pat_num, p.tooth_num.clone(), ToothInitialType::Missing.0))?;
            self.db.insert(&mut ToothInitial { pat_num, tooth_num: p.tooth_num.clone(), initial_type: ToothInitialType::Missing, ..Default::default() })?;
        }
        // The loop list: the claim history of the treatment-planned procedures before this one.
        let today = self.today();
        let tp_cps = self.db.select::<ClaimProc>("WHERE PatNum = ? AND Status IN (?, ?)", (pat_num, ClaimProcStatus::Estimate.0, ClaimProcStatus::CapEstimate.0))?;
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != ? ORDER BY ProcDate", (pat_num, ProcStat::D.0))?;
        let mut looped: Vec<ClaimProcHist> = vec![];
        for x in procs.iter().filter(|x| x.proc_status == ProcStat::TP) {
            if x.proc_num == p.proc_num {
                break;
            }
            looped.extend(hist_for_proc(&tp_cps, x, x.code_num, &data, today));
        }
        let hist = self.hist_list(&data, pat_num, today, -1)?;
        let mut cps = vec![];
        let saved = self.db.select_one::<Procedure>(p.proc_num)?.unwrap_or_else(|| p.clone());
        self.compute_estimates(&saved, &mut cps, true, &data, Some(History { hist: &hist, looped: &looped }), true)?;
        if let Some(now) = self.db.select_one::<Procedure>(p.proc_num)? {
            let tooth = p.tooth_num.clone();
            *p = now;
            if p.tooth_num.is_empty() {
                p.tooth_num = tooth;
            }
        }
        Ok(())
    }

    /// Providers.GetDefaultProvider: the practice default, else the first visible.
    fn default_provider(&mut self) -> Result<i64> {
        let n: i64 = self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if n != 0 {
            return Ok(n);
        }
        Ok(self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?.first().map_or(0, |p| p.prov_num))
    }

    /// Userods.IsUserCpoe.
    pub(crate) fn user_is_cpoe(&mut self) -> Result<bool> {
        if self.user.prov_num == 0 {
            return Ok(false);
        }
        let Some(prov) = self.db.select_one::<Provider>(self.user.prov_num)? else { return Ok(false) };
        Ok(!self.db.select::<EhrProvKey>("WHERE LName = ? AND FName = ?", (prov.l_name, prov.f_name))?.is_empty())
    }

    /// ChartModules.AttachProcToTPs, from the Enter Treatment panel (no plan selected): the active plan, made if missing.
    fn attach_proc_to_tps(&mut self, p: &mut Procedure, priority: i64) -> Result<()> {
        let plans = self.db.select::<TreatPlan>("WHERE PatNum = ? AND TPStatus IN (?, ?) ORDER BY TPStatus, DateTP", (p.pat_num, TreatPlanStatus::Active.0, TreatPlanStatus::Inactive.0))?;
        let tp_num = match plans.iter().find(|t| t.tp_status == TreatPlanStatus::Active) {
            Some(t) => t.treat_plan_num,
            None => {
                let mut t = TreatPlan {
                    heading: "Active Treatment Plan".into(),
                    note: self.db.pref("TreatmentPlanNote")?.unwrap_or_default(),
                    tp_status: TreatPlanStatus::Active,
                    pat_num: p.pat_num,
                    tp_type: TreatPlanType::Insurance,
                    sec_user_num_entry: self.user.user_num,
                    ..Default::default()
                };
                self.db.insert(&mut t)?;
                t.treat_plan_num
            }
        };
        let mut a = TreatPlanAttach { treat_plan_num: tp_num, proc_num: p.proc_num, priority, ..Default::default() };
        self.db.insert(&mut a)?;
        Ok(())
    }
}

/// Removes [[auto note]] prompts (Regex \[\[.+?\]\]).
fn remove_auto_notes(note: &str) -> String {
    let mut out = String::new();
    let mut rest = note;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        // .+? needs at least one character before the closing brackets.
        match after.char_indices().skip(1).find(|(i, _)| after[*i..].starts_with("]]")) {
            Some((end, _)) => {
                out += &rest[..start];
                rest = &after[end + 2..];
            }
            None => break,
        }
    }
    out += rest;
    out
}

/// Tooth.GetQuadsForTeeth.
fn quads_for_teeth(teeth: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in teeth {
        let n = tooth_to_int(t);
        let q = match n {
            1..=8 => "UR",
            9..=16 => "UL",
            17..=24 => "LL",
            25..=32 => "LR",
            _ => continue,
        };
        if !out.iter().any(|x| x == q) {
            out.push(q.to_string());
        }
    }
    out
}

/// Tooth.GetArchesForTeeth.
fn arches_for_teeth(teeth: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in teeth {
        let n = tooth_to_int(t);
        let a = if (1..=16).contains(&n) { "U" } else if (17..=32).contains(&n) { "L" } else { continue };
        if !out.iter().any(|x| x == a) {
            out.push(a.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surfaces_and_notes() {
        assert_eq!(surf_to_db("dom", "3"), "MOD");
        assert_eq!(surf_to_db("MIDF", "8"), "MIDF");
        assert_eq!(surf_to_db("MOB", "8"), "M");
        assert_eq!(remove_auto_notes("Pre [[Anesthetic]] post"), "Pre  post");
        assert_eq!(remove_auto_notes("no prompts"), "no prompts");
        assert_eq!(tooth_to_int("A"), 4);
        assert_eq!(tooth_to_int("K"), 20);
    }
}

/// The surface buttons of the Enter Treatment panel: M, O/I, D, V, B/F, L.
pub const SURF_BUTTONS: [&str; 6] = ["M", "O/I", "D", "V", "B/F", "L"];

/// UpdateSurf: the surfaces box from the buttons pressed, read for the first selected tooth.
pub fn surf_from_buttons(pressed: [bool; 6], teeth: &[String]) -> String {
    let Some(first) = teeth.first() else { return String::new() };
    let ant = is_anterior(first);
    let mut s = String::new();
    if pressed[0] {
        s += "M";
    }
    if pressed[1] {
        s += if ant { "I" } else { "O" };
    }
    if pressed[2] {
        s += "D";
    }
    if pressed[3] {
        s += "V";
    }
    if pressed[4] {
        s += if ant { "F" } else { "B" };
    }
    if pressed[5] {
        s += "L";
    }
    s
}

fn is_primary(t: &str) -> bool {
    let b = t.as_bytes();
    (b.len() == 1 && (b'A'..=b'T').contains(&b[0])) || (b.len() == 2 && (b'A'..=b'T').contains(&b[0]) && b[1] == b'S')
}

fn is_maxillary(t: &str) -> bool {
    is_valid_tooth(t) && (1..=16).contains(&tooth_to_int(t))
}

fn is_premolar(t: &str) -> bool {
    is_valid_tooth(t) && matches!(tooth_to_int(t), 4 | 5 | 12 | 13 | 20 | 21 | 28 | 29)
}

fn is_molar(t: &str) -> bool {
    if !is_valid_tooth(t) {
        return false;
    }
    let n = tooth_to_int(t);
    if is_primary(t) {
        return n <= 5 || n >= 28 || (12..=21).contains(&n);
    }
    (1..=3).contains(&n) || (14..=19).contains(&n) || (30..=32).contains(&n)
}

/// Tooth.SurfTidyForClaims (US): like the display tidy, but O, I, B and F need a known tooth.
fn surf_for_claims(surf: &str, tooth: &str) -> String {
    let s: Vec<String> = surf.chars().map(|c| c.to_uppercase().to_string()).collect();
    let has = |x: &str| s.iter().any(|c| c == x);
    let mut out = String::new();
    if has("M") {
        out += "M";
    }
    if is_posterior(tooth) && has("O") {
        out += "O";
    }
    if is_anterior(tooth) && has("I") {
        out += "I";
    }
    if has("D") {
        out += "D";
    }
    if is_posterior(tooth) && has("B") {
        out += "B";
    }
    if is_anterior(tooth) && has("F") {
        out += "F";
    }
    if has("V") {
        out += "V";
    }
    if has("L") {
        out += "L";
    }
    out
}

impl Session {
    /// AutoCodeItems.GetRecommendedCodeNum: the code the office's auto codes suggest for this procedure.
    pub fn recommended_code_num(&mut self, p: &Procedure, code: &ProcedureCode, is_mandibular: bool, attached_to_claim: bool) -> Result<i64> {
        self.recommended_code_num_as(p, code, is_mandibular, attached_to_claim, false)
    }

    /// As `recommended_code_num`, for a procedure charted as an additional one (procedure buttons, teeth after the first).
    pub fn recommended_code_num_as(&mut self, p: &Procedure, code: &ProcedureCode, is_mandibular: bool, attached_to_claim: bool, is_additional: bool) -> Result<i64> {
        if matches!(code.treat_area, TreatmentArea::Mouth | TreatmentArea::None | TreatmentArea::Quad | TreatmentArea::Sextant) || attached_to_claim {
            return Ok(p.code_num);
        }
        let (tooth, surf) = match code.treat_area {
            TreatmentArea::Arch => {
                if p.surf.is_empty() {
                    return Ok(p.code_num);
                }
                (if p.surf == "U" { "1" } else { "32" }.to_string(), String::new())
            }
            TreatmentArea::ToothRange => {
                if p.tooth_range.is_empty() {
                    return Ok(p.code_num);
                }
                (if is_mandibular { "32" } else { "1" }.to_string(), String::new())
            }
            _ => (p.tooth_num.clone(), surf_for_claims(&p.surf, &p.tooth_num)),
        };
        self.verify_auto_code(code.code_num, &tooth, &surf, is_additional, p.pat_num)
    }

    /// Procedures.WillBeMissing: missing already, or an extraction charted.
    pub(crate) fn will_be_missing(&mut self, tooth: &str, pat_num: i64) -> Result<bool> {
        let missing = self.db.rows("SELECT COUNT(*) FROM toothinitial WHERE ToothNum = ? AND PatNum = ? AND InitialType = 0", (tooth.to_string(), pat_num))?;
        if missing.first().map_or(0, |r| r[0].as_i64()) != 0 {
            return Ok(true);
        }
        let ext = self.db.rows(
            "SELECT COUNT(*) FROM procedurelog,procedurecode WHERE procedurelog.CodeNum = procedurecode.CodeNum AND procedurelog.ToothNum = ? AND procedurelog.PatNum = ? AND procedurelog.ProcStatus <> 6 AND procedurelog.ProcStatus <> 8 AND procedurecode.PaintType = 1",
            (tooth.to_string(), pat_num),
        )?;
        Ok(ext.first().map_or(0, |r| r[0].as_i64()) != 0)
    }

    /// The first of an auto code's items whose conditions all hold.
    pub(crate) fn auto_code_match(&mut self, auto_code_num: i64, tooth: &str, surf: &str, is_additional: bool, will_be_missing: bool, age: i32) -> Result<Option<i64>> {
        let items = self.db.select::<AutoCodeItem>("WHERE AutoCodeNum = ? ORDER BY AutoCodeItemNum", (auto_code_num,))?;
        for it in items {
            let conds = self.db.select::<AutoCodeCond>("WHERE AutoCodeItemNum = ? ORDER BY AutoCodeCondNum", (it.auto_code_item_num,))?;
            let met = conds.iter().all(|c| match c.cond {
                AutoCondition::Anterior => is_anterior(tooth),
                AutoCondition::Posterior => is_posterior(tooth),
                AutoCondition::Premolar => is_premolar(tooth),
                AutoCondition::Molar => is_molar(tooth),
                AutoCondition::One_Surf => surf.len() == 1,
                AutoCondition::Two_Surf => surf.len() == 2,
                AutoCondition::Three_Surf => surf.len() == 3,
                AutoCondition::Four_Surf => surf.len() == 4,
                AutoCondition::Five_Surf => surf.len() == 5,
                AutoCondition::First => !is_additional,
                AutoCondition::EachAdditional => is_additional,
                AutoCondition::Maxillary => is_maxillary(tooth),
                AutoCondition::Mandibular => !is_maxillary(tooth),
                AutoCondition::Primary => is_primary(tooth),
                AutoCondition::Permanent => !is_primary(tooth),
                AutoCondition::Pontic => will_be_missing,
                AutoCondition::Retainer => !will_be_missing,
                AutoCondition::AgeOver18 => age > 18,
                _ => false,
            });
            if met {
                return Ok(Some(it.code_num));
            }
        }
        Ok(None)
    }

    /// AutoCodeItems.GetCodeNum: the matching item's code, else the first item's (0 with none).
    pub(crate) fn auto_code_num_for(&mut self, auto_code_num: i64, tooth: &str, surf: &str, is_additional: bool, pat_num: i64, will_be_missing: bool) -> Result<i64> {
        let first = self.db.select::<AutoCodeItem>("WHERE AutoCodeNum = ? ORDER BY AutoCodeItemNum LIMIT 1", (auto_code_num,))?;
        let Some(first) = first.first() else { return Ok(0) };
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let age = crate::ins_hist::age(pat.birthdate, self.today());
        Ok(self.auto_code_match(auto_code_num, tooth, surf, is_additional, will_be_missing, age)?.unwrap_or(first.code_num))
    }

    /// AutoCodeItems.VerifyCode.
    fn verify_auto_code(&mut self, code_num: i64, tooth: &str, surf: &str, is_additional: bool, pat_num: i64) -> Result<i64> {
        let Some(item) = self.db.select::<AutoCodeItem>("WHERE CodeNum = ? ORDER BY AutoCodeItemNum LIMIT 1", (code_num,))?.pop() else { return Ok(code_num) };
        let Some(auto) = self.db.select_one::<AutoCode>(item.auto_code_num)? else { return Ok(code_num) };
        if auto.less_intrusive {
            return Ok(code_num);
        }
        let will_be_missing = self.will_be_missing(tooth, pat_num)?;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let age = crate::ins_hist::age(pat.birthdate, self.today());
        if let Some(n) = self.auto_code_match(item.auto_code_num, tooth, surf, is_additional, will_be_missing, age)? {
            return Ok(n);
        }
        Ok(code_num)
    }
}


/// Tooth.GetQuadsForTeeth and GetArchesForTeeth, for the procedure buttons.
pub(crate) fn quads_of(teeth: &[String]) -> Vec<String> {
    quads_for_teeth(teeth)
}
pub(crate) fn arches_of(teeth: &[String]) -> Vec<String> {
    arches_for_teeth(teeth)
}
pub(crate) fn maxillary(t: &str) -> bool {
    is_maxillary(t)
}
pub(crate) fn claim_surf(surf: &str, tooth: &str) -> String {
    surf_for_claims(surf, tooth)
}
