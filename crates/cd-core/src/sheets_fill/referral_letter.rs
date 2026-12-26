//! Referral letters: the main window's Letter menu lists the patient's referrals (FormOpenDental.menuLetter_Popup),
//! and picking one makes a referral letter sheet for it (menuLetter_Click): FillFieldsForReferralLetter, the
//! ReferralLetterProceduresCompleted grid (GetTable_ReferralLetterProceduresCompleted) and the toothChart special field
//! (GetToothChartHelper with the day's completed procedures, drawn by DrawFieldSpecial).
use super::{Filled, PickDef};
use crate::format::{name_fl, short_date_raw};
use crate::sheets_print::grid::{Col, ColAlign, Grid, Row, Title};
use crate::{fail, Result, Session};
use cd_model::*;

/// One referral in the Letter menu: its text ("From Name", "To Name", or the office's name for other referrals).
#[derive(Clone, Debug, PartialEq)]
pub struct LetterReferral {
    pub text: String,
    pub referral_num: i64,
}

/// The completed-procedures grid's name.
pub const COMPLETED_GRID: &str = "ReferralLetterProceduresCompleted";

impl Session {
    /// menuLetter_Popup's referral items: the patient's attachments to existing referrals (RefAttaches.Refresh: by
    /// ItemOrder), "From"/"To" or the PatientInformation Referrals display field's description ("Referral" when blank).
    pub fn letter_referrals(&mut self, pat_num: i64) -> Result<Vec<LetterReferral>> {
        let descript = self
            .db
            .rows_text(&format!(
                "SELECT Description FROM displayfield WHERE Category = {} AND InternalName = 'Referrals' ORDER BY ItemOrder LIMIT 1",
                DisplayFieldCategory::PatientInformation.0
            ))?
            .first()
            .map(|r| r[0].as_str().to_string())
            .unwrap_or_default();
        let other = if descript.trim().is_empty() { "Referral".to_string() } else { descript };
        let rows = self.db.rows_text(&format!(
            "SELECT refattach.RefType, refattach.ReferralNum FROM refattach INNER JOIN referral ON refattach.ReferralNum=referral.ReferralNum WHERE refattach.PatNum = {pat_num} ORDER BY refattach.ItemOrder"
        ))?;
        let mut out = vec![];
        for r in rows {
            let (t, num) = (r[0].as_i64(), r[1].as_i64());
            let Some(refer) = self.db.select_one::<Referral>(num)? else { continue };
            let kind = match ReferralType(t) {
                ReferralType::RefFrom => "From".to_string(),
                ReferralType::RefTo => "To".to_string(),
                _ => other.clone(),
            };
            out.push(LetterReferral { text: format!("{kind} {}", crate::referrals::referral_name_fl(&refer)), referral_num: num });
        }
        Ok(out)
    }

    /// Procedures.GetCompletedForDateRange(day, day, patient, includeNote, includeGroupNote): the patient's completed
    /// and existing-current procedures dated that day, in the table's order.
    pub fn letter_completed_procs(&mut self, pat_num: i64, day: chrono::NaiveDate) -> Result<Vec<i64>> {
        let d = day.format("%Y-%m-%d");
        let rows = self.db.rows_text(&format!(
            "SELECT * FROM procedurelog WHERE procedurelog.ProcStatus IN({},{}) AND procedurelog.ProcDate>='{d}' AND procedurelog.ProcDate<='{d}' AND procedurelog.PatNum IN ({pat_num})",
            ProcStat::C.0,
            ProcStat::EC.0
        ))?;
        // The same SELECT * as 24.3 so the server returns its rows in the same order (ProcNum is the first column).
        Ok(rows.iter().map(|r| r[0].as_i64()).collect())
    }

