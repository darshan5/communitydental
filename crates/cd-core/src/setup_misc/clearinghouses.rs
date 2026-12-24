//! Setup > Clearinghouses (FormClearinghouses) and the clearinghouse window (FormClearinghouseEdit): the offline fields.
//! Passwords are stored concealed by 24.3's closed library, so they are kept as stored and not edited here.
use super::{setup_log, signal};
use crate::setup_prefs::{conv_int, pin_bool, pin_long, Saver, TimeBox};
use crate::{fail, Result, Session};
use chrono::NaiveDate;
use cd_model::{Clearinghouse, EclaimsCommBridge, ElectronicClaimFormat, EnumPermType, EraBehaviors, InvalidType};
use std::collections::HashMap;

/// The e-claim formats, in the format box's order (24.3's enum).
pub const FORMATS: [&str; 8] = ["None", "x837D_4010", "Renaissance", "Canadian", "Dutch", "x837D_5010_dental", "x837_5010_med_inst", "Ramq"];

/// The comm bridges, in the box's order (24.3's enum, 0 to 22).
pub const BRIDGES: [&str; 23] = [
    "None", "WebMD", "BCBSGA", "Renaissance", "ClaimConnect", "RECS", "Inmediata", "AOS", "PostnTrack", "ITRANS", "Tesia", "MercuryDE", "ClaimX",
    "DentiCal", "EmdeonMedical", "Claimstream", "NHS", "EDS", "Ramq", "EdsMedical", "Lantek", "ITRANS2", "VyneDental",
];

const PREFS: [&str; 10] = [
    "ClaimReportComputerName",
    "ClaimReportReceiveInterval",
    "ClaimReportReceiveTime",
    "ClaimReportReceivedByService",
    "ClearinghouseDefaultDent",
    "ClearinghouseDefaultMed",
    "ClearinghouseDefaultEligibility",
    "SaveDXCSOAPAsXML",
    "SaveDXCAttachments",
    "SaveEDSAttachments",
];

fn load_prefs(s: &mut Session) -> Result<HashMap<String, String>> {
    let list = PREFS.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(",");
    let mut m = HashMap::new();
    for r in s.db.rows(&format!("SELECT PrefName, ValueString FROM preference WHERE PrefName IN ({list})"), ())? {
        m.insert(r[0].as_str(), r[1].as_str());
    }
    Ok(m)
}

#[derive(Clone, Debug, Default)]
pub struct ClearinghousesWindow {
    pub hq: Vec<Clearinghouse>,
    pub clinics_all: Vec<Clearinghouse>,
    pub prefs: HashMap<String, String>,
    pub report_computer: String,
    pub interval: String,
    pub time: TimeBox,
    pub radio_time: bool,
    pub by_service: bool,
    pub changed: bool,
}

impl ClearinghousesWindow {
    fn pref_long(&self, name: &str) -> i64 {
        pin_long(self.prefs.get(name).map(|x| x.as_str()).unwrap_or(""))
    }

    /// The grid: Description, Export Path, Format, Is Default, Payors.
    pub fn rows(&self) -> Vec<[String; 5]> {
        let (dent, med, elig) = (self.pref_long("ClearinghouseDefaultDent"), self.pref_long("ClearinghouseDefaultMed"), self.pref_long("ClearinghouseDefaultEligibility"));
        self.hq
            .iter()
            .map(|c| {
                let mut d = vec![];
                if dent == c.clearinghouse_num {
                    d.push("Dent");
                }
                if med == c.clearinghouse_num {
                    d.push("Med");
                }
                if elig == c.clearinghouse_num {
                    d.push("Elig");
                }
                [c.description.clone(), c.export_path.clone(), c.eformat.name().to_string(), d.join(","), c.payors.clone()]
            })
            .collect()
    }

    /// radioInterval_CheckedChanged.
    pub fn set_radio_time(&mut self, on: bool) {
        self.radio_time = on;
        if on {
            self.interval.clear();
            self.time.enabled = true;
        } else {
            self.time.text.clear();
            self.time.enabled = false;
            self.time.error = false;
        }
    }
}

