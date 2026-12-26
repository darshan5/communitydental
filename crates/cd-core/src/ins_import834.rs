//! Manage > Import Ins Plans (shown when public health is on): the 834 benefit enrollment files in a folder
//! (FormEtrans834Import), the members and plans of the oldest one (X834, FormEtrans834Preview) and the import
//! (EtransL.ImportInsurancePlansUsingPatientLimited): patients matched by name and birthdate (or created), carriers,
//! employers, plans, subscribers and patient plans inserted or updated, plans dropped, the file archived.
use crate::format::{name_lf, short_date};
use crate::x835::X12;
use crate::{fail, security_log, Error, Result, Session};
use cd_model::table::{MIN_DATE, MIN_DATETIME};
use cd_model::*;
use chrono::{NaiveDate, NaiveDateTime};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------------------------------------------
// The import window: the files in the folder.

/// One file in the import window's grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileRow {
    pub path: PathBuf,
    pub name: String,
    /// DateInterchange.ToString() (blank when the file is not an 834).
    pub date: String,
    pub pat_count: String,
    pub plan_count: String,
    pub error: String,
    pub(crate) interchange: Option<NaiveDateTime>,
}

/// The import window's grid: the files and the one Save imports (the oldest 834, shaded).
#[derive(Clone, Debug, Default)]
pub struct FileList {
    pub rows: Vec<FileRow>,
    pub selected: Option<usize>,
}

/// File.ReadAllText: UTF-8 (a byte order mark dropped, bad bytes replaced).
fn read_text(path: &Path) -> std::io::Result<String> {
    let b = std::fs::read(path)?;
    if let Some(t) = b.strip_prefix(&[0xFF, 0xFE]) {
        let u: Vec<u16> = t.chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();
        return Ok(String::from_utf16_lossy(&u));
    }
    let t = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b);
    Ok(String::from_utf8_lossy(t).into_owned())
}

/// The interchange date (ISA09 and ISA10 as yyMMddHHmm, two-digit years up to 29 in the 2000s), else MinValue.
fn interchange_date(x: &X12) -> NaiveDateTime {
    let Some(isa) = x.segs.iter().find(|s| s.id == "ISA") else { return MIN_DATETIME };
    let t = format!("{}{}", isa.get(9), isa.get(10));
    if t.len() != 10 || !t.chars().all(|c| c.is_ascii_digit()) {
        return MIN_DATETIME;
    }
    let n = |a: usize, b: usize| t[a..b].parse::<u32>().unwrap_or(99);
    let yy = n(0, 2) as i32;
    let year = if yy <= 29 { 2000 + yy } else { 1900 + yy };
    NaiveDate::from_ymd_opt(year, n(2, 4), n(4, 6)).and_then(|d| d.and_hms_opt(n(6, 8), n(8, 10), 0)).unwrap_or(MIN_DATETIME)
}

/// DateTime.ToString() in en-US.
fn general_date(t: NaiveDateTime) -> String {
    t.format("%-m/%-d/%Y %-I:%M:%S %p").to_string()
}

/// X834.Is834: the first functional group is BE.
fn is_834(x: &X12) -> bool {
    x.groups.first().is_some_and(|g| g.header.get(1) == "BE")
}

/// FillGridInsPlanFiles and Load834_Unsafe: every file in the folder (none when it doesn't exist), each read and
/// checked, its date and member and plan counts; the oldest 834 is the one Save imports.
pub fn list_files(dir: &str) -> FileList {
    let mut list = FileList::default();
    let p = Path::new(dir);
    if dir.trim().is_empty() || !p.is_dir() {
        return list;
    }
    let Ok(entries) = std::fs::read_dir(p) else { return list };
    let mut files: Vec<PathBuf> = entries.filter_map(|e| e.ok()).filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).collect();
    // Directory.GetFiles lists in the file system's order (NTFS: by name).
    if !cfg!(windows) {
        files.sort();
    }
    let mut oldest: Option<NaiveDateTime> = None;
    for path in files {
        let mut row = FileRow { name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: path.clone(), error: "Loading file...".into(), ..Default::default() };
        let text = match read_text(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) || e.raw_os_error() == Some(33) => {
                row.error = "Is inaccessible, locked by OS.".into();
                list.rows.push(row);
                continue;
            }
            Err(_) => String::new(),
        };
        let Some(x) = X12::to_x12(&text) else {
            row.error = "Is not in X12 format.".into();
            list.rows.push(row);
            continue;
        };
        if !is_834(&x) {
            row.error = "Is in X12 format, but is not an 834 document.".into();
            list.rows.push(row);
            continue;
        }
        let date = interchange_date(&x);
        row.date = general_date(date);
        row.pat_count = x.segs.iter().filter(|s| s.id == "INS").count().to_string();
        row.plan_count = x.segs.iter().filter(|s| s.id == "HD").count().to_string();
        row.error = String::new();
        row.interchange = Some(date);
        if oldest.is_none_or(|o| o > date) {
            list.selected = Some(list.rows.len());
            oldest = Some(date);
        }
        list.rows.push(row);
    }
    list
}

// ---------------------------------------------------------------------------------------------------------------
// X834: the members and their coverage.

/// A member's patient fields as the 834 gives them; None where 24.3 leaves the field null (not sent).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemberPat {
    pub pat_num: i64,
    pub l_name: String,
    pub f_name: String,
    pub middle_i: String,
    pub ssn: String,
    pub birthdate: NaiveDate,
    pub gender: PatientGender,
    pub position: PatientPosition,
    pub student_status: Option<String>,
    pub date_time_deceased: NaiveDateTime,
    pub addr_note: Option<String>,
    pub wireless_phone: Option<String>,
    pub email: Option<String>,
    pub hm_phone: Option<String>,
    pub wk_phone: Option<String>,
    pub address: Option<String>,
    pub address2: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub zip: Option<String>,
    pub language: String,
    pub school_name: Option<String>,
    pub pat_status: PatientStatus,
}

impl MemberPat {
    /// Patient.GetNameLF (no preferred name in an 834).
    pub fn name_lf(&self) -> String {
        name_lf(&self.l_name, &self.f_name, "", &self.middle_i)
    }
}

/// The member's first employer (loop 2100D), as the import reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemberEmployer {
    /// X12_NM1.GetNameLF.
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    /// City, state and postal code (N4), when sent.
    pub city_state_zip: Option<(String, String, String)>,
}

/// A health coverage (loop 2300).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coverage {
    pub maintenance_type: String,
    pub date_effective: NaiveDate,
    pub date_term: NaiveDate,
}

/// A member (loop 2000, Hx834_Member).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    /// The INS segment's index in the whole file.
    pub seg_index: usize,
    pub pat: MemberPat,
    pub races: Vec<String>,
    pub plan_relat: Relat,
    pub ins_filing: Option<i64>,
    pub is_release_info: bool,
    pub subscriber_id: String,
    pub group_num: String,
    /// The demographics segment (DMG) was sent, with its marital status and race codes.
    pub demographics: Option<(String, String)>,
    pub language_count: usize,
    pub school_count: usize,
    pub employer: Option<MemberEmployer>,
    pub coverages: Vec<Coverage>,
}

/// A transaction (ST loop): the payer and its members.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tran {
    pub payer_name: String,
    pub payer_id: String,
    pub members: Vec<Member>,
}

/// A parsed 834 file.
#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub path: PathBuf,
    pub trans: Vec<Tran>,
    /// Each segment's raw text, in file order (ReconstructRaw).
    raw: Vec<String>,
    ids: Vec<String>,
    seg_sep: char,
}

impl Doc {
    /// X12object.ReconstructRaw: the file without the given segments, one per line.
    pub fn reconstruct_raw(&self, remove: &[usize]) -> String {
        let mut s = String::new();
        for (i, r) in self.raw.iter().enumerate() {
            if remove.contains(&i) {
                continue;
            }
            s += r;
            s.push(self.seg_sep);
            s += "\r\n";
        }
        s
    }
    fn next_segment_index(&self, start: usize, id: &str) -> Option<usize> {
        (start..self.ids.len()).find(|i| self.ids[*i] == id)
    }
}

/// The segments of one transaction as X834 walks them (a missing segment reads as an empty one).
struct Walk<'a> {
    segs: &'a [crate::x835::Seg],
    n: usize,
}

impl<'a> Walk<'a> {
    fn cur(&self) -> Option<&'a crate::x835::Seg> {
        self.segs.get(self.n)
    }
    fn id(&self) -> &str {
        self.cur().map_or("", |s| s.id.as_str())
    }
    fn get(&self, i: usize) -> String {
        self.cur().map_or(String::new(), |s| s.get(i).to_string())
    }
    /// X12Segment.IsType.
    fn is(&self, id: &str, e1: &[&str]) -> bool {
        self.id() == id && (e1.is_empty() || e1.contains(&self.get(1).as_str()))
    }
    /// X12Segment.AssertType.
    fn assert(&self, id: &str, e1: &[&str]) -> std::result::Result<(), String> {
        if self.id() != id {
            return Err(format!("{id} segment expected."));
        }
        if !e1.is_empty() && !e1.contains(&self.get(1).as_str()) {
            return Err(format!("{id} segment expected with element 01 set to one of the following values: {}", e1.join(",")));
        }
        Ok(())
    }
    /// The segment, asserted, then the next one current.
    fn take(&mut self, id: &str, e1: &[&str]) -> std::result::Result<&'a crate::x835::Seg, String> {
        self.assert(id, e1)?;
        let s = self.cur().unwrap();
        self.n += 1;
        Ok(s)
    }
    /// While the current segment is of this type, step over it.
    fn skip_all(&mut self, id: &str, e1: &[&str]) {
        while self.is(id, e1) {
            self.n += 1;
        }
    }
    /// An optional segment.
    fn opt(&mut self, id: &str, e1: &[&str]) -> Option<&'a crate::x835::Seg> {
        if !self.is(id, e1) {
            return None;
        }
        let s = self.cur();
        self.n += 1;
        s
    }
}

