//! Lists > Recall: Postcards, Labels (FormRecallList.butPostcards_Click, butLabels_Click, pdCards_PrintPage,
//! pdLabels_PrintPage) with Recalls.GetAddrTable, and the bookkeeping after a good print (ProcessComms: a recall commlog per
//! patient, the reminder-sent event, the recall's status set to the mailed status).
use crate::recall_list::{RecallListRow, RecallListView};
use crate::sheets_print::{draw_text, p, Align, Doc, Mode, Op, Page};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{NaiveDate, Timelike};
use std::cmp::Ordering;

/// MapPanel.FitTextOld's font size: TextRenderer.MeasureText's width of the text (its widest line, with GDI's
/// padding of a sixth of the font's height each side); at or past the box's width the size shrinks by the ratio, to
/// no less than 2 points.
pub fn fit_text_old_size(text: &str, size: f32, box_width: f32) -> f32 {
    let width = text.split(['\r', '\n']).map(|l| gdi_line_width(l, "Microsoft Sans Serif", size)).max().unwrap_or(0) + 8;
    let width = width as f32;
    if width >= box_width {
        (size * (box_width / width)).max(2.0)
    } else {
        size
    }
}

/// A line's width as GDI lays it out: the font at a whole pixel size (the em rounded), each glyph's hinted width
/// from the font's hdmx table at that size, else its advance rounded to a pixel.
fn gdi_line_width(line: &str, font: &str, size: f32) -> i32 {
    let Some((data, index)) = crate::sheets_fill::measure::face_data(font, false) else { return (line.chars().count() as f32 * size * 0.6) as i32 };
    let Ok(face) = ttf_parser::Face::parse(data, index) else { return 0 };
    let ppem = (size * 96.0 / 72.0).round() as u8;
    let upem = face.units_per_em() as f32;
    // hdmx: version, number of records, record size; each record: pixel size, max width, then a width per glyph.
    let hdmx = face.raw_face().table(ttf_parser::Tag::from_bytes(b"hdmx")).and_then(|t| {
        if t.len() < 8 {
            return None;
        }
        let n = u16::from_be_bytes([t[2], t[3]]) as usize;
        let rec = u32::from_be_bytes([t[4], t[5], t[6], t[7]]) as usize;
        (0..n).map(|k| 8 + k * rec).find(|&o| t.get(o) == Some(&ppem)).map(|o| &t[o + 2..(o + rec).min(t.len())])
    });
    line.chars()
        .map(|c| {
            let Some(g) = face.glyph_index(c) else { return 0 };
            if let Some(w) = hdmx.and_then(|h| h.get(g.0 as usize)) {
                return *w as i32;
            }
            (face.glyph_hor_advance(g).unwrap_or(0) as f32 * ppem as f32 / upem).round() as i32
        })
        .sum()
}

/// A row of Recalls.GetAddrTable.
#[derive(Clone, Debug, Default)]
pub struct AddrRow {
    pub address: String,
    pub city: String,
    pub clinic_num: i64,
    pub date_due: String,
    pub fam_list: String,
    pub guar_l_name: String,
    pub num_reminders: i64,
    pub pat_name_f: String,
    pub pat_name_fl: String,
    pub pat_nums: String,
    pub recall_nums: String,
    pub state: String,
    pub zip: String,
    pub language: String,
}

/// A raw row (GetAddrTableRaw).
#[derive(Clone, Debug, Default)]
struct Raw {
    address: String,
    guar_address: String,
    billing_type: String,
    address2: String,
    guar_address2: String,
    city: String,
    guar_city: String,
    clinic_num: i64,
    guar_clinic_num: i64,
    date_due: NaiveDate,
    f_name: String,
    guar_f_name: String,
    guarantor: i64,
    l_name: String,
    guar_l_name: String,
    max_date_due: NaiveDate,
    middle_i: String,
    num_reminders: i64,
    pat_num: i64,
    preferred: String,
    recall_num: i64,
    state: String,
    guar_state: String,
    zip: String,
    guar_zip: String,
    language: String,
    guar_language: String,
}

/// .NET's culture-insensitive enough string compare for names (String.CompareTo).
fn cmp(a: &str, b: &str) -> Ordering {
    crate::format::compare_codes(a, b)
}