/// Where a close of the list window stands: the question to ask, and the step to go on from after OK.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloseAsk {
    pub text: &'static str,
    pub next: u8,
}

impl Session {
    /// Setup > Clearinghouses: needs Setup.
    pub fn clearinghouses_open(&mut self) -> Result<ClearinghousesWindow> {
        self.require(EnumPermType::Setup)?;
        let prefs = load_prefs(self)?;
        let get = |n: &str| prefs.get(n).cloned().unwrap_or_default();
        let interval = conv_int(&get("ClaimReportReceiveInterval")).unwrap_or(0);
        let mut w = ClearinghousesWindow {
            report_computer: get("ClaimReportComputerName"),
            by_service: pin_bool(&get("ClaimReportReceivedByService")),
            ..Default::default()
        };
        if interval == 0 {
            w.radio_time = true;
            let t = crate::setup_prefs::pin_date_t(&get("ClaimReportReceiveTime"));
            w.time = TimeBox::new(t.map(crate::format::short_time).unwrap_or_else(|| "12:00 AM".into()), true);
        } else {
            w.interval = interval.to_string();
            w.time = TimeBox::new(String::new(), false);
        }
        w.prefs = prefs;
        self.clearinghouses_fill(&mut w)?;
        Ok(w)
    }

    pub fn clearinghouses_fill(&mut self, w: &mut ClearinghousesWindow) -> Result<()> {
        // The cache's short list (GetDeepCopy(true)) leaves out MercuryDE.
        w.hq = self.db.select::<Clearinghouse>("WHERE ClinicNum=0 ORDER BY Description", ())?;
        w.hq.retain(|c| c.comm_bridge != EclaimsCommBridge::MercuryDE);
        w.clinics_all = self.db.select::<Clearinghouse>("WHERE ClinicNum!=0 ORDER BY Description", ())?;
        w.prefs = load_prefs(self)?;
        Ok(())
    }

    fn ch_set_default(&mut self, w: &mut ClearinghousesWindow, sel: Option<usize>, name: &str, medical: Option<bool>) -> Result<()> {
        let Some(c) = sel.and_then(|i| w.hq.get(i)).cloned() else { return fail("Please select a row first.") };
        let med_format = c.eformat == ElectronicClaimFormat::x837_5010_med_inst;
        match medical {
            Some(false) if med_format => return fail("The selected clearinghouse must first be set to a dental e-claim format."),
            Some(true) if !med_format => return fail("The selected clearinghouse must first be set to the med/inst e-claim format."),
            _ => {}
        }
        let mut cache = load_prefs(self)?;
        let mut sv = Saver { s: self, cache: &mut cache };
        let mut invalid = false;
        if medical.is_some() && pin_long(&sv.cur("ClearinghouseDefaultEligibility")) == 0 && sv.long("ClearinghouseDefaultEligibility", c.clearinghouse_num)? {
            invalid = true;
        }
        if sv.long(name, c.clearinghouse_num)? {
            invalid = true;
        }
        if invalid {
            signal(self, InvalidType::Prefs)?;
        }
        self.clearinghouses_fill(w)
    }

    /// Set Default Dental.
    pub fn clearinghouses_default_dental(&mut self, w: &mut ClearinghousesWindow, sel: Option<usize>) -> Result<()> {
        self.ch_set_default(w, sel, "ClearinghouseDefaultDent", Some(false))
    }

    /// Set Default Medical.
    pub fn clearinghouses_default_medical(&mut self, w: &mut ClearinghousesWindow, sel: Option<usize>) -> Result<()> {
        self.ch_set_default(w, sel, "ClearinghouseDefaultMed", Some(true))
    }