/// Marks an error that isn't the format's own (24.3 adds the line number only to ApplicationExceptions).
const NOT_APP: &str = "\u{1}";

/// X12Parse.ToDate (its errors aren't the format's own).
fn to_date(e: &str) -> std::result::Result<NaiveDate, String> {
    to_date_inner(e).map_err(|x| format!("{NOT_APP}{x}"))
}

fn to_date_inner(e: &str) -> std::result::Result<NaiveDate, String> {
    let c: Vec<char> = e.chars().collect();
    if c.len() < 8 {
        return Ok(MIN_DATE);
    }
    let int = |s: &[char]| -> std::result::Result<i64, String> {
        let t: String = s.iter().collect();
        let t = t.trim().to_string();
        t.strip_prefix('+').unwrap_or(&t).parse::<i64>().map_err(|_| "Input string was not in a correct format.".to_string())
    };
    let year = int(&c[0..4])?;
    if !(1880..9999).contains(&year) {
        return Ok(MIN_DATE);
    }
    let (m, d) = (int(&c[4..6])?, int(&c[6..8])?);
    NaiveDate::from_ymd_opt(year as i32, m as u32, d as u32).ok_or_else(|| "Year, Month, and Day parameters describe an un-representable DateTime.".to_string())
}

/// INS02 to the plan relationship.
fn relat(code: &str) -> Relat {
    match code {
        "01" => Relat::Spouse,
        "09" | "10" | "17" | "19" => Relat::Child,
        "15" => Relat::HandicapDep,
        "18" => Relat::Self_,
        "25" => Relat::SignifOther,
        "53" => Relat::LifePartner,
        _ => Relat::Dependent,
    }
}

/// DMG05 to the CDC race codes 24.3 stores.
fn races(code: &str) -> Vec<String> {
    let r = |c: &str| vec![c.to_string()];
    match code.chars().next() {
        Some('7') => vec![crate::patient_add::health::DECLINE_RACE.to_string(), crate::patient_add::health::DECLINE_RACE.to_string()],
        Some('A') | Some('F') => r("2028-9"),
        Some('B') | Some('N') => r("2054-5"),
        Some('C') | Some('O') => r("2106-3"),
        Some('E') | Some('Z') => r("2131-1"),
        Some('G') | Some('I') => r("1002-5"),
        Some('H') => r("2135-2"),
        Some('J') | Some('P') => r("2076-8"),
        _ => vec![],
    }
}

impl Session {
    /// X834(x12object): every transaction's members read loop by loop as 24.3 reads them (the insurance filing
    /// codes for Medicare members looked up, and added when missing, as the members are read). Errors as 24.3's
    /// "Error on line n" messages.
    pub fn ins834_parse(&mut self, path: &Path) -> Result<Doc> {
        let text = read_text(path).map_err(|e| Error(e.to_string()))?;
        let Some(x) = X12::to_x12(&text) else { return fail("Is not in X12 format.") };
        let t: String = text.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        let elem = t.chars().nth(3).unwrap_or('*');
        let mut doc = Doc {
            path: path.to_path_buf(),
            raw: x.segs.iter().map(|s| s.el.join(&elem.to_string())).collect(),
            ids: x.segs.iter().map(|s| s.id.clone()).collect(),
            seg_sep: x.seg_sep,
            trans: vec![],
        };
        // InsFilingCodes' cache as it stands when the file is read (24.3 does not refresh it after its own inserts).
        let mut filing_cache: Vec<InsFilingCode> = self.db.select("ORDER BY ItemOrder", ())?;
        let filing_known = filing_cache.clone();
        for g in &x.groups {
            for tr in g.trans.iter().flatten() {
                let segs: &[crate::x835::Seg] = tr.segs.as_deref().unwrap_or(&[]);
                let mut w = Walk { segs, n: 0 };
                let r = self.read_tran(&mut w, &filing_known, &mut filing_cache);
                match r {
                    Ok(t) => doc.trans.push(t),
                    // Only the format's own errors (ApplicationException) carry the line; others pass through.
                    Err(e) if e.starts_with(NOT_APP) => return fail(&e[NOT_APP.len()..]),
                    Err(e) => return fail(&format!("Error on line {}: {e}", w.n + 1)),
                }
            }
        }
        Ok(doc)
    }

    fn read_tran(&mut self, w: &mut Walk, filing_known: &[InsFilingCode], filing_new: &mut Vec<InsFilingCode>) -> std::result::Result<Tran, String> {
        let mut tran = Tran::default();
        w.take("BGN", &[])?;
        w.opt("REF", &["38"]);
        w.skip_all("DTP", &["007", "090", "091", "303", "382", "388"]);
        w.skip_all("QTY", &["DT", "ET", "TO"]);
        w.take("N1", &["P5"])?;
        let payer = w.take("N1", &["IN"])?;
        tran.payer_name = payer.get(2).to_string();
        tran.payer_id = payer.get(4).to_string();
        while w.is("N1", &["BO", "TV"]) {
            w.n += 1;
            w.opt("ACT", &[]);
        }
        while w.is("INS", &[]) {
            let m = self.read_member(w, filing_known, filing_new)?;
            tran.members.push(m);
        }
        Ok(tran)
    }

