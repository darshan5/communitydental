//! The kiosk: patient forms sent to be filled out on a kiosk (FormPatientForms' Kiosk and the picker's To Kiosk),
//! the kiosk window itself (FormTerminal, both its simple mode from the Forms window and the full mode a workstation
//! turns into from Tools > Kiosk), the Kiosk Manager (FormTerminalManager) and Pre-Fill.
use super::{Filled, PickDef};
use crate::format::date_time;
use crate::{fail, security_log, setup_sheets, Result, Session};
use cd_model::*;

/// A kiosk session row (TerminalActive) as the Kiosk Manager lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct KioskRow {
    pub term: TerminalActive,
    pub pat_name: String,
}

impl KioskRow {
    /// The grid's cells: Device Name, Session Name, Device State, Patient, BYOD (blank for kiosks), then the clinic
    /// ("Unassigned" for kiosks) when clinics are on, the action ("Load" or "Clear") and, in setup mode, "Delete".
    pub fn cells(&self, clinics: bool, setup: bool) -> Vec<String> {
        let mut c = vec![self.term.computer_name.clone(), self.term.session_name.clone(), self.term.terminal_status.name().to_string(), self.pat_name.clone(), " ".into()];
        if clinics {
            c.push("Unassigned".into());
        }
        c.push(if self.term.pat_num == 0 { "Load".into() } else { "Clear".into() });
        if setup {
            c.push("Delete".into());
        }
        c
    }
}

/// The Kiosk Manager's columns (FillGrid).
pub fn manager_columns(clinics: bool, setup: bool) -> Vec<(&'static str, f32)> {
    let mut c = vec![("Device Name", 135.0), ("Session Name", 110.0), ("Device State", 100.0), ("Patient", 150.0), ("BYOD", 50.0)];
    if clinics {
        c.push(("Clinic", 150.0));
    }
    c.push(("Action", 50.0));
    if setup {
        c.push(("Delete", 50.0));
    }
    c
}

/// What the kiosk window shows after LoadPatient.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KioskState {
    /// The sheets to fill, in kiosk order (Sheets.GetForTerminal).
    pub sheets: Vec<Sheet>,
    /// The full-mode kiosk's row was deleted from the Kiosk Manager: the window closes.
    pub closed: bool,
    /// The patient changed (or was loaded): the sheets are shown one after another from the first.
    pub start: bool,
}

/// This workstation's kiosk identity (24.3's machine name, Windows session and process).
#[derive(Clone, Debug, PartialEq)]
pub struct KioskId {
    pub computer: String,
    pub session: i32,
    pub process: i32,
}

impl KioskId {
    pub fn here(session: i32) -> Self {
        KioskId { computer: std::env::var("COMPUTERNAME").unwrap_or_default(), session, process: std::process::id() as i32 }
    }
}

impl Session {
    /// Sheets.GetBiggestShowInTerminal: the largest kiosk number among the patient's sheets (0 when none).
    pub fn kiosk_biggest(&mut self, pat_num: i64) -> Result<u8> {
        let r = self.db.rows("SELECT MAX(ShowInTerminal) FROM sheet WHERE IsDeleted=0 AND PatNum=?", (pat_num,))?;
        Ok(r.first().map(|x| x[0].as_i64()).unwrap_or(0).clamp(0, 255) as u8)
    }

    /// Sheets.GetForTerminal: the patient's sheets set to show in the kiosk, by kiosk number then date (no fields).
    pub fn kiosk_sheets(&mut self, pat_num: i64) -> Result<Vec<Sheet>> {
        Ok(self.db.select::<Sheet>("WHERE PatNum = ? AND ShowInTerminal > 0 AND IsDeleted=0 ORDER BY ShowInTerminal,DateTimeSheet", (pat_num,))?)
    }

    /// Sheets.ClearFromTerminal.
    pub fn kiosk_clear_sheets(&mut self, pat_num: i64) -> Result<()> {
        self.db.execute("UPDATE sheet SET ShowInTerminal=0 WHERE PatNum=?", (pat_num,))?;
        Ok(())
    }

