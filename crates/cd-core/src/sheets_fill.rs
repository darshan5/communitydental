//! Sheets filled out for a patient: the patient Forms window (FormPatientForms), the sheet picker (FrmSheetPicker),
//! creating a sheet from its definition and filling its fields from the database (Sheets.CreateSheetFromSheetDef,
//! SheetFiller.FillFields, SheetUtil.CalculateHeights), and the fill window's checks, save and delete
//! (FormSheetFillEdit). Filled for patient forms, medical histories, consents, exam sheets and patient letters.
pub mod measure;
pub mod letters;
pub mod sig;
pub mod static_text;
pub mod import;
pub mod grids;
pub mod kiosk;
pub mod referral_letter;

use crate::format::{date_time, name_first, name_fl, short_date_raw, short_time};
use crate::setup_sheets::{self, internal_sheet};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDateTime};
use std::cmp::Ordering;

/// A row of the Forms window: a sheet, a document in a forms image category, or an eForm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormRow {
    pub kind: &'static str,
    pub date_time: NaiveDateTime,
    pub kiosk: String,
    pub description: String,
    pub image_cat: String,
    pub updated: NaiveDateTime,
    pub sheet_num: i64,
    pub doc_num: i64,
    pub eform_num: i64,
}

impl FormRow {
    pub fn cells(&self) -> Vec<String> {
        vec![self.kind.into(), date_time(self.date_time), self.kiosk.clone(), self.description.clone(), self.image_cat.clone(), date_time(self.updated)]
    }
}

/// FormPatientForms' columns.
pub const FORM_COLUMNS: &[(&str, f32)] = &[("Type", 60.0), ("Date/Time", 140.0), ("Kiosk", 55.0), ("Description", 190.0), ("Image Category", 120.0), ("Updated", 65.0)];

/// The window's sort (FillGrid): by date and time, or by description then date and time. Ties keep their order.
pub fn sort_forms(rows: &mut [FormRow], by_description: bool) {
    if by_description {
        rows.sort_by(|a, b| a.description.cmp(&b.description).then(a.date_time.cmp(&b.date_time)));
    } else {
        rows.sort_by(|a, b| a.date_time.cmp(&b.date_time));
    }
}

/// A sheet definition the picker offers: a custom one (its number) or an internal one (0).
#[derive(Clone, Debug)]
pub struct PickDef {
    pub sheet: setup_sheets::Sheet,
}

/// A signature box's state in the fill window.
#[derive(Clone, Debug, Default)]
pub struct SigState {
    /// The field it belongs to.
    pub field: usize,
    /// The strokes shown (decrypted, or drawn here).
    pub strokes: Vec<Vec<(f32, f32)>>,
    /// Changed (drawn or cleared) since the sheet was opened.
    pub changed: bool,
    /// A stored signature that no longer matches what it signed.
    pub invalid: bool,
}

/// A sheet open in the fill window.
#[derive(Clone, Debug, Default)]
pub struct Filled {
    pub sheet: Sheet,
    pub fields: Vec<SheetField>,
    /// The parameters (name, value) that are saved as Parameter rows (PatNum is part of the sheet).
    pub params: Vec<(String, String)>,
    pub is_new: bool,
    pub date_text: String,
    pub description: String,
    pub note: String,
    pub kiosk_text: String,
    pub sigs: Vec<SigState>,
    /// Signed sheets open locked until Unlock.
    pub locked: bool,
    /// Without SheetEdit for the sheet's date: viewing only.
    pub read_only: bool,
    pub can_delete: bool,
    /// The sheet's date and time when it was loaded, to notice another workstation's edits.
    pub loaded_edited: NaiveDateTime,
    /// For a referral slip: the referral attachment's provider (FillFields' refAttachProvNum), 0 for none.
    pub slip_prov: i64,
    /// The sheet's grids (its procedure grids) by field name, as drawn.
    pub grids: Vec<(String, crate::sheets_print::grid::Grid)>,
    /// A payment plan's sheet (Sign & Print): the plan and what its signature signs; not saved as a sheet.
    pub pay_plan: Option<crate::pay_plans::sheet::PpSheet>,
    /// A referral letter's tooth chart picture (the toothChartImg parameter: made with the letter, never saved).
    pub chart: Option<std::sync::Arc<image::RgbaImage>>,
    /// A referral letter's legend colors (the first five chart graphic colors) when it shows the legend.
    pub legend: Option<[[u8; 3]; 5]>,
}

/// EnumStaticTextField's names (a [name] that isn't one of these is left as typed).
const STATIC_ALL: &str = "activeAllergies activeProblems address age apptsAllFuture apptDateMonthSpelled apptModNote apptProcs apptProvNameFormal balTotal bal_0_30 bal_31_60 bal_61_90 balOver90 balInsEst balTotalMinusInsEst BillingType Birthdate carrierName carrier2Name carrierAddress carrier2Address carrierCityStZip carrier2CityStZip ChartNumber cityStateZip clinicDescription clinicAddress clinicCityStZip clinicPhone clinicPatDescription clinicPatAddress clinicPatCityStZip clinicPatPhone clinicCurDescription clinicCurAddress clinicCurCityStZip clinicCurPhone currentMedications DateFirstVisit dateLastAppt dateLastBW dateLastExam dateLastPanoFMX dateLastPerio dateLastProphy dateLastSrp dateOfLastSavedTP dateRecallDue dateTimeLastAppt dateTodayLong dateToday dueForBWYN dueForPanoYN Email famFinNote famFinUrgNote famPopups famRecallDue gender genderHeShe genderheshe genderHimHer genderhimher genderHimselfHerself genderhimselfherself genderHisHer genderhisher genderHisHers genderhishers guarantorHmPhone guarantorNameF guarantorNameFL guarantorNameL guarantorNamePref guarantorNameLF guarantorWirelessPhone guarantorWkPhone HmPhone insAnnualMax insDeductible insDeductibleUsed insEmployer insFeeSchedule insFreqBW insFreqExams insFreqPanoFMX insPending insPercentages insPlanGroupName insPlanGroupNumber insPlanNote insRemaining insSubBirthDate insSubNote insType insUsed ins2AnnualMax ins2Deductible ins2DeductibleUsed ins2Employer ins2FreqBW ins2FreqExams ins2FreqPanoFMX ins2Pending ins2Percentages ins2PlanGroupName ins2PlanGroupNumber ins2Remaining ins2Used medicalSummary MedUrgNote nameF nameFL nameFLFormal nameL nameLF nameMI namePref namePreferredOrFirst nextSchedApptDate nextSchedApptDateT nextSchedApptsFam patientPortalCredentials PatNum plannedAppointmentInfo practiceTitle premedicateYN priProvNameFormal recallInterval recallScheduledYN referredFrom referredTo salutation serviceNote siteDescription SSN subscriberID subscriberNameFL subscriber2NameFL timeNow tpResponsPartyAddress tpResponsPartyCityStZip tpResponsPartyNameFL treatmentNote treatmentPlanProcs treatmentPlanProcsPriority WirelessPhone WkPhone";

/// EnumStaticTextField's names in its order.
pub fn all_static_tags() -> Vec<&'static str> {
    STATIC_ALL.split(' ').collect()
}

/// The [name] tags of static text, in order (GetAllStaticTextFieldsForSheet), keeping only EnumStaticTextField names.
fn static_tags(fields: &[SheetField]) -> Vec<String> {
    let all: Vec<&str> = STATIC_ALL.split(' ').collect();
    let re = regex::Regex::new(r"\[(\w+)\]").unwrap();
    let mut v = vec![];
    for f in fields.iter().filter(|f| f.field_type == SheetFieldType::StaticText) {
        for c in re.captures_iter(&f.field_value) {
            let name = c[1].to_string();
            if all.contains(&name.as_str()) || name.chars().all(|c| c.is_ascii_digit()) {
                v.push(name);
            }
        }
    }
    v
}

/// What this port can't fill yet for a definition, as a message (None when it can).
pub fn unsupported(def: &setup_sheets::Sheet, in_db_images: bool) -> Option<String> {
    let t = def.def.sheet_type;
    if ![SheetTypeEnum::PatientForm, SheetTypeEnum::MedicalHistory, SheetTypeEnum::Consent, SheetTypeEnum::ExamSheet, SheetTypeEnum::PatientLetter, SheetTypeEnum::ReferralSlip, SheetTypeEnum::ReferralLetter, SheetTypeEnum::Screening].contains(&t) {
        return Some(format!("Filling {} sheets is not built yet in this program.", setup_sheets::type_description(t)));
    }
    let fields: Vec<SheetField> = def.fields.iter().map(field_from_def).collect();
    let missing: Vec<String> = static_tags(&fields).into_iter().filter(|n| static_text::STATIC_NOT_BUILT.contains(&n.as_str())).collect();
    if !missing.is_empty() {
        return Some(format!("This sheet uses static text fields that are not built yet in this program: [{}]", missing.join("], [")));
    }
    if fields.iter().any(|f| f.field_type == SheetFieldType::StaticText && f.field_value.contains("ExamSheet:")) && matches!(t, SheetTypeEnum::PatientLetter | SheetTypeEnum::ReferralLetter) {
        return Some("Exam sheet fields in letters are not built yet in this program.".into());
    }
    for f in &fields {
        let why = match f.field_type {
            SheetFieldType::Grid if !grids::PROC_GRIDS.contains(&f.field_name.as_str()) && !(t == SheetTypeEnum::ReferralLetter && f.field_name == referral_letter::COMPLETED_GRID) => Some("grids"),
            // Referral letters draw the tooth chart and its legend (DrawFieldSpecial); other special fields draw nothing there.
            SheetFieldType::Special if t != SheetTypeEnum::ReferralLetter => Some("special fields"),
            SheetFieldType::ScreenChart if t != SheetTypeEnum::Screening => Some("screening charts"),
            SheetFieldType::Image if f.field_name != "Patient Info.gif" && in_db_images => Some("images while images are stored in the database"),
            _ => None,
        };
        if let Some(w) = why {
            return Some(format!("Sheets with {w} are not built yet in this program."));
        }
    }
    None
}