fn short(d: NaiveDate) -> String {
    crate::format::short_date(d)
}

/// Patients.GetNameFLnoPref.
fn name_fl(l: &str, f: &str, m: &str) -> String {
    let mut r = f.to_string();
    let space = |r: &mut String| {
        if !r.is_empty() && !r.ends_with(' ') {
            r.push(' ');
        }
    };
    if !m.trim().is_empty() {
        space(&mut r);
        r += m;
    }
    space(&mut r);
    r += l;
    r
}

/// CultureInfo.ThreeLetterISOLanguageName for the office's language and region, for the common languages.
fn three_letter(region: &str) -> String {
    let two = region.split('-').next().unwrap_or("").to_lowercase();
    match two.as_str() {
        "" | "en" => "eng",
        "es" => "spa",
        "fr" => "fra",
        "de" => "deu",
        "pt" => "por",
        "it" => "ita",
        "nl" => "nld",
        "zh" => "zho",
        "vi" => "vie",
        "ko" => "kor",
        "ru" => "rus",
        "ar" => "ara",
        _ => return two,
    }
    .to_string()
}

impl Session {
    /// IsGridEmpty, IsStatusSet(RecallStatusMailed) and IsAnyPatToContact for postcards or labels: when no row is
    /// chosen, the mail patients without a status are chosen. Returns the question to ask first when rows were chosen
    /// that way ("Preview postcards for all of the selected patients?"), or None.
    pub fn recall_mail_pick(&mut self, v: &RecallListView, selected: &mut Vec<usize>, preview: &str) -> Result<Option<String>> {
        if v.rows.is_empty() {
            return fail("There are no Patients in the table.  Must have at least one.");
        }
        if self.db.pref("RecallStatusMailed")?.and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or(0) == 0 {
            return fail("You need to set a status first in the Recall Setup window.");
        }
        if !selected.is_empty() {
            return Ok(None);
        }
        for (i, r) in v.rows.iter().enumerate() {
            if r.status != 0 || (r.contact_method != ContactMethod::Mail.0 && r.contact_method != ContactMethod::None.0) {
                continue;
            }
            selected.push(i);
        }
        if selected.is_empty() {
            return fail("No patients of Mail type.");
        }
        Ok(Some(format!("Preview {preview} for all of the selected patients?")))
    }

