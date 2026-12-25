//! Prescriptions: the Chart's Rx button (FormRxSelect: the prescription list with its filters, Blank, the drug
//! alerts) and the Rx window (FormRxEdit: new or existing, provider, procedure when required, pharmacy, send status,
//! Save, Delete), with 24.3's medication order and audit entries. Printing needs sheets and is not built.
use crate::format::{parse_short_date, short_date_raw};
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// The Rx list.
#[derive(Clone, Debug, Default)]
pub struct RxSelect {
    pub defs: Vec<RxDef>,
    pub drug: String,
    pub disp: String,
    pub controlled_only: bool,
}

impl RxSelect {
    /// FillGrid: Drug, Controlled, Sig, Disp, Refills, Notes; each word typed must be in the drug (or disp).
    pub fn rows(&self) -> Vec<(i64, Vec<String>)> {
        let has_all = |text: &str, field: &str| text.is_empty() || text.split(' ').all(|t| field.to_lowercase().contains(&t.to_lowercase()));
        self.defs
            .iter()
            .filter(|d| has_all(&self.drug, &d.drug) && has_all(&self.disp, &d.disp) && (!self.controlled_only || d.is_controlled))
            .map(|d| (d.rx_def_num, vec![d.drug.clone(), if d.is_controlled { "X".into() } else { String::new() }, d.sig.clone(), d.disp.clone(), d.refills.clone(), d.notes.clone()]))
            .collect()
    }
}

/// The Rx window.
#[derive(Clone, Debug, Default)]
pub struct RxEdit {
    pub rx: RxPat,
    pub old: RxPat,
    pub is_new: bool,
    /// The prescription it came from (for the medication order after a new one is saved), and its RxCui.
    pub from_def: Option<i64>,
    pub rx_cui: i64,
    pub date: String,
    pub days_of_supply: String,
    pub can_edit: bool,
    pub has_sheet: bool,
    /// Sheets.GetRx: the prescription's saved sheet (the first found), for View.
    pub sheet_num: i64,
    pub provs: Vec<(i64, String)>,
    pub prov_num: i64,
    pub has_proc: bool,
    /// The procedures offered (none first): (ProcNum, text).
    pub procs: Vec<(i64, String)>,
    pub pharmacy: String,
    /// The window was opened for a new prescription (RxPat.IsNew, which stays true after it is first saved).
    pub opened_new: bool,
}

pub const SEND_STATUSES: [&str; 8] = ["Unsent", "InElectQueue", "SentElect", "Printed", "Faxed", "CalledIn", "GaveScript", "Pending"];

impl Session {
    /// The Rx button: RxCreate permission, then the list (drugs in order).
    pub fn rx_select_open(&mut self) -> Result<RxSelect> {
        self.require(EnumPermType::RxCreate)?;
        if self.db.pref("ShowFeatureEhr")?.as_deref() == Some("1") {
            return fail("Prescriptions with the EHR features turned on (CPOE and RxNorm checks) are not built yet in this program.");
        }
        Ok(RxSelect { defs: self.db.select::<RxDef>("ORDER BY Drug", ())?, ..Default::default() })
    }

