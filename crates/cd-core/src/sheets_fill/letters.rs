//! Patient letters (the main toolbar's Letter button) and exam sheets (FormExamSheets, the Chart's Exam Sheet button).
use super::{Filled, PickDef};
use crate::format::{short_date_raw, short_time};
use crate::{Result, Session};
use cd_model::*;

/// One row of the Exam Sheets window's grid.
#[derive(Clone, Debug)]
pub struct ExamRow {
    pub sheet_num: i64,
    pub date: String,
    pub time: String,
    pub description: String,
    /// The description of the custom exam sheet it was made from (blank when that is gone).
    pub kind: String,
}

/// SheetDefs.ContainsStaticFields for the appointment tags SetApptProcParamsForSheet looks for.
pub fn needs_appointment(pick: &PickDef) -> bool {
    pick.sheet.fields.iter().any(|f| {
        f.field_type == SheetFieldType::StaticText && ["[apptDateMonthSpelled]", "[apptProcs]", "[apptProvNameFormal]"].iter().any(|t| f.field_value.contains(t))
    })
}

impl Session {
    /// FrmSheetPicker for a type other than patient forms: the custom definitions of the type, in the cache's order
    /// (Description, then number). 24.3 offers no internal sheet here.
    pub fn sheet_picker_for(&mut self, t: SheetTypeEnum) -> Result<Vec<PickDef>> {
        let defs = self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (t.0,))?;
        let mut v = vec![];
        for d in defs {
            let sheet = self.sheet_load(d.sheet_def_num)?.unwrap_or(crate::setup_sheets::Sheet { def: d.clone(), fields: vec![] });
            v.push(PickDef { sheet });
        }
        Ok(v)
    }

    /// Appointments.GetForPat: the patient's appointments by time, without new ones parked on the pinboard.
    pub fn letter_appointments(&mut self, pat_num: i64) -> Result<Vec<Appointment>> {
        Ok(self.db.select::<Appointment>("WHERE PatNum = ? AND NOT (AptDateTime < '1880-01-01' AND AptStatus = ?) ORDER BY AptDateTime", (pat_num, ApptStatus::UnschedList.0))?)
    }

    /// The Letter button: CreateSheet with the PatNum parameter, the AptNum parameter when the sheet shows the
    /// appointment's date, procedures or provider (None when there was no appointment to choose or the choice was
    /// cancelled), then FillFields and CalculateHeights.
    pub fn letter_create(&mut self, pick: &PickDef, pat_num: i64, apt_num: Option<i64>) -> Result<Filled> {
        self.sheet_create_with(pick, pat_num, apt_num)
    }

    /// Sheets.GetExamSheetsTable over all dates: the patient's exam sheets (of one definition, or -1 for all) by time.
    pub fn exam_sheets(&mut self, pat_num: i64, sheet_def_num: i64) -> Result<Vec<ExamRow>> {
        let mut sql = "WHERE IsDeleted = 0 AND PatNum = ? AND SheetType = ? ".to_string();
        if sheet_def_num != -1 {
            sql += &format!("AND SheetDefNum = {sheet_def_num} ");
        }
        sql += "ORDER BY DateTimeSheet";
        let sheets = self.db.select::<Sheet>(&sql, (pat_num, SheetTypeEnum::ExamSheet.0))?;
        let defs = self.db.select::<SheetDef>("WHERE SheetType = ?", (SheetTypeEnum::ExamSheet.0,))?;
        Ok(sheets
            .into_iter()
            .map(|s| ExamRow {
                sheet_num: s.sheet_num,
                date: short_date_raw(s.date_time_sheet.date()),
                time: short_time(s.date_time_sheet),
                description: s.description.clone(),
                kind: defs.iter().find(|d| d.sheet_def_num == s.sheet_def_num).map(|d| d.description.clone()).unwrap_or_default(),
            })
            .collect())
    }
}