/// CreateFieldList's copy of one field definition.
pub(crate) fn field_from_def(d: &SheetFieldDef) -> SheetField {
    SheetField {
        field_name: d.field_name.clone(),
        field_type: d.field_type,
        field_value: d.field_value.clone(),
        font_is_bold: d.font_is_bold,
        font_name: d.font_name.clone(),
        font_size: d.font_size,
        growth_behavior: d.growth_behavior,
        height: d.height,
        radio_button_value: d.radio_button_value.clone(),
        width: d.width,
        x_pos: d.x_pos,
        y_pos: d.y_pos,
        radio_button_group: d.radio_button_group.clone(),
        is_required: d.is_required,
        tab_order: d.tab_order,
        reportable_name: d.reportable_name.clone(),
        sheet_field_def_num: d.sheet_field_def_num,
        text_align: d.text_align,
        item_color: d.item_color,
        is_locked: d.is_locked,
        tab_order_mobile: d.tab_order_mobile,
        ui_label_mobile: d.ui_label_mobile.clone(),
        ui_label_mobile_radio_button: d.ui_label_mobile_radio_button.clone(),
        can_electronically_sign: d.can_electronically_sign,
        is_sig_prov_restricted: d.is_sig_prov_restricted,
        ..Default::default()
    }
}

pub(crate) fn is_sig(t: SheetFieldType) -> bool {
    t == SheetFieldType::SigBox || t == SheetFieldType::SigBoxPractice
}

/// SheetFields.FieldTypeSortOrder.
fn type_order(t: SheetFieldType) -> i64 {
    use SheetFieldType as T;
    match t {
        T::Image | T::PatImage => 0,
        T::Drawing => 1,
        T::Line | T::Rectangle => 2,
        T::Grid => 3,
        T::OutputText | T::InputField | T::StaticText => 4,
        T::CheckBox => 5,
        T::SigBox | T::SigBoxPractice => 6,
        _ => i32::MAX as i64,
    }
}

/// SheetFields.SortDrawingOrderLayers.
pub(crate) fn drawing_order(a: &SheetField, b: &SheetField) -> Ordering {
    type_order(a.field_type).cmp(&type_order(b.field_type)).then(a.y_pos.cmp(&b.y_pos))
}

/// SheetUtil.MoveAllDownBelowThis.
pub(crate) fn move_down_below(fields: &mut [SheetField], i: usize, amount: i32) {
    let y = fields[i].y_pos;
    for f in fields.iter_mut() {
        if f.y_pos > y {
            f.y_pos += amount;
        }
    }
}

fn intersects(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    b.0 < a.0 + a.2 && a.0 < b.0 + b.2 && b.1 < a.1 + a.3 && a.1 < b.1 + b.3
}

fn bounds(f: &SheetField) -> (i32, i32, i32, i32) {
    (f.x_pos, f.y_pos, f.width, f.height)
}

/// SheetUtil.MoveAllDownWhichIntersect.
pub(crate) fn move_down_intersect(fields: &mut [SheetField], i: usize, amount: i32) {
    let me = fields[i].clone();
    let mut cur = bounds(&me);
    cur.3 += amount + 1;
    let mut affected: Vec<usize> =
        (0..fields.len()).filter(|&j| j != i && me.y_pos < fields[j].y_pos && fields[j].field_type != SheetFieldType::Drawing && intersects(cur, bounds(&fields[j]))).collect();
    let mut k = 0;
    while k < affected.len() {
        let mut b = bounds(&fields[affected[k]]);
        b.3 += amount + 1;
        let add: Vec<usize> = (0..fields.len())
            .filter(|&j| {
                j != i
                    && me.y_pos < fields[j].y_pos
                    && fields[j].field_type != SheetFieldType::Drawing
                    && (intersects(bounds(&fields[j]), b) || affected.iter().any(|&a| fields[a].y_pos == fields[j].y_pos))
                    && !affected.contains(&j)
            })
            .collect();
        affected.extend(add);
        k += 1;
    }
    for a in affected {
        fields[a].y_pos += amount;
    }
}

/// Grows a text field to its text (FormSheetFillEdit.ResizeTextBox), moving the fields below.
pub fn resize_text(fields: &mut [SheetField], i: usize) {
    let f = &fields[i];
    let calc = measure::height(&f.field_value, &f.font_name, f.font_size, f.font_is_bold, f.width);
    if calc <= f.height {
        return;
    }
    let amount = calc - f.height;
    fields[i].height = calc;
    match fields[i].growth_behavior {
        GrowthBehaviorEnum::DownGlobal => move_down_below(fields, i, amount),
        GrowthBehaviorEnum::DownLocal => move_down_intersect(fields, i, amount),
        _ => {}
    }
}

/// SheetUtil.CalculateHeights for these sheet types (on screen): signature boxes split by a page break move to the
/// next page, text fields grow to their text. The fields end in drawing order.
fn calculate_heights(sheet: &Sheet, fields: &mut Vec<SheetField>, image_exists: &dyn Fn(&str) -> bool, grids: &[(String, crate::sheets_print::grid::Grid)]) {
    // OrderBy(YPos).ThenBy(XPos): stable.
    fields.sort_by(|a, b| a.y_pos.cmp(&b.y_pos).then(a.x_pos.cmp(&b.x_pos)));
    let (top, bottom) = (40, 60);
    for i in 0..fields.len() {
        let t = fields[i].field_type;
        if t == SheetFieldType::MobileHeader {
            continue;
        }
        if t == SheetFieldType::Image {
            if fields[i].field_name == "Patient Info.gif" || image_exists(&fields[i].field_name) {
                continue;
            }
            fields[i].height = 0;
        }
        let printable = sheet.height - top - bottom;
        if is_sig(t) && fields[i].height <= printable {
            let page = ((fields[i].y_pos - top) as f64 / printable as f64).ceil() as i32;
            let bottom_cur = bottom_cur_page(fields[i].y_pos, sheet, fields);
            if fields[i].y_pos <= bottom_cur && fields[i].y_pos + fields[i].height > bottom_cur {
                let y_new = page * printable + top + 1;
                let amount = y_new - fields[i].y_pos;
                move_down_below(fields, i, amount);
                fields[i].y_pos = y_new;
            }
        }
        if fields[i].growth_behavior == GrowthBehaviorEnum::None {
            continue;
        }
        let f = &fields[i];
        let calc = match t {
            SheetFieldType::Special => f.height,
            // CalculateGridHeightHelper: the grid's rows laid out from the field down (other grids keep their height).
            SheetFieldType::Grid => match grids.iter().find(|(n, _)| *n == f.field_name) {
                Some((_, g)) => g.sheet_rows(&g.row_heights(), f.y_pos, height_page(sheet), 40, 60).1,
                None => f.height,
            },
            _ => measure::height(&f.field_value, &f.font_name, f.font_size, f.font_is_bold, f.width),
        };
        if calc <= f.height {
            continue;
        }
        let amount = calc - f.height;
        fields[i].height = calc;
        match fields[i].growth_behavior {
            GrowthBehaviorEnum::DownLocal => move_down_intersect(fields, i, amount),
            GrowthBehaviorEnum::DownGlobal => move_down_below(fields, i, amount),
            _ => {}
        }
    }
    crate::dotnet_sort::sort_by(fields, drawing_order);
}

fn height_page(s: &Sheet) -> i32 {
    if s.is_landscape { s.width } else { s.height }
}

/// SheetPrinting.BottomCurPage with these sheet types' margins (40 top, 60 bottom).
fn bottom_cur_page(y: i32, sheet: &Sheet, fields: &[SheetField]) -> i32 {
    let hp = height_page(sheet);
    let last = fields.iter().map(|f| f.y_pos + f.height).max().unwrap_or(0);
    if last <= hp {
        return hp;
    }
    let mut r = hp - 60;
    while r < y {
        r += hp - 60 - 40;
    }
    r
}

/// Sheets.GetSignatureKey: the field values in key order, skipping blanks and signatures.
pub fn signature_key(fields_by_num: &[SheetField]) -> String {
    fields_by_num.iter().filter(|f| !f.field_value.is_empty() && !is_sig(f.field_type)).map(|f| f.field_value.as_str()).collect()
}