    /// Recalls.GetAddrTableRaw then GetAddrTable (RecallComparer, family grouping).
    pub fn recall_addr_table(&mut self, recall_nums: &[i64], group: bool, sort: i64) -> Result<Vec<AddrRow>> {
        if recall_nums.is_empty() {
            return Ok(vec![]);
        }
        let list: Vec<String> = recall_nums.iter().map(|n| n.to_string()).collect();
        let list = list.join(",");
        let recall_type = self.comm_type_auto("RECALL")?;
        let sql = format!(
            "SELECT patient.Address,patguar.Address guarAddress,COALESCE(definition.ItemName,'') billingType,\
             patient.Address2,patguar.Address2 guarAddress2,patient.City,patguar.City guarCity,patient.ClinicNum,patguar.ClinicNum guarClinicNum,\
             recall.DateDue,patient.Email,patguar.Email guarEmail,patient.FName,patguar.FName guarFName,patient.Guarantor,\
             patient.LName,patguar.LName guarLName,t.maxDateDue,patient.MiddleI,COUNT(DISTINCT CONCAT(commlog.CommSource,DATE(commlog.CommDateTime))) numberOfReminders,patient.PatNum,\
             patient.Preferred,recall.RecallNum,patient.State,patguar.State guarState,patient.Zip,patguar.Zip guarZip,patguar.PreferRecallMethod,patient.Language,patguar.Language guarLanguage \
             FROM recall INNER JOIN patient ON patient.PatNum=recall.PatNum INNER JOIN patient patguar ON patient.Guarantor=patguar.PatNum \
             LEFT JOIN definition ON definition.DefNum=patient.BillingType AND definition.Category={} \
             LEFT JOIN commlog ON commlog.PatNum=recall.PatNum AND commlog.CommType={recall_type} AND commlog.CommDateTime > recall.DatePrevious \
             LEFT JOIN (SELECT patient.Guarantor,MAX(recall.DateDue) maxDateDue FROM patient INNER JOIN recall ON patient.PatNum=recall.PatNum \
             WHERE recall.RecallNum IN ({list}) GROUP BY patient.Guarantor) t ON t.Guarantor=patient.Guarantor \
             WHERE recall.RecallNum IN ({list}) GROUP BY recall.RecallNum",
            DefCat::BillingTypes.0
        );
        let rows = self.db.rows_text(&sql)?;
        // The text protocol gives dates as text.
        let d = |v: &cd_model::table::Val| NaiveDate::parse_from_str(&v.as_str().chars().take(10).collect::<String>(), "%Y-%m-%d").unwrap_or(cd_model::table::MIN_DATE);
        let mut raw: Vec<Raw> = rows
            .iter()
            .map(|r| Raw {
                address: r[0].as_str(),
                guar_address: r[1].as_str(),
                billing_type: r[2].as_str(),
                address2: r[3].as_str(),
                guar_address2: r[4].as_str(),
                city: r[5].as_str(),
                guar_city: r[6].as_str(),
                clinic_num: r[7].as_i64(),
                guar_clinic_num: r[8].as_i64(),
                date_due: d(&r[9]),
                f_name: r[12].as_str(),
                guar_f_name: r[13].as_str(),
                guarantor: r[14].as_i64(),
                l_name: r[15].as_str(),
                guar_l_name: r[16].as_str(),
                max_date_due: d(&r[17]),
                middle_i: r[18].as_str(),
                num_reminders: r[19].as_i64(),
                pat_num: r[20].as_i64(),
                preferred: r[21].as_str(),
                recall_num: r[22].as_i64(),
                state: r[23].as_str(),
                guar_state: r[24].as_str(),
                zip: r[25].as_str(),
                guar_zip: r[26].as_str(),
                language: r[28].as_str(),
                guar_language: r[29].as_str(),
            })
            .collect();
        // RecallComparer (List.Sort, .NET's introsort).
        crate::dotnet_sort::sort_by(&mut raw, |x, y| {
            let g = |a: i64, b: i64| cmp(&a.to_string(), &b.to_string());
            if group {
                match sort {
                    1 => {
                        if x.guarantor != y.guarantor {
                            if x.guar_l_name != y.guar_l_name {
                                return cmp(&x.guar_l_name, &y.guar_l_name);
                            }
                            return cmp(&x.guar_f_name, &y.guar_f_name);
                        }
                        Ordering::Equal
                    }
                    0 => {
                        if x.max_date_due != y.max_date_due {
                            return x.max_date_due.cmp(&y.max_date_due);
                        }
                        if x.guarantor != y.guarantor {
                            return g(x.guarantor, y.guarantor);
                        }
                        x.date_due.cmp(&y.date_due)
                    }
                    _ => {
                        if x.billing_type != y.billing_type {
                            return cmp(&x.billing_type, &y.billing_type);
                        }
                        if x.max_date_due != y.max_date_due {
                            return x.max_date_due.cmp(&y.max_date_due);
                        }
                        if x.guarantor != y.guarantor {
                            return g(x.guarantor, y.guarantor);
                        }
                        Ordering::Equal
                    }
                }
            } else {
                match sort {
                    1 => {
                        if x.l_name != y.l_name {
                            return cmp(&x.l_name, &y.l_name);
                        }
                        cmp(&x.f_name, &y.f_name)
                    }
                    0 => {
                        if x.date_due != y.date_due {
                            return x.date_due.cmp(&y.date_due);
                        }
                        cmp(&x.l_name, &y.l_name)
                    }
                    _ => {
                        if x.billing_type != y.billing_type {
                            return cmp(&x.billing_type, &y.billing_type);
                        }
                        if x.date_due != y.date_due {
                            return x.date_due.cmp(&y.date_due);
                        }
                        cmp(&x.l_name, &y.l_name)
                    }
                }
            }
        });
        let addr = |a: &str, b: &str| if b.is_empty() { a.to_string() } else { format!("{a}\r\n{b}") };
        let mut out = vec![];
        let (mut fam, mut pats, mut recalls) = (String::new(), String::new(), String::new());
        let mut max_rem = 0;
        let n = raw.len();
        for i in 0..n {
            let r = &raw[i];
            if !group {
                out.push(AddrRow {
                    address: addr(&r.address, &r.address2),
                    city: r.city.clone(),
                    clinic_num: r.clinic_num,
                    date_due: short(r.date_due),
                    guar_l_name: r.guar_l_name.clone(),
                    num_reminders: r.num_reminders,
                    pat_name_f: if r.preferred.trim().is_empty() { r.f_name.clone() } else { r.preferred.clone() },
                    pat_name_fl: name_fl(&r.l_name, &r.f_name, ""),
                    pat_nums: r.pat_num.to_string(),
                    recall_nums: r.recall_num.to_string(),
                    state: r.state.clone(),
                    zip: r.zip.clone(),
                    language: r.language.clone(),
                    ..Default::default()
                });
                continue;
            }
            let last_of_family = i == n - 1 || r.guarantor != raw[i + 1].guarantor;
            if fam.is_empty() {
                max_rem = 0;
                for f in raw.iter().skip(i) {
                    if f.num_reminders > max_rem {
                        max_rem = f.num_reminders;
                    }
                    if std::ptr::eq(f, raw.last().unwrap()) || r.guarantor != raw[raw.iter().position(|x| std::ptr::eq(x, f)).unwrap() + 1].guarantor {
                        break;
                    }
                }
                if last_of_family {
                    out.push(AddrRow {
                        address: addr(&r.address, &r.address2),
                        city: r.city.clone(),
                        state: r.state.clone(),
                        zip: r.zip.clone(),
                        clinic_num: r.clinic_num,
                        date_due: short(r.date_due),
                        guar_l_name: r.guar_l_name.clone(),
                        num_reminders: max_rem,
                        pat_name_f: r.f_name.clone(),
                        pat_name_fl: format!("{} {} {}", r.f_name, r.middle_i, r.l_name),
                        pat_nums: r.pat_num.to_string(),
                        recall_nums: r.recall_num.to_string(),
                        language: r.guar_language.clone(),
                        ..Default::default()
                    });
                    continue;
                }
                fam = format!("{}:  {}", r.f_name, short(r.date_due));
                pats = r.pat_num.to_string();
                recalls = r.recall_num.to_string();
                continue;
            }
            fam += &format!("\r\n{}:  {}", r.f_name, short(r.date_due));
            pats += &format!(",{}", r.pat_num);
            recalls += &format!(",{}", r.recall_num);
            if last_of_family {
                out.push(AddrRow {
                    address: addr(&r.guar_address, &r.guar_address2),
                    city: r.guar_city.clone(),
                    state: r.guar_state.clone(),
                    zip: r.guar_zip.clone(),
                    clinic_num: r.guar_clinic_num,
                    date_due: short(r.date_due),
                    fam_list: fam.clone(),
                    guar_l_name: r.guar_l_name.clone(),
                    num_reminders: max_rem,
                    pat_nums: pats.clone(),
                    recall_nums: recalls.clone(),
                    language: r.guar_language.clone(),
                    ..Default::default()
                });
                fam.clear();
            }
        }
        Ok(out)
    }