    /// RxAlertL.DisplayAlerts: the messages to confirm (each OK/Cancel) before using the prescription.
    pub fn rx_alerts(&mut self, pat_num: i64, rx_def_num: i64) -> Result<Vec<String>> {
        let alerts = self.db.select::<RxAlert>("WHERE RxDefNum = ?", (rx_def_num,))?;
        let diseases = self.db.select::<Disease>("WHERE PatNum = ?", (pat_num,))?;
        let allergies = self.db.select::<Allergy>("WHERE PatNum = ?", (pat_num,))?;
        let meds = self.db.select::<MedicationPat>("WHERE PatNum = ? AND (DateStop < '1880-01-01' OR DateStop >= CURDATE())", (pat_num,))?;
        let high_only = self.db.pref("EhrRxAlertHighSeverity")?.as_deref() == Some("1");
        let (mut dis, mut all, mut med, mut custom) = (vec![], vec![], vec![], vec![]);
        for a in &alerts {
            for d in &diseases {
                if a.disease_def_num == d.disease_def_num && d.prob_status.0 == 0 {
                    if a.notification_msg.is_empty() {
                        dis.push(self.db.select_one::<DiseaseDef>(d.disease_def_num)?.map(|x| x.disease_name).unwrap_or_default());
                    } else {
                        custom.push(a.notification_msg.clone());
                    }
                }
            }
            for g in &allergies {
                if a.allergy_def_num == g.allergy_def_num && g.status_is_active {
                    if a.notification_msg.is_empty() {
                        all.push(self.db.select_one::<AllergyDef>(a.allergy_def_num)?.map(|x| x.description).unwrap_or_default());
                    } else {
                        custom.push(a.notification_msg.clone());
                    }
                }
            }
            let Some(m) = self.db.select_one::<Medication>(a.medication_num)? else { continue };
            for p in &meds {
                let hit = (p.medication_num != 0 && a.medication_num == p.medication_num) || (p.medication_num == 0 && m.rx_cui != 0 && p.rx_cui == m.rx_cui);
                if !hit || (high_only && !a.is_high_significance) {
                    continue;
                }
                if a.notification_msg.is_empty() {
                    med.push(m.med_name.clone());
                } else {
                    custom.push(a.notification_msg.clone());
                }
            }
        }
        let mut out = vec![];
        if !(dis.is_empty() && all.is_empty() && med.is_empty()) {
            let mut s = String::new();
            for (i, d) in dis.iter().enumerate() {
                if i == 0 {
                    s += "This patient has the following medical problems: ";
                }
                s += d;
                s += if i + 1 == dis.len() { ".\r\n" } else { ", " };
            }
            for (i, d) in all.iter().enumerate() {
                if i == 0 && !dis.is_empty() {
                    s += "and the following allergies: ";
                } else if i == 0 {
                    s = "This patient has the following allergies: ".into();
                }
                s += d;
                s += if i + 1 == all.len() { ".\r\n" } else { ", " };
            }
            for (i, d) in med.iter().enumerate() {
                if i == 0 && (!dis.is_empty() || !all.is_empty()) {
                    s += "and is taking the following medications: ";
                } else if i == 0 {
                    s = "This patient is taking the following medications: ".into();
                }
                s += d;
                s += if i + 1 == med.len() { ".\r\n" } else { ", " };
            }
            s += "\r\nContinue anyway?";
            out.push(s);
        }
        for c in custom {
            out.push(format!("{c}\r\nContinue anyway?"));
        }
        Ok(out)
    }

