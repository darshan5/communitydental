//! Tools > Public Health Screening: screening groups (FormScreenGroups, FormScreenGroupEdit), screenings
//! (FormScreenEdit) and screening sheets with their screen charts (Screens.CreateScreenFromSheet,
//! Screens.ProcessScreenChart, SheetFiller.FillFieldsForScreening, ScreenToothChart / UserControlScreenTooth).
//! Tables screengroup, screen and screenpat, read and written as 24.3 does.
use crate::chart_entry::is_posterior;
use crate::format::{name_lf, short_date_raw};
use crate::setup_sheets;
use crate::sheets_fill::{Filled, PickDef};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// The options of a screen chart's surface boxes (SheetComboBox's default).
pub const CHART_OPTIONS: &[&str] = &["None", "S", "PS", "C", "F", "NFE", "NN"];

/// A new screen chart field's value (butScreenChart_Click): a permanent chart, each molar surface at its default.
pub const CHART_DEFAULT: &str = "0;d,m,ling;d,m,ling;,,;,,;,,;,,;m,d,ling;m,d,ling;m,d,buc;m,d,buc;,,;,,;,,;,,;d,m,buc;d,m,buc";

/// FormSheetFieldChart's value for a primary chart.
pub const CHART_PRIMARY: &str = "1;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;,,;";

/// One tooth of a screen chart (UserControlScreenTooth) as the fill window lays it out.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartTooth {
    /// The label over or under the tooth.
    pub label: String,
    /// Left, top, width, height in the chart's own pixels.
    pub rect: (i32, i32, i32, i32),
    /// The label's top (the label is the tooth's width and 15 high).
    pub label_y: i32,
    /// Molar teeth of a permanent chart show three boxes (two surfaces over the lingual or buccal one); the others one.
    pub molar: bool,
    pub right: bool,
    pub ling: bool,
    /// The three boxes' selections (SheetComboBox.SelectedOption).
    pub sel: [String; 3],
}

impl ChartTooth {
    /// The box's default (SheetComboBox.DefaultOption): what "None" shows; none for one-box teeth.
    pub fn default_option(&self, k: usize) -> &'static str {
        if !self.molar {
            return "";
        }
        match (k, self.right) {
            (0, true) | (1, false) => "d",
            (1, true) | (0, false) => "m",
            _ if self.ling => "ling",
            _ => "buc",
        }
    }

    /// The boxes shown, as (box, left, top, width, height) in the chart's pixels.
    pub fn boxes(&self) -> Vec<(usize, i32, i32, i32, i32)> {
        let (x, y, w, h) = self.rect;
        if self.molar {
            vec![(0, x, y, 45, 23), (1, x + 45, y, 45, 23), (2, x, y + 22, 90, 21)]
        } else {
            vec![(2, x, y, w, h)]
        }
    }

    /// A pick from a box's menu (menuItemContext_Click, then the paint that shows the default for "None").
    pub fn pick(&mut self, k: usize, option: &str) {
        self.sel[k] = if option == "None" { self.default_option(k).to_string() } else { option.to_string() };
    }
}

/// A screen chart in the fill window (ScreenToothChart): its teeth in the value's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub primary: bool,
    pub teeth: Vec<ChartTooth>,
}

impl Chart {
    /// ScreenToothChart's constructor and Load: the chart for a field's value (the first digit 1 for primary teeth).
    pub fn parse(value: &str) -> Chart {
        let primary = value.starts_with('1');
        let groups: Vec<&str> = value.split(';').collect();
        let mut teeth = layout(primary);
        for (i, t) in teeth.iter_mut().enumerate() {
            let parts: Vec<&str> = groups.get(i + 1).copied().unwrap_or("").split(',').collect();
            for k in 0..3 {
                t.sel[k] = parts.get(k).copied().unwrap_or("").to_string();
            }
        }
        Chart { primary, teeth }
    }

    /// FillFieldsFromScreenings: the value written back.
    pub fn value(&self) -> String {
        let mut v = if self.primary { "1;".to_string() } else { "0;".to_string() };
        v += &self.teeth.iter().map(|t| t.sel.join(",")).collect::<Vec<_>>().join(";");
        v
    }
}

/// The designer's layout of ScreenToothChart: permanent teeth 2-5, 12-15 over 31-28, 21-18 (90 wide, 89 apart);
/// primary charts move every tooth to 72 apart and add A, J, K and T.
fn layout(primary: bool) -> Vec<ChartTooth> {
    let tooth = |label: String, col: i32, top: bool, molar: bool, right: bool, step: i32, w: i32| ChartTooth {
        label,
        rect: (6 + col * step, if top { 23 } else { 65 }, w, 43),
        label_y: if top { 8 } else { 108 },
        molar,
        right,
        ling: top,
        sel: Default::default(),
    };
    let mut v = vec![];
    if !primary {
        // In the value's order: 2,3,4,5,12,13,14,15 then 18,19,20,21,28,29,30,31.
        let top = [(2, 0), (3, 1), (4, 2), (5, 3), (12, 4), (13, 5), (14, 6), (15, 7)];
        for (n, c) in top {
            v.push(tooth(n.to_string(), c, true, c < 2 || c > 5, c < 4, 89, 90));
        }
        let bottom = [(18, 7), (19, 6), (20, 5), (21, 4), (28, 3), (29, 2), (30, 1), (31, 0)];
        for (n, c) in bottom {
            v.push(tooth(n.to_string(), c, false, c < 2 || c > 5, c < 4, 89, 90));
        }
    } else {
        // A,B..I,J over T,S..L,K in columns; the value runs A..J then K..T (K under J, T under A).
        for (i, l) in "ABCDEFGHIJ".chars().enumerate() {
            v.push(tooth(l.to_string(), i as i32, true, false, i < 5, 72, 72));
        }
        for (i, l) in "KLMNOPQRST".chars().enumerate() {
            v.push(tooth(l.to_string(), 9 - i as i32, false, false, i >= 5, 72, 72));
        }
    }
    v
}

/// Which charts ProcessScreenChart digests (ScreenChartType flags).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChartTypes {
    pub tp: bool,
    pub c: bool,
}

/// The values of a screening sheet's charts and procedure check boxes when it was opened, which ProcessScreenChart
/// compares with the saved ones so nothing is charted twice.
#[derive(Clone, Debug, Default)]
pub struct ChartOrig {
    /// ChartSealantTreatment and ChartSealantComplete (None when the sheet has no such chart).
    pub charts: [Option<SheetField>; 2],
    /// AssessmentProc, FluorideProc and the "Proc..." check boxes.
    pub procs: Vec<SheetField>,
}

impl ChartOrig {
    /// StartScreensForPatsWithSheets: copies of the charts (screen chart fields only) and the procedure check boxes.
    pub fn of_new(fields: &[SheetField]) -> ChartOrig {
        Self::take(fields, true)
    }

    /// ViewScreenForPatWithSheets: the same, matching the charts and the two procedure boxes by name only.
    pub fn of_saved(fields: &[SheetField]) -> ChartOrig {
        Self::take(fields, false)
    }

