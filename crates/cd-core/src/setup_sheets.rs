//! Setup > Sheets: the internal and custom sheet lists, Copy, Duplicate, Delete, Import and Export, the defaults
//! window, and saving a sheet definition with its fields (24.3's SheetDefs.InsertOrUpdate and SheetFieldDefCrud.Sync).
//! The editor's model is in `edit`; the field names each sheet type offers are in `avail`.
pub mod avail;
pub mod edit;
pub mod fonts;
pub mod mobile;
pub mod xml;

use crate::{dotnet_sort, fail, security_log, Result, Session};
use cd_model::table::{Table, MIN_DATETIME};
use cd_model::{EnumPermType, InvalidType, SheetDef, SheetFieldDef, SheetFieldLayoutMode, SheetFieldType, SheetTypeEnum};
use chrono::Datelike;

/// A sheet definition with its fields.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub def: SheetDef,
    pub fields: Vec<SheetFieldDef>,
}

/// SheetInternalType: the internal sheets, in that enum's order, with whether the Sheets window lists them.
const INTERNAL: &[(&str, &str, bool)] = &[
    ("LabelPatientMail", include_str!("../assets/sheets/LabelPatientMail.xml"), true),
    ("LabelPatientLFAddress", include_str!("../assets/sheets/LabelPatientLFAddress.xml"), true),
    ("LabelPatientLFChartNumber", include_str!("../assets/sheets/LabelPatientLFChartNumber.xml"), true),
    ("LabelPatientLFPatNum", include_str!("../assets/sheets/LabelPatientLFPatNum.xml"), true),
    ("LabelPatientRadiograph", include_str!("../assets/sheets/LabelPatientRadiograph.xml"), true),
    ("LabelText", include_str!("../assets/sheets/LabelText.xml"), false),
    ("LabelCarrier", include_str!("../assets/sheets/LabelCarrier.xml"), true),
    ("LabelReferral", include_str!("../assets/sheets/LabelReferral.xml"), true),
    ("ReferralSlip", include_str!("../assets/sheets/ReferralSlip.xml"), true),
    ("LabelAppointment", include_str!("../assets/sheets/LabelAppointment.xml"), true),
    ("Rx", include_str!("../assets/sheets/Rx.xml"), true),
    ("Consent", include_str!("../assets/sheets/Consent.xml"), true),
    ("PatientLetter", include_str!("../assets/sheets/PatientLetter.xml"), true),
    ("PatientLetterTxFinder", include_str!("../assets/sheets/PatientLetterTxFinder.xml"), true),
    ("ReferralLetter", include_str!("../assets/sheets/ReferralLetter.xml"), true),
    ("RoutingSlip", include_str!("../assets/sheets/RoutingSlip.xml"), true),
    ("PatientRegistration", include_str!("../assets/sheets/PatientRegistration.xml"), true),
    ("FinancialAgreement", include_str!("../assets/sheets/FinancialAgreement.xml"), true),
    ("HIPAA", include_str!("../assets/sheets/HIPAA.xml"), true),
    ("MedicalHist", include_str!("../assets/sheets/MedicalHist.xml"), true),
    ("LabSlip", include_str!("../assets/sheets/LabSlip.xml"), true),
    ("ExamSheet", include_str!("../assets/sheets/ExamSheet.xml"), true),
    ("DepositSlip", include_str!("../assets/sheets/DepositSlip.xml"), true),
    ("Statement", include_str!("../assets/sheets/Statement.xml"), true),
    // MedLabResults is built in code and not listed; the defaults window never asks for it.
    ("TreatmentPlan", include_str!("../assets/sheets/TreatmentPlan.xml"), true),
    ("Screening", include_str!("../assets/sheets/Screening.xml"), true),
    ("PaymentPlan", include_str!("../assets/sheets/PaymentPlan.xml"), true),
    ("RxMulti", include_str!("../assets/sheets/RXMulti.xml"), true),
    ("ERA", include_str!("../assets/sheets/ERA.xml"), true),
    ("ERAGridHeader", include_str!("../assets/sheets/EraGridHeader.xml"), true),
    ("RxInstruction", include_str!("../assets/sheets/RxInstruction.xml"), true),
    ("PatientTransferCEMT", include_str!("../assets/sheets/PatientTransferCEMT.xml"), false),
    ("ChartModule", include_str!("../assets/sheets/ChartModuleStandardLayout.xml"), true),
    ("PatientDashboard", include_str!("../assets/sheets/PatientDashboard.xml"), false),
    ("PatientDashboardToothChart", include_str!("../assets/sheets/PatientDashboardToothChart.xml"), false),
    ("COVID19", include_str!("../assets/sheets/COVID19.xml"), true),
];

/// The image 24.3 keeps inside the program for "Patient Info.gif" fields.
pub const PATIENT_INFO_GIF: &[u8] = include_bytes!("../assets/sheets/patient_info.gif");