    /// RxSelected (after the alerts) or Blank: a new prescription for the patient.
    pub fn rx_new(&mut self, pat_num: i64, def: Option<i64>) -> Result<RxEdit> {
        let pat = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| crate::Error("The patient was not found.".into()))?;
        let today = self.today();
        let mut rx = RxPat { rx_date: today, pat_num, clinic_num: pat.clinic_num, send_status: RxSendStatus::Unsent, ..Default::default() };
        let mut cui = 0;
        if let Some(n) = def {
            let Some(d) = self.db.select_one::<RxDef>(n)? else { return fail("The prescription was deleted by another user.") };
            rx.drug = d.drug;
            rx.is_controlled = d.is_controlled;
            if self.db.pref("RxHasProc")?.as_deref() == Some("1") {
                rx.is_proc_required = d.is_proc_required;
            }
            rx.sig = d.sig;
            rx.disp = d.disp;
            rx.refills = d.refills;
            rx.patient_instruction = d.patient_instruction;
            cui = d.rx_cui;
        }
        let mut e = self.rx_load(rx, true, &pat)?;
        e.from_def = def;
        e.rx_cui = cui;
        Ok(e)
    }

    /// Double-click on a prescription in the progress notes.
    pub fn rx_open(&mut self, rx_num: i64) -> Result<RxEdit> {
        let Some(rx) = self.db.select_one::<RxPat>(rx_num)? else { return fail("This prescription has been deleted by another user.") };
        if rx.rx_type.0 != 0 {
            return fail("This is an access log for a prescription drug management program and cannot be edited or deleted.");
        }
        let pat = self.db.select_one::<Patient>(rx.pat_num)?.unwrap_or_default();
        self.rx_load(rx, false, &pat)
    }

    /// FormRxEdit_Load.
    fn rx_load(&mut self, rx: RxPat, is_new: bool, pat: &Patient) -> Result<RxEdit> {
        let user_prov = if self.user.prov_num != 0 { self.db.select_one::<Provider>(self.user.prov_num)? } else { None };
        let can_edit = is_new || self.has_permission(EnumPermType::RxEdit)?;
        let sheet_num = if is_new {
            0
        } else {
            self.db
                .rows(
                    "SELECT sheet.SheetNum FROM sheet,sheetfield WHERE sheet.PatNum=? AND sheet.SheetType=? AND sheetfield.FieldType=? AND sheetfield.FieldName='RxNum' AND sheetfield.FieldValue=? AND IsDeleted=0",
                    (rx.pat_num, SheetTypeEnum::Rx.0, SheetFieldType::Parameter.0, rx.rx_num.to_string()),
                )?
                .first()
                .map_or(0, |r| r[0].as_i64())
        };
        let has_sheet = sheet_num != 0;
        let has_proc = self.db.pref("RxHasProc")?.as_deref() == Some("1");
        let mut procs = vec![];
        if has_proc {
            procs.push((0, "none".to_string()));
            let d = if rx.rx_date.year_ce().1 < 1880 { self.today() } else { rx.rx_date };
            let year_ago = d.checked_sub_months(chrono::Months::new(12)).unwrap_or(d);
            let mut list: Vec<Procedure> = self
                .db
                .select::<Procedure>("WHERE PatNum = ?", (rx.pat_num,))?
                .into_iter()
                .filter(|p| p.proc_num == rx.proc_num || (p.proc_status == ProcStat::C && p.date_complete <= d && p.date_complete >= year_ago) || p.proc_status == ProcStat::TP)
                .collect();
            list.sort_by_key(|p| (p.proc_status.name().to_string(), if p.proc_status == ProcStat::C { p.date_complete } else { p.date_tp }));
            for p in list {
                let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                let in_process = !self.db.rows("SELECT 1 FROM procmultivisit WHERE ProcNum=? AND IsInProcess=1", (p.proc_num,))?.is_empty();
                let mut t = if in_process { "InProcess".to_string() } else { p.proc_status.name().to_string() };
                t += " ";
                t += &short_date_raw(if p.proc_status == ProcStat::C { p.date_complete } else { p.date_tp });
                t += " ";
                t += &format!("{}-{}", code.proc_code, code.descript);
                procs.push((p.proc_num, t));
            }
        }
        // FillComboProvNum (no clinics): visible people.
        let mut provs: Vec<Provider> = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().filter(|p| !p.is_not_person).collect();
        if let Some(u) = &user_prov {
            if !provs.iter().any(|p| p.prov_num == u.prov_num) && !u.is_not_person {
                provs.push(u.clone());
            }
        }
        if self.db.pref("RxHideProvsWithoutDEA")?.as_deref() == Some("1") {
            let keep: Vec<i64> = self.db.select::<ProviderClinic>("WHERE ClinicNum IN (0, ?) AND DEANum != ''", (rx.clinic_num,))?.into_iter().map(|c| c.prov_num).collect();
            provs.retain(|p| keep.contains(&p.prov_num));
            if rx.prov_num != 0 && !provs.iter().any(|p| p.prov_num == rx.prov_num) {
                if let Some(p) = self.db.select_one::<Provider>(rx.prov_num)?.filter(|p| !p.is_not_person) {
                    provs.push(p);
                }
            }
        }
        if provs.is_empty() {
            return fail("No providers available from clinic with a DEA#");
        }
        let prov_num = if rx.prov_num == 0 {
            if let Some(u) = user_prov.as_ref().filter(|u| provs.iter().any(|p| p.prov_num == u.prov_num)) {
                u.prov_num
            } else if provs.iter().any(|p| p.prov_num == pat.pri_prov) {
                pat.pri_prov
            } else if provs.len() == 1 {
                provs[0].prov_num
            } else {
                0
            }
        } else {
            rx.prov_num
        };
        let pharmacy = self.db.select_one::<Pharmacy>(rx.pharmacy_num)?.map(|p| p.store_name).unwrap_or_default();
        Ok(RxEdit {
            old: rx.clone(),
            date: short_date_raw(rx.rx_date),
            days_of_supply: if has_proc && rx.days_of_supply != 0.0 { format!("{}", rx.days_of_supply) } else { String::new() },
            rx,
            opened_new: is_new,
            is_new,
            from_def: None,
            rx_cui: 0,
            can_edit,
            has_sheet,
            sheet_num,
            provs: provs.into_iter().map(|p| (p.prov_num, p.abbr)).collect(),
            prov_num,
            has_proc,
            procs,
            pharmacy,
        })
    }

    /// The pharmacies for the pick window, by store name.
    pub fn rx_pharmacies(&mut self) -> Result<Vec<Pharmacy>> {
        Ok(self.db.select::<Pharmacy>("ORDER BY StoreName", ())?)
    }

    /// Save and Print of a prescription opened as new: the RxCreate automation with it.
    pub fn rx_created_automation(&mut self, e: &RxEdit) -> Result<()> {
        if e.opened_new {
            let obj = crate::automation::TriggerObj::Rx(vec![e.rx.clone()]);
            self.automation_trigger(EnumAutomationTrigger::RxCreate, Some(&[]), e.rx.pat_num, 0, &obj)?;
        }
        Ok(())
    }

    /// SaveRx: the checks, then the prescription saved with 24.3's audit entries; for a new one from the list, the
    /// medication order and the measure event; then the Chart's "Created prescription." entry.
    pub fn rx_save(&mut self, e: &mut RxEdit, proc_index: usize) -> Result<()> {
        let Some(date) = parse_short_date(&e.date) else { return fail("Please fix data entry errors first.") };
        let days: f64 = if e.days_of_supply.trim().is_empty() {
            0.0
        } else {
            match e.days_of_supply.trim().parse() {
                Ok(d) => d,
                Err(_) => return fail("Please fix data entry errors first."),
            }
        };
        if e.prov_num == 0 {
            return fail("Please select a provider.");
        }
        let now = self.db.now()?.date();
        if let Some(p) = self.db.select_one::<Provider>(e.prov_num)? {
            if p.date_term.year_ce().1 > 1880 && p.date_term < now {
                return fail("The provider selected has a Term Date prior to today. Please select another provider.");
            }
        }
        e.rx.prov_num = e.prov_num;
        e.rx.rx_date = date;
        if e.has_proc {
            e.rx.proc_num = e.procs.get(proc_index).map_or(0, |p| p.0);
            e.rx.days_of_supply = days;
        }
        let user = self.user.clone();
        if e.is_new {
            self.db.insert(&mut e.rx)?;
            let r = &e.rx;
            let text = format!("CREATED({},{},ProvNum:{},Disp:{},Refills:{})", short_date_raw(r.rx_date), r.drug, r.prov_num, r.disp, r.refills);
            security_log::write(&mut self.db, &user, EnumPermType::RxCreate, r.pat_num, &text, r.rx_num)?;
        } else if self.db.update(&e.rx, &e.old)? {
            let (o, r) = (&e.old, &e.rx);
            let text = format!(
                "FROM({},{},{},{},{})\r\nTO({},{},{},{},{})",
                short_date_raw(o.rx_date),
                o.drug,
                o.prov_num,
                o.disp,
                o.refills,
                short_date_raw(r.rx_date),
                r.drug,
                r.prov_num,
                r.disp,
                r.refills
            );
            security_log::write_full(&mut self.db, &user, EnumPermType::RxEdit, r.pat_num, &text, r.rx_num, o.date_t_stamp)?;
            if r.send_status != o.send_status {
                let text = format!("Send Status of Rx {} changed from {} to {}", r.drug, o.send_status.name(), r.send_status.name());
                security_log::write_full(&mut self.db, &user, EnumPermType::RxEdit, r.pat_num, &text, r.rx_num, o.date_t_stamp)?;
            }
        }
        if e.rx.pharmacy_num != 0
            && self.db.select_one::<Pharmacy>(e.rx.pharmacy_num)?.is_some()
            && self.db.select::<PharmClinic>("WHERE PharmacyNum = ? AND ClinicNum = ?", (e.rx.pharmacy_num, e.rx.clinic_num))?.is_empty()
        {
            let mut pc = PharmClinic { pharmacy_num: e.rx.pharmacy_num, clinic_num: e.rx.clinic_num, ..Default::default() };
            self.db.insert(&mut pc)?;
        }
        if e.is_new {
            if e.from_def.is_some() {
                self.rx_med_order(&mut e.rx, e.rx_cui)?;
            }
            security_log::write(&mut self.db, &user, EnumPermType::RxCreate, e.rx.pat_num, "Created prescription.", 0)?;
        }
        e.is_new = false;
        Ok(())
    }

    /// MedicationPats.InsertOrUpdateMedOrderForRx for a prescription made here, and its CPOE measure event.
    fn rx_med_order(&mut self, rx: &mut RxPat, cui: i64) -> Result<()> {
        let mut m = MedicationPat { date_start: rx.rx_date, med_descript: rx.drug.clone(), rx_cui: cui, erx_guid: rx.erx_guid.clone(), pat_note: rx.sig.clone(), pat_num: rx.pat_num, ..Default::default() };
        let days: i64 = self.db.pref("MedDefaultStopDays")?.and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        if days != 0 {
            m.date_stop = rx.rx_date + chrono::Duration::days(days);
        }
        if cui != 0 {
            if let Some(med) = self.db.select::<Medication>("WHERE RxCui = ?", (cui,))?.first() {
                m.medication_num = med.medication_num;
            }
        }
        if self.user.prov_num != 0 {
            m.prov_num = rx.prov_num;
            m.is_cpoe = true;
        }
        self.db.insert(&mut m)?;
        if rx.erx_guid.trim().is_empty() {
            let old_rx = rx.clone();
            rx.erx_guid = format!("Unsent{}", m.medication_pat_num as i32);
            self.db.update(&*rx, &old_rx)?;
            let old_m = m.clone();
            m.erx_guid = rx.erx_guid.clone();
            self.db.update(&m, &old_m)?;
        }
        let now = self.db.now()?;
        let mut ev = EhrMeasureEvent { date_t_event: now, event_type: EhrMeasureEventType::CPOE_MedOrdered, pat_num: rx.pat_num, f_key: m.medication_pat_num, ..Default::default() };
        self.db.insert(&mut ev)?;
        Ok(())
    }

    /// Delete after "Delete Prescription?".
    pub fn rx_delete(&mut self, e: &RxEdit) -> Result<()> {
        let o = &e.old;
        let text = format!("FROM({},{},{},{},{})\r\nTO('deleted')", short_date_raw(o.rx_date), o.drug, o.prov_num, o.disp, o.refills);
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, EnumPermType::RxEdit, o.pat_num, &text, o.rx_num, o.date_t_stamp)?;
        // RxPatCrud.ClearFkey: the audit entries keep their text but no longer point at the prescription.
        self.db.execute("UPDATE securitylog SET FKey=0 WHERE FKey=? AND PermType IN (9,76)", (o.rx_num,))?;
        self.db.execute("DELETE FROM rxpat WHERE RxNum = ?", (o.rx_num,))?;
        Ok(())
    }
}