    /// Set Default Eligibility.
    pub fn clearinghouses_default_eligibility(&mut self, w: &mut ClearinghousesWindow, sel: Option<usize>) -> Result<()> {
        self.ch_set_default(w, sel, "ClearinghouseDefaultEligibility", None)
    }

    /// Save: the report settings. Gives 24.3's restart notice when one is due; the window then closes (with
    /// clearinghouses_closing).
    pub fn clearinghouses_save(&mut self, w: &mut ClearinghousesWindow, today: NaiveDate) -> Result<Option<String>> {
        let comp = w.report_computer.trim();
        if comp.eq_ignore_ascii_case("localhost") || comp == "127.0.0.1" {
            return fail("Computer name to fetch new reports from cannot be localhost or 127.0.0.1 or any other loopback address.");
        }
        let minutes = if w.interval.is_empty() {
            0
        } else {
            match conv_int(&w.interval) {
                Some(v) => v,
                None => return fail("Please fix the check interval field."),
            }
        };
        if !w.radio_time && !(5..=60).contains(&minutes) {
            return fail("Report check interval must be between 5 and 60 inclusive.");
        }
        if w.radio_time && (w.time.text.is_empty() || !w.time.is_valid()) {
            return fail("Please enter a time to receive reports.");
        }
        let mut cache = load_prefs(self)?;
        let mut sv = Saver { s: self, cache: &mut cache };
        let mut restart = false;
        let mut invalid = false;
        if sv.string("ClaimReportComputerName", &w.report_computer)? {
            restart = true;
        }
        if sv.long("ClaimReportReceiveInterval", minutes as i64)? {
            invalid = true;
        }
        if w.radio_time {
            if sv.date_t("ClaimReportReceiveTime", w.time.pin(today))? {
                invalid = true;
            }
        } else if w.time.text.is_empty() && sv.date_t("ClaimReportReceiveTime", None)? {
            invalid = true;
        }
        if sv.bool("ClaimReportReceivedByService", w.by_service)? {
            if w.by_service {
                invalid = true;
            } else {
                restart = true;
            }
        }
        if invalid {
            signal(self, InvalidType::Prefs)?;
        }
        Ok(restart.then(|| "You will need to restart the program for changes to take effect.".to_string()))
    }

    /// FormClearinghouses_Closing from a step: Some(question) stops the close until answered (OK goes on from
    /// `next`, Cancel keeps the window open); None means the window closes. Step 0 starts.
    pub fn clearinghouses_closing(&mut self, w: &mut ClearinghousesWindow, step: u8) -> Result<Option<CloseAsk>> {
        let prefs = load_prefs(self)?;
        let long = |n: &str| pin_long(prefs.get(n).map(|x| x.as_str()).unwrap_or(""));
        if step == 0 && long("ClearinghouseDefaultDent") == 0 {
            return Ok(Some(CloseAsk { text: "A default clearinghouse should be set. Continue anyway?", next: 1 }));
        }
        if step <= 1 {
            if w.changed {
                signal(self, InvalidType::ClearHouses)?;
            }
            let dent = self.db.select::<Clearinghouse>("WHERE ClinicNum=0 AND ClearinghouseNum=?", (long("ClearinghouseDefaultDent"),))?;
            if dent.first().is_some_and(|c| c.eformat == ElectronicClaimFormat::x837_5010_med_inst) {
                return Ok(Some(CloseAsk { text: "The default dental clearinghouse should be set to a dental e-claim format.  Continue anyway?", next: 2 }));
            }
        }
        if step <= 2 {
            let med = self.db.select::<Clearinghouse>("WHERE ClinicNum=0 AND ClearinghouseNum=?", (long("ClearinghouseDefaultMed"),))?;
            if med.first().is_some_and(|c| c.eformat != ElectronicClaimFormat::x837_5010_med_inst) {
                return Ok(Some(CloseAsk { text: "The default medical clearinghouse should be set to a med/inst e-claim format.  Continue anyway?", next: 3 }));
            }
        }
        Ok(None)
    }