    fn take(fields: &[SheetField], by_type: bool) -> ChartOrig {
        let find = |name: &str, t: SheetFieldType| fields.iter().find(|x| x.field_name == name && (!by_type || x.field_type == t)).cloned();
        let mut procs = vec![];
        if let Some(a) = find("AssessmentProc", SheetFieldType::CheckBox) {
            procs.push(a);
        }
        if let Some(f) = find("FluorideProc", SheetFieldType::CheckBox) {
            procs.push(f);
        }
        procs.extend(fields.iter().filter(|x| x.field_name.starts_with("Proc") && x.field_type == SheetFieldType::CheckBox).cloned());
        ChartOrig { charts: [find("ChartSealantTreatment", SheetFieldType::ScreenChart), find("ChartSealantComplete", SheetFieldType::ScreenChart)], procs }
    }
}

/// A row of the screening group's Screenings grid.
pub const SCREEN_COLUMNS: &[(&str, f32)] = &[("#", 30.0), ("Name", 100.0), ("Grade", 55.0), ("Age", 40.0), ("Race", 105.0), ("Sex", 45.0), ("Urgency", 70.0)];
pub const SCREEN_DENTAL_COLUMNS: &[(&str, f32)] = &[("Caries", 45.0), ("ECC", 30.0), ("CarExp", 50.0), ("ExSeal", 45.0), ("NeedSeal", 60.0), ("NoTeeth", 55.0)];

fn yes(v: YN) -> String {
    if v == YN::Yes { "X".into() } else { String::new() }
}

/// What the screening group window shows for its screenings (FillGrid).
#[derive(Clone, Debug, Default)]
pub struct ScreensGrid {
    pub screens: Vec<Screen>,
    pub rows: Vec<Vec<String>>,
    /// The columns' headings and widths (the dental columns are left out for a medical practice or clinic).
    pub columns: Vec<(&'static str, f32)>,
    /// The sheet mismatch message (screens whose sheet belongs to another patient were deleted).
    pub removed: Option<String>,
}

impl Session {
    /// ScreenGroups.Refresh: the groups dated from..to, by date then key.
    pub fn screen_groups(&mut self, from: NaiveDate, to: NaiveDate) -> Result<Vec<ScreenGroup>> {
        let end = to.succ_opt().unwrap_or(to);
        Ok(self.db.select::<ScreenGroup>("WHERE SGDate >= ? AND SGDate < ? ORDER BY SGDate,ScreenGroupNum", (from.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string()))?)
    }

    pub fn screen_group(&mut self, num: i64) -> Result<Option<ScreenGroup>> {
        Ok(self.db.select_one::<ScreenGroup>(num)?)
    }

    /// ScreenGroups.Insert.
    pub fn screen_group_insert(&mut self, g: &mut ScreenGroup) -> Result<()> {
        g.screen_group_num = 0;
        g.screen_group_num = self.db.insert(g)?;
        Ok(())
    }

    /// ScreenGroups.Update (every column).
    pub fn screen_group_update(&mut self, g: &ScreenGroup) -> Result<()> {
        let Some(old) = self.db.select_one::<ScreenGroup>(g.screen_group_num)? else { return Ok(()) };
        self.db.update(g, &old)?;
        Ok(())
    }

    /// ScreenGroups.Delete: the screens' sheets marked deleted, then the screens and the group.
    pub fn screen_group_delete(&mut self, num: i64) -> Result<()> {
        let sheets = self.db.rows("SELECT SheetNum FROM screen WHERE ScreenGroupNum = ? AND SheetNum != 0", (num,))?;
        for r in sheets {
            self.db.execute("UPDATE sheet SET IsDeleted=1,ShowInTerminal=0 WHERE SheetNum = ?", (r[0].as_i64(),))?;
        }
        self.db.execute("DELETE FROM screen WHERE ScreenGroupNum = ?", (num,))?;
        self.db.execute("DELETE FROM screengroup WHERE ScreenGroupNum = ?", (num,))?;
        Ok(())
    }

    /// FormScreenGroups' Delete: refused while the group has screenings.
    pub fn screen_group_delete_from_list(&mut self, num: i64) -> Result<()> {
        if !self.screens_for_group(num)?.is_empty() {
            return fail("Not allowed to delete a screening group with items in it.");
        }
        self.screen_group_delete(num)
    }

    /// Screens.GetScreensForGroup: by their order in the group.
    pub fn screens_for_group(&mut self, num: i64) -> Result<Vec<Screen>> {
        Ok(self.db.select::<Screen>("WHERE ScreenGroupNum = ? ORDER BY ScreenGroupOrder", (num,))?)
    }

    pub fn screen_insert(&mut self, s: &mut Screen) -> Result<()> {
        s.screen_num = 0;
        s.screen_num = self.db.insert(s)?;
        Ok(())
    }

    pub fn screen_update(&mut self, s: &Screen) -> Result<()> {
        let Some(old) = self.db.select_one::<Screen>(s.screen_num)? else { return Ok(()) };
        self.db.update(s, &old)?;
        Ok(())
    }

    pub fn screen_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM screen WHERE ScreenNum = ?", (num,))?;
        Ok(())
    }

    /// Screens.DeleteForSheet: deleting a screening sheet deletes its screens.
    pub fn screen_delete_for_sheet(&mut self, sheet_num: i64) -> Result<()> {
        self.db.execute("DELETE FROM screen WHERE SheetNum = ?", (sheet_num,))?;
        Ok(())
    }

    /// ScreenPats.GetForScreenGroup.
    pub fn screen_pats(&mut self, group: i64) -> Result<Vec<ScreenPat>> {
        Ok(self.db.select::<ScreenPat>("WHERE ScreenGroupNum = ?", (group,))?)
    }

    pub fn screen_pat_insert(&mut self, p: &mut ScreenPat) -> Result<()> {
        p.screen_pat_num = 0;
        p.screen_pat_num = self.db.insert(p)?;
        Ok(())
    }

    /// Crud.ScreenPatCrud.Sync: new rows (key 0) inserted, changed ones updated, missing ones deleted.
    pub fn screen_pats_sync(&mut self, list: &mut [ScreenPat], old: &[ScreenPat]) -> Result<()> {
        for p in list.iter_mut() {
            if p.screen_pat_num == 0 {
                self.screen_pat_insert(p)?;
            } else if let Some(o) = old.iter().find(|o| o.screen_pat_num == p.screen_pat_num) {
                self.db.update(&*p, o)?;
            }
        }
        for o in old {
            if !list.iter().any(|p| p.screen_pat_num == o.screen_pat_num) {
                self.db.execute("DELETE FROM screenpat WHERE ScreenPatNum = ?", (o.screen_pat_num,))?;
            }
        }
        Ok(())
    }