use chrono::Datelike;

/// Setup > Prescriptions (FormRxSetup): the templates and the "procedure required" box.
#[derive(Clone, Debug, Default)]
pub struct RxSetup {
    pub defs: Vec<RxDef>,
    pub has_proc: bool,
}

impl RxSetup {
    /// Drug, Controlled, Sig, Disp, Refills, Notes.
    pub fn rows(&self) -> Vec<(i64, Vec<String>)> {
        self.defs.iter().map(|d| (d.rx_def_num, vec![d.drug.clone(), if d.is_controlled { "X".into() } else { String::new() }, d.sig.clone(), d.disp.clone(), d.refills.clone(), d.notes.clone()])).collect()
    }
}

/// A template being edited (FormRxDefEdit), with its alerts.
#[derive(Clone, Debug, Default)]
pub struct RxDefEdit {
    pub def: RxDef,
    pub is_new: bool,
    pub has_proc: bool,
    /// (alert, the problem, allergy or medication's name).
    pub alerts: Vec<(RxAlert, String)>,
    pub rx_norm: String,
}

impl Session {
    pub fn rx_setup_open(&mut self) -> Result<RxSetup> {
        self.require(EnumPermType::Setup)?;
        Ok(RxSetup { defs: self.db.select::<RxDef>("ORDER BY Drug", ())?, has_proc: self.db.pref("RxHasProc")?.as_deref() == Some("1") })
    }

