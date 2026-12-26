//! The sheets 24.3 only prints: prescriptions (FormRxEdit's Print and Print Patient Instructions, through
//! SheetFiller.FillFieldsForRx / FillFieldsForRxInstruction) and routing slips (FormRpRouting, through
//! FillFieldsForRoutingSlip), made and filled here for the printer.
use crate::format::{name_fl, short_date_raw, short_time};
use crate::setup_sheets;
use crate::sheets_fill::{Filled, PickDef};
use crate::{fail, Result, Session};
use cd_model::*;

/// MMM dd,yyyy (en-US).
fn month_spelled(d: chrono::NaiveDate) -> String {
    d.format("%b %d,%Y").to_string()
}

impl Session {
    fn sp_pref(&mut self, name: &str) -> Result<String> {
        Ok(self.db.pref(name)?.unwrap_or_default())
    }

    fn sp_clinics_enabled(&mut self) -> Result<bool> {
        Ok(self.sp_pref("EasyNoClinics")? != "1")
    }

    /// SheetDefs.GetCustomForType ordered as the cache keeps them (Description, then key).
    fn sp_custom_defs(&mut self, t: SheetTypeEnum) -> Result<Vec<SheetDef>> {
        Ok(self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (t.0,))?)
    }

    fn sp_internal(&mut self, name: &str) -> Result<setup_sheets::Sheet> {
        let hq = self.sheets_hq()?;
        match setup_sheets::internal_sheet(name, hq) {
            Some(s) => Ok(s),
            None => fail(format!("The internal {name} sheet is missing.")),
        }
    }

    /// SheetDefs.GetSheetsDefault for the Rx type at headquarters (clinic 0): the clinic preference row, else the
    /// default preference's sheet, else the internal one.
    fn sp_rx_default(&mut self) -> Result<setup_sheets::Sheet> {
        let cp = self.db.rows("SELECT ValueString FROM clinicpref WHERE PrefName = 'SheetsDefaultRx' AND ClinicNum = 0 LIMIT 1", ())?;
        let num = match cp.first() {
            Some(r) => {
                let v: i64 = r[0].as_str().trim().parse().unwrap_or(0);
                if v == 0 {
                    return self.sp_internal("Rx");
                }
                v
            }
            None => self.sp_pref("SheetsDefaultRx")?.trim().parse().unwrap_or(0),
        };
        match self.sheet_load(num)? {
            Some(s) if num != 0 => Ok(s),
            _ => self.sp_internal("Rx"),
        }
    }

    /// SheetDefs.GetInternalOrCustom: the first custom sheet of the internal sheet's type, else the internal one.
    pub(crate) fn sp_internal_or_custom(&mut self, name: &str, t: SheetTypeEnum) -> Result<setup_sheets::Sheet> {
        if let Some(d) = self.sp_custom_defs(t)?.first() {
            if let Some(s) = self.sheet_load(d.sheet_def_num)? {
                return Ok(s);
            }
        }
        self.sp_internal(name)
    }

    /// ProviderClinics.GetOneOrDefault: the provider's row for the clinic, else the one for no clinic.
    fn sp_prov_clinic(&mut self, prov_num: i64, clinic_num: i64) -> Result<Option<ProviderClinic>> {
        let list = self.db.select::<ProviderClinic>("WHERE ProvNum = ?", (prov_num,))?;
        Ok(list.iter().find(|x| x.clinic_num == clinic_num).or_else(|| list.iter().find(|x| x.clinic_num == 0)).cloned())
    }

    /// The practice's (or with clinics, the clinic's) address, city line and phone (AddressHelper, CityStateHelper,
    /// PhoneHelper).
    fn sp_office(&mut self, clinic: Option<&Clinic>) -> Result<(String, String, String)> {
        if let (true, Some(c)) = (self.sp_clinics_enabled()?, clinic) {
            let addr = if c.address2.is_empty() { c.address.clone() } else { format!("{}\r\n{}", c.address, c.address2) };
            let mut phone = c.phone.clone();
            if phone.chars().count() == 10 {
                phone = crate::setup_provs::phone_reformat(&phone);
            }
            return Ok((addr, format!("{}, {} {}", c.city, c.state, c.zip), phone));
        }
        let (a1, a2) = (self.sp_pref("PracticeAddress")?, self.sp_pref("PracticeAddress2")?);
        let addr = if a2.is_empty() { a1 } else { format!("{a1}\r\n{a2}") };
        let city = format!("{}, {} {}", self.sp_pref("PracticeCity")?, self.sp_pref("PracticeST")?, self.sp_pref("PracticeZip")?);
        let mut phone: String = self.sp_pref("PracticePhone")?.chars().filter(|c| c.is_ascii_digit()).collect();
        if phone.chars().count() == 10 {
            phone = crate::setup_provs::phone_reformat(&phone);
        }
        Ok((addr, city, phone))
    }

    /// FormRxEdit.PrintRx's sheet: the default Rx sheet (or the patient instructions sheet), filled for the
    /// prescription, its heights grown as on screen.
    pub fn rx_sheet(&mut self, rx_num: i64, instructions: bool) -> Result<Filled> {
        let Some(rx) = self.db.select_one::<RxPat>(rx_num)? else { return fail("The prescription no longer exists.") };
        let def = if instructions { self.sp_internal_or_custom("RxInstruction", SheetTypeEnum::RxInstruction)? } else { self.sp_rx_default()? };
        let (mut f, pat) = self.sheet_new(&PickDef { sheet: def }, rx.pat_num, vec![("RxNum".into(), rx_num.to_string())], 0)?;
        let prov = self.db.select_one::<Provider>(rx.prov_num)?.unwrap_or_default();
        match f.sheet.sheet_type {
            SheetTypeEnum::Rx => self.fill_rx(&mut f, &rx, &pat, &prov)?,
            SheetTypeEnum::RxInstruction => self.fill_rx_instruction(&mut f, &rx, &pat, &prov)?,
            _ => {}
        }
        self.replace_static(&mut f, &pat)?;
        self.sheet_finish(&mut f)?;
        Ok(f)
    }

    /// SheetFiller.FillFieldsForRx.
    fn fill_rx(&mut self, f: &mut Filled, rx: &RxPat, pat: &Patient, prov: &Provider) -> Result<()> {
        let clinic = if rx.clinic_num != 0 { self.db.select_one::<Clinic>(rx.clinic_num)? } else { None };
        let clinic_num = clinic.as_ref().map_or(0, |c| c.clinic_num);
        let pc = self.sp_prov_clinic(prov.prov_num, clinic_num)?;
        let (addr, city, phone) = self.sp_office(clinic.as_ref())?;
        let formal = self.formal_name_mi(prov.prov_num)?;
        let dea = if rx.is_controlled { self.sp_dea(prov.prov_num, clinic_num)? } else { String::new() };
        let proc_code = self.sp_rx_proc_code(rx)?;
        let supply = if rx.days_of_supply <= 0.0 { String::new() } else { format!("Total Supply: {} {}", trim_num(rx.days_of_supply), if rx.days_of_supply > 1.0 { "Days" } else { "Day" }) };
        for x in f.fields.iter_mut() {
            let v = match x.field_name.as_str() {
                "prov.nameFL" => formal.clone(),
                "clinic.address" => addr.clone(),
                "clinic.cityStateZip" => city.clone(),
                "clinic.phone" => phone.clone(),
                "RxDate" => short_date_raw(rx.rx_date),
                "RxDateMonthSpelled" => month_spelled(rx.rx_date),
                "prov.dEANum" => dea.clone(),
                "pat.nameFL" => format!("{} {}  {}", pat.f_name, pat.middle_i, pat.l_name),
                "pat.Birthdate" => {
                    if chrono::Datelike::year(&pat.birthdate) < 1880 {
                        String::new()
                    } else {
                        short_date_raw(pat.birthdate)
                    }
                }
                "pat.HmPhone" => pat.hm_phone.clone(),
                "pat.address" => if pat.address2.is_empty() { pat.address.clone() } else { format!("{}\r\n{}", pat.address, pat.address2) },
                "pat.cityStateZip" => format!("{}, {} {}", pat.city, pat.state, pat.zip),
                "Drug" => rx.drug.clone(),
                "Disp" => rx.disp.clone(),
                "Sig" => rx.sig.clone(),
                "Refills" => rx.refills.clone(),
                "prov.stateRxID" => pc.as_ref().map(|p| p.state_rx_id.clone()).unwrap_or_default(),
                "prov.StateLicense" => pc.as_ref().map(|p| p.state_license.clone()).unwrap_or_default(),
                "prov.NationalProvID" => prov.national_prov_id.clone(),
                "ProcCode" => proc_code.clone(),
                "DaysOfSupply" => supply.clone(),
                _ => continue,
            };
            x.field_value = v;
        }
        Ok(())
    }

    /// ProviderClinics.GetDEANum: the clinic's, else the provider's default.
    fn sp_dea(&mut self, prov_num: i64, clinic_num: i64) -> Result<String> {
        let get = |s: &mut Session, c: i64| -> Result<String> {
            Ok(s.db.rows("SELECT DEANum FROM providerclinic WHERE ProvNum = ? AND ClinicNum = ?", (prov_num, c))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default())
        };
        let v = get(self, clinic_num)?;
        if clinic_num != 0 && v.trim().is_empty() {
            return get(self, 0);
        }
        Ok(v)
    }

    /// GetRxFieldProcCode.
    fn sp_rx_proc_code(&mut self, rx: &RxPat) -> Result<String> {
        if rx.proc_num == 0 {
            return Ok(String::new());
        }
        let Some(p) = self.db.select_one::<Procedure>(rx.proc_num)? else { return Ok(String::new()) };
        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.map(|c| c.proc_code).unwrap_or_default();
        let mut v = format!("Procedure Code: {code}");
        if !p.diagnostic_code.is_empty() {
            v += &format!("  Diagnosis: {}", p.diagnostic_code);
        }
        Ok(v)
    }

    /// SheetFiller.FillFieldsForRxInstruction.
    fn fill_rx_instruction(&mut self, f: &mut Filled, rx: &RxPat, pat: &Patient, prov: &Provider) -> Result<()> {
        let clinic = self.db.select_one::<Clinic>(pat.clinic_num)?;
        let clinic_num = clinic.as_ref().map_or(0, |c| c.clinic_num);
        let pc = self.sp_prov_clinic(prov.prov_num, clinic_num)?;
        let today = chrono::Local::now().date_naive();
        let pri = self.formal_name(pat.pri_prov)?;
        let salutation = crate::sheets_fill::salutation_of(pat);
        let practice = self.sp_pref("PracticeTitle")?;
        let (a1, a2) = (self.sp_pref("PracticeAddress")?, self.sp_pref("PracticeAddress2")?);
        let paddr = if a2.is_empty() { a1 } else { format!("{a1}\r\n{a2}") };
        let pcity2 = format!("{}, {}  {}", self.sp_pref("PracticeCity")?, self.sp_pref("PracticeST")?, self.sp_pref("PracticeZip")?);
        let pphone_raw = self.sp_pref("PracticePhone")?;
        for x in f.fields.iter_mut() {
            let v = match x.field_name.as_str() {
                "rxpat.Drug" => rx.drug.clone(),
                "rxpat.Sig" => rx.sig.clone(),
                "rxpat.PatientInstruction" => rx.patient_instruction.clone(),
                "rxpat.Disp" => rx.disp.clone(),
                "rxpat.Refills" => rx.refills.clone(),
                "rx.DaysOfSupply" => trim_num(rx.days_of_supply),
                "rx.RxDate" => short_date_raw(rx.rx_date),
                "rx.RxDateMonthSpelled" => month_spelled(rx.rx_date),
                "today.DayDate" => format!("{}, {}", today.format("%A"), short_date_raw(today)),
                "patient.NameFL" => name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                "patient.Salutation" => format!("Dear {salutation}:"),
                "patient.Address" => if pat.address2.is_empty() { pat.address.clone() } else { format!("{}\r\n{}", pat.address, pat.address2) },
                "patient.CityStateZip" => format!("{}, {} {}", pat.city, pat.state, pat.zip),
                "patient.HmPhone" => pat.hm_phone.clone(),
                "patient.Birthdate" => short_date_raw(pat.birthdate),
                "patient.PriProvNameFL" => pri.clone(),
                "prov.NameFL" => format!("{} {}", prov.f_name, prov.l_name),
                "prov.DEANum" => prov.dea_num.clone(),
                "prov.NationalProvID" => prov.national_prov_id.clone(),
                "prov.StateRxID" => pc.as_ref().map(|p| p.state_rx_id.clone()).unwrap_or_default(),
                "prov.StateLicense" => pc.as_ref().map(|p| p.state_license.clone()).unwrap_or_default(),
                "practice.Title" => practice.clone(),
                "practice.Address" => paddr.clone(),
                "practice.CityStateZip" => pcity2.clone(),
                "practice.Phone" => pphone_raw.clone(),
                "clinic.Address" if clinic.is_some() => {
                    let c = clinic.as_ref().unwrap();
                    if c.address2.is_empty() { c.address.clone() } else { format!("{}\r\n{}", c.address, c.address2) }
                }
                "clinic.CityStateZip" if clinic.is_some() => {
                    let c = clinic.as_ref().unwrap();
                    format!("{}, {} {}", c.city, c.state, c.zip)
                }
                "clinic.Phone" if clinic.is_some() => self.sp_office(clinic.as_ref())?.2,
                _ => continue,
            };
            x.field_value = v;
        }
        Ok(())
    }

    /// FormRxEdit.PrintRx up to the printer: Print (not the instructions) marks the prescription Printed unless it
    /// is queued or sent electronically; the prescription is saved (SaveRx); its sheet made and filled; then
    /// SheetPrintingJob.PrintRx's check ("Cannot print until missing info is fixed: ...", after the save, as in 24.3).
    pub fn rx_print_prepare(&mut self, e: &mut crate::rx::RxEdit, proc_index: usize, instructions: bool) -> Result<Filled> {
        if !instructions && e.rx.send_status != RxSendStatus::InElectQueue && e.rx.send_status != RxSendStatus::SentElect {
            e.rx.send_status = RxSendStatus::Printed;
        }
        self.rx_save(e, proc_index)?;
        let f = self.rx_sheet(e.rx.rx_num, instructions)?;
        let missing = self.rx_print_missing(&e.rx)?;
        if !missing.is_empty() {
            return fail(format!("Cannot print until missing info is fixed: {missing}"));
        }
        Ok(f)
    }

    /// SheetPrintingJob.PrintMultiRx's sheets: the RxMulti sheet (custom, else internal) filled with up to its number
    /// of prescriptions per sheet (GetSheetRxCount: the slots 1-6 that have prov.nameFL, pat.nameFL, pat.Birthdate
    /// and Drug with that suffix), unused slots marked VOID. Fails with 24.3's message (and prints nothing) when the
    /// sheet has no slot or a prescription lacks what it needs.
    pub fn rx_multi_sheets(&mut self, rxs: &[RxPat]) -> Result<Vec<Filled>> {
        let def = self.sp_internal_or_custom("RxMulti", SheetTypeEnum::RxMulti)?;
        let has = |n: &str| def.fields.iter().any(|f| f.field_name == n);
        let sfx = |n: usize| if n == 1 { String::new() } else { n.to_string() };
        let slots: Vec<usize> = (1..=6)
            .filter(|n| ["prov.nameFL", "pat.nameFL", "pat.Birthdate", "Drug"].iter().all(|b| has(&format!("{b}{}", sfx(*n)))))
            .collect();
        if slots.is_empty() {
            return fail("MuitiRx sheet is invalid.Please visit the manual to see what output fields must be added to the MultiRx Sheet.");
        }
        for rx in rxs {
            if !self.rx_print_missing(rx)?.is_empty() {
                return fail("One or more of the selected prescriptions is missing information.\r\nPlease fix and try again.");
            }
        }
        let mut out = vec![];
        for batch in rxs.chunks(slots.len()) {
            let (mut f, pat) = self.sheet_new(&PickDef { sheet: def.clone() }, rxs[0].pat_num, vec![], 0)?;
            let clinic = if pat.clinic_num != 0 { self.db.select_one::<Clinic>(pat.clinic_num)? } else { None };
            let (addr, city, phone) = self.sp_office(clinic.as_ref())?;
            // Each slot's prescription and its provider's values.
            let mut by_slot: std::collections::HashMap<usize, (RxPat, String, Option<ProviderClinic>, String)> = Default::default();
            for (i, rx) in batch.iter().enumerate() {
                let formal = self.formal_name_mi(rx.prov_num)?;
                let pc = self.sp_prov_clinic(rx.prov_num, rx.clinic_num)?;
                let dea = if rx.is_controlled { pc.as_ref().map(|p| p.dea_num.clone()).unwrap_or_default() } else { String::new() };
                by_slot.insert(slots[i], (rx.clone(), formal, pc, dea));
            }
            for x in f.fields.iter_mut() {
                let name = x.field_name.clone();
                let (base, n) = match name.chars().last().and_then(|c| c.to_digit(10)) {
                    Some(d) if (2..=6).contains(&d) => (name[..name.len() - 1].to_string(), d as usize),
                    _ => (name.clone(), 1),
                };
                let Some((rx, formal, pc, dea)) = by_slot.get(&n) else {
                    if base == "Drug" && ["Drug", "Drug2", "Drug3", "Drug4", "Drug5", "Drug6"].contains(&name.as_str()) {
                        x.field_value = "VOID".into();
                        x.font_size = 50.0;
                        x.growth_behavior = GrowthBehaviorEnum::FillDown;
                    }
                    continue;
                };
                let v = match base.as_str() {
                    "prov.nameFL" => formal.clone(),
                    "clinic.address" => addr.clone(),
                    "clinic.cityStateZip" => city.clone(),
                    "clinic.phone" => phone.clone(),
                    "RxDate" => short_date_raw(rx.rx_date),
                    "RxDateMonthSpelled" => month_spelled(rx.rx_date),
                    "prov.dEANum" => dea.clone(),
                    "pat.nameFL" => format!("{} {}  {}", pat.f_name, pat.middle_i, pat.l_name),
                    "pat.Birthdate" => {
                        if chrono::Datelike::year(&pat.birthdate) < 1880 {
                            String::new()
                        } else {
                            short_date_raw(pat.birthdate)
                        }
                    }
                    "pat.HmPhone" => pat.hm_phone.clone(),
                    "pat.address" => if pat.address2.is_empty() { pat.address.clone() } else { format!("{}\r\n{}", pat.address, pat.address2) },
                    "pat.cityStateZip" => format!("{}, {} {}", pat.city, pat.state, pat.zip),
                    "Drug" => rx.drug.clone(),
                    "Disp" => rx.disp.clone(),
                    "Sig" => rx.sig.clone(),
                    "Refills" => rx.refills.clone(),
                    "prov.stateRxID" => pc.as_ref().map(|p| p.state_rx_id.clone()).unwrap_or_default(),
                    "prov.StateLicense" => pc.as_ref().map(|p| p.state_license.clone()).unwrap_or_default(),
                    _ => continue,
                };
                x.field_value = v;
            }
            self.replace_static(&mut f, &pat)?;
            self.sheet_finish(&mut f)?;
            out.push(f);
        }
        Ok(out)
    }

    /// SheetPrinting.ValidateRxForSheet: what an Rx needing a procedure still lacks ("" when it may print).
    pub fn rx_print_missing(&mut self, rx: &RxPat) -> Result<String> {
        if self.sp_pref("RxHasProc")? != "1" || !rx.is_proc_required {
            return Ok(String::new());
        }
        let mut v: Vec<&str> = vec![];
        if rx.proc_num == 0 {
            v.push("Procedure");
        }
        if rx.days_of_supply <= 0.0 {
            v.push("Days of Supply");
        }
        Ok(v.join(", "))
    }

    /// FormRxEdit's Print log entry: "Printed as: date,drug,ProvNum:..,Disp:..,Refills:..".
    pub fn rx_printed_log(&mut self, rx: &RxPat) -> Result<()> {
        let text = format!("Printed as: {},{},ProvNum:{},Disp:{},Refills:{}", short_date_raw(rx.rx_date), rx.drug, rx.prov_num, rx.disp, rx.refills);
        let user = self.user.clone();
        crate::security_log::write_full(&mut self.db, &user, EnumPermType::RxEdit, rx.pat_num, &text, rx.rx_num, rx.date_t_stamp)
    }

    /// The routing slip sheet FormRpRouting prints: the first custom routing slip, else the internal one; or the
    /// given custom sheet.
    pub fn routing_slip_def(&mut self, sheet_def_num: Option<i64>) -> Result<setup_sheets::Sheet> {
        if let Some(n) = sheet_def_num.filter(|n| *n != 0) {
            if let Some(s) = self.sheet_load(n)? {
                return Ok(s);
            }
        }
        if sheet_def_num.is_none() {
            if let Some(d) = self.sp_custom_defs(SheetTypeEnum::RoutingSlip)?.first() {
                if let Some(s) = self.sheet_load(d.sheet_def_num)? {
                    return Ok(s);
                }
            }
        }
        self.sp_internal("RoutingSlip")
    }

    /// The appointment menu's Routing Slip: the custom routing slip it uses (the first, by the cache's order), 0
    /// for the internal one.
    pub fn routing_slip_menu_def(&mut self) -> Result<i64> {
        Ok(self.sp_custom_defs(SheetTypeEnum::RoutingSlip)?.first().map_or(0, |d| d.sheet_def_num))
    }

    /// RpRouting.GetRouting: the day's appointments (not unscheduled, planned or notes), for the providers and
    /// clinics when given, in time order.
    pub fn routing_apts(&mut self, date: chrono::NaiveDate, provs: &[i64], clinics: &[i64]) -> Result<Vec<i64>> {
        let mut sql = format!("SELECT AptNum FROM appointment WHERE DATE(AptDateTime) = '{}' AND AptStatus NOT IN (3,6,7,8) ", date.format("%Y-%m-%d"));
        if !provs.is_empty() {
            let l = provs.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            sql += &format!("AND (ProvNum IN ({l}) OR ProvHyg IN ({l})) ");
        }
        if !clinics.is_empty() {
            sql += &format!("AND ClinicNum IN ({}) ", clinics.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        sql += "ORDER BY AptDateTime";
        Ok(self.db.rows(&sql, ())?.iter().map(|r| r[0].as_i64()).collect())
    }

    /// SheetUtil.TryCreateBatch for routing slips: one filled slip per appointment that still exists.
    pub fn routing_slips(&mut self, def: &setup_sheets::Sheet, apt_nums: &[i64]) -> Result<Vec<Filled>> {
        let mut out = vec![];
        for &a in apt_nums {
            let Some(apt) = self.db.select_one::<Appointment>(a)? else { continue };
            // CreateSheet without a patient: the default fields, whatever the patient's language.
            let mut pick = def.clone();
            pick.fields.retain(|x| x.language.trim().is_empty());
            let (mut f, pat) = self.sheet_new(&PickDef { sheet: pick }, apt.pat_num, vec![("AptNum".into(), a.to_string())], 0)?;
            f.sheet.pat_num = 0;
            self.fill_routing(&mut f, &pat, &apt)?;
            self.replace_static(&mut f, &pat)?;
            out.push(f);
        }
        Ok(out)
    }

    /// SheetFiller.FillFieldsForRoutingSlip.
    fn fill_routing(&mut self, f: &mut Filled, pat: &Patient, apt: &Appointment) -> Result<()> {
        let fam = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY (PatNum <> Guarantor), Birthdate", (pat.guarantor,))?;
        let lab = self.db.select::<LabCase>("WHERE AptNum = ? ORDER BY LabCaseNum", (apt.apt_num,))?.into_iter().next();
        let referral = self.sp_referral_from(apt.pat_num)?;
        let hide_schools = self.sp_pref("EasyHideDentalSchools")? == "1";
        let long = |s: &mut Session, n: i64| -> Result<String> {
            Ok(match s.db.select_one::<Provider>(n)? {
                Some(p) => {
                    let mut v = if hide_schools { format!("{}- {}, {}", p.abbr, p.l_name, p.f_name) } else { format!("{}- {}, {}", p.prov_num, p.l_name, p.f_name) };
                    if p.is_hidden {
                        v += " (hidden)";
                    }
                    v
                }
                None => String::new(),
            })
        };
        let today = chrono::Local::now().date_naive();
        let nomen: i64 = self.sp_pref("UseInternationalToothNumbers")?.parse().unwrap_or(0);
        let wanted: Vec<String> = f.fields.iter().map(|x| x.field_name.clone()).collect();
        let has = |n: &str| wanted.iter().any(|w| w == n);
        let mut procs_text = String::new();
        if has("appt.procedures") {
            // Procedures.GetProcsForSingle: every procedure on the appointment (deleted ones too), in the order the database returns them.
            let mut procs = self.db.select::<Procedure>("WHERE AptNum = ?", (apt.apt_num,))?;
            let only_tp = procs.iter().all(|p| p.proc_status == ProcStat::TP);
            if only_tp {
                procs = self.sp_sort_tp(procs.into_iter().filter(|p| p.proc_status == ProcStat::TP || p.proc_status == ProcStat::TPi).collect())?;
            }
            let mut lines = vec![];
            for p in &procs {
                let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                lines.push(proc_text(&code, &p.surf, &p.tooth_num, nomen));
            }
            procs_text = lines.join("\r\n");
        }
        let est = if has("appt.estPatientPortion") { self.sp_est_patient_portion(apt)? } else { 0.0 };
        let mut prov_text = long(self, apt.prov_num)?;
        if apt.prov_hyg != 0 {
            prov_text += &format!("\r\n{}", long(self, apt.prov_hyg)?);
        }
        let lab_name = match &lab {
            Some(l) => self.db.rows("SELECT Description FROM laboratory WHERE LaboratoryNum = ?", (l.laboratory_num,))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default(),
            None => String::new(),
        };
        for x in f.fields.iter_mut() {
            match x.field_name.as_str() {
                "appt.timeDate" => x.field_value = format!("{}  {}", short_time(apt.apt_date_time), short_date_raw(apt.apt_date_time.date())),
                "appt.length" => x.field_value = format!("{} minutes", apt.pattern.chars().count() * 5),
                "appt.providers" => x.field_value = prov_text.clone(),
                "appt.procedures" => x.field_value = procs_text.clone(),
                "appt.Note" => x.field_value = apt.note.clone(),
                "appt.estPatientPortion" => x.field_value = crate::format::currency(est),
                "otherFamilyMembers" => {
                    let mut v = vec![];
                    for m in &fam {
                        if m.pat_num == pat.pat_num || m.pat_status == PatientStatus::Archived || m.pat_status == PatientStatus::Deceased {
                            continue;
                        }
                        let mut s = name_fl(&m.l_name, &m.f_name, &m.preferred, &m.middle_i);
                        let age = if chrono::Datelike::year(&m.birthdate) < 1880 { 0 } else { crate::ins_hist::age(m.birthdate, today) };
                        if age > 0 {
                            s += &format!(",   {age}");
                        }
                        v.push(s);
                    }
                    x.field_value = v.join("\r\n");
                }
                "labName" => {
                    if lab.is_some() {
                        x.field_value = lab_name.clone();
                    }
                }
                "dateLabSent" => {
                    if let Some(l) = &lab {
                        x.field_value = if chrono::Datelike::year(&l.date_time_sent) < 2 { "Not Sent".into() } else { short_date_raw(l.date_time_sent.date()) };
                    }
                }
                "dateLabReceived" => {
                    if let Some(l) = &lab {
                        x.field_value = if chrono::Datelike::year(&l.date_time_recd) < 2 { "Not Received".into() } else { short_date_raw(l.date_time_recd.date()) };
                    }
                }
                "referral.address" => {
                    x.field_value = referral.as_ref().map(|r| if r.address2.is_empty() { r.address.clone() } else { format!("{}\r\n{}", r.address, r.address2) }).unwrap_or_default();
                }
                "referral.cityStateZip" => {
                    let mut v = String::new();
                    if let Some(r) = &referral {
                        v += &r.city;
                        if !v.is_empty() && !r.st.is_empty() {
                            v += ", ";
                        }
                        v += &r.st;
                        if !v.is_empty() {
                            v += " ";
                        }
                        v += &r.zip;
                    }
                    x.field_value = v;
                }
                "referral.FLName" => x.field_value = referral.as_ref().map(|r| name_fl(&r.l_name, &r.f_name, "", "")).unwrap_or_default(),
                "referral.LName" => x.field_value = referral.as_ref().map(|r| r.l_name.clone()).unwrap_or_default(),
                _ => {}
            }
        }
        Ok(())
    }

    /// Referrals.GetReferralForPat: the first "from" referral in the patient's list that still exists.
    fn sp_referral_from(&mut self, pat_num: i64) -> Result<Option<Referral>> {
        let attaches = self.db.select::<RefAttach>("WHERE PatNum = ? ORDER BY ItemOrder", (pat_num,))?;
        for a in attaches.iter().filter(|a| a.ref_type == ReferralType::RefFrom) {
            if let Some(r) = self.db.select_one::<Referral>(a.referral_num)? {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    /// Procedures.SortListByTreatPlanPriority.
    fn sp_sort_tp(&mut self, mut list: Vec<Procedure>) -> Result<Vec<Procedure>> {
        let prio: std::collections::HashMap<i64, i32> =
            self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::TxPriorities.0,))?.iter().enumerate().map(|(i, d)| (d.def_num, i as i32)).collect();
        let by_tooth = self.sp_pref("TreatPlanSortByTooth")? == "1";
        let order = |p: &Procedure| if p.priority == 0 { -1 } else { *prio.get(&p.priority).unwrap_or(&-1) };
        list.sort_by(|a, b| {
            (order(a) < 0)
                .cmp(&(order(b) < 0))
                .then(order(a).cmp(&order(b)))
                .then(if by_tooth { crate::chart_entry::tooth_to_int(&a.tooth_num).cmp(&crate::chart_entry::tooth_to_int(&b.tooth_num)) } else { std::cmp::Ordering::Equal })
                .then(a.proc_date.cmp(&b.proc_date))
                .then(a.proc_num.cmp(&b.proc_num))
        });
        Ok(list)
    }

    /// Appointments.GetEstPatientPortion: the appointment's completed and planned procedures' fees less
    /// capitation write-offs, PPO write-offs and insurance, plus their adjustments, less discounts (never below 0).
    fn sp_est_patient_portion(&mut self, apt: &Appointment) -> Result<f64> {
        let planned = apt.apt_status == ApptStatus::Planned;
        let col = if planned { "PlannedAptNum" } else { "AptNum" };
        let sql = format!(
            "SELECT procedurelog.ProcNum, procedurelog.ProcStatus, ProcFee*(UnitQty+BaseUnits) ProcFee, \
             SUM(CASE WHEN claimproc.Status IN(7,8) THEN 0 WHEN claimproc.ClaimNum>0 THEN claimproc.WriteOff WHEN WriteOffEstOverride!=-1 THEN WriteOffEstOverride WHEN WriteOffEst!=-1 THEN WriteOffEst ELSE 0 END) writeoffPPO, \
             SUM(CASE WHEN claimproc.Status NOT IN(7,8) THEN 0 WHEN claimproc.ClaimNum>0 THEN claimproc.WriteOff WHEN WriteOffEstOverride!=-1 THEN WriteOffEstOverride WHEN WriteOffEst!=-1 THEN WriteOffEst ELSE 0 END) writeoffCap, \
             SUM(CASE WHEN claimproc.Status IN(0,6) THEN claimproc.InsPayEst WHEN claimproc.Status IN(1,4) THEN claimproc.InsPayAmt ELSE 0 END) insAmt, \
             procedurelog.Discount, procedurelog.DiscountPlanAmt \
             FROM procedurelog LEFT JOIN claimproc ON claimproc.ProcNum=procedurelog.ProcNum AND claimproc.Status NOT IN (5,2) \
             WHERE ProcNumLab=0 AND {col}!=0 AND {col} IN({}) GROUP BY procedurelog.ProcNum",
            apt.apt_num
        );
        let rows = self.db.rows_text(&sql)?;
        let has_discount_plan = !self.db.rows("SELECT 1 FROM discountplansub WHERE PatNum = ? LIMIT 1", (apt.pat_num,))?.is_empty();
        let (mut prod, mut ppo, mut ins, mut adj, mut disc, mut dplan) = (0.0f64, 0.0, 0.0, 0.0, 0.0, 0.0);
        for r in &rows {
            let status = r[1].as_i64();
            // C, TP and TPi only.
            if ![1, 2, 8].contains(&status) {
                continue;
            }
            let num = r[0].as_i64();
            prod += r[2].as_f64() - r[4].as_f64();
            ppo += r[3].as_f64();
            ins += r[5].as_f64();
            adj += self.db.rows("SELECT COALESCE(SUM(AdjAmt),0) FROM adjustment WHERE ProcNum = ?", (num,))?.first().map_or(0.0, |x| x[0].as_f64());
            if status != 2 {
                disc += r[6].as_f64();
                let dp = r[7].as_f64();
                if has_discount_plan && dp >= 0.0 {
                    dplan += dp;
                }
            }
        }
        let v = prod - ppo + adj - ins - dplan - disc;
        Ok(((v * 100.0).round() / 100.0).max(0.0))
    }
}

/// Procedures.ConvertProcToString (not for the account): tooth and surface, then the abbreviation.
fn proc_text(code: &ProcedureCode, surf: &str, tooth: &str, nomen: i64) -> String {
    let t = if nomen == 0 || tooth.is_empty() { tooth.to_string() } else { crate::tooth_chart::display_graphic(tooth, nomen) };
    let mut s = String::new();
    match code.treat_area {
        TreatmentArea::Surf => s += &format!("#{t}-{surf}"),
        TreatmentArea::Tooth => s += &format!("#{t}-"),
        TreatmentArea::Quad => s += &format!("{surf}-"),
        TreatmentArea::Sextant => s += &format!("S{surf}-"),
        TreatmentArea::Arch => s += &format!("{surf}-"),
        _ => {}
    }
    s + " " + &code.abbr_desc
}

/// A double as .NET's ToString() shows it (no trailing zeros).
fn trim_num(v: f64) -> String {
    let s = format!("{v}");
    s.strip_suffix(".0").map(|x| x.to_string()).unwrap_or(s)
}