    /// After the window closes: the menu's Setup log entry.
    pub fn clearinghouses_closed(&mut self) -> Result<()> {
        setup_log(self, "Clearinghouses")
    }
}

// ---------- the clearinghouse window ----------

fn eclaims_bridge(b: i64) -> bool {
    [4, 17, 15, 9, 21, 14, 19].contains(&b) // ClaimConnect, EDS, Claimstream, ITRANS, ITRANS2, EmdeonMedical, EdsMedical
}

fn canada_bridge(b: i64) -> bool {
    [15, 9, 21].contains(&b)
}

/// One ERA choice: the value and its text.
pub type EraItem = (EraBehaviors, String);

#[derive(Clone, Debug, Default)]
pub struct ChEdit {
    pub is_new: bool,
    pub hq: Clearinghouse,
    pub hq_old: Clearinghouse,
    /// ClearinghouseCur as loaded (the HQ row; clinics are not offered).
    pub cur: Clearinghouse,
    pub description: String,
    pub isa02: String,
    pub isa04: String,
    pub isa05: String,
    pub isa07: String,
    pub isa08: String,
    pub isa15: String,
    pub gs03: String,
    pub separator_data: String,
    pub isa16: String,
    pub separator_segment: String,
    pub location_id: String,
    pub login_id: String,
    pub export_path: String,
    pub response_path: String,
    /// The format box's index; -1 when the stored value is outside the list.
    pub format: i64,
    pub bridge: i64,
    /// "The information below identifies the sender".
    pub sender_below: bool,
    pub sender_tin: String,
    pub sender_name: String,
    pub sender_telephone: String,
    pub modem_port: String,
    pub client_program: String,
    pub payors: String,
    pub era_items: Vec<EraItem>,
    pub era_sel: Option<usize>,
    pub era_enabled: bool,
    pub claim_export: bool,
    pub claim_export_enabled: bool,
    pub attach_send: bool,
    pub attach_send_enabled: bool,
    pub save_attachments: bool,
    pub save_attachments_visible: bool,
    pub save_dxc_soap: bool,
    pub save_dxc_soap_visible: bool,
}

impl ChEdit {
    /// FillListBoxEraBehavior, from the bridge box's choice and the loaded value.
    pub fn fill_era(&mut self) {
        let canada = canada_bridge(self.bridge);
        let mut list = vec![EraBehaviors::None, EraBehaviors::DownloadDoNotReceive, EraBehaviors::DownloadAndReceive];
        if !canada {
            list.remove(1);
        }
        self.era_sel = None;
        self.era_items = list
            .iter()
            .map(|&b| {
                let d = match b.0 {
                    0 => "Do Not Download ERAs",
                    1 => "Download ERAs, Do Not Auto Receive",
                    _ => "Download ERAs and Auto Receive",
                };
                let text = if canada {
                    d.replace("ERA", "EOB")
                } else if b == EraBehaviors::DownloadAndReceive {
                    "Download ERAs".into()
                } else {
                    d.into()
                };
                (b, text)
            })
            .collect();
        for (i, (b, _)) in self.era_items.iter().enumerate() {
            if *b == self.cur.is_era_download_allowed {
                self.era_sel = Some(i);
            }
        }
        if self.era_sel.is_none() && !canada && self.cur.is_era_download_allowed != EraBehaviors::None {
            self.era_sel = list.iter().position(|b| *b == EraBehaviors::DownloadAndReceive);
        }
    }

    /// comboCommBridge_SelectionChangeCommitted.
    pub fn set_bridge(&mut self, b: i64) {
        self.bridge = b;
        self.fill_era();
        let on = eclaims_bridge(b);
        self.era_enabled = on;
        self.claim_export_enabled = on;
    }