    pub fn rx_setup_refresh(&mut self, v: &mut RxSetup) -> Result<()> {
        v.defs = self.db.select::<RxDef>("ORDER BY Drug", ())?;
        Ok(())
    }

    /// The "Procedure code required on some prescriptions" box.
    pub fn rx_setup_set_has_proc(&mut self, v: &mut RxSetup, on: bool) -> Result<()> {
        if (self.db.pref("RxHasProc")?.as_deref() == Some("1")) != on {
            self.db.execute(&format!("UPDATE preference SET ValueString='{}' WHERE PrefName='RxHasProc'", if on { 1 } else { 0 }), ())?;
            let mut sig = Signalod { i_type: InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        v.has_proc = on;
        Ok(())
    }

    fn rx_def_alerts(&mut self, num: i64) -> Result<Vec<(RxAlert, String)>> {
        let mut out = vec![];
        for a in self.db.select::<RxAlert>("WHERE RxDefNum = ?", (num,))? {
            let name = if a.disease_def_num > 0 {
                self.db.select_one::<DiseaseDef>(a.disease_def_num)?.map(|d| d.disease_name)
            } else if a.allergy_def_num > 0 {
                self.db.select_one::<AllergyDef>(a.allergy_def_num)?.map(|d| d.description)
            } else if a.medication_num > 0 {
                self.db.select_one::<Medication>(a.medication_num)?.map(|m| m.med_name)
            } else {
                None
            };
            if let Some(n) = name {
                out.push((a, n));
            }
        }
        Ok(out)
    }

    /// Double-click (existing), Add (a blank template saved at once) or Add Copy (a copy of the one selected).
    pub fn rx_def_open(&mut self, num: Option<i64>, copy_of: Option<i64>) -> Result<RxDefEdit> {
        let (def, is_new) = match (num, copy_of) {
            (Some(n), _) => (self.db.select_one::<RxDef>(n)?.ok_or_else(|| crate::Error("The prescription was deleted.".into()))?, false),
            (None, Some(c)) => {
                let mut d = self.db.select_one::<RxDef>(c)?.ok_or_else(|| crate::Error("The prescription was deleted.".into()))?;
                d.rx_def_num = 0;
                self.db.insert(&mut d)?;
                (d, true)
            }
            (None, None) => {
                let mut d = RxDef::default();
                self.db.insert(&mut d)?;
                (d, true)
            }
        };
        let has_proc = self.db.pref("RxHasProc")?.as_deref() == Some("1");
        let alerts = self.rx_def_alerts(def.rx_def_num)?;
        let rx_norm = if def.rx_cui == 0 {
            String::new()
        } else {
            let desc = self.db.rows("SELECT Description FROM rxnorm WHERE RxCui=? LIMIT 1", (def.rx_cui.to_string(),))?.first().map(|r| r[0].as_str()).unwrap_or_default();
            format!("{} - {desc}", def.rx_cui)
        };
        Ok(RxDefEdit { def, is_new, has_proc, alerts, rx_norm })
    }

    /// The problems, allergies and medications to pick an alert from (visible ones, by name).
    pub fn rx_alert_choices(&mut self) -> Result<(Vec<(i64, String)>, Vec<(i64, String)>, Vec<(i64, String)>)> {
        let d = self.db.select::<DiseaseDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|x| (x.disease_def_num, x.disease_name)).collect();
        let a = self.db.select::<AllergyDef>("WHERE IsHidden = 0 ORDER BY Description", ())?.into_iter().map(|x| (x.allergy_def_num, x.description)).collect();
        let m = self.db.select::<Medication>("ORDER BY MedName", ())?.into_iter().map(|x| (x.medication_num, x.med_name)).collect();
        Ok((d, a, m))
    }

    /// Add Problem / Add Allergy / Add Medication: kind 0, 1, 2.
    pub fn rx_alert_add(&mut self, e: &mut RxDefEdit, kind: u8, num: i64) -> Result<()> {
        let mut a = RxAlert { rx_def_num: e.def.rx_def_num, ..Default::default() };
        match kind {
            0 => a.disease_def_num = num,
            1 => a.allergy_def_num = num,
            _ => a.medication_num = num,
        }
        self.db.insert(&mut a)?;
        e.alerts = self.rx_def_alerts(e.def.rx_def_num)?;
        Ok(())
    }

    /// The alert window's Save (message and high significance) or Delete.
    pub fn rx_alert_save(&mut self, e: &mut RxDefEdit, alert: &RxAlert, delete: bool) -> Result<()> {
        if delete {
            self.db.execute("DELETE FROM rxalert WHERE RxAlertNum = ?", (alert.rx_alert_num,))?;
        } else if let Some(old) = self.db.select_one::<RxAlert>(alert.rx_alert_num)? {
            self.db.update(alert, &old)?;
        }
        e.alerts = self.rx_def_alerts(e.def.rx_def_num)?;
        Ok(())
    }

    /// Save (after the RxNorm warning, which the caller asks when the RxCui is 0).
    pub fn rx_def_save(&mut self, e: &mut RxDefEdit) -> Result<()> {
        if !e.has_proc {
            // The box is disabled; 24.3 still saves its unchecked state.
            e.def.is_proc_required = false;
        }
        let old = self.db.select_one::<RxDef>(e.def.rx_def_num)?.unwrap_or_default();
        self.db.update(&e.def, &old)?;
        e.is_new = false;
        Ok(())
    }

    /// Delete (after "Delete this prescription template?"), or Cancel on a new one: the template and its alerts.
    pub fn rx_def_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM rxalert WHERE RxDefNum = ?", (num,))?;
        self.db.execute("DELETE FROM rxdef WHERE RxDefNum = ?", (num,))?;
        Ok(())
    }