    fn rp_pref(&mut self, name: &str) -> Result<String> {
        Ok(self.db.pref(name)?.unwrap_or_default())
    }

    /// LanguagePats.GetPrefTranslation (a blank language is the office's language).
    fn pref_translation(&mut self, pref: &str, language: &str) -> Result<String> {
        let mut lang = language.to_string();
        if lang.trim().is_empty() {
            let region = self.rp_pref("LanguageAndRegion")?;
            lang = three_letter(&region);
        }
        if self.db.has_table("languagepat") {
            let rows = self.db.rows("SELECT Translation FROM languagepat WHERE Language = ? AND PrefName = ?", (lang, pref.to_string()))?;
            if let Some(t) = rows.first().map(|r| r[0].as_str()).filter(|t| !t.trim().is_empty()) {
                return Ok(t);
            }
        }
        self.rp_pref(pref)
    }

    /// The postcards (pdCards_PrintPage): (pages, paper size in hundredths of an inch, landscape).
    pub fn recall_postcards(&mut self, rows: &[AddrRow], group: bool) -> Result<(Doc, (i32, i32), bool)> {
        let per_sheet: i64 = self.rp_pref("RecallPostcardsPerSheet")?.trim().parse().unwrap_or(4);
        let (paper, landscape) = match per_sheet {
            1 => ((500, 700), true),
            3 => ((850, 1100), false),
            _ => ((850, 1100), true),
        };
        let (pw, ph) = if landscape { (paper.1, paper.0) } else { paper };
        let y_adj = (self.rp_pref("RecallAdjustDown")?.trim().parse::<f64>().unwrap_or(0.0) * 100.0) as i32;
        let x_adj = (self.rp_pref("RecallAdjustRight")?.trim().parse::<f64>().unwrap_or(0.0) * 100.0) as i32;
        let phone = crate::setup_provs::phone_reformat(&self.rp_pref("PracticePhone")?);
        let show_return = self.rp_pref("RecallCardsShowReturnAdd")? == "1";
        let title = self.rp_pref("PracticeTitle")?;
        let mut ret = self.rp_pref("PracticeAddress")? + "\r\n";
        let a2 = self.rp_pref("PracticeAddress2")?;
        if !a2.is_empty() {
            ret += &(a2 + "\r\n");
        }
        ret += &format!("{},  {}  {}\r\n{}", self.rp_pref("PracticeCity")?, self.rp_pref("PracticeST")?, self.rp_pref("PracticeZip")?, phone);
        let font = "Microsoft Sans Serif";
        let black = [0, 0, 0];
        let clinics_on = crate::clinics_more::on(&mut self.db)?;
        let any_clinic = clinics_on && !crate::clinics::all(&mut self.db)?.is_empty();
        let total = ((rows.len() as f64) / per_sheet.max(1) as f64).ceil() as usize;
        let mut doc = Doc { pages: vec![] };
        let mut i = 0;
        for _ in 0..total {
            let mut ops: Vec<Op> = vec![];
            let (mut x, mut y) = (x_adj, y_adj);
            while y < ph - 100 && i < rows.len() {
                let r = &rows[i];
                let at = |ops: &mut Vec<Op>, t: &str, size: f32, bold: bool, rx: i32, ry: i32, w: i32, h: i32| {
                    draw_text(ops, Mode::Pdf, t, font, size, bold, black, (p(rx as f32), p(ry as f32), p(w as f32), p(h as f32)), Align::Left);
                };
                // With clinics on and the patient's clinic found, its return address and tags (pdCards_PrintPage).
                let clinic = if clinics_on { self.db.select_one::<Clinic>(r.clinic_num)? } else { None };
                if show_return {
                    match &clinic {
                        Some(c) if any_clinic => {
                            at(&mut ops, &format!("{}\r\n", c.description), 9.0, true, x + 45, y + 60, 2000, 2000);
                            let mut cr = format!("{}\r\n", c.address);
                            if !c.address2.is_empty() {
                                cr += &format!("{}\r\n", c.address2);
                            }
                            cr += &format!("{},  {}  {}\r\n{}", c.city, c.state, c.zip, crate::setup_provs::phone_reformat(&c.phone));
                            at(&mut ops, &cr, 8.0, false, x + 45, y + 75, 2000, 2000);
                        }
                        _ => {
                            at(&mut ops, &format!("{title}\r\n"), 9.0, true, x + 45, y + 60, 2000, 2000);
                            at(&mut ops, &ret, 8.0, false, x + 45, y + 75, 2000, 2000);
                        }
                    }
                }
                let fam = group && !r.fam_list.is_empty();
                let pref = match (r.num_reminders, fam) {
                    (0, false) => "RecallPostcardMessage",
                    (0, true) => "RecallPostcardFamMsg",
                    (1, false) => "RecallPostcardMessage2",
                    (1, true) => "RecallPostcardFamMsg2",
                    (_, false) => "RecallPostcardMessage3",
                    (_, true) => "RecallPostcardFamMsg3",
                };
                let mut body = self.pref_translation(pref, &r.language)?;
                if fam {
                    body = body.replace("[FamilyList]", &r.fam_list);
                } else {
                    body = body.replace("[DueDate]", &r.date_due).replace("[NameF]", &r.pat_name_f).replace("[NameFL]", &r.pat_name_fl);
                }
                match &clinic {
                    Some(c) => {
                        let office = if c.phone.is_empty() { phone.clone() } else { crate::setup_provs::phone_reformat(&c.phone) };
                        body = body.replace("[ClinicName]", &c.abbr).replace("[ClinicPhone]", &crate::setup_provs::phone_reformat(&c.phone)).replace("[OfficePhone]", &office);
                    }
                    None => body = body.replace("[ClinicName]", &title).replace("[ClinicPhone]", &phone).replace("[OfficePhone]", &phone),
                }
                body = body.replace("[PracticeName]", &title).replace("[PracticePhone]", &phone);
                at(&mut ops, &body, 10.0, false, x + 45, y + 180, 250, 190);
                let mut to = if fam { format!("{} Household\r\n", r.guar_l_name) } else { format!("{}\r\n", r.pat_name_fl) };
                to += &format!("{}\r\n{}, {} {}\r\n", r.address, r.city, r.state, r.zip);
                at(&mut ops, &to, 11.0, false, x + 320, y + 240, 2000, 2000);
                match per_sheet {
                    1 => y = ph - 100,
                    3 => y += 366,
                    _ => {
                        x += 550;
                        if x > 1000 {
                            x = x_adj;
                            y += 425;
                        }
                    }
                }
                i += 1;
            }
            doc.pages.push(Page { width: p(pw as f32), height: p(ph as f32), ops });
        }
        Ok((doc, paper, landscape))
    }