/// SheetsInternal.GetSheetDef: the internal sheet read from its XML, its lone line feeds in static text made CRLF,
/// RevID 1. The chart layout drops headquarters-only buttons unless `hq` (PrefC.IsODHQ or the distributor key).
pub fn internal_sheet(name: &str, hq: bool) -> Option<Sheet> {
    let (_, text, _) = INTERNAL.iter().find(|(n, _, _)| *n == name)?;
    let (mut s, _) = xml::parse(text).ok()?;
    for f in s.fields.iter_mut().filter(|f| f.field_type == SheetFieldType::StaticText) {
        f.field_value = crlf(&f.field_value);
    }
    s.def.rev_id = 1;
    if name == "ChartModule" && !hq {
        s.fields.retain(|f| !["ButtonErxAccess", "ButtonPhoneNums", "ButtonForeignKey", "ButtonUSAKey"].contains(&f.field_name.as_str()));
    }
    Some(s)
}

/// Regex.Replace(text, @"(?<!\r)\n", "\r\n").
pub fn crlf(text: &str) -> String {
    let mut o = String::with_capacity(text.len());
    let mut prev = '\0';
    for c in text.chars() {
        if c == '\n' && prev != '\r' {
            o.push('\r');
        }
        o.push(c);
        prev = c;
    }
    o
}

/// SheetsInternal.GetAllInternal ordered as the Sheets window orders it (by the type's name, stable).
pub fn internal_list(hq: bool) -> Vec<Sheet> {
    let mut v: Vec<Sheet> = INTERNAL.iter().filter(|x| x.2).filter_map(|x| internal_sheet(x.0, hq)).collect();
    v.sort_by(|a, b| crate::format::compare_codes(a.def.sheet_type.name(), b.def.sheet_type.name()).then(std::cmp::Ordering::Equal));
    // compare_codes breaks ties by case; type names never differ only by case, so the sort above is by name only.
    v
}

/// SheetsInternal.GetInternalType(sheetType) and GetSheetDef: None for the types it refuses.
pub fn internal_for_type(t: SheetTypeEnum, hq: bool) -> Option<Sheet> {
    let name = match t {
        SheetTypeEnum::Consent => "Consent",
        SheetTypeEnum::DepositSlip => "DepositSlip",
        SheetTypeEnum::ExamSheet => "ExamSheet",
        SheetTypeEnum::LabelAppointment => "LabelAppointment",
        SheetTypeEnum::LabelCarrier => "LabelCarrier",
        SheetTypeEnum::LabelReferral => "LabelReferral",
        SheetTypeEnum::LabSlip => "LabSlip",
        SheetTypeEnum::PatientLetter => "PatientLetter",
        SheetTypeEnum::PaymentPlan => "PaymentPlan",
        SheetTypeEnum::ReferralLetter => "ReferralLetter",
        SheetTypeEnum::ReferralSlip => "ReferralSlip",
        SheetTypeEnum::RoutingSlip => "RoutingSlip",
        SheetTypeEnum::Rx => "Rx",
        SheetTypeEnum::RxMulti => "RxMulti",
        SheetTypeEnum::RxInstruction => "RxInstruction",
        SheetTypeEnum::Screening => "Screening",
        SheetTypeEnum::Statement => "Statement",
        SheetTypeEnum::TreatmentPlan => "TreatmentPlan",
        SheetTypeEnum::ERA => "ERA",
        SheetTypeEnum::ERAGridHeader => "ERAGridHeader",
        SheetTypeEnum::ChartModule => "ChartModule",
        _ => return None,
    };
    internal_sheet(name, hq)
}

/// SheetDefs.IsDashboardType.
pub fn is_dashboard(t: SheetTypeEnum) -> bool {
    t == SheetTypeEnum::PatientDashboard || t == SheetTypeEnum::PatientDashboardWidget
}

/// SheetDefs.IsMobileAllowed.
pub fn is_mobile_allowed(t: SheetTypeEnum) -> bool {
    matches!(t, SheetTypeEnum::PatientForm | SheetTypeEnum::MedicalHistory | SheetTypeEnum::Consent | SheetTypeEnum::ExamSheet)
}

/// The type's description (GetDescription), as the Sheet Def window's list shows it.
pub fn type_description(t: SheetTypeEnum) -> &'static str {
    avail::TYPE_INFO.get(t.0 as usize).map_or("", |x| x.0)
}

/// SheetTypeAttribute.CanAutoSave.
pub fn can_auto_save(t: SheetTypeEnum) -> bool {
    avail::TYPE_INFO.get(t.0 as usize).is_some_and(|x| x.1)
}

/// Sheets.SheetTypeIsSinglePage.
pub fn is_single_page(t: SheetTypeEnum) -> bool {
    avail::TYPE_INFO.get(t.0 as usize).is_some_and(|x| x.3)
}

/// Whether one sheet type uses the chart module's layout modes (SheetLayoutAttribute.IsChartModule).
pub fn is_chart_module(t: SheetTypeEnum) -> bool {
    t == SheetTypeEnum::ChartModule
}