    fn read_member(&mut self, w: &mut Walk, filing_known: &[InsFilingCode], filing_new: &mut Vec<InsFilingCode>) -> std::result::Result<Member, String> {
        let mut m = Member { pat: MemberPat { birthdate: MIN_DATE, date_time_deceased: MIN_DATETIME, ..Default::default() }, ..Default::default() };
        // INS
        let ins = w.take("INS", &[])?;
        m.seg_index = ins.index;
        m.plan_relat = relat(ins.get(2));
        let medicare = ins.get(6);
        let filing = if medicare.starts_with('A') {
            Some(("MedicarePartA", "MA"))
        } else if medicare.starts_with('B') || medicare.starts_with('C') || medicare.starts_with('D') {
            Some(("MedicarePartB", "MB"))
        } else {
            None
        };
        if let Some((descript, code)) = filing {
            m.ins_filing = Some(self.filing_code_get_or_insert(descript, code, filing_known, filing_new).map_err(|e| e.0)?);
        }
        m.pat.student_status = Some(ins.get(9).to_string());
        m.pat.date_time_deceased = to_date(ins.get(12))?.and_hms_opt(0, 0, 0).unwrap();
        if m.pat.date_time_deceased.date() == MIN_DATE {
            m.pat.date_time_deceased = MIN_DATETIME;
        }
        m.is_release_info = ins.get(13) != "R";
        // REF 0F, REF 1L, supplemental REFs, member dates.
        m.subscriber_id = w.take("REF", &["0F"])?.get(2).to_string();
        if let Some(r) = w.opt("REF", &["1L"]) {
            m.group_num = r.get(2).to_string();
        }
        w.skip_all("REF", &["17", "23", "3H", "4A", "6O", "ABB", "D3", "DX", "F6", "P5", "Q4", "QQ", "ZZ"]);
        w.skip_all("DTP", &["050", "286", "296", "297", "300", "301", "303", "336", "337", "338", "339", "340", "341", "350", "351", "356", "357", "383", "385", "386", "393", "394", "473", "474"]);
        // 2100A: member name.
        let nm1 = w.take("NM1", &["74", "IL"])?;
        m.pat.l_name = nm1.get(3).to_string();
        m.pat.f_name = nm1.get(4).to_string();
        m.pat.middle_i = nm1.get(5).to_string();
        if nm1.get(8) == "34" {
            m.pat.ssn = nm1.get(9).chars().filter(|c| c.is_ascii_digit()).collect();
        }
        if let Some(per) = w.opt("PER", &["IP"]) {
            // AddrNote starts null, so the first note line also starts with a line break.
            let mut note: Option<String> = None;
            let add = |note: &mut Option<String>, text: String| {
                let mut s = note.take().unwrap_or_default();
                s += "\r\n";
                s += &text;
                *note = Some(s);
            };
            m.pat.addr_note = None;
            for (q, n) in [(per.get(3), per.get(4)), (per.get(5), per.get(6)), (per.get(7), per.get(8))] {
                let n = n.to_string();
                match q {
                    "AP" => add(&mut note, format!("Alternate Phone: {n}")),
                    "BN" => add(&mut note, format!("Beeper: {n}")),
                    "CP" => m.pat.wireless_phone = Some(n),
                    "EM" => m.pat.email = Some(n),
                    "EX" => add(&mut note, format!("Extension: {n}")),
                    "FX" => add(&mut note, format!("Fax: {n}")),
                    "HP" => m.pat.hm_phone = Some(n),
                    "TE" => add(&mut note, format!("Phone: {n}")),
                    "WP" => m.pat.wk_phone = Some(n),
                    _ => {}
                }
            }
            m.pat.addr_note = note;
        }
        if let Some(n3) = w.opt("N3", &[]) {
            m.pat.address = Some(n3.get(1).to_string());
            m.pat.address2 = Some(n3.get(2).to_string());
        }
        if let Some(n4) = w.opt("N4", &[]) {
            m.pat.city = Some(n4.get(1).to_string());
            m.pat.state = Some(n4.get(2).to_string());
            m.pat.zip = Some(n4.get(3).to_string());
        }
        if let Some(dmg) = w.opt("DMG", &[]) {
            m.pat.birthdate = to_date(dmg.get(2))?;
            m.pat.gender = match dmg.get(3) {
                "F" => PatientGender::Female,
                "M" => PatientGender::Male,
                _ => PatientGender::Unknown,
            };
            match dmg.get(4) {
                "B" | "M" | "S" | "X" => m.pat.position = PatientPosition::Married,
                "D" => m.pat.position = PatientPosition::Divorced,
                "I" | "R" | "U" => m.pat.position = PatientPosition::Single,
                "W" => m.pat.position = PatientPosition::Widowed,
                _ => {}
            }
            m.races = races(dmg.get(5));
            m.demographics = Some((dmg.get(4).to_string(), dmg.get(5).to_string()));
        }
        w.skip_all("EC", &[]);
        w.opt("ICM", &[]);
        w.skip_all("AMT", &["B9", "C1", "D2", "EBA", "FK", "P3", "R"]);
        w.opt("HLH", &[]);
        let (mut primary, mut native, mut speak, mut read, mut write) = (vec![], vec![], vec![], vec![], vec![]);
        while let Some(lui) = w.opt("LUI", &[]) {
            m.language_count += 1;
            let mut lang = match lui.get(1) {
                "LD" | "LE" => lui.get(2).to_string(),
                _ => String::new(),
            };
            if lang.is_empty() {
                lang = lui.get(3).to_string();
            }
            match lui.get(4) {
                "5" => read.push(lang),
                "6" => write.push(lang),
                "7" => speak.push(lang),
                "8" => native.push(lang),
                _ => primary.push(lang),
            }
        }
        m.pat.language = [primary, native, speak, read, write].into_iter().find_map(|l| l.into_iter().next()).unwrap_or_default();
        // 2100B: incorrect member name.
        if w.is("NM1", &["70"]) {
            w.n += 1;
            w.opt("DMG", &[]);
        }
        // 2100C: mailing address (its N3 and N4 required).
        if w.is("NM1", &["31"]) {
            w.n += 1;
            let n3 = w.take("N3", &[])?;
            m.pat.address = Some(n3.get(1).to_string());
            m.pat.address2 = Some(n3.get(2).to_string());
            let n4 = w.take("N4", &[])?;
            m.pat.city = Some(n4.get(1).to_string());
            m.pat.state = Some(n4.get(2).to_string());
            m.pat.zip = Some(n4.get(3).to_string());
        }
        // 2100D: employers (the first one kept).
        while w.is("NM1", &["36"]) {
            let nm = w.cur().unwrap();
            w.n += 1;
            let mut e = MemberEmployer { name: nm1_name_lf(nm), ..Default::default() };
            if let Some(per) = w.opt("PER", &["EP"]) {
                e.phone = Some(per.get(4).to_string());
            }
            if let Some(n3) = w.opt("N3", &[]) {
                e.address = Some(n3.get(1).to_string());
            }
            if let Some(n4) = w.opt("N4", &[]) {
                e.city_state_zip = Some((n4.get(1).to_string(), n4.get(2).to_string(), n4.get(3).to_string()));
            }
            if m.employer.is_none() {
                m.employer = Some(e);
            }
        }
        // 2100E: schools.
        while w.is("NM1", &["M8"]) {
            let nm = w.cur().unwrap();
            w.n += 1;
            if m.school_count == 0 {
                m.pat.school_name = Some(nm.get(3).to_string());
            }
            m.school_count += 1;
            w.opt("PER", &["SK"]);
            w.opt("N3", &[]);
            w.opt("N4", &[]);
        }
        // 2100F: custodial parent.
        if w.is("NM1", &["S3"]) {
            w.n += 1;
            w.opt("PER", &["PQ"]);
            w.opt("N3", &[]);
            w.opt("N4", &[]);
        }
        // 2100G: responsible people.
        const RESP: [&str; 13] = ["6Y", "9K", "E1", "EI", "EXS", "GB", "GD", "J6", "LR", "QD", "S1", "TZ", "X4"];
        while w.is("NM1", &RESP) {
            w.n += 1;
            w.opt("PER", &["IP"]);
            w.opt("N3", &[]);
            w.opt("N4", &[]);
        }
        // 2100H: drop-off location.
        if w.is("NM1", &["45"]) {
            w.n += 1;
            w.opt("N3", &[]);
            w.opt("N4", &[]);
        }
        // 2200: disability.
        while w.is("DSB", &[]) {
            w.n += 1;
            w.skip_all("DTP", &["360", "361"]);
        }
        // 2300: health coverage.
        while w.is("HD", &[]) {
            let hd = w.cur().unwrap();
            w.n += 1;
            let mut c = Coverage { maintenance_type: hd.get(1).to_string(), date_effective: MIN_DATE, date_term: MIN_DATE };
            while w.is("DTP", &["300", "303", "343", "348", "349", "543", "695"]) {
                let q = w.get(1);
                let v = w.get(3);
                w.n += 1;
                if q == "348" {
                    c.date_effective = to_date(&v)?;
                } else if q == "349" {
                    c.date_term = to_date(&v)?;
                }
            }
            w.skip_all("AMT", &["B9", "C1", "D2", "EBA", "FK", "P3", "R"]);
            w.skip_all("REF", &["17", "1L", "9V", "CE", "E8", "M7", "PID", "RB", "X9", "XM", "XX1", "XX2", "ZX", "ZZ"]);
            w.opt("REF", &["QQ"]);
            w.skip_all("IDC", &[]);
            const PROV: [&str; 9] = ["1X", "3D", "80", "FA", "OD", "P3", "QA", "QN", "Y2"];
            while w.is("LX", &[]) && w.segs.get(w.n + 1).is_some_and(|s| s.id == "NM1" && PROV.contains(&s.get(1))) {
                w.n += 1;
                w.take("NM1", &PROV)?;
                w.skip_all("N3", &[]);
                w.opt("N4", &[]);
                w.skip_all("PER", &["IC"]);
                w.opt("PLA", &[]);
            }
            while w.is("COB", &[]) {
                w.n += 1;
                w.skip_all("REF", &["60", "6P", "SY", "ZZ"]);
                w.skip_all("DTP", &["344", "345"]);
                while w.is("NM1", &["36", "GW", "IN"]) {
                    w.n += 1;
                    w.opt("N3", &[]);
                    w.opt("N4", &[]);
                    w.opt("PER", &["CN"]);
                }
            }
            m.coverages.push(c);
        }
        w.opt("LS", &[]);
        while w.is("LX", &[]) {
            w.n += 1;
            w.opt("N1", &["75"]);
            w.opt("REF", &["00", "17", "18", "19", "26", "3L", "6M", "9V", "9X", "GE", "LU", "PID", "XX1", "XX2", "YY", "ZZ"]);
            w.opt("DTP", &["007"]);
        }
        w.opt("LE", &[]);
        Ok(m)
    }

    /// InsFilingCodes.GetOrInsertForEclaimCode against the cache as it was when the file was read: a code added for
    /// an earlier member is not seen, so each Medicare member without the code adds another.
    fn filing_code_get_or_insert(&mut self, descript: &str, eclaim: &str, known: &[InsFilingCode], added: &mut Vec<InsFilingCode>) -> Result<i64> {
        let mut order_max = 0;
        for f in known {
            order_max = order_max.max(f.item_order);
            if f.eclaim_code == eclaim {
                return Ok(f.ins_filing_code_num);
            }
        }
        let mut f = InsFilingCode { descript: descript.into(), eclaim_code: eclaim.into(), item_order: order_max + 1, ..Default::default() };
        self.db.insert(&mut f)?;
        added.push(f.clone());
        Ok(f.ins_filing_code_num)
    }
}

/// X12_NM1.GetNameLF.
fn nm1_name_lf(s: &crate::x835::Seg) -> String {
    let (last, first, middle) = (s.get(3), s.get(4), s.get(5));
    let mut r = last.to_string();
    if !first.is_empty() || !middle.is_empty() {
        r.push(',');
    }
    for p in [first, middle] {
        if !p.is_empty() {
            if !r.is_empty() {
                r.push(' ');
            }
            r += p;
        }
    }
    r
}

// ---------------------------------------------------------------------------------------------------------------
// Matching members to patients (PatientFor834Import).

/// One patient as the import matches it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PatLimited {
    pub pat_num: i64,
    pub l_name: String,
    pub f_name: String,
    pub birthdate: NaiveDate,
    pub pat_status: PatientStatus,
}

/// PatientFor834Import.CompareTo: last name, first name (trimmed, lower case), then birthdate.
fn pat_cmp(a: &PatLimited, b: &PatLimited) -> std::cmp::Ordering {
    let k = |s: &str| s.trim().to_lowercase();
    k(&a.l_name).cmp(&k(&b.l_name)).then_with(|| k(&a.f_name).cmp(&k(&b.f_name))).then_with(|| a.birthdate.cmp(&b.birthdate))
}

fn limited_of(p: &MemberPat) -> PatLimited {
    PatLimited { pat_num: p.pat_num, l_name: p.l_name.clone(), f_name: p.f_name.clone(), birthdate: p.birthdate, pat_status: p.pat_status }
}