    /// The label sheet (pdLabels_PrintPage): 3 across, 10 down, 30 to a page.
    pub fn recall_labels(&mut self, rows: &[AddrRow], group: bool) -> Doc {
        let total = ((rows.len() as f64) / 30.0).ceil() as usize;
        let mut doc = Doc { pages: vec![] };
        let mut i = 0;
        for _ in 0..total {
            let mut ops: Vec<Op> = vec![];
            let (mut x, mut y) = (50, 63);
            while y < 1000 && i < rows.len() {
                let r = &rows[i];
                let mut t = if group && !r.fam_list.is_empty() { format!("{} Household\r\n", r.guar_l_name) } else { format!("{}\r\n", r.pat_name_fl) };
                t += &format!("{}\r\n{}, {} {}\r\n", r.address, r.city, r.state, r.zip);
                // MapPanel.FitTextOld: the font shrunk when the text is as wide as the label or wider.
                let size = fit_text_old_size(&t, 11.0, 275.0);
                draw_text(&mut ops, Mode::Pdf, &t, "Microsoft Sans Serif", size, false, [0, 0, 0], (p(x as f32), p(y as f32), p(275.0), p(100.0)), Align::Left);
                x += 275;
                if x > 850 {
                    x = 50;
                    y += 100;
                }
                i += 1;
            }
            doc.pages.push(Page { width: p(850.0), height: p(1100.0), ops });
        }
        doc
    }