    /// The screening group window's Screenings grid (FillGrid): a screen whose sheet now belongs to a patient other
    /// than its screened patient is deleted, with the message 24.3 shows.
    pub fn screens_grid(&mut self, group: i64, pats: &[ScreenPat]) -> Result<ScreensGrid> {
        let mut screens = self.screens_for_group(group)?;
        let medical = crate::clinics_reports::is_medical(&mut self.db, crate::clinics::current())?;
        let mut columns: Vec<(&'static str, f32)> = SCREEN_COLUMNS.to_vec();
        if !medical {
            columns.extend_from_slice(SCREEN_DENTAL_COLUMNS);
        }
        columns.push(("Comments", 100.0));
        let nums: Vec<String> = screens.iter().map(|s| s.sheet_num.to_string()).collect();
        let sheets = if nums.is_empty() { vec![] } else { self.db.select::<Sheet>(&format!("WHERE SheetNum IN ({})", nums.join(",")), ())? };
        let mut rows = vec![];
        let mut mismatch: Vec<Screen> = vec![];
        for s in &screens {
            let sp = pats.iter().find(|p| p.screen_pat_num == s.screen_pat_num);
            let sheet = sheets.iter().find(|x| x.sheet_num == s.sheet_num);
            if let (Some(sp), Some(sh)) = (sp, sheet) {
                if sh.pat_num != sp.pat_num {
                    mismatch.push(s.clone());
                    continue;
                }
            }
            let name = match sp {
                None => "Anonymous".to_string(),
                Some(sp) => {
                    let p = self.db.select_one::<Patient>(sp.pat_num)?.unwrap_or_default();
                    name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)
                }
            };
            let mut r = vec![s.screen_group_order.to_string(), name, s.grade_level.name().into(), s.age.to_string(), s.race_old.name().into(), s.gender.name().into(), s.urgency.name().into()];
            if !medical {
                for v in [s.has_caries, s.early_child_caries, s.caries_experience, s.existing_sealants, s.needs_sealants, s.missing_all_teeth] {
                    r.push(yes(v));
                }
            }
            r.push(s.comments.clone());
            rows.push(r);
        }
        let mut removed = None;
        if !mismatch.is_empty() {
            let sp_nums: Vec<i64> = mismatch.iter().map(|s| s.screen_pat_num).collect();
            let pat_nums: Vec<String> = pats.iter().filter(|p| sp_nums.contains(&p.screen_pat_num)).map(|p| p.pat_num.to_string()).collect();
            let list = if pat_nums.is_empty() { vec![] } else { self.db.select::<Patient>(&format!("WHERE PatNum IN ({}) ORDER BY PatNum", pat_nums.join(",")), ())? };
            let mut names = String::new();
            for (i, p) in list.iter().enumerate() {
                if i > 0 {
                    names += ", ";
                }
                if i == list.len() - 1 {
                    names += " and ";
                }
                names += &name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
            }
            removed = Some(format!("Screening sheet mismatch(es) encountered, removing the sheet(s) for {names} from the screening group."));
            let del: Vec<String> = mismatch.iter().map(|s| s.screen_num.to_string()).collect();
            self.db.execute(&format!("DELETE FROM screen WHERE ScreenNum IN ({})", del.join(",")), ())?;
            screens.retain(|s| !mismatch.iter().any(|m| m.screen_num == s.screen_num));
        }
        Ok(ScreensGrid { screens, rows, columns, removed })
    }