/// Field type names (SheetFieldType.GetDescription), as the duplicate-field message shows them.
pub fn field_type_description(t: SheetFieldType) -> &'static str {
    match t {
        SheetFieldType::InputField => "Input",
        SheetFieldType::CheckBox => "Check Box",
        SheetFieldType::SigBox => "Signature",
        SheetFieldType::ComboBox => "Combo Box",
        SheetFieldType::MobileHeader => "Header",
        SheetFieldType::SigBoxPractice => "Practice Signature",
        _ => t.name(),
    }
}

/// The Sheets window's two lists and whether the user may change anything.
pub struct SheetsWindow {
    pub internal: Vec<Sheet>,
    /// The type filter's items: the internal sheets' types, in their order.
    pub filter_types: Vec<SheetTypeEnum>,
    pub custom: Vec<SheetDef>,
    /// Security.IsAuthorized(Setup): New, Copy and Duplicate and the custom list.
    pub can_edit: bool,
    /// The window changed sheets: closing sends the Sheets signal.
    pub changed: bool,
}

impl SheetsWindow {
    /// The internal rows the filter shows (indexes into `internal`).
    pub fn internal_rows(&self, filter: &[SheetTypeEnum]) -> Vec<usize> {
        (0..self.internal.len()).filter(|i| filter.is_empty() || filter.contains(&self.internal[*i].def.sheet_type)).collect()
    }
    /// The custom rows the filter shows (indexes into `custom`).
    pub fn custom_rows(&self, filter: &[SheetTypeEnum]) -> Vec<usize> {
        (0..self.custom.len()).filter(|i| filter.is_empty() || filter.contains(&self.custom[*i].sheet_type)).collect()
    }
}

/// What a Copy or an Import ends with: the new sheet and a message to show, if any.
pub struct Added {
    pub sheet_def_num: i64,
    pub message: Option<String>,
}

impl Session {
    /// PrefC.IsODHQ or the distributor key: the chart layout keeps its headquarters buttons.
    pub fn sheets_hq(&mut self) -> Result<bool> {
        let b = |v: Option<String>| v.is_some_and(|s| s == "1" || s.eq_ignore_ascii_case("true"));
        Ok(b(self.db.pref("DockPhonePanelShow")?) || b(self.db.pref("DistributorKey")?))
    }

    /// FormSheetDefs_Load.
    pub fn sheets_window(&mut self) -> Result<SheetsWindow> {
        let can_edit = self.has_permission(EnumPermType::Setup)?;
        let hq = self.sheets_hq()?;
        let internal = internal_list(hq);
        let mut filter_types = vec![];
        for s in &internal {
            if !filter_types.contains(&s.def.sheet_type) {
                filter_types.push(s.def.sheet_type);
            }
        }
        let custom = self.sheets_custom()?;
        Ok(SheetsWindow { internal, filter_types, custom, can_edit, changed: false })
    }

    /// SheetDefs.GetDeepCopy without the dashboards (the cache's order: Description, SheetDefNum).
    pub fn sheets_custom(&mut self) -> Result<Vec<SheetDef>> {
        let all = self.db.select::<SheetDef>("ORDER BY Description, SheetDefNum", ())?;
        Ok(all.into_iter().filter(|d| !is_dashboard(d.sheet_type)).collect())
    }

    /// SheetDefs.GetSheetDef with GetFieldsAndParameters: images first, then every other field but parameters.
    pub fn sheet_load(&mut self, num: i64) -> Result<Option<Sheet>> {
        let Some(def) = self.db.select::<SheetDef>("WHERE SheetDefNum = ?", (num,))?.pop() else { return Ok(None) };
        // The cache's order: the whole table by SheetDefNum, sent as text as 24.3 sends it (ties come back in the
        // server's order).
        let cols: Vec<&str> = <SheetFieldDef as Table>::COLS.iter().map(|c| c.name).collect();
        let rows = self.db.rows_text(&format!("SELECT {} FROM sheetfielddef ORDER BY SheetDefNum", cols.join(",")))?;
        let mut all = vec![];
        for r in rows {
            let mut f = SheetFieldDef::default();
            for (i, v) in r.iter().enumerate() {
                f.set(i, v);
            }
            if f.sheet_def_num == num {
                all.push(f);
            }
        }
        let mut fields: Vec<SheetFieldDef> = all.iter().filter(|f| f.field_type == SheetFieldType::Image).cloned().collect();
        fields.extend(all.into_iter().filter(|f| f.field_type != SheetFieldType::Image && f.field_type != SheetFieldType::Parameter));
        Ok(Some(Sheet { def, fields }))
    }