    /// The Single Labels text for each address row (butLabelOne_Click), printed one Label Text sheet each.
    pub fn recall_single_label_texts(rows: &[AddrRow], group: bool) -> Vec<String> {
        rows.iter()
            .map(|r| {
                let mut t = if group && !r.fam_list.is_empty() { format!("{} Household\r\n", r.guar_l_name) } else { format!("{}\r\n", r.pat_name_fl) };
                t += &format!("{}\r\n{}, {} {}\r\n", r.address, r.city, r.state, r.zip);
                t
            })
            .collect()
    }

    /// LabelSingle.PrintText: the internal Label Text sheet with its "text" parameter (SheetFiller's "text" field
    /// takes the parameter), no patient.
    pub fn label_text_sheet(&mut self, text: &str) -> Result<crate::sheets_fill::Filled> {
        let hq = self.sheets_hq()?;
        let Some(def) = crate::setup_sheets::internal_sheet("LabelText", hq) else { return fail("The internal LabelText sheet is missing.") };
        let mut fields: Vec<SheetField> = def.fields.iter().filter(|f| f.language.trim().is_empty()).map(crate::sheets_fill::field_from_def).collect();
        for f in fields.iter_mut() {
            if f.field_name == "text" {
                f.field_value = text.to_string();
            }
        }
        let d = &def.def;
        let now = chrono::Local::now().naive_local();
        let sheet = Sheet {
            date_time_sheet: chrono::NaiveDateTime::new(now.date(), chrono::NaiveTime::from_hms_opt(now.time().hour(), now.time().minute(), now.time().second()).unwrap_or_default()),
            font_name: d.font_name.clone(),
            font_size: d.font_size,
            height: d.height,
            sheet_type: d.sheet_type,
            width: d.width,
            is_landscape: d.is_landscape,
            description: d.description.clone(),
            ..Default::default()
        };
        Ok(crate::sheets_fill::Filled { sheet, fields, params: vec![("text".into(), text.to_string())], is_new: true, ..Default::default() })
    }