/// GetPatientLimitedsByNameAndBirthday then FilterMatchingList: the patients with the member's names and birthdate
/// (none unless all three are given); archived and deceased ones left out when more than one match and one of them
/// is active.
pub fn matches(p: &MemberPat, list: &[PatLimited]) -> Vec<PatLimited> {
    let me = limited_of(p);
    if me.l_name.trim().is_empty() || me.f_name.trim().is_empty() || me.birthdate.year_ce().1 < 1880 {
        return vec![];
    }
    let Ok(i) = list.binary_search_by(|x| pat_cmp(x, &me)) else { return vec![] };
    let mut b = i;
    while b > 0 && pat_cmp(&me, &list[b - 1]).is_eq() {
        b -= 1;
    }
    let mut e = i;
    while e + 1 < list.len() && pat_cmp(&me, &list[e + 1]).is_eq() {
        e += 1;
    }
    let mut found: Vec<PatLimited> = list[b..=e].to_vec();
    let active = [PatientStatus::Patient, PatientStatus::Inactive, PatientStatus::NonPatient, PatientStatus::Prospective];
    if found.iter().any(|x| active.contains(&x.pat_status)) && found.len() > 1 {
        found.retain(|x| x.pat_status != PatientStatus::Archived && x.pat_status != PatientStatus::Deceased);
    }
    found
}

/// List.BinarySearch's insertion point for a patient (its index when an equal one is there).
fn insert_index(list: &[PatLimited], p: &PatLimited) -> usize {
    match list.binary_search_by(|x| pat_cmp(x, p)) {
        Ok(i) | Err(i) => i,
    }
}

use chrono::Datelike;

// ---------------------------------------------------------------------------------------------------------------
// The preview window.

/// The preview grid's columns.
pub const PREVIEW_COLUMNS: [(&str, f32); 10] =
    [("Name", 200.0), ("Birthdate", 74.0), ("SSN", 66.0), ("PatNum", 68.0), ("Date Begin", 84.0), ("Date Term", 84.0), ("Relation", 70.0), ("SubscriberID", 96.0), ("GroupNum", 100.0), ("Payer", 100.0)];

/// One preview row: the member (transaction, member) and coverage (None for a member without one).
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewRow {
    pub tran: usize,
    pub member: usize,
    pub coverage: Option<usize>,
    pub cells: Vec<String>,
}

/// The preview window: the file, the patients it matches against, the three check boxes.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub doc: Doc,
    pub pats: Vec<PatLimited>,
    pub rows: Vec<PreviewRow>,
    pub drop_existing: bool,
    pub create_patients: bool,
    pub create_employers: bool,
}

/// The summary shown after the import.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportCounts {
    pub created_pats: i32,
    pub updated_pats: i32,
    pub skipped_pats: i32,
    pub created_carriers: i32,
    pub created_plans: i32,
    pub updated_plans: i32,
    pub created_subs: i32,
    pub updated_subs: i32,
    pub created_pat_plans: i32,
    pub dropped_pat_plans: i32,
    pub updated_pat_plans: i32,
    pub created_employers: i32,
    /// The archive messages (24.3 shows each in its own box).
    pub messages: Vec<String>,
}

impl ImportCounts {
    /// The summary box's text.
    pub fn summary(&self) -> String {
        let mut s = "Done.".to_string();
        for (n, label) in [
            (self.created_pats, "Number of patients created:"),
            (self.updated_pats, "Number of patients updated:"),
            (self.skipped_pats, "Number of patients skipped:"),
            (self.created_carriers, "Number of carriers created:"),
            (self.created_plans, "Number of insurance plans created:"),
            (self.updated_plans, "Number of insurance plan updates:"),
            (self.created_subs, "Number of insurance subscriptions created:"),
            (self.updated_subs, "Number of insurance subscriptions updated:"),
            (self.created_pat_plans, "Number of patients added to insurance:"),
            (self.dropped_pat_plans, "Number of patients dropped from insurance:"),
            (self.updated_pat_plans, "Number of patients insurance information updated:"),
            (self.created_employers, "Number of employers created:"),
        ] {
            if n > 0 {
                s += &format!("\r\n{label} {n}");
            }
        }
        s
    }
}

impl Preview {
    /// FillGridRow: the member's name, birthdate, SSN, patient (matched when exactly one patient matches, "Multiple"
    /// when more), the coverage dates, relationship, subscriber ID, group number and payer.
    fn fill_row(&mut self, t: usize, mi: usize, c: Option<usize>) -> Vec<String> {
        let found = matches(&self.doc.trans[t].members[mi].pat, &self.pats);
        let payer = self.doc.trans[t].payer_name.clone();
        let m = &mut self.doc.trans[t].members[mi];
        if m.pat.pat_num == 0 && found.len() == 1 {
            m.pat.pat_num = found[0].pat_num;
        }
        let pat_num = if m.pat.pat_num == 0 && found.is_empty() {
            String::new()
        } else if m.pat.pat_num == 0 {
            "Multiple".into()
        } else {
            m.pat.pat_num.to_string()
        };
        let d = |x: NaiveDate| if x.year() > 1880 { short_date(x) } else { String::new() };
        let cov = c.map(|i| m.coverages[i].clone());
        vec![
            m.pat.name_lf(),
            d(m.pat.birthdate),
            m.pat.ssn.clone(),
            pat_num,
            cov.as_ref().map(|c| d(c.date_effective)).unwrap_or_default(),
            cov.as_ref().map(|c| d(c.date_term)).unwrap_or_default(),
            m.plan_relat.name().to_string(),
            m.subscriber_id.clone(),
            m.group_num.clone(),
            payer,
        ]
    }

    fn fill(&mut self) {
        let mut rows = vec![];
        for t in 0..self.doc.trans.len() {
            for mi in 0..self.doc.trans[t].members.len() {
                let n = self.doc.trans[t].members[mi].coverages.len();
                if n == 0 {
                    let cells = self.fill_row(t, mi, None);
                    rows.push(PreviewRow { tran: t, member: mi, coverage: None, cells });
                }
                for c in 0..n {
                    let cells = self.fill_row(t, mi, Some(c));
                    rows.push(PreviewRow { tran: t, member: mi, coverage: Some(c), cells });
                }
            }
        }
        // SortForced on the name column (List.Sort with string.CompareTo).
        crate::dotnet_sort::sort_by(&mut rows, |a, b| crate::format::compare_codes(&a.cells[0], &b.cells[0]));
        self.rows = rows;
    }

    /// The double-click's patient pick: the member gets this patient, and the member's rows show it (24.3 refills
    /// the clicked row once for each of the member's rows).
    pub fn pick_patient(&mut self, row: usize, pat_num: i64) {
        let (t, mi, c) = (self.rows[row].tran, self.rows[row].member, self.rows[row].coverage);
        self.doc.trans[t].members[mi].pat.pat_num = pat_num;
        let cells = self.fill_row(t, mi, c);
        self.rows[row].cells = cells;
    }
}

impl Session {
    /// FormEtrans834Import_Load: the saved import folder.
    pub fn ins834_open(&mut self) -> Result<String> {
        Ok(self.db.pref("Ins834ImportPath")?.unwrap_or_default())
    }

    /// The import window's Save: the folder checked and saved, then the oldest 834 read for the preview (its
    /// check boxes from the saved settings, its grid filled).
    pub fn ins834_save(&mut self, dir: &str, list: &FileList) -> Result<Preview> {
        if dir.is_empty() || !Path::new(dir).is_dir() {
            return fail("Invalid import path.");
        }
        self.ins834_pref("Ins834ImportPath", dir)?;
        let Some(i) = list.selected else { return fail("No files to import.") };
        let doc = self.ins834_parse(&list.rows[i].path)?;
        self.ins834_preview(doc)
    }

    /// FormEtrans834Preview_Load and Load834_Unsafe.
    pub fn ins834_preview(&mut self, doc: Doc) -> Result<Preview> {
        let on = |s: &mut Session, n: &str| -> Result<bool> { Ok(s.db.pref(n)?.as_deref() == Some("1")) };
        let mut p = Preview {
            doc,
            drop_existing: on(self, "Ins834DropExistingPatPlans")?,
            create_patients: on(self, "Ins834IsPatientCreate")?,
            create_employers: on(self, "Ins834IsEmployerCreate")?,
            ..Default::default()
        };
        p.pats = self.ins834_patients()?;
        p.fill();
        Ok(p)
    }

    /// Patients.GetAllPatsFor834Imports, sorted.
    fn ins834_patients(&mut self) -> Result<Vec<PatLimited>> {
        let rows = self.db.rows_text("SELECT PatNum,LName,FName,BirthDate,PatStatus FROM patient")?;
        let mut v: Vec<PatLimited> = rows
            .iter()
            .map(|r| PatLimited {
                pat_num: r[0].as_i64(),
                l_name: r[1].as_str().to_string(),
                f_name: r[2].as_str().to_string(),
                birthdate: crate::report_daily::cell_date(&r[3]).unwrap_or(MIN_DATE),
                pat_status: PatientStatus(r[4].as_i64()),
            })
            .collect();
        crate::dotnet_sort::sort_by(&mut v, pat_cmp);
        Ok(v)
    }