/// CompareSheetFieldNames for the inputMed fields: required first, then by the number in the name.
fn compare_med(a: &SheetField, b: &SheetField) -> Ordering {
    if a.is_required && !b.is_required {
        return Ordering::Less;
    }
    if !a.is_required && b.is_required {
        return Ordering::Greater;
    }
    let n = |f: &SheetField| f.field_name.get(8..).and_then(|x| x.trim().parse::<i32>().ok()).unwrap_or(0);
    n(a).cmp(&n(b))
}

impl Session {
    /// Sheets.GetPatientFormsTable: the patient's forms, sheets then documents then eForms, by date, kiosk order, time.
    pub fn patient_forms(&mut self, pat_num: i64) -> Result<Vec<FormRow>> {
        let consent = self.db.pref("PatientFormsShowConsent")?.as_deref() == Some("1");
        let mut types = vec![SheetTypeEnum::PatientForm.0, SheetTypeEnum::MedicalHistory.0];
        if consent {
            types.push(SheetTypeEnum::Consent.0);
        }
        let list: Vec<String> = types.iter().map(|t| t.to_string()).collect();
        let sheets = self.db.select::<Sheet>(&format!("WHERE IsDeleted = 0 AND PatNum = ? AND SheetType IN ({})", list.join(",")), (pat_num,))?;
        let mut rows = vec![];
        for s in sheets {
            rows.push(FormRow {
                kind: "Sheet",
                date_time: s.date_time_sheet,
                kiosk: if s.show_in_terminal == 0 { String::new() } else { s.show_in_terminal.to_string() },
                description: s.description,
                updated: s.date_t_sheet_edited,
                sheet_num: s.sheet_num,
                ..Default::default()
            });
        }
        let docs = self.db.rows(
            "SELECT DateCreated,DocCategory,DocNum,Description,document.DateTStamp FROM document,definition WHERE document.DocCategory=definition.DefNum AND PatNum = ? AND definition.ItemValue LIKE '%F%'",
            (pat_num,),
        )?;
        for d in docs {
            let cat = d[1].as_i64();
            let cat_name = self.db.select_one::<Def>(cat)?.map(|x| x.item_name).unwrap_or_default();
            rows.push(FormRow {
                kind: "Document",
                date_time: d[0].as_date_time(),
                description: d[3].as_str().to_string(),
                image_cat: cat_name,
                updated: d[4].as_date_time(),
                doc_num: d[2].as_i64(),
                ..Default::default()
            });
        }
        if self.db.has_table("eform") {
            for e in self.db.rows("SELECT EFormNum,DateTimeShown,Description,DateTEdited FROM eform WHERE PatNum = ?", (pat_num,))? {
                rows.push(FormRow {
                    kind: "eForm",
                    date_time: e[1].as_date_time(),
                    description: e[2].as_str().to_string(),
                    updated: e[3].as_date_time(),
                    eform_num: e[0].as_i64(),
                    ..Default::default()
                });
            }
        }
        rows.sort_by(|a, b| a.date_time.date().cmp(&b.date_time.date()).then(a.kiosk.cmp(&b.kiosk)).then(a.date_time.time().cmp(&b.date_time.time())));
        Ok(rows)
    }

    /// FrmSheetPicker for patient forms: the custom patient forms (or the four internal ones), then the medical
    /// histories (or the internal one) and, when the office shows them, the consents (or the internal one), by description.
    pub fn sheet_picker(&mut self) -> Result<Vec<PickDef>> {
        let hq = self.sheets_hq()?;
        let custom = self.db.select::<SheetDef>("ORDER BY Description, SheetDefNum", ())?;
        let load = |s: &mut Session, d: &SheetDef| -> Result<setup_sheets::Sheet> { Ok(s.sheet_load(d.sheet_def_num)?.unwrap_or(setup_sheets::Sheet { def: d.clone(), fields: vec![] })) };
        let of_type = |t: SheetTypeEnum| custom.iter().filter(|d| d.sheet_type == t).cloned().collect::<Vec<_>>();
        let internal = |name: &str| internal_sheet(name, hq).map(|sheet| PickDef { sheet });
        let mut list = vec![];
        let forms = of_type(SheetTypeEnum::PatientForm);
        if forms.is_empty() {
            list.extend(["PatientRegistration", "FinancialAgreement", "HIPAA", "COVID19"].iter().filter_map(|n| internal(n)));
        } else {
            for d in &forms {
                list.push(PickDef { sheet: load(self, d)? });
            }
        }
        let med = of_type(SheetTypeEnum::MedicalHistory);
        if med.is_empty() {
            list.extend(internal("MedicalHist"));
        } else {
            for d in &med {
                list.push(PickDef { sheet: load(self, d)? });
            }
        }
        if self.db.pref("PatientFormsShowConsent")?.as_deref() == Some("1") {
            let con = of_type(SheetTypeEnum::Consent);
            if con.is_empty() {
                list.extend(internal("Consent"));
            } else {
                for d in &con {
                    list.push(PickDef { sheet: load(self, d)? });
                }
            }
        }
        // OrderBy(Description): stable, by .NET's culture order.
        list.sort_by(|a, b| crate::format::compare_codes(&a.sheet.def.description, &b.sheet.def.description));
        Ok(list)
    }

    fn image_exists_fn(&mut self) -> Result<Box<dyn Fn(&str) -> bool>> {
        match self.sheet_image_folder() {
            Ok(folder) => Ok(Box::new(move |name: &str| std::path::Path::new(&crate::images::combine(&[&folder, name])).exists())),
            Err(_) => Ok(Box::new(|_: &str| false)),
        }
    }

    /// SheetUtil.CreateSheet then SheetFiller.FillFields and SheetUtil.CalculateHeights: a new sheet for the patient,
    /// not saved yet.
    pub fn sheet_create(&mut self, pick: &PickDef, pat_num: i64) -> Result<Filled> {
        self.sheet_create_with(pick, pat_num, None)
    }