    /// SheetDefs.InsertOrUpdate: a new sheet gets today's DateTCreated unless it is a copy of an old sheet without one;
    /// its fields are then synced (inserts first, in key order, then updates, then deletes).
    pub fn sheet_insert_or_update(&mut self, s: &mut Sheet, is_new: bool, old_duplicate: bool) -> Result<()> {
        if is_new {
            if !old_duplicate {
                s.def.date_t_created = self.db.now()?;
            }
            self.db.insert(&mut s.def)?;
        } else if let Some(old) = self.db.select::<SheetDef>("WHERE SheetDefNum = ?", (s.def.sheet_def_num,))?.pop() {
            self.db.update(&s.def, &old)?;
        }
        let num = s.def.sheet_def_num;
        for f in s.fields.iter_mut() {
            f.sheet_def_num = num;
        }
        self.sheet_fields_sync(&mut s.fields, num)
    }

    /// SheetFieldDefs.Sync / SheetFieldDefCrud.Sync. Sorts `fields` by key as 24.3 does (its List.Sort).
    fn sheet_fields_sync(&mut self, fields: &mut [SheetFieldDef], sheet_def_num: i64) -> Result<()> {
        let mut db_list = self.db.select::<SheetFieldDef>("WHERE SheetDefNum = ?", (sheet_def_num,))?;
        dotnet_sort::sort_by(fields, |a, b| a.sheet_field_def_num.cmp(&b.sheet_field_def_num));
        dotnet_sort::sort_by(&mut db_list, |a, b| a.sheet_field_def_num.cmp(&b.sheet_field_def_num));
        let (mut i, mut j) = (0, 0);
        let mut ins = vec![];
        let mut upd = vec![];
        let mut del = vec![];
        while i < fields.len() || j < db_list.len() {
            if i < fields.len() && j >= db_list.len() {
                ins.push(i);
                i += 1;
            } else if i >= fields.len() {
                del.push(db_list[j].sheet_field_def_num);
                j += 1;
            } else if fields[i].sheet_field_def_num < db_list[j].sheet_field_def_num {
                ins.push(i);
                i += 1;
            } else if fields[i].sheet_field_def_num > db_list[j].sheet_field_def_num {
                del.push(db_list[j].sheet_field_def_num);
                j += 1;
            } else {
                upd.push((i, j));
                i += 1;
                j += 1;
            }
        }
        for i in ins {
            self.db.insert(&mut fields[i])?;
        }
        for (i, j) in upd {
            self.db.update(&fields[i], &db_list[j])?;
        }
        if !del.is_empty() {
            let list: Vec<String> = del.iter().map(|n| n.to_string()).collect();
            self.db.execute(&format!("DELETE FROM sheetfielddef WHERE SheetFieldDefNum IN ({})", list.join(",")), ())?;
        }
        Ok(())
    }

    /// Copy: the internal sheet becomes a new custom sheet (RevID 1). The two medical history templates warn first.
    pub fn sheets_copy_internal(&mut self, w: &SheetsWindow, i: usize) -> Result<Added> {
        let Some(src) = w.internal.get(i) else { return fail("Please select an internal sheet from the list above first.") };
        let mut s = src.clone();
        s.def.rev_id = 1;
        self.sheet_insert_or_update(&mut s, true, false)?;
        let message = (s.def.sheet_type == SheetTypeEnum::MedicalHistory && (s.def.description == "Medical History New Patient" || s.def.description == "Medical History Update"))
            .then(|| "This is just a template, it may contain allergies and problems that do not exist in your setup.".to_string());
        Ok(Added { sheet_def_num: s.def.sheet_def_num, message })
    }

    /// Duplicate: the custom sheet with "2" added to its description; a sheet with no creation date keeps none.
    pub fn sheets_duplicate(&mut self, num: i64) -> Result<i64> {
        let Some(mut s) = self.sheet_load(num)? else { return fail("Please select a sheet from the list above first.") };
        s.def.description.push('2');
        let old = s.def.date_t_created.year() < 1880;
        self.sheet_insert_or_update(&mut s, true, old)?;
        Ok(s.def.sheet_def_num)
    }