    /// The recall grid printed (butPrint_Click / pd_PrintPage, landscape): "Recall List" and the date range over the
    /// grid as shown.
    pub fn recall_list_print_doc(v: &RecallListView) -> Doc {
        let range = |t: &str| crate::format::parse_short_date(t).map(crate::format::short_date_raw).unwrap_or_else(|| t.to_string());
        crate::grid_print::GridPrint {
            headings: vec![("Recall List".into(), 13.0, true), (format!("{} to {}", range(&v.filter.date_from), range(&v.filter.date_to)), 10.0, true)],
            gap: 20 - crate::sheets_fill::measure::font_height("Arial", 10.0, true),
            columns: v.fields.iter().map(|(_, h, w)| (h.clone(), *w, crate::grid_print::ColAlign::Left)).collect(),
            rows: v.rows.iter().map(|r| r.cells.clone()).collect(),
            landscape: true,
            ..Default::default()
        }
        .doc()
    }

    /// ProcessComms for mail (recall grid): Commlogs.InsertForRecallOrReactivation (unless today's mail recall commlog
    /// exists) with its reminder-sent event, then Recalls.UpdateStatus to the mailed status.
    pub fn recall_process_comms(&mut self, rows: &[RecallListRow]) -> Result<()> {
        let status: i64 = self.db.pref("RecallStatusMailed")?.and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        let ty = self.comm_type_auto("RECALL")?;
        let status_name = if status == 0 {
            "Status None".to_string()
        } else {
            self.db.select_one::<Def>(status)?.map_or(String::new(), |d| d.item_name)
        };
        for r in rows {
            let now = crate::tasks_edit::client_now();
            let today = now.date();
            let existing = ty != 0
                && self
                    .db
                    .select::<Commlog>("WHERE PatNum = ? AND CommType = ? AND Mode_ = ? AND SentOrReceived = 1", (r.pat_num, ty, CommItemMode::Mail.0))?
                    .iter()
                    .any(|c| c.comm_date_time.date() == today);
            if !existing {
                let mut note = match r.num_reminders {
                    0 => "Recall reminder.".to_string(),
                    1 => "Second Recall reminder.".to_string(),
                    2 => "Third Recall reminder.".to_string(),
                    n => format!("Recall reminder: {}", n + 1),
                };
                note += &format!("  {status_name}");
                let mut c = Commlog {
                    pat_num: r.pat_num,
                    comm_date_time: now,
                    comm_type: ty,
                    mode: CommItemMode::Mail,
                    sent_or_received: CommSentOrReceived::Sent,
                    note: note.clone(),
                    user_num: self.user.user_num,
                    comm_source: CommItemSource::User,
                    ..Default::default()
                };
                self.db.insert(&mut c)?;
                let info = if note.chars().count() > 200 { note.chars().take(199).collect::<String>() + "..." } else { note };
                let mut e = EhrMeasureEvent { date_t_event: now, event_type: EhrMeasureEventType::ReminderSent, pat_num: r.pat_num, more_info: info, ..Default::default() };
                self.db.insert(&mut e)?;
            }
            self.recall_update_status(r.recall_num, status)?;
        }
        Ok(())
    }