    /// sheet_create with the procedures picked for its procedure grids (FormSheetProcSelect's ListProcNums parameter;
    /// None when the picker was cancelled, which leaves the grids empty).
    pub fn sheet_create_with_procs(&mut self, pick: &PickDef, pat_num: i64, procs: Option<&[i64]>) -> Result<Filled> {
        let params = procs.map(|p| vec![("ListProcNums".to_string(), p.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","))]).unwrap_or_default();
        self.sheet_create_params(pick, pat_num, params, 0)
    }

    /// sheet_create with the AptNum parameter set (for patient letters showing an appointment).
    pub(crate) fn sheet_create_with(&mut self, pick: &PickDef, pat_num: i64, apt_num: Option<i64>) -> Result<Filled> {
        let params = apt_num.map(|a| vec![("AptNum".to_string(), a.to_string())]).unwrap_or_default();
        self.sheet_create_params(pick, pat_num, params, 0)
    }

    /// The referral window's Slip: the referral's slip (or the internal one) for the patient, with the ReferralNum
    /// parameter, filled with the attachment's provider when it has one.
    pub fn sheet_create_referral_slip(&mut self, pat_num: i64, referral: &Referral, ref_attach_prov: i64) -> Result<Filled> {
        let hq = self.sheets_hq()?;
        let sheet = if referral.slip == 0 {
            setup_sheets::internal_sheet("ReferralSlip", hq)
        } else {
            self.sheet_load(referral.slip)?
        };
        let Some(sheet) = sheet else { return fail("The referral slip's sheet no longer exists.") };
        self.sheet_create_params(&PickDef { sheet }, pat_num, vec![("ReferralNum".into(), referral.referral_num.to_string())], ref_attach_prov)
    }

    pub(crate) fn sheet_create_params(&mut self, pick: &PickDef, pat_num: i64, params: Vec<(String, String)>, slip_prov: i64) -> Result<Filled> {
        let in_db = self.sheet_images_in_db()?;
        if let Some(m) = unsupported(&pick.sheet, in_db) {
            return fail(m);
        }
        let (mut f, pat) = self.sheet_new(pick, pat_num, params, slip_prov)?;
        self.fill_fields(&mut f, &pat)?;
        self.sheet_finish(&mut f)?;
        Ok(f)
    }

    /// Sheets.CreateSheetFromSheetDef: the new sheet for the patient (the patient's language's fields when the sheet
    /// has a translation for it, else the default ones), not filled yet.
    pub(crate) fn sheet_new(&mut self, pick: &PickDef, pat_num: i64, params: Vec<(String, String)>, slip_prov: i64) -> Result<(Filled, Patient)> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("The patient no longer exists.") };
        let d = &pick.sheet.def;
        let has_lang = pick.sheet.fields.iter().any(|f| f.language == pat.language);
        let fields: Vec<SheetField> = pick
            .sheet
            .fields
            .iter()
            .filter(|f| if has_lang { f.language == pat.language } else { f.language.trim().is_empty() })
            .map(field_from_def)
            .collect();
        let now = chrono::Local::now().naive_local();
        let now = now.with_nanosecond_zero();
        let sheet = Sheet {
            date_time_sheet: now,
            font_name: d.font_name.clone(),
            font_size: d.font_size,
            height: d.height,
            sheet_type: d.sheet_type,
            width: d.width,
            pat_num,
            description: d.description.clone(),
            is_landscape: d.is_landscape,
            is_multi_page: d.is_multi_page,
            sheet_def_num: d.sheet_def_num,
            has_mobile_layout: d.has_mobile_layout,
            rev_id: d.rev_id,
            ..Default::default()
        };
        Ok((Filled { sheet, fields, is_new: true, params, slip_prov, ..Default::default() }, pat))
    }

    /// After filling: SheetUtil.CalculateHeights and the fill window's Load.
    pub(crate) fn sheet_finish(&mut self, f: &mut Filled) -> Result<()> {
        let exists = self.image_exists_fn()?;
        let sheet = f.sheet.clone();
        f.grids = self.sheet_fill_grids(&f.fields, &f.params)?;
        if let Some(pp) = f.pay_plan.clone() {
            self.pay_plan_sheet_grids(f, &pp)?;
        }
        calculate_heights(&sheet, &mut f.fields, &*exists, &f.grids);
        self.prepare(f)
    }

    /// Sheets.GetSheet: a saved sheet with its fields (by key) and parameters, ready for the fill window.
    pub fn sheet_open(&mut self, sheet_num: i64) -> Result<Option<Filled>> {
        let Some(sheet) = self.db.select_one::<Sheet>(sheet_num)? else { return Ok(None) };
        let all = self.db.select::<SheetField>("WHERE SheetNum = ? ORDER BY SheetFieldNum", (sheet_num,))?;
        let params = all.iter().filter(|x| x.field_type == SheetFieldType::Parameter).map(|x| (x.field_name.clone(), x.field_value.clone())).collect();
        let mut f = Filled { sheet, fields: all, params, ..Default::default() };
        self.prepare(&mut f)?;
        Ok(Some(f))
    }

    /// FormPatientForms' Copy: the sheet again, dated now, with its signatures cleared, as a new sheet.
    pub fn sheet_copy(&mut self, sheet_num: i64) -> Result<Filled> {
        let Some(mut f) = self.sheet_open(sheet_num)? else { return fail("The selected sheet has been deleted by another workstation.") };
        f.sheet.date_time_sheet = chrono::Local::now().naive_local().with_nanosecond_zero();
        for x in f.fields.iter_mut() {
            if x.field_type == SheetFieldType::SigBox {
                x.field_value.clear();
            }
        }
        f.is_new = true;
        self.prepare(&mut f)?;
        Ok(f)
    }

    /// The fill window's Load: the boxes at the top, growth of text fields, signatures checked against their key,
    /// and what the user may do.
    fn prepare(&mut self, f: &mut Filled) -> Result<()> {
        if f.sheet.sheet_type == SheetTypeEnum::ReferralLetter && f.fields.iter().any(|x| x.field_type == SheetFieldType::Special && x.field_name == "toothChartLegend") {
            f.legend = Some(self.tp_legend_colors()?);
        }
        // Auto note references show the note's text.
        for x in f.fields.iter_mut() {
            if let Some(i) = x.field_value.find("AutoNoteNum:") {
                if let Ok(n) = x.field_value[i + 12..].trim().parse::<i64>() {
                    if let Some(a) = self.db.select_one::<AutoNote>(n)? {
                        x.field_value = a.main_text;
                    }
                }
            }
        }
        if f.grids.is_empty() {
            f.grids = self.sheet_fill_grids(&f.fields, &f.params)?;
        }
        f.date_text = format!("{} {}", short_date_raw(f.sheet.date_time_sheet.date()), short_time(f.sheet.date_time_sheet));
        f.description = f.sheet.description.clone();
        f.note = f.sheet.internal_note.clone();
        f.kiosk_text = if f.sheet.show_in_terminal > 0 { f.sheet.show_in_terminal.to_string() } else { String::new() };
        for i in 0..f.fields.len() {
            let x = &f.fields[i];
            if matches!(x.field_type, SheetFieldType::InputField | SheetFieldType::OutputText | SheetFieldType::StaticText)
                && matches!(x.growth_behavior, GrowthBehaviorEnum::DownGlobal | GrowthBehaviorEnum::DownLocal)
            {
                resize_text(&mut f.fields, i);
            }
        }
        let by_num = {
            let mut v = f.fields.clone();
            if v.iter().all(|x| x.sheet_field_num > 0) {
                v.sort_by_key(|x| x.sheet_field_num);
            }
            v
        };
        let key = signature_key(&by_num);
        f.sigs = vec![];
        for (i, x) in f.fields.iter().enumerate() {
            if !is_sig(x.field_type) {
                continue;
            }
            let mut s = SigState { field: i, ..Default::default() };
            if x.field_value.len() > 1 {
                if x.field_value.starts_with('1') {
                    s.invalid = true; // Topaz pad signatures aren't read here.
                } else {
                    match sig::decrypt(&key, &x.field_value[1..]) {
                        Some(p) => s.strokes = sig::strokes(&p),
                        None => s.invalid = true,
                    }
                }
            }
            f.sigs.push(s);
        }
        f.loaded_edited = f.sheet.date_t_sheet_edited;
        f.can_delete = true;
        if !f.is_new {
            let date = f.sheet.date_time_sheet.date();
            if f.sheet.pat_num != 0 && self.require_dated(EnumPermType::SheetDelete, date, 0, -1.0).is_err() {
                f.can_delete = false;
            }
            if self.require_dated(EnumPermType::SheetEdit, date, 0, -1.0).is_err() {
                f.read_only = true;
                return Ok(());
            }
            f.locked = f.fields.iter().any(|x| is_sig(x.field_type) && x.field_value.len() > 1);
        }
        Ok(())
    }

    /// SheetFiller.FillFields for these types, then the static text replacements.
    fn fill_fields(&mut self, f: &mut Filled, pat: &Patient) -> Result<()> {
        let today = chrono::Local::now().date_naive();
        match f.sheet.sheet_type {
            SheetTypeEnum::PatientForm => self.fill_patient_form(f, pat)?,
            SheetTypeEnum::MedicalHistory => self.fill_medical_history(f, pat)?,
            SheetTypeEnum::Consent => {
                for x in f.fields.iter_mut() {
                    match x.field_name.as_str() {
                        "patient.nameFL" => x.field_value = name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                        "dateTime.Today" => x.field_value = short_date_raw(today),
                        _ => {}
                    }
                }
            }
            SheetTypeEnum::PatientLetter => {
                let p = |s: &mut Session, n: &str| -> Result<String> { Ok(s.db.pref(n)?.unwrap_or_default()) };
                let (title, a1, a2, city, st, zip) =
                    (p(self, "PracticeTitle")?, p(self, "PracticeAddress")?, p(self, "PracticeAddress2")?, p(self, "PracticeCity")?, p(self, "PracticeST")?, p(self, "PracticeZip")?);
                let prov = self.formal_name(pat.pri_prov)?;
                for x in f.fields.iter_mut() {
                    match x.field_name.as_str() {
                        "PracticeTitle" => x.field_value = title.clone(),
                        "PracticeAddress" => x.field_value = if a2.is_empty() { a1.clone() } else { format!("{a1}\r\n{a2}") },
                        "practiceCityStateZip" => x.field_value = format!("{city}, {st}  {zip}"),
                        "patient.nameFL" => x.field_value = name_fl_formal(pat),
                        "patient.address" => x.field_value = if pat.address2.is_empty() { pat.address.clone() } else { format!("{}\r\n{}", pat.address, pat.address2) },
                        "patient.cityStateZip" => x.field_value = format!("{}, {} {}", pat.city, pat.state, pat.zip),
                        "today.DayDate" => x.field_value = format!("{}, {}", today.format("%A"), short_date_raw(today)),
                        "patient.salutation" => x.field_value = format!("Dear {}:", salutation(pat)),
                        "patient.priProvNameFL" => x.field_value = prov.clone(),
                        _ => {}
                    }
                }
            }
            SheetTypeEnum::ReferralSlip => self.fill_referral_slip(f, pat)?,
            SheetTypeEnum::ReferralLetter => self.fill_referral_letter(f, pat)?,
            SheetTypeEnum::ExamSheet => {
                let prov = self.formal_name(pat.pri_prov)?;
                let race = if f.fields.iter().any(|x| x.field_name == "Race") { self.race_old(pat.pat_num)?.name() } else { "" };
                let dt = date_time(f.sheet.date_time_sheet);
                for x in f.fields.iter_mut() {
                    match x.field_name.as_str() {
                        "Birthdate" => x.field_value = short_date_raw(pat.birthdate),
                        "FName" => x.field_value = pat.f_name.clone(),
                        "Gender" if x.radio_button_value == pat.gender.name() => x.field_value = "X".into(),
                        "LName" => x.field_value = pat.l_name.clone(),
                        "MiddleI" => x.field_value = pat.middle_i.clone(),
                        "patient.priProvNameFL" => x.field_value = prov.clone(),
                        "Preferred" => x.field_value = pat.preferred.clone(),
                        "Race" if x.radio_button_value == race => x.field_value = "X".into(),
                        "sheet.DateTimeSheet" => x.field_value = dt.clone(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        self.replace_static(f, pat)?;
        self.fill_patient_images(f, pat)
    }

    /// FillPatientImages: each patient image field gets the newest unmounted document of its category (FieldName) or
    /// the newest mount of it ("MountNum:n"), whichever was made later; blank when the patient has neither.
    pub(crate) fn fill_patient_images_pub(&mut self, f: &mut Filled, pat: &Patient) -> Result<()> {
        self.fill_patient_images(f, pat)
    }

    fn fill_patient_images(&mut self, f: &mut Filled, pat: &Patient) -> Result<()> {
        if !f.fields.iter().any(|x| x.field_type == SheetFieldType::PatImage) {
            return Ok(());
        }
        let docs = self.db.select::<Document>("WHERE PatNum = ? ORDER BY DateCreated", (pat.pat_num,))?;
        let mounts = self.db.select::<Mount>("WHERE PatNum = ? ORDER BY DateCreated", (pat.pat_num,))?;
        for x in f.fields.iter_mut().filter(|x| x.field_type == SheetFieldType::PatImage) {
            x.field_value.clear();
            let cat: i64 = x.field_name.trim().parse().unwrap_or(0);
            let doc = docs.iter().filter(|d| d.doc_category == cat && d.mount_item_num == 0).last();
            let mount = mounts.iter().filter(|m| m.doc_category == cat).last();
            x.field_value = match (doc, mount) {
                (Some(d), Some(m)) if d.date_created > m.date_created => d.doc_num.to_string(),
                (Some(_), Some(m)) => format!("MountNum:{}", m.mount_num),
                (Some(d), None) => d.doc_num.to_string(),
                (None, Some(m)) => format!("MountNum:{}", m.mount_num),
                (None, None) => String::new(),
            };
        }
        Ok(())
    }

    /// PatientRaces.GetPatientRaceOldFromPatientRaces: the old single race from the patient's race rows (by the
    /// hierarchical codes of their CDC race codes).
    fn race_old(&mut self, pat_num: i64) -> Result<PatientRaceOld> {
        let codes: Vec<String> = self
            .db
            .rows("SELECT COALESCE(c.HeirarchicalCode,'') FROM patientrace r LEFT JOIN cdcrec c ON c.CdcrecCode=r.CdcrecCode WHERE r.PatNum=?", (pat_num,))?
            .iter()
            .map(|r| r[0].as_str())
            .collect();
        if codes.is_empty() {
            return Ok(PatientRaceOld::Unknown);
        }
        let any = |p: &str| codes.iter().any(|c| c == p || c.starts_with(&format!("{p}.")));
        let hispanic = any("E1");
        Ok(if any("R5") {
            if hispanic { PatientRaceOld::HispanicLatino } else { PatientRaceOld::White }
        } else if any("R3") {
            if hispanic { PatientRaceOld::BlackHispanic } else { PatientRaceOld::AfricanAmerican }
        } else if codes.iter().any(|c| c == "R4") {
            PatientRaceOld::Aboriginal
        } else if any("R1") {
            PatientRaceOld::AmericanIndian
        } else if any("R2") {
            PatientRaceOld::Asian
        } else if any("R4") {
            PatientRaceOld::HawaiiOrPacIsland
        } else if codes.iter().any(|c| c == "R9") {
            PatientRaceOld::Other
        } else {
            PatientRaceOld::Unknown
        })
    }

    /// SheetFiller.FillFieldsForReferralSlip.
    fn fill_referral_slip(&mut self, f: &mut Filled, pat: &Patient) -> Result<()> {
        let today = chrono::Local::now().date_naive();
        let ref_num: i64 = f.params.iter().find(|(n, _)| n == "ReferralNum").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
        let refer = self.db.select_one::<Referral>(ref_num)?;
        let default_prov = if pat.pri_prov != 0 { pat.pri_prov } else { self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0) };
        let prov = self.formal_name_mi(if f.slip_prov > 0 { f.slip_prov } else { default_prov })?;
        for x in f.fields.iter_mut() {
            let n = x.field_name.as_str();
            if n.starts_with("referral.") {
                let Some(r) = &refer else { continue };
                match n {
                    "referral.nameFL" => x.field_value = crate::referrals::referral_name_fl(r),
                    "referral.address" => x.field_value = if r.address2.is_empty() { r.address.clone() } else { format!("{}\r\n{}", r.address, r.address2) },
                    "referral.cityStateZip" => x.field_value = format!("{}, {} {}", r.city, r.st, r.zip),
                    "referral.phone" => x.field_value = if r.telephone.chars().count() == 10 { crate::setup_provs::phone_reformat(&r.telephone) } else { String::new() },
                    "referral.phone2" => x.field_value = r.phone2.clone(),
                    _ => {}
                }
                continue;
            }
            if n.starts_with("patient.") {
                match n {
                    "patient.nameFL" => x.field_value = name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                    "patient.WkPhone" => x.field_value = pat.wk_phone.clone(),
                    "patient.HmPhone" => x.field_value = pat.hm_phone.clone(),
                    "patient.WirelessPhone" => x.field_value = pat.wireless_phone.clone(),
                    "patient.address" => x.field_value = if pat.address2.is_empty() { pat.address.clone() } else { format!("{}\r\n{}", pat.address, pat.address2) },
                    "patient.cityStateZip" => x.field_value = format!("{}, {} {}", pat.city, pat.state, pat.zip),
                    "patient.provider" => x.field_value = prov.clone(),
                    _ => {}
                }
                continue;
            }
            if n == "dateTime.Today" {
                x.field_value = short_date_raw(today);
            }
        }
        Ok(())
    }

    /// Providers.GetFormalName(provNum): First Last, Suffix.
    pub(crate) fn formal_name(&mut self, prov_num: i64) -> Result<String> {
        Ok(match self.db.select_one::<Provider>(prov_num)? {
            Some(p) if p.suffix.is_empty() => format!("{} {}", p.f_name, p.l_name),
            Some(p) => format!("{} {}, {}", p.f_name, p.l_name, p.suffix),
            None => String::new(),
        })
    }

    /// Provider.GetFormalName() (the instance method, with the middle initial): First M. Last, Suffix.
    pub(crate) fn formal_name_mi(&mut self, prov_num: i64) -> Result<String> {
        Ok(match self.db.select_one::<Provider>(prov_num)? {
            Some(p) => {
                let mut v = format!("{} {}", p.f_name, p.mi);
                if p.mi.chars().count() == 1 {
                    v += ".";
                }
                if !p.mi.is_empty() {
                    v += " ";
                }
                v += &p.l_name;
                if !p.suffix.is_empty() {
                    v += &format!(", {}", p.suffix);
                }
                v
            }
            None => String::new(),
        })
    }

    fn fill_patient_form(&mut self, f: &mut Filled, pat: &Patient) -> Result<()> {
        let family = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY (PatNum <> Guarantor), Birthdate", (pat.guarantor,))?;
        let plans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat.pat_num,))?;
        let mut ins: Vec<Option<(InsSub, InsPlan, Carrier)>> = vec![];
        for pp in plans.iter().take(2) {
            let sub = self.db.select_one::<InsSub>(pp.ins_sub_num)?.unwrap_or_default();
            let plan = self.db.select_one::<InsPlan>(sub.plan_num)?;
            ins.push(match plan {
                Some(p) => {
                    let c = self.db.select_one::<Carrier>(p.carrier_num)?.unwrap_or_default();
                    Some((sub, p, c))
                }
                None => None,
            });
        }
        self.patient_note_rows(pat.pat_num, pat.guarantor)?;
        let note = self.db.select_one::<PatientNote>(pat.pat_num)?.unwrap_or_default();
        let employer = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Employer>(n)?.map(|e| e.emp_name).unwrap_or_default()) };
        let emp: Vec<String> = {
            let mut v = vec![];
            for i in &ins {
                v.push(match i {
                    Some((_, p, _)) => employer(self, p.employer_num)?,
                    None => String::new(),
                });
            }
            v
        };
        let mut sub_names = vec![];
        for i in &ins {
            sub_names.push(match i {
                Some((s, _, _)) => match family.iter().find(|p| p.pat_num == s.subscriber) {
                    Some(p) => name_first(&p.f_name, &p.preferred),
                    None => self.db.select_one::<Patient>(s.subscriber)?.map(|p| name_first(&p.f_name, &p.preferred)).unwrap_or_default(),
                },
                None => String::new(),
            });
        }
        let referred = {
            let mut name = None;
            for r in self.db.select::<RefAttach>("WHERE PatNum = ? ORDER BY ItemOrder", (pat.pat_num,))? {
                if r.ref_type == ReferralType::RefFrom {
                    if let Some(x) = self.db.select_one::<Referral>(r.referral_num)? {
                        name = Some(referral_name_fl(&x));
                        break;
                    }
                }
            }
            name
        };
        let same = family.iter().all(|p| {
            p.hm_phone == pat.hm_phone && p.address == pat.address && p.address2 == pat.address2 && p.city == pat.city && p.state == pat.state && p.zip == pat.zip
        });
        let get = |k: usize| ins.get(k).and_then(|x| x.as_ref());
        for x in f.fields.iter_mut() {
            let name = x.field_name.clone();
            let rb = x.radio_button_value.clone();
            let set = |x: &mut SheetField, v: String| x.field_value = v;
            match name.as_str() {
                "Address" => set(x, pat.address.clone()),
                "Address2" => set(x, pat.address2.clone()),
                "addressAndHmPhoneIsSameEntireFamily" if same => set(x, "X".into()),
                "Birthdate" => set(x, short_date_raw(pat.birthdate)),
                "City" => set(x, pat.city.clone()),
                "Email" => set(x, pat.email.clone()),
                "FName" => set(x, pat.f_name.clone()),
                "Gender" if rb == pat.gender.name() => set(x, "X".into()),
                "HmPhone" => set(x, pat.hm_phone.clone()),
                "ICEName" => set(x, note.ice_name.clone()),
                "ICEPhone" => set(x, note.ice_phone.clone()),
                "LName" => set(x, pat.l_name.clone()),
                "MiddleI" => set(x, pat.middle_i.clone()),
                "Position" if pat.position.name() == rb => set(x, "X".into()),
                "PreferConfirmMethod" if pat.prefer_confirm_method.name() == rb => set(x, "X".into()),
                "PreferContactMethod" if pat.prefer_contact_method.name() == rb => set(x, "X".into()),
                "PreferRecallMethod" if pat.prefer_recall_method.name() == rb => set(x, "X".into()),
                "Preferred" => set(x, pat.preferred.clone()),
                "referredFrom" => {
                    if let Some(n) = &referred {
                        set(x, n.clone());
                    }
                }
                "SSN" => set(x, if pat.ssn.len() == 9 { format!("{}-{}-{}", &pat.ssn[0..3], &pat.ssn[3..5], &pat.ssn[5..9]) } else { pat.ssn.clone() }),
                "State" => set(x, pat.state.clone()),
                "StudentStatus" => {
                    let s = pat.student_status.as_str();
                    if (s == "F" && rb == "Fulltime") || ((s == "N" || s.is_empty()) && rb == "Nonstudent") || (s == "P" && rb == "Parttime") {
                        set(x, "X".into());
                    }
                }
                "WirelessPhone" => set(x, pat.wireless_phone.clone()),
                "wirelessCarrier" => set(x, String::new()),
                "WkPhone" => set(x, pat.wk_phone.clone()),
                "Zip" => set(x, pat.zip.clone()),
                _ => {
                    for k in 0..2 {
                        let p = format!("ins{}", k + 1);
                        let Some(rest) = name.strip_prefix(&p) else { continue };
                        match rest {
                            "Relat" => {
                                if plans.len() > k && plans[k].relationship.name() == rb {
                                    set(x, "X".into());
                                }
                            }
                            _ => {
                                let Some((sub, plan, carrier)) = get(k) else { continue };
                                match rest {
                                    "CarrierName" => set(x, carrier.carrier_name.clone()),
                                    "CarrierPhone" => set(x, carrier.phone.clone()),
                                    "EmployerName" => set(x, emp[k].clone()),
                                    "GroupName" => set(x, plan.group_name.clone()),
                                    "GroupNum" => set(x, plan.group_num.clone()),
                                    "SubscriberID" => set(x, sub.subscriber_id.clone()),
                                    "SubscriberNameF" => set(x, sub_names[k].clone()),
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn fill_medical_history(&mut self, f: &mut Filled, pat: &Patient) -> Result<()> {
        self.patient_note_rows(pat.pat_num, pat.guarantor)?;
        let note = self.db.select_one::<PatientNote>(pat.pat_num)?.unwrap_or_default();
        let allergies = self.db.select::<Allergy>("WHERE PatNum = ?", (pat.pat_num,))?;
        let diseases = self.db.select::<Disease>("WHERE PatNum = ?", (pat.pat_num,))?;
        let mut allergy_names = vec![];
        for a in &allergies {
            allergy_names.push(self.db.select_one::<AllergyDef>(a.allergy_def_num)?.map(|d| d.description).unwrap_or_default());
        }
        let mut disease_names = vec![];
        for d in &diseases {
            disease_names.push(self.db.select_one::<DiseaseDef>(d.disease_def_num)?.map(|x| x.disease_name).unwrap_or_default());
        }
        let mut meds_idx = vec![];
        for (i, x) in f.fields.iter_mut().enumerate() {
            match x.field_name.as_str() {
                "Birthdate" => {
                    x.field_value = short_date_raw(pat.birthdate);
                    continue;
                }
                "FName" => {
                    x.field_value = pat.f_name.clone();
                    continue;
                }
                "ICEName" => {
                    x.field_value = note.ice_name.clone();
                    continue;
                }
                "ICEPhone" => {
                    x.field_value = note.ice_phone.clone();
                    continue;
                }
                "LName" => {
                    x.field_value = pat.l_name.clone();
                    continue;
                }
                _ => {}
            }
            if x.field_type == SheetFieldType::CheckBox {
                if let Some(name) = x.field_name.strip_prefix("allergy:") {
                    if let Some(k) = allergy_names.iter().position(|n| n == name) {
                        let a = &allergies[k];
                        if a.status_is_active && x.radio_button_value == "Y" {
                            x.field_value = "X".into();
                        } else if !a.status_is_active && x.radio_button_value == "N" {
                            x.field_value = "X".into();
                        }
                    }
                } else if let Some(name) = x.field_name.strip_prefix("problem:") {
                    if let Some(k) = disease_names.iter().position(|n| n == name) {
                        let d = &diseases[k];
                        if d.prob_status == ProblemStatus::Active && x.radio_button_value == "Y" {
                            x.field_value = "X".into();
                        } else if d.prob_status != ProblemStatus::Active && x.radio_button_value == "N" {
                            x.field_value = "X".into();
                        }
                    }
                }
            } else if x.field_type == SheetFieldType::InputField && x.field_name.starts_with("inputMed") {
                meds_idx.push(i);
            }
        }
        if !meds_idx.is_empty() {
            crate::dotnet_sort::sort_by(&mut meds_idx, |a, b| compare_med(&f.fields[*a], &f.fields[*b]));
            let meds = self.db.select::<MedicationPat>("WHERE PatNum = ? AND (DateStop < '1880-01-01' OR DateStop >= CURDATE())", (pat.pat_num,))?;
            for (i, m) in meds.iter().enumerate() {
                if i == meds_idx.len() {
                    break;
                }
                let v = if m.medication_num == 0 {
                    m.med_descript.clone()
                } else {
                    self.db.select_one::<Medication>(m.medication_num)?.map(|x| x.med_name).unwrap_or_default()
                };
                let fld = &mut f.fields[meds_idx[i]];
                fld.field_value = v;
                fld.field_type = SheetFieldType::OutputText;
            }
        }
        Ok(())
    }

    /// GetStaticTextReplacements and ReplaceStaticTextFieldsInSheet.
    pub(crate) fn replace_static(&mut self, f: &mut Filled, pat: &Patient) -> Result<()> {
        let tags = static_tags(&f.fields);
        if tags.is_empty() {
            return Ok(());
        }
        let apt = f.params.iter().find(|(n, _)| n == "AptNum").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
        let values = self.static_values(&tags, pat, apt)?;
        for x in f.fields.iter_mut().filter(|x| x.field_type == SheetFieldType::StaticText) {
            for (tag, v) in &values {
                x.field_value = x.field_value.replace(tag.as_str(), v);
            }
        }
        Ok(())
    }

    /// The fill window's checks before saving (ValidateStateField, VerifyRequiredFields): the message, or None.
    pub fn sheet_fill_check(f: &Filled) -> Option<String> {
        if let Some(m) = state_check(f) {
            return Some(m);
        }
        for s in &f.sigs {
            let x = &f.fields[s.field];
            if x.is_required && (s.invalid || s.strokes.is_empty()) {
                return Some("Signature required".into());
            }
        }
        for x in &f.fields {
            if !x.is_required {
                continue;
            }
            if x.field_type == SheetFieldType::InputField {
                if x.field_value.trim().is_empty() {
                    let name = if x.field_name == "misc" && !x.reportable_name.trim().is_empty() { &x.reportable_name } else { &x.field_name };
                    return Some(format!("You must enter a value for {name} before continuing."));
                }
            } else if x.field_type == SheetFieldType::CheckBox && x.field_value != "X" {
                if x.radio_button_value.is_empty() && x.radio_button_group.is_empty() {
                    return Some("You must check the required checkbox.".into());
                }
                let group: Vec<&SheetField> = f
                    .fields
                    .iter()
                    .filter(|y| y.field_type == SheetFieldType::CheckBox && y.radio_button_group.to_lowercase() == x.radio_button_group.to_lowercase() && y.field_name == x.field_name)
                    .collect();
                if !group.is_empty() && !group.iter().any(|y| y.field_value == "X") {
                    let g = if x.radio_button_group.is_empty() { &x.field_name } else { &x.radio_button_group };
                    return Some(format!("You must select a value for radio button group '{g}'. "));
                }
            }
        }
        None
    }

    /// Whether another workstation saved the sheet after it was opened (OkToSaveBecauseNoOtherEdits asks then).
    pub fn sheet_edited_elsewhere(&mut self, f: &Filled) -> Result<bool> {
        if f.is_new || f.sheet.sheet_num == 0 {
            return Ok(false);
        }
        Ok(self.db.select_one::<Sheet>(f.sheet.sheet_num)?.is_some_and(|s| s.date_t_sheet_edited > f.loaded_edited))
    }

    /// TryToSaveData and the log entry of ValidateSaveAndExit (`log` false for the exam sheet's Save, which keeps
    /// the window open). Checks the boxes at the top first; returns their message as an error.
    pub fn sheet_fill_save(&mut self, f: &mut Filled, log: bool) -> Result<()> {
        let kiosk = f.kiosk_text.trim();
        let show: u8 = if kiosk.is_empty() {
            0
        } else {
            match kiosk.parse::<i64>() {
                Ok(n) if (1..=127).contains(&n) => n as u8,
                _ => return fail("Please fix data entry errors first."),
            }
        };
        let Some(dt) = crate::format::parse_date_time(&f.date_text) else { return fail("Please fix data entry errors first.") };
        f.sheet.date_time_sheet = dt;
        f.sheet.description = f.description.clone();
        f.sheet.internal_note = f.note.clone();
        f.sheet.show_in_terminal = show;
        f.sheet.date_t_sheet_edited = chrono::Local::now().naive_local().with_nanosecond_zero();
        // FillFieldsFromScreenings: each screen chart's value as its control writes it back.
        for x in f.fields.iter_mut().filter(|x| x.field_type == SheetFieldType::ScreenChart) {
            x.field_value = crate::screening::Chart::parse(&x.field_value).value();
        }
        if f.is_new {
            let mut s = f.sheet.clone();
            s.sheet_num = 0;
            f.sheet.sheet_num = self.db.insert(&mut s)?;
            f.sheet = self.db.select_one::<Sheet>(f.sheet.sheet_num)?.unwrap_or(s);
            // SaveParameters: every parameter but PatNum, as Parameter rows.
            for (n, v) in f.params.iter().filter(|(n, _)| n != "PatNum" && n != "CompletedProcs" && n != "toothChartImg") {
                let mut p = SheetField { sheet_num: f.sheet.sheet_num, field_type: SheetFieldType::Parameter, field_name: n.clone(), field_value: v.clone(), ..Default::default() };
                self.db.insert(&mut p)?;
            }
            f.is_new = false;
        } else if let Some(old) = self.db.select_one::<Sheet>(f.sheet.sheet_num)? {
            self.db.update(&f.sheet, &old)?;
        }
        let num = f.sheet.sheet_num;
        for x in f.fields.iter_mut() {
            x.sheet_num = num;
        }
        // Sync the fields but signatures (and parameters): inserts first in key order (new ones are 0, sorted as
        // .NET's unstable sort leaves them), then updates, then deletes.
        let db_fields = self.db.select::<SheetField>("WHERE SheetNum = ? ORDER BY SheetFieldNum", (num,))?;
        let not_sig = |x: &SheetField| x.field_type != SheetFieldType::Parameter && !is_sig(x.field_type);
        let mut news: Vec<usize> = (0..f.fields.len()).filter(|&i| !is_sig(f.fields[i].field_type)).collect();
        news.retain(|&i| not_sig(&f.fields[i]));
        let olds: Vec<SheetField> = db_fields.iter().filter(|x| not_sig(x)).cloned().collect();
        self.sync_fields(f, news, olds)?;
        // Signatures, in the order the window keeps its signature boxes (the last made is first).
        let mut sig_order: Vec<usize> = f.sigs.iter().map(|s| s.field).collect();
        sig_order.reverse();
        for &i in &sig_order {
            let st = f.sigs.iter().find(|s| s.field == i).cloned().unwrap_or_default();
            if !st.changed {
                continue;
            }
            f.fields[i].field_value.clear();
            let by_num = self.db.select::<SheetField>("WHERE SheetNum = ? ORDER BY SheetFieldNum", (num,))?;
            let key = signature_key(&by_num);
            let points = sig::points_text(&st.strokes);
            let enc = sig::encrypt(&key, &points);
            f.fields[i].date_time_sig = cd_model::table::MIN_DATETIME;
            if !enc.is_empty() {
                f.fields[i].field_value = format!("0{enc}");
                f.fields[i].date_time_sig = chrono::Local::now().naive_local().with_nanosecond_zero();
            }
        }
        let db_sigs: Vec<SheetField> = self.db.select::<SheetField>("WHERE SheetNum = ? ORDER BY SheetFieldNum", (num,))?.into_iter().filter(|x| is_sig(x.field_type)).collect();
        self.sync_fields(f, sig_order, db_sigs)?;
        // GetFieldsAndParameters: the fields again from the database, by key.
        let all = self.db.select::<SheetField>("WHERE SheetNum = ? ORDER BY SheetFieldNum", (num,))?;
        f.fields = all;
        for s in f.sigs.iter_mut() {
            s.changed = false;
        }
        self.prepare(f)?;
        if f.sheet.show_in_terminal > 0 {
            let mut sig = Signalod { i_type: InvalidType::Kiosk, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        if log {
            let text = format!("{} from {}", f.sheet.description, short_date_raw(f.sheet.date_time_sheet.date()));
            security_log::write(&mut self.db, &self.user, EnumPermType::SheetEdit, f.sheet.pat_num, &text, 0)?;
        }
        Ok(())
    }

    /// Crud.SheetFieldCrud.Sync of the fields at `news` (in this order) against the database rows `olds`.
    fn sync_fields(&mut self, f: &mut Filled, mut news: Vec<usize>, mut olds: Vec<SheetField>) -> Result<()> {
        crate::dotnet_sort::sort_by(&mut news, |a, b| f.fields[*a].sheet_field_num.cmp(&f.fields[*b].sheet_field_num));
        olds.sort_by_key(|x| x.sheet_field_num);
        let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
        let (mut a, mut b) = (0, 0);
        while a < news.len() || b < olds.len() {
            if a < news.len() && b >= olds.len() {
                ins.push(news[a]);
                a += 1;
            } else if a >= news.len() {
                del.push(olds[b].sheet_field_num);
                b += 1;
            } else {
                let n = f.fields[news[a]].sheet_field_num;
                let o = olds[b].sheet_field_num;
                match n.cmp(&o) {
                    Ordering::Less => {
                        ins.push(news[a]);
                        a += 1;
                    }
                    Ordering::Greater => {
                        del.push(o);
                        b += 1;
                    }
                    Ordering::Equal => {
                        upd.push((news[a], olds[b].clone()));
                        a += 1;
                        b += 1;
                    }
                }
            }
        }
        for i in ins {
            let mut x = f.fields[i].clone();
            x.sheet_field_num = 0;
            f.fields[i].sheet_field_num = self.db.insert(&mut x)?;
        }
        for (i, old) in upd {
            self.db.update(&f.fields[i], &old)?;
        }
        for n in del {
            self.db.execute("DELETE FROM sheetfield WHERE SheetFieldNum = ?", (n,))?;
        }
        Ok(())
    }

    /// DeleteSheet after its questions: marks the sheet deleted, takes it off the kiosk, logs.
    pub fn sheet_fill_delete(&mut self, f: &Filled) -> Result<()> {
        let s = &f.sheet;
        if s.sheet_type == SheetTypeEnum::Screening {
            self.db.execute("DELETE FROM screen WHERE SheetNum = ?", (s.sheet_num,))?;
        }
        self.db.execute("UPDATE sheet SET IsDeleted=1,ShowInTerminal=0 WHERE SheetNum = ?", (s.sheet_num,))?;
        if s.pat_num > 0 && s.show_in_terminal > 0 {
            self.db.execute("UPDATE sheet SET ShowInTerminal=ShowInTerminal-1 WHERE PatNum = ? AND IsDeleted=0 AND ShowInTerminal > ?", (s.pat_num, s.show_in_terminal))?;
        }
        let text = format!("{} deleted from {}", s.description, short_date_raw(s.date_time_sheet.date()));
        security_log::write(&mut self.db, &self.user, EnumPermType::SheetEdit, s.pat_num, &text, 0)?;
        if s.show_in_terminal > 0 {
            let mut sig = Signalod { i_type: InvalidType::Kiosk, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// The Copy log entry FormPatientForms makes after the copy is saved.
    pub fn sheet_copy_log(&mut self, original: &Sheet) -> Result<()> {
        let text = format!("Patient form {} from {} copied", original.description, date_time(original.date_time_sheet));
        security_log::write(&mut self.db, &self.user, EnumPermType::Copy, original.pat_num, &text, 0)
    }

    /// The Import button's checks before 24.3 would open its import window.
    pub fn sheet_import_check(&mut self, row: &FormRow) -> Result<()> {
        if row.doc_num != 0 {
            return fail("PDFs cannot be imported into the database.");
        }
        if row.sheet_num != 0 {
            let t = self.db.select_one::<Sheet>(row.sheet_num)?.map(|s| s.sheet_type).unwrap_or_default();
            if t != SheetTypeEnum::PatientForm && t != SheetTypeEnum::MedicalHistory {
                return fail("For now, only sheets of type 'PatientForm' and 'MedicalHistory' can be imported.");
            }
        }
        Ok(())
    }
}

/// The fill window's click on a check box (SetCheckBoxAndRadioGroupStates): ticks it and clears the rest of its
/// radio group, or clears it.
/// SheetUtil.ValidateStateField: a patient form's State box takes two letters or none.
pub fn state_check(f: &Filled) -> Option<String> {
    if f.sheet.sheet_type == SheetTypeEnum::PatientForm {
        for x in f.fields.iter().filter(|x| x.field_type == SheetFieldType::InputField) {
            let n = x.field_value.trim().chars().count();
            if x.field_name == "State" && n != 2 && n > 0 {
                return Some("The State field must be exactly two characters in length.".into());
            }
        }
    }
    None
}

pub fn toggle_check(fields: &mut [SheetField], i: usize) {
    if fields[i].field_value.is_empty() {
        fields[i].field_value = "X".into();
        let me = fields[i].clone();
        if !me.radio_button_value.is_empty() || !me.radio_button_group.is_empty() {
            for (j, f) in fields.iter_mut().enumerate() {
                if j == i || f.field_name != me.field_name {
                    continue;
                }
                if me.field_name == "misc" && me.radio_button_group != f.radio_button_group {
                    continue;
                }
                f.field_value.clear();
            }
        }
    } else {
        fields[i].field_value.clear();
    }
}

/// HitTest: the first field of a kind the user can click (check box, text, patient image, combo box) under the point.
pub fn hit_test(fields: &[SheetField], x: i32, y: i32) -> Option<usize> {
    use SheetFieldType as T;
    fields.iter().position(|f| {
        matches!(f.field_type, T::CheckBox | T::InputField | T::StaticText | T::OutputText | T::PatImage | T::ComboBox)
            && x >= f.x_pos
            && x <= f.x_pos + f.width
            && y >= f.y_pos
            && y <= f.y_pos + f.height
    })
}

/// SheetFields.GetComboSelectedOption: the selected option, blank when the value has no ';'.
pub fn combo_selected(f: &SheetField) -> String {
    let parts: Vec<&str> = f.field_value.split(';').collect();
    if parts.len() > 1 { parts[0].to_string() } else { String::new() }
}

/// SheetFields.GetComboMenuItems: the options of a combo box.
pub fn combo_items(f: &SheetField) -> Vec<String> {
    let parts: Vec<&str> = f.field_value.split(';').collect();
    let all = if parts.len() > 1 { parts[1] } else { parts[0] };
    all.split('|').map(String::from).collect()
}

/// The text a floating text box writes back: a RichTextBox keeps line feeds only.
pub fn edited_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Filled {
    /// ClearSigs: any change to the sheet clears its signatures, to be signed again.
    pub fn clear_sigs(&mut self) {
        for s in self.sigs.iter_mut() {
            s.strokes.clear();
            s.changed = true;
            s.invalid = false;
        }
    }

    /// A pick from a combo box's menu (menuItemCombo_Click, SheetFields.SetComboFieldValue): the option, then the
    /// options as they were. (Opening the menu cleared the signatures.)
    pub fn set_combo(&mut self, i: usize, option: &str) {
        let v = &self.fields[i].field_value;
        let parts: Vec<&str> = v.split(';').collect();
        let all = if parts.len() > 1 { parts[1] } else { parts[0] };
        self.fields[i].field_value = format!("{option};{all}");
    }

    /// A pick in a screen chart's surface box: the chart's value written back (the chart is its own control, so
    /// the signatures stay).
    pub fn set_chart(&mut self, i: usize, chart: &crate::screening::Chart) {
        self.fields[i].field_value = chart.value();
    }

    /// A click on a check box.
    pub fn check(&mut self, i: usize) {
        toggle_check(&mut self.fields, i);
        self.clear_sigs();
    }

    /// The floating text box closing on a field: its text written back, the field grown to it.
    pub fn set_text(&mut self, i: usize, text: &str) {
        self.fields[i].field_value = edited_text(text);
        if self.fields[i].growth_behavior != GrowthBehaviorEnum::None {
            resize_text(&mut self.fields, i);
        }
        self.clear_sigs();
    }

    /// panelMain_MouseUp: a pen drawing (sheet points) kept as a Drawing field ("x,y;x,y"), which clears the
    /// signatures.
    pub fn add_drawing(&mut self, points: &[(i32, i32)]) {
        if points.is_empty() {
            return;
        }
        let value = points.iter().map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(";");
        self.fields.push(SheetField { field_type: SheetFieldType::Drawing, field_value: value, sheet_num: self.sheet.sheet_num, ..Default::default() });
        self.clear_sigs();
    }

    /// The eraser at sheet point (x, y) (panelMain_MouseMove with Erase checked): the first drawing with a point within
    /// 8 of the eraser's centre (8.49 right and down of the pointer) is removed. True when one was.
    pub fn erase_at(&mut self, x: i32, y: i32) -> bool {
        let (ex, ey) = (x as f32 + 8.49, y as f32 + 8.49);
        let hit = self.fields.iter().position(|f| {
            f.field_type == SheetFieldType::Drawing
                && f.field_value.split(';').any(|p| {
                    let xy: Vec<&str> = p.split(',').collect();
                    if xy.len() != 2 {
                        return false;
                    }
                    let (px, py) = (xy[0].trim().parse::<f32>().unwrap_or(0.0), xy[1].trim().parse::<f32>().unwrap_or(0.0));
                    ((px - ex).powi(2) + (py - ey).powi(2)).sqrt() <= 8.0
                })
        });
        let Some(i) = hit else { return false };
        self.fields.remove(i);
        for s in self.sigs.iter_mut() {
            if s.field > i {
                s.field -= 1;
            }
        }
        true
    }

    /// A signature drawn (or cleared, with no strokes) in the box of field `i`.
    pub fn sign(&mut self, i: usize, strokes: Vec<Vec<(f32, f32)>>) {
        if let Some(s) = self.sigs.iter_mut().find(|s| s.field == i) {
            s.strokes = strokes;
            s.changed = true;
            s.invalid = false;
        }
    }
}

fn name_fl_formal(p: &Patient) -> String {
    [&p.title, &p.f_name, &p.middle_i, &p.l_name].iter().filter(|x| !x.is_empty()).map(|x| x.as_str()).collect::<Vec<_>>().join(" ")
}

/// Patient.GetSalutation.
pub(crate) fn salutation_of(p: &Patient) -> String {
    salutation(p)
}

fn salutation(p: &Patient) -> String {
    if !p.salutation.is_empty() {
        p.salutation.clone()
    } else if !p.preferred.is_empty() {
        p.preferred.clone()
    } else {
        p.f_name.clone()
    }
}

fn referral_name_fl(r: &Referral) -> String {
    let mut s = String::new();
    if !r.f_name.is_empty() {
        s += &format!("{} ", r.f_name);
    }
    if !r.m_name.is_empty() {
        s += &format!("{} ", r.m_name);
    }
    s += &r.l_name;
    if !r.title.is_empty() {
        s += &format!(", {}", r.title);
    }
    s
}

/// Patients.DateToAge.
fn age_years(b: chrono::NaiveDate, now: chrono::NaiveDate) -> i32 {
    if b.year() < 1880 {
        return 0;
    }
    if b.month() < now.month() || (b.month() == now.month() && b.day() <= now.day()) {
        now.year() - b.year()
    } else {
        now.year() - b.year() - 1
    }
}

trait NoNanos {
    fn with_nanosecond_zero(self) -> Self;
}
impl NoNanos for NaiveDateTime {
    fn with_nanosecond_zero(self) -> Self {
        use chrono::Timelike;
        self.with_nanosecond(0).unwrap_or(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_checks_and_radio_groups() {
        let mk = |t: SheetFieldType, name: &str, value: &str, rb: &str, group: &str| SheetField {
            field_type: t,
            field_name: name.into(),
            field_value: value.into(),
            radio_button_value: rb.into(),
            radio_button_group: group.into(),
            ..Default::default()
        };
        let fields = vec![mk(SheetFieldType::StaticText, "", "Hi [nameF] [notATag] [balTotal]", "", "")];
        assert_eq!(static_tags(&fields), vec!["nameF", "balTotal"]);
        let mut g = vec![
            mk(SheetFieldType::CheckBox, "Gender", "X", "Male", ""),
            mk(SheetFieldType::CheckBox, "Gender", "", "Female", ""),
            mk(SheetFieldType::CheckBox, "misc", "X", "", "a"),
        ];
        toggle_check(&mut g, 1);
        assert_eq!((g[0].field_value.as_str(), g[1].field_value.as_str(), g[2].field_value.as_str()), ("", "X", "X"));
        toggle_check(&mut g, 1);
        assert_eq!(g[1].field_value, "");
        assert_eq!(age_years(chrono::NaiveDate::from_ymd_opt(2000, 12, 25).unwrap(), chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()), 25);
    }
}