    /// RxDefs.Combine for the one kept: the others' alerts moved to it and the others deleted, with an RxMerge entry
    /// for each. Returns 24.3's mismatch warning when the kept one differs from the others (asked first, Yes/No).
    pub fn rx_combine_warning(&self, v: &RxSetup, nums: &[i64], keep: i64) -> Option<String> {
        let list: Vec<&RxDef> = v.defs.iter().filter(|d| nums.contains(&d.rx_def_num)).collect();
        let k = list.iter().find(|d| d.rx_def_num == keep)?;
        let mut w = vec![];
        if list.iter().any(|x| x.drug != k.drug && !x.drug.trim().is_empty()) {
            w.push("Prescription Drug Name");
        }
        if list.iter().any(|x| x.sig != k.sig && !x.sig.trim().is_empty()) {
            w.push("Prescription Pharmacist Directions");
        }
        if list.iter().any(|x| x.disp != k.disp && !x.disp.trim().is_empty()) {
            w.push("Prescription Amount to Dispense");
        }
        if list.iter().any(|x| x.refills != k.refills && !x.refills.trim().is_empty()) {
            w.push("Prescription Number of Refills");
        }
        if w.is_empty() {
            return None;
        }
        Some(format!("WARNING! Mismatched data has been detected between selected prescriptions:\r\n\r\n{}\r\n\r\nWould you like to continue combining prescriptions anyway?", w.join("\r\n")))
    }

    pub fn rx_combine(&mut self, v: &mut RxSetup, nums: &[i64], keep: i64) -> Result<()> {
        self.require(EnumPermType::RxMerge)?;
        let to = v.defs.iter().find(|d| d.rx_def_num == keep).map(|d| d.drug.clone()).unwrap_or_default();
        let names: Vec<String> = v.defs.iter().filter(|d| nums.contains(&d.rx_def_num) && d.rx_def_num != keep).map(|d| d.drug.clone()).collect();
        if nums.len() > 1 {
            for &n in nums {
                if n == keep {
                    continue;
                }
                self.db.execute("UPDATE rxalert SET RxDefNum=? WHERE RxDefNum=?", (keep, n))?;
                self.db.execute("DELETE FROM rxdef WHERE RxDefNum=?", (n,))?;
            }
        }
        let user = self.user.clone();
        for n in names {
            security_log::write(&mut self.db, &user, EnumPermType::RxMerge, 0, &format!("Prescription with name {n} was merged with {to}"), 0)?;
        }
        self.rx_setup_refresh(v)
    }
}