    /// The client program box's label.
    pub fn client_program_label(&self) -> &'static str {
        if self.bridge == EclaimsCommBridge::DentiCal.0 { "SFTP Host Name" } else { "Launch Client Program" }
    }

    /// radio_Click.
    pub fn set_sender_below(&mut self, below: bool) {
        self.sender_below = below;
        if below {
            self.sender_tin = self.cur.sender_tin.clone();
            self.sender_name = self.cur.sender_name.clone();
            self.sender_telephone = self.cur.sender_telephone.clone();
        } else {
            self.sender_tin.clear();
            self.sender_name.clear();
            self.sender_telephone.clear();
        }
    }

    /// checkAllowAttachSend_CheckedChanged.
    pub fn set_attach_send(&mut self, on: bool) {
        self.attach_send = on;
        if [4, 17].contains(&self.cur.comm_bridge.0) {
            self.save_attachments_visible = on;
        }
    }

    fn era_value(&self) -> EraBehaviors {
        self.era_sel.and_then(|i| self.era_items.get(i)).map(|x| x.0).unwrap_or_default()
    }

    /// ValidateFields' checks before the folder questions (the clinic is always HQ here).
    pub fn validate(&self) -> Result<()> {
        if self.format < 0 {
            return fail("Invalid Format.");
        }
        if self.bridge < 0 {
            return fail("Invalid Comm Bridge.");
        }
        let x12 = [1, 5, 6].contains(&self.format);
        if self.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        let quals = ["01", "14", "20", "27", "28", "29", "30", "33", "ZZ"];
        let hex2 = |t: &str| t.len() == 2 && t.chars().all(|c| c.is_ascii_hexdigit());
        if x12 {
            if self.isa02.chars().count() > 10 {
                return fail("ISA02 must be 10 characters or less.");
            }
            if self.isa04.chars().count() > 10 {
                return fail("ISA04 must be 10 characters or less.");
            }
            if self.isa05.is_empty() {
                return fail("ISA05 is required.");
            }
            if !quals.contains(&self.isa05.as_str()) {
                return fail("ISA05 is not valid.");
            }
            if self.isa07.is_empty() {
                return fail("ISA07 is required.");
            }
            if !quals.contains(&self.isa07.as_str()) {
                return fail("ISA07 not valid.");
            }
            if self.isa08.chars().count() < 2 {
                return fail("ISA08 not valid.");
            }
            if self.isa15 != "T" && self.isa15 != "P" {
                return fail("ISA15 not valid.");
            }
            if self.gs03.chars().count() < 2 {
                return fail("GS03 is required.");
            }
            if !self.separator_data.is_empty() && !hex2(&self.separator_data) {
                return fail("Data element separator must be a valid 2 digit hexadecimal number or blank.");
            }
            if !self.isa16.is_empty() && !hex2(&self.isa16) {
                return fail("Component element separator must be a valid 2 digit hexadecimal number or blank.");
            }
            if !self.separator_segment.is_empty() && !hex2(&self.separator_segment) {
                return fail("Segment terminator must be a valid 2 digit hexadecimal number or blank.");
            }
        }
        if self.isa08 == "0135WCH00" && self.sender_below {
            return fail("When using Emdeon, this software must be the sender.");
        }
        if x12 && self.sender_below {
            if self.sender_tin.chars().count() < 2 {
                return fail("Sender TIN is required.");
            }
            if self.sender_name.is_empty() {
                return fail("Sender Name is required.");
            }
            if !(self.sender_telephone.len() == 10 && self.sender_telephone.chars().all(|c| c.is_ascii_digit())) {
                return fail("Sender telephone must be 10 digits with no punctuation.");
            }
        }
        Ok(())
    }

    /// The folders ValidateFields offers to create, in order: (path name, folder).
    pub fn missing_folders(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![];
        if self.claim_export && !self.export_path.is_empty() && !std::path::Path::new(&self.export_path).is_dir() {
            v.push(("Export", self.export_path.clone()));
        }
        if !self.response_path.is_empty() && !std::path::Path::new(&self.response_path).is_dir() {
            v.push(("Report", self.response_path.clone()));
        }
        v
    }
}