    /// The editor's Delete after "Delete entire sheet?": SheetDefs.DeleteObject's in-use checks, then the rows, then
    /// the Setup log entry. An error is the message 24.3 shows.
    pub fn sheet_delete(&mut self, d: &SheetDef) -> Result<()> {
        let num = d.sheet_def_num;
        if is_chart_module(d.sheet_type) && self.sheets_pref_long("SheetsDefaultChartModule")? == num {
            return fail("This is the current Chart module default layout.\r\nPlease select a new default in Sheet Def Defaults first.");
        }
        let refs = self.db.rows("SELECT LName,FName FROM referral WHERE Slip = ?", (num,))?;
        if !refs.is_empty() {
            let names: Vec<String> = refs.iter().map(|r| format!("{} {}", r[1].as_str(), r[0].as_str())).collect();
            return fail(format!("SheetDef is already in use by referrals. Not allowed to delete. {}", names.join(", ")));
        }
        if !self.db.rows("SELECT AutomationNum FROM automation WHERE SheetDefNum = ?", (num,))?.is_empty() {
            return fail("SheetDef is in use by automation. Not allowed to delete.");
        }
        let labs = self.db.rows("SELECT Description FROM laboratory WHERE Slip = ?", (num,))?;
        if !labs.is_empty() {
            let names: Vec<String> = labs.iter().map(|r| r[0].as_str().to_string()).collect();
            return fail(format!("SheetDef is in use by laboratories. Not allowed to delete.\r\n{}", names.join(", ")));
        }
        for p in ["SheetsDefaultChartModule", "SheetsDefaultRx", "SheetsDefaultLimited", "SheetsDefaultStatement", "SheetsDefaultInvoice", "SheetsDefaultReceipt", "SheetsDefaultTreatmentPlan"] {
            if self.sheets_pref_long(p)? == num {
                return fail("SheetDef is in use as a default sheet. Not allowed to delete.");
            }
        }
        let clinics = self.db.rows(
            "SELECT ClinicNum FROM clinicpref WHERE ValueString = ? AND PrefName IN('SheetsDefaultRx','SheetsDefaultChartModule','SheetsDefaultTreatmentPlan') ",
            (num.to_string(),),
        )?;
        if !clinics.is_empty() {
            let mut abbrs = vec![];
            for r in &clinics {
                abbrs.push(self.sheets_clinic_abbr(r[0].as_i64())?);
            }
            return fail(format!("SheetDef is in use by clinics. Not allowed to delete.\r\n{}", abbrs.join(", ")));
        }
        let ecb = self.db.rows("SELECT EClipboardSheetDefNum,ClinicNum FROM eclipboardsheetdef WHERE SheetDefNum = ?", (num,))?;
        if !ecb.is_empty() {
            if self.sheets_has_clinics()? {
                let mut abbrs = vec![];
                for r in &ecb {
                    let a = self.sheets_clinic_abbr(r[1].as_i64())?;
                    abbrs.push(if a.is_empty() { "Default".to_string() } else { a });
                }
                return fail(format!("SheetDef is in use by eClipboard. Not allowed to delete.\r\n{}", abbrs.join(", ")));
            }
            return fail("SheetDef is in use by eClipboard. Not allowed to delete.");
        }
        self.db.execute("DELETE FROM grouppermission WHERE FKey = ? AND PermType = ?", (num, EnumPermType::DashboardWidget.0))?;
        self.db.execute("DELETE FROM sheetfielddef WHERE SheetDefNum = ?", (num,))?;
        self.db.execute("DELETE FROM sheetdef WHERE SheetDefNum = ?", (num,))?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, &format!("SheetDef {} was deleted.", d.description), 0)
    }

    fn sheets_pref_long(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0))
    }

    fn sheets_has_clinics(&mut self) -> Result<bool> {
        Ok(self.db.pref("EasyNoClinics")?.as_deref() != Some("1"))
    }

    fn sheets_clinic_abbr(&mut self, clinic_num: i64) -> Result<String> {
        Ok(self.db.rows("SELECT Abbr FROM clinic WHERE ClinicNum = ?", (clinic_num,))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default())
    }

    /// The Sheets window closed: the Sheets signal if it changed anything (FormSheetDefs_FormClosing).
    pub fn sheets_window_close(&mut self, w: &SheetsWindow) -> Result<()> {
        if w.changed {
            crate::setup_provs::signal(self, InvalidType::Sheets)?;
        }
        Ok(())
    }

    /// Export: the sheet as 24.3 writes it, and the images that have to be copied by hand (the paths of the sheet
    /// images folder, empty when images are kept in the database).
    pub fn sheet_export(&mut self, num: i64) -> Result<(String, Vec<String>)> {
        let Some(s) = self.sheet_load(num)? else { return fail("Please select a sheet from the list first.") };
        let folder = self.sheet_image_folder().unwrap_or_default();
        let images = s
            .fields
            .iter()
            .filter(|f| f.field_type == SheetFieldType::Image && f.field_name != "Patient Info.gif")
            .map(|f| crate::images::combine(&[&folder, &f.field_name]))
            .collect();
        Ok((xml::write(&s), images))
    }

    /// Import (FormSheetTools): the file's sheet as a new custom sheet. The message is 24.3's.
    pub fn sheet_import(&mut self, text: &str) -> Result<Added> {
        let Ok((mut s, seen)) = xml::parse(text) else { return fail("Invalid file format.") };
        if is_dashboard(s.def.sheet_type) {
            return fail(format!("Sheets of type '{}' cannot be imported from Sheets. Use Dashboard Setup instead.", type_description(s.def.sheet_type)));
        }
        for (f, c) in s.fields.iter_mut().zip(seen) {
            if c && f.item_color == 0 {
                f.item_color = BLACK;
            }
        }
        let old = s.def.date_t_created.year() < 1880;
        self.sheet_insert_or_update(&mut s, true, old)?;
        Ok(Added { sheet_def_num: s.def.sheet_def_num, message: Some("Imported.".into()) })
    }

    /// SheetUtil.GetImagePath: the A to Z folder's SheetImages folder (None when images are kept in the database).
    pub fn sheet_image_folder(&mut self) -> Result<String> {
        match self.image_storage()? {
            crate::images::Storage::LocalAtoZ(Some(p)) => Ok(crate::images::combine(&[&p, "SheetImages"])),
            crate::images::Storage::LocalAtoZ(None) => fail("Could not find the path for the AtoZ folder."),
            _ => fail("Not allowed because not using AtoZ folder"),
        }
    }

    /// Whether images are kept in the database (Image fields can't be added then).
    pub fn sheet_images_in_db(&mut self) -> Result<bool> {
        Ok(matches!(self.image_storage()?, crate::images::Storage::InDatabase))
    }
}