    /// Prefs.UpdateString / UpdateBool (no signal: 24.3 sends none here).
    fn ins834_pref(&mut self, name: &str, value: &str) -> Result<()> {
        if self.db.pref(name)?.as_deref() != Some(value) {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value.to_string(), name.to_string()))?;
        }
        Ok(())
    }

    /// The questions Save asks first (the drop question only when dropping is checked).
    pub fn ins834_questions(p: &Preview) -> Vec<&'static str> {
        let mut q = vec![];
        if p.drop_existing {
            q.push("Insurance plans for patients will be automatically replaced with the new plans. Continue?");
        }
        q.push("Importing insurance plans is a database intensive operation and can take 10 minutes or more to run.  It is best to import insurance plans after hours or during another time period when database usage is otherwise low.\r\nClick OK to import insurance plans now, or click Cancel.");
        q
    }

    /// The preview's Save after its questions: the three settings saved, then the import.
    pub fn ins834_import(&mut self, p: &mut Preview) -> Result<ImportCounts> {
        self.ins834_pref("Ins834DropExistingPatPlans", if p.drop_existing { "1" } else { "0" })?;
        self.ins834_pref("Ins834IsPatientCreate", if p.create_patients { "1" } else { "0" })?;
        self.ins834_pref("Ins834IsEmployerCreate", if p.create_employers { "1" } else { "0" })?;
        let (cp, ce, de) = (p.create_patients, p.create_employers, p.drop_existing);
        let mut pats = std::mem::take(&mut p.pats);
        let r = self.ins834_run(&mut p.doc, &mut pats, cp, ce, de);
        p.pats = pats;
        r
    }

    fn log834(&mut self, perm: EnumPermType, pat_num: i64, text: &str, f_key: i64, source: LogSources, previous: NaiveDateTime) -> Result<()> {
        let mut log = SecurityLog {
            date_t_previous: previous,
            perm_type: perm,
            user_num: self.user.user_num,
            log_text: text.into(),
            comp_name: std::env::var("COMPUTERNAME").unwrap_or_default(),
            pat_num,
            f_key,
            log_source: source,
            ..Default::default()
        };
        let num = self.db.insert(&mut log)?;
        if self.db.has_table("securityloghash") {
            if let Some(saved) = self.db.select_one::<SecurityLog>(num)? {
                self.db.insert(&mut SecurityLogHash { security_log_num: num, log_hash: security_log::hash(&saved), ..Default::default() })?;
            }
        }
        Ok(())
    }

    /// EtransL.ImportInsurancePlansUsingPatientLimited.
    pub fn ins834_run(&mut self, doc: &mut Doc, pats: &mut Vec<PatLimited>, create_patient: bool, create_employer: bool, drop_existing: bool) -> Result<ImportCounts> {
        let mut out = ImportCounts::default();
        let mut imported_segs: Vec<usize> = vec![];
        for t in 0..doc.trans.len() {
            let (payer_name, payer_id) = (doc.trans[t].payer_name.clone(), doc.trans[t].payer_id.clone());
            for j in 0..doc.trans[t].members.len() {
                let mut m = doc.trans[t].members[j].clone();
                let mut employer: Option<Employer> = None;
                if create_employer {
                    if let Some(e) = m.employer.clone().filter(|e| !e.name.is_empty()) {
                        employer = Some(self.ins834_employer(&e, &mut out)?);
                    }
                }
                let mut imported = false;
                let mut multi = false;
                if m.pat.pat_num == 0 {
                    let found = matches(&m.pat, pats);
                    if found.len() == 1 {
                        m.pat.pat_num = found[0].pat_num;
                    } else if found.len() > 1 {
                        multi = true;
                    }
                }
                if multi {
                    out.skipped_pats += 1;
                } else if m.pat.pat_num == 0 && create_patient {
                    self.ins834_create_patient(&mut m)?;
                    let lim = limited_of(&m.pat);
                    let i = insert_index(pats, &lim);
                    pats.insert(i, lim);
                    self.log834(EnumPermType::PatientCreate, m.pat.pat_num, "Created from Import Ins Plans 834.", 0, LogSources::InsPlanImport834, MIN_DATETIME)?;
                    imported = true;
                    out.created_pats += 1;
                } else if m.pat.pat_num == 0 {
                    out.skipped_pats += 1;
                } else {
                    let pos = pats.iter().position(|x| x.pat_num == m.pat.pat_num);
                    if pos.is_none() {
                        *pats = self.ins834_patients()?;
                    }
                    if let Some(pos) = pos {
                        let lim = pats.remove(pos);
                        if let Some(db) = self.db.select_one::<Patient>(lim.pat_num)? {
                            self.ins834_merge(&m, db)?;
                        }
                        // The list keeps the patient's old name and birthdate (24.3 re-inserts the same entry).
                        let i = insert_index(pats, &lim);
                        pats.insert(i, lim);
                        imported = true;
                        out.updated_pats += 1;
                    }
                }
                if imported {
                    self.ins834_member_plans(&m, &payer_name, &payer_id, employer.as_ref(), create_employer, drop_existing, &mut out)?;
                    let end = if j + 1 < doc.trans[t].members.len() {
                        doc.trans[t].members[j + 1].seg_index - 1
                    } else {
                        match doc.next_segment_index(m.seg_index + 1, "SE") {
                            Some(i) => i - 1,
                            None => return fail("Object reference not set to an instance of an object."),
                        }
                    };
                    imported_segs.extend(m.seg_index..=end);
                }
                doc.trans[t].members[j] = m;
            }
        }
        if !imported_segs.is_empty() && out.skipped_pats > 0 {
            if self.ins834_archive(doc, &mut out) {
                std::fs::write(&doc.path, doc.reconstruct_raw(&imported_segs)).map_err(|e| Error(e.to_string()))?;
            }
        } else if !imported_segs.is_empty() {
            self.ins834_archive(doc, &mut out);
        }
        Ok(out)
    }

    /// The employer for the member's first employer: one with the name (as the database compares it), the same phone
    /// digits and the same address, else a new one with its edit log and entry.
    fn ins834_employer(&mut self, e: &MemberEmployer, out: &mut ImportCounts) -> Result<Employer> {
        let phone = e.phone.clone().filter(|x| !x.is_empty()).unwrap_or_default();
        let addr = e.address.clone().filter(|x| !x.is_empty()).unwrap_or_default();
        let (city, state, zip) = e.city_state_zip.clone().unwrap_or_default();
        let digits = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
        let similar: Vec<Employer> = self.db.select("WHERE EmpName = ?", (e.name.clone(),))?;
        if let Some(x) = similar.into_iter().find(|x| digits(&x.phone) == digits(&phone) && x.address == addr) {
            return Ok(x);
        }
        let mut emp = Employer { emp_name: e.name.clone(), address: addr, city, state, zip, phone, ..Default::default() };
        // Employers.Insert logs before the row exists, so the entry carries key 0.
        self.ins_edit_log_pub("EmployerNum", "NEW", "0", InsEditLogType::Employer, 0, 0, &emp.emp_name)?;
        self.db.insert(&mut emp)?;
        // Employers.MakeLog.
        let mut t = format!("Creating 'EmployerNum #{}:\r\n   Employer Name: {}\r\n", emp.employer_num, emp.emp_name);
        if !emp.phone.is_empty() {
            t += &format!("   Phone: {}\r\n", emp.phone);
        }
        if !emp.address.is_empty() {
            t += &format!("   Address: {}'\r\n", emp.address);
        }
        t += "from Import 834.";
        self.log834(EnumPermType::EmployerCreate, 0, &t, 0, LogSources::EmployerImport834, MIN_DATETIME)?;
        out.created_employers += 1;
        Ok(emp)
    }

    /// Patients.Insert of the member, then as FormPatientSelect's Add Pt sets a new patient: status Patient, the
    /// default billing type, the default provider (unless the select-provider setting is on), the clinic, itself as
    /// guarantor.
    fn ins834_create_patient(&mut self, m: &mut Member) -> Result<()> {
        let s = |o: &Option<String>| o.clone().unwrap_or_default();
        let mp = &m.pat;
        let mut p = Patient {
            l_name: mp.l_name.clone(),
            f_name: mp.f_name.clone(),
            middle_i: mp.middle_i.clone(),
            ssn: mp.ssn.clone(),
            birthdate: mp.birthdate,
            gender: mp.gender,
            position: mp.position,
            student_status: s(&mp.student_status),
            date_time_deceased: mp.date_time_deceased,
            addr_note: s(&mp.addr_note),
            wireless_phone: s(&mp.wireless_phone),
            email: s(&mp.email),
            hm_phone: s(&mp.hm_phone),
            wk_phone: s(&mp.wk_phone),
            address: s(&mp.address),
            address2: s(&mp.address2),
            city: s(&mp.city),
            state: s(&mp.state),
            zip: s(&mp.zip),
            language: mp.language.clone(),
            school_name: s(&mp.school_name),
            billing_cycle_day: 1,
            sec_user_num_entry: self.user.user_num,
            ..Default::default()
        };
        self.db.insert(&mut p)?;
        if self.pa_on("PatientPhoneUsePhonenumberTable")? {
            self.phone_sync_pats(std::slice::from_ref(&p))?;
        }
        let old = p.clone();
        let clinic = crate::clinics::current();
        p.pat_status = PatientStatus::Patient;
        p.billing_type = self.clinic_pref("PracticeDefaultBillType", clinic)?.trim().parse().unwrap_or(0);
        if !self.pa_on("PriProvDefaultToSelectProv")? {
            p.pri_prov = self.default_provider_for(clinic)?;
        }
        p.clinic_num = clinic;
        p.guarantor = p.pat_num;
        self.db.update(&p, &old)?;
        m.pat.pat_num = p.pat_num;
        m.pat.pat_status = p.pat_status;
        Ok(())
    }

    /// Hx834_Member.MergePatientIntoDbPatient: the fields the 834 sent written over the patient's (names, phones,
    /// address, birthdate and gender, marital status, races, language, school), saved with its entry when anything
    /// changed.
    fn ins834_merge(&mut self, m: &Member, mut db: Patient) -> Result<()> {
        let old = db.clone();
        let p = &m.pat;
        if let Some(s) = &p.student_status {
            db.student_status = s.clone();
        }
        if p.date_time_deceased.year() > 1880 {
            db.date_time_deceased = p.date_time_deceased;
        }
        db.l_name = p.l_name.clone();
        if !p.ssn.is_empty() {
            db.ssn = p.ssn.clone();
            db.middle_i = p.middle_i.clone();
            db.f_name = p.f_name.clone();
        } else if !p.middle_i.is_empty() {
            db.middle_i = p.middle_i.clone();
            db.f_name = p.f_name.clone();
        } else if !p.f_name.is_empty() {
            db.f_name = p.f_name.clone();
        }
        if let Some(v) = &p.wireless_phone {
            db.wireless_phone = v.clone();
        }
        if let Some(v) = &p.email {
            db.email = v.clone();
        }
        if let Some(v) = &p.hm_phone {
            db.hm_phone = v.clone();
        }
        if let Some(v) = &p.wk_phone {
            db.wk_phone = v.clone();
        }
        if let Some(a2) = &p.address2 {
            db.address2 = a2.clone();
            db.address = p.address.clone().unwrap_or_default();
        } else if let Some(a) = &p.address {
            db.address = a.clone();
        }
        if let Some(z) = &p.zip {
            db.zip = z.clone();
            db.state = p.state.clone().unwrap_or_default();
            db.city = p.city.clone().unwrap_or_default();
        } else if let Some(st) = &p.state {
            db.state = st.clone();
            db.city = p.city.clone().unwrap_or_default();
        } else if let Some(c) = &p.city {
            db.city = c.clone();
        }
        if let Some((marital, race)) = &m.demographics {
            db.birthdate = p.birthdate;
            db.gender = p.gender;
            if !marital.is_empty() {
                db.position = p.position;
            }
            if !race.is_empty() {
                let rows: Vec<crate::patient_add::health::RaceRow> =
                    m.races.iter().map(|c| crate::patient_add::health::RaceRow { code: c.clone(), description: String::new(), is_ethnicity: false, heirarchical: String::new() }).collect();
                self.patient_races_reconcile(db.pat_num, &rows)?;
            }
        }
        if m.language_count > 0 {
            db.language = p.language.clone();
        }
        if m.school_count > 0 {
            db.school_name = p.school_name.clone().unwrap_or_default();
        }
        if db != old {
            self.db.update(&db, &old)?;
            if self.pa_on("PatientPhoneUsePhonenumberTable")? && (db.hm_phone != old.hm_phone || db.wk_phone != old.wk_phone || db.wireless_phone != old.wireless_phone) {
                self.phone_sync_pats(std::slice::from_ref(&db))?;
            }
            self.log834(EnumPermType::PatientEdit, db.pat_num, "Demographics edited from Import Ins Plans 834.", 0, LogSources::InsPlanImport834, MIN_DATETIME)?;
        }
        Ok(())
    }

    /// The member's coverages: the payer's carrier (added when missing), the plan (an existing one with the same
    /// values, else new), the family's subscriber for this ID and carrier name, then a drop (maintenance 002) or the
    /// plan, subscriber and patient plan inserted or updated; with dropping on, the patient's other plans dropped.
    #[allow(clippy::too_many_arguments)]
    fn ins834_member_plans(&mut self, m: &Member, payer_name: &str, payer_id: &str, employer: Option<&Employer>, create_employer: bool, drop_existing: bool, out: &mut ImportCounts) -> Result<()> {
        let pat_num = m.pat.pat_num;
        let mut to_remove: Vec<PatPlan> = if drop_existing { self.db.select("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,))? } else { vec![] };
        for cov in &m.coverages {
            let mut carriers = self.ins834_carriers(payer_name, payer_id)?;
            if carriers.is_empty() {
                let mut c = Carrier { carrier_name: payer_name.into(), tin: payer_id.into(), sec_user_num_entry: self.user.user_num, ..Default::default() };
                self.db.insert(&mut c)?;
                let descript = format!("{} - {}", c.carrier_num, c.carrier_name);
                self.ins_edit_log_pub("CarrierNum", "NEW", &c.carrier_num.to_string(), InsEditLogType::Carrier, c.carrier_num, 0, &descript)?;
                self.db.insert(&mut Signalod { i_type: InvalidType::Carriers, f_key_type: "Undefined".into(), ..Default::default() })?;
                self.log834(EnumPermType::CarrierCreate, 0, &format!("Carrier '{}' created from Import Ins Plans 834.", c.carrier_name), 0, LogSources::InsPlanImport834, MIN_DATETIME)?;
                out.created_carriers += 1;
                carriers.push(c);
            }
            let carrier = carriers[0].clone();
            let dropping = cov.maintenance_type == "002";
            let mut plan_new = self.ins834_new_plan(m, &carrier, employer, create_employer)?;
            let plans: Vec<InsPlan> = self.db.query_text(&format!("SELECT * FROM insplan WHERE CarrierNum IN({})", carrier.carrier_num))?;
            let mut plan_match: Option<InsPlan> = None;
            for p in &plans {
                plan_new.plan_num = p.plan_num;
                if are_equal_value(p, &plan_new) {
                    plan_match = Some(p.clone());
                    break;
                }
            }
            let subs = self.ins834_family_subs(pat_num)?;
            let pat_plans: Vec<PatPlan> = self.db.query_text(&format!("SELECT * from patplan WHERE PatNum = {pat_num} ORDER BY Ordinal"))?;
            let mut sub_match: Option<InsSub> = None;
            let mut pat_plan_match: Option<PatPlan> = None;
            let sub_plans: Vec<InsPlan> = if subs.is_empty() {
                vec![]
            } else {
                self.db.query_text(&format!("SELECT * FROM insplan WHERE PlanNum IN({})", subs.iter().map(|s| s.plan_num.to_string()).collect::<Vec<_>>().join(",")))?
            };
            for s in &subs {
                let Some(p) = sub_plans.iter().find(|p| p.plan_num == s.plan_num) else { return fail("Sequence contains no matching element") };
                let cname = self.db.select_one::<Carrier>(p.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
                if s.subscriber_id.trim() != m.subscriber_id.trim() || cname.trim().to_lowercase() != payer_name.trim().to_lowercase() {
                    continue;
                }
                sub_match = Some(s.clone());
                pat_plan_match = pat_plans.iter().find(|pp| pp.ins_sub_num == s.ins_sub_num).cloned();
                break;
            }
            if dropping {
                let Some(pp) = pat_plan_match else { continue };
                let Some(plan) = plan_match.as_ref() else {
                    // DropPlan deletes the patient plan, then fails reading the group number of the plan that didn't
                    // match (24.3 stops the import there with an error).
                    self.ins834_pat_plan_delete(pp.pat_plan_num)?;
                    return fail("Object reference not set to an instance of an object.");
                };
                let sub = sub_match.clone().unwrap_or_default();
                self.ins834_drop(&pp, plan, &sub)?;
                out.dropped_pat_plans += 1;
                continue;
            }
            let plan_update = plan_match.is_some();
            let plan = self.ins834_plan_upsert(plan_match, m, &carrier, employer, create_employer)?;
            if plan_update {
                out.updated_plans += 1;
            } else {
                out.created_plans += 1;
            }
            let sub_update = sub_match.is_some();
            let sub = self.ins834_sub_upsert(sub_match, &plan, m, cov, &carrier)?;
            if sub_update {
                out.updated_subs += 1;
            } else {
                out.created_subs += 1;
            }
            let pp_update = pat_plan_match.is_some();
            let pp = self.ins834_pat_plan_upsert(pat_plan_match, &sub, &plan, m, &carrier, &pat_plans)?;
            if pp_update {
                out.updated_pat_plans += 1;
            } else {
                out.created_pat_plans += 1;
            }
            to_remove.retain(|x| x.pat_plan_num != pp.pat_plan_num);
        }
        if drop_existing && !to_remove.is_empty() {
            for pp in &to_remove {
                let Some(sub) = self.db.select_one::<InsSub>(pp.ins_sub_num)? else { return fail("Object reference not set to an instance of an object.") };
                let Some(plan) = self.db.select_one::<InsPlan>(sub.plan_num)? else { return fail("Object reference not set to an instance of an object.") };
                self.ins834_drop(pp, &plan, &sub)?;
                out.dropped_pat_plans += 1;
            }
        }
        Ok(())
    }

    /// Carriers.GetByNameAndTin from the cache (by name): the name compared trimmed and in lower case, the TIN exactly.
    fn ins834_carriers(&mut self, name: &str, tin: &str) -> Result<Vec<Carrier>> {
        let all: Vec<Carrier> = self.db.query_text("SELECT * FROM carrier ORDER BY CarrierName")?;
        Ok(all.into_iter().filter(|c| c.carrier_name.trim().to_lowercase() == name.trim().to_lowercase() && c.tin == tin).collect())
    }

    /// InsSubs.RefreshForFam: the family's subscribers and the subscriptions the family's patients have, by date.
    fn ins834_family_subs(&mut self, pat_num: i64) -> Result<Vec<InsSub>> {
        let fam: Vec<i64> = self.db.rows("SELECT PatNum FROM patient WHERE Guarantor = (SELECT Guarantor FROM patient WHERE PatNum = ?) ORDER BY Guarantor!=PatNum,Birthdate", (pat_num,))?.iter().map(|r| r[0].as_i64()).collect();
        if fam.is_empty() {
            return Ok(vec![]);
        }
        let a = fam.iter().map(|n| format!(" A.Subscriber={n}")).collect::<Vec<_>>().join(" OR");
        let p = fam.iter().map(|n| format!(" P.PatNum={n}")).collect::<Vec<_>>().join(" OR");
        let sql = format!("SELECT D.* FROM inssub D,((SELECT A.InsSubNum FROM inssub A WHERE{a}) UNION (SELECT B.InsSubNum FROM inssub B,patplan P WHERE B.InsSubNum=P.InsSubNum AND ({p}))) C WHERE D.InsSubNum=C.InsSubNum ORDER BY DateEffective");
        Ok(self.db.query_text(&sql)?)
    }

    /// InsertOrUpdateInsPlan with nothing to update and no insert: the plan the member's values make (its filing
    /// code set, then cleared again, as 24.3 does).
    fn ins834_new_plan(&mut self, m: &Member, carrier: &Carrier, employer: Option<&Employer>, create_employer: bool) -> Result<InsPlan> {
        let claim_form: i64 = self.db.pref("DefaultClaimForm")?.unwrap_or_default().trim().parse().unwrap_or(0);
        // new InsPlan(): its constructor's defaults.
        let mut p = InsPlan { has_ppo_subst_writeoffs: true, is_blue_book_enabled: true, ..Default::default() };
        p.group_name = String::new();
        p.group_num = m.group_num.clone();
        p.plan_note = String::new();
        p.fee_sched = 0;
        p.plan_type = String::new();
        p.claim_form_num = claim_form;
        p.use_alt_code = false;
        p.claims_use_ucr = false;
        p.copay_fee_sched = 0;
        p.employer_num = if create_employer { employer.map_or(0, |e| e.employer_num) } else { 0 };
        p.carrier_num = carrier.carrier_num;
        p.allowed_fee_sched = 0;
        p.trojan_id = String::new();
        p.division_no = String::new();
        p.is_medical = false;
        p.filing_code = 0;
        p.dentaide_card_sequence = 0;
        p.show_base_units = false;
        p.code_subst_none = false;
        p.is_hidden = false;
        p.month_renew = 0;
        p.filing_code_subtype = 0;
        p.canadian_plan_flag = String::new();
        p.cob_rule = EnumCobRule::Basic;
        p.hide_from_verify_list = false;
        Ok(p)
    }

    /// InsertOrUpdateInsPlan: an existing plan gets the member's filing code, group number and employer (saved with
    /// its edit log, Blue Book rows and entry when anything changed); otherwise a new plan is inserted with its entry.
    fn ins834_plan_upsert(&mut self, existing: Option<InsPlan>, m: &Member, carrier: &Carrier, employer: Option<&Employer>, create_employer: bool) -> Result<InsPlan> {
        if let Some(mut plan) = existing {
            let old = plan.clone();
            if let Some(f) = m.ins_filing {
                plan.filing_code = f;
            }
            plan.group_num = m.group_num.clone();
            if create_employer {
                if let Some(e) = employer {
                    plan.employer_num = e.employer_num;
                }
            }
            if plan != old {
                self.db.update(&plan, &old)?;
                let descript = format!("{} - {}", plan.group_num, plan.group_name);
                for (field, nv, ov) in [
                    ("GroupNum", plan.group_num.clone(), old.group_num.clone()),
                    ("EmployerNum", plan.employer_num.to_string(), old.employer_num.to_string()),
                    ("FilingCode", plan.filing_code.to_string(), old.filing_code.to_string()),
                ] {
                    if nv != ov {
                        self.ins_edit_log_pub(field, &ov, &nv, InsEditLogType::InsPlan, plan.plan_num, 0, &descript)?;
                    }
                }
                self.db.execute("UPDATE insbluebook SET insbluebook.GroupNum=?,insbluebook.CarrierNum=? WHERE insbluebook.PlanNum=?", (plan.group_num.clone(), plan.carrier_num, plan.plan_num))?;
                let text = format!("Insurance plan for carrier '{}' and groupnum '{}' edited from Import Ins Plans 834.", carrier.carrier_name, plan.group_num);
                self.log834(EnumPermType::InsPlanEdit, 0, &text, plan.plan_num, LogSources::InsPlanImport834, old.sec_date_t_edit)?;
            }
            return Ok(plan);
        }
        let mut plan = self.ins834_new_plan(m, carrier, employer, create_employer)?;
        plan.sec_user_num_entry = self.user.user_num;
        self.db.insert(&mut plan)?;
        let descript = format!("{} - {}", plan.group_num, plan.group_name);
        self.ins_edit_log_pub("PlanNum", "NEW", &plan.plan_num.to_string(), InsEditLogType::InsPlan, plan.plan_num, 0, &descript)?;
        self.ins834_verify_upsert(plan.plan_num, VerifyTypes::InsuranceBenefit)?;
        let text = format!("Insurance plan for carrier '{}' and groupnum '{}' created from Import Ins Plans 834.", carrier.carrier_name, plan.group_num);
        self.log834(EnumPermType::InsPlanCreate, 0, &text, plan.plan_num, LogSources::InsPlanImport834, MIN_DATETIME)?;
        Ok(plan)
    }

    /// InsertOrUpdateInsSub: a new subscription for the member (as its own subscriber), or the existing one's dates and
    /// release of information updated.
    fn ins834_sub_upsert(&mut self, existing: Option<InsSub>, plan: &InsPlan, m: &Member, cov: &Coverage, carrier: &Carrier) -> Result<InsSub> {
        let Some(mut sub) = existing else {
            let mut sub = InsSub {
                plan_num: plan.plan_num,
                subscriber: m.pat.pat_num,
                subscriber_id: m.subscriber_id.clone(),
                release_info: m.is_release_info,
                assign_ben: self.db.pref("InsDefaultAssignBen")?.as_deref() == Some("1"),
                date_effective: cov.date_effective,
                date_term: cov.date_term,
                sec_user_num_entry: self.user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut sub)?;
            self.ins834_pat_log_new("InsSubNum", sub.ins_sub_num, InsEditPatLogType::Subscriber)?;
            let text = format!("Insurance subscriber created for carrier '{}' and groupnum '{}' and subscriber ID '{}' from Import Ins Plans 834.", carrier.carrier_name, plan.group_num, sub.subscriber_id);
            self.log834(EnumPermType::InsPlanCreateSub, sub.subscriber, &text, plan.plan_num, LogSources::InsPlanImport834, MIN_DATETIME)?;
            return Ok(sub);
        };
        let old = sub.clone();
        sub.date_effective = cov.date_effective;
        sub.date_term = cov.date_term;
        sub.release_info = m.is_release_info;
        if sub != old {
            self.db.update(&sub, &old)?;
            let text = format!("Insurance subscriber edited for carrier '{}' and groupnum '{}' and subscriber ID '{}' from Import Ins Plans 834.", carrier.carrier_name, plan.group_num, sub.subscriber_id);
            self.log834(EnumPermType::InsPlanEditSub, sub.subscriber, &text, plan.plan_num, LogSources::InsPlanImport834, old.sec_date_t_edit)?;
        }
        Ok(sub)
    }

    /// InsertOrUpdatePatPlan: the existing patient plan's relationship updated, or a new one after the patient's last.
    fn ins834_pat_plan_upsert(&mut self, existing: Option<PatPlan>, sub: &InsSub, plan: &InsPlan, m: &Member, carrier: &Carrier, others: &[PatPlan]) -> Result<PatPlan> {
        if let Some(mut pp) = existing {
            let old = pp.clone();
            pp.relationship = m.plan_relat;
            if pp != old {
                // 24.3 names the new relationship twice.
                let text = format!(
                    "Insurance plan relationship changed from {} to {} for carrier '{}' and groupnum '{}' from Import Ins Plans 834.",
                    m.plan_relat.name(),
                    pp.relationship.name(),
                    carrier.carrier_name,
                    plan.group_num
                );
                self.log834(EnumPermType::InsPlanEdit, pp.pat_num, &text, plan.plan_num, LogSources::InsPlanImport834, plan.sec_date_t_edit)?;
                self.db.update(&pp, &old)?;
            }
            return Ok(pp);
        }
        let ordinal = others.iter().map(|x| x.ordinal).max().unwrap_or(0).max(0) + 1;
        let mut pp = PatPlan { ordinal, pat_num: m.pat.pat_num, ins_sub_num: sub.ins_sub_num, relationship: m.plan_relat, ortho_auto_fee_billed_override: -1.0, ..Default::default() };
        self.db.insert(&mut pp)?;
        self.ins834_verify_upsert(pp.pat_plan_num, VerifyTypes::PatientEnrollment)?;
        self.ins834_pat_log_new("PatPlanNum", pp.pat_plan_num, InsEditPatLogType::PatPlan)?;
        let text = format!("Insurance plan added to patient for carrier '{}' and groupnum '{}' and subscriber ID '{}' from Import Ins Plans 834.", carrier.carrier_name, plan.group_num, sub.subscriber_id);
        self.log834(EnumPermType::InsPlanAddPat, pp.pat_num, &text, plan.plan_num, LogSources::InsPlanImport834, plan.sec_date_t_edit)?;
        Ok(pp)
    }

    /// DropPlan: PatPlans.Delete and its entry (24.3 writes the carrier as its type name).
    fn ins834_drop(&mut self, pp: &PatPlan, plan: &InsPlan, sub: &InsSub) -> Result<()> {
        self.ins834_pat_plan_delete(pp.pat_plan_num)?;
        let text = format!(
            "Insurance plan dropped from patient for carrier 'OpenDentBusiness.Carrier' and groupnum '{}' and subscriber ID '{}' from Import Ins Plans 834.",
            plan.group_num, sub.subscriber_id
        );
        self.log834(EnumPermType::InsPlanDropPat, pp.pat_num, &text, plan.plan_num, LogSources::InsPlanImport834, plan.sec_date_t_edit)
    }

    /// PatPlans.Delete: the later plans move up an ordinal (each with its edit log), the plan's verification user
    /// unassigned, the row, its benefits and verification removed, then the patient's estimates computed again
    /// (completed procedures without a claim included) and HasIns set.
    pub(crate) fn ins834_pat_plan_delete(&mut self, pat_plan_num: i64) -> Result<()> {
        let Some(first) = self.db.rows("SELECT PatNum FROM patplan WHERE PatPlanNum=?", (pat_plan_num,))?.first().map(|r| r[0].as_i64()) else { return Ok(()) };
        let pat_num = first;
        let plans: Vec<PatPlan> = self.db.query_text(&format!("SELECT * from patplan WHERE PatNum = {pat_num} ORDER BY Ordinal"))?;
        let mut dec = false;
        for p in &plans {
            if dec {
                self.db.insert(&mut InsEditPatLog {
                    field_name: "Ordinal".into(),
                    user_num: self.user.user_num,
                    old_value: p.ordinal.to_string(),
                    new_value: (p.ordinal - 1).to_string(),
                    log_type: InsEditPatLogType::PatPlan,
                    f_key: p.pat_plan_num,
                    ..Default::default()
                })?;
                self.db.execute("UPDATE patplan SET Ordinal=? WHERE PatPlanNum=?", (p.ordinal - 1, p.pat_plan_num))?;
                continue;
            }
            if p.pat_plan_num == pat_plan_num {
                // RemoveAssignedUser.
                if let Some(v) = self.db.select::<InsVerify>("WHERE FKey = ? AND VerifyType = ?", (p.pat_plan_num, VerifyTypes::PatientEnrollment.0))?.into_iter().next() {
                    if v.user_num > 0 {
                        if let Some(sub) = self.db.select_one::<InsSub>(p.ins_sub_num)? {
                            if let Some(plan) = self.db.select_one::<InsPlan>(sub.plan_num)? {
                                if let Some(pv) = self.db.select::<InsVerify>("WHERE FKey = ? AND VerifyType = ?", (plan.plan_num, VerifyTypes::InsuranceBenefit.0))?.into_iter().next() {
                                    if pv.user_num == v.user_num {
                                        let mut n = pv.clone();
                                        n.user_num = 0;
                                        n.date_last_assigned = MIN_DATETIME;
                                        self.db.update(&n, &pv)?;
                                    }
                                }
                            }
                        }
                    }
                }
                self.db.execute("DELETE FROM patplan WHERE PatPlanNum=?", (pat_plan_num,))?;
                self.db.execute("DELETE FROM benefit WHERE PatPlanNum=?", (pat_plan_num,))?;
                dec = true;
                self.db.execute("DELETE FROM insverify WHERE FKey=? AND VerifyType=?", (pat_plan_num, VerifyTypes::PatientEnrollment.0))?;
            }
        }
        self.ins834_estimates(pat_num)
    }

    /// InsPlans.ComputeEstimatesForPatNums with completed procedures (labs not skipped), then Patients.SetHasIns.
    fn ins834_estimates(&mut self, pat_num: i64) -> Result<()> {
        let mut procs: Vec<Procedure> = self.db.query_text(&format!("SELECT * FROM procedurelog WHERE PatNum={pat_num} AND ProcStatus !={} ORDER BY ProcDate", ProcStat::D.0))?;
        procs.retain(|p| p.proc_status != ProcStat::D);
        let mut cps: Vec<ClaimProc> = if procs.is_empty() {
            vec![]
        } else {
            self.db.query_text(&format!("SELECT * FROM claimproc WHERE ProcNum IN({})", procs.iter().map(|p| p.proc_num.to_string()).collect::<Vec<_>>().join(",")))?
        };
        cps.sort_by_key(|c| c.line_number);
        let complete: Vec<i64> = procs.iter().filter(|p| p.proc_status == ProcStat::C).map(|p| p.proc_num).collect();
        cps.retain(|c| !(c.claim_num > 0 && complete.contains(&c.proc_num)));
        let keep: Vec<i64> = cps.iter().filter(|c| complete.contains(&c.proc_num)).map(|c| c.proc_num).collect();
        procs.retain(|p| !(complete.contains(&p.proc_num) && !keep.contains(&p.proc_num)));
        let data = self.ins_data(pat_num)?;
        for p in &procs {
            self.compute_estimates(p, &mut cps, false, &data, None, true)?;
        }
        // Patients.SetHasIns.
        let rows = self.db.rows(
            "SELECT patient.HasIns,COUNT(patplan.PatNum) FROM patient LEFT JOIN patplan ON patplan.PatNum=patient.PatNum WHERE patient.PatNum=? GROUP BY patplan.PatNum,patient.HasIns",
            (pat_num,),
        )?;
        if let Some(r) = rows.first() {
            let new = if r[1].as_i64() != 0 { "I" } else { "" };
            if new != r[0].as_str() {
                self.db.execute("UPDATE patient SET HasIns=? WHERE PatNum=?", (new.to_string(), pat_num))?;
            }
        }
        Ok(())
    }

    /// InsEditPatLogs.MakeLogEntry for a new row.
    fn ins834_pat_log_new(&mut self, field: &str, key: i64, t: InsEditPatLogType) -> Result<()> {
        self.db.insert(&mut InsEditPatLog { field_name: field.into(), user_num: self.user.user_num, old_value: "NEW".into(), new_value: key.to_string(), log_type: t, f_key: key, ..Default::default() })?;
        Ok(())
    }

    /// InsVerifies.Upsert.
    fn ins834_verify_upsert(&mut self, f_key: i64, t: VerifyTypes) -> Result<()> {
        if self.db.select::<InsVerify>("WHERE FKey = ? AND VerifyType = ?", (f_key, t.0))?.is_empty() {
            self.db.insert(&mut InsVerify { verify_type: t, f_key, ..Default::default() })?;
        }
        Ok(())
    }

    /// MoveFileToArchiveFolder: into the folder's Archive folder (made when missing), numbered when the name is taken.
    /// A failure adds its message and returns false.
    fn ins834_archive(&mut self, doc: &Doc, out: &mut ImportCounts) -> bool {
        let dir = doc.path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let arch = dir.join("Archive");
        let fail_msg = |e: &dyn std::fmt::Display| format!("Failed to move file '{}' to archive, probably due to a permission issue.  {e}", doc.path.display());
        if !arch.is_dir() {
            if let Err(e) = std::fs::create_dir_all(&arch) {
                out.messages.push(fail_msg(&e));
                return false;
            }
        }
        let name = doc.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let basic = arch.join(&name);
        let ext = Path::new(&name).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let basic_s = basic.to_string_lossy().into_owned();
        let root = basic_s[..basic_s.len() - ext.len()].to_string();
        let mut dest = basic.clone();
        let mut n = 1;
        while dest.exists() {
            n += 1;
            dest = PathBuf::from(format!("{root}_{n}{ext}"));
        }
        if let Err(e) = std::fs::rename(&doc.path, &dest) {
            out.messages.push(fail_msg(&e));
            return false;
        }
        true
    }
}

/// InsPlans.AreEqualValue.
fn are_equal_value(a: &InsPlan, b: &InsPlan) -> bool {
    a.plan_num == b.plan_num
        && a.group_name == b.group_name
        && a.group_num == b.group_num
        && a.plan_note == b.plan_note
        && a.fee_sched == b.fee_sched
        && a.plan_type == b.plan_type
        && a.claim_form_num == b.claim_form_num
        && a.use_alt_code == b.use_alt_code
        && a.claims_use_ucr == b.claims_use_ucr
        && a.copay_fee_sched == b.copay_fee_sched
        && a.employer_num == b.employer_num
        && a.carrier_num == b.carrier_num
        && a.allowed_fee_sched == b.allowed_fee_sched
        && a.manual_fee_sched_num == b.manual_fee_sched_num
        && a.trojan_id == b.trojan_id
        && a.division_no == b.division_no
        && a.is_medical == b.is_medical
        && a.filing_code == b.filing_code
        && a.dentaide_card_sequence == b.dentaide_card_sequence
        && a.show_base_units == b.show_base_units
        && a.code_subst_none == b.code_subst_none
        && a.is_hidden == b.is_hidden
        && a.month_renew == b.month_renew
        && a.filing_code_subtype == b.filing_code_subtype
        && a.canadian_plan_flag == b.canadian_plan_flag
        && a.cob_rule == b.cob_rule
        && a.hide_from_verify_list == b.hide_from_verify_list
        && a.ortho_type == b.ortho_type
        && a.ortho_auto_proc_code_num_override == b.ortho_auto_proc_code_num_override
        && a.ortho_auto_proc_freq == b.ortho_auto_proc_freq
        && a.ortho_auto_claim_days_wait == b.ortho_auto_claim_days_wait
        && a.ortho_auto_fee_billed == b.ortho_auto_fee_billed
        && a.billing_type == b.billing_type
        && a.has_ppo_subst_writeoffs == b.has_ppo_subst_writeoffs
        && a.exclusion_fee_rule == b.exclusion_fee_rule
        && a.is_blue_book_enabled == b.is_blue_book_enabled
        && a.ins_plans_zero_write_offs_on_annual_max_override == b.ins_plans_zero_write_offs_on_annual_max_override
        && a.ins_plans_zero_write_offs_on_freq_or_aging_override == b.ins_plans_zero_write_offs_on_freq_or_aging_override
        && a.per_visit_pat_amount == b.per_visit_pat_amount
        && a.per_visit_ins_amount == b.per_visit_ins_amount
}