    /// The Patients for Screening grid (FillScreenPats): patient, permission, screened.
    pub fn screen_pats_rows(&mut self, pats: &[ScreenPat], screens: &[Screen]) -> Result<Vec<Vec<String>>> {
        let mut rows = vec![];
        for sp in pats {
            let p = self.db.select_one::<Patient>(sp.pat_num)?.unwrap_or_default();
            let screened = if screens.iter().any(|s| s.screen_pat_num == sp.screen_pat_num) { "X" } else { "" };
            rows.push(vec![name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i), sp.pat_screen_perm.name().into(), screened.into()]);
        }
        Ok(rows)
    }

    /// The custom screening sheets (SheetDefs.GetCustomForType), as the sheet box lists them after "Default".
    pub fn screening_sheet_defs(&mut self) -> Result<Vec<PickDef>> {
        self.sheet_picker_for(SheetTypeEnum::Screening)
    }

    /// SheetDefs.GetInternalOrCustom(Screening): the first custom screening sheet by description, else the internal one.
    pub fn screening_sheet_default(&mut self) -> Result<setup_sheets::Sheet> {
        if let Some(first) = self.screening_sheet_defs()?.into_iter().next() {
            return Ok(first.sheet);
        }
        self.screening_sheet_internal()
    }

    /// SheetsInternal.GetSheetDef(Screening).
    pub fn screening_sheet_internal(&mut self) -> Result<setup_sheets::Sheet> {
        let hq = self.sheets_hq()?;
        match setup_sheets::internal_sheet("Screening", hq) {
            Some(s) => Ok(s),
            None => fail("The internal screening sheet is missing."),
        }
    }

    /// A screening sheet as the group window makes it: SheetUtil.CreateSheet (default-language fields), the
    /// ScreenGroupNum parameter and, for a screened patient, PatNum and ProvNum, then FillFields and CalculateHeights.
    /// `pat` 0 makes an anonymous sheet.
    pub fn screening_sheet_create(&mut self, def: &setup_sheets::Sheet, group: i64, pat: i64, prov: Option<i64>) -> Result<Filled> {
        let Some(g) = self.db.select_one::<ScreenGroup>(group)? else { return fail("The screening group no longer exists.") };
        let d = &def.def;
        let fields: Vec<SheetField> = def.fields.iter().filter(|f| f.language.trim().is_empty()).map(crate::sheets_fill::field_from_def).collect();
        let now = chrono::Local::now().naive_local();
        let now = chrono::Timelike::with_nanosecond(&now, 0).unwrap_or(now);
        let sheet = Sheet {
            date_time_sheet: now,
            font_name: d.font_name.clone(),
            font_size: d.font_size,
            height: d.height,
            sheet_type: d.sheet_type,
            width: d.width,
            pat_num: pat,
            description: d.description.clone(),
            is_landscape: d.is_landscape,
            is_multi_page: d.is_multi_page,
            sheet_def_num: d.sheet_def_num,
            has_mobile_layout: d.has_mobile_layout,
            rev_id: d.rev_id,
            ..Default::default()
        };
        let mut params = vec![("ScreenGroupNum".to_string(), group.to_string())];
        if pat != 0 {
            params.push(("PatNum".to_string(), pat.to_string()));
        }
        if let Some(p) = prov {
            params.push(("ProvNum".to_string(), p.to_string()));
        }
        let mut f = Filled { sheet, fields, is_new: true, params, ..Default::default() };
        let patient = if pat != 0 { self.db.select_one::<Patient>(pat)? } else { None };
        let provider = match prov {
            Some(p) => self.db.select_one::<Provider>(p)?,
            None => None,
        };
        fill_screening(&mut f.fields, &g, patient.as_ref(), provider.as_ref(), self.today());
        match &patient {
            Some(p) => {
                self.replace_static(&mut f, p)?;
                self.fill_patient_images_pub(&mut f, p)?;
            }
            None => self.replace_static_no_patient(&mut f)?,
        }
        self.sheet_finish(&mut f)?;
        Ok(f)
    }

    /// GetStaticTextReplacements without a patient: only the date and the practice title; every other tag is removed.
    fn replace_static_no_patient(&mut self, f: &mut Filled) -> Result<()> {
        let title = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let today = chrono::Local::now().date_naive();
        let all = crate::sheets_fill::all_static_tags();
        let re = regex::Regex::new(r"\[(\w+)\]").unwrap();
        for x in f.fields.iter_mut().filter(|x| x.field_type == SheetFieldType::StaticText) {
            let tags: Vec<String> = re.captures_iter(&x.field_value).map(|c| c[1].to_string()).filter(|n| all.contains(&n.as_str())).collect();
            for t in tags {
                let v = match t.as_str() {
                    "dateToday" => short_date_raw(today),
                    "dateTodayLong" => today.format("%A, %B %-d, %Y").to_string(),
                    "practiceTitle" => title.clone(),
                    _ => String::new(),
                };
                x.field_value = x.field_value.replace(&format!("[{t}]"), &v);
            }
        }
        Ok(())
    }

    /// Screens.CreateScreenFromSheet: the screening's values read from the sheet's fields, then the screen inserted (or
    /// updated when it has a key). None when the sheet isn't a screening sheet with its ScreenGroupNum parameter.
    pub fn screen_from_sheet(&mut self, f: &Filled, screen: Option<Screen>) -> Result<Option<Screen>> {
        if f.sheet.sheet_type != SheetTypeEnum::Screening {
            return Ok(None);
        }
        let Some(group) = f.params.iter().find(|(n, _)| n == "ScreenGroupNum").map(|(_, v)| v.trim().parse::<i64>().unwrap_or(0)) else { return Ok(None) };
        let mut s = screen.unwrap_or_else(|| Screen { screen_group_num: group, ..Default::default() });
        s.sheet_num = f.sheet.sheet_num;
        screen_values(&mut s, &f.fields, self.today());
        if s.screen_num == 0 {
            self.screen_insert(&mut s)?;
        } else {
            self.screen_update(&s)?;
        }
        Ok(Some(s))
    }

    /// Screens.ProcessScreenChart: a patient's screening sheet charts sealants (D1351) treatment planned from the
    /// treatment chart and completed from the placement chart, and completes the procedures whose check boxes were
    /// newly checked (FluorideProc D1206, AssessmentProc D0191, "Proc:code").
    pub fn screen_chart_process(&mut self, sheet: &Sheet, fields: &[SheetField], types: ChartTypes, prov: i64, orig: &ChartOrig) -> Result<()> {
        if sheet.pat_num == 0 {
            return Ok(());
        }
        let pat = sheet.pat_num;
        let mut old: Vec<String> = vec![];
        for (k, (name, on)) in [("ChartSealantTreatment", types.tp), ("ChartSealantComplete", types.c)].into_iter().enumerate() {
            if !on {
                continue;
            }
            for x in fields.iter().filter(|x| x.field_type == SheetFieldType::ScreenChart && x.field_name == name) {
                let mut vals: Vec<String> = x.field_value.split(';').map(String::from).collect();
                if vals[0] == "1" {
                    continue;
                }
                vals.remove(0);
                if let Some(o) = &orig.charts[k] {
                    old = o.field_value.split(';').map(String::from).collect();
                    if !old.is_empty() {
                        old.remove(0);
                    }
                }
                self.screen_chart_helper(pat, &vals, k == 0, prov, &old)?;
                break;
            }
        }
        for x in fields {
            if x.field_type != SheetFieldType::CheckBox {
                continue;
            }
            if x.field_name != "FluorideProc" && x.field_name != "AssessmentProc" && !x.field_name.starts_with("Proc:") {
                continue;
            }
            let Some(o) = orig.procs.iter().find(|o| o.field_name == x.field_name && o.field_type == SheetFieldType::CheckBox) else { continue };
            if !o.field_value.is_empty() || x.field_value != "X" {
                continue;
            }
            let code = match x.field_name.as_str() {
                "FluorideProc" => "D1206".to_string(),
                "AssessmentProc" => "D0191".to_string(),
                n => n.chars().skip(5).collect(),
            };
            let code_num = self.screen_code_num(&code)?;
            if self.screen_create_proc(pat, code_num, "", "", ProcStat::C, prov)?.is_some() {
                security_log::write(&mut self.db, &self.user.clone(), EnumPermType::ProcEdit, pat, &format!("{code} treatment planned during screening."), 0)?;
            }
        }
        Ok(())
    }

    /// ProcedureCodes.GetCodeNum (0 when the code isn't there).
    pub fn screen_code_num(&mut self, code: &str) -> Result<i64> {
        Ok(self.db.rows("SELECT CodeNum FROM procedurecode WHERE ProcCode = ?", (code,))?.first().map_or(0, |r| r[0].as_i64()))
    }

    /// ProcessScreenChartHelper: each tooth whose sealant surfaces changed since the sheet was opened gets its sealant.
    fn screen_chart_helper(&mut self, pat: i64, vals: &[String], tp: bool, prov: i64, old: &[String]) -> Result<()> {
        let sealant = self.screen_code_num("D1351")?;
        for (i, v) in vals.iter().enumerate() {
            if !v.contains('S') {
                continue;
            }
            let new: Vec<&str> = v.split(',').collect();
            let orig: Vec<&str> = old.get(i).map(|o| o.split(',').collect()).unwrap_or_else(|| vec![""]);
            fn at<'a>(l: &[&'a str], j: usize) -> &'a str {
                l.get(j).copied().unwrap_or("")
            }
            let changed = (0..orig.len()).any(|j| (at(&new, j) == "S") != (at(&orig, j) == "S"));
            if !changed {
                continue;
            }
            let (tooth_num, molar, right, ling) = match i {
                0..=1 => (i + 2, true, true, true),
                2..=3 => (i + 2, false, true, true),
                4..=5 => (i + 8, false, false, true),
                6..=7 => (i + 8, true, false, true),
                8..=9 => (i + 10, true, false, false),
                10..=11 => (i + 10, false, false, false),
                12..=13 => (i + 16, false, true, false),
                _ => (i + 16, true, true, false),
            };
            let mut surf = String::new();
            if molar {
                let (a, b) = if right { ("D", "M") } else { ("M", "D") };
                if at(&new, 0) == "S" {
                    surf += a;
                }
                if at(&new, 1) == "S" {
                    surf += b;
                }
                if at(&new, 2) == "S" {
                    surf += if ling { "L" } else { "B" };
                }
            } else if at(&new, 2) == "S" {
                surf = "O".into();
            }
            let tooth = tooth_num.to_string();
            let surf = surf_tidy_for_display(&surf, &tooth);
            let existing = self.db.select::<Procedure>("WHERE PatNum = ? AND Surf = ? AND ToothNum = ? AND ProcStatus = ? LIMIT 1", (pat, surf.clone(), tooth.clone(), ProcStat::TP.0))?.into_iter().next();
            let user = self.user.clone();
            if tp {
                if existing.is_some() {
                    continue;
                }
                if let Some(p) = self.screen_create_proc(pat, sealant, &surf, &tooth, ProcStat::TP, prov)? {
                    security_log::write(&mut self.db, &user, EnumPermType::ProcEdit, pat, &format!("D1351 treatment planned during screening with tooth {} and surface {}", p.tooth_num, p.surf), 0)?;
                }
            } else {
                let p = match existing {
                    None => self.screen_create_proc(pat, sealant, &surf, &tooth, ProcStat::C, prov)?,
                    Some(mut p) => {
                        let old_p = p.clone();
                        let today = self.today();
                        p.proc_status = ProcStat::C;
                        p.date_entry_c = today;
                        p.proc_date = today;
                        p.prov_num = prov;
                        let note = ProcNote::default();
                        self.update_proc_completing_pub(&mut p, &old_p, &note, &(String::new(), 0, false, String::new()), false)?;
                        Some(p)
                    }
                };
                if let Some(p) = p {
                    security_log::write(&mut self.db, &user, EnumPermType::ProcComplCreate, pat, &format!("D1351 set complete during screening with tooth {} and surface {}", p.tooth_num, p.surf), 0)?;
                }
            }
        }
        if !tp {
            self.recall_synch(pat)?;
        }
        Ok(())
    }

    /// Procedures.CreateProcForPatNum: a procedure for the patient dated today with its fee and estimates; None for a
    /// missing code.
    pub fn screen_create_proc(&mut self, pat_num: i64, code_num: i64, surf: &str, tooth: &str, status: ProcStat, prov: i64) -> Result<Option<Procedure>> {
        if code_num < 1 {
            return Ok(None);
        }
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(None) };
        let prov = if prov == 0 { self.pat_prov_num(pat_num)? } else { prov };
        let today = self.today();
        let clinic = crate::clinics::current();
        let data = self.ins_data(pat_num)?;
        let mut p = Procedure {
            pat_num,
            clinic_num: clinic,
            proc_status: status,
            prov_num: prov,
            surf: surf.to_string(),
            tooth_num: tooth.to_string(),
            code_num,
            proc_date: today,
            date_tp: today,
            // The Procedure constructor.
            unit_qty: 1,
            icd_version: self.db.pref("DxIcdVersion")?.and_then(|v| v.parse().ok()).unwrap_or(0),
            ..Default::default()
        };
        let sched = self.fee_sched_for(&data, prov);
        p.proc_fee = self.fee_amount0(&data, code_num, sched, clinic, prov)?;
        let primary = data.pat_plans.first().map(|pp| data.sub(pp.ins_sub_num).plan_num).and_then(|n| data.plan(n).cloned());
        if primary.is_some_and(|pl| pl.plan_type == "p") {
            let prov_sched = self.db.select_one::<Provider>(prov)?.map_or(0, |x| x.fee_sched);
            let prov_fee = self.fee_amount0(&data, code_num, prov_sched, clinic, prov)?;
            p.proc_fee = p.proc_fee.max(prov_fee);
        }
        let code = self.db.select_one::<ProcedureCode>(code_num)?.unwrap_or_default();
        p.base_units = code.base_units;
        p.site_num = pat.site_num;
        p.rev_code = code.revenue_code_default.clone();
        p.date_entry_c = today;
        // Clinics.GetPlaceService.
        p.place_service = match self.db.select_one::<Clinic>(clinic)? {
            Some(c) if clinic != 0 => c.default_place_service,
            _ => PlaceOfService(self.db.pref("DefaultProcedurePlaceService")?.and_then(|v| v.parse().ok()).unwrap_or(0)),
        };
        // Procedures.Insert.
        p.sec_user_num_entry = self.user.user_num;
        p.date_complete = if status == ProcStat::C { today } else { cd_model::table::MIN_DATE };
        self.dp_before_insert(&mut p)?;
        self.db.insert(&mut p)?;
        self.dp_after_insert(&p)?;
        let saved = self.db.select_one::<Procedure>(p.proc_num)?.unwrap_or(p);
        let mut cps = vec![];
        self.compute_estimates(&saved, &mut cps, true, &data, None, true)?;
        Ok(Some(saved))
    }
}