    /// MobileAppDevices.PatientIsAlreadyUsingDevice: an eClipboard device has the patient loaded.
    pub fn kiosk_pat_on_eclipboard(&mut self, pat_num: i64) -> Result<bool> {
        if !self.db.has_table("mobileappdevice") {
            return Ok(false);
        }
        Ok(self.db.rows("SELECT COUNT(*) FROM mobileappdevice WHERE PatNum=?", (pat_num,))?.first().map(|x| x[0].as_i64()).unwrap_or(0) > 0)
    }

    /// Signalods.SetInvalid(InvalidType.Kiosk), with the process key when one is given.
    pub fn kiosk_signal(&mut self, process: Option<i32>) -> Result<()> {
        let mut sig = match process {
            Some(p) => Signalod { i_type: InvalidType::Kiosk, f_key: p as i64, f_key_type: "ProcessId".into(), ..Default::default() },
            None => Signalod { i_type: InvalidType::Kiosk, f_key_type: "Undefined".into(), ..Default::default() },
        };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    fn eclipboard_signal(&mut self) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::EClipboard, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// The Forms window's add with To Kiosk, for one sheet already made and filled: no note, the next kiosk number,
    /// saved as it is (Sheets.SaveNewSheet, fields in their order) with its parameters (SaveParameters).
    pub fn kiosk_save_new(&mut self, f: &mut Filled) -> Result<()> {
        let next = self.kiosk_biggest(f.sheet.pat_num)?.saturating_add(1);
        let mut s = f.sheet.clone();
        s.sheet_num = 0;
        s.internal_note = String::new();
        s.show_in_terminal = next;
        let num = self.db.insert(&mut s)?;
        for x in f.fields.iter_mut() {
            let mut y = x.clone();
            y.sheet_field_num = 0;
            y.sheet_num = num;
            x.sheet_field_num = self.db.insert(&mut y)?;
            x.sheet_num = num;
        }
        for (n, v) in f.params.iter().filter(|(n, _)| n != "PatNum" && n != "CompletedProcs" && n != "toothChartImg") {
            let mut p = SheetField { sheet_num: num, field_type: SheetFieldType::Parameter, field_name: n.clone(), field_value: v.clone(), ..Default::default() };
            self.db.insert(&mut p)?;
        }
        f.sheet = self.db.select_one::<Sheet>(num)?.unwrap_or(s);
        f.is_new = false;
        Ok(())
    }

    /// The fill window's To Kiosk: the patient's largest kiosk number (sheets not deleted) plus one, at most 255
    /// (Sheets.GetMaxTerminalNum).
    pub fn kiosk_next_number(&mut self, pat_num: i64) -> Result<i64> {
        let r = self.db.rows("SELECT MAX(ShowInTerminal) FROM sheet WHERE PatNum=? AND IsDeleted=0", (pat_num,))?;
        Ok((r.first().map(|x| x[0].as_i64()).unwrap_or(0) + 1).min(255))
    }

    // ---- Kiosk sessions (TerminalActives) ----

    /// TerminalActives.Refresh, with each loaded patient's name (Patient.GetNameLF).
    pub fn kiosk_rows(&mut self) -> Result<Vec<KioskRow>> {
        let terms = self.db.select::<TerminalActive>("ORDER BY ComputerName,SessionName", ())?;
        let mut rows = vec![];
        for t in terms {
            let pat_name = if t.pat_num > 0 { self.db.select_one::<Patient>(t.pat_num)?.map(|p| name_lf(&p)).unwrap_or_default() } else { String::new() };
            rows.push(KioskRow { term: t, pat_name });
        }
        // The grid's sort: kiosks by computer name (string.CompareTo, culture order).
        crate::dotnet_sort::sort_by(&mut rows, |a, b| crate::format::compare_codes(&a.term.computer_name, &b.term.computer_name));
        Ok(rows)
    }

    /// TerminalActives.GetForCmptrSessionAndId.
    pub fn kiosk_term(&mut self, id: &KioskId) -> Result<Option<TerminalActive>> {
        Ok(self
            .db
            .select::<TerminalActive>("WHERE ComputerName=? AND SessionId=? AND ProcessId=?", (id.computer.clone(), id.session, id.process))?
            .into_iter()
            .next())
    }

    /// TerminalActives.IsCompClientNameInUse.
    pub fn kiosk_name_in_use(&mut self, computer: &str, name: &str) -> Result<bool> {
        if computer.trim().is_empty() || name.trim().is_empty() {
            return Ok(true);
        }
        Ok(self.db.rows("SELECT COUNT(*) FROM terminalactive WHERE ComputerName=? AND SessionName=?", (computer, name))?.first().map(|x| x[0].as_i64()).unwrap_or(0) != 0)
    }

    /// FormTerminal_Load's start, full mode: the other kiosk rows of this computer and session go, then (with the name
    /// the caller worked out: ClientName, the user name or the computer name, or one typed in) this kiosk's row is
    /// added and the Kiosk Manager is signalled. Returns the name to ask for instead when it is blank or in use.
    pub fn kiosk_start(&mut self, id: &KioskId, name: &str) -> Result<std::result::Result<TerminalActive, ()>> {
        self.db.execute("DELETE FROM terminalactive WHERE ComputerName=? AND SessionId=? AND ProcessId!=?", (id.computer.clone(), id.session, id.process))?;
        self.eclipboard_signal()?;
        if self.kiosk_name_in_use(&id.computer, name)? {
            return Ok(Err(()));
        }
        let mut t = TerminalActive { computer_name: id.computer.clone(), session_id: id.session, session_name: name.to_string(), process_id: id.process, ..Default::default() };
        t.terminal_active_num = self.db.insert(&mut t)?;
        self.kiosk_signal(Some(id.process))?;
        Ok(Ok(t))
    }

    /// The kiosk name FormTerminal_Load starts from: the remote client's name, else the user name in a remote session,
    /// else the computer name.
    pub fn kiosk_default_name(session: i32) -> String {
        let client = std::env::var("ClientName").unwrap_or_default();
        if !client.trim().is_empty() {
            return client;
        }
        let user = std::env::var("UserName").unwrap_or_default();
        if session < 2 || user.trim().is_empty() {
            return std::env::var("COMPUTERNAME").unwrap_or_default();
        }
        user
    }

    /// TerminalActives.SetPatNum (with its eClipboard signal), then the Kiosk signal the caller's process sends.
    pub fn kiosk_set_pat(&mut self, term_num: i64, pat_num: i64, process: i32) -> Result<()> {
        if term_num >= 1 {
            self.db.execute("UPDATE terminalactive SET PatNum=? WHERE TerminalActiveNum=?", (pat_num, term_num))?;
            self.eclipboard_signal()?;
        }
        self.kiosk_signal(Some(process))
    }

    /// The Kiosk Manager's Delete (setup mode), and the kiosk window closing in full mode
    /// (TerminalActives.DeleteForCmptrSessionAndId).
    pub fn kiosk_delete(&mut self, t: &TerminalActive) -> Result<()> {
        self.db.execute("DELETE FROM terminalactive WHERE ComputerName=? AND SessionId=? AND ProcessId=?", (t.computer_name.clone(), t.session_id, t.process_id))?;
        self.eclipboard_signal()
    }

    /// LoadPatient. Simple mode reads the patient's kiosk sheets; full mode reads this kiosk's row: gone, the window
    /// closes; no patient or no sheets, the welcome shows (a loaded patient without sheets is unloaded and signalled);
    /// a new patient starts the sheets.
    pub fn kiosk_load(&mut self, id: Option<&KioskId>, current_pat: &mut i64) -> Result<KioskState> {
        let Some(id) = id else {
            let sheets = if *current_pat > 0 { self.kiosk_sheets(*current_pat)? } else { vec![] };
            return Ok(KioskState { sheets, closed: false, start: true });
        };
        let Some(t) = self.kiosk_term(id)? else { return Ok(KioskState { closed: true, ..Default::default() }) };
        let sheets = if t.pat_num > 0 { self.kiosk_sheets(t.pat_num)? } else { vec![] };
        if sheets.is_empty() {
            if t.pat_num > 0 {
                self.db.execute("UPDATE terminalactive SET PatNum=0 WHERE TerminalActiveNum=?", (t.terminal_active_num,))?;
                self.eclipboard_signal()?;
                self.kiosk_signal(Some(id.process))?;
            }
            *current_pat = 0;
            return Ok(KioskState::default());
        }
        if *current_pat == t.pat_num {
            return Ok(KioskState { sheets, closed: false, start: false });
        }
        *current_pat = t.pat_num;
        self.kiosk_signal(Some(id.process))?;
        Ok(KioskState { sheets, closed: false, start: true })
    }

    /// The kiosk's 4-second check in full mode: whether the row still exists and which patient it has.
    pub fn kiosk_tick(&mut self, id: &KioskId) -> Result<Option<TerminalActive>> {
        self.kiosk_term(id)
    }

    /// Done: the patient's sheets come off the kiosk; in full mode the kiosk's patient is cleared and signalled.
    /// Returns false when the full-mode kiosk's row is gone (the window closes).
    pub fn kiosk_done(&mut self, id: Option<&KioskId>, pat_num: i64) -> Result<bool> {
        self.kiosk_clear_sheets(pat_num)?;
        let Some(id) = id else { return Ok(true) };
        let Some(t) = self.kiosk_term(id)? else { return Ok(false) };
        if t.pat_num != 0 {
            self.db.execute("UPDATE terminalactive SET PatNum=0 WHERE TerminalActiveNum=?", (t.terminal_active_num,))?;
            self.eclipboard_signal()?;
            self.kiosk_signal(Some(id.process))?;
        }
        Ok(true)
    }

    /// FormTerminal_FormClosing in full mode: the patient's sheets come off, this kiosk's row goes, then the signal.
    pub fn kiosk_close(&mut self, id: &KioskId, pat_num: i64) -> Result<()> {
        let r = (|| -> Result<()> {
            self.kiosk_clear_sheets(pat_num)?;
            self.db.execute("DELETE FROM terminalactive WHERE ComputerName=? AND SessionId=? AND ProcessId=?", (id.computer.clone(), id.session, id.process))?;
            self.eclipboard_signal()
        })();
        let _ = r;
        self.kiosk_signal(Some(id.process))
    }

    /// The Kiosk Manager's password box (setup mode): Save writes TerminalClosePassword, signalling when it changed.
    pub fn kiosk_password_save(&mut self, text: &str) -> Result<()> {
        let old = self.db.pref("TerminalClosePassword")?.unwrap_or_default();
        if old != text {
            self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName='TerminalClosePassword'", (text,))?;
            let mut sig = Signalod { i_type: InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    // ---- Pre-Fill ----

    /// The Forms window's Pre-Fill: the selected sheet's own definition, or None when it isn't found (an internal
    /// sheet or a deleted definition), when the user is asked to pick one of the custom definitions of its type.
    pub fn prefill_def(&mut self, sheet_num: i64) -> Result<std::result::Result<(Sheet, setup_sheets::Sheet), Sheet>> {
        let Some(sheet) = self.db.select_one::<Sheet>(sheet_num)? else { return fail("The selected sheet has been deleted by another workstation.") };
        if sheet.sheet_def_num > 0 {
            if let Some(d) = self.sheet_load(sheet.sheet_def_num)? {
                return Ok(Ok((sheet, d)));
            }
        }
        Ok(Err(sheet))
    }

    /// SheetDefs.GetCustomForType: the picker's list when the definition isn't found.
    pub fn prefill_choices(&mut self, sheet_type: SheetTypeEnum) -> Result<Vec<PickDef>> {
        let defs = self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (sheet_type.0,))?;
        let mut list = vec![];
        for d in defs {
            let sheet = self.sheet_load(d.sheet_def_num)?.unwrap_or(setup_sheets::Sheet { def: d.clone(), fields: vec![] });
            list.push(PickDef { sheet });
        }
        Ok(list)
    }

    /// Sheets.PreFillSheetFromPreviousAndDatabase, then the heights: a new sheet from the definition, filled from the
    /// database, then its still-empty fields from the previous sheet's fields of the same field definition (not static
    /// text, check boxes only for misc, problems or allergies when the patient has none, never insurance, medication
    /// inputs only when the patient has no active medications), signatures cleared.
    pub fn prefill(&mut self, previous: &Sheet, def: &setup_sheets::Sheet) -> Result<Filled> {
        let pat_num = previous.pat_num;
        let prev_fields = self.db.select::<SheetField>("WHERE SheetNum = ? ORDER BY SheetFieldNum", (previous.sheet_num,))?;
        let mut params = vec![];
        if super::grids::has_proc_grids(&def.fields) {
            if let Some(p) = prev_fields.iter().find(|x| x.field_type == SheetFieldType::Parameter && x.field_name == "ListProcNums") {
                params.push(("ListProcNums".to_string(), p.field_value.clone()));
            }
        }
        let pick = PickDef { sheet: def.clone() };
        let in_db = self.sheet_images_in_db()?;
        if let Some(m) = super::unsupported(&pick.sheet, in_db) {
            return fail(m);
        }
        let (mut f, pat) = self.sheet_new(&pick, pat_num, params, 0)?;
        f.sheet.pat_num = pat_num;
        self.fill_fields(&mut f, &pat)?;
        let today = chrono::Local::now().date_naive();
        let meds = self.db.select::<MedicationPat>("WHERE PatNum = ?", (pat_num,))?;
        let use_meds = !meds.iter().any(|m| m.date_stop.year() < 1880 || m.date_stop >= today);
        let use_problems = self.db.select::<Disease>("WHERE PatNum = ?", (pat_num,))?.is_empty();
        let use_allergies = self.db.select::<Allergy>("WHERE PatNum = ?", (pat_num,))?.is_empty();
        let orig: Vec<&SheetField> = prev_fields.iter().filter(|x| x.sheet_field_def_num > 0 && !x.field_value.is_empty()).collect();
        for x in f.fields.iter_mut() {
            let t = x.field_type;
            let n = &x.field_name;
            let ok = t != SheetFieldType::StaticText
                && (t != SheetFieldType::CheckBox || n == "misc" || (n.starts_with("problem") && use_problems) || (n.starts_with("allergy") && use_allergies))
                && (x.field_value.is_empty() || t == SheetFieldType::ComboBox)
                && !n.starts_with("ins1")
                && !n.starts_with("ins2")
                && (!n.starts_with("inputMed") || use_meds);
            if !ok {
                continue;
            }
            for o in &orig {
                if o.sheet_field_def_num == x.sheet_field_def_num {
                    x.field_value = o.field_value.clone();
                }
            }
        }
        for x in f.fields.iter_mut() {
            if matches!(x.field_type, SheetFieldType::SigBox | SheetFieldType::SigBoxPractice) {
                x.field_value.clear();
            }
        }
        f.is_new = true;
        self.sheet_finish(&mut f)?;
        Ok(f)
    }

    /// After a Pre-Fill sheet is saved: "Patient form {description} from {date and time} copied via Pre-Fill".
    pub fn prefill_log(&mut self, previous: &Sheet) -> Result<()> {
        let text = format!("Patient form {} from {} copied via Pre-Fill", previous.description, date_time(previous.date_time_sheet));
        security_log::write(&mut self.db, &self.user.clone(), EnumPermType::Copy, previous.pat_num, &text, 0)
    }
}

fn name_lf(p: &Patient) -> String {
    crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)
}

use chrono::Datelike;