/// Color.Black.ToArgb().
pub const BLACK: i32 = -16777216;

/// The defaults window: each combo's sheets (the internal one first, as number 0) and its selection.
pub struct DefaultsWindow {
    pub combos: Vec<DefaultCombo>,
    pub label: DefaultCombo,
}

pub struct DefaultCombo {
    pub pref: &'static str,
    pub title: &'static str,
    pub items: Vec<(i64, String)>,
    pub sel: Option<usize>,
}

/// The defaults window's combos in its save order: (preference, label, sheet type).
pub const DEFAULTS: &[(&str, &str, SheetTypeEnum)] = &[
    ("SheetsDefaultInvoice", "Invoice", SheetTypeEnum::Statement),
    ("SheetsDefaultReceipt", "Receipt", SheetTypeEnum::Statement),
    ("SheetsDefaultLimited", "Limited", SheetTypeEnum::Statement),
    ("SheetsDefaultStatement", "Statements", SheetTypeEnum::Statement),
    ("SheetsDefaultRx", "Rx", SheetTypeEnum::Rx),
    ("SheetsDefaultChartModule", "Chart Layout", SheetTypeEnum::ChartModule),
    ("SheetsDefaultTreatmentPlan", "Treatment Plan", SheetTypeEnum::TreatmentPlan),
];

impl Session {
    /// FormSheetDefDefaults_Load (headquarters clinic only; this program has no clinic picker there yet).
    pub fn sheet_defaults(&mut self) -> Result<DefaultsWindow> {
        let hq = self.sheets_hq()?;
        let custom = self.db.select::<SheetDef>("ORDER BY Description, SheetDefNum", ())?;
        let mut combos = vec![];
        for (pref, title, t) in DEFAULTS {
            let mut items = vec![];
            if let Some(i) = internal_for_type(*t, hq) {
                items.push((0, format!("Internal - {}", i.def.description)));
            }
            for d in custom.iter().filter(|d| d.sheet_type == *t) {
                items.push((d.sheet_def_num, d.description.clone()));
            }
            let v = self.sheets_pref_long(pref)?;
            let sel = items.iter().position(|x| x.0 == v);
            combos.push(DefaultCombo { pref, title, items, sel });
        }
        let mut items = vec![(0, "Default".to_string())];
        for d in custom.iter().filter(|d| d.sheet_type == SheetTypeEnum::LabelPatient) {
            items.push((d.sheet_def_num, d.description.clone()));
        }
        let v = self.sheets_pref_long("LabelPatientDefaultSheetDefNum")?;
        let sel = Some(items.iter().position(|x| x.0 == v).unwrap_or(0));
        Ok(DefaultsWindow { combos, label: DefaultCombo { pref: "LabelPatientDefaultSheetDefNum", title: "Patient Label", items, sel } })
    }

    /// Save: each preference written (Prefs.Update writes even when unchanged, but only a change touches the row),
    /// then the label default, then the Prefs and ClinicPrefs signals.
    pub fn sheet_defaults_save(&mut self, w: &DefaultsWindow) -> Result<()> {
        for c in w.combos.iter().chain(std::iter::once(&w.label)) {
            let Some(i) = c.sel else { continue };
            let v = c.items[i].0.to_string();
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (v, c.pref))?;
        }
        crate::setup_provs::signal(self, InvalidType::Prefs)?;
        crate::setup_provs::signal(self, InvalidType::ClinicPrefs)
    }
}

/// A new sheet as the New button starts it.
pub fn new_sheet() -> SheetDef {
    SheetDef { font_name: "Microsoft Sans Serif".into(), font_size: 9.0, height: 1100, width: 850, page_count: 1, date_t_created: MIN_DATETIME, ..Default::default() }
}

/// SheetFieldDef's constructor with its defaults (black, left aligned, empty strings, new).
pub fn new_field(t: SheetFieldType, name: &str, value: &str, font_size: f32, font_name: &str, x: i32, y: i32, w: i32, h: i32) -> SheetFieldDef {
    SheetFieldDef {
        field_type: t,
        field_name: name.into(),
        field_value: value.into(),
        font_size,
        font_name: font_name.into(),
        x_pos: x,
        y_pos: y,
        width: w,
        height: h,
        item_color: BLACK,
        layout_mode: SheetFieldLayoutMode::Default,
        ..Default::default()
    }
}