/// CheckOrCreateDirectory after "Attempt to create?" Yes: Ok("Folder created.") or the "Continue anyway?" question.
pub fn create_folder(path: &str) -> std::result::Result<&'static str, String> {
    match std::fs::create_dir_all(path) {
        Ok(()) => Ok("Folder created."),
        Err(_) => Err(format!("Not able to create folder {path}.  Continue anyway?")),
    }
}

impl Session {
    /// The clearinghouse window for a row of the list, or a new one.
    pub fn clearinghouse_edit(&mut self, w: &ClearinghousesWindow, row: Option<usize>) -> Result<ChEdit> {
        let hq = match row {
            Some(i) => w.hq.get(i).cloned().unwrap_or_default(),
            None => Clearinghouse::default(),
        };
        let prefs = load_prefs(self)?;
        let cur = hq.clone();
        let bridge = if (0..BRIDGES.len() as i64).contains(&cur.comm_bridge.0) { cur.comm_bridge.0 } else { -1 };
        let format = if (0..FORMATS.len() as i64).contains(&cur.eformat.0) { cur.eformat.0 } else { -1 };
        // A new clearinghouse's fields are null in 24.3, so its SenderTIN=="" test fails: the sender radio starts on
        // "the information below".
        let below = row.is_none() || !cur.sender_tin.is_empty();
        let mut e = ChEdit {
            is_new: row.is_none(),
            hq_old: hq.clone(),
            hq,
            description: cur.description.clone(),
            isa02: cur.isa02.clone(),
            isa04: cur.isa04.clone(),
            isa05: cur.isa05.clone(),
            isa07: cur.isa07.clone(),
            isa08: cur.isa08.clone(),
            isa15: cur.isa15.clone(),
            gs03: cur.gs03.clone(),
            separator_data: cur.separator_data.clone(),
            isa16: cur.isa16.clone(),
            separator_segment: cur.separator_segment.clone(),
            location_id: cur.location_id.clone(),
            login_id: cur.login_id.clone(),
            export_path: cur.export_path.clone(),
            response_path: cur.response_path.clone(),
            format,
            bridge,
            sender_below: below,
            sender_tin: if below { cur.sender_tin.clone() } else { String::new() },
            sender_name: if below { cur.sender_name.clone() } else { String::new() },
            sender_telephone: if below { cur.sender_telephone.clone() } else { String::new() },
            modem_port: cur.modem_port.to_string(),
            client_program: cur.client_program.clone(),
            payors: cur.payors.clone(),
            era_enabled: true,
            claim_export: true,
            ..Default::default()
        };
        e.cur = cur.clone();
        e.fill_era();
        let b = cur.comm_bridge.0;
        if eclaims_bridge(b) {
            e.claim_export_enabled = true;
            e.claim_export = cur.is_claim_export_allowed;
        }
        let pref = |n: &str| pin_bool(prefs.get(n).map(|x| x.as_str()).unwrap_or(""));
        if b == 17 || b == 4 {
            e.attach_send_enabled = true;
            e.attach_send = cur.is_attachment_send_allowed;
            if b == 4 {
                e.save_attachments = pref("SaveDXCAttachments");
                e.save_dxc_soap_visible = true;
                e.save_dxc_soap = pref("SaveDXCSOAPAsXML");
            } else {
                e.save_attachments = pref("SaveEDSAttachments");
            }
            if e.attach_send {
                e.save_attachments_visible = true;
            }
        }
        Ok(e)
    }