/// The lists the screening group window fills its boxes from.
#[derive(Clone, Debug, Default)]
pub struct GroupLists {
    /// Providers.GetDeepCopy(true): not hidden, by item order.
    pub provs: Vec<Provider>,
    /// Counties.GetListNames.
    pub counties: Vec<String>,
    /// The sites' descriptions (the Grade School box).
    pub schools: Vec<String>,
    /// The custom screening sheets.
    pub sheet_defs: Vec<PickDef>,
    /// ScreeningsUseSheets.
    pub use_sheets: bool,
}

/// FormScreenGroupEdit: the group's boxes, its screenings and its patients.
#[derive(Clone, Debug, Default)]
pub struct GroupEdit {
    pub group: ScreenGroup,
    pub is_new: bool,
    pub lists: GroupLists,
    pub pats: Vec<ScreenPat>,
    /// The patients as loaded (and as added), for the sync on Save.
    pub pats_old: Vec<ScreenPat>,
    pub grid: ScreensGrid,
    pub pat_rows: Vec<Vec<String>>,
    pub date: String,
    pub description: String,
    pub prov_name: String,
    pub prov: Option<usize>,
    pub county: Option<usize>,
    pub school: Option<usize>,
    /// A school not in the list shows as text with nothing selected (SetSelectedKey with a missing key).
    pub school_text: String,
    pub place: usize,
    /// 0 for Default, else the custom sheet's place in the list plus one.
    pub sheet: usize,
}

/// FormScreenEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct ScreenEdit {
    pub screen: Screen,
    pub is_new: bool,
    /// The screened patient's row (None for anonymous).
    pub pat: Option<ScreenPat>,
    pub name: String,
    pub order: String,
    pub gender: PatientGender,
    pub race: PatientRaceOld,
    pub grade: i64,
    pub age: String,
    pub urgency: TreatmentUrgency,
    /// HasCaries, NeedsSealants, CariesExperience, EarlyChildCaries, ExistingSealants, MissingAllTeeth.
    pub checks: [YN; 6],
    pub birthdate: String,
    pub comments: String,
    /// A medical practice or clinic hides the six boxes (and saves them unchecked).
    pub medical: bool,
}

/// The six boxes' captions, in ScreenEdit.checks' order.
pub const SCREEN_CHECKS: [&str; 6] = ["Has Caries", "Needs Sealants", "Caries Experience", "Early Child Caries", "Existing Sealants", "Missing All Teeth"];

/// checkBox_Click: the boxes' own order of three states (Unknown, then No... as 24.3 cycles them: Indeterminate to
/// Unchecked, Checked to Indeterminate, Unchecked to Checked).
pub fn cycle(v: YN) -> YN {
    match v {
        YN::Unknown => YN::No,
        YN::Yes => YN::Unknown,
        _ => YN::Yes,
    }
}