    /// Recalls.UpdateStatus.
    fn recall_update_status(&mut self, recall_num: i64, new: i64) -> Result<()> {
        let Some(recall) = self.db.select_one::<Recall>(recall_num)? else { return Ok(()) };
        if new == recall.recall_status {
            return Ok(());
        }
        let pref = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        let emailed = pref(self, "RecallStatusEmailed")?;
        let texted = pref(self, "RecallStatusTexted")?;
        let both = pref(self, "RecallStatusEmailedTexted")?;
        let mut new = new;
        if [emailed, texted, both, 0].contains(&new) {
            if recall.recall_status == both {
                return Ok(());
            } else if new == 0 && recall.recall_status == emailed {
                return Ok(());
            } else if (new == emailed && recall.recall_status == texted) || (new == texted && recall.recall_status == emailed) {
                new = both;
            }
        }
        self.db.execute("UPDATE recall SET RecallStatus = ? WHERE RecallNum = ?", (new, recall_num))?;
        Ok(())
    }
}

/// FormRpRecall's first field list (all chosen when it opens).
pub const RP_RECALL_FIELDS1: &[&str] =
    &["LName", "FName", "MiddleI", "Preferred", "Salutation", "Address", "Address2", "City", "State", "Zip", "HmPhone", "WkPhone", "WirelessPhone", "Birthdate", "RecallStatus", "DateDue"];
/// FormRpRecall's second field list (none chosen).
pub const RP_RECALL_FIELDS2: &[&str] = &[
    "BillingType", "CreditType", "SSN", "ChartNumber", "FeeSched", "Position", "Gender", "PatStatus", "PatNum", "Email", "EstBalance", "AddrNote",
    "FamFinUrgNote", "MedUrgNote", "ApptModNote", "RecallInterval", "StudentStatus", "SchoolName", "PriProv", "SecProv", "Guarantor", "ImageFolder",
];

/// FormRpRecall.CreateSQL: the chosen fields (first list, then second, in list order) from patient and recall for the
/// recalls given; None with nothing chosen (OK disabled).
pub fn rp_recall_sql(sel1: &[bool], sel2: &[bool], recall_nums: &[i64]) -> Option<String> {
    let fields: Vec<&str> = RP_RECALL_FIELDS1
        .iter()
        .zip(sel1)
        .filter(|(_, on)| **on)
        .map(|(f, _)| *f)
        .chain(RP_RECALL_FIELDS2.iter().zip(sel2).filter(|(_, on)| **on).map(|(f, _)| *f))
        .collect();
    if fields.is_empty() {
        return None;
    }
    let mut sql = "SELECT ".to_string();
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            sql += ",";
        }
        sql += &match *f {
            "RecallInterval" => "ROUND(recall.RecallInterval/65536) AS MonthInterval".to_string(),
            "DateDue" | "RecallStatus" => format!("recall.{f}"),
            _ => format!("patient.{f}"),
        };
    }
    sql += " FROM patient,recall ";
    sql += "WHERE patient.PatNum=recall.PatNum ";
    if !recall_nums.is_empty() {
        sql += &format!("AND recall.RecallNum IN({})", recall_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
    }
    Some(sql)
}

#[cfg(test)]
mod rp_tests {
    use super::*;
    #[test]
    fn report_sql_and_label_fit() {
        let s1 = vec![true; RP_RECALL_FIELDS1.len()];
        let s2 = vec![false; RP_RECALL_FIELDS2.len()];
        let sql = rp_recall_sql(&s1, &s2, &[3, 5]).unwrap();
        assert!(sql.starts_with("SELECT patient.LName,patient.FName,"));
        assert!(sql.contains(",recall.RecallStatus,recall.DateDue FROM patient,recall WHERE patient.PatNum=recall.PatNum AND recall.RecallNum IN(3,5)"));
        let mut s2b = s2.clone();
        s2b[15] = true;
        assert!(rp_recall_sql(&[false; 16], &s2b, &[]).unwrap().contains("ROUND(recall.RecallInterval/65536) AS MonthInterval"));
        assert!(rp_recall_sql(&[false; 16], &s2, &[]).is_none());
        assert_eq!(fit_text_old_size("Bob\r\n", 11.0, 275.0), 11.0);
        assert!(fit_text_old_size("A very long patient name that does not fit on one label at all\r\n", 11.0, 275.0) < 11.0);
    }
}