    /// menuLetter_Click for a referral: the sheet for the picked definition with PatNum and ReferralNum, the day's
    /// completed procedures when the sheet shows them (the grid or the tooth chart), the procedure grids' picks,
    /// then FillFields and CalculateHeights.
    pub fn referral_letter_create(&mut self, pick: &PickDef, pat_num: i64, referral_num: i64, list_procs: Option<&[i64]>, apt_num: Option<i64>) -> Result<Filled> {
        if self.db.select_one::<Referral>(referral_num)?.is_none() {
            return fail("The referral no longer exists.");
        }
        let mut params = vec![("PatNum".to_string(), pat_num.to_string()), ("ReferralNum".to_string(), referral_num.to_string())];
        let uses = |t: SheetFieldType, n: &str| pick.sheet.fields.iter().any(|x| x.field_type == t && x.field_name == n);
        if uses(SheetFieldType::Grid, COMPLETED_GRID) || uses(SheetFieldType::Special, "toothChart") {
            let today = chrono::Local::now().date_naive();
            let mut procs = self.letter_completed_procs(pat_num, today)?;
            // GetToothChartHelper sorts the same list in place (CompareProcListFiltered), so with a tooth chart the
            // grid shows the procedures in that order.
            if uses(SheetFieldType::Special, "toothChart") {
                let mut list = vec![];
                for n in &procs {
                    if let Some(p) = self.db.select_one::<Procedure>(*n)? {
                        list.push(p);
                    }
                }
                crate::treat_plan_print::sort_proc_list_filtered(&mut list);
                procs = list.iter().map(|p| p.proc_num).collect();
            }
            params.push(("CompletedProcs".to_string(), procs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")));
        }
        if let Some(p) = list_procs {
            params.push(("ListProcNums".to_string(), p.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")));
        }
        if let Some(a) = apt_num {
            params.push(("AptNum".to_string(), a.to_string()));
        }
        let mut f = self.sheet_create_params(pick, pat_num, params, 0)?;
        f.chart = self.referral_letter_chart(&f)?.map(std::sync::Arc::new);
        Ok(f)
    }

    /// FillFieldsForReferralLetter.
    pub(crate) fn fill_referral_letter(&mut self, f: &mut Filled, pat: &Patient) -> Result<()> {
        let today = chrono::Local::now().date_naive();
        let ref_num: i64 = f.params.iter().find(|(n, _)| n == "ReferralNum").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
        let refer = self.db.select_one::<Referral>(ref_num)?;
        let p = |s: &mut Session, n: &str| -> Result<String> { Ok(s.db.pref(n)?.unwrap_or_default()) };
        let (title, a1, a2, phone, city, st, zip) =
            (p(self, "PracticeTitle")?, p(self, "PracticeAddress")?, p(self, "PracticeAddress2")?, p(self, "PracticePhone")?, p(self, "PracticeCity")?, p(self, "PracticeST")?, p(self, "PracticeZip")?);
        let prov = self.formal_name(pat.pri_prov)?;
        for x in f.fields.iter_mut() {
            let n = x.field_name.clone();
            if n.starts_with("patient.") {
                match n.as_str() {
                    "patient.nameFL" => x.field_value = name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                    "patient.Birthdate" => x.field_value = short_date_raw(pat.birthdate),
                    "patient.priProvNameFL" => x.field_value = prov.clone(),
                    _ => {}
                }
                continue;
            }
            if n.starts_with("referral.") {
                let Some(r) = &refer else { continue };
                match n.as_str() {
                    "referral.phone" => x.field_value = if r.telephone.chars().count() == 10 { crate::setup_provs::phone_reformat(&r.telephone) } else { String::new() },
                    "referral.phone2" => x.field_value = r.phone2.clone(),
                    "referral.nameFL" => x.field_value = crate::referrals::referral_name_fl(r),
                    "referral.nameL" => x.field_value = r.l_name.clone(),
                    "referral.address" => x.field_value = if r.address2.is_empty() { r.address.clone() } else { format!("{}\r\n{}", r.address, r.address2) },
                    "referral.cityStateZip" => x.field_value = format!("{}, {} {}", r.city, r.st, r.zip),
                    "referral.salutation" => x.field_value = format!("Dear {}:", r.f_name),
                    _ => {}
                }
                continue;
            }
            match n.as_str() {
                "PracticeTitle" => x.field_value = title.clone(),
                "PracticeAddress" => x.field_value = if a2.is_empty() { a1.clone() } else { format!("{a1}\r\n{a2}") },
                "PracticePhoneNumber" => x.field_value = if phone.chars().count() == 10 { crate::setup_provs::phone_reformat(&phone) } else { phone.clone() },
                "practiceCityStateZip" => x.field_value = format!("{city}, {st}  {zip}"),
                "today.DayDate" => x.field_value = format!("{}, {}", today.format("%A"), short_date_raw(today)),
                _ => {}
            }
        }
        Ok(())
    }

    /// GetTable_ReferralLetterProceduresCompleted as DrawFieldGridHelper draws it: Date, Prov (24.3 looks the
    /// provider up by the procedure's number), Proc Code, Tth, Surf, Description, Note (the newest procedure note).
    pub(crate) fn referral_letter_grid(&mut self, f: &SheetField, params: &[(String, String)]) -> Result<Grid> {
        let (font, size) = Grid::font_for(&f.font_name, f.font_size);
        let cols = super::grids::grid_columns(COMPLETED_GRID).iter().map(|c| Col { heading: c.1.to_string(), width: c.2, align: ColAlign::Left }).collect();
        let list = params.iter().find(|(n, _)| n == "CompletedProcs").map(|(_, v)| v.clone()).unwrap_or_default();
        let nom: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let mut rows = vec![];
        for num in list.split(',').filter_map(|x| x.trim().parse::<i64>().ok()) {
            let Some(p) = self.db.select_one::<Procedure>(num)? else { continue };
            let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
            // 24.3's Providers.GetAbbr(listProcs[i].ProcNum): the provider whose number is the procedure's number.
            let prov = self.db.select_one::<Provider>(p.proc_num)?.map(|x| x.abbr).unwrap_or_default();
            let note = self
                .db
                .rows("SELECT Note FROM procnote WHERE ProcNum = ? ORDER BY EntryDateTime DESC LIMIT 1", (p.proc_num,))?
                .first()
                .map(|r| r[0].as_str().to_string())
                .unwrap_or_default();
            let cells = vec![short_date_raw(p.proc_date), prov, code.proc_code.clone(), crate::tooth_chart::display(&p.tooth_num, nom), p.surf.clone(), code.descript.clone(), note];
            rows.push(Row { cells, ..Default::default() });
        }
        Ok(Grid { name: f.field_name.clone(), title: f.field_name.clone(), cols, rows, font, size, font_bold: f.font_is_bold, title_kind: Title::None, footer: None })
    }

    /// The referral letter's tooth chart picture (500 by 370): the day's completed procedures, sorted by
    /// CompareProcListFiltered, on the patient's chart.
    pub fn referral_letter_chart(&mut self, f: &Filled) -> Result<Option<image::RgbaImage>> {
        if !f.fields.iter().any(|x| x.field_type == SheetFieldType::Special && x.field_name == "toothChart") {
            return Ok(None);
        }
        let Some((_, list)) = f.params.iter().find(|(n, _)| n == "CompletedProcs") else { return Ok(None) };
        let nums: Vec<i64> = list.split(',').filter_map(|x| x.trim().parse::<i64>().ok()).collect();
        Ok(Some(self.letter_chart_image(f.sheet.pat_num, &nums)?))
    }

    /// GetToothChartHelper's 500 by 370 picture for procedures already in CompareProcListFiltered order.
    pub fn letter_chart_image(&mut self, pat_num: i64, nums: &[i64]) -> Result<image::RgbaImage> {
        let mut procs = vec![];
        for num in nums {
            if let Some(p) = self.db.select_one::<Procedure>(*num)? {
                procs.push(p);
            }
        }
        let st = self.sorted_procs_chart_state(pat_num, &procs)?;
        Ok(crate::tooth_render::render(&st, 500, 370))
    }
}