impl Session {
    pub fn screen_group_lists(&mut self) -> Result<GroupLists> {
        let provs = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let counties = self.db.rows("SELECT CountyName FROM county ORDER BY CountyName", ())?.iter().map(|r| r[0].as_str()).collect();
        let schools = self.db.rows("SELECT Description FROM site ORDER BY Description", ())?.iter().map(|r| r[0].as_str()).collect();
        let sheet_defs = self.screening_sheet_defs()?;
        let use_sheets = matches!(self.db.pref("ScreeningsUseSheets")?.unwrap_or_default().trim(), "1" | "true" | "True");
        Ok(GroupLists { provs, counties, schools, sheet_defs, use_sheets })
    }

    /// FormScreenGroups' Add: the last group listed is "remembered" (its boxes copied), dated today.
    pub fn screen_group_new(&mut self, listed: &[ScreenGroup]) -> ScreenGroup {
        let mut g = listed.last().cloned().unwrap_or_default();
        g.screen_group_num = 0;
        g.sg_date = self.today();
        g
    }

    /// FormScreenGroup_Load: a new group is inserted at once; the screenings and patients are read and the boxes
    /// filled (the provider's box sets the screener's name to the provider's).
    pub fn screen_group_open(&mut self, mut group: ScreenGroup, is_new: bool) -> Result<GroupEdit> {
        if is_new {
            self.screen_group_insert(&mut group)?;
        }
        let pats = self.screen_pats(group.screen_group_num)?;
        let lists = self.screen_group_lists()?;
        let mut e = GroupEdit { pats_old: pats.clone(), pats, is_new, ..Default::default() };
        e.grid = self.screens_grid(group.screen_group_num, &e.pats)?;
        e.pat_rows = self.screen_pats_rows(&e.pats, &e.grid.screens)?;
        e.date = crate::format::short_date_raw(group.sg_date);
        e.description = group.description.clone();
        e.prov_name = group.prov_name.clone();
        e.prov = lists.provs.iter().position(|p| p.prov_num == group.prov_num);
        if let Some(i) = e.prov {
            e.prov_name = format!("{}, {}", lists.provs[i].l_name, lists.provs[i].f_name);
        }
        e.county = lists.counties.iter().position(|c| *c == group.county);
        e.school = lists.schools.iter().position(|c| *c == group.grade_school);
        if e.school.is_none() && !group.grade_school.is_empty() {
            e.school_text = group.grade_school.clone();
        }
        e.place = group.place_service.0.max(0) as usize;
        if lists.use_sheets {
            e.sheet = if group.sheet_def_num == 0 { 0 } else { lists.sheet_defs.iter().position(|d| d.sheet.def.sheet_def_num == group.sheet_def_num).map_or(0, |i| i + 1) };
        }
        e.lists = lists;
        e.group = group;
        Ok(e)
    }

    /// FillGrid and FillScreenPats again.
    pub fn screen_group_refresh(&mut self, e: &mut GroupEdit) -> Result<()> {
        e.grid = self.screens_grid(e.group.screen_group_num, &e.pats)?;
        e.pat_rows = self.screen_pats_rows(&e.pats, &e.grid.screens)?;
        Ok(())
    }

    /// butAddPat_Click after the patient is picked: refused for a patient already in the group, else the row is
    /// inserted at once with permission Unknown. Err carries the message and the row to select.
    pub fn screen_group_add_pat(&mut self, e: &mut GroupEdit, pat_num: i64) -> std::result::Result<(), (String, Option<usize>)> {
        if let Some(i) = e.pats.iter().position(|p| p.pat_num == pat_num) {
            return Err(("Cannot add patient already in screen group.".into(), Some(i)));
        }
        let mut sp = ScreenPat { pat_num, pat_screen_perm: PatScreenPerm::Unknown, screen_group_num: e.group.screen_group_num, ..Default::default() };
        self.screen_pat_insert(&mut sp).map_err(|x| (x.0, None))?;
        e.pats.push(sp.clone());
        e.pats_old.push(sp);
        e.pat_rows = self.screen_pats_rows(&e.pats, &e.grid.screens).map_err(|x| (x.0, None))?;
        Ok(())
    }

    /// butSave_Click: the description required, the boxes into the group, the patients synced, the group updated.
    pub fn screen_group_save(&mut self, e: &mut GroupEdit) -> Result<()> {
        if e.description.is_empty() {
            return fail("Description field cannot be blank.");
        }
        let Some(date) = crate::format::parse_short_date(&e.date) else { return fail("Date invalid") };
        let g = &mut e.group;
        g.sg_date = date;
        g.description = e.description.clone();
        g.prov_name = e.prov_name.clone();
        g.prov_num = e.prov.map_or(0, |i| e.lists.provs[i].prov_num);
        g.county = e.county.map_or(String::new(), |i| e.lists.counties[i].clone());
        g.grade_school = e.school.map_or(String::new(), |i| e.lists.schools[i].clone());
        g.place_service = PlaceOfService(e.place as i64);
        g.sheet_def_num = if e.sheet < 1 { 0 } else { e.lists.sheet_defs[e.sheet - 1].sheet.def.sheet_def_num };
        let g = g.clone();
        let old = e.pats_old.clone();
        self.screen_pats_sync(&mut e.pats, &old)?;
        self.screen_group_update(&g)
    }

    /// The sheet a group's Start Screens uses: Default is the internal sheet, else the custom one chosen.
    pub fn screen_group_sheet(&mut self, e: &GroupEdit) -> Result<setup_sheets::Sheet> {
        if e.sheet == 0 {
            return self.screening_sheet_internal();
        }
        Ok(e.lists.sheet_defs[e.sheet - 1].sheet.clone())
    }

    /// The provider chosen in the group window (0 for none).
    pub fn screen_group_prov(e: &GroupEdit) -> i64 {
        e.prov.map_or(0, |i| e.lists.provs[i].prov_num)
    }

    /// The screening for a patient as StartScreensForPats starts it: the last screening copied (or a new one), the
    /// order one more, then the patient's age and birthdate (when known), sex, an unknown grade only when the patient's
    /// is unknown, race unknown and the patient's urgency.
    pub fn screen_for_pat_new(&mut self, e: &GroupEdit, sp: &ScreenPat) -> Result<Screen> {
        let mut s = match e.grid.screens.last() {
            None => Screen { screen_group_order: 1, ..Default::default() },
            Some(last) => {
                let mut s = last.clone();
                s.screen_group_order += 1;
                s
            }
        };
        let p = self.db.select_one::<Patient>(sp.pat_num)?.unwrap_or_default();
        if p.birthdate != cd_model::table::MIN_DATE {
            s.age = crate::report_lists::date_to_age(p.birthdate, self.today()).clamp(0, 255) as u8;
            s.birthdate = p.birthdate;
        }
        s.gender = p.gender;
        if p.grade_level == PatientGrade::Unknown {
            s.grade_level = p.grade_level;
        }
        s.race_old = PatientRaceOld::Unknown;
        s.urgency = p.urgency;
        Ok(s)
    }