/// What the properties window needs from the database.
pub struct PropsLists {
    /// Visible image categories (number, name), for the auto save override.
    pub image_cats: Vec<(i64, String)>,
    /// Some image category is marked for sheets to save into ('U'): the auto save boxes show.
    pub consider_auto_save: bool,
}

impl Session {
    /// The properties window's lists.
    pub fn sheet_props_lists(&mut self) -> Result<PropsLists> {
        let defs = self.db.select::<cd_model::Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cd_model::DefCat::ImageCats.0,))?;
        let consider_auto_save = defs.iter().any(|d| d.item_value.contains('U'));
        Ok(PropsLists { image_cats: defs.into_iter().map(|d| (d.def_num, d.item_name)).collect(), consider_auto_save })
    }

    /// EClipboardSheetDefs.IsSheetDefInUse.
    pub fn sheet_in_eclipboard(&mut self, num: i64) -> Result<bool> {
        Ok(!self.db.rows("SELECT EClipboardSheetDefNum FROM eclipboardsheetdef WHERE SheetDefNum = ?", (num,))?.is_empty())
    }

    /// The allergy and problem lists of the check box window and the auto note names of the input window.
    pub fn sheet_medical_lists(&mut self) -> Result<edit::MedicalLists> {
        let allergies = self.db.select::<cd_model::AllergyDef>("WHERE IsHidden = 0 ORDER BY Description", ())?.into_iter().map(|a| a.description).collect();
        let problems = self.db.select::<cd_model::DiseaseDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|d| d.disease_name).collect();
        let auto_notes = self.db.select::<cd_model::AutoNote>("ORDER BY AutoNoteName", ())?.into_iter().map(|a| (a.auto_note_num, a.auto_note_name)).collect();
        Ok(edit::MedicalLists { allergies, problems, auto_notes })
    }

    /// The image category names (for "PatImg:" rows).
    pub fn sheet_image_cat_names(&mut self) -> Result<Vec<(i64, String)>> {
        Ok(self.db.select::<cd_model::Def>("WHERE Category = ?", (cd_model::DefCat::ImageCats.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect())
    }

    /// The sheet images folder's files the image window lists (not .db, .doc or .pdf).
    pub fn sheet_image_files(&mut self) -> Result<Vec<String>> {
        let folder = self.sheet_image_folder()?;
        let mut v = vec![];
        if let Ok(rd) = std::fs::read_dir(&folder) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.ends_with("db") || n.ends_with("doc") || n.ends_with("pdf") || !e.path().is_file() {
                    continue;
                }
                v.push(n);
            }
        }
        v.sort();
        Ok(v)
    }
}

/// The properties window (FormSheetDef).
#[derive(Clone, Debug)]
pub struct Props {
    pub is_initial: bool,
    pub read_only: bool,
    pub description: String,
    pub sheet_type: Option<SheetTypeEnum>,
    pub font_name: String,
    pub font_size: String,
    pub width: String,
    pub height: String,
    pub landscape: bool,
    pub mobile: bool,
    pub bypass_lock: bool,
    pub auto_save: bool,
    pub auto_save_cat: i64,
    /// The fields the font reducer changes (None for a new sheet).
    pub fields: Option<Vec<SheetFieldDef>>,
    pub page_count: i32,
}

impl Props {
    pub fn open(d: &SheetDef, fields: Option<&[SheetFieldDef]>, is_initial: bool, read_only: bool) -> Props {
        Props {
            is_initial,
            read_only,
            description: d.description.clone(),
            sheet_type: if is_initial { None } else { Some(d.sheet_type) },
            font_name: d.font_name.clone(),
            font_size: xml::float_text(d.font_size),
            width: d.width.to_string(),
            height: d.height.to_string(),
            landscape: d.is_landscape,
            mobile: d.has_mobile_layout,
            bypass_lock: d.bypass_global_lock == cd_model::BypassLockStatus::BypassAlways,
            auto_save: d.auto_check_save_image,
            auto_save_cat: d.auto_check_save_image_doc_category,
            fields: fields.map(|f| f.to_vec()),
            page_count: d.page_count.max(1),
        }
    }

    /// SetHeightWidthMin: the height (width when landscape) can't go above the lowest field's top... as 24.3 computes
    /// it: the smallest field bottom over the page count; 10 with no fields.
    pub fn size_min(&self) -> (i32, i32) {
        let mut m = i32::MAX;
        for f in self.fields.iter().flatten() {
            m = m.min((f.y_pos + f.height) / self.page_count);
        }
        if m == i32::MAX {
            return (10, 10);
        }
        if self.landscape {
            (m, 10)
        } else {
            (10, m)
        }
    }