    /// Save, after validate and the folder questions: writes the clearinghouse as 24.3 does. Gives the DentalXChange
    /// notice when 24.3 shows it.
    pub fn clearinghouse_save(&mut self, w: &mut ClearinghousesWindow, e: &mut ChEdit) -> Result<Option<String>> {
        e.validate()?;
        let era = e.era_value();
        let h = &mut e.hq;
        h.description = e.description.clone();
        h.isa02 = e.isa02.clone();
        h.isa04 = e.isa04.clone();
        h.isa05 = e.isa05.clone();
        h.sender_tin = e.sender_tin.clone();
        h.sender_name = e.sender_name.clone();
        h.sender_telephone = e.sender_telephone.clone();
        h.isa07 = e.isa07.clone();
        h.isa08 = e.isa08.clone();
        h.isa15 = e.isa15.clone();
        h.gs03 = e.gs03.clone();
        h.separator_data = e.separator_data.clone();
        h.isa16 = e.isa16.clone();
        h.separator_segment = e.separator_segment.clone();
        h.login_id = e.login_id.clone();
        h.export_path = e.export_path.clone();
        h.response_path = e.response_path.clone();
        h.eformat = ElectronicClaimFormat(e.format);
        h.comm_bridge = EclaimsCommBridge(e.bridge);
        h.modem_port = e.modem_port.trim().parse::<u8>().unwrap_or(0);
        h.client_program = e.client_program.clone();
        h.payors = e.payors.clone();
        h.is_claim_export_allowed = e.claim_export;
        h.is_era_download_allowed = era;
        h.is_attachment_send_allowed = e.attach_send;
        h.location_id = e.location_id.clone();
        let mut notice = None;
        if e.cur.comm_bridge == EclaimsCommBridge::ClaimConnect && e.cur.login_id != e.login_id {
            let pay_connect = self.db.rows("SELECT Enabled FROM program WHERE ProgName='PayConnect'", ())?.first().is_some_and(|r| r[0].as_i64() != 0);
            let ehg = self.db.pref("BillingUseElectronic")?.map(|v| pin_long(&v)) == Some(1);
            if pay_connect || ehg {
                notice = Some("ClaimConnect, PayConnect, and Electronic Billing credentials are usually all changed at the same time when using DentalXChange.".to_string());
            }
        }
        if e.is_new {
            let num = self.db.insert(&mut e.hq)?;
            let before = e.hq.clone();
            e.hq.hq_clearinghouse_num = num;
            self.db.update(&e.hq, &before)?;
        } else {
            self.db.update(&e.hq, &e.hq_old)?;
        }
        let mut cache = load_prefs(self)?;
        let mut sv = Saver { s: self, cache: &mut cache };
        let mut changed = sv.bool("SaveDXCSOAPAsXML", e.save_dxc_soap)?;
        if e.cur.comm_bridge == EclaimsCommBridge::ClaimConnect {
            changed |= sv.bool("SaveDXCAttachments", e.save_attachments)?;
        } else if e.cur.comm_bridge == EclaimsCommBridge::EDS {
            changed |= sv.bool("SaveEDSAttachments", e.save_attachments)?;
        }
        if changed {
            signal(self, InvalidType::Prefs)?;
        }
        w.changed = true;
        self.clearinghouses_fill(w)?;
        Ok(notice)
    }

    /// Delete (after "This clearinghouse will be deleted for all clinics.  Continue?").
    pub fn clearinghouse_delete(&mut self, w: &mut ClearinghousesWindow, e: &ChEdit) -> Result<()> {
        let num = e.hq.clearinghouse_num;
        self.db.execute("DELETE FROM clearinghouse WHERE ClearinghouseNum = ?", (num,))?;
        self.db.execute("DELETE FROM clearinghouse WHERE HqClearinghouseNum = ?", (num,))?;
        let prefs = load_prefs(self)?;
        let long = |n: &str| pin_long(prefs.get(n).map(|x| x.as_str()).unwrap_or(""));
        if long("ClearinghouseDefaultDent") == num {
            super::pref_update(self, "ClearinghouseDefaultDent", "0")?;
            signal(self, InvalidType::Prefs)?;
        }
        if long("ClearinghouseDefaultMed") == num {
            super::pref_update(self, "ClearinghouseDefaultMed", "0")?;
            signal(self, InvalidType::Prefs)?;
        }
        w.changed = true;
        self.clearinghouses_fill(w)
    }
}