    /// The anonymous screening AddAnonymousScreens starts: the last one's values (or a new one), the order one more,
    /// sex and race unknown.
    pub fn screen_anonymous_new(e: &GroupEdit) -> Screen {
        let mut s = match e.grid.screens.last() {
            None => Screen { screen_group_order: 1, ..Default::default() },
            Some(last) => {
                let mut s = last.clone();
                s.screen_group_order += 1;
                s
            }
        };
        s.gender = PatientGender::Unknown;
        s.race_old = PatientRaceOld::Unknown;
        s
    }

    /// FormScreenEdit_Load.
    pub fn screen_edit_open(&mut self, screen: Screen, is_new: bool, pat: Option<ScreenPat>) -> Result<ScreenEdit> {
        let medical = crate::clinics_reports::is_medical(&mut self.db, crate::clinics::current())?;
        let mut s = screen;
        let name = match &pat {
            None => {
                s.screen_pat_num = 0;
                "Anonymous".to_string()
            }
            Some(sp) => {
                s.screen_pat_num = sp.screen_pat_num;
                let p = self.db.select_one::<Patient>(sp.pat_num)?.unwrap_or_default();
                name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)
            }
        };
        let mut checks = [s.has_caries, s.needs_sealants, s.caries_experience, s.early_child_caries, s.existing_sealants, s.missing_all_teeth];
        if medical {
            checks = [YN::No; 6];
        }
        Ok(ScreenEdit {
            order: s.screen_group_order.to_string(),
            gender: s.gender,
            race: s.race_old,
            grade: s.grade_level.0,
            age: if s.age == 0 { String::new() } else { s.age.to_string() },
            urgency: s.urgency,
            checks,
            birthdate: crate::format::short_date(s.birthdate),
            comments: s.comments.clone(),
            medical,
            name,
            is_new,
            pat,
            screen: s,
        })
    }

    /// butSave_Click: the boxes checked (Order, Age and Birthdate as their Validating events check them), then the
    /// screening inserted or updated in the group.
    pub fn screen_edit_save(&mut self, e: &mut ScreenEdit, group: i64) -> Result<()> {
        let Ok(order) = e.order.trim().parse::<i32>() else { return fail("Order invalid.") };
        if e.age == "0" {
            e.age.clear();
        }
        if !e.age.is_empty() && e.age.trim().parse::<i32>().is_err() {
            return fail("Age invalid.");
        }
        let birth = if e.birthdate.is_empty() {
            None
        } else {
            match crate::format::parse_short_date(&e.birthdate) {
                Some(d) => Some(d),
                None => return fail("Birthdate invalid."),
            }
        };
        let s = &mut e.screen;
        s.screen_group_order = order;
        s.screen_group_num = group;
        s.gender = e.gender;
        s.race_old = e.race;
        s.grade_level = PatientGrade(e.grade);
        s.age = match (birth, e.age.is_empty()) {
            (Some(b), true) => crate::report_lists::date_to_age(b, chrono::Local::now().date_naive()).clamp(0, 255) as u8,
            (_, false) => e.age.trim().parse::<i64>().unwrap_or(0).clamp(0, 255) as u8,
            _ => 0,
        };
        s.urgency = e.urgency;
        let c = e.checks;
        (s.has_caries, s.needs_sealants, s.caries_experience, s.early_child_caries, s.existing_sealants, s.missing_all_teeth) = (c[0], c[1], c[2], c[3], c[4], c[5]);
        s.birthdate = birth.unwrap_or(cd_model::table::MIN_DATE);
        s.comments = e.comments.clone();
        if e.is_new {
            let mut n = s.clone();
            self.screen_insert(&mut n)?;
            *s = n;
        } else {
            let n = s.clone();
            self.screen_update(&n)?;
        }
        Ok(())
    }

    /// gridScreenPats_CellDoubleClick after the patient window saved: the patient's screenings take the birthdate
    /// and age (when the birthdate is known), the sex, and the grade (when known).
    pub fn screen_group_pat_edited(&mut self, e: &mut GroupEdit, pat_num: i64) -> Result<()> {
        let Some(sp) = e.pats.iter().find(|p| p.pat_num == pat_num).cloned() else { return Ok(()) };
        let p = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let today = self.today();
        let mut list = e.grid.screens.clone();
        for s in list.iter_mut().filter(|s| s.screen_pat_num == sp.screen_pat_num) {
            if p.birthdate != cd_model::table::MIN_DATE {
                s.birthdate = p.birthdate;
                s.age = crate::report_lists::date_to_age(p.birthdate, today).clamp(0, 255) as u8;
            }
            s.gender = p.gender;
            if p.grade_level != PatientGrade::Unknown {
                s.grade_level = p.grade_level;
            }
            self.screen_update(s)?;
        }
        self.screen_group_refresh(e)
    }
}

/// SheetFiller.FillFieldsForScreening.
pub fn fill_screening(fields: &mut [SheetField], g: &ScreenGroup, pat: Option<&Patient>, prov: Option<&Provider>, today: NaiveDate) {
    for x in fields.iter_mut() {
        match x.field_name.as_str() {
            "Description" => x.field_value = g.description.clone(),
            "DateScreenGroup" => x.field_value = short_date_raw(g.sg_date),
            "ProvName" => x.field_value = prov.map_or(g.prov_name.clone(), |p| format!("{}, {}", p.l_name, p.f_name)),
            "PlaceOfService" => x.field_value = format!("{}{}", g.place_service.name(), x.field_value),
            "County" => x.field_value = g.county.clone(),
            "GradeSchool" => x.field_value = g.grade_school.clone(),
            _ => {}
        }
        let Some(p) = pat else { continue };
        match x.field_name.as_str() {
            "Birthdate" => x.field_value = short_date_raw(p.birthdate),
            "Age" => x.field_value = crate::report_lists::date_to_age(p.birthdate, today).to_string(),
            "FName" => x.field_value = p.f_name.clone(),
            "LName" => x.field_value = p.l_name.clone(),
            "MiddleI" => x.field_value = p.middle_i.clone(),
            "Preferred" => x.field_value = p.preferred.clone(),
            "Gender" => x.field_value = format!("{}{}", p.gender.name(), x.field_value),
            "GradeLevel" => x.field_value = format!("{}{}", p.grade_level.name(), x.field_value),
            "Race/Ethnicity" => x.field_value = format!("Unknown{}", x.field_value),
            "Urgency" => x.field_value = format!("{}{}", p.urgency.name(), x.field_value),
            _ => {}
        }
    }
}

/// Enum.TryParse on a name (case sensitive, as 24.3 calls it), or a number.
fn parse_enum(text: &str, names: impl Fn(i64) -> &'static str, count: i64) -> i64 {
    let t = text.trim();
    if let Ok(n) = t.parse::<i64>() {
        return n;
    }
    (0..count).find(|&i| names(i) == t).unwrap_or(0)
}