    /// The type list picked (listSheetType_SelectedIndexChanged on a new sheet): description, font and size defaults.
    pub fn pick_type(&mut self, t: SheetTypeEnum, start: &SheetDef, can_auto: bool) {
        self.sheet_type = Some(t);
        if !is_mobile_allowed(t) {
            self.mobile = false;
        }
        if !(can_auto && can_auto_save(t)) {
            self.auto_save = false;
            self.auto_save_cat = 0;
        }
        let from = match t {
            SheetTypeEnum::LabelCarrier | SheetTypeEnum::LabelPatient | SheetTypeEnum::LabelReferral => internal_sheet("LabelPatientMail", false).map(|s| s.def),
            SheetTypeEnum::ReferralSlip => internal_sheet("ReferralSlip", false).map(|s| s.def),
            _ => None,
        };
        if self.description.is_empty() {
            self.description = type_description(t).to_string();
        }
        let d = from.unwrap_or_else(|| start.clone());
        self.font_size = xml::float_text(d.font_size);
        self.width = d.width.to_string();
        self.height = d.height.to_string();
        self.landscape = d.is_landscape;
    }

    /// The font reducer: half a point off the sheet's font and every text field (2 is the least).
    pub fn reduce_font(&mut self) -> std::result::Result<(), String> {
        let Some(size) = edit::parse_font_size(&self.font_size) else { return Err("Font size is invalid.".into()) };
        if size < 2.5 {
            self.font_size = "2".into();
            return Ok(());
        }
        self.font_size = xml::float_text(size - 0.5);
        for f in self.fields.iter_mut().flatten() {
            if !matches!(f.field_type, SheetFieldType::InputField | SheetFieldType::OutputText | SheetFieldType::StaticText) {
                continue;
            }
            f.font_size = if f.font_size < 2.5 { 2.0 } else { f.font_size - 0.5 };
        }
        Ok(())
    }

    /// Save: Err is 24.3's message.
    pub fn save(&self, d: &mut SheetDef, can_auto: bool) -> std::result::Result<(), String> {
        let (wmin, hmin) = self.size_min();
        if !edit::valid_num(&self.width, wmin, 2000) || !edit::valid_num(&self.height, hmin, 2000) {
            return Err("Please fix data entry errors first.".into());
        }
        let Some(t) = self.sheet_type else { return Err("Please select a sheet type first.".into()) };
        if self.description.is_empty() {
            return Err("Description may not be blank.".into());
        }
        if t == SheetTypeEnum::ExamSheet && (self.description.contains(':') || self.description.contains(';')) {
            return Err("Description for an Exam Sheet may not contain a ':' or a ';'.".into());
        }
        if self.font_name.is_empty() {
            return Err("Please select a font name first.".into());
        }
        let size = edit::parse_font_size(&self.font_size).filter(|s| *s >= 2.0).ok_or_else(|| "Font size is invalid.".to_string())?;
        d.description = self.description.clone();
        d.sheet_type = t;
        d.bypass_global_lock = if self.bypass_lock { cd_model::BypassLockStatus::BypassAlways } else { cd_model::BypassLockStatus::NeverBypass };
        d.font_name = self.font_name.clone();
        d.font_size = size;
        d.width = self.width.trim().parse().unwrap_or(0);
        d.height = self.height.trim().parse().unwrap_or(0);
        d.is_landscape = self.landscape;
        d.has_mobile_layout = self.mobile;
        d.auto_check_save_image = can_auto && can_auto_save(t) && self.auto_save;
        d.auto_check_save_image_doc_category = self.auto_save_cat;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_internal_sheet_reads_and_writes_back() {
        let list = internal_list(false);
        assert_eq!(list.len(), 32, "the Sheets window lists 32 internal sheets");
        assert_eq!(list[0].def.sheet_type, SheetTypeEnum::ChartModule);
        for s in &list {
            let text = xml::write(s);
            let (back, seen) = xml::parse(&text).unwrap();
            assert_eq!(back.fields.len(), s.fields.len());
            assert!(seen.iter().all(|c| *c), "ItemColor is always written");
            // Reading normalizes line ends inside values (CRLF to LF), as XmlSerializer does.
            assert_eq!(xml::write(&back).replace("\r\n", "\n"), text.replace("\r\n", "\n"), "{} round trips", s.def.description);
        }
    }

    #[test]
    fn lone_line_feeds_become_crlf() {
        assert_eq!(crlf("a\nb\r\nc\n"), "a\r\nb\r\nc\r\n");
    }

    #[test]
    fn a_bad_file_is_refused() {
        assert!(xml::parse("<Foo/>").is_err());
        assert!(xml::parse("<SheetDef><SheetType>Nope</SheetType></SheetDef>").is_err());
        let (s, _) = xml::parse("<SheetDef><Description>A &amp; B</Description><Bogus/></SheetDef>").unwrap();
        assert_eq!((s.def.description.as_str(), s.def.page_count), ("A & B", 1));
    }
}