/// CreateScreenFromSheet's reading of the fields into the screen.
pub fn screen_values(s: &mut Screen, fields: &[SheetField], today: NaiveDate) {
    let first = |v: &str| v.split(';').next().unwrap_or("").to_string();
    for x in fields {
        let v = &x.field_value;
        match x.field_name.as_str() {
            "Gender" => {
                let t = v.trim().to_lowercase();
                s.gender = if t.starts_with('m') {
                    PatientGender::Male
                } else if t.starts_with('f') {
                    PatientGender::Female
                } else {
                    PatientGender::Unknown
                };
            }
            "Race/Ethnicity" => s.race_old = PatientRaceOld(parse_enum(&first(v), |i| PatientRaceOld(i).name(), 11)),
            "GradeLevel" => s.grade_level = PatientGrade(parse_enum(&first(v), |i| PatientGrade(i).name(), 17)),
            "Age" => {
                if s.age != 0 {
                    continue;
                }
                s.age = v.trim().parse::<u8>().unwrap_or(0);
            }
            "Urgency" => s.urgency = TreatmentUrgency(parse_enum(&first(v), |i| TreatmentUrgency(i).name(), 4)),
            "ChartSealantTreatment" => {
                s.has_caries = if v.contains('C') { YN::Yes } else { YN::No };
                s.needs_sealants = if v.contains('S') { YN::Yes } else { YN::No };
            }
            "CariesExperience" => s.caries_experience = if v == "X" { YN::Yes } else { YN::No },
            "EarlyChildCaries" => s.early_child_caries = if v == "X" { YN::Yes } else { YN::No },
            "ExistingSealants" => s.existing_sealants = if v == "X" { YN::Yes } else { YN::No },
            "MissingAllTeeth" => s.missing_all_teeth = if v == "X" { YN::Yes } else { YN::No },
            "Birthdate" => {
                let birth = crate::format::parse_short_date(v).unwrap_or(cd_model::table::MIN_DATE);
                s.birthdate = birth;
                if fields.iter().find(|y| y.field_name == "Age").is_some_and(|a| a.field_value.is_empty()) {
                    s.age = crate::report_lists::date_to_age(birth, today).clamp(0, 255) as u8;
                }
            }
            "Comments" => s.comments = v.clone(),
            _ => {}
        }
    }
}

/// Tooth.SurfTidyForDisplay (US): the surfaces in the order M O I D B F V L, O and B only on posterior teeth, I and
/// F only on anterior ones (or with no tooth).
pub fn surf_tidy_for_display(surf: &str, tooth: &str) -> String {
    let up: Vec<String> = surf.chars().map(|c| c.to_uppercase().to_string()).collect();
    let has = |c: &str| up.iter().any(|x| x == c);
    let post = tooth.is_empty() || is_posterior(tooth);
    let ant = tooth.is_empty() || crate::chart_entry::is_anterior(tooth);
    let mut s = String::new();
    if has("M") {
        s += "M";
    }
    if post && has("O") {
        s += "O";
    }
    if ant && has("I") {
        s += "I";
    }
    if has("D") {
        s += "D";
    }
    if post && has("B") {
        s += "B";
    }
    if ant && has("F") {
        s += "F";
    }
    if has("V") {
        s += "V";
    }
    if has("L") {
        s += "L";
    }
    s
}

/// The sheet editor's ScreenChart button (butScreenChart_Click): the placement chart first, then the treatment chart;
/// a third is refused.
pub fn new_chart_field(fields: &[SheetFieldDef]) -> std::result::Result<SheetFieldDef, &'static str> {
    let has = |n: &str| fields.iter().any(|x| x.field_type == SheetFieldType::ScreenChart && x.field_name == n);
    let name = if !has("ChartSealantComplete") {
        "ChartSealantComplete"
    } else if !has("ChartSealantTreatment") {
        "ChartSealantTreatment"
    } else {
        return Err("Only two charts are allowed per screening sheet.");
    };
    Ok(SheetFieldDef { field_type: SheetFieldType::ScreenChart, field_name: name.into(), field_value: CHART_DEFAULT.into(), width: 731, height: 128, ..Default::default() })
}

/// FormSheetFieldChart_Load: an old value without the chart type gets "0;" in front.
pub fn chart_field_load(value: &str) -> String {
    if !value.starts_with('0') && !value.starts_with('1') {
        return format!("0;{value}");
    }
    value.to_string()
}

/// FormSheetFieldChart's Save: permanent keeps the surfaces, primary starts a blank primary chart.
pub fn chart_field_save(value: &str, primary: bool) -> String {
    if primary {
        return CHART_PRIMARY.into();
    }
    format!("0;{}", value.get(2..).unwrap_or(""))
}

/// DrawScreenChart's caption in the sheet editor.
pub fn chart_caption(f: &SheetFieldDef) -> String {
    let kind = if f.field_value.starts_with('1') { "primary teeth" } else { "permanent teeth" };
    format!("(screen chart {} {kind})", f.field_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_round_trip_and_defaults() {
        let c = Chart::parse(CHART_DEFAULT);
        assert_eq!(c.value(), CHART_DEFAULT);
        assert_eq!(c.teeth[0].label, "2");
        assert_eq!(c.teeth[8].label, "18");
        assert_eq!(c.teeth[8].rect.0, 6 + 7 * 89);
        let mut c = c;
        c.teeth[0].pick(0, "S");
        c.teeth[0].pick(1, "None");
        assert_eq!(c.teeth[0].sel, ["S".to_string(), "m".into(), "ling".into()]);
        c.teeth[2].pick(2, "None");
        assert_eq!(c.teeth[2].sel[2], "");
        let p = Chart::parse(CHART_PRIMARY);
        assert_eq!(p.teeth.len(), 20);
        // 24.3's primary value has 21 groups and a trailing ';'; the chart writes back the 20 it shows.
        assert_eq!(p.value(), format!("1;{}", vec![",,"; 20].join(";")));
        assert_eq!(p.teeth[10].label, "K");
        assert_eq!(p.teeth[10].rect.0, 6 + 9 * 72);
    }

    #[test]
    fn raw_screening_report() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        assert_eq!(crate::report_raw::screening_raw_dates(d(2026, 12, 25)), (d(2026, 11, 1), d(2026, 11, 30)));
        assert_eq!(crate::report_raw::screening_raw_dates(d(2027, 1, 3)), (d(2026, 12, 1), d(2026, 12, 31)));
        let q = crate::report_raw::screening_raw_sql(d(2026, 11, 1), d(2026, 11, 30), true);
        assert!(!q.contains("HasCaries") && q.ends_with("WHERE SGDate >= '2026-11-01' AND SGDate <= '2026-11-30'"));
        assert!(crate::report_raw::screening_raw_sql(d(2026, 11, 1), d(2026, 11, 30), false).contains("Urgency,HasCaries,"));
    }

    #[test]
    fn surfaces() {
        assert_eq!(surf_tidy_for_display("DML", "3"), "MDL");
        assert_eq!(surf_tidy_for_display("O", "4"), "O");
        assert_eq!(surf_tidy_for_display("MDB", "30"), "MDB");
    }
}
